//! M3.13's end to end on one fixture (M3 plan 13.4; 22.1's done-when):
//! on `common::near_rolled()`, rung 3's file with its scene at 1.5 m,
//! stitched at the truth's q with lens B rolled +0.5°, one window turned
//! onto a side seam. Measure seam in the window and `look seam` through
//! an agent both read the planted roll as 0.5° ± 0.05° and name it; an
//! Alt-drag along the seam undoes it in one undo step; a distance typed
//! into the pane shows in the seam as the distance's term; Estimate
//! distance finds q within 0.05 m⁻¹ of the truth's; and three Ctrl+Z put
//! the planted tune back. The window is drawn for Pat at three of its
//! answers. One window on lavapipe, so one test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Rect, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{By, NodeT, Queryable};
use glam::{DQuat, DVec3};
use serde_json::{Value, json};
use spherecut_agent::rpc::CallCx;
use spherecut_agent::{Options, Roots, ToolError};
use spherecut_app::doc::{Doc, with_angle};
use spherecut_app::fine_tune::{ESTIMATE_DISTANCE, ESTIMATE_STEP, MEASURE_SEAM, SEAM_DRAG_STEP};
use spherecut_app::stitch::{DISTANCE_METRES, DISTANCE_STEP, PANE};
use spherecut_app::viewer;
use spherecut_app::{AppState, SpherecutApp};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{AnyValue, DualFisheye, Edit, Orient};
use spherecut_media::backend::FfmpegBackend;
use spherecut_render::seam::{Dominant, Reading};
use spherecut_sphere::rig::{Rig, Tune};
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: three runs of it alone on the
/// 4-core cloud box (lavapipe, the debug build) took 6.14, 6.22 and
/// 6.10 s by its clock (real 6.48, 6.55 and 6.43 s), and this is the
/// largest plus 20 %, rounded up. M3 plan 19.6's "app kittests ≤ 10 s"
/// row has no share left for M3.13 (amendment 12), so the binary's time
/// is reported as growth of M3's; it is printed against, never enforced.
const BUDGET_S: f64 = 7.5;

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

/// The planted roll's reading and its tolerance, in degrees: 22.1's
/// "0.5° ± 0.05°".
const ROLL_TOL_DEG: f64 = 0.05;

/// How far `look seam`'s c0 may be from the window's, in degrees: the
/// GPU's strips from the slots against the CPU reference's.
const AGREE_DEG: f64 = 0.01;

/// How far Estimate distance's q may be from the truth's, in m⁻¹: 22.1's
/// "within 0.05 m⁻¹ at R = 1.5 m".
const Q_TOL: f64 = 0.05;

/// The distance typed into the pane, in metres, and its q.
const TYPED_M: &str = "5";
const TYPED_Q: f64 = 0.2;

/// A window at 960 × 600 points on FfmpegBackend with `open` opened
/// through the app's parts, as the command line opens it, on a thread now
/// marked as the UI's.
fn window(gpu: &spherecut_render::Gpu, open: &Path) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![open.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    (rs, h)
}

/// Step until `done` holds of the window, or fail after [`WAIT`] saying
/// `what`.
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

/// The history's steps done.
fn done(h: &H) -> usize {
    doc(h).history.cursor()
}

/// The labels of the history's steps done since `from`, oldest first.
fn labels_since(h: &H, from: usize) -> Vec<String> {
    let history = &doc(h).history;
    history.steps()[from..history.cursor()]
        .iter()
        .map(|s| s.label.clone())
        .collect()
}

/// Whether `labels`, the steps done since a point, are one step labelled
/// `label`.
fn one_step(labels: &[String], label: &str) -> Result<(), String> {
    match labels {
        [one] if one == label => Ok(()),
        other => Err(format!("the steps since are {other:?}, not [{label:?}]")),
    }
}

/// Whether `labels`, the steps done since the turn, are exactly `want`,
/// in order.
fn history_is(labels: &[String], want: &[&str]) -> Result<(), String> {
    if labels.iter().map(String::as_str).eq(want.iter().copied()) {
        Ok(())
    } else {
        Err(format!(
            "the history since the turn is {labels:?}, not {want:?}"
        ))
    }
}

/// Bring a side pane's tab forward by clicking it, and wait until it is.
fn tab(h: &mut H, title: &str) {
    h.get_by_role_and_label(Role::Button, title).click();
    until(h, &format!("the {title} tab forward"), |h| {
        h.query_by_role_and_label(Role::Button, title)
            .is_some_and(|b| b.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
    });
}

/// The Stitch pane's region.
fn pane(h: &H) -> egui_kittest::Node<'_> {
    h.get_by_label(PANE)
}

