//! Tier 2c: `media::motion` on Pat's X5 takes (M4.8, design 6.2): the
//! level of take 008 through the joiner, every take and its LRV on the
//! IMU's clock, and the analysis's cost. Each needs `SPHERECUT_SAMPLES`
//! and the CPU only.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use spherecut_camera::insta360::{
    ImuForm, X5_IMU, parse_imu, parse_metadata, read_record, read_trailer,
};
use spherecut_core::project::{MediaVideo, Stabilize, StabilizeMode};
use spherecut_core::{FrameRate, Rational, Time};
use spherecut_media::motion::{self, MediaMotion, Stabilizer, settings_of};
use spherecut_motion::{ClipMotion, ImuSample, Mount};
use spherecut_sphere::DQuat;
use spherecut_testkit::control::{at_most, must_fail};
use spherecut_testkit::{samples, tier2};

/// `[x, y, z]` as glam's vector, which this crate names only through
/// sphere's quaternion.
macro_rules! v3 {
    ($a:expr) => {{
        let a: [f64; 3] = $a;
        DQuat::from_xyzw(a[0], a[1], a[2], 0.0).xyz()
    }};
}

/// A rate `(num, den)` as the project's.
fn rate((num, den): (u32, u32)) -> FrameRate {
    FrameRate::new(Rational::new(i64::from(num), i64::from(den)).unwrap()).unwrap()
}

/// The video `read` is handed for stream 0 of `path` at `rate`: its
/// frame count from the track's tables (used only by a pts clock).
fn video(path: &Path, rate: FrameRate) -> MediaVideo {
    let count = spherecut_media::mp4::track_timing(path, 0).unwrap().count;
    let r = rate.as_rational();
    let tb = Rational::new(r.den(), r.num()).unwrap();
    MediaVideo {
        stream: 0,
        width: 0,
        height: 0,
        rate,
        duration: Time::from_pts(i64::try_from(count).unwrap(), tb).unwrap(),
    }
}

/// The LRV's rate by the X5's rule: 25 for a 25 fps master, 29.97
/// otherwise.
fn lrv_rate(master: (u32, u32)) -> FrameRate {
    match master {
        (25, 1) => FrameRate::FPS_25,
        _ => FrameRate::FPS_29_97,
    }
}

fn lock() -> Stabilize {
    Stabilize {
        mode: StabilizeMode::Lock,
        ..Stabilize::default()
    }
}

/// The 95th percentile of `v`.
fn p95(mut v: Vec<f64>) -> f64 {
    assert!(!v.is_empty());
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * 0.95).round() as usize]
}

/// At each master frame whose accelerometer reads 1 g to 1 % (no linear
/// acceleration to speak of), the angle in degrees between display up
/// and the accelerometer's mean over ±10 ms of the frame's true IMU time
/// (`imu_time` at no offset), turned by `S` at the frame (`at_clip`,
/// under `s`'s own offset) through the model's mount.
fn level_errors_deg(m: &MediaMotion, s: &Stabilizer) -> Vec<f64> {
    let samples = m.clip.series.samples();
    let mount = m.model.rig_from_body;
    let up = v3!([0.0, 1.0, 0.0]);
    (0..m.clock.frame_count())
        .filter_map(|n| {
            let t = n as f64 / m.clock.master_rate();
            let tau = m.clock.imu_time(t, 0.0);
            let from = samples.partition_point(|x| x.t < tau - 0.010);
            let to = samples.partition_point(|x| x.t <= tau + 0.010);
            let near = samples.get(from..to).filter(|w| !w.is_empty())?;
            let sum = near.iter().fold(v3!([0.0; 3]), |a, x| a + x.accel);
            let mean = sum / near.len() as f64;
            ((mean.length() - 1.0).abs() < 0.01).then(|| {
                let display = s.at_clip(t) * (mount * mean);
                display.angle_between(up).to_degrees()
            })
        })
        .collect()
}

/// Through the joiner, the accelerometer's gravity at quiet frames, turned
/// by `S`, is within 0.1° of display up at p95 on take 008; control: δ_cam
/// off by 20 ms on take 009 leaves p95 above it.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_media_motion_levels_take_008() {
    tier2::require_samples_cpu();
    let started = Instant::now();
    let path = samples::role("tripod_seam");
    let r = rate(samples::mode("tripod_seam").rate());
    let m = Arc::new(motion::read(&path, &video(&path, r)).unwrap());
    let s = Stabilizer::new(m.clone(), &lock());
    assert_eq!(s.frames_outside(), 0);
    let errors = level_errors_deg(&m, &s);
    let level = p95(errors.clone());
    println!(
        "take 008 under Lock: gravity {level:.4}° from display up at p95 over {} quiet frames \
         of {}",
        errors.len(),
        m.clock.frame_count()
    );
    assert_eq!(at_most(level, 0.1).passes(), Some(true), "{level}°");

    let path = samples::role("handheld_flips");
    let r = rate(samples::mode("handheld_flips").rate());
    let m = Arc::new(motion::read(&path, &video(&path, r)).unwrap());
    let late = Stabilize {
        sync_offset_ms: 20.0,
        ..lock()
    };
    let s = Stabilizer::new(m.clone(), &late);
    let off = must_fail(
        "take 009 with δ_cam 20 ms off",
        at_most(p95(level_errors_deg(&m, &s)), 0.1),
    );
    println!("take 009 with δ_cam 20 ms off: {off:.3}° at p95");
    println!("{:.1} s", started.elapsed().as_secs_f64());
}

