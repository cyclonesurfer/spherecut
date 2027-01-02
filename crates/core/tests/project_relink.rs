//! Relinking (m5-plan 7, D129; M5.8): `set_media_path` points a media at
//! its file where it now is, its inverse the old path and fingerprint; a
//! history file writes its paths relative to the project's folder; and a
//! build that doesn't know the op reads such a history as unreadable,
//! the project itself opening as it is, which is why neither schema moves
//! for it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use common::*;
use proptest::prelude::*;
use spherecut_core::project::relink::relink;
use spherecut_core::project::*;
use spherecut_testkit::control::must_fail;

/// `edits` applied to a copy of `after` give a project with the same
/// content as `before`.
fn undoes(after: &Project, inverse: &[Edit], before: &Project) -> bool {
    let mut q = after.clone();
    q.apply(inverse).is_ok() && q.same_content(before)
}

/// `p`'s one media.
fn the_media(p: &Project) -> &Media {
    &p.media()[0]
}

/// Another copy of a file: its size and head differ.
fn copy_of(f: &Fingerprint, n: u64) -> Fingerprint {
    Fingerprint {
        bytes: f.bytes + n,
        head: format!("{:016x}", n),
    }
}

/// `set_media_path` replaces a media's path and fingerprint and nothing
/// else; its inverse is what was there, and History undoes and redoes
/// it as one step. A file of the same video relinks through
/// `relink::relink`, another copy with a warning; a media that isn't
/// there is refused `NotFound`, and a path that isn't absolute and
/// lexical `Invalid`, each changing nothing. Controls: an inverse made
/// of the new value leaves the edit in place; a relative path made
/// absolute applies.
#[test]
fn set_media_path_applies_and_undoes() {
    let _t = timed("set_media_path_applies_and_undoes");
    let mut p = project();
    let m = the_media(&p).clone();
    let moved = PathBuf::from("/moved/VID_1.mp4");
    let other = copy_of(&m.fingerprint, 7);
    let r = relink(&m, moved.clone(), &m.video, &other, None).unwrap();
    assert!(r.warning.is_some(), "another copy warned");
    let before = p.clone();
    let mut h = History::new();
    let step = h
        .record(
            &mut p,
            "Relink",
            Origin::User,
            std::slice::from_ref(&r.edit),
        )
        .unwrap()
        .clone();
    assert_eq!(the_media(&p).path, moved);
    assert_eq!(the_media(&p).fingerprint, other);
    // Nothing but the path and fingerprint changed.
    let mut back = p.clone();
    back.apply(&[Edit::SetMediaPath {
        media: m.id,
        path: m.path.clone(),
        fingerprint: m.fingerprint.clone(),
    }])
    .unwrap();
    assert!(back.same_content(&before));
    assert_eq!(
        step.inverse,
        vec![Edit::SetMediaPath {
            media: m.id,
            path: m.path.clone(),
            fingerprint: m.fingerprint.clone(),
        }]
    );
    assert!(undoes(&p, &step.inverse, &before));
    let after = p.clone();
    assert_eq!(h.undo(&mut p).unwrap().unwrap().label, "Relink");
    assert!(p.same_content(&before));
    h.redo(&mut p).unwrap().unwrap();
    assert!(p.same_content(&after));
    // Control: an inverse made of the new value leaves it in place.
    must_fail(
        "set_media_path's inverse made of its new value undoes it",
        undoes(&after, std::slice::from_ref(&r.edit), &before),
    );

    // Refused, each changing nothing.
    let edit = |media: MediaId, path: &str| Edit::SetMediaPath {
        media,
        path: PathBuf::from(path),
        fingerprint: m.fingerprint.clone(),
    };
    for (e, code, words) in [
        (
            edit(MediaId(99), "/moved/a.mp4"),
            Code::NotFound,
            "no media 99",
        ),
        (edit(m.id, "moved/a.mp4"), Code::Invalid, "not absolute"),
        (edit(m.id, "/moved/../a.mp4"), Code::Invalid, "\"..\""),
    ] {
        let mut q = p.clone();
        let err = q.apply(std::slice::from_ref(&e)).unwrap_err();
        assert_eq!(err.code(), code, "{err}");
        assert_eq!(err.op, "set_media_path");
        assert!(err.to_string().contains(words), "{err}");
        assert_eq!(q, p, "a refusal changed the project");
    }
    // Control: the relative path made absolute applies.
    let mut q = p.clone();
    q.apply(&[edit(m.id, "/moved/a.mp4")]).unwrap();
}

