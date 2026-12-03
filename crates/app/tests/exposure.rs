//! The Stitch pane's Exposure line in the window, on lavapipe (M3 plan
//! 13.3 and 16; D72): a stale Auto track used until a quiet second with
//! the viewer stopped reruns its analysis
//! (`a_stale_track_is_used_until_a_quiet_second_reruns_it`), Match now
//! as one step that matches a planted gain
//! (`match_now_is_one_step_that_matches_the_planted_gain`), and a new
//! camera project starting its analysis when the app is set to
//! (`a_new_camera_project_starts_its_analysis_once_asked`).
//!
//! Each test is one window of [`WINDOW`] over `FfmpegBackend` on
//! `common::gained()`, the exposure match's twin (lens B planted at
//! `common::GAINED` over lens A), opened as a new camera project with no
//! stitch profile root, on a thread marked as the UI's. Every press goes
//! through AccessKit and every read of the line is made inside its
//! [`EXPOSURE`] region, through its words: the line's state is the
//! crate's own.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::Role;
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::SpherecutApp;
use spherecut_app::exposure::{
    ANALYSE, AUTO, EXPOSURE, EXPOSURE_STEP, FIXED, MATCH_NOW, MATCH_STEP, MODE_STEP, OFF, QUIET,
    STALE, analysis_decoded, pending,
};
use spherecut_app::fine_tune::UNDONE;
use spherecut_core::Time;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{Edit, Gains, gains_basis};
use spherecut_media::backend::{FfmpegBackend, SeekMode};
use spherecut_playback::PlayState;
use spherecut_sphere::rig::Tune;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone after a `--no-run` build (real 16.37, 16.22 and 16.53 s;
/// user 35.7 to 36.5 s, sys 1.6 to 1.7 s, on lavapipe, other work on the
/// machine beside them at a load of 2.6 to 2.9) plus 20 %, rounded up. Its
/// three tests run side by side, so the binary takes about as long as its
/// longest: the quiet second's, 15.9 to 16.2 s, of three quiet seconds,
/// two 2 s watches and four analyses; the new project's took 5.5 to 5.6 s
/// and Match now's 2.2 to 2.4 s, and the twin's write 0.73 to 0.77 s. It
/// is printed against, never enforced.
const BUDGET_S: f64 = 20.0;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget. The tests run side
/// by side, so the last line printed is the binary's time.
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

/// The window's size, in points.
const WINDOW: [f32; 2] = [960.0, 600.0];

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(30);

/// A 60 Hz display's frame, between passes.
const FRAME: Duration = Duration::from_micros(16_667);

/// How long after an edit, or after play stops, nothing may start: 0.8
/// s of the quiet second (the app map's 3.3).
const NOT_YET: Duration = Duration::from_millis(800);

/// How long a case that arms no rerun is watched: twice the quiet
/// second.
const NONE_FOR: Duration = Duration::from_secs(2);

/// How long the viewer plays in the stale test's sub-case (i), past the
/// quiet second the edit began, inside `common::gained()`'s 2 s.
const PLAYED: Duration = Duration::from_millis(1200);

/// The passes a new project is watched for after it is stitched.
const AFTER_STITCHED: usize = 30;

/// A window of [`WINDOW`] on `common::gained()` opened through the app's
/// parts, as the command line opens it, on a thread now marked as the
/// UI's. The twin is written first, on a thread of its own.
fn window(gpu: &spherecut_render::Gpu) -> (egui_wgpu::RenderState, H) {
    let file = common::gained();
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![file.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let h = common::harness(SpherecutApp::new(parts), &rs, WINDOW, 1.0);
    (rs, h)
}

/// Stitched, the Stitch tab pressed through AccessKit, and the Exposure
/// line shown.
fn forward(h: &mut H) {
    common::until_stitched(h);
    h.get_by_role_and_label(Role::Button, "Stitch")
        .click_accesskit();
    until(h, "the Exposure line", |h| {
        h.query_by_label(EXPOSURE).is_some()
    });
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

/// The Exposure line's control `label` of `role` pressed through
/// AccessKit, and its one queued event given a pass of its own.
fn press(h: &mut H, role: Role, label: &str) {
    h.get_by_label(EXPOSURE)
        .get_by_role_and_label(role, label)
        .click_accesskit();
    h.step();
}

/// The Exposure line's words: its labels' values, in order.
fn words(h: &H) -> Vec<String> {
    h.get_by_label(EXPOSURE)
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect()
}

/// Whether the Exposure line's radio button `label` is selected.
fn selected(h: &H, label: &str) -> bool {
    h.get_by_label(EXPOSURE)
        .get_by_role_and_label(Role::RadioButton, label)
        .accesskit_node()
        .toggled()
        == Some(Toggled::True)
}

/// Whether the Exposure line's button `label` is there and enabled.
fn enabled(h: &H, label: &str) -> bool {
    h.get_by_label(EXPOSURE)
        .query_by_role_and_label(Role::Button, label)
        .is_some_and(|b| !b.accesskit_node().is_disabled())
}

/// The stale check: the Exposure line shows the stale note and Analyse.
fn stale(h: &H) -> Result<(), String> {
    let line = h.get_by_label(EXPOSURE);
    if line.query_by_label(STALE).is_some()
        && line
            .query_by_role_and_label(Role::Button, ANALYSE)
            .is_some()
    {
        Ok(())
    } else {
        Err(format!("no stale note and Analyse: {:?}", words(h)))
    }
}

/// Whether the Exposure line shows neither the stale note nor Analyse.
fn current(h: &H) -> bool {
    let line = h.get_by_label(EXPOSURE);
    line.query_by_label(STALE).is_none()
        && line
            .query_by_role_and_label(Role::Button, ANALYSE)
            .is_none()
}

/// The steps the history holds below its cursor.
fn done(h: &H) -> usize {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .map_or(0, |d| d.history.cursor())
}

/// The labels of the steps below the cursor.
fn labels(h: &H) -> Vec<String> {
    let doc = h.state().state.reframe.doc.as_ref().expect("a project");
    doc.history.steps()[..doc.history.cursor()]
        .iter()
        .map(|st| st.label.clone())
        .collect()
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

/// The step a redo would make again.
fn redo_label(h: &H) -> Option<String> {
    h.state()
        .state
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.redo_label())
}

/// The stored gains and the stored tune.
fn stored(h: &H) -> (Gains, Tune) {
    let doc = h.state().state.reframe.doc.as_ref().expect("a project");
    let source = doc.camera().expect("a camera's pair");
    (source.gains.clone(), source.tune)
}

/// The basis an Auto track was measured under.
fn basis_of(gains: &Gains) -> Option<&str> {
    match gains {
        Gains::Auto { basis, .. } => Some(basis),
        Gains::Off {} | Gains::Fixed { .. } => None,
    }
}

/// One set_stitch step of the stored tune changed by `change`, labelled
/// `label`, through `AppState::edit`: the instant it was recorded.
fn retune(h: &mut H, label: &str, change: impl FnOnce(&mut Tune)) -> Instant {
    let s = &mut h.state_mut().state;
    let doc = s.reframe.doc.as_ref().expect("a project");
    let media = doc.media().expect("a media").id;
    let mut tune = doc.camera().expect("a camera's pair").tune;
    change(&mut tune);
    let edits = [Edit::SetStitch {
        media,
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    assert!(s.edit(label, &edits), "{label}: recorded");
    Instant::now()
}

/// Lens B's yaw stored 1° further: the track's basis moves.
fn yaw(h: &mut H) -> Instant {
    retune(h, "Lens B's yaw", |t| t.lenses[1].ypr_deg[0] += 1.0)
}

/// Passes for `span`, a frame apart: none may show an analysis running.
fn nothing_for(h: &mut H, span: Duration) -> Result<(), String> {
    let began = Instant::now();
    while began.elapsed() < span {
        h.step();
        let s = &h.state().state;
        if pending(s) || analysis_decoded(s).is_some() {
            return Err(format!(
                "an analysis started {:.3} s in",
                began.elapsed().as_secs_f64()
            ));
        }
        common::pace(FRAME);
    }
    Ok(())
}

/// Passes a frame apart until an analysis runs: when the pass that
/// showed it began and ended, from `from`.
fn until_started(h: &mut H, from: Instant, what: &str) -> (Duration, Duration) {
    loop {
        let began = from.elapsed();
        h.step();
        if analysis_decoded(&h.state().state).is_some() {
            return (began, from.elapsed());
        }
        assert!(from.elapsed() < WAIT, "{what}: no analysis within {WAIT:?}");
        common::pace(FRAME);
    }
}

/// An analysis waited out, then `steps` steps more than `before`, the
/// top one [`EXPOSURE_STEP`], of a track measured under the stored tune,
/// and the line showing it current: the line's words.
fn landed(h: &mut H, before: usize, steps: usize, what: &str) -> Vec<String> {
    until(h, what, |h| !pending(&h.state().state));
    until(h, "the line current", current);
    let line = words(h);
    assert_eq!(done(h), before + steps, "{what}: {line:?}");
    assert_eq!(undo_label(h).as_deref(), Some(EXPOSURE_STEP), "{what}");
    let (gains, tune) = stored(h);
    assert_eq!(
        basis_of(&gains),
        Some(gains_basis(&tune).as_str()),
        "{what}: the track's basis is the stored tune's"
    );
    line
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

/// A stale Auto track is used until a quiet second reruns its analysis
/// (M3 plan 16; the app map's 3.3), in a window on `common::gained()`
/// with the Stitch pane forward. A track stored by hand under the stored
/// tune shows Auto, its ratio and no Analyse. Lens B's yaw stored by
/// one set_stitch step: the line shows [`STALE`] and Analyse, the old
/// track still stored; 0.8 s of passes start no analysis; one starts
/// [`QUIET`] or more after the step, and lands as one [`EXPOSURE_STEP`]
/// of a track measured under the new tune, the line showing it current.
///
/// Sub-cases. (i) Play started inside the quiet second of another yaw
/// step: no analysis while it plays for 1.2 s, none for 0.8 s after it
/// stops, then one, [`QUIET`] or more after the stop. (iii) That
/// "Exposure match" step undone: stale again, no analysis over 2 s (an
/// undo arms no rerun), and the step the one a redo makes again. (ii) A
/// feather-only step: the track still current, no analysis over 2 s.
///
/// Controls, must fail: (iii) redone and undone again under
/// `Controls::rerun_on_undo`, under which the undo arms the rerun, given
/// to its "no analysis over 2 s" check; a yaw step under
/// `Controls::exposure_quiet` `Some(ZERO)`, under which the analysis
/// starts at once, given to the "nothing for 0.8 s" check; and a track
/// stored by hand under the edited tune, after a yaw step, given to the
/// stale check.
#[test]
fn a_stale_track_is_used_until_a_quiet_second_reruns_it() {
    let _t = timed("a_stale_track_is_used_until_a_quiet_second_reruns_it");
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu);
    forward(&mut h);

    // A current track by hand.
    common::hand_auto(&mut h, false);
    until(&mut h, "the hand's track", |h| selected(h, AUTO));
    let line = words(&h);
    assert!(
        line.iter().any(|w| w.starts_with("lens B / lens A:")),
        "the ratio: {line:?}"
    );
    assert!(current(&h), "no stale note, no Analyse: {line:?}");
    let track = stored(&h).0;

    // Lens B's yaw: stale, the old track used until the quiet second.
    let before = done(&h);
    let edited = yaw(&mut h);
    until(&mut h, "the stale note", |h| stale(h).is_ok());
    assert_eq!(stored(&h).0, track, "the old track still stored");
    nothing_for(&mut h, NOT_YET).unwrap();
    let (began, seen) = until_started(&mut h, edited, "the quiet rerun");
    eprintln!(
        "the rerun: seen in the pass from {:.3} s to {:.3} s after the yaw's step",
        began.as_secs_f64(),
        seen.as_secs_f64()
    );
    assert!(seen >= QUIET, "started {seen:?} after the step");
    let line = landed(&mut h, before + 1, 1, "the rerun's answer");
    eprintln!(
        "the rerun landed {:.3} s after the step: {line:?}",
        edited.elapsed().as_secs_f64()
    );

    // (i) Play inside the quiet second.
    to_the_start(&mut h);
    let before = done(&h);
    let edited = yaw(&mut h);
    until(&mut h, "stale again", |h| stale(h).is_ok());
    nothing_for(&mut h, Duration::from_millis(300)).unwrap();
    h.state_mut().state.toggle_play();
    until(&mut h, "playing", |h| h.state().state.snapshot.want_play);
    let into = edited.elapsed();
    assert!(
        into < QUIET && !pending(&h.state().state),
        "play started {into:?} after the step"
    );
    let playing = Instant::now();
    while playing.elapsed() < PLAYED {
        nothing_for(&mut h, FRAME).unwrap_or_else(|e| panic!("(i) while playing: {e}"));
        assert!(h.state().state.snapshot.want_play, "(i): stopped playing");
    }
    h.state_mut().state.toggle_play();
    let stopped = Instant::now();
    until(&mut h, "stopped", |h| !h.state().state.snapshot.want_play);
    nothing_for(&mut h, NOT_YET).unwrap_or_else(|e| panic!("(i) after the stop: {e}"));
    let (began, seen) = until_started(&mut h, stopped, "(i)'s rerun");
    eprintln!(
        "(i): play from {:.3} s after the step for {:.3} s; the rerun seen in the pass from \
         {:.3} s to {:.3} s after the stop",
        into.as_secs_f64(),
        PLAYED.as_secs_f64(),
        began.as_secs_f64(),
        seen.as_secs_f64()
    );
    assert!(seen >= QUIET, "(i): started {seen:?} after the stop");
    landed(&mut h, before + 1, 1, "(i)'s answer");

    // (iii) The "Exposure match" step undone.
    h.state_mut().state.undo();
    until(&mut h, "(iii): stale again", |h| stale(h).is_ok());
    nothing_for(&mut h, NONE_FOR).unwrap_or_else(|e| panic!("(iii): {e}"));
    assert_eq!(redo_label(&h).as_deref(), Some(EXPOSURE_STEP));
    // Its control: redone, then undone under rerun_on_undo.
    h.state_mut().state.redo();
    until(&mut h, "(iii): redone", current);
    let before = done(&h);
    h.state_mut().state.controls.rerun_on_undo = true;
    h.state_mut().state.undo();
    let why = must_fail("(iii) under rerun_on_undo", nothing_for(&mut h, NONE_FOR));
    eprintln!("(iii)'s control: {why}");
    landed(&mut h, before - 1, 1, "(iii)'s control's answer");
    h.state_mut().state.controls.rerun_on_undo = false;

    // (ii) A feather-only step.
    let before = done(&h);
    retune(&mut h, "The seam's width", |t| t.feather_deg -= 1.0);
    until(&mut h, "(ii): the feather stored", |h| {
        done(h) == before + 1
    });
    assert!(current(&h), "(ii): not stale: {:?}", words(&h));
    nothing_for(&mut h, NONE_FOR).unwrap_or_else(|e| panic!("(ii): {e}"));

    // Control: the quiet second none long.
    h.state_mut().state.controls.exposure_quiet = Some(Duration::ZERO);
    let before = done(&h);
    yaw(&mut h);
    let why = must_fail("the quiet count none long", nothing_for(&mut h, NOT_YET));
    eprintln!("exposure_quiet Some(ZERO): {why}");
    landed(&mut h, before + 1, 1, "the control's answer");

    // Control: a track measured under the edited tune.
    h.state_mut().state.controls.exposure_quiet = Some(Duration::from_secs(3600));
    yaw(&mut h);
    until(&mut h, "stale before the control", |h| stale(h).is_ok());
    common::hand_auto(&mut h, false);
    h.step();
    let why = must_fail("a track under the edited tune", stale(&h));
    eprintln!("the stale check's control: {why}");

    drop(h);
    unmark_ui_thread();
}

/// The stored Fixed gains' ratio, lens A's over lens B's, within 1 % of
/// [`common::GAINED`] in every channel: |ln ratio − ln GAINED| ≤ ln 1.01.
/// `gain::frame_log_ratio` reads L = ln(block 1 / block 0), and Match
/// now stores e^(+L/2) for lens A and e^(−L/2) for lens B, so the ratio
/// is e^L, lens B's planted gain.
fn matches_gained(gains: &Gains) -> Result<[f64; 3], String> {
    let Gains::Fixed { rgb } = gains else {
        return Err(format!("not Fixed: {gains:?}"));
    };
    let ratio = [0, 1, 2].map(|c| rgb[0][c] / rgb[1][c]);
    let off = [0, 1, 2].map(|c| (ratio[c].ln() - common::GAINED[c].ln()).abs());
    if off.iter().all(|o| *o <= 1.01_f64.ln()) {
        Ok(ratio)
    } else {
        Err(format!(
            "the ratio {ratio:?}, not within 1 % of {:?}",
            common::GAINED
        ))
    }
}

/// One step since `before`, a [`MATCH_STEP`].
fn one_step(h: &H, before: usize) -> Result<(), String> {
    match (done(h), undo_label(h)) {
        (n, Some(label)) if n == before + 1 && label == MATCH_STEP => Ok(()),
        (n, label) => Err(format!("{n} steps from {before}, the last {label:?}")),
    }
}

/// Whether the line shows `said`, unmarked.
fn plain(h: &H, said: &str) -> Result<(), String> {
    let line = words(h);
    if line.iter().any(|w| w == said) {
        Ok(())
    } else {
        Err(format!("{said:?} plain not in {line:?}"))
    }
}

/// Match now is one step that matches the planted gain (M3 plan 13.3;
/// the app map's 3.5), in a window on `common::gained()` with the Stitch
/// pane forward and the viewer paused: the gains Off, Fixed chosen
/// records one [`MODE_STEP`] of ones; [`MATCH_NOW`] pressed records one
/// [`MATCH_STEP`], read one pass after its answer, whose Fixed gains'
/// ratio is within 1 % of `common::GAINED` in each channel; undone, the
/// gains are the ones again and the line's answer is marked
/// [`UNDONE`]; redone, the gains are Match now's and the line plain.
///
/// Controls, must fail: the 1 % check given the gains before the press;
/// the one-step check counted from a step earlier, which counts Fixed's
/// step too; the plain-line check while the step is undone.
#[test]
fn match_now_is_one_step_that_matches_the_planted_gain() {
    let _t = timed("match_now_is_one_step_that_matches_the_planted_gain");
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu);
    forward(&mut h);
    assert!(matches!(stored(&h).0, Gains::Off {}), "Off as it opens");
    assert!(selected(&h, OFF), "Off shown: {:?}", words(&h));
    assert!(!h.state().state.snapshot.want_play, "paused");

    // Fixed: one step of ones.
    let off = done(&h);
    press(&mut h, Role::RadioButton, FIXED);
    until(&mut h, "Fixed's step", |h| done(h) == off + 1);
    assert_eq!(undo_label(&h).as_deref(), Some(MODE_STEP));
    let ones = stored(&h).0;
    assert_eq!(ones, Gains::Fixed { rgb: [[1.0; 3]; 2] });
    let before = done(&h);
    let why = must_fail("the gains before the press", matches_gained(&ones));
    eprintln!("the 1 % check before the press: {why}");

    // Match now.
    until(&mut h, "Match now enabled", |h| enabled(h, MATCH_NOW));
    press(&mut h, Role::Button, MATCH_NOW);
    until(&mut h, "Match now's answer", |h| !pending(&h.state().state));
    h.step();
    one_step(&h, before).unwrap();
    let why = must_fail("counted from Fixed's step", one_step(&h, before - 1));
    eprintln!("the step count from a step earlier: {why}");
    let matched = stored(&h).0;
    let ratio = matches_gained(&matched).unwrap();
    let line = words(&h);
    eprintln!("Match now: lens A over lens B {ratio:?}; the line {line:?}");
    let said = line
        .iter()
        .find(|w| w.starts_with("Matched at"))
        .cloned()
        .unwrap_or_else(|| panic!("no answer's line: {line:?}"));

    // Undone: the ones, the line marked; redone: plain again.
    h.state_mut().state.undo();
    until(&mut h, "the ones again", |h| stored(h).0 == ones);
    let undone = format!("{said} {UNDONE}");
    until(&mut h, "the line marked undone", |h| {
        words(h).contains(&undone)
    });
    let why = must_fail("the plain line while undone", plain(&h, &said));
    eprintln!("the plain line while undone: {why}");
    h.state_mut().state.redo();
    until(&mut h, "Match now's gains again", |h| {
        stored(h).0 == matched
    });
    until(&mut h, "the line plain", |h| plain(h, &said).is_ok());
    assert_eq!(undo_label(&h).as_deref(), Some(MATCH_STEP));

    drop(h);
    unmark_ui_thread();
}

/// A project of `file` opened with no analysis: from now until it is
/// stitched and [`AFTER_STITCHED`] passes more, no pass shows an
/// analysis running or a step recorded.
fn opened_quietly(h: &mut H, file: &Path) -> Result<(), String> {
    let began = Instant::now();
    let mut seen = None;
    let look = |h: &H, seen: &mut Option<String>| {
        let s = &h.state().state;
        if seen.is_some() {
            return;
        }
        if let Some(n) = analysis_decoded(s) {
            *seen = Some(format!(
                "an analysis running {:.3} s after the open, {n} frames decoded",
                began.elapsed().as_secs_f64()
            ));
        } else if done(h) > 0 {
            *seen = Some(format!("the steps {:?}", labels(h)));
        }
    };
    loop {
        h.step();
        look(h, &mut seen);
        let s = &h.state().state;
        let ours = s
            .reframe
            .doc
            .as_ref()
            .and_then(|d| d.media())
            .is_some_and(|m| m.path == file);
        if ours && s.stitched() && !s.reframe.pending() {
            break;
        }
        assert!(began.elapsed() < WAIT, "not stitched within {WAIT:?}");
        common::pace(FRAME);
    }
    for _ in 0..AFTER_STITCHED {
        h.step();
        look(h, &mut seen);
        common::pace(FRAME);
    }
    seen.map_or(Ok(()), Err)
}

/// A new camera project starts its analysis once the app is set to (M3
/// plan 16's default; `AppState::exposure_on_open`, which `run` sets
/// outside `--smoke`), in one window with no stitch profile root.
/// Unset, as every test's app is, `common::gained()` opened starts no
/// analysis and records no step until it is stitched and 30 passes
/// more. Set, the file opened again (`AppState::open`, "Save changes?"
/// answered no if asked): one analysis starts and ends in one
/// [`EXPOSURE_STEP`], the steps [`EXPOSURE_STEP`] alone, there being no
/// root and so no default's step below it. "It ends in one step after
/// the profile default's" is held by tests/smoke.rs's camera test, the
/// one test with a root and a default.
///
/// Control: the "none started" check given the second open, must fail.
#[test]
fn a_new_camera_project_starts_its_analysis_once_asked() {
    let _t = timed("a_new_camera_project_starts_its_analysis_once_asked");
    let gpu = common::gpu();
    let file = common::gained();
    let (_rs, mut h) = window(&gpu);
    assert!(!h.state().state.exposure_on_open, "unset in every test");
    assert!(h.state().state.profile_root.is_none(), "no profile root");
    opened_quietly(&mut h, file).unwrap_or_else(|e| panic!("unset: {e}"));

    // Set: the file opened again.
    h.state_mut().state.exposure_on_open = true;
    let s = &mut h.state_mut().state;
    s.open(file.to_path_buf());
    if s.reframe.confirm.is_some() {
        s.answer_confirm(false);
    }
    let why = must_fail("the second open", opened_quietly(&mut h, file));
    eprintln!("the second open: {why}");
    until(&mut h, "the analysis's answer", |h| {
        !pending(&h.state().state)
    });
    assert_eq!(labels(&h), [EXPOSURE_STEP]);
    forward(&mut h);
    eprintln!("the second open's line: {:?}", words(&h));

    drop(h);
    unmark_ui_thread();
}
