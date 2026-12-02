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
//!   point-reflected through its (`2 h₀ − h_m` for a heading or a rotation
//!   path, `C₀ C_m⁻¹ C₀` for an orientation). A steady pan or turn is then
//!   smoothed to itself right up to the clip's ends, where an even
//!   reflection (`h_m`) would flatten it and lag the view at both ends.
//!   A clip shorter than its window is mirrored whole about each new end
//!   until it reaches, then trimmed, up to `MAX_SPANS` (8) clip lengths;
//!   frames at the same time are smoothed once; a clip shorter than 3σ / 8 is
//!   smoothed to its **chord**, the line through its first and last
//!   values, which is the reflected Gaussian's limit (the point-reflected
//!   extension is the chord plus a part odd about each end, periodic in
//!   twice the clip, so with zero mean, which a window 8 periods wide
//!   averages nearly away: the pure Gaussian passes 6e-16 of it, the
//!   lowered kernel's edge a little more). The choice is per clip, so it
//!   never makes a jump between frames.
//!   Without the limit, two frames a nanosecond apart at σ = 10 s were
//!   mirrored until the memory ran out.
//! * **Follow**: the Gaussian of the unwrapped heading at the frames'
//!   times.
//! * **Free**: at each frame, the weighted Karcher mean of `C` over the
//!   window, solved by Gauss–Newton (`T ← exp(Σ wᵢ vᵢ / Σ wᵢ) · T` with
//!   `vᵢ` the world-side log of `C(tᵢ) T⁻¹`) **iterated to convergence**
//!   (a step under 1e-10 rad, at most 32 steps). m4-plan 7.3 takes one
//!   step, and a second "where it is not exact enough": one step is 0.9°
//!   off at a 90° spread, and switching the number of steps on a threshold
//!   would make `T` jump where it switches. A fixed rule is continuous.
//! * Free's logs need a branch, and a window can hold several turns (a
//!   17 °/s pan at σ = 10 s spans ±510°). No log is continuous there: a
//!   relative rotation near 360° is near the identity, its axis set by
//!   the wobble, so a mean of logs (even unwrapped from frame to frame)
//!   jumps by up to 170° between frames. So each sample also carries its
//!   **integrated path**, `X(t) = ∫ ω dt` of the world rate (`RotationPath`,
//!   the rotation-vector form of 7.2's heading, which is `−X · Y` before
//!   the pull), which is continuous and never singular. Gauss–Newton
//!   starts from `T₀ = exp(X̂ − X) C`, `X̂` the Gaussian of `X`, and each
//!   sample enters by `p + λ(|p|) (v − p)`: `p` its integrated offset
//!   from the mean (`X(tᵢ) − X̂`, moved with each step), `v` its exact log
//!   on the branch nearest `p`, and `λ` 1 within 90° (`EXACT_REACH`), 0
//!   past 135°, a smoothstep between. So a window whose samples lie within
//!   90° of their mean (every handheld window the plan has in mind) gets
//!   the exact Karcher mean, a flip about one axis is smoothed into a
//!   slower turn exactly (the path and the logs agree), and a wide window
//!   averages its far samples by their path, as Follow does its heading:
//!   continuous at any σ. (By the path alone, `T₀`, the mean is off by
//!   second order in the spread, 0.4° at 90°, and leaves a fifth of the
//!   walk's shake.)
//! * The path is exact only about one axis. A window holding turns about
//!   several (take 009's flips at σ = 3 to 10 s) puts `X̂` hundreds of
//!   degrees from `X`, where `exp(X̂ − X) C` is no mean of anything and
//!   takes in the camera's own rate: Free turned faster than the camera
//!   there (10.9° a frame against its 9.4° at σ = 10). So Free's σ is
//!   **narrowed** per frame where the window's path spreads across two
//!   axes: with `λ₁ ≥ λ₂` the largest eigenvalues of the path's weighted
//!   covariance over the window (at σ), past `√(λ₁ λ₂) = s²`, `s` =
//!   `CROSS_SPREAD` (30°), σ is scaled by `s / (λ₁ λ₂)^¼`, then the scaled
//!   σ is smoothed by the same Gaussian so that it changes no faster than
//!   the window. A turn about one axis (a pan, a flip) has `λ₂ = 0` and is
//!   never narrowed; a pan with a wobble has a small `λ₂`. On take 009 at
//!   σ = 10 s Free then turns at most 4.6° a frame and changes its turn
//!   by 0.69° (Off: 9.4° and 4.4°); at σ = 1 s it is as before.
//! * **Cost**: each frame's mean takes a log per sample of its window per
//!   step, so a window of more than `MAX_WINDOW_SAMPLES` (256) reflected
//!   frames is averaged in blocks of consecutive frames (fixed per clip),
//!   each entering at its mean time, path and orientation with its
//!   count's weight: at most 256 per window whatever σ and the frame
//!   rate (a steady turn's Riemann sum is then off by 1.5e-7 rad). Free
//!   on take 009 (1907 frames, one thread): 0.13 s at σ = 1, 0.08 s at
//!   σ = 10 (0.7 s without the blocks). The frames' means are spread over
//!   the machine's threads (at most 8; each frame's depends on nothing
//!   but its window, so the result is the same).
//! * **Looked up** ([`StabilizedTrack`]): the smoothing is computed once
//!   over the whole source and interpolated between frames, and only at
//!   about [`STEPS_PER_SIGMA`] (20) instants per σ (Free: per narrowed σ),
//!   Follow's heading linearly and Free's `T` by slerp between them. A
//!   Gaussian average's second derivative is at most `0.74 A / σ²` for a
//!   motion of amplitude `A`, so that is off by at most `A · 2.3e-4`
//!   (0.003° measured, a pan with 10° to 17° of wobble at 120 fps; 0.007°
//!   for a 30° shake by the bound). Free's mean is not
//!   such an average where a sample entered by its path (λ < 1): `T₀`
//!   carries the frame's own `C`, and the path and the orientations
//!   don't commute, so `T` there takes in some of the camera's shake
//!   (a 9° roll at 1.75 Hz in a pan with σ = 10 s leaves 0.5° in `T`).
//!   Frames between two such means get their own, so the track is
//!   [`stabilize`]'s there. A 10-minute pan with a wobble, 4 threads:
//!   at 30 fps every mode under 0.4 s; at 120 fps Follow at σ = 10 s
//!   0.06 s (3.1 s every frame), Free 0.6 s at σ = 1 and 1 s at σ = 10
//!   (1.9 and 4.3 s), and 1.4 to 1.8 s at σ = 0.3 and 3, where the grid
//!   is the frames or most windows blend.
//! * Smoothing 0 is the camera itself: Follow's heading is the camera's
//!   and Free is Off.
//!
//! # Settings
//!
//! [`Settings`] is plain data (serde) for the project to hold;
//! [`Settings::check`] says whether its fields are in range. [`stabilize`]
//! never returns NaN: settings out of range give Off (and fail a debug
//! assertion), as does Lock at a non-finite reference time, and frames at
//! a non-finite time.

use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::ops::{Add, Mul, Sub};
use std::sync::{Arc, OnceLock};

use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};
use spherecut_sphere::spline;

use crate::fuse::{Fused, symmetric_eigen};
use crate::heading::{Heading, heading};

/// The longest smoothing time, seconds (m4-plan 7.3).
pub const MAX_SMOOTHING_S: f64 = 10.0;

/// The default smoothing time, seconds (m4-plan 7.3).
pub const DEFAULT_SMOOTHING_S: f64 = 1.0;

/// The window's half-width in σ (m4-plan 7.3: ±3σ).
const WINDOW_SIGMAS: f64 = 3.0;

/// Free's samples within this of the mean (by the integrated path) enter
/// its Karcher mean by their exact logs, radians (module docs).
const EXACT_REACH: f64 = FRAC_PI_2;

/// Free narrows its window where its integrated path spreads across two
/// axes by more than this, radians: the geometric mean of the spreads
/// along the two (module docs).
const CROSS_SPREAD: f64 = 30.0 * PI / 180.0;

/// Free's narrowed σ is at least this share of σ.
const MIN_NARROWING: f64 = 1e-3;

/// The most samples Free's Karcher mean takes per window; past it the
/// frames are averaged in blocks (module docs).
const MAX_WINDOW_SAMPLES: usize = 256;

/// Free's mean has converged when its step is under this, radians.
const KARCHER_TOL: f64 = 1e-10;

/// The most Gauss–Newton steps Free's mean takes.
const KARCHER_MAX_STEPS: usize = 32;

/// The most clip lengths the reflection reaches past each end; a clip
/// shorter than its window's reach over this is smoothed to its chord
/// (module docs).
const MAX_SPANS: f64 = 8.0;

/// The largest turn between successive samples of a [`CameraTrack`],
/// radians: a quarter turn. The heading and Free's path unwrap the track
/// sample to sample, which needs the steps under a half turn; a track
/// sampled too coarsely for that (30 Hz orientations of a fast flip, say)
/// is refused rather than unwrapped wrongly.
pub const MAX_TRACK_STEP: f64 = FRAC_PI_2;

/// The camera's orientation over time: world from rig at each sample
/// (m4-plan section 4), as fusion gives it through the camera's mount.
///
/// Its heading ([`crate::heading()`]) is computed once, when first asked
/// for ([`CameraTrack::heading`]), and kept, so that stabilising the same
/// track again with other settings doesn't pay for it again.
#[derive(Debug, Clone)]
pub struct CameraTrack {
    times: Vec<f64>,
    world_from_rig: Vec<DQuat>,
    heading: OnceLock<Heading>,
}

/// Two tracks are equal when their samples are; whether either has
/// computed its heading yet doesn't matter.
impl PartialEq for CameraTrack {
    fn eq(&self, other: &CameraTrack) -> bool {
        self.times == other.times && self.world_from_rig == other.world_from_rig
    }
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
    /// A sample turned [`MAX_TRACK_STEP`] or more from the one before it:
    /// the track is sampled too coarsely to unwrap.
    #[error("sample {0} is a quarter turn or more from the one before it")]
    TooFarApart(usize),
}

