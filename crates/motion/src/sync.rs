//! The IMU-to-video offset from the picture's own rotation (m4-plan 8.2,
//! D105): Sync, for an edited file, a camera without exposure times, or
//! when Pat asks.
//!
//! # What is compared
//!
//! Each frame pair `n` carries the picture's rotation `φ_vis,n` between
//! its two frames ([`crate::visual`]: `d_{n+1} = exp(φ_vis) · d_n`, rig
//! frame) and the two frames' times on the video clock, `t0` and `t1`. The
//! offset `δ` puts them on the IMU's clock, `t + δ`, where the gyro turned
//! the body by
//!
//! ```text
//! φ_gyro,n(δ) = log(R_wb(t0 + δ)⁻¹ · R_wb(t1 + δ))     (body frame)
//! ```
//!
//! and so the rig by `M φ_gyro` (`C = R_wb M⁻¹`, D101). The picture turns
//! the other way: `exp(φ_vis) = C(t1)⁻¹ C(t0) = exp(−M φ_gyro)`, so the
//! residual is `|φ_vis − (−M φ_gyro(δ))|`, as 8.2 writes it. The plan
//! didn't say which way `φ_vis` runs; the plan skeptic's correction
//! (taken here) fixes it as above, and `sign_flipped_refuses` is its
//! control.
//!
//! # The steps (m4-plan 8.2)
//!
//! 1. **Usable pairs**: those whose picture turns more than 1° and less
//!    than 15°. Fewer than 20 refuses ([`SyncRefusal::TooFewPairs`]): a
//!    still clip has nothing to sync by.
//! 2. **Coarse**: the picture's rotation speed `|φ_vis|/Δt` against the
//!    gyro's mean speed over the same interval, Pearson-correlated at each
//!    lag over ±1 s at 1 ms steps around a centre (0, or the camera
//!    model's offset); the peak gives `δ` to a frame. The gyro's mean
//!    speed is the integral of `|ω|` over the interval, from a running
//!    sum, so each lag costs one lookup per pair. Pairs over 15° (where the
//!    picture's estimate is least sure) are left out; still ones stay in,
//!    since their stillness is information. The best correlation must
//!    reach 0.5 \[design\] ([`SyncRefusal::NoCorrelation`]).
//! 3. **Fine**: the median residual over the usable pairs, scanned at
//!    1 ms within ±2 frames of the coarse peak, then golden section on ±1
//!    ms around the scan's best until the bracket is under 0.1 ms. A
//!    median, so a few pairs whose picture was fooled (a passing car)
//!    don't move it. With no mount given, each `δ` tried refits `M` by
//!    [`estimate_mount`] first, so the residual is the best that `δ`
//!    allows; that is how 3.4's mount was measured.
//! 4. **Refusal** at the answer: fewer than 20 usable pairs inside the
//!    IMU's span, a median residual over 0.3°, or (mount fitted) motion
//!    about a single axis, which leaves the mount's turn about it
//!    undetermined ([`SyncRefusal::MountUndetermined`]). A refusal keeps
//!    the file's timing and names the numbers.
//!
//! # The mount (Kabsch)
//!
//! [`estimate_mount`] fits the rotation `M` minimising `Σ |φ_vis − M
//! (−φ_gyro)|²`, by Horn's (1987) quaternion form of Kabsch's problem: the
//! largest eigenvector of a 4 × 4 symmetric matrix, found by Jacobi's
//! method. The pairing is with `−φ_gyro`: no rotation maps `φ_gyro` onto
//! `φ_vis`, which is the point reflection of a rotated set.

use std::f64::consts::PI;

use glam::{DQuat, DVec3};
use spherecut_sphere::spline;

use crate::imu::ImuSeries;
use crate::integrate::{Track, integrate};
use crate::mount::Mount;

const DEG: f64 = PI / 180.0;

/// The golden ratio's conjugate, `(√5 − 1)/2`.
const INV_PHI: f64 = 0.618_033_988_749_894_8;

/// One frame pair: the picture's rotation between two frames and their
/// times on the video clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisualPair {
    /// The first frame's time, seconds, video clock.
    pub t0: f64,
    /// The second frame's time, seconds, video clock; after `t0`.
    pub t1: f64,
    /// `φ_vis`: `d_1 = exp(φ_vis) · d_0`, rig frame, radians
    /// ([`crate::visual::VisualRotation::phi`]).
    pub phi: DVec3,
}

