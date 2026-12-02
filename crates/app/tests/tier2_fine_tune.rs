//! Estimate distance's decode and fit timed on clip 8 at 8K30 (M3 plan
//! 13.4: "5 to 10 s in software at 8K30 on odin [C]"), recorded and not
//! gated: Tier 2, run by the orchestrator on odin through
//! `cargo xtask hw-test --no-tier1 --only estimate_distance_times_clip_8
//! --samples <dir>`, never by a unit. hw-test sets `SPHERECUT_BENCH_OUT`,
//! so each figure lands in its report's benchmark table and each note
//! under it; elsewhere both go to stderr. Its one Tier 1 test,
//! [`the_clip_8_timing_refuses_a_run_whose_fit_never_ran`], checks the
//! check on made-up answers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use spherecut_app::fine_tune::{self, EstimateError};
use spherecut_core::{Rational, Time};
use spherecut_export::Pace;
use spherecut_media::doctor::{self, Options};
use spherecut_media::probe::probe;
use spherecut_media::project::camera_source;
use spherecut_render::seam::StripSpec;
use spherecut_render::seam::fit::SECTORS;
use spherecut_render::seam::fit::distance::{Distance, DistanceError, MIN_SECTORS};
use spherecut_testkit::bench;
use spherecut_testkit::control::must_fail;
use spherecut_testkit::samples;
use spherecut_testkit::tier2;

/// What each figure stands against (M3 plan 13.4).
const AGAINST: &str =
    "against 13.4's \"5 to 10 s in software at 8K30 on odin [C]\", recorded, not gated";

/// How often the test's own thread reads the call's count of frames
/// decoded, for the time of its last rise: the decode's seconds are good
/// to this.
const WATCH: Duration = Duration::from_millis(10);

/// Whether a timed Estimate distance's fit ran over the frames it read,
/// so that its times are an estimate's: it decoded at least one frame,
/// and it answered with a q, a number, in m⁻¹, or with one of the fit's
/// refusals of what it read ([`DistanceError::TooFewSectors`], as clip 8
/// gives at its middle, or [`DistanceError::PastReach`]), which the row
/// records as its answer. It fails only where the fit never ran: no frame
/// decoded, no frames to fit, a decode, seek or open that failed, Cancel,
/// a stop, the reference's refusal, or a q that is no number.
/// `decoded` is the call's count of frames decoded; `got` its answer.
fn ran(decoded: u64, got: &Result<Distance, EstimateError>) -> Result<(), String> {
    if decoded == 0 {
        return Err(
            "Estimate distance decoded no frame of clip 8, so there is no time to keep".into(),
        );
    }
    match got {
        Ok(d) if d.q_per_m.is_finite() => Ok(()),
        Ok(d) => Err(format!(
            "Estimate distance decoded {decoded} frames of clip 8 and found a q of {}, no \
             number",
            d.q_per_m
        )),
        Err(EstimateError::Fit(
            DistanceError::TooFewSectors { .. } | DistanceError::PastReach { .. },
        )) => Ok(()),
        Err(why) => Err(format!(
            "Estimate distance decoded {decoded} frames of clip 8 and its fit never ran: {why}"
        )),
    }
}

/// A made-up answer of q `q` m⁻¹ from 5 frames, as [`ran`] reads one.
fn answer(q: f64) -> Result<Distance, EstimateError> {
    Ok(Distance {
        q_per_m: q,
        sectors: [q; SECTORS],
        measured: SECTORS,
        frames: 5,
        spec: StripSpec::TIER1,
        at_bound: false,
        residual_px: 0.1,
        unwrapped_at: vec![0.0, q],
    })
}

