//! Autosave (m5-plan 7, D129): a copy of a project and its undo history
//! that the window writes while the project has changes not saved, so
//! that a crash loses at most a minute of work.
//!
//! The copy of a project saved as `trip.spherecut` is
//! `.trip.spherecut.autosave` beside it, written through a temporary file
//! and a rename as the project file is (D16), under the lock the window
//! holds for the project (D57). It is never the project file: only Save
//! writes that. An untitled project's copy goes in the config folder's
//! `autosave/`, under a name of its own and a lock the window takes for
//! it, so that another window tells one left by a crash from one still
//! being written.
//!
//! ```json
//! {
//!   "format": "spherecut.autosave",
//!   "schema": 1,
//!   "saved_ms": 1798000000000,
//!   "base": {"revision": 41, "bytes": 18211, "hash": "9f0c2a7e51b3d864"},
//!   "project": {"format": "spherecut.project", "schema": 6, ...},
//!   "history": {"steps": [...], "cursor": 3, "limit": 1000}
//! }
//! ```
//!
//! `base` is the project file the copy was made over, as it was loaded or
//! last saved: its project's revision, its size and the FNV-1a 64 of its
//! bytes, or null for an untitled project. An open offers the copy back
//! only when that base is the file as it is now and the copy has changes
//! past it ([`judge`]): by the file's contents, not its time, which a
//! copy of the folder or a clock set back would change. `project` is the
//! project file's own text as a value, its media paths relative to the
//! copy's folder, read back through [`file::from_json`] with every
//! migration and check; `history` is as a history file holds it, its
//! patch paths relative to that folder too.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Project;
use super::file;
use super::folder::Identity;
use super::history::History;

/// The `format` every autosave names.
pub const FORMAT: &str = concat!(crate::brand::slug!(), ".autosave");
/// The autosave schema this build writes, and the newest it reads.
pub const SCHEMA: u64 = 1;
/// The largest autosave read: a project file and its history at their
/// largest, and the envelope.
pub const MAX_BYTES: u64 = file::MAX_FILE_BYTES + (super::folder::MAX_HISTORY_BYTES as u64) + 4096;
/// What the file beside a project is called: `.<name>.autosave`.
pub const SIDE: &str = "autosave";

/// The project file an autosave was made over, as it was loaded or last
/// saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Base {
    /// The project's revision in that file.
    pub revision: u64,
    /// The file's size in bytes.
    pub bytes: u64,
    /// FNV-1a 64 of the file's bytes, as 16 hex digits.
    pub hash: String,
}

impl Base {
    /// The file that was `identity` when loaded or saved, holding the
    /// project at `revision`.
    pub fn of(identity: &Identity, revision: u64) -> Base {
        Base {
            revision,
            bytes: identity.size(),
            hash: format!("{:016x}", identity.hash()),
        }
    }

    /// Whether the file loaded as `identity`, holding the project at
    /// `revision`, is this one, by its contents: a copy of the folder
    /// (another device and inode, another time) is the same file.
    pub fn is(&self, identity: &Identity, revision: u64) -> bool {
        *self == Base::of(identity, revision)
    }
}

/// A project and its history as an autosave holds them.
#[derive(Debug, Clone, PartialEq)]
pub struct Autosave {
    /// When it was written, in milliseconds since the Unix epoch.
    pub saved_ms: u64,
    /// The project file it was made over; `None` for an untitled project.
    pub base: Option<Base>,
    pub project: Project,
    pub history: History,
}

/// What an open makes of the autosave beside the project file it opened
/// (m5-plan 7).
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// None is there.
    None,
    /// Made over the file as it is now, with changes past it: offered
    /// back.
    Newer(Box<Autosave>),
    /// Made over an earlier state of the file, which the file provably
    /// holds the copy's work past: its project is the copy's, or its
    /// history holds the copy's steps. Most likely saved since, the copy's
    /// removal missed. Not offered, and nothing lost when the project's
    /// next autosave takes its place.
    Older { saved_ms: u64 },
    /// Made over another file, or none: another project's copy, an
    /// untitled project's, or this project's before something else
    /// changed the file (an agent, a text editor), which recovering it
    /// would undo. Not offered, and kept aside, since its work is in no
    /// file.
    Other {
        saved_ms: u64,
        /// The revision of the file it was made over, if any.
        base_revision: Option<u64>,
    },
    /// There, but not an autosave this build reads, in words. Kept aside.
    Unreadable(String),
}

