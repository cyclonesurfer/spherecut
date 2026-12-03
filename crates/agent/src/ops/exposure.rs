//! The exposure match an agent's `edit` starts (M3 plan 16; D72): a
//! `set_stitch` whose gains are `{"mode": "auto"}` alone saves its step
//! and gives a job, and this is the job's body. It runs on the jobs' one
//! worker (never a call's thread, but in the tests' planted run, which
//! runs it inside the call): export's analysis of the media's master,
//! with no pace and the job's stop flag as its cancel, then the project
//! locked, loaded and checked against what the edit saved, and one more
//! step, "Exposure match", by the agent, saved as `edit` saves. The
//! project is checked once before the analysis too, unlocked, so that a
//! job whose media changed while it waited fails at once, having decoded
//! nothing; the check under the lock is the one that counts.

use std::ffi::OsStr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use spherecut_core::project::{
    By, DualFisheye, Edit, FolderError, MediaId, Origin, Project, ProjectFolder, ProjectLock,
    Source,
};
use spherecut_export::Decoder;
use spherecut_export::analysis::{
    self, AnalysisError, AnalysisFault, Frames, Point, Progress, Request, Stale, StripsOn,
};

use super::edit::bad_edit;
use super::look;
use super::project::{self as proj, folder_error, history_of};
use super::sequence::media_named;
use crate::contract::Warning;
use crate::error::{ToolError, codes};
use crate::jobs::Analysis;
use crate::limits::LOCK_WAIT;

/// How long each try for the project's lock waits before the job reads
/// its stop flag again, within [`LOCK_WAIT`] in all.
const LOCK_TRY: Duration = Duration::from_millis(100);

/// What a match that was recorded gives `job`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matched {
    /// The project's revision once the step was saved.
    pub revision: u64,
    /// The step's label: [`analysis::STEP_LABEL`].
    pub label: String,
    /// What the save warned of: a folder not flushed, a history not
    /// saved.
    pub warnings: Vec<Warning>,
    /// The project's history no longer matched it (written by something
    /// else since the edit), so the step began a fresh one, as `edit`'s
    /// does (`history_reset`).
    pub history_reset: bool,
}

/// The exposure match of `analysis`, on the calling thread: the track,
/// recorded as one step, or why not (`None` when `stop` was set). `at`
/// is the tests' hook, called at each of the analysis's points. The
/// media's file, as the edit opened it, is held until it returns.
pub(crate) fn run(
    analysis: Analysis,
    progress: Arc<Progress>,
    stop: Arc<AtomicBool>,
    at: Option<&(dyn Fn(Point) + Sync)>,
) -> Result<Matched, Option<ToolError>> {
    let Analysis {
        folder,
        name,
        media,
        opened,
        fingerprint,
        then,
        client,
        ..
    } = analysis;
    let named = media_named(media);
    // A job whose media changed while it waited (a second Auto behind a
    // first that recorded its track, a tune turned) fails before it
    // decodes. The project read without the lock can be a moment old;
    // one that can't be read is left to the check under the lock.
    if let Ok(loaded) = folder.load(&name) {
        holds(&loaded.project, media, &then, false).map_err(Some)?;
    }
    // The process's one GPU takes the strips, as a render's; the CPU's
    // reference takes them where there is none.
    let strips_on = match look::gpu() {
        Ok(g) => StripsOn::Gpu((*g).clone()),
        Err(_) => StripsOn::Cpu,
    };
    let proc = opened.proc_path().to_string_lossy().into_owned();
    let measured = analysis::analyse(Request {
        path: opened.proc_path(),
        fingerprint,
        source: &then,
        frames: Frames::FourHz,
        prefer_lrv: false,
        strips_on,
        decoder: Decoder::Auto,
        decode_checks: None,
        pace: None,
        cancel: stop.clone(),
        progress,
        at,
        fault: AnalysisFault::default(),
    });
    let outcome = match measured {
        Ok(o) => o,
        Err(AnalysisError::Cancelled) => return Err(None),
        Err(e) => return Err(Some(failed(&e, &named, &proc))),
    };

    let lock = lock_unless_stopped(&folder, &name, &stop)?;
    let loaded = folder
        .load(&name)
        .map_err(|e| Some(folder_error("file", e)))?;
    if stop.load(Ordering::Relaxed) {
        return Err(None);
    }
    let mut project = loaded.project;
    holds(&project, media, &then, true).map_err(Some)?;
    let (mut history, history_reset) = history_of(loaded.history);
    history
        .record(
            &mut project,
            analysis::STEP_LABEL,
            Origin::Agent { name: client },
            &[Edit::SetStitch {
                media,
                tune: None,
                gains: Some(outcome.gains),
                profile: None,
            }],
        )
        .map_err(|e| {
            let mut e = bad_edit(e);
            e.argument = None;
            e.next = Some("nothing was recorded".into());
            Some(e)
        })?;
    let saved = folder
        .save(&name, &project, &history, Some(&loaded.identity))
        .map_err(|e| Some(folder_error("file", e)))?;
    drop(lock);
    let mut warnings = Vec::new();
    if let Some(why) = &saved.flush_error {
        warnings.push(proj::not_flushed(why));
    }
    if let Some(e) = saved.history_error {
        warnings.push(Warning::new(
            "history_not_saved",
            format!("the project was saved, its history wasn't ({e}): undo can't take it back"),
        ));
    }
    Ok(Matched {
        revision: project.revision(),
        label: analysis::STEP_LABEL.to_owned(),
        warnings,
        history_reset,
    })
}

