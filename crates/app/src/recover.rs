//! Recovery (m5-plan 7, D129): the copies autosave left when the window
//! didn't close cleanly, offered back.
//!
//! A project file's copy is judged as the project opens, on the load job
//! ([`spherecut_core::project::autosave::judge`]): one made over the file
//! as it is now, with changes past it, is offered in a small window,
//! Recover or Discard, before the project opens. Recover opens the copy's
//! project and undo history over the file, counted as unsaved, so that
//! Save writes them; Discard opens the file as it was saved and deletes
//! the copy. A copy made over another file, of another project or none,
//! or one this build can't read, is refused in words and left as it is,
//! until the project's next autosave takes its place or Save removes it.
//!
//! An untitled project's copies, in the config folder's `autosave/`, are
//! listed once at start on a job: those no window holds the lock for are
//! a crash's, and a notice says so, its button opening the Recover
//! window (also File ▸ Recover…), which lists each with its time and
//! offers Recover or Discard. Recovering one takes its lock, reads it on
//! a job and opens it as an untitled project with unsaved changes, the
//! copy then the window's own. Nothing here waits on the UI thread.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use spherecut_core::project::autosave::{Autosave, Found};
use spherecut_core::project::file::{self, MediaStatus};
use spherecut_core::project::folder::{By, FolderError, Kept, ProjectFolder, ProjectLock};
use spherecut_media::doctor::Severity;

use crate::app::AppState;
use crate::autosave::To;
use crate::jobs::{Job, Poll, Threads};
use crate::notices::{Notice, NoticeAction, NoticeKind};
use crate::reframe::{Opened, Pending};

/// The Recover window's title.
pub const RECOVER_WINDOW: &str = "Recover unsaved work";
/// File ▸ Recover…'s item.
pub const RECOVER_ITEM: &str = "Recover…";
/// The offer's window's title.
pub const OFFER_WINDOW: &str = "Unsaved changes";
/// The offer's first button begins so, its time after.
pub const RECOVER_FROM: &str = "Recover unsaved changes from";
/// The offer's and the Recover window's other button.
pub const DISCARD: &str = "Discard";
/// A row's button in the Recover window.
pub const RECOVER: &str = "Recover";
/// The button of the notice for a copy beside a project that isn't the
/// project's, kept aside.
pub const OPEN_KEPT: &str = "Open as untitled";

/// A copy a crash left that opens as an untitled project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Which {
    /// An untitled project's, by its name in the config folder's
    /// `autosave/`.
    Untitled(OsString),
    /// One beside the project file `project` that wasn't the project's,
    /// kept aside there as `name` (the M5.8 review's first finding).
    Kept { project: PathBuf, name: OsString },
}

/// The copy beside a project file just loaded, offered: the project
/// opens once it is answered.
#[derive(Debug)]
struct Offer {
    path: PathBuf,
    file: Opened,
    copy: Box<Autosave>,
    status: Vec<MediaStatus>,
}

/// An untitled project's copy a crash left in the config folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    /// Its name in the folder.
    pub name: OsString,
    /// When it was written, in milliseconds since the Unix epoch, and
    /// what it holds, in words; or why it can't be read.
    pub what: Result<(u64, String), String>,
}

/// A copy read for recovery, with its lock where it is an untitled
/// project's.
#[derive(Debug)]
struct Recovered {
    copy: Autosave,
    status: Vec<MediaStatus>,
    lock: Option<ProjectLock>,
}

/// A listing's answer.
type Listed = Result<Vec<Left>, String>;
/// An untitled copy's read's answer.
type Read = Result<Recovered, String>;

/// Recovery's state in the window.
#[derive(Debug, Default)]
pub struct Recover {
    offer: Option<Offer>,
    /// The untitled copies a crash left, as last listed; none before.
    left: Option<Vec<Left>>,
    /// The Recover window is open.
    pub window: bool,
    /// The list at start is asked for.
    started: bool,
    /// A listing, and whether the window asked for it (else the start).
    listing: Option<(bool, Job<Listed>)>,
    /// The listing's failure, in words, for the window.
    failed: Option<String>,
    /// A copy being read, with which it is and the project generation
    /// that asked.
    recovering: Option<(Which, u64, Job<Read>)>,
    /// The copy beside the open project that wasn't its own, kept aside:
    /// the project file and the copy's name beside it, which the notice's
    /// Open as untitled opens.
    kept: Option<(PathBuf, OsString)>,
    threads: Threads,
}

