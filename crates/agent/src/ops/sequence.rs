//! A project's sequence for the tools that render or measure it (a2-plan
//! 5.1 and 7, D59): the project and its clip's media loaded beneath the
//! roots and checked against what the project recorded; the media the
//! export refuses, refused by name (`refuse`, and for a pair whose lenses
//! don't lock `refuse_lock`); the frames a render
//! makes from a time; and each of those frames rendered as the export
//! renders it, through `frame --project`'s views ([`frame_views_at`])
//! with the export's filter, at any size: an equirect source as one
//! picture, and a camera's pair stitched by the project's own source
//! (M3 plan 12).
//!
//! Times on a sequence are the render's: 0 is its first frame. From M5.2
//! a sequence of several clips renders (m5-plan 4): each frame shows the
//! clip the export's plan puts there (`SequencePlan`), rendered from its
//! media through its own view, and a frame in a gap is black. For M2's
//! shape, one clip at the sequence's start, `from` and a render's
//! `range` are in the clip's media time, as before; for any other
//! sequence, in the sequence's.

use std::path::Path;
use std::sync::Arc;

use spherecut_core::project::{
    Cap, CapMode, Clip, Fingerprint, Media, MediaId, Output, Project, Range, Sequence, Source, file,
};
use spherecut_core::{FrameRate, FrameTime, Rounding, Time, TimeSpec};
use spherecut_export::plan::SequencePlan;
use spherecut_export::source::{Refusal, refusal};
use spherecut_media::backend::{SeekMode, VideoStreamInfo};
use spherecut_media::motion::Stabilizer;
use spherecut_media::probe::ProbeReport;
use spherecut_render::caps::{CapsSpec, PatchError, Pole};
use spherecut_render::output::{FrameViews, frame_views_at};
use spherecut_render::{Depth, Filter, Gpu, Image, Pixels};

use super::Ctx;
use super::project::folder_error;
use crate::contract::Warning;
use crate::contract::codes::warnings::NOT_STABILIZED;
use crate::error::{ToolError, codes};
use crate::roots::Opened;
use crate::still::{self, DecodedPair, Failure, PairUnopened, Still, StillPair};

/// A project as a render reads it.
#[derive(Debug)]
pub struct Loaded {
    pub project: Project,
    /// Each media the sequence's unmuted tracks use, in the order their
    /// clips first come.
    pub media: Vec<MediaFile>,
}

/// A media of a project, loaded beneath the roots.
#[derive(Debug)]
pub struct MediaFile {
    /// The media, as the project records it.
    pub media: Media,
    /// Its file, opened beneath the roots.
    pub opened: Opened,
    /// The media's cap patch PNGs by pole, nadir first, each opened
    /// beneath the roots (`patch_file`); `None` for a pole that isn't a
    /// patch (M3.20).
    pub patches: [Option<Opened>; 2],
    /// The media's caps loaded from those files, as every still draws
    /// them; `None` when the media has none.
    pub caps: Option<Arc<CapsSpec>>,
}

impl Loaded {
    /// Media `id`'s file.
    pub fn file(&self, id: MediaId) -> Option<&MediaFile> {
        self.media.iter().find(|f| f.media.id == id)
    }

    /// The media of M2's shape, one video clip at the sequence's start,
    /// for a tool that reads one clip alone (`check`, look's seam mode):
    /// `not_yet` at `arg` for any other sequence, in `surface`'s words.
    pub fn one(&self, arg: &str, surface: &str) -> Result<&MediaFile, ToolError> {
        let clip = self
            .project
            .single_clip(surface)
            .map_err(|p| ToolError::new(codes::NOT_YET, p.message).at(arg))?;
        self.file(clip.media)
            .ok_or_else(|| ToolError::internal("the clip's media isn't loaded"))
    }
}

/// The project at `path`, the argument `arg`, beneath any root, and each
/// media its sequence's unmuted tracks use beneath the read roots, the
/// file it was made with. A project whose media is a GoPro EAC pair is
/// refused ([`codes::NOT_YET`], until M3.18) before its file is opened;
/// a dual-fisheye project loads as any other does, and what the export
/// refuses of a file is `refuse`'s, once the caller has probed it.
pub fn load(cx: &Ctx, arg: &str, path: &Path) -> Result<Loaded, ToolError> {
    let (folder, name) = cx.roots.project_folder(arg, path, false)?;
    let project = folder
        .load(&name)
        .map_err(|e| folder_error(arg, e))?
        .project;
    let mut ids: Vec<MediaId> = Vec::new();
    for clip in project
        .the_sequence()
        .tracks
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| &t.clips)
    {
        if !ids.contains(&clip.media) {
            ids.push(clip.media);
        }
    }
    let mut media = Vec::with_capacity(ids.len());
    for id in ids {
        let m = project
            .media_by_id(id)
            .ok_or_else(|| ToolError::internal(format!("media {id} isn't in the project")))?
            .clone();
        not_yet(arg, &m)?;
        let opened = media_file(cx, arg, &m)?;
        let (patches, caps) = patches(cx, arg, &m)?;
        media.push(MediaFile {
            media: m,
            opened,
            patches,
            caps,
        });
    }
    Ok(Loaded { project, media })
}

