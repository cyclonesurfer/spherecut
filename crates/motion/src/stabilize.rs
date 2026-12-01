//! The stabilisation modes and their smoothing (m4-plan 7.1 and 7.3,
//! D101 and D104): from the camera's orientation `C(t)` (world from rig)
//! to the stabilisation rotation `S(t) = T(t)⁻¹ · C(t)` (display from rig)
//! at each output frame, `T(t)` (world from display) chosen by the mode.
//!
//! # The modes (m4-plan 7.1)
//!
//! * **Off**: `T = C`, so `S = I` exactly: M3's picture.
//! * **Lock**: `T = R_y(−h₀)`, level with a fixed heading, the camera's
//!   heading ([`heading`](mod@crate::heading), m4-plan 7.2) at the clip's reference
//!   time. The world stands still in the viewer.
//! * **Follow** heading: `T(t) = R_y(−h_s(t))`, level, with the camera's
//!   unwrapped heading smoothed. Pitch and roll are taken out entirely.
//! * **Free**: `T(t)` the whole orientation smoothed, not levelled.
//!
//! `R_y(−h)` is sphere's yaw by `h` (orient.rs: `q = R_y(−yaw) · …`), and
//! the heading has that sense, so a level camera panning right has a
//! rising heading and Follow at smoothing 0 shows it unmoved (`S = I`).
//!
//! The **heading offset** turns the display about its own up after the
//! mode: `T = T_mode · R_y(−offset)`, so `S = R_y(offset) · S_mode` and a
//! positive offset looks right. In Lock and Follow `T_mode` is level and
//! this is m4-plan 7.1's `R_y(−(h₀ + offset))`. Off ignores it (`S = I`
//! exactly).
//!
//! The **max correction** caps `|log S_mode|` in Follow and Free
//! (m4-plan 7.3), by scaling the correction's angle; the offset is the
//! user's own turn and is not capped. Lock has no cap (the plan's), as a
//! capped Lock would no longer hold the world still.
//!
//! # Smoothing (m4-plan 7.3)
//!
//! One smoothing time `σ` per clip (0 to 10 s, default 1 s), over the
//! frames' times (which need not be evenly spaced):
//!
//! * The kernel is the Gaussian of `σ` over ±3σ, lowered by its value at
//!   3σ (`exp(−4.5)`, about 1.1 % of its peak) so that it reaches 0 at the
//!   window's edge: a frame enters and leaves the window with weight 0,
//!   and the result has no jump as it does. Not normalised: the weights
//!   are divided by their sum.
//! * **Edges by reflection**, through the end: past the first frame, the
//!   frames within 3σ of it are mirrored in time about it and their values
//!   point-reflected through its (`2 h₀ − h_m` for a heading, `C₀ C_m⁻¹
//!   C₀` for an orientation). A steady pan or turn is then smoothed to
//!   itself right up to the clip's ends, where an even reflection (`h_m`)
//!   would flatten it and lag the view at both ends.
//! * **Follow**: the Gaussian of the unwrapped heading at the frames'
//!   times.
//! * **Free**: at each frame, the weighted Karcher mean of `C` over the
//!   window, by Gauss–Newton from `C(t)`: `T ← T · exp(Σ wᵢ vᵢ / Σ wᵢ)`
//!   with `vᵢ = log(T⁻¹ C(tᵢ))`, **iterated to convergence** (a step
//!   under 1e-10 rad, at most 32 steps). m4-plan 7.3 takes one step, and
//!   a second "where it is not exact enough": one step is 0.9° off at a
//!   90° spread, and switching the number of steps on a threshold would
//!   make `T` jump where it switches. A fixed rule (until converged) is
//!   continuous.
//! * The logs `vᵢ` are **unwrapped along the path**: the centre frame's is
//!   the principal one, and each frame's, outwards from it, is the branch
//!   (`a (θ + 2π k)` for the principal `a θ`) nearest its neighbour's. So
//!   a flip inside the window (a spread past 180°, where the principal log
//!   changes branch and the mean is not unique) is averaged as the path it
//!   is, a 360° flip in 1 s smoothed into a slower 360° turn, with no
//!   jump. Within a spread under 180° this is the principal Karcher mean.
//!   Consecutive frames must be under 180° apart (a 30 fps frame turns
//!   under 180° below 15 rev/s), and a window whose relative rotation
//!   passes 360° about a changing axis has no smooth mean at all.
//! * Smoothing 0 is the camera itself: Follow's heading is the camera's
//!   and Free is Off.
//!
//! # Settings
//!
//! [`Settings`] is plain data (serde) for the project to hold;
//! [`Settings::check`] says whether its fields are in range. [`stabilize`]
//! never returns NaN: settings out of range give Off (and fail a debug
//! assertion), as do frames at a non-finite time.

use std::f64::consts::{PI, TAU};

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use spherecut_sphere::spline;

use crate::fuse::Fused;
use crate::heading::heading;
use crate::mount::Mount;

/// The longest smoothing time, seconds (m4-plan 7.3).
pub const MAX_SMOOTHING_S: f64 = 10.0;

/// The default smoothing time, seconds (m4-plan 7.3).
pub const DEFAULT_SMOOTHING_S: f64 = 1.0;

