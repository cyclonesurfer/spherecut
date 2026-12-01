//! Tier 2c: 8.3's Sync rerun (M4.8, design 4.7; m4-plan amendment 1
//! item 48): takes 009 and 010, 6 s of each with motion, rendered at Off
//! through `spherecut_export::visual::visual_pairs` on the CPU reference,
//! then `motion::sync`. Needs `SPHERECUT_SAMPLES` and the CPU only.

/// δ within ±2 ms of the model's `delta_cam_s`, and a fitted mount within
/// 3° of `X5_IMU`'s; controls: the frames shuffled, and `φ_vis` negated,
/// which must refuse.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_sync_finds_delta_and_mount_on_009_and_010() {
    spherecut_testkit::tier2::require_samples_cpu();
    todo!("M4 unit 8C")
}
