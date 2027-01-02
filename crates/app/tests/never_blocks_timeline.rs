//! The timeline never holds the UI thread (m5-plan 6.1, M5.5, D125): a
//! project of two files, one with audio, opened in a window over
//! FFmpeg's backend with the harness thread marked so that any wait
//! through `may_block` panics, each step within tests/never_blocks.rs's
//! bound while the pane's thumbnails and waveforms load, while the
//! sequence plays through its cut, and while a clip is dragged. Then the
//! pictures and peaks are those of the files, and a window's cache gives
//! them back once a file is gone.
//!
//! In a test binary of its own, as the other never_blocks tests are, so
//! that no other test's work shares its steps' time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use spherecut_app::SpherecutApp;
use spherecut_app::peeks::{Peeks, THUMB_H, THUMB_W, WAVE_RATE};
use spherecut_app::timeline_pane;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{
    Clip, ClipAudio, ClipId, Edit, INITIAL_VIEW, Media, Project, Range, Track, TrackId, TrackKind,
    file,
};
use spherecut_core::{FrameRate, Time};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
use spherecut_media::project::project_media;
use spherecut_synth::Pattern;
use spherecut_synth::media::{self, Audio, Codec, Spec};
use spherecut_testkit::control::must_fail;

type H = Harness<'static, SpherecutApp>;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

fn at(n: i64) -> Time {
    FrameRate::FPS_30.frame_to_time(n).unwrap()
}

/// Runs `f` on a thread of its own, off the marked UI thread.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// A small lossless file of `pattern`, 12 frames at 30 fps, in a folder
/// of this test's own.
fn small(dir: &Path, name: &str, pattern: Pattern, audio: Audio) -> PathBuf {
    media::write(
        &Spec {
            name: name.into(),
            pattern,
            width: 384,
            height: 192,
            frames: 12,
            codec: Codec::H264Lossless,
            spherical: true,
            audio,
            ..Spec::default()
        },
        dir,
    )
    .unwrap()
}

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