/// The window's half-width in σ (m4-plan 7.3: ±3σ).
const WINDOW_SIGMAS: f64 = 3.0;

/// The Karcher mean has converged when its step is under this, radians.
const KARCHER_TOL: f64 = 1e-10;

/// The most Gauss–Newton steps the Karcher mean takes.
const KARCHER_MAX_STEPS: usize = 32;

/// The camera's orientation over time: world from rig at each sample
/// (m4-plan section 4), as fusion gives it through the camera's mount.
#[derive(Debug, Clone, PartialEq)]
pub struct CameraTrack {
    times: Vec<f64>,
    world_from_rig: Vec<DQuat>,
}

/// Why samples are not a camera track.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum TrackError {
    /// No samples.
    #[error("no samples")]
    Empty,
    /// A different number of times and orientations.
    #[error("{times} times but {orientations} orientations")]
    LengthMismatch { times: usize, orientations: usize },
    /// A time that is not finite, or an orientation that is not finite or
    /// is zero.
    #[error("sample {0} is not finite (or its orientation is zero)")]
    NotFinite(usize),
    /// A time not after the one before it.
    #[error("sample {0} is not after the one before it")]
    NotIncreasing(usize),
}

impl CameraTrack {
    /// From the samples' times (seconds, increasing) and `C = R_wr` at
    /// each, normalised.
    ///
    /// # Errors
    ///
    /// When there are no samples, the lengths differ, a time or an
    /// orientation is not finite (or an orientation is zero), or the times
    /// don't increase.
    pub fn new(times: Vec<f64>, world_from_rig: Vec<DQuat>) -> Result<CameraTrack, TrackError> {
        if times.is_empty() {
            return Err(TrackError::Empty);
        }
        if times.len() != world_from_rig.len() {
            return Err(TrackError::LengthMismatch {
                times: times.len(),
                orientations: world_from_rig.len(),
            });
        }
        for (i, (t, q)) in times.iter().zip(&world_from_rig).enumerate() {
            if !t.is_finite() || !q.is_finite() || q.length_squared() < 1e-12 {
                return Err(TrackError::NotFinite(i));
            }
            if i > 0 && *t <= times[i - 1] {
                return Err(TrackError::NotIncreasing(i));
            }
        }
        let world_from_rig = world_from_rig.into_iter().map(|q| q.normalize()).collect();
        Ok(CameraTrack {
            times,
            world_from_rig,
        })
    }

    /// From a fusion's `R_wb` through the camera's mount: `C = R_wb · M⁻¹`.
    ///
    /// # Errors
    ///
    /// As [`CameraTrack::new`], which a [`Fused`] from [`crate::fuse()`]
    /// always passes.
    pub fn from_fused(fused: &Fused, mount: &Mount) -> Result<CameraTrack, TrackError> {
        CameraTrack::new(fused.times.clone(), fused.world_from_rig(mount))
    }

    /// The samples' stamps, seconds.
    pub fn times(&self) -> &[f64] {
        &self.times
    }

    /// `C` at each sample.
    pub fn orientations(&self) -> &[DQuat] {
        &self.world_from_rig
    }

    /// `C(t)`: the shortest-path slerp between the samples either side,
    /// held at the ends (a NaN `t` gives the first).
    pub fn at(&self, t: f64) -> DQuat {
        let i = self.times.partition_point(|&s| s <= t);
        if i == 0 {
            return self.world_from_rig[0];
        }
        let k = i - 1;
        if k + 1 >= self.times.len() {
            return self.world_from_rig[k];
        }
        let f = (t - self.times[k]) / (self.times[k + 1] - self.times[k]);
        let a = self.world_from_rig[k];
        let b = self.world_from_rig[k + 1];
        (a * spline::exp(spline::log(a.inverse() * b) * f)).normalize()
    }
}

/// The stabilisation mode (m4-plan 7.1, D104).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// No stabilisation: `S = I`.
    #[default]
    Off,
    /// Level, a fixed heading: the world stands still.
    Lock,
    /// Level, the heading the camera's smoothed.
    Follow,
    /// The whole orientation smoothed, not levelled.
    Free,
}

/// A clip's stabilisation (m4-plan 7.1 and 7.3).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// The mode.
    pub mode: Mode,
    /// The smoothing time σ, seconds, 0 to [`MAX_SMOOTHING_S`] (default
    /// [`DEFAULT_SMOOTHING_S`]). Used by Follow and Free.
    pub smoothing_s: f64,
    /// Turns the display about its own up after the mode, radians,
    /// positive to the right (sphere's yaw sense). Finite. Off ignores it.
    pub heading_offset: f64,
    /// The largest correction Follow and Free may make, radians, 0 to π;
    /// none by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_correction: Option<f64>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            mode: Mode::Off,
            smoothing_s: DEFAULT_SMOOTHING_S,
            heading_offset: 0.0,
            max_correction: None,
        }
    }
}

/// A [`Settings`] field outside its valid range (each field's docs).
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[error("stabilisation setting `{field}` is {value}, which is not {valid}")]
pub struct SettingsError {
    /// The field's name.
    pub field: &'static str,
    /// Its value.
    pub value: f64,
    /// What it must be, in words.
    pub valid: &'static str,
}

