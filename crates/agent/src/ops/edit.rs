//! `edit` and `undo` (a2-plan 4.3 and 4.4), and the wire forms of edits
//! (4.1): A1's times in the fields named `at`, `start` and `end`, frames
//! at the rate of the time's own axis, `add_media` by path, and
//! `apply_profile`, a stitch profile read by path (M3 plan 14 and 17).

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::fs::File;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Map, Value, json};
use spherecut_camera::profile::{self, OtherCalibration, ProfileError};
use spherecut_core::project::Gains;
use spherecut_core::project::{
    AnyKey, AnyKeys, ClipId, Code, DualFisheye, Edit, EditError, Fingerprint, Kept, Key, MarkerId,
    Media, MediaId, MediaVideo, Origin, Problem, Project, Source, StabilizeMode, TargetId, file,
    relink,
};
use spherecut_core::{FrameRate, Time};
use spherecut_media::motion::{self, MotionError};
use spherecut_render::caps::{MAX_PATCH_BYTES, MAX_PATCH_SIDE, PatchError, Pole, load_patch};
use spherecut_sphere::rig::{Binding, Status};

use super::Ctx;
use super::look::{self, TimeArg};
use super::project::{
    self as proj, Writing, folder_error, history_of, next_step, probe_media, refusal,
};
use super::sequence::media_file;
use super::timeline;
use crate::contract::Warning;
use crate::error::{ToolError, codes};
use crate::jobs::Analysis;
use crate::jobs::Jobs;
use crate::limits::{EDITS_PER_CALL, LABEL_CHARS, PROJECT_EDITS_PER_CALL};
use crate::{still, text};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub file: PathBuf,
    pub edits: Vec<Value>,
    pub label: Option<String>,
    #[serde(default)]
    pub dry_run: bool,
    pub if_revision: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UndoRequest {
    pub file: PathBuf,
    #[serde(default)]
    pub redo: bool,
    pub if_revision: Option<u64>,
}

/// The most ids a result lists for one edit; past it, the count.
const IDS_LISTED: usize = 50;

/// The most characters a result's `ids` take: past it, the wire edits
/// left are counted (`ids_left_out`), so that a call of many operations,
/// each of which may add a clip on every track, keeps its result within
/// `RESULT_CHARS`. Room for `EDITS_PER_CALL` edits of one id each (some
/// 26 characters an entry), as every call listed them before M5.3.
const IDS_CHARS: usize = 28_000;

/// The most characters a result's `clamped` takes, past which the clamps
/// left are counted (`clamped_left_out`): what `IDS_CHARS` leaves of
/// `RESULT_CHARS` for it, with room for the rest of the result.
const CLAMPS_CHARS: usize = 4_000;

/// `edit`: `jobs` is the server's, where an exposure match runs as a job
/// (D72), and `None` for a call that ends with its call (`spherecut
/// call`), which refuses one.
pub fn run(req: Request, cx: &Ctx, jobs: Option<&Jobs>) -> Result<Value, ToolError> {
    cx.call.check()?;
    if req.edits.is_empty() {
        return Err(ToolError::new(codes::BAD_ARGUMENT, "is empty").at("edits"));
    }
    if req.edits.len() > EDITS_PER_CALL {
        return Err(ToolError::new(
            codes::OUT_OF_RANGE,
            format!(
                "{} edits, past the {EDITS_PER_CALL} a call may make",
                req.edits.len()
            ),
        )
        .at("edits")
        .next("a view path of many points is one set_view_path edit"));
    }
    let label = req.label.as_deref().and_then(label);
    let Writing {
        folder,
        name,
        loaded,
        lock,
    } = proj::open(&req.file, !req.dry_run, cx)?;
    let mut project = loaded.project;
    stale(project.revision(), req.if_revision)?;
    // What each wire edit was, before the expansion takes them: which were
    // apply_profile, whose core edit is a set_stitch or a set_source, for
    // the default label and a refusal's op, and the media each names, for
    // a geometry profile's rule of no other edit of its media (`alone`),
    // which set_caps doesn't name: its caps sit on the media, not in the
    // source the profile's set_source replaces, nor does an insert or an
    // overwrite, which lays a clip of its media and leaves the media as
    // it is. Each is by the wire edit's index; a wire edit becomes a list
    // of core edits (one, or an operation's plan), kept apart below.
    let profiled: Vec<bool> = req
        .edits
        .iter()
        .map(|v| v.get("op").and_then(Value::as_str) == Some(APPLY_PROFILE))
        .collect();
    let named: Vec<Option<u64>> = req
        .edits
        .iter()
        .map(|v| match v.get("op").and_then(Value::as_str) {
            Some("set_caps") => None,
            op if timeline::operation(op).is_some() => None,
            _ => v.get("media").and_then(Value::as_u64),
        })
        .collect();
    // The wire edits whose set_stitch has gains {"mode": "auto"} alone:
    // each an exposure match, measured as a job (D72) after the call has
    // saved; refused here, in a dry run too, where a call can't run one.
    let autos: Vec<usize> = req
        .edits
        .iter()
        .enumerate()
        .filter(|(_, v)| {
            v.get("op").and_then(Value::as_str) == Some("set_stitch")
                && v.get("gains").is_some_and(bare_auto)
        })
        .map(|(i, _)| i)
        .collect();
    autos_refused(&req.edits, &autos, &named, jobs.is_some())?;
    // The op each wire edit was, as the agent sent it: an operation's
    // name, apply_profile, or the one core edit's op; filled in as the
    // edits are expanded.
    let mut wire_ops: Vec<&'static str> = Vec::with_capacity(req.edits.len());
    // A core edit's refusal of wire edit `e.index`, read as the op the
    // agent sent: an applied stitch profile's as apply_profile, an
    // operation's as the operation.
    let refused = |wire_ops: &[&'static str], mut e: EditError| {
        if profiled.get(e.index).copied().unwrap_or(false) {
            e.op = APPLY_PROFILE;
        } else if let Some(op) = wire_ops
            .get(e.index)
            .and_then(|o| timeline::operation(Some(o)))
        {
            e.op = op;
        }
        bad_edit(e)
    };
    let mut doubts = Doubts::default();
    // Each edit is expanded against the project the call's earlier edits
    // leave, on a scratch copy, so that a merge (`set_stabilize`) merges
    // onto the block an earlier edit of the call set (design 3.6). So
    // `add_media`, `set_source` and `apply_profile` expand against the
    // media the call's earlier edits added or set, too.
    // A core refusal on the scratch copy is kept, and the scratch left as
    // it was, while the rest are expanded; it is given after the checks
    // below, in the order the record's own refusal came before the
    // scratch (an expansion's error, `alone`, the Auto edit's media).
    // An operation (M5.3) is planned on the scratch copy too, as the
    // window plans one on its document (D121), so it sees what the call's
    // earlier edits did; core's refusal of its plan, or a plan that
    // changes nothing, is its refusal at edits[i]. Once an earlier edit
    // is refused the scratch isn't what a later operation would be
    // planned on, so a later one is read (its form's and times' errors
    // come first, as any expansion's do) but not planned.
    let mut scratch = project.clone();
    let mut expanded: Vec<Vec<Edit>> = Vec::with_capacity(req.edits.len());
    let mut leads: Vec<usize> = Vec::with_capacity(req.edits.len());
    let mut clamps: Vec<(usize, Time)> = Vec::new();
    let mut applied = None;
    let mut made_edits = 0usize;
    for (i, v) in req.edits.into_iter().enumerate() {
        // The call's time is checked between edits: a long call's worker
        // stops at its deadline and lets the project go.
        cx.call.check()?;
        let op = timeline::operation(v.get("op").and_then(Value::as_str));
        let (list, lead) = match op {
            Some(op) => {
                wire_ops.push(op);
                let asked = timeline::read(i, op, v, &scratch)?;
                let planned = if applied.is_some() {
                    None
                } else {
                    match asked.plan(i, &scratch) {
                        Ok(p) => Some(p),
                        Err(e) => {
                            applied = Some(refused(&wire_ops, e));
                            None
                        }
                    }
                };
                match planned {
                    Some(p) => {
                        if p.clamped != Time::ZERO {
                            clamps.push((i, p.clamped));
                        }
                        (p.edits, asked.lead())
                    }
                    None => (Vec::new(), 0),
                }
            }
            None => {
                let e = edit(i, v, &scratch, folder.path(), cx, &mut doubts)?;
                wire_ops.push(if profiled.get(i).copied().unwrap_or(false) {
                    APPLY_PROFILE
                } else {
                    e.op()
                });
                (vec![e], 0)
            }
        };
        made_edits += list.len();
        if made_edits > PROJECT_EDITS_PER_CALL {
            return Err(ToolError::new(
                codes::OUT_OF_RANGE,
                format!(
                    "the call's edits up to this one make {made_edits} changes to the project, \
                     past the {PROJECT_EDITS_PER_CALL} a call may make"
                ),
            )
            .at(format!("edits[{i}]"))
            .next("nothing was saved; make the operations in calls of their own"));
        }
        if applied.is_none()
            && let Err(err) = scratch.apply(&list)
        {
            applied = Some(refused(&wire_ops, EditError { index: i, ..err }));
        }
        expanded.push(list);
        leads.push(lead);
    }
    drop(scratch);
    alone(&expanded, &profiled, &named)?;
    // The Auto edit's media file, opened and checked now, in a dry run
    // too, and held for the job; and, unless a dry run, its place in the
    // queue, given back if anything below refuses. Its media is one the
    // project holds as the call found it: one an earlier edit of the call
    // adds would take the step with no job.
    let auto = autos
        .first()
        .and_then(|&i| Some((i, named.get(i).copied().flatten()?)));
    let auto = match auto {
        Some((i, m)) => match project.media_by_id(MediaId(m)) {
            Some(media) => Some((m, media_file(cx, &format!("edits[{i}]"), media)?)),
            None => {
                return Err(ToolError::new(
                    codes::BAD_ARGUMENT,
                    format!(
                        "media {m} isn't in the project as the call found it, and \
                         {{\"mode\": \"auto\"}} measures a media the project holds already"
                    ),
                )
                .at(format!("edits[{i}].gains"))
                .next(
                    "nothing was saved; add the media first, then match its exposure in a call \
                     of its own",
                ));
            }
        },
        None => None,
    };
    if let Some(e) = applied {
        return Err(e);
    }
    let reservation = match (auto.is_some() && !req.dry_run, jobs) {
        (true, Some(jobs)) => Some(jobs.reserve()?),
        _ => None,
    };
    cx.call.check()?;
    let (mut history, reset) = history_of(loaded.history);
    let before = project.clone();
    let label = label.unwrap_or_else(|| default_label(&wire_ops));
    let origin = Origin::Agent {
        name: cx.call.client().to_owned(),
    };
    // The call's core edits in order, and each wire edit's place among
    // them: core's record names the core edit it refuses, which is read
    // back as its wire edit.
    let spans: Vec<usize> = expanded.iter().map(Vec::len).collect();
    let edits: Vec<Edit> = expanded.into_iter().flatten().collect();
    let step = history
        .record(&mut project, label, origin, &edits)
        .map_err(|e| {
            let index = wire_index(&spans, e.index);
            refused(&wire_ops, EditError { index, ..e })
        })?;
    let (ids, ids_left_out) = made(&step.edits, &spans, &leads);
    let mut out = json!({
        "revision": project.revision(),
        "label": text::field(&step.label),
        "ids": ids,
    });
    if ids_left_out > 0 {
        out["ids_left_out"] = json!(ids_left_out);
    }
    let (clamped, clamped_left_out) = clamps_listed(&clamps);
    if !clamped.is_empty() {
        out["clamped"] = json!(clamped);
    }
    if clamped_left_out > 0 {
        out["clamped_left_out"] = json!(clamped_left_out);
    }
    // A clip an operation added or moved, trimmed or cut is left out of
    // the warning: keys and markers stay in the file's time through a
    // cut, a trim or a slip, and a split copies the whole clip's to both
    // halves (D120, D121), so that a later trim shows them again.
    let touched = touched_by(&step.edits, &spans, &wire_ops);
    let mut warnings = doubts.said;
    warnings.extend(outside_trim(&before, &project, &touched));
    warnings.extend(marks_unused(&project, &step.edits));
    if reset {
        out["history_reset"] = json!(true);
    }
    if req.dry_run {
        out["dry_run"] = json!(true);
    } else {
        let saved = folder
            .save(&name, &project, &history, Some(&loaded.identity))
            .map_err(|e| folder_error("file", e))?;
        if saved.dropped > 0 {
            out["history_dropped"] = json!(saved.dropped);
        }
        if let Some(why) = &saved.flush_error {
            warnings.push(proj::not_flushed(why));
        }
        drop(lock);
        // The exposure match, measured on the server's worker from the
        // project as saved, where the media is a camera's pair still, as
        // core's record and the refusals above leave it.
        if let (Some(jobs), Some(reservation), Some((m, opened))) = (jobs, reservation, auto) {
            let media = project.media_by_id(MediaId(m));
            if let Some((Source::DualFisheye(then), fingerprint)) =
                media.map(|x| (&x.source, &x.fingerprint))
            {
                let id = jobs.submit_analysis(
                    reservation,
                    Analysis {
                        folder,
                        name,
                        file: req.file.clone(),
                        media: MediaId(m),
                        opened,
                        fingerprint: fingerprint.clone(),
                        then: (**then).clone(),
                        client: cx.call.client().to_owned(),
                    },
                );
                out["job"] = json!(id);
            }
        }
        out["undo"] = match saved.history_error {
            Some(e) => {
                warnings.push(Warning::new(
                    "history_not_saved",
                    format!(
                        "the project was saved, its history wasn't ({e}): undo can't take it back"
                    ),
                ));
                unsaved_history()
            }
            None => next_step(&Kept::Kept(history), false, project.revision()),
        };
    }
    if !warnings.is_empty() {
        out["warnings"] = json!(warnings);
    }
    Ok(out)
}