impl CameraTrack {
    /// From the samples' times (seconds, increasing) and `C = R_wr` at
    /// each, normalised.
    ///
    /// # Errors
    ///
    /// When there are no samples, the lengths differ, a time or an
    /// orientation is not finite (or an orientation is zero), the times
    /// don't increase, or two successive samples are [`MAX_TRACK_STEP`]
    /// or more apart.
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
        let world_from_rig: Vec<DQuat> =
            world_from_rig.into_iter().map(|q| q.normalize()).collect();
        for (i, w) in world_from_rig.windows(2).enumerate() {
            // Not `!(.. < ..)`: the samples are finite and unit here.
            if spline::log(w[1] * w[0].inverse()).length() >= MAX_TRACK_STEP {
                return Err(TrackError::TooFarApart(i + 1));
            }
        }
        Ok(CameraTrack {
            times,
            world_from_rig,
            heading: OnceLock::new(),
        })
    }

    /// The camera's heading ([`crate::heading()`], m4-plan 7.2), computed
    /// on the first call and kept.
    pub fn heading(&self) -> &Heading {
        self.heading.get_or_init(|| heading(self))
    }

    /// The first and last samples' stamps, seconds: the span [`at`]
    /// interpolates within (it holds the end values outside it).
    ///
    /// [`at`]: CameraTrack::at
    pub fn span(&self) -> (f64, f64) {
        (self.times[0], self.times[self.times.len() - 1])
    }

    /// From a fusion's `R_wb` through the mount it was fused with
    /// ([`Fused::mount`]): `C = R_wb · M⁻¹`. (One mount, so the two can't
    /// disagree.)
    ///
    /// # Errors
    ///
    /// As [`CameraTrack::new`], which a [`Fused`] from [`crate::fuse()`]
    /// passes (its samples are 1 ms apart, a quarter turn in which is
    /// 250 turns a second).
    pub fn from_fused(fused: &Fused) -> Result<CameraTrack, TrackError> {
        CameraTrack::new(fused.times.clone(), fused.world_from_rig())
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
/// `reference_time` where Lock takes its heading (finite; Lock with a
/// non-finite one gives Off and fails a debug assertion, where it would
/// otherwise silently hold the track's first heading). One `S` per frame,
/// in the order given; frames at the same time get the same `S`. Settings
/// out of range ([`Settings::check`]) give Off, as does a frame at a
/// non-finite time.
///
/// **Pass every frame of the source media**, never a trimmed range or one
/// frame at a time. Follow and Free smooth over exactly the frames given,
/// reflected about the first and last of them (module docs), so `S` at a
/// frame depends on which other frames are in the call: frame 600 of a
/// walk is 6° to 9° different stabilised with the clip's other frames or
/// with only frames 600 to 1199, and one frame alone is only levelled
/// (Follow) or not turned at all (Free). Lock is the same either way.
/// Playback, export and the audio take `S` from one [`StabilizedTrack`] of
/// the whole source instead, which looks it up at any time.
///
/// Every frame's `S` is computed exactly here (the reference
/// [`StabilizedTrack`] is held to). The cost is Lock's and Follow's
/// heading once per track (kept, [`CameraTrack::heading`]), then per
/// frame: Follow a sum over its window's frames, Free a Karcher mean over
/// at most 256 samples of it (module docs, "Cost"), the means over the
/// machine's threads: a 10-minute clip at 120 fps takes 2 to 4 s in Free
/// on 4 threads and 3 s in Follow at σ = 10 s. [`StabilizedTrack`]
/// computes the smoothing at about 20 instants per σ and interpolates,
/// up to 50 times faster at high frame rates and wide σ.
pub fn stabilize(
    camera: &CameraTrack,
    frame_times: &[f64],
    reference_time: f64,
    settings: &Settings,
) -> Vec<DQuat> {
    let mut out = vec![DQuat::IDENTITY; frame_times.len()];
    // The finite frames, in time order.
    let mut order: Vec<usize> = (0..frame_times.len())
        .filter(|&i| frame_times[i].is_finite())
        .collect();
    order.sort_by(|&a, &b| frame_times[a].total_cmp(&frame_times[b]));
    // Frames at the same time are smoothed once: `times` holds each time
    // once, and `slot` says which of them each frame in `order` is.
    let mut times: Vec<f64> = Vec::with_capacity(order.len());
    let slot: Vec<usize> = order
        .iter()
        .map(|&i| {
            let t = frame_times[i];
            if times.last() != Some(&t) {
                times.push(t);
            }
            times.len() - 1
        })
        .collect();
    let target = Target::new(camera, &times, reference_time, settings, false);
    if matches!(target, Target::Off) {
        return out;
    }
    for (&i, &k) in order.iter().zip(&slot) {
        out[i] = target.s(settings, k, camera.at(times[k]));
    }
    out
}

/// What a mode holds at the frames, from which `S` at a frame follows
/// with the camera's `C` there.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    /// `S = I`: Off, bad settings, or Lock at a non-finite reference.
    Off,
    /// `S = L · C`, `L = R_y(h₀ + offset)`.
    Lock(DQuat),
    /// The smoothed heading `h_s` at each frame: `S = R_y(h_s) · C`,
    /// capped and turned by the offset.
    Follow(Vec<f64>),
    /// `T` at each frame: `S = T⁻¹ · C`, capped and turned by the offset.
    Free(Vec<DQuat>),
}

impl Target {
    /// The mode's target at the frames' `times` (sorted, distinct,
    /// finite), every frame's smoothing computed, or with `sparse` only
    /// about [`STEPS_PER_SIGMA`] per σ and the rest interpolated.
    fn new(
        camera: &CameraTrack,
        times: &[f64],
        reference_time: f64,
        settings: &Settings,
        sparse: bool,
    ) -> Target {
        if let Err(e) = settings.check() {
            debug_assert!(false, "{e}");
            return Target::Off;
        }
        if times.is_empty() {
            return Target::Off;
        }
        let sigma = settings.smoothing_s;
        match settings.mode {
            Mode::Off => Target::Off,
            Mode::Lock => {
                if !reference_time.is_finite() {
                    debug_assert!(false, "Lock's reference time is {reference_time}");
                    return Target::Off;
                }
                let h0 = camera.heading().at(reference_time) + settings.heading_offset;
                Target::Lock(DQuat::from_rotation_y(h0))
            }
            Mode::Follow => {
                let h = camera.heading();
                let raw: Vec<f64> = times.iter().map(|&t| h.at(t)).collect();
                let at = grid(times, sparse, |_| sigma / STEPS_PER_SIGMA);
                let smoothed = smooth_at(times, &raw, sigma, &at);
                Target::Follow(fill(times, &at, &smoothed, |a, b, f| a + (b - a) * f))
            }
            Mode::Free => {
                let path = RotationPath::new(camera);
                let x: Vec<DVec3> = times.iter().map(|&t| path.at(t)).collect();
                let c: Vec<DQuat> = times.iter().map(|&t| camera.at(t)).collect();
                Target::Free(smooth_free(times, &x, &c, sigma, sparse))
            }
        }
    }

    /// `S` at frame `k` of the times the target was made at, whose `C`
    /// is `c`.
    fn s(&self, settings: &Settings, k: usize, c: DQuat) -> DQuat {
        match self {
            Target::Off => DQuat::IDENTITY,
            Target::Lock(l) => (*l * c).normalize(),
            Target::Follow(h) => finish(settings, DQuat::from_rotation_y(h[k]) * c),
            Target::Free(t) => finish(settings, t[k].inverse() * c),
        }
    }
}

/// The mode's correction `s` capped ([`Settings::max_correction`]), then
/// turned by the heading offset.
fn finish(settings: &Settings, s: DQuat) -> DQuat {
    let s = match settings.max_correction {
        Some(m) => cap(s, m),
        None => s,
    };
    (DQuat::from_rotation_y(settings.heading_offset) * s).normalize()
}

/// How many instants per σ [`StabilizedTrack`] computes the smoothing at
/// (the narrowed σ in Free); between them it interpolates. The smoothed
/// heading or orientation is a Gaussian average, whose second derivative
/// is at most `0.74 A / σ²` for a motion of amplitude `A` (at any
/// frequency), so a linear or slerp interpolation over `σ / 20` is off by
/// at most `A · 2.3e-4`: 0.007° for a 30° shake.
pub const STEPS_PER_SIGMA: f64 = 20.0;

/// The frames (indices into `times`, sorted) to compute a smoothing at:
/// every one, or with `sparse` the first, the last, and between them as
/// few as keep each gap within `spacing(k)` seconds, `k` the gap's first
/// (a gap is never shorter than the frames' own).
fn grid(times: &[f64], sparse: bool, spacing: impl Fn(usize) -> f64) -> Vec<usize> {
    let n = times.len();
    if !sparse || n < 3 {
        return (0..n).collect();
    }
    let mut at = vec![0];
    let mut last = 0;
    for k in 1..n - 1 {
        if times[k + 1] - times[last] > spacing(last) {
            at.push(k);
            last = k;
        }
    }
    at.push(n - 1);
    at
}

/// The values at every frame from those at the frames `at` (sorted,
/// holding the first and the last): `mix(a, b, f)` a fraction `f` of the
/// way from the value before to the one after, by time.
fn fill<V: Copy>(
    times: &[f64],
    at: &[usize],
    values: &[V],
    mix: impl Fn(V, V, f64) -> V,
) -> Vec<V> {
    if at.len() == times.len() {
        return values.to_vec();
    }
    let mut out = Vec::with_capacity(times.len());
    for (j, w) in at.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        out.push(values[j]);
        for k in a + 1..b {
            let f = (times[k] - times[a]) / (times[b] - times[a]);
            out.push(mix(values[j], values[j + 1], f));
        }
    }
    out.push(values[at.len() - 1]);
    out
}

/// The shortest-path slerp from `a` to `b`.
fn slerp(a: DQuat, b: DQuat, f: f64) -> DQuat {
    (a * spline::exp(spline::log(a.inverse() * b) * f)).normalize()
}

/// A clip's stabilisation, computed once over every frame of its source
/// and looked up at any time: what playback, the export, the audio's
/// block edges and `frame --stabilize` all take `S` from, so that each
/// sees the same `S` at the same instant whatever range it shows.
///
/// [`StabilizedTrack::new`] takes the whole source's frames, as
/// [`stabilize`] must be given them, and smooths over them once;
/// [`StabilizedTrack::at`] gives `S(t)` at any time from the mode's
/// target there (Lock's fixed turn, Follow's smoothed heading or Free's
/// `T`, interpolated between frames) and the camera's own `C(t)`. At a
/// frame's time it is [`stabilize`]'s `S` for that frame, to within the
/// interpolation of [`STEPS_PER_SIGMA`]. It holds the track it was made
/// from (shared, [`Arc`]), is `Send` and `Sync`, and is made again only
/// when the settings change.
///
/// # Cost
///
/// Seconds for a 10-minute clip, interactive only at low frame rates and
/// narrow σ (module docs, "Looked up"): Lock and Follow under 0.2 s, Free
/// 0.15 to 0.4 s at 30 fps and 0.6 to 1.8 s at 120 fps on 4 threads. The
/// app makes it off the UI thread, keeps showing the last one until the
/// new one is ready, and makes it again only when the settings change.
#[derive(Debug, Clone)]
pub struct StabilizedTrack {
    camera: Arc<CameraTrack>,
    settings: Settings,
    /// The source's frames, sorted, distinct and finite.
    times: Vec<f64>,
    target: Target,
    outside: usize,
}

impl StabilizedTrack {
    /// The stabilisation of `camera` over `frame_times`, **every frame of
    /// the source media** on the camera track's clock (any order; repeats
    /// and non-finite times are left out), with Lock's heading at
    /// `reference_time` (finite) and `settings` (out of range, Off, and a
    /// debug assertion, as [`stabilize`]).
    pub fn new(
        camera: Arc<CameraTrack>,
        frame_times: &[f64],
        reference_time: f64,
        settings: &Settings,
    ) -> StabilizedTrack {
        let mut times: Vec<f64> = frame_times
            .iter()
            .copied()
            .filter(|t| t.is_finite())
            .collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        let (first, last) = camera.span();
        let outside = times.iter().filter(|&&t| t < first || t > last).count();
        let target = Target::new(&camera, &times, reference_time, settings, true);
        StabilizedTrack {
            camera,
            settings: *settings,
            times,
            target,
            outside,
        }
    }

    /// `S(t)`, display from rig, at any time on the camera track's clock:
    /// the mode's target interpolated between the source's frames (held
    /// before the first and after the last) against `C(t)`. `I` at a
    /// non-finite `t`, as [`stabilize`] gives such a frame.
    pub fn at(&self, t: f64) -> DQuat {
        if !t.is_finite() || matches!(self.target, Target::Off) {
            return DQuat::IDENTITY;
        }
        let c = self.camera.at(t);
        let n = self.times.len();
        let i = self.times.partition_point(|&s| s <= t);
        let (k, f) = if i == 0 {
            (0, 0.0)
        } else if i >= n {
            (n - 1, 0.0)
        } else {
            let k = i - 1;
            (k, (t - self.times[k]) / (self.times[k + 1] - self.times[k]))
        };
        let s = &self.settings;
        match &self.target {
            Target::Off => DQuat::IDENTITY,
            Target::Lock(l) => (*l * c).normalize(),
            Target::Follow(h) => {
                let hk = if f > 0.0 {
                    h[k] + (h[k + 1] - h[k]) * f
                } else {
                    h[k]
                };
                finish(s, DQuat::from_rotation_y(hk) * c)
            }
            Target::Free(tq) => {
                let tk = if f > 0.0 {
                    slerp(tq[k], tq[k + 1], f)
                } else {
                    tq[k]
                };
                finish(s, tk.inverse() * c)
            }
        }
    }

    /// The settings it was made with.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The camera track it stabilises.
    pub fn camera(&self) -> &Arc<CameraTrack> {
        &self.camera
    }

    /// The source's frames it was made over: sorted, each time once.
    pub fn frame_times(&self) -> &[f64] {
        &self.times
    }