impl Recover {
    /// A job is running: the window repaints meanwhile.
    pub fn pending(&self) -> bool {
        self.listing.is_some() || self.recovering.is_some()
    }

    /// A copy beside a project file is offered now.
    pub fn offered(&self) -> bool {
        self.offer.is_some()
    }

    /// The untitled copies a crash left, as last listed.
    pub fn left(&self) -> Option<&[Left]> {
        self.left.as_deref()
    }

    /// The offer let go of, unanswered: the file its project was loaded
    /// from let go too, its copy left as it is; and the copy kept aside
    /// beside it forgotten, left where it is.
    pub(crate) fn forget_offer(&mut self) {
        self.offer = None;
        self.kept = None;
    }

    /// The copy beside the open project that wasn't its own, kept aside:
    /// the project file and the copy's name beside it.
    pub fn kept(&self) -> Option<&(PathBuf, OsString)> {
        self.kept.as_ref()
    }

    /// The jobs' threads, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        if let Some((_, job)) = self.listing.take() {
            self.threads.keep(job);
        }
        if let Some((_, _, job)) = self.recovering.take() {
            self.threads.keep(job);
        }
        self.threads.take()
    }
}

/// What the copy found beside the project file at `path` means as it
/// opens: the project `opened` back, to open now, unless a copy with
/// changes past it is offered first, when it opens once that is
/// answered. A copy that isn't offered and whose work the file doesn't
/// hold is said in a notice: kept aside on the load job, where the
/// project's autosaves don't reach it, and one that reads offered to
/// open as an untitled project (the M5.8 review's first finding).
pub(crate) fn found(s: &mut AppState, path: &Path, mut opened: Opened) -> Option<Opened> {
    let now = spherecut_core::project::autosave::now_ms();
    let kept = opened.kept.take();
    match std::mem::replace(&mut opened.autosave, Found::None) {
        Found::None => Some(opened),
        Found::Newer(copy) => {
            let status = std::mem::take(&mut opened.autosave_status);
            s.recover.offer = Some(Offer {
                path: path.to_path_buf(),
                file: opened,
                copy,
                status,
            });
            None
        }
        Found::Older { saved_ms } => {
            // Saved since and its removal missed: the file holds its
            // work, so nothing is said, and the next autosave takes its
            // place.
            tracing::info!(
                "an autosave from {} whose work {} holds was left beside it",
                when(saved_ms),
                path.display()
            );
            Some(opened)
        }
        Found::Other {
            saved_ms,
            base_revision,
        } => {
            let made = match base_revision {
                Some(r) => format!(
                    "it was made over revision {r} of another file, or of this one before \
                     something else saved it, {}",
                    ago(saved_ms, now)
                ),
                None => format!(
                    "it was made for an untitled project, {}",
                    ago(saved_ms, now)
                ),
            };
            let notice = refused(
                s,
                path,
                "An autosave beside this project isn't this project's",
                made,
                kept,
                true,
            );
            s.notices.push(notice);
            Some(opened)
        }
        Found::Unreadable(why) => {
            let notice = refused(
                s,
                path,
                "An autosave beside this project can't be read",
                crate::stitch::drawable(&why),
                kept,
                false,
            );
            s.notices.push(notice);
            Some(opened)
        }
    }
}

