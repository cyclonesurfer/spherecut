//! The reframer's project (M2 plan sections 10.1 to 10.3; amendment 2
//! items 20, 21, 29 and 36): the project open in the window, made
//! untitled from a video or loaded from a file, saved and closed, with
//! the file work on jobs; the viewer's keyed view, its look-around, and
//! the output frame it draws; and the trim the player keeps to.
//!
//! A project file opens under its lock and with the history beside it,
//! and saves with both, never over a file that changed on disk since
//! (a2-plan section 6): an agent's edits and the window's share one undo
//! history, and neither writes over the other.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spherecut_core::Time;
use spherecut_core::project::History;
use spherecut_core::project::autosave::{self, Found};
use spherecut_core::project::file::{self, MediaStatus};
use spherecut_core::project::folder::{
    By, FolderError, Holder, Identity, Kept, ProjectFolder, ProjectLock,
};
use spherecut_core::project::{
    Edit, InitialView, KeyId, Media, MediaId, Orientation, Output, Project, Source, ViewAnim,
};
use spherecut_media::backend::SeekMode;
use spherecut_media::doctor::Severity;
use spherecut_media::project::superseded_by_table;
use spherecut_media::spherical::Projection;
use spherecut_playback::{PlaySpan, PlayState};
use spherecut_render::Framing;
use spherecut_sphere::perspective::MIN_HFOV_DEG;
use spherecut_sphere::rig::Status;

use crate::app::AppState;
use crate::doc::{Doc, MAX_FOV_DEG, ViewValues};
use crate::jobs::{Job, Poll, Threads};
use crate::keymap::{Action, Keymap};
use crate::notices::{
    LENSES_EAC_PAIR, LENSES_EQUIRECT, LENSES_OTHER_TRACKS, LENSES_UNSTITCHABLE, Notice,
    NoticeAction, NoticeKind,
};
use crate::source::{CameraSource, STITCH_IT, TREAT_AS_EQUIRECT};

/// How long a change of the view that isn't a drag (a scroll, a key, a
/// projection switch) rests before it becomes key edits.
pub const SETTLE: Duration = Duration::from_millis(400);
/// The output frame's share of the viewer, on the side it fills.
pub const FRAME_FILL: f64 = 0.9;
/// What is past the output frame is multiplied by this, in linear light.
pub const FRAME_DIM: f64 = 0.25;
/// The badge a look-around shows, with the key view's chord in `keys`.
pub fn not_keyed(keys: &Keymap) -> String {
    match keys.text(Action::KeyView) {
        chord if chord.is_empty() => "Not keyed".to_owned(),
        chord => format!("Not keyed: {chord} to key"),
    }
}
/// How long an open or a save waits for an agent's call that holds the
/// project's lock (a2-plan 3.2). Another window's is never waited for.
pub const AGENT_WAIT: Duration = Duration::from_secs(2);

/// What the viewer shows of the view (section 10.2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Look {
    /// The keys' view at the frame on screen: what plays is what exports.
    #[default]
    Keyed,
    /// Being changed, from the frame at `at`, last moved at `moved`: key
    /// edits, or a look-around, once the drag ends or it rests.
    Editing { at: Time, moved: Instant },
    /// A change no key takes: shown, not keyed, until the next play,
    /// seek or step.
    Around,
}

impl Look {
    /// The overlay's word for it.
    pub fn label(self) -> &'static str {
        match self {
            Look::Keyed => "keyed",
            Look::Editing { .. } => "editing a key",
            Look::Around => "look-around (not keyed)",
        }
    }
}

/// A step that drops the open project, held while its unsaved changes
/// are asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pending {
    /// Open a video, or a project file.
    Open(PathBuf),
    Close,
    Quit,
    /// Open a copy a crash left as an untitled project: an untitled
    /// project's in the config folder, or one kept aside beside a project
    /// file (D129).
    Recover(crate::recover::Which),
}

/// The Save as window's folder and name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveAs {
    pub dir: PathBuf,
    pub name: String,
}

#[derive(Debug)]
enum Saved {
    Done {
        identity: Identity,
        lock: Arc<ProjectLock>,
        /// The project is saved, but its history isn't, for this reason.
        history_error: Option<String>,
        /// The project is saved, but its folder couldn't be flushed to
        /// disk after, for this reason (the M3.9 review's R3).
        flush_error: Option<String>,
    },
    /// The file is there, and the save wasn't to replace it.
    Exists,
    /// The file isn't what was loaded or last saved: something else
    /// wrote it since, and it wasn't saved over.
    Changed(String),
    Failed(String),
}

#[derive(Debug)]
struct Saving {
    job: Job<Saved>,
    path: PathBuf,
    /// The revision saved, and the project it was of.
    revision: u64,
    generation: u64,
}

/// A project file opened: the project, the history found beside it,
/// what the file was, its lock (none in a folder the window can't write)
/// and its media's status; and what the autosave beside it is (D129),
/// with its project's media's status where it is offered, and where a
/// copy that isn't the project's was kept aside: its name beside the
/// project, or why it couldn't be (none where it wasn't tried).
#[derive(Debug)]
pub(crate) struct Opened {
    pub(crate) project: Project,
    pub(crate) history: Kept,
    pub(crate) identity: Option<Identity>,
    pub(crate) lock: Option<ProjectLock>,
    pub(crate) status: Vec<MediaStatus>,
    pub(crate) autosave: Found,
    pub(crate) autosave_status: Vec<MediaStatus>,
    pub(crate) kept: Option<Result<std::ffi::OsString, String>>,
}

type Loaded = Result<Opened, String>;

/// An untitled project being made of the video just opened.
#[derive(Debug)]
enum Making {
    /// Waiting for its first stream to open: a camera's first lens's,
    /// once the probe has named the camera's lenses. A camera's first
    /// lens that failed to open ends the wait with no project.
    Opening(PathBuf),
    /// Its file's size and first MiB being read, and a camera's trailer
    /// ([`crate::source::make`]), then a stitched camera's default stitch
    /// profile ([`crate::profile::default_for`]).
    Fingerprint(Job<Result<(crate::source::Made, crate::profile::DefaultRead), String>>),
    /// Read, with what was read of its camera's default stitch profile
    /// (boxed: a stitch profile is large beside the other answers),
    /// waiting for a drag or a projection switch to end: the project
    /// starts with the view on screen, and then the default
    /// ([`crate::profile::opened`]).
    Ready(Media, Box<crate::profile::DefaultRead>),
}

/// "Stitch it"'s job (M3 plan 13.5): `crate::source::camera_of` of the
/// open project's file, and what the click saw, so that its answer is
/// taken only for the project and the media it was asked for, as they
/// were.
#[derive(Debug)]
struct Stitching {
    job: Job<CameraSource>,
    /// The project's [`Reframe`] generation at the click.
    generation: u64,
    media: MediaId,
    /// The media's source at the click.
    source: Source,
}

/// The open project, and what the viewer and the file work make of it.
#[derive(Debug, Default)]
pub struct Reframe {
    pub doc: Option<Doc>,
    /// Bumped by each project dropped, so a job's result for an older
    /// one is known.
    generation: u64,
    pub look: Look,
    /// Play loops between in and out (`Ctrl+L`).
    pub looping: bool,
    /// The values the viewer last took from the keys, to tell a change
    /// from them, and those it last had, to time a change's rest.
    applied: Option<ViewValues>,
    seen: Option<ViewValues>,
    /// A turn under way's view as it was the frame before, and the spins
    /// that keep its key's segments turning the way they went (section
    /// 6.4's sticky spin).
    follow: Option<(ViewAnim, Vec<(KeyId, i8)>)>,
    /// A drag of the picture ended this frame.
    pub released: bool,
    /// The span the player was given since its last open.
    span: Option<PlaySpan>,
    making: Option<Making>,
    /// The file Edit ▸ Treat as equirect asked a project of, though its
    /// metadata names another projection (M3 plan 18.2): the making goes
    /// on for it, where it stops for any other flat picture. Let go with
    /// the project, so that the same file opened again shows flat.
    treated: Option<PathBuf>,
    /// "Stitch it"'s job, one at a time.
    stitching: Option<Stitching>,
    loading: Option<(PathBuf, Job<Loaded>)>,
    saving: Option<Saving>,
    /// The project and its revision the source's notices were last set
    /// for ([`AppState::source_notices`]): `None` while there is no
    /// project, and after a file is forgotten.
    noticed: Option<(u64, u64)>,
    /// The kinds of the source's notices the user dismissed for the open
    /// file, kept while their notice is down so that one coming back
    /// comes back dismissed: cleared when the file is forgotten
    /// ([`Reframe::forget_dismissed`]).
    dismissed_for_file: HashSet<NoticeKind>,
    pub save_as: Option<SaveAs>,
    /// A step waiting on "Save changes?".
    pub confirm: Option<Pending>,
    /// The step to take once the save under way is done.
    after_save: Option<Pending>,
    /// A save that would replace a file, waiting on "Replace it?".
    pub replace: Option<PathBuf>,
    threads: Threads,
    pub strip: crate::timeline::Strip,
    pub inspector: crate::inspector::Inspector,
    pub curves: crate::curves::Curves,
    pub overview: crate::overview::Overview,
    /// The Stitch pane's own state (M3 plan 13.3).
    pub stitch: crate::stitch::StitchPane,
    /// The Profile line's jobs and what they left (M3 plan 13.3, 17): not
    /// the pane's, so that the session's current profile outlives a
    /// project let go.
    pub profiles: crate::profile::Profiles,
    /// The shown media's caps and their PNGs' job (M3 plan 18.3, D76):
    /// here, not in the doc, so that the job outlives a project let go
    /// for the join at exit.
    pub cap_loads: crate::caps::CapLoads,
    /// The Inspector's Caps section's PNG paths and their reading, here
    /// for the same reason.
    pub cap_entries: crate::cap_controls::CapEntries,
    /// The viewer shows a 360 output as it exports, the whole sphere
    /// turned to its front (amendment 2 item 37).
    pub equirect_preview: bool,
    /// A drag of the equirect preview: the front and the pointer where
    /// it started.
    pub front_drag: Option<(Orientation, egui::Pos2)>,
    /// The window may close: nothing is unsaved, or the user said so.
    pub may_close: bool,
    /// The window is to close, now that it may.
    pub quit: bool,
}

