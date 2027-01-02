//! The side panes (M1 plan sections 7.2 and 7.6): Info, Doctor and
//! Files, and the overlay. What reads the file system or runs FFmpeg runs
//! on a worker ([`Job`]).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use spherecut_core::video::Primaries;
use spherecut_media::backend::{DecodePath, VideoStreamInfo};
use spherecut_media::doctor::Severity;
use spherecut_media::probe::ProbeReport;
use spherecut_media::spherical::{Projection, StereoMode};

use crate::app::{AppState, DoctorState};
use crate::jobs::{Job, Poll, Threads};
use crate::notices::{Notice, NoticeAction, NoticeKind};

/// The extensions the Files pane lists: MP4 and MOV, Matroska and WebM,
/// and the Insta360 X5's own (`.insv`, and `.lrv` previews).
pub const VIDEO_EXTENSIONS: [&str; 7] = ["mp4", "m4v", "mov", "mkv", "webm", "insv", "lrv"];

/// One row of a listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
}

type Listing = Result<Vec<Entry>, String>;

/// `dir`'s subdirectories, video files and project files, directories
/// first, then by name; hidden ones left out. On the Files pane's worker.
#[expect(
    clippy::disallowed_methods,
    reason = "runs on the Files pane's worker thread, never the UI thread"
)]
pub fn list_dir(dir: &Path) -> Listing {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out: Vec<Entry> =
        rd.filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    return None;
                }
                let path = e.path();
                // Follows symlinks, so a link to a directory lists as one.
                let is_dir = path.is_dir();
                let video =
                    path.extension().and_then(|x| x.to_str()).is_some_and(|x| {
                        VIDEO_EXTENSIONS.contains(&x.to_ascii_lowercase().as_str())
                    }) || crate::reframe::is_project_file(&path);
                (is_dir || video).then_some(Entry {
                    name,
                    path,
                    dir: is_dir,
                })
            })
            .collect();
    out.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.cmp(&b.name)));
    Ok(out)
}

/// What the Files pane asked this pass.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilesAsk {
    /// A file clicked: open it (File ▸ Open).
    Open(PathBuf),
    /// A video's Add: into the open project's bin (M5.6).
    Add(PathBuf),
}

/// The Files pane, in place of a file dialog (section 7.2).
#[derive(Debug)]
pub struct FilesPane {
    dir: Option<PathBuf>,
    listing: Option<Listing>,
    job: Option<Job<(PathBuf, Listing)>>,
    /// Listings given up for a newer one.
    threads: Threads,
    enabled: bool,
    /// Bring the pane's tab forward on the next frame (File, Open…).
    pub focus: bool,
    edit: String,
}

