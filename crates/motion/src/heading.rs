//! The camera's heading from its rates, so it holds through flips
//! (m4-plan 7.2, D103).
//!
//! Heading taken from where the lens points (`atan2` of the forward
//! vector's horizontal part) is undefined looking straight up or down and
//! jumps by 180° in a front flip, and the twist of `C` about the vertical
//! is undefined at every moment the camera is upside down. So the heading
//! here is built from the rates:
//!
//! ```text
//! h_ω(t) = −∫ (C ω_r) · Y dt = ∫ (C ω_r) · (−Y) dt
//! ```
//!
//! the world's rotation rate about its **down** axis, integrated: sphere's
//! yaw sense ([`Ypr`], `q = R_y(−yaw) · …`, whose yaw turns about the
//! world's down axis, `Ypr::omega`), so a camera panning right at `r`
//! rad/s has `h_ω = r t`, equal to its yaw, and Follow's `T = R_y(−h)`
//! turns with it. m4-plan 7.2 writes `+∫ (C ω_r) · Y`, which is the
//! opposite sign: Follow would then turn the view against the pan and
//! double it (the test `level_pan_heading_is_its_yaw` pins the sign).
//!
//! A front flip or a barrel roll turns about horizontal axes and adds
//! nothing; a spin about the vertical adds exactly its angle. Gravity
//! fusion corrects tilt only, about horizontal world axes (m4-plan 6.1),
//! so it adds nothing either. From the camera's orientations, which is
//! all [`heading`] is given, the step between samples k and k + 1 is the
//! world increment `C_{k+1} C_k⁻¹ = exp(Ω Δt)`, so `Δh = −log(C_{k+1}
//! C_k⁻¹) · Y`, exact for a rate constant over the step.
//!
//! # The pull to the facing heading
//!
//! Rotations don't commute, so over a sequence such as pitch up, a turn
//! about the lens's own up, pitch down, `h_ω` can end away from where the
//! camera faces. A slow pull corrects it: where the facing heading `h_f =
//! atan2(f_x, −f_z)` of `f = C · (−Z)` is well defined, weight
//!
//! ```text
//! w_f = clamp((|f_h|² − 0.25) / 0.75, 0, 1)
//! ```
//!
//! (0 within 30° of vertical, 1 level), and the camera upright (`(C Y) ·
//! Y > 0.5`, else the weight is 0), `h` moves towards the branch of `h_f`
//! nearest to it with time constant [`PULL_TAU_S`] (4 s) for a small gap
//! `e = wrap(h_f − h)`, faster for a large one:
//!
//! ```text
//! dh/dt = −(C ω_r) · Y + (w_f / τ) · (1 + (e / E)²) · e
//! ```
//!
//! with `E` = [`PULL_GAP`] (10°), stepped exactly for a weight constant
//! over the step, after the rate's step: the gap solves `de/dt = −(w/τ)(e
//! + e³/E²)`, so `e(Δt) = e / √((1 + e²/E²) exp(2wΔt/τ) − e²/E²)`.
//! Upside down or looking up or down, `h` follows `h_ω` alone.
//!
//! The gap is not small on real footage: fusion's tilt corrections and
//! turns about horizontal axes while pitched move where the lens faces
//! without adding to `h_ω`, and after take 009's flips `h` came out 40°
//! to 59° from the upright, level lens's facing, which the linear pull
//! (τ = 4 s) took about 5 s to close, so Follow's view sat that far off
//! the camera and then panned on its own. The cubic term closes a 60° gap
//! to 20° in 0.4 s of upright, level footage and to 5° in 3.2 s (the
//! linear pull: 4.4 s and 9.9 s), leaves a gap of a few degrees to the
//! 4 s pull, and Follow's Gaussian smooths the catch-up.
//!
//! `h` is **unwrapped**: it never wraps at ±π, so 7.3's smoothing never
//! sees a jump.
//!
//! # The start
//!
//! At the first sample `h` is the facing heading wherever the lens's
//! horizontal part is well defined (`|f_h|² > 0.25`, more than 30° from
//! vertical), **upright or not**, and otherwise the heading of the camera
//! with its tilt taken out by the shortest rotation that brings its up to
//! the world's ([`level_heading`]; the same where both are defined, for a
//! camera pitched or rolled alone). The pull trusts the facing heading
//! only upright, but the start must not use the levelled one upside down:
//! the shortest arc from an up near −Y has an arbitrary axis, so half a
//! degree of pitch one way or the other would start an inverted camera
//! (an inverted mount) facing behind its lens, and the pull never acts to
//! correct it. The facing heading is well conditioned there, and agrees
//! with the rates: a barrel roll from upright to inverted keeps it. With
//! the lens within 30° of vertical, the camera's up is within 30° of
//! horizontal, far from −Y, and the levelled heading is well conditioned.
//!
//! [`Ypr`]: spherecut_sphere::orient::Ypr