/// Media `m`'s caps as every agent surface draws them (M3.20): each patch
/// pole's PNG opened by [`patch_file`], then the caps loaded through
/// those files' descriptors (`CapsSpec::load` at their `/proc` paths), so
/// that `look`, `compare`, `check` and `render` refuse alike, before any
/// frame: a PNG gone is `media_missing`, one that changed (or changed
/// while it was read) `media_changed`, and one no render can show
/// `bad_patch`, each naming the media by id and the pole, never the path
/// (F051). `None` caps for a media with none.
#[allow(clippy::type_complexity)]
pub(crate) fn patches(
    cx: &Ctx,
    arg: &str,
    m: &Media,
) -> Result<([Option<Opened>; 2], Option<Arc<CapsSpec>>), ToolError> {
    let mut opened: [Option<Opened>; 2] = [None, None];
    for (slot, pole) in opened.iter_mut().zip(Pole::ALL) {
        if let Some(Cap {
            mode: CapMode::Patch { path, fingerprint },
            ..
        }) = pole.of(&m.caps)
        {
            *slot = Some(patch_file(cx, arg, m.id, pole, path, fingerprint)?);
        }
    }
    if m.caps.nadir.is_none() && m.caps.zenith.is_none() {
        return Ok((opened, None));
    }
    let proc_of = |pole: Pole, given: &Path| match &opened[pole as usize] {
        Some(o) => o.proc_path().to_path_buf(),
        None => given.to_path_buf(),
    };
    let spec = CapsSpec::load(&m.caps, proc_of).map_err(|(pole, e)| {
        let named = patch_named(m.id, pole);
        match e {
            PatchError::Unreadable(e) if e.kind() == std::io::ErrorKind::NotFound => {
                patch_missing(arg, &named, "isn't there")
            }
            PatchError::Unreadable(e) => patch_missing(arg, &named, &format!("can't be read: {e}")),
            PatchError::NotTheFileSet { why } => patch_changed(arg, &named, &why),
            e => super::edit::bad_patch(&named, &e).at(arg),
        }
    })?;
    Ok((opened, Some(Arc::new(spec))))
}

/// How an error names a media's cap patch: "the project's media 1's
/// nadir patch" (F051).
pub(crate) fn patch_named(id: MediaId, pole: Pole) -> String {
    format!("{}'s {} patch", media_named(id), pole.name())
}

/// `media_missing` for the patch `named`.
fn patch_missing(arg: &str, named: &str, why: &str) -> ToolError {
    ToolError::new(codes::MEDIA_MISSING, format!("{named} {why}"))
        .at(arg)
        .next(
            "put the PNG back at the path project gives for it, or set the cap again with \
             set_caps",
        )
}

/// `media_changed` for the patch `named`.
fn patch_changed(arg: &str, named: &str, why: &str) -> ToolError {
    ToolError::new(
        codes::MEDIA_CHANGED,
        format!("{named} isn't the file it was set with: {why}"),
    )
    .at(arg)
    .next("set the cap again with set_caps, which takes the PNG as it is now")
}

/// Media `id`'s cap patch at `pole`, the PNG at `path`, opened beneath the
/// roots and checked against `fingerprint` as [`media_file`] checks a
/// media (D45): `media_missing` where it isn't beneath the roots or isn't
/// there, `media_changed` where its size or first MiB differ. Its errors
/// name it by the media's id and the pole, never by its path (F051).
pub(crate) fn patch_file(
    cx: &Ctx,
    arg: &str,
    id: MediaId,
    pole: Pole,
    path: &Path,
    fingerprint: &Fingerprint,
) -> Result<Opened, ToolError> {
    let named = patch_named(id, pole);
    let opened = match cx.roots.open_file(arg, path) {
        Ok(f) => f,
        Err(e) if e.code == codes::OUTSIDE_ROOTS => {
            return Err(patch_missing(
                arg,
                &named,
                "isn't beneath the roots the server reads",
            ));
        }
        Err(e) if e.code == codes::NOT_FOUND => {
            return Err(patch_missing(arg, &named, "isn't there"));
        }
        Err(e) => {
            return Err(patch_missing(
                arg,
                &named,
                &format!("can't be read: {}", e.message),
            ));
        }
    };
    if opened.size() != fingerprint.bytes {
        return Err(patch_changed(
            arg,
            &named,
            &format!(
                "its size is {} bytes, not {}",
                opened.size(),
                fingerprint.bytes
            ),
        ));
    }
    match file::head_hash(opened.source().open) {
        Err(e) => Err(patch_changed(
            arg,
            &named,
            &format!("it can't be read: {e}"),
        )),
        Ok(h) if h != fingerprint.head => {
            Err(patch_changed(arg, &named, "its first MiB is different"))
        }
        Ok(_) => Ok(opened),
    }
}

