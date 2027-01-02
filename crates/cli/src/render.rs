//! `spherecut render`: a project's sequence exported to an MP4 (M2 plan
//! section 9, DECISIONS D51), through the export crate's one handle.
//!
//! The steps, in order:
//!
//! 1. the command line, which clap parses (exit 2);
//! 2. the output, before any work, as `frame` checks it: something there
//!    is refused unless `--overwrite` is given, and a directory, pipe or
//!    device either way;
//! 3. the project, loaded (exit 1 with its error's code), and its media
//!    files, each looked at: a camera's pair of fisheye lenses renders
//!    stitched from the project's source, after a `provisional_geometry`
//!    warning when the table of cameras has superseded its stored
//!    geometry, and a GoPro EAC pair is refused `not_yet` (exit 1) until
//!    M3.18, before the offline check; then offline is exit 1, and a file
//!    that changed is a warning; then each clip's file, probed, is refused
//!    (exit 1) where the export would refuse it, in the export's words
//!    (`spherecut_export::source`) and naming the media: an equirect
//!    source of a camera's pair, a camera the table of cameras won't
//!    stitch, and a camera's pair whose lenses the frame lock refuses
//!    (their decoders opened for their info alone) are `not_equirect`;
//! 4. the flags' changes for this run, not saved: `--preset` through the
//!    project's own edits, so its rules hold, `--range` (`out_of_range`
//!    outside the sequence, exit 1) as the part of the sequence the export
//!    takes, and the export settings;
//! 5. the SIGINT handler and the GPU (exit 3 without one);
//! 6. `Export::start`, which refuses what needs no work (exit 1, or 3 for
//!    an encoder the run needs and hasn't);
//! 7. the `start` line, a `progress` line at most once a second, and the
//!    first Ctrl+C cancelling the export (exit 4, no file), as a panic on
//!    any thread does (exit 1);
//! 8. the result: the last line under `--json`, or a summary on stdout.
//!
//! Under `--json` every line on stdout is a whole D27 envelope whose
//! `result.event` names it, and the last is the run's document: the
//! result, or the error (D51). Without it, progress goes to stderr once a
//! second.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::Result;
use clap::{Args, ValueEnum};
use spherecut_agent::still::{self, Failure, about, failure, number, seconds};
use spherecut_cli::contract::{
    self, Envelope, Exit, FallbackInfo, Finishing, RenderAudio, RenderCheck, RenderDecode,
    RenderEvent, RenderProgress, RenderResult, RenderStages, RenderStart, Size, TimeRange, Warning,
    codes,
};
use spherecut_core::TimeSpec;
use spherecut_core::cancel::StopSource;
use spherecut_core::project::file::{self, FileError, MediaStatus};
use spherecut_core::project::{
    AudioChoice, Cap, CapMode, ClipId, Codec, Edit, EncoderChoice, Fingerprint, Media, MediaId,
    Orientation, Output, Project, Quality, Range, Source,
};
use spherecut_core::time::Time;
use spherecut_export::source::{Refusal, refusal};
use spherecut_export::{Decoder, Export, ExportError, ExportJob, Preset, Progress, Report};
use spherecut_media::probe::{ProbeReport, probe};
use spherecut_media::project::{Superseded, superseded_by_table};
use spherecut_render::caps::{CapsSpec, PatchError, Pole};
use spherecut_render::{AdapterChoice, Gpu, RenderError};
use spherecut_sphere::rig::Status;

use crate::{DOCUMENT_STARTED, PANICKED, emit, frame, interrupt, print_json, to_stderr};

/// How often the main thread looks for a Ctrl+C while the export runs.
const POLL: Duration = Duration::from_millis(10);

/// The most often a progress line goes out (section 9).
const PROGRESS_EVERY: Duration = Duration::from_secs(1);

