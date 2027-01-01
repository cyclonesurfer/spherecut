//! The Stitch pane's Profile line (M3 plan 13.3, 17): its jobs, their
//! guard and the tests' hold, on `camera::profile`.
//!
//! The line reads `Profile: <name>`, the name of the stitch profile the
//! media's tune came from, then [`APPLY_MENU`], [`SAVE_AS`] and
//! [`USE_FOR_CAMERA`]. Every `camera::profile` call that reads or writes
//! a file runs off the UI thread (13.5): list, save and mark on a job of
//! [`Profiles`], and a new project's camera's default on the job that
//! makes the project (`default_for`); each on the root as it was when
//! its job was spawned ([`root_for`]'s, none under `--smoke`), and each
//! answer taken only for the project and the media it was asked for. The
//! pure calls (`edits`, `check_name`, `of_source`, `folder_name`) run on
//! the UI thread. A stitch profile applied is one undo
//! step, [`apply_label`], with a notice of its own kind
//! (`push_profile_notice`) when there is one to give
//! ([`applied_notice`]). A test slows the jobs down at a [`ProfileHold`].

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use spherecut_camera::profile::{
    self as store, Applying, Listed, Loaded, Profile, ProfileError, Saved,
};
use spherecut_core::project::{Camera, DualFisheye, MediaId, ProfileRef};
use spherecut_media::doctor::Severity;

use crate::app::AppState;
use crate::doc::Doc;
use crate::jobs::{Job, Poll, Threads};
use crate::notices::{Notice, NoticeAction, NoticeKind, Notices};
use crate::source::{CameraSource, Made};

/// The menu of the stitch profiles saved for the open media's camera:
/// 13.3's "Apply ▾", with an ellipsis for its arrow, since egui's own
/// fonts have no down arrow to draw (a kittest window panics on it).
pub const APPLY_MENU: &str = "Apply…";
/// The button that saves the media's tune, and its geometry when that is
/// fitted or the user's, as a stitch profile: 13.3's "Save as…", named
/// apart from File ▸ Save as… and the project's "Save as" window.
pub const SAVE_AS: &str = "Save profile as…";
/// The button that makes the current stitch profile the camera's default,
/// which a new project of its files applies (M3 plan 17).
pub const USE_FOR_CAMERA: &str = "Use for this camera";
/// [`APPLY_MENU`]'s line while the camera's folder is read.
pub const READING: &str = "Reading profiles…";
/// [`SAVE_AS`]'s window's title.
pub const SAVE_WINDOW: &str = "Save stitch profile";
/// Its button that saves.
pub const SAVE_BUTTON: &str = "Save profile";
/// Its name field's label.
pub const PROFILE_NAME: &str = "Profile name";
/// What it asks when a stitch profile of the name is saved already.
pub const TAKEN: &str = "A profile of that name exists. Replace it?";
/// The button that answers [`TAKEN`] yes.
pub const REPLACE: &str = "Replace";
/// The button of the notice a new project's default gives, which takes
/// its step back while it is on top.
pub const UNDO: &str = "Undo";
/// What an applied stitch profile's step label begins with
/// ([`apply_label`]), and what a refused apply's notice names.
pub const APPLY_PROFILE: &str = "Apply profile";
/// The line's first word, before the media's stitch profile's name.
pub const PROFILE: &str = "Profile:";
/// The line's name when the media's tune came from no stitch profile.
pub const NONE: &str = "none";
/// Why the line's buttons can't be pressed in a run with no root.
pub const NO_ROOT: &str = "Stitch profiles are off in this run: it has no configuration folder (no \
                           absolute XDG_CONFIG_HOME or HOME), or it is a smoke run";
/// Why they can't be pressed for a camera with no folder
/// (`camera::profile::folder_name`).
pub const NO_FOLDER: &str = "This camera has no stitch profile folder: its make, model or serial \
                             is missing, or too long";
/// Why [`USE_FOR_CAMERA`] can't be pressed with no current profile
/// ([`current_profile`]).
pub const NO_CURRENT: &str = "Save or apply a profile first";
/// Why it can't be pressed for a media whose source names a stitch
/// profile that no listing of the camera's folder has found unchanged
/// yet, as a project loaded in a new session has.
pub const UNCHECKED: &str = "Open Apply… to find this project's stitch profile among the camera's";
/// [`APPLY_MENU`]'s line when the camera's folder holds none.
pub const NO_PROFILES: &str = "No stitch profiles saved for this camera";
/// A save's notice when it failed, its impact `ProfileError`'s words.
pub const NOT_SAVED: &str = "The stitch profile wasn't saved";
/// [`USE_FOR_CAMERA`]'s notice when the mark failed.
pub const NOT_MARKED: &str = "The stitch profile wasn't made this camera's default";
/// Its notice when the mark was made, before the profile's name.
pub const MARKED: &str = "This camera's default stitch profile is now";
/// That notice's impact.
pub const MARKED_IMPACT: &str = "a new project of its clips opens with it";
/// [`APPLY_MENU`]'s line when the listing's job ended without an answer,
/// before [`LOST`].
pub const NOT_LISTED: &str = "The camera's stitch profiles weren't listed";
/// An apply's notice when the stitch profile is another camera's.
pub const NOT_APPLIED: &str = "The stitch profile wasn't applied";
/// A new project's notice when its camera's default stitch profile
/// couldn't be read or applied, its impact `ProfileError`'s or core's
/// words: the project opens as it was made.
pub const DEFAULT_NOT_APPLIED: &str = "This camera's stitch profile wasn't applied";
/// What a job that ended without an answer gives as a notice's impact.
pub const LOST: &str = "its job ended without an answer";
/// What the other calibration's warning adds.
pub const APPLIED_ANYWAY: &str = "applied all the same";
/// The notice a new project opened with its camera's default gives,
/// before the profile's name.
pub const OPENED_WITH: &str = "Opened with this camera's stitch profile";
/// Its impact.
pub const OPENED_IMPACT: &str = "the new project's first step, which Undo takes back";

/// How often a job held at a [`ProfileHold`] looks whether it may go on.
const HOLD_LOOK: Duration = Duration::from_millis(2);

/// Where the window keeps its stitch profiles (M3 plan 17):
/// `camera::profile::root` of the config home that
/// `spherecut_core::dirs::config_home_from(var)` gives, so
/// `$XDG_CONFIG_HOME/spherecut/stitch` for an absolute `XDG_CONFIG_HOME`,
/// else `$HOME/.config/spherecut/stitch` for an absolute `HOME`, else
/// none; and none when `smoke` is true, since a `--smoke` run reads and
/// writes no profile. `var` gives a variable's value by its name, as
/// `run` passes `std::env::var_os`. Pure: no I/O and no `may_block`.
pub fn root_for(var: impl Fn(&str) -> Option<OsString>, smoke: bool) -> Option<PathBuf> {
    if smoke {
        return None;
    }
    let home = spherecut_core::dirs::config_home_from(var)?;
    Some(spherecut_camera::profile::root(&home))
}

/// The tests' slow profile directory (M3 plan 13.5's "a slow profile
/// directory (M3.16)"), set through `Controls::profile_hold`: every job
/// that touches `camera::profile` waits at it first, on its own thread,
/// while it is shut. Two atomics and no lock, since the app's clippy.toml
/// bans the lock and the condition variable's waits, and a test's calls
/// run on the marked UI thread; shut again after a release, unlike
/// synth's `Gate`, so that one test holds two phases' jobs.
#[derive(Debug, Default)]
pub struct ProfileHold {
    /// Jobs may go on.
    open: AtomicBool,
    /// How many jobs wait now.
    waiting: AtomicUsize,
}

impl ProfileHold {
    /// A hold, shut.
    pub fn new() -> ProfileHold {
        ProfileHold::default()
    }

    /// Shut: a job that comes to it from now waits.
    pub fn close(&self) {
        self.open.store(false, Ordering::SeqCst);
    }

    /// Open: every job waiting goes on, and none waits until it is shut
    /// again.
    pub fn release(&self) {
        self.open.store(true, Ordering::SeqCst);
    }

    /// Whether it is open.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// How many jobs wait at it now, so that a test steps until the jobs
    /// it expects are held rather than guessing.
    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }

    /// A job's first step: counted in, a look every 2 ms until the hold
    /// is open, counted out. It calls `spherecut_core::may_block` first,
    /// so that the UI thread never waits here.
    #[expect(
        clippy::disallowed_methods,
        reason = "a profile job's test hold, on the job's thread"
    )]
    pub(crate) fn wait(&self) {
        spherecut_core::may_block("a profile job's test hold");
        self.waiting.fetch_add(1, Ordering::SeqCst);
        while !self.open.load(Ordering::SeqCst) {
            std::thread::sleep(HOLD_LOOK);
        }
        self.waiting.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A job's first step when the tests hold the profile directory.
fn held(hold: Option<&ProfileHold>) {
    if let Some(hold) = hold {
        hold.wait();
    }
}

/// What a profile job was asked for: the project's `Reframe` generation,
/// the media and that media's file, as they were then. Its answer is
/// taken only while the generation is the project's and the media the
/// open doc's.
#[derive(Debug, Clone, PartialEq, Eq)]
struct At {
    generation: u64,
    media: MediaId,
    /// The media's file, by which the session's current profile is kept.
    path: PathBuf,
}

/// A job, or its answer, with what it was asked for.
#[derive(Debug)]
struct Asked<T> {
    at: At,
    what: T,
}

/// The listing of a camera's folder: `camera::profile::list`'s answer.
type Listing = Result<Vec<Listed>, ProfileError>;

/// The save job's answer, short of an error.
#[derive(Debug, Clone, PartialEq)]
enum SaveAnswer {
    /// Written.
    Saved(Saved),
    /// A stitch profile of the name is listed in the camera's folder
    /// already, and nothing was written: the window asks [`TAKEN`].
    Taken,
}

/// A save under way, and the name it saves.
#[derive(Debug)]
struct SaveJob {
    name: String,
    /// What the media's source named as the save began.
    over: Option<ProfileRef>,
    job: Job<Result<SaveAnswer, ProfileError>>,
}

/// The [`SAVE_WINDOW`] window, while it is open.
#[derive(Debug, Clone)]
struct SaveWindow {
    /// The project and media it was opened for.
    at: At,
    /// The name field.
    name: String,
    /// `camera::profile::check_name`'s refusal of the name last tried,
    /// in its words.
    refusal: Option<String>,
    /// The name a save found taken, while the window asks [`TAKEN`].
    taken: Option<String>,
}

/// The session's current stitch profile of a media file: the last saved
/// or applied, and for an apply the reference it wrote, by which it is
/// current only while the media's source still names it (the M3.16
/// review's P5: an undone apply isn't current). A save writes nothing to
/// the project, so it is current while the source names the saved one, or
/// what it named as the save began, or nothing; any other profile, put on
/// since by another writer, an agent's among them, is the line's own
/// (M3.21's review).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Current {
    name: String,
    by: By,
}

/// What made a stitch profile the session's current one.
#[derive(Debug, Clone, PartialEq, Eq)]
enum By {
    /// A save, which wrote `own` while the source named `over`.
    Saved {
        own: ProfileRef,
        over: Option<ProfileRef>,
    },
    /// An apply (the default's among them), which wrote this reference.
    Applied(ProfileRef),
}

