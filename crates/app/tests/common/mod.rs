//! What the kittest suite shares: lavapipe with the viewer's resources
//! installed, a grid clip, an app on them, and a harness that draws it.

#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::wgpu::WgpuTestRenderer;
use spherecut_app::fine_tune::{SEAM_DRAG_STEP, SeamDragKind};
use spherecut_app::settings::{DecoderSetting, Proxies};
use spherecut_app::smoke::{SmokeArgs, SmokeDriver};
use spherecut_app::viewer::{DrawKey, ViewerResources};
use spherecut_app::{AppParts, DoctorRun, Settings, SpherecutApp};
use spherecut_camera::insta360::known;
use spherecut_core::project::{AnyValue, Edit, Orient, Orientation, Project, file};
use spherecut_core::video::VideoPlanes;
use spherecut_core::{FrameRate, Rational};
use spherecut_core::{StopToken, SystemClock, Time};
use spherecut_export::{Decoder, Export, ExportJob, Report};
use spherecut_media::backend::{
    FfmpegBackend, MediaBackend, NextFrame, SeekMode, SeekOutcome, VideoRequest,
};
use spherecut_media::doctor::{self, DoctorReport, Issue, Severity};
use spherecut_media::probe::probe;
use spherecut_playback::LockStatus;
use spherecut_playback::{CacheBudget, PlayerConfig, VaapiDrain, vaapi_drain_from_env};
use spherecut_render::compare::{Plane, psnr_plane, ssim_plane};
use spherecut_render::{AdapterChoice, Gpu};
use spherecut_sphere::rig::Tune;
use spherecut_synth::insv::{
    Field, InsvFault, InsvFiles, InsvSpec, Records, append_trailer, write_insv,
};
use spherecut_synth::insv::{LrvSpec, Quality};
use spherecut_synth::lens::compose;
use spherecut_synth::lens::{RigTruth, x5_like, x5_like_v6};
use spherecut_synth::media::{self, Codec, Spec};
use spherecut_synth::project::{StitchFixture, near_spec, stitch_fixture_with, truth_tune};

/// lavapipe.
pub fn gpu() -> Gpu {
    Gpu::headless(&AdapterChoice::Cpu).expect("lavapipe")
}

/// A fresh render state on `gpu`'s device (a harness takes one never
/// used before) with the viewer's resources installed, as eframe's
/// creation callback leaves it.
pub fn render_state(gpu: &Gpu) -> egui_wgpu::RenderState {
    let setup = egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting {
        instance: gpu.instance.clone(),
        adapter: gpu.adapter.clone(),
        device: gpu.device.clone(),
        queue: gpu.queue.clone(),
    });
    let rs =
        egui_kittest::wgpu::create_render_state(setup, egui_wgpu::RendererOptions::PREDICTABLE);
    spherecut_app::install(&rs, gpu);
    rs
}

/// A directory of this test binary's, kept for the run.
pub fn tmp() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("app-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

/// A lossless 1024x512 grid equirect of 12 frames at 30 fps, with
/// spherical metadata: its F marker (red, at −Z) is where the view looks
/// at first.
pub fn grid_clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        media::write(
            &Spec {
                name: "grid-gui".into(),
                width: 1024,
                height: 512,
                frames: 12,
                codec: Codec::H264Lossless,
                spherical: true,
                ..Spec::default()
            },
            tmp(),
        )
        .unwrap()
    })
}

/// [`insv_small`]'s files as synth wrote them, its trailer's layout
/// among them, written once a binary into a folder of their own, the
/// time the write took printed.
fn insv_files() -> &'static InsvFiles {
    static FILES: OnceLock<InsvFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let began = Instant::now();
        let files = write_insv(&InsvSpec::small(), &tmp().join("insv-small")).unwrap();
        eprintln!(
            "wrote insv_small() in {:.3} s",
            began.elapsed().as_secs_f64()
        );
        files
    })
}

/// Synth's `InsvSpec::small()` file: a camera's master of two 384²
/// lenses and 30 frames, with the repo's own calibration in its trailer
/// under the X5's names, written once a binary as [`grid_clip`] is: M3
/// plan 13.5's synthetic `.insv`.
pub fn insv_small() -> &'static Path {
    &insv_files().master
}

/// [`insv_small`]'s spec at 90 frames, 3 s at 29.97 fps, its records of
/// the same length: for a test whose window steps must fit inside a
/// smoke run's seconds on a busy machine, which the small file's 1 s
/// doesn't leave room for (a pass of the 960×600 window on lavapipe
/// takes about 0.1 s). Written once a binary, into a folder of its own.
pub fn insv_long() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let small = InsvSpec::small();
        let frames = 90;
        let records = Records::x5_like(
            std::slice::from_ref(&x5_like()),
            &small.calib,
            frames,
            small.rate,
        );
        let spec = InsvSpec {
            frames,
            records,
            ..small
        };
        write_insv(&spec, &tmp().join("insv-long")).unwrap().master
    })
}

/// [`insv_small`]'s spec with an LRV beside its master (M3 plan 15, D71):
/// a 384 × 192 track at 29.97, track 1's half on the left and track 0's
/// on the right, coded lossless, its frames the master's at r 1.
fn lrv_spec() -> InsvSpec {
    InsvSpec {
        lrv: Some(LrvSpec {
            side: 192,
            quality: Quality::Lossless,
        }),
        ..InsvSpec::small()
    }
}

/// `spec`'s files written into `folder` under [`tmp`], the time the write
/// took and each file's size printed under `what`.
fn written(what: &str, spec: &InsvSpec, folder: &str) -> InsvFiles {
    let began = Instant::now();
    let files = write_insv(spec, &tmp().join(folder)).unwrap();
    let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
    eprintln!(
        "wrote {what} in {:.3} s: the master {} bytes, the LRV {} bytes",
        began.elapsed().as_secs_f64(),
        size(&files.master),
        files.lrv.as_deref().map_or(0, size)
    );
    files
}

/// A 384² master of 30 frames at 29.97 beside its LRV, 384 × 192 and 30
/// frames at r 1 ([`lrv_spec`]): the proxy's file (M3 plan 15). Written
/// once a binary, into a folder of its own.
pub fn insv_lrv() -> &'static InsvFiles {
    static FILES: OnceLock<InsvFiles> = OnceLock::new();
    FILES.get_or_init(|| written("insv_lrv()", &lrv_spec(), "insv-lrv"))
}

/// [`insv_lrv`]'s at 59.94: a master of 13 frames, its records of the
/// same length, beside its LRV of 7 frames at 29.97, ⌈13 / 2⌉, one master
/// frame longer than its master, as 007's tail is. For the time map's
/// steps and marks (M3 plan 15). Written once a binary, into a folder of
/// its own.
pub fn insv_lrv_5994() -> &'static InsvFiles {
    static FILES: OnceLock<InsvFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let small = InsvSpec::small();
        let (frames, rate) = (13, FrameRate::FPS_59_94);
        let records =
            Records::x5_like(std::slice::from_ref(&x5_like()), &small.calib, frames, rate);
        let spec = InsvSpec {
            rate,
            frames,
            records,
            ..lrv_spec()
        };
        written("insv_lrv_5994()", &spec, "insv-lrv-5994")
    })
}

