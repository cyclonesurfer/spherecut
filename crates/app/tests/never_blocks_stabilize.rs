//! The Stabilize pane's work never waits on the UI thread (M4.9,
//! integration design 5.1 and 6.3): the whole app over FFmpeg's backend,
//! the harness thread marked as tests/never_blocks_camera.rs marks it, in
//! a test binary of its own as that one is.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use spherecut_app::SpherecutApp;
use spherecut_app::stabilize::{ANALYSING, Hold, status};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{Edit, Stabilize, StabilizeMode};
use spherecut_media::backend::FfmpegBackend;
use spherecut_testkit::control::must_fail;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// A camera clip set to Lock plays with its motion read and its
/// stabiliser made off the UI thread: with the job's read held, the
/// window steps on (playing) within tests/never_blocks.rs's bound, the
/// status saying the motion is being analysed and nothing turned; once
/// released the stabiliser arrives, each step still within it. Control:
/// `read_trailer` on the marked UI thread panics rather than return.
#[test]
#[expect(
    clippy::disallowed_methods,
    reason = "the control opens the file read_trailer is handed on the marked thread"
)]
fn the_app_never_waits_on_a_clips_motion() {
    let small = common::insv_small();
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));

    mark_ui_thread_with(OnBlock::Panic);
    let returned = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let mut f = std::fs::File::open(small).unwrap();
        let len = f.metadata().unwrap().len();
        spherecut_camera::insta360::read_trailer(&mut f, len)
    }))
    .is_ok();
    must_fail("read_trailer on the UI thread: it returned", returned);

    let mut h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    h.state_mut().state.open(small.to_path_buf());
    let mut slowest = Duration::ZERO;
    let mut timed = |h: &mut Harness<'_, SpherecutApp>, what: &str| {
        // Judged as wall time less the longest wait to run (D85).
        let stepped = common::timed_step(h);
        let took = stepped.took();
        slowest = slowest.max(took);
        assert!(took < STEP, "{what}: a step took {took:?} ({stepped:?})");
        common::pace(FRAME);
    };
    let began = Instant::now();
    while !h.state().state.stitched() {
        timed(&mut h, "opening");
        assert!(began.elapsed() < Duration::from_secs(20), "not stitched");
    }

    // The read held; Lock set; the clip plays.
    let hold = Hold::closed();
    h.state_mut().state.stab.controls.hold = Some(hold.clone());
    let s = &mut h.state_mut().state;
    let media = s.reframe.doc.as_ref().unwrap().media().unwrap().id;
    let lock = Stabilize {
        mode: StabilizeMode::Lock,
        ..Stabilize::default()
    };
    assert!(s.edit(
        "Stabilize: Lock",
        &[Edit::SetStabilize {
            media,
            stabilize: lock,
        }],
    ));
    s.toggle_play();
    for _ in 0..30 {
        timed(&mut h, "held");
        let st = &h.state().state.stab;
        assert!(st.making.is_some() && st.shown.is_none(), "{st:?}");
        assert_eq!(status(st), ANALYSING);
    }
    hold.release();
    let began = Instant::now();
    while h.state().state.stab.shown.is_none() {
        timed(&mut h, "released");
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "no stabiliser within 20 s: {:?}",
            h.state().state.stab.why_not
        );
    }
    eprintln!("the motion's read held for 30 steps; the slowest step took {slowest:?}");
    drop(h);
    unmark_ui_thread();
}
