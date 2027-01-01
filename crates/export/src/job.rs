//! An export job and its handle (M2 plan section 8.6, amendment 2 item
//! 32): what to export and where, and the [`Export`] that the CLI, the
//! app and agents all drive: its progress, cancel, and the result.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spherecut_core::cancel::StopSource;
use spherecut_core::project::{Codec, EncoderChoice, ExportSettings, Project, Range};
use spherecut_core::time::{FrameRate, Time};
use spherecut_media::backend::VaapiDrain;
use spherecut_media::encode::has_encoder;
use spherecut_media::hw::{self, GpuIds, RenderNode};
use spherecut_media::motion::StabilizeInfo;
use spherecut_render::Gpu;
use spherecut_sphere::DQuat;

use crate::check::{Checked, Expected};
use crate::encoder::{EncoderKind, EncoderSetup};
use crate::error::ExportError;
use crate::pace::Pace;
use crate::pipeline;
use crate::plan::SequencePlan;
use crate::preset::Preset;
use crate::warning::Warning;

/// What to export, and where.
#[derive(Debug, Clone)]
pub struct ExportJob {
    /// The project whose one sequence is exported.
    pub project: Project,
    /// The file to write.
    pub output: PathBuf,
    /// Take `output` exactly as given: a link at it is never followed,
    /// and the free-space check and the sweep look at the folder it
    /// names. An agent's render writes `/proc/self/fd/N/<name>`, N its
    /// checked folder beneath the write root, so that nothing planted at
    /// the name mid-render leads the files elsewhere (a2-plan 5.3). The
    /// CLI and the window follow links, as `--output` always has.
    pub exact: bool,
    /// Replace a regular file at `output` once the new one is whole
    /// (`--overwrite`, D16); otherwise one there is refused.
    pub overwrite: bool,
    /// How to export: the sequence's own choices, or flags' overrides of
    /// them for this run.
    pub settings: ExportSettings,
    /// The part of the sequence to export, in its time (`--range`, an
    /// agent's `range`): `None` for all of it, from 0 to its end. A range
    /// past the sequence's end is held to it.
    pub range: Option<Range>,
    /// Export 8-bit even from a 10-bit source (section 8.3).
    pub eight_bit: bool,
    /// Render at [`Preset::draft_size`] with the encoder's fastest
    /// settings, for a quick look (`--draft`, section 9).
    pub draft: bool,
    /// Where the source is decoded (amendment 2 item 25).
    pub decoder: Decoder,
    /// Whether a VA-API decode waits for the pictures queued on its
    /// device before each download ([`VaapiDrain`]). [`ExportJob::new`]
    /// makes it [`VaapiDrain::Off`]: the CLI's `render` and the agents'
    /// tools share their GPU's memory with no window, and the drain would
    /// only cost them speed. The window's exports take its player's,
    /// download by default, since freeing a download's staging buffer
    /// holds back the window's frames there as the player's downloads do.
    pub vaapi_drain: VaapiDrain,
    /// Mesa's quality level for a VA-API encoder
    /// ([`quality_level`](crate::encoder::quality_level)) in place of the
    /// quality's: for the benchmark that measured them.
    pub vaapi_level: Option<u32>,
    /// The device to render on: the app's, whose submissions wait at its
    /// gate while the UI presents (D41), or a headless one.
    pub gpu: Gpu,
    /// The app's pace (amendment 2 item 22): a frame a UI pass while the
    /// viewer plays or a drag runs. None runs free.
    pub pace: Option<Arc<Pace>>,
    /// Doctor's decode checks of this machine, from which the export
    /// chooses a camera's pair's decode path: Vulkan Video download where
    /// they say Vulkan Video decodes the stream's format, else VA-API
    /// download (M3 plan amendment 4). With `None` the export runs
    /// `spherecut_media::doctor::decode_checks` itself, once, when its
    /// choice needs them.
    pub decode_checks: Option<Arc<[spherecut_media::doctor::Check]>>,
    /// The faults a test plants, all off by default, in the manner of
    /// playback's `LockSpec::test`.
    #[doc(hidden)]
    pub fault: ExportFault,
}

/// Where an export decodes its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Decoder {
    /// As `spherecut frame --decoder auto` does (D39): VA-API on the
    /// render node of the GPU that renders, going on in software if it
    /// can't, which the report says (D3); software when there is no node.
    #[default]
    Auto,
    Software,
    /// Vulkan Video download, for a single stream or a camera's pair,
    /// going on in software if it can't, which the report says (D3): what
    /// `Auto` chooses for a pair where doctor's checks say Vulkan Video
    /// decodes the stream's format (M3 plan amendment 4), asked for
    /// outright, as F095's single-stream row asks (amendment 7).
    Vulkan,
}

/// A hardware path an export didn't take, or left: what it was, and why
/// (D3). D27's codes say which: `hw_unavailable` (no device, or no such
/// encoder in this FFmpeg), `hw_unsupported` (it turned the job down) or
/// `hw_failed` (it failed on a frame).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallback {
    /// FFmpeg's name for it: `vaapi` for a decoder's device,
    /// `hevc_vaapi` for an encoder.
    pub from: &'static str,
    pub code: &'static str,
    pub reason: String,
}

/// Where an export's frames were decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodeReport {
    /// FFmpeg's name for the device (`vaapi` or `vulkan`), or
    /// `software`: where the last frame was decoded, lens 0's for a
    /// camera's pair.
    pub path: &'static str,
    /// The hardware decode that `auto` passed over or left for software.
    pub fallback: Option<Fallback>,
}