impl Reframe {
    /// The project's generation, bumped by each project dropped: a job's
    /// answer for an older one is known by it.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// A load, a save or an untitled project's making is under way.
    pub fn pending(&self) -> bool {
        self.making.is_some() || self.loading.is_some() || self.saving.is_some()
    }

    /// A Profile-line job runs: a listing, a save or a mark of stitch
    /// profiles (M3 plan 13.5). Apart from [`Reframe::pending`], which
    /// says the camera's file is still opening or the project's file is
    /// at work.
    pub fn profile_pending(&self) -> bool {
        self.profiles.pending()
    }

    pub fn saving(&self) -> bool {
        self.saving.is_some()
    }

    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    /// The 360 output's front, while the viewer previews it.
    pub fn preview_front(&self) -> Option<Orientation> {
        match self.doc.as_ref()?.output() {
            Output::Equirect { orientation, .. } if self.equirect_preview => Some(orientation),
            _ => None,
        }
    }

    /// The flat output's size: the viewer frames it and shows the keyed
    /// view. A 360 output's viewer looks around freely, as M1's did.
    pub fn flat_output(&self) -> Option<(u32, u32)> {
        let doc = self.doc.as_ref()?;
        let out = doc.project.the_sequence().output;
        matches!(out, Output::Flat { .. }).then(|| out.size())
    }

    /// The jobs' threads still running, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<JoinHandle<()>> {
        self.keep_jobs();
        if let Some(s) = self.saving.take() {
            self.threads.keep(s.job);
        }
        self.threads.take()
    }

    /// A job given up before it ended, its thread kept for the join at
    /// exit.
    pub(crate) fn keep_thread<T>(&mut self, job: Job<T>) {
        self.threads.keep(job);
    }

    /// The project let go of, unsaved changes and all, and any being
    /// made or loaded. A save under way goes on, for an older project.
    pub(crate) fn let_go(&mut self) {
        self.doc = None;
        self.treated = None;
        self.generation += 1;
        self.look = Look::Keyed;
        self.applied = None;
        self.seen = None;
        self.follow = None;
        self.keep_jobs();
        self.save_as = None;
        self.replace = None;
        self.after_save = None;
        self.strip = crate::timeline::Strip::default();
        self.inspector = crate::inspector::Inspector::default();
        self.curves = crate::curves::Curves::default();
        self.overview = crate::overview::Overview::default();
        self.stitch = crate::stitch::StitchPane::default();
    }

    /// An untitled project made again of the file at `path`, as an open
    /// makes one, once its lenses have opened in place of its one stream:
    /// a camera's pair, which the making job stitches or answers with why
    /// not (M3 plan 13.1 and 11.5).
    pub(crate) fn make_again(&mut self, path: PathBuf) {
        self.making = Some(Making::Opening(path));
    }

    /// Whether a project's making waits for its first stream to open
    /// ([`Making::Opening`]): the proxy's switch waits until it doesn't,
    /// so that the making reads the master's info (M3 plan 15).
    pub(crate) fn making_opening(&self) -> bool {
        matches!(self.making, Some(Making::Opening(_)))
    }

    fn keep_jobs(&mut self) {
        if let Some(Making::Fingerprint(job)) = self.making.take() {
            self.threads.keep(job);
        }
        if let Some(s) = self.stitching.take() {
            self.threads.keep(s.job);
        }
        if let Some((_, job)) = self.loading.take() {
            self.threads.keep(job);
        }
        crate::fine_tune::let_jobs_go(&mut self.stitch, &mut self.threads);
        self.profiles.let_jobs_go(&mut self.threads);
        self.cap_loads.let_go(&mut self.threads);
        self.cap_entries.let_go(&mut self.threads);
        crate::exposure::let_jobs_go(&mut self.stitch, &mut self.threads);
    }

    /// The player was opened afresh, which drops its span.
    pub(crate) fn span_reset(&mut self) {
        self.span = None;
    }

    /// The span the player was last given since its last open, for the
    /// tests: neither the player's snapshot nor a hook of its gives it
    /// back.
    #[doc(hidden)]
    pub fn span(&self) -> Option<PlaySpan> {
        self.span
    }

    /// The open file forgotten, with its notices: the source's notices
    /// the user dismissed for it are shown again for the next file, and
    /// the source's notices are set again on the next pass.
    pub(crate) fn forget_dismissed(&mut self) {
        self.dismissed_for_file.clear();
        self.noticed = None;
    }
}

/// Whether `path` is a project file, by its extension.
pub fn is_project_file(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case(file::EXTENSION))
}

/// Open the project file at `path`, on a worker: its lock first, so an
/// agent's call under way ends before the file is read, then the project
/// and the history beside it.
fn open_file(path: &Path) -> Loaded {
    let (folder, name) = ProjectFolder::of_file(path).map_err(|e| e.to_string())?;
    let lock = match folder.lock(&name, By::Gui, AGENT_WAIT) {
        Ok(lock) => Some(lock),
        Err(e) if cant_write(&e) => None,
        Err(e) => return Err(locked(path, e)),
    };
    let loaded = folder.load(&name).map_err(|e| e.to_string())?;
    // A sequence of clips plays through the sequence player (M5.5).
    let status = file::media_status(&loaded.project);
    // The copy a crash left beside it, judged against the file as it is
    // now (D129), and its media's status should it be recovered.
    let history = match &loaded.history {
        Kept::Kept(h) => Some(h),
        _ => None,
    };
    let found = autosave::judge(
        folder.read_autosave(&name),
        &loaded.identity,
        &loaded.project,
        history,
    );
    let autosave_status = match &found {
        Found::Newer(a) => file::media_status(&a.project),
        _ => Vec::new(),
    };
    // One that isn't the project's holds work no file holds: kept aside
    // under its time, where the project's next autosave doesn't reach it
    // (the M5.8 review's first finding). Without the lock the window
    // writes nothing beside the project, so it is left where it is.
    let stamp = match &found {
        Found::Other { saved_ms, .. } => Some(autosave::stamp(*saved_ms)),
        Found::Unreadable(_) => Some(autosave::stamp(autosave::now_ms())),
        _ => None,
    };
    let kept = match (stamp, &lock) {
        (Some(stamp), Some(lock)) => Some(
            folder
                .keep_autosave(&name, &stamp, lock)
                .map_err(|e| e.to_string()),
        ),
        _ => None,
    };
    Ok(Opened {
        project: loaded.project,
        history: loaded.history,
        identity: Some(loaded.identity),
        lock,
        status,
        autosave: found,
        autosave_status,
        kept,
    })
}

/// Save `project` and `history` as `path`, on a worker, under `held` if
/// the window holds that file's lock already, else under the lock taken
/// here; with `expect`, only over the file it was. A file there is
/// replaced only when `replace` says so.
fn save_file(
    path: &Path,
    project: &Project,
    history: &History,
    held: Option<Arc<ProjectLock>>,
    expect: Option<Identity>,
    replace: bool,
) -> Saved {
    let (folder, name) = match ProjectFolder::of_file(path) {
        Ok(f) => f,
        Err(e) => return Saved::Failed(e.to_string()),
    };
    let lock = match held {
        Some(lock) => lock,
        None => match folder.lock(&name, By::Gui, AGENT_WAIT) {
            Ok(lock) => Arc::new(lock),
            Err(e) => return Saved::Failed(locked(path, e)),
        },
    };
    // Without replacing, nothing that turns up meanwhile is replaced
    // either: the new file goes in only where nothing is.
    let saved = if replace {
        folder.save(&name, project, history, expect.as_ref())
    } else {
        folder.create(&name, project, history)
    };
    match saved {
        Ok(saved) => Saved::Done {
            identity: saved.identity,
            lock,
            history_error: saved.history_error,
            flush_error: saved.flush_error,
        },
        Err(e @ FolderError::Changed { .. }) => Saved::Changed(e.to_string()),
        Err(FolderError::Exists { .. }) => Saved::Exists,
        Err(e) => Saved::Failed(e.to_string()),
    }
}

/// The warnings a save that went through still gives: its history not
/// saved, or its folder not flushed to disk once the file was in place,
/// which is a save all the same (the file is the new one, and the next
/// save expects it), with a crash before the disk catches up able to lose
/// it (the M3.9 review's R3).
fn saved_notices(history_error: Option<String>, flush_error: Option<String>) -> Vec<Notice> {
    let mut notices = Vec::new();
    if let Some(why) = flush_error {
        notices.push(
            Notice::new(
                NoticeKind::Project,
                Severity::Warning,
                "Saved, but the folder couldn't be flushed to disk",
            )
            .impact(format!(
                "{why}; the file is saved, but a crash before the disk catches up could lose it"
            )),
        );
    }
    if let Some(why) = history_error {
        notices.push(
            Notice::new(
                NoticeKind::History,
                Severity::Warning,
                "The project is saved, but its undo history isn't",
            )
            .impact(format!(
                "{why}; undo goes on until the project closes, and it opens with none"
            )),
        );
    }
    notices
}

