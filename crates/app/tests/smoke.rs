//! The smoke driver (M1 plan section 12, item 5) under kittest, with no
//! compositor: it waits for the clip's first frame, plays it, takes the
//! screenshot, writes the JSON hw-test reads and asks the window to
//! close; and a clip that can't open ends the run with its error's code.
//! The VA-API drain runs as it does by default (download, which
//! software decode never runs) and the gate probe, a diagnostic, is off,
//! but where a test asks otherwise, whatever the environment says.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use spherecut_app::fine_tune::SEAM_DRAG_STEP;
use spherecut_app::smoke::{
    EXPORT_SPAN, SCHEMA, SCREENSHOT_WIDTH, SmokeArgs, SmokeDriver, SmokeExport,
};
use spherecut_app::{Settings, SpherecutApp};
use spherecut_core::project::{
    AnyValue, Aspect, Edit, INITIAL_VIEW, Orient, Orientation, Project, Source, file,
};
use spherecut_core::{Rational, Time};
use spherecut_export::Preset;
use spherecut_export::source::{Refusal, refusal};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
use spherecut_media::encode::{MuxedAs, mux_video_streams_as};
use spherecut_media::probe::probe;
use spherecut_media::project::project_media;
use spherecut_playback::{VaapiDrain, vaapi_drain_from_env};
use spherecut_sphere::orient::Ypr;
use spherecut_synth::media::{self, Codec, Spec};
use spherecut_testkit::control::must_fail;

/// The grid at 30 fps for 3 s: the run plays half of it.
fn clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        media::write(
            &Spec {
                name: "grid-smoke".into(),
                width: 1024,
                height: 512,
                frames: 90,
                codec: Codec::H264Lossless,
                spherical: true,
                ..Spec::default()
            },
            common::tmp(),
        )
        .unwrap()
    })
}

fn smoke_app(
    gpu: &spherecut_render::Gpu,
    rs: &egui_wgpu::RenderState,
    args: SmokeArgs,
) -> SpherecutApp {
    // The drain as with `SPHERECUT_VAAPI_DRAIN` unset.
    smoke_app_with(gpu, rs, args, vaapi_drain_from_env(|_| None), None)
}

/// [`smoke_app`] with the VA-API drain `drain` and the gate probe every
/// `probe`.
fn smoke_app_with(
    gpu: &spherecut_render::Gpu,
    rs: &egui_wgpu::RenderState,
    args: SmokeArgs,
    drain: VaapiDrain,
    probe: Option<Duration>,
) -> SpherecutApp {
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.settings = Settings {
        overlay: true,
        ..Settings::default()
    };
    parts.config.vaapi_drain = drain;
    parts.open = vec![args.clip.clone()];
    let mut app = SpherecutApp::new(parts);
    let mut driver = SmokeDriver::new(args, format!("{:?}", rs.target_format));
    driver.set_gate_probe(probe);
    app.smoke = Some(driver);
    app
}

/// A document of a run as it is by default, on software decode: the
/// drain named `download`, its block there with nothing drained, and no
/// probe.
fn the_default(r: &serde_json::Value) -> bool {
    r["vaapi_drain"] == "download"
        && r["drain"]
            == serde_json::json!({
                "waited_per_download": {"p50": null, "max": null},
                "errors": 0, "overflow": 0, "unavailable": 0,
            })
        && r["stages"]["drain"]["samples"] == 0
        && r.get("probe").is_none()
}

/// `docs/cli-json.md`'s section on the smoke run.
#[expect(clippy::disallowed_methods, reason = "a test reads the docs")]
fn smoke_docs() -> String {
    let all = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli-json.md"),
    )
    .unwrap();
    let from = all.find("## `spherecut --smoke").unwrap();
    let rest = &all[from..];
    let len = rest[1..].find("\n## ").map_or(rest.len(), |n| n + 1);
    rest[..len].to_string()
}

/// The keys of `v`'s objects, and of the objects in them, that `docs`
/// doesn't name in backquotes.
fn undocumented(docs: &str, v: &serde_json::Value) -> Vec<String> {
    let mut missing = Vec::new();
    for (k, inner) in v.as_object().into_iter().flatten() {
        if !docs.contains(&format!("`{k}`")) {
            missing.push(k.clone());
        }
        missing.extend(undocumented(docs, inner));
    }
    missing
}

/// Whether `job`, a `[t_s, ms]` of the probe's `over_8ms`, was submitted
/// within a run of `played` seconds and took over 8 ms, as the document
/// rounds it: to a hundredth, so a job just over 8 ms reads 8.0.
fn a_slow_job_of(job: &serde_json::Value, played: f64) -> bool {
    let (t, l) = (job[0].as_f64().unwrap(), job[1].as_f64().unwrap());
    (0.0..=played).contains(&t) && l >= 8.0
}

