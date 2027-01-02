//! Relinking in the window (m5-plan 7, D129; M5.8): a media whose file
//! isn't where the project says, pointed at where it is now.
//!
//! The bin's Relink… (and the missing video's notice) opens a small
//! window, in the manner of Save as, with a path field. The file there
//! is probed on a job for what a relink compares, not by the bin's rules
//! for a file it adds ([`check`]), and checked to hold the media's video
//! ([`spherecut_core::project::relink`]); one that doesn't is refused in
//! the window in its words, and one whose contents differ from those the
//! media was added with is taken with a warning. The relink is one
//! `set_media_path` step.
//!
//! Once one media is relinked, the folder its file was found in is
//! searched, on a job, for the project's other offline media by file
//! name, size and first MiB (the fingerprint's head; a link there is
//! followed to its file), each found probed and checked the same way;
//! those that pass are offered in the window, to relink in one step.
//!
//! The one clip's player and the sequence's pick up a media's new path
//! whatever changed it (a relink, its undo or redo, an agent's edit the
//! window synced): the one player opens the one clip's file again when
//! its path changes, once a job has seen the file there (one that isn't
//! says so, as the project's open does, with Relink…), and the
//! sequence's players are given the new opens. A relink's warning stays
//! while the media it names point where it relinked them. Nothing here
//! waits on the UI thread.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use spherecut_core::project::file::{self, MediaStatus};
use spherecut_core::project::relink::relink;
use spherecut_core::project::{Edit, Media, MediaId, MediaVideo, Source};
use spherecut_media::backend::{MediaBackend, VideoRequest};
use spherecut_media::doctor::Severity;

use crate::app::AppState;
use crate::jobs::{Job, Poll, Threads};
use crate::notices::{Notice, NoticeKind};

/// The window's title.
pub const RELINK_WINDOW: &str = "Relink";
/// The window's path field's label.
pub const RELINK_PATH: &str = "The video's file now";
/// The bin's button, and the missing video's notice's.
pub const RELINK_ITEM: &str = "Relink…";
/// The window's button that relinks to the file named.
pub const RELINK_BUTTON: &str = "Relink";
/// The window's button that relinks the media the folder search found.
pub const RELINK_FOUND: &str = "Relink these too";
/// The undo step of a relink, one media or several.
pub const RELINK_STEP: &str = "Relink media";

/// A file probed and checked: the edit that points the media at it, and
/// a warning in words where its contents differ from the media's.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub edit: Edit,
    pub warning: Option<String>,
}

/// Where the window is.
#[derive(Debug)]
enum Stage {
    /// The path field, with the last refusal's words, if any.
    Asking { refused: Option<String> },
    /// The file named being probed.
    Probing(Job<Result<Checked, String>>),
    /// Relinked: the folder it was found in being searched.
    Searching {
        folder: PathBuf,
        job: Job<Vec<(String, Checked)>>,
    },
    /// The folder search's finds, by file name, offered.
    Found {
        folder: PathBuf,
        found: Vec<(String, Checked)>,
    },
}

/// The Relink window, for one media of one project.
#[derive(Debug)]
struct Window {
    media: MediaId,
    generation: u64,
    /// The path field.
    path: String,
    stage: Stage,
}

/// Relinking's state in the window.
#[derive(Debug, Default)]
pub struct Relinker {
    window: Option<Window>,
    /// The one clip's media path the one player was last given, with
    /// the project's generation: an edit that changes it opens the file
    /// again.
    one: Option<(u64, MediaId, PathBuf)>,
    /// The one clip's new path being looked at, on a job, before the
    /// one player is given it: there, or missing.
    following: Option<Following>,
    /// The media and paths the relink warning up is of: it goes once
    /// any points elsewhere (an undo).
    warned: Vec<(MediaId, PathBuf)>,
    threads: Threads,
}

/// The one clip's media path changed: whether its file is there, on a
/// job, for the project of `generation`.
#[derive(Debug)]
struct Following {
    generation: u64,
    media: MediaId,
    path: PathBuf,
    job: Job<MediaStatus>,
}

impl Relinker {
    /// A job runs: the window repaints meanwhile.
    pub fn pending(&self) -> bool {
        self.window
            .as_ref()
            .is_some_and(|w| matches!(w.stage, Stage::Probing(_) | Stage::Searching { .. }))
    }

