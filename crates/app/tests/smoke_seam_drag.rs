//! The smoke driver's seam drag (M3 plan 13.5's gui_smoke with a seam
//! drag) under kittest, with no compositor: on synth's small `.insv`, the
//! run turned onto the seam drags lens B there, one undo step, as
//! `--smoke-seam-drag` asks, and a run without it records no drag.
//!
//! In a test binary of its own, apart from tests/smoke.rs's tests, as
//! tests/never_blocks_seam.rs is apart from tests/never_blocks.rs's (M3.13's
//! review round): as that binary's eleventh test, its two windows on
//! lavapipe and their software decode ran beside
//! `the_smoke_run_plays_measures_shoots_and_writes`, whose window then
//! drew 4 to 6 UI passes in its 1.5 s run over 9 whole runs on a quiet
//! 4-CPU machine, 4 in two of them, under that test's bound of 5; with
//! this test skipped it drew 5, 5 and 6 in three, and with it here 6, 5
//! and 5 in three. The bound stays.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

use common::{InsvRun, insv_run, smoke_docs, undocumented};
use spherecut_app::fine_tune::SEAM_DRAG_STEP;
use spherecut_app::smoke::SmokeArgs;
use spherecut_core::project::{Edit, Project, Source};
use spherecut_sphere::orient::Ypr;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: three runs of it alone on the
/// 4-core cloud box (lavapipe, the debug build) took 3.34, 3.19 and
/// 2.99 s by its clock (real 3.75, 3.56 and 3.32 s), and this is the
/// largest plus 20 %, rounded up. M3 plan 19.6's "app kittests ≤ 10 s"
/// row has no share left for M3.13 (amendment 12), so the binary's time
/// is reported as growth of M3's; it is printed against, never enforced.
const BUDGET_S: f64 = 4.1;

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

/// The angle in degrees between two of a lens's rotations, each its yaw,
/// pitch and roll in degrees as a tune holds them.
fn angle_deg(a: [f64; 3], b: [f64; 3]) -> f64 {
    let q = |[yaw, pitch, roll]: [f64; 3]| Ypr::from_degrees(yaw, pitch, roll).to_quat();
    let d = q(a).inverse() * q(b);
    (2.0 * d.xyz().length().atan2(d.w.abs())).to_degrees()
}

/// Lens B's yaw, pitch and roll in `project`'s camera source's tune.
fn lens_b(project: &Project) -> Option<[f64; 3]> {
    let media = project.media_by_id(project.the_clip().media)?;
    match &media.source {
        Source::DualFisheye(d) => Some(d.tune.lenses[1].ypr_deg),
        _ => None,
    }
}

/// Whether `run` dragged lens B at the seam as `--smoke-seam-drag 0.2`
/// asks: the run ok and stitched; its document's `seam_drag` the 0.2°
/// asked, one step labelled [`SEAM_DRAG_STEP`] and lens B turned within
/// 0.01° of that; the history holding exactly one step so labelled,
/// after the yaw's "Turn the view"; the angle between lens B's rotation
/// in that step's undo and in the project as the run left it, computed
/// here, within 1e-6° of the document's `turned_deg`; no warning; and
/// every key of the result named in `docs`.
fn dragged(run: &InsvRun, docs: &str) -> Result<(), String> {
    let (doc, r) = (&run.doc, &run.doc["result"]);
    let d = &r["seam_drag"];
    let mut no = Vec::new();
    if doc["ok"] != true || r["stitched"] != true {
        no.push(format!("ok {}, stitched {}", doc["ok"], r["stitched"]));
    }
    if d["asked_deg"] != 0.2 || d["steps"] != 1 || d["label"] != SEAM_DRAG_STEP {
        no.push(format!("seam_drag {d}"));
    }
    let turned = d["turned_deg"].as_f64();
    if !turned.is_some_and(|t| (t - 0.2).abs() <= 0.01) {
        no.push(format!("turned {turned:?}° of 0.2° ± 0.01°"));
    }
    let drags: Vec<usize> = (0..run.labels.len())
        .filter(|&i| run.labels[i] == SEAM_DRAG_STEP)
        .collect();
    let turn = run.labels.iter().position(|l| l == "Turn the view");
    if !matches!((turn, &drags[..]), (Some(t), [a]) if *a > t) {
        no.push(format!("history {:?}", run.labels));
    }
    let before = match run.drag_undo.as_deref() {
        Some(
            [
                Edit::SetStitch {
                    tune: Some(tune), ..
                },
            ],
        ) => Some(tune.lenses[1].ypr_deg),
        _ => None,
    };
    let angle = before
        .zip(lens_b(&run.project))
        .map(|(a, b)| angle_deg(a, b));
    if !matches!((angle, turned), (Some(a), Some(t)) if (a - t).abs() <= 1e-6) {
        no.push(format!(
            "the project's angle {angle:?}° against turned_deg {turned:?}°"
        ));
    }
    if !doc["warnings"].as_array().is_some_and(Vec::is_empty) {
        no.push(format!("warnings {}", doc["warnings"]));
    }
    let missing = undocumented(docs, r);
    if !missing.is_empty() {
        no.push(format!("docs/cli-json.md doesn't name {missing:?}"));
    }
    if no.is_empty() {
        Ok(())
    } else {
        Err(no.join("; "))
    }
}

