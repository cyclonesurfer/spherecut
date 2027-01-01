//! What the export's tests share: the lavapipe device, the synthetic
//! clips, projects of them, decoding an export again, the parity
//! reference with its measures, and rung 4's pair reference with its
//! floors.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use spherecut_core::cancel::StopToken;
use spherecut_core::project::file::head_hash;
use spherecut_core::project::{
    AnyKeys, AudioChoice, Caps, Codec, Ease, Edit, EncoderChoice, ExportSettings, Fingerprint,
    Gains, InitialView, Key, KeyId, Media, MediaId, MediaVideo, Orient, Orientation, Output,
    Project, Quality, Range, Source, Stabilize,
};
use spherecut_core::time::{Rational, Time};
use spherecut_core::video::VideoPlanes;
use spherecut_export::{Export, ExportError, ExportJob, FramePlan, Report};
use spherecut_media::backend::{
    DecodeMode, FfmpegBackend, MediaBackend, NextFrame, SeekMode, SeekOutcome, VideoDecode,
    VideoFrame, VideoRequest,
};
use spherecut_render::caps::CapsSpec;
use spherecut_render::compare::{Plane, psnr_plane, ssim_plane};
use spherecut_render::output::frame_views_at;
use spherecut_render::{
    AdapterChoice, Filter, Gpu, LensFrame, Placement, PlaneSource, SourceFrames, StillOptions,
    StillRenderer, YuvImage, YuvLayout,
};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::perspective::Projection;
use spherecut_sphere::rig::Rig;
use spherecut_synth::Pattern;
use spherecut_synth::media::{self as synth, Audio, Spec};

pub fn gpu() -> &'static Gpu {
    static GPU: OnceLock<Gpu> = OnceLock::new();
    GPU.get_or_init(|| {
        Gpu::headless(&AdapterChoice::Cpu)
            .expect("lavapipe, Mesa's Vulkan CPU driver, is needed for the export tests")
    })
}

/// Where the tests' clips are made, once.
pub fn media_dir() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("export-media")
}

pub fn clip(spec: &Spec) -> PathBuf {
    let path = media_dir().join(spec.file_name());
    if path.exists() {
        return path;
    }
    synth::write(spec, &media_dir()).expect("writing a test clip")
}

/// 2 s of the grid at 30 fps, 2048×1024 equirect: the moving marker on
/// the equator and the frame counter at −20°.
pub fn grid(name: &str, codec: synth::Codec, bits: u32) -> PathBuf {
    clip(&Spec {
        name: name.into(),
        pattern: Pattern::Grid,
        width: 2048,
        height: 1024,
        frames: 60,
        codec,
        bits,
        audio: Audio::None,
        spherical: true,
        ..Spec::default()
    })
}

