//! The Stitch pane (M3 plan 13.3): the geometry's status, evidence and
//! buttons, each lens's numbers and the seam's, each change one undo
//! step, the pane with no pair to stitch, its fit in a 960 by 600 window,
//! and its edits reaching the picture. And the fine tune (13.4): the
//! viewer's Alt-drag of lens B at the seam and Shift+Alt drag of the
//! distance, each one undo step, keeping lens B's point under the cursor
//! and shrinking a planted roll; Measure seam's reading of the pair on
//! screen, which holds only for what it was taken of; and Estimate
//! distance's answer, one undo step, with the pane's new rows in the
//! 960 by 600 window. One window a test, on lavapipe.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use egui::accesskit::Toggled;
use egui::epaint::ViewportInPixels;
use egui::{Key, Rect, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use glam::{DQuat, DVec3};
use spherecut_app::doc::{Doc, with_angle};
use spherecut_app::exposure::{ANALYSE, EXPOSURE, Hold, MATCH_NOW, STALE, pending};
use spherecut_app::fine_tune::{
    CANCEL, DISTANCE_DRAG_STEP, ESTIMATE_DISTANCE, ESTIMATE_FRAMES, ESTIMATE_STEP, MEASURE_SEAM,
    MEASURING, NEEDS_PAIR, PAUSE_TO_MEASURE, Q_PER_POINT, SEAM_DRAG_STEP, STITCH_CHANGED,
    SeamDragKind, UNDONE, WAITING, estimate_decoded, estimate_finished, estimate_line,
};
use spherecut_app::inspector::{Editing, Field};
use spherecut_app::notices::NoticeKind;
use spherecut_app::reframe::{Look, SETTLE};
use spherecut_app::source::{SWAP_LENSES, table_geometry_edit};
use spherecut_app::stitch::{
    ADVANCED, BANDS, CANVAS, DISTANCE, DISTANCE_METRES, DISTANCE_STEP, EQUIRECT, EULER_AXES,
    EULER_ORDER, EULER_SIGNS, EVIDENCE, EXTRINSICS, FITTED_UNREAD, LENS_STEPS, NO_BAND,
    NO_BAND_SOMEWHERE, NO_FILE, PANE, ROLL_OFFSET, SEAM_VIEWS, SEAM_WIDTH, SEAM_WIDTH_STEP, STATUS,
    SeamView, StitchField, TURN, TZ, UPRIGHT, UPRIGHT_STEP, USE_MEASURED, USE_TABLES, V6, V6_STEP,
    band_range, convention_lines, convention_word, lens_heading,
};
use spherecut_app::view::MORPH_SECONDS;
use spherecut_app::viewer::{self, DrawKey};
use spherecut_app::{AppState, SpherecutApp};
use spherecut_boundary::sphere_rig;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{
    AnyValue, DualFisheye, Edit, Gains, MediaId, Orient, Source, bounds, file,
};
use spherecut_core::{StopToken, Time};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, NextFrame, VideoRequest};
use spherecut_media::camera::status_word;
use spherecut_media::probe::probe;
use spherecut_media::project::{superseded_by_table, table_geometry};
use spherecut_playback::PlayState;
use spherecut_render::reference::sphere_dir;
use spherecut_render::seam::fit::distance::{DistanceError, DistanceTest};
use spherecut_render::seam::{self, Dominant, Reading, RigBuild, bin_shifts, tier_for};
use spherecut_render::{
    DebugMode, Depth, LensFrame, Pixels, PlaneSource, SourceFrames, StillOptions, StillRenderer,
    ViewParams,
};
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, CanvasMap, Extrinsics, Generation, Geometry, QuarterTurn, Rig, Status,
    TranslationConv, Tune, TurnAxis,
};
use spherecut_synth::insv::{InsvFault, InsvSpec};
use spherecut_synth::lens::{Planted, TruthBinding};
use spherecut_synth::project::{StitchFixture, stitch_fixture, truth_tune};
use spherecut_synth::rung;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: with tests/stitch.rs's, M3.10's share
/// of M3 plan 19.6's "app kittests ≤ 10 s" row, on paper; as measured the
/// binary runs past it (PROGRESS.md's Known issues). It is printed
/// against, never enforced.
const BUDGET_S: f64 = 1.5;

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

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(20);

/// A window at 960 × 600 points on FfmpegBackend with `open` opened
/// through the app's parts, as the command line opens it, on a thread now
/// marked as the UI's. Every file a test opens is written before.
fn window(gpu: &spherecut_render::Gpu, open: Option<&Path>) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = open.map(Path::to_path_buf).into_iter().collect();
    mark_ui_thread_with(OnBlock::Panic);
    let h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    (rs, h)
}

/// The harness dropped on the marked thread, as eframe drops the app,
/// and the mark taken off.
fn finish(h: H) {
    drop(h);
    unmark_ui_thread();
}

/// Step until `done` holds of the window, its widgets among it, or fail
/// after [`WAIT`] saying `what`.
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

fn state(h: &H) -> &AppState {
    &h.state().state
}

fn doc(h: &H) -> &Doc {
    state(h).reframe.doc.as_ref().expect("a project")
}

/// The open project's camera source, as it is stored.
fn camera(h: &H) -> DualFisheye {
    doc(h).camera().expect("a camera's source").clone()
}

fn media(h: &H) -> MediaId {
    doc(h).media().unwrap().id
}

/// The history's steps done.
fn done(h: &H) -> usize {
    state(h)
        .reframe
        .doc
        .as_ref()
        .map_or(0, |d| d.history.cursor())
}

fn rig_rev(h: &H) -> u64 {
    doc(h).rig_rev()
}

/// Bring a side pane's tab forward by clicking it, and wait until it is:
/// egui_tiles words a tab forward as a button toggled on.
fn tab(h: &mut H, title: &str) {
    h.get_by_role_and_label(Role::Button, title).click();
    until(h, &format!("the {title} tab forward"), |h| {
        h.query_by_role_and_label(Role::Button, title)
            .is_some_and(|b| b.accesskit_node().toggled() == Some(Toggled::True))
    });
}

/// Whether the history has one step more than `before`'s, labelled
/// `label`.
fn one_step(h: &H, before: usize, label: &str) -> Result<(), String> {
    let doc = doc(h);
    let now = doc.history.cursor();
    if now != before + 1 {
        return Err(format!("{now} steps after {before}"));
    }
    match doc.undo_label() {
        Some(l) if l == label => Ok(()),
        other => Err(format!("the last step is {other:?}, not {label:?}")),
    }
}

/// `edits` recorded as the test's own step, and waited on.
fn store(h: &mut H, edits: &[Edit]) {
    let before = done(h);
    assert!(h.state_mut().state.edit("The test's own source", edits));
    until(h, "the test's own source stored", |h| done(h) == before + 1);
}

/// A `set_source` of the open media's `source`.
fn set_source(h: &H, source: DualFisheye) -> Vec<Edit> {
    vec![Edit::SetSource {
        media: media(h),
        source: Source::DualFisheye(Box::new(source)),
    }]
}

/// Undo, and wait until the source is `back`.
fn undo_to(h: &mut H, back: &DualFisheye) {
    h.state_mut().state.undo();
    until(h, "the undo", |h| &camera(h) == back);
}

/// Whether a control's rect `r` lies in `within`, to the half point egui
/// rounds a widget's rect by and not a region's.
fn lies_in(r: Rect, within: Rect) -> bool {
    within.expand(0.5).contains_rect(r)
}

/// The Stitch pane's region.
fn pane(h: &H) -> egui_kittest::Node<'_> {
    h.get_by_label(PANE)
}

/// Scroll the pane to its control `label` of `role` and step until the
/// control lies inside the pane, where a pointer can reach it, or the
/// scroll has settled with it outside: its rect the same three passes
/// running. An error with both rects then, and a failure where it is
/// still moving after [`WAIT`].
fn in_view(h: &mut H, role: Role, label: &str) -> Result<(), String> {
    judged_in_view(h, role, label, lies_in)
}

/// The pane's control `label` of `role` between the pane's left and right
/// edges once scrolled to, as [`in_view`] judges it whole: for a label
/// taller than the pane, which the pane scrolls through.
fn across_in_view(h: &mut H, role: Role, label: &str) -> Result<(), String> {
    judged_in_view(h, role, label, |r, within| {
        r.left() >= within.left() - 0.5 && r.right() <= within.right() + 0.5
    })
}

/// [`in_view`] with `judge` in place of [`lies_in`].
fn judged_in_view(
    h: &mut H,
    role: Role,
    label: &str,
    judge: fn(Rect, Rect) -> bool,
) -> Result<(), String> {
    h.get_by_role_and_label(role, label).scroll_to_me();
    let start = Instant::now();
    let (mut last, mut still) = (None, 0);
    loop {
        h.step();
        let (r, within) = (h.get_by_role_and_label(role, label).rect(), pane(h).rect());
        if judge(r, within) {
            return Ok(());
        }
        still = if last == Some(r) { still + 1 } else { 0 };
        if still >= 3 {
            return Err(format!("{label} at {r:?}, not in the pane's {within:?}"));
        }
        last = Some(r);
        assert!(
            start.elapsed() < WAIT,
            "{label} at {r:?} still moving after {WAIT:?}"
        );
        common::pace(Duration::from_millis(5));
    }
}

/// [`in_view`], which must hold.
fn into_view(h: &mut H, role: Role, label: &str) {
    if let Err(e) = in_view(h, role, label) {
        panic!("{e}");
    }
}

/// The pane's control `label` of `role`, scrolled to and clicked.
fn click(h: &mut H, role: Role, label: &str) {
    into_view(h, role, label);
    h.get_by_role_and_label(role, label).click();
}

/// Whether the pane shows the stored geometry's status, as
/// `status_word` words it, and its evidence.
fn shows_geometry(h: &H, g: &Geometry) -> Result<(), String> {
    let p = pane(h);
    for line in [
        format!("{STATUS}: {}", status_word(g.status)),
        format!("{EVIDENCE}: {}", g.evidence),
    ] {
        if p.query_by_label(&line).is_none() {
            return Err(format!("the pane doesn't show {line:?}"));
        }
    }
    Ok(())
}

/// The table's geometry's button's words, which say "measured" only of
/// a settled entry; none where the table doesn't supersede `source`.
fn table_button(source: &DualFisheye) -> Option<&'static str> {
    superseded_by_table(source).map(|s| match s.status {
        Status::Settled => USE_MEASURED,
        _ => USE_TABLES,
    })
}

/// Whether the pane holds the table's geometry's button, in either of
/// its wordings.
fn button_is_there(h: &H) -> Result<(), String> {
    let p = pane(h);
    [USE_MEASURED, USE_TABLES]
        .into_iter()
        .find(|w| p.query_by_role_and_label(Role::Button, w).is_some())
        .map(|_| ())
        .ok_or_else(|| "no button takes the table's geometry".into())
}

/// Whether `after` is `before` with only the geometry field that
/// `put_back` copies from its second geometry into its first changed,
/// besides the status, which is the user's, and the evidence, which says
/// so.
fn only_geometry_field(
    before: &DualFisheye,
    after: &DualFisheye,
    put_back: impl Fn(&mut Geometry, &Geometry),
) -> Result<(), String> {
    let worded = |mut g: Geometry| {
        g.status = before.geometry.status;
        g.evidence = before.geometry.evidence.clone();
        g
    };
    let mut back = worded(after.geometry.clone());
    put_back(&mut back, &before.geometry);
    if back == worded(after.geometry.clone()) {
        return Err("the field didn't change".into());
    }
    if after.geometry.status != Status::User || after.geometry.evidence == before.geometry.evidence
    {
        return Err(format!(
            "the status is {:?} and the evidence {:?}",
            after.geometry.status, after.geometry.evidence
        ));
    }
    let rest = DualFisheye {
        geometry: before.geometry.clone(),
        ..after.clone()
    };
    if back != before.geometry || rest != *before {
        return Err(format!("more changed: {after:#?}, from {before:#?}"));
    }
    Ok(())
}

/// Click Advanced's switch `label` and its choice `word`, and wait for
/// the step it makes.
fn switch(h: &mut H, label: &str, word: &str) {
    let before = done(h);
    click(h, Role::ComboBox, label);
    until(h, &format!("{label}'s choices"), |h| {
        h.query_by_role_and_label(Role::Button, word).is_some()
    });
    h.get_by_role_and_label(Role::Button, word).click();
    until(h, &format!("{label} set to {word}"), |h| {
        done(h) == before + 1
    });
}

/// `own` with the extrinsics a fit gives in place of its stored ones,
/// the lens B half turned about y and set back 31.5 mm along z, under a
/// fit's status and an evidence of the test's own.
fn fitted_extrinsics(own: &DualFisheye) -> DualFisheye {
    DualFisheye {
        geometry: Geometry {
            extrinsics: Extrinsics::Fitted {
                relative: DQuat::from_rotation_y(std::f64::consts::PI),
                translation_m: DVec3::new(0.0, 0.0, -0.0315),
            },
            status: Status::Fitted,
            evidence: "the test's own fit, which no table holds".into(),
            ..own.geometry.clone()
        },
        ..own.clone()
    }
}

/// Whether Advanced shows none of the stored extrinsics' Euler switches.
fn no_euler(h: &H) -> Result<(), String> {
    let p = pane(h);
    let labels = [EULER_AXES, EULER_ORDER, ROLL_OFFSET]
        .into_iter()
        .chain(EULER_SIGNS);
    let shown: Vec<&str> = labels
        .filter(|l| p.query_by_role_and_label(Role::ComboBox, l).is_some())
        .collect();
    if shown.is_empty() {
        Ok(())
    } else {
        Err(format!("Euler switches shown: {shown:?}"))
    }
}

/// Whether Advanced's switch `label` lists none of `choices`' words, as
/// its open popup would.
fn no_choices(h: &H, label: &str, choices: &[String]) -> Result<(), String> {
    let listed: Vec<&String> = choices
        .iter()
        .filter(|w| h.query_by_role_and_label(Role::Button, w).is_some())
        .collect();
    if listed.is_empty() {
        Ok(())
    } else {
        Err(format!("{label}'s choices listed: {listed:?}"))
    }
}

/// Whether Advanced holds the V6 reading's switch, showing `g`'s.
fn v6_switch(h: &H, g: &Geometry) -> Result<(), String> {
    let shown = pane(h)
        .query_by_role_and_label(Role::ComboBox, V6)
        .ok_or("no V6 reading switch")?
        .value();
    let want = convention_word(&g.v6);
    if shown.as_deref() == Some(want.as_str()) {
        Ok(())
    } else {
        Err(format!("the V6 reading shows {shown:?}, not {want:?}"))
    }
}

/// The pane's geometry is the stored source's, and each button and
/// switch is one undo step (13.3; 13.5's "Swap lenses"), on synth's small
/// file under the table's row: the status, as `status_word` words it,
/// and the evidence shown are the stored ones, for the file's own source
/// and for one the test stores with an evidence of its own; Swap lenses
/// flips the binding alone, its status the user's and its evidence
/// saying so, in one step under its label, the rig rebuilt once and the
/// undo giving the very source back; the table's geometry's button is
/// there exactly when the table supersedes the stored geometry, and takes
/// the table's in one step under `table_geometry_edit`'s label; Advanced
/// opens on a switch showing each convention as `convention_lines`
/// prints it, the upright's changes that field alone in one step; a
/// fitted canvas map shows its scale with no switch; fitted extrinsics
/// (the M3.10 review's R7), stored with a fit's status, show their words
/// and no Euler switch, and the turn axis's and the translation's
/// switches show the stored values, disabled, the rig reading neither,
/// under the line that says so: clicked, neither lists a choice in as
/// many passes as the upright's took and one more, or makes a step,
/// while the upright beside them is one step of its field; and on
/// synth's V6 file (`common::insv_v6`) the V6 reading's switch shows the
/// stored reading, lists every reading `V6Reading::all()` gives, and a
/// pick is one step of that field alone. Controls: the first source's
/// words against the second's; the button looked for on a source the
/// table doesn't supersede; the swapped pane's words with the stored
/// geometry's status in the user's, which differ from its own in the
/// status line alone (the M3.10 review's R14); the upright's check given
/// a turn axis switched in its place, failing at "the field didn't
/// change", a geometry with the turn axis changed beside the upright,
/// failing at "more changed", and the upright changed with the stored
/// status and evidence kept, failing at "the status is" (R15); the Euler
/// check on stored extrinsics; the
/// upright's choices, listed, given to the disabled switches' check; the
/// V6 switch looked for on the small file's V3.
#[test]
fn the_panes_geometry_is_the_sources_and_each_button_is_one_step() {
    let _t = timed("the_panes_geometry_is_the_sources_and_each_button_is_one_step");
    let gpu = common::gpu();
    let path = common::insv_small();
    let v6_file = common::insv_v6();
    let (_rs, mut h) = window(&gpu, Some(path));
    common::until_stitched(&mut h);
    tab(&mut h, "Stitch");

    // The file's own source, under the table's row.
    let own = camera(&h);
    until(&mut h, "the stored geometry shown", |h| {
        shows_geometry(h, &own.geometry).is_ok()
    });
    assert_eq!(
        superseded_by_table(&own),
        None,
        "the table's row is the file's own"
    );
    must_fail(
        "the button on a source the table doesn't supersede",
        button_is_there(&h),
    );

    // Swap lenses: one step, the binding flipped and nothing else but
    // the status and the evidence.
    let (before, rev) = (done(&h), rig_rev(&h));
    click(&mut h, Role::Button, SWAP_LENSES);
    until(&mut h, "Swap lenses", |h| done(h) == before + 1);
    one_step(&h, before, SWAP_LENSES).unwrap();
    let swapped = camera(&h);
    let flipped = match own.geometry.binding {
        Binding::Direct => Binding::Reversed,
        Binding::Reversed => Binding::Direct,
    };
    assert_eq!(swapped.geometry.binding, flipped);
    only_geometry_field(&own, &swapped, |g, was| g.binding = was.binding).unwrap();
    until(&mut h, "the swapped geometry shown", |h| {
        shows_geometry(h, &swapped.geometry).is_ok()
    });
    let stored_status = Geometry {
        status: own.geometry.status,
        ..swapped.geometry.clone()
    };
    assert_ne!(stored_status.status, swapped.geometry.status);
    must_fail(
        "the stored status's word in the user's place",
        shows_geometry(&h, &stored_status),
    );
    until(&mut h, "the rig rebuilt", |h| rig_rev(h) > rev);
    assert_eq!(rig_rev(&h), rev + 1, "one rebuild");
    undo_to(&mut h, &own);
    assert_eq!(done(&h), before);

    // A geometry of the test's own, provisional: the table supersedes it.
    let guess = DualFisheye {
        geometry: Geometry {
            status: Status::Provisional,
            evidence: "the test's own guess, which no table holds".into(),
            ..own.geometry.clone()
        },
        ..own.clone()
    };
    let edits = set_source(&h, guess.clone());
    store(&mut h, &edits);
    until(&mut h, "the guess shown", |h| {
        shows_geometry(h, &guess.geometry).is_ok()
    });
    must_fail(
        "the first source's words on the second",
        shows_geometry(&h, &own.geometry),
    );
    let words = table_button(&guess).expect("the table supersedes the guess");
    button_is_there(&h).unwrap();
    let (label, _) = table_geometry_edit(media(&h), &guess).unwrap();
    let before = done(&h);
    click(&mut h, Role::Button, words);
    until(&mut h, "the table's geometry", |h| done(h) == before + 1);
    one_step(&h, before, label).unwrap();
    assert_eq!(camera(&h).geometry, table_geometry(&guess));
    assert_eq!(
        DualFisheye {
            geometry: guess.geometry.clone(),
            ..camera(&h)
        },
        guess,
        "only the geometry"
    );
    undo_to(&mut h, &guess);
    h.state_mut().state.undo();
    until(&mut h, "the file's own source back", |h| camera(h) == own);

    // Advanced, closed at first, then open on what the geometry holds.
    assert!(!state(&h).reframe.stitch.advanced);
    assert!(
        h.query_by_role_and_label(Role::ComboBox, UPRIGHT).is_none(),
        "Advanced is open"
    );
    click(&mut h, Role::DisclosureTriangle, ADVANCED);
    until(&mut h, "Advanced open", |h| {
        h.query_by_role_and_label(Role::ComboBox, UPRIGHT).is_some()
    });
    let g = &own.geometry;
    for (name, word) in convention_lines(g) {
        match name {
            EXTRINSICS => {
                let Extrinsics::Stored(conv) = g.extrinsics else {
                    panic!("the table's row has stored extrinsics");
                };
                let mut parts = vec![
                    (EULER_AXES, convention_word(&conv.axes)),
                    (EULER_ORDER, convention_word(&conv.order)),
                    (ROLL_OFFSET, convention_word(&conv.roll_offset)),
                ];
                for (label, sign) in EULER_SIGNS.into_iter().zip(conv.signs) {
                    parts.push((label, convention_word(&sign)));
                }
                for (label, part) in parts {
                    assert!(word.contains(&part), "{word} holds {part}");
                    let shown = h.get_by_role_and_label(Role::ComboBox, label).value();
                    assert_eq!(shown.as_deref(), Some(part.as_str()), "{label}");
                }
            }
            V6 if g.generation != Generation::V6 => {
                assert!(h.query_by_role_and_label(Role::ComboBox, V6).is_none());
            }
            _ => {
                let shown = h.get_by_role_and_label(Role::ComboBox, name).value();
                assert_eq!(shown.as_deref(), Some(word.as_str()), "{name}");
            }
        }
    }

    // The upright, switched: one step, that field alone.
    let other = QuarterTurn::all().find(|&u| u != g.upright).unwrap();
    let before = done(&h);
    switch(&mut h, UPRIGHT, &convention_word(&other));
    one_step(&h, before, UPRIGHT_STEP).unwrap();
    let turned = camera(&h);
    assert_eq!(turned.geometry.upright, other);
    only_geometry_field(&own, &turned, |g, was| g.upright = was.upright).unwrap();
    let axis = TurnAxis::all().find(|&t| t != g.turn).unwrap();
    let two = DualFisheye {
        geometry: Geometry {
            turn: axis,
            ..turned.geometry.clone()
        },
        ..turned.clone()
    };
    let why = must_fail(
        "a second field changed beside the upright",
        only_geometry_field(&own, &two, |g, was| g.upright = was.upright),
    );
    assert!(why.starts_with("more changed"), "{why}");
    let kept = DualFisheye {
        geometry: Geometry {
            status: own.geometry.status,
            evidence: own.geometry.evidence.clone(),
            ..turned.geometry.clone()
        },
        ..turned.clone()
    };
    let why = must_fail(
        "the upright switched with the stored status and evidence kept",
        only_geometry_field(&own, &kept, |g, was| g.upright = was.upright),
    );
    assert!(why.starts_with("the status is"), "{why}");
    undo_to(&mut h, &own);
    switch(&mut h, TURN, &convention_word(&axis));
    let why = must_fail(
        "the turn axis switched in the upright's place",
        only_geometry_field(&own, &camera(&h), |g, was| g.upright = was.upright),
    );
    assert!(why.starts_with("the field didn't change"), "{why}");
    undo_to(&mut h, &own);

    // A fitted canvas map: its scale shown, and no switch.
    let fitted = DualFisheye {
        geometry: Geometry {
            canvas: CanvasMap::Fitted { scale: 1.0125 },
            ..own.geometry.clone()
        },
        ..own.clone()
    };
    let edits = set_source(&h, fitted.clone());
    store(&mut h, &edits);
    let word = convention_word(&fitted.geometry.canvas);
    let line = format!("{CANVAS}: {word}");
    until(&mut h, "the fitted canvas map shown", |h| {
        pane(h).query_by_label(&line).is_some()
    });
    assert!(word.contains("1.0125"), "{word}");
    assert!(h.query_by_role_and_label(Role::ComboBox, CANVAS).is_none());
    undo_to(&mut h, &own);

    // Fitted extrinsics (R7): no Euler switch, their words shown, and the
    // turn axis and the translation shown as stored and disabled, the rig
    // reading neither, with the line that says so.
    must_fail("no Euler switch on stored extrinsics", no_euler(&h));
    let fitted = fitted_extrinsics(&own);
    let edits = set_source(&h, fitted.clone());
    store(&mut h, &edits);
    let line = format!(
        "{EXTRINSICS}: {}",
        convention_word(&fitted.geometry.extrinsics)
    );
    until(&mut h, "the fitted extrinsics shown", |h| {
        pane(h).query_by_label(&line).is_some()
    });
    shows_geometry(&h, &fitted.geometry).unwrap();
    no_euler(&h).unwrap();
    assert!(pane(&h).query_by_label(FITTED_UNREAD).is_some());
    let g = &fitted.geometry;
    let turns: Vec<String> = TurnAxis::all().map(|t| convention_word(&t)).collect();
    let tzs: Vec<String> = TranslationConv::all()
        .map(|t| convention_word(&t))
        .collect();
    for (label, word) in [
        (TURN, convention_word(&g.turn)),
        (TZ, convention_word(&g.tz)),
    ] {
        let node = h.get_by_role_and_label(Role::ComboBox, label);
        assert!(node.accesskit_node().is_disabled(), "{label} is enabled");
        assert_eq!(node.value().as_deref(), Some(word.as_str()), "{label}");
    }
    // An enabled switch beside them, clicked: the passes its choices
    // take to be listed, its control, and its pick one step of its field.
    let uprights: Vec<String> = QuarterTurn::all().map(|u| convention_word(&u)).collect();
    let before = done(&h);
    click(&mut h, Role::ComboBox, UPRIGHT);
    let mut passes = 0;
    until(&mut h, "the upright's choices", |h| {
        passes += 1;
        no_choices(h, UPRIGHT, &uprights).is_err()
    });
    must_fail(
        "an enabled switch's choices, clicked",
        no_choices(&h, UPRIGHT, &uprights),
    );
    eprintln!("the upright's choices listed {passes} passes after its click");
    let other = QuarterTurn::all().find(|&u| u != g.upright).unwrap();
    h.get_by_role_and_label(Role::Button, &convention_word(&other))
        .click();
    until(&mut h, "the upright set", |h| done(h) == before + 1);
    one_step(&h, before, UPRIGHT_STEP).unwrap();
    only_geometry_field(&fitted, &camera(&h), |g, was| g.upright = was.upright).unwrap();
    undo_to(&mut h, &fitted);
    // The disabled two, clicked: no choice listed in as many passes and
    // one more, and no step.
    for (label, choices) in [(TURN, &turns), (TZ, &tzs)] {
        h.get_by_role_and_label(Role::ComboBox, label).click();
        for _ in 0..=passes {
            h.step();
        }
        no_choices(&h, label, choices).unwrap();
        assert_eq!(done(&h), before, "{label} clicked");
    }
    undo_to(&mut h, &own);

    // A V6 file's reading switch (R7), which only V6 reads: none on the
    // small file's V3, and on synth's V6 file the stored reading, every
    // reading `V6Reading::all()` gives among its choices, and a pick one
    // step of that field.
    must_fail(
        "the V6 reading switch on a V3 file",
        v6_switch(&h, &own.geometry),
    );
    let s = &mut h.state_mut().state;
    s.open(v6_file.clone());
    if s.reframe.confirm.is_some() {
        s.answer_confirm(false);
    }
    until(&mut h, "the V6 file's project", |h| {
        state(h)
            .reframe
            .doc
            .as_ref()
            .and_then(|d| d.media())
            .is_some_and(|m| m.path == v6_file)
    });
    common::until_stitched(&mut h);
    h.state_mut().state.reframe.stitch.advanced = true;
    let v6_own = camera(&h);
    assert_eq!(v6_own.geometry.generation, Generation::V6);
    until(&mut h, "the V6 reading's switch", |h| {
        v6_switch(h, &v6_own.geometry).is_ok()
    });
    let readings: Vec<String> = V6Reading::all().map(|r| convention_word(&r)).collect();
    click(&mut h, Role::ComboBox, V6);
    until(&mut h, "every V6 reading listed", |h| {
        readings
            .iter()
            .all(|w| h.query_by_role_and_label(Role::Button, w).is_some())
    });
    eprintln!("{} V6 readings listed", readings.len());
    let other = V6Reading::all().find(|&r| r != v6_own.geometry.v6).unwrap();
    let before = done(&h);
    h.get_by_role_and_label(Role::Button, &convention_word(&other))
        .click();
    until(&mut h, "the V6 reading set", |h| done(h) == before + 1);
    one_step(&h, before, V6_STEP).unwrap();
    only_geometry_field(&v6_own, &camera(&h), |g, was| g.v6 = was.v6).unwrap();
    assert_eq!(camera(&h).geometry.v6, other);
    finish(h);
}