/// The lock for the project at `path` refused, as the window says it.
fn locked(path: &Path, e: FolderError) -> String {
    let who = match e {
        FolderError::Locked { holder, .. } => match holder {
            Some(Holder { by: By::Gui, pid }) => {
                format!("is open in another Spherecut window (pid {pid})")
            }
            Some(Holder { by: By::Mcp, pid }) => {
                format!("is being written by an agent's call (pid {pid}); try again")
            }
            None => "is being written by another program".to_owned(),
        },
        e => return e.to_string(),
    };
    format!("{} {who}", path.display())
}

/// The folder can't be written: no lock file can be made there.
fn cant_write(e: &FolderError) -> bool {
    matches!(
        e,
        FolderError::Io { source, .. }
            if matches!(
                source.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
            )
    )
}

/// The output frame of a `out`-sized output in a `size`-pixel viewer:
/// as large as [`FRAME_FILL`] of it allows, centred, on whole pixels.
pub fn frame_rect(size: (u32, u32), out: (u32, u32)) -> [f64; 4] {
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let (ow, oh) = (f64::from(out.0.max(1)), f64::from(out.1.max(1)));
    let scale = (FRAME_FILL * w / ow).min(FRAME_FILL * h / oh);
    let fw = (ow * scale).round().max(1.0);
    let fh = (oh * scale).round().max(1.0);
    [((w - fw) / 2.0).round(), ((h - fh) / 2.0).round(), fw, fh]
}

impl AppState {
    /// Open a video, which makes an untitled project of it, or a project
    /// file, asking first if the open project has unsaved changes. The
    /// path is made absolute and lexical first, as `Project::untitled`
    /// makes a media's, so that the two are the same path wherever they
    /// are compared; that reads the current folder's name and no file.
    pub fn open(&mut self, path: PathBuf) {
        let path = file::lexical(&std::path::absolute(&path).unwrap_or(path));
        self.unless_unsaved(Pending::Open(path));
    }

    /// File ▸ Close: the project and its video.
    pub fn close_project(&mut self) {
        self.unless_unsaved(Pending::Close);
    }

    /// The window was asked to close: whether it may now. With unsaved
    /// changes it asks, and closes once they are saved or let go.
    pub fn close_requested(&mut self) -> bool {
        if self.reframe.may_close || !self.reframe.doc.as_ref().is_some_and(Doc::dirty) {
            return true;
        }
        self.reframe.confirm = Some(Pending::Quit);
        false
    }

    pub(crate) fn unless_unsaved(&mut self, step: Pending) {
        if self.reframe.doc.as_ref().is_some_and(Doc::dirty) {
            self.reframe.confirm = Some(step);
        } else {
            self.take_step(step);
        }
    }

    /// "Save changes?" answered: save first, or not.
    pub fn answer_confirm(&mut self, save: bool) {
        let Some(step) = self.reframe.confirm.take() else {
            return;
        };
        if !save {
            self.take_step(step);
            return;
        }
        self.reframe.after_save = Some(step);
        self.save();
    }

    fn take_step(&mut self, step: Pending) {
        if let Pending::Open(path) = &step {
            crate::recent::remember(&mut self.settings.recent, path);
        }
        // The project let go of as the user chose, saved or not: the
        // window's own copy of it goes (D129).
        if matches!(
            step,
            Pending::Open(_) | Pending::Close | Pending::Recover(_)
        ) {
            crate::autosave::let_go(self);
        }
        match step {
            Pending::Open(path) if is_project_file(&path) => self.load_project(path),
            Pending::Open(path) => {
                self.drop_doc();
                self.open_media(path.clone(), vec![None]);
                // An Insta360 LRV opened alone makes no project (M3 plan
                // 15, D80): it shows flat, its halves side by side, and
                // its Lenses notice says so (`proxy::found_notice`),
                // offering its master when the master is verified.
                if !crate::proxy::lrv_by_name(&path) {
                    self.reframe.making = Some(Making::Opening(path));
                }
            }
            Pending::Close => {
                self.drop_doc();
                self.close_media();
            }
            Pending::Quit => {
                self.reframe.may_close = true;
                self.reframe.quit = true;
            }
            Pending::Recover(which) => {
                self.drop_doc();
                self.close_media();
                crate::recover::recover_copy(self, which);
            }
        }
    }

    /// The project let go of, unsaved changes and all.
    fn drop_doc(&mut self) {
        self.reframe.let_go();
        // An offer of a copy not answered goes with the file it was of,
        // the copy left as it is.
        self.recover.forget_offer();
        // A source shown goes with its project, the view the project had
        // not given back to the next (the M5.6 review's sixth finding).
        crate::source_view::close(self);
        self.notices.retain(|k| {
            !matches!(
                k,
                NoticeKind::Project
                    | NoticeKind::History
                    | NoticeKind::MediaOffline
                    | NoticeKind::MediaChanged
                    | NoticeKind::CapPatch
                    | NoticeKind::Autosave
                    | NoticeKind::AutosaveLeft
                    | NoticeKind::Relink
            )
        });
    }

    fn set_doc(&mut self, doc: Doc) {
        let r = &mut self.reframe;
        r.doc = Some(doc);
        r.look = Look::Keyed;
        r.applied = None;
        r.seen = None;
    }

    /// The video closed: the player empty, the panes forgetting it.
    pub(crate) fn close_media(&mut self) {
        self.forget_file();
        self.info.close();
        self.view.reset();
        if let Some(p) = &self.player {
            p.close();
        }
        self.reframe.span_reset();
    }

    pub(crate) fn load_project(&mut self, path: PathBuf) {
        self.drop_doc();
        self.close_media();
        let p = path.clone();
        let job = Job::spawn("load project", move || open_file(&p));
        self.reframe.loading = Some((path, job));
    }

    /// File ▸ Save: to the project's file, or by Save as when it has none.
    pub fn save(&mut self) {
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        match doc.path.clone() {
            Some(path) => self.save_to(path, true),
            None => self.open_save_as(),
        }
    }

