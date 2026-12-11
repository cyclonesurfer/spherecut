//! Tier 2: `spherecut frame` decoding on the hardware renders what it
//! renders decoding in software (M1 plan section 12.2, DECISIONS D30 and
//! D38): the same RGB within 1 LSB, on the machine's GPU.
//!
//! H.264 and HEVC decoding is exactly specified, so the planes are the
//! same bit for bit; what the check adds over `synth`'s decode tests is
//! the rest of the pipeline: the download (NV12 or P010 where software
//! gives yuv420p or yuv420p10le), the upload of those layouts, and the
//! render. `--decoder vaapi` and `--decoder vulkan` never fall back, so a
//! frame that wasn't decoded on the device fails the run.
//!
//! VA-API is the decoder Spherecut relies on, so its test fails wherever
//! it is set up and doesn't work. It also runs `--decoder auto`, frame's
//! default, with no `--render-node` (unless `SPHERECUT_RENDER_NODE` names
//! one): that must decode on VA-API with no fallback, on the node found
//! from the rendering adapter's PCI ids (D39), which frame's info log
//! names.
//!
//! Vulkan Video is optional (D38), and its test follows D38's rules. It
//! skips when FFmpeg has no Vulkan device on a GPU, and fails when FFmpeg
//! can't open the GPU chosen. A clip the driver turns down
//! (`hw_unsupported`) is left out; once the others match, the test skips,
//! naming each with frame's reason and the lines FFmpeg logs while it
//! tries (caught here, in-process, as D38's tests catch them). Any other
//! error fails it.
//!
//! `zero_copy_frame_matches_the_copy` runs `--zero-copy` (slice 5b)
//! against `--decoder vaapi`: the same bytes, the frame imported from
//! VA-API's DMA-BUFs in one and copied from the device in the other. It
//! skips where the GPU or its driver can't import.
//!
//! `the_check_runs_on_lavapipe_with_software_standing_in` is the Tier 1
//! run of the same check, with software in the hardware's place, and a
//! different frame, which must fail it.
//!
//! `zero_copy_pair_frame_matches_the_copy` and
//! `shared_vulkan_pair_frame_matches_the_copy` (M3.7) run the same for a
//! camera's pair: synth's `InsvSpec::small()` stitched with `--zero-copy`
//! (both lenses imported from VA-API's DMA-BUFs, or both decoded on the
//! renderer's own device and copied out, path B) against `--decoder
//! software`, byte for byte through every view, each run's wall time
//! printed. Both slots the stitch leaves are then read back in this
//! process (`StillPair::renderer`, `StillRenderer::slots`) and held to
//! each lens's frame decoded in software, a slot that differs labelled
//! against odin's GFX11 R8 signature (`gfx11_r8`, copied from the
//! playback check), before the slot check's controls run.
//! `the_pair_slot_check_runs_on_lavapipe_with_software_standing_in`,
//! `the_slot_check_labels_odins_gfx11_r8_signature` and
//! `a_swapped_slot_is_judged_before_the_controls` are their Tier 1
//! halves.
//!
//! `samples_frame_clip8_renders` is Tier 2c (M3.5): Pat's clip 8,
//! stitched by `frame --reference` on the CPU alone, so it runs wherever
//! `SPHERECUT_SAMPLES` names the samples, the cloud included.
//!
//! Run with `cargo xtask hw-test`; plain `cargo test` lists them as
//! ignored.

// Test helpers outside #[test] functions; panicking is the point here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod document;
mod gfx11_r8;
#[allow(dead_code)]
mod insv;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde_json::Value;
use spherecut_agent::still::{self, Look, Options, PairOptions, Still, Stop};
use spherecut_core::cancel::StopSource;
use spherecut_core::{FrameRate, StopToken, TimeSpec};
use spherecut_media::backend::{
    DecodeMode, Fallback, FfmpegBackend, HwKind, MediaBackend, SeekMode, VideoRequest,
};
use spherecut_media::decode::open_vulkan_device;
use spherecut_media::{HwError, MediaError, Source, capture_hw_decode_log};
use spherecut_render::compare::sample_diff;
use spherecut_render::reference::{RigDebug, RigOptions};
use spherecut_render::{AdapterChoice, Image, Pixels, ViewParams};
use spherecut_sphere::orient::Ypr;
use spherecut_synth::Pattern;
use spherecut_synth::insv::{InsvSpec, write_insv};
use spherecut_synth::media::{self, Codec, Spec};
use spherecut_testkit::control::{at_most, must_fail};
use spherecut_testkit::{samples, tier2};

use document::document;

/// The bound: one 8-bit step.
const MAX_LSB: f64 = 1.0;

/// A directory of its own, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("tier2-frame-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        TempDir(d)
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// The clips: 8-bit H.264, and 8- and 10-bit HEVC, coded as a camera
/// codes (not losslessly, which hardware decoders needn't take), 30
/// frames with a keyframe at the start only.
fn clips(dir: &Path) -> Vec<(&'static str, PathBuf)> {
    [
        ("h264", Codec::H264, 8),
        ("hevc-main", Codec::Hevc, 8),
        ("hevc-main10", Codec::Hevc, 10),
    ]
    .into_iter()
    .map(|(name, codec, bits)| {
        let spec = Spec {
            name: name.into(),
            pattern: Pattern::Grid,
            width: 1920,
            height: 960,
            rate: FrameRate::FPS_30,
            frames: 30,
            codec,
            bits,
            spherical: true,
            ..Spec::default()
        };
        (name, media::write(&spec, dir).unwrap())
    })
    .collect()
}

/// What a `frame --json` run gave: its status, its document, its stderr.
struct Ran {
    status: Option<i32>,
    doc: Value,
    stderr: String,
}

/// `spherecut frame CLIP -o OUT --json` with `args`, nothing else from the
/// environment steering it.
fn frame(clip: &Path, out: &Path, args: &[&str]) -> Ran {
    frame_logging(clip, out, args, None)
}

/// [`frame`], with `SPHERECUT_LOG` set to `log` when there is one.
fn frame_logging(clip: &Path, out: &Path, args: &[&str], log: Option<&str>) -> Ran {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_spherecut"));
    cmd.arg("frame")
        .arg(clip)
        .arg("-o")
        .arg(out)
        .args(["--json", "--overwrite"])
        .args(args)
        .env_remove("SPHERECUT_LOG")
        .env_remove("SPHERECUT_ADAPTER");
    if let Some(log) = log {
        cmd.env("SPHERECUT_LOG", log);
    }
    let o = cmd.output().unwrap();
    Ran {
        status: o.status.code(),
        doc: document(&o.stdout),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    }
}

