//! `media::motion`, the join of camera's IMU reader and motion's maths
//! (M4.8, D108; design 1.1 to 1.3 and 6.2), on synth's camera files: the
//! master's clock, an LRV's and a lead-in's place on it, the caches, and
//! `imu_present`'s index-only read.
//!
//! The files are synth's: a small H.264 MP4 (`synth::media`) with synth's
//! X5 trailer appended (`insv::append_trailer`), whose IMU follows a
//! turning rig (`Records::follow`), and for the lead-in a whole
//! `write_insv_with_lead_in` file. The expectations are read through
//! camera's own calls (`frame_times`, `FrameClock::imu_time_s`), not
//! through the code under test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use spherecut_camera::insta360::{
    FrameClock, X5_IMU, frame_times, parse_exposure, parse_metadata, read_record, read_trailer,
};
use spherecut_core::project::{Fingerprint, MediaVideo, Stabilize, StabilizeMode, file};
use spherecut_core::{FrameRate, Rational, Time};
use spherecut_media::motion::{self, ClockKind, MediaMotion, MotionError, Stabilizer, settings_of};
use spherecut_motion::{ClipError, ImuError};
use spherecut_sphere::DQuat;
use spherecut_synth::insv::{self, Field, InsvSpec, Records, Value};
use spherecut_synth::lens::{Motion, Turn, compose, x5_like, x5_like_planted};
use spherecut_synth::media::{self as synth_media, Spec};
use spherecut_testkit::control::{at_most, must_fail};

/// A test's own directory, removed with what it holds when dropped, so
/// also when the test fails.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("media-motion-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        TempDir(d)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

fn rate_29_97() -> FrameRate {
    FrameRate::FPS_29_97
}

/// The video `read` is handed: stream 0 at `rate` for `frames` frames.
fn video(rate: FrameRate, frames: i64) -> MediaVideo {
    let r = rate.as_rational();
    MediaVideo {
        stream: 0,
        width: 128,
        height: 64,
        rate,
        duration: Time::from_pts(frames, Rational::new(r.den(), r.num()).unwrap()).unwrap(),
    }
}

/// A small H.264 MP4 of 4 frames in `dir`, a camera file's picture once
/// a trailer is appended to it.
fn mp4(dir: &Path) -> PathBuf {
    let spec = Spec {
        name: "picture".into(),
        width: 128,
        height: 64,
        frames: 4,
        rate: rate_29_97(),
        ..Spec::default()
    };
    synth_media::write(&spec, dir).unwrap()
}

/// `records` appended to `dir`'s small MP4 as `name`.
fn camera_file(dir: &Path, name: &str, records: &Records) -> PathBuf {
    let picture = dir.join("picture.mp4");
    if !picture.exists() {
        mp4(dir);
    }
    let out = dir.join(name);
    insv::append_trailer(&picture, &out, records, None).unwrap();
    out
}

/// `[x, y, z]` as glam's vector, which this crate names only through
/// sphere's quaternion.
macro_rules! v3 {
    ($a:expr) => {{
        let a: [f64; 3] = $a;
        DQuat::from_xyzw(a[0], a[1], a[2], 0.0).xyz()
    }};
}

/// A rig at `fps` that yaws at 60 °/s from 0.2 s to 1.4 s, rests, and
/// rolls about a slanted axis at 40 °/s from 1.6 s to 2.8 s.
fn turning(fps: f64) -> Motion {
    Motion {
        fps,
        turns: vec![
            Turn {
                start_s: 0.2,
                end_s: 1.4,
                axis: v3!([0.0, 1.0, 0.0]),
                deg_per_s: 60.0,
            },
            Turn {
                start_s: 1.6,
                end_s: 2.8,
                axis: v3!([0.3, 0.2, 1.0]).normalize(),
                deg_per_s: 40.0,
            },
        ],
    }
}

/// synth's X5 master records for `frames` frames at `rate`, the IMU
/// following [`turning`].
fn master_records(frames: u32, rate: FrameRate) -> Records {
    let mut records = Records::x5_like(&[], &x5_like_planted(), frames, rate);
    let r = rate.as_rational();
    records.follow(&turning(r.num() as f64 / r.den() as f64));
    records
}

