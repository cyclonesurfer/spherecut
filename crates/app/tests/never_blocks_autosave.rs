//! Autosave, recovery and relinking never hold the UI thread (m5-plan 7,
//! D129; M5.8): a window over FFmpeg's backend with the harness thread
//! marked so that any wait through `may_block` panics. A project of two
//! clips whose files moved, with a crash's copy beside it, is offered on
//! open (the copy read on the load job) and recovered; its changes are
//! autosaved after the moved interval and on focus loss (the writes on
//! the autosave worker); one clip is relinked (the probe on a job) and
//! the other found in its folder (the search on a job) and relinked too;
//! and an untitled project's copy a crash left is listed at start and
//! recovered (the listing and the read on jobs), each step within
//! tests/never_blocks.rs's bound.
//!
//! In a test binary of its own, as the other never_blocks tests are, so
//! that no other test's work shares its steps' time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::SpherecutApp;
use spherecut_app::autosave::INTERVAL;
use spherecut_app::notices::NoticeKind;
use spherecut_app::recover::{RECOVER, RECOVER_FROM};
use spherecut_app::relink::{RELINK_BUTTON, RELINK_FOUND, RELINK_ITEM, RELINK_PATH};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::autosave::{Base, now_ms};
use spherecut_core::project::{
    By, Clip, ClipAudio, ClipId, Edit, History, INITIAL_VIEW, Origin, Project, ProjectFolder, Range,
};
use spherecut_core::{FrameRate, Time};
use spherecut_media::backend::FfmpegBackend;
use spherecut_synth::Pattern;
use spherecut_synth::media::{self, Spec};

type H = Harness<'static, SpherecutApp>;

/// The most a step may take, less the longest any thread waited to run
/// meanwhile: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// One step, within [`STEP`], paced as a display would.
fn step(h: &mut H, what: &str) {
    let stepped = common::timed_step(h);
    assert!(stepped.took() < STEP, "{what}: a step took {stepped}");
    common::pace(FRAME);
}

/// Steps within [`STEP`] until `done`, at most 20 s.
fn until(h: &mut H, what: &str, done: impl Fn(&H) -> bool) {
    let began = Instant::now();
    while !done(h) {
        step(h, what);
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{what}: not within 20 s"
        );
    }
}

fn at(n: i64) -> Time {
    FrameRate::FPS_30.frame_to_time(n).unwrap()
}

/// `p` renamed `name` as the user's step, in `h`.
fn rename(p: &mut Project, h: &mut History, name: &str) {
    let id = p.the_sequence().id.0;
    h.record(
        p,
        "Rename",
        Origin::User,
        &[Edit::Rename {
            id,
            name: name.into(),
        }],
    )
    .unwrap();
}

/// What the window reads, written before the thread is marked: in `dir`,
/// two small clips in `old/` made a project's sequence, a crash's copy
/// of it beside it, the clips then moved to `new/`; and in `root`, an
/// untitled project's copy a crash left.
fn files(dir: &Path, root: &Path) -> PathBuf {
    let old = dir.join("old");
    std::fs::create_dir_all(&old).unwrap();
    let clip = |name: &str, pattern| {
        media::write(
            &Spec {
                name: name.into(),
                pattern,
                width: 256,
                height: 128,
                frames: 12,
                spherical: true,
                ..Spec::default()
            },
            &old,
        )
        .unwrap()
    };
    let (a, b) = (clip("a", Pattern::Grid), clip("b", Pattern::Seam));
    let backend = FfmpegBackend::new();
    let entry = |p: &Path| spherecut_app::media_bin::media_of(&backend, p).unwrap();
    let mut p = Project::untitled(entry(&a), INITIAL_VIEW).unwrap();
    p.apply(&[Edit::AddMedia { media: entry(&b) }]).unwrap();
    let v1 = p.the_sequence().tracks[0].id;
    let b_id = p.media()[1].id;
    p.apply(&[Edit::AddClip {
        track: v1,
        clip: Clip {
            id: ClipId::NEW,
            media: b_id,
            source: Range {
                start: at(0),
                end: at(12),
            },
            at: at(12),
            markers: Vec::new(),
            view: INITIAL_VIEW.anim(Time::ZERO),
            link: None,
            audio: ClipAudio::ON,
        },
    }])
    .unwrap();
    let name = OsStr::new("trip.spherecut");
    let folder = ProjectFolder::open(dir).unwrap();
    folder.create(name, &p, &History::new()).unwrap();
    // The crash's copy, over the file as it is.
    let lock = folder.lock(name, By::Gui, Duration::ZERO).unwrap();
    let loaded = folder.load(name).unwrap();
    let base = Base::of(&loaded.identity, loaded.project.revision());
    let mut copy = loaded.project;
    let mut history = History::new();
    rename(&mut copy, &mut history, "Crashed");
    folder
        .write_autosave(
            name,
            &copy,
            &history,
            Some(&base),
            now_ms() - 120_000,
            &lock,
        )
        .unwrap();
    drop(lock);
    std::fs::rename(&old, dir.join("new")).unwrap();
    // An untitled project's copy, its window gone.
    std::fs::create_dir_all(root).unwrap();
    let untitled = ProjectFolder::open(root).unwrap();
    let left = OsStr::new("untitled-1-0-0.spherecut");
    let lock = untitled.lock(left, By::Gui, Duration::ZERO).unwrap();
    let mut q = Project::untitled(entry(&dir.join("new/a.mp4")), INITIAL_VIEW).unwrap();
    let mut qh = History::new();
    rename(&mut q, &mut qh, "Left");
    untitled
        .write_autosave(left, &q, &qh, None, now_ms() - 60_000, &lock)
        .unwrap();
    drop(lock);
    dir.join(name)
}

