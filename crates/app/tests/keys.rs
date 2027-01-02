//! J, K and L through the window (M5.7, D124): the shuttle's keys drive
//! the one clip's player through its rate, L doubling up to 8 and J the
//! same backwards, K stopping at 1; with K held a press of L or J steps
//! a frame, and the two held together play at ¼ until either is let go;
//! Shift+L and Shift+J play at ½. The transport shows the rate.
//!
//! Each a window on lavapipe decoding a file written for it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::SpherecutApp;
use spherecut_core::{FrameRate, Rational, Rounding, Time};
use spherecut_media::backend::{FfmpegBackend, SeekMode};
use spherecut_synth::media::{self, Codec, Gop, Spec};

type H = Harness<'static, SpherecutApp>;

const RATE: FrameRate = FrameRate::FPS_30;
const FRAMES: i64 = 90;

fn at(k: i64) -> Time {
    RATE.frame_to_time(k).unwrap()
}

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

/// 90 frames at 30 fps, a keyframe every 10.
fn gop_clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        media::write(
            &Spec {
                name: "keys-gop".into(),
                width: 384,
                height: 192,
                rate: RATE,
                frames: FRAMES as u32,
                codec: Codec::H264Lossless,
                spherical: true,
                gop: Some(Gop {
                    keyint: 10,
                    bframes: 0,
                    open: false,
                    radl: 0,
                }),
                ..Spec::default()
            },
            common::tmp(),
        )
        .unwrap()
    })
}

/// The frame the one clip's player shows now, by its index.
fn shown(h: &H) -> Option<i64> {
    let p = h.state().state.player.as_ref()?;
    let f = p.snapshot().shown.first().copied().flatten()?;
    RATE.time_to_frame(f.time, Rounding::Floor).ok()
}

/// The rate and whether it plays, as the player says now.
fn transport(h: &H) -> (Rational, bool) {
    let p = h.state().state.player.as_ref().unwrap();
    (p.rate(), p.want_play())
}

fn step(h: &mut H) {
    h.step();
    common::pace(Duration::from_millis(2));
}

/// Presses each of `keys`, in order, all in one pass: kittest's own
/// presses take a pass for each key going down and for each coming up.
fn one_pass(h: &mut H, keys: &[egui::Key]) {
    let event = |key, pressed| egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    let events = &mut h.input_mut().events;
    for &key in keys {
        events.push(event(key, true));
        events.push(event(key, false));
    }
    step(h);
}

/// Steps until `time` reads less than it did at the step before: a play
/// forward gone round its loop. On a loaded box a pass can come only
/// after the play has passed back over the loop's first frames, so a
/// wait for those alone could miss them.
fn until_round(h: &mut H, what: &str, time: impl Fn(&H) -> Option<Time>) {
    let was = std::cell::Cell::new(time(h));
    until(h, what, |h| {
        let t = time(h);
        let round = matches!((was.get(), t), (Some(a), Some(b)) if b < a);
        was.set(t.or(was.get()));
        round
    });
}

/// Steps until `done`, at most 10 s.
fn until(h: &mut H, what: &str, done: impl Fn(&H) -> bool) {
    let began = Instant::now();
    while !done(h) {
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "{what}: not within 10 s"
        );
        step(h);
    }
}

