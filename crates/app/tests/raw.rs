//! The raw view (M1 plan section 7.8), through the UI: a camera's raw
//! file, two video streams of one size, opens on its best stream; once
//! the Info pane's probe has found the lenses, it opens again with both,
//! and the viewer shows them side by side and flat, each in its column
//! where `raw_place` puts it, pixel for pixel the flat still of its frame,
//! black around them. A drag there leaves the view alone, and a notice
//! says why the pictures aren't stitched, beside the lock's own notice
//! when the pair can't be locked (M3 plan section 9). The grid equirect
//! opened after is projected again, with neither notice. A file whose
//! one picture is tagged with a projection it isn't in opens flat, until
//! Edit ▸ Treat as equirect makes a project of it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use egui::epaint::ViewportInPixels;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::notices::{Notice, NoticeAction, NoticeKind};
use spherecut_app::panes::TREATED;
use spherecut_app::source::TREAT_AS_EQUIRECT;
use spherecut_app::viewer::{self, RawShown, ViewerResources};
use spherecut_app::{AppState, SpherecutApp};
use spherecut_core::cancel::StopToken;
use spherecut_core::project::Source;
use spherecut_core::{ManualClock, Rational, Time};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, NextFrame, SeekMode, VideoRequest};
use spherecut_media::encode::MuxedAs;
use spherecut_media::inject::{self, EntryEdit, TrackKind};
use spherecut_media::spherical::{Projection, write};
use spherecut_playback::lock::field;
use spherecut_playback::{LockStatus, PlayerSnapshot};
use spherecut_render::{Pixels, StillOptions, ViewParams, render_still};
use spherecut_synth::Pattern;
use spherecut_synth::media::{self, Codec, Spec};
use spherecut_testkit::control::must_fail;

/// Each lens's picture: square, as a dual-fisheye camera's are.
const LENS: (u32, u32) = (384, 384);

/// Two lenses, the grid and the seam pattern, in one Matroska file.
fn lenses_clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        let lens = |name: &str, pattern| {
            media::write(
                &Spec {
                    name: name.into(),
                    pattern,
                    width: LENS.0,
                    height: LENS.1,
                    frames: 12,
                    codec: Codec::H264Lossless,
                    ..Spec::default()
                },
                common::tmp(),
            )
            .unwrap()
        };
        let a = lens("lens-front", Pattern::Grid);
        let b = lens("lens-back", Pattern::Seam);
        spherecut_media::encode::mux_video_streams(&[&a, &b], &common::tmp().join("lenses.mkv"))
            .unwrap()
    })
}

/// Two lenses of 64² in one MP4 file, as tests/agents.rs writes a
/// camera's raw file: each track in its source's time base, so that the
/// frame lock reads the tables it compares, which the Matroska file of
/// [`lenses_clip`] has none of.
fn lenses_mp4() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        let dir = common::tmp().join("lenses-mp4");
        std::fs::create_dir_all(&dir).unwrap();
        let lens = |name: &str, pattern| {
            media::write(
                &Spec {
                    name: name.into(),
                    pattern,
                    width: 64,
                    height: 64,
                    frames: 30,
                    codec: Codec::H264Lossless,
                    ..Spec::default()
                },
                &dir,
            )
            .unwrap()
        };
        let a = lens("lens-a", Pattern::Grid);
        let b = lens("lens-b", Pattern::Seam);
        spherecut_media::encode::mux_video_streams_as(
            &[a.as_path(), b.as_path()],
            &dir.join("lenses.insv"),
            MuxedAs::Mp4,
        )
        .unwrap()
    })
}

/// What each raw view column shows.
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

fn viewport(h: &Harness<'_, SpherecutApp>, w: u32, ht: u32) -> ViewportInPixels {
    let rect = h
        .state()
        .state
        .viewer_rect
        .expect("the viewer was laid out");
    ViewportInPixels::from_points(&rect, h.ctx.pixels_per_point(), [w, ht])
}

