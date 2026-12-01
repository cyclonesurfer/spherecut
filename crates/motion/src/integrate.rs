//! Gyro integration (m4-plan section 5).
//!
//! The rates are right-handed body rates, `dR_wb/dt = R_wb [ω]×` (m4-plan
//! 3.2), so each step multiplies on the right:
//!
//! ```text
//! R_{k+1} = R_k · exp(φ_k),  φ_k = ½(ω_k + ω_{k+1}) Δt + (1/12)(ω_k × ω_{k+1}) Δt²
//! ```
//!
//! the trapezoid plus Bortz's second-order coning term, with `exp` the
//! exact axis-angle map (sphere's [`spline::exp`]) and the product
//! renormalised every step.
//!
//! The coning term's sign follows from the rotation vector's own equation
//! (Bortz 1971), `φ' = ω + ½ φ × ω + …`: with `ω` linear over the step,
//! `φ(t) ≈ ∫ω` and `½ ∫ φ × ω dt = (1/12)(ω_k × ω_{k+1}) Δt²`. It is `+`
//! only because the step multiplies on the right (body rates); the test
//! `coning_converges_as_dt_squared` checks it against a closed-form
//! coning motion, with the flipped sign as its control.
//!
//! Gaps (m4-plan section 5, [`crate::imu`]): a step over [`GAP_S`] is
//! crossed with the mean rate alone, `φ = ½(ω_k + ω_{k+1}) Δt` (the
//! coning term assumes the rate is linear over a step, which nothing says
//! of a gap). So is a step over [`LONG_GAP_S`], as the plan says; it also
//! starts a new run, and the [`Track`] keeps the runs so that fusion
//! re-levels the new run from gravity and knows its heading across the
//! gap is a guess.
//!
//! Between samples, [`Track::at`] turns by each step's own `φ_k` scaled to
//! the time, `R_k · exp(φ_k (t − t_k) / Δt)`. The plan writes `R(t_k) ·
//! exp(ω̄ (t − t_k))`, which is the same for a constant rate; with the
//! coning term in `φ_k` the lookup also meets `R_{k+1}` at `t_{k+1}`, where
//! the plan's form would jump by the coning term.
//!
//! [`spline::exp`]: spherecut_sphere::spline::exp
//! [`GAP_S`]: crate::imu::GAP_S
//! [`LONG_GAP_S`]: crate::imu::LONG_GAP_S

use std::ops::Range;

use glam::{DQuat, DVec3};
use spherecut_sphere::spline;

use crate::imu::ImuSeries;

/// One step's rotation vector `φ` from the rates at its ends (bias already
/// removed) and its length in seconds: the trapezoid plus the coning term.
pub fn step_rotation(w0: DVec3, w1: DVec3, dt: f64) -> DVec3 {
    0.5 * (w0 + w1) * dt + w0.cross(w1) * (dt * dt / 12.0)
}

/// `R_wb` at every sample of a series (m4-plan section 5).
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    times: Vec<f64>,
    orientations: Vec<DQuat>,
    /// `φ_k` of the step from sample k to k + 1, so [`Track::at`] meets
    /// each sample exactly.
    steps: Vec<DVec3>,
    runs: Vec<Range<usize>>,
}

/// Integrates `series`, less `bias` (rad/s, body), from the identity.
pub fn integrate(series: &ImuSeries, bias: DVec3) -> Track {
    integrate_from(series, bias, DQuat::IDENTITY)
}

/// Integrates `series`, less `bias` (rad/s, body), from `initial`, the
/// world-from-body orientation at the first sample.
///
/// `bias` must be finite and `initial` a finite, non-zero quaternion
/// (checked in debug builds): either would otherwise make every
/// orientation NaN.
pub fn integrate_from(series: &ImuSeries, bias: DVec3, initial: DQuat) -> Track {
    debug_assert!(bias.is_finite(), "bias not finite: {bias}");
    debug_assert!(
        initial.is_finite() && initial.length_squared() > 0.0,
        "initial orientation not a rotation: {initial}"
    );
    let samples = series.samples();
    let n = samples.len();
    let mut orientations = Vec::with_capacity(n);
    let mut steps = Vec::with_capacity(n.saturating_sub(1));
    let mut q = initial.normalize();
    orientations.push(q);
    for (k, w) in samples.windows(2).enumerate() {
        let dt = w[1].t - w[0].t;
        let w0 = w[0].gyro - bias;
        let w1 = w[1].gyro - bias;
        let phi = match series.gap_after(k) {
            None => step_rotation(w0, w1, dt),
            Some(_) => 0.5 * (w0 + w1) * dt,
        };
        q = (q * spline::exp(phi)).normalize();
        orientations.push(q);
        steps.push(phi);
    }
    Track {
        times: samples.iter().map(|s| s.t).collect(),
        orientations,
        steps,
        runs: series.runs().to_vec(),
    }
}