    /// How many of those frames lie outside the camera track's span
    /// ([`CameraTrack::span`]), where `C` is only held at its end value:
    /// 0 when the frames are on the track's clock. Frame times on another
    /// clock (a video's pts seconds, tens of seconds from the IMU's on
    /// the X5) put most or all of them outside, and `S` there is
    /// plausible-looking but wrong; a caller reports this rather than
    /// show it.
    pub fn frames_outside(&self) -> usize {
        self.outside
    }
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

/// What 7.3's smoothing averages: a heading (f64) or a rotation path
/// (`DVec3`), each a vector space.
trait Smoothable: Copy + Add<Output = Self> + Sub<Output = Self> + Mul<f64, Output = Self> {}

impl Smoothable for f64 {}

impl Smoothable for DVec3 {}

/// `times` (sorted) and `values` extended by `reach` past each end by
/// point reflection (module docs): the clip mirrored in time about each
/// end, each value `v` reflected through the end's `e` by `reflect(e,
/// v)`, again about the new ends while it is short of `reach`, then
/// trimmed to `reach` past the first and last times. A sample at an end's
/// own time is not mirrored (it would land on the end again).
///
/// Each pass mirrors the whole clip, so its span triples and the loop
/// ends after at most `log₃(2 MAX_SPANS + 1) + 1` passes for `reach` up
/// to [`MAX_SPANS`] clip lengths ([`smooth`] and [`smooth_free`] take the
/// chord past that, m4-plan 7.3's limit), whatever the frames' spacing or
/// repeats; the result holds at most `2 MAX_SPANS + 1` times the samples.
/// (Mirroring only the samples within reach could add none when a repeat
/// sat on the end, and grew the arrays without end.)
fn reflected<V: Copy>(
    times: &[f64],
    values: &[V],
    reach: f64,
    reflect: impl Fn(V, V) -> V,
) -> (Vec<f64>, Vec<V>) {
    let (start, end) = (times[0] - reach, times[times.len() - 1] + reach);
    let mut t = times.to_vec();
    let mut v = values.to_vec();
    loop {
        let n = t.len();
        let (t0, tn) = (t[0], t[n - 1]);
        // A clip of one instant has nothing to mirror.
        if tn <= t0 || (t0 <= start && tn >= end) {
            break;
        }
        let mut nt = Vec::with_capacity(3 * n);
        let mut nv = Vec::with_capacity(3 * n);
        if t0 > start {
            for m in (0..n).rev().filter(|&m| t[m] > t0) {
                nt.push(2.0 * t0 - t[m]);
                nv.push(reflect(v[0], v[m]));
            }
        }
        nt.extend_from_slice(&t);
        nv.extend_from_slice(&v);
        if tn < end {
            for m in (0..n).rev().filter(|&m| t[m] < tn) {
                nt.push(2.0 * tn - t[m]);
                nv.push(reflect(v[n - 1], v[m]));
            }
        }
        t = nt;
        v = nv;
    }
    // Trimmed to the reach.
    let lo = t.partition_point(|&s| s < start);
    let hi = t.partition_point(|&s| s <= end);
    (t[lo..hi].to_vec(), v[lo..hi].to_vec())
}

/// The window of `times` (sorted) around `t`: the indices within 3σ.
fn window(times: &[f64], t: f64, sigma: f64) -> std::ops::Range<usize> {
    let reach = WINDOW_SIGMAS * sigma;
    let lo = times.partition_point(|&s| s < t - reach);
    let hi = times.partition_point(|&s| s <= t + reach);
    lo..hi
}

/// The line through the first and last of `values` at `times` (sorted)
/// when the clip is too short against σ to reflect (under 3σ /
/// [`MAX_SPANS`]): what the reflected Gaussian tends to as σ grows (module
/// docs). `values` themselves when every frame is at one instant.
fn chord<V: Smoothable>(times: &[f64], values: &[V], sigma: f64) -> Option<Vec<V>> {
    let n = times.len();
    let (t0, span) = (times[0], times[n - 1] - times[0]);
    if span <= 0.0 {
        return Some(values.to_vec());
    }
    if WINDOW_SIGMAS * sigma <= MAX_SPANS * span {
        return None;
    }
    let (v0, rise) = (values[0], values[n - 1] - values[0]);
    Some(
        times
            .iter()
            .map(|&t| v0 + rise * ((t - t0) / span))
            .collect(),
    )
}

/// m4-plan 7.3's zero-phase Gaussian of `values` at the frames' `times`
/// (sorted), edges by point reflection; a clip shorter than 3σ /
/// [`MAX_SPANS`] is smoothed to its chord, the line through its ends
/// (module docs). The tests' form of [`smooth_at`].
#[cfg(test)]
fn smooth<V: Smoothable>(times: &[f64], values: &[V], sigma: f64) -> Vec<V> {
    let all: Vec<usize> = (0..times.len()).collect();
    smooth_at(times, values, sigma, &all)
}

/// [`smooth`] at the frames `at` (indices into `times`) only, still over
/// every frame.
fn smooth_at<V: Smoothable>(times: &[f64], values: &[V], sigma: f64, at: &[usize]) -> Vec<V> {
    let n = times.len();
    if sigma == 0.0 || n < 2 {
        return at.iter().map(|&k| values[k]).collect();
    }
    if let Some(chord) = chord(times, values, sigma) {
        return at.iter().map(|&k| chord[k]).collect();
    }
    let reach = WINDOW_SIGMAS * sigma;
    let (et, ev) = reflected(times, values, reach, |e, v| e * 2.0 - v);
    at.iter()
        .map(|&k| {
            let (t, v) = (times[k], values[k]);
            let (mut sum, mut wsum) = (v * 0.0, 0.0);
            for m in window(&et, t, sigma) {
                let w = kernel(et[m] - t, sigma);
                sum = sum + (ev[m] - v) * w;
                wsum += w;
            }
            // The centre's own weight is 1 − exp(−4.5), so wsum > 0.
            v + sum * (1.0 / wsum)
        })
        .collect()
}

/// Free's target `T` at each of the frames' `times` (sorted), from the
/// camera's integrated rotation `x` and orientation `c` there (module
/// docs): per frame, the window narrowed where its path spreads across
/// axes, the Gaussian of `x` gives `T₀ = exp(x̂ − x) C`, and Gauss–Newton
/// from it solves the weighted Karcher condition with each sample's log
/// taken exactly within [`EXACT_REACH`] of the mean and blended to its
/// integrated offset past it; a window of more than
/// [`MAX_WINDOW_SAMPLES`] frames is averaged over blocks of frames. With
/// `sparse`, the narrowed σ is computed at [`STEPS_PER_SIGMA`] instants
/// per σ and the mean at as many per narrowed σ, each interpolated
/// between ([`StabilizedTrack`]).
fn smooth_free(times: &[f64], x: &[DVec3], c: &[DQuat], sigma: f64, sparse: bool) -> Vec<DQuat> {
    smooth_free_with(times, x, c, sigma, true, sparse)
}

/// [`smooth_free`], with the narrowing (module docs) or, for the tests'
/// control, without it.
fn smooth_free_with(
    times: &[f64],
    x: &[DVec3],
    c: &[DQuat],
    sigma: f64,
    narrowing: bool,
    sparse: bool,
) -> Vec<DQuat> {
    if sigma == 0.0 || times.len() < 2 {
        return c.to_vec();
    }
    let start = |xs: DVec3, x: DVec3, c: DQuat| (spline::exp(xs - x) * c).normalize();
    if let Some(chord) = chord(times, x, sigma) {
        return chord
            .iter()
            .zip(x)
            .zip(c)
            .map(|((&xs, &x), &c)| start(xs, x, c))
            .collect();
    }
    let reach = WINDOW_SIGMAS * sigma;
    let (et, ex) = reflected(times, x, reach, |e, v| e * 2.0 - v);
    let (_, ec) = reflected(times, c, reach, |e, q| (e * q.inverse() * e).normalize());
    let b = Blocks::new(&et, &ex, &ec, reach);
    // The narrowed σ, itself smoothed so that it changes no faster than
    // the window does.
    let narrow: Vec<f64> = if narrowing {
        let raw: Vec<f64> = times.iter().map(|&t| narrowed(&b, t, sigma)).collect();
        let at = grid(times, sparse, |_| sigma / STEPS_PER_SIGMA);
        let smoothed = smooth_at(times, &raw, sigma, &at);
        fill(times, &at, &smoothed, |a, b, f| a + (b - a) * f)
            .into_iter()
            .map(|s| s.clamp(MIN_NARROWING * sigma, sigma))
            .collect()
    } else {
        vec![sigma; times.len()]
    };
    // Free's mean at frame k, and whether any sample of its window
    // entered by its path (λ < 1), where the mean takes in the frame's own
    // shake through T₀ (the path and the orientations don't commute), so
    // that it is not smooth between frames and is not interpolated.
    let mean_at = |k: usize| -> (DQuat, bool) {
        let (t, xt, ct, sigma) = (times[k], x[k], c[k], narrow[k]);
        let range = window(&b.t, t, sigma);
        let w: Vec<f64> = b.t[range.clone()]
            .iter()
            .zip(&b.n[range.clone()])
            .map(|(&s, &n)| kernel(s - t, sigma) * n)
            .collect();
        let (wx, wc) = (&b.x[range.clone()], &b.c[range]);
        let wsum: f64 = w.iter().sum();
        if wsum <= 0.0 {
            // A window narrower than the frames' (or blocks') spacing.
            return (ct, true);
        }
        // The path's Gaussian (at the narrowed σ), about the frame's
        // own value.
        let xs = xt
            + wx.iter()
                .zip(&w)
                .map(|(&xm, &wm)| (xm - xt) * wm)
                .sum::<DVec3>()
                / wsum;
        let t0 = start(xs, xt, ct);
        // T and where the integrated path puts it, moved together.
        let (mut mean, mut centre) = (t0, xs);
        let mut blended = false;
        for _ in 0..KARCHER_MAX_STEPS {
            let inv = mean.inverse();
            let mut sum = DVec3::ZERO;
            for ((&xm, &cm), &wm) in wx.iter().zip(wc).zip(&w) {
                if wm == 0.0 {
                    continue;
                }
                let p = xm - centre;
                let lam = exactness(p.length());
                blended |= lam < 1.0;
                let z = if lam > 0.0 {
                    p + (branch_near(spline::log(cm * inv), p) - p) * lam
                } else {
                    p
                };
                sum += z * wm;
            }
            let step = sum / wsum;
            mean = (spline::exp(step) * mean).normalize();
            centre += step;
            if step.length() < KARCHER_TOL {
                break;
            }
        }
        (mean, blended)
    };
    // Every frame's mean, or with `sparse` those on the grid and the
    // frames between two whose means came from exact logs alone, which
    // are interpolated.
    let at = grid(times, sparse, |k| narrow[k] / STEPS_PER_SIGMA);
    let on_grid = par_map(&at, &mean_at);
    if at.len() == times.len() {
        return on_grid.into_iter().map(|(m, _)| m).collect();
    }
    let blended = |j: usize| on_grid[j].1 || on_grid[j + 1].1;
    let between: Vec<usize> = at
        .windows(2)
        .enumerate()
        .filter(|&(j, _)| blended(j))
        .flat_map(|(_, w)| w[0] + 1..w[1])
        .collect();
    let mut own = par_map(&between, &|k| mean_at(k).0).into_iter();
    let mut out = Vec::with_capacity(times.len());
    for (j, w) in at.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let (ma, mb) = (on_grid[j].0, on_grid[j + 1].0);
        out.push(ma);
        for k in a + 1..b {
            out.push(if blended(j) {
                own.next().unwrap_or(ma)
            } else {
                slerp(ma, mb, (times[k] - times[a]) / (times[b] - times[a]))
            });
        }
    }
    out.push(on_grid[at.len() - 1].0);
    out
}

/// `f` of each of `items`, in order, spread over the machine's threads
/// (at most 8, in contiguous runs) when there are enough of them to be
/// worth it. Each result depends on its item alone, so the threads
/// change nothing but the time.
fn par_map<R: Send>(items: &[usize], f: &(impl Fn(usize) -> R + Sync)) -> Vec<R> {
    const MIN_PER_THREAD: usize = 64;
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(8)
        .min(items.len() / MIN_PER_THREAD)
        .max(1);
    if threads == 1 {
        return items.iter().map(|&k| f(k)).collect();
    }
    let chunk = items.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let handles: Vec<_> = items
            .chunks(chunk)
            .map(|run| scope.spawn(move || run.iter().map(|&k| f(k)).collect::<Vec<R>>()))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| match h.join() {
                Ok(v) => v,
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    })
}

/// Free's samples (the reflected frames) in blocks of consecutive ones, so
/// that no window holds more than [`MAX_WINDOW_SAMPLES`] of them (module
/// docs): each block's mean time, path and orientation and its count. One
/// frame a block when the windows are small enough, which is then exactly
/// the frames.
struct Blocks {
    t: Vec<f64>,
    x: Vec<DVec3>,
    c: Vec<DQuat>,
    n: Vec<f64>,
}