/// The grid's 12 frames, then the tone's on V1; the tone's audio on A1.
fn project(grid: &Path, tone: &Path) -> Project {
    let mut p = Project::untitled(media_of(grid), INITIAL_VIEW).unwrap();
    let sequence = p.the_sequence().id;
    let v1 = p.the_sequence().tracks[0].id;
    p.apply(&[
        Edit::AddMedia {
            media: media_of(tone),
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
    let tone_id = p.media()[1].id;
    let a1 = p.the_sequence().tracks[1].id;
    let clip = |place: i64| Clip {
        id: ClipId::NEW,
        media: tone_id,
        source: Range {
            start: at(0),
            end: at(12),
        },
        at: at(place),
        markers: Vec::new(),
        view: INITIAL_VIEW.anim(Time::ZERO),
        link: None,
        audio: ClipAudio::ON,
    };
    p.apply(&[
        Edit::AddClip {
            track: v1,
            clip: clip(12),
        },
        Edit::AddClip {
            track: a1,
            clip: clip(0),
        },
    ])
    .unwrap();
    p
}

/// One step, within [`STEP`], paced as a display would.
fn step(h: &mut H, what: &str) {
    let stepped = common::timed_step(h);
    assert!(stepped.took() < STEP, "{what}: a step took {stepped}");
    common::pace(FRAME);
}

/// Steps within [`STEP`] until `done`, at most 20 s.
fn until(h: &mut H, what: &str, done: impl Fn(&SpherecutApp) -> bool) {
    let began = Instant::now();
    while !done(h.state()) {
        step(h, what);
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{what}: not within 20 s"
        );
    }
}

/// How many files the cache's folder holds.
#[expect(
    clippy::disallowed_methods,
    reason = "the test's look at the cache, off the marked thread"
)]
fn cache_files(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn the_timeline_loads_plays_and_drags_without_holding_the_ui_thread() {
    let dir = common::tmp().join("never-blocks-timeline");
    let cache = dir.join("cache");
    let (grid, tone, path, p) = elsewhere(|| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let grid = small(&dir, "nb-grid", Pattern::Grid, Audio::None);
        let tone = small(&dir, "nb-tone", Pattern::Seam, Audio::Mono);
        let p = project(&grid, &tone);
        let path = dir.join("cut.spherecut");
        file::save(&p, &path).unwrap();
        (grid, tone, path, p)
    });
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![path];

    mark_ui_thread_with(OnBlock::Panic);
    let returned = std::panic::catch_unwind(|| {
        spherecut_app::peeks::make(
            &FfmpegBackend::new(),
            &p.media()[0],
            &std::sync::atomic::AtomicBool::new(false),
        )
    })
    .is_ok();
    must_fail("a peek made on the UI thread: it returned", returned);
    // The cache's folder set before the harness's own first passes.
    let mut app = SpherecutApp::new(parts);
    app.state.peeks.root = Some(cache.clone());
    let mut h = common::harness(app, &rs, [640.0, 480.0], 1.0);

    // The pane shows, and its pictures and peaks load on their jobs.
    until(&mut h, "the pictures and peaks", |a| {
        a.state.sequence_mode() && a.state.timeline.rect.is_some() && a.state.peeks.settled()
    });
    let ctx = h.ctx.clone();
    let (media, tone_media) = (&p.media()[0], &p.media()[1]);
    let (grid_peek, _) = h
        .state_mut()
        .state
        .peeks
        .get(&ctx, media)
        .expect("the grid's");
    let (tone_peek, _) = h
        .state_mut()
        .state
        .peeks
        .get(&ctx, tone_media)
        .expect("the tone's");
    // A picture a frame, at each frame's time.
    assert_eq!(grid_peek.thumbs.len(), 12);
    for (k, (t, rgba)) in grid_peek.thumbs.iter().enumerate() {
        assert!((t - k as f64 / 30.0).abs() < 1e-6, "picture {k} at {t}");
        assert_eq!(rgba.len(), (THUMB_W * THUMB_H * 4) as usize);
    }
    // Each file's own: the grid's pictures aren't the seam's.
    assert_ne!(grid_peek.thumbs[0].1, tone_peek.thumbs[0].1);
    // The grid has no audio; the tone's peaks run its 0.4 s, at its
    // amplitude, a quarter of full scale (64).
    assert!(grid_peek.wave.is_empty());
    let want = (0.4 * f64::from(WAVE_RATE)) as usize;
    assert!(
        tone_peek.wave.len().abs_diff(want) <= 1,
        "{} peaks",
        tone_peek.wave.len()
    );
    assert!(
        tone_peek.wave.iter().all(|&v| (56..=80).contains(&v)),
        "{:?}",
        tone_peek.wave
    );

    // The sequence plays through its cut, from a few frames before it.
    h.state_mut()
        .state
        .seek_sequence(at(9), spherecut_media::backend::SeekMode::Exact);
    until(&mut h, "frame 9", |a| {
        a.state.sequence_time() == Some(at(9))
    });
    h.key_press(egui::Key::Space);
    step(&mut h, "play");
    until(&mut h, "the tone's clip", |a| {
        a.state.sequence_time().is_some_and(|t| t > at(14))
    });

    // A clip dragged, step by step.
    h.key_press(egui::Key::Space);
    step(&mut h, "pause");
    let (rect, view) = {
        let s = &h.state().state;
        (s.timeline.rect.unwrap(), s.timeline.view.unwrap())
    };
    let y = rect.top() + timeline_pane::RULER_PT + timeline_pane::TRACK_PT / 2.0;
    let x = |n: f64| rect.left() + ((n / 30.0 - view.left_s) * view.pt_per_s) as f32;
    let steps = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .history
        .cursor();
    h.drag_at(egui::pos2(x(18.0), y));
    step(&mut h, "the press");
    for n in [20.0, 22.0, 24.0] {
        h.hover_at(egui::pos2(x(n), y));
        step(&mut h, "the drag");
    }
    assert!(
        h.state().state.timeline.gesture.is_some(),
        "a drag under way"
    );
    h.drop_at(egui::pos2(x(24.0), y));
    step(&mut h, "the release");
    step(&mut h, "after");
    assert_eq!(
        h.state()
            .state
            .reframe
            .doc
            .as_ref()
            .unwrap()
            .history
            .cursor(),
        steps + 1,
        "the drag made its step"
    );
    drop(h);
    unmark_ui_thread();

    // The cache holds both files' peeks, and gives the tone's back once
    // its file is gone, where making it again would fail.
    let back = elsewhere(|| {
        assert_eq!(cache_files(&cache), 2);
        std::fs::remove_file(&tone).unwrap();
        let _ = &grid;
        let mut peeks = Peeks::new(Arc::new(FfmpegBackend::new()));
        peeks.root = Some(cache.clone());
        let began = Instant::now();
        loop {
            peeks.poll(&p, (0, 0));
            if peeks.settled() {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(20));
            common::pace(Duration::from_millis(5));
        }
        let ctx = egui::Context::default();
        let got = peeks
            .get(&ctx, &p.media()[1])
            .map(|(peek, _)| (*peek).clone());
        // The control: without the cache, the file that's gone fails.
        let mut fresh = Peeks::new(Arc::new(FfmpegBackend::new()));
        let began = Instant::now();
        loop {
            fresh.poll(&p, (0, 0));
            if fresh.settled() {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(20));
            common::pace(Duration::from_millis(5));
        }
        let uncached = fresh.failed(&p.media()[1]).is_none();
        (got, uncached)
    });
    assert_eq!(back.0.as_ref(), Some(&*tone_peek), "the cache's peek");
    must_fail("a gone file's peek made afresh: it didn't fail", back.1);
}
