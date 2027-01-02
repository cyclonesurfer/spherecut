//! The engine's rules (M1 plan sections 8.2 to 8.4 and 12.1), on
//! lavapipe and a `ManualClock` wherever wall time would make a test
//! flaky: the presenter shows the latest frame at or before the clock
//! with a variable frame rate; hitches are intervals over 1.5 times the
//! median; frames passed over while playing are counted as dropped,
//! but those a display slower than the clip passes over as skipped; a
//! decoder that falls behind catches up without making the frames it
//! passes; a slot is reused only once nothing else holds its frame; a
//! seek keeps the frame on screen until the new one is ready and frees
//! the old run's slots; steps follow runs both ways, go on from where a
//! seek (keyframe ones included) or step on its way lands, and instant
//! ones from each other before a present; the A/V offset moves the frame only while playing; two
//! streams seek, step and play on three slots, with the second's decoder
//! behind, and seek with one failing while its next frame holds the
//! third slot; a keyframe seek back with the cache full lands on its
//! keyframe, on one stream and on two streams on three slots, where a
//! seek while playing plays on without waiting out its preroll's limit;
//! a file whose streams all failed never plays, and a play asked for
//! while they were opening is taken back once they fail; each stream's decode
//! times are kept apart; a seek
//! back, as at a loop, leaves the frames held from before it out of the
//! slots and starts the clock once the next two frames are Ready, or at
//! once at the last frame; the clock run past the end stops on the last
//! frame, which comes up once it is uploaded, or a frame before the
//! container's duration before decoding reached the end; after the end,
//! a seek or a step the cache answers plays on past the run it lands
//! in, on one stream and on two, while one in the run that reaches the
//! end stays ended; a fallback
//! reaches the snapshot, from a fault and from `Auto` picking
//! Vulkan on lavapipe; the audio seam holds playback for its preroll;
//! and a 5.7K source plays inside a 256 MiB cache.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use spherecut_core::{Clock, FrameRate, ManualClock, Rational, StopToken, Time};
use spherecut_media::HwDevice;
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioDecode, AudioRequest, DecodeMode, DecodePath, DecodeStats, DecoderEvent, Fallback,
    FallbackReason, Fault, FaultPlan, FfmpegBackend, HwKind, MediaBackend, NextFrame, SeekMode,
    SeekOutcome, VaapiDrain, VideoDecode, VideoRequest, VideoStreamInfo,
};
use spherecut_media::decode::open_hw_device;
use spherecut_media::doctor::CheckResult;
use spherecut_media::mp4::TrackTiming;
use spherecut_media::probe::{ProbeError, ProbeReport};
use spherecut_playback::{
    AudioOutput, AudioOutputFactory, CacheBudget, Counter, DecoderPreference, DrainWaits,
    HwDecodeCheck, HwPromise, HwSupport, LockSpec, LockStatus, PREROLL_FRAMES, PerfStats, PlaySpan,
    PlayState, Player, PlayerConfig, PlayerError, PlayerEvent, PlayerParts, PlayerThreads,
    Presented, SlotState, Stage, StreamStatus, VAAPI_DRAIN_ENV, vaapi_drain_from_env,
};
use spherecut_render::readback::read_texture;
use spherecut_synth::fake::{SyntheticBackend, SyntheticClip, frame_index};
use spherecut_synth::media::{self, Codec, Gop, Spec, VFR_TIMESCALE, vfr_ticks};
use spherecut_testkit::control::must_fail;

use common::pacing;
use common::{gpu, player, pts, snapshot, until};

const RATE: FrameRate = FrameRate::FPS_30;
const WAIT: Duration = Duration::from_secs(20);

fn at(k: i64) -> Time {
    RATE.frame_to_time(k).unwrap()
}

fn config(mib: u64) -> PlayerConfig {
    PlayerConfig {
        cache: CacheBudget::Bytes(mib << 20),
        decoder: DecoderPreference::Software,
        ..PlayerConfig::default()
    }
}

fn clip(frames: u64) -> SyntheticBackend {
    SyntheticBackend::new(SyntheticClip {
        frames,
        ..SyntheticClip::default()
    })
}

/// Present until stream 0 shows the frame at `at(k)` (frame `k` of a
/// constant 30 fps), failing after [`WAIT`]; every frame shown on the
/// way must be at or before the clock. What changed on the way goes into
/// `seen`.
fn show_seen(player: &Player, k: i64, seen: &mut Vec<Time>) -> Presented {
    until(WAIT, || {
        let p = player.present(Instant::now())?;
        for f in &p.frames {
            assert!(
                f.frame.time <= p.time,
                "{:?} shown at {:?}",
                f.frame,
                p.time
            );
        }
        let t = p.frames[0].frame.time;
        if seen.last() != Some(&t) {
            seen.push(t);
        }
        (t == at(k)).then_some(p)
    })
    .unwrap_or_else(|| {
        panic!(
            "frame {k} never came up: {:?}",
            player.present(Instant::now()).map(|p| pts(&p))
        )
    })
}

fn show(player: &Player, k: i64) -> Presented {
    show_seen(player, k, &mut Vec::new())
}

/// Opened and showing its first frame.
fn opened(
    backend: impl MediaBackend + 'static,
    clock: Arc<ManualClock>,
    config: PlayerConfig,
) -> Player {
    let player = player(backend, clock, config);
    player.open("clip.synthetic".into());
    show(&player, 0);
    player
}

/// A test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("engine-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        TempDir(d)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn the_presenter_shows_the_latest_frame_at_or_before_the_clock() {
    // A true VFR clip: frames last 1/30 to 1/15 s, in no short period.
    let dir = TempDir::new("vfr");
    let path = media::write(
        &Spec {
            name: "vfr".into(),
            vfr: true,
            frames: 24,
            ..Spec::default()
        },
        &dir.0,
    )
    .unwrap();
    let tick = |n: i64| Time(Rational::new(n, VFR_TIMESCALE).unwrap());
    let starts: Vec<i64> = (0..24u32)
        .scan(0, |t, i| {
            let s = *t;
            *t += vfr_ticks(i);
            Some(s)
        })
        .collect();
    let clock = Arc::new(ManualClock::new(tick(3000)));
    let player = player(FfmpegBackend::new(), clock.clone(), config(64));
    player.open(path);
    let first = show(&player, 0);
    let base = first.frames[0].frame.pts;
    player.play();
    // The clock at each frame's start, inside it, and a tick before the
    // next: always that frame.
    for k in 0..23usize {
        let (s, next) = (starts[k], starts[k + 1]);
        for t in [s, (s + next) / 2, next - 1] {
            clock.set(tick(t), Instant::now());
            let p = until(WAIT, || {
                let p = player.present(Instant::now())?;
                let f = &p.frames[0].frame;
                assert!(
                    f.time <= tick(t),
                    "frame at {:?} shown at {:?}",
                    f.time,
                    tick(t)
                );
                (f.time == tick(s)).then_some(p)
            });
            assert!(p.is_some(), "frame {k} never came up at tick {t}");
        }
    }
    assert_eq!(snapshot(&player).state, PlayState::Playing);
    common::join(player);
    let _ = base;
}

#[test]
fn frames_passed_over_while_playing_count_as_dropped() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(120), clock.clone(), config(64));
    player.play();
    // Two frames a step, with the frame two on uploaded before the clock
    // moves: each step passes one over. Three frames a step after that,
    // without waiting: the frames between may come up first, and what is
    // counted must be what was passed.
    let mut seen = vec![at(0)];
    for k in (2..=40).step_by(2) {
        // Presenting meanwhile, as a GUI does every frame: a playhead the
        // cache's lock was too busy for reaches it at the next present,
        // and the upload thread picks the frames to upload around the
        // playhead (D34). The clock stays on k - 2, so no frame changes.
        until(WAIT, || {
            let _ = player.present(Instant::now());
            let views = player.slots().views();
            views.iter().any(|v| v.frame.time == at(k)).then_some(())
        })
        .unwrap_or_else(|| {
            panic!(
                "the frame two on, {k}, never came up; the cache's playhead is {:?}",
                player.cache().playhead()
            )
        });
        clock.set(at(k), Instant::now());
        show_seen(&player, k, &mut seen);
    }
    assert_eq!(seen.len(), 21, "{seen:?}");
    assert_eq!(player.perf().count(Counter::Dropped), 20);
    for k in (43..=70).step_by(3) {
        clock.set(at(k), Instant::now());
        show_seen(&player, k, &mut seen);
    }
    let frames: Vec<i64> = seen
        .iter()
        .map(|&t| {
            RATE.time_to_frame(t, spherecut_core::Rounding::Floor)
                .unwrap()
        })
        .collect();
    let passed: i64 = frames.windows(2).map(|w| w[1] - w[0] - 1).sum();
    eprintln!("shown {frames:?}: {passed} passed over");
    assert_eq!(player.perf().count(Counter::Dropped), passed as u64);
    // Not painted (the window hidden): frames passed over aren't dropped.
    player.set_painted(false);
    for k in (73..=82).step_by(3) {
        clock.set(at(k), Instant::now());
        show_seen(&player, k, &mut seen);
    }
    assert_eq!(player.perf().count(Counter::Dropped), passed as u64);
    // Painted again: what is passed over from the frame shown last.
    player.set_painted(true);
    let from = seen.len() - 1;
    clock.set(at(88), Instant::now());
    show_seen(&player, 88, &mut seen);
    let index = |t: &Time| {
        RATE.time_to_frame(*t, spherecut_core::Rounding::Floor)
            .unwrap()
    };
    let later: i64 = seen[from..]
        .windows(2)
        .map(|w| index(&w[1]) - index(&w[0]) - 1)
        .sum();
    assert_eq!(
        player.perf().count(Counter::Dropped),
        (passed + later) as u64
    );
    common::join(player);
}

#[test]
fn hitches_are_intervals_over_one_and_a_half_times_the_median() {
    // A steady UI at 12.5 fps, slower than the present latency's 50 ms
    // cap, has no hitches; a frame that takes 200 ms is one.
    let player = player(
        clip(30),
        Arc::new(ManualClock::new(RATE.frame_duration())),
        config(64),
    );
    let start = Instant::now();
    let mut now = start;
    for _ in 0..40 {
        now += Duration::from_millis(80);
        let _ = player.present(now);
    }
    assert_eq!(player.perf().count(Counter::Hitches), 0);
    now += Duration::from_millis(200);
    let _ = player.present(now);
    for _ in 0..10 {
        now += Duration::from_millis(80);
        let _ = player.present(now);
    }
    assert_eq!(player.perf().count(Counter::Hitches), 1);
    common::join(player);
}

#[test]
fn frames_are_dropped_only_while_playing() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(120), clock.clone(), config(64));
    // Paused, a seek or a step far on drops nothing.
    player.seek(at(40), SeekMode::Exact);
    show(&player, 40);
    player.step(5);
    show(&player, 45);
    assert_eq!(player.perf().count(Counter::Dropped), 0);
    common::join(player);
}

/// A 120 fps clip played with a present every `interval`, at instants
/// given (so that the median present interval is `interval`): the clock
/// moved on 2 frames before each of 60 presents, once the frame there is
/// Ready in a slot, then a stall, one present 4 intervals on with the
/// clock 8 frames on, once the next 3 frames are Ready. The frames shown,
/// and the skipped and dropped counts after the 60 presents and after the
/// stall.
fn at_a_cadence(interval: Duration) -> (Vec<i64>, [(u64, u64); 2]) {
    let rate = FrameRate::new(Rational::from_integer(120)).unwrap();
    let at = |k: i64| rate.frame_to_time(k).unwrap();
    let backend = SyntheticBackend::new(SyntheticClip {
        rate,
        frames: 240,
        ..SyntheticClip::default()
    });
    let clock = Arc::new(ManualClock::new(rate.frame_duration()));
    let player = player(
        backend,
        clock.clone(),
        PlayerConfig {
            gpu_slots: 6,
            ..config(64)
        },
    );
    player.open("clip.synthetic".into());
    let first = until(WAIT, || {
        (pts(&player.present(Instant::now())?) == [0]).then_some(())
    });
    assert!(first.is_some(), "frame 0 never came up");
    // More presents than the median is taken over, all `interval` apart.
    let mut now = Instant::now();
    for _ in 0..40 {
        now += interval;
        let _ = player.present(now);
    }
    let epoch = snapshot(&player).epoch;
    let ready = |k: i64| {
        let up = until(WAIT, || {
            let views = player.slots().views();
            views
                .iter()
                .any(|v| v.state == SlotState::Ready && v.frame.epoch == epoch && v.frame.pts == k)
                .then_some(())
        });
        assert!(up.is_some(), "frame {k} never went up");
    };
    // A present gives the cache its playhead only if the cache's lock is
    // free: presented again at the same instant until it has it, as the
    // next UI frame would, the upload thread then frees the slots behind
    // it. The few zero intervals this adds leave the median as it is.
    let present = |now: Instant, k: i64| {
        let p = player.present(now).expect("a frame presented");
        let given = until(WAIT, || {
            (player.cache().playhead() == at(k))
                .then_some(())
                .or_else(|| player.present(now).and(None))
        });
        assert!(given.is_some(), "the playhead never reached {k}");
        p
    };
    let perf = player.perf().clone();
    let counts = || (perf.count(Counter::Skipped), perf.count(Counter::Dropped));
    player.play();
    let mut shown = vec![0];
    for k in (2..=120).step_by(2) {
        ready(k);
        clock.set(at(k), now);
        now += interval;
        shown.push(pts(&present(now, k))[0]);
    }
    let steady = counts();
    for k in 121..=123 {
        ready(k);
    }
    clock.set(at(128), now);
    now += interval * 4;
    let p = player.present(now).expect("a frame presented");
    shown.push(pts(&p)[0]);
    let stalled = counts();
    common::join(player);
    (shown, [steady, stalled])
}

/// The frames a display slower than the clip passes over are skipped,
/// not dropped: a 120 fps clip presented at 60 Hz shows every other
/// frame, and the 60 frames a second it passes over are skipped, none
/// dropped. A stall still drops what it passes over beyond the one frame
/// a present skips. Its control, the same presents at 120 Hz, counts
/// each frame passed over as dropped, since nothing then is the
/// cadence's.
#[test]
fn frames_a_slower_display_passes_over_are_skipped_not_dropped() {
    let (shown, [steady, stalled]) = at_a_cadence(Duration::from_nanos(16_666_667));
    let stall = shown.last().copied().unwrap();
    assert_eq!(
        shown[..61],
        (0..=120).step_by(2).collect::<Vec<i64>>()[..],
        "{shown:?}"
    );
    assert_eq!(steady, (60, 0));
    // The stall passed over at least two frames: one skipped, the rest
    // dropped.
    assert!((123..=128).contains(&stall), "{shown:?}");
    let passed = (stall - 121) as u64;
    assert_eq!(stalled, (61, passed - 1));
    assert!(stalled.1 >= 1);
    // Control: at 120 Hz, the same frames passed over are dropped.
    let (shown, [steady, _]) = at_a_cadence(Duration::from_nanos(8_333_333));
    assert_eq!(shown.len(), 62);
    let dropped = must_fail("presents at 120 Hz", is(steady, &(60, 0)));
    assert_eq!(dropped, (0, 60));
}

/// `got`, if it is `want`; else the error.
fn is<T: PartialEq + std::fmt::Debug>(got: T, want: &T) -> Result<(), T> {
    if got == *want { Ok(()) } else { Err(got) }
}

