//! The media bin (m5-plan 6.2, M5.6): the project's media as a list,
//! each with its thumbnail (the timeline's [`crate::peeks`]), its file's
//! name, duration, size and rate, the camera M3's detection names, its
//! LRV proxy and whether its file is offline, searched by name and
//! camera.
//!
//! **Adding.** A file comes in from the Files pane (its Add button, or a
//! drag of its row onto the bin) or dropped on the window
//! (`dropped`). Each is probed and its first video stream (a camera's
//! first lens) opened on a job, as the open of a file makes its untitled
//! project ([`crate::source::make`]), and the media that comes back is
//! one `add_media` step. The UI thread only polls. A file the window
//! would make no project of is refused in words: a camera's pair it
//! doesn't stitch, a picture its metadata says isn't equirect, a project
//! file, a file already in the bin. Files dropped with no project open
//! open the first as File ▸ Open does and go into the bin of the project
//! it makes.
//!
//! **Facts.** What the list says beyond the media entry (the offline
//! state, the camera, the proxy, whether the file has sound, and the
//! probe's text the Info pane shows for the selection) comes from a job
//! a file, two at once, asked for while the bin is drawn or a cut needs
//! it, and kept for the window's life by the file's path and
//! fingerprint; Check files asks again.
//!
//! **Removing** a media that clips use is refused, naming the clips.
//!
//! **Relinking** an offline or changed media, the one selected, points
//! it at its file where it is now ([`crate::relink`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use egui::{Color32, Rect, Sense, pos2, vec2};
use spherecut_core::project::file::{self, MediaStatus};
use spherecut_core::project::{Edit, Media, MediaId, Project, Source};
use spherecut_media::backend::{MediaBackend, VideoRequest};
use spherecut_media::doctor::Severity;
use spherecut_media::spherical::Projection;

use crate::app::AppState;
use crate::jobs::{Job, Poll, Threads};
use crate::notices::{Notice, NoticeKind};

/// Fact jobs that may run at once.
pub const RUNNING: usize = 2;
/// A row's height, in points.
pub const ROW_PT: f32 = 40.0;
/// The undo step of an add.
pub const ADD_MEDIA: &str = "Add media";
/// The undo step of a remove.
pub const REMOVE_MEDIA: &str = "Remove media";

/// The Info pane's button that clears the bin's selection, leaving the
/// open file's lines alone there; Escape over the bin does the same.
pub const UNSELECT: &str = "Unselect";

/// What a drag of a Files pane row carries: a video file's path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDrag(pub PathBuf);

/// What a file is now against its media entry, and what its probe says.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    /// There and the same file, missing (offline), or changed.
    pub status: MediaStatus,
    /// The file has an audio stream: a cut of it lays its linked sound.
    pub audio: bool,
    /// The camera M3's detection names ("Insta360 X5"), if any. Never
    /// its serial.
    pub camera: Option<String>,
    /// What the LRV lookup found, in a word or two ("LRV", "no LRV"),
    /// or none for a file that has no LRV by name.
    pub proxy: Option<String>,
    /// The probe's text, as `spherecut probe` prints it, for the Info
    /// pane; empty for a missing file.
    pub text: String,
}

/// What the fact cache knows a file by.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    path: PathBuf,
    bytes: u64,
    head: String,
}

impl Key {
    fn of(m: &Media) -> Key {
        Key {
            path: m.path.clone(),
            bytes: m.fingerprint.bytes,
            head: m.fingerprint.head.clone(),
        }
    }
}

#[derive(Debug)]
enum Entry {
    Queued(Box<Media>),
    Loading(Job<Facts>),
    Ready(Arc<Facts>),
}

/// An add under way: its job, then the media it made, waiting for the
/// project it was asked for.
#[derive(Debug)]
enum Adding {
    Running(Job<Result<Media, String>>),
    Made(Box<Media>),
}

#[derive(Debug)]
struct Add {
    path: PathBuf,
    /// The project generation it goes into.
    generation: u64,
    state: Adding,
}

