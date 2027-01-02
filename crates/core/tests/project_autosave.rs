//! Autosave beside a project (m5-plan 7, D129): the window's copy of its
//! unsaved work, written beside the project file under the project's
//! lock and read back on the next open, offered only when it was made
//! over the file as it is now.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use common::{TempDir, project};
use spherecut_core::project::autosave::{self, Autosave, Base, Found, judge};
use spherecut_core::project::{By, Edit, FolderError, History, Origin, Project, ProjectFolder};
use spherecut_testkit::control::must_fail;

const NAME: &str = "trip.spherecut";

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

/// A project saved as [`NAME`] in `dir`, loaded again as an open loads
/// it, with the lock a window holds.
fn saved(
    dir: &TempDir,
) -> (
    ProjectFolder,
    Project,
    History,
    Base,
    spherecut_core::project::ProjectLock,
) {
    let folder = ProjectFolder::open(&dir.0).unwrap();
    let name = OsStr::new(NAME);
    let mut p = project();
    let mut h = History::new();
    rename(&mut p, &mut h, "Saved");
    folder.create(name, &p, &h).unwrap();
    let lock = folder.lock(name, By::Gui, Duration::ZERO).unwrap();
    let loaded = folder.load(name).unwrap();
    let base = Base::of(&loaded.identity, loaded.project.revision());
    (
        folder,
        loaded.project,
        loaded.history.into_history(),
        base,
        lock,
    )
}

/// An autosave written beside a project reads back as the project and
/// history it was written with, made over the file as it was; the
/// project file itself is untouched, byte for byte and by its identity;
/// the copy has the project file's permission bits; and the open's
/// judgement offers it. Removed, it is gone, and a second removal finds
/// nothing. Control: the copy judged against the file after a save of
/// the copy's project is not offered.
#[test]
fn an_autosave_reads_back_beside_an_untouched_project_file() {
    let dir = TempDir::new("autosave-reads");
    let (folder, mut p, mut h, base, lock) = saved(&dir);
    let name = OsStr::new(NAME);
    let file = dir.0.join(NAME);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    let before = std::fs::read(&file).unwrap();
    let identity = folder.identity(name).unwrap().unwrap();
    rename(&mut p, &mut h, "Unsaved 1");
    rename(&mut p, &mut h, "Unsaved 2");
    folder
        .write_autosave(name, &p, &h, Some(&base), 1_798_000_000_000, &lock)
        .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before, "the project file");
    assert_eq!(folder.identity(name).unwrap().unwrap(), identity);
    let side = dir.0.join(".trip.spherecut.autosave");
    assert_eq!(
        std::fs::metadata(&side).unwrap().permissions().mode() & 0o777,
        0o640
    );
    let read = folder.read_autosave(name).unwrap().unwrap();
    assert_eq!(
        read,
        Autosave {
            saved_ms: 1_798_000_000_000,
            base: Some(base.clone()),
            project: p.clone(),
            history: h.clone(),
        }
    );
    let loaded = folder.load(name).unwrap();
    let found = judge(
        folder.read_autosave(name),
        &loaded.identity,
        loaded.project.revision(),
    );
    match &found {
        Found::Newer(a) => assert_eq!(a.project, p),
        other => panic!("{other:?}"),
    }
    // Control: the file saved with the copy's project.
    let saved = folder.save(name, &p, &h, Some(&identity)).unwrap();
    must_fail(
        "the copy offered over the file saved since",
        matches!(
            judge(folder.read_autosave(name), &saved.identity, p.revision()),
            Found::Newer(_)
        ),
    );
    assert!(folder.remove_autosave(name, &lock).unwrap());
    assert!(!side.exists());
    assert!(!folder.remove_autosave(name, &lock).unwrap());
    assert_eq!(folder.read_autosave(name), Ok(None));
    assert_eq!(judge(Ok(None), &saved.identity, p.revision()), Found::None);
}

