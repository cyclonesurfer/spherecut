//! Autosave in the window (m5-plan 7, D129): while the open project has
//! changes not saved, a copy of it and its undo history is written every
//! [`INTERVAL`] and when the window loses the keyboard focus, so that a
//! crash loses at most a minute of work.
//!
//! A project with a file is copied beside it, `.<name>.autosave`, under
//! the lock the window holds for it ([`spherecut_core::project::autosave`]);
//! an untitled project into the config folder's `autosave/` under a name
//! of its own, whose lock the window takes for it. The copy never touches
//! the project file: Save writes that. Save removes the copy, and so do a
//! clean exit and a close or open that lets the project go, the user
//! having saved or chosen not to; a crash leaves it for the next open
//! ([`crate::recover`]).
//!
//! The writes and removals run in order on one worker thread, `autosave`,
//! which the UI thread sends each to and polls for what became of it, so
//! a removal after a save never overtakes a write asked for before it. A
//! write that fails says so once, in a notice, and is tried again at the
//! next interval; one that succeeds takes that notice down.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spherecut_core::project::autosave::Base;
use spherecut_core::project::folder::{
    AUTOSAVE_ROOM, By, ProjectFolder, ProjectLock, autosave_fits,
};
use spherecut_core::project::{History, Project};
use spherecut_media::doctor::Severity;

use crate::app::AppState;
use crate::notices::{Notice, NoticeKind};

/// How long changes wait to be copied, from the first not yet copied.
pub const INTERVAL: Duration = Duration::from_secs(60);

/// The folder an untitled project's copies go in:
/// `$XDG_CONFIG_HOME/spherecut/autosave`, else
/// `$HOME/.config/spherecut/autosave`, else none; and none under a smoke
/// run, which writes nothing there. `var` gives a variable's value by its
/// name. Pure: no I/O.
pub fn root_for(var: impl Fn(&str) -> Option<std::ffi::OsString>, smoke: bool) -> Option<PathBuf> {
    if smoke {
        return None;
    }
    Some(
        spherecut_core::dirs::config_home_from(var)?
            .join("spherecut")
            .join("autosave"),
    )
}

/// A fresh name for an untitled project's copies in the config folder's
/// `autosave/`: no other project, in this window or another, takes it.
pub fn untitled_name() -> OsString {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    OsString::from(format!(
        "untitled-{}-{}-{n}.{}",
        std::process::id(),
        spherecut_core::project::autosave::now_ms(),
        spherecut_core::project::file::EXTENSION
    ))
}

/// Where a copy is written or removed.
#[derive(Debug, Clone)]
pub(crate) enum To {
    /// Beside the project file at `path`, under `lock`, the window's for
    /// it: none only for a removal, which then takes it for a moment if
    /// no one holds it, and otherwise leaves the copy.
    Beside {
        path: PathBuf,
        lock: Option<Arc<ProjectLock>>,
    },
    /// In `root`, the config folder's `autosave/`, as `name`, under the
    /// worker's lock for that name, taken at the first write; `lock`, when
    /// given, is one taken already (a copy recovered), which the worker
    /// keeps from then on.
    Untitled {
        root: PathBuf,
        name: OsString,
        lock: Option<Arc<ProjectLock>>,
    },
    /// A copy kept aside as `name` beside the project file `project`
    /// (recovery keeps one that isn't the project's), for a removal only,
    /// which needs no lock.
    Kept { project: PathBuf, name: OsString },
}

/// What the worker is asked to do.
#[derive(Debug)]
enum Op {
    Write {
        to: To,
        project: Box<Project>,
        history: Box<History>,
        base: Option<Base>,
        /// The project's generation and revision, sent back.
        key: (u64, u64),
    },
    Remove {
        to: To,
    },
    /// The worker held until the test lets it go, so that a test sends
    /// ops behind one under way.
    #[cfg(test)]
    Hold(Receiver<()>),
}

/// What became of an op.
#[derive(Debug)]
enum Outcome {
    Written { key: (u64, u64) },
    Failed { key: (u64, u64), why: String },
    Removed,
}