impl Settings {
    /// Whether every field is in its valid range; the first that isn't,
    /// when one isn't. NaN is in no range.
    ///
    /// # Errors
    ///
    /// The first field out of range.
    pub fn check(&self) -> Result<(), SettingsError> {
        if !(0.0..=MAX_SMOOTHING_S).contains(&self.smoothing_s) {
            return Err(SettingsError {
                field: "smoothing_s",
                value: self.smoothing_s,
                valid: "0 to 10 s",
            });
        }
        if !self.heading_offset.is_finite() {
            return Err(SettingsError {
                field: "heading_offset",
                value: self.heading_offset,
                valid: "finite",
            });
        }
        if let Some(m) = self.max_correction
            && !(0.0..=PI).contains(&m)
        {
            return Err(SettingsError {
                field: "max_correction",
                value: m,
                valid: "0 to π",
            });
        }
        Ok(())
    }
}

/// The stabilisation rotation `S = T⁻¹ C` (display from rig) at each frame
/// (m4-plan section 7): `camera` is `C`, world from rig; `frame_times` the
/// frames' exposure times on the camera track's clock (any order);
/// `reference_time` where Lock takes its heading. One `S` per frame, in
/// the order given. Settings out of range ([`Settings::check`]) give Off,
/// as does a frame at a non-finite time.
pub fn stabilize(
    camera: &CameraTrack,
    frame_times: &[f64],
    reference_time: f64,
    settings: &Settings,
) -> Vec<DQuat> {
    let mut out = vec![DQuat::IDENTITY; frame_times.len()];
    if let Err(e) = settings.check() {
        debug_assert!(false, "{e}");
        return out;
    }
    // The finite frames, in time order.
    let mut order: Vec<usize> = (0..frame_times.len())
        .filter(|&i| frame_times[i].is_finite())
        .collect();
    order.sort_by(|&a, &b| frame_times[a].total_cmp(&frame_times[b]));
    let times: Vec<f64> = order.iter().map(|&i| frame_times[i]).collect();
    let cam: Vec<DQuat> = times.iter().map(|&t| camera.at(t)).collect();
    let sigma = settings.smoothing_s;
    let offset = DQuat::from_rotation_y(settings.heading_offset);
    let finish = |s: DQuat| {
        let s = match settings.max_correction {
            Some(m) => cap(s, m),
            None => s,
        };
        (offset * s).normalize()
    };

    let s: Vec<DQuat> = match settings.mode {
        Mode::Off => return out,
        Mode::Lock => {
            let h0 = heading(camera).at(reference_time) + settings.heading_offset;
            let t = DQuat::from_rotation_y(h0);
            cam.iter().map(|&c| (t * c).normalize()).collect()
        }
        Mode::Follow => {
            let h = heading(camera);
            let raw: Vec<f64> = times.iter().map(|&t| h.at(t)).collect();
            smooth_heading(&times, &raw, sigma)
                .into_iter()
                .zip(&cam)
                .map(|(hs, &c)| finish(DQuat::from_rotation_y(hs) * c))
                .collect()
        }
        Mode::Free => smooth_orientation(&times, &cam, sigma)
            .into_iter()
            .zip(&cam)
            .map(|(t, &c)| finish(t.inverse() * c))
            .collect(),
    };
    for (&i, s) in order.iter().zip(s) {
        out[i] = s;
    }
    out
}

/// `s` with its angle capped at `max`, about the same axis.
fn cap(s: DQuat, max: f64) -> DQuat {
    let v = spline::log(s);
    let angle = v.length();
    if angle > max {
        spline::exp(v * (max / angle))
    } else {
        s
    }
}

/// The kernel at `dt` for `sigma` (module docs): the Gaussian lowered to
/// reach 0 at the window's edge, 0 beyond.
fn kernel(dt: f64, sigma: f64) -> f64 {
    let x = dt / sigma;
    if x.abs() >= WINDOW_SIGMAS {
        return 0.0;
    }
    (-0.5 * x * x).exp() - (-0.5 * WINDOW_SIGMAS * WINDOW_SIGMAS).exp()
}

/// `times` and `values` extended by `reach` past each end by reflection
/// (module docs): the samples near an end mirrored in time about it, each
/// value reflected through the end's by `reflect(end, value)`, again and
/// again about the new ends while the clip is shorter than `reach`; and
/// where the first original sample is in the result.
fn reflected<V: Copy>(
    times: &[f64],
    values: &[V],
    reach: f64,
    reflect: impl Fn(V, V) -> V,
) -> (Vec<f64>, Vec<V>, usize) {
    let (start, end) = (times[0] - reach, times[times.len() - 1] + reach);
    let mut t = times.to_vec();
    let mut v = values.to_vec();
    let mut first = 0;
    loop {
        let n = t.len();
        let (t0, tn) = (t[0], t[n - 1]);
        // A clip of one instant has nothing to mirror.
        if tn <= t0 || (t0 <= start && tn >= end) {
            break;
        }
        // Mirrored about t0, a sample at t_m lands at 2 t0 − t_m, wanted
        // while that is at or after `start`; likewise at the far end.
        let left: Vec<usize> = (1..n)
            .filter(|&m| t0 > start && t[m] <= 2.0 * t0 - start)
            .collect();
        let right: Vec<usize> = (0..n - 1)
            .filter(|&m| tn < end && t[m] >= 2.0 * tn - end)
            .collect();
        // Nothing more lands within reach: the next sample out would be
        // past it.
        if left.is_empty() && right.is_empty() {
            break;
        }
        let mut nt = Vec::with_capacity(n + left.len() + right.len());
        let mut nv = Vec::with_capacity(nt.capacity());
        for &m in left.iter().rev() {
            nt.push(2.0 * t0 - t[m]);
            nv.push(reflect(v[0], v[m]));
        }
        nt.extend_from_slice(&t);
        nv.extend_from_slice(&v);
        for &m in right.iter().rev() {
            nt.push(2.0 * tn - t[m]);
            nv.push(reflect(v[n - 1], v[m]));
        }
        first += left.len();
        t = nt;
        v = nv;
    }
    (t, v, first)
}

