//! The export's three threads (M2 plan section 8.2): decode, render, and
//! encode and mux, joined by bounded channels and stopped together by
//! one [`StopSource`].
//!
//! The encode stage runs on the job's own thread and owns the writer;
//! decode and render get threads of their own. Each stage ends on its
//! own error, on the stop, or when the stage after it has gone (its
//! channel closed), and [`run`] reports the first stage that failed for
//! a reason of its own.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spherecut_core::brand::APP_NAME;
use spherecut_core::cancel::{StopSource, StopToken};
use spherecut_core::fs::{SWEEP_AGE, follow_links, free_space, sweep_temp_files};
use spherecut_core::project::{
    CapMode, Clip, ClipId, Codec, DualFisheye, Gains, Media, MediaId, Output, Range, Sequence,
    Source as MediaSource, Target, ViewAnim,
};
use spherecut_core::time::Time;
use spherecut_media::backend::{
    self, DecodeMode, DecodePath, DecoderEvent, Exactness, FallbackReason, FfmpegBackend, HwKind,
    MediaBackend, NextFrame, SeekMode, SeekOutcome, VideoDecode, VideoFrame, VideoRequest,
    VideoStreamInfo,
};
use spherecut_media::doctor::{self, Check, CheckResult};
use spherecut_media::encode::{EncodeError, Mp4Writer, MuxOptions, StridedPlanes, VideoSettings};
use spherecut_media::hw::RenderNode;
use spherecut_media::inject::{EntryEdit, Finish, InjectError, TrackKind};
use spherecut_media::motion::Stabilizer;
use spherecut_media::probe::{ProbeReport, StreamKind};
use spherecut_media::spherical::{StereoMode, write};
use spherecut_media::{HwDevice, capture_ffmpeg_log};
use spherecut_render::caps::CapsSpec;
use spherecut_render::output::{FrameViews, frame_views_at};
use spherecut_render::{
    Filter, Gpu, LensFrame, Placement, PlaneSource, SourceFrames, Stereo, StillOptions,
    StillRenderer, UploadPath, ViewParams, YuvImage, YuvLayout,
};
use spherecut_sphere::DQuat;
use spherecut_sphere::rig::{Rig, Tune};

use crate::audio::{self, Feed};
use crate::check::{self, Expected, ExpectedAudio};
use crate::encoder::{EncoderKind, EncoderSetup};
use crate::error::{ExportError, Stage};
use crate::job::{
    AudioReport, DecodeReport, Decoder, Encoders, ExportJob, Fallback, Report, Shared, StabLog,
    StabSeen, StageTimes, panic_text,
};
use crate::pace::Pace;
use crate::plan::{self, Segment, SequencePlan, Shot};
use crate::preset::Preset;
use crate::source;
use crate::warning::{Warning, codes, lens_label, lens_short_words};

/// Decoded frames waiting for the GPU: the decoder runs a frame or two
/// ahead. For a camera's pair it counts pairs, two lens frames each (M3
/// plan section 12): two pairs in the channel, beside each decoder's
/// current and next frame and the pair being rendered, 10 lens frames,
/// 221 MB at 8K before FFmpeg's own frames and the download pools. K3
/// holds the pair's growth to 2.2 times one lens's (M3 plan 4.3, and
/// odin's readings in amendment 4); where an export grows past it, its
/// levers, in their order (4.3, risk 6), are the software fallback's
/// frame threads a decoder (`VideoRequest::threads`), the download
/// pool's size, this 2 → 1 for pairs (44 MB at 8K), then M3.11b's decode
/// onto the export's own device. None is applied: odin's 8K30 row says
/// whether one is needed, its growth measured as K3's was, each run in a
/// child process of its own, though over the whole export.
const DECODED_AHEAD: usize = 2;

/// Rendered frames waiting for the encoder: with the one being rendered
/// and the one being encoded, section 8.2's four readback buffers.
const RENDERED_AHEAD: usize = 2;

/// How often the encode stage looks at the stop while it waits.
const POLL: Duration = Duration::from_millis(50);

/// The source frames shown at output frame `n`, of the plan's segment
/// `seg`.
struct Held {
    n: u64,
    seg: usize,
    frames: Frames,
}

/// What a [`Held`] holds: an equirect source's one frame, or a camera's
/// pair's two at one clip time, by their place in the source's tracks;
/// or nothing, a gap in the sequence, which renders black.
enum Frames {
    Gap,
    One(Arc<VideoFrame>),
    Pair([Arc<VideoFrame>; 2]),
}

/// Output frame `n`, in the encoder's planes.
struct Rendered {
    n: u64,
    image: YuvImage,
    capped: bool,
}

/// How a stage ended.
enum Ended {
    Done,
    /// The export was stopped.
    Stopped,
    /// The stage after this one went away, having failed or stopped.
    Downstream,
    Failed(ExportError),
}

/// What the render stage needs of the project for each segment of the
/// plan, and what every frame shares.
#[derive(Clone)]
struct Looks {
    /// By segment: its clip's look, `None` for a gap.
    shots: Vec<Option<Arc<Look>>>,
    /// The size each frame renders at: the output's, or `--draft`'s.
    size: (u32, u32),
    yuv: YuvLayout,
    pace: Option<Arc<Pace>>,
}

/// What the render stage needs of the project to render one clip: its
/// view, and its media's picture.
#[derive(Clone)]
struct Look {
    /// The media, whose caps the renderer holds while its clips render.
    media: MediaId,
    anim: ViewAnim,
    targets: Vec<Target>,
    output: Output,
    blur: bool,
    opts: StillOptions,
    /// A camera's pair's rig and gains; `None` for an equirect source.
    pair: Option<PairLook>,
    /// The media's stabilisation (M4.8, design 4.2): `S` at each held
    /// frame's clip time turns its views; `None` at Off or where it can't
    /// be applied.
    stab: Option<Arc<Stabilizer>>,
    /// [`ExportFault`](crate::ExportFault)'s stabilisation faults.
    stab_fault: StabFault,
    /// The media's nadir and zenith caps (M3.20, D76), their PNGs read on
    /// the export's own thread before any decoder opens; `None` for a
    /// media with none.
    caps: Option<Arc<CapsSpec>>,
}

/// The job's stabilisation faults, as the render stage reads them.
#[derive(Clone, Default)]
struct StabFault {
    at_output: bool,
    at_shown: bool,
    after_view: bool,
    forced: Option<DQuat>,
    log: Option<StabLog>,
}

impl StabFault {
    fn of(f: &crate::ExportFault) -> StabFault {
        StabFault {
            at_output: f.stab_at_output,
            at_shown: f.stab_at_shown,
            after_view: f.stab_after_view,
            forced: f.stab_forced,
            log: f.stab_log.clone(),
        }
    }
}

impl Look {
    /// The views of output frame `n`, turned by `S` at the held frame's
    /// clip time `held` (D109: `S⁻¹ · q`, every sub-view by the one `S`),
    /// or as they are at Off. `shown` is the time of the frame lens 0
    /// shows, which only a fault reads `S` at.
    fn turned(&self, views: FrameViews, n: u64, held: Time, shown: Time, out: Time) -> FrameViews {
        let f = &self.stab_fault;
        let at = if f.at_output {
            out
        } else if f.at_shown {
            shown
        } else {
            held
        };
        let s = match (&self.stab, f.forced) {
            (_, Some(s)) => s,
            (Some(stab), None) => stab.at_clip(at.to_secs_f64()),
            (None, None) => return views,
        };
        if let Some(log) = &f.log {
            log.push(StabSeen {
                n,
                held,
                shown,
                at,
                s,
            });
        }
        if f.after_view {
            return FrameViews {
                views: views
                    .views
                    .into_iter()
                    .map(|v| ViewParams {
                        orientation: (v.orientation * s.inverse()).normalize(),
                        ..v
                    })
                    .collect(),
                ..views
            };
        }
        views.turned(s)
    }
}

/// What the render stage needs of a camera's pair (M3 plan section 12):
/// the rig built once, from the stored source (amendment 9's same-bytes
/// rule), and its gains, read at each held pair's clip time.
#[derive(Clone)]
struct PairLook {
    rig: Rig,
    gains: Gains,
    /// [`ExportFault::gains`](crate::ExportFault::gains): these in place of
    /// the source's.
    fault_gains: Option<[[f64; 3]; 2]>,
    /// [`ExportFault::gains_at_output`](crate::ExportFault::gains_at_output):
    /// the gains read at the output frame's clip time.
    gains_at_output: bool,
    /// [`ExportFault::late`](crate::ExportFault::late): lens k shows pair
    /// n − `late[k]`'s frame.
    late: [u64; 2],
}

impl PairLook {
    /// The frames shown for pair `n`, `pair`: lens k shows pair n −
    /// `late[k]`'s, pair 0's before that, from `memory`, which keeps the
    /// pairs as far back as the latest lens shows and nothing with no
    /// lens late.
    fn shown(
        &self,
        n: u64,
        pair: &[Arc<VideoFrame>; 2],
        memory: &mut VecDeque<(u64, [Arc<VideoFrame>; 2])>,
    ) -> [Arc<VideoFrame>; 2] {
        let most = self.late[0].max(self.late[1]);
        if most == 0 {
            return pair.clone();
        }
        memory.push_back((n, pair.clone()));
        let oldest = n.saturating_sub(most);
        while memory.front().is_some_and(|(m, _)| *m < oldest) {
            memory.pop_front();
        }
        [0, 1].map(|k| {
            let want = n.saturating_sub(self.late[k]);
            memory
                .iter()
                .find(|(m, _)| *m == want)
                .map_or_else(|| pair[k].clone(), |(_, p)| p[k].clone())
        })
    }
}

/// The whole export, on the job's thread: each media the plan shows set
/// up once (m5-plan 4, D122), and the audio chosen, then the video with
/// each of `encoders` in turn until one lasts past its first second
/// (section 8.3), then the last pass and the checks.
pub(crate) fn run(
    job: &ExportJob,
    preset: Preset,
    plan: SequencePlan,
    node: &RenderNode,
    encoders: &Encoders,
    shared: &Shared,
    stop: &StopSource,
) -> Result<Report, ExportError> {
    let sequence = job.project.the_sequence();
    // M2's shape, one clip at 0, exports as it did: its words name no
    // clip, and its audio may be copied.
    let single = job.project.single_clip("the export").is_ok();
    let folder = folder(&job.output, job.exact)?;
    // What an export or a frame killed in this folder left (D16).
    match sweep_temp_files(&folder, SWEEP_AGE) {
        Ok(gone) => {
            for p in gone {
                tracing::info!("removed {}, which a stopped export left", p.display());
            }
        }
        Err(e) => tracing::debug!("no sweep of {}: {e}", folder.display()),
    }

    let backend = FfmpegBackend::on_node(node.clone());
    // While the app's viewer plays, none of the export starts: reading the
    // file, opening the decoders and their first frames take the video
    // engine too, and the first frames' surfaces the GPU's memory (D56).
    if let Some(p) = &job.pace {
        p.stand_aside(|| stop.is_shut_down());
    }
    if stop.is_shut_down() {
        return Err(ExportError::Cancelled);
    }
    // Doctor's decode checks, run once for every camera's pair among the
    // media when the job carries none and `auto` needs them: the media of
    // every unmuted video clip, since a pair that ends early shows what
    // lies under it, which the plan's first frames may not.
    let mut candidates: Vec<MediaId> = plan.media();
    for c in sequence
        .tracks
        .iter()
        .filter(|t| t.kind == spherecut_core::project::TrackKind::Video && !t.muted)
        .flat_map(|t| &t.clips)
    {
        if !candidates.contains(&c.media) {
            candidates.push(c.media);
        }
    }
    let pairs = candidates
        .iter()
        .filter_map(|m| job.project.media_by_id(*m))
        .filter(|m| matches!(m.source, MediaSource::DualFisheye(_)))
        .count();
    let checks = match &job.decode_checks {
        None if pairs > 1 && job.decoder == Decoder::Auto => {
            Some(doctor::decode_checks(&node.path).into())
        }
        c => c.clone(),
    };
    // Each media the frames show, set up once, in the order they first
    // show it: the first's decoders are kept for its first segment. The
    // pair ends where the player ends it: at the earlier of its lenses'
    // ends (amendment 6), and its audio with it; past it the frames show
    // what lies under its clip, whose media may be one no frame showed
    // before (and a pair that ends early in turn), so the media are set
    // up and the pairs ended again until every media shown is set up.
    let mut setups: Vec<MediaSetup> = Vec::new();
    let mut spare: Option<(MediaId, Vec<Box<dyn VideoDecode>>)> = None;
    let mut plan = plan;
    loop {
        for id in plan.media() {
            if setups.iter().any(|s| s.decode.media == id) {
                continue;
            }
            let clip = plan
                .segments()
                .iter()
                .find(|s| s.shot.media() == Some(id))
                .and_then(|s| s.shot.clip());
            let media = job.project.media_by_id(id).ok_or_else(|| {
                ExportError::Invalid(format!("the clip's media {id} isn't in the project"))
            })?;
            let named = (!single).then_some(clip).flatten();
            let (setup, decs) =
                MediaSetup::of(job, &backend, media, named, checks.clone(), node, stop)?;
            if let Some(f) = &setup.decode_skipped {
                shared.decode_fell_back(f.clone());
            }
            if spare.is_none() {
                spare = Some((id, decs));
            }
            setups.push(setup);
        }
        plan = ended(job, plan, &setups, single)?;
        if plan
            .media()
            .iter()
            .all(|m| setups.iter().any(|s| s.decode.media == *m))
        {
            break;
        }
    }
    shared.set_total(plan.count());
    let mut warnings = Vec::new();
    for s in &setups {
        warnings.extend(s.warnings.iter().cloned());
        if let Some(l) = &s.pair {
            warnings.extend(l.short.clone());
        }
        if let Some(w) = &s.applied.warning {
            warnings.push(Warning::new(codes::NOT_STABILIZED, w.clone()));
        }
    }
    // 10-bit only where every clip's media is deeper than 8 bits.
    let ten_bit =
        !setups.is_empty() && setups.iter().all(|s| s.info.layout.bit_depth > 8) && !job.eight_bit;
    let s = &job.settings;
    let size = if job.draft {
        preset.draft_size()
    } else {
        preset.size()
    };
    let setup_of = |kind| setup(job, preset, &plan, kind, ten_bit);
    if s.codec == Codec::H264 && size.0 > H264_HARDWARE_WIDTH {
        warnings.push(Warning::new(
            codes::H264_LEVEL_6,
            format!(
                "H.264 at {}x{} needs level 6, which many players' hardware decoders can't \
                 play; HEVC or AV1 plays more widely at this size",
                size.0, size.1
            ),
        ));
    }
    let looks = looks(job, &plan, &setups, size)?;
    let (audio_plan, sources, audio_warnings) =
        audio_of(job, &plan, &setups, &backend, single, stop)?;
    warnings.extend(audio_warnings);
    let needed = needed(job, preset, &plan, encoders.kinds[0], audio_plan.as_ref());
    warnings.extend(room(&folder, needed, free_space(&folder))?);
    let decoding: Vec<DecodeSetup> = setups.iter().map(|s| s.decode.clone()).collect();

    let mut fallback = encoders.skipped.clone();
    let mut kinds = encoders.kinds.iter().peekable();
    let (attempt, setup) = loop {
        let Some(&kind) = kinds.next() else {
            return Err(ExportError::NoEncoder("no encoder is left to try".into()));
        };
        let setup = setup_of(kind);
        shared.encoder(setup.name, fallback.clone());
        // A try opens its encoder and renderer: not while the viewer plays.
        if let Some(p) = &job.pace {
            p.stand_aside(|| stop.is_shut_down());
        }
        // A new generation: the stop for this try's threads alone, while
        // a cancel stops them all.
        let token = stop.next();
        let looks = Looks {
            yuv: setup.yuv,
            ..looks.clone()
        };
        let tried = once(Once {
            job,
            setup: &setup,
            node,
            size,
            plan: &plan,
            looks,
            decoding: Decoding {
                media: decoding.clone(),
                spare: spare.take(),
                node: node.clone(),
                named: !single,
            },
            audio: audio_plan.as_ref().zip(sources.as_ref()),
            token,
            shared,
            stop,
        });
        match tried {
            Ok(a) => break (a, setup),
            Err(Tried::Early { error, code }) if kinds.peek().is_some() && !stop.is_shut_down() => {
                tracing::warn!(
                    "{} failed, going on in the next encoder: {error}",
                    setup.name
                );
                fallback = Some(Fallback {
                    from: setup.name,
                    code,
                    reason: error.to_string(),
                });
            }
            // The hardware asked for, or the last there was: exit 3 in
            // the CLI, as frame's `--decoder vaapi` (D51).
            Err(Tried::Early { error, code })
                if kind == EncoderKind::Vaapi && !stop.is_shut_down() =>
            {
                return Err(ExportError::Hardware {
                    encoder: setup.name,
                    code,
                    message: error.to_string(),
                });
            }
            Err(Tried::Early { error, .. } | Tried::Late(error)) => return Err(error),
        }
    };
    let Attempt {
        writer,
        blur_capped,
        feed,
        decode,
        busy,
    } = attempt;
    let decode_skipped = setups.iter().find_map(|s| s.decode_skipped.clone());
    let decode = DecodeReport {
        path: decode.path,
        fallback: decode.fallback.or(decode_skipped),
    };

    let mut edits = match sequence.output {
        Output::Equirect { .. } => vec![EntryEdit {
            track: TrackKind::Video,
            boxes: [
                write::st3d(StereoMode::Mono),
                write::sv3d_equirect(APP_NAME),
            ]
            .concat(),
        }],
        Output::Flat { .. } => Vec::new(),
    };
    if audio_plan.as_ref().is_some_and(|a| a.ambix) {
        edits.push(EntryEdit {
            track: TrackKind::Audio,
            boxes: write::sa3d_first_order_ambix(),
        });
    }
    warnings.extend(feed.as_ref().and_then(Feed::ended_early));
    // One last pass writes the file with its metadata, the moov first and
    // no video edit list (amendment 2 items 8 and 28).
    let finish = Finish {
        video_trak: match sequence.output {
            Output::Equirect { .. } => write::v1_equirect(APP_NAME),
            Output::Flat { .. } => Vec::new(),
        },
        drop_video_identity_edit: true,
        moov_first: true,
    };
    let mut progress = |done, total| {
        shared.finishing(done, total);
        !stop.is_shut_down()
    };
    let finishing = Instant::now();
    let tmp = writer
        .finish_temp(&edits, &finish, &mut progress)
        .map_err(|e| match e {
            _ if stop.is_shut_down() => ExportError::Cancelled,
            EncodeError::Inject(
                e @ (InjectError::Read { .. }
                | InjectError::Write { .. }
                | InjectError::Copy { .. }),
            ) => ExportError::failed(Stage::File, None, e.to_string()),
            EncodeError::Inject(e) => ExportError::failed(Stage::Metadata, None, e.to_string()),
            e => file_or(Stage::Mux, None, e),
        })?;
    if stop.is_shut_down() {
        return Err(ExportError::Cancelled);
    }
    // F052: the colour the encoder asked for, which the file must carry.
    let want = Expected {
        color: Some(setup.color),
        ..expected(job, preset, &plan, audio_plan.as_ref())
    };
    // A failed check drops `tmp`, which removes it.
    let checks = check::check(tmp.path(), &want, stop.shutdown_flag()).map_err(|e| {
        if stop.is_shut_down() {
            ExportError::Cancelled
        } else {
            e
        }
    })?;
    if stop.is_shut_down() {
        return Err(ExportError::Cancelled);
    }
    let stages = StageTimes {
        finish: finishing.elapsed(),
        ..busy
    };
    let persisted = if job.overwrite {
        tmp.persist_replace()
    } else {
        tmp.persist_new()
    };
    persisted.map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => ExportError::OutputExists(job.output.clone()),
        _ => ExportError::failed(
            Stage::File,
            None,
            format!("putting {} in place: {e}", job.output.display()),
        ),
    })?;
    let bytes = std::fs::metadata(&job.output).map_or(0, |m| m.len());
    Ok(Report {
        output: job.output.clone(),
        frames: plan.count(),
        duration: plan.duration(),
        size,
        draft: job.draft,
        rate: plan.rate(),
        codec: s.codec,
        encoder: setup.name,
        fallback,
        decode,
        ten_bit: setup.ten_bit(),
        audio: audio_plan.zip(feed.as_ref()).map(|(a, f)| AudioReport {
            stream: a.stream,
            encoder: a.encoder(),
            codec: a.codec().to_owned(),
            rate: f.rate(),
            channels: a.channels(),
            ambix: a.ambix,
            samples: f.total(),
        }),
        bytes,
        blur_capped,
        stabilize: setups
            .iter()
            .find_map(|s| s.applied.stab.as_ref().map(|s| s.info())),
        warnings,
        checks,
        stages,
        elapsed: shared.elapsed(),
    })
}

/// What the export reads of one media, found once before any frame
/// (m5-plan 4, D122): the probe and what every surface refuses of it,
/// its caps, its stabilisation, its decode path, its decoders' infos, a
/// camera's pair's rig and gains, and where its picture sits on the
/// sphere.
struct MediaSetup {
    /// What the decode stage opens the media's decoders from.
    decode: DecodeSetup,
    /// Lens 0's decoder's info as it first opened.
    info: VideoStreamInfo,
    /// A camera's pair's rig, gains, labels and end; `None` for an
    /// equirect source.
    pair: Option<PairSetup>,
    placement: Placement,
    /// What placing the picture did that the project didn't say.
    warnings: Vec<Warning>,
    caps: Option<Arc<CapsSpec>>,
    applied: crate::stabilize::Applied,
    /// The hardware decode `auto` passed over for it.
    decode_skipped: Option<Fallback>,
}

