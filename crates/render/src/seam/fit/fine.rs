//! Stage F, fine (M3 plan 8.4): on the frames at rest, the relative
//! rotation, a common focal scale and the relative centre fitted to the
//! strips' shifts by Levenberg–Marquardt with a Huber loss, with the
//! depth as the clip's kind has it (the ground under a tripod, or a q
//! for each 15° sector profiled out in closed form). It returns its
//! information matrix, each parameter's standard error and the spread
//! over the disjoint frame sets.
//!
//! A fit steps on predicted fields: the strips are unwrapped once under
//! a rig, and what a candidate a step away would have measured under
//! that rig is [`predict`]'s. The model is the field a candidate shows
//! under the unwrap's rig, its Jacobian is taken once by one predict a
//! free number, and each step costs one predict more. Stage J's fits
//! ([`super::judge`]) are the same solve with fewer numbers free.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use glam::{DQuat, DVec2, DVec3};
use spherecut_sphere::fisheye::LensModel;
use spherecut_sphere::rig::{Rig, RigLens};

use super::{Cost, FitOptions, Measured, PX_PER_DEG, SECTORS};
use crate::seam::predict::{SceneDepth, predict, sector_of, shows};
use crate::seam::{BinShift, StripSpec};

/// How far a step may move a bin's predicted shift from the field its
/// strips were unwrapped under, in degrees, before the strips are
/// unwrapped again. A measured field less a predicted step is a fresh
/// unwrap's within 0.042 px at 3840² at 0.083°, under σ's floor, and
/// within 0.25 px at 0.83° (`tests/fit/engine.rs`).
pub const REUNWRAP_DEG: f64 = 0.1;

/// The Huber loss's corner, in px at 3840².
pub const HUBER_PX: f64 = 0.5;

/// σ's floor, in px at 3840²: 0.0026° across the seam and 0.0017° along.
pub const SIGMA_FLOOR_PX: f64 = 0.05;

/// The bounds of a sector's q, in m⁻¹.
pub const Q_BOUNDS: [f64; 2] = [-1.0, 3.0];

/// The share of a patch's columns that hold its texture, under which a
/// bin is taken as part sky and its weight cut ([`part_sky`]).
pub const TEXTURED_SHARE: f64 = 0.5;

/// A step whose largest change of a bin's shift is under this, in
/// degrees, ends the fit: 0.0004 px at 3840².
const SETTLED_DEG: f64 = 2e-5;

/// The most steps a fit takes from one unwrap.
pub(super) const MAX_STEPS: u32 = 12;

/// The q the depth's slope is taken at, in m⁻¹.
const Q_STEP: f64 = 0.2;

/// A lesser eigenvalue at most this share of the greater is no
/// information that way (`shifts`' own line).
const NO_INFORMATION: f64 = 1e-10;

/// What a fit counts and times: the fields predicted and the strips
/// unwrapped.
#[derive(Debug, Default)]
pub(super) struct Meter {
    predicts: AtomicU64,
    predict_ns: AtomicU64,
    unwraps: AtomicU64,
    unwrap_ns: AtomicU64,
}

impl Meter {
    fn timed<T>(count: &AtomicU64, ns: &AtomicU64, n: u64, work: impl FnOnce() -> T) -> T {
        let began = Instant::now();
        let out = work();
        count.fetch_add(n, Ordering::Relaxed);
        ns.fetch_add(
            u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        out
    }

    /// One predicted field. Fields predicted side by side add their own
    /// times, so the seconds are the predicts' and not the wall's.
    pub(super) fn predict<T>(&self, work: impl FnOnce() -> T) -> T {
        Meter::timed(&self.predicts, &self.predict_ns, 1, work)
    }

    /// `n` strips unwrapped and binned since `began`, the pair made
    /// ready for them included.
    pub(super) fn unwrapped(&self, n: usize, began: Instant) {
        self.unwraps.fetch_add(n as u64, Ordering::Relaxed);
        self.unwrap_ns.fetch_add(
            u64::try_from(began.elapsed().as_nanos()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
    }

    pub(super) fn cost(&self, wall_s: f64) -> Cost {
        let s = |ns: &AtomicU64| ns.load(Ordering::Relaxed) as f64 * 1e-9;
        Cost {
            wall_s,
            unwraps: self.unwraps.load(Ordering::Relaxed),
            unwrap_s: s(&self.unwrap_ns),
            predicts: self.predicts.load(Ordering::Relaxed),
            predict_s: s(&self.predict_ns),
        }
    }
}

/// A fit's numbers, each its place in a [`Point`]: the relative
/// rotation about the rig's X, Y and Z in degrees, the focal scale less
/// 1, lens 1's centre in canvas pixels, and 1/h of the ground in m⁻¹.
pub(super) const RX: usize = 0;
pub(super) const RY: usize = 1;
pub(super) const RZ: usize = 2;
pub(super) const SCALE: usize = 3;
pub(super) const CX: usize = 4;
pub(super) const CY: usize = 5;
pub(super) const INV_H: usize = 6;

/// Where a candidate stands from its own geometry.
pub(super) type Point = [f64; 7];

/// The forward difference each number's column of the Jacobian is
/// taken by: about 0.02° of a bin's shift each.
const STEP: Point = [0.02, 0.02, 0.02, 2e-4, 0.5, 0.5, 0.02];

/// `rig` as the candidate `at` a point from it: block 1 turned by the
/// rotation about the rig's axes, both lenses' focals scaled, and block
/// 1's centre moved by the canvas pixels, `slot_per_canvas` slot pixels
/// each. A lens that isn't Mei's keeps its focal and centre.
pub(super) fn moved(rig: &Rig, at: &Point, slot_per_canvas: f64) -> Rig {
    let turn =
        DQuat::from_scaled_axis(DVec3::new(at[RX], at[RY], at[RZ]) * std::f64::consts::PI / 180.0);
    let shift = [DVec2::ZERO, DVec2::new(at[CX], at[CY]) * slot_per_canvas];
    let lenses: [RigLens; 2] = std::array::from_fn(|b| {
        let lens = &rig.lenses[b];
        let lens_from_rig = if b == 1 {
            (lens.lens_from_rig * turn.inverse()).normalize()
        } else {
            lens.lens_from_rig
        };
        match lens.model {
            LensModel::Mei(mut mei) if at[SCALE] != 0.0 || shift[b] != DVec2::ZERO => {
                mei.fx *= 1.0 + at[SCALE];
                mei.fy *= 1.0 + at[SCALE];
                mei.cx += shift[b].x;
                mei.cy += shift[b].y;
                RigLens::new(
                    lens.track,
                    LensModel::Mei(mei),
                    lens_from_rig,
                    lens.centre_m,
                    lens.theta_max,
                    lens.side,
                )
            }
            _ => RigLens {
                lens_from_rig,
                ..*lens
            },
        }
    });
    Rig { lenses, ..*rig }
}

/// What a clip's scene is taken to be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Scene {
    /// Everything at q = 0.
    Far,
    /// The ground, a plane 1/[`INV_H`] along `down` in the rig's axes,
    /// under a far field.
    Ground { down: DVec3 },
    /// A q for each 15° sector, profiled out at every step.
    Sectors,
    /// A q for each 15° sector as [`Scene::Sectors`] has, about `q0` in
    /// m⁻¹ in place of 0: the field is the scene at `q0` all round
    /// ([`SceneDepth::Uniform`]), the depth's slope is taken from `q0` to
    /// `q0` + [`Q_STEP`], and each sector's q is `q0` and its change,
    /// held to [`Q_BOUNDS`]' -1 below and free above. Estimate
    /// distance's ([`super::distance::sector_q`]), whose strips are
    /// unwrapped at the project's q and then at its own answer, each of
    /// which may lie far from 0, where the far field a rig at that q
    /// shows can lie past the search; it holds its answer to
    /// [`Q_BOUNDS`] itself, and judges the residual a free q leaves, so
    /// that a scene nearer than the bound isn't judged by the bound's
    /// pin. Stage F's sectors stay about 0 and within [`Q_BOUNDS`].
    SectorsAbout(f64),
}

impl Scene {
    /// The q a scene of sectors takes its depth's slope at: [`Q_STEP`]
    /// for [`Scene::Sectors`], `q0` + [`Q_STEP`] for
    /// [`Scene::SectorsAbout`], and `None` for a scene without sectors.
    fn slope_at(self) -> Option<f64> {
        match self {
            Scene::Sectors => Some(Q_STEP),
            Scene::SectorsAbout(q0) => Some(q0 + Q_STEP),
            Scene::Far | Scene::Ground { .. } => None,
        }
    }

    /// The q a scene's sectors are profiled about, where it isn't 0: `q0`
    /// for [`Scene::SectorsAbout`], `None` for any other.
    fn about(self) -> Option<f64> {
        match self {
            Scene::SectorsAbout(q0) => Some(q0),
            Scene::Far | Scene::Ground { .. } | Scene::Sectors => None,
        }
    }

    /// The bounds a sector's q is held to: [`Q_BOUNDS`], and for
    /// [`Scene::SectorsAbout`] none above.
    fn q_bounds(self) -> [f64; 2] {
        match self {
            Scene::SectorsAbout(_) => [Q_BOUNDS[0], f64::INFINITY],
            Scene::Far | Scene::Ground { .. } | Scene::Sectors => Q_BOUNDS,
        }
    }
}

/// What a candidate predicts of strips unwrapped under one rig.
#[derive(Debug, Clone, Copy)]
pub(super) struct Model<'a> {
    /// The rig the strips were unwrapped under.
    pub under: &'a Rig,
    /// The candidate's rig at no move.
    pub truth: &'a Rig,
    pub spec: &'a StripSpec,
    pub scene: Scene,
    pub slot_per_canvas: f64,
}

impl Model<'_> {
    /// The field the candidate at `at` shows under the unwrap's rig, its
    /// scene at `depth`: one predict.
    pub(super) fn field_at(&self, at: &Point, depth: &SceneDepth, meter: &Meter) -> Vec<BinShift> {
        let truth = moved(self.truth, at, self.slot_per_canvas);
        meter.predict(|| {
            predict(self.under, self.spec, |b, px| {
                shows(&truth, depth, self.under.lenses[b].track, px)
            })
        })
    }

