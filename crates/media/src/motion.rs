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

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use spherecut_camera::CameraError;
use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{
    FrameClock, ImuForm, ImuModel, Metadata, Trailer, frame_times, parse_exposure, parse_imu,
    parse_metadata, read_record, read_trailer,
};
use spherecut_core::may_block;
use spherecut_core::project::{Fingerprint, Media, MediaVideo, Stabilize, StabilizeMode};
use spherecut_motion::{
    BiasSource, ClipError, ClipMotion, ImuError, ImuSample, Mode, Mount, Settings, StabilizedTrack,
};
use spherecut_sphere::DQuat;

/// Record ids in the trailer (insta360.md §3.3).
const METADATA: u8 = 1;
const IMU: u8 = 3;
const EXPOSURE: u8 = 4;
/// The largest record 4 read: 16 bytes a frame, so 4 M frames, more than
/// a day at 30 fps.
const MAX_EXPOSURE: usize = 64 << 20;
/// The master rates an X5 records at, fps: [`ClipClock`]'s `master_rate`
/// is the nearest to record 4's stamp spacing.
const MASTER_RATES: [f64; 4] = [25.0, 30000.0 / 1001.0, 60000.0 / 1001.0, 120000.0 / 1001.0];
/// Entries each cache keeps (design 1.3).
const CACHED: usize = 4;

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
    /// How many of `imu_s`'s frames the opened stream shows (record 4
    /// runs a few items past the master's last frame, and those can lie
    /// past the IMU's last sample): the frames a stabilisation is made
    /// over and counted against.
    shown: usize,
}

