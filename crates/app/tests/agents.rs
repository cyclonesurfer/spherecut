//! A project shared with agents (a2-plan sections 6 and 9.5): an agent's
//! step is in the window's Edit menu by the agent's name and the window
//! saves its own on top, which the agent can't undo past; the window's
//! lock refuses an agent's edit until the project closes; a stale history
//! opens fresh, saying so; a project changed on disk isn't saved over,
//! while Save as still works; and an agent's project of a camera's raw
//! file stays open once its lenses do (m3-plan 13.1), while the file
//! opened alone makes no project. An agent's project of a camera's file
//! exports stitched (section 12), and a raw file's lenses held as one
//! picture are refused by what the file holds, in the export's words
//! (`spherecut_export::source`; 13.2).
//!
//! The agent's calls are `spherecut call`'s ([`spherecut_agent::call`]),
//! made from the test's thread between the window's frames. Each test
//! runs on a thread marked as the UI thread, so any wait through
//! `may_block` panics: the window's loads and saves run on workers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::rpc::CallCx;
use spherecut_agent::{Options, Roots, ToolError};
use spherecut_app::SpherecutApp;
use spherecut_app::doc::Doc;
use spherecut_app::notices::NoticeKind;
use spherecut_app::reframe::SETTLE;
use spherecut_app::viewer::{DrawKey, RawShown, ViewerResources};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::file;
use spherecut_export::ExportError;
use spherecut_export::source::{Refusal, refusal};
use spherecut_media::backend::FfmpegBackend;
use spherecut_media::encode::MuxedAs;
use spherecut_media::probe::probe;
use spherecut_synth::Pattern;
use spherecut_synth::media::{self, Codec, Spec};
use spherecut_testkit::control::must_fail;

type H = Harness<'static, SpherecutApp>;

/// A folder of a test's own: a clip, and `trip.spherecut`, the project an
/// agent made of it.
struct Folder {
    dir: PathBuf,
    clip: PathBuf,
    project: PathBuf,
}

impl Folder {
    /// An equirect clip's.
    fn new(name: &str) -> Folder {
        Folder::of(name, |dir| {
            let spec = Spec {
                name: "clip".into(),
                width: 512,
                height: 256,
                frames: 30,
                codec: Codec::H264Lossless,
                spherical: true,
                ..Spec::default()
            };
            media::write(&spec, dir).unwrap()
        })
    }

    /// A camera's raw file's ([`write_lenses`]).
    fn lenses(name: &str) -> Folder {
        Folder::of(name, |dir| write_lenses(dir, "lenses.insv", false))
    }

    /// The clip `write` leaves in the folder, and the agent's project of
    /// it.
    fn of(name: &str, write: impl FnOnce(&Path) -> PathBuf) -> Folder {
        let dir = common::tmp().join(name);
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        let clip = write(&dir);
        let project = dir.join("trip.spherecut");
        let f = Folder { dir, clip, project };
        f.agent(
            "project",
            json!({"file": f.project, "create": {"media": f.clip}}),
        )
        .unwrap();
        f
    }

    /// One call of an agent's, as `spherecut call` makes it, reading and
    /// writing beneath the folder.
    fn agent(&self, tool: &str, args: Value) -> Result<Value, ToolError> {
        let roots = Roots::new(std::slice::from_ref(&self.dir), Some(&self.dir)).unwrap();
        let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
        elsewhere(|| spherecut_agent::call(tool, args, Options::new(roots), &cx).map(|o| o.result))
    }

    /// The agent trims the clip to end at `end`, "20f" for frame 20.
    fn trim(&self, end: &str) -> Result<Value, ToolError> {
        self.trim_with(end, false)
    }

    /// [`Folder::trim`], or its dry run.
    fn trim_with(&self, end: &str, dry_run: bool) -> Result<Value, ToolError> {
        let summary = self
            .agent("project", json!({"file": self.project}))
            .unwrap();
        let clip = summary["clips"][0]["id"].clone();
        self.agent(
            "edit",
            json!({"file": self.project, "dry_run": dry_run,
                   "edits": [{"op": "set_trim", "clip": clip, "end": end}]}),
        )
    }

    fn undo(&self) -> Result<Value, ToolError> {
        self.agent("undo", json!({"file": self.project}))
    }

    /// The project as it is on disk.
    fn on_disk(&self) -> spherecut_core::project::Project {
        elsewhere(|| file::load(&self.project).unwrap())
    }
}

/// `f` run off the window's thread, as another program would: waits on
/// the marked thread panic.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// A camera's raw file in `dir`, named `name`, as small as the probe
/// still takes for one: two video streams of one size, a lens each
/// (`panes::lenses`), the grid's and then the seam pattern's, or the other
/// way round when `swapped`. It is an MP4 whatever its name, as the
/// X5's is, each track in its source's time base, so that the frame lock
/// reads the tables it compares (`mp4::track_timing`), which a Matroska
/// file has none of.
fn write_lenses(dir: &Path, name: &str, swapped: bool) -> PathBuf {
    let lens = |name: &str, pattern| {
        let spec = Spec {
            name: name.into(),
            pattern,
            width: 64,
            height: 64,
            frames: 30,
            codec: Codec::H264Lossless,
            ..Spec::default()
        };
        media::write(&spec, dir).unwrap()
    };
    let a = lens("lens-a", Pattern::Grid);
    let b = lens("lens-b", Pattern::Seam);
    let pair = if swapped { [&b, &a] } else { [&a, &b] };
    spherecut_media::encode::mux_video_streams_as(
        &pair.map(PathBuf::as_path),
        &dir.join(name),
        MuxedAs::Mp4,
    )
    .unwrap()
}

/// What each raw view column last drew.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
fn raw_last(rs: &egui_wgpu::RenderState) -> Vec<Option<RawShown>> {
    let r = rs.renderer.read();
    r.callback_resources
        .get::<ViewerResources>()
        .map_or_else(Vec::new, ViewerResources::raw_last)
}

/// The file's bytes, read off the window's thread.
#[expect(
    clippy::disallowed_methods,
    reason = "the test's read of a file, on a thread of its own"
)]
fn bytes(path: &Path) -> Vec<u8> {
    elsewhere(|| std::fs::read(path).unwrap())
}

/// Another writer (an older build, a text editor) renames the sequence
/// and saves the project, leaving its history as it was.
fn rename(f: &Folder, name: &str) {
    let mut p = f.on_disk();
    let id = p.the_sequence().id.0;
    p.apply(&[spherecut_core::project::Edit::Rename {
        id,
        name: name.into(),
    }])
    .unwrap();
    elsewhere(|| file::save(&p, &f.project).unwrap());
}