/// What `read` (the autosave beside a project file, read and loaded, or
/// why it couldn't be) says against that file as it was loaded now,
/// `identity` holding `project`, with the history kept beside it, if one
/// was. A copy not made over this file is older only where the file
/// provably holds its work ([`descends`]): a revision counts steps, not
/// where they came from, so an agent's edits after a crash reach the
/// copy's revision without holding any of its changes.
pub fn judge(
    read: Result<Option<Autosave>, String>,
    identity: &Identity,
    project: &Project,
    history: Option<&History>,
) -> Found {
    let a = match read {
        Ok(None) => return Found::None,
        Ok(Some(a)) => a,
        Err(why) => return Found::Unreadable(why),
    };
    let revision = project.revision();
    match &a.base {
        Some(b) if b.is(identity, revision) && a.project.revision() > revision => {
            Found::Newer(Box::new(a))
        }
        Some(b) if b.is(identity, revision) => Found::Older {
            saved_ms: a.saved_ms,
        },
        Some(_) if descends(&a, project, history) => Found::Older {
            saved_ms: a.saved_ms,
        },
        base => Found::Other {
            saved_ms: a.saved_ms,
            base_revision: base.as_ref().map(|b| b.revision),
        },
    }
}

/// Whether the file holding `project`, with `history` beside it, holds
/// the work of the copy `a`: its project is the copy's, or the history
/// holds the steps the copy had done, in order, up to the last of them
/// (as many of them as it kept, a history dropping its oldest steps
/// first). Redo steps count: a save after undoing some still holds them.
pub fn descends(a: &Autosave, project: &Project, history: Option<&History>) -> bool {
    if project.same_content(&a.project) {
        return true;
    }
    let done = &a.history.steps()[..a.history.cursor()];
    let (Some(last), Some(h)) = (done.last(), history) else {
        return false;
    };
    let steps = h.steps();
    steps.iter().enumerate().any(|(j, s)| {
        let n = (j + 1).min(done.len());
        s == last && steps[j + 1 - n..=j] == done[done.len() - n..]
    })
}

/// A time since the Unix epoch in milliseconds as the civil date and
/// time in UTC: year, month (1 to 12), day (1 to 31), hours, minutes and
/// seconds, proleptic Gregorian. Pure.
pub fn civil(ms: u64) -> (i64, u32, u32, u32, u32, u32) {
    let secs = ms / 1000;
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX / 2);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let in_day = u32::try_from(secs % 86_400).unwrap_or(0);
    (
        y,
        u32::try_from(m).unwrap_or(1),
        u32::try_from(d).unwrap_or(1),
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60,
    )
}

/// The stamp a copy kept aside is named by, its time in UTC:
/// `20270102T140530Z`. Pure.
pub fn stamp(ms: u64) -> String {
    let (y, m, d, h, min, s) = civil(ms);
    format!("{y:04}{m:02}{d:02}T{h:02}{min:02}{s:02}Z")
}

#[derive(Serialize)]
struct AutosaveOut<'a> {
    format: &'static str,
    schema: u64,
    saved_ms: u64,
    base: Option<&'a Base>,
    project: Value,
    history: &'a History,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AutosaveIn {
    format: String,
    schema: u64,
    saved_ms: u64,
    base: Option<Base>,
    project: Value,
    history: History,
}

/// An autosave's bytes: `project_text` (the project file's text, its
/// paths already relative to the autosave's folder) and `history` (its
/// patch paths relative too), made over `base`, written at `saved_ms`.
pub(crate) fn to_bytes(
    project_text: &str,
    history: &History,
    base: Option<&Base>,
    saved_ms: u64,
) -> Result<Vec<u8>, String> {
    let project: Value = serde_json::from_str(project_text).map_err(|e| e.to_string())?;
    let out = AutosaveOut {
        format: FORMAT,
        schema: SCHEMA,
        saved_ms,
        base,
        project,
        history,
    };
    let mut bytes = serde_json::to_vec(&out).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    Ok(bytes)
}

/// An autosave read from `bytes`, its project's relative paths taken
/// against `folder`, as the project file's are; its history's patch paths
/// are left for the caller to take against the folder. Refused in words:
/// not an autosave, a newer schema, or a project that doesn't load.
pub(crate) fn from_bytes(
    bytes: &[u8],
    folder: &std::path::Path,
) -> Result<(u64, Option<Base>, Project, History), String> {
    let a: AutosaveIn =
        serde_json::from_slice(bytes).map_err(|e| format!("not an autosave: {e}"))?;
    if a.format != FORMAT {
        return Err(format!("its format is {:?}, not {FORMAT:?}", a.format));
    }
    if a.schema > SCHEMA {
        return Err(format!(
            "written by a newer Spherecut (autosave schema {}); this one reads schema {SCHEMA}",
            a.schema
        ));
    }
    let text = serde_json::to_string(&a.project).map_err(|e| e.to_string())?;
    let (project, schema) =
        file::from_json_of_schema(&text, folder).map_err(|e| format!("its project: {e}"))?;
    let mut history = a.history;
    if schema < 6 {
        file::history_before_6(&mut history, &project);
    }
    Ok((a.saved_ms, a.base, project, history))
}

/// Milliseconds since the Unix epoch, now.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}
