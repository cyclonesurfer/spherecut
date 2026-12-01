//! The picture's own rotation between two frames (m4-plan 8.2, D105), for
//! Sync when the file's timing can't be trusted.
//!
//! Two low-resolution equirects of the rig's picture at Off (luma, width
//! twice the height: 256 × 128 in m4-plan 8.2, 512 × 256 recommended,
//! see "Working size" below) are aligned directly on the sphere: no
//! features and no OpenCV, only the pixels (D105). The answer is the
//! rotation vector `φ_vis` with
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
//!   0.093° without it, 0.087° with, by least squares over the whole
//!   sphere; the clean one unchanged, 0.002°; with the band and the
//!   robust weights the worst cases are 0.100° noisy and 0.0034° clean,
//!   from 0.087° and 0.0021°). On Pat's frames, with the
//!   band and the robust weights, take 009 at 512 × 256 is 0.056° from
//!   the gyro with it and 0.075° without (though 0.084° and 0.071° from
//!   SIFT, which shares the unsmoothed pixels' error), and take 010 at
//!   256 × 128 measures 0.92 of SIFT's turns with it, 0.83 without.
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
//! * **A band of latitude** \[design, beyond the plan\]: the template
//!   takes only rows within 45° of the rig's horizon ([`MAX_LATITUDE`];
//!   the second frame is still sampled wherever `R d` lands). See "The
//!   rolling shutter" below.
//! * **Robust weights** \[design, beyond the plan\]: at each level, once
//!   least squares has converged, the residuals' scale is taken from
//!   their median absolute value (`σ = 1.4826 · MAD`, at least one 8-bit
//!   step), and Gauss-Newton runs on from there with each pixel's weight
//!   also multiplied by Tukey's biweight `(1 − (e/c)²)²` of its residual
//!   `e` (0 past `c = 4.685 σ`), recomputed at each step (iteratively
//!   reweighted least squares). A pixel of weight 0 is not counted as
//!   aligned ([`VisualRotation::pixels`], the minimum). Reweighting makes
//!   the robust rounds converge only linearly, so they stop at a step
//!   under 1e-6 rad rather than least squares' 1e-9 (see "Cost"). See
//!   "Why robust" below.
//!
//! The rows inside the band keep their central differences (from the
//! rows beside them, inside it or not) and carry their `cos(latitude)`.
//!
//! # Why robust
//!
//! On Pat's stitched frames least squares alone underestimated the turn:
//! on 50 pairs of take 009 the median of `|φ_vis| / |φ_SIFT|` was 0.79,
//! with a median vector error of 0.43° at 512 × 256 against SIFT, and
//! 0.40° against the gyro itself (−M φ_gyro at δ_cam = −1.5 ms, the X5's
//! mount). The cause is content fixed in the rig above the 15 % mask:
//! the mount around the lenses, Pat's hands, face and body (Pat walks
//! close to the camera), which take up the bottom third of the sphere and
//! more. They don't move with the scene, so least squares, which weighs
//! every pixel's squared residual, settles between the scene's turn and
//! none. It is a property of the cost, not of the solver: started from
//! the SIFT answer, least squares walks back to the same 0.79; brightness
//! between frames changes by 0.5 % (gain 0.995 at the median) and the
//! residual maps at the SIFT turn are bright exactly on the rig-fixed
//! regions. Masking the bottom 32 % instead of 15 % takes the ratio to
//! 0.98, but a mask can't follow hands. Tukey's weights drop the pixels
//! whose residual is many times the typical one, which the rig-fixed ones
//! are at the scene's turn; with them (and the band below) the ratio is
//! 1.007 and the vector error against the gyro 0.056° (512 × 256; SIFT's
//! own is 0.10°).
//! `rig_fixed_foreground_is_rejected` reproduces the bias on the
//! procedural scene, and its control shows least squares alone dragged.
//!
//! # The rolling shutter
//!
//! Each frame's rows are exposed at different times, and the picture's
//! turn is measured at the time of the rows that carry its weight. On
//! take 009 (512 × 256, 50 pairs), the δ that best fits the gyro moves
//! with the latitude of the pixels aligned: −7 ms from above 45° alone,
//! −4 ms from 10° to 45°, about −1 ms from a band of ±30° or ±45° around
//! the horizon (the median residual's minimum; the bootstrap's 90 % within
//! about ±1.5 ms), and −0.7 ms from SIFT's features, which sit mostly
//! near the horizon. Over the whole sphere, with the rig-fixed lower part
//! rejected, the weight sits above the horizon and Sync found δ = −4.0
//! ms (X5 mount) and −2.8 ms (fitted) against 3.4's −1.5 ms; with the
//! band it finds −1.2 ms and −2.3 ms, at a median residual of 0.056°
//! and 0.047°. The frame's stamp is thus the horizon rows' time, as 3.4
//! measured it with SIFT, and the band keeps the visual turn on that
//! clock. The rows below the horizon say the same from the other side:
//! aligned alone (−45° to −10°, robust weights on) they fit δ = +6.0 ms,
//! though at a median residual of 0.39°, as most of what they hold is
//! rig-fixed. Above 45° alone the residual against the gyro is the
//! lowest of any band (0.043°) but at −7 ms: the band throws those clean
//! rows away to keep the clock.
//!
//! The band is thus an X5 calibration ([`MAX_LATITUDE`], D105's
//! addendum), not a property of the method: it assumes the stamp is the
//! horizon rows' time. It costs some agreement: against the gyro the
//! median error on take 009 is 0.056° with the band and 0.047° without
//! (512 × 256); against SIFT, take 010 is 0.180° with it and 0.161°
//! without, all 75 pairs 0.094° and 0.117°. The better fix is a per-row
//! time in Sync (a rolling-shutter model, `t = t_frame + k · latitude`),
//! which would let every latitude count; it is not in M4.
//!
//! # Working size
//!
//! 512 × 256 is recommended for Sync: against the gyro on take 009 the
//! median error is 0.056° at 512 × 256 and 0.063° at 256 × 128, and on
//! take 010 (the camera handled, hands over the lenses) 0.104° and
//! 0.175°, where 256 × 128 also measures the turns short (median ratio
//! 0.92 against SIFT, 0.985 at 512 × 256).
//!
//! # Cost
//!
//! The robust rounds cost time. On the 75 pairs of takes 009 and 010, in
//! release on one core, a pair's median time is 0.32 s at 512 × 256 and
//! 0.064 s at 256 × 128, against 0.12 s and 0.023 s for least squares
//! alone (2.7 and 2.8 times); full-size steps 12 to 93, against 4 to 23.
//! With the robust rounds held to least squares' 1e-9 rad it was 0.52 s
//! and 0.125 s, with a sixth of the pairs stopped at the step cap on
//! steps of 1e-6 to 1e-8 rad; 1e-6 gives the same answers to 0.001°.
//!
//! [`VisualRotation::converged`] false now marks a pair whose robust cost
//! has no clear minimum: 3 of take 010's 25 pairs at 512 × 256 (hands
//! over the lenses), two of them 0.96° and 0.49° from SIFT, still
//! creeping by 3e-5 rad a step at the cap. None on take 009.
//!
//! # What it doesn't catch
//!
//! The estimator aligns whatever it is given. Two unrelated frames, or
//! noise, still give an answer (18° and 3° in review), with only a high
//! [`VisualRotation::rms`] and `converged` false to show it; the robust
//! scale follows the residuals, so the weights reject at most about half
//! the pixels and the minimum count can't refuse them either. Sync's
//! trimmed fit and its median-residual refusal are what keep such pairs
//! out.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use glam::{DMat3, DQuat, DVec2, DVec3};
use spherecut_sphere::{equirect, spline};