/// Step as a display would until the run has written its document.
fn run_to_end(h: &mut Harness<'_, SpherecutApp>) {
    common::step_until(h, Duration::from_secs(60), "the smoke run's end", |a| {
        a.smoke.as_ref().unwrap().done()
    });
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test reads the document between steps"
)]
fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn the_smoke_run_plays_measures_shoots_and_writes() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let dir = common::tmp().join("smoke-ok");
    std::fs::create_dir_all(&dir).unwrap();
    let args = SmokeArgs {
        clip: clip().to_path_buf(),
        seconds: 1.5,
        out: dir.join("smoke.json"),
        screenshot: Some(dir.join("smoke.png")),
        export: None,
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses: false,
        yaw: None,
        seam_drag: None,
    };
    let app = smoke_app(&gpu, &rs, args.clone());
    // 1600 × 1000 pixels: the screenshot comes out 960 × 600.
    let mut h = common::harness(app, &rs, [1280.0, 800.0], 1.25);
    run_to_end(&mut h);
    assert_eq!(h.state().smoke.as_ref().unwrap().outcome(), Some(&Ok(())));
    // The window was asked to close, once.
    h.step();

    let doc = read_json(&args.out);
    eprintln!("{}", serde_json::to_string_pretty(&doc).unwrap());
    assert_eq!(doc["schema"], SCHEMA);
    assert_eq!(doc["ok"], true);
    assert!(doc.get("error").is_none());
    let r = &doc["result"];
    assert_eq!(r["clip"], clip().display().to_string());
    assert_eq!(r["seconds"], 1.5);
    // Nothing held decode back, nor made the UI wait for it (D40), and
    // nothing was asked of a camera's file (M3.10).
    assert_eq!(
        r["asked"],
        serde_json::json!({
            "decoder": null, "decode_floor_ms": null, "control_ui_waits": false,
            "raw_lenses": false, "yaw": null,
        })
    );
    let played = r["played_s"].as_f64().unwrap();
    assert!((1.5..4.0).contains(&played), "played {played} s");
    assert_eq!(r["adapter"]["cpu"], true);
    assert!(
        r["adapter"]["name"].as_str().unwrap().contains("llvmpipe"),
        "{}",
        r["adapter"]
    );
    assert_eq!(r["surface_format"], format!("{:?}", rs.target_format));
    assert_eq!(r["scale"], 1.25);
    assert_eq!(r["window"], serde_json::json!([1600, 1000]));
    let rect = h.state().state.viewer_rect.unwrap();
    let px = |v: f32| (v * 1.25).round() as u64;
    assert_eq!(
        r["viewer"],
        serde_json::json!([px(rect.width()), px(rect.height())])
    );
    // No winit here: no refresh rate, and every pass ran the UI.
    assert!(r["refresh_hz"].is_null());
    let ui = &r["ui"];
    assert!(ui["frames"].as_u64().unwrap() >= 5, "{ui}");
    assert_eq!(ui["frames"], ui["passes"]);
    assert_eq!(ui["presented"], 1.0);
    for k in ["p50", "p95", "p99", "max"] {
        assert!(ui[k].as_f64().is_some_and(|v| v > 0.0), "ui {k}: {ui}");
    }
    let frames = &r["frames"];
    assert!(frames["shown"].as_u64().unwrap() >= 5, "{frames}");
    assert!(frames["expected"].as_f64().unwrap() > 40.0, "{frames}");
    // What the presents' cadence passed over, apart from the drops (as
    // many as lavapipe's pace makes); one stream has no lock.
    assert!(frames["skipped"].as_u64().is_some(), "{frames}");
    assert!(r["lock"].is_null(), "{}", r["lock"]);
    // Late passes are late for a refresh rate, which kittest hasn't.
    assert_eq!(r["late"], serde_json::json!([]));
    assert_eq!(r["streams"][0]["decoder"], "software");
    assert!(
        r["streams"][0]["format"]
            .as_str()
            .unwrap()
            .starts_with("h264 1024×512")
    );
    assert_eq!(r["raw_view"], false);
    // The drain as by default, which software decode never runs, and no
    // gate probe; the drain's keys are named in `docs/cli-json.md`, which
    // without the drain's row doesn't name them.
    assert!(the_default(r), "{r}");
    let docs = smoke_docs();
    let drain = serde_json::json!({"vaapi_drain": r["vaapi_drain"], "drain": r["drain"]});
    let missing = undocumented(&docs, &drain);
    assert!(
        missing.is_empty(),
        "docs/cli-json.md doesn't name {missing:?}"
    );
    let without: Vec<&str> = docs
        .lines()
        .filter(|l| !l.starts_with("| `drain` |"))
        .collect();
    must_fail(
        "the docs without the drain's row",
        undocumented(&without.join("\n"), &drain).is_empty(),
    );
    // Every stage's numbers over the run, none of them missed.
    let stages = r["stages"].as_object().unwrap();
    for name in [
        "decode",
        "upload_cpu",
        "upload_gpu",
        "render_cpu",
        "render_gpu",
        "ui_frame",
        "shown_interval",
    ] {
        let st = &stages[name];
        assert!(st["samples"].as_u64().unwrap() > 0, "{name}: {st}");
        assert_eq!(st["missed"], 0, "{name}: {st}");
        assert!(st["p95"].as_f64().unwrap() >= st["p50"].as_f64().unwrap());
    }
    assert!(!stages.contains_key("av_offset"));
    // One interval a pass, the first pass's before the run.
    assert_eq!(stages["ui_frame"]["samples"], ui["frames"]);
    assert!(r["av"]["samples"].as_u64().unwrap() > 0, "{}", r["av"]);
    // How late lavapipe's frames come depends on the machine's load, so
    // the offset's own rule is av_sync.rs's; here its fields hold.
    let av_median = r["av"]["median_ms"].as_f64().unwrap();
    assert!(r["av"]["p95_abs_ms"].as_f64().unwrap() >= av_median.abs());
    assert!(r["audio"].is_null(), "no audio device here");
    // After the first second, what the gates judge: a part of the run.
    let settled = &r["settled"];
    assert!(settled["from_s"].as_f64().unwrap() >= 1.0, "{settled}");
    for (part, whole) in [
        (&settled["ui"]["frames"], &ui["frames"]),
        (&settled["ui"]["passes"], &ui["passes"]),
        (&settled["frames"]["shown"], &r["frames"]["shown"]),
        (&settled["frames"]["dropped"], &r["frames"]["dropped"]),
        (&settled["frames"]["skipped"], &r["frames"]["skipped"]),
    ] {
        assert!(
            part.as_u64().unwrap() <= whole.as_u64().unwrap(),
            "{settled}"
        );
    }
    assert!(settled["ui"]["frames"].as_u64().unwrap() > 0, "{settled}");
    // Each pass's own work after the first second too, which the stitched
    // run's gate holds under a period (D53): some of the run's samples
    // (kittest's passes give eframe no `cpu_usage`, so none here; the
    // unit test slices made-up ones), named in the settled part's own row.
    let (work, all_work) = (&settled["ui"]["work"], &ui["work"]);
    assert!(
        work["samples"].as_u64().unwrap() <= all_work["samples"].as_u64().unwrap(),
        "{work} of {all_work}"
    );
    let row = |docs: &str| {
        docs.lines()
            .find(|l| l.starts_with("| `settled` |"))
            .unwrap_or("")
            .to_string()
    };
    let missing = undocumented(&row(&docs), settled);
    assert!(
        missing.is_empty(),
        "docs/cli-json.md's settled row doesn't name {missing:?}"
    );
    must_fail(
        "the settled row without `work`",
        undocumented(&row(&docs).replace("`work`", "work"), settled).is_empty(),
    );
    assert!(r["cache"]["bytes"].as_u64().unwrap() > 0);
    assert!(r["slots"]["active"].as_u64().unwrap() > 0);
    assert_eq!(r["blocked_on_ui_thread"], 0);

    // The screenshot: downscaled, the aspect kept, a picture.
    assert_eq!(
        r["screenshot"],
        args.screenshot.as_ref().unwrap().display().to_string()
    );
    assert_eq!(r["screenshot_size"], serde_json::json!([960, 600]));
    let png = image::open(args.screenshot.as_ref().unwrap())
        .unwrap()
        .to_rgb8();
    assert_eq!(png.dimensions(), (SCREENSHOT_WIDTH, 600));
    let colours: std::collections::HashSet<[u8; 3]> = png.pixels().map(|p| p.0).collect();
    assert!(colours.len() > 500, "{} colours", colours.len());
    assert!(
        doc["warnings"].as_array().unwrap().is_empty(),
        "{}",
        doc["warnings"]
    );
}

