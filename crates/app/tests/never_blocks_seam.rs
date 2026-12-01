//! Measure seam and Estimate distance never make the UI thread wait (M3
//! plan 13.4 and 13.5): the whole app on a camera's pair over a backend
//! that holds every open and decode until released, the harness thread
//! marked so that any wait through `may_block` panics, each step within
//! 250 ms, as in tests/never_blocks.rs, while both jobs run to their lines
//! on their workers; and a measure drawn and read back on the thread
//! itself panics.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as tests/never_blocks_camera.rs and tests/never_blocks_refused.rs are
//! (M3.11's post round): as that binary's fourth test, its jobs' drawing
//! on lavapipe and its software decode beside the Stitch pane test took
//! that test's undo step past the 250 ms bound, to 254 to 327 ms in 8 of
//! 13 whole runs on a quiet 4-CPU machine, where it is 144 to 201 ms with
//! three tests.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_app::fine_tune::{ESTIMATE_DISTANCE, MEASURE_SEAM};
use spherecut_app::stitch::PANE;
use spherecut_core::Time;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_media::backend::{FfmpegBackend, SeekMode};
use spherecut_playback::PlayState;
use spherecut_synth::fake::GatedBackend;
use spherecut_testkit::control::must_fail;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone (real 5.91, 5.80 and 5.86 s; user 9.8 to 10.0 s, sys
/// 0.64 to 0.78 s, on lavapipe, the machine otherwise quiet) plus 20 %,
/// since M3 plan 19.6's "app kittests ≤ 10 s" row has no share left for
/// M3.13 (amendment 12: "M3.13's share of the row is gone"), so the
/// binary's time is reported as growth of M3's 137.5 s. It is printed
/// against, never enforced.
const BUDGET_S: f64 = 7.1;

/// The test's clock, which prints as it ends how long it took, against
/// [`BUDGET_S`]: the binary's one test, its time is the binary's.
struct Timed(Instant);

impl Drop for Timed {
    fn drop(&mut self) {
        eprintln!(
            "the binary: {:.3} s, of its {BUDGET_S} s budget",
            self.0.elapsed().as_secs_f64()
        );
    }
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

/// The app never waits while the seam is measured or estimated (M3 plan
/// 13.4, 13.5), set up as
/// `the_app_never_waits_with_the_stitch_pane_open_and_a_pair_locked` is:
/// `insv_small()` over a backend that holds every open and decode until
/// released, the thread marked and the guard shown live, the Stitch tab
/// forward by its button; every gated step within [`STEP`]; released,
/// steps until the pair shows stitched, within 20 s (while the gate holds
/// no pair is on screen, and both buttons are disabled). Then Measure
/// seam brought inside the pane ([`press`]) and pressed: its job starts,
/// and steps run until its line shows; then Estimate distance the same
/// way, its job started; then play, and steps until the estimate's line
/// shows or it is cancelled. Every step within [`STEP`], none panicking
/// through `may_block`. Estimate distance opens `FfmpegVideo` itself,
/// not through the app's `MediaBackend`, as the export's decoders do, so
/// the gate never holds it. Control, last since its panic leaves the
/// window unusable: with `Controls::measure_on_the_ui_thread`, Measure
/// seam's draw and read-back run in the press's step on the marked
/// thread, which panics through `may_block` (`Gpu::wait_for_submitted`'s
/// "waiting for the GPU", or `read_region`'s "reading a texture back
/// from the GPU"). Each press waits for its button to take one (enabled,
/// as it is in a pass that drew the pair, [`until_enabled`]); the
/// control's press that reached no measure, its button disabled in the
/// release's pass, is pressed again, up to five times, and one that
/// measured and returned is the fault it guards; it is pressed on the
/// clip's first frame, sought to once play has stopped.
#[test]
fn the_app_never_waits_while_the_seam_is_measured_or_estimated() {
    let _t = Timed(Instant::now());
    let small = common::insv_small();
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let backend = GatedBackend::new(FfmpegBackend::new());
    let gate = backend.gate.clone();
    let mut parts = common::parts(&gpu, Arc::new(backend));
    parts.open = vec![small.to_path_buf()];

    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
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
    eprintln!(
        "gated: the slowest of {} steps took {:?}",
        clock.steps, clock.slowest
    );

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

    // Measure seam, until its line shows.
    let (steps, began) = (clock.steps, Instant::now());
    press(&mut h, &mut clock, MEASURE_SEAM);
    assert!(
        h.state().state.reframe.stitch.measuring.is_some(),
        "Measure seam's press started no job"
    );
    let line = loop {
        clock.step(&mut h, "measuring");
        let pane = &h.state().state.reframe.stitch;
        if pane.measuring.is_none()
            && let Some((_, answer)) = &pane.reading
        {
            let line = match answer {
                Ok(r) => r.line(),
                Err(words) => words.clone(),
            };
            if h.get_by_label(PANE).query_by_label(&line).is_some() {
                break line;
            }
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "Measure seam's line not shown within 20 s"
        );
    };
    eprintln!(
        "Measure seam: {line:?} after {} steps in {:?}, the slowest step so far {:?}",
        clock.steps - steps,
        began.elapsed(),
        clock.slowest
    );

    // Estimate distance, then play, until its line shows or it is
    // cancelled.
    let (steps, began) = (clock.steps, Instant::now());
    press(&mut h, &mut clock, ESTIMATE_DISTANCE);
    assert!(
        h.state().state.reframe.stitch.estimating.is_some(),
        "Estimate distance's press started no job"
    );
    h.state_mut().state.toggle_play();
    loop {
        clock.step(&mut h, "estimating");
        let pane = &h.state().state.reframe.stitch;
        if pane.estimating.is_none() {
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "Estimate distance still running after 30 s"
        );
    }
    let said = h.state().state.reframe.stitch.estimate_said.clone();
    if let Some(said) = &said {
        assert!(
            h.get_by_label(PANE).query_by_label(said).is_some(),
            "the pane doesn't show {said:?}"
        );
    }
    eprintln!(
        "Estimate distance: {said:?} after {} steps in {:?}; the slowest of {} steps took {:?}",
        clock.steps - steps,
        began.elapsed(),
        clock.steps,
        clock.slowest
    );

    // The control: Measure seam on the UI thread, pressed once the button
    // takes a press. A press that reached no measure (its button disabled
    // in the release's pass, the pass having drawn no pair) is pressed
    // again; one that measured and returned is the fault.
    if h.state().state.snapshot.want_play {
        h.state_mut().state.toggle_play();
    }
    while h.state().state.snapshot.state == PlayState::Playing || !h.state().state.stitched() {
        clock.step(&mut h, "paused");
        assert!(began.elapsed() < Duration::from_secs(40), "not paused");
    }
    // Back to the clip's first frame, where the first press measured: a
    // 1 s clip played on may stand at its end.
    h.state_mut().state.seek(Time::ZERO, SeekMode::Exact);
    h.state_mut().state.controls.measure_on_the_ui_thread = true;
    let mut tries = 0;
    let stepped = loop {
        tries += 1;
        assert!(
            tries <= 5,
            "Measure seam's press reached no measure in 5 tries"
        );
        until_enabled(&mut h, &mut clock, MEASURE_SEAM);
        h.state_mut().state.reframe.stitch.reading = None;
        let stepped = std::panic::catch_unwind(AssertUnwindSafe(|| {
            h.get_by_label(PANE)
                .get_by_role_and_label(Role::Button, MEASURE_SEAM)
                .click();
            h.step();
        }));
        if stepped.is_err() {
            break stepped;
        }
        let pane = &h.state().state.reframe.stitch;
        if pane.measuring.is_some() || pane.reading.is_some() {
            eprintln!(
                "on the UI thread: the press's step returned, measuring {}, the reading {:?}",
                pane.measuring.is_some(),
                pane.reading
                    .as_ref()
                    .map(|(_, r)| r.as_ref().map(|r| r.line()))
            );
            break stepped;
        }
        eprintln!("try {tries}: the press reached no measure; pressed again");
    };
    if let Err(p) = &stepped {
        let words = p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default();
        eprintln!("on the UI thread: the press's step panicked: {words}");
        assert!(
            words.contains("waiting for the GPU")
                || words.contains("reading a texture back from the GPU"),
            "the step panicked, but not through the read's may_block: {words}"
        );
    }
    must_fail(
        "Measure seam on the UI thread: the press's step returned",
        stepped.is_ok(),
    );

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}

/// Whether the pane's button `label` lies inside the pane, to the half
/// point egui rounds a widget's rect by.
fn inside(h: &Harness<'_, SpherecutApp>, label: &str) -> bool {
    let pane = h.get_by_label(PANE);
    pane.query_by_role_and_label(Role::Button, label)
        .is_some_and(|b| pane.rect().expand(0.5).contains_rect(b.rect()))
}

/// The pane's button `label` scrolled to and stepped through `clock`
/// until it lies inside the pane, failing with both rects after 40 steps:
/// the seam section is the last block of the pane's `ScrollArea`, and
/// `Node::click` presses at the node's rect.
fn bring_in(h: &mut Harness<'_, SpherecutApp>, clock: &mut Clock, label: &str) {
    h.get_by_label(PANE)
        .get_by_role_and_label(Role::Button, label)
        .scroll_to_me();
    for _ in 0..40 {
        if inside(h, label) {
            return;
        }
        clock.step(h, label);
    }
    let pane = h.get_by_label(PANE);
    let button = pane.get_by_role_and_label(Role::Button, label);
    panic!(
        "{label} at {:?}, not in the pane's {:?} after 40 steps",
        button.rect(),
        pane.rect()
    );
}

/// The pane's button `label` brought inside the pane ([`bring_in`]) and
/// stepped through `clock` until it takes a press: enabled, as it is in a
/// pass that drew the stitched pair with no job of its own running;
/// failing after 40 steps.
fn until_enabled(h: &mut Harness<'_, SpherecutApp>, clock: &mut Clock, label: &str) {
    bring_in(h, clock, label);
    for _ in 0..40 {
        let enabled = !h
            .get_by_label(PANE)
            .get_by_role_and_label(Role::Button, label)
            .accesskit_node()
            .is_disabled();
        if enabled && inside(h, label) {
            return;
        }
        clock.step(h, label);
    }
    panic!("{label} not enabled inside the pane after 40 steps");
}

/// The pane's button `label` brought inside the pane and enabled
/// ([`until_enabled`]) and clicked at its rect's centre: the events `Node::click` queues, each
/// given a step of its own through `clock` (`Harness::step` runs one pass
/// for each queued event, so a `click()` and a step are three passes in
/// one step), the release's the step that takes the press.
fn press(h: &mut Harness<'_, SpherecutApp>, clock: &mut Clock, label: &str) {
    until_enabled(h, clock, label);
    let at = h
        .get_by_label(PANE)
        .get_by_role_and_label(Role::Button, label)
        .rect()
        .center();
    h.event(egui::Event::PointerMoved(at));
    clock.step(h, label);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        });
        clock.step(h, label);
    }
}
