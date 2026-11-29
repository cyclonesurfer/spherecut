//! The UI thread never waits, with the whole app (M1 plan section 8.6):
//! its backend holds every open and decode until released, and the
//! harness thread is marked, so any wait on it through `may_block` would
//! panic. Each of 60 steps returns within 250 ms, a bound set by
//! lavapipe's rendering that a hang or a wait on the decoder would pass;
//! the viewer says it is decoding meanwhile; released, the first frame
//! shows within 30 steps. A camera's file opens, its trailer read and its
//! project made, under the same bound, until its pair shows stitched.
//!
//! In its own test binary, so that the other kittests' rendering doesn't
//! share its steps' time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::SpherecutApp;
use spherecut_app::source::{STITCH_IT, TREAT_AS_EQUIRECT};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_media::Source;
use spherecut_media::backend::FfmpegBackend;
use spherecut_playback::PlayState;
use spherecut_synth::fake::GatedBackend;
use spherecut_testkit::control::must_fail;

/// The most a step may take.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

#[test]
fn the_app_never_waits_on_a_backend_that_never_answers() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let backend = GatedBackend::new(FfmpegBackend::new());
    let gate = backend.gate.clone();
    let mut parts = common::parts(&gpu, Arc::new(backend));
    parts.open = vec![common::grid_clip().to_path_buf()];

    // From here on this is the UI thread, as eframe's creation callback
    // marks it before the app is made.
    mark_ui_thread_with(OnBlock::Panic);
    // The guard is live: a wait here would have panicked.
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
    let mut h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    let mut slowest = Duration::ZERO;
    for i in 0..60 {
        let start = Instant::now();
        h.step();
        let took = start.elapsed();
        slowest = slowest.max(took);
        assert!(took < STEP, "step {i} took {took:?}");
        let s = &h.state().state;
        assert!(
            s.shown.is_none(),
            "step {i}: a frame showed with the gate closed"
        );
        assert!(
            matches!(s.snapshot.state, PlayState::Opening | PlayState::Seeking),
            "step {i}: the player is {:?}",
            s.snapshot.state
        );
        common::pace(FRAME);
    }
    assert_eq!(h.state().state.placeholder(), Some("Decoding…"));
    let _ = h.get_by_label("Decoding…");
    eprintln!("gated: the slowest of 60 steps took {slowest:?}");

    gate.release();
    let mut steps = 0;
    while !(h.state().state.shown.is_some() && common::last_drawn(&rs) == h.state().state.shown) {
        steps += 1;
        assert!(
            steps <= 30,
            "no frame showed within 30 steps of the release"
        );
        let start = Instant::now();
        h.step();
        let took = start.elapsed();
        assert!(took < STEP, "step {steps} after the release took {took:?}");
        common::pace(FRAME);
    }
    eprintln!("released: the first frame showed at step {steps}");
    assert_eq!(h.state().state.placeholder(), None);
    let _ = h.get_by_label("The picture");

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}

/// A camera's file opens with no read on the UI thread (M3 plan 13.5):
/// `insv_small()` opened in a window on FFmpeg's backend, its trailer
/// read and its project made on jobs, stepped until it shows stitched,
/// each step within the bound, the thread marked so that a read through
/// `may_block` panics; then Edit ▸ Treat as equirect and the offer's
/// "Stitch it", whose read of the trailer is a job too, stepped until it
/// shows stitched again under the same bound. Control: `camera_source`
/// on the marked thread, given the file's report, panics rather than
/// return.
#[test]
fn a_camera_file_opens_with_no_read_on_the_ui_thread() {
    let small = common::insv_small();
    let report = spherecut_media::probe::probe(small).unwrap();
    let source = spherecut_media::project::camera_source(Source::path(small), &report)
        .unwrap()
        .expect("a source");
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));

    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
    let returned = std::panic::catch_unwind(AssertUnwindSafe(|| {
        spherecut_media::project::camera_source(Source::path(small), &report)
    }))
    .is_ok();
    must_fail("camera_source on the UI thread: it returned", returned);
    // Opened once the harness is built, whose build runs passes of its
    // own, so that every pass of the open is timed here.
    let mut h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    h.state_mut().state.open(small.to_path_buf());
    let (steps, slowest) = until_stitched_within(&mut h);
    eprintln!("a camera's file: stitched at step {steps}, the slowest step took {slowest:?}");
    let doc = h.state().state.reframe.doc.as_ref().expect("a project");
    assert_eq!(
        doc.camera(),
        Some(&source),
        "the project's source is camera_source's"
    );

    // Edit ▸ Treat as equirect, then the offer's button: "Stitch it"
    // reads the trailer again, on its job.
    let mut slowest = Duration::ZERO;
    let mut timed_step = |h: &mut Harness<'_, SpherecutApp>, what: &str| {
        let start = Instant::now();
        h.step();
        let took = start.elapsed();
        slowest = slowest.max(took);
        assert!(took < STEP, "{what}: a step took {took:?}");
    };
    h.get_by_label("Edit").click();
    timed_step(&mut h, "Edit ▸");
    timed_step(&mut h, "Edit ▸");
    h.get_by_label(TREAT_AS_EQUIRECT).click();
    let began = Instant::now();
    while h.query_by_role_and_label(Role::Button, STITCH_IT).is_none() {
        timed_step(&mut h, "Treat as equirect");
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "no offer to stitch it within 20 s"
        );
        common::pace(FRAME);
    }
    assert!(!h.state().state.stitched());
    h.get_by_role_and_label(Role::Button, STITCH_IT).click();
    let (again, slowest_again) = until_stitched_within(&mut h);
    eprintln!(
        "treated as equirect and stitched again at step {again}; the slowest step of the two \
         took {:?}",
        slowest.max(slowest_again)
    );
    assert_eq!(
        h.state().state.reframe.doc.as_ref().unwrap().camera(),
        Some(&source),
        "Stitch it's source is camera_source's"
    );

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}

/// Step until the app shows its pair stitched, each step within
/// [`STEP`], giving the steps taken and the slowest.
fn until_stitched_within(h: &mut Harness<'_, SpherecutApp>) -> (usize, Duration) {
    let began = Instant::now();
    let mut slowest = Duration::ZERO;
    let mut steps = 0;
    while !h.state().state.stitched() {
        steps += 1;
        let start = Instant::now();
        h.step();
        let took = start.elapsed();
        slowest = slowest.max(took);
        assert!(took < STEP, "step {steps} took {took:?}");
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "not stitched within 20 s"
        );
        common::pace(FRAME);
    }
    (steps, slowest)
}

#[test]
#[ignore = "M3.10 unit (d)"]
fn the_app_never_waits_with_the_stitch_pane_open_and_a_pair_locked() {
    todo!()
}