/// The bin's state.
#[derive(Debug)]
pub struct BinPane {
    backend: Arc<dyn MediaBackend>,
    /// The media selected, whose probe the Info pane shows.
    pub selected: Option<MediaId>,
    /// The search field: a part of a file's name or camera.
    pub search: String,
    adds: Vec<Add>,
    facts: HashMap<Key, Entry>,
    threads: Threads,
    /// The project generation the selection is of.
    generation: u64,
    /// The pane drew this pass: its thumbnails and facts are asked for.
    pub drawn: bool,
}

impl BinPane {
    pub fn new(backend: Arc<dyn MediaBackend>) -> BinPane {
        BinPane {
            backend,
            selected: None,
            search: String::new(),
            adds: Vec::new(),
            facts: HashMap::new(),
            threads: Threads::default(),
            generation: 0,
            drawn: false,
        }
    }

    /// Whether an add or a fact job runs or waits: the window repaints
    /// meanwhile.
    pub fn pending(&self) -> bool {
        self.adds
            .iter()
            .any(|a| matches!(a.state, Adding::Running(_)))
            || self
                .facts
                .values()
                .any(|e| matches!(e, Entry::Queued(_) | Entry::Loading(_)))
    }

    /// The backend files are probed with.
    pub fn backend(&self) -> Arc<dyn MediaBackend> {
        self.backend.clone()
    }

    /// Whether an add is under way, its job running or its media waiting
    /// for its project.
    pub fn adding(&self) -> bool {
        !self.adds.is_empty()
    }

    /// `media`'s facts, once its job has answered.
    pub fn facts(&self, media: &Media) -> Option<Arc<Facts>> {
        match self.facts.get(&Key::of(media)) {
            Some(Entry::Ready(f)) => Some(f.clone()),
            _ => None,
        }
    }

    /// A job queued for `media`'s facts, unless it has one.
    pub fn ask(&mut self, media: &Media) {
        self.facts
            .entry(Key::of(media))
            .or_insert_with(|| Entry::Queued(Box::new(media.clone())));
    }

    /// Every file's facts forgotten, to be read again: Check files.
    pub fn refresh(&mut self) {
        for (_, e) in self.facts.drain() {
            if let Entry::Loading(job) = e {
                self.threads.keep(job);
            }
        }
    }

    /// The jobs' threads, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        for (_, e) in self.facts.drain() {
            if let Entry::Loading(job) = e {
                self.threads.keep(job);
            }
        }
        for a in self.adds.drain(..) {
            if let Adding::Running(job) = a.state {
                self.threads.keep(job);
            }
        }
        self.threads.take()
    }

    /// The fact jobs started while fewer than [`RUNNING`] run, and those
    /// done taken in. Never waits.
    fn poll_facts(&mut self) {
        let mut running = 0;
        for entry in self.facts.values_mut() {
            if let Entry::Loading(job) = entry {
                match job.poll() {
                    Poll::Pending => running += 1,
                    Poll::Done(f) => *entry = Entry::Ready(Arc::new(f)),
                    Poll::Lost => {
                        *entry = Entry::Ready(Arc::new(Facts {
                            status: MediaStatus::Changed("it couldn't be read".into()),
                            audio: false,
                            camera: None,
                            proxy: None,
                            text: String::new(),
                        }));
                    }
                }
            }
        }
        for entry in self.facts.values_mut() {
            if running >= RUNNING {
                break;
            }
            if let Entry::Queued(media) = entry {
                let media = (**media).clone();
                *entry = Entry::Loading(Job::spawn("bin facts", move || facts_of(&media)));
                running += 1;
            }
        }
    }
}