    /// The window is open, for `media`.
    pub fn open_for(&self) -> Option<MediaId> {
        self.window.as_ref().map(|w| w.media)
    }

    /// The folder search's finds offered, by file name.
    pub fn found(&self) -> Vec<String> {
        match self.window.as_ref().map(|w| &w.stage) {
            Some(Stage::Found { found, .. }) => found.iter().map(|(n, _)| n.clone()).collect(),
            _ => Vec::new(),
        }
    }

    /// The window's refusal, in words, if it shows one.
    pub fn refused(&self) -> Option<&str> {
        match self.window.as_ref().map(|w| &w.stage) {
            Some(Stage::Asking { refused }) => refused.as_deref(),
            _ => None,
        }
    }

    fn close(&mut self) {
        if let Some(w) = self.window.take() {
            match w.stage {
                Stage::Probing(job) => self.threads.keep(job),
                Stage::Searching { job, .. } => self.threads.keep(job),
                _ => {}
            }
        }
    }

    /// The one clip's look at its new path let go of.
    fn stop_following(&mut self) {
        if let Some(f) = self.following.take() {
            self.threads.keep(f.job);
        }
    }

    /// The jobs' threads, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        self.close();
        self.stop_following();
        self.threads.take()
    }
}

/// The Relink window opened for `media` of the open project, its path
/// field empty, the path the project holds as its hint; only for a media
/// the bin found offline or changed ([`may_relink`]) or the players
/// found offline: the sequence's offline media, or the one clip's whose
/// missing video's notice is up. A notice left from before a relink
/// opens nothing (the M5.8 review's seventh finding).
pub fn open_window(s: &mut AppState, media: MediaId) {
    if !may_relink(s, media) && !offline(s, media) {
        return;
    }
    let path = String::new();
    s.relink.close();
    s.relink.window = Some(Window {
        media,
        generation: s.reframe.generation(),
        path,
        stage: Stage::Asking { refused: None },
    });
}

/// The file at `path` probed through `backend` for what a relink
/// compares, and checked to hold `media`'s video: the stream at the
/// media's stream's index, and for a camera's pair the one at its second
/// lens's, each opened for its size, rate and length, and the file's
/// fingerprint. Nothing else is asked of it, not the bin's rules for a
/// file it adds (the M5.8 review's sixth finding): a media made with
/// Treat as equirect, or an uncalibrated pair an agent added, relinks to
/// its file as `set_media_path` relinks it. On a job.
pub fn check(backend: &dyn MediaBackend, media: &Media, path: &Path) -> Result<Checked, String> {
    spherecut_core::may_block("probing a file to relink a media to");
    let open = |stream: u32| -> Result<MediaVideo, String> {
        let request = VideoRequest {
            stream: Some(stream as usize),
            interrupt: Arc::new(AtomicBool::new(false)),
            ..VideoRequest::default()
        };
        let info = backend
            .open_video(path, &request)
            .map_err(|e| format!("its stream {stream} can't be opened as video: {e}"))?
            .info()
            .clone();
        spherecut_media::project::stream_video(&info)
    };
    let video = open(media.video.stream)?;
    let second = match &media.source {
        Source::DualFisheye(d) => open(d.tracks[1]).ok(),
        _ => None,
    };
    let fingerprint = spherecut_media::project::fingerprint(spherecut_media::Source::path(path))?;
    let path = file::lexical(&std::path::absolute(path).map_err(|e| e.to_string())?);
    let r = relink(media, path, &video, &fingerprint, second.as_ref()).map_err(|p| p.message)?;
    Ok(Checked {
        edit: r.edit,
        warning: r.warning,
    })
}

