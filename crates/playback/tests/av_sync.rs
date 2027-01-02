//! A/V sync (M1 plan section 9.3): the player on the fake audio device,
//! whose callbacks come at scripted instants with the real callback
//! code, over a synthetic clip whose audio says which sample it is.
//!
//! Each combination of 29.97 or 59.94 fps with 44.1 or 48 kHz plays 60 s
//! of scripted time, presenting at 60 Hz: at every present the frame
//! shown is the one whose interval holds the audio clock's time. A seek
//! restarts the audio at sample round(at × rate); a decode stall leaves
//! the clock and video running, and the sample heard after it is the
//! one the clock is at; losing the device moves to the system clock
//! without a jump; the null output keeps time in real time; and the
//! audio's threads end with their open, a close's among them.
//!
//! Scripted time runs far ahead of real time, while the decoders run in
//! real time: the fake device waits for each callback's audio, and each
//! present for the frame due, so that only what a test stalls is late.
//! The player is played and sought at scripted instants too
//! (`Player::play_at`, `seek_at`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use spherecut_audio::{AudioClock, FakeAudioDevice, FakeConfig, OutputKind, OutputStats, Played};
use spherecut_core::{Clock, FrameRate, Rational, Rounding, SystemClock, Time};
use spherecut_media::backend::SeekMode;
use spherecut_playback::{
    AudioDevice, CacheBudget, DecoderPreference, DeviceAudio, PREROLL_AUDIO, PREROLL_LIMIT,
    PlayState, Player, PlayerConfig, PlayerEvent, PlayerParts, SlotState, Stage,
};
use spherecut_synth::fake::{
    SyntheticAudio, SyntheticBackend, SyntheticClip, audio_index, audio_sample,
};
use spherecut_testkit::control::must_fail;

use common::{gpu, pts, snapshot, until};

const WAIT: Duration = Duration::from_secs(20);
/// A 60 Hz display.
const REFRESH: Duration = Duration::from_nanos(16_666_667);
const LATENCY: Duration = Duration::from_millis(20);
/// More presents than the presenter keeps intervals of.
const WARM_UP: u32 = 64;

fn config() -> PlayerConfig {
    PlayerConfig {
        cache: CacheBudget::Bytes(64 << 20),
        decoder: DecoderPreference::Software,
        ..PlayerConfig::default()
    }
}

fn backend(fps: FrameRate, seconds: u32) -> (SyntheticBackend, SyntheticAudio) {
    let frames = (f64::from(seconds) * fps.to_f64()).ceil() as u64 + 2;
    let audio = SyntheticAudio::new(Time::from_secs(i64::from(seconds) + 1));
    let clip = SyntheticClip {
        width: 64,
        height: 32,
        rate: fps,
        frames,
        keyint: 30,
        frame_cost: Duration::ZERO,
    };
    (SyntheticBackend::with_audio(clip, audio.clone()), audio)
}

/// What a present showed.
#[derive(Debug, Clone, Copy)]
struct Seen {
    /// The clock's time it was presented for.
    time: Time,
    frame: i64,
}

/// A player on the fake device, presenting at scripted instants.
struct Rig {
    player: Player,
    dev: FakeAudioDevice,
    clock: Arc<AudioClock>,
    fps: FrameRate,
    frames: i64,
    rate: u32,
    audio: SyntheticAudio,
    /// The scripted instant.
    t: Instant,
    /// The frame shown last.
    shown: i64,
    /// Whether the device and the presents wait for the audio decoder
    /// (not while a test stalls it).
    patient: bool,
    /// Callbacks looked at, and the ones checked against the clock.
    looked: usize,
    checked: usize,
    /// How far ahead of a sample heard the clock may be: after a late
    /// callback its floor holds it until the audio catches up.
    hold: Duration,
}

impl Rig {
    fn new(fps: FrameRate, rate: u32, seconds: u32) -> Rig {
        let (backend, audio) = backend(fps, seconds);
        let frames = backend.clip.frames as i64;
        let backend = Arc::new(backend);
        // Scripted time stays ahead of real time, as the decode workers
        // read the clock at real instants: before its anchor's, the
        // clock shows the anchor's time, so they see it no further on
        // than the presents do, and don't skip frames to catch up with
        // it.
        let t0 = Instant::now() + Duration::from_secs(3600);
        // Before the device's first callback, a display's worth of
        // presents, paused, so that the presenter's latency (the median
        // interval between presents) is a refresh and not the zeros of
        // the wait for the first frame.
        let start = t0 + REFRESH * WARM_UP;
        let cfg = FakeConfig {
            rate,
            channels: 2,
            period: 1024,
            latency: LATENCY,
        };
        let (out, sink, mut dev) = FakeAudioDevice::new(cfg, start);
        dev.set_wait(WAIT);
        let clock = out.clock();
        let parts = PlayerParts {
            audio: Some(Arc::new(DeviceAudio::given(backend.clone(), out, sink))),
            ..PlayerParts::new(backend, gpu().clone(), Arc::new(SystemClock::new()))
        };
        let player = Player::new(parts, config()).unwrap();
        player.open("av.synthetic".into());
        let first = until(WAIT, || player.present(t0).filter(|p| pts(p) == [0]));
        assert!(first.is_some(), "the first frame never came up");
        assert!(snapshot(&player).has_audio);
        let mut t = t0;
        while t < start {
            t += REFRESH;
            let _ = player.present(t);
        }
        Rig {
            player,
            dev,
            clock,
            fps,
            frames,
            rate,
            audio,
            t,
            shown: 0,
            patient: true,
            looked: 0,
            checked: 0,
            hold: Duration::ZERO,
        }
    }