/// `frames_outside` is 0 on the seven masters and their LRVs, and each
/// LRV's `at_clip` equals its master's at every LRV frame's clip time;
/// controls: the pts clock, and the LRV's own-rate clock on the 59.94 and
/// 119.88 takes.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_every_take_is_on_the_imu_clock() {
    tier2::require_samples_cpu();
    let started = Instant::now();
    let roles: Vec<_> = samples::roles()
        .iter()
        .filter(|r| r.file.is_some())
        .collect();
    assert_eq!(roles.len(), 7, "{roles:?}");
    for role in roles {
        let (master, lrv) = (samples::role(role.name), samples::lrv(role.name));
        let master_rate = rate(role.mode.rate());
        let first_shown = spherecut_media::mp4::track_timing(&master, 0)
            .unwrap()
            .first_shown;
        let mv = video(&master, master_rate);
        let lv = video(&lrv, lrv_rate(role.mode.rate()));
        let m = Arc::new(motion::read(&master, &mv).unwrap());
        let l = Arc::new(motion::read(&lrv, &lv).unwrap());
        println!(
            "take {} ({}): first_shown {first_shown}; master_rate {:.5} and {} frames on record \
             4 (master), {:.5} and {} (LRV)",
            role.take,
            role.mode.name(),
            m.clock.master_rate(),
            m.clock.frame_count(),
            l.clock.master_rate(),
            l.clock.frame_count(),
        );
        assert_eq!(first_shown, 0, "take {}", role.take);
        // Record 4 runs past the master's last frame (6 items on take 4,
        // whose last lies past the IMU's last sample): only the shown
        // frames are stabilised and counted.
        let shown = spherecut_media::mp4::track_timing(&master, 0)
            .unwrap()
            .count;
        assert_eq!(
            m.clock.shown_count() as u64,
            shown as u64,
            "take {}",
            role.take
        );
        assert!(
            m.clock.frame_count() >= m.clock.shown_count(),
            "take {}",
            role.take
        );
        let past = m
            .clip
            .stabilize(&m.clock.frame_times(0.0), 0.0, &settings_of(&lock()));
        println!(
            "  record 4 past the last shown frame: {} items, {} outside the IMU's span",
            m.clock.frame_count() - m.clock.shown_count(),
            past.frames_outside()
        );
        if role.take == 4 {
            must_fail(
                "take 4 stabilised over record 4's items past its last frame",
                at_most(past.frames_outside(), 0),
            );
        }
        let (sm, sl) = (
            Stabilizer::new(m.clone(), &lock()),
            Stabilizer::new(l.clone(), &lock()),
        );
        assert_eq!(sm.frames_outside(), 0, "take {}", role.take);
        assert_eq!(sl.frames_outside(), 0, "take {}", role.take);

        let lrv_count = spherecut_media::mp4::track_timing(&lrv, 0).unwrap().count;
        let lr = lv.rate.as_rational();
        let lrv_times: Vec<f64> = (0..lrv_count)
            .map(|j| j as f64 * lr.den() as f64 / lr.num() as f64)
            .collect();
        for &t in &lrv_times {
            assert_eq!(sl.at_clip(t), sm.at_clip(t), "take {} at {t}", role.take);
        }

        // The pts clock's frames lie off the IMU's span.
        let pts: Vec<f64> = (0..m.clock.frame_count())
            .map(|n| n as f64 / m.clock.master_rate())
            .collect();
        let settings = settings_of(&lock());
        let outside = m.clip.stabilize(&pts, 0.0, &settings).frames_outside();
        must_fail(
            &format!("take {}'s pts clock", role.take),
            at_most(outside, 0),
        );

        // The LRV's own-rate clock: LRV frame j as record 4's item i0 + j.
        let own: Vec<f64> = (0..lrv_times.len())
            .map(|j| l.clock.frame_times(0.0).get(j).copied().unwrap_or(f64::NAN))
            .collect();
        let track = l.clip.stabilize(&own, own[0], &settings);
        let worst = lrv_times
            .iter()
            .zip(&own)
            .filter(|(_, o)| o.is_finite())
            .map(|(&t, &o)| track.at(o).angle_between(sl.at_clip(t)).to_degrees())
            .fold(0.0f64, f64::max);
        println!("  its LRV's own-rate clock: S {worst:.3}° off at worst");
        if role.mode.rate().0 >= 60000 {
            must_fail(
                &format!("take {}'s LRV on its own-rate clock", role.take),
                at_most(worst, 1e-9),
            );
        }
    }
    println!("{:.1} s", started.elapsed().as_secs_f64());
}

/// `ClipMotion::analyse`'s time on take 009, recorded (no gate).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_clip_motion_cost() {
    tier2::require_samples_cpu();
    let path = samples::role("handheld_flips");
    let mut f = std::fs::File::open(&path).unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len).unwrap().unwrap();
    let meta = parse_metadata(&read_record(&mut f, &t, 1, 1 << 20).unwrap().unwrap()).unwrap();
    let bytes = read_record(&mut f, &t, 3, ImuForm::of(&meta).max_bytes())
        .unwrap()
        .unwrap();
    let imu = parse_imu(&bytes, &meta).unwrap();
    let samples: Vec<ImuSample> = imu
        .samples
        .iter()
        .map(|s| ImuSample::new(s.t_s, s.gyro_rad_s, s.accel_g))
        .collect();
    let minutes = (samples.last().unwrap().t - samples[0].t) / 60.0;
    let started = Instant::now();
    let clip = ClipMotion::analyse(samples, Mount::new(X5_IMU.rig_from_body)).unwrap();
    let s = started.elapsed().as_secs_f64();
    println!(
        "ClipMotion::analyse on take 009: {s:.2} s for {:.2} min of IMU ({} samples), {:.2} s a \
         minute ({} build)",
        minutes,
        clip.series.len(),
        s / minutes,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
}