#[test]
fn a_keyframe_seek_shows_the_keyframe_at_its_own_time() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    // A keyframe every 8: the keyframe for frame 45 is 40, and the cache
    // holds nothing past the first window.
    let player = opened(clip(120), clock.clone(), config(64));
    player.seek(at(45), SeekMode::Keyframe);
    show(&player, 40);
    let snap = snapshot(&player);
    assert_eq!(snap.clock, at(40));
    assert_eq!(
        snap.streams[0].landed.unwrap().exactness,
        Some(spherecut_media::backend::Exactness::KeyframeOnly)
    );
    // Playing goes on from it, dropping nothing.
    player.play();
    clock.set(at(41), Instant::now());
    show(&player, 41);
    assert_eq!(player.perf().count(Counter::Dropped), 0);
    common::join(player);
}

#[test]
fn a_decoder_that_falls_behind_catches_up_without_making_the_frames_it_passes() {
    let backend = SyntheticBackend::new(SyntheticClip {
        frames: 600,
        keyint: 1000,
        frame_cost: Duration::from_millis(2),
        ..SyntheticClip::default()
    });
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(backend, clock.clone(), config(64));
    // Let it decode ahead as far as its window (1 s) while paused.
    until(WAIT, || {
        let held = player.cache().held();
        (held.len() >= 30).then_some(())
    })
    .expect("the window ahead never filled");
    player.play();
    // The clock leaps 10 s on: the decoder is 270 frames behind it.
    clock.set(at(300), Instant::now());
    show(&player, 300);
    let dropped = player.perf().count(Counter::DecodeDropped);
    let held: Vec<u64> = player
        .cache()
        .held()
        .iter()
        .map(|(_, f)| frame_index(f).unwrap())
        .collect();
    eprintln!("decode-dropped {dropped}, held {held:?}");
    // Catching up from the frame after the window's last to 300 made
    // none of the frames between.
    let last_ahead = held.iter().copied().filter(|&i| i < 300).max().unwrap();
    assert!(last_ahead < 60, "{held:?}");
    assert!(
        held.iter().all(|&i| i <= last_ahead || i >= 300),
        "frames passed over were made: {held:?}"
    );
    assert_eq!(dropped, 300 - last_ahead - 1);
    common::join(player);
}

#[test]
fn a_slot_is_reused_only_once_nothing_else_holds_its_frame() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(120), clock.clone(), config(64));
    let p = show(&player, 0);
    let held = p.frames[0].gpu.clone();
    let slot = p.frames[0].slot;
    drop(p);
    let read = |gpu_frame: &spherecut_render::GpuFrame| {
        let t = read_texture(gpu(), gpu_frame.plane_texture(0).unwrap(), 0).unwrap();
        u64::from_le_bytes(t.data[..8].try_into().unwrap())
    };
    assert_eq!(read(&held), 0);
    player.play();
    // Twenty frames on, through four slots: the held one is freed, and
    // never written.
    for k in 1..=20 {
        clock.set(at(k), Instant::now());
        show(&player, k);
    }
    let state = player.slots().state(slot);
    assert_eq!(state, Some(SlotState::Free), "slot {slot}");
    assert_eq!(player.slots().holders(slot), Some(2));
    assert_eq!(read(&held), 0, "a held slot was written");
    assert!(player.perf().count(Counter::FramesUploaded) >= 20);
    // Let go, it is used again.
    drop(held);
    let mut reused = false;
    for k in 21..=40 {
        clock.set(at(k), Instant::now());
        show(&player, k);
        reused |= player.slots().state(slot) != Some(SlotState::Free);
    }
    assert!(reused, "slot {slot} was never used again");
    common::join(player);
}

#[test]
fn a_seek_keeps_the_frame_up_until_the_new_one_is_ready_and_frees_the_old_run() {
    // 30 ms a frame from a keyframe 8 back: a seek takes a while.
    let backend = SyntheticBackend::new(SyntheticClip {
        frames: 300,
        keyint: 8,
        frame_cost: Duration::from_millis(30),
        ..SyntheticClip::default()
    });
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(backend, clock.clone(), config(64));
    player.play();
    for k in 1..=3 {
        clock.set(at(k), Instant::now());
        show(&player, k);
    }
    player.seek(at(207), SeekMode::Exact);
    let start = Instant::now();
    let mut during = Vec::new();
    let landed = until(WAIT, || {
        let p = player.present(Instant::now());
        let shown = p.as_ref().map(pts);
        during.push(shown.clone());
        (shown == Some(vec![207])).then_some(start.elapsed())
    });
    let landed = landed.expect("the seek never landed");
    eprintln!("landed after {landed:?}");
    // Until then, the frame on screen stayed: no black flash.
    assert!(during.len() > 1);
    for s in &during[..during.len() - 1] {
        assert_eq!(s.as_deref(), Some(&[3][..]), "{during:?}");
    }
    // The old run's slots are freed for the new one's frames.
    let settled = until(WAIT, || {
        let _ = player.present(Instant::now());
        let views = player.slots().views();
        views.iter().all(|v| v.frame.time >= at(206)).then_some(())
    });
    assert!(settled.is_some(), "{:?}", player.slots().views());
    // Playback goes on from there.
    clock.set(at(209), Instant::now());
    show(&player, 209);
    common::join(player);
}

#[test]
fn a_step_past_the_window_ahead_lands() {
    // A window of a third of a second, 10 frames, and a decoder that takes
    // 10 ms a frame: a step of 40 goes well past the window, and the
    // worker moves the playhead as it goes, so its frames never wait for
    // room. The presenter must leave the playhead to it meanwhile, though
    // the clock stood between frames, where the presenter last put it.
    let backend = SyntheticBackend::new(SyntheticClip {
        frames: 120,
        frame_cost: Duration::from_millis(10),
        ..SyntheticClip::default()
    });
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(
        backend,
        clock.clone(),
        PlayerConfig {
            ahead: Duration::from_millis(333),
            ..config(64)
        },
    );
    // The window filled while paused, so playing to frame 5 needs no
    // catching up.
    until(WAIT, || (player.cache().held().len() >= 10).then_some(()))
        .expect("the window ahead never filled");
    player.play();
    let between = Time(Rational::new(11, 60).unwrap());
    clock.set(between, Instant::now());
    show(&player, 5);
    player.pause();
    let _ = player.present(Instant::now());
    player.step(40);
    // The worker is past the window before the presenter looks again:
    // the window from frame 5 ends at frame 15, and the cache holds a
    // frame after it once the worker has decoded past it.
    until(WAIT, || {
        let held = player.cache().held();
        held.iter().any(|(_, f)| f.time > at(15)).then_some(())
    })
    .expect("the step never decoded past the window");
    show(&player, 45);
    player.step(-35);
    show(&player, 10);
    assert_eq!(snapshot(&player).state, PlayState::Paused);
    common::join(player);
}

#[test]
fn steps_follow_runs_both_ways() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(120), clock.clone(), config(64));
    // The frame after the one shown comes up while paused, so a step to
    // it is instant: no request reaches the worker.
    let requests = |player: &Player| snapshot(player).streams[0].seeks.started;
    until(WAIT, || {
        player
            .slots()
            .views()
            .iter()
            .any(|v| v.frame.pts == 1 && v.state == SlotState::Ready)
            .then_some(())
    })
    .expect("the frame after never came up");
    let before = until(WAIT, || {
        let s = snapshot(&player);
        (s.state == PlayState::Paused).then(|| s.streams[0].seeks.started)
    })
    .unwrap();
    player.step(1);
    show(&player, 1);
    player.step(-1);
    show(&player, 0);
    assert_eq!(
        requests(&player),
        before,
        "an instant step went to the worker"
    );
    // Farther, through the cache's links.
    player.step(5);
    show(&player, 5);
    player.step(-2);
    show(&player, 3);
    // Back from a seek into the cache.
    player.seek(at(20), SeekMode::Exact);
    show(&player, 20);
    player.step(-1);
    show(&player, 19);
    // Back from a seek past what the cache holds: decoded.
    player.seek(at(100), SeekMode::Exact);
    show(&player, 100);
    player.step(-3);
    show(&player, 97);
    assert_eq!(snapshot(&player).state, PlayState::Paused);
    common::join(player);
}

#[test]
fn a_step_while_a_seek_or_step_is_on_its_way_goes_on_from_where_it_lands() {
    // 30 ms a frame: each request below is still on its way when the
    // next comes, as when a key follows a click or repeats.
    let backend = SyntheticBackend::new(SyntheticClip {
        frames: 240,
        frame_cost: Duration::from_millis(30),
        ..SyntheticClip::default()
    });
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(backend, clock, config(64));
    // From the seek's frame, which never shows: the step superseded it.
    player.seek(at(207), SeekMode::Exact);
    player.step(1);
    let mut seen = Vec::new();
    show_seen(&player, 208, &mut seen);
    assert_eq!(seen, [at(0), at(208)]);
    // A step's frames add to those of the step on its way.
    player.step(5);
    player.step(5);
    show(&player, 218);
    // And come back to the seek's frame.
    player.seek(at(230), SeekMode::Exact);
    player.step(1);
    player.step(-1);
    show(&player, 230);
    let s = snapshot(&player);
    assert_eq!((s.state, s.clock), (PlayState::Paused, at(230)));
    common::join(player);
}

#[test]
fn a_step_while_a_keyframe_seek_is_on_its_way_goes_on_from_its_keyframe() {
    // A keyframe every 8 frames: the seek to 213 lands on 208, so the
    // steps on its way show 210, as they would after it, and not 215.
    let backend = SyntheticBackend::new(SyntheticClip {
        frames: 240,
        frame_cost: Duration::from_millis(30),
        ..SyntheticClip::default()
    });
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(backend, clock, config(64));
    player.seek(at(213), SeekMode::Keyframe);
    player.step(1);
    player.step(1);
    let mut seen = Vec::new();
    show_seen(&player, 210, &mut seen);
    assert_eq!(seen, [at(0), at(210)]);
    common::join(player);
}

#[test]
fn instant_steps_before_a_present_go_on_from_each_other() {
    // Two key events in one UI frame: the second step goes on from the
    // first's frame, though no present came between.
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(120), clock, config(64));
    let ready = |want: &[i64]| {
        until(WAIT, || {
            let views = player.slots().views();
            want.iter()
                .all(|&k| {
                    views
                        .iter()
                        .any(|v| v.frame.pts == k && v.state == SlotState::Ready)
                })
                .then_some(())
        })
        .unwrap_or_else(|| panic!("frames {want:?} never came up"));
    };
    let requests = |player: &Player| snapshot(player).streams[0].seeks.started;
    ready(&[1, 2]);
    let before = until(WAIT, || {
        let s = snapshot(&player);
        (s.state == PlayState::Paused).then(|| s.streams[0].seeks.started)
    })
    .unwrap();
    player.step(1);
    player.step(1);
    show(&player, 2);
    assert_eq!(snapshot(&player).clock, at(2));
    // There and back is where it started.
    ready(&[1, 3]);
    player.step(1);
    player.step(-1);
    let p = show(&player, 2);
    assert!(p.changed, "the steps' frames never showed");
    assert_eq!(snapshot(&player).clock, at(2));
    assert_eq!(
        requests(&player),
        before,
        "an instant step went to the worker"
    );
    common::join(player);
}