/// Whether a control's rect `r` lies in `within`, to the half point egui
/// rounds a widget's rect by.
fn lies_in(r: Rect, within: Rect) -> bool {
    within.expand(0.5).contains_rect(r)
}

/// Scroll the pane to its node `label` of `role` and step until it lies
/// inside the pane, or fail once the scroll has settled with it outside
/// (its rect the same three passes running) or after [`WAIT`].
fn into_view(h: &mut H, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    let start = Instant::now();
    let (mut last, mut still) = (None, 0);
    loop {
        h.step();
        let (r, within) = (h.get_by_role_and_label(role, label).rect(), pane(h).rect());
        if lies_in(r, within) {
            return;
        }
        still = if last == Some(r) { still + 1 } else { 0 };
        assert!(still < 3, "{label} at {r:?}, not in the pane's {within:?}");
        last = Some(r);
        assert!(
            start.elapsed() < WAIT,
            "{label} still moving after {WAIT:?}"
        );
        common::pace(Duration::from_millis(5));
    }
}

/// The pane's control `label` of `role`, scrolled to and clicked.
fn click(h: &mut H, role: Role, label: &str) {
    into_view(h, role, label);
    h.get_by_role_and_label(role, label).click();
}

/// Type `text` into the number labelled `label` and let it go with
/// Enter, as a person types a distance.
fn type_into(h: &mut H, label: &str, text: &str) {
    into_view(h, Role::SpinButton, label);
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

/// `f` run off the window's thread, as another program would: a wait on
/// the marked thread panics.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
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

/// The viewer's middle, where the seam runs once the view is turned onto
/// it, moved `dy` points down.
fn seam_at(h: &H, dy: f32) -> egui::Pos2 {
    state(h).viewer_rect.expect("the viewer laid out").center() + egui::vec2(0.0, dy)
}

/// The rig direction under `pos` as the app makes it: the viewer's frame
/// point through the shown view's output frame, unprojected by its lens
/// and turned by its orientation.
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

/// An Alt drag along the seam's line from `from` to `to` by way of `via`,
/// as `common::alt_drag` sends one (Alt as egui's `ModifiersChanged`, a
/// step after each event): a drag of the few points a half degree spans
/// would be a click, which egui starts a drag only past, so the pointer
/// goes out along the seam to `via` and comes back to `to`.
fn alt_drag_via(h: &mut H, from: egui::Pos2, via: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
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
    h.drop_at(to);
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

/// The pane's last reading, as Measure seam answered it.
fn reading(h: &H) -> Result<Reading, String> {
    match &state(h).reframe.stitch.reading {
        Some((_, Ok(r))) => Ok(r.clone()),
        Some((_, Err(words))) => Err(format!("Measure seam couldn't measure: {words}")),
        None => Err("no reading".into()),
    }
}

/// Measure seam pressed through the pane's button, as a user presses it,
/// and waited on: the reading, its line and hint line found in the pane
/// and printed as it shows them, and the time from the press to its line
/// in the pane.
fn measure(h: &mut H, what: &str) -> Reading {
    let began = Instant::now();
    click(h, Role::Button, MEASURE_SEAM);
    common::until_fine_tune_answer(h, WAIT);
    let r = match reading(h) {
        Ok(r) => r,
        Err(e) => panic!("{what}: {e}"),
    };
    let line = r.line();
    until(h, "the reading's line shown", |h| {
        pane(h).query_by_label(&line).is_some()
    });
    let took = began.elapsed().as_secs_f64();
    let hint = r.hint_line();
    if let Some(hint) = &hint {
        assert!(
            pane(h).query_by_label(hint).is_some(),
            "{what}: the pane doesn't show {hint:?}"
        );
    }
    eprintln!("{what}: the pane shows {line:?} and {hint:?}, from the press in {took:.3} s");
    r
}

/// Whether `r`'s roll term, c0, reads the planted roll, 0.5° ± 0.05°.
fn reads_the_roll(r: &Reading) -> Result<(), String> {
    let c0 = r.terms_deg[5];
    if (c0 - common::ROLLED_DEG).abs() <= ROLL_TOL_DEG {
        Ok(())
    } else {
        Err(format!(
            "c0 {c0:.4}°, not {} ± {ROLL_TOL_DEG}°",
            common::ROLLED_DEG
        ))
    }
}

/// Whether `r` names the roll: its dominant term c0, by
/// `seam::reading`'s own rule, and its hint line saying so.
fn names_the_roll(r: &Reading) -> Result<(), String> {
    let says = r.hint_line().is_some_and(|l| l.contains("roll"));
    if r.dominant == Some(Dominant::C0) && says {
        Ok(())
    } else {
        Err(format!(
            "dominant {:?} and hint {:?}, not the roll",
            r.dominant,
            r.hint_line()
        ))
    }
}

/// Whether `r` names the scale-or-distance term, a0.
fn names_the_distance(r: &Reading) -> Result<(), String> {
    if r.dominant == Some(Dominant::A0) {
        Ok(())
    } else {
        Err(format!(
            "dominant {:?} ({:?}), not a0",
            r.dominant,
            r.hint_line()
        ))
    }
}

/// Whether `r`'s roll is undone: |c0| ≤ 0.05°.
fn roll_undone(r: &Reading) -> Result<(), String> {
    let c0 = r.terms_deg[5];
    if c0.abs() <= ROLL_TOL_DEG {
        Ok(())
    } else {
        Err(format!("|c0| {:.4}°, past {ROLL_TOL_DEG}°", c0.abs()))
    }
}

/// Whether `now`'s misregistration is smaller than `was`'s.
fn less_misregistered(now: &Reading, was: &Reading) -> Result<(), String> {
    let (px, px_was) = (now.misregistration_px, was.misregistration_px);
    if px < px_was {
        Ok(())
    } else {
        Err(format!(
            "misregistration {px:.3} px, not below {px_was:.3} px"
        ))
    }
}

/// One `look` call of an agent's, as `spherecut call` makes it, reading
/// beneath `dir`, off the window's thread: mode seam on `project` at the
/// render time `time`.
fn look_seam(dir: &Path, project: &Path, time: &str) -> Result<Value, ToolError> {
    let dir = dir.to_path_buf();
    let roots = Roots::new(std::slice::from_ref(&dir), Some(&dir)).unwrap();
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    let args = json!({"project": project, "mode": "seam", "times": [time]});
    elsewhere(|| spherecut_agent::call("look", args, Options::new(roots), &cx).map(|o| o.result))
}

/// Whether `look`'s seam reads the planted roll, 0.5° ± 0.05°, and names
/// it: dominant c0, its hint lens B's roll, its hint line saying so.
fn look_reads_the_roll(seam: &Value) -> Result<(), String> {
    let c0 = seam["terms_deg"][5].as_f64();
    let reads = c0.is_some_and(|c| (c - common::ROLLED_DEG).abs() <= ROLL_TOL_DEG);
    let names = seam["dominant"] == Dominant::C0.name()
        && seam["hint"]["field"] == "lenses[1].ypr_deg[2]"
        && seam["hint_line"]
            .as_str()
            .is_some_and(|l| l.contains("roll"));
    if reads && names {
        Ok(())
    } else {
        Err(format!("c0 {c0:?}, not the roll named: {seam}"))
    }
}

/// Whether `look`'s seam reads c0 within [`AGREE_DEG`] of the window's
/// reading `r`.
fn agrees(r: &Reading, seam: &Value) -> Result<f64, String> {
    let Some(c0) = seam["terms_deg"][5].as_f64() else {
        return Err(format!("look's c0 isn't a number: {seam}"));
    };
    let d = c0 - r.terms_deg[5];
    if d.abs() <= AGREE_DEG {
        Ok(d)
    } else {
        Err(format!(
            "look's c0 {c0:.5}° against the window's {:.5}°: {d:+.5}°, past {AGREE_DEG}°",
            r.terms_deg[5]
        ))
    }
}

/// Whether `q` is the truth's, 1/1.5 m⁻¹, within [`Q_TOL`].
fn found_the_distance(q: f64) -> Result<(), String> {
    let want = 1.0 / common::NEAR_R_M;
    if (q - want).abs() <= Q_TOL {
        Ok(())
    } else {
        Err(format!("q {q:.4} m⁻¹, not {want:.4} ± {Q_TOL}"))
    }
}

/// Whether `tune` is the planted one, exactly.
fn restored(tune: &Tune, planted: &Tune) -> Result<(), String> {
    if tune == planted {
        Ok(())
    } else {
        Err(format!("the tune {tune:?}, not the planted {planted:?}"))
    }
}

/// The pane's lines, top to bottom, as it shows them: each label's
/// words, and each number's label with its value.
fn pane_lines(h: &H) -> Vec<String> {
    pane(h)
        .query_all(By::new().predicate(|_| true))
        .filter_map(|n| {
            let node = n.accesskit_node();
            match node.role() {
                Role::Label => node.value(),
                Role::SpinButton => Some(format!(
                    "{}: {}",
                    node.label().unwrap_or_default(),
                    node.value().unwrap_or_default()
                )),
                _ => None,
            }
        })
        .collect()
}

/// The window drawn and kept for Pat as `name`.png beneath `dir`, with
/// the pane's lines beside it as `name`.txt, after `line` is scrolled
/// into the pane: the paths printed, and the time the drawing and the
/// writes took.
fn still(h: &mut H, dir: &Path, name: &str, line: &str) -> PathBuf {
    into_view(h, Role::Label, line);
    // The pointer off the pane, over the menu bar's empty end, so that
    // the drawing shows the words under it.
    h.hover_at(egui::pos2(600.0, 10.0));
    h.step();
    let began = Instant::now();
    let image = h.render().unwrap();
    let png = dir.join(format!("{name}.png"));
    image.save(&png).unwrap();
    let txt = dir.join(format!("{name}.txt"));
    let mut lines = pane_lines(h).join("\n");
    lines.push('\n');
    std::fs::write(&txt, lines).unwrap();
    eprintln!(
        "kept {} and {} in {:.3} s",
        png.display(),
        txt.display(),
        began.elapsed().as_secs_f64()
    );
    png
}

/// 22.1's done-when end to end on `near_rolled()` (design 3.4 item 2),
/// in one window turned 90° in yaw onto a side seam, each undo counted
/// from the history's cursor after that turn:
///
/// (a) Measure seam reads lens B's planted roll: c0 0.5° ± 0.05°, named
/// c0 with a hint line saying roll. (b) `look seam` through an agent, on
/// the saved project at the window's shown frame, reads it too and names
/// it, its c0 within 0.01° of the window's. (c) An Alt-drag along the
/// seam to the point that turns lens B −0.5° about the seam's normal is
/// one step, `SEAM_DRAG_STEP`; measured again, |c0| ≤ 0.05° and the
/// misregistration smaller than (a)'s. (d) 5 m typed into the distance
/// (q 0.2 m⁻¹) is one step, "Set distance", and the seam then names a0,
/// not the roll. (e) Estimate distance is one step, `ESTIMATE_STEP`, its
/// q within 0.05 m⁻¹ of 1/1.5. (f) The history since the turn is those
/// three in order. (g) Ctrl+Z three times puts the planted tune back
/// exactly, and the seam reads the roll again.
///
/// Controls, each through `must_fail`: (a)'s naming check given (d)'s
/// reading; (d)'s given (a)'s; the roll check given (c)'s reading; the
/// agreement given (c)'s reading against look's; |c0| ≤ 0.05° given (g)'s
/// reading; the misregistration check given (g)'s against (c)'s; each
/// one-step check given the history before its step; the q check given q
/// before Estimate distance's press; the history check given it before
/// that press; the restored-tune check given the tune after the second
/// Ctrl+Z. No Cancel is pressed. The window is drawn for Pat after (a),
/// (c) and (e), with the pane's lines beside each drawing.
#[test]
fn fine_tune_end_to_end_on_one_fixture() {
    let _t = timed("fine_tune_end_to_end_on_one_fixture");
    let began = Instant::now();
    let fx = common::near_rolled();
    eprintln!(
        "the fixture ready in {:.3} s",
        began.elapsed().as_secs_f64()
    );
    let stills = common::tmp().join("fine-tune-end-to-end");
    std::fs::create_dir_all(&stills).unwrap();
    let planted = fx.f.tune;
    let project = fx.project_named("end-to-end");
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, &project);
    common::until_stitched(&mut h);
    tab(&mut h, "Stitch");
    turn(&mut h, 90.0);
    common::until_shown(&mut h, &rs);
    restored(&camera(&h).tune, &planted).unwrap();
    let turned = done(&h);

    // (a) Measure seam.
    let a = measure(&mut h, "(a) Measure seam");
    reads_the_roll(&a).unwrap_or_else(|e| panic!("(a) the planted roll read: {e}"));
    names_the_roll(&a).unwrap_or_else(|e| panic!("(a) the planted roll named: {e}"));
    let why = must_fail(
        "(a)'s distance check given (a)'s reading",
        names_the_distance(&a),
    );
    eprintln!("control, a0 named in (a): {why}");
    still(&mut h, &stills, "measure-rolled", &a.line());

    // (b) look seam, at the window's shown frame.
    let shown = state(&h).frame_time();
    let time = shown.as_rational().to_string();
    let began = Instant::now();
    let looked = match look_seam(fx.project.parent().unwrap(), &project, &time) {
        Ok(v) => v,
        Err(e) => panic!("(b) look seam on {}: {e:?}", project.display()),
    };
    let entry = &looked["seams"][0];
    let seam = &entry["seam"];
    eprintln!(
        "(b) look seam at {time} in {:.3} s: render time {}, source {}; {} / {}",
        began.elapsed().as_secs_f64(),
        entry["time"],
        entry["source"],
        seam["line"],
        seam["hint_line"]
    );
    let source_s = entry["source"]["seconds"].as_f64();
    assert!(
        source_s.is_some_and(|s| (s - shown.to_secs_f64()).abs() < 1e-9),
        "(b) look read source {source_s:?}, not the window's {}",
        shown.to_secs_f64()
    );
    look_reads_the_roll(seam).unwrap_or_else(|e| panic!("(b) look's roll: {e}"));
    let d = agrees(&a, seam).unwrap_or_else(|e| panic!("(b) look against the window: {e}"));
    eprintln!(
        "(b) c0: the window {:.5}°, look {:.5}°, look − window {d:+.6}°",
        a.terms_deg[5],
        seam["terms_deg"][5].as_f64().unwrap()
    );

    // (c) The Alt-drag that turns lens B −0.5° at the seam.
    let from = seam_at(&h, 0.0);
    let d0 = dir_at(&h, from);
    eprintln!(
        "(c) the press {:.4}° off the seam's plane",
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
    let sign = if rolled_by(common::ROLLED_DEG) < 0.0 {
        1.0
    } else {
        -1.0
    };
    let by = sign * common::ROLLED_DEG;
    eprintln!(
        "(c) a turn of {by:+.1}° about the normal rolls lens B {:+.4}°",
        rolled_by(by)
    );
    let to = pos_of(&h, DQuat::from_axis_angle(DVec3::Z, by.to_radians()) * d0);
    let before = done(&h);
    let before_drag = labels_since(&h, before);
    eprintln!("(c) the drag from {from:?} to {to:?}");
    alt_drag_via(&mut h, from, from + egui::vec2(0.0, 12.0), to);
    one_step(&labels_since(&h, before), SEAM_DRAG_STEP)
        .unwrap_or_else(|e| panic!("(c) the drag's step: {e}"));
    let why = must_fail(
        "(c)'s step check given the history before the drag",
        one_step(&before_drag, SEAM_DRAG_STEP),
    );
    eprintln!("control, before the drag: {why}");
    eprintln!(
        "(c) lens B's angles {:?} from {:?}",
        camera(&h).tune.lenses[1].ypr_deg,
        planted.lenses[1].ypr_deg
    );
    let c = measure(&mut h, "(c) Measure seam after the drag");
    roll_undone(&c).unwrap_or_else(|e| panic!("(c) the roll undone: {e}"));
    less_misregistered(&c, &a).unwrap_or_else(|e| panic!("(c) the misregistration: {e}"));
    eprintln!(
        "(c) misregistration {:.3} px from (a)'s {:.3} px",
        c.misregistration_px, a.misregistration_px
    );
    let why = must_fail("(a)'s roll check given (c)'s reading", reads_the_roll(&c));
    eprintln!("control, the roll read after the drag: {why}");
    let why = must_fail(
        "(b)'s agreement check given (c)'s reading against look's",
        agrees(&c, seam),
    );
    eprintln!("control, look against the dragged window: {why}");
    still(&mut h, &stills, "measure-dragged", &c.line());

    // (d) 5 m typed into the distance: q 0.2 m⁻¹.
    let before = done(&h);
    let before_typed = labels_since(&h, before);
    type_into(&mut h, DISTANCE_METRES, TYPED_M);
    until(&mut h, "5 m typed", |h| done(h) == before + 1);
    one_step(&labels_since(&h, before), DISTANCE_STEP)
        .unwrap_or_else(|e| panic!("(d) the distance's step: {e}"));
    let why = must_fail(
        "(d)'s step check given the history before the typing",
        one_step(&before_typed, DISTANCE_STEP),
    );
    eprintln!("control, before the typing: {why}");
    let typed_q = camera(&h).tune.q_per_m;
    assert!(
        (typed_q - TYPED_Q).abs() <= 1e-12,
        "(d) {TYPED_M} m gave q {typed_q}"
    );
    let dd = measure(&mut h, "(d) Measure seam at q 0.2");
    names_the_distance(&dd).unwrap_or_else(|e| panic!("(d) the distance named: {e}"));
    let why = must_fail(
        "(a)'s naming check given (d)'s reading",
        names_the_roll(&dd),
    );
    eprintln!("control, the roll named at q 0.2: {why}");
    eprintln!(
        "(d) a0 {:+.4}° at q 0.2 (it was {:+.4}° after the drag)",
        dd.terms_deg[0], c.terms_deg[0]
    );

    // (e) Estimate distance.
    let before = done(&h);
    let before_estimate = labels_since(&h, turned);
    let why = must_fail(
        "(e)'s q check given q before Estimate distance's press",
        found_the_distance(camera(&h).tune.q_per_m),
    );
    eprintln!("control, q before the press: {why}");
    let pressed = Instant::now();
    click(&mut h, Role::Button, ESTIMATE_DISTANCE);
    common::until_fine_tune_answer(&mut h, WAIT);
    let said = state(&h).reframe.stitch.estimate_said.clone();
    eprintln!(
        "(e) Estimate distance: {said:?} from the press in {:.3} s",
        pressed.elapsed().as_secs_f64()
    );
    one_step(&labels_since(&h, before), ESTIMATE_STEP)
        .unwrap_or_else(|e| panic!("(e) the estimate's step: {e}"));
    let q = camera(&h).tune.q_per_m;
    found_the_distance(q).unwrap_or_else(|e| panic!("(e) the distance found: {e}"));
    eprintln!("(e) q {TYPED_Q} m⁻¹ before, {q:.4} m⁻¹ after");
    still(
        &mut h,
        &stills,
        "estimate",
        &said.expect("an estimate's line"),
    );

    // (f) The history since the turn.
    let want = [SEAM_DRAG_STEP, DISTANCE_STEP, ESTIMATE_STEP];
    let labels = labels_since(&h, turned);
    history_is(&labels, &want).unwrap_or_else(|e| panic!("(f) {e}"));
    eprintln!("(f) the history since the turn: {labels:?}");
    let why = must_fail(
        "(f)'s check given the history before Estimate distance's press",
        history_is(&before_estimate, &want),
    );
    eprintln!("control, the history before the press: {why}");

    // (g) Ctrl+Z three times.
    until(&mut h, "no text field focused", |h| {
        !h.ctx.text_edit_focused()
    });
    for k in 1..=3 {
        let at = done(&h);
        h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        until(&mut h, &format!("Ctrl+Z {k}"), |h| done(h) + 1 == at);
        if k == 2 {
            let why = must_fail(
                "(g)'s restored-tune check after the second Ctrl+Z",
                restored(&camera(&h).tune, &planted),
            );
            eprintln!("control, after two Ctrl+Z: {why}");
        }
    }
    assert_eq!(done(&h), turned, "(g) back to the turn");
    restored(&camera(&h).tune, &planted).unwrap_or_else(|e| panic!("(g) {e}"));
    let g = measure(&mut h, "(g) Measure seam after three Ctrl+Z");
    reads_the_roll(&g).unwrap_or_else(|e| panic!("(g) the roll read again: {e}"));
    let why = must_fail("(c)'s |c0| check given (g)'s reading", roll_undone(&g));
    eprintln!("control, the roll back: {why}");
    let why = must_fail(
        "(c)'s misregistration check given (g)'s reading against (c)'s",
        less_misregistered(&g, &c),
    );
    eprintln!("control, the readings the other way round: {why}");
    eprintln!(
        "c0: (a) {:+.4}°, (c) {:+.4}°, (d) {:+.4}°, (g) {:+.4}°; misregistration (a) {:.3}, (c) \
         {:.3}, (d) {:.3}, (g) {:.3} px",
        a.terms_deg[5],
        c.terms_deg[5],
        dd.terms_deg[5],
        g.terms_deg[5],
        a.misregistration_px,
        c.misregistration_px,
        dd.misregistration_px,
        g.misregistration_px
    );
    drop(h);
    unmark_ui_thread();
}