/// `--smoke-seam-drag` (M3 plan 13.5's gui_smoke with a seam drag, here
/// on synth's small `.insv`: two lenses of 384², 30 frames at 30 fps,
/// 1 s), twice, each run its own window, with `--smoke-yaw 90`, which
/// turns the view onto the seam, and 0.6 s of the clip's 1 s: first with
/// `--smoke-seam-drag 0.2`, whose drag starts at the run's first played
/// pass (its seconds leave less than `SETTLE` and the drag's 2 s) and
/// lasts what is left of them, held by the driver across the passes
/// between; then without. The first is [`dragged`], with the drag up
/// over more than one pass. Control: the second's document and project
/// given to [`dragged`] (no step, `seam_drag` null). A run long enough
/// to press once `SETTLE` has played is gui_smoke's on odin (H1); when
/// the drag presses is the driver's unit test's.
#[test]
fn the_smoke_seam_drag_drags_the_seam() {
    let _t = timed("the_smoke_seam_drag_drags_the_seam");
    let gpu = common::gpu();
    let dir = common::tmp().join("smoke-seam-drag");
    std::fs::create_dir_all(&dir).unwrap();
    let args = |name: &str, seam_drag: Option<f64>| SmokeArgs {
        clip: common::insv_small().to_path_buf(),
        // Of the clip's 1 s: the run's seconds end it, not the clip.
        seconds: 0.6,
        out: dir.join(format!("{name}.json")),
        screenshot: None,
        export: None,
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses: false,
        yaw: Some(90.0),
        seam_drag,
    };
    let docs = smoke_docs();
    let said = |name: &str, run: &InsvRun| {
        let r = &run.doc["result"];
        eprintln!(
            "{name}: played {} s, ended {}, seam_drag {}, a drag up at the end of {} passes \
             over {:.3} s, history {:?}, warnings {}",
            r["played_s"],
            r["ended"],
            r["seam_drag"],
            run.held.0,
            run.held.1,
            run.labels,
            run.doc["warnings"]
        );
    };

    let drag = insv_run(&gpu, &args("dragged", Some(0.2)));
    said("dragged", &drag);
    dragged(&drag, &docs).unwrap();
    assert!(drag.held.0 > 1, "the drag up over {} passes", drag.held.0);

    let plain = insv_run(&gpu, &args("undragged", None));
    said("undragged", &plain);
    assert_eq!(plain.doc["ok"], true, "{}", plain.doc);
    assert!(
        plain.doc["result"]["seam_drag"].is_null(),
        "{}",
        plain.doc["result"]["seam_drag"]
    );
    let why = must_fail("the run with no seam drag", dragged(&plain, &docs));
    eprintln!("no seam drag: {why}");
}