#[test]
fn the_av_offset_moves_the_frame_only_while_playing() {
    for offset_ms in [50, -50] {
        let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
        let player = opened(
            clip(120),
            clock.clone(),
            PlayerConfig {
                av_offset_ms: offset_ms,
                ..config(64)
            },
        );
        // Paused, a frame-exact seek's frame stays up, while the upload
        // thread brings the frames beside it up into slots.
        player.seek(at(10), SeekMode::Exact);
        show(&player, 10);
        for _ in 0..100 {
            let p = player.present(Instant::now()).unwrap();
            assert_eq!((pts(&p), p.time), (vec![10], at(10)), "{offset_ms} ms");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(snapshot(&player).clock, at(10));
        // Playing, the frame due the offset after the clock's time.
        player.play();
        let offset = Time(Rational::new(i64::from(offset_ms), 1000).unwrap());
        let p = player.present(Instant::now()).unwrap();
        assert_eq!(
            p.time,
            at(10).checked_add(offset).unwrap(),
            "{offset_ms} ms"
        );
        common::join(player);
    }
}

/// Wait `d`, or until `stop` says to stop: false then.
fn wait_unless_stopped(d: Duration, stop: &StopToken) -> bool {
    let start = Instant::now();
    while start.elapsed() < d {
        if stop.is_stopped() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

/// The synthetic clip, with stream 1's decoder taking `seek` longer a
/// seek and `next` longer a frame: a lens decoder running behind. While
/// `fail` is set, its seeks fail.
#[derive(Debug)]
struct SlowSecond {
    inner: SyntheticBackend,
    seek: Duration,
    next: Duration,
    fail: Arc<AtomicBool>,
}

#[derive(Debug)]
struct SlowVideo {
    inner: Box<dyn VideoDecode>,
    seek: Duration,
    next: Duration,
    fail: Arc<AtomicBool>,
    path: PathBuf,
}

impl VideoDecode for SlowVideo {
    fn info(&self) -> &VideoStreamInfo {
        self.inner.info()
    }

    fn decode_path(&self) -> &DecodePath {
        self.inner.decode_path()
    }

    fn seek(
        &mut self,
        at: Time,
        mode: SeekMode,
        stop: &StopToken,
    ) -> Result<SeekOutcome, MediaError> {
        if !wait_unless_stopped(self.seek, stop) {
            return Ok(SeekOutcome::Stopped);
        }
        if self.fail.load(Ordering::Acquire) {
            return Err(MediaError::Decode {
                path: self.path.clone(),
                reason: "stream 1's seeks fail".into(),
            });
        }
        self.inner.seek(at, mode, stop)
    }

    fn next_frame(&mut self, stop: &StopToken) -> Result<NextFrame, MediaError> {
        if !wait_unless_stopped(self.next, stop) {
            return Ok(NextFrame::Stopped);
        }
        self.inner.next_frame(stop)
    }

    fn catch_up(&mut self, until: Option<Time>) {
        self.inner.catch_up(until);
    }

    fn take_events(&mut self) -> Vec<DecoderEvent> {
        self.inner.take_events()
    }

    fn stats(&self) -> DecodeStats {
        self.inner.stats()
    }
}

impl MediaBackend for SlowSecond {
    fn name(&self) -> &'static str {
        "slow-second"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        let inner = self.inner.open_video(path, req)?;
        Ok(match req.stream {
            Some(1) => Box::new(SlowVideo {
                inner,
                seek: self.seek,
                next: self.next,
                fail: self.fail.clone(),
                path: path.to_path_buf(),
            }),
            _ => inner,
        })
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

/// The synthetic clip, its frames coming `delay_ms` apart once that is
/// set (seeks keep their own cost): a decoder that turns slow when a
/// test says so.
#[derive(Debug)]
struct Slowed {
    inner: SyntheticBackend,
    delay_ms: Arc<AtomicU64>,
}

#[derive(Debug)]
struct SlowedVideo {
    inner: Box<dyn VideoDecode>,
    delay_ms: Arc<AtomicU64>,
}

impl VideoDecode for SlowedVideo {
    fn info(&self) -> &VideoStreamInfo {
        self.inner.info()
    }

    fn decode_path(&self) -> &DecodePath {
        self.inner.decode_path()
    }

    fn seek(
        &mut self,
        at: Time,
        mode: SeekMode,
        stop: &StopToken,
    ) -> Result<SeekOutcome, MediaError> {
        self.inner.seek(at, mode, stop)
    }

    fn next_frame(&mut self, stop: &StopToken) -> Result<NextFrame, MediaError> {
        let delay = Duration::from_millis(self.delay_ms.load(Ordering::Acquire));
        if !wait_unless_stopped(delay, stop) {
            return Ok(NextFrame::Stopped);
        }
        self.inner.next_frame(stop)
    }

    fn catch_up(&mut self, until: Option<Time>) {
        self.inner.catch_up(until);
    }

    fn take_events(&mut self) -> Vec<DecoderEvent> {
        self.inner.take_events()
    }

    fn stats(&self) -> DecodeStats {
        self.inner.stats()
    }
}

impl MediaBackend for Slowed {
    fn name(&self) -> &'static str {
        "slowed"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        Ok(Box::new(SlowedVideo {
            inner: self.inner.open_video(path, req)?,
            delay_ms: self.delay_ms.clone(),
        }))
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

/// The synthetic clip, whose decoders' numbers say that each frame
/// handed out waited 1.5 ms for the pictures queued on a VA-API device,
/// finding 2 surfaces not yet ready, and that one sync failed and one
/// surface was forgotten in all; and that the decoder found no
/// `vaSyncSurface` to call, which no real decoder says beside drains,
/// but the worker counts it apart, once an open. With the drain mode each
/// open asked for.
#[derive(Debug)]
struct Draining {
    inner: SyntheticBackend,
    asked: Arc<Mutex<Vec<VaapiDrain>>>,
}

#[derive(Debug)]
struct DrainingVideo(Box<dyn VideoDecode>);

impl VideoDecode for DrainingVideo {
    fn info(&self) -> &VideoStreamInfo {
        self.0.info()
    }

    fn decode_path(&self) -> &DecodePath {
        self.0.decode_path()
    }

    fn seek(
        &mut self,
        at: Time,
        mode: SeekMode,
        stop: &StopToken,
    ) -> Result<SeekOutcome, MediaError> {
        self.0.seek(at, mode, stop)
    }

    fn next_frame(&mut self, stop: &StopToken) -> Result<NextFrame, MediaError> {
        self.0.next_frame(stop)
    }

    fn catch_up(&mut self, until: Option<Time>) {
        self.0.catch_up(until);
    }

    fn take_events(&mut self) -> Vec<DecoderEvent> {
        self.0.take_events()
    }

    fn stats(&self) -> DecodeStats {
        let s = self.0.stats();
        let n = s.frames_returned;
        DecodeStats {
            last_drain_ms: 1.5,
            last_drain_waited: 2,
            drains: n,
            drain_waited: 2 * n,
            drain_errors: n.min(1),
            drain_overflow: n.min(1),
            drain_unavailable: true,
            ..s
        }
    }
}

impl MediaBackend for Draining {
    fn name(&self) -> &'static str {
        "draining"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        self.asked.lock().unwrap().push(req.vaapi_drain);
        Ok(Box::new(DrainingVideo(self.inner.open_video(path, req)?)))
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

/// Whether `perf` holds the drains of `decoders` of [`Draining`]'s
/// decoders: for each frame handed out, a drain stage sample of 1.5 ms
/// and 2 surfaces waited for; one failed sync, one forgotten surface and
/// one open that found no `vaSyncSurface` a decoder.
fn drained(perf: &PerfStats, decoders: u64) -> bool {
    let frames = perf.summary(Stage::Decode).recorded;
    let drain = perf.summary(Stage::Drain);
    let waits = perf.drain_waits();
    frames > 0
        && drain.recorded == frames
        && drain.max == Some(1.5)
        && waits.frames() == frames
        && waits.percentile(50.0) == Some(2)
        && waits.max() == Some(2)
        && perf.count(Counter::DrainWaited) == 2 * frames
        && perf.count(Counter::DrainErrors) == decoders
        && perf.count(Counter::DrainOverflow) == decoders
        && perf.count(Counter::DrainUnavailable) == decoders
}

/// Whether `perf` holds nothing of a drain: no drain stage sample, no
/// waits and no drain counter.
fn no_drain(perf: &PerfStats) -> bool {
    perf.summary(Stage::Drain).recorded == 0
        && perf.drain_waits() == DrainWaits::default()
        && [
            Counter::DrainWaited,
            Counter::DrainErrors,
            Counter::DrainOverflow,
            Counter::DrainUnavailable,
        ]
        .iter()
        .all(|&c| perf.count(c) == 0)
}

/// A decoder whose numbers say it drained VA-API's queue puts each
/// frame's drain in the drain stage, its waits in the histogram and its
/// failures in the counters; the mode the config asks for reaches each
/// stream's request. The default config asks for `download` with the
/// variable unset, and `off` with `0`; under it a software decode, which
/// never drains, records none of it.
///
/// Controls: the synthetic clip's own decoders, which drain nothing, fail
/// the check of a decoder that drained, and its count of opens that found
/// no `vaSyncSurface` on its own; and the draining decoders' numbers fail
/// the check of one that didn't.
#[test]
fn a_decoder_s_drains_reach_the_drain_stage_and_counters() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let backend = Draining {
        inner: clip(30),
        asked: asked.clone(),
    };
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let draining = PlayerConfig {
        vaapi_drain: VaapiDrain::Download,
        ..config(64)
    };
    let player = player(backend, clock.clone(), draining);
    player.open_streams("two.synthetic".into(), vec![Some(0), Some(1)]);
    lands(&player, &[0, 0]);
    player.seek(at(12), SeekMode::Exact);
    lands(&player, &[12, 12]);
    assert_eq!(*asked.lock().unwrap(), [VaapiDrain::Download; 2]);
    let perf = player.perf().clone();
    assert!(
        drained(&perf, 2),
        "{:?}, {:?}, {:?}",
        perf.summary(Stage::Drain),
        perf.drain_waits(),
        perf.snapshot().counters
    );
    // Download by default: the config reads the variable, which unset
    // (as the tests run, unless someone set it) asks for download, and
    // `0` for none. The environment is only read here, never set.
    assert_eq!(
        PlayerConfig::default().vaapi_drain,
        vaapi_drain_from_env(|k| std::env::var(k).ok())
    );
    if std::env::var_os(VAAPI_DRAIN_ENV).is_none() {
        assert_eq!(PlayerConfig::default().vaapi_drain, VaapiDrain::Download);
    }
    let unset = vaapi_drain_from_env(|_| None);
    assert_eq!(unset, VaapiDrain::Download);
    assert_eq!(vaapi_drain_from_env(|_| Some("0".into())), VaapiDrain::Off);
    // Under the default, a software decode drains nothing.
    let default = PlayerConfig {
        vaapi_drain: unset,
        ..config(64)
    };
    let plain = opened(clip(30), clock, default);
    plain.seek(at(12), SeekMode::Exact);
    show(&plain, 12);
    let none = plain.perf().clone();
    assert!(none.summary(Stage::Decode).recorded > 0);
    assert!(
        no_drain(&none),
        "{:?}, {:?}, {:?}",
        none.summary(Stage::Drain),
        none.drain_waits(),
        none.snapshot().counters
    );
    must_fail(
        "a decoder that drains nothing read as draining",
        drained(&none, 2),
    );
    // The one open of the plain run, under the default drain, found
    // `vaSyncSurface` as far as its decoder says.
    must_fail(
        "a decoder that had vaSyncSurface counted as finding none",
        none.count(Counter::DrainUnavailable) == 1,
    );
    must_fail(
        "the draining decoders read as draining nothing",
        no_drain(&perf),
    );
}

/// A 120-frame clip of 512x256 frames through a cache of about 42, its
/// decoder slowed to `delay_ms` a frame once that is set: opened, played
/// on `clock` to frame 90 (so that the cache holds frames from about 69
/// to 111).
fn played_to_90(clock: &Arc<ManualClock>, delay_ms: &Arc<AtomicU64>) -> Player {
    let backend = Slowed {
        inner: SyntheticBackend::new(SyntheticClip {
            width: 512,
            height: 256,
            frames: 120,
            keyint: 30,
            ..SyntheticClip::default()
        }),
        delay_ms: delay_ms.clone(),
    };
    let config = PlayerConfig {
        cache: CacheBudget::Bytes(8 << 20),
        ..config(8)
    };
    let player = opened(backend, clock.clone(), config);
    player.play();
    for k in 1..=90 {
        clock.set(at(k), Instant::now());
        show(&player, k);
    }
    let held = until(WAIT, || {
        let s = player.cache().stats();
        (s.ahead >= 15).then_some(s)
    });
    assert!(held.is_some(), "{:?}", player.cache().stats());
    player
}

/// Present until stream 0 shows frame `k`, whatever the clock says (the
/// frame before a seek stays up until the seek's is ready).
fn lands_on(player: &Player, k: i64) {
    let shown = until(WAIT, || {
        let p = player.present(Instant::now())?;
        (p.frames[0].frame.time == at(k)).then_some(())
    });
    assert!(shown.is_some(), "frame {k} never came up");
}

#[test]
fn a_seek_back_leaves_the_old_run_ahead_out_of_the_slots_and_prerolls() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let delay_ms = Arc::new(AtomicU64::new(0));
    let player = played_to_90(&clock, &delay_ms);
    // From here a frame comes every 120 ms after the seek's own, as at
    // odin's loop points, where the decoder was only just ahead of the
    // clock and the cache held frames from before the loop.
    delay_ms.store(120, Ordering::Release);
    player.seek(at(0), SeekMode::Exact);
    lands_on(&player, 0);
    // The frames held from 69 on are ahead of the playhead, but past a
    // gap: none of them takes a slot the frames after 0 need (90, on
    // screen until 0 was, is Ready until the upload thread frees it).
    // And the clock waits, the seek's frame up, until frames 1 and 2 are
    // Ready.
    let start = Instant::now();
    let mut started = None;
    while start.elapsed() < Duration::from_millis(600) {
        let p = player.present(Instant::now()).unwrap();
        assert_eq!(pts(&p), [0], "the clock hasn't moved");
        let ready: Vec<Time> = player
            .slots()
            .views()
            .iter()
            .filter(|v| v.state == SlotState::Ready)
            .map(|v| v.frame.time)
            .collect();
        assert!(
            ready.iter().all(|&t| t <= at(3) || t == at(90)),
            "a frame the seek left took a slot: {ready:?}"
        );
        if clock.is_running() {
            started.get_or_insert(ready);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let ready = started.expect("the clock never started");
    assert!(
        ready.contains(&at(1)) && ready.contains(&at(2)),
        "the clock started with {ready:?} ready"
    );
    for k in 1..=4 {
        clock.set(at(k), Instant::now());
        show(&player, k);
    }
    assert_eq!(snapshot(&player).perf.counter(Counter::Dropped), 0);
    common::join(player);
}

#[test]
fn a_preroll_at_the_last_frame_waits_for_nothing_more() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let delay_ms = Arc::new(AtomicU64::new(0));
    let player = played_to_90(&clock, &delay_ms);
    let start = Instant::now();
    player.seek(at(119), SeekMode::Exact);
    lands_on(&player, 119);
    // No frame comes after it, so the clock starts as soon as it is up,
    // not after the preroll's limit.
    let started = until(WAIT, || {
        let _ = player.present(Instant::now());
        clock.is_running().then(|| start.elapsed())
    });
    let started = started.expect("the clock never started");
    assert!(
        started < spherecut_playback::PREROLL_LIMIT / 2,
        "it started after {started:?}"
    );
    common::join(player);
}

/// Present until the player pauses at the end, the clock run past it.
fn ended(player: &Player) -> spherecut_playback::PlayerSnapshot {
    until(WAIT, || {
        let _ = player.present(Instant::now());
        let s = snapshot(player);
        s.at_end.then_some(s)
    })
    .unwrap_or_else(|| panic!("it never ended: {:?}", snapshot(player)))
}

#[test]
fn the_end_stops_on_the_last_frame_which_comes_up_once_uploaded() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(30), clock.clone(), config(64));
    // The whole clip decoded, but only the first four frames on the four
    // slots: the clock runs past the end before the rest are uploaded,
    // as on lavapipe under load.
    until(WAIT, || snapshot(&player).streams[0].end).expect("decoding never reached the end");
    player.play();
    clock.set(at(40), Instant::now());
    let end = ended(&player);
    assert_eq!(end.state, PlayState::Paused);
    assert_eq!(end.clock, at(29));
    show(&player, 29);
    assert_eq!(snapshot(&player).clock, at(29));
    common::join(player);
}

/// How long a control's wait sees no stream hand out a frame, with not
/// every worker waiting for room in the cache (so idle), before it calls
/// the player stuck. A check waits for all of [`WAIT`].
const STILL: Duration = Duration::from_millis(300);

/// Present until every one of `n` streams shows a frame at or after
/// `goal`: what shows then. Giving up (a control's wait) once no stream
/// has handed out a frame for [`STILL`] while not every worker waits for
/// room in the cache, or after [`WAIT`], what shows then is the error.
fn reaches(player: &Player, n: usize, goal: i64, give_up: bool) -> Result<Vec<i64>, Vec<i64>> {
    let start = Instant::now();
    let mut still: Option<(Instant, u64)> = None;
    let mut seen = Vec::new();
    loop {
        if let Some(p) = player.present(Instant::now()) {
            seen = pts(&p);
            if seen.len() == n && seen.iter().all(|&f| f >= goal) {
                return Ok(seen);
            }
        }
        if start.elapsed() >= WAIT {
            return Err(seen);
        }
        let s = player.snapshot();
        if give_up && s.fresh {
            let handed: u64 = s.streams.iter().map(|x| x.handed_out).sum();
            let waiting = s.cache.map_or(0, |c| c.waiting);
            match still {
                Some((since, h)) if h == handed && waiting < n => {
                    if since.elapsed() >= STILL {
                        return Err(seen);
                    }
                }
                _ => still = Some((Instant::now(), handed)),
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The skeptic's sequence for V18, on `n` streams of a 120-frame clip
/// opened unlocked, the old idle rule with `old_idle`: with the window
/// from 0 full, a seek to 110 played to 115, by when decoding has
/// reached the end; paused, a seek back to 0, which the cache answers
/// for every stream; played with the clock at 60. What every stream
/// shows by frame 55, as [`reaches`] says.
fn play_again_after_the_end(n: usize, old_idle: bool) -> Result<Vec<i64>, Vec<i64>> {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(
        clip(120),
        clock.clone(),
        PlayerConfig {
            gpu_slots: 6,
            ..config(64)
        },
    );
    player.old_idle_rule(old_idle);
    player.open_streams("clip.synthetic".into(), (0..n).map(Some).collect());
    lands(&player, &vec![0; n]);
    let full = until(WAIT, || {
        let _ = player.present(Instant::now());
        (snapshot(&player).cache?.waiting == n).then_some(())
    });
    assert!(full.is_some(), "the window from 0 never filled");
    player.seek(at(110), SeekMode::Exact);
    lands(&player, &vec![110; n]);
    player.play();
    clock.set(at(115), Instant::now());
    lands(&player, &vec![115; n]);
    let ended = until(WAIT, || {
        let _ = player.present(Instant::now());
        let s = snapshot(&player);
        s.streams
            .iter()
            .all(|x| x.last == Some(at(119)))
            .then_some(())
    });
    assert!(ended.is_some(), "decoding never reached the end");
    player.pause();
    let cached = |p: &Player| -> Vec<u64> {
        let s = snapshot(p);
        s.streams.iter().map(|x| x.seeks.from_cache).collect()
    };
    let before = cached(&player);
    player.seek(at(0), SeekMode::Exact);
    lands(&player, &vec![0; n]);
    let after = cached(&player);
    assert!(
        before.iter().zip(&after).all(|(b, a)| a > b),
        "the seek back to 0 wasn't answered from the cache: {before:?}, then {after:?}"
    );
    player.play();
    clock.set(at(60), Instant::now());
    let got = reaches(&player, n, 55, old_idle);
    common::join(player);
    got
}

/// One stream whose decoder has reached the end plays on from a seek the
/// cache answers, past the end of the run the cache holds (V18): the
/// request's place to go on from takes the worker on from the end. Its
/// control, the old idle rule, freezes at the end of the run from 0.
#[test]
fn one_stream_plays_on_from_a_seek_the_cache_answers_after_the_end() {
    let shown =
        play_again_after_the_end(1, false).unwrap_or_else(|e| panic!("the stream froze at {e:?}"));
    assert!(shown.iter().all(|&f| f >= 55), "{shown:?}");
    let frozen = must_fail("the old idle rule", play_again_after_the_end(1, true));
    assert!(frozen.iter().all(|&f| f <= 31), "{frozen:?}");
}

/// Two streams opened unlocked play on from a seek the cache answers
/// after the end, as one does (V18). Its control, the old idle rule,
/// freezes both at the end of the run from 0.
#[test]
fn two_streams_play_on_from_a_seek_the_cache_answers_after_the_end() {
    let shown =
        play_again_after_the_end(2, false).unwrap_or_else(|e| panic!("the streams froze at {e:?}"));
    assert!(shown.iter().all(|&f| f >= 55), "{shown:?}");
    let frozen = must_fail("the old idle rule", play_again_after_the_end(2, true));
    assert!(frozen.iter().all(|&f| f <= 31), "{frozen:?}");
}

/// A 90-frame clip on a cache that keeps every frame, played from 0 to
/// 30 a frame at a time, so that the cache holds one run from 0 to where
/// the window ahead reached, then paused and sought to 80, past it, until
/// decoding reached the end (`StreamEnded`), the old idle rule with
/// `old_idle`, decoded by `backend` (`clip(90)` or a wrapper of it): the
/// player, its clock, and the last frame of the run from 0.
fn ended_past_a_run(
    backend: impl MediaBackend + 'static,
    old_idle: bool,
) -> (Player, Arc<ManualClock>, i64) {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(backend, clock.clone(), config(256));
    player.old_idle_rule(old_idle);
    player.play();
    for k in 1..=30 {
        clock.set(at(k), Instant::now());
        show(&player, k);
    }
    let full = until(WAIT, || {
        let _ = player.present(Instant::now());
        (snapshot(&player).cache?.waiting == 1).then_some(())
    });
    assert!(full.is_some(), "the window from 30 never filled");
    player.pause();
    let _ = player.events();
    player.seek(at(80), SeekMode::Exact);
    show(&player, 80);
    let ended = until(WAIT, || {
        let _ = player.present(Instant::now());
        player
            .events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::StreamEnded { stream: 0 }))
            .then_some(())
    });
    assert!(ended.is_some(), "decoding never reached the end");
    let run = player.cache().run_end(0, at(0)).expect("the run from 0");
    assert!(
        (30..80).contains(&run.pts),
        "the run from 0 ends at {}",
        run.pts
    );
    (player, clock, run.pts)
}

/// The audit's sequence (V18): after the end, a seek back to 10, which
/// the cache answers, plays on past the end of the run it lands in, the
/// frames past it coming up with the clock 15 frames past it. Its
/// control, the old idle rule, freezes at the run's end.
#[test]
fn a_seek_the_cache_answers_after_the_end_plays_on_past_its_run() {
    let run = |old_idle: bool| {
        let (player, clock, end) = ended_past_a_run(clip(90), old_idle);
        let before = snapshot(&player).streams[0].seeks.from_cache;
        player.seek(at(10), SeekMode::Exact);
        lands(&player, &[10]);
        let after = snapshot(&player).streams[0].seeks.from_cache;
        assert!(
            after > before,
            "the seek to 10 wasn't answered from the cache"
        );
        player.play();
        clock.set(at(end + 15), Instant::now());
        let got = reaches(&player, 1, end + 10, old_idle);
        common::join(player);
        (end, got)
    };
    let (end, shown) = run(false);
    let shown =
        shown.unwrap_or_else(|e| panic!("the stream froze at {e:?}, its run ending at {end}"));
    assert!(shown[0] >= end + 10, "{shown:?}");
    let (end, frozen) = run(true);
    let frozen = must_fail("the old idle rule", frozen);
    assert!(
        frozen.iter().all(|&f| f <= end),
        "{frozen:?}, the run ending at {end}"
    );
}

/// A step the cache answers after the end, the only request the worker
/// takes on, plays on past the end of the run it lands in (V18, the
/// step's cache path). After the end, a seek past the run from 0 is held
/// in the decoder; meanwhile a seek to 10 and a step of 2 frames from it
/// are sent, so that once the held seek lets go, stopped, the worker
/// takes both at once and works only the step, which the cache answers
/// at 12. Its control, the old idle rule, freezes at the run's end.
#[test]
fn a_step_the_cache_answers_after_the_end_plays_on() {
    let run = |old_idle: bool| {
        let hold = Arc::new(AtomicBool::new(false));
        let held = Arc::new(AtomicU64::new(0));
        let backend = SeekHeld {
            inner: clip(90),
            hold: hold.clone(),
            held: held.clone(),
        };
        let (player, clock, end) = ended_past_a_run(backend, old_idle);
        assert!(end + 1 < 80, "the run from 0 reaches the run from 80");
        hold.store(true, Ordering::Release);
        player.seek(at(end + 1), SeekMode::Exact);
        let entered = until(WAIT, || (held.load(Ordering::Acquire) == 1).then_some(()));
        assert!(entered.is_some(), "the seek past the run was never held");
        let seeks = |p: &Player| snapshot(p).streams[0].seeks;
        let before = seeks(&player);
        player.seek(at(10), SeekMode::Exact);
        player.step(2);
        hold.store(false, Ordering::Release);
        lands(&player, &[12]);
        let after = seeks(&player);
        // The held seek and the seek to 10 were stopped or replaced, and
        // the step was the one request taken on.
        assert_eq!(
            (
                after.started - before.started,
                after.superseded - before.superseded
            ),
            (1, 2),
            "{before:?}, then {after:?}"
        );
        player.play();
        clock.set(at(end + 15), Instant::now());
        let got = reaches(&player, 1, end + 10, old_idle);
        common::join(player);
        (end, got)
    };
    let (end, shown) = run(false);
    let shown =
        shown.unwrap_or_else(|e| panic!("the stream froze at {e:?}, its run ending at {end}"));
    assert!(shown[0] >= end + 10, "{shown:?}");
    let (end, frozen) = run(true);
    let frozen = must_fail("the old idle rule", frozen);
    assert!(
        frozen.iter().all(|&f| f <= end),
        "{frozen:?}, the run ending at {end}"
    );
}

/// A stream whose cached run already ends at its last frame stays ended
/// after requests the cache answers in that run (V18): a seek to 85 and
/// a step of 2 frames from it decode nothing and say `StreamEnded` no
/// second time. Its control, a seek to 10, into the run that ends before
/// the end, decodes on.
#[test]
fn requests_the_cache_answers_in_the_last_run_stay_ended() {
    let (player, _clock, _) = ended_past_a_run(clip(90), false);
    // A seek to `k`, and with `step` a step of 2 frames from it: nothing
    // decoded and no end said for STILL after it landed, else the frames
    // handed out and the ends said meanwhile.
    let stays = |k: i64, step: bool| -> Result<(), (u64, usize)> {
        let handed = snapshot(&player).streams[0].handed_out;
        let _ = player.events();
        player.seek(at(k), SeekMode::Exact);
        lands(&player, &[k]);
        if step {
            player.step(2);
            lands(&player, &[k + 2]);
        }
        let start = Instant::now();
        let mut ends = 0;
        while start.elapsed() < STILL {
            let _ = player.present(Instant::now());
            ends += player
                .events()
                .iter()
                .filter(|e| matches!(e, PlayerEvent::StreamEnded { .. }))
                .count();
            std::thread::sleep(Duration::from_millis(1));
        }
        let more = snapshot(&player).streams[0].handed_out - handed;
        if more == 0 && ends == 0 {
            Ok(())
        } else {
            Err((more, ends))
        }
    };
    assert_eq!(stays(85, true), Ok(()));
    let (more, _) = must_fail("a seek into the run from 0", stays(10, false));
    assert!(more > 0);
    common::join(player);
}

/// The synthetic clip, its decoder's seeks held while `hold` is set,
/// whatever their stop tokens say, and stopped once let go if their
/// tokens stopped meanwhile: so that the requests sent while a seek is
/// held all wait for the worker's next take, which keeps only the
/// latest. `held` counts the seeks that waited.
#[derive(Debug)]
struct SeekHeld {
    inner: SyntheticBackend,
    hold: Arc<AtomicBool>,
    held: Arc<AtomicU64>,
}

#[derive(Debug)]
struct SeekHeldVideo {
    inner: Box<dyn VideoDecode>,
    hold: Arc<AtomicBool>,
    held: Arc<AtomicU64>,
}

impl VideoDecode for SeekHeldVideo {
    fn info(&self) -> &VideoStreamInfo {
        self.inner.info()
    }

    fn decode_path(&self) -> &DecodePath {
        self.inner.decode_path()
    }

    fn seek(
        &mut self,
        at: Time,
        mode: SeekMode,
        stop: &StopToken,
    ) -> Result<SeekOutcome, MediaError> {
        if self.hold.load(Ordering::Acquire) {
            spherecut_core::may_block("a seek held by the test");
            self.held.fetch_add(1, Ordering::AcqRel);
            while self.hold.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(1));
            }
            if stop.is_stopped() {
                return Ok(SeekOutcome::Stopped);
            }
        }
        self.inner.seek(at, mode, stop)
    }

    fn next_frame(&mut self, stop: &StopToken) -> Result<NextFrame, MediaError> {
        self.inner.next_frame(stop)
    }

    fn catch_up(&mut self, until: Option<Time>) {
        self.inner.catch_up(until);
    }

    fn take_events(&mut self) -> Vec<DecoderEvent> {
        self.inner.take_events()
    }

    fn stats(&self) -> DecodeStats {
        self.inner.stats()
    }
}

impl MediaBackend for SeekHeld {
    fn name(&self) -> &'static str {
        "seek-held"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        Ok(Box::new(SeekHeldVideo {
            inner: self.inner.open_video(path, req)?,
            hold: self.hold.clone(),
            held: self.held.clone(),
        }))
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

/// The synthetic clip, its decoder letting `pass` frames through and
/// holding the next until `pass` grows; `entered` counts the frames
/// asked for, so that a test knows the decoder is held.
#[derive(Debug)]
struct Held {
    inner: SyntheticBackend,
    pass: Arc<AtomicU64>,
    entered: Arc<AtomicU64>,
}

#[derive(Debug)]
struct HeldVideo {
    inner: Box<dyn VideoDecode>,
    pass: Arc<AtomicU64>,
    entered: Arc<AtomicU64>,
}

impl VideoDecode for HeldVideo {
    fn info(&self) -> &VideoStreamInfo {
        self.inner.info()
    }

    fn decode_path(&self) -> &DecodePath {
        self.inner.decode_path()
    }

    fn seek(
        &mut self,
        at: Time,
        mode: SeekMode,
        stop: &StopToken,
    ) -> Result<SeekOutcome, MediaError> {
        self.inner.seek(at, mode, stop)
    }

    fn next_frame(&mut self, stop: &StopToken) -> Result<NextFrame, MediaError> {
        let n = self.entered.fetch_add(1, Ordering::AcqRel);
        while n >= self.pass.load(Ordering::Acquire) {
            if !wait_unless_stopped(Duration::from_millis(1), stop) {
                return Ok(NextFrame::Stopped);
            }
        }
        self.inner.next_frame(stop)
    }

    fn catch_up(&mut self, until: Option<Time>) {
        self.inner.catch_up(until);
    }

    fn take_events(&mut self) -> Vec<DecoderEvent> {
        self.inner.take_events()
    }

    fn stats(&self) -> DecodeStats {
        self.inner.stats()
    }
}

impl MediaBackend for Held {
    fn name(&self) -> &'static str {
        "held"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        Ok(Box::new(HeldVideo {
            inner: self.inner.open_video(path, req)?,
            pass: self.pass.clone(),
            entered: self.entered.clone(),
        }))
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

#[test]
fn an_end_decoding_has_not_reached_stops_a_frame_before_the_duration() {
    let (pass, entered) = (Arc::new(AtomicU64::new(4)), Arc::new(AtomicU64::default()));
    let backend = Held {
        inner: clip(30),
        pass: pass.clone(),
        entered: entered.clone(),
    };
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(backend, clock.clone(), config(64));
    // Held after four frames, inside its next (so that it can't start
    // catching up with the clock while that runs): the end is the
    // container's duration, 1 s.
    until(WAIT, || (entered.load(Ordering::Acquire) > 4).then_some(()))
        .expect("the decoder never asked for its fifth frame");
    player.play();
    clock.set(at(40), Instant::now());
    let end = ended(&player);
    assert_eq!(end.streams[0].end, None, "decoding reached the end");
    assert_eq!(end.state, PlayState::Paused);
    assert_eq!(end.clock, at(29));
    // Let go, the decoder makes the rest, and the last comes up.
    pass.store(u64::MAX, Ordering::Release);
    show(&player, 29);
    assert_eq!(snapshot(&player).clock, at(29));
    common::join(player);
}

/// Playing from frame `from` with `span` kept to, presented once there
/// so the play has a time to cross the span's end from.
fn playing_in(span: PlaySpan, from: i64) -> (Player, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(30), clock.clone(), config(64));
    until(WAIT, || snapshot(&player).streams[0].end).expect("decoding never reached the end");
    player.set_span(Some(span));
    player.seek(at(from), SeekMode::Exact);
    show(&player, from);
    player.play();
    let _ = player.present(Instant::now());
    assert!(snapshot(&player).playing);
    (player, clock)
}

#[test]
fn a_span_stops_on_its_last_frame_and_plays_again_from_its_start() {
    let span = PlaySpan {
        start: at(5),
        end: at(15),
        looping: false,
    };
    let (player, clock) = playing_in(span, 10);
    clock.set(at(20), Instant::now());
    let end = ended(&player);
    assert_eq!(end.state, PlayState::Paused);
    assert!(end.clock < at(15) && end.clock > at(14), "{:?}", end.clock);
    show(&player, 14);
    // Played again from there: from the span's start.
    player.play();
    lands_on(&player, 5);
    assert!(snapshot(&player).want_play);
    // Stepped past the end and played: from the start too.
    player.pause();
    player.seek(at(20), SeekMode::Exact);
    show(&player, 20);
    player.play();
    lands_on(&player, 5);
    common::join(player);
}

#[test]
fn a_looping_span_goes_on_from_its_start() {
    let span = PlaySpan {
        start: at(5),
        end: at(15),
        looping: true,
    };
    let (player, clock) = playing_in(span, 10);
    clock.set(at(20), Instant::now());
    lands_on(&player, 5);
    let s = snapshot(&player);
    assert!(s.want_play && !s.at_end, "{s:?}");
    // A span to the stream's end loops at the end as well.
    player.set_span(Some(PlaySpan {
        start: at(2),
        end: at(30),
        looping: true,
    }));
    player.seek(at(25), SeekMode::Exact);
    show(&player, 25);
    let _ = player.present(Instant::now());
    clock.set(at(40), Instant::now());
    lands_on(&player, 2);
    assert!(snapshot(&player).want_play);
    common::join(player);
}

/// A play from a frame before the span's end with the frames ahead of
/// the clock (here by the A/V offset; on a desktop by the latency too)
/// still stops there, and loops: its first present crosses the end from
/// the clock's own time.
#[test]
fn a_play_ahead_of_the_clock_from_just_before_the_end_keeps_to_the_span() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let ahead = PlayerConfig {
        av_offset_ms: 100,
        ..config(64)
    };
    let player = opened(clip(30), clock.clone(), ahead);
    until(WAIT, || snapshot(&player).streams[0].end).expect("decoding never reached the end");
    player.set_span(Some(PlaySpan {
        start: at(5),
        end: at(15),
        looping: false,
    }));
    player.seek(at(14), SeekMode::Exact);
    show(&player, 14);
    player.play();
    let end = ended(&player);
    assert_eq!(end.state, PlayState::Paused);
    assert!(end.clock < at(15) && end.clock > at(14), "{:?}", end.clock);
    // A loop two frames long, shorter than the offset.
    player.set_span(Some(PlaySpan {
        start: at(5),
        end: at(7),
        looping: true,
    }));
    player.seek(at(6), SeekMode::Exact);
    lands_on(&player, 6);
    player.play();
    lands_on(&player, 5);
    assert!(snapshot(&player).want_play);
    common::join(player);
}

#[test]
fn a_seek_past_the_span_while_playing_plays_on() {
    let span = PlaySpan {
        start: at(5),
        end: at(15),
        looping: false,
    };
    let (player, clock) = playing_in(span, 10);
    player.seek(at(20), SeekMode::Exact);
    show(&player, 20);
    let _ = player.present(Instant::now());
    clock.set(at(25), Instant::now());
    show(&player, 25);
    let s = snapshot(&player);
    assert!(s.want_play && !s.at_end, "{s:?}");
    common::join(player);
}

#[test]
fn a_closed_player_shows_nothing_until_the_next_open() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(30), clock, config(64));
    player.play();
    player.close();
    let s = snapshot(&player);
    assert_eq!(s.state, PlayState::Empty, "{s:?}");
    assert!(s.path.is_none() && !s.want_play && !s.playing, "{s:?}");
    let p = player.present(Instant::now());
    assert!(p.as_ref().is_none_or(|p| p.frames.is_empty()), "{p:?}");
    // Its slots came back: the next open shows its first frame.
    player.open("clip.synthetic".into());
    show(&player, 0);
    common::join(player);
}

/// Two streams of a 90-frame clip, as the X5's raw files hold one per
/// lens, on `slots` GPU slots with stream 1 slowed as [`SlowSecond`]
/// says: opened and showing both first frames.
fn two_streams(slots: u8, seek: Duration, next: Duration) -> Player {
    let backend = SlowSecond {
        inner: clip(90),
        seek,
        next,
        fail: Arc::default(),
    };
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(
        backend,
        clock,
        PlayerConfig {
            gpu_slots: slots,
            ..config(64)
        },
    );
    player.open_streams("two.synthetic".into(), vec![Some(0), Some(1)]);
    lands(&player, &[0, 0]);
    player
}

/// Present until the streams show the frames `want` (by pts), failing
/// after [`WAIT`] with what the slots and the snapshot hold.
fn lands(player: &Player, want: &[i64]) {
    let got = until(WAIT, || {
        let p = player.present(Instant::now())?;
        (pts(&p) == want).then_some(())
    });
    if got.is_none() {
        let views: Vec<_> = player
            .slots()
            .views()
            .iter()
            .map(|v| (v.index, v.state, v.frame.stream, v.frame.pts))
            .collect();
        let snap = snapshot(player);
        panic!(
            "{want:?} never came up: showing {:?}, {:?}, landed {:?}; slots {views:?}, {:?}; cache {:?}",
            player.present(Instant::now()).map(|p| pts(&p)),
            snap.state,
            snap.streams.iter().map(|s| s.landed).collect::<Vec<_>>(),
            player.slots().stats(),
            snap.cache
        );
    }
}

#[test]
fn two_streams_on_three_slots_seek_and_step() {
    // Two old frames on screen and two new ones to put up need four
    // slots; with three, the presenter puts each stream's up as it comes.
    let player = two_streams(3, Duration::ZERO, Duration::ZERO);
    player.seek(at(40), SeekMode::Exact);
    lands(&player, &[40, 40]);
    player.step(1);
    lands(&player, &[41, 41]);
    player.step(5);
    lands(&player, &[46, 46]);
    player.step(-1);
    lands(&player, &[45, 45]);
    assert_eq!(snapshot(&player).state, PlayState::Paused);
    common::join(player);
}

#[test]
fn two_streams_seek_with_the_second_decoder_behind() {
    // Stream 1 decodes a frame in 500 ms and seeks in 300: when the seek
    // comes, stream 0 has landed long before, and must leave stream 1 a
    // slot for its frame.
    let player = two_streams(4, Duration::from_millis(300), Duration::from_millis(500));
    for k in [40, 10, 70] {
        player.seek(at(k), SeekMode::Exact);
        lands(&player, &[k, k]);
    }
    common::join(player);
}

#[test]
fn two_streams_on_three_slots_seek_with_one_failing() {
    // The failing decoder is opened first, as player stream 0, since the
    // third slot goes to stream 0's next frame. It fails the seek, so its
    // frame on screen stays and it wants no slot: its next frame's slot
    // must go to stream 1's new one.
    let fail = Arc::new(AtomicBool::new(false));
    let backend = SlowSecond {
        inner: clip(90),
        seek: Duration::ZERO,
        next: Duration::ZERO,
        fail: fail.clone(),
    };
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(
        backend,
        clock,
        PlayerConfig {
            gpu_slots: 3,
            ..config(64)
        },
    );
    player.open_streams("two.synthetic".into(), vec![Some(1), Some(0)]);
    lands(&player, &[0, 0]);
    // Paused, the third slot takes stream 0's frame after the one shown.
    let third = until(WAIT, || {
        let _ = player.present(Instant::now());
        let views = player.slots().views();
        views
            .iter()
            .any(|v| v.state == SlotState::Ready && v.frame.stream == 0 && v.frame.pts == 1)
            .then_some(())
    });
    assert!(third.is_some(), "stream 0's next frame never went up");
    fail.store(true, Ordering::Release);
    player.seek(at(40), SeekMode::Exact);
    lands(&player, &[0, 40]);
    common::join(player);
}

#[test]
fn two_streams_play_on_three_slots_with_the_second_decoder_behind() {
    // Stream 0's next frame is ready long before stream 1's frame at the
    // clock, 150 ms a frame: on three slots it must leave the slot that
    // frame needs, or the two lenses show different frames until the
    // clock moves.
    let backend = SlowSecond {
        inner: clip(90),
        seek: Duration::ZERO,
        next: Duration::from_millis(150),
        fail: Arc::default(),
    };
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(
        backend,
        clock.clone(),
        PlayerConfig {
            gpu_slots: 3,
            ..config(64)
        },
    );
    player.open_streams("two.synthetic".into(), vec![Some(0), Some(1)]);
    lands(&player, &[0, 0]);
    player.play();
    for k in 1..=12 {
        clock.set(at(k), Instant::now());
        lands(&player, &[k, k]);
    }
    // Each stream's status counts the frames its worker handed out, and
    // the decodes they cost, one at least a frame. Its control: a status
    // with a frame handed out that nothing decoded.
    let counted = |s: &StreamStatus| s.handed_out > 0 && s.decoded >= s.handed_out;
    for (i, s) in snapshot(&player).streams.iter().enumerate() {
        assert!(
            counted(s),
            "stream {i}: {} handed out, {} decoded",
            s.handed_out,
            s.decoded
        );
    }
    let undecoded = StreamStatus {
        handed_out: 3,
        decoded: 2,
        ..StreamStatus::default()
    };
    must_fail("a frame handed out undecoded", counted(&undecoded));
    common::join(player);
}

/// Two streams on three slots and the cache at its budget: a keyframe
/// seek back shows each stream's keyframe as it comes, and the one shown
/// first must stay in the cache until the other is up, or its stream
/// would want nothing and keep the slot the other needs.
#[test]
fn two_streams_keyframe_seek_back_on_three_slots_with_the_cache_full() {
    let frame = 64 * 32 * 3 / 2;
    let backend = SyntheticBackend::new(SyntheticClip {
        frames: 120,
        frame_cost: Duration::from_millis(5),
        ..SyntheticClip::default()
    });
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(
        backend,
        clock.clone(),
        PlayerConfig {
            gpu_slots: 3,
            cache: CacheBudget::Bytes(16 * frame),
            ..config(64)
        },
    );
    player.open_streams("two.synthetic".into(), vec![Some(0), Some(1)]);
    lands(&player, &[0, 0]);
    player.play();
    for k in 1..=60 {
        clock.set(at(k), Instant::now());
        lands(&player, &[k, k]);
    }
    player.pause();
    // Keyframes every 8, each seek once the one before is on screen.
    for (k, key) in [(45, 40), (29, 24), (21, 16), (13, 8), (5, 0)] {
        player.seek(at(k), SeekMode::Keyframe);
        lands(&player, &[key, key]);
    }
    common::join(player);
}

/// How long the two streams of a playing `player` take, from a seek to
/// frame 40, to play again with both at frame 40 or later, presenting
/// with the wall clock's instants: given up once past `limit`, when it is
/// how long was waited.
fn plays_again_after_a_seek(player: &Player, limit: Duration) -> Duration {
    player.seek(at(40), SeekMode::Exact);
    let seek = Instant::now();
    loop {
        let now = Instant::now();
        let shown = player.present(now).map(|p| pts(&p));
        let s = player.snapshot();
        if s.state == PlayState::Playing
            && shown.is_some_and(|p| p.len() == 2 && p.iter().all(|&f| f >= 40))
        {
            return now - seek;
        }
        if now - seek > limit {
            return now - seek;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// With two streams on three slots, the frames on screen leave one slot
/// free, so a landing's preroll waits for no frame after its own: a seek
/// while playing plays on from where it lands at once, not after
/// `PREROLL_LIMIT` (the project review's F044). A play with no seek in
/// flight starts the clock at once whatever the rule, so the seek is
/// what sets the preroll. Control: a538778's rule
/// (`Player::old_preroll_rule`) waits for a frame no slot is free to
/// hold, given up at the same bound.
#[test]
fn a_seek_while_playing_on_three_slots_and_two_streams_doesnt_wait_its_limit() {
    let bound = Duration::from_millis(500);
    let playing = |player: &Player| {
        player.play();
        until(WAIT, || {
            let _ = player.present(Instant::now());
            (player.snapshot().state == PlayState::Playing).then_some(())
        })
        .expect("two streams on three slots never played");
    };

    let player = two_streams(3, Duration::ZERO, Duration::ZERO);
    playing(&player);
    let waited = plays_again_after_a_seek(&player, WAIT);
    eprintln!("from the seek to playing: {waited:?}");
    let held = spherecut_testkit::control::at_most(waited, bound);
    assert_eq!(held.passes(), Some(true), "{held}");
    common::join(player);

    let old = two_streams(3, Duration::ZERO, Duration::ZERO);
    old.old_preroll_rule(true);
    playing(&old);
    let waited = must_fail(
        "a538778's preroll rule",
        spherecut_testkit::control::at_most(plays_again_after_a_seek(&old, bound), bound),
    );
    eprintln!("a538778's rule: not playing after {waited:?}");
    common::join(old);
}

/// Whether a player that was played on a failed file stays paused as
/// its clock is set forward: `want_play` and `playing` false, and the
/// clock where it was. What it shows otherwise.
fn stays_unplayed(player: &Player, clock: &ManualClock) -> Result<(), String> {
    let before = snapshot(player).clock;
    for _ in 0..10 {
        clock.step(1);
        let _ = player.present(Instant::now());
    }
    let s = snapshot(player);
    if s.want_play || s.playing || s.clock != before {
        return Err(format!(
            "want_play {}, playing {}, the clock from {before:?} to {:?}, {:?}",
            s.want_play, s.playing, s.clock, s.state
        ));
    }
    Ok(())
}

/// A file whose streams all failed never plays (the project review's
/// F047): Play leaves `want_play`, the clock and `playing` as they were,
/// so that the app neither holds its export back nor repaints at full
/// rate for a file that shows nothing. Play runs on a thread marked as
/// the UI's, where it may not wait. Control: a pair with one lens of the
/// two failing plays, the other lens on alone.
#[test]
fn a_file_whose_streams_all_failed_never_plays() {
    use common::per_stream::{Lens, PerStream};
    use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};

    let played = |lenses: PerStream, failed: bool| {
        let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
        let player = player(lenses, clock.clone(), config(64));
        player.open_streams("pair.synthetic".into(), vec![Some(0), Some(1)]);
        let want = if failed {
            PlayState::Failed
        } else {
            PlayState::Paused
        };
        until(WAIT, || {
            let _ = player.present(Instant::now());
            (snapshot(&player).state == want).then_some(())
        })
        .unwrap_or_else(|| panic!("never {want:?}: {:?}", snapshot(&player)));
        mark_ui_thread_with(OnBlock::Panic);
        player.play();
        unmark_ui_thread();
        let out = stays_unplayed(&player, &clock);
        common::join(player);
        out
    };
    let failing = || Lens::default().open_fails();
    played(PerStream::pair(failing(), failing()), true).unwrap();
    let why = must_fail(
        "a pair with one lens failing",
        played(PerStream::pair(failing(), Lens::default()), false),
    );
    assert!(why.starts_with("want_play true"), "{why}");
}

/// A play asked for while the open's streams are still opening, before
/// anything knows they will all fail, is let through and taken back once
/// they have (the project review's F047, the presenter's half of it): the
/// app plays a camera's lenses at once when it reopens a file as them
/// while playing (`AppState::open_lenses`), before either lens has
/// opened. Both lenses' opens wait at a gate; Play, on a thread marked as
/// the UI's, leaves `want_play` set and the state `Opening`, so the run
/// is past `play_at`'s own refusal, which only a known failure takes;
/// then the gate opens, both opens fail, and the player stays paused as
/// its clock is set forward. Control: lens 1 opening fine, the play
/// stands and the pair plays on its one lens.
#[test]
fn a_play_before_the_open_fails_is_taken_back() {
    use common::per_stream::{Lens, PerStream};
    use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
    use spherecut_synth::fake::Gate;

    let run = |lens1: Lens| {
        let gate = Gate::new();
        let lenses = PerStream::pair(
            Lens::default().open_fails().held_by(&gate),
            lens1.held_by(&gate),
        );
        let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
        let player = player(lenses, clock.clone(), config(64));
        player.open_streams("pair.synthetic".into(), vec![Some(0), Some(1)]);
        for _ in 0..3 {
            let _ = player.present(Instant::now());
        }
        mark_ui_thread_with(OnBlock::Panic);
        player.play();
        unmark_ui_thread();
        let asked = snapshot(&player);
        assert!(
            asked.want_play && asked.state == PlayState::Opening,
            "the play didn't reach the presenter's take-back: want_play {}, {:?}",
            asked.want_play,
            asked.state
        );
        gate.release();
        // Until the open has settled: failed and the play taken back, or
        // a lens open. A play left standing on a failed file never ends
        // the wait, and says so.
        let settled = until(WAIT, || {
            let _ = player.present(Instant::now());
            let s = snapshot(&player);
            match s.state {
                PlayState::Opening => None,
                PlayState::Failed if s.want_play => None,
                _ => Some(()),
            }
        });
        let out = match settled {
            Some(()) => stays_unplayed(&player, &clock),
            None => {
                let s = snapshot(&player);
                Err(format!(
                    "want_play {}, playing {}, {:?} after {WAIT:?}: the play was never taken back",
                    s.want_play, s.playing, s.state
                ))
            }
        };
        common::join(player);
        out
    };
    run(Lens::default().open_fails()).unwrap();
    let why = must_fail(
        "a pair with one lens left to open fine",
        run(Lens::default()),
    );
    assert!(why.starts_with("want_play true"), "{why}");
}

/// Each stream's decode times are kept apart from the other's (M3 plan
/// 13.2's "decode ms per lens"): lens 1 costs 30 ms a frame and lens 0
/// nothing, and `decode_of` gives each its own, with its own count, and a
/// stream past the open's nothing. `Lens::cost` is the clip's frame
/// cost, inside the decoder's own `last_decode_ms`, which the worker
/// records. Control: the shared ring, `Stage::Decode`, read for both.
#[test]
fn decode_times_are_kept_a_stream() {
    use common::per_stream::{Lens, PerStream};
    use spherecut_playback::StageSummary;

    let slow = Duration::from_millis(30);
    let lenses = PerStream::pair(Lens::default(), Lens::default().cost(slow));
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(
        lenses,
        clock,
        PlayerConfig {
            gpu_slots: 4,
            ..config(64)
        },
    );
    player.open_streams("pair.synthetic".into(), vec![Some(0), Some(1)]);
    lands(&player, &[0, 0]);
    player.step(8);
    lands(&player, &[8, 8]);
    let perf = player.perf();
    // Each stream's p50 and count against the frames its worker handed
    // out, each of which records its decode once.
    let check = |of: &dyn Fn(usize) -> StageSummary, handed: [u64; 2]| -> Result<(), String> {
        let (fast, slowed) = (of(0), of(1));
        let ms = slow.as_secs_f32() * 1000.0;
        let p50 = |s: &StageSummary| s.p50.unwrap_or(f32::NAN);
        if !(p50(&slowed) >= ms && p50(&fast) < p50(&slowed)) {
            return Err(format!(
                "p50s of {:?} and {:?} ms, lens 1 costing {ms} ms",
                fast.p50, slowed.p50
            ));
        }
        if [fast.recorded, slowed.recorded] != handed {
            return Err(format!(
                "{} and {} recorded, {handed:?} handed out",
                fast.recorded, slowed.recorded
            ));
        }
        Ok(())
    };
    let handed = || {
        let s = snapshot(&player);
        let n: Vec<(u64, u64)> = s
            .streams
            .iter()
            .map(|s| (s.handed_out, s.decoded))
            .collect();
        (n.len() == 2 && n.iter().all(|&(_, d)| d >= 8)).then(|| [n[0].0, n[1].0])
    };
    // Settled once the window ahead is full and the workers idle.
    let settled = until(WAIT, || {
        let h = handed()?;
        check(&|i| perf.decode_of(i), h).is_ok().then_some(h)
    });
    let Some(h) = settled else {
        let h = handed().expect("each stream never decoded 8 frames");
        panic!("{}", check(&|i| perf.decode_of(i), h).unwrap_err());
    };
    assert_eq!(
        perf.decode_of(2),
        StageSummary::default(),
        "a stream past the open's"
    );
    eprintln!(
        "handed out {h:?}; lens 0 {:?}, lens 1 {:?}",
        perf.decode_of(0),
        perf.decode_of(1)
    );
    must_fail(
        "both streams read from the shared ring",
        check(&|_| perf.summary(Stage::Decode), h),
    );
    common::join(player);
}

/// A keyframe seek back lands on a keyframe the cache doesn't hold, and
/// decoding on from it to the time asked for fills the cache: the frame
/// it landed on must stay until it is in a slot, though it is the
/// farthest behind the playhead.
#[test]
fn a_keyframe_seek_back_with_the_cache_full_lands_on_its_keyframe() {
    let frame = 64 * 32 * 3 / 2;
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(
        clip(120),
        clock.clone(),
        PlayerConfig {
            cache: CacheBudget::Bytes(8 * frame),
            ..config(64)
        },
    );
    player.open("clip.synthetic".into());
    show(&player, 0);
    player.play();
    for k in 1..=60 {
        clock.set(at(k), Instant::now());
        show(&player, k);
    }
    player.pause();
    // Keyframes every 8: 45 lands on 40, then a scrub back, each seek
    // once the one before is on screen.
    for (k, key) in [(45, 40), (37, 32), (29, 24), (21, 16), (5, 0)] {
        player.seek(at(k), SeekMode::Keyframe);
        lands(&player, &[key]);
        assert_eq!(snapshot(&player).clock, at(key));
    }
    common::join(player);
}

/// FFmpeg's backend, with a device stood in for by software that fails
/// frame `plan.frame` "as hardware" (as synth's fallback tests do): on
/// every stream, or on stream `only` alone, the others stood in for by
/// software that fails nowhere. Its timing tables are the file's, or
/// none without `tables`, as a backend that reads none answers.
#[derive(Debug)]
struct FaultBackend {
    inner: FfmpegBackend,
    plan: FaultPlan,
    only: Option<usize>,
    tables: bool,
}

impl MediaBackend for FaultBackend {
    fn name(&self) -> &'static str {
        "fault"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        let failing = self.only.is_none_or(|s| req.stream.unwrap_or(0) == s);
        let plan = if failing {
            self.plan
        } else {
            FaultPlan {
                frame: u64::MAX,
                ..self.plan
            }
        };
        let req = VideoRequest {
            decode: DecodeMode::Hardware {
                kind: HwKind::VaApi,
                device: None,
                fallback: Fallback::Software,
            },
            fault: Some(plan),
            ..req.clone()
        };
        self.inner.open_video(path, &req)
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        if self.tables {
            self.inner.track_timing(path, stream)
        } else {
            Ok(None)
        }
    }
}

fn h264(dir: &TempDir) -> PathBuf {
    media::write(
        &Spec {
            name: "h264".into(),
            codec: Codec::H264,
            gop: Some(Gop {
                keyint: 8,
                bframes: 3,
                open: true,
                radl: 0,
            }),
            frames: 30,
            ..Spec::default()
        },
        &dir.0,
    )
    .unwrap()
}

#[test]
fn a_fallback_from_a_failing_device_reaches_the_snapshot() {
    let dir = TempDir::new("fault");
    let path = h264(&dir);
    let backend = FaultBackend {
        inner: FfmpegBackend::new(),
        plan: FaultPlan {
            frame: 10,
            fault: Fault::Decode,
            stand_in: true,
        },
        only: None,
        tables: true,
    };
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(backend, clock.clone(), config(64));
    player.open(path);
    let mut seen = Vec::new();
    show_seen(&player, 0, &mut seen);
    player.play();
    // Every frame in turn, the failing one and those after it included
    // (the worker decodes ahead, so it fell back by now, or soon).
    for k in 1..=20 {
        clock.set(at(k), Instant::now());
        show_seen(&player, k, &mut seen);
    }
    assert_eq!(seen, (0..=20).map(at).collect::<Vec<_>>());
    let snap = snapshot(&player);
    let s = &snap.streams[0];
    assert!(
        matches!(
            s.fallback,
            Some((HwKind::VaApi, FallbackReason::Failed { .. }))
        ),
        "{:?}",
        s.fallback
    );
    assert!(
        matches!(s.decode, Some(DecodePath::FellBack { .. })),
        "{:?}",
        s.decode
    );
    let fell: Vec<_> = player
        .events()
        .into_iter()
        .filter(|e| matches!(e, PlayerEvent::FellBack { .. }))
        .collect();
    assert_eq!(fell.len(), 1, "{fell:?}");
    assert_eq!(player.perf().count(Counter::Dropped), 0);
    common::join(player);
}

/// `FaultBackend` on a 2×64² two-track MP4 without the GOP fault, its
/// plan on lens 1 only: the pair locks (no `LockRefused`), lens 0 stays
/// on hardware, pairs keep coming under the pacing rule, and the notice
/// comes exactly once (M3 plan section 9). Its controls: the fault on
/// both lenses, which falls lens 0 back too, so that the check of lens
/// 0's path can fail; and the backend answering no tables, which refuses
/// the lock with `"timing"`.
#[test]
fn a_fallback_on_one_lens_keeps_the_pair_locked() {
    let dir = TempDir::new("pair-fallback");
    let spec = media::pairs_64()
        .into_iter()
        .find(|p| p.name == media::PAIR_64_MATCHED)
        .unwrap()
        .scaled(64, 90);
    let path = media::write_pair(&spec, &dir.0).unwrap();
    let rate = FrameRate::FPS_29_97;
    // Lens 1's stand-in device fails its 45th frame, once the window
    // (1 s ahead of the pair) gets there in play. Opened locked, with the
    // file's tables or none: the lock's status once both first frames
    // show, and the player.
    let open = |tables: bool, only: Option<usize>| {
        let backend = FaultBackend {
            inner: FfmpegBackend::new(),
            plan: FaultPlan {
                frame: 45,
                fault: Fault::Decode,
                stand_in: true,
            },
            only,
            tables,
        };
        let clock = Arc::new(ManualClock::new(rate.frame_duration()));
        let player = player(backend, clock.clone(), config(64));
        player.open_locked(path.clone(), [0, 1], LockSpec::default());
        let paired = until(WAIT, || {
            let p = player.present(Instant::now())?;
            let times: Vec<_> = p.frames.iter().map(|f| f.frame.time).collect();
            (times == [Time::ZERO; 2]).then_some(())
        });
        assert!(paired.is_some(), "the first pair never showed");
        let status = snapshot(&player).lock.map(|l| l.status);
        (player, clock, status)
    };
    // What the player said of the lock, and of fallbacks, by stream.
    let said = |events: Vec<PlayerEvent>, fell: &mut Vec<usize>, refused: &mut Vec<_>| {
        for e in events {
            match e {
                PlayerEvent::FellBack { stream, .. } => fell.push(stream),
                PlayerEvent::LockRefused { field } => refused.push(field),
                _ => {}
            }
        }
    };
    // Lens 0 on hardware, lens 1 fallen back.
    let one_fell = |paths: &[Option<DecodePath>]| {
        matches!(
            paths,
            [
                Some(DecodePath::Hardware {
                    kind: HwKind::VaApi
                }),
                Some(DecodePath::FellBack { .. })
            ]
        )
    };
    let (player, clock, status) = open(true, Some(1));
    let (mut fell, mut refused) = (Vec::new(), Vec::new());
    said(player.events(), &mut fell, &mut refused);
    assert_eq!((status, &refused[..]), (Some(LockStatus::Locked), &[][..]));
    // Played to the end, the clock moving on a frame once both lenses'
    // frames there are up: the other tests here share lavapipe's one
    // device, and while they use it an upload can take longer than a
    // frame, so a clock on the wall would outrun the slots whatever the
    // lock did. A pair that froze at the fallback would still stop the
    // clock short of the end.
    let samples = pacing::play_steady(&player, &clock, rate, 90, [0, 1], WAIT, |_, _| {});
    let paced = pacing::pacing(&samples, rate);
    said(player.events(), &mut fell, &mut refused);
    let snap = snapshot(&player);
    common::join(player);
    if let Err(e) = paced {
        panic!("{e:?}");
    }
    assert_eq!((fell, refused), (vec![1], vec![]));
    assert_eq!(snap.lock.map(|l| l.status), Some(LockStatus::Locked));
    let paths: Vec<_> = snap.streams.iter().map(|s| s.decode.clone()).collect();
    assert!(one_fell(&paths), "{paths:?}");

    // Control: the fault on both lenses, and both fall back.
    let (player, clock, status) = open(true, None);
    assert_eq!(status, Some(LockStatus::Locked));
    let _ = pacing::play_steady(&player, &clock, rate, 90, [0, 1], WAIT, |_, _| {});
    let mut fell = Vec::new();
    said(player.events(), &mut fell, &mut Vec::new());
    let snap = snapshot(&player);
    common::join(player);
    let paths: Vec<_> = snap.streams.iter().map(|s| s.decode.clone()).collect();
    must_fail("the fault on both lenses", one_fell(&paths));
    fell.sort_unstable();
    assert_eq!(fell, [0, 1], "{paths:?}");

    // Control: no tables, and the lock is refused.
    let (player, _, status) = open(false, Some(1));
    let mut refused = Vec::new();
    said(player.events(), &mut Vec::new(), &mut refused);
    common::join(player);
    must_fail("no tables", status == Some(LockStatus::Locked));
    assert_eq!(
        (status, refused),
        (
            Some(LockStatus::Refused { field: "timing" }),
            vec!["timing"]
        )
    );
}

/// FFmpeg's backend, with every Vulkan decode on FFmpeg's device on
/// lavapipe, which has no video decode, whatever GPU the machine has:
/// left to itself the backend opens the GPU behind the default render
/// node, which decodes H.264 on odin. Pinned by name, as synth's fallback
/// tests do it; a render node that matches no device would not do,
/// since the backend then takes the first GPU listed.
#[derive(Debug)]
struct LavapipeBackend {
    inner: FfmpegBackend,
    lavapipe: Arc<HwDevice>,
}

impl LavapipeBackend {
    fn new() -> Self {
        let lavapipe = open_hw_device("vulkan", Some("llvmpipe")).unwrap_or_else(|e| {
            panic!(
                "{e}; Tier 1 needs FFmpeg's Vulkan device on Mesa's lavapipe \
                 (mesa-vulkan-drivers on Fedora and Ubuntu, vulkan-swrast on Arch)"
            )
        });
        LavapipeBackend {
            inner: FfmpegBackend::new(),
            lavapipe,
        }
    }
}

impl MediaBackend for LavapipeBackend {
    fn name(&self) -> &'static str {
        "lavapipe"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        let decode = match &req.decode {
            DecodeMode::Hardware {
                kind: HwKind::Vulkan,
                fallback,
                ..
            } => DecodeMode::Hardware {
                kind: HwKind::Vulkan,
                device: Some(self.lavapipe.clone()),
                fallback: *fallback,
            },
            other => other.clone(),
        };
        let req = VideoRequest {
            decode,
            ..req.clone()
        };
        self.inner.open_video(path, &req)
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

#[test]
fn auto_picks_vulkan_from_doctor_and_falls_back_on_lavapipe() {
    let dir = TempDir::new("auto");
    let path = h264(&dir);
    // Doctor's checks said Vulkan decodes H.264 here and VA-API doesn't;
    // the Vulkan device the decoder gets is lavapipe's, which decodes
    // nothing.
    let check = |kind, result| HwDecodeCheck {
        format: "H.264 High".into(),
        kind,
        result,
        reason: None,
    };
    let hw = HwSupport {
        checks: vec![
            check(HwKind::VaApi, CheckResult::Fails),
            check(HwKind::Vulkan, CheckResult::Works),
        ],
    };
    // The checks given with the parts, then kept by the GUI's startup
    // check after the open asked for them: the open waits for those
    // rather than running its own, which would find Vulkan failing here.
    for later in [false, true] {
        let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
        let mut parts = PlayerParts::new(Arc::new(LavapipeBackend::new()), gpu().clone(), clock);
        let mut keeper = None;
        if later {
            let (k, promise) = HwPromise::new();
            keeper = Some(k);
            parts.hw_later = Some(promise);
        } else {
            parts.hw = Some(hw.clone());
        }
        let player = Player::new(
            parts,
            PlayerConfig {
                decoder: DecoderPreference::Auto,
                ..config(64)
            },
        )
        .unwrap();
        player.open(path.clone());
        if let Some(k) = keeper {
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(snapshot(&player).state, PlayState::Opening);
            k.keep(hw.clone());
        }
        show(&player, 0);
        let snap = snapshot(&player);
        let s = &snap.streams[0];
        let choice = s.choice.as_deref().unwrap_or_default();
        assert!(choice.starts_with("Vulkan"), "later {later}: {choice}");
        assert!(
            matches!(
                s.fallback,
                Some((
                    HwKind::Vulkan,
                    FallbackReason::Refused(_) | FallbackReason::DeviceUnavailable(_)
                ))
            ),
            "{:?}",
            s.fallback
        );
        assert!(player.events().iter().any(|e| matches!(
            e,
            PlayerEvent::FellBack {
                from: HwKind::Vulkan,
                ..
            }
        )));
        common::join(player);
    }
}

/// Audio that is ready to play only when the test says so, on a clock the
/// test moves.
#[derive(Debug)]
struct FakeAudio {
    clock: Arc<ManualClock>,
    ready: AtomicBool,
}

impl AudioOutput for FakeAudio {
    fn clock(&self) -> Arc<dyn Clock> {
        self.clock.clone()
    }

    fn ready(&self, _ahead: Duration) -> bool {
        self.ready.load(Ordering::Acquire)
    }
}

#[derive(Debug)]
struct FakeAudioFactory(Arc<FakeAudio>);

impl AudioOutputFactory for FakeAudioFactory {
    fn open(
        &self,
        _path: &Path,
        _stop: &StopToken,
        _threads: &PlayerThreads,
    ) -> Result<Option<Arc<dyn AudioOutput>>, PlayerError> {
        Ok(Some(self.0.clone()))
    }
}

#[test]
fn playback_after_a_seek_waits_for_the_audio_preroll() {
    let audio = Arc::new(FakeAudio {
        clock: Arc::new(ManualClock::new(RATE.frame_duration())),
        ready: AtomicBool::new(true),
    });
    let own = Arc::new(ManualClock::new(RATE.frame_duration()));
    let parts = PlayerParts {
        audio: Some(Arc::new(FakeAudioFactory(audio.clone()))),
        ..PlayerParts::new(Arc::new(clip(120)), gpu().clone(), own.clone())
    };
    let player = Player::new(parts, config(64)).unwrap();
    player.open("clip.synthetic".into());
    show(&player, 0);
    assert!(snapshot(&player).has_audio);
    player.play();
    // Video follows the audio's clock, not its own.
    let _ = player.present(Instant::now());
    assert!(audio.clock.is_running() && !own.is_running());
    audio.ready.store(false, Ordering::Release);
    player.seek(at(50), SeekMode::Exact);
    show(&player, 50);
    // The frame is up, and then the frames after it that the video's
    // preroll waits for (which a loaded machine takes a while to upload:
    // odin, running the engine tests side by side, took more than the
    // 40 ms this once gave); the audio isn't ready, so the clock waits.
    let prerolled = until(WAIT, || {
        let _ = player.present(Instant::now());
        let views = player.slots().views();
        (1..=PREROLL_FRAMES as i64)
            .all(|k| {
                views
                    .iter()
                    .any(|v| v.state == SlotState::Ready && v.frame.time == at(50 + k))
            })
            .then_some(())
    });
    assert!(
        prerolled.is_some(),
        "the video's preroll never came in: {:?}",
        player.slots().views()
    );
    for _ in 0..20 {
        let _ = player.present(Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!audio.clock.is_running());
    assert_eq!(snapshot(&player).state, PlayState::Seeking);
    audio.ready.store(true, Ordering::Release);
    let _ = player.present(Instant::now());
    assert!(audio.clock.is_running());
    assert_eq!(audio.clock.now(), at(50));
    assert_eq!(snapshot(&player).state, PlayState::Playing);
    common::join(player);
}

/// Audio that takes a while to open, and gives up if its open is
/// stopped, as a real device's would.
#[derive(Debug)]
struct SlowAudioFactory(Arc<FakeAudio>);

impl AudioOutputFactory for SlowAudioFactory {
    fn open(
        &self,
        _path: &Path,
        stop: &StopToken,
        _threads: &PlayerThreads,
    ) -> Result<Option<Arc<dyn AudioOutput>>, PlayerError> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) {
            if stop.is_stopped() {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(Some(self.0.clone()))
    }
}

#[test]
fn a_seek_while_the_audio_opens_keeps_the_audio() {
    let audio = Arc::new(FakeAudio {
        clock: Arc::new(ManualClock::new(RATE.frame_duration())),
        ready: AtomicBool::new(true),
    });
    let parts = PlayerParts {
        audio: Some(Arc::new(SlowAudioFactory(audio.clone()))),
        ..PlayerParts::new(
            Arc::new(clip(120)),
            gpu().clone(),
            Arc::new(ManualClock::new(RATE.frame_duration())),
        )
    };
    let player = Player::new(parts, config(64)).unwrap();
    player.open("clip.synthetic".into());
    // Seeks stop the requests before them, not the open's audio.
    player.seek(at(10), SeekMode::Exact);
    player.seek(at(20), SeekMode::Exact);
    show(&player, 20);
    let has_audio = until(WAIT, || {
        let s = player.snapshot();
        s.fresh.then_some(s.has_audio)
    });
    assert_eq!(has_audio, Some(true));
    common::join(player);
}

#[test]
fn new_settings_reach_the_threads() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(30), clock, config(64));
    player.set_config(PlayerConfig {
        gpu_slots: 3,
        ..config(32)
    });
    let budget = until(WAIT, || {
        let b = player.cache().stats().budget;
        (b == 32 << 20).then_some(b)
    });
    assert!(budget.is_some());
    assert_eq!(player.slots().active(), 3);
    let snap = until(WAIT, || {
        let s = player.snapshot();
        s.budget.filter(|b| b.bytes == 32 << 20).map(|_| s)
    });
    assert!(snap.is_some());
    common::join(player);
}

/// Risk 11's acceptance (M1 plan, slice 5): 5.7K frames, 25 MB each,
/// through a 256 MiB cache and four GPU slots on lavapipe, frame by frame
/// on a `ManualClock`: every frame plays, and the cache never holds more
/// than its budget.
#[test]
fn a_5k7_source_plays_inside_a_256_mib_cache() {
    let backend = SyntheticBackend::new(SyntheticClip {
        width: 5760,
        height: 2880,
        frames: 60,
        keyint: 30,
        ..SyntheticClip::default()
    });
    let budget = 256u64 << 20;
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(backend, clock.clone(), config(256));
    player.open("5k7.synthetic".into());
    let start = Instant::now();
    let mut peak = 0;
    let mut watch = |player: &Player| {
        let s = player.cache().stats();
        assert!(s.bytes <= budget, "{} bytes held of {budget}", s.bytes);
        peak = peak.max(s.bytes);
    };
    let first = until(WAIT, || {
        watch(&player);
        player.present(Instant::now())
    });
    assert_eq!(first.map(|p| pts(&p)), Some(vec![0]));
    player.play();
    for k in 1..60 {
        clock.set(at(k), Instant::now());
        let shown = until(WAIT, || {
            watch(&player);
            let p = player.present(Instant::now())?;
            (pts(&p) == [k]).then_some(())
        });
        assert!(shown.is_some(), "frame {k} never came up");
    }
    let took = start.elapsed();
    let snap = snapshot(&player);
    let stats = player.cache().stats();
    eprintln!(
        "60 frames of 5.7K in {took:?}; peak {} MiB of {}, {} frames of {} MB, upload cpu {:?}",
        peak >> 20,
        budget >> 20,
        budget / stats.frame_bytes,
        stats.frame_bytes / 1_000_000,
        snap.perf.stage(spherecut_playback::Stage::UploadCpu)
    );
    assert!(!stats.too_small);
    assert!(peak > budget / 2, "the cache never filled: {peak}");
    assert_eq!(snap.perf.counter(Counter::Dropped), 0);
    assert!(snap.perf.counter(Counter::FramesShown) >= 60);
    assert!(player.events().iter().all(|e| !matches!(
        e,
        PlayerEvent::CacheTooSmall { .. } | PlayerEvent::SlotDropped { .. }
    )));
    common::join(player);
}

/// What [`at_rate`] saw: each present's frame, the skipped and dropped
/// counts, and the player and its clock, playing still.
struct AtRate {
    shown: Vec<i64>,
    counts: (u64, u64),
    player: Player,
    clock: Arc<ManualClock>,
    now: Instant,
}

/// A 60 Hz display's present interval, as the presents are given it.
const INTERVAL: Duration = Duration::from_nanos(16_666_667);

/// `rate` as a rational: a whole number, or over `den`.
fn rate(num: i64, den: i64) -> Rational {
    Rational::new(num, den).unwrap()
}

/// A 30 fps clip of 600 frames on six slots, shown at frame `from` and
/// played at `r` (M5.7), presented every [`INTERVAL`] at the instants
/// given, the clock moved on by `wall` of wall time (times `r` of media
/// time) before each of `presents` presents, once the frame due then is
/// Ready in a slot. Every present shows the frame at or before its time.
fn at_rate(r: Rational, from: i64, presents: usize, wall: Time) -> AtRate {
    at_rate_on(
        clip(600),
        "clip.synthetic".into(),
        config(64),
        r,
        from,
        presents,
        wall,
    )
}

/// [`at_rate`] on `path` through `backend`, a 30 fps file, with `config`
/// (on six slots).
fn at_rate_on(
    backend: impl MediaBackend + 'static,
    path: PathBuf,
    config: PlayerConfig,
    r: Rational,
    from: i64,
    presents: usize,
    wall: Time,
) -> AtRate {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = player(
        backend,
        clock.clone(),
        PlayerConfig {
            gpu_slots: 6,
            ..config
        },
    );
    player.open(path);
    show(&player, 0);
    if from != 0 {
        player.seek(at(from), SeekMode::Exact);
        show(&player, from);
    }
    // More presents than the median is taken over, all an interval apart.
    let mut now = Instant::now();
    for _ in 0..40 {
        now += INTERVAL;
        let _ = player.present(now);
    }
    assert!(player.set_rate(r), "{r:?}");
    assert_eq!(player.rate(), r);
    player.play_at(now);
    let epoch = snapshot(&player).epoch;
    let due = |t: Time| {
        RATE.time_to_frame(t, spherecut_core::Rounding::Floor)
            .unwrap()
    };
    let mut shown = vec![from];
    for _ in 0..presents {
        let next = clock
            .now()
            .checked_add(Time(wall.0.checked_mul(r).unwrap()))
            .unwrap();
        let k = due(next);
        if k >= 0 {
            let up = until(WAIT, || {
                player
                    .slots()
                    .views()
                    .iter()
                    .any(|v| {
                        v.frame.epoch == epoch
                            && v.frame.time == at(k)
                            && matches!(v.state, SlotState::Ready | SlotState::Shown)
                    })
                    .then_some(())
            });
            assert!(
                up.is_some(),
                "frame {k} never went up at {r:?}: cache {:?}, held {:?}",
                player.cache().stats(),
                player
                    .cache()
                    .held()
                    .iter()
                    .map(|(_, f)| f.pts)
                    .collect::<Vec<_>>()
            );
        }
        clock.advance(wall);
        now += INTERVAL;
        let p = player.present(now).expect("a frame presented");
        assert!(p.frames[0].frame.time <= p.time.max(Time::ZERO), "{p:?}");
        shown.push(due(p.frames[0].frame.time));
        // The playhead reaches the cache, as the next UI frame would give
        // it when the lock was busy.
        let time = p.time;
        drop(p);
        let given = until(WAIT, || {
            (player.cache().playhead() == time)
                .then_some(())
                .or_else(|| player.present(now).and(None))
        });
        assert!(
            given.is_some() || time < Time::ZERO,
            "the playhead never reached {time:?}"
        );
    }
    let perf = player.perf().clone();
    AtRate {
        shown,
        counts: (perf.count(Counter::Skipped), perf.count(Counter::Dropped)),
        player,
        clock,
        now,
    }
}

/// The frames due at each present of [`at_rate`]: frame `from`, then the
/// frame at `from` plus `n` presents of `wall` at `r`, as a frame index.
fn due_at(from: i64, presents: usize, wall: Time, r: Rational) -> Vec<i64> {
    (0..=presents as i64)
        .map(|n| {
            let t = at(from)
                .checked_add(Time(
                    wall.0
                        .checked_mul(r)
                        .unwrap()
                        .checked_mul(Rational::from_integer(n))
                        .unwrap(),
                ))
                .unwrap();
            RATE.time_to_frame(t, spherecut_core::Rounding::Floor)
                .unwrap()
                .max(0)
        })
        .collect()
}

/// A present's interval of wall time, as the clock is moved.
fn present_interval() -> Time {
    Time(Rational::new(1, 60).unwrap())
}

/// Fast forward (M5.7): at 2x, 4x and 8x each present of a 60 Hz display
/// shows the frame due at the clock's time, one, two and four frames on;
/// the frames the rate passes over are skipped, not dropped. A stall
/// still drops what it passes over beyond a present's share. The control
/// passes the same frames at 1x, the clock moved as far by hand: each is
/// dropped, since nothing there is the rate's.
#[test]
fn fast_forward_shows_the_frames_due_and_skips_what_the_rate_passes_over() {
    let wall = present_interval();
    for (r, per) in [(2, 1), (4, 2), (8, 4)] {
        let run = at_rate(rate(r, 1), 0, 60, wall);
        assert_eq!(run.shown, due_at(0, 60, wall, rate(r, 1)), "{r}x");
        assert_eq!(run.counts, (60 * (per - 1), 0), "{r}x");
        // A stall: four presents' time at once.
        let AtRate {
            player,
            clock,
            mut now,
            ..
        } = run;
        let before = player.perf().count(Counter::Skipped);
        clock.advance(Time(wall.0.checked_mul(Rational::from_integer(4)).unwrap()));
        let k = 60 * per as i64 + 4 * per as i64;
        let mut seen = vec![60 * per as i64];
        let up = until(WAIT, || {
            now += Duration::from_nanos(1);
            let p = player.present(now)?;
            let shown = pts(&p)[0];
            if seen.last() != Some(&shown) {
                seen.push(shown);
            }
            (shown == k).then_some(())
        });
        assert!(
            up.is_some(),
            "{r}x: frame {k} never came up after the stall"
        );
        let skipped = player.perf().count(Counter::Skipped) - before;
        let dropped = player.perf().count(Counter::Dropped);
        // What came up on the way (the frames in slots first) shared the
        // frames passed over: each show's share up to the rate's skipped,
        // the rest dropped.
        let gaps: Vec<u64> = seen.windows(2).map(|w| (w[1] - w[0] - 1) as u64).collect();
        let share: u64 = gaps.iter().map(|&g| g.min(per - 1)).sum();
        let passed: u64 = gaps.iter().sum();
        assert_eq!(
            (skipped, dropped),
            (share, passed - share),
            "{r}x: {seen:?}"
        );
        assert!(dropped >= 1, "{r}x: the stall dropped nothing: {seen:?}");
        common::join(player);
    }
    // Control: 1x with the clock moved two frames a present by hand.
    let twice = Time(wall.0.checked_mul(Rational::from_integer(4)).unwrap());
    let run = at_rate(Rational::ONE, 0, 30, twice);
    assert_eq!(run.shown, due_at(0, 30, twice, Rational::ONE));
    let counts = must_fail("the same frames passed at 1x", is(run.counts, &(30, 0)));
    assert_eq!(counts, (0, 30));
    common::join(run.player);
}

/// Slow motion (M5.7): at ½ and ¼ each frame holds for four and eight
/// presents of a 60 Hz display, and nothing is skipped or dropped.
#[test]
fn slow_motion_holds_each_frame_and_passes_none_over() {
    let wall = present_interval();
    for (den, hold) in [(2, 4), (4, 8)] {
        let r = rate(1, den);
        let run = at_rate(r, 30, 48, wall);
        assert_eq!(run.shown, due_at(30, 48, wall, r), "1/{den}");
        let mut runs: Vec<(i64, usize)> = Vec::new();
        for &k in &run.shown[1..] {
            match runs.last_mut() {
                Some((j, n)) if *j == k => *n += 1,
                _ => runs.push((k, 1)),
            }
        }
        // Each frame whole between the first and the last.
        assert!(
            runs[1..runs.len() - 1].iter().all(|&(_, n)| n == hold),
            "1/{den}: {runs:?}"
        );
        assert_eq!(run.counts, (0, 0), "1/{den}");
        common::join(run.player);
    }
}

/// Reverse (M5.7): at −1 and −4 each present shows the frame due at the
/// clock's time going back, frame by frame across keyframes (one every
/// eight frames), the workers decoding each stretch before the frames
/// held; the frames −4 passes over are the rate's, skipped. Backwards
/// past the start, it stops on the first frame.
#[test]
fn reverse_shows_the_frames_before_in_order_across_keyframes_and_stops_at_the_start() {
    let wall = present_interval();
    for (r, per, from) in [(-1, 0, 100), (-4, 2, 200)] {
        let run = at_rate(rate(r, 1), from, 80, wall);
        let want = due_at(from, 80, wall, rate(r, 1));
        assert_eq!(run.shown, want, "{r}x");
        assert!(run.shown.windows(2).all(|w| w[1] <= w[0]), "{r}x");
        // Across five keyframes at -1, twenty at -4, short of the start.
        let end = from + 40 * r;
        assert_eq!(run.shown.last(), Some(&end), "{r}x: {:?}", run.shown);
        assert!(end > 0);
        let skipped = if per == 0 { 0 } else { 80 * (per - 1) };
        assert_eq!(run.counts, (skipped, 0), "{r}x");
        assert_eq!(player_decode_dropped(&run.player), 0, "{r}x");
        assert!(!snapshot(&run.player).behind, "{r}x");
        common::join(run.player);
    }
    // From frame 20 at -8: 16, 12, 8, 4, 0, then past the start.
    let run = at_rate(rate(-8, 1), 20, 6, wall);
    assert_eq!(run.shown, [20, 16, 12, 8, 4, 0, 0]);
    let s = snapshot(&run.player);
    assert!(!s.playing && !s.want_play, "{s:?}");
    assert_eq!(s.clock, Time::ZERO);
    assert!(
        run.player
            .events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::Ended))
    );
    common::join(run.player);
}

