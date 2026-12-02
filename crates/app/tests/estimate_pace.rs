//! Estimate distance stands aside while the viewer plays (M3 plan 13.4
//! and 16): `estimate_distance_stands_aside_while_playing`, 13.4's test,
//! alone, in a binary of its own so that no other kittest's rendering
//! shares its steps' time against the pace's `AT_MOST` (100 ms,
//! `crates/export/src/pace.rs`), as tests/never_blocks.rs keeps its own
//! and the cases of a camera file, of the refused pair and of the seam's
//! jobs keep theirs (tests/never_blocks_camera.rs,
//! tests/never_blocks_refused.rs and tests/never_blocks_seam.rs).
//!
//! One window of [`WINDOW`] on a 10 s camera file's project, a scene at
//! 1.5 m stitched at 5 m (`common::near_long()`), the Stitch pane
//! forward, in legs that each start from the clip's start: Estimate
//! distance pressed while the viewer plays decodes nothing over 20
//! played passes and shows that it waits, and Cancel ends it within two
//! passes; pressed again and left, it starts once play stops and sets the
//! distance in one step. The controls: passes 150 ms apart, past
//! `AT_MOST`, let it decode while playing; and a waiting estimate not
//! cancelled goes on.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::Role;
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_app::fine_tune::{
    CANCEL, ESTIMATE_DISTANCE, ESTIMATE_STEP, WAITING, estimate_decoded,
};
use spherecut_app::stitch::PANE;
use spherecut_core::Time;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_export::pace::AT_MOST;
use spherecut_media::backend::{FfmpegBackend, SeekMode};
use spherecut_playback::PlayState;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone at this commit (real 14.03, 13.57 and 14.55 s; user
/// 24.1 to 24.5 s, sys 2.5 to 2.7 s, on lavapipe, the machine otherwise
/// quiet) plus 20 %, since M3 plan 19.6's "app kittests ≤ 10 s" row has
/// no share left for M3.13 (amendment 12: "M3.13's share of the row is
/// gone"), so the binary's time is reported as growth of M3's 137.5 s.
/// Of it, control 3a's passes 150 ms apart take about 4.7 s and the
/// fixture 3.0 to 3.9 s. On `common::near_long()`, which took the
/// camera file's place in M3.13's fix round (2026-12-02) so that leg 2's
/// estimate has a distance to find, three runs alone took real 16.97,
/// 13.95 and 14.19 s (user 25.9 to 26.5 s, sys 2.4 s; the other lane's
/// work ran beside the first), the fixture 2.8 to 3.1 s. It is printed
/// against, never enforced.
const BUDGET_S: f64 = 17.5;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget. The tests run side
/// by side, so none of them can time the rest: the last line printed is
/// the binary's time.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    BEGAN.get_or_init(Instant::now);
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        let binary = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

type H = Harness<'static, SpherecutApp>;

/// The window's size, in points: 960 × 600, the largest tried, whose
/// passes from play's start, unpaced, all came under `AT_MOST` on
/// lavapipe in each of three runs of this binary on a quiet machine:
/// the largest and median gaps of 24 passes (play, the press's three and
/// 20 played), 48.3 and 39.6, 49.4 and 37.7, 43.4 and 36.2 ms; on
/// `common::near_long()` (M3.13's fix round), 60.9 and 49.2 (the other
/// lane's work beside it), 52.5 and 39.3, 49.0 and 38.2 ms. A
/// `click()` and a step are three passes (`Harness::step` runs one for
/// each queued event), so [`Passes::click`] gives each its own step:
/// timed as one step they made a gap of 97.6 to 130.1 ms. Measured with
/// another build beside it (load 6 to 9), 20 played passes alone gave
/// 960 × 600, 92.9 and 50.0, 88.2 and 77.9, 234.9 and 69.1 ms; 880 ×
/// 550, 96.8 and 71.9, 100.0 and 62.2, 78.0 and 53.1 ms; 800 × 500, 92.6
/// and 54.1, 93.2 and 54.4, 250.6 and 60.8 ms; 720 × 450, 38.9 and 28.8,
/// 67.5 and 43.2, 73.9 and 53.6 ms: a loaded machine breaks the
/// precondition, which then fails as one. No smaller window holds leg 1's
/// running estimate's line: the pane's Distance slider row is 215
/// points wide, so below about 900 points the pane's content is wider
/// than the pane (at 720 × 450, 172 points) and [`WAITING`], wrapped to
/// the content's width, ends 2.5 points past the pane's edge. At 640 ×
/// 400 the pane holds no Estimate distance.
const WINDOW: [f32; 2] = [960.0, 600.0];

/// The played passes of each leg (13.4's 20 steps).
const PLAYED_STEPS: usize = 20;

/// Control 3a's gap between passes, past `AT_MOST`: tests/stitch.rs's
/// `LAG_GAP` (M3.11).
const LAG_GAP: Duration = Duration::from_millis(150);

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(30);

/// The most passes a button is brought into the pane in.
const BRING_IN: usize = 40;

/// A window of [`WINDOW`] on `common::near_long()`'s project opened
/// through the app's parts, on a thread now marked as the UI's;
/// stitched, the Stitch tab forward and the first frame shown.
fn window(gpu: &spherecut_render::Gpu) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![common::near_long().project.clone()];
    mark_ui_thread_with(OnBlock::Panic);
    let mut h = common::harness(SpherecutApp::new(parts), &rs, WINDOW, 1.0);
    common::until_stitched(&mut h);
    h.get_by_role_and_label(Role::Button, "Stitch").click();
    until(&mut h, "the Stitch tab forward", |h| {
        h.query_by_role_and_label(Role::Button, "Stitch")
            .is_some_and(|b| b.accesskit_node().toggled() == Some(Toggled::True))
    });
    common::until_shown(&mut h, &rs);
    (rs, h)
}

