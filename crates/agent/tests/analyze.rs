//! `analyze` (a1-plan section 6.3 and 11.2) on clips synth writes:
//! timing finds what `jitter-dups` plants, in MP4 and in a Matroska
//! remux, and calls a constant rate constant; motion finds a cut; audio
//! measures `levels`' sections; a call short of time returns the buckets
//! it finished and where to go on from; errors name their argument.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::limits::{ANALYZE_RESERVE, LISTED, RESULT_CHARS};
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::tools::Spherecut;
use spherecut_agent::{Roots, ToolError};
use spherecut_camera::insta360::X5_IMU;
use spherecut_core::{FrameRate, Rational};
use spherecut_motion::Mount;
use spherecut_motion::synth::Trajectory;
use spherecut_synth::audio::{LEVELS_CLIPPED, LEVELS_LOUD, LEVELS_QUIET, LEVELS_SILENT};
use spherecut_synth::insv::{self, Field, Records};
use spherecut_synth::lens::{Motion, Turn as RigTurn, x5_like_planted};
use spherecut_synth::media::{self, Spec};
use spherecut_testkit::control::must_fail;

/// The test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("analyze-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn tools(&self) -> Spherecut {
        Spherecut::new(Roots::new(std::slice::from_ref(&self.0), None).unwrap())
    }
}

fn call(tools: &Spherecut, args: Value, time: Duration) -> Result<Value, ToolError> {
    let cx = CallCx::standalone(Instant::now() + time);
    tools.call("analyze", args, &cx).map(|o| o.result)
}

fn analyze(tools: &Spherecut, args: Value) -> Value {
    let r = call(tools, args, Duration::from_secs(50)).unwrap();
    assert_eq!(r["complete"], true, "{r}");
    assert!(r.get("next_from").is_none(), "{r}");
    r
}