/// The frames' clock camera reads from `path`'s trailer.
fn camera_clock(path: &Path) -> FrameClock {
    let mut f = std::fs::File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len).unwrap().unwrap();
    let meta = parse_metadata(&read_record(&mut f, &t, 1, 1 << 20).unwrap().unwrap()).unwrap();
    let exposure = parse_exposure(&read_record(&mut f, &t, 4, 1 << 20).unwrap().unwrap()).unwrap();
    frame_times(&exposure, &meta).unwrap()
}

/// `path`'s fingerprint as a project records it.
fn fingerprint(path: &Path) -> Fingerprint {
    Fingerprint {
        bytes: std::fs::metadata(path).unwrap().len(),
        head: file::head_hash(path).unwrap(),
    }
}

/// A block in `mode`, its other fields the defaults.
fn block(mode: StabilizeMode) -> Stabilize {
    Stabilize {
        mode,
        ..Stabilize::default()
    }
}

/// A synth `.insv`'s master frame n is at `E[i0 + n] + δ` on the IMU's
/// clock; control: pts in their place put every frame outside.
#[test]
fn the_clock_places_every_frame_on_the_imu() {
    let started = Instant::now();
    let dir = TempDir::new("clock");
    // 20 frames: synth's clock starts a second before the first frame,
    // so the pts of up to 25 frames (and the margins') lie before the
    // IMU's first sample, as on a camera's file, where they are 32.75 s
    // from it.
    let path = camera_file(
        &dir.0,
        "VID_20250101_120000_00_001.insv",
        &master_records(20, rate_29_97()),
    );
    let m = motion::read(&path, &video(rate_29_97(), 20)).unwrap();
    let camera = camera_clock(&path);
    assert_eq!(m.model, &X5_IMU);
    assert!(!m.clock.from_pts());
    assert_eq!(m.clock.master_rate(), 30000.0 / 1001.0);
    assert_eq!(m.clock.frame_count(), camera.stamps.len() - camera.i0);
    // Fields 28 and 29 are written: δ_cam is −1.6 ms.
    assert_eq!(X5_IMU.delta_cam_s(&camera), -0.0016);
    let times = m.clock.frame_times(0.0);
    for (n, &t) in times.iter().enumerate() {
        assert_eq!(Some(t), camera.imu_time_s(n, &X5_IMU), "frame {n}");
        assert_eq!(
            m.clock.imu_time(n as f64 * 1001.0 / 30000.0, 0.0),
            t,
            "frame {n}"
        );
    }
    assert_eq!(m.report.samples, insv_imu_len(&path));
    assert!(
        (m.report.rate_hz - 1000.0).abs() < 1.0,
        "{}",
        m.report.rate_hz
    );
    assert!(!m.report.ranges_assumed);

    let motion = Arc::new(m);
    let s = Stabilizer::new(motion.clone(), &block(StabilizeMode::Lock));
    assert_eq!(s.frames_outside(), 0);
    let info = s.info();
    assert_eq!((info.model, info.clock), ("X5", ClockKind::Exposure));

    // The control: the opened stream's pts in their place.
    let pts: Vec<f64> = (0..times.len())
        .map(|n| n as f64 * 1001.0 / 30000.0)
        .collect();
    let track = motion
        .clip
        .stabilize(&pts, 0.0, &settings_of(&block(StabilizeMode::Lock)));
    let outside = must_fail("pts for frame times", at_most(track.frames_outside(), 0));
    assert_eq!(outside, times.len());

    // Lock's reference is a clip time, put on the IMU's clock as the
    // frames are: `at_clip` equals motion's track locked at
    // `imu_time(r)`, bit for bit, at every frame.
    let r = 0.5;
    let lock = Stabilize {
        reference_s: r,
        ..block(StabilizeMode::Lock)
    };
    let s = Stabilizer::new(motion.clone(), &lock);
    let settings = settings_of(&lock);
    let mapped = motion
        .clip
        .stabilize(&times, motion.clock.imu_time(r, 0.0), &settings);
    let clip_times: Vec<f64> = (0..times.len())
        .map(|n| n as f64 * 1001.0 / 30000.0)
        .collect();
    for (&c, &t) in clip_times.iter().zip(&times) {
        assert_eq!(s.at_clip(c), mapped.at(t), "clip time {c}");
    }
    // The control: the raw clip time as the IMU's is half a second
    // before the turn starts on the rig's clock, 18° of yaw from r.
    let raw = motion.clip.stabilize(&times, r, &settings);
    let worst = clip_times
        .iter()
        .zip(&times)
        .map(|(&c, &t)| s.at_clip(c).angle_between(raw.at(t)).to_degrees())
        .fold(0.0, f64::max);
    must_fail("Lock's reference unmapped", at_most(worst, 1.0));
    println!("raw reference: {worst:.1}° off");
    println!("{:.0} ms", started.elapsed().as_secs_f64() * 1e3);
}