    /// The field at the model's own scene, the sectors' q apart: about
    /// their `q0` for [`Scene::SectorsAbout`].
    pub(super) fn field(&self, at: &Point, meter: &Meter) -> Vec<BinShift> {
        let depth = match self.scene {
            Scene::Far | Scene::Sectors => SceneDepth::Far,
            Scene::SectorsAbout(q0) => SceneDepth::Uniform(q0),
            Scene::Ground { down } => SceneDepth::Ground {
                h_m: 1.0 / at[INV_H],
                down,
            },
        };
        self.field_at(at, &depth, meter)
    }
}

/// A 2 × 2 symmetric matrix, rows and columns across then along.
type M2 = [[f64; 2]; 2];

fn quad(w: &M2, a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * (w[0][0] * b[0] + w[0][1] * b[1]) + a[1] * (w[1][0] * b[0] + w[1][1] * b[1])
}

/// A symmetric matrix's eigenvalues, the greater first, and the greater
/// one's unit eigenvector.
fn eigen(w: &M2) -> ([f64; 2], [f64; 2]) {
    let (sum, diff) = (w[0][0] + w[1][1], w[0][0] - w[1][1]);
    let spread = diff.hypot(2.0 * w[0][1]);
    let angle = 0.5 * (2.0 * w[0][1]).atan2(diff);
    (
        [0.5 * (sum + spread), 0.5 * (sum - spread)],
        [angle.cos(), angle.sin()],
    )
}

/// Whether a weight informs one direction alone: a line's.
fn is_line(values: [f64; 2]) -> bool {
    values[1] <= NO_INFORMATION * values[0]
}

/// `r` as far as `w` informs it: whole where it informs both ways, and
/// its part across the line where it informs one.
fn informed(w: &M2, r: [f64; 2]) -> [f64; 2] {
    let (values, e) = eigen(w);
    if is_line(values) {
        let along = r[0] * e[0] + r[1] * e[1];
        [along * e[0], along * e[1]]
    } else {
        r
    }
}

/// A shift's length in px at 3840².
pub(super) fn px(r: [f64; 2]) -> f64 {
    (r[0] * PX_PER_DEG[0]).hypot(r[1] * PX_PER_DEG[1])
}

/// A bin's sums over its frames' rows, as [`Fit::stats`] and
/// [`Fit::scatter`] take them: Σ s, Σ s r and Σ s² v, for s a row's
/// Huber weight times its weight's trace, r its residual as far as its
/// weight informs it ([`informed`]) and v that residual's variance in
/// px² at 3840² for a noise's scale of 1; and whether any row informs
/// both ways.
///
/// Each row's variance is its own, along the directions its weight
/// informs: a line's has no part along it, since a line's residual
/// has none. The summed weight of a bin's lines would hold one: a
/// line's direction turns by hundredths of a degree from frame to
/// frame, the sum then misses [`is_line`]'s test, and the inverse of
/// what the turning leaves along the lines (a millionth of what lies
/// across) put hundreds of pixels on a bin's error that its residual
/// can't hold (`a_bin_of_lines_has_the_error_its_lines_give`).
#[derive(Debug, Clone, Copy, Default)]
struct BinSum {
    s: f64,
    r: [f64; 2],
    s2v: f64,
    both_ways: bool,
}

impl BinSum {
    /// One row's residual `r`, of weight `w` and Huber weight `huber`.
    /// A row of no weight adds nothing.
    fn add(&mut self, huber: f64, w: &M2, r: [f64; 2]) {
        let s = huber * (w[0][0] + w[1][1]);
        if s.is_nan() || s <= 0.0 {
            return;
        }
        let r = informed(w, r);
        let (values, e) = eigen(w);
        let line = is_line(values);
        let mut v = px(e).powi(2) / (huber * values[0]);
        if !line {
            v += px([-e[1], e[0]]).powi(2) / (huber * values[1]);
        }
        self.s += s;
        self.r = [self.r[0] + s * r[0], self.r[1] + s * r[1]];
        self.s2v += s * s * v;
        self.both_ways |= !line;
    }