use glam::{DQuat, DVec3};
use spherecut_sphere::spline;

use crate::stabilize::CameraTrack;

/// The pull's time constant for a small gap, seconds (m4-plan 7.2).
pub const PULL_TAU_S: f64 = 4.0;

/// The gap at which the pull's rate doubles, radians (10°; module docs).
pub const PULL_GAP: f64 = 10.0 * std::f64::consts::PI / 180.0;

/// The camera is upright, for the pull, while its up's vertical part is
/// above this (m4-plan 7.2: `(C·Y)·Y > 0.5`, within 60° of upright).
pub const UPRIGHT_MIN: f64 = 0.5;

/// The heading where the lens points, `atan2(f_x, −f_z)` of `f = C ·
/// (−Z)`, in (−π, π]: sphere's yaw sense (positive turns right). Undefined
/// (0) looking straight up or down; [`pull_weight`] says how far to trust
/// it.
pub fn facing_heading(c: DQuat) -> f64 {
    let f = c * DVec3::NEG_Z;
    f.x.atan2(-f.z)
}

/// How much the pull trusts [`facing_heading`]: `w_f = clamp((|f_h|² −
/// 0.25) / 0.75, 0, 1)`, and 0 unless the camera is upright (`(C·Y)·Y >`
/// [`UPRIGHT_MIN`]) (m4-plan 7.2).
pub fn pull_weight(c: DQuat) -> f64 {
    if (c * DVec3::Y).y <= UPRIGHT_MIN {
        return 0.0;
    }
    let f = c * DVec3::NEG_Z;
    ((f.x * f.x + f.z * f.z - 0.25) / 0.75).clamp(0.0, 1.0)
}

/// Whether the lens's horizontal part is long enough for
/// [`facing_heading`] to be well defined: `|f_h|² > 0.25`, more than 30°
/// from vertical (where [`pull_weight`]'s ramp starts), upright or not.
fn facing_defined(c: DQuat) -> bool {
    let f = c * DVec3::NEG_Z;
    f.x * f.x + f.z * f.z > 0.25
}

/// The heading of `c` with its tilt taken out: the shortest rotation that
/// brings the camera's up to the world's, then its yaw. Ill-conditioned
/// near upside down, where that rotation's axis is arbitrary; [`heading`]
/// uses it only with the lens near vertical, where the up is near level.
pub fn level_heading(c: DQuat) -> f64 {
    let up = (c * DVec3::Y).normalize();
    facing_heading(DQuat::from_rotation_arc(up, DVec3::Y) * c)
}

/// The heading turned between two orientations `a` then `b` close
/// together (under π apart): `−log(b a⁻¹) · Y`, the world increment's
/// part about the world's down axis.
pub fn vertical_turn(a: DQuat, b: DQuat) -> f64 {
    -spline::log(b * a.inverse()).y
}

/// What is left of the pull's gap `e` after `s` time constants at full
/// weight (module docs): `de/ds = −(e + e³/E²)` solved exactly, so it
/// never overshoots and tends to `e exp(−s)` for a small gap.
fn pulled(e: f64, s: f64) -> f64 {
    let r = (e / PULL_GAP).powi(2);
    e / ((1.0 + r) * (2.0 * s).exp() - r).sqrt()
}

