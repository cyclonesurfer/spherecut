//! The frame cache's rules (M1 plan sections 8.3 and 12.1): it never
//! holds more than its budget; frames in the window ahead of the playhead
//! and the frame at it are never evicted; a decode worker waits at the
//! limit and goes on when the playhead moves; run links survive
//! evictions and are never false; a pinned frame stays until it is let
//! go; frames holding a decoder's surface stay under the stream's cap.
//! A proptest checks them against a model after every step of random
//! decode runs, seeks, pins and budget changes, with and without a cap.

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with};
use spherecut_core::video::{
    Assumed, ChromaSiting, ColorCodes, ColorFamily, ColorInfo, Matrix, PixelLayout, PlaneDesc,
    Primaries, Range, SampleBytes, Transfer,
};
use spherecut_core::{FrameRate, Rational, StopSource, StopToken, Time};
use spherecut_media::backend::{self, VideoFrame};
use spherecut_playback::{FrameCache, Insert, MIN_FRAMES};
use spherecut_testkit::control::must_fail;

const RATE: FrameRate = FrameRate::FPS_30;

fn at(k: i64) -> Time {
    RATE.frame_to_time(k).unwrap()
}

/// Half-frame steps, so that a playhead can fall between frames.
fn half(k2: i64) -> Time {
    Time(Rational::new(k2, 60).unwrap())
}

fn layout() -> Arc<PixelLayout> {
    Arc::new(PixelLayout {
        name: "gray".into(),
        planes: vec![PlaneDesc {
            components: 1,
            bytes: SampleBytes::One,
            log2_sub: (0, 0),
        }],
        family: ColorFamily::Gray,
        bit_depth: 8,
        msb_aligned: false,
    })
}

fn color() -> ColorInfo {
    ColorInfo {
        codes: ColorCodes::UNSPECIFIED,
        range: Range::Full,
        matrix: Matrix::Bt709,
        transfer: Transfer::Sdr,
        primaries: Primaries::Bt709,
        siting: ChromaSiting::Center,
        assumed: Assumed::default(),
    }
}

/// Frame `k` of a 30 fps stream, `bytes` big, handed out as place `seq`
/// of run `run`.
fn frame(k: i64, run: u64, seq: u64, bytes: usize) -> Arc<VideoFrame> {
    frame_on(k, run, seq, bytes, false)
}

/// [`frame`], holding a decoder's surface when `surface` (as a VA-API
/// frame exported as DMA-BUFs does).
fn frame_on(k: i64, run: u64, seq: u64, bytes: usize, surface: bool) -> Arc<VideoFrame> {
    let mut f = unshared(k, run, seq, bytes);
    if surface {
        f.transfer = backend::Transfer::DrmPrime;
    }
    Arc::new(f)
}

/// [`frame_on`]'s frame in system memory, not yet shared.
fn unshared(k: i64, run: u64, seq: u64, bytes: usize) -> VideoFrame {
    let width = u32::try_from(bytes).unwrap();
    let mut f = VideoFrame::owned(
        layout(),
        (width, 1),
        vec![vec![0; bytes]],
        vec![bytes],
        color(),
        (k, at(k)),
    )
    .unwrap();
    assert_eq!(f.bytes(), bytes);
    f.duration = Some(RATE.frame_duration());
    f.run = run;
    f.seq = seq;
    f
}

/// The frame index of a frame made by [`frame`].
fn index(f: &VideoFrame) -> i64 {
    f.pts
}

#[test]
fn frames_link_by_run_and_place() {
    let c = FrameCache::new(1 << 20, Time::from_secs(1));
    for k in 0..5 {
        assert_eq!(c.try_insert(0, frame(k, 1, k as u64, 10)), Insert::Stored);
    }
    // Frame 7 of another run: held, not linked to frame 4.
    assert_eq!(c.try_insert(0, frame(7, 2, 0, 10)), Insert::Stored);
    assert_eq!(index(&c.next_after(0, at(2)).unwrap()), 3);
    assert_eq!(index(&c.prev_before(0, at(2)).unwrap()), 1);
    assert!(c.prev_before(0, at(0)).is_none());
    assert!(c.next_after(0, at(4)).is_none());
    assert!(c.next_after(0, at(7)).is_none());
    assert!(c.next_after(0, at(9)).is_none(), "nothing held there");
    let (f, linked) = c.following(0, at(4)).unwrap();
    assert_eq!((index(&f), linked), (7, false));
    let (f, linked) = c.following(0, at(1)).unwrap();
    assert_eq!((index(&f), linked), (2, true));
    assert_eq!(index(&c.run_end(0, at(1)).unwrap()), 4);
    // The frame shown at a time between frames 2 and 3 is frame 2: its
    // successor is held and later. After frame 4 nothing says what
    // follows, and frame 7 has no successor.
    assert_eq!(index(&c.frame_at(0, half(5)).unwrap()), 2);
    assert_eq!(index(&c.frame_at(0, at(3)).unwrap()), 3);
    assert!(c.frame_at(0, half(9)).is_none());
    assert!(c.frame_at(0, at(7)).is_none());
    assert_eq!(index(&c.at_or_before(0, half(17)).unwrap()), 7);
    // Frame 5 of run 1 links to frame 4, and not to frame 7, which is
    // place 0 of run 2.
    assert_eq!(c.try_insert(0, frame(5, 1, 5, 10)), Insert::Stored);
    assert_eq!(index(&c.next_after(0, at(4)).unwrap()), 5);
    assert_eq!(index(&c.run_end(0, at(0)).unwrap()), 5);
    // Another run decoding frames 5 to 7 over them links 5 to 7 through
    // run 3, and keeps the frames already held.
    for (seq, k) in (5..8).enumerate() {
        let r = c.try_insert(0, frame(k, 3, seq as u64, 10));
        assert_eq!(
            r,
            if k == 6 {
                Insert::Stored
            } else {
                Insert::Known
            }
        );
    }
    assert_eq!(index(&c.run_end(0, at(0)).unwrap()), 7);
    assert_eq!(index(&c.prev_before(0, at(7)).unwrap()), 6);
    // Another stream's frames are its own.
    assert!(c.get(1, at(2)).is_none());
    assert_eq!(c.try_insert(1, frame(2, 1, 0, 10)), Insert::Stored);
    assert!(c.next_after(1, at(2)).is_none());
    assert_eq!(c.stats().frames, 9);
    assert_eq!(c.stats().bytes, 90);
}

#[test]
fn the_scrub_bars_spans_join_frames_that_meet() {
    let c = FrameCache::new(1 << 20, Time::from_secs(1));
    for k in [0, 1, 2, 3, 4, 6, 7, 10] {
        assert_eq!(c.try_insert(0, frame(k, 1, k as u64, 10)), Insert::Stored);
    }
    // A frame with no duration covers its instant.
    let mut last = Arc::try_unwrap(frame(12, 1, 12, 10)).unwrap();
    last.duration = None;
    assert_eq!(c.try_insert(0, Arc::new(last)), Insert::Stored);
    assert_eq!(
        c.try_ranges(0, Time::ZERO).unwrap(),
        vec![
            (at(0), at(5)),
            (at(6), at(8)),
            (at(10), at(11)),
            (at(12), at(12))
        ]
    );
    // Within a frame's gap, 5 and 11 missing are bridged; 8 and 9 aren't.
    assert_eq!(
        c.try_ranges(0, RATE.frame_duration()).unwrap(),
        vec![(at(0), at(8)), (at(10), at(12))]
    );
    assert_eq!(c.try_ranges(1, Time::ZERO).unwrap(), vec![]);
}