/// Reverse over open GOPs (the M5.7 review's finding C): the B-frames
/// shown before each keyframe but decoded after it (x264's open GOP) are
/// where a keyframe seek into them lands on that keyframe, so the stretch
/// before it is decoded from the keyframe before, and every frame comes
/// up in turn, nothing dropped. The closed GOP is the control: its seeks
/// land before the time asked for.
#[test]
fn reverse_over_open_gops_shows_the_frames_before_each_keyframe() {
    let dir = TempDir::new("open-gop");
    let wall = present_interval();
    for open in [true, false] {
        let path = media::write(
            &Spec {
                name: format!("gop-{open}"),
                codec: Codec::H264,
                gop: Some(Gop {
                    keyint: 8,
                    bframes: 3,
                    open,
                    radl: 0,
                }),
                frames: 60,
                ..Spec::default()
            },
            &dir.0,
        )
        .unwrap();
        // From 50 back past the keyframes at 48, 40, 32 and 24 to 24.
        let run = at_rate_on(
            FfmpegBackend::new(),
            path,
            config(64),
            rate(-1, 1),
            50,
            52,
            wall,
        );
        assert_eq!(
            run.shown,
            due_at(50, 52, wall, rate(-1, 1)),
            "open GOP {open}"
        );
        assert_eq!(run.shown.last(), Some(&24));
        assert_eq!(player_decode_dropped(&run.player), 0, "open GOP {open}");
        common::join(run.player);
    }
}

