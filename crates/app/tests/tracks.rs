//! Audio tracks and links in the window, J and L cuts, and sequence
//! markers (M5.9): every tool takes an audio clip as core plans it, one
//! step that undo takes back; linked selection and Alt take one side of
//! a linked pair; links are made and broken, refused in core's words
//! where core refuses them; a pair out of sync shows its offset on both
//! clips and moves back into sync; tracks are added and removed from the
//! pane's header, one with clips refused in words. A roll of the sound's
//! cut alone (or the picture's) is a J or an L cut, core's roll with
//! `linked: false`, previewed while dragged, one step, with snapping.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::SpherecutApp;
use spherecut_app::notices::NoticeKind;
use spherecut_app::timeline_pane;
use spherecut_core::project::timeline::{self as ops};
use spherecut_core::project::{
    Clip, ClipId, Edit, INITIAL_VIEW, Media, Project, Track, TrackId, TrackKind, file,
};
use spherecut_core::{FrameRate, Time};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
use spherecut_media::project::project_media;
use spherecut_synth::Pattern;
use spherecut_synth::media::{self, Codec, Spec};
use spherecut_testkit::control::must_fail;

type H = Harness<'static, SpherecutApp>;

const R: FrameRate = FrameRate::FPS_30;

fn at(n: i64) -> Time {
    R.frame_to_time(n).unwrap()
}

/// A signed count of frames as a time.
fn by(n: i64) -> Time {
    if n < 0 {
        Time::ZERO.checked_sub(at(-n)).unwrap()
    } else {
        at(n)
    }
}

/// Runs `f` on a thread of its own, off the thread the window marks as
/// its UI thread: a test's disk work.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// A grid equirect of 36 frames at 30 fps, 384 × 192, lossless.
fn clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        elsewhere(|| {
            media::write(
                &Spec {
                    name: "grid-tracks".into(),
                    pattern: Pattern::Grid,
                    width: 384,
                    height: 192,
                    frames: 36,
                    codec: Codec::H264Lossless,
                    spherical: true,
                    ..Spec::default()
                },
                common::tmp(),
            )
            .unwrap()
        })
    })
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