impl Track {
    /// The samples' stamps, seconds.
    pub fn times(&self) -> &[f64] {
        &self.times
    }

    /// `R_wb` at each sample.
    pub fn orientations(&self) -> &[DQuat] {
        &self.orientations
    }

    /// The runs, as the series split them (index ranges).
    pub fn runs(&self) -> &[Range<usize>] {
        &self.runs
    }

    /// The number of samples (at least 1).
    pub fn len(&self) -> usize {
        self.times.len()
    }

    /// Always false: a track holds at least one sample.
    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    /// `R_wb` at time `t`: between samples k and k + 1, `R_k · exp(φ_k (t
    /// − t_k) / Δt)`, the step's own rotation at a constant rate, so it is
    /// exact for a constant rate and meets every sample; held at the ends.
    /// A NaN `t` is before every sample, so it gives the first orientation
    /// (and fails a debug assertion).
    pub fn at(&self, t: f64) -> DQuat {
        debug_assert!(!t.is_nan(), "Track::at(NaN)");
        let i = self.times.partition_point(|&s| s <= t);
        if i == 0 {
            return self.orientations[0];
        }
        let k = i - 1;
        if k + 1 >= self.times.len() {
            return self.orientations[k];
        }
        let f = (t - self.times[k]) / (self.times[k + 1] - self.times[k]);
        (self.orientations[k] * spline::exp(self.steps[k] * f)).normalize()
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{PI, TAU};

    use proptest::prelude::*;
    use spherecut_testkit::control::{at_most, must_fail};

    use super::*;
    use crate::imu::ImuSample;

    fn sample(t: f64, gyro: DVec3) -> ImuSample {
        ImuSample {
            t,
            gyro,
            accel: DVec3::Y,
        }
    }

    /// The angle between two orientations, radians.
    fn angle(a: DQuat, b: DQuat) -> f64 {
        spline::log(a.inverse() * b).length()
    }

    /// A constant rate about any axis is exact to 1e-12 rad over 10⁶
    /// steps (m4-plan section 5).
    #[test]
    fn constant_rate_is_exact_over_a_million_steps() {
        let n = 1_000_000;
        let dt = 1e-3;
        for w in [
            DVec3::new(0.0, 0.0, 1.0),
            DVec3::new(0.3, -1.1, 0.7),
            DVec3::new(-5.0, 2.0, 9.0),
        ] {
            let series = ImuSeries::new((0..=n).map(|k| sample(k as f64 * dt, w))).unwrap();
            let track = integrate(&series, DVec3::ZERO);
            let end = *series.samples().last().map(|s| &s.t).unwrap();
            let truth = spline::exp(w * end);
            let err = angle(*track.orientations().last().unwrap(), truth);
            assert!(err <= 1e-12, "rate {w}: {err:e} rad after {n} steps");
            // Between samples too.
            let t = 734.5675;
            assert!(angle(track.at(t), spline::exp(w * t)) <= 1e-12);
        }
    }

    /// A bias is subtracted before integrating.
    #[test]
    fn bias_is_removed() {
        let b = DVec3::new(0.01, -0.02, 0.005);
        let w = DVec3::new(0.0, 1.0, 0.0);
        let series = ImuSeries::new((0..=1000).map(|k| sample(k as f64 * 1e-3, w + b))).unwrap();
        let track = integrate(&series, b);
        let err = angle(*track.orientations().last().unwrap(), spline::exp(w));
        assert!(err < 1e-13, "{err:e}");
    }

    /// Coning: the rig at `R(t) = R_z(Ωt) R_x(β) R_z(−Ωt)` (its x axis
    /// tilted by β, precessing about z), whose body rate is
    /// `ω(t) = Ω R_z(Ωt) (0, sin β, cos β − 1)`.
    fn coning(omega: f64, beta: f64) -> (impl Fn(f64) -> DQuat, impl Fn(f64) -> DVec3) {
        let r = move |t: f64| {
            DQuat::from_rotation_z(omega * t)
                * DQuat::from_rotation_x(beta)
                * DQuat::from_rotation_z(-omega * t)
        };
        let w = move |t: f64| {
            omega
                * (DQuat::from_rotation_z(omega * t)
                    * DVec3::new(0.0, beta.sin(), beta.cos() - 1.0))
        };
        (r, w)
    }

    /// The largest error over `seconds` of integrating the coning motion at
    /// step `dt`, with the coning term's sign `sign` (1 as the plan says).
    fn coning_error(dt: f64, seconds: f64, sign: f64) -> f64 {
        let (r, w) = coning(TAU * 2.0, 0.4);
        let n = (seconds / dt).round() as usize;
        let mut q = r(0.0);
        let mut worst = 0.0_f64;
        for k in 0..n {
            let (t0, t1) = (k as f64 * dt, (k + 1) as f64 * dt);
            let (w0, w1) = (w(t0), w(t1));
            let phi = 0.5 * (w0 + w1) * dt + sign * w0.cross(w1) * (dt * dt / 12.0);
            q = (q * spline::exp(phi)).normalize();
            worst = worst.max(angle(q, r(t1)));
        }
        worst
    }

    /// The closed form's rate is right: it matches a central difference of
    /// the closed form's orientation.
    #[test]
    fn coning_closed_form_rate_is_its_derivative() {
        let (r, w) = coning(3.0, 0.7);
        let h = 1e-5;
        for t in [0.0, 0.3, 1.7] {
            let d = (spline::log(r(t).inverse() * r(t + h))
                - spline::log(r(t).inverse() * r(t - h)))
                / (2.0 * h);
            assert!((d - w(t)).length() < 1e-8, "{d} vs {}", w(t));
        }
    }

    /// Coning motion converges as Δt² against its closed form (a 2 Hz
    /// cone of 0.4 rad, 10 s), and the coning term's sign is the one that
    /// helps. Its drift about the cone's axis grows with time, and the term
    /// takes away half of it: the other half is the trapezoid's own
    /// quadrature error on sampled rates, of the same order (Bortz's
    /// algorithms assume the gyro gives each step's integrated angle, not
    /// rate samples). So without the term the error doubles, and with its
    /// sign flipped it triples (measured: 2.51e-4, 5.02e-4 and 7.52e-4 rad
    /// at 1 ms), both of which the controls hold past 3e-4.
    #[test]
    fn coning_converges_as_dt_squared() {
        let secs = 10.0;
        let e = [4e-3, 2e-3, 1e-3].map(|dt| coning_error(dt, secs, 1.0));
        for pair in e.windows(2) {
            let ratio = pair[0] / pair[1];
            assert!((3.9..=4.1).contains(&ratio), "errors {e:?}: ratio {ratio}");
        }
        let bound = |err: f64| at_most(err, 3e-4);
        assert_eq!(bound(e[2]).passes(), Some(true), "{:e}", e[2]);
        let none = must_fail("no coning term", bound(coning_error(1e-3, secs, 0.0)));
        assert!(none > 1.9 * e[2], "none {none:e} against {:e}", e[2]);
        let flipped = must_fail(
            "coning term with its sign flipped",
            bound(coning_error(1e-3, secs, -1.0)),
        );
        assert!(
            flipped > 2.9 * e[2],
            "flipped {flipped:e} against {:e}",
            e[2]
        );
    }

    #[test]
    fn at_meets_every_sample_and_holds_at_the_ends() {
        let samples: Vec<ImuSample> = (0..50)
            .map(|k| {
                let t = k as f64 * 1e-3;
                sample(t, DVec3::new((5.0 * t).sin(), 2.0, t))
            })
            .collect();
        let series = ImuSeries::new(samples).unwrap();
        let track = integrate_from(&series, DVec3::ZERO, DQuat::from_rotation_y(0.5));
        for (t, q) in track.times().iter().zip(track.orientations()) {
            assert!(angle(track.at(*t), *q) < 1e-15);
        }
        assert_eq!(track.at(-1.0), track.orientations()[0]);
        assert_eq!(track.at(1.0), *track.orientations().last().unwrap());
        assert!(angle(track.orientations()[0], DQuat::from_rotation_y(0.5)) < 1e-15);
    }

    /// A gap, short or long, is crossed with the mean rate; a long one
    /// also starts a run; both are flagged by the series.
    #[test]
    fn gaps_are_crossed_with_the_mean_rate() {
        let w = DVec3::new(0.0, 0.0, 2.0);
        let ts = [0.0, 0.001, 0.011, 0.012, 0.112, 0.113];
        let series = ImuSeries::new(ts.map(|t| sample(t, w))).unwrap();
        assert!(series.is_flagged(1) && series.is_flagged(2));
        assert!(series.is_flagged(3) && series.is_flagged(4));
        let track = integrate(&series, DVec3::ZERO);
        let q = track.orientations();
        // Through the 10 ms gap: the mean rate's turn exactly.
        assert!(angle(q[2], spline::exp(w * 0.011)) < 1e-15);
        // Across the 100 ms gap: the mean rate's turn too, and the lookup
        // follows it inside the gap.
        assert!(angle(q[4], spline::exp(w * 0.112)) < 1e-14);
        assert!(angle(track.at(0.05), spline::exp(w * 0.05)) < 1e-14);
        assert_eq!(track.runs(), &[0..4, 4..6]);
    }

    /// A non-finite bias or a zero initial orientation would make every
    /// orientation NaN; debug builds refuse them.
    #[test]
    #[cfg(debug_assertions)]
    fn nan_inputs_are_refused_in_debug() {
        let series = ImuSeries::new([0.0, 0.001].map(|t| sample(t, DVec3::X))).unwrap();
        let nan_bias =
            std::panic::catch_unwind(|| integrate(&series, DVec3::new(f64::NAN, 0.0, 0.0)));
        assert!(nan_bias.is_err());
        let zero = std::panic::catch_unwind(|| {
            integrate_from(&series, DVec3::ZERO, DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0))
        });
        assert!(zero.is_err());
        let track = integrate(&series, DVec3::ZERO);
        assert!(std::panic::catch_unwind(|| track.at(f64::NAN)).is_err());
    }

