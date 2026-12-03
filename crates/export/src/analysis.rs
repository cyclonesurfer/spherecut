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
//!
//! M3.15 unit (a) builds it, every function being a `todo!()` until then.

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::Instant;

use spherecut_core::project::{DualFisheye, Fingerprint, Gains};
use spherecut_core::time::{FrameRate, Time};
use spherecut_media::backend::{DecodeMode, VideoFrame};
use spherecut_media::doctor::{self, Check};
use spherecut_media::hw::RenderNode;
use spherecut_media::probe::ProbeReport;

use crate::job::{DecodeReport, Decoder, Fallback};
use crate::pace::Pace;
use crate::pipeline;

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
    /// On the CPU reference: the tests and Tier 2c (4.1 rule 2).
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
    /// The LRV's halves given to the other tracks.
    pub lrv_halves_swapped: bool,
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
    /// The samples whose target frame never came, held.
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
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn analyse(request: Request<'_>) -> Result<Outcome, AnalysisError> {
    todo!("M3.15 unit (a)")
}

/// The frames read of a stream of `frames` frames at `rate` (M3 plan 16's
/// 4 Hz instants, or its keyframes), ascending: under [`Frames::FourHz`],
/// k · n for every k with k · n < `frames`, n being
/// `spherecut_render::seam::gain::every_n(rate)`, `sync` unread; under
/// [`Frames::Keyframes`], the stream's keyframe indices, read from `sync`
/// (its `stss`, each entry less 1 and less the first shown frame), when
/// they are evenly spaced from 0, and [`AnalysisError::Refused`]
/// otherwise. Pure.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn targets(
    rate: FrameRate,
    frames: u64,
    which: Frames,
    sync: &[u64],
) -> Result<Vec<u64>, AnalysisError> {
    todo!("M3.15 unit (a)")
}

/// The lockstep walk [`analyse`] makes over `targets` (M3 plan 16; D72),
/// by Rule A or B, standing aside, calling the hook and cancelling as it
/// does, handing each target's pair to `each` with the sample's index,
/// lens k at k. Open to other targets, for an out-of-sample pass.
#[expect(
    clippy::type_complexity,
    reason = "each's type is written out where walk takes it, as its callers read it"
)]
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn walk(
    request: &Request<'_>,
    targets: &[u64],
    each: &mut dyn FnMut(usize, [&VideoFrame; 2]) -> Result<(), AnalysisError>,
) -> Result<DecodeReport, AnalysisError> {
    todo!("M3.15 unit (a)")
}

/// Whether an answer asked for under `then` still fits `now` (M3 plan
/// 16's stale basis, and the key of a job whose answer is an edit, M3
/// plan amendment 14): the basis first (`gains_basis` of each tune), then
/// the tracks, front track, calibration and geometry, then the gains.
/// Pure.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn still_holds(then: &DualFisheye, now: &DualFisheye) -> Result<(), Stale> {
    todo!("M3.15 unit (a)")
}

/// Whether `source`'s gains are an Auto track whose basis isn't
/// `gains_basis(&source.tune)`, the stale track of M3 plan 16: false for
/// Off and Fixed. Pure.
#[expect(unused_variables, reason = "M3.15 unit (a) writes the body")]
pub fn track_is_stale(source: &DualFisheye) -> bool {
    todo!("M3.15 unit (a)")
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