#[test]
fn a_cameras_lenses_show_side_by_side_and_flat() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![lenses_clip().to_path_buf()];
    let mut h = common::harness(SpherecutApp::new(parts), &rs, [1000.0, 640.0], 1.25);

    common::step_until(&mut h, Duration::from_secs(20), "both lenses open", |a| {
        a.state.snapshot.streams.len() == 2
    });
    assert_eq!(h.state().state.columns(), 2);
    assert!(h.state().state.raw_view());
    let notice = h
        .state()
        .state
        .notices
        .get(&NoticeKind::Lenses)
        .expect("the lenses' notice");
    assert!(
        notice.what.contains("2 lenses side by side"),
        "{}",
        notice.what
    );
    // A Matroska pair has no timing tables to compare: its lock is
    // refused, and said so, beside the Lenses notice.
    common::step_until(&mut h, Duration::from_secs(20), "the lock's notice", |a| {
        a.state.notices.get(&NoticeKind::LockRefused).is_some()
    });
    let s = &h.state().state;
    assert_eq!(
        s.snapshot.lock.map(|l| l.status),
        Some(LockStatus::Refused {
            field: field::TIMING
        })
    );
    assert_eq!(
        s.notices
            .get(&NoticeKind::LockRefused)
            .map(Notice::copy_text),
        Some(Notice::lock_refused(field::TIMING).copy_text())
    );
    assert!(s.notices.get(&NoticeKind::Lenses).is_some());
    common::step_until(
        &mut h,
        Duration::from_secs(20),
        "both columns drawn",
        |_| {
            let last = raw_last(&rs);
            last.len() == 2 && last.iter().all(Option::is_some)
        },
    );
    // A pass more, so the notice's panel has settled the viewer's size.
    for _ in 0..3 {
        h.step();
    }

    let image = h.render().unwrap();
    let vp = viewport(&h, image.width(), image.height());
    let size = viewer::physical(&vp);
    let shown: Vec<RawShown> = raw_last(&rs).into_iter().map(Option::unwrap).collect();
    let player = h.state().state.player.as_ref().unwrap();
    let view = ViewParams::new(h.state().state.view.q, h.state().state.view.lens);
    let raw = image.as_raw();
    let at = |x: u32, y: u32| {
        let i = (((vp.top_px as u32 + y) * image.width() + vp.left_px as u32 + x) * 4) as usize;
        [raw[i], raw[i + 1], raw[i + 2]]
    };
    for (column, s) in shown.iter().enumerate() {
        assert_eq!(
            (s.origin, s.size),
            viewer::raw_place(size, 2, column, LENS),
            "column {column} in a {size:?} viewer"
        );
        let frame = player
            .cache()
            .get(column, s.key.frame.time)
            .expect("the frame shown is in the cache");
        let still = render_still(
            &gpu,
            &*frame,
            &view,
            s.size,
            StillOptions {
                filter: s.key.filter,
                flat: true,
                ..StillOptions::default()
            },
        )
        .unwrap();
        let Pixels::Rgb8(want) = &still.pixels else {
            panic!("an 8-bit still")
        };
        let (w, ht) = s.size;
        let mut differ = 0usize;
        let mut first = None;
        for y in 0..ht {
            for x in 0..w {
                let got = at(s.origin[0] + x, s.origin[1] + y);
                let j = ((y * w + x) * 3) as usize;
                if got[..] != want[j..j + 3] {
                    differ += 1;
                    first.get_or_insert((x, y, got, [want[j], want[j + 1], want[j + 2]]));
                }
            }
        }
        assert_eq!(
            differ, 0,
            "column {column}, {w}x{ht} at {:?}: {differ} pixels differ, the first {first:?}",
            s.origin
        );
    }
    // The two pictures differ, and the rest of the viewer is black.
    assert_ne!(
        at(shown[0].origin[0] + 5, shown[0].origin[1] + 5),
        at(shown[1].origin[0] + 5, shown[1].origin[1] + 5)
    );
    let inside = |s: &RawShown, x: u32, y: u32| {
        (s.origin[0]..s.origin[0] + s.size.0).contains(&x)
            && (s.origin[1]..s.origin[1] + s.size.1).contains(&y)
    };
    let mut lit = 0usize;
    let mut outside = 0usize;
    for y in 0..size.1 {
        for x in 0..size.0 {
            if shown.iter().any(|s| inside(s, x, y)) {
                continue;
            }
            outside += 1;
            if at(x, y) != [0, 0, 0] {
                lit += 1;
            }
        }
    }
    assert!(outside > 0, "the lenses leave the viewer's sides");
    assert_eq!(
        lit, 0,
        "{lit} of the {outside} pixels around the pictures aren't black"
    );

    // A drag leaves the view as it was.
    let q0 = h.state().state.view.q;
    let rect = h.state().state.viewer_rect.unwrap();
    let from = rect.center();
    h.drag_at(from);
    h.step();
    for k in 1..=4 {
        h.hover_at(from + egui::vec2(20.0 * k as f32, 10.0 * k as f32));
        h.step();
    }
    h.drop_at(from + egui::vec2(80.0, 40.0));
    h.step();
    assert_eq!(h.state().state.view.q, q0);
    assert!(h.state().state.drag.is_none());

    // The grid equirect: projected, the columns gone, the notices too.
    h.state_mut().state.open(common::grid_clip().to_path_buf());
    common::until_shown(&mut h, &rs);
    let s = &h.state().state;
    assert_eq!(s.columns(), 1);
    assert!(!s.raw_view());
    assert!(s.notices.get(&NoticeKind::Lenses).is_none());
    assert!(s.notices.get(&NoticeKind::LockRefused).is_none());
    assert!(s.notices.get(&NoticeKind::LensShort).is_none());
    assert!(raw_last(&rs).is_empty());
}