/// `media`'s file against its entry, and its probe. On a job: it reads
/// the file's size and first MiB and runs the probe.
pub fn facts_of(media: &Media) -> Facts {
    let status = file::media_status_of(media);
    let source_camera = match &media.source {
        Source::DualFisheye(d) => camera_words(d.camera.make.as_deref(), d.camera.model.as_deref()),
        _ => None,
    };
    if status == MediaStatus::Missing {
        return Facts {
            status,
            audio: false,
            camera: source_camera,
            proxy: None,
            text: String::new(),
        };
    }
    match spherecut_media::probe::probe(&media.path) {
        Ok(mut report) => {
            let found = crate::proxy::look(&mut report, &media.path);
            let audio = report
                .streams
                .iter()
                .any(|s| s.kind == spherecut_media::probe::StreamKind::Audio);
            let camera = report
                .camera
                .as_ref()
                .and_then(|c| c.name())
                .or(source_camera);
            Facts {
                status,
                audio,
                camera,
                proxy: proxy_words(&found),
                text: spherecut_media::probe::render_text(&report),
            }
        }
        Err(e) => Facts {
            status,
            audio: false,
            camera: source_camera,
            proxy: None,
            text: e.error.to_string(),
        },
    }
}

/// A camera's make and model as one name, the model alone when it
/// starts with the make, as M3's detection names a camera.
fn camera_words(make: Option<&str>, model: Option<&str>) -> Option<String> {
    match (make, model) {
        (Some(v), Some(m)) if !m.starts_with(v) => Some(format!("{v} {m}")),
        (_, Some(m)) => Some(m.to_owned()),
        (Some(v), None) => Some(v.to_owned()),
        (None, None) => None,
    }
}

/// What the LRV lookup found, as the bin says it.
fn proxy_words(found: &crate::proxy::Found) -> Option<String> {
    use crate::proxy::Found as F;
    Some(
        match found {
            F::None => return None,
            F::Missing { .. } => "no LRV",
            F::NameOnly { .. } | F::Unfit { .. } => "LRV not used",
            F::Verified(_) => "LRV",
            F::Lone { .. } => "is an LRV",
        }
        .to_owned(),
    )
}

/// A media's row as the bin shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub media: MediaId,
    /// The file's name.
    pub name: String,
    /// `HH:MM:SS.mmm`.
    pub duration: String,
    /// The picture's size, "3840×1920"; a camera's lens, by its square.
    pub size: String,
    /// "29.97 fps".
    pub rate: String,
    /// The file's size on disk, "12.3 MB", from the media entry.
    pub bytes: String,
    /// The camera M3's detection names, once the facts are in.
    pub camera: Option<String>,
    /// The LRV proxy, once the facts are in.
    pub proxy: Option<String>,
    /// Why the file is offline or changed, once the facts are in.
    pub offline: Option<String>,
    /// The facts are in.
    pub known: bool,
}

/// `media`'s row, with `facts` when its job has answered.
pub fn row_of(media: &Media, facts: Option<&Facts>) -> Row {
    let v = &media.video;
    let offline = facts.and_then(|f| match &f.status {
        MediaStatus::Present => None,
        MediaStatus::Missing => Some("offline: the file isn't there".to_owned()),
        MediaStatus::Changed(why) => Some(format!("changed: {why}")),
    });
    Row {
        media: media.id,
        name: crate::proxy::file_name(&media.path),
        duration: crate::transport::format_time(v.duration),
        size: format!("{}×{}", v.width, v.height),
        rate: format!("{} fps", rate_words(v.rate)),
        bytes: bytes_words(media.fingerprint.bytes),
        camera: facts.and_then(|f| f.camera.as_deref().map(crate::proxy::printable)),
        proxy: facts.and_then(|f| f.proxy.clone()),
        offline,
        known: facts.is_some(),
    }
}

/// A frame rate to two places, without trailing zeros: "30", "29.97".
fn rate_words(rate: spherecut_core::FrameRate) -> String {
    let d = rate.frame_duration().to_secs_f64();
    if d <= 0.0 {
        return "?".into();
    }
    let s = format!("{:.2}", 1.0 / d);
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Bytes as kB, MB or GB, to three figures.
fn bytes_words(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.0} kB", (b / 1e3).max(1.0))
    }
}