/// [`insv_lrv`]'s at 89.91: a master of 7 frames, its records of the
/// same length, beside its LRV of 3 frames at 29.97, ⌈7 / 3⌉, verified as
/// made from its master but unfit, since 3 isn't a ratio the proxy plays
/// (1, 2 or 4, `proxy::fit`). For the lookup's unfit row (M3 plan 15).
/// Written once a binary, into a folder of its own.
pub fn insv_lrv_unfit() -> &'static InsvFiles {
    static FILES: OnceLock<InsvFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let small = InsvSpec::small();
        let rate = FrameRate::new(Rational::new(90_000, 1001).unwrap()).unwrap();
        let frames = 7;
        let records =
            Records::x5_like(std::slice::from_ref(&x5_like()), &small.calib, frames, rate);
        let spec = InsvSpec {
            rate,
            frames,
            records,
            ..lrv_spec()
        };
        written("insv_lrv_unfit()", &spec, "insv-lrv-unfit")
    })
}

/// [`insv_lrv`]'s spec with synth's `InsvFault::StssDiffer` in its
/// master: lens 1's keyframes fall on other frames than lens 0's, so
/// that the pair's lock is refused on "stss", beside an LRV of the same
/// records and length, verified as its copy and fit (M3 plan 13.2, 13.5
/// and 15). Written once a binary, into a folder of its own.
pub fn insv_lrv_stss() -> &'static InsvFiles {
    static FILES: OnceLock<InsvFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let spec = InsvSpec {
            fault: Some(InsvFault::StssDiffer),
            ..lrv_spec()
        };
        written("insv_lrv_stss()", &spec, "insv-lrv-stss")
    })
}

/// [`insv_lrv`]'s spec with synth's `InsvFault::LensOneFrameShort` in its
/// master: lens 0 of 30 frames and lens 1 of 29, beside an LRV of 30 at
/// r 1, verified as its copy, one frame longer than the 29 the pair
/// shows (M3 plan 15; M3.15's `read_master` takes the fewer). Written
/// once a binary, into a folder of its own.
pub fn insv_lrv_lens_short() -> &'static InsvFiles {
    static FILES: OnceLock<InsvFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let spec = InsvSpec {
            fault: Some(InsvFault::LensOneFrameShort),
            ..lrv_spec()
        };
        written("insv_lrv_lens_short()", &spec, "insv-lrv-lens-short")
    })
}

/// [`insv_lrv`]'s files with an LRV whose frames can't be decoded (the
/// M3.14 fix round's L2): the spec written into a folder of its own and
/// its LRV's `mdat` payload overwritten in place with 0x7F bytes, its
/// length, its tables and its trailer kept, so that camera's
/// `verify_companion` still verifies it and `proxy::fit` still fits it,
/// while each sample's NAL length, 0x7F7F7F7F, runs past its packet, so
/// that FFmpeg's H.264 decoder refuses the LRV's first packet. Written
/// once a binary.
#[expect(
    clippy::disallowed_methods,
    reason = "a fixture reads the LRV it wrote, off the window's thread, to overwrite its mdat"
)]
pub fn insv_lrv_broken() -> &'static InsvFiles {
    static FILES: OnceLock<InsvFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let files = written("insv_lrv_broken()", &lrv_spec(), "insv-lrv-broken");
        let lrv = files.lrv.clone().unwrap();
        let mut bytes = std::fs::read(&lrv).unwrap();
        let (at, end) = mdat_payload(&bytes);
        let len = bytes.len();
        bytes[at..end].fill(0x7F);
        assert_eq!(bytes.len(), len);
        std::fs::write(&lrv, &bytes).unwrap();
        eprintln!(
            "insv_lrv_broken(): the LRV's mdat payload, bytes {at} to {end} of {len}, overwritten"
        );
        files
    })
}

/// Where the payload of the first top-level `mdat` box of an MP4's
/// `bytes` begins and ends (ISO/IEC 14496-12's box header: a 32-bit size,
/// or 1 and a 64-bit size after the type, or 0 to the file's end).
fn mdat_payload(bytes: &[u8]) -> (usize, usize) {
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let size = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        let (head, size) = match size {
            0 => (8, bytes.len() - at),
            1 => {
                let wide = u64::from_be_bytes(bytes[at + 8..at + 16].try_into().unwrap());
                (16, usize::try_from(wide).unwrap())
            }
            n => (8, n as usize),
        };
        assert!(size >= head, "a box of {size} bytes at {at}");
        if &bytes[at + 4..at + 8] == b"mdat" {
            return (at + head, at + size);
        }
        at += size;
    }
    panic!("no mdat box");
}

/// [`insv_lrv`]'s LRV alone: the spec written again into a folder of its
/// own and its master removed, so that the LRV's name implies a master
/// that isn't there (D80). Written once a binary.
pub fn lone_lrv() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let files = written("lone_lrv()", &lrv_spec(), "insv-lrv-lone");
        std::fs::remove_file(&files.master).unwrap();
        files.lrv.unwrap()
    })
}

/// [`insv_lrv`]'s files with an LRV paired by name only: the spec written
/// into a folder of its own, its LRV cut before its trailer and given
/// `Records::x5_lrv` of the master's records with one exposure entry
/// popped, as cli's `lrv_with` writes one, so that record 4 differs from
/// the master's and camera's `verify_companion` says why (M3 plan 5.4).
/// Written once a binary.
#[expect(
    clippy::disallowed_methods,
    reason = "a fixture reads the LRV it wrote, off the window's thread, to cut its trailer"
)]
pub fn name_only_lrv() -> &'static InsvFiles {
    static FILES: OnceLock<InsvFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let spec = lrv_spec();
        let files = written("name_only_lrv()", &spec, "insv-lrv-name-only");
        let lrv = files.lrv.clone().unwrap();
        let bytes = std::fs::read(&lrv).unwrap();
        // The `inst` box starts 8 bytes before its size E, which the
        // trailer's tail holds at EOF − 40 (cli's `trailer_start`).
        let at = bytes.len() - 40;
        let e = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let start = bytes.len() - e as usize - 8;
        let cut = tmp().join("insv-lrv-name-only-cut");
        std::fs::create_dir_all(&cut).unwrap();
        let mp4 = cut.join("lrv.mp4");
        std::fs::write(&mp4, &bytes[..start]).unwrap();
        let mut records = Records::x5_lrv(&spec.records, spec.frames);
        records.exposure.pop().unwrap();
        append_trailer(&mp4, &lrv, &records, None).unwrap();
        files
    })
}

/// W4's control: a master with no LRV whose lenses are 192² pictures of
/// the master's scene under [`insv_small`]'s records, as an LRV keeps its
/// master's strings, named `VID_20250101_120000_00_003.insv`. Written
/// once a binary, into a folder of its own.
pub fn insv_at_lrv_side() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let small = InsvSpec::small();
        let spec = InsvSpec {
            name: "VID_20250101_120000_00_003.insv".into(),
            rig: compose(&x5_like(), &small.calib, 0, [192; 2]),
            ..small
        };
        written("insv_at_lrv_side()", &spec, "insv-at-lrv-side").master
    })
}