impl Blocks {
    fn new(et: &[f64], ex: &[DVec3], ec: &[DQuat], reach: f64) -> Blocks {
        // The most samples any window 2 × reach wide holds.
        let (mut most, mut lo) = (0, 0);
        for hi in 0..et.len() {
            while et[hi] - et[lo] > 2.0 * reach {
                lo += 1;
            }
            most = most.max(hi + 1 - lo);
        }
        let size = most.div_ceil(MAX_WINDOW_SAMPLES).max(1);
        if size == 1 {
            return Blocks {
                t: et.to_vec(),
                x: ex.to_vec(),
                c: ec.to_vec(),
                n: vec![1.0; et.len()],
            };
        }
        let mut b = Blocks {
            t: Vec::new(),
            x: Vec::new(),
            c: Vec::new(),
            n: Vec::new(),
        };
        for ((t, x), c) in et.chunks(size).zip(ex.chunks(size)).zip(ec.chunks(size)) {
            let k = t.len() as f64;
            let mid = c[c.len() / 2];
            let inv = mid.inverse();
            let v: DVec3 = c.iter().map(|&q| spline::log(q * inv)).sum::<DVec3>() / k;
            b.t.push(t.iter().sum::<f64>() / k);
            b.x.push(x.iter().copied().sum::<DVec3>() / k);
            b.c.push((spline::exp(v) * mid).normalize());
            b.n.push(k);
        }
        b
    }
}

/// Free's `σ` at the frame at `t` (module docs): `σ` itself unless the
/// window's integrated path spreads across two axes, the root of the
/// product of its weighted covariance's two largest eigenvalues, by more
/// than [`CROSS_SPREAD`] squared, and narrowed by the root of the ratio
/// past it. The covariance is a weighted sum over the window, so this is
/// continuous in `t`.
fn narrowed(b: &Blocks, t: f64, sigma: f64) -> f64 {
    let range = window(&b.t, t, sigma);
    let origin = b.x[range.start];
    let (mut wsum, mut sum, mut outer) = (0.0, DVec3::ZERO, glam::DMat3::ZERO);
    for ((&s, &x), &n) in b.t[range.clone()]
        .iter()
        .zip(&b.x[range.clone()])
        .zip(&b.n[range])
    {
        let w = kernel(s - t, sigma) * n;
        let d = x - origin;
        wsum += w;
        sum += d * w;
        outer += glam::DMat3::from_cols(d * d.x, d * d.y, d * d.z) * w;
    }
    if wsum <= 0.0 {
        return sigma;
    }
    let mean = sum / wsum;
    let cov =
        outer * (1.0 / wsum) - glam::DMat3::from_cols(mean * mean.x, mean * mean.y, mean * mean.z);
    let (values, _) = symmetric_eigen(cov);
    let mut v = values.to_array();
    v.sort_by(f64::total_cmp);
    let area = (v[2].max(0.0) * v[1].max(0.0)).sqrt();
    let limit = CROSS_SPREAD * CROSS_SPREAD;
    if area <= limit {
        sigma
    } else {
        sigma * (limit / area).sqrt()
    }
}

