//! `look` on synthetic media (a1-plan section 11.2), rendered on this
//! machine's GPU or lavapipe: tiles in the request's order at the times
//! they say, the views' and cube faces' markers where D33 puts them, the
//! sphere's grid on the lines it labels, raw tiles of a file that isn't
//! equirect, sheets, labels in their bands, the image budget, `output`,
//! every limit at the argument it is about, and mode seam (M3 plan 14):
//! lens A, lens B and their difference at both side seams and both poles,
//! the seam's numbers on a planted roll of a project and of a file drawn
//! under the X5's row, and what seam refuses.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::limits::{
    DIFF_GAIN, JPEG_QSCALE, JPEG_QSCALE_MAX, MAX_IMAGE_BUDGET, MIN_TILE_WIDTH,
};
use spherecut_agent::rpc::{CallCx, Image, Tools};
use spherecut_agent::still::{self, Options, PairOptions, Still};
use spherecut_agent::tools::Spherecut;
use spherecut_agent::{Roots, ToolError};
use spherecut_boundary::sphere_rig;
use spherecut_camera::insta360::known;
use spherecut_core::cancel::StopSource;
use spherecut_core::project::{
    self, Edit, Gains, InitialView, Orientation, Origin, Project, Stabilize, StabilizeMode, file,
};
use spherecut_core::{FrameTime, TimeSpec};
use spherecut_export::source::Refusal;
use spherecut_media::Source;
use spherecut_media::backend::{FfmpegBackend, MediaBackend, SeekMode, VideoRequest};
use spherecut_media::probe::probe;
use spherecut_media::project::{camera_source, project_media};
use spherecut_render::compare::sample_diff;
use spherecut_render::{AdapterChoice, Depth, Filter, OutKind, Pixels, ViewParams};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::perspective::{Lens, Projection as LensProjection};
use spherecut_sphere::rig::{Rig, Tune};
use spherecut_synth::insv::{Field, InsvFault, InsvSpec, LrvSpec, Quality, Records, write_insv};
use spherecut_synth::lens::{compose, x5_like, x5_like_planted};
use spherecut_synth::media::{self, Audio, Codec, Spec};
use spherecut_synth::project::{
    StitchFixture, moving_spec, stitch_fixture_with, truth_tune, x5_row_spec,
};
use spherecut_synth::{AXIS_MARKERS, RgbImage, decode_frame_code};
use spherecut_testkit::control::must_fail;

/// The test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("look-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    /// The tools, reading under this directory.
    fn tools(&self) -> Spherecut {
        Spherecut::new(Roots::new(std::slice::from_ref(&self.0), None).unwrap())
    }

    /// The same, with room inline for a PNG.
    fn roomy(&self) -> Spherecut {
        self.tools().image_budget(MAX_IMAGE_BUDGET)
    }

    /// The tools, reading and writing under this directory.
    fn writing(&self) -> Spherecut {
        Spherecut::new(Roots::new(std::slice::from_ref(&self.0), Some(&self.0)).unwrap())
    }
}

/// synth's grid, 30 fps, `frames` long, lossless so that every pixel is
/// the pattern's; with Spherical Video V2 metadata unless `plain`.
fn grid(dir: &Path, name: &str, size: (u32, u32), frames: u32, plain: bool) -> PathBuf {
    let spec = Spec {
        name: name.into(),
        width: size.0,
        height: size.1,
        frames,
        codec: Codec::H264Lossless,
        spherical: !plain,
        ..Spec::default()
    };
    media::write(&spec, dir).unwrap()
}

/// A file in `dir` with one AAC stream and nothing else, and the clip it
/// came from: synth's untagged clip of 6 frames with stereo audio, its
/// audio remuxed alone into an MP4, as the CLI's `tests/doctor.rs` makes
/// its audio-only file. Returns (the clip, the audio-only file).
// Reads a file this test wrote and writes another with ffmpeg-next alone,
// apart from Spherecut's confined open (D24).
#[allow(clippy::disallowed_methods)]
fn audio_only(dir: &Path) -> (PathBuf, PathBuf) {
    use spherecut_media::ff;

    let clip = media::write(
        &Spec {
            name: "with-audio".into(),
            frames: 6,
            audio: Audio::Stereo,
            ..Spec::default()
        },
        &dir.join("with-audio"),
    )
    .unwrap();
    let dst = dir.join("audio-only.m4a");
    let mut ictx = ff::format::input(&clip).unwrap();
    let mut octx = ff::format::output_as(&dst, "mp4").unwrap();
    let st = ictx.streams().best(ff::media::Type::Audio).unwrap();
    let (index, tb) = (st.index(), st.time_base());
    let mut out = octx
        .add_stream(ff::encoder::find(ff::codec::Id::None))
        .unwrap();
    out.set_parameters(st.parameters());
    out.set_time_base(tb);
    octx.write_header().unwrap();
    for (st, mut pkt) in ictx.packets() {
        if st.index() != index {
            continue;
        }
        let out_tb = octx.stream(0).unwrap().time_base();
        pkt.rescale_ts(tb, out_tb);
        pkt.set_stream(0);
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx).unwrap();
    }
    octx.write_trailer().unwrap();
    (clip, dst)
}

fn look(tools: &Spherecut, args: Value) -> Result<(Value, Vec<Image>), ToolError> {
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    tools.call("look", args, &cx).map(|o| (o.result, o.images))
}

fn failed(tools: &Spherecut, args: Value) -> ToolError {
    match look(tools, args.clone()) {
        Ok((r, _)) => panic!("{args} gave {r}"),
        Err(e) => e,
    }
}

/// The one image, a PNG, decoded.
fn png(images: &[Image]) -> image::RgbImage {
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].mime, "image/png");
    image::load_from_memory(&images[0].data).unwrap().to_rgb8()
}

fn px(img: &image::RgbImage, x: u32, y: u32) -> [f64; 3] {
    let p = img.get_pixel(x, y).0;
    [0, 1, 2].map(|c| f64::from(p[c]) / 255.0)
}

fn far(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|c| sample_diff(a[c], b[c])).fold(0.0, f64::max)
}

/// Tile `t`'s picture: `[x, y, w, h]`.
fn rect(t: &Value) -> [u32; 4] {
    let r: Vec<u32> = t["rect"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u32)
        .collect();
    [r[0], r[1], r[2], r[3]]
}

fn centre(img: &image::RgbImage, t: &Value) -> [f64; 3] {
    let [x, y, w, h] = rect(t);
    px(img, x + w / 2, y + h / 2)
}

/// Tile `t`'s picture as synth's image, for its frame code.
fn crop(img: &image::RgbImage, t: &Value) -> RgbImage {
    let [x, y, w, h] = rect(t);
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for yy in y..y + h {
        for xx in x..x + w {
            pixels.push(px(img, xx, yy));
        }
    }
    RgbImage {
        width: w,
        height: h,
        pixels,
    }
}

/// Each tile's label band, above its picture, holds text: ink and the
/// band's colour, nothing else.
fn labelled(img: &image::RgbImage, tiles: &[Value]) {
    const INK: [u8; 3] = [240, 240, 240];
    const BAND: [u8; 3] = [16, 16, 16];
    for t in tiles {
        let [x, y, w, _] = rect(t);
        let band = if w >= 320 { 44 } else { 22 };
        let mut inked = 0;
        for yy in y - band..y {
            for xx in x..x + w {
                let p = img.get_pixel(xx, yy).0;
                assert!(p == INK || p == BAND, "{p:?} at {xx},{yy} in {t}");
                inked += usize::from(p == INK);
            }
        }
        assert!(inked > 20, "no label over {t}");
    }
}

fn marker(i: usize) -> [f64; 3] {
    AXIS_MARKERS[i].1
}

#[test]
fn views_of_a_time_are_tiles_in_order_with_their_markers_centred() {
    let dir = TempDir::new("views");
    let clip = grid(&dir.0, "grid", (1024, 512), 30, false);
    let views = [0.0, 90.0, 180.0, -90.0];
    let (r, images) = look(
        &dir.roomy(),
        json!({"file": clip, "times": ["10f"], "format": "png", "size": 1024,
               "views": views.iter().map(|y| json!({"yaw": y})).collect::<Vec<_>>()}),
    )
    .unwrap();
    let img = png(&images);
    let tiles = r["tiles"].as_array().unwrap();
    assert_eq!(tiles.len(), 4, "{r}");
    assert_eq!(r["image"]["width"], img.width());
    assert_eq!(r["image"]["height"], img.height());
    assert_eq!(r["image"]["format"], "png");
    assert_eq!(r["image"]["bytes"], images[0].data.len());
    for (i, t) in tiles.iter().enumerate() {
        assert_eq!(t["index"], i);
        assert_eq!(t["time"]["frame"], 10, "{t}");
        assert_eq!(t["requested"]["frame"], 10, "{t}");
        assert_eq!(t["view"]["yaw"], views[i], "{t}");
        assert_eq!(t["view"]["fov"], 90.0);
        assert_eq!(t["view"]["projection"], "rectilinear");
        assert!(
            (t["view"]["vfov"].as_f64().unwrap() - 58.716).abs() < 0.01,
            "{t}"
        );
        assert!(t["decode"]["path"].is_string(), "{t}");
        // F, R, B, L: the markers ahead, right, behind and left (D33).
        let c = centre(&img, t);
        assert!(
            far(c, marker(i)) <= 0.1,
            "tile {i}: {c:?}, not {:?}",
            marker(i)
        );
    }
    labelled(&img, tiles);
    assert_eq!(r["warnings"], json!([]));
}

#[test]
fn cube_faces_look_along_the_six_axes() {
    let dir = TempDir::new("cube");
    let clip = grid(&dir.0, "grid", (1024, 512), 2, false);
    let (r, images) = look(
        &dir.roomy(),
        json!({"file": clip, "mode": "cube", "format": "png"}),
    )
    .unwrap();
    let img = png(&images);
    let tiles = r["tiles"].as_array().unwrap();
    let faces: Vec<&str> = tiles.iter().map(|t| t["face"].as_str().unwrap()).collect();
    assert_eq!(faces, ["front", "right", "back", "left", "up", "down"]);
    for (i, t) in tiles.iter().take(4).enumerate() {
        let [_, _, w, h] = rect(t);
        assert_eq!(w, h, "a face is square: {t}");
        let c = centre(&img, t);
        assert!(far(c, marker(i)) <= 0.1, "{}: {c:?}", faces[i]);
    }
    // The poles filter to neutral greys (see frame's Euler test), the up
    // one the brighter.
    let (up, down) = (centre(&img, &tiles[4]), centre(&img, &tiles[5]));
    assert!(up[0] > down[0] + 0.2, "up {up:?}, down {down:?}");
    labelled(&img, tiles);
}