impl By {
    /// Whether it still holds for a source that names `reference`.
    fn holds(&self, reference: Option<&ProfileRef>) -> bool {
        match self {
            By::Saved { own, over } => {
                reference.is_none() || Some(own) == reference || over.as_ref() == reference
            }
            By::Applied(wrote) => Some(wrote) == reference,
        }
    }
}

/// The Profile line's jobs and what they left (M3 plan 13.3, 13.5, 17):
/// the listing of the open media's camera folder, its job and then its
/// answer, the save job and the mark job, each with what it was asked
/// for; the session's current profile of each media's file (`Current`),
/// the last saved, or the last applied while the project still has it,
/// so that a later project of the same file keeps a saved one; the step a
/// new project's default was recorded as, for its notice's Undo, while
/// that notice is up; and the [`SAVE_WINDOW`] window. `Reframe`'s own
/// field, it outlives a project let go, and so does the session's current
/// profile.
#[derive(Debug, Default)]
pub struct Profiles {
    listing: Option<Asked<Job<Listing>>>,
    listed: Option<Asked<Listing>>,
    saving: Option<Asked<SaveJob>>,
    /// The mark job, whose answer is the name it marked.
    marking: Option<Asked<Job<Result<String, ProfileError>>>>,
    /// The session's current profile by media file.
    current: HashMap<PathBuf, Current>,
    /// The generation of the project a default was recorded in, and its
    /// step's label, while the default's notice is the Profile notice up:
    /// another Profile notice put up in its place clears it.
    default_step: Option<(u64, String)>,
    save_window: Option<SaveWindow>,
}

impl Profiles {
    /// Whether a listing, a save or a mark runs: the idle window asks for
    /// passes meanwhile, so that the answer lands with no input.
    pub fn pending(&self) -> bool {
        self.listing.is_some() || self.saving.is_some() || self.marking.is_some()
    }

    /// The jobs' answers, each taken only when the generation it was
    /// asked for is `generation`, the project's, and its media is
    /// `media`, the open doc's, and dropped otherwise, as "Stitch it"'s
    /// is. A listing is kept for the menu; a save's `SaveAnswer::Saved`
    /// makes its name the session's current profile for the media's file
    /// and closes the window, and its `SaveAnswer::Taken` has the window
    /// ask [`TAKEN`]; a mark made is an Info notice naming the stitch
    /// profile it marked ([`MARKED`]). What is given back is those
    /// notices and the failed jobs', for `push_profile_notice`; any of
    /// them takes the default's notice's place, so the default's step is
    /// no longer offered for its Undo. Never waits.
    pub fn poll(&mut self, generation: u64, media: Option<MediaId>) -> Vec<Notice> {
        let ours = |at: &At| at.generation == generation && Some(at.media) == media;
        let mut notices = Vec::new();
        if let Some(asked) = self.listing.take() {
            match asked.what.poll() {
                Poll::Pending => self.listing = Some(asked),
                Poll::Done(read) if ours(&asked.at) => {
                    self.listed = Some(Asked {
                        at: asked.at,
                        what: read,
                    });
                }
                Poll::Done(_) => {}
                Poll::Lost => tracing::error!("a stitch profile listing ended without an answer"),
            }
        }
        if let Some(asked) = self.saving.take() {
            match asked.what.job.poll() {
                Poll::Pending => self.saving = Some(asked),
                Poll::Done(answer) if ours(&asked.at) => {
                    if let Some(notice) = self.saved(asked.at, asked.what, answer) {
                        notices.push(notice);
                    }
                }
                Poll::Lost if ours(&asked.at) => {
                    self.close_window(&asked.at);
                    notices.push(warning(NOT_SAVED, LOST));
                }
                Poll::Done(_) | Poll::Lost => {}
            }
        }
        if let Some(asked) = self.marking.take() {
            match asked.what.poll() {
                Poll::Pending => self.marking = Some(asked),
                Poll::Done(Ok(name)) if ours(&asked.at) => {
                    notices.push(
                        Notice::new(
                            NoticeKind::Profile,
                            Severity::Info,
                            format!("{MARKED} {name}"),
                        )
                        .impact(MARKED_IMPACT),
                    );
                }
                Poll::Done(Err(e)) if ours(&asked.at) => {
                    notices.push(warning(NOT_MARKED, e.to_string()));
                }
                Poll::Lost if ours(&asked.at) => notices.push(warning(NOT_MARKED, LOST)),
                Poll::Done(_) | Poll::Lost => {}
            }
        }
        // What was left for another project or media goes.
        if self.listed.as_ref().is_some_and(|l| !ours(&l.at)) {
            self.listed = None;
        }
        if self.save_window.as_ref().is_some_and(|w| !ours(&w.at)) {
            self.save_window = None;
        }
        if !notices.is_empty() {
            self.default_step = None;
        }
        notices
    }

    /// A save's answer, for its own project and media.
    fn saved(
        &mut self,
        at: At,
        SaveJob { name, over, .. }: SaveJob,
        answer: Result<SaveAnswer, ProfileError>,
    ) -> Option<Notice> {
        match answer {
            Ok(SaveAnswer::Saved(saved)) => {
                self.close_window(&at);
                self.current.insert(
                    at.path,
                    Current {
                        name,
                        by: By::Saved {
                            own: saved.reference,
                            over,
                        },
                    },
                );
                None
            }
            Ok(SaveAnswer::Taken) => {
                if let Some(w) = self.save_window.as_mut().filter(|w| w.at == at) {
                    w.taken = Some(name);
                }
                None
            }
            Err(e) => {
                self.close_window(&at);
                Some(warning(NOT_SAVED, e.to_string()))
            }
        }
    }

    fn close_window(&mut self, at: &At) {
        if self.save_window.as_ref().is_some_and(|w| w.at == *at) {
            self.save_window = None;
        }
    }

    /// The session's current profile for the media file `path`, whose
    /// source names `reference`: the last saved, while `reference` is none
    /// or what the source named at the save; or the last applied, the
    /// default's apply among them, while `reference` is the one that apply
    /// wrote, so not once it is undone or a hand edit has cleared it.
    pub fn current(&self, path: &Path, reference: Option<&ProfileRef>) -> Option<&str> {
        self.current
            .get(path)
            .filter(|c| c.by.holds(reference))
            .map(|c| c.name.as_str())
    }

    /// The project generation a new project's default was recorded in,
    /// and its step's label, for the default's notice's Undo.
    pub(crate) fn default_step(&self) -> Option<&(u64, String)> {
        self.default_step.as_ref()
    }

    /// Every job given up, as the project is let go or the window closes:
    /// each job's thread kept for the join at exit (a save under way still
    /// writes its file; its answer is dropped), and the listing and the
    /// window, which were the project's, dropped. The session's current
    /// profiles are kept.
    pub(crate) fn let_jobs_go(&mut self, threads: &mut Threads) {
        if let Some(asked) = self.listing.take() {
            threads.keep(asked.what);
        }
        if let Some(asked) = self.saving.take() {
            threads.keep(asked.what.job);
        }
        if let Some(asked) = self.marking.take() {
            threads.keep(asked.what);
        }
        self.listed = None;
        self.save_window = None;
    }

    /// The listing of `camera`'s folder under `root`, on a job, unless one
    /// runs: the hold's wait, then `camera::profile::list`.
    fn list(&mut self, at: At, root: PathBuf, camera: Camera, hold: Option<Arc<ProfileHold>>) {
        if self.listing.is_some() {
            return;
        }
        let job = Job::spawn("profile list", move || {
            held(hold.as_deref());
            store::list(&root, &camera)
        });
        self.listing = Some(Asked { at, what: job });
    }

    /// `profile` saved under `root`, on a job, unless one runs: the hold's
    /// wait; then, unless `replace`, `camera::profile::list`, answering
    /// [`SaveAnswer::Taken`] and writing nothing when a stitch profile of
    /// the name is listed; then `camera::profile::save`. `over` is what the
    /// media's source names now.
    fn save(
        &mut self,
        at: At,
        root: PathBuf,
        profile: Profile,
        over: Option<ProfileRef>,
        replace: bool,
        hold: Option<Arc<ProfileHold>>,
    ) {
        if self.saving.is_some() {
            return;
        }
        let name = profile.name.clone();
        let job = Job::spawn("profile save", move || {
            held(hold.as_deref());
            if !replace
                && store::list(&root, &profile.camera)?
                    .iter()
                    .any(|l| l.name == profile.name)
            {
                return Ok(SaveAnswer::Taken);
            }
            store::save(&root, &profile).map(SaveAnswer::Saved)
        });
        self.saving = Some(Asked {
            at,
            what: SaveJob { name, over, job },
        });
    }

    /// `name` made `camera`'s default under `root`, on a job, unless one
    /// runs: the hold's wait, then `camera::profile::mark_default`.
    fn mark(
        &mut self,
        at: At,
        root: PathBuf,
        camera: Camera,
        name: String,
        hold: Option<Arc<ProfileHold>>,
    ) {
        if self.marking.is_some() {
            return;
        }
        let job = Job::spawn("profile mark", move || {
            held(hold.as_deref());
            store::mark_default(&root, &camera, &name).map(|()| name)
        });
        self.marking = Some(Asked { at, what: job });
    }
}

/// A warning of the Profile kind.
fn warning(what: &str, impact: impl Into<String>) -> Notice {
    Notice::new(NoticeKind::Profile, Severity::Warning, what).impact(impact)
}

/// An applied stitch profile's undo step: `Apply profile <name>`.
pub fn apply_label(name: &str) -> String {
    format!("{APPLY_PROFILE} {name}")
}

/// The stitch profile [`USE_FOR_CAMERA`] marks: `session`, the session's
/// current profile for the media ([`Profiles::current`]: the last saved,
/// or the last applied while the project still has it); else the media's
/// `reference`'s name when an entry of the last listing, `listed`, read
/// Ok with that very reference, its name and its hash; else none.
pub fn current_profile(
    session: Option<&str>,
    reference: Option<&ProfileRef>,
    listed: &[Listed],
) -> Option<String> {
    if let Some(name) = session {
        return Some(name.to_owned());
    }
    let reference = reference?;
    listed
        .iter()
        .any(|l| {
            l.read
                .as_ref()
                .is_ok_and(|loaded| loaded.reference == *reference)
        })
        .then(|| reference.name.clone())
}

/// How a stitch profile came to be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppliedBy {
    /// Chosen from [`APPLY_MENU`].
    Apply,
    /// A new project's first step, its camera's default.
    Default,
}

/// The notice of a stitch profile `name` applied `by` either way, if it
/// has one: when it was saved for another calibration, a warning of the
/// Profile kind whose words hold both hashes and no profile's name (the
/// one place a value read from a profile file is quoted), with [`UNDO`]
/// for a default; else, for a default, a note naming it, with [`UNDO`];
/// else none, since the Edit menu's undo names the step.
pub fn applied_notice(name: &str, applying: &Applying, by: AppliedBy) -> Option<Notice> {
    if let Some(other) = &applying.other_calibration {
        let notice = warning(
            &format!(
                "A stitch profile was saved for calibration {}; this clip's is {}",
                other.profile, other.media
            ),
            APPLIED_ANYWAY,
        );
        return Some(match by {
            AppliedBy::Apply => notice,
            AppliedBy::Default => notice.action(NoticeAction::UndoProfile),
        });
    }
    match by {
        AppliedBy::Apply => None,
        AppliedBy::Default => Some(
            Notice::new(
                NoticeKind::Profile,
                Severity::Info,
                format!("{OPENED_WITH} {name}"),
            )
            .impact(OPENED_IMPACT)
            .action(NoticeAction::UndoProfile),
        ),
    }
}