/// The worker thread and its two channels.
#[derive(Debug)]
struct Worker {
    tx: Sender<Op>,
    rx: Receiver<Outcome>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn spawn() -> Option<Worker> {
        let (tx, ops) = mpsc::channel();
        let (out, rx) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("autosave".into())
            .spawn(move || work(&ops, &out));
        match thread {
            Ok(h) => Some(Worker {
                tx,
                rx,
                thread: Some(h),
            }),
            Err(e) => {
                tracing::error!(error = %e, "the autosave thread can't start");
                None
            }
        }
    }
}

/// The worker's loop: each op in the order sent, until the window lets
/// the sender go, every op sent before then done even once no one takes
/// the outcomes (the M5.8 review's second finding: a clean exit's removal
/// was lost behind a write under way). It holds an untitled project's
/// lock from its first write until its removal.
#[expect(
    clippy::disallowed_methods,
    reason = "the autosave worker waits for its next op, off the UI thread"
)]
fn work(ops: &Receiver<Op>, out: &Sender<Outcome>) {
    let mut untitled: HashMap<OsString, Arc<ProjectLock>> = HashMap::new();
    while let Ok(op) = ops.recv() {
        let outcome = match op {
            Op::Write {
                to,
                project,
                history,
                base,
                key,
            } => match write(&to, &project, &history, base.as_ref(), &mut untitled) {
                Ok(()) => Outcome::Written { key },
                Err(why) => Outcome::Failed { key, why },
            },
            Op::Remove { to } => {
                if let Err(why) = remove(to, &mut untitled) {
                    tracing::warn!("an autosave wasn't removed: {why}");
                }
                Outcome::Removed
            }
            #[cfg(test)]
            Op::Hold(until) => {
                let _ = until.recv();
                Outcome::Removed
            }
        };
        // The window gone (a clean exit), the outcome is no one's: the
        // ops behind it are still done.
        let _ = out.send(outcome);
    }
}

/// A copy written as `to` says, in words why not.
fn write(
    to: &To,
    project: &Project,
    history: &History,
    base: Option<&Base>,
    untitled: &mut HashMap<OsString, Arc<ProjectLock>>,
) -> Result<(), String> {
    let now = spherecut_core::project::autosave::now_ms();
    match to {
        To::Beside { path, lock } => {
            let lock = lock
                .as_ref()
                .ok_or("the window holds no lock for the project's folder")?;
            let (folder, name) = ProjectFolder::of_file(path).map_err(|e| e.to_string())?;
            folder
                .write_autosave(&name, project, history, base, now, lock)
                .map_err(|e| e.to_string())
        }
        To::Untitled { root, name, lock } => {
            make_root(root)?;
            let folder = ProjectFolder::open(root).map_err(|e| e.to_string())?;
            if let Some(l) = lock {
                untitled.insert(name.clone(), l.clone());
            }
            let lock = match untitled.get(name) {
                Some(l) => l.clone(),
                None => {
                    let l = Arc::new(
                        folder
                            .lock(name, By::Gui, Duration::ZERO)
                            .map_err(|e| e.to_string())?,
                    );
                    untitled.insert(name.clone(), l.clone());
                    l
                }
            };
            folder
                .write_autosave(name, project, history, None, now, &lock)
                .map_err(|e| e.to_string())
        }
        To::Kept { .. } => Err("a copy kept aside is never written".to_owned()),
    }
}

/// The config folder's `autosave/`, made private where it isn't there.
fn make_root(root: &Path) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    spherecut_core::may_block("making the autosave folder");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(root)
        .map_err(|e| format!("{}: {e}", root.display()))
}

