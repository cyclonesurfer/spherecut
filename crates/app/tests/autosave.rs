//! Autosave and recovery in the window (m5-plan 7, D129; M5.8): the
//! open project's unsaved changes copied beside its file after the
//! interval and when the window loses the focus, the project file left
//! alone, the copy removed by Save and a clean exit, an untitled
//! project's copy in the config folder, and a write that fails said once
//! and tried again; a crash's copy offered back as the project opens,
//! recovered with its undo steps or discarded, another project's or an
//! older one not offered, and untitled projects' copies listed at start;
//! and an offline media relinked (M5.8's part 3), the one clip's player
//! and the sequence's playing it, the folder it was found in searched
//! for the others.
//!
//! The autosave's clock is moved by the test (`Autosaver::ahead`), never
//! waited for.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::SpherecutApp;
use spherecut_app::autosave::INTERVAL;
use spherecut_app::notices::{NoticeAction, NoticeKind};
use spherecut_app::recover::{DISCARD, OPEN_KEPT, RECOVER, RECOVER_FROM};
use spherecut_app::relink::{RELINK_BUTTON, RELINK_FOUND, RELINK_ITEM, RELINK_PATH, RELINK_STEP};
use spherecut_core::project::autosave::{Base, now_ms};
use spherecut_core::project::folder::{AUTOSAVE_ROOM, Kept, Loaded};
use spherecut_core::project::{
    By, Edit, History, INITIAL_VIEW, Origin, Project, ProjectFolder, ProjectLock,
};
use spherecut_core::{FrameRate, Time};
use spherecut_media::backend::FfmpegBackend;
use spherecut_media::backend::SeekMode;
use spherecut_playback::SequenceShown;
use spherecut_synth::media::{self as synth, Spec};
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
    project_named(dir, "trip.spherecut")
}

/// [`project_file`] saved as `name`.
fn project_named(dir: &Path, name: &str) -> PathBuf {
    let media =
        spherecut_app::media_bin::media_of(&FfmpegBackend::new(), common::grid_clip()).unwrap();
    let project = Project::untitled(media, INITIAL_VIEW).unwrap();
    ProjectFolder::open(dir)
        .unwrap()
        .create(OsStr::new(name), &project, &History::new())
        .unwrap();
    dir.join(name)
}

/// A window on `open`, its harness small, as the other window tests
/// draw theirs.
fn window(open: &Path) -> H {
    window_with(vec![open.to_path_buf()], None)
}

/// A window on the files in `open`, its untitled projects' copies in
/// `root` from the first pass.
fn window_with(open: Vec<PathBuf>, root: Option<PathBuf>) -> H {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = open;
    let mut app = SpherecutApp::new(parts);
    app.state.autosave.root = root;
    common::harness(app, &rs, [640.0, 400.0], 1.0)
}

/// A copy of the project file at `path` as a window that crashed left
/// it: renamed `name` as one step over the file as it is now (`base`
/// true), or over no file (false), written `minutes` ago, under the
/// project's lock, let go of after. The copy's project is given back.
fn crash_copy(path: &Path, name: &str, base: bool, minutes: u64) -> Project {
    let (folder, file) = ProjectFolder::of_file(path).unwrap();
    let lock = folder.lock(&file, By::Gui, Duration::ZERO).unwrap();
    let loaded = folder.load(&file).unwrap();
    let mut project = loaded.project;
    let base = base.then(|| Base::of(&loaded.identity, project.revision()));
    let mut history = loaded.history.into_history();
    core_rename(&mut project, &mut history, name);
    let at = now_ms() - minutes * 60_000;
    folder
        .write_autosave(&file, &project, &history, base.as_ref(), at, &lock)
        .unwrap();
    project
}

/// `p` renamed `name` as the user's step, in `h`, as core records it.
fn core_rename(p: &mut Project, h: &mut History, name: &str) {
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

/// The open project's sequence's name.
fn sequence_name(h: &H) -> String {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .the_sequence()
        .name
        .clone()
}

/// `write` given the project at `path`'s folder, its name there and the
/// lock the window holds for it, as a copy must be written under.
fn with_window_lock(h: &H, path: &Path, write: impl FnOnce(&ProjectFolder, &OsStr, &ProjectLock)) {
    let lock = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.lock.clone())
        .expect("the window's lock");
    let (folder, file) = ProjectFolder::of_file(path).unwrap();
    write(&folder, &file, &lock);
}