/// The check of H2's row, on made-up answers (M3.13's fix round, the
/// review's T4): a q, and each of the fit's refusals of what it read,
/// clip 8's 7 of 24 sectors among them, are answers the row records;
/// controls, each through `must_fail`: no frame decoded, no frames to
/// fit, a decode that failed, Cancel, a stop, the reference's refusal
/// and a q that is no number, where the fit never ran or gave no
/// number.
#[test]
fn the_clip_8_timing_refuses_a_run_whose_fit_never_ran() {
    let began = Instant::now();
    let refused = |e: DistanceError| Err(EstimateError::Fit(e));
    let answers = [
        ("a q", answer(0.67)),
        (
            "clip 8's 7 of 24 sectors",
            refused(DistanceError::TooFewSectors {
                measured: 7,
                need: MIN_SECTORS,
                from: 0.0,
            }),
        ),
        (
            "past the reach",
            refused(DistanceError::PastReach {
                from: 0.0,
                unwrapped_at: vec![0.0, 1.4, 2.6],
            }),
        ),
    ];
    for (what, got) in &answers {
        ran(187, got).unwrap_or_else(|e| panic!("{what}: {e}"));
        eprintln!("{what}: recorded");
    }
    let controls = [
        ("no frame decoded", 0, answer(0.67)),
        ("no frames to fit", 187, refused(DistanceError::NoFrames)),
        (
            "a decode that failed",
            187,
            Err(EstimateError::Read(
                "track 0 (stream 0) won't decode: end of file".into(),
            )),
        ),
        ("Cancel", 187, Err(EstimateError::Cancelled)),
        ("a stop", 187, refused(DistanceError::Stopped)),
        (
            "the reference's refusal",
            187,
            refused(DistanceError::Render(
                spherecut_render::RenderError::Invalid(
                    "a plane that doesn't match its layout".into(),
                ),
            )),
        ),
        ("a q that is no number", 187, answer(f64::NAN)),
    ];
    for (what, decoded, got) in &controls {
        let why = must_fail(what, ran(*decoded, got));
        eprintln!("{what}: {why}");
    }
    eprintln!(
        "the_clip_8_timing_refuses_a_run_whose_fit_never_ran took {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// Estimate distance as the window runs it on clip 8 (`tripod_seam`), at
/// the clip's middle, without a window: the master's two lens tracks and
/// its length read from its own probe (clip 8 has 966 frames a track and
/// a length of 32 233 ms, docs/formats/insta360.md's table of takes), the
/// rig built as the window builds it, from the file's camera source (the
/// X5 row) at the sides of the two tracks' streams, and a Pace of its own
/// that no pass has reached, so its `stand_aside` returns at once, as
/// when the viewer has never played. Recorded through `bench`: the call's
/// wall time, its decode (from the call to the last rise of the count of
/// frames decoded, read every [`WATCH`]), the fit (the rest), the frames
/// decoded and the q, with the sectors that measured one in a note.
#[test]
#[ignore = "tier2: needs the samples (tripod_seam)"]
fn estimate_distance_times_clip_8() {
    let dir = tier2::require_samples_cpu();
    let path = samples::master_in(&dir, samples::entry("tripod_seam"))
        .unwrap_or_else(|why| tier2::skip(why));
    let report = probe(&path).expect("clip 8's probe");
    let tracks = report
        .camera_file
        .lenses
        .as_ref()
        .expect("clip 8's lens tracks, as its probe names them")
        .tracks;
    let stream = |track: usize| {
        report
            .streams
            .iter()
            .find(|s| s.index == track)
            .unwrap_or_else(|| panic!("clip 8 has no stream {track}"))
    };
    let side = |track: usize| {
        stream(track)
            .video
            .as_ref()
            .unwrap_or_else(|| panic!("clip 8's stream {track} is no video"))
            .width
    };
    let source = camera_source(spherecut_media::Source::path(&path), &report)
        .expect("clip 8's camera source")
        .expect("clip 8 is a camera's pair of lenses");
    let rig = source
        .rig([side(tracks[0]), side(tracks[1])])
        .expect("the rig the window builds for clip 8");
    let length = stream(tracks[0])
        .duration
        .expect("clip 8's first lens track's length");
    let at = Time::seconds(
        length
            .as_rational()
            .checked_div(Rational::from_integer(2))
            .unwrap(),
    );
    let tracks = tracks.map(|t| u32::try_from(t).unwrap());
    let pace = Pace::default();

    // The control, on the real path: the same call cancelled before it
    // began decodes nothing and finds no q.
    let decoded = AtomicU64::new(0);
    let cancelled = Arc::new(AtomicBool::new(true));
    let got = fine_tune::estimate(&path, tracks, rig, at, &pace, &cancelled, &decoded);
    let why = must_fail(
        "Estimate distance cancelled before it began",
        ran(decoded.load(Ordering::Relaxed), &got),
    );
    eprintln!("cancelled before it began: {why}");

    let decoded = AtomicU64::new(0);
    let cancelled = Arc::new(AtomicBool::new(false));
    let done = AtomicBool::new(false);
    let began = Instant::now();
    let (got, wall, decode) = std::thread::scope(|s| {
        let watch = s.spawn(|| last_rise(began, &done, &decoded));
        let got = fine_tune::estimate(&path, tracks, rig, at, &pace, &cancelled, &decoded);
        let wall = began.elapsed();
        done.store(true, Ordering::Release);
        (got, wall, watch.join().unwrap())
    });
    let frames = decoded.load(Ordering::Relaxed);

    bench::note(format!(
        "Estimate distance on clip 8 ({}, tracks {tracks:?}, at {:.3} s of {:.3} s) on {}, \
         {} cores, FFmpeg {}",
        path.file_name().unwrap().to_string_lossy(),
        at.to_secs_f64(),
        length.to_secs_f64(),
        cpu_model(),
        std::thread::available_parallelism().map_or(1, |n| n.get()),
        ffmpeg_version(),
    ));
    bench::note(format!(
        "Estimate distance on clip 8: each figure {AGAINST}"
    ));
    bench::note(format!("Estimate distance on clip 8's control: {why}"));
    bench::record("Estimate distance on clip 8: wall", wall.as_secs_f64(), "s");
    bench::record(
        "Estimate distance on clip 8: decode",
        decode.as_secs_f64(),
        "s",
    );
    bench::record(
        "Estimate distance on clip 8: fit",
        (wall - decode.min(wall)).as_secs_f64(),
        "s",
    );
    bench::record(
        "Estimate distance on clip 8: frames decoded",
        frames as f64,
        "frames",
    );
    match &got {
        Ok(d) => {
            bench::record("Estimate distance on clip 8: q", d.q_per_m, "m⁻¹");
            let sectors: Vec<String> = d.sectors.iter().map(|q| format!("{q:.3}")).collect();
            bench::note(format!(
                "Estimate distance on clip 8: q {:.3} m⁻¹ from {} pairs of frames, {} of {} \
                 sectors measured one ({})",
                d.q_per_m,
                d.frames,
                d.measured,
                d.sectors.len(),
                sectors.join(", "),
            ));
        }
        Err(why) => bench::not_measured("Estimate distance on clip 8: q", why),
    }
    ran(frames, &got).unwrap();
}

/// When, from `began`, `decoded` last rose, read every [`WATCH`] until
/// `done` is set; its last count is read after `done`.
#[expect(
    clippy::disallowed_methods,
    reason = "the test's own thread waits between reads, off any UI thread"
)]
fn last_rise(began: Instant, done: &AtomicBool, decoded: &AtomicU64) -> Duration {
    let mut seen = 0;
    let mut rose = Duration::ZERO;
    loop {
        let over = done.load(Ordering::Acquire);
        let n = decoded.load(Ordering::Relaxed);
        if n > seen {
            seen = n;
            rose = began.elapsed();
        }
        if over {
            return rose;
        }
        std::thread::sleep(WATCH);
    }
}

/// The CPU's model, as /proc/cpuinfo names it.
#[expect(
    clippy::disallowed_methods,
    reason = "the test reads /proc/cpuinfo for its note, off any UI thread"
)]
fn cpu_model() -> String {
    std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("model name"))
                .and_then(|l| l.split_once(':'))
                .map(|(_, m)| m.trim().to_owned())
        })
        .unwrap_or_else(|| "a CPU /proc/cpuinfo doesn't name".into())
}

/// The version of the FFmpeg the decoders link, as the doctor reports it
/// (it is its only reader), the package manager left unasked.
fn ffmpeg_version() -> String {
    let node = tier2::render_node().unwrap_or_else(|| PathBuf::from("/dev/dri/renderD128"));
    doctor::run_with(
        &node,
        Options {
            query_packages: false,
        },
    )
    .ffmpeg_version
}