/// The lenses open after the probe, which lands while the file plays or
/// after it was moved: the reopened file goes on from there, playing or
/// paused as it was. The player runs on a [`ManualClock`], which moves
/// only when the test steps it, so that the file is seen at frame 6 and
/// then three frames on: on the system clock the six frames from 6 to
/// the clip's end last 200 ms, which a loaded box's passes can step
/// over, the file paused at its end before a pass sees it play.
#[test]
fn the_lenses_open_where_the_file_was() {
    let gpu = common::gpu();
    let frame = |k: i64| Time(Rational::new(k, 30).unwrap());
    // Both lenses show frame `k`, and the clock is there.
    let at = |s: &PlayerSnapshot, k: i64| {
        s.clock == frame(k)
            && s.shown.len() == 2
            && s.shown
                .iter()
                .all(|f| f.is_some_and(|f| f.time == frame(k)))
    };
    for play in [false, true] {
        let rs = common::render_state(&gpu);
        let clock = Arc::new(ManualClock::new(frame(1)));
        let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
        parts.clock = clock.clone();
        parts.open = vec![lenses_clip().to_path_buf()];
        let mut app = SpherecutApp::new(parts);
        // Before the first pass, which takes the probe's lenses.
        app.state.seek(frame(6), SeekMode::Exact);
        if play {
            app.state.player.as_ref().unwrap().play();
        }
        let mut h = common::harness(app, &rs, [800.0, 600.0], 1.0);
        // The reopen asks for play as it opens, or doesn't; a play's
        // clock runs once its seek has landed.
        let what = format!("frame 6, playing: {play}");
        common::step_until(&mut h, Duration::from_secs(20), &what, |a| {
            let s = &a.state.snapshot;
            s.streams.len() == 2 && at(s, 6) && s.playing == play
        });
        assert_eq!(h.state().state.snapshot.want_play, play, "playing: {play}");
        // Three frames on: a file that plays goes there, a paused one's
        // clock doesn't move.
        clock.step(3);
        let to = if play { 9 } else { 6 };
        let what = format!("frame {to}, playing: {play}");
        common::step_until(&mut h, Duration::from_secs(20), &what, |a| {
            at(&a.state.snapshot, to)
        });
        let s = &h.state().state.snapshot;
        assert_eq!(
            (s.playing, s.want_play, s.at_end),
            (play, play, false),
            "playing: {play}"
        );
    }
}