/// A history file writes `set_media_path`'s paths, the edit's and its
/// inverse's, relative to the project's folder, as the project file
/// writes a media's, and reads them back against it: loaded from the
/// folder moved whole, undo names the file where it now is. A history
/// with an op this build doesn't know (as a build before M5.8 finds
/// `set_media_path`) reads as unreadable, and the project opens as it is.
/// Control: the history's raw text holds no absolute path of the
/// relink's.
#[test]
fn a_history_writes_a_relinks_paths_beside_its_project() {
    let _t = timed("a_history_writes_a_relinks_paths_beside_its_project");
    let dir = TempDir::new("relink-history");
    let first = dir.0.join("first");
    std::fs::create_dir_all(first.join("clips/old")).unwrap();
    let old = first.join("clips/old/VID_1.mp4");
    let new = first.join("clips/new/VID_1.mp4");
    let mut p = project_at(old.to_str().unwrap());
    let m = the_media(&p).clone();
    let mut h = History::new();
    let r = relink(&m, new.clone(), &m.video, &m.fingerprint, None).unwrap();
    h.record(&mut p, "Relink", Origin::User, &[r.edit]).unwrap();
    let name = OsStr::new("trip.spherecut");
    let folder = ProjectFolder::open(&first).unwrap();
    folder.create(name, &p, &h).unwrap();
    let text = std::fs::read_to_string(first.join(".trip.spherecut.history")).unwrap();
    assert!(text.contains("set_media_path"), "{text}");
    assert!(text.contains("\"clips/new/VID_1.mp4\""), "{text}");
    assert!(text.contains("\"clips/old/VID_1.mp4\""), "{text}");
    must_fail(
        "an absolute path of the relink's in the history",
        text.contains(first.to_str().unwrap()),
    );
    let loaded = folder.load(name).unwrap();
    assert_eq!(loaded.history.clone().into_history(), h);

    // The folder moved whole: undo names the old file where it now is.
    let second = dir.0.join("second");
    std::fs::rename(&first, &second).unwrap();
    let folder = ProjectFolder::open(&second).unwrap();
    let loaded = folder.load(name).unwrap();
    assert_eq!(
        the_media(&loaded.project).path,
        second.join("clips/new/VID_1.mp4")
    );
    let mut q = loaded.project;
    let mut h = loaded.history.into_history();
    h.undo(&mut q).unwrap().unwrap();
    assert_eq!(the_media(&q).path, second.join("clips/old/VID_1.mp4"));

    // An op this build doesn't know: the history is unreadable, the
    // project opens.
    let history = second.join(".trip.spherecut.history");
    let text = std::fs::read_to_string(&history).unwrap();
    std::fs::write(&history, text.replace("set_media_path", "set_media_place")).unwrap();
    let loaded = folder.load(name).unwrap();
    assert!(
        matches!(&loaded.history, Kept::Unreadable(why) if why.contains("set_media_place")),
        "{:?}",
        loaded.history
    );
    assert_eq!(
        the_media(&loaded.project).path,
        second.join("clips/new/VID_1.mp4")
    );
}

/// A path under `/clips` from `n`: some a folder deeper, some with a
/// name of their own.
fn a_path(n: u64) -> PathBuf {
    let folder = ["/clips", "/clips/moved", "/elsewhere/deep/down"][(n % 3) as usize];
    Path::new(folder).join(format!("VID_{}.mp4", n % 5))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64)
    ))]

    /// Random relinks, each to a path and a copy of the file, as steps:
    /// each applies and its inverse undoes it, the project saved and
    /// loaded from its folder is equal, undoing every step gives the
    /// original back, and redoing them gives each state again.
    #[test]
    fn relinks_apply_undo_and_save(steps in prop::collection::vec((any::<u64>(), any::<u64>()), 1..12)) {
        let mut p = project();
        let original = p.clone();
        let m = the_media(&p).clone();
        let mut h = History::new();
        let mut states = vec![p.clone()];
        for (a, b) in &steps {
            let fingerprint = if b % 2 == 0 { m.fingerprint.clone() } else { copy_of(&m.fingerprint, *b) };
            let r = relink(the_media(&p), a_path(*a), &m.video, &fingerprint, None).unwrap();
            prop_assert_eq!(r.warning.is_some(), fingerprint != the_media(&p).fingerprint);
            let before = p.clone();
            let step = h.record(&mut p, "Relink", Origin::User, &[r.edit]).unwrap().clone();
            prop_assert_eq!(&the_media(&p).path, &a_path(*a));
            prop_assert!(undoes(&p, &step.inverse, &before));
            prop_assert!(p.validate().is_ok());
            let text = file::to_json(&p, Path::new("/clips")).unwrap();
            prop_assert_eq!(&file::from_json(&text, Path::new("/clips")).unwrap(), &p);
            states.push(p.clone());
        }
        for i in (0..states.len() - 1).rev() {
            prop_assert!(h.undo(&mut p).unwrap().is_some());
            prop_assert!(p.same_content(&states[i]));
        }
        prop_assert!(p.same_content(&original));
        for state in &states[1..] {
            prop_assert!(h.redo(&mut p).unwrap().is_some());
            prop_assert!(p.same_content(state));
        }
    }
}