/// Faults a test plants in an export (M3 plan section 12's controls), all
/// off by default.
#[doc(hidden)]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ExportFault {
    /// Lens k, by its place in `DualFisheye.tracks`, shows the frame held
    /// for pair n − `late[k]`, pair 0's before that, after the zip: lens 1
    /// a frame late is `[0, 1]`, both `[1, 1]`.
    pub late: [u64; 2],
    /// The rig is built with `Tune::default()` in place of the source's:
    /// the tune dropped.
    pub default_tune: bool,
    /// These gains, by calibration block, in place of `Gains::at`'s: gains
    /// off is `[[1.0; 3]; 2]`, section 12's planted fault `[[1.25; 3],
    /// [0.8; 3]]`.
    pub gains: Option<[[f64; 3]; 2]>,
    /// `Gains::at` reads at the output frame's clip time,
    /// `FramePlan::source_time(n)`, in place of the held pair's, which
    /// frame hold puts at or before it: the gains-time rule broken (the
    /// M3.11 review's R11).
    pub gains_at_output: bool,
    /// Lens k fails at pair n, given as `(k, n)`, as a decoder that can't
    /// go on (M3 plan amendment 6's lens): the export fails at that
    /// pair, naming the lens.
    pub lens_fails: Option<(usize, u64)>,
    /// F046's control, today's behaviour whole: the job's thread sends its
    /// result before the job and its `Gpu` drop, and [`Export::wait`]
    /// joins the thread as soon as it has the result, calling `may_block`
    /// first. `Export` keeps the flag from [`Export::start`].
    pub old_order: bool,
    /// The job's thread sleeps this long where the job and its device
    /// drop: before the drop and the send in the new order, after the
    /// send and before the drop in today's (`old_order`), so that F046's
    /// control finds the job still held well after its result. The sleep
    /// is beside the drop, not part of it: what dropped is told by
    /// [`ExportFault::alive`].
    pub hold_drop: Option<Duration>,
    /// A token the job owns beside its `Gpu`, in this fault, which drops
    /// when the job drops: F046's test keeps a `Weak` of it and finds its
    /// strong count 0 when the result arrives in the new order, 1 in
    /// today's.
    pub alive: Option<Arc<()>>,
    /// The job's thread forgets the job, its `Gpu` among it, and the
    /// decode stage its decoders, in place of dropping them: the export's
    /// device and the threads its driver runs for it, and the decoders'
    /// threads and open files, held for good, on purpose, the control of
    /// `tests/teardown.rs`, which finds what each job leaves behind.
    pub leak: bool,
    /// `S` read at the output frame's clip time,
    /// `FramePlan::source_time(n)`, in place of the held frame's: the
    /// shown-frame rule broken (M4.8, design 4.2's control).
    pub stab_at_output: bool,
    /// Under [`late`](Self::late), `S` read at the time of the frame lens
    /// 0 shows in place of the held pair's: design 4.2's choice broken.
    pub stab_at_shown: bool,
    /// The views turned as `q · S⁻¹` in place of `S⁻¹ · q` (D109): the
    /// composition's order broken.
    pub stab_after_view: bool,
    /// This `S` turns every frame, whatever the media's block says, Off
    /// included: an Off export's bytes must change under it.
    pub stab_forced: Option<DQuat>,
    /// Each output frame's `S` and the times it was read at, as the
    /// render stage turned it; frames rendered with no `S` log nothing.
    pub stab_log: Option<StabLog>,
}

/// What the render stage turned one output frame by
/// ([`ExportFault::stab_log`]).
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StabSeen {
    /// The output frame.
    pub n: u64,
    /// The held frame's clip time: an equirect's frame's, or a pair's
    /// lens 0's as held, before [`ExportFault::late`].
    pub held: Time,
    /// The clip time of the frame lens 0 shows, after `late`; `held`
    /// for an equirect source.
    pub shown: Time,
    /// The clip time `S` was read at.
    pub at: Time,
    /// `S`, display from rig.
    pub s: DQuat,
}

/// A log the render stage writes each frame's [`StabSeen`] to, shared
/// with the test that planted it. Two logs are equal when they are the
/// same log.
#[doc(hidden)]
#[derive(Debug, Clone, Default)]
pub struct StabLog(Arc<Mutex<Vec<StabSeen>>>);

impl StabLog {
    /// Adds a frame's.
    pub(crate) fn push(&self, seen: StabSeen) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(seen);
    }

    /// What was logged, by output frame.
    pub fn seen(&self) -> Vec<StabSeen> {
        let mut v = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        v.sort_by_key(|s| s.n);
        v
    }
}

impl PartialEq for StabLog {
    fn eq(&self, other: &StabLog) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl ExportJob {
    /// `project`'s sequence with its own export settings, to `output`,
    /// refusing a file there.
    pub fn new(project: Project, output: impl Into<PathBuf>, gpu: Gpu) -> ExportJob {
        let settings = project.the_sequence().export;
        ExportJob {
            project,
            output: output.into(),
            exact: false,
            overwrite: false,
            settings,
            range: None,
            eight_bit: false,
            draft: false,
            decoder: Decoder::Auto,
            vaapi_drain: VaapiDrain::Off,
            vaapi_level: None,
            gpu,
            pace: None,
            decode_checks: None,
            fault: ExportFault::default(),
        }
    }
}

/// How far an export has got.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// Frames given to the encoder, which muxes each soon after (a GOP
    /// or so later for a hardware one, the rest at its flush): only ever
    /// increasing.
    pub frames_done: u64,
    pub frames_total: u64,
    /// Frames given to the encoder a second over the last two seconds, 0 until there
    /// are two to measure between.
    pub fps: f64,
    pub elapsed: Duration,
    /// At `fps`, until the last frame is muxed.
    pub eta: Option<Duration>,
    /// FFmpeg's name for the encoder.
    pub encoder: &'static str,
    /// The hardware encoder passed over or left for this one.
    pub fallback: Option<Fallback>,
    /// The hardware decode passed over or left for software.
    pub decode_fallback: Option<Fallback>,
    /// The last pass, which writes the finished file with its metadata
    /// and the moov first: bytes written and in all, once it has started.
    pub finishing: Option<(u64, u64)>,
}

/// A finished export.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub output: PathBuf,
    pub frames: u64,
    /// `frames / rate`.
    pub duration: Time,
    pub size: (u32, u32),
    /// At the draft's size and speed.
    pub draft: bool,
    pub rate: FrameRate,
    pub codec: Codec,
    pub encoder: &'static str,
    /// The hardware encoder that the export passed over, or restarted
    /// without when it failed in its first second (section 8.3).
    pub fallback: Option<Fallback>,
    /// Where the frames were decoded: for a camera's pair, lens 0's path
    /// and the first fallback of either lens, its reason led by the
    /// lens's label.
    pub decode: DecodeReport,
    /// The video is 10-bit.
    pub ten_bit: bool,
    /// The audio track, if the export has one.
    pub audio: Option<AudioReport>,
    /// The file's size.
    pub bytes: u64,
    /// Frames whose motion blur needed more views than the cap and got
    /// that many (render's `FrameViews::capped`).
    pub blur_capped: u64,
    /// The media's stabilisation as applied (M4.8, design 4.2): its block
    /// and what was found applying it; `None` at Off or where it couldn't
    /// be applied, which a `not_stabilized` warning says. Stabilisation
    /// changes no stream property, so [`Expected`] doesn't read it.
    pub stabilize: Option<StabilizeInfo>,
    /// What the export did that the project didn't say: the left eye of
    /// a stereo source, a crop, a pose not applied.
    pub warnings: Vec<Warning>,
    /// The checks the file passed before it was put in place (section 9).
    pub checks: Vec<Checked>,
    /// Where the time went.
    pub stages: StageTimes,
    pub elapsed: Duration,
}

/// Each stage's busy time over the try that made the file. The decode,
/// render and encode stages run at once on threads of their own, so the
/// busiest sets the pace; the finish comes after them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StageTimes {
    /// Seeking to the trim's start and decoding the frames.
    pub decode: Duration,
    /// Uploading each frame and drawing its views, until the GPU had
    /// drawn them.
    pub render: Duration,
    /// Copying each frame's planes back from the GPU.
    pub readback: Duration,
    /// Encoding and muxing the frames, the audio between them, and the
    /// video encoder's flush.
    pub encode: Duration,
    /// After that: the audio's flush, the last pass that writes the
    /// finished file, and the checks.
    pub finish: Duration,
}

