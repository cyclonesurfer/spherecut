//! The picture's own rotation between two frames (m4-plan 8.2, D105), for
//! Sync when the file's timing can't be trusted.
//!
//! Two low-resolution equirects of the rig's picture at Off (luma, width
//! twice the height, 256 × 128 from the renderer) are aligned directly on
//! the sphere: no features and no OpenCV, only the pixels (D105). The
//! answer is the rotation vector `φ_vis` with
//!
//! ```text
//! d_{n+1} = exp(φ_vis) · d_n
//! ```
//!
//! for a scene point seen at rig direction `d_n` in the first frame and
//! `d_{n+1}` in the second. A camera at `C_n` (world from rig, D101) sees a
//! world direction `w` at `C_n⁻¹ w`, so `exp(φ_vis) = C_{n+1}⁻¹ C_n`: when
//! the rig turns by `ψ` (`C_{n+1} = C_n exp(ψ)`), the picture turns by
//! `−ψ`, the inverse of the rig's turn. Sync pairs it with `−M φ_gyro`
//! for that reason ([`mod@crate::sync`]); `picture_turns_against_the_rig`
//! checks the sign with a known turn.
//!
//! # The method (m4-plan 8.2)
//!
//! Gauss-Newton on the three rotation parameters, inverse compositional
//! (Baker and Matthews 2004) on the sphere: the first frame `a` is the
//! template, and each step solves `a(exp(δ) d) ≈ b(R d)` for `δ` in least
//! squares, linearised as `a(d) + J·δ` with `J = d × ∇a(d)` (`∇a` the
//! picture's gradient on the sphere, from central differences at the
//! template's own pixel centres), then sets `R ← R · exp(−δ)`. The
//! second frame is sampled bilinearly at `R d`, wrapping across the seam.
//!
//! * **Smoothing** \[design, beyond the plan\]: both frames first by a
//!   binomial of σ = 1 pixel, which takes the pixel noise out of the
//!   template's central differences (worst case of 8.3's noisy test
//!   0.093° without it, 0.087° with; the clean one unchanged, 0.002°).
//! * **Two levels**: a 2 × 2 box half first, then the given size, each
//!   from the level above's rotation, so a 10° turn (7 pixels at 256 ×
//!   128) starts within 4 pixels at the coarse level.
//! * **Masks**: the bottom 15 % of rows (the stick or tripod, fixed in the
//!   rig, so masked in both frames: in the template's rows and where `R d`
//!   lands) and saturated pixels (clipped at either end, ≤ 5/255 or ≥
//!   250/255, with no gradient to align). Both are marked at full size,
//!   before anything else, so whatever reaches a masked pixel (the
//!   smoothing's 5 × 5 footprint, a central difference, a coarse pixel,
//!   a bilinear sample) is masked with it: a stick that fills the bottom
//!   15 % can't leak into the rows above through them.
//! * **Weights**: each pixel by `cos(latitude)`, its solid angle, so the
//!   stretched polar rows count no more than the sphere they cover.
//!
//! The rows next to the poles keep their central differences but carry
//! their `cos(latitude)`; the top and bottom rows, which have no row
//! above or below, are left out.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use glam::{DMat3, DQuat, DVec2, DVec3};
use spherecut_sphere::{equirect, spline};

use crate::sync::symmetric_eigen;

/// The fraction of rows masked at the bottom (the stick or tripod,
/// m4-plan 8.2).
pub const BOTTOM_MASK: f64 = 0.15;

/// A pixel at or below this luma (0 to 1) is clipped black: masked.
pub const SATURATED_LOW: f32 = 5.0 / 255.0;

/// A pixel at or above this luma (0 to 1) is clipped white: masked.
pub const SATURATED_HIGH: f32 = 250.0 / 255.0;

/// The smallest height taken: the coarse level is then 8 rows.
pub const MIN_HEIGHT: usize = 16;

/// The largest picture turn the estimator returns, radians (45°): past
/// it, Gauss-Newton has left any basin a frame pair has (Sync uses pairs
/// under 15°, m4-plan 8.2).
pub const MAX_TURN: f64 = FRAC_PI_2 / 2.0;

/// Gauss-Newton steps per level, at most.
const MAX_ITERATIONS: usize = 40;

/// A step under this (radians) has converged.
const STEP_TOL: f64 = 1e-9;

