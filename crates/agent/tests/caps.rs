//! The caps through the agents' tools (M3 plan 18.3, D76): `look` of a
//! capped project, a render that opens its patch by its `/proc` path and
//! names no path, a patch gone before the call, `check` refusing a
//! changed patch, and a capped still without a GPU drawn on the CPU
//! reference.
//!
//! Each project is an equirect clip of synth's, made by `project
//! create`, rendered as a 3840-wide equirect so that the bottom rows of
//! every frame are its nadir cap; its nadir a glyph patch PNG written at
//! run time, its zenith a fill.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::still::{self, Draw, Look, Still};
use spherecut_agent::tools::Spherecut;
use spherecut_agent::{Roots, ToolError};
use spherecut_core::cancel::StopSource;
use spherecut_core::project::{Caps, Project, file};
use spherecut_core::{StopToken, TimeSpec};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, NextFrame, SeekMode, VideoRequest};
use spherecut_render::caps::{CapsSpec, patch_png};
use spherecut_render::compare::{Plane, psnr_plane};
use spherecut_render::output::frame_views_at;
use spherecut_render::project::OutKind;
use spherecut_render::{
    AdapterChoice, Depth, Filter, Gpu, Image, LensFrame, Placement, PlaneSource, SourceFrames,
    StillOptions, StillRenderer, ViewParams,
};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::perspective::{Lens, Projection};
use spherecut_synth::media::{self, Spec};
use spherecut_testkit::control::must_fail;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, printing as it ends how long the test took and how
/// long the suite has run.
struct Timed(&'static str, Instant);

impl Drop for Timed {
    fn drop(&mut self) {
        let began = BEGAN.get().copied().unwrap_or(self.1);
        eprintln!(
            "{}: {:.2} s (the suite at {:.2} s)",
            self.0,
            self.1.elapsed().as_secs_f64(),
            began.elapsed().as_secs_f64()
        );
    }
}

fn timed(name: &'static str) -> Timed {
    BEGAN.get_or_init(Instant::now);
    Timed(name, Instant::now())
}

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
            .join(format!("caps-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }
}

fn call(tools: &Spherecut, tool: &str, args: Value) -> Result<Value, ToolError> {
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    tools.call(tool, args, &cx).map(|o| o.result)
}

fn ok(tools: &Spherecut, tool: &str, args: Value) -> Value {
    call(tools, tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e:?}"))
}

/// A glyph patch PNG `side` pixels a side, as synth draws the glyph.
fn glyph_png(side: u32) -> Vec<u8> {
    patch_png(side, side, &spherecut_synth::glyph_rgba(side)).unwrap()
}

/// A capped project: synth's 256 × 128 equirect clip of ten frames, its
/// project made by `project create` beneath the root, its output a
/// 3840-wide equirect, its nadir a 64² glyph patch at `logos/logo.png`
/// (set through `set_caps`, which fills the fingerprint) and its zenith
/// a fill.
struct Capped {
    dir: TempDir,
    tools: Spherecut,
    clip: PathBuf,
    project: PathBuf,
    logo: PathBuf,
}

impl Capped {
    fn new(name: &str) -> Capped {
        let dir = TempDir::new(name);
        let spec = Spec {
            name: "clip".into(),
            width: 256,
            height: 128,
            frames: 10,
            spherical: true,
            ..Spec::default()
        };
        let clip = media::write(&spec, &dir.path("clips")).unwrap();
        let tools = Spherecut::new(Roots::new(std::slice::from_ref(&dir.0), Some(&dir.0)).unwrap());
        let project = dir.path("cut.spherecut");
        ok(
            &tools,
            "project",
            json!({"file": project, "create": {"media": clip}}),
        );
        let logo = dir.path("logos/logo.png");
        std::fs::create_dir_all(logo.parent().unwrap()).unwrap();
        std::fs::write(&logo, glyph_png(64)).unwrap();
        let p = file::load(&project).unwrap();
        let (media, sequence) = (p.media()[0].id.0, p.the_sequence().id.0);
        ok(
            &tools,
            "edit",
            json!({"file": project, "edits": [
                {"op": "set_output", "sequence": sequence,
                 "output": {"kind": "equirect", "width": 3840,
                            "orientation": {"ypr_deg": [0, 0, 0]}}},
            ]}),
        );
        // The caps in an edit of their own, so one undo takes off only them.
        ok(
            &tools,
            "edit",
            json!({"file": project, "edits": [
                {"op": "set_caps", "media": media, "caps": {
                    "nadir": {"mode": {"kind": "patch", "path": "logos/logo.png"},
                              "cap_deg": 30, "edge_deg": 2, "rotation_deg": 20},
                    "zenith": {"mode": {"kind": "fill", "ring_deg": 2},
                               "cap_deg": 15, "edge_deg": 1, "rotation_deg": 0}}},
            ]}),
        );
        Capped {
            dir,
            tools,
            clip,
            project,
            logo,
        }
    }

    fn load(&self) -> Project {
        file::load(&self.project).unwrap()
    }

    /// The media's caps loaded by the test itself, from the paths the
    /// project holds.
    fn spec(&self) -> CapsSpec {
        CapsSpec::load(&self.load().media()[0].caps, |_, p| p.to_owned()).unwrap()
    }
}

/// The GPU the tests render on: lavapipe, as the agent's own `look` takes
/// it from the environment.
fn gpu() -> Gpu {
    still::gpu(
        &AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto),
        &still::Options::default(),
    )
    .unwrap()
}

/// look of `capped`'s project at its first frame as a PNG at size 256:
/// the tile's pixels and size.
fn look_tile(capped: &Capped, name: &str) -> (Vec<u8>, (u32, u32)) {
    let out = capped.dir.path(name);
    let r = ok(
        &capped.tools,
        "look",
        json!({"project": capped.project, "times": ["0f"], "size": 256,
               "format": "png", "output": out}),
    );
    let tile = &r["tiles"][0];
    let rect: Vec<u32> = tile["rect"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u32)
        .collect();
    let [x, y, w, h] = [rect[0], rect[1], rect[2], rect[3]];
    let png = image::open(&out).unwrap().to_rgb8();
    let png = &png;
    let shown = (y..y + h)
        .flat_map(|yy| (x..x + w).flat_map(move |xx| png.get_pixel(xx, yy).0))
        .collect();
    (shown, (w, h))
}

/// The test's own render of `capped`'s first frame at `size`, through the
/// views the project renders it through, the export's filter, 8 bits, on
/// `gpu`, with `spec`'s caps or none: `StillRenderer` of the clip's frame
/// decoded in software, nothing read from the agent's still.
fn reference(gpu: &Gpu, capped: &Capped, size: (u32, u32), spec: Option<&CapsSpec>) -> Vec<u8> {
    let p = capped.load();
    let mut d = FfmpegBackend::new()
        .open_video(&capped.clip, &VideoRequest::default())
        .unwrap();
    let frame = match d.next_frame(&StopToken::never()).unwrap() {
        NextFrame::Frame(f) => f,
        other => panic!("{other:?}"),
    };
    let sequence = p.the_sequence();
    let views = frame_views_at(
        &p.the_clip().view,
        p.targets(),
        &sequence.output,
        size,
        frame.time.to_secs_f64(),
        sequence.rate.frame_duration().to_secs_f64(),
        sequence.export.motion_blur,
    );
    let opts = StillOptions {
        filter: if gpu.caps.anisotropy {
            Filter::Anisotropic
        } else {
            Filter::Isotropic
        },
        depth: Depth::Eight,
        placement: Placement::FULL,
        ..StillOptions::default()
    };
    let mut renderer = StillRenderer::new(gpu);
    renderer.set_caps(gpu, spec).unwrap();
    let source = SourceFrames::One(LensFrame {
        frame: frame.as_ref(),
        from: PlaneSource::Bytes,
    });
    let image = renderer
        .render_blurred(gpu, source, &views.views, views.size, &opts)
        .unwrap();
    rgb8(&image)
}

/// An 8-bit image's RGB bytes.
fn rgb8(image: &Image) -> Vec<u8> {
    match &image.pixels {
        spherecut_render::Pixels::Rgb8(p) => p.clone(),
        other => panic!("not 8-bit RGB: {other:?}"),
    }
}

/// Whether `a` and `b` are within 1 LSB on every channel: the largest
/// difference, or where they differ by more.
fn within_1_lsb(a: &[u8], b: &[u8]) -> Result<u8, String> {
    if a.len() != b.len() {
        return Err(format!("{} bytes against {}", a.len(), b.len()));
    }
    let largest = a
        .iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(*y))
        .max()
        .unwrap_or(0);
    if largest <= 1 {
        Ok(largest)
    } else {
        let at = a
            .iter()
            .zip(b)
            .position(|(x, y)| x.abs_diff(*y) > 1)
            .unwrap();
        Err(format!("{largest} LSB apart, first at byte {at}"))
    }
}