fn unit(img: &Image) -> Vec<f64> {
    match &img.pixels {
        Pixels::Rgb8(p) => p.iter().map(|&v| f64::from(v) / 255.0).collect(),
        Pixels::Rgb16(p) => p.iter().map(|&v| f64::from(v) / 65535.0).collect(),
        Pixels::LinearF32(p) => p.iter().map(|&v| f64::from(v)).collect(),
    }
}

/// The largest difference between two PNGs, in 8-bit steps.
fn max_lsb(a: &Path, b: &Path) -> f64 {
    let load = |p: &Path| Image::from_png(&std::fs::read(p).unwrap()).unwrap();
    let (a, b) = (load(a), load(b));
    assert_eq!((a.width, a.height), (b.width, b.height));
    unit(&a)
        .iter()
        .zip(unit(&b))
        .map(|(x, y)| sample_diff(*x, y) * 255.0)
        .fold(0.0, f64::max)
}

/// The views each clip is rendered through: a magnified rectilinear view
/// and a 360° fisheye, which minifies, both at a frame past the first,
/// so that the decoder's references matter.
const VIEWS: &[&[&str]] = &[
    &[
        "--fov", "60", "--yaw", "30", "--pitch", "10", "--size", "1280x720",
    ],
    &[
        "--projection",
        "fisheye",
        "--fov",
        "360",
        "--size",
        "720x720",
    ],
];

/// Why the decoder under test didn't decode the frame: frame's code and
/// message.
struct Refused {
    code: String,
    message: String,
}

/// What [`compare`] found: the largest difference over every view, and
/// the media crate's info lines from the runs of the decoder under test
/// (which device it opened, and on which node).
struct Matched {
    lsb: f64,
    log: Vec<String>,
}

/// The `SPHERECUT_LOG` of the runs under test: the backend's info line
/// "hardware decoding with VA-API on <node>, <why that node>".
const MEDIA_INFO: &str = "spherecut_media=info";

/// Renders `clip` at `at` through every view, decoding with `decoder`,
/// which must take the decode path `path` with no fallback, and with
/// software at frame `reference_at`, on the same adapter, and returns the
/// largest difference over every view. A run of `decoder` that fails
/// with exit 3 is refused; any other failure panics.
fn compare(
    dir: &Path,
    clip: &Path,
    (decoder, path): (&[&str], &str),
    at: &str,
    reference_at: &str,
    common: &[&str],
) -> Result<Matched, Refused> {
    let mut worst: f64 = 0.0;
    let mut log = Vec::new();
    for (i, view) in VIEWS.iter().enumerate() {
        let got = dir.join(format!("got-{i}.png"));
        let want = dir.join(format!("want-{i}.png"));
        let run = |out: &Path, dec: &[&str], frame_no: &str, log: Option<&str>| {
            let mut args: Vec<&str> = view.to_vec();
            args.extend(common);
            args.extend(dec);
            args.extend(["--frame", frame_no]);
            frame_logging(clip, out, &args, log)
        };
        let r = run(&got, decoder, at, Some(MEDIA_INFO));
        if r.status == Some(3) {
            return Err(Refused {
                code: r.doc["error"]["code"].as_str().unwrap_or("").into(),
                message: r.doc["error"]["message"].as_str().unwrap_or("").into(),
            });
        }
        assert_eq!(r.status, Some(0), "{decoder:?}: {} {}", r.doc, r.stderr);
        assert_eq!(
            r.doc["result"]["decode"]["path"], path,
            "{decoder:?}: {} {}",
            r.doc, r.stderr
        );
        assert!(
            r.doc["result"]["decode"].get("fallback").is_none(),
            "{decoder:?}: {} {}",
            r.doc,
            r.stderr
        );
        log.extend(
            r.stderr
                .lines()
                .filter(|l| l.contains("hardware decoding with"))
                .map(str::to_owned),
        );
        let s = run(&want, &["--decoder", "software"], reference_at, None);
        assert_eq!(s.status, Some(0), "software: {} {}", s.doc, s.stderr);
        assert_eq!(s.doc["result"]["decode"]["path"], "software");
        assert_eq!(
            r.doc["result"]["gpu"], s.doc["result"]["gpu"],
            "rendered on two adapters"
        );
        worst = worst.max(max_lsb(&got, &want));
    }
    Ok(Matched { lsb: worst, log })
}

/// What FFmpeg logs while `kind`, on `node` as frame opens it, opens
/// `clip` and decodes its first frame, caught in this process as D38's
/// tests catch it: frame's error says what the driver refused, and these
/// lines say why ("Device does not support decoding hevc!", or the
/// profile or limits FFmpeg's Vulkan decoder checked).
fn ffmpeg_says(clip: &Path, kind: HwKind, node: Option<&Path>) -> String {
    let backend = match node {
        Some(node) => FfmpegBackend::on_render_node(node),
        None => FfmpegBackend::new(),
    };
    let req = VideoRequest {
        decode: DecodeMode::Hardware {
            kind,
            device: None,
            fallback: Fallback::Fail,
        },
        ..VideoRequest::default()
    };
    let (r, lines) = capture_hw_decode_log(|| {
        backend
            .open_video(clip, &req)
            .and_then(|mut d| d.next_frame(&StopToken::never()))
            .map(drop)
    });
    let here = match r {
        Ok(()) => "here it decoded".to_owned(),
        Err(e) => format!("here: {e}"),
    };
    if lines.is_empty() {
        format!("FFmpeg logged nothing; {here}")
    } else {
        format!("FFmpeg: {}; {here}", lines.join(" "))
    }
}

/// FFmpeg's Vulkan device, as frame opens it for `--decoder vulkan` on
/// `node` (D38), named; a skip when FFmpeg has none on a GPU (no Vulkan,
/// or only devices that run on the CPU). Opening the GPU chosen and
/// failing, or FFmpeg opening another device in its place, fails the
/// test, as D38 has it, so a broken device is never a skip.
fn vulkan_gpu(node: Option<&Path>) -> String {
    match open_vulkan_device(node) {
        Ok(c) if c.used.is_cpu() => tier2::skip(format!(
            "no GPU for Vulkan Video: FFmpeg's Vulkan device is {c}"
        )),
        Ok(c) => {
            eprintln!("Vulkan device: {c}");
            c.to_string()
        }
        Err(
            e @ MediaError::Hardware {
                reason: HwError::Vulkan(_),
                ..
            },
        ) => panic!("FFmpeg's Vulkan device on a GPU is broken: {e}"),
        Err(e) => tier2::skip(format!("no Vulkan device for FFmpeg: {e}")),
    }
}

