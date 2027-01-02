//! The media bin and the source view (m5-plan 6.2 and 6.4, M5.6): files
//! come into the bin from the Files pane and dropped on the window, each
//! one step, listed with their fields; the Info pane follows the bin's
//! selection; the search narrows the list; a media clips use isn't
//! removed. A media opened from the bin shows its own frames, with its
//! own playhead and marks kept per file, and the switch back shows the
//! sequence at its playhead. `,` and `.` and a cut dragged onto the
//! timeline make core's insert and overwrite, one step each, on the
//! tracks targeted. File ▸ Open Recent lists the files opened, newest
//! first, and refuses one that isn't there.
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
use egui::epaint::ViewportInPixels;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_tiles::Tile;
use spherecut_app::notices::NoticeKind;
use spherecut_app::viewer::DrawKey;
use spherecut_app::{Pane, SpherecutApp, insert, media_bin, recent, source_view, timeline_pane};
use spherecut_core::project::timeline::{self as ops, Cut};
use spherecut_core::project::{
    Clip, ClipAudio, ClipId, Edit, INITIAL_VIEW, Media, MediaId, Orientation, Output, Project,
    Range, Track, TrackId, TrackKind, file,
};
use spherecut_core::{FrameRate, StopToken, Time};
use spherecut_media::backend::{
    FfmpegBackend, MediaBackend, SeekMode, SeekOutcome, VideoFrame, VideoRequest,
};
use spherecut_media::project::project_media;
use spherecut_render::{Pixels, StillOptions, render_still};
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
    // An Insta360 LRV by its name alone: the bin refuses it unread.
    let lrv = elsewhere(|| {
        let lrv = dir.join(LRV);
        std::fs::write(&lrv, b"").unwrap();
        lrv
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

    // An LRV: its row's Add is off, and dropped, it is refused in words
    // that name its master, nothing probed (the review's third finding).
    // Control: the notice before the drop.
    let y = h.get_by_label(LRV).rect().center().y;
    let lrv_add = h
        .get_all_by_role_and_label(Role::Button, "Add")
        .find(|b| (b.rect().center().y - y).abs() < 4.0)
        .expect("an Add button on the LRV's row");
    assert!(
        lrv_add.accesskit_node().is_disabled(),
        "the LRV's Add is off"
    );
    let lrv_refused = |h: &H| match h.state().state.notices.get(&NoticeKind::Edit) {
        Some(n)
            if n.what.ends_with(LRV) && n.impact.contains("VID_20250101_120000_00_001.insv") =>
        {
            Ok(())
        }
        other => Err(format!("the Edit notice is {other:?}")),
    };
    must_fail("the notice before the drop", lrv_refused(&h));
    h.input_mut()
        .dropped_files
        .push(Arc::new(Dropped(lrv.clone())));
    h.step();
    lrv_refused(&h).unwrap();
    assert!(!h.state().state.bin.adding(), "nothing probed");
    assert_eq!(cursor(&h), steps + 3, "no step");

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
    // Above the open file's lines, not in their place, and Unselect
    // leaves those alone (the review's eighth finding). Control: the
    // block after Unselect.
    let _ = h.get_by_label("Stream 0");
    h.get_by_role_and_label(Role::Button, media_bin::UNSELECT)
        .click();
    h.step();
    h.step();
    assert_eq!(h.state().state.bin.selected, None);
    must_fail(
        "grid.mp4's block after Unselect",
        h.query_by_label("Media: grid.mp4").ok_or(()),
    );
    let _ = h.get_by_label("Stream 0");
    let label = media_bin::row_label(&row(&h, "grid.mp4").unwrap());
    h.get_by_label(&label).click();
    h.step();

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

    // A video dropped with a project: the project opens and the video is
    // named in a notice, not lost (the review's eleventh finding).
    let now = project(&h).clone();
    let saved = elsewhere(|| {
        let path = dir.join("saved.spherecut");
        file::save(&now, &path).unwrap();
        path
    });
    for f in [saved, other.clone()] {
        h.input_mut().dropped_files.push(Arc::new(Dropped(f)));
    }
    h.step();
    let n = h
        .state()
        .state
        .notices
        .get(&NoticeKind::Edit)
        .cloned()
        .unwrap();
    assert_eq!(n.what, "Not added to the bin: other.mp4", "{n:?}");
    assert!(n.impact.contains("dropped with a project"), "{n:?}");
}

/// An Insta360 LRV's name, whose master is `VID_20250101_120000_00_001.insv`.
const LRV: &str = "LRV_20250101_120000_01_001.lrv";

fn at(n: i64) -> Time {
    FrameRate::FPS_30.frame_to_time(n).unwrap()
}

/// `path`'s media entry, from its first video stream.
fn media_of(path: &Path) -> Media {
    elsewhere(|| {
        let request = VideoRequest {
            stream: Some(0),
            ..VideoRequest::default()
        };
        let info = FfmpegBackend::new()
            .open_video(path, &request)
            .unwrap()
            .info()
            .clone();
        project_media(spherecut_media::Source::path(path), path, &info).unwrap()
    })
}

/// `path`'s frame at `t`, decoded exactly by the library on its own.
fn frame_of(path: &Path, t: Time) -> Arc<VideoFrame> {
    elsewhere(|| {
        let mut d = FfmpegBackend::new()
            .open_video(path, &VideoRequest::default())
            .unwrap();
        let SeekOutcome::Frame { frame, .. } =
            d.seek(t, SeekMode::Exact, &StopToken::never()).unwrap()
        else {
            panic!("the seek stopped");
        };
        frame
    })
}

/// The viewer's rect in the rendered image.
fn viewport(h: &H, w: u32, ht: u32) -> ViewportInPixels {
    let rect = h
        .state()
        .state
        .viewer_rect
        .expect("the viewer was laid out");
    ViewportInPixels::from_points(&rect, h.ctx.pixels_per_point(), [w, ht])
}

/// Whether the viewer's pixels in `image` are `frame` rendered still
/// through `key`'s view at the viewer's size, byte for byte
/// (tests/timeline.rs's check).
fn is_still_of(
    gpu: &spherecut_render::Gpu,
    image: &image::RgbaImage,
    vp: &ViewportInPixels,
    frame: &VideoFrame,
    key: &DrawKey,
) -> Result<(), String> {
    let (w, ht) = (vp.width_px as u32, vp.height_px as u32);
    let still = render_still(
        gpu,
        frame,
        &key.view,
        (w, ht),
        StillOptions {
            filter: key.filter,
            ..StillOptions::default()
        },
    )
    .unwrap();
    let Pixels::Rgb8(want) = &still.pixels else {
        return Err("not an 8-bit still".into());
    };
    let raw = image.as_raw();
    let mut differ = 0usize;
    for y in 0..ht {
        for x in 0..w {
            let i = (((vp.top_px as u32 + y) * image.width() + vp.left_px as u32 + x) * 4) as usize;
            let j = ((y * w + x) * 3) as usize;
            if raw[i..i + 3] != want[j..j + 3] {
                differ += 1;
            }
        }
    }
    if differ == 0 {
        Ok(())
    } else {
        Err(format!("{differ} of {} pixels differ", w * ht))
    }
}

/// The grid's frames 0 to 5 at 0, then the other file's 0 to 11 at
/// frame 6, on V1: a sequence of two files, saved in `dir`. Its output is
/// 360, so that the viewer dims no part of its picture past a flat
/// output's frame, and the whole picture is the library's still.
fn two_files(dir: &Path, grid: &Path, other: &Path) -> (Project, PathBuf) {
    let mut p = Project::untitled(media_of(grid), INITIAL_VIEW).unwrap();
    let sequence = p.the_sequence().id;
    let track = p.the_sequence().tracks[0].id;
    let first = p.the_clip().id;
    p.apply(&[
        Edit::SetOutput {
            sequence,
            output: Output::Equirect {
                width: 3840,
                orientation: Orientation::IDENTITY,
            },
        },
        Edit::AddMedia {
            media: media_of(other),
        },
        Edit::SetClip {
            clip: first,
            at: None,
            start: None,
            end: Some(at(6)),
            track: None,
            audio: None,
        },
    ])
    .unwrap();
    let o = p.media()[1].id;
    p.apply(&[Edit::AddClip {
        track,
        clip: Clip {
            id: ClipId::NEW,
            media: o,
            source: Range {
                start: at(0),
                end: at(12),
            },
            at: at(6),
            markers: Vec::new(),
            view: INITIAL_VIEW.anim(at(0)),
            link: None,
            audio: ClipAudio::ON,
        },
    }])
    .unwrap();
    let path = dir.join("two.spherecut");
    elsewhere(|| file::save(&p, &path).unwrap());
    (p, path)
}

/// A bin row opened with a double click, a third of a second of the
/// harness's time after the last click, so that it isn't that click's
/// third.
fn double_click(h: &mut H, name: &str) {
    for _ in 0..20 {
        h.step();
    }
    let label = media_bin::row_label(&row(h, name).unwrap());
    let node = h.get_by_label(&label);
    node.click();
    node.click();
    h.step();
    h.step();
}

/// Step until the viewer has drawn the source's frame at `t` and the
/// source player rests.
fn until_source_at(h: &mut H, rs: &egui_wgpu::RenderState, t: Time) -> DrawKey {
    let began = Instant::now();
    loop {
        h.step();
        let s = &h.state().state;
        let rests = s
            .source
            .showing
            .as_ref()
            .is_some_and(|o| o.snapshot.state == spherecut_playback::PlayState::Paused);
        if let Some(k) = &s.shown
            && k.source == source_view::SOURCE_KEY
            && k.frames[0].time == t
            && source_view::at(s) == Some(t)
            && rests
            && common::last_drawn(rs).as_ref() == Some(k)
        {
            let k = k.clone();
            h.step();
            return k;
        }
        assert!(
            began.elapsed() < WAIT,
            "the source's frame at {t:?} within {WAIT:?} (at {:?})",
            source_view::at(s)
        );
        common::pace(Duration::from_millis(5));
    }
}

/// The switch over the viewer labelled `label`: the node with that
/// label inside the viewer's pane, above its picture.
fn switch(h: &mut H, label: &str) {
    let viewer = h.state().state.viewer_rect.unwrap();
    let ppp = h.ctx.pixels_per_point();
    let top = viewer.min.y / ppp;
    let left = viewer.min.x / ppp;
    let right = viewer.max.x / ppp;
    h.get_all_by_label(label)
        .find(|n| {
            let r = n.rect();
            r.center().y < top && r.center().x > left && r.center().x < right
        })
        .unwrap_or_else(|| panic!("the switch {label:?} over the viewer"))
        .click();
    // The pointer away, so that no tooltip covers the picture.
    h.hover_at(egui::pos2(900.0, 700.0));
}

/// A media opened from the bin with a double click shows in the viewer
/// in source mode: its frames are the library's decode of its file at
/// the source's time, rendered still through the view a new clip gets
/// (control: the other file's frame at that time), the keys stepping its
/// own playhead, and `I` and `O` marking its own In and Out. The switch
/// back shows the sequence at its playhead, through its clip's view, as
/// it was; the source opened again is at its kept playhead with its
/// marks, and another media's marks are its own.
#[test]
fn the_source_view_shows_its_media_with_its_own_playhead_and_marks() {
    let dir = folder("bin-source");
    let grid = small(&dir, "grid", Pattern::Grid, 512, 12, Audio::None);
    // A grid too, whose marker and counter move from frame to frame, at
    // another size.
    let other = small(&dir, "other", Pattern::Grid, 384, 18, Audio::None);
    let (saved, path) = two_files(&dir, &grid, &other);
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = window(&gpu, &rs, &dir, &path);
    common::step_until(&mut h, WAIT, "the sequence", |a| a.state.sequence_mode());
    show(&mut h, Pane::Bin);
    h.state_mut().state.seek_sequence(at(8), SeekMode::Exact);
    until(&mut h, "the sequence at frame 8", |a| {
        a.state.sequence_time() == Some(at(8)) && a.state.shown.is_some()
    });

    // Opened from the bin: the file's first frame, through a new clip's
    // view.
    double_click(&mut h, "other.mp4");
    assert!(source_view::showing(&h.state().state), "source mode");
    let key = until_source_at(&mut h, &rs, at(0));
    let image = h.render().unwrap();
    let vp = viewport(&h, image.width(), image.height());
    is_still_of(&gpu, &image, &vp, &frame_of(&other, at(0)), &key).unwrap();
    must_fail(
        "the grid's frame at the same time",
        is_still_of(&gpu, &image, &vp, &frame_of(&grid, at(0)), &key),
    );
    let view = &h.state().state.view;
    assert_eq!(
        (view.q, view.lens.hfov.to_degrees().round()),
        (glam::DQuat::IDENTITY, INITIAL_VIEW.fov_deg),
        "a new clip's view"
    );
    let _ = h.get_by_label("Source scrub bar");

    // Its own playhead and marks, by the keys.
    for _ in 0..3 {
        h.key_press(egui::Key::ArrowRight);
        h.step();
    }
    until_source_at(&mut h, &rs, at(3));
    h.key_press(egui::Key::I);
    h.step();
    for _ in 0..4 {
        h.key_press(egui::Key::ArrowRight);
        h.step();
    }
    let key = until_source_at(&mut h, &rs, at(7));
    h.key_press(egui::Key::O);
    h.step();
    assert_eq!(
        source_view::marks(&h.state().state),
        [Some(at(3)), Some(at(8))]
    );
    assert_eq!(
        source_view::cut(&h.state().state).map(|(_, r)| (r.start, r.end)),
        Some((at(3), at(8)))
    );
    let image = h.render().unwrap();
    is_still_of(&gpu, &image, &vp, &frame_of(&other, at(7)), &key).unwrap();
    must_fail(
        "the source's frame 3",
        is_still_of(&gpu, &image, &vp, &frame_of(&other, at(3)), &key),
    );
    assert_eq!(
        h.state().state.sequence_time(),
        Some(at(8)),
        "the sequence's playhead stays"
    );
    assert_eq!(project(&h), &saved, "no edit");

    // Back to the timeline: the sequence at its playhead, its clip's
    // frame through its clip's view. The source's player goes with the
    // source (the review's ninth finding; control: it is there before).
    must_fail(
        "the source player while the source shows",
        if h.state().state.source.has_player() {
            Err("it is there")
        } else {
            Ok(())
        },
    );
    switch(&mut h, source_view::TIMELINE);
    h.step();
    assert!(!source_view::showing(&h.state().state));
    assert!(!h.state().state.source.has_player(), "the player let go");
    let began = Instant::now();
    loop {
        h.step();
        let s = &h.state().state;
        if let Some(k) = &s.shown
            && k.source != source_view::SOURCE_KEY
            && common::last_drawn(&rs).as_ref() == Some(k)
        {
            break;
        }
        assert!(began.elapsed() < WAIT, "the sequence's picture again");
        common::pace(Duration::from_millis(5));
    }
    h.step();
    let key = h.state().state.shown.clone().unwrap();
    let image = h.render().unwrap();
    // The project's transport bar is taller than the source's.
    let vp = viewport(&h, image.width(), image.height());
    // Sequence frame 8 is the other file's frame 2.
    is_still_of(&gpu, &image, &vp, &frame_of(&other, at(2)), &key).unwrap();
    must_fail(
        "the source's frame 7",
        is_still_of(&gpu, &image, &vp, &frame_of(&other, at(7)), &key),
    );
    assert_eq!(h.state().state.sequence_time(), Some(at(8)));

    // Opened again by the switch: at its kept playhead, with its marks.
    switch(&mut h, &format!("{}other.mp4", source_view::SOURCE));
    h.step();
    until_source_at(&mut h, &rs, at(7));
    assert_eq!(
        source_view::marks(&h.state().state),
        [Some(at(3)), Some(at(8))]
    );

    // Another media's marks are its own, and each file keeps its own.
    double_click(&mut h, "grid.mp4");
    until_source_at(&mut h, &rs, at(0));
    assert_eq!(source_view::marks(&h.state().state), [None, None]);
    h.key_press(egui::Key::I);
    h.step();
    double_click(&mut h, "other.mp4");
    until_source_at(&mut h, &rs, at(7));
    assert_eq!(
        source_view::marks(&h.state().state),
        [Some(at(3)), Some(at(8))]
    );
    let kept = h.state().state.source.kept(&grid).unwrap();
    assert_eq!(kept.marks, [Some(at(0)), None]);

    // Played, the source asks for a pass every frame, and the export
    // and stitch jobs hear that the viewer plays (the review's first
    // finding). Control: the project's own state, all the old rule read,
    // says it is paused.
    h.key_press(egui::Key::Space);
    until(&mut h, "the source playing", |a| a.state.source.busy());
    h.step();
    assert!(h.state().state.every_pass(), "a pass every frame");
    assert!(h.ctx.requested_repaint_last_pass());
    assert!(h.state().state.viewer_plays());
    let s = &h.state().state;
    must_fail(
        "the project's state alone",
        if s.snapshot.want_play || s.snapshot.playing {
            Ok(())
        } else {
            Err("the project is paused")
        },
    );
    h.key_press(egui::Key::Space);
    h.step();

    // A project opened while the source shows: the source goes with the
    // project it was of, and the new project shows its own view, not the
    // one the last had (the review's sixth finding). Control: the check
    // on the old project's turned view.
    switch(&mut h, source_view::TIMELINE);
    h.step();
    h.state_mut().state.view.q = glam::DQuat::from_rotation_y(0.7);
    h.step();
    let untouched = |h: &H| {
        let q = h.state().state.view.q;
        if q.angle_between(glam::DQuat::IDENTITY) < 1e-9 {
            Ok(())
        } else {
            Err(format!("the view is turned: {q:?}"))
        }
    };
    must_fail("the project's turned view", untouched(&h));
    double_click(&mut h, "grid.mp4");
    assert!(source_view::showing(&h.state().state));
    let two = elsewhere(|| {
        let two = dir.join("again.spherecut");
        file::save(&saved, &two).unwrap();
        two
    });
    let generation = h.state().state.reframe.generation();
    h.state_mut().state.open(two);
    h.step();
    // The turn may have been kept as a step: its changes let go.
    if h.state().state.reframe.confirm.is_some() {
        h.state_mut().state.answer_confirm(false);
    }
    until(&mut h, "again.spherecut", |a| {
        a.state.reframe.generation() != generation
            && a.state.reframe.doc.is_some()
            && a.state.sequence_mode()
    });
    for _ in 0..3 {
        h.step();
    }
    assert!(!source_view::showing(&h.state().state));
    untouched(&h).unwrap();
}

/// The window's project is `want`.
fn is_cut(h: &H, want: &Project) -> Result<(), String> {
    if project(h).same_content(want) {
        Ok(())
    } else {
        Err("the window's project isn't core's cut".into())
    }
}

/// `base` with core's `insert` (or `overwrite`) of `media`'s `range` at
/// `at` on `track`, its sound on `audio`: the project the window's cut
/// should make, built here without the window's code.
fn cores_cut(
    base: &Project,
    insert: bool,
    media: MediaId,
    range: Range,
    at: Time,
    track: TrackId,
    audio: Option<TrackId>,
) -> Project {
    let cut = Cut {
        clip: Clip {
            id: ClipId::NEW,
            media,
            source: range,
            at: Time::ZERO,
            markers: Vec::new(),
            view: INITIAL_VIEW.anim(range.start),
            link: None,
            audio: ClipAudio::ON,
        },
        audio,
    };
    let planned = if insert {
        ops::insert(base, track, at, &cut)
    } else {
        ops::overwrite(base, track, at, &cut)
    }
    .unwrap();
    let mut p = base.clone();
    p.apply(&planned.edits).unwrap();
    p
}

/// The window's project is `want`, one step named `label` after
/// `steps`, and undo takes it back to `base`'s content. The project undo
/// leaves gives the next cut's ids, which go on past the step undone.
fn one_step_undone(h: &mut H, base: &Project, steps: usize, want: &Project, label: &str) {
    is_cut(h, want).unwrap_or_else(|e| panic!("{label}: {e}"));
    assert_eq!(cursor(h), steps + 1, "{label}: one step");
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert_eq!(doc.undo_label().as_deref(), Some(label));
    h.state_mut().state.undo();
    h.step();
    assert!(project(h).same_content(base), "{label}: undo restores");
    assert_eq!(cursor(h), steps);
}

/// The grid's one clip on V1, an empty A1 under it, and the tone in the
/// bin: a project of one clip, saved in `dir`.
fn one_clip_and_a_tone(dir: &Path, grid: &Path, tone: &Path) -> PathBuf {
    let mut p = Project::untitled(media_of(grid), INITIAL_VIEW).unwrap();
    let sequence = p.the_sequence().id;
    p.apply(&[
        Edit::AddTrack {
            sequence,
            track: Track {
                id: TrackId::NEW,
                kind: TrackKind::Audio,
                clips: Vec::new(),
                name: String::new(),
                muted: false,
                locked: false,
            },
            index: None,
        },
        Edit::AddMedia {
            media: media_of(tone),
        },
    ])
    .unwrap();
    let path = dir.join("one.spherecut");
    elsewhere(|| file::save(&p, &path).unwrap());
    path
}

/// The timeline's point at sequence frame `n`, `dx` points on, in the
/// middle of row `row` (V1 is row 0 here, A1 row 1).
fn spot(h: &H, n: i64, dx: f32, row: usize) -> egui::Pos2 {
    let s = &h.state().state;
    let (rect, view) = (s.timeline.rect.unwrap(), s.timeline.view.unwrap());
    let x = rect.left() + view.x_of(at(n)) + dx;
    egui::pos2(
        x,
        rect.top() + timeline_pane::RULER_PT + timeline_pane::TRACK_PT * (row as f32 + 0.5),
    )
}

/// A drag from `from` to `to`, in steps, let go there, with `modifiers`
/// held from the press on; the drop is looked at by `held` before it is
/// let go.
fn drag_drop(
    h: &mut H,
    from: egui::Pos2,
    to: egui::Pos2,
    modifiers: egui::Modifiers,
    held: impl FnOnce(&mut H),
) {
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.step();
    }
    h.hover_at(to);
    h.step();
    held(h);
    h.drop_at(to);
    h.step();
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
}