/// The notice for a copy beside the project file at `path` that isn't
/// its own: `what` it is and `why`, with where it was `kept` aside (or
/// why not, or none where the window holds no lock there and so writes
/// nothing beside it), and Open as untitled where it `opens`. A copy
/// that couldn't be kept aside keeps this project from being autosaved
/// while it is there.
fn refused(
    s: &mut AppState,
    path: &Path,
    what: &str,
    why: String,
    kept: Option<Result<OsString, String>>,
    opens: bool,
) -> Notice {
    let notice = Notice::new(NoticeKind::AutosaveLeft, Severity::Warning, what);
    match kept {
        Some(Ok(name)) => {
            let shown = name.to_string_lossy().into_owned();
            let notice = notice.impact(format!(
                "{why}; it is kept beside the project as {}, where this project's autosaves \
                 don't reach it{}",
                crate::proxy::printable(&shown),
                if opens {
                    ", and Open as untitled opens it"
                } else {
                    ""
                }
            ));
            if opens {
                s.recover.kept = Some((path.to_path_buf(), name));
                notice.action(NoticeAction::OpenKept)
            } else {
                notice
            }
        }
        Some(Err(e)) => {
            s.autosave.foreign(path);
            notice.impact(format!(
                "{why}; it couldn't be kept aside ({}), so it is left where it is and this \
                 project isn't autosaved while it is there",
                crate::stitch::drawable(&e)
            ))
        }
        None => notice.impact(format!("{why}; it is left as it is")),
    }
}

/// The offer answered: recovered, or discarded.
fn answer_offer(s: &mut AppState, recover: bool) {
    let Some(offer) = s.recover.offer.take() else {
        return;
    };
    let Offer {
        path,
        mut file,
        copy,
        status,
    } = offer;
    if recover {
        let base = file.project.revision();
        let copy = *copy;
        let opened = Opened {
            project: copy.project,
            history: Kept::Kept(copy.history),
            identity: file.identity,
            lock: file.lock.take(),
            status,
            autosave: Found::None,
            autosave_status: Vec::new(),
            kept: None,
        };
        s.opened(Some(path), opened, Some(base));
        let generation = s.reframe.generation();
        s.autosave.adopt(generation, None);
    } else {
        s.opened(Some(path.clone()), file, None);
        let lock = s.reframe.doc.as_ref().and_then(|d| d.lock.clone());
        s.autosave.discard(To::Beside { path, lock });
    }
}

/// Recovery, once a pass: the list at start asked for, and the jobs'
/// answers taken. Never waits.
pub(crate) fn tick(s: &mut AppState) {
    if !s.recover.started && s.autosave.root.is_some() {
        s.recover.started = true;
        list(s, false);
    }
    poll_listing(s);
    poll_recovering(s);
}

/// The untitled copies listed again, on a job; `asked` by the window,
/// or at start.
fn list(s: &mut AppState, asked: bool) {
    let Some(root) = s.autosave.root.clone() else {
        s.recover.left = Some(Vec::new());
        return;
    };
    if let Some((_, job)) = s.recover.listing.take() {
        s.recover.threads.keep(job);
    }
    let job = Job::spawn("list autosaves", move || left_in(&root));
    s.recover.listing = Some((asked, job));
}