    /// Stall the audio decoder, or let it go again.
    fn stall_audio(&mut self, stall: bool) {
        if stall {
            self.audio.valve.close();
        } else {
            self.audio.valve.release();
        }
        self.patient = !stall;
        self.dev.set_wait(if stall { Duration::ZERO } else { WAIT });
    }

    /// The frame whose interval holds `t`.
    fn due(&self, t: Time) -> i64 {
        self.fps
            .time_to_frame(t, Rounding::Floor)
            .unwrap()
            .clamp(0, self.frames - 1)
    }

    /// The next refresh: run the device up to it, checking its callbacks
    /// against the clock, and present, waiting (in real time) for the
    /// frame due to be ready, and while prerolling for the audio. The
    /// frame shown is the one whose interval holds the time presented
    /// for, and video never goes back. What was presented is dropped,
    /// so that its slot can go.
    fn refresh(&mut self) -> Seen {
        if self.patient
            && !self.clock.is_running()
            && self.player.snapshot().state == PlayState::Seeking
        {
            let ready = until(WAIT, || self.clock.ready(PREROLL_AUDIO).then_some(()));
            assert!(ready.is_some(), "the audio never came for the preroll");
        }
        self.t += REFRESH;
        self.dev.run_until(self.t);
        self.check_callbacks();
        // One present, and if its frame isn't up yet, another once it is:
        // presenting again and again at one instant would shrink the
        // presenter's latency (the median interval between presents) and
        // move its playhead back.
        let t = self.t;
        let mut p = until(WAIT, || self.player.present(t)).unwrap();
        if pts(&p) != [self.due(p.time)] {
            let want = self.fps.frame_to_time(self.due(p.time)).unwrap();
            let playhead = p.time;
            drop(p);
            let up = until(WAIT, || {
                // A present whose playhead found the cache's lock taken
                // asks for a repaint, which a GUI's next frame gives.
                if self.player.cache().stats().playhead != playhead {
                    let _ = self.player.present(t);
                }
                self.player
                    .slots()
                    .views()
                    .iter()
                    .any(|v| {
                        v.frame.time == want
                            && matches!(v.state, SlotState::Ready | SlotState::Shown)
                    })
                    .then_some(())
            });
            p = self.player.present(t).unwrap();
            if up.is_none() || pts(&p) != [self.due(p.time)] {
                let snap = self.player.snapshot();
                let views: Vec<_> = self
                    .player
                    .slots()
                    .views()
                    .iter()
                    .map(|v| (v.state, v.frame.time))
                    .collect();
                panic!(
                    "frame {:?} shown for {:?}, frame {} due; slots {views:?}; cache {:?}; counters {:?}",
                    pts(&p),
                    p.time,
                    self.due(p.time),
                    self.player.cache().stats(),
                    snap.perf.counters,
                );
            }
        }
        let k = pts(&p)[0];
        assert!(k >= self.shown, "back from frame {} to {k}", self.shown);
        self.shown = k;
        Seen {
            time: p.time,
            frame: k,
        }
    }

    /// The latest callback anchors the clock: at its first frame's
    /// instant, the clock shows that sample's time (to within half a
    /// sample, or up to [`Rig::hold`] ahead), and the buffer holds that
    /// sample. Earlier callbacks of
    /// the same run were checked as the latest, or are past.
    fn check_callbacks(&mut self) {
        let played = self.dev.played();
        if played.len() == self.looked {
            return;
        }
        self.looked = played.len();
        let p = *played.last().unwrap();
        if p.rendered.from.is_none() {
            return;
        }
        self.check(&p);
        self.checked += 1;
    }

    fn check(&self, p: &Played) {
        let from = p.rendered.from.unwrap();
        let shown = self.clock.time_at(p.heard).to_secs_f64();
        let rate = f64::from(self.rate);
        let ahead = shown - from as f64 / rate;
        let slack = 0.5 / rate + 1e-9;
        assert!(
            (-slack..=self.hold.as_secs_f64() + slack).contains(&ahead),
            "{shown} as sample {from} is heard"
        );
        if p.rendered.fill.copied > 0 && p.rendered.fill.gap == 0 {
            assert_eq!(audio_index(p.first), from % (1 << 20), "{p:?}");
        }
    }

    fn run_for(&mut self, d: Duration) -> Vec<Seen> {
        let end = self.t + d;
        let mut out = Vec::new();
        while self.t < end {
            out.push(self.refresh());
        }
        out
    }

