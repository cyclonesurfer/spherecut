//! What a model predicts of the seam (M3 plan 8.4): the shift each bin
//! of the strips would measure if the pictures were a candidate's, with
//! no picture rendered and no strip unwrapped. The fit steps on these
//! fields instead of unwrapping the strips again at every step, and only
//! a prediction knows which bins hold a shift past the search (D65).
//!
//! The tests keep a prediction of their own, through synth's lens model
//! (`tests/common/predict.rs`; 4.1 rule 2), which [`predict`] is held
//! against.

use glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};
use spherecut_sphere::rig::Rig;

use super::{BinShift, StripSpec};

/// The shifts `rig`'s strips would measure, bin by bin as
/// [`super::bin_shifts`] gives them and with [`BinShift`]'s signs, where
/// the two pictures show what `shows` says: `shows(b, px)` is the scene
/// direction, in the rig's frame, that the picture of `rig`'s block b
/// holds at its pixel `px`, or `None` where it holds nothing. Block b's
/// picture is track `rig.lenses[b].track`.
///
/// A bin's shift is the mean over a lattice of points across its
/// patch. A bin with a point whose shift lies past the estimator's
/// coarse search (`spec.search_deg`, in whole strip pixels), or one
/// whose pictures show less than half its points, is invalid, its shift
/// NaN: the estimator measures a whole patch, or an alias. A predicted
/// bin has no picture, so its `info` is the identity, its `ncc` 1, its
/// `contrast` NaN and its `log_gain` 0.
///
/// The model's own inverse for `shows`, `rig.unproject` of a rig at
/// q = 0, predicts no shift.
#[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
pub fn predict(
    rig: &Rig,
    spec: &StripSpec,
    shows: impl Fn(usize, DVec2) -> Option<DVec3>,
) -> Vec<BinShift> {
    todo!()
}

/// How far off the scene is, as a prediction takes it: the inverse
/// distance q, in m⁻¹, of what each direction shows.
///
/// It is not named `Depth`: the crate's root re-exports `still::Depth`,
/// an output's bit depth.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneDepth {
    /// Everything at infinity: q = 0.
    Far,
    /// Everything at one distance: q, in m⁻¹.
    Uniform(#[serde(with = "super::fit::nan")] f64),
    /// One q, in m⁻¹, for each 15° sector of φ, from φ = 0: 24 of them. A
    /// sector no bin measured is NaN, null in the JSON.
    Sectors(#[serde(with = "super::fit::nan")] Vec<f64>),
    /// A plane `h_m` metres from the rig's origin, whose unit normal
    /// `down`, in the rig's axes, points from the rig to the plane:
    /// q = max(0, d · down)/h for a direction d. With `down` towards the
    /// ground it is the ground under a tripod (8.4), and nothing above
    /// the horizon is nearer than infinity. With `down` along the seam's
    /// side it is a wall that far off to that side, whose q varies
    /// inside a sector.
    Ground {
        #[serde(with = "super::fit::nan")]
        h_m: f64,
        down: DVec3,
    },
}

/// The scene direction, in the rig's frame, that track `track`'s picture
/// holds at its pixel `px` when the camera is the candidate `truth` and
/// the scene lies at `depth`: the pixel unprojected through the block of
/// `truth` whose `RigLens::track` is `track`, or `None` where that block
/// shows nothing there.
///
/// `Rig::unproject` is the ray from the lens's own centre, the direction
/// at q = 0, so a near scene's direction is the lens's centre plus that
/// ray at its depth, seen from the rig's origin.
///
/// A caller feeds [`predict`] by the model's tracks, `|b, px|
/// shows(candidate, depth, model.lenses[b].track, px)`, never by the
/// model's block index, which names the other track wherever the
/// candidate's binding differs from the model's.
#[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
pub fn shows(truth: &Rig, depth: &SceneDepth, track: usize, px: DVec2) -> Option<DVec3> {
    todo!()
}
