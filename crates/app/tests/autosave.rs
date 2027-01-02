//! Autosave and recovery in the window (m5-plan 7, D129; M5.8): the
//! open project's unsaved changes copied beside its file after the
//! interval and when the window loses the focus, the project file left
//! alone, the copy removed by Save and a clean exit, an untitled
//! project's copy in the config folder, and a write that fails said once
//! and tried again.
//!
//! The autosave's clock is moved by the test (`Autosaver::ahead`), never
//! waited for.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use egui_kittest::Harness;
use spherecut_app::SpherecutApp;
use spherecut_app::autosave::INTERVAL;
use spherecut_app::notices::NoticeKind;
use spherecut_core::project::{Edit, History, INITIAL_VIEW, Project, ProjectFolder};
use spherecut_media::backend::FfmpegBackend;
use spherecut_testkit::control::must_fail;

type H = Harness<'static, SpherecutApp>;

const WAIT: Duration = Duration::from_secs(20);

/// A fresh folder of this binary's, named `tag`.
fn folder(tag: &str) -> PathBuf {
    let d = common::tmp().join(tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A project of the grid clip saved as `trip.spherecut` in `dir`, as the
/// window would have saved it.
fn project_file(dir: &Path) -> PathBuf {
    let media =
        spherecut_app::media_bin::media_of(&FfmpegBackend::new(), common::grid_clip()).unwrap();
    let project = Project::untitled(media, INITIAL_VIEW).unwrap();
    ProjectFolder::open(dir)
        .unwrap()
        .create(OsStr::new("trip.spherecut"), &project, &History::new())
        .unwrap();
    dir.join("trip.spherecut")
}

/// A window on `open`, its harness small, as the other window tests
/// draw theirs.
fn window(open: &Path) -> H {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![open.to_path_buf()];
    common::harness(SpherecutApp::new(parts), &rs, [640.0, 400.0], 1.0)
}

/// The open project renamed `name`, one step.
fn rename(h: &mut H, name: &str) {
    let doc = h.state_mut().state.reframe.doc.as_mut().unwrap();
    let id = doc.project.the_sequence().id.0;
    doc.record(
        "Rename",
        &[Edit::Rename {
            id,
            name: name.into(),
        }],
    )
    .unwrap();
}

/// The open project's revision.
fn revision(h: &H) -> u64 {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .revision()
}

/// The autosave's clock moved on by `by`.
fn ahead(h: &mut H, by: Duration) {
    h.state_mut().state.autosave.ahead += by;
}

/// The focus lost, as the window's system would say it, for a pass.
fn lose_focus(h: &mut H) {
    let input = h.input_mut();
    input.focused = false;
    input.events.push(egui::Event::WindowFocused(false));
    h.step();
    let input = h.input_mut();
    input.focused = true;
    input.events.push(egui::Event::WindowFocused(true));
}

/// The autosave beside the project at `path`, read as the next open
/// reads it.
fn beside(path: &Path) -> Option<spherecut_core::project::autosave::Autosave> {
    let (folder, name) = ProjectFolder::of_file(path).unwrap();
    folder.read_autosave(&name).unwrap()
}

/// Step until nothing the autosave sent is on its way.
fn settle(h: &mut H) {
    common::step_until(h, WAIT, "the autosave's ops", |a| {
        !a.state.autosave.pending()
    });
}

/// The file at `path`'s bytes.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of a file, between steps"
)]
fn bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

/// A clean exit, as `on_exit` makes it: the jobs' threads taken and
/// joined, as `run` joins them after the event loop.
#[expect(
    clippy::disallowed_methods,
    reason = "a test joins the threads a clean exit leaves, as run does"
)]
fn exit(h: &mut H) {
    for t in h.state_mut().take_threads() {
        t.join().unwrap();
    }
}