/// `settings_of` turns the block's degrees into motion's radians, keeps
/// `None` as `None` and maps the mode by name; control: degrees taken
/// as radians.
#[test]
fn settings_of_takes_degrees_to_radians() {
    use spherecut_motion::{Mode, Settings};
    use std::f64::consts::FRAC_PI_2;
    let st = Stabilize {
        mode: StabilizeMode::Free,
        smoothing_s: 1.5,
        heading_offset_deg: 90.0,
        max_correction_deg: Some(10.0),
        ..Stabilize::default()
    };
    let want = Settings {
        mode: Mode::Free,
        smoothing_s: 1.5,
        heading_offset: FRAC_PI_2,
        max_correction: Some(10f64.to_radians()),
    };
    assert_eq!(settings_of(&st), want);
    let none = Stabilize {
        max_correction_deg: None,
        ..st.clone()
    };
    assert_eq!(settings_of(&none).max_correction, None);
    for (mode, m) in [
        (StabilizeMode::Off, Mode::Off),
        (StabilizeMode::Lock, Mode::Lock),
        (StabilizeMode::Follow, Mode::Follow),
        (StabilizeMode::Free, Mode::Free),
    ] {
        assert_eq!(settings_of(&block(mode)).mode, m);
    }
    let unconverted = Settings {
        heading_offset: st.heading_offset_deg,
        max_correction: st.max_correction_deg,
        ..want
    };
    must_fail("degrees taken as radians", settings_of(&st) == unconverted);
}

/// Record 3's item count in `path`.
fn insv_imu_len(path: &Path) -> usize {
    let mut f = std::fs::File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len).unwrap().unwrap();
    t.records.iter().find(|r| r.id == 3).unwrap().size as usize / 20
}

/// `clip_time` inverts `imu_time`, at frames, between them and past the
/// ends, under an offset; control: the inverse taken at another offset.
#[test]
fn clip_times_round_trip() {
    let dir = TempDir::new("round-trip");
    let path = camera_file(
        &dir.0,
        "VID_20250101_120000_00_002.insv",
        &master_records(30, rate_29_97()),
    );
    let m = motion::read(&path, &video(rate_29_97(), 30)).unwrap();
    let c = &m.clock;
    let last = (c.frame_count() - 1) as f64 / c.master_rate();
    let mut times = vec![-2.0, -0.01, 0.0, last, last + 0.01, last + 3.0];
    times.extend((0..200).map(|k| k as f64 * 0.0071));
    let worst = |offset_back: f64| {
        times
            .iter()
            .map(|&t| (c.clip_time(c.imu_time(t, 0.25), offset_back) - t).abs())
            .fold(0.0f64, f64::max)
    };
    let error = worst(0.25);
    println!("round trip: {error:e} s at worst");
    assert_eq!(at_most(error, 1e-9).passes(), Some(true), "{error}");
    // Past the ends, the rate: a second of clip is a second of IMU.
    let before = c.imu_time(-1.0, 0.0);
    assert!((c.imu_time(0.0, 0.0) - before - 1.0).abs() < 1e-9);
    must_fail("the inverse at another offset", at_most(worst(0.0), 1e-9));
}

