//! IMU samples as the camera stored them, checked once (m4-plan section 5).
//!
//! The camera crate's reader (m4-plan section 10) turns record 3 into
//! [`ImuSample`]s: seconds on the camera's clock, rates in rad/s and
//! specific force in g, both in the IMU's own body frame. [`ImuSeries::new`]
//! is the one place where bad stamps are dealt with, so integration, fusion
//! and bias estimation can take every step as a positive, finite `Δt`:
//!
//! * a sample with any non-finite value is dropped, and counted;
//! * a sample whose stamp repeats or goes back is dropped, and counted
//!   (timestamps are taken as stored, never re-gridded);
//! * a step longer than [`GAP_S`] (5 × the X5's nominal 1 ms) is a
//!   **gap**: the samples on either side are flagged, and integration
//!   crosses it with the mean rate;
//! * a step longer than [`LONG_GAP_S`] also splits the series into
//!   **runs**: nothing integrated before it says anything about the
//!   heading after it (fusion bridges the tilt with gravity alone).
//!
//! What was dropped and flagged is kept in an [`ImuReport`], so the
//! result can say so.

use std::ops::Range;

use glam::DVec3;

/// A step longer than this (seconds) is a gap: 5 × the X5's nominal
/// 1 ms (m4-plan section 5; the X5's steps are 1000 to 1028 µs).
pub const GAP_S: f64 = 0.005;

/// A gap longer than this (seconds) splits the series into runs
/// (m4-plan section 5).
pub const LONG_GAP_S: f64 = 0.050;

/// One IMU reading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImuSample {
    /// Seconds on the camera's clock (the clock of the exposure stamps,
    /// m4-plan 3.3).
    pub t: f64,
    /// Rotation rate in rad/s, body frame, right-handed:
    /// `dR_wb/dt = R_wb [gyro]×` (m4-plan 3.2).
    pub gyro: DVec3,
    /// Specific force in g, body frame: `R_wbᵀ (lin_acc + Y)`, so a
    /// camera at rest reads +1 g along its body's up.
    pub accel: DVec3,
}

impl ImuSample {
    /// Whether every value is finite.
    pub fn is_finite(&self) -> bool {
        self.t.is_finite() && self.gyro.is_finite() && self.accel.is_finite()
    }
}

/// A step longer than [`GAP_S`] between samples `before` and `before + 1`
/// of an [`ImuSeries`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    /// The index of the sample before the gap.
    pub before: usize,
    /// The step's length, in seconds.
    pub step: f64,
    /// Whether it is longer than [`LONG_GAP_S`], so a new run starts
    /// after it.
    pub long: bool,
}

/// What [`ImuSeries::new`] dropped and flagged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ImuReport {
    /// Samples given.
    pub input: usize,
    /// Samples kept.
    pub kept: usize,
    /// Samples dropped for a non-finite value.
    pub non_finite: usize,
    /// Samples dropped for a stamp that repeats or goes back.
    pub non_increasing: usize,
    /// Gaps (steps over [`GAP_S`]), long ones included.
    pub gaps: usize,
    /// Gaps over [`LONG_GAP_S`], each of which starts a new run.
    pub long_gaps: usize,
}

impl ImuReport {
    /// Whether anything was dropped or flagged.
    pub fn is_clean(&self) -> bool {
        self.non_finite == 0 && self.non_increasing == 0 && self.gaps == 0
    }
}

/// Why there is no series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ImuError {
    /// No samples were given.
    #[error("no IMU samples")]
    Empty,
    /// Every sample was dropped.
    #[error(
        "no usable IMU samples: {non_finite} not finite, {non_increasing} with a repeated or \
         backward stamp"
    )]
    NoneUsable {
        non_finite: usize,
        non_increasing: usize,
    },
}

/// Checked samples: finite, with strictly increasing stamps, their gaps
/// found and their runs split (m4-plan section 5).
#[derive(Debug, Clone, PartialEq)]
pub struct ImuSeries {
    samples: Vec<ImuSample>,
    gaps: Vec<Gap>,
    runs: Vec<Range<usize>>,
    report: ImuReport,
}