/// [`insv_small`]'s master cut before its trailer: its two lens tracks
/// and its audio, a plain MP4, the very bytes synth's muxer wrote before
/// it appended the trailer. Written once a binary; the files below with
/// a trailer of their own are it with that trailer appended, with no
/// coding.
fn insv_cut() -> &'static Path {
    static CUT: OnceLock<PathBuf> = OnceLock::new();
    CUT.get_or_init(|| {
        let files = insv_files();
        // The `inst` box starts 8 bytes, its header, before the trailer's
        // payload.
        let mp4 = files.layout.payload_start - 8;
        let dir = tmp().join("insv-cut");
        std::fs::create_dir_all(&dir).unwrap();
        let to = dir.join("cut.mp4");
        std::fs::copy(&files.master, &to).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&to)
            .unwrap()
            .set_len(mp4)
            .unwrap();
        to
    })
}

/// [`insv_cut`] with `records` and `fault` appended as its trailer, as
/// `folder`'s file under [`insv_small`]'s name.
fn retrailered(folder: &str, records: &Records, fault: Option<InsvFault>) -> PathBuf {
    let dir = tmp().join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let to = dir.join(&InsvSpec::small().name);
    append_trailer(insv_cut(), &to, records, fault).unwrap();
    to
}

/// [`insv_small`]'s file with synth's `fault` planted, for M3 plan 13.5's
/// notices of a camera's file that isn't stitched, each written once a
/// binary into a folder of its own named by the fault. A trailer's fault
/// (`InsvFault::in_trailer`) is the cut's tracks with the trailer
/// appended again with the fault in it, with no coding; an MP4's is
/// synth's `write_insv` of the spec with the fault set.
pub fn insv_fault(fault: InsvFault) -> PathBuf {
    const FAULTS: usize = 10;
    static FILES: [OnceLock<PathBuf>; FAULTS] = [const { OnceLock::new() }; FAULTS];
    assert_eq!(InsvFault::all().count(), FAULTS, "a file for each fault");
    let at = InsvFault::all()
        .position(|f| f == fault)
        .expect("one of synth's faults");
    FILES[at]
        .get_or_init(|| {
            let folder = format!("insv-fault-{fault:?}");
            if fault.in_trailer() {
                retrailered(&folder, &InsvSpec::small().records, Some(fault))
            } else {
                let spec = InsvSpec {
                    fault: Some(fault),
                    ..InsvSpec::small()
                };
                write_insv(&spec, &tmp().join(folder)).unwrap().master
            }
        })
        .clone()
}

/// A camera file whose source `media::project::camera_source` refuses at
/// the default tune: [`insv_small`]'s with both blocks' focal lengths
/// times 1.07, so that each lens's θ_frame falls under the 95° the
/// default 5° feather needs, as agent's tests make M3.9's (M3 plan
/// amendment 9's "who builds a source"). Its tracks are the cut's, its
/// trailer `Records::x5_like` of that calibration, written once a binary.
pub fn insv_refused() -> PathBuf {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let spec = InsvSpec::small();
        let mut long = x5_like();
        for block in &mut long.blocks {
            block.fx *= 1.07;
            block.fy *= 1.07;
        }
        let records = Records::x5_like(
            std::slice::from_ref(&long),
            &spec.calib,
            spec.frames,
            spec.rate,
        );
        retrailered("insv-refused", &records, None)
    })
    .clone()
}

/// [`insv_small`]'s file with synth's two X5-like calibrations in its
/// trailer, V3's and V6's (`x5_like` and `x5_like_v6`), so that its
/// field 136 names V6 in use and its source's geometry reads V6 under
/// the table's reading of it, which the Stitch pane's V6 reading switch
/// shows (M3 plan 13.3). The cut's tracks with `Records::x5_like` of
/// both appended as its trailer, with no coding: the tracks' pictures
/// are V3's, which no test of this file reads. Written once a binary.
pub fn insv_v6() -> PathBuf {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let spec = InsvSpec::small();
        let records = Records::x5_like(
            &[x5_like(), x5_like_v6()],
            &spec.calib,
            spec.frames,
            spec.rate,
        );
        retrailered("insv-v6", &records, None)
    })
    .clone()
}

/// [`insv_small`]'s file under the field 2 of the built-in table's
/// refusing row of no camera (camera's `known::REFUSED_FIELD_2`), so that
/// its probe report's `camera_file.table_refusal` holds the table's
/// words (M3 plan 5.3; amendment 11's "a camera the table refuses").
/// The cut's tracks with `InsvSpec::small()`'s records, field 2
/// replaced, appended as its trailer: the bytes `write_insv` writes of
/// that spec, with no coding. Written once a binary.
pub fn insv_unstitchable() -> PathBuf {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let mut records = InsvSpec::small().records;
        let named = records
            .metadata
            .iter_mut()
            .find(|f| f.number == 2)
            .expect("field 2, the model");
        *named = Field::string(2, known::REFUSED_FIELD_2);
        retrailered("insv-unstitchable", &records, None)
    })
    .clone()
}

/// Step until the app shows the open file's pair stitched
/// (`AppState::stitched`, M3 plan 13.2), or fail with the notices' texts
/// and the snapshot's lock.
pub fn until_stitched(h: &mut Harness<'_, SpherecutApp>) {
    let limit = Duration::from_secs(20);
    let start = Instant::now();
    loop {
        h.step();
        let s = &h.state().state;
        if s.stitched() {
            return;
        }
        if start.elapsed() >= limit {
            let notices: Vec<String> = s.notices.all().iter().map(|n| n.copy_text()).collect();
            panic!(
                "not stitched within {limit:?}: notices {notices:#?}; lock {:?}",
                s.snapshot.lock
            );
        }
        pace(Duration::from_millis(5));
    }
}

/// A doctor report with `issues` and nothing else.
pub fn doctor_report(issues: Vec<Issue>) -> DoctorReport {
    DoctorReport {
        distro: doctor::Distro::Other,
        ffmpeg_version: "6.1.1".into(),
        libraries: BTreeMap::new(),
        hw_device_types: Vec::new(),
        decoders: Vec::new(),
        encoders: Vec::new(),
        gpu: doctor::Gpu {
            render_node: "/dev/dri/renderD128".into(),
            vendor: doctor::Vendor::Unknown,
            vendor_id: None,
        },
        devices: Vec::new(),
        vulkan_devices: Vec::new(),
        zero_copy: false,
        zero_copy_mode: spherecut_media::backend::ZeroCopy::Off,
        decode_checks: Vec::new(),
        encode_checks: Vec::new(),
        export_encoders: Vec::new(),
        issues,
    }
}

pub fn issue(severity: Severity, what: &str) -> Issue {
    Issue {
        severity,
        what: what.into(),
        impact: "an impact".into(),
        fix: "sudo dnf install a-fix".into(),
    }
}

/// The settings that say what [`parts`]' config says: software decoding.
/// A change in the Settings window applies every setting to the player
/// (`AppState::apply_settings`), as `run` applies them at the start, so
/// settings that said otherwise would change the decoder at the first
/// change: with the defaults' Auto, odin's VA-API decoded the LRV after
/// the proxies row's toggle and fell back, and the two notices that said
/// so moved the viewer (2026-12-10). Build a test's own settings on these.
pub fn settings() -> Settings {
    Settings {
        decoder: DecoderSetting::Software,
        ..Settings::default()
    }
}

