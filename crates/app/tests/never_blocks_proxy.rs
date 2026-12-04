//! The window never waits with a camera's `.insv` beside its LRV, the
//! proxy found, played and toggled off and on (M3 plan 13.5's M3.14
//! case): the whole app over a backend that holds every open and decode,
//! the harness thread marked so that any wait through `may_block` panics,
//! with `read_trailer` called on that thread as its control, and each
//! step within 250 ms, as in tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as tests/never_blocks_camera.rs, tests/never_blocks_refused.rs,
//! tests/never_blocks_seam.rs, tests/never_blocks_profile.rs and
//! tests/never_blocks_exposure.rs are: M3 plan amendment 14 gave M3.16's
//! case a binary of its own, since a fourth window test in that binary
//! pushed M3.10's undo step past the 250 ms bound in 8 of 13 quiet runs,
//! and handed M3.14's case on the same way; it is kept apart for that
//! cause, at the cost of a binary's start.
//!
//! The backend is FFmpeg's behind a gate (`GatedBackend`), which holds
//! every video open and decode while it is closed and lets probes and
//! timing tables through: so the lookup, on the Info pane's probe job,
//! reads the files while the player's opens wait, and each reopen of the
//! switch is in flight while the harness steps.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::SpherecutApp;
use spherecut_app::proxy::Found;
use spherecut_app::settings::Proxies;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_media::backend::FfmpegBackend;
use spherecut_playback::LockStatus;
use spherecut_synth::fake::{Gate, GatedBackend};
use spherecut_testkit::control::must_fail;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(20);

/// The steps of each leg taken with the gate closed.
const GATED: usize = 30;

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone after a `--no-run` build (6.735, 6.650 and 6.694 s as the
/// test printed them; real 7.09, 6.99 and 7.03 s, user 10.9 to 11.2 s,
/// sys 0.72 s, on lavapipe, the machine otherwise quiet at a load of 1.0)
/// plus 20 %, rounded up to a tenth; insv_lrv()'s write took 0.56 to
/// 0.66 s of it. Those ran with `RUST_BACKTRACE=1`, as the cloud
/// machine's shell sets it, so that the controls' three caught panics
/// print their backtraces; a run with it unset took 6.293 s (real
/// 6.62 s). The three legs' steps take most of it: 108 or 109, each
/// paced by [`FRAME`]. Unit (b)'s 2.5 s share of M3 plan 19.6's "LRV ≤
/// 5 s" row, for this binary, tests/proxy.rs and proxy.rs's unit tests,
/// is past with this binary alone. Printed against, never enforced.
const BUDGET_S: f64 = 8.1;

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

/// The app never waits with an Insta360 master beside its LRV, the proxy
/// found, played and toggled off and on (M3 plan 13.5's M3.14 case):
/// `insv_lrv()`'s master opened in a window over FFmpeg's backend behind
/// a closed [`Gate`], the thread marked so that a read through
/// `may_block` panics. Three legs, each its reopen asked with the gate
/// closed, [`GATED`] steps, the gate released, and steps until the
/// reopen shows: the master opened, until the LRV plays in its place
/// (`AppState::proxy_open`); View ▸ "Proxies (LRV)" off, until the
/// master shows stitched; and on again, until the LRV plays. Every step
/// within [`STEP`], none panicking through `may_block`, each wait within
/// [`WAIT`], and the slowest step of each leg printed.
///
/// Reach: after the first leg the lookup found the LRV verified and the
/// window plays it, so `spherecut_app::proxy::look` ran while the thread
/// was marked, on the probe job; and in each leg's gated steps the gate
/// is closed, the player holds the file just asked for and shows no frame
/// of that open ([`held`]), so the reopen was in flight while the harness
/// stepped.
///
/// Controls, first, on the marked thread: the plan's, camera's
/// `read_trailer` of an empty reader, which calls `may_block` before it
/// reads, panics rather than return; and `look` of the master, given its
/// report, panics rather than return, so the lookup itself reaches
/// `may_block`.
#[test]
fn the_app_never_waits_with_an_insv_beside_its_lrv_and_the_proxy_toggled() {
    let _t = Timed(Instant::now());

    // Unmarked: the files written and the master probed, for the control.
    let files = common::insv_lrv();
    let (master, lrv) = (files.master.as_path(), files.lrv.as_deref().unwrap());
    let report = spherecut_media::probe::probe(master).unwrap();
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let backend = GatedBackend::new(FfmpegBackend::new());
    let gate = backend.gate.clone();
    assert!(!gate.is_open(), "the gate starts closed");
    let parts = common::parts(&gpu, Arc::new(backend));

    // From here on this is the UI thread, as eframe's creation callback
    // marks it before the app is made.
    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
    let returned = std::panic::catch_unwind(|| {
        spherecut_camera::insta360::read_trailer(&mut std::io::Cursor::new(Vec::<u8>::new()), 0)
    })
    .is_ok();
    must_fail(
        "camera's read_trailer on the UI thread: it returned",
        returned,
    );
    let returned = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let mut report = report.clone();
        spherecut_app::proxy::look(&mut report, master)
    }))
    .is_ok();
    must_fail("proxy::look on the UI thread: it returned", returned);

    // Opened once the harness is built, whose build runs passes of its
    // own, so that every pass of the open is timed here.
    let mut h: H = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    let mut clock = Clock::default();

    // Leg 1: the master opened, its open held; released, the LRV plays.
    h.state_mut().state.open(master.to_path_buf());
    gated(&mut h, &mut clock, &gate, master, "the master's open");
    gate.release();
    clock.until(&mut h, "the LRV in its master's place", proxied);
    clock.print("leg 1, the master opened and its LRV played");
    let s = &h.state().state;
    assert!(
        matches!(&s.proxy_found, Some((p, Found::Verified(l))) if p == master && l.path == lrv),
        "the lookup found {:?}",
        s.proxy_found
    );
    assert_eq!(s.player_file(), Some(master));

    // Leg 2: View ▸ Proxies (LRV) off, the master's reopen held;
    // released, the master shows stitched.
    gate.close();
    toggle(&mut h, &mut clock, false);
    gated(&mut h, &mut clock, &gate, master, "the master's reopen");
    gate.release();
    clock.until(&mut h, "the master stitched", |h| on_master(h, master));
    clock.print("leg 2, the proxies off and the master stitched");

    // Leg 3: on again, the LRV's open held; released, the LRV plays.
    gate.close();
    toggle(&mut h, &mut clock, true);
    gated(&mut h, &mut clock, &gate, lrv, "the LRV's open");
    gate.release();
    clock.until(&mut h, "the LRV again", proxied);
    clock.print("leg 3, the proxies on and the LRV played");
    assert_eq!(h.state().state.player_file(), Some(master));

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}

