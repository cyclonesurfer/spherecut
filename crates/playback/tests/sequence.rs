//! The sequence player (M5.4, m5-plan 5.1 to 5.3, D123), on lavapipe
//! and synthetic files: a sequence of cuts between three files plays at
//! a display's cadence with the right clip and media time at every
//! present, and no frame shown twice or passed over at a cut (its
//! control opens the next file only at the cut); a razor's cut plays on
//! with no seek; a gap shows while the clock runs; seeks, steps across a
//! cut and the end; and shutting down joins both players.
//!
//! The three files are told apart by their widths, so a frame's size
//! says which file is on screen, and its time which of its frames.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use spherecut_core::project::plan::{SequencePlan, Shot};
use spherecut_core::project::{
    Caps, Clip, ClipId, Fingerprint, INITIAL_VIEW, Media, MediaId, MediaVideo, Project, Range,
    Sequence, Source, Stabilize, Track, TrackId, TrackKind,
};
use spherecut_core::{Clock, FrameRate, ManualClock, Time};
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioDecode, AudioRequest, MediaBackend, SeekMode, VideoDecode, VideoRequest,
};
use spherecut_media::mp4::TrackTiming;
use spherecut_media::probe::{ProbeError, ProbeReport};
use spherecut_playback::{
    Counter, MediaOpen, Player, PlayerConfig, PlayerParts, SequenceEvent, SequencePlayer,
    SequencePresented, SequenceShown,
};
use spherecut_synth::fake::{SyntheticBackend, SyntheticClip};
use spherecut_testkit::control::must_fail;

use common::{JOIN, gpu, until};

const RATE: FrameRate = FrameRate::FPS_30;
const WAIT: Duration = Duration::from_secs(20);
/// A 60 Hz display's present interval: two presents a frame.
const INTERVAL: Duration = Duration::from_nanos(16_666_667);
/// Frames in each file.
const FILE_FRAMES: u64 = 300;

fn at(k: u64) -> Time {
    RATE.frame_to_time(i64::try_from(k).unwrap()).unwrap()
}

/// Media 1 to 3's widths: 64, 96 and 128.
fn width(media: MediaId) -> u32 {
    32 + 32 * u32::try_from(media.0).unwrap()
}

/// The synthetic files `1.synthetic` to `3.synthetic`, each a
/// [`SyntheticClip`] of its own width, as the paths name them.
#[derive(Debug)]
struct Files(BTreeMap<String, SyntheticBackend>);

impl Files {
    fn new() -> Files {
        Files(
            (1..=3)
                .map(|m| {
                    let clip = SyntheticClip {
                        width: width(MediaId(m)),
                        height: 32,
                        rate: RATE,
                        frames: FILE_FRAMES,
                        keyint: 8,
                        frame_cost: Duration::ZERO,
                    };
                    (format!("{m}.synthetic"), SyntheticBackend::new(clip))
                })
                .collect(),
        )
    }

    fn of(&self, path: &Path) -> Result<&SyntheticBackend, MediaError> {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        self.0.get(name).ok_or_else(|| MediaError::Decode {
            path: path.to_path_buf(),
            reason: "no such synthetic file".into(),
        })
    }
}

impl MediaBackend for Files {
    fn name(&self) -> &'static str {
        "synthetic files"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.of(path).map_err(ProbeError::from)?.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        self.of(path)?.open_video(path, req)
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.of(path)?.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.of(path)?.track_timing(path, stream)
    }
}

fn opens() -> BTreeMap<MediaId, MediaOpen> {
    (1..=3)
        .map(|m| {
            (
                MediaId(m),
                MediaOpen::plain(format!("/clips/{m}.synthetic")),
            )
        })
        .collect()
}

/// A sequence player of [`Files`] on `clock`, on lavapipe.
fn sequence_player(clock: Arc<dyn Clock>) -> SequencePlayer {
    SequencePlayer::new(
        PlayerParts::new(Arc::new(Files::new()), gpu().clone(), clock),
        PlayerConfig {
            cache: spherecut_playback::CacheBudget::Bytes(64 << 20),
            ..PlayerConfig::default()
        },
        opens(),
    )
    .unwrap()
}

fn join(sp: SequencePlayer) {
    let report = sp.join(JOIN);
    assert!(report.is_clean(), "{report:?}");
}

/// A clip on the sequence's video track: `media`'s frames from `start`,
/// `len` of them, at sequence frame `at`.
#[derive(Debug, Clone, Copy)]
struct Cut {
    media: u64,
    at: u64,
    start: u64,
    len: u64,
}