#[test]
fn tied_frames_keep_the_later_and_links_pass_over_the_tie() {
    let c = FrameCache::new(1 << 20, Time::from_secs(1));
    // Frames 3 and 4 of the run have the same time (frame 3's): the
    // later one shows.
    c.try_insert(0, frame(2, 1, 0, 10));
    let first = frame(3, 1, 1, 10);
    c.try_insert(0, first.clone());
    let mut tied = VideoFrame::owned(
        layout(),
        (12, 1),
        vec![vec![1; 12]],
        vec![12],
        color(),
        (3, at(3)),
    )
    .unwrap();
    tied.run = 1;
    tied.seq = 2;
    let tied = Arc::new(tied);
    assert_eq!(c.try_insert(0, tied.clone()), Insert::Stored);
    c.try_insert(0, frame(4, 1, 3, 10));
    assert!(Arc::ptr_eq(&c.get(0, at(3)).unwrap(), &tied));
    assert_eq!(c.stats().bytes, 32);
    assert_eq!(index(&c.next_after(0, at(2)).unwrap()), 3);
    assert_eq!(index(&c.next_after(0, at(3)).unwrap()), 4);
    assert_eq!(index(&c.prev_before(0, at(4)).unwrap()), 3);
    assert_eq!(index(&c.prev_before(0, at(3)).unwrap()), 2);
    assert!(Arc::ptr_eq(&c.frame_at(0, at(3)).unwrap(), &tied));
}

#[test]
fn a_decoder_that_numbers_runs_afresh_makes_no_false_link() {
    let c = FrameCache::new(1 << 20, Time::from_secs(1));
    c.try_insert(0, frame(10, 1, 0, 10));
    c.try_insert(0, frame(11, 1, 1, 10));
    // A new decoder's run 1 starts at frame 2: its place 0 isn't frame 10.
    c.try_insert(0, frame(2, 1, 0, 10));
    c.try_insert(0, frame(3, 1, 1, 10));
    assert_eq!(index(&c.next_after(0, at(2)).unwrap()), 3);
    assert!(c.next_after(0, at(10)).is_none());
    assert!(c.prev_before(0, at(11)).is_none());
    // forget_runs drops every link of the stream and keeps its frames.
    c.forget_runs(0);
    assert!(c.next_after(0, at(2)).is_none());
    assert_eq!(c.stats().frames, 4);
}

#[test]
fn eviction_takes_the_farthest_behind_first_then_the_farthest_past_the_window() {
    // Room for 10 frames of 10 bytes; a window of 2 s holds 5 (half the
    // budget).
    let c = FrameCache::new(100, Time::from_secs(2));
    c.set_playhead(at(20));
    for k in 10..=20 {
        c.try_insert(0, frame(k, 1, k as u64, 10));
    }
    // Eleven frames: frame 10, the farthest behind, went.
    let held: Vec<i64> = c.held().iter().map(|(_, f)| index(f)).collect();
    assert_eq!(held, (11..=20).collect::<Vec<_>>());
    assert_eq!(c.stats().evicted, 1);
    // Five ahead fit the window; each evicts history.
    for k in 21..=25 {
        assert_eq!(c.try_insert(0, frame(k, 1, k as u64, 10)), Insert::Stored);
    }
    assert_eq!(c.try_insert(0, frame(26, 1, 26, 10)), Insert::Full);
    let held: Vec<i64> = c.held().iter().map(|(_, f)| index(f)).collect();
    assert_eq!(held, (16..=25).collect::<Vec<_>>());
    // A frame older than every held one makes no room for itself.
    assert_eq!(c.try_insert(0, frame(3, 2, 0, 10)), Insert::Dropped);
    // A seek back to 5: frames 16 to 25 are now ahead, past a window that
    // holds only the nearest; new frames from 5 on push the farthest out.
    c.set_playhead(at(5));
    for (seq, k) in (5..10).enumerate() {
        assert_eq!(
            c.try_insert(0, frame(k, 3, seq as u64, 10)),
            Insert::Stored,
            "{k}"
        );
    }
    let held: Vec<i64> = c.held().iter().map(|(_, f)| index(f)).collect();
    assert_eq!(held, [5, 6, 7, 8, 9, 16, 17, 18, 19, 20]);
    let s = c.stats();
    assert_eq!((s.bytes, s.ahead, s.behind), (100, 9, 1));
}

#[test]
fn the_window_is_half_the_budget_and_ahead_seconds() {
    // 1 s ahead at 30 fps is 30 frames; half of a 1000-byte budget is 50
    // frames of 10 bytes: the time limits it.
    let c = FrameCache::new(1000, Time::from_secs(1));
    let mut stored = 0;
    for k in 1..100 {
        if c.try_insert(0, frame(k, 1, k as u64, 10)) == Insert::Full {
            break;
        }
        stored += 1;
    }
    assert_eq!(stored, 30);
    assert_eq!(c.stats().ahead_span, Time::from_secs(1));
    // With a longer reach, half the budget limits it, and two streams
    // share that half.
    let c = FrameCache::new(1000, Time::from_secs(10));
    let fill = |s: usize| {
        (1..100)
            .take_while(|&k| c.try_insert(s, frame(k, 1, k as u64, 10)) != Insert::Full)
            .count()
    };
    assert_eq!(fill(0), 50);
    c.clear();
    assert_eq!(c.try_insert(1, frame(1, 1, 1, 10)), Insert::Stored);
    assert_eq!(fill(0), 25);
}

#[test]
fn a_budget_too_small_still_plays_and_says_so() {
    // Room for 2 frames of 100 bytes: under MIN_FRAMES.
    let c = FrameCache::new(250, Time::from_secs(1));
    c.set_playhead(at(4));
    assert_eq!(c.try_insert(0, frame(4, 1, 0, 100)), Insert::Stored);
    assert_eq!(c.try_insert(0, frame(5, 1, 1, 100)), Insert::Stored);
    assert_eq!(c.try_insert(0, frame(6, 1, 2, 100)), Insert::Full);
    let s = c.stats();
    assert!(s.too_small, "{s:?}");
    assert_eq!(s.frame_bytes * MIN_FRAMES, 600);
    // Half a frame: the frame shown and the next are held all the same,
    // over the budget, and playing on works.
    c.set_budget(50);
    assert_eq!(c.stats().bytes, 200);
    c.set_playhead(at(5));
    assert_eq!(c.try_insert(0, frame(6, 1, 2, 100)), Insert::Stored);
    let held: Vec<i64> = c.held().iter().map(|(_, f)| index(f)).collect();
    assert_eq!(held, [5, 6]);
    assert_eq!(c.try_insert(0, frame(7, 1, 3, 100)), Insert::Full);
    // A budget of six frames is enough.
    c.set_budget(600);
    assert!(!c.stats().too_small);
}