/// The rows of a `size` equirect at or below `alpha_deg` from the nadir,
/// as RGB bytes of `rgb`.
fn nadir_rows(rgb: &[u8], size: (u32, u32), alpha_deg: f64) -> &[u8] {
    let rows = (f64::from(size.1) * alpha_deg / 180.0).floor() as usize;
    let row = size.0 as usize * 3;
    &rgb[rgb.len() - rows * row..]
}

/// `look` of a project whose media has a nadir patch draws its caps: the
/// tile is within 1 LSB of the test's own `StillRenderer` render with
/// the caps the test loaded itself, and inside the cap it differs from
/// the source's.
///
/// Control: the uncapped reference misses the tile; and the project with
/// its caps undone shows the source there (its tile matches the uncapped
/// reference, and misses the capped one).
#[test]
fn look_of_a_capped_project_shows_its_caps() {
    let _t = timed("look_of_a_capped_project_shows_its_caps");
    let capped = Capped::new("look");
    let gpu = gpu();
    let (shown, size) = look_tile(&capped, "look.png");
    let spec = capped.spec();
    let with = reference(&gpu, &capped, size, Some(&spec));
    let without = reference(&gpu, &capped, size, None);
    let largest = within_1_lsb(&shown, &with).unwrap();
    eprintln!(
        "look's {}x{} tile and the capped reference: {largest} LSB",
        size.0, size.1
    );
    let cap = |rgb: &[u8]| nadir_rows(rgb, size, 25.0).to_vec();
    assert_ne!(cap(&with), cap(&without), "the cap draws something");
    // Control: the uncapped reference.
    must_fail("the uncapped reference", within_1_lsb(&shown, &without));
    must_fail(
        "the uncapped reference inside the cap",
        within_1_lsb(&cap(&shown), &cap(&without)),
    );
    // The caps undone: the source.
    ok(&capped.tools, "undo", json!({"file": capped.project}));
    assert_eq!(capped.load().media()[0].caps, Caps::default());
    let (bare, _) = look_tile(&capped, "bare.png");
    within_1_lsb(&bare, &without).unwrap();
    must_fail(
        "the capped reference of the uncapped project",
        within_1_lsb(&bare, &with),
    );
}