/// A copy of the project at `path` as a window that crashed left it,
/// written under the window's lock: renamed `name` as one step over the
/// file as it was `first` loaded, with its history then, just now.
fn crash_copy_locked(h: &H, path: &Path, first: &Loaded, name: &str) -> Project {
    let mut p = first.project.clone();
    let mut hist = match &first.history {
        Kept::Kept(hist) => hist.clone(),
        _ => History::new(),
    };
    core_rename(&mut p, &mut hist, name);
    let base = Base::of(&first.identity, first.project.revision());
    with_window_lock(h, path, |folder, file, lock| {
        folder
            .write_autosave(file, &p, &hist, Some(&base), now_ms(), lock)
            .unwrap();
    });
    p
}

/// The names in `dir`, sorted.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's listing of a folder, between steps"
)]
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The copies kept aside beside `dir`'s `trip.spherecut`.
fn kept_copies(dir: &Path) -> Vec<PathBuf> {
    names_in(dir)
        .into_iter()
        .filter(|n| n.starts_with(".trip.spherecut.autosave-"))
        .map(|n| dir.join(n))
        .collect()
}

/// The project at `path` opened again, the one open let go of.
fn reopen(h: &mut H, path: &Path) {
    h.state_mut().state.open(path.to_path_buf());
    until_open_or_offered(h, path);
}