#[test]
fn a_pinned_frame_stays_until_it_is_let_go() {
    // Room for 4 frames of 10 bytes. A keyframe seek to 45 lands on 40,
    // and decoding on puts 41 to 45 in, at or behind the playhead: 40 is
    // the farthest behind, but pinned.
    let c = FrameCache::new(40, Time::from_secs(1));
    let never = StopToken::never();
    c.set_playhead(at(45));
    assert_eq!(c.pin(0, frame(40, 2, 0, 10), &never), Insert::Stored);
    for k in 41..=45 {
        c.try_insert(0, frame(k, 2, (k - 40) as u64, 10));
    }
    let held = |c: &FrameCache| -> Vec<i64> { c.held().iter().map(|(_, f)| index(f)).collect() };
    assert_eq!(held(&c), [40, 43, 44, 45]);
    // Let go, it is history like the rest, and the next frame takes its
    // room.
    c.unpin(0, at(40));
    assert_eq!(held(&c), [40, 43, 44, 45]);
    assert_eq!(c.try_insert(0, frame(46, 2, 6, 10)), Insert::Stored);
    assert_eq!(held(&c), [43, 44, 45, 46]);

    // A pinned frame goes in past the window, and over the budget when
    // nothing else may go; pinning another lets the first go.
    let c = FrameCache::new(30, at(1));
    assert_eq!(c.try_insert(0, frame(0, 1, 0, 10)), Insert::Stored);
    assert_eq!(c.try_insert(0, frame(1, 1, 1, 10)), Insert::Stored);
    assert_eq!(c.try_insert(0, frame(5, 2, 0, 10)), Insert::Full);
    assert_eq!(c.pin(0, frame(5, 2, 0, 10), &never), Insert::Stored);
    assert_eq!(c.pin(0, frame(6, 2, 1, 10), &never), Insert::Stored);
    assert_eq!(held(&c), [0, 1, 6]);
    assert_eq!(c.pin(0, frame(7, 2, 2, 10), &never), Insert::Stored);
    assert_eq!(c.pin(0, frame(8, 2, 3, 10), &never), Insert::Stored);
    assert_eq!(held(&c), [0, 1, 8]);
    // A frame held already, from another run, is pinned as it is, and
    // the new run links to it.
    c.set_playhead(at(8));
    assert_eq!(c.pin(0, frame(1, 3, 0, 10), &never), Insert::Known);
    assert_eq!(c.try_insert(0, frame(2, 3, 1, 10)), Insert::Stored);
    assert_eq!(held(&c), [1, 2, 8]);
    assert_eq!(c.next_after(0, at(1)).map(|f| index(&f)), Some(2));
    // A stopped token pins nothing, as for a worker of a file closed.
    let source = StopSource::new();
    let stopped = source.next();
    source.next();
    assert_eq!(c.pin(0, frame(20, 4, 0, 10), &stopped), Insert::Stopped);
    assert_eq!(held(&c), [1, 2, 8]);
    // A clear lets every pin go: 1, pinned before, is history now.
    c.clear();
    c.set_playhead(at(4));
    for k in 1..=4 {
        c.try_insert(0, frame(k, 5, k as u64, 10));
    }
    assert_eq!(held(&c), [2, 3, 4]);

    // Over the budget by a pinned frame, a seek back to 3 leaves 6 past
    // the window (two frames, 10 bytes) and evicts nothing; offered
    // again, 6 sets off the eviction the move didn't, which takes it.
    let c = FrameCache::new(20, at(2));
    c.set_playhead(at(4));
    for k in 4..=6 {
        assert_eq!(c.try_insert(0, frame(k, 1, k as u64, 5)), Insert::Stored);
    }
    assert_eq!(c.pin(0, frame(10, 2, 0, 10), &never), Insert::Stored);
    assert_eq!(held(&c), [4, 5, 6, 10]);
    c.set_playhead(at(3));
    assert_eq!(held(&c), [4, 5, 6, 10]);
    assert_eq!(c.try_insert(0, frame(6, 3, 0, 5)), Insert::Dropped);
    assert_eq!(held(&c), [4, 5, 10]);
    assert_eq!(c.stats().bytes, 20);
}

/// A decode worker on its own thread inserts frames 1 to 40 one after
/// another, and says after each insert which it was.
fn producer(
    c: Arc<FrameCache>,
    stop: StopToken,
) -> (mpsc::Receiver<(i64, Insert)>, std::thread::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel();
    let h = std::thread::spawn(move || {
        for k in 1..=40 {
            let r = c.insert(0, frame(k, 1, k as u64, 10), &stop);
            if tx.send((k, r)).is_err() || r == Insert::Stopped {
                return;
            }
        }
    });
    (rx, h)
}

/// The producer's next inserts are `want`, and then it waits: nothing
/// more comes for 300 ms. Each insert may take up to 10 s on a loaded
/// machine; a producer that a load holds back past 300 ms would only make
/// the last check pass when it shouldn't, never fail when it should pass.
fn expect(rx: &mpsc::Receiver<(i64, Insert)>, want: impl IntoIterator<Item = (i64, Insert)>) {
    for w in want {
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(w));
    }
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(300)),
        Err(mpsc::RecvTimeoutError::Timeout),
        "the producer didn't wait"
    );
}

fn stored(ks: std::ops::RangeInclusive<i64>, r: Insert) -> impl Iterator<Item = (i64, Insert)> {
    ks.map(move |k| (k, r))
}

#[test]
fn the_producer_waits_at_the_limit_and_goes_on_when_the_playhead_moves() {
    // A window of 10 frames (1/3 s at 30 fps).
    let c = Arc::new(FrameCache::new(1 << 20, Time(Rational::new(1, 3).unwrap())));
    let stops = StopSource::new();
    let (rx, h) = producer(c.clone(), stops.next());
    expect(&rx, stored(1..=10, Insert::Stored));
    assert!(c.stats().waits >= 1);
    // Moving the playhead five frames on lets five more in.
    c.set_playhead(at(5));
    expect(&rx, stored(11..=15, Insert::Stored));
    // As the UI moves it, without waiting for the lock: the producer holds
    // it a moment on its way to waiting, and the UI tries again next frame.
    let ui_moves = |t| {
        let started = Instant::now();
        while !c.try_set_playhead(t) {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "the lock stayed taken"
            );
            std::thread::yield_now();
        }
    };
    ui_moves(at(29));
    expect(&rx, stored(16..=39, Insert::Stored));
    ui_moves(at(30));
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(10)),
        Ok((40, Insert::Stored))
    );
    h.join().unwrap();
}

#[test]
fn a_waiting_producer_stops_with_its_token_and_at_close() {
    let c = Arc::new(FrameCache::new(1 << 20, Time(Rational::new(1, 3).unwrap())));
    let stops = StopSource::new();
    let (rx, h) = producer(c.clone(), stops.next());
    expect(&rx, stored(1..=10, Insert::Stored));
    // A seek stops the run: the wait ends within a slice or two, without
    // a wake-up.
    let started = Instant::now();
    stops.next();
    let (k, r) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!((k, r), (11, Insert::Stopped));
    assert!(started.elapsed() < Duration::from_secs(5));
    h.join().unwrap();
    assert!(c.get(0, at(11)).is_none());
    // Closing the cache ends a wait at once, and every insert after.
    let (rx, h) = producer(c.clone(), stops.next());
    // Frames 1 to 10 are held: Known, and frame 11 waits.
    expect(&rx, stored(1..=10, Insert::Known));
    c.close();
    let (k, r) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!((k, r), (11, Insert::Stopped));
    h.join().unwrap();
    assert_eq!(c.try_insert(0, frame(1, 9, 0, 10)), Insert::Stopped);
}

#[test]
fn an_offer_whose_token_stopped_puts_nothing_in() {
    // A worker of a file closed meanwhile: its token was stopped before
    // the next file's open cleared the cache, so what it offers after
    // is refused under the lock, and never reaches the next file's cache.
    let c = FrameCache::new(1 << 20, Time::from_secs(1));
    let stops = StopSource::new();
    let old = stops.next();
    assert_eq!(
        c.try_insert_until(0, frame(0, 1, 0, 10), &old),
        Insert::Stored
    );
    let live = stops.next();
    c.clear();
    assert_eq!(
        c.try_insert_until(0, frame(1, 1, 1, 10), &old),
        Insert::Stopped
    );
    assert_eq!(c.stats().frames, 0);
    // A live token offers as `try_insert` does: the nearest frame ahead
    // goes in, and one past the window is Full rather than waited for.
    assert_eq!(
        c.try_insert_until(0, frame(1, 2, 0, 10), &live),
        Insert::Stored
    );
    assert_eq!(
        c.try_insert_until(0, frame(60, 3, 0, 10), &live),
        Insert::Full
    );
    assert_eq!(c.stats().frames, 1);
    c.close();
    assert_eq!(
        c.try_insert_until(0, frame(2, 2, 1, 10), &live),
        Insert::Stopped
    );
}

