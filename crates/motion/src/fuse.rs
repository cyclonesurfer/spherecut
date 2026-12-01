//! Gravity fusion (m4-plan section 6, D102): the gyro's shape, the
//! accelerometer's tilt, and only when the accelerometer can be read.
//!
//! The gyro alone drifts (0.13 °/s of bias is 8° a minute), and the
//! accelerometer alone is wrong whenever the camera accelerates. [`fuse`]
//! keeps the integrated gyro and pulls only its **tilt** towards gravity,
//! with a gain that falls to 0 whenever the reading can't be gravity.
//!
//! # The filter (m4-plan 6.1)
//!
//! A complementary filter on the rotation group, Mahony's form without
//! the integral term (6.3's bias estimate replaces it). With `R = R_wb`
//! and `â` the low-passed accelerometer's direction (the body's measured
//! up), the predicted up is `û = Rᵀ Y` and the error `e = â × û`. In the
//! world that is `e_w = R e = (R â) × Y`, the axis that turns the measured
//! up onto the world's up. It is **horizontal by construction**
//! (`e_w · Y = 0` for any `R` and `â`), so the correction is a tilt and
//! never a turn about the vertical: gravity says nothing about heading and
//! cannot drag it, even upside down. m4-plan 6.1 projects `e_w` onto the
//! horizontal plane; that projection is the identity here (checked by a
//! test), and stays in the code only as a guard for later edits.
//!
//! Each step applies the correction as a world rotation about that
//! horizontal axis, before the gyro's own step:
//!
//! ```text
//! forward  k → k+1:  R_{k+1} = exp(g_k Δt e_w,k)     · R_k     · exp(φ_k)
//! backward k+1 → k:  R_k     = exp(g_k+1 Δt e_w,k+1) · R_{k+1} · exp(−φ_k)
//! ```
//!
//! with `φ_k` the gyro's step (trapezoid plus coning, [`step_rotation`]),
//! and the gain `g = k₀ · w`, `k₀ = 1/τ`. The backward step is the
//! time-reversed system `dR/ds = R [−ω]×` with the correction still
//! turning towards gravity, which in the body's rates is `−(ω − k e)`;
//! stepping back with `−(ω + k e)` would make the correction push away
//! from gravity. Written in the world, as here, the product of
//! corrections is exactly a product of rotations about horizontal axes, so
//! the fused orientation differs from the gyro's alone by a tilt (the
//! test `tilt_only_never_turns_the_heading` checks it through flips).
//!
//! **Forward and backward** (D102): an editor has the whole clip, so the
//! filter runs both ways and the two are averaged, which takes away the
//! lag each has alone. A constant residual bias, for one, leans the
//! forward pass by `bτ` one way and the backward pass by `bτ` the other.
//!
//! * The two passes don't share a heading reference unless made to (each
//!   would start at "heading 0" at its own end, and averaging would halve
//!   every heading change), and the heading is the gyro's anyway, so the
//!   average takes **only the tilt** from the two: the fused up in the
//!   body is the midpoint of the two passes' (`normalize(û_f + û_b)`,
//!   the slerp at ½ of the two directions), and the forward pass is
//!   tilted onto it by the shortest rotation, about a horizontal axis.
//!   The heading is the forward pass's.
//! * Each pass starts from a converged tilt, so neither end of the clip is
//!   left with one pass's start-up error: a first, warm-up forward pass
//!   starts from gravity at the first trusted sample (heading 0); the
//!   backward pass starts at the last trusted sample from the warm-up's
//!   orientation there; and the forward pass starts at the first trusted
//!   sample from the backward pass's tilt there, heading 0. (A single
//!   reading's lean, 2.9° at the start of the walk case, would otherwise
//!   leave half of it in the average.)
//! * "Heading 0" is the rig's: the rig's forward faces −Z, by sphere's
//!   [`Ypr`] with its yaw set to 0, through [`FusionParams::mount`].
//!
//! # When gravity is trusted (m4-plan 6.2)
//!
//! The weight is the product of three, each 1 when the reading is clean
//! and 0 when it is useless:
//!
//! * `w_mag = clamp(1 − ||a| − 1| / mag_tol, 0, 1)`, on the raw reading's
//!   magnitude (the low-pass is for the direction only);
//! * `w_rate = clamp(1 − |ω| / rate_limit, 0, 1)`: a fast spin puts
//!   centripetal acceleration on an IMU off the spin axis;
//! * `w_agree = clamp(1 − (angle(â, û) − agree_start) / (agree_end −
//!   agree_start), 0, 1)`: a reading far from where the gyro says up is,
//!   while its magnitude looks normal, is sustained acceleration;
//! * and a **hold-off**: after any raw reading below 0.5 g (freefall) or
//!   above 1.5 g (a landing), the weight stays 0 for 0.25 s, so a
//!   landing's ringing doesn't reach the horizon. It is triggered on those
//!   two thresholds, not on `w_mag = 0` (which a walk's bob reaches every
//!   step).
//!
//! **Lockout and its recovery.** `w_agree` has a cost: once the estimate
//! is more than `agree_end` off (a spin past the gyro's range, which
//! clips it: 360° in 0.2 s peaks at 2700 °/s against the X5's 2000; or a
//! long unreadable span with an uncorrected bias), every reading disagrees
//! and the filter would never correct again. So a pass whose `w_agree` is
//! 0 at a **settled** sample re-levels from gravity there, as across a
//! long gap. A sample is settled when it lies in a span at least
//! [`SETTLE_S`] long whose readings are each within [`SETTLE_MAG_G`] of
//! 1 g, trusted (`w_mag · w_rate` at least ½, no hold-off), and whose
//! low-passed directions stay within [`SETTLE_ANGLE`] of the span's first:
//! gravity, read steadily for over a second. A sustained sideways
//! acceleration that reads within 0.02 g of 1 g is under 0.2 g and
//! under 11.3° off vertical, so it cannot alone put `w_agree` at 0 (15°)
//! and cannot trigger a re-level. The report lists where the final passes
//! re-levelled ([`FusionReport::lockout_relevels`]).
//!
//! The default `agree_end` is 15°, not m4-plan 6.2's 30°, measured on
//! its car turn: 0.4 g sideways reads 1.077 g (sideways acceleration `h`
//! changes the magnitude only by `√(1 + h²) − 1 ≈ h²/2`), which `w_mag`
//! half trusts, and 21.8° off vertical, which a 30° `w_agree` half trusts
//! too. The estimate then leans towards the reading, the disagreement
//! shrinks, `w_agree` recovers, and the filter converges on the wrong
//! tilt: 10.2° with the plan's limits, against a 2° bound; 0.35° with
//! 15°.
//!
//! What is left is the filter's nature, and it is not small: a sustained
//! acceleration that the gates half admit leans the horizon towards it,
//! as no complementary filter can tell it from a tilt. The same turn's
//! worst lean, by its sideways acceleration (X5 noise, the defaults; the
//! test `car_turn_leans_by_lateral_g` pins them):
//!
//! | sideways | 0.1 g | 0.15 g | 0.2 g | 0.25 g | 0.3 g | 0.35 g | 0.4 g | 0.5 g |
//! |---|---|---|---|---|---|---|---|---|
//! | off vertical | 5.7° | 8.5° | 11.3° | 14.0° | 16.7° | 19.3° | 21.8° | 26.6° |
//! | lean | 5.0° | 7.3° | 9.4° | 11.0° | 8.1° | 0.8° | 0.6° | 0.2° |
//!
//! So m4-plan 6.4's 2° holds from about 0.35 g up; a gentler turn, the
//! common kind, leans most of the way to its reading (the gates can't
//! refuse a reading that `w_mag` and `w_agree` both find plausible), and
//! `agree_end` at 30° is no better (12° at 0.3 to 0.35 g).
//!
//! The accelerometer's direction is low-passed first by a zero-phase
//! (forward and backward) second-order Butterworth at 10 Hz, per run, to
//! take the vibration out; never its magnitude.
//!
//! # The bias without a still span (m4-plan 6.3)
//!
//! With no still span ([`BiasSource::NoStillSpan`]) and a clip longer than
//! 20 s, the passes' corrections estimate the bias's part across the
//! body's up: in steady state the forward pass's correction cancels the
//! bias left (`k e ≈ −Δb`) and the backward pass's has the other sign, so
//! `Δb` is the least-squares solution of `Σ P_k Δb = Σ (k e)_bwd − Σ (k
//! e)_fwd` over the samples with a gain, `P_k = I − û ûᵀ` (the part of
//! the bias along the body's up never shows, and is left). The fusion is
//! then run once more with the bias refitted. The signs are the
//! direction **in time** each correction was stepped in, not the pass's:
//! each pass runs both ways from its anchor (the forward pass backward to
//! the clip's start, the backward pass forward to its end), and the
//! anchor's own sample, stepped both ways, cancels. Heading's bias stays
//! unobservable without a magnetometer.
//!
//! # Parameters
//!
//! [`fuse`] checks its [`FusionParams`] first ([`FusionParams::check`]):
//! a zero, negative or NaN time constant or tolerance would make every
//! orientation NaN, or the gain negative (unstable), with nothing to say
//! so. Each field's docs give its valid range.
//!
//! # Runs
//!
//! A long gap ([`crate::imu::LONG_GAP_S`]) starts a new run; the step
//! across it is the mean rate's guess, so on the far side the tilt is
//! re-levelled from gravity when the reading there is trusted, and the
//! heading across the gap is flagged as a guess in the report.
//!
//! [`Ypr`]: spherecut_sphere::orient::Ypr
//! [`step_rotation`]: crate::integrate::step_rotation

use std::cmp::Ordering;
use std::f64::consts::PI;
use std::ops::Range;

use glam::{DMat3, DQuat, DVec3};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::spline;

use crate::bias::{BiasEstimate, BiasSource};
use crate::imu::{ImuSample, ImuSeries};
use crate::integrate::step_rotation;
use crate::mount::Mount;

const DEG: f64 = PI / 180.0;

/// A sample whose weight is at least this may anchor a pass (its gravity
/// sets the initial tilt).
const ANCHOR_WEIGHT: f64 = 0.5;