/// What the decode stage opens a media's decoders from: its file and a
/// request for each lens, the decoders' labels and ends.
#[derive(Debug, Clone)]
struct DecodeSetup {
    media: MediaId,
    path: PathBuf,
    /// By place in the source's tracks: an equirect source's one.
    requests: Vec<VideoRequest>,
    /// A camera's pair's lenses' labels, by place.
    labels: Option<[String; 2]>,
    /// Each decoder's container's end as it opened, by place.
    ends: Vec<Option<Time>>,
}

impl DecodeSetup {
    /// The media's decoders, opened on `backend`: an equirect source's
    /// one, or a camera's pair's two, by place. A lens is named by its
    /// track alone, as the window names it while it has no rig, and a
    /// failure by `clip` where it is one.
    fn open(
        &self,
        backend: &dyn MediaBackend,
        clip: Option<ClipId>,
    ) -> Result<Vec<Box<dyn VideoDecode>>, ExportError> {
        let pair = self.requests.len() == 2;
        (0..self.requests.len())
            .map(|place| {
                #[cfg(test)]
                fault::opened();
                backend
                    .open_video(&self.path, &self.requests[place])
                    .map_err(|e| {
                        if self.requests[place].interrupt.load(Ordering::Acquire) {
                            return ExportError::Cancelled;
                        }
                        let what = if pair {
                            format!("{} of {}", lens_label(None, place), self.path.display())
                        } else {
                            self.path.display().to_string()
                        };
                        let said = match clip {
                            Some(c) => format!("clip {c}: opening {what}: {e}"),
                            None => format!("opening {what}: {e}"),
                        };
                        ExportError::failed(Stage::Decode, None, said)
                    })
            })
            .collect()
    }
}

impl MediaSetup {
    /// `media` set up, and its decoders as they opened. `clip`, for a
    /// sequence that isn't M2's one clip at 0, is the first clip that
    /// shows it, which a refusal names.
    fn of(
        job: &ExportJob,
        backend: &FfmpegBackend,
        media: &Media,
        clip: Option<ClipId>,
        checks: Option<Arc<[Check]>>,
        node: &RenderNode,
        stop: &StopSource,
    ) -> Result<(MediaSetup, Vec<Box<dyn VideoDecode>>), ExportError> {
        let named = |m: String| match clip {
            Some(c) => format!("clip {c}: {m}"),
            None => m,
        };
        // The file once, before any decoder opens: what every surface
        // refuses is refused here too, for a library's caller
        // (`source::refusal`), and a pair's decode path is chosen from its
        // first lens's format.
        let report = backend.probe(&media.path).map_err(|e| {
            if stop.is_shut_down() {
                return ExportError::Cancelled;
            }
            ExportError::failed(
                Stage::Decode,
                None,
                named(format!("reading {}: {e}", media.path.display())),
            )
        })?;
        if let Some(r) = source::refusal(media, &report) {
            return Err(ExportError::Invalid(named(r.message(&media.path))));
        }
        // The media's caps, their PNGs read here on the export's own
        // thread whoever started it (never in `prepare` nor before
        // `Export::start`'s spawn), before any decoder opens: a patch that
        // can't be drawn refuses the export as the media's refusals do.
        let caps = caps_of(media)?;
        // The media's stabilisation, before any decoder opens: what can't
        // be applied is a warning, never a failed export (design 4.2).
        let applied = crate::stabilize::applied(media);
        if stop.is_shut_down() {
            return Err(ExportError::Cancelled);
        }
        let pair = match &media.source {
            MediaSource::DualFisheye(d) => Some(d.as_ref()),
            _ => None,
        };
        // Lens k is the stream `tracks[k]` names, never stream k
        // (amendment 12's R2); lens 0 is the media's video stream, whose
        // timing the clip follows.
        let streams: Vec<u32> = match pair {
            Some(d) => d.tracks.to_vec(),
            None => vec![media.video.stream],
        };
        // `frame --decoder auto`'s choice (amendment 2 item 25), or for a
        // pair K1's (amendment 4).
        let (decode, decode_skipped) =
            decode_choice(job, checks, pair.is_some(), &report, streams[0], node);
        let mut decoding = DecodeSetup {
            media: media.id,
            path: media.path.clone(),
            requests: streams
                .iter()
                .map(|&stream| video_request(job, stream, decode.clone(), stop))
                .collect(),
            labels: None,
            ends: Vec::new(),
        };
        let decs = decoding.open(backend, clip)?;
        let infos: Vec<VideoStreamInfo> = decs.iter().map(|d| d.info().clone()).collect();
        let info = infos[0].clone();
        let lenses = match pair {
            Some(d) => Some(PairSetup::of(job, backend, &media.path, d, &infos).map_err(
                |e| match e {
                    ExportError::Invalid(m) => ExportError::Invalid(named(m)),
                    e => e,
                },
            )?),
            None => None,
        };
        let (placement, warnings) = match pair {
            // Each lens is uploaded whole: a lens's picture has no
            // placement on the sphere (`render_from`), so none of
            // placement's warnings apply.
            Some(_) => (Placement::FULL, Vec::new()),
            None => {
                let (p, w) = placement(&info);
                let w = w
                    .into_iter()
                    .map(|w| match clip {
                        Some(_) => {
                            Warning::new(w.code, format!("media {}: {}", media.id, w.message))
                        }
                        None => w,
                    })
                    .collect();
                (p, w)
            }
        };
        decoding.labels = lenses.as_ref().map(|l| l.labels.clone());
        decoding.ends = infos.iter().map(|i| i.duration).collect();
        Ok((
            MediaSetup {
                decode: decoding,
                info,
                pair: lenses,
                placement,
                warnings,
                caps,
                applied,
                decode_skipped,
            },
            decs,
        ))
    }
}

/// `plan` again with each camera's pair's clips ended where the pair
/// ends, where it ends before their trims (`plan::ended_at`'s rule,
/// through [`SequencePlan::new`]): the frames end with the pair.
fn ended(
    job: &ExportJob,
    plan: SequencePlan,
    setups: &[MediaSetup],
    single: bool,
) -> Result<SequencePlan, ExportError> {
    #[cfg(test)]
    if switch::keeps_the_trim() {
        return Ok(plan);
    }
    if plan::keeps_trims() {
        return Ok(plan);
    }
    let end_of = |m: MediaId| {
        setups
            .iter()
            .find(|s| s.decode.media == m)
            .and_then(|s| s.pair.as_ref())
            .and_then(|p| p.end.map(|(place, at)| (place, at, p.labels.clone())))
    };
    pair_ended(
        job.project.the_sequence(),
        plan,
        job.range.is_some(),
        single,
        &end_of,
    )
}

/// `plan`, of `sequence` (over a range of it where `ranged`), with each
/// clip whose media's pair ends before its trim ended there: `end_of`
/// gives a media's pair's end, with the place of the lens that ends it
/// and the lenses' labels, `None` where it isn't a pair or its end isn't
/// known. A clip whose pair ends at or before the first frame it shows
/// is refused, naming the lens that ends it and both times (the M3.11
/// review's R27), and unless `single` the clip; never as a trim whose
/// end is the pair's.
fn pair_ended(
    sequence: &Sequence,
    plan: SequencePlan,
    ranged: bool,
    single: bool,
    end_of: &dyn Fn(MediaId) -> Option<(usize, Time, [String; 2])>,
) -> Result<SequencePlan, ExportError> {
    let end = |m: MediaId| end_of(m).map(|(_, at, _)| at);
    if let Some(short) = plan.pair_too_short(&end) {
        let (place, _, labels) = end_of(short.media).ok_or_else(|| {
            ExportError::Internal(format!("media {}'s pair has no end", short.media))
        })?;
        let lead = if single {
            "the camera's pair".to_owned()
        } else {
            format!("clip {}'s camera's pair", short.clip)
        };
        let start = if single {
            "the trim's start"
        } else {
            "its first frame"
        };
        return Err(ExportError::Invalid(format!(
            "{lead} ends at {:.3} s, where {} ends, at or before {start} at {:.3} s: it has no \
             frames to export",
            short.end.to_secs_f64(),
            labels[place],
            short.first.to_secs_f64()
        )));
    }
    let clamps = plan
        .segments()
        .iter()
        .filter_map(|s| s.shot.clip())
        .filter_map(|id| {
            sequence
                .tracks
                .iter()
                .flat_map(|t| &t.clips)
                .find(|c| c.id == id)
        })
        .any(|c| end(c.media).is_some_and(|at| at < c.source.end));
    if !clamps {
        return Ok(plan);
    }
    let range = ranged.then(|| plan.span());
    Ok(SequencePlan::new(
        sequence,
        range,
        &|c: &Clip| end(c.media),
    )?)
}

/// Each segment's look: its clip's view and its media's picture, one
/// [`Look`] a clip, shared by its segments.
fn looks(
    job: &ExportJob,
    plan: &SequencePlan,
    setups: &[MediaSetup],
    size: (u32, u32),
) -> Result<Looks, ExportError> {
    let sequence = job.project.the_sequence();
    let mut made: Vec<(ClipId, Arc<Look>)> = Vec::new();
    let mut shots = Vec::with_capacity(plan.segments().len());
    for seg in plan.segments() {
        let Shot::Clip { clip, media, .. } = seg.shot else {
            shots.push(None);
            continue;
        };
        if let Some((_, l)) = made.iter().find(|(c, _)| *c == clip) {
            shots.push(Some(l.clone()));
            continue;
        }
        let c = job
            .project
            .clip(clip)
            .ok_or_else(|| ExportError::Internal(format!("clip {clip} went")))?;
        let s = setups
            .iter()
            .find(|s| s.decode.media == media)
            .ok_or_else(|| ExportError::Internal(format!("media {media} wasn't set up")))?;
        let look = Arc::new(Look {
            media,
            anim: c.view.clone(),
            targets: job.project.targets().to_vec(),
            output: sequence.output,
            blur: job.settings.motion_blur,
            opts: StillOptions {
                filter: filter(&job.gpu),
                placement: s.placement,
                ..StillOptions::default()
            },
            stab: s.applied.stab.clone(),
            stab_fault: StabFault::of(&job.fault),
            caps: s.caps.clone(),
            pair: s.pair.as_ref().map(|l| PairLook {
                rig: l.rig,
                gains: l.gains.clone(),
                fault_gains: job.fault.gains,
                gains_at_output: job.fault.gains_at_output,
                late: job.fault.late,
            }),
        });
        made.push((clip, look.clone()));
        shots.push(Some(look));
    }
    Ok(Looks {
        shots,
        size,
        yuv: YuvLayout::I420,
        pace: job.pace.clone(),
    })
}

/// Where an export's audio comes from: M2's one clip over its trim
/// (copied or encoded), or a sequence's clips mixed.
enum AudioSources {
    One {
        path: PathBuf,
        turn: Option<audio::Turn>,
        /// The clip's trim, its end brought back to a camera's pair's
        /// end: the audio's span.
        trim: Range,
        /// The video's first frame, which the audio is cut to.
        origin: Time,
    },
    Mix {
        parts: Vec<audio::Part>,
        /// Samples in all: the export's span at 48 kHz.
        total: u64,
    },
}

/// The export's audio: its plan, where it comes from, and its warnings.
/// M2's one clip at 0 is chosen as it always was (`audio::choose`, copy
/// where it can); any other sequence mixes its heard clips
/// (`audio::choose_mix`), each file's clip axis from its media's
/// decoder (a media heard but never shown opens one for its info).
#[expect(clippy::type_complexity, reason = "the three answers together")]
fn audio_of(
    job: &ExportJob,
    plan: &SequencePlan,
    setups: &[MediaSetup],
    backend: &FfmpegBackend,
    single: bool,
    stop: &StopSource,
) -> Result<(Option<audio::Plan>, Option<AudioSources>, Vec<Warning>), ExportError> {
    let sequence = job.project.the_sequence();
    let origin_failed = |e: spherecut_core::TimeError| {
        ExportError::failed(Stage::Decode, None, format!("the video's first frame: {e}"))
    };
    if single {
        let Some(s) = setups.first() else {
            return Ok((None, None, Vec::new()));
        };
        let media = job
            .project
            .media_by_id(s.decode.media)
            .ok_or_else(|| ExportError::Invalid("the clip's media isn't in the project".into()))?;
        let turns = audio::turns(&sequence.output, || s.applied.stab.is_some());
        let (plan_a, warnings) =
            audio::choose(&media.path, job.settings.audio, &sequence.output, turns)?;
        let Some(a) = plan_a else {
            return Ok((None, None, warnings));
        };
        let span = plan.span();
        let trim = match (plan.source_time(0), plan.shot(0)) {
            (Ok(Some(start)), Some(shot)) => Range {
                start,
                end: shot
                    .source_time(span.end)
                    .ok()
                    .flatten()
                    .ok_or_else(|| ExportError::Invalid("the trim's end doesn't fit".into()))?,
            },
            _ => return Err(ExportError::Internal("one clip with no frame".into())),
        };
        let sources = AudioSources::One {
            path: media.path.clone(),
            turn: audio::Turn::of(s.applied.stab.as_ref(), &sequence.output),
            trim,
            origin: s.info.origin().map_err(origin_failed)?,
        };
        return Ok((Some(a), Some(sources), warnings));
    }
    let (chosen, warnings) =
        audio::choose_mix(&job.project, plan, job.settings.audio, &sequence.output)?;
    let Some((a, heard)) = chosen else {
        return Ok((None, None, warnings));
    };
    let mut origins: Vec<(MediaId, Time)> = setups
        .iter()
        .map(|s| s.info.origin().map(|o| (s.decode.media, o)))
        .collect::<Result<_, _>>()
        .map_err(origin_failed)?;
    let mut parts = Vec::with_capacity(heard.len());
    for h in heard {
        let origin = match origins.iter().find(|(m, _)| *m == h.media) {
            Some((_, o)) => *o,
            None => {
                let media = job.project.media_by_id(h.media).ok_or_else(|| {
                    ExportError::Invalid(format!("media {} isn't in the project", h.media))
                })?;
                let req = video_request(job, media.video.stream, DecodeMode::Software, stop);
                let dec = backend.open_video(&media.path, &req).map_err(|e| {
                    ExportError::failed(
                        Stage::Decode,
                        None,
                        format!("clip {}: opening {}: {e}", h.clip, media.path.display()),
                    )
                })?;
                let o = dec.info().origin().map_err(origin_failed)?;
                origins.push((h.media, o));
                o
            }
        };
        let turn = if a.ambix {
            let stab = setups
                .iter()
                .find(|s| s.decode.media == h.media)
                .and_then(|s| s.applied.stab.clone())
                .or_else(|| {
                    job.project
                        .media_by_id(h.media)
                        .and_then(|m| crate::stabilize::applied(m).stab)
                });
            audio::Turn::of(stab.as_ref(), &sequence.output)
        } else {
            None
        };
        parts.push(audio::Part {
            heard: h,
            origin,
            turn,
        });
    }
    let span = plan.span();
    let length = span
        .end
        .checked_sub(span.start)
        .map_err(|e| ExportError::Invalid(format!("the sequence's audio: {e}")))?;
    let total = audio::samples_in(length)?;
    Ok((Some(a), Some(AudioSources::Mix { parts, total }), warnings))
}

/// The widest picture VA-API encodes in H.264 on AMD's VCN 4, the
/// kernel's limit (research note encode.md, section 2); above it H.264
/// goes to libx264 at level 6.
const H264_HARDWARE_WIDTH: u32 = 4096;

/// What `frame --decoder auto` would decode on (D39): VA-API on the
/// GPU's node going on in software, or software with the reason when
/// there is no node to try.
fn decode_mode(decoder: Decoder, node: &RenderNode) -> (DecodeMode, Option<Fallback>) {
    match decoder {
        Decoder::Software => (DecodeMode::Software, None),
        Decoder::Auto if !node.path.exists() => (
            DecodeMode::Software,
            Some(Fallback {
                from: HwKind::VaApi.ffmpeg_name(),
                code: "hw_unavailable",
                reason: format!(
                    "no VA-API device: no render node at {}",
                    node.path.display()
                ),
            }),
        ),
        Decoder::Auto => (
            DecodeMode::Hardware {
                kind: HwKind::VaApi,
                device: None,
                fallback: backend::Fallback::Software,
            },
            None,
        ),
        Decoder::Vulkan => (vulkan(), None),
    }
}

/// Vulkan Video, its frames downloaded (`HwOutput::Download`, the
/// request's default), going on in software if it can't.
fn vulkan() -> DecodeMode {
    DecodeMode::Hardware {
        kind: HwKind::Vulkan,
        device: None,
        fallback: backend::Fallback::Software,
    }
}

/// Whether `Decoder::Auto` decodes a single stream by K1's rule, as a
/// camera's pair does ([`pair_decode`]): Vulkan Video download where
/// doctor's checks say Vulkan Video decodes the stream's format. False:
/// a single stream stays on VA-API, as D39 says ("auto never picks
/// Vulkan Video"), until F095's row, Vulkan Video download against the
/// VA-API gate row on the same clip in `bench_export_4k30_vaapi`, says
/// it wins (M3 plan amendment 7). [`stream_decode`] takes it as its
/// argument, so that a test holds both sides.
const SINGLE_STREAM_FOLLOWS_K1: bool = false;

/// Where the export decodes the media's `stream` (lens 0's, for a
/// camera's pair), which `report` probed: [`pair_decode`]'s choice for
/// a pair, [`stream_decode`]'s for a single stream. Doctor's decode
/// checks are read only where the choice needs them: `checks` (the
/// job's, or those `run` ran once for several pairs), or, when there are
/// none (the CLI's and the agents' exports), run here once.
fn decode_choice(
    job: &ExportJob,
    checks: Option<Arc<[Check]>>,
    pair: bool,
    report: &ProbeReport,
    stream: u32,
    node: &RenderNode,
) -> (DecodeMode, Option<Fallback>) {
    // D39's `Auto` for a pair too, `a_pair_export_ends_where_its_shorter_lens_ends`'s
    // control.
    #[cfg(test)]
    if switch::d39_for_pairs() {
        return decode_mode(job.decoder, node);
    }
    if pair {
        return crate::analysis::pair_decode_mode(job.decoder, report, stream, checks, node);
    }
    if job.decoder != Decoder::Auto || !SINGLE_STREAM_FOLLOWS_K1 {
        return decode_mode(job.decoder, node);
    }
    let format = stream_format(report, stream);
    let checks: Arc<[Check]> = match &checks {
        Some(c) => c.clone(),
        None => {
            let since = Instant::now();
            let checks = doctor::decode_checks(&node.path);
            tracing::info!(
                "doctor's decode checks for the export's decode path took {:.3} s",
                since.elapsed().as_secs_f64()
            );
            checks.into()
        }
    };
    stream_decode(job.decoder, SINGLE_STREAM_FOLLOWS_K1, format, &checks, node)
}

/// Doctor's format of the probed video `stream` ([`doctor::check_format`]),
/// or the stream in words when no check covers it.
pub(crate) fn stream_format(report: &ProbeReport, stream: u32) -> Result<&'static str, String> {
    let s = report
        .streams
        .iter()
        .find(|s| s.index == stream as usize && s.kind == StreamKind::Video);
    let Some(s) = s else {
        return Err(format!(
            "video stream {stream}, which the file doesn't hold"
        ));
    };
    let codec = s.codec.as_deref().unwrap_or("no codec");
    let (depth, chroma) = s
        .video
        .as_ref()
        .map_or((None, None), |v| (v.bit_depth, v.chroma_subsampling));
    doctor::check_format(codec, depth, chroma).ok_or_else(|| {
        let depth = depth.map_or("an unknown depth".into(), |d| format!("{d} bits"));
        format!("{codec} at {depth}")
    })
}

/// A camera's pair's decode path by K1's rule (M3 plan amendment 4;
/// D52's update), until M3.11b decodes onto the export's own device:
/// under `Auto`, Vulkan Video download where doctor's `checks` say
/// Vulkan Video decodes the lenses' `format`, else VA-API download where
/// they say VA-API does and the render node is there, else software with
/// why, in the words playback's decoder choice uses. Each hardware path
/// goes on in software if it can't. `Vulkan` asks for Vulkan Video
/// whatever the checks say, and `Software` decodes in software. Both
/// lenses' decoders run on the one decode thread.
pub(crate) fn pair_decode(
    decoder: Decoder,
    format: Result<&'static str, String>,
    checks: &[Check],
    node: &RenderNode,
) -> (DecodeMode, Option<Fallback>) {
    if decoder != Decoder::Auto {
        return decode_mode(decoder, node);
    }
    let vulkan_name = HwKind::Vulkan.ffmpeg_name();
    let name = match format {
        Ok(name) => name,
        Err(stream) => {
            return (
                DecodeMode::Software,
                Some(Fallback {
                    from: vulkan_name,
                    code: "hw_unsupported",
                    reason: format!("doctor checks no hardware decoding of {stream}"),
                }),
            );
        }
    };
    let check = |kind: HwKind| {
        checks
            .iter()
            .find(|c| c.format == name && c.path == kind.ffmpeg_name())
    };
    let works = |kind| check(kind).is_some_and(|c| c.result == CheckResult::Works);
    if works(HwKind::Vulkan) {
        return (vulkan(), None);
    }
    if works(HwKind::VaApi) {
        return decode_mode(Decoder::Auto, node);
    }
    let why = |kind| {
        check(kind)
            .and_then(|c| c.reason.clone())
            .unwrap_or_else(|| "not checked".into())
    };
    // Untested on both (no device), or no check at all: unavailable; a
    // device that refused or failed the format: unsupported.
    let tested = [HwKind::Vulkan, HwKind::VaApi]
        .into_iter()
        .any(|k| check(k).is_some_and(|c| c.result == CheckResult::Fails));
    (
        DecodeMode::Software,
        Some(Fallback {
            from: vulkan_name,
            code: if tested {
                "hw_unsupported"
            } else {
                "hw_unavailable"
            },
            reason: format!(
                "{name} decodes on no device (Vulkan: {}; VA-API: {})",
                why(HwKind::Vulkan),
                why(HwKind::VaApi)
            ),
        }),
    )
}