/// What the test expects of `tune` with the pane's number `f` set to `v`
/// in the unit the pane shows (13.3; item 5's conversion): the angles
/// and the centre as given, the radius a percentage of the scale, the
/// field of view twice θ_max.
fn expected(mut tune: Tune, f: StitchField, v: f64) -> Tune {
    match f {
        StitchField::Yaw(b) => tune.lenses[b].ypr_deg[0] = v,
        StitchField::Pitch(b) => tune.lenses[b].ypr_deg[1] = v,
        StitchField::Roll(b) => tune.lenses[b].ypr_deg[2] = v,
        StitchField::CentreX(b) => tune.lenses[b].centre_px[0] = v,
        StitchField::CentreY(b) => tune.lenses[b].centre_px[1] = v,
        StitchField::Radius(b) => tune.lenses[b].radius_scale = v / 100.0,
        StitchField::Fov(b) => tune.lenses[b].theta_max_deg = v / 2.0,
        StitchField::SeamWidth => tune.feather_deg = v / 2.0,
        StitchField::Distance => tune.q_per_m = v,
    }
    tune
}

/// Whether `after` is `before` with the pane's number `f` alone set to
/// `v`.
fn only_that_field(before: &Tune, after: &Tune, f: StitchField, v: f64) -> Result<(), String> {
    let want = expected(*before, f, v);
    if *after == want {
        Ok(())
    } else {
        Err(format!("{after:?}, where {want:?}"))
    }
}

/// The range a number's control should have: `validate`'s bounds in the
/// unit shown.
fn bound(f: StitchField) -> (f64, f64) {
    match f {
        StitchField::Yaw(_) | StitchField::Pitch(_) | StitchField::Roll(_) => {
            (-bounds::YPR_DEG, bounds::YPR_DEG)
        }
        StitchField::CentreX(_) | StitchField::CentreY(_) => {
            (-bounds::CENTRE_PX, bounds::CENTRE_PX)
        }
        StitchField::Radius(_) => (100.0 * bounds::RADIUS.0, 100.0 * bounds::RADIUS.1),
        StitchField::Fov(_) => (2.0 * bounds::THETA_MAX_DEG.0, 2.0 * bounds::THETA_MAX_DEG.1),
        StitchField::SeamWidth => (2.0 * bounds::FEATHER_DEG.0, 2.0 * bounds::FEATHER_DEG.1),
        StitchField::Distance => bounds::Q_PER_M,
    }
}

/// Set the number labelled `label` to `v` through AccessKit.
fn set(h: &mut H, label: &str, v: f64) {
    h.get_by_role_and_label(Role::SpinButton, label)
        .set_value_accesskit(v);
}