/// A settled span (module docs, "Lockout and its recovery") lasts at
/// least this long, seconds.
pub const SETTLE_S: f64 = 1.5;

/// A settled span's readings are each within this of 1 g.
pub const SETTLE_MAG_G: f64 = 0.02;

/// A settled span's low-passed directions stay within this of its first
/// sample's, radians (2°).
pub const SETTLE_ANGLE: f64 = 2.0 * DEG;

/// The fusion's settings (m4-plan 6.1 and 6.2, D102).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FusionParams {
    /// The time a tilt error takes to fall to 1/e at full trust, seconds
    /// (`k₀ = 1/τ`). Finite and above 0.
    pub tau_s: f64,
    /// `w_mag` is 0 once `|a|` is this far from 1 g, g. Finite and above
    /// 0.
    pub mag_tol_g: f64,
    /// `w_rate` is 0 from this rate, rad/s. Above 0; infinity turns
    /// `w_rate` off.
    pub rate_limit: f64,
    /// `w_agree` starts to fall when the reading is this far from the
    /// predicted up, radians. Finite, 0 or more.
    pub agree_start: f64,
    /// `w_agree` is 0 from this angle, radians. At least `agree_start`;
    /// infinity turns `w_agree` off.
    pub agree_end: f64,
    /// The hold-off after freefall or a landing, seconds. Finite, 0 or
    /// more (0: none).
    pub holdoff_s: f64,
    /// A raw reading below this is freefall, g. Finite, 0 or more.
    pub freefall_g: f64,
    /// A raw reading above this is a landing (or a knock), g. Above
    /// `freefall_g`; infinity: never.
    pub landing_g: f64,
    /// The accelerometer's low-pass cut-off for its direction, Hz. Above
    /// 0; at or above the Nyquist rate (infinity included) it is off.
    pub lowpass_hz: f64,
    /// A clip with no still span and longer than this, seconds, gets one
    /// refit of its bias (m4-plan 6.3). 0 or more; infinity: never.
    pub refit_min_s: f64,
    /// Rig from body: "heading 0" is the rig's.
    pub mount: Mount,
}

impl Default for FusionParams {
    /// m4-plan 6.1 and 6.2's values, except `agree_end`: 15°, not 30°
    /// (the module docs: with 30°, the car turn leans 10°).
    fn default() -> FusionParams {
        FusionParams {
            tau_s: 2.0,
            mag_tol_g: 0.15,
            rate_limit: 6.0,
            agree_start: 10.0 * DEG,
            agree_end: 15.0 * DEG,
            holdoff_s: 0.25,
            freefall_g: 0.5,
            landing_g: 1.5,
            lowpass_hz: 10.0,
            refit_min_s: 20.0,
            mount: Mount::IDENTITY,
        }
    }
}

/// A [`FusionParams`] field outside its valid range (each field's docs).
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[error("fusion parameter `{field}` is {value}, which is not {valid}")]
pub struct ParamError {
    /// The field's name.
    pub field: &'static str,
    /// Its value.
    pub value: f64,
    /// What it must be, in words.
    pub valid: &'static str,
}

impl FusionParams {
    /// Whether every field is in its valid range (each field's docs); the
    /// first that isn't, when one isn't. NaN is in no range.
    pub fn check(&self) -> Result<(), ParamError> {
        let finite_positive = |x: f64| x.is_finite() && x > 0.0;
        let finite_nonneg = |x: f64| x.is_finite() && x >= 0.0;
        let rules = [
            (
                "tau_s",
                self.tau_s,
                finite_positive(self.tau_s),
                "finite and above 0",
            ),
            (
                "mag_tol_g",
                self.mag_tol_g,
                finite_positive(self.mag_tol_g),
                "finite and above 0",
            ),
            (
                "rate_limit",
                self.rate_limit,
                self.rate_limit > 0.0,
                "above 0",
            ),
            (
                "agree_start",
                self.agree_start,
                finite_nonneg(self.agree_start),
                "finite and 0 or more",
            ),
            (
                "agree_end",
                self.agree_end,
                self.agree_end >= self.agree_start,
                "at least agree_start",
            ),
            (
                "holdoff_s",
                self.holdoff_s,
                finite_nonneg(self.holdoff_s),
                "finite and 0 or more",
            ),
            (
                "freefall_g",
                self.freefall_g,
                finite_nonneg(self.freefall_g),
                "finite and 0 or more",
            ),
            (
                "landing_g",
                self.landing_g,
                self.landing_g > self.freefall_g,
                "above freefall_g",
            ),
            (
                "lowpass_hz",
                self.lowpass_hz,
                self.lowpass_hz > 0.0,
                "above 0",
            ),
            (
                "refit_min_s",
                self.refit_min_s,
                self.refit_min_s >= 0.0,
                "0 or more",
            ),
        ];
        match rules.into_iter().find(|r| !r.2) {
            Some((field, value, _, valid)) => Err(ParamError {
                field,
                value,
                valid,
            }),
            None => Ok(()),
        }
    }

    /// The defaults, with the camera's mounting.
    pub fn with_mount(mount: Mount) -> FusionParams {
        FusionParams {
            mount,
            ..FusionParams::default()
        }
    }
}

/// The bias refitted from the corrections (m4-plan 6.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Refit {
    /// The bias the first fusion used, rad/s (body).
    pub before: DVec3,
    /// The bias the result used, rad/s (body).
    pub after: DVec3,
}

/// What the fusion found, for the result to say.
#[derive(Debug, Clone, PartialEq)]
pub struct FusionReport {
    /// The share of samples whose weight was above 0 (gravity used).
    pub trusted_fraction: f64,
    /// The share of samples whose weight was 1 (to 1e-9).
    pub fully_trusted_fraction: f64,
    /// The share of samples in a hold-off.
    pub held_off_fraction: f64,
    /// Spans of samples reading below [`FusionParams::freefall_g`].
    pub freefall_spans: Vec<Range<usize>>,
    /// Spans of samples reading above [`FusionParams::landing_g`].
    pub high_g_spans: Vec<Range<usize>>,
    /// The first trusted sample (heading 0 there), or `None` when no
    /// sample could be trusted: the tilt then comes from the first sample's
    /// reading as it is, and nothing corrects it.
    pub anchor: Option<usize>,
    /// Long gaps crossed: the tilt after each is re-levelled from
    /// gravity when the reading there is trusted, and the heading across
    /// it is the mean rate's guess.
    pub long_gaps: usize,
    /// The samples where the final forward or backward pass re-levelled
    /// from gravity because its estimate was locked out (module docs,
    /// "Lockout and its recovery"), in order: after a spin past the gyro's
    /// range, say. Empty in the normal case.
    pub lockout_relevels: Vec<usize>,
    /// The bias subtracted from the gyro, rad/s (body).
    pub bias: DVec3,
    /// Where the bias came from.
    pub bias_source: BiasSource,
    /// The refit, when one was done.
    pub refit: Option<Refit>,
}

/// The fused orientation of every sample (m4-plan 6.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Fused {
    /// The samples' stamps, seconds.
    pub times: Vec<f64>,
    /// `R_wb` at each sample.
    pub world_from_body: Vec<DQuat>,
    /// The weight gravity had at each sample, 0 to 1 (the mean of the
    /// two passes'; they differ only in `w_agree`).
    pub trust: Vec<f64>,
    /// What was found.
    pub report: FusionReport,
}

impl Fused {
    /// `R_wb` at `t`, the shortest-path slerp between the samples either
    /// side (1 ms apart), held at the ends.
    pub fn at(&self, t: f64) -> DQuat {
        let i = self.times.partition_point(|&s| s <= t);
        if i == 0 {
            return self.world_from_body[0];
        }
        let k = i - 1;
        if k + 1 >= self.times.len() {
            return self.world_from_body[k];
        }
        let f = (t - self.times[k]) / (self.times[k + 1] - self.times[k]);
        slerp_short(self.world_from_body[k], self.world_from_body[k + 1], f)
    }

    /// `C = R_wb · M⁻¹`, world from rig, at each sample.
    pub fn world_from_rig(&self, mount: &Mount) -> Vec<DQuat> {
        self.world_from_body
            .iter()
            .map(|&q| mount.world_from_rig(q))
            .collect()
    }
}

/// The filter itself, or one of the controls the tests run where it must
/// fail (D32).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
enum Variant {
    /// As the module docs say.
    Plan,
    /// The three weights forced to 1 and no hold-off.
    WeightsOne,
    /// The error taken from the full attitude towards an orientation made
    /// of gravity and heading 0 (TRIAD with a fixed forward), so it drags
    /// the heading.
    FullAttitude,
    /// No re-level after a lockout.
    NoRecovery,
}

/// Fuses `series` (m4-plan 6.1 to 6.3): the gyro less `bias`, its tilt
/// pulled towards gravity where gravity is trusted, forward and backward.
/// With no still span (`bias` flagged) and a clip over
/// [`FusionParams::refit_min_s`], the bias is refitted once.
///
/// # Errors
///
/// When a parameter is outside its range ([`FusionParams::check`]).
pub fn fuse(
    series: &ImuSeries,
    bias: &BiasEstimate,
    params: &FusionParams,
) -> Result<Fused, ParamError> {
    params.check()?;
    Ok(fuse_variant(series, bias, params, Variant::Plan))
}