/// Step until `done` holds, or fail after [`WAIT`] saying `what`.
fn until(h: &mut H, what: &str, mut done: impl FnMut(&H) -> bool) {
    let start = Instant::now();
    loop {
        h.step();
        if done(h) {
            return;
        }
        assert!(start.elapsed() < WAIT, "{what}: not within {WAIT:?}");
        common::pace(Duration::from_millis(5));
    }
}

/// The passes of a leg, each step timed from the one before it.
#[derive(Debug, Default)]
struct Passes {
    last: Option<Instant>,
    gaps: Vec<Duration>,
}

impl Passes {
    /// One pass, its gap from the last kept.
    fn step(&mut self, h: &mut H) {
        let now = Instant::now();
        if let Some(last) = self.last {
            self.gaps.push(now - last);
        }
        self.last = Some(now);
        h.step();
    }

    /// A primary click on the pane's button `label` at its rect's centre,
    /// the events `Node::click` queues, each given a pass of its own so
    /// that each pass is timed: `Harness::step` runs one pass for each
    /// queued event, so a `click()` and a step are three passes, the
    /// release's the one that takes the press.
    fn click(&mut self, h: &mut H, label: &str) {
        let at = h
            .get_by_label(PANE)
            .get_by_role_and_label(Role::Button, label)
            .rect()
            .center();
        h.event(egui::Event::PointerMoved(at));
        self.step(h);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::default(),
            });
            self.step(h);
        }
    }

    /// Whether every gap came under `AT_MOST`: the stand-aside's
    /// precondition, since a pass that late lets the estimate decode.
    fn under(&self) -> Result<(), String> {
        match self.gaps.iter().position(|g| *g >= AT_MOST) {
            None => Ok(()),
            Some(i) => Err(format!(
                "pass gap {i} took {:?}, at or past AT_MOST's {AT_MOST:?}",
                self.gaps[i]
            )),
        }
    }

    fn print(&self, what: &str) {
        let ms: Vec<String> = self
            .gaps
            .iter()
            .map(|g| format!("{:.1}", g.as_secs_f64() * 1e3))
            .collect();
        let largest = self.gaps.iter().max().copied().unwrap_or_default();
        eprintln!(
            "{what}: {} gaps, largest {:.1} ms: {}",
            self.gaps.len(),
            largest.as_secs_f64() * 1e3,
            ms.join(" ")
        );
    }
}

