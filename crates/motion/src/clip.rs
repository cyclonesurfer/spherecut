//! One clip's motion, analysed once: the single entry point for a caller
//! that has a camera's IMU samples and its mounting, and wants `S` at its
//! frames (playback, the export, `frame --stabilize`, the agent).
//!
//! The steps it joins are the crate's own, in the order m4-plan sections
//! 5 to 7 give them: the samples checked ([`ImuSeries`]), the gyro's bias
//! from the still spans ([`estimate_bias`]), gravity fusion with the
//! camera's mount ([`fuse()`]), the camera's orientation through the same
//! mount ([`CameraTrack::from_fused`]), and its heading (kept,
//! [`CameraTrack::heading`]). Each is computed once; each new set of
//! [`Settings`] then costs only [`ClipMotion::stabilize`], which gives a
//! [`StabilizedTrack`] over the whole source, looked up at any time.
//!
//! The samples' times and the frames' are on one clock: the camera's IMU
//! clock, which on an Insta360 file is the clock of its exposure stamps
//! (m4-plan 3.3), so a frame's time is its stamp plus the model's δ_cam
//! (`camera::insta360::FrameClock::imu_time_s`). A video's pts seconds
//! are another clock (32.75 s off on Pat's X5);
//! [`StabilizedTrack::frames_outside`] counts the frames that fall outside
//! the samples' span, which such a mix-up puts there.
//!
//! ```
//! use spherecut_motion::{ClipMotion, ImuSample, Mode, Mount, Settings};
//!
//! // Two seconds of a still, level camera at 1 kHz (accelerometer +1 g
//! // along the body's up, here the rig's +Y through the identity mount).
//! let samples = (0..2000).map(|i| ImuSample::new(i as f64 * 1e-3, [0.0; 3], [0.0, 1.0, 0.0]));
//! let clip = ClipMotion::analyse(samples, Mount::IDENTITY).unwrap();
//! let frames: Vec<f64> = (0..60).map(|n| n as f64 / 30.0).collect();
//! let settings = Settings { mode: Mode::Follow, ..Settings::default() };
//! let s = clip.stabilize(&frames, 0.0, &settings);
//! assert_eq!(s.frames_outside(), 0);
//! assert!(s.at(1.0).angle_between(glam::DQuat::IDENTITY) < 1e-3);
//! ```

use std::sync::Arc;

use crate::bias::{BiasEstimate, estimate_bias};
use crate::fuse::{Fused, FusionParams, ParamError, fuse};
use crate::imu::{ImuError, ImuSample, ImuSeries};
use crate::mount::Mount;
use crate::stabilize::{CameraTrack, Settings, StabilizedTrack, TrackError};

/// One clip's motion, analysed once (module docs). `Send` and `Sync`, so
/// it can be made on a worker and shared with whatever shows the clip.
#[derive(Debug, Clone)]
pub struct ClipMotion {
    /// The samples, checked: their report (gaps, dropped stamps) is
    /// [`ImuSeries::report`]; Sync takes them as they are.
    pub series: ImuSeries,
    /// The gyro's bias and where it came from.
    pub bias: BiasEstimate,
    /// Gravity fusion's orientation of every sample, its trust and its
    /// report, with the mount it was fused with.
    pub fused: Fused,
    camera: Arc<CameraTrack>,
}

