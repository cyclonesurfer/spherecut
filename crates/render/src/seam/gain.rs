//! The exposure match's estimator (M3 plan 16; D72): the two lenses'
//! levels compared in their overlap, since the X5 records no per-lens
//! exposure or white balance.
//!
//! Per frame, [`frame_log_ratio`] gives the log ratio L = ln(L1/L0) of
//! block 1's linear light over block 0's, by channel, from the two
//! lenses' strips at the stitch's own rays at unit gain
//! ([`super::strips()`] and [`crate::StillRenderer::strips`]): pixel
//! (i, j) of one strip is paired with (i, j) of the other, and no shift
//! is searched. A sample is left out whole when any channel of either
//! lens passes [`CLIP`]; a channel under [`DARK`] on either lens leaves
//! out that channel's ratio only; of what is left, the [`STEEPEST`] share
//! with the largest gradient is dropped; and the median is taken, none
//! for a channel with fewer than [`MIN_SAMPLES`] left, where the caller
//! holds ([`hold`]). L is stored by calibration block, as
//! [`spherecut_core::project::Gains::Auto`] stores it, and split into
//! the two blocks' gains by `Gains::at` alone.
//!
//! The 4 Hz instants are every [`every_n`]-th frame. The track is
//! smoothed with zero phase ([`smooth`]): a one-pole filter of time
//! constant [`TAU_S`], run forward then backward inside each segment,
//! whose difference form passes a constant bit for bit. A segment
//! restarts at each of record 4's shutter steps past [`STEP_LN`]
//! ([`restarts`]). Every stored ratio keeps within [`LOG_RATIO_MAX`],
//! ln 16, the bound core's validate gives an Auto track once M3.15 unit
//! (a) sets it there, the stored f32 within [`LOG_RATIO_MAX_F32`]
//! ([`to_f32`]). [`seam_step`] is rung 1's step across the seam before
//! and after a pair of gains.
//!
//! Its tests sample hand-built [`Strips`] or the CPU reference, never the
//! WGSL under test (4.1 rule 2).
//!
//! M3.15 unit (a) builds it, every function being a `todo!()` until then.

use spherecut_core::FrameRate;

use super::Strips;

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
/// which M3.15 unit (a) sets to this value; core doesn't depend on
/// render, so a test holds the two equal.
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
/// the cuts gives none.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn frame_log_ratio(strips: &Strips) -> [Option<f64>; 3] {
    todo!("M3.15 unit (a)")
}

/// How many frames apart M3 plan 16's 4 Hz instants are at `rate`:
/// round(fps / [`RATE_HZ`]) from the rate's rational, at least 1. 6 at
/// 25 fps, 7 at 29.97, 15 at 59.94 and 30 at 119.88.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn every_n(rate: FrameRate) -> u32 {
    todo!("M3.15 unit (a)")
}

/// The rate a track of every `n`-th frame at `rate` is stored at (M3
/// plan 16's `gains.auto` rate): fps / `n` from the rate's rational, so
/// that `Gains::at` at frame k·n's time reads sample k exactly.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn sample_rate_hz(rate: FrameRate, n: u32) -> f64 {
    todo!("M3.15 unit (a)")
}

/// The samples' ratios with each gap filled, by channel (M3 plan 16's
/// "holding the last value when fewer than 200 remain"): a missing value
/// takes its segment's last measured value, or its segment's first
/// measured value when none came before it, and a segment measured
/// nowhere takes the nearest segment's edge value. `starts` are the
/// segments' first samples, 0 first and ascending, as [`restarts`] gives
/// them. What a channel measured at no sample of the whole track holds is
/// M3.15 unit (a)'s rule to state here; `analyse` answers that no channel
/// is measured anywhere as an error of its own.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn hold(raw: &[[Option<f64>; 3]], starts: &[usize]) -> Vec<[f64; 3]> {
    todo!("M3.15 unit (a)")
}

/// M3 plan 16's zero-phase smoothing of `l` at `rate_hz` samples a
/// second, a one-pole filter run forward then backward inside each
/// segment `[starts[i], starts[i + 1])` and never across one: forward
/// `y[s] = x[s]`, `y[n] = y[n−1] + (1 − a)(x[n] − y[n−1])`; then backward
/// `z[e−1] = y[e−1]`, `z[n] = z[n+1] + (1 − a)(y[n] − z[n+1])`; with a =
/// exp(−1/(`rate_hz` · [`TAU_S`])). In f64, and in this difference form
/// so that a constant passes bit for bit.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn smooth(l: &[[f64; 3]], rate_hz: f64, starts: &[usize]) -> Vec<[f64; 3]> {
    todo!("M3.15 unit (a)")
}

/// The segments' first samples, which restart at record 4's exposure
/// steps (M3 plan 16): 0 first, then, for each exposure step at frame n
/// (|ln `shutter_s[n]` − ln `shutter_s[n−1]`| > [`STEP_LN`],
/// `shutter_s[n]` being frame n's shutter in seconds), the first sample k
/// whose target frame m_k = `targets[k]` satisfies m_{k−1} < n ≤ m_k, by
/// frame index and never by time. Ascending, none repeated.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn restarts(shutter_s: &[f64], targets: &[u64]) -> Vec<usize> {
    todo!("M3.15 unit (a)")
}

/// The f32 stored for a smoothed L in M3 plan 16's track, clamped into
/// ±[`LOG_RATIO_MAX_F32`], so that the stored value never passes
/// [`LOG_RATIO_MAX`].
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn to_f32(l: f64) -> f32 {
    todo!("M3.15 unit (a)")
}

/// The step across the seam of `strips` at two pairs of gains, `before`
/// and `after`, each by block (g0, then g1) and linear: [`Step`] over one
/// kept set, the pixels both lenses cover where neither lens, at unit
/// gain or at either pair, passes [`CLIP`] in linear light. The measure
/// of M3 plan 16's `exposure_step_after_match` and of the planted-gain
/// test.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn seam_step(strips: &Strips, before: [[f64; 3]; 2], after: [[f64; 3]; 2]) -> Step {
    todo!("M3.15 unit (a)")
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn a_constant_gain_is_recovered_within_1_percent_through_noise_and_outliers() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn clipped_samples_dont_bias_the_ratio() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn the_ramp_matches_its_truth_through_the_same_filter_and_misses_through_a_causal_one() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn a_constant_passes_the_filter_bit_for_bit() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn the_filter_has_zero_phase() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn a_segment_restarts_at_a_step_and_never_smooths_across_it() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn a_step_restarts_at_the_first_sample_whose_frame_reaches_it() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn a_shutter_change_under_step_ln_restarts_nothing() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn a_missing_sample_holds_its_segments_last_value() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn fewer_than_200_samples_give_no_ratio() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn a_dark_channel_leaves_only_its_own_ratio() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn the_steepest_fifth_is_left_out() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn the_ratio_is_block_1_over_block_0() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn every_n_reads_4_hz_from_the_streams_rate() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn the_stored_ratio_keeps_inside_the_auto_bound() {
        todo!()
    }

    #[test]
    #[ignore = "M3.15 unit (a)"]
    fn the_step_measure_reads_a_planted_gain_and_none_once_matched() {
        todo!()
    }
}