#[derive(Args, Debug, Clone)]
pub struct RenderArgs {
    /// The project file.
    pub project: PathBuf,
    /// The MP4 to write. Something already there is refused unless
    /// --overwrite is given.
    #[arg(short, long, value_name = "OUT.mp4")]
    pub output: PathBuf,
    /// The output's preset: flat-16x9-1080 and the rest of flat-WxH-SIDE
    /// (16x9, 9x16, 1x1 or 4x5 at 1080, 1440 or 2160), or 360-3840,
    /// 360-5760 or 360-7680 [default: the sequence's]
    #[arg(long, value_name = "NAME", value_parser = preset)]
    pub preset: Option<Preset>,
    /// [default: the sequence's]
    #[arg(long, value_enum)]
    pub codec: Option<CodecArg>,
    /// auto tries the GPU's VA-API encoder and goes on in software,
    /// saying so; vaapi fails instead (exit 3) [default: the sequence's]
    #[arg(long, value_enum)]
    pub encoder: Option<EncoderArg>,
    /// [default: the sequence's]
    #[arg(long, value_enum)]
    pub quality: Option<QualityArg>,
    /// The part of the sequence to export, in sequence time: IN..OUT,
    /// each as frame's --time takes it (12.5, 1:02.5, 370f), either left
    /// out for the sequence's start or end; .. is all of it [default: the
    /// sequence's saved In and Out, or all of it]
    #[arg(long, value_name = "IN..OUT", value_parser = range, allow_hyphen_values = true)]
    pub range: Option<RangeArg>,
    /// Half the size, rounded up to a multiple of 8, with the encoder's
    /// fastest settings: a quick look.
    #[arg(long)]
    pub draft: bool,
    /// [default: the sequence's]
    #[arg(long, value_enum)]
    pub audio: Option<AudioArg>,
    /// Blur each frame over its shutter [default: the sequence's choice]
    #[arg(long)]
    pub motion_blur: bool,
    /// Export 8-bit from a 10-bit source.
    #[arg(long)]
    pub eight_bit: bool,
    /// auto decodes on VA-API on the rendering GPU's node and goes on in
    /// software, as frame's auto does; a camera's pair decodes its lenses
    /// on Vulkan Video where doctor's checks say it decodes their format,
    /// else on VA-API where they say VA-API does, else in software, each
    /// device going on in software if it can't. software never tries.
    #[arg(long, value_enum, default_value_t = DecoderArg::Auto)]
    pub decoder: DecoderArg,
    /// The Vulkan adapter to render on: auto (a GPU, else lavapipe), cpu
    /// (lavapipe), or part of an adapter's name or its PCI bus id
    /// [default: $SPHERECUT_ADAPTER, else auto].
    #[arg(long, value_name = "auto|cpu|NAME")]
    pub adapter: Option<String>,
    /// Replace what is at the output, if it is a regular file, once the
    /// new file is whole and has passed its checks.
    #[arg(long)]
    pub overwrite: bool,
    /// Print one JSON envelope a line instead of text (docs/cli-json.md).
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CodecArg {
    H264,
    Hevc,
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum EncoderArg {
    Auto,
    Vaapi,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum QualityArg {
    High,
    Medium,
    Small,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AudioArg {
    Copy,
    Aac,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DecoderArg {
    Auto,
    Software,
}

/// `--range`: either end may be left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeArg {
    pub start: Option<TimeSpec>,
    pub end: Option<TimeSpec>,
}

pub(crate) fn preset(s: &str) -> Result<Preset, String> {
    Preset::parse(s).ok_or_else(|| {
        let names: Vec<String> = Preset::all().iter().map(Preset::to_string).collect();
        format!("expected one of {}", names.join(", "))
    })
}

fn range(s: &str) -> Result<RangeArg, String> {
    let (a, b) = s
        .split_once("..")
        .ok_or_else(|| "expected IN..OUT, such as 2..7.5, 1:00..90f, 5.. or ..10".to_string())?;
    let side = |v: &str| match v {
        "" => Ok(None),
        v => v
            .parse::<TimeSpec>()
            .map(Some)
            .map_err(|e: spherecut_core::TimeSpecError| e.to_string()),
    };
    Ok(RangeArg {
        start: side(a)?,
        end: side(b)?,
    })
}

fn codec_name(c: Codec) -> &'static str {
    match c {
        Codec::H264 => "h264",
        Codec::Hevc => "hevc",
        Codec::Av1 => "av1",
    }
}

fn quality_name(q: Quality) -> &'static str {
    match q {
        Quality::High => "high",
        Quality::Medium => "medium",
        Quality::Small => "small",
    }
}

fn audio_name(a: AudioChoice) -> &'static str {
    match a {
        AudioChoice::Copy => "copy",
        AudioChoice::Aac => "aac",
        AudioChoice::None => "none",
    }
}

/// Run `spherecut render`, and print its lines.
pub fn run(args: RenderArgs) -> Result<Exit> {
    let json = args.json;
    let mut warnings = Vec::new();
    let outcome = render(&args, &mut warnings);
    match outcome {
        Ok(result) => {
            if json {
                let event = RenderEvent::Result(result);
                let envelope =
                    Envelope::new(contract::RENDER, Some(event), None).with_warnings(warnings);
                print_json(&envelope, Exit::Ok)
            } else {
                emit(&format!("{}\n", summary(&result)))?;
                Ok(Exit::Ok)
            }
        }
        Err(e) => {
            let exit = contract::frame_exit(e.code);
            if json {
                let envelope = Envelope::<RenderEvent>::new(contract::RENDER, None, Some(e))
                    .with_warnings(warnings);
                print_json(&envelope, exit)
            } else {
                to_stderr(&format!("error: {}\n", e.message));
                Ok(exit)
            }
        }
    }
}

/// Steps 2 to 7: the finished file's result, or why there is none.
fn render(args: &RenderArgs, warnings: &mut Vec<Warning>) -> Result<RenderResult, Failure> {
    // Step 2.
    frame::check_output(&args.output, args.overwrite)?;

    // Step 3.
    let mut project = file::load(&args.project).map_err(|e| project_error(&args.project, &e))?;
    let used: Vec<MediaId> = media(&project, "exporting", warnings)?
        .iter()
        .map(|m| m.id)
        .collect();
    let shown = spherecut_export::plan::shown_media(project.the_sequence());
    for &id in &used {
        let Some(m) = project.media_by_id(id) else {
            continue;
        };
        // The export's refusal of each file whose picture it shows,
        // before the run starts, in its words and naming the media, as
        // frame's is; a file heard only is never refused for its picture.
        // A file that doesn't probe goes on to the export, which says why.
        if shown.contains(&id) {
            match probe(&m.path) {
                Ok(report) => {
                    refuse(m, &report)?;
                    refuse_lock(m, &report)?;
                }
                Err(e) => tracing::debug!("{} didn't probe: {e}", m.path.display()),
            }
        }
        // The caps' patches, by the media rule; the export reads them
        // again on its own thread.
        patches(&mut project, id, "exporting", warnings)?;
    }

    // Step 4.
    let (range, ranged) = changes(&mut project, args, warnings)?;
    let saved = args.range.is_none() && ranged;
    let sequence = project.the_sequence();
    let preset = Preset::of(&sequence.output).ok_or_else(|| {
        let (w, h) = sequence.output.size();
        failure(
            codes::INVALID_PROJECT,
            format!("the sequence's {w}x{h} isn't one of the export presets; give --preset"),
        )
    })?;
    let mut settings = sequence.export;
    if let Some(c) = args.codec {
        settings.codec = match c {
            CodecArg::H264 => Codec::H264,
            CodecArg::Hevc => Codec::Hevc,
            CodecArg::Av1 => Codec::Av1,
        };
    }
    if let Some(e) = args.encoder {
        settings.encoder = match e {
            EncoderArg::Auto => EncoderChoice::Auto,
            EncoderArg::Vaapi => EncoderChoice::Vaapi,
            EncoderArg::Software => EncoderChoice::Software,
        };
    }
    if let Some(q) = args.quality {
        settings.quality = match q {
            QualityArg::High => Quality::High,
            QualityArg::Medium => Quality::Medium,
            QualityArg::Small => Quality::Small,
        };
    }
    if let Some(a) = args.audio {
        settings.audio = match a {
            AudioArg::Copy => AudioChoice::Copy,
            AudioArg::Aac => AudioChoice::Aac,
            AudioArg::None => AudioChoice::None,
        };
    }
    settings.motion_blur |= args.motion_blur;
    let rate = sequence.rate;

    // Step 5. Before the export's temporary files, so that the first
    // Ctrl+C never leaves one behind.
    interrupt::install().map_err(|e| {
        failure(
            codes::INTERNAL,
            format!("cannot install the SIGINT handler: {e}"),
        )
    })?;
    let adapter = match &args.adapter {
        Some(a) => AdapterChoice::parse(a),
        None => AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto),
    };
    let gpu = Gpu::headless(&adapter).map_err(spherecut_agent::still::render_error)?;