impl FilesPane {
    /// The pane at `dir`, else the home directory. With `enabled` false
    /// it lists nothing (tests that keep off the file system).
    pub fn new(dir: Option<PathBuf>, enabled: bool) -> FilesPane {
        let dir = dir.or_else(|| std::env::var_os("HOME").map(PathBuf::from));
        let mut pane = FilesPane {
            edit: dir
                .as_ref()
                .map(|d| d.display().to_string())
                .unwrap_or_default(),
            dir: None,
            listing: None,
            job: None,
            threads: Threads::default(),
            enabled,
            focus: false,
        };
        if let Some(d) = dir {
            pane.list(d);
        }
        pane
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn pending(&self) -> bool {
        self.job.is_some()
    }

    /// List `dir`, on a worker.
    pub fn list(&mut self, dir: PathBuf) {
        self.edit = dir.display().to_string();
        self.dir = Some(dir.clone());
        self.listing = None;
        if self.enabled {
            let job = Job::spawn("files", move || {
                let l = list_dir(&dir);
                (dir, l)
            });
            if let Some(old) = self.job.replace(job) {
                self.threads.keep(old);
            }
        }
    }

    /// The listings' threads still running, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        if let Some(job) = self.job.take() {
            self.threads.keep(job);
        }
        self.threads.take()
    }

    /// Take a listing the worker finished.
    pub fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        match job.poll() {
            Poll::Pending => {}
            Poll::Done((dir, listing)) => {
                // A listing for a directory left since is dropped.
                if self.dir.as_deref() == Some(dir.as_path()) {
                    self.listing = Some(listing);
                }
                self.job = None;
            }
            Poll::Lost => {
                self.listing = Some(Err("the listing stopped".into()));
                self.job = None;
            }
        }
    }

    /// The pane; returns the file clicked, to open, or a video whose Add
    /// was clicked, offered while `can_add` (a project is open). A video's
    /// row can be dragged onto the bin too (M5.6), carrying a
    /// [`crate::media_bin::FileDrag`].
    pub fn ui(&mut self, ui: &mut egui::Ui, can_add: bool) -> Option<FilesAsk> {
        let mut go: Option<PathBuf> = None;
        ui.horizontal(|ui| {
            let up = self
                .dir
                .as_deref()
                .and_then(Path::parent)
                .map(Path::to_path_buf);
            if ui
                .add_enabled(up.is_some(), egui::Button::new("Up"))
                .on_hover_text("The parent directory")
                .clicked()
            {
                go = up;
            }
            if ui.button("Refresh").on_hover_text("List again").clicked() {
                go = self.dir.clone();
            }
            let r = ui.add(egui::TextEdit::singleline(&mut self.edit).desired_width(f32::INFINITY));
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                go = Some(PathBuf::from(self.edit.trim()));
            }
        });
        ui.separator();
        let mut asked = None;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| match &self.listing {
                None if self.job.is_some() => {
                    ui.spinner();
                }
                None => {
                    ui.weak("Nothing listed");
                }
                Some(Err(e)) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                Some(Ok(entries)) if entries.is_empty() => {
                    ui.weak("No videos or folders here");
                }
                Some(Ok(entries)) => {
                    for e in entries {
                        if e.dir {
                            if ui.selectable_label(false, format!("{}/", e.name)).clicked() {
                                go = Some(e.path.clone());
                            }
                            continue;
                        }
                        let video = !crate::reframe::is_project_file(&e.path);
                        // An LRV plays in its master's place, never as a
                        // media of its own (D80; the M5.6 review's third
                        // finding).
                        let lrv = crate::proxy::lrv_by_name(&e.path);
                        ui.horizontal(|ui| {
                            if video
                                && ui
                                    .add_enabled(can_add && !lrv, egui::Button::new("Add").small())
                                    .on_hover_text(format!("Add {} to the project's bin", e.name))
                                    .on_disabled_hover_text(if lrv {
                                        crate::media_bin::lrv_words(&e.path)
                                    } else {
                                        "Open a video or a project first".to_owned()
                                    })
                                    .clicked()
                            {
                                asked = Some(FilesAsk::Add(e.path.clone()));
                            }
                            let row = ui.selectable_label(false, e.name.clone());
                            if row.clicked() {
                                asked = Some(FilesAsk::Open(e.path.clone()));
                            }
                            if video {
                                row.interact(egui::Sense::drag()).dnd_set_drag_payload(
                                    crate::media_bin::FileDrag(e.path.clone()),
                                );
                            }
                        });
                    }
                }
            });
        if let Some(d) = go {
            self.list(d);
        }
        asked
    }
}

/// What a probe found: its text, the file's lens streams, the report,
/// and what the lookup found of the file's LRV (`crate::proxy::look`).
type Probed = Result<(String, Vec<usize>, Arc<ProbeReport>, crate::proxy::Found), String>;

/// The Info pane's probe of the open file. It also finds a camera's raw
/// file's lenses, which the app opens together (the raw view).
#[derive(Debug, Default)]
pub struct InfoPane {
    path: Option<PathBuf>,
    job: Option<Job<Probed>>,
    /// Probes given up for a newer file's.
    threads: Threads,
    text: Option<Result<String, String>>,
    /// The lens streams of the last probe, with its report and its LRV,
    /// until taken.
    lenses: Option<(PathBuf, Vec<usize>, Arc<ProbeReport>, crate::proxy::Found)>,
}