/// A scratch folder for one test's output.
pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Scratch {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("export-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

pub fn open(path: &Path) -> Box<dyn VideoDecode> {
    FfmpegBackend::new()
        .open_video(path, &VideoRequest::default())
        .unwrap()
}

pub fn secs(num: i64, den: i64) -> Time {
    Time::seconds(Rational::new(num, den).unwrap())
}

pub fn orient(yaw: f64, pitch: f64) -> Orient {
    Orient::View(Orientation::from_ypr(Ypr::from_degrees(yaw, pitch, 0.0)).unwrap())
}

/// A project of `path`'s clip, trimmed to `trim`, exporting `output` in
/// `codec`, the view panning from yaw `yaw0` at 10° a second over the
/// whole clip, 15° down.
pub fn project(path: &Path, trim: Range, output: Output, codec: Codec, yaw0: f64) -> Project {
    let dec = open(path);
    let info = dec.info();
    let media = Media {
        id: MediaId::NEW,
        path: path.to_path_buf(),
        fingerprint: Fingerprint {
            bytes: std::fs::metadata(path).unwrap().len(),
            head: head_hash(path).unwrap(),
        },
        video: MediaVideo {
            stream: info.index as u32,
            width: info.size.0,
            height: info.size.1,
            rate: info.frame_rate().unwrap(),
            duration: info.duration.unwrap(),
        },
        source: Source::default(),
        caps: Caps::default(),
        stabilize: Stabilize::default(),
    };
    let view = InitialView {
        orientation: Orientation::from_ypr(Ypr::from_degrees(yaw0, -15.0, 0.0)).unwrap(),
        fov_deg: 90.0,
        projection: Projection::Rectilinear,
    };
    let duration = media.video.duration;
    let mut p = Project::untitled(media, view).unwrap();
    let (sequence, clip) = (p.the_sequence().id, p.the_clip().id);
    let key = |at, yaw| Key {
        id: KeyId::NEW,
        at,
        value: orient(yaw, -15.0),
        ease: Ease::LINEAR,
        spin: 0,
    };
    p.apply(&[
        Edit::SetKeys {
            clip,
            keys: AnyKeys::Orientation(vec![
                key(Time::ZERO, yaw0),
                key(duration, yaw0 + 10.0 * duration.to_secs_f64()),
            ]),
        },
        Edit::SetTrim {
            clip,
            start: Some(trim.start),
            end: Some(trim.end),
        },
        Edit::SetOutput { sequence, output },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec,
                quality: Quality::High,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
    ])
    .unwrap();
    p
}

/// `project` exporting through `encoder`.
pub fn with_encoder(project: &mut Project, encoder: EncoderChoice) {
    let sequence = project.the_sequence();
    let export = ExportSettings {
        encoder,
        ..sequence.export
    };
    let id = sequence.id;
    project
        .apply(&[Edit::SetExport {
            sequence: id,
            export,
        }])
        .unwrap();
}

/// `project` exporting its audio as `audio`.
pub fn with_audio(project: &mut Project, audio: AudioChoice) {
    let sequence = project.the_sequence();
    let export = ExportSettings {
        audio,
        ..sequence.export
    };
    let id = sequence.id;
    project
        .apply(&[Edit::SetExport {
            sequence: id,
            export,
        }])
        .unwrap();
}

pub fn export(project: &Project, out: &Path) -> Report {
    try_export(project, out).unwrap()
}

/// The export of `project` to `out`, as it ended.
pub fn try_export(project: &Project, out: &Path) -> Result<Report, ExportError> {
    run(ExportJob::new(project.clone(), out, gpu().clone()))
}

/// `job`, run to its end.
pub fn run(job: ExportJob) -> Result<Report, ExportError> {
    let mut e = Export::start(job)?;
    let report = e
        .wait(Duration::from_secs(1800))
        .expect("the export ends")?;
    assert_eq!(e.progress().frames_done, report.frames);
    Ok(report)
}

/// Every frame of `path` from the start, in order.
pub fn frames(path: &Path) -> Vec<Arc<VideoFrame>> {
    let mut dec = open(path);
    let stop = StopToken::never();
    let SeekOutcome::Frame { frame, .. } = dec.seek(Time::ZERO, SeekMode::Exact, &stop).unwrap()
    else {
        panic!("seek stopped");
    };
    let mut out = vec![frame];
    while let NextFrame::Frame(f) = dec.next_frame(&stop).unwrap() {
        out.push(f);
    }
    out
}

pub fn media_path(project: &Project) -> PathBuf {
    let clip = project.the_clip();
    project.media_by_id(clip.media).unwrap().path.clone()
}

/// The luma plane in unit scale.
pub fn luma(frame: &dyn VideoPlanes) -> (usize, usize, Vec<f64>) {
    let p = frame.plane(0).unwrap();
    let (w, h) = (p.width as usize, p.height as usize);
    let deep = frame.layout().bit_depth > 8;
    let max = f64::from((1u32 << frame.layout().bit_depth) - 1);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let row = &p.bytes[y * p.stride..];
        for x in 0..w {
            let v = if deep {
                u16::from_le_bytes([row[2 * x], row[2 * x + 1]])
            } else {
                u16::from(row[x])
            };
            out.push(f64::from(v) / max);
        }
    }
    (w, h, out)
}

pub fn reference_luma(image: &YuvImage) -> Vec<f64> {
    let (w, h) = image.shape.size;
    let max = f64::from((1u32 << image.shape.layout.bits()) - 1);
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| f64::from(image.sample(0, x, y)) / max)
        .collect()
}