#[test]
fn the_sphere_shows_the_frame_asked_for_under_a_grid_on_its_lines() {
    let dir = TempDir::new("sphere");
    let clip = grid(&dir.0, "grid", (1024, 512), 30, false);
    let tools = dir.roomy();
    let (r, images) = look(
        &tools,
        json!({"file": clip, "mode": "sphere", "times": ["20f", "7f"], "format": "png",
               "size": 1568}),
    )
    .unwrap();
    let img = png(&images);
    let tiles = r["tiles"].as_array().unwrap();
    // In the request's order, though decoded in the file's.
    for (t, want) in tiles.iter().zip([20, 7]) {
        assert_eq!(t["time"]["frame"], want);
        assert_eq!(decode_frame_code(&crop(&img, t)), Some(want), "{t}");
        assert!(t.get("view").is_none());
    }

    // The same frame raw is the picture without the grid, laid out the
    // same: the difference is the grid and its labels alone.
    let one = |mode: &str| {
        let (r, images) = look(
            &tools,
            json!({"file": clip, "mode": mode, "times": ["7f"], "format": "png"}),
        )
        .unwrap();
        (r["tiles"][0].clone(), png(&images))
    };
    let (t, sphere) = one("sphere");
    let (t_raw, raw) = one("raw");
    assert_eq!(rect(&t), rect(&t_raw));
    let [x, y, w, h] = rect(&t);
    let col = |yaw: f64| x + ((yaw + 180.0) / 360.0 * f64::from(w)).round() as u32;
    let row = |pitch: f64| y + ((90.0 - pitch) / 180.0 * f64::from(h)).round() as u32;
    let lighter = |xx: u32, yy: u32| {
        let (a, b) = (px(&sphere, xx, yy), px(&raw, xx, yy));
        (0..3).map(|c| a[c] - b[c]).sum::<f64>() / 3.0
    };
    // Down each yaw line, away from the labels: lighter all the way.
    for yaw in [-150.0, -90.0, -60.0, 0.0, 30.0, 120.0, 150.0] {
        let x = col(yaw);
        for yy in (y + 40..y + h - 10).step_by(7) {
            if yy.abs_diff(row(0.0)) < 2 {
                continue;
            }
            assert!(
                lighter(x, yy) > 0.0 || px(&raw, x, yy)[0] > 0.93,
                "yaw {yaw} at {yy}"
            );
        }
        // Halfway between lines, on the grid clip's own 15° lines, ours
        // are not: nothing changed there.
        let between = col(yaw + 15.0);
        assert_eq!(lighter(between, row(-45.0)), 0.0, "yaw {}", yaw + 15.0);
    }
    for pitch in [-60.0, -30.0, 30.0, 60.0] {
        let yy = row(pitch);
        assert!(lighter(col(-100.0), yy) > 0.0, "pitch {pitch}");
        assert_eq!(lighter(col(-100.0), row(pitch + 15.0)), 0.0);
    }
    // The clip's bright prime meridian is our yaw 0.
    let brightest = (x + w / 2 - 6..x + w / 2 + 6)
        .max_by(|&a, &b| {
            let l = |xx| px(&raw, xx, row(-45.0)).iter().sum::<f64>();
            l(a).total_cmp(&l(b))
        })
        .unwrap();
    assert!(
        brightest.abs_diff(col(0.0)) <= 1,
        "{brightest} vs {}",
        col(0.0)
    );
}

#[test]
fn a_file_that_isnt_equirect_is_seen_raw() {
    let dir = TempDir::new("raw");
    let clip = grid(&dir.0, "plain", (512, 256), 10, true);
    let tools = dir.roomy();
    let e = failed(&tools, json!({"file": clip}));
    assert_eq!(e.code, codes::NOT_EQUIRECT, "{e:?}");
    assert_eq!(e.argument.as_deref(), Some("file"));
    let next = e.next.unwrap_or_default();
    assert!(
        next.contains("\"raw\"") && next.contains("assume_equirect"),
        "{next}"
    );
    assert!(
        !e.message.contains("plain"),
        "no file name in an error: {}",
        e.message
    );

    let (r, images) = look(
        &tools,
        json!({"file": clip, "mode": "raw", "times": ["4f"], "format": "png"}),
    )
    .unwrap();
    let t = &r["tiles"][0];
    assert_eq!(t["stream"], 0, "{r}");
    let img = png(&images);
    assert_eq!(decode_frame_code(&crop(&img, t)), Some(4));
    // A 2:1 picture fills a 2:1 tile.
    let [_, _, w, h] = rect(t);
    assert_eq!(w, 2 * h);

    let (r, _) = look(
        &tools,
        json!({"file": clip, "assume_equirect": true, "times": ["4f"]}),
    )
    .unwrap();
    assert_eq!(r["tiles"][0]["time"]["frame"], 4);
}

// A camera's pair of lenses (M3.7).

/// The name of a run's folder of `.insv` files, before its process's id.
const RUN: &str = "look-insv-";

/// The `.insv` files the pair's tests look at, in a folder of this
/// binary's kept for the run.
struct Insv {
    dir: PathBuf,
    /// `InsvSpec::small()`'s at 2 frames: two 384² lenses whose
    /// calibration reads.
    small: PathBuf,
    /// Two 128² lenses, 2 frames, with no calibration
    /// (`InsvFault::NoCalibration`).
    uncalibrated: PathBuf,
}

impl Insv {
    /// The tools, reading under the folder, with room inline for a PNG.
    fn tools(&self) -> Spherecut {
        Spherecut::new(Roots::new(std::slice::from_ref(&self.dir), None).unwrap())
            .image_budget(MAX_IMAGE_BUDGET)
    }
}

/// Both files, written once a binary, side by side, into a folder whose
/// name ends in this process's id; the folders of runs that have ended go
/// first, so that they don't pile up.
fn insv() -> &'static Insv {
    static FILES: OnceLock<Insv> = OnceLock::new();
    FILES.get_or_init(|| {
        let began = Instant::now();
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        sweep(root);
        let dir = root.join(format!("{RUN}{}", std::process::id()));
        let specs = [
            InsvSpec {
                frames: 2,
                ..InsvSpec::small()
            },
            InsvSpec {
                frames: 2,
                fault: Some(InsvFault::NoCalibration),
                rig: compose(&x5_like(), &x5_like_planted(), 0, [128; 2]),
                ..InsvSpec::small()
            },
        ];
        let [small, uncalibrated] = std::thread::scope(|s| {
            let dir = &dir;
            specs
                .each_ref()
                .map(|spec| {
                    let folder = dir.join(if spec.fault.is_some() {
                        "none"
                    } else {
                        "small"
                    });
                    s.spawn(move || write_insv(spec, &folder).unwrap().master)
                })
                .map(|h| h.join().unwrap())
        });
        eprintln!(
            "the .insv files written in {:.3} s",
            began.elapsed().as_secs_f64()
        );
        Insv {
            dir,
            small,
            uncalibrated,
        }
    })
}

/// Removes each folder in `root` named [`RUN`] and the id of a process
/// that is no longer running.
fn sweep(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let pid = name
            .to_str()
            .and_then(|n| n.strip_prefix(RUN))
            .and_then(|p| p.parse::<u32>().ok());
        if let Some(pid) = pid
            && !Path::new(&format!("/proc/{pid}")).exists()
        {
            std::fs::remove_dir_all(e.path()).ok();
        }
    }
}

/// A look at a file and its first tile: the tile's picture, its rect and
/// the result.
type Looked = (Vec<u8>, [u32; 4], Value);

/// look at `file` as PNG at frame 0, with `extra`'s arguments.
fn look_at(file: &Path, extra: Value) -> Looked {
    let mut args = json!({"file": file, "format": "png", "times": ["0f"]});
    args.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let (r, images) = look(&insv().tools(), args).unwrap();
    let t = r["tiles"][0].clone();
    (picture_of(&png(&images), &t), rect(&t), r)
}

/// look at `InsvSpec::small()`'s file in mode view at +X (yaw 90, the
/// seam's side), 256 pixels wide, once a binary: the stitch test's check
/// and the uncalibrated test's control.
fn small_at_x() -> &'static Looked {
    static LOOKED: OnceLock<Looked> = OnceLock::new();
    LOOKED.get_or_init(|| look_at(&insv().small, json!({"view": {"yaw": 90}, "size": 256})))
}

/// Tile `t`'s picture, its pixels' bytes row by row.
fn picture_of(img: &image::RgbImage, t: &Value) -> Vec<u8> {
    let [x, y, w, h] = rect(t);
    (y..y + h)
        .flat_map(|yy| (x..x + w).flat_map(move |xx| img.get_pixel(xx, yy).0))
        .collect()
}

/// An 8-bit render's bytes.
fn bytes(img: Image8) -> Vec<u8> {
    match img.pixels {
        Pixels::Rgb8(p) => p,
        other => panic!("not 8-bit: {other:?}"),
    }
}

type Image8 = spherecut_render::Image;

/// `a` and `b` byte for byte, or how many bytes differ.
fn same(a: &[u8], b: &[u8]) -> Result<(), String> {
    let differ = a.iter().zip(b).filter(|(x, y)| x != y).count();
    if a.len() == b.len() && differ == 0 {
        Ok(())
    } else {
        Err(format!(
            "{differ} of {} bytes differ ({} beside {})",
            a.len(),
            a.len(),
            b.len()
        ))
    }
}

/// A pixel no lens covered is black: none of its channels above this.
const DARK: u8 = 8;

/// That every pixel lit in `truth` is lit in `seen`, both `w` wide.
fn lit_where(truth: &[u8], seen: &[u8], w: u32) -> Result<(), String> {
    let lit = |p: &[u8]| p.iter().any(|&c| c > DARK);
    let dark: Vec<(usize, usize)> = truth
        .chunks(3)
        .zip(seen.chunks(3))
        .enumerate()
        .filter(|(_, (t, s))| lit(t) && !lit(s))
        .map(|(i, _)| (i % w as usize, i / w as usize))
        .collect();
    match dark.first() {
        None => Ok(()),
        Some(at) => Err(format!("{} pixels dark, the first at {at:?}", dark.len())),
    }
}

/// `src`, `sw` × `sh`, scaled to `w` × `h` by area: each pixel the mean
/// of the source's over its footprint, each source pixel weighed by how
/// much of it lies there.
fn by_area(src: &[u8], (sw, sh): (u32, u32), (w, h): (u32, u32)) -> Vec<u8> {
    let (fx, fy) = (f64::from(sw) / f64::from(w), f64::from(sh) / f64::from(h));
    // The source pixels a span covers, with how much of each.
    let span = |i: u32, f: f64, n: u32| -> Vec<(u32, f64)> {
        let (a, b) = (f64::from(i) * f, f64::from(i + 1) * f);
        (a.floor() as u32..(b.ceil() as u32).min(n))
            .map(|k| (k, (b.min(f64::from(k + 1)) - a.max(f64::from(k))).max(0.0)))
            .collect()
    };
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        let rows = span(y, fy, sh);
        for x in 0..w {
            let cols = span(x, fx, sw);
            let mut sum = [0.0; 3];
            let mut weight = 0.0;
            for &(yy, wy) in &rows {
                for &(xx, wx) in &cols {
                    let i = ((yy * sw + xx) * 3) as usize;
                    for c in 0..3 {
                        sum[c] += f64::from(src[i + c]) * wx * wy;
                    }
                    weight += wx * wy;
                }
            }
            out.extend(sum.map(|v| (v / weight).round() as u8));
        }
    }
    out
}

/// look's view at `yaw`, its default fov of 90° across.
fn view_at(yaw: f64) -> ViewParams {
    ViewParams::new(
        Ypr::from_degrees(yaw, 0.0, 0.0).to_quat(),
        Lens::new(LensProjection::Rectilinear, 90f64.to_radians()),
    )
}

/// The whole sphere as equirect, yaw 0 at the centre.
fn equirect() -> ViewParams {
    ViewParams {
        out: OutKind::Equirect,
        ..view_at(0.0)
    }
}

/// How look renders a tile.
const LOOK: still::Look = still::Look {
    draw: still::Draw::View,
    filter: Filter::Isotropic,
    depth: Depth::Eight,
};