    // Step 6.
    let job = ExportJob {
        output: args.output.clone(),
        overwrite: args.overwrite,
        settings,
        range: ranged.then_some(Range {
            start: range.start,
            end: range.end,
        }),
        eight_bit: args.eight_bit,
        decoder: match args.decoder {
            DecoderArg::Auto => Decoder::Auto,
            DecoderArg::Software => Decoder::Software,
        },
        draft: args.draft,
        ..ExportJob::new(project, &args.output, gpu)
    };
    let mut export = Export::start(job).map_err(|e| export_error(&args.output, &e))?;

    // Step 7.
    let first = export.progress();
    let size = if args.draft {
        preset.draft_size()
    } else {
        preset.size()
    };
    let start = RenderStart {
        output: text(&args.output),
        project: text(&args.project),
        preset: preset.to_string(),
        size: Size {
            width: size.0,
            height: size.1,
        },
        draft: args.draft,
        rate,
        range,
        frames: first.frames_total,
        duration: i64::try_from(first.frames_total)
            .ok()
            .and_then(|n| rate.frame_to_time(n).ok())
            .unwrap_or(Time::ZERO),
        codec: codec_name(settings.codec),
        quality: quality_name(settings.quality),
        encoder: first.encoder,
        fallback: first.fallback.as_ref().map(FallbackInfo::from),
        audio: audio_name(settings.audio),
        motion_blur: settings.motion_blur,
    };
    if args.json {
        line(RenderEvent::Start(start));
    } else {
        // The part, when it is the sequence's saved In to Out (the M5.9
        // review's N2): a run without --range says what it took.
        let part = if saved {
            format!(
                ", the sequence's saved In to Out, {} s to {} s",
                seconds(range.start),
                seconds(range.end)
            )
        } else {
            String::new()
        };
        to_stderr(&format!(
            "rendering {} frames at {}×{} in {} to {}{part}\n",
            first.frames_total,
            size.0,
            size.1,
            first.encoder,
            args.output.display()
        ));
    }
    let mut last = Instant::now();
    let mut stopping = false;
    let report = loop {
        if let Some(done) = export.wait(POLL) {
            break done;
        }
        if interrupt::interrupted() && !stopping {
            tracing::info!("interrupted: stopping the export");
            export.cancel();
            stopping = true;
        }
        // A panic's document has gone out, and the run has failed: the
        // file it would write mustn't be left behind.
        if PANICKED.load(Ordering::SeqCst) && !stopping {
            tracing::info!("a panic: stopping the export");
            export.cancel();
            stopping = true;
        }
        if last.elapsed() >= PROGRESS_EVERY {
            last = Instant::now();
            let p = export.progress();
            if args.json {
                line(RenderEvent::Progress(progress(&p)));
            } else {
                to_stderr(&format!("{}\n", progress_text(&p)));
            }
        }
    };
    let report = report.map_err(|e| match e {
        // Whatever stopped the export, the interrupt did.
        _ if interrupt::interrupted() => cancelled(),
        e => export_error(&args.output, &e),
    })?;
    warnings.extend(
        report
            .warnings
            .iter()
            .map(|w| Warning::new(w.code, w.message.clone())),
    );
    for w in &report.warnings {
        tracing::warn!("{w}");
    }
    Ok(result(&args.output, &report))
}