/// A render opens its patch through the descriptor its call opened (its
/// `/proc` path, held by the job): deleting the PNG's name after the call
/// doesn't fail the render, and nothing the call or the job says names
/// the patch's path.
///
/// Control: the patch deleted before the call is refused
/// (`media_missing`) and nothing is written.
#[test]
fn a_render_opens_its_patch_by_its_proc_path_and_names_no_path() {
    let _t = timed("a_render_opens_its_patch_by_its_proc_path_and_names_no_path");
    let capped = Capped::new("render");
    let out = capped.dir.path("out.mp4");
    let render = || {
        call(
            &capped.tools,
            "render",
            json!({"project": capped.project, "output": out,
                   "range": {"to": "2f"}, "draft": true}),
        )
    };
    let r = render().unwrap();
    std::fs::remove_file(&capped.logo).unwrap();
    let done = ok(&capped.tools, "job", json!({"job": r["job"], "wait": 40}));
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["report"]["frames"], 2, "{done}");
    for said in [r.to_string(), done.to_string()] {
        assert!(!said.contains("logo"), "{said}");
        assert!(!said.contains("/proc/"), "{said}");
    }
    // Control: deleted before the call.
    std::fs::remove_file(&out).unwrap();
    let e = must_fail("a render whose patch was deleted before the call", render());
    assert_eq!(e.code, codes::MEDIA_MISSING, "{e:?}");
    assert!(!out.exists());
}

