//! The timeline in the window (m5-plan 6.1, M5.5, D125): a project of
//! several clips from two files plays through `SequencePlayer`, each
//! frame drawn through its own clip's view, a gap black; an edit that
//! makes one clip several switches paths at the playhead; and the
//! timeline pane lists the tracks and clips, and each of its tools,
//! driven by the pointer and the keys, makes the project core's plan of
//! the gesture as one undo step, Escape leaving a drag, with snapping
//! on and off.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::epaint::ViewportInPixels;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::SpherecutApp;
use spherecut_app::timeline_pane;
use spherecut_app::viewer::DrawKey;
use spherecut_core::project::timeline::{self as ops};
use spherecut_core::project::{
    Clip, ClipId, Edit, INITIAL_VIEW, InitialView, Media, MediaId, Orientation, Project, Range,
    file,
};
use spherecut_core::{FrameRate, StopToken, Time};
use spherecut_media::backend::{
    FfmpegBackend, MediaBackend, SeekMode, SeekOutcome, VideoFrame, VideoRequest,
};
use spherecut_media::project::project_media;
use spherecut_render::{Pixels, StillOptions, render_still};
use spherecut_synth::Pattern;
use spherecut_synth::media::{self, Codec, Spec};
use spherecut_testkit::control::must_fail;

type H = Harness<'static, SpherecutApp>;

const R: FrameRate = FrameRate::FPS_30;

fn at(n: i64) -> Time {
    R.frame_to_time(n).unwrap()
}

/// Runs `f` on a thread of its own, off the thread the window marks as
/// its UI thread (`agents.rs`'s `elsewhere`): a test's disk work.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// A small file of `pattern`, `width` × `width / 2`, `frames` at 30
/// fps, lossless, with spherical metadata.
fn small(name: &str, pattern: Pattern, width: u32, frames: u32) -> PathBuf {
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
                ..Spec::default()
            },
            common::tmp(),
        )
        .unwrap()
    })
}

/// A grid equirect of 12 frames, 512 × 256: smaller than
/// `common::grid_clip`, whose write is most of a test's time here.
fn grid_clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| small("grid-timeline", Pattern::Grid, 512, 12))
}

/// A second file beside the grid, told apart from it by its size and
/// pattern: 384 × 192, 18 frames.
fn other_clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| small("other-timeline", Pattern::Seam, 384, 18))
}

/// `path`'s media entry, from its first video stream.
fn media_of(path: &Path) -> Media {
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
}

/// A view looking `yaw` degrees round, keyed at `start`.
fn view_at(yaw: f64, start: Time) -> spherecut_core::project::ViewAnim {
    let q = glam::DQuat::from_rotation_y(yaw.to_radians());
    InitialView {
        orientation: Orientation::new(q).unwrap(),
        ..INITIAL_VIEW
    }
    .anim(start)
}

/// The sequence of the tests, at 30 fps: the grid file's frames 0 to 5 at
/// 0 looking ahead, the other file's 10 to 15 at frame 6 looking 40°
/// round, a gap of 3 frames, and the grid file's 6 to 11 at frame 15
/// looking 80° round; 21 frames.
fn three_clips() -> Project {
    let grid = grid_clip();
    let other = other_clip();
    let mut p = Project::untitled(media_of(grid), INITIAL_VIEW).unwrap();
    let track = p.the_sequence().tracks[0].id;
    let first = p.the_clip().id;
    p.apply(&[
        Edit::AddMedia {
            media: media_of(other),
        },
        Edit::SetClip {
            clip: first,
            at: None,
            start: None,
            end: Some(at(6)),
            track: None,
        },
    ])
    .unwrap();
    let (g, o) = (p.media()[0].id, p.media()[1].id);
    let clip = |media: MediaId, from: i64, to: i64, place: i64, yaw: f64| Clip {
        id: ClipId::NEW,
        media,
        source: Range {
            start: at(from),
            end: at(to),
        },
        at: at(place),
        markers: Vec::new(),
        view: view_at(yaw, at(from)),
        link: None,
    };
    p.apply(&[
        Edit::AddClip {
            track,
            clip: clip(o, 10, 16, 6, 40.0),
        },
        Edit::AddClip {
            track,
            clip: clip(g, 6, 12, 15, 80.0),
        },
    ])
    .unwrap();
    p
}

