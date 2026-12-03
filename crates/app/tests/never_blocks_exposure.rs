//! The window never waits on a slow exposure analysis (M3 plan 13.5's
//! M3.15 case): the whole app with the Stitch pane's Exposure line over
//! an analysis whose job is held, the harness thread marked so that any
//! wait through `may_block` panics, and each step within 250 ms, as in
//! tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as tests/never_blocks_camera.rs, tests/never_blocks_refused.rs,
//! tests/never_blocks_seam.rs and tests/never_blocks_profile.rs are:
//! M3 plan amendment 14 gave M3.16's case a binary of its own, since a
//! fourth window test in that binary pushed M3.10's undo step past the
//! 250 ms bound in 8 of 13 quiet runs, and this case is kept apart for
//! the same cause, at the cost of a binary's start (M3 plan amendment
//! 15's hand-on).
//!
//! The file is `common::gained()`, the exposure match's twin, rather
//! than `common::insv_small()`: the released analysis must answer, and
//! the twin is drawn for one. Its analysis and Match now's measure both
//! wait at a `spherecut_app::exposure::Hold` of the test's, on their own
//! threads, while it is shut.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_app::exposure::{
    ANALYSING, AUTO, EXPOSURE, EXPOSURE_STEP, FIXED, Hold, MATCH_NOW, MATCH_STEP, MATCHING,
    MODE_STEP, pending,
};
use spherecut_app::fine_tune::{CANCEL, STITCH_CHANGED, WAITING};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::Gains;
use spherecut_media::backend::FfmpegBackend;
use spherecut_testkit::control::must_fail;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(20);

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone after a `--no-run` build (real 4.75, 4.85 and 4.58 s;
/// user 7.8 to 8.4 s, sys 0.8 to 0.9 s, on lavapipe, other work on the
/// machine beside them at a load of 2.0 to 2.7) plus 20 %, rounded up;
/// the twin's write took 0.68 to 0.73 s of it. Three runs at 489706e
/// with `RUST_BACKTRACE` unset took 4.59 to 4.92 s, as those did; with
/// it set, the three controls' caught panics print their backtraces,
/// which took the binary to 4.98 to 5.35 s. Printed against, never
/// enforced.
const BUDGET_S: f64 = 6.0;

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

type H = Harness<'static, SpherecutApp>;

/// Each step timed against [`STEP`], the slowest kept.
#[derive(Default)]
struct Clock {
    slowest: Duration,
    steps: usize,
}

impl Clock {
    fn step(&mut self, h: &mut H, what: &str) {
        self.steps += 1;
        let start = Instant::now();
        h.step();
        let took = start.elapsed();
        self.slowest = self.slowest.max(took);
        assert!(took < STEP, "{what}: step {} took {took:?}", self.steps);
        common::pace(FRAME);
    }

    /// Steps until `done` holds of the window, or fail after [`WAIT`]
    /// saying `what`.
    fn until(&mut self, h: &mut H, what: &str, mut done: impl FnMut(&H) -> bool) {
        let began = Instant::now();
        while !done(h) {
            self.step(h, what);
            assert!(began.elapsed() < WAIT, "{what}: not within {WAIT:?}");
        }
    }

    /// The slowest step since the last print, and how many steps ran,
    /// printed for `phase`; both start again for the next phase.
    fn print(&mut self, phase: &str) {
        eprintln!(
            "{phase}: the slowest of {} steps took {:?}",
            self.steps, self.slowest
        );
        self.slowest = Duration::ZERO;
        self.steps = 0;
    }
}

/// The Exposure line's control `label` of `role` pressed through
/// AccessKit, and its one queued event given a step of its own.
fn press(h: &mut H, clock: &mut Clock, role: Role, label: &str) {
    h.get_by_label(EXPOSURE)
        .get_by_role_and_label(role, label)
        .click_accesskit();
    clock.step(h, label);
}

/// The Exposure line's words: its labels' values, in order.
fn words(h: &H) -> Vec<String> {
    h.get_by_label(EXPOSURE)
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect()
}

/// Whether the Exposure line's button `label` is there and enabled.
fn enabled(h: &H, label: &str) -> bool {
    h.get_by_label(EXPOSURE)
        .query_by_role_and_label(Role::Button, label)
        .is_some_and(|b| !b.accesskit_node().is_disabled())
}

/// The steps done.
fn done(h: &H) -> usize {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .map_or(0, |d| d.history.cursor())
}

/// The last step's label.
fn undo_label(h: &H) -> Option<String> {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.undo_label())
}

