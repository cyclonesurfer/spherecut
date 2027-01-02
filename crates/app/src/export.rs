//! The export window (M2 plan section 10.6): the sequence's output and
//! export settings, the range, the output file, and the export running
//! as a background job with its progress and Cancel.
//!
//! Each choice is an edit to the sequence, an undo step as the
//! Inspector's are, so the project saves what the export used. The
//! export runs on a clone of the project (the range applied to its
//! trim): edits made while it runs don't reach it. One runs at a time;
//! the window can be closed and opened again while it does. Starting it
//! looks at the output path and the render node, so that is a job too:
//! the UI thread never waits on a file (section 7.9).
//!
//! While the viewer plays, the export stands aside, and while a drag
//! runs (a seam drag of lens B or the distance among them, M3 plan 13.4)
//! it is held to a frame a UI pass, through its [`Pace`] (amendment 2
//! item 22). It renders on a
//! GPU device of its own beside the window's (D56), so that nothing it
//! submits or waits for shares a lock or a queue with the window's.
//!
//! The export follows the project's source, never the view (M3 plan 12,
//! 13.2): a camera's pair the project holds as a dual fisheye exports
//! stitched, under View ▸ Raw lenses too, with the startup doctor's
//! decode checks once its report is in. What the export refuses of the
//! media (`spherecut_export::source`: a camera's pair held as one
//! picture, a camera the table of cameras won't stitch, a GoPro EAC
//! pair) the window says in the export's words with Start off when the
//! open file's report tells it, and the export's start refuses on its
//! own probe of the file, whatever the viewer has opened of it. A
//! camera's pair whose lenses the frame lock refused the window says the
//! same way once its player's snapshot holds the refusal, by the lock's
//! field, and the export refuses on its own reading of the lenses.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use spherecut_core::project::{
    AudioChoice, Codec, Edit, EncoderChoice, Orientation, Output, Project, Quality, Range,
    Stabilize,
};
use spherecut_core::time::Time;
use spherecut_export::source::{Refusal, lock_field, refusal};
use spherecut_export::{Export, ExportError, ExportJob, Pace, Progress, Report};
use spherecut_media::doctor::{DoctorReport, Severity};
use spherecut_playback::lock::pairs_ahead;
use spherecut_playback::{LockStatus, PlayerConfig, PlayerSnapshot, VaapiDrain};
use spherecut_render::Gpu;

use crate::app::{AppState, DoctorState};
use crate::jobs::{Job, Poll, Threads};
use crate::notices::{Notice, NoticeKind};
use crate::transport::format_time;

/// What the window exports: the trim (in a sequence, all of it), from
/// the first selected key to the end of the last one's frame, or in a
/// sequence its saved In to Out (M5.9, D130), which the window opens to
/// when they are set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Span {
    #[default]
    Trim,
    Selection,
    Range,
}

/// Frames the viewer has ready beyond the one it shows before the
/// export's stages start a frame's work while it plays (D56): two, about
/// 67 ms at 30 fps.
pub const LEAD_FRAMES: usize = 2;

/// Where the app's export renders (D56).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExportDevice {
    /// A device of its own on the window's adapter: the default.
    #[default]
    Own,
    /// The window's own device, as M2.7 had it: for comparing the two
    /// (`SPHERECUT_EXPORT_DEVICE=window`), and what an export falls back
    /// to when a second device can't be had.
    Window,
}

impl ExportDevice {
    /// The environment variable that puts the export on the window's
    /// device: `window`; anything else, or nothing, is a device of its own.
    pub const ENV: &'static str = "SPHERECUT_EXPORT_DEVICE";

    pub fn parse(value: Option<&str>) -> ExportDevice {
        match value.map(str::trim) {
            Some(v) if v.eq_ignore_ascii_case("window") => ExportDevice::Window,
            _ => ExportDevice::Own,
        }
    }

    /// `own` or `window`, as the smoke document has it.
    pub fn name(self) -> &'static str {
        match self {
            ExportDevice::Own => "own",
            ExportDevice::Window => "window",
        }
    }
}

/// The window's state and the export running.
#[derive(Debug, Default)]
pub struct ExportUi {
    pub open: bool,
    /// The output file's name, `.mp4` added; empty until the window
    /// first opens with a project, which names it.
    pub name: String,
    pub span: Span,
    /// Whether the clip's audio can be copied into the output, and why
    /// not: for the media file, the output kind and what turns the
    /// picture (a 360 output's orientation and the media's
    /// stabilisation) it was asked for.
    audio: Option<AudioCheck>,
    /// An export refused for a file at its output: the "Replace it?"
    /// window, and the project it would export.
    pub replace: Option<Replace>,
    run: Option<Running>,
    /// How the last export ended.
    pub last: Option<Result<Report, ExportError>>,
    /// Where the next export renders.
    pub device: ExportDevice,
    /// Where the last one to start rendered.
    pub device_used: Option<ExportDevice>,
    /// The UI's side of the pace: [`SpherecutApp::logic`](crate::app::SpherecutApp::logic)
    /// passes it each pass.
    pub pace: Arc<Pace>,
    threads: Threads,
}

#[derive(Debug)]
struct AudioCheck {
    media: PathBuf,
    sphere: bool,
    /// What may turn a 360 output's picture, and so its ambiX: the
    /// output's orientation and the media's stabilisation (M4.9 design
    /// 5.5); `None` for a flat output, which turns no ambiX.
    turn: Option<(Orientation, Stabilize)>,
    state: Check,
}

#[derive(Debug)]
enum Check {
    Running(Job<Option<String>>),
    /// Why Copy can't be, or `None` when it can.
    Done(Option<String>),
}

/// A file at the output, to be replaced or not: Replace exports the
/// project as Start found it, not as it is now.
#[derive(Debug)]
pub struct Replace {
    pub path: PathBuf,
    project: Project,
    /// The part of the sequence it exports, as Start found it.
    range: Option<Range>,
}

#[derive(Debug)]
struct Running {
    output: PathBuf,
    /// The project the export was given, and the part of its sequence,
    /// kept for "Replace it?".
    project: Project,
    range: Option<Range>,
    state: Run,
    /// Cancel asked for: an export waiting to start doesn't, and one
    /// still starting is cancelled once it has.
    cancelled: Arc<AtomicBool>,
}

impl Running {
    fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

#[derive(Debug)]
enum Run {
    Starting(Job<(Result<Export, ExportError>, ExportDevice)>),
    Exporting(Box<Export>),
}

impl ExportUi {
    /// An export is starting or running.
    pub fn running(&self) -> bool {
        self.run.is_some()
    }

    /// Cancel the export running: it ends within about a frame's work,
    /// leaving nothing at its output.
    pub fn cancel(&mut self) {
        if let Some(r) = &mut self.run {
            r.cancelled.store(true, Ordering::Relaxed);
            if let Run::Exporting(e) = &r.state {
                e.cancel();
            }
        }
    }

    /// The running export's progress, once it has started.
    pub fn progress(&self) -> Option<Progress> {
        match &self.run.as_ref()?.state {
            Run::Exporting(e) => Some(e.progress()),
            Run::Starting(_) => None,
        }
    }