#[test]
fn jkl_shuttles_a_clip_both_ways_steps_with_k_held_and_creeps_at_a_quarter() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![gop_clip().to_path_buf()];
    let mut h: H = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    common::until_shown(&mut h, &rs);

    // L: 1, then doubling to 8, and no further. Each press in one pass
    // from the start: at 8x the three seconds last 0.375 s, which a
    // loaded box's passes could see to the end, where the play stops.
    for want in [1, 2, 4, 8, 8] {
        h.state_mut().state.seek(at(0), SeekMode::Exact);
        one_pass(&mut h, &[egui::Key::L]);
        assert_eq!(transport(&h), (r(want, 1), true), "L to {want}");
    }
    step(&mut h);
    let _ = h.get_by_label("8×");
    // K: paused, at 1.
    h.key_press(egui::Key::K);
    step(&mut h);
    assert_eq!(transport(&h), (Rational::ONE, false));
    step(&mut h);
    assert!(
        h.query_by_label("8×").is_none(),
        "the rate still shows at 1"
    );

    // J from frame 60: backwards at 1, then 2, the frames going back.
    h.state_mut().state.seek(at(60), SeekMode::Exact);
    until(&mut h, "frame 60", |h| shown(h) == Some(60));
    for want in [-1, -2] {
        h.key_press(egui::Key::J);
        step(&mut h);
        assert_eq!(transport(&h), (r(want, 1), true), "J to {want}");
    }
    until(&mut h, "frames back", |h| shown(h).is_some_and(|k| k < 50));
    step(&mut h);
    let _ = h.get_by_label("−2×");
    // L while it plays backwards: forward at 1.
    h.key_press(egui::Key::L);
    step(&mut h);
    assert_eq!(transport(&h), (Rational::ONE, true));
    h.key_press(egui::Key::K);
    step(&mut h);

    // Shift+L and Shift+J: ½ either way.
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::L);
    step(&mut h);
    assert_eq!(transport(&h), (r(1, 2), true));
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::J);
    step(&mut h);
    assert_eq!(transport(&h), (r(-1, 2), true));
    h.key_press(egui::Key::K);
    step(&mut h);
    assert_eq!(transport(&h), (Rational::ONE, false));

    // With K held, L steps a frame on and J a frame back, paused.
    until(&mut h, "the pause settled", |h| {
        h.state().state.player.as_ref().unwrap().snapshot().state
            == spherecut_playback::PlayState::Paused
    });
    let k = shown(&h).unwrap();
    h.key_down(egui::Key::K);
    step(&mut h);
    h.key_press(egui::Key::L);
    until(&mut h, "K+L's frame", |h| shown(h) == Some(k + 1));
    assert!(!transport(&h).1);
    h.key_press(egui::Key::J);
    until(&mut h, "K+J's frame", |h| shown(h) == Some(k));
    assert!(!transport(&h).1);

    // K and L held on together: a frame on, then ¼ once HOLD has
    // passed (a 60 Hz step each), until L is let go.
    h.key_down(egui::Key::L);
    step(&mut h);
    assert_eq!(transport(&h), (Rational::ONE, false), "¼ before the hold");
    // Each pass of the hold asks for the pass that ends it (the review's
    // finding E): paused, with nothing else moving, none would come
    // before a key's repeat. Here other work asks for one each 50 ms, so
    // the request shows once less than that is left.
    let mut near_end = false;
    for _ in 0..60 {
        if transport(&h) == (r(1, 4), true) {
            break;
        }
        let now = h.ctx.input(|i| i.time);
        if let Some(left) = h.state().state.jkl.hold_left(now) {
            let delay = h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            assert!(delay <= left, "{delay:?} to the next pass, {left:?} left");
            near_end |= left < Duration::from_millis(50);
        }
        step(&mut h);
    }
    assert!(near_end, "never near the hold's end");
    assert_eq!(transport(&h), (r(1, 4), true), "never ¼");
    step(&mut h);
    let _ = h.get_by_label("¼×");
    h.key_up(egui::Key::L);
    step(&mut h);
    assert_eq!(transport(&h), (Rational::ONE, false), "let go");
    h.key_up(egui::Key::K);
    step(&mut h);

    // Up with a widget focused is the widget's, or egui's to move the
    // focus with (the review's finding I): the playhead stays. With the
    // focus gone, Up goes to the clip's In.
    h.state_mut().state.seek(at(60), SeekMode::Exact);
    until(&mut h, "frame 60 again", |h| shown(h) == Some(60));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play")
        .focus();
    until(&mut h, "the button focused", |h| {
        h.ctx.memory(|m| m.focused().is_some())
    });
    one_pass(&mut h, &[egui::Key::ArrowUp]);
    for _ in 0..10 {
        step(&mut h);
    }
    assert_eq!(shown(&h), Some(60), "Up moved the playhead");
    h.ctx.memory_mut(|m| m.stop_text_input());
    step(&mut h);
    one_pass(&mut h, &[egui::Key::ArrowUp]);
    until(&mut h, "Up to the In", |h| shown(h) == Some(0));
}