    /// File ▸ Save as: the window, in the project's folder (else the
    /// Files pane's, else the video's).
    pub fn open_save_as(&mut self) {
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        let dir = doc
            .path
            .as_deref()
            .and_then(Path::parent)
            .or_else(|| self.files.dir())
            .or_else(|| doc.media().and_then(|m| m.path.parent()))
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        let stem = doc
            .path
            .as_deref()
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| doc.project.the_sequence().name.clone());
        self.reframe.save_as = Some(SaveAs {
            dir,
            name: format!("{stem}.{}", file::EXTENSION),
        });
    }

    /// Save the project to `path`, on a worker; a file already there is
    /// replaced only when `replace` says so, else it is asked about.
    pub fn save_to(&mut self, path: PathBuf, replace: bool) {
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        if self.reframe.saving.is_some() {
            return;
        }
        let project = doc.project.clone();
        let history = doc.history.clone();
        let revision = project.revision();
        // Saved over the file it came from: under the lock it holds, and
        // only if that file is still what was loaded or last saved.
        let (held, expect) = if doc.path.as_ref() == Some(&path) {
            (doc.lock.clone(), doc.identity)
        } else {
            (None, None)
        };
        let p = path.clone();
        let job = Job::spawn("save project", move || {
            save_file(&p, &project, &history, held, expect, replace)
        });
        self.reframe.saving = Some(Saving {
            job,
            path,
            revision,
            generation: self.reframe.generation,
        });
    }

    /// The project's jobs polled and the player's span kept to its trim.
    /// Never waits.
    pub(crate) fn reframe_tick(&mut self) {
        self.poll_making();
        self.poll_loading();
        self.poll_stitching();
        let media = self.reframe.doc.as_ref().and_then(Doc::media).map(|m| m.id);
        for notice in self.reframe.profiles.poll(self.reframe.generation, media) {
            crate::profile::push_profile_notice(&mut self.notices, notice);
        }
        self.rig_tick();
        self.mistag_tick();
        crate::cap_controls::tick(self);
        crate::caps::tick(self);
        // The source's notices, set again when there is another project
        // or its revision has changed (an edit, an undo, a redo).
        let key = self
            .reframe
            .doc
            .as_ref()
            .map(|d| (self.reframe.generation, d.project.revision()));
        if key != self.reframe.noticed {
            self.reframe.noticed = key;
            self.source_notices();
            crate::profile::offer_undo(self);
        }
        self.poll_saving();
        self.sync_span();
    }

    /// The notices of the open project's source (M3 plan 13.5 and 11.4;
    /// amendment 9), set from its media and the probe's report of its
    /// file, each raised while it holds and taken down when it no longer
    /// does: "Stitch it" for an equirect media of a camera's file the
    /// table stitches; the table's geometry offered when it supersedes
    /// the stored one, else a note of a provisional geometry; the table's
    /// refusal of a camera's pair (5.3); and the Lenses notice, with why,
    /// while the lenses are what the project shows of its file. A notice
    /// the user dismissed stays dismissed while its file is open, through
    /// its lapsing and holding again. Each changes nothing: only an edit
    /// changes a project's source. Run when there is another project or
    /// its revision has changed, and when the probe answers; nothing with
    /// no project.
    pub(crate) fn source_notices(&mut self) {
        let Some(media) = self.reframe.doc.as_ref().and_then(Doc::media) else {
            return;
        };
        let report = self
            .probed
            .as_ref()
            .filter(|(p, _)| *p == media.path)
            .map(|(_, r)| r.clone());
        let lenses = report
            .as_deref()
            .map(crate::panes::lenses)
            .unwrap_or_default();
        let refusal = report
            .as_ref()
            .and_then(|r| r.camera_file.table_refusal.clone());
        let mut up = Vec::new();
        let why = match &media.source {
            Source::DualFisheye(d) => {
                match superseded_by_table(d) {
                    Some(s) => up.push(Notice::superseded(&s)),
                    None if d.geometry.status == Status::Provisional => {
                        up.push(Notice::geometry_provisional(&d.geometry.evidence));
                    }
                    None => {}
                }
                if let Some(words) = &refusal {
                    up.push(Notice::unstitchable(words));
                    Some(LENSES_UNSTITCHABLE)
                } else if !crate::app::same_streams(&d.tracks.map(|t| t as usize), &lenses) {
                    // In either order: the pair opens in the source's.
                    Some(LENSES_OTHER_TRACKS)
                } else {
                    None
                }
            }
            Source::Equirect {} => {
                let stitches = report.as_ref().is_some_and(|r| r.camera_file.stitch_it());
                if stitches {
                    up.push(Notice::stitch_it());
                }
                Some(LENSES_EQUIRECT)
            }
            Source::EacPair(_) => Some(LENSES_EAC_PAIR),
        };
        let mut kinds = vec![
            NoticeKind::StitchIt,
            NoticeKind::GeometrySuperseded,
            NoticeKind::GeometryProvisional,
            NoticeKind::Unstitchable,
        ];
        // The Lenses notice is the source's only for these reasons: a
        // rig's refusal raises it too (`rig_tick`), and keeps it.
        let ours = |l: &Notice| {
            [
                LENSES_EQUIRECT,
                LENSES_EAC_PAIR,
                LENSES_OTHER_TRACKS,
                LENSES_UNSTITCHABLE,
            ]
            .contains(&l.impact.as_str())
        };
        match why {
            Some(why) if lenses.len() >= 2 => {
                up.push(Notice::lenses(lenses.len(), why));
                kinds.push(NoticeKind::Lenses);
            }
            _ if self.notices.get(&NoticeKind::Lenses).is_some_and(ours) => {
                kinds.push(NoticeKind::Lenses);
            }
            _ => {}
        }
        for kind in kinds {
            match up.iter().position(|u| u.kind == kind) {
                Some(i) => {
                    let mut notice = up.swap_remove(i);
                    notice.dismissed |= self.reframe.dismissed_for_file.contains(&kind);
                    self.notices.push(notice);
                }
                None => {
                    if let Some(old) = self.notices.get(&kind) {
                        if old.dismissed {
                            self.reframe.dismissed_for_file.insert(kind.clone());
                        }
                        self.notices.retain(|k| *k != kind);
                    }
                }
            }
        }
    }

    /// A notice's button clicked (M3 plan 13.5): the edit the Edit menu
    /// or a pane makes, and nothing else.
    /// "Play the LRV" and "Open the master" make no edit (M3 plan 15):
    /// the one turns the proxies setting on, the other opens an LRV's
    /// master as File ▸ Open does.
    pub(crate) fn notice_action(&mut self, action: NoticeAction) {
        match action {
            NoticeAction::StitchIt => self.stitch_it(),
            NoticeAction::TreatAsEquirect => self.treat_as_equirect(),
            NoticeAction::UseTableGeometry => self.use_table_geometry(),
            NoticeAction::UndoProfile => {
                // A look under way kept as key edits is then the step on
                // top, and the default's is left as it is, its notice up
                // and its button taken away as the revision moves on
                // (`crate::profile::offer_undo`).
                self.end_look();
                let generation = self.reframe.generation;
                let step = self.reframe.profiles.default_step().cloned();
                if let (Some((asked, label)), Some(doc)) = (step, &mut self.reframe.doc)
                    && asked == generation
                    && crate::profile::undo_default(doc, &label)
                {
                    self.notices.retain(|k| *k != NoticeKind::Profile);
                }
            }
            NoticeAction::PlayProxy => {
                self.settings.proxies = crate::settings::Proxies::WhenPresent;
                self.apply_settings();
            }
            NoticeAction::OpenMaster => {
                if let Some((_, crate::proxy::Found::Lone { master, .. })) = &self.proxy_found {
                    let master = master.clone();
                    self.open(master);
                }
            }
            NoticeAction::Recover => crate::recover::open_window(self),
            NoticeAction::OpenKept => crate::recover::ask_kept(self),
            NoticeAction::Relink(media) => crate::relink::open_window(self, media),
        }
    }

    /// "Stitch it" (M3 plan 13.5): the camera's source read again of the
    /// open project's file, on a job, for an equirect media whose file
    /// the probe has answered for; one at a time. Its answer is taken on
    /// a later pass of the project's jobs.
    pub(crate) fn stitch_it(&mut self) {
        if self.reframe.stitching.is_some() {
            return;
        }
        let Some(media) = self.reframe.doc.as_ref().and_then(Doc::media) else {
            return;
        };
        if media.source != (Source::Equirect {}) {
            return;
        }
        let Some((path, report)) = self.probed.as_ref().filter(|(p, _)| *p == media.path) else {
            return;
        };
        let (path, report) = (path.clone(), report.clone());
        let job = Job::spawn("stitch it", move || {
            crate::source::camera_of(&path, &report)
        });
        self.reframe.stitching = Some(Stitching {
            job,
            generation: self.reframe.generation,
            media: media.id,
            source: media.source.clone(),
        });
    }

    /// "Stitch it"'s answer, taken only while the project and its media
    /// are the ones the click saw: the camera's source recorded as one
    /// step under [`STITCH_IT`], a refusal of `validate`'s being the
    /// edit's own warning; or, for a camera's file that isn't stitched,
    /// its notice, which says why, and nothing changed, the offer still
    /// up.
    fn poll_stitching(&mut self) {
        let Some(s) = self.reframe.stitching.take() else {
            return;
        };
        let camera = match s.job.poll() {
            Poll::Pending => {
                self.reframe.stitching = Some(s);
                return;
            }
            Poll::Done(camera) => camera,
            Poll::Lost => {
                tracing::error!("Stitch it ended without an answer");
                return;
            }
        };
        let still = s.generation == self.reframe.generation
            && self
                .reframe
                .doc
                .as_ref()
                .and_then(Doc::media)
                .is_some_and(|m| m.id == s.media && m.source == s.source);
        if !still {
            return;
        }
        match camera {
            CameraSource::Stitched(d) => {
                self.edit(STITCH_IT, &crate::source::stitch_it(s.media, *d));
            }
            CameraSource::NoCalibration => self.notices.push(Notice::no_calibration(None)),
            CameraSource::Refused(words) => {
                self.notices.push(Notice::no_calibration(Some(&words)));
            }
            CameraSource::Unstitchable(words) => self.notices.push(Notice::unstitchable(&words)),
            CameraSource::NotACamera => {}
        }
    }

    /// The built-in table's geometry taken (M3 plan 11.4): one step under
    /// `crate::source::table_geometry_edit`'s label; nothing when the
    /// table no longer supersedes the stored geometry.
    pub(crate) fn use_table_geometry(&mut self) {
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        let (Some(media), Some(d)) = (doc.media(), doc.camera()) else {
            return;
        };
        if let Some((label, edits)) = crate::source::table_geometry_edit(media.id, d) {
            self.edit(label, &edits);
        }
    }

    /// Whether an open stream's metadata names a projection other than
    /// equirect.
    pub(crate) fn tagged_otherwise(&self) -> bool {
        self.streams.iter().flatten().any(|i| {
            !matches!(
                i.mapping.projection,
                None | Some(Projection::Equirect { .. })
            )
        })
    }

    /// Whether the open file is one picture shown flat for its metadata
    /// alone, which Edit ▸ Treat as equirect makes a project of (M3 plan
    /// 18.2): one stream, tagged with another projection, with no project
    /// and none on its way. An LRV opened alone is none: its picture is a
    /// camera's two lenses.
    pub fn mistagged(&self) -> bool {
        self.reframe.doc.is_none()
            && !self.reframe.pending()
            && self.columns() == 1
            && self.snapshot.state != PlayState::Failed
            && self
                .player_file()
                .is_some_and(|p| !crate::proxy::lrv_by_name(p))
            && self.tagged_otherwise()
    }

    /// Whether the open project holds its file's one picture as equirect,
    /// whatever the file's metadata says: the project's source decides,
    /// as it does for an export and for agents (M3 plan 18.2).
    pub(crate) fn treated_as_equirect(&self) -> bool {
        self.columns() == 1
            && self
                .reframe
                .doc
                .as_ref()
                .and_then(Doc::media)
                .is_some_and(|m| {
                    m.source == (Source::Equirect {})
                        && self.player_file() == Some(m.path.as_path())
                })
    }

    /// The NotEquirect notice kept to what the window shows: with the
    /// button that treats the file as equirect, and the words for it,
    /// while it is flat for its tag alone, and with what the project does
    /// with it once it is treated so.
    fn mistag_tick(&mut self) {
        let Some(up) = self.notices.get(&NoticeKind::NotEquirect) else {
            return;
        };
        let Some(p) = self.streams.iter().flatten().find_map(|i| {
            let p = i.mapping.projection.as_ref()?;
            (!matches!(p, Projection::Equirect { .. })).then_some(p)
        }) else {
            return;
        };
        let due = if self.treated_as_equirect() {
            crate::panes::treated_notice(p)
        } else if self.mistagged() {
            crate::panes::mistagged_notice(p)
        } else {
            crate::panes::flat_notice(p)
        };
        if (&up.what, &up.impact, up.action) != (&due.what, &due.impact, due.action) {
            self.notices.push(due);
        }
    }

    /// Edit ▸ Treat as equirect (M3 plan 18.2): the open project's media
    /// made one picture, one step under [`TREAT_AS_EQUIRECT`], for a media
    /// whose source isn't already; "Stitch it" is then the way back. For a
    /// file shown flat for its metadata alone ([`AppState::mistagged`]),
    /// which has no project, an untitled project of it as an equirect:
    /// opening the file again is the way back, and a saved project keeps
    /// it.
    pub fn treat_as_equirect(&mut self) {
        if self.mistagged() {
            if let Some(path) = self.player_file().map(Path::to_path_buf) {
                self.reframe.treated = Some(path.clone());
                self.reframe.making = Some(Making::Opening(path));
            }
            return;
        }
        let Some(media) = self.reframe.doc.as_ref().and_then(Doc::media) else {
            return;
        };
        if media.source == (Source::Equirect {}) {
            return;
        }
        let edits = crate::source::treat_as_equirect(media.id);
        self.edit(TREAT_AS_EQUIRECT, &edits);
    }

    /// The project's rig built or built again from its camera source, at
    /// the sides of the pair's two streams by track once both have opened
    /// (M3 plan 13.2). A refusal raises the Rig notice, in the builder's
    /// words, and the Lenses notice, once; both go when a rig is next
    /// built, or with the file.
    fn rig_tick(&mut self) {
        let sides = self.pair_sides();
        let default_tune = self.controls.default_tune;
        let Some(doc) = &mut self.reframe.doc else {
            return;
        };
        match doc.sync_rig(sides, default_tune) {
            Ok(()) => {
                if doc.rig.is_some() && self.notices.get(&NoticeKind::Rig).is_some() {
                    self.notices
                        .retain(|k| !matches!(k, NoticeKind::Rig | NoticeKind::Lenses));
                }
            }
            Err(e) => {
                self.notices.push(Notice::rig(&e.to_string()));
                self.notices
                    .push(Notice::lenses(2, crate::notices::LENSES_RIG));
            }
        }
    }

    /// The sides of the project's camera pair, by track, from the opened
    /// streams' infos, once both are in. Under a proxy, each member's
    /// columns' width (`proxy::sides`), the LRV's side.
    fn pair_sides(&self) -> Option<[u32; 2]> {
        let d = self.reframe.doc.as_ref()?.camera()?;
        if self.proxy_open() {
            return crate::proxy::sides(self);
        }
        let side = |track: u32| {
            self.streams
                .iter()
                .flatten()
                .find(|i| i.index == track as usize)
                .map(|i| i.size.0)
        };
        Some([side(d.tracks[0])?, side(d.tracks[1])?])
    }

    fn poll_making(&mut self) {
        match self.reframe.making.take() {
            None => {}
            Some(Making::Opening(path)) => {
                if self.snapshot.path.as_ref() != Some(&path) {
                    self.reframe.making = Some(Making::Opening(path));
                    return;
                }
                if self.snapshot.state == PlayState::Failed {
                    return;
                }
                let report = self
                    .probed
                    .as_ref()
                    .filter(|(p, _)| *p == path)
                    .map(|(_, r)| r.clone());
                let info = match report.as_ref().and_then(|r| r.camera_file.lenses.as_ref()) {
                    // A camera's pair: its first lens's stream, as the
                    // reopen of its lenses opened it, and never another
                    // stream left from the first open, whose index the
                    // media's video stream would take.
                    Some(lenses) => self
                        .streams
                        .iter()
                        .flatten()
                        .find(|i| i.index == lenses.tracks[0])
                        .cloned(),
                    None => {
                        // Pictures shown flat side by side, or a source in
                        // another projection, have no view to key,
                        // but for a file the user treats as equirect.
                        let flat =
                            self.tagged_otherwise() && self.reframe.treated.as_ref() != Some(&path);
                        if self.columns() > 1 || flat {
                            return;
                        }
                        self.stream0().cloned()
                    }
                };
                let Some(info) = info else {
                    // A camera's first lens that failed to open ends the
                    // making with no project, since the media would be
                    // that lens's; the failed open's and the lock's
                    // notices already say why. Any other wait goes on.
                    let first = report
                        .as_ref()
                        .and_then(|r| r.camera_file.lenses.as_ref())
                        .map(|l| l.tracks[0]);
                    let failed = first.is_some_and(|t| {
                        self.snapshot
                            .streams
                            .iter()
                            .any(|s| s.asked == Some(t) && !s.opened && s.error.is_some())
                    });
                    if !failed {
                        self.reframe.making = Some(Making::Opening(path));
                    }
                    return;
                };
                // The root and the hold as they are now: the default
                // is read on the job's thread, never on this one.
                let root = self.profile_root.clone();
                let hold = self.controls.profile_hold.clone();
                let job = Job::spawn("untitled project", move || {
                    let made = crate::source::make(&path, &info, report.as_deref())?;
                    let read = crate::profile::default_for(&made, root.as_deref(), hold.as_deref());
                    Ok((made, read))
                });
                self.reframe.making = Some(Making::Fingerprint(job));
            }
            Some(Making::Fingerprint(job)) => match job.poll() {
                Poll::Pending => self.reframe.making = Some(Making::Fingerprint(job)),
                Poll::Done(Ok((made, read))) => self.made(made, read),
                Poll::Done(Err(why)) => self.no_project(why),
                Poll::Lost => tracing::error!("making the untitled project ended without one"),
            },
            Some(Making::Ready(media, read)) => {
                if self.drag.is_some() || self.view.animating() {
                    self.reframe.making = Some(Making::Ready(media, read));
                    return;
                }
                match Doc::untitled(media, self.initial_view()) {
                    Ok(doc) => {
                        self.set_doc(doc);
                        crate::profile::opened(self, *read);
                        crate::exposure::opened(self);
                    }
                    Err(p) => self.no_project(p.to_string()),
                }
            }
        }
    }

    /// The making job's answer: a stitched camera's media, with `read`,
    /// what was read of its camera's default stitch profile, and any other
    /// file's go on to be the untitled project; a camera's file that isn't
    /// stitched makes none, as no view of lenses does (D54), and says why,
    /// with the Lenses notice beside it.
    fn made(&mut self, made: crate::source::Made, read: crate::profile::DefaultRead) {
        use crate::notices as n;
        use crate::source::CameraSource as C;
        let (why, lenses) = match &made.camera {
            C::Stitched(_) | C::NotACamera => {
                self.reframe.making = Some(Making::Ready(made.media, Box::new(read)));
                return;
            }
            C::NoCalibration => (Notice::no_calibration(None), n::LENSES_NO_CALIBRATION),
            C::Refused(words) => (
                Notice::no_calibration(Some(words)),
                n::LENSES_NO_CALIBRATION,
            ),
            C::Unstitchable(words) => (Notice::unstitchable(words), n::LENSES_UNSTITCHABLE),
        };
        self.notices.push(why);
        self.notices.push(Notice::lenses(2, lenses));
    }

    fn no_project(&mut self, why: String) {
        self.notices.push(
            Notice::new(
                NoticeKind::Project,
                Severity::Warning,
                "This video can't be reframed",
            )
            .impact(format!("{why}; it plays, but makes no project")),
        );
    }

    /// The view on screen, as an untitled project's one key on each
    /// track: the projection nearest a morph's.
    fn initial_view(&self) -> InitialView {
        let lens = self.view.lens;
        InitialView {
            orientation: Orientation::new(self.view.q).unwrap_or(Orientation::IDENTITY),
            fov_deg: lens.hfov.to_degrees().clamp(MIN_HFOV_DEG, MAX_FOV_DEG),
            projection: if lens.morph > 0.5 { lens.to } else { lens.from },
        }
    }

    fn poll_loading(&mut self) {
        let Some((path, job)) = self.reframe.loading.take() else {
            return;
        };
        let opened = match job.poll() {
            Poll::Pending => {
                self.reframe.loading = Some((path, job));
                return;
            }
            Poll::Done(Ok(loaded)) => loaded,
            Poll::Done(Err(why)) => {
                // A file whose q breaks a rule is refused in core's words,
                // "m⁻¹" and all, which egui's fonts can't draw.
                self.notices.push(
                    Notice::new(
                        NoticeKind::Project,
                        Severity::Error,
                        "This project can't be opened",
                    )
                    .impact(crate::stitch::drawable(&why)),
                );
                return;
            }
            Poll::Lost => {
                tracing::error!("loading {} ended without a result", path.display());
                return;
            }
        };
        // A copy a crash left that holds changes past the file is offered
        // first; the project opens once it is answered (D129).
        if let Some(opened) = crate::recover::found(self, &path, opened) {
            self.opened(Some(path), opened, None);
        }
    }

    /// A project opened: from its file at `path`, or a copy recovered
    /// (an untitled project's with no path). `base`, for a copy of a
    /// project with a file, is the revision that file holds, so that the
    /// recovered changes count as unsaved. Its history goes with it, its
    /// media open and its notices go up.
    pub(crate) fn opened(&mut self, path: Option<PathBuf>, opened: Opened, base: Option<u64>) {
        let Opened {
            project,
            history,
            identity,
            lock,
            status,
            ..
        } = opened;
        let titled = path.is_some();
        let mut doc = Doc::new(project, path.clone());
        doc.identity = identity;
        if let (Some(path), Some(base)) = (path, base) {
            doc.saved_to(path, base, identity, None);
        }
        if titled && lock.is_none() {
            self.notices.push(
                Notice::new(
                    NoticeKind::Project,
                    Severity::Warning,
                    "This project can't be saved in its folder",
                )
                .impact("the folder can't be written; the project opens, and edits are kept until it closes")
                .fix("File ▸ Save as… to a folder you can write"),
            );
        }
        doc.lock = lock.map(Arc::new);
        match history {
            Kept::Kept(h) => doc.history = h,
            Kept::Missing => {}
            Kept::Stale { revision } => self.notices.push(
                Notice::new(
                    NoticeKind::History,
                    Severity::Warning,
                    "The project's undo history was left behind",
                )
                .impact(format!(
                    "it was saved with revision {revision} and the file is at revision {}: \
                     something else saved the project since, so undo starts from here",
                    doc.project.revision()
                )),
            ),
            Kept::Unreadable(why) => self.notices.push(
                Notice::new(
                    NoticeKind::History,
                    Severity::Warning,
                    "The project's undo history can't be read",
                )
                .impact(format!("{why}; undo starts from here")),
            ),
        }
        // A sequence of clips opens in the sequence's player, on the next
        // pass (`crate::sequence::tick`), not the one clip's file here.
        let one = !crate::sequence::wants(&doc.project);
        let media = doc.media().cloned().filter(|_| one);
        // A sequence's media, each checked as the one clip's is (review
        // finding 12): those changed since they were added.
        let changed: Vec<(String, String)> = if one {
            Vec::new()
        } else {
            doc.project
                .media()
                .iter()
                .zip(&status)
                .filter_map(|(m, st)| match st {
                    MediaStatus::Changed(why) => {
                        Some((crate::proxy::file_name(&m.path), why.clone()))
                    }
                    _ => None,
                })
                .collect()
        };
        let status = media
            .as_ref()
            .and_then(|m| doc.project.media().iter().position(|x| x.id == m.id))
            .and_then(|i| status.get(i).cloned());
        self.set_doc(doc);
        crate::exposure::loaded(self);
        if let Some(notice) = sequence_changed(&changed) {
            self.notices.push(notice);
        }
        let Some(m) = media else {
            return;
        };
        if status == Some(MediaStatus::Missing) {
            self.notices.push(crate::relink::missing_notice(&m));
            return;
        }
        match &m.source {
            // Both lenses at once, locked, in the source's order.
            Source::DualFisheye(d) => {
                self.open_pair(m.path.clone(), d.tracks.map(|t| t as usize));
            }
            _ => self.open_media(m.path.clone(), vec![Some(m.video.stream as usize)]),
        }
        if let Some(MediaStatus::Changed(why)) = status {
            self.notices.push(
                Notice::new(
                    NoticeKind::MediaChanged,
                    Severity::Warning,
                    "The project's video has changed since it was added",
                )
                .impact(format!("{why}; the keys and trims may not fit it")),
            );
        }
    }

    fn poll_saving(&mut self) {
        let Some(s) = self.reframe.saving.take() else {
            return;
        };
        let failed = |why: String| {
            Notice::new(
                NoticeKind::Project,
                Severity::Error,
                "The project can't be saved",
            )
            .impact(why)
        };
        match s.job.poll() {
            Poll::Pending => self.reframe.saving = Some(s),
            Poll::Done(Saved::Done {
                identity,
                lock,
                history_error,
                flush_error,
            }) => {
                let ours = s.generation == self.reframe.generation;
                if ours && let Some(doc) = &mut self.reframe.doc {
                    crate::recent::remember(&mut self.settings.recent, &s.path);
                    let was = doc.path.clone();
                    doc.saved_to(
                        s.path.clone(),
                        s.revision,
                        Some(identity),
                        Some(lock.clone()),
                    );
                    crate::autosave::saved(self, was.as_deref(), &s.path, lock);
                }
                self.notices
                    .retain(|k| !matches!(k, NoticeKind::Project | NoticeKind::History));
                for notice in saved_notices(history_error, flush_error) {
                    self.notices.push(notice);
                }
                if let Some(step) = self.reframe.after_save.take() {
                    // A step asked for while this save ran waits on the
                    // changes made since it began being saved too.
                    if ours && self.reframe.doc.as_ref().is_some_and(Doc::dirty) {
                        self.reframe.after_save = Some(step);
                        self.save();
                    } else {
                        self.take_step(step);
                    }
                }
            }
            Poll::Done(Saved::Exists) => self.reframe.replace = Some(s.path),
            Poll::Done(Saved::Changed(why)) => {
                self.reframe.after_save = None;
                self.notices.push(
                    failed(why)
                        .fix("File ▸ Save as… keeps your changes in another file; reopen this one to see what changed"),
                );
            }
            Poll::Done(Saved::Failed(why)) => {
                self.reframe.after_save = None;
                self.notices.push(failed(why));
            }
            Poll::Lost => {
                self.reframe.after_save = None;
                self.notices
                    .push(failed("the save ended without a result".into()));
            }
        }
    }

    /// The player plays the trim, or the whole video without a project.
    /// A locked pair's trim ends no later than the pair does, at the
    /// earlier of its lenses' ends (M3 plan amendment 6): the project took
    /// its clip from stream 0, and a lens a frame short ends the pair a
    /// frame sooner. Each lens's end is its stream's duration, the clip
    /// time its last frame's interval ends at.
    fn sync_span(&mut self) {
        let locked = self
            .snapshot
            .lock
            .is_some_and(|l| l.status == spherecut_playback::LockStatus::Locked);
        let lens_end = |k: usize| self.streams.get(k)?.as_ref()?.duration;
        let pair_end = match (lens_end(0), lens_end(1)) {
            (Some(a), Some(b)) if locked => Some(a.min(b)),
            _ => None,
        };
        let want = self.reframe.doc.as_ref().map(|d| {
            let r = d.clip().source;
            let end = match pair_end {
                Some(e) if r.start < e && e < r.end => e,
                _ => r.end,
            };
            PlaySpan {
                start: r.start,
                end,
                looping: self.reframe.looping,
            }
        });
        if want != self.reframe.span
            && let Some(p) = &self.player
        {
            p.set_span(want);
            self.reframe.span = want;
        }
    }

    /// The source time of the frame on screen: what the keyed view and
    /// the keys' edits are at. Under a proxy, on the master's grid
    /// (`proxy::frame_time`).
    pub fn frame_time(&self) -> Time {
        if let Some(t) = self.sequence_frame_time() {
            return t;
        }
        if let Some(t) = crate::proxy::frame_time(self) {
            return t;
        }
        self.presented
            .as_ref()
            .and_then(|p| p.frames.first())
            .map(|f| f.frame.time)
            .or_else(|| {
                self.snapshot
                    .shown
                    .first()
                    .copied()
                    .flatten()
                    .map(|f| f.time)
            })
            .unwrap_or(self.snapshot.clock)
    }

    /// The end of the frame on screen, where `O` puts out. Under a proxy,
    /// the master frame's end (`proxy::frame_end`).
    pub fn frame_end(&self) -> Time {
        if let Some(t) = crate::proxy::frame_end(self) {
            return t;
        }
        let t = self.frame_time();
        let d = self
            .snapshot
            .shown
            .first()
            .copied()
            .flatten()
            .and_then(|f| f.duration)
            .or_else(|| self.reframe.doc.as_ref().map(|d| d.rate().frame_duration()))
            .unwrap_or(Time::ZERO);
        t.checked_add(d).unwrap_or(t)
    }

    /// The viewer's output frame, in a `size`-pixel viewer.
    pub fn framing(&self, size: (u32, u32)) -> Option<Framing> {
        let out = self.reframe.flat_output()?;
        Some(Framing {
            rect: frame_rect(size, out),
            dim: FRAME_DIM,
        })
    }

    /// A change of the view since the keys set it, timed: a drag, a
    /// scroll, a projection switch, `R`. While paused it becomes key
    /// edits once it ends; while playing it is a look-around. The raw
    /// view shows no view, so a change there is none of the project's:
    /// the keys set it again.
    pub(crate) fn watch_view(&mut self, now: Instant) {
        if self.on_picture(|s| s.watch_view_here(now)).is_none() {
            // No clip on screen (a gap in a sequence): a change of the
            // view keys nothing, a look-around until the next seek or play.
            self.reframe.released = false;
            let vals = ViewValues::of(self.view.q, &self.view.lens);
            if self
                .reframe
                .seen
                .is_some_and(|s| !s.changed(&vals).is_empty())
            {
                self.reframe.look = Look::Around;
            }
            self.reframe.seen = Some(vals);
        }
    }

    fn watch_view_here(&mut self, now: Instant) {
        let released = std::mem::take(&mut self.reframe.released);
        if self.reframe.flat_output().is_none() || self.raw_view() {
            return;
        }
        let vals = ViewValues::of(self.view.q, &self.view.lens);
        let moved = self
            .reframe
            .seen
            .is_some_and(|s| !s.changed(&vals).is_empty());
        let busy = self.drag.is_some() || self.view.animating();
        // A seam drag holds a change of the view under way uncommitted
        // until it ends (`AppState::view_held`): its step comes after
        // the drag's, never amid it. It isn't `busy`, which would make a
        // keyed view a change under way: the drag changes no view.
        let held = self.view_held() && !self.controls.seam_drag_unsettled;
        self.reframe.seen = Some(vals);
        match self.reframe.look {
            Look::Keyed => {
                let off = self
                    .reframe
                    .applied
                    .is_some_and(|a| !a.changed(&vals).is_empty());
                if off || busy {
                    self.reframe.follow = None;
                    self.reframe.look = if self.snapshot.want_play {
                        Look::Around
                    } else {
                        let at = self.frame_time();
                        self.follow_look(at, &vals);
                        Look::Editing { at, moved: now }
                    };
                }
            }
            Look::Editing { at, moved: last } => {
                if moved {
                    self.follow_look(at, &vals);
                }
                if busy || held || (moved && !released) {
                    self.reframe.look = Look::Editing { at, moved: now };
                } else if released || now.duration_since(last) >= SETTLE {
                    self.commit_look();
                }
            }
            Look::Around => {}
        }
    }

    /// The spins a turn under way to `vals` at `at` keeps: its key's
    /// segments turn the way they did the frame before.
    fn follow_look(&mut self, at: Time, vals: &ViewValues) {
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        let (previous, spins) = match self.reframe.follow.take() {
            Some(f) => f,
            None => (doc.clip().view.clone(), Vec::new()),
        };
        self.reframe.follow = doc.follow_look(at, vals, &previous, &spins);
    }

    /// The view the keys give at the frame on screen, while it is keyed:
    /// the keys of the clip on screen, in a sequence (`on_picture`).
    pub(crate) fn apply_keys(&mut self) {
        self.on_picture(Self::apply_keys_here);
    }

    fn apply_keys_here(&mut self) {
        if self.reframe.look != Look::Keyed || self.reframe.flat_output().is_none() {
            return;
        }
        let t = self.frame_time();
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        let v = doc.view_at(t);
        self.view.set_keyed(v.orientation, v.lens);
        let vals = ViewValues::of(self.view.q, &self.view.lens);
        self.reframe.applied = Some(vals);
        self.reframe.seen = Some(vals);
    }

    /// A change of the view under way kept now, as its settle would keep
    /// it (`commit_look`); nothing with none under way. A seam
    /// drag's press takes it ([`crate::fine_tune::seam_drag_start`]), so
    /// that a zoom waiting on [`SETTLE`] is its own step, before the
    /// drag's.
    pub(crate) fn settle_look(&mut self) {
        if matches!(self.reframe.look, Look::Editing { .. })
            && self.on_picture(Self::commit_look).is_none()
        {
            // No clip on screen to key: the change stays a look-around.
            self.reframe.look = Look::Around;
        }
    }

    /// The change under way into key edits, one undo step, when every
    /// lane it changed has a key to take it; else a look-around.
    fn commit_look(&mut self) {
        let Look::Editing { at, .. } = self.reframe.look else {
            return;
        };
        let vals = ViewValues::of(self.view.q, &self.view.lens);
        let spins = self.reframe.follow.take().map(|f| f.1).unwrap_or_default();
        let Some(edits) = self
            .reframe
            .doc
            .as_ref()
            .and_then(|d| d.view_edits(at, &vals, &spins))
        else {
            self.reframe.look = Look::Around;
            return;
        };
        self.reframe.look = if self.edit("Reframe", &edits) {
            self.reframe.applied = Some(vals);
            self.reframe.seen = Some(vals);
            Look::Keyed
        } else {
            Look::Around
        };
    }

    /// Play, a seek or a step: a change under way is kept as key edits
    /// if it can be, and the viewer goes back to the keyed view. A seam
    /// drag under way is let go, unkept.
    pub fn end_look(&mut self) {
        self.settle_look();
        // The keys set the view again from the next frame; what the look
        // left is not a change of it.
        self.reframe.look = Look::Keyed;
        self.reframe.applied = None;
        self.reframe.seen = None;
        self.reframe.follow = None;
        // A number or a curve being changed is let go, unkept: the
        // Inspector's and the Stitch pane's; and a seam drag.
        self.reframe.inspector.editing = None;
        self.reframe.stitch.editing = None;
        self.reframe.curves.cancel();
        crate::fine_tune::seam_drag_cancel(self);
        if let Some(doc) = &mut self.reframe.doc {
            doc.end_preview();
        }
    }

    /// A drag of the view let go with Escape: the view back at `q`, where
    /// the drag began, and the viewer showing what it did then, `was`.
    /// Nothing is kept of the drag.
    pub(crate) fn cancel_look(&mut self, q: glam::DQuat, was: Look) {
        self.view.q = q;
        self.reframe.follow = None;
        self.reframe.seen = Some(ViewValues::of(q, &self.view.lens));
        self.reframe.look = was;
    }

    /// The view turned to `q` at once (the sphere overview's click): as
    /// a change of the view (section 10.2), key edits on a key or a
    /// lane's only key, one step; else, or while playing, a look-around.
    pub fn look_at(&mut self, q: glam::DQuat) {
        if self.on_picture(|s| s.look_at_here(q)).is_none() {
            // No clip on screen: a look-around.
            self.view.cancel_morph();
            self.view.q = q;
            self.reframe.seen = Some(ViewValues::of(q, &self.view.lens));
            self.reframe.look = Look::Around;
        }
    }

    fn look_at_here(&mut self, q: glam::DQuat) {
        if self.reframe.flat_output().is_none() {
            return;
        }
        self.settle_look();
        self.view.cancel_morph();
        self.view.q = q;
        let vals = ViewValues::of(q, &self.view.lens);
        self.reframe.seen = Some(vals);
        if self.snapshot.want_play {
            self.reframe.look = Look::Around;
            return;
        }
        let t = self.frame_time();
        let edits = self
            .reframe
            .doc
            .as_ref()
            .and_then(|d| d.view_edits(t, &vals, &[]));
        self.reframe.look = match edits {
            Some(edits) if self.edit("Turn the view", &edits) => {
                self.reframe.applied = Some(vals);
                Look::Keyed
            }
            _ => Look::Around,
        };
    }

    /// `edits` as one undo step labelled `label`; a refusal is a notice.
    /// Whether it was made.
    pub fn edit(&mut self, label: &str, edits: &[Edit]) -> bool {
        self.edit_as(label, label, edits)
    }

    /// [`AppState::edit`], whose refusal's notice reads "<refused>: not
    /// done" in place of the step's label: a stitch profile's apply
    /// passes [`crate::profile::APPLY_PROFILE`], so that its warning names
    /// no profile (M3 plan 17). Whether it was made.
    pub(crate) fn edit_as(&mut self, label: &str, refused: &str, edits: &[Edit]) -> bool {
        let Some(doc) = &mut self.reframe.doc else {
            return false;
        };
        match doc.record(label, edits) {
            Ok(()) => true,
            Err(e) => {
                self.notices.push(
                    Notice::new(
                        NoticeKind::Edit,
                        Severity::Warning,
                        format!("{refused}: not done"),
                    )
                    .impact(crate::stitch::drawable(&e.problem.to_string())),
                );
                false
            }
        }
    }

    /// `Alt+K`: the view on screen keyed at the frame on screen, a key
    /// on each lane (amendment 2 items 20 and 36).
    pub fn key_view(&mut self) {
        if self.on_picture(Self::key_view_here).is_none() {
            self.notices.push(
                Notice::new(NoticeKind::Edit, Severity::Info, "Key the view: not done")
                    .impact("no clip is on screen to key"),
            );
        }
    }

    fn key_view_here(&mut self) {
        if self.reframe.flat_output().is_none() {
            return;
        }
        let t = self.frame_time();
        let vals = ViewValues::of(self.view.q, &self.view.lens);
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        match doc.key_view(t, &vals) {
            Ok(edits) => {
                if self.edit("Key the view", &edits) {
                    self.reframe.look = Look::Keyed;
                    self.reframe.applied = Some(vals);
                    self.reframe.seen = Some(vals);
                }
            }
            Err(p) => self.notices.push(
                Notice::new(
                    NoticeKind::Edit,
                    Severity::Warning,
                    "Key the view: not done",
                )
                .impact(p.to_string()),
            ),
        }
    }

    /// `I`: in at the frame on screen; in a sequence, the sequence's In
    /// (`timeline_pane::set_mark`), from the key and the Edit menu alike;
    /// in the source view, the source's (M5.6).
    pub fn set_in(&mut self) {
        if crate::source_view::showing(self) {
            crate::source_view::set_mark(self, false);
            return;
        }
        if self.sequence_mode() {
            crate::timeline_pane::set_mark(self, false);
            return;
        }
        let t = self.frame_time();
        if let Some(edits) = self.reframe.doc.as_ref().map(|d| d.set_in(d.snap(t))) {
            self.edit("Set in", &edits);
        }
    }

    /// `O`: out at the end of the frame on screen, so it is the last in.
    pub fn set_out(&mut self) {
        if crate::source_view::showing(self) {
            crate::source_view::set_mark(self, true);
            return;
        }
        if self.sequence_mode() {
            crate::timeline_pane::set_mark(self, true);
            return;
        }
        let end = self.frame_end();
        if let Some(edits) = self.reframe.doc.as_ref().map(|d| d.set_out(end)) {
            self.edit("Set out", &edits);
        }
    }

    /// `Alt+X`: the sequence's saved In and Out cleared, or the source
    /// view's marks; a clip's trim stays.
    pub fn clear_range(&mut self) {
        if crate::source_view::showing(self) {
            crate::source_view::clear_marks(self);
        } else if self.sequence_mode() {
            crate::timeline_pane::clear_range(self);
        }
    }

    /// `M`: a marker at the frame on screen, the sequence's in a
    /// sequence (M5.9), else the clip's; with the keys the strip's (the
    /// pointer over it, or its last press on it), the clip's in a
    /// sequence too, the strip's clip's at its frame (the M5.9 review's
    /// fifth finding).
    pub fn add_marker(&mut self) {
        if self.sequence_mode() && !crate::timeline::in_strip(self) {
            crate::timeline_pane::add_marker(self);
            return;
        }
        let t = self.frame_time();
        if let Some(edits) = self.reframe.doc.as_ref().map(|d| d.add_marker(t)) {
            self.edit("Add marker", &edits);
        }
    }

    /// `Delete`: the selected keys removed, but for a lane's last.
    pub fn remove_selected(&mut self) {
        let Some(doc) = &self.reframe.doc else {
            return;
        };
        if doc.selection.is_empty() {
            return;
        }
        let (edits, kept) = doc.remove_keys(&doc.selection);
        self.edit("Delete keys", &edits);
        if kept > 0 {
            self.notices.push(
                Notice::new(
                    NoticeKind::Edit,
                    Severity::Info,
                    "A lane keeps its last key",
                )
                .impact(format!("{kept} key(s) stayed: a lane can't be empty")),
            );
        }
    }

    /// `Alt+[` and `Alt+]`: to the key before or after the frame on screen.
    pub fn seek_key(&mut self, after: bool) {
        let t = self.frame_time();
        let to = self.reframe.doc.as_ref().and_then(|d| {
            if after {
                d.key_after(t)
            } else {
                d.key_before(t)
            }
        });
        if let Some(to) = to {
            self.seek(to, SeekMode::Exact);
        }
    }

    pub fn undo(&mut self) {
        self.end_look();
        crate::cap_controls::drop_looks(self);
        let Some(doc) = &mut self.reframe.doc else {
            return;
        };
        if let Err(e) = doc.undo() {
            tracing::error!(error = %e, "an undo was refused");
        }
    }

    pub fn redo(&mut self) {
        self.end_look();
        crate::cap_controls::drop_looks(self);
        let Some(doc) = &mut self.reframe.doc else {
            return;
        };
        if let Err(e) = doc.redo() {
            tracing::error!(error = %e, "a redo was refused");
        }
    }

    /// `Ctrl+L`: loop between in and out, or stop at out.
    pub fn toggle_loop(&mut self) {
        self.reframe.looping = !self.reframe.looping;
    }
}

