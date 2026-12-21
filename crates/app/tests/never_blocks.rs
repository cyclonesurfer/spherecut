//! The UI thread never waits, with the whole app (M1 plan section 8.6):
//! its backend holds every open and decode until released, and the
//! harness thread is marked, so any wait on it through `may_block` would
//! panic. Each of 60 steps returns within 250 ms, less the longest any
//! of the process's threads waited to run meanwhile (DECISIONS D85), a
//! bound set by lavapipe's rendering that a hang or a wait on the decoder
//! would pass;
//! the viewer says it is decoding meanwhile; released, the first frame
//! shows within 30 steps. A camera's pair with the Stitch pane open,
//! gated and then locked, and its edits, keep the same bound; and so
//! does an export's end, whose job holds its device's drop (F046).
//!
//! In its own test binary, so that the other kittests' rendering doesn't
//! share its steps' time. Six cases are binaries of their own for the
//! same reason: a camera's file opened, treated as equirect and stitched
//! again (tests/never_blocks_camera.rs, since M3.11's post round, when
//! beside this binary's three tests its steps took up to 279 ms); a pair
//! the lock refused, with the export window showing the export's refusal
//! of it (the M3.11 review's R1, tests/never_blocks_refused.rs); the
//! Stitch pane's Measure seam and Estimate distance run to their lines
//! (M3.13, tests/never_blocks_seam.rs), whose drawing and decoding beside
//! this binary's tests took the Stitch pane test's undo step past the
//! bound; the Stitch pane's Profile line over a slow stitch profile
//! directory (M3.16, tests/never_blocks_profile.rs), which M3 plan
//! amendment 14 put in a binary of its own for that cause; and the Stitch
//! pane's Exposure line over a slow exposure analysis (M3.15,
//! tests/never_blocks_exposure.rs) and an .insv beside its LRV with the
//! proxy toggled off and on (M3.14, tests/never_blocks_proxy.rs), both
//! for the same cause.
//! A seventh, the caps' patch PNG read on a job of its own while the
//! window draws (M3.20, tests/never_blocks_caps.rs), is apart for the
//! same cause.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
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

/// The most a step may take, less the longest any thread waited to run
/// meanwhile (`common::Stepped`).
const STEP: Duration = Duration::from_millis(250);

/// A step is judged by its wall time less the longest any of the
/// process's threads waited to run meanwhile (DECISIONS D85), so that a
/// box whose CPUs other work takes doesn't fail it, and a step that
/// sleeps, waits on a lock or works on its own thread still does. The
/// rows: a step of this binary's Stitch tab measured beside 12 busy loops
/// on the 4-CPU cloud box, 317.5 ms of wall time, lavapipe's rasterizer
/// threads waiting 120 to 149 ms each to run and the harness thread 100.6
/// ms; a 300 ms sleep on the harness thread; a thread born during the
/// step; one gone before its end; and a kernel with no statistics. Its
/// control, the wall time alone, fails the measured step.
#[test]
fn a_step_is_judged_less_the_longest_wait_to_run() {
    use std::collections::HashMap;
    let ms = |m: f64| Duration::from_secs_f64(m / 1e3);
    let waits = |rows: &[(u64, f64)]| -> HashMap<u64, Duration> {
        rows.iter().map(|&(t, m)| (t, ms(m))).collect()
    };
    type Judge = fn(Duration, &HashMap<u64, Duration>, &HashMap<u64, Duration>) -> Duration;
    let rule = |judge: Judge| -> Result<(), String> {
        let cases = [
            (
                "the Stitch tab beside 12 busy loops",
                ms(317.5),
                waits(&[(1, 900.0), (2, 40.0), (3, 41.0), (4, 42.0)]),
                waits(&[(1, 1000.6), (2, 188.9), (3, 185.5), (4, 173.0)]),
                ms(168.6),
            ),
            (
                "a 300 ms sleep",
                ms(300.0),
                waits(&[(1, 5.0)]),
                waits(&[(1, 5.0)]),
                ms(300.0),
            ),
            (
                "a thread born meanwhile",
                ms(260.0),
                waits(&[]),
                waits(&[(7, 50.0)]),
                ms(210.0),
            ),
            (
                "a thread gone meanwhile",
                ms(260.0),
                waits(&[(7, 50.0)]),
                waits(&[]),
                ms(260.0),
            ),
            (
                "no statistics",
                ms(200.0),
                waits(&[]),
                waits(&[]),
                ms(200.0),
            ),
        ];
        for (name, wall, before, after, want) in cases {
            let got = judge(wall, &before, &after);
            if got.abs_diff(want) > Duration::from_micros(1) {
                return Err(format!("{name}: judged {got:?}, not {want:?}"));
            }
            if (got < STEP) != (want < STEP) {
                return Err(format!("{name}: {got:?} against {STEP:?}"));
            }
        }
        Ok(())
    };
    rule(|wall, before, after| {
        common::Stepped {
            wall,
            waited: common::longest_wait(before, after),
        }
        .took()
    })
    .unwrap();
    // Its control: the wall time alone.
    let why = must_fail("the wall time alone", rule(|wall, _, _| wall));
    assert!(
        why.starts_with("the Stitch tab beside 12 busy loops: judged 317.5ms"),
        "{why}"
    );
}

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
        let stepped = common::timed_step(&mut h);
        let took = stepped.took();
        slowest = slowest.max(took);
        assert!(took < STEP, "step {i} took {stepped}");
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
        let stepped = common::timed_step(&mut h);
        let took = stepped.took();
        assert!(took < STEP, "step {steps} after the release took {stepped}");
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
        let stepped = common::timed_step(h);
        let took = stepped.took();
        self.slowest = self.slowest.max(took);
        assert!(took < STEP, "{what}: step {} took {stepped}", self.steps);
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
