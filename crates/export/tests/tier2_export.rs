//! Tier 2: the export on the machine's GPU and its VA-API encoders (M2
//! plan section 11).
//!
//! - `export_vaapi_matches_software`: each format doctor's encode checks
//!   find working on VA-API (H.264, HEVC Main and Main 10, AV1, and AV1
//!   in 10 bits where AV1 works), exported through the VA-API encoder
//!   alone and through its software counterpart, the same project each
//!   time, both against the parity reference rendered on the same GPU.
//!   The VA-API encoders are held to odin's measures less 3 dB and
//!   0.003, the software ones to PLAN's 40 dB and 0.98 (theirs are Tier
//!   1's); the measures go in the report's notes. The source decodes on
//!   VA-API: a decode that fell back fails the test. Every export decodes
//!   at the output's size (odin's VCN 4 padded a 1080 × 1080 AV1 to
//!   1088 × 1082), and where AV1 works, a square one goes to libsvtav1,
//!   which `auto` says.
//!
//!   It and the next three note, for each file they export, what F052's
//!   `color` check found (`note_color`: the tags, each the one the
//!   encoder asked for, since the export fails closed where one differs;
//!   a file with no `color` check fails the test): M3.11's H4.
//! - `export_360_8k_vaapi`: 2 s of the 8K perf clip to 360 at 7680×3840,
//!   in AV1 where doctor finds av1_vaapi working, else HEVC: V1 and V2
//!   read back, and A1's `check` passing it for `youtube_360`. Its frames
//!   a second and bitrate are recorded (`360 8k export <encoder>`).
//! - `bench_export_4k30_vaapi`: a reframed 4K30 export (flat 3840×2160,
//!   H.264 at High, the flat default) of 10 s of the 5.7K perf clip, and
//!   of the first `.lrv` proxy among the samples where there is one:
//!   frames a second, each stage's time a frame, and the same in HEVC
//!   and as a draft. The gate is the default's 30 fps (PLAN's real-time
//!   criterion). After them, F095's row (`export 4k30 h264_vaapi high,
//!   vulkan video decode`): the default's project decoding its single
//!   stream (HEVC Main) on Vulkan Video download, recorded and gating
//!   nothing. Where doctor's decode checks find Vulkan Video can't decode
//!   HEVC Main, the row is noted as not measured with doctor's verdict and
//!   the test skips, naming it, after the gate's assert; where they find
//!   it can, a run that decoded elsewhere is noted as not measured with
//!   the path it found, and its path is asserted after the gate's. Each
//!   row notes the machine's memory as each run began and its change
//!   over the run (F094).
//! - `bench_export_vaapi_levels`: section 8.3's table, each of Mesa's
//!   quality levels in H.264 and HEVC (and AV1 where it works) at 4K
//!   from the 5.7K clip: its speed, its worst luma PSNR against the
//!   reference and its bitrate.
//! - `bench_export_4k30_from_insv`: a camera's files made projects through
//!   the camera path (`camera_project`: the X5 row's provisional
//!   geometry, the default tune, gains off), flat 3840×2160 looking 90°
//!   of yaw onto a side seam, in H.264 at High through VA-API, decoded
//!   where doctor's decode checks pick (run once, its time a row of its
//!   own, `export decode checks`): the whole 5.7K30 twin of the perf pair
//!   and all of clip 8 (`tripod_seam`), each a warm-up and
//!   `SPHERECUT_BENCH_RUNS` runs (`measure_insv`), each run in a child
//!   process of its own (`export_insv_child`), so that its peak RSS growth
//!   is measured as K3's was. Each row records fps
//!   over the whole export, each stage's ms a frame, each run's peak RSS
//!   growth (K3's bound for its path noted beside the 8K30 row's), the
//!   decode path and the memory over each run (F094). Each row must
//!   decode where the chooser picks from the checks, then run at 30 fps
//!   or more; a missing clip 8 leaves its row not measured and the test
//!   skipped, once the 5.7K30 row is recorded and judged.
//! - `stitched_export_matches_preview`: every frame of clip 1
//!   (`clip1_8k30`) made a project through the camera path, decoded
//!   where doctor's checks pick, exported flat 3840×2160 on a side seam
//!   and 360 at 3840×1920 through h264_vaapi and hevc_vaapi, against the
//!   pair reference of the lenses decoded in software through a rig the
//!   test builds from the file's calibration and the built-in table's
//!   geometry (real footage has no truth, so the reference and the export
//!   share the probe and the table), at M2's VA-API floors; each export's
//!   worst and median are noted, and what its `color` check found.
//!   Controls on the flat H.264 export, each required to miss: lens 1 a
//!   frame late, both late, and gains of 1.25 and 0.8.
//! - `rung4_on_the_hardware_adapter`: rung 4's four cells of 11.5's
//!   fixture (tests/stitched.rs), exported on the hardware adapter,
//!   decoded where doctor's checks pick, and on lavapipe in software, each
//!   at its blessed floor (tests/common); each output through h264_vaapi
//!   and hevc_vaapi at M2's floors; and the first pair's still on the
//!   hardware adapter against lavapipe's by D86's rule across drivers
//!   (`compare::AcrossDrivers`). The tune dropped must miss each cell's
//!   floor and the rule, and the hardware adapter's still with lens B
//!   yawed 0.05° must miss the rule.
//! - `stabilized_export_matches_preview` (M4.10): 4 s of clip 9's
//!   fastest turns (`handheld_flips`, frames 270 to 389) at Lock, flat on
//!   a side seam and 360 through h264_vaapi and hevc_vaapi, against the
//!   pair reference turned by `S` at lens 0's shown frame, at M2's VA-API
//!   floors; each span's Off export beside it, judged unturned and gating
//!   nothing; control: references turned by the next frame's `S`.
//! - `bench_export_4k30_from_insv_locked` (M4.10):
//!   `bench_export_4k30_from_insv`'s two projects at Off and at Lock, the
//!   Lock rows turned in every run, at 30 fps or more and within 2 % of
//!   Off; controls: the Off row as turned, a rate 3 % under Off's.
//!
//! Where VA-API encoding is off (`hw::vaapi_encode_off`, D81: on AMD
//! GPUs, whose VCN 4 hung encoding on Mesa 26.2.7 and Linux 7.3.4), no
//! test here encodes on VA-API: doctor's encode checks find nothing
//! working, so the tests that read them skip or leave their rows not
//! measured; `bench_export_4k30_vaapi`, `bench_export_4k30_from_insv` and
//! `stitched_export_matches_preview` skip with its reason
//! (`require_vaapi_encoding`); and rung 4 leaves out its VA-API exports,
//! saying why.
//!
//! The rung 4 and clip 1 tests note each line they print (each export,
//! each judgement and each control's miss) with `bench::note`, so that
//! hw-test's report holds them: it runs Tier 2 without `--nocapture`,
//! and drops what a passing test prints to stderr.
//!
//! Five tests run at Tier 1, in plain `cargo test`:
//!
//! - `the_insv_bench_measures_a_small_pair`: the bench's twin on synth's
//!   small camera file, 4 frames on lavapipe in software, a warm-up and
//!   one run, each in a child process of its own: the row's shape
//!   (`row_shape`) and the decode path's check (`decoded_on`), each with
//!   its controls, not the speed.
//! - `the_preview_judge_reads_a_turning_pair_a_stretch_at_a_time`: the
//!   clip 1 and rung 4 tests' judge (`judge_pair`, reading the lenses a
//!   stretch at a time through `LensReader`) and their reference rig
//!   (`reference_rig`), on an export of a small camera file whose rig
//!   turns, against the whole file judged at once, with controls.
//! - `the_rule_across_drivers_fails_on_each_of_its_arms`: rung 4's
//!   still judge (`across_drivers`, D86's rule) on copies of a still of
//!   the small turning camera file (not rung 4's fixture) that fail each
//!   of its four arms alone, and on stills of lens B yawed 1° and 0.05°.
//! - `the_f095_row_runs_where_doctor_finds_vulkan_video_decoding`: F095's
//!   row's gate (`vulkan_decodes`) on made-up decode checks, with a
//!   control for each way doctor can find Vulkan Video doesn't decode.
//! - `the_color_note_reads_the_files_color_check`: H4's color note's
//!   reading (`color_found`) of a file's checks, with two controls: the
//!   checks without a `color` check, and no checks.
//!
//! `export_insv_child` is not ignored either, but is no test of its
//! own: it is `bench_export_4k30_from_insv`'s child hook, and does
//! nothing unless `SPHERECUT_INSV_EXPORT_RUN` hands it a run.
//!
//! Run the Tier 2 tests with `cargo xtask hw-test`; plain `cargo test`
//! lists them as ignored.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use common::{
    RUNG4_360_X264, RUNG4_360_X265, RUNG4_FLAT_X264, RUNG4_FLAT_X265, Scratch, frames, grid, held,
    lens_frames, luma, measure, media_path, open, orient, pair_references, project, reference_luma,
    references_on, run, secs, with_encoder, worst,
};
use serde_json::{Value, json};
use spherecut_agent::Roots;
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::tools::Spherecut;
use spherecut_core::cancel::StopToken;
use spherecut_core::project::{
    AnyKeys, Aspect, AudioChoice, Codec, Ease, Edit, EncoderChoice, ExportSettings, Gains,
    INITIAL_VIEW, Key, KeyId, Orientation, Output, Project, Quality, Range, Stabilize,
    StabilizeMode,
};
use spherecut_core::time::{FrameRate, Time};
use spherecut_export::encoder::quality_level::{
    BALANCED, HIGH_QUALITY, PRE_ENCODE, QUALITY, VALID, VBAQ,
};
use spherecut_export::warning::codes;
use spherecut_export::{
    Checked, DecodeReport, Decoder, ExportFault, ExportJob, Fallback, FramePlan, Report, StabLog,
    StageTimes,
};
use spherecut_media::backend::{
    DecodeMode, FfmpegBackend, MediaBackend, NextFrame, SeekMode, SeekOutcome, VideoFrame,
    VideoRequest,
};
use spherecut_media::doctor::{self, Check, CheckResult, Options};
use spherecut_media::hw::{self, GpuIds};
use spherecut_media::motion;
use spherecut_media::mp4;
use spherecut_media::probe::{self, ProbeReport};
use spherecut_media::project::{camera_source, project_media, table_geometry, trailer_source};
use spherecut_media::spherical;
use spherecut_render::compare::{self, Plane, psnr_plane};
use spherecut_render::output::frame_views_at;
use spherecut_render::reference::sphere_dir;
use spherecut_render::{
    AdapterChoice, Filter, Gpu, Image, LensFrame, Pixels, Placement, PlaneSource, RenderError,
    SourceFrames, StillOptions, StillRenderer, YuvLayout,
};
use spherecut_sphere::DQuat;
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::rig::{Rig, Tune};
use spherecut_synth::insv::{InsvSpec, Records, write_insv};
use spherecut_synth::lens::{x5_like, x5_like_planted};
use spherecut_synth::media::{self as synth, PERF_5K7_8BIT, PERF_8K_8BIT};
use spherecut_synth::project::{moving_spec, stitch_fixture};
use spherecut_testkit::control::must_fail;
use spherecut_testkit::memory::{self, CLEAR_REFS, MemoryRecord, peak_rss_growth_kib};
use spherecut_testkit::{bench, samples, tier2};

/// PLAN's least: the software encoders' floor here (theirs are Tier 1's),
/// and a VA-API format's until odin measures it.
const PLAN_FLOORS: (f64, f64) = (40.0, 0.98);

/// `line` printed, and noted under the report's Benchmarks section
/// (`bench::note`): hw-test runs the Tier 2 tests without `--nocapture`,
/// so a passing test's printed lines never reach its report, and only
/// what goes to `SPHERECUT_BENCH_OUT` does.
fn say(line: &str) {
    eprintln!("{line}");
    bench::note(line);
}

/// The GPU the tests render on: `SPHERECUT_ADAPTER`'s, else the best
/// there is; a skip when that is a CPU or there is none. One that is
/// there and won't give a device fails.
fn hardware_gpu() -> Gpu {
    tier2::require_hw_run();
    let choice = AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto);
    match Gpu::headless(&choice) {
        Ok(gpu) if gpu.caps.is_cpu => {
            tier2::skip(format!("{choice} is a CPU adapter, {}", gpu.caps.info.name))
        }
        Ok(gpu) => gpu,
        Err(e @ (RenderError::NoAdapter { .. } | RenderError::AdapterNotFound { .. })) => {
            tier2::skip(format!("no GPU ({choice}): {e}"))
        }
        Err(e) => panic!("{choice} won't open a device: {e}"),
    }
}

/// The render node the export takes for `gpu`: its PCI bus id's.
fn node_of(gpu: &Gpu) -> PathBuf {
    let info = &gpu.caps.info;
    let ids = GpuIds {
        pci_bus_id: info.device_pci_bus_id.clone(),
        vendor: info.vendor,
        device: info.device,
    };
    hw::render_node(Some(&ids), None).path
}

/// Skips, saying why, where VA-API encoding is off on `gpu`'s node
/// (`hw::vaapi_encode_off`, D81: AMD GPUs), for a test that asks for
/// VA-API's encoders by name.
#[track_caller]
fn require_vaapi_encoding(gpu: &Gpu) {
    if let Some(why) = hw::vaapi_encode_off(&node_of(gpu)) {
        tier2::skip(why);
    }
}

/// Doctor's encode checks on `gpu`'s node: the formats whose VA-API
/// encoder works, and the rest with why not.
fn vaapi_formats(gpu: &Gpu) -> (Vec<String>, Vec<String>) {
    let node = node_of(gpu);
    if !node.exists() {
        tier2::skip(format!("no DRM render node at {}", node.display()));
    }
    let report = doctor::run_with(
        &node,
        Options {
            query_packages: false,
        },
    );
    let (works, not): (Vec<_>, Vec<_>) = report
        .encode_checks
        .iter()
        .partition(|c| c.result == CheckResult::Works);
    let why = |c: &doctor::Check| {
        format!(
            "{} ({}): {:?}, {}",
            c.format,
            c.codec,
            c.result,
            c.reason.as_deref().unwrap_or("no reason")
        )
    };
    (
        works.iter().map(|c| c.format.clone()).collect(),
        not.iter().map(|c| why(c)).collect(),
    )
}

/// The trim from the start to `end`.
fn first(end: Time) -> Range {
    Range {
        start: Time::ZERO,
        end,
    }
}

/// `project` at `encoder`, exported on `gpu` to `out`.
fn export_on(gpu: &Gpu, project: &Project, encoder: EncoderChoice, out: &Path) -> Report {
    let mut p = project.clone();
    with_encoder(&mut p, encoder);
    run(ExportJob::new(p, out, gpu.clone()))
        .unwrap_or_else(|e| panic!("{} through {encoder:?}: {e}", out.display()))
}

/// What F052's `color` check found among a finished file's `checks`:
/// the tags it read, each the one the encoder asked for (the export fails
/// closed where one differs), or why there is none.
fn color_found(checks: &[Checked]) -> Result<&str, String> {
    checks
        .iter()
        .find(|c| c.name == "color")
        .map(|c| c.found.as_str())
        .ok_or_else(|| {
            let names: Vec<&str> = checks.iter().map(|c| c.name).collect();
            format!("no color check among the file's checks {names:?}")
        })
}

/// H4's line for the report: F052's `color` check of the file `what`
/// names, which its export `r` passed ([`color_found`]), noted; a file
/// whose checks hold no `color` fails the test.
fn note_color(what: &str, r: &Report) {
    let found = color_found(&r.checks).unwrap_or_else(|why| panic!("{what}: {why}"));
    bench::note(format!("{what}: F052's color check passed: {found}"));
}

/// The worst luma PSNR and SSIM of `out`, `project`'s export, against
/// the reference on `gpu`, every frame.
fn worst_against_reference(gpu: &Gpu, project: &Project, out: &Path, yuv: YuvLayout) -> (f64, f64) {
    let got = frames(out);
    let (w, h) = project.the_sequence().output.size();
    for g in &got {
        let (gw, gh, _) = luma(g.as_ref());
        assert_eq!(
            (gw, gh),
            (w as usize, h as usize),
            "{} decodes at another size than the output's: the encoder padded it",
            out.display()
        );
    }
    let src = frames(&media_path(project));
    let all: Vec<u64> = (0..got.len() as u64).collect();
    let want = references_on(gpu, project, &src, yuv, &all);
    let m = measure(
        got.iter()
            .map(|g| g.as_ref())
            .zip(want.iter().map(Vec::as_slice)),
    );
    worst(&m)
}