pub fn undo(req: UndoRequest, cx: &Ctx) -> Result<Value, ToolError> {
    cx.call.check()?;
    let Writing {
        folder,
        name,
        loaded,
        lock,
    } = proj::open(&req.file, true, cx)?;
    let mut project = loaded.project;
    let revision = project.revision();
    stale(revision, req.if_revision)?;
    let (what, done) = if req.redo {
        ("redo", "redone")
    } else {
        ("undo", "undone")
    };
    if let Some((code, why)) = refusal(&loaded.history, req.redo, revision) {
        let e = ToolError::new(code, why).at("file");
        return Err(match code {
            codes::NOT_TOP => e.next(format!(
                "ask the user to {what} it in Spherecut's window, or make an edit that changes it"
            )),
            codes::STALE_REVISION => {
                e.next("read the project again with project and edit it: undo can't go past this")
            }
            _ => e,
        });
    }
    let Kept::Kept(mut history) = loaded.history else {
        return Err(ToolError::internal("a history refusal didn't refuse"));
    };
    let stepped = if req.redo {
        history.redo(&mut project)
    } else {
        history.undo(&mut project)
    };
    let label = match stepped {
        Ok(Some(step)) => step.label.clone(),
        Ok(None) => return Err(ToolError::internal(format!("nothing to {what} after all"))),
        Err(e) => {
            return Err(ToolError::new(
                codes::STALE_REVISION,
                format!("the step no longer applies to the project: {}", e.problem),
            )
            .at("file"));
        }
    };
    let saved = folder
        .save(&name, &project, &history, Some(&loaded.identity))
        .map_err(|e| folder_error("file", e))?;
    drop(lock);
    let revision = project.revision();
    let kept = Kept::Kept(history);
    let mut out = json!({
        "revision": revision,
        done: text::field(&label),
        "undo": next_step(&kept, false, revision),
        "redo": next_step(&kept, true, revision),
    });
    let mut warnings = Vec::new();
    if let Some(e) = saved.history_error {
        out["undo"] = unsaved_history();
        out["redo"] = unsaved_history();
        warnings.push(Warning::new(
            "history_not_saved",
            format!("the project was saved, its history wasn't: {e}"),
        ));
    }
    if let Some(why) = &saved.flush_error {
        warnings.push(proj::not_flushed(why));
    }
    if !warnings.is_empty() {
        out["warnings"] = json!(warnings);
    }
    Ok(out)
}

/// `undo` and `redo` in a result whose history wasn't saved: the file
/// beside the project reads as stale now.
fn unsaved_history() -> Value {
    json!({
        "agent_may": false,
        "why_not": codes::STALE_REVISION,
        "message": "the history wasn't saved with the project, so undo can't go back from here",
    })
}

/// Refused `stale_revision` unless the project is at `want`.
fn stale(revision: u64, want: Option<u64>) -> Result<(), ToolError> {
    match want {
        Some(w) if w != revision => Err(ToolError::new(
            codes::STALE_REVISION,
            format!("the project is at revision {revision}, not {w}"),
        )
        .at("if_revision")
        .next("read it again with project, then decide the edit again")),
        _ => Ok(()),
    }
}

/// A label as the user's Edit menu shows it: control characters as
/// spaces, at most [`LABEL_CHARS`]; none when nothing is left.
fn label(s: &str) -> Option<String> {
    let clean: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(LABEL_CHARS)
        .collect();
    let clean = clean.trim();
    (!clean.is_empty()).then(|| clean.to_owned())
}

/// The first op's name as words ("Set trim", "Apply profile"), or "N
/// edits": `ops` are the wire edits' ops, since an `apply_profile`'s core
/// edit is a `set_stitch` or a `set_source`.
fn default_label(ops: &[&str]) -> String {
    match ops {
        [one] => {
            let words = one.replace('_', " ");
            let mut c = words.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        }
        many => format!("{} edits", many.len()),
    }
}

pub(crate) fn bad_edit(e: EditError) -> ToolError {
    ToolError::new(
        codes::BAD_EDIT,
        format!(
            "{} refused, {}: {}",
            e.op, e.problem.code, e.problem.message
        ),
    )
    .at(format!("edits[{}]", e.index))
    .next("nothing was saved; fix this edit and send them all again")
}

/// What expanding a call's edits found to warn of.
#[derive(Default)]
struct Doubts {
    /// The warnings, in the edits' order.
    said: Vec<Warning>,
    /// The media whose IMU [`no_imu`] has looked for in this call: once
    /// each, since each look hashes the file's first MiB.
    imu_looked: HashSet<MediaId>,
}

