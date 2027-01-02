//! The media bin never holds the UI thread (m5-plan 6.2, M5.6): a window
//! over a backend whose video opens are held at a gate, the harness
//! thread marked so that any wait through `may_block` panics. Files
//! added to the bin while the gate is closed leave each step within
//! tests/never_blocks.rs's bound, the bin saying it is adding; released,
//! the files come in, each with its facts and its thumbnail, every step
//! still within the bound. A source opened with the gate closed leaves
//! each step within the bound too, the viewer decoding, until released;
//! closed, it lets its player go without waiting on it.
//!
//! In a test binary of its own, as the other never_blocks tests are, so
//! that no other test's work shares its steps' time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use egui_tiles::Tile;
use spherecut_app::{Pane, SpherecutApp, media_bin, source_view};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_media::backend::FfmpegBackend;
use spherecut_synth::Pattern;
use spherecut_synth::fake::GatedBackend;
use spherecut_synth::media::{self, Audio, Codec, Spec};
use spherecut_testkit::control::must_fail;

type H = Harness<'static, SpherecutApp>;

/// The most a step may take, less the longest any thread waited to run
/// meanwhile: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// The steps taken with the gate closed, each within [`STEP`]: enough
/// to show the window going on while a job waits, few enough to keep the
/// test within the everyday budget (about 0.13 s each hold).
const HELD: usize = 4;

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// A small lossless file of `pattern`, 12 frames at 30 fps.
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

/// One step, within [`STEP`], paced as a display would.
fn step(h: &mut H, what: &str) {
    let stepped = common::timed_step(h);
    assert!(stepped.took() < STEP, "{what}: a step took {stepped}");
    common::pace(FRAME);
}

/// Steps within [`STEP`] until `done`, at most 20 s.
fn until(h: &mut H, what: &str, done: impl Fn(&mut H) -> bool) {
    let began = Instant::now();
    while !done(h) {
        step(h, what);
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{what}: not within 20 s"
        );
    }
}

fn media_count(a: &SpherecutApp) -> usize {
    a.state
        .reframe
        .doc
        .as_ref()
        .map_or(0, |d| d.project.media().len())
}

#[test]
fn the_bin_adds_probes_and_draws_without_holding_the_ui_thread() {
    let dir = common::tmp().join("never-blocks-bin");
    // The three files written at once, each on a thread of its own, while
    // the device is made.
    let (gpu, (grid, other, tone)) = std::thread::scope(|s| {
        let files = s.spawn(|| {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::thread::scope(|s| {
                let write = |name: &'static str, pattern, audio| {
                    let dir = &dir;
                    s.spawn(move || small(dir, name, pattern, audio))
                };
                let grid = write("nb-bin-grid", Pattern::Grid, Audio::None);
                let other = write("nb-bin-other", Pattern::Seam, Audio::None);
                let tone = write("nb-bin-tone", Pattern::Seam, Audio::Mono);
                (
                    grid.join().unwrap(),
                    other.join().unwrap(),
                    tone.join().unwrap(),
                )
            })
        });
        let gpu = common::gpu();
        (gpu, files.join().unwrap())
    });
    let rs = common::render_state(&gpu);
    let backend = GatedBackend::new(FfmpegBackend::new());
    let gate = backend.gate.clone();
    gate.release();
    let mut parts = common::parts(&gpu, Arc::new(backend));
    parts.open = vec![grid.clone()];

    mark_ui_thread_with(OnBlock::Panic);
    // The controls: an add's work and a file's facts, run on the marked
    // thread, panic through `may_block` rather than return.
    let returned =
        std::panic::catch_unwind(|| media_bin::media_of(&FfmpegBackend::new(), &other).is_ok())
            .is_ok();
    must_fail("an add's work on the UI thread: it returned", returned);
    let mut h = common::harness(SpherecutApp::new(parts), &rs, [640.0, 480.0], 1.0);
    until(&mut h, "the project", |h| media_count(h.state()) == 1);
    let grid_media = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .media()[0]
        .clone();
    let returned = std::panic::catch_unwind(|| media_bin::facts_of(&grid_media)).is_ok();
    must_fail(
        "a file's facts read on the UI thread: it returned",
        returned,
    );
    h.state_mut()
        .tree
        .make_active(|_, tile| matches!(tile, Tile::Pane(Pane::Bin)));

    // With the gate closed, the adds wait on their jobs; the window
    // doesn't.
    gate.close();
    media_bin::add(&mut h.state_mut().state, vec![other, tone]);
    for _ in 0..HELD {
        step(&mut h, "the adds held");
        assert_eq!(media_count(h.state()), 1, "an add came in through the gate");
    }
    let _ = h.get_by_label("Adding…");

    // Released, both come in, with their facts and their thumbnails.
    gate.release();
    until(&mut h, "the adds", |h| media_count(h.state()) == 3);
    until(&mut h, "the facts and thumbnails", |h| {
        let ctx = h.ctx.clone();
        let s = &mut h.state_mut().state;
        let media = s.reframe.doc.as_ref().unwrap().project.media().to_vec();
        media.iter().all(|m| {
            s.bin.facts(m).is_some()
                && s.peeks
                    .get(&ctx, m)
                    .is_some_and(|(p, _)| !p.thumbs.is_empty())
        })
    });
    let rows = media_bin::rows(&h.state().state);
    assert!(
        rows.iter().all(|r| r.known && r.offline.is_none()),
        "{rows:?}"
    );

    // A source opened while the gate is closed waits on its player's
    // open; the window doesn't, and says it is decoding.
    gate.close();
    let other = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .media()[1]
        .id;
    source_view::open(&mut h.state_mut().state, other);
    for _ in 0..HELD {
        step(&mut h, "the source held");
        assert!(
            h.state().state.shown.is_none(),
            "a frame came through the gate"
        );
    }
    assert_eq!(h.state().state.placeholder(), Some("Decoding…"));
    gate.release();
    until(&mut h, "the source's first frame", |h| {
        h.state()
            .state
            .shown
            .as_ref()
            .is_some_and(|k| k.source == source_view::SOURCE_KEY)
    });

    // Closed, the source lets its player go, told to stop on the marked
    // thread and joined on a job (the review's ninth finding).
    source_view::close(&mut h.state_mut().state);
    for _ in 0..3 {
        step(&mut h, "the source closed");
    }
    assert!(!h.state().state.source.has_player(), "the player let go");

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}
