//! A camera file's motion joined to its frames (M4.8, D108): camera's IMU
//! reader and motion's maths in one place, so the export, the CLI, the
//! agents, the app and the Tier 2c tests take `S` from here and none of
//! them joins the two crates itself (D100 left that to whoever uses both).
//!
//! **The join.** [`read`] calls camera's readers in order: the trailer,
//! the metadata, record 3 (the IMU) and record 4 (the exposure stamps),
//! and the frames' clock from them. The samples become motion's, the
//! mount is the model's measured `rig_from_body` ([`ImuModel::of`], never
//! another model's: [`MotionError::UnmeasuredModel`] otherwise), and
//! `ClipMotion::analyse` fuses them once. A [`Stabilizer`] is that motion
//! under one [`Stabilize`] block, `S` at every frame.
//!
//! **The master's clock.** Record 4 is the master's in a master and in
//! its LRV alike (byte for byte), while an LRV's own video runs at 29.97
//! with half or a quarter of a 59.94 or 119.88 master's frames. So
//! [`ClipClock`] holds the *master's* frames and maps a clip time `t` to
//! master frame `t · master_rate`, the rate measured from record 4's own
//! stamps: the opened file's frame index and rate are never the index,
//! and an LRV and its master give the same `S` at equal clip times.
//! Master frame m's picture is the gyro's at `E[i0 + m] + δ_cam`.
//!
//! **The edit list's lead-in.** Clip time 0 is the first frame shown
//! (`mp4::TrackTiming::first_shown`), 0 unless an edit list hides a
//! lead-in; record 4's `i0` is taken to be the first *coded* frame, so
//! clip frame m is record 4's `i0 + first_shown + m`. No camera file is
//! known to have a lead-in, so that rule is unmeasured on a camera.
//!
//! **The caches.** [`cached`] keeps the last four files' motion, keyed by
//! the canonical path and the media's [`Fingerprint`], so a file replaced
//! in place is read again; [`stabilizer_for`] keeps the last four
//! stabilisers, keyed by that and the block as written. A miss reads with
//! no lock held; errors are not cached.
//!
//! **Blocking.** Reading and analysing an hour of IMU (3.6 M samples)
//! takes seconds, and a [`Stabilizer`] up to 1.8 s for 10 minutes at 120
//! fps in Free: both call `may_block` (D34) and run on a job's or a
//! command's thread, never the UI's.

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use spherecut_camera::CameraError;
use spherecut_camera::insta360::{ImuForm, ImuModel};
use spherecut_core::project::{Fingerprint, MediaVideo, Stabilize, StabilizeMode};
use spherecut_motion::{BiasSource, ClipError, ClipMotion, StabilizedTrack};
use spherecut_sphere::DQuat;

/// A camera file's motion, read and analysed once (D108).
#[derive(Debug)]
pub struct MediaMotion {
    /// camera's row for this model ([`ImuModel::of`]), never another
    /// model's.
    pub model: &'static ImuModel,
    /// The samples fused, `Send` and `Sync`, shared by every
    /// [`Stabilizer`] made from it.
    pub clip: ClipMotion,
    /// The frames' place on the IMU's clock.
    pub clock: ClipClock,
    /// What was read, for the surfaces that say so.
    pub report: MotionReport,
}

/// The frames' place on the IMU clock, always the *master's* frames:
/// record 4 is the master's in a master and in its LRV alike, so master
/// frame m is the gyro's `imu_s[m] = E[i0 + first_shown + m] + δ_cam` at
/// master clip time `m / master_rate`. The opened file's own video (an
/// LRV's 29.97 at half or a quarter of the frames) is never the index.
/// `from_pts` when the file has no usable record 4: `imu_s` then holds
/// the opened stream's pts, and only Sync's offset can place it.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipClock {
    /// The master's frame rate, from record 4's stamp spacing (the
    /// nearest of 25, 30000/1001, 60000/1001 and 120000/1001).
    master_rate: f64,
    /// Master frame m's IMU time, seconds, before any offset.
    imu_s: Vec<f64>,
    /// The times are the opened stream's pts, not exposure stamps.
    from_pts: bool,
}

#[expect(unused_variables, reason = "M4 unit 8A writes the bodies")]
impl ClipClock {
    /// Every master frame's IMU time with `offset_s` added: the frame
    /// times a stabilisation is made over.
    pub fn frame_times(&self, offset_s: f64) -> Vec<f64> {
        todo!("M4 unit 8A")
    }

