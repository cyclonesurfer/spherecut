//! The window never waits on a slow stitch profile directory (M3 plan
//! 13.5's M3.16 case): the whole app with the Stitch pane's Profile line
//! open over a stitch profile folder whose every job is held, the harness
//! thread marked so that any wait through `may_block` panics, and each
//! step within 250 ms, as in tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as tests/never_blocks_camera.rs, tests/never_blocks_refused.rs and
//! tests/never_blocks_seam.rs are: M3 plan amendment 14 hands M3.16 its
//! `never_blocks` case so, since a fourth window test in that binary
//! pushed M3.10's undo step past the 250 ms bound in 8 of 13 quiet runs.
//! It holds that one test, so that its steps share no thread with another
//! window's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_app::notices::{NoticeAction, NoticeKind};
use spherecut_app::profile::{
    APPLY_MENU, PROFILE_NAME, ProfileHold, READING, SAVE_AS, SAVE_BUTTON, SAVE_WINDOW,
    USE_FOR_CAMERA,
};
use spherecut_app::stitch::PANE;
use spherecut_camera::profile as store;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_media::Source;
use spherecut_media::backend::FfmpegBackend;
use spherecut_synth::project::fixture_tune;
use spherecut_testkit::control::must_fail;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(20);

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone (real 3.83, 3.66 and 3.66 s; user 4.95 to 5.24 s, sys
/// 0.51 to 0.56 s, on lavapipe, the machine otherwise quiet) plus 20 %,
/// as tests/never_blocks_seam.rs's is set. Unit (b)'s 1.3 s share of M3
/// plan 19.6's "exposure and profiles ≤ 3 s each", for this binary,
/// tests/profile.rs's window and profile.rs's unit tests, is past with
/// this binary alone: a window costs about 1.3 s here, and the binary
/// pays its own start. It is printed against, never enforced.
const BUDGET_S: f64 = 4.6;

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

    /// Steps until `done` holds of the window, or fail after [`WAIT`]
    /// saying `what`.
    fn until(
        &mut self,
        h: &mut Harness<'_, SpherecutApp>,
        what: &str,
        mut done: impl FnMut(&Harness<'_, SpherecutApp>) -> bool,
    ) {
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

/// The Profile line's control `label` pressed through AccessKit, which
/// needs no scroll (the line is the last of the pane's `ScrollArea`), and
/// its one queued event given a step of its own.
fn press(h: &mut Harness<'_, SpherecutApp>, clock: &mut Clock, label: &str) {
    h.get_by_role_and_label(Role::Button, label)
        .click_accesskit();
    clock.step(h, label);
}

/// The app never waits on a slow stitch profile directory (M3 plan 13.5,
/// "a slow profile directory (M3.16)"), set up as
/// `the_app_never_waits_with_the_stitch_pane_open_and_a_pair_locked` is
/// but over `FfmpegBackend` itself: the hold is what is slow. A root of
/// the test's own holds stitch profile `a` of the small file's camera,
/// with synth's fixture tune, marked as its default; every job that
/// touches `camera::profile`, the making job's read of the default among
/// them, waits at a hold of the test's while it is shut. Phase 1, shut:
/// steps until a job waits, then 30 steps in which the pane shows its one
/// line and no number, slider or choice and nothing is stitched; released,
/// the pair shows stitched with `a`'s tune and reference and its notice.
/// Phase 2, shut again once no job waits: Apply… opened, reading while
/// its listing waits; Save profile as… "b", its save waiting; Use for this
/// camera, its mark waiting; ten steps more. Released, until no profile
/// job runs: the menu opened again lists `a` and `b`, and `b.json` is
/// written. Every step within [`STEP`], none panicking through
/// `may_block`; every press goes through AccessKit ([`press`]).
///
/// Controls: `camera::profile::list` on the marked thread panics rather
/// than return; and Reading profiles… shows while the listing waits.
#[test]
fn the_app_never_waits_on_a_slow_profile_directory() {
    let _t = Timed(Instant::now());

    // Unmarked: the camera's source, and a, saved and marked.
    let small = common::insv_small();
    let report = spherecut_media::probe::probe(small).unwrap();
    let source = spherecut_media::project::camera_source(Source::path(small), &report)
        .unwrap()
        .expect("a source");
    let root = common::tmp().join("slow-profiles");
    if root.exists() {
        std::fs::remove_dir_all(&root).unwrap();
    }
    let mut a = store::of_source("a", &source, 0).unwrap();
    a.tune = fixture_tune();
    assert_ne!(a.tune, source.tune, "another tune than the made one");
    let a_saved = store::save(&root, &a).unwrap();
    store::mark_default(&root, &source.camera, "a").unwrap();
    let folder = store::folder(&root, &source.camera).unwrap();
    let hold = Arc::new(ProfileHold::new());
    assert!(!hold.is_open(), "the hold starts shut");

    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![small.to_path_buf()];

    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
    let returned =
        std::panic::catch_unwind(AssertUnwindSafe(|| store::list(&root, &source.camera))).is_ok();
    must_fail(
        "camera::profile::list on the UI thread: it returned",
        returned,
    );
    let mut app = SpherecutApp::new(parts);
    app.state.profile_root = Some(root.clone());
    app.state.controls.profile_hold = Some(hold.clone());
    let mut h = common::harness(app, &rs, [960.0, 600.0], 1.0);
    let mut clock = Clock {
        slowest: Duration::ZERO,
        steps: 0,
    };
    h.get_by_role_and_label(Role::Button, "Stitch").click();
    clock.step(&mut h, "the Stitch tab");
    clock.step(&mut h, "the Stitch tab");

    // Phase 1, the hold shut: the making job's read of the default held.
    clock.until(&mut h, "the default's read held", |_| hold.waiting() >= 1);
    for _ in 0..30 {
        clock.step(&mut h, "held");
        assert!(!h.state().state.stitched(), "stitched while held");
    }
    let pane = h.get_by_label(PANE);
    let lines: Vec<String> = pane
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect();
    for role in [Role::SpinButton, Role::Slider, Role::ComboBox] {
        assert_eq!(pane.query_all_by_role(role).count(), 0, "{role:?} held");
    }
    assert_eq!(lines.len(), 1, "{lines:?}");
    eprintln!(
        "held: {} jobs wait; the pane shows {lines:?}",
        hold.waiting()
    );
    clock.print("phase 1, held");

    // Released: stitched, with a's tune and reference and its notice.
    hold.release();
    clock.until(&mut h, "stitched", |h| h.state().state.stitched());
    let s = &h.state().state;
    let camera = s.reframe.doc.as_ref().unwrap().camera().unwrap().clone();
    assert_eq!(camera.profile, Some(a_saved.reference.clone()), "a's");
    assert_eq!(camera.tune, a.tune, "a's tune");
    let notice = s.notices.get(&NoticeKind::Profile).expect("a's notice");
    assert_eq!(notice.action, Some(NoticeAction::UndoProfile), "{notice:?}");
    clock.print("phase 1, released");

    // Phase 2: every phase-1 job past the hold, then shut again.
    clock.until(&mut h, "no job held", |_| hold.waiting() == 0);
    hold.close();
    press(&mut h, &mut clock, APPLY_MENU);
    clock.until(&mut h, "Reading profiles… while the listing waits", |h| {
        h.query_by_label(READING).is_some() && hold.waiting() == 1
    });
    press(&mut h, &mut clock, SAVE_AS);
    clock.until(&mut h, "the save window", |h| {
        h.query_by_label(SAVE_WINDOW).is_some()
            && h.query_by_role_and_label(Role::TextInput, PROFILE_NAME)
                .is_some()
    });
    h.get_by_role_and_label(Role::TextInput, PROFILE_NAME)
        .focus();
    clock.step(&mut h, "the name's field");
    clock.until(&mut h, "the name's field focused", |h| {
        h.get_by_role_and_label(Role::TextInput, PROFILE_NAME)
            .is_focused()
    });
    h.get_by_role_and_label(Role::TextInput, PROFILE_NAME)
        .type_text("b");
    clock.step(&mut h, "b typed");
    clock.until(&mut h, "b in the name's field", |h| {
        h.get_by_role_and_label(Role::TextInput, PROFILE_NAME)
            .value()
            .is_some_and(|v| v == "b")
    });
    press(&mut h, &mut clock, SAVE_BUTTON);
    clock.until(&mut h, "the save held", |_| hold.waiting() == 2);
    press(&mut h, &mut clock, USE_FOR_CAMERA);
    clock.until(&mut h, "the mark held", |_| hold.waiting() == 3);
    for _ in 0..10 {
        clock.step(&mut h, "held");
    }
    assert!(h.state().state.reframe.profile_pending(), "the jobs run");
    clock.print("phase 2, held");

    // Released: until no profile job runs; the menu opened again.
    hold.release();
    clock.until(&mut h, "every profile job's answer", |h| {
        !h.state().state.reframe.profile_pending()
    });
    assert!(folder.join("b.json").exists(), "b.json written");
    press(&mut h, &mut clock, APPLY_MENU);
    clock.until(&mut h, "the menu shut", |h| {
        h.query_by_label(READING).is_none()
            && h.query_by_role_and_label(Role::Button, "a").is_none()
    });
    press(&mut h, &mut clock, APPLY_MENU);
    clock.until(&mut h, "a and b listed", |h| {
        ["a", "b"]
            .iter()
            .all(|n| h.query_by_role_and_label(Role::Button, n).is_some())
    });
    press(&mut h, &mut clock, APPLY_MENU);
    clock.until(&mut h, "the menu closed", |h| {
        h.query_by_role_and_label(Role::Button, "a").is_none()
    });
    clock.print("phase 2, released");

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}