/// Step until the project at `path` is open, or its copy offered.
fn until_open_or_offered(h: &mut H, path: &Path) {
    common::step_until(h, WAIT, "the project or the offer", |a| {
        a.state.recover.offered()
            || a.state
                .reframe
                .doc
                .as_ref()
                .is_some_and(|d| d.path.as_deref() == Some(path))
    });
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

/// The window closed with unsaved changes, "Don't save" answered, as a
/// clean exit with changes goes.
fn quit_unsaved(h: &mut H) {
    assert!(!h.state_mut().state.close_requested(), "asked first");
    h.state_mut().state.answer_confirm(false);
    assert!(h.state().state.reframe.may_close);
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

    // Changed again and copied, then a clean exit, "Don't save" answered.
    rename(&mut h, "Three");
    lose_focus(&mut h);
    common::step_until(&mut h, WAIT, "the copy after Save", |_| side.exists());
    settle(&mut h);
    quit_unsaved(&mut h);
    exit(&mut h);
    assert!(!side.exists(), "the copy after a clean exit");
}

/// The M5.8 review's eleventh, tenth and twelfth findings. A project
/// whose name, 246 bytes, leaves no room for an autosave beside it opens,
/// locks and saves as before M5.8, and says once that its changes aren't
/// autosaved, writing none. Changes made while a save runs are copied
/// again at once after it, the clock not moved, not an interval later.
/// And an exit that skipped "Save changes?" leaves the copy of the
/// changes it wasn't asked about. Control: the project is dirty at that
/// exit, so the copy is one an asked exit would remove (the first test).
#[test]
fn a_long_name_a_save_under_way_and_an_unasked_exit() {
    let dir = folder("autosave-save");
    let long = format!("{}.spherecut", "x".repeat(246 - ".spherecut".len()));
    assert_eq!(long.len(), AUTOSAVE_ROOM + 1);
    let long_path = project_named(&dir, &long);
    let mut h = window(&long_path);
    until_open_or_offered(&mut h, &long_path);
    rename(&mut h, "Long");
    lose_focus(&mut h);
    ahead(&mut h, INTERVAL + Duration::from_secs(1));
    h.step();
    settle(&mut h);
    let notice = h
        .state()
        .state
        .notices
        .get(&NoticeKind::Autosave)
        .cloned()
        .expect("the long name's notice");
    assert!(notice.what.contains("aren't autosaved"), "{notice:?}");
    assert!(notice.impact.contains("longer than"), "{notice:?}");
    let names = names_in(&dir);
    assert!(names.iter().all(|n| !n.contains(".autosave")), "{names:?}");
    h.state_mut().state.save();
    common::step_until(&mut h, WAIT, "the long name's save", |a| {
        !a.state.reframe.saving() && !a.state.reframe.doc.as_ref().unwrap().dirty()
    });

    // A change made while the save runs.
    let path = project_file(&dir);
    reopen(&mut h, &path);
    rename(&mut h, "One");
    h.state_mut().state.save();
    rename(&mut h, "Two");
    let r = revision(&h);
    common::step_until(&mut h, WAIT, "the save", |a| !a.state.reframe.saving());
    assert!(h.state().state.reframe.doc.as_ref().unwrap().dirty());
    common::step_until(&mut h, WAIT, "the changes since the save copied", |_| {
        beside(&path).is_some_and(|a| a.project.revision() == r)
    });
    settle(&mut h);

    // An exit that didn't ask.
    must_fail(
        "the project clean at the exit",
        !h.state().state.reframe.doc.as_ref().unwrap().dirty(),
    );
    exit(&mut h);
    let copy = beside(&path).expect("the copy after an exit that didn't ask");
    assert_eq!(copy.project.revision(), r);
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
    quit_unsaved(&mut h);
    exit(&mut h);
    assert!(!side.exists());
    assert!(folder.autosaved().unwrap().is_empty());
    assert!(
        !root
            .join(format!(".{}.lock", name.to_string_lossy()))
            .exists()
    );
}

/// A crash's copy made over the file as it is now is offered as the
/// project opens, nothing opened until it is answered; Recover opens its
/// project and undo history, unsaved, the file untouched, and Save
/// writes them and removes the copy. Opened again with another such
/// copy, Discard opens the file as saved and deletes the copy. A copy
/// made over an earlier state of the file, with no more changes than it,
/// is not offered and nothing is said; one made over no file (an
/// untitled project's) and one that can't be read are refused in words
/// and left byte for byte. Control: a copy made over the file as it is
/// now, in the same place, is offered.
#[test]
fn a_crashs_copy_is_offered_and_recovered_or_discarded() {
    let dir = folder("recover-beside");
    let path = project_file(&dir);
    let side = dir.join(".trip.spherecut.autosave");
    let (folder, file) = ProjectFolder::of_file(&path).unwrap();
    let first = folder.load(&file).unwrap();
    let before = bytes(&path);
    let copy = crash_copy(&path, "Crashed", true, 3);
    let mut h = window(&path);
    until_open_or_offered(&mut h, &path);
    assert!(h.state().state.recover.offered(), "the offer");
    assert!(
        h.state().state.reframe.doc.is_none(),
        "opened before the answer"
    );
    h.step();
    h.get_by_label(&format!("{RECOVER_FROM} 3 minutes ago"))
        .click();
    h.step();
    let doc = h.state().state.reframe.doc.as_ref().expect("recovered");
    assert_eq!(doc.project, copy);
    assert!(doc.dirty(), "recovered changes count as unsaved");
    assert_eq!(doc.undo_label().as_deref(), Some("Rename"));
    assert!(!h.state().state.recover.offered());
    assert_eq!(bytes(&path), before, "the project file");
    // Its undo step works, and redo brings it back.
    h.state_mut().state.undo();
    assert_ne!(sequence_name(&h), "Crashed");
    h.state_mut().state.redo();
    assert_eq!(sequence_name(&h), "Crashed");
    h.state_mut().state.save();
    common::step_until(&mut h, WAIT, "the save", |a| {
        !a.state.reframe.saving() && !a.state.reframe.doc.as_ref().unwrap().dirty()
    });
    settle(&mut h);
    assert!(!side.exists(), "the copy after Save");
    let saved = bytes(&path);
    assert_eq!(
        folder.load(&file).unwrap().project.the_sequence().name,
        "Crashed"
    );

    // Another crash's copy, discarded.
    with_window_lock(&h, &path, |folder, file, lock| {
        let loaded = folder.load(file).unwrap();
        let base = Base::of(&loaded.identity, loaded.project.revision());
        let mut p = loaded.project;
        let mut hist = History::new();
        core_rename(&mut p, &mut hist, "Lost");
        folder
            .write_autosave(file, &p, &hist, Some(&base), now_ms(), lock)
            .unwrap();
    });
    reopen(&mut h, &path);
    assert!(h.state().state.recover.offered(), "the second offer");
    h.step();
    h.get_by_label(DISCARD).click();
    h.step();
    settle(&mut h);
    let doc = h.state().state.reframe.doc.as_ref().expect("the file's");
    assert!(!doc.dirty());
    assert_eq!(sequence_name(&h), "Crashed");
    assert!(!side.exists(), "the copy after Discard");
    assert_eq!(bytes(&path), saved, "the project file");

    // The first crash's copy again, over the file as it first was: the
    // file holds its step now, so it is older, not offered, nothing said,
    // left for the next autosave to take its place.
    let _ = crash_copy_locked(&h, &path, &first, "Crashed");
    let older = bytes(&side);
    reopen(&mut h, &path);
    assert!(!h.state().state.recover.offered(), "an older copy offered");
    assert!(
        h.state()
            .state
            .notices
            .get(&NoticeKind::AutosaveLeft)
            .is_none()
    );
    settle(&mut h);
    assert_eq!(bytes(&side), older, "the older copy left as it is");

    // A copy over the file as it first was whose step the file doesn't
    // hold (the M5.8 review's first finding: its revision the file has
    // passed), an untitled project's copy, and one that can't be read:
    // refused in words and kept aside under their times, where the
    // project's autosaves don't reach them; the two that read are offered
    // to open as untitled projects.
    for (what, words) in [
        ("passed", "isn't this project's"),
        ("untitled", "isn't this project's"),
        ("junk", "can't be read"),
    ] {
        match what {
            "passed" => drop(crash_copy_locked(&h, &path, &first, "Passed")),
            "untitled" => with_window_lock(&h, &path, |folder, file, lock| {
                let mut p = folder.load(file).unwrap().project;
                let mut hist = History::new();
                core_rename(&mut p, &mut hist, "Another");
                folder
                    .write_autosave(file, &p, &hist, None, now_ms(), lock)
                    .unwrap();
            }),
            _ => std::fs::write(&side, b"{\"format\": \"not this\"}").unwrap(),
        }
        let left = bytes(&side);
        reopen(&mut h, &path);
        assert!(!h.state().state.recover.offered(), "{what} offered");
        let notice = h
            .state()
            .state
            .notices
            .get(&NoticeKind::AutosaveLeft)
            .cloned()
            .unwrap_or_else(|| panic!("{what}'s notice"));
        assert!(notice.what.contains(words), "{notice:?}");
        assert!(
            notice.impact.contains("kept beside the project as"),
            "{notice:?}"
        );
        assert!(!side.exists(), "{what} where the next autosave goes");
        let kept = kept_copies(&dir);
        assert_eq!(kept.len(), 1, "{what}: {kept:?}");
        assert_eq!(bytes(&kept[0]), left, "{what} kept as it was");
        assert!(!h.state().state.reframe.doc.as_ref().unwrap().dirty());
        if what == "junk" {
            assert_eq!(notice.action, None);
            std::fs::remove_file(&kept[0]).unwrap();
            continue;
        }
        assert_eq!(notice.action, Some(NoticeAction::OpenKept));
        // Open as untitled: the copy's project, unsaved, with no file.
        h.step();
        h.get_by_label(OPEN_KEPT).click();
        common::step_until(&mut h, WAIT, "the kept copy opened", |a| {
            a.state
                .reframe
                .doc
                .as_ref()
                .is_some_and(|d| d.path.is_none())
        });
        let doc = h.state().state.reframe.doc.as_ref().unwrap();
        assert!(doc.dirty(), "{what}: opened as unsaved work");
        let name = if what == "passed" {
            "Passed"
        } else {
            "Another"
        };
        assert_eq!(sequence_name(&h), name);
        // It is the window's own now: let go of with "Don't save", it
        // goes.
        h.state_mut().state.open(path.clone());
        h.state_mut().state.answer_confirm(false);
        until_open_or_offered(&mut h, &path);
        settle(&mut h);
        assert!(kept_copies(&dir).is_empty(), "{what} kept after Don't save");
    }

    // Control: a copy over the file as it is now, in the same place.
    with_window_lock(&h, &path, |folder, file, lock| {
        let loaded = folder.load(file).unwrap();
        let base = Base::of(&loaded.identity, loaded.project.revision());
        let mut p = loaded.project;
        let mut hist = History::new();
        core_rename(&mut p, &mut hist, "Offered");
        folder
            .write_autosave(file, &p, &hist, Some(&base), now_ms(), lock)
            .unwrap();
    });
    reopen(&mut h, &path);
    must_fail(
        "a copy over the file as it is now, not offered",
        !h.state().state.recover.offered(),
    );
}

/// Untitled projects' copies a crash left in the config folder are
/// listed at start, on a job, in a notice whose button opens the Recover
/// window; one a window still holds is not listed, and one that can't be
/// read is listed in words with no buttons. Recover opens a copy as an
/// untitled project with unsaved changes and its undo steps, the copy
/// then the window's own, under its lock, so that a clean exit removes
/// it; Discard deletes one, its lock file with it. Control: the held
/// copy is there to be listed, so leaving it out is the hold's doing.
#[test]
fn untitled_copies_left_by_a_crash_are_listed_at_start() {
    let dir = folder("recover-untitled");
    let root = dir.join("autosave");
    std::fs::create_dir_all(&root).unwrap();
    let media =
        spherecut_app::media_bin::media_of(&FfmpegBackend::new(), common::grid_clip()).unwrap();
    let folder = ProjectFolder::open(&root).unwrap();
    let mut copies = Vec::new();
    for (i, name) in ["First", "Second", "Held"].iter().enumerate() {
        let file = std::ffi::OsString::from(format!("untitled-1-{i}-0.spherecut"));
        let lock = folder.lock(&file, By::Gui, Duration::ZERO).unwrap();
        let mut p = Project::untitled(media.clone(), INITIAL_VIEW).unwrap();
        let mut hist = History::new();
        core_rename(&mut p, &mut hist, name);
        let at = now_ms() - (10 - i as u64) * 60_000;
        folder
            .write_autosave(&file, &p, &hist, None, at, &lock)
            .unwrap();
        copies.push((file, p, lock));
    }
    // The first two crashed; the third's window still runs.
    let (held, _, held_lock) = copies.pop().unwrap();
    let (second, _, lock) = copies.pop().unwrap();
    drop(lock);
    let (first, first_project, lock) = copies.pop().unwrap();
    drop(lock);
    std::fs::write(root.join(".untitled-1-9-0.spherecut.autosave"), b"not json").unwrap();

    let mut h = window_with(Vec::new(), Some(root.clone()));
    common::step_until(&mut h, WAIT, "the list at start", |a| {
        a.state.recover.left().is_some()
    });
    let left = h.state().state.recover.left().unwrap().to_vec();
    let names: Vec<_> = left.iter().map(|l| l.name.clone()).collect();
    assert_eq!(names.len(), 3, "{left:?}");
    assert!(
        names.contains(&first) && names.contains(&second),
        "{left:?}"
    );
    assert!(!names.contains(&held), "a held copy listed: {left:?}");
    must_fail(
        "the held copy isn't there to be listed",
        !folder.autosaved().unwrap().contains(&held),
    );
    let notice = h
        .state()
        .state
        .notices
        .get(&NoticeKind::Recover)
        .cloned()
        .expect("the notice at start");
    assert!(notice.what.contains("3 untitled projects"), "{notice:?}");

    // The notice's button opens the window; the newest readable copy is
    // listed first, the unreadable one in words.
    h.step();
    h.get_by_label(spherecut_app::notices::RECOVER_LIST).click();
    h.step();
    h.step();
    assert!(h.state().state.recover.window);
    h.get_by_label_contains("can't be recovered");
    let rows: Vec<_> = h.get_all_by_label(RECOVER).collect();
    assert_eq!(rows.len(), 2);
    // "Second" was written after "First": its row is the first.
    rows[1].click();
    drop(rows);
    common::step_until(&mut h, WAIT, "the recovered project", |a| {
        a.state.reframe.doc.is_some()
    });
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert_eq!(doc.project, first_project);
    assert!(doc.path.is_none());
    assert!(doc.dirty(), "recovered work counts as unsaved");
    assert_eq!(doc.undo_label().as_deref(), Some("Rename"));
    assert_eq!(h.state().state.autosave.untitled(), Some(first.as_os_str()));
    assert!(folder.holder(&first).unwrap().is_some(), "its lock held");
    h.state_mut().state.undo();
    assert_ne!(sequence_name(&h), "First");

    // Discard the second from the window, opened by File ▸ Recover….
    spherecut_app::recover::open_window(&mut h.state_mut().state);
    common::step_until(&mut h, WAIT, "the list again", |a| {
        !a.state.recover.pending()
    });
    h.step();
    let rows: Vec<_> = h.get_all_by_label(DISCARD).collect();
    assert_eq!(rows.len(), 1, "the recovered copy is the window's own now");
    rows[0].click();
    drop(rows);
    h.step();
    settle(&mut h);
    let side = |name: &OsStr| root.join(format!(".{}.autosave", name.to_string_lossy()));
    let lock_file = |name: &OsStr| root.join(format!(".{}.lock", name.to_string_lossy()));
    assert!(!side(&second).exists(), "the discarded copy");
    assert!(!lock_file(&second).exists(), "the discarded copy's lock");

    // A clean exit removes the recovered copy, and leaves the held one.
    quit_unsaved(&mut h);
    exit(&mut h);
    assert!(!side(&first).exists(), "the recovered copy after exit");
    assert!(side(&held).exists());
    drop(held_lock);
}

/// Frame `n` at 30 fps.
fn at(n: i64) -> Time {
    FrameRate::FPS_30.frame_to_time(n).unwrap()
}

/// A small clip of `pattern` at `width` by `height`, 12 frames at 30
/// fps, written into `dir` as `name.mp4`.
fn small(dir: &Path, name: &str, pattern: spherecut_synth::Pattern, width: u32) -> PathBuf {
    synth::write(
        &Spec {
            name: name.into(),
            pattern,
            width,
            height: width / 2,
            frames: 12,
            spherical: true,
            ..Spec::default()
        },
        dir,
    )
    .unwrap()
}

/// A project of the files `media`, saved as `trip.spherecut` in `dir`:
/// the first's one clip, then each other's whole file after it on V1.
fn project_of(dir: &Path, media: &[&Path]) -> PathBuf {
    use spherecut_core::project::{Clip, ClipAudio, ClipId, Range};
    let backend = FfmpegBackend::new();
    let entry = |p: &Path| spherecut_app::media_bin::media_of(&backend, p).unwrap();
    let mut project = Project::untitled(entry(media[0]), INITIAL_VIEW).unwrap();
    let v1 = project.the_sequence().tracks[0].id;
    for (i, m) in media.iter().enumerate().skip(1) {
        project
            .apply(&[Edit::AddMedia { media: entry(m) }])
            .unwrap();
        let id = project.media()[i].id;
        project
            .apply(&[Edit::AddClip {
                track: v1,
                clip: Clip {
                    id: ClipId::NEW,
                    media: id,
                    source: Range {
                        start: at(0),
                        end: at(12),
                    },
                    at: at(12 * i as i64),
                    markers: Vec::new(),
                    view: INITIAL_VIEW.anim(Time::ZERO),
                    link: None,
                    audio: ClipAudio::ON,
                },
            }])
            .unwrap();
    }
    ProjectFolder::open(dir)
        .unwrap()
        .create(OsStr::new("trip.spherecut"), &project, &History::new())
        .unwrap();
    dir.join("trip.spherecut")
}

/// `text` typed into the Relink window's path field, in place of what
/// it held, and Relink pressed.
fn relink_to(h: &mut H, text: &Path) {
    common::step_until(h, WAIT, "the path field", |a| {
        a.state.relink.open_for().is_some()
    });
    h.step();
    h.get_by_role_and_label(Role::TextInput, RELINK_PATH)
        .focus();
    h.step();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, RELINK_PATH)
        .type_text(&text.display().to_string());
    h.step();
    h.step();
    h.get_by_role_and_label(Role::Button, RELINK_BUTTON).click();
    h.step();
}

