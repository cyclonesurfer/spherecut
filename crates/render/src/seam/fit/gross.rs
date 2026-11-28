//! Stage G, gross (M3 plan 8.4): every candidate of the space scored by
//! the band NCC on small luma pictures, through `sphere::rig` directly,
//! and those within 0.8 of the best kept for stage F.

use glam::DQuat;
use spherecut_sphere::rig::{Calibration, Geometry, Rig};

use super::judge::{GROSS_APART_DEG, apart_deg, axis_angle_deg};
use super::{Gross, Ranked};
use crate::reference::LensPair;

/// How many candidates stage G's space holds before its filter: every
/// binding, turn axis, roll offset and `EulerConv` without the roll
/// offset, 2 × 2 × 4 × 288.
pub const SPACE: usize = 4608;

/// A candidate within this share of the best score survives stage G.
pub const SURVIVES: f64 = 0.8;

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

/// What stage G works out of its candidates before it reads a picture:
/// their rigs. It is a step of its own, apart from the scoring, so that
/// fits of one geometry on several clips can share it (the review's
/// F020).
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct Plan {
    /// Each candidate's rig, as it is scored.
    pub rigs: Vec<Rig>,
}

impl Plan {
    pub fn new(rigs: Vec<Rig>) -> Plan {
        Plan { rigs }
    }

    /// Each candidate's band NCC on one frame's small pictures.
    #[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
    pub fn scores(&self, lumas: &Lumas) -> Vec<f64> {
        todo!()
    }
}

/// One frame's two small luma pictures, by track, copied out of its
/// pair so that the pair can be dropped before any candidate is scored.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct Lumas {}

impl Lumas {
    #[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
    pub fn of(pair: &LensPair) -> Lumas {
        todo!()
    }
}

/// Stage G's ranking, and its survivors by their places among the
/// candidates, best first.
pub(super) struct Ranking {
    pub gross: Gross,
    pub survivors: Vec<usize>,
}

/// The candidates ranked by `scores`, their band NCC over `frames`:
/// those within [`SURVIVES`] of the best survive, and the ranking keeps
/// them, then the best of the rest and the best of those whose predicted
/// relative rotation lies more than 10° from the best's, which is all
/// Q6's halving test reads.
pub(super) fn rank(
    geos: &[Geometry],
    relatives: &[DQuat],
    scores: &[f64],
    frames: Vec<u32>,
    space: usize,
    dropped: usize,
) -> Ranking {
    let score = |c: usize| {
        if scores[c].is_nan() {
            f64::NEG_INFINITY
        } else {
            scores[c]
        }
    };
    let mut order: Vec<usize> = (0..geos.len()).collect();
    order.sort_by(|a, b| score(*b).total_cmp(&score(*a)));
    let best = order.first().copied();
    let best_ncc = best.map_or(f64::NAN, |c| scores[c]);
    let survives = |c: usize| best == Some(c) || score(c) >= SURVIVES * best_ncc.max(0.0);
    let survivors: Vec<usize> = order.iter().copied().filter(|c| survives(*c)).collect();
    let far = |c: usize| {
        best.is_some_and(|best| apart_deg(relatives[c], relatives[best]) > GROSS_APART_DEG)
    };
    let mut listed = survivors.clone();
    let rest = order.iter().copied().find(|c| !survives(*c));
    let far_rest = order.iter().copied().find(|c| !survives(*c) && far(*c));
    for other in [rest, far_rest].into_iter().flatten() {
        if !listed.contains(&other) {
            listed.push(other);
        }
    }
    let ranking = listed
        .iter()
        .map(|&c| Ranked {
            geometry: geos[c].clone(),
            ncc: scores[c],
            relative_deg: axis_angle_deg(relatives[c]).to_array(),
        })
        .collect();
    Ranking {
        gross: Gross {
            space,
            dropped,
            scored: geos.len(),
            frames,
            best_ncc,
            survivors: survivors.len(),
            ranking,
        },
        survivors,
    }
}