/// Whether the pane's node `label` of `role` (any role for `None`) lies
/// inside the pane, to the half point egui rounds a widget's rect by.
fn inside(h: &H, role: Option<Role>, label: &str) -> Result<(), String> {
    let pane = h.get_by_label(PANE);
    let node = match role {
        Some(role) => pane.query_by_role_and_label(role, label),
        None => pane.query_by_label(label),
    };
    let Some(node) = node else {
        return Err(format!("the pane holds no {label:?}"));
    };
    let (r, within) = (node.rect(), pane.rect());
    if within.expand(0.5).contains_rect(r) {
        Ok(())
    } else {
        Err(format!("{label} at {r:?}, not in the pane's {within:?}"))
    }
}

/// The pane's node `label` brought inside the pane: scrolled to, and
/// stepped through `passes` until it lies inside, failing with both
/// rects after [`BRING_IN`] passes.
fn bring_in(h: &mut H, passes: &mut Passes, role: Option<Role>, label: &str) {
    if inside(h, role, label).is_ok() {
        return;
    }
    {
        let pane = h.get_by_label(PANE);
        match role {
            Some(role) => pane.get_by_role_and_label(role, label),
            None => pane.get_by_label(label),
        }
        .scroll_to_me();
    }
    for _ in 0..BRING_IN {
        passes.step(h);
        if inside(h, role, label).is_ok() {
            return;
        }
    }
    if let Err(e) = inside(h, role, label) {
        panic!("{e} after {BRING_IN} passes");
    }
}

/// The viewer paused at the clip's start.
fn to_the_start(h: &mut H) {
    if h.state().state.snapshot.want_play {
        h.state_mut().state.toggle_play();
    }
    h.state_mut().state.seek(Time::ZERO, SeekMode::Exact);
    until(h, "paused at the clip's start", |h| {
        let s = &h.state().state;
        !s.snapshot.want_play
            && s.snapshot.state == PlayState::Paused
            && s.shown
                .as_ref()
                .is_some_and(|k| k.frames[0].time == Time::ZERO)
    });
}

/// Play started from the clip's start and passes run until one has run
/// with the viewer playing, so that the pace knows it plays; then
/// Estimate distance pressed on a pass where it is enabled (while the
/// viewer plays, the pair shows at one time only on some passes), until
/// its job runs. Every pass from play's start in `passes`, `gap` between
/// them.
fn play_and_press(h: &mut H, passes: &mut Passes, gap: Duration) {
    to_the_start(h);
    h.state_mut().state.toggle_play();
    for _ in 0..PLAYED_STEPS {
        passes.step(h);
        common::pace(gap);
        if h.state().state.snapshot.want_play {
            break;
        }
    }
    assert!(h.state().state.snapshot.want_play, "not playing");
    passes.step(h);
    common::pace(gap);
    for _ in 0..PLAYED_STEPS {
        let on = h
            .get_by_label(PANE)
            .query_by_role_and_label(Role::Button, ESTIMATE_DISTANCE)
            .is_some_and(|b| !b.accesskit_node().is_disabled());
        if on {
            bring_in(h, passes, Some(Role::Button), ESTIMATE_DISTANCE);
            passes.click(h, ESTIMATE_DISTANCE);
        } else {
            passes.step(h);
        }
        common::pace(gap);
        if h.state().state.reframe.stitch.estimating.is_some() {
            return;
        }
    }
    panic!("Estimate distance not started in {PLAYED_STEPS} played passes");
}

