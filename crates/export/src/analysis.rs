//! The exposure match's analysis of a camera's pair (M3 plan 16; D72):
//! one driver, shared by the window's analysis job and the agent's D58
//! job.
//!
//! It reads the master, or its LRV when asked and verified (16: "on the
//! LRV when verified"), at the 4 Hz instants (every
//! `spherecut_render::seam::gain::every_n`-th frame, stored as
//! `Sampling::Every`) or at its keyframes. It opens both lenses by K1's
//! choice (`pair_decode_mode`, the export's own pair arm) and reads them
//! in lockstep on the job's one thread: frame by frame at 30 fps or less
//! (Rule A), and catching up past non-reference frames above it (Rule
//! B). While the viewer plays it stands aside ([`Pace::stand_aside`];
//! D56, D72) before the master's probe, before each open and before each
//! read. It ends on its cancel flag, finishing at most the frame (Rule A)
//! or the target (Rule B) in flight. It takes each pair's strips on the
//! caller's GPU or on the CPU, keeps only each sample's three ratios, and
//! gives the held, smoothed and clamped track as the
//! [`Gains::Auto`] to store, with its basis
//! (`spherecut_core::project::gains_basis`), its input (the file read,
//! its fingerprint and its sampling) and render's
//! `spherecut_render::seam::gain::ESTIMATOR`.
//!
//! Everything here that reads a file or decodes calls
//! [`spherecut_core::may_block`] and runs on a job's thread, never the
//! UI's (D34).

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use spherecut_core::cancel::StopToken;
use spherecut_core::may_block;
use spherecut_core::project::file::head_hash;
use spherecut_core::project::{
    Analysed, AnalysisInput, DualFisheye, Fingerprint, Gains, Sampling, gains_basis,
};
use spherecut_core::time::{FrameRate, Rational, Rounding, Time};
use spherecut_core::video::VideoPlanes;
use spherecut_media::backend::{
    DecodeMode, DecoderEvent, FfmpegBackend, MediaBackend, NextFrame, RearmSkip, SeekMode,
    SeekOutcome, VideoDecode, VideoFrame, VideoRequest,
};
use spherecut_media::camera::{companion_path, exposure_record, verify_companion};
use spherecut_media::doctor::{self, Check};
use spherecut_media::hw::{self, RenderNode};
use spherecut_media::probe::{ProbeReport, StreamKind, probe};
use spherecut_render::seam::{self, StripSpec, gain};
use spherecut_render::{LensFrame, PlaneSource, StillRenderer};
use spherecut_sphere::rig::Rig;

use crate::job::{self, DecodeReport, Decoder, Fallback};
use crate::pace::Pace;
use crate::pipeline;
use crate::source;
use crate::warning::lens_label;

/// The label of the one undo step an analysed track is recorded as (16;
/// D72), which the window's step and the agent's job both name, so that
/// the two can't drift.
pub const STEP_LABEL: &str = "Exposure match";

/// Which of the stream's frames an analysis reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frames {
    /// Every `spherecut_render::seam::gain::every_n`-th frame: the 4 Hz
    /// instants.
    FourHz,
    /// The stream's keyframes alone (16), which this slice measures on
    /// every take and offers to no one.
    Keyframes,
}

/// Where each pair's strips are taken.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "a request holds one, moved once into its job"
)]
pub enum StripsOn {
    /// On the CPU reference: the estimator's and this crate's analysis
    /// tests and Tier 2c (4.1 rule 2), and the window's or agent's job
    /// when no GPU device opens.
    Cpu,
    /// On the caller's device: the window's job's own (`Gpu::beside`) or
    /// the agent's headless one.
    Gpu(spherecut_render::Gpu),
}

/// How far an analysis has got, read from any thread while it runs.
#[derive(Debug, Default)]
pub struct Progress {
    /// The samples measured so far.
    pub samples_done: AtomicU64,
    /// The samples to measure.
    pub samples_total: AtomicU64,
    /// The frames handed out to the strips.
    pub frames_out: AtomicU64,
    /// Every frame the decoders decoded: raised after every decoder call
    /// (each open, whose first presented frame it decodes, each seek and
    /// each read of a frame) by the change in that decoder's own count,
    /// so that it is current at every stand-aside, each open's first
    /// frame and Rule B's skipped-to frames included.
    pub frames_decoded: AtomicU64,
}

/// Where the worker calls [`Request::at`], for the tests alone. Lens k
/// is by its place in `DualFisheye.tracks`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Point {
    /// After the master's probe.
    Probed,
    /// After lens k's open.
    Opened(usize),
    /// After lens `lens` decodes the frame of index `frame`.
    Decoded { lens: usize, frame: u64 },
}

/// The faults a test plants in an analysis, each off by default, in the
/// manner of the export's [`crate::ExportFault`]. Lens k is by its place
/// in `DualFisheye.tracks`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AnalysisFault {
    /// No stand-aside before lens k's open.
    pub no_aside_before_open: Option<usize>,
    /// A stand-aside before each target only, not before each frame.
    pub aside_per_target: bool,
    /// Rule A above 30 fps: every frame decoded, none skipped.
    pub rule_a_always: bool,
    /// Lens k read a frame late from sample s on, given as `(k, s)`.
    pub late: Option<(usize, usize)>,
    /// The LRV's halves given to the other places: each at the place of
    /// the stream the other shows.
    pub lrv_halves_swapped: bool,
    /// Rule B's skip after each target goes on in a stream that reorders
    /// its frames too (`RearmSkip::even_reordered`).
    pub rearm_reordered: bool,
    /// Rule A's first read made by a seek to the start, which decodes
    /// the open's frame a second time and counts it twice.
    pub reread_first: bool,
    /// Damaged frames measured as any other.
    pub damage_kept: bool,
}

/// One analysis. Lens k is by its place in `DualFisheye.tracks`.
pub struct Request<'a> {
    /// The master's path.
    pub path: &'a Path,
    /// The master's fingerprint, as the project holds it.
    pub fingerprint: Fingerprint,
    /// The media's source at the job's start: its tracks, front track,
    /// calibration, geometry, tune and gains.
    pub source: &'a DualFisheye,
    /// Which frames are read.
    pub frames: Frames,
    /// Read a verified LRV in the master's place: the window's job sets
    /// it; the agent's job and every Tier 2c call that measures the
    /// master never do, since agents and the export read the master
    /// always (D71).
    pub prefer_lrv: bool,
    /// Where the strips are taken.
    pub strips_on: StripsOn,
    /// The decoder, as the export's: `Auto` for K1's choice.
    pub decoder: Decoder,
    /// Doctor's decode checks of this machine, or none to run them once
    /// on the job's thread, as [`crate::ExportJob::decode_checks`].
    pub decode_checks: Option<Arc<[Check]>>,
    /// The window's pace, or none for agents and Tier 2c.
    pub pace: Option<&'a Pace>,
    /// The job's cancel flag, which is also each decoder's interrupt.
    pub cancel: Arc<AtomicBool>,
    /// The counts.
    pub progress: Arc<Progress>,
    /// The tests' hook, called at each [`Point`].
    #[doc(hidden)]
    pub at: Option<&'a (dyn Fn(Point) + Sync)>,
    /// The tests' faults, all off by default.
    #[doc(hidden)]
    pub fault: AnalysisFault,
}

