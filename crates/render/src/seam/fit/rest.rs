//! The frames at rest (M3 plan 8.4): a frame in which lens 0 turns by
//! less than 0.02° from one frame to the next, as lens 0's strip against
//! itself a frame later measures it. M3 doesn't read the gyro (record
//! 3), and a lens late by Δt under a turn ω is a rigid relative rotation
//! ωΔt, so stage F fits on frames at rest alone.

use glam::DVec3;
use serde::{Deserialize, Serialize};

use super::nan;
use crate::seam::shifts::{Method, TERMS, bin_shifts_by, signature_of};
use crate::seam::{Strip, StripSpec, Strips};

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
///
/// The bins are 8.2's ([`Method::PLAN`]) and the signature frees those
/// three terms alone: a turn w, in degrees about the rig's axes, shows
/// across the seam as w_y cos φ − w_x sin φ and along it as w_z. The
/// size is the three terms' length, and its error the length of their
/// standard errors, which bounds the size's own whatever way the turn
/// points. Both are NaN where the bins leave a term undetermined.
pub fn turn(prev: &Strip, next: &Strip, spec: &StripSpec) -> Turn {
    const FREE: [bool; TERMS] = [false, true, true, false, false, true, false, false];
    let strips = Strips {
        lenses: [prev.clone(), next.clone()],
    };
    let bins = bin_shifts_by(&strips, spec, &Method::PLAN);
    let found = signature_of(&bins, FREE);
    let [.., se_a1, se_b1, _, _, se_c0, _, _] = found.term_se_deg;
    Turn {
        deg: DVec3::new(found.a1, found.b1, found.c0).length(),
        se_deg: DVec3::new(se_a1, se_b1, se_c0).length(),
    }
}

impl Turn {
    /// Whether the lens was at rest: it turned by less than
    /// [`AT_REST_DEG`], measured at least that well.
    pub fn at_rest(&self) -> bool {
        self.deg < AT_REST_DEG && self.se_deg < AT_REST_DEG
    }
}
