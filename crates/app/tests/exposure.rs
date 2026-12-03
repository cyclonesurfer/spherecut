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
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::Role;
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::tools::Spherecut;
use spherecut_agent::{Roots, ToolError};
use spherecut_app::SpherecutApp;
use spherecut_app::exposure::{
    ANALYSE, AUTO, EXPOSURE, EXPOSURE_STEP, FIXED, MATCH_NOW, MATCH_STEP, MODE_STEP, OFF, QUIET,
    STALE, analysis_decoded, pending,
};
use spherecut_app::fine_tune::UNDONE;
use spherecut_app::notices::NoticeKind;
use spherecut_app::viewer::DrawKey;
use spherecut_core::Time;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::folder::ProjectFolder;
use spherecut_core::project::{
    Analysed, AudioChoice, Codec, DualFisheye, Edit, EncoderChoice, ExportSettings, Gains, Media,
    Orientation, Output, Project, Quality, Sampling, Source, gains_basis,
};
use spherecut_core::time::FrameRate;
use spherecut_core::video::VideoPlanes;
use spherecut_export::Decoder;
use spherecut_export::analysis::{
    self, AnalysisError, AnalysisFault, Frames, Progress, Request, StripsOn,
};
use spherecut_media::backend::{FfmpegBackend, SeekMode};
use spherecut_playback::PlayState;
use spherecut_render::seam::{self, StripSpec, gain};
use spherecut_sphere::rig::{Rig, Tune};
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone at 9b82b0a after a `--no-run` build (real 30.37, 30.06
/// and 31.07 s; user 94.1 to 95.7 s, sys 6.3 to 6.9 s, on lavapipe,
/// nothing else on the machine) plus 20 %, rounded up. Its three tests
/// run side by side, so the binary takes about as long as its longest.
/// At 9b82b0a that was the new project's, 29.7 to 30.7 s, of which Pat's
/// path, its steps (3.1) to (3.8), took 24.4 to 25.3 s, (3.6)'s exports
/// 18.3 to 19.0 s of that; beside it the quiet second's took 18.6 to
/// 19.4 s, of three quiet seconds, two 2 s watches and four analyses
/// (15.9 to 16.2 s before Pat's path ran beside it), Match now's 2.2 to
/// 2.4 s, and the twin's write 0.65 to 0.80 s. M3.15's fix round (the
/// review's E3 and E24) made both longer tests longer. The quiet
/// second's is now four quiet seconds, three 2 s watches, two
/// reopenings and five analyses, with sub-case (iv) and its control.
/// (3.6) now also measures gains Off's export frame by frame, as its
/// control, in 3.8 to 5.4 s. Three runs of the binary alone at f4773f0
/// took real 38.36, 40.76 and 39.14 s, the quiet second's test 25.0 to
/// 26.0 s and the new project's 37.9 to 40.3 s (three earlier runs
/// alone there, real 41.4 to 42.9 s): past this budget until it is
/// re-derived. It is printed against, never enforced.
const BUDGET_S: f64 = 37.3;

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

/// The label of [`yaw`]'s step.
const YAW_STEP: &str = "Lens B's yaw";

/// Lens B's yaw stored 1° further: the track's basis moves.
fn yaw(h: &mut H) -> Instant {
    retune(h, YAW_STEP, |t| t.lenses[1].ypr_deg[0] += 1.0)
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
/// (iv) A yaw step on top, the project saved, closed and opened again
/// through File ▸ Open's path (the review's E3; D72): its history back
/// with the yaw on top and the track stale, no analysis over 2 s with
/// the quiet second [`QUIET`] long, and the project as it was opened.
///
/// Controls, must fail: (iii) redone and undone again under
/// `Controls::rerun_on_undo`, under which the undo arms the rerun, given
/// to its "no analysis over 2 s" check; a yaw step under
/// `Controls::exposure_quiet` `Some(ZERO)`, under which the analysis
/// starts at once, given to the "nothing for 0.8 s" check; a track
/// stored by hand under the edited tune, after a yaw step, given to the
/// stale check; and (iv) opened again under `Controls::rerun_on_load`,
/// under which the load leaves the quiet count as `Reframe::let_go` left
/// it, given to its "no analysis over 2 s" check.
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

    // (iv) Saved with a yaw on top that left the track stale, closed and
    // opened again: the history comes back, and nothing starts.
    yaw(&mut h);
    until(&mut h, "(iv): stale", |h| stale(h).is_ok());
    let folder = common::tmp().join("exposure-reopen");
    elsewhere(|| {
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(&folder).unwrap();
    });
    let p = folder.join("reopen.spherecut");
    h.state_mut().state.save_to(p.clone(), false);
    until(&mut h, "(iv): saved, clean", |h| {
        let s = &h.state().state;
        !s.reframe.saving()
            && s.reframe
                .doc
                .as_ref()
                .is_some_and(|d| !d.dirty() && d.path.as_deref() == Some(p.as_path()))
    });
    let steps = done(&h);
    reopened(&mut h, &p, steps);
    nothing_for(&mut h, NONE_FOR).unwrap_or_else(|e| panic!("(iv): {e}"));
    check("(iv) as it was opened", as_opened(&h, steps));
    // Its control: opened again under rerun_on_load.
    h.state_mut().state.controls.rerun_on_load = true;
    reopened(&mut h, &p, steps);
    let why = must_fail("(iv) under rerun_on_load", nothing_for(&mut h, NONE_FOR));
    eprintln!("(iv)'s control: {why}");
    landed(&mut h, steps, 1, "(iv)'s control's answer");

    drop(h);
    unmark_ui_thread();
}

/// The project at `p` closed and opened again through File ▸ Open's
/// path, with the quiet count back at [`QUIET`], until it is stitched
/// and its Exposure line shows the stale note, its history of `steps`
/// steps kept, the yaw on top.
fn reopened(h: &mut H, p: &Path, steps: usize) {
    h.state_mut().state.close_project();
    until(h, "closed", |h| {
        let s = &h.state().state;
        s.reframe.doc.is_none() && !s.reframe.saving()
    });
    h.state_mut().state.controls.exposure_quiet = None;
    h.state_mut().state.open(p.to_path_buf());
    until(h, "opened again", |h| {
        let s = &h.state().state;
        !s.reframe.loading() && s.reframe.doc.is_some()
    });
    assert_eq!(done(h), steps, "the history kept");
    assert_eq!(undo_label(h).as_deref(), Some(YAW_STEP), "the yaw on top");
    common::until_stitched(h);
    until(h, "the stale note again", |h| stale(h).is_ok());
}

/// Whether the project is as it was opened: `steps` steps, the yaw on
/// top, unchanged since the load.
fn as_opened(h: &H, steps: usize) -> Result<(), String> {
    let doc = h.state().state.reframe.doc.as_ref().expect("a project");
    if done(h) != steps || undo_label(h).as_deref() != Some(YAW_STEP) {
        return Err(format!(
            "{} steps, {steps} opened; on top {:?}",
            done(h),
            undo_label(h)
        ));
    }
    if doc.dirty() {
        return Err(format!("changed since the load: {:?}", undo_label(h)));
    }
    Ok(())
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

// Pat's path in the window, end to end (M3 plan 22.1's done-when, "no
// colour step at the seam, in preview and export"; section 16): the
// steps after the new project's analysis lands, in
// `a_new_camera_project_starts_its_analysis_once_asked`.

/// ln 1.01: an analysed track of `common::gained()` keeps every sample
/// within this of ln [`common::GAINED`], by channel.
const WITHIN: f64 = 0.009950330853168092;

/// The frames the window's export spans from the clip's start, (3.6):
/// 8 of the twin's 60, at 3840 × 1920.
const SPAN_FRAMES: i64 = 8;

/// `f` run off the window's thread, as another program would: waits on
/// the marked thread panic (tests/agents.rs's own).
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// A check's outcome, said in its own words: `what` holds, or the test
/// fails saying `what` and why.
fn check(what: &str, outcome: Result<(), String>) {
    match outcome {
        Ok(()) => eprintln!("{what}: holds"),
        Err(why) => panic!("{what}: {why}"),
    }
}

/// Gains in a few words: a track by its samples' count and ends.
fn brief(gains: &Gains) -> String {
    match gains {
        Gains::Auto {
            rate_hz, log_ratio, ..
        } => format!(
            "Auto of {} samples at {rate_hz:.4} Hz, {:?} to {:?}",
            log_ratio.len(),
            log_ratio.first(),
            log_ratio.last()
        ),
        other => format!("{other:?}"),
    }
}

/// (3.1): the player stopped.
fn paused(h: &H) -> Result<(), String> {
    if h.state().state.snapshot.want_play {
        Err("the player plays".into())
    } else {
        Ok(())
    }
}

/// (3.2): `gains` an analysed track of `common::gained()` under `tune`:
/// Auto, every sample within [`WITHIN`] of ln [`common::GAINED`] in every
/// channel (L = ln(block 1 / block 0), lens B planted on block 1), its
/// basis `tune`'s, read from the master every 7th frame at
/// `gain::sample_rate_hz` of 29.97 and 7, by `gain::ESTIMATOR`.
fn analysed_track(gains: &Gains, tune: &Tune) -> Result<(), String> {
    let Gains::Auto {
        rate_hz,
        log_ratio,
        basis,
        input,
        estimator,
    } = gains
    else {
        return Err(format!("not Auto: {}", brief(gains)));
    };
    let want = common::GAINED.map(f64::ln);
    let mut why = Vec::new();
    if log_ratio.is_empty() {
        why.push("no samples".to_owned());
    }
    for (k, s) in log_ratio.iter().enumerate() {
        let off = [0, 1, 2].map(|c| (f64::from(s[c]) - want[c]).abs());
        if off.iter().any(|o| *o > WITHIN) {
            why.push(format!(
                "sample {k}, {s:?}, off ln GAINED by {off:.4?}, past ln 1.01"
            ));
        }
    }
    if *basis != gains_basis(tune) {
        why.push(format!("basis {basis}, not the stored tune's"));
    }
    if input.file != Analysed::Master {
        why.push(format!("read {:?}", input.file));
    }
    if input.frames != (Sampling::Every { n: 7 }) {
        why.push(format!("sampled {:?}", input.frames));
    }
    let rate = gain::sample_rate_hz(FrameRate::FPS_29_97, 7);
    if (rate_hz - rate).abs() > 1e-9 {
        why.push(format!("at {rate_hz} Hz, not {rate}"));
    }
    if *estimator != gain::ESTIMATOR {
        why.push(format!("estimator {estimator}"));
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("; "))
    }
}

/// `gains`' track negated: the match turned the wrong way.
fn negated(gains: &Gains) -> Gains {
    let mut g = gains.clone();
    if let Gains::Auto { log_ratio, .. } = &mut g {
        for s in log_ratio.iter_mut() {
            *s = s.map(|l| -l);
        }
    }
    g
}

/// (3.3): the gains back as loaded, `Gains::Off {}`, and the line's
/// answer `said` marked [`UNDONE`].
fn back_as_loaded(h: &H, said: &str) -> Result<(), String> {
    let gains = stored(h).0;
    if gains != (Gains::Off {}) {
        return Err(format!("the gains are {}", brief(&gains)));
    }
    let undone = format!("{said} {UNDONE}");
    let line = words(h);
    if line.contains(&undone) {
        Ok(())
    } else {
        Err(format!("{undone:?} not in {line:?}"))
    }
}

/// Whether `gains` are `want`, the track as it was.
fn same_track(gains: &Gains, want: &Gains) -> Result<(), String> {
    if gains == want {
        Ok(())
    } else {
        Err(format!("{}, not {}", brief(gains), brief(want)))
    }
}

/// (3.5): the viewer's last key once it has drawn under the doc's rig
/// revision.
fn drawn(h: &mut H, rs: &egui_wgpu::RenderState, what: &str) -> DrawKey {
    let mut key = None;
    until(h, what, |h| {
        let rev = h
            .state()
            .state
            .reframe
            .doc
            .as_ref()
            .map_or(0, |d| d.rig_rev());
        key = common::last_drawn(rs).filter(|k| k.rig_rev == rev);
        key.is_some()
    });
    key.expect("drawn")
}

/// (3.5): whether `after` was drawn under a rig revision past `before`'s.
fn past(after: &DrawKey, before: &DrawKey) -> Result<(), String> {
    if after.rig_rev > before.rig_rev {
        Ok(())
    } else {
        Err(format!(
            "drawn under rig revision {}, not past {}",
            after.rig_rev, before.rig_rev
        ))
    }
}

/// The worst channel's |step|, NaN for none measured.
fn worst(step: [f64; 3]) -> f64 {
    step.iter().map(|s| s.abs()).fold(f64::NAN, f64::max)
}

/// (3.8): the file's bytes, read off the marked thread, as
/// `tests/agents.rs`'s `bytes` reads them.
#[expect(
    clippy::disallowed_methods,
    reason = "the test's read of a file, on a thread of its own"
)]
fn bytes_of(path: &Path) -> Vec<u8> {
    elsewhere(|| std::fs::read(path).unwrap())
}