/// `not_yet` for a project whose clip's media `m` is a GoPro EAC pair
/// (M3 plan 14, Q1): nothing stitches one before M3.18, so look,
/// compare, check and render refuse it at `arg`, in the export's words
/// ([`Refusal::EacPair`]) with the media named by id, before its file is
/// opened. An equirect or a dual-fisheye media passes. The `next` is
/// the surface's own (the M3.9 review's R9 and N9): the file's raw view.
fn not_yet(arg: &str, m: &Media) -> Result<(), ToolError> {
    match m.source {
        Source::EacPair(_) => Err(refused(arg, m.id, &Refusal::EacPair)),
        Source::Equirect {} | Source::DualFisheye(_) => Ok(()),
    }
}

/// The project's media `media`, whose file `report` probed, refused by
/// name at `arg` where the export refuses it
/// (`spherecut_export::source::refusal`, M3 plan 14's Q2): an equirect
/// source of a camera's pair or of streams of one size, which would
/// render its first lens alone, said by what the file is, and a camera
/// the built-in table refuses, in the table's words, all `not_equirect`;
/// and a GoPro EAC pair, `not_yet`. The words are the
/// export's ([`Refusal::message`]) with the media named by id, never by
/// its path (F051), and the `next` the surface's own. Look, compare,
/// check and render call it after their probe of the file, so that they
/// refuse what the export would of the file's probe. A camera's pair
/// whose lenses the frame lock refuses is known only once their decoders
/// open, and is refused then, as the export refuses it: by [`refuse_lock`]
/// in check and render, and by [`Renderer::open`] in look and compare.
pub(crate) fn refuse(arg: &str, media: &Media, report: &ProbeReport) -> Result<(), ToolError> {
    match refusal(media, report) {
        None => Ok(()),
        Some(r) => Err(refused(arg, media.id, &r)),
    }
}

/// The project's pair `loaded`, whose file `report` probed, refused by
/// name at `arg` where the frame lock refuses its lenses, as the export
/// refuses it (`spherecut_export::source::pair_refusal`, the M3.11 review's
/// R1): `not_equirect` in the export's words, the media named by id. Its
/// two lenses' decoders open for their info alone
/// ([`still::project_pair_refusal`]); a lens that doesn't open is the
/// file's failure at `arg`. check and render call it after [`refuse`],
/// before their work; look and compare refuse so as their renderer opens
/// ([`Renderer::open`]). Nothing for a source that isn't a camera's pair.
pub(crate) fn refuse_lock(
    arg: &str,
    loaded: &MediaFile,
    report: &ProbeReport,
    cx: &Ctx,
) -> Result<(), ToolError> {
    let Source::DualFisheye(source) = &loaded.media.source else {
        return Ok(());
    };
    let stop = still::Stop::new(cx.call.token(), cx.call.interrupt());
    match still::project_pair_refusal(loaded.opened.source(), report, source, &stop) {
        Ok(None) => Ok(()),
        Ok(Some(r)) => Err(refused(arg, loaded.media.id, &r)),
        Err(f) if f.code == codes::CANCELLED => Err(cx
            .call
            .check()
            .err()
            .unwrap_or_else(|| ToolError::new(codes::CANCELLED, "the call was stopped"))),
        Err(f) => Err(super::look::file_failed(&f).at(arg)),
    }
}

