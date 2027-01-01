//! The caps in the window on lavapipe (M3 plan 18.3, D76): the viewer's
//! equirect fill and capped pair against the still renderer, an undone
//! `set_caps` redrawing a paused frame once, a missing patch's notice, and
//! the Inspector's Caps section.
//!
//! Each test opens a window of its own on a thread marked as the UI
//! thread, so that a patch read anywhere but a job panics through
//! `may_block`; the test's own reads and writes run off it
//! ([`elsewhere`]). `within_1_lsb`, `only_encoded` and `one_projection`
//! are copies of tests/stitch.rs's, each test file a binary of its own.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::epaint::ViewportInPixels;
use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use egui_tiles::Tile;
use glam::DQuat;
use image::RgbaImage;
use spherecut_app::cap_controls::{self, CapNumber, Kind, USE_PNG, WHOLE_PATH};
use spherecut_app::notices::NoticeKind;
use spherecut_app::viewer::{DrawKey, ViewerResources};
use spherecut_app::{AppState, Pane, SpherecutApp};
use spherecut_core::StopToken;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{
    AnyValue, Cap, CapMode, Caps, DualFisheye, Edit, Fingerprint, Orient, file,
};
use spherecut_core::video::VideoPlanes;
use spherecut_media::backend::{FfmpegBackend, MediaBackend, NextFrame, VideoFrame, VideoRequest};
use spherecut_media::probe::probe;
use spherecut_media::project::camera_source;
use spherecut_render::caps::{CapsSpec, Pole, patch_png};
use spherecut_render::readback::Texels;
use spherecut_render::still::srgb_oetf;
use spherecut_render::{
    Image, LensFrame, Pixels, PlaneSource, SourceFrames, StillOptions, StillRenderer, ViewParams,
};
use spherecut_sphere::rig::Rig;
use spherecut_synth::glyph_rgba;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone, its four windows side by side (real 6.97, 5.92 and
/// 5.19 s; user 11.8 to 12.6 s, on lavapipe, 4 cores, another unit's
/// tests running beside it at times), plus 20 %, rounded up.
/// M3.20's design put the window's share at about 4.5 to 5.5 s with two
/// windows; this binary opens four, one a test. It is printed against,
/// never enforced. With the Inspector's test, its fifth, it takes 6.1 to
/// 6.4 s (2027-01-01).
const BUDGET_S: f64 = 8.4;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget.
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
        let binary = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

type H = Harness<'static, SpherecutApp>;

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(20);

/// `f` run off the window's thread, as another program would: a read
/// waits through `may_block`, which panics on the marked thread.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// A window of 960 × 600 points with `path` open, on a thread now
/// marked as the UI's.
fn window(gpu: &spherecut_render::Gpu, path: &Path) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![path.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    (rs, h)
}

fn finish(h: H) {
    drop(h);
    unmark_ui_thread();
}

/// `n` steps.
fn steps(h: &mut H, n: usize) {
    for _ in 0..n {
        h.step();
        common::pace(Duration::from_millis(2));
    }
}

/// The Sphere pane brought up in its tabs.
fn show_sphere(h: &mut H) {
    h.state_mut()
        .tree
        .make_active(|_, tile| matches!(tile, Tile::Pane(Pane::Sphere)));
    steps(h, 2);
}

/// The number of steps in the open project's history.
fn done(s: &AppState) -> usize {
    s.reframe.doc.as_ref().unwrap().history.cursor()
}

/// The view's first orientation key set to look at `pitch_deg`, its yaw
/// and roll kept, through one edit; then until the picture settles.
fn look(h: &mut H, rs: &egui_wgpu::RenderState, pitch_deg: f64) {
    let (key, o) = {
        let doc = h.state().state.reframe.doc.as_ref().unwrap();
        let first = doc.clip().view.orientation.keys.first().expect("a key");
        let Orient::View(o) = first.value else {
            panic!("the first key is an aim");
        };
        (first.id, o)
    };
    let turned = spherecut_app::doc::with_angle(o, 1, pitch_deg).unwrap();
    let edit = Edit::SetKey {
        key,
        at: None,
        value: Some(AnyValue::Orientation(Orient::View(turned))),
        ease: None,
        spin: None,
    };
    assert!(h.state_mut().state.edit("The test's look", &[edit]));
    common::until_shown(h, rs);
}

/// `caps` recorded on the open project's media, through
/// `AppState::edit`.
fn set_caps(h: &mut H, caps: &Caps) {
    let s = &mut h.state_mut().state;
    let media = s.reframe.doc.as_ref().unwrap().media().unwrap().id;
    assert!(s.edit(
        "Caps",
        &[Edit::SetCaps {
            media,
            caps: caps.clone(),
        }]
    ));
}

/// The caps job's answer drawn: no job runs, the viewer's key holds a
/// caps revision other than `before`'s, and the picture has settled.
/// The slowest step on the way, which takes the first capped pass's
/// pipeline build, is given back.
fn until_caps(h: &mut H, rs: &egui_wgpu::RenderState, before: u64) -> Duration {
    let began = Instant::now();
    let mut slowest = Duration::ZERO;
    loop {
        let t = Instant::now();
        h.step();
        slowest = slowest.max(t.elapsed());
        let s = &h.state().state;
        if !spherecut_app::caps::pending(s)
            && common::last_drawn(rs).is_some_and(|k| k.caps_rev != before)
        {
            break;
        }
        assert!(
            began.elapsed() < WAIT,
            "the caps drawn: not within {WAIT:?}"
        );
        common::pace(Duration::from_millis(5));
    }
    common::until_shown(h, rs);
    slowest
}

/// The caps revision of the viewer's last key.
fn caps_rev(rs: &egui_wgpu::RenderState) -> u64 {
    common::last_drawn(rs).map_or(0, |k| k.caps_rev)
}

/// A pole's cap of `mode`: 20°, an edge of 2°, unturned.
fn cap(mode: CapMode) -> Option<Box<Cap>> {
    Some(Box::new(Cap {
        mode,
        cap_deg: 20.0,
        edge_deg: 2.0,
        rotation_deg: 0.0,
    }))
}

/// A fill 2° past the cap's edge.
fn fill() -> CapMode {
    CapMode::Fill { ring_deg: 2.0 }
}

/// A patch of `path` with `fingerprint`.
fn patch(path: &Path, fingerprint: &Fingerprint) -> CapMode {
    CapMode::Patch {
        path: path.to_path_buf(),
        fingerprint: fingerprint.clone(),
    }
}

/// A 64-texel glyph patch PNG's bytes.
fn glyph_png() -> Vec<u8> {
    patch_png(64, 64, &glyph_rgba(64)).unwrap()
}

/// `bytes` written at `path`, and the file's fingerprint as core takes
/// it, off the window's thread.
fn write_patch(path: &Path, bytes: &[u8]) -> Fingerprint {
    elsewhere(|| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        Fingerprint {
            bytes: bytes.len() as u64,
            head: file::head_hash(path).unwrap(),
        }
    })
}