/// The adapter and render node a Tier 2 run uses: the machine's GPU
/// (`auto`, never lavapipe), and VA-API's node when there is one.
fn hardware_args(node: &Option<String>) -> Vec<&str> {
    let mut args = vec!["--adapter", "auto"];
    if let Some(n) = node {
        args.extend(["--render-node", n.as_str()]);
    }
    args
}

/// The GPU `auto` picks must not be a CPU: these tests are about a
/// GPU's decode and render. Asked before the clips are made, so that a
/// machine without one skips at once.
fn require_gpu(dir: &Path, common: &[&str]) {
    let spec = Spec {
        name: "tiny".into(),
        width: 64,
        height: 32,
        frames: 1,
        spherical: true,
        ..Spec::default()
    };
    let clip = media::write(&spec, dir).unwrap();
    let mut args = common.to_vec();
    args.extend(["--decoder", "software", "--size", "64x32"]);
    let r = frame(&clip, &dir.join("tiny.png"), &args);
    assert_eq!(r.status, Some(0), "{} {}", r.doc, r.stderr);
    if r.doc["result"]["gpu"]["device_type"] == "cpu" {
        tier2::skip(format!(
            "the only adapter is a CPU: {}",
            r.doc["result"]["gpu"]["name"]
        ));
    }
}

#[test]
#[ignore = "tier2: needs a VA-API GPU"]
fn vaapi_render_matches_software() {
    let node = tier2::require_render_node();
    let node_arg = Some(node.to_string_lossy().into_owned());
    let dir = TempDir::new("vaapi");
    let common = hardware_args(&node_arg);
    require_gpu(&dir, &common);
    let clips = clips(&dir);
    for (name, clip) in &clips {
        let vaapi = (&["--decoder", "vaapi"][..], "vaapi");
        match compare(&dir, clip, vaapi, "17", "17", &common) {
            Ok(m) => {
                eprintln!(
                    "{name}: VA-API against software, at most {} LSB ({})",
                    m.lsb,
                    m.log.first().map_or("", String::as_str)
                );
                assert!(m.lsb <= MAX_LSB, "{name}: {} LSB apart", m.lsb);
            }
            Err(r) => panic!(
                "{name}: VA-API refused it ({}): {} ({}) (run `spherecut doctor` for the fix)",
                r.code,
                r.message,
                ffmpeg_says(clip, HwKind::VaApi, Some(node.as_path()))
            ),
        }
    }
    // `auto`, frame's default (D39): VA-API on the node of the GPU that
    // renders, found from the adapter's PCI ids, so no --render-node
    // unless SPHERECUT_RENDER_NODE names one.
    let given = std::env::var_os("SPHERECUT_RENDER_NODE")
        .filter(|n| !n.is_empty())
        .map(|n| n.to_string_lossy().into_owned());
    let auto_common = hardware_args(&given);
    for (name, clip) in &clips {
        let auto = (&["--decoder", "auto"][..], "vaapi");
        let m = compare(&dir, clip, auto, "17", "17", &auto_common)
            .unwrap_or_else(|r| panic!("{name}: auto: {} ({})", r.message, r.code));
        assert!(m.lsb <= MAX_LSB, "{name}: auto: {} LSB apart", m.lsb);
        assert!(!m.log.is_empty(), "{name}: auto named no VA-API device");
        for line in &m.log {
            assert!(
                line.contains("hardware decoding with VA-API on "),
                "{name}: auto: {line}"
            );
            // The node of the GPU that renders, not renderD128 by default.
            if given.is_none() {
                assert!(
                    line.contains(", the GPU at PCI ")
                        || line.contains(", the first GPU with PCI ids "),
                    "{name}: auto's node isn't the rendering GPU's: {line}"
                );
            }
        }
        eprintln!(
            "{name}: auto against software, at most {} LSB ({})",
            m.lsb, m.log[0]
        );
    }
}

#[test]
#[ignore = "tier2: needs Vulkan Video decode (optional path)"]
fn vulkan_render_matches_software() {
    tier2::require_hw_run();
    let node = tier2::render_node();
    let node_arg = node.as_ref().map(|n| n.to_string_lossy().into_owned());
    let dir = TempDir::new("vulkan");
    let common = hardware_args(&node_arg);
    require_gpu(&dir, &common);
    let device = vulkan_gpu(node.as_deref());
    let clips = clips(&dir);
    let mut refused = Vec::new();
    let mut compared = 0;
    for (name, clip) in &clips {
        let vulkan = (&["--decoder", "vulkan"][..], "vulkan");
        match compare(&dir, clip, vulkan, "17", "17", &common) {
            Ok(m) => {
                eprintln!(
                    "{name}: Vulkan Video against software, at most {} LSB",
                    m.lsb
                );
                assert!(m.lsb <= MAX_LSB, "{name}: {} LSB apart", m.lsb);
                compared += 1;
            }
            // The driver turned the stream down: the optional path can't
            // decode this format here.
            Err(r) if r.code == "hw_unsupported" => refused.push(format!(
                "{name} 1920x960: {} ({})",
                r.message,
                ffmpeg_says(clip, HwKind::Vulkan, node.as_deref())
            )),
            // Anything else fails, hw_unavailable included: vulkan_gpu
            // opened a device on a GPU, so frame must open it too.
            Err(r) => panic!(
                "{name}: on {device}: {} ({}) ({})",
                r.message,
                r.code,
                ffmpeg_says(clip, HwKind::Vulkan, node.as_deref())
            ),
        }
    }
    // Never a pass with a clip left out.
    if !refused.is_empty() {
        tier2::skip(format!(
            "Vulkan Video can't decode {} of {} clips on {device}: {}{}",
            refused.len(),
            clips.len(),
            refused.join("; "),
            if compared > 0 {
                format!("; the other {compared} match software")
            } else {
                String::new()
            }
        ));
    }
}

/// `frame --zero-copy` (slice 5b) renders what `--decoder vaapi` does,
/// byte for byte, through every view: the frame imported from VA-API's
/// DMA-BUFs and the frame copied from the device are the same picture,
/// and the JSON says which way each came. Skips, with frame's reason,
/// where the GPU, its driver or VA-API turn zero copy down; never a pass
/// with a clip left out.
#[test]
#[ignore = "tier2: needs a VA-API GPU that imports DMA-BUFs"]
fn zero_copy_frame_matches_the_copy() {
    let node = tier2::require_render_node();
    let node_arg = Some(node.to_string_lossy().into_owned());
    zero_copy_against_copy(&node_arg, "vaapi", &["--zero-copy"], "drm_prime");
}