/// One format of `export_vaapi_matches_software`.
struct Case {
    /// Doctor's name for it.
    format: &'static str,
    codec: Codec,
    /// The grid's name, codec and bits, as the parity tests make them.
    source: (&'static str, synth::Codec, u32),
    output: Output,
    end: Time,
    /// The planes the reference is in: 8 or 10 bits, whose luma is the
    /// encoder's.
    yuv: YuvLayout,
    encoders: (&'static str, &'static str),
    /// The VA-API encoder's worst luma PSNR and SSIM: odin's (RX 7600,
    /// Mesa's radeonsi, 2026-10-31) less 3 dB and 0.003, else PLAN's.
    floor: (f64, f64),
}

fn cases() -> Vec<Case> {
    let flat = Output::Flat {
        aspect: Aspect::Wide,
        short_side: 1080,
    };
    // AV1 on VA-API takes no size it would pad (64 × 16 on VCN 4).
    let wide_1440 = Output::Flat {
        aspect: Aspect::Wide,
        short_side: 1440,
    };
    let sphere = Output::Equirect {
        width: 3840,
        orientation: Orientation::from_ypr(Ypr::from_degrees(30.0, 0.0, 0.0)).unwrap(),
    };
    let eight = ("parity-grid-h264-8", synth::Codec::H264, 8);
    let ten = ("parity-grid-hevc-10", synth::Codec::Hevc, 10);
    let case = |format, codec, source, output, end, yuv, encoders, floor| Case {
        format,
        codec,
        source,
        output,
        end,
        yuv,
        encoders,
        floor,
    };
    let (h264, hevc, av1) = (
        ("h264_vaapi", "libx264"),
        ("hevc_vaapi", "libx265"),
        ("av1_vaapi", "libsvtav1"),
    );
    let (two, half) = (Time::from_secs(2), secs(1, 2));
    // odin measured 50.78 dB and 0.99729, 53.15 and 0.99808, 54.30 and
    // 0.99914, then 49.95 and 0.99673, 47.28 and 0.99663 for AV1.
    vec![
        case(
            "H.264",
            Codec::H264,
            eight,
            flat,
            two,
            YuvLayout::I420,
            h264,
            (47.7, 0.994),
        ),
        case(
            "HEVC Main",
            Codec::Hevc,
            eight,
            flat,
            two,
            YuvLayout::I420,
            hevc,
            (50.1, 0.995),
        ),
        case(
            "HEVC Main 10",
            Codec::Hevc,
            ten,
            sphere,
            half,
            YuvLayout::I010,
            hevc,
            (51.3, 0.996),
        ),
        case(
            "AV1",
            Codec::Av1,
            eight,
            wide_1440,
            half,
            YuvLayout::I420,
            av1,
            (46.9, 0.993),
        ),
        // Doctor checks AV1 in 8 bits; VCN 4 encodes 10 too.
        case(
            "AV1",
            Codec::Av1,
            ten,
            sphere,
            half,
            YuvLayout::I010,
            av1,
            (44.2, 0.993),
        ),
    ]
}

#[test]
#[ignore = "tier2: needs a GPU with VA-API encode"]
fn export_vaapi_matches_software() {
    let gpu = hardware_gpu();
    let (works, not) = vaapi_formats(&gpu);
    bench::note(format!(
        "export parity on {}: VA-API encodes {works:?}; not {not:?}",
        gpu.caps.info.name
    ));
    if works.is_empty() {
        tier2::skip(format!("doctor finds no VA-API encoder working: {not:?}"));
    }
    let scratch = Scratch::new("tier2-parity");
    let mut ran = Vec::new();
    for c in cases()
        .iter()
        .filter(|c| works.iter().any(|w| w == c.format))
    {
        let (grid_name, codec, bits) = c.source;
        let src = grid(grid_name, codec, bits);
        let p = project(&src, first(c.end), c.output, c.codec, 0.0);
        let name = format!("{} from {bits}-bit", c.format);
        let mut measured = Vec::new();
        for (encoder, choice) in [
            (c.encoders.0, EncoderChoice::Vaapi),
            (c.encoders.1, EncoderChoice::Software),
        ] {
            let out = scratch.0.join(format!("{encoder}-{bits}.mp4"));
            let r = export_on(&gpu, &p, choice, &out);
            assert_eq!(r.encoder, encoder, "{name}");
            assert_eq!(r.fallback, None, "{name}: {encoder}");
            note_color(&format!("{name} through {encoder}"), &r);
            assert_eq!(r.ten_bit, c.yuv == YuvLayout::I010, "{name}: {encoder}");
            assert_eq!(
                (r.decode.path, &r.decode.fallback),
                ("vaapi", &None),
                "{name}: the source decodes on VA-API"
            );
            let (psnr, ssim) = worst_against_reference(&gpu, &p, &out, c.yuv);
            let line = format!(
                "{name} through {encoder}: worst luma PSNR {psnr:.2} dB, SSIM {ssim:.5} over {} \
                 frames, {:.1} Mb/s",
                r.frames,
                r.bytes as f64 * 8.0 / r.duration.to_secs_f64() / 1e6
            );
            eprintln!("{line}");
            bench::note(line);
            measured.push((encoder, psnr, ssim));
            std::fs::remove_file(&out).ok();
        }
        for ((encoder, psnr, ssim), floor) in measured.into_iter().zip([c.floor, PLAN_FLOORS]) {
            assert!(
                psnr >= floor.0 && ssim >= floor.1,
                "{name} through {encoder}: worst {psnr:.2} dB, SSIM {ssim:.5}, below {floor:?}"
            );
        }
        ran.push(name);
    }
    // A square AV1 would be padded on VA-API: `auto` exports it through
    // libsvtav1, and says why.
    if works.iter().any(|w| w == "AV1") {
        let src = grid("parity-grid-h264-8", synth::Codec::H264, 8);
        let square = Output::Flat {
            aspect: Aspect::Square,
            short_side: 1080,
        };
        let p = project(&src, first(secs(1, 2)), square, Codec::Av1, 0.0);
        let out = scratch.0.join("av1-square.mp4");
        let r = export_on(&gpu, &p, EncoderChoice::Auto, &out);
        let f = r.fallback.as_ref().expect("no fallback from av1_vaapi");
        assert_eq!(
            (r.encoder, f.from, f.code),
            ("libsvtav1", "av1_vaapi", "hw_unsupported"),
            "{f:?}"
        );
        let (psnr, ssim) = worst_against_reference(&gpu, &p, &out, YuvLayout::I420);
        say(&format!(
            "square AV1 through libsvtav1: worst luma PSNR {psnr:.2} dB, SSIM {ssim:.5}"
        ));
        std::fs::remove_file(&out).ok();
        ran.push("AV1 square, through libsvtav1".into());
    }
    say(&format!("export parity ran {ran:?}"));
}

/// A1's `check` of `file` for `target`: its result.
fn check(dir: &Path, file: &Path, target: &str) -> Value {
    let tools = Spherecut::new(Roots::new(&[dir.to_path_buf()], None).unwrap());
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    let args = json!({"file": file, "target": target});
    tools.call("check", args, &cx).unwrap().result
}

#[test]
#[ignore = "tier2: needs a GPU with VA-API encode and the perf clips"]
fn export_360_8k_vaapi() {
    let clip = tier2::require_perf_clip(&format!("{PERF_8K_8BIT}.mp4"));
    let gpu = hardware_gpu();
    let (works, not) = vaapi_formats(&gpu);
    let (codec, encoder) = if works.iter().any(|w| w == "AV1") {
        (Codec::Av1, "av1_vaapi")
    } else if works.iter().any(|w| w == "HEVC Main") {
        (Codec::Hevc, "hevc_vaapi")
    } else {
        tier2::skip(format!(
            "doctor finds neither AV1 nor HEVC on VA-API: {not:?}"
        ));
    };
    let sphere = Output::Equirect {
        width: 7680,
        orientation: Orientation::IDENTITY,
    };
    let p = project(&clip, first(Time::from_secs(2)), sphere, codec, 0.0);
    let scratch = Scratch::new("tier2-360-8k");
    let out = scratch.0.join("sphere-8k.mp4");
    let r = export_on(&gpu, &p, EncoderChoice::Vaapi, &out);
    assert_eq!((r.encoder, r.size, r.frames), (encoder, (7680, 3840), 60));
    assert_eq!(r.fallback, None);
    note_color(&format!("360 at 7680x3840 through {encoder}"), &r);
    // FFmpeg's own demuxer read the file before it was put in place. The
    // perf clip has no audio, so there is no ffmpeg_ambix.
    let names: Vec<&str> = r.checks.iter().map(|c| c.name).collect();
    for name in ["ffmpeg_sphere", "ffmpeg_log"] {
        assert!(names.contains(&name), "no {name} among {names:?}");
    }
    let fps = r.frames as f64 / r.elapsed.as_secs_f64();
    let mbps = r.bytes as f64 * 8.0 / r.duration.to_secs_f64() / 1e6;
    say(&format!(
        "360 at 7680x3840 through {encoder}: {fps:.1} fps, {mbps:.1} Mb/s, decoded on {}, {:?}",
        r.decode.path, r.stages
    ));
    // The report's rows, beside the line above's note.
    bench::record(&format!("360 8k export {encoder}"), fps, "fps");
    bench::record(&format!("360 8k export {encoder}: bitrate"), mbps, "Mb/s");

    let tree = mp4::read_file(&out).unwrap();
    assert!(tree.damage().is_empty(), "{:?}", tree.damage());
    let kind = |t: &mp4::Mp4Box| mp4::handler_type(t).map(|h| h.0);
    let video = tree.tracks().find(|t| kind(t) == Some(*b"vide")).unwrap();
    let v = spherical::read_track(video);
    let v1 = v.v1.expect("V1");
    assert!(v1.spherical && v1.stitched, "{v1:?}");
    assert_eq!(v1.projection_type.as_deref(), Some("equirectangular"));
    let v2 = v.v2.expect("V2");
    assert_eq!(v2.stereo, Some(spherical::StereoMode::Mono));
    let checked = check(&scratch.0, &out, "youtube_360");
    assert_eq!(checked["pass"], true, "{checked:#}");
}

/// The 4K30 output the bench exports.
const UHD: Output = Output::Flat {
    aspect: Aspect::Wide,
    short_side: 2160,
};

/// The machine's memory over each of an export row's runs (F094), the
/// warm-up first, as the note beside the row's numbers gives it: each
/// run's record as it began, as [`MemoryRecord`] prints it, and its
/// change over the run.
fn memory_note(name: &str, runs: &[[MemoryRecord; 2]]) -> String {
    let each: Vec<String> = runs
        .iter()
        .enumerate()
        .map(|(i, [began, ended])| {
            let run = if i == 0 {
                "warm-up".to_owned()
            } else {
                format!("run {i}")
            };
            format!("{run}: began {began}; over it {}", ended.since(began))
        })
        .collect();
    format!("{name}: memory over each run: {}", each.join("; "))
}

/// [`DecodeReport::path`]'s word for Vulkan Video, the device FFmpeg
/// decodes on before the export downloads the frames.
const VULKAN_VIDEO: &str = "vulkan";

/// F095's row (M3 plan amendment 7): the gate's project, its single
/// stream decoded on Vulkan Video download.
const F095_ROW: &str = "export 4k30 h264_vaapi high, vulkan video decode";

/// Whether an export decoded on `want` ([`DecodeReport::path`]'s word:
/// `vulkan`, `vaapi` or `software`) and never fell back; why not, naming
/// the path it found and the fallback.
fn decoded_on(report: &DecodeReport, want: &str) -> Result<(), String> {
    let fell = report.fallback.as_ref().map(|f| {
        format!(
            ", having fallen back from {} ({}: {})",
            f.from, f.code, f.reason
        )
    });
    match (report.path == want, fell) {
        (true, None) => Ok(()),
        (_, fell) => Err(format!(
            "decoded on {}{}, not on {want} with no fallback",
            report.path,
            fell.unwrap_or_default()
        )),
    }
}

/// Doctor's verdict on Vulkan Video decoding `format` (its
/// [`Check::format`], `None` for a stream no check covers), from its
/// decode `checks`: `Ok` where a Vulkan Video check of `format` works,
/// as [`chosen_path`] reads them, else doctor's words on why not.
fn vulkan_decodes(checks: &[Check], format: Option<&str>) -> Result<(), String> {
    let Some(format) = format else {
        return Err("no check covers the clip's stream".to_owned());
    };
    let found: Vec<&Check> = checks
        .iter()
        .filter(|c| c.format == format && c.path == VULKAN_VIDEO)
        .collect();
    if found.iter().any(|c| c.result == CheckResult::Works) {
        return Ok(());
    }
    if found.is_empty() {
        return Err(format!("doctor has no Vulkan Video check of {format}"));
    }
    let verdicts: Vec<String> = found
        .iter()
        .map(|c| {
            let result = match c.result {
                CheckResult::Works => "works",
                CheckResult::Fails => "fails",
                CheckResult::NotTested => "not tested",
            };
            let fault = c.fault.map_or(String::new(), |f| {
                let f = match f {
                    doctor::Fault::Ffmpeg => "this FFmpeg build",
                    doctor::Fault::Driver => "driver",
                    doctor::Fault::WrongOutput => "wrong output",
                };
                format!(" ({f})")
            });
            format!(
                "doctor's Vulkan Video decode of {format} ({}) {result}: {}{fault}",
                c.codec,
                c.reason.as_deref().unwrap_or("no reason given")
            )
        })
        .collect();
    Err(verdicts.join("; "))
}

/// `project` exported on `gpu` through VA-API alone, its source decoded
/// as `decoder` says, once to warm up and [`bench::runs`] times: frames a
/// second over the whole export, and each stage's time a frame, recorded
/// as `name`'s, noted with the machine's memory as each run began and its
/// change over the run (F094, [`memory_note`]), and the median fps. A run
/// that fails or falls back to a software encoder, or under
/// [`Decoder::Vulkan`] a run that didn't decode on Vulkan Video with no
/// fallback ([`decoded_on`]), records nothing but [`bench::not_measured`]
/// with why, and hands why back: each run's report is looked at as it
/// ends, the warm-up's first, so that a machine that can't decode the
/// clip on Vulkan Video stops after one export.
fn bench_export(
    gpu: &Gpu,
    name: &str,
    project: &Project,
    draft: bool,
    decoder: Decoder,
    dir: &Path,
) -> Result<f64, String> {
    let out = dir.join("bench.mp4");
    let mut fps = Vec::new();
    let mut stages: Vec<StageTimes> = Vec::new();
    let mut records = Vec::new();
    let mut last = None;
    for run_n in 0..=bench::runs() {
        let mut p = project.clone();
        with_encoder(&mut p, EncoderChoice::Vaapi);
        let job = ExportJob {
            draft,
            decoder,
            overwrite: true,
            ..ExportJob::new(p, &out, gpu.clone())
        };
        let began = memory::read();
        let r = run(job);
        records.push([began, memory::read()]);
        let why = match &r {
            Err(e) => Some(e.to_string()),
            Ok(r) => r
                .fallback
                .as_ref()
                .map(|f| format!("the encoder fell back from {}: {}", f.from, f.reason)),
        };
        if let Some(why) = why {
            std::fs::remove_file(&out).ok();
            bench::not_measured(name, &why);
            return Err(format!("{name}: {why}"));
        }
        let r = r.expect("an export that ended");
        if decoder == Decoder::Vulkan
            && let Err(why) = decoded_on(&r.decode, VULKAN_VIDEO)
        {
            std::fs::remove_file(&out).ok();
            bench::not_measured(name, &why);
            return Err(format!("{name}: {why}"));
        }
        if run_n > 0 {
            fps.push(r.frames as f64 / r.elapsed.as_secs_f64());
            stages.push(r.stages);
        }
        last = Some(r);
    }
    std::fs::remove_file(&out).ok();
    let r = last.unwrap();
    bench::note(format!(
        "{name}: {} frames at {}x{} through {}, decoded on {}{}",
        r.frames,
        r.size.0,
        r.size.1,
        r.encoder,
        r.decode.path,
        r.decode
            .fallback
            .as_ref()
            .map_or(String::new(), |f| format!(" (fell back: {})", f.reason)),
    ));
    bench::note(memory_note(name, &records));
    note_color(name, &r);
    bench::record_runs(name, &fps, "fps");
    let per_frame = |d: Duration| d.as_secs_f64() * 1e3 / r.frames as f64;
    for i in 0..parts(&r.stages).len() {
        let stage = parts(&r.stages)[i].0;
        let ms: Vec<f64> = stages.iter().map(|s| per_frame(parts(s)[i].1)).collect();
        bench::record_runs(&format!("{name}: {stage}"), &ms, "ms/frame");
    }
    Ok(bench::percentile(&fps, 50.0).unwrap())
}

/// Each stage's time, named.
fn parts(s: &StageTimes) -> [(&'static str, Duration); 5] {
    [
        ("decode", s.decode),
        ("render", s.render),
        ("readback", s.readback),
        ("encode", s.encode),
        ("finish", s.finish),
    ]
}

/// The first `.lrv` proxy under `dir`, by path.
fn first_lrv(dir: &Path) -> Option<PathBuf> {
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lrv")) {
                found.push(p);
            }
        }
    }
    found.sort();
    found.into_iter().next()
}

#[test]
#[ignore = "tier2: needs a GPU with VA-API encode and the perf clips"]
fn bench_export_4k30_vaapi() {
    let clip = tier2::require_perf_clip(&format!("{PERF_5K7_8BIT}.mp4"));
    let gpu = hardware_gpu();
    require_vaapi_encoding(&gpu);
    bench::note(format!("export on {}", gpu.caps.info.name));
    let scratch = Scratch::new("tier2-bench-4k30");
    let ten = first(Time::from_secs(10));
    let h264 = project(&clip, ten, UHD, Codec::H264, 0.0);
    let auto = Decoder::Auto;
    let fps = bench_export(
        &gpu,
        "export 4k30 h264_vaapi high",
        &h264,
        false,
        auto,
        &scratch.0,
    )
    .unwrap();
    let hevc = project(&clip, ten, UHD, Codec::Hevc, 0.0);
    bench_export(
        &gpu,
        "export 4k30 hevc_vaapi high",
        &hevc,
        false,
        auto,
        &scratch.0,
    )
    .unwrap();
    bench_export(
        &gpu,
        "export 4k30 h264_vaapi draft",
        &h264,
        true,
        auto,
        &scratch.0,
    )
    .unwrap();
    match tier2::samples_dir().and_then(|d| first_lrv(&d)) {
        Some(lrv) => {
            let duration = open(&lrv).info().duration.unwrap();
            let end = std::cmp::min(duration, Time::from_secs(10));
            let p = project(&lrv, first(end), UHD, Codec::H264, 0.0);
            bench::note(format!("the LRV is {}", lrv.display()));
            bench_export(
                &gpu,
                "export 4k30 from lrv h264_vaapi high",
                &p,
                false,
                auto,
                &scratch.0,
            )
            .unwrap();
        }
        None => bench::not_measured(
            "export 4k30 from lrv h264_vaapi high",
            "no .lrv proxy among the samples",
        ),
    }
    // F095's row (M3 plan amendment 7): the gate's project, its single
    // stream (the HEVC 8-bit 5.7K clip) decoded on Vulkan Video download,
    // recorded after the four and gating nothing. Where doctor's decode
    // checks find Vulkan Video can't decode the clip's format it doesn't
    // run: it is noted as not measured with doctor's verdict, and once
    // the gate is judged the test skips, naming it. Where they find it
    // can, a run that didn't decode there, or failed, is noted as not
    // measured with the path it found or its error, and that path is
    // asserted after the gate's, so that neither hides the other.
    let checks = doctor::decode_checks(&node_of(&gpu));
    let format = clip_format(&clip);
    let verdict = vulkan_decodes(&checks, format);
    let vulkan = match &verdict {
        Ok(()) => Some(bench_export(
            &gpu,
            F095_ROW,
            &h264,
            false,
            Decoder::Vulkan,
            &scratch.0,
        )),
        Err(why) => {
            bench::not_measured(
                F095_ROW,
                format!("Vulkan Video can't decode the clip here: {why}"),
            );
            None
        }
    };
    assert!(
        fps >= 30.0,
        "a 4K30 export of the 5.7K clip in H.264 at High runs at {fps:.1} fps, under real time"
    );
    match (verdict, vulkan) {
        (Err(why), _) => tier2::skip(format!(
            "F095's row: Vulkan Video can't decode the 5.7K clip ({}) here: {why} (the gate \
             passed at {fps:.1} fps)",
            format.unwrap_or("a format no check covers")
        )),
        (Ok(()), Some(Err(why))) => {
            panic!("F095's row didn't decode on Vulkan Video with no fallback: {why}")
        }
        _ => {}
    }
}