/// The words of the `Problem` a clone of the project gives a `set_stitch`
/// of the stored tune with its seam width at `width`.
fn refusal_words(h: &H, width: f64) -> String {
    let tune = Tune {
        feather_deg: width / 2.0,
        ..camera(h).tune
    };
    let edits = [Edit::SetStitch {
        media: media(h),
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    match doc(h).project.clone().apply(&edits) {
        Ok(_) => panic!("a clone takes a seam width of {width}°"),
        Err(e) => e.problem.message,
    }
}

/// Whether the seam width `width`, held under way, was refused while the
/// last value taken, `taken`, stays previewed (13.3; 11.2's "the pane's
/// seam width stops there"; the M3.10 review's R13): the change still
/// under way, no step since `before`, `taken` the doc's tune preview and
/// the rig its, rebuilt no more since `rev`, and the pane showing
/// [`refusal_words`].
fn held_refused(h: &H, before: usize, taken: &Tune, rev: u64, width: f64) -> Result<(), String> {
    if state(h).reframe.stitch.editing.is_none() {
        return Err("no change under way".into());
    }
    if done(h) != before {
        return Err(format!("{} steps after {before}", done(h)));
    }
    if doc(h).tune_preview.as_ref() != Some(taken) {
        return Err(format!(
            "the preview is {:?}, not {taken:?}",
            doc(h).tune_preview
        ));
    }
    let (rig, now) = doc(h).rig.ok_or("no rig")?;
    if now != rev {
        return Err(format!("the rig rebuilt: revision {now}, from {rev}"));
    }
    let mut sides = [0; 2];
    for lens in rig.lenses {
        sides[lens.track] = lens.side;
    }
    let previewed = DualFisheye {
        tune: *taken,
        ..camera(h)
    };
    if rig != previewed.rig(sides).map_err(|e| e.to_string())? {
        return Err("the rig isn't the preview taken's".into());
    }
    let words = refusal_words(h, width);
    match pane(h).query_by_label(&words) {
        Some(_) => Ok(()),
        None => Err(format!("the pane doesn't show {words:?}")),
    }
}

/// Whether the seam width `width` was refused: no step since `before`,
/// no tune preview left, and the pane showing the words of the `Problem`
/// the same `set_stitch` gets from a clone of the project.
fn refused(h: &H, before: usize, width: f64) -> Result<(), String> {
    if done(h) != before {
        return Err(format!("{} steps after {before}", done(h)));
    }
    if doc(h).tune_preview.is_some() {
        return Err("a tune preview is left".into());
    }
    let tune = Tune {
        feather_deg: width / 2.0,
        ..camera(h).tune
    };
    let edits = [Edit::SetStitch {
        media: media(h),
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    let words = match doc(h).project.clone().apply(&edits) {
        Ok(_) => return Err(format!("a clone takes a seam width of {width}°")),
        Err(e) => e.problem.message,
    };
    match pane(h).query_by_label(&words) {
        Some(_) => Ok(()),
        None => Err(format!("the pane doesn't show {words:?}")),
    }
}

/// The pane's number labelled `label` as it reads, its AccessKit value:
/// its text and unit.
fn number_text(h: &H, label: &str) -> Option<String> {
    pane(h)
        .query_by_role_and_label(Role::SpinButton, label)
        .and_then(|n| n.accesskit_node().value())
}

/// Whether the number labelled `label` reads `want`.
fn reads(h: &H, label: &str, want: &str) -> Result<(), String> {
    match number_text(h, label) {
        Some(t) if t == want => Ok(()),
        other => Err(format!("{label} reads {other:?}, not {want:?}")),
    }
}

/// A `set_stitch` of `tune` on the open media, stored as one step.
fn store_tune(h: &mut H, tune: Tune) {
    let edits = [Edit::SetStitch {
        media: media(h),
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    store(h, &edits);
}

/// Each lens's number is the Inspector's number() on the pane's own
/// form, one undo step that changes only its lens (13.5: "a yaw edit
/// changes only its lens, in one undo step, and bumps rig_rev"), on
/// synth's small file with the Inspector's tab forward in the upper row
/// and the Stitch pane's in the lower: each of the seven numbers of each
/// lens, set through AccessKit, is one step under its label, that field
/// of that block alone changed by the pane's conversion, with no profile
/// and the rig rebuilt once, and the undo gives the very tune back; a
/// change under way, the field holding the focus, previews the tune
/// through the rig with the project and its history unchanged and the
/// Inspector's form never given it, and is one step when let go; each
/// control's range is `validate`'s bounds, and a value past one comes
/// back clamped; a seam width held under way at 8° and then at 24°, past
/// twice min(θ_max, θ_frame) − 90° at the default θ_max of 100°, keeps
/// the 8° preview and its rig, and shows the words a clone's refusal of
/// 24° gives, and held at 9° previews that and is one step when let go
/// (the M3.10 review's R13); a seam width of 24° set in one go changes
/// nothing and shows the same words. Controls: lens B's edit given to
/// lens A's check; a Stitch field planted in the Inspector's form, let go
/// of there after one pass; the refused tune given to the held check as
/// the preview taken, and the held check once 9° is taken; a seam width
/// of 8°, which `validate` takes, given to the refusal's check.
///
/// Then lens B's pitch stored a hair under zero, −1.8e-16°, as an Alt
/// drag up the seam on `rolled()` leaves it, reads "0.00°", not "-0.00°"
/// (M3.13's fix round: the pane rendered after a seam drag). Control:
/// −0.01° stored, which reads "-0.01°", given the same check.
#[test]
fn a_lens_number_edits_only_its_lens_in_one_undo_step() {
    let _t = timed("a_lens_number_edits_only_its_lens_in_one_undo_step");
    let gpu = common::gpu();
    let path = common::insv_small();
    let (_rs, mut h) = window(&gpu, Some(path));
    common::until_stitched(&mut h);
    tab(&mut h, "Inspector");
    tab(&mut h, "Stitch");
    let rig = doc(&h).rig.as_ref().unwrap().0;
    for b in 0..2 {
        let heading = lens_heading(b, rig.lenses[b].track);
        assert!(pane(&h).query_by_label(&heading).is_some(), "{heading}");
    }

    // Each number, one step of its own lens alone.
    let own = camera(&h);
    let changes: [f64; 7] = [1.5, -1.25, 2.0, 3.5, -2.5, 102.0, 198.0];
    for b in 0..2 {
        for (f, v) in StitchField::of_lens(b).into_iter().zip(changes) {
            let (before, rev) = (done(&h), rig_rev(&h));
            set(&mut h, f.label(), v);
            until(&mut h, f.label(), |h| done(h) == before + 1);
            one_step(&h, before, f.step()).unwrap();
            let after = camera(&h);
            only_that_field(&own.tune, &after.tune, f, v).unwrap();
            if b == 1 && f == StitchField::Yaw(1) {
                must_fail(
                    "lens B's yaw given to lens A's check",
                    only_that_field(&own.tune, &after.tune, StitchField::Yaw(0), v),
                );
            }
            assert_eq!(after.profile, None);
            until(&mut h, "the rig rebuilt", |h| rig_rev(h) > rev);
            assert_eq!(rig_rev(&h), rev + 1, "one rebuild for {}", f.label());
            undo_to(&mut h, &own);
            assert_eq!(camera(&h).tune, own.tune, "the very tune back");
        }
    }

    // A change under way, holding the focus: previewed, unrecorded.
    let yaw = StitchField::Yaw(0);
    let (before, rev, revision) = (done(&h), rig_rev(&h), doc(&h).project.revision());
    h.get_by_role_and_label(Role::SpinButton, yaw.label())
        .focus();
    until(&mut h, "the yaw focused", |h| {
        h.get_by_role_and_label(Role::SpinButton, yaw.label())
            .is_focused()
    });
    set(&mut h, yaw.label(), 2.5);
    let mut inspector_given = false;
    until(&mut h, "the yaw previewed", |h| {
        let s = state(h);
        inspector_given |= s.reframe.inspector.editing.is_some();
        s.reframe.stitch.editing.is_some() && doc(h).tune_preview.is_some() && rig_rev(h) > rev
    });
    // A pass more: the change is still under way, not let go.
    h.step();
    inspector_given |= state(&h).reframe.inspector.editing.is_some();
    assert!(
        !inspector_given,
        "the Inspector's form was given the change"
    );
    let preview = doc(&h).tune_preview.unwrap();
    only_that_field(&own.tune, &preview, yaw, 2.5).unwrap();
    assert!(state(&h).reframe.stitch.editing.is_some());
    assert_eq!((done(&h), doc(&h).project.revision()), (before, revision));
    assert_eq!(camera(&h), own, "the project unchanged");
    let (built, _) = doc(&h).rig.unwrap();
    let mut sides = [0; 2];
    for lens in built.lenses {
        sides[lens.track] = lens.side;
    }
    let previewed = DualFisheye {
        tune: preview,
        ..own.clone()
    };
    assert_eq!(
        built,
        previewed.rig(sides).unwrap(),
        "the rig is the preview's"
    );
    h.key_press(Key::Enter);
    until(&mut h, "the yaw let go", |h| done(h) == before + 1);
    one_step(&h, before, yaw.step()).unwrap();
    only_that_field(&own.tune, &camera(&h).tune, yaw, 2.5).unwrap();
    assert_eq!(doc(&h).tune_preview, None);
    undo_to(&mut h, &own);

    // The let-go the pane's own state avoids: the Inspector's form lets
    // go of a field it didn't draw.
    h.state_mut().state.reframe.inspector.editing = Some(Editing {
        field: Field::Stitch(yaw),
        value: 1.0,
    });
    h.step();
    must_fail(
        "a Stitch number kept on the Inspector's form",
        state(&h).reframe.inspector.editing.is_some(),
    );

    // The ranges are validate's, and a value past one comes back clamped.
    let mut numbers = vec![StitchField::SeamWidth];
    numbers.extend(StitchField::of_lens(0));
    numbers.extend(StitchField::of_lens(1));
    for f in numbers {
        let node = h.get_by_role_and_label(Role::SpinButton, f.label());
        let a = node.accesskit_node();
        assert_eq!(
            (a.min_numeric_value(), a.max_numeric_value()),
            (Some(bound(f).0), Some(bound(f).1)),
            "{}",
            f.label()
        );
    }
    for (f, past, want) in [
        (yaw, 100.0, bounds::YPR_DEG),
        (StitchField::Radius(0), 0.0, 100.0 * bounds::RADIUS.0),
    ] {
        let before = done(&h);
        set(&mut h, f.label(), past);
        until(&mut h, f.label(), |h| done(h) == before + 1);
        only_that_field(&own.tune, &camera(&h).tune, f, want).unwrap();
        undo_to(&mut h, &own);
    }

    // A seam width held, then held at one validate refuses (R13): the
    // last preview taken stays, the rig its, and the refusal's words show.
    let seam = StitchField::SeamWidth;
    let before = done(&h);
    h.get_by_role_and_label(Role::SpinButton, SEAM_WIDTH)
        .focus();
    until(&mut h, "the seam width focused", |h| {
        h.get_by_role_and_label(Role::SpinButton, SEAM_WIDTH)
            .is_focused()
    });
    let rev = rig_rev(&h);
    set(&mut h, SEAM_WIDTH, 8.0);
    until(&mut h, "8° previewed", |h| {
        doc(h).tune_preview.is_some_and(|t| t.feather_deg == 4.0) && rig_rev(h) > rev
    });
    let (taken, rev) = (doc(&h).tune_preview.unwrap(), rig_rev(&h));
    only_that_field(&own.tune, &taken, seam, 8.0).unwrap();
    set(&mut h, SEAM_WIDTH, 24.0);
    let words = refusal_words(&h, 24.0);
    until(&mut h, "24° held and refused", |h| {
        pane(h).query_by_label(&words).is_some()
    });
    held_refused(&h, before, &taken, rev, 24.0).unwrap();
    let refused_tune = expected(own.tune, seam, 24.0);
    must_fail(
        "the refused tune as the preview taken",
        held_refused(&h, before, &refused_tune, rev, 24.0),
    );
    set(&mut h, SEAM_WIDTH, 9.0);
    until(&mut h, "9° previewed", |h| {
        doc(h).tune_preview.is_some_and(|t| t.feather_deg == 4.5)
            && pane(h).query_by_label(&words).is_none()
    });
    must_fail(
        "a held value validate takes",
        held_refused(&h, before, &taken, rev, 24.0),
    );
    h.key_press(Key::Enter);
    until(&mut h, "9° let go", |h| done(h) == before + 1);
    one_step(&h, before, SEAM_WIDTH_STEP).unwrap();
    only_that_field(&own.tune, &camera(&h).tune, seam, 9.0).unwrap();
    undo_to(&mut h, &own);

    // A seam width validate refuses inside the range: nothing changes.
    let width = 24.0;
    let before = done(&h);
    set(&mut h, SEAM_WIDTH, width);
    until(&mut h, "the refusal shown", |h| {
        refused(h, before, width).is_ok() && state(h).reframe.stitch.editing.is_none()
    });
    assert!(state(&h).notices.get(&NoticeKind::Edit).is_some());
    let taken = 8.0;
    set(&mut h, SEAM_WIDTH, taken);
    until(&mut h, "a seam width taken", |h| done(h) == before + 1);
    one_step(&h, before, SEAM_WIDTH_STEP).unwrap();
    must_fail("a seam width validate takes", refused(&h, before, taken));

    // A pitch a hair under zero reads zero, unsigned.
    let pitch = StitchField::Pitch(1).label();
    let mut hair = camera(&h).tune;
    hair.lenses[1].ypr_deg[1] = -1.772_894_570_213_159_2e-16;
    store_tune(&mut h, hair);
    until(&mut h, "the hair's pitch drawn", |h| {
        number_text(h, pitch).is_some_and(|t| t.ends_with("0.00°"))
    });
    if let Err(e) = reads(&h, pitch, "0.00°") {
        panic!("a pitch of {:e}°: {e}", hair.lenses[1].ypr_deg[1]);
    }
    let mut below = hair;
    below.lenses[1].ypr_deg[1] = -0.01;
    store_tune(&mut h, below);
    until(&mut h, "-0.01° drawn", |h| {
        number_text(h, pitch).is_some_and(|t| t.ends_with("0.01°"))
    });
    let why = must_fail("a pitch of -0.01°", reads(&h, pitch, "0.00°"));
    eprintln!("-0.01°: {why}");
    finish(h);
}

/// What a band's label "<prefix>: <least>° to <greatest>°" shows, its
/// one figure at both ends where it gives one, and whether
/// `NO_BAND_SOMEWHERE` follows: `None` with no such label, and for
/// `NO_BAND` in the widths' place, (0, 0) and true.
fn shown_band(h: &H, prefix: &str) -> Option<(f64, f64, bool)> {
    let node = pane(h).query_by_label_contains(prefix)?;
    // AccessKit keeps a label's text as its value.
    let label = node.accesskit_node().value()?;
    let rest = label.strip_prefix(prefix)?.strip_prefix(": ")?;
    if rest == NO_BAND {
        return Some((0.0, 0.0, true));
    }
    let (widths, none) = match rest.split_once("; ") {
        Some((widths, after)) => (widths, Some(after)),
        None => (rest, None),
    };
    if none.is_some_and(|n| n != NO_BAND_SOMEWHERE) {
        return None;
    }
    let number = |w: &str| w.trim().trim_end_matches('°').parse::<f64>().ok();
    let (least, greatest) = match widths.split_once(" to ") {
        Some((a, b)) => (number(a)?, number(b)?),
        None => (number(widths)?, number(widths)?),
    };
    Some((least, greatest, none.is_some()))
}

/// Whether each lens's band shown is `band(b)`, its least and greatest
/// width each within the label's own rounding to 0.01°, with
/// `NO_BAND_SOMEWHERE` after them exactly where the least is 0 to that
/// 0.01°, under 0.005°, as `band_line` says it.
fn bands_shown(h: &H, band: impl Fn(usize) -> (f64, f64)) -> Result<(), String> {
    for (b, prefix) in BANDS.into_iter().enumerate() {
        let (least, greatest, none) =
            shown_band(h, prefix).ok_or_else(|| format!("no {prefix:?}"))?;
        let (lo, hi) = band(b);
        let near = |shown: f64, want: f64| (shown - want).abs() <= 0.005 + 1e-9;
        if !near(least, lo) || !near(greatest, hi) || none != (lo < 0.005) {
            return Err(format!(
                "{prefix}: {least}° to {greatest}°, none somewhere {none}, where {lo:.4}° to \
                 {hi:.4}°"
            ));
        }
    }
    Ok(())
}

/// Type `text` into the number labelled `label` and let it go with
/// Enter, as a person types a distance.
fn type_into(h: &mut H, label: &str, text: &str) {
    h.get_by_role_and_label(Role::SpinButton, label).focus();
    until(h, &format!("{label} focused"), |h| {
        h.get_by_role_and_label(Role::SpinButton, label)
            .is_focused()
    });
    h.get_by_role_and_label(Role::SpinButton, label)
        .type_text(text);
    until(h, &format!("{text} in {label}"), |h| {
        h.get_by_role_and_label(Role::SpinButton, label)
            .value()
            .is_some_and(|v| v == text)
    });
    h.key_press(Key::Enter);
}

/// The q stored.
fn q(h: &H) -> f64 {
    camera(h).tune.q_per_m
}

/// Whether `q` is the slider's middle, 1.67 m⁻¹, within one point of the
/// slider's width.
fn at_the_middle(q: f64, width: f32) -> Result<(), String> {
    let (lo, hi) = bounds::Q_PER_M;
    let middle = 0.5 * (lo + hi);
    let point = (hi - lo) / f64::from(width);
    if (q - middle).abs() <= point {
        Ok(())
    } else {
        Err(format!("{q} m⁻¹ at the middle, not {middle}"))
    }
}

/// Whether egui's fonts, as the window has them, hold a glyph for each
/// of `words`' characters in the body's font: those they lack, which
/// egui draws as a box (and a kittest refuses to lay out).
fn drawable(h: &H, words: &str) -> Result<(), String> {
    let id = egui::TextStyle::Body.resolve(&h.ctx.global_style());
    let lacking: Vec<char> = h
        .ctx
        .fonts_mut(|f| words.chars().filter(|c| !f.has_glyph(&id, *c)).collect());
    if lacking.is_empty() {
        Ok(())
    } else {
        Err(format!("no glyph for {lacking:?} in {words:?}"))
    }
}

/// The seam's width, distance and view are the rig's (13.3; F025), on
/// synth's small file: the seam width shown is twice the feather; at θ_max
/// 95° on both lenses and q = 3.34 m⁻¹, where `feather_at` is under the
/// feather, and at lens B yawed 8° with a 4° seam at q = 0.5 m⁻¹, which
/// `validate` takes and where the lenses' axes lean so far apart that at
/// some azimuths no direction has both weighing (the M3.10 review's R3),
/// each lens's band shown is `band_range` of the doc's rig, its least
/// and greatest width, within its label's rounding, with
/// `NO_BAND_SOMEWHERE` after it at the second; the distance's slider at
/// its middle gives q = 1.67 m⁻¹ and at its low end ∞ and q = 0, metres
/// typed become 1/m, and a distance under the bound comes back as 1/3.34
/// m⁻¹, each one step; each seam view, chosen, sets the pane's view and
/// leaves the project, its revision and its history as they were, and
/// letting go of the project resets it. A distance the coverage rule
/// refuses, 0.3 m typed with θ_max 90.5° on both lenses and a 0.5° seam,
/// shows core's words with the glyphs egui's fonts have, the per-metre
/// unit written "/m" (M3.13's fix round: the pane rendered; egui's fonts
/// have no "⁻", which a kittest refuses to lay out); and once the project
/// is let go, a project file of it left with q = 5, past the bound,
/// opened, gives "This project can't be opened" in the same glyphs, the
/// bound on q named (the drag group's review). Controls: twice the
/// feather given to the bands' check; h_0 + h_1 at both ends, the band as
/// the pane showed it before R3, given to it on the yawed tune; the q a
/// slider linear in metres from 1/3.34 m to 10 m would give at its
/// middle; the seam view's check across a real edit; core's own words,
/// the coverage rule's and the load's, given the glyph check.
#[test]
fn the_seam_width_distance_and_seam_view_are_the_rigs() {
    let _t = timed("the_seam_width_distance_and_seam_view_are_the_rigs");
    let gpu = common::gpu();
    let path = common::insv_small();
    let (_rs, mut h) = window(&gpu, Some(path));
    common::until_stitched(&mut h);
    tab(&mut h, "Stitch");
    let own = camera(&h);
    let width = h
        .get_by_role_and_label(Role::SpinButton, SEAM_WIDTH)
        .accesskit_node()
        .numeric_value();
    assert_eq!(width, Some(2.0 * own.tune.feather_deg));

    // F025's tune: θ_max 95° on both lenses at the closest distance.
    let mut tune = Tune {
        q_per_m: bounds::Q_PER_M.1,
        ..own.tune
    };
    for lens in &mut tune.lenses {
        lens.theta_max_deg = 95.0;
    }
    let rev = rig_rev(&h);
    let edits = [Edit::SetStitch {
        media: media(&h),
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    store(&mut h, &edits);
    until(&mut h, "the bands shown", |h| {
        rig_rev(h) > rev && shown_band(h, BANDS[1]).is_some()
    });
    let rig = doc(&h).rig.unwrap().0;
    let deg = |r: f64| r.to_degrees();
    eprintln!(
        "the small file's rig at θ_max 95° and q = 3.34 m⁻¹, h = {}°: feather_at {:.4}° and {:.4}°, \
         band_range {:?}",
        tune.feather_deg,
        deg(rig.feather_at(0, 0.0)),
        deg(rig.feather_at(1, 0.0)),
        band_range(&rig, 0),
    );
    assert!(rig.feather_at(0, 0.0) < rig.feather);
    bands_shown(&h, |b| band_range(&rig, b)).unwrap();
    let twice = 2.0 * tune.feather_deg;
    must_fail(
        "twice the feather shown as the band",
        bands_shown(&h, |_| (twice, twice)),
    );
    h.state_mut().state.undo();
    until(&mut h, "the file's own tune back", |h| camera(h) == own);

    // R3's tune: lens B yawed 8° with a 4° seam, which validate takes.
    let mut yawed = Tune {
        feather_deg: 2.0,
        q_per_m: 0.5,
        ..own.tune
    };
    yawed.lenses[1].ypr_deg[0] = 8.0;
    let rev = rig_rev(&h);
    let edits = [Edit::SetStitch {
        media: media(&h),
        tune: Some(yawed),
        gains: None,
        profile: None,
    }];
    store(&mut h, &edits);
    until(&mut h, "the yawed tune's bands shown", |h| {
        rig_rev(h) > rev && shown_band(h, BANDS[1]).is_some_and(|(_, _, none)| none)
    });
    let rig = doc(&h).rig.unwrap().0;
    eprintln!(
        "the small file's rig with lens B yawed 8°, h = 2° at q = 0.5 m⁻¹: feather_at {:.4}° and \
         {:.4}°, band_range {:?}",
        deg(rig.feather_at(0, 0.0)),
        deg(rig.feather_at(1, 0.0)),
        band_range(&rig, 0),
    );
    bands_shown(&h, |b| band_range(&rig, b)).unwrap();
    let one = deg(rig.feather_at(0, 0.0) + rig.feather_at(1, 0.0));
    must_fail(
        "h_0 + h_1 at both ends, the band before R3",
        bands_shown(&h, |_| (one, one)),
    );
    h.state_mut().state.undo();
    until(&mut h, "the file's own tune back", |h| camera(h) == own);

    // The distance's slider is linear in q.
    let before = done(&h);
    into_view(&mut h, Role::Slider, DISTANCE);
    let slider = h.get_by_role_and_label(Role::Slider, DISTANCE);
    let slider_width = slider.rect().width();
    slider.click();
    until(&mut h, "the slider's middle", |h| done(h) == before + 1);
    one_step(&h, before, DISTANCE_STEP).unwrap();
    at_the_middle(q(&h), slider_width).unwrap();
    let linear_in_metres = 1.0 / (0.5 * (1.0 / bounds::Q_PER_M.1 + 10.0));
    must_fail(
        "a slider linear in metres",
        at_the_middle(linear_in_metres, slider_width),
    );
    let before = done(&h);
    h.get_by_role_and_label(Role::Slider, DISTANCE)
        .set_value_accesskit(bounds::Q_PER_M.0);
    until(&mut h, "the slider's low end", |h| done(h) == before + 1);
    assert_eq!(q(&h), 0.0);
    until(&mut h, "∞ shown", |h| {
        h.get_by_role_and_label(Role::SpinButton, DISTANCE_METRES)
            .value()
            .is_some_and(|v| v.contains('∞'))
    });
    for (typed, want) in [("4", 0.25), ("0.1", bounds::Q_PER_M.1), ("∞", 0.0)] {
        let before = done(&h);
        // From ∞, ∞ typed again changes nothing: start it elsewhere.
        if typed == "∞" {
            type_into(&mut h, DISTANCE_METRES, "2");
            until(&mut h, "2 m typed", |h| done(h) == before + 1);
            type_into(&mut h, DISTANCE_METRES, typed);
            until(&mut h, "∞ typed", |h| done(h) == before + 2);
        } else {
            type_into(&mut h, DISTANCE_METRES, typed);
            until(&mut h, &format!("{typed} m typed"), |h| {
                done(h) == before + 1
            });
        }
        one_step(&h, done(&h) - 1, DISTANCE_STEP).unwrap();
        assert!(
            (q(&h) - want).abs() <= 1e-12,
            "{typed} m gave {} m⁻¹",
            q(&h)
        );
    }

    // The seam views are a view's, not the project's.
    let unchanged = |h: &H, was: (u64, usize)| {
        let now = (doc(h).project.revision(), done(h));
        if now == was {
            Ok(())
        } else {
            Err(format!("the project at {now:?}, from {was:?}"))
        }
    };
    let was = (doc(&h).project.revision(), done(&h));
    for (view, label) in SEAM_VIEWS.into_iter().rev() {
        click(&mut h, Role::RadioButton, label);
        until(&mut h, label, |h| state(h).reframe.stitch.seam == view);
        unchanged(&h, was).unwrap();
    }
    click(&mut h, Role::RadioButton, SEAM_VIEWS[1].1);
    until(&mut h, "the weights view", |h| {
        state(h).reframe.stitch.seam == SeamView::Weights
    });
    let before = done(&h);
    set(&mut h, SEAM_WIDTH, 8.0);
    until(&mut h, "a real edit", |h| done(h) == before + 1);
    must_fail("the view's check across a real edit", unchanged(&h, was));
    assert_eq!(state(&h).reframe.stitch.seam, SeamView::Weights);

    // A distance the coverage rule refuses: its words drawable.
    let mut narrow = camera(&h).tune;
    for lens in &mut narrow.lenses {
        lens.theta_max_deg = 90.5;
    }
    narrow.feather_deg = 0.25;
    store_tune(&mut h, narrow);
    let near = Tune {
        q_per_m: 1.0 / 0.3,
        ..narrow
    };
    let edits = [Edit::SetStitch {
        media: media(&h),
        tune: Some(near),
        gains: None,
        profile: None,
    }];
    let core_words = match doc(&h).project.clone().apply(&edits) {
        Ok(_) => panic!("the coverage rule took {near:?}"),
        Err(e) => e.problem.message,
    };
    assert!(core_words.contains("m⁻¹"), "{core_words}");
    let before = done(&h);
    type_into(&mut h, DISTANCE_METRES, "0.3");
    let covered = "covered by neither lens";
    until(&mut h, "the coverage refusal shown", |h| {
        pane(h).query_all_by_role(Role::Label).any(|n| {
            n.accesskit_node()
                .value()
                .is_some_and(|v| v.contains(covered))
        })
    });
    assert_eq!(done(&h), before, "a refused distance kept");
    let shown = pane(&h)
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .find(|v| v.contains(covered))
        .unwrap();
    eprintln!("the refusal shown: {shown}");
    drawable(&h, &shown).unwrap_or_else(|e| panic!("the refusal's words: {e}"));
    assert!(shown.contains("/m"), "the per-metre unit in {shown:?}");
    let why = must_fail("core's own words", drawable(&h, &core_words));
    eprintln!("core's words: {why}");
    let project = doc(&h).project.clone();
    let s = &mut h.state_mut().state;
    s.close_project();
    if s.reframe.confirm.is_some() {
        s.answer_confirm(false);
    }
    until(&mut h, "the project let go", |h| {
        state(h).reframe.doc.is_none()
    });
    assert_eq!(state(&h).reframe.stitch.seam, SeamView::Off);

    // A project file whose q breaks the bound: the load's notice drawable.
    let file = q_out_of_bounds(&project, 5.0);
    let core_words = std::thread::scope(|s| {
        s.spawn(|| match file::load(&file) {
            Ok(_) => panic!("{} loaded with q = 5", file.display()),
            Err(e) => e.to_string(),
        })
        .join()
        .unwrap()
    });
    assert!(core_words.contains("m⁻¹"), "{core_words}");
    h.state_mut().state.open(file);
    until(&mut h, "the load's notice", |h| {
        state(h).notices.get(&NoticeKind::Project).is_some()
    });
    let notice = state(&h).notices.get(&NoticeKind::Project).unwrap();
    let (what, shown) = (notice.what.clone(), notice.impact.clone());
    eprintln!("the load's notice: {what:?}, {shown:?}");
    assert_eq!(what, "This project can't be opened");
    assert!(shown.contains("q_per_m"), "the bound on q in {shown:?}");
    drawable(&h, &shown).unwrap_or_else(|e| panic!("the load's notice: {e}"));
    assert!(shown.contains("/m"), "the per-metre unit in {shown:?}");
    let why = must_fail("core's own words at load", drawable(&h, &core_words));
    eprintln!("core's words at load: {why}");
    finish(h);
}

/// `project` saved to a file of its own, then its first media's
/// `source.tune.q_per_m` written `q` in the file's JSON, past the bound
/// `validate` keeps, all on a thread off the UI's (a save waits through
/// `may_block`, as a load does): the file's path. A project file as a
/// hand's edit or an older build might leave it.
#[expect(
    clippy::disallowed_methods,
    reason = "a test writes its project file off the UI thread"
)]
fn q_out_of_bounds(project: &spherecut_core::project::Project, q: f64) -> PathBuf {
    let dir = common::tmp().join("q-out-of-bounds");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("q-{q}.spherecut"));
    std::thread::scope(|s| {
        s.spawn(|| {
            file::save(project, &path).unwrap();
            let mut json: serde_json::Value =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            *json
                .pointer_mut("/project/media/0/source/tune/q_per_m")
                .expect("the first media's q") = q.into();
            std::fs::write(&path, serde_json::to_vec_pretty(&json).unwrap()).unwrap();
        })
        .join()
        .unwrap();
    });
    path
}

/// Whether the pane holds no number: no SpinButton, slider or switch.
fn no_number(h: &H) -> Result<(), String> {
    let p = pane(h);
    for role in [Role::SpinButton, Role::Slider, Role::ComboBox] {
        let n = p.query_all_by_role(role).count();
        if n > 0 {
            return Err(format!("{n} {role:?} in the pane"));
        }
    }
    Ok(())
}

/// Whether the pane is the one line `line`, holding no number.
fn one_line(h: &H, line: &str) -> Result<(), String> {
    no_number(h)?;
    let p = pane(h);
    // AccessKit keeps a label's text as its value.
    let labels: Vec<String> = p
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect();
    if labels != [line] {
        return Err(format!("the pane holds {labels:?}, not {line:?}"));
    }
    Ok(())
}

/// The pane says why when there's no pair to stitch, one line each and no
/// number (13.3), in one window over several files: with no file; with
/// the grid clip, an equirect; and with synth's small file planted with no
/// calibration, shown as its lenses with no project, in the window's own
/// notice's words. With synth's small file the numbers are there, and
/// with View ▸ Raw lenses set as with it clear an edit is one step.
/// Control: the "no number" check on synth's small file.
#[test]
fn the_pane_says_so_when_theres_no_pair_to_stitch() {
    let _t = timed("the_pane_says_so_when_theres_no_pair_to_stitch");
    let gpu = common::gpu();
    let grid = common::grid_clip();
    let uncalibrated = common::insv_fault(InsvFault::NoCalibration);
    let small = common::insv_small();
    let (_rs, mut h) = window(&gpu, None);
    tab(&mut h, "Stitch");
    until(&mut h, "no file", |h| one_line(h, NO_FILE).is_ok());

    let open = |h: &mut H, path: &Path| {
        let s = &mut h.state_mut().state;
        s.open(path.to_path_buf());
        if s.reframe.confirm.is_some() {
            s.answer_confirm(false);
        }
    };
    open(&mut h, grid);
    common::until_project(&mut h);
    until(&mut h, "an equirect", |h| one_line(h, EQUIRECT).is_ok());

    open(&mut h, &uncalibrated);
    until(&mut h, "a camera's file with no calibration", |h| {
        let s = state(h);
        s.reframe.doc.is_none()
            && s.snapshot.path.as_deref() == Some(uncalibrated.as_path())
            && s.notices.get(&NoticeKind::NoCalibration).is_some()
    });
    let notice = state(&h).notices.get(&NoticeKind::NoCalibration).unwrap();
    let line = if notice.impact.is_empty() {
        notice.what.clone()
    } else {
        format!("{} ({})", notice.what, notice.impact)
    };
    until(&mut h, "the notice's words", |h| one_line(h, &line).is_ok());

    open(&mut h, small);
    common::until_stitched(&mut h);
    until(&mut h, "the numbers", |h| {
        pane(h)
            .query_by_role_and_label(Role::SpinButton, SEAM_WIDTH)
            .is_some()
    });
    must_fail("the no-number check on a stitched pair", no_number(&h));
    for raw in [true, false] {
        h.state_mut().state.raw_lenses = raw;
        let own = camera(&h);
        let before = done(&h);
        set(&mut h, StitchField::Yaw(0).label(), 1.5);
        until(&mut h, "an edit", |h| done(h) == before + 1);
        one_step(&h, before, LENS_STEPS[0][0]).unwrap();
        undo_to(&mut h, &own);
    }
    finish(h);
}

/// Whether every rect of `rects` lies inside `within`.
fn inside(rects: &[(String, Rect)], within: Rect) -> Result<(), String> {
    let out: Vec<_> = rects.iter().filter(|(_, r)| !lies_in(*r, within)).collect();
    if out.is_empty() {
        Ok(())
    } else {
        Err(format!("outside {within:?}: {out:?}"))
    }
}

/// The pane fits the lower row of a 960 × 600 point window (the Known
/// issue of the window at that size), on synth's small file with the
/// Stitch tab forward and Advanced open: every control of the pane,
/// scrolled to ([`in_view`]), lies inside the pane's rect, none cut at
/// its right edge, and so inside the window too, since each tile is drawn
/// inside it; the lower row's three tabs' titles are all on screen; and
/// fitted extrinsics' words, the pane's longest line, and the line under
/// them wrap inside it (the M3.10 review's R7), as they still do with the
/// side column narrowed to a pane of about 100 points, and, at
/// egui_tiles' least tile of 32 points, where they are taller than the
/// pane, lie between its left and right edges ([`across_in_view`]).
/// The Exposure line (M3.15) is held in each of its states, the quiet
/// rerun's count an hour long so that none starts: Fixed, with Match
/// now; a stale Auto track (`common::hand_auto`), with its note and
/// Analyse; and its analysis running, held at an exposure hold of the
/// test's, with Cancel. In each, the pane's controls are collected again
/// and each brought into view, and the ratio's words and the stale note
/// wrap inside the pane at full width and narrowed, and lie across it
/// at the least tile. The analysis is cancelled and its hold released
/// before the window goes.
///
/// Controls, each the same check on a layout that must fail: the fitted
/// words as a row of Advanced's grid, as the pane drew them before R7
/// (`AppState.controls.fitted_in_grid`), at 232 points and at 32; in the
/// narrowed column, where a switch is wider than the pane (the M3.10
/// review's R16), the upright's switch scrolled to, and the lower row's
/// tabs, whose titles run past the window's edge; at 32 points the
/// fitted words judged whole; and in the narrowed column the Exposure
/// line laid on one row (`Controls::exposure_unwrapped`), its stale note
/// judged.
#[test]
fn the_pane_fits_a_960_by_600_window() {
    let _t = timed("the_pane_fits_a_960_by_600_window");
    let gpu = common::gpu();
    let path = common::insv_small();
    let (_rs, mut h) = window(&gpu, Some(path));
    h.state_mut().state.controls.exposure_quiet = Some(Duration::from_secs(3600));
    common::until_stitched(&mut h);
    tab(&mut h, "Stitch");
    h.state_mut().state.reframe.stitch.advanced = true;
    until(&mut h, "Advanced open", |h| {
        h.query_by_role_and_label(Role::ComboBox, UPRIGHT).is_some()
    });
    let roles = [
        Role::SpinButton,
        Role::Slider,
        Role::ComboBox,
        Role::Button,
        Role::RadioButton,
        Role::DisclosureTriangle,
    ];
    let collect = |h: &H| -> Vec<(Role, String)> {
        pane(h)
            .query_all(By::new().predicate(move |n| roles.contains(&n.role())))
            .filter_map(|n| Some((n.accesskit_node().role(), n.accesskit_node().label()?)))
            .collect()
    };
    let controls = collect(&h);
    eprintln!("{} controls: {controls:?}", controls.len());
    assert!(controls.len() >= 30, "{controls:?}");
    let window = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 600.0));
    for (role, label) in &controls {
        // Fails, with both rects, where the control settles outside.
        into_view(&mut h, *role, label);
    }
    inside(&tab_rects(&h), window).unwrap();

    // Fitted extrinsics' words (R7), the pane's longest, wrapped inside it.
    let fitted = fitted_extrinsics(&camera(&h));
    let edits = set_source(&h, fitted.clone());
    store(&mut h, &edits);
    let word = convention_word(&fitted.geometry.extrinsics);
    until(&mut h, "the fitted extrinsics shown", |h| {
        pane(h).query_by_label_contains(&word).is_some()
    });
    words_in_view(&mut h, &word).unwrap();
    words_in_view(&mut h, FITTED_UNREAD).unwrap();
    h.state_mut().state.controls.fitted_in_grid = true;
    until(&mut h, "the fitted extrinsics as a row of the grid", |h| {
        pane(h).query_by_label(&word).is_some()
    });
    must_fail(
        "the fitted extrinsics as a row of the grid, as before R7",
        words_in_view(&mut h, &word),
    );
    h.state_mut().state.controls.fitted_in_grid = false;
    until(&mut h, "the fitted extrinsics wrapped again", |h| {
        pane(h).query_by_label(&word).is_none()
    });

    // The Exposure line's states, each with its controls in view: Fixed,
    // with Match now.
    let line_has = |h: &H, role: Role, label: &str| {
        h.get_by_label(EXPOSURE)
            .query_by_role_and_label(role, label)
            .is_some()
    };
    let in_view_all = |h: &mut H, state: &str| {
        let controls = collect(h);
        eprintln!("{state}: {} controls: {controls:?}", controls.len());
        for (role, label) in &controls {
            into_view(h, *role, label);
        }
    };
    let fixed = [Edit::SetStitch {
        media: media(&h),
        tune: None,
        gains: Some(Gains::Fixed { rgb: [[1.0; 3]; 2] }),
        profile: None,
    }];
    store(&mut h, &fixed);
    until(&mut h, "Fixed's Match now", |h| {
        line_has(h, Role::Button, MATCH_NOW)
    });
    in_view_all(&mut h, "Fixed");
    // A stale Auto track, with its note and Analyse.
    common::hand_auto(&mut h, true);
    until(&mut h, "the stale track's Analyse", |h| {
        line_has(h, Role::Button, ANALYSE)
    });
    in_view_all(&mut h, "a stale track");
    let ratio = "lens B / lens A:";
    words_in_view(&mut h, ratio).unwrap();
    words_in_view(&mut h, STALE).unwrap();
    // Its analysis running, held, with Cancel.
    let hold = Arc::new(Hold::new());
    h.state_mut().state.controls.exposure_hold = Some(Arc::clone(&hold));
    h.get_by_label(EXPOSURE)
        .get_by_role_and_label(Role::Button, ANALYSE)
        .click_accesskit();
    until(&mut h, "the analysis held", |_| hold.waiting() == 1);
    until(&mut h, "the analysis's Cancel", |h| {
        line_has(h, Role::Button, CANCEL)
    });
    in_view_all(&mut h, "an analysis running");
    words_in_view(&mut h, ratio).unwrap();
    words_in_view(&mut h, STALE).unwrap();

    // The side column narrowed (R16): the pane narrower than a switch.
    let wide = pane(&h).rect().width();
    narrow_the_side(&mut h, wide - NARROW);
    until(&mut h, "the side column narrowed", |h| {
        pane(h).rect().width() < NARROW + 10.0
    });
    eprintln!(
        "the pane narrowed from {wide} to {} points",
        pane(&h).rect().width()
    );
    words_in_view(&mut h, &word).unwrap();
    words_in_view(&mut h, FITTED_UNREAD).unwrap();
    words_in_view(&mut h, ratio).unwrap();
    words_in_view(&mut h, STALE).unwrap();
    h.state_mut().state.controls.exposure_unwrapped = true;
    let why = must_fail(
        "the Exposure line on one row in a narrow column",
        words_in_view(&mut h, STALE),
    );
    eprintln!("narrowed: {why}");
    h.state_mut().state.controls.exposure_unwrapped = false;
    until(&mut h, "the Exposure line wrapped again", |h| {
        let note = h.get_by_label(EXPOSURE).get_by_label(STALE).rect();
        note.width() <= pane(h).rect().width()
    });
    words_in_view(&mut h, STALE).unwrap();
    let why = must_fail(
        "a pane narrower than its switches",
        in_view(&mut h, Role::ComboBox, UPRIGHT),
    );
    eprintln!("narrowed: {why}");
    let why = must_fail(
        "the lower tabs in a narrow column",
        inside(&tab_rects(&h), window),
    );
    eprintln!("narrowed: {why}");

    // As narrow as the divider goes, egui_tiles' least tile, where the
    // words, taller than the pane, are judged across it.
    narrow_the_side(&mut h, NARROW);
    until(&mut h, "the side column at its narrowest", |h| {
        pane(h).rect().width() <= LEAST_TILE
    });
    eprintln!(
        "the pane at its narrowest, {} points",
        pane(&h).rect().width()
    );
    words_across(&mut h, &word).unwrap();
    words_across(&mut h, FITTED_UNREAD).unwrap();
    words_across(&mut h, ratio).unwrap();
    words_across(&mut h, STALE).unwrap();
    let why = must_fail("words taller than the pane", words_in_view(&mut h, &word));
    eprintln!("narrowest: {why}");
    h.state_mut().state.controls.fitted_in_grid = true;
    until(&mut h, "the fitted extrinsics as a row of the grid", |h| {
        pane(h).query_by_label(&word).is_some()
    });
    let why = must_fail(
        "the fitted extrinsics as a row of the grid at the narrowest",
        words_across(&mut h, &word),
    );
    eprintln!("narrowest: {why}");
    h.get_by_label(EXPOSURE)
        .get_by_role_and_label(Role::Button, CANCEL)
        .click_accesskit();
    hold.release();
    until(&mut h, "the analysis cancelled", |h| !pending(state(h)));
    finish(h);
}

/// egui_tiles' least tile, in points (`Behavior::min_size`'s default,
/// which the app keeps).
const LEAST_TILE: f32 = 32.0;

/// The width, in points, the fit test narrows the pane to.
const NARROW: f32 = 100.0;

/// The lower row's three tabs' titles, by name, with their rects.
fn tab_rects(h: &H) -> Vec<(String, Rect)> {
    ["Curves", "Sphere", "Stitch"]
        .into_iter()
        .map(|t| {
            (
                t.to_owned(),
                h.get_by_role_and_label(Role::Button, t).rect(),
            )
        })
        .collect()
}

/// The side column made `by` points narrower, by dragging the divider
/// right of the viewer's pane with the pointer, as tests/stitch.rs's
/// `narrow_the_side` does.
fn narrow_the_side(h: &mut H, by: f32) {
    let viewer = state(h).viewer_rect.expect("the viewer laid out");
    // The divider lies in the gap past the viewer's pane, which
    // `pixel_rect` keeps a pixel inside.
    let from = egui::pos2(viewer.right() + 2.0, viewer.center().y);
    h.drag_at(from);
    h.step();
    for k in 1..=8 {
        h.hover_at(from + egui::vec2(by * k as f32 / 8.0, 0.0));
        h.step();
    }
    h.drop_at(from + egui::vec2(by, 0.0));
    h.step();
}

/// Whether the pane's label that holds `words` lies inside the pane once
/// scrolled to ([`in_view`]).
fn words_in_view(h: &mut H, words: &str) -> Result<(), String> {
    let label = label_holding(h, words)?;
    in_view(h, Role::Label, &label)
}

/// Whether the pane's label that holds `words` lies between the pane's
/// left and right edges once scrolled to ([`across_in_view`]).
fn words_across(h: &mut H, words: &str) -> Result<(), String> {
    let label = label_holding(h, words)?;
    across_in_view(h, Role::Label, &label)
}

/// The words of the pane's label that holds `words`.
fn label_holding(h: &H, words: &str) -> Result<String, String> {
    pane(h)
        .query_by_label_contains(words)
        .and_then(|n| n.accesskit_node().value())
        .ok_or_else(|| format!("no label holds {words:?}"))
}

/// `f` run off the window's thread, as another program would: a save
/// waits through `may_block`, which panics on the marked thread.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// 11.5's fixture, rung 3's file and its projects, written once a binary
/// into a folder of its own, with its fixed project saved beside the
/// file, off the window's thread, the time it took printed; and the
/// file's lens tracks as its own probe names them.
struct Fixture {
    f: StitchFixture,
    project: PathBuf,
    tracks: [usize; 2],
}

fn fixture() -> &'static Fixture {
    static FIXTURE: OnceLock<Fixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        elsewhere(|| {
            let began = Instant::now();
            let dir = common::tmp().join("stitch-fixture");
            std::fs::create_dir_all(&dir).unwrap();
            let f = stitch_fixture(&dir).unwrap();
            let project = dir.join("fixed.spherecut");
            file::save(&f.fixed, &project).unwrap();
            let report = probe(&f.files.master).unwrap();
            let tracks = report.camera_file.lenses.expect("the file's lenses").tracks;
            eprintln!(
                "wrote the stitch fixture in {:.3} s",
                began.elapsed().as_secs_f64()
            );
            Fixture { f, project, tracks }
        })
    })
}