/// The app with `path` open, a project or a video, on a marked thread;
/// `before` runs on it first, before its first pass.
fn start(
    gpu: &spherecut_render::Gpu,
    path: &Path,
    before: impl FnOnce(&mut SpherecutApp),
) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![path.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let mut app = SpherecutApp::new(parts);
    before(&mut app);
    let h = common::harness(app, &rs, [960.0, 600.0], 1.0);
    (rs, h)
}

/// The app with `project` open, on a marked thread.
fn open(gpu: &spherecut_render::Gpu, project: &Path) -> (egui_wgpu::RenderState, H) {
    let (rs, mut h) = start(gpu, project, |_| {});
    until(&mut h, "the project to open", |a| {
        let r = &a.state.reframe;
        !r.pending() && r.doc.as_ref().is_some_and(|d| d.path.is_some()) && a.state.shown.is_some()
    });
    (rs, h)
}

fn finish(h: H) {
    drop(h);
    unmark_ui_thread();
}

fn doc(h: &H) -> &Doc {
    h.state().state.reframe.doc.as_ref().expect("a project")
}

fn step(h: &mut H) {
    h.step();
    common::pace(Duration::from_millis(5));
}

fn until(h: &mut H, what: &str, done: impl FnMut(&SpherecutApp) -> bool) {
    common::step_until(h, Duration::from_secs(10), what, done);
}

/// Save, then wait for it to end.
fn save(h: &mut H) {
    h.state_mut().state.save();
    until(h, "the save", |a| !a.state.reframe.saving());
}

/// File ▸ Close, then wait for the project to go.
fn close(h: &mut H) {
    h.state_mut().state.close_project();
    until(h, "the close", |a| {
        a.state.reframe.doc.is_none() && !a.state.reframe.saving()
    });
}

/// The notice of `kind` up, if one is.
fn notice(h: &H, kind: NoticeKind) -> Option<String> {
    h.state()
        .state
        .notices
        .shown()
        .into_iter()
        .find(|n| n.kind == kind)
        .map(|n| format!("{}: {}", n.what, n.impact))
}

/// PLAN's A2 test: an agent's edit, the window opens the project with
/// the agent's step in its Edit menu, makes an edit of its own, saves and
/// closes; the agent can't undo past the window's step, and the file has
/// the window's edit.
#[test]
fn the_window_undoes_an_agents_step_and_the_agent_cant_undo_the_windows() {
    let f = Folder::new("agents-plan");
    f.trim("20f").unwrap();
    let gpu = common::gpu();
    let (_rs, mut h) = open(&gpu, &f.project);
    assert_eq!(
        doc(&h).undo_label().as_deref(),
        Some("Set trim (spherecut call)")
    );
    h.get_by_label("Edit").click();
    step(&mut h);
    step(&mut h);
    h.get_by_label("Undo Set trim (spherecut call) Ctrl+Z");
    h.key_press(Key::Escape);
    step(&mut h);

    h.key_press(Key::M);
    step(&mut h);
    assert_eq!(doc(&h).clip().markers.len(), 1);
    assert!(doc(&h).dirty());
    save(&mut h);
    assert!(!doc(&h).dirty(), "{:?}", notice(&h, NoticeKind::Project));
    close(&mut h);

    let e = f.undo().unwrap_err();
    assert_eq!(e.code, codes::NOT_TOP, "{e:?}");
    let p = f.on_disk();
    assert_eq!(p.the_clip().markers.len(), 1, "the window's marker");
    let twenty = spherecut_core::FrameRate::FPS_30.frame_to_time(20).unwrap();
    assert_eq!(p.the_clip().source.end, twenty, "the agent's trim");

    finish(h);

    // Opened again, the window undoes both, its own and then the agent's.
    let (_rs, mut h) = open(&gpu, &f.project);
    assert_eq!(doc(&h).undo_label().as_deref(), Some("Add marker"));
    h.state_mut().state.undo();
    step(&mut h);
    assert_eq!(
        doc(&h).undo_label().as_deref(),
        Some("Set trim (spherecut call)")
    );
    h.state_mut().state.undo();
    step(&mut h);
    assert_eq!(doc(&h).undo_label(), None);
    assert_eq!(
        doc(&h).clip().source.end,
        f.on_disk().media()[0].video.duration
    );
    finish(h);
}

/// While the window has the project open, an agent's edit is refused,
/// naming the window; once it closes, the edit goes through.
#[test]
fn the_windows_lock_holds_off_an_agents_edit_until_it_closes() {
    let f = Folder::new("agents-lock");
    let gpu = common::gpu();
    let (_rs, mut h) = open(&gpu, &f.project);
    let before = bytes(&f.project);
    let e = f.trim("20f").unwrap_err();
    assert_eq!(e.code, codes::PROJECT_LOCKED, "{e:?}");
    assert!(e.message.contains("Spherecut's window"), "{e:?}");
    // A dry run says what the edit would meet.
    let e = f.trim_with("20f", true).unwrap_err();
    assert_eq!(e.code, codes::PROJECT_LOCKED, "{e:?}");
    assert_eq!(bytes(&f.project), before);
    close(&mut h);
    f.trim("20f").unwrap();
    finish(h);
}

/// A history some other writer left behind opens fresh with a notice; a
/// project changed on disk while open isn't saved over, and Save as
/// still saves the window's changes.
#[test]
fn a_stale_history_opens_fresh_and_a_changed_file_isnt_saved_over() {
    let f = Folder::new("agents-stale");
    f.trim("20f").unwrap();
    // Another writer (an older build, a text editor) saves the project
    // without its history.
    rename(&f, "elsewhere");

    let gpu = common::gpu();
    let (_rs, mut h) = open(&gpu, &f.project);
    let stale = notice(&h, NoticeKind::History).expect("the history's notice");
    assert!(stale.contains("left behind"), "{stale}");
    assert_eq!(doc(&h).undo_label(), None, "a fresh history");

    // Changed on disk while open: the window's save is refused.
    h.key_press(Key::M);
    step(&mut h);
    rename(&f, "theirs");
    let written = bytes(&f.project);
    save(&mut h);
    assert!(doc(&h).dirty(), "not saved");
    let why = notice(&h, NoticeKind::Project).expect("the save's notice");
    assert!(why.contains("changed on disk"), "{why}");
    assert_eq!(bytes(&f.project), written);

    // Save as still works.
    let other = f.dir.join("mine.spherecut");
    h.state_mut().state.save_to(other.clone(), false);
    until(&mut h, "the save as", |a| !a.state.reframe.saving());
    assert_eq!(doc(&h).path.as_deref(), Some(other.as_path()));
    assert!(!doc(&h).dirty());
    assert_eq!(
        elsewhere(|| file::load(&other).unwrap())
            .the_clip()
            .markers
            .len(),
        1
    );
    assert_eq!(bytes(&f.project), written);
    // The old file's lock went with it: an agent edits it now.
    f.trim("10f").unwrap();
    finish(h);
}