/// `frame --zero-copy --decoder vulkan` (slice 5b's path B) renders what
/// `--decoder vulkan` does, byte for byte, through every view: the frame
/// Vulkan Video decoded on the renderer's own device and copied out there
/// and the frame FFmpeg downloaded are the same picture. Skips, with
/// frame's reason, where the device can't be shared, FFmpeg won't decode
/// on it or the copier refuses a frame; never a pass with a clip left
/// out.
#[test]
#[ignore = "tier2: needs Vulkan Video decode (optional path)"]
fn shared_vulkan_frame_matches_the_copy() {
    tier2::require_hw_run();
    let node = tier2::render_node();
    let node_arg = node.as_ref().map(|n| n.to_string_lossy().into_owned());
    vulkan_gpu(node.as_deref());
    zero_copy_against_copy(
        &node_arg,
        "vulkan",
        &["--zero-copy", "--decoder", "vulkan"],
        "vulkan",
    );
}

/// `frame --zero-copy` of synth's `InsvSpec::small()` under VA-API
/// stitches what a software decode does, byte for byte, through every
/// view, both lenses imported from VA-API's DMA-BUFs (rung 7, strict);
/// both slots hold their lens's frame, read back in this process. Skips,
/// with frame's reason, where the GPU or its driver can't import or the
/// driver turns the lossless stream down.
#[test]
#[ignore = "tier2: needs a VA-API GPU that imports DMA-BUFs"]
fn zero_copy_pair_frame_matches_the_copy() {
    let node = tier2::require_render_node();
    let opts = Options {
        decoder: still::Decoder::Vaapi,
        render_node: Some(node.clone()),
        zero_copy: true,
        ..Options::default()
    };
    pair_zero_copy_against_software(Some(&node), &opts, &["--zero-copy"], ("vaapi", "drm_prime"));
}

/// `frame --zero-copy --decoder vulkan` of synth's `InsvSpec::small()`
/// stitches what a software decode does, byte for byte, through every
/// view, both lenses decoded by Vulkan Video on the renderer's own device
/// and copied out there (path B, rung 7, strict); both slots hold their
/// lens's frame, read back in this process. Skips as
/// `shared_vulkan_frame_matches_the_copy` does.
#[test]
#[ignore = "tier2: needs Vulkan Video decode (optional path)"]
fn shared_vulkan_pair_frame_matches_the_copy() {
    tier2::require_hw_run();
    let node = tier2::render_node();
    vulkan_gpu(node.as_deref());
    let opts = Options {
        decoder: still::Decoder::Vulkan,
        render_node: node.clone(),
        zero_copy: true,
        ..Options::default()
    };
    pair_zero_copy_against_software(
        node.as_deref(),
        &opts,
        &["--zero-copy", "--decoder", "vulkan"],
        ("vulkan", "vulkan"),
    );
}

/// `--geometry`'s value for the geometry the pair runs stitch
/// `InsvSpec::small()` under, the one it planted: `file=` of its JSON,
/// written into `dir`. It is synth's planted conventions through the
/// boundary, value by value, and never the table's row read with
/// another binding: M3.6's fit moved the X5's row off the composition
/// synth plants. The runs stitch infinitely far.
fn pair_geometry(dir: &Path) -> String {
    let planted = spherecut_boundary::geometry(
        &InsvSpec::small().calib,
        spherecut_synth::lens::Generation::V3,
    );
    let path = dir.join("planted.json");
    std::fs::write(&path, serde_json::to_vec(&planted).unwrap()).unwrap();
    format!("file={}", path.to_str().unwrap())
}

/// The pair's frame the runs show: past the first, so that the decoder's
/// references matter.
const PAIR_FRAME: u64 = 17;

/// Whether a run of `frame` under test was turned down for a reason the
/// machine gives, not the build: zero copy refused (`import_failed`), or
/// the driver turning the lossless stream down (`hw_unsupported`).
fn pair_refused(r: &Ran) -> Option<String> {
    let code = r.doc["error"]["code"].as_str().unwrap_or("");
    (r.status == Some(3) && matches!(code, "import_failed" | "hw_unsupported")).then(|| {
        format!(
            "{code}: {}",
            r.doc["error"]["message"].as_str().unwrap_or("")
        )
    })
}