/// `project` saved in a folder of its own named `name`.
fn saved(project: &Project, name: &str) -> PathBuf {
    elsewhere(|| {
        let dir = common::tmp().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cut.spherecut");
        file::save(project, &path).unwrap();
        path
    })
}

fn window(gpu: &spherecut_render::Gpu, rs: &egui_wgpu::RenderState, open: &Path) -> H {
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![open.to_path_buf()];
    common::harness(SpherecutApp::new(parts), rs, [640.0, 480.0], 1.0)
}

/// The clip the sequence's plan shows at time `t` and its source time.
fn planned(p: &Project, t: Time) -> Option<(ClipId, Time)> {
    let plan = spherecut_core::project::plan::SequencePlan::new(p.the_sequence(), None, &|_| None)
        .unwrap();
    let n = plan.frame_at(t);
    Some((plan.shot(n)?.clip()?, plan.source_time(n).ok()??))
}

/// Step until the sequence shows `want` (a clip and its source time, or
/// `None` for black) and the viewer has drawn what it shows.
fn until_showing(h: &mut H, rs: &egui_wgpu::RenderState, want: Option<(ClipId, Time)>) {
    let start = Instant::now();
    loop {
        h.step();
        let s = &h.state().state;
        let shown = spherecut_app::sequence::shown_clip(s).zip(s.seq.as_ref().and_then(|q| {
            match &q.presented.as_ref()?.shown {
                spherecut_playback::SequenceShown::Clip { time, .. } => Some(*time),
                _ => None,
            }
        }));
        let drawn = match &s.shown {
            Some(k) => common::last_drawn(rs).as_ref() == Some(k),
            None => spherecut_app::sequence::black(s),
        };
        if shown == want && drawn && s.seq.as_ref().is_some_and(|q| q.player.settled()) {
            // One more pass, so that the layout and the draw are settled.
            h.step();
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the sequence didn't show {want:?} within 20 s (shows {shown:?})"
        );
        common::pace(Duration::from_millis(5));
    }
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

/// Whether the viewer's pixels in `image` are `frame` rendered still
/// through `key`'s view at the viewer's size, byte for byte.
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

/// Whether every pixel of the viewer is black.
fn all_black(image: &image::RgbaImage, vp: &ViewportInPixels) -> Result<(), String> {
    let raw = image.as_raw();
    let mut lit = 0usize;
    for y in vp.top_px..vp.top_px + vp.height_px {
        for x in vp.left_px..vp.left_px + vp.width_px {
            let i = ((y as u32 * image.width() + x as u32) * 4) as usize;
            if raw[i..i + 3] != [0, 0, 0] {
                lit += 1;
            }
        }
    }
    if lit == 0 {
        Ok(())
    } else {
        Err(format!("{lit} pixels aren't black"))
    }
}

/// The view's orientation on screen is `clip`'s keyed view at its source
/// time `t`.
fn keyed_by(h: &H, clip: &Clip, t: Time) -> Result<(), String> {
    let want = clip.view.at(t.to_secs_f64(), &[]).orientation;
    let got = h.state().state.view.q;
    let angle = spherecut_sphere::rotation_angle(want, got);
    if angle < 1e-9 {
        Ok(())
    } else {
        Err(format!("the view is {angle} rad off clip {}'s", clip.id))
    }
}

/// A project of three clips from two files and a gap opens, plays
/// through `SequencePlayer`, and at each paused frame the viewer shows
/// the plan's clip at the plan's source time, drawn through that clip's
/// own view: its pixels are the library's decode of that file at that
/// time rendered still through the drawn view, byte for byte (control:
/// the other file's frame at the same time), and the view is the clip's
/// keys' (control: the clip before's). Played from clip 1's frame 3, the
/// window goes through the cut into clip 2 with every pass's picture the
/// plan's at its time. A gap draws black (control: a clip's frame isn't).
#[test]
fn a_sequence_of_two_files_plays_through_its_cuts_and_a_gap_draws_black() {
    let project = three_clips();
    let path = saved(&project, "three-clips");
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = window(&gpu, &rs, &path);
    common::step_until(&mut h, Duration::from_secs(20), "the sequence", |a| {
        a.state.sequence_mode()
    });
    let clips: Vec<Clip> = project.the_sequence().tracks[0].clips.clone();
    let files = [grid_clip(), other_clip(), grid_clip()];
    for (k, t) in [(0usize, at(2)), (1, at(8)), (2, at(17))] {
        h.state_mut().state.seek_sequence(t, SeekMode::Exact);
        let want = planned(&project, t).unwrap();
        assert_eq!(want.0, clips[k].id);
        until_showing(&mut h, &rs, Some(want));
        let key = h.state().state.shown.clone().expect("a picture");
        let image = h.render().unwrap();
        let vp = viewport(&h, image.width(), image.height());
        let frame = frame_of(files[k], want.1);
        is_still_of(&gpu, &image, &vp, &frame, &key)
            .unwrap_or_else(|e| panic!("clip {k} at {t:?}: {e}"));
        keyed_by(&h, &clips[k], want.1).unwrap();
        assert_eq!(
            h.state().state.reframe.doc.as_ref().unwrap().clip().id,
            clips[k].id,
            "the doc's focus follows the clip on screen"
        );
        if k == 1 {
            let other = frame_of(files[0], want.1);
            must_fail(
                "the other file's frame",
                is_still_of(&gpu, &image, &vp, &other, &key),
            );
            must_fail("clip 1's view", keyed_by(&h, &clips[0], want.1));
        }
    }

    // Played through the cut from clip 1's frame 3, each pass's picture
    // the plan's at its time, until clip 2 shows.
    h.state_mut().state.seek_sequence(at(3), SeekMode::Exact);
    until_showing(&mut h, &rs, planned(&project, at(3)));
    h.state_mut().state.toggle_play();
    let start = Instant::now();
    let mut seen = Vec::new();
    loop {
        h.step();
        let s = &h.state().state;
        let q = s.seq.as_ref().unwrap();
        if let Some(p) = &q.presented
            && let spherecut_playback::SequenceShown::Clip { clip, time, .. } = &p.shown
        {
            let want = planned(&project, p.time).unwrap();
            assert_eq!((*clip, *time), want, "at {:?}", p.time);
            // Only what play presented: frame 3, held from the seek,
            // would pass the check below with no frame played.
            if p.time > at(3) {
                seen.push(*clip);
            }
        }
        if seen.last() == Some(&clips[1].id) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "no cut within 20 s"
        );
        common::pace(Duration::from_millis(10));
    }
    h.state_mut().state.toggle_play();
    assert!(
        seen.contains(&clips[0].id),
        "clip 1 played past frame 3 before the cut: {seen:?}"
    );

    // The gap, black; a clip's frame isn't.
    let image = h.render().unwrap();
    let vp = viewport(&h, image.width(), image.height());
    must_fail("a clip's frame is black", all_black(&image, &vp));
    h.state_mut().state.seek_sequence(at(13), SeekMode::Exact);
    until_showing(&mut h, &rs, None);
    let image = h.render().unwrap();
    all_black(&image, &vp).unwrap();
    assert!(
        h.state().state.placeholder().is_none(),
        "a gap says nothing"
    );
}