/// A copy removed as `to` says. An untitled project's lock file goes
/// with its copy, once the worker holds the only hold on its lock.
fn remove(to: To, untitled: &mut HashMap<OsString, Arc<ProjectLock>>) -> Result<(), String> {
    match to {
        To::Beside { path, lock } => {
            let (folder, name) = ProjectFolder::of_file(&path).map_err(|e| e.to_string())?;
            let lock = match lock {
                Some(l) => l,
                // Taken for a moment, or the copy left to whoever holds it.
                None => match folder.lock(&name, By::Gui, Duration::ZERO) {
                    Ok(l) => Arc::new(l),
                    Err(_) => return Ok(()),
                },
            };
            folder
                .remove_autosave(&name, &lock)
                .map(drop)
                .map_err(|e| e.to_string())
        }
        To::Untitled { root, name, lock } => {
            let folder = ProjectFolder::open(&root).map_err(|e| e.to_string())?;
            let held = untitled.remove(&name);
            let lock = match lock.or(held) {
                Some(l) => l,
                None => match folder.lock(&name, By::Gui, Duration::ZERO) {
                    Ok(l) => Arc::new(l),
                    Err(_) => return Ok(()),
                },
            };
            folder
                .remove_autosave(&name, &lock)
                .map_err(|e| e.to_string())?;
            match Arc::try_unwrap(lock) {
                Ok(l) => folder.remove_lock(&name, l).map_err(|e| e.to_string()),
                Err(_) => Ok(()),
            }
        }
        To::Kept { project, name } => {
            let (folder, file) = ProjectFolder::of_file(&project).map_err(|e| e.to_string())?;
            folder
                .remove_kept(&file, &name)
                .map(drop)
                .map_err(|e| e.to_string())
        }
    }
}

/// The window's autosave.
#[derive(Debug)]
pub struct Autosaver {
    /// The config folder's `autosave/`, where an untitled project's copies
    /// go, which `run` sets through [`crate::run::configure`]: none under
    /// a smoke run, and none in a test unless the test sets it, where an
    /// untitled project isn't copied.
    pub root: Option<PathBuf>,
    /// How far the tests have moved the autosave's clock past the real
    /// one: each pass's time is `Instant::now()` plus this. The app never
    /// sets it.
    #[doc(hidden)]
    pub ahead: Duration,
    worker: Option<Worker>,
    /// Ops sent whose outcome hasn't come back.
    in_flight: usize,
    /// The project generation the fields below are of.
    generation: u64,
    /// When the changes not yet copied are due to be: set by the first.
    due: Option<Instant>,
    /// The revision last sent to be copied, or none.
    sent: Option<u64>,
    /// A failure is up in a notice: another says nothing more until a
    /// write succeeds.
    failed: bool,
    /// The untitled project's name in `root`, once it has one.
    untitled: Option<OsString>,
    /// The lock a recovered untitled copy came with, handed to the worker
    /// with the next op.
    untitled_lock: Option<Arc<ProjectLock>>,
    /// The copy in this project's place is the window's own: written in
    /// this session, or recovered. Save, a clean exit and a close remove
    /// it; one the window found and didn't write is left alone.
    owned: bool,
    /// The window had the keyboard focus last pass.
    focused: bool,
    /// A project file beside which a copy that isn't the project's sits,
    /// not kept aside: nothing is written over it or removes it.
    foreign: Option<PathBuf>,
    /// A copy kept aside beside a project file that the open project was
    /// recovered from, the window's own: the project file and its name
    /// there. Save, a clean exit and a close remove it.
    kept: Option<(PathBuf, OsString)>,
}

impl Default for Autosaver {
    fn default() -> Autosaver {
        Autosaver {
            root: None,
            ahead: Duration::ZERO,
            worker: None,
            in_flight: 0,
            generation: 0,
            due: None,
            sent: None,
            failed: false,
            untitled: None,
            untitled_lock: None,
            owned: false,
            focused: true,
            foreign: None,
            kept: None,
        }
    }
}

impl Autosaver {
    /// An op is on its way: the window repaints meanwhile, so that its
    /// outcome is taken.
    pub fn pending(&self) -> bool {
        self.in_flight > 0
    }