/// A `start` or `progress` line. The result's line is the run's
/// document, which [`print_json`] writes; these go out before it, and a
/// reader that has gone away isn't an error (the export goes on, as
/// `frame` does with a closed stdout).
fn line(event: RenderEvent) {
    // A panic's document has gone out: it is the last line.
    if DOCUMENT_STARTED.load(Ordering::SeqCst) {
        return;
    }
    let envelope = Envelope::new(contract::RENDER, Some(event), None);
    match envelope.to_line() {
        Ok(l) => {
            if let Err(e) = emit(&l) {
                tracing::debug!("a progress line wasn't written: {e:#}");
            }
        }
        Err(e) => tracing::debug!("a progress line wasn't made: {e}"),
    }
}

/// The text of `path` for the JSON: bytes that aren't UTF-8 are U+FFFD.
fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn cancelled() -> Failure {
    failure(codes::CANCELLED, "interrupted: no file written")
}

/// Step 3's error: the file's own code, D27's `io_error` for reading it.
/// `frame --project`'s too.
pub(crate) fn project_error(path: &Path, e: &FileError) -> Failure {
    let code = match e.code() {
        "not_found" => "not_found",
        "io" => "io_error",
        "too_large" => "too_large",
        "not_project" => codes::NOT_PROJECT,
        "newer_schema" => codes::NEWER_SCHEMA,
        "malformed" => codes::MALFORMED_PROJECT,
        _ => codes::INVALID_PROJECT,
    };
    // Io and TooLarge already name the file.
    let message = match e {
        FileError::Io { .. } | FileError::TooLarge { .. } => e.to_string(),
        e => format!("{}: {e}", path.display()),
    };
    about(failure(code, message), path)
}

/// Step 3's look at every media the sequence's unmuted tracks use (m5-plan
/// 4, M5.2), which it gives back in the order their clips first come,
/// each by [`media_of`]: for a sequence that isn't one clip at its start,
/// the words name the first clip that uses it.
pub(crate) fn media<'p>(
    project: &'p Project,
    doing: &str,
    warnings: &mut Vec<Warning>,
) -> Result<Vec<&'p Media>, Failure> {
    let single = project.single_clip(doing).is_ok();
    let status = file::media_status(project);
    let mut used: Vec<&Media> = Vec::new();
    let clips = project
        .the_sequence()
        .tracks
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| &t.clips);
    for clip in clips {
        if used.iter().any(|m| m.id == clip.media) {
            continue;
        }
        let named = (!single).then_some(clip.id);
        used.push(media_of(
            project, &status, clip.media, named, doing, warnings,
        )?);
    }
    Ok(used)
}

/// Step 3's look at media `id`, which it gives back, `status` being every
/// media file's ([`file::media_status`]). A camera's pair of fisheye
/// lenses whose stored geometry the table has superseded gets a
/// `provisional_geometry` warning (M3 plan 11.4), and renders stitched;
/// a GoPro EAC pair fails `not_yet` until M3.18 in the export's words
/// (`Refusal::EacPair`), before the offline check, so nothing renders one
/// track as an equirect. Then an offline media fails, named by `clip`
/// where the words name one (else "the clip"), and a changed file is a
/// warning (M2 plan section 5.3) that says it is `doing` anyway:
/// `exporting`, or `frame --project`'s `rendering`. What the export
/// refuses on the file's probe is [`refuse`]'s.
pub(crate) fn media_of<'p>(
    project: &'p Project,
    status: &[MediaStatus],
    id: MediaId,
    clip: Option<ClipId>,
    doing: &str,
    warnings: &mut Vec<Warning>,
) -> Result<&'p Media, Failure> {
    let whose = match clip {
        Some(c) => format!("clip {c}'s"),
        None => "the clip's".to_owned(),
    };
    let Some((m, status)) = project.media().iter().zip(status).find(|(m, _)| m.id == id) else {
        return Err(failure(
            codes::INVALID_PROJECT,
            format!("{whose} media {} isn't in the project", id.0),
        ));
    };
    // A camera's pair: the table's other geometry, if it has one; an EAC
    // pair's refusal, which needs no probe and names no flag of frame's
    // (`--equirect` would show one track alone).
    match &m.source {
        Source::Equirect {} => {}
        Source::DualFisheye(d) => {
            if let Some(s) = superseded_by_table(d) {
                let message = superseded_message(&m.path, &s);
                tracing::warn!("{message}");
                warnings.push(Warning::new(codes::warnings::PROVISIONAL_GEOMETRY, message));
            }
        }
        Source::EacPair(_) => return Err(refused(&m.path, &Refusal::EacPair)),
    }
    match status {
        MediaStatus::Present => Ok(m),
        MediaStatus::Missing => {
            let which = match clip {
                Some(c) => format!("clip {c}"),
                None => "the clip".to_owned(),
            };
            Err(about(
                failure(
                    codes::MEDIA_OFFLINE,
                    format!(
                        "{which} is offline: {} isn't there (relinking is M5's)",
                        m.path.display()
                    ),
                ),
                &m.path,
            ))
        }
        MediaStatus::Changed(why) => {
            let message = format!(
                "{} isn't the file the project added ({why}); {doing} it anyway",
                m.path.display()
            );
            tracing::warn!("{message}");
            warnings.push(Warning::new(codes::warnings::MEDIA_CHANGED, message));
            Ok(m)
        }
    }
}