/// Paused at −1 with the window before the playhead full (the M5.7
/// review's finding A), the workers stop decoding once the pass under
/// way ends: paused between frames, so that the window's reach isn't on
/// a frame's time; at 29.97 fps, whose frames a second back never land
/// on; and with the cache's bytes, not its reach, filling the window.
/// The first two had the worker decode the same stretch again and
/// again, none of it let in; the bytes case didn't here, a first pass's
/// frames overfilling the window, and is the cache's test
/// `back_reach_is_full_exactly_when_the_frame_before_would_not_go_in`
/// too, with the surface cap (synthetic frames hold no surface).
#[test]
fn paused_backwards_with_the_window_full_nothing_more_is_decoded() {
    // From frame 300 at −1, half a frame each present for `steps`
    // presents, then paused there.
    let case = |rate: FrameRate, width: u32, mib: u64, steps: usize| {
        let backend = SyntheticBackend::new(SyntheticClip {
            rate,
            width,
            height: width / 2,
            frames: 600,
            keyint: 60,
            ..SyntheticClip::default()
        });
        let clock = Arc::new(ManualClock::new(rate.frame_duration()));
        let player = player(backend, clock.clone(), config(mib));
        player.open("clip.synthetic".into());
        let from = rate.frame_to_time(300).unwrap();
        player.seek(from, SeekMode::Exact);
        let up = until(WAIT, || {
            let p = player.present(Instant::now())?;
            (p.frames[0].frame.time == from).then_some(())
        });
        assert!(up.is_some(), "frame 300 never came up");
        assert!(player.set_rate(Rational::from_integer(-1)));
        let mut now = Instant::now();
        player.play_at(now);
        let half = Time(
            rate.frame_duration()
                .0
                .checked_mul(Rational::new(1, 2).unwrap())
                .unwrap(),
        );
        for _ in 0..steps {
            clock.advance(half);
            now += INTERVAL;
            let time = player.present(now).expect("a frame presented").time;
            let given = until(WAIT, || {
                (player.cache().playhead() == time)
                    .then_some(())
                    .or_else(|| player.present(now).and(None))
            });
            assert!(given.is_some(), "the playhead never reached {time:?}");
        }
        player.pause_at(now);
        player
    };
    let players = [
        ("between frames", case(RATE, 64, 64, 101)),
        ("29.97", case(FrameRate::FPS_29_97, 64, 64, 100)),
        // About six frames of 640x320 in a stream's window.
        ("bytes", case(RATE, 640, 4, 100)),
    ];
    for (what, player) in &players {
        let full = until(WAIT, || {
            let _ = player.present(Instant::now());
            player
                .cache()
                .back_reach(0)
                .and_then(|(_, full)| full.then_some(()))
        });
        assert!(full.is_some(), "{what}: the window never filled");
    }
    // Once full, decoding stops: a pass under way when the window filled
    // runs to its end (the stretch it set out to fill), and then nothing
    // over a quarter of a second, the window still full. Without the fix
    // decoding never stopped: thousands of frames each quarter.
    let decoded = || -> Vec<u64> {
        players
            .iter()
            .map(|(_, p)| {
                let _ = p.present(Instant::now());
                p.perf().count(Counter::FramesDecoded)
            })
            .collect()
    };
    let mut last = Vec::new();
    let quiet = until(WAIT, || {
        let before = decoded();
        std::thread::sleep(Duration::from_millis(250));
        last = decoded().iter().zip(&before).map(|(a, b)| a - b).collect();
        last.iter().all(|&n| n == 0).then_some(())
    });
    assert!(
        quiet.is_some(),
        "decoded again and again while full: {last:?}"
    );
    for (what, player) in &players {
        let full = player.cache().back_reach(0).is_some_and(|(_, full)| full);
        assert!(full, "{what}: no longer full");
    }
    for (_, player) in players {
        common::join(player);
    }
}

