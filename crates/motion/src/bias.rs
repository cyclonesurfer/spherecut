//! The gyro's bias from still spans (m4-plan 6.3, D102).
//!
//! The X5's gyro reads about 0.13 °/s at rest (m4-plan 3.1), which is 8°
//! a minute of drift, and its own field 31 matches no measured bias, so
//! M4 measures the bias itself: the per-axis median rate over every
//! **still span**, a stretch of at least [`STILL_MIN_S`] where every
//! sample turns slower than [`STILL_RATE`] and reads gravity's magnitude
//! within [`STILL_ACCEL_TOL_G`]. A span never crosses a gap. The median,
//! not the mean, so a bump inside a span doesn't pull the estimate.
//!
//! The median is taken **within its quantisation bin** (the grouped
//! median): the X5's gyro reads in steps of 1 LSB = 2000/32768 =
//! 0.061 °/s, so a plain median can only be a step (or a half step), and
//! on take 008 it was (−0.122, 0.000, 0.061) °/s where the mean is
//! (−0.134, 0.025, 0.057), 0.025 °/s off about one axis: about 1.5° a
//! minute of Lock's heading drift, which nothing else corrects. The
//! grouped median spreads the samples equal to the median over their bin,
//! one step wide (the smallest gap between distinct values), and reads
//! the middle rank's place in it: the median for a sample of distinct
//! values, and the noise's centre to a small part of a step for a
//! quantised one.
//!
//! With no still span the bias is 0 and the estimate says so
//! ([`BiasSource::NoStillSpan`]); the refit from the fusion's residual
//! tilt correction (m4-plan 6.3's second bullet) is fusion's.

use std::ops::Range;

use glam::DVec3;

use crate::imu::ImuSeries;

/// The least length of a still span, seconds (m4-plan 6.3).
pub const STILL_MIN_S: f64 = 0.5;

/// A still sample turns slower than this, rad/s: 1.5 °/s (m4-plan 6.3).
pub const STILL_RATE: f64 = 1.5 * std::f64::consts::PI / 180.0;

/// A still sample's specific force is within this of 1 g.
///
/// m4-plan 6.3 asks for `w_mag = 1` throughout, but 6.2's `w_mag = clamp(1
/// − ||a| − 1 g| / 0.15 g, 0, 1)` is 1 only at exactly 1 g, which no real
/// reading is (the X5 rests at 1.002 g with 0.001 to 0.003 g of noise per
/// axis, m4-plan 3.1). 0.05 g keeps that, a few per cent of scale error,
/// and still turns away a walk's 0.3 g bob.
pub const STILL_ACCEL_TOL_G: f64 = 0.05;

/// Where the estimate came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BiasSource {
    /// The median over this many samples in still spans.
    StillSpans { samples: usize },
    /// No still span: the bias is 0, and the result must say so.
    NoStillSpan,
}

/// The gyro's bias, rad/s in the body frame, and how it was found.
#[derive(Debug, Clone, PartialEq)]
pub struct BiasEstimate {
    /// Subtract from every rate before integrating.
    pub bias: DVec3,
    /// The still spans, as index ranges into the series' samples.
    pub still_spans: Vec<Range<usize>>,
    /// Where it came from.
    pub source: BiasSource,
}

impl BiasEstimate {
    /// Whether there was no still span, so the bias is an unmeasured 0.
    pub fn is_flagged(&self) -> bool {
        self.source == BiasSource::NoStillSpan
    }
}

/// The still spans of `series` (module docs).
pub fn still_spans(series: &ImuSeries) -> Vec<Range<usize>> {
    let samples = series.samples();
    let still = |i: usize| {
        let s = &samples[i];
        s.gyro.length() < STILL_RATE && (s.accel.length() - 1.0).abs() <= STILL_ACCEL_TOL_G
    };
    let mut spans = Vec::new();
    let mut start: Option<usize> = None;
    let close = |from: usize, to: usize, spans: &mut Vec<Range<usize>>| {
        if samples[to - 1].t - samples[from].t >= STILL_MIN_S {
            spans.push(from..to);
        }
    };
    for i in 0..samples.len() {
        if !still(i) {
            if let Some(s) = start.take() {
                close(s, i, &mut spans);
            }
            continue;
        }
        if start.is_none() {
            start = Some(i);
        }
        if series.gap_after(i).is_some()
            && let Some(s) = start.take()
        {
            close(s, i + 1, &mut spans);
        }
    }
    if let Some(s) = start {
        close(s, samples.len(), &mut spans);
    }
    spans
}

