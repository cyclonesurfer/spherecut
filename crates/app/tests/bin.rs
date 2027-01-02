//! The media bin and the source view (m5-plan 6.2 and 6.4, M5.6): files
//! come into the bin from the Files pane and dropped on the window, each
//! one step, listed with their fields; the Info pane follows the bin's
//! selection; the search narrows the list; a media clips use isn't
//! removed.
//!
//! One binary for the slice's window tests, a `Why::Cost` line of the
//! heavy set (`xtask/src/heavy.rs`): each test is a window on lavapipe
//! waiting for probes and decodes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use egui_tiles::Tile;
use spherecut_app::notices::NoticeKind;
use spherecut_app::{Pane, SpherecutApp, media_bin};
use spherecut_core::project::Project;
use spherecut_media::backend::FfmpegBackend;
use spherecut_synth::Pattern;
use spherecut_synth::media::{self, Audio, Codec, Spec};
use spherecut_testkit::control::must_fail;

type H = Harness<'static, SpherecutApp>;

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(20);

/// Runs `f` on a thread of its own, off the thread the window marks as
/// its UI thread: a test's disk work.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// A small lossless file of `pattern` in `dir`, `width` × `width / 2`,
/// `frames` at 30 fps, with spherical metadata and `audio`.
fn small(
    dir: &Path,
    name: &str,
    pattern: Pattern,
    width: u32,
    frames: u32,
    audio: Audio,
) -> PathBuf {
    elsewhere(|| {
        media::write(
            &Spec {
                name: name.into(),
                pattern,
                width,
                height: width / 2,
                frames,
                codec: Codec::H264Lossless,
                spherical: true,
                audio,
                ..Spec::default()
            },
            dir,
        )
        .unwrap()
    })
}

/// A folder of this test's own under the binary's, emptied.
fn folder(name: &str) -> PathBuf {
    elsewhere(|| {
        let dir = common::tmp().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    })
}

/// A window of 960 × 720 points over FFmpeg's backend, its Files pane
/// listing `dir`, with `open` opened as the command line opens it.
fn window(gpu: &spherecut_render::Gpu, rs: &egui_wgpu::RenderState, dir: &Path, open: &Path) -> H {
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.list_dirs = true;
    parts.settings.last_dir = Some(dir.to_path_buf());
    parts.open = vec![open.to_path_buf()];
    common::harness(SpherecutApp::new(parts), rs, [960.0, 720.0], 1.0)
}

/// `pane`'s tab brought forward.
fn show(h: &mut H, pane: Pane) {
    h.state_mut()
        .tree
        .make_active(|_, tile| matches!(tile, Tile::Pane(p) if *p == pane));
    h.step();
    h.step();
}

/// Step until `done`, or fail after [`WAIT`].
fn until(h: &mut H, what: &str, done: impl Fn(&SpherecutApp) -> bool) {
    let began = Instant::now();
    while !done(h.state()) {
        h.step();
        assert!(began.elapsed() < WAIT, "{what}: not within {WAIT:?}");
        common::pace(Duration::from_millis(5));
    }
    h.step();
}

fn project(h: &H) -> &Project {
    &h.state().state.reframe.doc.as_ref().unwrap().project
}

fn cursor(h: &H) -> usize {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .history
        .cursor()
}

fn media_count(a: &SpherecutApp) -> usize {
    a.state
        .reframe
        .doc
        .as_ref()
        .map_or(0, |d| d.project.media().len())
}

/// The bin's row of the file named `name`, with the search as it is.
fn row(h: &H, name: &str) -> Option<media_bin::Row> {
    media_bin::rows(&h.state().state)
        .into_iter()
        .find(|r| r.name == name)
}

/// The Files pane's Add button on `name`'s row.
fn add_button(h: &H, name: &str) {
    let y = h.get_by_label(name).rect().center().y;
    h.get_all_by_role_and_label(Role::Button, "Add")
        .find(|b| (b.rect().center().y - y).abs() < 4.0)
        .expect("an Add button on the row")
        .click();
}

/// A file dropped on the window, as eframe hands one over.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("the window never reads a dropped file".into())
    }
}

/// Whether the bin lists a row for the file named `name`: its widget, by
/// its label.
fn listed(h: &H, name: &str) -> Result<(), String> {
    let r = media_bin::rows(&h.state().state);
    let label = match r.iter().find(|r| r.name == name) {
        Some(r) => media_bin::row_label(r),
        None => return Err(format!("no row of {name}")),
    };
    h.query_by_label(&label)
        .map(|_| ())
        .ok_or_else(|| format!("no widget {label:?}"))
}