/// Slots as seconds, to the millisecond, as analyze gives times.
fn at(slots: &[u32]) -> Value {
    json!(
        slots
            .iter()
            .map(|&s| (f64::from(s) / 30.0 * 1000.0).round() / 1000.0)
            .collect::<Vec<_>>()
    )
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

/// A time's seconds, to the millisecond, after checking that its
/// `exact` reads back to them.
fn ms(t: &Value) -> f64 {
    let exact: Rational = t["exact"].as_str().unwrap().parse().unwrap();
    let s = f(&t["seconds"]);
    assert!((exact.to_f64() - s).abs() < 1e-9, "{t}");
    (s * 1000.0).round() / 1000.0
}

/// A list of times, as [`at`] gives them.
fn when(list: &Value) -> Value {
    json!(list.as_array().unwrap().iter().map(ms).collect::<Vec<_>>())
}

/// What `jitter-dups` plants, as timing should find it in `file`, whose
/// durations are within `ms` of the planted ones.
fn finds_what_jitter_dups_plants(tools: &Spherecut, file: &Path, ms: f64) {
    let r = analyze(tools, json!({"file": file, "kind": "timing"}));
    let s = &r["summary"];
    assert_eq!(r["kind"], "timing");
    assert_eq!(r["stream"], 0);
    assert_eq!(r["from"]["seconds"], 0.0);
    assert!((f(&r["to"]["seconds"]) - 10.0).abs() < 0.05, "{r}");
    assert_eq!(r["buckets"].as_array().unwrap().len(), 50);
    assert_eq!(s["frames"], media::jitter_dups_frames().len());
    assert_eq!(s["nominal_fps"], 30.0, "{s}");
    assert_eq!(s["vfr"], true);
    // Each gap is the frame before it lasting four slots.
    let gaps: Vec<u32> = media::JITTER_GAPS.iter().map(|g| g - 1).collect();
    assert_eq!(s["gaps"]["count"], 2, "{s}");
    assert_eq!(s["gaps"]["missing"], 2 * media::JITTER_GAP_SLOTS);
    assert_eq!(when(&s["gaps"]["at"]), at(&gaps));
    assert_eq!(s["dups"]["count"], 2, "{s}");
    assert_eq!(when(&s["dups"]["at"]), at(&media::JITTER_DUPS_AFTER));
    assert_eq!(s["repeated_pictures"]["count"], 10, "{s}");
    assert_eq!(
        when(&s["repeated_pictures"]["at"]),
        at(&media::JITTER_REPEATS)
    );
    assert_eq!(s["keyframes"], 10);
    // The jitter: 0.8 and 1.2 slots by turns, in the buckets from 2 s.
    let jitter = &r["buckets"][11];
    assert_eq!(jitter["from"], 2.2, "{jitter}");
    assert!((f(&jitter["min_ms"]) - 26.667).abs() < ms, "{jitter}");
    assert!((f(&jitter["max_ms"]) - 40.0).abs() < ms, "{jitter}");
    let steady = &r["buckets"][0];
    assert!((f(&steady["min_ms"]) - 33.333).abs() < ms, "{steady}");
    assert!((f(&steady["max_ms"]) - 33.333).abs() < ms, "{steady}");
    // The bucket holding the first gap: 4.8 s to 5 s.
    assert_eq!(r["buckets"][24]["missing"], 3, "{}", r["buckets"][24]);
    assert!(f(&s["mbps"]) > 0.0);
    assert_eq!(r["warnings"], json!([]));
}

#[test]
fn timing_finds_jitter_gaps_dups_and_repeats() {
    let dir = TempDir::new("jitter");
    let file = media::write_jitter_dups(&dir.0).unwrap();
    finds_what_jitter_dups_plants(&dir.tools(), &file, 0.02);
}

#[test]
fn timing_finds_them_in_matroska_too() {
    // Milliseconds: the duplicates tie exactly, and each duration
    // rounds by up to a millisecond.
    let dir = TempDir::new("jitter-mkv");
    let mp4 = media::write_jitter_dups(&dir.0).unwrap();
    let mkv = media::remux_to_mkv(&mp4, &dir.0).unwrap();
    finds_what_jitter_dups_plants(&dir.tools(), &mkv, 1.0);
}

#[test]
fn a_constant_rate_is_constant_in_mp4_and_matroska() {
    let dir = TempDir::new("cfr");
    let mp4 = media::write(
        &Spec {
            name: "ntsc".into(),
            rate: FrameRate::FPS_29_97,
            frames: 90,
            ..Spec::default()
        },
        &dir.0,
    )
    .unwrap();
    let mkv = media::remux_to_mkv(&mp4, &dir.0).unwrap();
    for file in [mp4, mkv] {
        let r = analyze(
            &dir.tools(),
            json!({"file": file, "kind": "timing", "buckets": 3}),
        );
        let s = &r["summary"];
        assert_eq!(s["vfr"], false, "{file:?}: {s}");
        assert_eq!(s["nominal_fps"], 29.97, "{file:?}: {s}");
        assert_eq!(s["frames"], 90);
        assert_eq!(s["gaps"]["count"], 0);
        assert_eq!(s["dups"]["count"], 0);
        // Frame numbers count at the clip's rate.
        let r = analyze(
            &dir.tools(),
            json!({"file": file, "kind": "timing", "from": "30f"}),
        );
        assert_eq!(r["from"]["exact"], "1001/1000", "{file:?}");
        assert_eq!(r["summary"]["frames"], 60);
    }
}

#[test]
fn from_and_to_pick_the_stretch() {
    let dir = TempDir::new("stretch");
    let file = media::write_jitter_dups(&dir.0).unwrap();
    let tools = dir.tools();
    let r = analyze(
        &tools,
        json!({"file": file, "kind": "timing", "from": "2", "to": [4, 1], "buckets": 4}),
    );
    assert_eq!(r["from"]["seconds"], 2.0);
    assert_eq!(r["to"]["seconds"], 4.0);
    assert_eq!(r["bucket"], 0.5);
    let b = r["buckets"].as_array().unwrap();
    assert_eq!(b.len(), 4);
    assert_eq!(b[0]["from"], 2.0);
    assert_eq!(b[3]["from"], 3.5);
    // Slots 61 to 119, with slot 103 a repeat: slot 60 is shown early,
    // before 2 s.
    assert_eq!(r["summary"]["frames"], 59);
    assert_eq!(when(&r["summary"]["repeated_pictures"]["at"]), at(&[103]));
    // To past the end is the end.
    let r = analyze(
        &tools,
        json!({"file": file, "kind": "timing", "from": "2", "to": "99"}),
    );
    assert!((f(&r["to"]["seconds"]) - 10.0).abs() < 0.05, "{r}");
    // A frame number needs a constant rate, which this clip hasn't.
    let e = call(
        &tools,
        json!({"file": file, "kind": "timing", "from": "60f"}),
        Duration::from_secs(50),
    )
    .unwrap_err();
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::BAD_ARGUMENT, Some("from"))
    );
}