/// At an output other than the project's, with motion blur on, as hw-test's
/// item 22 run asks (there an 8K 360; here a square 1080, which lavapipe
/// and libx264 make quickly).
#[test]
fn the_smoke_run_exports_while_it_plays_then_stops_and_waits_for_the_export() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let dir = common::tmp().join("smoke-export");
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("export.mp4");
    let _ = std::fs::remove_file(&out);
    let args = SmokeArgs {
        clip: clip().to_path_buf(),
        seconds: 1.5,
        out: dir.join("smoke.json"),
        screenshot: None,
        export: Some(SmokeExport {
            preset: Some(Preset::Flat {
                aspect: Aspect::Square,
                short_side: 1080,
            }),
            blur: true,
            ..SmokeExport::to(out.clone())
        }),
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses: false,
        yaw: None,
        seam_drag: None,
    };
    let app = smoke_app(&gpu, &rs, args.clone());
    let mut h = common::harness(app, &rs, [960.0, 600.0], 1.0);
    common::step_until(
        &mut h,
        Duration::from_secs(180),
        "the smoke run's end",
        |a| a.smoke.as_ref().unwrap().done(),
    );
    assert_eq!(h.state().smoke.as_ref().unwrap().outcome(), Some(&Ok(())));
    let doc = read_json(&args.out);
    let e = &doc["result"]["export"];
    eprintln!("{}", serde_json::to_string_pretty(e).unwrap());
    assert_eq!(e["ok"], true, "{e}");
    assert_eq!(e["output"], out.display().to_string());
    // The clip's first 2 s at its 30 fps, at the preset asked for.
    assert_eq!(e["frames"], 60);
    assert_eq!(e["preset"], "flat-1x1-1080");
    assert_eq!(e["motion_blur"], true);
    assert_eq!(e["size"], serde_json::json!([1080, 1080]));
    assert!(e["stages_s"]["render"].as_f64().unwrap() > 0.0, "{e}");
    let project = h.state().state.reframe.doc.as_ref().unwrap();
    assert!(project.project.the_sequence().export.motion_blur);
    // The pan the blur samples: a second orientation key at the span's
    // end.
    let keys = &project.clip().view.orientation.keys;
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert_eq!(keys[1].at.to_secs_f64(), 2.0);
    assert!(out.is_file());
    assert!(e["encoder"].as_str().is_some_and(|n| !n.is_empty()), "{e}");
    let w = &e["while_running"];
    let (from, to) = (w["from_s"].as_f64().unwrap(), w["to_s"].as_f64().unwrap());
    // From the first second, until it ended.
    assert!(from >= 1.0 && to > from, "{w}");
    assert!(w["ui"]["frames"].as_u64().unwrap() > 0, "{w}");
    // No refresh rate here: every pass was expected, and ran the UI.
    assert_eq!(w["ui"]["presented"], 1.0);
    // The run played its 1.5 s and stopped there; the export, which
    // stands aside while the viewer plays (D56), ran on after, and the
    // run waited for it. Its time while the viewer played ends there too.
    let played = doc["result"]["played_s"].as_f64().unwrap();
    // Well short of the export's 20 s or so on lavapipe.
    assert!(
        played >= args.seconds && played < args.seconds + 5.0,
        "{played}"
    );
    assert!(played >= to, "{played} {to}");
    assert!(e["aside"].as_u64().is_some(), "{e}");
    if let Some(after) = e["after_playing_s"].as_f64() {
        assert!(after >= 0.0, "{e}");
    }
    // Its edits left the project unsaved, and still the window closes
    // without asking (a prompt would hold it open until the watchdog).
    assert!(project.dirty());
    h.step();
    assert!(h.state_mut().state.close_requested());
    assert!(h.state().state.reframe.confirm.is_none());
}

/// With the VA-API drain off and the gate probe every 4 ms: the document
/// names the drain, with nothing it did, and lists the probe's jobs
/// submitted while the run played, timed from its start.
///
/// The probe's keys are named in `docs/cli-json.md`.
///
/// Controls: this document fails the check of a run as it is by default;
/// and the docs without the probe's row fail the keys' check.
#[test]
fn the_smoke_run_names_the_drain_and_reports_the_gate_probe() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let dir = common::tmp().join("smoke-probe");
    std::fs::create_dir_all(&dir).unwrap();
    let args = SmokeArgs {
        clip: clip().to_path_buf(),
        seconds: 2.0,
        out: dir.join("smoke.json"),
        screenshot: None,
        export: None,
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses: false,
        yaw: None,
        seam_drag: None,
    };
    let app = smoke_app_with(
        &gpu,
        &rs,
        args.clone(),
        VaapiDrain::Off,
        Some(Duration::from_millis(4)),
    );
    let mut h = common::harness(app, &rs, [800.0, 600.0], 1.0);
    run_to_end(&mut h);
    assert_eq!(h.state().smoke.as_ref().unwrap().outcome(), Some(&Ok(())));
    let doc = read_json(&args.out);
    let r = &doc["result"];
    eprintln!(
        "{}\n{}",
        r["probe"],
        serde_json::to_string_pretty(&r["drain"]).unwrap()
    );
    // Off: named, and no block of what it did.
    assert_eq!(r["vaapi_drain"], "off");
    assert!(r.get("drain").is_none(), "{}", r["drain"]);
    assert_eq!(r["stages"]["drain"]["samples"], 0);
    let p = &r["probe"];
    assert_eq!(p["period_ms"], 4.0);
    let played = r["played_s"].as_f64().unwrap();
    let n = p["n"].as_u64().unwrap();
    // A job every 4 ms while it played, but for those the probe skipped
    // while it waited: on lavapipe, which runs each submission on the
    // thread that submits it, behind the UI's frames and the gate, so
    // under this file's other tests as few as 79 in 2.1 s.
    assert!(
        n >= 20 && (n as f64) <= played * 250.0 + 1.0,
        "{n} jobs in {played} s"
    );
    let ms = |k: &str| p[k].as_f64().unwrap();
    assert!(ms("p50") <= ms("p99") && ms("p99") <= ms("max"), "{p}");
    let over = p["over_8ms"].as_array().unwrap();
    for job in over {
        assert!(a_slow_job_of(job, played), "{job}");
    }
    // A job of 8.004 ms is over 8 ms and listed to a hundredth as 8.0.
    assert!(a_slow_job_of(&serde_json::json!([0.5, 8.0]), played));
    must_fail(
        "a job listed under 8 ms",
        a_slow_job_of(&serde_json::json!([0.5, 7.99]), played),
    );
    must_fail(
        "a job listed after the run",
        a_slow_job_of(&serde_json::json!([played + 0.1, 9.0]), played),
    );
    assert!(
        over.windows(2)
            .all(|w| w[0][0].as_f64() <= w[1][0].as_f64()),
        "in the order submitted"
    );
    assert_eq!(p["over_8ms_dropped"], 0);
    assert_eq!(p["unfinished"], 0);
    must_fail("a run with the drain off and the probe on", the_default(r));

    let docs = smoke_docs();
    let new = serde_json::json!({"vaapi_drain": r["vaapi_drain"], "probe": r["probe"]});
    let missing = undocumented(&docs, &new);
    assert!(
        missing.is_empty(),
        "docs/cli-json.md doesn't name {missing:?}"
    );
    let without: Vec<&str> = docs
        .lines()
        .filter(|l| !l.starts_with("| `probe` |"))
        .collect();
    must_fail(
        "the docs without the probe's row",
        undocumented(&without.join("\n"), &new).is_empty(),
    );
}