/// A camera's raw MP4 opens its two lenses locked (m3-plan section 9):
/// once both show, the snapshot's lock is `Locked` and both lenses show
/// one frame time. It still shows as its lenses, now because it has no
/// calibration: its report names no camera, so it has no rig to stitch
/// by (M3 plan 13.2). Its control, the Matroska file, which has no
/// tables to compare, is not locked.
#[test]
fn the_raw_view_locks_an_mp4_pair() {
    let gpu = common::gpu();
    // The lock's status once both lenses show a frame and the lock has
    // settled, and the times they show.
    let opened = |clip: &Path| {
        let rs = common::render_state(&gpu);
        let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
        parts.open = vec![clip.to_path_buf()];
        let mut h = common::harness(SpherecutApp::new(parts), &rs, [800.0, 600.0], 1.0);
        common::step_until(&mut h, Duration::from_secs(20), "both lenses show", |a| {
            let s = &a.state.snapshot;
            s.streams.len() == 2
                && s.shown.len() == 2
                && s.shown.iter().all(Option::is_some)
                && s.lock.is_some_and(|l| l.status != LockStatus::Pending)
        });
        assert!(h.state().state.raw_view());
        let s = &h.state().state.snapshot;
        let times: Vec<_> = s.shown.iter().flatten().map(|f| f.time).collect();
        (s.lock.map(|l| l.status), times)
    };
    let (status, times) = opened(lenses_mp4());
    assert_eq!(status, Some(LockStatus::Locked));
    assert!(times.len() == 2 && times[0] == times[1], "{times:?}");

    // Control: the Matroska file's lenses open, but not locked.
    let (status, _) = opened(lenses_clip());
    must_fail(
        "the Matroska file is Locked",
        status == Some(LockStatus::Locked),
    );
    assert_eq!(status, Some(LockStatus::Refused { field: "timing" }));
}

/// The grid equirect of [`common::grid_clip`] with a tag that isn't its
/// picture's: a cubemap's, one stream.
fn mistagged_clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        let plain = media::write(
            &Spec {
                name: "grid-untagged".into(),
                width: 1024,
                height: 512,
                frames: 12,
                codec: Codec::H264Lossless,
                ..Spec::default()
            },
            common::tmp(),
        )
        .unwrap();
        let cube = Projection::Cubemap {
            layout: 0,
            padding: 0,
        };
        let out = common::tmp().join("grid-mistagged.mp4");
        let boxes = EntryEdit {
            track: TrackKind::Video,
            boxes: write::sv3d("t", &cube).unwrap(),
        };
        inject::inject(&plain, &out, &[boxes]).unwrap();
        out
    })
}

type H = Harness<'static, SpherecutApp>;

/// The viewer's pixels, every notice dismissed so that two windows lay
/// out alike, and the pointer, which kittest draws, taken away.
fn viewer_pixels(h: &mut H) -> image::RgbaImage {
    let s = &mut h.state_mut().state;
    let kinds: Vec<_> = s.notices.all().iter().map(|n| n.kind.clone()).collect();
    for k in kinds {
        s.notices.dismiss(&k);
    }
    h.remove_cursor();
    h.step();
    h.step();
    let image = h.render().unwrap();
    let vp = viewport(h, image.width(), image.height());
    image::imageops::crop_imm(
        &image,
        vp.left_px.unsigned_abs(),
        vp.top_px.unsigned_abs(),
        vp.width_px.unsigned_abs(),
        vp.height_px.unsigned_abs(),
    )
    .to_image()
}

