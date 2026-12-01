//! Tier 2c: motion on Pat's X5 takes, read by camera's IMU reader as a
//! caller joins the two (D100). They need `SPHERECUT_SAMPLES` and the CPU
//! only:
//!
//! ```text
//! SPHERECUT_SAMPLES=/path/to/spherecut-samples \
//!   cargo test -p spherecut-motion --release --test tier2_samples -- --ignored
//! ```
//!
//! * Take 008 (tripod): the bias from its still span is m4-plan 3.1's,
//!   (−0.133, 0.024, 0.057) °/s, within 0.01 °/s on each axis.
//! * The horizon on 008, 009 and 010, in Lock and Follow, checked against
//!   gravity measured independently: the accelerometer, averaged over
//!   30 ms at quiet frames, turned into the display. (The displayed world
//!   up `S C⁻¹ Y` is the display's +Y by construction in both modes, so a
//!   check through `S` alone is vacuous.)
//! * Take 009 (handheld flips): the heading's gap from where the upright,
//!   level lens faces (m4-plan 7.2's pull), and Free at wide windows
//!   turning slower than the camera and changing its turn less.
//!
//! The measured values are printed beside each bound.
//!
//! Not here: m4-plan 8.3's Tier 2c rerun of 3.4's measurement with
//! motion's own Sync (`RIG_FROM_BODY` within 1°, δ_cam within 2 ms on
//! takes 009 and 010) needs equirect frames rendered from the takes,
//! which only `spherecut frame` makes (FFmpeg's decode and the stitch);
//! motion links neither (D100). It belongs to the cli crate's Tier 2c
//! tests once M4.8 joins motion to the frames, and until then Sync is
//! checked on Tier 1's synthetic pairs alone (`sync.rs`; worst δ error
//! 0.83 ms against 1 ms over seeds 10 to 39).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::File;
use std::path::Path;
use std::time::Instant;

use glam::{DQuat, DVec3};
use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{
    ImuForm, ImuModel, X5_IMU, frame_times, parse_exposure, parse_imu, parse_metadata, read_record,
    read_trailer,
};
use spherecut_motion::bias::still_spans;
use spherecut_motion::heading::{facing_heading, heading, pull_weight, vertical_turn};
use spherecut_motion::stabilize::{CameraTrack, Mode, Settings, stabilize};
use spherecut_motion::{FusionParams, ImuSample, ImuSeries, Mount, estimate_bias, fuse, integrate};
use spherecut_sphere::spline;
use spherecut_testkit::control::{at_most, must_fail};
use spherecut_testkit::samples;
use spherecut_testkit::tier2;

const DEG: f64 = std::f64::consts::PI / 180.0;

/// A take's IMU and its frames' times on the IMU's clock (frame `n` at
/// field 24's `E[i0 + n]` plus δ_cam, m4-plan 3.3 and 3.4).
struct Take {
    series: ImuSeries,
    frames: Vec<f64>,
}

fn read(path: &Path) -> Take {
    let name = path.file_name().unwrap().to_string_lossy().into_owned();
    let mut f = File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .unwrap_or_else(|| panic!("{name} has no trailer"));
    let mut record = |id: u8, max: usize| {
        read_record(&mut f, &t, id, max)
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .unwrap_or_else(|| panic!("{name} has no record {id}"))
    };
    let metadata = parse_metadata(&record(1, MAX_METADATA)).unwrap();
    let payload = record(3, ImuForm::of(&metadata).max_bytes());
    let imu = parse_imu(&payload, &metadata).unwrap();
    let exposure = parse_exposure(&record(4, 1 << 24)).unwrap();
    let clock = frame_times(&exposure, &metadata).unwrap();
    let model = ImuModel::of(&metadata).unwrap_or_else(|| panic!("{name}: not an X5"));
    assert_eq!(model, &X5_IMU);
    let series = ImuSeries::new(
        imu.samples
            .iter()
            .map(|s| ImuSample::new(s.t_s, s.gyro_rad_s, s.accel_g)),
    )
    .unwrap();
    let (first, last) = (series.samples()[0].t, series.samples()[series.len() - 1].t);
    let frames = (0..)
        .map_while(|n| clock.imu_time_s(n, model))
        .filter(|t| (first..=last).contains(t))
        .collect();
    Take { series, frames }
}

/// D107's mount, as motion's type.
fn mount() -> Mount {
    let q = X5_IMU.rig_from_body;
    Mount::new(DQuat::from_xyzw(q.x, q.y, q.z, q.w))
}

/// The take's fused camera track (bias from its still spans, the
/// defaults, D107's mount).
fn camera(take: &Take) -> CameraTrack {
    let bias = estimate_bias(&take.series);
    let fused = fuse(&take.series, &bias, &FusionParams::with_mount(mount())).unwrap();
    CameraTrack::from_fused(&fused).unwrap()
}

fn settings(mode: Mode, smoothing_s: f64) -> Settings {
    Settings {
        mode,
        smoothing_s,
        ..Settings::default()
    }
}

/// The value at quantile `q` of `v` (sorted here).
fn quantile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * q).round() as usize]
}