#[test]
fn a_clip_that_cant_open_ends_the_run_with_its_code() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let dir = common::tmp().join("smoke-missing");
    std::fs::create_dir_all(&dir).unwrap();
    let args = SmokeArgs {
        clip: dir.join("not-there.mp4"),
        seconds: 1.0,
        out: dir.join("smoke.json"),
        screenshot: Some(dir.join("smoke.png")),
        export: None,
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses: false,
        yaw: None,
        seam_drag: None,
    };
    let mut h = common::harness(smoke_app(&gpu, &rs, args.clone()), &rs, [800.0, 600.0], 1.0);
    run_to_end(&mut h);
    let Some(Err((code, message))) = h.state().smoke.as_ref().unwrap().outcome().cloned() else {
        panic!("the run didn't fail");
    };
    let doc = read_json(&args.out);
    assert_eq!(doc["schema"], SCHEMA);
    assert_eq!(doc["ok"], false);
    assert_eq!(doc["error"]["code"], code);
    assert_eq!(doc["error"]["message"], message);
    assert!(doc.get("result").is_none());
    assert!(!args.screenshot.unwrap().exists());
    eprintln!("{code}: {message}");
}

/// A camera's raw file: the run starts once the probe has opened both
/// lenses, and measures them side by side. An MP4 pair locks (M3 plan
/// section 9): the document says so, no present shows the lenses at
/// different frames, nothing resyncs, and `pair_wait` is recorded at the
/// presents. Its control, the same lenses in Matroska, which has no
/// tables to compare: refused by name, and no `pair_wait`, which only a
/// locked pair records. Then the MP4 pair with `--smoke-yaw 90`, which
/// has no project whose view it could turn: the run plays on, and the
/// document says why in its one warning (the M3.10 review's R21), where
/// the run without a yaw, given to the same check, has none. The arms
/// for a first view key that aims and for a project that refuses the
/// turn stay untested.
#[test]
fn the_smoke_run_plays_a_cameras_lenses_together() {
    let gpu = common::gpu();
    let dir = common::tmp().join("smoke-lenses");
    std::fs::create_dir_all(&dir).unwrap();
    let lens = |name: &str, pattern| {
        media::write(
            &Spec {
                name: name.into(),
                pattern,
                width: 384,
                height: 384,
                frames: 45,
                codec: Codec::H264Lossless,
                ..Spec::default()
            },
            &dir,
        )
        .unwrap()
    };
    let a = lens("lens-a", spherecut_synth::Pattern::Grid);
    let b = lens("lens-b", spherecut_synth::Pattern::Seam);
    // The run's document, played for `seconds` of the pair muxed as
    // `muxed`, the view turned by `yaw`.
    let run = |muxed: MuxedAs, name: &str, seconds: f64, yaw: Option<f64>| {
        let clip =
            mux_video_streams_as(&[a.as_path(), b.as_path()], &dir.join(name), muxed).unwrap();
        let args = SmokeArgs {
            clip,
            seconds,
            out: dir.join(format!("{name}.json")),
            screenshot: None,
            export: None,
            decoder: None,
            decode_floor: None,
            control_ui_waits: false,
            raw_lenses: false,
            yaw,
            seam_drag: None,
        };
        let rs = common::render_state(&gpu);
        let mut h = common::harness(smoke_app(&gpu, &rs, args.clone()), &rs, [800.0, 600.0], 1.0);
        run_to_end(&mut h);
        let doc = read_json(&args.out);
        assert_eq!(doc["ok"], true, "{doc}");
        let r = &doc["result"];
        assert_eq!(r["raw_view"], true);
        assert_eq!(
            r["streams"].as_array().unwrap().len(),
            2,
            "{}",
            r["streams"]
        );
        doc
    };
    let plain = run(MuxedAs::Mp4, "lenses.mp4", 10.0, None);
    let r = &plain["result"];
    assert_eq!(
        r["lock"],
        serde_json::json!({"status": "locked", "field": null})
    );
    assert_eq!(r["ended"], true);
    // To the end of 1.5 s: each of the 45 pairs shown, or passed over
    // where lavapipe was late under load. A locked pair's frames shown
    // count once a lens, what it passed over once a pair.
    let frames = &r["frames"];
    let count = |k: &str| frames[k].as_u64().unwrap();
    let pairs = count("shown") / 2;
    assert!(pairs >= 10, "{frames}");
    assert!(
        pairs + count("dropped") + count("skipped") >= 40,
        "{frames}"
    );
    assert_eq!(frames["unpaired"], 0, "{frames}");
    assert_eq!(frames["pair_resyncs"], 0, "{frames}");
    let waits = &r["stages"]["pair_wait"];
    assert!(waits["samples"].as_u64().unwrap() > 0, "{waits}");

    // Control: the Matroska pair opens unlocked.
    let mkv = run(MuxedAs::Matroska, "lenses.mkv", 0.5, None);
    let r = &mkv["result"];
    must_fail("the Matroska pair locked", r["lock"]["status"] == "locked");
    assert_eq!(
        r["lock"],
        serde_json::json!({"status": "refused", "field": "timing"})
    );
    must_fail(
        "an unlocked pair recorded pair_wait",
        r["stages"]["pair_wait"]["samples"].as_u64().unwrap() > 0,
    );
    eprintln!("unlocked: {} unpaired", r["frames"]["unpaired"]);

    // A yaw with no project to turn: played, and said.
    let not_applied = |doc: &serde_json::Value| {
        let r = &doc["result"];
        let want = serde_json::json!([
            "--smoke-yaw 90: not applied: the run has no project whose view it could turn"
        ]);
        if doc["ok"] == true
            && r["played_s"].as_f64().is_some_and(|p| p > 0.0)
            && r["asked"]["yaw"] == 90.0
            && doc["warnings"] == want
        {
            Ok(())
        } else {
            Err(format!(
                "ok {}, played {} s, asked {}, warnings {}",
                doc["ok"], r["played_s"], r["asked"], doc["warnings"]
            ))
        }
    };
    let yawed = run(MuxedAs::Mp4, "lenses-yaw.mp4", 0.5, Some(90.0));
    not_applied(&yawed).unwrap();
    assert_eq!(yawed["result"]["lock"]["status"], "locked");
    let why = must_fail("the run with no yaw asked", not_applied(&plain));
    eprintln!("no yaw: {why}");
}