/// A camera's raw file's lenses: its video streams, two or more, all of
/// the first one's size, by their indices in the file (the X5's `.insv`
/// holds one a lens). Empty for a file of one picture. Cover art (an
/// attached picture) is no lens.
pub fn lenses(report: &ProbeReport) -> Vec<usize> {
    use spherecut_media::probe::StreamKind;
    let video: Vec<_> = report
        .streams
        .iter()
        .filter(|s| {
            s.kind == StreamKind::Video && !s.disposition.iter().any(|d| d == "attached_pic")
        })
        .filter_map(|s| s.video.as_ref().map(|v| (s.index, (v.width, v.height))))
        .collect();
    match video.first() {
        Some((_, size)) if video.len() >= 2 && video.iter().all(|(_, s)| s == size) => {
            video.iter().map(|(i, _)| *i).collect()
        }
        _ => Vec::new(),
    }
}

impl InfoPane {
    /// Probe `path`, on a worker, and look for its LRV there, which the
    /// report then names as `spherecut probe` does (M3 plan 15).
    pub fn open(&mut self, path: &Path) {
        let p = path.to_path_buf();
        self.path = Some(p.clone());
        self.text = None;
        self.lenses = None;
        let job = Job::spawn("probe", move || {
            spherecut_media::probe::probe(&p)
                .map(|mut r| {
                    let found = crate::proxy::look(&mut r, &p);
                    let text = spherecut_media::probe::render_text(&r);
                    let lenses = lenses(&r);
                    (text, lenses, Arc::new(r), found)
                })
                .map_err(|e| e.error.to_string())
        });
        if let Some(old) = self.job.replace(job) {
            self.threads.keep(old);
        }
    }

    /// Forget the file: nothing open.
    pub fn close(&mut self) {
        self.path = None;
        self.text = None;
        self.lenses = None;
        if let Some(job) = self.job.take() {
            self.threads.keep(job);
        }
    }

    /// The probes' threads still running, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        if let Some(job) = self.job.take() {
            self.threads.keep(job);
        }
        self.threads.take()
    }

    pub fn pending(&self) -> bool {
        self.job.is_some()
    }

    pub fn poll(&mut self) {
        let Some(job) = &self.job else { return };
        match job.poll() {
            Poll::Pending => {}
            Poll::Done(t) => {
                self.text = Some(t.map(|(text, lenses, report, found)| {
                    if let Some(p) = &self.path {
                        self.lenses = Some((p.clone(), lenses, report, found));
                    }
                    text
                }));
                self.job = None;
            }
            Poll::Lost => {
                self.text = Some(Err("the probe stopped".into()));
                self.job = None;
            }
        }
    }

    /// The lens streams the last probe found, its file, its report and
    /// its LRV, once.
    pub fn take_lenses(
        &mut self,
    ) -> Option<(PathBuf, Vec<usize>, Arc<ProbeReport>, crate::proxy::Found)> {
        self.lenses.take()
    }
}

pub(crate) fn decode_path(p: &DecodePath) -> String {
    match p {
        DecodePath::Software { threads } => match threads {
            Some(n) => format!("software, {n} threads"),
            None => "software".into(),
        },
        DecodePath::Hardware { kind } => format!("{kind}"),
        DecodePath::FellBack { from, reason } => format!("software, after {from}: {reason}"),
    }
}

fn mark(assumed: bool) -> &'static str {
    if assumed { " (assumed)" } else { "" }
}