/// The project's windows: "Save changes?", Save as, and "Replace it?".
pub fn windows(s: &mut AppState, ctx: &egui::Context) {
    crate::recover::windows(s, ctx);
    crate::relink::window(s, ctx);
    confirm_window(s, ctx);
    save_as_window(s, ctx);
    replace_window(s, ctx);
}

fn confirm_window(s: &mut AppState, ctx: &egui::Context) {
    let Some(step) = s.reframe.confirm.clone() else {
        return;
    };
    let name = s.reframe.doc.as_ref().map(Doc::name).unwrap_or_default();
    let mut answer = None;
    egui::Window::new("Save changes?")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(format!("{name} has changes that aren't saved."));
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    answer = Some(Some(true));
                }
                let lose = if step == Pending::Quit {
                    "Quit without saving"
                } else {
                    "Don't save"
                };
                if ui.button(lose).clicked() {
                    answer = Some(Some(false));
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(None);
                }
            });
        });
    match answer {
        Some(Some(save)) => s.answer_confirm(save),
        Some(None) => s.reframe.confirm = None,
        None => {}
    }
}

fn save_as_window(s: &mut AppState, ctx: &egui::Context) {
    let Some(mut save_as) = s.reframe.save_as.clone() else {
        return;
    };
    let mut done = None;
    egui::Window::new("Save as")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(format!("In {}", save_as.dir.display()));
            let field = ui.add(
                egui::TextEdit::singleline(&mut save_as.name)
                    .desired_width(320.0)
                    .hint_text("name.spherecut"),
            );
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                done = Some(true);
            }
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    done = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    done = Some(false);
                }
            });
        });
    match done {
        Some(true) => {
            let name = save_as.name.trim();
            if name.is_empty() || name.contains('/') {
                s.reframe.save_as = Some(save_as);
                return;
            }
            let mut path = save_as.dir.join(name);
            if !is_project_file(&path) {
                path.as_mut_os_string()
                    .push(format!(".{}", file::EXTENSION));
            }
            s.reframe.save_as = None;
            s.save_to(path, false);
        }
        Some(false) => {
            s.reframe.save_as = None;
            s.reframe.after_save = None;
        }
        None => s.reframe.save_as = Some(save_as),
    }
}

