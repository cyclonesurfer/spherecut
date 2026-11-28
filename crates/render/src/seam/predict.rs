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

use super::fit::SECTORS;
use super::shifts::{bin_count, patch};
use super::{BinShift, StripSpec};

/// The shifts `rig`'s strips would measure, bin by bin as
/// [`super::bin_shifts`] gives them and with [`BinShift`]'s signs, where
/// the two pictures show what `shows` says: `shows(b, px)` is the scene
/// direction, in the rig's frame, that the picture of `rig`'s block b
/// holds at its pixel `px`, or `None` where it holds nothing. Block b's
/// picture is track `rig.lenses[b].track`.
///
/// A strip made through `rig` shows, at its point (x, y) on block b's
/// strip, whatever the picture holds at the rig's texel for that point's
/// direction: the scene direction A_b(x, y) = shows(b, texel_b(dir(x,
/// y))). Block 1's strip shows at (x + u, y + v) what block 0's shows at
/// (x, y), and (u, v), the shift the estimator measures, is found by
/// solving A_1(x + u, y + v) = A_0(x, y) at each point.
///
/// A bin's shift is the mean over a lattice of points across its
/// patch ([`LATTICE`]). A bin with a point whose shift lies past the
/// estimator's coarse search (`spec.search_deg`, in whole strip pixels),
/// or one whose pictures show less than half its points, is invalid, its
/// shift NaN: the estimator measures a whole patch, or an alias. A
/// predicted bin has no picture, so its `info` is the identity, its
/// `ncc` 1, its `contrast` NaN and its `log_gain` 0.
///
/// The model's own inverse for `shows`, `rig.unproject` of a rig at
/// q = 0, predicts no shift.
pub fn predict(
    rig: &Rig,
    spec: &StripSpec,
    shows: impl Fn(usize, DVec2) -> Option<DVec3>,
) -> Vec<BinShift> {
    let (width, height) = spec.size();
    let sx = f64::from(width) / 360.0;
    let sy = f64::from(height) / (2.0 * spec.half_band_deg);
    let scene = |b: usize, at: DVec2| shows(b, rig.texel(b, spec.dir(at.x, at.y))?);
    // The estimator's coarse search: whole pixels each way, on each axis.
    let search = DVec2::new((spec.search_deg * sx).ceil(), (spec.search_deg * sy).ceil());
    (0..bin_count(spec))
        .map(|bin| {
            let patch = patch(spec, bin);
            // Pixel i covers i to i + 1.
            let (x0, x1) = (f64::from(patch.columns.start), f64::from(patch.columns.end));
            let (y0, y1) = (f64::from(patch.rows.start), f64::from(patch.rows.end));
            let centre = DVec2::new(0.5 * (x0 + x1), 0.5 * (y0 + y1));
            let mean = Slope::at(|at| scene(1, at), centre).and_then(|slope| {
                let mut sum = DVec2::ZERO;
                let (mut found, mut whole) = (0, true);
                for j in 0..LATTICE[1] {
                    for i in 0..LATTICE[0] {
                        let at = DVec2::new(
                            x0 + (f64::from(i) + 0.5) / f64::from(LATTICE[0]) * (x1 - x0),
                            y0 + (f64::from(j) + 0.5) / f64::from(LATTICE[1]) * (y1 - y0),
                        );
                        match carried(scene, &slope, at, search) {
                            Point::Carried(shift) => {
                                sum += shift;
                                found += 1;
                            }
                            Point::Nothing => {}
                            Point::Unheld => whole = false,
                        }
                    }
                }
                (whole && 2 * found >= LATTICE[0] * LATTICE[1]).then(|| sum / f64::from(found))
            });
            let phi_deg = centre.x / sx;
            match mean {
                // The strip's y runs down, against ε.
                Some(shift) => BinShift {
                    phi_deg,
                    across_deg: -shift.y / sy,
                    along_deg: shift.x / sx,
                    info: [[1.0, 0.0], [0.0, 1.0]],
                    ncc: 1.0,
                    contrast: [f64::NAN; 2],
                    log_gain: [0.0; 3],
                    valid: true,
                },
                None => BinShift {
                    phi_deg,
                    across_deg: f64::NAN,
                    along_deg: f64::NAN,
                    info: [[0.0; 2]; 2],
                    ncc: f64::NAN,
                    contrast: [f64::NAN; 2],
                    log_gain: [f64::NAN; 3],
                    valid: false,
                },
            }
        })
        .collect()
}

/// The points a bin's predicted shift is the mean over: columns by rows,
/// each at the middle of its cell of the bin's patch.
pub const LATTICE: [u32; 2] = [5, 7];

/// The solve ends when a step is shorter than this, in strip pixels.
const SETTLED: f64 = 1e-9;
/// The most steps a point takes. A truth whose rows are exposed one
/// after another (a rolling shutter while the rig turns) steps from row
/// to row, so the solve can end with steps of the size of that jump:
/// under [`ROW_JUMP`] they still count.
const STEPS: u32 = 12;
const ROW_JUMP: f64 = 0.01;

/// How block 1's scene direction changes with its strip point: the
/// direction's slope along x and along y, per strip pixel, at a bin's
/// middle.
struct Slope {
    x: DVec3,
    y: DVec3,
}

impl Slope {
    /// By central differences half a pixel either way.
    fn at(scene: impl Fn(DVec2) -> Option<DVec3>, centre: DVec2) -> Option<Slope> {
        let along = |step: DVec2| Some(scene(centre + step)? - scene(centre - step)?);
        Some(Slope {
            x: along(DVec2::new(0.5, 0.0))?,
            y: along(DVec2::new(0.0, 0.5))?,
        })
    }