/// The copies in `root` no window holds, each read for its time and
/// what it holds, newest first. No folder there is none left.
fn left_in(root: &Path) -> Result<Vec<Left>, String> {
    let folder = match ProjectFolder::open(root) {
        Ok(f) => f,
        Err(FolderError::Io { source, .. }) if source.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut left = Vec::new();
    for name in folder.autosaved().map_err(|e| e.to_string())? {
        // A window holds it: its own unsaved work, not a crash's.
        if !matches!(folder.holder(&name), Ok(None)) {
            continue;
        }
        let what = match folder.read_autosave(&name) {
            Ok(Some(a)) => Ok((a.saved_ms, holds(&a))),
            Ok(None) => continue,
            Err(why) => Err(why),
        };
        left.push(Left { name, what });
    }
    left.sort_by_key(|l| std::cmp::Reverse(l.what.as_ref().map_or(0, |w| w.0)));
    Ok(left)
}

/// What a copy holds, in words: its sequence's name and how many media
/// and clips.
fn holds(a: &Autosave) -> String {
    let p = &a.project;
    let media = p.media().len();
    let clips: usize = p.the_sequence().tracks.iter().map(|t| t.clips.len()).sum();
    format!(
        "{}: {media} media, {clips} {}",
        crate::proxy::printable(&p.the_sequence().name),
        if clips == 1 { "clip" } else { "clips" },
    )
}

fn poll_listing(s: &mut AppState) {
    let Some((asked, job)) = s.recover.listing.take() else {
        return;
    };
    let listed = match job.poll() {
        Poll::Pending => {
            s.recover.listing = Some((asked, job));
            return;
        }
        Poll::Done(r) => r,
        Poll::Lost => Err("the listing ended without an answer".to_owned()),
    };
    match listed {
        Ok(left) => {
            s.recover.failed = None;
            if !asked && !left.is_empty() {
                s.notices.push(left_notice(&left));
            }
            if left.is_empty() {
                s.notices.retain(|k| *k != NoticeKind::Recover);
            }
            s.recover.left = Some(left);
        }
        Err(why) => {
            tracing::warn!("the autosave folder can't be listed: {why}");
            s.recover.failed = Some(why);
            s.recover.left = Some(Vec::new());
        }
    }
}

/// The notice at start for untitled copies a crash left.
fn left_notice(left: &[Left]) -> Notice {
    let now = spherecut_core::project::autosave::now_ms();
    let newest = left.iter().find_map(|l| l.what.as_ref().ok().map(|w| w.0));
    let n = left.len();
    let what = if n == 1 {
        "An untitled project's unsaved work was left by a crash".to_owned()
    } else {
        format!("{n} untitled projects' unsaved work was left by a crash")
    };
    let impact = match newest {
        Some(ms) => format!(
            "the newest is from {}: Recover… lists them, to recover or discard",
            ago(ms, now)
        ),
        None => "Recover… lists them, to recover or discard".to_owned(),
    };
    Notice::new(NoticeKind::Recover, Severity::Warning, what)
        .impact(impact)
        .action(NoticeAction::Recover)
}

/// File ▸ Recover…, or the notice's button: the window, listed afresh.
pub fn open_window(s: &mut AppState) {
    s.recover.window = true;
    list(s, true);
}

/// The untitled copy `name` recovered, the open project let go of first
/// as the user chooses.
fn ask_untitled(s: &mut AppState, name: OsString) {
    s.recover.window = false;
    s.unless_unsaved(Pending::Recover(Which::Untitled(name)));
}

/// The notice's Open as untitled: the copy kept aside beside the open
/// project opened as an untitled project, the open project let go of
/// first as the user chooses.
pub(crate) fn ask_kept(s: &mut AppState) {
    if let Some((project, name)) = s.recover.kept.clone() {
        s.unless_unsaved(Pending::Recover(Which::Kept { project, name }));
    }
}

/// The step [`ask_untitled`] or [`ask_kept`] asked for, taken once the
/// open project is let go of: the copy read on a job, an untitled
/// project's under its lock.
pub(crate) fn recover_copy(s: &mut AppState, which: Which) {
    let root = s.autosave.root.clone();
    let generation = s.reframe.generation();
    let w = which.clone();
    let job = Job::spawn("recover autosave", move || match &w {
        Which::Untitled(name) => match &root {
            Some(root) => read_untitled(root, name),
            None => Err("there is no folder for untitled projects' autosaves".to_owned()),
        },
        Which::Kept { project, name } => read_kept(project, name),
    });
    if let Some((_, _, old)) = s.recover.recovering.replace((which, generation, job)) {
        s.recover.threads.keep(old);
    }
}

/// The copy `name` in `root`, read under its lock, which no other
/// window may hold.
fn read_untitled(root: &Path, name: &std::ffi::OsStr) -> Result<Recovered, String> {
    let folder = ProjectFolder::open(root).map_err(|e| e.to_string())?;
    let lock = folder
        .lock(name, By::Gui, Duration::ZERO)
        .map_err(|e| e.to_string())?;
    let copy = folder
        .read_autosave(name)?
        .ok_or("it isn't there any more")?;
    let status = file::media_status(&copy.project);
    Ok(Recovered {
        copy,
        status,
        lock: Some(lock),
    })
}

/// The copy kept aside as `name` beside the project file `project`.
fn read_kept(project: &Path, name: &std::ffi::OsStr) -> Result<Recovered, String> {
    let (folder, _) = ProjectFolder::of_file(project).map_err(|e| e.to_string())?;
    let copy = folder.read_kept(name)?;
    let status = file::media_status(&copy.project);
    Ok(Recovered {
        copy,
        status,
        lock: None,
    })
}

fn poll_recovering(s: &mut AppState) {
    let Some((which, generation, job)) = s.recover.recovering.take() else {
        return;
    };
    let read = match job.poll() {
        Poll::Pending => {
            s.recover.recovering = Some((which, generation, job));
            return;
        }
        Poll::Done(r) => r,
        Poll::Lost => Err("the read ended without an answer".to_owned()),
    };
    // Another project opened meanwhile: the copy is left for later.
    if generation != s.reframe.generation() || s.reframe.doc.is_some() {
        return;
    }
    if let (Which::Untitled(name), Some(left)) = (&which, &mut s.recover.left) {
        left.retain(|l| l.name != *name);
        if left.is_empty() {
            s.notices.retain(|k| *k != NoticeKind::Recover);
        }
    }
    match read {
        Ok(Recovered { copy, status, lock }) => {
            let opened = Opened {
                project: copy.project,
                history: Kept::Kept(copy.history),
                identity: None,
                lock: None,
                status,
                autosave: Found::None,
                autosave_status: Vec::new(),
                kept: None,
            };
            s.opened(None, opened, None);
            let generation = s.reframe.generation();
            match which {
                Which::Untitled(name) => {
                    let untitled = lock.map(|l| (name, Arc::new(l)));
                    s.autosave.adopt(generation, untitled);
                }
                // The copy kept aside is the window's own now: Save and a
                // clean exit remove it, as they remove an untitled
                // project's.
                Which::Kept { project, name } => {
                    s.autosave.adopt(generation, None);
                    s.autosave.adopt_kept(project, name);
                }
            }
        }
        Err(why) => s.notices.push(
            Notice::new(
                NoticeKind::Recover,
                Severity::Warning,
                "This unsaved work can't be recovered",
            )
            .impact(format!(
                "{}; it is left as it is",
                crate::stitch::drawable(&why)
            )),
        ),
    }
}

/// The untitled copy `name` deleted, as the Recover window's Discard
/// asks.
fn discard_untitled(s: &mut AppState, name: OsString) {
    let Some(root) = s.autosave.root.clone() else {
        return;
    };
    s.autosave.discard(To::Untitled {
        root,
        name: name.clone(),
        lock: None,
    });
    if let Some(left) = &mut s.recover.left {
        left.retain(|l| l.name != name);
        if left.is_empty() {
            s.notices.retain(|k| *k != NoticeKind::Recover);
        }
    }
}

/// The offer's window and the Recover window, each in the manner of the
/// project's "Save changes?" window.
pub fn windows(s: &mut AppState, ctx: &egui::Context) {
    offer_window(s, ctx);
    recover_window(s, ctx);
}

fn offer_window(s: &mut AppState, ctx: &egui::Context) {
    let Some(offer) = &s.recover.offer else {
        return;
    };
    let now = spherecut_core::project::autosave::now_ms();
    let name = crate::proxy::file_name(&offer.path);
    let saved = offer.copy.saved_ms;
    let mut answer = None;
    egui::Window::new(OFFER_WINDOW)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(format!(
                "{name} has changes that weren't saved, autosaved at {} ({}).",
                when(saved),
                ago(saved, now)
            ));
            ui.label(
                "Recover opens them as unsaved changes, with their undo steps; \
                 Discard opens the file as it was saved and deletes them.",
            );
            ui.horizontal(|ui| {
                if ui
                    .button(format!("{RECOVER_FROM} {}", ago(saved, now)))
                    .clicked()
                {
                    answer = Some(true);
                }
                if ui.button(DISCARD).clicked() {
                    answer = Some(false);
                }
            });
        });
    if let Some(recover) = answer {
        answer_offer(s, recover);
    }
}