/// `r`, the refusal of the project's media `id`, at `arg`: the export's
/// code and words for the media as agents name it, and a `next` where
/// the words give none. An equirect source of a pair that stitches has
/// words that already name `set_source` and the window's Stitch it, so
/// nothing is said twice; a pair with no calibration and streams that
/// are no camera's pair have no stitch to offer, only their raw view. A
/// camera the table refuses shows as its lenses when `look` opens its
/// file; a pair whose lenses don't lock doesn't, since `look` stitches a
/// file whose calibration reads by M3.7's rule, whatever its timing, so
/// its lenses are seen in the raw view too.
fn refused(arg: &str, id: MediaId, r: &Refusal) -> ToolError {
    let e = ToolError::new(r.code(), r.message(Path::new(&media_named(id)))).at(arg);
    match r {
        Refusal::EquirectOfPair { .. } => e,
        Refusal::CameraRefused { .. } => {
            e.next("look at the project's media file to see its lenses")
        }
        Refusal::LensesDontLock { .. }
        | Refusal::UncalibratedPair { .. }
        | Refusal::SameSizeStreams { .. }
        | Refusal::EacPair => e.next("look at the file itself with mode \"raw\""),
    }
}

/// The project's media file, opened beneath the roots and checked
/// against what the project recorded of it (D45, a2-plan amendment 6).
/// Its errors name it by id, never by its path, whose text is the file's
/// (F051): `project` gives the path as a field.
pub(crate) fn media_file(cx: &Ctx, arg: &str, m: &Media) -> Result<Opened, ToolError> {
    let named = media_named(m.id);
    let missing = |why: &str| {
        ToolError::new(codes::MEDIA_MISSING, format!("{named} {why}"))
            .at(arg)
            .next(
                "put the file back at the path project gives for it, or make a project of the \
                 file where it is",
            )
    };
    let opened = match cx.roots.open_file(arg, &m.path) {
        Ok(f) => f,
        Err(e) if e.code == codes::OUTSIDE_ROOTS => {
            return Err(missing("isn't beneath the roots the server reads"));
        }
        Err(e) if e.code == codes::NOT_FOUND => return Err(missing("isn't there")),
        Err(e) => return Err(missing(&format!("can't be read: {}", e.message))),
    };
    let changed = |why: String| {
        ToolError::new(
            codes::MEDIA_CHANGED,
            format!("{named} isn't the file it was made with: {why}"),
        )
        .at(arg)
        .next("make a new project of the file as it is now")
    };
    if opened.size() != m.fingerprint.bytes {
        return Err(changed(format!(
            "its size is {} bytes, not {}",
            opened.size(),
            m.fingerprint.bytes
        )));
    }
    match file::head_hash(opened.source().open) {
        Err(e) => Err(changed(format!("it can't be read: {e}"))),
        Ok(h) if h != m.fingerprint.head => Err(changed("its first MiB is different".into())),
        Ok(_) => Ok(opened),
    }
}

/// How an error names a project's media: by id, as "the project's media
/// 1" (F051).
pub(crate) fn media_named(id: MediaId) -> String {
    format!("the project's media {id}")
}

/// The warning of a sequence's stored In and Out that a render without a
/// range of its own doesn't take (the M5.9 review's second finding): a
/// project of one clip, which takes its trim, or an In at or past the
/// end, which takes all of the sequence. `render`, `compare` and `look`
/// give it.
pub(crate) fn range_unused(project: &Project) -> Option<Warning> {
    project
        .saved_range_unused()
        .map(|why| Warning::new("saved_range_unused", why))
}

/// The frames a render of a project makes (the export's
/// [`SequencePlan`]), from `from` to the sequence's end, a camera's
/// pair's clip ending where the pair ends ([`Frames::ended`]): frame `n`
/// is at `n / rate` in the render, and shows a clip's media, or nothing
/// in a gap.
#[derive(Debug, Clone)]
pub struct Frames {
    plan: SequencePlan,
    sequence: Sequence,
    /// The part of the sequence counted, in its time: `None` from 0.
    range: Option<Range>,
    /// M2's shape, one clip at the sequence's start: the part of its trim
    /// counted, from `from`, in its media's time.
    one: Option<Range>,
    output: Output,
    blur: bool,
}