/// (3.4): the step across the seam at the stitch's rays, at frame 7k + 3
/// for each k from 0 to the samples less 2 of `source`'s track (`media`
/// the twin's), through `analysis::walk` on the master with CPU strips at
/// `StripSpec::TIER2`, by `gain::seam_step`: each frame's clip time and
/// the worst channel's step with gains off ("before") and with the
/// track's `Gains::at` at that time ("after"), in 8-bit LSB. Off the
/// marked thread.
fn at_the_rays(media: &Media, source: &DualFisheye) -> Vec<(Time, f64, f64)> {
    let Gains::Auto { log_ratio, .. } = &source.gains else {
        panic!("(3.4): no track: {}", brief(&source.gains));
    };
    let targets: Vec<u64> = (0..log_ratio.len().saturating_sub(1) as u64)
        .map(|k| k * 7 + 3)
        .collect();
    let request = Request {
        path: &media.path,
        fingerprint: media.fingerprint.clone(),
        source,
        frames: Frames::FourHz,
        prefer_lrv: false,
        strips_on: StripsOn::Cpu,
        decoder: Decoder::Auto,
        decode_checks: None,
        pace: None,
        cancel: Arc::new(AtomicBool::new(false)),
        progress: Arc::new(Progress::default()),
        at: None,
        fault: AnalysisFault::default(),
    };
    let mut rig: Option<Rig> = None;
    let mut out = Vec::with_capacity(targets.len());
    analysis::walk(&request, &targets, &mut |_, [a, b]| {
        if rig.is_none() {
            let built = source.rig([a.size().0, b.size().0]);
            rig = Some(built.map_err(|e| AnalysisError::Refused(e.to_string()))?);
        }
        let Some(rig) = rig.as_ref() else {
            return Err(AnalysisError::Refused("no rig".into()));
        };
        let strips = seam::strips(rig, [a, b], &StripSpec::TIER2)
            .map_err(|e| AnalysisError::Strips(e.to_string()))?;
        let step = gain::seam_step(&strips, [[1.0; 3]; 2], source.gains.at(a.time));
        out.push((a.time, worst(step.before), worst(step.after)));
        Ok(())
    })
    .unwrap();
    assert_eq!(out.len(), targets.len(), "(3.4): a frame's pair never came");
    out
}