impl fmt::Debug for Request<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("path", &self.path)
            .field("fingerprint", &self.fingerprint)
            .field("source", &self.source)
            .field("frames", &self.frames)
            .field("prefer_lrv", &self.prefer_lrv)
            .field("strips_on", &self.strips_on)
            .field("decoder", &self.decoder)
            .field("decode_checks", &self.decode_checks)
            .field("pace", &self.pace)
            .field("cancel", &self.cancel)
            .field("progress", &self.progress)
            .field("at", &self.at.is_some())
            .field("fault", &self.fault)
            .finish()
    }
}

/// An analysis's answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The [`Gains::Auto`] to store; its `input.file` says which file was
    /// read.
    pub gains: Gains,
    /// Each sample's ratios before the hold, by block.
    pub raw: Vec<[Option<f64>; 3]>,
    /// The segments' first samples.
    pub starts: Vec<usize>,
    /// Why record 4 gave no restarts, in the words of
    /// `spherecut_media::camera::ExposureRecordError`.
    pub one_segment: Option<String>,
    /// The samples whose target frame never came or is damaged, held.
    pub lost: Vec<usize>,
    /// Why a [`Request::prefer_lrv`] run read the master.
    pub lrv_passed_over: Option<String>,
    /// The decode path, as the export reports it.
    pub decode: DecodeReport,
    /// Every frame the decoders decoded.
    pub frames_decoded: u64,
}

/// Why an analysis gives no track. Lens k is by its place in
/// `DualFisheye.tracks`.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AnalysisError {
    /// The cancel flag was seen.
    #[error("the analysis was cancelled")]
    Cancelled,
    /// The pair can't be analysed: `crate::source::pair_refusal`'s words
    /// ("start" among them, for lenses whose first times differ, or not a
    /// camera's pair), or, under [`Frames::Keyframes`], why the stream's
    /// keyframes aren't evenly spaced.
    #[error("the pair can't be analysed: {0}")]
    Refused(String),
    /// Lens `lens` can't be opened.
    #[error("lens {lens} can't be opened: {why}")]
    Open { lens: usize, why: String },
    /// Lens `lens` can't be decoded.
    #[error("lens {lens} can't be decoded: {why}")]
    Decode { lens: usize, why: String },
    /// Lens `lens`'s frame at clip time `at` isn't the other lens's.
    #[error("lens {lens}'s frame at {at:?} isn't the other lens's: the pair's frames are apart")]
    Apart { lens: usize, at: Time },
    /// No sample had `MIN_SAMPLES` of any channel to measure.
    #[error("no frame had 200 samples of any channel to measure, so the exposure can't be matched")]
    Unmeasured,
    /// The lenses' strips can't be taken.
    #[error("the lenses' strips can't be taken: {0}")]
    Strips(String),
}

/// Why an answer no longer fits the media it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stale {
    /// The tune's basis moved.
    Basis,
    /// The tracks, front track, calibration or geometry changed.
    Pair,
    /// The stored gains changed meanwhile.
    Gains,
}

/// M3 plan 16's analysis of `request`, on the caller's thread, which is a
/// job's and never the UI's: the steps of the module doc in order, and
/// [`AnalysisError::Cancelled`] whenever the cancel flag is seen.
///
/// In order: a stand-aside and the cancel check; the master probed and
/// both lenses' timing tables read (the rate from lens 0's, the frames
/// the fewer of the two lenses' samples from the first shown); with
/// [`Request::prefer_lrv`], the LRV chosen when it is there, verified,
/// of the X5's rate and length, and its halves' streams among the
/// source's tracks, else [`Outcome::lrv_passed_over`] saying why; the targets ([`targets`]) and
/// [`Progress::samples_total`]; [`Point::Probed`]; the walk ([`walk`]'s
/// own, on the file chosen), each pair's strips taken and its three
/// ratios kept; record 4's restarts (`exposure_record` of the master,
/// mapped by the LRV's r); and the held, smoothed and clamped track.
/// [`AnalysisError::Unmeasured`] when no channel is measured at any
/// sample.
pub fn analyse(request: Request<'_>) -> Result<Outcome, AnalysisError> {
    may_block("analysing a camera's pair for the exposure match");
    stand_aside(&request);
    cancelled(&request)?;
    let master = read_master(&request)?;
    let mut lrv_passed_over = None;
    let mut lrv = None;
    if request.prefer_lrv {
        match lrv_of(&request, &master) {
            Ok(l) => lrv = Some(l),
            Err(why) => lrv_passed_over = Some(why),
        }
    }
    let (read, r, file, fingerprint) = match lrv {
        Some(Lrv {
            read,
            r,
            fingerprint,
        }) => (read, r, Analysed::Lrv, fingerprint),
        None => (master, 1, Analysed::Master, request.fingerprint.clone()),
    };
    let targets = targets(read.rate, read.frames, request.frames, &read.sync)?;
    let progress = &request.progress;
    progress
        .samples_total
        .store(targets.len() as u64, Ordering::Relaxed);
    at(&request, Point::Probed);

    let mut raw = vec![[None; 3]; targets.len()];
    let mut rig: Option<Rig> = None;
    let mut renderer: Option<StillRenderer> = None;
    let walked = walk_from(&request, &read, &targets, &mut |s, [a, b]| {
        if rig.is_none() {
            let built = request.source.rig([a.size().0, b.size().0]);
            rig = Some(built.map_err(|e| no_rig(request.path, &e))?);
        }
        let Some(rig) = rig.as_ref() else {
            return Err(AnalysisError::Refused("the rig wasn't built".into()));
        };
        let strips = match &request.strips_on {
            StripsOn::Cpu => seam::strips(rig, [a, b], &StripSpec::TIER1),
            StripsOn::Gpu(gpu) => renderer
                .get_or_insert_with(|| StillRenderer::new(gpu))
                .strips(
                    gpu,
                    [a, b].map(|frame| LensFrame {
                        frame,
                        from: PlaneSource::Bytes,
                    }),
                    rig,
                    &StripSpec::TIER1,
                ),
        }
        .map_err(|e| AnalysisError::Strips(e.to_string()))?;
        if let Some(slot) = raw.get_mut(s) {
            *slot = gain::frame_log_ratio(&strips);
        }
        progress.samples_done.fetch_add(1, Ordering::Relaxed);
        Ok(())
    })?;

    // Record 4's steps, at the master's frames.
    let at_master: Vec<u64> = targets.iter().map(|m| m * r).collect();
    let (starts, one_segment) = match exposure_record(request.path) {
        Ok(record) => (gain::restarts(&record.shutter_s, &at_master), None),
        Err(e) => (vec![0], Some(e.to_string())),
    };
    if raw.iter().flatten().all(Option::is_none) {
        return Err(AnalysisError::Unmeasured);
    }
    let held = gain::hold(&raw, &starts);
    let (rate_hz, frames) = match request.frames {
        Frames::FourHz => {
            let n = gain::every_n(read.rate);
            (gain::sample_rate_hz(read.rate, n), Sampling::Every { n })
        }
        Frames::Keyframes => {
            let g = match targets.as_slice() {
                [first, second, ..] => second - first,
                _ => read.frames.max(1),
            };
            let g = u32::try_from(g).unwrap_or(u32::MAX);
            (gain::sample_rate_hz(read.rate, g), Sampling::Keyframes {})
        }
    };
    let log_ratio = gain::smooth(&held, rate_hz, &starts)
        .into_iter()
        .map(|l| l.map(gain::to_f32))
        .collect();
    Ok(Outcome {
        gains: Gains::Auto {
            rate_hz,
            log_ratio,
            basis: gains_basis(&request.source.tune),
            input: AnalysisInput {
                file,
                fingerprint,
                frames,
            },
            estimator: gain::ESTIMATOR,
        },
        raw,
        starts,
        one_segment,
        lost: walked.lost,
        lrv_passed_over,
        decode: walked.decode,
        frames_decoded: walked.frames_decoded,
    })
}