/// A sequence of `cuts` on one video track at 30 fps, the clips numbered
/// from 1 in order.
fn sequence(cuts: &[Cut]) -> Sequence {
    let media = Media {
        id: MediaId::NEW,
        path: "/clips/1.synthetic".into(),
        fingerprint: Fingerprint {
            bytes: 1,
            head: "0000000000000000".into(),
        },
        video: MediaVideo {
            stream: 0,
            width: 64,
            height: 32,
            rate: RATE,
            duration: at(FILE_FRAMES),
        },
        source: Source::default(),
        caps: Caps::default(),
        stabilize: Stabilize::default(),
    };
    let project = Project::untitled(media, INITIAL_VIEW).unwrap();
    let mut seq = project.sequences()[0].clone();
    let template = seq.tracks[0].clips[0].clone();
    seq.rate = RATE;
    seq.tracks = vec![Track {
        id: TrackId(900),
        kind: TrackKind::Video,
        clips: cuts
            .iter()
            .zip(1..)
            .map(|(c, id)| Clip {
                id: ClipId(id),
                media: MediaId(c.media),
                at: at(c.at),
                source: Range {
                    start: at(c.start),
                    end: at(c.start + c.len),
                },
                link: None,
                ..template.clone()
            })
            .collect(),
        name: String::new(),
        muted: false,
        locked: false,
    }];
    seq
}

/// Cuts back to back from sequence frame 0: (media, start, len).
fn back_to_back(cuts: &[(u64, u64, u64)]) -> Vec<Cut> {
    let mut at = 0;
    cuts.iter()
        .map(|&(media, start, len)| {
            let c = Cut {
                media,
                at,
                start,
                len,
            };
            at += len;
            c
        })
        .collect()
}

/// What the plan says frame `k` shows: its clip, media and media time.
fn expected(plan: &SequencePlan, k: u64) -> Option<(ClipId, MediaId, Time)> {
    match plan.shot(k)? {
        Shot::Gap => None,
        Shot::Clip { clip, media, .. } => Some((clip, media, plan.source_time(k).unwrap()?)),
    }
}

/// Whether `p` shows sequence frame `k` as the plan says, its picture from
/// the right file at the right time.
fn check(plan: &SequencePlan, p: Option<&SequencePresented>, k: u64) -> Result<(), String> {
    let p = p.ok_or_else(|| format!("frame {k}: nothing presented"))?;
    let want = expected(plan, k);
    let got = match &p.shown {
        SequenceShown::Gap => None,
        SequenceShown::Clip {
            clip,
            media,
            time,
            presented,
        } => {
            let f = presented.frames.first().ok_or("a clip with no frame")?;
            if f.frame.time != *time || f.gpu.shape().size.0 != width(*media) {
                return Err(format!(
                    "frame {k}: said {media:?} at {time:?}, showed a frame {} wide at {:?}",
                    f.gpu.shape().size.0,
                    f.frame.time
                ));
            }
            Some((*clip, *media, *time))
        }
    };
    if got != want || p.frame != k {
        return Err(format!(
            "frame {k}: showed {got:?} for frame {}, not {want:?}",
            p.frame
        ));
    }
    Ok(())
}

/// Present at `now`, the clock standing at frame `k`, until `ready`,
/// each present showing frame `k`.
fn hold(
    sp: &SequencePlayer,
    plan: &SequencePlan,
    now: Instant,
    k: u64,
    what: &str,
    mut ready: impl FnMut() -> bool,
) -> Result<(), String> {
    let mut failed = Ok(());
    let done = until(WAIT, || {
        if let Err(e) = check(plan, sp.present(now).as_ref(), k) {
            failed = Err(e);
            return Some(());
        }
        ready().then_some(())
    });
    failed?;
    done.ok_or_else(|| format!("{what} not ready in {WAIT:?} at frame {k}"))
}

/// Seeks to `t` and presents at `now` until frame `k` shows.
fn shows_after_seek(
    sp: &SequencePlayer,
    plan: &SequencePlan,
    now: Instant,
    k: u64,
) -> SequencePresented {
    until(WAIT, || {
        sp.present(now)
            .filter(|p| check(plan, Some(p), k).is_ok() && sp.settled())
    })
    .unwrap_or_else(|| {
        panic!(
            "frame {k} never came up: {:?}",
            check(plan, sp.present(now).as_ref(), k)
        )
    })
}

