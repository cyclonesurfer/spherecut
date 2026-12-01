//! Repeated exports in one process: what each job leaves behind. The
//! window, an agent's session and a script's process run export after
//! export, each on a device of its own beside the window's (D56), so a
//! thread, a device or an encoder that outlived its job would pile up
//! with every export. Each reading is the process's own: its threads
//! (`/proc/self/task`), among them the decoders' frame threads FFmpeg
//! runs and lavapipe's for each device; the devices wgpu-core holds for
//! their users on the instance the exports' devices come from; and its
//! open files (`/proc/self/fd`), among them each decoder's source and
//! each encoder's output while its writer lives. The suite is a binary
//! of its own, one test, since a test beside it would start and end
//! threads of its own while it reads.
//!
//! It prints each test's time against its budget (4.1 rule 5).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

use common::{Scratch, gpu, grid, project, run, secs};
use spherecut_core::project::{Aspect, Codec, Edit, Output, Project, Range};
use spherecut_core::time::Time;
use spherecut_export::{Decoder, ExportFault, ExportJob};
use spherecut_render::Gpu;
use spherecut_synth::insv::InsvSpec;
use spherecut_synth::media as synth;
use spherecut_synth::project::stitch_fixture_of;
use spherecut_testkit::control::must_fail;

/// The suite's budget in seconds: a share of 19.6's "export parity and
/// controls ≤ 15 s (M3.11)" asked for by the M3.11 fix round that wrote
/// the suite (2026-12-01), when the 15 s was already shared out among
/// the slice's units, so it is over that row until the row is weighed
/// again. Measured at 2.4 to 2.9 s alone on the 4-core box. It is printed
/// against, never met by cutting a check, a control or an export.
const BUDGET_S: f64 = 3.0;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A Tier 1 test's clock, which prints as the test ends how long it took
/// and how long the suite has run, against the suite's budget.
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
        let suite = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// What the process holds at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Held {
    /// Its threads, `/proc/self/task`'s entries.
    threads: usize,
    /// The devices wgpu-core holds for their users on `gpu`'s instance:
    /// each from its creation until its last handle drops.
    devices: usize,
    /// Its open file descriptors, `/proc/self/fd`'s entries.
    files: usize,
}

fn held(gpu: &Gpu) -> Held {
    let count = |dir| std::fs::read_dir(dir).unwrap().count();
    let report = gpu
        .instance
        .generate_report()
        .expect("wgpu-core's report of the instance");
    Held {
        threads: count("/proc/self/task"),
        devices: report.hub.devices.num_kept_from_user,
        files: count("/proc/self/fd"),
    }
}

/// Whether `after` holds no more than `before`, or what it holds more of.
fn nothing_left(before: Held, after: Held) -> Result<(), String> {
    let more: Vec<String> = [
        ("threads", before.threads, after.threads),
        ("devices", before.devices, after.devices),
        ("open files", before.files, after.files),
    ]
    .into_iter()
    .filter(|(_, b, a)| a > b)
    .map(|(what, b, a)| format!("{} more {what} ({b} then {a})", a - b))
    .collect();
    if more.is_empty() {
        Ok(())
    } else {
        Err(more.join(", "))
    }
}

/// `project` exported into `scratch` as `name` with `fault`, at the
/// draft's size, decoded in software, on a device of its own beside
/// `gpu()`, as the window's exports are made (D56), its job and handle
/// gone when this returns.
fn export(project: &Project, scratch: &Scratch, name: &str, fault: ExportFault) {
    let device = gpu().beside("exporting").unwrap();
    let mut job = ExportJob::new(project.clone(), scratch.0.join(name), device);
    job.decoder = Decoder::Software;
    job.draft = true;
    job.fault = fault;
    let r = run(job).unwrap();
    assert_eq!(r.frames, 3, "{name}");
}

/// Exports one after another in one process each end their threads,
/// their device and their encoders with their job: an equirect clip's
/// export and a camera's pair's, stitched (synth's small camera file, 3
/// frames, made a stitched project as 11.5's fixture is), each 3 frames
/// flat at the draft's size in libx264 on a device of its own beside the
/// test's, as the window's are. After one of each, which starts what a
/// process keeps once it has exported (lavapipe's and FFmpeg's own), the
/// process holds no more threads, devices or open files after each of
/// two more of each than it did before them.
///
/// Both exports decode in software (`Decoder::Software`) and encode in
/// libx264 wherever the test runs, so the devices only a hardware export
/// opens are not read here: the VA-API device the pipeline opens for a
/// VA-API encoder, and the Vulkan Video or VA-API download decoders K1's
/// rule picks under `Decoder::Auto` (M3 plan amendment 4). A leak of one
/// of those passes this test; reading them takes a Tier 2h twin on
/// hardware, which no slice has built (the M3.11 fix round's open
/// question, 2026-12-01).
///
/// Control: the same exports with the job and its decoders held past
/// their end (`ExportFault::leak`: its device and the thread lavapipe
/// runs for it, the decoders' frame threads and their open sources),
/// given to the same check, each leave more of all three behind.
#[test]
fn repeated_exports_leave_nothing_behind() {
    let _t = timed("repeated_exports_leave_nothing_behind");
    let scratch = Scratch::new("teardown");
    let flat = Output::Flat {
        aspect: Aspect::Square,
        short_side: 1080,
    };
    let clip = project(
        &grid("export-grid-h264-8", synth::Codec::H264, 8),
        Range {
            start: Time::ZERO,
            end: secs(1, 10),
        },
        flat,
        Codec::H264,
        0.0,
    );
    let small = InsvSpec {
        frames: 3,
        ..InsvSpec::small()
    };
    let fixture = stitch_fixture_of(small, &scratch.0.join("fixture")).unwrap();
    let mut pair = fixture.fixed.clone();
    let sequence = pair.the_sequence().id;
    pair.apply(&[Edit::SetOutput {
        sequence,
        output: flat,
    }])
    .unwrap();
    let exports = [("clip", &clip), ("pair", &pair)];

    let began = Instant::now();
    for (name, p) in exports {
        export(
            p,
            &scratch,
            &format!("{name}-first.mp4"),
            ExportFault::default(),
        );
    }
    let before = held(gpu());
    eprintln!(
        "after the first of each, {:.3} s: {before:?}",
        began.elapsed().as_secs_f64()
    );
    for round in 0..2 {
        for (name, p) in exports {
            export(
                p,
                &scratch,
                &format!("{name}-{round}.mp4"),
                ExportFault::default(),
            );
            let after = held(gpu());
            eprintln!("after {name} {round}: {after:?}");
            nothing_left(before, after).unwrap();
        }
    }

    let leaking = ExportFault {
        leak: true,
        ..ExportFault::default()
    };
    for (name, p) in exports {
        let was = held(gpu());
        export(p, &scratch, &format!("{name}-leak.mp4"), leaking.clone());
        let left = must_fail(
            &format!("{name}'s job held past its end"),
            nothing_left(was, held(gpu())),
        );
        eprintln!("{name}'s job held past its end: {left}");
        for what in ["threads", "devices", "open files"] {
            assert!(left.contains(&format!("more {what}")), "{name}: {left}");
        }
    }
}