/// `look` at a calibrated `.insv` stitches its lens pair on the GPU,
/// in this process as `Still::open_pair` and `StillPair::render` do:
/// mode view at +X (yaw 90, the seam's side) is byte for byte their
/// render at the tile's size; and a sphere tile under 160 pixels wide is
/// rendered at 160 or more and scaled down (amendment 5), so that every
/// pixel lit in the 160-pixel stitch scaled down by area is lit in it.
/// Controls: assume_equirect's tile, the file read as one equirect,
/// differs; and the stitch rendered at the tile's own width leaves
/// pixels at the seam that no lens covers.
#[test]
fn look_stitches_an_insv() {
    let began = Instant::now();
    let files = insv();
    let gpu = still::gpu(
        &AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto),
        &Options::default(),
    )
    .unwrap();
    let source = StopSource::new();
    let stop = still::Stop::of(&source);
    let src = Source::path(&files.small);
    let report = still::probe_report(src, &stop).unwrap();
    let mut pair = Still::open_pair(
        src,
        &report,
        Some(&gpu),
        &Options::default(),
        &PairOptions::default(),
        &stop,
        &mut Vec::new(),
    )
    .unwrap();
    let d = pair
        .seek(TimeSpec::Frame(0), SeekMode::Exact, &mut Vec::new())
        .unwrap();

    let ask = |extra: Value| look_at(&files.small, extra);
    let (tile, [_, _, w, h], r) = small_at_x();
    assert_eq!(r["tiles"][0]["view"]["yaw"], 90.0, "{r}");
    let stitched = bytes(pair.render(&d, &[view_at(90.0)], (*w, *h), LOOK).unwrap());
    same(tile, &stitched).unwrap();
    let (flat, ..) = ask(json!({"view": {"yaw": 90}, "size": 256, "assume_equirect": true}));
    must_fail("assume_equirect's tile", same(&flat, &stitched));

    let (tile, [_, _, w, h], r) = ask(json!({"mode": "sphere", "size": 128}));
    assert!(
        (MIN_TILE_WIDTH..160).contains(&w),
        "a sphere tile {w} wide: {r}"
    );
    let wide = bytes(pair.render(&d, &[equirect()], (160, 80), LOOK).unwrap());
    let truth = by_area(&wide, (160, 80), (w, h));
    lit_where(&truth, &tile, w).unwrap();
    let own = bytes(pair.render(&d, &[equirect()], (w, h), LOOK).unwrap());
    must_fail(
        "the stitch at the tile's own width",
        lit_where(&truth, &own, w),
    );
    eprintln!(
        "look_stitches_an_insv: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// That `r` shows a file as its two lenses, raw: a tile for each of its
/// two video streams, as coded, and the warning that says why.
fn shown_as_lenses(r: &Value) -> Result<(), String> {
    shown_as_lenses_at(r, 1)
}

/// `shown_as_lenses` at each of `times` times.
fn shown_as_lenses_at(r: &Value, times: usize) -> Result<(), String> {
    let streams: Vec<&Value> = r["tiles"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| &t["stream"])
        .collect();
    let lenses = [json!(0), json!(1)];
    let expected: Vec<&Value> = lenses.iter().cycle().take(2 * times).collect();
    let warned = r["warnings"].as_array().is_some_and(|w| {
        w.iter().any(|w| {
            w["code"] == "no_calibration"
                && w["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("no calibration: shown as its lenses"))
        })
    });
    if streams == expected && warned {
        Ok(())
    } else {
        Err(format!("streams {streams:?}, warned {warned}: {r}"))
    }
}

/// `look` at an `.insv` with no calibration, in mode view, shows its two
/// lenses' tracks side by side as mode raw shows them, with the
/// `no_calibration` warning "no calibration: shown as its lenses".
/// Control: `InsvSpec::small()`'s file, whose calibration reads, isn't
/// shown so in mode view (the stitch test's look at +X).
#[test]
fn look_shows_an_uncalibrated_insv_as_lenses() {
    let began = Instant::now();
    let tools = insv().tools();
    let at = |extra: Value| {
        let mut args =
            json!({"file": insv().uncalibrated, "format": "png", "size": 256, "times": ["1f"]});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        look(&tools, args).unwrap()
    };
    let (r, images) = at(json!({}));
    shown_as_lenses(&r).unwrap();
    let (raw, raw_images) = at(json!({"mode": "raw"}));
    assert_eq!(r["tiles"], raw["tiles"], "{r}\n{raw}");
    assert!(png(&images) == png(&raw_images), "not raw's picture");
    must_fail("small()'s file", shown_as_lenses(&small_at_x().2));
    eprintln!(
        "look_shows_an_uncalibrated_insv_as_lenses: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// Two 128² lenses, 2 frames, whose calibration reads, under the field
/// 2 of the row the table refuses to stitch (`known::REFUSED_FIELD_2`):
/// a file of a camera Spherecut doesn't stitch, written once a binary
/// beside the others.
fn refused_file() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let mut spec = InsvSpec {
            frames: 2,
            rig: compose(&x5_like(), &x5_like_planted(), 0, [128; 2]),
            ..InsvSpec::small()
        };
        let named = spec.records.metadata.iter_mut().find(|f| f.number == 2);
        *named.unwrap() = Field::string(2, known::REFUSED_FIELD_2);
        write_insv(&spec, &insv().dir.join("refused"))
            .unwrap()
            .master
    })
}

/// That `r` shows a file as its two lenses, raw, because the table
/// refuses to stitch its camera: a tile for each of its two video
/// streams, mode raw, and one `not_stitchable` warning that gives the
/// table's refusal `why` and says "shown as its lenses"; and no
/// `no_calibration` warning, since the file has one.
fn shown_as_refused(r: &Value, why: &str) -> Result<(), String> {
    let streams: Vec<&Value> = r["tiles"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| &t["stream"])
        .collect();
    let coded = |code: &str| -> Vec<&str> {
        r["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|w| w["code"] == code)
            .filter_map(|w| w["message"].as_str())
            .collect()
    };
    let said = coded("not_stitchable");
    let warned = matches!(&said[..], [m] if m.contains(why) && m.contains("shown as its lenses"));
    if streams == [&json!(0), &json!(1)]
        && r["mode"] == "raw"
        && warned
        && coded("no_calibration").is_empty()
    {
        Ok(())
    } else {
        Err(format!("streams {streams:?}, said {said:?}: {r}"))
    }
}

/// `look` at an `.insv` of a camera the table refuses to stitch, in
/// mode view, shows its two lenses' tracks side by side as mode raw
/// shows them, with the `not_stitchable` warning in the table's words
/// (`Known::refusal`), and never the `no_calibration` one: its
/// calibration reads (M3 plan amendment 10's "Handed on"). Controls:
/// the file with no calibration, which is shown as its lenses for
/// another reason and says so, and `InsvSpec::small()`'s file, which is
/// stitched.
#[test]
fn look_shows_a_refused_cameras_insv_as_lenses() {
    let began = Instant::now();
    let tools = insv().tools();
    let why = known::lookup(known::REFUSED_FIELD_2, "")
        .refusal()
        .expect("the row refuses");
    let at = |file: &Path, extra: Value| {
        let mut args = json!({"file": file, "format": "png", "size": 256, "times": ["1f"]});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        look(&tools, args).unwrap()
    };
    let (r, images) = at(refused_file(), json!({}));
    shown_as_refused(&r, &why).unwrap();
    let (raw, raw_images) = at(refused_file(), json!({"mode": "raw"}));
    assert_eq!(r["tiles"], raw["tiles"], "{r}\n{raw}");
    assert!(png(&images) == png(&raw_images), "not raw's picture");
    // Asked for raw, nothing was refused and nothing is warned of.
    must_fail("mode raw, warned", shown_as_refused(&raw, &why));
    let (uncalibrated, _) = at(&insv().uncalibrated, json!({}));
    shown_as_lenses(&uncalibrated).unwrap();
    must_fail(
        "the file with no calibration",
        shown_as_refused(&uncalibrated, &why),
    );
    must_fail(
        "the refused camera's file, as one with no calibration",
        shown_as_lenses(&r),
    );
    must_fail("small()'s file", shown_as_refused(&small_at_x().2, &why));
    eprintln!(
        "look_shows_a_refused_cameras_insv_as_lenses: {:.3} s; {}",
        began.elapsed().as_secs_f64(),
        r["warnings"]
    );
}

/// That `got` refuses a look as more tiles than an image holds because
/// the file is shown as its two lenses, blamed on `arg`: `out_of_range`,
/// the 26 tiles and the lenses named, and half `MAX_TILES` times as the
/// limit.
fn refused_as_lenses(got: Result<(Value, Vec<Image>), ToolError>, arg: &str) -> Result<(), String> {
    let e = match got {
        Ok((r, _)) => {
            return Err(format!(
                "{} tiles shown",
                r["tiles"].as_array().map_or(0, Vec::len)
            ));
        }
        Err(e) => e,
    };
    let valid = e.valid.as_deref().unwrap_or("");
    if e.code == codes::OUT_OF_RANGE
        && e.argument.as_deref() == Some(arg)
        && e.message.contains("26 tiles")
        && e.message.contains("its 2 lenses")
        && valid.starts_with("12 times at most")
    {
        Ok(())
    } else {
        Err(format!("{e:?}"))
    }
}

/// A look at an `.insv` with no calibration counts the tiles its lenses
/// draw, two a time, whatever mode was asked (the M3.7 review's N10): a
/// sheet of 13 times, which the plan takes as 13 tiles, is refused as 26
/// at `times`, and 13 spread by `count` at `count`, each saying the file
/// shows as its 2 lenses, 12 times at most. Control: 12 times, 24 tiles,
/// are shown.
#[test]
fn an_uncalibrated_insvs_lenses_count_as_its_tiles() {
    let began = Instant::now();
    let tools = insv().tools();
    let times = |n: usize| -> Vec<&str> { ["0f", "1f"].into_iter().cycle().take(n).collect() };
    let sheet = |extra: Value| {
        let mut args = json!({"file": insv().uncalibrated, "mode": "sheet", "size": 1568});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        look(&tools, args)
    };
    refused_as_lenses(sheet(json!({"times": times(13)})), "times").unwrap();
    refused_as_lenses(sheet(json!({"count": 13})), "count").unwrap();
    let twelve = sheet(json!({"times": times(12)}));
    let (r, _) = twelve.as_ref().expect("12 times are shown");
    shown_as_lenses_at(r, 12).unwrap();
    must_fail("12 times", refused_as_lenses(twelve, "times"));
    eprintln!(
        "an_uncalibrated_insvs_lenses_count_as_its_tiles: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// That `got` is [`refused_as_lenses`] at `arg` because the table
/// refuses to stitch the file's camera: its message gives the table's
/// refusal `why`, and never says the file has no calibration, since it
/// has one.
fn refused_as_refused_lenses(
    got: Result<(Value, Vec<Image>), ToolError>,
    arg: &str,
    why: &str,
) -> Result<(), String> {
    let message = got.as_ref().err().map(|e| e.message.clone());
    refused_as_lenses(got, arg)?;
    match message {
        Some(m) if m.contains(why) && !m.contains("no calibration") => Ok(()),
        m => Err(format!("{m:?}")),
    }
}

/// A look at an `.insv` of a camera the table refuses to stitch counts
/// the tiles its lenses draw, two a time, as one with no calibration
/// does: a sheet of 13 times, or 13 spread by `count`, is refused as 26
/// tiles in the table's words for why (`Known::refusal`), never "with no
/// calibration", since its calibration reads (the M3.6 review's R15; M3
/// plan amendment 10's "Handed on"). Control: the file with no
/// calibration, whose 13 times are refused as its lenses in its own
/// words.
#[test]
fn a_refused_cameras_lenses_count_as_its_tiles() {
    let began = Instant::now();
    let tools = insv().tools();
    let why = known::lookup(known::REFUSED_FIELD_2, "")
        .refusal()
        .expect("the row refuses");
    let times = |n: usize| -> Vec<&str> { ["0f", "1f"].into_iter().cycle().take(n).collect() };
    let sheet = |file: &Path, extra: Value| {
        let mut args = json!({"file": file, "mode": "sheet", "size": 1568});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        look(&tools, args)
    };
    let refused = sheet(refused_file(), json!({"times": times(13)}));
    let said = refused.as_ref().err().map(|e| e.message.clone());
    refused_as_refused_lenses(refused, "times", &why).unwrap();
    refused_as_refused_lenses(sheet(refused_file(), json!({"count": 13})), "count", &why).unwrap();
    must_fail(
        "the file with no calibration",
        refused_as_refused_lenses(
            sheet(&insv().uncalibrated, json!({"times": times(13)})),
            "times",
            &why,
        ),
    );
    eprintln!(
        "a_refused_cameras_lenses_count_as_its_tiles: {:.3} s; {said:?}",
        began.elapsed().as_secs_f64()
    );
}

#[test]
fn a_sheet_spreads_its_times_over_the_clip() {
    let dir = TempDir::new("sheet");
    let clip = grid(&dir.0, "grid", (512, 256), 30, false);
    let tools = dir.tools();
    let (r, images) = look(&tools, json!({"file": clip, "mode": "sheet"})).unwrap();
    let frames: Vec<u64> = r["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["time"]["frame"].as_u64().unwrap())
        .collect();
    assert_eq!(frames.len(), 12);
    assert_eq!((frames[0], frames[11]), (0, 29), "{frames:?}");
    assert!(frames.windows(2).all(|w| w[0] < w[1]), "{frames:?}");
    assert_eq!(images[0].mime, "image/jpeg");
    let q = r["image"]["quality"].as_u64().unwrap();
    assert!(
        (u64::from(JPEG_QSCALE)..=u64::from(JPEG_QSCALE_MAX)).contains(&q),
        "{r}"
    );

    // count between two times, both included.
    let (r, _) = look(
        &tools,
        json!({"file": clip, "times": ["0", "0.5"], "count": 3}),
    )
    .unwrap();
    let got: Vec<(&str, u64)> = r["tiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["requested"]["exact"].as_str().unwrap(),
                t["time"]["frame"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(got, [("0", 0), ("1/4", 7), ("1/2", 15)]);

    // A sheet with a view shows it at each time.
    let (r, _) = look(
        &tools,
        json!({"file": clip, "mode": "sheet", "count": 4, "view": {"yaw": 90, "fov": 60}}),
    )
    .unwrap();
    for t in r["tiles"].as_array().unwrap() {
        assert_eq!(t["view"]["yaw"], 90.0, "{t}");
    }
}

/// A JPEG's size, from its SOF0 or SOF2 segment.
fn jpeg_size(data: &[u8]) -> (u32, u32) {
    assert_eq!(&data[..2], &[0xFF, 0xD8], "a JPEG starts with SOI");
    assert_eq!(&data[data.len() - 2..], &[0xFF, 0xD9], "and ends with EOI");
    let mut i = 2;
    while i + 9 < data.len() {
        assert_eq!(data[i], 0xFF);
        let kind = data[i + 1];
        let len = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
        if kind == 0xC0 || kind == 0xC2 {
            let h = u16::from_be_bytes([data[i + 5], data[i + 6]]);
            let w = u16::from_be_bytes([data[i + 7], data[i + 8]]);
            return (u32::from(w), u32::from(h));
        }
        i += 2 + len;
    }
    panic!("no SOF segment");
}

#[test]
fn the_image_budget_lowers_the_quality_then_refuses() {
    let dir = TempDir::new("budget");
    let clip = grid(&dir.0, "grid", (1024, 512), 2, false);
    let args = json!({"file": clip, "views": [{"yaw": 0}, {"yaw": 90, "pitch": 30}]});
    let (r, images) = look(&dir.tools(), args.clone()).unwrap();
    assert_eq!(r["image"]["quality"], 3);
    let size = jpeg_size(&images[0].data);
    assert_eq!(
        json!([size.0, size.1]),
        json!([r["image"]["width"], r["image"]["height"]])
    );
    let b64 = images[0].data.len().div_ceil(3) * 4;

    let tight = dir.tools().image_budget(b64 - 1);
    let (r, smaller) = look(&tight, args.clone()).unwrap();
    assert!(r["image"]["quality"].as_u64().unwrap() > 3, "{r}");
    assert!(smaller[0].data.len() < images[0].data.len());

    let e = failed(&dir.tools().image_budget(500), args.clone());
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::IMAGE_TOO_LARGE, Some("size"))
    );
    assert!(e.next.unwrap_or_default().contains("--image-budget-kb"));

    let mut png = args;
    png["format"] = json!("png");
    let e = failed(&dir.tools().image_budget(b64), png);
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::IMAGE_TOO_LARGE, Some("format"))
    );
}

#[test]
fn output_writes_a_new_file_and_nothing_inline() {
    let dir = TempDir::new("output");
    let clip = grid(&dir.0, "grid", (1024, 512), 2, false);
    let tools = dir.writing();
    let args = json!({"file": clip, "output": "look.jpg", "size": 2000});
    let (r, images) = look(&tools, args.clone()).unwrap();
    assert!(images.is_empty());
    assert_eq!(r["image"]["path"], "look.jpg", "{r}");
    assert_eq!(r["image"]["width"], 2000);
    let data = std::fs::read(dir.0.join("look.jpg")).unwrap();
    assert_eq!(jpeg_size(&data).0, 2000);
    assert_eq!(r["image"]["bytes"], data.len());
    let e = failed(&tools, args);
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::OUTPUT_EXISTS, Some("output"))
    );
    assert_eq!(
        std::fs::read(dir.0.join("look.jpg")).unwrap(),
        data,
        "kept as it was"
    );

    // Without writing on, before any work.
    let e = failed(&dir.tools(), json!({"file": clip, "output": "other.jpg"}));
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::WRITE_REFUSED, Some("output"))
    );
    assert!(!dir.0.join("other.jpg").exists());
}