    /// The jobs' threads still running, for the join at exit: an export
    /// running is cancelled, and dropped (which waits for its threads)
    /// on a thread of its own.
    pub fn take_threads(&mut self) -> Vec<JoinHandle<()>> {
        if let Some(r) = self.run.take() {
            r.cancelled.store(true, Ordering::Relaxed);
            match r.state {
                Run::Starting(job) => self.threads.keep(job),
                Run::Exporting(export) => {
                    export.cancel();
                    self.threads
                        .keep(Job::spawn("export-stop", move || drop(export)));
                }
            }
        }
        if let Some(AudioCheck {
            state: Check::Running(job),
            ..
        }) = self.audio.take()
        {
            self.threads.keep(job);
        }
        self.threads.take()
    }
}

impl AppState {
    /// `Ctrl+E` and File ▸ Export…: the window, named for the project;
    /// without one, while an export runs, to follow or cancel it.
    pub fn open_export(&mut self) {
        let Some(doc) = &self.reframe.doc else {
            self.export.open = self.export.running();
            return;
        };
        if self.export.name.is_empty() {
            self.export.name = default_name(&doc.name());
        }
        // A sequence's saved In and Out, when they mark any of it, are
        // what it opens to (M5.9; `Project::saved_range`, the rule
        // `render` keeps too); otherwise all of it. One clip keeps the
        // span last chosen.
        if !self.export.running() && self.sequence_mode() {
            self.export.span = if doc.project.saved_range().is_some() {
                Span::Range
            } else {
                Span::Trim
            };
        }
        self.export.open = true;
    }

    /// Whether the viewer has frames in hand beyond the one it shows, so
    /// that the export's stages may start a frame's work while it plays
    /// (D56): [`LEAD_FRAMES`] ready in their slots, or as many as the
    /// slots hold beside the shown frame and one a draw holds. For a
    /// locked pair they are counted in pairs, clip times after the pair
    /// shown at which both lenses hold a ready frame, against each lens's
    /// share of the slots (`pair_lead`; M3 plan section 12), so that one
    /// lens running ahead while the other lags is no lead; with no
    /// player or no pair shown yet, as for one stream. Always while it
    /// doesn't play.
    pub(crate) fn viewer_lead(&self) -> bool {
        let s = &self.snapshot;
        let locked = s.lock.is_some_and(|l| l.status == LockStatus::Locked);
        if locked
            && !self.controls.per_slot_lead
            && let Some(player) = &self.player
            && let Some(Some(shown)) = s.shown.first()
        {
            // The slots' views never wait, so the UI thread may read them.
            let views = player.slots().views();
            return pair_lead(s.want_play, &views, s.epoch, shown.time, s.slots.active);
        }
        lead(s.want_play, &s.slots)
    }

    /// Whether the export is held to a frame a UI pass: the viewer
    /// plays, or a drag runs (the look's, the scrub's, the strip's, a
    /// curve's, the front's or a seam drag).
    pub(crate) fn export_held(&self) -> bool {
        self.snapshot.want_play || self.dragging()
    }

    /// Whether a drag runs: [`AppState::export_held`]'s.
    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
            || self.scrub.pending()
            || self.reframe.strip.dragging()
            || self.reframe.curves.dragging()
            || self.reframe.front_drag.is_some()
            || self.reframe.stitch.seam_drag.is_some()
    }

    /// The export started, its end turned into a notice, the audio
    /// check taken. Never waits.
    pub(crate) fn export_tick(&mut self) {
        let ui = &mut self.export;
        if let Some(a) = &mut ui.audio
            && let Check::Running(job) = &a.state
        {
            match job.poll() {
                Poll::Pending => {}
                Poll::Done(why) => a.state = Check::Done(why),
                Poll::Lost => a.state = Check::Done(Some("the audio couldn't be read".into())),
            }
        }
        let Some(run) = &mut ui.run else {
            return;
        };
        let ended = match &mut run.state {
            Run::Starting(job) => match job.poll().map(|(started, device)| {
                ui.device_used = Some(device);
                started
            }) {
                Poll::Pending => None,
                Poll::Done(Ok(export)) => {
                    if run.cancelled() {
                        export.cancel();
                    }
                    run.state = Run::Exporting(Box::new(export));
                    None
                }
                // Cancelled before it found the file: nothing to ask.
                Poll::Done(Err(ExportError::OutputExists(_))) if run.cancelled() => {
                    Some(Err(ExportError::Cancelled))
                }
                Poll::Done(Err(ExportError::OutputExists(path))) => {
                    ui.replace = Some(Replace {
                        path,
                        project: run.project.clone(),
                        range: run.range,
                    });
                    ui.run = None;
                    return;
                }
                Poll::Done(Err(e)) => Some(Err(e)),
                Poll::Lost => Some(Err(ExportError::Internal(
                    "the export didn't start: its thread ended".into(),
                ))),
            },
            Run::Exporting(export) => export.wait(Duration::ZERO),
        };
        let Some(result) = ended else {
            return;
        };
        let output = run.output.clone();
        ui.run = None;
        ui.last = Some(result.clone());
        self.notices.retain(|k| *k != NoticeKind::Export);
        self.notices.push(match result {
            Ok(report) => done_notice(&report),
            Err(ExportError::Cancelled) => Notice::new(
                NoticeKind::Export,
                Severity::Info,
                format!("The export to {} was cancelled", output.display()),
            )
            .impact("nothing was written"),
            Err(e) => Notice::new(
                NoticeKind::Export,
                Severity::Error,
                format!("The export to {} failed", output.display()),
            )
            .impact(format!("{e}; nothing was written")),
        });
    }

    /// Start exporting the window's range to `output`.
    fn start_export(&mut self, output: PathBuf, overwrite: bool) {
        let span = match (&self.reframe.doc, self.export.span) {
            (Some(doc), Span::Selection) => selection_span(doc),
            (Some(doc), Span::Range) => {
                let Some(range) = doc.project.saved_range() else {
                    return;
                };
                let project = doc.project.clone();
                self.export_project(project, Some(range), output, overwrite);
                return;
            }
            _ => None,
        };
        self.export_span(output, span, overwrite);
    }

    /// Start exporting `span` of the clip (its trim, for `None`) to
    /// `output`, replacing a file there if `overwrite`: Start's, the
    /// smoke run's and the tests'. The checks that look at files run on
    /// the job; one export runs at a time.
    pub fn export_span(&mut self, output: PathBuf, span: Option<(Time, Time)>, overwrite: bool) {
        if self.export.running() {
            return;
        }
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        let mut project = doc.project.clone();
        if let Some((start, end)) = span {
            let trim = Edit::SetTrim {
                clip: doc.clip().id,
                start: Some(start),
                end: Some(end),
            };
            if let Err(e) = project.apply(&[trim]) {
                self.notices.push(
                    Notice::new(
                        NoticeKind::Export,
                        Severity::Warning,
                        "That span can't be exported",
                    )
                    .impact(e.problem.to_string()),
                );
                return;
            }
        }
        self.export_project(project, None, output, overwrite);
    }

    /// Start exporting `project` to `output`, `range` of its sequence
    /// (all of it for `None`), replacing a file there if `overwrite`.
    fn export_project(
        &mut self,
        project: Project,
        range: Option<Range>,
        output: PathBuf,
        overwrite: bool,
    ) {
        if self.export.running() {
            return;
        }
        let window = self.gpu.clone();
        let media = project.media_by_id(project.the_clip().media).cloned();
        let mut job = self.export_job(project.clone(), &output, overwrite);
        job.range = range;
        let device = self.export.device;
        let pace = self.export.pace.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        tracing::info!(output = %output.display(), device = device.name(), "exporting");
        let starting = Job::spawn("export-start", {
            let cancelled = cancelled.clone();
            move || {
                // While the viewer plays, the export doesn't start: its
                // device's opening and its first allocations stalled the
                // viewer's uploads 60 ms on odin (D56).
                pace.stand_aside(|| cancelled.load(Ordering::Relaxed));
                if cancelled.load(Ordering::Relaxed) {
                    return (Err(ExportError::Cancelled), device);
                }
                // What the export refuses of the media, by what its file
                // holds, whatever the viewer has opened of it yet and
                // whoever started the export (Start, the smoke run, a
                // test), in the export's words of the media's path. A
                // file that doesn't probe goes on to the export, which
                // says why.
                if let Some(m) = &media {
                    let probed = spherecut_media::probe::probe_cancellable(
                        spherecut_media::Source::path(&m.path),
                        cancelled.clone(),
                    );
                    if cancelled.load(Ordering::Relaxed) {
                        return (Err(ExportError::Cancelled), device);
                    }
                    if let Ok(report) = probed
                        && let Some(r) = refusal(m, &report)
                    {
                        return (Err(ExportError::Invalid(r.message(&m.path))), device);
                    }
                }
                let (gpu, used) = export_device(window, device);
                job.gpu = gpu;
                (Export::start(job), used)
            }
        });
        self.export.run = Some(Running {
            output,
            project,
            range,
            state: Run::Starting(starting),
            cancelled,
        });
    }