    /// Stamps in whole µs from 0 to `seconds`, each step `base` plus a
    /// uniform 0 to `jitter` µs (a fixed LCG, so the test is the same
    /// every run).
    fn stamps(seconds: f64, base: u64, jitter: u64) -> Vec<f64> {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut us = 0u64;
        let mut out = Vec::new();
        while (us as f64) <= seconds * 1e6 {
            out.push(us as f64 * 1e-6);
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            us += base + (state >> 33) % (jitter + 1);
        }
        out
    }

    /// The largest error of integrating the rates `w` sampled at
    /// `truth_times`, stamped `times`, against the closed form `r`.
    fn worst(
        r: &impl Fn(f64) -> DQuat,
        w: &impl Fn(f64) -> DVec3,
        times: &[f64],
        truth_times: &[f64],
    ) -> f64 {
        let series = ImuSeries::new(
            truth_times
                .iter()
                .zip(times)
                .map(|(&tt, &t)| sample(t, w(tt))),
        )
        .unwrap();
        let track = integrate_from(&series, DVec3::ZERO, r(truth_times[0]));
        track
            .orientations()
            .iter()
            .zip(truth_times)
            .map(|(q, &t)| angle(*q, r(t)))
            .fold(0.0_f64, f64::max)
    }

    /// Jittered stamps (1000 to 1028 µs, the X5's spread) change nothing
    /// beyond 1e-9 rad over 60 s on a smooth trajectory (m4-plan section
    /// 5): a cone turning once in 100 s (rates about 1 °/s; measured
    /// 2.1e-10 rad). Faster, the integrator's own Δt² error passes 1e-9
    /// whatever the stamps (1.4e-8 rad turning once in 20 s, 1.1e-7 in
    /// 10 s), so on a fast cone (2 Hz) the test is instead that the
    /// jittered error lies between those of steady 1000 and 1028 µs
    /// stamps. Control: the nominal 1 ms taken for the stamps.
    #[test]
    fn jittered_stamps_change_nothing() {
        let (r, w) = coning(TAU * 0.01, 0.3);
        let times = stamps(60.0, 1000, X5_SPREAD_US);
        let bound = |e: f64| at_most(e, 1e-9);
        let e = worst(&r, &w, &times, &times);
        assert_eq!(bound(e).passes(), Some(true), "{e:e}");
        let nominal: Vec<f64> = (0..times.len()).map(|k| k as f64 * 1e-3).collect();
        let off = must_fail(
            "the nominal 1 ms instead of the stamps",
            bound(worst(&r, &w, &nominal, &times)),
        );
        assert!(off > 1e-3, "{off:e}");

        let (r, w) = coning(TAU * 2.0, 0.4);
        let at = |base, jitter| {
            let t = stamps(10.0, base, jitter);
            worst(&r, &w, &t, &t)
        };
        let (short, jittered, long) = (at(1000, 0), at(1000, X5_SPREAD_US), at(1028, 0));
        assert!(
            short < jittered && jittered < long,
            "{short:e} {jittered:e} {long:e}"
        );
    }