impl Frames {
    /// The frames of `project`'s render from `from` (the argument `arg`):
    /// for one clip at the sequence's start, the clip's media time (the
    /// trim's start when `None`); for any other sequence, its own time to
    /// its end, or when `None` the part `render` takes without a range,
    /// the project's saved range ([`Project::saved_range`]: its In to its
    /// Out), or all of it.
    pub fn new(project: &Project, from: Option<Time>, arg: &str) -> Result<Frames, ToolError> {
        let sequence = project.the_sequence();
        let (range, one) = match project.single_clip("") {
            Ok(clip) => {
                let trim = clip.source;
                let start = from.unwrap_or(trim.start);
                if start < trim.start || start >= trim.end {
                    return Err(
                        ToolError::new(codes::OUT_OF_RANGE, "is outside the clip's trim")
                            .at(arg)
                            .valid(format!(
                                "from {} s to before {} s, the trim",
                                still::seconds(trim.start),
                                still::seconds(trim.end)
                            )),
                    );
                }
                let into = start
                    .checked_sub(trim.start)
                    .map_err(|e| ToolError::new(codes::OUT_OF_RANGE, e.to_string()).at(arg))?;
                let range = from.map(|_| Range {
                    start: into,
                    end: clip.end(),
                });
                (
                    range,
                    Some(Range {
                        start,
                        end: trim.end,
                    }),
                )
            }
            Err(_) => {
                let end = sequence.end();
                // Without `from`, the part a render takes without a range
                // of its own: the saved In to Out (the M5.9 review's
                // third finding), or all of it.
                let range = match from {
                    Some(t) if t < Time::ZERO || t >= end => {
                        return Err(
                            ToolError::new(codes::OUT_OF_RANGE, "is outside the sequence")
                                .at(arg)
                                .valid(format!(
                                    "from 0 s to before {} s, the sequence",
                                    still::seconds(end)
                                )),
                        );
                    }
                    Some(t) => Some(Range { start: t, end }),
                    None => project.saved_range(),
                };
                (range, None)
            }
        };
        let plan = SequencePlan::new(sequence, range, &|_| None)
            .map_err(|e| ToolError::new(codes::OUT_OF_RANGE, e.to_string()).at(arg))?;
        Ok(Frames {
            plan,
            sequence: sequence.clone(),
            range,
            one,
            output: sequence.output,
            blur: sequence.export.motion_blur,
        })
    }

    /// These frames with each camera's pair's clips ended where the pair
    /// ends, `end` of its media ([`Renderer::end`]), when it ends before
    /// the clip's trim: the export's rule (`SequencePlan::new`, the
    /// player's), so that the last frame, the valid times and a sheet's
    /// spread are those of the frames the export makes (the M3.11
    /// review's R6). For one clip at the sequence's start, a pair that
    /// ends at or before the first frame is `out_of_range` at `arg`, as
    /// before; in a longer sequence the frames past a pair's end show
    /// what is under its clip.
    pub fn ended(
        self,
        end: &dyn Fn(MediaId) -> Option<Time>,
        arg: &str,
    ) -> Result<Frames, ToolError> {
        let ended = |c: &Clip| end(c.media);
        if let Some(one) = self.one {
            let media = self.plan.segments().iter().find_map(|s| s.shot.media());
            let trim = spherecut_export::plan::ended_at(one, media.and_then(end));
            if trim == one {
                return Ok(self);
            }
            if trim.end <= trim.start {
                return Err(ToolError::new(
                    codes::OUT_OF_RANGE,
                    format!(
                        "is at or past the end of the camera's pair, which ends at {} s, where \
                         its shorter lens ends",
                        still::seconds(trim.end)
                    ),
                )
                .at(arg)
                .valid(format!("before {} s", still::seconds(trim.end))));
            }
            let plan = SequencePlan::new(&self.sequence, self.range, &ended)
                .map_err(|e| ToolError::new(codes::OUT_OF_RANGE, e.to_string()).at(arg))?;
            return Ok(Frames {
                plan,
                one: Some(trim),
                ..self
            });
        }
        // The export's refusal of a clip whose pair ends before the first
        // frame it shows, by the export's rule.
        if let Some(short) = self.plan.pair_too_short(end) {
            return Err(ToolError::new(
                codes::OUT_OF_RANGE,
                format!(
                    "clip {}'s camera's pair ends at {} s, at or before its first frame at {} \
                     s, so it has no frames to show, and the export refuses it",
                    short.clip,
                    still::seconds(short.end),
                    still::seconds(short.first)
                ),
            )
            .at(arg)
            .valid(format!(
                "a sequence whose clip {} shows a frame before {} s of its media",
                short.clip,
                still::seconds(short.end)
            )));
        }
        let plan = SequencePlan::new(&self.sequence, self.range, &ended)
            .map_err(|e| ToolError::new(codes::OUT_OF_RANGE, e.to_string()).at(arg))?;
        Ok(Frames { plan, ..self })
    }

    pub fn count(&self) -> u64 {
        self.plan.count()
    }

    pub fn rate(&self) -> FrameRate {
        self.plan.rate()
    }

    /// How long the render lasts.
    pub fn duration(&self) -> Time {
        self.plan.duration()
    }

    /// The output's width over its height.
    pub fn aspect(&self) -> f64 {
        let (w, h) = self.output.size();
        f64::from(w) / f64::from(h.max(1))
    }

