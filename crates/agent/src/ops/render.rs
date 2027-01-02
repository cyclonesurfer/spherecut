//! `render` (a2-plan 5.1): a project's sequence checked as its export
//! would be, then queued as a job, answering within a second with
//! nothing rendered yet; `job` ([`super::job`]) follows it.
//!
//! The checks, in order: the project (from any root) and each media its
//! sequence uses (m5-plan 4, M5.2), there beneath the roots and the same
//! file, and not one the export refuses (`sequence::refuse`: an EAC
//! pair, an equirect source of a camera's pair, a camera the table
//! refuses; and `sequence::refuse_lock`, a camera's pair whose lenses the
//! frame lock refuses); the output's folder beneath the write root, with
//! nothing at the name and no render waiting to write it; the range
//! within the trim (one clip at the sequence's start, in its file's
//! time) or the sequence (any other, in its time), or without one the
//! sequence's saved In and Out (M5.9, D130), held to its end; the preset, frames
//! and encoder as [`spherecut_export::prepare`] finds them; and room on
//! the output's disk. The job then holds the media and the folder by
//! descriptor, so the export reads and writes what was checked (5.3).

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};
use spherecut_core::Time;
use spherecut_core::fs::free_space;
use spherecut_core::project::{Aspect, CapMode, Edit, Output, Range as Span};
use spherecut_export::{ExportError, ExportJob};
use spherecut_render::caps::Pole;

use super::Ctx;
use super::check::Target;
use super::look::{self, TimeArg};
use super::project::{at, time};
use super::sequence;
use crate::error::{ToolError, codes};
use crate::jobs::{Jobs, Render};
use crate::text;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub project: PathBuf,
    pub output: PathBuf,
    pub range: Option<Range>,
    #[serde(default)]
    pub draft: bool,
}

/// Part of the render: of the trim, in the clip's file time, for one
/// clip at the sequence's start; else of the sequence, in its time.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub from: Option<TimeArg>,
    pub to: Option<TimeArg>,
}