    /// The X5's step spread, µs.
    const X5_SPREAD_US: u64 = 28;

    fn rate() -> impl Strategy<Value = DVec3> {
        (-30.0..30.0f64, -30.0..30.0f64, -30.0..30.0f64).prop_map(|(x, y, z)| DVec3::new(x, y, z))
    }

    proptest! {
        /// A constant rate integrated forward, then its negation over the
        /// mirrored steps, returns to the start within 1e-9 rad.
        #[test]
        fn forward_then_back_returns(
            w in rate(),
            dts in prop::collection::vec(0.0005..0.0045f64, 1..200),
            start in (-PI..PI, -1.0..1.0f64, -PI..PI),
        ) {
            let mut t = 0.0;
            let mut samples = vec![sample(t, w)];
            for dt in &dts {
                t += dt;
                samples.push(sample(t, w));
            }
            // The step between the last +w and the first −w turns by
            // nothing: its mean rate is 0 and w × −w = 0.
            t += 0.001;
            samples.push(sample(t, -w));
            for dt in dts.iter().rev() {
                t += dt;
                samples.push(sample(t, -w));
            }
            let q0 = DQuat::from_rotation_y(start.0)
                * DQuat::from_rotation_x(start.1)
                * DQuat::from_rotation_z(start.2);
            let series = ImuSeries::new(samples).unwrap();
            let track = integrate_from(&series, DVec3::ZERO, q0);
            let err = angle(*track.orientations().last().unwrap(), q0);
            prop_assert!(err <= 1e-9, "{err:e}");
        }

        /// Any sequence of rates and steps (gaps included) stays unit
        /// length within 1e-12.
        #[test]
        fn stays_unit_length(
            steps in prop::collection::vec((rate(), 0.0001..0.08f64), 1..300),
        ) {
            let mut t = 0.0;
            let samples: Vec<ImuSample> = steps
                .iter()
                .map(|&(w, dt)| {
                    t += dt;
                    sample(t, w)
                })
                .collect();
            let series = ImuSeries::new(samples).unwrap();
            let track = integrate(&series, DVec3::ZERO);
            for q in track.orientations() {
                prop_assert!((q.length() - 1.0).abs() <= 1e-12);
            }
            prop_assert!((track.at(t * 0.37).length() - 1.0).abs() <= 1e-12);
        }

        /// A constant rate over any steps, gaps short and long included:
        /// every sample and the lookup at any time agree with the closed
        /// form `q0 · exp(ω (t − t_0))`, so the lookup is continuous across
        /// gaps and meets the samples.
        #[test]
        fn at_follows_a_constant_rate_anywhere(
            w in rate(),
            dts in prop::collection::vec(0.0001..0.08f64, 1..300),
            at_fracs in prop::collection::vec(-0.1..1.1f64, 1..20),
        ) {
            let q0 = DQuat::from_rotation_x(0.3) * DQuat::from_rotation_z(-1.2);
            let mut t = 5.0;
            let mut samples = vec![sample(t, w)];
            for dt in &dts {
                t += dt;
                samples.push(sample(t, w));
            }
            let (t0, t_end) = (5.0, t);
            let series = ImuSeries::new(samples).unwrap();
            let track = integrate_from(&series, DVec3::ZERO, q0);
            let truth = |t: f64| q0 * spline::exp(w * (t.clamp(t0, t_end) - t0));
            for (&tk, &q) in track.times().iter().zip(track.orientations()) {
                let err = angle(q, truth(tk));
                prop_assert!(err <= 1e-9, "sample at {tk}: {err:e}");
            }
            for f in at_fracs {
                let ti = t0 + f * (t_end - t0);
                let err = angle(track.at(ti), truth(ti));
                prop_assert!(err <= 1e-9, "at {ti}: {err:e}");
            }
        }
    }
}
