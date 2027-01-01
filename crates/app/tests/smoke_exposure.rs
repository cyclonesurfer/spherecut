//! `--smoke-exposure` under kittest, with no compositor (M3 plan 13.5's
//! gui_smoke with an Auto analysis pending; M3.17): on synth's small
//! `.insv`, a run asked for the exposure analysis plays with it pending,
//! standing aside, from its start to its end.
//!
//! In a binary of its own, as tests/smoke_seam_drag.rs is, so that its
//! windows don't run beside tests/smoke.rs's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::Duration;

use common::{smoke_app, smoke_docs, undocumented};
use serde_json::Value;
use spherecut_app::smoke::SmokeArgs;
use spherecut_testkit::control::must_fail;

/// The analysis pending from the run's start to its end, at most the
/// frame in flight of each lens decoded, no warning, and the result's
/// keys in `docs`.
fn stood_aside(doc: &Value, docs: &str) -> Result<(), String> {
    let r = &doc["result"];
    let a = &r["analysis"];
    let mut no = Vec::new();
    if doc["ok"] != true || r["stitched"] != true {
        no.push(format!("ok {}, stitched {}", doc["ok"], r["stitched"]));
    }
    if a["pending_at_start"] != true
        || a["pending_at_end"] != true
        || a["decoded"].as_u64().is_none_or(|n| n > 2)
    {
        no.push(format!("analysis {a}"));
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

/// Three runs of 0.8 s on the small `.insv`, each its own window: asked
/// for the analysis, [`stood_aside`]; the controls, asked for it with the
/// analysis let run on beside the play (`Controls::exposure_unpaced`),
/// and not asked, whose document has no `analysis`.
#[test]
fn the_smoke_run_plays_with_its_analysis_standing_aside() {
    let gpu = common::gpu();
    let dir = common::tmp().join("smoke-exposure");
    std::fs::create_dir_all(&dir).unwrap();
    let docs = smoke_docs();
    let run = |name: &str, asked: bool, unpaced: bool| -> Value {
        let args = SmokeArgs {
            clip: common::insv_small().to_path_buf(),
            // Of the clip's 1 s: the run's seconds end it, not the clip.
            seconds: 0.8,
            out: dir.join(format!("{name}.json")),
            screenshot: None,
            export: None,
            decoder: None,
            decode_floor: None,
            control_ui_waits: false,
            raw_lenses: false,
            yaw: None,
            seam_drag: None,
        };
        let rs = common::render_state(&gpu);
        let mut app = smoke_app(&gpu, &rs, args.clone());
        app.smoke.as_mut().unwrap().set_exposure(asked);
        app.state.controls.exposure_unpaced = unpaced;
        let mut h = common::harness(app, &rs, [960.0, 600.0], 1.0);
        common::step_until(
            &mut h,
            Duration::from_secs(60),
            "the smoke run's end",
            |a| a.smoke.as_ref().unwrap().done(),
        );
        let doc = common::read_json(&args.out);
        eprintln!("{name}: {} {}", doc["result"]["analysis"], doc["warnings"]);
        doc
    };
    stood_aside(&run("asked", true, false), &docs).unwrap();
    let why = must_fail(
        "the analysis let run on beside the play",
        stood_aside(&run("unpaced", true, true), &docs),
    );
    eprintln!("unpaced: {why}");
    let plain = run("plain", false, false);
    assert!(plain["result"].get("analysis").is_none(), "{plain}");
    must_fail("a run not asked for it", stood_aside(&plain, &docs));
}