/// The open project's media paths, in its order.
fn media_paths(h: &H) -> Vec<PathBuf> {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .media()
        .iter()
        .map(|m| m.path.clone())
        .collect()
}

/// A project of one clip whose file moved opens with the missing
/// video's notice, whose Relink… opens the window; a file of another
/// picture size is refused there in words naming it. Another encode of
/// the video relinks with its warning, which stays once the one player
/// has opened it (the M5.8 review's fourth finding); undo puts the old
/// path back, the player closed, and the missing video's notice up with
/// Relink… again, not the player's refusal (its fifth), the warning
/// gone with the path it named. The moved file then relinks as one step,
/// the one player opening it and showing its frame, the notice gone;
/// undo puts the old path back. Control: the file isn't at its old path.
#[test]
fn an_offline_clip_is_relinked_and_plays() {
    let dir = folder("relink-one");
    std::fs::create_dir_all(dir.join("old")).unwrap();
    std::fs::create_dir_all(dir.join("new")).unwrap();
    let old = dir.join("old/grid.mp4");
    std::fs::copy(common::grid_clip(), &old).unwrap();
    let path = project_of(&dir, &[&old]);
    let new = dir.join("new/grid.mp4");
    std::fs::rename(&old, &new).unwrap();
    must_fail("the clip's file at its old path", old.exists());
    let wide = small(&dir, "wide", spherecut_synth::Pattern::Grid, 512);
    let mut h = window(&path);
    common::step_until(&mut h, WAIT, "the missing video's notice", |a| {
        a.state.notices.get(&NoticeKind::MediaOffline).is_some()
    });
    assert!(h.state().state.player_file().is_none());
    h.step();
    h.get_by_label(RELINK_ITEM).click();
    h.step();

    relink_to(&mut h, &wide);
    common::step_until(&mut h, WAIT, "the refusal", |a| {
        a.state.relink.refused().is_some()
    });
    let why = h.state().state.relink.refused().unwrap().to_owned();
    assert!(why.contains("isn't media 1's video"), "{why}");
    assert!(why.contains("512×256, not 1024×512"), "{why}");
    assert_eq!(media_paths(&h), std::slice::from_ref(&old));

    // Another encode of the same video: relinked with its warning, which
    // outlives the file's open.
    let copy = synth::write(
        &Spec {
            name: "copy".into(),
            pattern: spherecut_synth::Pattern::Seam,
            width: 1024,
            height: 512,
            frames: 12,
            codec: spherecut_synth::media::Codec::H264Lossless,
            spherical: true,
            ..Spec::default()
        },
        &dir.join("copy"),
    )
    .unwrap();
    relink_to(&mut h, &copy);
    common::step_until(&mut h, WAIT, "the copy shown", |a| {
        a.state.relink.open_for().is_none()
            && a.state.player_file() == Some(copy.as_path())
            && a.state.shown.is_some()
    });
    let warned = |h: &H| h.state().state.notices.get(&NoticeKind::Relink).cloned();
    let w = warned(&h).expect("the relink's warning, once the copy opened");
    assert!(w.impact.contains("the relink stands"), "{}", w.impact);
    let media = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .media()[0]
        .id;

    // Undone: the old path, missing, said as the project's open says it.
    h.state_mut().state.undo();
    assert_eq!(media_paths(&h), std::slice::from_ref(&old));
    common::step_until(&mut h, WAIT, "the missing video's notice again", |a| {
        a.state.notices.get(&NoticeKind::MediaOffline).is_some()
    });
    let n = h
        .state()
        .state
        .notices
        .get(&NoticeKind::MediaOffline)
        .cloned()
        .unwrap();
    assert_eq!(n.action, Some(NoticeAction::Relink(media)));
    assert!(n.impact.contains("isn't there"), "{}", n.impact);
    for _ in 0..5 {
        h.step();
    }
    assert!(h.state().state.player_file().is_none());
    assert!(
        h.state()
            .state
            .notices
            .get(&NoticeKind::OpenFailed(0))
            .is_none()
    );
    assert!(warned(&h).is_none(), "the warning of a relink undone");
    h.get_by_label(RELINK_ITEM).click();
    h.step();

    relink_to(&mut h, &new);
    common::step_until(&mut h, WAIT, "the relink", |a| {
        a.state.relink.open_for().is_none()
    });
    assert_eq!(media_paths(&h), std::slice::from_ref(&new));
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert_eq!(doc.undo_label().as_deref(), Some(RELINK_STEP));
    common::step_until(&mut h, WAIT, "the relinked file shown", |a| {
        a.state.player_file() == Some(new.as_path()) && a.state.shown.is_some()
    });
    assert!(
        h.state()
            .state
            .notices
            .get(&NoticeKind::MediaOffline)
            .is_none()
    );
    h.state_mut().state.undo();
    assert_eq!(media_paths(&h), [old]);
}