/// The tests' sequence: the file's frames 0 to 23 on V1 with their sound
/// on A1, linked, cut at frames 8 and 16, so three linked pairs; frames
/// 24 to 35 of the file are left for slips and rolls.
fn pairs() -> Project {
    let mut p = Project::untitled(media_of(clip()), INITIAL_VIEW).unwrap();
    let sequence = p.the_sequence().id;
    let v1 = p.the_sequence().tracks[0].id;
    let picture = p.the_clip().clone();
    p.apply(&[
        Edit::SetClip {
            clip: picture.id,
            at: None,
            start: None,
            end: Some(at(24)),
            track: None,
        },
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
    ])
    .unwrap();
    let a1 = p.the_sequence().tracks[1].id;
    p.apply(&[Edit::AddClip {
        track: a1,
        clip: Clip {
            id: ClipId::NEW,
            media: picture.media,
            source: spherecut_core::project::Range {
                start: Time::ZERO,
                end: at(24),
            },
            at: Time::ZERO,
            markers: Vec::new(),
            view: INITIAL_VIEW.anim(Time::ZERO),
            link: Some(picture.id),
        },
    }])
    .unwrap();
    for n in [8, 16] {
        let cut = ops::razor(&p, at(n), &[v1]).unwrap();
        p.apply(&cut.edits).unwrap();
    }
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

/// A window on `open`, tall enough for the pane to show four tracks.
fn window(gpu: &spherecut_render::Gpu, rs: &egui_wgpu::RenderState, open: &Path) -> H {
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![open.to_path_buf()];
    common::harness(SpherecutApp::new(parts), rs, [800.0, 720.0], 1.0)
}

/// The window on `project`, its pane showing 27 frames across.
fn opened(gpu: &spherecut_render::Gpu, rs: &egui_wgpu::RenderState, name: &str) -> H {
    let path = saved(&pairs(), name);
    let mut h = window(gpu, rs, &path);
    common::step_until(&mut h, Duration::from_secs(20), "the pane", |a| {
        a.state.sequence_mode() && a.state.timeline.rect.is_some()
    });
    h.step();
    let width = h.state().state.timeline.rect.unwrap().width();
    h.state_mut().state.timeline.view = Some(timeline_pane::View {
        left_s: 0.0,
        pt_per_s: f64::from(width) / (27.0 / 30.0),
    });
    h.step();
    h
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

/// The undo history's cursor.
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

/// Where frame `n` of the sequence is on screen, `dx` points on, over
/// the pane's row `row` (0 the top).
fn spot(h: &H, row: usize, n: f64, dx: f32) -> egui::Pos2 {
    let s = &h.state().state;
    let (rect, view) = (s.timeline.rect.unwrap(), s.timeline.view.unwrap());
    let x = rect.left() + ((n / 30.0 - view.left_s) * view.pt_per_s) as f32 + dx;
    let y = rect.top() + timeline_pane::RULER_PT + timeline_pane::TRACK_PT * (row as f32 + 0.5);
    egui::pos2(x, y)
}

/// A click at `pos` with `modifiers` held (held for the input's state
/// too, which the pane reads).
fn click(h: &mut H, pos: egui::Pos2, modifiers: egui::Modifiers) {
    h.hover_at(pos);
    h.event(egui::Event::ModifiersChanged(modifiers));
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
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
}

/// A click on row `row` at frame `n`, with `modifiers` held.
fn click_on(h: &mut H, row: usize, n: f64, modifiers: egui::Modifiers) {
    let pos = spot(h, row, n, 0.0);
    click(h, pos, modifiers);
}

/// What `edits` make of `base`.
fn applied(base: &Project, edits: &[Edit]) -> Project {
    let mut p = base.clone();
    p.apply(edits).unwrap();
    p
}

/// The clips of the sequence, track by track, as (id, at, start, end,
/// link).
type Row = (ClipId, Time, Time, Time, Option<ClipId>);

fn clips(p: &Project) -> Vec<Vec<Row>> {
    p.the_sequence()
        .tracks
        .iter()
        .map(|t| {
            t.clips
                .iter()
                .map(|c| (c.id, c.at, c.source.start, c.source.end, c.link))
                .collect()
        })
        .collect()
}

/// The window's project is `want`, one step labelled `label` after
/// `base`; undo takes it back.
fn one_step(h: &mut H, base: &Project, steps: usize, want: &Project, label: &str) {
    let now = project_of(h);
    if !now.same_content(want) {
        eprintln!(
            "{label}: asked {:?}\nwindow {:?}\nwanted {:?}\nselected {:?}\nnotices {:?}",
            h.state().state.timeline.last,
            clips(&now),
            clips(want),
            h.state().state.timeline.selection,
            h.state()
                .state
                .notices
                .all()
                .iter()
                .map(|n| format!("{}: {}", n.what, n.impact))
                .collect::<Vec<_>>(),
        );
    }
    assert!(
        now.same_content(want),
        "{label}: the window's project isn't core's plan"
    );
    assert!(!now.same_content(base), "{label}: changed nothing");
    assert_eq!(cursor(h), steps + 1, "{label}: one step");
    let undo = h.state().state.reframe.doc.as_ref().unwrap().undo_label();
    assert_eq!(undo.as_deref(), Some(label));
    h.state_mut().state.undo();
    assert!(project_of(h).same_content(base), "{label}: undo restores");
    assert_eq!(cursor(h), steps);
}

/// A drag with the tool `key` picks on row `row`, from frame `from` to
/// `to` (each with its points' nudge), is one step making of the project
/// what `plan` makes of it, and undoes.
fn drag_is_plan(
    h: &mut H,
    key: egui::Key,
    row: usize,
    (from, to): ((f64, f32), (f64, f32)),
    label: &str,
    plan: impl FnOnce(&Project) -> ops::Planned,
) {
    let base = project_of(h);
    let steps = cursor(h);
    let want = applied(&base, &plan(&base).edits);
    let (from, to) = (spot(h, row, from.0, from.1), spot(h, row, to.0, to.1));
    h.key_press(key);
    common::drag_line(h, from, to, 2);
    one_step(h, &base, steps, &want, label);
}

/// The Edit notice's words, what and impact.
fn edit_notice(h: &H) -> String {
    let n = h.state().state.notices.get(&NoticeKind::Edit).unwrap();
    format!("{}: {}", n.what, n.impact)
}

/// Each tool on an audio clip is core's plan of it, one step that undo
/// takes back, the linked picture going with it (the ripple's, roll's,
/// slip's and slide's with it too), and with Alt alone; Delete and
/// Shift+Delete lift and ripple delete an audio clip with its picture,
/// and with linked selection off the clip alone, as a drag does then.
/// Control: the move with Alt isn't the linked move.
#[test]
fn every_tool_takes_an_audio_clip_and_linked_selection_one_side() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = opened(&gpu, &rs, "audio-tools");
    let p = project_of(&h);
    let seq = p.the_sequence();
    let [_, c2, _] = [0, 1, 2].map(|k| seq.tracks[0].clips[k].id);
    let [a1, a2, a3] = [0, 1, 2].map(|k| seq.tracks[1].clips[k].id);
    assert_eq!(p.clip(a2).unwrap().link, Some(c2));
    for clip in seq.tracks.iter().flat_map(|t| &t.clips) {
        h.get_by_label(&timeline_pane::clip_label(&p, clip));
    }
    // Row 1 is A1, under V1.
    const A: usize = 1;

    // A drag of an audio clip's body moves the pair; with Alt, the sound
    // alone.
    drag_is_plan(
        &mut h,
        egui::Key::V,
        A,
        ((20.0, 0.0), (22.0, 0.0)),
        "Move clips",
        |p| ops::move_clips(p, &[a3], by(2), None, true).unwrap(),
    );
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    let linked = ops::move_clips(&project_of(&h), &[a3], by(2), None, true).unwrap();
    drag_is_plan(
        &mut h,
        egui::Key::V,
        A,
        ((20.0, 0.0), (22.0, 0.0)),
        "Move clips",
        |p| ops::move_clips(p, &[a3], by(2), None, false).unwrap(),
    );
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
    must_fail(
        "the Alt move was the linked one",
        h.state().state.timeline.last.as_ref().unwrap().linked,
    );
    must_fail(
        "the linked move was the Alt one",
        linked == ops::move_clips(&project_of(&h), &[a3], by(2), None, false).unwrap(),
    );
    // Trim, ripple, roll, slip and slide.
    drag_is_plan(
        &mut h,
        egui::Key::V,
        A,
        ((24.0, -2.0), (22.0, -2.0)),
        "Trim",
        |p| ops::trim(p, a3, ops::Edge::Tail, by(-2), false, true).unwrap(),
    );
    drag_is_plan(
        &mut h,
        egui::Key::R,
        A,
        ((16.0, 2.0), (17.0, 2.0)),
        "Ripple trim",
        |p| ops::trim(p, a3, ops::Edge::Head, by(1), true, true).unwrap(),
    );
    drag_is_plan(
        &mut h,
        egui::Key::N,
        A,
        ((8.0, 2.0), (10.0, 2.0)),
        "Roll",
        |p| ops::roll(p, a1, by(2), true).unwrap(),
    );
    drag_is_plan(
        &mut h,
        egui::Key::Y,
        A,
        ((12.0, 0.0), (13.0, 0.0)),
        "Slip",
        |p| ops::slip(p, a2, by(1), true).unwrap(),
    );
    drag_is_plan(
        &mut h,
        egui::Key::U,
        A,
        ((12.0, 0.0), (13.0, 0.0)),
        "Slide",
        |p| ops::slide(p, a2, by(1), true).unwrap(),
    );

    // The razor on the audio row cuts the pair.
    h.key_press(egui::Key::B);
    h.step();
    let base = project_of(&h);
    let steps = cursor(&h);
    let pos = spot(&h, A, 4.0, 0.0);
    click(&mut h, pos, egui::Modifiers::NONE);
    let a1_track = base.the_sequence().tracks[1].id;
    let want = applied(&base, &ops::razor(&base, at(4), &[a1_track]).unwrap().edits);
    one_step(&mut h, &base, steps, &want, "Razor");

    // Delete and Shift+Delete on an audio clip take its picture too.
    h.key_press(egui::Key::V);
    h.step();
    for (modifiers, label) in [
        (egui::Modifiers::NONE, "Lift"),
        (egui::Modifiers::SHIFT, "Ripple delete"),
    ] {
        let pos = spot(&h, A, 12.0, 0.0);
        click(&mut h, pos, egui::Modifiers::NONE);
        let selected: Vec<ClipId> = h.state().state.timeline.selection.iter().copied().collect();
        assert_eq!(selected, [a2]);
        let base = project_of(&h);
        let steps = cursor(&h);
        h.key_press_modifiers(modifiers, egui::Key::Delete);
        h.step();
        let planned = if modifiers.shift {
            ops::ripple_delete(&base, &[a2], true)
        } else {
            ops::lift(&base, &[a2], true)
        };
        let want = applied(&base, &planned.unwrap().edits);
        assert!(want.clip(c2).is_none(), "{label} takes the picture");
        one_step(&mut h, &base, steps, &want, label);
    }

    // Linked selection off (the toolbar's switch): Delete lifts the sound
    // alone, a drag moves it alone, and Alt turns the drag linked again.
    h.get_by_label("Linked").click();
    h.step();
    h.step();
    assert!(!h.state().state.timeline.linked);
    let pos = spot(&h, A, 12.0, 0.0);
    click(&mut h, pos, egui::Modifiers::NONE);
    let base = project_of(&h);
    let steps = cursor(&h);
    h.key_press(egui::Key::Delete);
    h.step();
    let want = applied(&base, &ops::lift(&base, &[a2], false).unwrap().edits);
    assert!(want.clip(c2).is_some(), "the picture stays");
    one_step(&mut h, &base, steps, &want, "Lift");
    drag_is_plan(
        &mut h,
        egui::Key::V,
        A,
        ((20.0, 0.0), (22.0, 0.0)),
        "Move clips",
        |p| ops::move_clips(p, &[a3], by(2), None, false).unwrap(),
    );
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    drag_is_plan(
        &mut h,
        egui::Key::V,
        A,
        ((20.0, 0.0), (22.0, 0.0)),
        "Move clips",
        |p| ops::move_clips(p, &[a3], by(2), None, true).unwrap(),
    );
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
    // Ctrl+Shift+L turns it back on.
    h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::L);
    h.step();
    assert!(h.state().state.timeline.linked);
}