/// (3.4): every step of `steps` measured and under rung 1's 1 LSB.
fn under_one_lsb(steps: &[(Time, f64)]) -> Result<(), String> {
    if steps.is_empty() {
        return Err("no step measured".into());
    }
    let over: Vec<String> = steps
        .iter()
        .filter(|(_, s)| s.is_nan() || *s >= 1.0)
        .map(|(t, s)| format!("{s:.3} LSB at {:.3} s", t.to_secs_f64()))
        .collect();
    if over.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} of {} at 1 LSB or more: {over:?}",
            over.len(),
            steps.len()
        ))
    }
}

/// (3.6): the open project's sequence set to export 360 at 3840 × 1920,
/// the smallest equirect the export takes, in libx264 at High quality
/// through the software encoder, without audio, as tests/stitch.rs's
/// `set_cell` sets a rung 4 cell: two undo steps through `AppState::edit`.
fn set_cell(h: &mut H) {
    common::set_output(
        h,
        Output::Equirect {
            width: 3840,
            orientation: Orientation::IDENTITY,
        },
    );
    let s = &mut h.state_mut().state;
    let sequence = s.reframe.doc.as_ref().unwrap().project.the_sequence().id;
    let export = ExportSettings {
        codec: Codec::H264,
        quality: Quality::High,
        encoder: EncoderChoice::Software,
        audio: AudioChoice::None,
        motion_blur: false,
    };
    assert!(s.edit("Export", &[Edit::SetExport { sequence, export }]));
    h.step();
}