/// The fewest pixels a level must align, as a fraction of its own.
const MIN_PIXEL_FRACTION: f64 = 0.05;

/// The smallest ratio of the Gauss-Newton matrix's smallest eigenvalue
/// to its largest: below it, some axis has no texture to turn by.
pub const MIN_CONDITION: f64 = 1e-6;

#[cfg(test)]
thread_local! {
    /// Test only: [`Equirect::sample`] ignores the second frame's masks,
    /// the control of `second_frame_masks_hold` (per test thread).
    static SECOND_FRAME_UNMASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the second frame's masks apply: always, outside the control.
fn second_frame_masked() -> bool {
    #[cfg(test)]
    {
        !SECOND_FRAME_UNMASKED.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        true
    }
}

/// A luma equirect: width twice the height, values 0 (black) to 1
/// (white), row 0 at the top (sphere's equirect, D33).
#[derive(Debug, Clone, PartialEq)]
pub struct Equirect {
    width: usize,
    height: usize,
    luma: Vec<f32>,
    /// Not saturated and finite.
    usable: Vec<bool>,
}

/// Why there is no visual rotation.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum VisualError {
    /// The width is not twice the height, the height is odd or under
    /// [`MIN_HEIGHT`], or the data's length is not width × height.
    #[error(
        "a {width} × {height} equirect with {len} values: needs width = 2 × height, an even \
         height of at least {MIN_HEIGHT}, and width × height values"
    )]
    BadSize {
        width: usize,
        height: usize,
        len: usize,
    },
    /// The two frames differ in size.
    #[error("frames of {a:?} and {b:?} pixels")]
    SizeMismatch {
        a: (usize, usize),
        b: (usize, usize),
    },
    /// Too few pixels left after the masks, at a pyramid level.
    #[error("{used} usable pixels at {width} × {height}; at least {needed} are needed")]
    TooFewPixels {
        used: usize,
        needed: usize,
        width: usize,
        height: usize,
    },
    /// Some axis has no texture to align by (a blank or one-directional
    /// picture): the Gauss-Newton matrix's eigenvalues span more than
    /// 1 / [`MIN_CONDITION`].
    #[error("the picture has no texture to align about some axis (condition {condition:e})")]
    Untextured { condition: f64 },
    /// The estimate turned past [`MAX_TURN`] or went non-finite.
    #[error("the alignment diverged ({turn_deg:.1}°)")]
    Diverged { turn_deg: f64 },
}

/// The picture's rotation between two frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VisualRotation {
    /// `φ_vis`: `d_{n+1} = exp(φ_vis) · d_n`, rig frame, radians.
    pub phi: DVec3,
    /// The weighted RMS luma residual at the end (0 to 1).
    pub rms: f64,
    /// Pixels aligned at the full-size level.
    pub pixels: usize,
    /// Gauss-Newton steps at the coarse and the full-size level.
    pub iterations: [usize; 2],
    /// Whether the full-size level's last step was under 1e-9 rad.
    pub converged: bool,
}

impl Equirect {
    /// From 8-bit luma, row by row (`data[j * width + i]`).
    pub fn from_u8(width: usize, height: usize, data: &[u8]) -> Result<Equirect, VisualError> {
        check_size(width, height, data.len())?;
        let luma: Vec<f32> = data.iter().map(|&v| f32::from(v) / 255.0).collect();
        Ok(Equirect::from_luma(width, height, luma))
    }

    /// From luma 0 to 1, row by row. Non-finite values are kept out of the
    /// alignment, as saturated ones are.
    pub fn from_f32(width: usize, height: usize, data: &[f32]) -> Result<Equirect, VisualError> {
        check_size(width, height, data.len())?;
        Ok(Equirect::from_luma(width, height, data.to_vec()))
    }