    /// Clip seconds to IMU seconds, `offset_s` added: exact at a master
    /// frame's time, linear between, extrapolated by the rate past the
    /// ends.
    pub fn imu_time(&self, clip_s: f64, offset_s: f64) -> f64 {
        todo!("M4 unit 8A")
    }

    /// IMU seconds to clip seconds (telemetry's times), the inverse of
    /// [`ClipClock::imu_time`] at the same `offset_s`.
    pub fn clip_time(&self, imu_s: f64, offset_s: f64) -> f64 {
        todo!("M4 unit 8A")
    }
}

/// What [`read`] found and analysed, for the surfaces that report it.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionReport {
    /// The IMU samples kept.
    pub samples: usize,
    /// Their mean rate, Hz.
    pub rate_hz: f64,
    /// Record 3's form.
    pub form: ImuForm,
    /// Field 65's full scales were missing and a default was assumed.
    pub ranges_assumed: bool,
    /// Gaps in the samples (motion's `ImuReport::gaps`).
    pub gaps: usize,
    /// Where the gyro's bias came from.
    pub bias: BiasSource,
    /// Gravity's mean weight in the fusion, 0 to 1
    /// (`FusionReport::mean_trust`).
    pub trust: f64,
}

/// Why a file's motion can't be read or analysed. The words are the
/// "why" of the surfaces' `not_stabilized` warning, "media {id} is not
/// stabilised: {why}".
#[derive(Debug, thiserror::Error)]
pub enum MotionError {
    /// The file has no Insta360 trailer.
    #[error("the file isn't a camera's: it has no Insta360 trailer")]
    NotACamera,
    /// Record 3 is absent or empty.
    #[error("no IMU in the file")]
    NoImu,
    /// [`ImuModel::of`] knows no model by the file's field 2, so its
    /// mount and δ_cam are unknown (M4 doesn't fit a mount by Sync).
    #[error("the camera's IMU was never measured ({field_2})")]
    UnmeasuredModel {
        /// Field 2 as the file gives it.
        field_2: String,
    },
    /// camera's reader refused the trailer or a record.
    #[error("the IMU couldn't be read: {0}")]
    Camera(#[from] CameraError),
    /// motion refused the samples.
    #[error("the IMU couldn't be analysed: {0}")]
    Clip(#[from] ClipError),
}

/// What [`imu_present`] finds from the trailer's index and metadata
/// alone: an IMU M4 can use, without its payload read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImuPresence {
    /// The measured model the file's field 2 names.
    pub model: &'static ImuModel,
    /// Record 3's form, from the metadata.
    pub form: ImuForm,
    /// Record 3's payload size, from its index slot.
    pub bytes: u32,
}

/// Reads and analyses `path`'s motion for its video `video` (whose rate
/// and frame count are used only when the clock is `from_pts`). Calls
/// `may_block` first (D34): an hour of IMU is 3.6 M samples.
///
/// # Errors
///
/// [`MotionError`]: not a camera's file, no IMU, an unmeasured model,
/// a record camera refuses, or samples motion refuses.
#[expect(unused_variables, reason = "M4 unit 8A writes the body")]
pub fn read(path: &Path, video: &MediaVideo) -> Result<MediaMotion, MotionError> {
    todo!("M4 unit 8A")
}

/// [`read`], from a process-wide cache of the last four files, keyed by
/// the canonical path and `fp`.
///
/// # Errors
///
/// As [`read`]; an error is not cached.
#[expect(unused_variables, reason = "M4 unit 8A writes the body")]
pub fn cached(
    path: &Path,
    fp: &Fingerprint,
    video: &MediaVideo,
) -> Result<Arc<MediaMotion>, MotionError> {
    todo!("M4 unit 8A")
}

/// Whether `path` has an IMU M4 can use, from the trailer's index (record
/// 3's size) and the metadata (the model) alone, never record 3's
/// payload: a few KiB read, within any tool's deadline, so an edit may
/// ask it (D72: no analysis inside `edit`).
///
/// # Errors
///
/// [`MotionError::NotACamera`], [`MotionError::NoImu`],
/// [`MotionError::UnmeasuredModel`], or the trailer or metadata refused.
#[expect(unused_variables, reason = "M4 unit 8A writes the body")]
pub fn imu_present(path: &Path) -> Result<ImuPresence, MotionError> {
    todo!("M4 unit 8A")
}

/// `S` for one media and one set of settings: the stabilisation over
/// every frame, made once.
#[derive(Debug)]
#[expect(dead_code, reason = "M4 unit 8A reads the fields")]
pub struct Stabilizer {
    motion: Arc<MediaMotion>,
    stabilize: Stabilize,
    track: StabilizedTrack,
    offset_s: f64,
}

#[expect(unused_variables, reason = "M4 unit 8A writes the bodies")]
impl Stabilizer {
    /// The stabilisation of `motion` under `st`: its settings through
    /// [`settings_of`], Lock's reference and the sync offset through the
    /// clock, over every master frame. `may_block`: Free costs up to 1.8
    /// s for 10 minutes at 120 fps.
    ///
    /// `st` must already be checked ([`Stabilize::problems`], or the CLI's
    /// flag bounds): motion takes out-of-range settings as Off behind a
    /// debug assertion, so an unchecked block panics in a dev build.
    pub fn new(motion: Arc<MediaMotion>, st: &Stabilize) -> Stabilizer {
        todo!("M4 unit 8A")
    }