/// What a leg's played passes saw.
#[derive(Debug, Default)]
struct Seen {
    /// The most frames the estimate had decoded.
    decoded: u64,
    /// Whether the estimate ended.
    ended: bool,
    /// The passes on which the pane showed no `WAITING`.
    not_waiting: usize,
}

/// [`PLAYED_STEPS`] played passes, `gap` between them, the estimate's
/// count and the pane's line read after each.
fn played(h: &mut H, passes: &mut Passes, gap: Duration) -> Seen {
    let mut seen = Seen::default();
    for _ in 0..PLAYED_STEPS {
        passes.step(h);
        let s = &h.state().state;
        assert!(s.snapshot.want_play, "stopped playing");
        match estimate_decoded(s) {
            Some(n) => seen.decoded = seen.decoded.max(n),
            None => seen.ended = true,
        }
        if h.get_by_label(PANE).query_by_label(WAITING).is_none() {
            seen.not_waiting += 1;
        }
        common::pace(gap);
    }
    seen
}

/// Leg 1's check of the played passes: the estimate decoded nothing, ran
/// throughout and the pane said it waits throughout.
fn stood_aside(seen: &Seen) -> Result<(), String> {
    if seen.decoded == 0 && !seen.ended && seen.not_waiting == 0 {
        Ok(())
    } else {
        Err(format!(
            "{} frames decoded while playing, the estimate ended {}; {} passes without {WAITING:?}",
            seen.decoded, seen.ended, seen.not_waiting
        ))
    }
}

/// Leg 1's Cancel: `press`ed or not, whether the estimate ended within
/// two passes of the one that took the press, with no frame decoded and
/// no step recorded since `before`.
fn cancel_ends(h: &mut H, passes: &mut Passes, before: usize, press: bool) -> Result<(), String> {
    bring_in(h, passes, Some(Role::Button), CANCEL);
    bring_in(h, passes, None, WAITING);
    inside(h, Some(Role::Button), CANCEL)?;
    inside(h, None, WAITING)?;
    // The click's three passes (as many plain ones without it), the
    // last the press's, then two.
    if press {
        passes.click(h, CANCEL);
    } else {
        for _ in 0..3 {
            passes.step(h);
        }
    }
    let mut decoded = estimate_decoded(&h.state().state).unwrap_or(0);
    for _ in 0..2 {
        passes.step(h);
        decoded = decoded.max(estimate_decoded(&h.state().state).unwrap_or(0));
    }
    let s = &h.state().state;
    let done = s.reframe.doc.as_ref().map_or(0, |d| d.history.cursor());
    match (estimate_decoded(s), decoded, done == before) {
        (None, 0, true) => Ok(()),
        (running, decoded, _) => Err(format!(
            "two passes on: the estimate's count {running:?}, {decoded} frames decoded, the \
             history at {done} steps from {before}"
        )),
    }
}

/// An estimate left running, cancelled and waited out, so that the next
/// leg starts with none.
fn cancel_and_wait(h: &mut H, passes: &mut Passes) {
    if h.state().state.reframe.stitch.estimating.is_none() {
        return;
    }
    bring_in(h, passes, Some(Role::Button), CANCEL);
    h.get_by_label(PANE)
        .get_by_role_and_label(Role::Button, CANCEL)
        .click();
    until(h, "the estimate cancelled", |h| {
        h.state().state.reframe.stitch.estimating.is_none()
    });
}

/// The steps the history holds.
fn done(h: &H) -> usize {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .map_or(0, |d| d.history.cursor())
}