/// An untitled project of one file plays on the one player; a razor at
/// frame 3 makes it two clips, and the window plays the sequence from the
/// frame it showed (frame 5), the one player's file let go; undone, it
/// is one clip again, back on the one player at that frame.
#[test]
fn an_edit_that_makes_one_clip_two_switches_paths_at_the_playhead() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = window(&gpu, &rs, grid_clip());
    common::until_project(&mut h);
    common::until_shown(&mut h, &rs);
    h.state_mut().state.seek(at(5), SeekMode::Exact);
    common::step_until(&mut h, Duration::from_secs(20), "frame 5", |a| {
        a.state.frame_time() == at(5)
    });
    let s = &mut h.state_mut().state;
    assert!(!s.sequence_mode());
    let project = s.reframe.doc.as_ref().unwrap().project.clone();
    let track = project.the_sequence().tracks[0].id;
    let razor = ops::razor(&project, at(3), &[track]).unwrap();
    assert!(s.edit("Razor", &razor.edits));
    let cut = s.reframe.doc.as_ref().unwrap().project.clone();
    let second = cut.the_sequence().tracks[0].clips[1].id;
    until_showing(&mut h, &rs, Some((second, at(5))));
    let s = &h.state().state;
    assert!(s.sequence_mode());
    assert_eq!(s.sequence_time(), Some(at(5)));
    assert!(s.player_file().is_none(), "the one player let its file go");

    h.state_mut().state.undo();
    common::step_until(&mut h, Duration::from_secs(20), "the one player", |a| {
        !a.state.sequence_mode()
            && a.state.player_file() == Some(grid_clip())
            && a.state.frame_time() == at(5)
    });
}