/// Step 3's look at media `id`'s cap patch PNGs (M3.20), by the
/// CLI's media rule, after [`media_of`]: each patched pole's file looked at
/// as `file::media_status` looks at a media's (its size, then its first
/// MiB), opened without waiting on it. A missing one, or one that is no
/// file to read (a folder, a FIFO), fails `media_offline`, saying which;
/// a changed one is the `media_changed` warning, said as [`media`] says
/// it, and `project`, the run's own copy, takes the file's present
/// fingerprint through `set_caps`, so that the export and the frame
/// draw the PNG as it now is. Then the caps are loaded on the run's thread: a PNG that won't
/// load (not a whole PNG, past a patch's limits, or changed while it was
/// read) fails `invalid_input`, the code of a picture the renderer can't
/// use, and one gone since the look `media_offline`. `None` for a media
/// with no caps. No error quotes a byte of the file.
pub(crate) fn patches(
    project: &mut Project,
    id: MediaId,
    doing: &str,
    warnings: &mut Vec<Warning>,
) -> Result<Option<Arc<CapsSpec>>, Failure> {
    let Some(m) = project.media_by_id(id) else {
        return Err(failure(
            codes::INVALID_PROJECT,
            format!("the clip's media {} isn't in the project", id.0),
        ));
    };
    if m.caps.nadir.is_none() && m.caps.zenith.is_none() {
        return Ok(None);
    }
    let offline_as = |pole: Pole, path: &Path, why: &str| {
        about(
            failure(
                codes::MEDIA_OFFLINE,
                format!(
                    "the project's media {id}'s {} patch {} {why}",
                    pole.name(),
                    path.display()
                ),
            ),
            path,
        )
    };
    let offline = |pole: Pole, path: &Path| offline_as(pole, path, "isn't there");
    // An open or a read that fails: gone, or there but not a file to read
    // (a folder, a pipe), said as it is.
    let unopened = |pole: Pole, path: &Path, e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::NotFound {
            offline(pole, path)
        } else {
            offline_as(pole, path, &format!("can't be read: {e}"))
        }
    };
    let mut caps = m.caps.clone();
    let mut changed = false;
    for pole in Pole::ALL {
        let cap = match pole {
            Pole::Nadir => caps.nadir.as_deref_mut(),
            Pole::Zenith => caps.zenith.as_deref_mut(),
        };
        let Some(Cap {
            mode: CapMode::Patch { path, fingerprint },
            ..
        }) = cap
        else {
            continue;
        };
        let Some((why, present)) =
            patch_status(path, fingerprint).map_err(|e| unopened(pole, path, e))?
        else {
            continue;
        };
        let message = format!(
            "{} isn't the file the project's cap was set with ({why}); {doing} it anyway",
            path.display()
        );
        tracing::warn!("{message}");
        warnings.push(Warning::new(codes::warnings::MEDIA_CHANGED, message));
        *fingerprint = present;
        changed = true;
    }
    if changed {
        project
            .apply(&[Edit::SetCaps {
                media: id,
                caps: caps.clone(),
            }])
            .map_err(|e| failure(codes::INTERNAL, format!("the caps' fingerprints: {e}")))?;
    }
    let spec = CapsSpec::load(&caps, |_, path| path.to_owned()).map_err(|(pole, e)| {
        let path = match pole.of(&caps).map(|c| &c.mode) {
            Some(CapMode::Patch { path, .. }) => path.clone(),
            _ => PathBuf::new(),
        };
        match e {
            PatchError::Unreadable(e) if e.kind() == std::io::ErrorKind::NotFound => {
                offline(pole, &path)
            }
            e => {
                // A picture the renderer can't use: render's own code.
                let mut f = still::render_error(RenderError::Invalid(String::new()));
                f.message = format!(
                    "the project's media {id}'s {} patch {} can't be drawn: {e}",
                    pole.name(),
                    path.display()
                );
                about(f, &path)
            }
        }
    })?;
    Ok(Some(Arc::new(spec)))
}

/// Whether the patch at `path` is the file `fingerprint` was taken of, as
/// `file::media_status` judges a media: `Err` where it can't be opened or
/// read, `Some` of why it changed and the file's present fingerprint,
/// `None` where it is the same. It is opened through `fs::open_regular`,
/// as the renderer's load and the agent's `patch_file` open it, so that a
/// FIFO is refused at once rather than waited on and a folder is said to
/// be no file (the D76 review's fourth finding), and the size and the
/// first MiB are both of the file it opened.
fn patch_status(
    path: &Path,
    fingerprint: &Fingerprint,
) -> std::io::Result<Option<(String, Fingerprint)>> {
    let opened = spherecut_core::fs::open_regular(path, u64::MAX)?;
    let present = Fingerprint {
        bytes: opened.metadata()?.len(),
        head: file::head_hash_of(&opened)?,
    };
    let why = if present.bytes != fingerprint.bytes {
        format!(
            "its size is {} bytes, not {}",
            present.bytes, fingerprint.bytes
        )
    } else if present.head != fingerprint.head {
        "its first MiB is different".into()
    } else {
        return Ok(None);
    };
    Ok(Some((why, present)))
}

