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
//!   stream on Vulkan Video download, recorded and gating nothing, or
//!   noted as not measured with the path it found; its path is asserted
//!   after the gate's. Each row notes the machine's memory as each run
//!   began and its change over the run (F094).
//! - `bench_export_vaapi_levels`: section 8.3's table, each of Mesa's
//!   quality levels in H.264 and HEVC (and AV1 where it works) at 4K
//!   from the 5.7K clip: its speed, its worst luma PSNR against the
//!   reference and its bitrate.
//!
//! Run with `cargo xtask hw-test`; plain `cargo test` lists them as
//! ignored.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{
    Scratch, frames, grid, luma, measure, media_path, open, project, references_on, run, secs,
    with_encoder, worst,
};
use serde_json::{Value, json};
use spherecut_agent::Roots;
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::tools::Spherecut;
use spherecut_core::cancel::StopToken;
use spherecut_core::project::{Aspect, Codec, EncoderChoice, Orientation, Output, Project, Range};
use spherecut_core::time::Time;
use spherecut_export::encoder::quality_level::{
    BALANCED, HIGH_QUALITY, PRE_ENCODE, QUALITY, VALID, VBAQ,
};
use spherecut_export::{DecodeReport, Decoder, ExportJob, FramePlan, Report, StageTimes};
use spherecut_media::backend::{NextFrame, SeekMode, SeekOutcome, VideoFrame};
use spherecut_media::doctor::{self, CheckResult, Options};
use spherecut_media::hw::{self, GpuIds};
use spherecut_media::mp4;
use spherecut_media::spherical;
use spherecut_render::compare::{Plane, psnr_plane};
use spherecut_render::{AdapterChoice, Gpu, RenderError, YuvLayout};
use spherecut_sphere::orient::Ypr;
use spherecut_synth::media::{self as synth, PERF_5K7_8BIT, PERF_8K_8BIT};
use spherecut_testkit::memory::{self, MemoryRecord};
use spherecut_testkit::{bench, tier2};

/// PLAN's least: the software encoders' floor here (theirs are Tier 1's),
/// and a VA-API format's until odin measures it.
const PLAN_FLOORS: (f64, f64) = (40.0, 0.98);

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
        eprintln!("square AV1 through libsvtav1: worst luma PSNR {psnr:.2} dB, SSIM {ssim:.5}");
        std::fs::remove_file(&out).ok();
        ran.push("AV1 square, through libsvtav1".into());
    }
    eprintln!("ran {ran:?}");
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
    // FFmpeg's own demuxer read the file before it was put in place. The
    // perf clip has no audio, so there is no ffmpeg_ambix.
    let names: Vec<&str> = r.checks.iter().map(|c| c.name).collect();
    for name in ["ffmpeg_sphere", "ffmpeg_log"] {
        assert!(names.contains(&name), "no {name} among {names:?}");
    }
    let fps = r.frames as f64 / r.elapsed.as_secs_f64();
    let mbps = r.bytes as f64 * 8.0 / r.duration.to_secs_f64() / 1e6;
    eprintln!(
        "360 at 7680x3840 through {encoder}: {fps:.1} fps, {mbps:.1} Mb/s, decoded on {}, {:?}",
        r.decode.path, r.stages
    );
    // The report's rows, which the line above never reaches.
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

/// `project` exported on `gpu` through VA-API alone, its source decoded
/// as `decoder` says, once to warm up and [`bench::runs`] times: frames a
/// second over the whole export, and each stage's time a frame, recorded
/// as `name`'s, noted with the machine's memory as each run began and its
/// change over the run (F094, [`memory_note`]), and the median fps. A run
/// that fails or falls back to a software encoder, or under
/// [`Decoder::Vulkan`] an export that didn't decode on Vulkan Video with
/// no fallback ([`decoded_on`]), records nothing but
/// [`bench::not_measured`] with why, and hands why back.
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
        if run_n > 0 {
            fps.push(r.frames as f64 / r.elapsed.as_secs_f64());
            stages.push(r.stages);
        }
        last = Some(r);
    }
    std::fs::remove_file(&out).ok();
    let r = last.unwrap();
    if decoder == Decoder::Vulkan
        && let Err(why) = decoded_on(&r.decode, VULKAN_VIDEO)
    {
        bench::not_measured(name, &why);
        return Err(format!("{name}: {why}"));
    }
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
    // stream decoded on Vulkan Video download, recorded after the four
    // and gating nothing; where it didn't decode there, or failed, it is
    // noted as not measured, with the path it found or its error. Its
    // path is asserted after the gate's, so that neither hides the other.
    let vulkan = bench_export(&gpu, F095_ROW, &h264, false, Decoder::Vulkan, &scratch.0);
    assert!(
        fps >= 30.0,
        "a 4K30 export of the 5.7K clip in H.264 at High runs at {fps:.1} fps, under real time"
    );
    if let Err(why) = vulkan {
        panic!("F095's row didn't decode on Vulkan Video with no fallback: {why}");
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

#[test]
#[ignore = "M3.11 unit (c)"]
fn the_insv_bench_measures_a_small_pair() {
    todo!()
}

#[test]
#[ignore = "tier2: M3.11 unit (c): needs a GPU with VA-API encode, Vulkan Video, the X5 samples and hw-test's perf clips"]
fn stitched_export_matches_preview() {
    todo!()
}

#[test]
#[ignore = "tier2: M3.11 unit (c): needs a GPU with VA-API encode, Vulkan Video, the X5 samples and hw-test's perf clips"]
fn bench_export_4k30_from_insv() {
    todo!()
}

#[test]
#[ignore = "tier2: M3.11 unit (c): needs a GPU (RADV) with VA-API"]
fn rung4_on_the_hardware_adapter() {
    todo!()
}