/// A sequence of two clips whose files moved together: the offline
/// clip's notice opens the window for one, whose relink searches the
/// folder it was found in and offers the other, found there by its name,
/// size and first MiB; the notice then names the other, still offline,
/// and the one relinked opens no window (the M5.8 review's seventh
/// finding). Relink these too relinks it in one more step, and both
/// clips then play, each its own frame, none offline. Control: before
/// the relink, the first clip doesn't show.
#[test]
fn a_sequences_offline_clips_are_found_beside_the_one_relinked() {
    let dir = folder("relink-sequence");
    let old = dir.join("old");
    std::fs::create_dir_all(&old).unwrap();
    let a = small(&old, "a", spherecut_synth::Pattern::Grid, 256);
    let b = small(&old, "b", spherecut_synth::Pattern::Seam, 256);
    let path = project_of(&dir, &[&a, &b]);
    let new = dir.join("new");
    std::fs::rename(&old, &new).unwrap();
    let mut h = window_with(vec![path], None);
    common::step_until(&mut h, WAIT, "the offline clip", |a| {
        a.state.sequence_mode() && a.state.notices.get(&NoticeKind::MediaOffline).is_some()
    });
    let shown = |h: &H| {
        h.state()
            .state
            .seq
            .as_ref()
            .and_then(|q| q.presented.as_ref())
            .map(|p| p.shown.clone())
    };
    common::step_until(&mut h, WAIT, "the first clip offline", |a| {
        a.state
            .seq
            .as_ref()
            .and_then(|q| q.presented.as_ref())
            .is_some()
    });
    must_fail(
        "the first clip shown before the relink",
        matches!(shown(&h), Some(SequenceShown::Clip { .. })),
    );
    h.step();
    h.get_by_label(RELINK_ITEM).click();
    h.step();
    // The notice names the clip whose file the sequence's players tried
    // last: either.
    let asked = h.state().state.relink.open_for().expect("the window");
    let first = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .media()[0]
        .id;
    let (this, other, left) = if asked == first {
        ("a.mp4", "b.mp4", [new.join("a.mp4"), b.clone()])
    } else {
        ("b.mp4", "a.mp4", [a.clone(), new.join("b.mp4")])
    };
    relink_to(&mut h, &new.join(this));
    common::step_until(&mut h, WAIT, "the folder searched", |a| {
        !a.state.relink.found().is_empty()
    });
    assert_eq!(h.state().state.relink.found(), [other]);
    assert_eq!(media_paths(&h), left);
    let ids: Vec<_> = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .media()
        .iter()
        .map(|m| m.id)
        .collect();
    let still = if asked == ids[0] { ids[1] } else { ids[0] };
    let named = h
        .state()
        .state
        .notices
        .get(&NoticeKind::MediaOffline)
        .and_then(|n| n.action);
    assert_eq!(
        named,
        Some(NoticeAction::Relink(still)),
        "the notice's media"
    );
    // The one relinked, asked again as a notice left from before would,
    // opens nothing: the finds stay offered.
    spherecut_app::relink::open_window(&mut h.state_mut().state, asked);
    assert_eq!(h.state().state.relink.found(), [other]);
    h.step();
    h.get_by_label(RELINK_FOUND).click();
    h.step();
    assert_eq!(media_paths(&h), [new.join("a.mp4"), new.join("b.mp4")]);
    assert!(h.state().state.relink.open_for().is_none());
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert_eq!(doc.undo_label().as_deref(), Some(RELINK_STEP));
    assert_eq!(
        doc.history.steps().len(),
        2,
        "two steps: the relink and the finds"
    );
    for (frame, want) in [(3, 0), (15, 1)] {
        h.state_mut()
            .state
            .seek_sequence(at(frame), SeekMode::Exact);
        let id = h
            .state()
            .state
            .reframe
            .doc
            .as_ref()
            .unwrap()
            .project
            .media()[want]
            .id;
        common::step_until(&mut h, WAIT, "the clip's frame", |a| {
            matches!(
                a.state.seq.as_ref().and_then(|q| q.presented.as_ref()).map(|p| &p.shown),
                Some(SequenceShown::Clip { media, .. }) if *media == id
            )
        });
    }
    assert!(h.state().state.seq.as_ref().unwrap().offline.is_empty());
    assert!(
        h.state()
            .state
            .notices
            .get(&NoticeKind::MediaOffline)
            .is_none()
    );
}

