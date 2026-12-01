//! A synthetic IMU: what a known trajectory would make the camera read
//! (m4-plan 6.4).
//!
//! A [`Trajectory`] is the camera's orientation `C(t)` (world from rig)
//! and its linear acceleration (world, in g) as functions of time.
//! [`generate`] samples it as the X5 would: at 1 kHz, optionally with the
//! X5's stamp jitter (1000 to 1028 µs, whole µs), its measured noise
//! (m4-plan 3.1), a chosen bias, its ranges' clipping, and through a
//! [`Mount`]:
//!
//! ```text
//! ω_b = M⁻¹ ω_r,  ω_r = (Cᵀ dC/dt)ᵛ
//! a_b = R_wbᵀ (lin_acc + Y)    (R_wb = C · M, in g)
//! ```
//!
//! The rate is the exact derivative of the orientation, taken numerically
//! so any trajectory works: `ω_r = f'(0)` for `f(h) = log(C(t)⁻¹ C(t +
//! h))`, by the fourth-order central difference with `h` = 0.25 ms. Its
//! truncation error is `h⁴ f⁽⁵⁾/30` and its rounding about 1e-16 / h, both
//! far under 1e-9 rad/s on the cases here, whose motions are built from
//! degree-9 smoothsteps (rates continuous to their third derivative) and
//! sinusoids.
//!
//! The cases of m4-plan 6.4's table are named constructors, 60 s each by
//! default ([`DEFAULT_DURATION_S`]), each taking its duration so tests can
//! use shorter ones (their events start within the first few seconds).
//! The noise and jitter come from a small seeded generator of our own
//! (SplitMix64, Box–Muller), so a seed always gives the same samples.

use std::f64::consts::{PI, TAU};
use std::fmt;
use std::sync::Arc;

use glam::{DQuat, DVec3};
use spherecut_sphere::spline;

use crate::imu::ImuSample;
use crate::mount::Mount;

const DEG: f64 = PI / 180.0;

/// Standard gravity, m/s², for the cases built from metres and seconds.
pub const STANDARD_GRAVITY: f64 = 9.806_65;

/// The cases' length unless told otherwise, seconds (m4-plan 6.4).
pub const DEFAULT_DURATION_S: f64 = 60.0;

/// The X5's gyro noise, rad/s per axis (0.075 °/s, m4-plan 3.1).
pub const X5_GYRO_NOISE: f64 = 0.075 * DEG;

/// The X5's accelerometer noise, g per axis (m4-plan 3.1).
pub const X5_ACCEL_NOISE: f64 = 0.002;

/// The X5's gyro range, rad/s (2000 °/s, field 65).
pub const X5_GYRO_RANGE: f64 = 2000.0 * DEG;

/// The X5's accelerometer range, g (field 65).
pub const X5_ACCEL_RANGE: f64 = 32.0;

/// The X5's step spread: 1000 to 1028 µs (m4-plan 5).
pub const X5_JITTER_US: u64 = 28;

/// The still case's bias, rad/s in the body: (0.13, −0.02, 0.06) °/s
/// (m4-plan 6.4).
pub const STILL_BIAS: DVec3 = DVec3::new(0.13 * DEG, -0.02 * DEG, 0.06 * DEG);

/// The bias-only case's bias, rad/s in the body: 0.5 °/s on each axis
/// (m4-plan 6.4 says "0.5 °/s"; per axis is the harder reading).
pub const BIAS_ONLY_BIAS: DVec3 = DVec3::new(0.5 * DEG, -0.5 * DEG, 0.5 * DEG);

type PoseFn = dyn Fn(f64) -> (DQuat, DVec3) + Send + Sync;

/// A camera's motion: at time `t` (seconds), its orientation `C(t)`
/// (world from rig) and linear acceleration in g (world frame, gravity
/// not included).
#[derive(Clone)]
pub struct Trajectory {
    name: &'static str,
    duration: f64,
    pose: Arc<PoseFn>,
}

impl fmt::Debug for Trajectory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Trajectory")
            .field("name", &self.name)
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

/// The longest trajectory, seconds: an hour, 3.6 million samples at
/// 1 kHz (about 200 MB). The generator is for tests; a longer, infinite or
/// NaN duration is a bug, and is refused before anything is allocated.
pub const MAX_DURATION_S: f64 = 3600.0;

/// The step of the rate's central difference, seconds.
const DIFF_H: f64 = 2.5e-4;