    /// The job that exports `project` to `output`, replacing a file there
    /// if `overwrite`: on the window's device until the job finds its own
    /// (D56), at the window's pace, with the player's VA-API drain and
    /// the startup doctor's decode checks ([`doctor_decode_checks`]).
    fn export_job(&self, project: Project, output: &Path, overwrite: bool) -> ExportJob {
        let mut job = ExportJob::new(project, output, self.gpu.clone());
        job.overwrite = overwrite;
        job.pace = Some(self.export.pace.clone());
        job.vaapi_drain = self.export_drain();
        job.decode_checks = doctor_decode_checks(&self.doctor);
        job.fault = self.controls.export_fault.clone();
        job
    }

    /// The VA-API drain the window's exports decode with: the player's,
    /// since an export's downloads free their staging buffers in the
    /// window's process as the player's do, or, with no player, the one
    /// it would have had (`SPHERECUT_VAAPI_DRAIN`).
    fn export_drain(&self) -> VaapiDrain {
        self.player.as_ref().map_or_else(
            || PlayerConfig::default().vaapi_drain,
            |p| p.config().vaapi_drain,
        )
    }
}

/// The startup doctor's decode checks for an export (M3 plan amendment
/// 4): the report's own once it is in, from which the export chooses a
/// camera's pair's decode path; none while the doctor is pending or once
/// it is lost, when the export runs `doctor::decode_checks` itself, once,
/// where its choice needs them.
pub(crate) fn doctor_decode_checks(
    doctor: &DoctorState,
) -> Option<Arc<[spherecut_media::doctor::Check]>> {
    match doctor {
        DoctorState::Done(report) => Some(Arc::from(report.decode_checks.as_slice())),
        DoctorState::Pending(_) | DoctorState::Lost => None,
    }
}

/// What the export refuses of the open project's media, in its words
/// (`spherecut_export::source`), where the window knows it without a
/// probe: from the open file's report that the Info pane holds
/// ([`AppState::probed`]) while it is the media's, and, for a camera's
/// pair, from the player's lock status ([`lock_refusal`]), whether or not
/// the report is in. `refusal` reads the report alone and the snapshot is
/// the pass's copy, so nothing here waits and the UI thread may call it;
/// a refusal neither has answered yet is the export's start's, or the
/// export's own.
fn known_refusal(s: &AppState) -> Option<String> {
    let media = s.reframe.doc.as_ref()?.media()?;
    let probed = match &s.probed {
        Some((path, report)) if *path == media.path => refusal(media, report),
        _ => None,
    };
    probed
        .or_else(|| lock_refusal(&s.snapshot, media))
        .map(|r| r.message(&media.path))
}

/// The export's refusal of `media`, a camera's pair, where the frame
/// lock refused the pair the player opened of its file: by the field in
/// which the lenses differ, one of [`lock_field`]'s seven comparisons
/// (the export's `source::pair_refusal` compares the same fields, so it
/// would refuse the export in these words), never `open` or `slots`,
/// which say a member failed rather than that the lenses differ. Read
/// from the pass's `snapshot` alone: the UI thread never reads a track's
/// tables. It reads the snapshot's own path, never
/// `AppState::player_file`: while the LRV plays in the master's place
/// (M3 plan 15) the snapshot's lock is the proxy's group's, one stream's
/// halves, never a refusal of the master's lenses.
fn lock_refusal(
    snapshot: &PlayerSnapshot,
    media: &spherecut_core::project::Media,
) -> Option<Refusal> {
    if !matches!(
        media.source,
        spherecut_core::project::Source::DualFisheye(_)
    ) || snapshot.path.as_deref() != Some(media.path.as_path())
    {
        return None;
    }
    let LockStatus::Refused { field } = snapshot.lock?.status else {
        return None;
    };
    lock_field::ALL
        .into_iter()
        .find(|f| *f == field)
        .map(|field| Refusal::LensesDontLock { field })
}

/// [`AppState::viewer_lead`], from what the player says.
fn lead(playing: bool, slots: &spherecut_playback::slots::SlotStats) -> bool {
    !playing || slots.ready >= LEAD_FRAMES.min(slots.active.saturating_sub(2)).max(1)
}

/// [`AppState::viewer_lead`] for a locked pair, from the player's slot
/// `views` of open `epoch` and the time of the pair `shown`: the pairs
/// both lenses hold ready after it ([`pairs_ahead`]) against each
/// member's share of the `active` slots beside its shown frame and one a
/// draw holds, [`LEAD_FRAMES`] or fewer, one pair at 6 slots and two at 8
/// (M3 plan section 12). Always while it doesn't play.
fn pair_lead(
    playing: bool,
    views: &[spherecut_playback::SlotView],
    epoch: u64,
    shown: Time,
    active: usize,
) -> bool {
    let need = LEAD_FRAMES.min((active / 2).saturating_sub(2)).max(1);
    !playing || pairs_ahead(views, [0, 1], epoch, shown) >= need
}

/// The device an export renders on: a second one on the window's adapter,
/// or the window's when asked for or when a second can't be had. On the
/// export's starting thread: opening a device takes a while.
fn export_device(window: Gpu, want: ExportDevice) -> (Gpu, ExportDevice) {
    match want {
        ExportDevice::Window => (window, ExportDevice::Window),
        ExportDevice::Own => match window.beside("exporting") {
            Ok(gpu) => (gpu, ExportDevice::Own),
            Err(e) => {
                tracing::warn!(error = %e, "the export renders on the window's device");
                (window, ExportDevice::Window)
            }
        },
    }
}

/// The notice an export that ended well leaves: where, how, what was
/// checked.
fn done_notice(r: &Report) -> Notice {
    let mut how = format!(
        "{} frames ({}) in {}, with {}",
        r.frames,
        format_time(r.duration),
        format_duration(r.elapsed),
        r.encoder
    );
    if let Some(f) = &r.fallback {
        how.push_str(&format!(" ({} wasn't used: {})", f.from, f.reason));
    }
    if let Some(f) = &r.decode.fallback {
        how.push_str(&format!("; decoded in software ({})", f.reason));
    }
    let mut fix: Vec<String> = r.warnings.iter().map(|w| w.message.clone()).collect();
    if !r.checks.is_empty() {
        let names: Vec<&str> = r.checks.iter().map(|c| c.name).collect();
        fix.push(format!("Checked: {}", names.join(", ")));
    }
    let mut n = Notice::new(
        NoticeKind::Export,
        Severity::Info,
        format!("Exported {}", r.output.display()),
    )
    .impact(how);
    if !fix.is_empty() {
        n = n.fix(fix.join("\n"));
    }
    n
}

/// "1:05" or "42 s".
fn format_duration(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 {
        format!("{}:{:02}", s / 60, s % 60)
    } else {
        format!("{:.1} s", d.as_secs_f64())
    }
}

/// The output's name for a project named `project`: its stem, without
/// " (untitled)".
fn default_name(project: &str) -> String {
    let stem = project.trim_end_matches(" (untitled)");
    let stem = Path::new(stem)
        .file_stem()
        .map_or_else(|| "export".to_owned(), |s| s.to_string_lossy().into_owned());
    format!("{stem}.mp4")
}