/// `caps` made ready for the still renderer, its patches read off the
/// window's thread.
fn spec(caps: &Caps) -> CapsSpec {
    elsewhere(|| CapsSpec::load(caps, |_, p| p.to_path_buf()).unwrap())
}

/// The viewer's rect in the rendered image, as `prepare` rounds it.
fn viewport(h: &H, w: u32, ht: u32) -> ViewportInPixels {
    let rect = h
        .state()
        .state
        .viewer_rect
        .expect("the viewer was laid out");
    ViewportInPixels::from_points(&rect, h.ctx.pixels_per_point(), [w, ht])
}

/// The window's picture, the viewer's key and its viewport.
fn shown(h: &mut H, rs: &egui_wgpu::RenderState) -> (RgbaImage, DrawKey, ViewportInPixels) {
    let image = h.render().unwrap();
    let key = common::last_drawn(rs).expect("a painted key");
    let vp = viewport(h, image.width(), image.height());
    (image, key, vp)
}

/// `image`'s pixel at `(x, y)`, RGB.
fn px(image: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = image.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}

/// An 8-bit still's pixel at `(x, y)`.
fn still_px(still: &Image, x: u32, y: u32) -> [u8; 3] {
    let Pixels::Rgb8(v) = &still.pixels else {
        panic!("an 8-bit still")
    };
    let j = ((y * still.width + x) * 3) as usize;
    [v[j], v[j + 1], v[j + 2]]
}

/// Whether two pixels are within 1 LSB in every channel.
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    (0..3).all(|c| a[c].abs_diff(b[c]) <= 1)
}

/// Whether the window's `image` at `vp` is within 1 LSB of `want`, an
/// 8-bit still of the viewport's size, in every channel of every pixel
/// (tests/stitch.rs's).
fn within_1_lsb(image: &RgbaImage, vp: &ViewportInPixels, want: &Image) -> Result<(), String> {
    let (w, ht) = (want.width, want.height);
    if (w, ht) != (vp.width_px as u32, vp.height_px as u32) {
        return Err(format!(
            "a {w}x{ht} still for a {}x{} viewer",
            vp.width_px, vp.height_px
        ));
    }
    let (x0, y0) = (vp.left_px as u32, vp.top_px as u32);
    let mut off = 0usize;
    let mut first = None;
    for y in 0..ht {
        for x in 0..w {
            let (got, want) = (px(image, x0 + x, y0 + y), still_px(want, x, y));
            if !near(got, want) {
                off += 1;
                first.get_or_insert((x, y, got, want));
            }
        }
    }
    match first {
        None => Ok(()),
        Some(f) => Err(format!(
            "{off} of {w}x{ht} pixels more than 1 LSB off, the first {f:?}"
        )),
    }
}

/// Whether the viewer's pixels in two of the window's pictures are the
/// same, at `vp`.
fn same_viewer(a: &RgbaImage, b: &RgbaImage, vp: &ViewportInPixels) -> Result<(), String> {
    let (x0, y0) = (vp.left_px as u32, vp.top_px as u32);
    let mut off = 0usize;
    for y in 0..vp.height_px as u32 {
        for x in 0..vp.width_px as u32 {
            if px(a, x0 + x, y0 + y) != px(b, x0 + x, y0 + y) {
                off += 1;
            }
        }
    }
    if off == 0 {
        Ok(())
    } else {
        Err(format!("{off} of the viewer's pixels differ"))
    }
}