/// The source frame shown at `t`: the last at or before it, or the
/// first.
pub fn held(source: &[Arc<VideoFrame>], t: Time) -> &VideoFrame {
    source
        .iter()
        .rev()
        .find(|f| f.time <= t)
        .unwrap_or(&source[0])
}

/// The parity reference of frames `which` of `project`'s export: the
/// views of the frame's time through `StillRenderer`, from the source
/// frame shown then, in the export's planes.
pub fn references(
    project: &Project,
    source: &[Arc<VideoFrame>],
    yuv: YuvLayout,
    which: &[u64],
) -> Vec<Vec<f64>> {
    references_on(gpu(), project, source, yuv, which)
}

/// [`references`] rendered on `gpu`.
pub fn references_on(
    gpu: &Gpu,
    project: &Project,
    source: &[Arc<VideoFrame>],
    yuv: YuvLayout,
    which: &[u64],
) -> Vec<Vec<f64>> {
    let size = project.the_sequence().output.size();
    references_at(gpu, project, source, yuv, which, size)
}

/// [`references_on`] at `size`, as `--draft` renders.
pub fn references_at(
    gpu: &Gpu,
    project: &Project,
    source: &[Arc<VideoFrame>],
    yuv: YuvLayout,
    which: &[u64],
    size: (u32, u32),
) -> Vec<Vec<f64>> {
    let sequence = project.the_sequence();
    let clip = project.the_clip();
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
            let src = held(source, t);
            let views = frame_views_at(
                &clip.view,
                project.targets(),
                &sequence.output,
                size,
                t.to_secs_f64(),
                frame_s,
                false,
            );
            let image = renderer
                .render_yuv(gpu, src, &views.views, views.size, &opts, yuv)
                .unwrap();
            reference_luma(&image)
        })
        .collect()
}

/// [`references_at`] with `caps` drawn (M3.20): the `StillRenderer` given
/// the caps the test loaded itself (`CapsSpec::load`), never the
/// export's, so an export that drops or mis-hands its caps misses.
pub fn references_capped_at(
    gpu: &Gpu,
    project: &Project,
    source: &[Arc<VideoFrame>],
    yuv: YuvLayout,
    which: &[u64],
    size: (u32, u32),
    caps: Option<&CapsSpec>,
) -> Vec<Vec<f64>> {
    let sequence = project.the_sequence();
    let clip = project.the_clip();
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
    renderer.set_caps(gpu, caps).unwrap();
    which
        .iter()
        .map(|&n| {
            let t = plan.source_time(n).unwrap();
            let src = held(source, t);
            let views = frame_views_at(
                &clip.view,
                project.targets(),
                &sequence.output,
                size,
                t.to_secs_f64(),
                frame_s,
                false,
            );
            let image = renderer
                .render_yuv(gpu, src, &views.views, views.size, &opts, yuv)
                .unwrap();
            reference_luma(&image)
        })
        .collect()
}

/// Every frame of each lens of a camera's pair, by track, decoded in
/// software from its master: FFmpeg's backend opening the stream the
/// probe gives each track (`Lenses::tracks`), as [`frames`] reads one
/// stream.
pub fn lens_frames(master: &Path) -> [Vec<Arc<VideoFrame>>; 2] {
    let report = spherecut_media::probe::probe(master).unwrap();
    let lenses = report
        .camera_file
        .lenses
        .as_ref()
        .expect("a camera's pair of lenses");
    let stop = StopToken::never();
    lenses.tracks.map(|stream| {
        let req = VideoRequest {
            stream: Some(stream),
            decode: DecodeMode::Software,
            ..VideoRequest::default()
        };
        let mut dec = FfmpegBackend::new().open_video(master, &req).unwrap();
        let mut out = Vec::new();
        while let NextFrame::Frame(f) = dec.next_frame(&stop).unwrap() {
            out.push(f);
        }
        out
    })
}

/// Rung 4's reference (M3 plan 4.2) of frames `which` of `project`'s
/// export: each frame's views at its time, as [`references_at`] gives
/// them, rendered by `StillRenderer::render_yuv` of the pair each lens
/// shows then (`lenses`, by track, as [`lens_frames`] decodes them),
/// stitched by `rig` with `gains` read at the shown lens 0 frame's time,
/// in the export's planes at its output's size. The rig and the gains
/// are the test's own numbers, never the project's (4.1 rule 2); the
/// project gives only the views and the frames' times.
pub fn pair_references(
    gpu: &Gpu,
    project: &Project,
    lenses: &[Vec<Arc<VideoFrame>>; 2],
    rig: &Rig,
    gains: &Gains,
    yuv: YuvLayout,
    which: &[u64],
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
            );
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