/// A signed count of frames as a time.
fn by(n: i64) -> Time {
    if n < 0 {
        Time::ZERO.checked_sub(at(-n)).unwrap()
    } else {
        at(n)
    }
}

/// The project in the window.
fn project_of(h: &H) -> Project {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .clone()
}

/// The undo history's cursor: how many steps there are to undo.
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

/// Where frame `n` of the sequence is on screen, over the first track.
fn spot(h: &H, n: f64, dx: f32) -> egui::Pos2 {
    let s = &h.state().state;
    let (rect, view) = (s.timeline.rect.unwrap(), s.timeline.view.unwrap());
    let secs = n / 30.0;
    let x = rect.left() + ((secs - view.left_s) * view.pt_per_s) as f32 + dx;
    egui::pos2(
        x,
        rect.top() + timeline_pane::RULER_PT + timeline_pane::TRACK_PT / 2.0,
    )
}

/// A click at `pos` with `modifiers` held, in a step of its own after
/// the pointer's move.
fn click(h: &mut H, pos: egui::Pos2, modifiers: egui::Modifiers) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    h.step();
}

/// What `planned` makes of `base`.
fn applied(base: &Project, planned: ops::Planned) -> Project {
    let mut p = base.clone();
    p.apply(&planned.edits).unwrap();
    p
}

/// The window's project now is `want`, one undo step labelled `label`
/// after `base`, and undo takes it back to `base`.
fn one_step(h: &mut H, base: &Project, steps: usize, want: &Project, label: &str) {
    let now = project_of(h);
    if !now.same_content(want) {
        let clips = |p: &Project| {
            p.the_sequence().tracks[0]
                .clips
                .iter()
                .map(|c| (c.id, c.at, c.source.start, c.source.end))
                .collect::<Vec<_>>()
        };
        eprintln!(
            "{label}: asked {:?}\nwindow {:?}\nwanted {:?}\nrect {:?} view {:?}",
            h.state().state.timeline.last,
            clips(&now),
            clips(want),
            h.state().state.timeline.rect,
            h.state().state.timeline.view,
        );
    }
    assert!(
        now.same_content(want),
        "{label}: the window's project isn't core's plan"
    );
    assert!(!now.same_content(base), "{label}: changed nothing");
    assert_eq!(cursor(h), steps + 1, "{label}: one step");
    assert_eq!(
        h.state()
            .state
            .reframe
            .doc
            .as_ref()
            .unwrap()
            .undo_label()
            .as_deref(),
        Some(label)
    );
    h.state_mut().state.undo();
    assert!(project_of(h).same_content(base), "{label}: undo restores");
    assert_eq!(cursor(h), steps);
}

/// A drag with the tool `key` picks, from `from` to `to`, is one step
/// that makes of the project what core's `plan` makes of it, undone.
fn drag_is_plan(
    h: &mut H,
    key: egui::Key,
    from: (f64, f32),
    to: (f64, f32),
    label: &str,
    plan: impl FnOnce(&Project) -> ops::Planned,
) {
    let base = project_of(h);
    let steps = cursor(h);
    let want = applied(&base, plan(&base));
    let (from, to) = (spot(h, from.0, from.1), spot(h, to.0, to.1));
    // The key's events and the press, each a pass of their own in one
    // step.
    h.key_press(key);
    common::drag_line(h, from, to, 2);
    one_step(h, &base, steps, &want, label);
}