/// [`fuse`] or a control, `params` already checked.
fn fuse_variant(
    series: &ImuSeries,
    bias: &BiasEstimate,
    params: &FusionParams,
    variant: Variant,
) -> Fused {
    let samples = series.samples();
    let span = samples[samples.len() - 1].t - samples[0].t;
    let prep = Prepared::new(series, params, variant);
    let first = prep.fit(series, bias.bias, params, variant);
    let (fit, used, refit) = if bias.source == BiasSource::NoStillSpan && span > params.refit_min_s
    {
        let after = bias.bias + first.bias_step(&prep);
        let second = prep.fit(series, after, params, variant);
        (
            second,
            after,
            Some(Refit {
                before: bias.bias,
                after,
            }),
        )
    } else {
        (first, bias.bias, None)
    };

    let n = samples.len();
    let trust: Vec<f64> = (0..n)
        .map(|i| 0.5 * (fit.fwd.weight[i] + fit.bwd.weight[i]))
        .collect();
    let world_from_body: Vec<DQuat> = (0..n)
        .map(|i| combine(fit.fwd.orientation[i], fit.bwd.orientation[i]))
        .collect();
    let count = |f: &dyn Fn(f64) -> bool| trust.iter().filter(|&&w| f(w)).count() as f64 / n as f64;
    let report = FusionReport {
        trusted_fraction: count(&|w| w > 0.0),
        fully_trusted_fraction: count(&|w| w >= 1.0 - 1e-9),
        held_off_fraction: prep.held.iter().filter(|&&h| h).count() as f64 / n as f64,
        freefall_spans: spans(samples, |s| s.accel.length() < params.freefall_g),
        high_g_spans: spans(samples, |s| s.accel.length() > params.landing_g),
        anchor: prep.anchor,
        long_gaps: series.report().long_gaps,
        lockout_relevels: {
            let mut v: Vec<usize> = fit
                .fwd
                .relevels
                .iter()
                .chain(&fit.bwd.relevels)
                .copied()
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        },
        bias: used,
        bias_source: bias.source,
        refit,
    };
    Fused {
        times: samples.iter().map(|s| s.t).collect(),
        world_from_body,
        trust,
        report,
    }
}

/// The midpoint of two passes: the forward pass `f` tilted, by the
/// shortest rotation, onto the mean of the two passes' ups in the body.
fn combine(f: DQuat, b: DQuat) -> DQuat {
    let uf = f.inverse() * DVec3::Y;
    let ub = b.inverse() * DVec3::Y;
    let sum = uf + ub;
    if sum.length_squared() < 1e-12 {
        return f;
    }
    let u = sum.normalize();
    // R = R_f · Δ with Δ u = u_f, so that Rᵀ Y = Δᵀ u_f = u.
    (f * DQuat::from_rotation_arc(u, uf)).normalize()
}

/// What doesn't depend on the bias: the low-passed directions and the
/// weights that don't depend on the estimate.
#[derive(Debug)]
struct Prepared {
    /// The low-passed reading's direction, or zero where it has none.
    dir: Vec<DVec3>,
    /// `w_mag · w_rate`, 0 in a hold-off.
    base: Vec<f64>,
    /// Whether each sample is in a hold-off.
    held: Vec<bool>,
    /// Whether each sample is settled (module docs, "Lockout and its
    /// recovery").
    settled: Vec<bool>,
    /// The first and last samples that may anchor a pass.
    anchor: Option<usize>,
    last_anchor: Option<usize>,
    k0: f64,
}

impl Prepared {
    fn new(series: &ImuSeries, params: &FusionParams, variant: Variant) -> Prepared {
        let samples = series.samples();
        let n = samples.len();
        let mut lp: Vec<DVec3> = samples.iter().map(|s| s.accel).collect();
        for run in series.runs() {
            lowpass_zero_phase(
                &mut lp[run.clone()],
                &samples[run.clone()],
                params.lowpass_hz,
            );
        }
        let dir: Vec<DVec3> = lp
            .iter()
            .map(|a| a.try_normalize().unwrap_or(DVec3::ZERO))
            .collect();

        // The hold-off, in the clip's own time: from each freefall or
        // landing reading to holdoff_s after it.
        let mut held = vec![false; n];
        let mut until = f64::NEG_INFINITY;
        for (i, s) in samples.iter().enumerate() {
            let m = s.accel.length();
            if m < params.freefall_g || m > params.landing_g {
                until = s.t + params.holdoff_s;
            }
            held[i] = s.t <= until;
        }

        let base: Vec<f64> = samples
            .iter()
            .zip(&held)
            .zip(&dir)
            .map(|((s, &h), d)| {
                if *d == DVec3::ZERO {
                    return 0.0;
                }
                if variant == Variant::WeightsOne {
                    return 1.0;
                }
                if h {
                    return 0.0;
                }
                let w_mag =
                    (1.0 - (s.accel.length() - 1.0).abs() / params.mag_tol_g).clamp(0.0, 1.0);
                let w_rate = (1.0 - s.gyro.length() / params.rate_limit).clamp(0.0, 1.0);
                w_mag * w_rate
            })
            .collect();
        let anchor = base.iter().position(|&w| w >= ANCHOR_WEIGHT);
        let last_anchor = base.iter().rposition(|&w| w >= ANCHOR_WEIGHT);
        let settled = settled(series, &dir, &base);
        Prepared {
            dir,
            base,
            held,
            settled,
            anchor,
            last_anchor,
            k0: 1.0 / params.tau_s,
        }
    }

    /// The three passes of the module docs, with the gyro less `bias`.
    fn fit(&self, series: &ImuSeries, bias: DVec3, params: &FusionParams, variant: Variant) -> Fit {
        let samples = series.samples();
        let phi = steps(series, bias);
        let mount = &params.mount;
        let pass = |anchor: usize, start: DQuat| {
            propagate(self, series, &phi, anchor, start, params, variant)
        };
        let Some(first) = self.anchor else {
            // Nothing trusted: the first reading's tilt as it is, gyro alone.
            let start = heading_zero(level_from(DQuat::IDENTITY, samples[0].accel), mount);
            let p = pass(0, start);
            return Fit {
                fwd: p.clone(),
                bwd: p,
            };
        };
        let last = self.last_anchor.unwrap_or(first);
        let gravity = heading_zero(level_from(DQuat::IDENTITY, self.dir[first]), mount);
        let warm = pass(first, gravity);
        let bwd = pass(last, warm.orientation[last]);
        let fwd = pass(first, heading_zero(bwd.orientation[first], mount));
        Fit { fwd, bwd }
    }
}