/// Backwards with a span (the M5.7 review's finding B): a play that
/// crosses the span's start stops there, or with a looping span goes on
/// from its last frame; a play from before the start, looping or not,
/// runs on to the stream's start and stops there, as forward a play from
/// past the end plays on to the stream's end.
#[test]
fn backwards_a_span_acts_where_its_start_is_crossed_and_not_before() {
    // From frame `from` at −1, the clock a frame back at each present.
    let back = |from: i64, looping: bool, presents: i64| {
        let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
        let player = opened(clip(600), clock.clone(), config(64));
        player.set_span(Some(PlaySpan {
            start: at(200),
            end: at(400),
            looping,
        }));
        player.seek(at(from), SeekMode::Exact);
        show(&player, from);
        assert!(player.set_rate(rate(-1, 1)));
        let mut now = Instant::now();
        player.play_at(now);
        let mut shown = Vec::new();
        for _ in 0..presents {
            clock.advance(RATE.frame_duration());
            now += INTERVAL;
            if let Some(p) = player.present(now) {
                shown.push(
                    RATE.time_to_frame(p.frames[0].frame.time, spherecut_core::Rounding::Floor)
                        .unwrap(),
                );
            }
        }
        (player, shown)
    };
    let ended = |player: &Player| {
        player
            .events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::Ended))
    };
    // Before the start, looping or not: on to frame 0, and stopped there.
    for looping in [false, true] {
        let (player, shown) = back(30, looping, 40);
        assert!(
            shown.iter().all(|&k| k <= 30),
            "looping {looping}: {shown:?}"
        );
        let s = snapshot(&player);
        assert!(
            !s.want_play && s.clock == Time::ZERO,
            "looping {looping}: {s:?}"
        );
        assert!(ended(&player));
        common::join(player);
    }
    // Across the start: stopped on it.
    let (player, shown) = back(210, false, 20);
    assert!(shown.iter().all(|&k| (200..=210).contains(&k)), "{shown:?}");
    let s = snapshot(&player);
    assert!(!s.want_play && s.clock == at(200), "{s:?}");
    assert!(ended(&player));
    common::join(player);
    // Looping, across the start: on from the last frame.
    let (player, _) = back(210, true, 20);
    lands_on(&player, 399);
    assert!(snapshot(&player).want_play);
    common::join(player);
}