impl ClipClock {
    /// The master's frames on record 4's clock: master frame m (clip time
    /// `m / master_rate`) is coded frame `first_shown + m`, whose picture
    /// the gyro saw at `E[i0 + first_shown + m] + δ_cam`
    /// ([`FrameClock::imu_time_s`]), for every item of record 4 from
    /// there on; `master_rate` the nearest X5 rate to the median spacing
    /// of record 4's stamps from i0 on. `None` when no frame is left, or
    /// the stamps have no spacing to measure.
    pub fn exposure(clock: &FrameClock, model: &ImuModel, first_shown: usize) -> Option<ClipClock> {
        let mut steps: Vec<i64> = clock
            .stamps
            .get(clock.i0..)?
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|&d| d > 0)
            .collect();
        if steps.is_empty() {
            return None;
        }
        let mid = steps.len() / 2;
        let (_, &mut median, _) = steps.select_nth_unstable(mid);
        let rate = clock.ticks_per_s as f64 / median as f64;
        let master_rate = MASTER_RATES
            .into_iter()
            .min_by(|a, b| ((a / rate).ln().abs()).total_cmp(&(b / rate).ln().abs()))
            .unwrap_or(rate);
        let imu_s: Vec<f64> = (first_shown..)
            .map_while(|n| clock.imu_time_s(n, model))
            .collect();
        (!imu_s.is_empty()).then_some(ClipClock {
            master_rate,
            shown: imu_s.len(),
            imu_s,
            from_pts: false,
        })
    }

    /// The opened stream's own frames at their clip times, `n / rate` for
    /// its `duration · rate` frames (rounded, one at least): a file with
    /// no usable record 4, whose frames only Sync's offset can place.
    pub fn pts(video: &MediaVideo) -> ClipClock {
        let rate = video.rate.as_rational();
        let fps = rate.num() as f64 / rate.den() as f64;
        let d = video.duration.as_rational();
        let seconds = d.num() as f64 / d.den() as f64;
        let frames = (seconds * fps).round().max(1.0) as usize;
        ClipClock {
            master_rate: fps,
            imu_s: (0..frames).map(|n| n as f64 / fps).collect(),
            from_pts: true,
            shown: frames,
        }
    }

    /// The master's frame rate, fps: the stream's own for a pts clock.
    pub fn master_rate(&self) -> f64 {
        self.master_rate
    }

    /// The master frames it places: record 4's items from the first
    /// shown on, a few past the master's last frame (camera's
    /// `FrameClock::stamps`).
    pub fn frame_count(&self) -> usize {
        self.imu_s.len()
    }

    /// Whether the times are the opened stream's pts, not exposure stamps.
    pub fn from_pts(&self) -> bool {
        self.from_pts
    }

    /// Every master frame's IMU time with `offset_s` added, record 4's
    /// items past the stream's end among them.
    pub fn frame_times(&self, offset_s: f64) -> Vec<f64> {
        self.imu_s.iter().map(|t| t + offset_s).collect()
    }

    /// The master frames the opened stream shows, its first frames: the
    /// count a stabilisation's frames outside are out of.
    pub fn shown_count(&self) -> usize {
        self.shown
    }

    /// The shown frames' IMU times with `offset_s` added: the frame times
    /// a stabilisation is made over. Record 4's items past the stream's
    /// last frame are left out: on a 4K120 X5 take the last of them lies
    /// past the IMU's last sample, and counting it called a good clock
    /// wrong (M4.10 on odin, take 4).
    pub fn shown_times(&self, offset_s: f64) -> Vec<f64> {
        self.imu_s[..self.shown]
            .iter()
            .map(|t| t + offset_s)
            .collect()
    }

    /// `self` with its shown frames cut to the opened stream's length at
    /// the master's rate (`duration · master_rate`, rounded; one at
    /// least, never more than it holds). An LRV is timed by its own
    /// duration, which is the master's.
    #[must_use]
    pub fn shown_by(mut self, video: &MediaVideo) -> ClipClock {
        let d = video.duration.as_rational();
        let seconds = d.num() as f64 / d.den() as f64;
        let frames = (seconds * self.master_rate).round();
        if frames.is_finite() && frames >= 1.0 {
            self.shown = (frames as usize).min(self.imu_s.len());
        }
        self
    }

    /// Clip seconds to IMU seconds, `offset_s` added: exact at a master
    /// frame's time, linear between, extrapolated by the rate past the
    /// ends.
    pub fn imu_time(&self, clip_s: f64, offset_s: f64) -> f64 {
        let n = self.imu_s.len();
        let (Some(&first), Some(&last)) = (self.imu_s.first(), self.imu_s.last()) else {
            return clip_s + offset_s;
        };
        let x = clip_s * self.master_rate;
        let nearest = x.round();
        let at = if (x - nearest).abs() <= 1e-9 * nearest.abs().max(1.0)
            && nearest >= 0.0
            && (nearest as usize) < n
        {
            self.imu_s[nearest as usize]
        } else if x <= 0.0 {
            first + x / self.master_rate
        } else if x >= (n - 1) as f64 {
            last + (x - (n - 1) as f64) / self.master_rate
        } else {
            let k = x.floor() as usize;
            let f = x - k as f64;
            self.imu_s[k] + (self.imu_s[k + 1] - self.imu_s[k]) * f
        };
        at + offset_s
    }

    /// IMU seconds to clip seconds (telemetry's times), the inverse of
    /// [`ClipClock::imu_time`] at the same `offset_s`.
    pub fn clip_time(&self, imu_s: f64, offset_s: f64) -> f64 {
        let t = imu_s - offset_s;
        let n = self.imu_s.len();
        let (Some(&first), Some(&last)) = (self.imu_s.first(), self.imu_s.last()) else {
            return t;
        };
        let x = if t <= first {
            (t - first) * self.master_rate
        } else if t >= last {
            (n - 1) as f64 + (t - last) * self.master_rate
        } else {
            let k = self.imu_s.partition_point(|&s| s <= t) - 1;
            let (a, b) = (self.imu_s[k], self.imu_s[k + 1]);
            k as f64 + (t - a) / (b - a)
        };
        x / self.master_rate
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
    /// The video's MP4 tables couldn't be read for the edit list
    /// (`mp4::track_timing` refused them: a fragmented file, tables too
    /// large, no such track), so the first coded frame was taken as the
    /// first shown: a file whose edit list hides a lead-in is then
    /// misplaced by the lead-in's length, and a surface may say so.
    /// False for a `from_pts` clock, which no edit list moves.
    pub lead_in_assumed: bool,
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
///
/// Record 3 must give two samples at least with increasing stamps
/// (fewer give no motion), else it is motion's
/// [`ImuError::NoneUsable`]. Record 4 absent or empty, or one that
/// camera's `frame_times` can't place (no field 24, or a field 24 no
/// stamp equals), gives the `from_pts` clock; record 4 that isn't whole
/// items is an error. A file whose MP4 tables can't be read for the
/// edit list is taken to show its first coded frame first, and its
/// report says so ([`MotionReport::lead_in_assumed`]).
pub fn read(path: &Path, video: &MediaVideo) -> Result<MediaMotion, MotionError> {
    may_block("analysing a clip's motion");
    let (mut file, trailer, metadata) = open(path)?;
    let model = measured(&trailer, &metadata)?;
    let form = ImuForm::of(&metadata);
    let bytes = read_record(&mut file, &trailer, IMU, form.max_bytes())?.unwrap_or_default();
    let imu = parse_imu(&bytes, &metadata)?;
    drop(bytes);
    if imu.samples.is_empty() {
        return Err(MotionError::NoImu);
    }
    let mut lead_in_assumed = false;
    let clock = match read_record(&mut file, &trailer, EXPOSURE, MAX_EXPOSURE)? {
        Some(b) if !b.is_empty() => {
            let exposure = parse_exposure(&b)?;
            let first_shown = match crate::mp4::track_timing(path, video.stream as usize) {
                Ok(t) => usize::try_from(t.first_shown).unwrap_or(usize::MAX),
                Err(_) => {
                    lead_in_assumed = true;
                    0
                }
            };
            frame_times(&exposure, &metadata)
                .ok()
                .and_then(|c| ClipClock::exposure(&c, model, first_shown))
        }
        _ => None,
    }
    .map(|c| c.shown_by(video))
    .unwrap_or_else(|| ClipClock::pts(video));
    let lead_in_assumed = lead_in_assumed && !clock.from_pts();
    let ranges_assumed = imu.ranges.is_some_and(|r| r.assumed);
    let samples = imu
        .samples
        .iter()
        .map(|s| ImuSample::new(s.t_s, s.gyro_rad_s, s.accel_g));
    let clip = ClipMotion::analyse(samples, Mount::new(model.rig_from_body))?;
    let series = &clip.series;
    if series.len() < 2 {
        let r = series.report();
        return Err(MotionError::Clip(ClipError::Imu(ImuError::NoneUsable {
            non_finite: r.non_finite,
            non_increasing: r.non_increasing,
        })));
    }
    let kept = series.samples();
    let span = kept[kept.len() - 1].t - kept[0].t;
    let report = MotionReport {
        samples: series.len(),
        rate_hz: (series.len() - 1) as f64 / span,
        form,
        ranges_assumed,
        lead_in_assumed,
        gaps: series.report().gaps,
        bias: clip.bias.source,
        trust: clip.fused.report.mean_trust,
    };
    Ok(MediaMotion {
        model,
        clip,
        clock,
        report,
    })
}

/// `path` opened, its trailer and its metadata read: no trailer is
/// [`MotionError::NotACamera`], as is no metadata.
fn open(path: &Path) -> Result<(File, Trailer, Metadata), MotionError> {
    let io = |error| CameraError::Io {
        part: spherecut_camera::Part::Tail,
        offset: 0,
        error,
    };
    let mut file = File::open(path).map_err(io)?;
    let len = file.metadata().map_err(io)?.len();
    let trailer = read_trailer(&mut file, len)?.ok_or(MotionError::NotACamera)?;
    let bytes =
        read_record(&mut file, &trailer, METADATA, MAX_METADATA)?.ok_or(MotionError::NotACamera)?;
    let metadata = parse_metadata(&bytes)?;
    Ok((file, trailer, metadata))
}

/// The measured model of a file whose record 3 the index lists with a
/// payload: [`MotionError::NoImu`] when it doesn't,
/// [`MotionError::UnmeasuredModel`] when no [`ImuModel`] is the file's.
fn measured(trailer: &Trailer, metadata: &Metadata) -> Result<&'static ImuModel, MotionError> {
    if !trailer.records.iter().any(|r| r.id == IMU && r.size > 0) {
        return Err(MotionError::NoImu);
    }
    ImuModel::of(metadata).ok_or_else(|| MotionError::UnmeasuredModel {
        field_2: metadata.model.clone().unwrap_or_default(),
    })
}

