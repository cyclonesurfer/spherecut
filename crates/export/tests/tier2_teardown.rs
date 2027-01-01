//! Tier 2h: what repeated exports that decode on the GPU leave behind, the
//! twin of `teardown.rs`, whose exports decode in software wherever it
//! runs (M3.11's fix round handed it to M3.17). Each job opens a VA-API
//! or a Vulkan Video device of its own beside its wgpu device; one that
//! outlived its job would hold its threads and its open render node. The
//! file is a binary of its own with one test, since a test beside it
//! would start and end threads of its own while it reads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{Scratch, grid, left_behind, nothing_left, process_holds, project, run, secs};
use spherecut_core::project::{Aspect, Codec, Edit, EncoderChoice, Output, Project, Range};
use spherecut_core::time::Time;
use spherecut_export::{Decoder, ExportFault, ExportJob};
use spherecut_media::doctor::{self, Check, CheckResult};
use spherecut_media::hw::{self, GpuIds};
use spherecut_render::{AdapterChoice, Gpu, RenderError};
use spherecut_synth::insv::InsvSpec;
use spherecut_synth::media as synth;
use spherecut_synth::project::stitch_fixture_of;
use spherecut_testkit::control::must_fail;
use spherecut_testkit::{bench, tier2};

/// `line` printed, and noted in hw-test's report, which hides a passing
/// test's output.
fn say(line: &str) {
    eprintln!("{line}");
    bench::note(line);
}

/// The render node `gpu` decodes on, as an export finds it.
fn node_of(gpu: &Gpu) -> PathBuf {
    let info = &gpu.caps.info;
    let ids = GpuIds {
        pci_bus_id: info.device_pci_bus_id.clone(),
        vendor: info.vendor,
        device: info.device,
    };
    hw::render_node(Some(&ids), None).path
}

/// The process's open files that are a GPU's: `/proc/self/fd`'s links
/// into `/dev/dri`. A VA-API device holds some; a Vulkan device of
/// FFmpeg's on RADV holds none past its opening (odin, ae6b5b2), so they
/// are noted and not judged.
fn gpu_files() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|e| std::fs::read_link(e.ok()?.path()).ok())
        .filter(|to| to.starts_with("/dev/dri"))
        .count()
}

/// One export the test repeats, and the path it must decode on.
struct Case<'a> {
    name: &'static str,
    project: &'a Project,
    decoder: Decoder,
    path: &'static str,
}

/// What every export here shares.
struct Exports<'a> {
    gpu: &'a Gpu,
    checks: Arc<[Check]>,
    scratch: &'a Scratch,
}

impl Exports<'_> {
    /// `case` exported on a device beside the test's, its job and handle
    /// gone when this returns unless it is to `leak`. It decodes where
    /// the case says, every lens: a fallback of either fails here.
    fn run(&self, case: &Case, leak: bool) {
        let name = case.name;
        let out = self.scratch.0.join("out.mp4");
        let device = self.gpu.beside("exporting").unwrap();
        let mut job = ExportJob::new(case.project.clone(), out, device);
        job.overwrite = true;
        job.decoder = case.decoder;
        job.decode_checks = Some(self.checks.clone());
        job.draft = true;
        job.fault = ExportFault {
            leak,
            ..ExportFault::default()
        };
        let d = run(job).unwrap_or_else(|e| panic!("{name}: {e}")).decode;
        assert!(
            d.path == case.path && d.fallback.is_none(),
            "{name}: decoded on {}, not {}: {:?}",
            d.path,
            case.path,
            d.fallback
        );
    }
}

