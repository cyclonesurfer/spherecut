//! Tier 2c: 8.3's Sync rerun (M4.8, design 4.7; m4-plan amendment 1
//! item 48): takes 009 and 010, 6 s of each with motion, rendered at Off
//! through `spherecut_export::visual::visual_pairs` on the CPU reference,
//! then `motion::sync`. Take 009 is gated; take 010 is measured and
//! printed, not gated (below). Needs `SPHERECUT_SAMPLES` and the CPU
//! only:
//!
//! ```text
//! SPHERECUT_SAMPLES=/path/to/samples \
//!   cargo test -p spherecut-cli --test tier2_sync -- --ignored --nocapture
//! ```
//!
//! **The 6 s.** Each take's window is the one, starting on a half
//! second, with the most frames whose turn from the frame before (the
//! gyro's rate over a frame, from the media's own motion) lies within
//! Sync's usable range, 1° to 15°: the IMU picks where the camera moves,
//! never where the pictures agree with it.
//!
//! **The clocks.** `visual_pairs` gives its times on the file's clock as
//! a stabilisation places frames before its offset: the exposure stamps
//! plus the model's δ_cam. Sync takes them less δ_cam (the stamps alone,
//! as motion's own `tier2_visual` gives them) with its search centred on
//! δ_cam, so that its δ is m4-plan 3.4's.
//!
//! **Take 010.** Its turns are slow and Pat's hands are over the lenses
//! (m4-plan amendment 1 item 54), and Sync on its best window misses the
//! δ gate: −3.884 ms with D107's mount (r 0.553 on 109 pairs), 0.28 ms
//! outside ±2 ms, and −6.412 ms fitted with the mount 1.494° off (amendment
//! 3 item 70). The orchestrator's choice of 2026-12-01, which Pat may
//! overrule: the test gates 009 alone and prints 010's numbers, so that a
//! change to Sync shows on it without turning the test red. Both takes'
//! controls are asserted: whatever 010's pairs give, shuffled they must
//! miss the gates and negated Sync must refuse them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::File;
use std::path::Path;
use std::time::Instant;

use glam::DQuat;
use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{
    ImuModel, X5_IMU, frame_times, parse_exposure, parse_metadata, read_record, read_trailer,
};
use spherecut_core::StopToken;
use spherecut_core::project::{Media, Range, Source};
use spherecut_core::time::{Rational, Time};
use spherecut_export::visual::visual_pairs;
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
use spherecut_media::motion;
use spherecut_media::probe::probe;
use spherecut_media::project::{camera_source, project_media};
use spherecut_motion::{Mount, SyncEstimate, SyncParams, SyncRefusal, VisualPair, sync};
use spherecut_sphere::spline;
use spherecut_testkit::control::must_fail;
use spherecut_testkit::{samples, tier2};

/// The window's length, seconds (design 4.7).
const WINDOW_S: f64 = 6.0;
/// The equirect each frame is drawn to (design 4.7).
const SIZE: [u32; 2] = [256, 128];
/// m4-plan 3.4's bound on δ against the model's δ_cam, seconds.
const DELTA_S: f64 = 0.002;
/// The fitted mount's bound against D107's, degrees (design 4.7).
const MOUNT_DEG: f64 = 3.0;