#[test]
fn each_limit_names_its_argument() {
    let dir = TempDir::new("limits");
    let clip = grid(&dir.0, "grid", (256, 128), 30, false);
    let tools = dir.tools();
    let views = |n: usize| (0..n).map(|i| json!({"yaw": i * 10})).collect::<Vec<_>>();
    let rows: Vec<(Value, &str, &str)> = vec![
        (json!({"size": 2000}), codes::IMAGE_TOO_LARGE, "size"),
        (
            json!({"mode": "cube", "times": ["0", "1f", "2f", "3f", "4f"]}),
            codes::OUT_OF_RANGE,
            "times",
        ),
        (
            json!({"mode": "sheet", "times": ["0"]}),
            codes::BAD_ARGUMENT,
            "times",
        ),
        (
            json!({"views": views(2), "times": ["0", "1f"]}),
            codes::BAD_ARGUMENT,
            "views",
        ),
        (
            json!({"view": {}, "views": views(1)}),
            codes::BAD_ARGUMENT,
            "views",
        ),
        (
            json!({"mode": "sphere", "view": {"yaw": 3}}),
            codes::BAD_ARGUMENT,
            "view",
        ),
        (
            json!({"view": {"fov": 171}}),
            codes::OUT_OF_RANGE,
            "view.fov",
        ),
        (
            json!({"view": {"fov": 90, "vfov": 60}}),
            codes::BAD_ARGUMENT,
            "view.vfov",
        ),
        (
            json!({"views": [{"yaw": 1}, {"fov": 400}]}),
            codes::OUT_OF_RANGE,
            "views[1].fov",
        ),
        (
            json!({"views": [{"yaw": 1}, {"zoom": 2}]}),
            codes::BAD_ARGUMENT,
            "views[1]",
        ),
        (json!({"times": ["2"]}), codes::OUT_OF_RANGE, "times[0]"),
        (
            json!({"times": ["0", "40f"]}),
            codes::OUT_OF_RANGE,
            "times[1]",
        ),
        (json!({"times": [[1, 0]]}), codes::BAD_ARGUMENT, "times[0]"),
        (json!({"times": ["soon"]}), codes::BAD_ARGUMENT, "times[0]"),
        (json!({"times": [1.5]}), codes::BAD_ARGUMENT, "times[0]"),
        (
            json!({"times": ["0.5", "0.2"], "count": 3}),
            codes::BAD_ARGUMENT,
            "times[1]",
        ),
        (
            json!({"times": ["0"], "count": 3}),
            codes::BAD_ARGUMENT,
            "times",
        ),
        (json!({"output": "a.png"}), codes::BAD_ARGUMENT, "output"),
        // Mode seam's limits, before the file opens (M3 plan 14).
        (
            json!({"mode": "seam", "view": {"yaw": 3}}),
            codes::BAD_ARGUMENT,
            "view",
        ),
        (
            json!({"mode": "seam", "assume_equirect": true}),
            codes::BAD_ARGUMENT,
            "assume_equirect",
        ),
        (
            json!({"mode": "seam", "times": ["0", "1f", "2f"]}),
            codes::OUT_OF_RANGE,
            "times",
        ),
        // 24 tiles of 112 pixels don't fit a 256-pixel image.
        (
            json!({"mode": "sheet", "count": 24, "size": 256}),
            codes::OUT_OF_RANGE,
            "size",
        ),
    ];
    for (extra, code, arg) in rows {
        let mut args = json!({"file": clip});
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        let e = failed(&tools, args.clone());
        assert_eq!(e.code, code, "{args}: {e:?}");
        let at = e.argument.clone().unwrap_or_default();
        assert!(at.starts_with(arg), "{args}: {e:?}");
        let json = e.to_json().to_string();
        assert!(
            !json.contains("grid.mp4"),
            "no file name in an error: {json}"
        );
    }
    // Without writing, the way to a larger image is the user's flag.
    let e = failed(&tools, json!({"file": clip, "size": 2000}));
    let next = e.next.clone().unwrap_or_default();
    assert!(next.contains("--allow-write"), "{e:?}");
    let e = failed(&tools, json!({"file": "missing.mp4"}));
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::NOT_FOUND, Some("file"))
    );
}

#[test]
fn a_call_out_of_time_stops() {
    let dir = TempDir::new("time");
    let clip = grid(&dir.0, "grid", (256, 128), 2, false);
    let cx = CallCx::standalone(Instant::now());
    let e = dir
        .tools()
        .call("look", json!({"file": clip}), &cx)
        .err()
        .unwrap();
    assert_eq!(e.code, codes::TIMED_OUT, "{e:?}");
}

