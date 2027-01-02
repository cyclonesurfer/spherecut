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
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use spherecut_audio::{FakeAudioDevice, FakeConfig};
use spherecut_core::project::plan::{SequencePlan, Shot};
use spherecut_core::project::{
    Caps, Clip, ClipAudio, ClipId, Fingerprint, INITIAL_VIEW, Media, MediaId, MediaVideo, Project,
    Range, Sequence, Source, Stabilize, Track, TrackId, TrackKind,
};
use spherecut_core::{Clock, FrameRate, ManualClock, Rational, Rounding, SystemClock, Time};
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioDecode, AudioRequest, MediaBackend, SeekMode, VideoDecode, VideoRequest,
};
use spherecut_media::mp4::TrackTiming;
use spherecut_media::probe::{ProbeError, ProbeReport};
use spherecut_playback::{
    AudioDevice, CacheBudget, Counter, MediaOpen, Player, PlayerConfig, PlayerEvent, PlayerParts,
    SequenceEvent, SequencePlayer, SequencePresented, SequenceShown,
};
use spherecut_synth::fake::{SyntheticAudio, SyntheticBackend, SyntheticClip, audio_sample};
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
        Files::at(RATE, false)
    }

    /// At `rate`, each with 11 s of [`SyntheticAudio`] if `sound`.
    fn at(rate: FrameRate, sound: bool) -> Files {
        Files::with([rate; 3], sound)
    }

    /// Media 1 to 3 at `rates`, each with 11 s of [`SyntheticAudio`] if
    /// `sound`.
    fn with(rates: [FrameRate; 3], sound: bool) -> Files {
        Files(
            (1..=3)
                .zip(rates)
                .map(|(m, rate)| {
                    let clip = SyntheticClip {
                        width: width(MediaId(m)),
                        height: 32,
                        rate,
                        frames: FILE_FRAMES,
                        keyint: 8,
                        frame_cost: Duration::ZERO,
                    };
                    let backend = if sound {
                        SyntheticBackend::with_audio(clip, SyntheticAudio::new(Time::from_secs(11)))
                    } else {
                        SyntheticBackend::new(clip)
                    };
                    (format!("{m}.synthetic"), backend)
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

fn config() -> PlayerConfig {
    PlayerConfig {
        cache: CacheBudget::Bytes(64 << 20),
        ..PlayerConfig::default()
    }
}

/// A sequence player of [`Files`] on `clock`, on lavapipe.
fn sequence_player(clock: Arc<dyn Clock>) -> SequencePlayer {
    sequence_player_of(Files::new(), opens(), clock)
}

fn sequence_player_of(
    files: Files,
    opens: BTreeMap<MediaId, MediaOpen>,
    clock: Arc<dyn Clock>,
) -> SequencePlayer {
    SequencePlayer::new(
        PlayerParts::new(Arc::new(files), gpu().clone(), clock),
        config(),
        opens,
    )
    .unwrap()
}

/// Opens and seeks so far, over both players (an open lands as a seek
/// does).
fn opens_and_seeks(sp: &SequencePlayer) -> u64 {
    sp.players()
        .iter()
        .map(|p| p.perf().count(Counter::Seeks) + common::snapshot(p).epoch)
        .sum()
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
    sequence_at(RATE, cuts)
}

/// [`sequence`] at `rate`, the sequence's and the files'.
fn sequence_at(rate: FrameRate, cuts: &[Cut]) -> Sequence {
    let at = |k: u64| rate.frame_to_time(i64::try_from(k).unwrap()).unwrap();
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
            rate,
            duration: at(FILE_FRAMES),
        },
        source: Source::default(),
        caps: Caps::default(),
        stabilize: Stabilize::default(),
    };
    let project = Project::untitled(media, INITIAL_VIEW).unwrap();
    let mut seq = project.sequences()[0].clone();
    let template = seq.tracks[0].clips[0].clone();
    seq.rate = rate;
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

/// What the files are, beyond what the plan says: each media's frame
/// rate, and the media whose file can't open.
#[derive(Debug, Clone, Copy)]
struct Look {
    rates: [FrameRate; 3],
    missing: Option<MediaId>,
}

/// A plan and what its files are: what each present is checked against.
#[derive(Debug, Clone, Copy)]
struct Want<'a> {
    plan: &'a SequencePlan,
    look: Look,
}

/// Three files at the sequence's rate, all there.
impl<'a> From<&'a SequencePlan> for Want<'a> {
    fn from(plan: &'a SequencePlan) -> Self {
        Want {
            plan,
            look: Look {
                rates: [plan.rate(); 3],
                missing: None,
            },
        }
    }
}

/// What a present shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    Gap,
    Clip(ClipId, MediaId, Time),
    Offline(ClipId, MediaId),
}

/// The media time the plan says frame `k` shows, if a clip's.
fn source(plan: &SequencePlan, k: u64) -> Option<(ClipId, MediaId, Time)> {
    match plan.shot(k)? {
        Shot::Gap => None,
        Shot::Clip { clip, media, .. } => Some((clip, media, plan.source_time(k).unwrap()?)),
    }
}

/// What frame `k` shows: its clip's file's frame that holds the media
/// time the plan says, or its last when the file ends first; a missing
/// file's clip as offline.
fn expected(w: Want, k: u64) -> Shows {
    let Some((clip, media, t)) = source(w.plan, k) else {
        return Shows::Gap;
    };
    if w.look.missing == Some(media) {
        return Shows::Offline(clip, media);
    }
    let rate = w.look.rates[usize::try_from(media.0 - 1).unwrap()];
    let i = rate
        .time_to_frame(t, Rounding::Floor)
        .unwrap()
        .min(i64::try_from(FILE_FRAMES).unwrap() - 1);
    Shows::Clip(clip, media, rate.frame_to_time(i).unwrap())
}