/// Which samples are settled (module docs, "Lockout and its recovery"):
/// those in a span at least [`SETTLE_S`] long, within one run, whose
/// readings are each within [`SETTLE_MAG_G`] of 1 g with a base weight of
/// at least [`ANCHOR_WEIGHT`], and whose directions stay within
/// [`SETTLE_ANGLE`] of the span's first. Spans are taken greedily, each
/// starting where the last broke off.
fn settled(series: &ImuSeries, dir: &[DVec3], base: &[f64]) -> Vec<bool> {
    let samples = series.samples();
    let n = samples.len();
    let eligible = |i: usize| {
        base[i] >= ANCHOR_WEIGHT && (samples[i].accel.length() - 1.0).abs() <= SETTLE_MAG_G
    };
    let cos_max = SETTLE_ANGLE.cos();
    let mut out = vec![false; n];
    let mut i = 0;
    while i < n {
        if !eligible(i) {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i + 1;
        while j < n
            && eligible(j)
            && dir[j].dot(dir[start]) >= cos_max
            && !series.gap_after(j - 1).is_some_and(|g| g.long)
        {
            j += 1;
        }
        if samples[j - 1].t - samples[start].t >= SETTLE_S {
            out[start..j].fill(true);
        }
        i = j;
    }
    out
}

/// One fit: the forward and the backward pass.
#[derive(Debug)]
struct Fit {
    fwd: Pass,
    bwd: Pass,
}

impl Fit {
    /// The bias's change the corrections ask for (module docs, "The bias
    /// without a still span").
    fn bias_step(&self, prep: &Prepared) -> DVec3 {
        let mut a = DMat3::ZERO;
        let mut rhs = DVec3::ZERO;
        for pass in [&self.fwd, &self.bwd] {
            for (i, (q, c)) in pass.orientation.iter().zip(&pass.correction).enumerate() {
                // The sign is the step's direction in time: forward from
                // the anchor, backward before it; the anchor's own sample
                // is stepped both ways and cancels (module docs).
                let sign = match i.cmp(&pass.anchor) {
                    Ordering::Greater => -1.0,
                    Ordering::Less => 1.0,
                    Ordering::Equal => continue,
                };
                if pass.weight[i] <= 0.0 || prep.base[i] <= 0.0 {
                    continue;
                }
                let u = q.inverse() * DVec3::Y;
                a += DMat3::IDENTITY - outer(u, u);
                rhs += sign * *c;
            }
        }
        // A light ridge, so the direction along the body's up, which no
        // correction sees, stays where it was.
        let ridge = 1e-3 * (a.x_axis.x + a.y_axis.y + a.z_axis.z) / 3.0;
        if ridge <= 0.0 {
            return DVec3::ZERO;
        }
        let m = a + DMat3::from_diagonal(DVec3::splat(ridge));
        if m.determinant().abs() < 1e-300 {
            return DVec3::ZERO;
        }
        m.inverse() * rhs
    }
}

fn outer(a: DVec3, b: DVec3) -> DMat3 {
    DMat3::from_cols(a * b.x, a * b.y, a * b.z)
}

/// One pass of the filter.
#[derive(Debug, Clone)]
struct Pass {
    /// The sample it started from: stepped forward in time after it,
    /// backward before it.
    anchor: usize,
    orientation: Vec<DQuat>,
    /// The weight each sample's correction had (0 where none was applied).
    weight: Vec<f64>,
    /// The correction `k e` each sample gave, rad/s in the body.
    correction: Vec<DVec3>,
    /// The samples where it re-levelled after a lockout.
    relevels: Vec<usize>,
}

/// The gyro's step `φ_k` from sample k to k + 1, less `bias`, as
/// [`crate::integrate`] takes it (the mean rate alone across a gap).
fn steps(series: &ImuSeries, bias: DVec3) -> Vec<DVec3> {
    series
        .samples()
        .windows(2)
        .enumerate()
        .map(|(k, w)| {
            let dt = w[1].t - w[0].t;
            let (w0, w1) = (w[0].gyro - bias, w[1].gyro - bias);
            match series.gap_after(k) {
                None => step_rotation(w0, w1, dt),
                Some(_) => 0.5 * (w0 + w1) * dt,
            }
        })
        .collect()
}

/// Runs the filter from sample `anchor` at orientation `start`: forward
/// to the end, and backward (the time-reversed filter) to the start.
fn propagate(
    prep: &Prepared,
    series: &ImuSeries,
    phi: &[DVec3],
    anchor: usize,
    start: DQuat,
    params: &FusionParams,
    variant: Variant,
) -> Pass {
    let samples = series.samples();
    let n = samples.len();
    let mut orientation = vec![DQuat::IDENTITY; n];
    let mut weight = vec![0.0; n];
    let mut correction = vec![DVec3::ZERO; n];
    let mut relevels = Vec::new();
    orientation[anchor] = start;

    // Out of a lockout: at a settled sample whose reading the estimate
    // disagrees with past agree_end, re-level from it (module docs).
    let mut unlock = |r: DQuat, i: usize| -> DQuat {
        if variant == Variant::NoRecovery || !prep.settled[i] {
            return r;
        }
        if agree(prep.dir[i], r.inverse() * DVec3::Y, params) > 0.0 {
            return r;
        }
        relevels.push(i);
        level_from(r, prep.dir[i])
    };

    // The correction sample `i` gives the orientation `r`: the world
    // rotation's vector per second, the weight, and `k e` in the body.
    let correct = |r: DQuat, i: usize| -> (DVec3, f64, DVec3) {
        let d = prep.dir[i];
        let base = prep.base[i];
        if base <= 0.0 {
            return (DVec3::ZERO, 0.0, DVec3::ZERO);
        }
        let up = r.inverse() * DVec3::Y;
        let w = match variant {
            Variant::WeightsOne => 1.0,
            _ => base * agree(d, up, params),
        };
        if w <= 0.0 {
            return (DVec3::ZERO, 0.0, DVec3::ZERO);
        }
        let g = prep.k0 * w;
        let e_w = match variant {
            Variant::FullAttitude => {
                let target = heading_zero(level_from(r, d), &params.mount);
                spline::log(target * r.inverse())
            }
            _ => {
                // e_w = R (â × û) = (R â) × Y; horizontal by construction,
                // the projection a guard (module docs).
                let e_w = (r * d).cross(DVec3::Y);
                e_w - e_w.dot(DVec3::Y) * DVec3::Y
            }
        };
        (g * e_w, w, g * (r.inverse() * e_w))
    };

    // Re-level across a long gap from gravity, when it is trusted there.
    let relevel = |r: DQuat, i: usize| -> DQuat {
        if prep.base[i] >= ANCHOR_WEIGHT {
            level_from(r, prep.dir[i])
        } else {
            r
        }
    };

    for k in anchor..n.saturating_sub(1) {
        let dt = samples[k + 1].t - samples[k].t;
        orientation[k] = unlock(orientation[k], k);
        let (c, w, ke) = correct(orientation[k], k);
        weight[k] = w;
        correction[k] = ke;
        let mut r = (spline::exp(c * dt) * orientation[k] * spline::exp(phi[k])).normalize();
        if series.gap_after(k).is_some_and(|g| g.long) {
            r = relevel(r, k + 1);
        }
        orientation[k + 1] = r;
    }
    for k in (0..anchor).rev() {
        let dt = samples[k + 1].t - samples[k].t;
        if k + 1 != anchor {
            orientation[k + 1] = unlock(orientation[k + 1], k + 1);
        }
        let (c, w, ke) = correct(orientation[k + 1], k + 1);
        weight[k + 1] = w;
        correction[k + 1] = ke;
        let mut r = (spline::exp(c * dt) * orientation[k + 1] * spline::exp(-phi[k])).normalize();
        if series.gap_after(k).is_some_and(|g| g.long) {
            r = relevel(r, k);
        }
        orientation[k] = r;
    }
    // The two ends give no step on this pass's side, but have a weight:
    // what the trust and the report show.
    for i in [0, n - 1] {
        if i != anchor {
            orientation[i] = unlock(orientation[i], i);
        }
        weight[i] = correct(orientation[i], i).1;
    }
    relevels.sort_unstable();
    relevels.dedup();
    Pass {
        anchor,
        orientation,
        weight,
        correction,
        relevels,
    }
}

/// `w_agree` (m4-plan 6.2) for the reading's direction `d` and the
/// predicted up `up`, both unit vectors in the body.
fn agree(d: DVec3, up: DVec3, params: &FusionParams) -> f64 {
    let angle = d.cross(up).length().atan2(d.dot(up));
    let width = params.agree_end - params.agree_start;
    if width <= 0.0 {
        return if angle <= params.agree_start {
            1.0
        } else {
            0.0
        };
    }
    (1.0 - (angle - params.agree_start) / width).clamp(0.0, 1.0)
}

/// `r` tilted by the shortest world rotation (about a horizontal axis) so
/// that the body's `up` (a direction in the body) points up; `r` as it is
/// when `up` is zero or straight down from where it should be.
fn level_from(r: DQuat, up: DVec3) -> DQuat {
    let Some(up) = up.try_normalize() else {
        return r;
    };
    let m = r * up;
    if m.dot(DVec3::Y) < -1.0 + 1e-12 {
        // Upside down exactly: any horizontal axis will do; X.
        return (DQuat::from_rotation_x(PI) * r).normalize();
    }
    (DQuat::from_rotation_arc(m, DVec3::Y) * r).normalize()
}

/// `r_wb` turned about the world's vertical so that the rig's heading is 0
/// (sphere's [`Ypr`] yaw; looking straight up or down, its yaw is the one
/// it gives then).
fn heading_zero(r_wb: DQuat, mount: &Mount) -> DQuat {
    let c = mount.world_from_rig(r_wb);
    let yaw = Ypr::from_quat(c).yaw;
    // Ypr's q = R_y(−yaw) · …; undo the yaw on the left.
    mount.world_from_body(DQuat::from_rotation_y(yaw) * c)
}

/// The shortest-path slerp from `a` to `b`.
fn slerp_short(a: DQuat, b: DQuat, f: f64) -> DQuat {
    let b = if a.dot(b) < 0.0 { -b } else { b };
    (a * spline::exp(spline::log(a.inverse() * b) * f)).normalize()
}

/// The index ranges of the samples where `pred` holds.
fn spans(samples: &[ImuSample], pred: impl Fn(&ImuSample) -> bool) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, s) in samples.iter().enumerate() {
        match (pred(s), start) {
            (true, None) => start = Some(i),
            (false, Some(s0)) => {
                out.push(s0..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s0) = start {
        out.push(s0..samples.len());
    }
    out
}

/// A second-order Butterworth low-pass at `cutoff_hz`, run forward and
/// backward (zero phase) over `values`, sampled at `samples`' stamps (the
/// median step sets the rate). Each direction starts in the steady state
/// of its first value, so the ends don't ring. Left as it is when the
/// cut-off is at or above the Nyquist rate, or there are fewer than 3
/// samples.
fn lowpass_zero_phase(values: &mut [DVec3], samples: &[ImuSample], cutoff_hz: f64) {
    let n = values.len();
    if n < 3 || cutoff_hz.is_nan() || cutoff_hz <= 0.0 {
        return;
    }
    let mut dts: Vec<f64> = samples.windows(2).map(|w| w[1].t - w[0].t).collect();
    let mid = dts.len() / 2;
    let (_, dt, _) = dts.select_nth_unstable_by(mid, f64::total_cmp);
    let fs = 1.0 / *dt;
    if cutoff_hz >= 0.5 * fs {
        return;
    }
    let bq = Biquad::butterworth(cutoff_hz, fs);
    bq.run(values.iter_mut());
    bq.run(values.iter_mut().rev());
}

/// A biquad's coefficients (transposed direct form II).
#[derive(Debug, Clone, Copy)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

impl Biquad {
    /// The second-order Butterworth low-pass by the bilinear transform,
    /// its cut-off prewarped (unity gain at DC).
    fn butterworth(cutoff_hz: f64, fs: f64) -> Biquad {
        let k = (PI * cutoff_hz / fs).tan();
        let s2 = std::f64::consts::SQRT_2;
        let norm = 1.0 / (1.0 + s2 * k + k * k);
        let b0 = k * k * norm;
        Biquad {
            b0,
            b1: 2.0 * b0,
            b2: b0,
            a1: 2.0 * (k * k - 1.0) * norm,
            a2: (1.0 - s2 * k + k * k) * norm,
        }
    }

    /// Filters in place, in the iterator's order, from the steady state of
    /// its first value.
    fn run<'a>(&self, mut it: impl Iterator<Item = &'a mut DVec3>) {
        let Some(first) = it.next() else {
            return;
        };
        let x0 = *first;
        let mut z2 = (self.b2 - self.a2) * x0;
        let mut z1 = (self.b1 - self.a1) * x0 + z2;
        let mut step = |x: DVec3| {
            let y = self.b0 * x + z1;
            z1 = self.b1 * x - self.a1 * y + z2;
            z2 = self.b2 * x - self.a2 * y;
            y
        };
        *first = step(x0);
        for v in it {
            *v = step(*v);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use proptest::prelude::*;
    use spherecut_testkit::control::{at_most, must_fail};

    use super::*;
    use crate::bias::estimate_bias;
    use crate::integrate::integrate_from;
    use crate::synth::{self, BIAS_ONLY_BIAS, ImuConfig, STILL_BIAS, Trajectory};

    /// D107's X5 permutation, which belongs to the camera crate; here only
    /// as a test case, so the cases run through a mounting that is not the
    /// identity.
    fn x5_mount() -> Mount {
        Mount::from_rig_axes(DVec3::Z, DVec3::NEG_X).unwrap()
    }

    /// The angle between two directions, radians.
    fn between(a: DVec3, b: DVec3) -> f64 {
        a.cross(b).length().atan2(a.dot(b))
    }

    fn series_of(traj: &Trajectory, config: &ImuConfig) -> ImuSeries {
        ImuSeries::new(synth::generate(traj, config)).unwrap()
    }

    /// A case's IMU as the X5 reads it (noise, jitter, ranges, mounting),
    /// with `gyro_bias`.
    fn x5_config(gyro_bias: DVec3) -> ImuConfig {
        ImuConfig {
            gyro_bias,
            mount: x5_mount(),
            ..ImuConfig::x5(17)
        }
    }

    /// The tilt error at each sample, degrees: the angle between the fused
    /// and the true world up in the body (m4-plan 6.4).
    fn tilt_errors(traj: &Trajectory, fused: &Fused) -> Vec<(f64, f64)> {
        let mount = x5_mount();
        fused
            .times
            .iter()
            .zip(&fused.world_from_body)
            .map(|(&t, q)| {
                let truth = traj.world_from_body(t, &mount).inverse() * DVec3::Y;
                (t, between(q.inverse() * DVec3::Y, truth) / DEG)
            })
            .collect()
    }

    /// A case fused as [`fuse`] does (or as a control), its bias from its
    /// still spans: the fusion and its tilt errors. As [`fuse`] does, it
    /// re-levels after no lockout.
    fn run(traj: &Trajectory, gyro_bias: DVec3, variant: Variant) -> (Fused, Vec<(f64, f64)>) {
        let series = series_of(traj, &x5_config(gyro_bias));
        let bias = estimate_bias(&series);
        let params = FusionParams::with_mount(x5_mount());
        let fused = fuse_variant(&series, &bias, &params, variant);
        // No 6.4 case locks the filter out.
        if variant == Variant::Plan {
            assert_eq!(fused.report.lockout_relevels, Vec::<usize>::new());
        }
        let errors = tilt_errors(traj, &fused);
        (fused, errors)
    }

    /// The largest error at the times `when` picks.
    fn worst(errors: &[(f64, f64)], when: impl Fn(f64) -> bool) -> f64 {
        errors
            .iter()
            .filter(|(t, _)| when(*t))
            .map(|&(_, e)| e)
            .fold(0.0, f64::max)
    }

    /// The cases run their full 60 s (m4-plan 6.4); in a debug build each
    /// takes well under a second.
    const SECONDS: f64 = synth::DEFAULT_DURATION_S;

    /// Still, with the X5's noise and the case's bias (0.13, −0.02, 0.06)
    /// °/s: 0.2° after 2 s (measured 0.007°).
    #[test]
    fn still_holds_within_0_2_deg() {
        let (fused, e) = run(&Trajectory::still(SECONDS), STILL_BIAS, Variant::Plan);
        let after = worst(&e, |t| t >= 2.0);
        assert_eq!(at_most(after, 0.2).passes(), Some(true), "{after}°");
        assert_eq!(fused.report.refit, None);
        assert_eq!(fused.report.trusted_fraction, 1.0);
        assert_eq!(fused.report.anchor, Some(0));
    }

    /// Walking, with the X5's own bias (0.13 °/s, m4-plan 3.1): no still
    /// span, so the bias is refitted: 1° (measured 0.51°; its 0.05 g of
    /// sideways sway at 0.5 Hz is most of it).
    #[test]
    fn walk_holds_within_1_deg() {
        let (fused, e) = run(&Trajectory::walk(SECONDS), STILL_BIAS, Variant::Plan);
        let all = worst(&e, |_| true);
        assert_eq!(at_most(all, 1.0).passes(), Some(true), "{all}°");
        assert!(fused.report.refit.is_some());
        assert_eq!(fused.report.bias_source, BiasSource::NoStillSpan);
        // The bob never reaches the hold-off's thresholds.
        assert_eq!(fused.report.held_off_fraction, 0.0);
    }

    /// Whether `t` is inside a flip `len` long, from 2 s into every 5 s.
    fn in_flip(t: f64, len: f64) -> bool {
        (2.0..2.0 + len).contains(&t.rem_euclid(5.0))
    }

    /// Front flips: 1° outside the flips, 3° within (measured 0.008°).
    #[test]
    fn front_flip_holds_within_1_and_3_deg() {
        let (_, e) = run(&Trajectory::front_flip(SECONDS), STILL_BIAS, Variant::Plan);
        let outside = worst(&e, |t| !in_flip(t, 1.0));
        let within = worst(&e, |t| in_flip(t, 1.0));
        assert_eq!(at_most(outside, 1.0).passes(), Some(true), "{outside}°");
        assert_eq!(at_most(within, 3.0).passes(), Some(true), "{within}°");
    }

    /// Barrel rolls: as the front flip (measured 0.008°).
    #[test]
    fn barrel_roll_holds_within_1_and_3_deg() {
        let (_, e) = run(&Trajectory::barrel_roll(SECONDS), STILL_BIAS, Variant::Plan);
        let outside = worst(&e, |t| !in_flip(t, 0.8));
        let within = worst(&e, |t| in_flip(t, 0.8));
        assert_eq!(at_most(outside, 1.0).passes(), Some(true), "{outside}°");
        assert_eq!(at_most(within, 3.0).passes(), Some(true), "{within}°");
    }

    /// Over the head and back, slowly: 1° (measured 0.03°).
    #[test]
    fn over_the_head_holds_within_1_deg() {
        let (_, e) = run(
            &Trajectory::over_the_head(SECONDS),
            STILL_BIAS,
            Variant::Plan,
        );
        let all = worst(&e, |_| true);
        assert_eq!(at_most(all, 1.0).passes(), Some(true), "{all}°");
    }

    /// Tosses: 0.6 s of freefall spinning at 3 rev/s, 4 g catches: 2°
    /// through and after (measured 0.02°). Each toss shows in the report
    /// as a freefall span and a high-g span, and holds the gain off.
    #[test]
    fn toss_holds_within_2_deg() {
        let (fused, e) = run(&Trajectory::toss(SECONDS), STILL_BIAS, Variant::Plan);
        let all = worst(&e, |_| true);
        assert_eq!(at_most(all, 2.0).passes(), Some(true), "{all}°");
        let r = &fused.report;
        assert_eq!(r.freefall_spans.len(), 12, "{:?}", r.freefall_spans);
        assert!(r.high_g_spans.len() >= 12, "{:?}", r.high_g_spans);
        assert!(r.held_off_fraction > 0.1, "{}", r.held_off_fraction);
        // No weight anywhere in flight.
        for span in &r.freefall_spans {
            assert!(fused.trust[span.clone()].iter().all(|&w| w == 0.0));
        }
    }

    /// The merry-go-round: 2 g centripetal at 1 rev/s for 10 s: 2°
    /// (measured 0.12°).
    #[test]
    fn merry_go_round_holds_within_2_deg() {
        let traj = Trajectory::merry_go_round(SECONDS);
        let (_, e) = run(&traj, STILL_BIAS, Variant::Plan);
        let all = worst(&e, |_| true);
        assert_eq!(at_most(all, 2.0).passes(), Some(true), "{all}°");
    }

    /// The car turn: 0.4 g sideways for 8 s, level: 2° (measured 0.35°;
    /// 10.2° with m4-plan 6.2's `w_agree` ending at 30°, the module docs).
    #[test]
    fn car_turn_holds_within_2_deg() {
        let (_, e) = run(&Trajectory::car_turn(SECONDS), STILL_BIAS, Variant::Plan);
        let all = worst(&e, |_| true);
        assert_eq!(at_most(all, 2.0).passes(), Some(true), "{all}°");
        let plan = FusionParams {
            agree_end: 30.0 * DEG,
            ..FusionParams::with_mount(x5_mount())
        };
        let traj = Trajectory::car_turn(SECONDS);
        let series = series_of(&traj, &x5_config(STILL_BIAS));
        let fused = fuse(&series, &estimate_bias(&series), &plan).unwrap();
        let leaned = worst(&tilt_errors(&traj, &fused), |_| true);
        let off = must_fail("w_agree ending at 30°", at_most(leaned, 2.0));
        assert!(off > 5.0, "{off}°");
    }

    /// Bias only: 0.5 °/s on each axis and never still: 1° after 10 s
    /// (measured 0.19°), the bias refitted towards the truth across the
    /// body's up (the X5's body −X is the rig's up, which no correction
    /// sees).
    #[test]
    fn bias_only_holds_within_1_deg_after_10_s() {
        let (fused, e) = run(
            &Trajectory::bias_only(SECONDS),
            BIAS_ONLY_BIAS,
            Variant::Plan,
        );
        let after = worst(&e, |t| t >= 10.0);
        assert_eq!(at_most(after, 1.0).passes(), Some(true), "{after}°");
        let refit = fused.report.refit.unwrap();
        assert_eq!(refit.before, DVec3::ZERO);
        let seen = |v: DVec3| DVec3::new(0.0, v.y, v.z);
        let miss = (seen(refit.after) - seen(BIAS_ONLY_BIAS)).length();
        assert!(miss < 0.1 * DEG, "{} °/s", refit.after / DEG);
        assert_eq!(fused.report.bias, refit.after);
    }

    /// The refit is what keeps the bias-only case level: without it
    /// (`refit_min_s` past the clip) the same clip leans more.
    #[test]
    fn the_refit_helps_without_a_still_span() {
        let traj = Trajectory::bias_only(30.0);
        let series = series_of(&traj, &x5_config(BIAS_ONLY_BIAS));
        let bias = estimate_bias(&series);
        let params = FusionParams::with_mount(x5_mount());
        let with = fuse(&series, &bias, &params).unwrap();
        let without = fuse(
            &series,
            &bias,
            &FusionParams {
                refit_min_s: 100.0,
                ..params
            },
        )
        .unwrap();
        assert!(with.report.refit.is_some() && without.report.refit.is_none());
        let w = worst(&tilt_errors(&traj, &with), |t| t >= 10.0);
        let wo = worst(&tilt_errors(&traj, &without), |t| t >= 10.0);
        assert!(wo > 1.5 * w, "with {w}°, without {wo}°");
        // A clip of 20 s or less gets none.
        let short = Trajectory::bias_only(19.0);
        let s = series_of(&short, &x5_config(BIAS_ONLY_BIAS));
        assert!(
            fuse(&s, &estimate_bias(&s), &params)
                .unwrap()
                .report
                .refit
                .is_none()
        );
    }

    /// Controls (m4-plan 6.4): the adaptive weights forced to 1 (and no
    /// hold-off) fail the toss and the car turn.
    ///
    /// The merry-go-round is no control: forced to 1 it leans only 1.2°,
    /// under its 2° bound, because its centripetal pull turns with the
    /// camera at 1 rev/s, so in the world it pulls the tilt a different way
    /// every 0.1 s and averages out over each turn.
    #[test]
    fn weights_forced_to_one_fail_toss_and_car_turn() {
        for (traj, min) in [
            (Trajectory::toss(SECONDS), 2.3),
            (Trajectory::car_turn(SECONDS), 10.0),
        ] {
            let (_, e) = run(&traj, STILL_BIAS, Variant::WeightsOne);
            let off = must_fail(
                &format!("weights forced to 1 on {}", traj.name()),
                at_most(worst(&e, |_| true), 2.0),
            );
            assert!(off > min, "{}: {off}°", traj.name());
        }
        let (_, e) = run(
            &Trajectory::merry_go_round(SECONDS),
            STILL_BIAS,
            Variant::WeightsOne,
        );
        let mgr = worst(&e, |_| true);
        assert!((0.5..2.0).contains(&mgr), "{mgr}°");
    }

    /// The angle `q` turns about the world's vertical, in (−π, π]: the
    /// twist of its swing–twist decomposition about Y.
    fn twist_about_y(q: DQuat) -> f64 {
        spline::wrap(2.0 * q.y.atan2(q.w))
    }

    /// A front flip, its heading panned by `pan` over the first 1.5 s
    /// (before the first flip), so that the heading the clip starts with
    /// (0, the anchor's) is not the one it flips at.
    fn panned_flip(pan: f64) -> Trajectory {
        let flip = Trajectory::front_flip(SECONDS);
        Trajectory::from_fn("panned front flip", SECONDS, move |t| {
            let u = (t / 1.5).clamp(0.0, 1.0);
            let heading = pan * 0.5 * (1.0 - (PI * u).cos());
            (
                DQuat::from_rotation_y(heading) * flip.orientation(t),
                DVec3::ZERO,
            )
        })
    }

    /// The largest turn about the vertical between the fused orientation
    /// and the gyro's alone (the same bias, from the same start), degrees.
    fn heading_drag(traj: &Trajectory, variant: Variant) -> f64 {
        let series = series_of(traj, &x5_config(STILL_BIAS));
        let bias = estimate_bias(&series);
        let fused = fuse_variant(
            &series,
            &bias,
            &FusionParams::with_mount(x5_mount()),
            variant,
        );
        let gyro = integrate_from(&series, fused.report.bias, fused.world_from_body[0]);
        fused
            .world_from_body
            .iter()
            .zip(gyro.orientations())
            .map(|(f, g)| twist_about_y(*f * g.inverse()).abs() / DEG)
            .fold(0.0, f64::max)
    }

    /// Tilt-only correction never changes heading (m4-plan 6.1, D102):
    /// through 12 front flips with the X5's noise and bias, after no pan
    /// and after a 40° pan, the fused orientation differs from the gyro's
    /// alone by a tilt, its turn about the vertical under 0.01° (measured
    /// 1e-5°: the corrections are each about a horizontal axis, and only
    /// their product's second order turns it). Control: the error taken
    /// from the full attitude, towards gravity and a fixed heading 0
    /// (TRIAD), drags the panned clip's heading back.
    #[test]
    fn tilt_only_never_turns_the_heading() {
        let bound = |d: f64| at_most(d, 0.01);
        for pan in [0.0, 40.0 * DEG] {
            let d = heading_drag(&panned_flip(pan), Variant::Plan);
            assert_eq!(bound(d).passes(), Some(true), "pan {}°: {d}°", pan / DEG);
        }
        let off = must_fail(
            "the full attitude corrected (TRIAD with heading 0)",
            bound(heading_drag(
                &panned_flip(40.0 * DEG),
                Variant::FullAttitude,
            )),
        );
        assert!(off > 10.0, "{off}°");
    }

    /// The backward pass is the time-reversed filter: from a start 5° off,
    /// still and level, it pulls the tilt in as the forward pass does,
    /// to 1/e in τ = 2 s either way.
    #[test]
    fn both_directions_pull_towards_gravity() {
        let traj = Trajectory::still(6.0);
        let series = series_of(&traj, &ImuConfig::ideal());
        let params = FusionParams::default();
        let prep = Prepared::new(&series, &params, Variant::Plan);
        let phi = steps(&series, DVec3::ZERO);
        let off = DQuat::from_rotation_z(5.0 * DEG);
        let err = |q: DQuat| between(q.inverse() * DVec3::Y, DVec3::Y) / DEG;
        let fwd = propagate(&prep, &series, &phi, 0, off, &params, Variant::Plan);
        let bwd = propagate(&prep, &series, &phi, 6000, off, &params, Variant::Plan);
        let want = 5.0 * (-1.0f64).exp();
        for got in [err(fwd.orientation[2000]), err(bwd.orientation[4000])] {
            assert!((got - want).abs() < 0.01, "{got}° against {want}°");
        }
        assert!((err(fwd.orientation[2000]) - err(bwd.orientation[4000])).abs() < 1e-9);
    }

    /// A level 90° turn with clean gravity: the fused heading turns 90°,
    /// not 45° (the two passes' heading references never meet in the
    /// average), and the orientation matches the truth.
    #[test]
    fn a_level_turn_keeps_its_whole_angle() {
        let traj = Trajectory::from_fn("level turn", 6.0, |t| {
            let u = ((t - 1.0) / 2.0).clamp(0.0, 1.0);
            let s = u * u * (3.0 - 2.0 * u);
            (DQuat::from_rotation_y(-90.0 * DEG * s), DVec3::ZERO)
        });
        let config = ImuConfig {
            mount: x5_mount(),
            ..ImuConfig::x5(5)
        };
        let series = series_of(&traj, &config);
        let fused = fuse(
            &series,
            &estimate_bias(&series),
            &FusionParams::with_mount(x5_mount()),
        )
        .unwrap();
        let c = fused.world_from_rig(&x5_mount());
        let (first, last) = (c[0], c[c.len() - 1]);
        let turned = Ypr::from_quat(last).yaw - Ypr::from_quat(first).yaw;
        assert!(
            (turned - 90.0 * DEG).abs() < 0.01 * DEG,
            "{}°",
            turned / DEG
        );
        assert!(Ypr::from_quat(first).yaw.abs() < 1e-9);
    }

    /// Heading 0 is the rig's: the first trusted sample's rig faces −Z,
    /// whatever the mounting, and its tilt is gravity's.
    #[test]
    fn heading_zero_is_the_rigs() {
        let tilted = DQuat::from_rotation_y(1.0)
            * DQuat::from_rotation_x(0.3)
            * DQuat::from_rotation_z(-0.2);
        let traj = Trajectory::from_fn("tilted", 1.0, move |_| (tilted, DVec3::ZERO));
        let mount = x5_mount();
        let config = ImuConfig {
            mount,
            ..ImuConfig::ideal()
        };
        let series = series_of(&traj, &config);
        let fused = fuse(
            &series,
            &estimate_bias(&series),
            &FusionParams::with_mount(mount),
        )
        .unwrap();
        let c = mount.world_from_rig(fused.world_from_body[0]);
        let ypr = Ypr::from_quat(c);
        let truth = Ypr::from_quat(tilted);
        assert!(ypr.yaw.abs() < 1e-12, "{}", ypr.yaw);
        assert!((ypr.pitch - truth.pitch).abs() < 1e-9 && (ypr.roll - truth.roll).abs() < 1e-9);
    }

    /// The low-pass: unity at DC, half power at 10 Hz each way (a quarter
    /// through both), 50 Hz vibration down by 25×, and no lag.
    #[test]
    fn the_lowpass_is_a_zero_phase_butterworth() {
        let fs = 1000.0;
        let n = 4000;
        let samples: Vec<ImuSample> = (0..n)
            .map(|k| ImuSample {
                t: k as f64 / fs,
                gyro: DVec3::ZERO,
                accel: DVec3::ZERO,
            })
            .collect();
        let gain = |hz: f64, phase: f64| {
            let mut v: Vec<DVec3> = samples
                .iter()
                .map(|s| DVec3::new((TAU * hz * s.t + phase).sin(), 1.0, 0.0))
                .collect();
            lowpass_zero_phase(&mut v, &samples, 10.0);
            // Away from the ends: the amplitude, and the value where the
            // input peaks.
            let mid = &v[1000..3000];
            let amp = mid.iter().map(|x| x.x.abs()).fold(0.0, f64::max);
            (amp, mid.iter().all(|x| (x.y - 1.0).abs() < 1e-12), v)
        };
        let (dc, flat, _) = gain(0.0, 0.0);
        assert!(flat && dc == 0.0);
        let (at10, _, _) = gain(10.0, 0.0);
        assert!((at10 - 0.5).abs() < 0.01, "{at10}");
        let (at50, _, _) = gain(50.0, 0.0);
        assert!(at50 < 0.04, "{at50}");
        // Zero phase: a 2 Hz sine comes out in phase (its zero crossing at
        // sample 2000 stays there).
        let (_, _, v) = gain(2.0, 0.0);
        assert!(v[2000].x.abs() < 1e-4, "{}", v[2000].x);
    }

    /// A long gap starts a run: the tilt after it is re-levelled from
    /// gravity although the gyro across it said otherwise, and the report
    /// counts it.
    #[test]
    fn a_long_gap_is_relevelled_from_gravity() {
        // Still and level, but the gyro reads a turn about the rig's X on
        // either side of a 200 ms gap, so its mean rate tilts 11.5°.
        let mut samples = synth::generate(&Trajectory::still(4.0), &ImuConfig::ideal());
        for s in samples.iter_mut() {
            if s.t > 2.0 {
                s.t += 0.2;
            }
        }
        let at = samples.iter().position(|s| s.t > 2.0).unwrap();
        samples[at - 1].gyro = DVec3::X;
        samples[at].gyro = DVec3::X;
        let series = ImuSeries::new(samples).unwrap();
        let fused = fuse(&series, &estimate_bias(&series), &FusionParams::default()).unwrap();
        assert_eq!(fused.report.long_gaps, 1);
        for q in &fused.world_from_body[at..] {
            let e = between(q.inverse() * DVec3::Y, DVec3::Y) / DEG;
            assert!(e < 0.1, "{e}°");
        }
    }

    /// Freefall throughout: no sample can be trusted, nothing panics, the
    /// gyro alone carries the orientation, and the report says so.
    #[test]
    fn nothing_trusted_is_reported() {
        let traj = Trajectory::from_fn("falling", 1.0, |t| {
            (DQuat::from_rotation_x(t), DVec3::NEG_Y)
        });
        let series = series_of(&traj, &ImuConfig::ideal());
        let fused = fuse(&series, &estimate_bias(&series), &FusionParams::default()).unwrap();
        assert_eq!(fused.report.anchor, None);
        assert_eq!(fused.report.trusted_fraction, 0.0);
        assert_eq!(fused.report.freefall_spans, vec![0..series.len()]);
        let gyro = integrate_from(&series, DVec3::ZERO, fused.world_from_body[0]);
        for (f, g) in fused.world_from_body.iter().zip(gyro.orientations()) {
            assert!(f.angle_between(*g) < 1e-12);
        }
    }

    /// One sample, or two, fuse without panicking.
    #[test]
    fn tiny_series() {
        for n in 1..4 {
            let s: Vec<ImuSample> = (0..n)
                .map(|k| ImuSample {
                    t: k as f64 * 1e-3,
                    gyro: DVec3::ZERO,
                    accel: DVec3::X,
                })
                .collect();
            let series = ImuSeries::new(s).unwrap();
            let fused = fuse(&series, &estimate_bias(&series), &FusionParams::default()).unwrap();
            assert_eq!(fused.world_from_body.len(), n);
            let up = fused.world_from_body[0].inverse() * DVec3::Y;
            assert!((up - DVec3::X).length() < 1e-12, "{up}");
        }
    }

    /// The lookup meets the samples and slerps between them.
    #[test]
    fn at_meets_the_samples() {
        let traj = Trajectory::walk(1.0);
        let series = series_of(&traj, &ImuConfig::ideal());
        let fused = fuse(&series, &estimate_bias(&series), &FusionParams::default()).unwrap();
        for (t, q) in fused.times.iter().zip(&fused.world_from_body).step_by(37) {
            assert!(fused.at(*t).angle_between(*q) < 1e-12);
        }
        let (a, b) = (fused.world_from_body[10], fused.world_from_body[11]);
        let mid = fused.at(0.5 * (fused.times[10] + fused.times[11]));
        assert!((mid.angle_between(a) - mid.angle_between(b)).abs() < 1e-9);
        assert_eq!(fused.at(-1.0), fused.world_from_body[0]);
        assert_eq!(fused.at(9.0), *fused.world_from_body.last().unwrap());
    }

    /// The lockout (module docs, "Lockout and its recovery"): still, one
    /// 360° spin about the rig's X so fast that the X5's 2000 °/s range
    /// clips it, then still. The clipped gyro leaves the estimate 47° to
    /// 149° off, past `agree_end`, so `w_agree` refuses the clean gravity
    /// that follows; re-levelling on settled gravity brings it back: 1°
    /// from 2 s after the spin (measured under 0.25°). Control: without
    /// the re-level the error stays (over 15°, measured 47° to 149°).
    #[test]
    fn a_clipped_spin_is_recovered_from() {
        let params = FusionParams::with_mount(x5_mount());
        for secs in [0.2, 0.15, 0.12] {
            let traj = clipped_spin(secs);
            let series = series_of(&traj, &x5_config(DVec3::ZERO));
            let bias = estimate_bias(&series);
            let after = |variant| {
                let fused = fuse_variant(&series, &bias, &params, variant);
                let e = worst(&tilt_errors(&traj, &fused), |t| t >= 22.0 + secs);
                (fused, e)
            };
            let (fused, e) = after(Variant::Plan);
            assert_eq!(at_most(e, 1.0).passes(), Some(true), "{secs} s: {e}°");
            assert!(!fused.report.lockout_relevels.is_empty());
            let (_, locked) = after(Variant::NoRecovery);
            let off = must_fail("no re-level after a lockout", at_most(locked, 1.0));
            assert!(off > 15.0, "{secs} s: {off}°");
        }
    }

    /// The other way into a lockout: 10 s still, 30 s whose readings can't
    /// be trusted (1.2 g, lifted), 5 s still, with 1 °/s of bias on each
    /// axis left uncorrected. Over the unreadable span the gyro drifts
    /// past `agree_end`; the still spans either side re-level each pass.
    /// What is left from 40.5 s is the uncorrected bias's own lag, `bτ` =
    /// √2 °/s × 2 s = 2.8° across the body's up, not halved here because
    /// the backward pass starts 5 s from the end with the warm-up's lag:
    /// 3° (measured 2.6°). Control: without the re-level the last 5 s stay
    /// off (over 15°).
    #[test]
    fn a_drift_past_agree_end_is_recovered_from() {
        let traj = Trajectory::from_fn("lifted for 30 s", 45.0, |t| {
            let lift = if (10.0..40.0).contains(&t) { 0.2 } else { 0.0 };
            (DQuat::IDENTITY, lift * DVec3::Y)
        });
        let series = series_of(&traj, &x5_config(DVec3::splat(DEG)));
        let bias = BiasEstimate {
            bias: DVec3::ZERO,
            still_spans: Vec::new(),
            source: BiasSource::StillSpans { samples: 0 },
        };
        let params = FusionParams::with_mount(x5_mount());
        let after = |variant| {
            let fused = fuse_variant(&series, &bias, &params, variant);
            worst(&tilt_errors(&traj, &fused), |t| t >= 40.5)
        };
        let e = after(Variant::Plan);
        assert_eq!(at_most(e, 3.0).passes(), Some(true), "{e}°");
        let off = must_fail(
            "no re-level after a lockout",
            at_most(after(Variant::NoRecovery), 3.0),
        );
        assert!(off > 15.0, "{off}°");
    }

    /// The car turn's lean by its sideways acceleration (the module docs'
    /// table), pinned so that a later tuning can't make it worse unseen:
    /// m4-plan 6.4's 2° holds only from about 0.35 g. None of these
    /// re-levels (a sustained acceleration never reads as settled
    /// gravity past `agree_end`).
    #[test]
    fn car_turn_leans_by_lateral_g() {
        let params = FusionParams::with_mount(x5_mount());
        for (side, pinned) in [
            (0.1, 5.03),
            (0.15, 7.34),
            (0.2, 9.40),
            (0.25, 11.01),
            (0.3, 8.08),
            (0.35, 0.84),
            (0.4, 0.55),
            (0.5, 0.15),
        ] {
            let traj = turn_at(side, 20.0);
            let series = series_of(&traj, &x5_config(STILL_BIAS));
            let fused = fuse(&series, &estimate_bias(&series), &params).unwrap();
            let lean = worst(&tilt_errors(&traj, &fused), |_| true);
            assert_eq!(
                at_most(lean, pinned + 0.05).passes(),
                Some(true),
                "{side} g: {lean}° against {pinned}°"
            );
            assert!(fused.report.lockout_relevels.is_empty(), "{side} g");
        }
    }

    /// The refit's signs follow the direction in time (module docs): with
    /// gravity part trusted before the anchor (0.1 g up for 15 s, `w_mag`
    /// 1/3, so the anchor is at 14.8 s), the forward pass's corrections
    /// before it were stepped backward in time. The bias across the body's
    /// up within 0.15 °/s of the truth (measured 0.12; 0.24 with the
    /// passes' signs).
    #[test]
    fn the_refit_signs_follow_time() {
        let traj = bias_only_lifted();
        let series = series_of(&traj, &x5_config(BIAS_ONLY_BIAS));
        let params = FusionParams::with_mount(x5_mount());
        let fused = fuse(&series, &estimate_bias(&series), &params).unwrap();
        assert!(fused.report.anchor.is_some_and(|a| fused.times[a] > 14.0));
        let refit = fused.report.refit.unwrap();
        let seen = |v: DVec3| DVec3::new(0.0, v.y, v.z);
        let miss = (seen(refit.after) - seen(BIAS_ONLY_BIAS)).length() / DEG;
        assert_eq!(at_most(miss, 0.15).passes(), Some(true), "{miss} °/s");
    }

    /// The hold-off (m4-plan 6.2): after one 2 g reading in a still clip,
    /// the trust is exactly 0 for 0.25 s and back to 1 after it. Control:
    /// with no hold-off the next sample is trusted.
    #[test]
    fn a_landing_holds_the_gain_off_for_a_quarter_second() {
        let mut samples = synth::generate(&Trajectory::still(5.0), &ImuConfig::ideal());
        let at = samples.iter().position(|s| s.t >= 2.0).unwrap();
        samples[at].accel = DVec3::new(0.0, 2.0, 0.0);
        let series = ImuSeries::new(samples).unwrap();
        let bias = estimate_bias(&series);
        let held_for = |params: &FusionParams| {
            let fused = fuse(&series, &bias, params).unwrap();
            let t0 = fused.times[at];
            let within = (at..series.len()).take_while(|&i| fused.times[i] - t0 <= 0.25);
            let zero = within.clone().all(|i| fused.trust[i] == 0.0);
            let next = within.last().unwrap() + 1;
            (zero, fused.trust[next])
        };
        let (zero, then) = held_for(&FusionParams::default());
        assert!(zero);
        assert_eq!(then, 1.0);
        must_fail(
            "no hold-off",
            held_for(&FusionParams {
                holdoff_s: 0.0,
                ..FusionParams::default()
            })
            .0,
        );
    }

    /// `w_mag` and `w_rate` (m4-plan 6.2) at known readings: the base
    /// weight is their product, 0 past either limit, and the freefall and
    /// landing thresholds hold the sample off.
    #[test]
    fn the_magnitude_and_rate_weights() {
        let params = FusionParams::default();
        let base = |mag: f64, rate: f64| {
            let samples: Vec<ImuSample> = (0..3)
                .map(|k| ImuSample {
                    t: k as f64 * 1e-3,
                    gyro: DVec3::new(0.0, rate, 0.0),
                    accel: DVec3::new(0.0, mag, 0.0),
                })
                .collect();
            let series = ImuSeries::new(samples).unwrap();
            Prepared::new(&series, &params, Variant::Plan).base[1]
        };
        for (mag, rate, want) in [
            (1.0, 0.0, 1.0),
            (1.075, 0.0, 0.5),
            (0.925, 0.0, 0.5),
            (1.0, 3.0, 0.5),
            (1.075, 3.0, 0.25),
            (1.0, -4.5, 0.25),
            (1.15, 0.0, 0.0),
            (1.2, 0.0, 0.0),
            (1.0, 6.0, 0.0),
            (1.0, 9.0, 0.0),
            (0.4, 0.0, 0.0),
            (1.6, 0.0, 0.0),
        ] {
            let got = base(mag, rate);
            assert!((got - want).abs() < 1e-9, "|a| {mag}, |ω| {rate}: {got}");
        }
    }

    /// [`FusionParams::check`]: each field out of its range is refused
    /// by name, before anything is fused; infinity, where a field's docs
    /// allow it, is not.
    #[test]
    fn bad_params_are_refused() {
        let series = series_of(&Trajectory::still(2.0), &ImuConfig::ideal());
        let bias = estimate_bias(&series);
        let d = FusionParams::default();
        assert_eq!(d.check(), Ok(()));
        for (field, p) in [
            ("tau_s", FusionParams { tau_s: 0.0, ..d }),
            ("tau_s", FusionParams { tau_s: -1.0, ..d }),
            (
                "tau_s",
                FusionParams {
                    tau_s: f64::NAN,
                    ..d
                },
            ),
            (
                "tau_s",
                FusionParams {
                    tau_s: f64::INFINITY,
                    ..d
                },
            ),
            (
                "mag_tol_g",
                FusionParams {
                    mag_tol_g: 0.0,
                    ..d
                },
            ),
            (
                "mag_tol_g",
                FusionParams {
                    mag_tol_g: f64::NAN,
                    ..d
                },
            ),
            (
                "rate_limit",
                FusionParams {
                    rate_limit: 0.0,
                    ..d
                },
            ),
            (
                "rate_limit",
                FusionParams {
                    rate_limit: f64::NAN,
                    ..d
                },
            ),
            (
                "agree_start",
                FusionParams {
                    agree_start: -0.1,
                    ..d
                },
            ),
            (
                "agree_start",
                FusionParams {
                    agree_start: f64::NAN,
                    ..d
                },
            ),
            (
                "agree_end",
                FusionParams {
                    agree_end: 5.0 * DEG,
                    ..d
                },
            ),
            (
                "agree_end",
                FusionParams {
                    agree_end: f64::NAN,
                    ..d
                },
            ),
            (
                "holdoff_s",
                FusionParams {
                    holdoff_s: -0.1,
                    ..d
                },
            ),
            (
                "holdoff_s",
                FusionParams {
                    holdoff_s: f64::INFINITY,
                    ..d
                },
            ),
            (
                "freefall_g",
                FusionParams {
                    freefall_g: f64::NAN,
                    ..d
                },
            ),
            (
                "landing_g",
                FusionParams {
                    landing_g: 0.5,
                    ..d
                },
            ),
            (
                "landing_g",
                FusionParams {
                    landing_g: f64::NAN,
                    ..d
                },
            ),
            (
                "lowpass_hz",
                FusionParams {
                    lowpass_hz: 0.0,
                    ..d
                },
            ),
            (
                "lowpass_hz",
                FusionParams {
                    lowpass_hz: f64::NAN,
                    ..d
                },
            ),
            (
                "refit_min_s",
                FusionParams {
                    refit_min_s: -1.0,
                    ..d
                },
            ),
            (
                "refit_min_s",
                FusionParams {
                    refit_min_s: f64::NAN,
                    ..d
                },
            ),
        ] {
            let e = fuse(&series, &bias, &p).unwrap_err();
            assert_eq!(e.field, field, "{e}");
        }
        for p in [
            FusionParams {
                rate_limit: f64::INFINITY,
                ..d
            },
            FusionParams {
                agree_end: f64::INFINITY,
                ..d
            },
            FusionParams {
                landing_g: f64::INFINITY,
                ..d
            },
            FusionParams {
                lowpass_hz: f64::INFINITY,
                ..d
            },
            FusionParams {
                refit_min_s: f64::INFINITY,
                ..d
            },
        ] {
            let fused = fuse(&series, &bias, &p).unwrap();
            assert!(fused.world_from_body.iter().all(|q| q.is_finite()));
        }
    }

    /// A level car turn as 6.4's, at `side` g sideways: 15 m/s, eased in
    /// over 1 s from 2 s (smoothstep), held 8 s, eased out over 1 s.
    fn turn_at(side: f64, duration: f64) -> Trajectory {
        let speed = 15.0;
        let rate = side * synth::STANDARD_GRAVITY / speed;
        let (start, ramp, hold) = (2.0, 1.0, 8.0);
        let down = start + ramp + hold;
        let ease = |u: f64| u * u * (3.0 - 2.0 * u);
        let ease_int = |u: f64| u * u * u - 0.5 * u * u * u * u;
        Trajectory::from_fn("turn", duration, move |t| {
            let (psi, d1) = if t < start {
                (0.0, 0.0)
            } else if t < start + ramp {
                let u = (t - start) / ramp;
                (rate * ramp * ease_int(u), rate * ease(u))
            } else if t < down {
                (rate * (0.5 * ramp + (t - start - ramp)), rate)
            } else {
                let u = ((t - down) / ramp).clamp(0.0, 1.0);
                (
                    rate * (0.5 * ramp + hold + ramp * (u - ease_int(u))),
                    rate * (1.0 - ease(u)),
                )
            };
            let c = DQuat::from_rotation_y(psi);
            (
                c,
                (speed * d1 / synth::STANDARD_GRAVITY) * (c * DVec3::NEG_X),
            )
        })
    }

    /// Still, then one 360° turn about the rig's X taking `secs` at 20 s
    /// (smoothstep, so its peak rate is 1.5 × 360° / `secs`), then still.
    fn clipped_spin(secs: f64) -> Trajectory {
        Trajectory::from_fn("clipped spin", 40.0, move |t| {
            let u = ((t - 20.0) / secs).clamp(0.0, 1.0);
            (
                DQuat::from_rotation_x(TAU * u * u * (3.0 - 2.0 * u)),
                DVec3::ZERO,
            )
        })
    }

    /// The bias-only case with 0.1 g of upward acceleration for its first
    /// 15 s, so gravity is half trusted there (`w_mag` 1/3), under the
    /// anchor's ½.
    fn bias_only_lifted() -> Trajectory {
        let traj = Trajectory::bias_only(SECONDS);
        Trajectory::from_fn("bias only, lifted", SECONDS, move |t| {
            let lift = if t < 15.0 { 0.1 } else { 0.0 };
            (traj.orientation(t), lift * DVec3::Y)
        })
    }

    /// Any parameters [`FusionParams::check`] passes, the defaults among
    /// them, from a gain of 100/s to 1/100 s.
    fn valid_params() -> impl Strategy<Value = FusionParams> {
        let d = FusionParams::default();
        prop_oneof![
            Just(d),
            (
                (0.01..100.0f64, 0.001..2.0f64, 0.01..100.0f64),
                (0.0..PI, 0.0..PI, 0.0..2.0f64),
                (0.0..1.0f64, 0.01..5.0f64, 0.1..1000.0f64, 0.0..100.0f64),
            )
                .prop_map(
                    move |(
                        (tau_s, mag_tol_g, rate_limit),
                        (agree_start, width, holdoff_s),
                        (freefall_g, above, lowpass_hz, refit_min_s),
                    )| {
                        FusionParams {
                            tau_s,
                            mag_tol_g,
                            rate_limit,
                            agree_start,
                            agree_end: agree_start + width,
                            holdoff_s,
                            freefall_g,
                            landing_g: freefall_g + above,
                            lowpass_hz,
                            refit_min_s,
                            mount: d.mount,
                        }
                    }
                ),
        ]
    }

    proptest! {
        /// e_w is horizontal for any orientation and reading, so m4-plan
        /// 6.1's projection onto the horizontal plane changes nothing.
        #[test]
        fn the_error_is_horizontal_without_projecting(
            axis in (-1.0..1.0f64, -1.0..1.0f64, -1.0..1.0f64),
            angle in 0.0..TAU,
            a in (-2.0..2.0f64, -2.0..2.0f64, -2.0..2.0f64),
        ) {
            let axis = DVec3::new(axis.0, axis.1, axis.2);
            let a = DVec3::new(a.0, a.1, a.2);
            prop_assume!(axis.length() > 1e-3 && a.length() > 1e-3);
            let r = DQuat::from_axis_angle(axis.normalize(), angle);
            let up = r.inverse() * DVec3::Y;
            let e_w = r * a.normalize().cross(up);
            prop_assert!(e_w.dot(DVec3::Y).abs() <= 1e-15, "{}", e_w.dot(DVec3::Y));
        }

        /// Any rates and readings, freefall and gaps included, and any
        /// valid parameters: every fused orientation is a finite unit
        /// quaternion and every weight in [0, 1].
        #[test]
        fn fused_is_always_a_rotation(
            steps in prop::collection::vec(
                (
                    (-20.0..20.0f64, -20.0..20.0f64, -20.0..20.0f64),
                    (-3.0..3.0f64, -3.0..3.0f64, -3.0..3.0f64),
                    0.0005..0.08f64,
                ),
                1..200,
            ),
            params in valid_params(),
        ) {
            let mut t = 0.0;
            let samples: Vec<ImuSample> = steps
                .iter()
                .map(|&(w, a, dt)| {
                    t += dt;
                    ImuSample {
                        t,
                        gyro: DVec3::new(w.0, w.1, w.2),
                        accel: DVec3::new(a.0, a.1, a.2),
                    }
                })
                .collect();
            let series = ImuSeries::new(samples).unwrap();
            let fused = fuse(&series, &estimate_bias(&series), &params).unwrap();
            prop_assert_eq!(fused.world_from_body.len(), series.len());
            for q in &fused.world_from_body {
                prop_assert!(q.is_finite() && (q.length() - 1.0).abs() <= 1e-12);
            }
            for &w in &fused.trust {
                prop_assert!((0.0..=1.0).contains(&w));
            }
        }
    }
}