/// Frames `which` of `path`, decoded in software from the start.
fn sampled(path: &Path, which: &[u64]) -> Vec<Arc<VideoFrame>> {
    let mut dec = open(path);
    let stop = StopToken::never();
    let SeekOutcome::Frame { frame, .. } = dec.seek(Time::ZERO, SeekMode::Exact, &stop).unwrap()
    else {
        panic!("seek stopped");
    };
    let mut out = Vec::new();
    let mut next = Some(frame);
    let mut n = 0;
    while let Some(f) = next.take() {
        if which.contains(&n) {
            out.push(f);
        }
        if out.len() == which.len() {
            break;
        }
        n += 1;
        if let NextFrame::Frame(f) = dec.next_frame(&stop).unwrap() {
            next = Some(f);
        }
    }
    assert_eq!(out.len(), which.len(), "{} ends early", path.display());
    out
}

#[test]
#[ignore = "tier2: needs a GPU with VA-API encode and the perf clips"]
fn bench_export_vaapi_levels() {
    let clip = tier2::require_perf_clip(&format!("{PERF_5K7_8BIT}.mp4"));
    let gpu = hardware_gpu();
    let (works, not) = vaapi_formats(&gpu);
    bench::note(format!(
        "VA-API quality levels on {}: not {not:?}",
        gpu.caps.info.name
    ));
    let levels: [(&str, u32); 7] = [
        ("speed", VALID),
        ("balanced", VALID | BALANCED),
        ("balanced vbaq", VALID | BALANCED | VBAQ),
        ("quality", VALID | QUALITY),
        ("quality pre-encode", VALID | QUALITY | PRE_ENCODE),
        (
            "quality pre-encode vbaq",
            VALID | QUALITY | PRE_ENCODE | VBAQ,
        ),
        (
            "high quality pre-encode vbaq",
            VALID | HIGH_QUALITY | PRE_ENCODE | VBAQ,
        ),
    ];
    let scratch = Scratch::new("tier2-levels");
    let out = scratch.0.join("level.mp4");
    let trim = first(Time::from_secs(2));
    let which: Vec<u64> = (0..60).step_by(10).collect();
    // The reference is the same for every codec and level.
    let base = project(&clip, trim, UHD, Codec::H264, 0.0);
    let plan = FramePlan::new(base.the_clip().source, base.the_sequence().rate).unwrap();
    let src = sampled(&clip, &which);
    for (f, &n) in src.iter().zip(&which) {
        assert_eq!(f.time, plan.source_time(n).unwrap(), "source frame {n}");
    }
    let want = references_on(&gpu, &base, &src, YuvLayout::I420, &which);
    drop(src);
    for (format, codec, encoder) in [
        ("H.264", Codec::H264, "h264_vaapi"),
        ("HEVC Main", Codec::Hevc, "hevc_vaapi"),
        ("AV1", Codec::Av1, "av1_vaapi"),
    ] {
        if !works.iter().any(|w| w == format) {
            bench::not_measured(
                &format!("export levels {encoder}"),
                "doctor finds it not working",
            );
            continue;
        }
        let mut p = project(&clip, trim, UHD, codec, 0.0);
        with_encoder(&mut p, EncoderChoice::Vaapi);
        for (level_name, level) in levels {
            let name = format!("export levels {encoder} {level_name} ({level})");
            let job = ExportJob {
                vaapi_level: Some(level),
                overwrite: true,
                ..ExportJob::new(p.clone(), &out, gpu.clone())
            };
            let r = match run(job) {
                Ok(r) => r,
                Err(e) => {
                    bench::not_measured(&name, &e);
                    continue;
                }
            };
            note_color(&name, &r);
            let got = sampled(&out, &which);
            let psnr: Vec<f64> = got
                .iter()
                .zip(&want)
                .map(|(g, w)| {
                    let (width, height, l) = luma(g.as_ref());
                    let plane = |data| Plane {
                        width,
                        height,
                        data,
                    };
                    psnr_plane(plane(l.as_slice()), plane(w.as_slice())).unwrap()
                })
                .collect();
            let worst = psnr.iter().copied().fold(f64::INFINITY, f64::min);
            bench::record(
                &format!("{name}: speed"),
                r.frames as f64 / r.elapsed.as_secs_f64(),
                "fps",
            );
            bench::record(&format!("{name}: worst luma PSNR"), worst, "dB");
            bench::record(
                &format!("{name}: bitrate"),
                r.bytes as f64 * 8.0 / r.duration.to_secs_f64() / 1e6,
                "Mb/s",
            );
        }
    }
    std::fs::remove_file(&out).ok();
}

/// Its word for VA-API.
const VAAPI: &str = "vaapi";

/// Its word for software.
const SOFTWARE: &str = "software";

/// Flat 1:1 at 1080, the smallest flat preset.
const SQUARE: Output = Output::Flat {
    aspect: Aspect::Square,
    short_side: 1080,
};

/// The yaw a flat stitched export looks along: onto the side seam at +X,
/// where the lens looking along −Z meets the one looking along +Z, as
/// rung 4's flat cells look (tests/stitched.rs).
const SEAM_YAW: f64 = 90.0;

/// `project` exporting `output` in `codec` at High quality through
/// `encoder`, with no audio or motion blur; a flat one turned onto the
/// side seam through its clip's one orientation key, as rung 4's cells
/// are.
fn on_the_seam(project: &Project, output: Output, codec: Codec, encoder: EncoderChoice) -> Project {
    let mut p = project.clone();
    let (sequence, clip) = (p.the_sequence().id, p.the_clip().id);
    let mut edits = vec![
        Edit::SetOutput { sequence, output },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec,
                quality: Quality::High,
                encoder,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
    ];
    if matches!(output, Output::Flat { .. }) {
        edits.push(Edit::SetKeys {
            clip,
            keys: AnyKeys::Orientation(vec![Key {
                id: KeyId::NEW,
                at: Time::ZERO,
                value: orient(SEAM_YAW, 0.0),
                ease: Ease::LINEAR,
                spin: 0,
            }]),
        });
    }
    p.apply(&edits).unwrap();
    p
}

/// A camera's file made a project through the camera path, as the app
/// opens one and synth's `stitch_fixture` makes its own: probed, track
/// 0's stream opened for its timing, `project_media` of it with
/// `camera_source`'s source in place of the media's (the built-in table's
/// geometry for the camera, the X5 row's provisional one, with
/// `Tune::default()` and gains off, as a new file has them), and the
/// untitled project of that, its trim the whole clip, or its first
/// `frames` frames. It exports as [`on_the_seam`] says.
fn camera_project(
    master: &Path,
    output: Output,
    codec: Codec,
    encoder: EncoderChoice,
    frames: Option<u64>,
) -> Project {
    let report = probe::probe(master).unwrap();
    let lenses = report
        .camera_file
        .lenses
        .as_ref()
        .expect("a camera's pair of lenses");
    let request = VideoRequest {
        stream: Some(lenses.tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(master, &request)
        .unwrap()
        .info()
        .clone();
    let src = spherecut_media::Source::path(master);
    let mut media = project_media(src, master, &info).unwrap();
    let camera = camera_source(src, &report)
        .unwrap()
        .expect("a calibration a stitch reads");
    media.source = spherecut_core::project::Source::DualFisheye(Box::new(camera));
    let mut p = Project::untitled(media, INITIAL_VIEW).unwrap();
    if let Some(n) = frames {
        let clip = p.the_clip();
        let plan = FramePlan::new(clip.source, p.the_sequence().rate).unwrap();
        let end = plan.source_time(n).unwrap();
        let clip = clip.id;
        p.apply(&[Edit::SetTrim {
            clip,
            start: Some(Time::ZERO),
            end: Some(end),
        }])
        .unwrap();
    }
    on_the_seam(&p, output, codec, encoder)
}

/// `project`'s stored camera source's rig at its tracks' sides in the
/// file, as the export builds it.
fn stored_rig(project: &Project, report: &ProbeReport) -> Rig {
    let spherecut_core::project::Source::DualFisheye(d) = &project.media()[0].source else {
        panic!("not a camera's source");
    };
    d.rig(sides_of(report, d.tracks)).unwrap()
}

/// The sides of `report`'s video streams `tracks`, by track: each one's
/// picture's width.
fn sides_of(report: &ProbeReport, tracks: [u32; 2]) -> [u32; 2] {
    tracks.map(|t| {
        report
            .streams
            .iter()
            .find(|s| s.index == t as usize)
            .and_then(|s| s.video.as_ref())
            .map(|v| v.width)
            .expect("a lens track with a picture")
    })
}

/// The pixels of `project`'s first output frame, every `step`th each
/// way, that both lenses weigh by `Rig::weights` on `rig` at LOD 0, each
/// through its centre, and the pixels looked at.
fn blended(project: &Project, rig: &Rig, step: u32) -> (usize, usize) {
    let sequence = project.the_sequence();
    let clip = project.the_clip();
    let size = sequence.output.size();
    let plan = FramePlan::new(clip.source, sequence.rate).unwrap();
    let views = frame_views_at(
        &clip.view,
        project.targets(),
        &sequence.output,
        size,
        plan.source_time(0).unwrap().to_secs_f64(),
        plan.rate().frame_duration().to_secs_f64(),
        false,
    );
    let view = &views.views[0];
    let (mut n, mut all) = (0, 0);
    for y in (0..size.1).step_by(step as usize) {
        for x in (0..size.0).step_by(step as usize) {
            let d = sphere_dir(view, size, f64::from(x) + 0.5, f64::from(y) + 0.5);
            let w = rig.weights(d, [0.0; 2]);
            n += usize::from(w[0] > 0.0 && w[1] > 0.0);
            all += 1;
        }
    }
    (n, all)
}

/// K3's bound on a pair's peak RSS growth in MiB for the decode path
/// named `path`: 2.2 × lens 0 by itself, as odin measured the pair
/// decode on 0444568's code, each run in a child process of its own
/// (hw-reports/odin-b27c0f9-m31.md:387-389: 542 MiB on VA-API download,
/// 497 on Vulkan Video download, 2706 in software, 2.2 × 246.36, 225.79
/// and 1230.06 MiB rounded); none for another path.
fn k3_bound_mib(path: &str) -> Option<f64> {
    match path {
        VAAPI => Some(542.0),
        VULKAN_VIDEO => Some(497.0),
        SOFTWARE => Some(2706.0),
        _ => None,
    }
}

/// The stages a row times, by [`parts`]'s names.
const STAGES: [&str; 5] = ["decode", "render", "readback", "encode", "finish"];

/// The process a measured run ran in: its id, and the exports it had
/// run before (K3's rule: a run measured on its own is measured in a
/// process of its own, one that has run none, testkit's `memory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RanIn {
    pid: u32,
    exports_before: usize,
}

/// The exports this process has run through [`export_measured`].
static EXPORTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// One row of [`bench_export_4k30_from_insv`], as [`measure_insv`]
/// measured it.
#[derive(Debug, Clone)]
struct InsvRow {
    name: String,
    /// The 8K30 row, beside whose growth K3's bound is noted.
    eight_k: bool,
    frames: u64,
    size: (u32, u32),
    encoder: &'static str,
    /// Each measured run's frames a second over the whole export.
    fps: Vec<f64>,
    /// Each stage's ms a frame in each measured run, by [`STAGES`]'s
    /// names.
    stages: Vec<(&'static str, Vec<f64>)>,
    /// Each measured run's peak RSS growth in MiB, or why it can't be
    /// measured here.
    rss_mib: Result<Vec<f64>, String>,
    /// The process each measured run ran in.
    ran_in: Vec<RanIn>,
    /// The machine's memory as each run began and as it ended, the
    /// warm-up first (F094).
    memory: Vec<[MemoryRecord; 2]>,
    /// Where the last run decoded, and whether it fell back.
    decode: DecodeReport,
    /// Of the 8K30 row, K3's bound for the path it decoded on
    /// ([`k3_bound_mib`]); none for the 5.7K30 row.
    k3_bound_mib: Option<f64>,
    /// Whether each measured run's export turned its views by the
    /// media's `S` ([`Measured::turned`]).
    turned: Vec<bool>,
}

impl InsvRow {
    /// The row labelled the 8K30 row, with K3's bound for the path it
    /// decoded on, or the 5.7K30 row, with none.
    fn labelled(self, eight_k: bool) -> InsvRow {
        InsvRow {
            eight_k,
            k3_bound_mib: if eight_k {
                k3_bound_mib(self.decode.path)
            } else {
                None
            },
            ..self
        }
    }

    /// The median run's frames a second.
    fn median_fps(&self) -> f64 {
        bench::percentile(&self.fps, 50.0).unwrap_or(0.0)
    }

    /// Every number of the row, for a gate's message: each run's fps,
    /// each stage's ms a frame, the RSS growth and the decode path.
    fn numbers(&self) -> String {
        let stages: Vec<String> = self
            .stages
            .iter()
            .map(|(s, ms)| format!("{s} {ms:.2?}"))
            .collect();
        let rss = match &self.rss_mib {
            Ok(mib) => format!("{mib:.1?} MiB"),
            Err(why) => format!("not measured ({why})"),
        };
        format!(
            "{}: {} frames at {}x{} through {}, fps {:.2?} (median {:.2}), ms/frame {}, peak RSS \
             growth {rss}{}, decoded on {}{}",
            self.name,
            self.frames,
            self.size.0,
            self.size.1,
            self.encoder,
            self.fps,
            self.median_fps(),
            stages.join(", "),
            self.k3_bound_mib
                .map_or(String::new(), |b| format!(" (K3's bound {b:.0} MiB)")),
            self.decode.path,
            self.decode
                .fallback
                .as_ref()
                .map_or(String::new(), |f| format!(" (fell back: {})", f.reason)),
        )
    }

    /// The row's lines in the bench's results, as [`bench_export`] writes
    /// its own: "{name}" in fps, "{name}: {stage}" in ms/frame, "{name}:
    /// peak rss growth" in MiB, and notes of its frames, size, encoder,
    /// decode path and memory (F094), and beside the 8K30 row's growth,
    /// K3's bound for the path it decoded on.
    fn record(&self) {
        let name = &self.name;
        bench::record_runs(name, &self.fps, "fps");
        for (stage, ms) in &self.stages {
            bench::record_runs(&format!("{name}: {stage}"), ms, "ms/frame");
        }
        let rss = format!("{name}: peak rss growth");
        match &self.rss_mib {
            Ok(mib) => bench::record_runs(&rss, mib, "MiB"),
            Err(why) => bench::not_measured(&rss, why),
        }
        bench::note(format!(
            "{name}: {} frames at {}x{} through {}, decoded on {}{}",
            self.frames,
            self.size.0,
            self.size.1,
            self.encoder,
            self.decode.path,
            self.decode
                .fallback
                .as_ref()
                .map_or(String::new(), |f| format!(" (fell back: {})", f.reason)),
        ));
        bench::note(memory_note(name, &self.memory));
        if self.eight_k {
            bench::note(match self.k3_bound_mib {
                Some(b) => format!(
                    "{name}: K3's bound for its peak rss growth decoding on {} is {b:.0} MiB \
                     (2.2 x lens 0 alone, hw-reports/odin-b27c0f9-m31.md:387-389, odin's \
                     pair decode on 0444568's code); each run's growth is measured as K3's \
                     were, in a child process of its own that ran no other export, but over \
                     the whole export, so it also holds the render's, readback's and \
                     encoder's buffers",
                    self.decode.path
                ),
                None => format!(
                    "{name}: K3 gives no bound for decoding on {}",
                    self.decode.path
                ),
            });
        }
    }
}

/// `project` exported on `gpu` through `encoder`, its pair decoded as
/// `decoder` says from `checks` (doctor's decode checks, run once by the
/// caller), once to warm up and `runs` times, each run in a child process
/// of its own ([`in_child`]: this test binary again, running only
/// [`export_insv_child`]), which opens the adapter and loads the project
/// and then measures the one export ([`export_measured`]), so that its
/// peak RSS growth is measured as K3's was, in a process that has run no
/// other export and has no test beside it (testkit's `memory`). The
/// warm-up's child is discarded: it warms the disk's cache and the
/// drivers' caches on disk. The machine's memory is read around each
/// child (F094). Its row is `name`'s, labelled the 8K30 row where
/// `eight_k` says, and recorded ([`InsvRow::record`]); an export that
/// fails records nothing but `bench::not_measured` with why, and hands
/// why back. The output goes at its end.
#[expect(
    clippy::too_many_arguments,
    reason = "the row's gpu, project, decoder, encoder, checks, name, runs and label"
)]
fn measure_insv(
    gpu: &Gpu,
    project: &Project,
    decoder: Decoder,
    encoder: EncoderChoice,
    checks: Option<Arc<[Check]>>,
    name: &str,
    runs: usize,
    eight_k: bool,
) -> Result<InsvRow, String> {
    let scratch = Scratch::new("insv-bench");
    let out = scratch.0.join("bench.mp4");
    let file = scratch.0.join("bench.spherecut");
    let mut p = project.clone();
    with_encoder(&mut p, encoder);
    if let Err(e) = spherecut_core::project::file::save(&p, &file) {
        let why = format!("saving its project for the child: {e}");
        bench::not_measured(name, &why);
        return Err(format!("{name}: {why}"));
    }
    let spec = insv_run(&file, &out, decoder, checks.as_deref(), gpu);
    let mut fps = Vec::new();
    let mut stages_s: Vec<[f64; 5]> = Vec::new();
    let mut rss_mib: Result<Vec<f64>, String> = Ok(Vec::new());
    let mut ran_in = Vec::new();
    let mut turned = Vec::new();
    let mut memory = Vec::new();
    let mut last = None;
    for run_n in 0..=runs {
        let began = memory::read();
        let measured = in_child(&spec);
        memory.push([began, memory::read()]);
        let m = match measured {
            Ok(m) => m,
            Err(e) => {
                bench::not_measured(name, &e);
                return Err(format!("{name}: {e}"));
            }
        };
        if run_n > 0 {
            fps.push(m.frames as f64 / m.elapsed_s);
            stages_s.push(m.stages_s);
            ran_in.push(m.ran_in);
            turned.push(m.turned);
            match (&mut rss_mib, m.rss_kib) {
                (Ok(mib), Some(kib)) => mib.push(kib as f64 / 1024.0),
                (Ok(_), None) => {
                    rss_mib = Err(format!("{CLEAR_REFS} can't reset the peak here"));
                }
                (Err(_), _) => {}
            }
        }
        last = Some(m);
    }
    let m = last.expect("a run");
    let per_frame = |s: f64| s * 1e3 / m.frames as f64;
    let stages = STAGES
        .iter()
        .enumerate()
        .map(|(i, stage)| (*stage, stages_s.iter().map(|s| per_frame(s[i])).collect()))
        .collect();
    let row = InsvRow {
        name: name.to_owned(),
        eight_k: false,
        frames: m.frames,
        size: m.size,
        encoder: m.encoder,
        fps,
        stages,
        rss_mib,
        ran_in,
        memory,
        decode: m.decode,
        k3_bound_mib: None,
        turned,
    }
    .labelled(eight_k);
    row.record();
    Ok(row)
}