/// Whether `row` matches the search `words`: each word is in the file's
/// name or the camera's, whatever the case. An empty search matches all.
pub fn matches(row: &Row, words: &str) -> bool {
    let hay = format!(
        "{} {}",
        row.name.to_lowercase(),
        row.camera.as_deref().unwrap_or("").to_lowercase()
    );
    words
        .split_whitespace()
        .all(|w| hay.contains(&w.to_lowercase()))
}

/// The rows the bin lists now: the project's media in its order, those
/// the search matches.
pub fn rows(s: &AppState) -> Vec<Row> {
    let Some(doc) = &s.reframe.doc else {
        return Vec::new();
    };
    doc.project
        .media()
        .iter()
        .map(|m| row_of(m, s.bin.facts(m).as_deref()))
        .filter(|r| matches(r, &s.bin.search))
        .collect()
}

/// `path` as the window names a file: absolute and lexical, as `open`
/// makes it.
fn named(path: &Path) -> PathBuf {
    file::lexical(&std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
}

/// Add the files at `paths` to the open project's bin: each probed on a
/// job and one step once it answers. With no project open, the first
/// opens as File ▸ Open opens it and the rest go into the bin of the
/// project it makes.
pub fn add(s: &mut AppState, paths: Vec<PathBuf>) {
    let mut paths: Vec<PathBuf> = paths.iter().map(|p| named(p)).collect();
    if s.reframe.doc.is_none() && !s.reframe.pending() {
        // The first that can make a project, by its name: an LRV makes
        // none (D80), and a project file isn't added (the M5.6 review's
        // eleventh finding).
        let first = paths
            .iter()
            .position(|p| !crate::proxy::lrv_by_name(p) && !crate::reframe::is_project_file(p));
        if let Some(i) = first {
            let first = paths.remove(i);
            s.open(first);
        }
    }
    let generation = s.reframe.generation();
    for path in paths {
        if crate::proxy::lrv_by_name(&path) {
            refused(s, &path, &lrv_words(&path));
            continue;
        }
        if crate::reframe::is_project_file(&path) {
            refused(
                s,
                &path,
                "it is a project file: open it with File ▸ Open…, or drop it alone",
            );
            continue;
        }
        let there = s
            .reframe
            .doc
            .as_ref()
            .is_some_and(|d| d.project.media().iter().any(|m| m.path == path));
        if there {
            refused(s, &path, "it is in the bin already");
            continue;
        }
        if s.bin.adds.iter().any(|a| a.path == path) {
            continue;
        }
        let backend = s.bin.backend.clone();
        let p = path.clone();
        let job = Job::spawn("bin add", move || media_of(&*backend, &p));
        s.bin.adds.push(Add {
            path,
            generation,
            state: Adding::Running(job),
        });
    }
}

/// The media entry of the file at `path`, as the window's open makes an
/// untitled project's: probed, its first video stream (a camera's first
/// lens) opened through `backend` for its info, and the camera half
/// made; or why the window makes none of it. On a job: on the UI thread
/// it panics through `may_block` in a debug build.
pub fn media_of(backend: &dyn MediaBackend, path: &Path) -> Result<Media, String> {
    spherecut_core::may_block("reading a file to add to the bin");
    if crate::proxy::lrv_by_name(path) {
        return Err(lrv_words(path));
    }
    let report = spherecut_media::probe::probe(path).map_err(|e| e.error.to_string())?;
    let stream = report.camera_file.lenses.as_ref().map(|l| l.tracks[0]);
    let request = VideoRequest {
        stream,
        interrupt: Arc::new(AtomicBool::new(false)),
        ..VideoRequest::default()
    };
    let info = backend
        .open_video(path, &request)
        .map_err(|e| e.to_string())?
        .info()
        .clone();
    if report.camera_file.lenses.is_none()
        && let Some(p) = &info.mapping.projection
        && !matches!(p, Projection::Equirect { .. })
    {
        return Err(
            "its metadata says it isn't an equirect picture: open it alone and treat it as \
             equirect first (Edit ▸ Treat as equirect)"
                .into(),
        );
    }
    let made = crate::source::make(path, &info, Some(&report))?;
    use crate::source::CameraSource as C;
    match made.camera {
        C::Stitched(_) | C::NotACamera => Ok(made.media),
        C::NoCalibration => Err(
            "it is a camera's pair of lenses with no calibration a stitch reads, which the \
             window doesn't stitch"
                .into(),
        ),
        C::Refused(words) | C::Unstitchable(words) => Err(format!(
            "it is a camera's pair of lenses the window doesn't stitch: {words}"
        )),
    }
}

/// Why the bin doesn't take the Insta360 LRV at `path`, naming the
/// master to add instead: an LRV is the camera's small copy of a
/// recording, played in its master's place, never a media of its own
/// (D80; the M5.6 review's third finding). By its name alone, with no
/// read.
pub fn lrv_words(path: &Path) -> String {
    let master = spherecut_camera::insta360::companions(path)
        .master
        .map(|m| crate::proxy::file_name(&m));
    match master {
        Some(m) => format!(
            "it is an LRV, the camera's small copy of a recording, which plays in its \
             master's place: add the master, {m}, instead"
        ),
        None => "it is an LRV, the camera's small copy of a recording, which plays in its \
                 master's place: add the master instead"
            .to_owned(),
    }
}

/// An add refused, as a notice that names the file and says why.
fn refused(s: &mut AppState, path: &Path, why: &str) {
    s.notices.refuse(
        Notice::new(
            NoticeKind::Edit,
            Severity::Warning,
            format!("Not added to the bin: {}", crate::proxy::file_name(path)),
        )
        .impact(crate::stitch::drawable(why)),
    );
}

/// The bin's jobs polled, once a pass: each add that answered made one
/// step in the project it was asked for (kept while that project is
/// still being made, dropped once another has taken its place), the
/// selection kept to media still there, and the facts asked for while
/// the bin is drawn. Never waits.
pub(crate) fn tick(s: &mut AppState) {
    let generation = s.reframe.generation();
    if s.bin.generation != generation {
        s.bin.generation = generation;
        s.bin.selected = None;
    }
    if let Some(doc) = &s.reframe.doc
        && let Some(m) = s.bin.selected
        && doc.project.media_by_id(m).is_none()
    {
        s.bin.selected = None;
    }
    let adds = std::mem::take(&mut s.bin.adds);
    for mut a in adds {
        if a.generation != generation {
            if let Adding::Running(job) = a.state {
                s.bin.threads.keep(job);
            }
            continue;
        }
        if let Adding::Running(job) = &a.state {
            match job.poll() {
                Poll::Pending => {
                    s.bin.adds.push(a);
                    continue;
                }
                Poll::Done(Ok(media)) => a.state = Adding::Made(Box::new(media)),
                Poll::Done(Err(why)) => {
                    refused(s, &a.path, &why);
                    continue;
                }
                Poll::Lost => {
                    refused(s, &a.path, "its probe ended without an answer");
                    continue;
                }
            }
        }
        let Adding::Made(media) = a.state else {
            continue;
        };
        let Some(doc) = &s.reframe.doc else {
            if s.reframe.pending() {
                // The project it goes into is still being made.
                s.bin.adds.push(Add {
                    state: Adding::Made(media),
                    ..a
                });
            } else {
                // The file opened first made none (the M5.6 review's
                // eleventh finding).
                refused(
                    s,
                    &a.path,
                    "the file opened first made no project: open a video or a project, then add it",
                );
            }
            continue;
        };
        if doc.project.media().iter().any(|m| m.path == media.path) {
            refused(s, &a.path, "it is in the bin already");
            continue;
        }
        let before = doc.project.media().len();
        if s.edit(ADD_MEDIA, &[Edit::AddMedia { media: *media }])
            && let Some(doc) = &s.reframe.doc
            && doc.project.media().len() > before
        {
            // The new entry is the one with the highest id.
            s.bin.selected = doc.project.media().iter().map(|m| m.id).max();
        }
    }
    // Every file's while the bin draws, and the selection's, which the
    // Info pane shows, whether or not it does.
    if let Some(doc) = &s.reframe.doc {
        let asked: Vec<Media> = doc
            .project
            .media()
            .iter()
            .filter(|m| s.bin.drawn || s.bin.selected == Some(m.id))
            .cloned()
            .collect();
        for m in &asked {
            s.bin.ask(m);
        }
    }
    s.bin.poll_facts();
}

/// The clips that use `media`, as words: "clip 3 on V1 at 00:00:01.000".
fn users(project: &Project, media: MediaId) -> Vec<String> {
    let mut out = Vec::new();
    for sequence in project.sequences() {
        for track in &sequence.tracks {
            for c in track.clips.iter().filter(|c| c.media == media) {
                out.push(format!(
                    "clip {} on {} at {}",
                    c.id,
                    sequence.track_label(track),
                    crate::transport::format_time(c.at)
                ));
            }
        }
    }
    out
}

/// Remove `media` from the bin, one step, unless clips use it: then a
/// notice says which, and nothing changes.
pub fn remove(s: &mut AppState, media: MediaId) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let users = users(&doc.project, media);
    if !users.is_empty() {
        let name = doc
            .project
            .media_by_id(media)
            .map(|m| crate::proxy::file_name(&m.path))
            .unwrap_or_default();
        let verb = if users.len() == 1 { "uses" } else { "use" };
        s.notices.refuse(
            Notice::new(
                NoticeKind::Edit,
                Severity::Warning,
                format!("{REMOVE_MEDIA}: not done"),
            )
            .impact(format!(
                "{} {verb} {name}: lift them from the timeline first",
                users.join(", ")
            )),
        );
        return;
    }
    if s.edit(REMOVE_MEDIA, &[Edit::RemoveMedia { media }]) && s.bin.selected == Some(media) {
        s.bin.selected = None;
    }
}