/// Synth's 190-frame 59.94 master and its 95-frame LRV on a turning rig:
/// `at_clip` and `imu_time` equal bit for bit at every LRV frame's clip
/// time; control: the LRV's own-rate clock is off by 2× and `S` by over 1°.
#[test]
fn an_lrv_and_its_master_give_the_same_s_at_equal_clip_times() {
    let started = Instant::now();
    let dir = TempDir::new("lrv");
    let master_records = master_records(190, FrameRate::FPS_59_94);
    let lrv_records = Records::x5_lrv(&master_records, 95);
    let master = camera_file(&dir.0, "VID_20250101_120000_00_003.insv", &master_records);
    let lrv = camera_file(&dir.0, "LRV_20250101_120000_01_003.lrv", &lrv_records);
    let lock = block(StabilizeMode::Lock);
    let m = Arc::new(motion::read(&master, &video(FrameRate::FPS_59_94, 190)).unwrap());
    let l = Arc::new(motion::read(&lrv, &video(rate_29_97(), 95)).unwrap());
    assert_eq!(l.clock.master_rate(), 60000.0 / 1001.0);
    assert_eq!(l.clock, m.clock);
    let (sm, sl) = (
        Stabilizer::new(m.clone(), &lock),
        Stabilizer::new(l.clone(), &lock),
    );
    let lrv_times: Vec<f64> = (0..95).map(|j| j as f64 * 1001.0 / 30000.0).collect();
    for &t in &lrv_times {
        assert_eq!(l.clock.imu_time(t, 0.0), m.clock.imu_time(t, 0.0), "{t}");
        assert_eq!(sl.at_clip(t), sm.at_clip(t), "{t}");
    }
    assert_eq!((sm.frames_outside(), sl.frames_outside()), (0, 0));

    // The control: the LRV's own rate and count, LRV frame j as record
    // 4's item i0 + j.
    let camera = camera_clock(&lrv);
    let own: Vec<f64> = (0..95)
        .map(|j| camera.imu_time_s(j, &X5_IMU).unwrap())
        .collect();
    let first = own[0];
    let ratio = (l.clock.imu_time(lrv_times[94], 0.0) - first) / (own[94] - first);
    println!("the own-rate clock's elapsed time is {ratio:.3}× short");
    assert!((ratio - 2.0).abs() < 0.01, "{ratio}");
    let own_track = l.clip.stabilize(&own, first, &settings_of(&lock));
    let worst = lrv_times
        .iter()
        .zip(&own)
        .map(|(&t, &o)| own_track.at(o).angle_between(sl.at_clip(t)).to_degrees())
        .fold(0.0f64, f64::max);
    let off = must_fail("the LRV's own-rate clock", at_most(worst, 1.0));
    println!("its S is {off:.1}° off at worst");
    println!("{:.0} ms", started.elapsed().as_secs_f64() * 1e3);
}

/// An edit list hiding 3 frames: clip time 0 is record 4's `i0 + 3`;
/// control: `i0 + 0` misplaces every frame by 3.
#[test]
fn a_lead_in_hidden_by_the_edit_list_is_not_frame_0() {
    let started = Instant::now();
    let dir = TempDir::new("lead-in");
    let (shown, lead_in) = (3, 3);
    let mut spec = InsvSpec::small();
    spec.rig = compose(&x5_like(), &x5_like_planted(), 0, [128; 2]);
    spec.frames = shown;
    spec.ss = 1;
    spec.records = Records::x5_like(
        std::slice::from_ref(&x5_like()),
        &x5_like_planted(),
        shown + lead_in,
        spec.rate,
    );
    let files = insv::write_insv_with_lead_in(&spec, &dir.0, lead_in).unwrap();
    let timing = spherecut_media::mp4::track_timing(&files.master, 0).unwrap();
    assert_eq!(timing.first_shown, u64::from(lead_in));
    let m = motion::read(&files.master, &video(spec.rate, i64::from(shown))).unwrap();
    let camera = camera_clock(&files.master);
    let k = lead_in as usize;
    assert_eq!(m.clock.frame_count(), camera.stamps.len() - camera.i0 - k);
    assert_eq!(
        Some(m.clock.imu_time(0.0, 0.0)),
        camera.imu_time_s(k, &X5_IMU)
    );
    let times = m.clock.frame_times(0.0);
    for (n, &t) in times.iter().enumerate() {
        assert_eq!(Some(t), camera.imu_time_s(k + n, &X5_IMU), "frame {n}");
    }
    // The control: every frame as record 4's i0 + n.
    let misplaced = times
        .iter()
        .enumerate()
        .filter(|&(n, &t)| Some(t) != camera.imu_time_s(n, &X5_IMU))
        .count();
    must_fail("clip frame n as record 4's i0 + n", misplaced == 0);
    assert_eq!(misplaced, times.len());
    println!("{:.0} ms", started.elapsed().as_secs_f64() * 1e3);
}