/// Sync's settings (m4-plan 8.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyncParams {
    /// The gyro's bias, rad/s in the body, removed before integrating.
    pub bias: DVec3,
    /// The centre of the coarse search, seconds (0, or the camera
    /// model's offset).
    pub centre_s: f64,
    /// The coarse search's half-width, seconds (1).
    pub search_s: f64,
    /// The coarse search's step, seconds (1 ms).
    pub coarse_step_s: f64,
    /// The golden section stops when its bracket is under this, seconds
    /// (0.1 ms).
    pub fine_tol_s: f64,
    /// A usable pair's picture turns more than this, radians (1°).
    pub min_turn: f64,
    /// A usable pair's picture turns less than this, radians (15°).
    pub max_turn: f64,
    /// The fewest usable pairs (20).
    pub min_pairs: usize,
    /// The largest median residual accepted, radians (0.3°).
    pub max_residual: f64,
    /// The smallest coarse correlation accepted (0.5).
    pub min_correlation: f64,
    /// A fitted mount is undetermined when Horn's eigengap, as a fraction
    /// of the largest eigenvalue, is under this (0.02): the motion was
    /// about one axis.
    pub min_mount_gap: f64,
}

impl Default for SyncParams {
    /// m4-plan 8.2's values.
    fn default() -> SyncParams {
        SyncParams {
            bias: DVec3::ZERO,
            centre_s: 0.0,
            search_s: 1.0,
            coarse_step_s: 1e-3,
            fine_tol_s: 1e-4,
            min_turn: 1.0 * DEG,
            max_turn: 15.0 * DEG,
            min_pairs: 20,
            max_residual: 0.3 * DEG,
            min_correlation: 0.5,
            min_mount_gap: 0.02,
        }
    }
}

/// Sync's answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyncEstimate {
    /// `δ`: a frame at video time `t` is at `t + δ` on the IMU's clock,
    /// seconds.
    pub delta_s: f64,
    /// The coarse peak, seconds.
    pub coarse_delta_s: f64,
    /// The coarse peak's correlation.
    pub correlation: f64,
    /// The mount: as given, or fitted.
    pub mount: Mount,
    /// Whether the mount was fitted.
    pub mount_fitted: bool,
    /// The median residual at `δ`, degrees.
    pub median_residual_deg: f64,
    /// The usable pairs at `δ`.
    pub pairs: usize,
}

/// Why Sync keeps the file's timing (m4-plan 8.2), with the numbers.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum SyncRefusal {
    /// A pair's values aren't finite, or its second frame isn't after
    /// its first.
    #[error("frame pair {index} is malformed (times not increasing, or not finite)")]
    BadPair { index: usize },
    /// Too few pairs turn between the limits (inside the IMU's span, at
    /// the answer).
    #[error(
        "{usable} frame pairs turn between {min_deg}° and {max_deg}°; at least {needed} are \
         needed"
    )]
    TooFewPairs {
        usable: usize,
        needed: usize,
        min_deg: f64,
        max_deg: f64,
    },
    /// The picture's speed never matched the gyro's.
    #[error(
        "the picture's rotation speed doesn't follow the gyro's within ±{search_s} s (best \
         correlation {best:.2}, at least {needed} is needed)"
    )]
    NoCorrelation {
        best: f64,
        needed: f64,
        search_s: f64,
    },
    /// The best offset still leaves the picture and the gyro apart.
    #[error(
        "the median residual is {median_deg:.3}° at {delta_ms:.1} ms; at most {limit_deg}° is \
         accepted"
    )]
    Residual {
        median_deg: f64,
        limit_deg: f64,
        delta_ms: f64,
    },
    /// The motion was about one axis, so a fitted mount can turn freely
    /// about it.
    #[error(
        "the motion turned about one axis only, so the mount is undetermined (eigengap \
         {gap:.4}, at least {needed} is needed)"
    )]
    MountUndetermined { gap: f64, needed: f64 },
}