    /// Refresh until a callback after the `skip`th plays audio; that
    /// callback, the latest.
    fn until_heard(&mut self, skip: usize) -> Played {
        for _ in 0..1000 {
            self.refresh();
            let played = self.dev.played();
            if played.len() > skip
                && let Some(p) = played.last()
                && p.rendered.from.is_some()
            {
                return *p;
            }
        }
        panic!("no audio was heard");
    }

    fn output_stats(&self) -> OutputStats {
        self.player.audio_stats().expect("the player has audio")
    }

    fn finish(self) {
        common::join(self.player);
    }
}

#[test]
fn video_follows_the_audio_clock_at_every_rate() {
    for fps in [FrameRate::FPS_29_97, FrameRate::FPS_59_94] {
        for rate in [44_100, 48_000] {
            let mut rig = Rig::new(fps, rate, 61);
            rig.player.play_at(rig.t);
            let presents = rig.run_for(Duration::from_secs(60));
            // Every frame of the minute came up, but for those a 60 Hz
            // display had no present for (at 59.94 fps, one in a
            // thousand).
            let shown: std::collections::BTreeSet<i64> = presents.iter().map(|p| p.frame).collect();
            let last = *shown.last().unwrap();
            let expect = (60.0 * fps.to_f64()) as i64;
            assert!((last - expect).abs() <= 3, "{last} of {expect}");
            assert!(
                shown.len() as i64 >= last - last / 500,
                "{} of {last} frames shown",
                shown.len()
            );
            // The audio: each callback played the samples after the last
            // one's, and the ring never ran dry.
            let played: Vec<Played> = rig
                .dev
                .played()
                .iter()
                .filter(|p| p.rendered.from.is_some())
                .copied()
                .collect();
            for w in played.windows(2) {
                assert_eq!(
                    w[1].rendered.from.unwrap(),
                    w[0].rendered.from.unwrap() + 1024
                );
                assert_eq!(w[1].rendered.fill.copied, 1024);
            }
            assert!(rig.checked as f64 > 59.0 * f64::from(rate) / 1024.0);
            let stats = rig.output_stats();
            assert_eq!(stats.underruns, 0, "{fps:?} at {rate}");
            assert_eq!(stats.fallbacks, 0, "{fps:?} at {rate}");
            // Each frame shown within its interval is in sync: the A/V
            // offset is 0 but where the rig presented before its frame
            // was up (it decodes in step with the presents), late by
            // under a refresh.
            let av = rig.player.perf().samples(Stage::AvOffset);
            let off: Vec<f32> = av.iter().copied().filter(|v| *v != 0.0).collect();
            eprintln!(
                "{fps:?} at {rate}: {} of {} A/V samples off: {off:?}",
                off.len(),
                av.len()
            );
            assert!(av.len() >= 200, "{} A/V samples", av.len());
            // The median is 0 (frame by frame, it was half a frame).
            assert!(off.len() * 2 < av.len(), "{fps:?} at {rate}: {off:?}");
            let refresh_ms = REFRESH.as_secs_f32() * 1000.0;
            assert!(off.iter().all(|v| *v > 0.0 && *v <= refresh_ms), "{off:?}");
            rig.finish();
        }
    }
}

#[test]
fn a_seek_restarts_the_audio_at_its_sample_and_the_video_at_its_frame() {
    for (fps, rate) in [
        (FrameRate::FPS_29_97, 44_100),
        (FrameRate::FPS_59_94, 48_000),
    ] {
        let mut rig = Rig::new(fps, rate, 20);
        rig.player.play_at(rig.t);
        rig.run_for(Duration::from_secs(2));
        let at = fps.frame_to_time(300).unwrap();
        rig.player.seek_at(at, SeekMode::Exact, rig.t);
        rig.shown = 0;
        let before = rig.dev.played().len();
        let first = rig.until_heard(before);
        let sample = (at.to_secs_f64() * f64::from(rate)).round() as i64;
        assert_eq!(first.rendered.from, Some(sample));
        assert_eq!(audio_index(first.first), sample % (1 << 20));
        assert_eq!(
            rig.clock.time_at(first.heard),
            at,
            "exactly the seek's time"
        );
        // Video resumes at the seek's frame, then follows.
        assert_eq!(rig.shown, 300);
        rig.run_for(Duration::from_secs(1));
        assert!(rig.shown > 320);
        assert_eq!(rig.output_stats().fallbacks, 0);
        rig.finish();
    }
}