/// A project of synth's small camera file (2 × 384², 8 frames at 29.97,
/// SeamLines) with its rig turning about the scene's up at 30° a second,
/// as M3.11's `moving_spec` turns, and its IMU following (8A): flat 16:9
/// at 1080 looking ahead, its media at `mode`, saved in `dir` as `name`.
fn turning_project(dir: &Path, master: &Path, mode: StabilizeMode, name: &str) -> PathBuf {
    let report = probe(master).unwrap();
    let request = VideoRequest {
        stream: report.camera_file.lenses.as_ref().map(|l| l.tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(master, &request)
        .unwrap()
        .info()
        .clone();
    let source = Source::path(master);
    let mut m = project_media(source, master, &info).unwrap();
    let d = camera_source(source, &report).unwrap().unwrap();
    m.source = project::Source::DualFisheye(Box::new(d));
    m.stabilize = Stabilize {
        mode,
        ..Stabilize::default()
    };
    let view = InitialView {
        orientation: Orientation::IDENTITY,
        fov_deg: 90.0,
        projection: LensProjection::Rectilinear,
    };
    let p = Project::untitled(m, view).unwrap();
    let path = dir.join(name);
    file::save(&p, &path).unwrap();
    path
}

/// The luma PSNR of `a` against `b`, two tiles' pictures of one size.
fn luma_psnr(a: &RgbImage, b: &RgbImage) -> f64 {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let y = |p: &[f64; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    let mse = a
        .pixels
        .iter()
        .zip(&b.pixels)
        .map(|(p, q)| (y(p) - y(q)).powi(2))
        .sum::<f64>()
        / a.pixels.len() as f64;
    10.0 * (1.0 / mse).log10()
}

/// `look` of a locked project is stabilised as `frame --project` is:
/// through the renderer they share (`ops::sequence::Renderer`, which
/// turns each decoded frame's views by the media's `S` at its own time),
/// its tile of frame 6, the rig turned 6°, is frame 0's at Off, and it
/// warns nothing; control: frame 6 at Off isn't. (The CLI's
/// `frame_project_and_render_agree_under_lock` holds `frame --project`
/// at Lock to the export's frame, and `look_on_a_project_is_frame_
/// projects_picture` look to `frame --project` pixel for pixel, as the
/// agent's tests can't run the CLI.)
#[test]
fn look_of_a_locked_project_is_stabilised() {
    let began = Instant::now();
    let dir = TempDir::new("stabilized");
    let small = InsvSpec {
        name: "VID_20250101_120000_00_049.insv".into(),
        ..InsvSpec::small()
    };
    // The 8 frames it reads (0 and 6), not small's 30: the Tier 1 share.
    let mut spec = InsvSpec {
        frames: 8,
        records: Records::x5_like(
            std::slice::from_ref(&x5_like()),
            &x5_like_planted(),
            8,
            small.rate,
        ),
        ..small
    };
    // `moving_spec`'s turn, at the same 29.97.
    spec.rig.motion = moving_spec().rig.motion;
    let master = write_insv(&spec, &dir.0).unwrap().master;
    let lock = turning_project(&dir.0, &master, StabilizeMode::Lock, "lock.spherecut");
    let off = turning_project(&dir.0, &master, StabilizeMode::Off, "off.spherecut");
    let tools = dir.roomy();
    let tile = |p: &Path, n: &str| {
        let (r, images) = look(
            &tools,
            json!({"project": p, "times": [n], "size": 512, "format": "png"}),
        )
        .unwrap();
        let warned: Vec<&str> = r["warnings"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|w| w["code"].as_str().unwrap())
            .collect();
        assert!(!warned.contains(&"not_stabilized"), "{r}");
        let img = png(&images);
        crop(&img, &r["tiles"][0])
    };
    let lock6 = tile(&lock, "6f");
    let off0 = tile(&off, "0f");
    let off6 = tile(&off, "6f");
    let held = luma_psnr(&lock6, &off0);
    let moved = luma_psnr(&off6, &off0);
    eprintln!(
        "look of frame 6 at Lock against frame 0 at Off: {held:.2} dB; at Off: {moved:.2} dB; \
         {:.3} s",
        began.elapsed().as_secs_f64()
    );
    assert!(held >= 35.0, "{held:.2} dB");
    must_fail("look of frame 6 at Off is frame 0's", moved >= 35.0);
}

// Mode seam (M3 plan 14): a camera's pair at both side seams and both
// poles, lens A, lens B and their difference, with the seam's numbers.

/// The places mode seam tiles, in its order, as each tile's `place` names
/// them.
const PLACES: [&str; 4] = ["right", "left", "up", "down"];

/// What mode seam shows at each place, in its order, as each tile's
/// `shows` names it.
const SHOWS: [&str; 3] = ["lens_a", "lens_b", "difference"];

/// The files mode seam's tests look at, written once a binary into
/// subfolders of [`insv`]'s run folder's `seam`, so that [`sweep`] clears
/// them with the rest and [`Insv::tools`] reads them: one folder a
/// writer, since `write_insv` names a master and its work folder by the
/// spec's name.
struct SeamFiles {
    /// `x5_row_spec(0.0)`'s master, in `seam/clean`: the X5 row's file,
    /// which `look` on the file stitches as synth drew it.
    clean: PathBuf,
    /// `x5_row_spec(0.5)`'s, in `seam/rolled`: the same with lens B (block
    /// 1) rolled 0.5° in the truth.
    rolled: PathBuf,
    /// Rung 3's file in `seam/fixture`, made a project under
    /// [`rolled_tune`].
    fixture: StitchFixture,
    /// The fixture's Fixed project, saved beside it as
    /// `seam/fixture/rolled.spherecut`.
    rolled_project: PathBuf,
    /// The same with one `set_stitch` of the truth's own tune, lens B
    /// unrolled, recorded by the user: `seam/fixture/unrolled.spherecut`.
    unrolled_project: PathBuf,
    /// The fixture's Auto twin, whose ramp starts at a log ratio of 0:
    /// `seam/fixture/rolled_auto.spherecut`.
    rolled_auto: PathBuf,
}

/// Rung 3's truth's own tune (`truth_tune`: neither lens turned, q 0 for
/// its far scene, a 3° feather) with lens B's roll (block 1's
/// `ypr_deg[2]`) raised by 0.5°.
fn rolled_tune() -> Tune {
    let mut tune = truth_tune(&InsvSpec::rung3());
    tune.lenses[1].ypr_deg[2] += 0.5;
    tune
}

/// The seam files, written once a binary by three writers side by side:
/// the two X5-row files and the rolled fixture, whose three projects are
/// saved beside it.
fn seam_files() -> &'static SeamFiles {
    static FILES: OnceLock<SeamFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let began = Instant::now();
        let seam = insv().dir.join("seam");
        let written = |what: &str, began: Instant| {
            eprintln!("{what} written in {:.3} s", began.elapsed().as_secs_f64());
        };
        let (clean, rolled, fixture) = std::thread::scope(|s| {
            let row = |roll: f64, folder: &str| {
                let dir = seam.join(folder);
                s.spawn(move || {
                    let began = Instant::now();
                    let master = write_insv(&x5_row_spec(roll), &dir).unwrap().master;
                    written(&format!("x5_row_spec({roll:.1})"), began);
                    master
                })
            };
            let clean = row(0.0, "clean");
            let rolled = row(0.5, "rolled");
            let dir = seam.join("fixture");
            let fixture = s.spawn(move || {
                let began = Instant::now();
                let f = stitch_fixture_with(InsvSpec::rung3(), rolled_tune(), &dir).unwrap();
                written("rung 3's rolled fixture", began);
                f
            });
            (
                clean.join().unwrap(),
                rolled.join().unwrap(),
                fixture.join().unwrap(),
            )
        });
        let projects = seam.join("fixture");
        let rolled_project = projects.join("rolled.spherecut");
        file::save(&fixture.fixed, &rolled_project).unwrap();
        let mut unrolled = fixture.fixed.clone();
        let mut history = fixture.fixed_history.clone();
        let media = unrolled.the_clip().media;
        history
            .record(
                &mut unrolled,
                "The test's unrolled tune",
                Origin::User,
                &[Edit::SetStitch {
                    media,
                    tune: Some(truth_tune(&InsvSpec::rung3())),
                    gains: None,
                    profile: None,
                }],
            )
            .unwrap();
        let unrolled_project = projects.join("unrolled.spherecut");
        file::save(&unrolled, &unrolled_project).unwrap();
        let rolled_auto = projects.join("rolled_auto.spherecut");
        file::save(&fixture.auto, &rolled_auto).unwrap();
        written("the seam files and their projects", began);
        SeamFiles {
            clean,
            rolled,
            fixture,
            rolled_project,
            unrolled_project,
            rolled_auto,
        }
    })
}

/// `look` in mode seam with `args` and its PNG budget, timed: the result,
/// its image and the call's seconds, printed beside `what` and the
/// image's size.
fn seam_look(tools: &Spherecut, what: &str, args: Value) -> (Value, Vec<Image>) {
    let mut args = args;
    args["mode"] = json!("seam");
    let began = Instant::now();
    let looked = look(tools, args.clone());
    let took = began.elapsed().as_secs_f64();
    let (r, images) = looked.unwrap_or_else(|e| panic!("{args}: {e:?}"));
    let tiers: Vec<&Value> = r["seams"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| &s["seam"]["tier"])
        .collect();
    eprintln!(
        "look seam on {what}: {took:.3} s, {} tiles at {} x {}, tier {tiers:?}",
        r["tiles"].as_array().map_or(0, Vec::len),
        r["image"]["width"],
        r["image"]["height"],
    );
    (r, images)
}

/// The first time's seam in `r`.
fn first_seam(r: &Value) -> &Value {
    &r["seams"][0]["seam"]
}

/// That `seam` reads c0 (`terms_deg[5]`) at `deg` ± 0.05°.
fn c0_reads(seam: &Value, deg: f64) -> Result<(), String> {
    match seam["terms_deg"][5].as_f64() {
        Some(c0) if (c0 - deg).abs() <= 0.05 => Ok(()),
        c0 => Err(format!("c0 {c0:?}, not {deg} ± 0.05: {seam}")),
    }
}

/// That `seam` names lens B's roll and undoes it: dominant `c0`, its
/// hint the field `lenses[1].ypr_deg[2]` changed by `change` ± 0.05, and
/// its hint line saying "roll".
fn names_roll(seam: &Value, change: f64) -> Result<(), String> {
    let hint = &seam["hint"];
    let changed = hint["change"]
        .as_f64()
        .is_some_and(|c| (c - change).abs() <= 0.05);
    let said = seam["hint_line"]
        .as_str()
        .is_some_and(|l| l.contains("roll"));
    if seam["dominant"] == "c0" && hint["field"] == "lenses[1].ypr_deg[2]" && changed && said {
        Ok(())
    } else {
        Err(format!("not lens B's roll undone by {change}: {seam}"))
    }
}