/// The export's refusal of the media `m`, whose file `report` probed
/// (`spherecut_export::source::refusal`): an equirect source of a
/// camera's pair, a camera the table of cameras won't stitch, or an EAC
/// pair, with its code, in its words, and about the media's path. `frame
/// --project` refuses so too, on the report it renders from.
pub(crate) fn refuse(m: &Media, report: &ProbeReport) -> Result<(), Failure> {
    match refusal(m, report) {
        Some(r) => Err(refused(&m.path, &r)),
        None => Ok(()),
    }
}

/// The export's refusal of the media `m`, a camera's pair whose file
/// `report` probed, where the frame lock refuses its lenses
/// (`spherecut_export::source::pair_refusal`): their decoders opened for
/// their info alone ([`still::project_pair_refusal`]), before the run
/// starts, so that the refusal comes before any `start` line, in the
/// export's words about the media's path and `not_equirect`, as `frame
/// --project` refuses it. A lens that doesn't open goes on to the export,
/// which says why.
fn refuse_lock(m: &Media, report: &ProbeReport) -> Result<(), Failure> {
    let Source::DualFisheye(d) = &m.source else {
        return Ok(());
    };
    let stop = still::Stop::of(&StopSource::new());
    match still::project_pair_refusal(spherecut_media::Source::path(&m.path), report, d, &stop) {
        Ok(Some(r)) => Err(refused(&m.path, &r)),
        Ok(None) => Ok(()),
        Err(f) => {
            tracing::debug!("{}'s lenses didn't open: {}", m.path.display(), f.message);
            Ok(())
        }
    }
}

/// The refusal `r` of the media file at `path`, as the run's failure.
pub(crate) fn refused(path: &Path, r: &Refusal) -> Failure {
    about(failure(r.code(), r.message(path)), path)
}

/// `provisional_geometry`'s message for the media at `path`, whose
/// stored geometry the table superseded as `s` says (M3 plan 11.4). A
/// provisional entry is "a different guess", never a newer one: the table
/// keeps no order, so an older build reading a project made under a
/// later table finds its own guess different too (the M3.9 review's N4).
fn superseded_message(path: &Path, s: &Superseded) -> String {
    let now = match s.status {
        Status::Settled => "a settled one",
        _ => "a different guess",
    };
    format!(
        "{}: the project's lens geometry is provisional, and Spherecut's table of cameras now \
         has {now} ({}); the project keeps its own until an edit takes the table's",
        path.display(),
        s.evidence
    )
}

/// Step 4's changes to the project, made with its own edits so that its
/// rules hold: `--preset`. The part of the sequence exported, in its
/// time: `--range`'s, which the export's job takes (m5-plan 4), within
/// the sequence from 0 to its end; without one the project's saved range
/// (M5.9, D130: the sequence's saved In and Out, held to its end, but
/// for one clip, which takes its trim), as agents' `render` and the
/// window's Export take it; or all of it, with `saved_range_unused` where
/// a stored pair isn't taken. Whether the job takes a range, the second
/// value.
fn changes(
    project: &mut Project,
    args: &RenderArgs,
    warnings: &mut Vec<Warning>,
) -> Result<(TimeRange, bool), Failure> {
    let saved = project.saved_range();
    if args.range.is_none()
        && let Some(why) = project.saved_range_unused()
    {
        tracing::warn!("{why}");
        warnings.push(Warning::new(codes::warnings::SAVED_RANGE_UNUSED, why));
    }
    let sequence = project.the_sequence();
    let mut edits = Vec::new();
    if let Some(p) = args.preset {
        let output = match p {
            Preset::Flat { aspect, short_side } => Output::Flat { aspect, short_side },
            Preset::Sphere { width } => Output::Equirect {
                width,
                // A sphere keeps the sequence's turn.
                orientation: match sequence.output {
                    Output::Equirect { orientation, .. } => orientation,
                    Output::Flat { .. } => Orientation::IDENTITY,
                },
            },
        };
        edits.push(Edit::SetOutput {
            sequence: sequence.id,
            output,
        });
    }
    let length = sequence.end();
    let mut range = TimeRange {
        start: Time::ZERO,
        end: length,
    };
    if let Some(r) = args.range {
        let at = |t: TimeSpec| -> Result<Time, Failure> {
            match t {
                TimeSpec::Time(t) => Ok(t),
                TimeSpec::Frame(n) => i64::try_from(n)
                    .ok()
                    .and_then(|n| sequence.rate.frame_to_time(n).ok())
                    .ok_or_else(|| out_of_range(format!("--range: frame {n} is past the end"))),
            }
        };
        if let Some(t) = r.start {
            range.start = at(t)?;
        }
        if let Some(t) = r.end {
            range.end = at(t)?;
        }
        let shown = |t: Time| format!("{} s", seconds(t));
        if range.end > length {
            return Err(out_of_range(format!(
                "--range ends at {}, past the sequence's end at {}",
                shown(range.end),
                shown(length)
            )));
        }
        if range.start >= range.end {
            return Err(out_of_range(format!(
                "--range from {} to {} has no frames",
                shown(range.start),
                shown(range.end)
            )));
        }
    } else if let Some(marked) = saved {
        range = TimeRange {
            start: marked.start,
            end: marked.end,
        };
    }
    let ranged = args.range.is_some() || saved.is_some();
    if !edits.is_empty() {
        project.apply(&edits).map_err(|e| {
            failure(
                codes::INVALID_PROJECT,
                format!("the flags' changes break a rule of the project: {e}"),
            )
        })?;
    }
    Ok((range, ranged))
}