impl Trajectory {
    /// Any motion: `pose(t)` gives `C(t)` and the linear acceleration in g.
    /// `C` must be smooth (its rate is differentiated numerically).
    ///
    /// # Panics
    ///
    /// If `duration` is not in `0..=`[`MAX_DURATION_S`] (NaN and infinity
    /// included).
    pub fn from_fn(
        name: &'static str,
        duration: f64,
        pose: impl Fn(f64) -> (DQuat, DVec3) + Send + Sync + 'static,
    ) -> Trajectory {
        assert!(
            (0.0..=MAX_DURATION_S).contains(&duration),
            "trajectory {name:?}: duration {duration} s is not in 0 to {MAX_DURATION_S} s"
        );
        Trajectory {
            name,
            duration,
            pose: Arc::new(pose),
        }
    }

    /// The case's name.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Its length, seconds.
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// `C(t)`, world from rig.
    pub fn orientation(&self, t: f64) -> DQuat {
        (self.pose)(t).0
    }

    /// The linear acceleration in g, world frame.
    pub fn lin_acc(&self, t: f64) -> DVec3 {
        (self.pose)(t).1
    }

    /// `R_wb(t) = C(t) · M`.
    pub fn world_from_body(&self, t: f64, mount: &Mount) -> DQuat {
        mount.world_from_body(self.orientation(t))
    }

    /// The rig's rate `ω_r = (Cᵀ dC/dt)ᵛ`, rad/s in the rig frame, by the
    /// fourth-order central difference of `log(C(t)⁻¹ C(t + h))`.
    pub fn rate(&self, t: f64) -> DVec3 {
        let inv = self.orientation(t).inverse();
        let f = |h: f64| spline::log(inv * self.orientation(t + h));
        let h = DIFF_H;
        (8.0 * (f(h) - f(-h)) - (f(2.0 * h) - f(-2.0 * h))) / (12.0 * h)
    }

    /// The specific force the rig feels, g in the rig frame: `Cᵀ (lin_acc
    /// + Y)`.
    pub fn specific_force(&self, t: f64) -> DVec3 {
        let (c, a) = (self.pose)(t);
        c.inverse() * (a + DVec3::Y)
    }

    /// Still, level, heading 0 (m4-plan 6.4's "still"; its bias is
    /// [`STILL_BIAS`]).
    pub fn still(duration: f64) -> Trajectory {
        Trajectory::from_fn("still", duration, |_| (DQuat::IDENTITY, DVec3::ZERO))
    }

    /// Handheld walking: the camera sways ±15° in pitch and roll (and ±5°
    /// in yaw) at 0.5 to 0.8 Hz, its heading wanders ±17° over 20 s, and
    /// it bobs ±0.3 g at 1 Hz with ±0.05 g of side to side.
    pub fn walk(duration: f64) -> Trajectory {
        Trajectory::from_fn("walk", duration, |t| {
            let heading = 0.3 * (TAU * t / 20.0).sin();
            let sway = DVec3::new(
                15.0 * DEG * (TAU * 0.8 * t).sin(),
                5.0 * DEG * (TAU * 0.3 * t + 1.0).sin(),
                15.0 * DEG * (TAU * 0.5 * t + 0.5).sin(),
            );
            let c = DQuat::from_rotation_y(heading) * spline::exp(sway);
            let a = DVec3::new(
                0.05 * (TAU * 0.5 * t).sin(),
                0.3 * (TAU * t).sin(),
                0.05 * (TAU * 0.5 * t).cos(),
            );
            (c, a)
        })
    }

    /// A front flip every 5 s: 360° about the rig's X, forward going down
    /// first, in 1 s from 2 s into each 5 s (still between).
    pub fn front_flip(duration: f64) -> Trajectory {
        Trajectory::from_fn("front flip", duration, |t| {
            let u = cycle_phase(t, 5.0, 2.0, 1.0);
            (DQuat::from_rotation_x(-TAU * smoothstep9(u)), DVec3::ZERO)
        })
    }

    /// A barrel roll every 5 s: 360° about −Z (forward), right side going
    /// down first, in 0.8 s from 2 s into each 5 s.
    pub fn barrel_roll(duration: f64) -> Trajectory {
        Trajectory::from_fn("barrel roll", duration, |t| {
            let u = cycle_phase(t, 5.0, 2.0, 0.8);
            (
                DQuat::from_axis_angle(DVec3::NEG_Z, TAU * smoothstep9(u)),
                DVec3::ZERO,
            )
        })
    }