/// A patch gone before the call is refused alike by `look`, `compare`,
/// `check` and `render`, before any frame: `media_missing` at the
/// project's argument, naming the media by id and the pole, never the
/// path, with a `next`; nothing is written.
///
/// Control: the patch present, each of the four answers.
#[test]
fn a_patch_gone_before_the_call_is_media_missing() {
    let _t = timed("a_patch_gone_before_the_call_is_media_missing");
    let capped = Capped::new("gone");
    let id = capped.load().media()[0].id.0;
    let four = |capped: &Capped| {
        let p = &capped.project;
        [
            (
                "look",
                "project",
                json!({"project": p, "times": ["0f"], "size": 256,
                                       "format": "png", "output": capped.dir.path("l.png")}),
            ),
            (
                "compare",
                "against_project",
                json!({"file": capped.clip, "against_project": p, "times": ["0f"]}),
            ),
            ("check", "project", json!({"project": p})),
            (
                "render",
                "project",
                json!({"project": p, "output": capped.dir.path("o.mp4"),
                                         "range": {"to": "1f"}, "draft": true}),
            ),
        ]
        .map(|(tool, at, args)| (tool, at, call(&capped.tools, tool, args)))
    };
    let missing = |(tool, at, r): &(&str, &str, Result<Value, ToolError>)| match r {
        Err(e)
            if e.code == codes::MEDIA_MISSING
                && e.argument.as_deref() == Some(*at)
                && e.message == format!("the project's media {id}'s nadir patch isn't there")
                && e.next.is_some() =>
        {
            Ok(())
        }
        other => Err(format!("{tool}: {other:?}")),
    };
    // Control: present, each answers.
    let said = four(&capped);
    for s in &said {
        must_fail(&format!("{} with its patch present", s.0), missing(s));
    }
    if let (_, _, Ok(r)) = &said[3] {
        ok(&capped.tools, "job", json!({"job": r["job"], "wait": 40}));
    }
    for name in ["l.png", "o.mp4"] {
        std::fs::remove_file(capped.dir.path(name)).unwrap();
    }
    std::fs::remove_file(&capped.logo).unwrap();
    for s in &four(&capped) {
        missing(s).unwrap();
    }
    assert!(!capped.dir.path("l.png").exists());
    assert!(!capped.dir.path("o.mp4").exists());
}