    /// When the next copy is due, in the autosave's clock, if one is.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// The untitled project's name in the config folder's `autosave/`,
    /// once it has one.
    pub fn untitled(&self) -> Option<&OsStr> {
        self.untitled.as_deref()
    }

    /// The autosave's time now: the real clock, moved on by the tests'
    /// [`Autosaver::ahead`].
    pub fn now(&self) -> Instant {
        Instant::now() + self.ahead
    }

    fn reset(&mut self, generation: u64) {
        self.generation = generation;
        self.due = None;
        self.sent = None;
        self.failed = false;
        self.untitled = None;
        self.untitled_lock = None;
        self.owned = false;
        self.kept = None;
    }

    fn send(&mut self, op: Op) {
        if self.worker.is_none() {
            self.worker = Worker::spawn();
        }
        let Some(w) = &self.worker else {
            return;
        };
        if w.tx.send(op).is_ok() {
            self.in_flight += 1;
        }
    }

    /// The removal of this project's copy, where it is the window's own,
    /// sent: `path` and `lock` are the project file's, if it has one.
    fn remove_own(&mut self, path: Option<&Path>, lock: Option<Arc<ProjectLock>>) {
        self.remove_kept();
        if !self.owned {
            return;
        }
        self.owned = false;
        if let Some(name) = self.untitled.take() {
            if let Some(root) = self.root.clone() {
                let lock = self.untitled_lock.take();
                self.send(Op::Remove {
                    to: To::Untitled { root, name, lock },
                });
            }
        } else if let Some(path) = path {
            self.send(Op::Remove {
                to: To::Beside {
                    path: path.to_path_buf(),
                    lock,
                },
            });
        }
    }

    /// The copy the open project will be written to, taken over from a
    /// recovery: an untitled project's `name` in the config folder and
    /// the `lock` taken for it, or none for a project with a file; either
    /// way the window's own, so that Save and a clean exit remove it.
    pub(crate) fn adopt(
        &mut self,
        generation: u64,
        untitled: Option<(OsString, Arc<ProjectLock>)>,
    ) {
        self.reset(generation);
        self.owned = true;
        if let Some((name, lock)) = untitled {
            self.untitled = Some(name);
            self.untitled_lock = Some(lock);
        }
    }

    /// The copy kept aside as `name` beside the project file `project`,
    /// which the open project was recovered from: the window's own from
    /// now on, removed by Save, a clean exit and a close.
    pub(crate) fn adopt_kept(&mut self, project: PathBuf, name: OsString) {
        self.kept = Some((project, name));
    }

    /// The copy kept aside that the open project came from, removed.
    fn remove_kept(&mut self) {
        if let Some((project, name)) = self.kept.take() {
            self.send(Op::Remove {
                to: To::Kept { project, name },
            });
        }
    }

    /// Beside the project file at `path` sits a copy that isn't the
    /// project's and couldn't be kept aside: nothing of this window's is
    /// written over it or removes it.
    pub(crate) fn foreign(&mut self, path: &Path) {
        self.foreign = Some(path.to_path_buf());
    }

    /// A copy found and let go of, as recovery's Discard asks: removed in
    /// order with the window's other writes and removals.
    pub(crate) fn discard(&mut self, to: To) {
        self.send(Op::Remove { to });
    }

    /// The worker's thread, its sender let go so that it ends once the
    /// ops sent are done, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<JoinHandle<()>> {
        self.worker
            .take()
            .and_then(|mut w| w.thread.take())
            .into_iter()
            .collect()
    }
}

/// The notice a failed copy puts up, once.
fn failed_notice(why: &str) -> Notice {
    Notice::new(
        NoticeKind::Autosave,
        Severity::Warning,
        "Unsaved changes can't be autosaved",
    )
    .impact(format!(
        "{}; tried again in a minute, and Save keeps them",
        crate::stitch::drawable(why)
    ))
}

/// The notice for a project the window doesn't copy at all, once.
fn skipped_notice(why: &str) -> Notice {
    Notice::new(
        NoticeKind::Autosave,
        Severity::Warning,
        "Unsaved changes aren't autosaved",
    )
    .impact(format!("{why}; Save keeps them"))
}