/// The colour and mapping of a stream, as the renderer takes them.
pub fn stream_text(info: &VideoStreamInfo) -> String {
    let c = &info.color;
    let a = &c.assumed;
    let mut s = format!(
        "{} {}x{}, {}\n",
        info.codec, info.size.0, info.size.1, info.source_pix_fmt
    );
    s.push_str(&format!(
        "coded: primaries {}, transfer {}, matrix {}, range {}, chroma location {}\n",
        c.codes.primaries, c.codes.transfer, c.codes.matrix, c.codes.range, c.codes.chroma_location
    ));
    s.push_str(&format!(
        "shown as: matrix {:?}{}, range {:?}{}, transfer {:?}{}, primaries {:?}{}, siting {:?}{}\n",
        c.matrix,
        mark(a.matrix),
        c.range,
        mark(a.range),
        c.transfer,
        mark(a.transfer),
        c.primaries,
        mark(a.primaries),
        c.siting,
        mark(a.siting)
    ));
    let m = &info.mapping;
    s.push_str(&format!(
        "mapping: {}, cover {:?}, {:?}{}\n",
        match &m.projection {
            None => "no spherical metadata (shown as equirect)".to_owned(),
            Some(p) => format!("{p:?}"),
        },
        m.cover,
        m.stereo,
        if m.pose_present {
            ", a pose (not applied)"
        } else {
            ""
        }
    ));
    s
}

/// What a projection other than equirect is called in a notice.
fn projection_words(p: &Projection) -> String {
    match p {
        Projection::Equirect { .. } => "equirect".into(),
        Projection::Cubemap { .. } => "a cubemap".into(),
        Projection::Mesh => "a mesh projection".into(),
        Projection::Other { fourcc } => format!("a projection Spherecut doesn't know ({fourcc})"),
    }
}

/// The NotEquirect notice's head once the project treats the file as
/// equirect.
pub const TREATED: &str = "Treated as equirect";

/// The notice of a file the open project treats as equirect though its
/// metadata names projection `p` (M3 plan 18.2).
pub(crate) fn treated_notice(p: &Projection) -> Notice {
    Notice::new(NoticeKind::NotEquirect, Severity::Info, TREATED).impact(format!(
        "its metadata says {}; the project's choice stands, and the file isn't changed",
        projection_words(p)
    ))
}

/// The notice of a file shown flat, its metadata naming projection `p`.
pub(crate) fn flat_notice(p: &Projection) -> Notice {
    Notice::new(
        NoticeKind::NotEquirect,
        Severity::Warning,
        "Not an equirect source",
    )
    .impact(format!(
        "its metadata says {}, so it is shown flat",
        projection_words(p)
    ))
}

/// [`flat_notice`] where the window can treat the file as equirect
/// ([`AppState::mistagged`]), with the button that does.
pub(crate) fn mistagged_notice(p: &Projection) -> Notice {
    let n = flat_notice(p);
    let impact = format!(
        "{}; if it is really a 360 equirect picture, treat it as one",
        n.impact
    );
    n.impact(impact).action(NoticeAction::TreatAsEquirect)
}

/// The notices a stream's info calls for (section 7.8).
pub fn stream_notices(info: &VideoStreamInfo) -> Vec<Notice> {
    use NoticeKind as K;
    let mut v = Vec::new();
    let m = &info.mapping;
    match &m.projection {
        Some(Projection::Equirect { .. }) | None => {}
        Some(p) => v.push(flat_notice(p)),
    }
    if !matches!(m.stereo, StereoMode::Mono) {
        v.push(Notice::new(
            K::Stereo,
            Severity::Info,
            "Stereo 3D: showing the left (or top) eye",
        ));
    }
    if info.color.transfer.is_hdr() || info.color.primaries == Primaries::Bt2020 {
        v.push(
            Notice::new(K::Hdr, Severity::Warning, "HDR or BT.2020 colour")
                .impact("shown as SDR BT.709 until M7's colour pipeline"),
        );
    }
    if m.pose_present {
        v.push(
            Notice::new(K::Pose, Severity::Info, "This file has an sv3d pose")
                .impact("M1 shows the picture as stored, without it"),
        );
    }
    let a = &info.color.assumed;
    if a.any() {
        let fields: Vec<&str> = [
            (a.matrix, "matrix"),
            (a.range, "range"),
            (a.transfer, "transfer"),
            (a.primaries, "primaries"),
            (a.siting, "chroma siting"),
        ]
        .into_iter()
        .filter_map(|(on, n)| on.then_some(n))
        .collect();
        v.push(
            Notice::new(K::ColorAssumed, Severity::Info, "Colour fields assumed")
                .impact(format!("the file doesn't say its {}", fields.join(", "))),
        );
    }
    v
}