/// One export's numbers, as [`export_measured`] measured them.
#[derive(Debug, Clone)]
struct Measured {
    frames: u64,
    size: (u32, u32),
    encoder: &'static str,
    elapsed_s: f64,
    /// Each stage's busy time in seconds, by [`STAGES`]'s names.
    stages_s: [f64; 5],
    decode: DecodeReport,
    /// The process's peak RSS growth over the export in KiB, where
    /// [`CLEAR_REFS`] resets the peak.
    rss_kib: Option<u64>,
    ran_in: RanIn,
    /// The export turned its views by the media's `S`: its report says
    /// what it applied, and it gave no `not_stabilized` warning.
    turned: bool,
}

impl Measured {
    fn to_json(&self) -> Value {
        json!({
            "frames": self.frames,
            "size": [self.size.0, self.size.1],
            "encoder": self.encoder,
            "elapsed_s": self.elapsed_s,
            "stages_s": self.stages_s,
            "decode": {
                "path": self.decode.path,
                "fallback": self.decode.fallback.as_ref().map(|f| json!({
                    "from": f.from,
                    "code": f.code,
                    "reason": f.reason,
                })),
            },
            "rss_kib": self.rss_kib,
            "pid": self.ran_in.pid,
            "exports_before": self.ran_in.exports_before,
            "turned": self.turned,
        })
    }

    fn from_json(v: &Value) -> Option<Measured> {
        let u = |k: &str| v.get(k).and_then(Value::as_u64);
        let size = v.get("size")?.as_array()?;
        let stages: Vec<f64> = v
            .get("stages_s")?
            .as_array()?
            .iter()
            .map(Value::as_f64)
            .collect::<Option<_>>()?;
        let decode = v.get("decode")?;
        let fallback = match decode.get("fallback") {
            None | Some(Value::Null) => None,
            Some(f) => Some(Fallback {
                from: word(f.get("from")?.as_str()?),
                code: word(f.get("code")?.as_str()?),
                reason: f.get("reason")?.as_str()?.to_owned(),
            }),
        };
        Some(Measured {
            frames: u("frames")?,
            size: (
                u32::try_from(size.first()?.as_u64()?).ok()?,
                u32::try_from(size.get(1)?.as_u64()?).ok()?,
            ),
            encoder: word(v.get("encoder")?.as_str()?),
            elapsed_s: v.get("elapsed_s")?.as_f64()?,
            stages_s: stages.try_into().ok()?,
            decode: DecodeReport {
                path: word(decode.get("path")?.as_str()?),
                fallback,
            },
            rss_kib: u("rss_kib"),
            ran_in: RanIn {
                pid: u32::try_from(u("pid")?).ok()?,
                exports_before: usize::try_from(u("exports_before")?).ok()?,
            },
            turned: v.get("turned")?.as_bool()?,
        })
    }
}

/// `s` for a field the export's report names with a `&'static str`:
/// the decode paths' words as this file names them, any other kept for
/// the rest of the test.
fn word(s: &str) -> &'static str {
    [SOFTWARE, VAAPI, VULKAN_VIDEO]
        .into_iter()
        .find(|w| *w == s)
        .unwrap_or_else(|| Box::leak(s.to_owned().into_boxed_str()))
}

/// `job` exported in this process inside `peak_rss_growth_kib`: its
/// numbers, with the process it ran in and the exports that process had
/// run before it ([`EXPORTS`]).
fn export_measured(job: ExportJob) -> Result<Measured, String> {
    let ran_in = RanIn {
        pid: std::process::id(),
        exports_before: EXPORTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst),
    };
    let mut result = None;
    let rss_kib = peak_rss_growth_kib(Path::new(CLEAR_REFS), || result = Some(run(job)));
    let r = result.expect("the export ran").map_err(|e| e.to_string())?;
    Ok(Measured {
        frames: r.frames,
        size: r.size,
        encoder: r.encoder,
        elapsed_s: r.elapsed.as_secs_f64(),
        stages_s: parts(&r.stages).map(|(_, d)| d.as_secs_f64()),
        turned: r.stabilize.is_some() && r.warnings.iter().all(|w| w.code != codes::NOT_STABILIZED),
        decode: r.decode,
        rss_kib,
        ran_in,
    })
}

/// The variable that hands [`export_insv_child`] its run, as JSON.
const INSV_RUN: &str = "SPHERECUT_INSV_EXPORT_RUN";

/// What the line carrying a child's result starts with.
const INSV_RESULT: &str = "insv-export-result: ";

/// The longest one child of [`measure_insv`]'s may take: all of clip 8
/// at 4K, with the device opened and the project loaded first.
const INSV_CHILD_LIMIT: Duration = Duration::from_secs(1800);

/// [`export_insv_child`]'s run: the project file (its encoder set), the
/// output, the decoder, doctor's decode checks where the caller ran them,
/// and the adapter, by whether it is the CPU's and by its name, which the
/// child must find again.
fn insv_run(
    project: &Path,
    out: &Path,
    decoder: Decoder,
    checks: Option<&[Check]>,
    gpu: &Gpu,
) -> Value {
    json!({
        "project": project.to_string_lossy(),
        "output": out.to_string_lossy(),
        "decoder": match decoder {
            Decoder::Auto => "auto",
            Decoder::Software => "software",
            Decoder::Vulkan => "vulkan",
        },
        "checks": checks.map(|c| serde_json::to_value(c).expect("doctor's checks as JSON")),
        "adapter": {"cpu": gpu.caps.is_cpu, "name": gpu.caps.info.name},
    })
}

/// A check as [`insv_run`] wrote it, without FFmpeg's log, which the
/// export doesn't read.
fn check_of(v: &Value) -> Option<Check> {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    Some(Check {
        format: s("format")?,
        path: s("path")?,
        codec: s("codec")?,
        result: match v.get("result")?.as_str()? {
            "works" => CheckResult::Works,
            "fails" => CheckResult::Fails,
            "not_tested" => CheckResult::NotTested,
            _ => return None,
        },
        reason: s("reason"),
        fault: match v.get("fault")? {
            Value::Null => None,
            f => Some(match f.as_str()? {
                "ffmpeg" => doctor::Fault::Ffmpeg,
                "driver" => doctor::Fault::Driver,
                "wrong_output" => doctor::Fault::WrongOutput,
                _ => return None,
            }),
        },
        ffmpeg_log: Vec::new(),
    })
}

/// [`export_insv_child`]'s run `spec`, in this process: the adapter it
/// names opened, the project loaded, and the export measured.
fn insv_child_run(spec: &Value) -> Result<Measured, String> {
    let text = |k: &str| {
        spec.get(k)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("the run has no {k}"))
    };
    let project = spherecut_core::project::file::load(Path::new(text("project")?))
        .map_err(|e| format!("loading the project: {e}"))?;
    let out = PathBuf::from(text("output")?);
    let decoder = match text("decoder")? {
        "auto" => Decoder::Auto,
        "software" => Decoder::Software,
        "vulkan" => Decoder::Vulkan,
        d => return Err(format!("no decoder {d:?}")),
    };
    let checks: Option<Arc<[Check]>> = match spec.get("checks") {
        None | Some(Value::Null) => None,
        Some(Value::Array(all)) => Some(
            all.iter()
                .map(check_of)
                .collect::<Option<Vec<_>>>()
                .ok_or("a check that doesn't read")?
                .into(),
        ),
        Some(v) => return Err(format!("checks {v}")),
    };
    let adapter = spec.get("adapter").ok_or("the run has no adapter")?;
    let cpu = adapter.get("cpu").and_then(Value::as_bool);
    let name = adapter.get("name").and_then(Value::as_str);
    let (Some(cpu), Some(name)) = (cpu, name) else {
        return Err(format!("adapter {adapter}"));
    };
    let choice = if cpu {
        AdapterChoice::Cpu
    } else {
        AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto)
    };
    let gpu = Gpu::headless(&choice).map_err(|e| format!("{choice}: {e}"))?;
    if gpu.caps.info.name != name {
        return Err(format!(
            "the child opened {}, not {name}",
            gpu.caps.info.name
        ));
    }
    export_measured(ExportJob {
        decoder,
        decode_checks: checks,
        overwrite: true,
        ..ExportJob::new(project, &out, gpu)
    })
}

/// A run of [`measure_insv`]'s, when this binary is run again with
/// [`INSV_RUN`] set ([`in_child`]): it prints the run's numbers, or why
/// there are none, as JSON on one line after [`INSV_RESULT`]. Run
/// otherwise, it does nothing.
#[test]
fn export_insv_child() {
    let Some(given) = std::env::var_os(INSV_RUN) else {
        return;
    };
    let result = given
        .to_str()
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .ok_or_else(|| format!("{INSV_RUN} isn't a run: {}", given.to_string_lossy()))
        .and_then(|spec| insv_child_run(&spec));
    let line = match result {
        Ok(m) => json!({"ok": m.to_json()}),
        Err(why) => json!({"failed": why}),
    };
    println!("{INSV_RESULT}{line}");
}

/// A child process, killed and reaped when dropped, so that a failing
/// test leaves none running.
struct ChildProcess(std::process::Child);

impl Drop for ChildProcess {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

/// All `r` gives, read on a thread of its own.
fn read_all<R: std::io::Read + Send + 'static>(r: Option<R>) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut r) = r {
            r.read_to_string(&mut s).ok();
        }
        s
    })
}

/// `spec`'s run in a child process of its own: this test binary again,
/// running only [`export_insv_child`], with no bench output of its own.
fn in_child(spec: &Value) -> Result<Measured, String> {
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe().map_err(|e| format!("this test binary: {e}"))?;
    let mut child = ChildProcess(
        Command::new(exe)
            .args(["--exact", "export_insv_child", "--nocapture"])
            .env(INSV_RUN, spec.to_string())
            .env_remove("SPHERECUT_BENCH_OUT")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("starting a child process: {e}"))?,
    );
    let out = read_all(child.0.stdout.take());
    let err = read_all(child.0.stderr.take());
    let began = Instant::now();
    let ended = loop {
        match child.0.try_wait() {
            Ok(Some(status)) => break status.to_string(),
            Ok(None) if began.elapsed() < INSV_CHILD_LIMIT => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                child.0.kill().ok();
                break format!("killed after {} s", INSV_CHILD_LIMIT.as_secs());
            }
            Err(e) => {
                child.0.kill().ok();
                break format!("not waited for: {e}");
            }
        }
    };
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    let result = stdout
        .lines()
        .find_map(|l| l.find(INSV_RESULT).map(|at| &l[at + INSV_RESULT.len()..]))
        .and_then(|l| serde_json::from_str::<Value>(l).ok());
    match result {
        Some(v) => match (v.get("ok"), v.get("failed").and_then(Value::as_str)) {
            (Some(ok), _) => {
                Measured::from_json(ok).ok_or_else(|| format!("the child's numbers: {ok}"))
            }
            (None, Some(why)) => Err(why.to_owned()),
            (None, None) => Err(format!("the child's result: {v}")),
        },
        None => {
            let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
            Err(format!(
                "the child process ({ended}) gave no result: {}",
                lines[lines.len().saturating_sub(8)..].join(" | ")
            ))
        }
    }
}

/// Whether `row` has a row's shape: some runs, each at a finite fps
/// above 0; the five stage times by their names, each run's finite and
/// 0 or more; each run's RSS growth, finite and 0 or more, or why it
/// couldn't be measured; each run in a process of its own, not this
/// one, which had run no export before it (K3's way, R7); the machine's
/// memory as each run, the warm-up among them, began and ended,
/// MemAvailable and Cached read (F094); a decode path by its word; and
/// K3's bound for that path where it is labelled the 8K30 row, none
/// where it isn't.
fn row_shape(row: &InsvRow) -> Result<(), String> {
    let runs = row.fps.len();
    let mut wrong = Vec::new();
    if runs == 0 || !row.fps.iter().all(|f| f.is_finite() && *f > 0.0) {
        wrong.push(format!("fps {:?}", row.fps));
    }
    let names: Vec<&str> = row.stages.iter().map(|(s, _)| *s).collect();
    if names != STAGES {
        wrong.push(format!("stage times {names:?}, not {STAGES:?}"));
    }
    for (s, ms) in &row.stages {
        if ms.len() != runs || !ms.iter().all(|m| m.is_finite() && *m >= 0.0) {
            wrong.push(format!("{s} {ms:?} ms/frame over {runs} runs"));
        }
    }
    match &row.rss_mib {
        Ok(mib) if mib.len() == runs && mib.iter().all(|m| m.is_finite() && *m >= 0.0) => {}
        Ok(mib) => wrong.push(format!("peak RSS growth {mib:?} MiB over {runs} runs")),
        Err(why) if why.trim().is_empty() => {
            wrong.push("no peak RSS growth, and no why".into());
        }
        Err(_) => {}
    }
    let me = std::process::id();
    let mut pids: Vec<u32> = row.ran_in.iter().map(|r| r.pid).collect();
    pids.sort_unstable();
    pids.dedup();
    if row.ran_in.len() != runs
        || pids.len() != runs
        || row
            .ran_in
            .iter()
            .any(|r| r.pid == me || r.exports_before > 0)
    {
        wrong.push(format!(
            "runs not each in a fresh process of its own (this one is {me}): {:?}",
            row.ran_in
        ));
    }
    let read = |m: &MemoryRecord| m.mem_available_kib.is_some() && m.cached_kib.is_some();
    let changes = row
        .memory
        .iter()
        .all(|[a, b]| b.since(a).mem_available_kib.is_some());
    if row.memory.len() != runs + 1 || !row.memory.iter().flatten().all(read) || !changes {
        wrong.push(format!(
            "{} memory records for {runs} runs and the warm-up: {:?}",
            row.memory.len(),
            row.memory
        ));
    }
    if ![SOFTWARE, VAAPI, VULKAN_VIDEO].contains(&row.decode.path) {
        wrong.push(format!("decoded on {:?}", row.decode.path));
    }
    match (row.eight_k, row.k3_bound_mib) {
        (true, Some(b)) if Some(b) == k3_bound_mib(row.decode.path) => {}
        (true, b) => wrong.push(format!(
            "the 8K30 row's K3 bound is {b:?} decoding on {}",
            row.decode.path
        )),
        (false, None) => {}
        (false, Some(b)) => wrong.push(format!("the 5.7K30 row has a K3 bound, {b} MiB")),
    }
    if wrong.is_empty() {
        Ok(())
    } else {
        Err(wrong.join("; "))
    }
}