/// The frames read of a stream of `frames` frames at `rate` (M3 plan 16's
/// 4 Hz instants, or its keyframes), ascending: under [`Frames::FourHz`],
/// k · n for every k with k · n < `frames`, n being
/// `spherecut_render::seam::gain::every_n(rate)`, `sync` unread; under
/// [`Frames::Keyframes`], the stream's keyframe indices, read from `sync`
/// (its `stss`, each entry less 1 and less the first shown frame), when
/// they are evenly spaced from 0, and [`AnalysisError::Refused`]
/// otherwise. Pure.
///
/// Under [`Frames::Keyframes`], `sync`'s indices at or past `frames` are
/// left out, and one keyframe alone, frame 0, is its own even spacing.
pub fn targets(
    rate: FrameRate,
    frames: u64,
    which: Frames,
    sync: &[u64],
) -> Result<Vec<u64>, AnalysisError> {
    match which {
        Frames::FourHz => {
            let n = u64::from(gain::every_n(rate));
            Ok((0..frames.div_ceil(n)).map(|k| k * n).collect())
        }
        Frames::Keyframes => {
            let keys: Vec<u64> = sync.iter().copied().filter(|&s| s < frames).collect();
            let Some(&first) = keys.first() else {
                return Err(AnalysisError::Refused(
                    "the stream lists no keyframe among its frames".into(),
                ));
            };
            if first != 0 {
                return Err(AnalysisError::Refused(format!(
                    "the stream's first keyframe is frame {first}, not frame 0"
                )));
            }
            let spacings: Vec<u64> = keys.windows(2).map(|w| w[1] - w[0]).collect();
            if spacings.windows(2).any(|w| w[0] != w[1]) || spacings.contains(&0) {
                return Err(AnalysisError::Refused(format!(
                    "the stream's keyframes aren't evenly spaced from frame 0: they are \
                     {spacings:?} frames apart"
                )));
            }
            Ok(keys)
        }
    }
}

/// The lockstep walk [`analyse`] makes over `targets` (M3 plan 16; D72),
/// by Rule A or B, standing aside, calling the hook and cancelling as it
/// does, handing each target's pair to `each` with the sample's index,
/// lens k at k. Open to other targets, for an out-of-sample pass.
///
/// It reads `request.path`, the master, always: a stand-aside and the
/// cancel check, the probe and the timing tables, [`Point::Probed`], and
/// then the walk [`analyse`] makes after its own probe. It answers the
/// decode path by the export's rule (`DecodeReport`); a target a lens
/// never reaches is left out of `each`'s calls.
#[expect(
    clippy::type_complexity,
    reason = "each's type is written out where walk takes it, as its callers read it"
)]
pub fn walk(
    request: &Request<'_>,
    targets: &[u64],
    each: &mut dyn FnMut(usize, [&VideoFrame; 2]) -> Result<(), AnalysisError>,
) -> Result<DecodeReport, AnalysisError> {
    may_block("walking a camera's pair for the exposure match");
    stand_aside(request);
    cancelled(request)?;
    let read = read_master(request)?;
    at(request, Point::Probed);
    walk_from(request, &read, targets, each).map(|w| w.decode)
}

/// Whether an answer asked for under `then` still fits `now` (M3 plan
/// 16's stale basis, and the key of a job whose answer is an edit, M3
/// plan amendment 14): the basis first (`gains_basis` of each tune), then
/// the tracks, front track, calibration and geometry, then the gains.
/// Pure.
///
/// [`Stale::Basis`] when the tunes' bases differ, whatever else does;
/// else [`Stale::Pair`] when the tracks, the front track, the
/// calibration or the geometry differ; else [`Stale::Gains`] when the
/// gains differ; else `Ok`. The tune's lens angles and stitch distance
/// are compared through its basis. What the basis leaves out is not
/// compared: the feather, each lens's centre, radius scale, ξ delta and
/// θ_max, the camera and the profile reference (M3 plan 16: the basis
/// hashes the rotations and q).
pub fn still_holds(then: &DualFisheye, now: &DualFisheye) -> Result<(), Stale> {
    if gains_basis(&then.tune) != gains_basis(&now.tune) {
        return Err(Stale::Basis);
    }
    if then.tracks != now.tracks
        || then.front_track != now.front_track
        || then.calibration != now.calibration
        || then.geometry != now.geometry
    {
        return Err(Stale::Pair);
    }
    if then.gains != now.gains {
        return Err(Stale::Gains);
    }
    Ok(())
}

/// Whether `source`'s gains are an Auto track whose basis isn't
/// `gains_basis(&source.tune)`, the stale track of M3 plan 16: false for
/// Off and Fixed. Pure.
pub fn track_is_stale(source: &DualFisheye) -> bool {
    match &source.gains {
        Gains::Auto { basis, .. } => *basis != gains_basis(&source.tune),
        Gains::Off {} | Gains::Fixed { .. } => false,
    }
}

// The walk.

/// The LRV's halves by the camera file's lens track: the left half (0)
/// is track 1's and the right (1) track 0's, as the X5 row of camera's
/// table of cameras says (`lrv_half_track`, `[1, 0]`), which the export
/// can't read, since it doesn't depend on camera; synth's LRV is laid
/// out the same (`LrvSpec`).
const LRV_HALF_TRACK: [usize; 2] = [1, 0];

/// Each of the LRV's halves' place in `tracks`, the source's: half h
/// shows the file's lens stream `file[LRV_HALF_TRACK[h]]` (`file` the
/// camera file's lens streams, by file track), and goes where `tracks`
/// names that stream. None when the file names no lens streams, or
/// either half's stream isn't among `tracks`. Pure.
fn lrv_places(tracks: [u32; 2], file: Option<[usize; 2]>) -> Option<[usize; 2]> {
    let file = file?;
    let place = |h: usize| {
        let stream = file[LRV_HALF_TRACK[h]];
        tracks.iter().position(|&t| t as usize == stream)
    };
    Some([place(0)?, place(1)?])
}

