//! The exposure analysis stands aside while the viewer plays (M3 plan
//! 13.5 and 16; D56, D72): `analysis_stands_aside_while_playing`, 13.5's
//! test, with an Auto analysis pending: 20 played steps decode no
//! analysis frame, the analysis then ends in one "Exposure match" step,
//! and Cancel while it waits ends it.
//!
//! A timing test, alone in its binary, so that no other kittest's
//! rendering shares its passes' time against the pace's `AT_MOST`
//! (100 ms, `crates/export/src/pace.rs`), as tests/estimate_pace.rs
//! keeps 13.4's; a failure counts only after it fails again run alone.
//!
//! One window of [`WINDOW`] on `common::gained_long()`, a camera's file of
//! 10 s whose lens B is planted at `common::GAINED` over lens A, opened
//! as a new project, the Stitch pane forward and a stale Auto track
//! stored by hand (`common::hand_auto`), so that the Exposure line shows
//! Analyse; the quiet rerun's count set to an hour, so that no rerun
//! starts in a leg. Each leg starts from the clip's start: play, then
//! the press. Its analysis is pressed while the viewer already plays,
//! so its job reaches only the driver's first stand-aside; every later
//! one, where play starts mid-decode, is held by the export crate's
//! `analysis_stands_aside_once_play_starts_mid_decode`
//! (crates/export/tests/analysis_pace.rs), on the driver this window's
//! job calls.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::Role;
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_app::exposure::{
    ANALYSE, AUTO, EXPOSURE, EXPOSURE_STEP, FIXED, MODE_STEP, STALE, analysis_decoded, pending,
};
use spherecut_app::fine_tune::{CANCEL, WAITING};
use spherecut_app::stitch::PANE;
use spherecut_core::Time;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{Gains, gains_basis};
use spherecut_export::pace::AT_MOST;
use spherecut_media::backend::{FfmpegBackend, SeekMode};
use spherecut_playback::PlayState;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone after a `--no-run` build (real 26.40, 25.95 and 26.93 s;
/// user 61.4 to 64.0 s, sys 3.0 to 3.3 s, on lavapipe, nothing else
/// building or testing beside them, the load 1.6 to 2.6 the binary's
/// own) plus 20 %, rounded up to half a second. Of it, the twin's write
/// takes 2.5 to 2.9 s, leg 2's analysis 4.7 to 4.9 s from play's stop,
/// and control 3a's 22 passes, 183 to 234 ms apart, about 4.4 s. It is
/// printed against, never enforced.
const BUDGET_S: f64 = 32.5;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget.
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

/// The window's size, in points: tests/estimate_pace.rs's, whose passes
/// came under `AT_MOST` on lavapipe there.
const WINDOW: [f32; 2] = [960.0, 600.0];

/// The played passes of each leg (13.5's 20 steps).
const PLAYED_STEPS: usize = 20;

/// The gap between a leg's passes, besides the pass's own time.
const PLAY_GAP: Duration = Duration::from_millis(10);

/// Control 3a's gap between passes, past `AT_MOST`: tests/stitch.rs's
/// `LAG_GAP` (M3.11), as tests/estimate_pace.rs's.
const LAG_GAP: Duration = Duration::from_millis(150);

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(30);

/// The most passes a node is brought into the pane in.
const BRING_IN: usize = 40;

/// A window of [`WINDOW`] on `common::gained_long()` opened through the
/// app's parts, the quiet rerun's count an hour long, on a thread now
/// marked as the UI's; stitched, the Stitch tab forward, the first frame
/// shown, and a stale Auto track stored by hand.
fn window(gpu: &spherecut_render::Gpu) -> (egui_wgpu::RenderState, H) {
    let file = common::gained_long();
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![file.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let mut app = SpherecutApp::new(parts);
    app.state.controls.exposure_quiet = Some(Duration::from_secs(3600));
    let mut h = common::harness(app, &rs, WINDOW, 1.0);
    common::until_stitched(&mut h);
    h.get_by_role_and_label(Role::Button, "Stitch")
        .click_accesskit();
    until(&mut h, "the Stitch tab forward", |h| {
        h.query_by_role_and_label(Role::Button, "Stitch")
            .is_some_and(|b| b.accesskit_node().toggled() == Some(Toggled::True))
    });
    common::until_shown(&mut h, &rs);
    common::hand_auto(&mut h, true);
    until(&mut h, "the stale track's Analyse", shows_stale);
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

    /// The Exposure line's control `label` of `role` pressed through
    /// AccessKit: its one queued event given a pass of its own, which
    /// takes the press.
    fn click(&mut self, h: &mut H, role: Role, label: &str) {
        h.get_by_label(EXPOSURE)
            .get_by_role_and_label(role, label)
            .click_accesskit();
        self.step(h);
    }

    /// Whether every gap came under `AT_MOST`: the stand-aside's
    /// precondition, since a pass that late lets the analysis decode.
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

/// Whether the Exposure line's node `label` of `role` (any role for
/// `None`) lies inside the Stitch pane, to the half point egui rounds a
/// widget's rect by.
fn inside(h: &H, role: Option<Role>, label: &str) -> Result<(), String> {
    let line = h.get_by_label(EXPOSURE);
    let node = match role {
        Some(role) => line.query_by_role_and_label(role, label),
        None => line.query_by_label(label),
    };
    let Some(node) = node else {
        return Err(format!("the Exposure line holds no {label:?}"));
    };
    let (r, within) = (node.rect(), h.get_by_label(PANE).rect());
    if within.expand(0.5).contains_rect(r) {
        Ok(())
    } else {
        Err(format!("{label} at {r:?}, not in the pane's {within:?}"))
    }
}

/// The Exposure line's node `label` brought inside the pane: scrolled
/// to, and stepped through `passes` until it lies inside, failing with
/// both rects after [`BRING_IN`] passes.
fn bring_in(h: &mut H, passes: &mut Passes, role: Option<Role>, label: &str) {
    if inside(h, role, label).is_ok() {
        return;
    }
    {
        let line = h.get_by_label(EXPOSURE);
        match role {
            Some(role) => line.get_by_role_and_label(role, label),
            None => line.get_by_label(label),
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
/// with the viewer playing, so that the pace knows it plays; then the
/// Exposure line's `label` of `role` brought in and pressed, until the
/// analysis runs. Every pass from play's start in `passes`, `gap`
/// between them.
fn play_and_press(h: &mut H, passes: &mut Passes, gap: Duration, role: Role, label: &str) {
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
    bring_in(h, passes, Some(role), label);
    passes.click(h, role, label);
    common::pace(gap);
    assert!(
        analysis_decoded(&h.state().state).is_some(),
        "{label} started no analysis"
    );
}

/// What a leg's played passes saw.
#[derive(Debug, Default)]
struct Seen {
    /// The most frames the analysis had decoded.
    decoded: u64,
    /// Whether the analysis ended.
    ended: bool,
    /// The passes on which the line showed no [`WAITING`], which reads
    /// the viewer's state: every played pass shows it while an analysis
    /// runs, whether or not its job stands aside.
    not_waiting: usize,
    /// The passes on which the line showed no [`CANCEL`].
    no_cancel: usize,
}

/// [`PLAYED_STEPS`] played passes, `gap` between them, the analysis's
/// count and the Exposure line read after each.
fn played(h: &mut H, passes: &mut Passes, gap: Duration) -> Seen {
    let mut seen = Seen::default();
    for _ in 0..PLAYED_STEPS {
        passes.step(h);
        let s = &h.state().state;
        assert!(s.snapshot.want_play, "stopped playing");
        match analysis_decoded(s) {
            Some(n) => seen.decoded = seen.decoded.max(n),
            None => seen.ended = true,
        }
        let line = h.get_by_label(EXPOSURE);
        if line.query_by_label(WAITING).is_none() {
            seen.not_waiting += 1;
        }
        if line.query_by_role_and_label(Role::Button, CANCEL).is_none() {
            seen.no_cancel += 1;
        }
        common::pace(gap);
    }
    seen
}

/// Leg 1's check of the played passes: the analysis decoded nothing, ran
/// throughout, and the line said it waits, with Cancel, throughout. The
/// count holds the stand-aside: [`WAITING`] reads the viewer's state
/// (`want_play`, which [`played`] asserts each pass) while an analysis
/// runs, not the pace's, so it adds nothing to the count's check (the
/// review's E19); it is read for the words the line shows.
fn stood_aside(seen: &Seen) -> Result<(), String> {
    if seen.decoded == 0 && !seen.ended && seen.not_waiting == 0 && seen.no_cancel == 0 {
        Ok(())
    } else {
        Err(format!(
            "{} frames decoded while playing, the analysis ended {}; {} passes without {WAITING:?}, \
             {} without {CANCEL}",
            seen.decoded, seen.ended, seen.not_waiting, seen.no_cancel
        ))
    }
}

/// A leg's played passes judged: every gap under `AT_MOST`, the
/// precondition, and [`stood_aside`]; a failure of either names both.
fn judged(passes: &Passes, seen: &Seen, leg: &str) {
    match (passes.under(), stood_aside(seen)) {
        (Ok(()), Ok(())) => {}
        (under, aside) => panic!("{leg}: the passes {under:?}; the stand-aside {aside:?}"),
    }
}

/// The steps done and the stored gains, as a leg began.
#[derive(Debug, Clone, PartialEq)]
struct Before {
    done: usize,
    gains: Gains,
}

impl Before {
    fn of(h: &H) -> Before {
        Before {
            done: done(h),
            gains: stored(h).0,
        }
    }
}

/// Leg 1's Cancel: `press`ed or not, whether the analysis ended within
/// two passes of the one that took the press, with no frame decoded, no
/// step recorded and the gains as they were at `before`.
fn cancel_ends(h: &mut H, passes: &mut Passes, before: &Before, press: bool) -> Result<(), String> {
    bring_in(h, passes, Some(Role::Button), CANCEL);
    bring_in(h, passes, None, WAITING);
    inside(h, Some(Role::Button), CANCEL)?;
    inside(h, None, WAITING)?;
    // The press's pass (a plain one without it), then two.
    if press {
        passes.click(h, Role::Button, CANCEL);
    } else {
        passes.step(h);
    }
    let mut decoded = analysis_decoded(&h.state().state).unwrap_or(0);
    for _ in 0..2 {
        passes.step(h);
        decoded = decoded.max(analysis_decoded(&h.state().state).unwrap_or(0));
    }
    let now = Before::of(h);
    match (analysis_decoded(&h.state().state), decoded, now == *before) {
        (None, 0, true) => Ok(()),
        (running, decoded, _) => Err(format!(
            "two passes on: the analysis's count {running:?}, {decoded} frames decoded, the \
             history at {} steps from {}, the gains {}",
            now.done,
            before.done,
            if now.gains == before.gains {
                "as they were"
            } else {
                "changed"
            }
        )),
    }
}

/// An analysis left running, cancelled through the line and waited out,
/// so that the next leg starts with none.
fn cancel_and_wait(h: &mut H, passes: &mut Passes) {
    if !pending(&h.state().state) {
        return;
    }
    bring_in(h, passes, Some(Role::Button), CANCEL);
    passes.click(h, Role::Button, CANCEL);
    until(h, "the analysis cancelled", |h| !pending(&h.state().state));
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

/// The stored gains and the stored tune's basis.
fn stored(h: &H) -> (Gains, String) {
    let doc = h.state().state.reframe.doc.as_ref().expect("a project");
    let source = doc.camera().expect("a camera's pair");
    (source.gains.clone(), gains_basis(&source.tune))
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

/// Whether the Exposure line's radio button `label` is selected.
fn selected(h: &H, label: &str) -> bool {
    h.get_by_label(EXPOSURE)
        .get_by_role_and_label(Role::RadioButton, label)
        .accesskit_node()
        .toggled()
        == Some(Toggled::True)
}

/// Whether the Exposure line shows the stale note and Analyse.
fn shows_stale(h: &H) -> bool {
    let line = h.get_by_label(EXPOSURE);
    line.query_by_label(STALE).is_some()
        && line
            .query_by_role_and_label(Role::Button, ANALYSE)
            .is_some()
}

/// Whether the Exposure line shows neither the stale note nor Analyse.
fn shows_current(h: &H) -> bool {
    let line = h.get_by_label(EXPOSURE);
    line.query_by_label(STALE).is_none()
        && line
            .query_by_role_and_label(Role::Button, ANALYSE)
            .is_none()
}

/// The viewer paused at the start and a stale track stored by hand
/// unless the line shows one: a control's leg may have let its analysis
/// land.
fn stale_again(h: &mut H) {
    to_the_start(h);
    if !shows_stale(h) {
        // A control's analysis that landed left the track current.
        common::hand_auto(h, true);
        until(h, "a stale track again", shows_stale);
    }
}

/// No analysis starting over `passes` paused passes: the quiet rerun
/// armed would start one in the first, its count none.
fn none_starts(h: &mut H, passes: usize) -> Result<(), String> {
    for i in 0..passes {
        h.step();
        if pending(&h.state().state) {
            return Err(format!("an analysis started at pass {i}"));
        }
        common::pace(PLAY_GAP);
    }
    Ok(())
}

/// The exposure analysis stands aside while the viewer plays (M3 plan
/// 13.5, 16; 22.1), in a window of [`WINDOW`] on
/// `common::gained_long()` with a stale Auto track, each leg from the
/// clip's start: play, then the press, then [`PLAYED_STEPS`] passes
/// [`PLAY_GAP`] apart, every pass from play's start under `AT_MOST` from
/// the last (a pass later than that lets the analysis go on, a broken
/// precondition, never a bound widened). Every press goes through
/// AccessKit and every read of the line is made inside its
/// [`EXPOSURE`] region.
///
/// Leg 1: Analyse pressed while playing: the analysis's count stays
/// `Some(0)`, which holds the stand-aside, and the line shows
/// [`WAITING`] with Cancel throughout (the line's words, which read the
/// viewer's state and not the pace's: the review's E19);
/// Cancel and the line brought inside the pane and Cancel pressed: the
/// job is gone within two passes, nothing decoded, no step recorded, the
/// gains as they were. Leg 1b: Fixed chosen while paused (one
/// [`MODE_STEP`]), then Auto chosen while playing, 13.5's "an Auto
/// analysis pending": the same, and after Cancel the line shows Fixed
/// selected and the stored gains are the Fixed; that step undone
/// restores the stale track and arms no rerun, no analysis starting with
/// the quiet count none. Leg 2: Analyse again while playing, 20 passes
/// as in leg 1, then play stopped with no Cancel: it decodes and ends in
/// one [`EXPOSURE_STEP`] of a track measured under the stored tune, the
/// line showing no stale note and no Analyse.
///
/// Controls, each given its leg's own check, must fail: leg 1b's undo
/// redone and undone again under `Controls::rerun_on_undo`, under which
/// it arms the rerun and an analysis starts; 3a, the passes 150 ms
/// apart, past `AT_MOST`, under which it decodes while playing; 3b,
/// `Controls::exposure_unpaced`, under which it decodes while the line
/// says it waits, so that 3b fails on the count alone; 3c, leg 1's
/// Cancel check where Cancel isn't pressed, under which it goes on. Each
/// control's analysis is cancelled before the next leg.
#[test]
fn analysis_stands_aside_while_playing() {
    let _t = timed("analysis_stands_aside_while_playing");
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu);

    // Leg 1.
    let before = Before::of(&h);
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, PLAY_GAP, Role::Button, ANALYSE);
    let seen = played(&mut h, &mut passes, PLAY_GAP);
    passes.print("leg 1, played");
    judged(&passes, &seen, "leg 1");
    if let Err(e) = cancel_ends(&mut h, &mut passes, &before, true) {
        panic!("leg 1's Cancel: {e}");
    }
    passes.print("leg 1");
    passes.under().unwrap();
    eprintln!("leg 1: {seen:?}, then cancelled within two passes");

    // Leg 1b: Fixed, then Auto pending.
    to_the_start(&mut h);
    let stale = Before::of(&h);
    let mut passes = Passes::default();
    bring_in(&mut h, &mut passes, Some(Role::RadioButton), FIXED);
    passes.click(&mut h, Role::RadioButton, FIXED);
    until(&mut h, "Fixed's step", |h| done(h) == stale.done + 1);
    assert_eq!(undo_label(&h).as_deref(), Some(MODE_STEP));
    let fixed = Before::of(&h);
    assert!(
        matches!(fixed.gains, Gains::Fixed { .. }),
        "{:?}",
        fixed.gains
    );
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, PLAY_GAP, Role::RadioButton, AUTO);
    let seen = played(&mut h, &mut passes, PLAY_GAP);
    judged(&passes, &seen, "leg 1b");
    if let Err(e) = cancel_ends(&mut h, &mut passes, &fixed, true) {
        panic!("leg 1b's Cancel: {e}");
    }
    passes.print("leg 1b");
    passes.under().unwrap();
    assert!(
        selected(&h, FIXED) && !selected(&h, AUTO),
        "Fixed shown after Cancel"
    );
    to_the_start(&mut h);
    h.state_mut().state.undo();
    until(&mut h, "the stale track again", shows_stale);
    assert_eq!(Before::of(&h), stale, "the undo restores the stale track");
    h.state_mut().state.controls.exposure_quiet = Some(Duration::ZERO);
    none_starts(&mut h, 10).unwrap();
    h.state_mut().state.redo();
    h.step();
    h.state_mut().state.controls.rerun_on_undo = true;
    h.state_mut().state.undo();
    let why = must_fail("the undo armed by rerun_on_undo", none_starts(&mut h, 10));
    eprintln!("leg 1b's control: {why}");
    h.state_mut().state.controls.rerun_on_undo = false;
    h.state_mut().state.controls.exposure_quiet = Some(Duration::from_secs(3600));
    let mut passes = Passes::default();
    cancel_and_wait(&mut h, &mut passes);
    eprintln!("leg 1b: {seen:?}, cancelled, Fixed kept, its step undone");

    // Leg 2.
    stale_again(&mut h);
    let before = Before::of(&h);
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, PLAY_GAP, Role::Button, ANALYSE);
    let seen = played(&mut h, &mut passes, PLAY_GAP);
    passes.print("leg 2");
    judged(&passes, &seen, "leg 2");
    let stopped = Instant::now();
    h.state_mut().state.toggle_play();
    let mut most = 0;
    until(&mut h, "the analysis decoding once play stopped", |h| {
        let s = &h.state().state;
        most = most.max(analysis_decoded(s).unwrap_or(0));
        most > 0 || !pending(s)
    });
    until(&mut h, "the analysis's answer", |h| {
        !pending(&h.state().state)
    });
    let took = stopped.elapsed();
    let said: Vec<String> = h
        .get_by_label(EXPOSURE)
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect();
    eprintln!(
        "leg 2: {most} frames decoded at the first count; answered in {:.3} s from play's stop; \
         the line {said:?}; the last step {:?}",
        took.as_secs_f64(),
        undo_label(&h)
    );
    assert!(most > 0, "nothing decoded once play stopped");
    assert_eq!(done(&h), before.done + 1, "{said:?}");
    assert_eq!(undo_label(&h).as_deref(), Some(EXPOSURE_STEP));
    let (gains, basis) = stored(&h);
    match &gains {
        Gains::Auto {
            basis: measured, ..
        } => assert_eq!(*measured, basis),
        other => panic!("not a track: {other:?}"),
    }
    until(&mut h, "the track current", shows_current);

    // 3a: passes past AT_MOST.
    stale_again(&mut h);
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, LAG_GAP, Role::Button, ANALYSE);
    let seen = played(&mut h, &mut passes, LAG_GAP);
    passes.print("3a");
    let why = must_fail("passes 150 ms apart", stood_aside(&seen));
    eprintln!("3a: {why}");
    cancel_and_wait(&mut h, &mut passes);

    // 3b: no pace.
    stale_again(&mut h);
    h.state_mut().state.controls.exposure_unpaced = true;
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, PLAY_GAP, Role::Button, ANALYSE);
    let seen = played(&mut h, &mut passes, PLAY_GAP);
    passes.print("3b");
    let why = must_fail("the analysis unpaced", stood_aside(&seen));
    eprintln!("3b: {why}");
    cancel_and_wait(&mut h, &mut passes);
    h.state_mut().state.controls.exposure_unpaced = false;

    // 3c: Cancel not pressed.
    stale_again(&mut h);
    let before = Before::of(&h);
    let mut passes = Passes::default();
    play_and_press(&mut h, &mut passes, PLAY_GAP, Role::Button, ANALYSE);
    let seen = played(&mut h, &mut passes, PLAY_GAP);
    judged(&passes, &seen, "3c");
    let why = must_fail(
        "Cancel not pressed",
        cancel_ends(&mut h, &mut passes, &before, false),
    );
    eprintln!("3c: {why}");
    passes.print("3c");
    passes.under().unwrap();
    cancel_and_wait(&mut h, &mut passes);
    drop(h);
    unmark_ui_thread();
}