pub fn run(req: Request, cx: &Ctx, jobs: &Jobs) -> Result<Value, ToolError> {
    cx.call.check()?;
    let loaded = sequence::load(cx, "project", &req.project)?;
    // What the export refuses of each file whose picture it shows,
    // refused by name before any job: one probe more of every such file
    // (M3 plan 14's Q2). A file heard only is never refused for its
    // picture.
    let shown = spherecut_export::plan::shown_media(loaded.project.the_sequence());
    for file in loaded.media.iter().filter(|f| shown.contains(&f.media.id)) {
        let report = super::check::media_report(file, cx)?;
        sequence::refuse("project", &file.media, &report)?;
        sequence::refuse_lock("project", file, &report, cx)?;
    }
    let sequence::Loaded { project, media } = loaded;
    cx.call.check()?;

    if !is_mp4(&req.output) {
        return Err(
            ToolError::new(codes::BAD_ARGUMENT, "isn't an .mp4 file's name")
                .at("output")
                .valid("a new file ending in .mp4"),
        );
    }
    let out = cx.roots.output("output", &req.output)?;

    // The part of the sequence the export takes, in its time: without a
    // range, the sequence's saved In and Out (M5.9, D130), as the
    // window's Export takes them, or all of it.
    let saved = req.range.is_none() && !project.the_sequence().range.is_empty();
    let span = match (&req.range, project.single_clip("")) {
        (None, _) if saved => match project.the_sequence().marked() {
            Some(r) => Some(r),
            None => {
                return Err(ToolError::new(
                    codes::OUT_OF_RANGE,
                    "the sequence's saved In is at or past its end, so it marks nothing",
                )
                .at("range")
                .next(
                    "give a range ({} renders all of it), or move or clear the saved one with \
                       edit's set_range",
                ));
            }
        },
        (None, _) => None,
        (Some(r), Ok(clip)) => {
            let rate = media
                .iter()
                .find(|f| f.media.id == clip.media)
                .map_or(project.the_sequence().rate, |f| f.media.video.rate);
            let trim = clip.source;
            let (from, to) = range(r, trim.start, trim.end, rate, Whole::Trim)?;
            let into = |t: Time| {
                t.checked_sub(trim.start)
                    .map_err(|e| ToolError::internal(format!("the range: {e}")))
            };
            Some(Span {
                start: into(from)?,
                end: into(to)?,
            })
        }
        (Some(r), Err(_)) => {
            let sequence = project.the_sequence();
            let (from, to) = range(
                r,
                Time::ZERO,
                sequence.end(),
                sequence.rate,
                Whole::Sequence,
            )?;
            Some(Span {
                start: from,
                end: to,
            })
        }
    };
    // The export's thread reads each media and cap patch through the
    // descriptor `load` opened, by its `/proc` path (M3.20): the render's
    // own copy of the project holds those paths.
    let mut project = project;
    for file in &media {
        if !file.patches.iter().any(Option::is_some) {
            continue;
        }
        let mut caps = file.media.caps.clone();
        for (pole, opened) in Pole::ALL.into_iter().zip(&file.patches) {
            let cap = match pole {
                Pole::Nadir => caps.nadir.as_deref_mut(),
                Pole::Zenith => caps.zenith.as_deref_mut(),
            };
            if let (Some(opened), Some(cap)) = (opened, cap)
                && let CapMode::Patch { path, .. } = &mut cap.mode
            {
                *path = opened.proc_path().to_path_buf();
            }
        }
        project
            .apply(&[Edit::SetCaps {
                media: file.media.id,
                caps,
            }])
            .map_err(|e| ToolError::internal(format!("reading the caps' patches: {e}")))?;
    }
    let target = target_of(&project.the_sequence().output);
    let project = project.reading_media_from(|m| {
        media
            .iter()
            .find(|f| f.media.id == m.id)
            .map_or_else(|| m.path.clone(), |f| f.opened.proc_path().to_path_buf())
    });

    let gpu = look::gpu()?;
    let mut job = ExportJob::new(project, out.exact(), (*gpu).clone());
    job.exact = true;
    job.draft = req.draft;
    job.range = span;
    let prepared = spherecut_export::prepare(&job).map_err(|e| prepare_error(&e))?;
    let needed = spherecut_export::needed_bytes(&job, &prepared).map_err(|e| prepare_error(&e))?;
    let mut warnings = Vec::new();
    if let Some(w) = room(out.path(), needed, free_space(out.dir()))? {
        warnings.push(w);
    }
    cx.call.check()?;

    let frames = prepared.plan.count();
    let duration = prepared.plan.duration();
    let size = if req.draft {
        prepared.preset.draft_size()
    } else {
        prepared.preset.size()
    };
    let encoder = prepared.encoder();
    let output = out.path().to_path_buf();
    let folder_named = output.parent().map(Path::to_path_buf).unwrap_or_default();
    // The export's words name the media by the path it read, which the
    // job's turn into "the project's media 1", never the path the project
    // recorded (F051).
    let mut paths = vec![
        (out.exact(), output.clone()),
        (out.dir().to_path_buf(), folder_named),
    ];
    let mut held = Vec::new();
    for file in media {
        let id = file.media.id;
        paths.push((
            file.opened.proc_path().to_path_buf(),
            PathBuf::from(sequence::media_named(id)),
        ));
        for (pole, opened) in Pole::ALL.into_iter().zip(&file.patches) {
            if let Some(o) = opened {
                paths.push((
                    o.proc_path().to_path_buf(),
                    PathBuf::from(sequence::patch_named(id, pole)),
                ));
            }
        }
        held.push(file.opened);
        held.extend(file.patches.into_iter().flatten());
    }
    let (id, ahead) = jobs.submit(
        output.clone(),
        Render {
            export: job,
            folder: out,
            media: held,
            paths,
            frames,
            encoder,
            target,
        },
    )?;
    let mut v = json!({
        "job": id,
        "output": text::field(&output.to_string_lossy()),
        "frames": frames,
        "duration": time(duration),
        "size": [size.0, size.1],
        "draft": req.draft,
        "encoder": encoder,
        "estimate_bytes": needed / 2,
        "ahead": ahead,
    });
    if let Some(r) = span {
        // The part rendered, in the sequence's time, and whether it is
        // the saved In and Out.
        v["range"] = json!({"from": time(r.start), "to": time(r.end), "saved": saved});
    }
    if !warnings.is_empty() {
        v["warnings"] = json!(warnings);
    }
    Ok(v)
}