/// An app's parts on `gpu` and `backend`: software decoding, in the
/// player's config and in the settings ([`settings`]), a 256 MiB cache,
/// no audio, no doctor report yet, no file system.
pub fn parts(gpu: &Gpu, backend: Arc<dyn MediaBackend>) -> AppParts {
    AppParts {
        gpu: gpu.clone(),
        backend,
        clock: Arc::new(SystemClock::new()),
        audio: None,
        repaint: None,
        config: PlayerConfig {
            cache: CacheBudget::Bytes(256 << 20),
            decoder: spherecut_playback::DecoderPreference::Software,
            ..PlayerConfig::default()
        },
        doctor: DoctorRun::Never,
        list_dirs: false,
        settings: settings(),
        cache_override: None,
        tree: None,
        open: Vec::new(),
    }
}

/// The app on the grid clip, opened.
pub fn grid_app(gpu: &Gpu) -> SpherecutApp {
    let mut p = parts(gpu, Arc::new(FfmpegBackend::new()));
    p.open = vec![grid_clip().to_path_buf()];
    SpherecutApp::new(p)
}

/// A harness drawing `app` at `size` points and `ppp` pixels a point,
/// on `rs`.
pub fn harness<'a>(
    app: SpherecutApp,
    rs: &egui_wgpu::RenderState,
    size: [f32; 2],
    ppp: f32,
) -> Harness<'a, SpherecutApp> {
    Harness::builder()
        .with_size(size)
        .with_pixels_per_point(ppp)
        // As eframe paints every pass: the callbacks' prepare runs only
        // when a pass is rendered.
        .with_render_every_step(true)
        // A 60 Hz display's frames, so that a morph takes 15 of them.
        .with_step_dt(1.0 / 60.0)
        .renderer(WgpuTestRenderer::from_render_state(rs.clone()))
        .build_ui_state(|ui, app: &mut SpherecutApp| app.ui(ui), app)
}

/// A wait between steps, as a display's frames would leave.
#[expect(
    clippy::disallowed_methods,
    reason = "the tests pace their steps; the app's code never sleeps"
)]
pub fn pace(d: Duration) {
    std::thread::sleep(d);
}

/// Step until `done` holds, or fail after `limit`.
pub fn step_until(
    h: &mut Harness<'_, SpherecutApp>,
    limit: Duration,
    what: &str,
    mut done: impl FnMut(&SpherecutApp) -> bool,
) {
    let start = Instant::now();
    loop {
        h.step();
        if done(h.state()) {
            return;
        }
        assert!(start.elapsed() < limit, "{what}: not within {limit:?}");
        pace(Duration::from_millis(5));
    }
}

/// The viewer's draws so far: projected, and encoded only.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
pub fn draws(rs: &egui_wgpu::RenderState) -> (u64, u64) {
    let r = rs.renderer.read();
    let v = r
        .callback_resources
        .get::<ViewerResources>()
        .expect("installed");
    (v.projected, v.encoded_only)
}

/// The size of the viewer's target, as `prepare` made it.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
pub fn target_extent(rs: &egui_wgpu::RenderState) -> Option<(u32, u32)> {
    let r = rs.renderer.read();
    r.callback_resources
        .get::<ViewerResources>()
        .and_then(ViewerResources::target_extent)
}

/// What the viewer's target last projected.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
pub fn last_drawn(rs: &egui_wgpu::RenderState) -> Option<DrawKey> {
    let r = rs.renderer.read();
    r.callback_resources
        .get::<ViewerResources>()
        .and_then(|v| v.last().cloned())
}

/// Step until the viewer has projected the frame the app shows, with
/// the untitled project made (it frames the picture), and the layout
/// settled: a pass that projected nothing new. The pass the project
/// arrives in projects its framed view at the size the transport bar
/// left before the timeline strip replaced the scrub bar; egui sizes a
/// panel from its last pass, so the strip's height takes the picture's
/// on the pass after, which projects again. A viewer that projects on
/// every pass never settles, and fails here.
pub fn until_shown(h: &mut Harness<'_, SpherecutApp>, rs: &egui_wgpu::RenderState) {
    let start = Instant::now();
    loop {
        let (projected, _) = draws(rs);
        h.step();
        let s = &h.state().state;
        let shown = s.shown.clone();
        if shown.is_some()
            && !s.reframe.pending()
            && last_drawn(rs) == shown
            && draws(rs).0 == projected
        {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "no frame shown and settled within 20 s (shown {}, projected {} times)",
            shown.is_some(),
            draws(rs).0
        );
        pace(Duration::from_millis(5));
    }
}

/// Step until the open video's untitled project is made.
pub fn until_project(h: &mut Harness<'_, SpherecutApp>) {
    step_until(h, Duration::from_secs(20), "the untitled project", |a| {
        a.state.reframe.doc.is_some()
    });
}

/// Step until the window plays the open master's LRV in its place
/// (`AppState::proxy_open`, M3 plan 15): the group locked, a frame of it
/// shown by both members and the viewer showing one, within 20 s, as
/// [`until_stitched`] waits, or fail with the notices' texts, what the
/// lookup found and the lock.
pub fn until_proxied(h: &mut Harness<'_, SpherecutApp>) {
    let limit = Duration::from_secs(20);
    let start = Instant::now();
    loop {
        h.step();
        let s = &h.state().state;
        let locked = s.snapshot.lock.map(|l| l.status) == Some(LockStatus::Locked);
        let shown = !s.snapshot.shown.is_empty() && s.snapshot.shown.iter().all(Option::is_some);
        if s.proxy_open() && locked && shown && s.shown.is_some() {
            return;
        }
        if start.elapsed() >= limit {
            let notices: Vec<String> = s.notices.all().iter().map(|n| n.copy_text()).collect();
            panic!(
                "no proxy within {limit:?}: notices {notices:#?}; found {:?}; lock {:?}",
                s.proxy_found, s.snapshot.lock
            );
        }
        pace(Duration::from_millis(5));
    }
}

/// The project's sequence set to `output`, one undo step.
pub fn set_output(h: &mut Harness<'_, SpherecutApp>, output: spherecut_core::project::Output) {
    until_project(h);
    let s = &mut h.state_mut().state;
    let sequence = s.reframe.doc.as_ref().unwrap().project.the_sequence().id;
    assert!(s.edit(
        "Output",
        &[spherecut_core::project::Edit::SetOutput { sequence, output }]
    ));
    h.step();
}

// Rung 4's end-to-end form (M3 plan 4.2's rung 4; 22.1's M3.11 row): a
// surface's export held against the library's export of the same
// project, which export's tests/stitched.rs holds to the reference rig.

/// export's `RUNG4_FLAT_X264` (crates/export/tests/common/mod.rs): rung
/// 4's floor for 11.5's fixture's Fixed project flat, 1080 × 1080 on a
/// side seam, in libx264, luma PSNR then SSIM of the worst frame,
/// measured there at 48.03 dB and 0.99676 on lavapipe.
pub const RUNG4_FLAT_X264: (f64, f64) = (45.0, 0.9937);

/// export's `RUNG4_360_X265`: the fixture's Fixed project 360, 3840 ×
/// 1920, in libx265, measured there at 49.88 dB and 0.99709.
pub const RUNG4_360_X265: (f64, f64) = (46.5, 0.994);

/// The library's export of `project` to `out`, replacing a file there:
/// `ExportJob::new` of it on a device of its own on lavapipe, decoded in
/// software as the window's and the CLI's are here, run through
/// `Export::start` and `wait` on a thread of its own, off any thread
/// marked as the UI's. Its report.
pub fn library_export(project: &Project, out: &Path) -> Report {
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut job = ExportJob::new(project.clone(), out, gpu());
            job.decoder = Decoder::Software;
            job.overwrite = true;
            let mut e = Export::start(job).unwrap();
            e.wait(Duration::from_secs(600))
                .expect("the library's export ends")
                .unwrap()
        })
        .join()
        .unwrap()
    })
}