    fn from_luma(width: usize, height: usize, mut luma: Vec<f32>) -> Equirect {
        // The bottom mask is marked here, at full size, so that what
        // reaches it (the smoothing's footprint, a central difference, a
        // coarse pixel, a bilinear sample) is masked with it.
        let usable: Vec<bool> = luma
            .iter()
            .enumerate()
            .map(|(k, &v)| {
                let row_v = ((k / width) as f64 + 0.5) / height as f64;
                row_v <= 1.0 - BOTTOM_MASK
                    && v.is_finite()
                    && v > SATURATED_LOW
                    && v < SATURATED_HIGH
            })
            .collect();
        // A saturated value stays as it is (`usable` masks it); a
        // non-finite one becomes 0 so that box averages stay finite.
        for v in luma.iter_mut().filter(|v| !v.is_finite()) {
            *v = 0.0;
        }
        Equirect {
            width,
            height,
            luma,
            usable,
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    fn at(&self, i: usize, j: usize) -> f64 {
        f64::from(self.luma[j * self.width + i])
    }

    fn ok(&self, i: usize, j: usize) -> bool {
        self.usable[j * self.width + i]
    }

    /// The 2 × 2 box half; a coarse pixel is usable when its four are.
    fn half(&self) -> Equirect {
        let (w, h) = (self.width / 2, self.height / 2);
        let mut luma = Vec::with_capacity(w * h);
        let mut usable = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let px = [
                    (2 * i, 2 * j),
                    (2 * i + 1, 2 * j),
                    (2 * i, 2 * j + 1),
                    (2 * i + 1, 2 * j + 1),
                ];
                let sum: f64 = px.iter().map(|&(x, y)| self.at(x, y)).sum();
                luma.push((sum / 4.0) as f32);
                usable.push(px.iter().all(|&(x, y)| self.ok(x, y)));
            }
        }
        Equirect {
            width: w,
            height: h,
            luma,
            usable,
        }
    }

    /// Smoothed by the binomial `[1, 4, 6, 4, 1] / 16` (a Gaussian of σ =
    /// 1 pixel) along rows (wrapping across the seam) and columns
    /// (clamped); a pixel is usable when its whole 5 × 5 footprint is.
    fn smooth(&self) -> Equirect {
        const TAPS: [f64; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
        let (w, h) = (self.width, self.height);
        let mut rows = vec![0.0f64; w * h];
        let mut rows_ok = vec![false; w * h];
        for j in 0..h {
            for i in 0..w {
                let (mut sum, mut ok) = (0.0, true);
                for (k, t) in TAPS.iter().enumerate() {
                    let x = (i + w + k - 2) % w;
                    sum += t * self.at(x, j);
                    ok &= self.ok(x, j);
                }
                rows[j * w + i] = sum;
                rows_ok[j * w + i] = ok;
            }
        }
        let mut luma = Vec::with_capacity(w * h);
        let mut usable = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let (mut sum, mut ok) = (0.0, true);
                for (k, t) in TAPS.iter().enumerate() {
                    let y = (j + k).saturating_sub(2).min(h - 1);
                    sum += t * rows[y * w + i];
                    ok &= rows_ok[y * w + i];
                }
                luma.push(sum as f32);
                usable.push(ok);
            }
        }
        Equirect {
            width: w,
            height: h,
            luma,
            usable,
        }
    }

    /// Bilinear luma in direction `d`, wrapping across the seam; `None`
    /// in the bottom mask or next to an unusable pixel.
    fn sample(&self, d: DVec3) -> Option<f64> {
        let uv = equirect::from_dir(d);
        let masked = second_frame_masked();
        if masked && uv.y > 1.0 - BOTTOM_MASK {
            return None;
        }
        let (w, h) = (self.width as f64, self.height as f64);
        let x = uv.x * w - 0.5;
        let y = (uv.y * h - 0.5).clamp(0.0, h - 1.0);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let col = |k: f64| (k as i64).rem_euclid(self.width as i64) as usize;
        let row = |k: f64| (k as usize).min(self.height - 1);
        let (i0, i1, j0, j1) = (col(x0), col(x0 + 1.0), row(y0), row(y0 + 1.0));
        if masked && !(self.ok(i0, j0) && self.ok(i1, j0) && self.ok(i0, j1) && self.ok(i1, j1)) {
            return None;
        }
        let top = self.at(i0, j0) * (1.0 - fx) + self.at(i1, j0) * fx;
        let bottom = self.at(i0, j1) * (1.0 - fx) + self.at(i1, j1) * fx;
        Some(top * (1.0 - fy) + bottom * fy)
    }
}

fn check_size(width: usize, height: usize, len: usize) -> Result<(), VisualError> {
    let ok = height >= MIN_HEIGHT
        && height.is_multiple_of(2)
        && height.checked_mul(2) == Some(width)
        && width.checked_mul(height) == Some(len);
    if ok {
        Ok(())
    } else {
        Err(VisualError::BadSize { width, height, len })
    }
}