    /// The media the frames show, in the order they first show it.
    pub fn media(&self) -> Vec<MediaId> {
        self.plan.media()
    }

    /// Where the render starts: for one clip at the sequence's start, the
    /// media time its first frame shows; else the sequence's time.
    pub fn start(&self) -> Time {
        match self.one {
            Some(one) => one.start,
            None => self.plan.sequence_time(0).unwrap_or(Time::ZERO),
        }
    }

    /// The frame on screen at `when` in the render (the last that starts
    /// at or before a time), or `None` past its end.
    pub fn at(&self, when: TimeSpec) -> Option<u64> {
        let n = match when {
            TimeSpec::Frame(n) => n,
            TimeSpec::Time(t) => {
                if t < Time::ZERO {
                    return None;
                }
                u64::try_from(self.rate().time_to_frame(t, Rounding::Floor).ok()?).ok()?
            }
        };
        (n < self.count()).then_some(n)
    }

    /// Frame `n`'s time in the render.
    pub fn shown(&self, n: u64) -> Time {
        self.plan.export_time(n).unwrap_or(Time::ZERO)
    }

    /// The media frame `n` shows and the time in it; `None` in a gap.
    pub fn source(&self, n: u64) -> Option<(MediaId, Time)> {
        let media = self.plan.shot(n)?.media()?;
        let t = self.plan.source_time(n).ok().flatten()?;
        Some((media, t))
    }

    /// The views frame `n` is rendered through at `size`: its clip's, at
    /// the media time it shows; none in a gap.
    pub fn views(&self, project: &Project, n: u64, size: (u32, u32)) -> FrameViews {
        let shown = self
            .plan
            .shot(n)
            .and_then(|s| s.clip())
            .and_then(|c| project.clip(c))
            .zip(self.plan.source_time(n).ok().flatten());
        let Some((clip, t)) = shown else {
            return FrameViews {
                size,
                views: Vec::new(),
                capped: false,
            };
        };
        frame_views_at(
            &clip.view,
            project.targets(),
            &self.output,
            size,
            t.to_secs_f64(),
            self.rate().frame_duration().to_secs_f64(),
            self.blur,
        )
    }
}

/// A gap's frame: black, at `size` in `depth`, as the export's gap is.
pub fn black(size: (u32, u32), depth: Depth) -> Image {
    let samples = 3 * size.0 as usize * size.1 as usize;
    Image {
        width: size.0,
        height: size.1,
        pixels: match depth {
            Depth::Eight => Pixels::Rgb8(vec![0; samples]),
            Depth::Sixteen => Pixels::Rgb16(vec![0; samples]),
            Depth::Linear => Pixels::LinearF32(vec![0.0; samples]),
        },
    }
}

/// Each media a render's frames show, open for stills.
#[derive(Debug)]
pub struct Renderers<'g> {
    open: Vec<(MediaId, Renderer<'g>)>,
}

impl<'g> Renderers<'g> {
    /// `media` of `loaded`, each opened by [`Renderer::open`].
    pub fn open(
        loaded: &Loaded,
        media: &[MediaId],
        arg: &str,
        gpu: &'g Gpu,
        stop: &still::Stop,
        warnings: &mut Vec<Warning>,
    ) -> Result<Renderers<'g>, Unopened> {
        let mut open = Vec::with_capacity(media.len());
        for &id in media {
            let file = loaded.file(id).ok_or_else(|| {
                Unopened::Refused(ToolError::internal(format!("media {id} isn't loaded")))
            })?;
            open.push((id, Renderer::open(file, arg, gpu, stop, warnings)?));
        }
        Ok(Renderers { open })
    }

    /// `frames` ended where each camera's pair ends ([`Frames::ended`],
    /// at `arg`), with every media they then show open: past a pair's end
    /// the frames show what lies under its clip, whose media may be one
    /// no frame showed before (and a pair that ends early in turn), so the
    /// media are opened (at `open_arg`) and the pairs ended again until
    /// every media shown is open, as the export sets them up.
    #[allow(clippy::too_many_arguments)]
    pub fn ended(
        &mut self,
        frames: Frames,
        loaded: &Loaded,
        open_arg: &str,
        arg: &str,
        gpu: &'g Gpu,
        stop: &still::Stop,
        warnings: &mut Vec<Warning>,
    ) -> Result<Frames, Unopened> {
        let mut frames = frames;
        loop {
            frames = frames
                .ended(&|m| self.end(m), arg)
                .map_err(Unopened::Refused)?;
            let missing: Vec<MediaId> = frames
                .media()
                .into_iter()
                .filter(|m| !self.open.iter().any(|(o, _)| o == m))
                .collect();
            if missing.is_empty() {
                return Ok(frames);
            }
            let more = Renderers::open(loaded, &missing, open_arg, gpu, stop, warnings)?;
            self.open.extend(more.open);
        }
    }

    /// Where media `id`'s camera's pair ends ([`Renderer::end`]).
    pub fn end(&self, id: MediaId) -> Option<Time> {
        self.open
            .iter()
            .find(|(m, _)| *m == id)
            .and_then(|(_, r)| r.end())
    }

    /// Media `id`'s renderer.
    pub fn get(&mut self, id: MediaId) -> Result<&mut Renderer<'g>, ToolError> {
        self.open
            .iter_mut()
            .find(|(m, _)| *m == id)
            .map(|(_, r)| r)
            .ok_or_else(|| ToolError::internal(format!("media {id} isn't open")))
    }
}