/// Step until the player has both lenses open and the viewer has drawn
/// each in its column.
fn until_lenses(h: &mut H, rs: &egui_wgpu::RenderState) {
    until(h, "both lenses open", |a| {
        a.state.snapshot.streams.len() == 2
    });
    until(h, "both columns drawn", |_| {
        let last = raw_last(rs);
        last.len() == 2 && last.iter().all(Option::is_some)
    });
}

/// Whether `key`, the viewer's last painted key, is a camera pair's: two
/// slots of one clip time, from two streams, under a rig.
fn a_pairs_key(key: Option<&DrawKey>) -> Result<(), String> {
    let k = key.ok_or("no key painted")?;
    if k.slots[0] == k.slots[1] {
        return Err(format!("one slot, {}, twice", k.slots[0]));
    }
    if k.frames[0].stream == k.frames[1].stream {
        return Err(format!("one stream, {}, twice", k.frames[0].stream));
    }
    if k.frames[0].time != k.frames[1].time {
        return Err(format!(
            "two clip times, {:?} and {:?}",
            k.frames[0].time, k.frames[1].time
        ));
    }
    if k.rig_rev == 0 {
        return Err("no rig".into());
    }
    Ok(())
}

/// Whether the viewer painted no pair: no projection's key, as when the
/// raw view draws its columns flat, or one stream's.
fn no_pairs_key(key: Option<&DrawKey>) -> Result<(), String> {
    match key {
        Some(k) if a_pairs_key(Some(k)).is_ok() => {
            Err(format!("a pair's key, slots {:?}", k.slots))
        }
        _ => Ok(()),
    }
}

/// The export's refusal of the open project's media in its words of the
/// media's path (`spherecut_export::source`), on the test's own probe of
/// the file, read off the window's thread.
fn refusal_words(h: &H) -> Option<String> {
    let media = doc(h).media().expect("the project's media").clone();
    let report = elsewhere(|| probe(&media.path).unwrap());
    refusal(&media, &report).map(|r| r.message(&media.path))
}

/// The export window opened (Ctrl+E): whether its Start is on, and the
/// refusal's words it shows (each names the media's file first, "{path}
/// is ..." or "{path} holds ..."); its Start clicked, and whether that
/// started an export,
/// which is left to run; then the window closed.
fn export_window(h: &mut H) -> (bool, Vec<String>, bool) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    step(h);
    assert!(h.state().state.export.open);
    let path = doc(h).media().expect("the project's media").path.clone();
    let named = format!("{} ", path.display());
    let on = !h.get_by_label("Start").accesskit_node().is_disabled();
    let words = h
        .query_all_by_label_contains(&named)
        // A label's words are its node's value (AccessKit's
        // `Role::Label`), as kittest reads them.
        .filter_map(|n| n.accesskit_node().value())
        .filter(|w| w.starts_with(&named))
        .collect();
    let started = if on {
        false
    } else {
        h.get_by_label("Start").click();
        step(h);
        h.state().state.export.running()
    };
    h.get_by_label("Close").click();
    step(h);
    (on, words, started)
}