/// From the first selected key to the end of the last one's frame, if
/// that is a span.
fn selection_span(doc: &crate::doc::Doc) -> Option<(Time, Time)> {
    let times: Vec<Time> = doc
        .keys()
        .into_iter()
        .filter(|k| doc.selection.contains(&k.id))
        .map(|k| k.at)
        .collect();
    let start = times.iter().copied().min()?;
    let last = times.iter().copied().max()?;
    let end = last
        .checked_add(doc.rate().frame_duration())
        .ok()?
        .min(doc.duration());
    (end > start && last > start).then_some((start, end))
}

/// The codecs in the order the window lists them: those this machine
/// can encode first (as doctor found), and the encoder `auto` uses for
/// each, `None` when there is none; doctor's answer not in yet, all of
/// them, unknown.
fn codecs(report: Option<&DoctorReport>) -> Vec<(Codec, Option<Option<String>>)> {
    let all = [Codec::H264, Codec::Hevc, Codec::Av1];
    let Some(report) = report else {
        return all.into_iter().map(|c| (c, None)).collect();
    };
    let mut v: Vec<_> = all
        .into_iter()
        .map(|c| {
            let prefix = codec_label(c);
            let encoder = report
                .export_encoders
                .iter()
                .filter(|e| e.format.starts_with(prefix))
                .find_map(|e| e.encoder.clone());
            (c, Some(encoder))
        })
        .collect();
    v.sort_by_key(|(_, e)| matches!(e, Some(None)));
    v
}

pub fn codec_label(c: Codec) -> &'static str {
    match c {
        Codec::H264 => "H.264",
        Codec::Hevc => "HEVC",
        Codec::Av1 => "AV1",
    }
}

fn quality_label(q: Quality) -> &'static str {
    match q {
        Quality::High => "High",
        Quality::Medium => "Medium",
        Quality::Small => "Small",
    }
}

fn encoder_label(e: EncoderChoice) -> &'static str {
    match e {
        EncoderChoice::Auto => "Auto (the GPU's, else software)",
        EncoderChoice::Vaapi => "The GPU's (VA-API)",
        EncoderChoice::Software => "Software",
    }
}

fn audio_label(a: AudioChoice) -> &'static str {
    match a {
        AudioChoice::Copy => "Copy",
        AudioChoice::Aac => "AAC",
        AudioChoice::None => "None",
    }
}

/// The folder the output goes in: the Files pane's, else the project's,
/// else the home directory.
fn output_dir(s: &AppState) -> PathBuf {
    s.files
        .dir()
        .map(Path::to_path_buf)
        .or_else(|| {
            let doc = s.reframe.doc.as_ref()?;
            doc.path.as_deref()?.parent().map(Path::to_path_buf)
        })
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The name field's file in `dir`, `.mp4` added; `None` for no name or
/// one with a slash.
pub fn output_path(dir: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() || name.contains('/') || name == "." || name == ".." {
        return None;
    }
    let mut path = dir.join(name);
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
    {
        path.as_mut_os_string().push(".mp4");
    }
    Some(path)
}

/// Check, on a job, whether the clip's audio can be copied into the
/// output, when the media or the output's kind has changed.
fn check_audio(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let Some(media) = doc.media() else {
        return;
    };
    let output = doc.project.the_sequence().output;
    let sphere = matches!(output, Output::Equirect { .. });
    let turn = match output {
        Output::Equirect { orientation, .. } => Some((orientation, media.stabilize.clone())),
        Output::Flat { .. } => None,
    };
    if s.export
        .audio
        .as_ref()
        .is_some_and(|a| a.media == media.path && a.sphere == sphere && a.turn == turn)
    {
        return;
    }
    if let Some(AudioCheck {
        state: Check::Running(job),
        ..
    }) = s.export.audio.take()
    {
        s.export.threads.keep(job);
    }
    let path = media.path.clone();
    let stabilised = media.clone();
    s.export.audio = Some(AudioCheck {
        media: path.clone(),
        sphere,
        turn,
        state: Check::Running(Job::spawn("export-audio", move || {
            // Whether the export turns the picture, as `planned` and the
            // run decide it: a 360 output's orientation, or a stabiliser
            // the media's block gives (which may read its IMU: on the
            // job, never the UI thread).
            let turns = match output {
                Output::Equirect { orientation, .. } => {
                    orientation != Orientation::IDENTITY
                        || spherecut_export::stabilize::applied(&stabilised)
                            .stab
                            .is_some()
                }
                Output::Flat { .. } => false,
            };
            spherecut_export::copy_refusal_turning(&path, &output, turns)
        })),
    });
}

/// The export window and its "Replace it?" window.
pub fn window(s: &mut AppState, ctx: &egui::Context) {
    replace_window(s, ctx);
    if !s.export.open {
        return;
    }
    if s.reframe.doc.is_none() && !s.export.running() {
        s.export.open = false;
        return;
    }
    check_audio(s);
    let mut open = true;
    egui::Window::new("Export")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .default_pos(ctx.content_rect().center() - egui::vec2(200.0, 200.0))
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            if s.reframe.doc.is_some() {
                settings_ui(s, ui);
                ui.separator();
            }
            run_ui(s, ui);
        });
    if !open {
        s.export.open = false;
    }
}

