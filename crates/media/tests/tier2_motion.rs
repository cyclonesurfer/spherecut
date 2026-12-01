//! Tier 2c: `media::motion` on Pat's X5 takes (M4.8, design 6.2): the
//! level of take 008 through the joiner, every take and its LRV on the
//! IMU's clock, and the analysis's cost. Each needs `SPHERECUT_SAMPLES`
//! and the CPU only.

use spherecut_testkit::tier2;

/// Through the joiner, the accelerometer's gravity at quiet frames, turned
/// by `S`, is within 0.1° of display up at p95 on take 008; control: δ_cam
/// off by 20 ms on take 009 leaves p95 above it.
#[test]
#[ignore = "M4 unit 8A"]
fn samples_media_motion_levels_take_008() {
    tier2::require_samples_cpu();
    todo!()
}

/// `frames_outside` is 0 on the seven masters and their LRVs, and each
/// LRV's `at_clip` equals its master's at every LRV frame's clip time;
/// controls: the pts clock, and the LRV's own-rate clock on the 59.94 and
/// 119.88 takes.
#[test]
#[ignore = "M4 unit 8A"]
fn samples_every_take_is_on_the_imu_clock() {
    tier2::require_samples_cpu();
    todo!()
}

/// `ClipMotion::analyse`'s time on take 009, recorded (no gate).
#[test]
#[ignore = "M4 unit 8A"]
fn samples_clip_motion_cost() {
    tier2::require_samples_cpu();
    todo!()
}