#[test]
fn a_change_wakes_a_waiter() {
    let c = Arc::new(FrameCache::new(1 << 20, Time::from_secs(1)));
    let seen = c.generation();
    let c2 = c.clone();
    let h = std::thread::spawn(move || c2.wait_for_change(seen, Duration::from_secs(30)));
    std::thread::sleep(Duration::from_millis(50));
    c.try_insert(0, frame(0, 1, 0, 10));
    let started = Instant::now();
    let now = h.join().unwrap();
    assert!(now > seen);
    assert!(started.elapsed() < Duration::from_secs(10));
    // Without a change, it returns when the time is up.
    let t = Instant::now();
    assert_eq!(c.wait_for_change(now, Duration::from_millis(30)), now);
    assert!(t.elapsed() >= Duration::from_millis(30));
}

/// The negative control of M1 plan section 8.6 for the cache: on a thread
/// marked as the UI thread, every call that takes the lock panics, naming
/// the line that called it, and the `try_` calls the UI makes don't.
#[test]
fn the_ui_thread_only_tries_the_lock() {
    let c = Arc::new(FrameCache::new(1 << 20, Time::from_secs(1)));
    c.try_insert(0, frame(0, 1, 0, 10));
    let ui = |f: fn(&FrameCache)| {
        let c = c.clone();
        std::thread::spawn(move || {
            mark_ui_thread_with(OnBlock::Panic);
            f(&c);
        })
        .join()
        .map_err(|e| e.downcast_ref::<String>().cloned().unwrap_or_default())
    };
    assert_eq!(ui(|c| assert!(c.try_stats().is_some())), Ok(()));
    assert_eq!(ui(|c| assert!(c.try_set_playhead(at(1)))), Ok(()));
    assert_eq!(
        ui(|c| assert!(c.try_ranges(0, Time::ZERO).is_some())),
        Ok(())
    );
    let lock = "taking the frame cache's lock";
    for (f, what) in [
        (
            (|c: &FrameCache| {
                let _ = c.stats();
            }) as fn(&FrameCache),
            lock,
        ),
        (|c| c.set_playhead(at(2)), lock),
        (|c| drop(c.get(0, at(0))), lock),
        (|c| drop(c.held()), lock),
        (
            |c| {
                let _ = c.try_insert(0, frame(1, 1, 1, 10));
            },
            lock,
        ),
        (
            |c| {
                let _ = c.try_insert_until(0, frame(1, 1, 1, 10), &StopToken::never());
            },
            lock,
        ),
        (
            |c| {
                let _ = c.pin(0, frame(1, 1, 1, 10), &StopToken::never());
            },
            lock,
        ),
        (|c| c.unpin(0, at(0)), lock),
        (
            |c| {
                let _ = c.insert(0, frame(1, 1, 1, 10), &StopToken::never());
            },
            "waiting for room in the frame cache",
        ),
        (
            |c| {
                let _ = c.wait_for_change(0, Duration::ZERO);
            },
            "waiting for the frame cache to change",
        ),
    ] {
        let e = ui(f).unwrap_err();
        assert!(
            e.starts_with(&format!("{what} would block the UI thread")),
            "{e}"
        );
        // The caller's line, which a release build logs, not the cache's.
        assert!(e.contains("(at crates/playback/tests/cache.rs:"), "{e}");
    }
    // Nothing those calls would have done was done.
    assert_eq!(c.stats().frames, 1);
    assert_eq!(c.playhead(), at(1));
}

/// Playing backwards, the window is full exactly when the frame before
/// the earliest it reaches would not go in (the M5.7 review's finding A):
/// with the playhead half a frame in, so that the window's reach falls
/// between two frames; with its bytes at the cap; and with its surfaces
/// at the cap. The frames go in nearest first, as far as they go; each
/// is frame `k` of one run, linked to its neighbours. The control is a
/// window with room: not full, and the frame before goes in.
#[test]
fn back_reach_is_full_exactly_when_the_frame_before_would_not_go_in() {
    // (what, cache, the playhead, bytes a frame, holding a surface)
    let cases = [
        (
            "the reach between frames",
            FrameCache::new(1 << 30, Time::from_secs(1)),
            half(601),
            10,
            false,
        ),
        (
            "bytes",
            FrameCache::new(12_000, Time::from_secs(10)),
            at(300),
            1000,
            false,
        ),
        (
            "surfaces",
            FrameCache::new(1 << 30, Time::from_secs(10)).with_surface_cap(Some(4)),
            at(300),
            10,
            true,
        ),
    ];
    for (what, c, head, bytes, surface) in cases {
        c.set_reverse(true);
        c.set_playhead(head);
        let f = |k: i64| frame_on(k, 1, k as u64, bytes, surface);
        assert_eq!(c.try_insert(0, f(300)), Insert::Stored, "{what}");
        let mut k = 299;
        while c.try_insert(0, f(k)) == Insert::Stored {
            k -= 1;
        }
        let (earliest, full) = c.back_reach(0).unwrap();
        assert_eq!((index(&earliest), full), (k + 1, true), "{what}");
        // Nothing more would go in: a worker decoding before it would
        // put in nothing.
        assert_eq!(c.try_insert(0, f(k)), Insert::Full, "{what}");
    }
    // Control: three frames before the playhead, room for more.
    let c = FrameCache::new(1 << 30, Time::from_secs(1));
    c.set_reverse(true);
    c.set_playhead(half(601));
    for k in [300, 299, 298, 297] {
        assert_eq!(c.try_insert(0, frame(k, 1, k as u64, 10)), Insert::Stored);
    }
    let (earliest, full) = c.back_reach(0).unwrap();
    must_fail("a window with room full", full);
    assert_eq!(index(&earliest), 297);
    assert_eq!(c.try_insert(0, frame(296, 1, 296, 10)), Insert::Stored);
}

#[test]
fn frames_left_on_a_vulkan_device_count_as_surfaces() {
    // Path B: a Vulkan Video frame holds an image of FFmpeg's pool in
    // video memory, which the budget doesn't count, so the cap holds it.
    let c = FrameCache::new(1 << 30, Time::from_secs(10)).with_surface_cap(Some(2));
    let vulkan = |k: i64| {
        let mut f = unshared(k, 1, k as u64, 0);
        f.transfer = backend::Transfer::Vulkan;
        Arc::new(f)
    };
    assert_eq!(c.try_insert(0, vulkan(0)), Insert::Stored);
    assert_eq!(c.try_insert(0, vulkan(1)), Insert::Stored);
    assert_eq!(c.try_insert(0, vulkan(2)), Insert::Full);
    assert_eq!(c.stats().surfaces, 2);
}

