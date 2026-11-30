//! The UI thread never waits, with the whole app (M1 plan section 8.6):
//! its backend holds every open and decode until released, and the
//! harness thread is marked, so any wait on it through `may_block` would
//! panic. Each of 60 steps returns within 250 ms, a bound set by
//! lavapipe's rendering that a hang or a wait on the decoder would pass;
//! the viewer says it is decoding meanwhile; released, the first frame
//! shows within 30 steps. A camera's file opens, its trailer read and its
//! project made, under the same bound, until its pair shows stitched; and
//! with the Stitch pane open, gated and then locked, its edits too.
//!
//! In its own test binary, so that the other kittests' rendering doesn't
//! share its steps' time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_app::source::{STITCH_IT, SWAP_LENSES, TREAT_AS_EQUIRECT};
use spherecut_app::stitch::{PANE, StitchField};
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

/// Each step timed against [`STEP`], the slowest kept.
struct Clock {
    slowest: Duration,
    steps: usize,
}

impl Clock {
    fn step(&mut self, h: &mut Harness<'_, SpherecutApp>, what: &str) {
        self.steps += 1;
        let start = Instant::now();
        h.step();
        let took = start.elapsed();
        self.slowest = self.slowest.max(took);
        assert!(took < STEP, "{what}: step {} took {took:?}", self.steps);
        common::pace(FRAME);
    }
}

/// The app never waits with the Stitch pane open and a pair locked (M3
/// plan 13.5): `insv_small()` in the parts' open over a backend that holds
/// every open and decode until released, the thread marked and the guard
/// shown live before the harness is made, and the Stitch tab brought
/// forward by its button. With the gate closed each step is within
/// [`STEP`], nothing shows, and the pane holds no number, one line (the
/// test prints it). Released, each step is timed until the pair shows
/// stitched; then a number of the pane held under way by its focus and
/// changed over several steps, and let go with Enter, one step; then
/// Swap lenses and Ctrl+Z: every step within the bound, none panicking
/// through `may_block`. Control, the plan's ("read_trailer called on the
/// marked thread panics"): `camera_source` on the marked thread, given
/// the file's report, which reaches the trailer's read through
/// `may_block`, panics rather than return.
#[test]
fn the_app_never_waits_with_the_stitch_pane_open_and_a_pair_locked() {
    let small = common::insv_small();
    let report = spherecut_media::probe::probe(small).unwrap();
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let backend = GatedBackend::new(FfmpegBackend::new());
    let gate = backend.gate.clone();
    let mut parts = common::parts(&gpu, Arc::new(backend));
    parts.open = vec![small.to_path_buf()];

    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
    let returned = std::panic::catch_unwind(AssertUnwindSafe(|| {
        spherecut_media::project::camera_source(Source::path(small), &report)
    }))
    .is_ok();
    must_fail("camera_source on the UI thread: it returned", returned);
    let mut h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    let mut clock = Clock {
        slowest: Duration::ZERO,
        steps: 0,
    };
    h.get_by_role_and_label(Role::Button, "Stitch").click();
    clock.step(&mut h, "the Stitch tab");
    clock.step(&mut h, "the Stitch tab");

    // The gate closed.
    for _ in 0..30 {
        clock.step(&mut h, "gated");
        assert!(h.state().state.shown.is_none(), "a frame showed gated");
    }
    let pane = h.get_by_label(PANE);
    let lines: Vec<String> = pane
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect();
    for role in [Role::SpinButton, Role::Slider, Role::ComboBox] {
        assert_eq!(pane.query_all_by_role(role).count(), 0, "{role:?} gated");
    }
    eprintln!(
        "gated: the slowest of {} steps took {:?}; the pane shows {lines:?}",
        clock.steps, clock.slowest
    );
    assert_eq!(lines.len(), 1, "{lines:?}");

    // Released: until stitched.
    gate.release();
    let began = Instant::now();
    while !h.state().state.stitched() {
        clock.step(&mut h, "released");
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "not stitched within 20 s"
        );
    }
    eprintln!(
        "released: stitched at step {}, the slowest step so far {:?}",
        clock.steps, clock.slowest
    );

    // A number held under way over several steps, then let go.
    let yaw = StitchField::Yaw(0);
    let before = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .history
        .cursor();
    h.get_by_role_and_label(Role::SpinButton, yaw.label())
        .focus();
    while !h
        .get_by_role_and_label(Role::SpinButton, yaw.label())
        .is_focused()
    {
        clock.step(&mut h, "the yaw focused");
    }
    for v in [0.5, 1.0, 1.5, 2.0, 2.5] {
        h.get_by_role_and_label(Role::SpinButton, yaw.label())
            .set_value_accesskit(v);
        for _ in 0..3 {
            clock.step(&mut h, "the yaw held");
        }
        assert!(h.state().state.reframe.stitch.editing.is_some());
    }
    h.key_press(Key::Enter);
    let done = |h: &Harness<'_, SpherecutApp>| {
        h.state()
            .state
            .reframe
            .doc
            .as_ref()
            .unwrap()
            .history
            .cursor()
    };
    while done(&h) != before + 1 {
        clock.step(&mut h, "the yaw let go");
        assert!(began.elapsed() < Duration::from_secs(40), "no step");
    }

    // Swap lenses, and its undo.
    h.get_by_role_and_label(Role::Button, SWAP_LENSES).click();
    while done(&h) != before + 2 {
        clock.step(&mut h, "Swap lenses");
        assert!(began.elapsed() < Duration::from_secs(40), "no swap");
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    while done(&h) != before + 1 {
        clock.step(&mut h, "its undo");
        assert!(began.elapsed() < Duration::from_secs(40), "no undo");
    }
    for _ in 0..5 {
        clock.step(&mut h, "after");
    }
    eprintln!(
        "the pane's edits: the slowest of {} steps took {:?}",
        clock.steps, clock.slowest
    );

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}

#[test]
#[ignore = "M3.11 unit (c)"]
fn the_app_never_waits_across_an_exports_end() {
    todo!()
}