/// (3.6): whether the export to `out` finished and was checked, as
/// tests/stitch.rs's `exported` reads one: its report's checks the
/// probe's, the frames' and the colour's, its file there, and the done
/// notice listing its checks and its warnings.
fn exported(h: &H, out: &Path) -> Result<(), String> {
    let s = &h.state().state;
    if s.export.running() {
        return Err("the export runs".into());
    }
    let r = match &s.export.last {
        Some(Ok(r)) => r,
        other => return Err(format!("not finished: {other:?}")),
    };
    let names: Vec<&str> = r.checks.iter().map(|c| c.name).collect();
    if !["probe", "frames", "color"]
        .iter()
        .all(|n| names.contains(n))
    {
        return Err(format!("checked {names:?}"));
    }
    if r.output != out || !out.exists() {
        return Err(format!("{} isn't there", out.display()));
    }
    let said = s
        .notices
        .get(&NoticeKind::Export)
        .map(|n| n.copy_text())
        .ok_or("no export notice")?;
    let checked = format!("Checked: {}", names.join(", "));
    if !said.contains(&checked) || !r.warnings.iter().all(|w| said.contains(&w.message)) {
        return Err(format!("the done notice is {said:?}"));
    }
    Ok(())
}

/// (3.6): whether the window's export is nearer the library's with the
/// track (`near`, its worst frame's luma PSNR and SSIM against that) than
/// the library's with gains Off (`far`): a higher worst-frame PSNR.
fn nearer(near: (f64, f64), far: (f64, f64)) -> Result<(), String> {
    if near.0 > far.0 {
        Ok(())
    } else {
        Err(format!(
            "worst frame {:.2} dB against the one export, not above {:.2} dB against the other",
            near.0, far.0
        ))
    }
}

/// (3.7): whether `gains` are still `old`, the track before the step.
fn still_old(gains: &Gains, old: &Gains) -> Result<(), String> {
    same_track(gains, old)
}

/// (3.7): whether `gains` are fresh under the stored source: the stored
/// source with `gains` in place of its own isn't stale
/// (`analysis::track_is_stale`, whose basis is the stored tune's).
fn fresh(h: &H, gains: &Gains) -> Result<(), String> {
    let doc = h.state().state.reframe.doc.as_ref().expect("a project");
    let mut source = doc.camera().expect("a camera's pair").clone();
    source.gains = gains.clone();
    if analysis::track_is_stale(&source) {
        Err(format!(
            "stale: its basis {:?} isn't the stored tune's {}",
            basis_of(gains),
            gains_basis(&source.tune)
        ))
    } else {
        Ok(())
    }
}