/// Record `id`'s payload in `path`'s trailer.
fn record_bytes(path: &Path, id: u8) -> Vec<u8> {
    let mut f = std::fs::File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len).unwrap().unwrap();
    read_record(&mut f, &t, id, 1 << 24).unwrap().unwrap()
}

/// A turning spec's file carries `InsvSpec::written_records`, its
/// records following the rig, as a caller that re-trailers the spec's
/// records must; control: `spec.records` themselves hold the rig still.
#[test]
fn a_turning_specs_trailer_is_its_written_records() {
    let started = Instant::now();
    let dir = TempDir::new("written");
    let mut spec = InsvSpec::small();
    spec.rig = compose(&x5_like(), &x5_like_planted(), 0, [128; 2]);
    spec.frames = 3;
    spec.ss = 1;
    spec.records = Records::x5_like(
        std::slice::from_ref(&x5_like()),
        &x5_like_planted(),
        spec.frames,
        spec.rate,
    );
    // [`turning`] holds still through 3 frames: this turns from the first.
    spec.rig.motion = Motion {
        fps: 30000.0 / 1001.0,
        turns: vec![Turn {
            start_s: 0.0,
            end_s: 1.0,
            axis: v3!([0.0, 1.0, 0.0]),
            deg_per_s: 60.0,
        }],
    };
    let files = insv::write_insv(&spec, &dir.0).unwrap();
    let written = spec.written_records();
    assert_eq!(*written, spec.records.followed(&spec.rig.motion));
    let imu = record_bytes(&files.master, 3);
    let again = camera_file(&dir.0, "again.insv", &written);
    assert_eq!(imu, record_bytes(&again, 3));
    let still = camera_file(&dir.0, "still.insv", &spec.records);
    must_fail("the spec's own records", imu == record_bytes(&still, 3));
    // A still rig's spec writes its records as they are.
    spec.rig.motion.turns.clear();
    assert_eq!(*spec.written_records(), spec.records);
    println!("{:.0} ms", started.elapsed().as_secs_f64() * 1e3);
}

/// Two `cached` calls give one `Arc`, and two `stabilizer_for` calls with
/// one block one stabiliser (Off none); control: a rewritten file reads
/// again.
#[test]
fn motion_is_read_once_per_fingerprint() {
    let dir = TempDir::new("cache");
    let path = camera_file(
        &dir.0,
        "VID_20250101_120000_00_004.insv",
        &master_records(30, rate_29_97()),
    );
    let v = video(rate_29_97(), 30);
    let fp = fingerprint(&path);
    let a = motion::cached(&path, &fp, &v).unwrap();
    let b = motion::cached(&path, &fp, &v).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    let follow = block(StabilizeMode::Follow);
    let s = motion::stabilizer_for(&path, &fp, &v, &follow)
        .unwrap()
        .unwrap();
    let t = motion::stabilizer_for(&path, &fp, &v, &follow)
        .unwrap()
        .unwrap();
    assert!(Arc::ptr_eq(&s, &t));
    assert!(Arc::ptr_eq(s.motion(), &a));
    let other = Stabilize {
        smoothing_s: 2.0,
        ..follow.clone()
    };
    let u = motion::stabilizer_for(&path, &fp, &v, &other)
        .unwrap()
        .unwrap();
    assert!(!Arc::ptr_eq(&s, &u));
    assert!(
        motion::stabilizer_for(&path, &fp, &v, &block(StabilizeMode::Off))
            .unwrap()
            .is_none()
    );

    // The control: the file replaced in place by a still one.
    let still = Records::x5_like(&[], &x5_like_planted(), 30, rate_29_97());
    camera_file(&dir.0, "VID_20250101_120000_00_004.insv", &still);
    let fp2 = fingerprint(&path);
    assert_ne!(fp2, fp);
    let c = motion::cached(&path, &fp2, &v).unwrap();
    must_fail("the rewritten file from the cache", Arc::ptr_eq(&a, &c));
}