/// 20 clips from the three files, back to back: razor cuts (clips 2, 8,
/// 11 and 19 go on from the one before), slips within a file (5, 13),
/// a file coming back where it left off but after another clip (7, 16),
/// each file's first and last frames (14, 20).
const GATE: [(u64, u64, u64); 20] = [
    (1, 10, 5),
    (1, 15, 4),
    (2, 40, 5),
    (3, 7, 6),
    (3, 50, 4),
    (1, 30, 5),
    (2, 45, 5),
    (2, 50, 4),
    (1, 100, 5),
    (3, 60, 5),
    (3, 65, 5),
    (2, 20, 4),
    (2, 10, 5),
    (1, 0, 6),
    (3, 200, 5),
    (1, 6, 4),
    (2, 290, 5),
    (3, 100, 4),
    (3, 104, 5),
    (1, 295, 5),
];

/// The first frames of the plan's runs but the first: where the media's
/// frames don't follow on from the frame before.
fn cuts(plan: &SequencePlan) -> Vec<u64> {
    (1..plan.count())
        .filter(|&k| {
            let (Some((_, m0, t0)), Some((_, m1, t1))) = (expected(plan, k - 1), expected(plan, k))
            else {
                return true;
            };
            m0 != m1 || t1 != t0.checked_add(RATE.frame_duration()).unwrap()
        })
        .collect()
}

/// What playing the gate's sequence counted: opens and seeks, the seeks
/// a newer one superseded, and frames skipped or dropped, over both players.
#[derive(Debug, PartialEq, Eq)]
struct Counts {
    opens_and_seeks: u64,
    superseded: u64,
    passed_over: u64,
}

/// Play the gate's sequence at a 60 Hz display's cadence on a manual
/// clock, moved a frame every two presents once the frame is ready: in a
/// slot within a run, and before a cut, the other player landed on the
/// cut's frame. Every present must show the frame under the clock, as
/// the plan says. `at_the_cut`: the control's switch.
fn gate(at_the_cut: bool) -> Result<Counts, String> {
    let seq = sequence(&back_to_back(&GATE));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let cuts = cuts(&plan);
    assert_eq!(cuts.len(), 15, "{cuts:?}");
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    sp.prepare_at_the_cut(at_the_cut);
    let mut now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    let mut run = || -> Result<(), String> {
        shows_after_seek(&sp, &plan, now, 0);
        sp.play_at(now);
        for k in 1..plan.count() {
            if cuts.contains(&k) {
                hold(&sp, &plan, now, k - 1, "the cut", || sp.settled())?;
            } else {
                hold(&sp, &plan, now, k - 1, "the frame", || {
                    sp.frame_ready(at(k))
                })?;
            }
            clock.set(at(k), now);
            for _ in 0..2 {
                now += INTERVAL;
                check(&plan, sp.present(now).as_ref(), k)?;
            }
        }
        // The end: paused on the last frame.
        clock.set(plan.span().end, now);
        now += INTERVAL;
        check(&plan, sp.present(now).as_ref(), plan.count() - 1)?;
        let s = sp.snapshot();
        if !s.at_end || s.playing || s.want_play {
            return Err(format!("not ended: {s:?}"));
        }
        if !sp
            .events()
            .iter()
            .any(|e| matches!(e, SequenceEvent::Ended))
        {
            return Err("no Ended".into());
        }
        Ok(())
    };
    let outcome = run();
    let [a, b] = sp.players();
    let count = |c: Counter| a.perf().count(c) + b.perf().count(c);
    let opens = |p: &Player| common::snapshot(p).epoch;
    let counts = Counts {
        opens_and_seeks: count(Counter::Seeks) + opens(a) + opens(b),
        superseded: count(Counter::SeeksSuperseded),
        passed_over: count(Counter::Skipped) + count(Counter::Dropped),
    };
    join(sp);
    outcome.map(|()| counts)
}

/// The gate: 20 clips from three files play at a display's cadence, each
/// present showing the right clip's frame at the right media time, no
/// frame twice or passed over at any of the 15 cuts between runs or the
/// 4 razor cuts; each run is one open or seek, so a razor's cut plays
/// straight on, and none is superseded or passes a frame over. The control opens
/// the next run's file only at its cut, as one player would: the cut
/// then shows the frame before it again.
#[test]
fn a_sequence_plays_its_cuts_at_a_displays_cadence_as_the_plan_says() {
    let started = Instant::now();
    let counts = gate(false).unwrap();
    assert_eq!(
        counts,
        Counts {
            opens_and_seeks: 16,
            superseded: 0,
            passed_over: 0,
        }
    );
    let e = must_fail("the next file opened at the cut", gate(true));
    assert!(e.starts_with("frame 9: showed Some((ClipId(2)"), "{e}");
    eprintln!("the gate and its control took {:?}", started.elapsed());
}