    /// The bin's mean residual over its frames; `None` with no weight.
    fn mean(&self) -> Option<[f64; 2]> {
        (self.s > 0.0).then(|| [self.r[0] / self.s, self.r[1] / self.s])
    }

    /// The degrees of freedom the bin's mean takes up: one where each
    /// row is a line, and two where any informs both ways.
    fn directions(&self) -> f64 {
        if self.both_ways { 2.0 } else { 1.0 }
    }

    /// The standard error of the bin's mean, in px at 3840², for the
    /// noise's scale `scatter`: √(scatter Σ s² v) / Σ s.
    fn se_px(&self, scatter: f64) -> f64 {
        (scatter * self.s2v).sqrt() / self.s
    }
}

/// What a bin part sky keeps of its weight: 1 where texture holds at
/// least [`TEXTURED_SHARE`] of its columns, and the square of the share
/// over that below it. Such a bin's information overstates its shift
/// (`BinShift::info`): with texture over a fifth of its columns it
/// measures up to three times worse, and this leaves it 0.16 of its
/// weight.
pub fn part_sky(textured: f64) -> f64 {
    if textured.is_finite() {
        (textured / TEXTURED_SHARE).clamp(0.0, 1.0).powi(2)
    } else {
        1.0
    }
}

/// One frame's bin as a fit takes it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Row {
    /// The frame, by its place among the frames at rest.
    pub frame: usize,
    pub bin: usize,
    /// The measured shift, in degrees.
    shift: [f64; 2],
    /// Its weight: the information over the mismatch.
    weight: M2,
}

/// The measured bins a class is fitted to.
#[derive(Debug, Clone)]
pub(super) struct Data {
    pub rows: Vec<Row>,
    /// Each frame's set.
    pub sets: Vec<usize>,
    pub n_sets: usize,
    /// Each bin's φ, in degrees.
    pub phi_deg: Vec<f64>,
}

impl Data {
    /// The rows of `frames`' bins that a fit reads: those with
    /// information, less the bins `keep` leaves out (the nadir's), those
    /// under the NCC gate and those under the dark floor. A row's weight
    /// is its information over its mismatch, 2 (1 − NCC) floored, times
    /// [`part_sky`]; under `flat_weights` it is its information alone.
    pub(super) fn new(
        frames: &[Vec<Measured>],
        sets: &[usize],
        n_sets: usize,
        keep: &[bool],
        opts: &FitOptions,
    ) -> Data {
        let mut rows = Vec::new();
        for (frame, bins) in frames.iter().enumerate() {
            for (bin, m) in bins.iter().enumerate() {
                let b = &m.bin;
                let gated = opts.ncc_gate.is_some_and(|gate| b.ncc < gate);
                let dark = opts
                    .dark_floor
                    .is_some_and(|floor| m.mean.iter().any(|mean| *mean < floor));
                if !b.informed() || !keep.get(bin).copied().unwrap_or(false) || gated || dark {
                    continue;
                }
                let scale = if opts.test.flat_weights {
                    1.0
                } else {
                    part_sky(m.textured) / (2.0 * (1.0 - b.ncc)).max(opts.mismatch_floor)
                };
                let cross = 0.5 * (b.info[0][1] + b.info[1][0]) * scale;
                rows.push(Row {
                    frame,
                    bin,
                    shift: [b.across_deg, b.along_deg],
                    weight: [[b.info[0][0] * scale, cross], [cross, b.info[1][1] * scale]],
                });
            }
        }
        let phi_deg = frames
            .first()
            .map(|bins| bins.iter().map(|m| m.bin.phi_deg).collect())
            .unwrap_or_default();
        Data {
            rows,
            sets: sets.to_vec(),
            n_sets,
            phi_deg,
        }
    }
}

/// A row's residual at one point of a fit.
struct Left {
    frame: usize,
    bin: usize,
    r: [f64; 2],
    weight: M2,
    /// The Huber loss's weight: 1 inside the corner.
    huber: f64,
}

/// The rows' residuals at one field, with each sector's profiled q.
struct Residuals {
    left: Vec<Left>,
    /// Each sector's q; NaN for a sector with no row, and where the
    /// scene has no sectors.
    q: [f64; SECTORS],
    /// Whether each sector's q lies inside its bounds, and so is free.
    free: [bool; SECTORS],
    /// What the rows the field can't be read at count in the cost, and
    /// the degrees of freedom they would inform ([`Fit::past`]).
    past: [f64; 2],
}

/// The normal equations at one point, the free sectors' q profiled out.
struct System {
    a: Vec<f64>,
    g: Vec<f64>,
    /// The Huber cost over the degrees of freedom the rows inform, the
    /// rows past the search among them ([`Fit::past`]).
    cost: f64,
}

/// What a fit found.
#[derive(Debug, Clone)]
pub(super) struct Solved {
    pub at: Point,
    /// Each sector's q, in m⁻¹; NaN without one.
    pub q: [f64; SECTORS],
    /// The free numbers' covariance, row by row: the inverse of JᵀWJ
    /// after the profiling, times the noise's scale ([`Fit::scatter`]);
    /// NaN where no bin has a second frame.
    pub covariance: Vec<f64>,
    /// Each free number's standard error (NaN with the covariance), its
    /// standard deviation over the sets, and σ's floor in its own unit.
    pub se: Vec<f64>,
    pub spread: Vec<f64>,
    pub floor: Vec<f64>,
    pub stats: Stats,
    /// The largest change of a bin's predicted shift from the field the
    /// Jacobian was taken at, the unwrap's own, in degrees.
    pub moved_deg: f64,
}

impl Solved {
    /// σ of free number `i`: the larger of its standard error and its
    /// spread, and never under the floor.
    pub(super) fn sigma(&self, i: usize) -> f64 {
        let or_0 = |x: f64| if x.is_finite() { x } else { 0.0 };
        or_0(self.se[i])
            .max(or_0(self.spread[i]))
            .max(self.floor[i])
    }
}

/// What a fit leaves.
#[derive(Debug, Clone)]
pub(super) struct Stats {
    /// The median over the bins of the length of the bin's mean
    /// residual over its frames, in px at 3840², and of its along-seam
    /// part alone.
    pub median_px: f64,
    pub along_px: f64,
    /// The same medians on each set's frames.
    pub set_px: Vec<f64>,
    pub set_along_px: Vec<f64>,
    /// The median over the bins of the standard error of the bin's mean
    /// residual, in px at 3840²; NaN where no bin has a second frame.
    pub se_px: f64,
    /// Each sector's mean residual across the seam, in degrees.
    pub sector_across_deg: Vec<f64>,
    /// How many bins the fit read, and how many of them within 45° of
    /// φ = 0° and of φ = 180°.
    pub bins: usize,
    pub side_bins: [usize; 2],
}