/// The test's own rig of the fixture, `planted` under `tune` (11.5: from
/// the numbers, never from the project): synth's calibration through the
/// boundary, as synth's tests/project.rs builds its own.
fn truth_rig(f: &StitchFixture, planted: &Planted, tune: &Tune) -> Rig {
    sphere_rig(&rung::camera().cal, planted, tune, f.front_track, f.sides).unwrap()
}

/// The first orientation key's view turned `deg` in yaw, one undo step
/// through `AppState::edit`, as the Inspector's view fields edit it, and
/// waited on.
fn turn(h: &mut H, deg: f64) {
    let (key, o) = {
        let first = doc(h).clip().view.orientation.keys.first().expect("a key");
        let Orient::View(o) = first.value else {
            panic!("the first key is an aim");
        };
        (first.id, o)
    };
    let turned = with_angle(o, 0, o.ypr().yaw.to_degrees() + deg).unwrap();
    let edit = Edit::SetKey {
        key,
        at: None,
        value: Some(AnyValue::Orientation(Orient::View(turned))),
        ease: None,
        spin: None,
    };
    let before = done(h);
    assert!(h.state_mut().state.edit("The test's turn", &[edit]));
    until(h, "the view turned", |h| done(h) == before + 1);
}

/// The viewer's rect of the window's image, cut out as tests/viewer.rs
/// cuts it: its size in pixels and its pixels, RGB, row by row.
#[derive(Clone, PartialEq)]
struct Picture {
    size: (u32, u32),
    rgb: Vec<[u8; 3]>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a {}x{} picture", self.size.0, self.size.1)
    }
}

/// The window rendered and its viewer's rect cut out, as `prepare` rounds
/// it.
fn picture(h: &mut H) -> Picture {
    let image = h.render().unwrap();
    let rect = state(h).viewer_rect.expect("the viewer was laid out");
    let vp = ViewportInPixels::from_points(
        &rect,
        h.ctx.pixels_per_point(),
        [image.width(), image.height()],
    );
    let (x0, y0) = (vp.left_px as u32, vp.top_px as u32);
    let size = (vp.width_px as u32, vp.height_px as u32);
    let mut rgb = Vec::with_capacity((size.0 * size.1) as usize);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let p = image.get_pixel(x0 + x, y0 + y).0;
            rgb.push([p[0], p[1], p[2]]);
        }
    }
    Picture { size, rgb }
}

impl Picture {
    fn at(&self, i: usize) -> [u8; 3] {
        self.rgb[i]
    }

    /// Kept for Pat as a PNG at `name` under the binary's directory.
    fn keep(&self, name: &str) {
        let rgb: Vec<u8> = self.rgb.iter().flatten().copied().collect();
        keep_png(
            name,
            image::RgbImage::from_raw(self.size.0, self.size.1, rgb).unwrap(),
        );
    }
}

/// `image` kept for Pat as a PNG at `name` under the binary's directory.
fn keep_png<P: image::PixelWithColorType>(
    name: &str,
    image: image::ImageBuffer<P, Vec<P::Subpixel>>,
) where
    [P::Subpixel]: image::EncodableLayout,
{
    let to = common::tmp().join("stills");
    std::fs::create_dir_all(&to).unwrap();
    image.save(to.join(name)).unwrap();
    eprintln!("kept {}", to.join(name).display());
}

/// The still renderer's picture of the fixture's file at `key`, the
/// test's own from end to end as rung 5's (tests/stitch.rs): the two
/// lenses' frames at the key's pts decoded by the test in software, by
/// track; `gains` at the key's clip time; `rig`; the key's view and
/// filter at `size`, in `debug`, at Depth::Eight; off the window's
/// thread.
fn still(
    gpu: &spherecut_render::Gpu,
    fx: &Fixture,
    key: &DrawKey,
    size: (u32, u32),
    (rig, gains): (&Rig, &Gains),
    debug: DebugMode,
) -> Picture {
    let path = fx.f.files.master.as_path();
    let (tracks, pts) = (fx.tracks, key.frames.map(|f| f.pts));
    let gains = gains.at(key.frames[0].time);
    let image = elsewhere(|| {
        let frames = [0, 1].map(|k| {
            let request = VideoRequest {
                stream: Some(tracks[k]),
                ..VideoRequest::default()
            };
            let mut d = FfmpegBackend::new().open_video(path, &request).unwrap();
            let stop = StopToken::never();
            loop {
                match d.next_frame(&stop).unwrap() {
                    NextFrame::Frame(f) if f.pts == pts[k] => return f,
                    NextFrame::Frame(_) => {}
                    _ => panic!("track {k} ended before pts {}", pts[k]),
                }
            }
        });
        let pair = SourceFrames::Pair {
            lenses: [&*frames[0], &*frames[1]].map(|frame| LensFrame {
                frame,
                from: PlaneSource::Bytes,
            }),
            rig,
            gains,
        };
        let opts = StillOptions {
            filter: key.filter,
            debug,
            depth: Depth::Eight,
            ..StillOptions::default()
        };
        StillRenderer::new(gpu)
            .render_blurred(gpu, pair, std::slice::from_ref(&key.view), size, &opts)
            .unwrap()
    });
    let Pixels::Rgb8(v) = &image.pixels else {
        panic!("an 8-bit still");
    };
    Picture {
        size: (image.width, image.height),
        rgb: v.chunks(3).map(|p| [p[0], p[1], p[2]]).collect(),
    }
}

/// Whether every channel of every pixel of `got` is within 1 LSB of
/// `want`'s; how many pixels are past it and the largest miss.
fn within_1_lsb(got: &Picture, want: &Picture) -> Result<(), String> {
    if got.size != want.size {
        return Err(format!("{got:?}, where {want:?}"));
    }
    let (mut past, mut largest) = (0, 0);
    for (a, b) in got.rgb.iter().zip(&want.rgb) {
        let d = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
        past += usize::from(d > 1);
        largest = largest.max(d);
    }
    if past == 0 {
        Ok(())
    } else {
        Err(format!(
            "{past} pixels more than 1 LSB off, the largest {largest} LSB"
        ))
    }
}

/// The pixels of a picture through `view` at `size` where block `b`'s
/// lens weighs nothing in each of `rigs`, by `Rig::weights` at LOD 0,
/// each pixel's direction through its centre.
fn weightless(rigs: &[&Rig], b: usize, view: &ViewParams, size: (u32, u32)) -> Vec<bool> {
    let mut out = Vec::with_capacity((size.0 * size.1) as usize);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let d = sphere_dir(view, size, f64::from(x) + 0.5, f64::from(y) + 0.5);
            out.push(rigs.iter().all(|r| r.weights(d, [0.0; 2])[b] == 0.0));
        }
    }
    out
}

/// Whether `now` is `was` at every pixel `kept` holds, and differs from
/// it at some other.
fn moved_only_outside(now: &Picture, was: &Picture, kept: &[bool]) -> Result<(), String> {
    let (mut inside, mut outside) = (0, 0);
    for (i, &k) in kept.iter().enumerate() {
        let differs = now.at(i) != was.at(i);
        if k {
            inside += usize::from(differs);
        } else {
            outside += usize::from(differs);
        }
    }
    if inside > 0 {
        return Err(format!(
            "{inside} pixels differ where lens B weighs nothing"
        ));
    }
    if outside == 0 {
        return Err("no pixel differs where lens B weighs".into());
    }
    Ok(())
}

/// Whether `now` is `was` byte for byte.
fn same_picture(now: &Picture, was: &Picture) -> Result<(), String> {
    if now.size != was.size {
        return Err(format!("{now:?}, where {was:?}"));
    }
    let off = now.rgb.iter().zip(&was.rgb).filter(|(a, b)| a != b).count();
    if off == 0 {
        Ok(())
    } else {
        Err(format!("{off} pixels differ"))
    }
}

/// Whether the change of the pane's number `f` that was under way at
/// `before` steps, on the stored tune `own`, was kept at `v` when its tab
/// went behind another (the M3.10 review's R33): no change under way or
/// preview left, one step of `f`'s since, the stored tune `own` with `f`
/// at `v` and nothing else changed, and the rig built from it.
fn kept(h: &H, before: usize, own: &Tune, f: StitchField, v: f64) -> Result<(), String> {
    let s = state(h);
    if let Some(e) = s.reframe.stitch.editing {
        return Err(format!("a change under way: {e:?}"));
    }
    if let Some(t) = doc(h).tune_preview {
        return Err(format!("a tune preview left: {t:?}"));
    }
    one_step(h, before, f.step())?;
    only_that_field(own, &camera(h).tune, f, v)?;
    let (rig, _) = doc(h).rig.ok_or("no rig")?;
    let mut sides = [0; 2];
    for lens in rig.lenses {
        sides[lens.track] = lens.side;
    }
    if rig != camera(h).rig(sides).unwrap() {
        return Err("the rig isn't the stored tune's".into());
    }
    Ok(())
}

