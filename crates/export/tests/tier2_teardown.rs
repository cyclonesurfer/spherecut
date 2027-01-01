//! Tier 2h: what repeated exports that decode on the GPU leave behind, the
//! twin of `teardown.rs`, whose exports decode in software wherever it
//! runs (M3.11's fix round handed it to M3.17). Each job opens a VA-API
//! or a Vulkan Video device of its own beside its wgpu device; one that
//! outlived its job would hold its threads and its open render node. The
//! file is a binary of its own with one test, since a test beside it
//! would start and end threads of its own while it reads.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{Scratch, grid, nothing_left, process_holds, project, run, secs};
use spherecut_core::project::{Aspect, Codec, Edit, EncoderChoice, Output, Project, Range};
use spherecut_core::time::Time;
use spherecut_export::{Decoder, ExportFault, ExportJob};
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

/// `project` exported on a device beside `gpu`, decoded by `decoder`,
/// its job and handle gone when this returns: the decode path its report
/// names, and why it isn't the one asked for, if it isn't.
fn export(
    gpu: &Gpu,
    project: &Project,
    decoder: Decoder,
    scratch: &Scratch,
    name: &str,
    leak: bool,
) -> (String, Option<String>) {
    let out = scratch.0.join(format!("{name}.mp4"));
    let mut job = ExportJob::new(project.clone(), out, gpu.beside("exporting").unwrap());
    job.decoder = decoder;
    job.draft = true;
    job.fault = ExportFault {
        leak,
        ..ExportFault::default()
    };
    let r = run(job).unwrap_or_else(|e| panic!("{name}: {e}"));
    (
        r.decode.path.to_string(),
        r.decode.fallback.map(|f| f.reason),
    )
}

/// Exports one after another that decode on the GPU each end their
/// threads, their devices and their open files with their job: a clip
/// decoded as `Decoder::Auto` decodes one stream (VA-API), the same clip
/// on Vulkan Video, and a camera's pair as Auto decodes one (Vulkan Video
/// where doctor's checks allow it, else VA-API), each encoded in libx264,
/// since AMD's VA-API encoders are off (D81). After two of each, which
/// start what the drivers keep for the process, three rounds more of
/// each leave no more threads, wgpu devices or open files than before
/// them. A path this machine decodes in software is noted as not read,
/// and with none on the GPU the test skips.
///
/// Control: each again with its job held past its end
/// (`ExportFault::leak`) leaves more behind.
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

    let mut read = Vec::new();
    for (name, p, decoder) in [
        ("a clip on Auto", &clip, Decoder::Auto),
        ("a clip on Vulkan Video", &clip, Decoder::Vulkan),
        ("a pair on Auto", &pair, Decoder::Auto),
    ] {
        let file = name.replace(' ', "-");
        let (path, why) = export(&gpu, p, decoder, &scratch, &file, false);
        export(&gpu, p, decoder, &scratch, &file, false);
        if path == "software" {
            let why = why.unwrap_or_else(|| "no reason given".into());
            say(&format!("hardware teardown, {name}: not read: {why}"));
        } else {
            read.push((name, file, p, decoder, path));
        }
    }
    if read.is_empty() {
        tier2::skip("no export here decodes on the GPU");
    }

    let before = process_holds(&gpu);
    let mut left = Vec::new();
    for round in 0..3 {
        for (name, file, p, decoder, path) in &read {
            let (now, why) = export(&gpu, p, *decoder, &scratch, file, false);
            assert_eq!(&now, path, "{name}, round {round}: {why:?}");
            if let Err(e) = nothing_left(before, process_holds(&gpu)) {
                left.push(format!("after {name}, round {round}: {e}"));
            }
        }
    }
    for (name, _, _, _, path) in &read {
        say(&format!(
            "hardware teardown, {name}: decoded on {path}; {before:?} before, {:?} after",
            process_holds(&gpu)
        ));
    }
    assert!(left.is_empty(), "{}", left.join("\n"));

    for (name, file, p, decoder, _) in &read {
        let was = process_holds(&gpu);
        export(&gpu, p, *decoder, &scratch, file, true);
        let more = must_fail(
            &format!("{name}'s job held past its end"),
            nothing_left(was, process_holds(&gpu)),
        );
        say(&format!(
            "hardware teardown, {name} held past its end: {more}"
        ));
        for what in ["threads", "devices", "open files"] {
            assert!(more.contains(&format!("more {what}")), "{name}: {more}");
        }
    }
}