/// Off 1 (M5.7) the sound is muted, its clock paused, and the video runs
/// at the rate on the player's own clock, the frame due at each present
/// (2, then ½); back at 1 the sound starts at the sample of the time
/// reached, the clock shows that time as it is heard, and the video
/// follows the sound again, every callback in sync.
#[test]
fn off_1_the_sound_is_muted_and_back_at_1_it_plays_in_sync_from_the_time_reached() {
    let rate = 48_000;
    let mut rig = Rig::new(FrameRate::FPS_29_97, rate, 20);
    rig.player.play_at(rig.t);
    // The clock's time at the rig's instant: the last present was for a
    // refresh on (the presenter's latency).
    let refresh = REFRESH.as_secs_f64();
    let mut last = rig
        .run_for(Duration::from_secs(1))
        .last()
        .unwrap()
        .time
        .to_secs_f64();
    let mut at = last - refresh;
    let heard = |rig: &Rig, from: usize| {
        rig.dev.played()[from..]
            .iter()
            .filter(|p| p.rendered.from.is_some())
            .count()
    };
    assert!(heard(&rig, 0) > 0, "nothing was heard at 1");
    let off = rig.dev.played().len();
    for r in [Rational::from_integer(2), Rational::new(1, 2).unwrap()] {
        assert!(rig.player.set_rate_at(r, rig.t));
        let seen = rig.run_for(Duration::from_millis(500));
        assert!(!rig.clock.is_running(), "the sound's clock runs at {r:?}");
        // The time presented for moves on at the rate, from where the
        // change was made, a refresh ahead; slower, it holds at the last
        // until the clock catches up.
        for (n, s) in seen.iter().enumerate() {
            let want = (at + refresh * (n + 2) as f64 * r.to_f64()).max(last);
            assert!(
                (s.time.to_secs_f64() - want).abs() < 1e-6,
                "{r:?}: {:?} presented, {want} due",
                s.time
            );
            last = s.time.to_secs_f64();
        }
        at += refresh * seen.len() as f64 * r.to_f64();
    }
    assert_eq!(heard(&rig, off), 0, "sound was heard off 1");
    assert!(rig.dev.played().len() > off + 40, "the device stopped");
    let back = rig.dev.played().len();
    assert!(rig.player.set_rate_at(Rational::ONE, rig.t));
    let first = rig.until_heard(back);
    let sample = (at * f64::from(rate)).round() as i64;
    let from = first.rendered.from.unwrap();
    assert!(
        (from - sample).abs() <= 1,
        "sample {from} first, {sample} due"
    );
    let shown = rig.clock.time_at(first.heard).to_secs_f64();
    assert!(
        (shown - at).abs() <= 0.5 / f64::from(rate) + 1e-6,
        "{shown} shown as the first sample is heard, {at} reached"
    );
    let checked = rig.checked;
    let before = rig.shown;
    rig.run_for(Duration::from_secs(1));
    assert!(
        rig.checked > checked + 40,
        "{} callbacks checked",
        rig.checked - checked
    );
    assert!(rig.shown >= before + 28, "{} to {}", before, rig.shown);
    let stats = rig.output_stats();
    assert_eq!(stats.fallbacks, 0);
    rig.finish();
}