/// Alt+U unlinks the clips selected and Alt+L links a video clip and an
/// audio clip, each one step as core's `set_link` makes it; two clips of
/// one kind are refused in core's words, one clip in the window's. A
/// pair moved apart with Alt shows its offset on both clips ("+3f" on
/// the sound, "-3f" on the picture), and Alt+S moves the sound back by
/// it, core's `move_clips` alone, one step. `+A` adds an audio track and
/// its `×` removes it, one step each; A1's `×` is refused in words, its
/// clips named, with no step. Controls: before Alt+S the labels carry the
/// offsets, and after it neither does.
#[test]
fn links_sync_and_tracks_from_the_pane() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = opened(&gpu, &rs, "audio-links");
    let p = project_of(&h);
    let seq = p.the_sequence();
    let [c1, c2, _] = [0, 1, 2].map(|k| seq.tracks[0].clips[k].id);
    let [a1, a2, a3] = [0, 1, 2].map(|k| seq.tracks[1].clips[k].id);
    const V: usize = 0;
    const A: usize = 1;

    // Unlink the pair selected: one step, one edit.
    h.key_press(egui::Key::V);
    h.step();
    click_on(&mut h, V, 12.0, egui::Modifiers::NONE);
    click_on(&mut h, A, 12.0, egui::Modifiers::SHIFT);
    let base = project_of(&h);
    let steps = cursor(&h);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::U);
    h.step();
    let want = applied(
        &base,
        &[Edit::SetLink {
            clip: c2,
            link: None,
        }],
    );
    one_step(&mut h, &base, steps, &want, "Unlink clips");
    // Link c1's picture to a2's sound, each first out of its own pair.
    click_on(&mut h, V, 4.0, egui::Modifiers::NONE);
    click_on(&mut h, A, 12.0, egui::Modifiers::SHIFT);
    let base = project_of(&h);
    let steps = cursor(&h);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::L);
    h.step();
    let want = applied(
        &base,
        &[
            Edit::SetLink {
                clip: a2,
                link: None,
            },
            Edit::SetLink {
                clip: c1,
                link: Some(a2),
            },
        ],
    );
    assert_eq!(want.clip(c1).unwrap().link, Some(a2));
    assert_eq!(want.clip(a1).unwrap().link, None);
    one_step(&mut h, &base, steps, &want, "Link clips");
    // Two pictures: core's words, no step.
    click_on(&mut h, V, 4.0, egui::Modifiers::NONE);
    click_on(&mut h, V, 12.0, egui::Modifiers::SHIFT);
    let steps = cursor(&h);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::L);
    h.step();
    assert_eq!(cursor(&h), steps);
    let words = edit_notice(&h);
    assert!(
        words.contains("Link clips: not done")
            && words.contains("a video clip and an audio clip of one media"),
        "{words}"
    );
    // One clip: the window's words.
    click_on(&mut h, V, 4.0, egui::Modifiers::NONE);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::L);
    h.step();
    assert_eq!(cursor(&h), steps);
    let words = edit_notice(&h);
    assert!(words.contains("select two clips to link"), "{words}");

    // a3 moved three frames later alone: its offset on both clips.
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    let (from, to) = (spot(&h, A, 20.0, 0.0), spot(&h, A, 23.0, 0.0));
    common::drag_line(&mut h, from, to, 3);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
    let p = project_of(&h);
    assert_eq!(p.clip(a3).unwrap().at, at(19));
    let c3 = p.clip(a3).unwrap().link.unwrap();
    let offset = |p: &Project, c: ClipId| timeline_pane::sync_offset(p, p.clip(c).unwrap());
    assert_eq!(offset(&p, a3), Some(by(3)));
    assert_eq!(offset(&p, c3), Some(by(-3)));
    for (clip, words) in [(a3, "(+3f out of sync)"), (c3, "(-3f out of sync)")] {
        let label = timeline_pane::clip_label(&p, p.clip(clip).unwrap());
        assert!(label.ends_with(words), "{label}");
        h.get_by_label(&label);
    }
    // Alt+S with the sound selected moves it back.
    click_on(&mut h, A, 21.0, egui::Modifiers::NONE);
    let base = project_of(&h);
    let steps = cursor(&h);
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::S);
    h.step();
    let want = applied(
        &base,
        &ops::move_clips(&base, &[a3], by(-3), None, false)
            .unwrap()
            .edits,
    );
    assert_eq!(offset(&want, a3), Some(Time::ZERO));
    let label = |p: &Project, c: ClipId| timeline_pane::clip_label(p, p.clip(c).unwrap());
    must_fail(
        "the labels carry no offset before the sync",
        !label(&base, a3).contains("out of sync"),
    );
    one_step(&mut h, &base, steps, &want, "Move into sync");
    h.state_mut().state.redo();
    h.step();
    let p = project_of(&h);
    for c in [a3, c3] {
        assert!(!label(&p, c).contains("out of sync"), "{}", label(&p, c));
    }

    // +A adds an audio track at the bottom, its × removes it.
    let base = project_of(&h);
    let steps = cursor(&h);
    h.get_by_label("+A").click();
    h.step();
    h.step();
    let mut want = base.clone();
    want.apply(&[Edit::AddTrack {
        sequence: base.the_sequence().id,
        track: Track {
            id: TrackId::NEW,
            kind: TrackKind::Audio,
            clips: Vec::new(),
            name: String::new(),
            muted: false,
            locked: false,
        },
        index: None,
    }])
    .unwrap();
    let now = project_of(&h);
    assert!(now.same_content(&want), "+A isn't core's add_track");
    assert_eq!(cursor(&h), steps + 1);
    let added = now.the_sequence().tracks[2].id;
    // The rows: V1, A1, A2; A2's × is the third.
    let removes: Vec<_> = h.get_all_by_label("×").collect();
    assert_eq!(removes.len(), 3);
    removes[2].click();
    h.step();
    h.step();
    let after = project_of(&h);
    assert!(after.track(added).is_none() && after.same_content(&base));
    assert_eq!(cursor(&h), steps + 2, "the removal is a step of its own");
    // A1 holds clips: refused in words, no step.
    let removes: Vec<_> = h.get_all_by_label("×").collect();
    removes[1].click();
    h.step();
    h.step();
    assert_eq!(cursor(&h), steps + 2);
    let words = edit_notice(&h);
    assert!(
        words.contains("Remove track: not done") && words.contains("A1 holds 3 clips"),
        "{words}"
    );
    let _ = (c2, a1);
}