    /// `S`, display from rig, for the source frame shown at clip time
    /// `clip_s`: a renderer turns its views by it
    /// (`render::ViewParams::turned`, D109).
    pub fn at_clip(&self, clip_s: f64) -> DQuat {
        todo!("M4 unit 8A")
    }

    /// The frames outside the IMU's span (motion's
    /// `StabilizedTrack::frames_outside`): above 0, the clock is wrong
    /// and the surfaces say "needs Sync" rather than show `S`.
    pub fn frames_outside(&self) -> usize {
        todo!("M4 unit 8A")
    }

    /// What the JSON surfaces print of it.
    pub fn info(&self) -> StabilizeInfo {
        todo!("M4 unit 8A")
    }
}

/// Where a [`ClipClock`]'s frame times come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockKind {
    /// Record 4's exposure stamps plus δ_cam.
    Exposure,
    /// The opened stream's pts: only Sync's offset can place them.
    Pts,
}

/// A stabilisation as the JSON surfaces print it (`frame`'s result, an
/// export's report): the block, and what was found applying it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StabilizeInfo {
    /// [`Stabilize::mode`].
    pub mode: StabilizeMode,
    /// [`Stabilize::smoothing_s`].
    pub smoothing_s: f64,
    /// [`Stabilize::heading_offset_deg`].
    pub heading_offset_deg: f64,
    /// [`Stabilize::max_correction_deg`], null for none.
    pub max_correction_deg: Option<f64>,
    /// [`Stabilize::reference_s`].
    pub reference_s: f64,
    /// [`Stabilize::sync_offset_ms`].
    pub sync_offset_ms: f64,
    /// The shown frame's IMU time, seconds: set by a surface that shows
    /// one frame, null otherwise.
    pub imu_time_s: Option<f64>,
    /// [`Stabilizer::frames_outside`].
    pub frames_outside: usize,
    /// The model by `known`'s name for it (`"X5"`).
    pub model: &'static str,
    /// Where the frames' times come from.
    pub clock: ClockKind,
}

/// The stabilizer for one file and one block: `Ok(None)` for mode Off,
/// else from a process-wide cache of the last four, keyed by the file
/// (as [`cached`]) and the block bit for bit.
///
/// # Errors
///
/// As [`cached`].
#[expect(unused_variables, reason = "M4 unit 8A writes the body")]
pub fn stabilizer_for(
    path: &Path,
    fp: &Fingerprint,
    video: &MediaVideo,
    st: &Stabilize,
) -> Result<Option<Arc<Stabilizer>>, MotionError> {
    todo!("M4 unit 8A")
}

/// The schema's block as motion's settings: degrees to radians, a
/// `max_correction_deg` of `None` staying `None`, the mode by its name.
/// Lock's reference and the sync offset are the clock's, not settings.
#[expect(unused_variables, reason = "M4 unit 8A writes the body")]
pub fn settings_of(st: &Stabilize) -> spherecut_motion::Settings {
    todo!("M4 unit 8A")
}