    /// Over the head, slowly: pitch up through +90° to 180° (upside down,
    /// facing back) in 10 s and back down in 10 s, again and again.
    pub fn over_the_head(duration: f64) -> Trajectory {
        Trajectory::from_fn("over the head", duration, |t| {
            let pitch = PI * 0.5 * (1.0 - (TAU * t / 20.0).cos());
            (DQuat::from_rotation_x(pitch), DVec3::ZERO)
        })
    }

    /// A toss every 5 s: thrown up from 1.0 s (0.2 s, up to 4 g) while it
    /// spins up to 3 rev/s about a tilted world axis, 0.6 s of freefall (0
    /// g) spinning, caught (0.2 s, up to 4 g) while it spins down, so it
    /// has turned 2.4 rev; turned back by 0.4 rev from 2.5 s to 4 s, so it
    /// is level again for the next.
    pub fn toss(duration: f64) -> Trajectory {
        let axis = DVec3::new(0.8, 0.2, 0.55).normalize();
        let spin = 3.0 * TAU;
        Trajectory::from_fn("toss", duration, move |t| {
            let s = t.rem_euclid(5.0);
            let ramp = 0.2;
            let (angle, lift) = if s < 1.0 {
                (0.0, 0.0)
            } else if s < 1.2 {
                let u = (s - 1.0) / ramp;
                (spin * ramp * smoothstep9_integral(u), bump(u))
            } else if s < 1.8 {
                (spin * (0.5 * ramp + (s - 1.2)), -1.0)
            } else if s < 2.0 {
                let u = (s - 1.8) / ramp;
                let a = spin * (0.5 * ramp + 0.6 + ramp * (u - smoothstep9_integral(u)));
                (a, bump(u))
            } else {
                let total = spin * (ramp + 0.6);
                let back = 0.4 * TAU * smoothstep9((s - 2.5) / 1.5);
                (total - back, 0.0)
            };
            (DQuat::from_axis_angle(axis, angle), DVec3::Y * lift)
        })
    }

    /// A merry-go-round: level, 0.5 m from a vertical axis on the rig's
    /// left, spun up over 2 s from 2 s to 1 rev/s (2.01 g centripetal),
    /// held for 10 s, and spun down over 2 s; still after.
    pub fn merry_go_round(duration: f64) -> Trajectory {
        let r = 0.5;
        let profile = RateProfile {
            start: 2.0,
            ramp: 2.0,
            hold: 10.0,
            rate: TAU,
        };
        Trajectory::from_fn("merry-go-round", duration, move |t| {
            let (psi, d1, d2) = profile.at(t);
            let (s, c) = psi.sin_cos();
            // The rig at R_y(ψ) · (r, 0, 0) from the axis.
            let acc = r * (d2 * DVec3::new(-s, 0.0, -c) + d1 * d1 * DVec3::new(-c, 0.0, s));
            (DQuat::from_rotation_y(psi), acc / STANDARD_GRAVITY)
        })
    }

    /// A car turning left: level, facing along the road at 15 m/s, the
    /// turn eased in over 1 s from 2 s, held at 0.4 g sideways for 8 s,
    /// eased out over 1 s (135° of heading in all); straight after.
    pub fn car_turn(duration: f64) -> Trajectory {
        let speed = 15.0;
        let profile = RateProfile {
            start: 2.0,
            ramp: 1.0,
            hold: 8.0,
            rate: 0.4 * STANDARD_GRAVITY / speed,
        };
        Trajectory::from_fn("car turn", duration, move |t| {
            let (psi, d1, _) = profile.at(t);
            let c = DQuat::from_rotation_y(psi);
            // Towards the turn's centre, the rig's −X; constant speed.
            let acc = (speed * d1 / STANDARD_GRAVITY) * (c * DVec3::NEG_X);
            (c, acc)
        })
    }

    /// Never still (its bias is [`BIAS_ONLY_BIAS`]): the heading turns at
    /// 5 °/s while the pitch sways ±10° at 0.1 Hz, so the rate never falls
    /// under 5 °/s.
    pub fn bias_only(duration: f64) -> Trajectory {
        Trajectory::from_fn("bias only", duration, |t| {
            let heading = 5.0 * DEG * t;
            let pitch = 10.0 * DEG * (TAU * 0.1 * t).sin();
            (
                DQuat::from_rotation_y(heading) * DQuat::from_rotation_x(pitch),
                DVec3::ZERO,
            )
        })
    }