/// That every tile and every seams entry of a project's look carries its
/// `time`, the render's, and its `source`, the media's.
fn timed_by_both(r: &Value) -> Result<(), String> {
    let all = r["tiles"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(r["seams"].as_array().into_iter().flatten());
    for t in all {
        if t["time"]["exact"].as_str().is_none() || t["source"]["exact"].as_str().is_none() {
            return Err(format!("no time or no source: {t}"));
        }
    }
    Ok(())
}

/// That the frame's gains reached the seam's step: for each channel,
/// `step_ev − log_gain / ln 2` is `(ln g_B − ln g_A) / ln 2` of `gains`
/// at the seams entry's `source` time, within 1e-9.
fn gains_reached(entry: &Value, gains: &Gains) -> Result<(), String> {
    use std::f64::consts::LN_2;
    let source: FrameTime =
        serde_json::from_value(entry["source"].clone()).map_err(|e| format!("{e}: {entry}"))?;
    let g = gains.at(source.time);
    let seam = &entry["seam"];
    for c in 0..3 {
        let want = (g[1][c].ln() - g[0][c].ln()) / LN_2;
        let step = seam["step_ev"][c].as_f64();
        let log_gain = seam["log_gain"][c].as_f64();
        match (step, log_gain) {
            (Some(s), Some(l)) if (s - l / LN_2 - want).abs() <= 1e-9 => {}
            _ => {
                return Err(format!(
                    "channel {c}: step {step:?}, log gain {log_gain:?}, not {want} apart"
                ));
            }
        }
    }
    Ok(())
}

/// `look` with `project` in mode seam on rung 3's fixture, its Fixed
/// project's tune rolling lens B +0.5° from the truth's: c0 reads 0.5° ±
/// 0.05°, named "c0" with the hint `lenses[1].ypr_deg[2]` changed by
/// −0.5 ± 0.05 and a hint line saying "roll"; every tile and the seams
/// entry carry the render's time and the media's; and the project's
/// Fixed gains (0.9 on lens B) reach the step, about −0.152 EV less the
/// log gains. Controls: the project with the truth's own tune set by the
/// user, through the 0.5° check and through the roll's, each failing
/// (c0 near 0, nothing named); the tiles with one source taken out,
/// through the time check; and the Auto twin at time 0, whose ramp starts
/// at a log ratio of 0, through the Fixed gains' check, failing by about
/// 0.152 EV.
#[test]
fn look_seam_reports_a_planted_roll() {
    let began = Instant::now();
    let files = seam_files();
    let tools = insv().tools();
    let (r, _) = seam_look(
        &tools,
        "the rolled project (768²)",
        json!({"project": files.rolled_project}),
    );
    eprintln!("the rolled project's seams entry: {}", r["seams"][0]);
    let seam = first_seam(&r);
    c0_reads(seam, 0.5).unwrap();
    names_roll(seam, -0.5).unwrap();
    timed_by_both(&r).unwrap();
    gains_reached(&r["seams"][0], &files.fixture.fixed_gains).unwrap();

    let (unrolled, _) = seam_look(
        &tools,
        "the unrolled project (768²)",
        json!({"project": files.unrolled_project}),
    );
    let still = first_seam(&unrolled);
    let missed = must_fail("the unrolled project's c0", c0_reads(still, 0.5));
    eprintln!("control, the unrolled project: {missed}");
    must_fail("the unrolled project's roll", names_roll(still, -0.5));
    let mut sourceless = r.clone();
    if let Some(t) = sourceless["tiles"][11].as_object_mut() {
        t.remove("source");
    }
    must_fail("a tile with no source", timed_by_both(&sourceless));
    let (auto, _) = seam_look(
        &tools,
        "the rolled project's Auto twin (768²)",
        json!({"project": files.rolled_auto, "times": ["0"]}),
    );
    let missed = must_fail(
        "the Auto twin through the Fixed gains",
        gains_reached(&auto["seams"][0], &files.fixture.fixed_gains),
    );
    eprintln!("control, the Auto twin: {missed}");
    eprintln!(
        "look_seam_reports_a_planted_roll: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// That `tiles` are mode seam's, `times` times of twelve: each time's
/// places in [`PLACES`]' order, and at each its lenses and their
/// difference in [`SHOWS`]'.
fn in_seam_order(tiles: &[Value], times: usize) -> Result<(), String> {
    let want: Vec<(&str, &str)> = (0..times)
        .flat_map(|_| {
            PLACES
                .iter()
                .flat_map(|&p| SHOWS.iter().map(move |&s| (p, s)))
        })
        .collect();
    let got: Vec<(&str, &str)> = tiles
        .iter()
        .map(|t| {
            (
                t["place"].as_str().unwrap_or(""),
                t["shows"].as_str().unwrap_or(""),
            )
        })
        .collect();
    if got == want {
        Ok(())
    } else {
        Err(format!("{got:?}"))
    }
}

/// That each difference tile in `tiles` (in seam order, three a place)
/// is, channel for channel, min(255, `gain` × |a − b|) of its place's two
/// lens tiles in `img`.
fn differences_hold(img: &image::RgbImage, tiles: &[Value], gain: f64) -> Result<(), String> {
    for place in tiles.chunks(3) {
        let [a, b, d] = place else {
            return Err(format!("{} tiles left over", place.len()));
        };
        let (a, b, d) = (picture_of(img, a), picture_of(img, b), picture_of(img, d));
        if a.len() != d.len() || b.len() != d.len() {
            return Err(format!("sizes {}, {} and {}", a.len(), b.len(), d.len()));
        }
        let off = a
            .iter()
            .zip(&b)
            .zip(&d)
            .filter(|&((&x, &y), &z)| (f64::from(x.abs_diff(y)) * gain).min(255.0) as u8 != z)
            .count();
        if off > 0 {
            return Err(format!(
                "{off} of {} channels at {} aren't × {gain}",
                d.len(),
                place[2]["place"]
            ));
        }
    }
    Ok(())
}

/// The most of what either of a place's lens tiles lights that one may
/// light: each lens sees about half of a 90° view on the seam (shares of
/// 0.568 to 0.574 measured), so a tile lit wherever either lens sees,
/// share 1, is no lens alone.
const LIT_AT_MOST: f64 = 0.8;

/// That `a` and `b`, two tiles' pictures, are each lit (a channel above
/// [`DARK`]) on at least a quarter of the pixels where either is, and on
/// at most [`LIT_AT_MOST`] of them: their two shares.
fn both_lit(a: &[u8], b: &[u8]) -> Result<(f64, f64), String> {
    let lit = |p: &[u8]| p.iter().any(|&c| c > DARK);
    let (mut either, mut on_a, mut on_b) = (0usize, 0usize, 0usize);
    for (pa, pb) in a.chunks(3).zip(b.chunks(3)) {
        let (la, lb) = (lit(pa), lit(pb));
        either += usize::from(la || lb);
        on_a += usize::from(la);
        on_b += usize::from(lb);
    }
    let share = |n: usize| n as f64 / either.max(1) as f64;
    let shares = (share(on_a), share(on_b));
    let held = |s: f64| (0.25..=LIT_AT_MOST).contains(&s);
    if either > 0 && held(shares.0) && held(shares.1) {
        Ok(shares)
    } else {
        Err(format!(
            "lit on {on_a} and {on_b} of {either} (shares {:.3} and {:.3})",
            shares.0, shares.1
        ))
    }
}

/// The view a seam tile's `view` names, as look's face camera renders it:
/// rectilinear, `fov` across, turned by its yaw, pitch and roll.
fn tile_view(t: &Value) -> ViewParams {
    let v = &t["view"];
    assert_eq!(v["projection"], "rectilinear", "{t}");
    let deg = |k: &str| v[k].as_f64().unwrap_or_else(|| panic!("no {k}: {t}"));
    ViewParams::new(
        Ypr::from_degrees(deg("yaw"), deg("pitch"), deg("roll")).to_quat(),
        Lens::new(LensProjection::Rectilinear, deg("fov").to_radians()),
    )
}

/// How far from a pixel's centre, in pixels, [`only_lens`] looks to each
/// side: a tile's pixel is about 2.7 of the 768² lens's texels, and the
/// render's mask, at the LOD its footprint gives, is a texel or two
/// inside `Rig::covers` at LOD 0.
const EDGE_PX: f64 = 1.5;

/// Where in a `size` tile through `view` only one of `rig`'s lenses
/// sees: each pixel's calibration block, 0 or 1, where that block's mask
/// covers the pixel's centre and the other's doesn't (`Rig::covers` at
/// LOD 0), and the same holds [`EDGE_PX`] to its left, right, top and
/// bottom, so that no pixel within about a pixel of either mask's edge
/// counts; `None` elsewhere. Row by row, as a tile's pictures are.
fn only_lens(rig: &Rig, view: &ViewParams, (w, h): (u32, u32)) -> Vec<Option<usize>> {
    let only = |x: f64, y: f64| {
        let d = view.dir((w, h), x, y);
        match (rig.covers(0, d, 0.0), rig.covers(1, d, 0.0)) {
            (true, false) => Some(0),
            (false, true) => Some(1),
            _ => None,
        }
    };
    let side = [
        (EDGE_PX, 0.0),
        (-EDGE_PX, 0.0),
        (0.0, EDGE_PX),
        (0.0, -EDGE_PX),
    ];
    (0..h)
        .flat_map(|j| (0..w).map(move |i| (i, j)))
        .map(|(i, j)| {
            let (x, y) = (f64::from(i) + 0.5, f64::from(j) + 0.5);
            let at = only(x, y)?;
            side.iter()
                .all(|&(dx, dy)| only(x + dx, y + dy) == Some(at))
                .then_some(at)
        })
        .collect()
}

/// The least share of the pixels only its own block sees that a lens
/// tile must light, and of those only the other block sees that it must
/// leave dark.
const OWNS: f64 = 0.95;

/// The fewest pixels [`lens_owns`] takes as a block's own: a place on the
/// seam has thousands of each.
const OWN_PIXELS: usize = 1000;

/// That `a`, lens A's tile, shows calibration block 0 and `b`, lens B's,
/// block 1, by `only` ([`only_lens`] of the tiles' view): each lit (a
/// channel above [`DARK`]) on at least [`OWNS`] of the pixels only its
/// own block sees, and dark on at least [`OWNS`] of those only the other
/// block sees, each block seeing at least [`OWN_PIXELS`] alone. Its four
/// shares: A lit where block 0 alone sees, A dark where block 1 alone
/// does, B lit where block 1 alone does and B dark where block 0 alone
/// does.
fn lens_owns(a: &[u8], b: &[u8], only: &[Option<usize>]) -> Result<[f64; 4], String> {
    let lit = |p: &[u8], i: usize| p[3 * i..3 * i + 3].iter().any(|&c| c > DARK);
    let alone = |block: usize| -> Vec<usize> {
        only.iter()
            .enumerate()
            .filter(|&(_, o)| *o == Some(block))
            .map(|(i, _)| i)
            .collect()
    };
    let (zero, one) = (alone(0), alone(1));
    if zero.len() < OWN_PIXELS || one.len() < OWN_PIXELS {
        return Err(format!(
            "block 0 alone sees {} pixels and block 1 alone {}, under {OWN_PIXELS}",
            zero.len(),
            one.len()
        ));
    }
    let share = |px: &[usize], f: &dyn Fn(usize) -> bool| {
        px.iter().filter(|&&i| f(i)).count() as f64 / px.len() as f64
    };
    let shares = [
        share(&zero, &|i| lit(a, i)),
        share(&one, &|i| !lit(a, i)),
        share(&one, &|i| lit(b, i)),
        share(&zero, &|i| !lit(b, i)),
    ];
    if shares.iter().all(|&s| s >= OWNS) {
        Ok(shares)
    } else {
        Err(format!(
            "lens A lit on {:.3} of block 0's own {} pixels and dark on {:.3} of block 1's own \
             {}; lens B lit on {:.3} of block 1's and dark on {:.3} of block 0's, under {OWNS}",
            shares[0],
            zero.len(),
            shares[1],
            one.len(),
            shares[2],
            shares[3]
        ))
    }
}

/// `p` and `q`, two tiles' pictures, channel by channel the larger: lit
/// wherever either is, as a tile of the whole stitch would be.
fn lit_either(p: &[u8], q: &[u8]) -> Vec<u8> {
    p.iter().zip(q).map(|(&x, &y)| x.max(y)).collect()
}

/// `look` with `project` in mode seam at two times, as PNG: 24 tiles in
/// place and show order, each difference tile min(255, 4 × |A − B|) of
/// its place's lens tiles pixel for pixel, both lenses lit on a quarter to
/// [`LIT_AT_MOST`] of what either lights at each place (each sees about
/// half of a 90° view on the seam), and each lens tile its own block's
/// ([`lens_owns`]): lens A lit where only block 0 sees and dark where
/// only block 1 does, lens B the other way round, by `Rig::covers` of the
/// reference rig (`sphere_rig` of synth's truth under the fixture's tune,
/// never the project's) through each tile's own `view`. Controls: the
/// same tiles at × 8 (mode 7's gain), which differs where a place's
/// lenses differ by 1 to 63 codes; the tiles in reverse order; a lens
/// tile beside an all-black one; the place's two lens tiles swapped,
/// through [`lens_owns`]; and lens A beside a tile lit wherever either
/// lens sees ([`lit_either`]), through [`lens_owns`] and the bounded
/// [`both_lit`].
#[test]
fn look_seam_tiles_both_side_seams_and_both_poles() {
    let began = Instant::now();
    let files = seam_files();
    let (r, images) = seam_look(
        &insv().tools(),
        "the rolled project at two times (768²)",
        json!({"project": files.rolled_project, "times": ["0", "1f"], "format": "png"}),
    );
    let img = png(&images);
    let tiles = r["tiles"].as_array().unwrap();
    assert_eq!(tiles.len(), 24, "{r}");
    in_seam_order(tiles, 2).unwrap();
    differences_hold(&img, tiles, DIFF_GAIN).unwrap();
    let f = &files.fixture;
    let rig = sphere_rig(&x5_like(), &f.spec.calib, &f.tune, f.front_track, f.sides).unwrap();
    // Where one lens alone sees, by place: both times share each place's
    // view.
    let mut alone: Vec<(Value, Vec<Option<usize>>)> = Vec::new();
    for place in tiles.chunks(3) {
        let (a, b, d) = (
            picture_of(&img, &place[0]),
            picture_of(&img, &place[1]),
            picture_of(&img, &place[2]),
        );
        let count = |p: &[u8], f: &dyn Fn(&[u8]) -> bool| p.chunks(3).filter(|&x| f(x)).count();
        let lit = |x: &[u8]| x.iter().any(|&c| c > DARK);
        let saturated = |x: &[u8]| x.contains(&255);
        let shares = both_lit(&a, &b).unwrap();
        let view = &place[0]["view"];
        let only = match alone.iter().find(|(v, _)| v == view) {
            Some((_, only)) => only,
            None => {
                let [_, _, w, h] = rect(&place[0]);
                alone.push((view.clone(), only_lens(&rig, &tile_view(&place[0]), (w, h))));
                &alone[alone.len() - 1].1
            }
        };
        let owned = lens_owns(&a, &b, only).unwrap();
        eprintln!(
            "{} at {}: lens A lit on {}, lens B on {} of {} pixels (shares {:.3} and {:.3}); \
             the difference saturated on {}",
            place[0]["place"],
            place[0]["time"]["exact"],
            count(&a, &lit),
            count(&b, &lit),
            a.len() / 3,
            shares.0,
            shares.1,
            count(&d, &saturated),
        );
        eprintln!(
            "  block 0 alone sees {} pixels and block 1 alone {}: lens A lit on {:.4} of block \
             0's and dark on {:.4} of block 1's, lens B lit on {:.4} of block 1's and dark on \
             {:.4} of block 0's",
            only.iter().filter(|o| **o == Some(0)).count(),
            only.iter().filter(|o| **o == Some(1)).count(),
            owned[0],
            owned[1],
            owned[2],
            owned[3],
        );
        must_fail(
            "a lens beside a black tile",
            both_lit(&a, &vec![0; a.len()]),
        );
        let swapped = must_fail("the lens tiles swapped", lens_owns(&b, &a, only));
        let stitch = lit_either(&a, &b);
        let wide = must_fail("lens A beside the stitch", lens_owns(&a, &stitch, only));
        let wide_lit = must_fail("lens A beside the stitch, lit", both_lit(&a, &stitch));
        eprintln!("  controls: swapped: {swapped}; beside the stitch: {wide}; lit: {wide_lit}");
    }
    let missed = must_fail("× 8", differences_hold(&img, tiles, 2.0 * DIFF_GAIN));
    eprintln!("control, × 8: {missed}");
    let reversed: Vec<Value> = tiles.iter().rev().cloned().collect();
    must_fail("the tiles reversed", in_seam_order(&reversed, 2));
    eprintln!(
        "look_seam_tiles_both_side_seams_and_both_poles: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// That `seam` reads clean: |c0| ≤ 0.05° and nothing named.
fn reads_clean(seam: &Value) -> Result<(), String> {
    match seam["terms_deg"][5].as_f64() {
        Some(c0) if c0.abs() <= 0.05 && seam["dominant"].is_null() => Ok(()),
        _ => Err(format!("not clean: {seam}")),
    }
}

/// That `seam` names a roll: dominant `c0`, with c0 `sign`ed, and a hint
/// line saying "roll".
fn names_a_roll(seam: &Value, sign: f64) -> Result<(), String> {
    let signed = seam["terms_deg"][5]
        .as_f64()
        .is_some_and(|c0| c0 * sign > 0.0);
    let said = seam["hint_line"]
        .as_str()
        .is_some_and(|l| l.contains("roll"));
    if seam["dominant"] == "c0" && signed && said {
        Ok(())
    } else {
        Err(format!("no roll of sign {sign}: {seam}"))
    }
}

/// `look` on the X5 row's own file in mode seam (the file's stitch: the
/// table's row through `PairOptions::default()`, q 0.5 m⁻¹, the scene's
/// 2 m): `x5_row_spec(0.0)`'s reads clean, |c0| ≤ 0.05° with nothing
/// named, and `x5_row_spec(0.5)`'s names lens B's roll. The look's seam is
/// `StillPair::reading` of the same frames with its line and hint line,
/// whose own time is printed apart from the call's. Control: the 0.5°
/// file through the clean check.
#[test]
fn look_seam_on_an_insv_reads_the_rows_seam() {
    let began = Instant::now();
    let files = seam_files();
    let tools = insv().tools();
    let (clean, _) = seam_look(
        &tools,
        "x5_row_spec(0.0)'s file (768²)",
        json!({"file": files.clean}),
    );
    let seam = first_seam(&clean);
    eprintln!("x5_row_spec(0.0)'s seams entry: {}", clean["seams"][0]);
    reads_clean(seam).unwrap();
    let (rolled, _) = seam_look(
        &tools,
        "x5_row_spec(0.5)'s file (768²)",
        json!({"file": files.rolled}),
    );
    let rolled_seam = first_seam(&rolled);
    eprintln!("x5_row_spec(0.5)'s seams entry: {}", rolled["seams"][0]);
    names_a_roll(rolled_seam, 1.0).unwrap();
    let missed = must_fail("the 0.5° file", reads_clean(rolled_seam));
    eprintln!("control, the 0.5° file: {missed}");

    // The reading itself, on the same frames as look decodes them.
    let gpu = still::gpu(
        &AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto),
        &Options::default(),
    )
    .unwrap();
    let source = StopSource::new();
    let stop = still::Stop::of(&source);
    let src = Source::path(&files.clean);
    let report = still::probe_report(src, &stop).unwrap();
    let mut pair = Still::open_pair(
        src,
        &report,
        Some(&gpu),
        &Options::default(),
        &PairOptions::default(),
        &stop,
        &mut Vec::new(),
    )
    .unwrap();
    let d = pair
        .seek(TimeSpec::default(), SeekMode::Exact, &mut Vec::new())
        .unwrap();
    let read = Instant::now();
    let reading = pair.reading(&d).unwrap();
    eprintln!(
        "StillPair::reading of x5_row_spec(0.0)'s first frame: {:.3} s",
        read.elapsed().as_secs_f64()
    );
    let mut own = serde_json::to_value(&reading).unwrap();
    own["line"] = json!(reading.line());
    own["hint_line"] = json!(reading.hint_line());
    assert_eq!(seam, &own, "look's seam isn't the pair's reading");
    for (name, s) in [
        ("x5_row_spec(0.0)", seam),
        ("x5_row_spec(0.5)", rolled_seam),
    ] {
        eprintln!(
            "{name}: rest_rms_deg {}, median_ncc {}, valid_bins {}, informed_bins {}; {}",
            s["rest_rms_deg"], s["median_ncc"], s["valid_bins"], s["informed_bins"], s["line"]
        );
    }
    eprintln!(
        "look_seam_on_an_insv_reads_the_rows_seam: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// That `got` is refused with `code` at `arg`, its message holding
/// `words`, and its next `next` where one is given.
fn refused_so(
    got: &Result<(Value, Vec<Image>), ToolError>,
    code: &str,
    arg: &str,
    words: &str,
    next: Option<&str>,
) -> Result<(), String> {
    match got {
        Err(e)
            if e.code == code
                && e.argument.as_deref() == Some(arg)
                && e.message.contains(words)
                && next.is_none_or(|n| e.next.as_deref() == Some(n)) =>
        {
            Ok(())
        }
        Err(e) => Err(format!("{e:?}")),
        Ok((r, _)) => Err(format!(
            "answered with {} tiles",
            r["tiles"].as_array().map_or(0, Vec::len)
        )),
    }
}

/// That `e`, as an agent reads it, names none of the test's files: an
/// error names a project's media by id and a file by its argument (F051).
fn names_no_file(e: &ToolError) -> Result<(), String> {
    let json = e.to_json().to_string();
    match ["grid.mp4", ".insv", ".spherecut"]
        .into_iter()
        .find(|f| json.contains(f))
    {
        Some(f) => Err(format!("a file ({f}) named in an error: {json}")),
        None => Ok(()),
    }
}

/// The `next` of a refusal whose file shows its lenses only in `look`'s
/// raw mode, as `tests/project.rs` has it.
const RAW_VIEW: &str = "look at the file itself with mode \"raw\"";

/// What mode seam's refusal of a file that is no Insta360 camera's pair
/// says is valid.
const SEAM_VALID: &str = "an Insta360 camera's two-lens file, or a project of one";

/// The `next` of mode seam's refusal of a file that isn't a tagged
/// equirect and has no lenses to show: what mode raw shows.
const AS_CODED: &str = "mode raw shows the picture as coded";

/// The `next` mode seam's refusal of a tagged equirect gives: the modes
/// that look at one.
const LOOKS_AT_IT: &str = "mode view, sphere or sheet looks at it";

/// That `got` is refused with `valid` as what is valid.
fn valid_is(got: &Result<(Value, Vec<Image>), ToolError>, valid: &str) -> Result<(), String> {
    match got {
        Err(e) if e.valid.as_deref() == Some(valid) => Ok(()),
        Err(e) => Err(format!("valid {:?}", e.valid)),
        Ok(_) => Err("answered".to_owned()),
    }
}

/// Mode seam refuses what it can't measure, each with its code, argument
/// and words: a tagged equirect file of one stream, sent to the modes
/// that look at one; an untagged 2:1 file and an X5's LRV, each named in
/// still's words for what it is and sent to mode raw, which shows the
/// picture as coded, since view, sphere and sheet refuse them too
/// (not_equirect); a pair with no calibration and a camera the table
/// refuses (no stitch to measure, in still's words without "shown as its
/// lenses"), all at `mode`; a file with no video stream (an AAC stream
/// alone, as the CLI's `tests/doctor.rs` makes one) at `file`, in look's
/// words for one (no_video), sent to probe; a project of one equirect at
/// `mode`; a project of a camera the table refuses (SKILL.md's step 1)
/// and one of a pair whose lenses the frame lock refuses, each at
/// `project` in the export's words (not_equirect); and before any file
/// opens, a view, `assume_equirect` and three times. The four files that
/// are no Insta360 pair give [`SEAM_VALID`] as what is valid. Controls:
/// each request made valid (`InsvSpec::small()`'s file for the file
/// rows, at 384², whose call's time and reading are printed; the tagged
/// file for the untagged one; the LRV's own master for the LRV; the clip
/// the audio came from, its video stream kept, for the file with none;
/// the rolled project for the equirect one and the refused camera's; the
/// lock's row with the lock's comparison off on this thread; the view
/// taken out, `assume_equirect` false and two times), each answering or
/// refused otherwise, through the same check; the untagged row through
/// the next it gave before (the tagged file's); and the uncalibrated
/// pair's refusal through the valid check. No refusal names a file
/// (F051); its control is the lock's refusal worded by its file's path.
#[test]
fn look_seam_refuses_what_it_cannot_measure() {
    use spherecut_export::source::switch;

    let began = Instant::now();
    let files = seam_files();
    let dir = TempDir::new("seam-refused");
    let writing = dir.writing();
    let clip = grid(&dir.0, "grid", (256, 128), 4, false);
    let project = |name: &str, media: &Path| {
        let p = dir.0.join(name);
        let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
        writing
            .call(
                "project",
                json!({"file": p, "create": {"media": media}}),
                &cx,
            )
            .unwrap();
        p
    };
    let equirect = project("equirect.spherecut", &clip);
    let stss = InsvSpec {
        fault: Some(InsvFault::StssDiffer),
        frames: 4,
        ..InsvSpec::small()
    };
    let with_lrv = InsvSpec {
        frames: 2,
        lrv: Some(LrvSpec {
            side: 64,
            quality: Quality::Lossless,
        }),
        ..InsvSpec::small()
    };
    // A camera the table refuses, as tests/project.rs writes one: made a
    // project, it has the camera's dual-fisheye source (amendment 11).
    let mut refused_spec = InsvSpec {
        frames: 2,
        ..InsvSpec::small()
    };
    let named = refused_spec
        .records
        .metadata
        .iter_mut()
        .find(|f| f.number == 2);
    *named.unwrap() = Field::string(2, known::REFUSED_FIELD_2);
    let (stss_file, with_lrv, refused_master, (with_audio, audio)) = std::thread::scope(|s| {
        let stss = s.spawn(|| write_insv(&stss, &dir.0.join("stss")).unwrap().master);
        let with_lrv = s.spawn(|| write_insv(&with_lrv, &dir.0.join("lrv")).unwrap());
        let refused = s.spawn(|| {
            write_insv(&refused_spec, &dir.0.join("refused"))
                .unwrap()
                .master
        });
        let audio = s.spawn(|| audio_only(&dir.0));
        (
            stss.join().unwrap(),
            with_lrv.join().unwrap(),
            refused.join().unwrap(),
            audio.join().unwrap(),
        )
    });
    let lrv = with_lrv.lrv.clone().expect("the spec asked for an LRV");
    let plain = grid(&dir.0, "plain", (256, 128), 4, true);
    let unlocked = project("stss.spherecut", &stss_file);
    let refused_project = project("refused.spherecut", &refused_master);
    let seam = |tools: &Spherecut, args: Value| {
        let mut args = args;
        args["mode"] = json!("seam");
        look(tools, args)
    };
    let why = known::lookup(known::REFUSED_FIELD_2, "")
        .refusal()
        .expect("the row refuses");
    let insvs = insv().tools();
    let small = |extra: Value| {
        let mut args = json!({"file": insv().small});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        args
    };

    let one_stream = seam(&dir.tools(), json!({"file": clip}));
    let untagged = seam(&dir.tools(), json!({"file": plain}));
    let companion = seam(&dir.tools(), json!({"file": lrv}));
    let uncalibrated = seam(&insvs, json!({"file": insv().uncalibrated}));
    let refused = seam(&insvs, json!({"file": refused_file()}));
    let no_video = seam(&dir.tools(), json!({"file": audio}));
    let flat = seam(&dir.tools(), json!({"project": equirect}));
    let refused_whole = seam(&dir.tools(), json!({"project": refused_project}));
    let table_words =
        Refusal::CameraRefused { why: why.clone() }.message(Path::new("the project's media 1"));
    let locked_out = seam(&dir.tools(), json!({"project": unlocked}));
    let lock_words =
        Refusal::LensesDontLock { field: "stss" }.message(Path::new("the project's media 1"));
    let viewed = seam(&insvs, small(json!({"view": {"yaw": 90}})));
    let assumed = seam(&insvs, small(json!({"assume_equirect": true})));
    let three = seam(&insvs, small(json!({"times": ["0", "1f", "2f"]})));
    let untagged_words = "the file is 256x128, 2:1, but has no spherical metadata, so it may not \
                          be an equirect; seam measures where an Insta360 camera's two lenses meet";
    let rows: [(&str, &_, &str, &str, String, Option<&str>); 12] = [
        (
            "one stream",
            &one_stream,
            codes::BAD_ARGUMENT,
            "mode",
            "isn't a camera's pair of lenses (it has 1 video stream)".to_owned(),
            Some(LOOKS_AT_IT),
        ),
        (
            "an untagged file",
            &untagged,
            codes::BAD_ARGUMENT,
            "mode",
            untagged_words.to_owned(),
            Some(AS_CODED),
        ),
        (
            "an LRV",
            &companion,
            codes::BAD_ARGUMENT,
            "mode",
            "the file is Insta360 low-resolution companion (an LRV proxy), not a stitched \
             equirect: M3 uses these as proxies; seam measures where an Insta360 camera's two \
             lenses meet"
                .to_owned(),
            Some(AS_CODED),
        ),
        (
            "no video stream",
            &no_video,
            codes::NO_VIDEO,
            "file",
            "has no video stream".to_owned(),
            Some("probe it"),
        ),
        (
            "no calibration",
            &uncalibrated,
            codes::BAD_ARGUMENT,
            "mode",
            "with no calibration: seam has no stitch to measure".to_owned(),
            Some("mode raw shows its lenses"),
        ),
        (
            "a refused camera",
            &refused,
            codes::BAD_ARGUMENT,
            "mode",
            format!("that isn't stitched ({why}): seam has no stitch to measure"),
            Some("mode raw shows its lenses"),
        ),
        (
            "an equirect project",
            &flat,
            codes::BAD_ARGUMENT,
            "mode",
            "the project's media is one equirect picture".to_owned(),
            Some("look at the project with mode view or sheet"),
        ),
        (
            "a refused camera's project",
            &refused_whole,
            codes::NOT_EQUIRECT,
            "project",
            table_words.clone(),
            Some("look at the project's media file to see its lenses"),
        ),
        (
            "a pair the lock refuses",
            &locked_out,
            codes::NOT_EQUIRECT,
            "project",
            lock_words.clone(),
            Some(RAW_VIEW),
        ),
        (
            "a view",
            &viewed,
            codes::BAD_ARGUMENT,
            "view",
            "isn't used by mode seam".to_owned(),
            None,
        ),
        (
            "assume_equirect",
            &assumed,
            codes::BAD_ARGUMENT,
            "assume_equirect",
            "isn't used by mode seam: seam measures a camera's two lenses as they are stitched"
                .to_owned(),
            None,
        ),
        (
            "three times",
            &three,
            codes::OUT_OF_RANGE,
            "times",
            "seam takes 2 times at most, twelve tiles each".to_owned(),
            None,
        ),
    ];
    for (name, got, code, arg, words, next) in &rows {
        refused_so(got, code, arg, words, *next).unwrap_or_else(|e| panic!("{name}: {e}"));
        let e = got.as_ref().err().unwrap();
        eprintln!(
            "{name}: {} at {:?}: {:?}; valid {:?}; next {:?}",
            e.code, e.argument, e.message, e.valid, e.next
        );
        names_no_file(e).unwrap_or_else(|m| panic!("{name}: {m}"));
    }
    for (name, got) in [
        ("one stream", &one_stream),
        ("an untagged file", &untagged),
        ("an LRV", &companion),
        ("no video stream", &no_video),
    ] {
        valid_is(got, SEAM_VALID).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    let missed = must_fail(
        "the uncalibrated pair's refusal through the valid check",
        valid_is(&uncalibrated, SEAM_VALID),
    );
    eprintln!("control, the uncalibrated pair's valid: {missed}");
    // Control: the untagged file sent where the tagged one is, as it was
    // before, to modes that refuse it.
    let missed = must_fail(
        "the untagged file sent to view, sphere or sheet",
        refused_so(
            &untagged,
            codes::BAD_ARGUMENT,
            "mode",
            untagged_words,
            Some(LOOKS_AT_IT),
        ),
    );
    eprintln!("control, the untagged file's old next: {missed}");
    // Control: the lock's row worded by its file's path, as F051 forbids.
    let named = must_fail(
        "a refusal that names its file",
        names_no_file(
            &ToolError::new(
                codes::NOT_EQUIRECT,
                Refusal::LensesDontLock { field: "stss" }.message(&stss_file),
            )
            .at("project"),
        ),
    );
    eprintln!("control, a refusal that names its file: {named}");

    // Controls: each request made valid.
    let at_small = Instant::now();
    let valid = seam(&insvs, small(json!({})));
    let took = at_small.elapsed().as_secs_f64();
    {
        let (r, _) = valid.as_ref().expect("InsvSpec::small()'s file answers");
        let s = first_seam(r);
        eprintln!(
            "look seam on InsvSpec::small()'s file (384²): {took:.3} s, tier {}, valid_bins {}, \
             median_ncc {}; {}",
            s["tier"], s["valid_bins"], s["median_ncc"], s["line"]
        );
    }
    let two = seam(&insvs, small(json!({"times": ["0", "1f"]})));
    let lrv_master = seam(&dir.tools(), json!({"file": with_lrv.master}));
    let rolled = seam(&insvs, json!({"project": files.rolled_project}));
    let unswitched = {
        let _skipping = switch::skip(switch::ALL);
        seam(&dir.tools(), json!({"project": unlocked}))
    };
    for (name, control) in [
        ("two times", &two),
        ("the LRV's master", &lrv_master),
        ("the rolled project", &rolled),
        ("the lock's row with the lock's comparison off", &unswitched),
    ] {
        let (r, _) = control
            .as_ref()
            .unwrap_or_else(|e| panic!("{name} answers: {e:?}"));
        eprintln!(
            "{name}: {} tiles",
            r["tiles"].as_array().map_or(0, Vec::len)
        );
    }
    let with_video = seam(&dir.tools(), json!({"file": with_audio}));
    let controls = [
        &valid,
        &one_stream,
        &lrv_master,
        &with_video,
        &valid,
        &valid,
        &rolled,
        &rolled,
        &unswitched,
        &valid,
        &valid,
        &two,
    ];
    for ((name, _, code, arg, words, next), control) in rows.iter().zip(controls) {
        let missed = must_fail(
            &format!("{name}, made valid"),
            refused_so(control, code, arg, words, *next),
        );
        eprintln!("control, {name} made valid: {missed}");
    }
    eprintln!(
        "look_seam_refuses_what_it_cannot_measure: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}