/// The window of `times` (sorted) around `t`: the indices within 3σ.
fn window(times: &[f64], t: f64, sigma: f64) -> std::ops::Range<usize> {
    let reach = WINDOW_SIGMAS * sigma;
    let lo = times.partition_point(|&s| s < t - reach);
    let hi = times.partition_point(|&s| s <= t + reach);
    lo..hi
}

/// Follow's heading (m4-plan 7.3): the Gaussian of the unwrapped heading
/// `h` at the frames' `times` (sorted), edges by point reflection.
fn smooth_heading(times: &[f64], h: &[f64], sigma: f64) -> Vec<f64> {
    if sigma == 0.0 || times.len() < 2 {
        return h.to_vec();
    }
    let (et, eh, _) = reflected(times, h, WINDOW_SIGMAS * sigma, |e, v| 2.0 * e - v);
    times
        .iter()
        .enumerate()
        .map(|(n, &t)| {
            let (mut sum, mut wsum) = (0.0, 0.0);
            for m in window(&et, t, sigma) {
                let w = kernel(et[m] - t, sigma);
                sum += w * (eh[m] - h[n]);
                wsum += w;
            }
            // The centre's own weight is 1 − exp(−4.5), so wsum > 0.
            h[n] + sum / wsum
        })
        .collect()
}

/// Free's orientation (m4-plan 7.3): the weighted Karcher mean of `c` at
/// each of the frames' `times` (sorted), edges by point reflection, the
/// logs unwrapped along the path (module docs).
fn smooth_orientation(times: &[f64], c: &[DQuat], sigma: f64) -> Vec<DQuat> {
    if sigma == 0.0 || times.len() < 2 {
        return c.to_vec();
    }
    let (et, ec, first) = reflected(times, c, WINDOW_SIGMAS * sigma, |e, q| {
        (e * q.inverse() * e).normalize()
    });
    times
        .iter()
        .enumerate()
        .map(|(n, &t)| {
            let range = window(&et, t, sigma);
            let q = &ec[range.clone()];
            let w: Vec<f64> = et[range.clone()]
                .iter()
                .map(|&s| kernel(s - t, sigma))
                .collect();
            let wsum: f64 = w.iter().sum();
            // The centre frame, within the window.
            let c = first + n - range.start;
            let mut mean = q[c];
            let mut centre_guess = DVec3::ZERO;
            for _ in 0..KARCHER_MAX_STEPS {
                let inv = mean.inverse();
                let vc = branch_near(spline::log(inv * q[c]), centre_guess);
                let mut sum = vc * w[c];
                // Outwards from the centre, each branch near the last.
                for side in [
                    &mut q[c + 1..].iter().zip(&w[c + 1..]) as &mut dyn Iterator<Item = _>,
                    &mut q[..c].iter().zip(&w[..c]).rev(),
                ] {
                    let mut prev = vc;
                    for (&qm, &wm) in side {
                        prev = branch_near(spline::log(inv * qm), prev);
                        sum += prev * wm;
                    }
                }
                let step = sum / wsum;
                mean = (mean * spline::exp(step)).normalize();
                centre_guess = vc - step;
                if step.length() < KARCHER_TOL {
                    break;
                }
            }
            mean
        })
        .collect()
}

/// The rotation vector of the same rotation as `v` (principal, angle in
/// [0, π]) on the branch `a (θ + 2π k)` nearest `near`.
fn branch_near(v: DVec3, near: DVec3) -> DVec3 {
    let angle = v.length();
    let axis = if angle > 0.0 {
        v / angle
    } else if near.length_squared() > 0.0 {
        near.normalize()
    } else {
        return v;
    };
    let k = ((near.dot(axis) - angle) / TAU).round();
    axis * (angle + TAU * k)
}

#[cfg(test)]
mod tests {
    use std::f64::consts::FRAC_PI_2;

    use proptest::prelude::*;
    use spherecut_sphere::orient::Ypr;
    use spherecut_testkit::control::{at_most, must_fail};

    use super::*;

    const DEG: f64 = PI / 180.0;

    /// The angle of a rotation, radians.
    fn angle(q: DQuat) -> f64 {
        spline::log(q).length()
    }

    /// A track of `f(t)` sampled every `dt` from 0 to `end`.
    fn track(end: f64, dt: f64, f: impl Fn(f64) -> DQuat) -> CameraTrack {
        let n = (end / dt).round() as usize + 1;
        let times: Vec<f64> = (0..n).map(|i| i as f64 * dt).collect();
        let q = times.iter().map(|&t| f(t)).collect();
        CameraTrack::new(times, q).unwrap()
    }