/// [`pair_references`] with `caps` drawn (M3.20), the `StillRenderer`
/// given the caps the test loaded itself before the pair's first frame.
#[allow(clippy::too_many_arguments)]
pub fn pair_references_capped(
    gpu: &Gpu,
    project: &Project,
    lenses: &[Vec<Arc<VideoFrame>>; 2],
    rig: &Rig,
    gains: &Gains,
    yuv: YuvLayout,
    which: &[u64],
    caps: Option<&CapsSpec>,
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
    renderer.set_caps(gpu, caps).unwrap();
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
            );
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

/// A glyph patch PNG `side` pixels a side, as synth draws the glyph, and
/// the caps of a nadir patch of it at `png` (written there, its
/// fingerprint the file's) turned `rotation_deg`, and a zenith fill, each
/// `cap_deg` (M3.20).
pub fn glyph_caps(png: &Path, side: u32, cap_deg: f64, rotation_deg: f64) -> Caps {
    use spherecut_core::project::{Cap, CapMode};
    let bytes =
        spherecut_render::caps::patch_png(side, side, &spherecut_synth::glyph_rgba(side)).unwrap();
    std::fs::write(png, &bytes).unwrap();
    Caps {
        nadir: Some(Box::new(Cap {
            mode: CapMode::Patch {
                path: png.to_path_buf(),
                fingerprint: Fingerprint {
                    bytes: bytes.len() as u64,
                    head: head_hash(png).unwrap(),
                },
            },
            cap_deg,
            edge_deg: 2.0,
            rotation_deg,
        })),
        zenith: Some(Box::new(Cap {
            mode: CapMode::Fill { ring_deg: 2.0 },
            cap_deg,
            edge_deg: 2.0,
            rotation_deg: 0.0,
        })),
    }
}

/// `caps` loaded by the test itself, from the paths they hold.
pub fn caps_spec(caps: &Caps) -> CapsSpec {
    CapsSpec::load(caps, |_, p| p.to_owned()).unwrap()
}

/// Luma PSNR and SSIM of frame `got` against `want` over rows
/// `rows` alone.
pub fn measure_rows(got: &VideoFrame, want: &[f64], rows: std::ops::Range<usize>) -> (f64, f64) {
    let (w, _, luma) = self::luma(got);
    let (a, b) = (
        &luma[rows.start * w..rows.end * w],
        &want[rows.start * w..rows.end * w],
    );
    let plane = |data| Plane {
        width: w,
        height: rows.len(),
        data,
    };
    (
        psnr_plane(plane(a), plane(b)).unwrap(),
        ssim_plane(plane(a), plane(b)).unwrap(),
    )
}

// Rung 4's floors (D52's blessing, as parity's): each cell's worst
// frame measured here, on lavapipe (Mesa 25.2.8) with Ubuntu 24.04's
// FFmpeg 6.1.1, libx264 0.164.3108 and libx265 3.5, the worst over its
// runs, less 3 dB of PSNR and 0.003 of SSIM, rounded down to 0.5 dB and
// to 4 places, never under PLAN's 40 dB and 0.98. Each is PSNR then
// SSIM. A cell is an export of 11.5's fixture (the still file), of its
// moving twin (`synth::project::moving_spec`'s) or of the fixture's Auto
// project, at 1080 × 1080 flat (looking 90° of yaw onto a side seam) or
// 3840 × 1920 360, every one of its 8 frames (7 where its trim takes a
// frame and a half), at High quality. Three runs of the whole suite on
// 2026-12-01 measured every cell the same to the printed digit, the
// fixture's cells as when they were blessed.