/// `notice`, of the Profile kind, up in place of the one there: the old
/// one taken down first, so that a new one is never born dismissed, as
/// `Notices::push` would keep it when the user dismissed the last. Every
/// Profile notice goes up through this.
pub(crate) fn push_profile_notice(notices: &mut Notices, notice: Notice) {
    notices.retain(|k| *k != NoticeKind::Profile);
    notices.push(notice);
}

/// The default's notice's [`UNDO`] offered while it can act (the M3.16
/// review's P6): while a new project's default was recorded in this
/// project, its notice is the Profile notice up, and its step is the one
/// on top, the history's cursor at 1 ([`undo_default`]'s rule); taken
/// away once a later step is on top or the default is undone through the
/// Edit menu, and offered again when undo or redo brings the step back
/// on top. The notice's dismissal is kept either way. Run when the
/// project's revision changes.
pub(crate) fn offer_undo(s: &mut AppState) {
    let Some((generation, label)) = s.reframe.profiles.default_step() else {
        return;
    };
    let on_top = *generation == s.reframe.generation()
        && s.reframe.doc.as_ref().is_some_and(|d| {
            d.history.cursor() == 1 && d.undo_label().as_deref() == Some(label.as_str())
        });
    s.notices.set_action(
        &NoticeKind::Profile,
        on_top.then_some(NoticeAction::UndoProfile),
    );
}

/// The top step undone when it is a new project's default: the history's
/// cursor at 1 and the step on top labelled `label`. Whether it was.
pub(crate) fn undo_default(doc: &mut Doc, label: &str) -> bool {
    if doc.history.cursor() != 1 || doc.history.undo_step().map(|s| s.label.as_str()) != Some(label)
    {
        return false;
    }
    match doc.undo() {
        Ok(undone) => undone.is_some(),
        Err(e) => {
            tracing::error!(error = %e, "a default stitch profile's undo was refused");
            false
        }
    }
}

/// What the making job read of a new project's camera's default stitch
/// profile: `camera::profile::default_of`'s answer, `Ok(None)` when it
/// read none.
pub(crate) type DefaultRead = Result<Option<Loaded>, ProfileError>;

/// The making job's read of a new project's camera's default stitch
/// profile (M3 plan 17, 4378-4380), on the job's thread after
/// `crate::source::make`: for a stitched camera's file and a root, the
/// hold's wait when there is one, then `camera::profile::default_of` on
/// `root`, the root as it was when the job was spawned; `Ok(None)`, with
/// nothing read, for any other file or with no root.
pub(crate) fn default_for(
    made: &Made,
    root: Option<&Path>,
    hold: Option<&ProfileHold>,
) -> DefaultRead {
    match (&made.camera, root) {
        (CameraSource::Stitched(source), Some(root)) => {
            held(hold);
            store::default_of(root, &source.camera)
        }
        _ => Ok(None),
    }
}

/// A new project's camera's default stitch profile, as its making job
/// read it, recorded in `doc`, the new project, as its one first step,
/// [`apply_label`] of its name, through `Doc::record`, and the project
/// then counted as made ([`Doc::mark_clean`]): the notice is
/// [`applied_notice`]'s for [`AppliedBy::Default`]. `Ok(None)` records
/// nothing and gives none, as does a project with no camera's source. A
/// read that failed, `camera::profile::edits`' refusal or core's records
/// nothing, leaves the project at revision 0 and clean, and gives a
/// [`DEFAULT_NOT_APPLIED`] warning in `ProfileError`'s words or core's
/// (as `crate::stitch::drawable` draws them), naming no profile.
pub(crate) fn record_default(doc: &mut Doc, read: DefaultRead) -> Option<Notice> {
    let not_applied = |words: String| Some(warning(DEFAULT_NOT_APPLIED, words));
    let loaded = match read {
        Ok(None) => return None,
        Ok(Some(loaded)) => loaded,
        Err(e) => return not_applied(e.to_string()),
    };
    let (Some(media), Some(source)) = (doc.media().map(|m| m.id), doc.camera()) else {
        return None;
    };
    let applying = match store::edits(media, source, &loaded) {
        Ok(applying) => applying,
        Err(e) => return not_applied(e.to_string()),
    };
    let name = &loaded.profile.name;
    if let Err(e) = doc.record(&apply_label(name), &applying.edits) {
        return not_applied(crate::stitch::drawable(&e.problem.to_string()));
    }
    doc.mark_clean();
    applied_notice(name, &applying, AppliedBy::Default)
}

/// A new project opened, `read` being what its making job read of its
/// camera's default stitch profile: [`record_default`] of it, and when
/// that recorded its step, the stitch profile is the session's current
/// one for the media's file and the step, with the project's generation,
/// is what the notice's Undo takes back ([`undo_default`]). The notice,
/// if any, goes up through [`push_profile_notice`].
pub(crate) fn opened(s: &mut AppState, read: DefaultRead) {
    let generation = s.reframe.generation();
    let Some(doc) = &mut s.reframe.doc else {
        return;
    };
    let name = match &read {
        Ok(Some(loaded)) => Some((loaded.profile.name.clone(), loaded.reference.clone())),
        Ok(None) | Err(_) => None,
    };
    let notice = record_default(doc, read);
    let recorded = doc.history.cursor() == 1;
    let path = doc.media().map(|m| m.path.clone());
    let profiles = &mut s.reframe.profiles;
    profiles.default_step = None;
    if let (Some((name, applied)), Some(path), true) = (name, path, recorded) {
        profiles.default_step = Some((generation, apply_label(&name)));
        profiles.current.insert(
            path,
            Current {
                name,
                by: By::Applied(applied),
            },
        );
    }
    if let Some(notice) = notice {
        push_profile_notice(&mut s.notices, notice);
    }
}

/// What the line asks for, handed on after the pane is drawn, as its
/// seam rows' press is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ask {
    /// [`APPLY_MENU`] opened: the camera's folder listed.
    List,
    /// An entry of the menu chosen, by its name.
    Apply(String),
    /// [`SAVE_AS`]: the window opened.
    SaveAs,
    /// [`USE_FOR_CAMERA`], with the current profile's name.
    UseForCamera(String),
}

/// One entry of [`APPLY_MENU`]: a stitch profile's name, and why it can't
/// be applied, in `ProfileError`'s words, when it read with an error.
#[derive(Debug, Clone)]
struct Entry {
    name: String,
    why: Option<String>,
}

/// The Profile line's state for this pass, read before the pane's form
/// borrows the doc.
#[derive(Debug)]
pub(crate) struct Line {
    /// The media's stitch profile's name.
    name: Option<String>,
    /// Why the buttons can't be pressed: [`NO_ROOT`] or [`NO_FOLDER`].
    off: Option<&'static str>,
    /// A listing runs.
    reading: bool,
    /// The last listing's entries, or its error's words.
    listed: Option<Result<Vec<Entry>, String>>,
    /// What [`USE_FOR_CAMERA`] marks.
    current: Option<String>,
    /// Why it can't be pressed when nothing is current: [`UNCHECKED`]
    /// while the media's source names a stitch profile and no listing of
    /// this project and media is in, else [`NO_CURRENT`].
    no_current: &'static str,
}

/// The Profile line's state, from the open doc's media and source, the
/// root and the jobs' answers.
pub(crate) fn line(s: &AppState) -> Line {
    let doc = s.reframe.doc.as_ref();
    let media = doc.and_then(Doc::media);
    let source = doc.and_then(Doc::camera);
    let reference = source.and_then(|d| d.profile.as_ref());
    let off = if s.profile_root.is_none() {
        Some(NO_ROOT)
    } else if source.is_some_and(|d| store::folder_name(&d.camera).is_none()) {
        Some(NO_FOLDER)
    } else {
        None
    };
    let p = &s.reframe.profiles;
    let generation = s.reframe.generation();
    let listed = p
        .listed
        .as_ref()
        .filter(|l| l.at.generation == generation && media.is_some_and(|m| m.id == l.at.media))
        .map(|l| &l.what);
    let entries: &[Listed] = match listed {
        Some(Ok(entries)) => entries,
        _ => &[],
    };
    let session = media.and_then(|m| p.current(&m.path, reference));
    Line {
        name: reference.map(|r| r.name.clone()),
        off,
        reading: p.listing.is_some(),
        listed: listed.map(|l| match l {
            Ok(entries) => Ok(entries
                .iter()
                .map(|e| Entry {
                    name: e.name.clone(),
                    why: e.read.as_ref().err().map(ToString::to_string),
                })
                .collect()),
            Err(e) => Err(e.to_string()),
        }),
        current: current_profile(session, reference, entries),
        no_current: if reference.is_some() && listed.is_none() {
            UNCHECKED
        } else {
            NO_CURRENT
        },
    }
}

/// The Profile line, in the pane's pair branch after the seam rows:
/// "Profile: <name>" and the three buttons, wrapping inside the pane.
/// With no root or no camera folder the buttons are drawn disabled, each
/// saying why ([`says_why`]), and a line under them says why once.
/// [`APPLY_MENU`] lists the camera's folder each time it opens, showing
/// [`READING`] while that runs, then each entry by its name, one that
/// read with an error disabled and saying why in `ProfileError`'s words,
/// or, when the listing's job ended without an answer, [`NOT_LISTED`].
/// [`USE_FOR_CAMERA`] with nothing current says [`NO_CURRENT`], or
/// [`UNCHECKED`] for a media whose stitch profile no listing has looked
/// for. What was asked for, if anything.
pub(crate) fn line_ui(ui: &mut egui::Ui, line: &Line) -> Option<Ask> {
    let mut ask = None;
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "{PROFILE} {}",
            line.name.as_deref().unwrap_or(NONE)
        ));
        let on = line.off.is_none();
        let apply = ui.add_enabled(on, egui::Button::new(APPLY_MENU));
        let apply = says_why(ui, &apply, line.off);
        let opening = apply.clicked();
        let shown = egui::Popup::menu(&apply).show(|ui| {
            if opening || line.reading {
                ui.label(READING);
                return;
            }
            match &line.listed {
                None => {
                    ui.label(format!("{NOT_LISTED}: {LOST}"));
                }
                Some(Err(words)) => {
                    ui.label(words);
                }
                Some(Ok(entries)) if entries.is_empty() => {
                    ui.weak(NO_PROFILES);
                }
                Some(Ok(entries)) => {
                    for entry in entries {
                        let button =
                            ui.add_enabled(entry.why.is_none(), egui::Button::new(&entry.name));
                        if says_why(ui, &button, entry.why.as_deref()).clicked() {
                            ask = Some(Ask::Apply(entry.name.clone()));
                            ui.close();
                        }
                    }
                }
            }
        });
        if opening && shown.is_some() {
            ask = Some(Ask::List);
        }
        let save = ui.add_enabled(on, egui::Button::new(SAVE_AS));
        if says_why(ui, &save, line.off).clicked() {
            ask = Some(Ask::SaveAs);
        }
        let why = line
            .off
            .or_else(|| line.current.is_none().then_some(line.no_current));
        let mark = ui.add_enabled(why.is_none(), egui::Button::new(USE_FOR_CAMERA));
        if says_why(ui, &mark, why).clicked()
            && let Some(name) = &line.current
        {
            ask = Some(Ask::UseForCamera(name.clone()));
        }
    });
    if let Some(off) = line.off {
        ui.weak(off);
    }
    ask
}