    /// Frames at `fps` from 0 to `end`.
    fn frames(end: f64, fps: f64) -> Vec<f64> {
        let n = (end * fps).floor() as usize + 1;
        (0..n).map(|i| i as f64 / fps).collect()
    }

    fn settings(mode: Mode, smoothing_s: f64) -> Settings {
        Settings {
            mode,
            smoothing_s,
            ..Settings::default()
        }
    }

    #[test]
    fn defaults_and_ranges() {
        let s = Settings::default();
        assert_eq!(s.mode, Mode::Off);
        assert_eq!(s.smoothing_s, 1.0);
        assert_eq!(s.heading_offset, 0.0);
        assert_eq!(s.max_correction, None);
        assert_eq!(s.check(), Ok(()));
        let bad = |f: &dyn Fn(&mut Settings)| {
            let mut s = Settings::default();
            f(&mut s);
            s.check().unwrap_err().field
        };
        assert_eq!(bad(&|s| s.smoothing_s = -0.1), "smoothing_s");
        assert_eq!(bad(&|s| s.smoothing_s = 10.01), "smoothing_s");
        assert_eq!(bad(&|s| s.smoothing_s = f64::NAN), "smoothing_s");
        assert_eq!(bad(&|s| s.heading_offset = f64::INFINITY), "heading_offset");
        assert_eq!(bad(&|s| s.max_correction = Some(-0.1)), "max_correction");
        assert_eq!(bad(&|s| s.max_correction = Some(4.0)), "max_correction");
        assert_eq!(
            bad(&|s| s.max_correction = Some(f64::NAN)),
            "max_correction"
        );
        for ok in [0.0, 10.0] {
            assert_eq!(settings(Mode::Free, ok).check(), Ok(()));
        }
        let s = Settings {
            max_correction: Some(PI),
            heading_offset: -7.0,
            ..Settings::default()
        };
        assert_eq!(s.check(), Ok(()));
    }

    /// The settings are plain data the project can hold (serde both ways).
    #[test]
    fn settings_are_serde() {
        fn both<T: Serialize + for<'de> Deserialize<'de>>() {}
        both::<Settings>();
        both::<Mode>();
    }

    #[test]
    fn track_refuses_bad_samples() {
        let q = DQuat::IDENTITY;
        assert_eq!(CameraTrack::new(vec![], vec![]), Err(TrackError::Empty));
        assert!(matches!(
            CameraTrack::new(vec![0.0], vec![q, q]),
            Err(TrackError::LengthMismatch { .. })
        ));
        assert_eq!(
            CameraTrack::new(vec![0.0, f64::NAN], vec![q, q]),
            Err(TrackError::NotFinite(1))
        );
        assert_eq!(
            CameraTrack::new(
                vec![0.0, 1.0],
                vec![q, DQuat::from_xyzw(0.0, 0.0, 0.0, 0.0)]
            ),
            Err(TrackError::NotFinite(1))
        );
        assert_eq!(
            CameraTrack::new(vec![0.0, 0.0], vec![q, q]),
            Err(TrackError::NotIncreasing(1))
        );
    }

    #[test]
    fn track_lookup_is_the_short_slerp() {
        let a = DQuat::from_rotation_y(0.2);
        // b on the far hemisphere, the same rotation as −b.
        let b = -(DQuat::from_rotation_y(0.6));
        let cam = CameraTrack::new(vec![1.0, 2.0], vec![a, b]).unwrap();
        assert!(angle(cam.at(1.5).inverse() * DQuat::from_rotation_y(0.4)) < 1e-12);
        assert_eq!(cam.at(0.0), a);
        assert_eq!(cam.at(f64::NAN), a);
        assert!(angle(cam.at(3.0).inverse() * b) < 1e-12);
    }

    /// Off is `S = I` exactly, whatever the camera and the offset.
    #[test]
    fn off_is_the_identity() {
        let cam = track(2.0, 0.01, |t| Ypr::new(t, 0.3 * t, -t).to_quat());
        let s = Settings {
            heading_offset: 1.0,
            max_correction: Some(0.1),
            ..settings(Mode::Off, 2.0)
        };
        for q in stabilize(&cam, &frames(2.0, 30.0), 0.0, &s) {
            assert_eq!(q, DQuat::IDENTITY);
        }
    }

    /// The skeptic's check of 7.2's sign through 7.1: a level pan right
    /// in Follow at smoothing 0 is shown unmoved, `S = I`; in Lock the
    /// view stays where it was at the reference time, so `S` turns the
    /// pan back.
    #[test]
    fn follow_at_zero_follows_a_level_pan() {
        let r = 1.0;
        let cam = track(4.0, 1e-3, |t| Ypr::new(r * t, 0.0, 0.0).to_quat());
        let times = frames(4.0, 30.0);
        for q in stabilize(&cam, &times, 0.0, &settings(Mode::Follow, 0.0)) {
            assert!(angle(q) < 1e-9, "{}", angle(q));
        }
        // A steady pan is smoothed to itself, to the ends (the reflection).
        for q in stabilize(&cam, &times, 0.0, &settings(Mode::Follow, 1.0)) {
            assert!(angle(q) < 1e-9, "{}", angle(q));
        }
        let lock = stabilize(&cam, &times, 1.0, &settings(Mode::Lock, 1.0));
        for (q, &t) in lock.iter().zip(&times) {
            // The display's forward in the rig, S⁻¹ (−Z), turns left as the
            // camera turns right: the world held still.
            let want = Ypr::new(1.0 - r * t, 0.0, 0.0).to_quat();
            assert!(angle(q.inverse() * want.inverse()) < 1e-9, "{t}");
        }
    }