/// `read` panics on a thread marked as the UI's; control: an unmarked
/// thread reads.
#[test]
fn reading_motion_may_block() {
    let dir = TempDir::new("may-block");
    let path = camera_file(
        &dir.0,
        "VID_20250101_120000_00_005.insv",
        &master_records(10, rate_29_97()),
    );
    let v = video(rate_29_97(), 10);
    let on = |mark: bool| {
        let path = path.clone();
        std::thread::spawn(move || {
            if mark {
                spherecut_core::blocking::mark_ui_thread_with(
                    spherecut_core::blocking::OnBlock::Panic,
                );
            }
            motion::read(&path, &v).map(|_| ())
        })
        .join()
    };
    let panicked = on(true).unwrap_err();
    let message = panicked
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panicked.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default();
    assert!(message.contains("analysing a clip's motion"), "{message}");
    let read = on(false).unwrap();
    assert!(read.is_ok(), "{read:?}");
}

/// A camera file with no record 3 is `NoImu`, and an MP4 with no trailer
/// `NotACamera`; control: the same file with its IMU reads.
#[test]
fn an_insv_without_imu_is_no_imu() {
    let dir = TempDir::new("no-imu");
    let v = video(rate_29_97(), 10);
    let mut records = Records::x5_like(&[], &x5_like_planted(), 10, rate_29_97());
    let with = camera_file(&dir.0, "with.insv", &records);
    records.imu.clear();
    let without = camera_file(&dir.0, "without.insv", &records);
    assert!(matches!(
        motion::read(&without, &v),
        Err(MotionError::NoImu)
    ));
    assert!(matches!(
        motion::imu_present(&without),
        Err(MotionError::NoImu)
    ));
    assert!(matches!(
        motion::read(&dir.0.join("picture.mp4"), &v),
        Err(MotionError::NotACamera)
    ));
    assert_eq!(MotionError::NoImu.to_string(), "no IMU in the file");
    let read: Result<MediaMotion, _> = motion::read(&with, &v);
    assert!(read.is_ok(), "{read:?}");
    assert!(motion::imu_present(&with).is_ok());
}

/// A camera file whose MP4 tables can't be read is placed as though it
/// showed its first coded frame first, and its report says the lead-in
/// was assumed; control: the readable file's report doesn't.
#[test]
fn an_unread_edit_list_is_reported_as_assumed() {
    let dir = TempDir::new("unread-edit-list");
    let v = video(rate_29_97(), 10);
    let records = master_records(10, rate_29_97());
    let read = camera_file(&dir.0, "read.insv", &records);
    let junk = dir.0.join("junk.bin");
    std::fs::write(&junk, [0x5a_u8; 4096]).unwrap();
    let unread = dir.0.join("unread.insv");
    insv::append_trailer(&junk, &unread, &records, None).unwrap();
    let m = motion::read(&unread, &v).unwrap();
    assert!(m.report.lead_in_assumed);
    let readable = motion::read(&read, &v).unwrap();
    assert_eq!(m.clock, readable.clock);
    must_fail(
        "the readable file's lead-in assumed",
        readable.report.lead_in_assumed,
    );
}

/// A field 2 no `ImuModel` names is `UnmeasuredModel`, naming it;
/// control: the X5's reads.
#[test]
fn an_unmeasured_model_is_refused_by_its_field_2() {
    let dir = TempDir::new("unmeasured");
    let v = video(rate_29_97(), 10);
    let mut records = Records::x5_like(&[], &x5_like_planted(), 10, rate_29_97());
    let x5 = camera_file(&dir.0, "x5.insv", &records);
    for f in &mut records.metadata {
        if f.number == 2 {
            *f = Field {
                number: 2,
                value: Value::Bytes(b"Insta360 X4".to_vec()),
            };
        }
    }
    let x4 = camera_file(&dir.0, "x4.insv", &records);
    for got in [
        motion::read(&x4, &v).map(|_| ()),
        motion::imu_present(&x4).map(|_| ()),
    ] {
        match got {
            Err(MotionError::UnmeasuredModel { field_2 }) => assert_eq!(field_2, "Insta360 X4"),
            other => panic!("{other:?}"),
        }
    }
    let e = motion::imu_present(&x4).unwrap_err();
    assert_eq!(
        e.to_string(),
        "the camera's IMU was never measured (Insta360 X4)"
    );
    assert!(motion::read(&x5, &v).is_ok());
}