/// The lock on `name`, another call's waited for in tries of
/// [`LOCK_TRY`] up to [`LOCK_WAIT`] in all, the GUI's refused at once;
/// `None` once `stop` is set, read before each try, so that a cancel
/// while another call holds the lock ends the job within one try, well
/// inside [`crate::limits::CANCEL_WAIT`] (tests/exposure.rs holds it
/// under 600 ms, where a wait that heard the stop only at LOCK_WAIT's
/// end took 1.7 s).
fn lock_unless_stopped(
    folder: &ProjectFolder,
    name: &OsStr,
    stop: &AtomicBool,
) -> Result<ProjectLock, Option<ToolError>> {
    let until = Instant::now() + LOCK_WAIT;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(None);
        }
        let left = until.saturating_duration_since(Instant::now());
        match folder.lock(name, By::Mcp, left.min(LOCK_TRY)) {
            Ok(lock) => return Ok(lock),
            Err(FolderError::Locked { holder, .. })
                if holder.as_ref().is_none_or(|h| h.by != By::Gui) && !left.is_zero() => {}
            Err(_) if stop.load(Ordering::Relaxed) => return Err(None),
            Err(e) => return Err(Some(folder_error("file", e))),
        }
    }
}

/// Whether `project` still holds media `media` as `then`, the source its
/// edit saved, as far as its track goes: `stale_basis` saying why not,
/// and whether a track was `measured` under the old one.
fn holds(
    project: &Project,
    media: MediaId,
    then: &DualFisheye,
    measured: bool,
) -> Result<(), ToolError> {
    let now = match project.media_by_id(media).map(|m| &m.source) {
        None => {
            return Err(stale(
                format!("media {media} isn't in the project any more"),
                NOTHING,
            ));
        }
        Some(Source::DualFisheye(d)) => d,
        Some(Source::Equirect {} | Source::EacPair(_)) => {
            return Err(stale(
                format!("media {media} isn't a camera's two lenses any more"),
                NOTHING,
            ));
        }
    };
    analysis::still_holds(then, now).map_err(|s| {
        let (what, next) = match s {
            Stale::Basis => ("tune changed its lens angles or stitch distance", ANEW),
            Stale::Pair => ("tracks, front track, calibration or geometry changed", ANEW),
            Stale::Gains => ("gains changed", SET_MEANWHILE),
        };
        let when = if measured {
            "while its exposure was matched: the track measured under the old one is stale"
        } else {
            "since its Auto edit, before the job measured anything"
        };
        stale(format!("media {media}'s {what} {when}"), next)
    })
}

/// `stale_basis`'s `next` where the media is gone or no longer a pair.
const NOTHING: &str = "nothing was recorded";

/// `stale_basis`'s `next` where the tune's basis or the pair moved: the
/// track is to be measured again.
const ANEW: &str =
    "set_stitch with gains {\"mode\": \"auto\"} again measures it anew; nothing was recorded";

/// `stale_basis`'s `next` where the gains were set meanwhile, which a
/// second Auto behind a first one finds: they are as current as a new
/// match would make them, so the agent isn't sent to measure again.
const SET_MEANWHILE: &str = "the media's gains were set meanwhile, by another exposure match or \
                             an edit; project shows them; nothing was recorded";

/// `stale_basis`, saying why and what next.
fn stale(why: String, next: &str) -> ToolError {
    ToolError::new(codes::STALE_BASIS, why).next(next)
}

/// An analysis's failure as the agent gets it: its code, and its words
/// with the media's file named as the media (F051).
fn failed(e: &AnalysisError, named: &str, proc: &str) -> ToolError {
    let words = e.to_string().replace(proc, named);
    let code = match e {
        AnalysisError::Open { .. } | AnalysisError::Decode { .. } => codes::DECODE_FAILED,
        AnalysisError::Apart { .. } => codes::LENSES_APART,
        AnalysisError::Strips(_) => codes::RENDER_FAILED,
        AnalysisError::Refused(_) => codes::NOT_EQUIRECT,
        AnalysisError::Unmeasured => {
            return ToolError::new(
                codes::BAD_EDIT,
                format!("set_stitch refused, unmeasured: {named}'s exposure: {words}"),
            )
            .next("nothing was recorded; set the gains off or fixed");
        }
        AnalysisError::Cancelled => codes::CANCELLED,
    };
    ToolError::new(
        code,
        format!("{named}'s exposure can't be matched: {words}"),
    )
    .next("nothing was recorded")
}