/// The autosave, once a pass: the worker's outcomes taken, and a copy of
/// the open project sent when its changes not yet copied are due or the
/// window lost the keyboard focus this pass. Never waits.
pub(crate) fn tick(s: &mut AppState, ctx: &egui::Context) {
    let (focused, lost) = ctx.input(|i| {
        let lost = i
            .events
            .iter()
            .any(|e| matches!(e, egui::Event::WindowFocused(false)));
        (i.focused, lost)
    });
    let lost = lost || (s.autosave.focused && !focused);
    s.autosave.focused = focused;
    tick_at(s, lost);
}

/// [`tick`] with the focus's loss given.
pub(crate) fn tick_at(s: &mut AppState, focus_lost: bool) {
    let generation = s.reframe.generation();
    if s.autosave.generation != generation {
        s.autosave.reset(generation);
    }
    poll(s);
    let now = s.autosave.now();
    let a = &mut s.autosave;
    let Some(doc) = &s.reframe.doc else {
        a.due = None;
        return;
    };
    let revision = doc.project.revision();
    if !doc.dirty() || a.sent == Some(revision) {
        a.due = None;
        return;
    }
    // An untitled project is copied only where there is a folder for it.
    if doc.path.is_none() && a.root.is_none() {
        a.due = None;
        return;
    }
    let due = *a.due.get_or_insert(now + INTERVAL);
    if !focus_lost && now < due {
        return;
    }
    a.due = None;
    a.sent = Some(revision);
    let to = match &doc.path {
        Some(path) => {
            // A name with no room for the copy's beside it (the M5.8
            // review's eleventh finding), or a copy there that isn't the
            // project's and couldn't be kept aside: no copy at all.
            let skipped = if !path.file_name().is_some_and(autosave_fits) {
                Some(format!(
                    "the project's name is longer than the {AUTOSAVE_ROOM} bytes that leave room \
                     for an autosave beside it"
                ))
            } else if a.foreign.as_deref() == Some(path.as_path()) {
                Some(
                    "an autosave that isn't this project's is where its autosave goes, and \
                     couldn't be kept aside"
                        .to_owned(),
                )
            } else {
                None
            };
            if let Some(why) = skipped {
                if !a.failed {
                    a.failed = true;
                    s.notices.push(skipped_notice(&why));
                }
                return;
            }
            let Some(lock) = doc.lock.clone() else {
                if !a.failed {
                    a.failed = true;
                    s.notices.push(failed_notice(
                        "the project's folder can't be written, so no copy can go beside it",
                    ));
                }
                return;
            };
            To::Beside {
                path: path.clone(),
                lock: Some(lock),
            }
        }
        None => {
            let Some(root) = a.root.clone() else {
                return;
            };
            let name = a.untitled.get_or_insert_with(untitled_name).clone();
            To::Untitled {
                root,
                name,
                lock: a.untitled_lock.take(),
            }
        }
    };
    let base = match (&doc.identity, doc.saved_revision()) {
        (Some(identity), Some(r)) if doc.path.is_some() => Some(Base::of(identity, r)),
        _ => None,
    };
    let op = Op::Write {
        to,
        project: Box::new(doc.project.clone()),
        history: Box::new(doc.history.clone()),
        base,
        key: (generation, revision),
    };
    a.owned = true;
    a.send(op);
}

/// The worker's outcomes taken in. Never waits.
fn poll(s: &mut AppState) {
    loop {
        let Some(w) = &s.autosave.worker else {
            return;
        };
        let outcome = match w.rx.try_recv() {
            Ok(o) => o,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                s.autosave.worker = None;
                s.autosave.in_flight = 0;
                return;
            }
        };
        let a = &mut s.autosave;
        a.in_flight = a.in_flight.saturating_sub(1);
        match outcome {
            Outcome::Written { key } => {
                if key.0 == a.generation && a.failed {
                    a.failed = false;
                    s.notices.retain(|k| *k != NoticeKind::Autosave);
                }
            }
            Outcome::Failed { key, why } => {
                tracing::warn!("an autosave failed: {why}");
                if key.0 != a.generation {
                    continue;
                }
                // Tried again at the next interval, whatever changes.
                if a.sent == Some(key.1) {
                    a.sent = None;
                }
                a.due = Some(a.now() + INTERVAL);
                if !a.failed {
                    a.failed = true;
                    s.notices.push(failed_notice(&why));
                }
            }
            Outcome::Removed => {}
        }
    }
}