/// Tier 1's twin of [`bench_export_4k30_from_insv`] (design 3.3 item 9):
/// synth's small camera file (`InsvSpec::small()`, 2 × 384², 30 frames)
/// made a project by [`camera_project`], flat 1:1 at 1080 on the side
/// seam, its first 4 frames, measured by [`measure_insv`] on lavapipe
/// with `Decoder::Software` and the software encoder, one run after its
/// warm-up, each in a child process: the twin holds the row's shape, not
/// its speed. [`row_shape`] holds it labelled the 8K30 row, with K3's
/// bound for software (2706 MiB), and the 5.7K30 row, with none;
/// [`decoded_on`] passes it on software and a Vulkan Video report with no
/// fallback; doctor's checks as the child reads them ([`check_of`]) are
/// the checks [`insv_run`] wrote. Controls: the row with its stage times
/// taken out, the 8K30 label with no bound, and the row's run measured
/// in this process after an earlier export there, as the bench measured
/// it before (R7), each given to `row_shape`; `decoded_on` given VA-API's
/// report and a Vulkan Video one with a fallback, for Vulkan Video. It
/// prints its time against its 0.5 s share.
#[test]
fn the_insv_bench_measures_a_small_pair() {
    let began = Instant::now();
    let scratch = Scratch::new("insv-twin");
    let written = Instant::now();
    let files = write_insv(&InsvSpec::small(), &scratch.0).unwrap();
    let written = written.elapsed().as_secs_f64();
    let project = camera_project(
        &files.master,
        SQUARE,
        Codec::H264,
        EncoderChoice::Software,
        Some(4),
    );
    let measured = Instant::now();
    let row = measure_insv(
        common::gpu(),
        &project,
        Decoder::Software,
        EncoderChoice::Software,
        None,
        "export from insv, tier 1 twin",
        1,
        true,
    )
    .unwrap();
    let measured = measured.elapsed().as_secs_f64();
    eprintln!("{}", row.numbers());
    row_shape(&row).unwrap();
    assert_eq!(
        (row.frames, row.size, row.encoder, row.k3_bound_mib),
        (4, (1080, 1080), "libx264", Some(2706.0))
    );
    decoded_on(&row.decode, SOFTWARE).unwrap();
    let five_k = row.clone().labelled(false);
    row_shape(&five_k).unwrap();
    assert_eq!(five_k.k3_bound_mib, None);
    let vulkan = DecodeReport {
        path: VULKAN_VIDEO,
        fallback: None,
    };
    decoded_on(&vulkan, VULKAN_VIDEO).unwrap();
    let made = [
        Check {
            format: "HEVC Main".into(),
            path: VULKAN_VIDEO.into(),
            codec: "hevc".into(),
            result: CheckResult::Works,
            reason: None,
            fault: None,
            ffmpeg_log: Vec::new(),
        },
        Check {
            format: "AV1".into(),
            path: VAAPI.into(),
            codec: "av1".into(),
            result: CheckResult::Fails,
            reason: Some("the driver refuses it".into()),
            fault: Some(doctor::Fault::Driver),
            ffmpeg_log: vec!["a line of FFmpeg's".into()],
        },
    ];
    let run = insv_run(
        Path::new("p"),
        Path::new("o"),
        Decoder::Auto,
        Some(&made),
        common::gpu(),
    );
    let read: Vec<Check> = run["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| check_of(c).unwrap())
        .collect();
    let without_log = |c: &[Check]| -> Vec<Value> {
        c.iter()
            .map(|c| {
                serde_json::to_value(Check {
                    ffmpeg_log: Vec::new(),
                    ..c.clone()
                })
                .unwrap()
            })
            .collect()
    };
    assert_eq!(without_log(&read), without_log(&made));

    must_fail(
        "a row with its stage times taken out",
        row_shape(&InsvRow {
            stages: Vec::new(),
            ..row.clone()
        }),
    );
    must_fail(
        "the 8K30 row with no bound",
        row_shape(&InsvRow {
            k3_bound_mib: None,
            ..row.clone()
        }),
    );
    // The run measured in this process, the second export it ran here.
    let in_process = || {
        export_measured(ExportJob {
            decoder: Decoder::Software,
            overwrite: true,
            ..ExportJob::new(
                project.clone(),
                scratch.0.join("in-process.mp4"),
                common::gpu().clone(),
            )
        })
        .unwrap()
    };
    let earlier = in_process();
    let here = in_process();
    let mib = |m: &Measured| m.rss_kib.map(|k| k as f64 / 1024.0);
    let why = must_fail(
        "the row's run measured in this process after an earlier export",
        row_shape(&InsvRow {
            rss_mib: mib(&here)
                .map(|m| vec![m])
                .ok_or_else(|| "no peak".to_owned()),
            ran_in: vec![here.ran_in],
            ..row.clone()
        }),
    );
    assert!(why.contains("fresh process"), "{why}");
    eprintln!(
        "peak RSS growth: {:.1?} MiB in a child of its own; {:.1?} MiB and then {:.1?} MiB in \
         this process ({why})",
        row.rss_mib,
        mib(&earlier),
        mib(&here)
    );
    must_fail(
        "VA-API's decode for Vulkan Video's",
        decoded_on(
            &DecodeReport {
                path: VAAPI,
                fallback: None,
            },
            VULKAN_VIDEO,
        ),
    );
    must_fail(
        "Vulkan Video's decode with a fallback",
        decoded_on(
            &DecodeReport {
                fallback: Some(Fallback {
                    from: VULKAN_VIDEO,
                    code: "hw_failed",
                    reason: "a fault planted in the report".into(),
                }),
                ..vulkan
            },
            VULKAN_VIDEO,
        ),
    );
    drop(scratch);
    eprintln!(
        "the_insv_bench_measures_a_small_pair: {:.3} s, of its 0.5 s share (the small file \
         written in {written:.3} s, the row measured in {measured:.3} s)",
        began.elapsed().as_secs_f64()
    );
}

/// Tier 1's hold on H4's note ([`color_found`]): a file's checks with
/// F052's `color` among them give what it found. Controls: the checks
/// with `color` taken out, and none at all.
#[test]
fn the_color_note_reads_the_files_color_check() {
    let check = |name: &'static str, found: &str| Checked {
        name,
        found: found.to_owned(),
    };
    let tags = "range tv, matrix bt709, transfer bt709, primaries bt709";
    let checks = [
        check("probe", "mp4"),
        check("color", tags),
        check("frames", "60"),
    ];
    assert_eq!(color_found(&checks), Ok(tags));
    let why = must_fail(
        "checks with no color check give one",
        color_found(&[check("probe", "mp4"), check("frames", "60")]),
    );
    assert!(why.contains("no color check"), "{why}");
    must_fail("no checks give a color check", color_found(&[]));
}

/// Tier 1's hold on F095's row's gate ([`vulkan_decodes`]): doctor's
/// Vulkan Video check of the clip's format working lets the row run,
/// and so does one among others. Controls, each a set of checks that
/// must keep the row from running, its words naming doctor's verdict:
/// the check failing (its reason and fault), not tested, working on
/// VA-API alone, working for another format, no check of the format,
/// and a stream no check covers.
#[test]
fn the_f095_row_runs_where_doctor_finds_vulkan_video_decoding() {
    let check = |format: &str, path: &str, result, reason: Option<&str>, fault| Check {
        format: format.to_owned(),
        path: path.to_owned(),
        codec: "hevc".to_owned(),
        result,
        reason: reason.map(str::to_owned),
        fault,
        ffmpeg_log: Vec::new(),
    };
    let works = check("HEVC Main", VULKAN_VIDEO, CheckResult::Works, None, None);
    let main = Some("HEVC Main");
    vulkan_decodes(std::slice::from_ref(&works), main).unwrap();
    let others = [
        check(
            "H.264 High",
            VULKAN_VIDEO,
            CheckResult::Fails,
            Some("no"),
            None,
        ),
        check("HEVC Main", "vaapi", CheckResult::Works, None, None),
        works.clone(),
    ];
    vulkan_decodes(&others, main).unwrap();

    for (what, checks, format, words) in [
        (
            "a failing check",
            vec![check(
                "HEVC Main",
                VULKAN_VIDEO,
                CheckResult::Fails,
                Some("the picture differs from software's"),
                Some(doctor::Fault::WrongOutput),
            )],
            main,
            "fails: the picture differs from software's (wrong output)",
        ),
        (
            "a check not tested",
            vec![check(
                "HEVC Main",
                VULKAN_VIDEO,
                CheckResult::NotTested,
                Some("no Vulkan device"),
                None,
            )],
            main,
            "not tested: no Vulkan device",
        ),
        (
            "a check that works on VA-API alone",
            vec![check("HEVC Main", "vaapi", CheckResult::Works, None, None)],
            main,
            "no Vulkan Video check of HEVC Main",
        ),
        (
            "a check of another format",
            vec![check(
                "H.264 High",
                VULKAN_VIDEO,
                CheckResult::Works,
                None,
                None,
            )],
            main,
            "no Vulkan Video check of HEVC Main",
        ),
        (
            "no checks",
            Vec::new(),
            main,
            "no Vulkan Video check of HEVC Main",
        ),
        (
            "a stream no check covers",
            vec![works.clone()],
            None,
            "no check covers the clip's stream",
        ),
    ] {
        let why = must_fail(
            &format!("{what} lets F095's row run"),
            vulkan_decodes(&checks, format),
        );
        assert!(why.contains(words), "{what}: {why:?} doesn't say {words:?}");
        eprintln!("{what}: {why}");
    }
}

/// The decode path the export's chooser picks for a camera's pair whose
/// lenses are in doctor's `format` from `checks` (K1's rule, M3 plan
/// amendment 4, as `pipeline::pair_decode` reads it): Vulkan Video where
/// they say Vulkan Video decodes it, else VA-API where they say VA-API
/// does, else software.
fn chosen_path(checks: &[Check], format: Option<&str>) -> &'static str {
    let works = |path: &str| {
        checks.iter().any(|c| {
            Some(c.format.as_str()) == format && c.path == path && c.result == CheckResult::Works
        })
    };
    if works(VULKAN_VIDEO) {
        VULKAN_VIDEO
    } else if works(VAAPI) {
        VAAPI
    } else {
        SOFTWARE
    }
}

/// Doctor's format of `master`'s lens track 0, as the export reads it
/// for its choice.
fn lens_format(master: &Path) -> Option<&'static str> {
    let report = probe::probe(master).unwrap();
    let track = report.camera_file.lenses.as_ref()?.tracks[0];
    format_of(report.streams.iter().find(|s| s.index == track)?)
}

/// Doctor's format of the first video stream of `clip`, a single
/// stream's file, as the export reads it for its decode.
fn clip_format(clip: &Path) -> Option<&'static str> {
    let report = probe::probe(clip).unwrap();
    format_of(report.streams.iter().find(|s| s.video.is_some())?)
}

/// Doctor's format of stream `s`: its [`Check::format`], `None` for a
/// stream no check covers.
fn format_of(s: &probe::StreamInfo) -> Option<&'static str> {
    let v = s.video.as_ref()?;
    doctor::check_format(s.codec.as_deref()?, v.bit_depth, v.chroma_subsampling)
}

/// The 5.7K30 row: the whole of hw-test's 5.7K30 twin of the perf pair.
const FIVE_K_ROW: &str = "export 4k30 from insv 5k7 h264_vaapi high";

/// The 8K30 row: the whole of clip 8.
const EIGHT_K_ROW: &str = "export 4k30 from insv 8k30 h264_vaapi high";

#[test]
#[ignore = "tier2: needs a GPU with VA-API encode, Vulkan Video, the X5 samples and hw-test's perf clips"]
fn bench_export_4k30_from_insv() {
    let gpu = hardware_gpu();
    require_vaapi_encoding(&gpu);
    let five_k = tier2::require_perf_clip(&format!("{}.insv", synth::PERF_PAIR_2880_2997));
    let clip8 = tier2::samples_dir()
        .ok_or_else(|| "no samples folder".to_owned())
        .and_then(|d| samples::master_in(&d, samples::entry("tripod_seam")));
    bench::note(format!("export from insv on {}", gpu.caps.info.name));
    let began = Instant::now();
    let checks: Arc<[Check]> = doctor::decode_checks(&node_of(&gpu)).into();
    bench::record(
        "export decode checks",
        began.elapsed().as_secs_f64() * 1e3,
        "ms",
    );
    let mut rows = Vec::new();
    let mut failed = Vec::new();
    for (name, master, eight_k) in [
        (FIVE_K_ROW, Ok(five_k), false),
        (EIGHT_K_ROW, clip8.clone(), true),
    ] {
        let master = match master {
            Ok(m) => m,
            Err(why) => {
                bench::not_measured(name, &why);
                continue;
            }
        };
        let project = camera_project(&master, UHD, Codec::H264, EncoderChoice::Vaapi, None);
        let report = probe::probe(&master).unwrap();
        let (n, all) = blended(&project, &stored_rig(&project, &report), 4);
        bench::note(format!(
            "{name}: {}, the camera's source as camera_source gives it, looking {SEAM_YAW}° of \
             yaw onto a side seam; {:.1} % of the view blends by the rig's weights",
            master.display(),
            100.0 * n as f64 / all as f64
        ));
        match measure_insv(
            &gpu,
            &project,
            Decoder::Auto,
            EncoderChoice::Vaapi,
            Some(checks.clone()),
            name,
            bench::runs(),
            eight_k,
        ) {
            Ok(row) => rows.push((row, master)),
            Err(why) => failed.push(why),
        }
    }
    // Both rows recorded: each decoded where the chooser picks from the
    // checks passed in, and never in software with a fallback.
    for (row, master) in &rows {
        let want = chosen_path(&checks, lens_format(master));
        if let Err(why) = decoded_on(&row.decode, want) {
            failed.push(format!(
                "{}: {why}, where doctor's checks pick {want}",
                row.name
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    let slow: Vec<String> = rows
        .iter()
        .filter(|(row, _)| row.median_fps() < 30.0)
        .map(|(row, _)| row.numbers())
        .collect();
    assert!(
        slow.is_empty(),
        "a 4K30 export from a camera's file under real time (30 fps):\n{}",
        slow.join("\n")
    );
    if let Err(why) = clip8 {
        tier2::skip(format!(
            "{EIGHT_K_ROW} not measured ({why}); {FIVE_K_ROW} recorded and judged"
        ));
    }
}

/// 360 at 3840 × 1920, the smallest 360 preset, inside the hardware
/// encoders' 4096 (pipeline.rs's `H264_HARDWARE_WIDTH`).
const SPHERE: Output = Output::Equirect {
    width: 3840,
    orientation: Orientation::IDENTITY,
};

/// Whether a worst frame keeps `floor`, PSNR and SSIM both; when not,
/// which it misses.
fn within((psnr, ssim): (f64, f64), (floor_psnr, floor_ssim): (f64, f64)) -> Result<(), String> {
    match (psnr >= floor_psnr, ssim >= floor_ssim) {
        (true, true) => Ok(()),
        (false, true) => Err(format!("PSNR {psnr:.2} < {floor_psnr}")),
        (true, false) => Err(format!("SSIM {ssim:.5} < {floor_ssim}")),
        (false, false) => Err(format!(
            "PSNR {psnr:.2} < {floor_psnr} and SSIM {ssim:.5} < {floor_ssim}"
        )),
    }
}

/// M2's Tier 2 floor for h264_vaapi's flat 8-bit export ([`cases`]):
/// odin's on the synthetic grid less 3 dB and 0.003.
const H264_VAAPI_FLOOR: (f64, f64) = (47.7, 0.994);

/// hevc_vaapi's, as [`cases`] holds it.
const HEVC_VAAPI_FLOOR: (f64, f64) = (50.1, 0.995);

/// A fault a Tier 1 control plants in [`LensReader`]; never on the
/// hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReaderFault {
    None,
    /// The frame each lens decoded past a stretch's end is dropped, not
    /// handed out at the next stretch's start.
    ForgetsAhead,
}

/// Frames of each lens of a camera's file decoded in software, from the
/// start, by the stream each track names, as `common::lens_frames`
/// decodes them, handed out a stretch at a time ([`LensReader::upto`]):
/// every frame of an 8K pair, held at once, would take gigabytes.
struct LensReader {
    decs: [Box<dyn spherecut_media::backend::VideoDecode>; 2],
    /// The output frames [`judge_pair`] judges at once: [`STRETCH`].
    stretch: usize,
    /// The last frame each lens handed out, shown at the next stretch's
    /// start.
    held: [Option<Arc<VideoFrame>>; 2],
    /// A frame decoded past the last stretch's end.
    ahead: [Option<Arc<VideoFrame>>; 2],
    fault: ReaderFault,
}

impl LensReader {
    fn open(master: &Path) -> LensReader {
        let report = probe::probe(master).unwrap();
        let tracks = report
            .camera_file
            .lenses
            .as_ref()
            .expect("a camera's pair of lenses")
            .tracks;
        let decs = tracks.map(|stream| {
            let req = VideoRequest {
                stream: Some(stream),
                decode: DecodeMode::Software,
                ..VideoRequest::default()
            };
            FfmpegBackend::new().open_video(master, &req).unwrap()
        });
        LensReader {
            decs,
            stretch: STRETCH,
            held: [None, None],
            ahead: [None, None],
            fault: ReaderFault::None,
        }
    }

    /// Each lens's frames from the last stretch's end through `until`:
    /// the one shown then, and every frame at or before `until`, so that
    /// `common::held` finds the frame shown at any time of the stretch.
    fn upto(&mut self, until: Time) -> [Vec<Arc<VideoFrame>>; 2] {
        let stop = StopToken::never();
        let mut out: [Vec<Arc<VideoFrame>>; 2] = [Vec::new(), Vec::new()];
        for (k, frames) in out.iter_mut().enumerate() {
            frames.extend(self.held[k].take());
            loop {
                let f = match self.ahead[k].take() {
                    Some(f) => f,
                    None => match self.decs[k].next_frame(&stop).unwrap() {
                        NextFrame::Frame(f) => f,
                        NextFrame::End | NextFrame::Stopped => break,
                    },
                };
                if f.time > until {
                    if frames.is_empty() {
                        frames.push(f.clone());
                    }
                    if self.fault != ReaderFault::ForgetsAhead {
                        self.ahead[k] = Some(f);
                    }
                    break;
                }
                frames.push(f);
            }
            self.held[k] = frames.last().cloned();
        }
        out
    }
}

/// The frames judged at once by [`judge_pair`] on the hardware.
const STRETCH: usize = 8;

/// Each frame of `out`, `project`'s export, against the pair reference
/// of the lenses `lenses` reads ([`pair_references`]) through `rig` with
/// `gains`, rendered on `gpu` in `yuv`, a stretch of `lenses.stretch`
/// frames at a time: each one's luma PSNR and SSIM.
fn judge_pair(
    gpu: &Gpu,
    project: &Project,
    lenses: LensReader,
    out: &Path,
    rig: &Rig,
    gains: &Gains,
    yuv: YuvLayout,
) -> Vec<(f64, f64)> {
    judge_pair_turned(gpu, project, lenses, out, rig, gains, yuv, None)
}

/// `S`, display from rig, of the source frame lens 0 shows at a clip
/// time: what [`judge_pair_turned`] turns each reference frame's views
/// by.
type TurnAt<'a> = &'a dyn Fn(Time) -> DQuat;

/// [`judge_pair`], each reference frame's views turned by `turn` at the
/// time of the frame lens 0 shows (`S⁻¹ · q`, D109, as the export turns
/// them at the held pair's time, design 4.2), or as they are with none.
#[expect(
    clippy::too_many_arguments,
    reason = "judge_pair's seven, and the turn"
)]
fn judge_pair_turned(
    gpu: &Gpu,
    project: &Project,
    mut lenses: LensReader,
    out: &Path,
    rig: &Rig,
    gains: &Gains,
    yuv: YuvLayout,
    turn: Option<TurnAt<'_>>,
) -> Vec<(f64, f64)> {
    let plan = FramePlan::new(project.the_clip().source, project.the_sequence().rate).unwrap();
    let size = project.the_sequence().output.size();
    let mut dec = open(out);
    let stop = StopToken::never();
    let SeekOutcome::Frame { frame, .. } = dec.seek(Time::ZERO, SeekMode::Exact, &stop).unwrap()
    else {
        panic!("seek stopped");
    };
    let mut next = Some(frame);
    let mut m = Vec::new();
    let mut n = 0u64;
    while next.is_some() {
        let mut got = Vec::new();
        while got.len() < lenses.stretch {
            let Some(f) = next.take() else {
                break;
            };
            got.push(f);
            if let NextFrame::Frame(f) = dec.next_frame(&stop).unwrap() {
                next = Some(f);
            }
        }
        for g in &got {
            let (w, h, _) = luma(g.as_ref());
            assert_eq!(
                (w, h),
                (size.0 as usize, size.1 as usize),
                "{} decodes at another size than the output's",
                out.display()
            );
        }
        let which: Vec<u64> = (n..n + got.len() as u64).collect();
        let until = plan.source_time(*which.last().unwrap()).unwrap();
        let shown = lenses.upto(until);
        let want = match turn {
            None => pair_references(gpu, project, &shown, rig, gains, yuv, &which),
            Some(turn) => turned_references(gpu, project, &shown, rig, gains, yuv, &which, turn),
        };
        m.extend(measure(
            got.iter()
                .map(|g| g.as_ref())
                .zip(want.iter().map(Vec::as_slice)),
        ));
        n += got.len() as u64;
    }
    m
}

/// `common::pair_references` with each frame's views turned by `turn`
/// at the time of the frame lens 0 shows, as the export turns a
/// stabilised pair's (`FrameViews::turned`, D109).
#[expect(
    clippy::too_many_arguments,
    reason = "pair_references' seven, and the turn"
)]
fn turned_references(
    gpu: &Gpu,
    project: &Project,
    lenses: &[Vec<Arc<VideoFrame>>; 2],
    rig: &Rig,
    gains: &Gains,
    yuv: YuvLayout,
    which: &[u64],
    turn: TurnAt<'_>,
) -> Vec<Vec<f64>> {
    let sequence = project.the_sequence();
    let clip = project.the_clip();
    let size = sequence.output.size();
    let plan = FramePlan::new(clip.source, sequence.rate).unwrap();
    let opts = StillOptions {
        filter: if gpu.caps.anisotropy {
            Filter::Anisotropic
        } else {
            Filter::Isotropic
        },
        placement: Placement::FULL,
        ..StillOptions::default()
    };
    let frame_s = plan.rate().frame_duration().to_secs_f64();
    let mut renderer = StillRenderer::new(gpu);
    which
        .iter()
        .map(|&n| {
            let t = plan.source_time(n).unwrap();
            let shown = [held(&lenses[0], t), held(&lenses[1], t)];
            let views = frame_views_at(
                &clip.view,
                project.targets(),
                &sequence.output,
                size,
                t.to_secs_f64(),
                frame_s,
                false,
            )
            .turned(turn(shown[0].time));
            let pair = SourceFrames::Pair {
                lenses: shown.map(|frame| LensFrame {
                    frame,
                    from: PlaneSource::Bytes,
                }),
                rig,
                gains: gains.at(shown[0].time),
            };
            let image = renderer
                .render_yuv(gpu, pair, &views.views, views.size, &opts, yuv)
                .unwrap();
            reference_luma(&image)
        })
        .collect()
}