/// What a run on [`common::insv_small`] left: its document, the key the
/// viewer last painted, and the project's first view before the run's
/// edit turned it, as that edit's undo has it (none without the edit).
struct InsvRun {
    doc: serde_json::Value,
    key: Option<spherecut_app::viewer::DrawKey>,
    unturned: Option<Orientation>,
    /// The project as the run left it.
    project: Project,
    /// The history's labels, oldest first, to its cursor.
    labels: Vec<String>,
    /// The undo of the first step labelled [`SEAM_DRAG_STEP`], if any.
    drag_undo: Option<Vec<Edit>>,
    /// The passes a seam drag was up at their end, and the seconds from
    /// the first of them to the last: the drag as it ran.
    held: (usize, f64),
}

/// The run `args` asks for on [`common::insv_small`], to its end in a
/// window of 960 × 600 points.
fn insv_run(gpu: &spherecut_render::Gpu, args: &SmokeArgs) -> InsvRun {
    insv_run_within(gpu, args, Duration::from_secs(60))
}

/// [`insv_run`], its end waited on for at most `wait`.
fn insv_run_within(gpu: &spherecut_render::Gpu, args: &SmokeArgs, wait: Duration) -> InsvRun {
    let rs = common::render_state(gpu);
    let mut h = common::harness(smoke_app(gpu, &rs, args.clone()), &rs, [960.0, 600.0], 1.0);
    let mut held = Vec::new();
    common::step_until(&mut h, wait, "the smoke run's end", |a| {
        if a.state.reframe.stitch.seam_drag.is_some() {
            held.push(Instant::now());
        }
        a.smoke.as_ref().unwrap().done()
    });
    assert_eq!(h.state().smoke.as_ref().unwrap().outcome(), Some(&Ok(())));
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    let steps = &doc.history.steps()[..doc.history.cursor()];
    let labels = steps.iter().map(|s| s.label.clone()).collect();
    let drag_undo = steps
        .iter()
        .find(|s| s.label == SEAM_DRAG_STEP)
        .map(|s| s.inverse.clone());
    let turn: Vec<_> = doc
        .history
        .steps()
        .iter()
        .filter(|s| s.label == "Turn the view")
        .collect();
    assert!(turn.len() <= 1, "{turn:?}");
    let unturned = turn.first().map(|s| match &s.inverse[..] {
        [
            Edit::SetKey {
                value: Some(AnyValue::Orientation(Orient::View(o))),
                ..
            },
        ] => *o,
        other => panic!("the turn's undo is {other:?}"),
    });
    InsvRun {
        doc: read_json(&args.out),
        key: common::last_drawn(&rs),
        unturned,
        project: doc.project.clone(),
        labels,
        drag_undo,
        held: (
            held.len(),
            match (held.first(), held.last()) {
                (Some(a), Some(b)) => b.duration_since(*a).as_secs_f64(),
                _ => 0.0,
            },
        ),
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

/// Whether `q`, a view's orientation, is `from` turned `deg` in yaw, its
/// pitch and roll kept.
fn turned_by(q: glam::DQuat, from: Orientation, deg: f64) -> bool {
    let [y0, p0, r0] = from.ypr_deg();
    let y = Ypr::from_quat(q);
    let [y1, p1, r1] = [y.yaw, y.pitch, y.roll].map(f64::to_degrees);
    let dy = (y1 - y0 - deg).rem_euclid(360.0);
    dy.min(360.0 - dy) < 1e-6 && (p1 - p0).abs() < 1e-6 && (r1 - r0).abs() < 1e-6
}

/// A camera's raw file through the smoke run, twice, each run its own
/// window (M3 plan 13.5's Tier 2h sentence, here on synth's small
/// `.insv`: two lenses of 384², 30 frames at 30 fps, 1 s).
///
/// First with `--smoke-yaw 90`: the run waits for the open to end and
/// the pair to show stitched, turns the view by one edit of the first
/// key and plays once a key with the turned view is painted. The
/// document says stitched and no raw view, the lenses locked, nothing
/// unpaired or resynced, what was asked, each lens's own decode times,
/// the screenshot, no warning, and every key named in the docs, a
/// stream's too; the last key painted is the doc's first view turned 90°.
/// Then with `--smoke-raw-lenses`: the same pair, still locked, shown as
/// its lenses. Then stitched, on the file's 3 s twin
/// (`common::insv_long`), with View ▸ Raw lenses turned on part way
/// through the play for a few passes and off again, so that it ends
/// stitched: the document says not stitched (`stitched` holds only for a
/// run stitched at every pass, the M3.10 review's R20), and no raw view
/// at the end, the lenses locked throughout.
///
/// Controls: each document given to the other's checks, the first's to
/// the third's too; the unturned first view given to the yaw's check;
/// and a key the docs don't name given to the docs' check.
#[test]
fn the_smoke_run_plays_a_camera_file_stitched_and_as_raw_lenses() {
    let gpu = common::gpu();
    let dir = common::tmp().join("smoke-insv");
    std::fs::create_dir_all(&dir).unwrap();
    let args = |name: &str, raw_lenses: bool, yaw: Option<f64>| SmokeArgs {
        clip: common::insv_small().to_path_buf(),
        // Of the clip's 1 s: the run's seconds end it, not the clip.
        seconds: 0.6,
        out: dir.join(format!("{name}.json")),
        screenshot: Some(dir.join(format!("{name}.png"))),
        export: None,
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses,
        yaw,
        seam_drag: None,
    };
    let stitched = |r: &serde_json::Value| r["stitched"] == true && r["raw_view"] == false;
    let raw = |r: &serde_json::Value| r["stitched"] == false && r["raw_view"] == true;
    let docs = smoke_docs();

    // Stitched, the view turned onto the seam.
    let yawed = args("smoke-stitched-yaw90", false, Some(90.0));
    let InsvRun {
        doc, key, unturned, ..
    } = insv_run(&gpu, &yawed);
    eprintln!("{}", serde_json::to_string_pretty(&doc).unwrap());
    assert_eq!(doc["ok"], true, "{doc}");
    let r = &doc["result"];
    eprintln!("stitched: played {} s, ended {}", r["played_s"], r["ended"]);
    assert!(stitched(r), "{r}");
    assert_eq!(
        r["lock"],
        serde_json::json!({"status": "locked", "field": null})
    );
    assert_eq!(r["frames"]["unpaired"], 0, "{}", r["frames"]);
    assert_eq!(r["frames"]["pair_resyncs"], 0, "{}", r["frames"]);
    assert_eq!(r["asked"]["yaw"], 90.0);
    assert_eq!(r["asked"]["raw_lenses"], false);
    let streams = r["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 2, "{streams:?}");
    for st in streams {
        let d = &st["decode_ms"];
        assert!(d["recorded"].as_u64().is_some_and(|n| n > 0), "{d}");
        assert!(d["p50"].as_f64().is_some() && d["max"].as_f64() >= d["p50"].as_f64());
    }
    assert!(yawed.screenshot.as_ref().unwrap().exists());
    assert_eq!(r["screenshot_size"], serde_json::json!([960, 600]));
    assert!(
        doc["warnings"].as_array().unwrap().is_empty(),
        "{}",
        doc["warnings"]
    );
    for v in [r, &r["streams"][0]] {
        let missing = undocumented(&docs, v);
        assert!(
            missing.is_empty(),
            "docs/cli-json.md doesn't name {missing:?}"
        );
    }
    let made_up = serde_json::json!({"seam_cost_ms": 1.0});
    must_fail(
        "a key the docs don't name",
        undocumented(&docs, &made_up).is_empty(),
    );
    // The last key painted: a pair's, its view the doc's first view
    // before the run's edit turned 90°, as that edit's undo has it.
    let key = key.unwrap();
    assert_ne!(key.frames[0].stream, key.frames[1].stream, "{key:?}");
    let first = unturned.unwrap();
    assert!(turned_by(key.view.orientation, first, 90.0), "{key:?}");
    must_fail(
        "the unturned first view read as turned",
        turned_by(first.quat(), first, 90.0),
    );

    // As its lenses: the same pair, still locked.
    let lensed = args("smoke-raw-lenses", true, None);
    let InsvRun {
        doc: lens_doc,
        unturned,
        ..
    } = insv_run(&gpu, &lensed);
    assert!(unturned.is_none(), "no yaw, no edit");
    assert_eq!(lens_doc["ok"], true, "{lens_doc}");
    let l = &lens_doc["result"];
    eprintln!(
        "raw lenses: played {} s, ended {}",
        l["played_s"], l["ended"]
    );
    assert!(raw(l), "{l}");
    assert_eq!(l["lock"]["status"], "locked", "{}", l["lock"]);
    assert_eq!(l["asked"]["raw_lenses"], true);
    assert!(l["asked"]["yaw"].is_null(), "{}", l["asked"]);
    assert!(lensed.screenshot.as_ref().unwrap().exists());
    assert_eq!(
        l["screenshot"],
        lensed.screenshot.as_ref().unwrap().display().to_string()
    );

    // Each document given to the other's checks.
    must_fail("the raw lenses' run read as stitched", stitched(l));
    must_fail("the stitched run read as raw lenses", raw(r));

    // Stitched, the stitch lost part way for a few passes and back by the
    // end.
    let lost_part_way = |r: &serde_json::Value| {
        if r["stitched"] == false && r["raw_view"] == false && r["lock"]["status"] == "locked" {
            Ok(())
        } else {
            Err(format!(
                "stitched {}, raw view {}, lock {}",
                r["stitched"], r["raw_view"], r["lock"]
            ))
        }
    };
    // On the 3 s twin, its seconds 2.5: the four passes from the play's
    // start to the stitch's return take about 0.4 s on lavapipe, and up
    // to the small file's 0.6 s when the binary's other tests share the
    // machine.
    let part_way = SmokeArgs {
        clip: common::insv_long().to_path_buf(),
        seconds: 2.5,
        ..args("smoke-stitch-lost", false, None)
    };
    let rs = common::render_state(&gpu);
    let mut h = common::harness(
        smoke_app(&gpu, &rs, part_way.clone()),
        &rs,
        [960.0, 600.0],
        1.0,
    );
    let wait = Duration::from_secs(60);
    common::step_until(&mut h, wait, "the run playing stitched", |a| {
        a.smoke.as_ref().unwrap().playing() && a.state.stitched()
    });
    h.state_mut().state.raw_lenses = true;
    for _ in 0..3 {
        h.step();
    }
    assert!(!h.state().state.stitched());
    h.state_mut().state.raw_lenses = false;
    common::step_until(&mut h, wait, "the pair stitched again", |a| {
        a.state.stitched()
    });
    assert!(
        h.state().smoke.as_ref().unwrap().playing(),
        "the run's seconds were up before the stitch came back"
    );
    run_to_end(&mut h);
    assert!(h.state().state.stitched(), "the run ended stitched");
    let lost_doc = read_json(&part_way.out);
    assert_eq!(lost_doc["ok"], true, "{lost_doc}");
    lost_part_way(&lost_doc["result"]).unwrap();
    let why = must_fail("the run stitched throughout", lost_part_way(r));
    eprintln!("stitched throughout: {why}");
}

/// The watchdog's exit, as a test sees it: the status, on a channel.
fn exit_hook() -> (
    spherecut_app::smoke::ExitHook,
    std::sync::mpsc::Receiver<i32>,
) {
    let (tx, rx) = std::sync::mpsc::channel();
    (
        Box::new(move |code| {
            let _ = tx.send(code);
        }),
        rx,
    )
}

/// A window that has no UI pass, as on a locked GNOME session, where
/// the UI thread waits in presenting: the watchdog writes why and exits.
#[test]
fn the_watchdog_ends_a_run_whose_window_has_no_pass() {
    let dir = common::tmp().join("smoke-stuck");
    std::fs::create_dir_all(&dir).unwrap();
    let args = SmokeArgs {
        clip: clip().to_path_buf(),
        seconds: 1.0,
        out: dir.join("smoke.json"),
        screenshot: Some(dir.join("smoke.png")),
        export: None,
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses: false,
        yaw: None,
        seam_drag: None,
    };
    let mut d = SmokeDriver::new(args.clone(), "Bgra8UnormSrgb".into());
    let (hook, exited) = exit_hook();
    d.watch(Duration::from_millis(300), hook);
    assert_eq!(exited.recv_timeout(Duration::from_secs(20)), Ok(1));
    let doc = read_json(&args.out);
    assert_eq!(doc["schema"], SCHEMA);
    assert_eq!(doc["ok"], false);
    assert_eq!(doc["error"]["code"], "timed_out");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with(
            "the window had no UI pass in the 0.3 s after it opened, nor did eframe's logic: \
             the UI thread is stuck"
        ),
        "{message}"
    );
    assert!(!args.screenshot.unwrap().exists());
    drop(d);
}

/// eframe's logic alone, as for a window the compositor hides: the
/// watchdog says that it ran.
#[test]
fn the_watchdog_tells_a_hidden_window_from_a_stuck_one() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let dir = common::tmp().join("smoke-hidden");
    std::fs::create_dir_all(&dir).unwrap();
    let args = SmokeArgs {
        clip: clip().to_path_buf(),
        seconds: 1.0,
        out: dir.join("smoke.json"),
        screenshot: None,
        export: None,
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses: false,
        yaw: None,
        seam_drag: None,
    };
    let mut h = common::harness(smoke_app(&gpu, &rs, args.clone()), &rs, [800.0, 600.0], 1.0);
    // One UI pass, then logic alone.
    let (hook, exited) = exit_hook();
    h.state_mut()
        .smoke
        .as_mut()
        .unwrap()
        .watch(Duration::from_secs(5), hook);
    h.step();
    let app = h.state_mut();
    let code = loop {
        app.logic(&egui::Context::default());
        match exited.recv_timeout(Duration::from_millis(20)) {
            Ok(code) => break code,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(e) => panic!("{e}"),
        }
    };
    assert_eq!(code, 1);
    let doc = read_json(&args.out);
    assert_eq!(doc["error"]["code"], "timed_out");
    let message = doc["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("the window's UI passes stopped ")
            && message.contains(" s after it opened, while ")
            && message.contains(", and none came for 5 s, though eframe's logic ran ")
            && message.contains("the compositor shows nothing of the window"),
        "{message}"
    );
}

/// A run longer than the stall goes on while its passes come, writes
/// its own document, which the watchdog leaves alone, and past the
/// stall with the window still open is only exited.
#[test]
fn the_watchdog_leaves_a_finished_runs_document() {
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let dir = common::tmp().join("smoke-watched");
    std::fs::create_dir_all(&dir).unwrap();
    let args = SmokeArgs {
        clip: clip().to_path_buf(),
        // To the clip's end, 3 s in.
        seconds: 10.0,
        out: dir.join("smoke.json"),
        screenshot: None,
        export: None,
        decoder: None,
        decode_floor: None,
        control_ui_waits: false,
        raw_lenses: false,
        yaw: None,
        seam_drag: None,
    };
    let mut h = common::harness(smoke_app(&gpu, &rs, args.clone()), &rs, [800.0, 600.0], 1.0);
    let (hook, exited) = exit_hook();
    // Shorter than the run, longer than lavapipe's slowest pass here.
    let stall = Duration::from_secs(2);
    h.state_mut().smoke.as_mut().unwrap().watch(stall, hook);
    run_to_end(&mut h);
    assert_eq!(h.state().smoke.as_ref().unwrap().outcome(), Some(&Ok(())));
    assert_eq!(
        exited.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty),
        "the watchdog fired while the passes came"
    );
    assert_eq!(read_json(&args.out)["ok"], true);
    // The window "didn't close": nothing here ends the process.
    assert_eq!(exited.recv_timeout(stall * 3), Ok(1));
    assert_eq!(read_json(&args.out)["ok"], true);
}