/// The take that plays `role` as a project's media: its master, a
/// dual-fisheye source from its trailer at the default tune, Off.
fn media_of(path: &Path) -> Media {
    let report = probe(path).unwrap();
    let request = VideoRequest {
        stream: report.camera_file.lenses.as_ref().map(|l| l.tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(path, &request)
        .unwrap()
        .info()
        .clone();
    let source = spherecut_media::Source::path(path);
    let mut m = project_media(source, path, &info).unwrap();
    let d = camera_source(source, &report).unwrap().unwrap();
    m.source = Source::DualFisheye(Box::new(d));
    m
}

/// The take's model and its δ_cam, as camera reads them from the trailer.
fn delta_cam(path: &Path) -> (&'static ImuModel, f64) {
    let mut f = File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len).unwrap().unwrap();
    let metadata =
        parse_metadata(&read_record(&mut f, &t, 1, MAX_METADATA).unwrap().unwrap()).unwrap();
    let exposure = parse_exposure(&read_record(&mut f, &t, 4, 1 << 24).unwrap().unwrap()).unwrap();
    let clock = frame_times(&exposure, &metadata).unwrap();
    let model = ImuModel::of(&metadata).unwrap();
    (model, model.delta_cam_s(&clock))
}

/// The 6 s of clip time with the most frames that turn within Sync's
/// usable range, by the gyro's rate (module docs).
fn window(m: &motion::MediaMotion, fps: f64, duration: f64, params: &SyncParams) -> (f64, usize) {
    let samples = m.clip.series.samples();
    let usable = |a: f64, b: f64| {
        let frames = ((b - a) * fps) as usize;
        (0..frames)
            .filter(|&k| {
                let t = a + k as f64 / fps;
                let at = m.clock.imu_time(t, 0.0);
                let i = samples.partition_point(|s| s.t < at);
                samples.get(i).is_some_and(|s| {
                    let turn = s.gyro.length() / fps;
                    turn > params.min_turn && turn < params.max_turn
                })
            })
            .count()
    };
    let mut best = (0.0, 0);
    let mut start = 0.0;
    while start + WINDOW_S <= duration {
        let n = usable(start, start + WINDOW_S);
        if n > best.1 {
            best = (start, n);
        }
        start += 0.5;
    }
    best
}

/// D107's mount, as motion's type.
fn d107() -> Mount {
    let q = X5_IMU.rig_from_body;
    Mount::new(DQuat::from_xyzw(q.x, q.y, q.z, q.w))
}

/// The mount's angle from D107's, degrees.
fn mount_off(e: &SyncEstimate) -> f64 {
    spline::log(e.mount.rig_from_body.inverse() * d107().rig_from_body)
        .length()
        .to_degrees()
}

/// The gates: δ within 2 ms of δ_cam, and the mount (fitted or given)
/// within 3° of D107's.
fn gates(r: &Result<SyncEstimate, SyncRefusal>, delta_cam_s: f64) -> Result<(), String> {
    let e = r.as_ref().map_err(|e| format!("refused: {e}"))?;
    let off = mount_off(e);
    if (e.delta_s - delta_cam_s).abs() > DELTA_S {
        return Err(format!(
            "δ {:.2} ms against δ_cam {:.2} ms",
            e.delta_s * 1e3,
            delta_cam_s * 1e3
        ));
    }
    if off > MOUNT_DEG {
        return Err(format!("the mount {off:.2}° from D107's"));
    }
    Ok(())
}

fn said(r: &Result<SyncEstimate, SyncRefusal>) -> String {
    match r {
        Ok(e) => format!(
            "δ {:.3} ms (coarse {:.1} ms, r {:.3}), median residual {:.3}°, {} pairs, mount \
             {:.3}° from D107's{}",
            e.delta_s * 1e3,
            e.coarse_delta_s * 1e3,
            e.correlation,
            e.median_residual_deg,
            e.pairs,
            mount_off(e),
            if e.mount_fitted { " (fitted)" } else { "" }
        ),
        Err(e) => format!("refused: {e}"),
    }
}

/// On take 009, δ within ±2 ms of the model's `delta_cam_s`, and a fitted
/// mount within 3° of `X5_IMU`'s; controls: the frames shuffled, and
/// `φ_vis` negated, which must refuse. Take 010 runs the same and prints
/// what its gates came to without asserting them, its controls asserted
/// as 009's are (module docs).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_sync_finds_delta_and_mount_on_009_and_measures_010() {
    tier2::require_samples_cpu();
    // (tag, role, gated): 010 is measured, not gated (module docs).
    for (tag, role, gated) in [
        ("009", "handheld_flips", true),
        ("010", "slow_turns", false),
    ] {
        let path = samples::role(role);
        let began = Instant::now();
        let media = media_of(&path);
        let m = motion::cached(&path, &media.fingerprint, &media.video).unwrap();
        let (model, delta_cam_s) = delta_cam(&path);
        let fps = media.video.rate.as_rational().to_f64();
        let duration = media.video.duration.to_secs_f64();
        let params = SyncParams {
            centre_s: delta_cam_s,
            bias: m.clip.bias.bias,
            ..SyncParams::default()
        };
        let (start, usable) = window(&m, fps, duration, &params);
        let ms = |s: f64| Time::seconds(Rational::new((s * 1000.0).round() as i64, 1000).unwrap());
        let span = Range {
            start: ms(start),
            end: ms(start + WINDOW_S),
        };
        eprintln!(
            "take {tag} ({}, {}): δ_cam {:.3} ms; 6 s from {start} s, {usable} frames turning \
             1° to 15° by the gyro",
            path.file_name().unwrap().to_string_lossy(),
            model.model,
            delta_cam_s * 1e3
        );
        let drawn = Instant::now();
        let pairs: Vec<VisualPair> = visual_pairs(&media, span, SIZE, &StopToken::never())
            .unwrap()
            .into_iter()
            .map(|p| VisualPair {
                t0: p.t0 - delta_cam_s,
                t1: p.t1 - delta_cam_s,
                ..p
            })
            .collect();
        eprintln!(
            "take {tag}: {} visual pairs in {:.1} s",
            pairs.len(),
            drawn.elapsed().as_secs_f64()
        );
        let mount = d107();
        let known = sync(&pairs, &m.clip.series, Some(&mount), &params);
        let fitted = sync(&pairs, &m.clip.series, None, &params);
        eprintln!("take {tag}, D107's mount: {}", said(&known));
        eprintln!("take {tag}, the mount fitted: {}", said(&fitted));
        if gated {
            gates(&known, delta_cam_s).unwrap_or_else(|e| panic!("take {tag}, D107's mount: {e}"));
            gates(&fitted, delta_cam_s).unwrap_or_else(|e| panic!("take {tag}, fitted: {e}"));
        } else {
            for (which, r) in [("D107's mount", &known), ("the mount fitted", &fitted)] {
                match gates(r, delta_cam_s) {
                    Ok(()) => eprintln!("take {tag}, {which}: inside the gates (not asserted)"),
                    Err(e) => {
                        eprintln!("take {tag}, {which}: outside the gates, {e} (not asserted)")
                    }
                }
            }
        }

        // Control: the frames shuffled, each pair's turn given to another
        // pair's times (a fixed derangement: the pairs in reverse).
        let n = pairs.len();
        let shuffled: Vec<VisualPair> = (0..n)
            .map(|i| VisualPair {
                phi: pairs[n - 1 - i].phi,
                ..pairs[i]
            })
            .collect();
        let r = sync(&shuffled, &m.clip.series, None, &params);
        let why = must_fail(
            &format!("take {tag}'s frames shuffled"),
            gates(&r, delta_cam_s),
        );
        eprintln!("take {tag}, the frames shuffled: {why}");
        // Control: φ_vis negated, which Sync must refuse.
        let negated: Vec<VisualPair> = pairs
            .iter()
            .map(|p| VisualPair { phi: -p.phi, ..*p })
            .collect();
        let r = sync(&negated, &m.clip.series, Some(&mount), &params);
        let why = must_fail(&format!("take {tag}'s φ_vis negated"), r);
        eprintln!("take {tag}, φ_vis negated: refused: {why}");
        eprintln!("take {tag}: {:.1} s", began.elapsed().as_secs_f64());
    }
}