/// An agent's project of a camera's file stays open (m3-plan 13.1), a
/// project like any other. First the plan's case: a copy of
/// `insv_small()`, whose media the agent's `project create` makes a dual
/// fisheye, with the agent's trim: the window opens the project, its pair
/// locked and stitched through a rig, the viewer's painted key a pair's
/// (two slots of one clip time, from two streams, under the rig), with no
/// Lenses notice; its path, name, trim, undo step and lock are kept, so
/// an agent's edit waits for it; the export window's Start is on with no
/// refusal (its export is `an_agent_made_insv_projects_export_is_stitched`'s;
/// m3-plan 12, 13.2); a marker is an edit, and it saves. Then, in the
/// same window, an agent's project of a camera's raw file that names no
/// camera: the window opens it on the clip's one stream, the probe finds
/// the file's two lenses, and they open side by side in the project's raw
/// view, no pair's key painted, with the project, its history, its lock
/// and its notices kept; a zoom there makes no edit, the export window
/// shows `Refusal::SameSizeStreams`'s words of the file, two streams of
/// one size that no stitch is offered for (the M3.11 review's R4; through
/// `spherecut_export::source`, on the test's own probe) with Start off,
/// which starts none, a marker is an edit, and it saves. Controls: that
/// raw file's project isn't stitched; the raw view's key given to the
/// pair's check, and the stitched pair's to the raw view's.
#[test]
fn an_agent_made_insv_project_stays_open() {
    let camera = Folder::of("agents-insv-camera", |dir| {
        let small = common::insv_small();
        let to = dir.join(small.file_name().unwrap());
        std::fs::copy(small, &to).unwrap();
        to
    });
    camera.trim("20f").unwrap();
    let f = Folder::lenses("agents-insv");
    f.trim("20f").unwrap();
    // The file is written again since the agent added it, so the project
    // opens with a notice of its own.
    write_lenses(&f.dir, "lenses.insv", true);
    let other = write_lenses(&f.dir, "other.insv", false);
    // The agent's trim, frame 20 at the project's rate.
    let twenty = |d: &Doc| d.rate().frame_to_time(20).unwrap();
    let gpu = common::gpu();

    // The camera's project, stitched.
    let (rs, mut h) = start(&gpu, &camera.project, |_| {});
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    let stitched_key = common::last_drawn(&rs);
    a_pairs_key(stitched_key.as_ref()).unwrap();
    let s = &h.state().state;
    let d = doc(&h);
    assert_eq!(d.path.as_deref(), Some(camera.project.as_path()));
    assert_eq!(d.name(), "trip.spherecut");
    assert_eq!(
        s.snapshot.path.as_deref(),
        d.media().map(|m| m.path.as_path())
    );
    assert_eq!(d.clip().source.end, twenty(d), "the agent's trim");
    assert_eq!(d.undo_label().as_deref(), Some("Set trim (spherecut call)"));
    assert!(d.rig.is_some(), "no rig");
    assert_eq!(notice(&h, NoticeKind::Lenses), None);
    let e = camera.trim("10f").unwrap_err();
    assert_eq!(e.code, codes::PROJECT_LOCKED, "{e:?}");
    // The export follows the stitched source: Start is on, with no
    // refusal.
    let (on, shown, _) = export_window(&mut h);
    assert!(on && shown.is_empty(), "Start on {on}, {shown:?}");
    // A marker is an edit, and the project saves with it.
    h.key_press(Key::M);
    step(&mut h);
    assert_eq!(doc(&h).undo_label().as_deref(), Some("Add marker"));
    save(&mut h);
    assert!(!doc(&h).dirty(), "{:?}", notice(&h, NoticeKind::Project));
    close(&mut h);
    assert_eq!(camera.on_disk().the_clip().markers.len(), 1);

    // The raw file's project, in the same window.
    h.state_mut().state.open(f.project.clone());
    until(&mut h, "both lenses open", |a| {
        a.state.snapshot.path.as_deref() == Some(f.clip.as_path())
            && a.state.snapshot.streams.len() == 2
    });
    assert!(
        h.state().state.reframe.doc.is_some(),
        "the project was let go when its lenses opened"
    );
    until_lenses(&mut h, &rs);
    let s = &h.state().state;
    assert!(s.raw_view());
    assert_eq!(s.columns(), 2);
    let d = doc(&h);
    assert_eq!(d.path.as_deref(), Some(f.project.as_path()));
    assert_eq!(d.name(), "trip.spherecut");
    assert_eq!(
        s.snapshot.path.as_deref(),
        d.media().map(|m| m.path.as_path())
    );
    assert_eq!(d.clip().source.end, twenty(d), "the agent's trim");
    assert_eq!(d.undo_label().as_deref(), Some("Set trim (spherecut call)"));
    let changed = notice(&h, NoticeKind::MediaChanged).expect("the project's notice");
    assert!(changed.contains("changed since it was added"), "{changed}");
    let lenses = notice(&h, NoticeKind::Lenses).expect("the lenses' notice");
    assert!(lenses.contains("2 lenses side by side"), "{lenses}");
    must_fail("a raw file's project is stitched", s.stitched());
    let raw_key = common::last_drawn(&rs);
    no_pairs_key(raw_key.as_ref()).unwrap();
    must_fail(
        "the raw view's key given to the pair's check",
        a_pairs_key(raw_key.as_ref()),
    );
    must_fail(
        "the stitched pair's key given to the raw view's check",
        no_pairs_key(stitched_key.as_ref()),
    );
    // The window holds the project still: an agent's edit waits for it.
    let e = f.trim("10f").unwrap_err();
    assert_eq!(e.code, codes::PROJECT_LOCKED, "{e:?}");

    // Another camera file's probe, landing now, opens nothing.
    let media = s.snapshot.path.clone();
    h.state_mut().state.info.open(&other);
    until(&mut h, "the other file's probe", |a| {
        !a.state.info.pending()
    });
    for _ in 0..3 {
        step(&mut h);
    }
    let s = &h.state().state;
    assert_eq!(s.snapshot.path, media);
    assert_eq!(s.snapshot.streams.len(), 2);
    assert_eq!(doc(&h).path.as_deref(), Some(f.project.as_path()));

    // The raw view has no view to change: a zoom there is no edit.
    h.key_press(Key::Plus);
    let zoomed = Instant::now();
    while zoomed.elapsed() < SETTLE * 2 {
        step(&mut h);
    }
    assert_eq!(
        doc(&h).undo_label().as_deref(),
        Some("Set trim (spherecut call)")
    );
    assert!(!doc(&h).dirty());
    // The export would render one lens as an equirect: the window says
    // so in the export's words, and Start starts none.
    let words = refusal_words(&h).expect("the raw file's refusal");
    assert_eq!(
        words,
        Refusal::SameSizeStreams { streams: 2 }.message(&f.clip)
    );
    let (on, shown, started) = export_window(&mut h);
    assert!(!on, "Start is on");
    assert_eq!(shown, [words]);
    assert!(!started, "a lens exported as 360");
    assert!(!h.state().state.export.open);
    // A marker is an edit, and the project saves with it.
    h.key_press(Key::M);
    step(&mut h);
    assert_eq!(doc(&h).undo_label().as_deref(), Some("Add marker"));
    save(&mut h);
    assert!(!doc(&h).dirty(), "{:?}", notice(&h, NoticeKind::Project));
    close(&mut h);
    assert_eq!(f.on_disk().the_clip().markers.len(), 1);
    finish(h);
}

/// The control: the same file opened alone opens as its two lenses with
/// no project (a raw view has no view to key, and the file names no
/// camera to stitch), even when the probe lands after the untitled
/// project was made, which goes; it isn't stitched. A fix that never let
/// go of the open project fails here.
#[test]
fn an_insv_opened_alone_opens_its_lenses_without_a_project() {
    let f = Folder::lenses("agents-insv-alone");
    let gpu = common::gpu();
    // The probe is put off until the untitled project is made, as a slow
    // disk's would be.
    let (rs, mut h) = start(&gpu, &f.clip, |app| app.state.info.close());
    until(&mut h, "the untitled project", |a| {
        a.state.reframe.doc.is_some()
    });
    assert_eq!(doc(&h).path, None);
    assert!(!h.state().state.raw_view(), "one picture, projected");
    h.state_mut().state.info.open(&f.clip);
    until_lenses(&mut h, &rs);
    let s = &h.state().state;
    assert!(
        s.reframe.doc.is_none(),
        "the untitled project of a camera's raw file was kept"
    );
    assert!(!s.reframe.pending(), "and none is being made");
    assert!(s.raw_view());
    assert_eq!(s.columns(), 2);
    assert!(!s.stitched());
    assert!(notice(&h, NoticeKind::Lenses).is_some());
    finish(h);
}

/// The export of a camera's raw file whose lenses are held as one picture
/// is refused (m3-plan 13.2) by what the file holds, not by what the
/// viewer has opened of it. With the probe that would open its lenses put
/// off, the file opened alone shows its one stream in an untitled
/// project, and an export of it, started as the smoke run starts its
/// own, is refused in `Refusal::SameSizeStreams`'s words of the file
/// (the M3.11 review's R4; through `spherecut_export::source`, on the
/// test's own probe), which
/// the export's notice carries, with nothing written. A guard that read
/// the viewer's streams lets it through.
#[test]
fn an_insv_s_export_is_refused_before_its_lenses_open() {
    let f = Folder::lenses("agents-insv-export");
    let gpu = common::gpu();
    let (_rs, mut h) = start(&gpu, &f.clip, |app| app.state.info.close());
    until(&mut h, "the untitled project", |a| {
        a.state.reframe.doc.is_some()
    });
    let out = f.dir.join("lens.mp4");
    h.state_mut().state.export_span(out.clone(), None, true);
    assert!(h.state().state.export.running());
    until(&mut h, "the export's start", |a| !a.state.export.running());
    assert_eq!(h.state().state.columns(), 1, "the lenses opened");
    let words = refusal_words(&h).expect("the raw file's refusal");
    assert_eq!(
        words,
        Refusal::SameSizeStreams { streams: 2 }.message(&f.clip)
    );
    match &h.state().state.export.last {
        Some(Err(ExportError::Invalid(why))) => assert_eq!(*why, words),
        other => panic!("not refused as two streams held as one picture: {other:?}"),
    }
    let n = notice(&h, NoticeKind::Export).expect("the export's notice");
    assert!(n.contains(&words), "{n}");
    assert!(!out.exists(), "a lens exported as 360");
    finish(h);
}