/// Edit `i` as the agent wrote it, as an `Edit`, against `project` as the
/// call's earlier edits left it: `apply_profile` read from its stitch
/// profile ([`apply_profile`]); `add_media` probed by its path and named
/// for the project's folder, named `near`; `set_source`'s camera form made
/// whole from the media's file, and a whole `dual_fisheye` source checked
/// against what that file holds; `set_stabilize`'s fields merged onto the
/// media's block ([`stabilize_form`]) and `no_imu` said of it, once a
/// call for each media; the rest through [`wire`].
fn edit(
    i: usize,
    v: Value,
    project: &Project,
    near: &Path,
    cx: &Ctx,
    doubts: &mut Doubts,
) -> Result<Edit, ToolError> {
    let arg = format!("edits[{i}]");
    if v.get("op").and_then(Value::as_str) == Some(APPLY_PROFILE) {
        return apply_profile(i, v, project, cx, &mut doubts.said);
    }
    if v.get("op").and_then(Value::as_str) == Some("add_media") {
        let path = match v.as_object() {
            Some(m) if m.len() == 2 => m.get("path").and_then(Value::as_str),
            _ => None,
        };
        let Some(path) = path else {
            return Err(ToolError::new(
                codes::BAD_ARGUMENT,
                "add_media takes a path and nothing else: the video is probed for the rest",
            )
            .at(arg)
            .valid(r#"{"op": "add_media", "path": "clips/b.mp4"}"#));
        };
        let media = probe_media(
            &format!("{arg}.path"),
            Path::new(path),
            near,
            cx,
            &mut doubts.said,
        )?;
        return Ok(Edit::AddMedia { media });
    }
    if v.get("op").and_then(Value::as_str) == Some(SET_MEDIA_PATH) {
        return media_path_form(i, v, project, near, cx, &mut doubts.said);
    }
    if v.get("op").and_then(Value::as_str) == Some("set_source") {
        match v.pointer("/source/kind").and_then(Value::as_str) {
            Some("camera") => return camera_form(i, v, project, cx),
            Some("dual_fisheye") => {
                let e = wire(&arg, v, project)?;
                if let Edit::SetSource {
                    media,
                    source: Source::DualFisheye(d),
                } = &e
                {
                    files_source(i, *media, d, project, cx)?;
                }
                return Ok(e);
            }
            _ => {}
        }
    }
    if v.get("op").and_then(Value::as_str) == Some("set_caps") {
        let mut v = v;
        for pole in Pole::ALL {
            patch_form(i, &mut v, pole, near, cx)?;
        }
        return wire(&arg, v, project);
    }
    if v.get("op").and_then(Value::as_str) == Some("set_stabilize") {
        let e = stabilize_form(&arg, v, project)?;
        if let Edit::SetStabilize { media, stabilize } = &e
            && stabilize.mode != StabilizeMode::Off
            && let Some(m) = project.media_by_id(*media)
            && matches!(m.source, Source::DualFisheye(_))
            && doubts.imu_looked.insert(m.id)
            && let Some(w) = no_imu(&arg, m, cx)
        {
            doubts.said.push(w);
        }
        return Ok(e);
    }
    if v.get("op").and_then(Value::as_str) == Some("set_stitch")
        && v.get("gains").is_some_and(bare_auto)
    {
        // Gains {"mode": "auto"} alone, which the job measures: the rest
        // wired as it is, and the gains put back as the media has them,
        // so that the edit is one core edit, which core takes (a
        // set_stitch needs a tune or gains). Where the media isn't a
        // camera's pair, Off: core refuses it by the media, and `run` one
        // the project doesn't hold.
        let mut v = v;
        if let Some(o) = v.as_object_mut() {
            o.remove("gains");
        }
        let mut e = wire(&arg, v, project)?;
        if let Edit::SetStitch { media, gains, .. } = &mut e {
            *gains = Some(match project.media_by_id(*media).map(|m| &m.source) {
                Some(Source::DualFisheye(d)) => d.gains.clone(),
                _ => Gains::Off {},
            });
        }
        return Ok(e);
    }
    wire(&arg, v, project)
}

/// The op that points a media at its file where it now is (M5.8).
const SET_MEDIA_PATH: &str = "set_media_path";

/// `set_media_path` as the agent writes it, `{"op": "set_media_path",
/// "media": M, "path": P}` (M5.8, D129): the file at `P` opened beneath
/// the roots as `add_media` opens one, refused as it refuses one, and
/// named near the project's folder `near`; then checked to hold media
/// M's video (`relink::relink`: the stream at the media's stream's index
/// with the same picture size and rate and a duration within a frame,
/// and a camera's pair's second lens of the same size and rate), a file
/// that doesn't refused `bad_edit` in those words. Nothing else is asked
/// of the file: a media's source is its own, whatever the file would
/// make of a new one. Its fingerprint is always the file's, so the agent
/// gives none; a file whose contents differ from those the media was
/// added with applies with the warning `other_copy`.
fn media_path_form(
    i: usize,
    v: Value,
    project: &Project,
    near: &Path,
    cx: &Ctx,
    said: &mut Vec<Warning>,
) -> Result<Edit, ToolError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Form {
        #[serde(rename = "op")]
        _op: String,
        media: MediaId,
        path: String,
    }
    let arg = format!("edits[{i}]");
    let form: Form = serde_json::from_value(v).map_err(|e| {
        ToolError::new(
            codes::BAD_ARGUMENT,
            format!(
                "set_media_path takes a media and a path and nothing else: the file is probed \
                 for the rest ({e})"
            ),
        )
        .at(arg.clone())
        .valid(r#"{"op": "set_media_path", "media": 1, "path": "moved/a.mp4"}"#)
    })?;
    let refused = |problem| {
        bad_edit(EditError {
            index: i,
            op: SET_MEDIA_PATH,
            problem,
        })
    };
    let Some(m) = project.media_by_id(form.media) else {
        return Err(refused(Problem::new(
            Code::NotFound,
            format!("there is no media {}", form.media),
        )));
    };
    let at = format!("{arg}.path");
    let (path, video, fingerprint, second) = relink_probe(&at, Path::new(&form.path), near, cx, m)?;
    let r = relink::relink(m, path, &video, &fingerprint, second.as_ref())
        .map_err(|p| refused(p).at(at.clone()))?;
    if let Some(w) = r.warning {
        said.push(Warning::new("other_copy", format!("{arg}: {w}")));
    }
    Ok(r.edit)
}

/// What the file at `path` holds that a relink of `media` compares: the
/// file opened beneath the roots (refused as `add_media`'s is, at
/// `arg`), named near the project's folder `near`, its stream at the
/// media's stream's index opened for its size, rate and length, a
/// camera's pair's second lens's too where the file has one there, and
/// its fingerprint, read through the descriptor the roots opened.
fn relink_probe(
    arg: &str,
    path: &Path,
    near: &Path,
    cx: &Ctx,
    media: &Media,
) -> Result<(PathBuf, MediaVideo, Fingerprint, Option<MediaVideo>), ToolError> {
    let opened = cx.roots.open_file(arg, path)?;
    let named = cx.roots.named_near(arg, path, near)?;
    let stop = still::Stop::new(cx.call.token(), cx.call.interrupt());
    let failed = |f: &still::Failure| {
        if f.code == codes::CANCELLED {
            cx.call
                .check()
                .err()
                .unwrap_or_else(|| ToolError::new(codes::CANCELLED, "the call was stopped"))
        } else {
            let mut e = look::file_failed(f);
            e.argument = Some(arg.to_owned());
            e
        }
    };
    let report = still::probe_report(opened.source(), &stop).map_err(|f| failed(&f))?;
    let mut warnings = Vec::new();
    let mut open = |stream: u32| -> Result<MediaVideo, ToolError> {
        let opts = still::Options {
            decoder: still::Decoder::Software,
            equirect: true,
            stream: Some(stream as usize),
            ..still::Options::default()
        };
        let probed =
            still::probed(report.clone(), &opts, &stop, &mut warnings).map_err(|f| failed(&f))?;
        let open = still::Still::open(opened.source(), &probed, None, &opts, &stop, &mut warnings)
            .map_err(|f| failed(&f))?;
        spherecut_media::project::stream_video(open.info())
            .map_err(|why| ToolError::new(codes::NO_VIDEO, why).at(arg))
    };
    let video = open(media.video.stream)?;
    let second = match &media.source {
        Source::DualFisheye(d) => open(d.tracks[1]).ok(),
        _ => None,
    };
    cx.call.check()?;
    let fingerprint = spherecut_media::project::fingerprint(opened.source())
        .map_err(|why| ToolError::new(codes::IO_ERROR, why).at(arg))?;
    Ok((named, video, fingerprint, second))
}

/// Edit `i`'s `set_caps` at `pole`, when that cap is a patch (M3.20,
/// amendment 9's hand-on): the PNG opened beneath the roots (D45) at
/// `edits[i].caps.{pole}.mode.path`, refused as the roots refuse it
/// (`outside_roots`, `not_found`, `not_a_file` without blocking); its
/// path named near the project's folder `near`, as an added media's is;
/// its fingerprint taken from the file opened, its size and the FNV-1a of
/// its first MiB read through its descriptor, never by its path again; a
/// fingerprint the agent gave checked against it, `media_changed` at
/// `…mode.fingerprint` where it differs; and the PNG loaded as every
/// render loads it, so that one no render can show is refused now,
/// `bad_patch`, in words that quote nothing of the file. The path and the
/// fingerprint are then written into the edit for [`wire`]. A pole that
/// isn't a patch, or a patch without a path, goes to `wire` as sent,
/// whose words refuse what doesn't read.
fn patch_form(i: usize, v: &mut Value, pole: Pole, near: &Path, cx: &Ctx) -> Result<(), ToolError> {
    let name = pole.name();
    let Some(Value::Object(mode)) = v.pointer_mut(&format!("/caps/{name}/mode")) else {
        return Ok(());
    };
    if mode.get("kind").and_then(Value::as_str) != Some("patch") {
        return Ok(());
    }
    let Some(path) = mode.get("path").and_then(Value::as_str).map(PathBuf::from) else {
        return Ok(());
    };
    let arg = format!("edits[{i}].caps.{name}.mode.path");
    let opened = cx.roots.open_file(&arg, &path)?;
    let named = cx.roots.named_near(&arg, &path, near)?;
    let head = file::head_hash(opened.source().open).map_err(|e| {
        ToolError::new(
            codes::IO_ERROR,
            format!("the {name} patch can't be read: {e}"),
        )
        .at(&arg)
        .next("nothing was saved; send the edits again")
    })?;
    let fingerprint = Fingerprint {
        bytes: opened.size(),
        head,
    };
    if let Some(given) = mode.get("fingerprint") {
        let at = format!("edits[{i}].caps.{name}.mode.fingerprint");
        let given: Fingerprint = serde_json::from_value(given.clone()).map_err(|e| {
            ToolError::new(
                codes::BAD_ARGUMENT,
                format!("doesn't read as a fingerprint: {e}"),
            )
            .at(&at)
            .next("leave the fingerprint out: the server takes it from the file")
        })?;
        if given != fingerprint {
            let why = if given.bytes == fingerprint.bytes {
                "its first MiB is different".to_owned()
            } else {
                format!(
                    "its size is {} bytes, not {}",
                    fingerprint.bytes, given.bytes
                )
            };
            return Err(ToolError::new(
                codes::MEDIA_CHANGED,
                format!("set_caps refused: the {name} patch isn't the file its fingerprint was taken of: {why}"),
            )
            .at(at)
            .next("nothing was saved; leave the fingerprint out: the server takes it from the file"));
        }
    }
    load_patch(opened.proc_path(), &fingerprint)
        .map_err(|e| bad_patch(&format!("the {name} patch"), &e).at(&arg))?;
    let named = serde_json::to_value(&named)
        .map_err(|_| ToolError::internal("a patch's path named near isn't UTF-8"))?;
    let fingerprint = serde_json::to_value(&fingerprint)
        .map_err(|e| ToolError::internal(format!("a fingerprint as JSON: {e}")))?;
    mode.insert("path".into(), named);
    mode.insert("fingerprint".into(), fingerprint);
    Ok(())
}

/// `bad_patch` for the PNG `what` names ("the nadir patch", "the
/// project's media 1's zenith patch"), which `e` says no render can show,
/// in the loader's words, which quote nothing of the file.
pub(crate) fn bad_patch(what: &str, e: &PatchError) -> ToolError {
    ToolError::new(codes::BAD_PATCH, format!("{what} can't be drawn: {e}")).next(format!(
        "give a whole PNG of at most {MAX_PATCH_SIDE} a side and {} MiB, or set the cap to a fill",
        MAX_PATCH_BYTES >> 20
    ))
}

/// `set_stabilize` as the agent wrote it, whole: the fields its
/// `stabilize` gives merged onto media `media`'s block as `project` holds
/// it (design 3.6), so that `{"mode": "follow"}` records the whole block
/// and its undo is exact. A field the block doesn't have is left for serde
/// to refuse; a media that isn't there merges onto the default block, so
/// that `apply` refuses it as it refuses `set_caps`'s; anything that isn't
/// the form goes to [`wire`] as sent, whose words refuse it.
fn stabilize_form(arg: &str, mut v: Value, project: &Project) -> Result<Edit, ToolError> {
    let id = v.get("media").and_then(Value::as_u64).map(MediaId);
    if let Some(id) = id
        && let Some(Value::Object(given)) = v.get_mut("stabilize")
    {
        let block = project
            .media_by_id(id)
            .map(|m| m.stabilize.clone())
            .unwrap_or_default();
        let mut whole = match serde_json::to_value(&block) {
            Ok(Value::Object(b)) => b,
            _ => return Err(ToolError::internal("a stabilize block isn't an object")),
        };
        whole.extend(std::mem::take(given));
        *given = whole;
    }
    wire(arg, v, project)
}

/// The `no_imu` warning for media `m`, set to a mode other than Off by
/// edit `arg`, a camera's pair, when its file has no IMU Spherecut can use: decided by
/// `imu_present` from the trailer's index and the metadata alone, never by
/// reading the samples (D72: no analysis inside `edit`). None when it has
/// one, and when the file can't be opened as the project recorded it or
/// its trailer can't be read: the renderers say those (`media_missing`,
/// `media_changed`, `not_stabilized`). The words are Spherecut's: never
/// the file's (field 2 is the summary's, as a field).
fn no_imu(arg: &str, m: &Media, cx: &Ctx) -> Option<Warning> {
    let opened = match media_file(cx, arg, m) {
        Ok(o) => o,
        Err(e) => {
            tracing::info!("mcp: media {}'s IMU isn't looked for: {}", m.id, e.message);
            return None;
        }
    };
    let why = match motion::imu_present(opened.source().open) {
        Ok(_) => return None,
        Err(MotionError::NotACamera) => "its file has no Insta360 trailer, so it isn't a camera's",
        Err(MotionError::NoImu) => "there's no IMU in its file",
        Err(MotionError::UnmeasuredModel { .. }) => {
            "its camera's IMU was never measured (project gives the model)"
        }
        Err(e) => {
            tracing::info!("mcp: media {}'s IMU can't be looked for: {e}", m.id);
            return None;
        }
    };
    Some(Warning::new(
        "no_imu",
        format!(
            "media {} can't be stabilised: {why}. The edit stands; frames are shown as at off",
            m.id
        ),
    ))
}

/// `set_source`'s camera form, `{"kind": "camera", "binding": …}`, which
/// the server makes whole (M3 plan 11.3).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CameraForm {
    #[serde(rename = "op")]
    _op: String,
    media: MediaId,
    source: CameraSource,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CameraSource {
    #[serde(rename = "kind")]
    _kind: String,
    binding: Option<Binding>,
}

/// Edit `i`, `set_source`'s camera form, as the whole source it stands
/// for: the two-lens source of the media's file, read beneath the roots
/// and checked against what the project recorded of it, as `project
/// create` makes one, its geometry's binding the asked one and the user's
/// when one is asked. A source that `validate`'s rules for one refuse at
/// the default tune (the M3.9 review's R7) is refused here with their
/// words and a `next` to keep the media equirect, as `create` and
/// `add_media` keep such a file: the form has nothing to fix.
fn camera_form(i: usize, v: Value, project: &Project, cx: &Ctx) -> Result<Edit, ToolError> {
    let arg = format!("edits[{i}]");
    let form: CameraForm = serde_json::from_value(v).map_err(|e| {
        ToolError::new(
            codes::BAD_ARGUMENT,
            format!("doesn't read as set_source's camera form: {e}"),
        )
        .at(&arg)
        .valid(r#"{"op": "set_source", "media": 1, "source": {"kind": "camera", "binding": "direct"}}"#)
    })?;
    let id = form.media;
    let mut d = match file_source(i, id, project, cx)? {
        Ok(Some(d)) => d,
        Ok(None) => {
            return Err(bad_edit(set_source_error(
                i,
                Code::Invalid,
                format!("media {id}'s file holds no calibration a stitch reads"),
            )));
        }
        Err(why) => {
            tracing::info!("mcp: media {id}'s calibration can't be read: {why}");
            return Err(bad_edit(set_source_error(
                i,
                Code::Invalid,
                format!("media {id}'s file has a calibration that can't be read"),
            ))
            .next("nothing was saved; probe the file: its report says why"));
        }
    };
    if let Some(b) = form.source.binding {
        d.geometry.binding = b;
        d.geometry.status = Status::User;
    }
    if let Some(m) = project.media().iter().find(|m| m.id == id)
        && let Err(p) = d.check(m)
    {
        return Err(bad_edit(set_source_error(i, p.code, p.message)).next(
            "nothing was saved; the file's calibration makes no source a project takes at the \
             default tune: keep it {\"kind\": \"equirect\"}",
        ));
    }
    Ok(Edit::SetSource {
        media: id,
        source: Source::DualFisheye(Box::new(d)),
    })
}

/// The op the server expands from a stitch profile (M3 plan 14): it has no
/// `Edit` of its own.
const APPLY_PROFILE: &str = "apply_profile";

/// `apply_profile`, `{"op": "apply_profile", "media": N, "path": P}`
/// (M3 plan 14): a stitch profile the server reads beneath the roots.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileForm {
    #[serde(rename = "op")]
    _op: String,
    media: MediaId,
    path: String,
}

/// Edit `i`, `apply_profile`, as the one edit the stitch profile at its
/// `path` stands for (M3 plan 14 and 17): the media checked first, then
/// the file opened beneath the roots (D45) and read through the
/// descriptor they opened, never by its path again, then camera's
/// [`profile::edits`]: a tune-only profile's `set_stitch`, or one
/// `set_source` for a profile with a geometry, the profile's reference
/// over the bytes read kept as provenance. One saved for another
/// calibration of the camera applies with an `other_calibration` warning
/// naming both hashes, in a dry run too. Nothing of the media's own file
/// is opened: a stitch profile applies to the project's source, as
/// `set_stitch` does.
fn apply_profile(
    i: usize,
    v: Value,
    project: &Project,
    cx: &Ctx,
    doubts: &mut Vec<Warning>,
) -> Result<Edit, ToolError> {
    let arg = format!("edits[{i}]");
    let form: ProfileForm = serde_json::from_value(v).map_err(|e| {
        ToolError::new(
            codes::BAD_ARGUMENT,
            format!("doesn't read as apply_profile: {e}"),
        )
        .at(&arg)
        .valid(r#"{"op": "apply_profile", "media": 12, "path": "profiles/indoor.json"}"#)
    })?;
    let id = form.media;
    let Some(m) = project.media().iter().find(|m| m.id == id) else {
        return Err(bad_edit(apply_profile_error(
            i,
            Code::NotFound,
            format!("there is no media {id}"),
        )));
    };
    let Source::DualFisheye(d) = &m.source else {
        return Err(bad_edit(apply_profile_error(
            i,
            Code::Invalid,
            format!(
                "media {id} isn't a camera's two fisheye lenses, so no stitch profile applies to it"
            ),
        )));
    };
    let path = Path::new(&form.path);
    let opened = cx.roots.open_file(&format!("{arg}.path"), path)?;
    if opened.size() > profile::MAX_BYTES {
        return Err(profile_refusal(i, id, ProfileError::TooLarge));
    }
    let file = opened
        .as_fd()
        .try_clone_to_owned()
        .map(File::from)
        .map_err(|e| {
            profile_refusal(
                i,
                id,
                ProfileError::Io {
                    doing: "reading the stitch profile",
                    kind: e.kind(),
                },
            )
        })?;
    // The path is JSON's text, so its stem is UTF-8; one with none (a path
    // ending in `..`) is a folder, which the roots refused above.
    let stem = path
        .file_stem()
        .and_then(OsStr::to_str)
        .ok_or_else(|| profile_refusal(i, id, ProfileError::BadName("is empty")))?;
    let loaded = profile::read(file, Some(stem)).map_err(|e| profile_refusal(i, id, e))?;
    let applying = profile::edits(id, d, &loaded).map_err(|e| profile_refusal(i, id, e))?;
    let mut edits = applying.edits.into_iter();
    let (Some(edit), None) = (edits.next(), edits.next()) else {
        return Err(ToolError::internal(
            "a stitch profile's edits weren't one edit",
        ));
    };
    if let Some(OtherCalibration { profile, media }) = applying.other_calibration {
        doubts.push(Warning::new(
            "other_calibration",
            format!(
                "media {id}'s calibration is {media}; the stitch profile was saved for \
                 {profile}: applied all the same"
            ),
        ));
    }
    Ok(edit)
}

/// A stitch profile's refusal of edit `i`, for media `media`, in camera's
/// words, which quote nothing of the file (F051): another camera's is
/// `bad_edit`, naming the part that differs and no value (the firmware is
/// never compared); a read that failed is `io_error`; the rest are
/// `bad_profile`. Each at `edits[i].path` but the camera's, which is the
/// edit's.
fn profile_refusal(i: usize, media: MediaId, e: ProfileError) -> ToolError {
    let at = format!("edits[{i}].path");
    match e {
        ProfileError::OtherCamera { part } => bad_edit(apply_profile_error(
            i,
            Code::Invalid,
            format!("the stitch profile is another camera's: its {part} differs from media {media}'s"),
        ))
        .next("nothing was saved; apply a stitch profile saved for this camera"),
        ProfileError::Io { .. } => ToolError::new(codes::IO_ERROR, e.to_string())
            .at(at)
            .next("nothing was saved; the stitch profile couldn't be read, so send the edits again"),
        _ => ToolError::new(codes::BAD_PROFILE, e.to_string()).at(at).next(
            "nothing was saved and the stitch profile wasn't applied: give one Spherecut's window \
             saved, or leave the edit out",
        ),
    }
}

/// An `apply_profile` refusal of edit `i`, as core's own are worded.
fn apply_profile_error(i: usize, code: Code, message: String) -> EditError {
    EditError {
        index: i,
        op: APPLY_PROFILE,
        problem: Problem::new(code, message),
    }
}

/// Refuses an `apply_profile` whose stitch profile has a geometry when
/// another edit of the call names its media (M3 plan 17): its one
/// `set_source` is made from the project as loaded, so it would undo that
/// edit, or that edit it. `set_caps` names none here (its caps sit on the
/// media, not in the source), so it comes beside one. `edits`, `profiled`
/// and `named` are the wire edits' (the core edits each became,
/// `apply_profile` or not, and the media each names), one for each edit.
fn alone(edits: &[Vec<Edit>], profiled: &[bool], named: &[Option<u64>]) -> Result<(), ToolError> {
    for (i, e) in edits.iter().enumerate() {
        let [Edit::SetSource { media, .. }] = e.as_slice() else {
            continue;
        };
        if !profiled.get(i).copied().unwrap_or(false) {
            continue;
        }
        let beside = named
            .iter()
            .enumerate()
            .any(|(j, n)| j != i && *n == Some(media.0));
        if beside {
            return Err(ToolError::new(
                codes::BAD_ARGUMENT,
                format!(
                    "apply_profile with a geometry replaces media {media}'s whole source: send it \
                     without other edits of media {media} but set_caps"
                ),
            )
            .at(format!("edits[{i}]"))
            .next("nothing was saved; send the other edits of that media in another call"));
        }
    }
    Ok(())
}

/// Refuses an Auto edit (wire edit `autos[k]`, a set_stitch with gains
/// `{"mode": "auto"}` alone) that this call can't measure: any where
/// there are no jobs (`in_server` false: `spherecut call`, which ends
/// with its call), a second in the call, and one beside another wire edit
/// of its media's gains (a set_stitch carrying gains, a set_source or a
/// remove_media), whose gains the job would measure or record over.
/// `named` is the media each wire edit names.
fn autos_refused(
    edits: &[Value],
    autos: &[usize],
    named: &[Option<u64>],
    in_server: bool,
) -> Result<(), ToolError> {
    let Some(&first) = autos.first() else {
        return Ok(());
    };
    if !in_server {
        return Err(ToolError::new(
            codes::BAD_ARGUMENT,
            "{\"mode\": \"auto\"} measures the match as a job, and jobs run only in a server: \
             spherecut call ends with its call",
        )
        .at(format!("edits[{first}].gains"))
        .next("send it through spherecut mcp, or set the gains off or fixed"));
    }
    if let Some(&second) = autos.get(1) {
        return Err(ToolError::new(
            codes::BAD_ARGUMENT,
            "a call measures one media's exposure at a time",
        )
        .at(format!("edits[{second}].gains"))
        .next("nothing was saved; send the other in a call of its own"));
    }
    let Some(media) = named.get(first).copied().flatten() else {
        return Ok(());
    };
    for (j, v) in edits.iter().enumerate() {
        if j == first || named.get(j).copied().flatten() != Some(media) {
            continue;
        }
        let gains = match v.get("op").and_then(Value::as_str) {
            Some("set_stitch") => v.get("gains").is_some(),
            Some("set_source" | "remove_media") => true,
            _ => false,
        };
        if gains {
            return Err(ToolError::new(
                codes::BAD_ARGUMENT,
                format!(
                    "{{\"mode\": \"auto\"}} measures media {media}'s gains as the call leaves \
                     them, and edits[{j}] changes them too"
                ),
            )
            .at(format!("edits[{first}].gains"))
            .next("nothing was saved; send the Auto edit in a call of its own"));
        }
    }
    Ok(())
}

/// The two-lens source of media `id`'s file, as `project create` would
/// make it before checking it: the file opened beneath the roots and
/// checked against what the project recorded of it, probed, and read by
/// media's `trailer_source`. `validate` checks the source the edit makes
/// as it checks any (the M3.9 review's R7): the camera form's default
/// tune is refused there, with its words, where it doesn't fit the
/// file's frame, and a whole source's own tune may be one that fits. The
/// inner error is camera's words, for the log.
fn file_source(
    i: usize,
    id: MediaId,
    project: &Project,
    cx: &Ctx,
) -> Result<Result<Option<DualFisheye>, String>, ToolError> {
    let arg = format!("edits[{i}]");
    let Some(m) = project.media().iter().find(|m| m.id == id) else {
        return Err(bad_edit(set_source_error(
            i,
            Code::NotFound,
            format!("there is no media {id}"),
        )));
    };
    let opened = media_file(cx, &arg, m)?;
    let stop = still::Stop::new(cx.call.token(), cx.call.interrupt());
    let report = still::probe_report(opened.source(), &stop).map_err(|f| {
        if f.code == codes::CANCELLED {
            cx.call
                .check()
                .err()
                .unwrap_or_else(|| ToolError::new(codes::CANCELLED, "the call was stopped"))
        } else {
            look::file_failed(&f).at(&arg)
        }
    })?;
    cx.call.check()?;
    let source = spherecut_media::project::trailer_source(opened.source(), &report);
    if let Ok(Some(d)) = &source
        && d.tracks[0] != m.video.stream
    {
        return Err(bad_edit(set_source_error(
            i,
            Code::Invalid,
            format!(
                "media {id}'s video is stream {}, not its file's first lens, stream {}: make \
                 a new project of the file",
                m.video.stream, d.tracks[0]
            ),
        )));
    }
    Ok(source)
}

/// Refuses a whole `dual_fisheye` source, edit `i`, whose calibration,
/// lens tracks or camera model and firmware aren't what media `id`'s file
/// holds (M3 plan 11.3, the M3.9 review's R6): a stitch reads what the
/// camera wrote, from the streams it wrote it for, and the table's
/// geometry is looked up by the camera the file names. The front track,
/// the geometry, the tune, the gains and the profile are the agent's to
/// change. Each refusal's `next` names the two ways to send one that
/// fits (R5): the camera form, or the part as the project file holds it,
/// copied unchanged by a client that can read the file.
fn files_source(
    i: usize,
    id: MediaId,
    sent: &DualFisheye,
    project: &Project,
    cx: &Ctx,
) -> Result<(), ToolError> {
    let mismatch = |part: &str, why: String| {
        ToolError::new(
            codes::CALIBRATION_MISMATCH,
            format!("set_source refused: media {id}'s source.{part} {why}"),
        )
        .at(format!("edits[{i}].source.{part}"))
        .next(format!(
            "nothing was saved; send the camera form {{\"kind\": \"camera\"}}, which reads the \
             {part} from the file, or the source's {part} exactly as the project file holds it"
        ))
    };
    let file = match file_source(i, id, project, cx)? {
        Ok(Some(d)) => d,
        Ok(None) => return Err(no_calibration(i, id)),
        Err(why) => {
            tracing::info!("mcp: media {id}'s calibration can't be read: {why}");
            return Err(no_calibration(i, id));
        }
    };
    let (sent_cal, file_cal) = (&sent.calibration, &file.calibration);
    let differ = |parts: &[(&'static str, bool)]| -> Vec<&'static str> {
        parts
            .iter()
            .filter(|(_, same)| !same)
            .map(|(name, _)| *name)
            .collect()
    };
    let calibration = differ(&[
        ("canvas", sent_cal.canvas == file_cal.canvas),
        ("window", sent_cal.window == file_cal.window),
        (
            "window_offset",
            sent_cal.window_offset == file_cal.window_offset,
        ),
        ("raw", sent_cal.raw == file_cal.raw),
        ("hash", sent_cal.hash == file_cal.hash),
        ("v3", sent_cal.v3 == file_cal.v3),
        ("v6", sent_cal.v6 == file_cal.v6),
    ]);
    if !calibration.is_empty() {
        return Err(mismatch(
            "calibration",
            format!("isn't its file's: {} differ", calibration.join(", ")),
        ));
    }
    if sent.tracks != file.tracks {
        let [s0, s1] = sent.tracks;
        let [f0, f1] = file.tracks;
        return Err(mismatch(
            "tracks",
            format!("[{s0}, {s1}] aren't its file's lens tracks, [{f0}, {f1}]"),
        ));
    }
    // By name only: the camera's words are the file's, which an error
    // never carries (F051).
    let camera = differ(&[
        ("model", sent.camera.model == file.camera.model),
        ("firmware", sent.camera.firmware == file.camera.firmware),
    ]);
    if !camera.is_empty() {
        return Err(mismatch(
            "camera",
            format!("isn't its file's: {} differ", camera.join(", ")),
        ));
    }
    Ok(())
}

/// The refusal of a whole `dual_fisheye` source, edit `i`, for media
/// `id`, whose file holds no calibration a stitch reads (or one camera
/// can't read, whose words went to the log): there is nothing a source
/// could be checked against, so the media stays as it is.
fn no_calibration(i: usize, id: MediaId) -> ToolError {
    ToolError::new(
        codes::CALIBRATION_MISMATCH,
        format!(
            "set_source refused: media {id}'s source.calibration can't be its file's: the file \
             holds none a stitch reads"
        ),
    )
    .at(format!("edits[{i}].source.calibration"))
    .next(
        "nothing was saved; keep it {\"kind\": \"equirect\"}, or probe the file: its report says \
         why",
    )
}

/// A `set_source` refusal of edit `i`, as core's own are worded.
fn set_source_error(i: usize, code: Code, message: String) -> EditError {
    EditError {
        index: i,
        op: "set_source",
        problem: Problem::new(code, message),
    }
}

/// The warning of a sequence marker added or a saved range set on a
/// project of one clip at the sequence's start, which takes its trim:
/// they are kept, but nothing shows or takes them until the project has
/// more clips (the M5.9 review's second finding).
fn marks_unused(project: &Project, edits: &[Edit]) -> Option<Warning> {
    let marked = edits.iter().any(|e| match e {
        Edit::AddSequenceMarker { .. } => true,
        Edit::SetRange { range, .. } => !range.is_empty(),
        _ => false,
    });
    (marked && project.is_one_clip()).then(|| {
        Warning::new(
            "sequence_marks_unused",
            "the project is one clip at the sequence's start, which takes its trim: the \
             sequence's markers and saved In and Out are kept, but the window shows none and \
             render, compare and look take none until it has more clips",
        )
    })
}

/// The fields whose values are times.
pub(crate) const TIME_FIELDS: [&str; 3] = ["at", "start", "end"];

/// An edit as the agent wrote it, as an `Edit`: every value of a field
/// named `at`, `start` or `end` turned into the file's time, frames
/// counted at the rate of that time's axis.
pub(crate) fn wire(arg: &str, mut v: Value, project: &Project) -> Result<Edit, ToolError> {
    let Some(obj) = v.as_object() else {
        return Err(ToolError::new(codes::BAD_ARGUMENT, "an edit is an object with an op").at(arg));
    };
    let op = obj
        .get("op")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let (media, sequence) = rates(&op, obj, project);
    let clip_at = format!("{arg}.clip.at");
    let own_at = format!("{arg}.at");
    // The sequence's own markers and range are in its time (M5.9): a
    // set_marker of a sequence marker has no media and the sequence's
    // rate.
    let in_sequence = matches!(op.as_str(), "add_sequence_marker" | "set_range")
        || (op == "set_marker" && media.is_none());
    let rate = |at: &str| {
        if in_sequence || (op == "add_clip" && at == clip_at) || (op == "set_clip" && at == own_at)
        {
            sequence
        } else {
            media
        }
    };
    times(&mut v, arg, &rate)?;
    serde_json::from_value(v).map_err(|e| {
        ToolError::new(codes::BAD_ARGUMENT, format!("doesn't read as an edit: {e}"))
            .at(arg)
            .next("project with part \"edits\" gives every op with an example")
    })
}

/// Whether `gains` is `{"mode": "auto"}` alone, the form an exposure
/// match measures (D72): an object whose one key is `mode`, `"auto"`.
/// Any other, a whole Auto track or a partial one among them, goes
/// through [`wire`] as it is.
fn bare_auto(gains: &Value) -> bool {
    gains
        .as_object()
        .is_some_and(|o| o.len() == 1 && o.get("mode").and_then(Value::as_str) == Some("auto"))
}

/// The rates an edit's times are counted at: its media's, and for
/// `add_clip`'s `at`, a sequence marker's and the saved range its
/// sequence's. `None` where the edit names nothing there is, which the
/// edit's own check refuses.
fn rates(
    op: &str,
    obj: &Map<String, Value>,
    p: &Project,
) -> (Option<FrameRate>, Option<FrameRate>) {
    let id = |k: &str| obj.get(k).and_then(Value::as_u64);
    let of_media = |m: u64| p.media_by_id(MediaId(m)).map(|m| m.video.rate);
    let of_clip = |c: u64| p.clip(ClipId(c)).and_then(|c| of_media(c.media.0));
    let media = match op {
        "set_trim" | "set_clip" | "add_key" | "set_keys" | "set_view_path" | "add_marker" => {
            id("clip").and_then(of_clip)
        }
        "set_key" => id("key").and_then(|k| {
            p.clips()
                .find(|c| {
                    let k = spherecut_core::project::KeyId(k);
                    c.view.orientation.key(k).is_some()
                        || c.view.fov.key(k).is_some()
                        || c.view.projection.key(k).is_some()
                })
                .and_then(|c| of_media(c.media.0))
        }),
        "set_marker" => id("marker").and_then(|m| {
            p.clips()
                .find(|c| c.marker(MarkerId(m)).is_some())
                .and_then(|c| of_media(c.media.0))
        }),
        "add_target" => obj
            .get("target")
            .and_then(|t| t.get("media"))
            .and_then(Value::as_u64)
            .and_then(of_media),
        "set_target" => id("target")
            .and_then(|t| p.target(TargetId(t)))
            .and_then(|t| of_media(t.media.0)),
        "add_clip" => obj
            .get("clip")
            .and_then(|c| c.get("media"))
            .and_then(Value::as_u64)
            .and_then(of_media),
        _ => None,
    };
    let sequence = match op {
        "add_clip" => id("track").and_then(|t| {
            p.sequences()
                .iter()
                .find(|s| s.tracks.iter().any(|tr| tr.id.0 == t))
                .map(|s| s.rate)
        }),
        "set_clip" => id("clip")
            .and_then(|c| p.track_of(ClipId(c)))
            .map(|(s, _)| s.rate),
        "add_sequence_marker" | "set_range" => {
            id("sequence").and_then(|s| p.sequences().iter().find(|q| q.id.0 == s).map(|q| q.rate))
        }
        "set_marker" => id("marker").and_then(|m| {
            p.sequences()
                .iter()
                .find(|q| q.marker(MarkerId(m)).is_some())
                .map(|q| q.rate)
        }),
        _ => None,
    };
    (media, sequence)
}

/// Every time field in `v`, at `at`, as the file writes it.
pub(crate) fn times(
    v: &mut Value,
    at: &str,
    rate: &dyn Fn(&str) -> Option<FrameRate>,
) -> Result<(), ToolError> {
    match v {
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                let here = format!("{at}.{k}");
                if TIME_FIELDS.contains(&k.as_str()) {
                    wire_time(x, &here, rate(&here))?;
                } else {
                    times(x, &here, rate)?;
                }
            }
        }
        Value::Array(items) => {
            for (i, x) in items.iter_mut().enumerate() {
                times(x, &format!("{at}[{i}]"), rate)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// One time, the argument `arg`: A1's forms turned into the file's, which
/// is left as it is, as is a null (an optional time left out).
pub(crate) fn wire_time(
    v: &mut Value,
    arg: &str,
    rate: Option<FrameRate>,
) -> Result<(), ToolError> {
    let t = match v {
        Value::Null | Value::Object(_) => return Ok(()),
        Value::String(s) => TimeArg::Text(s.clone()),
        Value::Array(a) => TimeArg::Pair(a.clone()),
        Value::Number(_) | Value::Bool(_) => {
            return Err(ToolError::new(
                codes::BAD_ARGUMENT,
                "a time is a string or [num, den], not a bare number",
            )
            .at(arg)
            .valid(r#""12.5", "1:02.5", "120f", [25, 2] or {"exact": "25/2"}"#));
        }
    };
    *v = proj::time(proj::at(arg, &t, rate)?);
    Ok(())
}

/// The wire edit whose core edits hold core edit `core`: `spans` are
/// how many core edits each wire edit became, in order.
fn wire_index(spans: &[usize], core: usize) -> usize {
    let mut end = 0;
    for (i, n) in spans.iter().enumerate() {
        end += n;
        if core < end {
            return i;
        }
    }
    spans.len().saturating_sub(1)
}

/// The ids `apply` gave the things the edits added, by the wire edit's
/// index: `edits` are the step's core edits as applied, `spans` how many
/// each wire edit became and `leads` how many of a wire edit's ids go
/// first (an insert's new clip and its sound, added after the clips it
/// cut). Each wire edit's list holds at most [`IDS_LISTED`], else their
/// count; the lists stop at [`IDS_CHARS`], and the wire edits left
/// with ids are counted, the second value.
fn made(edits: &[Edit], spans: &[usize], leads: &[usize]) -> (Vec<Value>, usize) {
    fn ids<V>(keys: &[Key<V>]) -> Vec<u64> {
        keys.iter().map(|k| k.id.0).collect()
    }
    let added = |e: &Edit| -> Vec<u64> {
        match e {
            Edit::AddMedia { media } => vec![media.id.0],
            Edit::AddClip { clip, .. } => vec![clip.id.0],
            Edit::AddKey { key, .. } => vec![match key {
                AnyKey::Orientation(k) => k.id.0,
                AnyKey::Fov(k) => k.id.0,
                AnyKey::Projection(k) => k.id.0,
            }],
            Edit::AddMarker { marker, .. } | Edit::AddSequenceMarker { marker, .. } => {
                vec![marker.id.0]
            }
            Edit::AddTarget { target } => vec![target.id.0],
            Edit::SetKeys { keys, .. } => match keys {
                AnyKeys::Orientation(k) => ids(k),
                AnyKeys::Fov(k) => ids(k),
                AnyKeys::Projection(k) => ids(k),
            },
            Edit::SetViewPath { points, .. } => points
                .iter()
                .flat_map(|p| [p.orientation_key.0, p.fov_key.0])
                .filter(|id| *id != 0)
                .collect(),
            _ => Vec::new(),
        }
    };
    let mut listed = Vec::new();
    let (mut chars, mut left_out) = (0, 0);
    let mut start = 0;
    for (i, n) in spans.iter().enumerate() {
        let mut ids: Vec<u64> = edits
            .get(start..start + n)
            .unwrap_or_default()
            .iter()
            .flat_map(added)
            .collect();
        start += n;
        let lead = leads.get(i).copied().unwrap_or(0).min(ids.len());
        ids.rotate_right(lead);
        if ids.is_empty() {
            continue;
        }
        let entry = if ids.len() <= IDS_LISTED {
            json!({ "edit": i, "ids": ids })
        } else {
            json!({ "edit": i, "count": ids.len() })
        };
        let n = entry.to_string().len();
        if left_out > 0 || chars + n > IDS_CHARS {
            left_out += 1;
            continue;
        }
        chars += n;
        listed.push(entry);
    }
    (listed, left_out)
}

/// Each operation's clamp, `(wire index, what was left out)`, as the
/// result's `clamped` lists it, up to [`CLAMPS_CHARS`]; the clamps left
/// are counted, the second value.
fn clamps_listed(clamps: &[(usize, Time)]) -> (Vec<Value>, usize) {
    let mut listed = Vec::new();
    let mut chars = 0;
    for (k, (i, t)) in clamps.iter().enumerate() {
        let entry = json!({ "edit": i, "by": proj::time(*t) });
        let n = entry.to_string().len();
        if chars + n > CLAMPS_CHARS {
            return (listed, clamps.len() - k);
        }
        chars += n;
        listed.push(entry);
    }
    (listed, 0)
}

/// The clips the operations among the wire edits added or set, by id:
/// `edits` are the step's core edits as applied, `spans` how many each
/// wire edit became, `wire_ops` each wire edit's op.
fn touched_by(edits: &[Edit], spans: &[usize], wire_ops: &[&str]) -> BTreeSet<u64> {
    let mut out = BTreeSet::new();
    let mut start = 0;
    for (n, op) in spans.iter().zip(wire_ops) {
        if timeline::operation(Some(op)).is_some() {
            for e in edits.get(start..start + n).unwrap_or_default() {
                match e {
                    Edit::AddClip { clip, .. } => {
                        out.insert(clip.id.0);
                    }
                    Edit::SetClip { clip, .. } => {
                        out.insert(clip.0);
                    }
                    _ => {}
                }
            }
        }
        start += n;
    }
    out
}

/// Which of one track's keys, at `times` in order, a render of the
/// trim from `start` to `end` reads, by index: as the view between keys
/// is worked out (`spherecut_core::project::anim::eval`), the first key
/// where the trim begins at or before it, the last where it ends at or
/// after it, and for each segment between two keys that a time in the
/// trim falls in, the key before it, its two ends and the key after.
/// A key held into the trim, or one that shapes the move into it, is
/// read though it lies outside.
fn read_in_trim<T: PartialOrd + Copy>(times: &[T], start: T, end: T) -> BTreeSet<usize> {
    let n = times.len();
    let mut read = BTreeSet::new();
    if n == 0 {
        return read;
    }
    if n == 1 || start <= times[0] {
        read.insert(0);
    }
    if end >= times[n - 1] {
        read.insert(n - 1);
    }
    for i in 0..n - 1 {
        if times[i] <= end && times[i + 1] > start {
            read.extend(i.saturating_sub(1)..(i + 3).min(n));
        }
    }
    read
}

/// Warnings for keys the edits left outside their clip's trim that no
/// render reads (see [`read_in_trim`]), and for markers they left
/// outside it: only those that weren't so before, and none of the clips
/// in `skip` (those the operations touched).
fn outside_trim(before: &Project, after: &Project, skip: &BTreeSet<u64>) -> Vec<Warning> {
    fn unread<V>(keys: &[Key<V>], start: Time, end: Time, ids: &mut BTreeSet<u64>) {
        let mut order: Vec<&Key<V>> = keys.iter().collect();
        order.sort_by_key(|k| k.at);
        let times: Vec<Time> = order.iter().map(|k| k.at).collect();
        let read = read_in_trim(&times, start, end);
        ids.extend(
            order
                .iter()
                .enumerate()
                .filter(|(i, k)| (k.at < start || k.at > end) && !read.contains(i))
                .map(|(_, k)| k.id.0),
        );
    }
    fn outside(p: &Project, skip: &BTreeSet<u64>) -> (BTreeSet<u64>, BTreeSet<u64>) {
        let mut keys = BTreeSet::new();
        let mut markers = BTreeSet::new();
        for c in p.clips().filter(|c| !skip.contains(&c.id.0)) {
            let (start, end) = (c.source.start, c.source.end);
            let v = &c.view;
            unread(&v.orientation.keys, start, end, &mut keys);
            unread(&v.fov.keys, start, end, &mut keys);
            unread(&v.projection.keys, start, end, &mut keys);
            let out = |at| at < start || at > end;
            markers.extend(c.markers.iter().filter(|m| out(m.at)).map(|m| m.id.0));
        }
        (keys, markers)
    }
    let (k0, m0) = outside(before, skip);
    let (k1, m1) = outside(after, skip);
    let listed = |ids: Vec<&u64>| {
        let shown: Vec<String> = ids.iter().take(10).map(|id| id.to_string()).collect();
        let more = ids.len().saturating_sub(10);
        if more > 0 {
            format!("{} and {more} more", shown.join(", "))
        } else {
            shown.join(", ")
        }
    };
    let mut w = Vec::new();
    let keys: Vec<&u64> = k1.difference(&k0).collect();
    if !keys.is_empty() {
        w.push(Warning::new(
            "outside_trim",
            format!(
                "keys outside the clip's trim that no render reads: {}",
                listed(keys)
            ),
        ));
    }
    let markers: Vec<&u64> = m1.difference(&m0).collect();
    if !markers.is_empty() {
        w.push(Warning::new(
            "outside_trim",
            format!("markers outside the clip's trim: {}", listed(markers)),
        ));
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reference;
    use spherecut_testkit::control::must_fail;

    fn project() -> Project {
        reference::project(reference::media(Path::new("/m/a.mp4")), None)
            .unwrap()
            .0
    }

    /// A call's `ids` list every one of `EDITS_PER_CALL` edits of one id
    /// each, as before M5.3 (the M5.3 review's third finding), and stop
    /// within `IDS_CHARS` when the entries are long, counting the wire
    /// edits left out. Control: the long entries, given to the same check
    /// of none left out, fail it.
    #[test]
    fn ids_list_a_full_call_of_single_ids_and_stop_at_their_cap() {
        let marker = |n: u64| Edit::AddMarker {
            clip: ClipId(4),
            marker: spherecut_core::project::Marker {
                id: MarkerId(100_000 + n),
                at: Time::ZERO,
                name: String::new(),
            },
        };
        let single: Vec<Edit> = (0..EDITS_PER_CALL as u64).map(marker).collect();
        let spans = vec![1; single.len()];
        let leads = vec![0; single.len()];
        let (listed, left_out) = made(&single, &spans, &leads);
        assert_eq!((listed.len(), left_out), (EDITS_PER_CALL, 0));
        // Each wire edit 40 markers: an entry of some 280 characters.
        let long: Vec<Edit> = (0..(EDITS_PER_CALL as u64) * 40).map(marker).collect();
        let spans = vec![40; EDITS_PER_CALL];
        let (listed, left_out) = made(&long, &spans, &leads);
        let chars: usize = listed.iter().map(|e| e.to_string().len()).sum();
        assert!(chars <= IDS_CHARS, "{chars}");
        assert_eq!(listed.len() + left_out, EDITS_PER_CALL);
        must_fail("the long entries, none left out", left_out == 0);
    }

    /// Every example in the reference, in the file's form, but those the
    /// server expands by reading a file: `add_media` and `set_media_path`,
    /// probed by their paths,
    /// `set_source`'s camera form, which reads the file's calibration
    /// (M3 plan 11.3), and `apply_profile`, which reads a stitch profile
    /// (M3 plan 14 and 17).
    fn wired() -> Vec<(&'static str, Value)> {
        let p = project();
        reference::OPS
            .iter()
            .filter(|o| {
                let example = reference::example(o);
                o.op != "add_media"
                    && o.op != SET_MEDIA_PATH
                    && !reference::SERVER_OPS.contains(&o.op)
                    && example.pointer("/source/kind").and_then(Value::as_str) != Some("camera")
            })
            .map(|o| {
                let e = wire("edits[0]", reference::example(o), &p)
                    .unwrap_or_else(|e| panic!("{}: {e}", o.op));
                (o.op, serde_json::to_value(e).unwrap())
            })
            .collect()
    }

    /// Edit's ops in its order, then the server's own (D57; M3 plan 14's
    /// `apply_profile`). Control: the reference as Edit's ops alone, as
    /// this test held it before the server had an op of its own.
    #[test]
    fn the_reference_has_every_op_once_in_order() {
        let ops: Vec<&str> = reference::OPS.iter().map(|o| o.op).collect();
        let mut want = Edit::OPS.to_vec();
        want.extend(reference::SERVER_OPS);
        assert_eq!(ops, want);
        must_fail("the reference as Edit's ops alone", ops == Edit::OPS);
        // The operations are the server's ops after apply_profile, in the
        // order timeline reads them.
        assert_eq!(reference::SERVER_OPS[1..], timeline::OPERATIONS);
        for o in reference::OPS {
            assert_eq!(reference::example(o)["op"], o.op, "{}", o.op);
        }
        // And each variant serializes to the op it is listed as.
        for (op, v) in wired() {
            assert_eq!(v["op"], op);
        }
    }

    /// The camera media the reference adds last is media 12, after
    /// target 10 and its one key 11, and every per-media op's example
    /// (the stitch ops', `apply_profile`'s among them, and
    /// set_stabilize's and set_media_path's: each op whose example names
    /// a media, other than remove_media's and the operations' insert and
    /// overwrite, which lay a clip of media 1) names it; without one, the project's one media
    /// is 1. Control: the three ops the test named before
    /// `set_stabilize` and `apply_profile` aren't all of them.
    #[test]
    fn the_stitch_examples_name_the_reference_camera() {
        let camera = reference::media(Path::new("/m/cam.insv"));
        let (p, _) =
            reference::project(reference::media(Path::new("/m/a.mp4")), Some(camera)).unwrap();
        let ids: Vec<u64> = p.media().iter().map(|m| m.id.0).collect();
        assert_eq!(ids, [1, 12]);
        assert_eq!(project().media().len(), 1);
        let mut named = Vec::new();
        for o in reference::OPS {
            let v = reference::example(o);
            if timeline::operation(Some(o.op)).is_some() {
                continue;
            }
            if o.op != "remove_media" && v.get("media").is_some() {
                assert_eq!(v["media"], 12, "{}", o.op);
                named.push(o.op);
            }
        }
        let want = [
            "set_source",
            "set_stitch",
            "set_caps",
            "set_stabilize",
            "set_media_path",
            "apply_profile",
        ];
        assert_eq!(named, want);
        must_fail(
            "the three stitch ops named before set_stabilize and apply_profile",
            named == want[..3],
        );
    }

    /// The pass turns exactly the times: every field named at, start or
    /// end holds a time, and every time is in such a field (4.1).
    #[test]
    fn every_time_is_in_a_time_field_and_every_time_field_is_a_time() {
        fn walk(v: &Value, key: Option<&str>, op: &str) {
            if let Value::Object(m) = v {
                let is_time = m.contains_key("exact");
                assert_eq!(
                    is_time,
                    key.is_some_and(|k| TIME_FIELDS.contains(&k)),
                    "{op}: {key:?} holds {v}"
                );
                if is_time {
                    return;
                }
                for (k, x) in m {
                    if TIME_FIELDS.contains(&k.as_str()) {
                        assert!(x.is_null() || x.get("exact").is_some(), "{op}: {k} is {x}");
                    }
                    walk(x, Some(k), op);
                }
            } else if let Value::Array(a) = v {
                a.iter().for_each(|x| walk(x, key, op));
            }
        }
        for (op, v) in wired() {
            walk(&v, None, op);
        }
    }

    #[test]
    fn times_take_a1s_forms_frames_at_the_axis_rate_and_no_bare_number() {
        let p = project();
        let trim = |start: Value| {
            wire(
                "edits[0]",
                json!({"op": "set_trim", "clip": 4, "start": start}),
                &p,
            )
        };
        let start = |e: Edit| match e {
            Edit::SetTrim { start, .. } => start.unwrap().to_secs_f64(),
            _ => unreachable!(),
        };
        assert_eq!(start(trim(json!("1.5")).unwrap()), 1.5);
        assert_eq!(start(trim(json!("0:01.5")).unwrap()), 1.5);
        assert_eq!(start(trim(json!([3, 2])).unwrap()), 1.5);
        assert_eq!(start(trim(json!({"exact": "3/2"})).unwrap()), 1.5);
        // Frames at the clip's media's rate: 30 fps.
        assert_eq!(start(trim(json!("45f")).unwrap()), 1.5);
        let e = trim(json!(1.5)).unwrap_err();
        assert_eq!(e.code, codes::BAD_ARGUMENT);
        assert_eq!(e.argument.as_deref(), Some("edits[0].start"));
        // A clip that isn't there has no rate to count frames by.
        let e = wire(
            "edits[2]",
            json!({"op": "set_trim", "clip": 99, "end": "10f"}),
            &p,
        )
        .unwrap_err();
        assert_eq!(e.argument.as_deref(), Some("edits[2].end"));
        // A key's own clip, and a target's own media.
        let e = wire(
            "edits[0]",
            json!({"op": "set_key", "key": 8, "at": "60f"}),
            &p,
        )
        .unwrap();
        assert!(matches!(e, Edit::SetKey { at: Some(t), .. } if t.to_secs_f64() == 2.0));
        let e = wire(
            "edits[0]",
            json!({"op": "set_target", "target": 10,
                   "path": [{"at": "15f", "value": {"yaw_deg": 1, "pitch_deg": 2}}]}),
            &p,
        )
        .unwrap();
        let Edit::SetTarget {
            path: Some(path), ..
        } = e
        else {
            panic!("{e:?}")
        };
        assert_eq!(path.keys[0].at.to_secs_f64(), 0.5);
    }

    #[test]
    fn add_clips_at_counts_the_sequences_frames() {
        let p = project();
        let mut v = reference::example(&reference::OPS[2]);
        v["clip"]["at"] = json!("60f");
        v["clip"]["source"]["end"] = json!("60f");
        let Edit::AddClip { clip, .. } = wire("edits[0]", v, &p).unwrap() else {
            panic!()
        };
        // The sequence and the media are both 30 fps here; the pass
        // still asks each axis for its own.
        assert_eq!(clip.at.to_secs_f64(), 2.0);
        assert_eq!(clip.source.end.to_secs_f64(), 2.0);
    }

    /// The sequence's own markers and range are in its time (M5.9):
    /// frames count at the sequence's rate, 25 fps here against the
    /// media's 30, for add_sequence_marker, set_range and a set_marker
    /// of a sequence marker; a clip's marker still counts at its media's.
    /// Control: the media's rate would put 50 frames at 5/3 s, not 2 s.
    #[test]
    fn sequence_marks_count_the_sequences_frames() {
        let mut p = project();
        let sequence = p.the_sequence().id;
        p.apply(&[
            Edit::SetRate {
                sequence,
                rate: FrameRate::FPS_25,
            },
            Edit::AddSequenceMarker {
                sequence,
                marker: spherecut_core::project::Marker {
                    id: MarkerId::NEW,
                    at: Time::ZERO,
                    name: String::new(),
                },
            },
        ])
        .unwrap();
        let ours = p.the_sequence().markers[0].id.0;
        let secs = |v: Value| -> Vec<f64> {
            match wire("edits[0]", v, &p).unwrap() {
                Edit::AddSequenceMarker { marker, .. } => vec![marker.at.to_secs_f64()],
                Edit::SetRange { range, .. } => [range.start, range.end]
                    .iter()
                    .flatten()
                    .map(|t| t.to_secs_f64())
                    .collect(),
                Edit::SetMarker { at, .. } => at.iter().map(|t| t.to_secs_f64()).collect(),
                e => panic!("{e:?}"),
            }
        };
        let added = secs(json!({"op": "add_sequence_marker", "sequence": 2,
                                "marker": {"at": "50f"}}));
        assert_eq!(added, [2.0]);
        must_fail("50 frames at the media's rate", added == [50.0 / 30.0]);
        assert_eq!(
            secs(json!({"op": "set_range", "sequence": 2,
                        "range": {"start": "25f", "end": "100f"}})),
            [1.0, 4.0]
        );
        assert_eq!(
            secs(json!({"op": "set_marker", "marker": ours, "at": "75f"})),
            [3.0]
        );
        // The clip's marker 9, in its media's 30 fps.
        assert_eq!(
            secs(json!({"op": "set_marker", "marker": 9, "at": "75f"})),
            [2.5]
        );
        assert_eq!(
            secs(json!({"op": "set_range", "sequence": 2, "range": {}})),
            Vec::<f64>::new()
        );
    }

    #[test]
    fn labels_and_their_defaults() {
        assert_eq!(
            label("  Follow\nthe rider "),
            Some("Follow the rider".into())
        );
        assert_eq!(label(" \t "), None);
        assert_eq!(
            label(&"x".repeat(500)).unwrap().chars().count(),
            LABEL_CHARS
        );
        let p = project();
        let one = wire("e", json!({"op": "set_trim", "clip": 4, "end": "9"}), &p).unwrap();
        assert_eq!(default_label(&[one.op()]), "Set trim");
        assert_eq!(default_label(&[one.op(), one.op()]), "2 edits");
        // The stitch ops', of the reference's camera media 12.
        let camera = reference::media(Path::new("/m/cam.insv"));
        let (mut p, mut history) =
            reference::project(reference::media(Path::new("/m/a.mp4")), Some(camera)).unwrap();
        let source = json!({"op": "set_source", "media": 12, "source": {"kind": "equirect"}});
        let example = |op: &str| {
            let o = reference::OPS.iter().find(|o| o.op == op).unwrap();
            wire("e", reference::example(o), &p).unwrap()
        };
        for (e, words) in [
            (wire("e", source, &p).unwrap(), "Set source"),
            (example("set_stitch"), "Set stitch"),
            (example("set_caps"), "Set caps"),
            (example("set_stabilize"), "Set stabilize"),
        ] {
            assert_eq!(default_label(&[e.op()]), words);
        }
        // apply_profile, by the wire op's name (M3 plan 14).
        assert_eq!(default_label(&[APPLY_PROFILE]), "Apply profile");
        // Control: the core edit an apply_profile becomes, a set_stitch,
        // labels itself by its own op, which is why run keeps the wire's.
        must_fail(
            "the core edit apply_profile becomes, labelled by its own op",
            default_label(&[example("set_stitch").op()]) == "Apply profile",
        );
        // An agent's step keeps its origin.
        let caps = [example("set_caps")];
        let origin = Origin::Agent {
            name: "claude-code".into(),
        };
        let step = history
            .record(
                &mut p,
                default_label(&[caps[0].op()]),
                origin.clone(),
                &caps,
            )
            .unwrap();
        assert_eq!((step.label.as_str(), &step.origin), ("Set caps", &origin));
        // The exposure match's step keeps to the label rule, and the Auto
        // edit's own step is a set_stitch's (D72).
        let matched = spherecut_export::analysis::STEP_LABEL;
        assert_eq!(label(matched), Some("Exposure match".into()));
        assert_eq!(default_label(&["set_stitch"]), "Set stitch");
        // Control: the Auto edit's step isn't the job's.
        must_fail(
            "the Auto edit's step taken for the job's",
            default_label(&["set_stitch"]) == matched,
        );
    }

    /// A partial `set_stabilize` is merged onto the media's block as the
    /// project holds it, whole; a field the block hasn't is refused by
    /// serde, and a media that isn't there by `apply`, in set_caps's
    /// words. Control: the partial edit as sent, unmerged, doesn't read.
    #[test]
    fn set_stabilize_is_merged_onto_the_media_block() {
        use spherecut_core::project::Stabilize;
        let camera = reference::media(Path::new("/m/cam.insv"));
        let (mut p, _) =
            reference::project(reference::media(Path::new("/m/a.mp4")), Some(camera)).unwrap();
        // Off, which the reference's equirect media 12 takes, with every
        // other field away from its default.
        let set = Stabilize {
            mode: StabilizeMode::Off,
            smoothing_s: 3.0,
            heading_offset_deg: -20.0,
            max_correction_deg: Some(15.0),
            reference_s: 0.5,
            sync_offset_ms: 12.0,
        };
        let whole = Edit::SetStabilize {
            media: MediaId(12),
            stabilize: set.clone(),
        };
        p.apply(std::slice::from_ref(&whole)).unwrap();
        let partial = json!({"op": "set_stabilize", "media": 12, "stabilize": {"mode": "follow"}});
        let e = stabilize_form("edits[0]", partial.clone(), &p).unwrap();
        let want = Stabilize {
            mode: StabilizeMode::Follow,
            ..set
        };
        assert_eq!(
            e,
            Edit::SetStabilize {
                media: MediaId(12),
                stabilize: want
            }
        );
        // Every field may be given, null for max_correction_deg.
        let e = stabilize_form(
            "edits[0]",
            json!({"op": "set_stabilize", "media": 12,
                   "stabilize": {"max_correction_deg": null, "smoothing_s": 0}}),
            &p,
        )
        .unwrap();
        let Edit::SetStabilize { stabilize: s, .. } = e else {
            panic!("{e:?}")
        };
        assert_eq!((s.max_correction_deg, s.smoothing_s), (None, 0.0));
        assert_eq!((s.mode, s.sync_offset_ms), (StabilizeMode::Off, 12.0));
        // Control: unmerged, the partial block doesn't read as an edit.
        let e = spherecut_testkit::control::must_fail(
            "the partial set_stabilize without the merge",
            wire("edits[0]", partial, &p),
        );
        assert_eq!(e.code, codes::BAD_ARGUMENT, "{e:?}");
        // A field the block hasn't, and a top-level one.
        for bad in [
            json!({"op": "set_stabilize", "media": 12, "stabilize": {"smooth": 1}}),
            json!({"op": "set_stabilize", "media": 12, "stabilize": {"mode": "steady"}}),
            json!({"op": "set_stabilize", "media": 12, "stabilize": {}, "x": 1}),
            json!({"op": "set_stabilize", "media": 12, "stabilize": null}),
            json!({"op": "set_stabilize", "stabilize": {"mode": "lock"}}),
        ] {
            let e = stabilize_form("edits[3]", bad.clone(), &p).unwrap_err();
            assert_eq!(e.code, codes::BAD_ARGUMENT, "{bad}: {e:?}");
            assert_eq!(e.argument.as_deref(), Some("edits[3]"), "{bad}");
        }
        // A media that isn't there: refused by apply, as set_caps's is.
        let refusal = |v: Value| {
            let e = stabilize_form("edits[0]", v.clone(), &p)
                .or_else(|_| wire("edits[0]", v, &p))
                .unwrap();
            let e = bad_edit(p.clone().apply(&[e]).unwrap_err());
            assert_eq!(e.code, codes::BAD_EDIT);
            e.message
        };
        let stab =
            refusal(json!({"op": "set_stabilize", "media": 99, "stabilize": {"mode": "lock"}}));
        let caps = refusal(
            json!({"op": "set_caps", "media": 99, "caps": {"nadir": null, "zenith": null}}),
        );
        assert_eq!(
            stab.strip_prefix("set_stabilize refused, "),
            caps.strip_prefix("set_caps refused, "),
            "{stab} | {caps}"
        );
    }

    #[test]
    fn a_refused_edit_names_its_index_op_and_rule() {
        let mut p = project();
        let edits = vec![
            wire("e", json!({"op": "set_trim", "clip": 4, "end": "9"}), &p).unwrap(),
            wire("e", json!({"op": "remove_media", "media": 1}), &p).unwrap(),
        ];
        let e = bad_edit(p.apply(&edits).unwrap_err());
        assert_eq!(e.code, codes::BAD_EDIT);
        assert_eq!(e.argument.as_deref(), Some("edits[1]"));
        assert!(
            e.message.starts_with("remove_media refused, in_use:"),
            "{}",
            e.message
        );
    }

    fn trimmed(before: &Project, trim: Value) -> Project {
        let mut after = before.clone();
        let mut op = json!({"op": "set_trim", "clip": 4});
        op.as_object_mut()
            .unwrap()
            .extend(trim.as_object().unwrap().clone());
        let e = wire("e", op, &after).unwrap();
        after.apply(&[e]).unwrap();
        after
    }

    /// The reference's clip has one fov and one projection key at 0 s,
    /// orientation keys at 0 s and 5 s (8), and a marker at 3 s.
    #[test]
    fn warnings_name_only_what_the_edits_left_outside_the_trim() {
        let before = project();
        let view = &before.clips().next().unwrap().view;
        let at_zero = view.orientation.keys[0].id.0;
        assert_eq!(view.orientation.keys[1].id.0, 8);
        // Trimmed to 6 s and on: the keys at 0 s are outside it. The
        // orientation key at 0 s is read by no time in it (the key at 5 s
        // holds from there), so it is named; the fov and projection keys
        // at 0 s are their tracks' only keys and hold through the trim,
        // so they aren't. The marker at 3 s is outside too.
        let after = trimmed(&before, json!({"start": "6"}));
        let w = outside_trim(&before, &after, &BTreeSet::new());
        assert_eq!(w.len(), 2, "{w:?}");
        assert_eq!(
            w[0].message,
            format!("keys outside the clip's trim that no render reads: {at_zero}")
        );
        assert_eq!(w[1].message, "markers outside the clip's trim: 9");
        assert!(outside_trim(&after, &after, &BTreeSet::new()).is_empty());
        // Trimmed to end at 4 s: the key at 5 s is outside it but shapes
        // the turn from 0 s towards it, which the trim shows, and the
        // marker at 3 s is inside: nothing to say.
        let after = trimmed(&before, json!({"end": "4"}));
        assert_eq!(outside_trim(&before, &after, &BTreeSet::new()), vec![]);
        // Control: a rule that names every key outside the trim, as this
        // warning did before, names the held fov and projection keys at
        // 0 s and the key at 5 s.
        let every = |p: &Project| -> usize {
            let c = p.clips().next().unwrap();
            let out = |at: Time| at < c.source.start || at > c.source.end;
            let v = &c.view;
            v.orientation.keys.iter().filter(|k| out(k.at)).count()
                + v.fov.keys.iter().filter(|k| out(k.at)).count()
                + v.projection.keys.iter().filter(|k| out(k.at)).count()
        };
        must_fail(
            "every key outside the trim named, trimmed to 6 s and on",
            every(&trimmed(&before, json!({"start": "6"}))) == 1,
        );
        must_fail(
            "every key outside the trim named, trimmed to end at 4 s",
            every(&trimmed(&before, json!({"end": "4"}))) == 0,
        );
    }

    /// Keys at 0, 2, 4, 6 and 8 s: a trim from 5 s to 6 s reads the
    /// segments from 4 s and from 6 s, so the keys from 2 s to 8 s, and
    /// not the key at 0 s; a trim past the last key reads it alone, one
    /// before the first key the first alone, and a track of one key that
    /// key wherever the trim is.
    #[test]
    fn a_trim_reads_the_keys_its_segments_reach() {
        let t = [0, 2, 4, 6, 8];
        let set = |v: &[usize]| v.iter().copied().collect::<BTreeSet<usize>>();
        assert_eq!(read_in_trim(&t, 5, 6), set(&[1, 2, 3, 4]));
        assert_eq!(read_in_trim(&t, 9, 10), set(&[4]));
        assert_eq!(read_in_trim(&t, -3, -1), set(&[0]));
        assert_eq!(read_in_trim(&t, 1, 1), set(&[0, 1, 2]));
        assert_eq!(read_in_trim(&t, -1, 9), set(&[0, 1, 2, 3, 4]));
        assert_eq!(read_in_trim(&[3], 5, 6), set(&[0]));
        assert_eq!(read_in_trim::<i32>(&[], 5, 6), set(&[]));
        // Control: segments' ends alone, without the neighbours their
        // curves take their slopes from, miss the key at 2 s.
        let ends_only = |t: &[i32], s: i32, e: i32| -> BTreeSet<usize> {
            (0..t.len() - 1)
                .filter(|&i| t[i] <= e && t[i + 1] > s)
                .flat_map(|i| [i, i + 1])
                .collect()
        };
        must_fail(
            "ends of the segments alone",
            ends_only(&t, 5, 6) == read_in_trim(&t, 5, 6),
        );
    }
}