/// Files come into the bin by the Files pane's Add, a drop on the
/// window and a drag of a Files pane row onto the bin, each one "Add
/// media" step, listed with their fields once their facts are in, an
/// offline file said so after Check files; the Info pane follows the bin's
/// selection (control: another row's); the search narrows the list
/// (control: the row listed without it); a media a clip uses isn't
/// removed, the notice naming the clip, and one no clip uses is, one
/// step, which undo gives back.
#[test]
fn files_come_into_the_bin_and_the_bin_lists_searches_and_removes() {
    let dir = folder("bin-add");
    let grid = small(&dir, "grid", Pattern::Grid, 512, 12, Audio::None);
    let other = small(&dir, "other", Pattern::Seam, 384, 18, Audio::None);
    let tone = small(&dir, "tone", Pattern::Seam, 256, 12, Audio::Mono);
    let spare = elsewhere(|| {
        let spare = dir.join("spare.mp4");
        std::fs::copy(&other, &spare).unwrap();
        spare
    });
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = window(&gpu, &rs, &dir, &grid);
    common::until_project(&mut h);
    show(&mut h, Pane::Files);
    show(&mut h, Pane::Bin);
    until(&mut h, "the listing", |_| true);
    let began = Instant::now();
    while h.query_by_label("other.mp4").is_none() {
        h.step();
        assert!(began.elapsed() < WAIT, "the Files pane lists the folder");
    }
    listed(&h, "grid.mp4").unwrap();

    // By the Files pane's Add.
    let steps = cursor(&h);
    add_button(&h, "other.mp4");
    until(&mut h, "other.mp4 added", |a| media_count(a) == 2);
    assert_eq!(cursor(&h), steps + 1, "one step");
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert_eq!(doc.undo_label().as_deref(), Some(media_bin::ADD_MEDIA));

    // By a drop on the window.
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(tone.clone())));
    h.step();
    until(&mut h, "tone.mp4 added", |a| media_count(a) == 3);
    assert_eq!(cursor(&h), steps + 2, "one step");

    // By a drag of a Files pane row onto the bin.
    let from = h.get_by_label("spare.mp4").rect().center();
    let grid_row = media_bin::row_label(&row(&h, "grid.mp4").unwrap());
    let to = h.get_by_label(&grid_row).rect().center() + egui::vec2(0.0, 60.0);
    h.drag_at(from);
    h.step();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.step();
    }
    h.drop_at(to);
    h.step();
    until(&mut h, "spare.mp4 added", |a| media_count(a) == 4);
    assert_eq!(cursor(&h), steps + 3, "one step");

    // The fields, once each file's facts are in.
    until(&mut h, "the facts", |a| {
        media_bin::rows(&a.state).iter().all(|r| r.known)
    });
    let bytes = elsewhere(|| std::fs::metadata(&other).unwrap().len());
    let r = row(&h, "other.mp4").unwrap();
    assert_eq!(
        (
            r.duration.as_str(),
            r.size.as_str(),
            r.rate.as_str(),
            r.bytes.clone()
        ),
        (
            "00:00:00.600",
            "384×192",
            "30 fps",
            format!("{:.0} kB", bytes as f64 / 1e3)
        )
    );
    assert_eq!((r.camera, r.proxy, r.offline), (None, None, None));
    for name in ["grid.mp4", "other.mp4", "tone.mp4", "spare.mp4"] {
        listed(&h, name).unwrap();
    }
    let tone_media = project(&h)
        .media()
        .iter()
        .find(|m| m.path == tone)
        .cloned()
        .unwrap();
    assert!(h.state().state.bin.facts(&tone_media).unwrap().audio);

    // A file gone from its folder is offline, after Check files.
    elsewhere(|| std::fs::remove_file(&spare).unwrap());
    h.get_by_role_and_label(Role::Button, "Check files").click();
    until(&mut h, "spare.mp4 offline", |a| {
        media_bin::rows(&a.state)
            .iter()
            .any(|r| r.name == "spare.mp4" && r.offline.is_some())
    });
    assert_eq!(
        row(&h, "spare.mp4").unwrap().offline.as_deref(),
        Some("offline: the file isn't there")
    );

    // The Info pane follows the selection.
    show(&mut h, Pane::Info);
    let label = media_bin::row_label(&row(&h, "other.mp4").unwrap());
    h.get_by_label(&label).click();
    h.step();
    until(&mut h, "other.mp4's probe", |a| {
        media_bin::info_of(&a.state).is_some_and(|(_, f)| f.is_some())
    });
    let _ = h.get_by_label("Media: other.mp4");
    assert!(
        h.query_by_label_contains("384x192").is_some(),
        "the probe's text is other.mp4's"
    );
    let label = media_bin::row_label(&row(&h, "grid.mp4").unwrap());
    h.get_by_label(&label).click();
    h.step();
    h.step();
    let _ = h.get_by_label("Media: grid.mp4");
    must_fail(
        "other.mp4's name after grid.mp4 was selected",
        h.query_by_label("Media: other.mp4").ok_or(()),
    );

    // The search narrows the list, by name.
    listed(&h, "grid.mp4").unwrap();
    h.state_mut().state.bin.search = "OTH".into();
    h.step();
    h.step();
    listed(&h, "other.mp4").unwrap();
    must_fail("grid.mp4 under a search for OTH", listed(&h, "grid.mp4"));
    h.state_mut().state.bin.search.clear();
    h.step();
    h.step();

    // A media a clip uses isn't removed; the notice names the clip.
    let before = project(&h).clone();
    let steps = cursor(&h);
    let clip = before.the_clip().id;
    h.get_by_role_and_label(Role::Button, "Remove from bin")
        .click();
    h.step();
    h.step();
    let notice = h
        .state()
        .state
        .notices
        .get(&NoticeKind::Edit)
        .cloned()
        .expect("a notice");
    assert_eq!(notice.what, "Remove media: not done");
    assert!(
        notice
            .impact
            .starts_with(&format!("clip {clip} on V1 at 00:00:00.000 uses grid.mp4")),
        "{}",
        notice.impact
    );
    assert_eq!(project(&h), &before);
    assert_eq!(cursor(&h), steps);

    // One no clip uses is, one step, and undo gives it back.
    let label = media_bin::row_label(&row(&h, "tone.mp4").unwrap());
    h.get_by_label(&label).click();
    h.step();
    h.get_by_role_and_label(Role::Button, "Remove from bin")
        .click();
    h.step();
    h.step();
    assert_eq!(media_count(h.state()), 3);
    assert_eq!(cursor(&h), steps + 1);
    assert!(row(&h, "tone.mp4").is_none());
    h.state_mut().state.undo();
    h.step();
    assert_eq!(project(&h).media(), before.media(), "undo gives it back");
}