/// (3.8): one call of an agent's on the server `tools`, as
/// crates/agent/tests/render.rs makes one, off the marked thread.
fn agent_call(tools: &Spherecut, tool: &str, args: Value) -> Result<Value, ToolError> {
    elsewhere(|| {
        let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
        tools.call(tool, args, &cx).map(|o| o.result)
    })
}

/// (3.8): job `id` polled until it has ended (done, failed or
/// cancelled), a few milliseconds between polls: its last answer.
fn job_ended(tools: &Spherecut, id: &Value) -> Value {
    let began = Instant::now();
    loop {
        let j = agent_call(tools, "job", json!({ "job": id }))
            .unwrap_or_else(|e| panic!("(3.8): job {id}: {e:?}"));
        if ["done", "failed", "cancelled"].contains(&j["state"].as_str().unwrap_or_default()) {
            return j;
        }
        assert!(began.elapsed() < WAIT, "(3.8): job {id} not ended: {j}");
        common::pace(Duration::from_millis(20));
    }
}

/// (3.8): whether `e` is the window's lock refusing an agent's edit.
fn locked(e: &ToolError) -> Result<(), String> {
    if e.code == codes::PROJECT_LOCKED && e.message.contains("Spherecut's window") {
        Ok(())
    } else {
        Err(format!("refused {}: {}", e.code, e.message))
    }
}