/// An export's audio track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioReport {
    /// The source's stream it came from, by index.
    pub stream: usize,
    /// FFmpeg's name for the encoder, or `copy` for the source's packets
    /// as they are.
    pub encoder: &'static str,
    /// FFmpeg's name for the track's codec: `aac`, or the copied one's
    /// (`pcm_s16le`, say).
    pub codec: String,
    pub rate: u32,
    pub channels: u16,
    /// First-order ambiX, with an `SA3D` box.
    pub ambix: bool,
    /// Samples a channel: the trim's length at `rate`, to within one.
    pub samples: u64,
}

/// What the threads and the handle share: the progress counters.
#[derive(Debug)]
pub(crate) struct Shared {
    started: Instant,
    /// The frames the export makes: the trim's, until a camera's pair
    /// whose shorter lens ends first brings it back ([`Shared::set_total`]).
    total: AtomicU64,
    /// The encoder now, and the hardware one it took over from.
    encoder: Mutex<(&'static str, Option<Fallback>)>,
    decode_fallback: Mutex<Option<Fallback>>,
    done: AtomicU64,
    /// When frames were muxed over the last two seconds, oldest first,
    /// with the one before them.
    window: Mutex<VecDeque<(Instant, u64)>>,
    /// The last pass's bytes written and in all; all 0 until it starts.
    finished: AtomicU64,
    finishing_total: AtomicU64,
}

/// The span `Progress::fps` measures over.
const FPS_WINDOW: Duration = Duration::from_secs(2);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
impl Shared {
    pub(crate) fn new(total: u64, encoder: &'static str, fallback: Option<Fallback>) -> Shared {
        Shared {
            started: Instant::now(),
            total: AtomicU64::new(total),
            encoder: Mutex::new((encoder, fallback)),
            decode_fallback: Mutex::new(None),
            done: AtomicU64::new(0),
            window: Mutex::new(VecDeque::new()),
            finished: AtomicU64::new(0),
            finishing_total: AtomicU64::new(0),
        }
    }

    /// The export makes `total` frames: a camera's pair's plan, brought
    /// back to the earlier of its lenses' ends, once its decoders open.
    pub(crate) fn set_total(&self, total: u64) {
        self.total.store(total, Ordering::Release);
    }

    /// The last pass has written `done` bytes of `total`.
    pub(crate) fn finishing(&self, done: u64, total: u64) {
        self.finishing_total.store(total, Ordering::Release);
        self.finished.store(done, Ordering::Release);
    }

    /// The export goes on with `encoder`, having left `fallback`'s.
    pub(crate) fn encoder(&self, encoder: &'static str, fallback: Option<Fallback>) {
        *lock(&self.encoder) = (encoder, fallback);
    }

    /// The decode left the hardware, or never had it.
    pub(crate) fn decode_fell_back(&self, fallback: Fallback) {
        lock(&self.decode_fallback).get_or_insert(fallback);
    }