/// Whether, from `before` to `after` (projected, encoded only), nothing
/// was projected and `n` or more draws only encoded (tests/stitch.rs's).
fn only_encoded(before: (u64, u64), after: (u64, u64), n: u64) -> Result<(), String> {
    if after.0 != before.0 {
        return Err(format!("{} projections", after.0 - before.0));
    }
    if after.1 < before.1 + n {
        return Err(format!("{} draws encoded only", after.1 - before.1));
    }
    Ok(())
}

/// Whether exactly one projection came from `before` to `after`
/// (tests/stitch.rs's).
fn one_projection(before: u64, after: u64) -> Result<(), String> {
    if after == before + 1 {
        Ok(())
    } else {
        Err(format!("{} projections", after.saturating_sub(before)))
    }
}

/// What the overview's thumbnail holds, once painted, and its size.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
fn overview_last(rs: &egui_wgpu::RenderState) -> Option<(DrawKey, (u32, u32))> {
    let r = rs.renderer.read();
    r.callback_resources
        .get::<ViewerResources>()
        .and_then(ViewerResources::overview_last)
}

/// The overview's target as drawn, read back off the window's thread.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
fn read_overview(rs: &egui_wgpu::RenderState) -> Texels {
    elsewhere(|| {
        let r = rs.renderer.read();
        r.callback_resources
            .get::<ViewerResources>()
            .and_then(ViewerResources::read_overview)
            .expect("the overview drawn")
            .unwrap()
    })
}