/// A lossless file of `pattern`, 12 frames at 30 fps, in `dir`.
fn small(dir: &Path, name: &str, pattern: spherecut_synth::Pattern) -> PathBuf {
    media::write(
        &Spec {
            name: name.into(),
            pattern,
            width: 384,
            height: 192,
            frames: 12,
            codec: Codec::H264Lossless,
            spherical: true,
            ..Spec::default()
        },
        dir,
    )
    .unwrap()
}

fn media_of(path: &Path) -> spherecut_core::project::Media {
    use spherecut_media::backend::{MediaBackend, VideoRequest};
    let request = VideoRequest {
        stream: Some(0),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(path, &request)
        .unwrap()
        .info()
        .clone();
    spherecut_media::project::project_media(spherecut_media::Source::path(path), path, &info)
        .unwrap()
}

/// The grid's 12 frames, then the seam's, on V1: a cut at frame 12.
fn two_clips(dir: &Path) -> PathBuf {
    use spherecut_core::project::{
        Clip, ClipAudio, ClipId, Edit, INITIAL_VIEW, Project, Range, file,
    };
    let grid = small(dir, "keys-grid", spherecut_synth::Pattern::Grid);
    let seam = small(dir, "keys-seam", spherecut_synth::Pattern::Seam);
    let mut p = Project::untitled(media_of(&grid), INITIAL_VIEW).unwrap();
    p.apply(&[Edit::AddMedia {
        media: media_of(&seam),
    }])
    .unwrap();
    let v1 = p.the_sequence().tracks[0].id;
    let seam_id = p.media()[1].id;
    p.apply(&[Edit::AddClip {
        track: v1,
        clip: Clip {
            id: ClipId::NEW,
            media: seam_id,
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
    let path = dir.join("keys.spherecut");
    file::save(&p, &path).unwrap();
    path
}

/// J, K and L drive the sequence (backwards across its cut) and, in the
/// source view, the source's player.
#[test]
fn jkl_plays_a_sequence_back_across_its_cut_and_drives_the_source_view() {
    let dir = common::tmp().join("keys-sequence");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = two_clips(&dir);
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![path];
    let mut h: H = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    until(&mut h, "the sequence", |h| {
        h.state().state.sequence_mode() && h.state().state.sequence_time().is_some()
    });
    let wanted = |h: &H| (h.state().state.play_rate(), h.state().state.play_wanted());

    // From frame 20, in the seam's clip, J plays back into the grid's.
    h.state_mut().state.seek_sequence(at(20), SeekMode::Exact);
    until(&mut h, "frame 20", |h| {
        h.state().state.sequence_time() == Some(at(20))
    });
    h.key_press(egui::Key::J);
    step(&mut h);
    assert_eq!(wanted(&h), (r(-1, 1), true));
    let seq_rate = h.state().state.seq.as_ref().unwrap().player.rate();
    assert_eq!(seq_rate, r(-1, 1), "the sequence's own rate");
    until(&mut h, "back across the cut", |h| {
        h.state().state.sequence_time().is_some_and(|t| t < at(10))
    });
    // It stops at the start, on the first frame.
    until(&mut h, "the start", |h| !h.state().state.play_wanted());
    until(&mut h, "frame 0", |h| {
        h.state().state.sequence_time() == Some(at(0))
    });
    // L twice (in one pass: at 2 the sequence lasts 0.4 s): forward at
    // 2; K: stopped at 1.
    one_pass(&mut h, &[egui::Key::L, egui::Key::L]);
    assert_eq!(wanted(&h), (r(2, 1), true));
    h.key_press(egui::Key::K);
    step(&mut h);
    assert_eq!(wanted(&h), (Rational::ONE, false));
    // J then Space in one pass: J plays backwards and Space pauses it,
    // the rate kept (the review's finding H); K puts it back to 1.
    one_pass(&mut h, &[egui::Key::J, egui::Key::Space]);
    assert_eq!(wanted(&h), (r(-1, 1), false), "J then Space");
    h.key_press(egui::Key::K);
    step(&mut h);

    // Ctrl+L loops In (frame 10) to Out (after frame 14), across the cut.
    let mark = |h: &mut H, k: i64, key: egui::Key| {
        h.state_mut().state.seek_sequence(at(k), SeekMode::Exact);
        until(h, "the mark's frame", |h| {
            h.state().state.sequence_time() == Some(at(k))
        });
        h.key_press(key);
        step(h);
    };
    mark(&mut h, 10, egui::Key::I);
    mark(&mut h, 14, egui::Key::O);
    assert_eq!(
        spherecut_app::timeline_pane::marks(&h.state().state),
        [Some(at(10)), Some(at(15))]
    );
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    step(&mut h);
    assert!(h.state().state.reframe.looping);
    h.key_press(egui::Key::Space);
    step(&mut h);
    until(&mut h, "past frame 13", |h| {
        h.state().state.sequence_time().is_some_and(|t| t >= at(13))
    });
    until_round(&mut h, "round to In", |h| h.state().state.sequence_time());
    assert!(h.state().state.play_wanted(), "the loop stopped");
    assert!(h.state().state.sequence_time().unwrap() >= at(10));
    h.key_press(egui::Key::K);
    step(&mut h);

    // The source view: its own player takes the keys.
    let seam = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .media()[1]
        .id;
    spherecut_app::source_view::open(&mut h.state_mut().state, seam);
    until(&mut h, "the source's frame", |h| {
        spherecut_app::source_view::at(&h.state().state).is_some() && {
            let s = &h.state().state;
            s.source
                .showing
                .as_ref()
                .is_some_and(|o| o.snapshot.shown.first().copied().flatten().is_some())
        }
    });
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::L);
    step(&mut h);
    assert_eq!(wanted(&h), (r(1, 2), true));
    // The sequence's player is left as it was.
    let seq = &h.state().state.seq.as_ref().unwrap().player;
    assert_eq!((seq.rate(), seq.want_play()), (Rational::ONE, false));
    step(&mut h);
    let _ = h.get_by_label("½×");
    h.key_press(egui::Key::K);
    step(&mut h);
    assert_eq!(wanted(&h), (Rational::ONE, false));
    // J then Space in one pass, in the source view too.
    one_pass(&mut h, &[egui::Key::J, egui::Key::Space]);
    assert_eq!(wanted(&h), (r(-1, 1), false), "the source's J then Space");
    h.key_press(egui::Key::K);
    step(&mut h);

    // Its own loop over its own In (frame 3) to Out (after frame 6).
    let source_frame = |h: &H| {
        let s = &h.state().state;
        let t = spherecut_app::source_view::at(s)?;
        RATE.time_to_frame(t, Rounding::Floor).ok()
    };
    let mark = |h: &mut H, k: i64, key: egui::Key| {
        spherecut_app::source_view::seek(&mut h.state_mut().state, at(k), SeekMode::Exact);
        until(h, "the source mark's frame", |h| source_frame(h) == Some(k));
        h.key_press(key);
        step(h);
    };
    mark(&mut h, 3, egui::Key::I);
    mark(&mut h, 6, egui::Key::O);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::L);
    step(&mut h);
    assert!(h.state().state.source.looping);
    assert!(
        h.state().state.reframe.looping,
        "the source's Ctrl+L changed the project's loop"
    );
    let _ = h.get_by_label("Loop");
    h.key_press(egui::Key::Space);
    step(&mut h);
    until(&mut h, "the source past frame 5", |h| {
        source_frame(h).is_some_and(|k| k >= 5)
    });
    until_round(&mut h, "the source round to its In", |h| {
        spherecut_app::source_view::at(&h.state().state)
    });
    assert!(h.state().state.play_wanted(), "the source's loop stopped");
    assert!(source_frame(&h).unwrap() >= 3);
    h.key_press(egui::Key::K);
    step(&mut h);
}