    /// m4-plan 6.4's cases in its table's order, each `duration` long.
    pub fn cases(duration: f64) -> Vec<Trajectory> {
        vec![
            Trajectory::still(duration),
            Trajectory::walk(duration),
            Trajectory::front_flip(duration),
            Trajectory::barrel_roll(duration),
            Trajectory::over_the_head(duration),
            Trajectory::toss(duration),
            Trajectory::merry_go_round(duration),
            Trajectory::car_turn(duration),
            Trajectory::bias_only(duration),
        ]
    }
}

/// The degree-9 smoothstep, 0 below 0 and 1 above 1, its derivative
/// `630 u⁴ (1 − u)⁴` continuous to its third derivative.
fn smoothstep9(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u.powi(5) * (126.0 + u * (-420.0 + u * (540.0 + u * (-315.0 + u * 70.0))))
}

/// The derivative of [`smoothstep9`].
fn smoothstep9_slope(u: f64) -> f64 {
    if !(0.0..=1.0).contains(&u) {
        return 0.0;
    }
    630.0 * (u * (1.0 - u)).powi(4)
}

/// `∫₀ᵘ smoothstep9`, for `u` in [0, 1]; ½ at 1.
fn smoothstep9_integral(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u.powi(6) * (21.0 + u * (-60.0 + u * (67.5 + u * (-35.0 + u * 7.0))))
}

/// A raised-cosine pulse to 3 g over `u` in [0, 1]: its mean, 1.5 g over
/// 0.2 s, is the 0.3 g·s a toss's 0.6 s of flight starts and ends with.
fn bump(u: f64) -> f64 {
    1.5 * (1.0 - (TAU * u).cos())
}

/// Where `t` is in an event of length `len` that starts `start` into
/// every `period`: 0 before it, 1 after.
fn cycle_phase(t: f64, period: f64, start: f64, len: f64) -> f64 {
    ((t.rem_euclid(period) - start) / len).clamp(0.0, 1.0)
}

/// A turn about the vertical: eased in over `ramp` from `start` to
/// `rate`, held for `hold`, eased out over `ramp`.
#[derive(Debug, Clone, Copy)]
struct RateProfile {
    start: f64,
    ramp: f64,
    hold: f64,
    rate: f64,
}

impl RateProfile {
    /// The angle, its rate and its acceleration at `t`.
    fn at(&self, t: f64) -> (f64, f64, f64) {
        let Self {
            start,
            ramp,
            hold,
            rate,
        } = *self;
        let down = start + ramp + hold;
        if t < start + ramp {
            let u = (t - start) / ramp;
            (
                rate * ramp * smoothstep9_integral(u),
                rate * smoothstep9(u),
                rate * smoothstep9_slope(u) / ramp,
            )
        } else if t < down {
            (rate * (0.5 * ramp + (t - start - ramp)), rate, 0.0)
        } else {
            let u = (t - down) / ramp;
            // Clamped, so the angle holds once the turn is over.
            let uc = u.clamp(0.0, 1.0);
            (
                rate * (0.5 * ramp + hold + ramp * (uc - smoothstep9_integral(uc))),
                rate * (1.0 - smoothstep9(u)),
                -rate * smoothstep9_slope(u) / ramp,
            )
        }
    }
}

/// How the synthetic IMU reads (m4-plan 6.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImuConfig {
    /// The nominal step, µs (1000: 1 kHz).
    pub step_us: u64,
    /// Each step is `step_us` plus a uniform whole number of µs from 0 to
    /// this ([`X5_JITTER_US`] for the X5's 1000 to 1028).
    pub jitter_us: u64,
    /// Gyro noise, rad/s per axis (Gaussian, σ).
    pub gyro_noise: f64,
    /// Accelerometer noise, g per axis (Gaussian, σ).
    pub accel_noise: f64,
    /// Added to every rate, rad/s in the body frame.
    pub gyro_bias: DVec3,
    /// Each rate axis is clipped to ± this, rad/s.
    pub gyro_range: f64,
    /// Each accelerometer axis is clipped to ± this, g.
    pub accel_range: f64,
    /// Rig from body.
    pub mount: Mount,
    /// The seed of the jitter and the noise.
    pub seed: u64,
}