#[test]
fn frames_holding_a_surface_stay_under_their_streams_cap() {
    // Slice 5b: a stream decoding into VA-API surfaces holds at most the
    // cap of them, its window the cap less one; past it the frame
    // farthest behind goes, as over a budget. A stream of frames in
    // system memory beside it isn't held to it.
    let c = FrameCache::new(1 << 30, Time::from_secs(10)).with_surface_cap(Some(4));
    let stop = StopToken::never();
    for k in 0..10 {
        let r = c.try_insert(0, frame_on(k, 1, k as u64, 0, true));
        let want = if k <= 3 { Insert::Stored } else { Insert::Full };
        assert_eq!(r, want, "{k}");
        assert_eq!(
            c.insert(1, frame(k, 1, k as u64, 10), &stop),
            Insert::Stored
        );
    }
    // The current frame (0) and a window of three.
    let s = c.stats();
    assert_eq!(s.surfaces, 4);
    assert_eq!(s.frames, 14);
    // The playhead moves on: the frames behind it go as new ones come.
    c.set_playhead(at(3));
    for k in 4..7 {
        assert_eq!(
            c.try_insert(0, frame_on(k, 1, k as u64, 0, true)),
            Insert::Stored
        );
    }
    let kept: Vec<i64> = c
        .held()
        .into_iter()
        .filter(|(st, _)| *st == 0)
        .map(|(_, f)| index(&f))
        .collect();
    assert_eq!(kept, [3, 4, 5, 6]);
    assert_eq!(c.try_insert(0, frame_on(7, 1, 7, 0, true)), Insert::Full);
    // A pinned frame past the window adds one; a smaller cap evicts down
    // to it, the farthest behind first; no cap holds them all.
    assert_eq!(c.pin(0, frame_on(9, 2, 9, 0, true), &stop), Insert::Stored);
    assert_eq!(c.stats().surfaces, 5);
    c.set_playhead(at(5));
    c.set_surface_cap(Some(2));
    let kept: Vec<i64> = c
        .held()
        .into_iter()
        .filter(|(st, _)| *st == 0)
        .map(|(_, f)| index(&f))
        .collect();
    assert_eq!(kept, [5, 6, 9]);
    c.set_surface_cap(None);
    assert_eq!(c.try_insert(0, frame_on(7, 1, 7, 0, true)), Insert::Stored);
    assert_eq!(c.stats().surfaces, 4);
}

/// A locked group's base is the newest clip time at or before the
/// playhead at which every member holds a frame, worked out again as
/// frames go in and the playhead moves, and the playhead itself while no
/// such time exists (M3 plan section 9).
#[test]
fn the_group_base_is_the_newest_common_time() {
    // Each step's base as `playhead` reads it, which is the base with a
    // group: the first that isn't frame `want` fails the run.
    let run = |grouped: bool| -> Result<(), String> {
        let c = FrameCache::new(1 << 20, Time::from_secs(1));
        if grouped {
            c.set_group(Some([0, 1]));
        }
        let base = |want: Time, step: &str| {
            let (playhead, stats) = (c.playhead(), c.stats());
            if playhead != want {
                return Err(format!("{step}: the base is {playhead:?}, not {want:?}"));
            }
            assert_eq!(stats.base, grouped.then_some(want), "{step}");
            assert_eq!(c.group_base(), stats.base, "{step}");
            Ok(())
        };
        c.set_playhead(at(5));
        base(at(5), "nothing held")?;
        for k in 0..=8 {
            assert_eq!(c.try_insert(0, frame(k, 1, k as u64, 10)), Insert::Stored);
        }
        base(at(5), "one member alone")?;
        for k in 0..=3 {
            assert_eq!(c.try_insert(1, frame(k, 1, k as u64, 10)), Insert::Stored);
        }
        base(at(3), "member 1 to frame 3")?;
        assert_eq!(c.try_insert(1, frame(4, 1, 4, 10)), Insert::Stored);
        base(at(4), "member 1's frame 4 in")?;
        // The playhead moves: back, between frames, and on past both.
        c.set_playhead(at(2));
        base(at(2), "the playhead back at 2")?;
        c.set_playhead(half(7));
        base(at(3), "the playhead between 3 and 4")?;
        assert!(c.try_set_playhead(at(30)));
        base(at(4), "the playhead past both")?;
        // A seek on its way holds the base at its time until both
        // members have landed or failed it; an older request's move
        // after it holds nothing.
        c.seek_playhead(0, 7, at(20));
        base(at(20), "a seek to 20 on its way")?;
        c.landed(0, Some(7));
        c.seek_playhead(1, 6, at(20));
        c.landed(1, Some(6));
        base(at(20), "member 0 landed")?;
        c.landed(1, Some(7));
        base(at(4), "both landed")?;
        // A member that landed before the next request's hold was made
        // isn't waited for.
        c.landed(0, Some(8));
        c.seek_playhead(1, 8, half(3));
        base(half(3), "member 1 seeking")?;
        c.landed(1, Some(8));
        base(at(1), "member 1 landed too")?;
        Ok(())
    };
    run(true).unwrap();

    // Control: no group, and the base is the playhead given.
    let e = must_fail("no group", run(false));
    assert!(e.starts_with("member 1 to frame 3"), "{e}");
}

/// The cache's rules run from the group base: the faster member decodes
/// at most its window past it, held back to the slower one, and each
/// member's frame at the base is never evicted.
#[test]
fn the_group_base_holds_the_faster_lens_back() {
    // Room for six frames of 10 bytes, a window of one (15 bytes, half
    // the budget shared by two streams), and a playhead at frame 10.
    // Member 1 holds frames 0 to 2; member 0 offers 0 to 10 as fast as
    // it can. What member 0 holds after, and the frames it was refused.
    let run = |grouped: bool| {
        let c = FrameCache::new(60, Time::from_secs(1));
        if grouped {
            c.set_group(Some([0, 1]));
        }
        c.set_playhead(at(10));
        for k in 0..=2 {
            assert_eq!(c.try_insert(1, frame(k, 1, k as u64, 10)), Insert::Stored);
        }
        let full: Vec<i64> = (0..=10)
            .filter(|&k| c.try_insert(0, frame(k, 1, k as u64, 10)) == Insert::Full)
            .collect();
        let held: Vec<i64> = c
            .held()
            .iter()
            .filter(|(s, _)| *s == 0)
            .map(|(_, f)| index(f))
            .collect();
        (c, held, full)
    };
    // The base is 2: member 0 keeps its frame there and one frame past
    // it, its window, and is refused the rest.
    let (c, held, full) = run(true);
    assert_eq!(
        (held.as_slice(), full.as_slice()),
        ([1, 2, 3].as_slice(), [4, 5, 6, 7, 8, 9, 10].as_slice())
    );
    assert_eq!(c.group_base(), Some(at(2)));
    assert!(c.stats().bytes <= 60);

    // A worker's insert of frame 4 waits until member 1's frame 3 moves
    // the base on.
    let c = Arc::new(c);
    let (tx, rx) = mpsc::channel();
    let worker = {
        let c = c.clone();
        std::thread::spawn(move || {
            tx.send(c.insert(0, frame(4, 1, 4, 10), &StopToken::never()))
                .unwrap();
        })
    };
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    assert_eq!(c.stats().waiting, 1);
    assert_eq!(c.try_insert(1, frame(3, 1, 3, 10)), Insert::Stored);
    assert_eq!(rx.recv_timeout(Duration::from_secs(10)), Ok(Insert::Stored));
    worker.join().unwrap();
    assert_eq!(c.group_base(), Some(at(3)));
    assert_eq!(c.stats().waiting, 0);

    // Control: no group, and member 0's frame 2 is history, evicted
    // first, while it runs on to the playhead.
    let (_, held, full) = run(false);
    must_fail("no group", held.contains(&2));
    assert_eq!(
        (held.as_slice(), full.len()),
        ([6, 7, 8, 9, 10].as_slice(), 0)
    );
}