fn recover_window(s: &mut AppState, ctx: &egui::Context) {
    if !s.recover.window {
        return;
    }
    let now = spherecut_core::project::autosave::now_ms();
    let mut asked: Option<(bool, OsString)> = None;
    let mut close = false;
    let listing = s.recover.listing.is_some();
    egui::Window::new(RECOVER_WINDOW)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            match (&s.autosave.root, &s.recover.left, &s.recover.failed) {
                (None, ..) => {
                    ui.label("Untitled projects aren't autosaved: there is no config folder.");
                }
                (Some(root), _, Some(why)) => {
                    ui.label(format!(
                        "{} can't be listed: {}",
                        crate::proxy::printable(&root.display().to_string()),
                        crate::stitch::drawable(why)
                    ));
                }
                (Some(_), None, None) => {
                    ui.label("Looking…");
                }
                (Some(_), Some(left), None) if left.is_empty() && !listing => {
                    ui.label("No untitled project's unsaved work was left by a crash.");
                }
                (Some(_), Some(left), None) => {
                    ui.label("Untitled projects' unsaved work a crash left:");
                    for l in left {
                        ui.horizontal(|ui| match &l.what {
                            Ok((ms, holds)) => {
                                ui.label(format!(
                                    "{holds}, from {} ({})",
                                    when(*ms),
                                    ago(*ms, now)
                                ));
                                if ui.button(RECOVER).clicked() {
                                    asked = Some((true, l.name.clone()));
                                }
                                if ui.button(DISCARD).clicked() {
                                    asked = Some((false, l.name.clone()));
                                }
                            }
                            Err(why) => {
                                ui.label(format!(
                                    "{} can't be recovered: {}; it is left as it is",
                                    crate::proxy::printable(&l.name.to_string_lossy()),
                                    crate::stitch::drawable(why)
                                ));
                            }
                        });
                    }
                }
            }
            if ui.button("Close").clicked() {
                close = true;
            }
        });
    if close {
        s.recover.window = false;
    }
    match asked {
        Some((true, name)) => ask_untitled(s, name),
        Some((false, name)) => discard_untitled(s, name),
        None => {}
    }
}