/// A dirty project's copy is written after the interval, by the moved
/// clock, and at once when the window loses the focus, beside its file,
/// which is left byte for byte as it was; the copy holds the project and
/// the history. Save removes the copy; changes after it are copied again,
/// and a clean exit removes that copy. Control: with the clock not moved,
/// nothing is copied before the interval.
#[test]
fn changes_are_copied_after_the_interval_and_on_focus_loss() {
    let dir = folder("autosave-beside");
    let path = project_file(&dir);
    let before = bytes(&path);
    let side = dir.join(".trip.spherecut.autosave");
    let mut h = window(&path);
    common::step_until(&mut h, WAIT, "the project", |a| {
        a.state
            .reframe
            .doc
            .as_ref()
            .is_some_and(|d| d.path.is_some())
    });
    rename(&mut h, "One");
    for _ in 0..5 {
        h.step();
    }
    settle(&mut h);
    must_fail("a copy before the interval", side.exists());
    ahead(&mut h, INTERVAL + Duration::from_secs(1));
    common::step_until(&mut h, WAIT, "the copy", |_| side.exists());
    settle(&mut h);
    let copy = beside(&path).unwrap();
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert_eq!(copy.project, doc.project);
    assert_eq!(copy.history, doc.history);
    assert_eq!(bytes(&path), before, "the project file");

    // A change, and the focus lost: copied at once.
    rename(&mut h, "Two");
    lose_focus(&mut h);
    let r = revision(&h);
    common::step_until(&mut h, WAIT, "the copy on focus loss", |_| {
        beside(&path).is_some_and(|a| a.project.revision() == r)
    });
    assert_eq!(bytes(&path), before, "the project file");

    // Save removes it.
    h.state_mut().state.save();
    common::step_until(&mut h, WAIT, "the save", |a| {
        !a.state.reframe.saving() && !a.state.reframe.doc.as_ref().unwrap().dirty()
    });
    settle(&mut h);
    assert!(!side.exists(), "the copy after Save");
    assert_ne!(bytes(&path), before, "saved");

    // Changed again and copied, then a clean exit.
    rename(&mut h, "Three");
    lose_focus(&mut h);
    common::step_until(&mut h, WAIT, "the copy after Save", |_| side.exists());
    settle(&mut h);
    exit(&mut h);
    assert!(!side.exists(), "the copy after a clean exit");
}

/// An untitled project's copy goes in the config folder's `autosave/`,
/// under its own name and a lock the window holds; a write that fails (a
/// file where the folder goes, since this box's tests run as root, which
/// a read-only folder doesn't stop) puts up one notice and is tried
/// again at the next interval, failing again without a second notice,
/// and succeeds once the folder can be made, taking the notice down.
/// Control: with no folder for untitled projects, nothing is written.
#[test]
fn an_untitled_copy_goes_to_the_config_folder_and_a_failure_is_said_once() {
    let dir = folder("autosave-untitled");
    let blocker = dir.join("config");
    std::fs::write(&blocker, "a file where a folder goes").unwrap();
    let root = blocker.join("autosave");
    let mut h = window(common::grid_clip());
    common::until_project(&mut h);
    rename(&mut h, "Untitled one");
    lose_focus(&mut h);
    settle(&mut h);
    must_fail(
        "a copy with no folder for untitled projects",
        h.state().state.autosave.untitled().is_some(),
    );

    h.state_mut().state.autosave.root = Some(root.clone());
    rename(&mut h, "Untitled two");
    lose_focus(&mut h);
    settle(&mut h);
    let notice = h
        .state()
        .state
        .notices
        .get(&NoticeKind::Autosave)
        .cloned()
        .expect("the failure's notice");
    assert!(notice.what.contains("can't be autosaved"), "{notice:?}");
    // Taken down by hand: a second failure mustn't put it up again.
    h.state_mut()
        .state
        .notices
        .retain(|k| *k != NoticeKind::Autosave);
    ahead(&mut h, INTERVAL + Duration::from_secs(1));
    h.step();
    settle(&mut h);
    assert!(
        h.state().state.notices.get(&NoticeKind::Autosave).is_none(),
        "a second notice"
    );
    // The folder can be made now: the next interval writes it.
    std::fs::remove_file(&blocker).unwrap();
    h.state_mut().state.notices.push(notice.clone());
    ahead(&mut h, INTERVAL + Duration::from_secs(1));
    let name = h.state().state.autosave.untitled().unwrap().to_owned();
    let side = root.join(format!(".{}.autosave", name.to_string_lossy()));
    common::step_until(&mut h, WAIT, "the untitled copy", |_| side.exists());
    settle(&mut h);
    assert!(
        h.state().state.notices.get(&NoticeKind::Autosave).is_none(),
        "the failure's notice after a copy"
    );
    let folder = ProjectFolder::open(&root).unwrap();
    let copy = folder.read_autosave(&name).unwrap().unwrap();
    assert_eq!(copy.base, None);
    assert_eq!(
        copy.project,
        h.state().state.reframe.doc.as_ref().unwrap().project
    );
    // The window holds its lock.
    assert!(folder.holder(&name).unwrap().is_some());
    // A clean exit removes it and its lock file.
    exit(&mut h);
    assert!(!side.exists());
    assert!(folder.autosaved().unwrap().is_empty());
    assert!(
        !root
            .join(format!(".{}.lock", name.to_string_lossy()))
            .exists()
    );
}