/// The control: an equirect project's export gets past that check and
/// runs, until it is cancelled. A guard that refused every file fails
/// here.
#[test]
fn an_equirect_project_s_export_gets_past_the_lens_check() {
    let f = Folder::new("agents-equirect-export");
    let gpu = common::gpu();
    let (_rs, mut h) = open(&gpu, &f.project);
    let out = f.dir.join("view.mp4");
    h.state_mut().state.export_span(out.clone(), None, true);
    until(&mut h, "the export's start", |a| {
        a.state.export.device_used.is_some()
    });
    let s = &h.state().state;
    assert!(
        s.export.running() || matches!(s.export.last, Some(Ok(_))),
        "refused: {:?}",
        s.export.last
    );
    h.state_mut().state.export.cancel();
    until(&mut h, "the export to end", |a| !a.state.export.running());
    assert!(
        matches!(
            h.state().state.export.last,
            Some(Err(ExportError::Cancelled) | Ok(_))
        ),
        "{:?}",
        h.state().state.export.last
    );
    finish(h);
}

/// Whether the window's last export, to `out`, finished and was checked:
/// its report's checks passed, unit (a)'s colour check among them, and
/// its file is there.
fn exported(h: &H, out: &Path) -> Result<(), String> {
    let s = &h.state().state;
    if s.export.running() {
        return Err("the export runs".into());
    }
    let r = match &s.export.last {
        Some(Ok(r)) => r,
        other => return Err(format!("not finished: {other:?}")),
    };
    let names: Vec<&str> = r.checks.iter().map(|c| c.name).collect();
    if !["probe", "frames", "color"]
        .iter()
        .all(|n| names.contains(n))
    {
        return Err(format!("checked {names:?}"));
    }
    if r.output != out || !out.exists() {
        return Err(format!("{} isn't there", out.display()));
    }
    Ok(())
}

/// An agent's project of a camera's file exports stitched (m3-plan 12,
/// 13.2): a copy of `insv_small()`, whose media the agent's `project
/// create` makes a dual fisheye, with the agent's trim to its first
/// twenty frames (as [`an_agent_made_insv_project_stays_open`] trims its
/// camera project), opened and stitched in the window; its export, started
/// as the smoke run starts its own, finishes with its checks passed and
/// its file there. The doctor never answers in a test, so the export runs
/// doctor's decode checks itself. Control: the raw file's project of
/// [`Folder::lenses`] (a file of two lenses naming no camera, which the
/// agent's project holds as one picture) opened next in the same window,
/// whose export is refused by name in `Refusal::SameSizeStreams`'s words
/// of the file (the M3.11 review's R4), given the "finishes and is
/// checked" check.
#[test]
fn an_agent_made_insv_projects_export_is_stitched() {
    let camera = Folder::of("agents-insv-export-stitched", |dir| {
        let small = common::insv_small();
        let to = dir.join(small.file_name().unwrap());
        std::fs::copy(small, &to).unwrap();
        to
    });
    camera.trim("20f").unwrap();
    let f = Folder::lenses("agents-insv-export-raw");
    let gpu = common::gpu();
    let (_rs, mut h) = start(&gpu, &camera.project, |_| {});
    common::until_stitched(&mut h);
    let out = camera.dir.join("stitched.mp4");
    let began = Instant::now();
    h.state_mut().state.export_span(out.clone(), None, true);
    assert!(h.state().state.export.running());
    until(&mut h, "the export to end", |a| !a.state.export.running());
    let took = began.elapsed().as_secs_f64();
    exported(&h, &out).unwrap();
    if let Some(Ok(r)) = &h.state().state.export.last {
        eprintln!(
            "the agent's camera project's export of {} frames: {took:.3} s from its start to \
             its end",
            r.frames
        );
    }

    // Control: the raw file's project, in the same window.
    h.state_mut().state.open(f.project.clone());
    until(&mut h, "the raw file's project", |a| {
        let s = &a.state;
        s.snapshot.path.as_deref() == Some(f.clip.as_path())
            && !s.reframe.pending()
            && s.reframe.doc.as_ref().and_then(|d| d.path.as_deref()) == Some(&f.project)
    });
    let lens = f.dir.join("lens.mp4");
    h.state_mut().state.export_span(lens.clone(), None, true);
    assert!(h.state().state.export.running());
    until(&mut h, "the export's start", |a| !a.state.export.running());
    let words = refusal_words(&h).expect("the raw file's refusal");
    assert_eq!(
        words,
        Refusal::SameSizeStreams { streams: 2 }.message(&f.clip)
    );
    match &h.state().state.export.last {
        Some(Err(ExportError::Invalid(why))) => assert_eq!(*why, words),
        other => panic!("not refused by name: {other:?}"),
    }
    must_fail(
        "the raw file's project's export finishes and is checked",
        exported(&h, &lens),
    );
    finish(h);
}

/// The window's viewer, `h`'s, against the still renderer's picture of
/// the frame it shows at its key's view, with `caps` set, within 1 LSB.
fn viewer_is_still(
    h: &mut H,
    rs: &egui_wgpu::RenderState,
    gpu: &spherecut_render::Gpu,
    caps: Option<&spherecut_core::project::Caps>,
) -> Result<(), String> {
    use spherecut_render::caps::CapsSpec;
    use spherecut_render::{Pixels, StillOptions, StillRenderer};
    let image = h.render().unwrap();
    let key = common::last_drawn(rs).expect("a painted key");
    let rect = h.state().state.viewer_rect.expect("the viewer laid out");
    let vp = egui::epaint::ViewportInPixels::from_points(
        &rect,
        h.ctx.pixels_per_point(),
        [image.width(), image.height()],
    );
    let (w, ht) = (vp.width_px as u32, vp.height_px as u32);
    let cache = h.state().state.player.as_ref().unwrap().cache().clone();
    let time = key.frames[0].time;
    let still = elsewhere(|| {
        let frame = cache.get(0, time).expect("the frame shown is cached");
        let mut r = StillRenderer::new(gpu);
        let spec = caps.map(|c| CapsSpec::new(c, [None, None]).unwrap());
        r.set_caps(gpu, spec.as_ref()).unwrap();
        let opts = StillOptions {
            filter: key.filter,
            ..StillOptions::default()
        };
        r.render(gpu, &*frame, &key.view, (w, ht), &opts).unwrap()
    });
    let Pixels::Rgb8(want) = &still.pixels else {
        panic!("an 8-bit still")
    };
    let mut off = 0usize;
    for y in 0..ht {
        for x in 0..w {
            let p = image
                .get_pixel(vp.left_px as u32 + x, vp.top_px as u32 + y)
                .0;
            let j = ((y * w + x) * 3) as usize;
            if (0..3).any(|c| p[c].abs_diff(want[j + c]) > 1) {
                off += 1;
            }
        }
    }
    if off == 0 {
        Ok(())
    } else {
        Err(format!("{off} of {w}x{ht} pixels more than 1 LSB off"))
    }
}

