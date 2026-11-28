//! Stage G, gross (M3 plan 8.4): every candidate of the space scored by
//! the band NCC on small luma pictures, through `sphere::rig` directly,
//! and those within 0.8 of the best kept for stage F.

use std::num::NonZero;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use glam::{DQuat, DVec2, DVec3};
use spherecut_sphere::fisheye::F;
use spherecut_sphere::rig::{Binding, Calibration, EulerConv, Extrinsics, Geometry, Rig, TurnAxis};

use super::judge::{GROSS_APART_DEG, apart_deg, axis_angle_deg};
use super::{Gross, Ranked};
use crate::reference::LensPair;

/// How many candidates stage G's space holds before its filter: every
/// binding, turn axis, roll offset and `EulerConv` without the roll
/// offset, 2 × 2 × 4 × 288.
pub const SPACE: usize = 4608;

/// A candidate within this share of the best score survives stage G.
pub const SURVIVES: f64 = 0.8;

/// How far from −Z, in degrees, a candidate may put block 0's lens
/// before the upright turn.
pub const FACING_DEG: f64 = 5.0;

/// The side of the luma pictures stage G scores on, in pixels: the
/// level of each track's mip chain nearest it.
pub const LUMA_SIDE: u32 = 480;

/// The band's samples: its directions lie every half degree of φ round
/// the seam and every half degree across it, to 3.25° either side, and
/// each is sampled in both lenses: 10,080 directions, 20,160 samples of
/// luma a frame.
const BAND_PHI: usize = 720;
const BAND_ROWS: usize = 14;
const BAND_STEP_DEG: f64 = 0.5;

/// A place no picture holds: where a lens doesn't cover a direction.
const OUTSIDE: u16 = u16::MAX;

/// Stage G's whole space before its filter: `base` with every binding,
/// turn axis and `EulerConv`, [`SPACE`] of them.
#[doc(hidden)]
pub fn space(base: &Geometry) -> Vec<Geometry> {
    let mut out = Vec::with_capacity(SPACE);
    for binding in Binding::all() {
        for turn in TurnAxis::all() {
            for conv in EulerConv::all() {
                out.push(Geometry {
                    binding,
                    turn,
                    extrinsics: Extrinsics::Stored(conv),
                    ..base.clone()
                });
            }
        }
    }
    out
}

/// Stage G's space for a calibration: `base` with every binding, turn
/// axis, roll offset and `EulerConv` without the roll offset
/// (2 × 2 × 4 × 288 = 4608), less those whose lens_from_rig_0 without
/// the upright turn puts block 0's lens more than 5° from −Z. The
/// filter reads block 0's stored angles, V6's where the calibration
/// holds V6, and is the same under either binding and either front
/// track.
///
/// Each candidate keeps `base`'s canvas map, translation reading,
/// upright, generation, V6 reading, status and evidence: stage G can't
/// see them, and stage J asks after them with the class fixed.
pub fn candidates(cal: &Calibration, base: &Geometry) -> Vec<Geometry> {
    let stored = cal.v6.or(cal.v3).map(|blocks| blocks[0].ypr_deg);
    space(base)
        .into_iter()
        .filter(|geo| match (geo.extrinsics, stored) {
            (Extrinsics::Stored(conv), Some(ypr_deg)) => {
                // E_0 · F takes the rig's −Z to the lens's axis, +Z.
                let axis = (conv.rotation(ypr_deg) * F).inverse() * DVec3::Z;
                axis.angle_between(DVec3::NEG_Z).to_degrees() <= FACING_DEG
            }
            _ => true,
        })
        .collect()
}

/// The band's directions in the rig's axes, row by row across the
/// seam: d = (cos ε cos φ, cos ε sin φ, −sin ε), as the strips have it.
fn band() -> impl Iterator<Item = DVec3> {
    (0..BAND_ROWS).flat_map(|j| {
        let across = (j as f64 - 0.5 * (BAND_ROWS as f64 - 1.0)) * BAND_STEP_DEG;
        let (sin_e, cos_e) = across.to_radians().sin_cos();
        (0..BAND_PHI).map(move |i| {
            let phi = (i as f64 + 0.5) * 360.0 / BAND_PHI as f64;
            let (sin, cos) = phi.to_radians().sin_cos();
            DVec3::new(cos_e * cos, cos_e * sin, -sin_e)
        })
    })
}