/// Whether `p` shows sequence frame `k` as `w` says, its picture from
/// the right file at the right time.
fn check<'a>(w: impl Into<Want<'a>>, p: Option<&SequencePresented>, k: u64) -> Result<(), String> {
    let w = w.into();
    let p = p.ok_or_else(|| format!("frame {k}: nothing presented"))?;
    let want = expected(w, k);
    let got = match &p.shown {
        SequenceShown::Gap => Shows::Gap,
        SequenceShown::Offline { clip, media } => Shows::Offline(*clip, *media),
        SequenceShown::Clip {
            clip,
            media,
            time,
            presented,
            ..
        } => {
            let f = presented.frames.first().ok_or("a clip with no frame")?;
            if f.frame.time != *time || f.gpu.shape().size.0 != width(*media) {
                return Err(format!(
                    "frame {k}: said {media:?} at {time:?}, showed a frame {} wide at {:?}",
                    f.gpu.shape().size.0,
                    f.frame.time
                ));
            }
            Shows::Clip(*clip, *media, *time)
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
fn hold<'a>(
    sp: &SequencePlayer,
    w: impl Into<Want<'a>>,
    now: Instant,
    k: u64,
    what: &str,
    mut ready: impl FnMut() -> bool,
) -> Result<(), String> {
    let w = w.into();
    let mut failed = Ok(());
    let done = until(WAIT, || {
        if let Err(e) = check(w, sp.present(now).as_ref(), k) {
            failed = Err(e);
            return Some(());
        }
        ready().then_some(())
    });
    failed?;
    done.ok_or_else(|| format!("{what} not ready in {WAIT:?} at frame {k}"))
}

/// Presents at `now` until frame `k` shows, the sequence settled.
fn shows_after_seek<'a>(
    sp: &SequencePlayer,
    w: impl Into<Want<'a>>,
    now: Instant,
    k: u64,
) -> SequencePresented {
    let w = w.into();
    until(WAIT, || {
        sp.present(now)
            .filter(|p| check(w, Some(p), k).is_ok() && sp.settled())
    })
    .unwrap_or_else(|| {
        panic!(
            "frame {k} never came up: {:?}",
            check(w, sp.present(now).as_ref(), k)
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
/// frames don't follow on from the frame before (at the plan's rate,
/// the files').
fn cuts(plan: &SequencePlan) -> Vec<u64> {
    (1..plan.count())
        .filter(|&k| {
            let (Some((_, m0, t0)), Some((_, m1, t1))) = (source(plan, k - 1), source(plan, k))
            else {
                return true;
            };
            m0 != m1 || t1 != t0.checked_add(plan.rate().frame_duration()).unwrap()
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
    assert!(e.starts_with("frame 9: showed Clip(ClipId(2)"), "{e}");
    eprintln!("the gate and its control took {:?}", started.elapsed());
}

/// Reverse through the gate's sequence (M5.7): from its last frame back
/// to its first on a manual clock at −1, a frame every two presents once
/// the frame is ready, each present shows the frame under the clock as
/// the plan says, across all 15 cuts backwards (the other player landed
/// on the last frame of the run before), each run one open or seek and
/// no frame passed over, an A/V offset moving no frame. Past the start
/// it stops on the first frame.
#[test]
fn a_sequence_plays_backwards_across_its_cuts_and_stops_at_the_start() {
    let seq = sequence(&back_to_back(&GATE));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let cuts = cuts(&plan);
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    // An A/V offset of three frames, which off 1, with no sound to keep
    // the picture to, moves no frame (the M5.7 review's finding F).
    sp.set_config(PlayerConfig {
        av_offset_ms: 100,
        ..config()
    });
    let mut now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    let last = plan.count() - 1;
    let mut run = || -> Result<(), String> {
        shows_after_seek(&sp, &plan, now, 0);
        sp.seek_at(at(last), SeekMode::Exact, now);
        shows_after_seek(&sp, &plan, now, last);
        if !sp.set_rate_at(Rational::from_integer(-1), now) {
            return Err("−1 refused".into());
        }
        sp.play_at(now);
        for k in (0..last).rev() {
            if cuts.contains(&(k + 1)) {
                hold(&sp, &plan, now, k + 1, "the cut", || sp.settled())?;
            } else {
                hold(&sp, &plan, now, k + 1, "the frame", || {
                    sp.frame_ready(at(k))
                })?;
            }
            clock.set(at(k), now);
            for _ in 0..2 {
                now += INTERVAL;
                check(&plan, sp.present(now).as_ref(), k)?;
            }
        }
        // Past the start: paused on the first frame.
        clock.set(Time::ZERO.checked_sub(RATE.frame_duration()).unwrap(), now);
        now += INTERVAL;
        check(&plan, sp.present(now).as_ref(), 0)?;
        let s = sp.snapshot();
        if s.playing || s.want_play || s.rate != Rational::from_integer(-1) {
            return Err(format!("not stopped at the start: {s:?}"));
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
    let passed = |p: &Player| p.perf().count(Counter::Skipped) + p.perf().count(Counter::Dropped);
    let passed_over = passed(a) + passed(b);
    let count = |c: Counter| a.perf().count(c) + b.perf().count(c);
    let opens = |p: &Player| common::snapshot(p).epoch;
    let opens_and_seeks = count(Counter::Seeks) + opens(a) + opens(b);
    let superseded = count(Counter::SeeksSuperseded);
    join(sp);
    outcome.unwrap();
    assert_eq!(cuts.len(), 15);
    // One open or seek for each of the 16 runs, taken before its cut,
    // and two for the first run and the one after it, opened before the
    // seek to the end.
    assert_eq!((opens_and_seeks, superseded, passed_over), (18, 0, 0));
}

/// The loop over part of a sequence (M5.7): from In to Out (5 to 25,
/// across the cut at 15), playback that crosses Out goes on from In,
/// still playing; backwards, crossing In goes on from the last frame
/// before Out. With the loop off it plays on past Out.
#[test]
fn a_loop_over_part_of_a_sequence_goes_round_both_ways() {
    let seq = sequence(&back_to_back(&[(1, 10, 15), (2, 40, 15)]));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    let mut now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    let mut run = || -> Result<(), String> {
        shows_after_seek(&sp, &plan, now, 0);
        sp.set_loop(Some((at(5), at(25))));
        sp.seek_at(at(22), SeekMode::Exact, now);
        shows_after_seek(&sp, &plan, now, 22);
        sp.play_at(now);
        let to = |k: u64, from: u64, now: &mut Instant| -> Result<(), String> {
            hold(&sp, &plan, *now, from, "the frame", || {
                sp.frame_ready(at(k))
            })?;
            clock.set(at(k), *now);
            *now += INTERVAL;
            check(&plan, sp.present(*now).as_ref(), k)
        };
        to(23, 22, &mut now)?;
        to(24, 23, &mut now)?;
        // Across Out: round to In, playing on.
        clock.set(at(25), now);
        now += INTERVAL;
        let _ = sp.present(now);
        shows_after_seek(&sp, &plan, now, 5);
        if !sp.want_play() {
            return Err("the loop stopped playing".into());
        }
        to(6, 5, &mut now)?;
        to(7, 6, &mut now)?;
        // Backwards across In: round to 24.
        sp.set_rate_at(Rational::from_integer(-1), now);
        to(6, 7, &mut now)?;
        to(5, 6, &mut now)?;
        clock.set(at(5).checked_sub(RATE.frame_duration()).unwrap(), now);
        now += INTERVAL;
        let _ = sp.present(now);
        shows_after_seek(&sp, &plan, now, 24);
        if !sp.want_play() {
            return Err("the loop stopped playing backwards".into());
        }
        // The loop off: forward past Out.
        sp.set_rate_at(Rational::ONE, now);
        sp.set_loop(None);
        to(25, 24, &mut now)?;
        to(26, 25, &mut now)?;
        Ok(())
    };
    let outcome = run();
    join(sp);
    outcome.unwrap();
}

/// Play on from frame `k0`, which shows, to the end at a 60 Hz
/// display's cadence, as the gate does, checking every present against
/// `w`, and that the clock runs through gaps, offline clips and files
/// that end early; ends paused at the end. The instant after.
fn play_on<'a>(
    sp: &SequencePlayer,
    clock: &ManualClock,
    w: impl Into<Want<'a>>,
    k0: u64,
    mut now: Instant,
) -> Result<Instant, String> {
    let w = w.into();
    let plan = w.plan;
    let cuts = cuts(plan);
    sp.play_at(now);
    for k in k0 + 1..plan.count() {
        let ready = |k: u64| {
            if cuts.contains(&k) {
                sp.settled()
            } else {
                sp.frame_ready(at(k))
            }
        };
        hold(sp, w, now, k - 1, "the frame", || ready(k))?;
        clock.set(at(k), now);
        for _ in 0..2 {
            now += INTERVAL;
            check(w, sp.present(now).as_ref(), k)?;
            if !sp.snapshot().playing {
                return Err(format!("paused at frame {k}"));
            }
        }
    }
    clock.set(plan.span().end, now);
    now += INTERVAL;
    check(w, sp.present(now).as_ref(), plan.count() - 1)?;
    if !sp.snapshot().at_end {
        return Err(format!("not at the end: {:?}", sp.snapshot()));
    }
    Ok(now)
}

/// Play `seq` from its start, as [`play_on`] does.
fn play_through(sp: &SequencePlayer, clock: &ManualClock, seq: &Sequence) -> Instant {
    let plan = SequencePlan::new(seq, None, &|_| None).unwrap();
    let now = Instant::now();
    sp.set_sequence(seq, now).unwrap();
    shows_after_seek(sp, &plan, now, 0);
    play_on(sp, clock, &plan, 0, now).unwrap()
}

/// A gap shows as one while the clock runs through it, at the start and
/// between clips, and the clip after it shows its first frame on time.
/// The files are silent, so the sequence opens no output, though it has
/// a device, and plays on the clock a silent file plays on.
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
    let sp = SequencePlayer::with_audio(
        PlayerParts::new(Arc::new(Files::new()), gpu().clone(), clock.clone()),
        config(),
        opens(),
        AudioDevice::Null {
            rate: 48_000,
            channels: 2,
        },
    )
    .unwrap();
    play_through(&sp, &clock, &seq);
    // Silent files: no output, and the sequence on the clock given.
    assert!(
        sp.events()
            .iter()
            .any(|e| matches!(e, SequenceEvent::NoAudio))
    );
    assert!(sp.snapshot().audio.is_none());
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

/// Review finding 1: a player that showed a run and was left by a seek
/// elsewhere is somewhere in that run, not at its first frame, so it
/// is sought back there before the run's cut: here B showed clip 2 from
/// its middle, then a seek back into clip 1 left it at file 2's frame 45,
/// and the cut to clip 2 must show frame 40.
#[test]
fn a_player_a_seek_took_off_its_run_waits_at_the_runs_first_frame_again() {
    let seq = sequence(&back_to_back(&[(1, 10, 10), (2, 40, 10), (3, 100, 10)]));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    let now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    shows_after_seek(&sp, &plan, now, 0);
    for k in [15, 5] {
        sp.seek_at(at(k), SeekMode::Exact, now);
        shows_after_seek(&sp, &plan, now, k);
    }
    play_on(&sp, &clock, &plan, 5, now).unwrap();
    join(sp);
}

/// Review finding 3: a keyframe seek whose keyframe is before its clip's
/// run (file 2's frame 44 in clip 3, its keyframe 40 before the clip's
/// first frame 43) is sought again exactly, and never shows the clip
/// before or moves the playhead into it; one whose keyframe is in the
/// run shows the keyframe's frame, as a file's player does.
#[test]
fn a_keyframe_seek_never_lands_outside_its_clips_run() {
    let seq = sequence(&back_to_back(&[(2, 100, 5), (1, 10, 5), (2, 43, 10)]));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    let now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    shows_after_seek(&sp, &plan, now, 0);
    let mut seen = Vec::new();
    sp.seek_at(at(11), SeekMode::Keyframe, now);
    until(WAIT, || {
        let p = sp.present(now)?;
        if let SequenceShown::Clip { clip, .. } = &p.shown {
            seen.push((p.frame, *clip));
        }
        (check(&plan, Some(&p), 11).is_ok() && sp.settled()).then_some(())
    })
    .unwrap_or_else(|| panic!("frame 11 never came up: {:?}", seen.last()));
    // Clip 1's frame stays up until the seek's is.
    assert!(
        seen.iter()
            .all(|&(k, c)| (10..20).contains(&k) && c != ClipId(2)),
        "{seen:?}"
    );
    assert_eq!(sp.time_at(now), at(11));
    // Frame 19 is file 2's 52, whose keyframe 48 is frame 15's: it shows
    // a frame from the keyframe to the one asked for, as a file's
    // player's keyframe seek does, and plays on from there.
    sp.seek_at(at(19), SeekMode::Keyframe, now);
    let k = until(WAIT, || {
        let p = sp.present(now)?;
        (sp.settled() && check(&plan, Some(&p), p.frame).is_ok()).then_some(p.frame)
    })
    .expect("the keyframe seek never landed");
    assert!((15..=19).contains(&k), "{k}");
    play_on(&sp, &clock, &plan, k, now).unwrap();
    join(sp);
}

/// Review finding 4: a file slower than the sequence (24 fps in a 30 fps
/// sequence) whose clip starts a thirtieth of a second into it: the
/// clip's first frame is the file's frame 0, which began a sequence
/// frame before the clip did, and is the clip's, not the clip before's;
/// every present shows the file's frame that holds the media time the
/// plan says.
#[test]
fn a_file_slower_than_the_sequence_shows_the_frames_the_plan_says() {
    let rates = [RATE, FrameRate::FPS_24, RATE];
    let seq = sequence(&[
        Cut {
            media: 1,
            at: 0,
            start: 0,
            len: 10,
        },
        Cut {
            media: 2,
            at: 10,
            start: 1,
            len: 10,
        },
        Cut {
            media: 3,
            at: 20,
            start: 0,
            len: 5,
        },
    ]);
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let w = Want {
        plan: &plan,
        look: Look {
            rates,
            missing: None,
        },
    };
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player_of(Files::with(rates, false), opens(), clock.clone());
    let now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    shows_after_seek(&sp, w, now, 0);
    for k in [10, 5] {
        sp.seek_at(at(k), SeekMode::Exact, now);
        shows_after_seek(&sp, w, now, k);
    }
    play_on(&sp, &clock, w, 5, now).unwrap();
    join(sp);
}

/// Review finding 5: a clip whose file can't open shows as offline while
/// the sequence's clock runs on over it, and the clip after it comes on
/// time, whether the file failed as the next run's or as the one a seek
/// went to while playing; the sequence says so once, and the player's
/// failure comes said of the media. Given the file, the clip shows it.
#[test]
fn a_clip_whose_file_cant_open_plays_as_offline_and_playback_goes_on() {
    let seq = sequence(&back_to_back(&[(1, 10, 5), (2, 40, 5), (3, 100, 5)]));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let w = Want {
        plan: &plan,
        look: Look {
            rates: [RATE; 3],
            missing: Some(MediaId(2)),
        },
    };
    let mut missing = opens();
    missing.insert(MediaId(2), MediaOpen::plain("/clips/missing.synthetic"));
    let new_player =
        |clock: &Arc<ManualClock>| sequence_player_of(Files::new(), missing.clone(), clock.clone());
    // Played into.
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = new_player(&clock);
    let now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    shows_after_seek(&sp, w, now, 0);
    let now = play_on(&sp, &clock, w, 0, now).unwrap();
    let events = sp.events();
    let offline = events
        .iter()
        .filter(|e| matches!(e, SequenceEvent::Offline { media } if *media == MediaId(2)))
        .count();
    assert_eq!(offline, 1, "{events:?}");
    assert!(
        events.iter().any(|e| matches!(
            e,
            SequenceEvent::Player {
                media: Some(MediaId(2)),
                event: PlayerEvent::OpenFailed { .. },
                ..
            }
        )),
        "{events:?}"
    );
    // Once offline, a seek into it shows it at once; with its file
    // found, it shows the file's frames.
    sp.seek_at(at(6), SeekMode::Exact, now);
    shows_after_seek(&sp, w, now, 6);
    sp.set_opens(opens(), now);
    shows_after_seek(&sp, &plan, now, 6);
    join(sp);
    // Sought into while playing, before the file was known to fail.
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = new_player(&clock);
    let now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    sp.seek_at(at(7), SeekMode::Exact, now);
    sp.play_at(now);
    until(WAIT, || {
        let p = sp.present(now)?;
        (check(w, Some(&p), 7).is_ok() && sp.snapshot().playing).then_some(())
    })
    .expect("the offline clip never played");
    play_on(&sp, &clock, w, 7, now).unwrap();
    join(sp);
}

/// Review finding 6: a clip that runs past its file's end (frames 290 to
/// 310 of a 300-frame file) shows the file's last frame over the rest
/// while the sequence's clock runs on, and the next clip comes on time;
/// the sequence says so once.
#[test]
fn a_clip_past_its_files_end_shows_the_last_frame_and_the_clock_runs_on() {
    let seq = sequence(&back_to_back(&[(1, 290, 20), (2, 40, 10)]));
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    play_through(&sp, &clock, &seq);
    let events = sp.events();
    let short: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, SequenceEvent::ClipShort { .. }))
        .collect();
    assert!(
        matches!(
            short[..],
            [SequenceEvent::ClipShort {
                clip: ClipId(1),
                media: MediaId(1)
            }]
        ),
        "{events:?}"
    );
    join(sp);
}

/// Review finding 7: a sequence that can't play (a media with no open,
/// or no frames) drops the one before: nothing shows or plays until a
/// sequence that can is given, which then plays as a first would.
#[test]
fn a_sequence_that_cant_play_drops_the_one_before() {
    let good = sequence(&back_to_back(&[(1, 10, 5), (2, 40, 5)]));
    let plan = SequencePlan::new(&good, None, &|_| None).unwrap();
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    let now = Instant::now();
    for (bad, code) in [
        (
            sequence(&back_to_back(&[(1, 10, 5), (9, 40, 5)])),
            "media_missing",
        ),
        (sequence(&[]), "sequence_empty"),
    ] {
        sp.set_sequence(&good, now).unwrap();
        shows_after_seek(&sp, &plan, now, 0);
        sp.play_at(now);
        let e = sp.set_sequence(&bad, now).unwrap_err();
        assert_eq!(e.code, code);
        assert!(sp.present(now).is_none(), "{code}: still shown");
        let s = sp.snapshot();
        assert!(
            !s.playing && !s.want_play && s.frame.is_none(),
            "{code}: {s:?}"
        );
    }
    sp.set_sequence(&good, now).unwrap();
    shows_after_seek(&sp, &plan, now, 0);
    join(sp);
}

/// Review finding 8d: an edit that leaves the run under the playhead as
/// it was, and the next run too, plays on with no seek, the waiting
/// player still waiting; one that changes the run under the playhead
/// seeks there.
#[test]
fn an_edit_that_leaves_the_playheads_run_alone_plays_on_with_no_seek() {
    let cuts = [(1, 10, 10), (2, 40, 10), (3, 100, 10)];
    let seq = sequence(&back_to_back(&cuts));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    let mut now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    shows_after_seek(&sp, &plan, now, 0);
    sp.play_at(now);
    for k in 1..=3 {
        hold(&sp, &plan, now, k - 1, "the frame", || {
            sp.settled() && sp.frame_ready(at(k))
        })
        .unwrap();
        clock.set(at(k), now);
        now += INTERVAL;
        check(&plan, sp.present(now).as_ref(), k).unwrap();
    }
    // Clip 3 slips: the runs of clips 1 and 2 stay.
    let mut edited = cuts;
    edited[2].1 = 150;
    let seq = sequence(&back_to_back(&edited));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let before = opens_and_seeks(&sp);
    sp.set_sequence(&seq, now).unwrap();
    now += INTERVAL;
    check(&plan, sp.present(now).as_ref(), 3).unwrap();
    assert!(sp.snapshot().playing);
    assert_eq!(opens_and_seeks(&sp), before);
    let now = play_on(&sp, &clock, &plan, 3, now).unwrap();
    // Clip 1 slips under the playhead: a seek.
    sp.seek_at(at(3), SeekMode::Exact, now);
    shows_after_seek(&sp, &plan, now, 3);
    edited[0].1 = 12;
    let seq = sequence(&back_to_back(&edited));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let before = opens_and_seeks(&sp);
    sp.set_sequence(&seq, now).unwrap();
    shows_after_seek(&sp, &plan, now, 3);
    assert!(opens_and_seeks(&sp) > before);
    join(sp);
}

/// A cut whose next file isn't up holds: the clock stops at the cut, the
/// frame before it stays up, and once the file is up it shows the cut's
/// frame and plays on (the gate's control shows the hold; this, that it
/// ends).
#[test]
fn a_late_cut_holds_on_the_frame_before_then_plays_on() {
    let seq = sequence(&back_to_back(&[(1, 0, 5), (2, 40, 5)]));
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    let clock = Arc::new(ManualClock::new(RATE.frame_duration()));
    let sp = sequence_player(clock.clone());
    sp.prepare_at_the_cut(true);
    let mut now = Instant::now();
    sp.set_sequence(&seq, now).unwrap();
    shows_after_seek(&sp, &plan, now, 0);
    sp.play_at(now);
    for k in 1..=4 {
        hold(&sp, &plan, now, k - 1, "the frame", || {
            sp.frame_ready(at(k))
        })
        .unwrap();
        clock.set(at(k), now);
        now += INTERVAL;
        check(&plan, sp.present(now).as_ref(), k).unwrap();
    }
    clock.set(at(5), now);
    now += INTERVAL;
    let p = sp.present(now).unwrap();
    let s = sp.snapshot();
    assert!(
        p.frame == 5
            && matches!(p.shown, SequenceShown::Clip { clip: ClipId(1), time, .. } if time == at(4))
            && !s.playing
            && s.want_play
            && s.time == at(5),
        "{p:?} {s:?}"
    );
    drop(p);
    until(WAIT, || {
        now += INTERVAL;
        let p = sp.present(now)?;
        (check(&plan, Some(&p), 5).is_ok() && sp.snapshot().playing).then_some(())
    })
    .expect("the cut never played on");
    clock.set(at(6), now);
    now += INTERVAL;
    let p = sp.present(now).unwrap();
    check(&plan, Some(&p), 6).unwrap();
    let SequenceShown::Clip { side, .. } = p.shown else {
        panic!("{p:?}");
    };
    assert_eq!(Some(side), sp.snapshot().active);
    join(sp);
}

/// The audio test's display and device.
const REFRESH: Duration = Duration::from_nanos(16_666_667);
const AUDIO_RATE: u32 = 48_000;
/// More presents than the latency's median is taken over.
const WARM_UP: u32 = 64;

/// 21 clips from the three files at 29.97 fps, a gap of three frames
/// before the twelfth: (media, start frame, frames). At 48 kHz a frame
/// is 1601.6 samples, so the clips' ends fall between samples.
const SOUNDED: [(u64, u64, u64); 21] = [
    (1, 10, 4),
    (2, 33, 5),
    (3, 7, 3),
    (1, 61, 6),
    (2, 5, 7),
    (3, 90, 4),
    (1, 120, 5),
    (1, 125, 3),
    (2, 150, 6),
    (3, 11, 4),
    (1, 200, 5),
    (2, 77, 7),
    (3, 140, 3),
    (1, 3, 4),
    (2, 250, 6),
    (3, 190, 5),
    (1, 44, 4),
    (2, 111, 3),
    (3, 222, 7),
    (1, 260, 5),
    (2, 17, 4),
];

/// Where each clip's sound goes, by the export's rule: it fills the
/// sequence's samples `[round(at · R), round(end · R))` and reads its
/// media from `round(start · R)`. `chained`: the control's rule, each
/// clip's first sample at the one before's plus that one's length
/// rounded by itself, which drifts from the cuts' exact times. Each is
/// (first, last, its media's sample at first).
fn placed(cuts: &[Cut], rate: FrameRate, chained: bool) -> Vec<(i64, i64, i64)> {
    let round = |frames: u64| {
        rate.frame_to_time(i64::try_from(frames).unwrap())
            .unwrap()
            .as_rational()
            .checked_mul(Rational::from_integer(i64::from(AUDIO_RATE)))
            .unwrap()
            .round(Rounding::Nearest)
    };
    let mut first = 0;
    cuts.iter()
        .enumerate()
        .map(|(i, c)| {
            let last = if chained {
                if i > 0 && cuts[i - 1].at + cuts[i - 1].len == c.at {
                    first += round(cuts[i - 1].len);
                } else {
                    first = round(c.at);
                }
                first + round(c.len)
            } else {
                first = round(c.at);
                round(c.at + c.len)
            };
            (first, last, round(c.start))
        })
        .collect()
}

/// Sample `s` of the sequence with its clips `placed`: silence in a gap.
fn sounded(placed: &[(i64, i64, i64)], s: i64) -> f32 {
    placed
        .iter()
        .find(|(first, last, _)| (*first..*last).contains(&s))
        .map_or(0.0, |(first, _, source)| audio_sample(source + (s - first)))
}

/// The sound of a sequence of 21 clips from three files, played on a
/// device whose callbacks come at scripted instants: every sample heard
/// is the export's (each clip's first sample at its cut rounded once,
/// its media read from its start rounded once, silence in the gap), in
/// one epoch, so no cut held or restarted it. The video follows the
/// output's clock across every cut: each present shows the frame the
/// sequence shows at the clock's time, the right clip's at the right
/// media time. The control places each clip at the end of the one
/// before, its length rounded, as a mixer that adds lengths up would:
/// the samples heard are not that. Shutting down joins `audio-mix` too.
/// What a sequence's player played on a device whose callbacks come at
/// scripted instants, from its start to its end: each callback's epoch,
/// first sample and first channel; the sequence's end in samples; the
/// presents made. Each present showed the frame the sequence shows at
/// the output clock's time, as `plan` says; the sound came in one epoch,
/// so no cut held or restarted it; shutting down joined `audio-mix` too.
struct Heard {
    heard: Vec<(u64, i64, Vec<f32>)>,
    end: i64,
    presents: u64,
}

/// Play `seq` at `rate` through to its end, as [`Heard`] says.
fn hear(rate: FrameRate, seq: &Sequence) -> Heard {
    let plan = SequencePlan::new(seq, None, &|_| None).unwrap();
    let t0 = Instant::now() + Duration::from_secs(3600);
    let start = t0 + REFRESH * WARM_UP;
    let cfg = FakeConfig {
        rate: AUDIO_RATE,
        channels: 2,
        period: 1024,
        latency: Duration::from_millis(20),
    };
    let (out, sink, mut dev) = FakeAudioDevice::new(cfg, start);
    dev.set_wait(WAIT);
    let sp = SequencePlayer::with_audio(
        PlayerParts::new(
            Arc::new(Files::at(rate, true)),
            gpu().clone(),
            Arc::new(SystemClock::new()),
        ),
        config(),
        opens(),
        AudioDevice::Given(Mutex::new(Some((out, sink)))),
    )
    .unwrap();
    sp.set_sequence(seq, t0).unwrap();
    let mut events = Vec::new();
    until(WAIT, || {
        events.extend(sp.events());
        let opened = events
            .iter()
            .any(|e| matches!(e, SequenceEvent::AudioOpened { .. }));
        let p = sp.present(t0)?;
        (opened && sp.settled() && check(&plan, Some(&p), 0).is_ok()).then_some(())
    })
    .expect("the first frame and the output never came");
    let mut t = t0;
    while t < start {
        t += REFRESH;
        let _ = sp.present(t);
    }
    sp.play_at(t);
    // Each callback's first sample and its buffer's first channel.
    let mut heard: Vec<(u64, i64, Vec<f32>)> = Vec::new();
    let mut presents = 0;
    // Two presents a frame, with room to spare.
    let cap = 8 * plan.count();
    while !sp.snapshot().at_end {
        assert!(presents < cap, "never ended: {:?}", sp.snapshot());
        until(WAIT, || {
            let _ = sp.present(t);
            sp.settled().then_some(())
        })
        .expect("a cut never settled");
        t += REFRESH;
        while dev.next_callback().is_some_and(|c| c <= t) {
            let played = dev.tick().unwrap();
            if let Some(from) = played.rendered.from {
                let first: Vec<f32> = dev.buffer().iter().step_by(2).copied().collect();
                heard.push((played.rendered.epoch, from, first));
            }
        }
        let mut p = sp.present(t).unwrap();
        if check(&plan, Some(&p), p.frame).is_err() {
            let due = p.time;
            drop(p);
            until(WAIT, || {
                let _ = sp.present(t);
                sp.frame_ready(due).then_some(())
            })
            .expect("a frame never came up");
            p = sp.present(t).unwrap();
        }
        check(&plan, Some(&p), p.frame).unwrap();
        assert_eq!(p.frame, plan.frame_at(p.time));
        presents += 1;
    }
    assert!(sp.snapshot().audio.is_some());
    let report = sp.join(JOIN);
    assert!(report.is_clean(), "{report:?}");
    assert!(report.joined.iter().any(|j| j == "audio-mix"), "{report:?}");
    // The samples heard, up to the sequence's end.
    let end = plan
        .span()
        .end
        .as_rational()
        .checked_mul(Rational::from_integer(i64::from(AUDIO_RATE)))
        .unwrap()
        .round(Rounding::Nearest);
    let epochs: std::collections::BTreeSet<u64> = heard.iter().map(|h| h.0).collect();
    assert_eq!(epochs.len(), 1, "the sound restarted: {epochs:?}");
    Heard {
        heard,
        end,
        presents,
    }
}

/// Whether every sample in `heard` before `end` is the sequence's of
/// clips `placed`, by [`sounded`]: how many were, or the first that
/// isn't.
fn heard_is(heard: &Heard, placed: &[(i64, i64, i64)]) -> Result<usize, String> {
    let mut n = 0;
    for (_, from, buf) in &heard.heard {
        for (j, v) in buf.iter().enumerate() {
            let s = from + i64::try_from(j).unwrap();
            if s >= heard.end {
                break;
            }
            let want = sounded(placed, s);
            if *v != want {
                return Err(format!("sample {s}: {v}, not {want}"));
            }
            n += 1;
        }
    }
    Ok(n)
}

#[test]
fn every_sample_heard_is_the_exports_and_the_video_follows_it_across_cuts() {
    let started = Instant::now();
    let rate = FrameRate::FPS_29_97;
    let mut cuts = back_to_back(&SOUNDED);
    for c in &mut cuts[11..] {
        c.at += 3;
    }
    let seq = sequence_at(rate, &cuts);
    let heard = hear(rate, &seq);
    let (end, presents) = (heard.end, heard.presents);
    let compare = |chained: bool| heard_is(&heard, &placed(&cuts, rate, chained));
    let n = compare(false).unwrap();
    assert!(
        n as i64 >= end - 2048,
        "{n} samples of {end} heard, {presents} presents"
    );
    let e = must_fail("each clip placed by lengths added up", compare(true));
    assert!(e.starts_with("sample "), "{e}");
    eprintln!(
        "the sound's test took {:?}: {n} samples, {presents} presents",
        started.elapsed()
    );
}

/// [`sequence_at`] of `video` with an audio track of `sound` under it,
/// clip k of each linked to clip k of the other, the pictures' own sound
/// off, the sound's numbered from 101.
fn with_sound(rate: FrameRate, video: &[Cut], sound: &[Cut]) -> Sequence {
    let at = |k: u64| rate.frame_to_time(i64::try_from(k).unwrap()).unwrap();
    let mut seq = sequence_at(rate, video);
    let template = seq.tracks[0].clips[0].clone();
    for (c, id) in seq.tracks[0].clips.iter_mut().zip(101..) {
        c.link = Some(ClipId(id));
        // Its sound is the audio clip's, as an insert lays it.
        c.audio = ClipAudio::OFF;
    }
    let clips = sound
        .iter()
        .zip(1..)
        .map(|(c, id)| Clip {
            id: ClipId(100 + id),
            media: MediaId(c.media),
            at: at(c.at),
            source: Range {
                start: at(c.start),
                end: at(c.start + c.len),
            },
            link: Some(ClipId(id)),
            ..template.clone()
        })
        .collect();
    seq.tracks.push(Track {
        id: TrackId(901),
        kind: TrackKind::Audio,
        clips,
        name: String::new(),
        muted: false,
        locked: false,
    });
    seq
}

/// A J cut and an L cut's sound as played (M5.9): three linked pairs of
/// 12 frames from three files, the sound's cut at frame 12 rolled four
/// frames on (an L cut) and the one at 24 four frames back (a J cut),
/// each pair still in sync. Every sample heard is the export's placing of
/// the audio track's clips, the rolled sound's (by the mix's rule that a
/// picture linked to sound is heard through it), and the pictures follow
/// the picture's cuts, which stay at 12 and 24.
///
/// Control: the samples heard are not those of the sound cut with the
/// picture.
#[test]
fn a_j_and_an_l_cuts_sound_plays_the_rolled_sound() {
    let started = Instant::now();
    let cut = |media, at, start, len| Cut {
        media,
        at,
        start,
        len,
    };
    let picture = [cut(1, 0, 10, 12), cut(2, 12, 100, 12), cut(3, 24, 200, 12)];
    let rolled = [cut(1, 0, 10, 16), cut(2, 16, 104, 4), cut(3, 20, 196, 16)];
    let seq = with_sound(RATE, &picture, &rolled);
    let heard = hear(RATE, &seq);
    let n = heard_is(&heard, &placed(&rolled, RATE, false)).unwrap();
    assert!(
        n as i64 >= heard.end - 2048,
        "{n} samples of {} heard, {} presents",
        heard.end,
        heard.presents
    );
    let e = must_fail(
        "the sound cut with the picture",
        heard_is(&heard, &placed(&picture, RATE, false)),
    );
    assert!(e.starts_with("sample "), "{e}");
    eprintln!("control: {e}");
    eprintln!(
        "the split edit's sound took {:?}: {n} samples, {} presents",
        started.elapsed(),
        heard.presents
    );
}

/// The scrub grain `dev` plays next, paused (see av_sync.rs's): its first
/// sample and the first channel's samples; `None` within `patience`.
fn next_grain(dev: &mut FakeAudioDevice, patience: Duration) -> Option<(i64, Vec<f32>)> {
    let mut first = None;
    let mut samples = Vec::new();
    let began = Instant::now();
    loop {
        let r = dev.tick().unwrap().rendered;
        match r.grain {
            Some(g) => {
                first.get_or_insert(g);
                let buf = dev.buffer();
                samples.extend((0..r.fill.copied).map(|i| buf[i * 2]));
                if r.fill.copied < buf.len() / 2 {
                    return first.map(|f| (f, samples));
                }
            }
            None if first.is_some() => return first.map(|f| (f, samples)),
            None => {
                if began.elapsed() > patience {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

/// Scrub grains in a sequence (M5.7): paused, a keyframe seek into the
/// second clip and a step back across the cut into the first each play
/// 40 ms of the sequence's sound there, as it exports, faded in and out;
/// still, nothing.
#[test]
fn a_scrub_in_a_sequence_plays_grains_of_its_mixed_sound() {
    let cuts = [
        Cut {
            media: 1,
            at: 0,
            start: 10,
            len: 30,
        },
        Cut {
            media: 2,
            at: 30,
            start: 50,
            len: 30,
        },
    ];
    let seq = sequence(&cuts);
    let placed = placed(&cuts, RATE, false);
    let t0 = Instant::now() + Duration::from_secs(3600);
    let cfg = FakeConfig {
        rate: AUDIO_RATE,
        channels: 2,
        period: 1024,
        latency: Duration::from_millis(20),
    };
    let (out, sink, mut dev) = FakeAudioDevice::new(cfg, t0);
    let sp = SequencePlayer::with_audio(
        PlayerParts::new(
            Arc::new(Files::at(RATE, true)),
            gpu().clone(),
            Arc::new(SystemClock::new()),
        ),
        config(),
        opens(),
        AudioDevice::Given(Mutex::new(Some((out, sink)))),
    )
    .unwrap();
    sp.set_sequence(&seq, t0).unwrap();
    let mut opened = false;
    until(WAIT, || {
        opened |= sp
            .events()
            .iter()
            .any(|e| matches!(e, SequenceEvent::AudioOpened { .. }));
        let _ = sp.present(t0);
        (opened && sp.settled()).then_some(())
    })
    .expect("the sound never opened");
    let fade = (spherecut_audio::FADE.as_secs_f64() * f64::from(AUDIO_RATE)) as usize;
    let grain_of = |samples: &[f32], start: i64| -> Result<(), String> {
        let n = samples.len();
        for (i, v) in samples.iter().enumerate() {
            let s = start + i as i64;
            let want = sounded(&placed, s) * spherecut_audio::grain::envelope(i, n, fade);
            if (v - want).abs() > 1e-6 {
                return Err(format!("sample {s}: {v}, not {want}"));
            }
        }
        Ok(())
    };
    let sample = |k: u64| i64::try_from(k * u64::from(AUDIO_RATE) / 30).unwrap();

    sp.seek_at(at(40), SeekMode::Keyframe, t0);
    let (first, samples) = next_grain(&mut dev, WAIT).expect("no grain after the seek");
    assert_eq!(first, sample(40));
    assert_eq!(samples.len(), 1920);
    grain_of(&samples, first).unwrap();
    let e = must_fail("the first clip's sound there", {
        let other = [(0, i64::MAX, placed[0].2 + sample(40))];
        let n = samples.len();
        samples.iter().enumerate().try_for_each(|(i, v)| {
            let want = sounded(&other, i as i64) * spherecut_audio::grain::envelope(i, n, fade);
            ((v - want).abs() <= 1e-6)
                .then_some(())
                .ok_or(format!("sample {i}"))
        })
    });
    eprintln!("control: {e}");
    assert!(next_grain(&mut dev, Duration::from_millis(200)).is_none());

    // Shown, then ten frames back and a step back across the cut.
    until(WAIT, || {
        let p = sp.present(t0)?;
        (sp.settled() && p.frame == 40).then_some(())
    })
    .expect("frame 40 never came up");
    sp.seek_at(at(30), SeekMode::Exact, t0);
    until(WAIT, || {
        let p = sp.present(t0)?;
        (sp.settled() && p.frame == 30).then_some(())
    })
    .expect("frame 30 never came up");
    assert!(
        next_grain(&mut dev, Duration::from_millis(200)).is_none(),
        "an exact seek's grain"
    );
    sp.step_at(-1, t0 + Duration::from_secs(1));
    let (first, samples) = next_grain(&mut dev, WAIT).expect("no grain after the step");
    assert_eq!(first, sample(29));
    grain_of(&samples, first).unwrap();
    join(sp);
}

/// Review finding 2: an edit while paused that changes the sound under
/// the playhead (clip 1 slipped from file 1's frame 10 to its 200) drops
/// the sound queued for the sequence before it: from the first sample
/// played, what is heard is the new clip's.
#[test]
fn an_edit_while_paused_plays_the_new_sound_from_the_first_sample() {
    let clip = |start: u64| {
        sequence(&[Cut {
            media: 1,
            at: 0,
            start,
            len: 30,
        }])
    };
    let (before, after) = (clip(10), clip(200));
    let plan = SequencePlan::new(&before, None, &|_| None).unwrap();
    let t0 = Instant::now() + Duration::from_secs(3600);
    let start = t0 + REFRESH * WARM_UP;
    let cfg = FakeConfig {
        rate: AUDIO_RATE,
        channels: 2,
        period: 1024,
        latency: Duration::from_millis(20),
    };
    let (out, sink, mut dev) = FakeAudioDevice::new(cfg, start);
    dev.set_wait(WAIT);
    let sp = SequencePlayer::with_audio(
        PlayerParts::new(
            Arc::new(Files::at(RATE, true)),
            gpu().clone(),
            Arc::new(SystemClock::new()),
        ),
        config(),
        opens(),
        AudioDevice::Given(Mutex::new(Some((out, sink)))),
    )
    .unwrap();
    sp.set_sequence(&before, t0).unwrap();
    let mut opened = false;
    until(WAIT, || {
        opened |= sp
            .events()
            .iter()
            .any(|e| matches!(e, SequenceEvent::AudioOpened { .. }));
        let p = sp.present(t0)?;
        // The ring full of the sound before the edit.
        let full = sp.sound_queued(Duration::from_millis(400));
        (opened && full && sp.settled() && check(&plan, Some(&p), 0).is_ok()).then_some(())
    })
    .expect("the first frame and the sound never came");
    let mut t = t0;
    while t < start {
        t += REFRESH;
        let _ = sp.present(t);
    }
    sp.set_sequence(&after, t).unwrap();
    let plan = SequencePlan::new(&after, None, &|_| None).unwrap();
    until(WAIT, || {
        let p = sp.present(t)?;
        (sp.settled() && check(&plan, Some(&p), 0).is_ok()).then_some(())
    })
    .expect("the edit's frame never came");
    sp.play_at(t);
    // Half a second of sound heard: every sample the new clip's.
    let source = i64::try_from(200 * u64::from(AUDIO_RATE) / 30).unwrap();
    let mut heard = 0;
    for _ in 0..200 {
        if heard >= AUDIO_RATE / 2 {
            break;
        }
        t += REFRESH;
        let _ = sp.present(t);
        while dev.next_callback().is_some_and(|c| c <= t) {
            let played = dev.tick().unwrap();
            let Some(from) = played.rendered.from else {
                continue;
            };
            for (j, v) in dev.buffer().iter().step_by(2).enumerate() {
                let s = from + i64::try_from(j).unwrap();
                let want = audio_sample(source + s);
                assert_eq!(*v, want, "sample {s}: {v}, not {want}");
                heard += 1;
            }
        }
    }
    assert!(heard >= AUDIO_RATE / 2, "{heard} samples heard");
    join(sp);
}