/// Hold the pane's number `f` under way, by its focus, at `v`, and wait
/// until its preview is painted.
fn hold(h: &mut H, rs: &egui_wgpu::RenderState, f: StitchField, v: f64) {
    let rev = rig_rev(h);
    h.get_by_role_and_label(Role::SpinButton, f.label()).focus();
    until(h, &format!("{} focused", f.label()), |h| {
        h.get_by_role_and_label(Role::SpinButton, f.label())
            .is_focused()
    });
    set(h, f.label(), v);
    until(h, &format!("{} previewed", f.label()), |h| {
        doc(h).tune_preview.is_some()
            && common::last_drawn(rs).is_some_and(|k| k.rig_rev > rev && k.rig_rev == rig_rev(h))
    });
}

/// One `set` of the pane's number `f` to `v`, recorded as one step on
/// the next pass; waited on until a key of the new rig is painted, and
/// the picture then.
fn set_and_paint(h: &mut H, rs: &egui_wgpu::RenderState, f: StitchField, v: f64) -> Picture {
    let (before, rev) = (done(h), rig_rev(h));
    set(h, f.label(), v);
    until(h, f.label(), |h| done(h) == before + 1);
    one_step(h, before, f.step()).unwrap();
    until(h, "the new rig painted", |h| {
        rig_rev(h) > rev && common::last_drawn(rs).is_some_and(|k| k.rig_rev == rig_rev(h))
    });
    common::until_shown(h, rs);
    picture(h)
}

/// Undo, and wait until the source is `back` and its picture painted.
fn undo_and_paint(h: &mut H, rs: &egui_wgpu::RenderState, back: &DualFisheye) -> Picture {
    let rev = rig_rev(h);
    undo_to(h, back);
    until(h, "the rig back painted", |h| {
        rig_rev(h) > rev && common::last_drawn(rs).is_some_and(|k| k.rig_rev == rig_rev(h))
    });
    common::until_shown(h, rs);
    picture(h)
}

/// The pane's edits reach the picture (13.5: "a yaw edit changes only its
/// lens, in one undo step, and bumps rig_rev; Swap lenses and each seam
/// view"), in one window on 11.5's fixed project with the Stitch tab
/// forward, paused on the first frame (pts 0, the frame the project opens
/// on) and the view turned 90° in yaw, onto the seam. Each check has its
/// control.
///
/// First, a change of the pane's held under way when another lower tab
/// is brought forward is kept, as letting go of its number would keep it
/// (the M3.10 review's R33), whether a pointer's click brings the tab
/// forward, taking the focus from the number in the pass the pane is last
/// drawn, or an assistive technology's, which leaves the focus on it and
/// the pane undrawn (item 1's fault, for app.rs): no change under way or
/// preview left, one step of that number alone, the rig the stored
/// tune's, and nothing more recorded when the pane is drawn again; one
/// undo gives the first picture back byte for byte. Control: the same
/// check while the change is held, before each click.
///
/// Lens B's yaw raised 1° in the pane: one step, a key of a newer rig
/// painted, the picture the one before at every pixel where lens B weighs
/// nothing in both of the test's own rigs (the fixture's tune, and it
/// with lens B yawed 1° more, by `Rig::weights` at LOD 0) and another
/// somewhere else; one undo gives the first picture back byte for byte.
/// Control: lens A's yaw raised instead, given to the same check.
///
/// Swap lenses: the picture is the still renderer's, within 1 LSB, on the
/// rig of synth's truth planted under the other `TruthBinding`. Control:
/// the reference with the binding as it was. Undone before the next.
///
/// The seam view set to Weights and then to Difference by the pane's
/// control: the painted key's debug is the mode's, and the picture the
/// still renderer's in that mode at Depth::Eight, within 1 LSB; Off gives
/// the first picture back byte for byte. Control: the Off picture given
/// to each mode's reference.
#[test]
fn the_panes_edits_reach_the_picture() {
    let _t = timed("the_panes_edits_reach_the_picture");
    let fx = fixture();
    let f = &fx.f;
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, Some(&fx.project));
    common::until_stitched(&mut h);
    tab(&mut h, "Stitch");
    turn(&mut h, 90.0);
    common::until_shown(&mut h, &rs);
    let first = picture(&mut h);
    let key = common::last_drawn(&rs).unwrap();
    assert_eq!(key.frames[0].time, Time::ZERO, "the first frame");
    let own = camera(&h);

    // A change under way, its tab put behind another, kept (R33): by a
    // pointer's click on the tab, which takes the focus from the number
    // in the pass the pane is last drawn, and by an assistive
    // technology's, which leaves the focus on it and the pane undrawn.
    let held = StitchField::Yaw(1);
    for (how, pointer) in [("a pointer's click", true), ("an AccessKit click", false)] {
        let before = done(&h);
        hold(&mut h, &rs, held, 1.5);
        must_fail(
            &format!("the kept check while held, before {how}"),
            kept(&h, before, &own.tune, held, 1.5),
        );
        let curves = h.get_by_role_and_label(Role::Button, "Curves");
        if pointer {
            curves.click();
        } else {
            curves.click_accesskit();
        }
        until(&mut h, &format!("the Curves tab forward by {how}"), |h| {
            h.query_by_role_and_label(Role::Button, "Curves")
                .is_some_and(|b| b.accesskit_node().toggled() == Some(Toggled::True))
        });
        for _ in 0..3 {
            h.step();
        }
        if let Err(e) = kept(&h, before, &own.tune, held, 1.5) {
            panic!("the Curves tab brought forward by {how}: {e}");
        }
        tab(&mut h, "Stitch");
        for _ in 0..5 {
            h.step();
        }
        kept(&h, before, &own.tune, held, 1.5).unwrap();
        let back = undo_and_paint(&mut h, &rs, &own);
        same_picture(&back, &first).unwrap();
    }
    into_view(&mut h, Role::SpinButton, held.label());
    keep_png("stitch-pane.png", h.render().unwrap());

    // Lens B's yaw raised 1°: only where lens B weighs does it show.
    let raised = |b: usize| {
        let mut t = f.tune;
        t.lenses[b].ypr_deg[0] += 1.0;
        t
    };
    let rig = truth_rig(f, &f.spec.calib, &f.tune);
    let yawed = truth_rig(f, &f.spec.calib, &raised(1));
    let kept = weightless(&[&rig, &yawed], 1, &key.view, first.size);
    let n = kept.iter().filter(|&&k| k).count();
    eprintln!(
        "lens B weighs nothing at {n} of the {} pixels in both rigs, and something at {}",
        kept.len(),
        kept.len() - n
    );
    assert!(n > 0 && n < kept.len(), "an empty set");
    let b_yaw = StitchField::Yaw(1);
    let after = set_and_paint(&mut h, &rs, b_yaw, raised(1).lenses[1].ypr_deg[0]);
    if let Err(e) = moved_only_outside(&after, &first, &kept) {
        panic!("lens B's yaw raised 1°: {e}");
    }
    let back = undo_and_paint(&mut h, &rs, &own);
    same_picture(&back, &first).unwrap();
    let a_yaw = StitchField::Yaw(0);
    let after_a = set_and_paint(&mut h, &rs, a_yaw, raised(0).lenses[0].ypr_deg[0]);
    must_fail(
        "lens A's yaw raised, given to lens B's check",
        moved_only_outside(&after_a, &first, &kept),
    );
    undo_and_paint(&mut h, &rs, &own);

    // Swap lenses: the rig of the truth planted under the other binding,
    // each track's gains still on its own pictures (M3.21's review).
    assert_eq!(f.spec.calib.binding, TruthBinding::Direct);
    let reversed = Planted {
        binding: TruthBinding::Reversed,
        ..f.spec.calib
    };
    let (before, rev) = (done(&h), rig_rev(&h));
    click(&mut h, Role::Button, SWAP_LENSES);
    until(&mut h, "Swap lenses", |h| done(h) == before + 1);
    one_step(&h, before, SWAP_LENSES).unwrap();
    until(&mut h, "the swapped rig painted", |h| {
        rig_rev(h) > rev && common::last_drawn(&rs).is_some_and(|k| k.rig_rev == rig_rev(h))
    });
    common::until_shown(&mut h, &rs);
    let swapped = picture(&mut h);
    let key = common::last_drawn(&rs).unwrap();
    let Gains::Fixed { rgb: [a, b] } = f.fixed_gains else {
        panic!("the fixture's gains: {:?}", f.fixed_gains);
    };
    let turned = Gains::Fixed { rgb: [b, a] };
    let of = |rig: &Rig, gains: &Gains| {
        still(&gpu, fx, &key, swapped.size, (rig, gains), DebugMode::Off)
    };
    let other = truth_rig(f, &reversed, &f.tune);
    if let Err(e) = within_1_lsb(&swapped, &of(&other, &turned)) {
        panic!("Swap lenses against the other binding's truth: {e}");
    }
    must_fail(
        "Swap lenses against the gains left on the other lens's pictures",
        within_1_lsb(&swapped, &of(&other, &f.fixed_gains)),
    );
    let unswapped = of(&rig, &f.fixed_gains);
    must_fail(
        "Swap lenses against the binding as it was",
        within_1_lsb(&swapped, &unswapped),
    );
    let back = undo_and_paint(&mut h, &rs, &own);
    same_picture(&back, &first).unwrap();

    // The seam views, by the pane's control.
    for ((view, label), name) in SEAM_VIEWS[1..]
        .iter()
        .zip(["seam-weights.png", "seam-difference.png"])
    {
        let mode = view.debug();
        click(&mut h, Role::RadioButton, label);
        until(&mut h, label, |h| {
            state(h).reframe.stitch.seam == *view
                && common::last_drawn(&rs).is_some_and(|k| k.debug == mode)
        });
        common::until_shown(&mut h, &rs);
        let key = common::last_drawn(&rs).unwrap();
        assert_eq!(key.debug, mode);
        let shown = picture(&mut h);
        let want = still(&gpu, fx, &key, shown.size, (&rig, &f.fixed_gains), mode);
        if let Err(e) = within_1_lsb(&shown, &want) {
            panic!("{label} against the still renderer's {mode:?}: {e}");
        }
        must_fail(
            &format!("the Off picture given to {mode:?}'s reference"),
            within_1_lsb(&first, &want),
        );
        shown.keep(name);
    }
    click(&mut h, Role::RadioButton, SEAM_VIEWS[0].1);
    until(&mut h, "no seam view", |_| {
        common::last_drawn(&rs).is_some_and(|k| k.debug == DebugMode::Off)
    });
    common::until_shown(&mut h, &rs);
    same_picture(&picture(&mut h), &first).unwrap();
    finish(h);
}

/// A window on `fx`'s fixed project, stitched, with the Stitch tab
/// forward and the view turned 90° in yaw onto a side seam (13.5's
/// rung 5 view), the seam then a vertical line through the viewer's
/// middle, and its picture shown.
fn on_the_seam(
    gpu: &spherecut_render::Gpu,
    fx: &common::TuneFixture,
    name: &str,
) -> (egui_wgpu::RenderState, H) {
    let (rs, mut h) = window(gpu, Some(&fx.project_named(name)));
    common::until_stitched(&mut h);
    tab(&mut h, "Stitch");
    turn(&mut h, 90.0);
    common::until_shown(&mut h, &rs);
    (rs, h)
}

/// The viewer's middle, where the seam runs once the view is turned onto
/// it, moved `dy` points down.
fn seam_at(h: &H, dy: f32) -> egui::Pos2 {
    state(h).viewer_rect.expect("the viewer laid out").center() + egui::vec2(0.0, dy)
}

/// Whether the history holds one step more than `before`, labelled
/// [`SEAM_DRAG_STEP`], whose tune is `own` with lens B's angles changed
/// and nothing else.
fn turned_lens_b(h: &H, before: usize, own: &Tune) -> Result<(), String> {
    one_step(h, before, SEAM_DRAG_STEP)?;
    let now = camera(h).tune;
    if now.lenses[1].ypr_deg == own.lenses[1].ypr_deg {
        return Err(format!(
            "lens B's angles unchanged at {:?}",
            own.lenses[1].ypr_deg
        ));
    }
    let mut rest = now;
    rest.lenses[1].ypr_deg = own.lenses[1].ypr_deg;
    if rest != *own {
        return Err(format!(
            "more than lens B's angles changed: {now:?} from {own:?}"
        ));
    }
    Ok(())
}

/// Whether a seam drag ended unkept: no step since `before`, no tune
/// previewed, no seam drag up, and the stored tune `own`.
fn unkept(h: &H, before: usize, own: &Tune) -> Result<(), String> {
    if done(h) != before {
        return Err(format!(
            "{} steps after {before}: {:?}",
            done(h),
            doc(h).undo_label()
        ));
    }
    if let Some(t) = doc(h).tune_preview {
        return Err(format!("a tune preview left: {t:?}"));
    }
    if let Some(d) = &state(h).reframe.stitch.seam_drag {
        return Err(format!("a seam drag still up: {d:?}"));
    }
    if camera(h).tune != *own {
        return Err(format!("the tune {:?}, not {own:?}", camera(h).tune));
    }
    Ok(())
}

/// A seam drag held with Alt from `from` to `to` and not let go:
/// [`common::alt_drag`]'s events up to its release.
fn hold_alt_drag(h: &mut H, from: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=8 {
        h.hover_at(from + (to - from) * (k as f32 / 8.0));
        h.step();
    }
}

/// A held drag's release, and Alt let go, each with a step.
fn let_go(h: &mut H, at: egui::Pos2) {
    h.drop_at(at);
    h.step();
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
}

/// The Alt-drag along the seam (M3 plan 13.4), on `rolled()`: the view
/// turned onto a side seam, Alt held through a drag of 20 points down the
/// seam's line gives one step labelled `SEAM_DRAG_STEP`, lens B's angles
/// changed and nothing else of the tune. It is the Alt proof too: egui
/// holds `i.modifiers.alt` through kittest's drag from the
/// `ModifiersChanged` events alone. Control: the same drag without them,
/// a look drag, which turns the view and records no seam step (its own
/// "Reframe" key edit, undone after).
///
/// Then two held seam drags end unkept, each let go of before its
/// release: by Escape, which egui ends a drag on, and by Space, play,
/// whose `end_look` drops it; and an Alt drag down the seam and back
/// to its press, released there, keeps nothing either (the review's
/// T20: its turn solves to the identity only within rounding, which
/// `Rig::turned_tune` and the Ypr round trip left 6e-15° off and
/// recorded). After each, no new step, no tune previewed, no seam drag
/// up and lens B's angles the stored tune's. Control: the same held
/// drag released with neither key, given the same check (it records a
/// step).
#[test]
fn an_alt_drag_turns_lens_b_in_one_undo_step() {
    let _t = timed("an_alt_drag_turns_lens_b_in_one_undo_step");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::rolled(), "turns");
    let (from, to) = (seam_at(&h, -10.0), seam_at(&h, 10.0));

    // The Alt proof: the drag is the seam's.
    let (before, own, q) = (done(&h), camera(&h).tune, state(&h).view.q);
    common::alt_drag(&mut h, SeamDragKind::Turn, from, to, 8);
    h.step();
    if let Err(e) = turned_lens_b(&h, before, &own) {
        panic!("the Alt drag along the seam: {e}");
    }
    eprintln!(
        "the Alt drag: lens B's angles {:?} from {:?}; the view turned {:.4}°",
        camera(&h).tune.lenses[1].ypr_deg,
        own.lenses[1].ypr_deg,
        state(&h).view.q.angle_between(q).to_degrees()
    );

    // Control: no Alt, a look drag.
    let (before, own, q) = (done(&h), camera(&h).tune, state(&h).view.q);
    common::drag_line(&mut h, from, to, 8);
    for _ in 0..3 {
        h.step();
    }
    let looked = state(&h).view.q.angle_between(q).to_degrees();
    eprintln!("the drag without Alt turned the view {looked:.3}°");
    assert!(looked > 1.0, "the look drag turned the view {looked}°");
    let why = must_fail(
        "a drag without Alt given the seam drag's check",
        turned_lens_b(&h, before, &own),
    );
    eprintln!("without Alt: {why}");
    // The look drag's own key edit undone, the seam back under the press.
    while done(&h) > before {
        let at = done(&h);
        h.state_mut().state.undo();
        until(&mut h, "the look drag undone", |h| done(h) < at);
    }
    for _ in 0..3 {
        h.step();
    }
    assert!(
        state(&h).view.q.angle_between(q).to_degrees() < 1e-6,
        "the view back on the seam"
    );

    // Held, then let go of by Escape before the release.
    let (before, own) = (done(&h), camera(&h).tune);
    hold_alt_drag(&mut h, from, to);
    assert!(
        state(&h).reframe.stitch.seam_drag.is_some(),
        "a seam drag up"
    );
    assert!(doc(&h).tune_preview.is_some(), "the drag previewed");
    h.key_press(Key::Escape);
    h.step();
    let_go(&mut h, to);
    if let Err(e) = unkept(&h, before, &own) {
        panic!("a seam drag let go of by Escape: {e}");
    }

    // Held, then let go of by play.
    hold_alt_drag(&mut h, from, to);
    assert!(
        state(&h).reframe.stitch.seam_drag.is_some(),
        "a seam drag up"
    );
    h.key_press(Key::Space);
    h.step();
    let_go(&mut h, to);
    if let Err(e) = unkept(&h, before, &own) {
        panic!("a seam drag let go of by play: {e}");
    }
    h.key_press(Key::Space);
    until(&mut h, "paused", |h| {
        !state(h).snapshot.want_play && state(h).snapshot.state == PlayState::Paused
    });
    if let Err(e) = unkept(&h, before, &own) {
        panic!("a seam drag let go of by play, once paused: {e}");
    }

    // Down the seam and back to the press, released there.
    alt_drag_via(&mut h, from, to, from);
    if let Err(e) = unkept(&h, before, &own) {
        panic!(
            "a seam drag back to its press: {e}; lens B's angles {:?}",
            camera(&h).tune.lenses[1].ypr_deg
        );
    }

    // Control: held, then released with neither key.
    hold_alt_drag(&mut h, from, to);
    let_go(&mut h, to);
    let why = must_fail(
        "a held seam drag released given the unkept check",
        unkept(&h, before, &own),
    );
    eprintln!("released: {why}");
    finish(h);
}

/// The rig direction under `pos` as the app makes it: the viewer's frame
/// point through the shown view's output frame ([`viewer::frame_point`]),
/// unprojected by its lens and turned by its orientation, the view's q.
fn dir_at(h: &H, pos: egui::Pos2) -> DVec3 {
    let s = state(h);
    let view = s.shown.as_ref().expect("a frame shown").view;
    let vp = viewer::viewport(s.viewer_rect.expect("the viewer laid out"), &h.ctx);
    let p = viewer::frame_point(pos, &vp, h.ctx.pixels_per_point(), &view);
    (view.orientation * view.lens.unproject(p)).normalize()
}

/// Where in the window the shown view puts the rig direction `d`, in
/// points: [`dir_at`]'s inverse.
fn pos_of(h: &H, d: DVec3) -> egui::Pos2 {
    let s = state(h);
    let view = s.shown.as_ref().expect("a frame shown").view;
    let vp = viewer::viewport(s.viewer_rect.expect("the viewer laid out"), &h.ctx);
    let px = view
        .pixel_of(viewer::physical(&vp), d)
        .expect("a direction the view shows");
    let ppp = f64::from(h.ctx.pixels_per_point());
    egui::pos2(
        ((px.x + f64::from(vp.left_px)) / ppp) as f32,
        ((px.y + f64::from(vp.top_px)) / ppp) as f32,
    )
}

/// How far, in the viewer's pixels, lens B's texel under `at` under
/// `rig` lies from `texel`: the distance in lens B's texels over the
/// texels a viewer pixel spans there under `rig` (the mean of a pixel's
/// step across and down).
fn off_in_pixels(h: &H, rig: &Rig, at: egui::Pos2, texel: glam::DVec2) -> Result<f64, String> {
    let ppp = h.ctx.pixels_per_point();
    let under = |p: egui::Pos2| rig.texel(1, dir_at(h, p)).ok_or("lens B doesn't see it");
    let here = under(at)?;
    let across = (under(at + egui::vec2(1.0 / ppp, 0.0))? - here).length();
    let down = (under(at + egui::vec2(0.0, 1.0 / ppp))? - here).length();
    let px = (here - texel).length() / ((across + down) / 2.0);
    eprintln!(
        "lens B's texel {here:?} against {texel:?}: {:.4} texels, {:.4} viewer pixels ({:.4} \
         texels a pixel)",
        (here - texel).length(),
        px,
        (across + down) / 2.0
    );
    if px <= 0.5 {
        Ok(px)
    } else {
        Err(format!("{px:.4} viewer pixels off, past 0.5"))
    }
}