fn out_of_range(message: String) -> Failure {
    failure(codes::OUT_OF_RANGE, message)
}

/// An export's error, with its code (D51).
fn export_error(output: &Path, e: &ExportError) -> Failure {
    let f = failure(e.code(), e.to_string());
    match e {
        ExportError::OutputExists(_) => about(
            failure(
                codes::OUTPUT_EXISTS,
                format!(
                    "{} exists; pass --overwrite to replace it",
                    output.display()
                ),
            ),
            output,
        ),
        ExportError::Cancelled => cancelled(),
        ExportError::NoSpace { folder, .. } => about(f, folder),
        ExportError::Failed { .. } if e.code() == "io_error" => about(f, output),
        _ => f,
    }
}

fn progress(p: &Progress) -> RenderProgress {
    RenderProgress {
        frames_done: p.frames_done,
        frames_total: p.frames_total,
        fps: p.fps,
        elapsed: p.elapsed.as_secs_f64(),
        eta: p.eta.map(|d| d.as_secs_f64()),
        encoder: p.encoder,
        fallback: p.fallback.as_ref().map(FallbackInfo::from),
        decode_fallback: p.decode_fallback.as_ref().map(FallbackInfo::from),
        finishing: p.finishing.map(|(bytes_done, bytes_total)| Finishing {
            bytes_done,
            bytes_total,
        }),
    }
}

/// The line a second on stderr: "120 of 600 frames, 45.2 fps, 10.6 s
/// left (hevc_vaapi)".
fn progress_text(p: &Progress) -> String {
    if let Some((done, total)) = p.finishing {
        return format!(
            "finishing the file: {} of {} MB",
            done / 1_000_000,
            total / 1_000_000
        );
    }
    let left = match p.eta {
        Some(eta) => format!(", {} s left", number(eta.as_secs_f64().round())),
        None => String::new(),
    };
    format!(
        "{} of {} frames, {:.1} fps{left} ({})",
        p.frames_done, p.frames_total, p.fps, p.encoder
    )
}

fn result(output: &Path, r: &Report) -> RenderResult {
    RenderResult {
        output: text(output),
        frames: r.frames,
        duration: r.duration,
        size: Size {
            width: r.size.0,
            height: r.size.1,
        },
        draft: r.draft,
        rate: r.rate,
        codec: codec_name(r.codec),
        encoder: r.encoder,
        fallback: r.fallback.as_ref().map(FallbackInfo::from),
        decode: RenderDecode {
            path: r.decode.path,
            fallback: r.decode.fallback.as_ref().map(FallbackInfo::from),
        },
        ten_bit: r.ten_bit,
        audio: r.audio.as_ref().map(|a| RenderAudio {
            stream: a.stream,
            encoder: a.encoder,
            codec: a.codec.clone(),
            rate: a.rate,
            channels: a.channels,
            ambix: a.ambix,
            samples: a.samples,
        }),
        bytes: r.bytes,
        blur_capped: r.blur_capped,
        stabilize: r.stabilize.clone().map(Box::new),
        checks: r
            .checks
            .iter()
            .map(|c| RenderCheck {
                name: c.name,
                found: c.found.clone(),
            })
            .collect(),
        stages: RenderStages {
            decode: r.stages.decode.as_secs_f64(),
            render: r.stages.render.as_secs_f64(),
            readback: r.stages.readback.as_secs_f64(),
            encode: r.stages.encode.as_secs_f64(),
            finish: r.stages.finish.as_secs_f64(),
        },
        elapsed: r.elapsed.as_secs_f64(),
    }
}