    /// `done` frames are given to the encoder. After an encoder's restart (section 8.3)
    /// the count stays where the first got to until the next passes it,
    /// since progress only goes forward.
    pub(crate) fn muxed(&self, done: u64) {
        let now = Instant::now();
        let done = self.done.fetch_max(done, Ordering::AcqRel).max(done);
        let mut w = self
            .window
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        w.push_back((now, done));
        while w.len() > 2 && w.get(1).is_some_and(|&(t, _)| now - t > FPS_WINDOW) {
            w.pop_front();
        }
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub(crate) fn progress(&self) -> Progress {
        let done = self.done.load(Ordering::Acquire);
        let fps = {
            let w = self
                .window
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match (w.front(), w.back()) {
                (Some(&(t0, n0)), Some(&(t1, n1))) if t1 > t0 => {
                    (n1 - n0) as f64 / (t1 - t0).as_secs_f64()
                }
                _ => 0.0,
            }
        };
        let total = self.total.load(Ordering::Acquire);
        let eta =
            (fps > 0.0).then(|| Duration::from_secs_f64(total.saturating_sub(done) as f64 / fps));
        let (encoder, fallback) = lock(&self.encoder).clone();
        Progress {
            frames_done: done,
            frames_total: total,
            fps,
            elapsed: self.started.elapsed(),
            eta,
            encoder,
            fallback,
            decode_fallback: lock(&self.decode_fallback).clone(),
            finishing: match self.finishing_total.load(Ordering::Acquire) {
                0 => None,
                total => Some((self.finished.load(Ordering::Acquire), total)),
            },
        }
    }
}

/// What [`Export::start`] checks before anything runs, for a caller
/// that checks before it queues an export (an agent's `render`, a2-plan
/// 5.1): the preset, the frames, and the encoders in the order tried.
#[derive(Debug)]
pub struct Prepared {
    pub preset: Preset,
    pub plan: SequencePlan,
    node: RenderNode,
    encoders: Encoders,
}

impl Prepared {
    /// The encoder tried first, by FFmpeg's name.
    pub fn encoder(&self) -> &'static str {
        self.encoders.first_name()
    }
}

/// The checks that need no file or device: the sequence's output is a
/// preset, every clip's media is in the project, the sequence (or the
/// job's range of it) has frames, an encoder for its codec is there.
pub fn prepare(job: &ExportJob) -> Result<Prepared, ExportError> {
    let sequence = job.project.the_sequence();
    let single = job.project.single_clip("the export").is_ok();
    for clip in sequence.tracks.iter().flat_map(|t| &t.clips) {
        if job.project.media_by_id(clip.media).is_none() {
            let whose = if single {
                "the clip's".to_owned()
            } else {
                format!("clip {}'s", clip.id)
            };
            return Err(ExportError::Invalid(format!(
                "{whose} media {} isn't in the project",
                clip.media.0
            )));
        }
    }
    let preset = Preset::of(&sequence.output).ok_or_else(|| {
        let (w, h) = sequence.output.size();
        ExportError::Invalid(format!("{w}x{h} isn't one of the export presets"))
    })?;
    // The frames the sequence shows, a clip's picture ending with its
    // trim: a camera's pair that ends earlier is found as the export opens
    // its decoders (`pipeline::run`).
    let plan = SequencePlan::new(sequence, job.range, &|_| None)?;
    let node = render_node(&job.gpu);
    let size = if job.draft {
        preset.draft_size()
    } else {
        preset.size()
    };
    let vaapi_off = hw::vaapi_encode_off(&node.path);
    let encoders = Encoders::choose(
        &job.settings,
        preset,
        size,
        sequence.rate,
        &node,
        &has_encoder,
        vaapi_off,
    )?;
    Ok(Prepared {
        preset,
        plan,
        node,
        encoders,
    })
}

/// The bytes `job` needs free in its output's folder: the muxer's file
/// and the finished one, both on the disk until the first is removed
/// (m2-plan section 8.6). It reads the source's audio to know its rate.
pub fn needed_bytes(job: &ExportJob, prepared: &Prepared) -> Result<u64, ExportError> {
    let (audio, _) = audio_of(job, &prepared.plan)?;
    Ok(crate::pipeline::needed(
        job,
        prepared.preset,
        &prepared.plan,
        prepared.encoders.kinds[0],
        audio.as_ref(),
    ))
}

/// What a render of a job would make, found without rendering: the
/// agent's `check` of a project reads it (D59).
#[derive(Debug, Clone)]
pub struct Planned {
    /// The file, as the export's checks would read it back.
    pub file: Expected,
    /// The audio's bits a second, when it has audio.
    pub audio_bits: Option<u64>,
    /// What the export would warn of: audio it drops, say.
    pub warnings: Vec<Warning>,
}

/// What `job`, as [`prepare`] found it, would make. It opens no decoder
/// (D59), so its frames are the trim's: a camera's pair whose one lens
/// ends before the trim exports fewer frames than it says, ending where
/// that lens ends (M3 plan amendment 6).
pub fn planned(job: &ExportJob, prepared: &Prepared) -> Result<Planned, ExportError> {
    let (audio, warnings) = audio_of(job, &prepared.plan)?;
    Ok(Planned {
        file: crate::pipeline::expected(job, prepared.preset, &prepared.plan, audio.as_ref()),
        audio_bits: audio.as_ref().map(crate::audio::Plan::bits),
        warnings,
    })
}

/// The audio `job` would export over `plan`, read from its files' headers
/// alone: M2's one clip at 0 as `audio::choose` finds it (copied where
/// it can be), any other sequence's heard clips mixed
/// (`audio::choose_mix`).
fn audio_of(
    job: &ExportJob,
    plan: &SequencePlan,
) -> Result<(Option<crate::audio::Plan>, Vec<Warning>), ExportError> {
    let sequence = job.project.the_sequence();
    if let Ok(clip) = job.project.single_clip("the export") {
        let media = job
            .project
            .media_by_id(clip.media)
            .ok_or_else(|| ExportError::Invalid("the clip's media isn't in the project".into()))?;
        let turns = crate::audio::turns(&sequence.output, || {
            crate::stabilize::applied(media).stab.is_some()
        });
        return crate::audio::choose(&media.path, job.settings.audio, &sequence.output, turns);
    }
    let (chosen, warnings) =
        crate::audio::choose_mix(&job.project, plan, job.settings.audio, &sequence.output)?;
    Ok((chosen.map(|(a, _)| a), warnings))
}

/// A running export. Dropping it cancels the export and waits for it.
#[derive(Debug)]
pub struct Export {
    shared: Arc<Shared>,
    stop: StopSource,
    result: mpsc::Receiver<Result<Report, ExportError>>,
    /// The result handed over, once the thread has been joined.
    done: Option<Result<Report, ExportError>>,
    /// A result taken off `result` while the thread still ran, kept until
    /// a call of [`Export::wait`] finds the thread ended.
    received: Option<Result<Report, ExportError>>,
    thread: Option<JoinHandle<()>>,
    /// F046's control from the job's fault: today's order whole
    /// ([`ExportFault::old_order`]).
    old_order: bool,
}

impl Export {
    /// Check `job` and start exporting it. The checks that need no file
    /// or device are made here: the sequence's output is a preset, its
    /// trim has frames, the encoder is there, nothing is at the output
    /// (unless `overwrite`). The rest fail through [`Export::wait`].
    ///
    /// The export runs on a thread of its own, which drops the job, and
    /// with it its [`Gpu`] (the export's last clone of the device), and
    /// everything else of the export's it holds before it sends the
    /// result (F046): whoever has the result finds the thread ended or
    /// ending, never still dropping a device, so the window's
    /// [`Export::wait`] of no time never waits on a device's drop.
    pub fn start(job: ExportJob) -> Result<Export, ExportError> {
        let Prepared {
            preset,
            plan,
            node,
            encoders,
        } = prepare(&job)?;
        if !job.overwrite && std::fs::symlink_metadata(&job.output).is_ok() {
            return Err(ExportError::OutputExists(job.output.clone()));
        }
        let shared = Arc::new(Shared::new(
            plan.count(),
            encoders.first_name(),
            encoders.skipped.clone(),
        ));
        let stop = StopSource::new();
        let (tx, result) = mpsc::channel();
        let (old_order, hold_drop, leak) =
            (job.fault.old_order, job.fault.hold_drop, job.fault.leak);
        let thread = {
            let (shared, stop) = (shared.clone(), stop.clone());
            std::thread::Builder::new()
                .name("export".into())
                .spawn(move || {
                    let r = pipeline::run(&job, preset, plan, &node, &encoders, &shared, &stop);
                    let hold = || {
                        if let Some(hold) = hold_drop {
                            std::thread::sleep(hold);
                        }
                    };
                    if old_order {
                        // Today's order, F046's control: the result first,
                        // then the drop, at the closure's end.
                        tx.send(r).ok();
                        hold();
                    } else {
                        hold();
                        if leak {
                            std::mem::forget(job);
                        } else {
                            drop(job);
                        }
                        drop((node, encoders, shared, stop));
                        tx.send(r).ok();
                    }
                })
                .map_err(|e| ExportError::Internal(format!("starting the export: {e}")))?
        };
        Ok(Export {
            shared,
            stop,
            result,
            done: None,
            received: None,
            thread: Some(thread),
            old_order,
        })
    }

    pub fn progress(&self) -> Progress {
        self.shared.progress()
    }

    /// Stop the export: every stage within about one frame's work
    /// (section 8.6 asks 2 s), leaving nothing at the output.
    /// [`Export::wait`] then gives [`ExportError::Cancelled`].
    pub fn cancel(&self) {
        self.stop.shutdown();
    }

    /// The result, once the export has ended, waiting up to `timeout`
    /// for it; `None` while it runs.
    ///
    /// The thread is joined only once it has ended (F046): a result taken
    /// off the channel while the thread still runs is kept, and handed
    /// over by the first call that finds the thread ended. So a call with
    /// `Duration::ZERO`, the window's on each pass, never waits; a call
    /// with a longer timeout waits for the result and then for the
    /// thread's end, looking every 2 ms, for what is left of the timeout
    /// in all, and gives `None` if it runs out first: such a call is never
    /// for the UI thread (it calls `may_block`).
    pub fn wait(&mut self, timeout: Duration) -> Option<Result<Report, ExportError>> {
        if self.done.is_some() {
            return self.done.clone();
        }
        if self.old_order {
            return self.wait_in_old_order(timeout);
        }
        if !timeout.is_zero() {
            spherecut_core::may_block("waiting for an export to end");
        }
        let began = Instant::now();
        if self.received.is_none() {
            match self.result.recv_timeout(timeout) {
                Ok(r) => self.received = Some(r),
                Err(mpsc::RecvTimeoutError::Timeout) => return None,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    // The thread ended without a result, or is ending: it
                    // panicked. Joined once it has ended, for its words.
                    if !self.ended_within(began, timeout) {
                        return None;
                    }
                    self.done = Some(self.stopped());
                    return self.done.clone();
                }
            }
        }
        if !self.ended_within(began, timeout) {
            return None;
        }
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
        self.done = self.received.take();
        self.done.clone()
    }