/// The backstop: with every member of the group waiting for room
/// decoding ahead, and no time past the base at which each holds a frame,
/// the cache holds the base at the earliest frame they wait with and
/// tells each member, once, to seek there. A member whose token has
/// stopped is on its way to a newer request, and isn't counted.
#[test]
fn the_backstop_resyncs_members_stuck_ahead() {
    // Room for six frames of 10 bytes, a window of one, a playhead at
    // frame 10 and the base at 2: member 0 holds 1 to 3, and member 1
    // holds 1, 2 and 6, so that both windows are full. Member 0 offers
    // frame 4 from one thread, then member 1 frame 7 from another, each
    // with its own token, decoding ahead or not, member 0's token stopped
    // first or not. What each offer came to by 200 ms after member 1's,
    // and the base and the resyncs counted then.
    let run = |ahead: bool, stopped: bool| {
        let c = Arc::new(FrameCache::new(60, Time::from_secs(1)));
        c.set_group(Some([0, 1]));
        c.set_playhead(at(10));
        for (s, k) in [(0, 1), (0, 2), (0, 3), (1, 1), (1, 2), (1, 6)] {
            assert_eq!(c.try_insert(s, frame(k, 1, k as u64, 10)), Insert::Stored);
        }
        assert_eq!(c.group_base(), Some(at(2)));
        let (tx, rx) = mpsc::channel();
        let offer = |s: usize, k: i64, stops: &StopSource| {
            let (c, tx, stop) = (c.clone(), tx.clone(), stops.next());
            std::thread::spawn(move || {
                let f = frame(k, 1, k as u64, 10);
                let r = if ahead {
                    c.insert_ahead(s, f, &stop)
                } else {
                    c.insert(s, f, &stop)
                };
                tx.send((s, r)).unwrap();
            })
        };
        let stops = [StopSource::new(), StopSource::new()];
        let first = offer(0, 4, &stops[0]);
        let waiting = Instant::now();
        while c.stats().waiting < 1 {
            assert!(waiting.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(1));
        }
        if stopped {
            stops[0].next();
        }
        let second = offer(1, 7, &stops[1]);
        let mut got = BTreeMap::new();
        let by = Instant::now() + Duration::from_millis(200);
        while got.len() < 2
            && let Ok((s, r)) = rx.recv_timeout(by.saturating_duration_since(Instant::now()))
        {
            got.insert(s, r);
        }
        let (base, resyncs) = (c.group_base(), c.stats().resyncs);
        stops.iter().for_each(|s| s.shutdown());
        first.join().unwrap();
        second.join().unwrap();
        (c, got, base, resyncs)
    };
    let resync = Insert::Resync { at: at(4) };

    // Both waiting ahead: the base is held at member 0's frame 4, and
    // each member is told to seek there. Once both have put a frame
    // there in, the hold ends, and the base is the newest common time.
    let (c, got, base, resyncs) = run(true, false);
    assert_eq!(got, BTreeMap::from([(0, resync), (1, resync)]));
    assert_eq!((base, resyncs), (Some(at(4)), 1));
    assert_eq!(c.try_insert(0, frame(4, 2, 0, 10)), Insert::Stored);
    assert_eq!(c.group_base(), Some(at(4)));
    assert_eq!(c.try_insert(1, frame(4, 2, 0, 10)), Insert::Stored);
    assert_eq!((c.group_base(), c.stats().resyncs), (Some(at(4)), 1));

    // Member 0's token stopped, the run above its control: its offer is
    // on its way out, and member 1 waits on, the base where it was.
    let (_, got, base, resyncs) = run(true, true);
    assert_eq!(got, BTreeMap::from([(0, Insert::Stopped)]));
    assert_eq!((base, resyncs), (Some(at(2)), 0));

    // Control: neither decoding ahead (a request's frames), and both
    // wait on.
    let (_, got, base, resyncs) = run(false, false);
    must_fail("not decoding ahead", got.len() == 2);
    assert_eq!((got.len(), base, resyncs), (0, Some(at(2)), 0));
}