/// (3.8): whether `agent`'s track agrees with `window`'s, sample by
/// sample within 0.002 in every channel (unit (a)'s agreement test's
/// bound for two GPU analyses), at the same rate, of the same length and
/// under the same basis.
fn agree(agent: &Gains, window: &Gains) -> Result<(), String> {
    let (
        Gains::Auto {
            rate_hz: ra,
            log_ratio: la,
            basis: ba,
            ..
        },
        Gains::Auto {
            rate_hz: rw,
            log_ratio: lw,
            basis: bw,
            ..
        },
    ) = (agent, window)
    else {
        return Err(format!("{} against {}", brief(agent), brief(window)));
    };
    if ra != rw || la.len() != lw.len() || ba != bw {
        return Err(format!(
            "{} samples at {ra} Hz under {ba} against {} at {rw} Hz under {bw}",
            la.len(),
            lw.len()
        ));
    }
    let mut largest = 0.0f64;
    for (a, w) in la.iter().zip(lw) {
        for c in 0..3 {
            largest = largest.max((f64::from(a[c]) - f64::from(w[c])).abs());
        }
    }
    if largest <= 0.002 {
        Ok(())
    } else {
        Err(format!("a sample {largest:.4} apart, past 0.002"))
    }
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
/// Then Pat's path, end to end, in the same window (M3 plan 22.1's
/// done-when, "no colour step at the seam, in preview and export"; 16):
/// (3.1) the player paused from the second open to the step; (3.2) the
/// track Auto, every sample within ln 1.01 of ln `common::GAINED`, its
/// basis the stored tune's, read from the master every 7th frame at
/// `gain::sample_rate_hz` of 29.97 and 7; (3.3) one Undo puts the gains
/// back as loaded, Off, the line's answer marked [`UNDONE`], and one
/// Redo brings the track back; (3.4) the step across the seam at the
/// stitch's rays, the quantity the viewer and the export both apply, on
/// CPU strips at the frames halfway between samples, under rung 1's 1
/// LSB at every one with the track; (3.5) the viewer drew under a rig
/// revision past the one it drew with the step undone; (3.6) an export
/// from the window, 360 at 3840 × 1920 over the clip's first
/// [`SPAN_FRAMES`] frames, nearer the library's export of its project
/// than the library's of that project with gains Off; (3.7) lens B's yaw
/// stored: stale, the old track still stored, then an analysis [`QUIET`]
/// or more after the step lands as one more step, fresh, within ln 1.01
/// again; (3.8) Off chosen, the project saved to a folder of its own, an
/// agent's Auto edit of it refused while the window holds it, and done
/// as a job once the window has closed it: the file's last steps "Set
/// stitch" (its gains Off) and "Exposure match", whose track is within
/// 0.002 of (3.7)'s.
///
/// Controls, must fail: the "none started" check given the second open;
/// (3.1) the paused check while playing; (3.2) the track check given the
/// track negated; (3.3) "back as loaded" before the Undo; (3.4) "under 1
/// LSB" with gains off; (3.5) "past" given the viewer's key once passes
/// with no step made have settled it, against the key drawn with the
/// step redone, which a rig revision that moved by itself would pass;
/// (3.6) "nearer" given the library's gains-Off export in the window's
/// export's place, measured and judged as the window's is; (3.7) "still the
/// old track" given the rerun's, and "fresh" given (3.2)'s track; (3.8)
/// "agrees" given the agent's track negated, and given the "Set stitch"
/// revision's gains. The edit refused while the window holds the file
/// is a check whose control is the same edit accepted once it is closed.
#[test]
fn a_new_camera_project_starts_its_analysis_once_asked() {
    let _t = timed("a_new_camera_project_starts_its_analysis_once_asked");
    let gpu = common::gpu();
    let file = common::gained();
    let (rs, mut h) = window(&gpu);
    assert!(!h.state().state.exposure_on_open, "unset in every test");
    assert!(h.state().state.profile_root.is_none(), "no profile root");
    opened_quietly(&mut h, file).unwrap_or_else(|e| panic!("unset: {e}"));

    // Set: the file opened again.
    let paused_at_open = paused(&h);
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

    // Pat's path, end to end, in the same window.
    let path = Instant::now();

    // (3.1) The player paused from the second open to the step.
    let step = Instant::now();
    check("(3.1) paused at the second open", paused_at_open);
    check("(3.1) paused at the step", paused(&h));
    h.state_mut().state.toggle_play();
    until(&mut h, "(3.1)'s control playing", |h| {
        h.state().state.snapshot.want_play
    });
    let why = must_fail("(3.1) the paused check while playing", paused(&h));
    eprintln!("(3.1)'s control: {why}");
    h.state_mut().state.toggle_play();
    until(&mut h, "(3.1)'s control stopped", |h| {
        !h.state().state.snapshot.want_play
    });
    eprintln!("(3.1): {:.3} s", step.elapsed().as_secs_f64());

    // (3.2) The track.
    let step = Instant::now();
    let (track, tune) = stored(&h);
    let why = must_fail(
        "(3.2) the track negated",
        analysed_track(&negated(&track), &tune),
    );
    eprintln!("(3.2)'s control: {why}");
    check("(3.2) the analysed track", analysed_track(&track, &tune));
    eprintln!(
        "(3.2): {}; {:.3} s",
        brief(&track),
        step.elapsed().as_secs_f64()
    );

    // (3.3) One undo step; and (3.5)'s keys, drawn with the step undone
    // and redone.
    let step = Instant::now();
    let line = words(&h);
    let said = line
        .iter()
        .find(|w| w.starts_with("Analysed"))
        .cloned()
        .unwrap_or_else(|| panic!("(3.3): no answer's line: {line:?}"));
    assert_eq!(
        labels(&h).last().map(String::as_str),
        Some(EXPOSURE_STEP),
        "(3.3): the last step"
    );
    let why = must_fail(
        "(3.3) back as loaded, before the Undo",
        back_as_loaded(&h, &said),
    );
    eprintln!("(3.3)'s control: {why}");
    h.state_mut().state.undo();
    until(&mut h, "(3.3) the Undo's pass", |h| {
        back_as_loaded(h, &said).is_ok()
    });
    check("(3.3) back as loaded", back_as_loaded(&h, &said));
    let undone = drawn(&mut h, &rs, "(3.5) drawn with the step undone");
    h.state_mut().state.redo();
    until(&mut h, "(3.3) the Redo's pass", |h| stored(h).0 == track);
    check(
        "(3.3) the Redo brings the track back",
        same_track(&stored(&h).0, &track),
    );
    let redone = drawn(&mut h, &rs, "(3.5) drawn with the step redone");
    // (3.5)'s control's key: the viewer's once passes with no step made
    // have settled it.
    common::until_shown(&mut h, &rs);
    let idle = common::last_drawn(&rs).expect("(3.5): a key drawn");
    eprintln!("(3.3): {:.3} s", step.elapsed().as_secs_f64());

    // (3.4) The step at the seam gone at the stitch's rays.
    let step = Instant::now();
    let (media, source) = {
        let doc = h.state().state.reframe.doc.as_ref().expect("a project");
        (
            doc.media().expect("a media").clone(),
            doc.camera().expect("a camera's pair").clone(),
        )
    };
    let rays = elsewhere(|| at_the_rays(&media, &source));
    for (t, before, after) in &rays {
        eprintln!(
            "(3.4) at {:.3} s: {before:.3} LSB with gains off, {after:.4} with the track",
            t.to_secs_f64()
        );
    }
    let befores: Vec<(Time, f64)> = rays.iter().map(|(t, b, _)| (*t, *b)).collect();
    let afters: Vec<(Time, f64)> = rays.iter().map(|(t, _, a)| (*t, *a)).collect();
    let why = must_fail("(3.4) under 1 LSB with gains off", under_one_lsb(&befores));
    eprintln!("(3.4)'s control: {why}");
    check("(3.4) under 1 LSB with the track", under_one_lsb(&afters));
    eprintln!(
        "(3.4): {} frames walked; {:.3} s",
        rays.len(),
        step.elapsed().as_secs_f64()
    );

    // (3.5) The preview drew with the new track.
    let why = must_fail(
        "(3.5) the key after passes with no step, past the step redone",
        past(&idle, &redone),
    );
    eprintln!("(3.5)'s control: {why}");
    check("(3.5) drawn past the step undone", past(&redone, &undone));
    eprintln!(
        "(3.5): rig revisions {} with the step undone, {} redone",
        undone.rig_rev, redone.rig_rev
    );

    // (3.6) An export from the window.
    let step = Instant::now();
    set_cell(&mut h);
    let out = common::tmp().join("exposure-window.mp4");
    let span = (
        Time::ZERO,
        FrameRate::FPS_29_97.frame_to_time(SPAN_FRAMES).unwrap(),
    );
    let s = &mut h.state_mut().state;
    s.export.last = None;
    s.export.device_used = None;
    s.export_span(out.clone(), Some(span), true);
    assert!(s.export.running(), "(3.6): the export started");
    until(&mut h, "(3.6) the export's end", |h| {
        !h.state().state.export.running()
    });
    check("(3.6) the window's export", exported(&h, &out));
    let exporting = step.elapsed().as_secs_f64();
    let project = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .expect("a project")
        .project
        .clone();
    let mut with_track = project.clone();
    let trim = Edit::SetTrim {
        clip: project.the_clip().id,
        start: Some(span.0),
        end: Some(span.1),
    };
    with_track.apply(&[trim]).unwrap();
    let mut gains_off = with_track.clone();
    gains_off
        .apply(&[Edit::SetStitch {
            media: media.id,
            tune: None,
            gains: Some(Gains::Off {}),
            profile: None,
        }])
        .unwrap();
    let (track_lib, off_lib) = (
        common::tmp().join("exposure-library-track.mp4"),
        common::tmp().join("exposure-library-off.mp4"),
    );
    let libraries = Instant::now();
    elsewhere(|| common::library_export(&with_track, &track_lib));
    elsewhere(|| common::library_export(&gains_off, &off_lib));
    let libraries = libraries.elapsed().as_secs_f64();
    let measuring = Instant::now();
    // An export, the window's or another in its place, measured against
    // the library's two and judged nearer the one with the track.
    let judged = |what: &str, export: &Path| {
        let near = elsewhere(|| {
            common::matches_library(
                &format!("{what} against the track's"),
                export,
                &track_lib,
                (0.0, 0.0),
            )
        })
        .unwrap();
        let far = elsewhere(|| {
            common::matches_library(
                &format!("{what} against gains Off's"),
                export,
                &off_lib,
                (0.0, 0.0),
            )
        })
        .unwrap();
        (near, far, nearer(near, far))
    };
    let (near, far, outcome) = judged("(3.6) the window's export", &out);
    eprintln!(
        "(3.6): the window's export against the library's with the track {:.2} dB, {:.5}; \
         against the library's with gains Off {:.2} dB, {:.5}",
        near.0, near.1, far.0, far.1
    );
    let (_, _, wrong) = judged("(3.6)'s control, gains Off's export", &off_lib);
    let why = must_fail(
        "(3.6) nearer, the library's gains-Off export in the window's export's place",
        wrong,
    );
    eprintln!("(3.6)'s control: {why}");
    check("(3.6) nearer the library's with the track", outcome);
    eprintln!(
        "(3.6): {SPAN_FRAMES} frames at 3840 × 1920; the window's export {exporting:.3} s, the \
         library's two {libraries:.3} s, measured in {:.3} s; {:.3} s",
        measuring.elapsed().as_secs_f64(),
        step.elapsed().as_secs_f64()
    );

    // (3.7) The stale track and its rerun.
    let step = Instant::now();
    let old = stored(&h).0;
    let before = done(&h);
    let edited = yaw(&mut h);
    until(&mut h, "(3.7) the stale note", |h| stale(h).is_ok());
    check("(3.7) stale: the note and Analyse", stale(&h));
    check("(3.7) still the old track", still_old(&stored(&h).0, &old));
    let (began, seen) = until_started(&mut h, edited, "(3.7) the rerun");
    eprintln!(
        "(3.7): the rerun seen in the pass from {:.3} s to {:.3} s after the yaw's step",
        began.as_secs_f64(),
        seen.as_secs_f64()
    );
    assert!(
        seen >= QUIET,
        "(3.7): the rerun started {seen:?} after the step"
    );
    let line = landed(&mut h, before + 1, 1, "(3.7) the rerun's answer");
    let (rerun, tune) = stored(&h);
    let why = must_fail(
        "(3.7) still the old track, the rerun's",
        still_old(&rerun, &old),
    );
    eprintln!("(3.7)'s control: {why}");
    let why = must_fail("(3.7) fresh, (3.2)'s track", fresh(&h, &old));
    eprintln!("(3.7)'s control: {why}");
    check("(3.7) fresh, the rerun's track", fresh(&h, &rerun));
    check(
        "(3.7) the line current",
        if current(&h) {
            Ok(())
        } else {
            Err(format!("{line:?}"))
        },
    );
    check("(3.7) the rerun's track", analysed_track(&rerun, &tune));
    eprintln!(
        "(3.7): {}; landed {:.3} s after the step; {:.3} s",
        brief(&rerun),
        edited.elapsed().as_secs_f64(),
        step.elapsed().as_secs_f64()
    );

    // (3.8) An agent's Auto job on the same project.
    let step = Instant::now();
    let before = done(&h);
    press(&mut h, Role::RadioButton, OFF);
    until(&mut h, "(3.8) Off's step", |h| done(h) == before + 1);
    assert_eq!(undo_label(&h).as_deref(), Some(MODE_STEP), "(3.8)");
    assert_eq!(stored(&h).0, Gains::Off {}, "(3.8): Off stored");
    let folder = common::tmp().join("exposure-agent");
    elsewhere(|| {
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(&folder).unwrap();
    });
    let p = folder.join("p.spherecut");
    h.state_mut().state.save_to(p.clone(), false);
    until(&mut h, "(3.8) saved to p, clean", |h| {
        let s = &h.state().state;
        !s.reframe.saving()
            && s.reframe
                .doc
                .as_ref()
                .is_some_and(|d| !d.dirty() && d.path.as_deref() == Some(p.as_path()))
    });
    let gained_dir = file.parent().expect("gained()'s folder").to_path_buf();
    let tools = elsewhere(|| {
        Spherecut::new(Roots::new(&[folder.clone(), gained_dir], Some(&folder)).unwrap())
    });
    let edit = json!({
        "file": p,
        "edits": [{"op": "set_stitch", "media": media.id.0, "gains": {"mode": "auto"}}],
    });
    let bytes = bytes_of(&p);
    let refused = agent_call(&tools, "edit", edit.clone())
        .expect_err("(3.8): the edit wasn't refused while the window holds p");
    check("(3.8) refused, the window holding p", locked(&refused));
    assert_eq!(bytes_of(&p), bytes, "(3.8): p's bytes changed");
    h.state_mut().state.close_project();
    until(&mut h, "(3.8) closed", |h| {
        let s = &h.state().state;
        s.reframe.doc.is_none() && !s.reframe.saving()
    });
    let r = agent_call(&tools, "edit", edit)
        .unwrap_or_else(|e| panic!("(3.8): the edit after the close: {e:?}"));
    eprintln!("(3.8): the edit after the close: {r}");
    let analysing = Instant::now();
    let j = job_ended(&tools, &r["job"]);
    let analysis_s = analysing.elapsed().as_secs_f64();
    eprintln!("(3.8): the job, ended in {analysis_s:.3} s: {j}");
    assert_eq!(j["state"], "done", "(3.8): {j}");
    assert_eq!(j["label"], analysis::STEP_LABEL, "(3.8): {j}");
    let (at_edit, at_job) = (
        r["revision"].as_u64().expect("the edit's revision"),
        j["revision"].as_u64().expect("the job's revision"),
    );
    assert_eq!(at_job, at_edit + 1, "(3.8): the job's revision");
    let (now, at_set_stitch, steps) = elsewhere(|| {
        let now = spherecut_core::project::file::load(&p).unwrap();
        let (dir, name) = ProjectFolder::of_file(&p).unwrap();
        let loaded = dir.load(&name).unwrap();
        let mut project = loaded.project;
        let mut history = loaded.history.into_history();
        let steps: Vec<(String, u64, u64)> = history.steps()[..history.cursor()]
            .iter()
            .map(|s| (s.label.clone(), s.before, s.after))
            .collect();
        history.undo(&mut project).unwrap();
        (now, project, steps)
    });
    let labels_end: Vec<&str> = steps
        .iter()
        .rev()
        .take(2)
        .rev()
        .map(|s| s.0.as_str())
        .collect();
    assert_eq!(
        labels_end,
        ["Set stitch", analysis::STEP_LABEL],
        "(3.8): p's steps {steps:?}"
    );
    assert_eq!(
        steps.last().map(|s| (s.1, s.2)),
        Some((at_edit, at_job)),
        "(3.8): the job's step"
    );
    let camera_of = |p: &Project| match &p.media_by_id(media.id).expect("the media").source {
        Source::DualFisheye(d) => d.gains.clone(),
        other => panic!("(3.8): not a camera's pair: {other:?}"),
    };
    let (agents, as_loaded) = (camera_of(&now), camera_of(&at_set_stitch));
    assert_eq!(
        as_loaded,
        Gains::Off {},
        "(3.8): the \"Set stitch\" revision's gains"
    );
    let why = must_fail(
        "(3.8) agreeing, the agent's track negated",
        agree(&negated(&agents), &rerun),
    );
    eprintln!("(3.8)'s control: {why}");
    let why = must_fail(
        "(3.8) agreeing, the gains as loaded",
        agree(&as_loaded, &rerun),
    );
    eprintln!("(3.8)'s control: {why}");
    check(
        "(3.8) the agent's track agrees with the window's",
        agree(&agents, &rerun),
    );
    elsewhere(|| tools.shutdown(Instant::now() + Duration::from_millis(1500)));
    eprintln!(
        "(3.8): {}; the agent's analysis {analysis_s:.3} s; {:.3} s",
        brief(&agents),
        step.elapsed().as_secs_f64()
    );
    eprintln!("Pat's path: {:.3} s", path.elapsed().as_secs_f64());

    drop(h);
    unmark_ui_thread();
}