/// The overview's linear texel `(x, y)` as 8-bit codes through the sRGB
/// OETF.
fn code_at(t: &Texels, values: &[f32], x: u32, y: u32) -> [u8; 3] {
    let code = |v: f32| (srgb_oetf(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
    let i = ((y * t.width + x) * 4) as usize;
    [code(values[i]), code(values[i + 1]), code(values[i + 2])]
}

/// Whether the overview's `target`, as 8-bit codes, is within 1 LSB of
/// the 8-bit `want` (tests/stitch.rs's `codes_within_1_lsb`).
fn codes_within_1_lsb(target: &Texels, want: &Image) -> Result<(), String> {
    if (target.width, target.height) != (want.width, want.height) {
        return Err(format!(
            "a {}x{} target, a {}x{} still",
            target.width, target.height, want.width, want.height
        ));
    }
    let values = target.f16_values();
    let mut off = 0usize;
    let mut first = None;
    for y in 0..target.height {
        for x in 0..target.width {
            let (got, want) = (code_at(target, &values, x, y), still_px(want, x, y));
            if !near(got, want) {
                off += 1;
                first.get_or_insert((x, y, got, want));
            }
        }
    }
    match first {
        None => Ok(()),
        Some(f) => Err(format!("{off} texels more than 1 LSB off, the first {f:?}")),
    }
}

/// Whether two overviews' rows `rows`, as 8-bit codes, are within 1 LSB,
/// but for their first and last columns: the flat draw and the
/// re-projection at the overview's view sample the frame's wrap there
/// apart (2 LSB, measured).
fn rows_within_1_lsb(a: &Texels, b: &Texels, rows: std::ops::Range<u32>) -> Result<(), String> {
    if (a.width, a.height) != (b.width, b.height) {
        return Err("two sizes".into());
    }
    let (va, vb) = (a.f16_values(), b.f16_values());
    let mut off = 0usize;
    let mut first = None;
    for y in rows {
        for x in 1..a.width - 1 {
            let (p, q) = (code_at(a, &va, x, y), code_at(b, &vb, x, y));
            if !near(p, q) {
                off += 1;
                first.get_or_insert((x, y, p, q));
            }
        }
    }
    match first {
        None => Ok(()),
        Some(f) => Err(format!(
            "{off} texels more than 1 LSB apart, the first {f:?}"
        )),
    }
}

/// The rows of an equirect of `height` rows whose every pixel lies more
/// than `deg` from both poles.
fn clear_of_poles(height: u32, deg: f64) -> std::ops::Range<u32> {
    let rows = (f64::from(height) * deg / 180.0).ceil() as u32;
    rows..height - rows
}

/// The rows of an equirect of `height` rows within `deg` of the nadir.
fn nadir_rows(height: u32, deg: f64) -> std::ops::Range<u32> {
    let rows = (f64::from(height) * deg / 180.0).floor() as u32;
    height - rows..height
}

/// The rows of an equirect of `height` rows within `deg` of the zenith.
fn zenith_rows(height: u32, deg: f64) -> std::ops::Range<u32> {
    0..(f64::from(height) * deg / 180.0).floor() as u32
}

/// The still renderer's picture of `frame` through `view` at `size`,
/// with `caps` set, off the window's thread.
fn still(
    gpu: &spherecut_render::Gpu,
    frame: &dyn VideoPlanes,
    view: &ViewParams,
    size: (u32, u32),
    caps: Option<&CapsSpec>,
    opts: StillOptions,
) -> Image {
    elsewhere(|| {
        let mut r = StillRenderer::new(gpu);
        r.set_caps(gpu, caps).unwrap();
        r.render(gpu, frame, view, size, &opts).unwrap()
    })
}

/// The grid's frame the viewer shows under `key`, from the player's
/// cache.
fn grid_frame(h: &H, key: &DrawKey) -> Arc<VideoFrame> {
    let cache = h.state().state.player.as_ref().unwrap().cache().clone();
    let time = key.frames[0].time;
    elsewhere(|| cache.get(0, time).expect("the frame shown is in the cache"))
}

/// Whether the window's viewer is the uncapped still renderer's picture
/// of the grid's frame it shows, at its key's view, within 1 LSB: the
/// viewer drawn as the camera saw it, wherever a notice's banner moved
/// it to.
fn uncapped(
    h: &mut H,
    rs: &egui_wgpu::RenderState,
    gpu: &spherecut_render::Gpu,
) -> Result<(), String> {
    let (image, key, vp) = shown(h, rs);
    let frame = grid_frame(h, &key);
    let size = (vp.width_px as u32, vp.height_px as u32);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    within_1_lsb(
        &image,
        &vp,
        &still(gpu, &*frame, &key.view, size, None, opts),
    )
}

/// The grid clip's window, the Sphere pane up and the view looking
/// straight down, settled with its overview drawn.
fn grid_down(gpu: &spherecut_render::Gpu) -> (egui_wgpu::RenderState, H) {
    let grid = common::grid_clip();
    let (rs, mut h) = window(gpu, grid);
    common::until_shown(&mut h, &rs);
    show_sphere(&mut h);
    look(&mut h, &rs, -90.0);
    common::step_until(&mut h, WAIT, "the overview drawn", |_| {
        overview_last(&rs).is_some()
    });
    steps(&mut h, 2);
    (rs, h)
}

/// W1: on the grid clip, an equirect, with the view straight down, a
/// nadir fill (20°, edge 2°, ring 2°) recorded through `AppState::edit`:
/// once the key's `caps_rev` is above 0, the viewer's picture is the
/// still renderer's with `set_caps(Some(spec))` within 1 LSB; the
/// overview, re-projected for its caps, is the still renderer's capped
/// equirect at its size within 1 LSB, its rows clear of the cap the
/// uncapped overview's within 1 LSB. It prints the slowest step to the
/// cap, which builds `fs_project_caps`' pipeline at its first ask.
///
/// Controls: the viewer against the uncapped still; the viewer's
/// picture against its own from before the edit; the overview against
/// the uncapped equirect still, and its nadir rows against the uncapped
/// overview's.
#[test]
fn the_viewer_draws_an_equirects_nadir_fill_as_the_still_renderer_does() {
    let _t = timed("the_viewer_draws_an_equirects_nadir_fill_as_the_still_renderer_does");
    let gpu = common::gpu();
    let (rs, mut h) = grid_down(&gpu);
    let (plain_image, plain_key, vp) = shown(&mut h, &rs);
    assert_eq!(plain_key.caps_rev, 0);
    let plain_overview = read_overview(&rs);

    let caps = Caps {
        nadir: cap(fill()),
        zenith: None,
    };
    set_caps(&mut h, &caps);
    let slowest = until_caps(&mut h, &rs, 0);
    eprintln!("the slowest step to the first capped pass: {slowest:?}");
    let (image, key, vp_now) = shown(&mut h, &rs);
    let place = |v: &ViewportInPixels| (v.left_px, v.top_px, v.width_px, v.height_px);
    assert_eq!(place(&vp_now), place(&vp), "the viewer kept its place");
    assert!(key.caps_rev > 0);
    let spec = spec(&caps);
    let size = (vp.width_px as u32, vp.height_px as u32);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    let frame = grid_frame(&h, &key);
    let want = still(&gpu, &*frame, &key.view, size, Some(&spec), opts);
    within_1_lsb(&image, &vp, &want).unwrap();
    let plain = still(&gpu, &*frame, &key.view, size, None, opts);
    within_1_lsb(&plain_image, &vp, &plain).unwrap();
    must_fail(
        "the capped viewer against the uncapped still",
        within_1_lsb(&image, &vp, &plain),
    );
    must_fail(
        "the capped viewer against itself before the edit",
        same_viewer(&image, &plain_image, &vp),
    );

    // The overview: re-projected with its caps.
    let (okey, osize) = overview_last(&rs).unwrap();
    assert_eq!(okey.caps_rev, key.caps_rev);
    let overview = read_overview(&rs);
    let identity = ViewParams::equirect(DQuat::IDENTITY);
    let owant = still(&gpu, &*frame, &identity, osize, Some(&spec), opts);
    codes_within_1_lsb(&overview, &owant).unwrap();
    let oplain = still(&gpu, &*frame, &identity, osize, None, opts);
    must_fail(
        "the capped overview against the uncapped equirect",
        codes_within_1_lsb(&overview, &oplain),
    );
    rows_within_1_lsb(&overview, &plain_overview, clear_of_poles(osize.1, 30.0)).unwrap();
    must_fail(
        "the capped overview's nadir rows against the uncapped one's",
        rows_within_1_lsb(&overview, &plain_overview, nadir_rows(osize.1, 15.0)),
    );
    finish(h);
}

/// W2: on W1's set-up, the cap drawn, then `undo` and `redo`: each
/// projects the paused frame exactly once, the key's caps revision
/// changing each time (0 after the undo, newer than the first after the
/// redo); after the undo the viewer is the uncapped one's from before
/// the edit, after the redo the capped one's.
///
/// Controls: ten steps with no edit only encode, so the counters are
/// live, and the same check across the undo fails. Planted-fault run (by
/// hand): `caps_rev` left at 0 in `pass_picture`'s keys, the undo's draw
/// only encodes and this test fails.
#[test]
fn an_undone_set_caps_redraws_a_paused_frame_once() {
    let _t = timed("an_undone_set_caps_redraws_a_paused_frame_once");
    let gpu = common::gpu();
    let (rs, mut h) = grid_down(&gpu);
    let (plain, _, vp) = shown(&mut h, &rs);
    let caps = Caps {
        nadir: cap(fill()),
        zenith: None,
    };
    set_caps(&mut h, &caps);
    until_caps(&mut h, &rs, 0);
    let (capped, key, _) = shown(&mut h, &rs);
    let first = key.caps_rev;

    let before = common::draws(&rs);
    steps(&mut h, 10);
    only_encoded(before, common::draws(&rs), 10).unwrap();

    let before = common::draws(&rs);
    h.state_mut().state.undo();
    common::until_shown(&mut h, &rs);
    one_projection(before.0, common::draws(&rs).0).unwrap();
    must_fail(
        "the draws across the undo",
        only_encoded(before, common::draws(&rs), 1),
    );
    assert_eq!(caps_rev(&rs), 0, "no caps after the undo");
    let (undone, _, _) = shown(&mut h, &rs);
    same_viewer(&undone, &plain, &vp).unwrap();

    let before = common::draws(&rs).0;
    h.state_mut().state.redo();
    until_caps(&mut h, &rs, 0);
    one_projection(before, common::draws(&rs).0).unwrap();
    assert!(caps_rev(&rs) > first, "a newer revision after the redo");
    let (redone, _, _) = shown(&mut h, &rs);
    same_viewer(&redone, &capped, &vp).unwrap();
    finish(h);
}

/// The CapPatch notice's title, impact and fix, if one is up.
fn cap_notice(s: &AppState) -> Option<(String, String, String)> {
    s.notices
        .get(&NoticeKind::CapPatch)
        .map(|n| (n.what.clone(), n.impact.clone(), n.fix.clone()))
}

/// The caps recorded again: taken off by an edit, then set again by an
/// undo and a redo, so that the window reads the patch anew; until the
/// job's answer is drawn.
fn again(h: &mut H, rs: &egui_wgpu::RenderState) {
    let before = done(&h.state().state);
    h.state_mut().state.undo();
    common::until_shown(h, rs);
    assert_eq!(caps_rev(rs), 0);
    h.state_mut().state.redo();
    until_caps(h, rs, 0);
    assert_eq!(done(&h.state().state), before);
}

/// W3: on W1's set-up, a 64-texel glyph patch at the nadir, its
/// fingerprint taken by core off the marked thread, and a zenith fill;
/// drawn. Then the PNG deleted and the caps recorded again by an undo
/// and a redo: the CapPatch notice is up with "nadir" in its title, the
/// loader's "can't be read" in its impact and the path in its fix; the
/// viewer looking down is the uncapped viewer's; the overview's zenith
/// rows still differ from the uncapped overview's (the zenith's fill
/// drawn). The same again with a PNG one byte longer ("its size is"),
/// and with the patch's caps set to a file of junk whose fingerprint is
/// its own, so that only the decode fails ("isn't a whole PNG").
///
/// Controls: with the PNG put back, the same undo and redo leaves no
/// notice, and the nadir then differs from the uncapped viewer's.
#[test]
fn a_missing_patch_raises_its_notice_and_leaves_the_pole_uncapped() {
    let _t = timed("a_missing_patch_raises_its_notice_and_leaves_the_pole_uncapped");
    let gpu = common::gpu();
    let png = glyph_png();
    let path = common::tmp().join("w3").join("nadir.png");
    let fingerprint = write_patch(&path, &png);
    let (rs, mut h) = grid_down(&gpu);
    uncapped(&mut h, &rs, &gpu).unwrap();
    let plain_overview = read_overview(&rs);
    let osize = overview_last(&rs).unwrap().1;
    let caps = Caps {
        nadir: cap(patch(&path, &fingerprint)),
        zenith: cap(fill()),
    };
    set_caps(&mut h, &caps);
    until_caps(&mut h, &rs, 0);
    assert_eq!(cap_notice(&h.state().state), None);
    must_fail(
        "the patched nadir against the uncapped still",
        uncapped(&mut h, &rs, &gpu),
    );

    // Gone.
    elsewhere(|| std::fs::remove_file(&path).unwrap());
    again(&mut h, &rs);
    let (what, impact, fix) = cap_notice(&h.state().state).expect("the CapPatch notice");
    assert!(what.contains("nadir") && !what.contains("zenith"), "{what}");
    assert!(impact.contains("can't be read"), "{impact}");
    assert!(fix.contains(&path.display().to_string()), "{fix}");
    uncapped(&mut h, &rs, &gpu).unwrap();
    let overview = read_overview(&rs);
    must_fail(
        "the zenith's fill against the uncapped overview",
        rows_within_1_lsb(&overview, &plain_overview, zenith_rows(osize.1, 15.0)),
    );

    // Control: put back, read again.
    write_patch(&path, &png);
    again(&mut h, &rs);
    must_fail(
        "a CapPatch notice with the PNG back",
        cap_notice(&h.state().state).ok_or("none").map(drop),
    );
    must_fail(
        "the nadir with the PNG back against the uncapped still",
        uncapped(&mut h, &rs, &gpu),
    );

    // Changed: one byte longer.
    let mut longer = png.clone();
    longer.push(0);
    write_patch(&path, &longer);
    again(&mut h, &rs);
    let (_, impact, _) = cap_notice(&h.state().state).expect("the changed PNG's notice");
    assert!(impact.contains("its size is"), "{impact}");
    uncapped(&mut h, &rs, &gpu).unwrap();

    // Not a PNG: junk whose fingerprint is its own.
    let junk = common::tmp().join("w3").join("junk.png");
    let junk_print = write_patch(&junk, &vec![7u8; png.len()]);
    let junked = Caps {
        nadir: cap(patch(&junk, &junk_print)),
        zenith: cap(fill()),
    };
    let before = caps_rev(&rs);
    set_caps(&mut h, &junked);
    until_caps(&mut h, &rs, before);
    let (_, impact, fix) = cap_notice(&h.state().state).expect("the junk's notice");
    assert!(impact.contains("isn't a whole PNG"), "{impact}");
    assert!(fix.contains(&junk.display().to_string()), "{fix}");
    uncapped(&mut h, &rs, &gpu).unwrap();
    finish(h);
}

/// What a test knows of a camera's file, read before its window opens:
/// its source and its lenses' sides, by track (tests/stitch.rs's).
fn read(path: &Path) -> (DualFisheye, [u32; 2]) {
    let report = probe(path).unwrap();
    let source = camera_source(spherecut_media::Source::path(path), &report)
        .unwrap()
        .expect("a source");
    let side = |t: usize| {
        let request = VideoRequest {
            stream: Some(t),
            ..VideoRequest::default()
        };
        FfmpegBackend::new()
            .open_video(path, &request)
            .unwrap()
            .info()
            .size
            .0
    };
    let tracks = report.camera_file.lenses.as_ref().unwrap().tracks;
    (source, tracks.map(side))
}

/// `path`'s two lenses' frames, by track, at `pts`, each decoded by the
/// test's own decoder, off the window's thread (tests/stitch.rs's).
fn lenses_at(path: &Path, source: &DualFisheye, pts: [i64; 2]) -> [Arc<VideoFrame>; 2] {
    let tracks = source.tracks;
    elsewhere(|| {
        [0, 1].map(|k| {
            let request = VideoRequest {
                stream: Some(tracks[k] as usize),
                ..VideoRequest::default()
            };
            let mut d = FfmpegBackend::new().open_video(path, &request).unwrap();
            let stop = StopToken::never();
            loop {
                match d.next_frame(&stop).unwrap() {
                    NextFrame::Frame(f) if f.pts == pts[k] => return f,
                    NextFrame::Frame(_) => {}
                    _ => panic!("track {k} ended before pts {}", pts[k]),
                }
            }
        })
    })
}

/// The still renderer's picture of the pair `lenses`, by track, stitched
/// by `rig` under `gains` with `caps`, through `view` at `size`, off the
/// window's thread.
#[allow(clippy::too_many_arguments)]
fn stitched(
    gpu: &spherecut_render::Gpu,
    lenses: [&VideoFrame; 2],
    rig: &Rig,
    gains: [[f64; 3]; 2],
    view: &ViewParams,
    size: (u32, u32),
    caps: Option<&CapsSpec>,
    opts: StillOptions,
) -> Image {
    elsewhere(|| {
        let frames = SourceFrames::Pair {
            lenses: lenses.map(|frame| LensFrame {
                frame,
                from: PlaneSource::Bytes,
            }),
            rig,
            gains,
        };
        let mut r = StillRenderer::new(gpu);
        r.set_caps(gpu, caps).unwrap();
        r.render_blurred(gpu, frames, std::slice::from_ref(view), size, &opts)
            .unwrap()
    })
}

/// W4, rung 5's form with caps: synth's X5-like `.insv` stitched, a
/// nadir fill and a zenith glyph patch recorded, the view looking down
/// and then up: at each, the viewer's pair (`ViewerSource::Pair.caps`
/// through `SourceRef::Rig { caps }`) is the still renderer's capped pair
/// within 1 LSB, at the key's view, frames, gains and filter.
///
/// Control: the same against the uncapped still, at each.
#[test]
fn the_viewers_capped_pair_is_the_still_renderers_within_1_lsb() {
    let _t = timed("the_viewers_capped_pair_is_the_still_renderers_within_1_lsb");
    let small = common::insv_small();
    let (source, sides) = read(small);
    let rig = source.rig(sides).unwrap();
    let png = glyph_png();
    let path = common::tmp().join("w4").join("zenith.png");
    let fingerprint = write_patch(&path, &png);
    let caps = Caps {
        nadir: cap(fill()),
        zenith: cap(patch(&path, &fingerprint)),
    };
    let spec = spec(&caps);
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, small);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    set_caps(&mut h, &caps);
    until_caps(&mut h, &rs, 0);
    for pitch in [-90.0, 90.0] {
        look(&mut h, &rs, pitch);
        let (image, key, vp) = shown(&mut h, &rs);
        assert!(key.caps_rev > 0);
        assert_eq!(key.frames[0].time, key.frames[1].time);
        let frames = lenses_at(small, &source, key.frames.map(|f| f.pts));
        let lenses = [&*frames[0], &*frames[1]];
        let gains = source.gains.at(key.frames[0].time);
        let size = (vp.width_px as u32, vp.height_px as u32);
        let opts = StillOptions {
            filter: key.filter,
            ..StillOptions::default()
        };
        let want = stitched(
            &gpu,
            lenses,
            &rig,
            gains,
            &key.view,
            size,
            Some(&spec),
            opts,
        );
        within_1_lsb(&image, &vp, &want).unwrap();
        let plain = stitched(&gpu, lenses, &rig, gains, &key.view, size, None, opts);
        must_fail(
            &format!("the capped pair at pitch {pitch} against the uncapped still"),
            within_1_lsb(&image, &vp, &plain),
        );
    }
    finish(h);
}

/// Step until `done`, for at most [`WAIT`].
fn until(h: &mut H, what: &str, mut done: impl FnMut(&H) -> bool) {
    let start = Instant::now();
    loop {
        h.step();
        if done(h) {
            return;
        }
        assert!(start.elapsed() < WAIT, "{what}: not within {WAIT:?}");
        common::pace(Duration::from_millis(5));
    }
}

/// The open media's caps, as they are stored.
fn stored(h: &H) -> Caps {
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    doc.media().unwrap().caps.clone()
}

/// Whether the history has one step more than `before`'s, labelled
/// `label`, and the stored caps are `want`.
fn one_step(h: &H, before: usize, label: &str, want: &Caps) -> Result<(), String> {
    let s = &h.state().state;
    let now = done(s);
    if now != before + 1 {
        return Err(format!("{now} steps after {before}"));
    }
    let undo = s.reframe.doc.as_ref().unwrap().undo_label();
    if undo.as_deref() != Some(label) {
        return Err(format!("the last step is {undo:?}, not {label:?}"));
    }
    if stored(h) != *want {
        return Err(format!("{:?}, not {want:?}", stored(h)));
    }
    Ok(())
}

/// The Inspector's control `label` of `role`, scrolled to until its rect
/// stands still.
fn to(h: &mut H, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    let (mut last, mut still) = (None, 0);
    until(h, label, |h| {
        let r = h.get_by_role_and_label(role, label).rect();
        still = if last == Some(r) { still + 1 } else { 0 };
        last = Some(r);
        still >= 3
    });
}

/// `pole`'s menu opened and `kind` chosen.
fn choose(h: &mut H, pole: Pole, kind: Kind) {
    let menu = cap_controls::title(pole);
    to(h, Role::ComboBox, menu);
    h.get_by_role_and_label(Role::ComboBox, menu).click();
    until(h, "the menu's choices", |h| {
        h.query_by_role_and_label(Role::Button, kind.label())
            .is_some()
    });
    h.get_by_role_and_label(Role::Button, kind.label()).click();
    steps(h, 3);
}

/// `text` typed over what the nadir PNG's path field holds.
fn type_path(h: &mut H, text: &str) {
    let label = cap_controls::png_label(Pole::Nadir);
    to(h, Role::TextInput, label);
    h.get_by_role_and_label(Role::TextInput, label).focus();
    steps(h, 2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    steps(h, 1);
    h.get_by_role_and_label(Role::TextInput, label)
        .type_text(text);
    until(h, "the path typed", |h| {
        h.get_by_role_and_label(Role::TextInput, label)
            .value()
            .is_some_and(|v| v == text)
    });
    // The pass after the typing's drops the last path's refusal.
    steps(h, 1);
}

/// "Use this PNG" pressed.
fn use_png(h: &mut H) {
    to(h, Role::Button, USE_PNG);
    h.get_by_role_and_label(Role::Button, USE_PNG).click();
}

/// Whether the viewer is the still renderer's picture with `caps`, within
/// 1 LSB.
fn draws(
    h: &mut H,
    rs: &egui_wgpu::RenderState,
    gpu: &spherecut_render::Gpu,
    caps: &Caps,
) -> Result<(), String> {
    let (image, key, vp) = shown(h, rs);
    let frame = grid_frame(h, &key);
    let size = (vp.width_px as u32, vp.height_px as u32);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    let want = still(gpu, &*frame, &key.view, size, Some(&spec(caps)), opts);
    within_1_lsb(&image, &vp, &want)
}

/// W5: the Inspector's Caps section on the grid clip, looking straight
/// down (D76's note of 2027-01-01). "Fill" from the nadir's menu is one
/// step storing the new cap, drawn as the still renderer draws it. The
/// size held at 30° shows in the viewer with nothing stored and no PNG
/// read, and let go is one step; its undo gives the caps back. "PNG"
/// stores nothing until a path is used: one that isn't whole and one that
/// isn't there are refused under the field with no step, and the glyph's
/// is one step with the file's fingerprint and the cap's own numbers, read
/// off the window's thread, which is marked. "No cap" is one step that
/// leaves none.
///
/// Controls: the held size against the stored caps' picture; `one_step`
/// while the size is held; the PNG against the fill's picture.
#[test]
fn the_inspectors_caps_section_makes_one_step_a_change() {
    let _t = timed("the_inspectors_caps_section_makes_one_step_a_change");
    let gpu = common::gpu();
    let path = common::tmp().join("w5").join("nadir.png");
    let fingerprint = write_patch(&path, &glyph_png());
    let (rs, mut h) = grid_down(&gpu);
    h.state_mut()
        .tree
        .make_active(|_, tile| matches!(tile, Tile::Pane(Pane::Inspector)));
    steps(&mut h, 2);
    assert_eq!(stored(&h), Caps::default());

    // A fill.
    let before = done(&h.state().state);
    choose(&mut h, Pole::Nadir, Kind::Fill);
    let filled = Caps {
        nadir: cap(fill()),
        zenith: None,
    };
    let label = cap_controls::step(Pole::Nadir, Kind::Fill);
    one_step(&h, before, label, &filled).unwrap();
    until_caps(&mut h, &rs, 0);
    draws(&mut h, &rs, &gpu, &filled).unwrap();

    // Its size, held and let go.
    let size = cap_controls::label(Pole::Nadir, CapNumber::Size);
    let mut wide = filled.clone();
    wide.nadir.as_mut().unwrap().cap_deg = 30.0;
    let (before, rev) = (done(&h.state().state), caps_rev(&rs));
    to(&mut h, Role::SpinButton, size);
    h.get_by_role_and_label(Role::SpinButton, size).focus();
    until(&mut h, "the size focused", |h| {
        h.get_by_role_and_label(Role::SpinButton, size).is_focused()
    });
    h.get_by_role_and_label(Role::SpinButton, size)
        .set_value_accesskit(30.0);
    until_caps(&mut h, &rs, rev);
    must_fail("a step while held", one_step(&h, before, size, &wide));
    assert_eq!(
        (done(&h.state().state), stored(&h)),
        (before, filled.clone())
    );
    draws(&mut h, &rs, &gpu, &wide).unwrap();
    must_fail(
        "the held size against the stored caps",
        draws(&mut h, &rs, &gpu, &filled),
    );
    h.key_press(Key::Enter);
    until(&mut h, "the size let go", |h| {
        done(&h.state().state) > before
    });
    one_step(&h, before, size, &wide).unwrap();
    draws(&mut h, &rs, &gpu, &wide).unwrap();
    let reads = h.state().state.reframe.cap_loads.reads.clone();
    assert_eq!(reads.load(std::sync::atomic::Ordering::SeqCst), 0);
    h.state_mut().state.undo();
    steps(&mut h, 2);
    assert_eq!(stored(&h), filled);

    // A PNG: nothing until its path is used, and no step for one that
    // can't be.
    let before = done(&h.state().state);
    choose(&mut h, Pole::Nadir, Kind::Png);
    type_path(&mut h, "nadir.png");
    use_png(&mut h);
    until(&mut h, "the whole path asked for", |h| {
        h.query_by_label(WHOLE_PATH).is_some()
    });
    let gone = path.with_file_name("gone.png");
    type_path(&mut h, gone.to_str().unwrap());
    assert!(h.query_by_label(WHOLE_PATH).is_none(), "the words stay");
    use_png(&mut h);
    until(&mut h, "the missing PNG refused", |h| {
        h.query_by_label_contains("Not used: it can't be read")
            .is_some()
    });
    assert_eq!(
        (done(&h.state().state), stored(&h)),
        (before, filled.clone())
    );
    type_path(&mut h, path.to_str().unwrap());
    let rev = caps_rev(&rs);
    use_png(&mut h);
    let patched = Caps {
        nadir: cap(patch(&path, &fingerprint)),
        zenith: None,
    };
    until(&mut h, "the PNG stored", |h| {
        done(&h.state().state) > before
    });
    let label = cap_controls::png_label(Pole::Nadir);
    one_step(&h, before, label, &patched).unwrap();
    until_caps(&mut h, &rs, rev);
    draws(&mut h, &rs, &gpu, &patched).unwrap();
    must_fail(
        "the PNG against the fill",
        draws(&mut h, &rs, &gpu, &filled),
    );

    // None.
    let before = done(&h.state().state);
    choose(&mut h, Pole::Nadir, Kind::None);
    let label = cap_controls::step(Pole::Nadir, Kind::None);
    one_step(&h, before, label, &Caps::default()).unwrap();
    common::until_shown(&mut h, &rs);
    uncapped(&mut h, &rs, &gpu).unwrap();
    finish(h);
}
