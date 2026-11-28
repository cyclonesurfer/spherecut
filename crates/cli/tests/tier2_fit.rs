//! Tier 2c: the fit on Pat's X5 clips (M3 plan 8.6, 8.8, 4.3's P-TRK and
//! 3.2's U13). They need `SPHERECUT_SAMPLES` and the CPU only, and run
//! one at a time:
//!
//! ```text
//! SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5 \
//!   cargo test -p spherecut-cli --test tier2_fit -- --ignored <name>
//! ```
//!
//! Each is a stub until its unit of M3.6 builds it: unit (c) the first
//! three, unit (d) the image circle's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use spherecut_testkit::tier2;

/// Clips 8 and 10 give the provisional entry: `rig-fit` on each, and
/// 8.6's rules on the two reports (unit (c)).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn rig_fit_clip8_10_provisional() {
    tier2::require_samples_cpu();
    todo!()
}

/// Clip 9's lenses run no frame apart: the sweep's best offset is 0,
/// and the regression's part of a frame is within its error of 0 (unit
/// (c)).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_lens_offset_is_zero() {
    tier2::require_samples_cpu();
    todo!()
}

/// The camera's own thumbnail registers within a degree of frame 0's
/// stitch under the quarter turn the horizon rule picks (unit (c)).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_thumbnail_orientation() {
    tier2::require_samples_cpu();
    todo!()
}

/// The image circle's centre, fitted to the black corner arcs of frame
/// 0 of each lens, against the principal points of the canvas maps
/// (U13; unit (d)).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_image_circle_centre() {
    tier2::require_samples_cpu();
    todo!()
}
