//! The exposure match's estimator (M3 plan 16; D72): the two lenses'
//! levels compared in their overlap, since the X5 records no per-lens
//! exposure or white balance.
//!
//! Per frame, [`frame_log_ratio`] gives the log ratio L = ln(L1/L0) of
//! block 1's linear light over block 0's, by channel, from the two
//! lenses' strips at the stitch's own rays at unit gain
//! ([`super::strips()`] and [`crate::StillRenderer::strips`]): pixel
//! (i, j) of one strip is paired with (i, j) of the other, and no shift
//! is searched. The cuts come in this order. A sample is one both lenses
//! cover whose luma (by [`super::reading::LUMA`]) is above 0 on both; a
//! sample is left out whole when any channel of either lens passes
//! [`CLIP`]; of the m samples left, the ⌊[`STEEPEST`] · m⌋ with the
//! largest gradient are left out, a sample's gradient being the larger
//! of the two lenses' |∇ ln Y| by central differences, ties going by
//! index; a channel under [`DARK`] on either lens leaves out that
//! channel's ratio only; and each channel's median is taken, none for a
//! channel with fewer than [`MIN_SAMPLES`] left, where the caller holds
//! ([`hold`]). L is stored by calibration block, as
//! [`spherecut_core::project::Gains::Auto`] stores it, and split into
//! the two blocks' gains by `Gains::at` alone.
//!
//! The 4 Hz instants are every [`every_n`]-th frame. The track is
//! smoothed with zero phase ([`smooth`]): a one-pole filter of time
//! constant [`TAU_S`], run forward then backward inside each segment,
//! whose difference form passes a constant bit for bit. A segment
//! restarts at each of record 4's shutter steps past [`STEP_LN`]
//! ([`restarts`]). Every stored ratio keeps within [`LOG_RATIO_MAX`],
//! ln 16, the bound core's validate gives an Auto track, the stored f32
//! within [`LOG_RATIO_MAX_F32`] ([`to_f32`]). [`seam_step`] is rung 1's
//! step across the seam before and after a pair of gains.
//!
//! Its tests sample hand-built [`Strips`] or the CPU reference, never the
//! WGSL under test (4.1 rule 2).

use std::ops::Range;

use spherecut_core::FrameRate;

use super::Strips;
use super::reading::LUMA;
use crate::reference::srgb_oetf;

/// The estimator's version, which an analysed track stores as
/// `Gains::Auto`'s `estimator`.
pub const ESTIMATOR: u32 = 1;

/// A sample with any channel of either lens above this, in linear light,
/// is left out whole, as the shift estimator drops a lens's sample.
pub const CLIP: f64 = 0.95;

/// A channel under this, in linear light, on either lens leaves out that
/// channel's ratio only.
pub const DARK: f64 = 0.01;

/// The share of the samples left that is left out for its gradient, a
/// sample's gradient being the larger of the two lenses' |∇ ln Y|.
pub const STEEPEST: f64 = 0.2;

/// The fewest samples a channel's ratio is taken over: fewer give none.
pub const MIN_SAMPLES: usize = 200;

/// The one-pole filter's time constant, in seconds (16): a =
/// exp(−1/(rate_hz · `TAU_S`)), 0.8119363461506349 at 4 Hz.
pub const TAU_S: f64 = 1.2;

/// The rate [`every_n`] aims at, in samples a second.
pub const RATE_HZ: f64 = 4.0;

/// A frame whose shutter differs from the frame before's by more than
/// this in |Δ ln s| is an exposure step, which restarts the segment.
pub const STEP_LN: f64 = 0.05;

/// The largest |L| an Auto track may hold: ln 16, 2.772588722239781,
/// which `4.0 * LN_2` gives exactly in f64, so that each block's gain,
/// exp(±L/2), keeps within Fixed's 0.25 to 4. Core's validate bounds a
/// stored track under a private name of its own, `AUTO_LOG_RATIO_MAX`,
/// at this value; core doesn't depend on render, so each crate's test
/// holds its own to `4.0 * LN_2`.
pub const LOG_RATIO_MAX: f64 = 4.0 * std::f64::consts::LN_2;

/// The bound of the stored f32 track: 2.7725884914398193, the largest f32
/// not above ln 16 (the nearest f32, 2.7725887298583984, is above it).
pub const LOG_RATIO_MAX_F32: f32 = f32::from_bits(0x4031_7217);

/// Rung 1's measure of the step across the seam, at two pairs of gains
/// ([`seam_step`]; M3 plan 16's `exposure_step_after_match`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// By channel, the mean over the kept pixels of sRGB-OETF(g1 · lens 1)
    /// − sRGB-OETF(g0 · lens 0), in 8-bit display LSB, at the first pair
    /// of gains.
    pub before: [f64; 3],
    /// The same at the second pair of gains.
    pub after: [f64; 3],
    /// The kept pixels: how many the means are taken over.
    pub pixels: usize,
}

/// One frame's L = ln(L1/L0) by channel (M3 plan 16's estimator), block
/// 1's level over block 0's (`strips.lenses` by calibration block, as
/// `Gains::Auto` stores it, so no track's sign is flipped, unlike the
/// fit's gain): the median over the samples both lenses cover that the
/// cuts of the module doc leave, pixel (i, j) of one strip against (i, j)
/// of the other. A channel with fewer than [`MIN_SAMPLES`] samples after
/// the cuts gives none, and so does every channel of two strips whose
/// sizes differ.
pub fn frame_log_ratio(strips: &Strips) -> [Option<f64>; 3] {
    kept(strips)
        .ratios
        .map(|mut ratios| (ratios.len() >= MIN_SAMPLES).then(|| median(&mut ratios)))
}

/// How many frames apart M3 plan 16's 4 Hz instants are at `rate`:
/// round(fps / [`RATE_HZ`]) from the rate's rational in whole numbers, a
/// half rounding up, at least 1. 6 at 25 fps, 7 at 29.97, 15 at 59.94,
/// 30 at 119.88 and 8 at 30.
pub fn every_n(rate: FrameRate) -> u32 {
    let r = rate.as_rational();
    let (num, den) = (i128::from(r.num()), i128::from(r.den()));
    // round(num / (4 den)) = ⌊(num + 2 den) / (4 den)⌋ for num, den > 0.
    let n = (num + 2 * den) / (4 * den);
    u32::try_from(n).unwrap_or(u32::MAX).max(1)
}

/// The rate a track of every `n`-th frame at `rate` is stored at (M3
/// plan 16's `gains.auto` rate): fps / `n` from the rate's rational in
/// one division, num / (den · n), so that `Gains::at` at frame k·n's
/// time reads sample k exactly.
pub fn sample_rate_hz(rate: FrameRate, n: u32) -> f64 {
    let r = rate.as_rational();
    r.num() as f64 / (i128::from(r.den()) * i128::from(n.max(1))) as f64
}

/// The samples' ratios with each gap filled, by channel (M3 plan 16's
/// "holding the last value when fewer than 200 remain"): a missing value
/// takes its segment's last measured value, or its segment's first
/// measured value when none came before it, and a segment measured
/// nowhere takes the nearest measured segment's edge value, the
/// previous segment's last or the next one's first, whichever sample is
/// nearer, the previous on a tie. A channel measured at no sample of the
/// whole track holds 0.0 throughout, no ratio, so that only that channel
/// stands still; `analyse` answers that no channel is measured anywhere
/// as an error of its own. `starts` are the segments' first samples, 0
/// first and ascending, as [`restarts`] gives them; a start of 0 is
/// taken as given, and a start past the track's end is no segment.
pub fn hold(raw: &[[Option<f64>; 3]], starts: &[usize]) -> Vec<[f64; 3]> {
    let segments = segments(raw.len(), starts);
    let mut held = vec![[0.0; 3]; raw.len()];
    for c in 0..3 {
        // Each segment's first and last measured sample, by index.
        let measured: Vec<Option<(usize, usize)>> = segments
            .iter()
            .map(|s| {
                let mut at = s.clone().filter(|&k| raw[k][c].is_some());
                let first = at.next()?;
                Some((first, at.next_back().unwrap_or(first)))
            })
            .collect();
        let value = |k: usize| raw[k][c].unwrap_or(0.0);
        for (i, segment) in segments.iter().enumerate() {
            if let Some((first, _)) = measured[i] {
                let mut last = value(first);
                for k in segment.clone() {
                    if let Some(v) = raw[k][c] {
                        last = v;
                    }
                    held[k][c] = last;
                }
                continue;
            }
            let before = measured[..i]
                .iter()
                .rev()
                .find_map(|m| m.map(|(_, last)| last));
            let after = measured[i + 1..]
                .iter()
                .find_map(|m| m.map(|(first, _)| first));
            let edge = match (before, after) {
                (Some(b), Some(a)) if a - (segment.end - 1) < segment.start - b => Some(a),
                (Some(b), _) => Some(b),
                (None, a) => a,
            };
            let fill = edge.map_or(0.0, value);
            for k in segment.clone() {
                held[k][c] = fill;
            }
        }
    }
    held
}