/// What a walk reads of its file before opening it.
struct Read {
    /// The master, or its LRV.
    path: PathBuf,
    /// The file's probe.
    report: ProbeReport,
    /// Its rate, from lens 0's timing tables (the LRV's one stream's).
    rate: FrameRate,
    /// The frames it shows from the first: the fewer of the two lenses'
    /// samples from each one's first shown (the LRV's one stream's).
    frames: u64,
    /// Lens 0's keyframes (the LRV's), as frame indices from the first
    /// shown, below `frames`.
    sync: Vec<u64>,
    /// The LRV's one stream, which holds both lenses side by side, and
    /// each half's place in `DualFisheye.tracks` ([`lrv_places`]), or
    /// none for the master's pair.
    lrv: Option<(usize, [usize; 2])>,
}

/// A verified LRV, as [`analyse`] reads it.
struct Lrv {
    read: Read,
    /// The master's rate over the LRV's: 1, 2 or 4.
    r: u64,
    /// The LRV's own fingerprint.
    fingerprint: Fingerprint,
}

/// What the walk gives besides the pairs.
struct Walked {
    decode: DecodeReport,
    /// The samples whose target a lens never reached.
    lost: Vec<usize>,
    /// Both decoders' counts at the end.
    frames_decoded: u64,
}

/// The rate, the frames shown and the keyframes of stream `stream` of
/// `path`, from its timing tables: the rate from the frame duration most
/// of its samples have, the frames from its first shown, and its sync
/// samples as frame indices from its first shown (every frame without
/// an `stss`).
fn timing(path: &Path, stream: usize) -> Result<(FrameRate, u64, Vec<u64>), String> {
    let t = FfmpegBackend::new()
        .track_timing(path, stream)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "it has no timing tables".to_owned())?;
    let frames = t.from_first_shown();
    let mut by_delta: BTreeMap<u32, u64> = BTreeMap::new();
    for &(n, d) in &t.stts {
        *by_delta.entry(d).or_default() += u64::from(n);
    }
    let delta = by_delta
        .into_iter()
        .filter(|&(d, _)| d > 0)
        .max_by_key(|&(_, n)| n)
        .map(|(d, _)| d)
        .ok_or_else(|| "its timing tables give its frames no duration".to_owned())?;
    let rate = Rational::new(i64::from(t.timescale), i64::from(delta))
        .and_then(FrameRate::new)
        .map_err(|e| e.to_string())?;
    let sync = match &t.stss {
        None => (0..frames).collect(),
        Some(s) => s
            .iter()
            .filter_map(|&n| u64::from(n).checked_sub(1 + t.first_shown))
            .filter(|&i| i < frames)
            .collect(),
    };
    Ok((rate, frames, sync))
}

/// The master's probe and its two lenses' timing.
fn read_master(request: &Request<'_>) -> Result<Read, AnalysisError> {
    let path = request.path;
    let report = probe(path)
        .map_err(|e| AnalysisError::Refused(format!("the master can't be probed: {e}")))?;
    let [t0, t1] = request.source.tracks;
    let read = |t: u32| {
        timing(path, t as usize).map_err(|e| {
            AnalysisError::Refused(format!(
                "the master's stream {t}'s timing tables can't be read: {e}"
            ))
        })
    };
    let (rate, frames0, sync) = read(t0)?;
    let (_, frames1, _) = read(t1)?;
    let frames = frames0.min(frames1);
    Ok(Read {
        path: path.to_path_buf(),
        report,
        rate,
        frames,
        sync: sync.into_iter().filter(|&i| i < frames).collect(),
        lrv: None,
    })
}

/// The master's LRV, when it is there, verified as its copy, and of the
/// X5's rate and length: the master's rate over r of 1, 2 or 4, and ⌈the
/// master's frames / r⌉ frames; and each of its halves placed where the
/// source names the stream it shows ([`lrv_places`]). Why not, in
/// words, otherwise.
fn lrv_of(request: &Request<'_>, master: &Read) -> Result<Lrv, String> {
    let Some(path) = companion_path(&master.report) else {
        return Err("there is no LRV: the master's name implies none".into());
    };
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    if !path.is_file() {
        return Err(format!(
            "there is no LRV beside the master: {name} isn't there"
        ));
    }
    let c = verify_companion(
        &master.report,
        request.path,
        spherecut_media::Source::path(&path),
    );
    if !c.verified {
        return Err(format!(
            "its LRV, {name}, isn't verified as its copy: {}",
            c.why.as_deref().unwrap_or("paired by name only")
        ));
    }
    let report = probe(&path).map_err(|e| format!("its LRV, {name}, can't be probed: {e}"))?;
    let stream = report
        .streams
        .iter()
        .find(|s| s.kind == StreamKind::Video)
        .map(|s| s.index)
        .ok_or_else(|| format!("its LRV, {name}, holds no video stream"))?;
    let (rate, frames, sync) =
        timing(&path, stream).map_err(|e| format!("its LRV's timing tables can't be read: {e}"))?;
    let over = master.rate.as_rational().checked_div(rate.as_rational());
    let Some(r) = [1, 2, 4]
        .into_iter()
        .find(|&r| over.is_ok_and(|o| o == Rational::from_integer(r)))
    else {
        return Err(format!(
            "its LRV's rate, {} fps, isn't the master's {} fps over 1, 2 or 4",
            rate.to_f64(),
            master.rate.to_f64()
        ));
    };
    let r = r.unsigned_abs();
    let want = master.frames.div_ceil(r);
    if frames != want {
        return Err(format!(
            "its LRV holds {frames} frames, where the master's {} at r {r} make {want}",
            master.frames
        ));
    }
    let tracks = request.source.tracks;
    let file = master.report.camera_file.lenses.as_ref().map(|l| l.tracks);
    let Some(place) = lrv_places(tracks, file) else {
        return Err(format!(
            "the source's tracks {tracks:?} aren't its file's lens streams, which its LRV's \
             halves show"
        ));
    };
    let fingerprint = std::fs::metadata(&path)
        .and_then(|m| {
            Ok(Fingerprint {
                bytes: m.len(),
                head: head_hash(&path)?,
            })
        })
        .map_err(|e| format!("its LRV, {name}, can't be read: {e}"))?;
    Ok(Lrv {
        read: Read {
            path,
            report,
            rate,
            frames,
            sync,
            lrv: Some((stream, place)),
        },
        r,
        fingerprint,
    })
}

/// [`Request::at`] at `point`, where there is one.
fn at(request: &Request<'_>, point: Point) {
    if let Some(at) = request.at {
        at(point);
    }
}

/// [`Pace::stand_aside`] where `request` has a pace, ended by its cancel
/// flag.
fn stand_aside(request: &Request<'_>) {
    if let Some(pace) = request.pace {
        let cancel = &request.cancel;
        pace.stand_aside(|| cancel.load(Ordering::Relaxed));
    }
}