/// In the source view of a project of one clip, `,` inserts the
/// source's In to Out at the playhead on V1, its sound on A1, as core's
/// `insert` of that cut does, one step, and the window plays the
/// sequence it makes; undone, the one clip again, on the one player.
/// `.` overwrites as core's `overwrite` does. With A1's target switched
/// off in the timeline's header, `,` lays no sound. A bin row dragged
/// over V1 near the playhead shows core's plan there, snapped to the
/// playhead, and let go is core's overwrite, one step; the source bar's
/// handle dragged with Ctrl is core's insert. Controls: each check fails
/// on the project before its cut.
#[test]
fn insert_overwrite_and_drops_are_cores_cuts_on_the_targeted_tracks() {
    let dir = folder("bin-insert");
    let grid = small(&dir, "grid", Pattern::Grid, 512, 12, Audio::None);
    let tone = small(&dir, "tone", Pattern::Seam, 256, 18, Audio::Mono);
    let path = one_clip_and_a_tone(&dir, &grid, &tone);
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = window(&gpu, &rs, &dir, &path);
    common::until_project(&mut h);
    show(&mut h, Pane::Bin);
    let (v1, a1, tone_id) = {
        let p = project(&h);
        let t = &p.the_sequence().tracks;
        (t[0].id, t[1].id, p.media()[1].id)
    };
    // The project's playhead at frame 4 of its one clip.
    until(&mut h, "the one clip", |a| a.state.shown.is_some());
    h.state_mut().state.seek(at(4), SeekMode::Exact);
    until(&mut h, "frame 4", |a| {
        timeline_pane::playhead(&a.state) == at(4)
    });
    assert!(!h.state().state.sequence_mode(), "one clip, one player");

    // The tone in the source view, In at 2, Out after 7, its facts in.
    double_click(&mut h, "tone.mp4");
    until_source_at(&mut h, &rs, at(0));
    source_view::seek(&mut h.state_mut().state, at(2), SeekMode::Exact);
    until_source_at(&mut h, &rs, at(2));
    h.key_press(egui::Key::I);
    h.step();
    source_view::seek(&mut h.state_mut().state, at(7), SeekMode::Exact);
    until_source_at(&mut h, &rs, at(7));
    h.key_press(egui::Key::O);
    h.step();
    let range = Range {
        start: at(2),
        end: at(8),
    };
    assert_eq!(source_view::cut(&h.state().state), Some((tone_id, range)));
    until(&mut h, "the tone's facts", |a| {
        let m = a.state.reframe.doc.as_ref().unwrap().project.media()[1].clone();
        a.state.bin.facts(&m).is_some_and(|f| f.audio)
    });

    // `,`: core's insert, one step, and the sequence path.
    let base = project(&h).clone();
    let steps = cursor(&h);
    let want = cores_cut(&base, true, tone_id, range, at(4), v1, Some(a1));
    must_fail("the project before `,`", is_cut(&h, &want));
    must_fail("the playhead before `,`", playhead_is(&h, at(10)));
    h.key_press(egui::Key::Comma);
    h.step();
    until(&mut h, "the sequence path", |a| a.state.sequence_mode());
    assert!(source_view::showing(&h.state().state), "the source stays");
    // The playhead after the new clip (the review's nit), so that the
    // next `,` follows it.
    until(&mut h, "the playhead after the clip", |a| {
        a.state.sequence_time() == Some(at(10))
    });
    one_step_undone(&mut h, &base, steps, &want, insert::INSERT);
    until(&mut h, "the one player again", |a| !a.state.sequence_mode());
    h.state_mut().state.seek(at(4), SeekMode::Exact);
    until(&mut h, "frame 4 again", |a| {
        timeline_pane::playhead(&a.state) == at(4)
    });

    // `.`: core's overwrite, planned on the project as undo left it (its
    // next ids go on past the step undone).
    let base = project(&h).clone();
    let want = cores_cut(&base, false, tone_id, range, at(4), v1, Some(a1));
    must_fail("the project before `.`", is_cut(&h, &want));
    h.key_press(egui::Key::Period);
    h.step();
    is_cut(&h, &want).unwrap();
    assert_eq!(cursor(&h), steps + 1);
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert_eq!(doc.undo_label().as_deref(), Some(insert::OVERWRITE));

    // In the sequence now: A1's target switched off in its header; `,`
    // lays no sound.
    until(&mut h, "the timeline", |a| {
        a.state.sequence_mode() && a.state.timeline.rect.is_some()
    });
    h.state_mut().state.seek_sequence(at(4), SeekMode::Exact);
    until(&mut h, "the playhead", |a| {
        a.state.sequence_time() == Some(at(4))
    });
    let a1_y = spot(&h, 0, 0.0, 1).y;
    h.get_all_by_label("T")
        .find(|n| (n.rect().center().y - a1_y).abs() < 8.0)
        .expect("A1's target switch")
        .click();
    h.step();
    h.step();
    assert_eq!(insert::targeted(&h.state().state, TrackKind::Audio), None);
    let base = project(&h).clone();
    let steps = cursor(&h);
    let want = cores_cut(&base, true, tone_id, range, at(4), v1, None);
    must_fail(
        "the cut with its sound",
        is_cut(
            &h,
            &cores_cut(&base, true, tone_id, range, at(4), v1, Some(a1)),
        ),
    );
    h.key_press(egui::Key::Comma);
    h.step();
    one_step_undone(&mut h, &base, steps, &want, insert::INSERT);

    // A bin row dragged over V1 near the playhead: core's plan shown,
    // snapped to the playhead; let go, core's overwrite.
    h.state_mut().state.seek_sequence(at(4), SeekMode::Exact);
    until(&mut h, "the playhead", |a| {
        a.state.sequence_time() == Some(at(4))
    });
    let base = project(&h).clone();
    let want = cores_cut(&base, false, tone_id, range, at(4), v1, None);
    let from = h
        .get_by_label(&media_bin::row_label(&row(&h, "tone.mp4").unwrap()))
        .rect()
        .center();
    let to = spot(&h, 4, 3.0, 0);
    drag_drop(&mut h, from, to, egui::Modifiers::NONE, |h| {
        let d = h.state().state.timeline.drop.as_ref().expect("a cut held");
        assert_eq!(d.snapped, Some(at(4)), "snapped to the playhead");
        let put = d.put.as_ref().unwrap();
        assert_eq!(
            (put.insert, put.at, put.track, put.audio),
            (false, at(4), v1, None)
        );
        let shown = &d.planned.as_ref().unwrap().as_ref().unwrap().1;
        assert!(shown.same_content(&want), "the preview is core's plan");
        must_fail("the project while held", is_cut(h, &want));
    });
    one_step_undone(&mut h, &base, steps, &want, insert::OVERWRITE);

    // The source bar's handle dragged with Ctrl: core's insert.
    let base = project(&h).clone();
    let want = cores_cut(&base, true, tone_id, range, at(4), v1, None);
    let from = h.get_by_label(source_view::DRAG).rect().center();
    let to = spot(&h, 4, -3.0, 0);
    drag_drop(&mut h, from, to, egui::Modifiers::COMMAND, |h| {
        let d = h.state().state.timeline.drop.as_ref().expect("a cut held");
        assert!(d.put.as_ref().unwrap().insert, "Ctrl inserts");
    });
    one_step_undone(&mut h, &base, steps, &want, insert::INSERT);

    // V1 renamed while a bin row is held: let go, the cut is refused in
    // words and makes no step (the review's fifth finding). Control: the
    // notice before the release.
    let from = h
        .get_by_label(&media_bin::row_label(&row(&h, "tone.mp4").unwrap()))
        .rect()
        .center();
    let to = spot(&h, 4, 3.0, 0);
    drag_drop(&mut h, from, to, egui::Modifiers::NONE, |h| {
        assert!(h.state_mut().state.edit(
            "Rename track",
            &[Edit::SetTrack {
                track: v1,
                name: Some("Pictures".into()),
                muted: None,
                locked: None,
            }],
        ));
        h.step();
        must_fail("the notice while held", changed_refusal(h));
    });
    changed_refusal(&h).unwrap();
    assert_eq!(cursor(&h), steps + 1, "the rename alone");
    h.state_mut().state.undo();
    h.step();

    // With the bin's facts forgotten and the bin behind another tab, the
    // source player's word on sound (none: no output here) isn't taken,
    // and `,` with A1 targeted is refused until the facts are in; a
    // source opened asks for its facts, drawn or not (the review's
    // fourth finding). Control: the player says the tone has no sound.
    insert::toggle_target(&mut h.state_mut().state, a1, TrackKind::Audio);
    show(&mut h, Pane::Curves);
    {
        let s = &mut h.state_mut().state;
        s.bin.selected = None;
        s.bin.refresh();
    }
    h.step();
    let snapshot_sound = h
        .state()
        .state
        .source
        .showing
        .as_ref()
        .unwrap()
        .snapshot
        .has_audio;
    must_fail(
        "the player's word on the tone's sound",
        if snapshot_sound {
            Ok(())
        } else {
            Err("it says none")
        },
    );
    assert_eq!(insert::has_sound(&h.state().state, tone_id), None);
    let steps = cursor(&h);
    h.key_press(egui::Key::Comma);
    h.step();
    assert_eq!(cursor(&h), steps, "no cut without knowing its sound");
    switch(&mut h, source_view::TIMELINE);
    h.step();
    source_view::open(&mut h.state_mut().state, tone_id);
    until(&mut h, "the tone's facts, the bin undrawn", |a| {
        insert::has_sound(&a.state, tone_id) == Some(true)
    });

    // A 29.97 fps file's six frames at frame 4 of the 30 fps sequence:
    // six of the sequence's frames, every edge on its grid (the review's
    // second finding). Control: core's insert of the raw range.
    let ntsc_path = elsewhere(|| {
        media::write(
            &Spec {
                name: "ntsc".into(),
                pattern: Pattern::Grid,
                width: 256,
                height: 128,
                rate: FrameRate::FPS_29_97,
                frames: 18,
                codec: Codec::H264Lossless,
                spherical: true,
                audio: Audio::None,
                ..Spec::default()
            },
            &dir,
        )
        .unwrap()
    });
    media_bin::add(&mut h.state_mut().state, vec![ntsc_path.clone()]);
    until(&mut h, "ntsc.mp4 added", |a| {
        a.state
            .reframe
            .doc
            .as_ref()
            .is_some_and(|d| d.project.media().iter().any(|m| m.path == ntsc_path))
    });
    let ntsc = project(&h)
        .media()
        .iter()
        .find(|m| m.path == ntsc_path)
        .unwrap()
        .clone();
    source_view::open(&mut h.state_mut().state, ntsc.id);
    let five = FrameRate::FPS_29_97.frame_to_time(5).unwrap();
    until(&mut h, "the ntsc source", |a| {
        source_view::at(&a.state).is_some()
    });
    source_view::seek(&mut h.state_mut().state, five, SeekMode::Exact);
    until(&mut h, "its frame 5", |a| {
        source_view::at(&a.state) == Some(five)
    });
    h.key_press(egui::Key::O);
    h.step();
    insert::toggle_target(&mut h.state_mut().state, a1, TrackKind::Audio);
    h.state_mut().state.seek_sequence(at(4), SeekMode::Exact);
    until(&mut h, "the playhead at 4", |a| {
        a.state.sequence_time() == Some(at(4))
    });
    let base = project(&h).clone();
    let raw = Range {
        start: Time::ZERO,
        end: FrameRate::FPS_29_97.frame_to_time(6).unwrap(),
    };
    must_fail(
        "core's insert of the raw range",
        on_the_grid(&cores_cut(&base, true, ntsc.id, raw, at(4), v1, None)),
    );
    h.key_press(egui::Key::Comma);
    h.step();
    on_the_grid(project(&h)).unwrap();
    let put = h.state().state.timeline.last_put.clone().unwrap();
    assert_eq!((put.at, put.range.end), (at(4), at(6)));
}