/// The summary for people: "wrote out.mp4: 600 frames (20 s) at
/// 3840×1920, HEVC 10-bit in hevc_vaapi, AAC audio, 45.1 MB, 13 checks
/// passed", and what fell back.
fn summary(r: &RenderResult) -> String {
    let codec = match r.codec {
        "h264" => "H.264",
        "hevc" => "HEVC",
        _ => "AV1",
    };
    let bits = if r.ten_bit { "10-bit" } else { "8-bit" };
    let audio = match &r.audio {
        Some(a) if a.ambix => format!("{} ambiX audio", a.encoder),
        Some(a) => format!("{} audio", a.encoder),
        None => "no audio".into(),
    };
    let draft = if r.draft { " draft" } else { "" };
    let mut s = format!(
        "wrote {}: {} frames ({} s) at {}×{}{draft}, {codec} {bits} in {}, {audio}, {:.1} MB, \
         {} checks passed",
        r.output,
        r.frames,
        seconds(r.duration),
        r.size.width,
        r.size.height,
        r.encoder,
        r.bytes as f64 / 1e6,
        r.checks.len()
    );
    if let Some(f) = &r.fallback {
        s.push_str(&format!("; {} wasn't used ({})", f.from, f.reason));
    }
    if let Some(f) = &r.decode.fallback {
        s.push_str(&format!("; decoded in software ({}: {})", f.from, f.reason));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without `--range` a render takes `Project::saved_range` (the M5.9
    /// review's second finding): a project of one clip its trim, whatever
    /// is saved, saying so; cut in two, the saved pair; a saved In past
    /// the end all of it, saying why; `--range ..` all of it, saying
    /// nothing. `tests/render.rs` renders the saved pair and reads its
    /// words. Control: the one clip held to its saved pair.
    #[test]
    fn without_a_range_a_render_takes_the_saved_pair_by_one_rule() {
        use clap::Parser;
        use spherecut_core::project::{
            Caps, Edit, Fingerprint, INITIAL_VIEW, InOut, Media, MediaId, MediaVideo, Source,
            Stabilize, timeline,
        };
        use spherecut_core::time::FrameRate;
        use spherecut_testkit::control::must_fail;

        #[derive(Parser)]
        struct Cli {
            #[command(flatten)]
            render: RenderArgs,
        }
        let args = |more: &[&str]| {
            let mut all = vec!["render", "p.spherecut", "-o", "out.mp4"];
            all.extend_from_slice(more);
            Cli::try_parse_from(all).unwrap().render
        };
        let f = |n: i64| FrameRate::FPS_30.frame_to_time(n).unwrap();
        let media = Media {
            id: MediaId::NEW,
            path: PathBuf::from("/clips/a.mp4"),
            fingerprint: Fingerprint {
                bytes: 1_000_000,
                head: "0123456789abcdef".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 3840,
                height: 1920,
                rate: FrameRate::FPS_30,
                duration: f(6),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        };
        let mut project = Project::untitled(media, INITIAL_VIEW).unwrap();
        let mark = |project: &mut Project, start: i64, end: Option<i64>| {
            let sequence = project.the_sequence().id;
            let range = InOut {
                start: Some(f(start)),
                end: end.map(f),
            };
            project
                .apply(&[Edit::SetRange { sequence, range }])
                .unwrap();
        };
        let take = |project: &Project, more: &[&str]| {
            let mut warnings = Vec::new();
            let (range, ranged) =
                changes(&mut project.clone(), &args(more), &mut warnings).unwrap();
            let unused = warnings.iter().any(|w| w.code == "saved_range_unused");
            ((range.start, range.end), ranged, unused)
        };
        let all = (f(0), f(6));

        mark(&mut project, 2, Some(4));
        let (range, ranged, unused) = take(&project, &[]);
        assert_eq!((range, ranged, unused), (all, false, true));
        must_fail(
            "the one clip's render of the saved pair",
            range == (f(2), f(4)),
        );

        let v1 = project.the_sequence().tracks[0].id;
        let cut = timeline::razor(&project, f(3), &[v1]).unwrap();
        project.apply(&cut.edits).unwrap();
        assert_eq!(take(&project, &[]), ((f(2), f(4)), true, false));
        assert_eq!(take(&project, &["--range", ".."]), (all, true, false));

        mark(&mut project, 20, None);
        assert_eq!(take(&project, &[]), (all, false, true));
    }

    #[test]
    fn a_range_takes_times_or_frames_with_either_end_left_out() {
        let t = |s: &str| s.parse::<TimeSpec>().unwrap();
        assert_eq!(
            range("2..7.5"),
            Ok(RangeArg {
                start: Some(t("2")),
                end: Some(t("7.5"))
            })
        );
        assert_eq!(
            range("1:02.5..90f"),
            Ok(RangeArg {
                start: Some(t("1:02.5")),
                end: Some(t("90f"))
            })
        );
        assert_eq!(
            range("5.."),
            Ok(RangeArg {
                start: Some(t("5")),
                end: None
            })
        );
        assert_eq!(
            range("..10"),
            Ok(RangeArg {
                start: None,
                end: Some(t("10"))
            })
        );
        assert!(range("5").unwrap_err().contains("IN..OUT"));
        assert!(range("-1..5").is_err());
        assert!(range("a..5").is_err());
    }

    /// `provisional_geometry`'s message names the file and the table's
    /// entry with its evidence: "a settled one" when the entry is
    /// settled, and "a different guess" when it is provisional, never a
    /// newer one, since the table keeps no order (the M3.9 review's N4 and
    /// N11). Controls: a provisional entry held to the settled words, and
    /// a settled entry to the guess's.
    #[test]
    fn a_superseded_geometry_names_the_table_entry() {
        use spherecut_testkit::control::must_fail;

        let path = Path::new("/clips/cam.insv");
        let said = |status| {
            superseded_message(
                path,
                &Superseded {
                    status,
                    evidence: "measured on clips 8 to 10".into(),
                },
            )
        };
        let settled = |m: &str| m.contains("now has a settled one (measured on clips 8 to 10)");
        let guessed = |m: &str| {
            m.contains("now has a different guess (measured on clips 8 to 10)")
                && !m.contains("newer")
        };
        let m = said(Status::Settled);
        assert!(m.starts_with("/clips/cam.insv: ") && settled(&m), "{m}");
        let guess = said(Status::Provisional);
        assert!(
            guess.starts_with("/clips/cam.insv: ") && guessed(&guess),
            "{guess}"
        );
        must_fail(
            "a provisional entry held to the settled words",
            settled(&guess),
        );
        must_fail("a settled entry held to the guess's words", guessed(&m));
    }

    #[test]
    fn a_preset_is_named_as_the_table_names_it() {
        assert_eq!(preset("360-5760"), Ok(Preset::Sphere { width: 5760 }));
        let e = preset("flat-16x9-720").unwrap_err();
        assert!(
            e.contains("flat-16x9-1080") && e.contains("360-7680"),
            "{e}"
        );
    }
}