/// The picture's rotation from frame `a` to frame `b` (see the module
/// docs), from no turn.
pub fn rotation_between(a: &Equirect, b: &Equirect) -> Result<VisualRotation, VisualError> {
    rotation_between_from(a, b, DVec3::ZERO)
}

/// The picture's rotation from frame `a` to frame `b`, starting from the
/// guess `phi` (`d_b = exp(phi) · d_a`, radians; the gyro's `−M φ_gyro`
/// when known). A non-finite guess starts from no turn.
pub fn rotation_between_from(
    a: &Equirect,
    b: &Equirect,
    phi: DVec3,
) -> Result<VisualRotation, VisualError> {
    if (a.width, a.height) != (b.width, b.height) {
        return Err(VisualError::SizeMismatch {
            a: (a.width, a.height),
            b: (b.width, b.height),
        });
    }
    let start = if phi.is_finite() { phi } else { DVec3::ZERO };
    let (a, b) = (&a.smooth(), &b.smooth());
    let (ca, cb) = (a.half(), b.half());
    let coarse = align(&ca, &cb, spline::exp(start))?;
    let fine = align(a, b, coarse.rotation)?;
    Ok(VisualRotation {
        phi: spline::log(fine.rotation),
        rms: fine.rms,
        pixels: fine.pixels,
        iterations: [coarse.iterations, fine.iterations],
        converged: fine.converged,
    })
}

/// One level's result.
#[derive(Debug, Clone, Copy)]
struct Level {
    rotation: DQuat,
    rms: f64,
    pixels: usize,
    iterations: usize,
    converged: bool,
}

/// A template pixel: its direction, value, weight and Jacobian.
#[derive(Debug, Clone, Copy)]
struct Template {
    d: DVec3,
    value: f64,
    weight: f64,
    jacobian: DVec3,
}

/// The template's pixels that take part: inside the masks, with all four
/// neighbours usable, off the top and bottom rows.
fn template(a: &Equirect) -> Vec<Template> {
    let (w, h) = (a.width, a.height);
    let per_lon = w as f64 / TAU;
    let per_lat = h as f64 / PI;
    let mut out = Vec::with_capacity(w * h);
    for j in 1..h - 1 {
        let v = (j as f64 + 0.5) / h as f64;
        if v > 1.0 - BOTTOM_MASK {
            continue;
        }
        for i in 0..w {
            let (il, ir) = ((i + w - 1) % w, (i + 1) % w);
            let near = [(i, j), (il, j), (ir, j), (i, j - 1), (i, j + 1)];
            if !near.iter().all(|&(x, y)| a.ok(x, y)) {
                continue;
            }
            let d = equirect::to_dir(DVec2::new((i as f64 + 0.5) / w as f64, v));
            let lat = d.y.clamp(-1.0, 1.0).asin();
            let lon = d.x.atan2(-d.z);
            let (sl, cl) = lat.sin_cos();
            let (so, co) = lon.sin_cos();
            let east = DVec3::new(co, 0.0, so);
            let north = DVec3::new(-sl * so, cl, sl * co);
            // Per pixel, then per radian of longitude and latitude (rows
            // run down, latitude up), then per radian on the sphere.
            let dlon = 0.5 * (a.at(ir, j) - a.at(il, j)) * per_lon;
            let dlat = -0.5 * (a.at(i, j + 1) - a.at(i, j - 1)) * per_lat;
            let grad = east * (dlon / cl) + north * dlat;
            out.push(Template {
                d,
                value: a.at(i, j),
                weight: cl,
                jacobian: d.cross(grad),
            });
        }
    }
    out
}

