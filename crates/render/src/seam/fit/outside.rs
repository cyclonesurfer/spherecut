//! Checks from outside the seam (M3 plan 8.6 and 8.8): which way is up,
//! by the stitched horizon and the sky; the camera's own thumbnail
//! against our stitch; take 15's covered lens; and the image circle's
//! centre (3.2's U13).

use glam::DQuat;
use serde::{Deserialize, Serialize};
use spherecut_sphere::rig::{QuarterTurn, Rig, RigError};

use super::{FitError, nan};
use crate::reference::{ImageF64, LensPair};

/// The horizon of a stitched equirect.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Horizon {
    /// How far the horizon's plane tilts from the equator, in degrees;
    /// NaN where the picture shows no horizon.
    #[serde(with = "nan")]
    pub tilt_deg: f64,
    /// The mean luma above the horizon over the mean below it: above 1
    /// with the sky up.
    #[serde(with = "nan")]
    pub upper_over_lower: f64,
    /// The rotation that puts the horizon on the equator, from the
    /// rig's axes to level, which `Level::Horizon` reads; the identity
    /// where the picture shows no horizon.
    pub level: DQuat,
}

/// The horizon of `equirect`, a stitch of the whole sphere: the great
/// circle its luma steps across, and which side of it is brighter.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn horizon(equirect: &ImageF64) -> Horizon {
    todo!()
}

/// One quarter turn's horizon.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UprightTurn {
    pub turn: QuarterTurn,
    pub horizon: Horizon,
}

/// 8.6's up-and-down rule as it ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UprightRow {
    /// The one quarter turn that puts the stitched horizon within 5° of
    /// the equator with the upper hemisphere brighter; `None` where none
    /// does, or several do.
    #[serde(deserialize_with = "Option::deserialize")]
    pub choice: Option<QuarterTurn>,
    /// Each quarter turn's horizon, in `QuarterTurn::all`'s order.
    pub turns: Vec<UprightTurn>,
    /// The camera's own thumbnail (record 2) against frame 0's stitch
    /// under the chosen turn; `None` where the file has no record 2,
    /// and until `rig-fit` fills it.
    #[serde(deserialize_with = "Option::deserialize")]
    pub registration: Option<Registration>,
}

/// 8.6's up-and-down rule on one pair of frames: the pair stitched under
/// each quarter turn's rig, `rig_of`'s, and each stitch's [`horizon`].
/// Its `registration` is `None`.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn upright(
    pair: &LensPair,
    rig_of: impl Fn(QuarterTurn) -> Result<Rig, RigError>,
) -> Result<UprightRow, FitError> {
    todo!()
}

/// How another stitch of the same frame sits against ours.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    /// The rotation that carries ours onto theirs, as its axis times
    /// its angle in degrees, in our stitch's axes.
    #[serde(with = "nan")]
    pub rotation_deg: [f64; 3],
    /// Its angle, in degrees: 0 where the two agree.
    #[serde(with = "nan")]
    pub angle_deg: f64,
    /// The NCC of the two pictures' luma under it.
    #[serde(with = "nan")]
    pub ncc: f64,
}

/// The rotation between two equirects of one scene, `ours` and `theirs`
/// (8.8: the camera's own thumbnail), fitted on luma: a picture's three
/// channels are its luma. It checks which way a camera calls up and
/// forward, and nothing is ever fitted to it.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn register(ours: &ImageF64, theirs: &ImageF64) -> Registration {
    todo!()
}

/// Take 15's lumas: each track's mean luma while one lens is covered
/// and after, by track. 8.6's Q2a reads them: the screen's side is the
/// track whose early mean is under 30 % of its late one while the
/// other's is at least 80 %.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cover {
    /// Each track's mean luma over 0 to 2 s; NaN with no frame there.
    #[serde(with = "nan")]
    pub early: [f64; 2],
    /// Each track's mean luma over 3 to 10 s.
    #[serde(with = "nan")]
    pub late: [f64; 2],
}

/// Take 15's lumas from frames' means: each of `luma` is a frame's time
/// in seconds and its two tracks' mean luma, by track.
///
/// Unit (c) shapes the arguments.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn cover(luma: &[(f64, [f64; 2])]) -> Cover {
    todo!()
}

/// A lens's image circle, as fitted to a frame (3.2's U13).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    /// The centre, in the track's pixels.
    pub centre_px: [f64; 2],
    /// The radius, in pixels.
    pub radius_px: f64,
    /// The centre's standard error, in pixels.
    pub se_px: f64,
}

/// The image circle of one track's frame, fitted to the black arcs in
/// its corners, to hold a canvas map's principal point against (U13).
///
/// Unit (d) shapes the arguments and writes the body.
#[expect(unused_variables, reason = "M3.6 unit (d) writes the body")]
pub fn circle(lens: &ImageF64) -> Circle {
    todo!()
}