/// The seam drag keeps lens B's point under the cursor (M3 plan 13.4;
/// 22.1's "within 0.5 px"), on `near()`, where q is 0.2 m⁻¹: after an Alt
/// drag of 20 points down the seam's line, lens B's texel under the
/// cursor under the end rig is within 0.5 of the viewer's pixels of its
/// texel under the press under the start rig. It holds the turn's sign
/// and size, not `fine_tune::turned`'s second pass: `near()` reads its
/// translation as stored, so lens B's centre stays put as it turns, and
/// the first pass alone is about 0.01 texels off at q 0.2, well within
/// the bound (the review's T10; the app's lib test
/// `the_second_pass_keeps_the_point_where_the_centre_stays` holds the
/// second pass). Control: the same distance read against the start rig
/// at the release point, which the cursor moved 20 points from.
#[test]
fn an_alt_drag_keeps_its_point_under_the_cursor() {
    let _t = timed("an_alt_drag_keeps_its_point_under_the_cursor");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::near(), "keeps");
    let (from, to) = (seam_at(&h, -10.0), seam_at(&h, 10.0));
    let (start, _) = doc(&h).rig.expect("a rig");
    let pressed = start
        .texel(1, dir_at(&h, from))
        .expect("lens B sees the press");
    let (before, own) = (done(&h), camera(&h).tune);
    common::alt_drag(&mut h, SeamDragKind::Turn, from, to, 8);
    h.step();
    turned_lens_b(&h, before, &own).unwrap();
    let (end, _) = doc(&h).rig.expect("a rig");
    eprintln!(
        "lens B's angles {:?} from {:?}",
        camera(&h).tune.lenses[1].ypr_deg,
        own.lenses[1].ypr_deg
    );
    if let Err(e) = off_in_pixels(&h, &end, to, pressed) {
        panic!("the point under the cursor: {e}");
    }
    let why = must_fail(
        "the start rig's texel at the release",
        off_in_pixels(&h, &start, to, pressed),
    );
    eprintln!("the start rig: {why}");
    finish(h);
}

/// The doc's rig's reading of the shown frames, on the CPU reference (4.1
/// rule 2): `fx`'s file's two lenses at the shown key's pts, decoded by
/// the test in software off the window's thread; `strips` at the rig's
/// tier, `bin_shifts` and `reading::read` under the doc's source, with
/// its gains at the frame's time.
fn cpu_reading(h: &H, fx: &common::TuneFixture) -> Reading {
    let key = state(h).shown.clone().expect("a frame shown");
    let (rig, _) = doc(h).rig.expect("a rig");
    let source = camera(h);
    let mut sides = [0; 2];
    for lens in rig.lenses {
        sides[lens.track] = lens.side;
    }
    let path = fx.f.files.master.as_path();
    let (tracks, pts) = (fx.tracks, key.frames.map(|f| f.pts));
    let gains = source.gains.at(key.frames[0].time);
    elsewhere(|| {
        let frames = [0, 1].map(|k| {
            let request = VideoRequest {
                stream: Some(tracks[k]),
                ..VideoRequest::default()
            };
            let mut d = FfmpegBackend::new().open_video(path, &request).unwrap();
            let stop = StopToken::never();
            loop {
                match d.next_frame(&stop).unwrap() {
                    NextFrame::Frame(f) if f.pts == pts[k] => return f,
                    NextFrame::Frame(_) => {}
                    _ => panic!("track {k} ended before pts {}", pts[k]),
                }
            }
        });
        let spec = tier_for(&rig).spec();
        let strips = seam::strips(&rig, [&*frames[0], &*frames[1]], &spec).unwrap();
        let cal = source.calibration.calibration();
        let built = RigBuild {
            calibration: &cal,
            geometry: &source.geometry,
            tune: &source.tune,
            front_track: source.front_track,
            sides,
        };
        seam::read(&bin_shifts(&strips, &spec), &spec, &built, gains)
    })
}

/// Whether `now` reads a smaller |c0| and a smaller misregistration than
/// `was`.
fn shrank(now: &Reading, was: &Reading) -> Result<(), String> {
    let (c0, c0_was) = (now.terms_deg[5].abs(), was.terms_deg[5].abs());
    let (px, px_was) = (now.misregistration_px, was.misregistration_px);
    if c0 < c0_was && px < px_was {
        Ok(())
    } else {
        Err(format!(
            "|c0| {c0:.4}° from {c0_was:.4}°, misregistration {px:.3} px from {px_was:.3} px"
        ))
    }
}

/// An Alt drag along the seam's line from `from` to `to` by way of `via`
/// (a drag of a few pixels starts only past egui's click distance), each
/// move a step, Alt let go after.
fn alt_drag_via(h: &mut H, from: egui::Pos2, via: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=4 {
        h.hover_at(from + (via - from) * (k as f32 / 4.0));
        h.step();
    }
    for k in 1..=4 {
        h.hover_at(via + (to - via) * (k as f32 / 4.0));
        h.step();
    }
    let_go(h, to);
}

/// The seam drag shrinks a planted roll's signature (22.1's done-when),
/// on `rolled()`, lens B rolled +0.5°: a drag along the seam's line by
/// the viewer's pixels of −0.5° at the seam (the rig direction under the
/// viewer's middle turned 0.5° about the seam's normal, the way
/// `Rig::turned_tune` reads as lens B's roll falling by 0.5°) gives a CPU
/// reading of the doc's rig with |c0| and the misregistration both
/// smaller than before. Control: undone, the same drag the other way,
/// given the same check (both grow).
#[test]
fn an_alt_drag_shrinks_the_signature() {
    let _t = timed("an_alt_drag_shrinks_the_signature");
    let fx = common::rolled();
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, fx, "shrinks");
    let was = cpu_reading(&h, fx);
    let (start, _) = doc(&h).rig.expect("a rig");
    eprintln!("before: {}; {:?}", was.line(), was.hint_line());
    let from = seam_at(&h, 0.0);
    let d0 = dir_at(&h, from);
    eprintln!(
        "the press {:.4}° off the seam's plane",
        d0.z.asin().to_degrees()
    );
    let source = camera(&h);
    let cal = source.calibration.calibration();
    // The turn about the seam's normal that lowers lens B's roll.
    let rolled_by = |deg: f64| {
        let turn = DQuat::from_axis_angle(DVec3::Z, deg.to_radians());
        let t = Rig::turned_tune(
            &cal,
            &source.geometry,
            &source.tune,
            source.front_track,
            1,
            turn,
        )
        .unwrap();
        t.lenses[1].ypr_deg[2] - source.tune.lenses[1].ypr_deg[2]
    };
    let sign = if rolled_by(0.5) < 0.0 { 1.0 } else { -1.0 };
    eprintln!(
        "a turn of {:+.1}° about the normal rolls lens B {:+.4}°",
        sign * 0.5,
        rolled_by(sign * 0.5)
    );
    let to = |deg: f64| pos_of(&h, DQuat::from_axis_angle(DVec3::Z, deg.to_radians()) * d0);
    let (down, up) = (to(sign * 0.5), to(-sign * 0.5));
    eprintln!("the drag from {from:?} to {down:?}");
    let before = done(&h);
    alt_drag_via(&mut h, from, from + egui::vec2(0.0, 12.0), down);
    one_step(&h, before, SEAM_DRAG_STEP).unwrap();
    let now = cpu_reading(&h, fx);
    eprintln!(
        "lens B's angles {:?}; after: {}; {:?}",
        camera(&h).tune.lenses[1].ypr_deg,
        now.line(),
        now.hint_line()
    );
    if let Err(e) = shrank(&now, &was) {
        panic!("the drag of -0.5° at the seam: {e}");
    }

    // Control: the other way, from the stored tune.
    h.state_mut().state.undo();
    until(&mut h, "the drag undone", |h| done(h) == before);
    until(&mut h, "the start's rig", |h| {
        doc(h).rig.is_some_and(|(r, _)| r == start)
    });
    alt_drag_via(&mut h, from, from + egui::vec2(0.0, -12.0), up);
    one_step(&h, before, SEAM_DRAG_STEP).unwrap();
    let other = cpu_reading(&h, fx);
    eprintln!("the other way: {}; {:?}", other.line(), other.hint_line());
    let why = must_fail("the drag the other way", shrank(&other, &was));
    eprintln!("the other way: {why}");
    finish(h);
}

/// Whether the history holds one step more than `before`, labelled
/// [`DISTANCE_DRAG_STEP`], whose tune is `own` with q raised by `dq` m⁻¹
/// (± 0.005) and nothing else changed.
fn raised_q(h: &H, before: usize, own: &Tune, dq: f64) -> Result<(), String> {
    one_step(h, before, DISTANCE_DRAG_STEP)?;
    let now = camera(h).tune;
    let got = now.q_per_m - own.q_per_m;
    if (got - dq).abs() > 0.005 {
        return Err(format!(
            "q {:.4} from {:.4}: up {got:.4}, for {dq}",
            now.q_per_m, own.q_per_m
        ));
    }
    let rest = Tune {
        q_per_m: own.q_per_m,
        ..now
    };
    if rest != *own {
        return Err(format!("more than q changed: {now:?} from {own:?}"));
    }
    Ok(())
}

/// The q drag (M3 plan 13.4: Shift+Alt with a vertical drag), on
/// `near()`, stitched at q 0.2 m⁻¹: Shift+Alt held through a drag 40
/// points up from the seam gives one step labelled `DISTANCE_DRAG_STEP`,
/// q up by 40 × `Q_PER_POINT` = 0.2 m⁻¹ (± 0.005), lens B's angles and
/// the rest of the tune unchanged. Control: Alt alone on the same drag, a
/// turn, given the same check (q unchanged); undone after. Then the
/// clamp: drags from the viewer's foot on the seam's line to the window's
/// top, each one step, until q reaches `bounds::Q_PER_M`'s 3.34, where
/// the last ends exactly.
#[test]
fn a_shift_alt_drag_sets_the_distance_in_one_undo_step() {
    let _t = timed("a_shift_alt_drag_sets_the_distance_in_one_undo_step");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::near(), "distance");
    let (from, to) = (seam_at(&h, 20.0), seam_at(&h, -20.0));
    let dq = f64::from(from.y - to.y) * Q_PER_POINT;
    let (before, own) = (done(&h), camera(&h).tune);
    assert_eq!(own.q_per_m, common::NEAR_Q);
    common::alt_drag(&mut h, SeamDragKind::Distance, from, to, 8);
    h.step();
    if let Err(e) = raised_q(&h, before, &own, dq) {
        panic!("Shift+Alt 40 points up: {e}");
    }
    eprintln!(
        "Shift+Alt 40 points up: q {} from {}",
        camera(&h).tune.q_per_m,
        own.q_per_m
    );

    // Control: Alt alone, a turn of lens B.
    let (before, own) = (done(&h), camera(&h).tune);
    common::alt_drag(&mut h, SeamDragKind::Turn, from, to, 8);
    h.step();
    let why = must_fail("Alt alone on the q drag", raised_q(&h, before, &own, dq));
    eprintln!("Alt alone: {why}");
    h.state_mut().state.undo();
    until(&mut h, "the turn undone", |h| {
        done(h) == before && camera(h).tune == own
    });

    // The clamp, from the viewer's foot to the window's top.
    let viewer = state(&h).viewer_rect.expect("the viewer laid out");
    let (foot, top) = (
        egui::pos2(from.x, viewer.bottom() - 4.0),
        egui::pos2(from.x, 4.0),
    );
    let hi = bounds::Q_PER_M.1;
    for n in 1.. {
        assert!(
            n <= 4,
            "q {} after {} drags",
            camera(&h).tune.q_per_m,
            n - 1
        );
        let (before, own) = (done(&h), camera(&h).tune);
        common::alt_drag(&mut h, SeamDragKind::Distance, foot, top, 16);
        h.step();
        let q = camera(&h).tune.q_per_m;
        eprintln!(
            "drag {n}, {} points up: q {q} from {}",
            foot.y - top.y,
            own.q_per_m
        );
        let want = (own.q_per_m + f64::from(foot.y - top.y) * Q_PER_POINT).min(hi);
        if let Err(e) = raised_q(&h, before, &own, want - own.q_per_m) {
            panic!("drag {n}: {e}");
        }
        if want >= hi {
            assert_eq!(q, hi, "the last drag ends at the bound exactly");
            break;
        }
    }
    finish(h);
}

/// Whether a drag turned the view more than 1° from `q` and was no seam
/// drag: the stored tune `own`, and no step labelled [`SEAM_DRAG_STEP`]
/// since `before` (a look drag released while paused is the keys' own
/// "Reframe" edit).
fn looked(h: &H, before: usize, own: &Tune, q: DQuat) -> Result<(), String> {
    if camera(h).tune != *own {
        return Err(format!("the tune {:?}, not {own:?}", camera(h).tune));
    }
    if done(h) > before && doc(h).undo_label().as_deref() == Some(SEAM_DRAG_STEP) {
        return Err(format!("a step labelled {SEAM_DRAG_STEP:?}"));
    }
    let turned = state(h).view.q.angle_between(q).to_degrees();
    if turned > 1.0 {
        Ok(())
    } else {
        Err(format!("the view turned {turned:.4}°"))
    }
}

/// An Alt press away from the seam is the look drag (M3 plan 13.4's
/// "near the seam"), on `rolled()`: Alt held through a drag 20 points
/// down from the rig direction 30° off the seam's plane turns the view
/// and records no seam step, the tune as stored. Control: undone, the
/// same drag from the seam's line, a seam drag, given the same check.
#[test]
fn an_alt_drag_away_from_the_seam_turns_the_view() {
    let _t = timed("an_alt_drag_away_from_the_seam_turns_the_view");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::rolled(), "away");
    let middle = seam_at(&h, 0.0);
    let ahead = dir_at(&h, middle);
    let off = 30f64.to_radians();
    let away = pos_of(&h, (ahead * off.cos() + DVec3::Z * off.sin()).normalize());
    let d = dir_at(&h, away);
    eprintln!(
        "the press at {away:?}, {:.3}° off the seam's plane",
        d.z.asin().to_degrees()
    );
    let (before, own, q) = (done(&h), camera(&h).tune, state(&h).view.q);
    common::alt_drag(
        &mut h,
        SeamDragKind::Turn,
        away,
        away + egui::vec2(0.0, 20.0),
        8,
    );
    for _ in 0..3 {
        h.step();
    }
    if let Err(e) = looked(&h, before, &own, q) {
        panic!("an Alt drag 30° off the seam: {e}");
    }
    eprintln!(
        "30° off: the view turned {:.3}°, {} steps after {before} ({:?})",
        state(&h).view.q.angle_between(q).to_degrees(),
        done(&h),
        doc(&h).undo_label()
    );
    while done(&h) > before {
        let at = done(&h);
        h.state_mut().state.undo();
        until(&mut h, "the look drag undone", |h| done(h) < at);
    }
    for _ in 0..3 {
        h.step();
    }

    // Control: the same drag from the seam.
    common::alt_drag(
        &mut h,
        SeamDragKind::Turn,
        middle,
        middle + egui::vec2(0.0, 20.0),
        8,
    );
    for _ in 0..3 {
        h.step();
    }
    let why = must_fail("the same drag at the seam", looked(&h, before, &own, q));
    eprintln!("at the seam: {why}");
    finish(h);
}

// M3.13's fix round (the review's T3): a seam drag pressed while a change
// of the view waits for its commit, and the view held while it is up.

/// The labels of the history's steps done since `from`, oldest first.
fn labels_since(h: &H, from: usize) -> Vec<String> {
    let history = &doc(h).history;
    history.steps()[from..history.cursor()]
        .iter()
        .map(|s| s.label.clone())
        .collect()
}

/// Whether the steps since `before` are the key edits of the change of
/// the view under way at the press (a zoom's or a projection switch's),
/// "Reframe", then the seam drag's, [`SEAM_DRAG_STEP`], and nothing after,
/// the tune `own` with lens B's angles changed and nothing else.
fn kept_then_turned(h: &H, before: usize, own: &Tune) -> Result<(), String> {
    let labels = labels_since(h, before);
    if labels != ["Reframe", SEAM_DRAG_STEP] {
        return Err(format!(
            "the steps since are {labels:?}, not [\"Reframe\", {SEAM_DRAG_STEP:?}]; lens B's \
             angles {:?}",
            camera(h).tune.lenses[1].ypr_deg
        ));
    }
    let now = camera(h).tune;
    let mut rest = now;
    rest.lenses[1].ypr_deg = own.lenses[1].ypr_deg;
    if now.lenses[1].ypr_deg == own.lenses[1].ypr_deg || rest != *own {
        return Err(format!("the tune {now:?} from {own:?}"));
    }
    Ok(())
}

/// The history undone back to `before` steps, one at a time, then the
/// keyed view and the tune `own` waited for.
fn undo_to_keyed(h: &mut H, before: usize, own: &Tune) {
    while done(h) > before {
        let at = done(h);
        h.state_mut().state.undo();
        until(h, "a step undone", |h| done(h) < at);
    }
    until(h, "the keyed view back", |h| {
        state(h).reframe.look == Look::Keyed && camera(h).tune == *own
    });
}

/// The press of an Alt drag at `from` and its moves towards `to`, held
/// until twice `reframe::SETTLE` has passed since `since` (the pass that
/// took a zoom), not let go: Alt, the press and a first move of 12
/// points (past egui's click distance, so that the drag starts at once),
/// then moves of the rest of the way, each a step and a pause of 50 ms.
/// Whether the look was still a change under way in the pass before the
/// seam drag came up, as the case needs: the press came while the zoom
/// waited for its commit.
fn held_past_settle(h: &mut H, from: egui::Pos2, to: egui::Pos2, since: Instant) -> bool {
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    h.drag_at(from);
    h.step();
    let mut editing = matches!(state(h).reframe.look, Look::Editing { .. });
    let first = from + egui::vec2(0.0, 12.0);
    h.hover_at(first);
    h.step();
    let mut pressed_editing = None;
    if state(h).reframe.stitch.seam_drag.is_some() {
        pressed_editing = Some(editing);
    }
    let mut k = 0.0;
    while since.elapsed() < SETTLE * 2 {
        editing = matches!(state(h).reframe.look, Look::Editing { .. });
        k = (k + 0.1f32).min(1.0);
        h.hover_at(first + (to - first) * k);
        h.step();
        if pressed_editing.is_none() && state(h).reframe.stitch.seam_drag.is_some() {
            pressed_editing = Some(editing);
        }
        common::pace(Duration::from_millis(50));
    }
    eprintln!(
        "held {:.0} ms past the zoom; the look a change under way before the press: \
         {pressed_editing:?}; a seam drag up {}",
        since.elapsed().as_secs_f64() * 1e3,
        state(h).reframe.stitch.seam_drag.is_some()
    );
    pressed_editing == Some(true)
}

/// The view's orientation, field of view, projection and morph.
fn view_of(h: &H) -> (DQuat, f64, f64, bool) {
    let v = &state(h).view;
    (v.q, v.lens.hfov, v.lens.morph, v.animating())
}

/// A wheel's scroll up and a pinch over the viewer at `at`, and the view
/// keys R, +, −, 2 and =, each followed by a step. The scroll is 6
/// points, which egui takes whole in its pass where a scroll of 8 or
/// more is spread over the passes after.
fn view_inputs(h: &mut H, at: egui::Pos2) {
    h.hover_at(at);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 6.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::ALT,
    });
    h.step();
    h.event(egui::Event::Zoom(0.5));
    h.step();
    for key in [Key::R, Key::Plus, Key::Minus, Key::Num2, Key::Equals] {
        h.key_press(key);
        h.step();
    }
    h.step();
}

/// The passes a projection switch takes on the window's 1/60 s clock,
/// `view::MORPH_SECONDS` of the harness's time (the switch runs on
/// egui's input time, which a kittest steps by 1/60 s a pass).
fn switch_passes() -> usize {
    (MORPH_SECONDS * 60.0).ceil() as usize
}

/// A projection switch, `2` (to the fisheye, its heading and pitch kept,
/// so the side seam stays the viewer's middle line), and an Alt drag
/// pressed on the seam at `from` while it is under way: Alt, the press
/// and a first move of 12 points, a pass each, the press three passes
/// into the switch's [`switch_passes`]. Then moves of the rest of the way
/// to `to`, a pass and 20 ms each, held for twice the switch's passes and
/// past twice `reframe::SETTLE` since the press, not let go. The view the
/// pass the seam drag came up left ([`view_of`]), if the switch was under
/// way in the pass before it; else why not.
fn pressed_mid_switch(
    h: &mut H,
    from: egui::Pos2,
    to: egui::Pos2,
) -> Result<(DQuat, f64, f64, bool), String> {
    h.key_press(Key::Num2);
    h.step();
    let mut switching = state(h).view.animating();
    if !switching {
        return Err(format!("no switch under way after 2: {:?}", state(h).view));
    }
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::ALT));
    h.step();
    h.drag_at(from);
    h.step();
    let first = from + egui::vec2(0.0, 12.0);
    let mut pressed = None;
    for k in 0..3 {
        switching = state(h).view.animating();
        h.hover_at(first + (to - first) * (k as f32 / 8.0));
        h.step();
        if state(h).reframe.stitch.seam_drag.is_some() {
            pressed = Some((switching, view_of(h)));
            break;
        }
    }
    let Some((switching, at_press)) = pressed else {
        return Err("no seam drag up after the press".into());
    };
    if !switching {
        return Err(format!(
            "the switch ended before the press: the view {at_press:?}"
        ));
    }
    let began = Instant::now();
    let mut k = 0;
    while k < 2 * switch_passes() || began.elapsed() < SETTLE * 2 {
        k += 1;
        h.hover_at(first + (to - first) * (k as f32 / 8.0).min(1.0));
        h.step();
        common::pace(Duration::from_millis(20));
    }
    eprintln!(
        "pressed mid-switch, the view {at_press:?}; held {k} passes, {:.0} ms; a seam drag up {}",
        began.elapsed().as_secs_f64() * 1e3,
        state(h).reframe.stitch.seam_drag.is_some()
    );
    Ok(at_press)
}

/// A held seam drag's release and its aftermath: [`let_go`], then
/// passes 50 ms apart until twice `reframe::SETTLE` has passed, by which
/// a change of the view held through the drag would have been kept.
fn let_go_and_settle(h: &mut H, at: egui::Pos2) {
    let_go(h, at);
    let released = Instant::now();
    while released.elapsed() < SETTLE * 2 {
        h.step();
        common::pace(Duration::from_millis(50));
    }
}