/// One decoded frame's luma plane: its size, its bits a sample, and its
/// samples' bytes row after row with no padding, two a sample (little
/// endian) past 8 bits.
struct Luma {
    width: usize,
    height: usize,
    bits: u8,
    bytes: Vec<u8>,
}

impl Luma {
    /// The samples in unit scale.
    fn unit(&self) -> Vec<f64> {
        let max = f64::from((1u32 << self.bits) - 1);
        match self.bits {
            8 => self.bytes.iter().map(|&v| f64::from(v) / max).collect(),
            _ => self
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| f64::from(u16::from_le_bytes([v[0], v[1]])) / max)
                .collect(),
        }
    }
}

/// Every frame's luma of the 8-bit or 10-bit file at `path`, from its
/// start, decoded by FfmpegBackend's own decoder in software.
fn file_luma(path: &Path) -> Vec<Luma> {
    let mut d = FfmpegBackend::new()
        .open_video(path, &VideoRequest::default())
        .unwrap();
    let stop = StopToken::never();
    let SeekOutcome::Frame { frame, .. } = d.seek(Time::ZERO, SeekMode::Exact, &stop).unwrap()
    else {
        panic!("the seek stopped");
    };
    let mut frames = vec![frame];
    while let NextFrame::Frame(f) = d.next_frame(&stop).unwrap() {
        frames.push(f);
    }
    frames
        .iter()
        .map(|f| {
            let p = f.plane(0).unwrap();
            let (width, height) = (p.width as usize, p.height as usize);
            let bits = f.layout().bit_depth;
            let row = width * if bits > 8 { 2 } else { 1 };
            let mut bytes = Vec::with_capacity(row * height);
            for y in 0..height {
                bytes.extend_from_slice(&p.bytes[y * p.stride..][..row]);
            }
            Luma {
                width,
                height,
                bits,
                bytes,
            }
        })
        .collect()
}

/// Whether the file at `got`, a surface's export, is the library's
/// export at `want` within `floor` (rung 4's for the cell, PSNR then
/// SSIM), as export's rung 4 measures a cell: each frame's luma PSNR and
/// SSIM, every frame's printed under `what`, and the worst frame's held
/// to the floor, both. A frame whose luma is the library's byte for byte
/// is at an infinite PSNR and an SSIM of 1, which it is said to be
/// without measuring. The two files must have as many frames, of one
/// size and depth. Decoded, and each frame measured, on threads of their
/// own. The worst frame's numbers, or what it misses.
pub fn matches_library(
    what: &str,
    got: &Path,
    want: &Path,
    floor: (f64, f64),
) -> Result<(f64, f64), String> {
    let began = std::time::Instant::now();
    let (got, want) = std::thread::scope(|s| {
        let a = s.spawn(|| file_luma(got));
        let b = s.spawn(|| file_luma(want));
        (a.join().unwrap(), b.join().unwrap())
    });
    if got.len() != want.len() {
        return Err(format!(
            "{} frames against the library's {}",
            got.len(),
            want.len()
        ));
    }
    for (n, (a, b)) in got.iter().zip(&want).enumerate() {
        if (a.width, a.height, a.bits) != (b.width, b.height, b.bits) {
            return Err(format!(
                "frame {n} is {}x{} at {} bits, the library's {}x{} at {}",
                a.width, a.height, a.bits, b.width, b.height, b.bits
            ));
        }
    }
    // Each frame that differs is measured on a thread of its own, as many
    // at once as the machine has cores.
    let at_once = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut measured = Vec::with_capacity(got.len());
    for (a, b) in got.chunks(at_once).zip(want.chunks(at_once)) {
        measured.extend(std::thread::scope(|s| {
            let each: Vec<_> = a
                .iter()
                .zip(b)
                .map(|(a, b)| s.spawn(move || (a.bytes != b.bytes).then(|| luma_psnr_ssim(a, b))))
                .collect();
            each.into_iter()
                .map(|t| t.join().unwrap())
                .collect::<Vec<_>>()
        }));
    }
    let mut worst = (f64::INFINITY, 1.0f64);
    for (n, m) in measured.into_iter().enumerate() {
        let Some(m) = m else {
            eprintln!("{what}: frame {n}: its luma the library's byte for byte");
            continue;
        };
        eprintln!(
            "{what}: frame {n}: luma PSNR {:.2} dB, SSIM {:.5} against the library's",
            m.0, m.1
        );
        worst = (worst.0.min(m.0), worst.1.min(m.1));
    }
    eprintln!(
        "{what}: {} frames, the worst {:.2} dB, {:.5}; the floor {} dB, {}; decoded and measured \
         in {:.3} s",
        got.len(),
        worst.0,
        worst.1,
        floor.0,
        floor.1,
        began.elapsed().as_secs_f64()
    );
    match (worst.0 >= floor.0, worst.1 >= floor.1) {
        (true, true) => Ok(worst),
        (false, true) => Err(format!("PSNR {:.2} < {}", worst.0, floor.0)),
        (true, false) => Err(format!("SSIM {:.5} < {}", worst.1, floor.1)),
        (false, false) => Err(format!(
            "PSNR {:.2} < {} and SSIM {:.5} < {}",
            worst.0, floor.0, worst.1, floor.1
        )),
    }
}

/// Two frames' luma PSNR and SSIM, of one size and depth, in unit scale.
fn luma_psnr_ssim(a: &Luma, b: &Luma) -> (f64, f64) {
    let (la, lb) = (a.unit(), b.unit());
    let plane = |data| Plane {
        width: a.width,
        height: a.height,
        data,
    };
    let (pa, pb) = (plane(&la[..]), plane(&lb[..]));
    (psnr_plane(pa, pb).unwrap(), ssim_plane(pa, pb).unwrap())
}

// M3.13's fixtures and gestures (M3 plan 13.4): the seam drag, Measure
// seam and Estimate distance in the window.

/// A fixture of `stitch_fixture_with` written for the window: the file,
/// its projects and the numbers beside them, its Fixed project saved
/// beside the file, and the file's lens tracks as its own probe names
/// them (stitch_pane.rs's own fixture of rung 3 is built the same way).
pub struct TuneFixture {
    pub f: StitchFixture,
    pub project: PathBuf,
    pub tracks: [usize; 2],
}

impl TuneFixture {
    /// The Fixed project saved again beside the file as `name`, for one
    /// window: a window holds the lock of the project file it opened, so
    /// two windows of one binary, which run side by side, can't open one
    /// file. Saved on a thread of its own, off any thread marked as the
    /// UI's.
    pub fn project_named(&self, name: &str) -> PathBuf {
        let to = self.project.with_file_name(format!("{name}.spherecut"));
        std::thread::scope(|s| {
            s.spawn(|| file::save(&self.f.fixed, &to).unwrap())
                .join()
                .unwrap();
        });
        to
    }
}