/// M3 plan 16's zero-phase smoothing of `l` at `rate_hz` samples a
/// second, a one-pole filter run forward then backward inside each
/// segment `[starts[i], starts[i + 1])` and never across one: forward
/// `y[s] = x[s]`, `y[n] = y[n−1] + (1 − a)(x[n] − y[n−1])`; then backward
/// `z[e−1] = y[e−1]`, `z[n] = z[n+1] + (1 − a)(y[n] − z[n+1])`; with a =
/// exp(−1/(`rate_hz` · [`TAU_S`])). In f64, and in this difference form
/// so that a constant passes bit for bit. `starts` are read as [`hold`]
/// reads them.
pub fn smooth(l: &[[f64; 3]], rate_hz: f64, starts: &[usize]) -> Vec<[f64; 3]> {
    let k = 1.0 - (-1.0 / (rate_hz * TAU_S)).exp();
    let mut z = l.to_vec();
    // y[n] = y[n−1] + (1 − a)(x[n] − y[n−1]), each channel apart.
    let step = |y: [f64; 3], x: &mut [f64; 3]| {
        for (x, y) in x.iter_mut().zip(y) {
            *x = y + k * (*x - y);
        }
    };
    for segment in segments(l.len(), starts) {
        for n in segment.start + 1..segment.end {
            step(z[n - 1], &mut z[n]);
        }
        for n in (segment.start..segment.end - 1).rev() {
            step(z[n + 1], &mut z[n]);
        }
    }
    z
}

/// The segments' first samples, which restart at record 4's exposure
/// steps (M3 plan 16): 0 first, then, for each exposure step at frame n
/// (|ln `shutter_s[n]` − ln `shutter_s[n−1]`| > [`STEP_LN`],
/// `shutter_s[n]` being frame n's shutter in seconds), the first sample k
/// whose target frame m_k = `targets[k]` satisfies m_{k−1} < n ≤ m_k, by
/// frame index and never by time. Ascending, none repeated. A step past
/// the last target, or at or before the first, restarts nothing, and a
/// shutter that isn't finite and above 0 makes no step on either side of
/// it.
pub fn restarts(shutter_s: &[f64], targets: &[u64]) -> Vec<usize> {
    let mut starts = vec![0];
    let usable = |s: f64| s.is_finite() && s > 0.0;
    for n in 1..shutter_s.len() {
        let (was, is) = (shutter_s[n - 1], shutter_s[n]);
        if !(usable(was) && usable(is) && (is.ln() - was.ln()).abs() > STEP_LN) {
            continue;
        }
        // The first target at or past frame n, if it has one before it.
        let k = targets.partition_point(|&m| m < n as u64);
        if k >= 1 && k < targets.len() && starts.last() != Some(&k) {
            starts.push(k);
        }
    }
    starts
}

/// The f32 stored for a smoothed L in M3 plan 16's track: `l` converted,
/// then clamped into ±[`LOG_RATIO_MAX_F32`], so that the stored value
/// never passes [`LOG_RATIO_MAX`] (clamped first in f64, ln 16 itself
/// would round up past it). A NaN stays NaN, which core's validate
/// refuses; [`smooth`] makes none from what [`hold`] gives.
pub fn to_f32(l: f64) -> f32 {
    (l as f32).clamp(-LOG_RATIO_MAX_F32, LOG_RATIO_MAX_F32)
}

/// The step across the seam of `strips` at two pairs of gains, `before`
/// and `after`, each by block (g0, then g1) and linear: [`Step`] over one
/// kept set, the pixels both lenses cover where neither lens, at unit
/// gain or at either pair, passes [`CLIP`] in linear light. The measure
/// of M3 plan 16's `exposure_step_after_match` and of the planted-gain
/// test. With no pixel kept (or strips whose sizes differ), `before` and
/// `after` are NaN and `pixels` 0.
pub fn seam_step(strips: &Strips, before: [[f64; 3]; 2], after: [[f64; 3]; 2]) -> Step {
    let [l0, l1] = &strips.lenses;
    let mut sums = [[0.0; 3]; 2];
    let mut pixels = 0usize;
    if same_size(strips) {
        for i in 0..l0.rgb.len() {
            if !(l0.valid[i] && l1.valid[i]) {
                continue;
            }
            let (a, b) = (l0.rgb[i], l1.rgb[i]);
            let under =
                |g: [[f64; 3]; 2]| (0..3).all(|c| g[0][c] * a[c] <= CLIP && g[1][c] * b[c] <= CLIP);
            if !(under([[1.0; 3]; 2]) && under(before) && under(after)) {
                continue;
            }
            pixels += 1;
            for (sum, g) in sums.iter_mut().zip([before, after]) {
                for c in 0..3 {
                    sum[c] += (srgb_oetf(g[1][c] * b[c]) - srgb_oetf(g[0][c] * a[c])) * 255.0;
                }
            }
        }
    }
    let mean = |sum: [f64; 3]| {
        sum.map(|s| {
            if pixels == 0 {
                f64::NAN
            } else {
                s / pixels as f64
            }
        })
    };
    Step {
        before: mean(sums[0]),
        after: mean(sums[1]),
        pixels,
    }
}

/// What the cuts leave of one frame's samples.
#[derive(Debug, Clone, PartialEq)]
struct Kept {
    /// Each channel's ln(L1/L0) over the samples the cuts leave it.
    ratios: [Vec<f64>; 3],
    /// The samples both lenses cover with a luma above 0.
    valid: usize,
    /// Of those, the samples left out whole for a channel past [`CLIP`].
    clipped: usize,
    /// Of the rest, the samples left out for their gradient.
    steepest: usize,
}

/// The cuts of the module doc in their order, each channel's ratios what
/// [`frame_log_ratio`] takes its median of, with the counts each cut
/// took. Strips whose sizes differ leave nothing.
fn kept(strips: &Strips) -> Kept {
    let [l0, l1] = &strips.lenses;
    let mut kept = Kept {
        ratios: [Vec::new(), Vec::new(), Vec::new()],
        valid: 0,
        clipped: 0,
        steepest: 0,
    };
    if !same_size(strips) {
        return kept;
    }
    let grad = steepness(strips);
    let valid: Vec<usize> = (0..grad.len()).filter(|&i| grad[i].is_some()).collect();
    let mut left: Vec<usize> = valid
        .iter()
        .copied()
        .filter(|&i| l0.rgb[i].iter().chain(&l1.rgb[i]).all(|&v| v <= CLIP))
        .collect();
    kept.valid = valid.len();
    kept.clipped = valid.len() - left.len();
    let g = |i: usize| grad[i].unwrap_or(0.0);
    left.sort_by(|&i, &j| g(j).total_cmp(&g(i)).then(i.cmp(&j)));
    kept.steepest = (left.len() as f64 * STEEPEST).floor() as usize;
    for &i in &left[kept.steepest..] {
        for (c, ratios) in kept.ratios.iter_mut().enumerate() {
            let (a, b) = (l0.rgb[i][c], l1.rgb[i][c]);
            if a >= DARK && b >= DARK {
                ratios.push((b / a).ln());
            }
        }
    }
    kept
}

/// Each sample's gradient, the larger of the two lenses' |∇ ln Y|
/// ([`gradients`]), where both lenses cover it with a luma above 0; none
/// elsewhere. The larger, so that an edge one lens sees and the other
/// doesn't (a misregistered edge, or parallax) is as steep as the lens
/// that sees it makes it. The strips are of one size ([`same_size`]).
fn steepness(strips: &Strips) -> Vec<Option<f64>> {
    let [a, b] = gradients(strips);
    a.into_iter()
        .zip(b)
        .map(|(a, b)| Some(a?.max(b?)))
        .collect()
}

/// Each lens's |∇ ln Y| at each sample, with Y = [`LUMA`] · rgb, where
/// that lens covers it with a luma above 0; none elsewhere. By central
/// differences over its neighbours that are covered with a luma above 0,
/// one-sided where only one of a pair is, and 0 along an axis where
/// neither is; along the strip, which runs the whole turn of φ, the first
/// and last columns are neighbours. The strips are of one size
/// ([`same_size`]).
fn gradients(strips: &Strips) -> [Vec<Option<f64>>; 2] {
    let (w, h) = (
        strips.lenses[0].width as usize,
        strips.lenses[0].height as usize,
    );
    let lens = |strip: &super::Strip| -> Vec<Option<f64>> {
        let ln_y: Vec<Option<f64>> = strip
            .rgb
            .iter()
            .zip(&strip.valid)
            .map(|(rgb, &valid)| {
                let y: f64 = rgb.iter().zip(LUMA).map(|(v, w)| v * w).sum();
                (valid && y > 0.0).then(|| y.ln())
            })
            .collect();
        (0..w * h)
            .map(|i| {
                let here = ln_y[i]?;
                let (x, y) = (i % w, i / w);
                let along = |dx: isize| {
                    (w >= 3)
                        .then(|| ln_y[y * w + (x as isize + dx).rem_euclid(w as isize) as usize])
                        .flatten()
                };
                let across = |dy: isize| {
                    let y = y as isize + dy;
                    (0..h as isize)
                        .contains(&y)
                        .then(|| ln_y[y as usize * w + x])
                        .flatten()
                };
                let gx = difference(here, along(-1), along(1));
                let gy = difference(here, across(-1), across(1));
                Some(gx.hypot(gy))
            })
            .collect()
    };
    [lens(&strips.lenses[0]), lens(&strips.lenses[1])]
}