/// Files dropped on the window this pass: a project file opens, as File
/// ▸ Open opens it (the first one, if several), and the videos go into
/// the bin ([`add`]).
pub(crate) fn dropped(s: &mut AppState, ctx: &egui::Context) {
    let files: Vec<PathBuf> = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path().to_path_buf())
            .collect()
    });
    if files.is_empty() {
        return;
    }
    let (projects, videos): (Vec<PathBuf>, Vec<PathBuf>) = files
        .into_iter()
        .partition(|p| crate::reframe::is_project_file(p));
    let mut projects = projects.into_iter();
    if let Some(p) = projects.next() {
        s.open(p);
        // What came with it is said, not lost (the M5.6 review's eleventh
        // finding).
        for other in projects {
            refused(
                s,
                &other,
                "it was dropped with another project, which opened",
            );
        }
        for v in videos {
            refused(
                s,
                &v,
                "it was dropped with a project, which opened: drop it again to add it",
            );
        }
        return;
    }
    add(s, videos);
}

/// The text the Info pane shows for the bin's selection: the file's name
/// and its probe, once its facts are in.
pub fn info_of(s: &AppState) -> Option<(String, Option<Arc<Facts>>)> {
    let doc = s.reframe.doc.as_ref()?;
    let m = doc.project.media_by_id(s.bin.selected?)?;
    Some((crate::proxy::file_name(&m.path), s.bin.facts(m)))
}