fn replace_window(s: &mut AppState, ctx: &egui::Context) {
    let Some(path) = s.reframe.replace.clone() else {
        return;
    };
    let mut answer = None;
    egui::Window::new("Replace it?")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(format!("{} is there already.", path.display()));
            ui.horizontal(|ui| {
                if ui.button("Replace").clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
    match answer {
        Some(true) => {
            s.reframe.replace = None;
            s.save_to(path, true);
        }
        Some(false) => {
            s.reframe.replace = None;
            s.reframe.after_save = None;
        }
        None => {}
    }
}

/// The Media changed notice of a sequence whose media `changed`, each
/// with its file's name and why, if any did.
pub(crate) fn sequence_changed(changed: &[(String, String)]) -> Option<Notice> {
    let (title, impact) = match changed {
        [] => return None,
        [(name, why)] => (
            format!("The project's video {name} has changed since it was added"),
            format!("{why}; the keys and trims of its clips may not fit it"),
        ),
        many => (
            format!(
                "{} of the project's videos have changed since they were added",
                many.len()
            ),
            format!(
                "{}; the keys and trims of their clips may not fit them",
                many.iter()
                    .map(|(name, why)| format!("{name}: {why}"))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        ),
    };
    Some(Notice::new(NoticeKind::MediaChanged, Severity::Warning, title).impact(impact))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::Chord;

    /// The badge says the key view's chord as the map has it, and none
    /// when it has none (the review's finding G).
    #[test]
    fn the_badge_says_the_chord_the_map_has() {
        let mut keys = Keymap::default();
        assert_eq!(not_keyed(&keys), "Not keyed: Alt+K to key");
        let alt_k = Chord::parse("Alt+K").unwrap();
        keys.remove(Action::KeyView, alt_k);
        assert_eq!(not_keyed(&keys), "Not keyed");
        keys.add(Action::KeyView, Chord::parse("Ctrl+J").unwrap())
            .unwrap();
        assert_eq!(not_keyed(&keys), "Not keyed: Ctrl+J to key");
    }

    #[test]
    fn the_frame_fills_nine_tenths_of_the_side_it_meets() {
        // 16:9 in a 16:9 viewer: 90 % each way, centred.
        assert_eq!(
            frame_rect((1600, 900), (1920, 1080)),
            [80.0, 45.0, 1440.0, 810.0]
        );
        // 9:16 in a 16:9 viewer: the height.
        let [x, y, w, h] = frame_rect((1600, 900), (1080, 1920));
        assert_eq!((y, h), (45.0, 810.0));
        assert_eq!(w, (810.0f64 * 9.0 / 16.0).round());
        assert_eq!(x, ((1600.0 - w) / 2.0).round());
    }

    /// R3: a save whose folder couldn't be flushed once the file was in
    /// place is a save with a warning, not a failure. Control: a save that
    /// flushed gives no such warning.
    #[test]
    fn a_save_whose_folder_wasnt_flushed_warns() {
        use spherecut_testkit::control::must_fail;
        let why = "Input/output error (os error 5)";
        let notices = saved_notices(None, Some(why.into()));
        let flush = |n: &Notice| {
            n.kind == NoticeKind::Project
                && n.severity == Severity::Warning
                && n.what == "Saved, but the folder couldn't be flushed to disk"
                && n.impact.starts_with(why)
        };
        assert_eq!(notices.len(), 1, "{notices:?}");
        assert!(flush(&notices[0]), "{notices:?}");
        // With the history's warning beside it, each of its own kind.
        let both = saved_notices(Some("no space".into()), Some(why.into()));
        assert!(
            flush(&both[0]) && both[1].kind == NoticeKind::History,
            "{both:?}"
        );
        must_fail(
            "a save that flushed warned of its folder",
            saved_notices(None, None).iter().any(flush),
        );
    }

    #[test]
    fn project_files_go_by_their_extension() {
        assert!(is_project_file(Path::new("/a/b.spherecut")));
        assert!(is_project_file(Path::new("B.SPHERECUT")));
        assert!(!is_project_file(Path::new("/a/b.mp4")));
        assert!(!is_project_file(Path::new("/a/spherecut")));
    }
}