impl Stats {
    /// These with no residual: what a fit past the search leaves.
    pub(super) fn unread(self) -> Stats {
        let none = |of: Vec<f64>| vec![f64::NAN; of.len()];
        Stats {
            median_px: f64::NAN,
            along_px: f64::NAN,
            set_px: none(self.set_px),
            set_along_px: none(self.set_along_px),
            ..self
        }
    }

    /// The larger of the spread of the residual over the sets and its
    /// standard error, and never under the floor: the rule's σ, in px
    /// at 3840².
    pub(super) fn sigma_px(&self) -> f64 {
        let or_0 = |x: f64| if x.is_finite() { x } else { 0.0 };
        or_0(deviation(&self.set_px))
            .max(or_0(self.se_px))
            .max(SIGMA_FLOOR_PX)
    }
}

/// How far two fields lie apart on the bins `read` holds: the root mean
/// square of their difference, in px at 3840², over the bins where both
/// hold a shift; its along-seam part alone with `along`. NaN where no
/// bin holds both.
pub(super) fn fields_apart_px(a: &[BinShift], b: &[BinShift], read: &[bool], along: bool) -> f64 {
    let squares: Vec<f64> = a
        .iter()
        .zip(b)
        .zip(read)
        .filter(|((a, b), read)| **read && a.valid && b.valid)
        .map(|((a, b), _)| {
            let r = [a.across_deg - b.across_deg, a.along_deg - b.along_deg];
            if along {
                (r[1] * PX_PER_DEG[1]).powi(2)
            } else {
                px(r).powi(2)
            }
        })
        .filter(|square| square.is_finite())
        .collect();
    if squares.is_empty() {
        f64::NAN
    } else {
        (squares.iter().sum::<f64>() / squares.len() as f64).sqrt()
    }
}

/// The sample standard deviation of the finite numbers of `values`; NaN
/// with fewer than two.
pub(super) fn deviation(values: &[f64]) -> f64 {
    let finite: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if finite.len() < 2 {
        return f64::NAN;
    }
    let n = finite.len() as f64;
    let mean = finite.iter().sum::<f64>() / n;
    (finite.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt()
}

/// The median of the finite numbers of `values`; NaN with none.
pub(super) fn median(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut finite: Vec<f64> = values.into_iter().filter(|v| v.is_finite()).collect();
    finite.sort_by(f64::total_cmp);
    match finite.len() {
        0 => f64::NAN,
        n if n % 2 == 1 => finite[n / 2],
        n => 0.5 * (finite[n / 2 - 1] + finite[n / 2]),
    }
}

/// `a x = b` for a symmetric `a` of `n` rows, by Gauss–Jordan with
/// partial pivoting on the system scaled to a unit diagonal; `None`
/// where a pivot is no information beside the diagonal.
fn solve(a: &[f64], b: &[f64], n: usize) -> Option<Vec<f64>> {
    let scale: Vec<f64> = (0..n).map(|i| a[i * n + i].abs().sqrt()).collect();
    if scale.iter().any(|s| !(*s > 0.0 && s.is_finite())) {
        return None;
    }
    let mut m: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            let mut row: Vec<f64> = (0..n)
                .map(|j| a[i * n + j] / (scale[i] * scale[j]))
                .collect();
            row.push(b[i] / scale[i]);
            row
        })
        .collect();
    for col in 0..n {
        let pivot = (col..n).max_by(|i, j| m[*i][col].abs().total_cmp(&m[*j][col].abs()))?;
        // A pivot that isn't a number is no pivot.
        if m[pivot][col].is_nan() || m[pivot][col].abs() <= 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        let lead = m[col].clone();
        for (i, row) in m.iter_mut().enumerate() {
            if i != col {
                let factor = row[col] / lead[col];
                for (x, l) in row.iter_mut().zip(&lead) {
                    *x -= factor * l;
                }
            }
        }
    }
    Some((0..n).map(|i| m[i][n] / m[i][i] / scale[i]).collect())
}

/// The inverse of a symmetric `a` of `n` rows, row by row; `None` where
/// [`solve`] finds none.
fn inverse(a: &[f64], n: usize) -> Option<Vec<f64>> {
    let mut out = vec![0.0; n * n];
    for col in 0..n {
        let unit: Vec<f64> = (0..n).map(|i| f64::from(u8::from(i == col))).collect();
        for (row, x) in solve(a, &unit, n)?.into_iter().enumerate() {
            out[row * n + col] = x;
        }
    }
    Some(out)
}

/// A fit of one candidate to one unwrap: the model, the rows, the free
/// numbers and the Jacobian of the model's field in them.
pub(super) struct Fit<'a> {
    pub model: Model<'a>,
    data: &'a Data,
    opts: &'a FitOptions,
    /// The free numbers, by their places in a [`Point`].
    pub free: Vec<usize>,
    /// The field the Jacobian was taken at: the unwrap's own, for the
    /// candidate the strips were unwrapped under.
    origin: Vec<BinShift>,
    /// This candidate's field at a point already predicted, which a
    /// solve from that point starts on.
    known: Option<(Point, Vec<BinShift>)>,
    /// Each free number's column: the change of each bin's shift for
    /// one unit of it. NaN where a predict held no shift.
    columns: Vec<Vec<[f64; 2]>>,
    /// Each bin's shift for one m⁻¹ of q, where the scene has sectors.
    slope: Vec<[f64; 2]>,
}

/// The difference of two fields over `step`, bin by bin; NaN where
/// either holds no shift.
fn slope_of(stepped: &[BinShift], origin: &[BinShift], step: f64) -> Vec<[f64; 2]> {
    stepped
        .iter()
        .zip(origin)
        .map(|(s, o)| {
            if s.valid && o.valid {
                [
                    (s.across_deg - o.across_deg) / step,
                    (s.along_deg - o.along_deg) / step,
                ]
            } else {
                [f64::NAN; 2]
            }
        })
        .collect()
}