/// A J cut and an L cut by gesture (M5.9): the roll tool with Alt on
/// the sound's cut at frame 8, dragged two frames on, is core's roll of
/// the audio clip alone (`linked: false`), drawn while dragged, one step
/// labelled "L cut" with the picture's cut where it was; at frame 16 two
/// frames back, a "J cut"; with linked selection off the picture's cut
/// rolled alone two frames on is a "J cut". With the L cut made and the
/// pane zoomed out (a frame 5 points), the picture's cut dragged a frame
/// on snaps to the sound's two frames on, a "Roll" that joins the cuts
/// again; without snapping it stops a frame on, an "L cut". Control: the
/// gesture with Alt isn't the linked roll.
#[test]
fn a_j_and_an_l_cut_by_gesture_are_cores_roll_of_one_side() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut h = opened(&gpu, &rs, "split-edits");
    let p = project_of(&h);
    let seq = p.the_sequence();
    let [c1, _, _] = [0, 1, 2].map(|k| seq.tracks[0].clips[k].id);
    let [a1, a2, _] = [0, 1, 2].map(|k| seq.tracks[1].clips[k].id);
    const V: usize = 0;
    const A: usize = 1;
    let cut_of = |p: &Project, c: ClipId| p.clip(c).unwrap().end();

    // The L cut, dragged by hand so that the preview can be looked at.
    h.key_press(egui::Key::N);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    let base = project_of(&h);
    let steps = cursor(&h);
    let planned = ops::roll(&base, a1, by(2), false).unwrap();
    let want = applied(&base, &planned.edits);
    assert_eq!(cut_of(&want, c1), at(8), "the picture's cut stays");
    assert_eq!(cut_of(&want, a1), at(10));
    must_fail(
        "the split roll is the linked one",
        planned == ops::roll(&base, a1, by(2), true).unwrap(),
    );
    let (from, to) = (spot(&h, A, 8.0, 2.0), spot(&h, A, 10.0, 2.0));
    h.drag_at(from);
    h.step();
    for k in 1..=2 {
        h.hover_at(from + (to - from) * (k as f32 / 2.0));
        h.step();
    }
    let g = h.state().state.timeline.gesture.as_ref().unwrap();
    let (_, preview) = g.planned.as_ref().unwrap().as_ref().unwrap();
    assert!(preview.same_content(&want), "the drag draws core's plan");
    assert_eq!(g.label(), "L cut");
    assert_eq!(cursor(&h), steps, "nothing kept while dragged");
    h.drop_at(to);
    h.step();
    assert!(!h.state().state.timeline.last.as_ref().unwrap().linked);
    one_step(&mut h, &base, steps, &want, "L cut");

    // The J cut at the second cut.
    drag_is_plan(
        &mut h,
        egui::Key::N,
        A,
        ((16.0, 2.0), (14.0, 2.0)),
        "J cut",
        |p| ops::roll(p, a2, by(-2), false).unwrap(),
    );
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();

    // The picture alone, linked selection off: its cut after the sound's.
    h.key_press_modifiers(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::L);
    h.step();
    assert!(!h.state().state.timeline.linked);
    drag_is_plan(
        &mut h,
        egui::Key::N,
        V,
        ((8.0, 2.0), (10.0, 2.0)),
        "J cut",
        |p| ops::roll(p, c1, by(2), false).unwrap(),
    );

    // Snapping to the other side's cut: the L cut made and kept.
    let base = project_of(&h);
    let l_cut = applied(&base, &ops::roll(&base, a1, by(2), false).unwrap().edits);
    h.state_mut()
        .state
        .edit("L cut", &ops::roll(&base, a1, by(2), false).unwrap().edits);
    h.step();
    assert!(project_of(&h).same_content(&l_cut));
    h.state_mut().state.timeline.view = Some(timeline_pane::View {
        left_s: 0.0,
        pt_per_s: 150.0,
    });
    h.step();
    let frame_pt = 150.0 / 30.0;
    assert!(frame_pt < f64::from(timeline_pane::SNAP_PT));
    for (snap, frames, label) in [(true, 2, "Roll"), (false, 1, "L cut")] {
        if h.state().state.timeline.snapping != snap {
            h.key_press(egui::Key::S);
            h.step();
        }
        drag_is_plan(
            &mut h,
            egui::Key::N,
            V,
            ((8.0, 1.0), (9.0, 1.0)),
            label,
            |p| ops::roll(p, c1, by(frames), false).unwrap(),
        );
    }
}