/// Whether `path` names an MP4: the export writes no other kind.
fn is_mp4(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
}

/// What a render's `range` is part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whole {
    /// The one clip's trim, in its file's time.
    Trim,
    /// A longer sequence, in its time.
    Sequence,
}

/// `range` within `start`..`end` (the trim, or the sequence), at `rate`
/// (the clip's, or the sequence's): from and to default to the ends.
fn range(
    r: &Range,
    start: Time,
    end: Time,
    rate: spherecut_core::FrameRate,
    whole: Whole,
) -> Result<(Time, Time), ToolError> {
    let from = r
        .from
        .as_ref()
        .map(|t| at("range.from", t, Some(rate)))
        .transpose()?
        .unwrap_or(start);
    let to =
        r.to.as_ref()
            .map(|t| at("range.to", t, Some(rate)))
            .transpose()?
            .unwrap_or(end);
    let (what, outside) = match whole {
        Whole::Trim => ("the trim", "is outside the clip's trim"),
        Whole::Sequence => ("the sequence", "is outside the sequence"),
    };
    let valid = || format!("from {} to {} s, {what}", seconds(start), seconds(end));
    for (arg, t) in [("range.from", from), ("range.to", to)] {
        if t < start || t > end {
            let e = ToolError::new(codes::OUT_OF_RANGE, outside)
                .at(arg)
                .valid(valid());
            return Err(match whole {
                Whole::Trim => e.next("set the trim with edit first to render past it"),
                Whole::Sequence => e,
            });
        }
    }
    if from >= to {
        return Err(
            ToolError::new(codes::OUT_OF_RANGE, "ends where it starts, or before")
                .at("range.to")
                .valid(valid()),
        );
    }
    Ok((from, to))
}