    /// The step in the strip point that moves the direction by `miss`,
    /// as nearly as a step in the strip can: the least squares of the
    /// two slopes.
    fn step(&self, miss: DVec3) -> Option<DVec2> {
        let (xx, xy, yy) = (self.x.dot(self.x), self.x.dot(self.y), self.y.dot(self.y));
        let det = xx * yy - xy * xy;
        let (mx, my) = (self.x.dot(miss), self.y.dot(miss));
        (det > 0.0).then(|| DVec2::new(yy * mx - xy * my, xx * my - xy * mx) / det)
    }
}

/// What one point of a patch says of its bin's shift.
enum Point {
    /// The shift (u, v) that carries block 0's strip onto block 1's
    /// there, inside the search.
    Carried(DVec2),
    /// The pictures show nothing there on one of the lenses.
    Nothing,
    /// The estimator can't hold the point: its shift lies past the
    /// search on an axis, or the solve for it doesn't settle.
    Unheld,
}

/// The shift that carries block 0's strip at `at` onto block 1's: (u, v)
/// with block 1 showing at `at` + (u, v) the direction block 0 shows at
/// `at`, where it lies within `search` on each axis. The steps may pass
/// the search by a pixel on the way, as the estimator's own may, and no
/// further.
fn carried(
    scene: impl Fn(usize, DVec2) -> Option<DVec3>,
    slope: &Slope,
    at: DVec2,
    search: DVec2,
) -> Point {
    let Some(wanted) = scene(0, at) else {
        return Point::Nothing;
    };
    let past = |shift: DVec2, by: f64| shift.abs().cmpgt(search + by).any();
    let mut shift = DVec2::ZERO;
    let mut last = f64::INFINITY;
    for _ in 0..STEPS {
        let Some(step) = scene(1, at + shift).and_then(|shown| slope.step(wanted - shown)) else {
            return Point::Nothing;
        };
        shift += step;
        last = step.length();
        if past(shift, 1.0) {
            return Point::Unheld;
        }
        if last < SETTLED {
            break;
        }
    }
    if last < ROW_JUMP && !past(shift, 0.0) {
        Point::Carried(shift)
    } else {
        Point::Unheld
    }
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

impl SceneDepth {
    /// q, in m⁻¹, of what the rig-frame direction `d` shows. A number
    /// that isn't one (a sector no bin measured, a plane at no height)
    /// reads as infinitely far, 0.
    pub fn q(&self, d: DVec3) -> f64 {
        let q = match self {
            SceneDepth::Far => 0.0,
            SceneDepth::Uniform(q) => *q,
            SceneDepth::Sectors(q) => q.get(sector(d)).copied().unwrap_or(0.0),
            SceneDepth::Ground { h_m, down } => d.normalize().dot(down.normalize()).max(0.0) / h_m,
        };
        if q.is_finite() { q } else { 0.0 }
    }
}

/// Which 15° sector of φ the rig-frame direction `d` lies in, from
/// φ = 0: 0 to 23.
pub fn sector(d: DVec3) -> usize {
    sector_of(d.y.atan2(d.x).to_degrees())
}

/// Which 15° sector of φ an azimuth of `phi_deg` degrees lies in.
pub fn sector_of(phi_deg: f64) -> usize {
    let width = 360.0 / SECTORS as f64;
    let turn = phi_deg.rem_euclid(360.0);
    // A NaN azimuth, and 360° by rounding, land in a sector all the same.
    ((turn / width) as usize).min(SECTORS - 1)
}

/// The scene direction, in the rig's frame, that track `track`'s picture
/// holds at its pixel `px` when the camera is the candidate `truth` and
/// the scene lies at `depth`: the pixel unprojected through the block of
/// `truth` whose `RigLens::track` is `track`, or `None` where that block
/// shows nothing there (a pixel outside the track's picture, or past the
/// lens model's own limit).
///
/// `Rig::unproject` is the ray from the lens's own centre, the direction
/// at q = 0, so a near scene's direction is the lens's centre plus that
/// ray at its depth, seen from the rig's origin.
///
/// A caller feeds [`predict`] by the model's tracks, `|b, px|
/// shows(candidate, depth, model.lenses[b].track, px)`, never by the
/// model's block index, which names the other track wherever the
/// candidate's binding differs from the model's.
pub fn shows(truth: &Rig, depth: &SceneDepth, track: usize, px: DVec2) -> Option<DVec3> {
    shows_at(truth, track, px, |d| depth.q(d))
}

/// [`shows`] with the depth as a function: `q_of(d)` is the inverse
/// distance, in m⁻¹, of what lies along the rig-frame direction `d`.
///
/// The direction d is the unit vector with d − q c along the lens's own
/// ray u, for the lens's centre c and q = `q_of(d)`: the inverse of
/// `Rig::ray` at that q, whatever q's sign. q is read where the ray
/// points and once more where the direction it gives points, which
/// settles it wherever q changes little over the parallax's own angle.
pub fn shows_at(
    truth: &Rig,
    track: usize,
    px: DVec2,
    q_of: impl Fn(DVec3) -> f64,
) -> Option<DVec3> {
    let b = truth.lenses.iter().position(|lens| lens.track == track)?;
    let lens = &truth.lenses[b];
    let side = f64::from(lens.side);
    let inside = |v: f64| v >= 0.0 && v < side;
    if !(inside(px.x) && inside(px.y)) {
        return None;
    }
    let u = truth.unproject(b, px)?;
    let c = lens.centre_m;
    // d = q c + s u with |d| = 1 and s > 0.
    let at = |q: f64| {
        let along = q * c.dot(u);
        let root = along * along - q * q * c.length_squared() + 1.0;
        (root > 0.0).then(|| (q * c + (root.sqrt() - along) * u).normalize())
    };
    let first = at(q_of(u))?;
    at(q_of(first))
}