/// The scrub grain the fake device plays next, paused: each callback run
/// (in real time, waiting for `audio-decode` to hand the grain over)
/// until one plays a grain, then on until it ends. Its first sample and
/// its samples, the first channel's; `None` if no grain comes within
/// `patience`.
fn next_grain(rig: &mut Rig, patience: Duration) -> Option<(i64, Vec<f32>)> {
    let ch = 2;
    let mut first = None;
    let mut samples = Vec::new();
    let began = Instant::now();
    loop {
        let played = rig.dev.tick().unwrap();
        let r = played.rendered;
        assert!(r.from.is_none(), "paused, the ring played: {r:?}");
        match r.grain {
            Some(g) => {
                first.get_or_insert(g);
                let buf = rig.dev.buffer();
                samples.extend((0..r.fill.copied).map(|i| buf[i * ch]));
                if r.fill.copied < buf.len() / ch {
                    return first.map(|f| (f, samples));
                }
            }
            None if first.is_some() => return first.map(|f| (f, samples)),
            None => {
                assert!(rig.dev.buffer().iter().all(|v| *v == 0.0));
                if began.elapsed() > patience {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

/// Whether `samples` are the synthetic sound's from sample `start`,
/// faded in and out over `fade` frames.
fn a_grain_of(samples: &[f32], start: i64, fade: usize) -> Result<(), String> {
    let n = samples.len();
    for (i, v) in samples.iter().enumerate() {
        let want = audio_sample(start + i as i64) * spherecut_audio::grain::envelope(i, n, fade);
        if (v - want).abs() > 1e-6 {
            return Err(format!(
                "sample {i} of the grain from {start}: {v}, not {want}"
            ));
        }
    }
    Ok(())
}

/// Scrub grains (M5.7): paused, a keyframe seek (a drag's) and a step
/// each play 40 ms of the sound at the new position through the output,
/// the media's samples there faded in and out over 5 ms; with the
/// position still, nothing plays. The control: the samples one frame on.
#[test]
fn a_scrub_plays_faded_grains_of_the_sound_at_each_position_and_nothing_still() {
    let rate = 48_000;
    let fps = FrameRate::FPS_29_97;
    let mut rig = Rig::new(fps, rate, 20);
    let grain = spherecut_audio::GRAIN.as_secs_f64() * f64::from(rate);
    let fade = (spherecut_audio::FADE.as_secs_f64() * f64::from(rate)) as usize;
    let sample =
        |k: i64| (fps.frame_to_time(k).unwrap().to_secs_f64() * f64::from(rate)).round() as i64;

    rig.player
        .seek_at(fps.frame_to_time(150).unwrap(), SeekMode::Keyframe, rig.t);
    let (first, samples) = next_grain(&mut rig, WAIT).expect("no grain after the seek");
    assert_eq!(first, sample(150));
    assert_eq!(samples.len(), grain as usize);
    a_grain_of(&samples, first, fade).unwrap();
    assert!(samples[0].abs() < audio_sample(first).abs(), "not faded in");
    let e = must_fail(
        "the samples a frame on",
        a_grain_of(&samples, sample(151), fade),
    );
    eprintln!("control: {e}");

    // Still: nothing, in callbacks over a fifth of a second (a grain
    // comes within milliseconds of being asked for).
    assert!(
        next_grain(&mut rig, Duration::from_millis(200)).is_none(),
        "a grain with the position still"
    );

    // A step: the next frame's sound, once it is shown.
    let shown = until(WAIT, || {
        let p = rig.player.present(rig.t)?;
        (pts(&p) == [150]).then_some(())
    });
    assert!(shown.is_some(), "frame 150 never came up");
    rig.player.step(1);
    let (first, samples) = next_grain(&mut rig, WAIT).expect("no grain after the step");
    assert_eq!(first, sample(151));
    a_grain_of(&samples, first, fade).unwrap();
    assert_eq!(rig.output_stats().grains, 2);
    rig.finish();
}

/// A scrub grain handed over just before a play off 1 plays no more (the
/// M5.7 review's finding K): at 2 the sound's clock stays paused, where
/// the output plays grains, so the play drops it. Paused at 2, a grain
/// plays, the control.
#[test]
fn a_grain_handed_over_before_a_play_off_1_never_plays() {
    let fps = FrameRate::FPS_29_97;
    let mut rig = Rig::new(fps, 48_000, 20);
    assert!(rig.player.set_rate(Rational::from_integer(2)));
    rig.player
        .seek_at(fps.frame_to_time(150).unwrap(), SeekMode::Keyframe, rig.t);
    let control = next_grain(&mut rig, WAIT);
    must_fail("no grain paused at 2", control.is_none());
    rig.player
        .seek_at(fps.frame_to_time(200).unwrap(), SeekMode::Keyframe, rig.t);
    let waiting = until(WAIT, || rig.output_stats().grain_waiting.then_some(()));
    assert!(waiting.is_some(), "the grain was never handed over");
    rig.player.play_at(rig.t);
    assert!(
        next_grain(&mut rig, Duration::from_millis(200)).is_none(),
        "a grain played at 2"
    );
    assert!(!rig.output_stats().grain_waiting);
    assert_eq!(rig.output_stats().grains, 1);
    rig.finish();
}

#[test]
fn a_decode_stall_keeps_the_clock_and_video_running_and_skips_the_debt() {
    let mut rig = Rig::new(FrameRate::FPS_29_97, 48_000, 20);
    rig.player.play_at(rig.t);
    rig.run_for(Duration::from_secs(2));
    // The audio decoder stalls; the ring drains, then runs dry.
    rig.stall_audio(true);
    let start = rig.t;
    let dry_at = loop {
        let p = rig.refresh();
        if rig.output_stats().underruns > 0 {
            break p.time;
        }
        assert!(rig.t.duration_since(start) < Duration::from_secs(2));
    };
    // 200 ms dry: video and the clock go on.
    let during = rig.run_for(Duration::from_millis(200));
    let ran = during.last().unwrap().time.checked_sub(dry_at).unwrap();
    assert!(
        (ran.to_secs_f64() - 0.2).abs() < 0.03,
        "the clock ran {ran:?} in 200 ms"
    );
    assert!(during.last().unwrap().frame >= during[0].frame + 5);
    // The decoder comes back: the next sample heard is the one due (the
    // rig checks each callback against the clock and the sample).
    rig.stall_audio(false);
    let before = rig.dev.played().len();
    let checked = rig.checked;
    rig.run_for(Duration::from_secs(1));
    let back = rig.dev.played()[before..]
        .iter()
        .find(|p| p.rendered.fill.copied == 1024)
        .copied()
        .expect("audio came back");
    assert!(back.rendered.from.unwrap() > 0);
    assert!(rig.checked > checked + 30);
    let stats = rig.output_stats();
    assert_eq!(stats.underruns, 1, "one dry spell");
    assert_eq!(stats.fallbacks, 0);
    rig.finish();
}

#[test]
fn a_late_callback_never_takes_the_video_back() {
    // A callback 30 ms late makes the clock correct its rate, which can
    // bring a time read a present's latency ahead of it below the one
    // read at the present before (D35).
    const LATE: Duration = Duration::from_millis(30);
    let mut rig = Rig::new(FrameRate::FPS_29_97, 48_000, 20);
    rig.hold = LATE;
    rig.player.play_at(rig.t);
    let mut last = rig.run_for(Duration::from_secs(1)).last().unwrap().time;
    for _ in 0..20 {
        rig.dev.stall(LATE);
        for p in rig.run_for(Duration::from_millis(250)) {
            assert!(p.time >= last, "back from {last:?} to {:?}", p.time);
            last = p.time;
        }
    }
    assert!(rig.shown > 150);
    let stats = rig.output_stats();
    assert_eq!(stats.underruns, 0);
    assert_eq!(stats.fallbacks, 0);
    rig.finish();
}

#[test]
fn losing_the_device_moves_to_the_system_clock_without_a_jump() {
    let mut rig = Rig::new(FrameRate::FPS_29_97, 48_000, 20);
    rig.player.play_at(rig.t);
    rig.run_for(Duration::from_secs(2));
    let t = rig.t + Duration::from_millis(5);
    let before = rig.clock.time_at(t);
    rig.dev.lose(t);
    let after = rig.clock.time_at(t);
    let jump = (after.to_secs_f64() - before.to_secs_f64()).abs();
    assert!(jump < 0.001, "{jump} s");
    assert!(rig.output_stats().on_system_clock);
    // Video plays on, on the system clock.
    let presents = rig.run_for(Duration::from_secs(1));
    let ran = presents
        .last()
        .unwrap()
        .time
        .checked_sub(presents[0].time)
        .unwrap()
        .to_secs_f64();
    assert!((ran - 1.0).abs() < 0.02, "{ran}");
    // A new stream takes the clock back to the audio, with no jump.
    rig.dev.restore(rig.t);
    let mut last = presents.last().unwrap().time;
    let checked = rig.checked;
    for _ in 0..60 {
        let p = rig.refresh();
        let step = p.time.checked_sub(last).unwrap().to_secs_f64();
        assert!(step < REFRESH.as_secs_f64() + 0.001, "a jump of {step} s");
        last = p.time;
    }
    let stats = rig.output_stats();
    assert!(!stats.on_system_clock);
    assert_eq!(stats.fallbacks, 1);
    assert!(rig.checked > checked + 30);
    rig.finish();
}

#[test]
fn a_preroll_waits_its_limit_for_the_audio_and_then_plays_without_it() {
    let mut rig = Rig::new(FrameRate::FPS_29_97, 48_000, 20);
    rig.player.play_at(rig.t);
    rig.run_for(Duration::from_secs(1));
    rig.stall_audio(true);
    let at = FrameRate::FPS_29_97.frame_to_time(200).unwrap();
    rig.player.seek_at(at, SeekMode::Exact, rig.t);
    rig.shown = 0;
    let start = rig.t;
    // The seek's frame comes up; the clock waits for the audio.
    let mut late = None;
    while rig.t < start + PREROLL_LIMIT + Duration::from_millis(500) {
        let p = rig.refresh();
        if late.is_none()
            && rig
                .player
                .events()
                .iter()
                .any(|e| matches!(e, PlayerEvent::AudioLate))
        {
            late = Some((rig.t, p.time));
        }
    }
    let (when, time) = late.expect("the preroll never gave up");
    let waited = when.duration_since(start);
    assert!(
        waited >= PREROLL_LIMIT && waited < PREROLL_LIMIT + Duration::from_millis(100),
        "{waited:?}"
    );
    // It played on from the seek's time, on the system clock.
    assert!(
        time.checked_sub(at).unwrap().to_secs_f64() < 0.05,
        "{time:?}"
    );
    assert!(rig.output_stats().on_system_clock);
    assert!(rig.clock.is_running());
    rig.stall_audio(false);
    rig.finish();
}

fn player_on(backend: SyntheticBackend, device: AudioDevice) -> Player {
    let backend = Arc::new(backend);
    let parts = PlayerParts {
        audio: Some(Arc::new(DeviceAudio::new(backend.clone(), device))),
        ..PlayerParts::new(backend, gpu().clone(), Arc::new(SystemClock::new()))
    };
    Player::new(parts, config()).unwrap()
}

fn null_player(backend: SyntheticBackend) -> Player {
    player_on(
        backend,
        AudioDevice::Null {
            rate: 48_000,
            channels: 2,
        },
    )
}

/// The output `AudioOpened` names, once frame 0 is up.
fn opened_on(player: &Player) -> Option<OutputKind> {
    assert!(
        until(WAIT, || player
            .present(Instant::now())
            .filter(|p| pts(p) == [0]))
        .is_some()
    );
    until(WAIT, || {
        player.events().into_iter().find_map(|e| match e {
            PlayerEvent::AudioOpened { output } => output.map(|s| s.kind),
            _ => None,
        })
    })
}

/// `AudioDevice::Default` plays on the default device when it opens,
/// and on the null output when it doesn't, as here.
#[test]
fn the_default_device_is_the_null_output_without_one() {
    let expected = match spherecut_audio::Output::open_device() {
        Ok(_) => OutputKind::Device,
        Err(_) => OutputKind::Null,
    };
    let (backend, _audio) = backend(FrameRate::FPS_29_97, 2);
    let player = player_on(backend, AudioDevice::Default);
    player.open("default.synthetic".into());
    assert_eq!(opened_on(&player), Some(expected));
    common::join(player);
}

#[test]
fn the_null_output_keeps_time() {
    let (backend, _audio) = backend(FrameRate::FPS_29_97, 10);
    let player = null_player(backend);
    player.open("null.synthetic".into());
    assert_eq!(opened_on(&player), Some(OutputKind::Null));
    player.play();
    // Playing starts once the first audio is heard.
    let start = until(WAIT, || {
        let now = Instant::now();
        let p = player.present(now)?;
        (p.time > Time::ZERO).then_some((now, p.time))
    })
    .unwrap();
    let mut last = start;
    while last.0.duration_since(start.0) < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(16));
        let now = Instant::now();
        if let Some(p) = player.present(now) {
            last = (now, p.time);
        }
    }
    let wall = last.0.duration_since(start.0).as_secs_f64();
    let ran = last.1.checked_sub(start.1).unwrap().to_secs_f64();
    assert!((ran / wall - 1.0).abs() < 0.05, "{ran} s in {wall} s");
    common::join(player);
}

/// The audio's threads are the player's: a newer open ends the last
/// file's, and the player's join waits for them, a decoder stuck waiting
/// for its read included, and reports them.
#[test]
fn the_audio_threads_end_with_their_open_and_the_players_join() {
    let (backend, audio) = backend(FrameRate::FPS_29_97, 10);
    let player = null_player(backend);
    for name in ["first.synthetic", "second.synthetic"] {
        player.open(name.into());
        assert_eq!(opened_on(&player), Some(OutputKind::Null), "{name}");
        player.play();
        let playing = until(WAIT, || {
            player
                .present(Instant::now())
                .filter(|p| p.time > Time::ZERO)
        });
        assert!(playing.is_some(), "{name} never played");
    }
    audio.valve.close();
    std::thread::sleep(Duration::from_millis(50));
    let report = player.join(common::JOIN);
    assert!(report.is_clean(), "{report:?}");
    let count = |name: &str| report.joined.iter().filter(|j| *j == name).count();
    assert_eq!(
        (count("audio-decode"), count("audio-null")),
        (2, 2),
        "{report:?}"
    );
}

/// This thread's id, as `/proc/self/task` names it.
fn thread_id() -> String {
    let link = std::fs::read_link("/proc/thread-self").expect("Linux's /proc/thread-self");
    link.file_name().unwrap().to_string_lossy().into_owned()
}

/// Whether this process's thread `tid` is still running under `name`:
/// its `/proc/self/task` entry goes once it has ended, before any join.
fn running(tid: &str, name: &str) -> bool {
    std::fs::read_to_string(format!("/proc/self/task/{tid}/comm")).is_ok_and(|c| c.trim() == name)
}

/// The ids of this process's threads named `name`.
fn threads_named(name: &str) -> std::collections::BTreeSet<String> {
    std::fs::read_dir("/proc/self/task")
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|tid| running(tid, name))
        .collect()
}

/// `SyntheticBackend`, noting the id of the `audio-decode` thread that
/// opens the file's audio.
#[derive(Debug)]
struct Watched {
    inner: SyntheticBackend,
    decode: Arc<std::sync::Mutex<Option<String>>>,
}

impl spherecut_media::backend::MediaBackend for Watched {
    fn name(&self) -> &'static str {
        "watched"
    }

    fn probe(
        &self,
        path: &std::path::Path,
    ) -> Result<spherecut_media::probe::ProbeReport, spherecut_media::probe::ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &std::path::Path,
        req: &spherecut_media::backend::VideoRequest,
    ) -> Result<Box<dyn spherecut_media::backend::VideoDecode>, spherecut_media::MediaError> {
        self.inner.open_video(path, req)
    }

    fn open_audio(
        &self,
        path: &std::path::Path,
        req: &spherecut_media::backend::AudioRequest,
    ) -> Result<Box<dyn spherecut_media::backend::AudioDecode>, spherecut_media::MediaError> {
        if std::thread::current().name() == Some("audio-decode") {
            *self.decode.lock().unwrap() = Some(thread_id());
        }
        self.inner.open_audio(path, req)
    }

    fn track_timing(
        &self,
        path: &std::path::Path,
        stream: usize,
    ) -> Result<Option<spherecut_media::mp4::TrackTiming>, spherecut_media::MediaError> {
        self.inner.track_timing(path, stream)
    }
}