#[test]
fn the_pane_shows_the_tracks_and_its_tools_make_core_s_edits() {
    let project = three_clips();
    let path = saved(&project, "three-clips-tools");
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = window(&gpu, &rs, &path);
    common::step_until(&mut h, Duration::from_secs(20), "the pane", |a| {
        a.state.sequence_mode() && a.state.timeline.rect.is_some()
    });
    h.step();

    // The pane lists the track and each clip, by its media's name.
    let p = project_of(&h);
    let seq = p.the_sequence();
    let track = seq.tracks[0].id;
    h.get_by_label(&seq.track_label(&seq.tracks[0]));
    let [a, b, c] = [0, 1, 2].map(|k| seq.tracks[0].clips[k].id);
    for clip in &seq.tracks[0].clips {
        h.get_by_label(&timeline_pane::clip_label(&p, clip));
    }
    assert!(timeline_pane::clip_label(&p, &seq.tracks[0].clips[1]).contains("other-timeline"));

    // Mute and lock are edits, one step each.
    for (switch, label) in [("M", "Mute track"), ("L", "Lock track")] {
        let base = project_of(&h);
        let steps = cursor(&h);
        h.get_by_label(switch).click();
        h.step();
        h.step();
        let mut want = base.clone();
        let muted = switch == "M";
        want.apply(&[Edit::SetTrack {
            track,
            name: None,
            muted: muted.then_some(true),
            locked: (!muted).then_some(true),
        }])
        .unwrap();
        one_step(&mut h, &base, steps, &want, label);
    }

    // Twenty-three frames across, so that a frame is some 14 points.
    let width = h.state().state.timeline.rect.unwrap().width();
    h.state_mut().state.timeline.view = Some(timeline_pane::View {
        left_s: 0.0,
        pt_per_s: f64::from(width) / (23.0 / 30.0),
    });
    h.step();

    // Select: a drag of a clip's body moves it; Alt leaves its link.
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    drag_is_plan(
        &mut h,
        egui::Key::V,
        (18.0, 0.0),
        (16.0, 0.0),
        "Move clips",
        |p| ops::move_clips(p, &[c], by(-2), None, false).unwrap(),
    );
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
    assert!(!h.state().state.timeline.last.as_ref().unwrap().linked);
    // A drag of an edge trims it.
    drag_is_plan(
        &mut h,
        egui::Key::V,
        (6.0, -2.0),
        (4.0, -2.0),
        "Trim",
        |p| ops::trim(p, a, ops::Edge::Tail, by(-2), false, true).unwrap(),
    );
    // Ripple, roll, slip and slide.
    drag_is_plan(
        &mut h,
        egui::Key::R,
        (15.0, 2.0),
        (16.0, 2.0),
        "Ripple trim",
        |p| ops::trim(p, c, ops::Edge::Head, by(1), true, true).unwrap(),
    );
    drag_is_plan(&mut h, egui::Key::N, (6.0, 2.0), (8.0, 2.0), "Roll", |p| {
        ops::roll(p, a, by(2), true).unwrap()
    });
    drag_is_plan(&mut h, egui::Key::Y, (9.0, 0.0), (10.0, 0.0), "Slip", |p| {
        ops::slip(p, b, by(1), true).unwrap()
    });
    drag_is_plan(
        &mut h,
        egui::Key::U,
        (9.0, 0.0),
        (10.0, 0.0),
        "Slide",
        |p| ops::slide(p, b, by(1), true).unwrap(),
    );

    // The razor cuts where it is clicked.
    h.key_press(egui::Key::B);
    h.step();
    let base = project_of(&h);
    let steps = cursor(&h);
    let pos = spot(&h, 3.0, 0.0);
    click(&mut h, pos, egui::Modifiers::NONE);
    let want = applied(&base, ops::razor(&base, at(3), &[track]).unwrap());
    one_step(&mut h, &base, steps, &want, "Razor");

    // Delete lifts the clip selected; Shift+Delete ripple deletes it.
    h.key_press(egui::Key::V);
    h.step();
    for (modifiers, label) in [
        (egui::Modifiers::NONE, "Lift"),
        (egui::Modifiers::SHIFT, "Ripple delete"),
    ] {
        let pos = spot(&h, 9.0, 0.0);
        click(&mut h, pos, egui::Modifiers::NONE);
        assert_eq!(
            h.state()
                .state
                .timeline
                .selection
                .iter()
                .collect::<Vec<_>>(),
            [&b]
        );
        let base = project_of(&h);
        let steps = cursor(&h);
        h.key_press_modifiers(modifiers, egui::Key::Delete);
        h.step();
        let planned = if modifiers.shift {
            ops::ripple_delete(&base, &[b], true)
        } else {
            ops::lift(&base, &[b], true)
        };
        let want = applied(&base, planned.unwrap());
        one_step(&mut h, &base, steps, &want, label);
    }

    // Escape during a drag leaves it, changing nothing.
    let base = project_of(&h);
    let steps = cursor(&h);
    let from = spot(&h, 18.0, 0.0);
    h.drag_at(from);
    h.step();
    for n in [17.0, 16.0] {
        h.hover_at(spot(&h, n, 0.0));
        h.step();
    }
    assert!(
        h.state().state.timeline.gesture.is_some(),
        "a drag under way"
    );
    h.key_press(egui::Key::Escape);
    h.step();
    h.hover_at(spot(&h, 14.0, 0.0));
    h.step();
    h.drop_at(spot(&h, 14.0, 0.0));
    h.step();
    h.step();
    assert!(
        project_of(&h).same_content(&base),
        "Escape changed the project"
    );
    assert_eq!(cursor(&h), steps, "Escape made a step");
    assert!(h.state().state.timeline.gesture.is_none());
    // The control: the same drag let go is a step.
    let to = spot(&h, 14.0, 0.0);
    common::drag_line(&mut h, from, to, 3);
    let same = project_of(&h).same_content(&base) && cursor(&h) == steps;
    must_fail("a drag let go without Escape changes nothing", same);
    h.state_mut().state.undo();
    h.step();

    // `+` over the pane zooms about the pointer; the wheel pans.
    let pos = spot(&h, 9.0, 0.0);
    let before = h.state().state.timeline.view.unwrap();
    h.hover_at(pos);
    h.key_press(egui::Key::Plus);
    h.step();
    let rect = h.state().state.timeline.rect.unwrap();
    let after = h.state().state.timeline.view.unwrap();
    let ratio = after.pt_per_s / before.pt_per_s;
    assert!(
        (ratio - timeline_pane::ZOOM_STEP).abs() < 1e-9,
        "zoomed {ratio}"
    );
    let x = pos.x - rect.left();
    assert!(
        (after.secs_at(x) - before.secs_at(x)).abs() < 1e-6,
        "the time under the pointer moved"
    );
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -30.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    assert!(
        h.state().state.timeline.view.unwrap().left_s > after.left_s,
        "the wheel panned"
    );

    // Snapping: zoomed out to the whole sequence, a frame is under the
    // reach, and a move two frames left lands the clip on the cut three
    // frames left; with S, it doesn't.
    h.key_press(egui::Key::Backslash);
    h.step();
    h.step();
    let frame_pt = h.state().state.timeline.view.unwrap().pt_per_s / 30.0;
    assert!(
        frame_pt < f64::from(timeline_pane::SNAP_PT),
        "a frame is {frame_pt} points"
    );
    for (snap, frames) in [(true, -3), (false, -2)] {
        if h.state().state.timeline.snapping != snap {
            h.key_press(egui::Key::S);
            h.step();
        }
        assert_eq!(h.state().state.timeline.snapping, snap);
        let base = project_of(&h);
        let steps = cursor(&h);
        let (from, to) = (spot(&h, 18.0, 0.0), spot(&h, 16.0, 0.0));
        common::drag_line(&mut h, from, to, 4);
        let want = applied(
            &base,
            ops::move_clips(&base, &[c], by(frames), None, true).unwrap(),
        );
        one_step(&mut h, &base, steps, &want, "Move clips");
    }

    // The ruler: a click seeks there.
    let mut pos = spot(&h, 9.0, 0.0);
    pos.y = h.state().state.timeline.rect.unwrap().top() + timeline_pane::RULER_PT / 2.0;
    click(&mut h, pos, egui::Modifiers::NONE);
    common::step_until(&mut h, Duration::from_secs(20), "frame 9", |a| {
        a.state.sequence_time() == Some(at(9))
    });
}