/// Whether every clip's edges are on the 30 fps sequence's grid.
fn on_the_grid(p: &Project) -> Result<(), String> {
    for c in p.clips() {
        for t in [c.at, c.at.checked_add(c.duration()).unwrap()] {
            let n = FrameRate::FPS_30
                .time_to_frame(t, spherecut_core::Rounding::Nearest)
                .unwrap();
            if at(n) != t {
                return Err(format!("clip {} has an edge off the grid at {t:?}", c.id));
            }
        }
    }
    Ok(())
}

/// Whether the project's playhead is at `t`.
fn playhead_is(h: &H, t: Time) -> Result<(), String> {
    match timeline_pane::playhead(&h.state().state) {
        p if p == t => Ok(()),
        p => Err(format!("the playhead is at {p:?}")),
    }
}

/// The notice of a cut dropped on a project changed while it was held.
fn changed_refusal(h: &H) -> Result<(), String> {
    match h.state().state.notices.get(&NoticeKind::Edit) {
        Some(n) if n.impact.starts_with("the project changed during the drag") => Ok(()),
        other => Err(format!("the Edit notice is {other:?}")),
    }
}

/// File ▸ Open Recent opened, then its submenu.
fn open_recent_menu(h: &mut H) {
    if h.query_by_label(recent::OPEN_RECENT).is_none() {
        h.get_by_label("File").click();
        h.step();
        h.step();
    }
    h.get_by_label(recent::OPEN_RECENT).click();
    h.step();
    h.step();
}