/// The judgement by the file's contents (m5-plan 7: "by its recorded
/// revision and the file's identity, not only mtime"): a copy of the
/// folder, another inode and time, is still offered its autosave; a file
/// saved since holds as many changes and its copy is older; a file that
/// something else changed since (a rewrite in place, as a text editor or
/// an agent makes) is another version, and so is an untitled project's
/// copy put beside it; an autosave that isn't one, or is of a newer
/// schema, is unreadable in words. Control: the file rewritten with
/// only its time changed is still offered, so the time isn't what is
/// judged.
#[test]
fn an_autosave_is_judged_by_the_files_contents_and_revision() {
    let dir = TempDir::new("autosave-judged");
    let (folder, mut p, mut h, base, lock) = saved(&dir);
    let name = OsStr::new(NAME);
    let base_revision = p.revision();
    rename(&mut p, &mut h, "Unsaved");
    folder
        .write_autosave(name, &p, &h, Some(&base), 5, &lock)
        .unwrap();
    drop(lock);
    let newer = |folder: &ProjectFolder| {
        let loaded = folder.load(name).unwrap();
        judge(
            folder.read_autosave(name),
            &loaded.identity,
            loaded.project.revision(),
        )
    };
    assert!(matches!(newer(&folder), Found::Newer(_)));

    // A copy of the folder.
    let copy = TempDir::new("autosave-copy");
    for f in [NAME, ".trip.spherecut.autosave", ".trip.spherecut.history"] {
        std::fs::copy(dir.0.join(f), copy.0.join(f)).unwrap();
    }
    let copied = ProjectFolder::open(&copy.0).unwrap();
    assert!(matches!(newer(&copied), Found::Newer(_)), "the copy");

    // The control: the same bytes written again, a later time.
    let file = dir.0.join(NAME);
    let bytes = std::fs::read(&file).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&file, &bytes).unwrap();
    assert!(matches!(newer(&folder), Found::Newer(_)), "touched");

    // Another writer changed the file since: another version.
    let text = String::from_utf8(bytes.clone()).unwrap();
    std::fs::write(&file, text.replacen("VID_1", "VID_9", 1)).unwrap();
    assert_eq!(
        newer(&folder),
        Found::Other {
            saved_ms: 5,
            base_revision: Some(base_revision)
        }
    );
    std::fs::write(&file, &bytes).unwrap();

    // Saved since: older.
    let lock = folder.lock(name, By::Gui, Duration::ZERO).unwrap();
    let loaded = folder.load(name).unwrap();
    let saved = folder.save(name, &p, &h, Some(&loaded.identity)).unwrap();
    assert_eq!(
        judge(folder.read_autosave(name), &saved.identity, p.revision()),
        Found::Older { saved_ms: 5 }
    );

    // An untitled project's copy beside the file.
    folder.write_autosave(name, &p, &h, None, 6, &lock).unwrap();
    let mut later = p.clone();
    rename(&mut later, &mut h, "Later");
    folder
        .write_autosave(name, &later, &h, None, 6, &lock)
        .unwrap();
    assert_eq!(
        judge(folder.read_autosave(name), &saved.identity, p.revision()),
        Found::Other {
            saved_ms: 6,
            base_revision: None
        }
    );

    // Not an autosave; a newer schema.
    let side = dir.0.join(".trip.spherecut.autosave");
    std::fs::write(&side, "{}").unwrap();
    let Found::Unreadable(why) = judge(folder.read_autosave(name), &saved.identity, 1) else {
        panic!("junk");
    };
    assert!(why.contains("not an autosave"), "{why}");
    folder
        .write_autosave(name, &later, &h, None, 7, &lock)
        .unwrap();
    let text = std::fs::read_to_string(&side).unwrap();
    let newer_schema = text.replacen(
        &format!("\"schema\":{}", autosave::SCHEMA),
        &format!("\"schema\":{}", autosave::SCHEMA + 1),
        1,
    );
    assert_ne!(newer_schema, text);
    std::fs::write(&side, newer_schema).unwrap();
    let Found::Unreadable(why) = judge(folder.read_autosave(name), &saved.identity, 1) else {
        panic!("newer");
    };
    assert!(why.contains("newer Spherecut"), "{why}");
}

/// A link where the autosave goes is refused, as one where the history
/// goes is (F036), and its target is left as it was; a folder at that
/// name fails the write, which leaves the project file alone. The
/// untitled folder's listing names each project with an autosave, and
/// an untitled project's lock file goes once its autosave does.
#[test]
fn links_folders_listings_and_an_untitled_lock() {
    let dir = TempDir::new("autosave-links");
    let (folder, p, h, base, lock) = saved(&dir);
    let name = OsStr::new(NAME);
    let side = dir.0.join(".trip.spherecut.autosave");
    let target = dir.0.join("elsewhere");
    std::fs::write(&target, "kept").unwrap();
    std::os::unix::fs::symlink(&target, &side).unwrap();
    let e = folder
        .write_autosave(name, &p, &h, Some(&base), 1, &lock)
        .unwrap_err();
    assert!(matches!(e, FolderError::Link { .. }), "{e}");
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "kept");
    std::fs::remove_file(&side).unwrap();
    std::fs::create_dir(&side).unwrap();
    let before = std::fs::read(dir.0.join(NAME)).unwrap();
    folder
        .write_autosave(name, &p, &h, Some(&base), 1, &lock)
        .unwrap_err();
    assert_eq!(std::fs::read(dir.0.join(NAME)).unwrap(), before);
    std::fs::remove_dir(&side).unwrap();

    let untitled = TempDir::new("autosave-untitled");
    let root = ProjectFolder::open(&untitled.0).unwrap();
    let mut locks = Vec::new();
    for n in ["untitled-b.spherecut", "untitled-a.spherecut"] {
        let l = root.lock(OsStr::new(n), By::Gui, Duration::ZERO).unwrap();
        root.write_autosave(OsStr::new(n), &p, &h, None, 2, &l)
            .unwrap();
        locks.push(l);
    }
    assert_eq!(
        root.autosaved().unwrap(),
        ["untitled-a.spherecut", "untitled-b.spherecut"]
    );
    let a = OsStr::new("untitled-a.spherecut");
    let l = locks.pop().unwrap();
    assert!(root.remove_autosave(a, &l).unwrap());
    root.remove_lock(a, l).unwrap();
    assert!(!untitled.0.join(".untitled-a.spherecut.lock").exists());
    assert!(untitled.0.join(".untitled-b.spherecut.lock").exists());
    assert_eq!(root.autosaved().unwrap(), ["untitled-b.spherecut"]);
}