/// A single stream's decode path: `Auto` by K1's rule ([`pair_decode`])
/// when `follows_k1`, which is [`SINGLE_STREAM_FOLLOWS_K1`], else by D39
/// ([`decode_mode`]).
fn stream_decode(
    decoder: Decoder,
    follows_k1: bool,
    format: Result<&'static str, String>,
    checks: &[Check],
    node: &RenderNode,
) -> (DecodeMode, Option<Fallback>) {
    if follows_k1 {
        pair_decode(decoder, format, checks, node)
    } else {
        decode_mode(decoder, node)
    }
}

/// A fallback's reason as a pair's lens gives it: led by the lens's
/// label, so that the one report a pair has (lens 0's path, the first
/// fallback of either lens) says which lens left the hardware.
fn lens_reason(label: &str, reason: &str) -> String {
    format!("{label}: {reason}")
}

/// What `run` reads of a camera's pair before its frames, after both
/// lenses' decoders opened (M3 plan section 12).
struct PairSetup {
    /// The rig, built once from the stored source.
    rig: Rig,
    gains: Gains,
    /// Each lens's label, by its place in the source's tracks.
    labels: [String; 2],
    /// The pair's end, the earlier of its lenses', with the place of the
    /// lens that ends it (`plan::pair_end`).
    end: Option<(usize, Time)>,
    /// The short lens's warning, in the viewer's words.
    short: Option<Warning>,
}

impl PairSetup {
    /// The pair `source` makes of `path`, whose lenses' decoders opened as
    /// `infos` (by place): refused by the lock's field where the lock
    /// would refuse it, or by name where the source makes no rig.
    fn of(
        job: &ExportJob,
        backend: &dyn MediaBackend,
        path: &Path,
        source: &DualFisheye,
        infos: &[VideoStreamInfo],
    ) -> Result<PairSetup, ExportError> {
        let [i0, i1] = infos else {
            return Err(ExportError::Internal(format!(
                "a pair of {} lenses",
                infos.len()
            )));
        };
        if let Some(r) = source::pair_refusal(backend, path, source, [i0, i1]) {
            return Err(ExportError::Invalid(r.message(path)));
        }
        let tune = if job.fault.default_tune {
            Tune::default()
        } else {
            source.tune
        };
        let built = DualFisheye {
            tune,
            ..source.clone()
        };
        let rig = built.rig([i0.size.0, i1.size.0]).map_err(|e| {
            ExportError::Invalid(format!("{}'s source makes no rig: {e}", path.display()))
        })?;
        let labels = [0, 1].map(|place| lens_label(block_of(&rig, place), place));
        let short = lens_short([i0.frame_count, i1.frame_count]).map(|(place, frames)| {
            Warning::new(codes::LENS_SHORT, lens_short_words(&labels[place], frames))
        });
        Ok(PairSetup {
            rig,
            gains: source.gains.clone(),
            labels,
            end: plan::pair_end([i0, i1]),
            short,
        })
    }
}

/// The calibration block whose lens `rig` reads from track `place`, as
/// the window's `lens_name` finds it.
fn block_of(rig: &Rig, place: usize) -> Option<usize> {
    rig.lenses.iter().position(|l| l.track == place)
}

/// The lens of a camera's pair with fewer frames, by its place, and how
/// many fewer, from each lens's frame count: only when both counts are
/// known (M3 plan amendment 6), and never when they agree.
fn lens_short(counts: [Option<u64>; 2]) -> Option<(usize, u64)> {
    match counts {
        [Some(a), Some(b)] if a > b => Some((1, a - b)),
        [Some(a), Some(b)] if b > a => Some((0, b - a)),
        _ => None,
    }
}

/// What the decode stage asks for of the source's video `stream`:
/// decoded on `decode` with the job's VA-API drain, stopping for good at
/// `stop`'s shutdown.
fn video_request(
    job: &ExportJob,
    stream: u32,
    decode: DecodeMode,
    stop: &StopSource,
) -> VideoRequest {
    VideoRequest {
        stream: Some(stream as usize),
        decode,
        vaapi_drain: job.vaapi_drain,
        interrupt: stop.shutdown_flag(),
        ..VideoRequest::default()
    }
}

/// What one try at the video needs.
struct Once<'a> {
    job: &'a ExportJob,
    setup: &'a EncoderSetup,
    node: &'a RenderNode,
    size: (u32, u32),
    plan: &'a SequencePlan,
    looks: Looks,
    decoding: Decoding,
    /// The audio's plan and where it comes from.
    audio: Option<(&'a audio::Plan, &'a AudioSources)>,
    token: StopToken,
    shared: &'a Shared,
    stop: &'a StopSource,
}

/// What the decode stage opens each clip's decoders from.
struct Decoding {
    /// Each media the frames show.
    media: Vec<DecodeSetup>,
    /// The decoders `run` opened for the first media, which its first
    /// segment reads; `None` once a try took them.
    spare: Option<(MediaId, Vec<Box<dyn VideoDecode>>)>,
    /// Where the stage opens the rest.
    node: RenderNode,
    /// The stage's words name the clip: a sequence that isn't M2's one
    /// clip at 0.
    named: bool,
}

/// A try that muxed every frame: the writer, still to be finished, the
/// count of frames whose blur was capped, the audio fed into it, and
/// where the frames were decoded.
struct Attempt {
    writer: Mp4Writer,
    blur_capped: u64,
    feed: Option<Feed>,
    decode: Seen,
    busy: StageTimes,
}

/// Each stage's busy time this try, in nanoseconds, added to by its
/// thread as it goes.
#[derive(Debug, Default)]
struct Busy {
    decode: AtomicU64,
    render: AtomicU64,
    readback: AtomicU64,
    encode: AtomicU64,
    /// Every lens frame the decode stage got from a decoder, of which
    /// those still alive anywhere are the frames the export holds: each
    /// lens's current and next in the stage, the pairs in the channel,
    /// the render stage's memory of late pairs and the pair it renders.
    #[cfg(test)]
    frames: std::sync::Mutex<Vec<std::sync::Weak<VideoFrame>>>,
    /// The most of them alive at once.
    #[cfg(test)]
    alive: std::sync::atomic::AtomicUsize,
}

impl Busy {
    /// `f`, its time added to `stage`.
    fn time<T>(stage: &AtomicU64, f: impl FnOnce() -> T) -> T {
        let since = Instant::now();
        let t = f();
        Busy::add(stage, since.elapsed());
        t
    }

    fn add(stage: &AtomicU64, d: Duration) {
        let nanos = u64::try_from(d.as_nanos()).unwrap_or(u64::MAX);
        stage.fetch_add(nanos, Ordering::Relaxed);
    }

    /// `frame`, just decoded, counted among the frames the export holds
    /// alive.
    #[cfg(test)]
    fn track(&self, frame: &Arc<VideoFrame>) {
        let mut frames = self
            .frames
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        frames.retain(|w| w.strong_count() > 0);
        let new = Arc::downgrade(frame);
        if !frames.iter().any(|w| w.ptr_eq(&new)) {
            frames.push(new);
        }
        self.alive.fetch_max(frames.len(), Ordering::Relaxed);
    }

    /// The most lens frames alive at once so far.
    #[cfg(test)]
    fn peak(&self) -> usize {
        self.alive.load(Ordering::Relaxed)
    }

    /// The times so far, with no finish.
    fn times(&self) -> StageTimes {
        let get = |a: &AtomicU64| Duration::from_nanos(a.load(Ordering::Relaxed));
        StageTimes {
            decode: get(&self.decode),
            render: get(&self.render),
            readback: get(&self.readback),
            encode: get(&self.encode),
            finish: Duration::ZERO,
        }
    }
}

/// How a try failed.
enum Tried {
    /// The encoder failed to open, or on a frame within its first second,
    /// with D27's code for it: the next encoder may try (section 8.3).
    Early {
        error: ExportError,
        code: &'static str,
    },
    /// Anything else, which fails the export.
    Late(ExportError),
}

/// One try: the hardware encoder's device, the audio, the decode and
/// render threads, and the encode stage on this one.
fn once(o: Once<'_>) -> Result<Attempt, Tried> {
    let Once {
        job,
        setup,
        node,
        size,
        plan,
        looks,
        decoding,
        audio,
        token,
        shared,
        stop,
    } = o;
    let device = match setup.kind {
        EncoderKind::Software => None,
        EncoderKind::Vaapi => {
            let node_path = node.path.to_string_lossy();
            match HwDevice::open(HwKind::VaApi.ffmpeg_name(), Some(&node_path)) {
                Ok(d) => Some(Arc::new(d)),
                Err(e) => {
                    return Err(Tried::Early {
                        error: ExportError::NoEncoder(format!(
                            "{}: no VA-API device at {}: {e}",
                            setup.name,
                            node.path.display()
                        )),
                        code: "hw_unavailable",
                    });
                }
            }
        }
    };
    let mut feed = match audio {
        None => None,
        Some((
            a,
            AudioSources::One {
                path,
                turn,
                trim,
                origin,
            },
        )) => {
            let opened = Feed::open(
                path,
                a,
                turn.clone(),
                *trim,
                *origin,
                stop.shutdown_flag(),
                &token,
            );
            match opened {
                Err(_) if stop.is_shut_down() => return Err(Tried::Late(ExportError::Cancelled)),
                f => Some(f.map_err(Tried::Late)?),
            }
        }
        Some((a, AudioSources::Mix { parts, total })) => {
            Some(Feed::mix(a, parts.clone(), *total, stop.shutdown_flag()))
        }
    };
    let plan = Arc::new(plan.clone());
    let (held_tx, held_rx) = mpsc::sync_channel(DECODED_AHEAD);
    let (yuv_tx, yuv_rx) = mpsc::sync_channel(RENDERED_AHEAD);
    let busy = Arc::new(Busy::default());
    let pace = looks.pace.clone();
    let faults = DecodeFaults {
        lens_fails: job.fault.lens_fails,
        leak: job.fault.leak,
    };
    #[cfg(test)]
    let switches = switch::get();
    let decoding = spawn("export-decode", {
        let (plan, token, busy, pace) = (plan.clone(), token.clone(), busy.clone(), pace.clone());
        move || {
            #[cfg(test)]
            switch::set(switches);
            decode(
                decoding,
                &plan,
                held_tx,
                token,
                &busy,
                pace.as_deref(),
                faults,
            )
        }
    })
    .map_err(Tried::Late)?;
    let rendering = spawn("export-render", {
        let gpu = job.gpu.clone();
        let (plan, token, busy) = (plan.clone(), token.clone(), busy.clone());
        move || render(gpu, looks, &plan, held_rx, yuv_tx, token, &busy)
    })
    .map_err(Tried::Late)?;
    let encoded = encode(Encode {
        job,
        setup,
        device,
        size,
        plan: &plan,
        rx: yuv_rx,
        feed: feed.as_mut(),
        shared,
        stop,
        token: &token,
        busy: &busy,
        pace: pace.as_deref(),
    });
    let (decoded, seen) = decoding.join().unwrap_or_else(|p| {
        let e = ExportError::failed(Stage::Decode, None, panic_text(&*p));
        (Ended::Failed(e), Seen::default())
    });
    let rendered = join(rendering, Stage::Render);
    #[cfg(test)]
    switch::alive_peak(busy.peak());
    if stop.is_shut_down() {
        return Err(Tried::Late(ExportError::Cancelled));
    }
    match encoded {
        Err(Failed {
            error,
            encoder: Some(code),
            frames,
        }) if frames < u64::from(setup.keyint) => return Err(Tried::Early { error, code }),
        _ => {}
    }
    for ended in [decoded, rendered] {
        if let Ended::Failed(e) = ended {
            return Err(Tried::Late(e));
        }
    }
    let (writer, blur_capped) = encoded.map_err(|f| Tried::Late(f.error))?;
    if let Some(f) = &seen.fallback {
        shared.decode_fell_back(f.clone());
    }
    Ok(Attempt {
        writer,
        blur_capped,
        feed,
        decode: seen,
        busy: busy.times(),
    })
}

/// The encoder `kind` as `job` sets it up, at the draft's size and
/// speed for a draft.
fn setup(
    job: &ExportJob,
    preset: Preset,
    plan: &SequencePlan,
    kind: EncoderKind,
    ten_bit: bool,
) -> EncoderSetup {
    let s = &job.settings;
    let setup = EncoderSetup::of(kind, s.codec, s.quality, preset, plan.rate(), ten_bit);
    let setup = if job.draft {
        setup.draft(preset.size(), preset.draft_size())
    } else {
        setup
    };
    match job.vaapi_level {
        Some(level) => setup.with_vaapi_level(level),
        None => setup,
    }
}

/// What the finished file of `job` is, as its checks read it back.
pub(crate) fn expected(
    job: &ExportJob,
    preset: Preset,
    plan: &SequencePlan,
    audio: Option<&audio::Plan>,
) -> Expected {
    Expected {
        codec: job.settings.codec,
        size: if job.draft {
            preset.draft_size()
        } else {
            preset.size()
        },
        frames: plan.count(),
        duration: plan.duration(),
        rate: plan.rate(),
        sphere: matches!(job.project.the_sequence().output, Output::Equirect { .. }),
        audio: audio.map(|a| ExpectedAudio {
            codec: a.codec().to_owned(),
            rate: a.rate(),
            channels: a.channels(),
            ambix: a.ambix,
        }),
        color: None,
    }
}

/// The bytes an export needs free: the muxer's file and the finished
/// one are both on the disk until the first is removed (section 8.6,
/// amendment 2 item 28). Every encoder of a codec has the same rates,
/// at either depth.
pub(crate) fn needed(
    job: &ExportJob,
    preset: Preset,
    plan: &SequencePlan,
    kind: EncoderKind,
    audio: Option<&audio::Plan>,
) -> u64 {
    setup(job, preset, plan, kind, false)
        .estimate(audio.map_or(0, audio::Plan::bits), plan.duration())
        .saturating_mul(2)
}

/// The folder the export's files go in: the output's, through any links
/// to it, as the writer finds it; with `exact`, the one its path names.
fn folder(output: &Path, exact: bool) -> Result<PathBuf, ExportError> {
    let dest = if exact {
        output.to_path_buf()
    } else {
        follow_links(output).map_err(|e| {
            ExportError::failed(Stage::File, None, format!("{}: {e}", output.display()))
        })?
    };
    Ok(match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    })
}

/// Whether `folder`, with `free` bytes, has room for `needed`: a refusal
/// with both numbers when it hasn't, and a warning when its free space
/// can't be read (a filesystem without `statvfs`), since the write will
/// say so if it is full.
fn room(
    folder: &Path,
    needed: u64,
    free: std::io::Result<u64>,
) -> Result<Option<Warning>, ExportError> {
    match free {
        Ok(free) if free < needed => Err(ExportError::NoSpace {
            folder: folder.to_path_buf(),
            needed,
            free,
        }),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(ExportError::failed(
            Stage::File,
            None,
            format!("the output's folder {} doesn't exist", folder.display()),
        )),
        Err(e) => Ok(Some(Warning::new(
            codes::FREE_SPACE_UNKNOWN,
            format!("{}'s free space wasn't checked: {e}", folder.display()),
        ))),
    }
}

fn spawn<T: Send + 'static>(
    name: &str,
    f: impl FnOnce() -> T + Send + 'static,
) -> Result<JoinHandle<T>, ExportError> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(f)
        .map_err(|e| ExportError::Internal(format!("starting the export's {name} thread: {e}")))
}

/// How a stage's thread ended; a panic fails `stage`.
fn join(t: JoinHandle<Ended>, stage: Stage) -> Ended {
    t.join()
        .unwrap_or_else(|p| Ended::Failed(ExportError::failed(stage, None, panic_text(&*p))))
}

/// The export samples as the viewer does by default, so it looks as it
/// did in the window (D49): anisotropic where the GPU filters so.
fn filter(gpu: &Gpu) -> Filter {
    if gpu.caps.anisotropy {
        Filter::Anisotropic
    } else {
        Filter::Isotropic
    }
}

/// Where the stream's picture sits on the sphere, as playback and
/// `spherecut frame` place it, and what the export does about the
/// mapping that the project doesn't say.
fn placement(info: &VideoStreamInfo) -> (Placement, Vec<Warning>) {
    let m = &info.mapping;
    let mut warnings = Vec::new();
    let stereo = match m.stereo {
        StereoMode::Mono => Stereo::Mono,
        StereoMode::TopBottom => {
            warnings.push(Warning::new(
                codes::STEREO_LEFT_EYE,
                "stereo, top-bottom: exporting the left eye (the top half)",
            ));
            Stereo::TopBottom
        }
        StereoMode::LeftRight => {
            warnings.push(Warning::new(
                codes::STEREO_LEFT_EYE,
                "stereo, left-right: exporting the left eye (the left half)",
            ));
            Stereo::LeftRight
        }
        other => {
            warnings.push(Warning::new(
                codes::STEREO_UNKNOWN,
                format!("stereo layout {other:?} is unknown: exporting the whole picture, as mono"),
            ));
            Stereo::Mono
        }
    };
    let [u0, v0, u1, v1] = m.cover;
    if m.cover != [0.0, 0.0, 1.0, 1.0] {
        warnings.push(Warning::new(
            codes::CROP_APPLIED,
            "the picture covers part of the sphere: the rest is black",
        ));
    }
    if m.pose_present {
        warnings.push(Warning::new(
            codes::POSE_NOT_APPLIED,
            "the file's pose is not applied",
        ));
    }
    let placement = Placement {
        left: u0,
        top: v0,
        right: 1.0 - u1,
        bottom: 1.0 - v1,
        stereo,
    };
    (placement, warnings)
}

/// Where the decode stage's frames were decoded: the last frame's path,
/// and the first fallback to software (D3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seen {
    pub(crate) path: &'static str,
    pub(crate) fallback: Option<Fallback>,
}

impl Default for Seen {
    fn default() -> Seen {
        Seen {
            path: SOFTWARE,
            fallback: None,
        }
    }
}

/// [`DecodeReport::path`] for software.
const SOFTWARE: &str = "software";

impl Seen {
    /// `frame`, which lens `lens` decoded: the path is lens 0's, a
    /// camera's pair's or an equirect source's one stream's, and the
    /// fallback the first of either lens, its reason led by the lens's
    /// `label` where it has one ([`lens_reason`]).
    pub(crate) fn saw(&mut self, frame: &VideoFrame, lens: usize, label: Option<&str>) {
        let path = match &frame.decoded_on {
            DecodePath::Software { .. } => SOFTWARE,
            DecodePath::Hardware { kind } => kind.ffmpeg_name(),
            DecodePath::FellBack { from, reason } => {
                self.fallback.get_or_insert_with(|| Fallback {
                    from: from.ffmpeg_name(),
                    code: match reason {
                        FallbackReason::Refused(_) => "hw_unsupported",
                        FallbackReason::DeviceUnavailable(_) => "hw_unavailable",
                        FallbackReason::Failed { .. } => "hw_failed",
                    },
                    reason: match label {
                        Some(l) => lens_reason(l, &reason.to_string()),
                        None => reason.to_string(),
                    },
                });
                SOFTWARE
            }
        };
        if lens == 0 {
            self.path = path;
        }
    }
}

/// One stream the decode stage reads: an equirect source's one, or one
/// lens of a camera's pair, by its place in the source's tracks.
struct Lens {
    dec: Box<dyn VideoDecode>,
    /// The lens's label ([`lens_label`]); `None` for an equirect source,
    /// whose words name no lens.
    label: Option<String>,
    /// Its container's end, as its decoder opened (its
    /// `VideoStreamInfo::duration` then).
    end: Option<Time>,
}

/// Where the decode stage is in one lens.
struct Step {
    /// The frame shown at the last output time.
    cur: Arc<VideoFrame>,
    /// The frame after it, read ahead to find where `cur` ends.
    ahead: Option<Arc<VideoFrame>>,
    /// The decoder gave its end.
    ended: bool,
    /// The lens failed and is held at `cur` ([`switch::holds_on_failure`]'s
    /// control alone).
    held: bool,
}

/// The faults of the job's that the decode stage plants, none by
/// default.
#[derive(Debug, Clone, Copy, Default)]
struct DecodeFaults {
    /// [`ExportFault::lens_fails`](crate::ExportFault::lens_fails).
    lens_fails: Option<(usize, u64)>,
    /// [`ExportFault::leak`](crate::ExportFault::leak): the stage forgets
    /// its decoders as it ends.
    leak: bool,
}

/// How far past where the last clip of a media left its decoders a clip
/// of the same media may start, in seconds, for the decode stage to
/// decode on to it rather than seek (m5-plan 4): about what an exact
/// seek decodes from its keyframe anyway.
const DECODE_THROUGH_S: i64 = 2;

/// One media's decoders, where the decode stage left them.
struct Reading {
    media: MediaId,
    lenses: Vec<Lens>,
    steps: Vec<Step>,
    /// The clip time of the last frame held.
    last: Time,
}