    /// The heading offset turns the view right, in every mode but Off.
    #[test]
    fn offset_looks_right() {
        let cam = track(1.0, 0.01, |_| Ypr::from_degrees(10.0, 20.0, 5.0).to_quat());
        let times = frames(1.0, 10.0);
        for mode in [Mode::Lock, Mode::Follow, Mode::Free] {
            let s = |offset: f64| Settings {
                heading_offset: offset,
                ..settings(mode, 1.0)
            };
            let plain = stabilize(&cam, &times, 0.0, &s(0.0));
            let turned = stabilize(&cam, &times, 0.0, &s(0.5));
            for (p, q) in plain.iter().zip(&turned) {
                // The display's forward, in the display before the offset.
                let f = *p * q.inverse() * DVec3::NEG_Z;
                assert!((f - DVec3::new(0.5f64.sin(), 0.0, -(0.5f64.cos()))).length() < 1e-9);
            }
        }
    }

    /// The max correction caps Follow and Free's `S`, not Lock's.
    #[test]
    fn max_correction_caps_follow_and_free() {
        let cam = track(4.0, 1e-3, |t| {
            Ypr::new(0.0, 0.4 * (3.0 * t).sin(), 0.3 * (2.0 * t).cos()).to_quat()
        });
        let times = frames(4.0, 30.0);
        for mode in [Mode::Follow, Mode::Free, Mode::Lock] {
            let uncapped = stabilize(&cam, &times, 0.0, &settings(mode, 1.0));
            let biggest = uncapped.iter().map(|&q| angle(q)).fold(0.0, f64::max);
            assert!(biggest > 0.2, "{mode:?}: {biggest}");
            let s = Settings {
                max_correction: Some(0.1),
                ..settings(mode, 1.0)
            };
            let capped = stabilize(&cam, &times, 0.0, &s);
            for (u, c) in uncapped.iter().zip(&capped) {
                if mode == Mode::Lock {
                    assert_eq!(u, c);
                } else if angle(*u) <= 0.1 {
                    assert!(angle(u.inverse() * *c) < 1e-12);
                } else {
                    assert!((angle(*c) - 0.1).abs() < 1e-12);
                    // About the same axis.
                    let (a, b) = (spline::log(*u), spline::log(*c));
                    assert!(a.normalize().dot(b.normalize()) > 1.0 - 1e-12);
                }
            }
        }
    }

