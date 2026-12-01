//! The UI thread never waits, with the whole app (M1 plan section 8.6):
//! its backend holds every open and decode until released, and the
//! harness thread is marked, so any wait on it through `may_block` would
//! panic. Each of 60 steps returns within 250 ms, a bound set by
//! lavapipe's rendering that a hang or a wait on the decoder would pass;
//! the viewer says it is decoding meanwhile; released, the first frame
//! shows within 30 steps. A camera's pair with the Stitch pane open,
//! gated and then locked, and its edits, keep the same bound; so do the
//! pane's Measure seam and Estimate distance, run to their lines on
//! their workers, while a measure drawn and read back on the thread
//! itself panics (M3.13); and so does an export's end, whose job holds
//! its device's drop (F046).
//!
//! In its own test binary, so that the other kittests' rendering doesn't
//! share its steps' time. Two cases are binaries of their own for the
//! same reason: a camera's file opened, treated as equirect and stitched
//! again (tests/never_blocks_camera.rs, since M3.11's post round, when
//! beside this binary's three tests its steps took up to 279 ms), and a
//! pair the lock refused, with the export window showing the export's
//! refusal of it (the M3.11 review's R1, tests/never_blocks_refused.rs).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_app::fine_tune::{ESTIMATE_DISTANCE, MEASURE_SEAM};
use spherecut_app::source::SWAP_LENSES;
use spherecut_app::stitch::{PANE, StitchField};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::{FrameRate, Time};
use spherecut_export::ExportFault;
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

/// The app never waits across an export's end (F046): `grid_clip()` in
/// a window over FFmpeg's backend, the thread marked before the harness
/// is made; once it shows, an export of its first 3 frames whose job
/// holds its drop 200 ms (`ExportFault::hold_drop`) is started through
/// `export_span`, and every step is within [`STEP`] until it has ended
/// with its report, none panicking through `may_block`: the job drops
/// its device before it sends its result, and the window's
/// `wait(Duration::ZERO)` joins only a thread that has ended. Control,
/// last since its panic leaves the window unusable: the same export in
/// today's order (`ExportFault::old_order`), where the result arrives
/// before the hold and the drop, and a step panics through the
/// `may_block` before `wait`'s join.
#[test]
fn the_app_never_waits_across_an_exports_end() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![common::grid_clip().to_path_buf()];

    mark_ui_thread_with(OnBlock::Panic);
    let mut h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    common::until_shown(&mut h, &rs);

    let hold = ExportFault {
        hold_drop: Some(Duration::from_millis(200)),
        ..ExportFault::default()
    };
    let mut clock = Clock {
        slowest: Duration::ZERO,
        steps: 0,
    };
    let began = Instant::now();
    export_to_its_end(&mut h, &mut clock, "across-its-end.mp4", hold.clone());
    eprintln!(
        "an export's end: ended at step {} after {:?}, the slowest step took {:?}",
        clock.steps,
        began.elapsed(),
        clock.slowest
    );

    // Today's order: the result before the hold and the drop, and a join
    // as soon as it arrives.
    let old = ExportFault {
        old_order: true,
        ..hold
    };
    let stepped = std::panic::catch_unwind(AssertUnwindSafe(|| {
        export_to_its_end(&mut h, &mut clock, "old-order.mp4", old);
    }));
    if let Err(p) = &stepped {
        let words = p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default();
        eprintln!("today's order: a step panicked: {words}");
        assert!(
            words.contains("joining an export's thread") && words.contains("job.rs"),
            "the step panicked, but not through wait's may_block: {words}"
        );
    }
    must_fail(
        "today's order: every step returned across the export's end",
        stepped.is_ok(),
    );

    // eframe drops the app on the UI thread, still marked: the export's
    // drop joins its thread, as it always has.
    drop(h);
    unmark_ui_thread();
}

/// Export the open clip's first 3 frames to `name` in the test's folder
/// with `fault` in its job, each step through `clock` within [`STEP`],
/// until the export has ended with its report, within 20 s.
fn export_to_its_end(
    h: &mut Harness<'_, SpherecutApp>,
    clock: &mut Clock,
    name: &str,
    fault: ExportFault,
) {
    let out = common::tmp().join(name);
    let span = (Time::ZERO, FrameRate::FPS_30.frame_to_time(3).unwrap());
    let s = &mut h.state_mut().state;
    s.controls.export_fault = fault;
    s.export.last = None;
    s.export_span(out, Some(span), true);
    assert!(s.export.running(), "the export didn't start");
    let began = Instant::now();
    let steps = clock.steps;
    loop {
        clock.step(h, name);
        let e = &h.state().state.export;
        if !e.running() {
            assert!(
                matches!(e.last, Some(Ok(_))),
                "{name}: the export ended with {:?}",
                e.last
            );
            return;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{name}: the export hadn't ended within 20 s: running {}, last {:?}, {} steps",
            e.running(),
            e.last,
            clock.steps - steps
        );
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
/// from the GPU").
#[test]
fn the_app_never_waits_while_the_seam_is_measured_or_estimated() {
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

    // The control: Measure seam on the UI thread.
    if h.state().state.snapshot.want_play {
        h.state_mut().state.toggle_play();
    }
    while h.state().state.snapshot.state == PlayState::Playing || !h.state().state.stitched() {
        clock.step(&mut h, "paused");
        assert!(began.elapsed() < Duration::from_secs(40), "not paused");
    }
    h.state_mut().state.controls.measure_on_the_ui_thread = true;
    bring_in(&mut h, &mut clock, MEASURE_SEAM);
    let stepped = std::panic::catch_unwind(AssertUnwindSafe(|| {
        h.get_by_label(PANE)
            .get_by_role_and_label(Role::Button, MEASURE_SEAM)
            .click();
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
/// clicked at its rect's centre: the events `Node::click` queues, each
/// given a step of its own through `clock` (`Harness::step` runs one pass
/// for each queued event, so a `click()` and a step are three passes in
/// one step), the release's the step that takes the press.
fn press(h: &mut Harness<'_, SpherecutApp>, clock: &mut Clock, label: &str) {
    bring_in(h, clock, label);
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