impl ImuConfig {
    /// Exact readings: 1 kHz on the dot, no noise, no bias, no clipping,
    /// the body's axes the rig's.
    pub fn ideal() -> ImuConfig {
        ImuConfig {
            step_us: 1000,
            jitter_us: 0,
            gyro_noise: 0.0,
            accel_noise: 0.0,
            gyro_bias: DVec3::ZERO,
            gyro_range: f64::INFINITY,
            accel_range: f64::INFINITY,
            mount: Mount::IDENTITY,
            seed: 0,
        }
    }

    /// As the X5 reads (m4-plan 3.1): 1 kHz with its jitter, its noise and
    /// its ranges, no bias (each case sets its own) and the identity mount
    /// (D107's lives in the camera crate).
    pub fn x5(seed: u64) -> ImuConfig {
        ImuConfig {
            jitter_us: X5_JITTER_US,
            gyro_noise: X5_GYRO_NOISE,
            accel_noise: X5_ACCEL_NOISE,
            gyro_range: X5_GYRO_RANGE,
            accel_range: X5_ACCEL_RANGE,
            seed,
            ..ImuConfig::ideal()
        }
    }
}

impl Default for ImuConfig {
    fn default() -> ImuConfig {
        ImuConfig::ideal()
    }
}

/// The samples the IMU reads over `trajectory`, from 0 to its duration,
/// stamped in whole µs.
pub fn generate(trajectory: &Trajectory, config: &ImuConfig) -> Vec<ImuSample> {
    let end_us = (trajectory.duration() * 1e6).round().max(0.0) as u64;
    let mut stamps = Rng::new(config.seed ^ 0x5354_414d_5053_0001);
    let mut noise = Rng::new(config.seed ^ 0x4e4f_4953_4521_0002);
    let mount = &config.mount;
    // The hint is capped so that a tiny step cannot ask for it all at once.
    let hint = (end_us / config.step_us.max(1) + 1).min(1 << 22);
    let mut samples = Vec::with_capacity(hint as usize);
    let mut us = 0u64;
    while us <= end_us {
        let t = us as f64 * 1e-6;
        let gyro = mount.rig_to_body(trajectory.rate(t))
            + config.gyro_bias
            + noise.gaussian3() * config.gyro_noise;
        let accel = mount.rig_to_body(trajectory.specific_force(t))
            + noise.gaussian3() * config.accel_noise;
        samples.push(ImuSample {
            t,
            gyro: clip(gyro, config.gyro_range),
            accel: clip(accel, config.accel_range),
        });
        let jitter = if config.jitter_us == 0 {
            0
        } else {
            stamps.next_u64() % (config.jitter_us + 1)
        };
        us += config.step_us.max(1) + jitter;
    }
    samples
}

fn clip(v: DVec3, range: f64) -> DVec3 {
    v.clamp(DVec3::splat(-range), DVec3::splat(range))
}

/// SplitMix64 (Steele, Lea and Flood 2014), with Box–Muller normals: small,
/// seeded, and the same on every machine.
#[derive(Debug, Clone)]
struct Rng {
    state: u64,
    spare: Option<f64>,
}