#[test]
fn the_largest_result_fits() {
    let dir = TempDir::new("size");
    let file = media::write_jitter_dups(&dir.0).unwrap();
    let r = analyze(
        &dir.tools(),
        json!({"file": file, "kind": "timing", "buckets": 200}),
    );
    let n = r.to_string().chars().count();
    assert!(n < RESULT_CHARS, "{n}");
    // About 120 bytes a bucket (a1-plan section 6.3).
    assert!(n < 200 * 130 + 2_000, "{n}");
}

#[test]
fn motion_finds_a_cut_and_nothing_else() {
    let dir = TempDir::new("motion");
    let file = media::write(
        &Spec {
            name: "cut".into(),
            frames: 60,
            cut_away: vec![30],
            ..Spec::default()
        },
        &dir.0,
    )
    .unwrap();
    let r = analyze(
        &dir.tools(),
        json!({"file": file, "kind": "motion", "buckets": 4}),
    );
    let s = &r["summary"];
    assert_eq!(s["frames"], 60, "{s}");
    // Into the other scene at frame 30, and out of it at 31.
    assert_eq!(s["cuts"]["count"], 2, "{s}");
    assert_eq!(when(&s["cuts"]["at"]), at(&[30, 31]));
    assert_eq!(s["cuts"]["at"][0]["exact"], "1", "{s}");
    assert!(f(&s["max"]) > 50.0, "{s}");
    assert!([1.0, 1.033].contains(&ms(&s["max_at"])), "{s}");
    let b = r["buckets"].as_array().unwrap();
    assert_eq!(b[2]["cuts"], 2);
    assert!(f(&b[0]["max"]) < 12.0, "{}", b[0]);
    assert_eq!(b[0]["frames"], 15);
    assert!(s["decode"]["path"].is_string(), "{s}");
}

#[test]
fn audio_measures_each_section() {
    let dir = TempDir::new("levels");
    let file = media::write(&media::levels(), &dir.0).unwrap();
    // Buckets of half a second.
    let r = analyze(
        &dir.tools(),
        json!({"file": file, "kind": "audio", "buckets": 6}),
    );
    let (s, b) = (&r["summary"], r["buckets"].as_array().unwrap());
    assert_eq!(s["rate"], 48_000);
    assert_eq!(s["channels"], 2);
    assert_eq!(r["stream"], 1);
    let bucket = |t: f64| &b[(t / 0.5) as usize];
    // The left channel's -6 dBFS, not the right's -12. AAC's coding
    // lifts a tone's peaks by up to a dB (FFmpeg's astats reads the same
    // from these files); its RMS stays within a few tenths.
    for t in [LEVELS_LOUD.0 + 0.25, LEVELS_LOUD.0 + 0.75] {
        let loud = bucket(t);
        assert!((-6.3..-5.0).contains(&f(&loud["peak_db"])), "{loud}");
        assert!((f(&loud["rms_db"]) + 9.03).abs() < 0.3, "{loud}");
        assert_eq!(loud["clipped"], 0);
    }
    // Silence, but for the loud tone's tail and AAC's pre-echo of the
    // clipped one, down at about -36 and -62 dBFS.
    for t in [LEVELS_SILENT.0 + 0.25, LEVELS_SILENT.0 + 0.75] {
        let silent = bucket(t);
        assert!(f(&silent["rms_db"]) < -60.0, "{silent}");
    }
    // Clipped twice over: AAC ripples the flat tops, below and past full
    // scale, so that only some samples still count as clipped, but the
    // peaks stay at full scale.
    let clipped = bucket(LEVELS_CLIPPED.0);
    assert!(f(&clipped["clipped"]) > 0.0, "{clipped}");
    assert!(f(&clipped["peak_db"]) > -0.5, "{clipped}");
    assert!(f(&bucket(LEVELS_CLIPPED.0 + 0.25)["peak_db"]) > -1.0);
    let quiet = bucket(LEVELS_QUIET.0);
    assert!((f(&quiet["peak_db"]) + 20.0).abs() < 1.0, "{quiet}");
    assert_eq!(quiet["clipped"], 0);
    // One silence, the section's, give or take an AAC frame's smear.
    assert_eq!(s["silences"]["count"], 1, "{s}");
    let range = &s["silences"]["at"][0];
    assert!((ms(&range[0]) - LEVELS_SILENT.0).abs() < 0.05, "{range}");
    assert!((ms(&range[1]) - LEVELS_SILENT.1).abs() < 0.05, "{range}");
    assert_eq!(s["clipped"], clipped["clipped"]);
}