impl<'a> Fit<'a> {
    /// A fit with its Jacobian taken at `at`, which for the candidate
    /// the strips were unwrapped under is the unwrap's rig: one predict
    /// for the field there, one for each free number and, with sectors,
    /// one for the depth's slope, side by side.
    pub(super) fn new(
        model: Model<'a>,
        data: &'a Data,
        opts: &'a FitOptions,
        free: &[usize],
        at: &Point,
        meter: &Meter,
    ) -> Fit<'a> {
        let origin = model.field(at, meter);
        let (stepped, near) = std::thread::scope(|s| {
            let columns: Vec<_> = free
                .iter()
                .map(|&j| {
                    s.spawn(move || {
                        let mut to = *at;
                        to[j] += STEP[j];
                        model.field(&to, meter)
                    })
                })
                .collect();
            let near = model
                .scene
                .slope_at()
                .map(|q| s.spawn(move || model.field_at(at, &SceneDepth::Uniform(q), meter)));
            let join = |h: std::thread::ScopedJoinHandle<'_, Vec<BinShift>>| {
                h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
            };
            (
                columns.into_iter().map(join).collect::<Vec<_>>(),
                near.map(join),
            )
        });
        let columns = free
            .iter()
            .zip(&stepped)
            .map(|(&j, field)| slope_of(field, &origin, STEP[j]))
            .collect();
        let slope = match near {
            Some(near) => slope_of(&near, &origin, Q_STEP),
            None => Vec::new(),
        };
        Fit {
            model,
            data,
            opts,
            free: free.to_vec(),
            known: Some((*at, origin.clone())),
            origin,
            columns,
            slope,
        }
    }

    /// A fit of another candidate, `truth` in `scene`, to the same
    /// unwrap, with a Jacobian of its own taken at `at`: as many
    /// predicts as [`Fit::new`] takes. It is what a candidate that
    /// [`Fit::solve`] fits needs wherever its rig isn't this fit's with
    /// other numbers ([`Fit::with`]).
    pub(super) fn own<'b>(
        &'b self,
        truth: &'b Rig,
        scene: Scene,
        at: &Point,
        meter: &Meter,
    ) -> Fit<'b> {
        let model = Model {
            truth,
            scene,
            ..self.model
        };
        Fit::new(model, self.data, self.opts, &self.free, at, meter)
    }

    /// A fit of another candidate, `truth` in `scene`, to the same
    /// unwrap, with the numbers `free` of this fit's free, on this fit's
    /// Jacobian: the candidates are within the search of each other,
    /// and each step still predicts the candidate's own field. With
    /// sectors, a candidate whose lenses' centres aren't this fit's has
    /// a depth's slope of its own, taken at `at`: two predicts.
    ///
    /// The columns are this fit's candidate's: the change of the field
    /// for a turn of its block 1 about its rig's axes, and for a move
    /// of its block 1's centre. A candidate whose rig's axes lie a
    /// quarter or a half turn about Z from them (a twin's), or whose
    /// block 1 is the other track (the other binding's), has the
    /// tilts' and the centre's columns the other way round or about.
    /// The columns still span what its own would, so
    /// [`Fit::solve_linear`], which steps by them alone, leaves it the
    /// residual its own would and ranks it; its numbers there are in
    /// this fit's axes, and nothing reads them. [`Fit::solve`], whose
    /// steps predict the candidate's own field, would step uphill: it
    /// is for this fit's own candidate with other numbers free, and
    /// any other takes [`Fit::own`].
    pub(super) fn with<'b>(
        &'b self,
        truth: &'b Rig,
        scene: Scene,
        free: &[usize],
        at: &Point,
        meter: &Meter,
    ) -> Fit<'b> {
        self.with_by(truth, scene, free, at, false, meter)
    }

    /// [`Fit::with`], with the depth's slope taken at `at` whatever the
    /// candidate's centres: two predicts where the scene has sectors.
    /// This fit's slope is its own candidate's where its Jacobian was
    /// taken. A candidate read degrees of tilt from there, or under
    /// another reading of the lens, looks along other directions at the
    /// seam, and its parallax for a q is a few hundredths of this
    /// fit's away: at 1.5 m, where the parallax is 1.2°, the borrowed
    /// slope leaves the camera's own geometry most of a pixel.
    pub(super) fn with_own_slope<'b>(
        &'b self,
        truth: &'b Rig,
        scene: Scene,
        free: &[usize],
        at: &Point,
        meter: &Meter,
    ) -> Fit<'b> {
        self.with_by(truth, scene, free, at, true, meter)
    }

    fn with_by<'b>(
        &'b self,
        truth: &'b Rig,
        scene: Scene,
        free: &[usize],
        at: &Point,
        own_slope: bool,
        meter: &Meter,
    ) -> Fit<'b> {
        let model = Model {
            truth,
            scene,
            ..self.model
        };
        let free: Vec<usize> = free
            .iter()
            .copied()
            .filter(|j| self.free.contains(j))
            .collect();
        let columns = free
            .iter()
            .filter_map(|j| self.free.iter().position(|mine| mine == j))
            .map(|i| self.columns[i].clone())
            .collect();
        let same_candidate = *truth == *self.model.truth && scene == self.model.scene;
        let same_centres = [0, 1].map(|b| truth.lenses[b].centre_m)
            == [0, 1].map(|b| self.model.truth.lenses[b].centre_m);
        let mut known = self.known.clone().filter(|_| same_candidate);
        let slope = if let Some(slope_at) = scene.slope_at() {
            if same_centres && !self.slope.is_empty() && !own_slope && scene == self.model.scene {
                self.slope.clone()
            } else {
                let far = model.field(at, meter);
                let near = model.field_at(at, &SceneDepth::Uniform(slope_at), meter);
                let slope = slope_of(&near, &far, Q_STEP);
                known = Some((*at, far));
                slope
            }
        } else {
            Vec::new()
        };
        Fit {
            model,
            data: self.data,
            opts: self.opts,
            free,
            origin: self.origin.clone(),
            known,
            columns,
            slope,
        }
    }

    /// Whether bin `b` can be read at `field`: the model holds a shift
    /// there inside the search, and the Jacobian a slope.
    fn live(&self, field: &[BinShift], b: usize) -> bool {
        let f = &field[b];
        let search = self.model.spec.search_deg;
        f.valid
            && f.across_deg.abs() <= search
            && f.along_deg.abs() <= search
            && self
                .columns
                .iter()
                .all(|c| c[b][0].is_finite() && c[b][1].is_finite())
            && self
                .slope
                .get(b)
                .is_none_or(|d| d[0].is_finite() && d[1].is_finite())
    }

    /// Whether each bin is one the fit's rows are of: one its strips
    /// inform.
    pub(super) fn read_bins(&self) -> Vec<bool> {
        let mut held = vec![false; self.data.phi_deg.len()];
        for row in &self.data.rows {
            if let Some(held) = held.get_mut(row.bin) {
                *held = true;
            }
        }
        held
    }

    /// How many bins the fit's rows are of.
    pub(super) fn bins(&self) -> usize {
        self.read_bins().iter().filter(|held| **held).count()
    }

    /// The Huber loss of a residual `length` px long, over its square: 1
    /// inside the corner.
    fn loss(&self, length: f64) -> f64 {
        if self.opts.test.no_huber || length <= HUBER_PX {
            1.0
        } else {
            (2.0 * HUBER_PX * length - HUBER_PX * HUBER_PX) / (length * length)
        }
    }

    /// What a row of weight `w` counts in the cost at a field its bin
    /// can't be read at ([`Fit::live`]), and the degrees of freedom it
    /// would inform: the loss of a residual as long as the search each
    /// way the row informs. Such a row has no residual, and left out of
    /// the cost it would make the cost fall with every bin a step
    /// carries past the search: on a candidate that nothing fits, the
    /// steps then end on the few bins they can fit exactly (beside a
    /// wall, where the tilts and each sector's q are free, on one bin of
    /// sixty at 10⁻¹⁵ px), and the candidate ranks first for it.
    fn past(&self, w: &M2) -> [f64; 2] {
        let search = self.model.spec.search_deg;
        let (values, e) = eigen(w);
        let (r, nu) = if is_line(values) {
            ([search * e[0], search * e[1]], 1.0)
        } else {
            ([search * (e[0] - e[1]), search * (e[1] + e[0])], 2.0)
        };
        [self.loss(px(r)) * quad(w, r, r), nu]
    }

    /// The Huber weight of a residual: 1 inside the corner, and the
    /// corner over the residual's length past it.
    fn huber(&self, w: &M2, r: [f64; 2]) -> f64 {
        let length = px(informed(w, r));
        if self.opts.test.no_huber || length <= HUBER_PX {
            1.0
        } else {
            HUBER_PX / length
        }
    }

    /// The rows' residuals at `field`, on `set`'s frames or on all:
    /// measured less predicted, less each sector's q times the depth's
    /// slope, with q profiled in closed form under the Huber weights.
    fn residuals(&self, field: &[BinShift], set: Option<usize>) -> Residuals {
        let live: Vec<bool> = (0..field.len()).map(|b| self.live(field, b)).collect();
        let reads = |row: &&Row| live.get(row.bin).copied().unwrap_or(false);
        let of_set = |row: &&Row| set.is_none_or(|s| self.data.sets[row.frame] == s);
        let mut past = [0.0; 2];
        if !self.opts.test.past_free {
            for row in self.data.rows.iter().filter(of_set) {
                if !reads(&row) {
                    let [charge, nu] = self.past(&row.weight);
                    past = [past[0] + charge, past[1] + nu];
                }
            }
        }
        let mut left: Vec<Left> = self
            .data
            .rows
            .iter()
            .filter(reads)
            .filter(of_set)
            .map(|row| {
                let f = &field[row.bin];
                let r = [row.shift[0] - f.across_deg, row.shift[1] - f.along_deg];
                Left {
                    frame: row.frame,
                    bin: row.bin,
                    r,
                    weight: row.weight,
                    huber: 1.0,
                }
            })
            .collect();
        let mut q = [f64::NAN; SECTORS];
        let mut free = [false; SECTORS];
        let sector = |bin: usize| sector_of(self.data.phi_deg[bin]);
        if self.slope.is_empty() {
            for l in &mut left {
                l.huber = self.huber(&l.weight, l.r);
            }
            return Residuals {
                left,
                q,
                free,
                past,
            };
        }
        // About q0 a sector's q is q0 and the change its rows ask for,
        // and its rows are left the change times the slope; about 0 the
        // change is the q.
        let about = self.model.scene.about();
        let from = |change: f64| about.map_or(change, |q0| q0 + change);
        let change = |q: f64| about.map_or(q, |q0| q - q0);
        let [lo, hi] = self.model.scene.q_bounds();
        // The q that makes each sector's rows least, under the Huber
        // weights of the residuals it leaves: a few passes settle them.
        for _ in 0..4 {
            let (mut num, mut den) = ([0.0; SECTORS], [0.0; SECTORS]);
            for l in &left {
                let (s, d) = (sector(l.bin), self.slope[l.bin]);
                num[s] += l.huber * quad(&l.weight, d, l.r);
                den[s] += l.huber * quad(&l.weight, d, d);
            }
            for s in 0..SECTORS {
                if den[s] > 0.0 {
                    let best = from(num[s] / den[s]);
                    q[s] = best.clamp(lo, hi);
                    free[s] = best > lo && best < hi;
                }
            }
            for l in &mut left {
                let (s, d) = (sector(l.bin), self.slope[l.bin]);
                let dq = change(q[s]);
                let r = [l.r[0] - dq * d[0], l.r[1] - dq * d[1]];
                l.huber = self.huber(&l.weight, r);
            }
        }
        for l in &mut left {
            let (s, d) = (sector(l.bin), self.slope[l.bin]);
            let dq = change(q[s]);
            l.r = [l.r[0] - dq * d[0], l.r[1] - dq * d[1]];
        }
        Residuals {
            left,
            q,
            free,
            past,
        }
    }

    /// The normal equations of `left` in the free numbers, with each
    /// free sector's q taken out by its Schur complement.
    fn system(&self, residuals: &Residuals) -> System {
        let n = self.free.len();
        let (mut a, mut g) = (vec![0.0; n * n], vec![0.0; n]);
        let [mut cost, mut rows_nu] = residuals.past;
        // Each sector's Σ DᵀWD, Σ JᵀWD and Σ DᵀWr.
        let mut within = vec![(0.0, vec![0.0; n], 0.0); SECTORS];
        for l in &residuals.left {
            let w = &l.weight;
            let square = quad(w, l.r, l.r);
            cost += self.loss(px(informed(w, l.r))) * square;
            rows_nu += if is_line(eigen(w).0) { 1.0 } else { 2.0 };
            for i in 0..n {
                let ji = self.columns[i][l.bin];
                g[i] += l.huber * quad(w, ji, l.r);
                for j in 0..n {
                    a[i * n + j] += l.huber * quad(w, ji, self.columns[j][l.bin]);
                }
            }
            if let Some(d) = self.slope.get(l.bin) {
                let s = sector_of(self.data.phi_deg[l.bin]);
                within[s].0 += l.huber * quad(w, *d, *d);
                within[s].2 += l.huber * quad(w, *d, l.r);
                for i in 0..n {
                    within[s].1[i] += l.huber * quad(w, self.columns[i][l.bin], *d);
                }
            }
        }
        for (s, (dd, jd, dr)) in within.iter().enumerate() {
            if residuals.free[s] && *dd > 0.0 {
                for i in 0..n {
                    g[i] -= jd[i] * dr / dd;
                    for j in 0..n {
                        a[i * n + j] -= jd[i] * jd[j] / dd;
                    }
                }
            }
        }
        System {
            a,
            g,
            cost: if rows_nu > 0.0 {
                cost / rows_nu
            } else {
                f64::INFINITY
            },
        }
    }

    /// The largest change of a bin's shift that `delta` of the free
    /// numbers makes, by the Jacobian, in degrees.
    fn reach(&self, delta: &[f64]) -> f64 {
        (0..self.origin.len())
            .map(|b| {
                let change = |axis: usize| -> f64 {
                    self.columns
                        .iter()
                        .zip(delta)
                        .map(|(c, d)| c[b][axis] * d)
                        .sum()
                };
                change(0).hypot(change(1))
            })
            .filter(|c| c.is_finite())
            .fold(0.0, f64::max)
    }

    /// `field` after `delta` of the free numbers, by the Jacobian.
    fn stepped(&self, field: &[BinShift], delta: &[f64]) -> Vec<BinShift> {
        let mut out = field.to_vec();
        for (b, bin) in out.iter_mut().enumerate() {
            for (column, d) in self.columns.iter().zip(delta) {
                bin.across_deg += column[b][0] * d;
                bin.along_deg += column[b][1] * d;
            }
            bin.valid = bin.valid && bin.across_deg.is_finite() && bin.along_deg.is_finite();
        }
        out
    }

    /// The fit from `start`, by Levenberg–Marquardt on the Huber cost
    /// with the Jacobian held: each step costs one predict, of the
    /// field at the point it tries, and at most `max_steps` are tried.
    pub(super) fn solve(&self, start: &Point, max_steps: u32, meter: &Meter) -> Solved {
        self.solve_by(start, max_steps, false, meter)
    }

    /// [`Fit::solve`] with each step's field taken from the Jacobian
    /// instead of predicted: one predict in all, for a candidate that
    /// moves little or that only has to be ranked.
    pub(super) fn solve_linear(&self, start: &Point, meter: &Meter) -> Solved {
        self.solve_by(start, MAX_STEPS, true, meter)
    }

    fn solve_by(&self, start: &Point, max_steps: u32, linear: bool, meter: &Meter) -> Solved {
        let n = self.free.len();
        let mut at = *start;
        let mut field = match &self.known {
            Some((point, field)) if point == start => field.clone(),
            _ => self.model.field(&at, meter),
        };
        let mut residuals = self.residuals(&field, None);
        let mut system = self.system(&residuals);
        let (mut lambda, mut steps) = (1e-3, 0);
        while n > 0 && steps < max_steps {
            let mut damped = system.a.clone();
            for i in 0..n {
                damped[i * n + i] *= 1.0 + lambda;
            }
            let Some(delta) = solve(&damped, &system.g, n) else {
                break;
            };
            let reach = self.reach(&delta);
            if reach.is_nan() || reach < SETTLED_DEG {
                break;
            }
            let mut to = at;
            for (j, d) in self.free.iter().zip(&delta) {
                to[*j] += d;
            }
            let tried = if linear {
                self.stepped(&field, &delta)
            } else {
                self.model.field(&to, meter)
            };
            let tried_residuals = self.residuals(&tried, None);
            let tried_system = self.system(&tried_residuals);
            steps += 1;
            if tried_system.cost < system.cost {
                (at, field, residuals, system) = (to, tried, tried_residuals, tried_system);
                lambda = (lambda / 5.0).max(1e-9);
            } else {
                lambda *= 10.0;
                if lambda > 1e6 || reach < 10.0 * SETTLED_DEG {
                    break;
                }
            }
        }
        let scatter = self.scatter(&residuals);
        let covariance: Vec<f64> = match inverse(&system.a, n) {
            Some(inverse) => inverse.iter().map(|x| x * scatter).collect(),
            None => vec![f64::NAN; n * n],
        };
        // Each set's own fit, as one step from the whole fit's point.
        let per_set: Vec<Option<Vec<f64>>> = (0..self.data.n_sets)
            .map(|set| {
                let system = self.system(&self.residuals(&field, Some(set)));
                solve(&system.a, &system.g, n)
            })
            .collect();
        let spread = (0..n)
            .map(|i| {
                let values: Vec<f64> = per_set.iter().flatten().map(|delta| delta[i]).collect();
                deviation(&values)
            })
            .collect();
        let floor = self
            .columns
            .iter()
            .map(|column| {
                let steepest = column.iter().map(|c| px(*c)).filter(|c| c.is_finite());
                SIGMA_FLOOR_PX / steepest.fold(f64::MIN_POSITIVE, f64::max)
            })
            .collect();
        let moved_deg = field
            .iter()
            .zip(&self.origin)
            .filter(|(f, o)| f.valid && o.valid)
            .map(|(f, o)| (f.across_deg - o.across_deg).hypot(f.along_deg - o.along_deg))
            .fold(0.0, f64::max);
        Solved {
            at,
            q: residuals.q,
            se: (0..n).map(|i| covariance[i * n + i].sqrt()).collect(),
            covariance,
            spread,
            floor,
            stats: self.stats(&residuals, scatter),
            moved_deg,
        }
    }

    /// The noise's scale: the weighted mean square of the rows'
    /// residuals about each bin's own mean over its frames, over the
    /// degrees of freedom that leaves. What the model leaves in every
    /// frame alike (a depth it doesn't hold, a lens it has wrong) is no
    /// part of it: σ measures the noise, and the rule's allowance and
    /// the residual floor are for the rest. Where no bin has a second
    /// frame the noise isn't measured, and the scale is NaN: one
    /// frame's residuals about the fit can't be told from what the
    /// model leaves, and a scale taken from them would let a class that
    /// fits badly pass condition 1 for fitting badly. The standard
    /// errors are then NaN and σ is its floor.
    fn scatter(&self, residuals: &Residuals) -> f64 {
        let mut sums = vec![BinSum::default(); self.data.phi_deg.len()];
        for l in &residuals.left {
            sums[l.bin].add(l.huber, &l.weight, l.r);
        }
        let (mut square, mut nu) = (0.0, 0.0);
        for l in &residuals.left {
            if let Some(mean) = sums[l.bin].mean() {
                let r = informed(&l.weight, l.r);
                let off = [r[0] - mean[0], r[1] - mean[1]];
                square += l.huber * quad(&l.weight, off, off);
                nu += if is_line(eigen(&l.weight).0) {
                    1.0
                } else {
                    2.0
                };
            }
        }
        for sum in &sums {
            if sum.s > 0.0 {
                nu -= sum.directions();
            }
        }
        if nu > 0.0 { square / nu } else { f64::NAN }
    }

    /// What `residuals` leave, bin by bin: each bin's mean residual over
    /// its frames, weighted by each frame's information and as far as
    /// it informs it.
    fn stats(&self, residuals: &Residuals, scatter: f64) -> Stats {
        let bins = self.data.phi_deg.len();
        let mut whole = vec![BinSum::default(); bins];
        let mut by_set = vec![vec![BinSum::default(); bins]; self.data.n_sets];
        for l in &residuals.left {
            let set = self.data.sets[l.frame];
            whole[l.bin].add(l.huber, &l.weight, l.r);
            by_set[set][l.bin].add(l.huber, &l.weight, l.r);
        }
        let means: Vec<Option<[f64; 2]>> = whole.iter().map(BinSum::mean).collect();
        let se_px = median(
            whole
                .iter()
                .filter(|sum| sum.s > 0.0)
                .map(|sum| sum.se_px(scatter)),
        );
        let mut sectors = vec![(0.0, 0.0); SECTORS];
        let mut side_bins = [0; 2];
        for (b, sum) in whole.iter().enumerate() {
            let Some(mean) = sum.mean() else { continue };
            let phi = self.data.phi_deg[b];
            let s = sector_of(phi);
            sectors[s] = (sectors[s].0 + sum.s * mean[0], sectors[s].1 + sum.s);
            for (side, centre) in [0.0, 180.0].into_iter().enumerate() {
                let off = (phi - centre + 180.0).rem_euclid(360.0) - 180.0;
                side_bins[side] += usize::from(off.abs() <= 45.0);
            }
        }
        Stats {
            median_px: median(means.iter().flatten().map(|m| px(*m))),
            along_px: median(means.iter().flatten().map(|m| (m[1] * PX_PER_DEG[1]).abs())),
            set_px: by_set
                .iter()
                .map(|set| median(set.iter().filter_map(BinSum::mean).map(px)))
                .collect(),
            set_along_px: by_set
                .iter()
                .map(|set| {
                    let along = |m: [f64; 2]| (m[1] * PX_PER_DEG[1]).abs();
                    median(set.iter().filter_map(BinSum::mean).map(along))
                })
                .collect(),
            se_px,
            sector_across_deg: sectors
                .iter()
                .map(|(sum, s)| if *s > 0.0 { sum / s } else { f64::NAN })
                .collect(),
            bins: means.iter().flatten().count(),
            side_bins,
        }
    }
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::*;
    use crate::seam::fit::{FitTest, Kind};

    /// A bin with information 4 both ways, measured at `ncc`, texture
    /// over `textured` of its columns and a mean luma of `mean`.
    fn bin(ncc: f64, textured: f64, mean: f64) -> Measured {
        Measured {
            bin: BinShift {
                phi_deg: 2.5,
                across_deg: 0.0,
                along_deg: 0.0,
                info: [[4.0, 0.0], [0.0, 4.0]],
                ncc,
                contrast: [0.1; 2],
                log_gain: [0.0; 3],
                valid: true,
            },
            mean: [mean; 2],
            textured,
        }
    }

    /// Each kept row's weight across the seam, by bin.
    fn weights(bins: &[Measured], opts: &FitOptions) -> Vec<(usize, f64)> {
        let keep = vec![true; bins.len()];
        Data::new(&[bins.to_vec()], &[0], 1, &keep, opts)
            .rows
            .iter()
            .map(|row| (row.bin, row.weight[0][0]))
            .collect()
    }

    /// Ten rows of one bin, each a line across the seam of information
    /// 400, the next's direction 0.05° on: one bin's frames, whose
    /// lines turn a little as the strips do. Each row is its weight and
    /// its residual.
    fn ten_lines() -> Vec<(M2, [f64; 2])> {
        (0..10)
            .map(|k| {
                let angle = (0.05 * f64::from(k)).to_radians();
                let e = [angle.cos(), angle.sin()];
                let w = [
                    [400.0 * e[0] * e[0], 400.0 * e[0] * e[1]],
                    [400.0 * e[0] * e[1], 400.0 * e[1] * e[1]],
                ];
                let off = 0.003 * if k % 2 == 0 { 1.0 } else { -1.0 };
                (w, [off * e[0], off * e[1] + 0.5])
            })
            .collect()
    }

    /// A bin's standard error as the summed weight's pseudo-inverse
    /// gives it, the form before M3.6's fix round: a line beside its
    /// summed weight is informed both ways, and its along term is the
    /// inverse of what its lines' turning leaves along.
    fn summed_se_px(rows: &[(M2, [f64; 2])], scatter: f64) -> (f64, f64) {
        let mut w = [[0.0; 2]; 2];
        for (add, _) in rows {
            for (row, add) in w.iter_mut().zip(add) {
                *row = [row[0] + add[0], row[1] + add[1]];
            }
        }
        let (values, e) = eigen(&w);
        let mut variance = px([e[0], e[1]]).powi(2) / values[0];
        if !is_line(values) {
            variance += px([-e[1], e[0]]).powi(2) / values[1];
        }
        let directions = if is_line(values) { 1.0 } else { 2.0 };
        ((variance * scatter).sqrt(), directions)
    }

    /// A bin whose every row is a line has the standard error its lines
    /// give across them, and its mean takes one degree of freedom: ten
    /// lines 0.05° apart keep it within twice the across term's alone.
    ///
    /// Control: the summed weight's pseudo-inverse, the form before,
    /// whose along term is past it by hundreds of times.
    #[test]
    fn a_bin_of_lines_has_the_error_its_lines_give() {
        let rows = ten_lines();
        let scatter: f64 = 1.0;
        let mut sum = BinSum::default();
        for (w, r) in &rows {
            sum.add(1.0, w, *r);
        }
        // Across alone: ten lines of 400 each, read 19 px a degree.
        let across = PX_PER_DEG[0] * (scatter / (10.0 * 400.0)).sqrt();
        let holds =
            |se: f64, directions: f64| se.is_finite() && se <= 2.0 * across && directions == 1.0;
        let (se, directions) = (sum.se_px(scatter), sum.directions());
        println!("se {se:.4} px, across alone {across:.4} px, {directions} direction(s)");
        assert!(
            holds(se, directions),
            "se {se} px against {across} px across, {directions} direction(s)"
        );
        let (before, before_directions) = summed_se_px(&rows, scatter);
        println!("the summed weight's form: se {before:.4} px, {before_directions} direction(s)");
        must_fail(
            "the summed weight's form within twice the across term",
            holds(before, before_directions),
        );
    }

    /// A bin weighs its information over its mismatch, 2 (1 − NCC)
    /// floored at 0.01, times what a part-sky bin keeps; a bin under
    /// the NCC gate of 0.5 is left out.
    ///
    /// Controls: flat weights, under which a bin a quarter textured
    /// weighs as a whole one; and the gate off, which keeps the bin.
    #[test]
    fn a_bin_weighs_its_information_over_its_mismatch_and_its_sky() {
        let opts = FitOptions::new(Kind::Open);
        let bins = [
            bin(0.999, 1.0, 0.5),
            bin(0.9, 1.0, 0.5),
            bin(0.999, 0.25, 0.5),
            bin(0.4, 1.0, 0.5),
        ];
        let found = weights(&bins, &opts);
        let near = |a: f64, b: f64| (a / b - 1.0).abs() < 1e-9;
        let [whole, mismatched, part] = found[..] else {
            panic!("three bins kept: {found:?}");
        };
        // 4 / 0.01, 4 / 0.2, and a quarter of the first.
        assert!(whole == (0, 400.0) && near(mismatched.1, 20.0), "{found:?}");
        assert!(part.0 == 2 && near(part.1, 100.0), "{found:?}");
        for (textured, kept) in [(0.5, 1.0), (0.25, 0.25), (0.1, 0.04), (f64::NAN, 1.0)] {
            assert!((part_sky(textured) - kept).abs() < 1e-12, "{textured}");
        }

        let flat = FitOptions {
            test: FitTest {
                flat_weights: true,
                ..FitTest::default()
            },
            ..opts
        };
        let flat = weights(&bins, &flat);
        must_fail(
            "a part-sky bin weighing less than a whole one, under flat weights",
            flat[2].1 < flat[0].1,
        );
        let ungated = FitOptions {
            ncc_gate: None,
            ..opts
        };
        must_fail(
            "a bin at an NCC of 0.4 left out with no gate",
            weights(&bins, &ungated).len() == 3,
        );
    }

    /// A bin either of whose patches is darker than the dark floor is
    /// left out.
    ///
    /// Control: no floor, which is the default.
    #[test]
    fn a_bin_under_the_dark_floor_is_left_out() {
        let bins = [bin(0.999, 1.0, 0.5), bin(0.999, 1.0, 0.01)];
        let floored = FitOptions {
            dark_floor: Some(0.02),
            ..FitOptions::new(Kind::Open)
        };
        assert_eq!(weights(&bins, &floored).len(), 1);
        let mut one_dark = bins[0];
        one_dark.mean = [0.5, 0.01];
        assert!(weights(&[one_dark], &floored).is_empty());
        must_fail(
            "a dark bin left out with no floor",
            weights(&bins, &FitOptions::new(Kind::Open)).len() == 1,
        );
    }
}