/// `InsvSpec::small()`'s frame [`PAIR_FRAME`] through every view, with
/// `zero_copy`'s flags and with `--decoder software`, under
/// [`pair_geometry`]: 0 LSB apart, the first's JSON saying it was decoded
/// on `decoder` and took `transfer`, the second's that it was decoded in
/// software, each run's wall time printed. Then both slots after the same
/// stitch in this process under `opts` ([`pair_slots`]), each held to its
/// lens's frame decoded in software, a slot that differs labelled against
/// odin's GFX11 R8 signature, that verdict given before the slot check's
/// controls ([`judge_pair`]). The control: the zero-copy run under the
/// planted geometry read with binding=reversed isn't the software truth.
fn pair_zero_copy_against_software(
    node: Option<&Path>,
    opts: &Options,
    zero_copy: &[&str],
    (decoder, transfer): (&str, &str),
) {
    let node_arg = node.map(|n| n.to_string_lossy().into_owned());
    let dir = TempDir::new(&format!("pair-{decoder}"));
    let common = hardware_args(&node_arg);
    require_gpu(&dir, &common);
    let began = Instant::now();
    let file = write_insv(&InsvSpec::small(), &dir).unwrap().master;
    eprintln!(
        "InsvSpec::small(): written in {:.2} s",
        began.elapsed().as_secs_f64()
    );
    let at = PAIR_FRAME.to_string();
    let planted = pair_geometry(&dir);
    let planted = ["--geometry", planted.as_str(), "--stitch-distance", "inf"];
    let run = |out: &Path, view: &[&str], geometry: &[&str], extra: &[&str]| {
        let mut args: Vec<&str> = view.to_vec();
        args.extend(&common);
        args.extend(geometry);
        args.extend(extra);
        args.extend(["--frame", at.as_str()]);
        let began = Instant::now();
        let r = frame(&file, out, &args);
        (r, began.elapsed().as_secs_f64())
    };
    let mut lsb = Vec::new();
    for (i, view) in VIEWS.iter().enumerate() {
        let got = dir.join(format!("zero-copy-{i}.png"));
        let want = dir.join(format!("software-{i}.png"));
        let (z, z_s) = run(&got, view, &planted, zero_copy);
        if let Some(why) = pair_refused(&z) {
            tier2::skip(format!("InsvSpec::small() under {zero_copy:?}: {why}"));
        }
        assert_eq!(z.status, Some(0), "{} {}", z.doc, z.stderr);
        let r = &z.doc["result"];
        assert_eq!(
            r["decode"],
            serde_json::json!({"path": decoder, "transfer": transfer}),
            "{r}"
        );
        assert_eq!(r["renderer"], "gpu", "{r}");
        let (s, s_s) = run(&want, view, &planted, &["--decoder", "software"]);
        assert_eq!(s.status, Some(0), "software: {} {}", s.doc, s.stderr);
        let truth = &s.doc["result"];
        assert_eq!(truth["decode"]["path"], "software", "{truth}");
        assert_eq!(r["gpu"], truth["gpu"], "rendered on two adapters");
        assert_eq!(
            r["stitch"]["lenses"], truth["stitch"]["lenses"],
            "the lenses' frames"
        );
        let apart = max_lsb(&got, &want);
        eprintln!(
            "view {i}: frame {zero_copy:?} {z_s:.2} s ({}), --decoder software {s_s:.2} s ({}), \
             {apart} LSB apart",
            r["decode"], truth["decode"]
        );
        lsb.push(apart);
    }
    let slots = match pair_slots(&file, PAIR_FRAME, &AdapterChoice::Auto, opts) {
        Ok(s) => s,
        Err(f) if matches!(f.code, "import_failed" | "hw_unsupported") => tier2::skip(format!(
            "InsvSpec::small() in process: {}: {}",
            f.code, f.message
        )),
        Err(f) => panic!("InsvSpec::small() in process: {}: {}", f.code, f.message),
    };
    for (t, info) in slots.decode.iter().enumerate() {
        assert_eq!(
            *info,
            serde_json::json!({"path": decoder, "transfer": transfer}),
            "lens {t} in process"
        );
    }
    eprintln!("slots read in process in {:.2} s", slots.took);
    judge_pair(&lsb, slots);
    // The control: binding=reversed, under zero copy, isn't the truth.
    let reversed = dir.join("reversed.png");
    // The key goes over the file's geometry.
    let geometry = format!("{},binding=reversed", planted[1]);
    let geometry = ["--geometry", geometry.as_str(), "--stitch-distance", "inf"];
    let (r, _) = run(&reversed, VIEWS[0], &geometry, zero_copy);
    assert_eq!(r.status, Some(0), "{} {}", r.doc, r.stderr);
    let apart = must_fail(
        "binding=reversed under zero copy against the software truth",
        at_most(max_lsb(&reversed, &dir.join("software-0.png")), 0.0),
    );
    eprintln!("binding=reversed under zero copy: {apart} LSB from the software truth");
    eprintln!("InsvSpec::small(): zero copy byte-identical to software through every view");
}

/// The pair runs' verdict and the slot check's controls: `lsb`, each
/// view's distance from the software truth, all 0, and both of `slots`'
/// slots holding their lens's frame, or a panic naming each view's LSB
/// and each slot that differs, labelled against odin's GFX11 R8
/// signature; then the controls, lens 0's slot against lens 1's frame
/// and against its next frame, which judge the slot check alone.
fn judge_pair(lsb: &[f64], slots: PairSlots) {
    let wrong: Vec<String> = slots
        .held
        .iter()
        .enumerate()
        .filter_map(|(t, h)| {
            h.as_ref()
                .err()
                .map(|why| format!("lens {t}'s slot: {why}"))
        })
        .collect();
    assert!(
        lsb.iter().all(|&l| l == 0.0) && wrong.is_empty(),
        "zero copy against software, by view: {lsb:?} LSB; {}",
        if wrong.is_empty() {
            "both slots hold their lens's frame, so the stitch drew the right bytes wrong".into()
        } else {
            wrong.join("; ")
        }
    );
    must_fail("lens 0's slot against lens 1's frame", slots.crossed);
    must_fail("lens 0's slot against its next frame", slots.stale);
}

/// What `f` panicked with, or `None` if it returned.
fn panic_message(f: impl FnOnce() + std::panic::UnwindSafe) -> Option<String> {
    std::panic::catch_unwind(f).err().map(|e| {
        e.downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default()
    })
}

/// That `judge_pair` of `lsb` and `slots` panicked with the labelled
/// verdict, naming lens 0's slot and why it differs.
fn verdict_names_lens_0(lsb: &[f64], slots: PairSlots) -> Result<(), String> {
    let lsb = lsb.to_vec();
    match panic_message(move || judge_pair(&lsb, slots)) {
        Some(m)
            if m.starts_with("zero copy against software, by view: ")
                && m.contains("lens 0's slot: Y: ") =>
        {
            Ok(())
        }
        Some(m) => Err(format!("panicked otherwise: {m}")),
        None => Err("no verdict".into()),
    }
}

/// The pair runs' verdict comes before the slot check's controls (the
/// M3.7 review's N11), in Tier 1 with the slot reads stubbed: when lens
/// 0's slot holds lens 1's frame, the swap the check is for, lens 0's
/// slot differs from its own frame and `crossed` holds, and `judge_pair`
/// reports the labelled verdict, `lens 0's slot: ...`, not a control that
/// stopped failing. Control: slots that hold their frames, 0 LSB through
/// every view, give no verdict.
#[test]
fn a_swapped_slot_is_judged_before_the_controls() {
    let slots = |swapped: bool| PairSlots {
        held: [
            if swapped {
                Err("Y: 4096 samples differ, off odin's GFX11 R8 signature".into())
            } else {
                Ok(())
            },
            Ok(()),
        ],
        crossed: if swapped {
            Ok(())
        } else {
            Err("Y: 4096 samples differ".into())
        },
        stale: Err("Y: 4096 samples differ".into()),
        decode: [Value::Null, Value::Null],
        took: 0.0,
    };
    let lsb = [0.0; VIEWS.len()];
    verdict_names_lens_0(&lsb, slots(true)).unwrap();
    must_fail(
        "slots that hold their frames",
        verdict_names_lens_0(&lsb, slots(false)),
    );
}

/// What [`pair_slots`] read back: each lens's slot held to its frame
/// decoded in software ([`gfx11_r8::slot_holds`]); the controls, lens 0's
/// slot held to lens 1's frame and to its own lens's next frame (the
/// corner codes tell both apart); each lens's decode as the JSON names
/// it; and the seconds the opens, stitch and reads took.
struct PairSlots {
    held: [Result<(), String>; 2],
    crossed: Result<(), String>,
    stale: Result<(), String>,
    decode: [Value; 2],
    took: f64,
}