/// `others`, the project's other media, searched for in `folder` by
/// their files' names and fingerprints: each offline one whose name is
/// there, a file or a link to one, of its size and with its first MiB's
/// hash, probed through `backend` and checked, by file name. A file of
/// the same name and size but other contents isn't offered, nor checked
/// (the M5.8 review's ninth finding). On a job.
pub fn search(
    backend: &dyn MediaBackend,
    folder: &Path,
    others: &[Media],
) -> Vec<(String, Checked)> {
    spherecut_core::may_block("searching a folder for offline media");
    let mut found = Vec::new();
    for m in others {
        if file::media_status_of(m) != MediaStatus::Missing {
            continue;
        }
        let Some(name) = m.path.file_name() else {
            continue;
        };
        let there = folder.join(name);
        // A link is followed to its file.
        let size = std::fs::metadata(&there).map(|md| (md.is_file(), md.len()));
        if size.ok() != Some((true, m.fingerprint.bytes)) {
            continue;
        }
        match file::head_hash(&there) {
            Ok(head) if head == m.fingerprint.head => {}
            Ok(_) => {
                tracing::info!(
                    "{} isn't relinked: its first MiB isn't media {}'s",
                    there.display(),
                    m.id
                );
                continue;
            }
            Err(e) => {
                tracing::info!("{} isn't relinked: {e}", there.display());
                continue;
            }
        }
        match check(backend, m, &there) {
            Ok(c) => found.push((crate::proxy::file_name(&there), c)),
            Err(why) => tracing::info!("{} isn't relinked: {why}", there.display()),
        }
    }
    found
}

/// The relink named in the window asked for: the file probed on a job.
fn ask(s: &mut AppState) {
    let backend = s.bin_backend();
    let Some(w) = &mut s.relink.window else {
        return;
    };
    let Some(media) = s
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.project.media_by_id(w.media))
        .cloned()
    else {
        return;
    };
    let path = w.path.trim();
    if path.is_empty() {
        w.stage = Stage::Asking {
            refused: Some("name the file where the video is now".into()),
        };
        return;
    }
    let path = file::lexical(
        &std::path::absolute(Path::new(path)).unwrap_or_else(|_| PathBuf::from(path)),
    );
    let job = Job::spawn("relink probe", move || check(&*backend, &media, &path));
    w.stage = Stage::Probing(job);
}

/// Relinking, once a pass: the window's jobs' answers taken, and the one
/// player given the one clip's file again where its path changed. Never
/// waits.
pub(crate) fn tick(s: &mut AppState) {
    follow_one(s);
    warned_stands(s);
    let generation = s.reframe.generation();
    if s.relink
        .window
        .as_ref()
        .is_some_and(|w| w.generation != generation || s.reframe.doc.is_none())
    {
        s.relink.close();
        return;
    }
    let Some(w) = s.relink.window.take() else {
        return;
    };
    let Window {
        media,
        generation,
        path,
        stage,
    } = w;
    let stage = match stage {
        Stage::Probing(job) => match job.poll() {
            Poll::Pending => Stage::Probing(job),
            Poll::Lost => Stage::Asking {
                refused: Some("its probe ended without an answer".into()),
            },
            Poll::Done(Err(why)) => Stage::Asking {
                refused: Some(crate::stitch::drawable(&why)),
            },
            Poll::Done(Ok(checked)) => match relinked(s, media, checked) {
                Some(stage) => stage,
                None => return,
            },
        },
        Stage::Searching { folder, job } => match job.poll() {
            Poll::Pending => Stage::Searching { folder, job },
            Poll::Done(found) if !found.is_empty() => Stage::Found { folder, found },
            // Nothing else there: the window's work is done.
            Poll::Done(_) | Poll::Lost => return,
        },
        other => other,
    };
    s.relink.window = Some(Window {
        media,
        generation,
        path,
        stage,
    });
}

/// `checked`, the file found for `media`, made one step: its warning
/// said, and the folder it is in searched for the project's other
/// offline media. The window's next stage, or none once it has nothing
/// left to do.
fn relinked(s: &mut AppState, media: MediaId, checked: Checked) -> Option<Stage> {
    let Edit::SetMediaPath { path, .. } = &checked.edit else {
        return None;
    };
    let folder = path.parent().map(Path::to_path_buf)?;
    if !s.edit(RELINK_STEP, std::slice::from_ref(&checked.edit)) {
        return None;
    }
    if let Some(w) = checked.warning {
        warn(s, &w, vec![(media, path.clone())]);
    }
    let others: Vec<Media> = s
        .reframe
        .doc
        .as_ref()?
        .project
        .media()
        .iter()
        .filter(|m| m.id != media)
        .cloned()
        .collect();
    if others.is_empty() {
        return None;
    }
    let backend = s.bin_backend();
    let f = folder.clone();
    let job = Job::spawn("relink search", move || search(&*backend, &f, &others));
    Some(Stage::Searching { folder, job })
}

