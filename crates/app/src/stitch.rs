//! The Stitch pane (M3 plan 13.3): a camera pair's geometry with its
//! status and evidence, Swap lenses and the table's geometry when 11.4
//! applies, the conventions behind Advanced, each lens's numbers, and the
//! seam's width, distance and view. Each number is the Inspector's
//! `number()` on a form of the pane's own, and each change one undo step.

use spherecut_render::DebugMode;
use spherecut_sphere::rig::{Geometry, Rig};

use crate::app::AppState;

/// The Stitch pane's own state (M3 plan 13.3), which
/// [`crate::reframe::Reframe`] holds.
#[derive(Debug, Default)]
pub struct StitchPane {
    /// The seam view the pane shows (13.3's "off, weights, difference").
    pub seam: SeamView,
    /// Advanced, the geometry's conventions, is open.
    pub advanced: bool,
    /// The pane's number being changed, kept here and never in the
    /// Inspector's own: the Inspector's form lets go of a change to a
    /// field it didn't draw, and its tab is on screen beside this one.
    pub editing: Option<crate::inspector::Editing>,
}

/// The seam view (M3 plan 13.3): the stitched picture, the weights the
/// lenses blend by, or their difference where both cover.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SeamView {
    #[default]
    Off,
    Weights,
    Difference,
}

impl SeamView {
    /// The projection's debug mode for this view: [`DebugMode::Off`],
    /// [`DebugMode::Weights`] (mode 6) or [`DebugMode::SeamDiff`] (mode
    /// 7), the last two a lens pair's alone ([`DebugMode::RIG`]).
    pub fn debug(self) -> DebugMode {
        match self {
            SeamView::Off => DebugMode::Off,
            SeamView::Weights => DebugMode::Weights,
            SeamView::Difference => DebugMode::SeamDiff,
        }
    }
}

/// A number of the Stitch pane (M3 plan 13.3): one lens's, by calibration
/// block as [`Tune::lenses`](spherecut_sphere::rig::Tune::lenses) is
/// indexed, or the seam's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchField {
    /// A lens's yaw, in degrees.
    Yaw(usize),
    /// A lens's pitch, in degrees.
    Pitch(usize),
    /// A lens's roll, in degrees.
    Roll(usize),
    /// A lens's centre shift across, in canvas pixels.
    CentreX(usize),
    /// A lens's centre shift down, in canvas pixels.
    CentreY(usize),
    /// A lens's radius scale, as a percentage.
    Radius(usize),
    /// A lens's field of view, twice its θ_max, in degrees.
    Fov(usize),
    /// The band where both lenses weigh, in degrees.
    SeamWidth,
    /// The stitch distance, in metres, stored as q.
    Distance,
}

/// The Stitch pane. It draws one weak line, "Nothing to stitch", whatever
/// the app holds.
#[expect(unused_variables, reason = "M3.10 unit (c) writes the body")]
pub fn stitch_ui(s: &mut AppState, ui: &mut egui::Ui) {
    ui.weak("Nothing to stitch");
}

/// The width in degrees of the band where both lenses weigh, about block
/// `b`'s lens, as [`Rig::weights`] gives it at the rig's own q: what the
/// pane shows as the seam's width beside that lens (the project review's
/// F025; M3 plan amendments 7 and 10). It is read from the weights, never
/// written as 2h, since [`Rig::feather_at`] shrinks h where the band would
/// pass the mask.
#[expect(unused_variables, reason = "M3.10 unit (c) writes the body")]
pub fn band_deg(rig: &Rig, b: usize) -> f64 {
    todo!("M3.10 unit (c)")
}

/// The stitch distance `m`, in metres, as q = 1/D in m⁻¹, the unit the
/// tune stores it in ([`Tune::q_per_m`](spherecut_sphere::rig::Tune::q_per_m)):
/// 0 for an infinite distance (13.3's Seam line, whose slider is linear
/// in q).
#[expect(unused_variables, reason = "M3.10 unit (c) writes the body")]
pub fn q_of_metres(m: f64) -> f64 {
    todo!("M3.10 unit (c)")
}

/// The stitch distance in metres for `q` in m⁻¹, as the pane shows it
/// (13.3's Seam line): `None` for q = 0, an infinite distance, which the
/// pane shows as ∞.
#[expect(unused_variables, reason = "M3.10 unit (c) writes the body")]
pub fn metres_of_q(q: f64) -> Option<f64> {
    todo!("M3.10 unit (c)")
}

/// Advanced's lines (M3 plan 13.3): each convention a [`Geometry`] holds,
/// by its name, with what `g` holds for it, read from the type and from
/// `g` and never from a list written beside them.
#[expect(unused_variables, reason = "M3.10 unit (c) writes the body")]
pub fn convention_lines(g: &Geometry) -> Vec<(&'static str, String)> {
    todo!("M3.10 unit (c)")
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "M3.10 unit (c)"]
    fn q_and_metres_round_trip() {
        todo!()
    }

    #[test]
    #[ignore = "M3.10 unit (c)"]
    fn the_band_shown_is_the_width_the_weights_give() {
        todo!()
    }

    #[test]
    #[ignore = "M3.10 unit (c)"]
    fn convention_lines_print_what_the_geometry_holds() {
        todo!()
    }
}