#[test]
fn a_call_short_of_time_returns_the_buckets_it_finished() {
    let dir = TempDir::new("short");
    let file = media::write(
        &Spec {
            name: "long".into(),
            width: 1024,
            height: 512,
            frames: 600,
            ..Spec::default()
        },
        &dir.0,
    )
    .unwrap();
    let tools = dir.tools();
    let time = ANALYZE_RESERVE + Duration::from_millis(1200);
    let started = Instant::now();
    let r = call(&tools, json!({"file": file, "kind": "motion"}), time).unwrap();
    assert!(started.elapsed() < time, "{:?}", started.elapsed());
    assert_eq!(r["complete"], false, "{r}");
    let done = r["buckets"].as_array().unwrap().len();
    assert!((1..50).contains(&done), "{done}");
    // next_from is where the next bucket starts, and a call from there
    // goes on.
    let next = &r["next_from"];
    assert!(
        (f(&next["seconds"]) - 0.4 * done as f64).abs() < 1e-6,
        "{next}"
    );
    let rest = analyze(
        &tools,
        json!({"file": file, "kind": "motion", "from": next["exact"], "buckets": 50 - done}),
    );
    assert_eq!(rest["from"], *next);
    let total = f(&r["summary"]["frames"]) + f(&rest["summary"]["frames"]);
    assert_eq!(total, 600.0);
}

#[test]
fn errors_name_their_argument() {
    let dir = TempDir::new("errors");
    let file = media::write(&Spec::default(), &dir.0).unwrap();
    let tools = dir.tools();
    let err = |args: Value| call(&tools, args, Duration::from_secs(50)).unwrap_err();
    let e = err(json!({"file": file, "kind": "audio"}));
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::NO_AUDIO, Some("file"))
    );
    let e = err(json!({"file": file, "kind": "timing", "stream": 3}));
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::BAD_ARGUMENT, Some("stream"))
    );
    assert_eq!(e.valid.as_deref(), Some("video streams: 0"));
    let e = err(json!({"file": file, "kind": "timing", "from": "5"}));
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::OUT_OF_RANGE, Some("from"))
    );
    let e = err(json!({"file": file, "kind": "timing", "from": "0.5", "to": "0.5"}));
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::BAD_ARGUMENT, Some("to"))
    );
    let e = err(json!({"file": file, "kind": "timing", "to": 0.5}));
    assert_eq!(e.code, codes::BAD_ARGUMENT, "{e:?}");
    let e = err(json!({"file": file, "kind": "speed"}));
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::BAD_ARGUMENT, Some("kind"))
    );
    std::fs::write(dir.0.join("bad.mp4"), b"not a video\n").unwrap();
    let e = err(json!({"file": dir.0.join("bad.mp4"), "kind": "timing"}));
    assert_eq!(e.argument.as_deref(), Some("file"), "{e:?}");
    assert!(!e.message.contains("Invalid data"), "{e:?}");
}

// ---- telemetry (M4.9, design 5.4) ----

/// The X5's rate, which synth's camera records are made at.
const RATE: FrameRate = FrameRate::FPS_29_97;

/// `records` appended to a small H.264 MP4 of `frames` frames at
/// [`RATE`], as `name`: a camera file whose picture is cheap.
fn camera_file(dir: &Path, name: &str, frames: u32, records: &Records) -> PathBuf {
    let picture = media::write(
        &Spec {
            name: format!("{name}-picture"),
            width: 128,
            height: 64,
            frames,
            rate: RATE,
            ..Spec::default()
        },
        dir,
    )
    .unwrap();
    let out = dir.join(name);
    insv::append_trailer(&picture, &out, records, None).unwrap();
    out
}