/// The bias as the median rate over the still spans, per axis, within its
/// quantisation bin (module docs; m4-plan 6.3), or 0 and flagged without
/// one.
pub fn estimate_bias(series: &ImuSeries) -> BiasEstimate {
    let spans = still_spans(series);
    let samples = series.samples();
    let count: usize = spans.iter().map(|r| r.len()).sum();
    if count == 0 {
        return BiasEstimate {
            bias: DVec3::ZERO,
            still_spans: spans,
            source: BiasSource::NoStillSpan,
        };
    }
    let mut axis = Vec::with_capacity(count);
    let mut median_of = |pick: fn(DVec3) -> f64| {
        axis.clear();
        axis.extend(
            spans
                .iter()
                .flat_map(|r| samples[r.clone()].iter().map(|s| pick(s.gyro))),
        );
        grouped_median(&mut axis)
    };
    let bias = DVec3::new(median_of(|v| v.x), median_of(|v| v.y), median_of(|v| v.z));
    BiasEstimate {
        bias,
        still_spans: spans,
        source: BiasSource::StillSpans { samples: count },
    }
}

/// The median of a non-empty slice of finite numbers (the mean of the two
/// middle ones for an even count). Reorders the slice.
#[cfg(test)]
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// The grouped median of a non-empty slice of finite numbers (module
/// docs): with `m` the middle value, `f` the samples equal to it, `F` those
/// below and `h` the smallest gap between distinct values, `m − h/2 + (n/2
/// − F) / f · h`; the plain median when no two samples are equal or every
/// one is. Sorts the slice.
fn grouped_median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    let m = v[n / 2];
    let below = v.partition_point(|&x| x < m);
    let equal = v.partition_point(|&x| x <= m) - below;
    let step = v
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|&d| d > 0.0)
        .fold(f64::INFINITY, f64::min);
    if equal < 2 || !step.is_finite() {
        return if n % 2 == 1 {
            m
        } else {
            0.5 * (v[n / 2 - 1] + m)
        };
    }
    m - 0.5 * step + (0.5 * n as f64 - below as f64) / equal as f64 * step
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::*;
    use crate::imu::ImuSample;

    const DEG: f64 = std::f64::consts::PI / 180.0;

    fn series(samples: impl IntoIterator<Item = (f64, DVec3, DVec3)>) -> ImuSeries {
        ImuSeries::new(
            samples
                .into_iter()
                .map(|(t, gyro, accel)| ImuSample { t, gyro, accel }),
        )
        .unwrap()
    }

    #[test]
    fn median_of_odd_and_even() {
        assert_eq!(median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(median(&mut [4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(median(&mut [7.0]), 7.0);
        // Distinct values, or all equal: the grouped median is the median.
        assert_eq!(grouped_median(&mut [3.0, 1.0, 2.0]), 2.0);
        assert_eq!(grouped_median(&mut [4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(grouped_median(&mut [7.0, 7.0, 7.0]), 7.0);
        // Steps of 1: four samples of 0 and two of 1 put the middle rank
        // (3) at 3/4 of 0's bin, [−½, ½].
        assert_eq!(grouped_median(&mut [0.0, 1.0, 0.0, 0.0, 1.0, 0.0]), 0.25);
        // Symmetric about the middle bin: its centre.
        assert_eq!(grouped_median(&mut [-1.0, 0.0, 0.0, 1.0]), 0.0);
    }

    /// A gyro quantised as the X5's (1 LSB = 2000/32768 °/s) with its
    /// noise (0.075 °/s) about m4-plan 3.1's bias (−0.133, 0.024, 0.057)
    /// °/s, 30 s still: the bias within 0.005 °/s on each axis. Control:
    /// the plain median can only land on a step or a half step, and misses
    /// it by over 0.015 °/s.
    #[test]
    fn a_quantised_gyro_is_read_between_its_steps() {
        let b = DVec3::new(-0.133, 0.024, 0.057) * DEG;
        let lsb = 2000.0 / 32768.0 * DEG;
        let mut state = 0x2545_f491_4f6c_dd1du64;
        let mut uniform = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut normal = || {
            let (u, v) = (uniform().max(1e-300), uniform());
            (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
        };
        let s = series((0..30_000).map(|k| {
            let noisy = b + DVec3::new(normal(), normal(), normal()) * (0.075 * DEG);
            let gyro = (noisy / lsb).round() * lsb;
            (k as f64 * 1e-3, gyro, DVec3::Y)
        }));
        let est = estimate_bias(&s);
        let miss = (est.bias - b).abs().max_element() / DEG;
        assert!(miss < 0.005, "{} °/s", est.bias / DEG);
        let mut y: Vec<f64> = s.samples().iter().map(|s| s.gyro.y).collect();
        let plain = (median(&mut y) - b.y).abs() / DEG;
        must_fail("the plain median", plain < 0.015);
    }

    /// Two seconds still, one moving, one still: the bias is the still
    /// samples' median, whatever the moving part reads.
    #[test]
    fn median_over_still_spans() {
        let b = DVec3::new(-0.133, 0.024, 0.057) * DEG;
        let s = series((0..4000).map(|k| {
            let t = k as f64 * 1e-3;
            let moving = (2.0..3.0).contains(&t);
            // A wobble of ±0.05 °/s on each axis, in an odd pattern.
            let wobble = DVec3::new(
                ((k * 7) % 11) as f64 - 5.0,
                ((k * 3) % 11) as f64 - 5.0,
                ((k * 5) % 11) as f64 - 5.0,
            ) * (0.01 * DEG);
            let gyro = if moving {
                DVec3::new(1.0, 2.0, 0.0)
            } else {
                b + wobble
            };
            (t, gyro, DVec3::Y)
        }));
        let est = estimate_bias(&s);
        assert!(!est.is_flagged());
        assert_eq!(est.still_spans, [0..2000, 3000..4000]);
        assert_eq!(est.source, BiasSource::StillSpans { samples: 3000 });
        // The wobble is on a grid of 0.01 °/s, so the grouped median
        // reads between its steps, by the counts' small asymmetry.
        assert!((est.bias - b).length() < 1e-4 * DEG, "{} vs {b}", est.bias);
    }

    /// Too short a still stretch is no span, and nothing still is flagged.
    #[test]
    fn no_still_span_is_flagged() {
        let s = series((0..2000).map(|k| {
            let t = k as f64 * 1e-3;
            // Still for 0.4 s at a time, then a 0.1 s turn.
            let gyro = if k % 500 < 400 { DVec3::ZERO } else { DVec3::X };
            (t, gyro, DVec3::Y)
        }));
        let est = estimate_bias(&s);
        assert!(est.is_flagged());
        assert_eq!(est.bias, DVec3::ZERO);
        assert!(est.still_spans.is_empty());
    }

    /// Off 1 g (a car's straight-line braking at 0.35 g, 1.06 g in all) is not still, nor
    /// is a turn just over 1.5 °/s; 0.5 s exactly is a span.
    #[test]
    fn rate_and_magnitude_limits() {
        let braking = DVec3::new(0.0, 1.0, 0.35);
        let s = series((0..=500).map(|k| (k as f64 * 1e-3, DVec3::ZERO, braking)));
        assert!(still_spans(&s).is_empty());
        let s = series((0..=500).map(|k| (k as f64 * 1e-3, DVec3::Y * 1.51 * DEG, DVec3::Y)));
        assert!(still_spans(&s).is_empty());
        // 0.5 s exactly: stamps 0 and 0.5 are exact.
        let s = series((0..=500).map(|k| (k as f64 * 1e-3, DVec3::Y * 1.49 * DEG, DVec3::Y)));
        assert_eq!(still_spans(&s), vec![0..501]);
    }

    /// A span stops at a gap.
    #[test]
    fn a_gap_ends_a_span() {
        let s = series(
            (0..1600)
                .map(|k| k as f64 * 1e-3)
                .map(|t| if t >= 0.8 { t + 0.01 } else { t })
                .map(|t| (t, DVec3::ZERO, DVec3::Y)),
        );
        assert_eq!(s.report().gaps, 1);
        assert_eq!(still_spans(&s), [0..800, 800..1600]);
    }
}