/// Exports one after another that decode on the GPU each end their
/// threads, their devices and their open files with their job: a clip
/// decoded as `Decoder::Auto` decodes one stream (VA-API), the same clip
/// on Vulkan Video, and a camera's pair as Auto decodes one (Vulkan Video
/// where doctor's checks allow it, else VA-API), each encoded in libx264,
/// since AMD's VA-API encoders are off (D81). After two of each, which
/// start what the drivers keep for the process, three rounds more of
/// each leave no more threads, wgpu devices or open files than before
/// them. A case whose format doctor's checks say its device doesn't
/// decode here is noted as not read, and with none left the test skips;
/// where they say it does, decoding in software fails.
///
/// Controls: each again with its job held past its end
/// (`ExportFault::leak`) leaves more wgpu devices and open files behind,
/// and more files open than the same clip decoded in software and held so,
/// whose only device is wgpu's: the decoder's own are among what the
/// rounds read. How many threads a held decoder keeps, and how many of its
/// files are `/dev/dri`'s, is the driver's affair, and is noted, not
/// judged.
#[test]
#[ignore = "tier2: needs a GPU that decodes with VA-API or Vulkan Video"]
fn repeated_hardware_exports_leave_nothing_behind() {
    tier2::require_hw_run();
    let choice = AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto);
    let gpu = match Gpu::headless(&choice) {
        Ok(gpu) if gpu.caps.is_cpu => tier2::skip(format!("{choice} is a CPU adapter")),
        Ok(gpu) => gpu,
        Err(e @ (RenderError::NoAdapter { .. } | RenderError::AdapterNotFound { .. })) => {
            tier2::skip(format!("no GPU ({choice}): {e}"))
        }
        Err(e) => panic!("{choice} won't open a device: {e}"),
    };
    let checks: Arc<[Check]> = doctor::decode_checks(&node_of(&gpu)).into();
    let scratch = Scratch::new("hw-teardown");
    let flat = Output::Flat {
        aspect: Aspect::Square,
        short_side: 1080,
    };
    let trim = Range {
        start: Time::ZERO,
        end: secs(1, 10),
    };
    let clip_file = grid("export-grid-h264-8", synth::Codec::H264, 8);
    let mut clip = project(&clip_file, trim, flat, Codec::H264, 0.0);
    common::with_encoder(&mut clip, EncoderChoice::Software);
    let insv = InsvSpec {
        frames: 3,
        ..InsvSpec::small()
    };
    let mut pair = stitch_fixture_of(insv, &scratch.0.join("fixture"))
        .unwrap()
        .fixed
        .clone();
    let sequence = pair.the_sequence().id;
    pair.apply(&[Edit::SetOutput {
        sequence,
        output: flat,
    }])
    .unwrap();
    common::with_encoder(&mut pair, EncoderChoice::Software);

    // The first of `paths` that doctor's checks say decodes `format`
    // here, or what they say of each.
    let on = |format: &str, paths: &[&'static str]| -> Result<&'static str, String> {
        let mut why = Vec::new();
        for path in paths {
            match checks
                .iter()
                .find(|c| c.format == format && c.path == *path)
            {
                Some(c) if c.result == CheckResult::Works => return Ok(path),
                Some(c) => why.push(format!("{path}: {}", c.reason.as_deref().unwrap_or("-"))),
                None => panic!("doctor has no check of {format} on {path}"),
            }
        }
        Err(format!("{format} decodes on none of: {}", why.join("; ")))
    };
    let mut cases = Vec::new();
    for (name, project, decoder, path) in [
        (
            "a clip on Auto",
            &clip,
            Decoder::Auto,
            on("H.264 High", &["vaapi"]),
        ),
        (
            "a clip on Vulkan Video",
            &clip,
            Decoder::Vulkan,
            on("H.264 High", &["vulkan"]),
        ),
        (
            "a pair on Auto",
            &pair,
            Decoder::Auto,
            on("HEVC Main", &["vulkan", "vaapi"]),
        ),
    ] {
        match path {
            Ok(path) => cases.push(Case {
                name,
                project,
                decoder,
                path,
            }),
            Err(why) => say(&format!("hardware teardown, {name}: not read: {why}")),
        }
    }
    if cases.is_empty() {
        tier2::skip("no export here decodes on the GPU");
    }
    let exports = Exports {
        gpu: &gpu,
        checks: checks.clone(),
        scratch: &scratch,
    };

    for case in cases.iter().chain(&cases) {
        exports.run(case, false);
    }
    let before = process_holds(&gpu);
    let mut left = Vec::new();
    for round in 0..3 {
        for case in &cases {
            exports.run(case, false);
            if let Err(e) = left_behind(&gpu, before) {
                left.push(format!("after {}, round {round}: {e}", case.name));
            }
        }
    }
    let after = process_holds(&gpu);
    for case in &cases {
        say(&format!(
            "hardware teardown, {}: decoded on {}; {before:?} before, {after:?} after",
            case.name, case.path
        ));
    }
    assert!(left.is_empty(), "{}", left.join("\n"));

    let held = |case: &Case| {
        let (was, was_gpu) = (process_holds(&gpu), gpu_files());
        exports.run(case, true);
        let more = must_fail(
            &format!("{}'s job held past its end", case.name),
            nothing_left(was, process_holds(&gpu)),
        );
        let gpu_more = gpu_files().saturating_sub(was_gpu);
        say(&format!(
            "hardware teardown, {} held past its end: {more}; {gpu_more} more of the GPU's files",
            case.name
        ));
        for what in ["devices", "open files"] {
            assert!(
                more.contains(&format!("more {what}")),
                "{}: {more}",
                case.name
            );
        }
        process_holds(&gpu).files.saturating_sub(was.files)
    };
    let softwares = held(&Case {
        name: "a clip in software",
        project: &clip,
        decoder: Decoder::Software,
        path: "software",
    });
    for case in &cases {
        let n = held(case);
        assert!(
            n > softwares,
            "{}: a held {} decoder keeps no file open of its own ({n} more, and {softwares} \
             decoding in software): the rounds wouldn't see one left behind",
            case.name,
            case.path
        );
    }
}
