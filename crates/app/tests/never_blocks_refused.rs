//! The UI thread never waits with a pair the frame lock refused and the
//! export window's refusal of it showing (the M3.11 review's R1): the
//! whole app over FFmpeg's backend, the harness thread marked so that
//! any wait through `may_block` panics, and each step within 250 ms, as
//! in tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as that binary is apart from the other kittests: the export window's
//! first pass is this test's slowest step, and rendered beside that
//! binary's tests, four of them then, it took 276 to 370 ms on a quiet
//! box (M3.11's fix round), where alone it takes under 170 ms.
//! tests/never_blocks_camera.rs is a binary of its own for the same
//! reason.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_export::source::{Refusal, lock_field, pair_refusal};
use spherecut_media::Source;
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest, VideoStreamInfo};
use spherecut_playback::LockStatus;
use spherecut_synth::insv::InsvFault;
use spherecut_testkit::control::must_fail;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// The binary's budget, in seconds: the M3 plan 19.6 row this test
/// counts against, "export parity and controls ≤ 15 s (M3.11)", whole,
/// since the fix round's tests have no share of it of their own. It is
/// printed against, never enforced.
const BUDGET_S: f64 = 15.0;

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

/// The app never waits with a pair the lock refused and the export
/// window's refusal of it showing (the M3.11 review's R1):
/// `insv_fault(StssDiffer)` opened in a window over FFmpeg's backend once
/// the harness is made, the thread marked and the guard shown live
/// before; each step within [`STEP`] until the snapshot says the lock
/// refused the pair on `stss` and its project is made; then the export
/// window, each step within the bound until it shows
/// `Refusal::LensesDontLock`'s words for `stss` with Start off, 30 steps
/// more with it open, and its Start clicked, which starts nothing: the
/// window reads the refusal from its snapshot, never from the tracks.
/// Control: the export's own reading, `source::pair_refusal` of the same
/// file with its lenses' decoders' infos (opened before the thread is
/// marked), which refuses it on `stss` off the UI thread, panics on the
/// marked thread through the timing tables' `may_block` rather than
/// return.
#[test]
fn the_app_never_waits_with_a_refused_pair_and_its_export_refusal_shown() {
    let _t = Timed(Instant::now());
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
