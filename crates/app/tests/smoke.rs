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
use std::time::Duration;

use egui_kittest::Harness;
use spherecut_app::smoke::{SCHEMA, SCREENSHOT_WIDTH, SmokeArgs, SmokeDriver, SmokeExport};
use spherecut_app::{Settings, SpherecutApp};
use spherecut_core::project::Aspect;
use spherecut_export::Preset;
use spherecut_media::backend::FfmpegBackend;
use spherecut_media::encode::{MuxedAs, mux_video_streams_as};
use spherecut_playback::{VaapiDrain, vaapi_drain_from_env};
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
    // Nothing held decode back, nor made the UI wait for it (D40).
    assert_eq!(
        r["asked"],
        serde_json::json!({"decoder": null, "decode_floor_ms": null, "control_ui_waits": false})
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
/// locked pair records.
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
    // `muxed`.
    let run = |muxed: MuxedAs, name: &str, seconds: f64| {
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
        r.clone()
    };
    let r = run(MuxedAs::Mp4, "lenses.mp4", 10.0);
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
    let r = run(MuxedAs::Matroska, "lenses.mkv", 0.5);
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
}

#[test]
#[ignore = "M3.10 unit (d)"]
fn the_smoke_run_plays_a_camera_file_stitched_and_as_raw_lenses() {
    todo!()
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