/// `text` typed into the Relink window's path field and Relink pressed.
fn relink_to(h: &mut H, text: &Path) {
    until(h, "the relink window", |h| {
        h.query_by_role_and_label(Role::TextInput, RELINK_PATH)
            .is_some()
    });
    h.get_by_role_and_label(Role::TextInput, RELINK_PATH)
        .focus();
    step(h, "the field focused");
    h.get_by_role_and_label(Role::TextInput, RELINK_PATH)
        .type_text(&text.display().to_string());
    step(h, "typed");
    h.get_by_role_and_label(Role::Button, RELINK_BUTTON).click();
    step(h, "relink asked");
}

/// The open project's sequence's name.
fn named(h: &H) -> String {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .map(|d| d.project.the_sequence().name.clone())
        .unwrap_or_default()
}

/// The revision of the copy beside the project at `path`, read on a
/// thread of its own, since the test's is marked.
#[expect(
    clippy::disallowed_methods,
    reason = "a test reads the copy on a thread of its own and waits for it, between steps"
)]
fn copied_revision(path: &Path) -> Option<u64> {
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        let (folder, name) = ProjectFolder::of_file(&path).unwrap();
        folder
            .read_autosave(&name)
            .unwrap()
            .map(|a| a.project.revision())
    })
    .join()
    .unwrap()
}

#[test]
fn autosave_recovery_and_relinking_never_hold_the_ui_thread() {
    let dir = common::tmp().join("nb-autosave");
    let _ = std::fs::remove_dir_all(&dir);
    let root = dir.join("config-autosave");
    let path = files(&dir, &root);
    let side = dir.join(".trip.spherecut.autosave");
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![path.clone()];
    let mut app = SpherecutApp::new(parts);
    app.state.autosave.root = Some(root.clone());

    mark_ui_thread_with(OnBlock::Panic);
    let mut h = common::harness(app, &rs, [640.0, 400.0], 1.0);
    // The copy read on the load job and offered; the untitled copy
    // listed on its job.
    until(&mut h, "the offer and the list", |h| {
        h.state().state.recover.offered() && h.state().state.recover.left().is_some()
    });
    assert_eq!(h.state().state.recover.left().unwrap().len(), 1);
    step(&mut h, "the offer drawn");
    h.get_by_label(&format!("{RECOVER_FROM} 2 minutes ago"))
        .click();
    step(&mut h, "recovered");
    assert_eq!(named(&h), "Crashed");

    // Autosaved after the moved interval, then on focus loss, the writes
    // on the worker.
    until(&mut h, "the copy due", |h| {
        h.state().state.autosave.due().is_some()
    });
    h.state_mut().state.autosave.ahead += INTERVAL + Duration::from_secs(1);
    until(&mut h, "the copy after the interval", |h| {
        !h.state().state.autosave.pending() && h.state().state.autosave.due().is_none()
    });
    {
        let doc = h.state_mut().state.reframe.doc.as_mut().unwrap();
        let id = doc.project.the_sequence().id.0;
        doc.record(
            "Rename",
            &[Edit::Rename {
                id,
                name: "Again".into(),
            }],
        )
        .unwrap();
    }
    let input = h.input_mut();
    input.focused = false;
    input.events.push(egui::Event::WindowFocused(false));
    step(&mut h, "the focus lost");
    let input = h.input_mut();
    input.focused = true;
    input.events.push(egui::Event::WindowFocused(true));
    // The copy is the one of the change since the interval's (the M5.8
    // review's sixteenth nit: the interval's copy was there already).
    let again = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .revision();
    until(&mut h, "the copy on focus loss", |h| {
        !h.state().state.autosave.pending()
    });
    assert!(side.exists());
    assert_eq!(copied_revision(&path), Some(again));

    // One clip relinked, the other found beside it.
    until(&mut h, "the offline clip", |h| {
        h.state()
            .state
            .notices
            .get(&NoticeKind::MediaOffline)
            .is_some()
    });
    step(&mut h, "the notice drawn");
    h.get_by_label(RELINK_ITEM).click();
    step(&mut h, "the relink window");
    let asked = h.state().state.relink.open_for().unwrap();
    let name = {
        let doc = h.state().state.reframe.doc.as_ref().unwrap();
        let m = doc.project.media_by_id(asked).unwrap();
        m.path.file_name().unwrap().to_owned()
    };
    relink_to(&mut h, &dir.join("new").join(&name));
    until(&mut h, "the folder searched", |h| {
        !h.state().state.relink.found().is_empty()
    });
    step(&mut h, "the finds drawn");
    h.get_by_label(RELINK_FOUND).click();
    step(&mut h, "the finds relinked");
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert!(
        doc.project
            .media()
            .iter()
            .all(|m| m.path.starts_with(dir.join("new")))
    );

    // The untitled copy recovered from the Recover window, the open
    // project's changes let go.
    spherecut_app::recover::open_window(&mut h.state_mut().state);
    until(&mut h, "the list again", |h| {
        !h.state().state.recover.pending()
    });
    step(&mut h, "the window drawn");
    h.get_by_label(RECOVER).click();
    until(&mut h, "Save changes?", |h| {
        h.query_by_label("Don't save").is_some()
    });
    h.get_by_label("Don't save").click();
    until(&mut h, "the untitled project", |h| named(h) == "Left");
    assert!(h.state().state.reframe.doc.as_ref().unwrap().path.is_none());

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}