fn same_pixels(a: &image::RgbaImage, b: &image::RgbaImage) -> Result<(), String> {
    if a.dimensions() != b.dimensions() {
        return Err(format!("{:?} against {:?}", a.dimensions(), b.dimensions()));
    }
    let off: Vec<_> = a
        .enumerate_pixels()
        .filter(|(x, y, p)| *p != b.get_pixel(*x, *y))
        .map(|(x, y, p)| (x, y, p.0, b.get_pixel(x, y).0))
        .collect();
    if let (Some(first), Some(last)) = (off.first(), off.last()) {
        return Err(format!(
            "{} pixels differ, from {first:?} to {last:?}",
            off.len()
        ));
    }
    Ok(())
}

/// The window's whole export to `out`, and its first frame, flat, at 480 by 270.
fn exported(h: &mut H, gpu: &spherecut_render::Gpu, out: &Path) -> Vec<u8> {
    h.state_mut()
        .state
        .export_span(out.to_path_buf(), None, true);
    common::step_until(h, Duration::from_secs(60), "the export", |a| {
        !a.state.export.running() && a.state.export.last.is_some()
    });
    let last = &h.state().state.export.last;
    assert!(matches!(last, Some(Ok(_))), "{last:?}");
    first_frame(gpu, out)
}

/// The first frame of the file at `path`, flat, at 480 by 270.
fn first_frame(gpu: &spherecut_render::Gpu, path: &Path) -> Vec<u8> {
    let frame = std::thread::scope(|s| {
        s.spawn(|| {
            let mut d = FfmpegBackend::new()
                .open_video(path, &VideoRequest::default())
                .unwrap();
            match d.next_frame(&StopToken::never()).unwrap() {
                NextFrame::Frame(f) => f,
                _ => panic!("{path:?} has no frame"),
            }
        })
        .join()
        .unwrap()
    });
    let options = StillOptions {
        flat: true,
        ..StillOptions::default()
    };
    let view = ViewParams::equirect(glam::DQuat::IDENTITY);
    let still = render_still(gpu, &*frame, &view, (480, 270), options).unwrap();
    let Pixels::Rgb8(rgb) = still.pixels else {
        panic!("an 8-bit still")
    };
    rgb
}

/// Two encodes of one picture: a mean difference under 1 LSB.
fn one_picture(a: &[u8], b: &[u8]) -> Result<(), String> {
    assert_eq!(a.len(), b.len());
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    let mean = sum as f64 / a.len() as f64;
    if mean >= 1.0 {
        return Err(format!("{mean} LSB apart on average"));
    }
    Ok(())
}

/// Shown flat for its tag: no project and none on its way, the raw view,
/// one column, and the notice with its button.
fn flat_for_its_tag(s: &AppState) -> Result<(), String> {
    if s.reframe.doc.is_some() || s.reframe.pending() {
        return Err("a project".into());
    }
    if !s.raw_view() || s.columns() != 1 {
        return Err("no flat picture".into());
    }
    let n = s.notices.get(&NoticeKind::NotEquirect).ok_or("no notice")?;
    if n.action != Some(NoticeAction::TreatAsEquirect) || !n.impact.contains("a cubemap") {
        return Err(format!("the notice is {n:?}"));
    }
    Ok(())
}

/// Shown as an equirect by its project, whose notice says so.
fn treated(s: &AppState) -> Result<(), String> {
    let doc = s.reframe.doc.as_ref().ok_or("no project")?;
    let media = doc.media().ok_or("no media")?;
    if media.source != (Source::Equirect {})
        || media.path.canonicalize().ok() != mistagged_clip().canonicalize().ok()
    {
        return Err("another media".into());
    }
    if s.raw_view() {
        return Err("shown flat".into());
    }
    let n = s.notices.get(&NoticeKind::NotEquirect).ok_or("no notice")?;
    if n.what != TREATED || n.action.is_some() {
        return Err(format!("the notice is {n:?}"));
    }
    Ok(())
}

/// Edit ▸ opened, and whether "Treat as equirect" is enabled there.
fn treat_enabled(h: &mut H) -> Result<(), String> {
    h.get_by_label("Edit").click();
    h.step();
    h.step();
    if h.get_by_label(TREAT_AS_EQUIRECT)
        .accesskit_node()
        .is_disabled()
    {
        return Err("Treat as equirect is disabled".into());
    }
    Ok(())
}