/// The median of `values`, by the nearest rank.
fn median(values: &[f64]) -> f64 {
    bench::percentile(values, 50.0).unwrap_or(f64::NAN)
}

/// The reference rig of a camera's file for [`stitched_export_matches_preview`],
/// built by the test, never `DualFisheye::rig` of the project: the
/// file's calibration as the test reads it again, `trailer_source`'s
/// unchecked source and its snapshot's `calibration()`, as
/// `DualFisheye::rig` passes it; the built-in table's geometry for that
/// source (`table_geometry`); `Tune::default()`; front track 0; and the
/// probe's sides. Real footage has no truth, so the reference and the
/// export share the probe and the table.
fn reference_rig(master: &Path, report: &ProbeReport) -> Rig {
    let d = trailer_source(spherecut_media::Source::path(master), report)
        .unwrap()
        .expect("a calibration a stitch reads");
    Rig::build(
        &d.calibration.calibration(),
        &table_geometry(&d),
        &Tune::default(),
        0,
        sides_of(report, d.tracks),
    )
    .unwrap()
}

#[test]
#[ignore = "tier2: needs a GPU with VA-API encode, Vulkan Video and the X5 samples"]
fn stitched_export_matches_preview() {
    let gpu = hardware_gpu();
    require_vaapi_encoding(&gpu);
    let clip1 = samples::role("clip1_8k30");
    let adapter = gpu.caps.info.name.clone();
    let report = probe::probe(&clip1).unwrap();
    let checks: Arc<[Check]> = doctor::decode_checks(&node_of(&gpu)).into();
    let rig = reference_rig(&clip1, &report);
    let off = Gains::Off {};
    let scratch = Scratch::new("tier2-stitched-preview");
    // One export of clip 1 with `fault` in its job, its checks' names
    // holding the colour check, and its frames against the reference.
    let export = |project: &Project, what: &str, fault: ExportFault| -> (f64, f64) {
        let out = scratch.0.join("clip1.mp4");
        let job = ExportJob {
            decoder: Decoder::Auto,
            decode_checks: Some(checks.clone()),
            overwrite: true,
            fault,
            ..ExportJob::new(project.clone(), &out, gpu.clone())
        };
        let began = Instant::now();
        let r = run(job).unwrap_or_else(|e| panic!("clip 1 {what}: {e}"));
        let took = began.elapsed().as_secs_f64();
        note_color(&format!("clip 1 {what} on {adapter}"), &r);
        let yuv = if r.ten_bit {
            YuvLayout::I010
        } else {
            YuvLayout::I420
        };
        let m = judge_pair(
            &gpu,
            project,
            LensReader::open(&clip1),
            &out,
            &rig,
            &off,
            yuv,
        );
        std::fs::remove_file(&out).ok();
        assert_eq!(m.len() as u64, r.frames, "clip 1 {what}: frames judged");
        let (w, psnr, ssim) = (
            worst(&m),
            median(&m.iter().map(|x| x.0).collect::<Vec<_>>()),
            median(&m.iter().map(|x| x.1).collect::<Vec<_>>()),
        );
        let line = format!(
            "clip 1 {what} on {adapter}: {} frames at {}x{} through {} in {took:.1} s, decoded on \
             {}{}; worst luma PSNR {:.2} dB and SSIM {:.5}, median {psnr:.2} dB and {ssim:.5}",
            r.frames,
            r.size.0,
            r.size.1,
            r.encoder,
            r.decode.path,
            r.decode
                .fallback
                .as_ref()
                .map_or(String::new(), |f| format!(" (fell back: {})", f.reason)),
            w.0,
            w.1,
        );
        say(&line);
        w
    };
    let mut failed = Vec::new();
    for (codec, encoder, floor) in [
        (Codec::H264, "h264_vaapi", H264_VAAPI_FLOOR),
        (Codec::Hevc, "hevc_vaapi", HEVC_VAAPI_FLOOR),
    ] {
        for (output, look) in [
            (UHD, "flat 3840x2160 on a side seam"),
            (SPHERE, "360 3840x1920"),
        ] {
            let what = format!("{look} {encoder}");
            let project = camera_project(&clip1, output, codec, EncoderChoice::Vaapi, None);
            let w = export(&project, &what, ExportFault::default());
            match within(w, floor) {
                Ok(()) => say(&format!(
                    "clip 1 {what} on {adapter}: {:.2} dB and {:.5} above its floor {floor:?}",
                    w.0 - floor.0,
                    w.1 - floor.1
                )),
                Err(why) => {
                    let line = format!("clip 1 {what} on {adapter}: {why}, under {floor:?}");
                    say(&line);
                    failed.push(line);
                }
            }
        }
    }
    // Controls on the flat H.264 export, each required to miss its floor.
    let flat = camera_project(&clip1, UHD, Codec::H264, EncoderChoice::Vaapi, None);
    for (what, fault) in [
        (
            "lens 1 a frame late",
            ExportFault {
                late: [0, 1],
                ..ExportFault::default()
            },
        ),
        (
            "both a frame late",
            ExportFault {
                late: [1, 1],
                ..ExportFault::default()
            },
        ),
        (
            "gains 1.25 on lens A and 0.8 on lens B",
            ExportFault {
                gains: Some([[1.25; 3], [0.8; 3]]),
                ..ExportFault::default()
            },
        ),
    ] {
        let what = format!("flat h264_vaapi, {what}");
        let w = export(&flat, &what, fault);
        let why = must_fail(
            &format!("clip 1 {what} keeps its floor"),
            within(w, H264_VAAPI_FLOOR),
        );
        say(&format!(
            "clip 1 {what} on {adapter}: missed ({why}): {:.2} dB and {:.5} under its floor \
             {H264_VAAPI_FLOOR:?}",
            H264_VAAPI_FLOOR.0 - w.0,
            H264_VAAPI_FLOOR.1 - w.1
        ));
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// An 8-bit still's pixels, for spherecut_render::compare.
fn rgb_view(still: &Image) -> compare::View<'_, u8> {
    let Pixels::Rgb8(rgb) = &still.pixels else {
        panic!("an 8-bit still")
    };
    compare::View::new(still.width as usize, still.height as usize, 3, rgb)
}

/// `got` against `want` by D86's rule across drivers
/// ([`compare::AcrossDrivers`], as the app's rung 5 judges it,
/// crates/app/tests/stitch.rs): its numbers, with its verdict.
fn across_drivers(got: &Image, want: &Image) -> (compare::AcrossDrivers, Result<(), String>) {
    let d = compare::AcrossDrivers::of(rgb_view(got), rgb_view(want)).unwrap();
    let verdict = d.verdict();
    (d, verdict)
}

/// A miss of the rule across drivers kept to look at: `got` (on
/// `adapter`) and `want` (lavapipe's) as binary PPMs in a folder of this
/// binary's under `CARGO_TARGET_TMPDIR`, their paths printed, with the
/// first pixels more than 4 LSB apart and how many such pixels each
/// tenth of the rows holds.
fn keep_apart(name: &str, adapter: &str, got: &Image, want: &Image) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("across-drivers");
    std::fs::create_dir_all(&dir).unwrap();
    for (side, still) in [("hw", got), ("lavapipe", want)] {
        let Pixels::Rgb8(rgb) = &still.pixels else {
            panic!("an 8-bit still")
        };
        let mut ppm = format!("P6\n{} {}\n255\n", still.width, still.height).into_bytes();
        ppm.extend_from_slice(rgb);
        let to = dir.join(format!("{name}-{side}.ppm"));
        std::fs::write(&to, ppm).unwrap();
        say(&format!(
            "kept {} ({side}{})",
            to.display(),
            if side == "hw" {
                format!(", {adapter}")
            } else {
                String::new()
            }
        ));
    }
    let (g, w) = (rgb_view(got), rgb_view(want));
    let past = compare::diff_stats(g, w, 4.5 / 255.0).unwrap();
    let mut bands = [0usize; 10];
    for y in 0..g.height {
        for x in 0..g.width {
            let (p, q) = (g.rgb(x, y), w.rgb(x, y));
            if (0..3).any(|c| compare::sample_diff(p[c], q[c]) > 4.5 / 255.0) {
                bands[y * 10 / g.height] += 1;
            }
        }
    }
    say(&format!(
        "{name}: {} pixels past 4 LSB of {}x{}, the first {:?}; by tenths of the rows {bands:?}",
        past.count_over, g.width, g.height, past.over
    ));
}

/// The still of `project`'s first frame on `gpu`: `render_blurred` of
/// the pair of `lenses`' first frames stitched through `rig` with
/// `gains` read at lens 0's time, through the frame's one view, 8-bit
/// RGB, filtered as the export filters on that GPU.
fn first_still(
    gpu: &Gpu,
    project: &Project,
    lenses: &[Vec<Arc<VideoFrame>>; 2],
    rig: &Rig,
    gains: &Gains,
) -> Image {
    let sequence = project.the_sequence();
    let clip = project.the_clip();
    let size = sequence.output.size();
    let plan = FramePlan::new(clip.source, sequence.rate).unwrap();
    let views = frame_views_at(
        &clip.view,
        project.targets(),
        &sequence.output,
        size,
        plan.source_time(0).unwrap().to_secs_f64(),
        plan.rate().frame_duration().to_secs_f64(),
        false,
    );
    let opts = StillOptions {
        filter: if gpu.caps.anisotropy {
            Filter::Anisotropic
        } else {
            Filter::Isotropic
        },
        placement: Placement::FULL,
        ..StillOptions::default()
    };
    let first = [&lenses[0][0], &lenses[1][0]];
    let pair = SourceFrames::Pair {
        lenses: first.map(|f| LensFrame {
            frame: f.as_ref(),
            from: PlaneSource::Bytes,
        }),
        rig,
        gains: gains.at(first[0].time),
    };
    StillRenderer::new(gpu)
        .render_blurred(gpu, pair, &views.views[..1], views.size, &opts)
        .unwrap()
}

/// Rung 4's references rendered so far, by the output and whether the
/// export was in 10 bits, each frame's luma.
type References = Vec<((Output, bool), Vec<Vec<f64>>)>;