    /// Whether the thread has ended (or been joined), looking every 2 ms
    /// until `timeout` from `began` has passed.
    fn ended_within(&self, began: Instant, timeout: Duration) -> bool {
        loop {
            if self.thread.as_ref().is_none_or(JoinHandle::is_finished) {
                return true;
            }
            let left = timeout.saturating_sub(began.elapsed());
            if left.is_zero() {
                return false;
            }
            std::thread::sleep(left.min(Duration::from_millis(2)));
        }
    }

    /// The error of a thread that ended without a result, joined for its
    /// panic's words.
    fn stopped(&mut self) -> Result<Report, ExportError> {
        let why = match self.thread.take().map(JoinHandle::join) {
            Some(Err(p)) => panic_text(&*p),
            _ => "no result".into(),
        };
        Err(ExportError::Internal(format!("the export stopped: {why}")))
    }

    /// [`Export::wait`] as it was before F046, the control's: the thread
    /// joined as soon as the result arrives, through `may_block`, since
    /// the thread may still be dropping its device then.
    fn wait_in_old_order(&mut self, timeout: Duration) -> Option<Result<Report, ExportError>> {
        match self.result.recv_timeout(timeout) {
            Ok(r) => {
                self.done = Some(r);
                if self.thread.is_some() {
                    // Before the handle is taken, so that a panic here
                    // leaves the join to the drop.
                    spherecut_core::may_block(
                        "joining an export's thread as soon as its result arrives",
                    );
                }
                if let Some(t) = self.thread.take() {
                    t.join().ok();
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => return None,
            Err(mpsc::RecvTimeoutError::Disconnected) => self.done = Some(self.stopped()),
        }
        self.done.clone()
    }
}

impl Drop for Export {
    fn drop(&mut self) {
        if self.done.is_none() {
            self.cancel();
        }
        if let Some(t) = self.thread.take() {
            t.join().ok();
        }
    }
}

/// The render node of the GPU that renders, where VA-API decodes and
/// encodes (D30): its PCI bus id's, else the first with its PCI ids, else
/// `renderD128`. lavapipe names no GPU.
pub(crate) fn render_node(gpu: &Gpu) -> RenderNode {
    let info = &gpu.caps.info;
    let ids = (!gpu.caps.is_cpu).then(|| GpuIds {
        pci_bus_id: info.device_pci_bus_id.clone(),
        vendor: info.vendor,
        device: info.device,
    });
    hw::render_node(ids.as_ref(), None)
}

/// The encoders an export tries for its codec, in order (section 8.3),
/// and the hardware one `auto` passed over without trying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Encoders {
    pub kinds: Vec<EncoderKind>,
    pub skipped: Option<Fallback>,
    /// FFmpeg's names for them: the codec's VA-API encoder, its software
    /// one.
    pub(crate) names: (&'static str, &'static str),
}

/// Why VA-API's AV1 encoder can't take frames of `size`, if it can't
/// as they are: AMD's VCN 4 pads AV1 to a multiple of 64 × 16 (1080
/// lines to 1082) and decoders show the padding (odin, 2026-10-31: a
/// 1080 × 1080 export decoded at 1088 × 1082), so AV1 goes to VA-API
/// only at a size it needn't pad, on any driver until one is measured
/// not to. H.264 and HEVC crop theirs.
pub(crate) fn av1_vaapi_pads(size: (u32, u32)) -> Option<String> {
    let (w, h) = size;
    (w % 64 != 0 || h % 16 != 0).then(|| {
        format!(
            "av1_vaapi would pad {w}x{h}: VA-API pads AV1 to a multiple of 64x16 (AMD's VCN 4 \
             pads 1080 lines to 1082), and players show the padding"
        )
    })
}

impl Encoders {
    /// The list for `settings` at the encoded `size`: `vaapi` and
    /// `software` the one each (an error for a missing one, or where
    /// `vaapi_off` says why or for AV1 at a size VA-API pads, which the
    /// CLI's exit 3 says), and `auto` VA-API where there is a render node,
    /// this FFmpeg has its encoder, it is on (`vaapi_off` is `None`) and,
    /// for AV1, needn't pad, then software. `has` says whether FFmpeg has
    /// an encoder; `vaapi_off` is `hw::vaapi_encode_off`'s for the render
    /// node (D81: off on AMD's GPUs).
    pub(crate) fn choose(
        settings: &ExportSettings,
        preset: Preset,
        size: (u32, u32),
        rate: FrameRate,
        node: &RenderNode,
        has: &dyn Fn(&str) -> bool,
        vaapi_off: Option<String>,
    ) -> Result<Encoders, ExportError> {
        // The names don't depend on the bit depth, which the source sets.
        let name = |kind| {
            EncoderSetup::of(kind, settings.codec, settings.quality, preset, rate, false).name
        };
        let names = (name(EncoderKind::Vaapi), name(EncoderKind::Software));
        let (vaapi, software) = names;
        let codec = settings.codec;
        let no_device = || {
            (!node.path.exists()).then(|| {
                format!(
                    "no VA-API device: no render node at {}",
                    node.path.display()
                )
            })
        };
        let missing = |name: &str| format!("this FFmpeg has no {name}, which exports {codec:?}");
        // Off on this GPU (D81) before any padding: no size would do.
        let refused = vaapi_off.or_else(|| {
            (codec == Codec::Av1)
                .then(|| av1_vaapi_pads(size))
                .flatten()
        });
        let (kinds, skipped) = match settings.encoder {
            EncoderChoice::Vaapi => {
                if !has(vaapi) {
                    return Err(ExportError::NoEncoder(missing(vaapi)));
                }
                if let Some(why) = no_device() {
                    return Err(ExportError::NoEncoder(format!("{vaapi}: {why}")));
                }
                if let Some(message) = refused {
                    return Err(ExportError::Hardware {
                        encoder: vaapi,
                        code: "hw_unsupported",
                        message,
                    });
                }
                (vec![EncoderKind::Vaapi], None)
            }
            EncoderChoice::Software if has(software) => (vec![EncoderKind::Software], None),
            EncoderChoice::Software => return Err(ExportError::NoEncoder(missing(software))),
            EncoderChoice::Auto => {
                let why_not = if has(vaapi) {
                    no_device()
                        .map(|why| ("hw_unavailable", why))
                        .or_else(|| refused.map(|why| ("hw_unsupported", why)))
                } else {
                    Some(("hw_unavailable", missing(vaapi)))
                };
                let mut kinds = Vec::new();
                if why_not.is_none() {
                    kinds.push(EncoderKind::Vaapi);
                }
                if has(software) {
                    kinds.push(EncoderKind::Software);
                }
                if kinds.is_empty() {
                    return Err(ExportError::NoEncoder(format!(
                        "{}, and {}",
                        why_not.map(|(_, why)| why).unwrap_or_default(),
                        missing(software)
                    )));
                }
                let skipped = why_not.map(|(code, reason)| Fallback {
                    from: vaapi,
                    code,
                    reason,
                });
                (kinds, skipped)
            }
        };
        Ok(Encoders {
            kinds,
            skipped,
            names,
        })
    }