/// The label a row's widget carries, for the tests and screen readers.
pub fn row_label(row: &Row) -> String {
    format!("Media {} {}", row.media, row.name)
}

/// What a row asked this pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAsk {
    Select(MediaId),
    Open(MediaId),
}

/// The pane: the search field, Remove from bin and Check files, and the
/// rows; a Files pane row dropped on it is added.
pub fn bin_ui(s: &mut AppState, ui: &mut egui::Ui) {
    s.bin.drawn = true;
    let Some(doc) = &s.reframe.doc else {
        ui.weak("Open a video or a project: its media are listed here");
        return;
    };
    let total = doc.project.media().len();
    // Escape over the bin (its chord in the shortcut map) clears its
    // selection, and the Info pane shows
    // the open file alone again (the M5.6 review's eighth finding).
    let unselect = ui.input(|i| {
        s.settings
            .shortcuts
            .pressed(i, crate::keymap::Action::BinUnselect)
    });
    if ui.rect_contains_pointer(ui.max_rect()) && unselect {
        s.bin.selected = None;
    }
    let selected = s.bin.selected;
    let relinkable = selected.filter(|m| crate::relink::may_relink(s, *m));
    let mut remove_asked = None;
    let mut relink_asked = None;
    ui.add(
        egui::TextEdit::singleline(&mut s.bin.search)
            .hint_text("Search by name or camera")
            .desired_width(f32::INFINITY),
    );
    ui.horizontal_wrapped(|ui| {
        if ui
            .add_enabled(selected.is_some(), egui::Button::new("Remove from bin"))
            .on_hover_text("Remove the media selected from the project")
            .clicked()
        {
            remove_asked = selected;
        }
        if ui
            .add_enabled(
                relinkable.is_some(),
                egui::Button::new(crate::relink::RELINK_ITEM),
            )
            .on_hover_text("Point the offline media selected at its file where it is now")
            .clicked()
        {
            relink_asked = relinkable;
        }
        if ui
            .button("Check files")
            .on_hover_text(
                "Look at the files again: whether each is there, its probe and its proxy",
            )
            .clicked()
        {
            s.bin.refresh();
        }
    });
    let rows = rows(s);
    ui.weak(if rows.len() == total {
        format!("{total} media")
    } else {
        format!("{} of {total} media", rows.len())
    });
    if s.bin.adding() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Adding…");
        });
    }
    let mut asked = None;
    let area = egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            for row in &rows {
                if let Some(a) = row_ui(s, ui, row) {
                    asked = Some(a);
                }
            }
            ui.allocate_space(vec2(ui.available_width(), ui.available_height().max(8.0)));
        });
    // A Files pane row let go over the bin is added.
    let drop = ui.interact(
        area.inner_rect,
        egui::Id::unique("bin-drop"),
        Sense::hover(),
    );
    if drop.dnd_hover_payload::<FileDrag>().is_some() {
        ui.painter().rect_stroke(
            area.inner_rect.shrink(1.0),
            3.0,
            egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(f) = drop.dnd_release_payload::<FileDrag>() {
        add(s, vec![f.0.clone()]);
    }
    match asked {
        Some(RowAsk::Select(m)) => s.bin.selected = Some(m),
        Some(RowAsk::Open(m)) => {
            s.bin.selected = Some(m);
            crate::source_view::open(s, m);
        }
        None => {}
    }
    if let Some(m) = remove_asked {
        remove(s, m);
    }
    if let Some(m) = relink_asked {
        crate::relink::open_window(s, m);
    }
}

/// One row: the thumbnail, the name, and the fields under it. A click
/// selects it, a double click opens it in the source view, and a drag
/// carries its cut to the timeline (`crate::insert`).
fn row_ui(s: &mut AppState, ui: &mut egui::Ui, row: &Row) -> Option<RowAsk> {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_PT), Sense::click_and_drag());
    let label = row_label(row);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    if !ui.is_rect_visible(rect) {
        return None;
    }
    let selected = s.bin.selected == Some(row.media);
    let p = ui.painter_at(rect);
    if selected {
        let v = &ui.visuals().selection;
        p.rect_filled(rect, 3.0, v.bg_fill.gamma_multiply(0.35));
        p.rect_stroke(rect, 3.0, v.stroke, egui::StrokeKind::Inside);
    } else if response.hovered() {
        p.rect_filled(rect, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    let thumb = Rect::from_min_size(rect.min + vec2(2.0, 4.0), vec2(64.0, 32.0));
    p.rect_filled(thumb, 0.0, Color32::from_gray(20));
    if let Some(doc) = &s.reframe.doc
        && let Some(media) = doc.project.media_by_id(row.media).cloned()
        && let Some((peek, texture)) = s.peeks.get(ui.ctx(), &media)
        && !peek.thumbs.is_empty()
    {
        let k = peek.thumbs.len() / 2;
        let rows = peek.thumbs.len() as f32;
        let uv = Rect::from_min_max(
            pos2(0.0, k as f32 / rows),
            pos2(1.0, (k as f32 + 1.0) / rows),
        );
        p.image(texture.id(), thumb, uv, Color32::WHITE);
    }
    let text = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    let left = thumb.right() + 6.0;
    p.text(
        pos2(left, rect.top() + 3.0),
        egui::Align2::LEFT_TOP,
        &row.name,
        egui::FontId::proportional(12.0),
        text,
    );
    let mut fields = vec![
        row.duration.clone(),
        row.size.clone(),
        row.rate.clone(),
        row.bytes.clone(),
    ];
    fields.extend(row.camera.clone());
    fields.extend(row.proxy.clone());
    let (line, color) = match &row.offline {
        Some(why) => (why.clone(), ui.visuals().error_fg_color),
        None => (fields.join(" · "), weak),
    };
    p.text(
        pos2(left, rect.top() + 20.0),
        egui::Align2::LEFT_TOP,
        &line,
        egui::FontId::proportional(10.0),
        color,
    );
    // The line whole, where the pane is too narrow for it.
    let response = response.on_hover_text(format!("{}\n{line}", row.name));
    // A drag carries the media's cut to the timeline (M5.6).
    if let Some(cut) = crate::insert::drag_of(s, row.media) {
        response.dnd_set_drag_payload(cut);
    }
    if response.double_clicked() {
        return Some(RowAsk::Open(row.media));
    }
    if response.clicked() {
        return Some(RowAsk::Select(row.media));
    }
    None
}

#[cfg(test)]
mod tests {
    use spherecut_core::project::{Caps, Fingerprint, MediaVideo, Stabilize};
    use spherecut_core::{FrameRate, Time};

    use super::*;

    fn media(path: &str, rate: FrameRate, bytes: u64) -> Media {
        Media {
            id: MediaId(3),
            path: path.into(),
            fingerprint: Fingerprint {
                bytes,
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 3840,
                height: 1920,
                rate,
                duration: Time::from_secs(75),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        }
    }

    /// A row says the file's name, duration, size, rate and bytes from
    /// the entry, and the camera, the proxy and an offline file once the
    /// facts are in; the search matches the name or the camera, each word,
    /// whatever the case.
    #[test]
    fn a_row_says_its_fields_and_the_search_finds_it() {
        let m = media("/takes/VID_0042.insv", FrameRate::FPS_29_97, 12_345_678);
        let row = row_of(&m, None);
        assert_eq!(
            (
                row.name.as_str(),
                row.duration.as_str(),
                row.size.as_str(),
                row.rate.as_str(),
                row.bytes.as_str()
            ),
            (
                "VID_0042.insv",
                "00:01:15.000",
                "3840×1920",
                "29.97 fps",
                "12.3 MB"
            )
        );
        assert!(!row.known && row.camera.is_none() && row.offline.is_none());
        let facts = Facts {
            status: MediaStatus::Missing,
            audio: true,
            camera: Some("Insta360 X5".into()),
            proxy: Some("LRV".into()),
            text: String::new(),
        };
        let row = row_of(&m, Some(&facts));
        assert_eq!(row.camera.as_deref(), Some("Insta360 X5"));
        assert_eq!(row.proxy.as_deref(), Some("LRV"));
        assert_eq!(
            row.offline.as_deref(),
            Some("offline: the file isn't there")
        );
        assert!(matches(&row, ""));
        assert!(matches(&row, "vid_00"));
        assert!(matches(&row, "x5 0042"));
        assert!(!matches(&row, "gopro"));
        assert_eq!(rate_words(FrameRate::FPS_30), "30");
        assert_eq!(bytes_words(2_500_000_000), "2.50 GB");
        assert_eq!(bytes_words(10), "1 kB");
    }
}