#[test]
#[ignore = "tier2: needs a GPU (RADV) with VA-API"]
fn rung4_on_the_hardware_adapter() {
    let hw = hardware_gpu();
    let adapter = hw.caps.info.name.clone();
    let lavapipe = common::gpu();
    let scratch = Scratch::new("tier2-rung4");
    let f = stitch_fixture(&scratch.0.join("fixture")).unwrap();
    let lenses = lens_frames(&f.files.master);
    let truth = spherecut_synth::rung::camera();
    let rig_of = |tune: &Tune| {
        spherecut_boundary::sphere_rig(&truth.cal, &f.spec.calib, tune, f.front_track, f.sides)
            .unwrap()
    };
    let rig = rig_of(&f.tune);
    let checks: Arc<[Check]> = doctor::decode_checks(&node_of(&hw)).into();
    let all: Vec<u64> = (0..8).collect();
    let mut references: References = Vec::new();
    let mut failed = Vec::new();
    // `project` exported on `gpu`, decoded as `decoder` says, with
    // `fault`: its 8 frames' worst against rung 4's reference, rendered
    // on lavapipe from the frames decoded in software.
    let mut export = |gpu: &Gpu, decoder: Decoder, project: &Project, what: &str, fault| {
        let out = scratch.0.join("rung4.mp4");
        let job = ExportJob {
            decoder,
            decode_checks: Some(checks.clone()),
            overwrite: true,
            fault,
            ..ExportJob::new(project.clone(), &out, gpu.clone())
        };
        let began = Instant::now();
        let r = run(job).unwrap_or_else(|e| panic!("{what}: {e}"));
        let took = began.elapsed().as_secs_f64();
        assert_eq!(r.frames, 8, "{what}");
        let got = frames(&out);
        std::fs::remove_file(&out).ok();
        let output = project.the_sequence().output;
        let key = (output, r.ten_bit);
        let at = match references.iter().position(|(k, _)| *k == key) {
            Some(i) => i,
            None => {
                let yuv = if r.ten_bit {
                    YuvLayout::I010
                } else {
                    YuvLayout::I420
                };
                let want =
                    pair_references(lavapipe, project, &lenses, &rig, &f.fixed_gains, yuv, &all);
                references.push((key, want));
                references.len() - 1
            }
        };
        let m = measure(
            got.iter()
                .map(|g| g.as_ref())
                .zip(references[at].1.iter().map(Vec::as_slice)),
        );
        let w = worst(&m);
        say(&format!(
            "rung 4 {what} on {}: {} frames through {} in {took:.2} s, decoded on {}{}; worst \
             luma PSNR {:.2} dB, SSIM {:.5}",
            gpu.caps.info.name,
            r.frames,
            r.encoder,
            r.decode.path,
            r.decode
                .fallback
                .as_ref()
                .map_or(String::new(), |f| format!(" (fell back: {})", f.reason)),
            w.0,
            w.1
        ));
        w
    };
    let mut judged = |what: &str, w: (f64, f64), floor: (f64, f64)| match within(w, floor) {
        Ok(()) => say(&format!(
            "rung 4 {what}: {:.2} dB and {:.5} above its floor {floor:?}",
            w.0 - floor.0,
            w.1 - floor.1
        )),
        Err(why) => {
            let line = format!("rung 4 {what}: {why}, under {floor:?}");
            say(&line);
            failed.push(line);
        }
    };
    // (i) rung 4's four cells of the fixture on the hardware adapter,
    // decoded where doctor's checks pick, and on lavapipe in software,
    // each at its blessed floor; the tune dropped on the hardware's must
    // miss it.
    let cells = [
        ("flat libx264", SQUARE, Codec::H264, RUNG4_FLAT_X264),
        ("flat libx265", SQUARE, Codec::Hevc, RUNG4_FLAT_X265),
        ("360 libx264", SPHERE, Codec::H264, RUNG4_360_X264),
        ("360 libx265", SPHERE, Codec::Hevc, RUNG4_360_X265),
    ];
    for (cell, output, codec, floor) in cells {
        let project = on_the_seam(&f.fixed, output, codec, EncoderChoice::Software);
        let w = export(&hw, Decoder::Auto, &project, cell, ExportFault::default());
        judged(&format!("{cell} on {adapter}"), w, floor);
        let w = export(
            lavapipe,
            Decoder::Software,
            &project,
            cell,
            ExportFault::default(),
        );
        judged(&format!("{cell} on lavapipe"), w, floor);
        let dropped = ExportFault {
            default_tune: true,
            ..ExportFault::default()
        };
        let dropped_cell = format!("{cell}, tune dropped");
        let w = export(&hw, Decoder::Auto, &project, &dropped_cell, dropped);
        let why = must_fail(
            &format!("{cell} with the tune dropped on {adapter} keeps its floor"),
            within(w, floor),
        );
        say(&format!(
            "rung 4 {dropped_cell} on {adapter}: missed ({why}): {:.2} dB and {:.5} under its \
             floor {floor:?}",
            floor.0 - w.0,
            floor.1 - w.1
        ));
    }
    // (iii) each output through h264_vaapi and hevc_vaapi, at M2's Tier
    // 2 floors, where VA-API encoding is on (D81).
    let encoding_off = hw::vaapi_encode_off(&node_of(&hw));
    if let Some(why) = &encoding_off {
        say(&format!(
            "rung 4 the VA-API exports on {adapter}: not run, {why}"
        ));
    }
    let vaapi_outputs = if encoding_off.is_some() {
        Vec::new()
    } else {
        vec![("flat", SQUARE), ("360", SPHERE)]
    };
    for (look, output) in vaapi_outputs {
        for (encoder, codec, floor) in [
            ("h264_vaapi", Codec::H264, H264_VAAPI_FLOOR),
            ("hevc_vaapi", Codec::Hevc, HEVC_VAAPI_FLOOR),
        ] {
            let what = format!("{look} {encoder}");
            let project = on_the_seam(&f.fixed, output, codec, EncoderChoice::Vaapi);
            let w = export(&hw, Decoder::Auto, &project, &what, ExportFault::default());
            judged(&format!("{what} on {adapter}"), w, floor);
        }
    }
    // (ii) the hardware adapter's still of the first pair against
    // lavapipe's, by D86's rule across drivers; the still of
    // Tune::default()'s rig must fail it, and so must this adapter's still
    // with lens B yawed 0.05°, the rule's reach on this adapter.
    let flat = on_the_seam(&f.fixed, SQUARE, Codec::H264, EncoderChoice::Software);
    let want = first_still(lavapipe, &flat, &lenses, &rig, &f.fixed_gains);
    let got = first_still(&hw, &flat, &lenses, &rig, &f.fixed_gains);
    let (d, verdict) = across_drivers(&got, &want);
    say(&format!(
        "rung 4 the first pair's still on {adapter} against lavapipe's: {d}{}",
        verdict
            .as_ref()
            .err()
            .map_or(String::new(), |why| format!(": fails the rule ({why})"))
    ));
    if let Err(why) = verdict {
        keep_apart("rung4-first-pair", &adapter, &got, &want);
        failed.push(format!(
            "the first pair's still on {adapter} against lavapipe's: {why}"
        ));
    }
    let untuned = first_still(
        &hw,
        &flat,
        &lenses,
        &rig_of(&Tune::default()),
        &f.fixed_gains,
    );
    let (d, verdict) = across_drivers(&untuned, &want);
    let why = must_fail(
        "the still with the tune dropped keeps the rule across drivers",
        verdict,
    );
    say(&format!(
        "rung 4 the first pair's still with the tune dropped on {adapter} against lavapipe's: \
         {d}: missed ({why})"
    ));
    let mut turned = f.tune;
    turned.lenses[1].ypr_deg[0] += 0.05;
    let yawed = first_still(&hw, &flat, &lenses, &rig_of(&turned), &f.fixed_gains);
    let (d, verdict) = across_drivers(&yawed, &want);
    match verdict {
        Ok(()) => failed.push(format!(
            "the first pair's still on {adapter} with lens B yawed 0.05° keeps the rule \
             across drivers against lavapipe's: {d}"
        )),
        Err(why) => say(&format!(
            "rung 4 the first pair's still with lens B yawed 0.05° on {adapter} against \
             lavapipe's: {d}: missed ({why})"
        )),
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

// Tier 1's holds on the hardware tests' judges.

/// The name of a run's folder for [`turning_small`], before the id of
/// its process.
const TURNING_RUN: &str = "export-turning-small-";

/// Synth's small camera file (`InsvSpec::small()`, 2 × 384²) cut to its
/// first 8 frames, its rig turning as the moving twin's does
/// (`moving_spec`: about +Y at 30° a second), so that a lens shown a
/// frame late, or a frame read out of turn, differs. Written once a
/// binary, into a folder of this binary's kept for the run; the folders
/// of runs that have ended go first, so that they don't pile up.
fn turning_small() -> &'static Path {
    static MASTER: OnceLock<PathBuf> = OnceLock::new();
    MASTER.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let name = e.file_name();
            let pid = name
                .to_str()
                .and_then(|n| n.strip_prefix(TURNING_RUN))
                .and_then(|p| p.parse::<u32>().ok());
            if let Some(pid) = pid
                && !Path::new(&format!("/proc/{pid}")).exists()
            {
                std::fs::remove_dir_all(e.path()).ok();
            }
        }
        let dir = root.join(format!("{TURNING_RUN}{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let small = InsvSpec::small();
        let (frames, rate) = (8, small.rate);
        let mut spec = InsvSpec {
            name: "VID_20250101_120000_00_009.insv".into(),
            frames,
            records: Records::x5_like(
                std::slice::from_ref(&x5_like()),
                &x5_like_planted(),
                frames,
                rate,
            ),
            ..small
        };
        spec.rig.motion = moving_spec().rig.motion;
        let began = Instant::now();
        let master = write_insv(&spec, &dir).unwrap().master;
        eprintln!(
            "wrote the turning small file in {:.3} s",
            began.elapsed().as_secs_f64()
        );
        master
    })
}

/// Whether two judges of one export gave the same numbers, frame for
/// frame and to the bit; when not, the first frame that differs.
fn same_judge(got: &[(f64, f64)], want: &[(f64, f64)]) -> Result<(), String> {
    if got.len() != want.len() {
        return Err(format!("{} frames judged, not {}", got.len(), want.len()));
    }
    let differs = |(g, w): (&(f64, f64), &(f64, f64))| {
        g.0.to_bits() != w.0.to_bits() || g.1.to_bits() != w.1.to_bits()
    };
    match got.iter().zip(want).position(differs) {
        None => Ok(()),
        Some(n) => Err(format!("frame {n} judged {:?}, not {:?}", got[n], want[n])),
    }
}

/// Whether two rigs are the same; which lenses differ when not.
fn same_rig(got: &Rig, want: &Rig) -> Result<(), String> {
    if got == want {
        return Ok(());
    }
    let lenses: Vec<usize> = (0..2)
        .filter(|&b| got.lenses[b] != want.lenses[b])
        .collect();
    Err(format!("lenses {lenses:?} differ, or the seam's numbers"))
}

/// `project`'s stored camera source with `change` made to it, its rig at
/// the tracks' sides in `report`'s file.
fn rig_with(
    project: &Project,
    report: &ProbeReport,
    change: impl FnOnce(&mut spherecut_core::project::DualFisheye),
) -> Rig {
    let spherecut_core::project::Source::DualFisheye(d) = &project.media()[0].source else {
        panic!("not a camera's source");
    };
    let mut d = (**d).clone();
    change(&mut d);
    d.rig(sides_of(report, d.tracks)).unwrap()
}