/// A save of the open project to `path` went through, under `lock`: the
/// copy beside it removed (it is older than the file now, whoever wrote
/// it), and the window's own copy elsewhere too, an untitled project's or
/// the one beside the file it was saved from before (`was`). Changes
/// made since the save began are copied afresh.
pub(crate) fn saved(s: &mut AppState, was: Option<&Path>, path: &Path, lock: Arc<ProjectLock>) {
    let dirty = s.reframe.doc.as_ref().is_some_and(crate::doc::Doc::dirty);
    let a = &mut s.autosave;
    a.remove_kept();
    if was != Some(path) {
        a.remove_own(was, None);
    }
    a.owned = false;
    a.untitled = None;
    a.untitled_lock = None;
    a.sent = None;
    // Changes made while the save ran are copied again at once, after the
    // removal, which may take a copy of them with it (the M5.8 review's
    // tenth finding).
    a.due = dirty.then(|| a.now());
    if a.foreign.as_deref() == Some(path) {
        return;
    }
    a.send(Op::Remove {
        to: To::Beside {
            path: path.to_path_buf(),
            lock: Some(lock),
        },
    });
}

/// The open project is let go of by the user's own step (a close, an
/// open of another, a quit), saved or not as they chose: the window's own
/// copy of it removed.
pub(crate) fn let_go(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let path = doc.path.clone();
    let lock = doc.lock.clone();
    s.autosave.remove_own(path.as_deref(), lock);
}

#[cfg(test)]
mod tests {
    use super::*;
    use spherecut_core::project::{
        Caps, Fingerprint, Media, MediaId, MediaVideo, Project, Source, Stabilize,
    };
    use spherecut_core::time::{FrameRate, Time};

    /// A media entry whose file needn't be there.
    fn media() -> Media {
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

    /// The M5.8 review's second finding: at a clean exit the window lets
    /// the worker's channels go at once, and ops sent before then still
    /// happen. Here a removal waits behind an op under way (a large
    /// history's write, which the reviewer's run had), held until the
    /// channels are gone; the copy is removed all the same. It fails with
    /// the worker that stopped at the first outcome no one took.
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "a test writes a project and joins the worker, off any UI thread"
    )]
    fn ops_sent_before_a_clean_exit_are_done_after_it() {
        let dir = std::env::temp_dir().join(format!(
            "spherecut-app-autosave-exit-{}-{}",
            std::process::id(),
            spherecut_core::project::autosave::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let name = OsStr::new("trip.spherecut");
        let folder = ProjectFolder::open(&dir).unwrap();
        let project = Project::untitled(media(), crate::doc::INITIAL_VIEW).unwrap();
        folder.create(name, &project, &History::new()).unwrap();
        let lock = folder.lock(name, By::Gui, Duration::ZERO).unwrap();
        folder
            .write_autosave(name, &project, &History::new(), None, 1, &lock)
            .unwrap();
        drop(lock);
        let side = dir.join(".trip.spherecut.autosave");
        assert!(side.exists());

        let mut a = Autosaver::default();
        let (go, hold) = mpsc::channel();
        a.send(Op::Hold(hold));
        a.send(Op::Remove {
            to: To::Beside {
                path: dir.join(name),
                lock: None,
            },
        });
        let threads = a.take_threads();
        go.send(()).unwrap();
        for t in threads {
            t.join().unwrap();
        }
        assert!(!side.exists(), "the copy after the exit");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