/// The A/V offset keeps the picture to the sound, which plays at 1 alone
/// (the M5.7 review's finding F): at 2x and at −1 a present is for the
/// clock's time, not the offset's 100 ms on, and backwards the span's
/// start is crossed where the clock crosses it, not three frames later.
/// At 1 the offset holds, the control.
#[test]
fn off_1_the_av_offset_moves_no_frame() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(
        clip(600),
        clock.clone(),
        PlayerConfig {
            av_offset_ms: 100,
            ..config(64)
        },
    );
    player.set_span(Some(PlaySpan {
        start: at(200),
        end: at(400),
        looping: false,
    }));
    player.seek(at(300), SeekMode::Exact);
    show(&player, 300);
    let hundred = Time(Rational::new(1, 10).unwrap());
    // The time of a present while it plays at `r`, and the clock's.
    let playing_at = |r: Rational| {
        player.pause();
        assert!(player.set_rate(r));
        player.play();
        let t = until(WAIT, || {
            let p = player.present(Instant::now())?;
            snapshot(&player).playing.then_some(p.time)
        })
        .expect("it never played");
        (t, clock.now())
    };
    let (t, c) = playing_at(Rational::ONE);
    let e = must_fail("the clock's time at 1", is(t, &c));
    eprintln!("control: {e:?}");
    assert_eq!(t, c.checked_add(hundred).unwrap());
    for r in [rate(2, 1), rate(-1, 1)] {
        let (t, c) = playing_at(r);
        assert_eq!(t, c, "{r:?}");
    }
    // Back from 210: stopped on 200 once the clock is at 199.
    player.pause();
    player.seek(at(210), SeekMode::Exact);
    lands_on(&player, 210);
    player.play();
    let mut now = Instant::now();
    for _ in 0..11 {
        clock.advance(RATE.frame_duration());
        now += INTERVAL;
        let _ = player.present(now);
    }
    let s = snapshot(&player);
    assert!(!s.want_play && s.clock == at(200), "{s:?}");
    common::join(player);
}