fn until_flat(h: &mut H, rs: &egui_wgpu::RenderState) {
    common::step_until(h, Duration::from_secs(20), "the flat picture", |a| {
        flat_for_its_tag(&a.state).is_ok() && raw_last(rs).iter().flatten().count() == 1
    });
}

fn until_treated(h: &mut H, rs: &egui_wgpu::RenderState) {
    common::step_until(h, Duration::from_secs(20), "the equirect", |a| {
        treated(&a.state).is_ok()
    });
    common::until_shown(h, rs);
}

/// A file of one stream tagged as a cubemap, whose picture is the grid
/// equirect (docs/PROMPT.md's "let me tag a file as equirect when it
/// isn't"; M3 plan 18.2): it opens flat with no project, and Edit ▸ Treat
/// as equirect makes an untitled project of it, whose viewer is the
/// rightly tagged file's byte for byte, as its export is but for the
/// encoder's noise; saved and
/// opened again it is still treated so, and the file opened by itself is
/// flat again, where the notice's button does what the menu does.
/// Controls: the flat check on the treated file and the treated check on
/// the flat one, the picture check before the menu's click, and the menu
/// item on the rightly tagged file, disabled.
#[test]
fn a_wrongly_tagged_file_is_treated_as_equirect() {
    let gpu = common::gpu();

    // The rightly tagged file's own window.
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![common::grid_clip().to_path_buf()];
    let mut h: H = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    common::until_project(&mut h);
    common::until_shown(&mut h, &rs);
    let want = viewer_pixels(&mut h);
    must_fail(
        "a tagged equirect's Treat as equirect is enabled",
        treat_enabled(&mut h),
    );
    let want_export = exported(&mut h, &gpu, &common::tmp().join("tagged-export.mp4"));
    drop(h);

    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    // By a relative path, as a shell gives it.
    let up: PathBuf = std::env::current_dir()
        .unwrap()
        .components()
        .skip(1)
        .map(|_| "..")
        .collect();
    let relative = up.join(mistagged_clip().strip_prefix("/").unwrap());
    assert!(relative.is_relative() && relative.exists(), "{relative:?}");
    parts.open = vec![relative];
    let mut h: H = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    until_flat(&mut h, &rs);
    must_fail("a flat file is treated", treated(&h.state().state));
    let flat = viewer_pixels(&mut h);
    must_fail(
        "the flat picture is the equirect's",
        same_pixels(&flat, &want),
    );

    treat_enabled(&mut h).unwrap();
    h.get_by_label(TREAT_AS_EQUIRECT).click();
    h.step();
    until_treated(&mut h, &rs);
    must_fail("a treated file is flat", flat_for_its_tag(&h.state().state));
    let got = viewer_pixels(&mut h);
    same_pixels(&got, &want).unwrap();

    // The window's export of it is the rightly tagged file's.
    let got = exported(&mut h, &gpu, &common::tmp().join("mistagged-export.mp4"));
    one_picture(&got, &want_export).unwrap();
    must_fail(
        "the flat picture is the export",
        one_picture(&first_frame(&gpu, mistagged_clip()), &want_export),
    );

    // Saved, the file by itself, then the project.
    let project = common::tmp().join("mistagged.spherecut");
    h.state_mut().state.save_to(project.clone(), true);
    common::step_until(&mut h, Duration::from_secs(20), "the save", |a| {
        !a.state.reframe.pending()
    });
    assert!(project.exists());
    h.state_mut().state.open(mistagged_clip().to_path_buf());
    until_flat(&mut h, &rs);
    h.get_by_label(TREAT_AS_EQUIRECT).click();
    h.step();
    until_treated(&mut h, &rs);
    h.state_mut().state.open(project.clone());
    common::step_until(&mut h, Duration::from_secs(20), "the project", |a| {
        let doc = a.state.reframe.doc.as_ref();
        doc.is_some_and(|d| d.path.as_deref() == Some(&project)) && treated(&a.state).is_ok()
    });
}