    pub(crate) fn name(&self, kind: EncoderKind) -> &'static str {
        match kind {
            EncoderKind::Vaapi => self.names.0,
            EncoderKind::Software => self.names.1,
        }
    }

    fn first_name(&self) -> &'static str {
        self.name(self.kinds[0])
    }
}

pub(crate) fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic".into())
}

#[cfg(test)]
mod tests {
    use spherecut_core::project::{Aspect, AudioChoice, Quality};
    use spherecut_media::hw::NodeChoice;
    use spherecut_testkit::control::must_fail;

    use super::*;

    fn settings(codec: Codec, encoder: EncoderChoice) -> ExportSettings {
        ExportSettings {
            codec,
            quality: Quality::High,
            encoder,
            audio: AudioChoice::None,
            motion_blur: false,
        }
    }

    const WIDE: Preset = Preset::Flat {
        aspect: Aspect::Wide,
        short_side: 1080,
    };

    fn node(path: &std::path::Path) -> RenderNode {
        RenderNode {
            path: path.to_path_buf(),
            chosen: NodeChoice::Default,
        }
    }

    #[test]
    fn auto_tries_vaapi_where_there_is_a_node_and_the_encoder_then_software() {
        let rate = FrameRate::FPS_30;
        // A file stands in for the render node: it is there.
        let there = node(std::path::Path::new(env!("CARGO_MANIFEST_PATH")));
        let gone = node(std::path::Path::new("/nonexistent/renderD128"));
        let all = |_: &str| true;
        let choose = |codec, choice, node: &RenderNode, has: &dyn Fn(&str) -> bool| {
            Encoders::choose(
                &settings(codec, choice),
                WIDE,
                WIDE.size(),
                rate,
                node,
                has,
                None,
            )
        };

        let e = choose(Codec::Hevc, EncoderChoice::Auto, &there, &all).unwrap();
        assert_eq!(e.kinds, [EncoderKind::Vaapi, EncoderKind::Software]);
        assert_eq!((&e.skipped, e.first_name()), (&None, "hevc_vaapi"));
        assert_eq!(e.name(EncoderKind::Software), "libx265");

        // No node: software, saying why.
        let e = choose(Codec::Av1, EncoderChoice::Auto, &gone, &all).unwrap();
        assert_eq!(e.kinds, [EncoderKind::Software]);
        let f = e.skipped.unwrap();
        assert_eq!((f.from, f.code), ("av1_vaapi", "hw_unavailable"));
        assert!(
            f.reason.contains("no render node at /nonexistent"),
            "{}",
            f.reason
        );

        // No VA-API encoder in this FFmpeg.
        let no_vaapi = |n: &str| !n.ends_with("_vaapi");
        let e = choose(Codec::H264, EncoderChoice::Auto, &there, &no_vaapi).unwrap();
        assert_eq!(e.kinds, [EncoderKind::Software]);
        assert!(e.skipped.unwrap().reason.contains("no h264_vaapi"));

        // No software encoder (Fedora's own FFmpeg has no x264): VA-API
        // alone.
        let no_x264 = |n: &str| n != "libx264";
        let e = choose(Codec::H264, EncoderChoice::Auto, &there, &no_x264).unwrap();
        assert_eq!(e.kinds, [EncoderKind::Vaapi]);
        // Neither: refused, with both reasons.
        let e = choose(Codec::H264, EncoderChoice::Auto, &gone, &no_x264).unwrap_err();
        let ExportError::NoEncoder(why) = e else {
            panic!("{e:?}")
        };
        assert!(
            why.contains("no render node") && why.contains("no libx264"),
            "{why}"
        );
    }

    #[test]
    fn vaapi_and_software_are_the_one_asked_for_or_refused() {
        let rate = FrameRate::FPS_30;
        let there = node(std::path::Path::new(env!("CARGO_MANIFEST_PATH")));
        let gone = node(std::path::Path::new("/nonexistent/renderD128"));
        let all = |_: &str| true;
        let none = |_: &str| false;
        let choose = |choice, node: &RenderNode, has: &dyn Fn(&str) -> bool| {
            Encoders::choose(
                &settings(Codec::Hevc, choice),
                WIDE,
                WIDE.size(),
                rate,
                node,
                has,
                None,
            )
        };
        let e = choose(EncoderChoice::Vaapi, &there, &all).unwrap();
        assert_eq!((e.kinds, e.skipped), (vec![EncoderKind::Vaapi], None));
        let e = choose(EncoderChoice::Software, &gone, &all).unwrap();
        assert_eq!((e.kinds, e.skipped), (vec![EncoderKind::Software], None));
        for (choice, node, has, want) in [
            (
                EncoderChoice::Vaapi,
                &gone,
                &all as &dyn Fn(&str) -> bool,
                "no render node",
            ),
            (EncoderChoice::Vaapi, &there, &none, "no hevc_vaapi"),
            (EncoderChoice::Software, &there, &none, "no libx265"),
        ] {
            match choose(choice, node, has) {
                Err(ExportError::NoEncoder(why)) => assert!(why.contains(want), "{why}"),
                other => panic!("{choice:?}: {other:?}"),
            }
        }
    }

    #[test]
    fn av1_goes_to_vaapi_only_at_sizes_it_needs_no_padding_for() {
        // odin's VCN 4 decoded a 1080 x 1080 AV1 export at 1088 x 1082.
        for (size, pads) in [
            ((1080, 1080), true),
            ((1920, 1080), true),
            ((1080, 1920), true),
            ((1080, 1350), true),
            ((2560, 1440), false),
            ((3840, 2160), false),
            ((3840, 1920), false),
            ((5760, 2880), false),
            ((7680, 3840), false),
            // 1920 x 1080's draft.
            ((960, 544), false),
        ] {
            assert_eq!(av1_vaapi_pads(size).is_some(), pads, "{size:?}");
        }
        let there = node(std::path::Path::new(env!("CARGO_MANIFEST_PATH")));
        let all = |_: &str| true;
        let choose = |codec, choice, size| {
            Encoders::choose(
                &settings(codec, choice),
                WIDE,
                size,
                FrameRate::FPS_30,
                &there,
                &all,
                None,
            )
        };
        // Auto: software, saying why.
        let e = choose(Codec::Av1, EncoderChoice::Auto, (1920, 1080)).unwrap();
        assert_eq!(e.kinds, [EncoderKind::Software]);
        let f = e.skipped.unwrap();
        assert_eq!((f.from, f.code), ("av1_vaapi", "hw_unsupported"));
        assert!(f.reason.contains("would pad 1920x1080"), "{}", f.reason);
        // Its draft needs none.
        let e = choose(Codec::Av1, EncoderChoice::Auto, (960, 544)).unwrap();
        assert_eq!(
            (e.kinds, e.skipped),
            (vec![EncoderKind::Vaapi, EncoderKind::Software], None)
        );
        // Asked for: refused as the hardware's (exit 3).
        match choose(Codec::Av1, EncoderChoice::Vaapi, (1080, 1080)) {
            Err(ExportError::Hardware {
                encoder: "av1_vaapi",
                code: "hw_unsupported",
                message,
            }) => assert!(message.contains("would pad 1080x1080"), "{message}"),
            other => panic!("{other:?}"),
        }
        // H.264 and HEVC crop theirs.
        for codec in [Codec::H264, Codec::Hevc] {
            let e = choose(codec, EncoderChoice::Vaapi, (1080, 1080)).unwrap();
            assert_eq!(e.kinds, [EncoderKind::Vaapi], "{codec:?}");
        }
    }