/// Whether the view is still `was` ([`view_of`]).
fn held_still(h: &H, was: (DQuat, f64, f64, bool)) -> Result<(), String> {
    let now = view_of(h);
    if now == was {
        Ok(())
    } else {
        Err(format!("the view {now:?}, from {was:?}"))
    }
}

/// Whether the view is `was` ([`view_of`]) to 1e-9 rad in orientation
/// and field of view and 1e-9 in morph, not switching as it wasn't: as
/// the press left it, once its commit has sent it through the keys, which
/// give it back to the last bit (a pass after the press, 1.990244218110861
/// rad came back as 1.9902442181108613).
fn held_near(h: &H, was: (DQuat, f64, f64, bool)) -> Result<(), String> {
    let now = view_of(h);
    let turned = spherecut_sphere::rotation_angle(now.0, was.0);
    if turned <= 1e-9
        && (now.1 - was.1).abs() <= 1e-9
        && (now.2 - was.2).abs() <= 1e-9
        && now.3 == was.3
    {
        Ok(())
    } else {
        Err(format!(
            "the view {now:?}, from {was:?}: turned {turned:.3e} rad"
        ))
    }
}

/// A seam drag pressed while a zoom waits for its commit (M3 plan 13.4's
/// one step a drag; the review's T3), on `rolled()`, its output flat:
/// "+" zooms, and an Alt drag pressed on the seam before
/// `reframe::SETTLE` has passed and held past it gives two steps, the
/// zoom's key edits, "Reframe", then [`SEAM_DRAG_STEP`], lens B turned;
/// and while the drag is held a wheel's scroll, a pinch and the view keys
/// R, +, −, 2 and = leave the view as it was and the drag up
/// (`AppState::view_held`). Then a projection switch, "2", with an Alt
/// drag pressed on the seam three passes into its quarter second (the
/// drag group's review): the press stops the switch where it is, the
/// view holds still from the press through twice the switch's passes
/// (to the last bit the keys give it back by),
/// and the steps once twice `SETTLE` has passed after the release are
/// the switch's key edits, "Reframe", then [`SEAM_DRAG_STEP`], none
/// after. Controls: the same zoom and drag under
/// `Controls::seam_drag_unsettled`, the press keeping no change under
/// way and its commit not held, given the two-step check (the zoom
/// commits mid-drag, the drag is let go unkept); the same switch and
/// drag under `Controls::seam_drag_switching`, the switch left running
/// at the press, given the same held check and the two-step check (the view
/// goes on to the fisheye through the drag, and a second "Reframe"
/// follows its step); and the same scroll, pinch and keys with no seam
/// drag up, given the held check.
#[test]
fn an_alt_drag_keeps_a_zoom_under_way_and_holds_the_view() {
    let _t = timed("an_alt_drag_keeps_a_zoom_under_way_and_holds_the_view");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::rolled(), "zoom-then-drag");
    let (from, to) = (seam_at(&h, -10.0), seam_at(&h, 10.0));

    // Control first: neither kept at the press nor held.
    h.state_mut().state.controls.seam_drag_unsettled = true;
    let (before, own) = (done(&h), camera(&h).tune);
    h.key_press(Key::Plus);
    h.step();
    let zoomed = Instant::now();
    assert!(
        matches!(state(&h).reframe.look, Look::Editing { .. }),
        "the zoom under way: {:?}",
        state(&h).reframe.look
    );
    assert!(
        held_past_settle(&mut h, from, to, zoomed),
        "the control's press came after the zoom's commit, not before it"
    );
    let_go(&mut h, to);
    let why = must_fail(
        "the drag after a zoom with the press keeping nothing",
        kept_then_turned(&h, before, &own),
    );
    eprintln!("unsettled: {why}");
    while done(&h) > before {
        let at = done(&h);
        h.state_mut().state.undo();
        until(&mut h, "the control undone", |h| done(h) < at);
    }
    h.state_mut().state.controls.seam_drag_unsettled = false;
    until(&mut h, "the keyed view back", |h| {
        state(h).reframe.look == Look::Keyed && camera(h).tune == own
    });

    // The zoom kept at the press; the view held through the drag.
    let (before, own) = (done(&h), camera(&h).tune);
    h.key_press(Key::Plus);
    h.step();
    let zoomed = Instant::now();
    assert!(
        matches!(state(&h).reframe.look, Look::Editing { .. }),
        "the zoom under way: {:?}",
        state(&h).reframe.look
    );
    assert!(
        held_past_settle(&mut h, from, to, zoomed),
        "the press came after the zoom's commit, not before it"
    );
    let was = view_of(&h);
    view_inputs(&mut h, to);
    if let Err(e) = held_still(&h, was) {
        panic!("the view through the drag: {e}");
    }
    assert!(
        state(&h).reframe.stitch.seam_drag.is_some(),
        "the seam drag still up after the scroll, the pinch and the keys"
    );
    let_go(&mut h, to);
    if let Err(e) = kept_then_turned(&h, before, &own) {
        panic!("a zoom, then an Alt drag: {e}");
    }
    eprintln!(
        "the steps since: {:?}; lens B's angles {:?}",
        labels_since(&h, before),
        camera(&h).tune.lenses[1].ypr_deg
    );

    // A projection switch under way at the press: stopped where it is,
    // kept as "Reframe" before the drag's step, and nothing after.
    undo_to_keyed(&mut h, before, &own);
    let (before, own) = (done(&h), camera(&h).tune);
    let at_press =
        pressed_mid_switch(&mut h, from, to).unwrap_or_else(|e| panic!("the switch: {e}"));
    if let Err(e) = held_near(&h, at_press) {
        panic!("the view through a drag pressed mid-switch: {e}");
    }
    let_go_and_settle(&mut h, to);
    if let Err(e) = kept_then_turned(&h, before, &own) {
        panic!("a projection switch, then an Alt drag: {e}");
    }
    eprintln!(
        "mid-switch, the steps since: {:?}; lens B's angles {:?}",
        labels_since(&h, before),
        camera(&h).tune.lenses[1].ypr_deg
    );

    // Control: the same, the switch left running at the press.
    undo_to_keyed(&mut h, before, &own);
    h.state_mut().state.controls.seam_drag_switching = true;
    let at_press = pressed_mid_switch(&mut h, from, to)
        .unwrap_or_else(|e| panic!("the control's switch: {e}"));
    let why = must_fail(
        "the view through the drag with the switch left running",
        held_near(&h, at_press),
    );
    eprintln!("the switch left running: {why}");
    let_go_and_settle(&mut h, to);
    let why = must_fail(
        "the steps with the switch left running",
        kept_then_turned(&h, before, &own),
    );
    eprintln!("the switch left running: {why}");
    h.state_mut().state.controls.seam_drag_switching = false;
    undo_to_keyed(&mut h, before, &own);

    // Control: the same inputs with no seam drag up.
    let was = view_of(&h);
    view_inputs(&mut h, to);
    let why = must_fail(
        "the scroll, the pinch and the keys with no seam drag up",
        held_still(&h, was),
    );
    eprintln!("no seam drag: {why}");
    finish(h);
}

/// The pane's last reading, as Measure seam answered it: none, or why it
/// couldn't measure, as an error.
fn reading(h: &H) -> Result<Reading, String> {
    match &state(h).reframe.stitch.reading {
        Some((_, Ok(r))) => Ok(r.clone()),
        Some((_, Err(words))) => Err(format!("Measure seam couldn't measure: {words}")),
        None => Err("no reading".into()),
    }
}

/// Measure seam pressed through the pane's button and waited on: the
/// reading, and the time from the press to its line in the pane.
fn measure(h: &mut H) -> (Reading, Duration) {
    let began = Instant::now();
    click(h, Role::Button, MEASURE_SEAM);
    common::until_fine_tune_answer(h, WAIT);
    let r = reading(h).unwrap();
    let line = r.line();
    until(h, "the reading's line shown", |h| {
        pane(h).query_by_label(&line).is_some()
    });
    let took = began.elapsed();
    eprintln!(
        "Measure seam: {line:?}, {:?}, from the press in {:.3} s",
        r.hint_line(),
        took.as_secs_f64()
    );
    (r, took)
}

/// Whether the pane shows `r`: its line and its hint line, each a label
/// of its own words.
fn shows_reading(h: &H, r: &Reading) -> Result<(), String> {
    let p = pane(h);
    for line in std::iter::once(r.line()).chain(r.hint_line()) {
        if p.query_by_label(&line).is_none() {
            return Err(format!("the pane doesn't show {line:?}"));
        }
    }
    Ok(())
}

/// Whether the reading whose line is `line` is gone: none kept, and no
/// label holds its line.
fn gone(h: &H, line: &str) -> Result<(), String> {
    if let Some((key, r)) = &state(h).reframe.stitch.reading {
        return Err(format!("a reading kept under {key:?}: {r:?}"));
    }
    if pane(h).query_by_label(line).is_some() {
        return Err(format!("the pane still shows {line:?}"));
    }
    Ok(())
}

/// Measure seam names a planted roll (M3 plan 13.4; 22.1), on `rolled()`,
/// lens B's roll 0.5° from the truth: the reading's c0 within 0.5° ±
/// 0.05°, its dominant term c0 and its line and hint line shown in the
/// pane in their own words, each brought inside the pane of the 960 ×
/// 600 window, the time from the press to the line and each step's
/// printed (the UI never waits: the strips are drawn and read back on a
/// worker). Controls: the tune set to the truth by one step, Measure seam
/// pressed again, given the same roll check; and the roll's hint line,
/// which the truth's reading doesn't give, given the same in-the-pane
/// check.
#[test]
fn measure_seam_reports_a_planted_roll() {
    let _t = timed("measure_seam_reports_a_planted_roll");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::rolled(), "measure");
    let near_roll = |r: &Reading| {
        let c0 = r.terms_deg[5];
        if (c0 - common::ROLLED_DEG).abs() <= 0.05 && r.dominant == Some(Dominant::C0) {
            Ok(())
        } else {
            Err(format!(
                "c0 {c0:.4}°, not {} ± 0.05°, dominant {:?}",
                common::ROLLED_DEG,
                r.dominant
            ))
        }
    };
    let (r, _) = measure(&mut h);
    if let Err(e) = near_roll(&r) {
        panic!("the planted roll: {e}");
    }
    shows_reading(&h, &r).unwrap();
    let hint = r.hint_line().expect("no hint for a roll");
    for words in [r.line(), hint.clone()] {
        words_in_view(&mut h, &words).unwrap();
    }

    // Control: the truth's tune, one step.
    let truth = truth_tune(&InsvSpec::rung3());
    let edits = [Edit::SetStitch {
        media: media(&h),
        tune: Some(truth),
        gains: None,
        profile: None,
    }];
    store(&mut h, &edits);
    let (r, _) = measure(&mut h);
    let why = must_fail("the truth's tune measured", near_roll(&r));
    eprintln!("the truth: {why}");
    let why = must_fail(
        "the roll's hint over the truth's reading",
        words_in_view(&mut h, &hint),
    );
    eprintln!("the truth's hint: {why}");
    finish(h);
}

/// Whether the button `label` is disabled, saying `words` as its
/// description, which its hover text gives it.
fn disabled_saying(h: &H, label: &str, words: &str) -> Result<(), String> {
    let b = h.get_by_role_and_label(Role::Button, label);
    let node = b.accesskit_node();
    match (node.is_disabled(), node.description()) {
        (true, Some(d)) if d == words => Ok(()),
        (off, d) => Err(format!("{label} disabled {off}, described {d:?}")),
    }
}

/// Whether the button `label` is enabled, with no description.
fn pressable(h: &H, label: &str) -> Result<(), String> {
    let b = h.get_by_role_and_label(Role::Button, label);
    let node = b.accesskit_node();
    match (node.is_disabled(), node.description()) {
        (false, None) => Ok(()),
        (off, d) => Err(format!("{label} disabled {off}, described {d:?}")),
    }
}

/// The button `label`'s description.
fn described(h: &H, label: &str) -> Option<String> {
    h.get_by_role_and_label(Role::Button, label)
        .accesskit_node()
        .description()
}

/// Whether the seam rows' button `label`, described `description`, is
/// described without naming the other button (M3.13's fix round, the
/// review's T19: Estimate distance's said "Measure seam needs…").
fn names_no_other(label: &str, description: Option<&str>) -> Result<(), String> {
    let other = [MEASURE_SEAM, ESTIMATE_DISTANCE]
        .into_iter()
        .find(|b| *b != label && description.is_some_and(|d| d.contains(b)));
    match other {
        None => Ok(()),
        Some(b) => Err(format!("{label}'s description {description:?} names {b}")),
    }
}

/// The steps of the window's 1/60 s clock a tooltip is waited for once
/// the pointer rests, in a window with no tooltip delay ([`hover_says`]):
/// a quarter second, for the pointer's last 0.1 s of moves to age out
/// (egui shows a tooltip only to a pointer at rest). A rest on the
/// disabled button with no tooltip open took 6; the clock is the
/// harness's, so the count is the same on any machine.
const TOOLTIP_STEPS: usize = 15;

/// Whether resting the pointer on the pane's control `label` of `role`
/// shows a tooltip that says `words`, as a person's pointer would: it
/// comes to the control's middle from 24 points left of it in three
/// moves a step apart (egui shows no tooltip to a pointer that clicked
/// more lately than it moved, and reads a move from three samples), and
/// the window steps until a label of `words` shows, for at most
/// [`TOOLTIP_STEPS`]. The window's tooltip delay is set to none first:
/// egui's 0.5 s, which the app keeps, is when a hover text shows, not
/// what it says, and waiting it out would cost 30 passes a rest. The
/// steps it took after the pointer stopped.
fn hover_says(h: &mut H, role: Role, label: &str, words: &str) -> Result<usize, String> {
    h.ctx.all_styles_mut(|s| s.interaction.tooltip_delay = 0.0);
    let at = h.get_by_role_and_label(role, label).rect().center();
    for left in [24.0, 12.0, 0.0] {
        h.hover_at(at - egui::vec2(left, 0.0));
        h.step();
    }
    for k in 1..=TOOLTIP_STEPS {
        h.step();
        if h.query_by_label(words).is_some() {
            return Ok(k);
        }
    }
    Err(format!(
        "the pointer resting on {label} for {TOOLTIP_STEPS} steps showed no {words:?}"
    ))
}

/// Measure seam says why it can't measure (M3 plan 13.4): with View ▸
/// Raw lenses on, the viewer shows the lenses and no stitched pair, and
/// the button is disabled with [`NEEDS_PAIR`] as its description and as
/// the tooltip a pointer resting on it shows; off, it is enabled. So is
/// Estimate distance, by the same rule, and neither's words name the
/// other button (M3.13's fix round, the review's T19). Controls: the
/// stitched window, before Raw lenses, given the disabled checks and
/// Measure seam's tooltip check, its enabled button having no hover text;
/// Estimate distance described as it was before the fix round ("Measure
/// seam needs the pair stitched in the viewer"), given the naming check.
#[test]
fn measure_seam_says_why_it_cannot_measure() {
    let _t = timed("measure_seam_says_why_it_cannot_measure");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::rolled(), "why");
    into_view(&mut h, Role::Button, MEASURE_SEAM);
    for button in [MEASURE_SEAM, ESTIMATE_DISTANCE] {
        let why = must_fail(
            &format!("the stitched window's {button}"),
            disabled_saying(&h, button, NEEDS_PAIR),
        );
        eprintln!("stitched: {why}");
    }
    let began = Instant::now();
    let why = must_fail(
        "the stitched window's tooltip",
        hover_says(&mut h, Role::Button, MEASURE_SEAM, NEEDS_PAIR),
    );
    eprintln!("stitched: {why}, in {:.3} s", began.elapsed().as_secs_f64());
    // The pointer off the button, so that its tooltip is the next rest's.
    let away = seam_at(&h, 0.0);
    h.hover_at(away);
    h.step();
    h.state_mut().state.raw_lenses = true;
    until(&mut h, "Measure seam disabled under Raw lenses", |h| {
        disabled_saying(h, MEASURE_SEAM, NEEDS_PAIR).is_ok()
    });
    disabled_saying(&h, ESTIMATE_DISTANCE, NEEDS_PAIR).unwrap();
    for button in [MEASURE_SEAM, ESTIMATE_DISTANCE] {
        names_no_other(button, described(&h, button).as_deref()).unwrap();
    }
    let why = must_fail(
        "Estimate distance described as before the fix round",
        names_no_other(
            ESTIMATE_DISTANCE,
            Some("Measure seam needs the pair stitched in the viewer"),
        ),
    );
    eprintln!("as before: {why}");
    for button in [MEASURE_SEAM, ESTIMATE_DISTANCE] {
        into_view(&mut h, Role::Button, button);
        let began = Instant::now();
        let steps = hover_says(&mut h, Role::Button, button, NEEDS_PAIR).unwrap();
        eprintln!(
            "raw lenses: {button} disabled, described {NEEDS_PAIR:?}, its tooltip shown \
             {steps} steps after the pointer stopped, in {:.3} s",
            began.elapsed().as_secs_f64()
        );
        // The pointer off the button and its tooltip gone, so that the
        // next tooltip is the next rest's.
        h.hover_at(away);
        until(&mut h, "the tooltip gone", |h| {
            h.query_by_label(NEEDS_PAIR).is_none()
        });
    }
    h.state_mut().state.raw_lenses = false;
    until(&mut h, "Measure seam enabled again", |h| {
        !h.get_by_role_and_label(Role::Button, MEASURE_SEAM)
            .accesskit_node()
            .is_disabled()
    });
    finish(h);
}