/// A stopped waiter that wakes late, as one of an earlier open does when
/// it missed the wake after its token stopped, takes out its own entry
/// among the waiters, not the one a newer worker of its stream put in
/// since: the stats, and the backstop, still count the newer one.
#[test]
fn a_late_stopped_waiter_leaves_the_newer_one_counted() {
    // A first insert waits on stream 0 and its token stops with no wake;
    // with `newer`, a second waits on stream 0 before the first wakes.
    // The waiters counted once the first has gone.
    let run = |newer: bool| {
        let c = Arc::new(FrameCache::new(60, Time::from_secs(1)));
        let k = (0..)
            .find(|&k| c.try_insert(0, frame(k, 1, k as u64, 10)) == Insert::Full)
            .unwrap();
        let wait = |stop: StopToken| {
            let c = c.clone();
            std::thread::spawn(move || c.insert(0, frame(k, 1, k as u64, 10), &stop))
        };
        let begun = |waits: u64| {
            let start = Instant::now();
            while c.stats().waits < waits {
                assert!(start.elapsed() < Duration::from_secs(10));
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let (old, new) = (StopSource::new(), StopSource::new());
        let first = wait(old.next());
        begun(1);
        old.next();
        let second = newer.then(|| {
            let second = wait(new.next());
            begun(2);
            second
        });
        assert_eq!(first.join().unwrap(), Insert::Stopped);
        let left = c.stats().waiting;
        new.shutdown();
        c.wake();
        if let Some(second) = second {
            assert_eq!(second.join().unwrap(), Insert::Stopped);
        }
        assert_eq!(c.stats().waiting, 0);
        left
    };
    assert_eq!(run(true), 1);

    // Control: no newer waiter, and none is left.
    must_fail("no newer waiter", run(false) == 1);
}

// The model-checked property test.

const FRAMES: i64 = 24;
const STREAMS: usize = 2;
const MAX_BYTES: u64 = 64;

#[derive(Debug, Clone)]
enum Op {
    /// A decode run on stream `s`: frames `from` on, one after another,
    /// until `count` are in or the cache is full.
    Run {
        s: usize,
        from: i64,
        count: i64,
        run: u64,
    },
    /// One frame on its own.
    One {
        s: usize,
        k: i64,
        run: u64,
    },
    /// The playhead, in half frames.
    Playhead(i64),
    Budget(u64),
    Clear,
    /// A request landed on frame `k` of stream `s`, from run `run`.
    Pin {
        s: usize,
        k: i64,
        run: u64,
    },
    /// The frame of stream `s` at `k` let go, if it is the one pinned.
    Unpin {
        s: usize,
        k: i64,
    },
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        6 => (0..STREAMS, 0..FRAMES, 1..12i64, 0..3u64).prop_map(|(s, from, count, run)| Op::Run { s, from, count, run }),
        3 => (0..STREAMS, 0..FRAMES, 0..3u64).prop_map(|(s, k, run)| Op::One { s, k, run }),
        4 => (0..2 * FRAMES).prop_map(Op::Playhead),
        1 => (2 * STREAMS as u64 * MAX_BYTES..2048).prop_map(Op::Budget),
        1 => Just(Op::Clear),
        2 => (0..STREAMS, 0..FRAMES, 0..3u64).prop_map(|(s, k, run)| Op::Pin { s, k, run }),
        1 => (0..STREAMS, 0..FRAMES).prop_map(|(s, k)| Op::Unpin { s, k }),
    ]
}

/// What the test knows: the runs each held frame was handed out in
/// while held, the streams offered frames since the last clear, each
/// stream's pinned frame, and the cache's settings: with a surface cap,
/// the streams whose frames hold a surface.
#[derive(Debug)]
struct Model {
    runs: BTreeMap<(usize, i64), BTreeSet<u64>>,
    seen: BTreeSet<usize>,
    pins: BTreeMap<usize, i64>,
    budget: u64,
    ahead: Time,
    playhead: Time,
    surface_cap: Option<usize>,
    surfaces: [bool; STREAMS],
}

type Held = BTreeMap<(usize, i64), u64>;

fn held(c: &FrameCache) -> Held {
    c.held()
        .into_iter()
        .map(|(s, f)| ((s, index(&f)), f.bytes() as u64))
        .collect()
}

impl Model {
    fn pinned(&self, s: usize, k: i64) -> bool {
        self.pins.get(&s) == Some(&k)
    }

    /// The bytes of the pinned frames held: what may be held past the
    /// budget, beyond the current frames and windows.
    fn pinned_bytes(&self, held: &Held) -> u64 {
        self.pins
            .iter()
            .filter_map(|(&s, &k)| held.get(&(s, k)))
            .sum()
    }

    fn cap(&self) -> u64 {
        self.budget / 2 / self.seen.len().max(1) as u64
    }

    /// The frames stream `s`'s window may hold: the surface cap less one
    /// for a stream holding surfaces, else any number.
    fn window_frames(&self, s: usize) -> usize {
        match self.surface_cap {
            Some(c) if self.surfaces[s] => c - 1,
            _ => usize::MAX,
        }
    }

    /// Stream `s`'s window: the frames ahead of the playhead, nearest
    /// first, while within `ahead`, half the budget and the surface cap
    /// less one, and the nearest whatever.
    fn window(&self, held: &Held, s: usize) -> BTreeSet<i64> {
        let limit = self.playhead.checked_add(self.ahead).unwrap();
        let mut out = BTreeSet::new();
        let mut bytes = 0;
        for (&(_, k), &b) in held.range((s, 0)..(s + 1, 0)) {
            if at(k) <= self.playhead {
                continue;
            }
            bytes += b;
            if !out.is_empty()
                && (at(k) > limit || bytes > self.cap() || out.len() >= self.window_frames(s))
            {
                break;
            }
            out.insert(k);
        }
        out
    }

    /// The streams holding more frames than the surface cap, in order.
    fn over_cap(&self, held: &Held) -> Vec<usize> {
        let Some(cap) = self.surface_cap else {
            return Vec::new();
        };
        (0..STREAMS)
            .filter(|&s| self.surfaces[s] && held.range((s, 0)..(s + 1, 0)).count() > cap)
            .collect()
    }

    fn current(&self, held: &Held, s: usize) -> Option<i64> {
        held.range((s, 0)..(s + 1, 0))
            .map(|(&(_, k), _)| k)
            .rfind(|&k| at(k) <= self.playhead)
    }

    /// Whether frame `k` of `bytes`, ahead of the playhead and not held,
    /// would be let in.
    fn admits(&self, held: &Held, s: usize, k: i64, bytes: u64) -> bool {
        let nearer: Vec<u64> = held
            .range((s, 0)..(s, k))
            .filter(|&(&(_, j), _)| at(j) > self.playhead)
            .map(|(_, &b)| b)
            .collect();
        let limit = self.playhead.checked_add(self.ahead).unwrap();
        nearer.is_empty()
            || (at(k) <= limit
                && nearer.iter().sum::<u64>() + bytes <= self.cap()
                && nearer.len() < self.window_frames(s))
    }

    /// What is left of `held` once the rules have evicted down to the
    /// budget and the surface cap: the frame farthest behind its stream's
    /// current frame goes first, whichever stream it is in (the lower
    /// stream on a tie), and only when none is left the frame farthest
    /// past its stream's window (the higher stream on a tie). Over the
    /// cap, the same of the first stream over it that has one to evict.
    /// Current frames, windows and pinned frames stay.
    fn shrink(&self, held: &Held) -> Held {
        let mut left = held.clone();
        loop {
            let pick = if left.values().sum::<u64>() > self.budget {
                self.victim(&left, &(0..STREAMS).collect::<Vec<_>>())
            } else {
                self.over_cap(&left)
                    .into_iter()
                    .find_map(|s| self.victim(&left, &[s]))
            };
            match pick {
                Some((k, s)) => left.remove(&(s, k)),
                None => break,
            };
        }
        left
    }

    /// The frame the rules evict next among `streams`' frames.
    fn victim(&self, left: &Held, streams: &[usize]) -> Option<(i64, usize)> {
        let behind = streams
            .iter()
            .copied()
            .filter_map(|s| {
                let current = self.current(left, s)?;
                let k = left
                    .range((s, 0)..(s, current))
                    .map(|(&(_, k), _)| k)
                    .find(|&k| !self.pinned(s, k))?;
                Some((k, s))
            })
            .min();
        let past = || {
            streams
                .iter()
                .copied()
                .filter_map(|s| {
                    let window = self.window(left, s);
                    let k = left
                        .range((s, 0)..(s + 1, 0))
                        .rev()
                        .map(|(&(_, k), _)| k)
                        .take_while(|&k| at(k) > self.playhead && !window.contains(&k))
                        .find(|&k| !self.pinned(s, k))?;
                    Some((k, s))
                })
                .max()
        };
        behind.or_else(past)
    }
}

/// Every check after a step. `start` is what the cache held when it
/// began to evict: what it held before, with the frame the step offered
/// when it took it in. `inserted` is that frame, when the step offered
/// one, and whether its stream was new to the cache. `moved`: the step
/// moved the playhead, the budget or the streams. `evicts`: the step
/// evicts by the rules (all but a playhead move, a frame turned away and
/// letting go of a frame not pinned).
fn check(
    c: &FrameCache,
    m: &mut Model,
    (before, start, after): (&Held, &Held, &Held),
    inserted: Option<(usize, i64, bool)>,
    moved: bool,
    evicts: bool,
) -> Result<(), TestCaseError> {
    let s = c.stats();
    // Bytes and frames are counted exactly, and never pass the budget
    // but by the pinned frames.
    prop_assert_eq!(s.bytes, after.values().sum::<u64>());
    prop_assert_eq!(s.frames, after.len());
    let pinned = m.pinned_bytes(after);
    prop_assert!(
        s.bytes <= s.budget + pinned,
        "{} > {} and {} pinned",
        s.bytes,
        s.budget,
        pinned
    );
    // Frames holding a surface are counted, and never pass the cap but
    // by a pinned frame.
    let surfaces = |st: usize| after.range((st, 0)..(st + 1, 0)).count();
    let counted: usize = (0..STREAMS)
        .filter(|&st| m.surfaces[st])
        .map(surfaces)
        .sum();
    prop_assert_eq!(s.surfaces, counted);
    if let Some(cap) = m.surface_cap {
        for st in (0..STREAMS).filter(|&st| m.surfaces[st]) {
            let pin = m
                .pins
                .get(&st)
                .is_some_and(|&k| after.contains_key(&(st, k)));
            prop_assert!(
                surfaces(st) <= cap + usize::from(pin),
                "stream {} holds {} surfaces, over its cap of {}",
                st,
                surfaces(st),
                cap
            );
        }
    }
    // The frames evicted are the ones the rules pick, in their order, and
    // no more than the budget and the cap need. A playhead move evicts
    // nothing, so over the budget or the cap by a pinned frame the cache
    // may keep, until the next step that evicts, frames the move left to
    // the rules: only then do they differ.
    let kept = m.shrink(start);
    let over = s.bytes > s.budget || !m.over_cap(after).is_empty();
    let lazy = !evicts && start == after && over;
    prop_assert!(
        kept == *after || lazy,
        "the rules keep {:?} of {:?}",
        kept.keys().collect::<Vec<_>>(),
        start.keys().collect::<Vec<_>>()
    );
    // A frame in the window, or the one at the playhead, stays unless the
    // playhead, the budget or the streams moved, or a frame nearer the
    // playhead came in.
    if !moved {
        for st in 0..STREAMS {
            let mut kept: Vec<i64> = m.window(before, st).into_iter().collect();
            kept.extend(m.current(before, st));
            for k in kept {
                let excused = match inserted {
                    // A new stream halves each stream's window; a frame
                    // nearer the playhead pushes the farthest out of it,
                    // and a newer one at or before the playhead takes over
                    // as the frame shown.
                    Some((is, ik, new_stream)) => {
                        new_stream
                            || (is == st && at(ik) > m.playhead && ik < k)
                            || (is == st && at(ik) <= m.playhead && ik > k)
                    }
                    None => false,
                };
                prop_assert!(
                    after.contains_key(&(st, k)) || excused,
                    "frame {} of stream {} evicted from the window or the playhead",
                    k,
                    st
                );
            }
        }
    }
    // Runs: forget the runs of frames no longer held.
    m.runs.retain(|key, _| after.contains_key(key));
    // Links are exactly the shared runs of adjacent frames held.
    for &(st, k) in after.keys() {
        let shared = |j: i64| {
            let (a, b) = (m.runs.get(&(st, k)), m.runs.get(&(st, j)));
            a.zip(b).is_some_and(|(a, b)| !a.is_disjoint(b))
        };
        let next = c.next_after(st, at(k)).map(|f| index(&f));
        prop_assert_eq!(
            next,
            shared(k + 1).then_some(k + 1),
            "next of {} in {}",
            k,
            st
        );
        let prev = c.prev_before(st, at(k)).map(|f| index(&f));
        prop_assert_eq!(
            prev,
            shared(k - 1).then_some(k - 1),
            "prev of {} in {}",
            k,
            st
        );
        // Shown at a time inside frame k's interval: frame k, when the
        // frame after it is linked.
        let inside = half(2 * k + 1);
        let shown = c.frame_at(st, inside).map(|f| index(&f));
        prop_assert_eq!(shown, shared(k + 1).then_some(k));
    }
    Ok(())
}

/// Offer frame `k` of stream `s` in run `run`, and check what came of it.
fn offer(
    c: &FrameCache,
    m: &mut Model,
    sizes: &[u64],
    (s, k, run): (usize, i64, u64),
) -> Result<Insert, TestCaseError> {
    let before = held(c);
    let bytes = sizes[s * FRAMES as usize + k as usize];
    let new_stream = m.seen.insert(s);
    let was_held = before.contains_key(&(s, k));
    let ahead = at(k) > m.playhead;
    let pinned = m.pinned(s, k);
    let admitted = was_held || !ahead || pinned || m.admits(&before, s, k, bytes);
    // Places follow the frame index, so that a run's places that follow
    // on are frames that follow on.
    let r = c.try_insert(
        s,
        frame_on(k, run, k as u64 + 100, bytes as usize, m.surfaces[s]),
    );
    let after = held(c);
    match r {
        Insert::Full => {
            prop_assert!(!admitted, "frame {} turned away though it fits", k);
            prop_assert_eq!(&before, &after);
        }
        Insert::Stored | Insert::Known => {
            prop_assert!(admitted, "frame {} let in past the window", k);
            prop_assert!(after.contains_key(&(s, k)));
            prop_assert_eq!(r == Insert::Known, was_held);
            m.runs.entry((s, k)).or_default().insert(run);
        }
        Insert::Dropped => {
            // Not pinned, and behind the playhead with nothing farther
            // behind to make room; or held already, in a cache a playhead
            // move left over its budget or the surface cap, and the next
            // to go by the rules (which `check` holds the eviction to).
            let over = before.values().sum::<u64>() > m.budget || !m.over_cap(&before).is_empty();
            prop_assert!(
                !pinned && if was_held { over } else { !ahead },
                "frame {} dropped",
                k
            );
            prop_assert!(!after.contains_key(&(s, k)));
        }
        // No group here, and `try_insert` waits for nothing.
        Insert::Stopped | Insert::Resync { .. } => prop_assert!(false, "{:?}", r),
    }
    let mut start = before.clone();
    if r != Insert::Full {
        start.insert((s, k), bytes);
    }
    check(
        c,
        m,
        (&before, &start, &after),
        Some((s, k, new_stream)),
        false,
        // A frame turned away evicts nothing.
        r != Insert::Full,
    )?;
    Ok(r)
}

proptest! {
    #[test]
    fn the_cache_keeps_its_rules(
        budget in 2 * STREAMS as u64 * MAX_BYTES..2048,
        ahead_frames in 0..12i64,
        sizes in proptest::collection::vec(1..=MAX_BYTES, FRAMES as usize * STREAMS),
        ops in proptest::collection::vec(op(), 1..40),
        surface_cap in proptest::option::of(2..8usize),
        surfaces in any::<[bool; STREAMS]>(),
    ) {
        let ahead = at(ahead_frames);
        let c = FrameCache::new(budget, ahead);
        c.set_surface_cap(surface_cap);
        let mut m = Model {
            runs: BTreeMap::new(),
            seen: BTreeSet::new(),
            pins: BTreeMap::new(),
            budget,
            ahead,
            playhead: Time::ZERO,
            surface_cap,
            surfaces,
        };
        for op in ops {
            match op {
                Op::Run { s, from, count, run } => {
                    for k in from..(from + count).min(FRAMES) {
                        if offer(&c, &mut m, &sizes, (s, k, run))? == Insert::Full {
                            break;
                        }
                    }
                }
                Op::One { s, k, run } => {
                    offer(&c, &mut m, &sizes, (s, k, run))?;
                }
                Op::Playhead(k2) => {
                    let before = held(&c);
                    m.playhead = half(k2);
                    c.set_playhead(m.playhead);
                    // Moving the playhead evicts nothing. Over the budget
                    // by a pinned frame, the cache may then hold frames
                    // the rules would now evict, until the next eviction
                    // takes them (in the order `check` holds it to), but
                    // never more bytes than the pinned ones past the
                    // budget.
                    prop_assert_eq!(&before, &held(&c));
                    check(&c, &mut m, (&before, &before, &before), None, true, false)?;
                }
                Op::Budget(b) => {
                    let before = held(&c);
                    m.budget = b;
                    c.set_budget(b);
                    check(&c, &mut m, (&before, &before, &held(&c)), None, true, true)?;
                }
                Op::Clear => {
                    c.clear();
                    m.seen.clear();
                    m.pins.clear();
                    let after = held(&c);
                    prop_assert!(after.is_empty());
                    check(&c, &mut m, (&Held::new(), &Held::new(), &after), None, true, true)?;
                }
                Op::Pin { s, k, run } => {
                    let before = held(&c);
                    let bytes = sizes[s * FRAMES as usize + k as usize];
                    let new_stream = m.seen.insert(s);
                    let was_held = before.contains_key(&(s, k));
                    m.pins.insert(s, k);
                    let r = c.pin(s, frame_on(k, run, k as u64 + 100, bytes as usize, m.surfaces[s]), &StopToken::never());
                    let after = held(&c);
                    // Held, past the window and the budget too.
                    prop_assert!(after.contains_key(&(s, k)), "pinned frame {} not held", k);
                    prop_assert_eq!(r, if was_held { Insert::Known } else { Insert::Stored });
                    m.runs.entry((s, k)).or_default().insert(run);
                    let mut start = before.clone();
                    start.insert((s, k), bytes);
                    check(&c, &mut m, (&before, &start, &after), Some((s, k, new_stream)), false, true)?;
                }
                Op::Unpin { s, k } => {
                    let before = held(&c);
                    // Letting go of a frame that isn't the one pinned
                    // does nothing, and evicts nothing.
                    let pinned = m.pinned(s, k);
                    if pinned {
                        m.pins.remove(&s);
                    }
                    c.unpin(s, at(k));
                    let after = held(&c);
                    if !pinned {
                        prop_assert_eq!(&before, &after);
                    }
                    check(&c, &mut m, (&before, &before, &after), None, true, pinned)?;
                }
            }
        }
    }
}