use crate::sync::symmetric_eigen;

/// The fraction of rows masked at the bottom (the stick or tripod,
/// m4-plan 8.2).
pub const BOTTOM_MASK: f64 = 0.15;

/// The template's rows lie within this latitude of the rig's horizon
/// (45°, radians): the rolling shutter's band (module docs, "The rolling
/// shutter"; D105's addendum).
///
/// An X5 calibration, not a property of the method: it assumes that the
/// frame's stamp is the time of the rows at the rig's horizon, as 3.4
/// measured on the X5 with SIFT. A camera whose stamp is another row's
/// time (or a later per-row time model in Sync) would set it otherwise.
pub const MAX_LATITUDE: f64 = FRAC_PI_2 / 2.0;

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

/// Gauss-Newton steps per level and phase (least squares, robust), at most.
const MAX_ITERATIONS: usize = 40;

/// A least-squares step under this (radians) has converged.
const STEP_TOL: f64 = 1e-9;

/// A robust step under this (radians, 6e-5°) has converged. Reweighted at
/// each step, the robust rounds converge only linearly (each step about
/// 0.9 of the last on Pat's frames), so least squares' 1e-9 left a sixth
/// of real pairs at [`MAX_ITERATIONS`] with steps of 1e-6 to 1e-8 rad,
/// far below anything Sync can see, at 4 to 6 times the time; with 1e-6
/// the answers are the same to 0.001°.
const ROBUST_STEP_TOL: f64 = 1e-6;

