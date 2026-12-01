//! A camera's file opens with no read on the UI thread (M3 plan 13.5):
//! the whole app over FFmpeg's backend, the harness thread marked so that
//! any wait through `may_block` panics, and each step within 250 ms, as
//! in tests/never_blocks.rs, until its pair shows stitched, then again
//! once it is treated as equirect and stitched again.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as that binary is apart from the other kittests (M3.11's post round):
//! of that binary's four tests this one came nearest the bound, its
//! Treat as equirect and Stitch it passes taking 86 to 112 ms alone, 154
//! to 192 ms beside the gated and Stitch pane tests, and 197 to 279 ms
//! with F046's export test beside them too, past the bound in 2 of 10
//! whole runs on a quiet box.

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
use spherecut_testkit::control::must_fail;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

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