pub fn info_ui(s: &mut AppState, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            // The bin's selection, while there is one (M5.6), above the
            // open file's lines, never in their place (the M5.6 review's
            // eighth finding).
            if let Some((name, facts)) = crate::media_bin::info_of(s) {
                ui.horizontal(|ui| {
                    ui.strong(format!("Media: {name}"));
                    if ui
                        .small_button(crate::media_bin::UNSELECT)
                        .on_hover_text("Show only the open file's lines here")
                        .clicked()
                    {
                        s.bin.selected = None;
                    }
                });
                match facts {
                    Some(f) if f.text.is_empty() => {
                        ui.colored_label(ui.visuals().error_fg_color, "The file isn't there");
                    }
                    Some(f) => {
                        ui.monospace(&f.text);
                    }
                    None => {
                        ui.spinner();
                    }
                }
                ui.separator();
            }
            if s.snapshot.streams.is_empty() {
                ui.weak("Nothing open");
                return;
            }
            for (i, st) in s.snapshot.streams.iter().enumerate() {
                ui.strong(format!("Stream {i}"));
                if let Some(c) = &st.choice {
                    ui.label(format!("decoder: {c}"));
                }
                if let Some(d) = &st.decode {
                    ui.label(format!("decoding on: {}", decode_path(d)));
                }
                if let Some(e) = &st.error {
                    ui.colored_label(ui.visuals().error_fg_color, &e.message);
                }
                if let Some(Some(info)) = s.streams.get(i) {
                    ui.monospace(stream_text(info));
                }
            }
            ui.separator();
            match &s.info.text {
                None if s.info.pending() => {
                    ui.spinner();
                }
                None => {}
                Some(Ok(t)) => {
                    ui.monospace(t);
                }
                Some(Err(e)) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
            }
        });
}

pub fn doctor_ui(s: &mut AppState, ui: &mut egui::Ui) {
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            if !s.app_issues.is_empty() {
                ui.strong("Spherecut found");
                for i in &s.app_issues {
                    ui.label(format!("{}: {}", i.what, i.impact));
                    for line in i.fix.lines() {
                        ui.monospace(format!("  {}", line.trim()));
                    }
                }
                ui.separator();
            }
            match &s.doctor {
                DoctorState::Pending(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Checking codecs and hardware…");
                    });
                }
                DoctorState::Lost => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "The checks stopped without a report: run `spherecut doctor` in a terminal",
                    );
                }
                DoctorState::Done(r) => {
                    let text = spherecut_media::doctor::render_text(r);
                    if ui.button("Copy the report").clicked() {
                        ui.ctx().copy_text(text.clone());
                    }
                    ui.monospace(text);
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_listing_has_folders_first_and_only_videos() {
        let root = &std::env::temp_dir().join(format!("spherecut-files-{}", std::process::id()));
        std::fs::create_dir_all(root).unwrap();
        std::fs::create_dir(root.join("b-folder")).unwrap();
        std::fs::create_dir(root.join(".hidden")).unwrap();
        for f in ["z.MP4", "a.mkv", "notes.txt", "c.insv", ".x.mp4"] {
            std::fs::write(root.join(f), b"").unwrap();
        }
        let names: Vec<String> = list_dir(root)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["b-folder", "a.mkv", "c.insv", "z.MP4"]);
        assert!(list_dir(&root.join("missing")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