/// `stitch_fixture_with(spec, tune)` into `tmp()`'s `folder`, its Fixed
/// project saved there, on a thread of its own, off any thread marked as
/// the UI's (a save waits through `may_block`); the write's time printed
/// under `name`.
fn tune_fixture(name: &str, folder: &str, spec: InsvSpec, tune: Tune) -> TuneFixture {
    std::thread::scope(|s| {
        s.spawn(|| {
            let began = Instant::now();
            let dir = tmp().join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let f = stitch_fixture_with(spec, tune, &dir).unwrap();
            let project = dir.join("fixed.spherecut");
            file::save(&f.fixed, &project).unwrap();
            let report = probe(&f.files.master).unwrap();
            let tracks = report.camera_file.lenses.expect("the file's lenses").tracks;
            eprintln!("wrote {name} in {:.3} s", began.elapsed().as_secs_f64());
            TuneFixture { f, project, tracks }
        })
        .join()
        .unwrap()
    })
}

/// Rung 3's file stitched with lens B rolled +0.5° from the truth: the
/// tune `truth_tune` gives rung 3, lens B's roll (`ypr_deg[2]`) raised by
/// 0.5, the planted roll render's attribution tests name `Plant::Roll`.
/// Written once a binary.
pub fn rolled() -> &'static TuneFixture {
    static FIXTURE: OnceLock<TuneFixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let spec = InsvSpec::rung3();
        let mut tune = truth_tune(&spec);
        tune.lenses[1].ypr_deg[2] += ROLLED_DEG;
        tune_fixture("rolled()", "tune-rolled", spec, tune)
    })
}

/// [`rolled`]'s planted roll of lens B, in degrees.
pub const ROLLED_DEG: f64 = 0.5;

/// A scene at 1.5 m (`near_spec(1.5)`) stitched at q 0.2 m⁻¹, where the
/// truth is 1/1.5: `truth_tune` of that spec with its q set to
/// [`NEAR_Q`]. Written once a binary.
pub fn near() -> &'static TuneFixture {
    static FIXTURE: OnceLock<TuneFixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let spec = near_spec(NEAR_R_M);
        let tune = Tune {
            q_per_m: NEAR_Q,
            ..truth_tune(&spec)
        };
        tune_fixture("near()", "tune-near", spec, tune)
    })
}

/// [`near`]'s scene radius, in metres.
pub const NEAR_R_M: f64 = 1.5;

/// [`near`]'s stitched q, in m⁻¹.
pub const NEAR_Q: f64 = 0.2;

/// A scene at 0.5 m (`near_spec(0.5)`, q 2 m⁻¹) stitched at q 1 m⁻¹:
/// `truth_tune` of that spec with its q set to [`NEARER_Q`]. Estimate
/// distance's first press on it sets about 2, and its second presses
/// from there, above the 1.72 m⁻¹ where the fit as it was measured none
/// of the seam's sectors (M3.13's fix round, the review's T1). Written
/// once a binary.
pub fn nearer() -> &'static TuneFixture {
    static FIXTURE: OnceLock<TuneFixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let spec = near_spec(NEARER_R_M);
        let tune = Tune {
            q_per_m: NEARER_Q,
            ..truth_tune(&spec)
        };
        tune_fixture("nearer()", "tune-nearer", spec, tune)
    })
}

/// [`nearer`]'s scene radius, in metres.
pub const NEARER_R_M: f64 = 0.5;

/// [`nearer`]'s stitched q, in m⁻¹.
pub const NEARER_Q: f64 = 1.0;

/// [`near`]'s scene at 1.5 m stitched at its truth, q 1/1.5 m⁻¹, with
/// lens B rolled as [`rolled`]'s is: `truth_tune` of `near_spec(1.5)`,
/// lens B's roll (`ypr_deg[2]`) raised by [`ROLLED_DEG`], so that the
/// planted roll is the seam's one geometric error. Its project stores
/// the stitch fixture's fixed gains, 1 for lens A and 0.9 for lens B,
/// so Measure seam reads a photometric step of about −0.15 EV beside
/// the roll (−0.2 EV in the reading's line): that stored gain, read as
/// it should be. The end to end's fixture (tests/fine_tune.rs). Written
/// once a binary.
pub fn near_rolled() -> &'static TuneFixture {
    static FIXTURE: OnceLock<TuneFixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let spec = near_spec(NEAR_R_M);
        let mut tune = truth_tune(&spec);
        tune.lenses[1].ypr_deg[2] += ROLLED_DEG;
        tune_fixture("near_rolled()", "tune-near-rolled", spec, tune)
    })
}

/// [`near`]'s scene, a sphere at [`NEAR_R_M`] stitched at q [`NEAR_Q`],
/// drawn at [`insv_small`]'s 2 × 384² and 300 frames, 10 s at 29.97 fps,
/// its records of the same length, built as [`insv_long`] is: for the
/// stand-aside test (tests/estimate_pace.rs), whose legs each play 20
/// passes from the clip's start without reaching its end and whose
/// second leg's estimate sets the distance. Its project as
/// `stitch_fixture_with` makes it, under the planted geometry the file
/// is drawn under, so that the window's rig lines its seam up but for
/// the distance: `insv_small`'s own file, opened as a camera's under the
/// X5 row, which it isn't drawn under, leaves its seam out of line
/// whatever the distance (Measure seam reads a roll of 0.30° and a tilt
/// of 2.53° there), and Estimate distance refuses there (M3.13's fix
/// round). Written once a binary into a folder of its own, the write's
/// time printed.
pub fn near_long() -> &'static TuneFixture {
    static FIXTURE: OnceLock<TuneFixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        let small = InsvSpec::small();
        let frames = 300;
        let records = Records::x5_like(
            std::slice::from_ref(&x5_like()),
            &small.calib,
            frames,
            small.rate,
        );
        let spec = InsvSpec {
            rig: RigTruth {
                scene_radius_m: Some(NEAR_R_M),
                ..small.rig
            },
            frames,
            records,
            ..small
        };
        let tune = Tune {
            q_per_m: NEAR_Q,
            ..truth_tune(&spec)
        };
        tune_fixture("near_long()", "tune-near-long", spec, tune)
    })
}

// M3.15's twins and track (M3 plan 13.3, 13.5 and 16): the Exposure
// line in the window.

/// Block 1's planted gain in [`gained`] and [`gained_long`], linear, by
/// channel: lens B 5 % over lens A in red, level in green, 5 % under in
/// blue, so that `gain::frame_log_ratio` (block 1's level over block
/// 0's) reads ln of it.
pub const GAINED: [f64; 3] = [1.05, 1.0, 0.95];

/// `gained_spec(384, frames, FrameRate::FPS_29_97, GAINED)` written into
/// `tmp()`'s `folder`, on a thread of its own, off any thread marked as
/// the UI's; the write's time printed under `name`. Its master's path.
fn gained_twin(name: &str, folder: &str, frames: u32) -> PathBuf {
    std::thread::scope(|s| {
        s.spawn(|| {
            let began = Instant::now();
            let spec = spherecut_synth::project::gained_spec(
                384,
                frames,
                spherecut_core::FrameRate::FPS_29_97,
                GAINED,
            );
            let files = write_insv(&spec, &tmp().join(folder)).unwrap();
            eprintln!("wrote {name} in {:.3} s", began.elapsed().as_secs_f64());
            files.master
        })
        .join()
        .unwrap()
    })
}

/// The exposure match's twin, `gained_spec(384, 60, FrameRate::FPS_29_97,
/// GAINED)`: a camera's master of two 384² lenses and 60 frames, 2 s,
/// lens B (block 1) at [`GAINED`] over lens A, its records of the same
/// length, written once a binary into `tmp()`'s "exposure-gained" as
/// [`near_long`] is written, the write's time printed. Its master's path.
pub fn gained() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| gained_twin("gained()", "exposure-gained", 60))
}