/// The export's filter on `gpu` (D49): anisotropic where it filters so.
pub fn filter(gpu: &Gpu) -> Filter {
    if gpu.caps.anisotropy {
        Filter::Anisotropic
    } else {
        Filter::Isotropic
    }
}

/// A project's media open for its frames: one picture, or a camera's
/// pair stitched by the project's source.
#[derive(Debug)]
pub struct Renderer<'g> {
    opened: Stills<'g>,
    filter: Filter,
    /// A pair's end and lens 0's info with it as its duration, which
    /// [`Renderer::info`] gives.
    pair: Option<(Option<Time>, VideoStreamInfo)>,
    /// The media's stabilisation (M4.8, design 4.3): `S` at each decoded
    /// frame's time turns its views; `None` at Off or where it can't be
    /// applied, which `open`'s `not_stabilized` warning says.
    stab: Option<Arc<Stabilizer>>,
}

/// What a [`Renderer`] decodes and renders.
#[derive(Debug)]
#[expect(clippy::large_enum_variant, reason = "one a call")]
enum Stills<'g> {
    /// An equirect source's stream, as one picture.
    One(Still<'g>),
    /// A dual-fisheye source's two lenses, stitched by its rig and gains
    /// ([`Still::open_project_pair`]).
    Pair(StillPair<'g>),
}

/// Why a [`Renderer`] didn't open: the media refused by name at the
/// caller's argument (`refuse`'s error, as it is), or a still's
/// failure, which the caller words.
#[derive(Debug)]
pub enum Unopened {
    Refused(ToolError),
    Failed(Failure),
}

impl From<Failure> for Unopened {
    fn from(f: Failure) -> Self {
        Unopened::Failed(f)
    }
}

/// A frame of the media decoded for [`Renderer::render`]: one stream's,
/// or both lenses' of a pair at one time.
#[derive(Debug, Clone)]
pub struct Decoded {
    /// The time the frame shows, in the media.
    pub shown: FrameTime,
    picture: Picture,
}

/// [`Decoded`]'s frames, as its [`Stills`] decoded them.
#[derive(Debug, Clone)]
enum Picture {
    One(still::Decoded),
    Pair(DecodedPair),
}

impl<'g> Renderer<'g> {
    /// `loaded`'s media opened for stills on `gpu`, after the export's
    /// refusals (`refuse`, at `arg`, the argument that names the
    /// project) of the file as probed: an equirect source's stream (the
    /// project's) as one picture, which is never checked for its tag
    /// (`still::Options::equirect`, for equirect sources only), and a
    /// dual-fisheye source's two lenses by the places its tracks name,
    /// stitched by its own rig and gains ([`Still::open_project_pair`]),
    /// or refused at `arg` as the export refuses it, before any seek, when
    /// the frame lock refuses its lenses.
    pub fn open(
        loaded: &MediaFile,
        arg: &str,
        gpu: &'g Gpu,
        stop: &still::Stop,
        warnings: &mut Vec<Warning>,
    ) -> Result<Renderer<'g>, Unopened> {
        let media = &loaded.media;
        let src = loaded.opened.source();
        let report = still::probe_report(src, stop)?;
        refuse(arg, media, &report).map_err(Unopened::Refused)?;
        let opened = match &media.source {
            Source::Equirect {} => {
                let opts = still::Options {
                    stream: Some(media.video.stream as usize),
                    equirect: true,
                    ..still::Options::default()
                };
                let probed = still::probed(report, &opts, stop, warnings)?;
                Stills::One(Still::open(src, &probed, Some(gpu), &opts, stop, warnings)?)
            }
            Source::DualFisheye(source) => Stills::Pair(
                Still::open_project_pair(
                    src,
                    &report,
                    Some(gpu),
                    &still::Options::default(),
                    source,
                    stop,
                    warnings,
                )
                .map_err(|e| match e {
                    PairUnopened::Refused(r) => Unopened::Refused(refused(arg, media.id, &r)),
                    PairUnopened::Failed(f) => Unopened::Failed(f),
                })?,
            ),
            // `refuse` refused it above.
            Source::EacPair(_) => {
                return Err(Unopened::Refused(refused(arg, media.id, &Refusal::EacPair)));
            }
        };
        // The media's caps, which `load` read, drawn in every still.
        let mut opened = opened;
        match &mut opened {
            Stills::One(s) => s.set_caps(&media.caps, loaded.caps.clone()),
            Stills::Pair(p) => p.set_caps(&media.caps, loaded.caps.clone()),
        }
        let pair = match &opened {
            Stills::One(_) => None,
            Stills::Pair(p) => {
                let end = spherecut_export::plan::pair_end([p.lens(0).info(), p.lens(1).info()])
                    .map(|(_, end)| end);
                let info = VideoStreamInfo {
                    duration: end.or(p.lens(0).info().duration),
                    ..p.lens(0).info().clone()
                };
                Some((end, info))
            }
        };
        // The media's block, as the export applies it: what can't be
        // applied is a warning, and the frames are drawn as at Off.
        let applied = spherecut_export::stabilize::applied(media);
        if let Some(w) = applied.warning {
            tracing::info!("mcp: {w}");
            warnings.push(Warning::new(NOT_STABILIZED, w));
        }
        Ok(Renderer {
            opened,
            filter: filter(gpu),
            pair,
            stab: applied.stab,
        })
    }

    /// Where a camera's pair ends, as the export and the player end it
    /// (`spherecut_export::plan::pair_end`): the earlier of its lenses'
    /// ends. `None` for one picture, whose frames end with the trim.
    pub fn end(&self) -> Option<Time> {
        self.pair.as_ref().and_then(|(end, _)| *end)
    }

    /// The media's frame at `t`, exactly: a pair's two lenses at one
    /// time.
    pub fn seek(&mut self, t: Time, warnings: &mut Vec<Warning>) -> Result<Decoded, Failure> {
        let when = TimeSpec::Time(t);
        Ok(match &mut self.opened {
            Stills::One(still) => {
                let d = still.seek(when, SeekMode::Exact, warnings)?;
                Decoded {
                    shown: d.shown,
                    picture: Picture::One(d),
                }
            }
            Stills::Pair(pair) => {
                let d = pair.seek(when, SeekMode::Exact, warnings)?;
                Decoded {
                    shown: d.shown,
                    picture: Picture::Pair(d),
                }
            }
        })
    }

    /// `decoded` through `views`, at their size, in `depth`: turned by
    /// the media's stabilisation at the decoded frame's own clip time
    /// (D109: `S⁻¹ · q`, every sub-view by the one `S`), as the export
    /// turns it.
    pub fn render(
        &mut self,
        decoded: &Decoded,
        views: &FrameViews,
        depth: Depth,
    ) -> Result<Image, Failure> {
        let look = still::Look {
            draw: still::Draw::View,
            filter: self.filter,
            depth,
        };
        let turned;
        let views = match &self.stab {
            Some(stab) => {
                let t = match &decoded.picture {
                    Picture::One(d) => d.frame.time,
                    Picture::Pair(d) => d.frames[0].time,
                };
                turned = views.clone().turned(stab.at_clip(t.to_secs_f64()));
                &turned
            }
            None => views,
        };
        match (&mut self.opened, &decoded.picture) {
            (Stills::One(still), Picture::One(d)) => {
                still.render(d, &views.views, views.size, look)
            }
            (Stills::Pair(pair), Picture::Pair(d)) => {
                pair.render(d, &views.views, views.size, look)
            }
            _ => Err(still::failure(
                codes::INTERNAL,
                "a frame decoded by another renderer",
            )),
        }
    }

    /// The stream the times are read on: the media's, or a pair's track
    /// 0, whose timing the clip follows, with the pair's end as its
    /// duration ([`Renderer::end`]), so that a time past it is said to be
    /// past the pair's end, not lens 0's.
    pub fn info(&self) -> &VideoStreamInfo {
        match (&self.opened, &self.pair) {
            (_, Some((_, info))) => info,
            (Stills::One(still), None) => still.info(),
            (Stills::Pair(pair), None) => pair.lens(0).info(),
        }
    }
}