fn seconds(t: Time) -> String {
    let s = format!("{:.3}", t.to_secs_f64());
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The target a render's output fits, for `job`'s check: a 360 upload
/// for the whole sphere, flat 16:9 and vertical by their shapes, and the
/// rules alone for 1:1 and 4:5 (D46).
fn target_of(o: &Output) -> Option<Target> {
    match o {
        Output::Equirect { .. } => Some(Target::Youtube360),
        Output::Flat {
            aspect: Aspect::Wide,
            ..
        } => Some(Target::Flat16x9),
        Output::Flat {
            aspect: Aspect::Portrait,
            ..
        } => Some(Target::Vertical),
        Output::Flat { .. } => None,
    }
}

/// [`spherecut_export::prepare`]'s refusal: D51's codes.
pub(crate) fn prepare_error(e: &ExportError) -> ToolError {
    let err = ToolError::new(e.code(), e.to_string()).at("project");
    match e {
        ExportError::Invalid(_) => {
            err.next("read the project's sequence part: its output and trim decide the export")
        }
        ExportError::NoEncoder(_) => {
            err.next("choose another codec with edit's set_export, or ask the user to install it")
        }
        _ => err,
    }
}

/// Err `no_space` when the folder has less than `needed` free, with both
/// numbers; a warning when it couldn't say, as the export's own check
/// gives.
fn room(
    output: &Path,
    needed: u64,
    free: std::io::Result<u64>,
) -> Result<Option<Value>, ToolError> {
    let folder = output
        .parent()
        .map(|p| text::field(&p.to_string_lossy()))
        .unwrap_or_default();
    match free {
        Ok(free) if free < needed => Err(ToolError::new(
            codes::NO_SPACE,
            format!(
                "{folder} has {free} bytes free, and the render may need {needed}: two copies \
                 of the file at its preset's highest bitrate are on the disk while it finishes"
            ),
        )
        .at("output")
        .next("free some space there, render a shorter range or a draft, or render elsewhere")),
        Ok(_) => Ok(None),
        Err(e) => Ok(Some(json!({
            "code": "free_space_unknown",
            "message": format!("{folder} couldn't say how much room it has ({e}), so it wasn't checked"),
        }))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_without_room_is_refused_with_both_numbers() {
        let out = Path::new("/w/out/a.mp4");
        let e = room(out, 2_000, Ok(1_999)).unwrap_err();
        assert_eq!(e.code, codes::NO_SPACE);
        assert_eq!(e.argument.as_deref(), Some("output"));
        assert!(e.message.contains("1999 bytes free"), "{}", e.message);
        assert!(e.message.contains("need 2000"), "{}", e.message);
        assert!(e.message.starts_with("/w/out "), "{}", e.message);
        assert_eq!(room(out, 2_000, Ok(2_000)), Ok(None));
        let unknown = room(out, 2_000, Err(std::io::Error::from_raw_os_error(38)))
            .unwrap()
            .unwrap();
        assert_eq!(unknown["code"], "free_space_unknown");
    }

    #[test]
    fn a_range_is_inside_the_trim_or_the_sequence() {
        let rate = spherecut_core::FrameRate::FPS_30;
        let s = |x: i64| Time::from_secs(x);
        let t = |x: &str| Some(TimeArg::Text(x.into()));
        let r = |from, to| Range { from, to };
        let trim = Whole::Trim;
        assert_eq!(
            range(&r(None, None), s(1), s(3), rate, trim),
            Ok((s(1), s(3)))
        );
        assert_eq!(
            range(&r(t("1.5"), t("60f")), s(1), s(3), rate, trim),
            Ok((
                Time::seconds(spherecut_core::Rational::new(3, 2).unwrap()),
                s(2)
            ))
        );
        for (from, to, arg) in [
            (t("0.5"), None, "range.from"),
            (None, t("3.1"), "range.to"),
            (t("2"), t("2"), "range.to"),
            (t("2.5"), t("2"), "range.to"),
        ] {
            let e = range(&r(from, to), s(1), s(3), rate, trim).unwrap_err();
            assert_eq!(e.code, codes::OUT_OF_RANGE);
            assert_eq!(e.argument.as_deref(), Some(arg));
            assert_eq!(e.valid.as_deref(), Some("from 1 to 3 s, the trim"));
        }
        // A longer sequence's range is of the sequence, in its time.
        let e = range(&r(None, t("7")), s(0), s(6), rate, Whole::Sequence).unwrap_err();
        assert_eq!(e.message, "is outside the sequence");
        assert_eq!(e.valid.as_deref(), Some("from 0 to 6 s, the sequence"));
    }

    #[test]
    fn each_output_fits_its_target() {
        use spherecut_core::project::Orientation;
        let flat = |aspect| Output::Flat {
            aspect,
            short_side: 1080,
        };
        assert_eq!(
            target_of(&Output::Equirect {
                width: 3840,
                orientation: Orientation::IDENTITY
            }),
            Some(Target::Youtube360)
        );
        assert_eq!(target_of(&flat(Aspect::Wide)), Some(Target::Flat16x9));
        assert_eq!(target_of(&flat(Aspect::Portrait)), Some(Target::Vertical));
        assert_eq!(target_of(&flat(Aspect::Square)), None);
        assert_eq!(target_of(&flat(Aspect::Tall)), None);
    }

    #[test]
    fn only_mp4_is_rendered() {
        assert!(is_mp4(Path::new("a/b.mp4")));
        assert!(is_mp4(Path::new("B.MP4")));
        assert!(!is_mp4(Path::new("b.mov")));
        assert!(!is_mp4(Path::new("mp4")));
    }
}