/// `check` of a project whose patch PNG changed since its cap was set is
/// refused `media_changed`, "…isn't the file it was set with", naming
/// the media and the pole.
///
/// Control: the unchanged patch passes `check`.
#[test]
fn check_refuses_a_changed_patch() {
    let _t = timed("check_refuses_a_changed_patch");
    let capped = Capped::new("changed");
    let id = capped.load().media()[0].id.0;
    let check = || call(&capped.tools, "check", json!({"project": capped.project}));
    let changed = |r: Result<Value, ToolError>| match r {
        Err(e)
            if e.code == codes::MEDIA_CHANGED
                && e.argument.as_deref() == Some("project")
                && e.message.starts_with(&format!(
                    "the project's media {id}'s nadir patch isn't the file it was set with: "
                )) =>
        {
            Ok(e)
        }
        other => Err(format!("{other:?}")),
    };
    // Control: unchanged.
    must_fail("the unchanged patch refused", changed(check()));
    std::fs::write(&capped.logo, glyph_png(48)).unwrap();
    let e = changed(check()).unwrap();
    assert!(e.message.contains("its size is"), "{e:?}");
    assert!(!e.message.contains("logo"), "{e:?}");
}

/// A capped still with no GPU is drawn by the CPU reference's caps
/// (`render_caps`): straight down at the nadir, inside the cap it
/// differs from the uncapped CPU still, and it matches the GPU's capped
/// still by D32's CPU rule (PSNR at least 36 dB).
///
/// Control: the uncapped CPU still misses the GPU's capped one by that
/// rule.
#[test]
fn a_capped_still_without_a_gpu_draws_its_caps_on_the_cpu() {
    let _t = timed("a_capped_still_without_a_gpu_draws_its_caps_on_the_cpu");
    let capped = Capped::new("cpu");
    let caps = capped.load().media()[0].caps.clone();
    let spec = Arc::new(capped.spec());
    let gpu = gpu();
    let stop = still::Stop::of(&StopSource::new());
    let size = (96, 96);
    let down = ViewParams::new(
        Ypr::from_degrees(0.0, -90.0, 0.0).to_quat(),
        Lens::new(Projection::Rectilinear, 70f64.to_radians()),
    );
    assert_eq!(down.out, OutKind::Lens);
    let look = Look {
        draw: Draw::View,
        filter: Filter::Isotropic,
        depth: Depth::Eight,
    };
    // A still of the clip's first frame, on `gpu` or the CPU, with
    // `spec`'s caps or none.
    let still_of = |gpu: Option<&Gpu>, spec: Option<Arc<CapsSpec>>| {
        let src = spherecut_media::Source::path(&capped.clip);
        let mut warnings = Vec::new();
        let opts = still::Options {
            equirect: true,
            ..still::Options::default()
        };
        let report = still::probe_report(src, &stop).unwrap();
        let probed = still::probed(report, &opts, &stop, &mut warnings).unwrap();
        let mut s = Still::open(src, &probed, gpu, &opts, &stop, &mut warnings).unwrap();
        s.set_caps(&caps, spec);
        let decoded = s
            .seek(TimeSpec::Frame(0), SeekMode::Exact, &mut warnings)
            .unwrap();
        rgb8(&s.render(&decoded, &[down], size, look).unwrap())
    };
    let cpu = still_of(None, Some(Arc::clone(&spec)));
    let bare = still_of(None, None);
    let on_gpu = still_of(Some(&gpu), Some(Arc::clone(&spec)));
    assert_ne!(cpu, bare, "the CPU draws the cap");
    let d32 = |a: &[u8], b: &[u8]| {
        let luma = |rgb: &[u8]| -> Vec<f64> {
            rgb.chunks(3)
                .map(|p| {
                    (0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
                        / 255.0
                })
                .collect()
        };
        let (la, lb) = (luma(a), luma(b));
        let plane = |data| Plane {
            width: size.0 as usize,
            height: size.1 as usize,
            data,
        };
        let db = psnr_plane(plane(&la[..]), plane(&lb[..])).unwrap();
        if db >= 36.0 { Ok(db) } else { Err(db) }
    };
    let db = d32(&cpu, &on_gpu).unwrap();
    eprintln!("the CPU's capped still and the GPU's: {db:.2} dB");
    let off = must_fail(
        "the uncapped CPU still against the GPU's capped one",
        d32(&bare, &on_gpu),
    );
    eprintln!("the uncapped CPU still: {off:.2} dB");
}