/// A reading holds only for what it was taken of (M3 plan 13.4): on
/// `rolled()`, a reading shown, then lens B's yaw set by one step (the
/// rig's revision moves): the reading gone; measured again, then a step
/// of the transport (the frames on screen move): gone. Control: a
/// reading, then the seam view changed by the pane's radio, which moves
/// neither the rig nor the frames, given the "gone" check.
#[test]
fn a_reading_is_dropped_when_its_frame_or_tune_changes() {
    let _t = timed("a_reading_is_dropped_when_its_frame_or_tune_changes");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::rolled(), "dropped");

    // A lens number set.
    let (r, _) = measure(&mut h);
    shows_reading(&h, &r).unwrap();
    let mut tune = camera(&h).tune;
    tune.lenses[1].ypr_deg[0] += 0.2;
    let edits = [Edit::SetStitch {
        media: media(&h),
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    store(&mut h, &edits);
    let line = r.line();
    until(&mut h, "the reading dropped after a tune change", |h| {
        gone(h, &line).is_ok()
    });

    // A step of the transport.
    let (r, _) = measure(&mut h);
    let at = state(&h).frame_time();
    h.state_mut().state.step(1);
    let line = r.line();
    until(&mut h, "the reading dropped after a step", |h| {
        state(h).frame_time() != at && gone(h, &line).is_ok()
    });
    eprintln!("stepped from {at:?} to {:?}", state(&h).frame_time());

    // Control: the seam view changed.
    let (r, _) = measure(&mut h);
    let line = r.line();
    click(&mut h, Role::RadioButton, SEAM_VIEWS[1].1);
    until(&mut h, "the seam view changed", |h| {
        state(h).reframe.stitch.seam == SEAM_VIEWS[1].0
    });
    for _ in 0..3 {
        h.step();
    }
    let why = must_fail("the seam view changed", gone(&h, &line));
    eprintln!("the seam view: {why}");
    finish(h);
}

/// The height, in points, of everything the pane holds, from its first
/// node's top to its last node's foot, of the nodes that have bounds:
/// their rects scroll together.
fn content_height(h: &H) -> f64 {
    let (mut top, mut foot) = (f64::MAX, f64::MIN);
    for n in pane(h).query_all(By::new().predicate(|_| true)) {
        if let Some(r) = n.accesskit_node().bounding_box() {
            top = top.min(r.y0);
            foot = foot.max(r.y1);
        }
    }
    foot - top
}

/// The pane's line that holds Estimate distance's line `said`.
fn estimate_shown(h: &H, said: &str) -> Result<String, String> {
    label_holding(h, said)
}

/// Whether the pane shows Estimate distance's line `said` as it was.
fn shown_as_it_was(h: &H, said: &str) -> Result<(), String> {
    let shown = estimate_shown(h, said)?;
    if shown == said {
        Ok(())
    } else {
        Err(format!("the pane shows {shown:?}, not {said:?}"))
    }
}

/// Whether the pane shows Estimate distance's line `said` marked
/// [`UNDONE`].
fn shown_undone(h: &H, said: &str) -> Result<(), String> {
    let shown = estimate_shown(h, said)?;
    let want = format!("{said} {UNDONE}");
    if shown == want {
        Ok(())
    } else {
        Err(format!("the pane shows {shown:?}, not {want:?}"))
    }
}

/// Estimate distance finds the distance (M3 plan 13.4; 22.1), on
/// `near()`, a scene at 1.5 m stitched at q 0.2 m⁻¹: one step labelled
/// `ESTIMATE_STEP`, q within 0.05 m⁻¹ of 1/1.5, and the pane's line
/// `estimate_line` of it, the estimate's time printed. Control: the same
/// q check after Ctrl+Z of the step (q back to 0.2). The line is marked
/// [`UNDONE`] while its step is undone, and as it was once redone
/// (M3.13's fix round, the review's T21), and still as it was with a step
/// of the test's own made after it (the review's review: a feather of 1°
/// more); controls: the undone check before the undo and after the redo,
/// and the as-it-was check once undone. Then, undone again, the pane in the
/// 960 × 600 window with every new row at once: Measure seam pressed at
/// q 0.2, whose reading names the distance's term and so has a hint line
/// (the reading at the found distance names no term and has none), and
/// its two buttons, the reading's line and hint line and the estimate's
/// line, which the undo leaves shown, marked, each brought inside the
/// pane.
/// Control: the side column narrowed as the fit test narrows it, to
/// egui_tiles' least tile, where Measure seam's button no longer fits
/// inside the pane.
#[test]
fn estimate_distance_finds_the_distance_at_1_5_m() {
    let _t = timed("estimate_distance_finds_the_distance_at_1_5_m");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::near(), "estimate");
    let before = done(&h);
    let began = Instant::now();
    click(&mut h, Role::Button, ESTIMATE_DISTANCE);
    common::until_fine_tune_answer(&mut h, WAIT);
    eprintln!(
        "Estimate distance: {:?} from the press in {:.3} s",
        state(&h).reframe.stitch.estimate_said,
        began.elapsed().as_secs_f64()
    );
    one_step(&h, before, ESTIMATE_STEP).unwrap();
    let want = 1.0 / common::NEAR_R_M;
    let found = |h: &H| {
        let q = camera(h).tune.q_per_m;
        if (q - want).abs() <= 0.05 {
            Ok(q)
        } else {
            Err(format!("q {q:.4}, not {want:.4} ± 0.05"))
        }
    };
    let q = found(&h).unwrap();
    let said = state(&h).reframe.stitch.estimate_said.clone();
    assert_eq!(
        said.as_deref(),
        Some(estimate_line(q, q, ESTIMATE_FRAMES, false).as_str())
    );
    let said = said.unwrap();
    let why = must_fail(
        "the estimate's line before the undo",
        shown_undone(&h, &said),
    );
    eprintln!("before the undo: {why}");

    // Control: the step undone.
    h.state_mut().state.undo();
    until(&mut h, "the estimate undone", |h| done(h) == before);
    let why = must_fail("the estimate undone", found(&h));
    eprintln!("undone: {why}");
    shown_undone(&h, &said).unwrap();
    let why = must_fail("the line undone", shown_as_it_was(&h, &said));
    eprintln!("the line undone: {why}");
    h.state_mut().state.redo();
    until(&mut h, "the estimate redone", |h| done(h) == before + 1);
    shown_as_it_was(&h, &said).unwrap();
    let why = must_fail("the estimate redone", shown_undone(&h, &said));
    eprintln!("redone: {why}");
    // A step of the test's own after it: the line stays as it was.
    let mut tune = camera(&h).tune;
    tune.feather_deg += 1.0;
    let feather = [Edit::SetStitch {
        media: media(&h),
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    store(&mut h, &feather);
    shown_as_it_was(&h, &said).unwrap();
    h.state_mut().state.undo();
    until(&mut h, "the test's own step undone", |h| {
        done(h) == before + 1
    });
    h.state_mut().state.undo();
    until(&mut h, "the estimate undone again", |h| done(h) == before);

    // The new rows in the window, all at once: back at q 0.2, where the
    // reading names the distance's term and gives its hint (at the found
    // distance it names none, and shows no hint line), under the
    // estimate's line, which the pane shows until the next press.
    let (r, _) = measure(&mut h);
    let Some(hint) = r.hint_line() else {
        panic!("no hint at q 0.2: {:?}", r.dominant);
    };
    into_view(&mut h, Role::Button, MEASURE_SEAM);
    into_view(&mut h, Role::Button, ESTIMATE_DISTANCE);
    for words in [r.line(), hint, said] {
        words_in_view(&mut h, &words).unwrap();
    }
    eprintln!(
        "the pane's content {:.1} points tall in a pane {:.1} tall",
        content_height(&h),
        pane(&h).rect().height()
    );

    // Control: the pane narrower than its buttons.
    let wide = pane(&h).rect().width();
    narrow_the_side(&mut h, wide - NARROW);
    until(&mut h, "the side column narrowed", |h| {
        pane(h).rect().width() < NARROW + 10.0
    });
    narrow_the_side(&mut h, NARROW);
    until(&mut h, "the side column at its narrowest", |h| {
        pane(h).rect().width() <= LEAST_TILE
    });
    let why = must_fail(
        "Measure seam in a pane at its narrowest",
        in_view(&mut h, Role::Button, MEASURE_SEAM),
    );
    eprintln!("narrowest: {why}");
    finish(h);
}

// M3.13's fix round (the review's T12): an estimate that lands after the
// person changed the stitch keeps their change, and a let-go with one
// running ends it.

/// The test's own step of the distance, made while an estimate runs.
const USERS_DISTANCE: &str = "The test's own distance";

/// The stored tune's q set to `q` m⁻¹ as the test's own step,
/// [`USERS_DISTANCE`], as a person sets it, with no pass run.
fn set_users_distance(h: &mut H, q: f64) {
    let mut tune = camera(h).tune;
    tune.q_per_m = q;
    let edits = [Edit::SetStitch {
        media: media(h),
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    assert!(h.state_mut().state.edit(USERS_DISTANCE, &edits));
}

/// Whether an estimate that ran across the user's distance `q` m⁻¹ kept
/// it: since `before`, one step, [`USERS_DISTANCE`], q `q`, and the
/// pane's line [`STITCH_CHANGED`].
fn kept_the_users(h: &H, before: usize, q: f64) -> Result<(), String> {
    one_step(h, before, USERS_DISTANCE)?;
    let now = camera(h).tune.q_per_m;
    if now != q {
        return Err(format!("q {now:.4}, not the user's {q}"));
    }
    match &state(h).reframe.stitch.estimate_said {
        Some(said) if said == STITCH_CHANGED => Ok(()),
        other => Err(format!("the pane says {other:?}, not {STITCH_CHANGED:?}")),
    }
}

/// Estimate distance pressed, and stepped until its worker is up.
fn press_estimate(h: &mut H) {
    click(h, Role::Button, ESTIMATE_DISTANCE);
    until(h, "Estimate distance running", |h| {
        estimate_decoded(state(h)).is_some()
    });
}

/// Estimate distance's worker among `threads`, by its thread's name.
fn kept_estimate(threads: &[JoinHandle<()>]) -> Result<&JoinHandle<()>, String> {
    threads
        .iter()
        .find(|t| t.thread().name() == Some("estimate-distance"))
        .ok_or_else(|| {
            let names: Vec<_> = threads.iter().map(|t| t.thread().name()).collect();
            format!("no estimate-distance thread among {names:?}")
        })
}

/// The gap between the test's own passes of the estimate's pace, well
/// under `AT_MOST`.
const PASS: Duration = Duration::from_millis(10);

/// The test's passes on their thread go on until this is dropped, as the
/// test ends or fails, so that a failure ends the scope that joins them.
struct Passing<'a>(&'a AtomicBool);

impl Drop for Passing<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// A late estimate keeps the user's distance (M3 plan 13.4: its answer is
/// taken only while what it was pressed on holds; M3.13's fix round, the
/// review's T12), on `near_long()`, a scene at 1.5 m stitched at q 0.2,
/// 10 s long, so that the viewer plays on through the let-go below: (A)
/// the user's q of 0.5, its own step, stored while the estimate runs,
/// with passes between it and the answer; (B) the worker done with no
/// pass run, the user's q of 0.4 stored, then one pass, where the answer
/// is polled before the rig is built again; each leaves one step since
/// the press, the user's, q the user's and the pane's line
/// [`STITCH_CHANGED`]. Control: the user's q of 0.5 stored before the
/// press, so that the estimate runs on it and lands, given the same
/// check. Then a let-go with an estimate up (`let_jobs_go`, as the window
/// lets go at exit, on a close and on a load): pressed while the viewer
/// plays, so that its worker stands aside before its first frame, and
/// held there by the test's own passes of the estimate's pace, 10 ms
/// apart on a thread of their own from before the press, as a playing
/// viewer's would be; the window's threads taken as
/// at exit: none running after, its worker among the threads kept for
/// the join, and ended by its cancel within 2 s while the passes go on
/// (unkept or uncancelled, it would stand aside as long as they do).
/// Control: the threads taken again, with no estimate up, given the same
/// kept check. The let-go is a timing leg: its precondition, the worker
/// standing aside before its first frame, holds only while none of the
/// passes is held to `AT_MOST` (100 ms) or past it (the largest gap seen
/// was 12.7 ms), so a failure of it with another build beside it is run
/// again alone before it counts, as estimate_pace.rs's is.
#[test]
fn a_late_estimate_keeps_the_users_distance_and_a_let_go_ends_it() {
    let _t = timed("a_late_estimate_keeps_the_users_distance_and_a_let_go_ends_it");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::near_long(), "late");

    // Control: the user's distance stored before the press.
    let before = done(&h);
    set_users_distance(&mut h, 0.5);
    h.step();
    press_estimate(&mut h);
    common::until_fine_tune_answer(&mut h, WAIT);
    let why = must_fail(
        "the user's distance stored before the press",
        kept_the_users(&h, before, 0.5),
    );
    eprintln!("stored before the press: {why}");

    // (A) Stored while it runs, passes between it and the answer.
    let before = done(&h);
    press_estimate(&mut h);
    set_users_distance(&mut h, 0.5);
    h.step();
    h.step();
    common::until_fine_tune_answer(&mut h, WAIT);
    kept_the_users(&h, before, 0.5).unwrap();
    eprintln!("(A) stored while it ran: kept");

    // (B) The worker done with no pass run, then the edit and one pass.
    let before = done(&h);
    press_estimate(&mut h);
    let began = Instant::now();
    while estimate_finished(state(&h)) != Some(true) {
        assert!(
            began.elapsed() < WAIT,
            "the estimate's worker still running after {WAIT:?}"
        );
        common::pace(Duration::from_millis(5));
    }
    eprintln!(
        "(B) the worker ended {:.3} s after its press's step, no pass run",
        began.elapsed().as_secs_f64()
    );
    set_users_distance(&mut h, 0.4);
    h.step();
    kept_the_users(&h, before, 0.4).unwrap();
    eprintln!("(B) stored in the pass before its poll: kept");

    // A let-go with an estimate up, pressed while the viewer plays.
    into_view(&mut h, Role::Button, ESTIMATE_DISTANCE);
    h.state_mut().state.toggle_play();
    until(&mut h, "the viewer playing", |h| {
        state(h).snapshot.want_play
    });
    let pace = Arc::clone(&state(&h).estimate_pace);
    let stop = AtomicBool::new(false);
    let largest = std::thread::scope(|s| {
        // The test's own passes, from before the press until the end.
        let passes = s.spawn(|| {
            let (mut last, mut largest) = (Instant::now(), Duration::ZERO);
            while !stop.load(Ordering::Relaxed) {
                pace.pass(false, false, true);
                largest = largest.max(last.elapsed());
                last = Instant::now();
                common::pace(PASS);
            }
            largest
        });
        let passing = Passing(&stop);
        h.get_by_role_and_label(Role::Button, ESTIMATE_DISTANCE)
            .click();
        h.step();
        assert!(
            state(&h).snapshot.want_play,
            "a broken precondition: the viewer stopped playing"
        );
        common::pace(PASS * 5);
        assert_eq!(
            (estimate_decoded(state(&h)), estimate_finished(state(&h))),
            (Some(0), Some(false)),
            "a broken precondition: the estimate isn't standing aside before its first frame"
        );
        let threads = h.state_mut().take_threads();
        assert_eq!(estimate_decoded(state(&h)), None, "an estimate still up");
        let kept = kept_estimate(&threads).unwrap();
        let began = Instant::now();
        while !kept.is_finished() {
            assert!(
                began.elapsed() < Duration::from_secs(2),
                "the estimate let go of still stands aside after 2 s"
            );
            common::pace(PASS);
        }
        eprintln!(
            "let go: its worker kept and ended {:.3} s after, the passes going on",
            began.elapsed().as_secs_f64()
        );
        drop(passing);
        passes.join().unwrap()
    });
    eprintln!(
        "the test's passes: the largest gap {:.1} ms",
        largest.as_secs_f64() * 1e3
    );
    let again = h.state_mut().take_threads();
    let why = must_fail("no estimate up", kept_estimate(&again).map(|_| ()));
    eprintln!("no estimate up: {why}");
    finish(h);
}

// M3.13's fix round (the review's T1): Estimate distance pressed again
// from its own answer, and the reach's refusal in the pane.

/// How far Estimate distance's q may be from the truth's, in m⁻¹: 22.1's
/// "within 0.05 m⁻¹".
const ESTIMATE_Q_TOL: f64 = 0.05;

/// What a press of Estimate distance left: the steps since it, the last
/// step's label, the stored q and the pane's line.
#[derive(Debug, Clone)]
struct Pressed {
    steps: usize,
    label: Option<String>,
    q: f64,
    said: Option<String>,
}

/// Estimate distance pressed with the fit's switches `fit`
/// (`Controls::estimate_fit`, put back after), stepped until it
/// answers: what it left, printed under `what`.
fn estimate_once(h: &mut H, fit: DistanceTest, what: &str) -> Pressed {
    h.state_mut().state.controls.estimate_fit = fit;
    let (before, from) = (done(h), camera(h).tune.q_per_m);
    let began = Instant::now();
    click(h, Role::Button, ESTIMATE_DISTANCE);
    common::until_fine_tune_answer(h, WAIT);
    h.state_mut().state.controls.estimate_fit = DistanceTest::default();
    let pressed = Pressed {
        steps: done(h) - before,
        label: doc(h).undo_label().map(|l| l.to_string()),
        q: camera(h).tune.q_per_m,
        said: state(h).reframe.stitch.estimate_said.clone(),
    };
    eprintln!(
        "{what}, from q {from:.4}, in {:.3} s: {pressed:?}",
        began.elapsed().as_secs_f64()
    );
    pressed
}

/// Whether the press set q within [`ESTIMATE_Q_TOL`] of `truth` as one
/// step, [`ESTIMATE_STEP`], the pane's line `estimate_line` of it.
fn set_the_truth(p: &Pressed, truth: f64) -> Result<(), String> {
    let line = estimate_line(p.q, p.q, ESTIMATE_FRAMES, false);
    let right = p.steps == 1
        && p.label.as_deref() == Some(ESTIMATE_STEP)
        && (p.q - truth).abs() <= ESTIMATE_Q_TOL
        && p.said.as_deref() == Some(line.as_str());
    if right {
        Ok(())
    } else {
        Err(format!(
            "{} steps, the last {:?}, q {:.4} (the truth {truth:.4} ± {ESTIMATE_Q_TOL}), the pane \
             says {:?}",
            p.steps, p.label, p.q, p.said
        ))
    }
}

/// Whether the press, from q `from`, was refused past the fit's reach:
/// no step, and the pane's line `DistanceError::PastReach`'s words for
/// `from`.
fn refused_past_reach(p: &Pressed, from: f64) -> Result<(), String> {
    let words = DistanceError::PastReach {
        from,
        unwrapped_at: Vec::new(),
    }
    .to_string();
    if p.steps == 0 && p.said.as_deref() == Some(words.as_str()) {
        Ok(())
    } else {
        Err(format!(
            "{} steps, q {:.4}, the pane says {:?}, not the reach's refusal from {from:.3}",
            p.steps, p.q, p.said
        ))
    }
}

/// Whether the press, from q `from`, set q within [`ESTIMATE_Q_TOL`] of
/// `truth` or was refused past the reach: never another q, and never too
/// few of the seam's sectors measured.
fn truth_or_past_reach(p: &Pressed, from: f64, truth: f64) -> Result<(), String> {
    set_the_truth(p, truth)
        .or_else(|set| refused_past_reach(p, from).map_err(|refused| format!("{set}; {refused}")))
}

/// Estimate distance pressed again from its own answer (M3.13's fix
/// round, the review's T1), on `common::nearer()`, a scene at 0.5 m
/// (q 2 m⁻¹) stitched at q 1: the first press sets q within 0.05 m⁻¹ of
/// 2, one step and its line; the second, from there, above the about
/// 1.72 m⁻¹ where the fit as it was measured none of the seam's sectors,
/// sets q within 0.05 m⁻¹ of 2 again or is refused past the reach,
/// never another q and never "only 0 of the seam's 24 sectors". Control:
/// a third press, with the fit as it was (`Controls::estimate_fit`'s
/// `one_pass_from_far`), given the same check. Then the reach's refusal
/// in the pane: q set to 3 by the test's own step, the press is refused,
/// no step, the pane's line `DistanceError::PastReach`'s words from q 3,
/// held inside the pane in the 960 × 600 window. Control: the first
/// press given the refusal check.
#[test]
fn estimate_distance_pressed_again_from_its_own_answer() {
    let _t = timed("estimate_distance_pressed_again_from_its_own_answer");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::nearer(), "again");
    let truth = 1.0 / common::NEARER_R_M;
    let fit = DistanceTest::default();

    let first = estimate_once(&mut h, fit, "the first press");
    set_the_truth(&first, truth).unwrap();
    let second = estimate_once(&mut h, fit, "the second press");
    truth_or_past_reach(&second, first.q, truth).unwrap();

    // Control: the fit as it was, pressed again from where q is now.
    let from = camera(&h).tune.q_per_m;
    let as_it_was = DistanceTest {
        one_pass_from_far: true,
        ..DistanceTest::default()
    };
    let old = estimate_once(&mut h, as_it_was, "the fit as it was");
    let why = must_fail(
        "the fit as it was, pressed again from its answer",
        truth_or_past_reach(&old, from, truth),
    );
    eprintln!("the fit as it was: {why}");

    // The reach's refusal in the pane, from q 3.
    set_users_distance(&mut h, 3.0);
    h.step();
    let refused = estimate_once(&mut h, fit, "a press from q 3");
    refused_past_reach(&refused, 3.0).unwrap();
    let words = refused.said.as_deref().unwrap();
    words_in_view(&mut h, words).unwrap();
    let why = must_fail(
        "the first press given the refusal check",
        refused_past_reach(&first, common::NEARER_Q),
    );
    eprintln!("the first press: {why}");
    finish(h);
}

// M3.13's fix round (the review's T17): Measure seam waits for the
// viewer to pause.

/// Whether Measure seam neither runs nor shows a reading or its running
/// line.
fn measured_nothing(h: &H) -> Result<(), String> {
    let pane = &state(h).reframe.stitch;
    if pane.measuring.is_some() {
        return Err("Measure seam runs".into());
    }
    if let Some((_, r)) = &pane.reading {
        return Err(format!(
            "a reading is shown: {:?}",
            r.as_ref().map(Reading::line)
        ));
    }
    if h.query_by_label(MEASURING).is_some() {
        return Err(format!("the pane says {MEASURING:?}"));
    }
    Ok(())
}

/// Measure seam waits for the viewer to pause (M3.13's fix round, the
/// review's T17: it reads the two frames on screen, and its reading went
/// as soon as they moved, with nothing said), on `common::near_long()`,
/// 10 s long: while the viewer plays, its button is disabled, saying
/// [`PAUSE_TO_MEASURE`] as its description and as the tooltip a resting
/// pointer shows, and a click on it measures nothing over 5 steps;
/// Estimate distance stays pressable, and pressed, waits while the
/// viewer plays ([`WAITING`]) until cancelled. Controls: paused, before
/// play, Measure seam given the disabled check; paused again after, a
/// click on it given the nothing-measured check once it has answered.
#[test]
fn measure_seam_waits_for_the_viewer_to_pause() {
    let _t = timed("measure_seam_waits_for_the_viewer_to_pause");
    let gpu = common::gpu();
    let (_rs, mut h) = on_the_seam(&gpu, common::near_long(), "pause");
    into_view(&mut h, Role::Button, MEASURE_SEAM);
    pressable(&h, MEASURE_SEAM).unwrap();
    let why = must_fail(
        "Measure seam paused",
        disabled_saying(&h, MEASURE_SEAM, PAUSE_TO_MEASURE),
    );
    eprintln!("paused: {why}");

    h.state_mut().state.toggle_play();
    until(
        &mut h,
        "Measure seam disabled while the viewer plays",
        |h| {
            state(h).snapshot.want_play
                && disabled_saying(h, MEASURE_SEAM, PAUSE_TO_MEASURE).is_ok()
        },
    );
    pressable(&h, ESTIMATE_DISTANCE).unwrap();
    let began = Instant::now();
    let steps = hover_says(&mut h, Role::Button, MEASURE_SEAM, PAUSE_TO_MEASURE).unwrap();
    eprintln!(
        "playing: Measure seam disabled, described {PAUSE_TO_MEASURE:?}, its tooltip shown \
         {steps} steps after the pointer stopped, in {:.3} s",
        began.elapsed().as_secs_f64()
    );
    h.get_by_role_and_label(Role::Button, MEASURE_SEAM).click();
    for _ in 0..5 {
        h.step();
    }
    measured_nothing(&h).unwrap();
    assert!(
        state(&h).snapshot.want_play,
        "a broken precondition: the viewer stopped playing"
    );

    // Estimate distance, pressed while the viewer plays, waits.
    click(&mut h, Role::Button, ESTIMATE_DISTANCE);
    until(
        &mut h,
        "Estimate distance waiting while the viewer plays",
        |h| pane(h).query_by_label(WAITING).is_some(),
    );
    click(&mut h, Role::Button, CANCEL);
    until(&mut h, "Estimate distance cancelled", |h| {
        estimate_decoded(state(h)).is_none()
    });

    // Paused again, a click measures.
    h.state_mut().state.toggle_play();
    until(&mut h, "Measure seam pressable once paused", |h| {
        !state(h).snapshot.want_play && pressable(h, MEASURE_SEAM).is_ok()
    });
    click(&mut h, Role::Button, MEASURE_SEAM);
    common::until_fine_tune_answer(&mut h, WAIT);
    let why = must_fail("a click once paused", measured_nothing(&h));
    eprintln!("paused again: {why}");
    finish(h);
}