/// Estimates `δ` (and `M`, when `mount` is `None`) from the picture's
/// rotations and the IMU (see the module docs).
pub fn sync(
    pairs: &[VisualPair],
    imu: &ImuSeries,
    mount: Option<&Mount>,
    params: &SyncParams,
) -> Result<SyncEstimate, SyncRefusal> {
    if let Some(index) = pairs
        .iter()
        .position(|p| !(p.t0.is_finite() && p.t1.is_finite() && p.phi.is_finite() && p.t1 > p.t0))
    {
        return Err(SyncRefusal::BadPair { index });
    }
    let too_few = |usable: usize| SyncRefusal::TooFewPairs {
        usable,
        needed: params.min_pairs,
        min_deg: params.min_turn / DEG,
        max_deg: params.max_turn / DEG,
    };
    let usable: Vec<VisualPair> = pairs
        .iter()
        .copied()
        .filter(|p| is_usable(p, params))
        .collect();
    if usable.len() < params.min_pairs {
        return Err(too_few(usable.len()));
    }

    let gyro = Gyro::new(imu, params.bias);
    let (coarse, correlation) = coarse(pairs, &gyro, params);
    if correlation.is_nan() || correlation < params.min_correlation {
        return Err(SyncRefusal::NoCorrelation {
            best: correlation,
            needed: params.min_correlation,
            search_s: params.search_s,
        });
    }

    let mut dts: Vec<f64> = pairs.iter().map(|p| p.t1 - p.t0).collect();
    let frame = median(&mut dts).unwrap_or(0.0);
    let cost =
        |delta: f64| fit(&usable, &gyro, delta, mount).map_or(f64::INFINITY, |f| f.median_residual);
    // The scan at the coarse step within ±2 frames, then the golden
    // section around its best.
    let reach = 2.0 * frame;
    let steps = (reach / params.coarse_step_s).ceil() as i64;
    let mut best = (f64::INFINITY, coarse);
    for k in -steps..=steps {
        let d = coarse + k as f64 * params.coarse_step_s;
        let c = cost(d);
        if c < best.0 {
            best = (c, d);
        }
    }
    let delta = golden_section(
        cost,
        best.1 - params.coarse_step_s,
        best.1 + params.coarse_step_s,
        params.fine_tol_s,
    );

    let Some(f) = fit(&usable, &gyro, delta, mount) else {
        return Err(too_few(0));
    };
    if f.used < params.min_pairs {
        return Err(too_few(f.used));
    }
    if f.median_residual.is_nan() || f.median_residual > params.max_residual {
        return Err(SyncRefusal::Residual {
            median_deg: f.median_residual / DEG,
            limit_deg: params.max_residual / DEG,
            delta_ms: delta * 1e3,
        });
    }
    if mount.is_none() && (f.gap.is_nan() || f.gap < params.min_mount_gap) {
        return Err(SyncRefusal::MountUndetermined {
            gap: f.gap,
            needed: params.min_mount_gap,
        });
    }
    Ok(SyncEstimate {
        delta_s: delta,
        coarse_delta_s: coarse,
        correlation,
        mount: f.mount,
        mount_fitted: mount.is_none(),
        median_residual_deg: f.median_residual / DEG,
        pairs: f.used,
    })
}

fn is_usable(p: &VisualPair, params: &SyncParams) -> bool {
    let turn = p.phi.length();
    turn > params.min_turn && turn < params.max_turn
}

/// The gyro integrated, with a running integral of its speed.
#[derive(Debug)]
struct Gyro {
    track: Track,
    /// `∫ |ω| dt` from the first sample to each sample, radians.
    travelled: Vec<f64>,
}

impl Gyro {
    fn new(imu: &ImuSeries, bias: DVec3) -> Gyro {
        let track = integrate(imu, bias);
        let s = imu.samples();
        let mut travelled = Vec::with_capacity(s.len());
        let mut sum = 0.0;
        travelled.push(0.0);
        for w in s.windows(2) {
            let speed = |x: &crate::imu::ImuSample| (x.gyro - bias).length();
            sum += 0.5 * (speed(&w[0]) + speed(&w[1])) * (w[1].t - w[0].t);
            travelled.push(sum);
        }
        Gyro { track, travelled }
    }

    /// Whether `[t0, t1]` lies inside the samples' span.
    fn covers(&self, t0: f64, t1: f64) -> bool {
        let t = self.track.times();
        match (t.first(), t.last()) {
            (Some(&first), Some(&last)) => t0 >= first && t1 <= last,
            _ => false,
        }
    }

    /// `∫ |ω| dt` up to `t`, linear between samples.
    fn travelled_at(&self, t: f64) -> f64 {
        let times = self.track.times();
        let i = times.partition_point(|&s| s <= t);
        if i == 0 {
            return self.travelled[0];
        }
        let k = i - 1;
        if k + 1 >= times.len() {
            return self.travelled[k];
        }
        let f = (t - times[k]) / (times[k + 1] - times[k]);
        self.travelled[k] + f * (self.travelled[k + 1] - self.travelled[k])
    }