/// The app never waits on a slow exposure analysis (M3 plan 13.5, "a
/// slow exposure analysis (M3.15)"), on `common::gained()` opened as a
/// new camera project over `FfmpegBackend`, the Stitch tab forward, with
/// a shut [`Hold`] as `Controls::exposure_hold`. Fixed chosen, one
/// [`MODE_STEP`]; then, phase 1, held: Auto chosen, its analysis held,
/// 30 steps in which the line shows it running ([`ANALYSING`], or
/// [`WAITING`] while the viewer plays) with Cancel; Match now pressed
/// paused, its measure held beside it ([`MATCHING`]); 10 steps more and
/// nothing recorded. Phase 2, released: steps until neither job runs
/// (`spherecut_app::exposure::pending`), and exactly one step more than
/// before the presses, whichever of [`EXPOSURE_STEP`] and [`MATCH_STEP`]
/// landed first, printed, the other's line [`STITCH_CHANGED`], since each
/// key holds the gains it was asked on. Every step within [`STEP`], none
/// panicking through `may_block`; every press goes through AccessKit
/// ([`press`]); the slowest step of each phase printed.
///
/// Controls: `may_block` on the marked thread panics; must fail each,
/// `spherecut_media::camera::exposure_record` of the twin on the marked
/// thread returns rather than panic (13.5's stated control, on the
/// analysis's own reader of the trailer); and last, since its panic
/// leaves the window unusable, Match now under
/// `Controls::match_on_the_ui_thread`, its strips drawn and read back on
/// the marked thread, whose press's step panics through the read's wait
/// for the GPU rather than return.
#[test]
fn the_app_never_waits_on_a_slow_exposure_analysis() {
    let _t = Timed(Instant::now());

    // Unmarked: the twin written.
    let file = common::gained();
    let hold = Arc::new(Hold::new());
    assert!(!hold.is_open(), "the hold starts shut");
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![file.to_path_buf()];

    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
    let returned = std::panic::catch_unwind(AssertUnwindSafe(|| {
        spherecut_media::camera::exposure_record(file)
    }))
    .is_ok();
    must_fail(
        "media::camera::exposure_record on the UI thread: it returned",
        returned,
    );
    let mut app = SpherecutApp::new(parts);
    app.state.controls.exposure_hold = Some(Arc::clone(&hold));
    let mut h = common::harness(app, &rs, [960.0, 600.0], 1.0);
    let mut clock = Clock::default();
    h.get_by_role_and_label(Role::Button, "Stitch")
        .click_accesskit();
    clock.step(&mut h, "the Stitch tab");
    clock.until(&mut h, "stitched", |h| h.state().state.stitched());
    clock.until(&mut h, "the Exposure line", |h| {
        h.query_by_label(EXPOSURE).is_some()
    });
    clock.print("opened");

    // Fixed: one step of ones.
    let off = done(&h);
    press(&mut h, &mut clock, Role::RadioButton, FIXED);
    clock.until(&mut h, "Fixed's step", |h| done(h) == off + 1);
    assert_eq!(undo_label(&h).as_deref(), Some(MODE_STEP));
    let before = done(&h);

    // Phase 1, held: Auto's analysis, then Match now's measure.
    press(&mut h, &mut clock, Role::RadioButton, AUTO);
    clock.until(&mut h, "the analysis held", |_| hold.waiting() == 1);
    for _ in 0..30 {
        clock.step(&mut h, "the analysis held");
        let line = words(&h);
        let running = line
            .iter()
            .any(|w| w.starts_with(ANALYSING) || w == WAITING);
        assert!(
            running && enabled(&h, CANCEL),
            "the analysis's row: {line:?}"
        );
    }
    clock.until(&mut h, "Match now enabled", |h| enabled(h, MATCH_NOW));
    press(&mut h, &mut clock, Role::Button, MATCH_NOW);
    clock.until(&mut h, "Match now held", |_| hold.waiting() == 2);
    for _ in 0..10 {
        clock.step(&mut h, "both held");
    }
    let line = words(&h);
    assert!(line.iter().any(|w| w == MATCHING), "{line:?}");
    assert!(pending(&h.state().state), "both jobs run");
    assert_eq!(done(&h), before, "nothing recorded while held");
    eprintln!("held: {} jobs wait; the line {line:?}", hold.waiting());
    clock.print("phase 1, held");

    // Phase 2, released: both answers, one step.
    hold.release();
    clock.until(&mut h, "both answers", |h| !pending(&h.state().state));
    let first = undo_label(&h);
    let line = words(&h);
    eprintln!("released: {first:?} landed first; the line {line:?}");
    assert_eq!(done(&h), before + 1, "one step: {line:?}");
    assert!(
        matches!(first.as_deref(), Some(EXPOSURE_STEP | MATCH_STEP)),
        "{first:?}"
    );
    assert!(
        line.iter().any(|w| w == STITCH_CHANGED),
        "the other's line: {line:?}"
    );
    clock.print("phase 2, released");

    // Last control: Match now on the UI thread, Fixed chosen again if
    // the analysis landed first.
    let fixed = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.camera())
        .is_some_and(|c| matches!(c.gains, Gains::Fixed { .. }));
    if !fixed {
        let was = done(&h);
        press(&mut h, &mut clock, Role::RadioButton, FIXED);
        clock.until(&mut h, "Fixed's step again", |h| done(h) == was + 1);
    }
    clock.until(&mut h, "Match now enabled", |h| enabled(h, MATCH_NOW));
    h.state_mut().state.controls.match_on_the_ui_thread = true;
    let stepped = std::panic::catch_unwind(AssertUnwindSafe(|| {
        h.get_by_label(EXPOSURE)
            .get_by_role_and_label(Role::Button, MATCH_NOW)
            .click_accesskit();
        h.step();
    }));
    if let Err(p) = &stepped {
        let words = p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default();
        eprintln!("on the UI thread: the press's step panicked: {words}");
        assert!(
            words.contains("waiting for the GPU") || words.contains("reading a frame back"),
            "the step panicked, but not through the read's may_block: {words}"
        );
    }
    must_fail(
        "Match now on the UI thread: the press's step returned",
        stepped.is_ok(),
    );

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}