/// Play `seq` from its start at a 60 Hz display's cadence, as the gate
/// does, checking every present against the plan, and that the clock
/// runs through gaps; returns the player, paused at the end.
fn play_through(sp: &SequencePlayer, clock: &ManualClock, seq: &Sequence) -> Instant {
    let plan = SequencePlan::new(seq, None, &|_| None).unwrap();
    let cuts = cuts(&plan);
    let mut now = Instant::now();
    sp.set_sequence(seq, now).unwrap();
    shows_after_seek(sp, &plan, now, 0);
    sp.play_at(now);
    for k in 1..plan.count() {
        let ready = |k: u64| {
            if cuts.contains(&k) {
                sp.settled()
            } else {
                sp.frame_ready(at(k))
            }
        };
        hold(sp, &plan, now, k - 1, "the frame", || ready(k)).unwrap();
        clock.set(at(k), now);
        for _ in 0..2 {
            now += INTERVAL;
            check(&plan, sp.present(now).as_ref(), k).unwrap();
            assert!(sp.snapshot().playing, "paused at frame {k}");
        }
    }
    clock.set(plan.span().end, now);
    now += INTERVAL;
    check(&plan, sp.present(now).as_ref(), plan.count() - 1).unwrap();
    assert!(sp.snapshot().at_end);
    now
}

/// A gap shows as one while the clock runs through it, at the start and
/// between clips, and the clip after it shows its first frame on time.
#[test]
fn a_gap_shows_while_the_clock_runs_and_the_next_clip_comes_on_time() {
    let seq = sequence(&[
        Cut {
            media: 1,
            at: 3,
            start: 20,
            len: 5,
        },
        Cut {
            media: 2,
            at: 12,
            start: 40,
            len: 5,
        },
    ]);
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    play_through(&sp, &clock, &seq);
    join(sp);
}

/// Seeks and steps cross cuts as they move within a clip: a seek into a
/// clip's middle shows its frame and plays on from there across the next
/// cut; steps go over a cut between files and back, add up while on
/// their way, and go over a razor's cut; a play at the end starts again
/// from the first frame. Shutting down joins both players' threads.
#[test]
fn seeks_and_steps_cross_cuts_and_a_play_at_the_end_starts_again() {
    let seq = sequence(&back_to_back(&GATE));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    let mut now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    shows_after_seek(&sp, &plan, now, 0);
    // Into clip 7's middle (sequence frames 34 to 38), then playing over
    // its razor's cut into clip 8 and the cut to clip 9 (frame 43).
    sp.seek_at(at(36), SeekMode::Exact, now);
    shows_after_seek(&sp, &plan, now, 36);
    sp.play_at(now);
    for k in 37..=44 {
        hold(&sp, &plan, now, k - 1, "the frame", || {
            sp.settled() && sp.frame_ready(at(k))
        })
        .unwrap();
        clock.set(at(k), now);
        now += INTERVAL;
        check(&plan, sp.present(now).as_ref(), k).unwrap();
    }
    // Steps, paused: over the cut from clip 2 (file 1) to clip 3 (file
    // 2) at frame 9 and back, two on their way adding up, and back over
    // the cut and the razor's between clips 1 and 2 at frame 5.
    sp.seek_at(at(8), SeekMode::Exact, now);
    shows_after_seek(&sp, &plan, now, 8);
    for (frames, k) in [(1, 9), (-1, 8), (1, 9)] {
        sp.step_at(frames, now);
        shows_after_seek(&sp, &plan, now, k);
    }
    sp.step_at(1, now);
    sp.step_at(1, now);
    shows_after_seek(&sp, &plan, now, 11);
    sp.step_at(-7, now);
    shows_after_seek(&sp, &plan, now, 4);
    assert!(!sp.snapshot().playing);
    // From the last frame, play ends at once, and a play then starts from
    // the first frame.
    let last = plan.count() - 1;
    sp.seek_at(plan.span().end, SeekMode::Exact, now);
    shows_after_seek(&sp, &plan, now, last);
    sp.play_at(now);
    until(WAIT, || {
        now += INTERVAL;
        let _ = sp.present(now);
        clock.is_running().then_some(())
    })
    .expect("never played");
    clock.set(plan.span().end, now);
    now += INTERVAL;
    let _ = sp.present(now);
    assert!(sp.snapshot().at_end);
    check(&plan, sp.present(now).as_ref(), last).unwrap();
    sp.play_at(now);
    shows_after_seek(&sp, &plan, now, 0);
    assert!(sp.snapshot().want_play);
    let report = sp.join(JOIN);
    assert!(report.is_clean(), "{report:?}");
    for name in ["a/upload", "b/upload"] {
        assert!(report.joined.iter().any(|j| j == name), "{report:?}");
    }
}
