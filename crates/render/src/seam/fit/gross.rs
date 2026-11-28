//! Stage G, gross (M3 plan 8.4): every candidate of the space scored by
//! the band NCC on small luma pictures, through `sphere::rig` directly,
//! and those within 0.8 of the best kept for stage F.

use spherecut_sphere::rig::{Calibration, Geometry};

/// Stage G's space for a calibration: `base` with every binding, turn
/// axis, roll offset and `EulerConv` without the roll offset
/// (2 × 2 × 4 × 288 = 4608), less those whose lens_from_rig_0 without
/// the upright turn puts block 0's lens more than 5° from −Z. The
/// filter reads the calibration's stored angles, and is the same under
/// either binding and either front track.
///
/// Each candidate keeps `base`'s canvas map, translation reading,
/// upright, generation, V6 reading, status and evidence: stage G can't
/// see them, and stage J asks after them with the class fixed.
#[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
pub fn candidates(cal: &Calibration, base: &Geometry) -> Vec<Geometry> {
    todo!()
}
