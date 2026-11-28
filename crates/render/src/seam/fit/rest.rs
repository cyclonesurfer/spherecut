//! The frames at rest (M3 plan 8.4): a frame in which lens 0 turns by
//! less than 0.02° from one frame to the next, as lens 0's strip against
//! itself a frame later measures it. M3 doesn't read the gyro (record
//! 3), and a lens late by Δt under a turn ω is a rigid relative rotation
//! ωΔt, so stage F fits on frames at rest alone.

use serde::{Deserialize, Serialize};

use super::nan;
use crate::seam::{Strip, StripSpec};

/// A frame is at rest when lens 0 turns by less than this, in degrees,
/// by the next frame.
pub const AT_REST_DEG: f64 = 0.02;

/// How far a lens turned from one frame to the next.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Turn {
    /// The size of the turn, in degrees: of the rigid rotation that
    /// carries the first frame's strip onto the next one's. NaN where
    /// the strips' bins don't determine it.
    #[serde(with = "nan")]
    pub deg: f64,
    /// Its standard error, in degrees.
    #[serde(with = "nan")]
    pub se_deg: f64,
}

/// The turn between two frames of one lens, from its strip of each
/// under one rig and `spec`: the signature of `prev` against `next`,
/// whose a1, b1 and c0 are a rigid rotation's three parts.
#[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
pub fn turn(prev: &Strip, next: &Strip, spec: &StripSpec) -> Turn {
    todo!()
}