/// [`AnalysisError::Cancelled`] once the cancel flag is set.
fn cancelled(request: &Request<'_>) -> Result<(), AnalysisError> {
    if request.cancel.load(Ordering::Relaxed) {
        Err(AnalysisError::Cancelled)
    } else {
        Ok(())
    }
}

/// The export's words for a source that makes no rig.
fn no_rig(path: &Path, e: &impl fmt::Display) -> AnalysisError {
    AnalysisError::Refused(format!("{}'s source makes no rig: {e}", path.display()))
}

/// The calibration block that reads the lens at `place`, as the export's
/// `block_of` finds it.
fn block_of(rig: &Rig, place: usize) -> Option<usize> {
    rig.lenses.iter().position(|l| l.track == place)
}

/// One lens's decoder, as the walk reads it.
struct Lens {
    dec: Box<dyn VideoDecode>,
    /// The decoder's count as last raised into [`Progress::frames_decoded`].
    counted: u64,
    /// Its first read was made, for [`AnalysisFault::reread_first`].
    started: bool,
    /// A frame read past the target it was read for, kept for the next.
    ahead: Option<Arc<VideoFrame>>,
    /// Its stream ended.
    ended: bool,
    /// How far the damage met so far may reach: the last frame whose
    /// errors the decoder concealed, or [`READ_AHEAD`] past the last one
    /// known good before a `Damaged` event. Every frame from there to the
    /// file's next keyframe may be predicted from a damaged picture. The
    /// export stops at such a file, so their samples are held (M3.21's
    /// review).
    hurt: Option<u64>,
    /// What it last handed out is such a frame.
    damaged: bool,
}

/// How far past the last good frame the damage a decoder says may lie, in
/// frames: FFmpeg decodes up to 16 at once, and may meet it that much
/// before the frame it hands out.
const READ_AHEAD: u64 = 16;

/// How the walk reaches each target.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Frame by frame from the start: at 30 fps or less.
    A,
    /// Catching up past the frames before each target, which the decoder
    /// skips where nothing refers to them: above 30 fps.
    B,
    /// A keyframe seek to each target ([`Frames::Keyframes`]).
    Keyframes,
}

/// The walk's state across its lenses.
struct Walker<'w, 'a> {
    request: &'w Request<'a>,
    rate: FrameRate,
    /// The file's keyframes ([`Read::sync`]).
    sync: &'w [u64],
    rule: Rule,
    stop: StopToken,
    seen: pipeline::Seen,
    /// Each lens's label, as the export leads a fallback's reason with it.
    labels: [Option<String>; 2],
    /// This target's first decoder call has stood aside, for
    /// [`AnalysisFault::aside_per_target`].
    stood: bool,
    /// Under Rule B, the skip that goes on after each target's catch-up
    /// ([`RearmSkip`]): to the next target's time.
    rearm: Option<RearmSkip>,
}

impl Walker<'_, '_> {
    fn stopped(&self) -> bool {
        self.request.cancel.load(Ordering::Relaxed)
    }

    /// Before each decoder call: a stand-aside, or under
    /// [`AnalysisFault::aside_per_target`] only before a target's first,
    /// and the cancel check.
    fn before_call(&mut self) -> Result<(), AnalysisError> {
        if !(self.request.fault.aside_per_target && self.stood) {
            stand_aside(self.request);
        }
        self.stood = true;
        cancelled(self.request)
    }

    /// [`Progress::frames_decoded`] raised by the change in `lens`'s
    /// count since the last call.
    fn counted(&self, lens: &mut Lens) {
        let now = lens.dec.stats().frames_decoded;
        let more = now.saturating_sub(lens.counted);
        lens.counted = now;
        self.request
            .progress
            .frames_decoded
            .fetch_add(more, Ordering::Relaxed);
    }

    /// A decoder call's error: Cancel while the flag is set, else lens
    /// `k`'s.
    fn failed(&self, k: usize, e: &impl fmt::Display) -> AnalysisError {
        if self.stopped() {
            AnalysisError::Cancelled
        } else {
            AnalysisError::Decode {
                lens: k,
                why: e.to_string(),
            }
        }
    }

    /// Frame `m`'s time.
    fn time(&self, m: u64) -> Result<Time, AnalysisError> {
        i64::try_from(m)
            .map_err(|e| e.to_string())
            .and_then(|m| self.rate.frame_to_time(m).map_err(|e| e.to_string()))
            .map_err(|e| AnalysisError::Refused(format!("frame {m}'s time: {e}")))
    }

    /// `frame`'s index, the frame nearest its time.
    fn index(&self, k: usize, frame: &VideoFrame) -> Result<u64, AnalysisError> {
        self.rate
            .time_to_frame(frame.time, Rounding::Nearest)
            .map_err(|e| e.to_string())
            .and_then(|i| u64::try_from(i).map_err(|e| e.to_string()))
            .map_err(|e| self.failed(k, &format!("a frame at {:?}: {e}", frame.time)))
    }

    /// Lens `k`'s decoder opened on `stream` of `path`, its first frame
    /// counted, then [`Point::Opened`].
    fn open(
        &mut self,
        backend: &FfmpegBackend,
        path: &Path,
        stream: usize,
        decode: DecodeMode,
        k: usize,
    ) -> Result<Lens, AnalysisError> {
        let req = VideoRequest {
            stream: Some(stream),
            decode,
            interrupt: Arc::clone(&self.request.cancel),
            rearm_skip: self.rearm,
            ..VideoRequest::default()
        };
        let dec = backend.open_video(path, &req).map_err(|e| {
            if self.stopped() {
                AnalysisError::Cancelled
            } else {
                AnalysisError::Open {
                    lens: k,
                    why: e.to_string(),
                }
            }
        })?;
        let mut lens = Lens {
            dec,
            counted: 0,
            started: false,
            ahead: None,
            ended: false,
            hurt: None,
            damaged: false,
        };
        self.counted(&mut lens);
        at(self.request, Point::Opened(k));
        Ok(lens)
    }

    /// `frame`, which `lens`, lens `k`, handed out: its index,
    /// [`Point::Decoded`], the decode path seen and whether it is damaged
    /// ([`Lens::damaged`]).
    fn received(
        &mut self,
        lens: &mut Lens,
        k: usize,
        frame: &VideoFrame,
    ) -> Result<u64, AnalysisError> {
        let i = self.index(k, frame)?;
        let tick = lens.dec.info().time_base;
        let mut hurt = frame.concealed.then_some(i);
        for e in lens.dec.take_events() {
            if let DecoderEvent::Damaged { last_good_pts, .. } = e {
                // Counted back from this frame: its index less the time
                // between the two. With none good, from the start.
                let good = last_good_pts.map_or(0, |pts| {
                    let ticks = Rational::from_integer(frame.pts.saturating_sub(pts).max(0));
                    let back = tick.checked_mul(ticks).ok().map(Time::seconds);
                    let back = back
                        .and_then(|t| self.rate.time_to_frame(t, Rounding::Nearest).ok())
                        .and_then(|b| u64::try_from(b).ok());
                    i.saturating_sub(back.unwrap_or(i))
                });
                hurt = hurt.max(Some(good + READ_AHEAD));
            }
        }
        // The damage before it ends at a keyframe, which the walk may
        // have passed over: the file's table says where they are.
        let ended = |h: u64| self.sync.iter().any(|&key| h < key && key <= i);
        lens.hurt = lens.hurt.filter(|&h| !ended(h)).max(hurt);
        lens.damaged = lens.hurt.is_some_and(|h| !ended(h));
        at(self.request, Point::Decoded { lens: k, frame: i });
        self.seen.saw(frame, k, self.labels[k].as_deref());
        Ok(i)
    }