/// `file`'s frame `at` stitched in this process on `adapter` under `opts`
/// (one equirect view, 256 × 128), and both slots the stitch left
/// (`StillPair::renderer`, `StillRenderer::slots`) read back, each held to
/// its lens's frame `at` decoded in software, on no GPU; and lens 0's
/// slot held to lens 1's frame and to lens 0's frame `at + 1`, the
/// controls. A failure to open or stitch is frame's.
fn pair_slots(
    file: &Path,
    at: u64,
    adapter: &AdapterChoice,
    opts: &Options,
) -> Result<PairSlots, still::Failure> {
    let began = Instant::now();
    let src = Source::path(file);
    let stop = Stop::of(&StopSource::new());
    let report = still::probe_report(src, &stop)?;
    let mut warnings = Vec::new();
    let when = TimeSpec::Frame(at);
    let software = Options {
        decoder: still::Decoder::Software,
        ..Options::default()
    };
    let mut truth = Still::open_pair(
        src,
        &report,
        None,
        &software,
        &PairOptions::default(),
        &stop,
        &mut warnings,
    )?;
    let next = truth.seek(TimeSpec::Frame(at + 1), SeekMode::Exact, &mut warnings)?;
    let next = gfx11_r8::yuv_of(next.frames[0].as_ref()).unwrap();
    let truth = truth.seek(when, SeekMode::Exact, &mut warnings)?;
    let want = truth
        .frames
        .each_ref()
        .map(|f| gfx11_r8::yuv_of(f.as_ref()).unwrap());
    let gpu = still::gpu(adapter, opts)?;
    still::check_gpu(&gpu, opts)?;
    let mut pair = Still::open_pair(
        src,
        &report,
        Some(&gpu),
        opts,
        &PairOptions::default(),
        &stop,
        &mut warnings,
    )?;
    let decoded = pair.seek(when, SeekMode::Exact, &mut warnings)?;
    for t in 0..2 {
        assert_eq!(decoded.frames[t].pts, truth.frames[t].pts, "lens {t}'s pts");
    }
    let turn = Ypr::from_degrees(0.0, 0.0, 0.0).to_quat();
    pair.render(
        &decoded,
        &[ViewParams::equirect(turn)],
        (256, 128),
        Look::default(),
    )?;
    let slots = pair
        .renderer()
        .expect("a renderer after a stitch on the GPU")
        .slots();
    let read = |t: usize| {
        slots[t]
            .ok_or_else(|| format!("no slot for lens {t}"))
            .and_then(|s| gfx11_r8::read_planes(&gpu, s))
    };
    let got = [read(0), read(1)];
    let held_to = |t: usize, frame: &gfx11_r8::Yuv| {
        got[t]
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|g| gfx11_r8::slot_holds(g, frame))
    };
    let decode = [0, 1]
        .map(|t| serde_json::to_value(pair.lens(t).frame_decode_info(&decoded.frames[t])).unwrap());
    Ok(PairSlots {
        held: [held_to(0, &want[0]), held_to(1, &want[1])],
        crossed: held_to(0, &want[1]),
        stale: held_to(0, &next),
        decode,
        took: began.elapsed().as_secs_f64(),
    })
}

/// The pair's slot check in Tier 1, on lavapipe, with a software decode
/// standing in for the hardware: after a stitch of the CLI's 2 × 128²
/// master (`tests/insv/mod.rs`) on the CPU's adapter, both slots hold
/// their lens's frame as the software decode on no GPU gives it. The
/// controls: lens 0's slot against lens 1's frame fails the check, and so
/// does lens 0's slot against its own lens's next frame, which a decoder
/// that lost its place would give (the corner codes tell both apart).
#[test]
fn the_pair_slot_check_runs_on_lavapipe_with_software_standing_in() {
    let began = Instant::now();
    let dir = TempDir::new("pair-stand-in");
    let file = insv::master(&dir, insv::MASTER, None).path;
    let software = Options {
        decoder: still::Decoder::Software,
        ..Options::default()
    };
    let slots = pair_slots(&file, 3, &AdapterChoice::Cpu, &software)
        .unwrap_or_else(|f| panic!("{}: {}", f.code, f.message));
    for (t, held) in slots.held.iter().enumerate() {
        if let Err(why) = held {
            panic!("lens {t}'s slot: {why}");
        }
        assert_eq!(slots.decode[t]["path"], "software", "lens {t}");
    }
    for (name, control) in [
        ("lens 0's slot against lens 1's frame", slots.crossed),
        ("lens 0's slot against its next frame", slots.stale),
    ] {
        let why = must_fail(name, control);
        assert!(why.starts_with("Y: "), "{name}: {why}");
        assert!(why.contains("odin's GFX11 R8 signature"), "{name}: {why}");
    }
    eprintln!(
        "the_pair_slot_check_runs_on_lavapipe_with_software_standing_in: {:.2} s",
        began.elapsed().as_secs_f64()
    );
}