/// The camera's heading at each sample of its track, unwrapped, radians
/// in sphere's yaw sense (m4-plan 7.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Heading {
    times: Vec<f64>,
    values: Vec<f64>,
}

impl Heading {
    /// The samples' stamps, seconds (the camera track's).
    pub fn times(&self) -> &[f64] {
        &self.times
    }

    /// The heading at each sample, radians, unwrapped.
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// The heading at `t`, linear between samples, held at the ends (a NaN
    /// `t` gives the first).
    pub fn at(&self, t: f64) -> f64 {
        let i = self.times.partition_point(|&s| s <= t);
        if i == 0 {
            return self.values[0];
        }
        let k = i - 1;
        if k + 1 >= self.times.len() {
            return self.values[k];
        }
        let f = (t - self.times[k]) / (self.times[k + 1] - self.times[k]);
        self.values[k] + f * (self.values[k + 1] - self.values[k])
    }
}

/// The heading of `camera` at each of its samples (module docs): the
/// rate about the world's down axis integrated, pulled towards the facing
/// heading where that is defined and the camera upright, unwrapped.
/// Successive samples must be under π apart, which [`CameraTrack::new`]
/// makes sure of (under [`crate::stabilize::MAX_TRACK_STEP`], a quarter
/// turn; the fused track's are 1 ms apart). [`CameraTrack::heading`] keeps
/// it once computed.
pub fn heading(camera: &CameraTrack) -> Heading {
    let times = camera.times();
    let c = camera.orientations();
    let mut values = Vec::with_capacity(c.len());
    let start = if facing_defined(c[0]) {
        facing_heading(c[0])
    } else {
        level_heading(c[0])
    };
    values.push(start);
    let mut h = start;
    for k in 1..c.len() {
        h += vertical_turn(c[k - 1], c[k]);
        let w = pull_weight(c[k]);
        if w > 0.0 {
            let dt = times[k] - times[k - 1];
            let gap = spline::wrap(facing_heading(c[k]) - h);
            h += gap - pulled(gap, w * dt / PULL_TAU_S);
        }
        values.push(h);
    }
    Heading {
        times: times.to_vec(),
        values,
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{FRAC_PI_2, PI};

    use proptest::prelude::*;
    use spherecut_sphere::orient::Ypr;

    use super::*;

    const DEG: f64 = PI / 180.0;

    /// A track of `f(t)` sampled every `dt` from 0 to `end`.
    fn track(end: f64, dt: f64, f: impl Fn(f64) -> DQuat) -> CameraTrack {
        let n = (end / dt).round() as usize + 1;
        let times: Vec<f64> = (0..n).map(|i| i as f64 * dt).collect();
        let q = times.iter().map(|&t| f(t)).collect();
        CameraTrack::new(times, q).unwrap()
    }

    /// The skeptic's check of m4-plan 7.2's sign: a level camera panning
    /// right at +r rad/s has `h = r t`, its yaw, unwrapped past ±π.
    #[test]
    fn level_pan_heading_is_its_yaw() {
        let r = 0.4;
        let cam = track(20.0, 1e-3, |t| Ypr::new(r * t, 0.0, 0.0).to_quat());
        let h = heading(&cam);
        for (&t, &v) in h.times().iter().zip(h.values()) {
            assert!((v - r * t).abs() < 1e-9, "{t}: {v} against {}", r * t);
            let yaw = Ypr::from_quat(cam.at(t)).yaw;
            assert!(spline::wrap(v - yaw).abs() < 1e-9);
        }
        // Past ±π: unwrapped, 8 rad at 20 s.
        assert!((h.at(20.0) - 8.0).abs() < 1e-9);
        // The plan's sign, +∫(Cω)·Y, is −r t: the control.
        let plan_sign: f64 = cam
            .orientations()
            .windows(2)
            .map(|w| spline::log(w[1] * w[0].inverse()).y)
            .sum();
        assert!((plan_sign + 8.0).abs() < 1e-9, "{plan_sign}");
    }

    /// A front flip (360° about the rig's X, forward going down first)
    /// and a barrel roll add nothing to the heading, and the facing
    /// heading's 180° jump never reaches it.
    #[test]
    fn flips_add_nothing() {
        for axis in [DVec3::NEG_X, DVec3::NEG_Z] {
            let base = Ypr::from_degrees(30.0, 0.0, 0.0).to_quat();
            let cam = track(3.0, 1e-3, |t| {
                let u = ((t - 1.0).clamp(0.0, 1.0) * PI).cos();
                base * DQuat::from_axis_angle(axis, PI * (1.0 - u))
            });
            let h = heading(&cam);
            for &v in h.values() {
                assert!((v - 30.0 * DEG).abs() < 1e-9, "{axis}: {v}");
            }
        }
    }

    /// Pitch up 60°, turn 90° about the lens's own up, pitch back down,
    /// then level by the shortest tilt (about a horizontal world axis,
    /// which adds nothing): the rates' heading ends away from where the
    /// camera faces, and once it is level the pull closes the gap by the
    /// module docs' law, `e₀ / √((1 + e₀²/E²) exp(2t/τ) − e₀²/E²)`: faster
    /// than `exp(−t/τ)` while the gap is large, as it for a small one.
    #[test]
    fn pull_closes_a_rate_drift_with_its_time_constant() {
        let up = |s: f64| DQuat::from_rotation_x(60.0 * DEG * s);
        let turn = |s: f64| DQuat::from_rotation_y(-FRAC_PI_2 * s);
        let tilted = up(1.0) * turn(1.0) * up(-1.0);
        let level = spline::log(DQuat::from_rotation_arc(tilted * DVec3::Y, DVec3::Y));
        let path = move |t: f64| {
            let s = |a: f64| (t - a).clamp(0.0, 1.0);
            spline::exp(level * s(3.0)) * up(s(0.0)) * turn(s(1.0)) * up(-s(2.0))
        };
        let cam = track(24.0, 1e-3, path);
        assert_eq!(pull_weight(cam.at(4.0)), 1.0);
        let h = heading(&cam);
        let facing = facing_heading(cam.at(24.0));
        let gap0 = spline::wrap(h.at(4.0) - facing);
        assert!(gap0.abs() > 10.0 * DEG, "{}°", gap0 / DEG);
        for t in [4.0, 5.0, 8.0, 12.0, 24.0] {
            let gap = spline::wrap(h.at(t) - facing);
            let want = pulled(gap0, (t - 4.0) / PULL_TAU_S);
            assert!((gap - want).abs() < 1e-9, "{t}: {gap} against {want}");
            // Faster than the linear pull, never past the facing.
            let linear = gap0 * (-(t - 4.0) / PULL_TAU_S).exp();
            assert!(gap.abs() <= linear.abs() && gap * gap0 >= 0.0, "{t}");
        }
        // A small gap closes as exp(−t/τ).
        let small = pulled(1e-3, 1.0);
        assert!((small / 1e-3 - (-1.0f64).exp()).abs() < 1e-4);
        // A 60° gap is under 20° within 0.1 τ (0.4 s), and under 5° within
        // 0.8 τ; the linear pull takes 1.1 τ and 2.5 τ.
        assert!(pulled(60.0 * DEG, 0.1) < 20.0 * DEG);
        assert!(pulled(60.0 * DEG, 0.8) < 5.0 * DEG);
        // Without the pull, the rates' heading keeps its gap: the control.
        let rates: f64 = cam
            .orientations()
            .windows(2)
            .map(|w| vertical_turn(w[0], w[1]))
            .sum();
        assert!(spline::wrap(rates - facing).abs() > 10.0 * DEG);
    }

    /// The pull's weight: 1 level, 0 within 30° of vertical, 0 upside
    /// down however the lens points.
    #[test]
    fn pull_weight_as_written() {
        assert_eq!(pull_weight(DQuat::IDENTITY), 1.0);
        assert!(pull_weight(Ypr::from_degrees(0.0, 60.0, 0.0).to_quat()) < 1e-12);
        let w45 = pull_weight(Ypr::from_degrees(0.0, 45.0, 0.0).to_quat());
        assert!((w45 - (0.5 - 0.25) / 0.75).abs() < 1e-12);
        assert_eq!(pull_weight(DQuat::from_rotation_z(PI)), 0.0);
        assert_eq!(
            pull_weight(Ypr::from_degrees(0.0, 0.0, 61.0).to_quat()),
            0.0
        );
        assert!(pull_weight(Ypr::from_degrees(0.0, 0.0, 59.0).to_quat()) > 0.0);
    }

    /// The reviewer's case: a camera upside down (rolled 180°, an inverted
    /// mount) with half a degree of pitch or roll either way starts at the
    /// heading its lens faces, not one decided by the noise. Levelling by
    /// the shortest arc gave the heading behind the lens for one sign of
    /// pitch.
    #[test]
    fn an_inverted_camera_starts_where_its_lens_faces() {
        for yaw in [0.0, 70.0, -150.0] {
            let base = Ypr::from_degrees(yaw, 0.0, 0.0).to_quat() * DQuat::from_rotation_z(PI);
            for noise in [
                DQuat::IDENTITY,
                DQuat::from_rotation_x(0.5 * DEG),
                DQuat::from_rotation_x(-0.5 * DEG),
                DQuat::from_rotation_z(0.5 * DEG),
                DQuat::from_rotation_z(-0.5 * DEG),
            ] {
                let c = base * noise;
                assert_eq!(pull_weight(c), 0.0);
                let h = heading(&track(1.0, 0.01, |_| c));
                let got = spline::wrap(h.values()[0] - yaw * DEG);
                assert!(got.abs() < 1e-9, "{yaw} {noise}: {}°", got / DEG);
            }
        }
    }

    /// A lens looking straight down, upside down or not, still takes its
    /// heading from the level camera (where the lens's own facing is
    /// undefined).
    #[test]
    fn a_vertical_lens_starts_from_its_level_heading() {
        let c = Ypr::from_degrees(40.0, -89.0, 0.0).to_quat();
        let h = heading(&track(1.0, 0.01, |_| c));
        assert!((h.values()[0] - 40.0 * DEG).abs() < 1e-9);
    }

    #[test]
    fn level_heading_takes_the_tilt_out() {
        for (yaw, pitch, roll) in [(40.0, 20.0, 0.0), (-100.0, 0.0, 30.0), (170.0, 80.0, 0.0)] {
            let q = Ypr::from_degrees(yaw, pitch, roll).to_quat();
            assert!((level_heading(q) - yaw * DEG).abs() < 1e-9, "{yaw}");
        }
    }

    fn unit_quat() -> impl Strategy<Value = DQuat> {
        (-1.0..1.0f64, -1.0..1.0f64, -1.0..1.0f64, -1.0..1.0f64)
            .prop_filter("non-zero", |(a, b, c, d)| {
                a * a + b * b + c * c + d * d > 0.01
            })
            .prop_map(|(a, b, c, d)| DQuat::from_xyzw(a, b, c, d).normalize())
    }

    proptest! {
        /// A turn about the world's vertical, before any orientation,
        /// adds exactly its angle (the heading is the world's yaw).
        #[test]
        fn a_world_yaw_adds_its_angle(c in unit_quat(), yaw in -3.0..3.0f64) {
            let turned = DQuat::from_rotation_y(-yaw) * c;
            prop_assert!((vertical_turn(c, turned) - yaw).abs() < 1e-12);
        }

        /// A turn about a horizontal world axis adds nothing.
        #[test]
        fn a_tilt_adds_nothing(c in unit_quat(), a in -PI..PI, angle in -3.0..3.0f64) {
            let axis = DVec3::new(a.cos(), 0.0, a.sin());
            let tilted = DQuat::from_axis_angle(axis, angle) * c;
            prop_assert!(vertical_turn(c, tilted).abs() < 1e-12);
        }
    }
}