/// A relink to another copy, said: the media relinked and their paths
/// `of`, while which the warning stands.
fn warn(s: &mut AppState, words: &str, of: Vec<(MediaId, PathBuf)>) {
    s.relink.warned = of;
    s.notices.push(
        Notice::new(
            NoticeKind::Relink,
            Severity::Warning,
            "Relinked to another copy of the video",
        )
        .impact(crate::stitch::drawable(words)),
    );
}

/// The folder search's finds relinked, in one step.
fn relink_found(s: &mut AppState) {
    let Some(w) = s.relink.window.take() else {
        return;
    };
    let Stage::Found { found, .. } = w.stage else {
        return;
    };
    let edits: Vec<Edit> = found.iter().map(|(_, c)| c.edit.clone()).collect();
    if s.edit(RELINK_STEP, &edits) {
        let warned: Vec<&str> = found
            .iter()
            .filter_map(|(_, c)| c.warning.as_deref())
            .collect();
        let of = found
            .iter()
            .filter(|(_, c)| c.warning.is_some())
            .filter_map(|(_, c)| match &c.edit {
                Edit::SetMediaPath { media, path, .. } => Some((*media, path.clone())),
                _ => None,
            })
            .collect();
        if !warned.is_empty() {
            warn(s, &warned.join("; "), of);
        }
    }
}

/// The relink warning up taken down once a media it names points
/// elsewhere (an undo, another relink) or the project went; it stays
/// while they hold, the one clip's file opened again or not (the M5.8
/// review's fourth finding).
fn warned_stands(s: &mut AppState) {
    if s.relink.warned.is_empty() {
        return;
    }
    let stands = s.reframe.doc.as_ref().is_some_and(|d| {
        s.relink
            .warned
            .iter()
            .all(|(m, p)| d.project.media_by_id(*m).is_some_and(|m| m.path == *p))
    });
    if !stands {
        s.relink.warned.clear();
        s.notices.retain(|k| *k != NoticeKind::Relink);
    }
}

/// The one clip's file opened again in the one player when its media's
/// path changed since the player was last given it: a relink, its undo
/// or redo. A project just opened is seen, not opened again: its open
/// opened its file, or said it is missing. The new path is looked at on
/// a job first; a file missing there closes the last and says so, as
/// the project's open does, with Relink… (the M5.8 review's fifth
/// finding), rather than the player's open failing.
fn follow_one(s: &mut AppState) {
    let generation = s.reframe.generation();
    let now = match &s.reframe.doc {
        Some(d) if !s.sequence_mode() && !crate::sequence::wants(&d.project) => {
            d.media().map(|m| (m.id, m.path.clone(), m.clone()))
        }
        _ => None,
    };
    let Some((id, path, media)) = now else {
        s.relink.one = None;
        s.relink.stop_following();
        return;
    };
    let changed = match &s.relink.one {
        Some((g, m, p)) => *g == generation && *m == id && *p != path,
        None => false,
    };
    s.relink.one = Some((generation, id, path.clone()));
    if changed {
        // The missing video's notice goes with the path it named.
        s.notices.retain(|k| *k != NoticeKind::MediaOffline);
        s.relink.stop_following();
        let m = media.clone();
        s.relink.following = Some(Following {
            generation,
            media: id,
            path: path.clone(),
            job: Job::spawn("relink follow", move || file::media_status_of(&m)),
        });
    }
    let Some(f) = s.relink.following.take() else {
        return;
    };
    if (f.generation, f.media, &f.path) != (generation, id, &path) {
        s.relink.threads.keep(f.job);
        return;
    }
    let status = match f.job.poll() {
        Poll::Pending => {
            s.relink.following = Some(f);
            return;
        }
        Poll::Done(status) => status,
        // The player's open says what is wrong, if anything.
        Poll::Lost => MediaStatus::Present,
    };
    if status == MediaStatus::Missing {
        s.close_media();
        s.notices.push(missing_notice(&media));
        return;
    }
    match &media.source {
        Source::DualFisheye(d) => s.open_pair(path, d.tracks.map(|t| t as usize)),
        _ => s.open_media(path, vec![Some(media.video.stream as usize)]),
    }
}

