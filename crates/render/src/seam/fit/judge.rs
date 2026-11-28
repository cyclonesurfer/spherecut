//! Stage J, judge (M3 plan 8.4): with both centres held at their stored
//! values and the rotation alone free, the candidates sorted into
//! equivalence classes by the relative rotation each predicts, and
//! 8.6's questions asked of them under the decisiveness rule.

use spherecut_sphere::rig::Rig;

use super::{Depths, FitReport, FitTest, Kind};
use crate::seam::StripSpec;

/// 8.4's parallax allowance on a take in the open, in degrees across
/// the seam: what something 10 m off leaves.
pub const OPEN_ALLOWANCE_DEG: f64 = 0.18;

/// Condition 1's parallax allowance for a clip, in degrees across the
/// seam: what the scene's depth leaves in the residual that no candidate
/// could take up, so that the best class isn't refused for it (the
/// review's F019).
///
/// On [`Kind::Open`] it is [`OPEN_ALLOWANCE_DEG`]. On [`Kind::Wall`] and
/// [`Kind::Turn`] it is the residual that one q for each 15° sector
/// leaves at the clip's stated `depths`, through `rig`'s baseline at
/// `spec`'s bins: a wall whose q varies inside a sector, and whatever
/// else stands at another depth in the same sector. With no depths
/// stated it is 0, as it is on [`Kind::Cover`].
#[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
pub fn allowance(kind: Kind, depths: Option<&Depths>, rig: &Rig, spec: &StripSpec) -> f64 {
    todo!()
}

/// The decisiveness rule's conditions 1 to 3 applied again to a
/// finished report's own numbers, with `test`'s `settle` and
/// `allowance_deg`: each question's `conditions`, `allowance_deg` and
/// `settled` as [`super::fit`] would have left them under that test. No
/// stage runs and nothing is unwrapped, so the settle and allowance
/// controls cost nothing.
#[doc(hidden)]
#[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
pub fn rejudge(report: &FitReport, test: &FitTest) -> FitReport {
    todo!()
}