fn angle(a: DVec3, b: DVec3) -> f64 {
    a.cross(b).length().atan2(a.dot(b))
}

/// Take 008, the tripod: the bias from its still span within 0.01 °/s of
/// m4-plan 3.1's (−0.133, 0.024, 0.057) °/s on each axis (the mean of
/// its still samples). Control: the per-axis median of the same samples,
/// on the gyro's 0.061 °/s steps, misses by over 0.02 °/s.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn bias_on_the_tripod() {
    tier2::require_samples_cpu();
    let take = read(&samples::role("tripod_seam"));
    let plan = DVec3::new(-0.133, 0.024, 0.057);
    let est = estimate_bias(&take.series);
    let miss = (est.bias / DEG - plan).abs().max_element();
    eprintln!(
        "take 008's bias {:.4} °/s, {miss:.4} °/s from the plan's",
        est.bias / DEG
    );
    assert_eq!(at_most(miss, 0.01).passes(), Some(true), "{miss} °/s");
    // The plain median, the control.
    let spans = still_spans(&take.series);
    let s = take.series.samples();
    let median = |pick: fn(DVec3) -> f64| {
        let mut v: Vec<f64> = spans
            .iter()
            .flat_map(|r| s[r.clone()].iter().map(move |x| pick(x.gyro)))
            .collect();
        quantile(&mut v, 0.5)
    };
    let plain = DVec3::new(median(|v| v.x), median(|v| v.y), median(|v| v.z));
    let off = must_fail(
        "the plain median",
        at_most((plain / DEG - plan).abs().max_element(), 0.01),
    );
    assert!(off > 0.02, "{off} °/s");
}

/// Each quiet frame's gravity as the accelerometer reads it, in the rig:
/// the mean reading over the 30 ms around the frame, where every sample
/// turns slower than 30 °/s and reads within 0.05 g of 1 g. `None` at a
/// frame that isn't quiet.
fn quiet_gravity(take: &Take) -> Vec<Option<DVec3>> {
    let s = take.series.samples();
    let m = mount();
    take.frames
        .iter()
        .map(|&t| {
            let lo = s.partition_point(|x| x.t < t - 0.015);
            let hi = s.partition_point(|x| x.t <= t + 0.015);
            let near = &s[lo..hi];
            let quiet = !near.is_empty()
                && near
                    .iter()
                    .all(|x| x.gyro.length() < 30.0 * DEG && (x.accel.length() - 1.0).abs() < 0.05);
            quiet.then(|| {
                m.body_to_rig(near.iter().map(|x| x.accel).sum::<DVec3>())
                    .normalize()
            })
        })
        .collect()
}

/// The angle, degrees, between the display's +Y and gravity read at each
/// quiet frame turned into the display by `s` (display from rig).
fn horizon_errors(gravity: &[Option<DVec3>], s: &[DQuat]) -> Vec<f64> {
    gravity
        .iter()
        .zip(s)
        .filter_map(|(g, q)| g.map(|g| angle(*q * g, DVec3::Y) / DEG))
        .collect()
}

/// The horizon against the accelerometer (module docs), in Lock and
/// Follow: on the tripod (008) within 0.2° at the 95th percentile
/// (measured 0.04°); handheld, the reading carries the hand's own
/// acceleration, so only its median is held: 010 within 2° (measured
/// 0.65°), 009 within 8° (measured 5.9° over its 29 quiet frames, near
/// the gyro-only gravity spread of m4-plan 3.2). Control: Lock from the
/// gyro alone with the bias left in leans on the tripod by the bias's
/// integral, past 0.2° (measured 2.7°).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn horizon_against_the_accelerometer() {
    tier2::require_samples_cpu();
    for (role, quantile_at, bound) in [
        ("tripod_seam", 0.95, 0.2),
        ("slow_turns", 0.5, 2.0),
        ("handheld_flips", 0.5, 8.0),
    ] {
        let take = read(&samples::role(role));
        let cam = camera(&take);
        let gravity = quiet_gravity(&take);
        let quiet = gravity.iter().filter(|g| g.is_some()).count();
        for mode in [Mode::Lock, Mode::Follow] {
            let s = stabilize(&cam, &take.frames, take.frames[0], &settings(mode, 1.0));
            // The vacuous check: S C⁻¹ Y is +Y on every frame.
            for (q, &t) in s.iter().zip(&take.frames) {
                assert!(angle(*q * cam.at(t).inverse() * DVec3::Y, DVec3::Y) < 1e-9);
            }
            let mut e = horizon_errors(&gravity, &s);
            let p50 = quantile(&mut e, 0.5);
            let p95 = quantile(&mut e, 0.95);
            let got = quantile(&mut e, quantile_at);
            eprintln!(
                "{role} {mode:?}: {quiet} of {} frames quiet, horizon p50 {p50:.2}°, p95 {p95:.2}°",
                take.frames.len()
            );
            assert_eq!(
                at_most(got, bound).passes(),
                Some(true),
                "{role} {mode:?}: {got}°"
            );
        }
        if role == "tripod_seam" {
            // The gyro alone, from gravity at the first sample, bias in.
            let first = take.series.samples()[0].accel;
            let start = DQuat::from_rotation_arc(first.normalize(), DVec3::Y);
            let gyro = integrate(&take.series, DVec3::ZERO);
            let c: Vec<DQuat> = gyro
                .orientations()
                .iter()
                .map(|&q| mount().world_from_rig(start * q))
                .collect();
            let raw = CameraTrack::new(gyro.times().to_vec(), c).unwrap();
            let s = stabilize(
                &raw,
                &take.frames,
                take.frames[0],
                &settings(Mode::Lock, 1.0),
            );
            let mut e = horizon_errors(&gravity, &s);
            let off = must_fail(
                "Lock from the gyro alone, bias in",
                at_most(quantile(&mut e, 0.95), 0.2),
            );
            eprintln!("  control, the gyro alone: {off:.2}°");
        }
    }
}