impl ImuSeries {
    /// Checks `samples` as the module docs say. Fails only when nothing is
    /// left.
    pub fn new(samples: impl IntoIterator<Item = ImuSample>) -> Result<ImuSeries, ImuError> {
        let mut report = ImuReport::default();
        let mut kept: Vec<ImuSample> = Vec::new();
        for s in samples {
            report.input += 1;
            if !s.is_finite() {
                report.non_finite += 1;
                continue;
            }
            if kept.last().is_some_and(|last| s.t <= last.t) {
                report.non_increasing += 1;
                continue;
            }
            kept.push(s);
        }
        if report.input == 0 {
            return Err(ImuError::Empty);
        }
        if kept.is_empty() {
            return Err(ImuError::NoneUsable {
                non_finite: report.non_finite,
                non_increasing: report.non_increasing,
            });
        }
        report.kept = kept.len();

        let mut gaps = Vec::new();
        let mut runs = Vec::new();
        let mut run_start = 0;
        for (i, w) in kept.windows(2).enumerate() {
            let step = w[1].t - w[0].t;
            if step > GAP_S {
                let long = step > LONG_GAP_S;
                gaps.push(Gap {
                    before: i,
                    step,
                    long,
                });
                if long {
                    runs.push(run_start..i + 1);
                    run_start = i + 1;
                }
            }
        }
        runs.push(run_start..kept.len());
        report.gaps = gaps.len();
        report.long_gaps = gaps.iter().filter(|g| g.long).count();

        Ok(ImuSeries {
            samples: kept,
            gaps,
            runs,
            report,
        })
    }

    /// The kept samples, in order of strictly increasing stamps.
    pub fn samples(&self) -> &[ImuSample] {
        &self.samples
    }

    /// The number of kept samples (at least 1).
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Always false: a series holds at least one sample.
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// The gaps, in order.
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// The runs, as index ranges into [`samples`](Self::samples): one, plus
    /// one more after each long gap.
    pub fn runs(&self) -> &[Range<usize>] {
        &self.runs
    }

    /// What was dropped and flagged.
    pub fn report(&self) -> &ImuReport {
        &self.report
    }

    /// Whether sample `i` sits beside a gap (either side).
    pub fn is_flagged(&self, i: usize) -> bool {
        let at = self.gaps.partition_point(|g| g.before + 1 < i);
        self.gaps[at..]
            .iter()
            .take_while(|g| g.before <= i)
            .any(|g| g.before == i || g.before + 1 == i)
    }

    /// The gap that follows sample `i`, if the step from `i` to `i + 1` is
    /// one.
    pub fn gap_after(&self, i: usize) -> Option<&Gap> {
        self.gaps
            .binary_search_by(|g| g.before.cmp(&i))
            .ok()
            .map(|k| &self.gaps[k])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t: f64) -> ImuSample {
        ImuSample {
            t,
            gyro: DVec3::ZERO,
            accel: DVec3::Y,
        }
    }

    #[test]
    fn empty_input_is_an_error() {
        assert_eq!(ImuSeries::new([]), Err(ImuError::Empty));
    }

    #[test]
    fn nothing_usable_is_an_error_that_counts() {
        let mut bad = at(0.0);
        bad.gyro.x = f64::NAN;
        let e = ImuSeries::new([bad, at(f64::INFINITY)]).unwrap_err();
        assert_eq!(
            e,
            ImuError::NoneUsable {
                non_finite: 2,
                non_increasing: 0
            }
        );
    }

    #[test]
    fn drops_non_finite_and_non_increasing_and_counts_them() {
        let mut nan = at(0.003);
        nan.accel.z = f64::NAN;
        let s = ImuSeries::new([
            at(0.000),
            at(0.001),
            at(0.001),  // repeated
            at(0.0005), // backward
            nan,
            at(0.002),
        ])
        .unwrap();
        let ts: Vec<f64> = s.samples().iter().map(|s| s.t).collect();
        assert_eq!(ts, [0.000, 0.001, 0.002]);
        let r = s.report();
        assert_eq!(
            (r.input, r.kept, r.non_finite, r.non_increasing),
            (6, 3, 1, 2)
        );
        assert!(!r.is_clean());
        assert_eq!(s.runs().len(), 1);
        assert_eq!(s.runs()[0], 0..3);
    }