/// Whether `doc`, a smoke run's document, says the run played stitched
/// and its export ended whole and checked with `frames` frames, its file
/// at `out`.
fn exported_stitched(doc: &serde_json::Value, out: &Path, frames: u64) -> Result<(), String> {
    let (r, e) = (&doc["result"], &doc["result"]["export"]);
    let mut why = Vec::new();
    if doc["ok"] != true {
        why.push(format!("the run's ok {}", doc["ok"]));
    }
    if r["stitched"] != true {
        why.push(format!("stitched {}", r["stitched"]));
    }
    if e["ok"] != true {
        why.push(format!(
            "the export's ok {}, its error {}",
            e["ok"], e["error"]
        ));
    }
    if e["frames"] != frames {
        why.push(format!("{} frames", e["frames"]));
    }
    if !out.is_file() {
        why.push(format!("{} isn't there", out.display()));
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("; "))
    }
}

/// Whether `doc`'s export was refused in exactly `words`, with nothing
/// written at `out`.
fn refused_in(doc: &serde_json::Value, words: &str, out: &Path) -> Result<(), String> {
    let e = &doc["result"]["export"];
    let mut why = Vec::new();
    if e["ok"] != false || e["error"] != words {
        why.push(format!(
            "the export's ok {}, its error {}",
            e["ok"], e["error"]
        ));
    }
    if out.exists() {
        why.push(format!("{} was written", out.display()));
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("; "))
    }
}