/// W5 (M3 plan 18.3, 22.1's "Pat sees"): Pat's own path with no window
/// control. The window opens the agent's project, turns its view
/// straight down (an edit), saves and closes; an agent's `edit` sets a
/// nadir fill with `set_caps` on the closed project; the window opens it
/// again: the viewer looking down is the still renderer's picture with
/// the fill, and the window's Undo of the agent's step redraws it
/// without, as the uncapped still.
///
/// Controls: the viewer before the agent's edit is the uncapped still,
/// and not the capped one; with the agent's fill it isn't the uncapped
/// still.
#[test]
fn an_agents_nadir_fill_shows_in_the_window_and_undo_takes_it_away() {
    use spherecut_core::project::{AnyValue, Cap, CapMode, Caps, Edit, Orient};
    let f = Folder::new("agents-caps");
    let caps = Caps {
        nadir: Some(Box::new(Cap {
            mode: CapMode::Fill { ring_deg: 2.0 },
            cap_deg: 20.0,
            edge_deg: 2.0,
            rotation_deg: 0.0,
        })),
        zenith: None,
    };
    let gpu = common::gpu();
    let (rs, mut h) = open(&gpu, &f.project);
    let (key, o) = {
        let first = doc(&h).clip().view.orientation.keys.first().expect("a key");
        let Orient::View(o) = first.value else {
            panic!("the first key is an aim");
        };
        (first.id, o)
    };
    let down = spherecut_app::doc::with_angle(o, 1, -90.0).unwrap();
    assert!(h.state_mut().state.edit(
        "The test's look",
        &[Edit::SetKey {
            key,
            at: None,
            value: Some(AnyValue::Orientation(Orient::View(down))),
            ease: None,
            spin: None,
        }]
    ));
    common::until_shown(&mut h, &rs);
    viewer_is_still(&mut h, &rs, &gpu, None).unwrap();
    must_fail(
        "the viewer before the agent's fill, against the capped still",
        viewer_is_still(&mut h, &rs, &gpu, Some(&caps)),
    );
    save(&mut h);
    close(&mut h);
    finish(h);

    let media = serde_json::to_value(f.on_disk().media()[0].id).unwrap();
    f.agent(
        "edit",
        json!({"file": f.project,
               "edits": [{"op": "set_caps", "media": media, "caps": caps}]}),
    )
    .unwrap();
    let (rs, mut h) = open(&gpu, &f.project);
    assert_eq!(
        doc(&h).undo_label().as_deref(),
        Some("Set caps (spherecut call)")
    );
    until(&mut h, "the agent's fill drawn", |a| {
        !spherecut_app::caps::pending(&a.state)
            && common::last_drawn(&rs).is_some_and(|k| k.caps_rev > 0)
    });
    common::until_shown(&mut h, &rs);
    viewer_is_still(&mut h, &rs, &gpu, Some(&caps)).unwrap();
    must_fail(
        "the agent's fill against the uncapped still",
        viewer_is_still(&mut h, &rs, &gpu, None),
    );
    h.state_mut().state.undo();
    common::until_shown(&mut h, &rs);
    assert_eq!(common::last_drawn(&rs).map(|k| k.caps_rev), Some(0));
    viewer_is_still(&mut h, &rs, &gpu, None).unwrap();
    finish(h);
}

/// What the end-to-end test knows of a camera's file, read off the
/// window's thread before its window opens: its source and its lenses'
/// sides, by track (tests/caps.rs's, which copied tests/stitch.rs's).
fn read_pair(
    path: &Path,
) -> (
    spherecut_core::project::DualFisheye,
    spherecut_sphere::rig::Rig,
) {
    use spherecut_media::backend::{MediaBackend, VideoRequest};
    elsewhere(|| {
        let report = probe(path).unwrap();
        let source =
            spherecut_media::project::camera_source(spherecut_media::Source::path(path), &report)
                .unwrap()
                .expect("a source");
        let side = |t: usize| {
            let request = VideoRequest {
                stream: Some(t),
                ..VideoRequest::default()
            };
            FfmpegBackend::new()
                .open_video(path, &request)
                .unwrap()
                .info()
                .size
                .0
        };
        let tracks = report.camera_file.lenses.as_ref().unwrap().tracks;
        let rig = source.rig(tracks.map(side)).unwrap();
        (source, rig)
    })
}

/// The window's viewer, at `h`'s last painted key, against the still
/// renderer's picture of the same pair (the lenses decoded by the test's
/// own decoder at the key's frames, stitched by `rig` under the key's
/// gains and filter) with `caps`, within 1 LSB in every channel of every
/// pixel; and the still itself. tests/caps.rs's W4 in one function.
fn viewer_is_the_pairs_still(
    h: &mut H,
    rs: &egui_wgpu::RenderState,
    gpu: &spherecut_render::Gpu,
    pair: &Path,
    (source, rig): &(
        spherecut_core::project::DualFisheye,
        spherecut_sphere::rig::Rig,
    ),
    caps: Option<&spherecut_render::caps::CapsSpec>,
) -> (Result<(), String>, spherecut_render::Image) {
    use spherecut_core::StopToken;
    use spherecut_media::backend::{MediaBackend, NextFrame, VideoRequest};
    use spherecut_render::{LensFrame, Pixels, PlaneSource, SourceFrames, StillOptions};
    let image = h.render().unwrap();
    let key = common::last_drawn(rs).expect("a painted key");
    assert_eq!(key.frames[0].time, key.frames[1].time, "one clip time");
    let rect = h.state().state.viewer_rect.expect("the viewer laid out");
    let vp = egui::epaint::ViewportInPixels::from_points(
        &rect,
        h.ctx.pixels_per_point(),
        [image.width(), image.height()],
    );
    let (w, ht) = (vp.width_px as u32, vp.height_px as u32);
    let pts = key.frames.map(|f| f.pts);
    let gains = source.gains.at(key.frames[0].time);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    let still = elsewhere(|| {
        let frames = [0, 1].map(|k| {
            let request = VideoRequest {
                stream: Some(source.tracks[k] as usize),
                ..VideoRequest::default()
            };
            let mut d = FfmpegBackend::new().open_video(pair, &request).unwrap();
            let stop = StopToken::never();
            loop {
                match d.next_frame(&stop).unwrap() {
                    NextFrame::Frame(f) if f.pts == pts[k] => return f,
                    NextFrame::Frame(_) => {}
                    _ => panic!("track {k} ended before pts {}", pts[k]),
                }
            }
        });
        let lenses = SourceFrames::Pair {
            lenses: [0, 1].map(|k| LensFrame {
                frame: &*frames[k],
                from: PlaneSource::Bytes,
            }),
            rig,
            gains,
        };
        let mut r = spherecut_render::StillRenderer::new(gpu);
        r.set_caps(gpu, caps).unwrap();
        r.render_blurred(gpu, lenses, std::slice::from_ref(&key.view), (w, ht), &opts)
            .unwrap()
    });
    let Pixels::Rgb8(want) = &still.pixels else {
        panic!("an 8-bit still")
    };
    let mut off = 0usize;
    let mut first = None;
    for y in 0..ht {
        for x in 0..w {
            let p = image
                .get_pixel(vp.left_px as u32 + x, vp.top_px as u32 + y)
                .0;
            let j = ((y * w + x) * 3) as usize;
            if (0..3).any(|c| p[c].abs_diff(want[j + c]) > 1) {
                off += 1;
                first.get_or_insert((x, y, [p[0], p[1], p[2]]));
            }
        }
    }
    let verdict = match first {
        None => Ok(()),
        Some(f) => Err(format!(
            "{off} of {w}x{ht} pixels more than 1 LSB off, the first {f:?}"
        )),
    };
    (verdict, still)
}