/// The derivative at a sample of value `here` from its two neighbours'
/// values, one step either side: central where both are there,
/// one-sided where one is, and 0 where neither is.
fn difference(here: f64, before: Option<f64>, after: Option<f64>) -> f64 {
    match (before, after) {
        (Some(b), Some(a)) => (a - b) / 2.0,
        (Some(b), None) => here - b,
        (None, Some(a)) => a - here,
        (None, None) => 0.0,
    }
}

/// Whether both strips, and each strip's samples and validity, are of one
/// size.
fn same_size(strips: &Strips) -> bool {
    let [a, b] = &strips.lenses;
    let n = a.width as usize * a.height as usize;
    (a.width, a.height) == (b.width, b.height)
        && [a.rgb.len(), a.valid.len(), b.rgb.len(), b.valid.len()]
            .iter()
            .all(|&len| len == n)
}

/// The median of `values`, the mean of the middle two of an even number.
fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let m = values.len() / 2;
    if values.len() % 2 == 1 {
        values[m]
    } else {
        (values[m - 1] + values[m]) / 2.0
    }
}

/// The segments of a track of `len` samples that start at `starts`: from
/// 0 to the first start past 0, and so on to `len`; starts out of order,
/// repeated or at or past `len` are read as the sorted starts inside it.
fn segments(len: usize, starts: &[usize]) -> Vec<Range<usize>> {
    let mut edges: Vec<usize> = starts
        .iter()
        .copied()
        .filter(|&s| s > 0 && s < len)
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut out = Vec::with_capacity(edges.len() + 1);
    let mut from = 0;
    for edge in edges {
        out.push(from..edge);
        from = edge;
    }
    if len > 0 {
        out.push(from..len);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{LN_2, SQRT_2, TAU};
    use std::sync::Once;
    use std::sync::atomic::{AtomicBool, Ordering};

    use proptest::prelude::*;
    use spherecut_core::project::Fingerprint;
    use spherecut_core::project::source::{Analysed, AnalysisInput, Gains, Sampling};
    use spherecut_core::{Rational, Time};
    use spherecut_testkit::control::{at_most, must_fail};

    use super::*;
    use crate::reference::srgb_oetf;
    use crate::seam::Strip;

    /// 1 %, the estimator's tolerance in L (16): ln 1.01.
    fn one_percent() -> f64 {
        1.01f64.ln()
    }

    /// How many cases a property runs: `PROPTEST_CASES`, or 256.
    fn cases() -> u32 {
        std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(256)
    }

    /// The config the properties below run under: [`cases`] cases, with
    /// proptest's own failure persistence, which names this source file.
    fn config() -> ProptestConfig {
        ProptestConfig {
            cases: cases(),
            ..ProptestConfig::default()
        }
    }

    /// Prints `line()` once a run: a property's first case speaks for the
    /// rest.
    fn once(flag: &AtomicBool, line: impl FnOnce() -> String) {
        if !flag.swap(true, Ordering::Relaxed) {
            eprintln!("{}", line());
        }
    }

    /// The tests' seeded generator: xorshift64*, and Box–Muller for
    /// Gaussian noise, as `compare.rs`'s tests have them, each pair of
    /// uniform draws giving two normal ones.
    struct Rng {
        state: u64,
        spare: Option<f64>,
    }

    impl Rng {
        /// A generator from any seed, 0 among them.
        fn new(seed: u64) -> Rng {
            Rng {
                state: (seed ^ 0x9e37_79b9_7f4a_7c15) | 1,
                spare: None,
            }
        }

        fn unit(&mut self) -> f64 {
            self.state ^= self.state >> 12;
            self.state ^= self.state << 25;
            self.state ^= self.state >> 27;
            (self.state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11) as f64 / (1u64 << 53) as f64
        }

        fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.unit()
        }

        fn gauss(&mut self) -> f64 {
            if let Some(z) = self.spare.take() {
                return z;
            }
            let (u, v) = (self.unit().max(1e-300), self.unit());
            let (r, (sin, cos)) = ((-2.0 * u.ln()).sqrt(), (TAU * v).sin_cos());
            self.spare = Some(r * sin);
            r * cos
        }

        /// `k` distinct entries of `pool`, by a partial Fisher–Yates
        /// shuffle.
        fn pick(&mut self, pool: &[usize], k: usize) -> Vec<usize> {
            let mut pool = pool.to_vec();
            for i in 0..k.min(pool.len()) {
                let j =
                    i + ((self.unit() * (pool.len() - i) as f64) as usize).min(pool.len() - i - 1);
                pool.swap(i, j);
            }
            pool.truncate(k);
            pool
        }
    }

    /// Strips of `width` × `height` samples whose sample i is `pair(i)`,
    /// block 0's light then block 1's, every sample covered by both.
    fn built(width: u32, height: u32, pair: impl Fn(usize) -> [[f64; 3]; 2]) -> Strips {
        let n = (width * height) as usize;
        let pairs: Vec<[[f64; 3]; 2]> = (0..n).map(pair).collect();
        Strips {
            lenses: [0, 1].map(|k| Strip {
                width,
                height,
                rgb: pairs.iter().map(|p| p[k]).collect(),
                valid: vec![true; n],
            }),
        }
    }

    /// The size of the constant-gain properties' strips: 4,608 samples.
    const W: u32 = 96;
    const H: u32 = 48;
    const N: usize = (W * H) as usize;

    /// One frame of a draw: each sample's light, block 0's then block 1's.
    #[derive(Clone)]
    struct Field {
        lens0: Vec<[f64; 3]>,
        lens1: Vec<[f64; 3]>,
    }

    impl Field {
        /// `n` samples of a textured field: lens 0 a luma drawn in
        /// (0.02 / 0.9, `top`) times a tint of 0.9 to 1 by channel, so
        /// that each channel lies in (0.02, `top`); lens 1 that sample
        /// times `gain` and a Gaussian noise of 2 % by channel, held
        /// within 0.98 to 1.02 when `held` (a draw past it drawn again).
        fn draw(rng: &mut Rng, n: usize, top: f64, gain: [f64; 3], held: bool) -> Field {
            let mut field = Field {
                lens0: Vec::with_capacity(n),
                lens1: Vec::with_capacity(n),
            };
            for _ in 0..n {
                let lens0 = sample(rng, top);
                let lens1 = [0, 1, 2].map(|c| lens0[c] * gain[c] * noise(rng, held));
                field.lens0.push(lens0);
                field.lens1.push(lens1);
            }
            field
        }

        /// Lens 1 at `n / 20` of the samples, 5 %, replaced by an outlier: a sample of a field of its own in
        /// (0.02, 0.9), whatever lens 0 shows.
        fn with_outliers(mut self, rng: &mut Rng) -> Field {
            let n = self.lens1.len();
            for i in rng.pick(&(0..n).collect::<Vec<_>>(), n / 20) {
                self.lens1[i] = sample(rng, 0.9);
            }
            self
        }

        fn strips(&self, width: u32, height: u32) -> Strips {
            built(width, height, |i| [self.lens0[i], self.lens1[i]])
        }
    }

    /// One sample of a textured field: a luma in (0.02 / 0.9, `top`) times
    /// a tint of 0.9 to 1 by channel.
    fn sample(rng: &mut Rng, top: f64) -> [f64; 3] {
        let luma = rng.uniform(0.02 / 0.9, top);
        [0, 1, 2].map(|_| luma * rng.uniform(0.9, 1.0))
    }

    /// A multiplicative Gaussian noise of 2 %, held within 0.98 to 1.02
    /// when `held`.
    fn noise(rng: &mut Rng, held: bool) -> f64 {
        loop {
            let f = 1.0 + 0.02 * rng.gauss();
            if !held || (0.98..=1.02).contains(&f) {
                return f;
            }
        }
    }

    /// The median, of a copy.
    fn median_of(values: &[f64]) -> f64 {
        let mut v = values.to_vec();
        v.sort_by(f64::total_cmp);
        let m = v.len() / 2;
        if v.len() % 2 == 1 {
            v[m]
        } else {
            (v[m - 1] + v[m]) / 2.0
        }
    }

    /// Which of [`kept`]'s rules a test-local copy of it keeps: a control
    /// changes one.
    #[derive(Debug, Clone, Copy)]
    struct Rules {
        /// A sample past [`CLIP`] left out whole.
        clip: bool,
        /// The [`STEEPEST`] share left out for its gradient.
        steepest: bool,
        /// A channel under [`DARK`] leaving out the whole sample, where
        /// the estimator leaves out that channel alone.
        dark_whole: bool,
        /// How a sample's gradient comes from its two lenses' (lens 0's,
        /// then lens 1's, by [`gradients`]): the estimator takes the
        /// larger.
        gradient: fn(f64, f64) -> f64,
    }

    /// The estimator's own rules.
    const RULES: Rules = Rules {
        clip: true,
        steepest: true,
        dark_whole: false,
        gradient: f64::max,
    };

    /// The rules a control combines a sample's two gradients by in place
    /// of the larger, each with its name.
    const SMALLER: (&str, fn(f64, f64) -> f64) = ("the smaller of the two", f64::min);
    const MEAN: (&str, fn(f64, f64) -> f64) = ("the mean of the two", |a, b| (a + b) / 2.0);
    const LENS_0: (&str, fn(f64, f64) -> f64) = ("lens 0's alone", |a, _| a);
    const LENS_1: (&str, fn(f64, f64) -> f64) = ("lens 1's alone", |_, b| b);

    /// Each sample's gradient with its two lenses' combined by `rule`,
    /// where both lenses cover it with a luma above 0, as [`steepness`]
    /// takes it; none elsewhere.
    fn gradient_by(strips: &Strips, rule: fn(f64, f64) -> f64) -> Vec<Option<f64>> {
        let [a, b] = gradients(strips);
        a.into_iter()
            .zip(b)
            .map(|(a, b)| Some(rule(a?, b?)))
            .collect()
    }

    /// The samples a test-local copy of [`kept`] leaves under `rules`
    /// before the cut at [`DARK`]: the controls' estimator, whose
    /// gradient is a gradient of its own, the two lenses' combined by
    /// `rules.gradient` ([`gradient_by`]), never [`steepness`]'s, so that
    /// a control can change how the steepest are found as well as a cut.
    fn left_by(strips: &Strips, rules: Rules) -> Vec<usize> {
        let [l0, l1] = &strips.lenses;
        let grad = gradient_by(strips, rules.gradient);
        let mut left: Vec<usize> = (0..l0.rgb.len())
            .filter(|&i| grad[i].is_some())
            .filter(|&i| !rules.clip || l0.rgb[i].iter().chain(&l1.rgb[i]).all(|&v| v <= CLIP))
            .collect();
        if rules.steepest {
            let g = |i: usize| grad[i].unwrap_or(0.0);
            left.sort_by(|&i, &j| g(j).total_cmp(&g(i)).then(i.cmp(&j)));
            let drop = (left.len() as f64 * STEEPEST).floor() as usize;
            left.drain(..drop);
        }
        left
    }

    /// Each channel's ratios [`left_by`]'s samples give under `rules`,
    /// sorted.
    fn cuts_by(strips: &Strips, rules: Rules) -> [Vec<f64>; 3] {
        let [l0, l1] = &strips.lenses;
        let mut out = [Vec::new(), Vec::new(), Vec::new()];
        for i in left_by(strips, rules) {
            let lit = |c: usize| l0.rgb[i][c] >= DARK && l1.rgb[i][c] >= DARK;
            if rules.dark_whole && !(0..3).all(lit) {
                continue;
            }
            for (c, ratios) in out.iter_mut().enumerate() {
                if lit(c) {
                    ratios.push((l1.rgb[i][c] / l0.rgb[i][c]).ln());
                }
            }
        }
        out.map(|mut r| {
            r.sort_by(f64::total_cmp);
            r
        })
    }

    /// [`kept`]'s ratios, sorted, to hold [`cuts_by`] to under [`RULES`],
    /// which ties the test-local copy to the estimator.
    fn sorted(kept: Kept) -> [Vec<f64>; 3] {
        kept.ratios.map(|mut r| {
            r.sort_by(f64::total_cmp);
            r
        })
    }

    /// A one-pole filter of the tests' own, causal, in the convex form:
    /// y[0] = x[0], y[n] = a·y[n−1] + (1 − a)·x[n].
    fn one_pole(x: &[f64], rate_hz: f64) -> Vec<f64> {
        let a = (-1.0 / (rate_hz * TAU_S)).exp();
        let mut y = Vec::with_capacity(x.len());
        for (n, &v) in x.iter().enumerate() {
            y.push(if n == 0 {
                v
            } else {
                a * y[n - 1] + (1.0 - a) * v
            });
        }
        y
    }

    /// The tests' own forward-backward run of [`one_pole`].
    fn zero_phase(x: &[f64], rate_hz: f64) -> Vec<f64> {
        let forward = one_pole(x, rate_hz);
        let reversed: Vec<f64> = forward.into_iter().rev().collect();
        let mut back = one_pole(&reversed, rate_hz);
        back.reverse();
        back
    }

    /// 16's ramp: lens 1's gain from 1.0 to 2.0 over 3 s from `start`,
    /// as a log ratio at time `t`.
    fn ramp(t: f64, start: f64) -> f64 {
        (1.0 + ((t - start) / 3.0).clamp(0.0, 1.0)).ln()
    }

    /// The largest |e^(a − b) − 1| between two tracks: how far apart they
    /// are as gains.
    fn gain_miss(a: &[f64], b: &[f64]) -> f64 {
        a.iter()
            .zip(b)
            .map(|(a, b)| ((a - b).exp() - 1.0).abs())
            .fold(0.0, f64::max)
    }

    static OUTLIERS: AtomicBool = AtomicBool::new(false);
    static CLIPPED: Once = Once::new();
    static RAMP: AtomicBool = AtomicBool::new(false);
    static CONSTANT: Once = Once::new();

    proptest! {
        #![proptest_config(config())]

        /// 16's first property: a planted gain by channel, |ln g| ≤ 0.5,
        /// through 2 % noise and 5 % outliers, is recovered within 1 %.
        /// Lens 0 lies in (0.02, 0.9), so a gain above 1 carries lens 1
        /// past [`CLIP`] on some samples, which are left out whole.
        ///
        /// Control: the same draw with its outliers on one side (lens 1
        /// tripled, among the samples whose tripled light stays under
        /// [`CLIP`], so that no cut takes them as such) through a mean of
        /// what the cuts leave misses by more than 1 %.
        #[test]
        fn a_constant_gain_is_recovered_within_1_percent_through_noise_and_outliers(
            seed in any::<u64>(),
            ln_g in prop::array::uniform3(-0.5..=0.5f64),
        ) {
            let mut rng = Rng::new(seed);
            let gain = ln_g.map(f64::exp);
            let clean = Field::draw(&mut rng, N, 0.9, gain, false);
            let drawn = clean.clone().with_outliers(&mut rng);
            let got = frame_log_ratio(&drawn.strips(W, H));
            for c in 0..3 {
                let l = got[c];
                prop_assert!(
                    l.is_some_and(|l| (l - ln_g[c]).abs() <= one_percent()),
                    "channel {c}: {l:?} for ln g {}", ln_g[c]
                );
            }

            // Control: outliers on one side, through a mean.
            let eligible: Vec<usize> = (0..N)
                .filter(|&i| clean.lens1[i].iter().all(|&v| 3.0 * v <= CLIP))
                .collect();
            prop_assert!(eligible.len() >= N / 20, "{} eligible", eligible.len());
            let mut one_sided = clean.clone();
            for i in rng.pick(&eligible, N / 20) {
                one_sided.lens1[i] = one_sided.lens1[i].map(|v| 3.0 * v);
            }
            let kept = kept(&one_sided.strips(W, H));
            let mut miss = 0.0f64;
            let mut taken = usize::MAX;
            for (c, ratios) in kept.ratios.iter().enumerate() {
                let mean = ratios.iter().sum::<f64>() / ratios.len() as f64;
                miss = miss.max((mean - ln_g[c]).abs());
                let outlier = ln_g[c] + 3f64.ln() / 2.0;
                taken = taken.min(ratios.iter().filter(|&&r| r > outlier).count());
            }
            prop_assert!(taken > 0, "the mean took no outlier");
            let miss = must_fail(
                "a mean in the median's place, the outliers on one side",
                at_most(miss, one_percent()),
            );
            once(&OUTLIERS, || format!(
                "a constant gain: {got:?} for ln g {ln_g:?}; control: the mean took at least \
                 {taken} of the {} tripled outliers in each channel and missed by {miss:.4}",
                N / 20
            ));
        }

        /// 16's second property: 10 to 40 % of the samples carried past
        /// [`CLIP`] in lens 1 and held at 1.0, as a gain carries a bright
        /// sky to white, don't bias the ratio: within 1 %, every clipped
        /// sample and no other left out by the cut at [`CLIP`]. The rest
        /// are drawn as the first property draws them with lens 0 in
        /// (0.02, 0.55) and the noise held within 0.98 to 1.02, so that
        /// lens 1 stays at or under 0.55 · e^0.5 · 1.02 = 0.925, below
        /// [`CLIP`], and above [`DARK`].
        ///
        /// Control: a test-local copy with the cut at [`CLIP`] left out,
        /// on a draw named here at 40 % clipped, misses by more than 1 %.
        #[test]
        fn clipped_samples_dont_bias_the_ratio(
            seed in any::<u64>(),
            ln_g in prop::array::uniform3(-0.5..=0.5f64),
            share in 0.10..=0.40f64,
        ) {
            let (drawn, planted) = clipped_draw(seed, ln_g, share);
            let strips = drawn.strips(W, H);
            let got = frame_log_ratio(&strips);
            for c in 0..3 {
                let l = got[c];
                prop_assert!(
                    l.is_some_and(|l| (l - ln_g[c]).abs() <= one_percent()),
                    "channel {c}: {l:?} for ln g {}", ln_g[c]
                );
            }
            prop_assert_eq!(kept(&strips).clipped, planted);

            CLIPPED.call_once(|| {
                let ln_g = [0.4, 0.1, -0.3];
                let (drawn, planted) = clipped_draw(NAMED_CLIPPED_SEED, ln_g, 0.40);
                let strips = drawn.strips(W, H);
                let unclipped = Rules { clip: false, ..RULES };
                let ratios = cuts_by(&strips, unclipped);
                let miss = (0..3)
                    .map(|c| (median_of(&ratios[c]) - ln_g[c]).abs())
                    .fold(0.0, f64::max);
                // What the copy kept of the planted samples.
                let clipped_kept = left_by(&strips, unclipped)
                    .into_iter()
                    .filter(|&i| drawn.lens1[i] == [1.0; 3])
                    .count();
                let miss = must_fail(
                    "the cut at CLIP left out",
                    at_most(miss, one_percent()),
                );
                eprintln!(
                    "clipped samples: the control kept {clipped_kept} of {planted} planted in \
                     red and missed by {miss:.4}"
                );
            });
        }

        /// 16's ramp: lens 1's gain from 1.0 to 2.0 over 3 s in a 12 s
        /// clip, from a start drawn in 1.0 to 8.0 s, 48 samples at 4 Hz,
        /// each a frame of 500 samples with noise; the estimate held and
        /// smoothed by [`smooth`] matches the truth's log ratio through
        /// the tests' own forward-backward one-pole within 1 % at every
        /// sample, so it measures the estimator and not the filter. Lens
        /// 0 lies in (0.02, 0.45) and the noise is held within 0.98 to
        /// 1.02, so that lens 1 at the top gain of 2 stays at or under
        /// 0.918, below [`CLIP`], and the 400 samples a frame the cut at
        /// [`STEEPEST`] leaves are past [`MIN_SAMPLES`].
        ///
        /// Control, 16's own: the truth through the tests' causal
        /// one-pole misses the zero-phase truth by at least 10 % at some
        /// sample, which is printed with the zero-phase filter's own
        /// rounding of the ramp's corners against the raw truth.
        #[test]
        fn the_ramp_matches_its_truth_through_the_same_filter_and_misses_through_a_causal_one(
            seed in any::<u64>(),
            start in 1.0..=8.0f64,
        ) {
            let mut rng = Rng::new(seed);
            let truth: Vec<f64> = (0..48).map(|k| ramp(f64::from(k) / RATE_HZ, start)).collect();
            let raw: Vec<[Option<f64>; 3]> = truth
                .iter()
                .map(|&l| {
                    let field = Field::draw(&mut rng, 500, 0.45, [l.exp(); 3], true);
                    frame_log_ratio(&field.strips(25, 20))
                })
                .collect();
            let got = smooth(&hold(&raw, &[0]), RATE_HZ, &[0]);
            let want = zero_phase(&truth, RATE_HZ);
            for (k, (got, want)) in got.iter().zip(&want).enumerate() {
                for (c, got) in got.iter().enumerate() {
                    prop_assert!(
                        (got - want).abs() <= one_percent(),
                        "sample {k}, channel {c}: {got} against {want} (start {start} s)"
                    );
                }
            }

            // Control: a causal one-pole.
            let causal = one_pole(&truth, RATE_HZ);
            let worst = causal.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            must_fail("the truth through a causal one-pole", at_most(worst, one_percent()));
            let miss = gain_miss(&causal, &want);
            prop_assert!(miss >= 0.10, "the causal one-pole missed by {miss} only");
            once(&RAMP, || {
                let at = |start: f64| {
                    let truth: Vec<f64> = (0..48).map(|k| ramp(f64::from(k) / RATE_HZ, start)).collect();
                    let want = zero_phase(&truth, RATE_HZ);
                    (gain_miss(&one_pole(&truth, RATE_HZ), &want), gain_miss(&want, &truth))
                };
                let [a, b, c] = [1.0, 4.5, 8.0].map(at);
                format!(
                    "the ramp from {start:.3} s: the causal one-pole misses the zero-phase truth \
                     by {miss:.4}; at a start of 1.0, 4.5 and 8.0 s it misses by {:.4}, {:.4} and \
                     {:.4}, and the zero-phase filter rounds the corners of the raw truth by \
                     {:.4}, {:.4} and {:.4}",
                    a.0, b.0, c.0, a.1, b.1, c.1
                )
            });
        }

        /// [`smooth`] passes a constant bit for bit: any finite constant
        /// within ±[`LOG_RATIO_MAX`] by channel, at any rate from 1 to
        /// 120 Hz, over any length from 1 to 200 and any segments.
        ///
        /// Control: the convex form a·y + (1 − a)·x, a test-local copy,
        /// is inexact on a draw named here.
        #[test]
        fn a_constant_passes_the_filter_bit_for_bit(
            c in prop::array::uniform3(-LOG_RATIO_MAX..=LOG_RATIO_MAX),
            rate_hz in 1.0..=120.0f64,
            len in 1..=200usize,
            cuts in prop::collection::btree_set(1..200usize, 0..8),
        ) {
            let starts: Vec<usize> =
                std::iter::once(0).chain(cuts.into_iter().filter(|&s| s < len)).collect();
            let l = vec![c; len];
            prop_assert!(smooth(&l, rate_hz, &starts) == l, "{c:?} at {rate_hz} Hz over {len}, {starts:?}");

            CONSTANT.call_once(|| {
                // Found once among random draws and written in.
                let (c, rate_hz, len) = (2.145_219_321_618_878_6, 84.697_107_616_494_85, 60);
                let x = vec![c; len];
                let y = one_pole(&x, rate_hz);
                let first = y.iter().position(|&v| v != c);
                must_fail("the convex form", first.is_none());
                eprintln!(
                    "a constant: the convex form of {c} at {rate_hz} Hz gives {:?} at sample {first:?}",
                    first.map(|k| y[k])
                );
            });
        }
    }

    /// The seed of the clipping property's named control draw, at 40 %
    /// clipped and ln g [0.4, 0.1, −0.3].
    const NAMED_CLIPPED_SEED: u64 = 1;

    /// The clipping property's draw: the field and its outliers, then
    /// `share` of the samples' lens 1 at 1.0; and how many were planted.
    fn clipped_draw(seed: u64, ln_g: [f64; 3], share: f64) -> (Field, usize) {
        let mut rng = Rng::new(seed);
        let mut field =
            Field::draw(&mut rng, N, 0.55, ln_g.map(f64::exp), true).with_outliers(&mut rng);
        let planted = (share * N as f64).round() as usize;
        for i in rng.pick(&(0..N).collect::<Vec<_>>(), planted) {
            field.lens1[i] = [1.0; 3];
        }
        (field, planted)
    }

    /// The filter has zero phase: a pulse at sample 200 of one 401-sample
    /// segment at 4 Hz comes out symmetric about it to 1e-12. The
    /// segment's edges start each pass, which leaves an asymmetry that
    /// falls as a^h with the half length h (about 3.5e-18 at 200).
    ///
    /// Control: the forward pass alone, a test-local copy, is not.
    #[test]
    fn the_filter_has_zero_phase() {
        let x: Vec<f64> = (0..401).map(|k| if k == 200 { 1.0 } else { 0.0 }).collect();
        let asymmetry = |y: &[f64]| {
            (1..=200)
                .map(|h| (y[200 + h] - y[200 - h]).abs())
                .fold(0.0, f64::max)
        };
        let three: Vec<[f64; 3]> = x.iter().map(|&v| [v, -v, 0.5 * v]).collect();
        let got = smooth(&three, RATE_HZ, &[0]);
        let worst = (0..3)
            .map(|c| asymmetry(&got.iter().map(|v| v[c]).collect::<Vec<_>>()))
            .fold(0.0, f64::max);
        assert!(worst <= 1e-12, "{worst}");

        let forward = must_fail(
            "the forward pass alone",
            at_most(asymmetry(&one_pole(&x, RATE_HZ)), 1e-12),
        );
        eprintln!("zero phase: the largest asymmetry {worst:e}; forward alone {forward:.4}");
    }

    /// Two constants with a segment starting at the second come out as
    /// the two constants exactly: the filter never smooths across a
    /// restart.
    ///
    /// Control: the same samples as one segment are smeared about the
    /// step.
    #[test]
    fn a_segment_restarts_at_a_step_and_never_smooths_across_it() {
        let l: Vec<[f64; 3]> = (0..24)
            .map(|k| {
                if k < 11 {
                    [0.1, -0.2, 0.3]
                } else {
                    [0.25, 0.05, -0.4]
                }
            })
            .collect();
        assert_eq!(smooth(&l, RATE_HZ, &[0, 11]), l);

        let smeared = smooth(&l, RATE_HZ, &[0]);
        must_fail("one segment across the step", smeared == l);
        eprintln!(
            "a restart: one segment gives {:?} and {:?} either side of the step",
            smeared[10], smeared[11]
        );
    }

    /// The 4 Hz instants of a 29.97 fps stream, every 7th frame.
    fn targets_7(frames: u64) -> Vec<u64> {
        (0..frames).step_by(7).collect()
    }

    /// `frames` shutters of 1/120 s, doubled from each frame in `steps`
    /// on.
    fn stepped(frames: usize, steps: &[usize]) -> Vec<f64> {
        (0..frames)
            .map(|n| (1.0 / 120.0) * 2f64.powi(steps.iter().filter(|&&s| n >= s).count() as i32))
            .collect()
    }

    /// A step restarts the segment at the first sample whose target frame
    /// reaches it, by frame index: at 29.97 fps (n 7: frames 0, 7, 14,
    /// 21, 28, ...) a step at frame 22 restarts at sample 4 (frame 28;
    /// sample 3 is frame 21, before it), one at frame 21 at sample 3, and
    /// steps at frames 22 and 25 at sample 4 once.
    ///
    /// Control: the time form ⌈4·n/fps⌉, a test-local copy, gives sample
    /// 3 for frame 22 (⌈2.936⌉).
    #[test]
    fn a_step_restarts_at_the_first_sample_whose_frame_reaches_it() {
        let targets = targets_7(60);
        assert_eq!(restarts(&stepped(60, &[22]), &targets), vec![0, 4]);
        assert_eq!(restarts(&stepped(60, &[21]), &targets), vec![0, 3]);
        assert_eq!(restarts(&stepped(60, &[22, 25]), &targets), vec![0, 4]);
        assert_eq!(restarts(&stepped(60, &[]), &targets), vec![0]);
        // A step past the last target (56) restarts nothing.
        assert_eq!(restarts(&stepped(60, &[57]), &targets), vec![0]);

        let fps = FrameRate::FPS_29_97.to_f64();
        let time_form = |n: u64| (RATE_HZ * n as f64 / fps).ceil() as usize;
        must_fail("the time form", time_form(22) == 4);
        eprintln!(
            "a step at frame 22: the time form gives sample {}",
            time_form(22)
        );
    }

    /// A shutter change of 0.049 in |Δ ln s| restarts nothing and one of
    /// 0.051 restarts once, past [`STEP_LN`].
    ///
    /// Control: a threshold of 0, 16's words read literally, restarts at
    /// each move of a clip-9-like series of shutters moving 0.2 to 1.5 %.
    #[test]
    fn a_shutter_change_under_step_ln_restarts_nothing() {
        let targets = targets_7(60);
        let with = |d: f64| -> Vec<f64> {
            (0..60)
                .map(|n| {
                    if n < 30 {
                        1.0 / 120.0
                    } else {
                        (1.0f64 / 120.0) * d.exp()
                    }
                })
                .collect()
        };
        assert_eq!(restarts(&with(0.049), &targets), vec![0]);
        assert_eq!(restarts(&with(-0.049), &targets), vec![0]);
        assert_eq!(restarts(&with(0.051), &targets), vec![0, 5]);
        assert_eq!(restarts(&with(-0.051), &targets), vec![0, 5]);

        // Clip 9's like: the shutter moves by 0.2 to 1.5 % on many frames.
        let mut rng = Rng::new(9);
        let mut s = 1.0 / 240.0;
        let series: Vec<f64> = (0..60)
            .map(|_| {
                if rng.unit() < 0.45 {
                    let step = rng.uniform(0.002, 0.015);
                    s *= if rng.unit() < 0.5 {
                        1.0 + step
                    } else {
                        1.0 / (1.0 + step)
                    };
                }
                s
            })
            .collect();
        assert_eq!(restarts(&series, &targets), vec![0]);
        let literal = |shutter_s: &[f64]| -> Vec<usize> {
            let mut starts = vec![0];
            for n in 1..shutter_s.len() {
                if shutter_s[n] != shutter_s[n - 1]
                    && let Some(k) = targets
                        .iter()
                        .position(|&m| m >= n as u64)
                        .filter(|&k| k >= 1)
                    && starts.last() != Some(&k)
                {
                    starts.push(k);
                }
            }
            starts
        };
        let restarted = literal(&series);
        must_fail("a threshold of 0", restarted == vec![0]);
        eprintln!(
            "a clip-9-like series: a threshold of 0 starts {} segments, {restarted:?}",
            restarted.len()
        );
    }

    /// A missing sample takes its segment's last measured value, or its
    /// first when none came before; a segment measured nowhere takes the
    /// nearest measured segment's edge value; and a channel measured
    /// nowhere holds 0.0, no ratio.
    ///
    /// Control: the raw track with no hold, its gaps as NaN, gives a track
    /// that isn't finite through [`smooth`].
    #[test]
    fn a_missing_sample_holds_its_segments_last_value() {
        let starts = [0, 4, 8, 12];
        let red = [
            None,
            Some(1.0),
            None,
            Some(2.0),
            None,
            None,
            None,
            None,
            None,
            Some(5.0),
            Some(6.0),
            None,
            None,
            None,
        ];
        let green = [
            None,
            None,
            None,
            None,
            Some(3.0),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            Some(7.0),
        ];
        let raw: Vec<[Option<f64>; 3]> = (0..14).map(|k| [red[k], green[k], None]).collect();
        let held = hold(&raw, &starts);
        let channel = |c: usize| held.iter().map(|v| v[c]).collect::<Vec<_>>();
        assert_eq!(
            channel(0),
            vec![
                1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0, 2.0, 5.0, 5.0, 6.0, 6.0, 6.0, 6.0
            ]
        );
        // Segment 0 takes segment 1's first (sample 4), there being none
        // before it; segment 2 is nearer segment 3's first (sample 13, 2
        // past its last sample) than segment 1's last (sample 4, 4 before
        // its first).
        assert_eq!(
            channel(1),
            vec![
                3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 7.0, 7.0, 7.0, 7.0, 7.0, 7.0
            ]
        );
        assert_eq!(channel(2), vec![0.0; 14]);

        let unheld: Vec<[f64; 3]> = raw
            .iter()
            .map(|v| v.map(|l| l.unwrap_or(f64::NAN)))
            .collect();
        let smoothed = smooth(&unheld, RATE_HZ, &starts);
        must_fail("no hold", smoothed.iter().flatten().all(|v| v.is_finite()));
        eprintln!("no hold: {:?}", smoothed[1]);
    }

    /// The samples of a frame whose count left after the cuts is 199 give
    /// no ratio, and 200 a ratio: 248 valid samples leave 248 − ⌊0.2 ·
    /// 248⌋ = 199, and 249 leave 200.
    ///
    /// Control: the "gives none" check on the 200 case.
    #[test]
    fn fewer_than_200_samples_give_no_ratio() {
        let frame = |valid: usize| {
            let mut strips = built(249, 1, |_| [[0.3; 3], [0.6; 3]]);
            for strip in &mut strips.lenses {
                strip.valid[valid..].fill(false);
            }
            strips
        };
        let gives_none = |strips: &Strips| frame_log_ratio(strips) == [None; 3];
        assert!(gives_none(&frame(248)));
        assert_eq!(kept(&frame(248)).ratios.map(|r| r.len()), [199; 3]);
        assert_eq!(kept(&frame(249)).ratios.map(|r| r.len()), [200; 3]);
        let l = frame_log_ratio(&frame(249));
        assert!(
            l.iter()
                .all(|l| l.is_some_and(|l| (l - LN_2).abs() < 1e-12)),
            "{l:?}"
        );
        must_fail("gives none at 200", gives_none(&frame(249)));
    }

    /// Lens 0's light at (x, y) of a frame of stripe rows and a gentle
    /// field: a stripe holds a period of 4 along x, 0.1 then 0.4, ln 4
    /// apart, so that its gradient, at least ln 4 / 2, passes every other
    /// sample's; the gentle field is about 0.2, tinted by channel, and
    /// its rows next to a stripe reach ln 2 / 2.
    fn striped(x: u32, y: u32, stripe: bool) -> [f64; 3] {
        if stripe {
            [if x % 4 < 2 { 0.1 } else { 0.4 }; 3]
        } else {
            let (x, y) = (f64::from(x), f64::from(y));
            let v = 0.2 + 0.03 * (TAU * x / 80.0).sin() + 0.03 * (TAU * y / 60.0).cos();
            [v, 0.9 * v, 1.1 * v]
        }
    }

    /// A channel under [`DARK`] on either lens leaves that channel's ratio
    /// out alone: blue under 0.01 on lens 0 at some samples takes them out
    /// of blue's count, and red's and green's ratios are as with blue lit.
    /// The stripes (a quarter of the samples) hold the steepest fifth, so
    /// that the dark samples move no cut.
    ///
    /// Control: a test-local copy that leaves out the whole sample for a
    /// dark channel changes red's count.
    #[test]
    fn a_dark_channel_leaves_only_its_own_ratio() {
        let (w, h) = (80, 60);
        let mut rng = Rng::new(5);
        let spread: Vec<[f64; 3]> = (0..w * h)
            .map(|_| [0, 1, 2].map(|_| 1.0 + 0.05 * rng.gauss()))
            .collect();
        let gain = [1.2, 0.9, 1.1];
        let dark = |x: u32, y: u32| y % 4 == 2 && x % 10 == 5;
        let frame = |blue_dark: bool| {
            built(w, h, |i| {
                let (x, y) = (i as u32 % w, i as u32 / w);
                let mut lens0 = striped(x, y, y % 4 == 0);
                if blue_dark && dark(x, y) {
                    lens0[2] = 0.005;
                }
                let lens1 = [0, 1, 2].map(|c| lens0[c] * gain[c] * spread[i][c]);
                [lens0, lens1]
            })
        };
        let (lit, darkened) = (frame(false), frame(true));
        let darks = (0..w * h).filter(|&i| dark(i % w, i / w)).count();
        let (lit_kept, dark_kept) = (kept(&lit), kept(&darkened));
        assert_eq!(sorted(lit_kept.clone()), cuts_by(&lit, RULES));
        assert_eq!(sorted(dark_kept.clone()), cuts_by(&darkened, RULES));
        let [lit_r, lit_g, lit_b] = sorted(lit_kept);
        let [r, g, b] = sorted(dark_kept);
        assert_eq!((&r, &g), (&lit_r, &lit_g));
        assert_eq!(b.len(), lit_b.len() - darks, "{darks} dark samples");
        assert!(darks > 0);

        let whole = cuts_by(
            &darkened,
            Rules {
                dark_whole: true,
                ..RULES
            },
        );
        must_fail(
            "a dark channel leaving out the whole sample",
            whole[0].len() == lit_r.len(),
        );
        eprintln!(
            "a dark channel: {darks} samples dark in blue; red keeps {} and the whole-sample \
             copy {}",
            r.len(),
            whole[0].len()
        );
    }

    /// A sample's gradient is the larger of its two lenses' |∇ ln Y|
    /// (the module doc), read straight from [`steepness`]: on 8 × 3
    /// strips whose one lens is flat (0.3) and whose other steps along
    /// the strip, 0.2 in columns 0 to 3 and 0.4 in 4 to 7, every sample's
    /// gradient is exactly the stepped lens's own central difference,
    /// |ln Y[x+1] − ln Y[x−1]| / 2: (ln Y(0.4) − ln Y(0.2)) / 2 in
    /// columns 3 and 4 and in 0 and 7, where the strip, which runs the
    /// whole turn, wraps, and 0 in the rest. Lens 1 steps in one pair and
    /// lens 0 in the other, so that no rule but the larger holds both.
    ///
    /// Controls: the same check with the two gradients combined by a rule
    /// of the test's own ([`gradient_by`]) in place of the larger: the
    /// smaller, the mean, lens 0's alone and lens 1's alone each fail it.
    #[test]
    fn the_gradient_is_the_larger_of_the_two_lenses() {
        let (w, h) = (8, 3);
        let luma = |v: f64| LUMA.iter().map(|w| v * w).sum::<f64>();
        let step = (luma(0.4).ln() - luma(0.2).ln()) / 2.0;
        let expected: Vec<f64> = (0..w * h)
            .map(|i| {
                if [0, 3, 4, 7].contains(&(i % w)) {
                    step
                } else {
                    0.0
                }
            })
            .collect();
        let pair = |stepped: usize| {
            built(w, h, |i| {
                let mut pair = [[0.3; 3]; 2];
                pair[stepped] = [if i as u32 % w < 4 { 0.2 } else { 0.4 }; 3];
                pair
            })
        };
        let pairs = [pair(1), pair(0)];
        let holds = |grad: &dyn Fn(&Strips) -> Vec<Option<f64>>| {
            pairs.iter().all(|strips| {
                grad(strips)
                    .iter()
                    .zip(&expected)
                    .all(|(g, e)| *g == Some(*e))
            })
        };
        assert!(
            holds(&steepness),
            "{:?} and {:?} against {expected:?}",
            steepness(&pairs[0]),
            steepness(&pairs[1])
        );
        assert!(holds(&|strips: &Strips| gradient_by(
            strips,
            RULES.gradient
        )));
        for (name, rule) in [SMALLER, MEAN, LENS_0, LENS_1] {
            must_fail(
                &format!("the gradient {name}"),
                holds(&|strips: &Strips| gradient_by(strips, rule)),
            );
        }
        eprintln!(
            "the larger lens's gradient: {step:.6} at the step on either lens; the smaller reads \
             {:?}",
            gradient_by(&pairs[0], SMALLER.1)[3]
        );
    }

    /// The steepest fifth is left out, a sample's gradient being the
    /// larger of its two lenses' (the module doc). Three frames of 80 × 60
    /// samples, ln g 0.2, −0.1 and 0.3, each within 1 %:
    ///
    /// - stripes on both lenses (rows 0 to 2 of each 20, 15 % of the
    ///   samples), of a gradient no other sample reaches, carry a ratio
    ///   biased by ×1.5, and the rest a noise of 8 %, enough for a median
    ///   to see the stripes. Control: a test-local copy with no gradient
    ///   cut misses.
    /// - the stripes on lens 1 alone, 0.25 and 0.9 in the same rows over
    ///   lens 0's gentle field, an edge one lens sees and the other
    ///   doesn't (misregistered by a few pixels, or by parallax), whose
    ///   ratio runs one way. Controls: copies whose gradient is lens 0's
    ///   alone, or the smaller of the two, miss.
    /// - the same stripes on lens 0 alone. Control: a copy whose gradient
    ///   is lens 1's alone misses. The smaller of the two is no control
    ///   here: lens 0's gentle field is gentler than lens 1's noise, so
    ///   that the smaller still ranks these stripes first.
    ///
    /// Neither one-lens frame tells the larger from the mean, which
    /// [`the_gradient_is_the_larger_of_the_two_lenses`] does. Each frame's
    /// cuts are held to the test-local copy's under [`RULES`], whose
    /// gradient is its own ([`left_by`]).
    #[test]
    fn the_steepest_fifth_is_left_out() {
        let (w, h) = (80, 60);
        let mut rng = Rng::new(15);
        let spread: Vec<[f64; 3]> = (0..w * h)
            .map(|_| [0, 1, 2].map(|_| (0.08 * rng.gauss()).exp()))
            .collect();
        let ln_g: [f64; 3] = [0.2, -0.1, 0.3];
        // Rows 0 to 2 of each 20: 9 of 60.
        let stripe = |i: usize| (i as u32 / w) % 20 < 3;
        let strips = built(w, h, |i| {
            let (x, y) = (i as u32 % w, i as u32 / w);
            let lens0 = striped(x, y, stripe(i));
            let lens1 = [0, 1, 2]
                .map(|c| lens0[c] * ln_g[c].exp() * if stripe(i) { 1.5 } else { spread[i][c] });
            [lens0, lens1]
        });
        let stripes = (0..(w * h) as usize).filter(|&i| stripe(i)).count();
        assert_eq!(stripes, (w * h) as usize * 15 / 100);
        // The largest |L − ln g| over the channels, ∞ for one unmeasured.
        let miss_of = |l: [Option<f64>; 3]| {
            (0..3)
                .map(|c| l[c].map_or(f64::INFINITY, |l| (l - ln_g[c]).abs()))
                .fold(0.0, f64::max)
        };
        // The same through the test-local copy under `rules`.
        let miss_by = |strips: &Strips, rules: Rules| {
            let cut = cuts_by(strips, rules);
            miss_of([0, 1, 2].map(|c| Some(median_of(&cut[c]))))
        };
        let got = frame_log_ratio(&strips);
        assert!(
            miss_of(got) <= one_percent(),
            "stripes on both lenses: {got:?} for {ln_g:?}"
        );
        assert_eq!(sorted(kept(&strips)), cuts_by(&strips, RULES));
        let uncut = Rules {
            steepest: false,
            ..RULES
        };
        let miss = must_fail(
            "no gradient cut",
            at_most(miss_by(&strips, uncut), one_percent()),
        );
        eprintln!(
            "the steepest fifth: {got:?} for {ln_g:?}; with no gradient cut it misses by {miss:.4}"
        );

        // One lens alone sees the stripes, the other its gentle field.
        let one_lens = |on: usize| {
            built(w, h, |i| {
                let (x, y) = (i as u32 % w, i as u32 / w);
                let lens0 = striped(x, y, false);
                let lens1 = [0, 1, 2].map(|c| lens0[c] * ln_g[c].exp() * spread[i][c]);
                let mut pair = [lens0, lens1];
                if stripe(i) {
                    pair[on] = [if x % 4 < 2 { 0.25 } else { 0.9 }; 3];
                }
                pair
            })
        };
        for (on, controls) in [(1, vec![LENS_0, SMALLER]), (0, vec![LENS_1])] {
            let strips = one_lens(on);
            let got = frame_log_ratio(&strips);
            let miss = miss_of(got);
            assert!(
                miss <= one_percent(),
                "stripes on lens {on} alone: {got:?} for {ln_g:?}, {miss:.4} off"
            );
            assert_eq!(sorted(kept(&strips)), cuts_by(&strips, RULES));
            for (name, rule) in controls {
                let rules = Rules {
                    gradient: rule,
                    ..RULES
                };
                let off = must_fail(
                    &format!("stripes on lens {on} alone, the gradient {name}"),
                    at_most(miss_by(&strips, rules), one_percent()),
                );
                eprintln!(
                    "stripes on lens {on} alone: {miss:.4} off; with the gradient {name}, \
                     {off:.4}"
                );
            }
        }
    }

    /// The ratio is block 1's over block 0's: lens 1 (`strips.lenses[1]`)
    /// at twice lens 0 gives +ln 2.
    ///
    /// Control: the lenses swapped give −ln 2.
    #[test]
    fn the_ratio_is_block_1_over_block_0() {
        let frame = |swap: bool| {
            built(40, 10, |i| {
                let lens0 = [0.1 + 0.3 * (i % 7) as f64 / 7.0; 3];
                let lens1 = lens0.map(|v| 2.0 * v);
                if swap { [lens1, lens0] } else { [lens0, lens1] }
            })
        };
        let is_ln_2 = |l: [Option<f64>; 3]| {
            l.iter()
                .all(|l| l.is_some_and(|l| (l - LN_2).abs() < 1e-12))
        };
        assert!(
            is_ln_2(frame_log_ratio(&frame(false))),
            "{:?}",
            frame_log_ratio(&frame(false))
        );
        let swapped = frame_log_ratio(&frame(true));
        must_fail("the lenses swapped", is_ln_2(swapped));
        assert!(
            swapped
                .iter()
                .all(|l| l.is_some_and(|l| (l + LN_2).abs() < 1e-12)),
            "{swapped:?}"
        );
    }

    /// 4 Hz is every [`every_n`]-th frame from the stream's rational rate,
    /// a half rounding up, and [`sample_rate_hz`] is the rate's rational
    /// over n in one division, so that `Gains::at` at frame k·n's time
    /// reads sample k.
    ///
    /// Control: truncation, `(fps / 4.0) as u32`, gives 14 at 59.94.
    #[test]
    fn every_n_reads_4_hz_from_the_streams_rate() {
        let rate = |num: i64, den: i64| FrameRate::new(Rational::new(num, den).unwrap()).unwrap();
        let rows = [
            (rate(25, 1), 6, 25.0 / 6.0),
            (rate(30000, 1001), 7, 30000.0 / 7007.0),
            (rate(60000, 1001), 15, 60000.0 / 15015.0),
            (rate(120000, 1001), 30, 120000.0 / 30030.0),
            (rate(24, 1), 6, 4.0),
            (rate(30, 1), 8, 3.75),
        ];
        for (fps, n, hz) in rows {
            assert_eq!(every_n(fps), n, "{fps}");
            assert_eq!(sample_rate_hz(fps, n), hz, "{fps}");
        }
        assert_eq!(sample_rate_hz(rate(30000, 1001), 7), 4.281_432_852_861_425);
        assert_eq!(sample_rate_hz(rate(60000, 1001), 15), 3.996_003_996_003_996);

        let fps = FrameRate::FPS_29_97;
        let log_ratio: Vec<[f32; 3]> = (0..300)
            .map(|k| [0.001 * k as f32, -0.002 * k as f32, 0.5 - 0.003 * k as f32])
            .collect();
        let gains = Gains::Auto {
            rate_hz: sample_rate_hz(fps, 7),
            log_ratio: log_ratio.clone(),
            basis: "0000000000000000".into(),
            input: AnalysisInput {
                file: Analysed::Master,
                fingerprint: Fingerprint {
                    bytes: 1,
                    head: "0000000000000000".into(),
                },
                frames: Sampling::Every { n: 7 },
            },
            estimator: ESTIMATOR,
        };
        for (k, want) in log_ratio.iter().enumerate() {
            let g = gains.at(fps.frame_to_time(7 * k as i64).unwrap());
            for c in 0..3 {
                let l = 2.0 * g[0][c].ln();
                assert!(
                    (l - f64::from(want[c])).abs() <= 1e-9,
                    "sample {k}: {l} for {}",
                    want[c]
                );
            }
        }

        let truncated = (FrameRate::FPS_59_94.to_f64() / RATE_HZ) as u32;
        must_fail("truncation", truncated == 15);
        eprintln!("4 Hz at 59.94: truncation gives {truncated}");
    }

    /// Every stored ratio keeps within ±ln 16: [`LOG_RATIO_MAX`] is
    /// 4 ln 2, [`LOG_RATIO_MAX_F32`] the largest f32 not past it, and
    /// [`to_f32`] clamps after the conversion.
    ///
    /// Control: the clamp before the conversion rounds 10 to
    /// 2.7725887298583984, past ln 16.
    #[test]
    fn the_stored_ratio_keeps_inside_the_auto_bound() {
        assert_eq!(LOG_RATIO_MAX, 4.0 * LN_2);
        assert_eq!(LOG_RATIO_MAX_F32.to_bits(), 0x4031_7217);
        assert!(f64::from(LOG_RATIO_MAX_F32) <= LOG_RATIO_MAX);
        assert!(LOG_RATIO_MAX < f64::from(f32::from_bits(0x4031_7218)));
        let within = |v: f32| f64::from(v).abs() <= LOG_RATIO_MAX;
        for l in [
            10.0,
            LOG_RATIO_MAX,
            2.772_588_6,
            -10.0,
            -LOG_RATIO_MAX,
            f64::INFINITY,
        ] {
            assert!(within(to_f32(l)), "{l}: {}", to_f32(l));
        }
        assert_eq!(to_f32(LOG_RATIO_MAX), LOG_RATIO_MAX_F32);
        assert_eq!(to_f32(-10.0), -LOG_RATIO_MAX_F32);
        assert_eq!(to_f32(0.5), 0.5);

        let before = 10.0f64.clamp(-LOG_RATIO_MAX, LOG_RATIO_MAX) as f32;
        must_fail("the clamp before the conversion", within(before));
        eprintln!("the clamp before the conversion: {}", f64::from(before));
    }

    /// The step measure reads a planted gain and none once matched: lens 1
    /// at +0.5 EV and +5 % red reads at least 8 LSB in every channel with
    /// the gains off and under 0.1 LSB with `Gains::Auto` of the truth's
    /// L, split by core's `Gains::at`, over one kept set.
    ///
    /// Control: the split's signs swapped (Appendix B: "the other signs
    /// double the mismatch") reads at least 8 LSB.
    #[test]
    fn the_step_measure_reads_a_planted_gain_and_none_once_matched() {
        let planted = [1.05 * SQRT_2, SQRT_2, SQRT_2];
        let strips = built(64, 16, |i| {
            let lens0 = [
                0.05 + 0.4 * (i % 13) as f64 / 13.0,
                0.1 + 0.3 * (i % 7) as f64 / 7.0,
                0.2,
            ];
            [lens0, [0, 1, 2].map(|c| lens0[c] * planted[c])]
        });
        let off = Gains::Off {}.at(Time::ZERO);
        let matched = Gains::Auto {
            rate_hz: 1.0,
            log_ratio: vec![planted.map(|g| g.ln() as f32)],
            basis: "0000000000000000".into(),
            input: AnalysisInput {
                file: Analysed::Master,
                fingerprint: Fingerprint {
                    bytes: 1,
                    head: "0000000000000000".into(),
                },
                frames: Sampling::Every { n: 1 },
            },
            estimator: ESTIMATOR,
        }
        .at(Time::ZERO);
        let step = seam_step(&strips, off, matched);
        assert_eq!(step.pixels, 64 * 16);
        assert!(step.before.iter().all(|&s| s >= 8.0), "{step:?}");
        assert!(step.after.iter().all(|&s| s.abs() < 0.1), "{step:?}");
        // By hand at one pixel, so the measure is sRGB in 8-bit LSB.
        let one = built(1, 1, |_| [[0.2; 3], [0.4; 3]]);
        let by_hand = (srgb_oetf(0.4) - srgb_oetf(0.2)) * 255.0;
        assert_eq!(seam_step(&one, off, off).before, [by_hand; 3]);

        let swapped = seam_step(&strips, off, [matched[1], matched[0]]);
        must_fail(
            "the split's signs swapped",
            swapped.after.iter().all(|&s| s.abs() < 1.0),
        );
        assert!(swapped.after.iter().all(|&s| s >= 8.0), "{swapped:?}");
        eprintln!(
            "the step: off {:?}, matched {:?}, swapped {:?}",
            step.before, step.after, swapped.after
        );
    }
}