/// Tier 1's hold on [`stitched_export_matches_preview`]'s judge
/// ([`judge_pair`], [`LensReader`] and [`reference_rig`]): synth's small
/// camera file, its rig turning ([`turning_small`]), made a project by
/// [`camera_project`], flat 1:1 at 1080 on the side seam, exported on
/// lavapipe in software, its 8 frames. [`reference_rig`] of the file is
/// the rig the export builds from the project ([`stored_rig`]); the judge
/// a stretch of 8 frames at a time ([`STRETCH`], the hardware's) and 3 at
/// a time gives the numbers the whole file judged at once gives, to the
/// bit, through `common::pair_references` of every frame of each lens
/// (`common::lens_frames`); and every frame keeps PLAN's 40 dB and 0.98.
/// Controls, each the same check given what must fail it: the reader
/// that forgets the frame it read past a stretch's end, judged 3 frames
/// at a time, against the whole file's numbers; the export with lens 1 a
/// frame late, against PLAN's floor; and the rig with the other track
/// forward, as a reference that read the front track wrongly would build
/// it, against the export's rig and against PLAN's floor. It prints its
/// time.
#[test]
fn the_preview_judge_reads_a_turning_pair_a_stretch_at_a_time() {
    let began = Instant::now();
    let master = turning_small();
    let report = probe::probe(master).unwrap();
    let gpu = common::gpu();
    let scratch = Scratch::new("preview-judge");
    let project = camera_project(master, SQUARE, Codec::H264, EncoderChoice::Software, None);
    let export = |what: &str, fault: ExportFault| -> PathBuf {
        let out = scratch.0.join(format!("{what}.mp4"));
        let job = ExportJob {
            decoder: Decoder::Software,
            fault,
            ..ExportJob::new(project.clone(), &out, gpu.clone())
        };
        let r = run(job).unwrap();
        assert_eq!((r.frames, r.ten_bit), (8, false), "{what}");
        out
    };
    let out = export("passing", ExportFault::default());
    let off = Gains::Off {};
    let judge = |reader: LensReader, out: &Path, rig: &Rig| {
        judge_pair(gpu, &project, reader, out, rig, &off, YuvLayout::I420)
    };

    // The rig the test builds from the file is the export's.
    let rig = reference_rig(master, &report);
    same_rig(&rig, &stored_rig(&project, &report)).unwrap();

    // A stretch at a time, as the whole file at once.
    let all: Vec<u64> = (0..8).collect();
    let got = frames(&out);
    let want = pair_references(
        gpu,
        &project,
        &lens_frames(master),
        &rig,
        &off,
        YuvLayout::I420,
        &all,
    );
    let whole = measure(
        got.iter()
            .map(|g| g.as_ref())
            .zip(want.iter().map(Vec::as_slice)),
    );
    let eights = judge(LensReader::open(master), &out, &rig);
    same_judge(&eights, &whole).unwrap();
    let threes = |fault| LensReader {
        stretch: 3,
        fault,
        ..LensReader::open(master)
    };
    same_judge(&judge(threes(ReaderFault::None), &out, &rig), &whole).unwrap();
    let w = worst(&whole);
    within(w, PLAN_FLOORS).unwrap();
    eprintln!(
        "the turning small file's export: worst luma PSNR {:.2} dB, SSIM {:.5}, against PLAN's \
         {PLAN_FLOORS:?}",
        w.0, w.1
    );

    // Controls.
    let forgets = judge(threes(ReaderFault::ForgetsAhead), &out, &rig);
    let why = must_fail(
        "the reader that forgets the frame it read ahead judges as the whole file does",
        same_judge(&forgets, &whole),
    );
    eprintln!("the reader that forgets the frame it read ahead: {why}");
    let late = export(
        "lens-1-late",
        ExportFault {
            late: [0, 1],
            ..ExportFault::default()
        },
    );
    let w = worst(&judge(LensReader::open(master), &late, &rig));
    let why = must_fail(
        "lens 1 a frame late keeps PLAN's floor",
        within(w, PLAN_FLOORS),
    );
    eprintln!("lens 1 a frame late: missed ({why})");
    let flipped = rig_with(&project, &report, |d| d.front_track = 1);
    must_fail(
        "the rig with the other track forward is the export's",
        same_rig(&flipped, &stored_rig(&project, &report)),
    );
    let w = worst(&judge(LensReader::open(master), &out, &flipped));
    let why = must_fail(
        "the export judged through the rig with the other track forward keeps PLAN's floor",
        within(w, PLAN_FLOORS),
    );
    eprintln!("the rig with the other track forward: missed ({why})");
    drop(scratch);
    eprintln!(
        "the_preview_judge_reads_a_turning_pair_a_stretch_at_a_time: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// `still` with the pixels `which` (by their index in row order) moved by
/// `lsb` on every channel, up where there is room and down where there
/// isn't, or by turns up and down where `by_turns` says, as the pixel's
/// index is even or odd.
fn moved(still: &Image, which: std::ops::Range<usize>, lsb: u8, by_turns: bool) -> Image {
    let Pixels::Rgb8(rgb) = &still.pixels else {
        panic!("an 8-bit still")
    };
    let mut rgb = rgb.clone();
    for i in which {
        let down = by_turns && i % 2 == 1;
        for v in &mut rgb[3 * i..3 * i + 3] {
            *v = match v.checked_add(lsb) {
                Some(up) if !down => up,
                _ if *v >= lsb => *v - lsb,
                _ => *v + lsb,
            };
        }
    }
    Image {
        pixels: Pixels::Rgb8(rgb),
        ..still.clone()
    }
}

/// Tier 1's hold on [`rung4_on_the_hardware_adapter`]'s still judge,
/// [`across_drivers`] (D86's [`compare::AcrossDrivers`]): the still of the
/// first pair of [`turning_small`]'s camera project ([`first_still`],
/// flat 1:1 at 1080 on the side seam, on lavapipe, 1,166,400 pixels)
/// against itself keeps the rule, and so does a copy at its bounds (1,166
/// pixels more than 4 LSB off, under 0.1% of them, one of them 12 LSB
/// off). Controls, each a copy that fails the rule on one arm alone, its
/// words naming that arm and no other: 1,167 pixels 5 LSB off (over
/// 0.1%), one pixel 13 LSB off (past 12), every pixel 4 LSB off (PSNR
/// under 48 dB, no pixel past 4 LSB) and every pixel 1 LSB off by turns
/// up and down (SSIM under 0.995 at a PSNR of 48.1 dB); and, as the
/// hardware test's controls, the stills of rigs whose lens B is yawed 1°
/// and 0.05°, the second the rule's reach (D86: 1.75% of the pixels past
/// 4 LSB on lavapipe). It prints its time.
#[test]
fn the_rule_across_drivers_fails_on_each_of_its_arms() {
    let began = Instant::now();
    let master = turning_small();
    let report = probe::probe(master).unwrap();
    let gpu = common::gpu();
    let project = camera_project(master, SQUARE, Codec::H264, EncoderChoice::Software, None);
    let lenses = lens_frames(master);
    let off = Gains::Off {};
    let want = first_still(gpu, &project, &lenses, &stored_rig(&project, &report), &off);
    let pixels = (want.width * want.height) as usize;
    assert_eq!(pixels, 1080 * 1080);
    let rule = |got: &Image| across_drivers(got, &want);

    let (d, verdict) = rule(&want);
    verdict.unwrap();
    eprintln!("the still against itself: {d}");
    // The most pixels the share keeps: 1,166 of 1,166,400.
    let most = (compare::AcrossDrivers::SHARE_PAST_4 * pixels as f64).floor() as usize;
    assert_eq!(most, 1166);
    let edge = moved(
        &moved(&want, 0..most - 1, 5, false),
        most - 1..most,
        12,
        false,
    );
    let (d, verdict) = rule(&edge);
    verdict.unwrap_or_else(|why| panic!("at the rule's bounds: {d}: {why}"));
    assert_eq!((d.past_4, d.largest_lsb), (most, 12.0), "{d}");
    eprintln!("at the rule's bounds: {d}");

    // Each arm alone.
    let arm = |what: &str, got: &Image, words: &str| {
        let (d, verdict) = rule(got);
        let why = must_fail(what, verdict);
        assert!(
            why.contains(words) && !why.contains(';'),
            "{what} fails on another arm too, or another alone: {d}: {why}"
        );
        eprintln!("{what}: {d}: fails ({why})");
    };
    arm(
        "1,167 pixels 5 LSB off keep the rule",
        &moved(&want, 0..most + 1, 5, false),
        "pixels more than 4 LSB off",
    );
    arm(
        "a pixel 13 LSB off keeps the rule",
        &moved(&want, 0..1, 13, false),
        "LSB off at",
    );
    arm(
        "every pixel 4 LSB off keeps the rule",
        &moved(&want, 0..pixels, 4, false),
        "PSNR",
    );
    arm(
        "every pixel 1 LSB off by turns keeps the rule",
        &moved(&want, 0..pixels, 1, true),
        "SSIM",
    );

    // The hardware test's controls: the tune moved, by far and by the
    // least the rule is to catch.
    for deg in [1.0, 0.05] {
        let yawed = rig_with(&project, &report, |d| d.tune.lenses[1].ypr_deg[0] += deg);
        let (d, verdict) = rule(&first_still(gpu, &project, &lenses, &yawed, &off));
        let why = must_fail(
            &format!("the still of lens B yawed {deg}° keeps the rule"),
            verdict,
        );
        eprintln!("the still of lens B yawed {deg}°: {d}: fails ({why})");
    }
    eprintln!(
        "the_rule_across_drivers_fails_on_each_of_its_arms: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// The span of clip 9 (`handheld_flips`) the stabilised export runs
/// over: its first frame, at the clip's 29.97 fps, and how many. Frames
/// 270 to 389 (9.0 to 13.0 s) hold the take's fastest turns, Lock's `S`
/// moving 7 to 8.3° between frames at the peak of each second (a scratch
/// read of `Stabilizer::at_clip` on the take, 2026-12-12), so that `S` of
/// the next frame, the control, is far from each frame's own.
const STAB_SPAN: (i64, u64) = (270, 120);

/// `project` trimmed to `count` frames of its source from frame `from`,
/// at its sequence's rate, and its media at Lock (the block's other
/// fields the default's: Lock's reference at the file's first frame).
fn locked_span(project: &Project, (from, count): (i64, u64)) -> Project {
    let mut p = project.clone();
    let rate = p.the_sequence().rate;
    let (clip, media) = (p.the_clip().id, p.the_clip().media);
    let end = from + i64::try_from(count).unwrap();
    p.apply(&[
        Edit::SetTrim {
            clip,
            start: Some(rate.frame_to_time(from).unwrap()),
            end: Some(rate.frame_to_time(end).unwrap()),
        },
        Edit::SetStabilize {
            media,
            stabilize: Stabilize {
                mode: StabilizeMode::Lock,
                ..Stabilize::default()
            },
        },
    ])
    .unwrap();
    p
}

/// [`LensReader::open`] of `master`, read past every frame before
/// `start` a stretch at a time, so that a judge of a trim that starts
/// there holds a stretch of 8K frames at once, not the clip's start.
fn lens_reader_from(master: &Path, start: Time, rate: FrameRate) -> LensReader {
    let mut lenses = LensReader::open(master);
    let mut n = 0i64;
    loop {
        let t = rate.frame_to_time(n).unwrap();
        if t >= start {
            return lenses;
        }
        drop(lenses.upto(t));
        n += STRETCH as i64;
    }
}

/// One export of [`stabilized_vs_preview`]: through which encoder, to
/// which output, and the floor its worst frame keeps.
struct StabCell {
    codec: Codec,
    encoder: &'static str,
    choice: EncoderChoice,
    output: Output,
    look: &'static str,
    floor: (f64, f64),
}

/// Each of `cells` exported from [`STAB_SPAN`]-like `span` of `clip9` at
/// Lock ([`locked_span`] of `camera_project`) on `gpu`, decoded as
/// `decoder` picks from `checks`: the export must say it applied Lock
/// with every frame on the IMU's clock and no `not_stabilized` warning,
/// and turn each frame once; then each frame against the pair reference
/// ([`judge_pair_turned`], the file's own rig from [`reference_rig`],
/// gains off) with its views turned by `S` at lens 0's shown frame, `S`
/// from `motion::stabilizer` of the project's media, each export's worst
/// and median said, and its worst held to its floor. The first cell's
/// export is judged again against references turned by `S` of the next
/// frame (`S(t + 1/rate)`), which must miss its floor (D32). Each cell's
/// span is exported again at Off and judged unturned, its worst said
/// beside Lock's and gating nothing: on real footage the encoder alone
/// may sit under M2's floors, which came from the synthetic grid (on
/// lavapipe through libx264, clip 9's frames 270 to 293 gave 42.15 dB
/// at Lock and 42.08 at Off, flat on the seam). The misses of floors
/// come back; a control that keeps its floor panics.
fn stabilized_vs_preview(
    gpu: &Gpu,
    clip9: &Path,
    cells: &[StabCell],
    decoder: Decoder,
    checks: Option<Arc<[Check]>>,
    span: (i64, u64),
) -> Vec<String> {
    let adapter = gpu.caps.info.name.clone();
    let report = probe::probe(clip9).unwrap();
    let rig = reference_rig(clip9, &report);
    let off = Gains::Off {};
    let scratch = Scratch::new("tier2-stabilized-preview");
    let mut failed = Vec::new();
    for (k, cell) in cells.iter().enumerate() {
        let what = format!("{} {}", cell.look, cell.encoder);
        let base = camera_project(clip9, cell.output, cell.codec, cell.choice, None);
        let project = locked_span(&base, span);
        let rate = project.the_sequence().rate;
        let start = project.the_clip().source.start;
        let media = project
            .media_by_id(project.the_clip().media)
            .unwrap()
            .clone();
        let stab = motion::stabilizer(&media)
            .unwrap_or_else(|e| panic!("clip 9's motion: {e}"))
            .expect("Lock has a stabiliser");
        assert_eq!(
            stab.frames_outside(),
            0,
            "clip 9's frames off the IMU's span"
        );
        let out = scratch.0.join("clip9.mp4");
        let log = StabLog::default();
        let job = ExportJob {
            decoder,
            decode_checks: checks.clone(),
            overwrite: true,
            fault: ExportFault {
                stab_log: Some(log.clone()),
                ..ExportFault::default()
            },
            ..ExportJob::new(project.clone(), &out, gpu.clone())
        };
        let began = Instant::now();
        let r = run(job).unwrap_or_else(|e| panic!("clip 9 at Lock, {what}: {e}"));
        let took = began.elapsed().as_secs_f64();
        note_color(&format!("clip 9 at Lock, {what} on {adapter}"), &r);
        let info = r.stabilize.as_ref().unwrap_or_else(|| {
            panic!(
                "clip 9 at Lock, {what}: the export applied no stabilisation: {:?}",
                r.warnings
            )
        });
        assert_eq!(
            (info.mode, info.frames_outside),
            (StabilizeMode::Lock, 0),
            "clip 9 at Lock, {what}: {info:?}"
        );
        assert!(
            r.warnings.iter().all(|w| w.code != codes::NOT_STABILIZED),
            "clip 9 at Lock, {what}: {:?}",
            r.warnings
        );
        let seen = log.seen();
        assert_eq!(
            seen.len() as u64,
            r.frames,
            "clip 9 at Lock, {what}: each frame turned once"
        );
        let turned_deg = seen
            .iter()
            .map(|x| 2.0 * x.s.w.abs().clamp(0.0, 1.0).acos().to_degrees())
            .fold(0.0f64, f64::max);
        let yuv = if r.ten_bit {
            YuvLayout::I010
        } else {
            YuvLayout::I420
        };
        let judge = |turn: TurnAt<'_>| {
            let m = judge_pair_turned(
                gpu,
                &project,
                lens_reader_from(clip9, start, rate),
                &out,
                &rig,
                &off,
                yuv,
                Some(turn),
            );
            assert_eq!(
                m.len() as u64,
                r.frames,
                "clip 9 at Lock, {what}: frames judged"
            );
            let median_of =
                |pick: fn(&(f64, f64)) -> f64| median(&m.iter().map(pick).collect::<Vec<_>>());
            (worst(&m), (median_of(|x| x.0), median_of(|x| x.1)))
        };
        let at = |t: Time| stab.at_clip(t.to_secs_f64());
        let (w, mid) = judge(&at);
        say(&format!(
            "clip 9 at Lock, {what} on {adapter}: {} frames from {:.3} s at {}x{} through {} in \
             {took:.1} s, decoded on {}{}, S up to {turned_deg:.1}° from I; against StillRenderer \
             at the same S: worst luma PSNR {:.2} dB and SSIM {:.5}, median {:.2} dB and {:.5}",
            r.frames,
            start.to_secs_f64(),
            r.size.0,
            r.size.1,
            r.encoder,
            r.decode.path,
            r.decode
                .fallback
                .as_ref()
                .map_or(String::new(), |f| format!(" (fell back: {})", f.reason)),
            w.0,
            w.1,
            mid.0,
            mid.1,
        ));
        match within(w, cell.floor) {
            Ok(()) => say(&format!(
                "clip 9 at Lock, {what} on {adapter}: {:.2} dB and {:.5} above its floor {:?}",
                w.0 - cell.floor.0,
                w.1 - cell.floor.1,
                cell.floor
            )),
            Err(why) => {
                let line = format!(
                    "clip 9 at Lock, {what} on {adapter}: {why}, under {:?}",
                    cell.floor
                );
                say(&line);
                failed.push(line);
            }
        }
        // The same span at Off, judged unturned: what the footage and the
        // encoder alone give, beside Lock's, gating nothing.
        let mut unturned = project.clone();
        unturned
            .apply(&[Edit::SetStabilize {
                media: media.id,
                stabilize: Stabilize::default(),
            }])
            .unwrap();
        let off_out = scratch.0.join("clip9-off.mp4");
        let r_off = run(ExportJob {
            decoder,
            decode_checks: checks.clone(),
            overwrite: true,
            ..ExportJob::new(unturned.clone(), &off_out, gpu.clone())
        })
        .unwrap_or_else(|e| panic!("clip 9 at Off, {what}: {e}"));
        assert_eq!(r_off.stabilize, None, "clip 9 at Off, {what}: turned");
        let m_off = judge_pair(
            gpu,
            &unturned,
            lens_reader_from(clip9, start, rate),
            &off_out,
            &rig,
            &off,
            yuv,
        );
        std::fs::remove_file(&off_out).ok();
        let w_off = worst(&m_off);
        say(&format!(
            "clip 9 at Off, {what} on {adapter} (the reference, not gated): worst luma PSNR \
             {:.2} dB and SSIM {:.5}, median {:.2} dB; Lock's worst {:+.2} dB from it",
            w_off.0,
            w_off.1,
            median(&m_off.iter().map(|x| x.0).collect::<Vec<_>>()),
            w.0 - w_off.0,
        ));
        if k == 0 {
            let frame_s = rate.frame_duration().to_secs_f64();
            let next = |t: Time| stab.at_clip(t.to_secs_f64() + frame_s);
            let (c, mid) = judge(&next);
            let why = must_fail(
                &format!("clip 9 at Lock, {what}, against S of the next frame, keeps its floor"),
                within(c, cell.floor),
            );
            say(&format!(
                "clip 9 at Lock, {what} on {adapter}, control S of the next frame: missed \
                 ({why}): worst {:.2} dB and {:.5}, median {:.2} dB and {:.5}, against its floor \
                 {:?}",
                c.0, c.1, mid.0, mid.1, cell.floor
            ));
        }
        std::fs::remove_file(&out).ok();
    }
    failed
}

/// Odin (M4.10's pass): a Lock export of clip 9 against `StillRenderer`
/// at the same `S`, at M2's VA-API floors (47.7 / 50.1 dB); control: `S`
/// of the next frame fails.
///
/// Clip 9's [`STAB_SPAN`] (4 s of its fastest turns) made a project
/// through the camera path, at Lock, exported flat 3840×2160 on a side
/// seam and 360 at 3840×1920 through h264_vaapi and hevc_vaapi, decoded
/// where doctor's checks pick, each against the pair reference turned by
/// `S` at lens 0's shown frame ([`stabilized_vs_preview`]): H.264 at
/// [`H264_VAAPI_FLOOR`], HEVC at [`HEVC_VAAPI_FLOOR`]. The flat H.264
/// export against references turned by the next frame's `S` must miss
/// its floor. Each cell's span is also exported at Off and judged
/// unturned, its worst printed beside Lock's and gating nothing, so that
/// a miss reads as the stabilisation's or as the footage's and the
/// encoder's. Each line is noted for hw-test's report (`say`). It skips
/// where VA-API encoding is off (`require_vaapi_encoding`) or take 9
/// isn't among the samples.
#[test]
#[ignore = "tier2: M4.8: needs a GPU (RADV) with VA-API encode and the X5 samples"]
fn stabilized_export_matches_preview() {
    let gpu = hardware_gpu();
    require_vaapi_encoding(&gpu);
    let clip9 = samples::role("handheld_flips");
    let checks: Arc<[Check]> = doctor::decode_checks(&node_of(&gpu)).into();
    let cell = |codec, encoder, output, look, floor| StabCell {
        codec,
        encoder,
        choice: EncoderChoice::Vaapi,
        output,
        look,
        floor,
    };
    let flat = "flat 3840x2160 on a side seam";
    let sphere = "360 3840x1920";
    let cells = [
        cell(Codec::H264, "h264_vaapi", UHD, flat, H264_VAAPI_FLOOR),
        cell(Codec::H264, "h264_vaapi", SPHERE, sphere, H264_VAAPI_FLOOR),
        cell(Codec::Hevc, "hevc_vaapi", UHD, flat, HEVC_VAAPI_FLOOR),
        cell(Codec::Hevc, "hevc_vaapi", SPHERE, sphere, HEVC_VAAPI_FLOOR),
    ];
    let failed =
        stabilized_vs_preview(&gpu, &clip9, &cells, Decoder::Auto, Some(checks), STAB_SPAN);
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The stabilised bench's rows, after [`FIVE_K_ROW`] and [`EIGHT_K_ROW`]:
/// the same exports at Off and at Lock, named apart from the unturned
/// bench's rows, whose names that test records.
const FIVE_K_OFF_ROW: &str = "export 4k30 from insv 5k7 h264_vaapi high, stabilize off";
const FIVE_K_LOCK_ROW: &str = "export 4k30 from insv 5k7 h264_vaapi high, stabilize lock";
const EIGHT_K_OFF_ROW: &str = "export 4k30 from insv 8k30 h264_vaapi high, stabilize off";
const EIGHT_K_LOCK_ROW: &str = "export 4k30 from insv 8k30 h264_vaapi high, stabilize lock";

/// The most a Lock export's rate may fall short of Off's (M4 design 6.2:
/// within 2 %).
const LOCK_SLOWER_MAX: f64 = 0.02;

/// Whether a Lock row at `lock` fps keeps the bench's gates beside its
/// Off row at `off`: 30 fps or more, and within [`LOCK_SLOWER_MAX`] of
/// Off.
fn lock_beside_off(lock: f64, off: f64) -> Result<(), String> {
    let mut why = Vec::new();
    if lock < 30.0 {
        why.push(format!("{lock:.2} fps, under real time (30 fps)"));
    }
    if lock < (1.0 - LOCK_SLOWER_MAX) * off {
        why.push(format!(
            "{lock:.2} fps, {:.2} % under Off's {off:.2}, more than {:.0} %",
            100.0 * (1.0 - lock / off),
            100.0 * LOCK_SLOWER_MAX
        ));
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("; "))
    }
}

/// Whether every measured run of `row` turned its views by `S`.
fn every_run_turned(row: &InsvRow) -> Result<(), String> {
    if !row.turned.is_empty() && row.turned.iter().all(|t| *t) {
        Ok(())
    } else {
        Err(format!(
            "{}: runs turned by S {:?}, not every one",
            row.name, row.turned
        ))
    }
}

/// Odin (M4.10's pass): `bench_export_4k30_from_insv`'s fixture project at
/// Lock beside Off: at least 30 fps and within 2 % of Off.
///
/// `bench_export_4k30_from_insv`'s two projects (the 5.7K30 twin of the
/// perf pair, whose trailer has synth's X5-like IMU, and all of clip 8),
/// each at Off and then at Lock, measured as that test measures them
/// ([`measure_insv`]: a warm-up and `SPHERECUT_BENCH_RUNS` runs, each in
/// a child process of its own, H.264 at High through VA-API, decoded
/// where doctor's checks pick). Each Lock row must turn its views by `S`
/// in every run (its export's report), decode where the chooser picks,
/// and keep [`lock_beside_off`] against its Off row: the median run's
/// fps at 30 or more and within 2 % of Off's. Both rates and the ratio
/// are recorded (`... lock/off`). Controls (D32): the Off row passes as
/// turned, and a Lock rate 3 % under Off's keeps the gate; each must
/// fail. A missing clip 8 leaves its rows not measured and the test
/// skipped once the 5.7K30 rows are judged.
#[test]
#[ignore = "tier2: M4.8: benchmark, needs a GPU with VA-API encode, Vulkan Video, the X5 samples and hw-test's perf clips"]
fn bench_export_4k30_from_insv_locked() {
    let gpu = hardware_gpu();
    require_vaapi_encoding(&gpu);
    let five_k = tier2::require_perf_clip(&format!("{}.insv", synth::PERF_PAIR_2880_2997));
    let clip8 = tier2::samples_dir()
        .ok_or_else(|| "no samples folder".to_owned())
        .and_then(|d| samples::master_in(&d, samples::entry("tripod_seam")));
    bench::note(format!(
        "export from insv at Lock beside Off on {}",
        gpu.caps.info.name
    ));
    let checks: Arc<[Check]> = doctor::decode_checks(&node_of(&gpu)).into();
    let mut failed = Vec::new();
    for (names, master, eight_k) in [
        ((FIVE_K_OFF_ROW, FIVE_K_LOCK_ROW), Ok(five_k), false),
        ((EIGHT_K_OFF_ROW, EIGHT_K_LOCK_ROW), clip8.clone(), true),
    ] {
        let master = match master {
            Ok(m) => m,
            Err(why) => {
                bench::not_measured(names.0, &why);
                bench::not_measured(names.1, &why);
                continue;
            }
        };
        let off = camera_project(&master, UHD, Codec::H264, EncoderChoice::Vaapi, None);
        let mut lock = off.clone();
        let media = lock.the_clip().media;
        lock.apply(&[Edit::SetStabilize {
            media,
            stabilize: Stabilize {
                mode: StabilizeMode::Lock,
                ..Stabilize::default()
            },
        }])
        .unwrap();
        let stab = motion::stabilizer(lock.media_by_id(media).unwrap());
        match &stab {
            Ok(Some(s)) if s.frames_outside() == 0 => {}
            Ok(Some(s)) => failed.push(format!(
                "{}: {} frames off the IMU's span",
                names.1,
                s.frames_outside()
            )),
            Ok(None) => failed.push(format!("{}: Lock gave no stabiliser", names.1)),
            Err(e) => failed.push(format!("{}: {}: no motion: {e}", names.1, master.display())),
        }
        let mut rows = Vec::new();
        for (name, project) in [(names.0, &off), (names.1, &lock)] {
            match measure_insv(
                &gpu,
                project,
                Decoder::Auto,
                EncoderChoice::Vaapi,
                Some(checks.clone()),
                name,
                bench::runs(),
                eight_k,
            ) {
                Ok(row) => rows.push(row),
                Err(why) => failed.push(why),
            }
        }
        let [off_row, lock_row] = &rows[..] else {
            continue;
        };
        let want = chosen_path(&checks, lens_format(&master));
        for row in [off_row, lock_row] {
            if let Err(why) = decoded_on(&row.decode, want) {
                failed.push(format!(
                    "{}: {why}, where doctor's checks pick {want}",
                    row.name
                ));
            }
        }
        let (fps_off, fps_lock) = (off_row.median_fps(), lock_row.median_fps());
        let ratio = fps_lock / fps_off;
        bench::record(&format!("{}: lock/off", names.1), ratio, "ratio");
        say(&format!(
            "{}: Off {fps_off:.2} fps (runs {:.2?}), Lock {fps_lock:.2} fps (runs {:.2?}), Lock/Off \
             {ratio:.4}; turned by S: Off {:?}, Lock {:?}",
            master.display(),
            off_row.fps,
            lock_row.fps,
            off_row.turned,
            lock_row.turned,
        ));
        if let Err(why) = every_run_turned(lock_row) {
            failed.push(why);
        }
        if let Err(why) = lock_beside_off(fps_lock, fps_off) {
            failed.push(format!("{}: {why}", names.1));
        }
        let why = must_fail(
            &format!("{} passes as turned by S", names.0),
            every_run_turned(off_row),
        );
        say(&format!("control, {}: {why}", names.0));
        let slower = (1.0 - 1.5 * LOCK_SLOWER_MAX) * fps_off;
        let why = must_fail(
            &format!("{}: a Lock rate 3 % under Off's keeps the gate", names.1),
            lock_beside_off(slower, fps_off),
        );
        say(&format!("control, {} at {slower:.2} fps: {why}", names.1));
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    if let Err(why) = clip8 {
        tier2::skip(format!(
            "{EIGHT_K_OFF_ROW} and {EIGHT_K_LOCK_ROW} not measured ({why}); the 5.7K30 rows \
             recorded and judged"
        ));
    }
}