/// The fixture's Fixed project, flat, libx264. Measured: 48.03 dB,
/// 0.99676.
pub const RUNG4_FLAT_X264: (f64, f64) = (45.0, 0.9937);
/// The fixture's Fixed project, flat, libx265. Measured: 49.45 dB,
/// 0.99749.
pub const RUNG4_FLAT_X265: (f64, f64) = (46.0, 0.9944);
/// The fixture's Fixed project, 360, libx264. Measured: 48.44 dB,
/// 0.99625.
pub const RUNG4_360_X264: (f64, f64) = (45.0, 0.9932);
/// The fixture's Fixed project, 360, libx265. Measured: 49.88 dB,
/// 0.99709.
pub const RUNG4_360_X265: (f64, f64) = (46.5, 0.994);
/// The twin's Fixed project, flat, libx264, the twin turning its rig.
/// Measured: 46.80 dB, 0.99598 in each of the three runs; less 3 dB and
/// 0.003, rounded down to 0.5 dB and to 4 places, 43.5 dB and 0.9929,
/// which keep 3.30 dB and 0.00308 of margin. Its controls missed it by
/// 17.71 dB and 0.08212 (the tune dropped) to 22.37 dB and 0.16249 (both
/// lenses a frame late).
pub const RUNG4_TWIN_FLAT_X264: (f64, f64) = (43.5, 0.9929);
/// The twin's Fixed project, 360, libx265, the twin turning its rig.
/// Measured: 47.62 dB, 0.99625 in each of the three runs; less 3 dB and
/// 0.003, rounded down, 44.5 dB and 0.9932, which keep 3.12 dB and
/// 0.00305 of margin. Its controls missed it by 16.55 dB and 0.05224 (the
/// tune dropped) and 18.73 dB and 0.05698 (lens 1 a frame late).
pub const RUNG4_TWIN_360_X265: (f64, f64) = (44.5, 0.9932);
/// The fixture's Auto project, flat, libx264. Measured: 46.56 dB,
/// 0.99623.
pub const RUNG4_AUTO_FLAT_X264: (f64, f64) = (43.5, 0.9932);
/// The fixture's Auto project with a zigzag Auto track, trimmed to start
/// a frame and a half in, flat, libx264, its 7 frames. Measured: 45.54
/// dB, 0.99553.
pub const RUNG4_AUTO_HELD_FLAT_X264: (f64, f64) = (42.5, 0.9925);

/// PSNR and SSIM of each decoded frame's luma against its reference.
pub fn measure<'a>(pairs: impl Iterator<Item = (&'a VideoFrame, &'a [f64])>) -> Vec<(f64, f64)> {
    pairs
        .map(|(g, w)| {
            let (width, height, l) = luma(g);
            let a = Plane {
                width,
                height,
                data: &l,
            };
            let b = Plane {
                width,
                height,
                data: w,
            };
            (psnr_plane(a, b).unwrap(), ssim_plane(a, b).unwrap())
        })
        .collect()
}

pub fn worst(m: &[(f64, f64)]) -> (f64, f64) {
    m.iter().fold((f64::INFINITY, 1.0f64), |(p, s), &(q, t)| {
        (p.min(q), s.min(t))
    })
}

pub fn best(m: &[(f64, f64)]) -> (f64, f64) {
    m.iter()
        .fold((0.0f64, 0.0f64), |(p, s), &(q, t)| (p.max(q), s.max(t)))
}

/// What the process holds at one moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// Its threads, `/proc/self/task`'s entries.
    pub threads: usize,
    /// The devices wgpu-core holds for their users on `gpu`'s instance:
    /// each from its creation until its last handle drops.
    pub devices: usize,
    /// Its open file descriptors, `/proc/self/fd`'s entries.
    pub files: usize,
}

pub fn process_holds(gpu: &Gpu) -> Held {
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
pub fn nothing_left(before: Held, after: Held) -> Result<(), String> {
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

/// [`nothing_left`] of what the process holds now on `gpu`'s instance,
/// read again for up to a second while it holds more: the kernel takes a
/// joined thread out of `/proc/self/task` a moment after its join
/// returns. What a job leaves for good is there at the end of it.
pub fn left_behind(gpu: &Gpu, before: Held) -> Result<(), String> {
    let began = Instant::now();
    loop {
        let r = nothing_left(before, process_holds(gpu));
        if r.is_ok() || began.elapsed() > Duration::from_secs(1) {
            return r;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