/// Where `rig`'s two lenses show each of the band's directions: block
/// 0's place and block 1's, each as a share of its picture's side in
/// 1/65534, or [`OUTSIDE`] past the lens's θ_max or its picture.
fn falls(rig: &Rig) -> Vec<[u16; 4]> {
    let place = |b: usize, d: DVec3| -> [u16; 2] {
        let lens = &rig.lenses[b];
        let ray = rig.ray(b, d);
        let theta = ray.truncate().length().atan2(ray.z);
        let side = f64::from(lens.side);
        let inside = |px: &DVec2| px.min_element() >= 0.0 && px.max_element() <= side;
        match lens.model.project(ray).filter(inside) {
            Some(px) if theta <= lens.theta_max => {
                [px.x, px.y].map(|x| (x / side * 65534.0).round() as u16)
            }
            _ => [OUTSIDE; 2],
        }
    };
    band()
        .map(|d| {
            let ([u0, v0], [u1, v1]) = (place(0, d), place(1, d));
            [u0, v0, u1, v1]
        })
        .collect()
}

/// `work` on each of `items`, side by side on the machine's cores, in
/// their order.
fn side_by_side<T: Sync, U: Send>(items: &[T], work: impl Fn(&T) -> U + Sync) -> Vec<U> {
    let cores = thread::available_parallelism().map_or(1, NonZero::get);
    let part = items.len().div_ceil(cores).max(1);
    let work = &work;
    thread::scope(|s| {
        let parts: Vec<_> = items
            .chunks(part)
            .map(|part| s.spawn(move || part.iter().map(work).collect::<Vec<U>>()))
            .collect();
        parts
            .into_iter()
            .flat_map(|part| {
                part.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

/// What stage G works out of its candidates before it reads a picture:
/// their rigs, and where each one's lenses show the band's directions.
/// It is a step of its own, apart from the scoring, so that fits of one
/// geometry on several clips can share it (the review's F020). A
/// candidate's places take 80 kB, the space's 2304 about 185 MB.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct Plan {
    /// Each candidate's rig, as it is scored.
    pub rigs: Vec<Rig>,
    /// Each candidate's [`falls`].
    falls: Vec<Vec<[u16; 4]>>,
}

impl Plan {
    pub fn new(rigs: Vec<Rig>) -> Plan {
        let falls = side_by_side(&rigs, falls);
        Plan { rigs, falls }
    }

    /// Each candidate's band NCC on one frame's small pictures: the
    /// correlation of block 0's luma with block 1's over the band's
    /// directions that both lenses cover, times the share of the band
    /// they are, so that a candidate whose lenses miss the seam can't
    /// score on what little they share. 0 where the luma is flat.
    pub fn scores(&self, lumas: &Lumas) -> Vec<f64> {
        let each: Vec<usize> = (0..self.rigs.len()).collect();
        side_by_side(&each, |&c| {
            let falls = &self.falls[c];
            let [track_0, track_1] = [0, 1].map(|b| self.rigs[c].lenses[b].track);
            let (mut n, mut sums) = (0.0, [0.0; 5]);
            for [u0, v0, u1, v1] in falls {
                if *u0 == OUTSIDE || *u1 == OUTSIDE {
                    continue;
                }
                let a = lumas.at(track_0, *u0, *v0);
                let b = lumas.at(track_1, *u1, *v1);
                n += 1.0;
                for (sum, term) in sums.iter_mut().zip([a, b, a * a, b * b, a * b]) {
                    *sum += term;
                }
            }
            if n < 2.0 {
                return 0.0;
            }
            let [a, b, aa, bb, ab] = sums.map(|sum| sum / n);
            let (var_a, var_b) = (aa - a * a, bb - b * b);
            if var_a <= 0.0 || var_b <= 0.0 {
                return 0.0;
            }
            (ab - a * b) / (var_a * var_b).sqrt() * n / falls.len() as f64
        })
    }
}

/// The plan fits share, once [`share`] has turned sharing on, and how
/// often it was built and reused since.
#[derive(Default)]
struct Slot {
    plan: Option<Arc<Plan>>,
    built: u64,
    reused: u64,
}

/// `None` until [`share`] turns sharing on: a fit then plans for
/// itself, as `rig-fit` and the app do.
static SHARED: Mutex<Option<Slot>> = Mutex::new(None);

/// Turns stage G's shared plan on or off for the process (the review's
/// F020). While it is on, a fit whose candidates' rigs are the last
/// plan's takes that plan instead of working its own out: the rigs are
/// the key, and they are what a fit's calibration, base geometry, tune,
/// front track, sides and candidates come to, so fits of one geometry
/// on several clips share a plan and a fit of another calibration never
/// does. The strips' spec is no part of it: stage G reads the pictures
/// and no strip. One plan is held, about 185 MB for the whole space,
/// until another replaces it or sharing is turned off. The fit matrix
/// and the recovery turn it on; nothing else does.
#[doc(hidden)]
pub fn share(on: bool) {
    let mut slot = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    *slot = on.then(Slot::default);
}

/// How many plans were built and how many fits took a shared one since
/// [`share`] turned sharing on; `None` while it is off.
#[doc(hidden)]
pub fn shared() -> Option<(u64, u64)> {
    let slot = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    slot.as_ref().map(|slot| (slot.built, slot.reused))
}

/// Stage G's plan for a fit's candidates: the shared one where sharing
/// is on and its rigs are these, and one worked out here otherwise.
pub(super) fn plan(rigs: Vec<Rig>) -> Arc<Plan> {
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(slot) = shared.as_mut() else {
        drop(shared);
        return Arc::new(Plan::new(rigs));
    };
    if let Some(plan) = slot.plan.as_ref().filter(|plan| plan.rigs == rigs) {
        slot.reused += 1;
        return Arc::clone(plan);
    }
    let plan = Arc::new(Plan::new(rigs));
    slot.plan = Some(Arc::clone(&plan));
    slot.built += 1;
    plan
}

/// One frame's two small luma pictures, by track, copied out of its
/// pair so that the pair can be dropped before any candidate is scored.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct Lumas {
    tracks: [Small; 2],
}

/// A small picture: its size and its texels in rows.
#[derive(Debug, Clone)]
struct Small {
    w: usize,
    h: usize,
    texels: Vec<f32>,
}

impl Lumas {
    pub fn of(pair: &LensPair) -> Lumas {
        Lumas {
            tracks: [0, 1].map(|track| {
                let (w, h, texels) = pair.small_plane(track, LUMA_SIDE);
                Small { w, h, texels }
            }),
        }
    }

    /// Track `track`'s luma at a place of [`falls`], bilinear between
    /// its texels' centres and clamped at its edges.
    fn at(&self, track: usize, u: u16, v: u16) -> f64 {
        let Some(small) = self
            .tracks
            .get(track)
            .filter(|small| !small.texels.is_empty())
        else {
            return 0.0;
        };
        let x = (f64::from(u) / 65534.0 * small.w as f64 - 0.5).clamp(0.0, (small.w - 1) as f64);
        let y = (f64::from(v) / 65534.0 * small.h as f64 - 0.5).clamp(0.0, (small.h - 1) as f64);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(small.w - 1), (y0 + 1).min(small.h - 1));
        let (a, b) = (x - x0 as f64, y - y0 as f64);
        let t = |i: usize, j: usize| f64::from(small.texels[j * small.w + i]);
        (t(x0, y0) * (1.0 - a) + t(x1, y0) * a) * (1.0 - b)
            + (t(x0, y1) * (1.0 - a) + t(x1, y1) * a) * b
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
