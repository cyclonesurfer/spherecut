//! The UI thread never waits, with the whole app (M1 plan section 8.6):
//! its backend holds every open and decode until released, and the
//! harness thread is marked, so any wait on it through `may_block` would
//! panic. Each of 60 steps returns within 250 ms, a bound set by
//! lavapipe's rendering that a hang or a wait on the decoder would pass;
//! the viewer says it is decoding meanwhile; released, the first frame
//! shows within 30 steps. A camera's file opens, its trailer read and its
//! project made, under the same bound, until its pair shows stitched;
//! with the Stitch pane open, gated and then locked, its edits too; a
//! pair the lock refused, with the export window showing the export's
//! refusal of it (the M3.11 review's R1); and an export's end, whose job
//! holds its device's drop, under the same bound (F046).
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
use spherecut_core::{FrameRate, Time};
use spherecut_export::ExportFault;
use spherecut_export::source::{Refusal, lock_field, pair_refusal};
use spherecut_media::Source;
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest, VideoStreamInfo};
use spherecut_playback::{LockStatus, PlayState};
use spherecut_synth::fake::GatedBackend;
use spherecut_synth::insv::InsvFault;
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

/// The app never waits with a pair the lock refused and the export
/// window's refusal of it showing (the M3.11 review's R1):
/// `insv_fault(StssDiffer)` opened in a window over FFmpeg's backend once
/// the harness is made, the thread marked and the guard shown live
/// before; each step within [`STEP`] until the snapshot says the lock refused
/// the pair on `stss` and its project is made; then the export window,
/// each step within the bound until it shows `Refusal::LensesDontLock`'s
/// words for `stss` with Start off, 30 steps more with it open, and its
/// Start clicked, which starts nothing: the window reads the refusal
/// from its snapshot, never from the tracks. Control: the export's own
/// reading, `source::pair_refusal` of the same file with its lenses'
/// decoders' infos (opened before the thread is marked), which refuses
/// it on `stss` off the UI thread, panics on the marked thread through
/// the timing tables' `may_block` rather than return.
#[test]
fn the_app_never_waits_with_a_refused_pair_and_its_export_refusal_shown() {
    let file = common::insv_fault(InsvFault::StssDiffer);
    let report = spherecut_media::probe::probe(&file).unwrap();
    let source = spherecut_media::project::camera_source(Source::path(&file), &report)
        .unwrap()
        .expect("a source");
    let backend = FfmpegBackend::new();
    let infos: [VideoStreamInfo; 2] = source.tracks.map(|t| {
        let request = VideoRequest {
            stream: Some(t as usize),
            ..VideoRequest::default()
        };
        backend.open_video(&file, &request).unwrap().info().clone()
    });
    let read = || pair_refusal(&backend, &file, &source, infos.each_ref());
    let field = lock_field::STSS;
    assert_eq!(read(), Some(Refusal::LensesDontLock { field }));
    let words = Refusal::LensesDontLock { field }.message(&file);
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));

    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
    let returned = std::panic::catch_unwind(AssertUnwindSafe(read)).is_ok();
    must_fail("pair_refusal on the UI thread: it returned", returned);
    // Opened once the harness is built, whose build runs passes of its
    // own, so that every pass of the open is timed here.
    let mut h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    h.state_mut().state.open(file.clone());
    let mut clock = Clock {
        slowest: Duration::ZERO,
        steps: 0,
    };
    let refused = |h: &Harness<'_, SpherecutApp>| {
        let s = &h.state().state;
        let on = s.snapshot.lock.map(|l| l.status);
        s.snapshot.path.as_deref() == Some(file.as_path())
            && on == Some(LockStatus::Refused { field })
            && s.reframe.doc.is_some()
            && !s.reframe.pending()
    };
    let began = Instant::now();
    while !refused(&h) {
        clock.step(&mut h, "until refused");
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "not refused on {field} within 20 s: {:?}",
            h.state().state.snapshot.lock
        );
    }
    eprintln!(
        "refused on {field} at step {}, the slowest step so far {:?}",
        clock.steps, clock.slowest
    );

    // The export window, until it shows the refusal.
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    while h.query_by_label(&words).is_none() {
        clock.step(&mut h, "the export window");
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "the export window showed no refusal within 30 s"
        );
    }
    for _ in 0..30 {
        clock.step(&mut h, "the refusal shown");
    }
    let start = h.get_by_label("Start");
    assert!(start.accesskit_node().is_disabled(), "Start is on");
    start.click();
    clock.step(&mut h, "Start clicked");
    assert!(!h.state().state.export.running(), "an export started");
    let _ = h.get_by_label(&words);
    eprintln!(
        "the export window's refusal: the slowest of {} steps took {:?}",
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