/// The one clip's missing video's notice, for `m`, with Relink….
pub(crate) fn missing_notice(m: &Media) -> Notice {
    Notice::new(
        NoticeKind::MediaOffline,
        Severity::Error,
        "The project's video is missing",
    )
    .impact(format!(
        "{} isn't there; the keys and trims are kept",
        m.path.display()
    ))
    .fix(format!(
        "Relink… to point it at the file where it is now, or put the video back at {} and \
         open the project again",
        m.path.display()
    ))
    .action(crate::notices::NoticeAction::Relink(m.id))
}

/// Whether the players found `media` offline: the sequence's, or the one
/// clip's whose missing video's notice is up.
fn offline(s: &AppState, media: MediaId) -> bool {
    if let Some(q) = &s.seq
        && s.sequence_mode()
    {
        return q.offline.contains(&media);
    }
    s.notices
        .get(&NoticeKind::MediaOffline)
        .is_some_and(|n| n.action == Some(crate::notices::NoticeAction::Relink(media)))
}

/// The Relink window, in the manner of the project's Save as window: the
/// path field, Relink and Cancel; the probe's refusal in its words; and
/// once relinked, the folder search's finds, to relink too.
pub fn window(s: &mut AppState, ctx: &egui::Context) {
    let Some(w) = &mut s.relink.window else {
        return;
    };
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let (name, was) = doc
        .project
        .media_by_id(w.media)
        .map(|m| {
            (
                crate::proxy::file_name(&m.path),
                crate::proxy::printable(&m.path.display().to_string()),
            )
        })
        .unwrap_or_default();
    #[derive(PartialEq)]
    enum Done {
        Relink,
        Found,
        Close,
    }
    let mut done = None;
    egui::Window::new(RELINK_WINDOW)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .show(ctx, |ui| match &w.stage {
            Stage::Asking { .. } | Stage::Probing(_) => {
                let probing = matches!(w.stage, Stage::Probing(_));
                ui.label(format!("{name} isn't at {was}. Where is it now?"));
                let label = ui.label(RELINK_PATH);
                let field = ui
                    .add_enabled(
                        !probing,
                        egui::TextEdit::singleline(&mut w.path)
                            .desired_width(420.0)
                            .hint_text(was.as_str()),
                    )
                    .labelled_by(label.id);
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(Done::Relink);
                }
                if let Stage::Asking {
                    refused: Some(why), ..
                } = &w.stage
                {
                    ui.colored_label(ui.visuals().error_fg_color, format!("Not relinked: {why}"));
                }
                ui.horizontal(|ui| {
                    if probing {
                        ui.spinner();
                        ui.label("Checking the file…");
                    } else if ui.button(RELINK_BUTTON).clicked() {
                        done = Some(Done::Relink);
                    }
                    if ui.button("Cancel").clicked() {
                        done = Some(Done::Close);
                    }
                });
            }
            Stage::Searching { folder, .. } => {
                ui.label(format!("{name} is relinked."));
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "Looking in {} for the other offline media…",
                        crate::proxy::printable(&folder.display().to_string())
                    ));
                });
                if ui.button("Close").clicked() {
                    done = Some(Done::Close);
                }
            }
            Stage::Found { folder, found } => {
                ui.label(format!(
                    "{name} is relinked. {} more offline media {} in {}, by name, size and \
                     first MiB:",
                    found.len(),
                    if found.len() == 1 { "is" } else { "are" },
                    crate::proxy::printable(&folder.display().to_string())
                ));
                for (n, _) in found {
                    ui.label(format!("  {n}"));
                }
                ui.horizontal(|ui| {
                    if ui.button(RELINK_FOUND).clicked() {
                        done = Some(Done::Found);
                    }
                    if ui.button("Close").clicked() {
                        done = Some(Done::Close);
                    }
                });
            }
        });
    match done {
        Some(Done::Relink) => ask(s),
        Some(Done::Found) => relink_found(s),
        Some(Done::Close) => s.relink.close(),
        None => {}
    }
}

/// The media the bin or a notice may relink: those whose files the bin
/// found offline or changed.
pub fn may_relink(s: &AppState, media: MediaId) -> bool {
    let Some(m) = s
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.project.media_by_id(media))
    else {
        return false;
    };
    s.bin
        .facts(m)
        .is_some_and(|f| f.status != MediaStatus::Present)
}

/// The backend the bin probes with, for the relink's jobs.
impl AppState {
    pub(crate) fn bin_backend(&self) -> Arc<dyn MediaBackend> {
        self.bin.backend()
    }
}