    #[test]
    fn a_gap_is_flagged_on_both_sides_and_a_long_one_splits_runs() {
        // Steps: 1 ms, 1 ms, 6 ms (gap), 1 ms, 60 ms (long gap), 1 ms.
        let s = ImuSeries::new([0.0, 0.001, 0.002, 0.008, 0.009, 0.069, 0.070].map(at)).unwrap();
        assert_eq!(s.report().gaps, 2);
        assert_eq!(s.report().long_gaps, 1);
        assert_eq!(s.gaps()[0].before, 2);
        assert!(!s.gaps()[0].long);
        assert!((s.gaps()[0].step - 0.006).abs() < 1e-12);
        assert_eq!(s.gaps()[1].before, 4);
        assert!(s.gaps()[1].long);
        let flagged: Vec<usize> = (0..s.len()).filter(|&i| s.is_flagged(i)).collect();
        assert_eq!(flagged, [2, 3, 4, 5]);
        assert_eq!(s.runs(), &[0..5, 5..7]);
        assert!(s.gap_after(2).is_some());
        assert!(s.gap_after(3).is_none());
    }

    #[test]
    fn a_step_of_exactly_five_ms_is_not_a_gap() {
        // 0.005 and 0.0 are exact differences, so this is the boundary.
        let s = ImuSeries::new([0.0, 0.005].map(at)).unwrap();
        assert_eq!(s.report().gaps, 0);
        assert!(s.report().is_clean());
    }

    #[test]
    fn x5_jitter_is_not_a_gap() {
        let mut t = 0u64;
        let samples: Vec<ImuSample> = (0..1000)
            .map(|k| {
                let s = at(t as f64 * 1e-6);
                t += 1000 + (k * 7 % 29);
                s
            })
            .collect();
        let s = ImuSeries::new(samples).unwrap();
        assert!(s.report().is_clean());
        assert_eq!(s.runs().len(), 1);
    }

    proptest::proptest! {
        /// Whatever the stamps: what is kept is finite and strictly
        /// increasing, the counts add up, the runs tile the samples and
        /// split exactly at the long gaps, and every gap is flagged on
        /// both sides.
        #[test]
        fn invariants_hold_for_any_stamps(
            steps in proptest::collection::vec(
                (-0.002..0.08f64, 0..20u8),
                1..300,
            ),
        ) {
            let mut t = 10.0;
            let samples: Vec<ImuSample> = steps
                .iter()
                .map(|&(dt, bad)| {
                    t += dt;
                    let mut s = at(t);
                    if bad == 0 {
                        s.gyro.y = f64::NAN;
                    }
                    s
                })
                .collect();
            let Ok(series) = ImuSeries::new(samples) else {
                // Only when every sample is bad.
                proptest::prop_assert!(steps.iter().all(|&(_, b)| b == 0));
                return Ok(());
            };
            let r = series.report();
            proptest::prop_assert_eq!(r.input, steps.len());
            proptest::prop_assert_eq!(r.kept + r.non_finite + r.non_increasing, r.input);
            proptest::prop_assert_eq!(r.kept, series.len());
            for w in series.samples().windows(2) {
                proptest::prop_assert!(w[1].t > w[0].t);
            }
            proptest::prop_assert!(series.samples().iter().all(ImuSample::is_finite));
            let runs = series.runs();
            proptest::prop_assert_eq!(runs.len(), r.long_gaps + 1);
            proptest::prop_assert_eq!(runs[0].start, 0);
            proptest::prop_assert_eq!(runs[runs.len() - 1].end, series.len());
            for w in runs.windows(2) {
                proptest::prop_assert_eq!(w[0].end, w[1].start);
                let gap = series.gap_after(w[0].end - 1);
                proptest::prop_assert!(gap.is_some_and(|g| g.long));
            }
            for (i, w) in series.samples().windows(2).enumerate() {
                let step = w[1].t - w[0].t;
                proptest::prop_assert_eq!(series.gap_after(i).is_some(), step > GAP_S);
                if step > GAP_S {
                    proptest::prop_assert!(series.is_flagged(i) && series.is_flagged(i + 1));
                }
            }
            let flagged = (0..series.len()).filter(|&i| series.is_flagged(i)).count();
            proptest::prop_assert!(flagged <= 2 * r.gaps);
        }
    }
}