/// A player of a 10 s clip with audio, playing on a null output of the
/// test's own: the player, and the ids of its `audio-decode` thread and
/// its output's `audio-null` thread.
fn playing_with_watched_audio() -> (Player, [(&'static str, String); 2]) {
    // The output's thread, told from those of the tests beside this one
    // by being the one new thread of its name after the output is made.
    let (output, sink, null) = loop {
        let before = threads_named("audio-null");
        let (output, sink) = spherecut_audio::Output::null(48_000, 2);
        let new: Vec<String> = threads_named("audio-null")
            .difference(&before)
            .cloned()
            .collect();
        if let [tid] = new.as_slice() {
            break (output, sink, tid.clone());
        }
    };
    let (inner, _audio) = backend(FrameRate::FPS_29_97, 10);
    let decode = Arc::new(std::sync::Mutex::new(None));
    let backend = Arc::new(Watched {
        inner,
        decode: decode.clone(),
    });
    let parts = PlayerParts {
        audio: Some(Arc::new(DeviceAudio::given(backend.clone(), output, sink))),
        ..PlayerParts::new(backend, gpu().clone(), Arc::new(SystemClock::new()))
    };
    let player = Player::new(parts, config()).unwrap();
    player.open("close.synthetic".into());
    assert_eq!(opened_on(&player), Some(OutputKind::Null));
    player.play();
    let playing = until(WAIT, || {
        player
            .present(Instant::now())
            .filter(|p| p.time > Time::ZERO)
    });
    assert!(playing.is_some(), "it never played");
    let decode = decode
        .lock()
        .unwrap()
        .clone()
        .expect("audio-decode opened the audio");
    (player, [("audio-decode", decode), ("audio-null", null)])
}

/// How long after `end` ran, on a thread marked as the UI's, the
/// threads ended, waiting at most `wait`; else which still run.
fn threads_end(
    player: &Player,
    threads: &[(&'static str, String); 2],
    end: impl FnOnce(&Player),
    wait: Duration,
) -> Result<Duration, String> {
    use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
    for (name, tid) in threads {
        assert!(running(tid, name), "{name} ({tid}) wasn't running");
    }
    let start = Instant::now();
    mark_ui_thread_with(OnBlock::Panic);
    end(player);
    unmark_ui_thread();
    until(wait, || {
        threads
            .iter()
            .all(|(name, tid)| !running(tid, name))
            .then(|| start.elapsed())
    })
    .ok_or_else(|| {
        let left: Vec<&str> = threads
            .iter()
            .filter(|(name, tid)| running(tid, name))
            .map(|(name, _)| *name)
            .collect();
        format!("{left:?} still running after {wait:?}")
    })
}

/// `Player::close` ends the open's audio threads, `audio-decode` and its
/// output's, with no newer open, where they lived on until the player's
/// shutdown (the project review's F045): each is watched by its id in
/// `/proc/self/task`, which goes when the thread ends, before any join.
/// The close runs on a thread marked as the UI's, where it may not wait.
/// The join after it is clean and counts each once; and an open after a
/// close plays with audio. Control: a pause in place of the close leaves
/// them running.
#[test]
fn close_ends_the_audio_threads() {
    let (player, threads) = playing_with_watched_audio();
    let took = threads_end(&player, &threads, Player::close, common::JOIN).unwrap();
    eprintln!("the audio threads ended {took:?} after the close");
    let report = player.join(common::JOIN);
    assert!(report.is_clean(), "{report:?}");
    let count = |name: &str| report.joined.iter().filter(|j| *j == name).count();
    assert_eq!(
        (count("audio-decode"), count("audio-null")),
        (1, 1),
        "{report:?}"
    );

    let (paused, threads) = playing_with_watched_audio();
    let why = must_fail(
        "a pause in place of the close",
        threads_end(&paused, &threads, Player::pause, Duration::from_millis(500)),
    );
    assert!(why.contains("audio-decode"), "{why}");
    common::join(paused);

    let (backend, _audio) = backend(FrameRate::FPS_29_97, 10);
    let player = null_player(backend);
    player.open("before.synthetic".into());
    assert_eq!(opened_on(&player), Some(OutputKind::Null));
    player.close();
    player.open("after.synthetic".into());
    assert_eq!(
        opened_on(&player),
        Some(OutputKind::Null),
        "an open after a close"
    );
    player.play();
    let playing = until(WAIT, || {
        player
            .present(Instant::now())
            .filter(|p| p.time > Time::ZERO)
    });
    assert!(playing.is_some(), "an open after a close never played");
    assert!(snapshot(&player).has_audio && player.audio_stats().is_some());
    common::join(player);
}

#[test]
fn a_file_without_audio_plays_on_the_players_clock() {
    let player = null_player(SyntheticBackend::new(SyntheticClip {
        frames: 30,
        ..SyntheticClip::default()
    }));
    player.open("silent.synthetic".into());
    assert!(
        until(WAIT, || player
            .present(Instant::now())
            .filter(|p| pts(p) == [0]))
        .is_some()
    );
    assert!(!snapshot(&player).has_audio);
    assert!(
        player
            .events()
            .iter()
            .any(|e| matches!(e, PlayerEvent::NoAudio))
    );
    assert!(player.audio_stats().is_none());
    common::join(player);
}