/// The slot check's label, as odin's GFX11 R8 signature has it
/// ([`gfx11_r8`], copied from the playback check): a slot whose Y differs
/// in one cell's 4×2 block at x%8 4..7, y%4 2..3, U and V right, is on
/// it; the same samples with U wrong too, Y wrong in the cell's left
/// half, or Y wrong in more than [`gfx11_r8::CELLS`] cells, are off it,
/// each saying why. A slot that is right is `Ok`; one of another shape
/// says so.
#[test]
fn the_slot_check_labels_odins_gfx11_r8_signature() {
    use gfx11_r8::{CELLS, Plane, slot_holds};
    let (width, height) = (64u32, 16u32);
    let noise = |seed: u32, (w, h): (u32, u32)| Plane {
        width: w,
        height: h,
        samples: (0..w * h)
            .map(|i| ((i ^ seed.wrapping_mul(0x9e37_79b9)).wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect(),
    };
    let chroma = (width / 2, height / 2);
    let want = [
        noise(1, (width, height)),
        noise(2, chroma),
        noise(3, chroma),
    ];
    // `want` with Y's samples in `xs` × `ys` flipped.
    let flip = |xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| {
        let mut slot = want.clone();
        for y in ys {
            for x in xs.clone() {
                slot[0].samples[(y * width + x) as usize] ^= 0x5a;
            }
        }
        slot
    };
    assert_eq!(slot_holds(&want, &want), Ok(()));
    let on = slot_holds(&flip(12..16, 6..8), &want).unwrap_err();
    assert!(
        on.contains(
            "on odin's GFX11 R8 signature: the 4x2 at x%8 4..7, y%4 2..3 of the 8x4 cell at x 8 y 4"
        ),
        "{on}"
    );
    assert!(on.starts_with("Y: 8 samples differ"), "{on}");
    let mut chroma_too = flip(12..16, 6..8);
    chroma_too[1].samples[0] ^= 1;
    let off = |slot: &gfx11_r8::Yuv, why: &str| {
        let said = slot_holds(slot, &want).unwrap_err();
        assert!(
            said.contains("off odin's GFX11 R8 signature") && said.contains(why),
            "{said}"
        );
    };
    off(&chroma_too, "U differs");
    off(&flip(8..12, 4..8), "its left half alone");
    // Every cell of two rows of cells: 16 cells of 8 × 4 in 64 × 8.
    let cells = (width / 8 * 2) as usize;
    assert!(cells == CELLS, "the plane's two rows of cells are CELLS");
    off(
        &flip(0..width, 0..12),
        "more than the 16 the signature allows",
    );
    let small = [noise(1, (8, 8)), noise(2, (4, 4)), noise(3, (4, 4))];
    let shape = slot_holds(&small, &want).unwrap_err();
    assert!(shape.starts_with("planes of 8x8, 4x4, 4x4"), "{shape}");
    must_fail(
        "Y's left half on the signature",
        slot_holds(&flip(8..12, 4..8), &want)
            .unwrap_err()
            .contains("on odin's"),
    );
}

/// doctor plans a device for path B as the renderer opens it: on the
/// machine's GPU (`auto`), doctor's `shared_decode` for it and whether
/// `Gpu::headless_shared` shared its device agree, and where they can't
/// share, they give the same reason. Neither is checked on lavapipe here
/// but the refusal (doctor.rs); this is the GPU's queue families and
/// video extensions, read by doctor through FFmpeg's instance.
#[test]
#[ignore = "tier2: needs a GPU"]
fn doctor_and_the_renderer_agree_on_sharing() {
    tier2::require_hw_run();
    let gpu = match spherecut_render::Gpu::headless_shared(&spherecut_render::AdapterChoice::Auto) {
        Ok(g) if !g.caps.is_cpu => g,
        Ok(g) => tier2::skip(format!("no GPU: the adapter is {}", g.caps.info.name)),
        Err(e) => tier2::skip(format!("no GPU: {e}")),
    };
    let info = &gpu.caps.info;
    let out = Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .args(["doctor", "--json"])
        .env_remove("SPHERECUT_LOG")
        .output()
        .unwrap();
    let doc = document(&out.stdout);
    let devices = doc["result"]["vulkan_devices"].as_array().unwrap();
    let id = |n: u32| format!("{n:#06x}");
    let Some(d) = devices.iter().find(|d| {
        d["vendor_id"] == id(info.vendor)
            && d["device_id"] == id(info.device)
            && d["name"] == info.name
    }) else {
        panic!(
            "doctor doesn't list the renderer's {} ({:#06x}:{:#06x}): {devices:#?}",
            info.name, info.vendor, info.device
        );
    };
    eprintln!(
        "{}: doctor {d}, renderer {:?}",
        info.name,
        gpu.shared_video().map(|_| ())
    );
    match gpu.shared_video() {
        Ok(_) => assert_eq!(d["shared_decode"], true, "{d:#}"),
        Err(why) => {
            assert_eq!(d["shared_decode"], false, "{d:#}");
            assert_eq!(d["shared_decode_reason"], why, "{d:#}");
        }
    }
}

/// Each clip's frame through every view with `zero_copy` and with
/// `--decoder decoder`, 0 LSB apart, the first's JSON saying it took
/// `transfer` and the second's that it was downloaded; a skip with
/// frame's reasons when zero copy was refused for a clip.
fn zero_copy_against_copy(
    node_arg: &Option<String>,
    decoder: &str,
    zero_copy: &[&str],
    transfer: &str,
) {
    let dir = TempDir::new("zero-copy");
    let common = hardware_args(node_arg);
    require_gpu(&dir, &common);
    let mut refused = Vec::new();
    'clips: for (name, clip) in &clips(&dir) {
        let mut worst: f64 = 0.0;
        for (i, view) in VIEWS.iter().enumerate() {
            let run = |out: &Path, extra: &[&str]| {
                let mut args: Vec<&str> = view.to_vec();
                args.extend(&common);
                args.extend(extra);
                args.extend(["--frame", "17"]);
                frame(clip, out, &args)
            };
            let got = dir.join(format!("zero-copy-{i}.png"));
            let want = dir.join(format!("copy-{i}.png"));
            let z = run(&got, zero_copy);
            if z.status == Some(3) && z.doc["error"]["code"] == "import_failed" {
                refused.push(format!(
                    "{name}: {}",
                    z.doc["error"]["message"].as_str().unwrap_or("")
                ));
                continue 'clips;
            }
            assert_eq!(z.status, Some(0), "{name}: {} {}", z.doc, z.stderr);
            assert_eq!(
                z.doc["result"]["decode"],
                serde_json::json!({"path": decoder, "transfer": transfer}),
                "{name}"
            );
            let c = run(&want, &["--decoder", decoder]);
            assert_eq!(c.status, Some(0), "{name}: {} {}", c.doc, c.stderr);
            assert_eq!(
                c.doc["result"]["decode"]["transfer"], "downloaded",
                "{name}"
            );
            assert_eq!(
                z.doc["result"]["gpu"], c.doc["result"]["gpu"],
                "rendered on two adapters"
            );
            worst = worst.max(max_lsb(&got, &want));
        }
        assert_eq!(worst, 0.0, "{name}: zero copy is {worst} LSB from the copy");
        eprintln!("{name}: zero copy byte-identical to the copy");
    }
    if !refused.is_empty() {
        tier2::skip(format!("zero copy refused: {}", refused.join("; ")));
    }
}

/// The same check in Tier 1, on lavapipe, with software standing in for
/// the hardware: the same frame through the same pipeline is 0 LSB
/// apart, and the next frame, which a decoder that lost its place would
/// give, is far outside the bound.
#[test]
fn the_check_runs_on_lavapipe_with_software_standing_in() {
    let dir = TempDir::new("stand-in");
    let spec = Spec {
        name: "stand-in".into(),
        pattern: Pattern::Grid,
        width: 512,
        height: 256,
        rate: FrameRate::FPS_30,
        frames: 30,
        codec: Codec::Hevc,
        bits: 10,
        spherical: true,
        ..Spec::default()
    };
    let clip = media::write(&spec, &dir).unwrap();
    let common = ["--adapter", "cpu"];
    let software = (&["--decoder", "software"][..], "software");
    let same = compare(&dir, &clip, software, "17", "17", &common)
        .unwrap_or_else(|r| panic!("{} ({})", r.message, r.code))
        .lsb;
    assert!(same <= MAX_LSB, "{same}");
    assert_eq!(same, 0.0);
    let off = compare(&dir, &clip, software, "18", "17", &common)
        .unwrap_or_else(|r| panic!("{} ({})", r.message, r.code))
        .lsb;
    assert!(
        off > 10.0 * MAX_LSB,
        "the next frame is only {off} LSB away"
    );
}

/// The darkest mean luma, from 0 to 1, that either lens's side of a
/// stitched clip 8 may show: the scene is a lit carport and garden, and
/// a side that only a mask's edge reaches is black.
const CLIP8_FLOOR: f64 = 0.2;

/// Rec. 709 luma of `img`'s pixel `i`, from 0 to 1, on the stored values
/// as `look`'s labels read them.
fn luma(img: &Image, i: usize) -> f64 {
    let Pixels::Rgb8(p) = &img.pixels else {
        panic!("an 8-bit PNG was expected")
    };
    let [r, g, b] = [p[3 * i], p[3 * i + 1], p[3 * i + 2]].map(f64::from);
    (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0
}

/// Clip 8's rule: over the pixels where `weights` (`--seam weights` of
/// the same view) is redder than blue, calibration block 0's side, and
/// over those where it is bluer, block 1's, `stitched`'s mean luma is
/// above [`CLIP8_FLOOR`]: each lens fills its own side with the scene.
/// The two means, as found.
fn both_sides_lit(stitched: &Image, weights: &Image) -> Result<[f64; 2], String> {
    if (stitched.width, stitched.height) != (weights.width, weights.height) {
        return Err("the pictures' sizes differ".into());
    }
    let Pixels::Rgb8(w) = &weights.pixels else {
        return Err("--seam weights wasn't an 8-bit PNG".into());
    };
    let mut sums = [(0.0, 0usize); 2];
    for (i, px) in w.as_chunks::<3>().0.iter().enumerate() {
        let side = match px[0].cmp(&px[2]) {
            std::cmp::Ordering::Greater => 0,
            std::cmp::Ordering::Less => 1,
            std::cmp::Ordering::Equal => continue,
        };
        sums[side].0 += luma(stitched, i);
        sums[side].1 += 1;
    }
    let mut means = [0.0; 2];
    for (b, (sum, n)) in sums.into_iter().enumerate() {
        if n == 0 {
            return Err(format!("--seam weights paints no pixel of block {b}"));
        }
        means[b] = sum / n as f64;
    }
    if means.iter().all(|&m| m > CLIP8_FLOOR) {
        Ok(means)
    } else {
        Err(format!(
            "the sides' mean luma is {:.3} (block 0) and {:.3} (block 1), and the floor {CLIP8_FLOOR}",
            means[0], means[1]
        ))
    }
}

/// Tier 2c: `spherecut frame --reference` of clip 8 (`tripod_seam`,
/// take 008) renders, stitched with the file's calibration and the
/// `Known` geometry (M3 plan 22.1's M3.5 row): the whole sphere at
/// 1024 × 512 at 1 s, both lenses at one pts, under the X5's provisional
/// geometry; and over each lens's side, as `--seam weights` paints it,
/// the picture is lit ([`both_sides_lit`]). The control: the library's
/// render of the same pair with `RigDebug::Lens0`, block 0's lens alone,
/// fails that check. The three renders run one after another, each a
/// 3840² pair decoded in software and made ready on the CPU, so that
/// the peak is one pair's.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_frame_clip8_renders() {
    let started = Instant::now();
    tier2::require_samples_cpu();
    let clip8 = samples::role("tripod_seam");
    let dir = TempDir::new("clip8");
    let (size, time) = ((1024, 512), "1");
    let common = [
        "--reference",
        "--projection",
        "equirect",
        "--size",
        "1024x512",
        "--time",
        time,
    ];
    let load = |p: &Path| Image::from_png(&std::fs::read(p).unwrap()).unwrap();

    let out = dir.join("stitched.png");
    let ran = frame(&clip8, &out, &common);
    assert_eq!(ran.status, Some(0), "{} {}", ran.doc, ran.stderr);
    let r = &ran.doc["result"];
    assert_eq!(r["renderer"], "reference", "{r}");
    assert_eq!(r["stitch"]["geometry"]["status"], "provisional", "{r}");
    let lenses = r["stitch"]["lenses"].as_array().unwrap();
    assert_eq!(lenses.len(), 2, "{r}");
    assert_eq!(lenses[0]["pts"], lenses[1]["pts"], "{r}");
    assert_eq!(lenses[0]["pts"], r["frame"]["pts"], "{r}");
    let stitched = load(&out);

    let out = dir.join("weights.png");
    let mut args = common.to_vec();
    args.extend(["--seam", "weights"]);
    let ran = frame(&clip8, &out, &args);
    assert_eq!(ran.status, Some(0), "{} {}", ran.doc, ran.stderr);
    let weights = load(&out);
    let means = both_sides_lit(&stitched, &weights).unwrap();
    eprintln!(
        "clip 8 at {time} s: mean luma {:.3} over block 0's side, {:.3} over block 1's",
        means[0], means[1]
    );

    // The control: block 0's lens alone, as the library renders it.
    let lens0 = {
        let src = Source::path(&clip8);
        let stop = Stop::of(&StopSource::new());
        let mut warnings = Vec::new();
        let report = still::probe_report(src, &stop).unwrap();
        let pair = PairOptions {
            rig: RigOptions {
                debug: RigDebug::Lens0,
                ..RigOptions::default()
            },
            ..PairOptions::default()
        };
        let mut opened = Still::open_pair(
            src,
            &report,
            None,
            &Options::default(),
            &pair,
            &stop,
            &mut warnings,
        )
        .unwrap();
        let decoded = opened
            .seek(time.parse().unwrap(), SeekMode::Exact, &mut warnings)
            .unwrap();
        let turn = Ypr::from_degrees(0.0, 0.0, 0.0).to_quat();
        opened
            .render(
                &decoded,
                &[ViewParams::equirect(turn)],
                size,
                Look::default(),
            )
            .unwrap()
    };
    let control = both_sides_lit(&lens0, &weights);
    if let Err(e) = &control {
        eprintln!("RigDebug::Lens0: {e}");
    }
    must_fail("RigDebug::Lens0", control);
    eprintln!(
        "samples_frame_clip8_renders: {:.1} s",
        started.elapsed().as_secs_f64()
    );
}