/// The fewest pixels a level must align, as a fraction of its own.
const MIN_PIXEL_FRACTION: f64 = 0.05;

/// Tukey's biweight's width, in units of the residuals' scale: 95 %
/// efficient on Gaussian residuals.
pub const TUKEY_C: f64 = 4.685;

/// The residuals' scale is at least this (one 8-bit step), so that a
/// perfect match doesn't reject everything but its exact pixels.
pub const MIN_SCALE: f64 = 1.0 / 255.0;

/// The robust rounds per level: each takes the scale from the last
/// round's answer and runs Gauss-Newton to convergence with it. The
/// second, from residuals no longer inflated by least squares' pull,
/// takes `rig_fixed_foreground_is_rejected`'s scene from 0.30° to
/// 0.047°; more change nothing on Pat's frames.
const ROBUST_ROUNDS: usize = 2;

/// The median absolute deviation's factor to a Gaussian's σ.
const MAD_TO_SIGMA: f64 = 1.482_6;

/// The smallest ratio of the Gauss-Newton matrix's smallest eigenvalue
/// to its largest: below it, some axis has no texture to turn by.
pub const MIN_CONDITION: f64 = 1e-6;

#[cfg(test)]
thread_local! {
    /// Test only: [`Equirect::sample`] ignores the second frame's masks,
    /// the control of `second_frame_masks_hold` (per test thread).
    static SECOND_FRAME_UNMASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Test only: least squares alone, without the robust weights (the
    /// control of `rig_fixed_foreground_is_rejected`).
    static LEAST_SQUARES_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the robust weights apply: always, outside the control.
fn robust() -> bool {
    #[cfg(test)]
    {
        !LEAST_SQUARES_ONLY.with(std::cell::Cell::get)
    }
    #[cfg(not(test))]
    {
        true
    }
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
    /// The weighted RMS luma residual at the end (0 to 1), the robust
    /// weights included.
    pub rms: f64,
    /// Pixels aligned at the full-size level: sampled in both frames and,
    /// with the robust weights, not rejected by them (weight above 0).
    pub pixels: usize,
    /// Gauss-Newton steps at the coarse and the full-size level (least
    /// squares and the robust steps together).
    pub iterations: [usize; 2],
    /// Whether the full-size level's last step was under its tolerance:
    /// 1e-6 rad for the robust rounds, 1e-9 rad for least squares alone.
    pub converged: bool,
    /// The residuals' scale `σ` the full-size level's robust weights used
    /// (luma, 0 to 1; NaN without them).
    pub scale: f64,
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
        scale: fine.scale,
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
    /// The robust weights' scale (NaN without them).
    scale: f64,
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
        if v > 1.0 - BOTTOM_MASK || (FRAC_PI_2 - PI * v).abs() > MAX_LATITUDE {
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

/// One level from `start` (`d_b = R d_a`): least squares, then the robust
/// weights from its answer (module docs).
fn align(a: &Equirect, b: &Equirect, start: DQuat) -> Result<Level, VisualError> {
    let pixels = template(a);
    let needed = ((a.width * a.height) as f64 * MIN_PIXEL_FRACTION).ceil() as usize;
    let squares = gauss_newton(a, b, &pixels, needed, start.normalize(), None)?;
    if !robust() {
        return Ok(squares);
    }
    let mut level = squares;
    let mut its = squares.iterations;
    for _ in 0..ROBUST_ROUNDS {
        let scale = residual_scale(b, &pixels, level.rotation);
        level = gauss_newton(a, b, &pixels, needed, level.rotation, Some(TUKEY_C * scale))?;
        its += level.iterations;
        level.scale = scale;
    }
    level.iterations = its;
    Ok(level)
}

/// `1.4826 · MAD` of the residuals at `r`, at least [`MIN_SCALE`]: the
/// residuals' median absolute value (their median is near 0 at a
/// least-squares answer).
fn residual_scale(b: &Equirect, pixels: &[Template], r: DQuat) -> f64 {
    let m = DMat3::from_quat(r);
    let mut abs: Vec<f64> = pixels
        .iter()
        .filter_map(|p| b.sample(m * p.d).map(|v| (v - p.value).abs()))
        .collect();
    let mad = if abs.is_empty() {
        0.0
    } else {
        let k = abs.len() / 2;
        *abs.select_nth_unstable_by(k, f64::total_cmp).1
    };
    (MAD_TO_SIGMA * mad).max(MIN_SCALE)
}

/// Gauss-Newton from `start`; with `tukey = Some(c)`, each pixel's weight
/// is also multiplied by Tukey's biweight of its residual, of width `c`,
/// and a pixel it rejects (weight 0) is not counted as aligned.
fn gauss_newton(
    a: &Equirect,
    b: &Equirect,
    pixels: &[Template],
    needed: usize,
    start: DQuat,
    tukey: Option<f64>,
) -> Result<Level, VisualError> {
    let mut r = start;
    let mut last = Level {
        rotation: r,
        rms: f64::NAN,
        pixels: 0,
        iterations: 0,
        converged: false,
        scale: f64::NAN,
    };
    for iteration in 1..=MAX_ITERATIONS {
        let m = DMat3::from_quat(r);
        let mut hess = [[0.0; 3]; 3];
        let mut grad = DVec3::ZERO;
        let (mut used, mut sse, mut wsum) = (0usize, 0.0, 0.0);
        for p in pixels {
            let Some(bv) = b.sample(m * p.d) else {
                continue;
            };
            let e = bv - p.value;
            let w = p.weight
                * match tukey {
                    Some(c) if e.abs() < c => (1.0 - (e / c).powi(2)).powi(2),
                    Some(_) => 0.0,
                    None => 1.0,
                };
            if w <= 0.0 {
                // Rejected by the robust weights: not aligned.
                continue;
            }
            let j = p.jacobian.to_array();
            for (r, row) in hess.iter_mut().enumerate() {
                for (c, h) in row.iter_mut().enumerate() {
                    *h += w * j[r] * j[c];
                }
            }
            grad += p.jacobian * (w * e);
            used += 1;
            sse += w * e * e;
            wsum += w;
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
        let tol = if tukey.is_some() {
            ROBUST_STEP_TOL
        } else {
            STEP_TOL
        };
        let converged = delta.length() < tol;
        last = Level {
            rotation: r,
            rms: (sse / wsum).sqrt(),
            pixels: used,
            iterations: iteration,
            converged,
            scale: f64::NAN,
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
            assert!(got.converged, "{psi}: {:?}", got.iterations);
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
    /// (measured 0.100° at worst; 0.087° by least squares over the whole
    /// sphere, before the band of latitude and the robust weights). The
    /// plan doesn't say how much noise; this takes 1 % sensor noise
    /// through a real JPEG at quality 75.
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
            // A clipped patch fixed in the rig, inside the template's band.
            for j in 44..54 {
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
        // the turn towards none under least squares. (The robust weights
        // alone hold it to 0.050°: this control is the mask's own
        // effect.)
        for img in [&mut a, &mut b] {
            for j in 44..54 {
                for i in 100..140 {
                    img[j * W + i] = 0.9;
                }
            }
        }
        eprintln!("robust, patch unmasked: {:.4}°", est(&a, &b));
        LEAST_SQUARES_ONLY.with(|c| c.set(true));
        let dragged = est(&a, &b);
        LEAST_SQUARES_ONLY.with(|c| c.set(false));
        let dragged = must_fail("a rig-fixed patch left unmasked", at_most(dragged, 0.05));
        assert!(dragged > 0.1, "{dragged}°");
    }

    /// The second frame's masks on their own: a clipped highlight (a
    /// passing car's headlight) and the stick appear in frame `b` only,
    /// where `R d` lands but the template (frame `a`, clean) doesn't mask
    /// them, so only `sample`'s masks keep them out. The control: the same
    /// frames with `sample`'s masks off pull least squares past 0.05° (the
    /// robust weights alone reject them too, 0.004° off, so the control
    /// takes them out to show the masks' own effect).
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
        LEAST_SQUARES_ONLY.with(|c| c.set(true));
        let squares = est();
        eprintln!("b's masks, least squares: {squares:.4}°");
        assert!(at_most(squares, 0.05).passes() == Some(true), "{squares}°");
        SECOND_FRAME_UNMASKED.with(|c| c.set(true));
        let unmasked = est();
        LEAST_SQUARES_ONLY.with(|c| c.set(false));
        eprintln!("b unmasked, robust: {:.4}°", est());
        SECOND_FRAME_UNMASKED.with(|c| c.set(false));
        eprintln!("b unmasked: {unmasked:.4}°");
        must_fail("frame b's masks off", at_most(unmasked, 0.05));
    }

    /// The weights are each pixel's solid angle (m4-plan 8.2): over the
    /// template, `Σ cos(latitude) Δλ Δφ` is the area of the band it covers
    /// (the rows whose centres lie within [`MAX_LATITUDE`] of the horizon,
    /// 32 to 95 of 128, the bottom mask below them), to the midpoint
    /// rule's 1e-4. The control: one weight per pixel (the rows away from
    /// the horizon counted as much as the equator's) misses it.
    #[test]
    fn weights_are_solid_angle() {
        let a = Equirect::from_f32(W, H, &render(DQuat::IDENTITY)).unwrap();
        let t = template(&a);
        let cell = (TAU / W as f64) * (PI / H as f64);
        // The band's rows, every column (the scene has no clipped pixel).
        let lat = |row_edge: f64| FRAC_PI_2 - PI * row_edge / H as f64;
        let rows: Vec<usize> = (0..H)
            .filter(|&j| lat(j as f64 + 0.5).abs() <= MAX_LATITUDE)
            .collect();
        let (first, last) = (rows[0], rows[rows.len() - 1]);
        assert_eq!((first, last), (32, 95));
        assert!((last as f64 + 1.5) / H as f64 <= 1.0 - BOTTOM_MASK);
        assert_eq!(t.len(), rows.len() * W);
        let area = TAU * (lat(first as f64).sin() - lat(last as f64 + 1.0).sin());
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

    /// What the real frames showed (module docs, "Why robust"): content
    /// fixed in the rig above the bottom mask (a mount around the lenses,
    /// hands, the walker's body) drags least squares towards no turn. Two
    /// textured patches move with the rig in both frames, from 15° to 60°
    /// below the horizon on either side and behind (lon ±120° ± 35°),
    /// 12 % of the template's weight. With the robust weights the turn is
    /// within 0.1° (measured 0.047°) and its size within 0.97 to 1.03 of
    /// the truth (0.989), the bounds Pat's frames are held to; the
    /// control, least squares alone, is pulled to 0.43 of the turn, 1.72°
    /// off. This scene's own texture is faint (its turn is 0.05° on its
    /// own), so the patches pull harder here than on take 009, where
    /// least squares measured 0.79 of the turn.
    #[test]
    fn rig_fixed_foreground_is_rejected() {
        let c0 = spline::exp(DVec3::new(0.1, 0.7, -0.2));
        let psi = DVec3::new(0.4, -1.0, 0.3).normalize() * 3.0 * DEG;
        let (mut a, mut b) = (render(c0), render(c0 * spline::exp(psi)));
        let mut fixed = 0.0;
        let mut total = 0.0;
        for j in 0..H {
            for i in 0..W {
                let uv = DVec2::new((i as f64 + 0.5) / W as f64, (j as f64 + 0.5) / H as f64);
                let d = equirect::to_dir(uv);
                let lat = d.y.asin();
                let lon = d.x.atan2(-d.z);
                let side = (lon.abs() - 120.0 * DEG).abs() < 35.0 * DEG;
                let weight = lat.cos() * f64::from(lat.abs() <= MAX_LATITUDE);
                total += weight;
                if side && (-60.0 * DEG..-15.0 * DEG).contains(&lat) {
                    fixed += weight;
                    // A pale, perforated mount: holes on a 10° grid.
                    let v = 0.75 + 0.15 * (6.0 * lon).sin() * (6.0 * lat).sin();
                    for img in [&mut a, &mut b] {
                        img[j * W + i] = v as f32;
                    }
                }
            }
        }
        let share = fixed / total;
        let est = || {
            let a = Equirect::from_f32(W, H, &a).unwrap();
            let b = Equirect::from_f32(W, H, &b).unwrap();
            let phi = rotation_between(&a, &b).unwrap().phi;
            (error_deg(phi, truth(psi)), phi.length() / psi.length())
        };
        let (robust, ratio) = est();
        eprintln!("rig-fixed share {share:.3}: robust {robust:.4}° (ratio {ratio:.4})");
        assert!((0.1..0.15).contains(&share), "{share}");
        assert!(at_most(robust, 0.1).passes() == Some(true), "{robust}°");
        assert!((0.97..=1.03).contains(&ratio), "{ratio}");
        LEAST_SQUARES_ONLY.with(|c| c.set(true));
        let (squares, short) = est();
        LEAST_SQUARES_ONLY.with(|c| c.set(false));
        eprintln!("least squares alone: {squares:.4}° (ratio {short:.4})");
        let off = must_fail("least squares alone", at_most(squares, 0.1));
        assert!(off > 1.0 && short < 0.6, "{off}° {short}");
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

    /// A pixel the robust weights reject (weight 0) is not aligned: it
    /// counts neither in [`VisualRotation::pixels`] nor towards the
    /// minimum, so a level whose weights reject everything refuses for
    /// too few pixels rather than as untextured, and a patch that only
    /// frame `b` has (a passer-by, 40 × 10 pixels of the template) is
    /// left out of the count.
    #[test]
    fn rejected_pixels_are_not_counted() {
        let psi = DVec3::new(0.3, -1.0, 0.2).normalize() * 3.0 * DEG;
        let a = Equirect::from_f32(W, H, &render(DQuat::IDENTITY)).unwrap();
        let mut b = render(spline::exp(psi));
        let t = template(&a);
        let needed = ((W * H) as f64 * MIN_PIXEL_FRACTION).ceil() as usize;
        let clean = Equirect::from_f32(W, H, &b).unwrap();
        // From no turn, a width of 1e-12 rejects every pixel.
        let r = gauss_newton(&a, &clean, &t, needed, DQuat::IDENTITY, Some(1e-12));
        assert!(
            matches!(r, Err(VisualError::TooFewPixels { used: 0, .. })),
            "{r:?}"
        );
        for j in 44..54 {
            for i in 100..140 {
                b[j * W + i] = 0.9;
            }
        }
        let b = Equirect::from_f32(W, H, &b).unwrap();
        let r = rotation_between(&a, &b).unwrap();
        let all = rotation_between(&a, &clean).unwrap().pixels;
        eprintln!("pixels: {} with the patch, {all} without", r.pixels);
        assert!(error_deg(r.phi, truth(psi)) < 0.05);
        assert!(r.pixels + 300 <= all, "{} of {all}", r.pixels);
    }
}