/// Where two stills of one size differ by more than 16 LSB in a channel:
/// with a patch's clear ground, the patch's ink.
fn ink(capped: &spherecut_render::Image, plain: &spherecut_render::Image) -> Vec<bool> {
    use spherecut_render::Pixels;
    let (Pixels::Rgb8(a), Pixels::Rgb8(b)) = (&capped.pixels, &plain.pixels) else {
        panic!("8-bit stills")
    };
    a.chunks(3)
        .zip(b.chunks(3))
        .map(|(p, q)| (0..3).any(|c| p[c].abs_diff(q[c]) > 16))
        .collect()
}

/// Whether the ink `mask` (`w` wide) reads as synth's F upright and
/// unmirrored (`glyph_rgba`: a stem down the left, a bar across the top,
/// a shorter one at the middle, nothing else): over the ink's bounding
/// box, its top seventh is inked across at least four fifths of the box's
/// width, and its bottom seventh only in the box's left third.
fn reads_f_upright(mask: &[bool], w: usize) -> Result<(), String> {
    let at = |i: usize| (i % w, i / w);
    let inked: Vec<(usize, usize)> = (0..mask.len()).filter(|&i| mask[i]).map(at).collect();
    if inked.len() < 50 {
        return Err(format!("{} inked pixels", inked.len()));
    }
    let x0 = inked.iter().map(|p| p.0).min().unwrap();
    let x1 = inked.iter().map(|p| p.0).max().unwrap();
    let y0 = inked.iter().map(|p| p.1).min().unwrap();
    let y1 = inked.iter().map(|p| p.1).max().unwrap();
    let (bw, bh) = (x1 - x0 + 1, y1 - y0 + 1);
    let band = (bh / 7).max(1);
    let span = |ys: std::ops::Range<usize>| {
        let xs: Vec<usize> = inked
            .iter()
            .filter(|p| ys.contains(&p.1))
            .map(|p| p.0)
            .collect();
        (xs.iter().min().copied(), xs.iter().max().copied())
    };
    let (top_l, top_r) = span(y0..y0 + band);
    let (_, bottom_r) = span(y1 + 1 - band..y1 + 1);
    let top_wide = top_r
        .zip(top_l)
        .is_some_and(|(r, l)| 5 * (r - l + 1) >= 4 * bw);
    let bottom_left = bottom_r.is_some_and(|r| 3 * (r - x0 + 1) <= bw);
    if top_wide && bottom_left {
        eprintln!(
            "F upright: box {bw}x{bh} at ({x0}, {y0}), top band {top_l:?}..{top_r:?}, bottom \
             band's right {bottom_r:?}"
        );
        Ok(())
    } else {
        Err(format!(
            "box {bw}x{bh} at ({x0}, {y0}): top band {top_l:?}..{top_r:?}, bottom band's right {bottom_r:?}"
        ))
    }
}

/// `mask` (`w` wide) flipped top to bottom, or left to right.
fn flipped(mask: &[bool], w: usize, left_right: bool) -> Vec<bool> {
    let h = mask.len() / w;
    (0..mask.len())
        .map(|i| {
            let (x, y) = (i % w, i / w);
            if left_right {
                mask[y * w + (w - 1 - x)]
            } else {
                mask[(h - 1 - y) * w + x]
            }
        })
        .collect()
}

/// The view's first orientation key turned to `pitch_deg`, its yaw and
/// roll kept, as one edit of the window's; then until it is shown.
fn look_at(h: &mut H, rs: &egui_wgpu::RenderState, pitch_deg: f64) {
    use spherecut_core::project::{AnyValue, Edit, Orient};
    let (key, o) = {
        let first = doc(h).clip().view.orientation.keys.first().expect("a key");
        let Orient::View(o) = first.value else {
            panic!("the first key is an aim");
        };
        (first.id, o)
    };
    let turned = spherecut_app::doc::with_angle(o, 1, pitch_deg).unwrap();
    assert!(h.state_mut().state.edit(
        "The test's look",
        &[Edit::SetKey {
            key,
            at: None,
            value: Some(AnyValue::Orientation(Orient::View(turned))),
            ease: None,
            spin: None,
        }]
    ));
    common::until_shown(h, rs);
}