impl Rng {
    fn new(seed: u64) -> Rng {
        Rng {
            state: seed,
            spare: None,
        }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in (0, 1]: the top 53 bits, plus one.
    fn uniform(&mut self) -> f64 {
        ((self.next_u64() >> 11) + 1) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    fn gaussian(&mut self) -> f64 {
        if let Some(z) = self.spare.take() {
            return z;
        }
        let r = (-2.0 * self.uniform().ln()).sqrt();
        let (s, c) = (TAU * self.uniform()).sin_cos();
        self.spare = Some(r * s);
        r * c
    }

    fn gaussian3(&mut self) -> DVec3 {
        DVec3::new(self.gaussian(), self.gaussian(), self.gaussian())
    }
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::{at_most, must_fail};

    use super::*;
    use crate::imu::ImuSeries;
    use crate::integrate::integrate_from;

    fn angle(a: DQuat, b: DQuat) -> f64 {
        spline::log(a.inverse() * b).length()
    }

    /// D107's X5 permutation, which belongs to the camera crate; here only
    /// as a test case.
    fn x5_mount() -> Mount {
        Mount::new(DQuat::from_mat3(&glam::DMat3::from_cols_array(&[
            0., -1., 0., 0., 0., -1., 1., 0., 0.,
        ])))
    }

    /// The largest angle between the integrated and the true `R_wb` over
    /// the samples, the truth taken through `truth_mount`.
    fn round_trip(trajectory: &Trajectory, config: &ImuConfig, truth_mount: &Mount) -> f64 {
        let samples = generate(trajectory, config);
        let series = ImuSeries::new(samples).unwrap();
        let m = truth_mount;
        let track = integrate_from(&series, DVec3::ZERO, trajectory.world_from_body(0.0, m));
        track
            .times()
            .iter()
            .zip(track.orientations())
            .map(|(&t, &q)| angle(q, trajectory.world_from_body(t, m)))
            .fold(0.0, f64::max)
    }

    /// The generator's rates integrate back to the trajectory within 1e-6
    /// rad over 10 s without noise, on every case, through the X5's
    /// mounting and with jitter.
    ///
    /// At 10 kHz. At 1 kHz the integrator's own trapezoid lag, `Δt² ·
    /// |Δω'| / 12` (Euler–Maclaurin), is 5e-6 rad in a front flip, 8e-6 in
    /// a barrel roll and 2e-5 in a toss's spin-up, so the 1e-6 holds there
    /// only for the gentler cases; that the rest is the integrator's and
    /// not the generator's shows in its Δt² convergence: 100× less from
    /// 1 kHz to 10 kHz on every case.
    #[test]
    fn rates_integrate_back_to_the_trajectory() {
        let x5 = x5_mount();
        let at_10k = ImuConfig {
            step_us: 100,
            jitter_us: 3,
            mount: x5,
            seed: 7,
            ..ImuConfig::ideal()
        };
        let at_1k = ImuConfig {
            step_us: 1000,
            jitter_us: X5_JITTER_US,
            ..at_10k
        };
        let gentle = [
            "still",
            "walk",
            "over the head",
            "merry-go-round",
            "car turn",
            "bias only",
        ];
        for case in Trajectory::cases(10.0) {
            let fine = round_trip(&case, &at_10k, &x5);
            assert!(fine <= 1e-6, "{} at 10 kHz: {fine:e} rad", case.name());
            let coarse = round_trip(&case, &at_1k, &x5);
            if gentle.contains(&case.name()) {
                assert!(coarse <= 1e-6, "{} at 1 kHz: {coarse:e} rad", case.name());
            }
            if case.name() != "still" {
                let ratio = coarse / fine;
                assert!(
                    (80.0..=120.0).contains(&ratio),
                    "{}: {coarse:e} at 1 kHz, {fine:e} at 10 kHz",
                    case.name()
                );
            } else {
                assert_eq!(coarse, 0.0);
            }
        }
        // Control: rates left in the rig's frame (the mounting ignored)
        // don't integrate back.
        let walk = Trajectory::walk(10.0);
        let ignored = ImuConfig {
            mount: Mount::IDENTITY,
            ..at_10k
        };
        let off = must_fail(
            "the mounting ignored",
            at_most(round_trip(&walk, &ignored, &x5), 1e-6),
        );
        assert!(off > 0.1, "{off}");
    }

    /// At rest the accelerometer reads +1 g along the body's up: the rig's
    /// +Y for the identity mounting, the body's −X for the X5's (rig +Y =
    /// body −X), and `R_wbᵀ Y` when tilted.
    #[test]
    fn accel_at_rest_reads_one_g_up() {
        let still = Trajectory::still(0.01);
        let ideal = generate(&still, &ImuConfig::ideal());
        assert_eq!(ideal.len(), 11);
        for s in &ideal {
            assert_eq!(s.accel, DVec3::Y);
            assert_eq!(s.gyro, DVec3::ZERO);
        }
        let x5 = generate(
            &still,
            &ImuConfig {
                mount: x5_mount(),
                ..ImuConfig::ideal()
            },
        );
        assert!((x5[0].accel - DVec3::NEG_X).length() < 1e-15);
        let tilt = DQuat::from_axis_angle(DVec3::new(1.0, 0.0, 1.0).normalize(), 2.0);
        let tilted = Trajectory::from_fn("tilted", 0.0, move |_| (tilt, DVec3::ZERO));
        let s = generate(
            &tilted,
            &ImuConfig {
                mount: x5_mount(),
                ..ImuConfig::ideal()
            },
        );
        let r_wb = tilted.world_from_body(0.0, &x5_mount());
        assert!((s[0].accel - r_wb.inverse() * DVec3::Y).length() < 1e-15);
    }

    /// The numerical rate matches a closed form (coning: `R_z(Ωt) R_x(β)
    /// R_z(−Ωt)`, rate `Ω R_z(Ωt) (0, sin β, cos β − 1)`) within 1e-9.
    #[test]
    fn a_bad_duration_panics_before_allocating() {
        for d in [f64::INFINITY, f64::NAN, -1.0, 1e18, MAX_DURATION_S + 1.0] {
            let r =
                std::panic::catch_unwind(|| generate(&Trajectory::still(d), &ImuConfig::ideal()));
            assert!(r.is_err(), "duration {d}");
        }
        assert_eq!(
            generate(&Trajectory::still(0.0), &ImuConfig::ideal()).len(),
            1
        );
    }

    #[test]
    fn rate_matches_a_closed_form() {
        let (omega, beta) = (5.0, 0.8);
        let coning = Trajectory::from_fn("coning", 1.0, move |t| {
            let q = DQuat::from_rotation_z(omega * t)
                * DQuat::from_rotation_x(beta)
                * DQuat::from_rotation_z(-omega * t);
            (q, DVec3::ZERO)
        });
        for k in 0..100 {
            let t = k as f64 * 0.0137;
            let want = omega
                * (DQuat::from_rotation_z(omega * t)
                    * DVec3::new(0.0, beta.sin(), beta.cos() - 1.0));
            let err = (coning.rate(t) - want).length();
            assert!(err < 1e-9, "t {t}: {err:e}");
        }
    }

    /// The cases do what their names say.
    #[test]
    fn cases_have_their_motion() {
        // Front flip: forward goes down first, upside down and facing
        // back halfway, level after.
        let flip = Trajectory::front_flip(10.0);
        assert!((flip.orientation(2.2) * DVec3::NEG_Z).y < -0.1);
        assert!((flip.orientation(2.5) * DVec3::NEG_Z - DVec3::Z).length() < 1e-12);
        assert!((flip.orientation(2.5) * DVec3::Y - DVec3::NEG_Y).length() < 1e-12);
        assert!(angle(flip.orientation(3.5), DQuat::IDENTITY) < 1e-12);
        // Barrel roll: the right side goes down first, upside down halfway
        // still facing forward.
        let roll = Trajectory::barrel_roll(10.0);
        assert!((roll.orientation(2.25) * DVec3::X).y < -0.1);
        assert!((roll.orientation(2.4) * DVec3::X - DVec3::NEG_X).length() < 1e-12);
        assert!((roll.orientation(2.4) * DVec3::NEG_Z - DVec3::NEG_Z).length() < 1e-12);
        assert!(angle(roll.orientation(3.0), DQuat::IDENTITY) < 1e-12);
        // Over the head: upside down and facing back at 10 s.
        let over = Trajectory::over_the_head(20.0);
        assert!((over.orientation(10.0) * DVec3::Y - DVec3::NEG_Y).length() < 1e-12);
        assert!((over.orientation(10.0) * DVec3::NEG_Z - DVec3::Z).length() < 1e-12);
        // Toss: 0 g in flight at 3 rev/s, 4 g at the peak of the catch,
        // level again by 4 s.
        let toss = Trajectory::toss(10.0);
        assert!(toss.specific_force(1.5).length() < 1e-15);
        assert!((toss.rate(1.5).length() - 3.0 * TAU).abs() < 1e-9);
        assert!((toss.specific_force(1.9).length() - 4.0).abs() < 1e-12);
        assert!(angle(toss.orientation(4.2), DQuat::IDENTITY) < 1e-12);
        // Merry-go-round: 1 rev/s and 2.01 g towards the axis (the rig's
        // left), level.
        let mgr = Trajectory::merry_go_round(20.0);
        let want = TAU * TAU * 0.5 / STANDARD_GRAVITY;
        let a_rig = mgr.orientation(8.0).inverse() * mgr.lin_acc(8.0);
        assert!((a_rig - DVec3::NEG_X * want).length() < 1e-12, "{a_rig}");
        assert!((mgr.rate(8.0) - DVec3::Y * TAU).length() < 1e-9);
        assert!((2.0..2.02).contains(&want));
        // Car turn: 0.4 g to the left for 8 s, 135° of heading in all
        // (the 8 s and half of each 1 s ease), turning left (yaw < 0).
        let car = Trajectory::car_turn(20.0);
        for t in [3.0, 7.0, 11.0] {
            let a_rig = car.orientation(t).inverse() * car.lin_acc(t);
            assert!(
                (a_rig - DVec3::NEG_X * 0.4).length() < 1e-12,
                "{t}: {a_rig}"
            );
        }
        let turned = car.orientation(15.0) * DVec3::NEG_Z;
        let heading = turned.x.atan2(-turned.z);
        let want = -9.0 * 0.4 * STANDARD_GRAVITY / 15.0;
        assert!((heading - want).abs() < 1e-9, "{}", heading / DEG);
        // Bias only: never under 5 °/s.
        let b = Trajectory::bias_only(60.0);
        assert!((0..600).all(|k| b.rate(k as f64 * 0.1).length() >= 5.0 * DEG - 1e-9));
        // The default length.
        assert!(
            Trajectory::cases(DEFAULT_DURATION_S)
                .iter()
                .all(|c| c.duration() == 60.0)
        );
    }

    /// The X5's stamps: steps of 1000 to 1028 µs, all of them taken.
    #[test]
    fn jitter_spans_the_x5s_steps() {
        let s = generate(&Trajectory::still(20.0), &ImuConfig::x5(3));
        let steps: Vec<u64> = s
            .windows(2)
            .map(|w| ((w[1].t - w[0].t) * 1e6).round() as u64)
            .collect();
        assert_eq!(steps.iter().min(), Some(&1000));
        assert_eq!(steps.iter().max(), Some(&1028));
        for us in 1000..=1028 {
            assert!(steps.contains(&us), "{us}");
        }
        assert!(ImuSeries::new(s).unwrap().report().is_clean());
    }

    /// Noise has the X5's σ (checked on one seed, so deterministic), a
    /// seed gives the same samples every time and another seed others.
    #[test]
    fn noise_is_seeded_with_the_x5s_sigma() {
        let still = Trajectory::still(60.0);
        let config = ImuConfig {
            gyro_bias: STILL_BIAS,
            ..ImuConfig::x5(11)
        };
        let s = generate(&still, &config);
        assert_eq!(s, generate(&still, &config));
        assert_ne!(s, generate(&still, &ImuConfig { seed: 12, ..config }));
        let n = s.len() as f64;
        let mean_g = s.iter().map(|s| s.gyro).sum::<DVec3>() / n;
        let var_g = s
            .iter()
            .map(|s| (s.gyro - mean_g) * (s.gyro - mean_g))
            .sum::<DVec3>()
            / n;
        let mean_a = s.iter().map(|s| s.accel).sum::<DVec3>() / n;
        let var_a = s
            .iter()
            .map(|s| (s.accel - mean_a) * (s.accel - mean_a))
            .sum::<DVec3>()
            / n;
        for axis in 0..3 {
            let sg = var_g[axis].sqrt() / X5_GYRO_NOISE;
            let sa = var_a[axis].sqrt() / X5_ACCEL_NOISE;
            assert!((0.98..1.02).contains(&sg), "gyro axis {axis}: {sg}");
            assert!((0.98..1.02).contains(&sa), "accel axis {axis}: {sa}");
        }
        // The bias shows in the mean: 0.075 °/s / √59k is 3e-4 °/s an
        // axis, so the miss's length is about 5e-4 °/s and 1e-3 °/s is
        // only about 3 σ of it (one of 40 other seeds missed by 1.03e-3);
        // 2e-3 is over 6 σ an axis.
        assert!(
            (mean_g - STILL_BIAS).length() < 2e-3 * DEG,
            "{}",
            mean_g / DEG
        );
        assert!((mean_a - DVec3::Y).length() < 1e-4);
    }

    /// A spin past the X5's range reads its range.
    #[test]
    fn clipped_at_the_ranges() {
        let spin = Trajectory::from_fn("spin", 0.01, |t| {
            (DQuat::from_rotation_y(3000.0 * DEG * t), DVec3::X * 40.0)
        });
        for s in generate(&spin, &ImuConfig::x5(1)) {
            assert_eq!(s.gyro.y, X5_GYRO_RANGE);
            assert_eq!(s.accel.x, X5_ACCEL_RANGE);
        }
    }
}