/// synth's X5 records for `frames` frames at [`RATE`], at rest.
fn x5_records(frames: u32) -> Records {
    Records::x5_like(&[], &x5_like_planted(), frames, RATE)
}

fn fps() -> f64 {
    let r = RATE.as_rational();
    r.num() as f64 / r.den() as f64
}

/// Each bucket's mean rate is `dps` within `tol`, and every bucket has
/// samples.
fn rates_hold(r: &Value, dps: f64, tol: f64) -> Result<(), String> {
    for b in r["buckets"].as_array().unwrap() {
        let mean = b["rate_dps"]["mean"]
            .as_f64()
            .ok_or_else(|| format!("no rate: {b}"))?;
        if (mean - dps).abs() > tol {
            return Err(format!("{mean} °/s, not {dps} ± {tol}: {b}"));
        }
    }
    Ok(())
}

#[test]
fn telemetry_buckets_follow_synths_turn() {
    let dir = TempDir::new("telemetry-turn");
    let frames = 90;
    let turn = Motion {
        fps: fps(),
        turns: vec![RigTurn {
            start_s: -5.0,
            end_s: 100.0,
            axis: glam::DVec3::Y,
            deg_per_s: 30.0,
        }],
    };
    let records = x5_records(frames).followed(&turn);
    let file = camera_file(&dir.0, "turn.insv", frames, &records);
    let tools = dir.tools();
    let r = analyze(
        &tools,
        json!({"file": file, "kind": "telemetry", "buckets": 6}),
    );
    assert_eq!(r["kind"], "telemetry");
    assert_eq!(r["buckets"].as_array().unwrap().len(), 6);
    rates_hold(&r, 30.0, 0.2).unwrap();
    let imu = &r["imu"];
    assert_eq!(imu["model"], "X5", "{imu}");
    assert_eq!(imu["clock"], "exposure", "{imu}");
    assert!((f(&imu["rate_hz"]) - 1000.0).abs() < 1.0, "{imu}");
    assert_eq!(imu["ranges_assumed"], false, "{imu}");
    // Turning throughout: no still span to take a bias from.
    assert_eq!(imu["bias_from"], "none", "{imu}");
    assert_eq!(r["events"], json!([]), "{r}");
    // At rest, 1 g and fully trusted.
    let b = &r["buckets"][0];
    assert!((f(&b["accel_g"]["min"]) - 1.0).abs() < 0.01, "{b}");
    assert!((f(&b["accel_g"]["max"]) - 1.0).abs() < 0.01, "{b}");

    // Control: the gyro's full scale written as 1000 °/s, half the
    // X5's, reads the turn at half its rate.
    let mut halved = records.clone();
    for field in &mut halved.metadata {
        if field.number == 65 {
            *field = Field::message(65, vec![Field::varint(1, 32), Field::varint(2, 1000)]);
        }
    }
    let file = camera_file(&dir.0, "halved.insv", frames, &halved);
    let r = analyze(
        &tools,
        json!({"file": file, "kind": "telemetry", "buckets": 6}),
    );
    must_fail("the gyro's scale wrong", rates_hold(&r, 30.0, 0.2));
}

/// [`Trajectory::toss`]'s IMU in `records`' items, as the X5's mount reads
/// it: each item's stamp placed on the trajectory at its clip time (the
/// item's time from field 24's first frame, less δ_cam's default), the
/// gyro and the accelerometer in counts at the X5's full scales (32 g,
/// 2000 °/s).
fn tossed(records: &mut Records, toss: &Trajectory) {
    let mount = Mount::new(X5_IMU.rig_from_body);
    let first_frame_s = 1.0;
    let count = |v: f64| (32768.0 + v).round().clamp(0.0, 65535.0) as u16;
    for item in &mut records.imu {
        let t = item.t_us as f64 / 1e6 - first_frame_s - X5_IMU.delta_cam_default_s;
        let w = mount.rig_to_body(toss.rate(t));
        let a = mount.rig_to_body(toss.specific_force(t));
        let dps = 32768.0 / 2000.0;
        let g = 32768.0 / 32.0;
        item.gyro = [w.x, w.y, w.z].map(|v| count(v.to_degrees() * dps));
        item.accel = [a.x, a.y, a.z].map(|v| count(v * g));
    }
}