/// The choices: each an edit to the sequence.
fn settings_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let report = match &s.doctor {
        DoctorState::Done(r) => Some(r.clone()),
        _ => None,
    };
    let busy = s.export.running();
    let mut edit: Option<(&str, Vec<Edit>)> = None;
    let dir = output_dir(s);
    let Some(doc) = s.reframe.doc.as_ref() else {
        return;
    };
    let mut settings = doc.project.the_sequence().export;
    let before = settings;
    let selection = selection_span(doc);
    let sequence = s.sequence_mode();
    let marked = doc.project.saved_range();
    // A stored In at or past the end marks nothing: the choice says so.
    let past_end = sequence && marked.is_none() && !doc.project.the_sequence().range.is_empty();
    let audio_why = match s.export.audio.as_ref().map(|a| &a.state) {
        Some(Check::Done(why)) => why.clone(),
        _ => None,
    };
    let checking = matches!(
        s.export.audio.as_ref().map(|a| &a.state),
        Some(Check::Running(_))
    );
    ui.add_enabled_ui(!busy, |ui| {
        egui::Grid::new("export-settings")
            .num_columns(2)
            .spacing([12.0, 6.0])
            .show(ui, |ui| {
                ui.label("Output");
                if let Some(edits) = crate::inspector::output_menu(ui, doc, "export-output") {
                    edit = Some(("Set the output", edits));
                }
                ui.end_row();

                ui.label("Codec");
                let list = codecs(report.as_deref());
                let label = |c: Codec, e: &Option<Option<String>>| match e {
                    None => codec_label(c).to_owned(),
                    Some(Some(name)) => format!("{} ({name})", codec_label(c)),
                    Some(None) => format!("{} (no encoder here)", codec_label(c)),
                };
                let shown = list.iter().find(|(c, _)| *c == settings.codec).map_or_else(
                    || codec_label(settings.codec).to_owned(),
                    |(c, e)| label(*c, e),
                );
                egui::ComboBox::from_id_salt("export-codec")
                    .selected_text(shown)
                    .show_ui(ui, |ui| {
                        for (c, e) in &list {
                            ui.selectable_value(&mut settings.codec, *c, label(*c, e));
                        }
                    });
                ui.end_row();

                ui.label("Quality");
                egui::ComboBox::from_id_salt("export-quality")
                    .selected_text(quality_label(settings.quality))
                    .show_ui(ui, |ui| {
                        for q in [Quality::High, Quality::Medium, Quality::Small] {
                            ui.selectable_value(&mut settings.quality, q, quality_label(q));
                        }
                    });
                ui.end_row();

                ui.label("Encoder");
                egui::ComboBox::from_id_salt("export-encoder")
                    .selected_text(encoder_label(settings.encoder))
                    .show_ui(ui, |ui| {
                        for e in [
                            EncoderChoice::Auto,
                            EncoderChoice::Vaapi,
                            EncoderChoice::Software,
                        ] {
                            ui.selectable_value(&mut settings.encoder, e, encoder_label(e));
                        }
                    });
                ui.end_row();

                ui.label("Audio");
                ui.vertical(|ui| {
                    egui::ComboBox::from_id_salt("export-audio")
                        .selected_text(audio_label(settings.audio))
                        .show_ui(ui, |ui| {
                            let copy = ui.add_enabled(
                                audio_why.is_none(),
                                egui::Button::selectable(
                                    settings.audio == AudioChoice::Copy,
                                    audio_label(AudioChoice::Copy),
                                ),
                            );
                            if copy.clicked() {
                                settings.audio = AudioChoice::Copy;
                            }
                            if let Some(why) = &audio_why {
                                copy.on_disabled_hover_text(why.as_str());
                            }
                            for a in [AudioChoice::Aac, AudioChoice::None] {
                                ui.selectable_value(&mut settings.audio, a, audio_label(a));
                            }
                        });
                    if settings.audio == AudioChoice::Copy {
                        if checking {
                            ui.weak("Looking at the audio…");
                        } else if let Some(why) = &audio_why {
                            ui.weak(format!("Not copied: {why}"));
                        }
                    }
                });
                ui.end_row();

                ui.label("Motion blur");
                ui.checkbox(&mut settings.motion_blur, "Blur moves across a frame");
                ui.end_row();

                ui.label("Range");
                ui.vertical(|ui| {
                    if sequence {
                        // A sequence (M5.9): all of it, or its saved In
                        // to Out.
                        ui.radio_value(
                            &mut s.export.span,
                            Span::Trim,
                            format!(
                                "All of the sequence, 0:00 to {}",
                                format_time(doc.project.the_sequence().end())
                            ),
                        );
                        let text = match marked {
                            Some(r) => format!(
                                "In to Out, {} to {}",
                                format_time(r.start),
                                format_time(r.end)
                            ),
                            None if past_end => {
                                "In to Out (the saved In is at or past the end)".to_owned()
                            }
                            None => "In to Out (set them with I and O)".to_owned(),
                        };
                        ui.add_enabled_ui(marked.is_some(), |ui| {
                            ui.radio_value(&mut s.export.span, Span::Range, text);
                        });
                        return;
                    }
                    let clip = doc.clip();
                    ui.radio_value(
                        &mut s.export.span,
                        Span::Trim,
                        format!(
                            "The trim, {} to {}",
                            format_time(clip.source.start),
                            format_time(clip.source.end)
                        ),
                    );
                    let text = match selection {
                        Some((a, b)) => {
                            format!(
                                "The selected keys, {} to {}",
                                format_time(a),
                                format_time(b)
                            )
                        }
                        None => "The selected keys (select two or more)".to_owned(),
                    };
                    ui.add_enabled_ui(selection.is_some(), |ui| {
                        ui.radio_value(&mut s.export.span, Span::Selection, text);
                    });
                });
                ui.end_row();

                let file = ui.label("File");
                ui.vertical(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut s.export.name)
                            .desired_width(260.0)
                            .hint_text("name.mp4"),
                    )
                    .labelled_by(file.id);
                    ui.weak(format!("In {}", dir.display()));
                });
                ui.end_row();
            });
    });
    if settings != before {
        edit = Some(("Export settings", doc.set_export(settings)));
    }
    if (selection.is_none() || sequence) && s.export.span == Span::Selection {
        s.export.span = Span::Trim;
    }
    if (marked.is_none() || !sequence) && s.export.span == Span::Range {
        s.export.span = Span::Trim;
    }
    if let Some((label, edits)) = edit
        && !edits.is_empty()
    {
        s.edit(label, &edits);
    }
}

/// Start, or the running export's progress and Cancel.
fn run_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let dir = output_dir(s);
    let playing = s.snapshot.want_play;
    match &s.export.run {
        None => {
            let path = output_path(&dir, &s.export.name);
            // What the export would refuse, in its words, with Start off;
            // the export follows the source, never the view, so a
            // stitched pair under Raw lenses starts.
            let refused = known_refusal(s);
            let ready = s.reframe.doc.is_some() && path.is_some() && refused.is_none();
            if let Some(words) = refused {
                ui.label(words);
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(ready, egui::Button::new("Start")).clicked()
                    && let Some(path) = path
                {
                    s.start_export(path, false);
                }
                if ui.button("Close").clicked() {
                    s.export.open = false;
                }
            });
        }
        Some(r) => {
            let output = r.output.clone();
            ui.label(format!("Exporting to {}", output.display()));
            match &r.state {
                Run::Starting(_) => {
                    ui.add(egui::ProgressBar::new(0.0).text(if playing {
                        "Starting once the viewer stops"
                    } else {
                        "Starting…"
                    }));
                }
                Run::Exporting(e) => progress_ui(ui, &e.progress(), playing),
            }
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    s.export.cancel();
                }
                if ui
                    .button("Close")
                    .on_hover_text("The export goes on")
                    .clicked()
                {
                    s.export.open = false;
                }
            });
        }
    }
}

/// `playing`: the viewer plays, so the export stands aside (D56).
fn progress_ui(ui: &mut egui::Ui, p: &Progress, playing: bool) {
    let (fraction, text) = match p.finishing {
        Some((done, total)) if total > 0 => (
            done as f32 / total as f32,
            format!(
                "Writing the file: {:.0}%",
                100.0 * done as f64 / total as f64
            ),
        ),
        _ => {
            let fraction = if p.frames_total == 0 {
                0.0
            } else {
                p.frames_done as f32 / p.frames_total as f32
            };
            let mut text = format!("{} of {} frames", p.frames_done, p.frames_total);
            if playing {
                text.push_str(", waiting while the viewer plays");
            } else if p.fps > 0.0 {
                text.push_str(&format!(", {:.1} fps", p.fps));
            }
            if let Some(eta) = p.eta.filter(|_| !playing) {
                text.push_str(&format!(", {} left", format_duration(eta)));
            }
            (fraction, text)
        }
    };
    ui.add(egui::ProgressBar::new(fraction).text(text));
    let mut how = format!("With {}", p.encoder);
    if let Some(f) = &p.fallback {
        how.push_str(&format!(" ({} wasn't used: {})", f.from, f.reason));
    }
    ui.weak(how);
}