/// A step's instant path (the M5.7 review's finding J): a step back from
/// the span's first frame, before the span, then a play backwards runs
/// on from there to the stream's start, as after a seek there, instead
/// of taking the step for a play that crossed the span's start and
/// stopping on it.
#[test]
fn a_step_before_the_spans_start_then_a_play_back_plays_on() {
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(clip(30), clock.clone(), config(64));
    player.set_span(Some(PlaySpan {
        start: at(5),
        end: at(15),
        looping: false,
    }));
    player.seek(at(5), SeekMode::Exact);
    show(&player, 5);
    assert!(player.set_rate(rate(-1, 1)));
    // The frame before up in a slot, for the instant step.
    let up = until(WAIT, || {
        let _ = player.present(Instant::now());
        player
            .slots()
            .views()
            .iter()
            .any(|v| v.frame.time == at(4) && matches!(v.state, SlotState::Ready))
            .then_some(())
    });
    assert!(up.is_some(), "frame 4 never went up");
    player.step(-1);
    assert_eq!(snapshot(&player).clock, at(4), "not the instant step");
    player.play();
    let _ = player.present(Instant::now());
    clock.set(at(2), Instant::now());
    lands_on(&player, 2);
    let s = snapshot(&player);
    assert!(s.want_play, "{s:?}");
    assert!(
        !player
            .events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::Ended))
    );
    common::join(player);
}

fn player_decode_dropped(player: &Player) -> u64 {
    player.perf().count(Counter::DecodeDropped)
}

/// A decoder that can't keep up backwards (M5.7): the clock runs on, the
/// worker decodes the stretch holding the clock's time instead of the one
/// before what it holds, the frames between count as decode-dropped, and
/// the snapshot says the frame on screen is behind while it is. A step
/// forward at 1 again goes on from the frame at the playhead.
#[test]
fn reverse_plays_at_what_the_decoder_reaches_and_says_when_it_falls_short() {
    let backend = SyntheticBackend::new(SyntheticClip {
        frames: 600,
        keyint: 60,
        frame_cost: Duration::from_millis(3),
        ..SyntheticClip::default()
    });
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let player = opened(backend, clock.clone(), config(64));
    player.seek(at(500), SeekMode::Exact);
    show(&player, 500);
    assert!(player.set_rate(rate(-8, 1)));
    player.play();
    // The clock leaps back 210 frames: the frame on screen is behind it.
    clock.set(at(290), Instant::now());
    let behind = until(WAIT, || {
        let _ = player.present(Instant::now());
        snapshot(&player).behind.then_some(())
    });
    assert!(behind.is_some(), "never behind");
    // The frame on screen may lie after the clock until then.
    let up = until(WAIT, || {
        let p = player.present(Instant::now())?;
        (pts(&p) == [290]).then_some(())
    });
    assert!(up.is_some(), "frame 290 never came up");
    assert!(!snapshot(&player).behind);
    let dropped = player_decode_dropped(&player);
    let held: Vec<i64> = player.cache().held().iter().map(|(_, f)| f.pts).collect();
    // The stretch holding 290 is decoded from its keyframe, 240; nothing
    // between it and what was held from 500 back was made, and those
    // frames count as dropped. (How far back from 500 the worker decoded
    // before the clock leapt depends on the threads' timing: the gap is
    // taken from what is held, as the review's finding D asked.)
    assert!(held.contains(&240) && held.contains(&289), "{held:?}");
    let gap_end = held.iter().copied().filter(|&k| k >= 292).min().unwrap();
    assert!(gap_end >= 440, "frames passed over were made: {held:?}");
    assert!(
        dropped >= (gap_end - 292) as u64,
        "{dropped} dropped, the gap 292..{gap_end}"
    );
    // Forward again, paused: a step goes on from the frame shown.
    player.pause();
    assert!(player.set_rate(Rational::ONE));
    player.step(1);
    show(&player, 291);
    common::join(player);
}