    /// Lens `k`'s next frame, or none at its stream's end.
    fn next(
        &mut self,
        lens: &mut Lens,
        k: usize,
    ) -> Result<Option<Arc<VideoFrame>>, AnalysisError> {
        let got = lens.dec.next_frame(&self.stop);
        self.counted(lens);
        match got {
            Ok(NextFrame::Frame(f)) => Ok(Some(f)),
            Ok(NextFrame::End) if self.stopped() => Err(AnalysisError::Cancelled),
            Ok(NextFrame::End) => Ok(None),
            Ok(NextFrame::Stopped) => Err(AnalysisError::Cancelled),
            Err(e) => Err(self.failed(k, &e)),
        }
    }

    /// Lens `k`'s seek to `t`, keyframe first.
    fn seek(
        &mut self,
        lens: &mut Lens,
        k: usize,
        t: Time,
    ) -> Result<Arc<VideoFrame>, AnalysisError> {
        let got = lens.dec.seek(t, SeekMode::Keyframe, &self.stop);
        self.counted(lens);
        match got {
            Ok(SeekOutcome::Frame { frame, .. }) => Ok(frame),
            Ok(SeekOutcome::Stopped) => Err(AnalysisError::Cancelled),
            Err(e) => Err(self.failed(k, &e)),
        }
    }

    /// Lens `k`'s frame `m` by the walk's rule, or none when the lens
    /// never reaches it: its stream ends first, or a frame after it comes
    /// first, which is kept for the next target.
    fn advance(
        &mut self,
        lens: &mut Lens,
        k: usize,
        m: u64,
    ) -> Result<Option<Arc<VideoFrame>>, AnalysisError> {
        if self.rule == Rule::Keyframes {
            self.before_call()?;
            let t = self.time(m)?;
            let f = self.seek(lens, k, t)?;
            self.received(lens, k, &f)?;
            return Ok(Some(f));
        }
        loop {
            let got = if let Some(f) = lens.ahead.take() {
                Some(f)
            } else if lens.ended {
                return Ok(None);
            } else {
                let got = match self.rule {
                    Rule::B => {
                        let half = self
                            .rate
                            .frame_duration()
                            .as_rational()
                            .checked_div(Rational::from_integer(2))
                            .map(Time::seconds);
                        let until = self
                            .time(m)?
                            .checked_sub(half.unwrap_or(Time::ZERO))
                            .unwrap_or(Time::ZERO)
                            .max(Time::ZERO);
                        self.before_call()?;
                        lens.dec.catch_up(Some(until));
                        self.before_call()?;
                        self.next(lens, k)?
                    }
                    // The open's frame is the decoder's next: no seek
                    // back to it, which would decode it again.
                    _ if self.request.fault.reread_first && !lens.started => {
                        self.before_call()?;
                        lens.started = true;
                        Some(self.seek(lens, k, Time::ZERO)?)
                    }
                    _ => {
                        self.before_call()?;
                        self.next(lens, k)?
                    }
                };
                let Some(f) = got else {
                    lens.ended = true;
                    return Ok(None);
                };
                self.received(lens, k, &f)?;
                Some(f)
            };
            let Some(f) = got else {
                return Ok(None);
            };
            match self.index(k, &f)?.cmp(&m) {
                std::cmp::Ordering::Equal => return Ok(Some(f)),
                std::cmp::Ordering::Greater => {
                    lens.ahead = Some(f);
                    return Ok(None);
                }
                std::cmp::Ordering::Less => {}
            }
        }
    }

    /// Lens `k`'s frame after the one it handed out, for
    /// [`AnalysisFault::late`].
    fn one_more(
        &mut self,
        lens: &mut Lens,
        k: usize,
    ) -> Result<Option<Arc<VideoFrame>>, AnalysisError> {
        self.before_call()?;
        let Some(f) = self.next(lens, k)? else {
            lens.ended = true;
            return Ok(None);
        };
        self.received(lens, k, &f)?;
        Ok(Some(f))
    }
}