/// Gauss-Newton at one level from `start` (`d_b = R d_a`).
fn align(a: &Equirect, b: &Equirect, start: DQuat) -> Result<Level, VisualError> {
    let pixels = template(a);
    let needed = ((a.width * a.height) as f64 * MIN_PIXEL_FRACTION).ceil() as usize;
    let mut r = start.normalize();
    let mut last = Level {
        rotation: r,
        rms: f64::NAN,
        pixels: 0,
        iterations: 0,
        converged: false,
    };
    for iteration in 1..=MAX_ITERATIONS {
        let m = DMat3::from_quat(r);
        let mut hess = [[0.0; 3]; 3];
        let mut grad = DVec3::ZERO;
        let (mut used, mut sse, mut wsum) = (0usize, 0.0, 0.0);
        for p in &pixels {
            let Some(bv) = b.sample(m * p.d) else {
                continue;
            };
            let e = bv - p.value;
            let j = p.jacobian.to_array();
            for (r, row) in hess.iter_mut().enumerate() {
                for (c, h) in row.iter_mut().enumerate() {
                    *h += p.weight * j[r] * j[c];
                }
            }
            grad += p.jacobian * (p.weight * e);
            used += 1;
            sse += p.weight * e * e;
            wsum += p.weight;
        }
        if used < needed {
            return Err(VisualError::TooFewPixels {
                used,
                needed,
                width: a.width,
                height: a.height,
            });
        }
        let (values, _) = symmetric_eigen(hess);
        let (lo, hi) = values
            .iter()
            .fold((f64::INFINITY, 0.0_f64), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
        let condition = lo / hi;
        if condition.is_nan() || condition < MIN_CONDITION {
            return Err(VisualError::Untextured { condition });
        }
        let h = DMat3::from_cols_array_2d(&hess);
        let delta = h.inverse() * grad;
        r = (r * spline::exp(-delta)).normalize();
        let turn = spline::log(r).length();
        if turn.is_nan() || turn > MAX_TURN {
            return Err(VisualError::Diverged {
                turn_deg: turn.to_degrees(),
            });
        }
        let converged = delta.length() < STEP_TOL;
        last = Level {
            rotation: r,
            rms: (sse / wsum).sqrt(),
            pixels: used,
            iterations: iteration,
            converged,
        };
        if converged {
            break;
        }
    }
    Ok(last)
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::{at_most, must_fail};

    use super::*;

    const W: usize = 256;
    const H: usize = 128;
    const DEG: f64 = PI / 180.0;

    /// m4-plan 7.4's procedural scene (stabilize's rung 2) as luma: a
    /// smooth checker and three great-circle bands, the three colours
    /// averaged as Rec. 709 weighs them.
    fn scene(d: DVec3) -> f64 {
        let checker = (5.0 * d.x).sin() * (5.0 * d.y).sin() * (5.0 * d.z).sin();
        let band = |x: f64| (-x * x / (2.0 * 0.15 * 0.15)).exp();
        let rgb = [
            0.5 + 0.25 * checker + 0.2 * band(d.x),
            0.5 - 0.25 * checker + 0.2 * band(d.z),
            0.5 + 0.1 * (3.0 * d.y + d.x).sin() + 0.2 * band(d.y),
        ];
        0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
    }

    /// What a camera at `c` (world from rig) records: each rig pixel sees
    /// the world at `c · d_rig`.
    fn render(c: DQuat) -> Vec<f32> {
        (0..H)
            .flat_map(|j| (0..W).map(move |i| (i, j)))
            .map(|(i, j)| {
                let uv = DVec2::new((i as f64 + 0.5) / W as f64, (j as f64 + 0.5) / H as f64);
                scene(c * equirect::to_dir(uv)) as f32
            })
            .collect()
    }

    /// SplitMix64 and Box–Muller, for the noise.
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
            let v = self.uniform();
            (-2.0 * u.ln()).sqrt() * (TAU * v).cos()
        }

        fn unit(&mut self) -> DVec3 {
            DVec3::new(self.gaussian(), self.gaussian(), self.gaussian()).normalize()
        }
    }

    /// The JPEG standard's luminance quantisation table (ITU-T T.81 Annex
    /// K.1), row by row.
    const JPEG_LUMA: [f64; 64] = [
        16., 11., 10., 16., 24., 40., 51., 61., 12., 12., 14., 19., 26., 58., 60., 55., 14., 13.,
        16., 24., 40., 57., 69., 56., 14., 17., 22., 29., 51., 87., 80., 62., 18., 22., 37., 56.,
        68., 109., 103., 77., 24., 35., 55., 64., 81., 104., 113., 92., 49., 64., 78., 87., 103.,
        121., 120., 101., 72., 92., 95., 98., 112., 100., 103., 99.,
    ];

    /// JPEG-like damage: sensor noise (Gaussian, σ = 1 % of full scale)
    /// then a real JPEG round trip of the luma at quality 75 (8 × 8
    /// DCT-II, the standard table scaled as libjpeg scales it, rounding of
    /// the coefficients, the inverse, 8 bits), so the blocks' DC and edge
    /// errors are JPEG's own rather than a guess at them.
    fn jpeg_like(img: &[f32], rng: &mut Rng) -> Vec<u8> {
        let noisy: Vec<f64> = img
            .iter()
            .map(|&v| (f64::from(v) + 0.01 * rng.gaussian()).clamp(0.0, 1.0) * 255.0 - 128.0)
            .collect();
        // libjpeg's scaling: quality 75 → 50 %.
        let q: Vec<f64> = JPEG_LUMA
            .iter()
            .map(|&t| ((t * 50.0 + 50.0) / 100.0).floor().max(1.0))
            .collect();
        let c = |u: usize| if u == 0 { 0.5_f64.sqrt() } else { 1.0 };
        let basis = |x: usize, u: usize| ((2 * x + 1) as f64 * u as f64 * PI / 16.0).cos();
        let mut out = vec![0u8; W * H];
        for by in 0..H / 8 {
            for bx in 0..W / 8 {
                let at = |x: usize, y: usize| noisy[(by * 8 + y) * W + bx * 8 + x];
                let mut coef = [0.0; 64];
                for v in 0..8 {
                    for u in 0..8 {
                        let mut sum = 0.0;
                        for y in 0..8 {
                            for x in 0..8 {
                                sum += at(x, y) * basis(x, u) * basis(y, v);
                            }
                        }
                        let f = 0.25 * c(u) * c(v) * sum;
                        coef[v * 8 + u] = (f / q[v * 8 + u]).round() * q[v * 8 + u];
                    }
                }
                for y in 0..8 {
                    for x in 0..8 {
                        let mut sum = 0.0;
                        for v in 0..8 {
                            for u in 0..8 {
                                sum += c(u) * c(v) * coef[v * 8 + u] * basis(x, u) * basis(y, v);
                            }
                        }
                        let p = (0.25 * sum + 128.0).round().clamp(0.0, 255.0);
                        out[(by * 8 + y) * W + bx * 8 + x] = p as u8;
                    }
                }
            }
        }
        out
    }

    /// The picture's turn between a camera at `c0` and one turned by `psi`
    /// in the rig: `exp(φ_vis) = C₁⁻¹ C₀ = exp(−ψ)`.
    fn truth(psi: DVec3) -> DVec3 {
        -psi
    }

    /// The error of the estimate against the truth, degrees.
    fn error_deg(phi: DVec3, want: DVec3) -> f64 {
        spline::log(spline::exp(want).inverse() * spline::exp(phi))
            .length()
            .to_degrees()
    }

    /// Cases: turns of 0.5° to 10° about axes spread over the sphere, from
    /// cameras in several orientations.
    fn cases() -> Vec<(DQuat, DVec3)> {
        let mut rng = Rng(0x5649_5355_414c);
        let mut out = Vec::new();
        for &deg in &[0.5, 1.0, 2.0, 3.5, 5.0, 7.5, 10.0] {
            for _ in 0..3 {
                let c0 = spline::exp(rng.unit() * (rng.uniform() * PI));
                out.push((c0, rng.unit() * deg * DEG));
            }
        }
        out
    }

    fn worst_error(noisy: bool, flip_sign: bool) -> f64 {
        let mut rng = Rng(7);
        let mut worst: f64 = 0.0;
        for (c0, psi) in cases() {
            let (a, b) = (render(c0), render(c0 * spline::exp(psi)));
            let (a, b) = if noisy {
                (
                    Equirect::from_u8(W, H, &jpeg_like(&a, &mut rng)).unwrap(),
                    Equirect::from_u8(W, H, &jpeg_like(&b, &mut rng)).unwrap(),
                )
            } else {
                (
                    Equirect::from_f32(W, H, &a).unwrap(),
                    Equirect::from_f32(W, H, &b).unwrap(),
                )
            };
            let got = rotation_between(&a, &b).unwrap();
            let want = if flip_sign { psi } else { truth(psi) };
            worst = worst.max(error_deg(got.phi, want));
        }
        worst
    }

    /// m4-plan 8.3: the procedural scene turned by 0.5° to 10° is
    /// measured within 0.05°. The control: the rig's turn taken for the
    /// picture's (the sign 8.2 warns of) is off by twice the turn.
    #[test]
    fn known_turns_within_0_05_deg() {
        let worst = worst_error(false, false);
        eprintln!("clean: worst {worst:.4}°");
        assert!(at_most(worst, 0.05).passes() == Some(true), "{worst}°");
        let off = must_fail(
            "the rig's turn taken for the picture's",
            at_most(worst_error(false, true), 0.05),
        );
        assert!(off > 0.9, "{off}");
    }

    /// m4-plan 8.3: with JPEG-like noise, in 8 bits, within 0.15°
    /// (measured 0.087° at worst). The plan doesn't say how much noise;
    /// this takes 1 % sensor noise through a real JPEG at quality 75.
    /// Ad-hoc block offsets of σ 0.5 % per 8 × 8 block instead (about 4.5
    /// times JPEG's own DC error at that quality) gave 0.22°: on this
    /// smooth, low-contrast scene each 11° block's offset looks like
    /// picture, and there are only ~430 of them.
    #[test]
    fn known_turns_with_noise_within_0_15_deg() {
        let worst = worst_error(true, false);
        eprintln!("noisy: worst {worst:.4}°");
        assert!(at_most(worst, 0.15).passes() == Some(true), "{worst}°");
    }

    /// The sign (m4-plan 8.2, the plan skeptic's correction): a rig
    /// turning right (yaw, about −Y) sees its picture turn left, so a
    /// landmark ahead moves to the left of the frame.
    #[test]
    fn picture_turns_against_the_rig() {
        let psi = DVec3::NEG_Y * 5.0 * DEG; // the rig yaws 5° right
        let a = Equirect::from_f32(W, H, &render(DQuat::IDENTITY)).unwrap();
        let b = Equirect::from_f32(W, H, &render(spline::exp(psi))).unwrap();
        let phi = rotation_between(&a, &b).unwrap().phi;
        // The world's forward was dead ahead; it is now 5° to the left.
        let ahead = spline::exp(phi) * DVec3::NEG_Z;
        let lon = ahead.x.atan2(-ahead.z).to_degrees();
        assert!((lon + 5.0).abs() < 0.05, "forward now at {lon}°");
        assert!(error_deg(phi, -psi) < 0.05);
    }

    /// The masks: a saturated band and anything in the bottom 15 % don't
    /// move the answer, while the same band unmasked (values just inside
    /// the usable range, but moving with the rig, as the stick does) pulls
    /// it.
    #[test]
    fn stick_and_highlights_are_masked() {
        let psi = DVec3::new(0.3, -1.0, 0.2).normalize() * 4.0 * DEG;
        let (mut a, mut b) = (render(DQuat::IDENTITY), render(spline::exp(psi)));
        // A stick fixed in the rig: dark in the bottom 20 rows of both.
        for img in [&mut a, &mut b] {
            for j in H - 19..H {
                for i in 0..W {
                    img[j * W + i] = 0.1 + 0.3 * ((i / 6) % 2) as f32;
                }
            }
            // A clipped sky patch fixed in the rig.
            for j in 20..30 {
                for i in 100..140 {
                    img[j * W + i] = 1.0;
                }
            }
        }
        let est = |a: &[f32], b: &[f32]| {
            let a = Equirect::from_f32(W, H, a).unwrap();
            let b = Equirect::from_f32(W, H, b).unwrap();
            error_deg(rotation_between(&a, &b).unwrap().phi, -psi)
        };
        let masked = est(&a, &b);
        assert!(masked < 0.05, "{masked}°");
        // Control: the patch at 0.9, not clipped, is aligned and drags
        // the turn towards none.
        for img in [&mut a, &mut b] {
            for j in 20..30 {
                for i in 100..140 {
                    img[j * W + i] = 0.9;
                }
            }
        }
        let dragged = must_fail(
            "a rig-fixed patch left unmasked",
            at_most(est(&a, &b), 0.05),
        );
        assert!(dragged > 0.1, "{dragged}°");
    }

    /// The second frame's masks on their own: a clipped highlight (a
    /// passing car's headlight) and the stick appear in frame `b` only,
    /// where `R d` lands but the template (frame `a`, clean) doesn't mask
    /// them, so only `sample`'s masks keep them out. The control: the same
    /// frames with `sample`'s masks off pull the answer past 0.05°.
    #[test]
    fn second_frame_masks_hold() {
        // A pitch, so that the template's lowest rows land in b's stick.
        let psi = DVec3::new(1.0, 0.3, -0.2).normalize() * 5.0 * DEG;
        let a = render(DQuat::IDENTITY);
        let mut b = render(spline::exp(psi));
        for j in 30..60 {
            for i in 60..140 {
                b[j * W + i] = 1.0;
            }
        }
        for j in H - 19..H {
            for i in 0..W {
                b[j * W + i] = 0.1 + 0.3 * ((i / 6) % 2) as f32;
            }
        }
        let a = Equirect::from_f32(W, H, &a).unwrap();
        let b = Equirect::from_f32(W, H, &b).unwrap();
        let est = || {
            let phi = rotation_between(&a, &b).unwrap().phi;
            error_deg(phi, truth(psi))
        };
        let masked = est();
        eprintln!("b's masks: {masked:.4}°");
        assert!(at_most(masked, 0.05).passes() == Some(true), "{masked}°");
        SECOND_FRAME_UNMASKED.with(|c| c.set(true));
        let unmasked = est();
        SECOND_FRAME_UNMASKED.with(|c| c.set(false));
        eprintln!("b unmasked: {unmasked:.4}°");
        must_fail("frame b's masks off", at_most(unmasked, 0.05));
    }

    /// The weights are each pixel's solid angle (m4-plan 8.2): over the
    /// template, `Σ cos(latitude) Δλ Δφ` is the area of the band it covers
    /// (rows 1 to the last above the bottom mask), to the midpoint rule's
    /// 1e-4. The control: one weight per pixel (the stretched polar rows
    /// counted as much as the equator's) misses it.
    #[test]
    fn weights_are_solid_angle() {
        let a = Equirect::from_f32(W, H, &render(DQuat::IDENTITY)).unwrap();
        let t = template(&a);
        let cell = (TAU / W as f64) * (PI / H as f64);
        // Rows 1 to the last whose row below is still above the mask (its
        // central difference needs it), every column (the scene has no
        // clipped pixel).
        let last = (0..H)
            .rev()
            .find(|&j| (j as f64 + 1.5) / H as f64 <= 1.0 - BOTTOM_MASK)
            .unwrap();
        assert_eq!(t.len(), last * W);
        let lat = |row_edge: f64| FRAC_PI_2 - PI * row_edge / H as f64;
        let area = TAU * (lat(1.0).sin() - lat(last as f64 + 1.0).sin());
        let weighted: f64 = t.iter().map(|p| p.weight * cell).sum();
        let rel = |x: f64| (x - area).abs() / area;
        eprintln!(
            "weights: {:.2e} off; one each: {:.2e}",
            rel(weighted),
            rel(t.len() as f64 * cell)
        );
        assert!(at_most(rel(weighted), 1e-4).passes() == Some(true));
        must_fail(
            "one weight per pixel",
            at_most(rel(t.len() as f64 * cell), 1e-4),
        );
    }

    #[test]
    fn sizes_are_checked() {
        assert!(matches!(
            Equirect::from_u8(30, 16, &[0; 480]),
            Err(VisualError::BadSize { .. })
        ));
        assert!(matches!(
            Equirect::from_u8(16, 8, &[0; 128]),
            Err(VisualError::BadSize { .. })
        ));
        assert!(matches!(
            Equirect::from_u8(32, 16, &[0; 511]),
            Err(VisualError::BadSize { .. })
        ));
        let a = Equirect::from_u8(32, 16, &[100; 512]).unwrap();
        let b = Equirect::from_u8(64, 32, &[100; 2048]).unwrap();
        assert!(matches!(
            rotation_between(&a, &b),
            Err(VisualError::SizeMismatch { .. })
        ));
    }

    /// A blank picture has nothing to align by; a clipped one has no
    /// pixels.
    #[test]
    fn blank_and_clipped_pictures_refuse() {
        let blank = Equirect::from_u8(W, H, &vec![128; W * H]).unwrap();
        assert!(matches!(
            rotation_between(&blank, &blank),
            Err(VisualError::Untextured { .. })
        ));
        let white = Equirect::from_u8(W, H, &vec![255; W * H]).unwrap();
        assert!(matches!(
            rotation_between(&white, &white),
            Err(VisualError::TooFewPixels { .. })
        ));
    }

    /// No turn gives no turn, exactly enough.
    #[test]
    fn same_frame_is_no_turn() {
        let a = Equirect::from_f32(W, H, &render(spline::exp(DVec3::new(0.2, 0.5, -0.1)))).unwrap();
        let r = rotation_between(&a, &a).unwrap();
        assert!(r.phi.length() < 1e-9, "{}", r.phi);
        assert!(r.converged);
    }
}