impl Reading {
    /// Whether a clip of `media` whose first frame shows clip time
    /// `first` decodes on from here: at or after the last frame held and
    /// within [`DECODE_THROUGH_S`] of it.
    fn goes_on_to(&self, media: MediaId, first: Time) -> bool {
        self.media == media
            && first >= self.last
            && self
                .last
                .checked_add(Time::from_secs(DECODE_THROUGH_S))
                .is_ok_and(|limit| first <= limit)
    }
}

/// The decode stage, and where its frames were decoded: each segment
/// of the plan in turn, a gap as nothing to show, a clip from its
/// media's decoders, which stay open across a cut to a later part of the
/// same media and are opened again for anything else.
fn decode(
    mut decoding: Decoding,
    plan: &SequencePlan,
    tx: SyncSender<Held>,
    token: StopToken,
    busy: &Busy,
    pace: Option<&Pace>,
    faults: DecodeFaults,
) -> (Ended, Seen) {
    let mut seen = Seen::default();
    let backend = FfmpegBackend::on_node(decoding.node.clone());
    let cut = Cut {
        plan,
        tx: &tx,
        token: &token,
        busy,
        pace,
        lens_fails: faults.lens_fails,
        named: decoding.named,
    };
    let mut reading: Option<Reading> = None;
    // The decoders a cut replaced, kept only to be forgotten with the
    // rest (`DecodeFaults::leak`).
    let mut replaced: Vec<Vec<Lens>> = Vec::new();
    let mut ended = Ended::Done;
    for (i, seg) in plan.segments().iter().enumerate() {
        ended = match seg.shot {
            Shot::Gap => cut.gap(i, seg),
            Shot::Clip { clip, media, .. } => {
                let Ok(Some(first)) = plan.source_time(seg.first) else {
                    ended = cut.fail(
                        seg.first,
                        "the clip's first frame's time doesn't fit".into(),
                    );
                    break;
                };
                let kept = match reading.take() {
                    Some(r) if r.goes_on_to(media, first) => Some(r),
                    Some(r) => {
                        if faults.leak {
                            replaced.push(r.lenses);
                        }
                        None
                    }
                    None => None,
                };
                let opened = match kept {
                    Some(r) => Ok(r),
                    None => cut.open(&mut decoding, &backend, seg, clip, media, first, &mut seen),
                };
                match opened {
                    Ok(mut r) => {
                        let e = cut.frames(i, seg, clip, &mut r, &mut seen);
                        reading = Some(r);
                        e
                    }
                    Err(e) => e,
                }
            }
        };
        if !matches!(ended, Ended::Done) {
            break;
        }
    }
    if faults.leak {
        std::mem::forget(reading);
        std::mem::forget(replaced);
    }
    (ended, seen)
}

/// The viewer's decodes go first on the video engine: before lens
/// `lens`'s seek (`n` `None`) or a read for pair `n`, the stage stands
/// aside while the viewer plays, and before a read it yields too.
#[cfg_attr(
    not(test),
    expect(unused_variables, reason = "the tests' switches read the lens")
)]
fn pace_lens(pace: Option<&Pace>, token: &StopToken, lens: usize, n: Option<u64>) {
    #[cfg(test)]
    if switch::skips_pace(lens) {
        return;
    }
    let Some(p) = pace else {
        return;
    };
    p.stand_aside(|| token.is_stopped());
    #[cfg(test)]
    switch::paced(lens, n, switch::Call::StandAside);
    if n.is_some() {
        p.yield_to_viewer();
        #[cfg(test)]
        switch::paced(lens, n, switch::Call::Yield);
    }
}

/// What the decode stage reads for every segment.
struct Cut<'a> {
    plan: &'a SequencePlan,
    tx: &'a SyncSender<Held>,
    token: &'a StopToken,
    busy: &'a Busy,
    pace: Option<&'a Pace>,
    lens_fails: Option<(usize, u64)>,
    /// The stage's words name the clip.
    named: bool,
}

impl Cut<'_> {
    /// The export failing in its decode at output frame `n`.
    fn fail(&self, n: u64, message: String) -> Ended {
        Ended::Failed(ExportError::failed(
            Stage::Decode,
            self.plan.export_time(n).ok(),
            message,
        ))
    }

    /// `what` about `clip`, led by the clip's id where the words name it.
    fn of_clip(&self, clip: ClipId, what: String) -> String {
        if self.named {
            format!("clip {clip}: {what}")
        } else {
            what
        }
    }

    /// Gap segment `i`: each of its frames, with nothing to show.
    fn gap(&self, i: usize, seg: &Segment) -> Ended {
        for n in seg.first..seg.end() {
            if self.token.is_stopped() {
                return Ended::Stopped;
            }
            let held = Held {
                n,
                seg: i,
                frames: Frames::Gap,
            };
            if self.tx.send(held).is_err() {
                return Ended::Downstream;
            }
        }
        Ended::Done
    }

    /// `media`'s decoders for `clip`, whose segment `seg` shows clip time
    /// `first` first: the ones `run` opened, or new ones, each lens
    /// sought exactly to `first` (an exact seek decodes from the keyframe
    /// before: the viewer's, too).
    #[expect(clippy::too_many_arguments, reason = "the segment's own inputs")]
    fn open(
        &self,
        decoding: &mut Decoding,
        backend: &FfmpegBackend,
        seg: &Segment,
        clip: ClipId,
        media: MediaId,
        first: Time,
        seen: &mut Seen,
    ) -> Result<Reading, Ended> {
        let setup = decoding
            .media
            .iter()
            .find(|d| d.media == media)
            .ok_or_else(|| {
                Ended::Failed(ExportError::Internal(format!(
                    "media {media} wasn't set up"
                )))
            })?;
        let decs = match decoding.spare.take() {
            Some((m, decs)) if m == media => decs,
            _ => setup
                .open(backend, self.named.then_some(clip))
                .map_err(|e| match e {
                    ExportError::Cancelled => Ended::Stopped,
                    e => Ended::Failed(e),
                })?,
        };
        let mut lenses: Vec<Lens> = decs
            .into_iter()
            .enumerate()
            .map(|(k, dec)| Lens {
                dec,
                label: setup.labels.as_ref().map(|l| l[k].clone()),
                end: setup.ends.get(k).copied().flatten(),
            })
            .collect();
        let n = seg.first;
        let token = self.token;
        let mut steps: Vec<Step> = Vec::with_capacity(lenses.len());
        for (k, lens) in lenses.iter_mut().enumerate() {
            // Today's words for one stream; led by the lens's label for a
            // pair's, and by the clip for a sequence's.
            let said = |what: &str| {
                let what = match &lens.label {
                    Some(l) => format!("{l}: {what}"),
                    None => what.to_owned(),
                };
                self.of_clip(clip, what)
            };
            pace_lens(self.pace, token, k, None);
            let sought = Busy::time(&self.busy.decode, || {
                lens.dec.seek(first, SeekMode::Exact, token)
            });
            let cur = match sought {
                Ok(SeekOutcome::Stopped) => return Err(Ended::Stopped),
                Ok(SeekOutcome::Frame {
                    frame, exactness, ..
                }) => match exactness {
                    Exactness::Exact | Exactness::BeforeFirst => frame,
                    Exactness::AfterLast => {
                        return Err(
                            self.fail(n, said("the trim starts after the clip's last frame"))
                        );
                    }
                    Exactness::Truncated { .. } => {
                        return Err(
                            self.fail(n, said("the file is damaged before the trim's start"))
                        );
                    }
                    Exactness::KeyframeOnly => {
                        return Err(self.fail(n, said("an exact seek landed on a keyframe")));
                    }
                },
                Err(e) if token.is_stopped() => {
                    drop(e);
                    return Err(Ended::Stopped);
                }
                Err(e) => {
                    let why = cant(lens.label.as_deref(), first, e.to_string());
                    return Err(self.fail(n, self.of_clip(clip, why)));
                }
            };
            #[cfg(test)]
            self.busy.track(&cur);
            seen.saw(&cur, k, lens.label.as_deref());
            steps.push(Step {
                cur,
                ahead: None,
                ended: false,
                held: false,
            });
        }
        Ok(Reading {
            media,
            lenses,
            steps,
            last: first,
        })
    }

    /// Clip segment `i`, `seg`: the source frames shown at each of its
    /// output frames' times, each lens's the last with a presentation
    /// time at or before it (frame hold), in order: one stream's, or a
    /// camera's pair's two at one clip time (the zip), stepped lens 0
    /// then lens 1 on this one thread. A frame a lens's decoder can't give
    /// fails the export with its time, naming the lens, and for a
    /// sequence the clip.
    fn frames(
        &self,
        i: usize,
        seg: &Segment,
        clip: ClipId,
        r: &mut Reading,
        seen: &mut Seen,
    ) -> Ended {
        let token = self.token;
        let labels: Vec<Option<String>> = r.lenses.iter().map(|l| l.label.clone()).collect();
        // Today's words for one stream; led by the lens's label for a
        // pair's, and by the clip for a sequence's.
        let said = |k: usize, what: String| {
            let what = match &labels[k] {
                Some(l) => format!("{l}: {what}"),
                None => what,
            };
            self.of_clip(clip, what)
        };
        #[cfg(test)]
        let holds = switch::holds_on_failure();
        for n in seg.first..seg.end() {
            if token.is_stopped() {
                return Ended::Stopped;
            }
            let Ok(Some(t)) = self.plan.source_time(n) else {
                return self.fail(n, self.of_clip(clip, "the frame's time doesn't fit".into()));
            };
            for (k, (lens, step)) in r.lenses.iter_mut().zip(&mut r.steps).enumerate() {
                if step.held {
                    continue;
                }
                // A decoder that can't go on: `ExportFault::lens_fails`'s.
                let mut failed = (self.lens_fails == Some((k, n)))
                    .then(|| "an injected decoder failure (ExportFault::lens_fails)".to_owned());
                while failed.is_none() {
                    let next = match step.ahead.take() {
                        Some(f) => f,
                        None if step.ended => break,
                        None => {
                            pace_lens(self.pace, token, k, Some(n));
                            match Busy::time(&self.busy.decode, || lens.dec.next_frame(token)) {
                                Ok(NextFrame::Frame(f)) => {
                                    #[cfg(test)]
                                    self.busy.track(&f);
                                    seen.saw(&f, k, labels[k].as_deref());
                                    f
                                }
                                // The look-ahead past the lens's last
                                // frame: whether that frame lasts to `t`
                                // is the end check's.
                                Ok(NextFrame::End) => {
                                    step.ended = true;
                                    break;
                                }
                                Ok(NextFrame::Stopped) => return Ended::Stopped,
                                Err(_) if token.is_stopped() => return Ended::Stopped,
                                Err(e) => {
                                    failed = Some(e.to_string());
                                    break;
                                }
                            }
                        }
                    };
                    if next.time <= t {
                        step.cur = next;
                    } else {
                        step.ahead = Some(next);
                        break;
                    }
                }
                if let Some(why) = failed {
                    // The player's rule, a failed member held at its last
                    // frame, which the export never follows (amendment 6).
                    #[cfg(test)]
                    if holds {
                        step.held = true;
                        continue;
                    }
                    let why = cant(labels[k].as_deref(), t, why);
                    return self.fail(n, self.of_clip(clip, why));
                }
                if let Some(why) = damage(lens.dec.take_events()) {
                    if token.is_stopped() {
                        return Ended::Stopped;
                    }
                    return self.fail(n, said(k, why));
                }
                if step.cur.concealed {
                    return self.fail(
                        n,
                        said(
                            k,
                            "the source frame is damaged (the decoder concealed errors)".into(),
                        ),
                    );
                }
                if step.ended
                    && let Some(d) = step.cur.duration
                    && let Ok(last) = step.cur.time.checked_add(d)
                    && last <= t
                {
                    let why =
                        past_the_end(said(k, String::new()), last, lens.end, labels[k].is_some());
                    return self.fail(n, why);
                }
            }
            let frames = match r.steps.as_slice() {
                [one] => Frames::One(one.cur.clone()),
                [a, b] => {
                    let times = [a.cur.time, b.cur.time];
                    #[cfg(test)]
                    let zips = !(switch::skips_zip() || a.held || b.held);
                    #[cfg(not(test))]
                    let zips = true;
                    if zips && times[0] != times[1] {
                        return Ended::Failed(ExportError::LensesApart { n, times });
                    }
                    Frames::Pair([a.cur.clone(), b.cur.clone()])
                }
                other => {
                    return Ended::Failed(ExportError::Internal(format!(
                        "a decode stage of {} streams",
                        other.len()
                    )));
                }
            };
            r.last = t;
            if self.tx.send(Held { n, seg: i, frames }).is_err() {
                return Ended::Downstream;
            }
        }
        Ended::Done
    }
}

/// Why a lens's decoder can't go on at output time `t`: for a pair's
/// lens, led by its `label`, with the time; for one stream, `why` alone.
fn cant(label: Option<&str>, t: Time, why: String) -> String {
    match label {
        Some(l) => format!(
            "{l} can't decode the frame at {:.3} s: {why}",
            t.to_secs_f64()
        ),
        None => why,
    }
}

/// Why a lens has no frame at an output time past `last`, where its last
/// decoded frame ends, led by `lead` (its label and a colon, or nothing):
/// a pair's lens whose decoding ended before its container's `end` can't
/// decode on (M3 plan amendment 6), which both times say; else the
/// clip's last frame ends before this one.
fn past_the_end(lead: String, last: Time, end: Option<Time>, pair: bool) -> String {
    match end {
        Some(end) if pair && last < end => format!(
            "{lead}its decoding ended at {:.3} s, before its end at {:.3} s: it can't decode on",
            last.to_secs_f64(),
            end.to_secs_f64()
        ),
        _ => format!(
            "{lead}the clip's last frame ends at {:.3} s, before this frame",
            last.to_secs_f64()
        ),
    }
}

/// Media `media`'s caps, each patch PNG read at the path the project
/// holds (an agent's render gives its opened file's `/proc` path), or
/// `None` for a media with none. A patch that can't be drawn is
/// `Invalid`, naming the media by id, the pole and the path, in the
/// loader's words.
fn caps_of(media: &Media) -> Result<Option<Arc<CapsSpec>>, ExportError> {
    if media.caps.nadir.is_none() && media.caps.zenith.is_none() {
        return Ok(None);
    }
    CapsSpec::load(&media.caps, |_, path| path.to_owned())
        .map(|spec| Some(Arc::new(spec)))
        .map_err(|(pole, e)| {
            let path = match pole.of(&media.caps).map(|c| &c.mode) {
                Some(CapMode::Patch { path, .. }) => path.display().to_string(),
                _ => String::new(),
            };
            ExportError::Invalid(format!(
                "media {}'s {} patch {path} can't be drawn: {e}",
                media.id,
                pole.name()
            ))
        })
}

/// The first damage among a decoder's events, said.
fn damage(events: Vec<DecoderEvent>) -> Option<String> {
    events.into_iter().find_map(|e| match e {
        DecoderEvent::Damaged { reason, cause, .. } => {
            Some(format!("the file is damaged ({}): {reason}", cause.code()))
        }
        _ => None,
    })
}

/// The render stage: each held frame through its clip's views, into the
/// encoder's planes, and a gap's frames black.
fn render(
    gpu: Gpu,
    looks: Looks,
    plan: &SequencePlan,
    rx: Receiver<Held>,
    tx: SyncSender<Rendered>,
    token: StopToken,
    busy: &Busy,
) -> Ended {
    // The app's export shares its device with the window: its frames go
    // up as the player's do (`StillRenderer::with_upload_path`).
    let mut renderer = match &looks.pace {
        Some(_) => StillRenderer::with_upload_path(&gpu, UploadPath::StagingBelt),
        None => StillRenderer::new(&gpu),
    };
    let frame_s = plan.rate().frame_duration().to_secs_f64();
    let mut pass = 0;
    // The media whose caps the renderer holds: they change at a cut to
    // another media's clip, and only then.
    let mut holding: Option<MediaId> = None;
    // A camera's pair's last pairs, for `ExportFault::late` alone.
    let mut memory: VecDeque<(u64, [Arc<VideoFrame>; 2])> = VecDeque::new();
    for held in rx {
        if token.is_stopped() {
            return Ended::Stopped;
        }
        // While the app's viewer plays, nothing; while a drag runs, a
        // frame a UI pass, its work in small submissions one after
        // another (odin's M2 run).
        if let Some(p) = &looks.pace {
            p.stand_aside(|| token.is_stopped());
            p.wait(&mut pass);
            renderer.share(p.held());
        }
        let since = Instant::now();
        let failed = |e: String| {
            Ended::Failed(ExportError::failed(
                Stage::Render,
                plan.export_time(held.n).ok(),
                e,
            ))
        };
        let look = match (&held.frames, looks.shots.get(held.seg)) {
            (Frames::Gap, _) => None,
            (_, Some(Some(look))) => Some(look),
            (_, _) => {
                return Ended::Failed(ExportError::Internal(format!(
                    "frame {}'s segment {} has no clip",
                    held.n, held.seg
                )));
            }
        };
        let (rendered, capped) = match look {
            None => (
                YuvImage::black(looks.yuv, looks.size).map_err(|e| e.to_string()),
                false,
            ),
            Some(look) => {
                // The media's caps, drawn by both arms below: an
                // equirect's and a camera's pair's.
                if holding != Some(look.media) {
                    if let Err(e) = renderer.set_caps(&gpu, look.caps.as_deref()) {
                        return Ended::Failed(ExportError::failed(
                            Stage::Render,
                            None,
                            format!("the caps: {e}"),
                        ));
                    }
                    holding = Some(look.media);
                    memory.clear();
                }
                match render_one(
                    &gpu,
                    &mut renderer,
                    &looks,
                    look,
                    plan,
                    &held,
                    frame_s,
                    &mut memory,
                ) {
                    Ok((image, capped)) => (Ok(image), capped),
                    Err(RenderFailed::Said(e)) => (Err(e), false),
                    Err(RenderFailed::Ended(e)) => return e,
                }
            }
        };
        let image = match rendered {
            Ok(i) => i,
            Err(e) => return failed(e),
        };
        let readback = if look.is_some() {
            renderer.last_readback()
        } else {
            Duration::ZERO
        };
        Busy::add(&busy.render, since.elapsed().saturating_sub(readback));
        Busy::add(&busy.readback, readback);
        let rendered = Rendered {
            n: held.n,
            image,
            capped,
        };
        if tx.send(rendered).is_err() {
            return Ended::Downstream;
        }
    }
    Ended::Done
}

/// How one frame's render failed: the renderer's words, or the stage's
/// end.
enum RenderFailed {
    Said(String),
    Ended(Ended),
}

/// Held frame `held` of a clip rendered through `look`'s views at its
/// clip time, into the encoder's planes, and whether its blur was
/// capped.
#[expect(clippy::too_many_arguments, reason = "the stage's own state")]
fn render_one(
    gpu: &Gpu,
    renderer: &mut StillRenderer,
    looks: &Looks,
    look: &Look,
    plan: &SequencePlan,
    held: &Held,
    frame_s: f64,
    memory: &mut VecDeque<(u64, [Arc<VideoFrame>; 2])>,
) -> Result<(YuvImage, bool), RenderFailed> {
    let internal = |m: &str| RenderFailed::Ended(Ended::Failed(ExportError::Internal(m.into())));
    let out = plan.source_time(held.n).ok().flatten();
    let t = out.map_or(f64::NAN, Time::to_secs_f64);
    let views = frame_views_at(
        &look.anim,
        &look.targets,
        &look.output,
        looks.size,
        t,
        frame_s,
        look.blur,
    );
    // The pair's frames each lens shows, `ExportFault::late`'s among
    // them, before the views turn.
    let shown = match (&held.frames, &look.pair) {
        (Frames::Pair(pair), Some(p)) => Some(p.shown(held.n, pair, memory)),
        _ => None,
    };
    // `S` at the held frame's clip time, the pair's as its gains read it
    // (design 4.2): never the output frame's, and under a late lens still
    // the held pair's, since one `rot` turns both lenses.
    let held_at = match &held.frames {
        Frames::One(f) => f.time,
        Frames::Pair(p) => p[0].time,
        Frames::Gap => return Err(internal("a gap rendered through a clip's look")),
    };
    let shown_at = shown.as_ref().map_or(held_at, |s| s[0].time);
    let views = look.turned(views, held.n, held_at, shown_at, out.unwrap_or(held_at));
    let rendered = match (&held.frames, &look.pair) {
        (Frames::One(frame), _) => renderer.render_yuv(
            gpu,
            frame.as_ref(),
            &views.views,
            views.size,
            &look.opts,
            looks.yuv,
        ),
        (Frames::Pair(pair), Some(p)) => {
            let Some(shown) = &shown else {
                return Err(internal("a pair's frames with none shown"));
            };
            // The held pair's clip time, as the viewer reads them at the
            // shown frame's, never the output frame's.
            let at = if p.gains_at_output {
                out.unwrap_or(pair[0].time)
            } else {
                pair[0].time
            };
            let gains = p.fault_gains.unwrap_or_else(|| p.gains.at(at));
            let lenses = [0, 1].map(|k| LensFrame {
                frame: &*shown[k],
                from: PlaneSource::Bytes,
            });
            renderer.render_yuv(
                gpu,
                SourceFrames::Pair {
                    lenses,
                    rig: &p.rig,
                    gains,
                },
                &views.views,
                views.size,
                &look.opts,
                looks.yuv,
            )
        }
        (Frames::Pair(_), None) => {
            return Err(internal("a pair of frames with no rig to render them"));
        }
        (Frames::Gap, _) => return Err(internal("a gap rendered through a clip's look")),
    };
    rendered
        .map(|image| (image, views.capped))
        .map_err(|e| RenderFailed::Said(e.to_string()))
}