/// Why a clip's samples can't be analysed.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ClipError {
    /// The samples are not a series (none, or none usable).
    #[error(transparent)]
    Imu(#[from] ImuError),
    /// A fusion parameter is out of range.
    #[error(transparent)]
    Params(#[from] ParamError),
    /// The fused orientations are not a camera track.
    #[error(transparent)]
    Track(#[from] TrackError),
}

impl ClipMotion {
    /// The clip's motion from its IMU samples (any order; bad ones are
    /// dropped and reported, [`ImuSeries::new`]) and the camera's mounting,
    /// fused with the defaults ([`FusionParams::with_mount`]).
    ///
    /// # Errors
    ///
    /// As [`ClipMotion::analyse_with`].
    pub fn analyse(
        samples: impl IntoIterator<Item = ImuSample>,
        mount: Mount,
    ) -> Result<ClipMotion, ClipError> {
        ClipMotion::analyse_with(samples, &FusionParams::with_mount(mount))
    }

    /// [`ClipMotion::analyse`] with fusion's parameters given, the mount
    /// among them ([`FusionParams::mount`]), which the camera track is
    /// then taken through too.
    ///
    /// # Errors
    ///
    /// When the samples are not a series ([`ImuError`]), a parameter is
    /// out of range ([`ParamError`]), or the fused track is not a camera
    /// track ([`TrackError`]: two samples a quarter turn apart, a gyro
    /// past 250 turns a second at 1 kHz).
    pub fn analyse_with(
        samples: impl IntoIterator<Item = ImuSample>,
        params: &FusionParams,
    ) -> Result<ClipMotion, ClipError> {
        let series = ImuSeries::new(samples)?;
        let bias = estimate_bias(&series);
        let fused = fuse(&series, &bias, params)?;
        let camera = Arc::new(CameraTrack::from_fused(&fused)?);
        Ok(ClipMotion {
            series,
            bias,
            fused,
            camera,
        })
    }

    /// The camera's orientation, world from rig, shared with every
    /// [`StabilizedTrack`] made from it.
    pub fn camera(&self) -> &Arc<CameraTrack> {
        &self.camera
    }

    /// The stabilisation over `frame_times`, every frame of the source
    /// media on the IMU's clock, with Lock's heading at `reference_time`
    /// ([`StabilizedTrack::new`]). Made again when the settings change;
    /// everything before it is kept.
    pub fn stabilize(
        &self,
        frame_times: &[f64],
        reference_time: f64,
        settings: &Settings,
    ) -> StabilizedTrack {
        StabilizedTrack::new(self.camera.clone(), frame_times, reference_time, settings)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use glam::{DQuat, DVec3};
    use spherecut_sphere::spline;

    use super::*;
    use crate::stabilize::{Mode, stabilize};
    use crate::synth::{self, ImuConfig, Trajectory};

    fn x5_mount() -> Mount {
        Mount::from_rig_axes(DVec3::Z, DVec3::NEG_X).unwrap()
    }

    /// The entry point is the steps a caller would join by hand, with the
    /// mount given once: the same camera track and the same `S`.
    #[test]
    fn the_clip_is_the_steps_joined() {
        let traj = Trajectory::walk(20.0);
        let config = ImuConfig {
            mount: x5_mount(),
            ..ImuConfig::x5(3)
        };
        let samples = synth::generate(&traj, &config);
        let clip = ClipMotion::analyse(samples.clone(), x5_mount()).unwrap();
        let series = ImuSeries::new(samples).unwrap();
        let bias = estimate_bias(&series);
        let fused = fuse(&series, &bias, &FusionParams::with_mount(x5_mount())).unwrap();
        assert_eq!(fused.mount, x5_mount());
        let camera = CameraTrack::from_fused(&fused).unwrap();
        assert_eq!(**clip.camera(), camera);
        let frames: Vec<f64> = (0..600).map(|n| n as f64 / 30.0).collect();
        let settings = Settings {
            mode: Mode::Free,
            ..Settings::default()
        };
        let by_hand = stabilize(&camera, &frames, 0.0, &settings);
        let track = clip.stabilize(&frames, 0.0, &settings);
        for (&t, &s) in frames.iter().zip(&by_hand) {
            assert!(spline::log(track.at(t).inverse() * s).length() < 1e-9);
        }
        assert_eq!(track.frames_outside(), 0);
    }

    #[test]
    fn no_samples_is_an_error() {
        let none: Vec<ImuSample> = Vec::new();
        assert!(matches!(
            ClipMotion::analyse(none, Mount::IDENTITY),
            Err(ClipError::Imu(_))
        ));
        let bad = FusionParams {
            freefall_g: f64::NAN,
            ..FusionParams::default()
        };
        let one = [ImuSample::new(0.0, [0.0; 3], [0.0, 1.0, 0.0])];
        assert!(matches!(
            ClipMotion::analyse_with(one, &bad),
            Err(ClipError::Params(_))
        ));
        let _ = DQuat::IDENTITY;
    }

    #[test]
    fn the_clip_is_send_and_sync() {
        fn both<T: Send + Sync>() {}
        both::<ClipMotion>();
        both::<StabilizedTrack>();
    }
}