/// The View menu's proxies item.
const PROXIES: &str = "Proxies (LRV)";

/// View ▸ "Proxies (LRV)" clicked to `on`, each step timed, until the
/// switch asks the player for the file it switches to: the master off,
/// the LRV on.
fn toggle(h: &mut H, clock: &mut Clock, on: bool) {
    let is = h.state().state.settings.proxies == Proxies::WhenPresent;
    assert_ne!(is, on, "the proxies already {on}");
    if h.query_by_label(PROXIES).is_none() {
        h.get_by_label("View").click();
        clock.step(h, "View ▸");
        clock.step(h, "View ▸");
    }
    h.get_by_label(PROXIES).click();
    clock.until(h, "the switch", |h| {
        let s = &h.state().state;
        s.proxy.as_ref().is_some_and(|p| !p.failed) == on
    });
}

/// [`GATED`] steps with the gate closed, each holding [`held`] of `file`.
fn gated(h: &mut H, clock: &mut Clock, gate: &Gate, file: &Path, what: &str) {
    for i in 0..GATED {
        clock.step(h, what);
        assert!(!gate.is_open(), "{what}: the gate opened");
        if let Err(e) = held(h, file) {
            panic!("{what}, gated step {i}: {e}");
        }
    }
}

/// Whether the player holds `file`'s open, asked last, and shows no frame
/// of it: the open in flight behind the gate.
fn held(h: &H, file: &Path) -> Result<(), String> {
    let s = &h.state().state.snapshot;
    if s.path.as_deref() != Some(file) {
        return Err(format!("the player holds {:?}", s.path));
    }
    if let Some(f) = s.shown.iter().flatten().find(|f| f.epoch == s.epoch) {
        return Err(format!("a frame of the open shows: {f:?}"));
    }
    Ok(())
}

/// Whether the window plays the master's LRV in its place, as
/// `common::until_proxied` waits for: the proxy open, its group locked,
/// a frame of it shown by both members, and the viewer showing one.
fn proxied(h: &H) -> bool {
    let s = &h.state().state;
    let locked = s.snapshot.lock.map(|l| l.status) == Some(LockStatus::Locked);
    let shown = !s.snapshot.shown.is_empty() && s.snapshot.shown.iter().all(Option::is_some);
    s.proxy_open() && locked && shown && s.shown.is_some()
}

/// Whether the window shows `master` stitched, with no proxy, a frame of
/// its open shown by both members.
fn on_master(h: &H, master: &Path) -> bool {
    let s = &h.state().state;
    let ours = s
        .snapshot
        .shown
        .iter()
        .all(|f| f.as_ref().is_some_and(|f| f.epoch == s.snapshot.epoch));
    s.stitched()
        && s.proxy.is_none()
        && s.snapshot.path.as_deref() == Some(master)
        && !s.snapshot.shown.is_empty()
        && ours
        && s.shown.is_some()
}