/// `button`, disabled, with `why` as its hover text and as its AccessKit
/// description, which egui gives only an enabled widget's hover text: the
/// way M3.13's seam rows say why (`fine_tune`'s `says_why`).
fn says_why(ui: &egui::Ui, button: &egui::Response, why: Option<&str>) -> egui::Response {
    let Some(why) = why else {
        return button.clone();
    };
    ui.ctx()
        .accesskit_node_builder(button.id, |node| node.set_description(why));
    button.clone().on_disabled_hover_text(why)
}

/// What the line asked for acted on, now that the pane's form has let go
/// of the doc, and then the [`SAVE_WINDOW`] window drawn while it is
/// open.
pub(crate) fn answer(s: &mut AppState, ctx: &egui::Context, ask: Option<Ask>) {
    if let Some(ask) = ask {
        act(s, ask);
    }
    save_window(s, ctx);
}

/// What a Profile-line job is asked for, the root and the media's camera
/// source, from the open project.
fn target(s: &AppState) -> Option<(At, PathBuf, DualFisheye)> {
    let doc = s.reframe.doc.as_ref()?;
    let media = doc.media()?;
    let source = doc.camera()?.clone();
    let root = s.profile_root.clone()?;
    let at = At {
        generation: s.reframe.generation(),
        media: media.id,
        path: media.path.clone(),
    };
    Some((at, root, source))
}

fn act(s: &mut AppState, ask: Ask) {
    let Some((at, root, source)) = target(s) else {
        return;
    };
    let hold = s.controls.profile_hold.clone();
    match ask {
        Ask::List => s.reframe.profiles.list(at, root, source.camera, hold),
        Ask::Apply(name) => apply(s, at, &source, &name),
        Ask::SaveAs => {
            s.reframe.profiles.save_window = Some(SaveWindow {
                at,
                name: String::new(),
                refusal: None,
                taken: None,
            });
        }
        Ask::UseForCamera(name) => s.reframe.profiles.mark(at, root, source.camera, name, hold),
    }
}

/// The listed stitch profile `name` applied to the media at `at`, whose
/// source is `source`: `camera::profile::edits` of the listing's
/// `Loaded` (the file is never read again here), recorded as one step
/// [`apply_label`] through `AppState::edit_as`, whose refusal names
/// [`APPLY_PROFILE`] and no profile; then the profile is the session's
/// current one for the media's file while the project has it, and its
/// notice, if any, goes up in place of the Profile notice there, the
/// default's among them, whose step is then offered no more. Another
/// camera's stitch profile is a warning, nothing recorded.
fn apply(s: &mut AppState, at: At, source: &DualFisheye, name: &str) {
    let loaded = s
        .reframe
        .profiles
        .listed
        .as_ref()
        .filter(|l| l.at == at)
        .and_then(|l| l.what.as_ref().ok())
        .and_then(|entries| entries.iter().find(|e| e.name == name))
        .and_then(|e| e.read.as_ref().ok())
        .cloned();
    let Some(loaded) = loaded else {
        return;
    };
    let applying = match store::edits(at.media, source, &loaded) {
        Ok(applying) => applying,
        Err(e) => {
            s.reframe.profiles.default_step = None;
            push_profile_notice(&mut s.notices, warning(NOT_APPLIED, e.to_string()));
            return;
        }
    };
    if !s.edit_as(&apply_label(name), APPLY_PROFILE, &applying.edits) {
        return;
    }
    let profiles = &mut s.reframe.profiles;
    profiles.default_step = None;
    profiles.current.insert(
        at.path,
        Current {
            name: name.to_owned(),
            by: By::Applied(loaded.reference),
        },
    );
    match applied_notice(name, &applying, AppliedBy::Apply) {
        Some(notice) => push_profile_notice(&mut s.notices, notice),
        // A default's notice, whose Undo no longer has its step on top.
        None => s.notices.retain(|k| *k != NoticeKind::Profile),
    }
}

/// The window's answer.
enum Done {
    Save,
    Replace,
    Cancel,
}