/// M3.20's end to end test (M3 plan 22.1's "Pat sees the tripod hidden
/// by a fill or a logo", on Pat's own path with no window control):
/// synth's X5-like `.insv` and a glyph PNG beneath the agent's root, the
/// agent's project of it. The window opens the project stitched, turns
/// its view straight down, saves and closes. The agent's `set_caps` on
/// the closed project gives the nadir the PNG as a patch with no
/// fingerprint, by its path beneath the root, and the zenith a fill: the
/// server fills the fingerprint from the file it opened, and the save
/// writes the patch's path relative to the project's folder. The window
/// opens the project again (core's load resolves the path), its caps job
/// reads the PNG with render's loader, and the viewer looking down is the
/// still renderer's capped pair within 1 LSB, the PNG's F upright and
/// unmirrored, its bar toward forward at the view's top; looking up, the
/// zenith's fill is the capped still's. The window's Undo of its look and
/// of the agent's step takes both caps away. With the PNG moved away
/// after the save, the project opens with the CapPatch notice of the
/// nadir and the nadir uncapped.
///
/// Controls: the viewer before the agent's edit, and after the Undo, is
/// the uncapped still and not the capped one; the capped viewer at each
/// pole isn't the uncapped still; the F's check fails on the ink flipped
/// top to bottom and left to right.
#[test]
fn an_agents_patch_on_a_camera_pair_shows_in_the_window_end_to_end() {
    use spherecut_core::project::CapMode;
    use spherecut_render::caps::{CapsSpec, patch_png};
    let began = Instant::now();
    let f = Folder::of("agents-caps-e2e", |dir| {
        let small = common::insv_small();
        let to = dir.join(small.file_name().unwrap());
        std::fs::copy(small, &to).unwrap();
        to
    });
    let logo = f.dir.join("logos").join("glyph.png");
    let png = patch_png(64, 64, &spherecut_synth::glyph_rgba(64)).unwrap();
    elsewhere(|| {
        std::fs::create_dir_all(logo.parent().unwrap()).unwrap();
        std::fs::write(&logo, &png).unwrap();
    });
    let pair = read_pair(&f.clip);
    let gpu = common::gpu();

    // The window turns the view down; uncapped.
    let (rs, mut h) = open(&gpu, &f.project);
    common::until_stitched(&mut h);
    look_at(&mut h, &rs, -90.0);
    let (before, _) = viewer_is_the_pairs_still(&mut h, &rs, &gpu, &f.clip, &pair, None);
    before.unwrap();
    save(&mut h);
    close(&mut h);
    finish(h);

    // The agent's caps on the closed project: the patch by its path
    // beneath the root, with no fingerprint.
    let media = serde_json::to_value(f.on_disk().media()[0].id).unwrap();
    f.agent(
        "edit",
        json!({"file": f.project, "edits": [
            {"op": "set_caps", "media": media, "caps": {
                "nadir": {"mode": {"kind": "patch", "path": logo},
                          "cap_deg": 20, "edge_deg": 2, "rotation_deg": 0},
                "zenith": {"mode": {"kind": "fill", "ring_deg": 2},
                           "cap_deg": 20, "edge_deg": 2, "rotation_deg": 0}}},
        ]}),
    )
    .unwrap();
    let text = String::from_utf8(bytes(&f.project)).unwrap();
    assert!(
        text.contains("\"logos/glyph.png\""),
        "the patch saved relative: {text}"
    );
    assert!(
        !text.contains(&logo.display().to_string()),
        "an absolute patch path saved"
    );
    let caps = f.on_disk().media()[0].caps.clone();
    let Some(CapMode::Patch { path, fingerprint }) = caps.nadir.as_ref().map(|c| &c.mode) else {
        panic!("no nadir patch: {caps:?}")
    };
    assert_eq!(path, &logo, "the saved path read back");
    assert_eq!(
        fingerprint.bytes,
        png.len() as u64,
        "the server's fingerprint"
    );
    let spec = elsewhere(|| CapsSpec::load(&caps, |_, p| p.to_path_buf()).unwrap());

    // The window again: the agent's caps drawn.
    let (rs, mut h) = open(&gpu, &f.project);
    assert_eq!(
        doc(&h).undo_label().as_deref(),
        Some("Set caps (spherecut call)")
    );
    common::until_stitched(&mut h);
    until(&mut h, "the agent's caps drawn", |a| {
        !spherecut_app::caps::pending(&a.state)
            && common::last_drawn(&rs).is_some_and(|k| k.caps_rev > 0)
    });
    common::until_shown(&mut h, &rs);
    assert_eq!(notice(&h, NoticeKind::CapPatch), None);
    let (down, capped) = viewer_is_the_pairs_still(&mut h, &rs, &gpu, &f.clip, &pair, Some(&spec));
    down.unwrap();
    let (plain_down, plain) = viewer_is_the_pairs_still(&mut h, &rs, &gpu, &f.clip, &pair, None);
    must_fail("the patched nadir against the uncapped still", plain_down);
    let w = capped.width as usize;
    let mask = ink(&capped, &plain);
    reads_f_upright(&mask, w).unwrap();
    for lr in [false, true] {
        must_fail(
            &format!("the ink flipped (left to right {lr}) read as F upright"),
            reads_f_upright(&flipped(&mask, w, lr), w),
        );
    }
    look_at(&mut h, &rs, 90.0);
    let (up, _) = viewer_is_the_pairs_still(&mut h, &rs, &gpu, &f.clip, &pair, Some(&spec));
    up.unwrap();
    let (plain_up, _) = viewer_is_the_pairs_still(&mut h, &rs, &gpu, &f.clip, &pair, None);
    must_fail("the zenith's fill against the uncapped still", plain_up);

    // Undo: the look, then the agent's step.
    h.state_mut().state.undo();
    common::until_shown(&mut h, &rs);
    h.state_mut().state.undo();
    common::until_shown(&mut h, &rs);
    assert_eq!(common::last_drawn(&rs).map(|k| k.caps_rev), Some(0));
    let (undone, _) = viewer_is_the_pairs_still(&mut h, &rs, &gpu, &f.clip, &pair, None);
    undone.unwrap();
    let (undone_capped, _) =
        viewer_is_the_pairs_still(&mut h, &rs, &gpu, &f.clip, &pair, Some(&spec));
    must_fail("the undone caps against the capped still", undone_capped);
    h.state_mut().state.close_project();
    h.state_mut().state.answer_confirm(false);
    until(&mut h, "the close", |a| {
        a.state.reframe.doc.is_none() && !a.state.reframe.saving()
    });
    finish(h);

    // The PNG moved away after the save: the notice, the nadir uncapped.
    let moved = f.dir.join("logos").join("moved.png");
    elsewhere(|| std::fs::rename(&logo, &moved).unwrap());
    let (rs, mut h) = open(&gpu, &f.project);
    common::until_stitched(&mut h);
    until(&mut h, "the caps job's answer", |a| {
        !spherecut_app::caps::pending(&a.state)
            && a.state.notices.get(&NoticeKind::CapPatch).is_some()
    });
    common::until_shown(&mut h, &rs);
    let words = notice(&h, NoticeKind::CapPatch).expect("the CapPatch notice");
    assert!(
        words.contains("nadir") && !words.contains("zenith"),
        "{words}"
    );
    let (gone, _) = viewer_is_the_pairs_still(&mut h, &rs, &gpu, &f.clip, &pair, None);
    gone.unwrap();
    finish(h);
    eprintln!(
        "an_agents_patch_on_a_camera_pair_shows_in_the_window_end_to_end: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}