/// The walk of `read`'s file over `targets`: the opens, then each
/// target's pair handed to `each`. The private walker [`walk`] and
/// [`analyse`] share, each calling it after its own probe.
#[expect(
    clippy::type_complexity,
    reason = "each's type is walk's, written out as walk's is"
)]
fn walk_from(
    request: &Request<'_>,
    read: &Read,
    targets: &[u64],
    each: &mut dyn FnMut(usize, [&VideoFrame; 2]) -> Result<(), AnalysisError>,
) -> Result<Walked, AnalysisError> {
    let [t0, t1] = request.source.tracks;
    if t0 == t1 {
        // check_tracks's words, less the media's id: the lock compares a
        // stream with itself and finds it whole, so pair_refusal can't.
        return Err(AnalysisError::Refused(format!(
            "the source's tracks name stream {t0} twice: each lens is a stream of its own"
        )));
    }
    let path = read.path.as_path();
    let node = match &request.strips_on {
        StripsOn::Gpu(gpu) => job::render_node(gpu),
        StripsOn::Cpu => hw::render_node(None, None),
    };
    let backend = FfmpegBackend::on_node(node.clone());
    let rule = match request.frames {
        Frames::Keyframes => Rule::Keyframes,
        Frames::FourHz
            if read.rate.as_rational() > Rational::from_integer(30)
                && !request.fault.rule_a_always =>
        {
            Rule::B
        }
        Frames::FourHz => Rule::A,
    };
    let mut w = Walker {
        request,
        rate: read.rate,
        sync: &read.sync,
        rule,
        stop: StopToken::never(),
        seen: pipeline::Seen::default(),
        labels: [None, None],
        stood: false,
        rearm: match rule {
            Rule::B => Some(RearmSkip {
                span: rearm_span(read.rate, targets)?,
                even_reordered: request.fault.rearm_reordered,
            }),
            _ => None,
        },
    };
    let progress = &request.progress;
    let mut lost = Vec::new();

    // The LRV: one decoder, each frame split into its halves.
    if let Some((stream, place)) = read.lrv {
        stand_aside(request);
        cancelled(request)?;
        let mut lens = w.open(&backend, path, stream, DecodeMode::Software, 0)?;
        for (s, &m) in targets.iter().enumerate() {
            w.stood = false;
            let Some(f) = w.advance(&mut lens, 0, m)? else {
                lost.push(s);
                continue;
            };
            if lens.damaged && !request.fault.damage_kept {
                lost.push(s);
                continue;
            }
            let halves = halves(&f).map_err(|why| AnalysisError::Decode { lens: 0, why })?;
            let mut by_place: [Option<VideoFrame>; 2] = [None, None];
            for (h, half) in halves.into_iter().enumerate() {
                let k = if request.fault.lrv_halves_swapped {
                    1 - place[h]
                } else {
                    place[h]
                };
                by_place[k] = Some(half);
            }
            let [Some(a), Some(b)] = &by_place else {
                return Err(AnalysisError::Decode {
                    lens: 0,
                    why: "the LRV's halves don't make a lens each".into(),
                });
            };
            progress.frames_out.fetch_add(2, Ordering::Relaxed);
            each(s, [a, b])?;
        }
        return Ok(Walked {
            decode: DecodeReport {
                path: w.seen.path,
                fallback: w.seen.fallback,
            },
            lost,
            frames_decoded: lens.dec.stats().frames_decoded,
        });
    }

    // The master's pair, opened by K1's choice.
    let (mode, skipped) = pair_decode_mode(
        request.decoder,
        &read.report,
        t0,
        request.decode_checks.clone(),
        &node,
    );
    let mut lenses = Vec::with_capacity(2);
    for (k, t) in [t0, t1].into_iter().enumerate() {
        if request.fault.no_aside_before_open != Some(k) {
            stand_aside(request);
        }
        cancelled(request)?;
        lenses.push(w.open(&backend, path, t as usize, mode.clone(), k)?);
    }
    let [l0, l1] = lenses.as_mut_slice() else {
        return Err(AnalysisError::Refused(
            "a pair of other than two lenses".into(),
        ));
    };
    let infos = [l0.dec.info(), l1.dec.info()];
    if let Some(r) = source::pair_refusal(&backend, path, request.source, infos) {
        return Err(AnalysisError::Refused(r.message(path)));
    }
    let rig = request
        .source
        .rig([infos[0].size.0, infos[1].size.0])
        .map_err(|e| no_rig(path, &e))?;
    w.labels = [0, 1].map(|k| Some(lens_label(block_of(&rig, k), k)));

    for (s, &m) in targets.iter().enumerate() {
        w.stood = false;
        let mut pair = Vec::with_capacity(2);
        for (k, lens) in [&mut *l0, &mut *l1].into_iter().enumerate() {
            let Some(mut f) = w.advance(lens, k, m)? else {
                break;
            };
            if request
                .fault
                .late
                .is_some_and(|(late, from)| late == k && s >= from)
            {
                let Some(next) = w.one_more(lens, k)? else {
                    break;
                };
                f = next;
            }
            pair.push(f);
        }
        let [a, b] = pair.as_slice() else {
            lost.push(s);
            continue;
        };
        if (l0.damaged || l1.damaged) && !request.fault.damage_kept {
            lost.push(s);
            continue;
        }
        if rule != Rule::Keyframes {
            let at = w.time(m)?;
            for (k, f) in [a, b].into_iter().enumerate() {
                if w.index(k, f)? != m {
                    return Err(AnalysisError::Apart { lens: k, at });
                }
            }
            if a.time != b.time {
                return Err(AnalysisError::Apart { lens: 1, at });
            }
        }
        progress.frames_out.fetch_add(2, Ordering::Relaxed);
        each(s, [a, b])?;
    }
    Ok(Walked {
        decode: DecodeReport {
            path: w.seen.path,
            fallback: w.seen.fallback.or(skipped),
        },
        lost,
        frames_decoded: l0.dec.stats().frames_decoded + l1.dec.stats().frames_decoded,
    })
}

/// How far Rule B's skip goes on after each target's catch-up
/// ([`RearmSkip::span`]): the fewest frames from one target to the next,
/// so that the skip ends before any target's own packet. One frame for a
/// single target.
fn rearm_span(rate: FrameRate, targets: &[u64]) -> Result<Time, AnalysisError> {
    let gap = targets
        .windows(2)
        .filter_map(|w| w[1].checked_sub(w[0]).filter(|&g| g > 0))
        .min()
        .unwrap_or(1);
    i64::try_from(gap)
        .map_err(|e| e.to_string())
        .and_then(|g| rate.frame_to_time(g).map_err(|e| e.to_string()))
        .map_err(|e| AnalysisError::Refused(format!("{gap} frames' time: {e}")))
}

/// The LRV's `frame` split into its two halves, left then right, each an
/// owned frame of its own at the frame's times: the LRV is 2 · side wide
/// and side high, both lenses side by side at one scale
/// (insta360.md §2.3).
fn halves(frame: &VideoFrame) -> Result<[VideoFrame; 2], String> {
    let (w, h) = frame.size();
    if w != 2 * h {
        return Err(format!(
            "the LRV's picture is {w} × {h}, not two squares side by side"
        ));
    }
    let half = w / 2;
    let layout = frame.layout().clone();
    let mut planes = [Vec::new(), Vec::new()];
    let mut strides = [Vec::new(), Vec::new()];
    for (i, desc) in layout.planes.iter().enumerate() {
        let p = frame
            .plane(i)
            .ok_or_else(|| format!("the LRV's plane {i} isn't in memory"))?;
        let (pw, ph) = desc.size(w, h);
        let (hw, _) = desc.size(half, h);
        if pw != 2 * hw {
            return Err(format!(
                "the LRV's plane {i}, {pw} wide, doesn't split into two halves"
            ));
        }
        let row = desc.row_bytes(hw);
        for (side, (planes, strides)) in planes.iter_mut().zip(&mut strides).enumerate() {
            let mut bytes = Vec::with_capacity(row * ph as usize);
            for y in 0..ph {
                let r = p
                    .row(y, 2 * row)
                    .ok_or_else(|| format!("the LRV's plane {i} ends before its row {y}"))?;
                bytes.extend_from_slice(&r[side * row..(side + 1) * row]);
            }
            planes.push(bytes);
            strides.push(row);
        }
    }
    let layout = Arc::new(layout);
    let [p0, p1] = planes;
    let [s0, s1] = strides;
    let make = |planes, strides| {
        VideoFrame::owned(
            Arc::clone(&layout),
            (half, h),
            planes,
            strides,
            *frame.color(),
            (frame.pts, frame.time),
        )
        .map_err(|e| format!("the LRV's half: {e}"))
    };
    Ok([make(p0, s0)?, make(p1, s1)?])
}