    /// Settings out of range and frames at no time give Off, not NaN.
    #[test]
    fn bad_input_gives_off() {
        let cam = track(1.0, 0.01, DQuat::from_rotation_x);
        let times = [0.5, f64::NAN, 0.2];
        let s = stabilize(&cam, &times, 0.0, &settings(Mode::Free, 1.0));
        assert_eq!(s[1], DQuat::IDENTITY);
        assert!(angle(s[0]) > 0.0 && s[0].is_finite());
        assert!(stabilize(&cam, &[], 0.0, &settings(Mode::Free, 1.0)).is_empty());
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "smoothing_s")]
    fn bad_settings_fail_a_debug_assertion() {
        let cam = track(1.0, 0.01, |_| DQuat::IDENTITY);
        stabilize(&cam, &[0.0], 0.0, &settings(Mode::Free, 11.0));
    }

    /// Frames in any order get the same `S` as in time order.
    #[test]
    fn frame_order_does_not_matter() {
        let cam = track(3.0, 1e-3, |t| {
            Ypr::new(t, 0.5 * (2.0 * t).sin(), 0.2 * t).to_quat()
        });
        let times = frames(3.0, 30.0);
        let mut shuffled = times.clone();
        shuffled.reverse();
        shuffled.swap(3, 40);
        for mode in [Mode::Follow, Mode::Free] {
            let a = stabilize(&cam, &times, 0.0, &settings(mode, 0.5));
            let b = stabilize(&cam, &shuffled, 0.0, &settings(mode, 0.5));
            for (i, &t) in shuffled.iter().enumerate() {
                let j = times.iter().position(|&u| u == t).unwrap();
                assert!(angle(a[j].inverse() * b[i]) < 1e-12);
            }
        }
    }

    /// The Gaussian keeps a line, to the ends (the point reflection), and
    /// smooths a sinusoid by its transfer function.
    #[test]
    fn heading_smoothing_keeps_lines_and_damps_sway() {
        let times = frames(20.0, 30.0);
        let line: Vec<f64> = times.iter().map(|t| 3.0 - 0.7 * t).collect();
        for sigma in [0.0, 0.3, 1.0, 10.0] {
            let s = smooth_heading(&times, &line, sigma);
            for (a, b) in s.iter().zip(&line) {
                assert!((a - b).abs() < 1e-9, "{sigma}: {a} {b}");
            }
        }
        // A 1 Hz sway at σ = 0.5 s: the Gaussian's gain exp(−(2π f σ)² / 2)
        // is 0.7 %; the kernel's lowered tail makes it a little more.
        let sway: Vec<f64> = times.iter().map(|t| (TAU * t).sin()).collect();
        let s = smooth_heading(&times, &sway, 0.5);
        let mid = s[150..450].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!(mid < 0.02, "{mid}");
    }

    /// Free's mean against an independent one: the principal weighted
    /// Karcher mean iterated to convergence, on windows whose spread is
    /// under 90°, and a constant-rate turn kept to the ends.
    #[test]
    fn free_is_the_karcher_mean() {
        let f = |t: f64| {
            Ypr::new(
                0.8 * (0.7 * t).sin(),
                0.5 * (1.3 * t).cos(),
                0.4 * (2.1 * t).sin(),
            )
            .to_quat()
        };
        let times = frames(6.0, 30.0);
        let c: Vec<DQuat> = times.iter().map(|&t| f(t)).collect();
        let sigma = 0.5;
        let got = smooth_orientation(&times, &c, sigma);
        for n in [60, 90, 120] {
            let t = times[n];
            let mut mean = c[n];
            for _ in 0..100 {
                let (mut sum, mut wsum) = (DVec3::ZERO, 0.0);
                for (m, &tm) in times.iter().enumerate() {
                    let w = kernel(tm - t, sigma);
                    sum += spline::log(mean.inverse() * c[m]) * w;
                    wsum += w;
                }
                mean *= spline::exp(sum / wsum);
            }
            assert!(angle(mean.inverse() * got[n]) < 1e-9, "{n}");
        }
        // A constant rate about any axis is its own mean, to the ends.
        let axis = DVec3::new(0.3, -0.8, 0.5).normalize();
        let turn: Vec<DQuat> = times
            .iter()
            .map(|&t| DQuat::from_axis_angle(axis, 2.0 * t) * f(1.0))
            .collect();
        for sigma in [0.2, 1.0, 5.0] {
            for (a, b) in smooth_orientation(&times, &turn, sigma).iter().zip(&turn) {
                assert!(angle(a.inverse() * *b) < 1e-9, "{sigma}");
            }
        }
    }

    /// A front flip (360° in 1 s) inside Free's window is smoothed into a
    /// slower, continuous 360° turn: no jump between frames, though the
    /// window's spread passes 180° (where the principal log changes branch).
    #[test]
    fn free_through_a_flip_is_continuous() {
        let flip = |t: f64| {
            let u = (t - 2.0).clamp(0.0, 1.0);
            DQuat::from_rotation_x(-TAU * u * u * (3.0 - 2.0 * u))
        };
        let times = frames(5.0, 30.0);
        let c: Vec<DQuat> = times.iter().map(|&t| flip(t)).collect();
        let t = smooth_orientation(&times, &c, 1.0);
        let steps = |path: &[DQuat]| -> Vec<DVec3> {
            path.windows(2)
                .map(|w| spline::log(w[0].inverse() * w[1]))
                .collect()
        };
        // The largest change of a frame's turn from the one before.
        let kink = |steps: &[DVec3]| {
            steps
                .windows(2)
                .map(|w| (w[1] - w[0]).length())
                .fold(0.0, f64::max)
        };
        let free = steps(&t);
        for step in &free {
            // Each step about the flip's axis.
            assert!(step.y.abs() < 1e-9 && step.z.abs() < 1e-9, "{step}");
        }
        let total: f64 = free.iter().map(|s| s.x).sum();
        assert!((total + TAU).abs() < 1e-6, "{}", total / DEG);
        // The camera turns up to 18° a frame (540 °/s at the flip's
        // middle); the smoothed path about 360° times the kernel's peak,
        // 0.41 / σ, about 147 °/s, 5° a frame (measured 5.02°).
        let worst = free.iter().map(|s| s.length()).fold(0.0, f64::max);
        assert!(worst < 5.5 * DEG, "{}°", worst / DEG);
        // And smoothly: a frame's turn changes from the last by the
        // Gaussian's slope, 360° × 0.24 / σ² a second², about 0.1°.
        let k = kink(&free);
        assert_eq!(at_most(k, 0.2 * DEG).passes(), Some(true), "{}°", k / DEG);
        // The principal logs (no unwrapping) take the flip's two ends for
        // the same orientation, which they are: the mean dips and comes
        // back, and jumps across at the flip's middle, where the window
        // is symmetric. The control.
        let principal = steps(&principal_mean(&times, &c, 1.0));
        let total: f64 = principal.iter().map(|s| s.x).sum();
        assert!(total.abs() < 10.0 * DEG, "{}°", total / DEG);
        let k = must_fail(
            "principal Karcher mean",
            at_most(kink(&principal), 0.2 * DEG),
        );
        assert!(k > 4.0 * DEG, "{}°", k / DEG);
    }

    /// The Karcher mean with principal logs and no unwrapping, for the
    /// control.
    fn principal_mean(times: &[f64], c: &[DQuat], sigma: f64) -> Vec<DQuat> {
        times
            .iter()
            .enumerate()
            .map(|(n, &t)| {
                let mut mean = c[n];
                for _ in 0..KARCHER_MAX_STEPS {
                    let (mut sum, mut wsum) = (DVec3::ZERO, 0.0);
                    for (m, &tm) in times.iter().enumerate() {
                        let w = kernel(tm - t, sigma);
                        sum += spline::log(mean.inverse() * c[m]) * w;
                        wsum += w;
                    }
                    mean *= spline::exp(sum / wsum);
                }
                mean
            })
            .collect()
    }

    #[test]
    fn kernel_reaches_zero_at_the_edge() {
        assert!((kernel(0.0, 1.0) - (1.0 - (-4.5f64).exp())).abs() < 1e-15);
        assert!(kernel(2.999_999, 1.0) < 1e-6);
        assert_eq!(kernel(3.0, 1.0), 0.0);
        assert_eq!(kernel(-5.0, 1.0), 0.0);
    }

    #[test]
    fn branches() {
        let v = DVec3::new(0.0, 0.0, 3.0);
        let near = DVec3::new(0.0, 0.0, 3.5);
        assert_eq!(branch_near(v, near), v);
        // Past π the same rotation is the short way round, negated.
        let w = DVec3::new(0.0, 0.0, -(TAU - 3.5));
        assert!((branch_near(w, near) - DVec3::new(0.0, 0.0, 3.5)).length() < 1e-12);
        assert_eq!(branch_near(DVec3::ZERO, DVec3::ZERO), DVec3::ZERO);
        assert!((branch_near(DVec3::ZERO, DVec3::X * 6.0) - DVec3::X * TAU).length() < 1e-12);
    }

    fn unit_quat() -> impl Strategy<Value = DQuat> {
        (-1.0..1.0f64, -1.0..1.0f64, -1.0..1.0f64, -1.0..1.0f64)
            .prop_filter("non-zero", |(a, b, c, d)| {
                a * a + b * b + c * c + d * d > 0.01
            })
            .prop_map(|(a, b, c, d)| DQuat::from_xyzw(a, b, c, d).normalize())
    }

    /// A short random track: a start and a rate, with a wobble.
    fn random_track() -> impl Strategy<Value = (CameraTrack, Vec<f64>)> {
        (
            unit_quat(),
            prop::array::uniform3(-2.0..2.0f64),
            prop::array::uniform3(-1.0..1.0f64),
        )
            .prop_map(|(start, rate, wobble)| {
                let rate = DVec3::from(rate);
                let wobble = DVec3::from(wobble);
                let cam = track(2.0, 0.01, move |t| {
                    start * spline::exp(rate * t + wobble * (5.0 * t).sin())
                });
                (cam, frames(2.0, 10.0))
            })
    }

    proptest! {
        /// Lock holds the world still: `T = C S⁻¹` is the same level turn
        /// at every frame.
        #[test]
        fn lock_holds_the_world_still((cam, times) in random_track(), reference in 0.0..2.0f64) {
            let s = stabilize(&cam, &times, reference, &settings(Mode::Lock, 1.0));
            let t0 = cam.at(times[0]) * s[0].inverse();
            prop_assert!(((t0 * DVec3::Y) - DVec3::Y).length() < 1e-9);
            for (q, &t) in s.iter().zip(&times) {
                let target = cam.at(t) * q.inverse();
                prop_assert!(angle(target.inverse() * t0) < 1e-9);
                prop_assert!((q.length() - 1.0).abs() < 1e-12);
            }
        }

        /// Follow is level: `T = C S⁻¹` keeps the world's up the display's.
        #[test]
        fn follow_is_level((cam, times) in random_track(), sigma in 0.0..10.0f64) {
            let s = stabilize(&cam, &times, 0.0, &settings(Mode::Follow, sigma));
            for (q, &t) in s.iter().zip(&times) {
                let target = cam.at(t) * q.inverse();
                prop_assert!(((target * DVec3::Y) - DVec3::Y).length() < 1e-9);
                prop_assert!((q.length() - 1.0).abs() < 1e-12);
            }
        }

        /// Free at smoothing 0 is Off; any smoothing gives unit rotations
        /// and never NaN.
        #[test]
        fn free_is_finite_and_zero_is_off((cam, times) in random_track(), sigma in 0.0..10.0f64) {
            for q in stabilize(&cam, &times, 0.0, &settings(Mode::Free, 0.0)) {
                prop_assert!(angle(q) < 1e-9);
            }
            for q in stabilize(&cam, &times, 0.0, &settings(Mode::Free, sigma)) {
                prop_assert!(q.is_finite() && (q.length() - 1.0).abs() < 1e-12);
            }
        }

        /// The cap holds for any limit.
        #[test]
        fn cap_holds(q in unit_quat(), max in 0.0..PI) {
            let c = cap(q, max);
            prop_assert!(angle(c) <= max + 1e-12);
            prop_assert!(angle(c) <= angle(q) + 1e-12);
        }
    }

    #[test]
    fn quarter_turns() {
        // Lock at a camera looking straight up keeps its heading 0 and
        // shows the horizon level ahead.
        let cam = track(1.0, 0.01, |_| DQuat::from_rotation_x(FRAC_PI_2));
        let s = stabilize(&cam, &[0.5], 0.5, &settings(Mode::Lock, 1.0));
        assert!(angle(s[0].inverse() * cam.at(0.5)) < 1e-9);
    }
}