    /// The body's turn from `t0` to `t1`: `log(R_wb(t0)⁻¹ R_wb(t1))`.
    fn turn(&self, t0: f64, t1: f64) -> DVec3 {
        spline::log(self.track.at(t0).inverse() * self.track.at(t1))
    }
}

/// The coarse peak and its correlation (step 2 of the module docs).
fn coarse(pairs: &[VisualPair], gyro: &Gyro, params: &SyncParams) -> (f64, f64) {
    let pairs: Vec<&VisualPair> = pairs
        .iter()
        .filter(|p| p.phi.length() < params.max_turn)
        .collect();
    let steps = (params.search_s / params.coarse_step_s).round() as i64;
    let mut best = (f64::NEG_INFINITY, params.centre_s);
    let mut vis = Vec::with_capacity(pairs.len());
    let mut gyr = Vec::with_capacity(pairs.len());
    for k in -steps..=steps {
        let lag = params.centre_s + k as f64 * params.coarse_step_s;
        vis.clear();
        gyr.clear();
        for p in &pairs {
            let (a, b) = (p.t0 + lag, p.t1 + lag);
            if !gyro.covers(a, b) {
                continue;
            }
            let dt = p.t1 - p.t0;
            vis.push(p.phi.length() / dt);
            gyr.push((gyro.travelled_at(b) - gyro.travelled_at(a)) / dt);
        }
        if vis.len() < params.min_pairs {
            continue;
        }
        if let Some(r) = pearson(&vis, &gyr)
            && r > best.0
        {
            best = (r, lag);
        }
    }
    (best.1, best.0)
}

/// Pearson's correlation, `None` when either side doesn't vary.
fn pearson(x: &[f64], y: &[f64]) -> Option<f64> {
    let n = x.len() as f64;
    let (mx, my) = (x.iter().sum::<f64>() / n, y.iter().sum::<f64>() / n);
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        let (dx, dy) = (a - mx, b - my);
        sxy += dx * dy;
        sxx += dx * dx;
        syy += dy * dy;
    }
    let r = sxy / (sxx * syy).sqrt();
    r.is_finite().then_some(r)
}

/// The fit at one `δ`.
#[derive(Debug, Clone, Copy)]
struct Fit {
    median_residual: f64,
    used: usize,
    mount: Mount,
    gap: f64,
}

/// The median residual at `delta` over the usable pairs inside the IMU's
/// span, the mount given or fitted; `None` with no pair inside.
fn fit(usable: &[VisualPair], gyro: &Gyro, delta: f64, mount: Option<&Mount>) -> Option<Fit> {
    let vectors: Vec<(DVec3, DVec3)> = usable
        .iter()
        .filter(|p| gyro.covers(p.t0 + delta, p.t1 + delta))
        .map(|p| (p.phi, gyro.turn(p.t0 + delta, p.t1 + delta)))
        .collect();
    if vectors.is_empty() {
        return None;
    }
    let (m, gap) = match mount {
        Some(m) => (*m, f64::NAN),
        None => {
            let k = kabsch(&vectors)?;
            (k.mount, k.gap)
        }
    };
    let mut residuals: Vec<f64> = vectors
        .iter()
        .map(|&(vis, g)| (vis + m.body_to_rig(g)).length())
        .collect();
    Some(Fit {
        median_residual: median(&mut residuals)?,
        used: vectors.len(),
        mount: m,
        gap,
    })
}

/// The median, `None` when empty. Reorders `v`.
fn median(v: &mut [f64]) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    })
}

/// Golden-section search for the minimum of `f` on `[a, b]`, until the
/// bracket is under `tol`; the bracket's middle.
fn golden_section(f: impl Fn(f64) -> f64, mut a: f64, mut b: f64, tol: f64) -> f64 {
    let mut c = b - INV_PHI * (b - a);
    let mut d = a + INV_PHI * (b - a);
    let (mut fc, mut fd) = (f(c), f(d));
    // Each step keeps 0.618 of the bracket; 200 covers any finite one.
    for _ in 0..200 {
        if (b - a).is_nan() || b - a <= tol {
            break;
        }
        if fc <= fd {
            b = d;
            d = c;
            fd = fc;
            c = b - INV_PHI * (b - a);
            fc = f(c);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + INV_PHI * (b - a);
            fd = f(d);
        }
    }
    0.5 * (a + b)
}