/// The freefall events' spans, from and to in seconds.
fn freefalls(r: &Value, kind: &str) -> Vec<(f64, Option<f64>)> {
    r["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .map(|e| match e.get("from") {
            Some(from) => (f(&from["seconds"]), Some(f(&e["to"]["seconds"]))),
            None => (f(&e["at"]["seconds"]), None),
        })
        .collect()
}

/// One freefall a toss, each from 1.2 s to 1.8 s into its 5 s within
/// 20 ms.
fn one_a_toss(spans: &[(f64, Option<f64>)], tosses: usize) -> Result<(), String> {
    if spans.len() != tosses {
        return Err(format!(
            "{} spans for {tosses} tosses: {spans:?}",
            spans.len()
        ));
    }
    for (k, &(from, to)) in spans.iter().enumerate() {
        let at = 5.0 * k as f64;
        if (from - (at + 1.2)).abs() > 0.02 {
            return Err(format!("toss {k} falls from {from} s, not {}", at + 1.2));
        }
        match to {
            Some(to) if (to - (at + 1.8)).abs() <= 0.02 => {}
            _ => return Err(format!("toss {k} lands at {to:?} s, not {}", at + 1.8)),
        }
    }
    Ok(())
}

#[test]
fn telemetry_finds_a_toss() {
    let dir = TempDir::new("telemetry-toss");
    // Two tosses, a 5 s cycle each.
    let frames = 300;
    let toss = Trajectory::toss(10.0);
    let mut records = x5_records(frames);
    tossed(&mut records, &toss);
    let file = camera_file(&dir.0, "toss.insv", frames, &records);
    let r = analyze(&dir.tools(), json!({"file": file, "kind": "telemetry"}));
    let spans = freefalls(&r, "freefall");
    one_a_toss(&spans, 2).unwrap();
    // The throws and the catches: high g, two a toss.
    let high = freefalls(&r, "high_g");
    assert_eq!(high.len(), 4, "{}", r["events"]);
    let summary = &r["summary"];
    assert!((f(&summary["freefall_s"]) - 1.2).abs() < 0.05, "{summary}");
    assert!(
        (f(&summary["accel_g"]["max"]) - 4.0).abs() < 0.05,
        "{summary}"
    );
    // A freefall's bucket says so, and trusts gravity less.
    let n = r["buckets"].as_array().unwrap().len() as f64;
    let k = (1.5 / (10.0 / n)) as usize;
    let b = &r["buckets"][k];
    assert!(f(&b["freefall_s"]) > 0.0, "{b}");
    assert!(f(&b["accel_g"]["min"]) < 0.1, "{b}");
    assert!(f(&b["trusted"]) < f(&r["buckets"][0]["trusted"]), "{b}");

    // Control: the high-g events (the throws and the catches, |a| over
    // 1.5 g) are not one a toss at the falls' times, so a freefall list
    // that read the high-g spans (|a| under 0.5 g and over 1.5 g
    // swapped) would fail the check above. This checks the check, on the
    // other list; it does not run the classification with the thresholds
    // swapped.
    must_fail("the high-g spans as freefalls", one_a_toss(&high, 2));
}

/// A freefall that the span cuts is listed within the span: from the
/// span's first sample in it to its last, never from a time before the
/// span's start (which can be before the first frame, a negative clip
/// time look can't take). Control: the whole file lists the falls whole.
#[test]
fn telemetry_lists_a_cut_freefall_within_the_span() {
    let dir = TempDir::new("telemetry-cut");
    let frames = 300;
    let toss = Trajectory::toss(10.0);
    let mut records = x5_records(frames);
    tossed(&mut records, &toss);
    let file = camera_file(&dir.0, "toss.insv", frames, &records);
    let tools = dir.tools();
    let r = analyze(
        &tools,
        json!({"file": file, "kind": "telemetry", "from": "1.5", "to": "6.5"}),
    );
    let spans = freefalls(&r, "freefall");
    assert_eq!(spans.len(), 2, "{}", r["events"]);
    let (from, to) = (spans[0].0, spans[0].1.unwrap());
    assert!((1.5..1.52).contains(&from), "the first fall from {from} s");
    assert!((to - 1.8).abs() < 0.02, "the first fall to {to} s");
    let (from, to) = (spans[1].0, spans[1].1.unwrap());
    assert!((from - 6.2).abs() < 0.02, "the second fall from {from} s");
    assert!((6.48..6.5).contains(&to), "the second fall to {to} s");

    // Control: over the whole file the first fall starts before 1.5 s.
    let whole = analyze(&tools, json!({"file": file, "kind": "telemetry"}));
    let first = freefalls(&whole, "freefall")[0].0;
    must_fail("the whole file's first fall within 1.5 s", first >= 1.5);
}