/// K1's choice for a camera's pair (M3 plan amendment 4; D69),
/// `decode_choice`'s pair arm taken out so that the export and the
/// analysis make one choice: under `Auto`, the format of `stream` in
/// `report` by `stream_format`, `checks` as given or
/// `spherecut_media::doctor::decode_checks` run once on the caller's
/// thread, then `pair_decode`; D39's choice otherwise, as
/// `decode_choice`'s first branch.
pub(crate) fn pair_decode_mode(
    decoder: Decoder,
    report: &ProbeReport,
    stream: u32,
    checks: Option<Arc<[Check]>>,
    node: &RenderNode,
) -> (DecodeMode, Option<Fallback>) {
    let format = pipeline::stream_format(report, stream);
    if decoder != Decoder::Auto {
        // `pair_decode`'s first branch: D39's choice, which reads no check.
        return pipeline::pair_decode(decoder, format, &[], node);
    }
    let checks: Arc<[Check]> = checks.unwrap_or_else(|| {
        let since = Instant::now();
        let checks = doctor::decode_checks(&node.path);
        tracing::info!(
            "doctor's decode checks for the export's decode path took {:.3} s",
            since.elapsed().as_secs_f64()
        );
        checks.into()
    });
    pipeline::pair_decode(decoder, format, &checks, node)
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// Each half goes where the source names the stream it shows: under
    /// the file's order [0, 1] the left half (stream 1's) at place 1,
    /// under [1, 0] at place 0, and the same by stream, not by file track,
    /// for a file whose lens streams are 1 and 2. Control: the halves
    /// placed by file track whatever the source's order, as the walk
    /// placed them before, misplace them under [1, 0].
    #[test]
    fn the_lrv_halves_go_where_the_source_names_their_streams() {
        let cases = [
            ([0, 1], Some([0, 1]), Some([1, 0])),
            ([1, 0], Some([0, 1]), Some([0, 1])),
            ([1, 2], Some([1, 2]), Some([1, 0])),
            ([2, 1], Some([1, 2]), Some([0, 1])),
        ];
        let placed = |by: &dyn Fn([u32; 2], Option<[usize; 2]>) -> Option<[usize; 2]>| {
            let wrong: Vec<_> = cases
                .iter()
                .filter(|&&(tracks, file, want)| by(tracks, file) != want)
                .map(|&(tracks, file, _)| (tracks, file, by(tracks, file)))
                .collect();
            if wrong.is_empty() { Ok(()) } else { Err(wrong) }
        };
        placed(&lrv_places).unwrap();

        // Control: by file track, whatever the source's order.
        let by_track = |_: [u32; 2], _: Option<[usize; 2]>| Some(LRV_HALF_TRACK);
        let e = must_fail("by file track", placed(&by_track));
        assert_eq!(e.len(), 2, "{e:?}");
    }

    /// A source whose tracks aren't the file's lens streams in either
    /// order, or a file that names none, gives the halves no place, so
    /// that `lrv_of` passes the LRV over for the master. Control: the
    /// file's own order places them.
    #[test]
    fn the_lrv_halves_have_no_place_under_tracks_that_arent_the_files_lenses() {
        let none = |tracks: [u32; 2], file: Option<[usize; 2]>| match lrv_places(tracks, file) {
            None => Ok(()),
            Some(p) => Err(format!("{tracks:?} of a file of {file:?} placed {p:?}")),
        };
        none([0, 2], Some([0, 1])).unwrap();
        none([2, 3], Some([0, 1])).unwrap();
        none([0, 1], None).unwrap();

        // Control: the file's own order.
        let e = must_fail("the file's own order", none([0, 1], Some([0, 1])));
        assert!(e.contains("[1, 0]"), "{e}");
    }

    /// A field of synth's X5 master's metadata, `InsvSpec::small()`'s
    /// record 1, as the string it writes: field 2, the model, and 3, the
    /// firmware, are the strings the X5's files name, by which camera's
    /// table finds its X5 row.
    fn synth_x5_field(number: u32) -> String {
        use spherecut_synth::insv::{InsvSpec, Value};
        let records = InsvSpec::small().records;
        let field = records.metadata.iter().find(|f| f.number == number);
        match field.map(|f| &f.value) {
            Some(Value::Bytes(b)) => String::from_utf8(b.clone()).unwrap(),
            other => panic!("synth's field {number} is {other:?}, not a string"),
        }
    }

    /// Export's LRV rule, `lrv_places` with its `LRV_HALF_TRACK`, and
    /// media's half rule on camera's table,
    /// `spherecut_media::lrv::columns_of`, agree for every source and file
    /// of two distinct lens streams of three: wherever `lrv_places` puts
    /// half h, media gives that member `(h × side, side)`, and neither
    /// places the halves where the other doesn't. The camera is synth's
    /// X5 master's, its model and firmware ([`synth_x5_field`]), typed
    /// nowhere here, so media reads the half order from camera's X5 row
    /// (`known::lookup`, `lrv_half_track`), which export can't read,
    /// having no camera edge: the test holds `LRV_HALF_TRACK` to that
    /// row (a model the table didn't know would get that row too, with
    /// its notice). Media's test of the row's half order
    /// (`columns_follow_the_x5_rows_half_order_in_both_source_orders`)
    /// holds the X5's model to the row itself, model "X5" and no notice.
    /// Control: media's `columns` with the half order `[0, 1]`
    /// disagrees.
    #[test]
    fn lrv_places_agrees_with_medias_columns() {
        type Rule<'a> = &'a dyn Fn([u32; 2], [usize; 2]) -> Option<[(u32, u32); 2]>;
        let side = 832;
        let (model, firmware) = (synth_x5_field(2), synth_x5_field(3));
        let pairs: Vec<[u32; 2]> = (0..3)
            .flat_map(|a| (0..3).filter(move |&b| b != a).map(move |b| [a, b]))
            .collect();
        assert_eq!(pairs.len(), 6);
        // The check: every source and file under `rule`. The cases that
        // placed the halves.
        let agree = |rule: Rule<'_>| -> Result<usize, String> {
            let mut placed = 0;
            for &tracks in &pairs {
                for f in &pairs {
                    let file = f.map(|s| s as usize);
                    let places = lrv_places(tracks, Some(file));
                    let columns = rule(tracks, file);
                    match (places, columns) {
                        (None, None) => {}
                        (Some(p), Some(c))
                            if (0..2u32).all(|h| c[p[h as usize]] == (h * side, side)) =>
                        {
                            placed += 1;
                        }
                        (p, c) => {
                            return Err(format!(
                                "tracks {tracks:?} of a file of {file:?}: places {p:?}, columns {c:?}"
                            ));
                        }
                    }
                }
            }
            Ok(placed)
        };
        // Placed exactly where the source's tracks are the file's two
        // lens streams, in either order.
        let table = |tracks: [u32; 2], file: [usize; 2]| {
            spherecut_media::lrv::columns_of(&model, &firmware, tracks, file, side)
        };
        assert_eq!(agree(&table), Ok(12));

        // Control: the half order the other way.
        let other = |tracks: [u32; 2], file: [usize; 2]| {
            spherecut_media::lrv::columns(tracks, file, [0, 1], side)
        };
        let e = must_fail("the half order [0, 1]", agree(&other));
        assert_eq!(
            e,
            "tracks [0, 1] of a file of [0, 1]: places Some([1, 0]), \
             columns Some([(0, 832), (832, 832)])"
        );
    }
}