/// What [`cached`] keys a file's motion by: the file as the path names
/// it now, its fingerprint, and the video whose clock a pts clock is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MotionKey {
    path: PathBuf,
    fingerprint: Fingerprint,
    video: MediaVideo,
}

impl MotionKey {
    fn new(path: &Path, fp: &Fingerprint, video: &MediaVideo) -> MotionKey {
        MotionKey {
            path: std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
            fingerprint: fp.clone(),
            video: *video,
        }
    }
}

/// A process-wide cache of the last [`CACHED`] values, the most recent
/// last: a hit moves to the end, an insert drops the first when full.
struct Lru<K, V>(Mutex<Vec<(K, Arc<V>)>>);

impl<K: PartialEq, V> Lru<K, V> {
    const fn new() -> Lru<K, V> {
        Lru(Mutex::new(Vec::new()))
    }

    /// The value for `key`, or one `make` makes with no lock held. Of two
    /// threads that make the same key's at once, the first to insert
    /// wins and both get its value; an error is not kept.
    fn get_or<E>(&self, key: K, make: impl FnOnce() -> Result<V, E>) -> Result<Arc<V>, E> {
        if let Some(v) = self.hit(&key) {
            return Ok(v);
        }
        let made = Arc::new(make()?);
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(i) = entries.iter().position(|(k, _)| *k == key) {
            let entry = entries.remove(i);
            let v = entry.1.clone();
            entries.push(entry);
            return Ok(v);
        }
        if entries.len() >= CACHED {
            entries.remove(0);
        }
        entries.push((key, made.clone()));
        Ok(made)
    }