/// [`gained`]'s twin at 300 frames, 10 s at 29.97 fps (43 samples at the
/// 4 Hz instants, every 7th frame), for the stand-aside test
/// (tests/exposure_pace.rs), whose legs each play 20 passes from the
/// clip's start without reaching its end. Written once a binary into
/// `tmp()`'s "exposure-gained-long".
pub fn gained_long() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| gained_twin("gained_long()", "exposure-gained-long", 300))
}

/// An Auto track stored by hand as one step through `AppState::edit`, a
/// set_stitch of the gains alone (the tune and the profile kept): 4
/// samples a second, three samples of ln [`GAINED`] by channel, measured
/// on the media's own file (`Analysed::Master`, its fingerprint, every
/// 7th frame) under the stored tune's basis, or, when `stale`, under
/// that tune with lens B's yaw (`lenses[1].ypr_deg[0]`) 1° over, so that
/// the line reads the track as stale. A stale one arms the quiet rerun
/// as any edit that leaves the track stale does, so a test that doesn't
/// want the rerun sets `Controls::exposure_quiet` long first.
pub fn hand_auto(h: &mut Harness<'_, SpherecutApp>, stale: bool) {
    use spherecut_core::project::{Analysed, AnalysisInput, Gains, Sampling, gains_basis};
    let s = &mut h.state_mut().state;
    let doc = s.reframe.doc.as_ref().expect("a project");
    let media = doc.media().expect("a media");
    let mut tune = doc.camera().expect("a camera's pair").tune;
    if stale {
        tune.lenses[1].ypr_deg[0] += 1.0;
    }
    let gains = Gains::Auto {
        rate_hz: 4.0,
        log_ratio: vec![GAINED.map(|g| g.ln() as f32); 3],
        basis: gains_basis(&tune),
        input: AnalysisInput {
            file: Analysed::Master,
            fingerprint: media.fingerprint.clone(),
            frames: Sampling::Every { n: 7 },
        },
        estimator: spherecut_render::seam::gain::ESTIMATOR,
    };
    let edits = [Edit::SetStitch {
        media: media.id,
        tune: None,
        gains: Some(gains),
        profile: None,
    }];
    assert!(s.edit("An Auto track by hand", &edits), "the track stored");
}

/// A drag in the window from `from` to `to` with Alt held, or Shift+Alt
/// for [`SeamDragKind::Distance`]: the modifiers sent as egui's
/// `ModifiersChanged`, then the press, `steps` moves on the line to `to`
/// and the release, each followed by a step so that the app sees it, and
/// the modifiers let go with a step. egui_kittest's `drag_at` and
/// `drop_at` send `Modifiers::NONE` with their button and its own
/// modifiers are private, so the held modifiers come from the event.
pub fn alt_drag(
    h: &mut Harness<'_, SpherecutApp>,
    kind: SeamDragKind,
    from: egui::Pos2,
    to: egui::Pos2,
    steps: usize,
) {
    let held = match kind {
        SeamDragKind::Turn => egui::Modifiers::ALT,
        SeamDragKind::Distance => egui::Modifiers::ALT | egui::Modifiers::SHIFT,
    };
    h.event(egui::Event::ModifiersChanged(held));
    h.step();
    drag_line(h, from, to, steps);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.step();
}

/// The press at `from`, `steps` moves on the line to `to` and the
/// release there, each followed by a step: [`alt_drag`]'s drag with
/// whatever modifiers are held.
pub fn drag_line(
    h: &mut Harness<'_, SpherecutApp>,
    from: egui::Pos2,
    to: egui::Pos2,
    steps: usize,
) {
    h.drag_at(from);
    h.step();
    for k in 1..=steps {
        h.hover_at(from + (to - from) * (k as f32 / steps as f32));
        h.step();
    }
    h.drop_at(to);
    h.step();
}

/// Step until Measure seam or Estimate distance has answered: at least
/// once, since a press a click queued lands in the step after it and an
/// earlier answer may still be shown, and then until neither job runs
/// and the pane holds a reading or an estimate's line. Each step is
/// timed and printed; the slowest is returned. Fails after `limit` saying
/// what was still running.
pub fn until_fine_tune_answer(h: &mut Harness<'_, SpherecutApp>, limit: Duration) -> Duration {
    let start = Instant::now();
    let mut steps = Vec::new();
    loop {
        let began = Instant::now();
        h.step();
        steps.push(began.elapsed().as_secs_f64() * 1e3);
        let pane = &h.state().state.reframe.stitch;
        let (measuring, estimating) = (pane.measuring.is_some(), pane.estimating.is_some());
        if !measuring && !estimating && (pane.reading.is_some() || pane.estimate_said.is_some()) {
            let ms: Vec<String> = steps.iter().map(|t| format!("{t:.1}")).collect();
            eprintln!(
                "the answer after {} steps in {:.3} s, each in ms: {}",
                steps.len(),
                start.elapsed().as_secs_f64(),
                ms.join(" ")
            );
            return Duration::from_secs_f64(steps.iter().copied().fold(0.0, f64::max) / 1e3);
        }
        assert!(
            start.elapsed() < limit,
            "no answer within {limit:?}: Measure seam running {measuring}, Estimate distance \
             running {estimating}"
        );
        pace(Duration::from_millis(5));
    }
}

// The smoke run's: an app that runs the driver, its document and the
// docs that name its keys, and a run on `insv_small` with what it left,
// which `tests/smoke.rs` and `tests/smoke_seam_drag.rs` share.

/// The config home the smoke runs' apps are configured from
/// ([`smoke_vars`]): a folder of the binary's own, under [`tmp`], which
/// [`mark_smoke_default`] fills.
pub fn smoke_config_home() -> PathBuf {
    tmp().join("smoke-config")
}

/// The environment the smoke runs' apps are configured from, as `run`
/// configures the window's from the process's
/// (`spherecut_app::run::configure`): `XDG_CONFIG_HOME` at
/// [`smoke_config_home`], and nothing else set.
pub fn smoke_vars(name: &str) -> Option<std::ffi::OsString> {
    (name == "XDG_CONFIG_HOME").then(|| smoke_config_home().into_os_string())
}

/// The stitch profile [`mark_smoke_default`] marks.
pub const SMOKE_DEFAULT: &str = "smoke-default";

/// [`smoke_config_home`]'s stitch profile root, holding [`SMOKE_DEFAULT`]
/// (synth's fixture tune) marked the default of [`insv_small`]'s camera,
/// which [`insv_long`] is too: a store a smoke run's app would apply a
/// default from if it were given the root. Made once a binary, off any
/// marked UI thread; the camera's source made from the file is given back
/// with the root.
pub fn mark_smoke_default() -> &'static (PathBuf, spherecut_core::project::DualFisheye) {
    static MADE: OnceLock<(PathBuf, spherecut_core::project::DualFisheye)> = OnceLock::new();
    MADE.get_or_init(|| {
        use spherecut_camera::profile as store;
        let root = store::root(&smoke_config_home());
        let small = insv_small();
        let report = probe(small).unwrap();
        let source =
            spherecut_media::project::camera_source(spherecut_media::Source::path(small), &report)
                .unwrap()
                .expect("a camera's source");
        let mut profile = store::of_source(SMOKE_DEFAULT, &source, 0).unwrap();
        profile.tune = spherecut_synth::project::fixture_tune();
        store::save(&root, &profile).unwrap();
        store::mark_default(&root, &source.camera, SMOKE_DEFAULT).unwrap();
        (root, source)
    })
}