/// Whether the submenu lists `labels` top to bottom.
fn in_order(h: &H, labels: &[String]) -> Result<(), String> {
    let mut ys = Vec::new();
    for label in labels {
        match h.query_by_label(label) {
            Some(n) => ys.push(n.rect().center().y),
            None => return Err(format!("no item {label:?}")),
        }
    }
    if ys.windows(2).all(|w| w[0] < w[1]) {
        Ok(())
    } else {
        Err(format!("{labels:?} are at {ys:?}"))
    }
}

/// The Project notice of a recent file that isn't there.
fn refused_open(h: &H, path: &Path) -> Result<(), String> {
    let name = path.file_name().unwrap().to_string_lossy();
    match h.state().state.notices.get(&NoticeKind::Project) {
        Some(n)
            if n.what == format!("{}: {name} not opened", recent::OPEN_RECENT)
                && n.impact.contains("isn't there") =>
        {
            Ok(())
        }
        other => Err(format!("the Project notice is {other:?}")),
    }
}

/// The open project's media's path.
fn opened(h: &H) -> Option<PathBuf> {
    let doc = h.state().state.reframe.doc.as_ref()?;
    doc.media().map(|m| m.path.clone())
}

/// File ▸ Open Recent (M5.6): the files the window opened, newest first,
/// a file opened again moved to the top; one that isn't there is listed
/// dimmed once the job's reading answers, and a click on it opens
/// nothing, a notice says why and it stays in the list (control: the
/// notice before the click; the list read bottom to top); Forget missing
/// files takes it out. The cap of ten is the module's unit test.
#[test]
fn open_recent_lists_the_last_files_and_refuses_a_missing_one() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let dir = folder("recent");
    let a = small(&dir, "a", Pattern::Grid, 384, 6, Audio::None);
    let b = small(&dir, "b", Pattern::Grid, 384, 6, Audio::None);
    let gone = dir.join("gone.mp4");
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.list_dirs = true;
    // The Files pane lists another folder, so that the menu's items are
    // the only widgets named after the files.
    parts.settings.last_dir = Some(folder("recent-files-pane"));
    parts.settings.recent = vec![gone.clone(), b.clone()];
    parts.open = vec![a.clone()];
    let mut h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 720.0], 1.0);
    until(&mut h, "a opened", |app| {
        app.state
            .reframe
            .doc
            .as_ref()
            .and_then(|d| d.media())
            .is_some()
    });
    assert_eq!(opened(&h).as_deref(), Some(a.as_path()));
    let recent = |h: &H| h.state().state.settings.recent.clone();
    assert_eq!(
        recent(&h),
        [a.clone(), gone.clone(), b.clone()],
        "the open first"
    );

    open_recent_menu(&mut h);
    until(&mut h, "the reading", |app| {
        app.state.recent.there(&gone).is_some()
    });
    let missing = format!("gone.mp4{}", recent::MISSING);
    let labels = ["a.mp4".to_owned(), missing.clone(), "b.mp4".to_owned()];
    in_order(&h, &labels).unwrap();
    let mut upside_down = labels.clone();
    upside_down.reverse();
    must_fail("the list read bottom to top", in_order(&h, &upside_down));
    assert_eq!(h.state().state.recent.there(&a), Some(true));

    must_fail("the notice before the click", refused_open(&h, &gone));
    h.get_by_label(&missing).click();
    h.step();
    h.step();
    refused_open(&h, &gone).unwrap();
    assert_eq!(opened(&h).as_deref(), Some(a.as_path()), "nothing opened");
    assert_eq!(recent(&h), [a.clone(), gone.clone(), b.clone()], "kept");

    open_recent_menu(&mut h);
    h.get_by_label("b.mp4").click();
    until(&mut h, "b opened", |app| {
        app.state
            .reframe
            .doc
            .as_ref()
            .and_then(|d| d.media())
            .is_some_and(|m| m.path == b)
    });
    assert_eq!(recent(&h), [b.clone(), a.clone(), gone.clone()], "b first");

    open_recent_menu(&mut h);
    h.get_by_label(recent::FORGET_MISSING).click();
    h.step();
    assert_eq!(recent(&h), [b, a.clone()], "the missing one forgotten");

    // With no project open, files dropped together: the first that can
    // make a project opens (not the LRV), and when it makes none, the
    // rest are named in a notice, not lost (the review's eleventh
    // finding).
    h.state_mut().state.close_project();
    h.step();
    assert!(h.state().state.reframe.doc.is_none());
    let (bogus, lrv) = elsewhere(|| {
        let bogus = dir.join("bogus.mp4");
        std::fs::write(&bogus, b"not a video").unwrap();
        let lrv = dir.join(LRV);
        std::fs::write(&lrv, b"").unwrap();
        (bogus, lrv)
    });
    for f in [lrv, bogus, a] {
        h.input_mut().dropped_files.push(Arc::new(Dropped(f)));
    }
    h.step();
    until(&mut h, "a.mp4 named", |app| {
        app.state
            .notices
            .get(&NoticeKind::Edit)
            .is_some_and(|n| n.what.ends_with("a.mp4"))
    });
    let n = h
        .state()
        .state
        .notices
        .get(&NoticeKind::Edit)
        .cloned()
        .unwrap();
    assert!(
        n.impact
            .starts_with("the file opened first made no project"),
        "{n:?}"
    );
    assert!(n.impact.contains(LRV), "the LRV named too: {n:?}");
}