/// The Relink window's probe asks only what a relink compares (the M5.8
/// review's sixth finding): a copy of a project's one clip under an LRV's
/// name, which the bin refuses to add, relinks its media. Control: the
/// bin's gate refuses it.
#[test]
fn a_relink_asks_of_the_file_only_what_it_compares() {
    let dir = folder("relink-probe");
    let a = small(&dir, "a", spherecut_synth::Pattern::Grid, 256);
    let backend = FfmpegBackend::new();
    let media = spherecut_app::media_bin::media_of(&backend, &a).unwrap();
    let lrv = dir.join("LRV_20250101_120000_01_001.lrv");
    std::fs::copy(&a, &lrv).unwrap();
    must_fail(
        "the bin adds the LRV",
        spherecut_app::media_bin::media_of(&backend, &lrv).is_ok(),
    );
    let checked = spherecut_app::relink::check(&backend, &media, &lrv).unwrap();
    assert_eq!(checked.warning, None);
    assert!(matches!(
        checked.edit,
        Edit::SetMediaPath { ref path, .. } if *path == lrv
    ));
}

/// The folder search (the M5.8 review's ninth finding) finds an offline
/// media by its file's name, size and first MiB, following a link to its
/// file: of three media whose files moved, the copy at its name is found,
/// the link at its name to a copy elsewhere is found, and a file of its
/// name and size whose bytes differ isn't. Control: that file is of the
/// media's size, and a relink check alone would take it.
#[test]
fn a_folder_search_reads_contents_and_follows_links() {
    let dir = folder("relink-search");
    let old = dir.join("old");
    std::fs::create_dir_all(&old).unwrap();
    let files = [
        small(&old, "a", spherecut_synth::Pattern::Grid, 256),
        small(&old, "b", spherecut_synth::Pattern::Seam, 256),
        small(&old, "c", spherecut_synth::Pattern::Grid, 128),
    ];
    let path = project_of(
        &dir,
        &files.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
    );
    let project = spherecut_core::project::file::load(&path).unwrap();
    let moved = dir.join("moved");
    std::fs::rename(&old, &moved).unwrap();
    let new = dir.join("new");
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&new).unwrap();
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::copy(moved.join("a.mp4"), new.join("a.mp4")).unwrap();
    // b's bytes changed inside its pictures, its size kept.
    let mut b = bytes(&moved.join("b.mp4"));
    let mdat = b.windows(4).position(|w| w == b"mdat").unwrap();
    b[mdat + 64] ^= 0x01;
    std::fs::write(new.join("b.mp4"), &b).unwrap();
    std::fs::copy(moved.join("c.mp4"), elsewhere.join("c.mp4")).unwrap();
    std::os::unix::fs::symlink(elsewhere.join("c.mp4"), new.join("c.mp4")).unwrap();

    let backend = FfmpegBackend::new();
    let found = spherecut_app::relink::search(&backend, &new, project.media());
    let names: Vec<&str> = found.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["a.mp4", "c.mp4"]);
    let b_media = &project.media()[1];
    must_fail(
        "b's other bytes of another size",
        std::fs::metadata(new.join("b.mp4")).unwrap().len() != b_media.fingerprint.bytes,
    );
    must_fail(
        "a relink check refuses b's other bytes",
        spherecut_app::relink::check(&backend, b_media, &new.join("b.mp4")).is_err(),
    );
}