/// Whole seconds since the Unix epoch: a stitch profile's `saved`.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// [`SAVE_WINDOW`], in the manner of the project's "Save as" window: a
/// name field, [`SAVE_BUTTON`] and Cancel. A name `check_name` refuses
/// is said in the window in its words; one it takes is saved on the save
/// job of `camera::profile::of_source`'s stitch profile of the media's
/// source, and when that name is taken the window asks [`TAKEN`], with
/// [`REPLACE`], which saves over it, and Cancel. While a save runs, the
/// name can't be changed and neither Enter nor [`SAVE_BUTTON`] saves. It
/// closes once saved, or on Cancel, and goes with its project or media.
fn save_window(s: &mut AppState, ctx: &egui::Context) {
    let Some(mut w) = s.reframe.profiles.save_window.take() else {
        return;
    };
    let Some((at, root, source)) = target(s).filter(|(at, ..)| *at == w.at) else {
        return;
    };
    let saving = s.reframe.profiles.saving.is_some();
    let mut done = None;
    egui::Window::new(SAVE_WINDOW)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            if w.taken.is_some() {
                ui.label(TAKEN);
                ui.horizontal(|ui| {
                    if ui.button(REPLACE).clicked() {
                        done = Some(Done::Replace);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(Done::Cancel);
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                let label = ui.label(PROFILE_NAME);
                // While a save runs the name stays as it was asked for, and
                // Enter saves nothing, as Save profile is disabled: a
                // second name would reach `Profiles::save`, which saves
                // nothing while one runs.
                let field = ui
                    .add(
                        egui::TextEdit::singleline(&mut w.name)
                            .desired_width(240.0)
                            .interactive(!saving),
                    )
                    .labelled_by(label.id);
                if !saving && field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(Done::Save);
                }
            });
            if let Some(refusal) = &w.refusal {
                ui.colored_label(ui.visuals().warn_fg_color, refusal);
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!saving, egui::Button::new(SAVE_BUTTON))
                    .clicked()
                {
                    done = Some(Done::Save);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(Done::Cancel);
                }
            });
        });
    let hold = s.controls.profile_hold.clone();
    let name = match done {
        None => {
            s.reframe.profiles.save_window = Some(w);
            return;
        }
        Some(Done::Cancel) => return,
        Some(Done::Save) => w.name.trim().to_owned(),
        Some(Done::Replace) => w.taken.take().unwrap_or_default(),
    };
    let replace = matches!(done, Some(Done::Replace));
    match store::check_name(&name).and_then(|()| store::of_source(&name, &source, unix_now())) {
        Ok(profile) => {
            w.refusal = None;
            let over = source.profile.clone();
            s.reframe
                .profiles
                .save(at, root, profile, over, replace, hold);
        }
        Err(e) => w.refusal = Some(e.to_string()),
    }
    s.reframe.profiles.save_window = Some(w);
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicU64;
    use std::sync::{OnceLock, mpsc};
    use std::thread::JoinHandle;

    use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
    use spherecut_playback::PlayerConfig;
    use spherecut_render::{AdapterChoice, Gpu};
    use spherecut_sphere::rig::Tune;
    use spherecut_synth::insv::{InsvSpec, write_insv};
    use spherecut_synth::project::fixture_tune;
    use spherecut_testkit::control::must_fail;

    use super::*;
    use crate::app::{AppParts, DoctorRun, DoctorState, SpherecutApp};
    use crate::doc::INITIAL_VIEW;
    use crate::reframe::Reframe;
    use crate::settings::Settings;

    /// A getter of the variables `pairs` sets, by name, as `run` passes
    /// `std::env::var_os`: no test sets the process's own.
    fn vars<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    /// The tests' camera media, made once in the binary as the making
    /// job makes it: a small synthetic .insv of two frames, probed, its
    /// first lens opened, and `crate::source::make` of it, stitched; the
    /// file's folder removed once it is made, since nothing reads the file
    /// after.
    fn made() -> &'static Made {
        static MADE: OnceLock<Made> = OnceLock::new();
        MADE.get_or_init(|| {
            let dir =
                std::env::temp_dir().join(format!("spherecut-app-profile-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let spec = InsvSpec {
                frames: 2,
                ..InsvSpec::small()
            };
            let master = write_insv(&spec, &dir).unwrap().master;
            let backend = FfmpegBackend::new();
            let report = backend.probe(&master).unwrap();
            let lenses = report.camera_file.lenses.as_ref().expect("the lenses");
            let request = VideoRequest {
                stream: Some(lenses.tracks[0]),
                ..VideoRequest::default()
            };
            let info = backend
                .open_video(&master, &request)
                .unwrap()
                .info()
                .clone();
            let made = crate::source::make(&master, &info, Some(&report)).unwrap();
            std::fs::remove_dir_all(&dir).unwrap();
            made
        })
    }

    /// The made media's camera source.
    fn source() -> &'static DualFisheye {
        match &made().camera {
            CameraSource::Stitched(d) => d,
            other => panic!("the fixture isn't stitched: {other:?}"),
        }
    }

    /// The stitch profile `name` of `source` as a listing loads it, with
    /// its file's reference, and no file written.
    fn loaded(name: &str, profile: Profile) -> Loaded {
        let reference = ProfileRef::of(name, &store::to_bytes(&profile));
        Loaded { profile, reference }
    }

    /// `loaded` as a listing gives it.
    fn listed(loaded: &Loaded) -> Listed {
        Listed {
            name: loaded.profile.name.clone(),
            path: PathBuf::from(format!("/profiles/{}.json", loaded.profile.name)),
            read: Ok(loaded.clone()),
        }
    }

    /// An app on lavapipe with no file, as export.rs's tests build one,
    /// its doctor's check taken as lost: `DoctorRun::Never` leaves it
    /// pending for good, which would keep the idle window repainting.
    fn app() -> SpherecutApp {
        static GPU: OnceLock<Gpu> = OnceLock::new();
        let gpu = GPU.get_or_init(|| Gpu::headless(&AdapterChoice::Cpu).expect("lavapipe"));
        let mut app = SpherecutApp::new(AppParts {
            gpu: gpu.clone(),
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
        app.state.doctor = DoctorState::Lost;
        app
    }

    /// What a job asked for now would be asked for: the open project.
    fn at_now(s: &AppState) -> At {
        let media = s.reframe.doc.as_ref().and_then(Doc::media).unwrap();
        At {
            generation: s.reframe.generation(),
            media: media.id,
            path: media.path.clone(),
        }
    }

    /// A listing's answer and a save's are taken only for the project
    /// generation and the media they were asked for, and dropped
    /// otherwise; a job running when the project is let go is kept for
    /// the join at exit.
    ///
    /// Controls: the same answers polled for their own generation and
    /// media are taken, so the "dropped" check sees them; and the "kept"
    /// check on a `Reframe` with no profile job finds no thread, so it
    /// sees the profile job's.
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "a test's worker waits to be let go, and is joined"
    )]
    fn a_profile_jobs_answer_is_taken_only_for_its_project_and_media() {
        let clip = PathBuf::from("/videos/clip.insv");
        let at = |generation, media| At {
            generation,
            media: MediaId(media),
            path: clip.clone(),
        };
        let entries = vec![Listed {
            name: "corrupt".to_owned(),
            path: PathBuf::from("/profiles/corrupt.json"),
            read: Err(ProfileError::NotAFile),
        }];
        let saved = Saved {
            path: PathBuf::from("/profiles/mine.json"),
            reference: ProfileRef {
                name: "mine".to_owned(),
                hash: "0123456789abcdef".to_owned(),
            },
        };
        // Both answers in, asked for generation 3 and media 1, the
        // session's current profile of the clip "earlier".
        let asked = || {
            let mut p = Profiles::default();
            p.current.insert(
                clip.clone(),
                Current {
                    name: "earlier".to_owned(),
                    by: By::Saved {
                        own: saved.reference.clone(),
                        over: None,
                    },
                },
            );
            p.listing = Some(Asked {
                at: at(3, 1),
                what: Job::done(Ok(entries.clone())),
            });
            p.saving = Some(Asked {
                at: at(3, 1),
                what: SaveJob {
                    name: "mine".to_owned(),
                    over: None,
                    job: Job::done(Ok(SaveAnswer::Saved(saved.clone()))),
                },
            });
            p
        };
        let dropped = |p: &Profiles| {
            p.listed.is_none() && !p.pending() && p.current(&clip, None) == Some("earlier")
        };
        let mut p = asked();
        assert!(p.poll(4, Some(MediaId(1))).is_empty());
        assert!(dropped(&p), "polled for generation 4, the project let go");
        let mut p = asked();
        assert!(p.poll(3, Some(MediaId(2))).is_empty());
        assert!(dropped(&p), "polled for media 2");
        let mut p = asked();
        assert!(p.poll(3, None).is_empty());
        assert!(dropped(&p), "polled with no project open");
        let mut p = asked();
        assert!(p.poll(3, Some(MediaId(1))).is_empty());
        must_fail(
            "the answers polled for their own project and media",
            dropped(&p),
        );
        assert_eq!(
            p.listed.as_ref().map(|l| &l.what),
            Some(&Ok(entries.clone())),
            "the listing taken"
        );
        assert_eq!(
            p.current(&clip, None),
            Some("mine"),
            "the saved name current"
        );

        // The join at exit: a listing still running when the project is
        // let go leaves its thread to take_threads.
        let (go, wait) = mpsc::channel::<()>();
        let job = Job::spawn("test-profile-list", move || {
            let _ = wait.recv();
            Ok(Vec::new())
        });
        let kept = |threads: &[JoinHandle<()>]| threads.len() == 1;
        let mut reframe = Reframe::default();
        reframe.profiles.listing = Some(Asked {
            at: at(0, 1),
            what: job,
        });
        reframe.let_go();
        assert!(!reframe.profile_pending(), "the job given up");
        let mut threads = reframe.take_threads();
        assert!(
            kept(&threads),
            "the listing's thread kept: {}",
            threads.len()
        );
        let mut none = Reframe::default();
        none.let_go();
        must_fail(
            "a Reframe with no profile job keeps a thread",
            kept(&none.take_threads()),
        );
        go.send(()).unwrap();
        threads.pop().unwrap().join().unwrap();
    }

    /// `current_profile`'s arms on listings made by hand, and through
    /// `Profiles`' own entry points: a save's answer taken and an apply
    /// each make their name the session's current profile.
    ///
    /// Control: a listed stitch profile of the media's reference's name
    /// and another hash isn't current.
    #[test]
    fn the_current_profile_is_the_last_saved_or_applied_else_the_medias() {
        let source = source();
        let mine = loaded("mine", store::of_source("mine", source, 0).unwrap());
        let entries = [listed(&mine)];
        let reference = Some(&mine.reference);
        assert_eq!(
            current_profile(Some("session"), reference, &entries).as_deref(),
            Some("session"),
            "the session's wins over the media's"
        );
        assert_eq!(
            current_profile(None, reference, &entries).as_deref(),
            Some("mine"),
            "the media's reference, listed"
        );
        assert_eq!(current_profile(None, None, &entries), None, "no reference");
        let broken = [Listed {
            read: Err(ProfileError::Damaged { line: 1, column: 1 }),
            ..listed(&mine)
        }];
        assert_eq!(
            current_profile(None, reference, &broken),
            None,
            "an entry listed with an error"
        );
        assert_eq!(
            current_profile(None, reference, &[]),
            None,
            "nothing listed"
        );
        let mut changed = mine.profile.clone();
        changed.tune.feather_deg += 1.0;
        let changed = loaded("mine", changed);
        assert_ne!(changed.reference.hash, mine.reference.hash);
        let current = current_profile(None, reference, &[listed(&changed)]);
        must_fail(
            "a listed profile of the media's name and another hash",
            current == Some("mine".to_owned()),
        );

        // A save's answer taken.
        let clip = PathBuf::from("/videos/clip.insv");
        let at = At {
            generation: 0,
            media: MediaId(1),
            path: clip.clone(),
        };
        let named = |name: &str, hash: &str| ProfileRef {
            name: name.to_owned(),
            hash: hash.to_owned(),
        };
        let own = named("saved", "fedcba9876543210");
        let mut p = Profiles {
            saving: Some(Asked {
                at: at.clone(),
                what: SaveJob {
                    name: "saved".to_owned(),
                    over: Some(mine.reference.clone()),
                    job: Job::done(Ok(SaveAnswer::Saved(Saved {
                        path: PathBuf::from("/profiles/saved.json"),
                        reference: own.clone(),
                    }))),
                },
            }),
            ..Profiles::default()
        };
        assert!(p.poll(0, Some(MediaId(1))).is_empty());
        assert_eq!(
            p.current(&clip, None),
            Some("saved"),
            "a save's answer taken"
        );
        // While the source names what it named as the save began, or the
        // saved one itself, and not once it names another: an agent's
        // apply since, with the project closed, say.
        let theirs = named("theirs", "0123456789abcdef");
        assert_eq!(p.current(&clip, Some(&mine.reference)), Some("saved"));
        assert_eq!(p.current(&clip, Some(&own)), Some("saved"), "its own");
        assert_eq!(p.current(&clip, Some(&theirs)), None, "another's apply");

        // An apply from the menu, on the fixture's project.
        let mut app = app();
        let doc = Doc::untitled(made().media.clone(), INITIAL_VIEW).unwrap();
        app.state.reframe.doc = Some(doc);
        app.state.profile_root = Some(PathBuf::from("/no/root/is/read"));
        let at = at_now(&app.state);
        app.state.reframe.profiles.listed = Some(Asked {
            at: at.clone(),
            what: Ok(vec![listed(&mine)]),
        });
        act(&mut app.state, Ask::Apply("mine".to_owned()));
        let doc = app.state.reframe.doc.as_ref().unwrap();
        assert_eq!(doc.undo_label().as_deref(), Some("Apply profile mine"));
        assert_eq!(
            app.state
                .reframe
                .profiles
                .current(&at.path, Some(&mine.reference)),
            Some("mine"),
            "an apply"
        );
        assert!(!app.state.reframe.profile_pending(), "an apply runs no job");

        // The default's apply, on a new project of the same file.
        let doc = Doc::untitled(made().media.clone(), INITIAL_VIEW).unwrap();
        app.state.reframe.doc = Some(doc);
        let default = loaded("default", store::of_source("default", source, 0).unwrap());
        opened(&mut app.state, Ok(Some(default.clone())));
        assert_eq!(
            app.state
                .reframe
                .profiles
                .current(&at.path, Some(&default.reference)),
            Some("default"),
            "the default's apply"
        );
        let step = (app.state.reframe.generation(), apply_label("default"));
        assert_eq!(app.state.reframe.profiles.default_step(), Some(&step));
    }

    /// Whether the Profile line's button `label`, in the harness `h`, is
    /// disabled and says `why` as its AccessKit description, read with no
    /// hover and no tooltip delay, as the window's tests read a seam
    /// row's reason.
    fn disabled_saying(
        h: &egui_kittest::Harness<'_>,
        label: &str,
        why: &str,
    ) -> Result<(), String> {
        use egui_kittest::kittest::{NodeT, Queryable};
        let button = h.get_by_role_and_label(egui::Role::Button, label);
        let node = button.accesskit_node();
        match (node.is_disabled(), node.description()) {
            (true, Some(d)) if d == why => Ok(()),
            (off, d) => Err(format!("{label} disabled {off}, described {d:?}")),
        }
    }

    /// Why the Profile line's buttons can't be pressed, as `line` reads it
    /// from the app and `line_ui` draws it: with no root, all three say
    /// [`NO_ROOT`], whatever the camera; with a root and a camera that has
    /// no folder (no serial here), all three say [`NO_FOLDER`]; and the
    /// line says it once more under them. With a root and a folder,
    /// [`USE_FOR_CAMERA`] alone says [`NO_CURRENT`] while the media has no
    /// current stitch profile, and [`UNCHECKED`] while its source names
    /// one that no listing has looked for.
    ///
    /// Controls: the fixture's own camera, with a root, read by the
    /// [`NO_FOLDER`] check; the root given back, read by the [`NO_ROOT`]
    /// check; a current profile, read by the [`NO_CURRENT`] check; and a
    /// reference the listing hasn't, and no reference, each read by the
    /// [`UNCHECKED`] check.
    #[test]
    fn the_profile_lines_buttons_say_why_they_cant_be_pressed() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        use spherecut_core::project::Source;

        let buttons = [APPLY_MENU, SAVE_AS, USE_FOR_CAMERA];
        let mut app = app();
        let root = PathBuf::from("/no/root/is/read");
        let mut media = made().media.clone();
        match &mut media.source {
            Source::DualFisheye(d) => d.camera.serial = None,
            other => panic!("the fixture's source is {other:?}"),
        }
        let no_serial = || Doc::untitled(media.clone(), INITIAL_VIEW).unwrap();
        let own = || Doc::untitled(made().media.clone(), INITIAL_VIEW).unwrap();
        // Each check reads one drawing of the line as `line` gives it now.
        let says_all = |s: &AppState, why: &str| {
            let line = line(s);
            let mut h = Harness::new_ui(|ui| {
                line_ui(ui, &line);
            });
            h.step();
            for label in buttons {
                disabled_saying(&h, label, why)?;
            }
            match h.query_all_by_label(why).count() {
                1 => Ok(()),
                n => Err(format!("the line says why {n} times")),
            }
        };
        let says_use = |s: &AppState, why: &str| {
            let line = line(s);
            let mut h = Harness::new_ui(|ui| {
                line_ui(ui, &line);
            });
            h.step();
            disabled_saying(&h, USE_FOR_CAMERA, why)
        };

        // A camera with no folder, with a root.
        app.state.reframe.doc = Some(no_serial());
        app.state.profile_root = Some(root.clone());
        if let Err(e) = says_all(&app.state, NO_FOLDER) {
            panic!("a camera with no serial: {e}");
        }
        app.state.reframe.doc = Some(own());
        must_fail(
            "the fixture's own camera, with a root, read as having no folder",
            says_all(&app.state, NO_FOLDER),
        );

        // No root, with each camera: the root's reason wins.
        app.state.profile_root = None;
        if let Err(e) = says_all(&app.state, NO_ROOT) {
            panic!("no root, the fixture's camera: {e}");
        }
        app.state.reframe.doc = Some(no_serial());
        if let Err(e) = says_all(&app.state, NO_ROOT) {
            panic!("no root, a camera with no serial: {e}");
        }
        app.state.reframe.doc = Some(own());
        app.state.profile_root = Some(root);
        must_fail(
            "the root given back, read as none",
            says_all(&app.state, NO_ROOT),
        );

        // A root and a folder: Use for this camera waits for a profile.
        if let Err(e) = says_use(&app.state, NO_CURRENT) {
            panic!("no current profile: {e}");
        }
        // A media whose source names a stitch profile no listing has found
        // yet, as a project loaded in a new session: Use for this camera
        // says to open Apply… (the M3.16 review's P12); with a listing in
        // that hasn't it unchanged, that there is none.
        let mut referenced = made().media.clone();
        match &mut referenced.source {
            Source::DualFisheye(d) => {
                d.profile = Some(ProfileRef {
                    name: "x".to_owned(),
                    hash: "0123456789abcdef".to_owned(),
                });
            }
            other => panic!("the fixture's source is {other:?}"),
        }
        app.state.reframe.doc = Some(Doc::untitled(referenced, INITIAL_VIEW).unwrap());
        if let Err(e) = says_use(&app.state, UNCHECKED) {
            panic!("a reference no listing has found: {e}");
        }
        app.state.reframe.profiles.listed = Some(Asked {
            at: at_now(&app.state),
            what: Ok(Vec::new()),
        });
        if let Err(e) = says_use(&app.state, NO_CURRENT) {
            panic!("a reference the listing hasn't: {e}");
        }
        must_fail(
            "a reference the listing hasn't, read as unchecked",
            says_use(&app.state, UNCHECKED),
        );
        app.state.reframe.profiles.listed = None;
        app.state.reframe.doc = Some(own());
        must_fail(
            "no reference, read as unchecked",
            says_use(&app.state, UNCHECKED),
        );
        let path = at_now(&app.state).path;
        app.state.reframe.profiles.current.insert(
            path,
            Current {
                name: "mine".to_owned(),
                by: By::Saved {
                    own: ProfileRef {
                        name: "mine".to_owned(),
                        hash: "0123456789abcdef".to_owned(),
                    },
                    over: None,
                },
            },
        );
        must_fail(
            "Use for this camera with mine current",
            says_use(&app.state, NO_CURRENT),
        );
    }

    /// A list job running keeps the idle window asking for a pass every
    /// 50 ms, through `Reframe::profile_pending`, while `Reframe::pending`
    /// keeps its meaning (a load, a save or a making); taken, it doesn't.
    ///
    /// Controls: the same repaint check with the job taken, and
    /// `profile_pending` then, must fail.
    #[test]
    fn a_pending_profile_job_keeps_the_idle_window_repainting() {
        let mut app = app();
        let (answer, rx) = mpsc::channel();
        let at = At {
            generation: app.state.reframe.generation(),
            media: MediaId(1),
            path: PathBuf::from("/videos/clip.insv"),
        };
        app.state.reframe.profiles.listing = Some(Asked {
            at: at.clone(),
            what: Job::from_receiver(rx),
        });
        assert!(app.state.reframe.profile_pending(), "a listing runs");
        assert!(!app.state.reframe.pending(), "pending keeps its meaning");
        // A fresh context, whose repaint delay starts at Duration::MAX,
        // calls its callback for any shorter one asked for.
        let repainted = |s: &AppState| {
            let ctx = egui::Context::default();
            let delay = Arc::new(AtomicU64::new(u64::MAX));
            let seen = delay.clone();
            ctx.set_request_repaint_callback(move |info| {
                let ms = u64::try_from(info.delay.as_millis()).unwrap_or(u64::MAX);
                seen.store(ms, Ordering::SeqCst);
            });
            s.request_repaint(&ctx);
            delay.load(Ordering::SeqCst) == 50
        };
        assert!(repainted(&app.state), "a repaint asked for after 50 ms");
        answer.send(Ok(Vec::new())).unwrap();
        let generation = app.state.reframe.generation();
        assert!(
            app.state
                .reframe
                .profiles
                .poll(generation, Some(at.media))
                .is_empty()
        );
        assert!(
            !app.state.reframe.pending(),
            "pending still keeps its meaning"
        );
        must_fail("the idle window with no profile job", repainted(&app.state));
        must_fail(
            "profile_pending with the job taken",
            app.state.reframe.profile_pending(),
        );
    }

    /// A new project's default stitch profile (M3 plan 17, 4378-4380) is
    /// its one first step, labelled as an apply, with the project still
    /// clean and an Info notice naming it with Undo; that Undo takes it
    /// back only while it is the step on top, and the project is then
    /// dirty. A default validate refuses, and a mark whose stitch profile
    /// is gone, record nothing, leave the project clean at revision 0 and
    /// warn in core's or the store's words, naming no profile.
    ///
    /// Controls: Undo with the default's step on top undoes it, so the
    /// "left" check sees the step above it; and the default's edits
    /// recorded with no `mark_clean` leave the project dirty, so the
    /// "opened clean" check sees `mark_clean`.
    #[test]
    fn a_new_projects_default_is_one_undo_step_and_leaves_it_clean() {
        // The fixture first: making it removes the folder the root is in.
        let source = source();
        let made_tune = source.tune;
        let folder =
            std::env::temp_dir().join(format!("spherecut-app-profile-{}", std::process::id()));
        let root = folder.join("default");
        let fresh = || Doc::untitled(made().media.clone(), INITIAL_VIEW).unwrap();
        let tune_of = |doc: &Doc| doc.camera().unwrap().tune;
        let opened_clean = |doc: &Doc| !doc.dirty() && doc.history.cursor() == 1;
        let untouched = |doc: &Doc| doc.project.revision() == 0 && !doc.dirty();
        // A default saved and marked, then read as the making job reads
        // it, on this unmarked thread.
        let mark = |name: &str, tune: Tune| {
            let mut profile = store::of_source(name, source, 0).unwrap();
            profile.tune = tune;
            store::save(&root, &profile).unwrap();
            store::mark_default(&root, &source.camera, name).unwrap();
            store::default_of(&root, &source.camera)
        };
        let names_none = |n: &Notice| {
            n.kind == NoticeKind::Profile
                && n.severity == Severity::Warning
                && n.what == DEFAULT_NOT_APPLIED
                && !format!("{} {}", n.what, n.impact).contains("chosen")
                && n.action.is_none()
        };
        assert_ne!(fixture_tune(), made_tune, "another tune than the made one");
        let label = apply_label("chosen");

        // Opened with it: one step, clean, its notice, and Undo.
        let read = mark("chosen", fixture_tune());
        let mut doc = fresh();
        let notice = record_default(&mut doc, read.clone()).expect("a notice");
        assert_eq!(
            (notice.kind, notice.severity, notice.action),
            (
                NoticeKind::Profile,
                Severity::Info,
                Some(NoticeAction::UndoProfile)
            )
        );
        assert_eq!(notice.what, format!("{OPENED_WITH} chosen"));
        assert!(opened_clean(&doc), "one step, and clean");
        assert_eq!(doc.undo_label(), Some(label.clone()));
        assert_eq!(tune_of(&doc), fixture_tune(), "the default's tune");
        assert!(undo_default(&mut doc, &label), "Undo takes it back");
        assert_eq!(tune_of(&doc), made_tune, "the made tune");
        assert!(doc.dirty(), "the undone project is dirty");

        // Another step on top: the default's Undo leaves it.
        let left = |doc: &mut Doc| {
            let revision = doc.project.revision();
            !undo_default(doc, &label) && doc.project.revision() == revision
        };
        let mut covered = fresh();
        record_default(&mut covered, read.clone()).unwrap();
        let loaded = read.clone().unwrap().unwrap();
        let media = covered.media().unwrap().id;
        let again = store::edits(media, covered.camera().unwrap(), &loaded).unwrap();
        covered.record("Another step", &again.edits).unwrap();
        assert_eq!(covered.history.cursor(), 2, "the same edits again");
        assert!(left(&mut covered), "another step on top is left");
        let mut on_top = fresh();
        record_default(&mut on_top, read.clone()).unwrap();
        must_fail("the default's step on top is left", left(&mut on_top));

        // The control of mark_clean: the same step recorded alone.
        let mut unmarked = fresh();
        let applying = store::edits(media, unmarked.camera().unwrap(), &loaded).unwrap();
        unmarked.record(&label, &applying.edits).unwrap();
        must_fail(
            "a default's step not counted clean",
            opened_clean(&unmarked),
        );

        // A default validate refuses: nothing recorded, core's words.
        let mut wide = fixture_tune();
        wide.feather_deg = 40.0;
        let mut doc = fresh();
        let warned = record_default(&mut doc, mark("chosen", wide)).expect("a warning");
        assert!(names_none(&warned), "{warned:?}");
        assert!(
            warned.impact.contains("feather"),
            "core's words: {warned:?}"
        );
        assert!(untouched(&doc), "refused: revision 0 and clean");

        // A mark whose stitch profile was deleted: default_of's error.
        let file = store::folder(&root, &source.camera)
            .unwrap()
            .join("chosen.json");
        std::fs::remove_file(&file).unwrap();
        let gone = store::default_of(&root, &source.camera);
        let words = gone.clone().unwrap_err().to_string();
        let mut doc = fresh();
        let warned = record_default(&mut doc, gone).expect("a warning");
        assert!(names_none(&warned), "{warned:?}");
        assert_eq!(warned.impact, words, "the store's words");
        assert!(untouched(&doc), "unread: revision 0 and clean");
        // Nothing read: nothing recorded and no notice.
        let mut doc = fresh();
        assert!(record_default(&mut doc, Ok(None)).is_none());
        assert!(untouched(&doc));

        std::fs::remove_dir_all(&root).unwrap();
        let _ = std::fs::remove_dir(&folder);
    }

    /// Section 17's place, `$XDG_CONFIG_HOME/spherecut/stitch` or
    /// `$HOME/.config/spherecut/stitch`, through `camera::profile::root`;
    /// none under `--smoke` and none with no absolute home. `run` gives
    /// the window this root through `crate::run::configure`, which the
    /// smoke tests' app is made through too: tests/smoke.rs's camera-file
    /// test holds that a smoke run applies no camera default, and that
    /// the same app configured with no smoke run does.
    #[test]
    fn the_profile_root_is_the_config_homes_stitch_folder_and_none_under_smoke() {
        let both = [("XDG_CONFIG_HOME", "/cfg"), ("HOME", "/home/p")];
        let root = root_for(vars(&both), false);
        assert_eq!(
            root,
            Some(spherecut_camera::profile::root(Path::new("/cfg"))),
            "an absolute XDG_CONFIG_HOME: camera::profile::root of it"
        );
        assert_eq!(
            root,
            Some(PathBuf::from("/cfg/spherecut/stitch")),
            "an absolute XDG_CONFIG_HOME: section 17's place"
        );
        let home = Some(PathBuf::from("/home/p/.config/spherecut/stitch"));
        let relative = [("XDG_CONFIG_HOME", "cfg"), ("HOME", "/home/p")];
        assert_eq!(
            root_for(vars(&relative), false),
            home,
            "a relative XDG_CONFIG_HOME counts as unset"
        );
        assert_eq!(
            root_for(vars(&[("HOME", "/home/p")]), false),
            home,
            "no XDG_CONFIG_HOME: HOME's .config"
        );
        assert_eq!(
            root_for(vars(&[("HOME", "home/p")]), false),
            None,
            "a relative HOME and no XDG_CONFIG_HOME: no root"
        );
        // The check that a run keeps profiles somewhere, which holds with
        // an absolute HOME and must fail under --smoke with the same.
        let kept = |root: &Option<PathBuf>| root.is_some();
        assert!(
            kept(&root_for(vars(&[("HOME", "/home/p")]), false)),
            "an absolute HOME: a root"
        );
        let smoke = root_for(vars(&both), true);
        assert_eq!(smoke, None, "--smoke: no root");
        let root = root_for(vars(&[("HOME", "/home/p")]), true);
        must_fail("the profile root under --smoke", kept(&root));
    }

    /// Another calibration's stitch profile, applied from the menu or as
    /// a new project's default, gives a warning of the Profile kind whose
    /// words hold both hashes and not the profile's name, the default's
    /// with Undo; and the warning shows over a Profile notice the user
    /// dismissed, since it goes up through `push_profile_notice`.
    ///
    /// Controls: the same stitch profile with the media's own hash gives
    /// no warning; and the warning pushed through `Notices::push` alone
    /// over the dismissed notice is left hidden, so the shown check sees
    /// the flag push keeps.
    #[test]
    fn an_applied_profile_of_another_calibration_warns_naming_both_hashes() {
        const OTHER: &str = "0123456789abcdef";
        let source = source();
        let media = made().media.id;
        assert_ne!(source.calibration.hash, OTHER, "the fixture's own hash");
        let of_hash = |hash: &str| {
            let mut profile = store::of_source("recal", source, 0).unwrap();
            profile.calibration_hash = hash.to_owned();
            loaded("recal", profile)
        };
        let applying = store::edits(media, source, &of_hash(OTHER)).unwrap();
        assert!(applying.other_calibration.is_some());
        let warned = |notice: &Option<Notice>| {
            notice.as_ref().is_some_and(|n| {
                let words = format!("{} {}", n.what, n.impact);
                n.kind == NoticeKind::Profile
                    && n.severity == Severity::Warning
                    && words.contains(OTHER)
                    && words.contains(&source.calibration.hash)
                    && !words.contains("recal")
            })
        };
        let apply = applied_notice("recal", &applying, AppliedBy::Apply);
        let default = applied_notice("recal", &applying, AppliedBy::Default);
        assert!(warned(&apply), "Apply ▾'s: {apply:?}");
        assert!(warned(&default), "the default's: {default:?}");
        assert_eq!(apply.as_ref().and_then(|n| n.action), None);
        assert_eq!(
            default.as_ref().and_then(|n| n.action),
            Some(NoticeAction::UndoProfile)
        );

        let own = store::edits(media, source, &of_hash(&source.calibration.hash)).unwrap();
        assert_eq!(own.other_calibration, None);
        assert_eq!(applied_notice("recal", &own, AppliedBy::Apply), None);
        let info = applied_notice("recal", &own, AppliedBy::Default);
        let opened = info.clone().expect("the default's note");
        assert_eq!(opened.severity, Severity::Info);
        assert_eq!(opened.what, format!("{OPENED_WITH} recal"));
        assert_eq!(opened.action, Some(NoticeAction::UndoProfile));
        must_fail("the media's own calibration", warned(&info));

        let warning = apply.expect("the warning");
        let shown = |notices: &Notices| {
            notices
                .shown()
                .iter()
                .any(|n| n.kind == NoticeKind::Profile && n.severity == Severity::Warning)
        };
        let dismissed = || {
            let mut notices = Notices::default();
            notices.push(opened.clone());
            notices.dismiss(&NoticeKind::Profile);
            notices
        };
        let mut notices = dismissed();
        push_profile_notice(&mut notices, warning.clone());
        assert!(shown(&notices), "the warning over a dismissed note");
        let mut notices = dismissed();
        notices.push(warning);
        must_fail(
            "a profile warning pushed over a dismissed profile notice",
            shown(&notices),
        );
    }

    /// Whether egui's own fonts, as a window has them, hold a glyph for
    /// each of `words`' characters in the body's font, as stitch.rs's
    /// test of the pane's units asks: those they lack. A kittest window
    /// panics on a glyph its fonts lack, and eframe draws a box for it.
    fn drawable_by_egui(words: &str) -> Result<(), String> {
        let ctx = egui::Context::default();
        // One pass loads the fonts; its textures go nowhere.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let id = egui::TextStyle::Body.resolve(&ctx.global_style());
        let lacking: Vec<char> =
            ctx.fonts_mut(|f| words.chars().filter(|c| !f.has_glyph(&id, *c)).collect());
        if lacking.is_empty() {
            Ok(())
        } else {
            Err(format!("no glyph for {lacking:?} in {words:?}"))
        }
    }

    /// The Profile line's words, its window's and its notices' are drawn
    /// with glyphs egui's own fonts have: 13.3's "Apply ▾" is not, since
    /// they have no down arrow, so the menu is [`APPLY_MENU`].
    ///
    /// Control: the plan's "Apply ▾".
    #[test]
    fn the_profile_line_s_words_are_drawn_with_egui_s_own_glyphs() {
        let label = apply_label("mine");
        let opened = format!("{OPENED_WITH} mine");
        let marked = format!("{MARKED} mine");
        let not_listed = format!("{NOT_LISTED}: {LOST}");
        let words = [
            APPLY_MENU,
            SAVE_AS,
            USE_FOR_CAMERA,
            READING,
            SAVE_WINDOW,
            SAVE_BUTTON,
            PROFILE_NAME,
            TAKEN,
            REPLACE,
            UNDO,
            PROFILE,
            NONE,
            NO_ROOT,
            NO_FOLDER,
            NO_CURRENT,
            NO_PROFILES,
            NOT_SAVED,
            NOT_MARKED,
            NOT_APPLIED,
            DEFAULT_NOT_APPLIED,
            LOST,
            APPLIED_ANYWAY,
            OPENED_IMPACT,
            UNCHECKED,
            MARKED,
            MARKED_IMPACT,
            NOT_LISTED,
            &opened,
            &label,
            &marked,
            &not_listed,
        ];
        for w in words {
            drawable_by_egui(w).unwrap();
        }
        must_fail("the plan's Apply ▾", drawable_by_egui("Apply ▾"));
    }

    /// A doc of the fixture's media, its source as `edit` leaves it, in a
    /// fresh app whose root is never read, with `entries` listed for it
    /// as Apply… lists them.
    fn applying(edit: impl FnOnce(&mut DualFisheye), entries: &[&Loaded]) -> SpherecutApp {
        use spherecut_core::project::Source;
        let mut media = made().media.clone();
        match &mut media.source {
            Source::DualFisheye(d) => edit(d),
            other => panic!("the fixture's source is {other:?}"),
        }
        let mut app = app();
        app.state.reframe.doc = Some(Doc::untitled(media, INITIAL_VIEW).unwrap());
        app.state.profile_root = Some(PathBuf::from("/no/root/is/read"));
        let at = at_now(&app.state);
        app.state.reframe.profiles.listed = Some(Asked {
            at,
            what: Ok(entries.iter().map(|l| listed(l)).collect()),
        });
        app
    }

    /// The open media's camera source.
    fn camera_of(s: &AppState) -> DualFisheye {
        s.reframe.doc.as_ref().unwrap().camera().unwrap().clone()
    }

    /// Use for this camera marks the session's current stitch profile
    /// only while the project still has it (the M3.16 review's P5): an
    /// apply is current while the media's reference is the one it wrote,
    /// so after Apply recal, Apply x and an undo the button marks recal,
    /// the one the line names; after a second undo, none; and x again
    /// once both are redone. A mark that was made is an Info notice
    /// naming the stitch profile it marked.
    ///
    /// Controls: the "marks recal" check with x applied on top; and the
    /// "names x" check on a mark that failed.
    #[test]
    fn use_for_this_camera_marks_what_the_project_still_has_through_undo_and_redo() {
        let source = source();
        let mut recal = store::of_source("recal", source, 0).unwrap();
        recal.tune = fixture_tune();
        let recal = loaded("recal", recal);
        let x = loaded("x", store::of_source("x", source, 0).unwrap());
        assert_ne!(recal.reference, x.reference);
        let mut app = applying(|_| {}, &[&recal, &x]);
        let s = &mut app.state;
        let marks = |s: &AppState| line(s).current;
        let names = |s: &AppState| line(s).name;
        act(s, Ask::Apply("recal".to_owned()));
        act(s, Ask::Apply("x".to_owned()));
        assert_eq!(s.reframe.doc.as_ref().unwrap().history.cursor(), 2);
        assert_eq!(names(s).as_deref(), Some("x"));
        assert_eq!(marks(s).as_deref(), Some("x"), "x applied on top");
        must_fail(
            "x applied on top, read as marking recal",
            marks(s).as_deref() == Some("recal"),
        );
        s.undo();
        assert_eq!(names(s).as_deref(), Some("recal"), "the line, x undone");
        assert_eq!(marks(s).as_deref(), Some("recal"), "x undone");
        s.undo();
        assert_eq!(names(s), None, "the line, both undone");
        assert_eq!(marks(s), None, "both undone");
        s.redo();
        s.redo();
        assert_eq!(marks(s).as_deref(), Some("x"), "both redone");

        // The mark's answer, taken for its own project and media.
        let at = at_now(s);
        let answer = |marked: Result<String, ProfileError>| {
            let mut p = Profiles {
                marking: Some(Asked {
                    at: at.clone(),
                    what: Job::done(marked),
                }),
                ..Profiles::default()
            };
            p.poll(at.generation, Some(at.media))
        };
        let names_x = |notices: &[Notice]| {
            matches!(notices, [n] if n.kind == NoticeKind::Profile
                && n.severity == Severity::Info
                && n.what == format!("{MARKED} x")
                && n.impact == MARKED_IMPACT)
        };
        let made = answer(Ok("x".to_owned()));
        assert!(names_x(&made), "{made:?}");
        let failed = answer(Err(ProfileError::NotAFile));
        must_fail("a mark that failed, read as made", names_x(&failed));
    }

    /// A stitch profile core refuses, chosen from Apply… (a feather of 40°,
    /// which save and list take and validate doesn't), records nothing
    /// and warns "Apply profile: not done" in core's words, naming no
    /// profile: the words rule's one departure, `AppState::edit_as` with
    /// [`APPLY_PROFILE`] (the M3.16 review's P8).
    ///
    /// Control: the regression's own path, `AppState::edit` with the
    /// step's label, whose warning the same check reads as naming it.
    #[test]
    fn a_refused_apply_records_nothing_and_its_warning_names_no_profile() {
        let name = "zqwide";
        let mut wide = store::of_source(name, source(), 0).unwrap();
        wide.tune = fixture_tune();
        wide.tune.feather_deg = 40.0;
        let wide = loaded(name, wide);
        let warned = |s: &AppState| -> Result<(), String> {
            let n = s.notices.get(&NoticeKind::Edit).ok_or("no Edit notice")?;
            let words = format!("{} {}", n.what, n.impact);
            if words.contains(name) {
                Err(format!("the profile named: {words}"))
            } else if n.severity != Severity::Warning
                || n.what != format!("{APPLY_PROFILE}: not done")
            {
                Err(format!("{:?}: {words}", n.severity))
            } else if !n.impact.contains("feather_deg of 40") {
                Err(format!("not core's words: {words}"))
            } else {
                Ok(())
            }
        };
        let mut app = applying(|_| {}, &[&wide]);
        let s = &mut app.state;
        let doc = s.reframe.doc.as_ref().unwrap();
        let before = (
            doc.project.revision(),
            doc.history.cursor(),
            doc.undo_label(),
        );
        let was = camera_of(s);
        act(s, Ask::Apply(name.to_owned()));
        let doc = s.reframe.doc.as_ref().unwrap();
        let after = (
            doc.project.revision(),
            doc.history.cursor(),
            doc.undo_label(),
        );
        assert_eq!(after, before, "nothing recorded");
        assert_eq!(camera_of(s), was, "the source as it was");
        assert_eq!(line(s).current, None, "no current profile");
        assert!(s.notices.get(&NoticeKind::Profile).is_none());
        if let Err(e) = warned(s) {
            panic!("the refused apply: {e}");
        }

        let mut regressed = applying(|_| {}, &[&wide]);
        let s = &mut regressed.state;
        let media = at_now(s).media;
        let edits = store::edits(media, source(), &wide).unwrap().edits;
        assert!(!s.edit(&apply_label(name), &edits), "refused");
        let e = must_fail(
            "the step's label as the refusal's words",
            warned(&regressed.state),
        );
        assert!(e.starts_with("the profile named"), "{e}");
    }

    /// A stitch profile with a fitted geometry, chosen from Apply… on a
    /// project whose media takes it (the M3.16 review's "not reached";
    /// the menu's entry asks `act` for exactly this, so this is the
    /// window's path): one step, labelled as its apply, whose edit is one
    /// set_source holding the geometry, Fitted, and the tune; the line
    /// names it after; and undo, Ctrl+Z's, gives the source back bit for
    /// bit, as its JSON's bytes.
    ///
    /// Controls: the "one set_source" check on a tune-only stitch
    /// profile's apply, a set_stitch; and the "bit for bit" check on the
    /// source as applied.
    #[test]
    fn a_profile_with_a_fitted_geometry_applies_from_the_menu_as_one_set_source_step() {
        use spherecut_core::project::{Edit, Source};
        use spherecut_sphere::rig::Status;
        let source = source();
        let mut fitted = source.clone();
        fitted.geometry.status = Status::Fitted;
        fitted.geometry.evidence = "fitted by the app's test".to_owned();
        fitted.tune = fixture_tune();
        let geometry = loaded("fitted", store::of_source("fitted", &fitted, 0).unwrap());
        assert_eq!(geometry.profile.geometry.as_ref(), Some(&fitted.geometry));
        let mut plain = store::of_source("plain", source, 0).unwrap();
        plain.tune = fixture_tune();
        let plain = loaded("plain", plain);
        assert_eq!(plain.profile.geometry, None);
        let one_set_source = |s: &AppState, name: &str| -> Result<(), String> {
            let doc = s.reframe.doc.as_ref().unwrap();
            let step = doc.history.undo_step().ok_or("no step")?;
            if doc.history.cursor() != 1 || step.label != apply_label(name) {
                return Err(format!("{} steps, {}", doc.history.cursor(), step.label));
            }
            match step.edits.as_slice() {
                [
                    Edit::SetSource {
                        source: Source::DualFisheye(d),
                        ..
                    },
                ] if d.geometry == fitted.geometry && d.tune == fitted.tune => Ok(()),
                other => Err(format!("the step's edits: {other:?}")),
            }
        };
        let bits = |d: &DualFisheye| serde_json::to_vec(d).unwrap();
        let made_bits = bits(source);

        let mut app = applying(|_| {}, &[&geometry, &plain]);
        let s = &mut app.state;
        act(s, Ask::Apply("fitted".to_owned()));
        if let Err(e) = one_set_source(s, "fitted") {
            panic!("the fitted geometry's apply: {e}");
        }
        let applied = camera_of(s);
        assert_eq!(applied.geometry.status, Status::Fitted);
        assert_eq!(applied.profile, Some(geometry.reference.clone()));
        assert_eq!(line(s).name.as_deref(), Some("fitted"), "the line after");
        must_fail(
            "the source as applied, read as the made one",
            bits(&applied) == made_bits,
        );
        s.undo();
        assert_eq!(bits(&camera_of(s)), made_bits, "undone, bit for bit");
        assert_eq!(line(s).name, None, "the line undone");

        let mut tune_only = applying(|_| {}, &[&geometry, &plain]);
        act(&mut tune_only.state, Ask::Apply("plain".to_owned()));
        let e = must_fail(
            "a tune-only profile's apply, read as one set_source",
            one_set_source(&tune_only.state, "plain"),
        );
        assert!(e.contains("SetStitch"), "{e}");
    }

    /// A listing whose job ended without an answer leaves Apply… saying
    /// so, not "Reading profiles…" with no job running (the M3.16
    /// review's P17), the menu drawn as `line_ui` draws it.
    ///
    /// Control: the same check while the listing still runs.
    #[test]
    fn a_lost_listing_leaves_the_menu_saying_it_ended_without_one() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let lost_words = format!("{NOT_LISTED}: {LOST}");
        let says_lost = |s: &AppState| {
            let line = line(s);
            let mut h = Harness::new_ui(|ui| {
                line_ui(ui, &line);
            });
            h.step();
            h.get_by_role_and_label(egui::Role::Button, APPLY_MENU)
                .click();
            h.step();
            h.step();
            match (h.query_by_label(&lost_words), h.query_by_label(READING)) {
                (Some(_), None) => Ok(()),
                (lost, reading) => Err(format!(
                    "lost said {}, reading said {}",
                    lost.is_some(),
                    reading.is_some()
                )),
            }
        };
        let mut app = applying(|_| {}, &[]);
        let at = at_now(&app.state);
        app.state.reframe.profiles.listed = None;
        let (answer, rx) = mpsc::channel::<Listing>();
        app.state.reframe.profiles.listing = Some(Asked {
            at: at.clone(),
            what: Job::from_receiver(rx),
        });
        let e = must_fail("a listing still running", says_lost(&app.state));
        assert_eq!(e, "lost said false, reading said true");
        drop(answer);
        assert!(
            app.state
                .reframe
                .profiles
                .poll(at.generation, Some(at.media))
                .is_empty()
        );
        assert!(!app.state.reframe.profile_pending(), "the job lost");
        if let Err(e) = says_lost(&app.state) {
            panic!("a lost listing: {e}");
        }
    }

    /// The save window's name can't be changed, nor saved by Enter, while
    /// a save runs (the M3.16 review's P18): a second name would reach
    /// `Profiles::save`, which saves nothing while one runs, and the
    /// window would close on the first's answer.
    ///
    /// Control: the same typing with no save running changes the name.
    /// (Enter isn't pressed there: it would save under the root.)
    #[test]
    fn the_save_windows_name_waits_while_a_save_runs() {
        use egui_kittest::Harness;
        use egui_kittest::kittest::Queryable;
        let typed = |app: SpherecutApp, enter: bool| {
            let mut h = Harness::new_ui_state(
                |ui, app: &mut SpherecutApp| save_window(&mut app.state, &ui.ctx().clone()),
                app,
            );
            h.step();
            h.get_by_role_and_label(egui::Role::TextInput, PROFILE_NAME)
                .focus();
            h.step();
            h.get_by_role_and_label(egui::Role::TextInput, PROFILE_NAME)
                .type_text("second");
            h.step();
            if enter {
                h.key_press(egui::Key::Enter);
                h.step();
            }
            let p = &h.state().state.reframe.profiles;
            let name = p.save_window.as_ref().map(|w| w.name.clone());
            let saving = p.saving.as_ref().map(|a| a.what.name.clone());
            (name, saving)
        };
        let window = |app: &mut SpherecutApp| {
            let at = at_now(&app.state);
            app.state.reframe.profiles.save_window = Some(SaveWindow {
                at: at.clone(),
                name: "first".to_owned(),
                refusal: None,
                taken: None,
            });
            at
        };
        let kept = |answer: &(Option<String>, Option<String>)| answer.0.as_deref() == Some("first");
        let mut app = applying(|_| {}, &[]);
        let at = window(&mut app);
        let (_answer, rx) = mpsc::channel();
        app.state.reframe.profiles.saving = Some(Asked {
            at,
            what: SaveJob {
                name: "first".to_owned(),
                over: None,
                job: Job::from_receiver(rx),
            },
        });
        let answer = typed(app, true);
        assert!(kept(&answer), "while a save runs: {answer:?}");
        assert_eq!(answer.1.as_deref(), Some("first"), "the save running");
        let mut idle = applying(|_| {}, &[]);
        window(&mut idle);
        let answer = typed(idle, false);
        must_fail("typing with no save running", kept(&answer));
    }

    /// The default's Undo follows its step and keeps what the user did
    /// with its notice (the M3.16 review's P6, as its fix review asked):
    /// a project opened with its default, the notice dismissed, then a
    /// later step: [`offer_undo`] takes the button away and the notice
    /// stays dismissed; undone back to the default's step, the button is
    /// offered again, still dismissed. And the notice's Undo asked for
    /// with a later step on top (as `AppState::end_look` makes one of a
    /// look under way) undoes nothing and leaves the notice up; with the
    /// default's step on top it takes the step back and the notice down.
    ///
    /// Controls: the "still dismissed" check on the notice put up again
    /// through [`push_profile_notice`], as a re-push would; and the "left
    /// up" check after the default's own Undo.
    #[test]
    fn the_defaults_undo_follows_its_step_and_keeps_the_notices_dismissal() {
        use spherecut_core::project::Edit;
        let mut chosen = store::of_source("chosen", source(), 0).unwrap();
        chosen.tune = fixture_tune();
        let chosen = loaded("chosen", chosen);
        let mut app = applying(|_| {}, &[]);
        let s = &mut app.state;
        opened(s, Ok(Some(chosen)));
        let profile = |notices: &Notices| {
            notices
                .get(&NoticeKind::Profile)
                .map(|n| (n.dismissed, n.action))
        };
        let undo = Some(NoticeAction::UndoProfile);
        assert_eq!(profile(&s.notices), Some((false, undo)), "opened");
        s.notices.dismiss(&NoticeKind::Profile);
        let cursor = |s: &AppState| s.reframe.doc.as_ref().unwrap().history.cursor();

        // A later step, the made tune again: the button goes, dismissed.
        let later = [Edit::SetStitch {
            media: at_now(s).media,
            tune: Some(source().tune),
            gains: None,
            profile: None,
        }];
        assert_ne!(camera_of(s).tune, source().tune, "the default's tune");
        assert!(s.edit("A later step", &later), "recorded");
        offer_undo(s);
        assert_eq!(profile(&s.notices), Some((true, None)), "a later step");
        // Undone back to the default's step: the button, dismissed.
        s.undo();
        offer_undo(s);
        assert_eq!(cursor(s), 1, "the default's step on top");
        assert_eq!(profile(&s.notices), Some((true, undo)), "on top again");
        // The control: the default's notice made again and pushed, as
        // a re-push with its button would make it.
        let mut pushed = s.notices.clone();
        let again = Notice::new(
            NoticeKind::Profile,
            Severity::Info,
            format!("{OPENED_WITH} chosen"),
        )
        .impact(OPENED_IMPACT)
        .action(NoticeAction::UndoProfile);
        push_profile_notice(&mut pushed, again);
        must_fail(
            "the notice put up again, read as still dismissed",
            profile(&pushed) == Some((true, undo)),
        );

        // Its Undo with the later step on top: nothing undone, left up.
        s.redo();
        offer_undo(s);
        let up = |s: &AppState| s.notices.get(&NoticeKind::Profile).is_some();
        s.notice_action(NoticeAction::UndoProfile);
        assert_eq!(cursor(s), 2, "the later step left on top");
        assert_eq!(camera_of(s).tune, source().tune, "the later step's tune");
        assert!(up(s), "the notice left up when its Undo did nothing");
        // With the default's step on top: undone, and the notice down.
        s.undo();
        offer_undo(s);
        s.notice_action(NoticeAction::UndoProfile);
        assert_eq!(cursor(s), 0, "the default undone");
        must_fail("the notice after the default's Undo, read as up", up(s));
    }
}