/// A camera's pair exported stitched from the smoke run (M3 plan 22.1's
/// M3.11 row; 13.5's Tier 2h sentence's export), on synth's small `.insv`
/// (two lenses of 384², 30 frames at 30 fps, 1 s): `--smoke-yaw 90` and
/// `--smoke-export` at the flat 1:1 1080 preset, its window 960 × 600.
/// The document says ok and stitched, and the export ok with the span's
/// 30 frames, its file there ([`exported_stitched`]). The file is within
/// rung 4's flat floor (`RUNG4_FLAT_X264`) of the library's export of
/// the run's own project, as the run left it, its trim set to the run's
/// span ([`common::matches_library`]): so the run's export is the view
/// the run turned onto the seam, stitched as the library stitches.
///
/// Then a run of a project of the same file whose source is set to
/// equirect (a project made before M3, saved as a `.spherecut` the run
/// opens): its export is refused in `Refusal::EquirectOfPair`'s words
/// (through `spherecut_export::source`, on the test's own probe), with
/// nothing written ([`refused_in`]).
///
/// Controls: the library's export of the run's project with the turn
/// undone (its first key as the turn's undo has it), given to the same
/// comparison, must miss; and each document given to the other's check.
#[test]
fn the_smoke_run_exports_a_camera_file_stitched() {
    let began = Instant::now();
    let gpu = common::gpu();
    let dir = common::tmp().join("smoke-insv-export");
    std::fs::create_dir_all(&dir).unwrap();
    let small = common::insv_small();
    let args = |name: &str, clip: &Path, yaw: Option<f64>| {
        let out = dir.join(format!("{name}.mp4"));
        let _ = std::fs::remove_file(&out);
        SmokeArgs {
            clip: clip.to_path_buf(),
            // Not what ends this run: with an export the run plays until
            // it has settled (`SETTLE`, 1 s), then starts the export and
            // runs on until the export ends (`export_step`), so it
            // outlasts these seconds.
            seconds: 0.6,
            out: dir.join(format!("{name}.json")),
            screenshot: None,
            export: Some(SmokeExport {
                preset: Some(Preset::Flat {
                    aspect: Aspect::Square,
                    short_side: 1080,
                }),
                ..SmokeExport::to(out)
            }),
            decoder: None,
            decode_floor: None,
            control_ui_waits: false,
            raw_lenses: false,
            yaw,
            seam_drag: None,
        }
    };
    let wait = Duration::from_secs(180);

    // Stitched, turned onto the seam, exported.
    let yawed = args("smoke-export-yaw90", small, Some(90.0));
    let out = yawed.export.as_ref().unwrap().output.clone();
    let run = insv_run_within(&gpu, &yawed, wait);
    let ran = began.elapsed().as_secs_f64();
    let e = &run.doc["result"]["export"];
    eprintln!("{}", serde_json::to_string_pretty(e).unwrap());
    eprintln!(
        "the stitched run: played {} s, ended {}",
        run.doc["result"]["played_s"], run.doc["result"]["ended"]
    );
    exported_stitched(&run.doc, &out, 30).unwrap();
    assert_eq!(run.doc["result"]["asked"]["yaw"], 90.0);
    assert_eq!(e["preset"], "flat-1x1-1080");
    let span = |p: &Project| -> Project {
        let clip = p.the_clip();
        let trim = clip.source;
        let span = Time::seconds(Rational::new(EXPORT_SPAN.as_millis() as i64, 1000).unwrap());
        let end = trim.start.checked_add(span).unwrap().min(trim.end);
        let mut p = p.clone();
        p.apply(&[Edit::SetTrim {
            clip: clip.id,
            start: Some(trim.start),
            end: Some(end),
        }])
        .unwrap();
        p
    };
    let library = dir.join("library.mp4");
    let since = Instant::now();
    common::library_export(&span(&run.project), &library);
    let library_s = since.elapsed().as_secs_f64();
    let worst = common::matches_library(
        "the smoke run's export",
        &out,
        &library,
        common::RUNG4_FLAT_X264,
    )
    .unwrap();
    eprintln!(
        "the smoke run's export: the worst frame {worst:?}; the run {ran:.3} s, the library's \
         export {library_s:.3} s"
    );

    // Control: the library's export with the turn undone.
    let unturned = run.unturned.expect("the run's turn");
    let mut back = span(&run.project);
    let first = back.the_clip().view.orientation.keys[0].id;
    back.apply(&[Edit::SetKey {
        key: first,
        at: None,
        value: Some(AnyValue::Orientation(Orient::View(unturned))),
        ease: None,
        spin: None,
    }])
    .unwrap();
    let unturned_library = dir.join("library-unturned.mp4");
    common::library_export(&back, &unturned_library);
    let why = must_fail(
        "the library's unturned export matches the run's",
        common::matches_library(
            "the library's unturned export",
            &out,
            &unturned_library,
            common::RUNG4_FLAT_X264,
        ),
    );
    eprintln!("the unturned control: {why}");

    // A project of the file whose source is equirect: refused.
    let report = probe(small).unwrap();
    let tracks = report.camera_file.lenses.as_ref().expect("lenses").tracks;
    let request = VideoRequest {
        stream: Some(tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(small, &request)
        .unwrap()
        .info()
        .clone();
    let media = project_media(spherecut_media::Source::path(small), small, &info).unwrap();
    assert_eq!(media.source, Source::default(), "an equirect source");
    let words = refusal(&media, &report)
        .expect("a refusal")
        .message(&media.path);
    assert_eq!(words, Refusal::EquirectOfPair { lenses: 2 }.message(small));
    let equirect = dir.join("equirect.spherecut");
    file::save(&Project::untitled(media, INITIAL_VIEW).unwrap(), &equirect).unwrap();
    let flat = args("smoke-export-equirect", &equirect, None);
    let refused_out = flat.export.as_ref().unwrap().output.clone();
    let refused_run = insv_run_within(&gpu, &flat, wait);
    eprintln!(
        "{}",
        serde_json::to_string_pretty(&refused_run.doc["result"]["export"]).unwrap()
    );
    eprintln!(
        "the equirect project's run: played {} s, ended {}",
        refused_run.doc["result"]["played_s"], refused_run.doc["result"]["ended"]
    );
    refused_in(&refused_run.doc, &words, &refused_out).unwrap();

    // Each document given to the other's check.
    let why = must_fail(
        "the equirect project's run exported stitched",
        exported_stitched(&refused_run.doc, &refused_out, 30),
    );
    eprintln!("the equirect run, as stitched: {why}");
    let why = must_fail(
        "the stitched run's export was refused",
        refused_in(&run.doc, &words, &out),
    );
    eprintln!("the stitched run, as refused: {why}");
    eprintln!(
        "the_smoke_run_exports_a_camera_file_stitched: {:.3} s against M3 plan 19.6's \
         \"export parity and controls ≤ 15 s (M3.11)\", of unit (d)'s 2 s for its window tests \
         and this one",
        began.elapsed().as_secs_f64()
    );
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
/// given to [`dragged`] (no step, `seam_drag` null).
#[test]
fn the_smoke_seam_drag_drags_the_seam() {
    let began = Instant::now();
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
    eprintln!(
        "the_smoke_seam_drag_drags_the_seam: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}