    fn hit(&self, key: &K) -> Option<Arc<V>> {
        let mut entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let i = entries.iter().position(|(k, _)| k == key)?;
        let entry = entries.remove(i);
        let v = entry.1.clone();
        entries.push(entry);
        Some(v)
    }
}

/// The files' motion, by [`MotionKey`].
static MOTIONS: Lru<MotionKey, MediaMotion> = Lru::new();

/// The stabilisers, by their file's key and the block bit for bit.
static STABILIZERS: Lru<(MotionKey, BlockBits), Stabilizer> = Lru::new();

/// A [`Stabilize`] block bit for bit, so that `-0.0` and `0.0` (and two
/// NaNs) are told apart as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BlockBits {
    mode: StabilizeMode,
    numbers: [u64; 4],
    max_correction: Option<u64>,
}

impl BlockBits {
    fn of(st: &Stabilize) -> BlockBits {
        BlockBits {
            mode: st.mode,
            numbers: [
                st.smoothing_s,
                st.heading_offset_deg,
                st.reference_s,
                st.sync_offset_ms,
            ]
            .map(f64::to_bits),
            max_correction: st.max_correction_deg.map(f64::to_bits),
        }
    }
}

/// [`read`], from a process-wide cache of the last four files, keyed by
/// the canonical path and `fp`.
///
/// # Errors
///
/// As [`read`]; an error is not cached.
pub fn cached(
    path: &Path,
    fp: &Fingerprint,
    video: &MediaVideo,
) -> Result<Arc<MediaMotion>, MotionError> {
    may_block("analysing a clip's motion");
    MOTIONS.get_or(MotionKey::new(path, fp, video), || read(path, video))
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
pub fn imu_present(path: &Path) -> Result<ImuPresence, MotionError> {
    let (_, trailer, metadata) = open(path)?;
    let model = measured(&trailer, &metadata)?;
    let bytes = trailer
        .records
        .iter()
        .find(|r| r.id == IMU)
        .map_or(0, |r| r.size);
    Ok(ImuPresence {
        model,
        form: ImuForm::of(&metadata),
        bytes,
    })
}

/// `S` for one media and one set of settings: the stabilisation over
/// every frame, made once.
#[derive(Debug)]
pub struct Stabilizer {
    motion: Arc<MediaMotion>,
    stabilize: Stabilize,
    track: StabilizedTrack,
    offset_s: f64,
}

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
        may_block("stabilising a clip");
        let offset_s = st.sync_offset_ms / 1000.0;
        let frames = motion.clock.shown_times(offset_s);
        let reference = motion.clock.imu_time(st.reference_s, offset_s);
        let track = motion.clip.stabilize(&frames, reference, &settings_of(st));
        Stabilizer {
            motion,
            stabilize: st.clone(),
            track,
            offset_s,
        }
    }

    /// The file's motion it was made from.
    pub fn motion(&self) -> &Arc<MediaMotion> {
        &self.motion
    }

    /// `S`, display from rig, for the source frame shown at clip time
    /// `clip_s`: a renderer turns its views by it
    /// (`render::ViewParams::turned`, D109).
    pub fn at_clip(&self, clip_s: f64) -> DQuat {
        self.track
            .at(self.motion.clock.imu_time(clip_s, self.offset_s))
    }

    /// The frames outside the IMU's span (motion's
    /// `StabilizedTrack::frames_outside`): above 0, the clock is wrong
    /// and the surfaces say "needs Sync" rather than show `S`.
    pub fn frames_outside(&self) -> usize {
        self.track.frames_outside()
    }

    /// What the JSON surfaces print of it.
    pub fn info(&self) -> StabilizeInfo {
        let st = &self.stabilize;
        StabilizeInfo {
            mode: st.mode,
            smoothing_s: st.smoothing_s,
            heading_offset_deg: st.heading_offset_deg,
            max_correction_deg: st.max_correction_deg,
            reference_s: st.reference_s,
            sync_offset_ms: st.sync_offset_ms,
            imu_time_s: None,
            frames_outside: self.frames_outside(),
            model: self.motion.model.model,
            clock: match self.motion.clock.from_pts {
                true => ClockKind::Pts,
                false => ClockKind::Exposure,
            },
        }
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
pub fn stabilizer_for(
    path: &Path,
    fp: &Fingerprint,
    video: &MediaVideo,
    st: &Stabilize,
) -> Result<Option<Arc<Stabilizer>>, MotionError> {
    if st.mode == StabilizeMode::Off {
        return Ok(None);
    }
    may_block("stabilising a clip");
    let key = (MotionKey::new(path, fp, video), BlockBits::of(st));
    STABILIZERS
        .get_or(key, || {
            cached(path, fp, video).map(|motion| Stabilizer::new(motion, st))
        })
        .map(Some)
}

/// [`stabilizer_for`] of `media`'s file and its `stabilize` block: the
/// renderers' one call (`Ok(None)` for Off).
///
/// # Errors
///
/// As [`cached`].
pub fn stabilizer(media: &Media) -> Result<Option<Arc<Stabilizer>>, MotionError> {
    stabilizer_for(
        &media.path,
        &media.fingerprint,
        &media.video,
        &media.stabilize,
    )
}

/// The schema's block as motion's settings: degrees to radians, a
/// `max_correction_deg` of `None` staying `None`, the mode by its name.
/// Lock's reference and the sync offset are the clock's, not settings.
pub fn settings_of(st: &Stabilize) -> spherecut_motion::Settings {
    Settings {
        mode: match st.mode {
            StabilizeMode::Off => Mode::Off,
            StabilizeMode::Lock => Mode::Lock,
            StabilizeMode::Follow => Mode::Follow,
            StabilizeMode::Free => Mode::Free,
        },
        smoothing_s: st.smoothing_s,
        heading_offset: st.heading_offset_deg.to_radians(),
        max_correction: st.max_correction_deg.map(f64::to_radians),
    }
}