    #[test]
    fn nothing_goes_to_vaapi_where_it_is_off() {
        // As on an AMD GPU (D81): hw::vaapi_encode_off's words.
        let off = hw::VAAPI_ENCODE_OFF;
        let there = node(std::path::Path::new(env!("CARGO_MANIFEST_PATH")));
        let all = |_: &str| true;
        let choose = |codec, choice, size, vaapi_off: Option<&str>| {
            Encoders::choose(
                &settings(codec, choice),
                WIDE,
                size,
                FrameRate::FPS_30,
                &there,
                &all,
                vaapi_off.map(str::to_owned),
            )
        };
        let codecs = [
            (Codec::H264, "h264_vaapi", "libx264"),
            (Codec::Hevc, "hevc_vaapi", "libx265"),
            (Codec::Av1, "av1_vaapi", "libsvtav1"),
        ];
        for (codec, vaapi, software) in codecs {
            // Auto, at a size VA-API needn't pad and at one it would for
            // AV1: software, saying why, the GPU's reason before the size's.
            for size in [(3840, 2160), (1920, 1080)] {
                let e = choose(codec, EncoderChoice::Auto, size, Some(off)).unwrap();
                assert_eq!(e.kinds, [EncoderKind::Software], "{codec:?} {size:?}");
                assert_eq!(e.first_name(), software);
                let f = e.skipped.unwrap();
                assert_eq!(
                    (f.from, f.code, f.reason.as_str()),
                    (vaapi, "hw_unsupported", off),
                    "{codec:?} {size:?}"
                );
            }
            let on = choose(codec, EncoderChoice::Auto, (3840, 2160), None).unwrap();
            assert_eq!(on.skipped, None, "{codec:?}");
            must_fail(
                &format!("with VA-API encoding on, auto passes {vaapi} over at 3840x2160"),
                on.kinds == [EncoderKind::Software],
            );
            // Asked for: refused as the hardware's (exit 3).
            match choose(codec, EncoderChoice::Vaapi, (3840, 2160), Some(off)) {
                Err(ExportError::Hardware {
                    encoder,
                    code: "hw_unsupported",
                    message,
                }) => assert_eq!((encoder, message.as_str()), (vaapi, off)),
                other => panic!("{codec:?}: {other:?}"),
            }
            // Software as asked, whatever it says.
            let e = choose(codec, EncoderChoice::Software, (3840, 2160), Some(off)).unwrap();
            assert_eq!(
                (e.kinds, e.skipped),
                (vec![EncoderKind::Software], None),
                "{codec:?}"
            );
        }
    }

    #[test]
    fn progress_only_goes_forward_when_an_encoder_starts_over() {
        let s = Shared::new(30, "hevc_vaapi", None);
        s.muxed(5);
        let fallback = Fallback {
            from: "hevc_vaapi",
            code: "hw_failed",
            reason: "it failed".into(),
        };
        s.encoder("libx265", Some(fallback.clone()));
        s.muxed(1);
        let p = s.progress();
        assert_eq!((p.frames_done, p.encoder), (5, "libx265"));
        assert_eq!(p.fallback, Some(fallback));
        s.muxed(6);
        assert_eq!(s.progress().frames_done, 6);
        assert!(s.progress().fps >= 0.0);
        // The decode's first fallback is the one kept.
        let first = Fallback {
            from: "vaapi",
            code: "hw_unavailable",
            reason: "none".into(),
        };
        s.decode_fell_back(first.clone());
        s.decode_fell_back(Fallback {
            reason: "another".into(),
            ..first.clone()
        });
        assert_eq!(s.progress().decode_fallback, Some(first));
    }