#[test]
fn telemetry_of_a_file_without_imu_is_no_imu() {
    let dir = TempDir::new("telemetry-no-imu");
    let tools = dir.tools();
    let frames = 10;
    let mut records = x5_records(frames);
    let with = camera_file(&dir.0, "with.insv", frames, &records);
    records.imu.clear();
    let without = camera_file(&dir.0, "without.insv", frames, &records);
    let plain = media::write(
        &Spec {
            name: "plain".into(),
            width: 128,
            height: 64,
            frames,
            rate: RATE,
            ..Spec::default()
        },
        &dir.0,
    )
    .unwrap();
    for (file, words) in [
        (&without, "no IMU in the file"),
        (&plain, "has no Insta360 trailer"),
    ] {
        let e = call(
            &tools,
            json!({"file": file, "kind": "telemetry"}),
            Duration::from_secs(50),
        )
        .unwrap_err();
        assert_eq!(e.code, codes::NO_IMU, "{e:?}");
        assert_eq!(e.argument.as_deref(), Some("file"), "{e:?}");
        assert!(e.message.contains(words), "{e:?}");
    }
    // Control: the same file with its IMU is measured.
    let r = call(
        &tools,
        json!({"file": with, "kind": "telemetry"}),
        Duration::from_secs(50),
    );
    assert!(r.is_ok(), "{r:?}");
}

#[test]
fn telemetry_lists_at_most_listed_events_and_its_bytes() {
    let dir = TempDir::new("telemetry-knocks");
    // 3 s at rest, with a knock of 3 g every 100 ms: 30 high-g events.
    let frames = 90;
    let mut records = x5_records(frames);
    let first_us = 1_000_000;
    let mut knocked = std::collections::BTreeSet::new();
    for item in &mut records.imu {
        let Some(since) = item.t_us.checked_sub(first_us) else {
            continue;
        };
        if since < 2_950_000 && since % 100_000 < 3_000 {
            item.accel[0] = 32768 - 3 * 1024;
            knocked.insert(since / 100_000);
        }
    }
    let knocks = knocked.len();
    assert!(knocks > LISTED, "{knocks}");
    let file = camera_file(&dir.0, "knocks.insv", frames, &records);
    let r = analyze(
        &dir.tools(),
        json!({"file": file, "kind": "telemetry", "buckets": 200}),
    );
    let events = r["events"].as_array().unwrap();
    assert_eq!(events.len(), LISTED, "{r}");
    let total = r["summary"]["event_count"].as_u64().unwrap() as usize;
    // The last knock may fall past the video's end.
    assert!(
        (knocks - 1..=knocks).contains(&total),
        "{total} of {knocks}"
    );
    assert!(events.iter().all(|e| e["kind"] == "high_g"), "{r}");
    let times: Vec<f64> = events.iter().map(|e| f(&e["at"]["seconds"])).collect();
    assert!(times.windows(2).all(|w| w[0] < w[1]), "{times:?}");
    // The bytes: of the result at the most buckets, and of the list.
    let all = r.to_string().len();
    let list = r["events"].to_string().len();
    println!("telemetry: {all} bytes at 200 buckets; the events {list} bytes for {LISTED}");
    assert!(all < RESULT_CHARS, "{all}");
    assert!(all < 200 * 260 + 6_000, "{all}");
    assert!(list < LISTED * 100, "{list}");
}

/// Tier 2c: take 18's three tosses are found.
#[test]
#[ignore = "tier2c: M4.9: needs take 18 (three tosses), not yet recorded"]
fn telemetry_on_take_018() {
    todo!()
}