/// How much a sample `r` radians (by the integrated path) from Free's
/// mean enters by its exact log: 1 within [`EXACT_REACH`], 0 past 1.5
/// times it, a smoothstep between.
fn exactness(r: f64) -> f64 {
    let u = ((1.5 * EXACT_REACH - r) / (0.5 * EXACT_REACH)).clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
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

/// The camera's rotation, integrated in the world: `X(t) = ∫ ω dt` for the
/// world rate `ω` of `C`, at each sample of its track (module docs), from
/// 0 at the first; the step between samples is the world increment's log,
/// `log(C_{k+1} C_k⁻¹)`, exact for a rate constant over the step and
/// linear between samples as [`CameraTrack::at`]'s slerp is. Successive
/// samples must be under π apart, which [`CameraTrack::new`] makes sure
/// of ([`MAX_TRACK_STEP`]).
struct RotationPath {
    times: Vec<f64>,
    values: Vec<DVec3>,
}

impl RotationPath {
    fn new(camera: &CameraTrack) -> RotationPath {
        let c = camera.orientations();
        let mut values = Vec::with_capacity(c.len());
        let mut x = DVec3::ZERO;
        values.push(x);
        for w in c.windows(2) {
            x += spline::log(w[1] * w[0].inverse());
            values.push(x);
        }
        RotationPath {
            times: camera.times().to_vec(),
            values,
        }
    }

    /// `X(t)`, linear between samples, held at the ends (a NaN `t` gives
    /// the first), as [`CameraTrack::at`].
    fn at(&self, t: f64) -> DVec3 {
        let i = self.times.partition_point(|&s| s <= t);
        if i == 0 {
            return self.values[0];
        }
        let k = i - 1;
        if k + 1 >= self.times.len() {
            return self.values[k];
        }
        let f = (t - self.times[k]) / (self.times[k + 1] - self.times[k]);
        self.values[k] + (self.values[k + 1] - self.values[k]) * f
    }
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
        let cam = track(1.0, 0.01, |t| DQuat::from_rotation_x(t * t));
        let times = [0.5, f64::NAN, 0.2];
        let s = stabilize(&cam, &times, 0.0, &settings(Mode::Free, 1.0));
        assert_eq!(s[1], DQuat::IDENTITY);
        assert!(angle(s[0]) > 0.0 && s[0].is_finite());
        assert!(stabilize(&cam, &[], 0.0, &settings(Mode::Free, 1.0)).is_empty());
    }

    /// Lock at a NaN reference time gives Off, not the first heading.
    #[test]
    #[cfg(not(debug_assertions))]
    fn lock_at_no_reference_time_is_off() {
        let cam = track(3.0, 0.01, |t| Ypr::new(0.3 * t, 0.1, 0.0).to_quat());
        let s = stabilize(&cam, &[1.0, 2.0], f64::NAN, &settings(Mode::Lock, 1.0));
        assert_eq!(s, vec![DQuat::IDENTITY; 2]);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "reference time is NaN")]
    fn lock_at_no_reference_time_fails_a_debug_assertion() {
        let cam = track(3.0, 0.01, |t| Ypr::new(0.3 * t, 0.1, 0.0).to_quat());
        stabilize(&cam, &[1.0, 2.0], f64::NAN, &settings(Mode::Lock, 1.0));
    }

    /// Frames at the same time (or a hair apart) at an end of the clip,
    /// when the reach left over is not a multiple of their spacing: Follow
    /// and Free finish (the reflection mirrored only the samples within
    /// reach, and a repeat on the end kept it from moving while the arrays
    /// tripled, until the memory ran out), the repeats get the same `S`,
    /// and the reflection's arrays stay within `2 MAX_SPANS + 1` times
    /// the frames.
    #[test]
    fn repeated_frames_finish() {
        let cam = track(10.0, 1e-3, |t| {
            Ypr::new(0.4 * t, 0.2 * (3.0 * t).sin(), 0.1 * (2.0 * t).cos()).to_quat()
        });
        let mut ten: Vec<f64> = (0..10).map(|i| 2.0 + i as f64 / 30.0).collect();
        ten.push(2.0);
        for (times, sigmas) in [
            (ten.clone(), vec![0.2, 0.5]),
            (vec![4.0, 5.0, 5.0, 5.0 + 1e-12], vec![1.0]),
        ] {
            for sigma in sigmas {
                for mode in [Mode::Follow, Mode::Free] {
                    let s = stabilize(&cam, &times, 0.0, &settings(mode, sigma));
                    assert!(s.iter().all(|q| q.is_finite()));
                    for (i, j) in [(0, times.len() - 1), (1, 2)] {
                        if times[i] == times[j] {
                            assert_eq!(s[i], s[j], "{mode:?} {sigma}");
                        }
                    }
                }
                // The reflection itself, given the repeats.
                let mut sorted = times.clone();
                sorted.sort_by(f64::total_cmp);
                let (et, _) = reflected(&sorted, &sorted, 3.0 * sigma, |e, v| 2.0 * e - v);
                let n = sorted.len();
                assert!(
                    et.len() <= (2.0 * MAX_SPANS) as usize * n + n,
                    "{}",
                    et.len()
                );
                assert!(et.windows(2).all(|w| w[0] <= w[1]));
                let (first, last) = (sorted[0], sorted[n - 1]);
                if last - first > 0.0 {
                    assert!(et[0] - (first - 3.0 * sigma) < (last - first));
                    assert!((last + 3.0 * sigma) - et[et.len() - 1] < (last - first));
                }
            }
        }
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
            let s = smooth(&times, &line, sigma);
            for (a, b) in s.iter().zip(&line) {
                assert!((a - b).abs() < 1e-9, "{sigma}: {a} {b}");
            }
        }
        // A 1 Hz sway at σ = 0.5 s: the Gaussian's gain exp(−(2π f σ)² / 2)
        // is 0.7 %; the kernel's lowered tail makes it a little more.
        let sway: Vec<f64> = times.iter().map(|t| (TAU * t).sin()).collect();
        let s = smooth(&times, &sway, 0.5);
        let mid = s[150..450].iter().fold(0.0f64, |m, v| m.max(v.abs()));
        assert!(mid < 0.02, "{mid}");
    }

    /// Free's mean against an independent one: the principal weighted
    /// Karcher mean iterated to convergence, on windows whose spread is
    /// under 90°, and a constant-rate turn kept to the ends.
    #[test]
    fn free_is_the_karcher_mean() {
        let f = |k: f64, t: f64| {
            Ypr::new(
                k * 0.8 * (0.7 * t).sin(),
                k * 0.5 * (1.3 * t).cos(),
                k * 0.4 * (2.1 * t).sin(),
            )
            .to_quat()
        };
        let times = frames(6.0, 30.0);
        let sigma = 0.5;
        // The worst gap from the Karcher mean, degrees, at amplitude k.
        let gap = |k: f64| {
            let c: Vec<DQuat> = times.iter().map(|&t| f(k, t)).collect();
            let got = free_mean(&times, &c, sigma);
            let mut worst: f64 = 0.0;
            for n in (45..=135).step_by(5) {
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
                worst = worst.max(angle(mean.inverse() * got[n]) / DEG);
            }
            worst
        };
        let (g1, g2, g4) = (gap(1.0), gap(0.5), gap(0.25));
        for (k, g) in [(1.0, g1), (0.5, g2), (0.25, g4)] {
            assert!(g < 1e-7, "{k}: {g}°");
        }
        // A constant rate about any axis is its own mean, to the ends; at
        // σ = 5 s the window holds 1080 reflected frames, averaged in
        // blocks of 5 (MAX_WINDOW_SAMPLES), whose Riemann sum is off by
        // 1.5e-7 rad.
        let axis = DVec3::new(0.3, -0.8, 0.5).normalize();
        let turn: Vec<DQuat> = times
            .iter()
            .map(|&t| DQuat::from_axis_angle(axis, 2.0 * t) * f(1.0, 1.0))
            .collect();
        for (sigma, within) in [(0.2, 1e-9), (1.0, 1e-9), (5.0, 1e-6)] {
            for (a, b) in free_mean(&times, &turn, sigma).iter().zip(&turn) {
                let off = angle(a.inverse() * *b);
                assert!(off < within, "{sigma}: {off}");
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
        let t = free_mean(&times, &c, 1.0);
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
                for _ in 0..32 {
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
                let cam = track(2.0, 0.02, move |t| {
                    start * spline::exp(rate * t + wobble * (5.0 * t).sin())
                });
                (cam, frames(2.0, 5.0))
            })
    }

    /// A 10 s track: a pan about the vertical, a slow turn about any
    /// axis, and a wobble about another, at 5 fps; and the cone's rate
    /// `|p| |turn|`, rad/s² ([`free_continuity`]).
    fn panning_track() -> impl Strategy<Value = (CameraTrack, Vec<f64>, f64)> {
        panning_track_wobbling(0.3)
    }

    /// [`panning_track`] with a wobble of up to `wobble` rad on each axis
    /// (0 for a steady cone).
    fn panning_track_wobbling(wobble: f64) -> impl Strategy<Value = (CameraTrack, Vec<f64>, f64)> {
        let w = if wobble > 0.0 {
            -wobble..wobble
        } else {
            0.0..f64::MIN_POSITIVE
        };
        (
            unit_quat(),
            -0.6..0.6f64,
            prop::array::uniform3(-0.3..0.3f64),
            prop::array::uniform3(w),
            0.3..2.0f64,
        )
            .prop_map(|(start, pan, turn, wobble, hz)| {
                let (turn, wobble) = (DVec3::from(turn), DVec3::from(wobble));
                let cam = track(10.0, 0.01, move |t| {
                    DQuat::from_rotation_y(-pan * t)
                        * start
                        * spline::exp(turn * t + wobble * (TAU * hz * t).sin())
                });
                (cam, frames(10.0, 5.0), pan.abs() * turn.length())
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
        fn free_is_finite_and_zero_is_off((cam, times) in random_track(), sigma in 0.0..2.0f64) {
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

    /// Free is continuous: what it shows turns between frames no faster
    /// than the camera does (5 % for the sphere's curvature), over pans
    /// with wobble and a random turn at any smoothing up to 10 s (m4-plan
    /// 7.3). And it smooths: from σ = 1 s, the change of its turn from
    /// frame to frame is at most 0.6 of the camera's, plus the steady
    /// cone's own limit, the correction turning against the camera and
    /// 1e-3 rad, an envelope measured, not proven ([`continuity`]; until
    /// 2026-12-02 it was 0.6 of the camera's and 1e-3 rad, which a cone
    /// with no wobble fails, [`free_is_continuous_on_a_coning_pan`]).
    ///
    /// A property run by hand, so that its cases are capped at 10,000:
    /// each smooths a 10 s track of 1000 samples at up to σ = 10 s, 1.5 ms
    /// in a release build, and at the gate's 100,000 (which `proptest!`
    /// would take from `PROPTEST_CASES` over any config) it took 150 to
    /// 173 s, nearly all of motion's gate. 10,000 keep its power against
    /// a branch jump, which half the cases would show.
    #[test]
    fn free_is_continuous() {
        let cases = ProptestConfig::default().cases.min(10_000);
        let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
            cases,
            ..ProptestConfig::default()
        });
        let result = runner.run(
            &(panning_track(), 0.0..10.0f64),
            |((cam, times, pan), sigma)| free_continuity(&cam, &times, sigma, pan),
        );
        if let Err(e) = result {
            panic!("{e}");
        }
    }

    /// [`free_is_continuous`]'s check of one case: `cam` at the frames'
    /// `times`, smoothed at `sigma`, its cone turning at `cone` rad/s²
    /// ([`panning_track`]).
    fn free_continuity(
        cam: &CameraTrack,
        times: &[f64],
        sigma: f64,
        cone: f64,
    ) -> Result<(), TestCaseError> {
        let m = continuity(cam, times, sigma, cone, Mode::Free);
        // Measured at most 1.001 over 20,000 cases (a steady cone's
        // turn, carried through the mean, can be a little longer than
        // the camera's); 5 % for the sphere's curvature, against the
        // 90° jumps of a window's mean that loses its branch.
        prop_assert!(
            m.step <= 1.05 * m.c_step,
            "{}° against {}°",
            m.step / DEG,
            m.c_step / DEG
        );
        if sigma >= 1.0 {
            prop_assert!(
                m.kink <= m.bound,
                "kink {}° against the camera's {}° (bound {}°: the cone's {}°, the correction against the camera {}°)",
                m.kink / DEG,
                m.c_kink / DEG,
                m.bound / DEG,
                m.cone / DEG,
                m.against / DEG
            );
        }
        Ok(())
    }

    /// What [`free_continuity`] measures of one case, for `mode` (Free,
    /// or Off as the control that does no smoothing).
    ///
    /// The bound on the change of turn ("kink") from σ = 1 s, an
    /// envelope in three parts, measured rather than proven:
    ///
    /// * 0.6 of the camera's kink: what is left of the wobble (0.3 to
    ///   2 Hz, which a Gaussian of σ = 1 s passes by at most 0.44).
    /// * The cone's own limit, `|p| |turn| h²` for frames `h` apart. A
    ///   pan `p` over a steady turn is a cone, `C(t + τ) = R_y(−pτ) C(t)
    ///   exp(turn τ)`, and the weighted Karcher mean is the same under a
    ///   fixed rotation on either side, so wherever the window lies
    ///   inside the clip Free shows the same cone, offset by a fixed
    ///   rotation. Smoothing cannot reduce its kink, only the offset
    ///   changes it: in the body frame (how [`frame_steps`] measures)
    ///   the rate's part from the pan turns about `turn` at `|turn|`, so
    ///   the kink is `|p| |turn| h² sin θ`, θ the angle between `turn`
    ///   and the vertical as the offset carries it, up to `1 / sin θ` of
    ///   the camera's (2.09× for [`free_is_continuous_on_a_coning_pan`]).
    /// * The correction turning against the camera, the largest per
    ///   frame product of `S`'s turn and `C`'s: where the window runs
    ///   past an end of the clip the offset drifts (13.5° at the ends at
    ///   σ = 9 s in the regression case), and this covers it.
    ///
    /// And 1e-3 rad for the terms of second order in the frame's step.
    /// Over 10,000 cases each ([`free_continuity_margins`], its
    /// deterministic seed) the kink reached at most 0.30 of the bound
    /// with the generator's wobble and 0.46 with none. Off (no
    /// smoothing) passes it in 3 of the 8,994 wobbling cases from
    /// σ = 1 s, so a low pan with wobble still needs the 0.6; it passes
    /// every case with no wobble, where a steady cone leaves smoothing
    /// nothing to take out.
    fn continuity(
        cam: &CameraTrack,
        times: &[f64],
        sigma: f64,
        cone: f64,
        mode: Mode,
    ) -> Continuity {
        let c: Vec<DQuat> = times.iter().map(|&t| cam.at(t)).collect();
        let (c_step, c_kink) = step_and_kink(&c);
        let s = stabilize(cam, times, 0.0, &settings(mode, sigma));
        let shown: Vec<DQuat> = c.iter().zip(&s).map(|(&c, q)| c * q.inverse()).collect();
        let (step, kink) = step_and_kink(&shown);
        let h = times.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max);
        let cone = cone * h * h;
        let against = frame_steps(&c)
            .iter()
            .zip(s.windows(2))
            .map(|(c, w)| c.length() * angle(w[0] * w[1].inverse()))
            .fold(0.0, f64::max);
        Continuity {
            step,
            c_step,
            kink,
            c_kink,
            cone,
            against,
            bound: 0.6 * c_kink + cone + against + 1e-3,
        }
    }

    /// [`continuity`]'s measures, in rad.
    struct Continuity {
        step: f64,
        c_step: f64,
        kink: f64,
        c_kink: f64,
        cone: f64,
        against: f64,
        bound: f64,
    }

    /// The margins quoted in [`continuity`]: the largest step against the
    /// camera's, the largest kink against the bound from σ = 1 s, with
    /// and without wobble, and how often Off (no smoothing) passes the
    /// bound. By hand: `cargo test --release -p spherecut-motion --lib
    /// free_continuity_margins -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, 10,000 cases each"]
    fn free_continuity_margins() {
        for wobble in [0.3, 0.0] {
            let mut runner = proptest::test_runner::TestRunner::deterministic();
            let strategy = (panning_track_wobbling(wobble), 0.0..10.0f64);
            let (mut step, mut kink, mut off_passes, mut smoothed) = (0.0f64, 0.0f64, 0, 0);
            for _ in 0..10_000 {
                let ((cam, times, cone), sigma) = proptest::strategy::ValueTree::current(
                    &strategy.new_tree(&mut runner).unwrap(),
                );
                let m = continuity(&cam, &times, sigma, cone, Mode::Free);
                step = step.max(m.step / m.c_step);
                if sigma >= 1.0 {
                    smoothed += 1;
                    kink = kink.max(m.kink / m.bound);
                    let off = continuity(&cam, &times, sigma, cone, Mode::Off);
                    off_passes += usize::from(off.kink <= off.bound);
                }
            }
            println!(
                "wobble {wobble}: step at most {step} of the camera's, kink at most {kink} of the bound, Off passes {off_passes} of {smoothed}"
            );
        }
    }

    /// M3's gate found [`free_is_continuous`] failing (2026-12-02, at
    /// 10,000 cases, its bound then `0.6 × the camera's + 1e-3 rad` from
    /// σ = 1 s), shrunk to this: a pan of 0.584 rad/s over a turn of
    /// 0.33 rad/s about an axis 28.5° from the vertical, no wobble, at
    /// σ = 9.017 s. What Free shows changed its turn by 0.3208° a frame
    /// against the camera's 0.2118°, everywhere along the clip, most at
    /// its middle (4.8 s), not at an end. The track is a steady cone
    /// ([`continuity`]): the mean carries it only as a fixed offset, so
    /// smoothing cannot reduce its kink, which can reach `|p| |turn| h²`,
    /// 0.443° here, 2.09× the camera's (`1 / sin 28.6°`). Measured from
    /// 2 to 8 s, Free's kink is a flat 1.02× the camera's at σ = 0.5 s
    /// and 1.08× at σ = 1 s. At σ = 9 s every window runs past an end and
    /// the offset drifts; the bound is now 0.6 × 0.212° + the cone's
    /// 0.443° + 0.306° against the camera + 1e-3 rad = 0.934°.
    ///
    /// Control: the exact Karcher mean (principal logs; the window's
    /// samples are within 153° of its centre) at σ = 1 s, at the frames
    /// whose window lies inside the clip, changes its turn by 1.085 of
    /// the camera's, and Free by the same to 0.3 %: over the old bound,
    /// which was wrong for the mean itself, not for Free's path.
    #[test]
    fn free_is_continuous_on_a_coning_pan() {
        let (pan, turn) = (
            0.5840399636347285,
            DVec3::new(0.0, 0.2905590204850655, 0.15814999615736827),
        );
        let start = DQuat::from_xyzw(0.0, 0.0, 1.0, 0.0);
        let cam = track(10.0, 0.01, move |t| {
            DQuat::from_rotation_y(-pan * t) * start * spline::exp(turn * t)
        });
        let times = frames(10.0, 5.0);
        if let Err(e) = free_continuity(&cam, &times, 9.016911379365105, pan * turn.length()) {
            panic!("{e}");
        }
        // The control, at the frames from 3 to 7 s.
        let c: Vec<DQuat> = times.iter().map(|&t| cam.at(t)).collect();
        let inner = 15..36;
        let (_, c_kink) = step_and_kink(&c[inner.clone()]);
        let (_, exact) = step_and_kink(&principal_mean(&times, &c, 1.0)[inner.clone()]);
        let (_, free) = step_and_kink(&free_shown(&cam, &times, 1.0)[inner]);
        let old = must_fail("the exact mean", at_most(exact, 0.6 * c_kink + 1e-3));
        assert!(old > c_kink, "{}° against {}°", old / DEG, c_kink / DEG);
        assert!((free / exact - 1.0).abs() < 0.01, "{free} against {exact}");
    }

    /// What Free shows for a camera sampled at the frames themselves.
    fn free_mean(times: &[f64], c: &[DQuat], sigma: f64) -> Vec<DQuat> {
        let cam = CameraTrack::new(times.to_vec(), c.to_vec()).unwrap();
        free_shown(&cam, times, sigma)
    }

    /// What Free shows, `T = C S⁻¹`, at each frame.
    fn free_shown(cam: &CameraTrack, times: &[f64], sigma: f64) -> Vec<DQuat> {
        let s = stabilize(cam, times, 0.0, &settings(Mode::Free, sigma));
        times
            .iter()
            .zip(&s)
            .map(|(&t, q)| cam.at(t) * q.inverse())
            .collect()
    }

    /// Each frame's turn from the one before, in its own frame.
    fn frame_steps(q: &[DQuat]) -> Vec<DVec3> {
        q.windows(2)
            .map(|w| spline::log(w[0].inverse() * w[1]))
            .collect()
    }

    /// The largest step and the largest change of step.
    fn step_and_kink(q: &[DQuat]) -> (f64, f64) {
        let steps = frame_steps(q);
        let step = steps.iter().map(|s| s.length()).fold(0.0, f64::max);
        let kink = steps
            .windows(2)
            .map(|w| (w[1] - w[0]).length())
            .fold(0.0, f64::max);
        (step, kink)
    }

    /// The reviewer's case: a pan of 0.3 and 0.5 rad/s (17° and 29°/s,
    /// ordinary handheld) with a little pitch and roll wobble, 60 s, at
    /// σ = 10 s, whose window holds several turns about a changing axis.
    /// What Free shows turns no faster than the camera and changes its
    /// turn smoothly. A Karcher mean of the window (path-unwrapped logs)
    /// jumped 91° and 168° between frames here.
    #[test]
    fn free_follows_a_wobbling_pan_at_wide_windows() {
        let times = frames(60.0, 30.0);
        for (rate, pitch, roll) in [(0.3, 0.1, 0.0), (0.5, 0.1, 0.08)] {
            let cam = track(60.0, 1e-3, |t| {
                DQuat::from_rotation_y(-rate * t)
                    * DQuat::from_rotation_x(pitch * (0.7 * t).sin())
                    * DQuat::from_rotation_z(roll * (1.1 * t).cos())
            });
            let c: Vec<DQuat> = times.iter().map(|&t| cam.at(t)).collect();
            let (c_step, _) = step_and_kink(&c);
            for sigma in [1.0, 5.0, 10.0] {
                let (step, kink) = step_and_kink(&free_shown(&cam, &times, sigma));
                assert!(
                    step <= c_step,
                    "{rate} {sigma}: {}° against {}°",
                    step / DEG,
                    c_step / DEG
                );
                // The pan's own turn, 1° a frame, changes by the wobble's
                // remnant: a 0.7 Hz wobble of 0.1 rad changes C's step by
                // 0.1 × 0.7² / 30² rad, 0.003°.
                assert!(kink < 0.01 * DEG, "{rate} {sigma}: {}°", kink / DEG);
            }
        }
    }

    /// Tumbling: a turn of `angle` about X, then about −Z, then about a
    /// diagonal, each 0.8 s long every 2 s (smoothstep), over a slow pan,
    /// 30 s at 1 ms.
    fn tumbling(angle: f64) -> CameraTrack {
        let axes = [
            DVec3::X,
            DVec3::NEG_Z,
            DVec3::new(1.0, 0.0, 1.0).normalize(),
        ];
        track(30.0, 1e-3, move |t| {
            let mut q = DQuat::IDENTITY;
            for j in 0..=(t / 2.0).floor() as usize {
                let u = ((t - 2.0 * j as f64 - 0.5) / 0.8).clamp(0.0, 1.0);
                q = DQuat::from_axis_angle(axes[j % 3], angle * u * u * (3.0 - 2.0 * u)) * q;
            }
            DQuat::from_rotation_y(-0.2 * t) * q
        })
    }

    /// The reviewer's case (take 009's flips at a wide window): flips
    /// about changing axes at σ = 3 and 10 s. Free's window then holds
    /// several turns about different axes, its path averages far from any
    /// rotation's, and `exp(X̂ − X) C` took the camera's own rate in. What
    /// it shows turns at most 0.6 of the camera's fastest frame-to-frame
    /// turn and changes its turn by at most a quarter of the camera's
    /// largest change (measured at most 0.49 and 0.18). Control: without
    /// the narrowing, it turns faster than the camera at σ = 10 (1.09 to
    /// 1.23 times) and changes its turn faster too (1.2 to 3.5 times).
    #[test]
    fn free_through_tumbling_turns_slower_than_the_camera() {
        let times = frames(30.0, 30.0);
        for angle in [TAU, PI, 1.5 * PI] {
            let cam = tumbling(angle);
            let c: Vec<DQuat> = times.iter().map(|&t| cam.at(t)).collect();
            let path = RotationPath::new(&cam);
            let x: Vec<DVec3> = times.iter().map(|&t| path.at(t)).collect();
            let (c_step, c_kink) = step_and_kink(&c);
            // The step and its change, against the camera's.
            let ratios = |sigma: f64, narrowing: bool| {
                let t = smooth_free_with(&times, &x, &c, sigma, narrowing, false);
                let (step, kink) = step_and_kink(&t);
                (step / c_step, kink / c_kink)
            };
            let fits = |(step, kink): (f64, f64)| step <= 0.6 && kink <= 0.25;
            for sigma in [3.0, 10.0] {
                let r = ratios(sigma, true);
                assert!(fits(r), "{}° at {sigma} s: {r:?}", angle / DEG);
            }
            let r = ratios(10.0, false);
            must_fail(
                &format!("Free without the narrowing, {}°: {r:?}", angle / DEG),
                fits(r),
            );
        }
    }

    /// Two frames a nanosecond apart at σ = 10 s: the reflection does not
    /// mirror them 10¹⁰ times over (which ran the box out of memory); the
    /// clip is short against σ and is smoothed to its chord.
    #[test]
    fn frames_close_together_at_a_wide_window() {
        let cam = track(2.0, 1e-3, |t| Ypr::new(0.4 * t, 0.2 * t, 0.0).to_quat());
        let times = [1.0, 1.0 + 1e-9];
        for mode in [Mode::Follow, Mode::Free] {
            let s = stabilize(&cam, &times, 0.0, &settings(mode, 10.0));
            for q in &s {
                assert!(q.is_finite() && (q.length() - 1.0).abs() < 1e-12);
            }
            // A steady turn is its own chord: Free shows the camera.
            if mode == Mode::Free {
                assert!(s.iter().all(|&q| angle(q) < 1e-6), "{s:?}");
            }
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

    /// A pan of 0.3 rad/s with a wobble about every axis at several
    /// frequencies (10° to 17°), 1 kHz, for `end` seconds.
    fn wobbling_pan(end: f64) -> CameraTrack {
        track(end, 1e-3, |t| {
            Ypr::new(
                0.3 * t + 0.15 * (7.0 * t).sin() + 0.1 * (1.3 * t).sin(),
                0.2 * (5.3 * t).sin() + 0.3 * (0.7 * t).cos(),
                0.15 * (11.0 * t).cos() + 0.2 * (2.1 * t).sin(),
            )
            .to_quat()
        })
    }

    /// The finding AP1 (review of M4.1 to M4.6): `stabilize` smooths over
    /// the frames it is given, so a trimmed range or one frame at a time
    /// gets another `S` than the whole clip, which is why it says to pass
    /// every frame of the source. Measured: frame 300 of a 60 s wobbling
    /// pan differs by 9.7° (Follow, σ 1 s) to 18° (Free, σ 3 s), whether
    /// it starts the range or is passed alone.
    #[test]
    fn a_subset_of_the_frames_gets_another_s() {
        let cam = wobbling_pan(60.0);
        let times = frames(60.0, 30.0);
        for (mode, sigma) in [(Mode::Follow, 1.0), (Mode::Free, 1.0), (Mode::Free, 3.0)] {
            let set = settings(mode, sigma);
            let whole = stabilize(&cam, &times, 0.0, &set)[300];
            let trimmed = stabilize(&cam, &times[300..600], 0.0, &set)[0];
            let alone = stabilize(&cam, &times[300..301], 0.0, &set)[0];
            for (what, s) in [("trimmed", trimmed), ("alone", alone)] {
                let d = angle(s.inverse() * whole) / DEG;
                assert!(d > 1.0, "{mode:?} at σ {sigma}, {what}: only {d}°");
            }
        }
        // Lock is the same whatever is passed.
        let set = settings(Mode::Lock, 1.0);
        let whole = stabilize(&cam, &times, 0.0, &set)[300];
        let alone = stabilize(&cam, &times[300..301], 0.0, &set)[0];
        assert!(angle(alone.inverse() * whole) < 1e-12);
    }

    /// AP1's fix: one [`StabilizedTrack`] of the whole source gives each
    /// frame the `S` that [`stabilize`] gives it over all of them, however
    /// it is asked (a trimmed range, one frame, any order), at 30 and
    /// 120 fps and σ from 0.3 to 10 s: within 0.01° where it interpolates
    /// (measured at most 0.0032°), 1e-12 where every frame is computed.
    #[test]
    fn the_track_gives_every_frame_its_whole_clip_s() {
        let cam = Arc::new(wobbling_pan(60.0));
        for fps in [30.0, 120.0] {
            let times = frames(60.0, fps);
            for mode in [Mode::Off, Mode::Lock, Mode::Follow, Mode::Free] {
                for sigma in [0.0, 0.3, 1.0, 3.0, 10.0] {
                    let set = Settings {
                        heading_offset: 0.2,
                        max_correction: Some(0.5),
                        ..settings(mode, sigma)
                    };
                    let whole = stabilize(&cam, &times, 0.0, &set);
                    let track = StabilizedTrack::new(cam.clone(), &times, 0.0, &set);
                    assert_eq!(track.frames_outside(), 0);
                    let worst = times
                        .iter()
                        .zip(&whole)
                        .map(|(&t, &s)| angle(track.at(t).inverse() * s))
                        .fold(0.0, f64::max);
                    assert!(
                        at_most(worst / DEG, 0.01).passes() == Some(true),
                        "{fps} fps, {mode:?} at σ {sigma}: {}°",
                        worst / DEG
                    );
                    // A trimmed range or one frame, asked of the track.
                    let k = times.len() / 3;
                    assert_eq!(track.at(times[k]), track.at(times[k]));
                    for (j, &t) in times[k..k + 10].iter().enumerate() {
                        assert!(angle(track.at(t).inverse() * whole[k + j]) < 0.01 * DEG);
                    }
                }
            }
        }
        // Where every frame is computed (30 fps, σ 1 s), exactly.
        let times = frames(60.0, 30.0);
        for mode in [Mode::Follow, Mode::Free] {
            let set = settings(mode, 1.0);
            let whole = stabilize(&cam, &times, 0.0, &set);
            let track = StabilizedTrack::new(cam.clone(), &times, 0.0, &set);
            for (&t, &s) in times.iter().zip(&whole) {
                assert!(angle(track.at(t).inverse() * s) < 1e-12, "{mode:?}");
            }
        }
    }

    /// Between frames the track turns smoothly from one frame's `S` to the
    /// next (the audio's block edges ask there); before the first frame
    /// and after the last the target is held; a NaN time is `I`; frames
    /// given more than once, out of order or NaN are taken once.
    #[test]
    fn the_track_between_frames_and_at_its_ends() {
        let cam = Arc::new(wobbling_pan(10.0));
        let times = frames(10.0, 30.0);
        for mode in [Mode::Lock, Mode::Follow, Mode::Free] {
            let set = settings(mode, 1.0);
            let track = StabilizedTrack::new(cam.clone(), &times, 2.0, &set);
            for w in times.windows(2) {
                let (a, b) = (track.at(w[0]), track.at(w[1]));
                let mid = track.at(0.5 * (w[0] + w[1]));
                let gap = angle(a.inverse() * b);
                assert!(angle(a.inverse() * mid) <= gap, "{mode:?}");
                assert!(angle(b.inverse() * mid) <= gap, "{mode:?}");
            }
            assert_eq!(track.at(f64::NAN), DQuat::IDENTITY);
            let mut messy: Vec<f64> = times.iter().rev().copied().collect();
            messy.extend_from_slice(&times[..20]);
            messy.push(f64::NAN);
            let again = StabilizedTrack::new(cam.clone(), &messy, 2.0, &set);
            assert_eq!(again.frame_times(), track.frame_times());
            for &t in &times {
                assert_eq!(again.at(t), track.at(t));
            }
        }
        // Off is I everywhere.
        let off = StabilizedTrack::new(cam.clone(), &times, 0.0, &settings(Mode::Off, 1.0));
        assert_eq!(off.at(3.3), DQuat::IDENTITY);
    }

    /// The finding AP4: frames on another clock than the track's (a
    /// video's pts seconds, 32 s off on Pat's X5) get a plausible `S` from
    /// the track's held ends; the track counts them, so the caller can
    /// refuse. Control: on the track's own clock, none.
    #[test]
    fn frames_off_the_tracks_clock_are_counted() {
        let cam = Arc::new(wobbling_pan(10.0));
        let times = frames(10.0, 30.0);
        let set = settings(Mode::Follow, 1.0);
        let on = StabilizedTrack::new(cam.clone(), &times, 0.0, &set);
        assert_eq!(on.frames_outside(), 0);
        let pts: Vec<f64> = times.iter().map(|t| t + 32.75).collect();
        let off = StabilizedTrack::new(cam.clone(), &pts, 0.0, &set);
        assert_eq!(off.frames_outside(), times.len());
        let half: Vec<f64> = times.iter().map(|t| t + 5.0).collect();
        let part = StabilizedTrack::new(cam, &half, 0.0, &set);
        assert_eq!(
            part.frames_outside(),
            times.iter().filter(|&&t| t > 5.0).count()
        );
    }

    /// The finding AP8: the heading and Free's path unwrap the track
    /// sample to sample, so a track whose samples are a quarter turn or
    /// more apart is refused rather than unwrapped wrongly. Control: the
    /// same turn sampled finely is a track.
    #[test]
    fn a_coarse_track_is_refused() {
        // 120° a sample: a flip at 3600 °/s seen at 30 Hz.
        let q = |k: usize| DQuat::from_rotation_x(k as f64 * 120.0 * DEG);
        let coarse = CameraTrack::new(vec![0.0, 1.0 / 30.0, 2.0 / 30.0], (0..3).map(q).collect());
        assert_eq!(coarse, Err(TrackError::TooFarApart(1)));
        let fine = track(2.0 / 30.0, 1e-3, |t| {
            DQuat::from_rotation_x(t * 3600.0 * DEG)
        });
        assert!(fine.times().len() > 60);
    }

    /// The heading is computed once per track and kept (AP8); a clone
    /// keeps it, and it doesn't make two equal tracks unequal.
    #[test]
    fn the_heading_is_kept() {
        let cam = wobbling_pan(5.0);
        let other = cam.clone();
        let h = cam.heading() as *const Heading;
        assert_eq!(cam.heading() as *const Heading, h);
        assert_eq!(cam.heading(), &heading(&cam));
        assert_eq!(cam, other);
    }
}

/// m4-plan 7.4's round trip, rung 1 (landmarks) and rung 2 (pixels): a
/// known trajectory, its synthetic IMU through D107's X5 mount, fused,
/// stabilised, and what the viewer would see checked against the truth.
#[cfg(test)]
mod round_trip {
    use glam::DVec2;
    use spherecut_sphere::equirect;
    use spherecut_testkit::control::{at_least, at_most, must_fail};

    use super::*;
    use crate::bias::estimate_bias;
    use crate::fuse::{FusionParams, fuse};
    use crate::heading::facing_heading;
    use crate::imu::ImuSeries;
    use crate::mount::Mount;
    use crate::synth::{self, BIAS_ONLY_BIAS, ImuConfig, STILL_BIAS, Trajectory};

    const DEG: f64 = PI / 180.0;

    /// D107's X5 permutation (the camera crate's; here as a test case, so
    /// the round trip maps the body to the rig through a mount that is not
    /// the identity).
    fn x5_mount() -> Mount {
        Mount::from_rig_axes(DVec3::Z, DVec3::NEG_X).unwrap()
    }

    /// The case's IMU: exact, or as the X5 reads it with the case's bias.
    fn config(traj: &Trajectory, x5: bool) -> ImuConfig {
        if !x5 {
            return ImuConfig {
                mount: x5_mount(),
                ..ImuConfig::ideal()
            };
        }
        let bias = if traj.name() == "bias only" {
            BIAS_ONLY_BIAS
        } else {
            STILL_BIAS
        };
        ImuConfig {
            gyro_bias: bias,
            mount: x5_mount(),
            ..ImuConfig::x5(17)
        }
    }

    /// The camera track fusion gives for `traj`, its bias estimated from
    /// its still spans (or left in, for the control).
    fn camera(traj: &Trajectory, config: &ImuConfig, remove_bias: bool) -> CameraTrack {
        let series = ImuSeries::new(synth::generate(traj, config)).unwrap();
        let mut bias = estimate_bias(&series);
        if !remove_bias {
            bias.bias = DVec3::ZERO;
        }
        let fused = fuse(&series, &bias, &FusionParams::with_mount(x5_mount())).unwrap();
        CameraTrack::from_fused(&fused).unwrap()
    }

    /// Frames at 30 fps over the case.
    fn frames(traj: &Trajectory) -> Vec<f64> {
        let n = (traj.duration() * 30.0).floor() as usize;
        (0..n).map(|i| i as f64 / 30.0).collect()
    }

    /// 500 fixed world directions, evenly spread (a Fibonacci sphere).
    fn landmarks() -> Vec<DVec3> {
        let n = 500;
        let golden = PI * (3.0 - 5f64.sqrt());
        (0..n)
            .map(|i| {
                let y = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
                let r = (1.0 - y * y).sqrt();
                let a = golden * i as f64;
                DVec3::new(r * a.cos(), y, r * a.sin())
            })
            .collect()
    }

    fn between(a: DVec3, b: DVec3) -> f64 {
        a.cross(b).length().atan2(a.dot(b))
    }

    /// Rung 1 in Lock: each frame's worst landmark, degrees, from where it
    /// was at frame 0. A landmark `d` is seen in the rig at `C(t)⁻¹ d` (the
    /// truth's `C`) and shown at `S(t) C(t)⁻¹ d`.
    fn lock_drift(traj: &Trajectory, s: &[DQuat], times: &[f64]) -> Vec<(f64, f64)> {
        let marks = landmarks();
        let shown = |i: usize| {
            let q = s[i] * traj.orientation(times[i]).inverse();
            marks.iter().map(move |&d| q * d)
        };
        let first: Vec<DVec3> = shown(0).collect();
        (0..times.len())
            .map(|i| {
                let worst = shown(i)
                    .zip(&first)
                    .map(|(a, &b)| between(a, b))
                    .fold(0.0, f64::max);
                (times[i], worst / DEG)
            })
            .collect()
    }

    /// The displayed world up's angle from the display's +Y, degrees, per
    /// frame: `S C_true⁻¹ Y` against `Y`.
    fn up_error(traj: &Trajectory, s: &[DQuat], times: &[f64]) -> Vec<f64> {
        s.iter()
            .zip(times)
            .map(|(q, &t)| between(*q * traj.orientation(t).inverse() * DVec3::Y, DVec3::Y) / DEG)
            .collect()
    }

    /// Angles unwrapped: each the branch nearest the last.
    fn unwrapped(v: impl IntoIterator<Item = f64>) -> Vec<f64> {
        let mut out: Vec<f64> = Vec::new();
        for a in v {
            let next = match out.last() {
                Some(&prev) => prev + spline::wrap(a - prev),
                None => a,
            };
            out.push(next);
        }
        out
    }

    /// The largest third difference of `h` over frames `dt` apart, as a
    /// third derivative, rad/s³.
    fn third_difference(h: &[f64], dt: f64) -> f64 {
        h.windows(4)
            .map(|w| (w[3] - 3.0 * w[2] + 3.0 * w[1] - w[0]).abs() / dt.powi(3))
            .fold(0.0, f64::max)
    }

    /// The RMS angular acceleration of the orientations `q` at frames `dt`
    /// apart, rad/s²: the change of each frame's turn (in its own frame)
    /// from the one before.
    fn rms_accel(q: &[DQuat], dt: f64) -> f64 {
        let turns: Vec<DVec3> = q
            .windows(2)
            .map(|w| spline::log(w[0].inverse() * w[1]) / dt)
            .collect();
        let sq: Vec<f64> = turns
            .windows(2)
            .map(|w| ((w[1] - w[0]) / dt).length_squared())
            .collect();
        (sq.iter().sum::<f64>() / sq.len() as f64).sqrt()
    }

    fn worst(v: impl IntoIterator<Item = f64>) -> f64 {
        v.into_iter().fold(0.0, f64::max)
    }

    /// The cases without a sustained linear acceleration, whose fusion
    /// is exact with an exact IMU.
    const UNACCELERATED: [&str; 6] = [
        "still",
        "front flip",
        "barrel roll",
        "over the head",
        "toss",
        "bias only",
    ];

    /// Rung 1, Lock, exact IMU: every landmark within 0.05° of where it was
    /// at frame 0 (m4-plan 7.4), on the cases fusion can make exact
    /// (measured at most 0.002°). Merry-go-round and car turn are held by
    /// fusion's own tilt residual (6.4; measured 0.10° and 0.18°), so to
    /// 0.25°. The walk to 0.12° (measured 0.085°): fusion's refit of its
    /// bias (6.3, no still span) leaves out the vertical it can't see (a
    /// light-ridge refit took a spurious 0.026 °/s from the walk's
    /// accelerations there, a 1.5° turn over 60 s), and its own bound
    /// keeps such a leak from coming back unseen.
    #[test]
    fn rung1_lock_exact_imu() {
        for traj in Trajectory::cases(synth::DEFAULT_DURATION_S) {
            let times = frames(&traj);
            let cam = camera(&traj, &config(&traj, false), true);
            let lock = stabilize(&cam, &times, 0.0, &settings(Mode::Lock));
            let name = traj.name();
            let bound = if UNACCELERATED.contains(&name) {
                0.05
            } else if name == "walk" {
                0.12
            } else {
                0.25
            };
            let d = worst(lock_drift(&traj, &lock, &times).into_iter().map(|p| p.1));
            assert_eq!(at_most(d, bound).passes(), Some(true), "{name}: {d}°");
        }
    }

    /// Rung 1, Lock, the X5's noise and bias: within 1°, 2° in the toss and
    /// the merry-go-round (m4-plan 7.4; measured at most 0.22°, over the
    /// head). The walk and bias-only cases have no still span, so the
    /// bias's part about the vertical is unobservable (6.3) and Lock keeps
    /// it as a heading drift: their displayed up is held to 6.4's 1°
    /// instead, and the drift is pinned so it can't grow unseen (measured
    /// 7.5° and 29.6° over 60 s; pinned at 9° and 31°).
    #[test]
    fn rung1_lock_x5_imu() {
        for traj in Trajectory::cases(synth::DEFAULT_DURATION_S) {
            let times = frames(&traj);
            let cam = camera(&traj, &config(&traj, true), true);
            let lock = stabilize(&cam, &times, 0.0, &settings(Mode::Lock));
            let name = traj.name();
            if matches!(name, "walk" | "bias only") {
                let up = worst(up_error(&traj, &lock, &times));
                assert_eq!(at_most(up, 1.0).passes(), Some(true), "{name}: {up}°");
                let pinned = if name == "walk" { 9.0 } else { 31.0 };
                let d = worst(lock_drift(&traj, &lock, &times).into_iter().map(|p| p.1));
                assert_eq!(at_most(d, pinned).passes(), Some(true), "{name}: {d}°");
                continue;
            }
            let bound = if matches!(name, "toss" | "merry-go-round") {
                2.0
            } else {
                1.0
            };
            let d = worst(lock_drift(&traj, &lock, &times).into_iter().map(|p| p.1));
            assert_eq!(at_most(d, bound).passes(), Some(true), "{name}: {d}°");
        }
    }

    /// The control (m4-plan 7.4): Lock with the bias not removed drifts by
    /// the bias about the vertical, 0.13 °/s (the X5 mount's body X is the
    /// rig's down), and fails 1° on the still case after 60 s.
    #[test]
    fn rung1_lock_without_the_bias_fails() {
        let traj = Trajectory::still(synth::DEFAULT_DURATION_S);
        let times = frames(&traj);
        let cam = camera(&traj, &config(&traj, true), false);
        let lock = stabilize(&cam, &times, 0.0, &settings(Mode::Lock));
        let d = lock_drift(&traj, &lock, &times);
        let late = worst(d.iter().filter(|p| p.0 >= 59.0).map(|p| p.1));
        let failure = must_fail("Lock with the bias left in", at_most(late, 1.0));
        assert!(failure > 7.0, "{failure}°");
    }

    /// Rung 1, Follow (m4-plan 7.4): the displayed world up within 0.5° of
    /// the display's +Y on every frame, on every case with an exact IMU
    /// (measured at most 0.34°, the car turn) and with the X5's (at most
    /// 0.35°), except the X5's walk, whose fusion is held to 1° (6.4) and
    /// measures 0.51° there.
    #[test]
    fn rung1_follow_is_level() {
        for traj in Trajectory::cases(synth::DEFAULT_DURATION_S) {
            let times = frames(&traj);
            for x5 in [false, true] {
                let cam = camera(&traj, &config(&traj, x5), true);
                let follow = stabilize(&cam, &times, 0.0, &settings(Mode::Follow));
                let up = worst(up_error(&traj, &follow, &times));
                let bound = if x5 && traj.name() == "walk" {
                    1.0
                } else {
                    0.5
                };
                let name = traj.name();
                assert_eq!(
                    at_most(up, bound).passes(),
                    Some(true),
                    "{name} {x5}: {up}°"
                );
            }
        }
    }

    /// The trajectory's true orientation as a camera track, every 1 ms.
    fn track_of(traj: &Trajectory) -> CameraTrack {
        let n = (traj.duration() * 1000.0).round() as usize + 1;
        let times: Vec<f64> = (0..n).map(|i| i as f64 / 1000.0).collect();
        let q = times.iter().map(|&t| traj.orientation(t)).collect();
        CameraTrack::new(times, q).unwrap()
    }

    /// The heading Follow displays, unwrapped, from what `stabilize`
    /// returned: `T = C S⁻¹` (C the track it was given), level, so its
    /// facing heading is well defined.
    fn shown_heading(cam: &CameraTrack, s: &[DQuat], times: &[f64]) -> Vec<f64> {
        unwrapped(
            times
                .iter()
                .zip(s)
                .map(|(&t, q)| facing_heading(cam.at(t) * q.inverse())),
        )
    }

    /// Rung 1, Follow's smoothness through flips (m4-plan 7.4): the heading
    /// Follow displays, taken from `stabilize`'s output, has its third
    /// difference, as a third derivative, under 0.05 rad/s³ on the front
    /// flip, the barrel roll and over the head, with the X5's IMU
    /// (measured at most 0.0003, the barrel roll). The control: heading
    /// from the forward vector, which jumps by 180° twice in each flip,
    /// fails it (a smoothed 180° step is π × 0.4 / σ³, 1.25 rad/s³).
    #[test]
    fn rung1_follow_is_smooth_through_flips() {
        let sigma = Settings::default().smoothing_s;
        let dt = 1.0 / 30.0;
        for traj in [
            Trajectory::front_flip(synth::DEFAULT_DURATION_S),
            Trajectory::barrel_roll(synth::DEFAULT_DURATION_S),
            Trajectory::over_the_head(synth::DEFAULT_DURATION_S),
        ] {
            let times = frames(&traj);
            let cam = camera(&traj, &config(&traj, true), true);
            let follow = stabilize(&cam, &times, 0.0, &settings(Mode::Follow));
            let jerk = third_difference(&shown_heading(&cam, &follow, &times), dt);
            let name = traj.name();
            assert_eq!(at_most(jerk, 0.05).passes(), Some(true), "{name}: {jerk}");
        }
        let traj = Trajectory::front_flip(synth::DEFAULT_DURATION_S);
        let times = frames(&traj);
        let cam = camera(&traj, &config(&traj, true), true);
        let forward = unwrapped(times.iter().map(|&t| facing_heading(cam.at(t))));
        let jerk = third_difference(&smooth(&times, &forward, sigma), dt);
        let failure = must_fail("heading from the forward vector", at_most(jerk, 0.05));
        assert!(failure > 1.0, "{failure}");
    }

    /// Rung 1, Follow's wiring: the heading it displays, from `stabilize`'s
    /// output with an exact IMU, is the true trajectory's heading (7.2)
    /// smoothed (7.3), up to the constant the fused world's heading is
    /// free to differ by, within 0.05° on every case (measured at most
    /// 0.0043°, the car turn; the walk 0.0036°, 1.5° before its refit left
    /// out the vertical, see `rung1_lock_exact_imu`). The cases turn by up
    /// to 4320°, so a heading at the wrong times or `R_y` with the wrong
    /// sign fails; the control is the sign flipped on the merry-go-round.
    #[test]
    fn rung1_follow_shows_the_true_heading() {
        let sigma = Settings::default().smoothing_s;
        // The worst change of the gap from the truth over the clip, degrees.
        let drift = |shown: &[f64], want: &[f64]| {
            let gap = |k: usize| spline::wrap(shown[k] - want[k]);
            (0..shown.len())
                .map(|k| spline::wrap(gap(k) - gap(0)).abs() / DEG)
                .fold(0.0, f64::max)
        };
        for traj in Trajectory::cases(synth::DEFAULT_DURATION_S) {
            let times = frames(&traj);
            let cam = camera(&traj, &config(&traj, false), true);
            let follow = stabilize(&cam, &times, 0.0, &settings(Mode::Follow));
            let shown = shown_heading(&cam, &follow, &times);
            let h = heading(&track_of(&traj));
            let raw: Vec<f64> = times.iter().map(|&t| h.at(t)).collect();
            let want = smooth(&times, &raw, sigma);
            let off = drift(&shown, &want);
            let name = traj.name();
            let bound = 0.05;
            assert_eq!(at_most(off, bound).passes(), Some(true), "{name}: {off}°");
            if name == "merry-go-round" {
                let flipped: Vec<f64> = shown.iter().map(|h| -h).collect();
                let failure = must_fail(
                    "Follow's R_y sign flipped",
                    at_most(drift(&flipped, &want), bound),
                );
                assert!(failure > 90.0, "{failure}°");
            }
        }
    }

    /// Rung 1, Free (m4-plan 7.4): on the walk, the displayed
    /// orientation's angular acceleration falls by at least 10× against
    /// Off (measured 100×: 5.0 to 0.049 rad/s² RMS).
    #[test]
    fn rung1_free_smooths_the_walk() {
        let traj = Trajectory::walk(synth::DEFAULT_DURATION_S);
        let times = frames(&traj);
        let cam = camera(&traj, &config(&traj, true), true);
        let dt = 1.0 / 30.0;
        // Off shows C; Free shows T = C S⁻¹.
        let off: Vec<DQuat> = times.iter().map(|&t| cam.at(t)).collect();
        let free = stabilize(&cam, &times, 0.0, &settings(Mode::Free));
        let shown: Vec<DQuat> = off
            .iter()
            .zip(&free)
            .map(|(c, s)| *c * s.inverse())
            .collect();
        let (a_off, a_free) = (rms_accel(&off, dt), rms_accel(&shown, dt));
        assert_eq!(
            at_least(a_off / a_free, 10.0).passes(),
            Some(true),
            "{a_off} {a_free}"
        );
        // Free at smoothing 0 is Off: the control.
        let zero = Settings {
            smoothing_s: 0.0,
            ..settings(Mode::Free)
        };
        let s0 = stabilize(&cam, &times, 0.0, &zero);
        let shown0: Vec<DQuat> = off.iter().zip(&s0).map(|(c, s)| *c * s.inverse()).collect();
        must_fail(
            "Free at smoothing 0",
            at_least(a_off / rms_accel(&shown0, dt), 10.0),
        );
    }

    /// Rung 2's frame size (m4-plan 7.4).
    const W: usize = 256;
    const H: usize = 128;

    type Image = Vec<[f64; 3]>;

    /// The procedural scene, colour by world direction: a smooth checker
    /// (`sin 5x sin 5y sin 5z`, 72° a period, so the bilinear resampler
    /// loses little at 1.4° a pixel) with three coloured great circles
    /// (red the meridian through forward and back, green the one through
    /// left and right, blue the equator), each a Gaussian band 8.6° wide.
    /// Smooth everywhere, poles included, since a flip brings them to the
    /// middle of the picture.
    fn scene(d: DVec3) -> [f64; 3] {
        let checker = (5.0 * d.x).sin() * (5.0 * d.y).sin() * (5.0 * d.z).sin();
        let band = |x: f64| (-x * x / (2.0 * 0.15 * 0.15)).exp();
        [
            0.5 + 0.25 * checker + 0.2 * band(d.x),
            0.5 - 0.25 * checker + 0.2 * band(d.z),
            0.5 + 0.1 * (3.0 * d.y + d.x).sin() + 0.2 * band(d.y),
        ]
    }

    /// The direction at the centre of pixel `(i, j)` (D33's equirect).
    fn pixel_dir(i: usize, j: usize) -> DVec3 {
        let uv = DVec2::new((i as f64 + 0.5) / W as f64, (j as f64 + 0.5) / H as f64);
        equirect::to_dir(uv)
    }

    /// The equirect a camera at `c` (world from rig) records: each rig
    /// pixel sees the world at `c · d_rig`.
    fn render(c: DQuat) -> Image {
        (0..H)
            .flat_map(|j| (0..W).map(move |i| scene(c * pixel_dir(i, j))))
            .collect()
    }

    /// Bilinear lookup of `img` in direction `d`, wrapping across the seam
    /// and clamping at the top and bottom rows.
    fn sample(img: &Image, d: DVec3) -> [f64; 3] {
        let uv = equirect::from_dir(d);
        let x = uv.x * W as f64 - 0.5;
        let y = (uv.y * H as f64 - 0.5).clamp(0.0, (H - 1) as f64);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let col = |k: f64| (k as i64).rem_euclid(W as i64) as usize;
        let row = |k: f64| (k as usize).min(H - 1);
        let at = |i: usize, j: usize| img[j * W + i];
        let (i0, i1, j0, j1) = (col(x0), col(x0 + 1.0), row(y0), row(y0 + 1.0));
        let mut out = [0.0; 3];
        for (k, o) in out.iter_mut().enumerate() {
            let top = at(i0, j0)[k] * (1.0 - fx) + at(i1, j0)[k] * fx;
            let bottom = at(i0, j1)[k] * (1.0 - fx) + at(i1, j1)[k] * fx;
            *o = top * (1.0 - fy) + bottom * fy;
        }
        out
    }

    /// The tiny CPU resampler: the display's pixel `d` takes the rig's at
    /// `S⁻¹ d` (m4-plan section 4).
    fn resample(rig: &Image, s: DQuat) -> Image {
        let inv = s.inverse();
        (0..H)
            .flat_map(|j| (0..W).map(move |i| (i, j)))
            .map(|(i, j)| sample(rig, inv * pixel_dir(i, j)))
            .collect()
    }

    /// PSNR, dB, peak 1, over the rows within 60° of the equator.
    fn psnr(a: &Image, b: &Image) -> f64 {
        let (mut sum, mut count) = (0.0, 0.0);
        for j in 0..H {
            let lat = 90.0 - (j as f64 + 0.5) * 180.0 / H as f64;
            if lat.abs() > 60.0 {
                continue;
            }
            for i in 0..W {
                let (p, q) = (a[j * W + i], b[j * W + i]);
                for k in 0..3 {
                    sum += (p[k] - q[k]).powi(2);
                    count += 1.0;
                }
            }
        }
        -10.0 * (sum / count).log10()
    }

    /// Rung 2 (m4-plan 7.4): front flips through the X5's IMU, each frame
    /// rendered into the rig at the true `C(t)` and resampled through Lock's
    /// `S(t)`, matches frame 0 within PSNR 40 dB away from the poles, every
    /// 3rd frame of the first 10 s (two flips). The floor is the
    /// resampler's own loss: the rig's picture resampled through the exact
    /// `S = C` (display = world) against the world rendered directly,
    /// which with no stabiliser error is the identity's round trip
    /// (measured 72.5 dB at its worst; Lock's worst frame is 72.4 dB). On
    /// this scene the view turned by 0.25° scores 55 dB, by 1° 43 dB, so
    /// 40 dB is about a 1.5° error. The control: `S` transposed.
    #[test]
    fn rung2_pixels_lock() {
        let traj = Trajectory::front_flip(synth::DEFAULT_DURATION_S);
        let times: Vec<f64> = frames(&traj).into_iter().take(300).step_by(3).collect();
        let cam = camera(&traj, &config(&traj, true), true);
        let lock = stabilize(&cam, &times, 0.0, &settings(Mode::Lock));
        let world = render(DQuat::IDENTITY);
        let rigs: Vec<Image> = times.iter().map(|&t| render(traj.orientation(t))).collect();

        let floor = times
            .iter()
            .zip(&rigs)
            .map(|(&t, rig)| psnr(&resample(rig, traj.orientation(t)), &world))
            .fold(f64::INFINITY, f64::min);
        // The floor leaves the bound room: a check whose loss alone is
        // near 40 dB would measure the resampler, not the stabiliser.
        assert_eq!(at_least(floor, 45.0).passes(), Some(true), "{floor} dB");

        let shown: Vec<Image> = rigs
            .iter()
            .zip(&lock)
            .map(|(r, &s)| resample(r, s))
            .collect();
        let worst = shown
            .iter()
            .map(|img| psnr(img, &shown[0]))
            .fold(f64::INFINITY, f64::min);
        assert_eq!(at_least(worst, 40.0).passes(), Some(true), "{worst} dB");

        let transposed = rigs
            .iter()
            .zip(&lock)
            .map(|(r, &s)| psnr(&resample(r, s.inverse()), &shown[0]))
            .fold(f64::INFINITY, f64::min);
        let failure = must_fail("S transposed", at_least(transposed, 40.0));
        assert!(failure < 30.0, "{failure} dB");
    }

    fn settings(mode: Mode) -> Settings {
        Settings {
            mode,
            ..Settings::default()
        }
    }
}