    /// A test's own folder in the system's temp dir, removed when
    /// dropped.
    struct TempDir(std::path::PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "spherecut-export-job-{}-{name}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    /// A short software export into `dir`, as `name`: synth's grid clip of
    /// 4 frames, made a project, flat 1:1 at 1080 (the smallest flat
    /// preset) in H.264 at Small, decoded in software and rendered on
    /// lavapipe, with `fault`.
    fn small_job(dir: &std::path::Path, name: &str, fault: ExportFault) -> ExportJob {
        use spherecut_core::project::{Edit, INITIAL_VIEW, Output};
        use spherecut_media::backend::{DecodeMode, FfmpegBackend, MediaBackend, VideoRequest};
        use spherecut_render::AdapterChoice;
        use spherecut_synth::media::{self as synth, Spec};

        let path = synth::write(
            &Spec {
                name: format!("{name}-clip"),
                frames: 4,
                ..Spec::default()
            },
            dir,
        )
        .unwrap();
        let req = VideoRequest {
            decode: DecodeMode::Software,
            ..VideoRequest::default()
        };
        let info = FfmpegBackend::new()
            .open_video(&path, &req)
            .unwrap()
            .info()
            .clone();
        let media = spherecut_media::project::project_media(
            spherecut_media::Source::path(&path),
            &path,
            &info,
        )
        .unwrap();
        let mut p = Project::untitled(media, INITIAL_VIEW).unwrap();
        let sequence = p.the_sequence().id;
        p.apply(&[
            Edit::SetOutput {
                sequence,
                output: Output::Flat {
                    aspect: Aspect::Square,
                    short_side: 1080,
                },
            },
            Edit::SetExport {
                sequence,
                export: ExportSettings {
                    quality: Quality::Small,
                    ..settings(Codec::H264, EncoderChoice::Software)
                },
            },
        ])
        .unwrap();
        let gpu = Gpu::headless(&AdapterChoice::Cpu).unwrap();
        let mut job = ExportJob::new(p, dir.join(name), gpu);
        job.decoder = Decoder::Software;
        job.fault = fault;
        job
    }

    /// `e`'s result, taken off its channel by the test, and when it came.
    fn result_of(e: &Export) -> (Result<Report, ExportError>, Instant) {
        let r = e.result.recv_timeout(Duration::from_secs(120)).unwrap();
        (r, Instant::now())
    }

    /// How long after `since` `e`'s thread had finished, looking every
    /// ms: an error once `within` has passed with it still running.
    fn finished_within(e: &Export, since: Instant, within: Duration) -> Result<Duration, String> {
        loop {
            if e.thread.as_ref().is_none_or(JoinHandle::is_finished) {
                return Ok(since.elapsed());
            }
            if since.elapsed() > within {
                return Err(format!(
                    "the thread still ran {:?} after the result",
                    since.elapsed()
                ));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Whether the job that owned `alive`'s token had dropped, the token
    /// with it, when its result arrived: its strong count then.
    fn dropped_at_receipt(alive: &std::sync::Weak<()>) -> Result<(), String> {
        match alive.strong_count() {
            0 => Ok(()),
            n => Err(format!(
                "the job's token had a strong count of {n} at receipt"
            )),
        }
    }

    /// The job and its device drop before its result is sent (F046): a
    /// short software export whose job owns a token beside its `Gpu`
    /// (`ExportFault::alive`), the test keeping only a `Weak` of it, has
    /// dropped the token, the job with it, when the test takes the result
    /// off the channel; and its thread, whose job sleeps 100 ms where it
    /// drops (`ExportFault::hold_drop`), has finished within 20 ms of
    /// the result. A lavapipe device's drop is timed and printed.
    /// Controls: the same export in today's order
    /// (`ExportFault::old_order`), its own token given to the same check,
    /// still holds the job at receipt; and its thread, given to the same
    /// check, still runs 20 ms and 80 ms after its result.
    #[test]
    fn the_job_drops_its_device_before_it_sends_its_result() {
        let dir = TempDir::new("drop-before-send");
        let gpu = Gpu::headless(&spherecut_render::AdapterChoice::Cpu).unwrap();
        let began = Instant::now();
        drop(gpu);
        eprintln!("a lavapipe Gpu dropped in {:?}", began.elapsed());

        let hold = ExportFault {
            hold_drop: Some(Duration::from_millis(100)),
            ..ExportFault::default()
        };
        let token = Arc::new(());
        let job_alive = Arc::downgrade(&token);
        let new = ExportFault {
            alive: Some(token),
            ..hold.clone()
        };
        let e = Export::start(small_job(&dir.0, "new.mp4", new)).unwrap();
        let (r, arrived) = result_of(&e);
        dropped_at_receipt(&job_alive).unwrap();
        assert_eq!(r.unwrap().frames, 4);
        let took = finished_within(&e, arrived, Duration::from_millis(20)).unwrap();
        eprintln!(
            "the new order: the job had dropped at receipt, the thread finished {took:?} after its result"
        );

        let token = Arc::new(());
        let old_alive = Arc::downgrade(&token);
        let old = Export::start(small_job(
            &dir.0,
            "old.mp4",
            ExportFault {
                old_order: true,
                alive: Some(token),
                ..hold
            },
        ))
        .unwrap();
        let (r, arrived) = result_of(&old);
        let held = must_fail(
            "today's order: the job had dropped at receipt",
            dropped_at_receipt(&old_alive),
        );
        eprintln!("today's order: {held}");
        assert_eq!(r.unwrap().frames, 4);
        let why = must_fail(
            "today's order: the thread finished within 20 ms of its result",
            finished_within(&old, arrived, Duration::from_millis(20)),
        );
        eprintln!("today's order: {why}");
        std::thread::sleep(
            (arrived + Duration::from_millis(80)).saturating_duration_since(Instant::now()),
        );
        assert!(
            !old.thread.as_ref().unwrap().is_finished(),
            "today's order: the thread had finished 80 ms after its result"
        );
    }

    /// An export whose channel already holds its result, a cancel, and
    /// whose thread sleeps 200 ms more, in today's order or not.
    fn sleeping(old_order: bool) -> Export {
        let (tx, result) = mpsc::channel();
        tx.send(Err(ExportError::Cancelled)).unwrap();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(tx);
        });
        Export {
            shared: Arc::new(Shared::new(1, "libx264", None)),
            stop: StopSource::new(),
            result,
            done: None,
            received: None,
            thread: Some(thread),
            old_order,
        }
    }

    /// Whether `wait(Duration::ZERO)` on `e` returned `None` within
    /// 20 ms, the time it took or what it gave.
    fn none_at_once(e: &mut Export) -> Result<Duration, String> {
        let began = Instant::now();
        let got = e.wait(Duration::ZERO);
        let took = began.elapsed();
        if got.is_none() && took < Duration::from_millis(20) {
            Ok(took)
        } else {
            Err(format!("it gave {got:?} after {took:?}"))
        }
    }

    /// Both calls of a fresh [`sleeping`] export, the first at once and
    /// the second once its thread has finished, on a thread marked as the
    /// UI thread: what each gave, or the words a call panicked with.
    fn on_a_marked_thread(old_order: bool) -> Result<[bool; 2], String> {
        std::thread::spawn(move || {
            spherecut_core::blocking::mark_ui_thread_with(spherecut_core::blocking::OnBlock::Panic);
            let mut e = sleeping(old_order);
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let first = e.wait(Duration::ZERO).is_none();
                while e.thread.as_ref().is_some_and(|t| !t.is_finished()) {
                    std::thread::sleep(Duration::from_millis(2));
                }
                let second = matches!(e.wait(Duration::ZERO), Some(Err(ExportError::Cancelled)));
                [first, second]
            }));
            spherecut_core::blocking::unmark_ui_thread();
            drop(e);
            out.map_err(|p| panic_text(&*p))
        })
        .join()
        .unwrap()
    }

    /// `wait` joins only a thread that has ended (F046), on an export
    /// whose channel already holds its result and whose thread sleeps
    /// 200 ms more: `wait(Duration::ZERO)` returns `None` within 20 ms and
    /// keeps the result; once the thread has finished, the next call
    /// hands it over; and the two calls again on a fresh one, on a thread
    /// marked as the UI thread, panic nowhere. Controls, in today's order
    /// (`ExportFault::old_order`): the first call, given to the same
    /// check, joins and takes 180 ms or more; and on a marked thread it
    /// panics through `may_block`, naming wait's reason in job.rs.
    #[test]
    fn wait_joins_only_a_finished_thread() {
        let mut e = sleeping(false);
        let began = Instant::now();
        let took = none_at_once(&mut e).unwrap();
        eprintln!("the new order: wait gave None in {took:?}");
        assert!(
            matches!(e.received, Some(Err(ExportError::Cancelled))),
            "{:?}",
            e.received
        );
        assert!(e.thread.is_some(), "the thread was joined");
        while !e.thread.as_ref().unwrap().is_finished() {
            assert!(
                began.elapsed() < Duration::from_secs(5),
                "the thread never ended"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(matches!(
            e.wait(Duration::ZERO),
            Some(Err(ExportError::Cancelled))
        ));
        assert!(e.thread.is_none() && e.received.is_none());
        assert_eq!(on_a_marked_thread(false), Ok([true, true]));

        let mut old = sleeping(true);
        let began = Instant::now();
        let why = must_fail(
            "today's order: wait gave None at once",
            none_at_once(&mut old),
        );
        let took = began.elapsed();
        eprintln!("today's order: {why}");
        assert!(
            took >= Duration::from_millis(180),
            "today's order joined in {took:?}"
        );
        let words = must_fail(
            "today's order on the UI thread: wait panicked nowhere",
            on_a_marked_thread(true),
        );
        eprintln!("today's order on the UI thread: {words}");
        assert!(
            words.contains("joining an export's thread") && words.contains("job.rs"),
            "{words}"
        );
    }
}