/// What the encode stage needs.
struct Encode<'a> {
    job: &'a ExportJob,
    setup: &'a EncoderSetup,
    /// The hardware encoder's device.
    device: Option<Arc<HwDevice>>,
    size: (u32, u32),
    plan: &'a SequencePlan,
    rx: Receiver<Rendered>,
    feed: Option<&'a mut Feed>,
    shared: &'a Shared,
    stop: &'a StopSource,
    /// This try's.
    token: &'a StopToken,
    busy: &'a Busy,
    /// The app's: each frame's encode stands aside while the viewer
    /// plays, and waits for its lead while a drag runs.
    pace: Option<&'a Pace>,
}

/// How the encode stage failed.
struct Failed {
    error: ExportError,
    /// When the encoder itself failed, D27's code for how: it didn't open
    /// (`hw_unavailable`, `hw_unsupported`), or failed on a frame
    /// (`hw_failed`).
    encoder: Option<&'static str>,
    /// Frames muxed before it failed.
    frames: u64,
}

impl From<ExportError> for Failed {
    fn from(error: ExportError) -> Failed {
        Failed {
            error,
            encoder: None,
            frames: 0,
        }
    }
}

/// The encode stage: every frame into the writer, in order, and after
/// each the audio up to its end. Returns the writer, all frames and
/// samples pushed, and the count of frames whose blur was capped.
fn encode(e: Encode<'_>) -> Result<(Mp4Writer, u64), Failed> {
    let Encode {
        job,
        setup,
        device,
        size: (width, height),
        plan,
        rx,
        mut feed,
        shared,
        stop,
        token,
        busy,
        pace,
    } = e;
    let settings = VideoSettings {
        encoder: setup.name.into(),
        width,
        height,
        rate: plan.rate(),
        layout: setup.layout,
        options: setup.options.clone(),
        color: setup.color,
        edit_start: 0,
        time_base: None,
        crop_left: 0,
        device,
    };
    let mux = MuxOptions {
        movie_timescale: Some(feed.as_deref().map_or(audio::RATE, Feed::rate)),
        negative_cts_offsets: true,
        exact: job.exact,
    };
    let track = feed.as_deref().map(Feed::track);
    let (created, log) = Busy::time(&busy.encode, || {
        capture_ffmpeg_log(|| Mp4Writer::create_with(&job.output, &settings, track, &mux))
    });
    let mut writer = created.map_err(|e| {
        let code = match &e {
            EncodeError::NoEncoder(_) => Some("hw_unavailable"),
            EncodeError::Ffmpeg { .. } | EncodeError::Device(_) => Some("hw_unsupported"),
            _ => None,
        };
        Failed {
            error: writer_error(&job.output, setup.name, e, &log),
            encoder: code,
            frames: 0,
        }
    })?;
    // The audio up to export time `upto`, or all of it; a stop is the
    // cancel.
    let mut audio_to = |writer: &mut Mp4Writer, upto: Option<Time>| -> Result<(), ExportError> {
        match feed.as_deref_mut().map(|f| f.feed(writer, upto, token)) {
            Some(Ok(false)) => Err(ExportError::Cancelled),
            Some(Err(e)) => Err(e),
            Some(Ok(true)) | None => Ok(()),
        }
    };
    let mut capped = 0;
    let mut next = 0;
    while next < plan.count() {
        if stop.is_shut_down() {
            return Err(ExportError::Cancelled.into());
        }
        let r = match rx.recv_timeout(POLL) {
            Ok(r) => r,
            Err(RecvTimeoutError::Timeout) => continue,
            // An earlier stage ended; `run` says why.
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if let Some(p) = pace {
            p.stand_aside(|| stop.is_shut_down());
            p.yield_to_viewer();
        }
        let at = plan.export_time(r.n).ok();
        if r.n != next {
            return Err(ExportError::failed(
                Stage::Encode,
                at,
                format!("frame {} arrived where frame {next} should", r.n),
            )
            .into());
        }
        let spans: Vec<(usize, usize)> = r
            .image
            .shape
            .planes
            .iter()
            .map(|p| (p.offset as usize, p.stride as usize))
            .collect();
        let planes = StridedPlanes {
            size: r.image.shape.size,
            data: &r.image.data,
            planes: &spans,
        };
        #[cfg(test)]
        if fault::take(next) {
            return Err(Failed {
                error: ExportError::failed(Stage::Encode, at, "an injected encoder failure"),
                encoder: Some("hw_failed"),
                frames: next,
            });
        }
        let since = Instant::now();
        let pushed = writer.push_video_strided(&planes);
        #[cfg(test)]
        let pushed = pushed.and_then(|()| fault::disk(next));
        pushed.map_err(|e| encoder_failed(e, at, next))?;
        capped += u64::from(r.capped);
        next += 1;
        let end = plan
            .export_time(next)
            .map_err(|e| ExportError::failed(Stage::Encode, at, e.to_string()))?;
        audio_to(&mut writer, Some(end))?;
        Busy::add(&busy.encode, since.elapsed());
        shared.muxed(next);
    }
    if next < plan.count() {
        // `run` reports the stage that ended early; this is only what is
        // left if none did.
        return Err(ExportError::failed(
            Stage::Encode,
            plan.export_time(next).ok(),
            "the frames stopped coming",
        )
        .into());
    }
    // What the encoder still holds (VA-API's GOP) fails here as a frame
    // would: within its first second, the next encoder may try.
    #[cfg(test)]
    if fault::take(next) {
        return Err(Failed {
            error: ExportError::failed(Stage::Encode, None, "an injected failure at the flush"),
            encoder: Some("hw_failed"),
            frames: next,
        });
    }
    let since = Instant::now();
    writer
        .flush_video()
        .map_err(|e| encoder_failed(e, None, next))?;
    Busy::add(&busy.encode, since.elapsed());
    audio_to(&mut writer, None)?;
    Ok((writer, capped))
}

/// The writer failing on the frame at `at`, or at the flush, after
/// `frames` frames: the encoder's failure unless it was the file's.
fn encoder_failed(e: EncodeError, at: Option<Time>, frames: u64) -> Failed {
    let fault = !matches!(
        e,
        EncodeError::Io { .. } | EncodeError::Write(_) | EncodeError::Invalid(_)
    );
    Failed {
        error: file_or(Stage::Encode, at, e),
        encoder: fault.then_some("hw_failed"),
        frames,
    }
}

/// The unit tests' failures: the encode stage on this thread fails at
/// frame `n`, once, as a hardware encoder might, or its file stops
/// taking writes there, as a full disk does.
#[cfg(test)]
mod fault {
    use std::cell::Cell;

    use spherecut_media::encode::EncodeError;

    thread_local! {
        static AT: Cell<Option<u64>> = const { Cell::new(None) };
        static FULL_AT: Cell<Option<u64>> = const { Cell::new(None) };
    }

    pub(super) fn at(n: Option<u64>) {
        AT.with(|a| a.set(n));
    }

    #[cfg(test)]
    thread_local! {
        static OPENED: Cell<u64> = const { Cell::new(0) };
    }

    /// A decoder opening on this thread, counted (the unit tests').
    #[cfg(test)]
    pub(super) fn opened() {
        OPENED.with(|o| o.set(o.get() + 1));
    }

    /// The decoders opened on this thread, counted.
    #[cfg(test)]
    pub(super) fn opened_count() -> u64 {
        OPENED.with(Cell::get)
    }

    pub(super) fn full_at(n: Option<u64>) {
        FULL_AT.with(|a| a.set(n));
    }

    /// The write of frame `n`: ENOSPC from then on.
    pub(super) fn disk(n: u64) -> Result<(), EncodeError> {
        match FULL_AT.with(Cell::get) {
            Some(at) if n >= at => Err(EncodeError::Write(std::io::Error::from_raw_os_error(28))),
            _ => Ok(()),
        }
    }

    /// Whether frame `n` fails now, which it does once.
    pub(super) fn take(n: u64) -> bool {
        AT.with(|a| {
            let hit = a.get() == Some(n);
            if hit {
                a.set(None);
            }
            hit
        })
    }
}

/// The unit tests' switches on the decode stage and on `run`'s plan, the
/// controls' test-only paths (none is set outside a test): each is this
/// thread's, and [`once`] hands the job's thread's to its decode thread.
#[cfg(test)]
mod switch {
    use std::cell::{Cell, RefCell};
    use std::sync::{Arc, Mutex};

    /// A pace call of the decode stage.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum Call {
        StandAside,
        Yield,
    }

    /// The decode stage's pace calls: by lens, the pair they came before
    /// (`None` for the lens's seek), and which.
    pub(super) type Paced = Arc<Mutex<Vec<(usize, Option<u64>, Call)>>>;

    #[derive(Debug, Clone, Default)]
    pub(super) struct Switches {
        /// `run` keeps the trim's plan for a camera's pair, its end not
        /// brought back to the pair's (`a_pair_export_ends_where_its_shorter_lens_ends`'s
        /// control).
        pub keeps_the_trim: bool,
        /// A lens that can't decode on is held at its last frame and the
        /// stage goes on, as the player ends a pair at a failed member's
        /// last frame (`a_lens_that_cant_decode_on_fails_the_export_naming_it`'s
        /// control): its zip and end checks are skipped.
        pub holds_on_failure: bool,
        /// The stage makes none of this lens's pace calls.
        pub skips_pace: Option<usize>,
        /// The zip without its time check.
        pub skips_zip: bool,
        /// Where the stage records its pace calls.
        pub paced: Option<Paced>,
        /// `run` chooses a camera's pair's decode as D39 chooses one
        /// stream's, never by K1's rule (`a_pair_export_ends_where_its_shorter_lens_ends`'s
        /// control).
        pub d39_for_pairs: bool,
    }

    thread_local! {
        static SWITCHES: RefCell<Switches> = RefCell::new(Switches::default());
        static ALIVE: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn get() -> Switches {
        SWITCHES.with(|s| s.borrow().clone())
    }

    pub(super) fn set(switches: Switches) {
        SWITCHES.with(|s| *s.borrow_mut() = switches);
    }

    /// `f` with the switches `switches`, all off again after it.
    pub(super) fn with<T>(switches: Switches, f: impl FnOnce() -> T) -> T {
        set(switches);
        let t = f();
        set(Switches::default());
        t
    }

    pub(super) fn keeps_the_trim() -> bool {
        SWITCHES.with(|s| s.borrow().keeps_the_trim)
    }

    pub(super) fn holds_on_failure() -> bool {
        SWITCHES.with(|s| s.borrow().holds_on_failure)
    }

    pub(super) fn skips_pace(lens: usize) -> bool {
        SWITCHES.with(|s| s.borrow().skips_pace == Some(lens))
    }

    pub(super) fn skips_zip() -> bool {
        SWITCHES.with(|s| s.borrow().skips_zip)
    }

    pub(super) fn d39_for_pairs() -> bool {
        SWITCHES.with(|s| s.borrow().d39_for_pairs)
    }

    pub(super) fn paced(lens: usize, n: Option<u64>, call: Call) {
        SWITCHES.with(|s| {
            if let Some(p) = &s.borrow().paced {
                p.lock().unwrap().push((lens, n, call));
            }
        });
    }

    /// The most lens frames the last try on this thread held alive at
    /// once ([`Busy::track`](super::Busy)).
    pub(super) fn alive_peak(peak: usize) {
        ALIVE.with(|a| a.set(peak));
    }

    pub(super) fn alive() -> usize {
        ALIVE.with(Cell::get)
    }
}

/// A writer that couldn't start: no encoder, or no file. `log` is what
/// FFmpeg said meanwhile, whose last line often says why an encoder
/// turned the job down ("Hardware does not support encoding at size").
fn writer_error(output: &Path, encoder: &str, e: EncodeError, log: &[String]) -> ExportError {
    match e {
        EncodeError::NoEncoder(name) => {
            ExportError::NoEncoder(format!("this FFmpeg has no {name}"))
        }
        EncodeError::Io { error, .. } => ExportError::failed(
            Stage::File,
            None,
            format!("creating a file beside {}: {error}", output.display()),
        ),
        e @ EncodeError::Write(_) => ExportError::failed(Stage::File, None, e.to_string()),
        e => {
            let why = log
                .last()
                .map(|l| format!(" ({})", l.trim()))
                .unwrap_or_default();
            ExportError::failed(Stage::Encode, None, format!("{encoder}: {e}{why}"))
        }
    }
}

/// `e` as a failure of `stage`, or of the file when it is the disk's.
fn file_or(stage: Stage, at: Option<Time>, e: EncodeError) -> ExportError {
    match e {
        EncodeError::Io { .. } | EncodeError::Write(_) => {
            ExportError::failed(Stage::File, at, e.to_string())
        }
        e => ExportError::failed(stage, at, e.to_string()),
    }
}

/// The synth camera files the crate's unit tests share: each written once
/// while a test holds it, and removed with its last holder, since a
/// library's tests have no target dir of their own to leave it in.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, PoisonError, Weak};

    use spherecut_core::project::{INITIAL_VIEW, Media, Project, Source};
    use spherecut_media::backend::{DecodeMode, FfmpegBackend, MediaBackend, VideoRequest};
    use spherecut_media::probe::ProbeReport;
    use spherecut_media::project::{camera_source, project_media};
    use spherecut_synth::insv::{InsvFault, InsvSpec, write_insv};

    /// A synth camera file, its probe report, and its media as a project
    /// takes it: the camera's dual-fisheye source, its video lens 0's
    /// stream.
    #[derive(Debug)]
    pub(crate) struct Camera {
        dir: PathBuf,
        path: PathBuf,
        report: ProbeReport,
        media: Media,
    }

    impl Drop for Camera {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.dir).ok();
        }
    }

    impl Camera {
        pub(crate) fn path(&self) -> &Path {
            &self.path
        }

        pub(crate) fn report(&self) -> &ProbeReport {
            &self.report
        }

        pub(crate) fn media(&self) -> Media {
            self.media.clone()
        }

        /// A new project of the media, its clip the file whole.
        pub(crate) fn project(&self) -> Project {
            Project::untitled(self.media(), INITIAL_VIEW).unwrap()
        }
    }

    /// `spec` written into a directory of its own, and read as a project
    /// reads a camera's file: probed, its source from `camera_source`,
    /// its media from lens 0's decoder.
    pub(crate) fn write(name: &str, spec: &InsvSpec) -> Camera {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "spherecut-export-{}-{name}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = write_insv(spec, &dir).unwrap().master;
        let backend = FfmpegBackend::new();
        let report = backend.probe(&path).unwrap();
        let source = camera_source(spherecut_media::Source::path(&path), &report)
            .unwrap()
            .expect("synth's camera file has a calibration");
        let request = VideoRequest {
            stream: Some(source.tracks[0] as usize),
            decode: DecodeMode::Software,
            ..VideoRequest::default()
        };
        let dec = backend.open_video(&path, &request).unwrap();
        let mut media =
            project_media(spherecut_media::Source::path(&path), &path, dec.info()).unwrap();
        media.source = Source::DualFisheye(Box::new(source));
        Camera {
            dir,
            path,
            report,
            media,
        }
    }

    /// The file in `slot` while a test holds it, else written by `make`.
    fn shared(slot: &Mutex<Weak<Camera>>, make: impl FnOnce() -> Camera) -> Arc<Camera> {
        let mut s = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(c) = s.upgrade() {
            return c;
        }
        let c = Arc::new(make());
        *s = Arc::downgrade(&c);
        c
    }

    /// `InsvSpec::small()`: two lenses of 384², 30 frames at 29.97, with
    /// lens 0's track's silent AAC.
    pub(crate) fn small() -> Arc<Camera> {
        static SMALL: Mutex<Weak<Camera>> = Mutex::new(Weak::new());
        shared(&SMALL, || write("small", &InsvSpec::small()))
    }

    /// [`small`] with lens 1's track a frame short
    /// (`InsvFault::LensOneFrameShort`): 30 frames and 29.
    pub(crate) fn short() -> Arc<Camera> {
        static SHORT: Mutex<Weak<Camera>> = Mutex::new(Weak::new());
        shared(&SHORT, || {
            write(
                "short",
                &InsvSpec {
                    fault: Some(InsvFault::LensOneFrameShort),
                    ..InsvSpec::small()
                },
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use spherecut_core::project::file::head_hash;
    use spherecut_core::project::{
        Aspect, AudioChoice, Caps, Edit, EncoderChoice, ExportSettings, Fingerprint, InitialView,
        Media, MediaId, MediaVideo, Orientation, Project, Quality, Range, Source, Stabilize,
    };
    use spherecut_core::time::{FrameRate, Rational};
    use spherecut_media::hw::NodeChoice;
    use spherecut_render::AdapterChoice;
    use spherecut_sphere::orient::Ypr;
    use spherecut_sphere::perspective::Projection;
    use spherecut_synth::media::{self as synth, Spec, VFR_TIMESCALE, vfr_ticks};

    use super::*;
    use crate::job::Decoder;
    use crate::plan::FramePlan;

    /// A test's own directory in the system's temp dir, removed when
    /// dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("spherecut-export-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    fn secs(num: i64, den: i64) -> Time {
        Time::seconds(Rational::new(num, den).unwrap())
    }

    fn open(path: &Path) -> Box<dyn VideoDecode> {
        let req = VideoRequest {
            decode: DecodeMode::Software,
            ..VideoRequest::default()
        };
        FfmpegBackend::new().open_video(path, &req).unwrap()
    }

    /// Every frame's time, in order.
    fn times(path: &Path) -> Vec<Time> {
        let mut dec = open(path);
        let stop = StopToken::never();
        let Ok(SeekOutcome::Frame { frame, .. }) = dec.seek(Time::ZERO, SeekMode::Exact, &stop)
        else {
            panic!("seeking to the start");
        };
        let mut out = vec![frame.time];
        while let NextFrame::Frame(f) = dec.next_frame(&stop).unwrap() {
            out.push(f.time);
        }
        out
    }

    /// What the decode stage sends for `trim` at `rate`: each output
    /// frame's number and the time of the source frame held for it.
    fn held(path: &Path, trim: Range, rate: FrameRate) -> Result<Vec<(u64, Time)>, ExportError> {
        let plan = SequencePlan::of_trim(trim, rate).unwrap();
        let (tx, rx) = mpsc::sync_channel(plan.count() as usize);
        let one = Lens {
            dec: open(path),
            label: None,
            end: None,
        };
        let (ended, seen) = decode(
            decoding_of(vec![one]),
            &plan,
            tx,
            StopToken::never(),
            &Busy::default(),
            None,
            DecodeFaults::default(),
        );
        assert_eq!(seen, Seen::default(), "decoded in software");
        let got = rx
            .try_iter()
            .map(|h| match h.frames {
                Frames::One(f) => (h.n, f.time),
                Frames::Pair(_) | Frames::Gap => panic!("one stream held a pair or a gap"),
            })
            .collect();
        match ended {
            Ended::Done => Ok(got),
            Ended::Failed(e) => Err(e),
            Ended::Stopped | Ended::Downstream => panic!("the decode stage stopped"),
        }
    }

    /// For each output frame of `trim` at `rate`, the last source time at
    /// or before its own.
    fn want(source: &[Time], trim: Range, rate: FrameRate) -> Vec<(u64, Time)> {
        let plan = FramePlan::new(trim, rate).unwrap();
        (0..plan.count())
            .map(|n| {
                let t = plan.source_time(n).unwrap();
                let shown = source.iter().rev().find(|&&s| s <= t).unwrap();
                (n, *shown)
            })
            .collect()
    }

    /// How many output frames show a source frame shown before, and how
    /// many source frames between the first and last shown are never.
    fn repeats_and_skips(got: &[(u64, Time)], source: &[Time]) -> (usize, usize) {
        let repeats = got.windows(2).filter(|w| w[0].1 == w[1].1).count();
        let (first, last) = (got[0].1, got[got.len() - 1].1);
        let skips = source
            .iter()
            .filter(|&&s| s >= first && s <= last && !got.iter().any(|g| g.1 == s))
            .count();
        (repeats, skips)
    }

    #[test]
    fn a_steady_source_is_held_and_skipped_to_the_frame_shown_at_each_time() {
        let dir = TempDir::new("hold-cfr");
        // 30 frames at 30 fps.
        let path = synth::write(&Spec::default(), &dir.0).unwrap();
        let source = times(&path);
        assert_eq!(source.len(), 30);
        // Whether frames repeat, and whether some are skipped.
        let trims = [
            // Mid-GOP, between frames 7 and 8, at 24 fps: skipped.
            (secs(1, 4), secs(9, 10), FrameRate::FPS_24, (false, true)),
            // From the start at 60: repeated.
            (
                Time::ZERO,
                Time::from_secs(1),
                FrameRate::FPS_60,
                (true, false),
            ),
            // At 29.97, which falls behind 30 by a frame in a thousand:
            // each once in under half a second.
            (
                secs(1, 10),
                secs(1, 2),
                FrameRate::FPS_29_97,
                (false, false),
            ),
        ];
        for (start, end, rate, shape) in trims {
            let trim = Range { start, end };
            let got = held(&path, trim, rate).unwrap();
            assert_eq!(got, want(&source, trim, rate), "{trim:?} at {rate:?}");
            let (r, s) = repeats_and_skips(&got, &source);
            assert_eq!((r > 0, s > 0), shape, "{trim:?} at {rate:?}");
        }
        // Each frame twice at 60.
        let trim = Range {
            start: Time::ZERO,
            end: Time::from_secs(1),
        };
        let got = held(&path, trim, FrameRate::FPS_60).unwrap();
        assert_eq!(got.len(), 60);
        for (n, t) in &got {
            assert_eq!(*t, source[(*n / 2) as usize]);
        }
    }

    #[test]
    fn a_variable_rate_source_is_held_to_the_last_frame_at_or_before_each_time() {
        let dir = TempDir::new("hold-vfr");
        let spec = Spec {
            name: "vfr".into(),
            vfr: true,
            ..Spec::default()
        };
        let path = synth::write(&spec, &dir.0).unwrap();
        let source = times(&path);
        assert_eq!(source.len(), 30);
        // The frames last 1/30 to 1/15 s, as written.
        for (i, w) in source.windows(2).enumerate() {
            let d = w[1].checked_sub(w[0]).unwrap();
            assert_eq!(d, secs(vfr_ticks(i as u32), VFR_TIMESCALE), "frame {i}");
        }
        let end = *source.last().unwrap();
        for (start, rate) in [
            (Time::ZERO, FrameRate::FPS_30),
            (secs(3, 10), FrameRate::FPS_29_97),
            (secs(1, 7), FrameRate::FPS_24),
        ] {
            let trim = Range { start, end };
            let got = held(&path, trim, rate).unwrap();
            assert_eq!(got, want(&source, trim, rate), "{trim:?} at {rate:?}");
            // Slower than 30 for most of it: frames repeat.
            let (repeats, _) = repeats_and_skips(&got, &source);
            assert!(repeats > 0, "{trim:?} at {rate:?}");
        }
    }

    #[test]
    fn a_trim_past_the_last_frame_fails_at_the_first_frame_with_nothing_to_show() {
        let dir = TempDir::new("hold-past");
        let path = synth::write(&Spec::default(), &dir.0).unwrap();
        // The clip ends at 1 s: output frame 15 of a trim from 0.5 s
        // would show 1 s.
        let trim = Range {
            start: secs(1, 2),
            end: secs(3, 2),
        };
        let e = held(&path, trim, FrameRate::FPS_30).unwrap_err();
        let ExportError::Failed { stage, at, message } = e else {
            panic!("{e:?}");
        };
        assert_eq!((stage, at), (Stage::Decode, Some(secs(1, 2))), "{message}");
        assert!(message.contains("last frame ends at 1.000 s"), "{message}");
        // To the clip's end exactly is all there.
        let trim = Range {
            start: secs(1, 2),
            end: Time::from_secs(1),
        };
        assert_eq!(held(&path, trim, FrameRate::FPS_30).unwrap().len(), 15);
    }

    /// A job exporting `frames` frames of a 2 s grid clip at 30 fps as
    /// flat 1:1 1080 H.264 at Small, software decode, into `dir`.
    fn job(dir: &Path, frames: i64) -> ExportJob {
        let path = synth::write(
            &Spec {
                name: "two-seconds".into(),
                frames: 60,
                ..Spec::default()
            },
            dir,
        )
        .unwrap();
        let dec = open(&path);
        let info = dec.info();
        let media = Media {
            id: MediaId::NEW,
            path: path.clone(),
            fingerprint: Fingerprint {
                bytes: std::fs::metadata(&path).unwrap().len(),
                head: head_hash(&path).unwrap(),
            },
            video: MediaVideo {
                stream: info.index as u32,
                width: info.size.0,
                height: info.size.1,
                rate: info.frame_rate().unwrap(),
                duration: info.duration.unwrap(),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        };
        let view = InitialView {
            orientation: Orientation::from_ypr(Ypr::from_degrees(0.0, 0.0, 0.0)).unwrap(),
            fov_deg: 90.0,
            projection: Projection::Rectilinear,
        };
        let mut p = Project::untitled(media, view).unwrap();
        let (sequence, clip) = (p.the_sequence().id, p.the_clip().id);
        p.apply(&[
            Edit::SetTrim {
                clip,
                start: Some(Time::ZERO),
                end: Some(secs(frames, 30)),
            },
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
                    codec: Codec::H264,
                    quality: Quality::Small,
                    encoder: EncoderChoice::Software,
                    audio: AudioChoice::None,
                    motion_blur: false,
                },
            },
        ])
        .unwrap();
        let gpu = Gpu::headless(&AdapterChoice::Cpu).unwrap();
        let mut job = ExportJob::new(p, dir.join("out.mp4"), gpu);
        job.decoder = Decoder::Software;
        job
    }

    /// `job` exported through `kinds`, on this thread, with frame
    /// `fail_at` failing in the first encoder.
    fn export_through(
        job: &ExportJob,
        kinds: Vec<EncoderKind>,
        fail_at: Option<u64>,
    ) -> (Result<Report, ExportError>, crate::job::Progress) {
        let sequence = job.project.the_sequence();
        let preset = Preset::of(&sequence.output).unwrap();
        let plan = SequencePlan::new(sequence, job.range, &|_| None).unwrap();
        let node = RenderNode {
            path: job.output.with_file_name("no-render-node"),
            chosen: NodeChoice::Default,
        };
        let encoders = Encoders {
            kinds,
            skipped: None,
            names: ("h264_vaapi", "libx264"),
        };
        let shared = Shared::new(plan.count(), "libx264", None);
        fault::at(fail_at);
        let r = run(
            job,
            preset,
            plan,
            &node,
            &encoders,
            &shared,
            &StopSource::new(),
        );
        fault::at(None);
        (r, shared.progress())
    }

    #[test]
    fn an_encoder_failing_in_its_first_second_hands_over_to_the_next() {
        let dir = TempDir::new("fallback-early");
        let job = job(&dir.0, 15);
        let two = vec![EncoderKind::Software, EncoderKind::Software];
        let (r, progress) = export_through(&job, two.clone(), Some(3));
        let r = r.unwrap();
        assert_eq!((r.frames, r.encoder), (15, "libx264"));
        let f = r.fallback.expect("the first encoder's failure is reported");
        assert_eq!((f.from, f.code), ("libx264", "hw_failed"));
        assert!(f.reason.contains("injected"), "{}", f.reason);
        // At the flush, after the last frame: a short file's VA-API
        // failure comes there.
        std::fs::remove_file(&job.output).unwrap();
        let r = export_through(&job, two.clone(), Some(15)).0.unwrap();
        assert_eq!((r.frames, r.encoder), (15, "libx264"));
        let f = r.fallback.expect("the flush's failure is reported");
        assert!(f.reason.contains("at the flush"), "{}", f.reason);
        assert_eq!(progress.frames_done, 15);
        assert_eq!(progress.fallback.map(|f| f.code), Some("hw_failed"));
        assert!(job.output.exists());
        // The decode was asked to be software, so nothing fell back there.
        assert_eq!(
            r.decode,
            DecodeReport {
                path: "software",
                fallback: None
            }
        );
        // Said in the report's own fields, as frame's decode is (D3).
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);

        // VA-API with no device, then software: auto's order.
        std::fs::remove_file(&job.output).unwrap();
        let auto = vec![EncoderKind::Vaapi, EncoderKind::Software];
        let r = export_through(&job, auto, None).0.unwrap();
        assert_eq!(r.encoder, "libx264");
        let f = r.fallback.unwrap();
        assert_eq!((f.from, f.code), ("h264_vaapi", "hw_unavailable"));
        assert!(f.reason.contains("no VA-API device"), "{}", f.reason);
    }

    #[test]
    fn the_report_says_where_the_time_went() {
        let dir = TempDir::new("stages");
        let job = job(&dir.0, 15);
        let r = export_through(&job, vec![EncoderKind::Software], None)
            .0
            .unwrap();
        let s = r.stages;
        for (stage, busy) in [
            ("decode", s.decode),
            ("render", s.render),
            ("readback", s.readback),
            ("encode", s.encode),
            ("finish", s.finish),
        ] {
            assert!(busy > Duration::ZERO, "{stage} took no time: {s:?}");
            // Each stage is one thread's, so none is busy for longer than
            // the export took.
            assert!(busy <= r.elapsed, "{stage}: {s:?} in {:?}", r.elapsed);
        }
        assert!(s.render + s.readback <= r.elapsed, "{s:?}");
    }

    #[test]
    fn va_api_alone_failing_is_the_hardware_s_error() {
        let dir = TempDir::new("fallback-vaapi");
        let job = job(&dir.0, 15);
        let e = export_through(&job, vec![EncoderKind::Vaapi], None)
            .0
            .unwrap_err();
        let ExportError::Hardware {
            encoder,
            code,
            message,
        } = e
        else {
            panic!("{e}");
        };
        assert_eq!((encoder, code), ("h264_vaapi", "hw_unavailable"));
        assert!(message.contains("no VA-API device"), "{message}");
        assert!(!job.output.exists());
    }

    #[test]
    fn with_no_encoder_left_or_after_its_first_second_a_failure_fails_the_export() {
        let dir = TempDir::new("fallback-none");
        // The only encoder.
        let job = job(&dir.0, 15);
        let (r, _) = export_through(&job, vec![EncoderKind::Software], Some(3));
        let e = r.unwrap_err();
        assert_eq!(e.stage(), Some(Stage::Encode), "{e}");
        assert!(!job.output.exists());
        // Frame 30 is past the first second at 30 fps, frames 0 to 29.
        let job = self::job(&dir.0, 36);
        let two = vec![EncoderKind::Software, EncoderKind::Software];
        let (r, _) = export_through(&job, two.clone(), Some(30));
        assert!(r.unwrap_err().to_string().contains("injected"));
        assert!(!job.output.exists());
        // Frame 29 is within it.
        let (r, _) = export_through(&job, two, Some(29));
        assert_eq!(r.unwrap().fallback.map(|f| f.code), Some("hw_failed"));
    }

    #[test]
    fn a_disk_that_fills_part_way_fails_the_file_and_leaves_nothing() {
        let dir = TempDir::new("full");
        let job = job(&dir.0, 15);
        // With an encoder to hand over to, which a full disk isn't
        // reason to.
        let two = vec![EncoderKind::Software, EncoderKind::Software];
        fault::full_at(Some(5));
        let (r, progress) = export_through(&job, two, None);
        fault::full_at(None);
        let e = r.unwrap_err();
        assert_eq!(
            (e.stage(), e.code()),
            (Some(Stage::File), "io_error"),
            "{e}"
        );
        assert!(e.to_string().contains("No space left on device"), "{e}");
        assert!(progress.fallback.is_none(), "{:?}", progress.fallback);
        assert!(!job.output.exists());
        let left: Vec<_> = std::fs::read_dir(&dir.0)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .filter(|n| n.to_str().is_some_and(spherecut_core::fs::is_temp_name))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    #[test]
    fn auto_decodes_in_software_with_the_reason_when_there_is_no_render_node() {
        let node = RenderNode {
            path: PathBuf::from("/nonexistent/renderD128"),
            chosen: NodeChoice::Default,
        };
        let (mode, skipped) = decode_mode(Decoder::Auto, &node);
        assert!(matches!(mode, DecodeMode::Software));
        let f = skipped.unwrap();
        assert_eq!((f.from, f.code), ("vaapi", "hw_unavailable"));
        assert!(f.reason.contains("/nonexistent/renderD128"), "{}", f.reason);
        assert!(matches!(
            decode_mode(Decoder::Software, &node),
            (DecodeMode::Software, None)
        ));
        // A node that is there is tried, going on in software.
        let dir = TempDir::new("node");
        let there = RenderNode {
            path: dir.0.clone(),
            chosen: NodeChoice::Given,
        };
        let (mode, skipped) = decode_mode(Decoder::Auto, &there);
        assert!(skipped.is_none());
        assert!(matches!(
            mode,
            DecodeMode::Hardware {
                kind: HwKind::VaApi,
                fallback: backend::Fallback::Software,
                ..
            }
        ));
    }

    #[test]
    fn room_refuses_with_both_numbers_and_warns_when_it_cant_tell() {
        let dir = Path::new("/media/card");
        assert_eq!(room(dir, 100, Ok(100)), Ok(None));
        let e = room(dir, 101, Ok(100)).unwrap_err();
        assert_eq!(
            e,
            ExportError::NoSpace {
                folder: dir.to_path_buf(),
                needed: 101,
                free: 100
            }
        );
        let e = room(dir, 1, Err(std::io::ErrorKind::NotFound.into())).unwrap_err();
        assert_eq!(e.stage(), Some(Stage::File));
        assert!(e.to_string().contains("doesn't exist"), "{e}");
        let unsupported = std::io::Error::from_raw_os_error(38);
        let w = room(dir, u64::MAX, Err(unsupported)).unwrap();
        assert!(w.is_some_and(
            |w| w.code == codes::FREE_SPACE_UNKNOWN && w.message.contains("wasn't checked")
        ));
        // The real call, on a folder that is there.
        let tmp = TempDir::new("room");
        assert!(free_space(&tmp.0).unwrap() > 0);
        assert_eq!(folder(&tmp.0.join("out.mp4"), false).unwrap(), tmp.0);
        assert_eq!(
            folder(Path::new("out.mp4"), false).unwrap(),
            PathBuf::from(".")
        );
        // A link at the output leads the files to its target's folder,
        // except when the path is to be taken as it is (a2-plan 5.3).
        let other = tmp.0.join("other");
        std::fs::create_dir(&other).unwrap();
        let link = tmp.0.join("link.mp4");
        std::os::unix::fs::symlink(other.join("out.mp4"), &link).unwrap();
        assert_eq!(folder(&link, false).unwrap(), other);
        assert_eq!(folder(&link, true).unwrap(), tmp.0);
    }

    /// The decode stage asks for the job's VA-API drain: none from
    /// `ExportJob::new`, as the CLI's and the agents' exports run, and
    /// whatever the window's export sets, its player's.
    ///
    /// Control: the request as built before the drain, which takes
    /// `VideoRequest`'s, carries no drain a job asks for.
    #[test]
    fn the_decode_asks_for_the_jobs_drain() {
        use spherecut_media::backend::VaapiDrain;
        use spherecut_testkit::control::must_fail;

        let dir = TempDir::new("drain");
        let mut job = job(&dir.0, 3);
        assert_eq!(job.vaapi_drain, VaapiDrain::Off);
        let stop = StopSource::new();
        let mut carries = |rule: fn(&ExportJob, u32, DecodeMode, &StopSource) -> VideoRequest| {
            [VaapiDrain::Download, VaapiDrain::Picture, VaapiDrain::Off]
                .into_iter()
                .all(|mode| {
                    job.vaapi_drain = mode;
                    let req = rule(&job, 1, DecodeMode::Software, &stop);
                    req.vaapi_drain == mode && req.stream == Some(1)
                })
        };
        assert!(carries(video_request));
        must_fail(
            "the request without the job's drain",
            carries(|_, stream, decode, stop| VideoRequest {
                stream: Some(stream as usize),
                decode,
                interrupt: stop.shutdown_flag(),
                ..VideoRequest::default()
            }),
        );
    }

    // A camera's pair (M3 plan section 12).

    /// The device every pair test renders on.
    fn gpu() -> Gpu {
        static GPU: std::sync::OnceLock<Gpu> = std::sync::OnceLock::new();
        GPU.get_or_init(|| Gpu::headless(&AdapterChoice::Cpu).unwrap())
            .clone()
    }

    /// `n` frames at `rate`.
    fn frames_of(rate: FrameRate, n: u64) -> Time {
        let n = Rational::new(i64::try_from(n).unwrap(), 1).unwrap();
        Time::seconds(rate.frame_duration().0.checked_mul(n).unwrap())
    }

    /// Stream `stream` of `path`, decoded in software.
    fn open_stream(path: &Path, stream: u32) -> Box<dyn VideoDecode> {
        let req = VideoRequest {
            stream: Some(stream as usize),
            decode: DecodeMode::Software,
            ..VideoRequest::default()
        };
        FfmpegBackend::new().open_video(path, &req).unwrap()
    }

    fn pair_of(media: &Media) -> &DualFisheye {
        match &media.source {
            Source::DualFisheye(d) => d,
            other => panic!("{other:?}"),
        }
    }

    /// `d`'s rig at its lenses' sides in `path`, as `run` builds it.
    fn rig_of(path: &Path, d: &DualFisheye) -> Rig {
        let sides = d.tracks.map(|t| open_stream(path, t).info().size.0);
        d.rig(sides).unwrap()
    }

    /// What a test's own decoder plants on the frames of the one it wraps.
    #[derive(Debug, Clone, Copy)]
    enum Plant {
        /// Each frame at or after `from` later by `by`.
        Moved { from: Time, by: Time },
        /// The frame at `at` concealed.
        Concealed { at: Time },
        /// A `Damaged` event once the frame at `at` is handed out.
        Damaged { at: Time },
    }

    #[derive(Debug)]
    struct Planted {
        inner: Box<dyn VideoDecode>,
        plant: Plant,
        damaged: bool,
        pending: bool,
    }

    /// `f`'s planes as a frame of its own at `time`, concealed or not,
    /// decoded where `f` was or on `on`.
    fn copy(
        f: &VideoFrame,
        time: Time,
        concealed: bool,
        on: Option<DecodePath>,
    ) -> Arc<VideoFrame> {
        use spherecut_core::video::VideoPlanes;
        let layout = f.layout_arc().clone();
        let (planes, strides): (Vec<Vec<u8>>, Vec<usize>) = (0..layout.planes.len())
            .map(|i| {
                let p = f.plane(i).unwrap();
                (p.bytes.to_vec(), p.stride)
            })
            .unzip();
        let size = VideoPlanes::size(f);
        let color = *f.color();
        let mut c = VideoFrame::owned(layout, size, planes, strides, color, (f.pts, time)).unwrap();
        c.duration = f.duration;
        c.key = f.key;
        c.concealed = concealed;
        c.decoded_on = on.unwrap_or_else(|| f.decoded_on.clone());
        Arc::new(c)
    }

    impl Planted {
        fn around(inner: Box<dyn VideoDecode>, plant: Plant) -> Box<dyn VideoDecode> {
            Box::new(Planted {
                inner,
                plant,
                damaged: false,
                pending: false,
            })
        }

        fn frame(&mut self, f: Arc<VideoFrame>) -> Arc<VideoFrame> {
            match self.plant {
                Plant::Moved { from, by } if f.time >= from => {
                    copy(&f, f.time.checked_add(by).unwrap(), f.concealed, None)
                }
                Plant::Concealed { at } if f.time == at => copy(&f, f.time, true, None),
                Plant::Damaged { at } if f.time == at && !self.damaged => {
                    self.damaged = true;
                    self.pending = true;
                    f
                }
                _ => f,
            }
        }
    }

    impl VideoDecode for Planted {
        fn info(&self) -> &VideoStreamInfo {
            self.inner.info()
        }

        fn decode_path(&self) -> &DecodePath {
            self.inner.decode_path()
        }

        fn seek(
            &mut self,
            at: Time,
            mode: SeekMode,
            stop: &StopToken,
        ) -> Result<SeekOutcome, spherecut_media::MediaError> {
            Ok(match self.inner.seek(at, mode, stop)? {
                SeekOutcome::Frame {
                    frame,
                    exactness,
                    cost,
                } => SeekOutcome::Frame {
                    frame: self.frame(frame),
                    exactness,
                    cost,
                },
                o => o,
            })
        }

        fn next_frame(
            &mut self,
            stop: &StopToken,
        ) -> Result<NextFrame, spherecut_media::MediaError> {
            Ok(match self.inner.next_frame(stop)? {
                NextFrame::Frame(f) => NextFrame::Frame(self.frame(f)),
                o => o,
            })
        }

        fn catch_up(&mut self, until: Option<Time>) {
            self.inner.catch_up(until);
        }

        fn take_events(&mut self) -> Vec<DecoderEvent> {
            let mut events = self.inner.take_events();
            if std::mem::take(&mut self.pending) {
                events.push(DecoderEvent::Damaged {
                    reason: "a test's planted damage".into(),
                    last_good_pts: None,
                    cause: spherecut_media::backend::DamageCause::Corrupt,
                });
            }
            events
        }

        fn stats(&self) -> spherecut_media::backend::DecodeStats {
            self.inner.stats()
        }
    }

    /// The decode stage's lenses for `cam`'s pair, as `once` makes them:
    /// lens 1's decoder wrapped by `plant` where there is one.
    fn pair_lenses(cam: &fixtures::Camera, plant: Option<Plant>) -> Vec<Lens> {
        let media = cam.media();
        let d = pair_of(&media);
        let rig = rig_of(cam.path(), d);
        (0..2)
            .map(|k| {
                let dec = open_stream(cam.path(), d.tracks[k]);
                let end = dec.info().duration;
                let dec = match plant {
                    Some(p) if k == 1 => Planted::around(dec, p),
                    _ => dec,
                };
                Lens {
                    dec,
                    label: Some(lens_label(block_of(&rig, k), k)),
                    end,
                }
            })
            .collect()
    }

    /// The plan of `project`'s clip at its rate.
    fn plan_of(project: &Project) -> SequencePlan {
        SequencePlan::of_trim(project.the_clip().source, project.the_sequence().rate).unwrap()
    }

    /// The decode stage's input for one clip of media 0 read through
    /// `lenses`, as `run` leaves it for its first segment.
    fn decoding_of(lenses: Vec<Lens>) -> Decoding {
        let labels = match lenses.as_slice() {
            [Lens { label: Some(a), .. }, Lens { label: Some(b), .. }] => {
                Some([a.clone(), b.clone()])
            }
            _ => None,
        };
        let ends = lenses.iter().map(|l| l.end).collect();
        let decs = lenses.into_iter().map(|l| l.dec).collect();
        Decoding {
            media: vec![DecodeSetup {
                media: MediaId(0),
                path: PathBuf::new(),
                requests: Vec::new(),
                labels,
                ends,
            }],
            spare: Some((MediaId(0), decs)),
            node: RenderNode {
                path: PathBuf::from("no-render-node"),
                chosen: NodeChoice::Default,
            },
            named: false,
        }
    }

    /// The decode stage over `lenses` and `plan`, on this thread: how it
    /// ended and what it sent.
    fn stage(
        lenses: Vec<Lens>,
        plan: &SequencePlan,
        pace: Option<&Pace>,
    ) -> (Result<(), ExportError>, Vec<Held>) {
        let (tx, rx) = mpsc::sync_channel(plan.count() as usize + 1);
        let (ended, _) = decode(
            decoding_of(lenses),
            plan,
            tx,
            StopToken::never(),
            &Busy::default(),
            pace,
            DecodeFaults::default(),
        );
        let ended = match ended {
            Ended::Done => Ok(()),
            Ended::Failed(e) => Err(e),
            Ended::Stopped | Ended::Downstream => panic!("the decode stage stopped"),
        };
        (ended, rx.try_iter().collect())
    }

    /// Every frame's time in `stream` of `path`, in order.
    fn stream_times(path: &Path, stream: u32) -> Vec<Time> {
        let mut dec = open_stream(path, stream);
        let stop = StopToken::never();
        let Ok(SeekOutcome::Frame { frame, .. }) = dec.seek(Time::ZERO, SeekMode::Exact, &stop)
        else {
            panic!("seeking to the start");
        };
        let mut out = vec![frame.time];
        while let NextFrame::Frame(f) = dec.next_frame(&stop).unwrap() {
            out.push(f.time);
        }
        out
    }

    /// A job exporting `project` whole as flat 1:1 1080 H.264 at Small
    /// through libx264 at the draft's size, its audio `audio`, into
    /// `dir`, choosing its decode on built checks of none, which choose
    /// software with the reason: doctor's decode checks run in one test.
    fn pair_job(mut project: Project, dir: &Path, audio: AudioChoice) -> ExportJob {
        let sequence = project.the_sequence().id;
        project
            .apply(&[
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
                        codec: Codec::H264,
                        quality: Quality::Small,
                        encoder: EncoderChoice::Software,
                        audio,
                        motion_blur: false,
                    },
                },
            ])
            .unwrap();
        let mut job = ExportJob::new(project, dir.join("out.mp4"), gpu());
        job.draft = true;
        job.decode_checks = Some(Arc::from(Vec::<Check>::new()));
        job
    }

    /// A check of doctor's: `format` on `path` with `result`.
    fn built(format: &str, path: &str, result: CheckResult) -> Check {
        Check {
            format: format.into(),
            path: path.into(),
            codec: String::new(),
            result,
            reason: (result != CheckResult::Works).then(|| format!("{path} said no to {format}")),
            fault: None,
            ffmpeg_log: Vec::new(),
        }
    }

    /// A render node whose path exists, a file in `dir`, so that the
    /// chooser reaches its VA-API side.
    fn node_in(dir: &Path) -> RenderNode {
        let path = dir.join("renderD128");
        std::fs::write(&path, b"").unwrap();
        RenderNode {
            path,
            chosen: NodeChoice::Given,
        }
    }

    fn is_vulkan(mode: &DecodeMode) -> bool {
        matches!(
            mode,
            DecodeMode::Hardware {
                kind: HwKind::Vulkan,
                device: None,
                fallback: backend::Fallback::Software,
            }
        )
    }

    fn is_vaapi(mode: &DecodeMode) -> bool {
        matches!(
            mode,
            DecodeMode::Hardware {
                kind: HwKind::VaApi,
                device: None,
                fallback: backend::Fallback::Software,
            }
        )
    }

    /// The checks a flat export with audio passes, in order: an equirect
    /// source's list, as `tests/mp4.rs`'s flat export gives it.
    const FLAT_CHECKS: [&str; 12] = [
        "probe",
        "layout",
        "codec",
        "size",
        "frames",
        "duration",
        "rate",
        "color",
        "spherical",
        "audio",
        "ffmpeg_sphere",
        "ffmpeg_log",
    ];

    /// Whether each lens stood aside before its seek, and stood aside then
    /// yielded before its reads for each of `count` pairs.
    fn paced_each(calls: &[(usize, Option<u64>, switch::Call)], count: u64) -> bool {
        use switch::Call::{StandAside, Yield};
        (0..2).all(|k| {
            let mine: Vec<_> = calls
                .iter()
                .filter(|c| c.0 == k)
                .map(|c| (c.1, c.2))
                .collect();
            mine.first() == Some(&(None, StandAside))
                && (0..count).all(|n| {
                    let at: Vec<_> = mine
                        .iter()
                        .filter(|c| c.0 == Some(n))
                        .map(|c| c.1)
                        .collect();
                    at.starts_with(&[StandAside, Yield])
                })
        })
    }

    /// A pair whose lenses hold one clip time goes through the decode
    /// stage pair by pair, both lenses standing aside before their seeks
    /// and standing aside and yielding before their reads; lens 1 moved
    /// by a frame from frame 3 fails the stage with `LensesApart` at pair
    /// 3, the two frames' own times.
    ///
    /// Controls: the zip without its time check passes the moved pair on;
    /// and the stage with lens 1's pace calls skipped fails the pace check.
    #[test]
    fn a_pairs_lenses_are_zipped_at_one_time_or_the_export_fails_lenses_apart() {
        use spherecut_testkit::control::must_fail;

        let cam = fixtures::small();
        let plan = plan_of(&cam.project());
        let paced: switch::Paced = Arc::default();
        let pace = Pace::default();
        let switches = switch::Switches {
            paced: Some(paced.clone()),
            ..switch::Switches::default()
        };
        let (ended, sent) = switch::with(switches, || {
            stage(pair_lenses(&cam, None), &plan, Some(&pace))
        });
        ended.unwrap();
        assert_eq!(sent.len() as u64, plan.count());
        for h in &sent {
            let Frames::Pair([a, b]) = &h.frames else {
                panic!("pair {} held one frame", h.n);
            };
            assert_eq!(a.time, b.time, "pair {}", h.n);
        }
        let calls = paced.lock().unwrap().clone();
        assert!(paced_each(&calls, plan.count()), "{calls:?}");

        let source = stream_times(cam.path(), pair_of(&cam.media()).tracks[1]);
        let moved = Plant::Moved {
            from: source[3],
            by: source[1],
        };
        let apart = |r: &Result<(), ExportError>| match r {
            Err(e @ ExportError::LensesApart { n, times }) => {
                *n == 3 && *times == [source[3], source[2]] && e.code() == "lenses_apart"
            }
            _ => false,
        };
        let (ended, _) = stage(pair_lenses(&cam, Some(moved)), &plan, None);
        assert!(apart(&ended), "{ended:?}");

        let skipping = switch::Switches {
            skips_zip: true,
            ..switch::Switches::default()
        };
        let (unzipped, sent) = switch::with(skipping, || {
            stage(pair_lenses(&cam, Some(moved)), &plan, None)
        });
        assert_eq!(sent.len() as u64, plan.count(), "{unzipped:?}");
        must_fail("the zip without its time check", apart(&unzipped));

        let paced: switch::Paced = Arc::default();
        let skipping = switch::Switches {
            paced: Some(paced.clone()),
            skips_pace: Some(1),
            ..switch::Switches::default()
        };
        switch::with(skipping, || {
            stage(pair_lenses(&cam, None), &plan, Some(&pace))
        })
        .0
        .unwrap();
        let calls = paced.lock().unwrap().clone();
        must_fail(
            "lens 1's pace calls skipped",
            paced_each(&calls, plan.count()),
        );
    }

    /// `InsvFault::LensOneFrameShort`'s pair, 30 frames and 29, exports 29
    /// frames, every check passing, with the viewer's words for the short
    /// lens and audio of 29 frames; and the same through two encoders, the
    /// first failing at frame 3, both lenses carried or opened again
    /// together, whose report says it decoded as K1's rule chose on the
    /// job's checks, none: in software, from Vulkan Video, as
    /// `pair_decode` says (the M3.11 review's R9). Its first export runs
    /// doctor's decode checks (the job carries none), the one test of the
    /// suite that does, and prints where it decoded, which is this
    /// machine's.
    ///
    /// Controls: the trim's length at the rate, as `Feed::total` gave it
    /// before the pair's end, fails the samples check; the trim's plan
    /// kept fails at the end check; one encoder with the same fault
    /// doesn't finish; and the export with D39's `Auto` for the pair
    /// (`switch::Switches::d39_for_pairs`), given to the decode report's
    /// check, decoded in software from VA-API.
    #[test]
    fn a_pair_export_ends_where_its_shorter_lens_ends() {
        use spherecut_testkit::control::must_fail;

        let cam = fixtures::short();
        let dir = TempDir::new("pair-short");
        let media = cam.media();
        let d = pair_of(&media);
        let mut job = pair_job(cam.project(), &dir.0, AudioChoice::Copy);
        job.decoder = Decoder::Auto;
        job.decode_checks = None;
        let rate = job.project.the_sequence().rate;
        let frames29 = FramePlan::new(
            Range {
                start: Time::ZERO,
                end: stream_times(cam.path(), d.tracks[1])
                    .last()
                    .unwrap()
                    .checked_add(rate.frame_duration())
                    .unwrap(),
            },
            rate,
        )
        .unwrap();
        assert_eq!(frames29.count(), 29);
        let (r, progress) = export_through(&job, vec![EncoderKind::Software], None);
        let r = r.unwrap();
        eprintln!(
            "lens frames alive at once, at the peak: {}; decode {:?}",
            switch::alive(),
            r.decode
        );
        // What the export's doctor run read, and its time on this box.
        let since = Instant::now();
        let checks = doctor::decode_checks(&job.output.with_file_name("no-render-node"));
        eprintln!("decode_checks took {:.3} s", since.elapsed().as_secs_f64());
        for c in &checks {
            eprintln!(
                "  {} on {}: {:?} {:?}",
                c.format, c.path, c.result, c.reason
            );
        }
        assert_eq!((r.frames, r.duration), (29, frames29.duration()));
        assert_eq!(progress.frames_total, 29);
        let names: Vec<_> = r.checks.iter().map(|c| c.name).collect();
        assert_eq!(names, FLAT_CHECKS);
        let found = |name| {
            r.checks
                .iter()
                .find(|c| c.name == name)
                .unwrap()
                .found
                .clone()
        };
        assert_eq!(found("frames"), "29 frames");
        // The block the source's rig reads from track 1, under the
        // stored binding, as the window's lens_name finds it.
        let rig = rig_of(cam.path(), d);
        let block = rig.lenses.iter().position(|l| l.track == 1).unwrap();
        let short: Vec<_> = r
            .warnings
            .iter()
            .filter(|w| w.code == codes::LENS_SHORT)
            .collect();
        assert_eq!(short.len(), 1, "{:?}", r.warnings);
        assert_eq!(
            short[0].message,
            lens_short_words(&lens_label(Some(block), 1), 1)
        );
        eprintln!("{}", short[0].message);
        let audio = r.audio.clone().unwrap();
        let at_rate = |t: Time| t.to_secs_f64() * f64::from(audio.rate);
        let samples_of = |want: f64| (audio.samples as f64 - want).abs() <= 1.0;
        assert!(
            samples_of(at_rate(frames29.duration())),
            "{} samples",
            audio.samples
        );
        let trim = job.project.the_clip().source;
        must_fail(
            "the trim's length at the rate",
            samples_of(at_rate(trim.end.checked_sub(trim.start).unwrap())),
        );

        // The trim's plan kept: 30 frames, the last past lens 1's end.
        std::fs::remove_file(&job.output).unwrap();
        let keeping = switch::Switches {
            keeps_the_trim: true,
            ..switch::Switches::default()
        };
        let kept = switch::with(keeping, || {
            export_through(&job, vec![EncoderKind::Software], None).0
        });
        let e = kept.unwrap_err();
        assert_eq!(e.stage(), Some(Stage::Decode), "{e}");
        assert!(
            e.to_string().contains("the clip's last frame ends at"),
            "{e}"
        );
        assert!(!job.output.exists());

        // Two encoders, the first failing at frame 3: both lenses carried
        // to the second try, the end with them. The job carries doctor's
        // checks, none, so `Auto` chooses by K1's rule (amendment 4):
        // software, saying why it left Vulkan Video, which the report
        // carries (the M3.11 review's R9).
        job.decode_checks = Some(Arc::from(Vec::<Check>::new()));
        let node = RenderNode {
            path: job.output.with_file_name("no-render-node"),
            chosen: NodeChoice::Default,
        };
        let k1 = DecodeReport {
            path: SOFTWARE,
            fallback: pair_decode(
                Decoder::Auto,
                stream_format(cam.report(), d.tracks[0]),
                &[],
                &node,
            )
            .1,
        };
        assert_eq!(k1.fallback.as_ref().map(|f| f.from), Some("vulkan"));
        let decoded_by_k1 = |r: &Result<Report, ExportError>| match r {
            Ok(r) if r.decode == k1 => Ok(()),
            Ok(r) => Err(format!("decoded {:?}, not {k1:?}", r.decode)),
            Err(e) => Err(e.to_string()),
        };
        let two = vec![EncoderKind::Software, EncoderKind::Software];
        let finishes = |r: &Result<Report, ExportError>| {
            r.as_ref().is_ok_and(|r| {
                r.frames == 29
                    && r.fallback.as_ref().is_some_and(|f| f.code == "hw_failed")
                    && r.warnings
                        .iter()
                        .filter(|w| w.code == codes::LENS_SHORT)
                        .count()
                        == 1
            })
        };
        let r = export_through(&job, two, Some(3)).0;
        assert!(finishes(&r), "{r:?}");
        decoded_by_k1(&r).unwrap();
        std::fs::remove_file(&job.output).unwrap();
        let one = export_through(&job, vec![EncoderKind::Software], Some(3)).0;
        must_fail("one encoder with the same fault", finishes(&one));
        // D39's `Auto` for the pair: software too, but from VA-API.
        let d39 = switch::Switches {
            d39_for_pairs: true,
            ..switch::Switches::default()
        };
        let by_d39 = switch::with(d39, || {
            export_through(&job, vec![EncoderKind::Software], None).0
        });
        assert!(by_d39.is_ok(), "{by_d39:?}");
        let why = must_fail("D39's Auto for a pair", decoded_by_k1(&by_d39));
        eprintln!("D39's Auto for a pair: {why}");
    }

    /// A pair's end is the earlier of its lenses' ends, never their frame
    /// counts; LensShort's rule says the shorter lens and by how much only
    /// when both counts are known.
    ///
    /// Controls: an end from the smaller frame count; a rule that reads an
    /// unknown count as 0.
    #[test]
    fn the_pairs_end_is_its_lenses_ends_not_their_frame_counts() {
        use spherecut_testkit::control::must_fail;

        let cam = fixtures::small();
        let info = open_stream(cam.path(), 0).info().clone();
        let rate = info.frame_rate().unwrap();
        let lens = |frames: u64, count: u64| VideoStreamInfo {
            duration: Some(frames_of(rate, frames)),
            frame_count: Some(count),
            ..info.clone()
        };
        // Lens 0 ends at 20 frames but counts 40; lens 1 ends at 25 and
        // counts 10.
        let (a, b) = (lens(20, 40), lens(25, 10));
        let pair_end = |infos| plan::pair_end(infos).map(|(_, end)| end);
        let ends_at_20 = |end: Option<Time>| end == a.duration;
        assert!(ends_at_20(pair_end([&a, &b])));
        assert!(ends_at_20(pair_end([&b, &a])));
        // With the place of the lens that ends it.
        assert_eq!(plan::pair_end([&b, &a]), Some((1, a.duration.unwrap())));
        let by_count = |infos: [&VideoStreamInfo; 2]| {
            infos
                .iter()
                .filter_map(|i| i.frame_count)
                .min()
                .map(|n| frames_of(rate, n))
        };
        must_fail(
            "an end from the frame counts",
            ends_at_20(by_count([&a, &b])),
        );
        // No end known: none.
        let none = VideoStreamInfo {
            duration: None,
            ..a.clone()
        };
        assert_eq!(pair_end([&none, &none]), None);
        assert_eq!(pair_end([&none, &b]), b.duration);

        assert_eq!(lens_short([Some(30), Some(29)]), Some((1, 1)));
        assert_eq!(lens_short([Some(28), Some(30)]), Some((0, 2)));
        let only_when_known = |rule: &dyn Fn([Option<u64>; 2]) -> Option<(usize, u64)>| {
            [
                [Some(30), None],
                [None, Some(29)],
                [None, None],
                [Some(30), Some(30)],
            ]
            .into_iter()
            .all(|counts| rule(counts).is_none())
        };
        assert!(only_when_known(&lens_short));
        must_fail(
            "an unknown count read as 0",
            only_when_known(&|[a, b]| lens_short([Some(a.unwrap_or(0)), Some(b.unwrap_or(0))])),
        );
    }

    /// A camera's pair that ends at or before the trim's start is refused
    /// naming the lens that ends it, its end and the trim's start (the
    /// M3.11 review's R27); one that ends inside the trim ends the frames
    /// there, and one that ends after it keeps them. In a sequence the
    /// refusal names the clip, and a clip's later part past the pair's end
    /// shows what is under it.
    ///
    /// Control: the words before R27, the trim's end brought back to the
    /// pair's and refused by the plan, which name no lens and give the
    /// pair's end as the trim's.
    #[test]
    fn a_pair_that_ends_before_the_trims_start_is_refused_naming_its_lens() {
        use spherecut_core::project::{Track, TrackId, TrackKind as Kind};
        use spherecut_testkit::control::must_fail;

        let rate = FrameRate::FPS_30;
        let trim = Range {
            start: secs(1, 2),
            end: secs(2, 1),
        };
        let template = Project::untitled(
            Media {
                id: MediaId::NEW,
                path: "/clips/pair.mp4".into(),
                fingerprint: Fingerprint {
                    bytes: 1,
                    head: "0000000000000000".into(),
                },
                video: MediaVideo {
                    stream: 0,
                    width: 1024,
                    height: 512,
                    rate,
                    duration: Time::from_secs(10),
                },
                source: Source::default(),
                caps: Caps::default(),
                stabilize: Stabilize::default(),
            },
            spherecut_core::project::INITIAL_VIEW,
        )
        .unwrap();
        let clip = |id: u64, media: u64, source: Range, at: Time| Clip {
            id: ClipId(id),
            media: MediaId(media),
            source,
            at,
            ..template.the_clip().clone()
        };
        let sequence = |tracks: Vec<Vec<Clip>>| Sequence {
            tracks: tracks
                .into_iter()
                .enumerate()
                .map(|(k, clips)| Track {
                    id: TrackId(10 + k as u64),
                    kind: Kind::Video,
                    name: String::new(),
                    muted: false,
                    locked: false,
                    clips,
                })
                .collect(),
            rate,
            ..template.the_sequence().clone()
        };
        let one = sequence(vec![vec![clip(2, 1, trim, Time::ZERO)]]);
        let plan = SequencePlan::new(&one, None, &|_| None).unwrap();
        let labels = [0, 1].map(|place| lens_label(Some(place), place));
        let ended = |seq: &Sequence, single: bool, end: (usize, Time)| {
            let plan = SequencePlan::new(seq, None, &|_| None).unwrap();
            pair_ended(seq, plan, false, single, &|m| {
                (m == MediaId(1)).then(|| (end.0, end.1, labels.clone()))
            })
        };
        let names_it = |r: Result<SequencePlan, ExportError>| match r {
            Err(ExportError::Invalid(m))
                if m == "the camera's pair ends at 0.400 s, where Lens B, track 1 ends, at or \
                          before the trim's start at 0.500 s: it has no frames to export" =>
            {
                Ok(m)
            }
            other => Err(format!("{other:?}")),
        };
        let words = names_it(ended(&one, true, (1, secs(2, 5)))).unwrap();
        eprintln!("refused: {words}");
        // At the trim's start too: no frame is left.
        let at_start = ended(&one, true, (0, trim.start)).unwrap_err();
        assert!(
            at_start.to_string().contains("where Lens A, track 0 ends"),
            "{at_start}"
        );
        // Inside the trim, its frames end with the pair; after, they stay.
        let inside = ended(&one, true, (1, secs(1, 1))).unwrap();
        assert_eq!((inside.count(), inside.span().end), (15, secs(1, 2)));
        assert_eq!(ended(&one, true, (0, secs(3, 1))).unwrap(), plan);

        // In a sequence: the clip is named; a clip of another media above
        // its middle leaves its later part, past the pair's end, to the
        // gap under it, before a last clip above.
        let refused = ended(&one, false, (1, secs(2, 5))).unwrap_err().to_string();
        assert!(
            refused.starts_with("clip 2's camera's pair ends at 0.400 s")
                && refused.contains("at or before its first frame at 0.500 s"),
            "{refused}"
        );
        let over = sequence(vec![
            vec![clip(2, 1, trim, Time::ZERO)],
            vec![
                clip(
                    3,
                    4,
                    Range {
                        start: Time::ZERO,
                        end: secs(1, 2),
                    },
                    secs(1, 2),
                ),
                clip(
                    4,
                    4,
                    Range {
                        start: Time::ZERO,
                        end: secs(1, 4),
                    },
                    secs(5, 4),
                ),
            ],
        ]);
        // The pair ends 0.75 s into clip 2's trim, under clip 3.
        let split = ended(&over, false, (1, secs(5, 4))).unwrap();
        let shots: Vec<(Option<ClipId>, u64)> = split
            .segments()
            .iter()
            .map(|s| (s.shot.clip(), s.count))
            .collect();
        assert_eq!(
            shots,
            [
                (Some(ClipId(2)), 15),
                (Some(ClipId(3)), 15),
                (None, 8),
                (Some(ClipId(4)), 7)
            ]
        );

        let before = |end: Time| {
            SequencePlan::of_trim(Range { end, ..trim }, rate).map_err(ExportError::from)
        };
        let old = must_fail("the words before R27", names_it(before(secs(2, 5))));
        eprintln!("control, the words before R27: {old}");
    }

    /// A lens whose decoder can't go on at pair 10 fails the export there,
    /// naming the lens by its track.
    ///
    /// Control: the player's rule, the failed lens held at its last frame
    /// and the export run on, finishes.
    #[test]
    fn a_lens_that_cant_decode_on_fails_the_export_naming_it() {
        use spherecut_testkit::control::must_fail;

        let cam = fixtures::small();
        let dir = TempDir::new("pair-fails");
        let mut job = pair_job(cam.project(), &dir.0, AudioChoice::None);
        job.fault.lens_fails = Some((1, 10));
        let at = plan_of(&job.project).export_time(10).ok();
        let fails = |r: &Result<Report, ExportError>| match r {
            Err(ExportError::Failed {
                stage: Stage::Decode,
                at: a,
                message,
            }) => *a == at && message.contains("track 1") && message.contains("can't decode"),
            _ => false,
        };
        let r = export_through(&job, vec![EncoderKind::Software], None).0;
        assert!(fails(&r), "{r:?}");
        eprintln!("{}", r.unwrap_err());
        assert!(!job.output.exists());
        let holding = switch::Switches {
            holds_on_failure: true,
            ..switch::Switches::default()
        };
        let held_on = switch::with(holding, || {
            export_through(&job, vec![EncoderKind::Software], None).0
        });
        assert!(held_on.is_ok(), "{held_on:?}");
        must_fail("the player's rule", fails(&held_on));
    }

    /// A pair's lens whose decoding ends before its container's end can't
    /// decode on (M3 plan amendment 6): the decode stage fails at the
    /// first output frame past its last decoded frame's end, naming the
    /// lens and both times. No fixture makes such a file end to end, so
    /// the stage is given lenses with a hand-set end (the M3.11 review's
    /// R14): `fixtures::short()`'s, lens 1 of 29 frames under a plan of
    /// 30, its end set 2 s past where its last frame ends.
    ///
    /// Control: the same check on the lenses as they opened, lens 1's end
    /// where its last frame ends, which gives the clip's-last-frame words.
    #[test]
    fn a_lens_whose_decoding_ends_before_its_end_fails_naming_it_and_both_times() {
        use spherecut_testkit::control::must_fail;

        let cam = fixtures::short();
        let media = cam.media();
        let d = pair_of(&media);
        let label = lens_label(block_of(&rig_of(cam.path(), d), 1), 1);
        let plan = plan_of(&cam.project());
        assert_eq!(plan.count(), 30);
        let last = stream_times(cam.path(), d.tracks[1])
            .last()
            .unwrap()
            .checked_add(plan.rate().frame_duration())
            .unwrap();
        let end = last.checked_add(Time::from_secs(2)).unwrap();
        let want = format!(
            "{label}: its decoding ended at {:.3} s, before its end at {:.3} s: it can't decode on",
            last.to_secs_f64(),
            end.to_secs_f64()
        );
        let at = plan.export_time(29).ok();
        let names_both = |lenses: Vec<Lens>| match stage(lenses, &plan, None).0 {
            Err(ExportError::Failed {
                stage: Stage::Decode,
                at: a,
                message,
            }) if a == at && message == want => Ok(()),
            other => Err(format!("{other:?}")),
        };
        let mut lenses = pair_lenses(&cam, None);
        assert_eq!(lenses[1].end, Some(last), "lens 1's end as it opened");
        lenses[1].end = Some(end);
        names_both(lenses).unwrap();
        eprintln!("{want}");
        let opened = must_fail(
            "lens 1's end as it opened",
            names_both(pair_lenses(&cam, None)),
        );
        eprintln!("lens 1's end as it opened: {opened}");
        assert!(opened.contains("the clip's last frame ends at"), "{opened}");
    }

    /// A damaged frame and a concealed one of lens 1 each fail the stage
    /// in today's words, led by lens 1's label.
    ///
    /// Control: the same lens decoded as one stream, today's message,
    /// which names no lens.
    #[test]
    fn a_damaged_or_concealed_frame_names_its_lens() {
        use spherecut_testkit::control::must_fail;

        let cam = fixtures::small();
        let media = cam.media();
        let d = pair_of(&media);
        let label = lens_label(block_of(&rig_of(cam.path(), d), 1), 1);
        let plan = plan_of(&cam.project());
        let at = stream_times(cam.path(), d.tracks[1])[5];
        let names = |r: &Result<(), ExportError>, what: &str| match r {
            Err(ExportError::Failed {
                stage: Stage::Decode,
                message,
                ..
            }) => message.starts_with(&format!("{label}: ")) && message.contains(what),
            _ => false,
        };
        for (plant, what) in [
            (Plant::Damaged { at }, "the file is damaged (damaged)"),
            (
                Plant::Concealed { at },
                "the source frame is damaged (the decoder concealed errors)",
            ),
        ] {
            let (ended, _) = stage(pair_lenses(&cam, Some(plant)), &plan, None);
            assert!(names(&ended, what), "{ended:?}");
            eprintln!("{}", ended.unwrap_err());
            let one = Lens {
                dec: Planted::around(open_stream(cam.path(), d.tracks[1]), plant),
                label: None,
                end: None,
            };
            let (today, _) = stage(vec![one], &plan, None);
            assert!(today.is_err(), "{today:?}");
            must_fail("one stream's message", names(&today, what));
        }
    }

    /// K1's chooser (amendment 4): Vulkan Video download where doctor's
    /// checks say Vulkan Video decodes the lenses' format, else VA-API
    /// download where VA-API does, else software saying why; `Vulkan`
    /// forces Vulkan Video and `Software` software. A lens's fallback
    /// reads with its label first, and lens 1's frame decoded on Vulkan
    /// Video leaves the report's path lens 0's (the M3.11 review's R9).
    ///
    /// Controls: a chooser that ignores the checks (D39's `Auto`) picks
    /// VA-API where Vulkan works; today's fallback reason names no lens;
    /// the same frame as lens 0's, given to the path's check, sets it.
    #[test]
    fn a_pair_decodes_on_vulkan_video_where_doctor_says_it_decodes_the_format() {
        use spherecut_testkit::control::must_fail;

        let cam = fixtures::small();
        let dir = TempDir::new("pair-chooser");
        let node = node_in(&dir.0);
        let media = cam.media();
        let d = pair_of(&media);
        let format = stream_format(cam.report(), d.tracks[0]).unwrap();
        let checks = |vulkan, vaapi| {
            vec![
                built(format, "software", CheckResult::Works),
                built(format, "vulkan", vulkan),
                built(format, "vaapi", vaapi),
            ]
        };
        let works = checks(CheckResult::Works, CheckResult::Works);
        let vulkan_where_it_works =
            |mode: &(DecodeMode, Option<Fallback>)| is_vulkan(&mode.0) && mode.1.is_none();
        let chosen = pair_decode(Decoder::Auto, Ok(format), &works, &node);
        assert!(vulkan_where_it_works(&chosen), "{chosen:?}");
        let job = pair_job(cam.project(), &dir.0, AudioChoice::None);
        let req = video_request(&job, d.tracks[1], chosen.0, &StopSource::new());
        assert!(matches!(
            req.output,
            spherecut_media::backend::HwOutput::Download
        ));
        must_fail(
            "a chooser that ignores the checks",
            vulkan_where_it_works(&decode_mode(Decoder::Auto, &node)),
        );

        let vaapi = pair_decode(
            Decoder::Auto,
            Ok(format),
            &checks(CheckResult::Fails, CheckResult::Works),
            &node,
        );
        assert!(is_vaapi(&vaapi.0) && vaapi.1.is_none(), "{vaapi:?}");

        let neither = pair_decode(
            Decoder::Auto,
            Ok(format),
            &checks(CheckResult::Fails, CheckResult::NotTested),
            &node,
        );
        let f = neither.1.clone().unwrap();
        assert!(matches!(neither.0, DecodeMode::Software), "{neither:?}");
        assert_eq!((f.from, f.code), ("vulkan", "hw_unsupported"));
        assert!(f.reason.contains(format), "{}", f.reason);
        eprintln!("{}", f.reason);
        let unchecked = pair_decode(Decoder::Auto, Ok(format), &[], &node);
        assert_eq!(unchecked.1.map(|f| f.code), Some("hw_unavailable"));
        let unknown = pair_decode(Decoder::Auto, Err("vp9 at 8 bits".into()), &works, &node);
        assert!(matches!(unknown.0, DecodeMode::Software));

        let forced = pair_decode(Decoder::Vulkan, Ok(format), &[], &node);
        assert!(is_vulkan(&forced.0) && forced.1.is_none(), "{forced:?}");
        assert!(matches!(
            pair_decode(Decoder::Software, Ok(format), &works, &node),
            (DecodeMode::Software, None)
        ));

        // One report for the pair: a fallback of lens 1 leads with its
        // label.
        let label = lens_label(block_of(&rig_of(cam.path(), d), 1), 1);
        let mut dec = open_stream(cam.path(), d.tracks[1]);
        let Ok(SeekOutcome::Frame { frame, .. }) =
            dec.seek(Time::ZERO, SeekMode::Exact, &StopToken::never())
        else {
            panic!("seeking lens 1");
        };
        let fell = copy(
            &frame,
            frame.time,
            false,
            Some(DecodePath::FellBack {
                from: HwKind::Vulkan,
                reason: backend::FallbackReason::DeviceUnavailable("no Vulkan Video queue".into()),
            }),
        );
        let leads = |seen: &Seen| {
            seen.fallback
                .as_ref()
                .is_some_and(|f| f.reason.starts_with(&format!("{label}: ")))
        };
        let mut seen = Seen::default();
        seen.saw(&fell, 1, Some(&label));
        assert!(leads(&seen), "{seen:?}");
        // Lens 1 never sets the path: lens 0's is the report's. A frame
        // decoded on Vulkan Video leaves the path software as lens 1's,
        // and sets it as lens 0's, the control.
        let on_vulkan = copy(
            &frame,
            frame.time,
            false,
            Some(DecodePath::Hardware {
                kind: HwKind::Vulkan,
            }),
        );
        let path_after = |lens: usize| {
            let mut seen = Seen::default();
            seen.saw(&on_vulkan, lens, Some(&label));
            seen.path
        };
        assert_eq!(path_after(1), SOFTWARE);
        must_fail("lens 0's frame on Vulkan Video", path_after(0) == SOFTWARE);
        let mut today = Seen::default();
        today.saw(&fell, 1, None);
        must_fail("today's reason, which names no lens", leads(&today));
    }

    /// A pair the frame lock would refuse is refused by the lock's field,
    /// with nothing written: a start offset, keyframes that differ, rates
    /// that differ.
    ///
    /// Control: the decode stage, which zips by clip time alone, passes
    /// the start offset's pair.
    #[test]
    fn a_pair_whose_timing_the_lock_refuses_is_refused_by_name() {
        use spherecut_synth::insv::{InsvFault, InsvSpec};
        use spherecut_testkit::control::must_fail;

        let dir = TempDir::new("pair-lock");
        // The export's own refusal of the source's words, under its own
        // code (`source::pair_refusal`).
        let refused = |e: Option<&ExportError>, field: &'static str, path: &Path| match e {
            Some(e @ ExportError::Invalid(message)) => {
                e.code() == "cannot_export"
                    && *message == source::Refusal::LensesDontLock { field }.message(path)
            }
            _ => false,
        };
        for (fault, field) in [
            (InsvFault::StartPtsDiffer, "start"),
            (InsvFault::StssDiffer, "stss"),
            (InsvFault::RateDiffer, "rate"),
        ] {
            let cam = fixtures::write(
                field,
                &InsvSpec {
                    fault: Some(fault),
                    ..InsvSpec::small()
                },
            );
            let job = pair_job(cam.project(), &dir.0, AudioChoice::None);
            let r = export_through(&job, vec![EncoderKind::Software], None).0;
            assert!(
                refused(r.as_ref().err(), field, cam.path()),
                "{fault:?}: {r:?}"
            );
            assert!(!job.output.exists());
            if fault == InsvFault::StartPtsDiffer {
                eprintln!("{}", r.unwrap_err());
                let (zipped, sent) = stage(pair_lenses(&cam, None), &plan_of(&job.project), None);
                assert_eq!(
                    sent.len() as u64,
                    plan_of(&job.project).count(),
                    "{zipped:?}"
                );
                must_fail(
                    "the zip by clip time alone",
                    refused(zipped.as_ref().err(), field, cam.path()),
                );
            }
        }
    }

    /// A camera's pair named in the other order, tracks [1, 0], exports
    /// its lenses by place: its first frame is the render of stream 1 as
    /// lens 0 and stream 0 as lens 1 through the source's rig.
    ///
    /// Control: the pair taken by stream index, file order, through the
    /// same rig, misses the floor.
    #[test]
    fn a_pair_exports_its_lenses_in_the_sources_track_order() {
        use spherecut_render::compare::{Plane, psnr_plane};
        use spherecut_testkit::control::must_fail;

        let cam = fixtures::small();
        let dir = TempDir::new("pair-order");
        let mut media = cam.media();
        let mut d = pair_of(&media).clone();
        d.tracks = [1, 0];
        media.video.stream = 1;
        media.source = Source::DualFisheye(Box::new(d.clone()));
        let mut p = Project::untitled(media, spherecut_core::project::INITIAL_VIEW).unwrap();
        let clip = p.the_clip().id;
        let rate = p.the_sequence().rate;
        p.apply(&[Edit::SetTrim {
            clip,
            start: Some(Time::ZERO),
            end: Some(frames_of(rate, 3)),
        }])
        .unwrap();
        let job = pair_job(p, &dir.0, AudioChoice::None);
        let r = export_through(&job, vec![EncoderKind::Software], None)
            .0
            .unwrap();
        assert_eq!(r.frames, 3);
        let out = open(&job.output);
        let mut out = out;
        let Ok(SeekOutcome::Frame { frame: got, .. }) =
            out.seek(Time::ZERO, SeekMode::Exact, &StopToken::never())
        else {
            panic!("the export's first frame");
        };

        let first = |stream: u32| {
            let mut dec = open_stream(cam.path(), stream);
            match dec.seek(Time::ZERO, SeekMode::Exact, &StopToken::never()) {
                Ok(SeekOutcome::Frame { frame, .. }) => frame,
                _ => panic!("stream {stream}'s first frame"),
            }
        };
        let (s0, s1) = (first(0), first(1));
        let rig = rig_of(cam.path(), &d);
        let project = &job.project;
        let sequence = project.the_sequence();
        let views = frame_views_at(
            &project.the_clip().view,
            project.targets(),
            &sequence.output,
            r.size,
            0.0,
            rate.frame_duration().to_secs_f64(),
            false,
        );
        let gpu = gpu();
        let opts = StillOptions {
            filter: filter(&gpu),
            placement: Placement::FULL,
            ..StillOptions::default()
        };
        let mut renderer = StillRenderer::new(&gpu);
        let mut render = |lenses: [&VideoFrame; 2]| {
            let image = renderer
                .render_yuv(
                    &gpu,
                    SourceFrames::Pair {
                        lenses: lenses.map(|f| LensFrame {
                            frame: f,
                            from: PlaneSource::Bytes,
                        }),
                        rig: &rig,
                        gains: d.gains.at(Time::ZERO),
                    },
                    &views.views,
                    views.size,
                    &opts,
                    YuvLayout::I420,
                )
                .unwrap();
            let (w, h) = image.shape.size;
            (0..h)
                .flat_map(|y| (0..w).map(move |x| (x, y)))
                .map(|(x, y)| f64::from(image.sample(0, x, y)) / 255.0)
                .collect::<Vec<f64>>()
        };
        let luma = |f: &VideoFrame| {
            use spherecut_core::video::VideoPlanes;
            let p = f.plane(0).unwrap();
            let (w, h) = (p.width as usize, p.height as usize);
            let l: Vec<f64> = (0..h)
                .flat_map(|y| (0..w).map(move |x| (x, y)))
                .map(|(x, y)| f64::from(p.bytes[y * p.stride + x]) / 255.0)
                .collect();
            (w, h, l)
        };
        let (w, h, l) = luma(&got);
        let psnr = |want: &[f64]| {
            psnr_plane(
                Plane {
                    width: w,
                    height: h,
                    data: &l,
                },
                Plane {
                    width: w,
                    height: h,
                    data: want,
                },
            )
            .unwrap()
        };
        let by_place = psnr(&render([&s1, &s0]));
        let by_index = psnr(&render([&s0, &s1]));
        eprintln!("by place {by_place:.2} dB, by stream index {by_index:.2} dB");
        let floor = ORDER_FLOOR_DB;
        assert!(by_place >= floor, "{by_place:.2} dB");
        must_fail("the pair by stream index", by_index >= floor);
    }

    /// `a_pair_exports_its_lenses_in_the_sources_track_order`'s floor on
    /// the luma's PSNR: libx264 at Small and the draft's size measured
    /// 50.13 dB against the pair by place, and the pair by stream index
    /// 13.39 dB, on lavapipe and FFmpeg 6.1.1.
    const ORDER_FLOOR_DB: f64 = 40.0;

    /// A single stream's `Auto` stays on VA-API (D39) while
    /// `SINGLE_STREAM_FOLLOWS_K1` is off, even where doctor says Vulkan
    /// Video decodes it; on, it takes the pair's chooser and Vulkan Video
    /// download.
    ///
    /// Control: a chooser that ignores the switch.
    #[test]
    fn auto_for_one_stream_keeps_d39_until_k1s_rule_is_switched_on() {
        use spherecut_testkit::control::must_fail;

        let dir = TempDir::new("one-stream-k1");
        let node = node_in(&dir.0);
        let format = "HEVC Main";
        let works = [
            built(format, "vulkan", CheckResult::Works),
            built(format, "vaapi", CheckResult::Works),
        ];
        let off = |chooser: &dyn Fn(bool) -> (DecodeMode, Option<Fallback>)| {
            let (mode, skipped) = chooser(false);
            is_vaapi(&mode) && skipped.is_none()
        };
        let chooser =
            |follows: bool| stream_decode(Decoder::Auto, follows, Ok(format), &works, &node);
        assert!(off(&chooser));
        let on = chooser(true);
        assert!(is_vulkan(&on.0) && on.1.is_none(), "{on:?}");
        // The switch as it stands: off until F095's row says Vulkan Video
        // wins (H3), when the const alone flips.
        let now = chooser(SINGLE_STREAM_FOLLOWS_K1);
        assert_eq!(is_vulkan(&now.0), SINGLE_STREAM_FOLLOWS_K1, "{now:?}");
        must_fail(
            "a chooser that ignores the switch",
            off(&|_| pair_decode(Decoder::Auto, Ok(format), &works, &node)),
        );
    }

    /// A media's cap patch that no render can show fails the export on its
    /// own thread, `Invalid` (`cannot_export`), naming the media by id,
    /// the pole and the path in the loader's words, before any decoder
    /// opens (M3.20): a file of a PNG's name that isn't one, its size and
    /// first MiB in the fingerprint, so only the decode fails.
    ///
    /// Control: a good patch: the decoders open and the export draws.
    #[test]
    fn a_bad_patch_fails_the_export_before_any_decoder_opens() {
        use spherecut_core::project::{Cap, CapMode};
        use spherecut_testkit::control::must_fail;
        let dir = TempDir::new("bad-patch");
        let patched = |name: &str, bytes: &[u8]| -> ExportJob {
            let png = dir.0.join(name);
            std::fs::write(&png, bytes).unwrap();
            let mut job = job(&dir.0, 3);
            job.output = dir.0.join(format!("{name}.mp4"));
            let media = job.project.the_clip().media;
            let caps = Caps {
                nadir: Some(Box::new(Cap {
                    mode: CapMode::Patch {
                        path: png.clone(),
                        fingerprint: Fingerprint {
                            bytes: bytes.len() as u64,
                            head: head_hash(&png).unwrap(),
                        },
                    },
                    cap_deg: 30.0,
                    edge_deg: 2.0,
                    rotation_deg: 0.0,
                })),
                zenith: None,
            };
            job.project.apply(&[Edit::SetCaps { media, caps }]).unwrap();
            job
        };
        // The export on this thread; whether it opened a decoder.
        let exported = |job: &ExportJob| {
            let before = fault::opened_count();
            let r = export_through(job, vec![EncoderKind::Software], None).0;
            (r, fault::opened_count() > before)
        };
        let none_opened = |opened: bool| {
            if opened {
                Err("a decoder opened")
            } else {
                Ok(())
            }
        };

        let bad = patched("logo.png", b"not a PNG, though it is named as one");
        let (r, opened) = exported(&bad);
        let Err(ExportError::Invalid(words)) = &r else {
            panic!("{r:?}");
        };
        assert_eq!(r.as_ref().unwrap_err().code(), "cannot_export");
        let png = dir.0.join("logo.png");
        assert_eq!(
            words,
            &format!(
                "media 1's nadir patch {} can't be drawn: it isn't a whole PNG",
                png.display()
            )
        );
        none_opened(opened).unwrap();
        assert!(!bad.output.exists());

        // Control: a good patch.
        let rgba = spherecut_synth::glyph_rgba(64);
        let good = patched(
            "glyph.png",
            &spherecut_render::caps::patch_png(64, 64, &rgba).unwrap(),
        );
        let (r, opened) = exported(&good);
        assert_eq!(r.unwrap().frames, 3);
        must_fail("no decoder opened for a good patch", none_opened(opened));
    }
}