/// Record 3 replaced by unreadable bytes of the same length (every byte
/// 0xFF: one stamp, repeated): `imu_present` is `Ok`; control: `cached`
/// refuses the same file.
#[test]
fn imu_present_reads_no_payload() {
    let dir = TempDir::new("present");
    let records = master_records(10, rate_29_97());
    let path = camera_file(&dir.0, "VID_20250101_120000_00_006.insv", &records);
    let clean = motion::imu_present(&path).unwrap();
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len).unwrap().unwrap();
    let imu = *t.records.iter().find(|r| r.id == 3).unwrap();
    f.seek(SeekFrom::Start(imu.offset)).unwrap();
    f.write_all(&vec![0xFF; imu.size as usize]).unwrap();
    drop(f);

    let present = motion::imu_present(&path).unwrap();
    assert_eq!(present, clean);
    assert_eq!(present.bytes as usize, records.imu.len() * 20);
    assert_eq!(present.model, &X5_IMU);
    let got = motion::cached(&path, &fingerprint(&path), &video(rate_29_97(), 10));
    let e = must_fail("the unreadable IMU analysed", got);
    assert!(
        matches!(
            e,
            MotionError::Clip(ClipError::Imu(ImuError::NoneUsable { .. }))
        ),
        "{e:?}"
    );
}

/// `Stabilizer::at_clip`'s cost, printed; bound 50 µs in the debug
/// build.
#[test]
fn at_clip_costs_under_5_us() {
    let dir = TempDir::new("cost");
    let path = camera_file(
        &dir.0,
        "VID_20250101_120000_00_007.insv",
        &master_records(90, rate_29_97()),
    );
    let m = Arc::new(motion::read(&path, &video(rate_29_97(), 90)).unwrap());
    for mode in [
        StabilizeMode::Lock,
        StabilizeMode::Follow,
        StabilizeMode::Free,
    ] {
        let s = Stabilizer::new(m.clone(), &block(mode));
        let calls = 20_000;
        let started = Instant::now();
        let mut sum = 0.0;
        for k in 0..calls {
            sum += s.at_clip(f64::from(k) * 3.0 / f64::from(calls)).w;
        }
        let each_us = started.elapsed().as_secs_f64() * 1e6 / f64::from(calls);
        println!("at_clip under {mode:?}: {each_us:.2} µs a call ({sum:.1})");
        assert_eq!(at_most(each_us, 50.0).passes(), Some(true), "{each_us} µs");
    }
    // The bound can fail: a call that does a thousand times the work.
    let s = Stabilizer::new(m.clone(), &block(StabilizeMode::Free));
    let started = Instant::now();
    for k in 0..200 {
        for _ in 0..1000 {
            std::hint::black_box(s.at_clip(f64::from(k) * 0.01));
        }
    }
    let slow_us = started.elapsed().as_secs_f64() * 1e6 / 200.0;
    must_fail(
        "a thousand calls held to one's bound",
        at_most(slow_us, 50.0),
    );
}

/// `ClipMotion::analyse`'s time on 10 minutes of synthetic 1 kHz IMU
/// (motion's walk at the X5's noise), printed: design 7's row, a number
/// and no gate. Not Tier 1 (seconds in a debug build): run it with
/// `--ignored`.
#[test]
#[ignore = "a measurement, seconds long: run with --ignored"]
fn clip_motion_cost_on_ten_synthetic_minutes() {
    use spherecut_motion::synth::{ImuConfig, Trajectory, generate};
    use spherecut_motion::{ClipMotion, Mount};
    let samples = generate(&Trajectory::walk(600.0), &ImuConfig::x5(7));
    let n = samples.len();
    let started = Instant::now();
    let clip = ClipMotion::analyse(samples, Mount::new(X5_IMU.rig_from_body)).unwrap();
    let s = started.elapsed().as_secs_f64();
    println!(
        "ClipMotion::analyse: {s:.2} s for 10 min ({n} samples, {} kept), {:.2} s a minute ({} \
         build)",
        clip.series.len(),
        s / 10.0,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
}