/// Estimate distance stands aside while the viewer plays (M3 plan 13.4,
/// 16; 22.1), in a window of [`WINDOW`] on `common::near_long()`, each
/// leg from the clip's start. 13.4's "presses it, plays 20 steps" is read as
/// play first, then the press: pressed before any played pass, the
/// worker could decode before the pace knows the viewer plays.
///
/// Leg 1: play, Estimate distance pressed, 20 played passes, every pass
/// from play's start (a press's click three of them, [`Passes::click`])
/// under `AT_MOST` from the last (a pass later than that lets the
/// estimate go on, a broken precondition, never a bound widened):
/// nothing decoded and the pane saying [`WAITING`] throughout; then
/// Cancel and that line brought inside the pane and Cancel pressed: the
/// estimate ends within two passes, nothing decoded and no step
/// recorded. Leg 2: pressed
/// again, 20 played passes as in leg 1, then play stopped with no
/// Cancel: it decodes and sets the distance in one [`ESTIMATE_STEP`].
/// Controls, each given leg 1's own check: 3a, leg 1's passes 150 ms
/// apart, past `AT_MOST`, so that it decodes while playing; 3b, leg 1's
/// Cancel check on a waiting estimate where Cancel isn't pressed, which
/// goes on (cancelled after).
#[test]
fn estimate_distance_stands_aside_while_playing() {
    let _t = timed("estimate_distance_stands_aside_while_playing");
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu);
    {
        let mut passes = Passes::default();
        bring_in(&mut h, &mut passes, Some(Role::Button), ESTIMATE_DISTANCE);
    }

    // Leg 1.
    let before = done(&h);
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, Duration::ZERO);
    let seen = played(&mut h, &mut passes, Duration::ZERO);
    passes.print("leg 1, played");
    passes.under().unwrap();
    if let Err(e) = stood_aside(&seen) {
        panic!("leg 1: {e}");
    }
    if let Err(e) = cancel_ends(&mut h, &mut passes, before, true) {
        panic!("leg 1's Cancel: {e}");
    }
    passes.print("leg 1");
    passes.under().unwrap();
    eprintln!("leg 1: {seen:?}, then cancelled within two passes");

    // Leg 2.
    let before = done(&h);
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, Duration::ZERO);
    let seen = played(&mut h, &mut passes, Duration::ZERO);
    passes.print("leg 2");
    passes.under().unwrap();
    if let Err(e) = stood_aside(&seen) {
        panic!("leg 2: {e}");
    }
    let stopped = Instant::now();
    h.state_mut().state.toggle_play();
    let mut most = 0;
    until(&mut h, "the estimate decoding once play stopped", |h| {
        let s = &h.state().state;
        most = most.max(estimate_decoded(s).unwrap_or(0));
        most > 0 || s.reframe.stitch.estimating.is_none()
    });
    common::until_fine_tune_answer(&mut h, WAIT);
    let s = &h.state().state;
    let label = s.reframe.doc.as_ref().and_then(|d| d.undo_label());
    eprintln!(
        "leg 2: {most} frames decoded at the first count; {:?} in {:.3} s from play's stop; the \
         last step {label:?}",
        s.reframe.stitch.estimate_said,
        stopped.elapsed().as_secs_f64()
    );
    assert!(most > 0, "nothing decoded once play stopped");
    assert_eq!(done(&h), before + 1, "{:?}", s.reframe.stitch.estimate_said);
    assert_eq!(label.as_deref(), Some(ESTIMATE_STEP));

    // 3a: passes past AT_MOST.
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, LAG_GAP);
    let seen = played(&mut h, &mut passes, LAG_GAP);
    passes.print("3a");
    let why = must_fail("passes 150 ms apart", stood_aside(&seen));
    eprintln!("3a: {why}");
    cancel_and_wait(&mut h, &mut passes);

    // 3b: Cancel not pressed.
    let before = done(&h);
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, Duration::ZERO);
    let seen = played(&mut h, &mut passes, Duration::ZERO);
    passes.under().unwrap();
    if let Err(e) = stood_aside(&seen) {
        panic!("3b: {e}");
    }
    let why = must_fail(
        "Cancel not pressed",
        cancel_ends(&mut h, &mut passes, before, false),
    );
    eprintln!("3b: {why}");
    passes.print("3b");
    passes.under().unwrap();
    cancel_and_wait(&mut h, &mut passes);
    drop(h);
    unmark_ui_thread();
}