/// A fitted mount and how well the motion determines it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MountFit {
    /// Rig from body.
    pub mount: Mount,
    /// Horn's eigengap `(λ₁ − λ₂)/λ₁`: `2(σ₂ + σ₃)/(σ₁ + σ₂ + σ₃)` for
    /// exact data, with `σ` the cross-covariance's singular values, so 0
    /// when the motion turned about one axis only (the mount's turn about
    /// it then free) and up to 2 when it turned about all three alike.
    pub gap: f64,
}

/// Fits rig from body to pairs `(φ_vis, φ_gyro)`, minimising `Σ |φ_vis −
/// M (−φ_gyro)|²` (Kabsch, by Horn's quaternion; see the module docs).
/// `None` when no pair turns.
pub fn estimate_mount(pairs: &[(DVec3, DVec3)]) -> Option<MountFit> {
    kabsch(pairs)
}

fn kabsch(pairs: &[(DVec3, DVec3)]) -> Option<MountFit> {
    // y ≈ R x with x = −φ_gyro (body), y = φ_vis (rig); S_ab = Σ x_a y_b.
    let mut s = [[0.0; 3]; 3];
    for &(vis, g) in pairs {
        let (x, y) = ((-g).to_array(), vis.to_array());
        for (a, row) in s.iter_mut().enumerate() {
            for (b, v) in row.iter_mut().enumerate() {
                *v += x[a] * y[b];
            }
        }
    }
    let [[sxx, sxy, sxz], [syx, syy, syz], [szx, szy, szz]] = s;
    let n = [
        [sxx + syy + szz, syz - szy, szx - sxz, sxy - syx],
        [syz - szy, sxx - syy - szz, sxy + syx, szx + sxz],
        [szx - sxz, sxy + syx, -sxx + syy - szz, syz + szy],
        [sxy - syx, szx + sxz, syz + szy, -sxx - syy + szz],
    ];
    let (values, vectors) = symmetric_eigen(n);
    let mut order = [0, 1, 2, 3];
    order.sort_by(|&i, &j| values[j].total_cmp(&values[i]));
    let (top, second) = (values[order[0]], values[order[1]]);
    if top.is_nan() || top <= 0.0 {
        return None;
    }
    let v = |r: usize| vectors[r][order[0]];
    let q = DQuat::from_xyzw(v(1), v(2), v(3), v(0));
    if !(q.is_finite() && q.length_squared() > 0.0) {
        return None;
    }
    Some(MountFit {
        mount: Mount::new(q),
        gap: (top - second) / top,
    })
}