fn replace_window(s: &mut AppState, ctx: &egui::Context) {
    let Some(path) = s.export.replace.as_ref().map(|r| r.path.clone()) else {
        return;
    };
    let mut answer = None;
    egui::Window::new("Replace the file?")
        .id(egui::Id::unique("export-replace"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(format!("{} is there already.", path.display()));
            ui.horizontal(|ui| {
                if ui.button("Replace").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
    match answer {
        Some(true) => {
            if let Some(r) = s.export.replace.take() {
                s.export_project(r.project, r.range, r.path, true);
            }
        }
        Some(false) => s.export.replace = None,
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project of a clip that needn't be there: the job only names it.
    fn project() -> Project {
        Project::untitled(media(), crate::doc::INITIAL_VIEW).unwrap()
    }

    /// The media entry of a clip that needn't be there, an equirect.
    fn media() -> spherecut_core::project::Media {
        use spherecut_core::project::{
            Caps, Fingerprint, Media, MediaId, MediaVideo, Source, Stabilize,
        };
        use spherecut_core::time::FrameRate;

        Media {
            id: MediaId::NEW,
            path: "/clips/a.mp4".into(),
            fingerprint: Fingerprint {
                bytes: 1,
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 1024,
                height: 512,
                rate: FrameRate::FPS_30,
                duration: Time::from_secs(10),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        }
    }

    /// The window refuses a camera's pair's export in the frame lock's
    /// words only where the lock refused the pair on a field in which its
    /// lenses differ (the M3.11 review's R1): on each of `lock_field`'s
    /// seven, the export's own comparisons, naming that field; never on
    /// `open` or `slots`, which say a member failed rather than that the
    /// lenses differ, so that the export, comparing the same seven, would
    /// stitch the pair; and not while the pair is pending or locked, where
    /// the snapshot is another file's, or for media that isn't a pair.
    ///
    /// Control: a rule that takes every refusal for the lenses' refuses
    /// `open` and `slots` in words that say the lenses don't lock.
    /// Control: a rule that reads an LRV's snapshot as its master's
    /// refuses the master on the proxy's group's field (M3 plan 15).
    #[test]
    fn the_windows_lock_refusal_is_the_lenses_differing_never_a_failed_member() {
        use spherecut_camera::insta360::{NameRole, companions};
        use spherecut_core::project::{Media, Source};
        use spherecut_media::project::camera_source;
        use spherecut_playback::LockSnapshot;
        use spherecut_playback::lock::field;
        use spherecut_synth::insv::{InsvSpec, write_insv};
        use spherecut_testkit::control::must_fail;

        // A camera's pair's source, read from a synth file's trailer.
        let dir =
            std::env::temp_dir().join(format!("spherecut-app-lock-refusal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let spec = InsvSpec {
            frames: 2,
            ..InsvSpec::small()
        };
        let path = write_insv(&spec, &dir).unwrap().master;
        let report = spherecut_media::probe::probe(&path).unwrap();
        let camera = camera_source(spherecut_media::Source::path(&path), &report)
            .unwrap()
            .expect("a camera's source");
        std::fs::remove_dir_all(&dir).ok();
        let flat = media();
        let pair = Media {
            source: Source::DualFisheye(Box::new(camera)),
            ..flat.clone()
        };
        // The pair under an Insta360 master's name, whose LRV it implies.
        let master = Media {
            path: "/clips/VID_20250101_120000_00_002.insv".into(),
            ..pair.clone()
        };
        let lrv = companions(&master.path)
            .lrv
            .expect("an Insta360 master's name implies its LRV");
        // The lock's fields: the export's seven comparisons, then the two
        // that say a member failed.
        assert_eq!(field::ALL[..7], lock_field::ALL);
        assert_eq!(field::ALL[7..], [field::OPEN, field::SLOTS]);

        let snapshot = |path: &Path, status: Option<LockStatus>| PlayerSnapshot {
            path: Some(path.to_path_buf()),
            lock: status.map(|status| LockSnapshot {
                status,
                base: None,
                until: None,
            }),
            ..PlayerSnapshot::default()
        };
        let refused = |field| Some(LockStatus::Refused { field });
        let mut cases: Vec<(String, PlayerSnapshot, &Media, Option<Refusal>)> = field::ALL
            .into_iter()
            .map(|f| {
                let differ = f != field::OPEN && f != field::SLOTS;
                (
                    format!("refused on {f}"),
                    snapshot(&pair.path, refused(f)),
                    &pair,
                    differ.then_some(Refusal::LensesDontLock { field: f }),
                )
            })
            .collect();
        let other = Path::new("/clips/b.insv");
        for (what, snap, media) in [
            (
                "pending",
                snapshot(&pair.path, Some(LockStatus::Pending)),
                &pair,
            ),
            (
                "locked",
                snapshot(&pair.path, Some(LockStatus::Locked)),
                &pair,
            ),
            ("no lock", snapshot(&pair.path, None), &pair),
            (
                "refused on stss, the snapshot another file's",
                snapshot(other, refused(field::STSS)),
                &pair,
            ),
            (
                "refused on stss, the media an equirect",
                snapshot(&flat.path, refused(field::STSS)),
                &flat,
            ),
            (
                "refused on stss, the snapshot the media's LRV",
                snapshot(&lrv, refused(field::STSS)),
                &master,
            ),
        ] {
            cases.push((what.to_owned(), snap, media, None));
        }
        let holds = |rule: &dyn Fn(&PlayerSnapshot, &Media) -> Option<Refusal>| {
            cases.iter().try_for_each(|(what, snap, media, want)| {
                let got = rule(snap, media);
                if got == *want {
                    Ok(())
                } else {
                    Err(format!("{what}: {got:?}, not {want:?}"))
                }
            })
        };
        holds(&lock_refusal).unwrap();

        // Every refusal taken for the lenses'.
        let every = |snap: &PlayerSnapshot, media: &Media| match (snap.lock?.status, &media.source)
        {
            (LockStatus::Refused { field }, Source::DualFisheye(_))
                if snap.path.as_deref() == Some(media.path.as_path()) =>
            {
                Some(Refusal::LensesDontLock { field })
            }
            _ => None,
        };
        let why = must_fail("every refusal taken for the lenses'", holds(&every));
        eprintln!("every refusal taken for the lenses': {why}");

        // An LRV's snapshot read as its master's, as a reader keyed on
        // the file played would read it under a proxy (M3 plan 15).
        let played = |snap: &PlayerSnapshot, media: &Media| {
            let master = snap.path.as_deref().and_then(|p| {
                let c = companions(p);
                c.name
                    .is_some_and(|n| n.role == NameRole::Proxy)
                    .then_some(c.master)
                    .flatten()
            });
            match master {
                Some(m) => lock_refusal(
                    &PlayerSnapshot {
                        path: Some(m),
                        ..snap.clone()
                    },
                    media,
                ),
                None => lock_refusal(snap, media),
            }
        };
        let why = must_fail("an LRV's refusal taken for its master's", holds(&played));
        eprintln!("an LRV's refusal taken for its master's: {why}");
    }

    /// The window's export decodes with the player's VA-API drain, which
    /// the job carries to the export's decoder: in this process a
    /// download's freed staging buffer holds back the window's frames,
    /// whichever decoder made it.
    ///
    /// Control: the job `ExportJob::new` makes, as the CLI's and the
    /// agents' exports have it, carries no drain the player asks for.
    #[test]
    fn the_windows_export_drains_as_the_player_does() {
        use spherecut_media::backend::FfmpegBackend;
        use spherecut_testkit::control::must_fail;

        use crate::app::{AppParts, DoctorRun, SpherecutApp};
        use crate::settings::Settings;

        let gpu = Gpu::headless(&spherecut_render::AdapterChoice::Cpu).expect("lavapipe");
        let app = |vaapi_drain| {
            SpherecutApp::new(AppParts {
                gpu: gpu.clone(),
                backend: Arc::new(FfmpegBackend::new()),
                clock: Arc::new(spherecut_core::SystemClock::new()),
                audio: None,
                repaint: None,
                config: PlayerConfig {
                    vaapi_drain,
                    ..PlayerConfig::default()
                },
                doctor: DoctorRun::Never,
                list_dirs: false,
                settings: Settings::default(),
                cache_override: None,
                tree: None,
                open: Vec::new(),
            })
        };
        let apps: Vec<(VaapiDrain, SpherecutApp)> =
            [VaapiDrain::Download, VaapiDrain::Picture, VaapiDrain::Off]
                .into_iter()
                .map(|mode| (mode, app(mode)))
                .collect();
        let out = Path::new("/videos/a-export.mp4");
        let carries = |rule: fn(&AppState, Project, &Path) -> ExportJob| {
            apps.iter()
                .all(|(mode, a)| rule(&a.state, project(), out).vaapi_drain == *mode)
        };
        assert!(carries(|s, p, o| s.export_job(p, o, false)));
        must_fail(
            "the job ExportJob::new makes",
            carries(|s, p, o| ExportJob::new(p, o, s.gpu.clone())),
        );
    }

    #[test]
    fn the_viewer_has_its_lead_with_two_frames_ready_or_while_it_doesnt_play() {
        use spherecut_playback::slots::SlotStats;
        let slots = |active, ready| SlotStats {
            active,
            ready,
            ..SlotStats::default()
        };
        assert!(lead(false, &slots(4, 0)));
        assert!(!lead(true, &slots(4, 0)));
        assert!(!lead(true, &slots(4, 1)));
        assert!(lead(true, &slots(4, 2)));
        assert!(lead(true, &slots(6, 3)));
        // Three slots hold one ready beside the shown frame and a held one.
        assert!(lead(true, &slots(3, 1)));
        assert!(!lead(true, &slots(3, 0)));
    }

    #[test]
    fn the_export_has_a_device_of_its_own_unless_told_the_windows() {
        assert_eq!(ExportDevice::parse(None), ExportDevice::Own);
        assert_eq!(ExportDevice::parse(Some("own")), ExportDevice::Own);
        assert_eq!(ExportDevice::parse(Some("whatever")), ExportDevice::Own);
        assert_eq!(ExportDevice::parse(Some(" Window ")), ExportDevice::Window);
        assert_eq!(ExportDevice::Own.name(), "own");
        assert_eq!(ExportDevice::Window.name(), "window");
    }

    #[test]
    fn a_device_beside_the_windows_is_another_on_its_adapter() {
        let window = Gpu::headless(&spherecut_render::AdapterChoice::Cpu).expect("lavapipe");
        let (gpu, used) = export_device(window.clone(), ExportDevice::Own);
        assert_eq!(used, ExportDevice::Own);
        assert_ne!(gpu.device, window.device);
        assert_eq!(gpu.caps.info.name, window.caps.info.name);
        let (gpu, used) = export_device(window.clone(), ExportDevice::Window);
        assert_eq!(used, ExportDevice::Window);
        assert_eq!(gpu.device, window.device);
    }

    #[test]
    fn the_output_gets_mp4_and_refuses_a_path() {
        let dir = Path::new("/videos");
        assert_eq!(
            output_path(dir, "trip"),
            Some(PathBuf::from("/videos/trip.mp4"))
        );
        assert_eq!(
            output_path(dir, " trip.MP4 "),
            Some(PathBuf::from("/videos/trip.MP4"))
        );
        assert_eq!(
            output_path(dir, "trip.mov"),
            Some(PathBuf::from("/videos/trip.mov.mp4"))
        );
        assert_eq!(output_path(dir, ""), None);
        assert_eq!(output_path(dir, "a/b"), None);
        assert_eq!(output_path(dir, ".."), None);
    }

    #[test]
    fn the_default_name_is_the_projects() {
        assert_eq!(default_name("ride.spherecut"), "ride.mp4");
        assert_eq!(default_name("VID_0001 (untitled)"), "VID_0001.mp4");
        assert_eq!(default_name(""), "export.mp4");
    }

    #[test]
    fn durations_read_as_minutes_past_one() {
        assert_eq!(format_duration(Duration::from_millis(4200)), "4.2 s");
        assert_eq!(format_duration(Duration::from_secs(65)), "1:05");
    }

    /// A locked pair's lead is counted in pairs ahead of the one shown,
    /// against each member's share of the slots: at 6 slots, lens 0 two
    /// frames ahead with lens 1 none is no lead and one pair is; at 8, one
    /// pair isn't and two are; while the viewer doesn't play there is
    /// always one (D56's lead counted in pairs, M3 plan section 12).
    ///
    /// Control: today's lead, on the `SlotStats` the same views make,
    /// finds a lead in lens 0's two frames where `pair_lead` finds none.
    #[test]
    fn a_locked_pairs_lead_counts_pairs_not_slots() {
        use spherecut_core::time::FrameRate;
        use spherecut_playback::slots::SlotStats;
        use spherecut_playback::{SlotFrame, SlotState, SlotView};
        use spherecut_testkit::control::must_fail;

        const EPOCH: u64 = 1;
        let at = |k: i64| FrameRate::FPS_30.frame_to_time(k).unwrap();
        let view = |index: usize, state: SlotState, stream: usize, k: i64| SlotView {
            index,
            state,
            word: index as u64,
            frame: SlotFrame {
                stream,
                epoch: EPOCH,
                time: at(k),
                pts: k,
                run: 0,
                seq: k as u64,
                duration: Some(FrameRate::FPS_30.frame_duration()),
            },
        };
        // The pair shown at frame 3, and Ready frames `(stream, frame)`.
        let views = |ahead: &[(usize, i64)]| -> Vec<SlotView> {
            let shown = [
                view(0, SlotState::Shown, 0, 3),
                view(1, SlotState::Shown, 1, 3),
            ];
            let ready = ahead
                .iter()
                .enumerate()
                .map(|(i, &(stream, k))| view(i + 2, SlotState::Ready, stream, k));
            shown.into_iter().chain(ready).collect()
        };
        let shown = at(3);
        let lone = views(&[(0, 4), (0, 5)]);
        let one = views(&[(0, 4), (1, 4)]);
        let two = views(&[(0, 4), (1, 4), (0, 5), (1, 5)]);
        let pairs = |playing: bool, v: &[SlotView], active: usize| {
            pair_lead(playing, v, EPOCH, shown, active)
        };
        assert!(pairs(true, &one, 6));
        assert!(!pairs(true, &one, 8));
        assert!(pairs(true, &two, 8));
        assert!(pairs(false, &lone, 6));
        assert!(pairs(false, &views(&[]), 8));

        // Control: today's lead on the slots those views fill.
        let stats = |v: &[SlotView], active: usize| SlotStats {
            active,
            ready: v.iter().filter(|v| v.state == SlotState::Ready).count(),
            shown: v.iter().filter(|v| v.state == SlotState::Shown).count(),
            ..SlotStats::default()
        };
        let no_lead_in_one_lens = |lead_of: &dyn Fn(&[SlotView], usize) -> bool| {
            !lead_of(&lone, 6) && !lead_of(&views(&[(0, 4), (0, 5), (0, 6)]), 8)
        };
        assert!(no_lead_in_one_lens(&|v, active| pairs(true, v, active)));
        must_fail(
            "today's lead on the slots",
            no_lead_in_one_lens(&|v, active| lead(true, &stats(v, active))),
        );
    }

    /// The export's refusal of an equirect source on a camera's pair and
    /// the window's lens rule (`panes::lenses`) agree, on a synth camera
    /// file's report and on four made from it: one lens's size changed,
    /// one lens dropped, and each of those two with a cover art stream of
    /// a lens's size added (`attached_pic`, the M3.11 review's R16), which
    /// neither counts. The export, which can't depend on the app, writes
    /// the rule again over the report. The refusal offers Stitch it
    /// (`Refusal::EquirectOfPair`) exactly where the window raises it
    /// (`CameraFile::stitch_it`, the M3.11 review's R4): on the report as
    /// probed, and not with its geometry, its lenses or its camera taken
    /// away or the table's refusal put in.
    ///
    /// Controls: a rule that counts video streams without comparing their
    /// sizes disagrees on the changed report; one that counts cover art as
    /// a lens, sizes still compared, disagrees on the covered reports; and
    /// the offer before R4, on any two lenses, disagrees with the window's.
    #[test]
    fn the_exports_pair_rule_agrees_with_the_windows_lens_rule() {
        use spherecut_core::project::Source;
        use spherecut_export::source::{Refusal, refusal};
        use spherecut_media::backend::{FfmpegBackend, MediaBackend};
        use spherecut_media::probe::{ProbeReport, StreamKind};
        use spherecut_synth::insv::{InsvSpec, write_insv};
        use spherecut_testkit::control::must_fail;

        let dir =
            std::env::temp_dir().join(format!("spherecut-app-export-rule-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let spec = InsvSpec {
            frames: 2,
            ..InsvSpec::small()
        };
        let path = write_insv(&spec, &dir).unwrap().master;
        let report = FfmpegBackend::new().probe(&path).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        let lens_streams = |r: &ProbeReport| -> Vec<usize> {
            r.streams
                .iter()
                .enumerate()
                .filter(|(_, s)| s.kind == StreamKind::Video)
                .map(|(i, _)| i)
                .collect()
        };
        let mut changed = report.clone();
        let second = lens_streams(&changed)[1];
        changed.streams[second].video.as_mut().unwrap().width += 16;
        let mut dropped = report.clone();
        dropped.streams.remove(lens_streams(&dropped)[1]);
        let with_art = |r: &ProbeReport| {
            let mut art = report.streams[lens_streams(&report)[0]].clone();
            art.index = r.streams.len();
            art.disposition = vec!["attached_pic".into()];
            let mut r = r.clone();
            r.streams.push(art);
            r
        };
        let covered = with_art(&report);
        let single = with_art(&dropped);
        let reports = [&report, &changed, &dropped, &covered, &single];
        let mut media = project().media()[0].clone();
        media.source = Source::Equirect {};
        let agrees = |rule: &dyn Fn(&ProbeReport) -> Option<usize>| {
            reports.iter().all(|r| {
                let window = crate::panes::lenses(r).len();
                rule(r) == (window >= 2).then_some(window)
            })
        };
        let export = |r: &ProbeReport| match refusal(&media, r) {
            Some(Refusal::EquirectOfPair { lenses }) => Some(lenses),
            _ => None,
        };
        assert_eq!(export(&report), Some(2));
        assert_eq!(export(&covered), Some(2));
        assert_eq!(export(&single), None);
        assert!(agrees(&export));
        let counts = |r: &ProbeReport| {
            let n = r
                .streams
                .iter()
                .filter(|s| {
                    s.kind == StreamKind::Video
                        && !s.disposition.iter().any(|d| d == "attached_pic")
                })
                .count();
            (n >= 2).then_some(n)
        };
        must_fail("a rule that doesn't compare sizes", agrees(&counts));
        let keeps_art = |r: &ProbeReport| {
            let sizes: Vec<_> = r
                .streams
                .iter()
                .filter_map(|s| s.video.as_ref().map(|v| (v.width, v.height)))
                .collect();
            let all = sizes.first().is_some_and(|f| sizes.iter().all(|s| s == f));
            (sizes.len() >= 2 && all).then_some(sizes.len())
        };
        must_fail("a rule that counts cover art as a lens", agrees(&keeps_art));

        // Stitch it where the window raises it.
        let mut no_geometry = report.clone();
        no_geometry.camera_file.geometry = None;
        let mut refused = report.clone();
        refused.camera_file.table_refusal = Some("a refusal of the test's own".into());
        let mut no_lenses = report.clone();
        no_lenses.camera_file.lenses = None;
        let mut no_camera = no_lenses.clone();
        no_camera.camera = None;
        let offered = [&report, &no_geometry, &refused, &no_lenses, &no_camera];
        let stitchable =
            |r: &ProbeReport| matches!(refusal(&media, r), Some(Refusal::EquirectOfPair { .. }));
        let offers_as_the_window = |rule: &dyn Fn(&ProbeReport) -> bool| {
            offered.iter().all(|r| rule(r) == r.camera_file.stitch_it())
        };
        assert!(stitchable(&report));
        assert!(offers_as_the_window(&stitchable));
        must_fail(
            "the offer before R4, on any two lenses",
            offers_as_the_window(&|r| refusal(&media, r).is_some()),
        );
    }

    /// The window's exports carry the startup doctor's decode checks once
    /// its report is in (`DoctorState::Done`), from which an export
    /// chooses a camera's pair's decode path by K1's rule (M3 plan
    /// amendment 4): the job `AppState::export_job` makes for a window
    /// whose doctor is done carries the report's own checks, in its
    /// order (the M3.11 review's R10). While the doctor is pending, and
    /// once it is lost, `doctor_decode_checks` gives none, and the export
    /// runs doctor's checks itself.
    ///
    /// Controls: the job `ExportJob::new` makes, as the CLI's and the
    /// agents' exports have it, given to the same check, carries none;
    /// and `DoctorState::Lost`'s answer, given to the helper's check.
    #[test]
    fn the_window_passes_the_doctors_decode_checks_to_its_exports() {
        use std::collections::BTreeMap;

        use spherecut_media::backend::FfmpegBackend;
        use spherecut_media::doctor::{self, Check, CheckResult};
        use spherecut_testkit::control::must_fail;

        use crate::app::{AppParts, DoctorRun, SpherecutApp};
        use crate::settings::Settings;

        let check = |format: &str, path: &str, result| Check {
            format: format.into(),
            path: path.into(),
            codec: "hevc".into(),
            result,
            reason: None,
            fault: None,
            ffmpeg_log: Vec::new(),
        };
        // The test's own, of which no machine's doctor finds both.
        let ours = vec![
            check("HEVC Main", "vulkan", CheckResult::Works),
            check("HEVC Main", "vaapi", CheckResult::Fails),
        ];
        let report = DoctorReport {
            distro: doctor::Distro::Other,
            ffmpeg_version: "6.1.1".into(),
            libraries: BTreeMap::new(),
            hw_device_types: Vec::new(),
            decoders: Vec::new(),
            encoders: Vec::new(),
            gpu: doctor::Gpu {
                render_node: "/dev/dri/renderD128".into(),
                vendor: doctor::Vendor::Unknown,
                vendor_id: None,
            },
            devices: Vec::new(),
            vulkan_devices: Vec::new(),
            zero_copy: false,
            zero_copy_mode: spherecut_media::backend::ZeroCopy::Off,
            decode_checks: ours.clone(),
            encode_checks: Vec::new(),
            export_encoders: Vec::new(),
            issues: Vec::new(),
        };
        let key = |c: &Check| (c.format.clone(), c.path.clone(), c.result);
        let ours_in = |given: Option<Arc<[Check]>>| -> Result<(), String> {
            let given = given.ok_or("no checks")?;
            let given: Vec<_> = given.iter().map(key).collect();
            let want: Vec<_> = ours.iter().map(key).collect();
            if given == want {
                Ok(())
            } else {
                Err(format!("{given:?}, not {want:?}"))
            }
        };
        let report = Arc::new(report);

        // The window's job, its doctor done with the test's report.
        let gpu = Gpu::headless(&spherecut_render::AdapterChoice::Cpu).expect("lavapipe");
        let mut app = SpherecutApp::new(AppParts {
            gpu,
            backend: Arc::new(FfmpegBackend::new()),
            clock: Arc::new(spherecut_core::SystemClock::new()),
            audio: None,
            repaint: None,
            config: PlayerConfig::default(),
            doctor: DoctorRun::Never,
            list_dirs: false,
            settings: Settings::default(),
            cache_override: None,
            tree: None,
            open: Vec::new(),
        });
        app.state.doctor = DoctorState::Done(report.clone());
        let out = Path::new("/videos/a-export.mp4");
        let carries = |rule: fn(&AppState, Project, &Path) -> ExportJob| {
            ours_in(rule(&app.state, project(), out).decode_checks)
        };
        carries(|s, p, o| s.export_job(p, o, false)).unwrap();
        let none = must_fail(
            "the job ExportJob::new makes",
            carries(|s, p, o| ExportJob::new(p, o, s.gpu.clone())),
        );
        eprintln!("the job ExportJob::new makes: {none}");

        // The helper: the report's checks once done, none once lost.
        ours_in(doctor_decode_checks(&DoctorState::Done(report))).unwrap();
        must_fail(
            "DoctorState::Lost's answer",
            ours_in(doctor_decode_checks(&DoctorState::Lost)),
        );
        // Pending: none, so that the export runs doctor's checks itself.
        let (tx, rx) = std::sync::mpsc::channel();
        let pending = DoctorState::Pending(Job::from_receiver(rx));
        assert!(doctor_decode_checks(&pending).is_none());
        drop(tx);
    }
}