/// An app that runs the smoke driver on `args` on `gpu`, decoding through
/// FFmpeg, with the overlay on and the VA-API drain as by default.
pub fn smoke_app(
    gpu: &spherecut_render::Gpu,
    rs: &egui_wgpu::RenderState,
    args: SmokeArgs,
) -> SpherecutApp {
    // The drain as with `SPHERECUT_VAAPI_DRAIN` unset.
    smoke_app_with(gpu, rs, args, vaapi_drain_from_env(|_| None), None)
}

/// [`smoke_app`] with the VA-API drain `drain` and the gate probe every
/// `probe`. The app is configured as `run` configures the window's
/// (`spherecut_app::run::configure`), from [`smoke_vars`].
pub fn smoke_app_with(
    gpu: &spherecut_render::Gpu,
    rs: &egui_wgpu::RenderState,
    args: SmokeArgs,
    drain: VaapiDrain,
    probe: Option<Duration>,
) -> SpherecutApp {
    let mut parts = parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.settings = Settings {
        overlay: true,
        proxies: Proxies::Off,
        ..settings()
    };
    parts.config.vaapi_drain = drain;
    parts.open = vec![args.clip.clone()];
    let mut app = SpherecutApp::new(parts);
    let mut driver = SmokeDriver::new(args, format!("{:?}", rs.target_format));
    driver.set_gate_probe(probe);
    spherecut_app::run::configure(&mut app, Some(driver), smoke_vars);
    app
}

/// `docs/cli-json.md`'s section on the smoke run.
#[expect(clippy::disallowed_methods, reason = "a test reads the docs")]
pub fn smoke_docs() -> String {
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
pub fn undocumented(docs: &str, v: &serde_json::Value) -> Vec<String> {
    let mut missing = Vec::new();
    for (k, inner) in v.as_object().into_iter().flatten() {
        if !docs.contains(&format!("`{k}`")) {
            missing.push(k.clone());
        }
        missing.extend(undocumented(docs, inner));
    }
    missing
}

#[expect(
    clippy::disallowed_methods,
    reason = "a test reads the document between steps"
)]
pub fn read_json(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// What a run on [`insv_small`] left: its document, the key the
/// viewer last painted, and the project's first view before the run's
/// edit turned it, as that edit's undo has it (none without the edit).
pub struct InsvRun {
    /// The run's document, as it wrote it.
    pub doc: serde_json::Value,
    /// The key the viewer last painted.
    pub key: Option<DrawKey>,
    /// The first view before the run's yaw turned it.
    pub unturned: Option<Orientation>,
    /// The project as the run left it.
    pub project: Project,
    /// The history's labels, oldest first, to its cursor.
    pub labels: Vec<String>,
    /// The undo of the first step labelled [`SEAM_DRAG_STEP`], if any.
    pub drag_undo: Option<Vec<Edit>>,
    /// The passes a seam drag was up at their end, and the seconds from
    /// the first of them to the last: the drag as it ran.
    pub held: (usize, f64),
    /// The words of the Profile notice up, or dismissed, at the end.
    pub profile_notice: Option<String>,
}

/// The run `args` asks for on [`insv_small`], to its end in a
/// window of 960 × 600 points.
pub fn insv_run(gpu: &spherecut_render::Gpu, args: &SmokeArgs) -> InsvRun {
    insv_run_within(gpu, args, Duration::from_secs(60))
}

/// [`insv_run`], its end waited on for at most `wait`.
pub fn insv_run_within(gpu: &spherecut_render::Gpu, args: &SmokeArgs, wait: Duration) -> InsvRun {
    let rs = render_state(gpu);
    let mut h = harness(smoke_app(gpu, &rs, args.clone()), &rs, [960.0, 600.0], 1.0);
    let mut held = Vec::new();
    step_until(&mut h, wait, "the smoke run's end", |a| {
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
    let profile_notice = h
        .state()
        .state
        .notices
        .get(&spherecut_app::notices::NoticeKind::Profile)
        .map(|n| n.what.clone());
    InsvRun {
        doc: read_json(&args.out),
        key: last_drawn(&rs),
        unturned,
        project: doc.project.clone(),
        labels,
        drag_undo,
        profile_notice,
        held: (
            held.len(),
            match (held.first(), held.last()) {
                (Some(a), Some(b)) => b.duration_since(*a).as_secs_f64(),
                _ => 0.0,
            },
        ),
    }
}

/// How long each thread of this process has waited to run, by thread id:
/// the run-queue wait of `/proc/self/task/<id>/schedstat`, which counts
/// the time the kernel kept it runnable but off a CPU, and not a wait on
/// a lock, a fence or a sleep. Empty where the kernel keeps no such
/// statistics.
#[expect(
    clippy::disallowed_methods,
    reason = "the kernel answers /proc from memory, and timed_step reads it outside the step it times"
)]
pub fn run_waits() -> HashMap<u64, Duration> {
    let mut out = HashMap::new();
    let Ok(dir) = std::fs::read_dir("/proc/self/task") else {
        return out;
    };
    for e in dir.flatten() {
        let Some(tid) = e.file_name().to_str().and_then(|t| t.parse().ok()) else {
            continue;
        };
        let stat = std::fs::read_to_string(e.path().join("schedstat")).unwrap_or_default();
        if let Some(ns) = stat.split_whitespace().nth(1).and_then(|n| n.parse().ok()) {
            out.insert(tid, Duration::from_nanos(ns));
        }
    }
    out
}

/// The longest any thread waited to run between `before` and `after`
/// ([`run_waits`]): a thread born between them counts all of its wait,
/// and one gone by `after` counts none.
pub fn longest_wait(before: &HashMap<u64, Duration>, after: &HashMap<u64, Duration>) -> Duration {
    after
        .iter()
        .map(|(tid, w)| w.saturating_sub(before.get(tid).copied().unwrap_or_default()))
        .max()
        .unwrap_or_default()
}

/// A step's wall time, and the longest any of the process's threads
/// waited to run meanwhile.
#[derive(Debug, Clone, Copy)]
pub struct Stepped {
    pub wall: Duration,
    pub waited: Duration,
}

impl Stepped {
    /// The step's time as the never_blocks tests judge it against their
    /// bound (DECISIONS D85): its wall time less the longest wait to run
    /// of any thread meanwhile. On a box whose CPUs other work takes,
    /// lavapipe's rasterizer threads wait to run most of a slow step
    /// while the harness thread waits on them; where nothing else runs,
    /// the waits are near nothing and this is the wall time.
    pub fn took(&self) -> Duration {
        self.wall.saturating_sub(self.waited)
    }
}

impl std::fmt::Display for Stepped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:?} ({:?} less {:?} a thread waited to run)",
            self.took(),
            self.wall,
            self.waited
        )
    }
}

/// One step of `h`, timed as [`Stepped`] says.
pub fn timed_step(h: &mut Harness<'_, SpherecutApp>) -> Stepped {
    let before = run_waits();
    let start = Instant::now();
    h.step();
    let wall = start.elapsed();
    Stepped {
        wall,
        waited: longest_wait(&before, &run_waits()),
    }
}