/// Take 009's heading against where the lens faces (m4-plan 7.2): over
/// the samples upright and level enough for the pull's full weight
/// (above 0.99), the gap is under 20° at the 95th percentile (measured
/// 13.3°). Control: the linear pull (τ = 4 s alone, as first built)
/// leaves 40.3°.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn heading_meets_the_facing_after_flips() {
    tier2::require_samples_cpu();
    let take = read(&samples::role("handheld_flips"));
    let cam = camera(&take);
    let (times, c) = (cam.times(), cam.orientations());
    // The gaps at full weight, their 95th percentile.
    let measure = |h: &[f64]| {
        let mut gaps: Vec<f64> = (0..c.len())
            .filter(|&k| pull_weight(c[k]) > 0.99)
            .map(|k| spline::wrap(facing_heading(c[k]) - h[k]).abs() / DEG)
            .collect();
        quantile(&mut gaps, 0.95)
    };
    let p95 = measure(heading(&cam).values());
    eprintln!("take 009's heading gap at full weight: p95 {p95:.2}°");
    // The linear pull, rebuilt from the module's parts.
    let mut linear = vec![heading(&cam).values()[0]];
    for k in 1..c.len() {
        let mut h = linear[k - 1] + vertical_turn(c[k - 1], c[k]);
        let w = pull_weight(c[k]);
        let gain = -(-w * (times[k] - times[k - 1]) / 4.0).exp_m1();
        h += gain * spline::wrap(facing_heading(c[k]) - h);
        linear.push(h);
    }
    let linear = measure(&linear);
    eprintln!("  control, the linear pull: p95 {linear:.2}°");
    assert_eq!(at_most(p95, 20.0).passes(), Some(true), "{p95}°");
    must_fail("the linear pull", at_most(linear, 20.0));
}

/// The largest frame-to-frame turn of `q`, and the largest change of it,
/// degrees.
fn step_and_kink(q: &[DQuat]) -> (f64, f64) {
    let steps: Vec<DVec3> = q
        .windows(2)
        .map(|w| spline::log(w[0].inverse() * w[1]))
        .collect();
    let step = steps.iter().map(|s| s.length()).fold(0.0, f64::max);
    let kink = steps
        .windows(2)
        .map(|w| (w[1] - w[0]).length())
        .fold(0.0, f64::max);
    (step / DEG, kink / DEG)
}

/// Take 009's flips in Free at σ = 3 and 10 s (m4-plan 7.3): what Free
/// shows turns at most 0.7 of the camera's fastest frame-to-frame turn
/// and changes its turn by at most a quarter of the camera's largest
/// change (measured 0.56 and 0.10 at σ = 3, 0.49 and 0.16 at 10). Before
/// Free narrowed its window across
/// several axes it turned 10.9° a frame at σ = 10 against the camera's
/// 9.4°. Free's time is printed (m4-plan 7.3's cost).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn free_turns_slower_than_the_camera_through_flips() {
    tier2::require_samples_cpu();
    let take = read(&samples::role("handheld_flips"));
    let cam = camera(&take);
    let c: Vec<DQuat> = take.frames.iter().map(|&t| cam.at(t)).collect();
    let (c_step, c_kink) = step_and_kink(&c);
    eprintln!(
        "take 009, {} frames: the camera turns at most {c_step:.2}° a frame, changing by {c_kink:.2}°",
        take.frames.len()
    );
    for sigma in [1.0, 3.0, 10.0] {
        let started = Instant::now();
        let s = stabilize(&cam, &take.frames, 0.0, &settings(Mode::Free, sigma));
        let took = started.elapsed().as_secs_f64();
        let shown: Vec<DQuat> = c.iter().zip(&s).map(|(c, s)| *c * s.inverse()).collect();
        let (step, kink) = step_and_kink(&shown);
        eprintln!("  Free at {sigma} s: {step:.2}°, changing by {kink:.2}°, in {took:.3} s");
        if sigma >= 3.0 {
            assert!(
                step <= 0.7 * c_step && kink <= 0.25 * c_kink,
                "{sigma}: {step}° {kink}°"
            );
        }
    }
}