/// A time since the Unix epoch in milliseconds, in words: its clock time
/// and date in UTC, as "14:05 UTC on 2 January 2027". Pure.
pub fn when(ms: u64) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let (y, m, d, hours, minutes, _) = spherecut_core::project::autosave::civil(ms);
    let month = MONTHS.get((m as usize).wrapping_sub(1)).unwrap_or(&"?");
    format!("{hours:02}:{minutes:02} UTC on {d} {month} {y}")
}

/// How long before `now` the time `ms` was, in words: "less than a
/// minute ago", "3 minutes ago", "2 hours ago", "5 days ago". Pure.
pub fn ago(ms: u64, now: u64) -> String {
    let mins = now.saturating_sub(ms) / 60_000;
    let (n, unit) = match mins {
        0 => return "less than a minute ago".to_owned(),
        1..60 => (mins, "minute"),
        60..1440 => (mins / 60, "hour"),
        _ => (mins / 1440, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_said_in_words() {
        assert_eq!(when(0), "00:00 UTC on 1 January 1970");
        // 2027-01-02 14:05:30 UTC.
        assert_eq!(when(1_798_898_730_000), "14:05 UTC on 2 January 2027");
        // A leap day.
        assert_eq!(when(951_782_400_000), "00:00 UTC on 29 February 2000");
        let now = 1_798_898_730_000;
        assert_eq!(ago(now - 30_000, now), "less than a minute ago");
        assert_eq!(ago(now - 60_000, now), "1 minute ago");
        assert_eq!(ago(now - 3 * 60_000, now), "3 minutes ago");
        assert_eq!(ago(now - 2 * 3_600_000, now), "2 hours ago");
        assert_eq!(ago(now - 5 * 86_400_000, now), "5 days ago");
        // A time after now, from a clock moved back, is just now.
        assert_eq!(ago(now + 60_000, now), "less than a minute ago");
    }
}