/// The eigenvalues and eigenvectors (as columns: `vectors[row][k]` for the
/// `k`th) of a symmetric matrix, by cyclic Jacobi rotations (Numerical
/// Recipes §11.1). Used for Horn's 4 × 4 here and visual's 3 × 3
/// Gauss-Newton matrix. Indexed as the book writes it, rows and columns
/// `p` and `q` together.
#[allow(clippy::needless_range_loop)]
pub(crate) fn symmetric_eigen<const N: usize>(mut a: [[f64; N]; N]) -> ([f64; N], [[f64; N]; N]) {
    let mut v = [[0.0; N]; N];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    let total: f64 = a.iter().flatten().map(|x| x * x).sum();
    for _sweep in 0..64 {
        let mut off = 0.0;
        for p in 0..N {
            for q in p + 1..N {
                off += a[p][q] * a[p][q];
            }
        }
        if off.is_nan() || off <= 1e-32 * total {
            break;
        }
        for p in 0..N {
            for q in p + 1..N {
                if a[p][q] == 0.0 {
                    continue;
                }
                let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for row in a.iter_mut() {
                    let (kp, kq) = (row[p], row[q]);
                    row[p] = c * kp - s * kq;
                    row[q] = s * kp + c * kq;
                }
                for k in 0..N {
                    let (pk, qk) = (a[p][k], a[q][k]);
                    a[p][k] = c * pk - s * qk;
                    a[q][k] = s * pk + c * qk;
                }
                for row in v.iter_mut() {
                    let (kp, kq) = (row[p], row[q]);
                    row[p] = c * kp - s * kq;
                    row[q] = s * kp + c * kq;
                }
            }
        }
    }
    let mut values = [0.0; N];
    for (i, x) in values.iter_mut().enumerate() {
        *x = a[i][i];
    }
    (values, v)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use spherecut_testkit::control::must_fail;

    use super::*;
    use crate::synth::{self, ImuConfig, Trajectory};

    const DELTA: f64 = 0.0234;
    const FPS: f64 = 30.0;

    /// A hand-held camera swinging about all three axes at 0.2 to 1.3 Hz
    /// with a hand's shake of 2° at about 3 Hz, never still: the rotation
    /// vector a sum of sines.
    fn swinging(duration: f64) -> Trajectory {
        Trajectory::from_fn("swinging", duration, |t| {
            let shake = |f: f64, p: f64| 0.035 * (TAU_F * f * t + p).sin();
            let v = DVec3::new(
                0.6 * (TAU_F * 0.31 * t).sin()
                    + 0.25 * (TAU_F * 1.13 * t + 0.4).sin()
                    + shake(2.7, 0.0),
                0.9 * (TAU_F * 0.23 * t + 1.0).sin()
                    + 0.3 * (TAU_F * 0.87 * t).sin()
                    + shake(3.3, 1.0),
                0.5 * (TAU_F * 0.41 * t + 2.0).sin()
                    + 0.2 * (TAU_F * 1.29 * t + 0.7).sin()
                    + shake(3.1, 2.0),
            );
            (spline::exp(v), DVec3::ZERO)
        })
    }

    const TAU_F: f64 = std::f64::consts::TAU;

    /// A turn about the rig's Y only.
    fn panning(duration: f64) -> Trajectory {
        Trajectory::from_fn("panning", duration, |t| {
            let yaw = 0.8 * (TAU_F * 0.3 * t).sin() + 0.3 * (TAU_F * 1.1 * t).sin();
            (spline::exp(DVec3::Y * yaw), DVec3::ZERO)
        })
    }

    /// A random mount (seeded).
    fn mount(seed: u64) -> Mount {
        let mut r = Rng(seed);
        Mount::new(spline::exp(r.unit() * (r.uniform() * PI)))
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            z ^ (z >> 31)
        }

        fn uniform(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }

        fn gaussian(&mut self) -> f64 {
            let u = self.uniform().max(1e-300);
            (-2.0 * u.ln()).sqrt() * (TAU_F * self.uniform()).cos()
        }

        fn unit(&mut self) -> DVec3 {
            DVec3::new(self.gaussian(), self.gaussian(), self.gaussian()).normalize()
        }
    }

    /// The pairs a camera on `traj` would give: frames at `n / 30` s on
    /// the video clock from 1.5 s, which the IMU stamped `δ` later;
    /// `φ_vis = log(C(τ₁)⁻¹ C(τ₀))` (the picture turns against the rig),
    /// plus Gaussian noise of `noise` radians per axis.
    fn pairs(traj: &Trajectory, delta: f64, noise: f64, seed: u64) -> Vec<VisualPair> {
        let mut rng = Rng(seed);
        let frames = ((traj.duration() - 3.0) * FPS) as usize;
        (0..frames)
            .map(|n| {
                let (t0, t1) = (1.5 + n as f64 / FPS, 1.5 + (n + 1) as f64 / FPS);
                let c0 = traj.orientation(t0 + delta);
                let c1 = traj.orientation(t1 + delta);
                let jitter = DVec3::new(rng.gaussian(), rng.gaussian(), rng.gaussian()) * noise;
                VisualPair {
                    t0,
                    t1,
                    phi: spline::log(c1.inverse() * c0) + jitter,
                }
            })
            .collect()
    }

    fn imu(traj: &Trajectory, config: &ImuConfig) -> ImuSeries {
        ImuSeries::new(synth::generate(traj, config)).unwrap()
    }

    fn mount_error_deg(a: &Mount, b: &Mount) -> f64 {
        spherecut_sphere::rotation_angle(a.rig_from_body, b.rig_from_body) / DEG
    }

    /// m4-plan 8.3: known δ (23.4 ms) and a random mount, exact pairs: δ
    /// within 0.3 ms and the fitted M within 0.2°; with the mount given,
    /// the same δ.
    #[test]
    fn known_offset_and_mount() {
        let traj = swinging(20.0);
        for seed in [1, 2, 3] {
            let m = mount(seed);
            let series = imu(
                &traj,
                &ImuConfig {
                    mount: m,
                    ..ImuConfig::ideal()
                },
            );
            let p = pairs(&traj, DELTA, 0.0, seed);
            let fitted = sync(&p, &series, None, &SyncParams::default()).unwrap();
            let err_ms = (fitted.delta_s - DELTA) * 1e3;
            let merr = mount_error_deg(&fitted.mount, &m);
            eprintln!(
                "seed {seed}: δ {:.3} ms ({err_ms:+.3}), coarse {:.1} ms (r {:.3}), M off \
                 {merr:.4}°, residual {:.4}°, {} pairs",
                fitted.delta_s * 1e3,
                fitted.coarse_delta_s * 1e3,
                fitted.correlation,
                fitted.median_residual_deg,
                fitted.pairs
            );
            assert!(err_ms.abs() <= 0.3, "δ off by {err_ms} ms");
            assert!(merr <= 0.2, "M off by {merr}°");
            assert!(fitted.mount_fitted);
            let known = sync(&p, &series, Some(&m), &SyncParams::default()).unwrap();
            assert!(((known.delta_s - DELTA) * 1e3).abs() <= 0.3);
            assert!(!known.mount_fitted);
        }
    }

    /// m4-plan 8.3, noisy: 0.1° per axis on each visual rotation and the
    /// X5's IMU (its noise and stamp jitter): δ within 1 ms and M within
    /// 0.5°.
    #[test]
    fn known_offset_and_mount_with_noise() {
        let traj = swinging(20.0);
        for seed in [4, 5, 6] {
            let m = mount(seed);
            let series = imu(
                &traj,
                &ImuConfig {
                    mount: m,
                    ..ImuConfig::x5(seed)
                },
            );
            let p = pairs(&traj, DELTA, 0.1 * DEG, seed);
            let fitted = sync(&p, &series, None, &SyncParams::default()).unwrap();
            let err_ms = (fitted.delta_s - DELTA) * 1e3;
            let merr = mount_error_deg(&fitted.mount, &m);
            eprintln!(
                "noisy seed {seed}: δ {err_ms:+.3} ms, M off {merr:.4}°, residual {:.4}°",
                fitted.median_residual_deg
            );
            assert!(err_ms.abs() <= 1.0, "δ off by {err_ms} ms");
            assert!(merr <= 0.5, "M off by {merr}°");
        }
    }

    /// m4-plan 8.3's control: a still camera gives no pair that turns, so
    /// Sync refuses and says how many it had.
    #[test]
    fn still_trajectory_refuses() {
        let traj = Trajectory::still(20.0);
        let series = imu(&traj, &ImuConfig::x5(9));
        let p = pairs(&traj, DELTA, 0.1 * DEG, 9);
        let e = must_fail(
            "a still trajectory",
            sync(&p, &series, None, &SyncParams::default()),
        );
        assert!(
            matches!(
                e,
                SyncRefusal::TooFewPairs {
                    usable: 0,
                    needed: 20,
                    ..
                }
            ),
            "{e}"
        );
    }

    /// The sign (m4-plan 8.2, the plan skeptic's correction): the picture's
    /// rotation taken the rig's way (`+M φ_gyro`) fits nothing, so Sync
    /// refuses on the residual even with the mount refitted (a rotation
    /// can't map a set onto its point reflection).
    #[test]
    fn sign_flipped_refuses() {
        let traj = swinging(20.0);
        let m = mount(1);
        let series = imu(
            &traj,
            &ImuConfig {
                mount: m,
                ..ImuConfig::ideal()
            },
        );
        let flipped: Vec<VisualPair> = pairs(&traj, DELTA, 0.0, 1)
            .into_iter()
            .map(|p| VisualPair { phi: -p.phi, ..p })
            .collect();
        for given in [None, Some(&m)] {
            let e = must_fail(
                "φ_vis taken as +M φ_gyro",
                sync(&flipped, &series, given, &SyncParams::default()),
            );
            assert!(
                matches!(e, SyncRefusal::Residual { median_deg, .. } if median_deg > 1.0),
                "{e}"
            );
        }
    }

    /// A clip whose IMU runs at a different time (δ of 400 ms) is found by
    /// the coarse search, and one outside ±1 s isn't trusted: it refuses
    /// or lands on a residual over the limit.
    #[test]
    fn coarse_search_finds_a_large_offset() {
        let traj = swinging(20.0);
        let m = mount(2);
        let series = imu(
            &traj,
            &ImuConfig {
                mount: m,
                ..ImuConfig::ideal()
            },
        );
        let p = pairs(&traj, -0.4, 0.0, 2);
        let got = sync(&p, &series, Some(&m), &SyncParams::default()).unwrap();
        assert!((got.delta_s + 0.4).abs() < 3e-4, "{}", got.delta_s);
        let far = pairs(&traj, 1.3, 0.0, 2);
        let refused = sync(&far, &series, Some(&m), &SyncParams::default());
        assert!(refused.is_err(), "{refused:?}");
    }

    /// Motion about one axis leaves a fitted mount free about it: refused;
    /// with the mount given, δ is still found.
    #[test]
    fn one_axis_leaves_the_mount_undetermined() {
        let traj = panning(20.0);
        let m = mount(3);
        let series = imu(
            &traj,
            &ImuConfig {
                mount: m,
                ..ImuConfig::ideal()
            },
        );
        let p = pairs(&traj, DELTA, 0.0, 3);
        let e = sync(&p, &series, None, &SyncParams::default()).unwrap_err();
        assert!(matches!(e, SyncRefusal::MountUndetermined { .. }), "{e}");
        let known = sync(&p, &series, Some(&m), &SyncParams::default()).unwrap();
        assert!(((known.delta_s - DELTA) * 1e3).abs() <= 0.3);
    }

    #[test]
    fn malformed_pairs_refuse() {
        let traj = swinging(5.0);
        let series = imu(&traj, &ImuConfig::ideal());
        let mut p = pairs(&traj, 0.0, 0.0, 1);
        p[3].t1 = p[3].t0;
        assert_eq!(
            sync(&p, &series, None, &SyncParams::default()),
            Err(SyncRefusal::BadPair { index: 3 })
        );
    }

    /// The residual threshold's control: noise of 0.5° per axis on the
    /// picture puts the median over 0.3°.
    #[test]
    fn noisy_picture_refuses_on_the_residual() {
        let traj = swinging(20.0);
        let m = mount(4);
        let series = imu(
            &traj,
            &ImuConfig {
                mount: m,
                ..ImuConfig::ideal()
            },
        );
        let p = pairs(&traj, DELTA, 0.5 * DEG, 4);
        let e = must_fail(
            "0.5° of noise per axis",
            sync(&p, &series, Some(&m), &SyncParams::default()),
        );
        assert!(matches!(e, SyncRefusal::Residual { .. }), "{e}");
    }

    #[test]
    fn jacobi_diagonalises() {
        let a = [
            [4.0, 1.0, -2.0, 0.5],
            [1.0, 3.0, 0.0, 1.5],
            [-2.0, 0.0, -1.0, 2.0],
            [0.5, 1.5, 2.0, 0.0],
        ];
        let (values, v) = symmetric_eigen(a);
        for k in 0..4 {
            for r in 0..4 {
                let av: f64 = (0..4).map(|c| a[r][c] * v[c][k]).sum();
                assert!((av - values[k] * v[r][k]).abs() < 1e-12);
            }
        }
        let trace: f64 = values.iter().sum();
        assert!((trace - 6.0).abs() < 1e-12);
    }

    fn unit_dir() -> impl Strategy<Value = DVec3> {
        (-1.0f64..=1.0, 0.0f64..TAU_F).prop_map(|(z, a)| {
            let r = (1.0 - z * z).max(0.0).sqrt();
            DVec3::new(r * a.cos(), r * a.sin(), z)
        })
    }

    proptest! {
        /// Kabsch recovers any mount from three or more turns about axes
        /// that span space, pairing φ_vis with −φ_gyro, to 1e-9 rad.
        #[test]
        fn kabsch_recovers_any_mount(
            axis in unit_dir(),
            angle in 0.0f64..PI,
            turns in proptest::collection::vec((unit_dir(), 0.02f64..0.25), 3..12),
        ) {
            let m = Mount::new(spline::exp(axis * angle));
            let data: Vec<(DVec3, DVec3)> = turns
                .iter()
                .map(|&(d, a)| (-(m.body_to_rig(d * a)), d * a))
                .collect();
            // Only a set that spans more than one axis determines it.
            let fit = estimate_mount(&data).unwrap();
            prop_assume!(fit.gap > 0.02);
            let err = spherecut_sphere::rotation_angle(fit.mount.rig_from_body, m.rig_from_body);
            prop_assert!(err < 1e-9, "{err:e} rad, gap {}", fit.gap);
            prop_assert!(fit.gap <= 2.0 + 1e-12);
        }
    }

    /// The gap is near zero for turns about one axis.
    #[test]
    fn kabsch_gap_vanishes_for_one_axis() {
        let m = mount(8);
        let data: Vec<(DVec3, DVec3)> = (1..10)
            .map(|k| {
                let g = DVec3::new(0.3, -0.2, 0.9).normalize() * (0.01 * k as f64);
                (-m.body_to_rig(g), g)
            })
            .collect();
        let fit = estimate_mount(&data).unwrap();
        assert!(fit.gap < 1e-9, "{}", fit.gap);
    }
}
