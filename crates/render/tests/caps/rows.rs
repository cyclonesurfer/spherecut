//! The caps' rows (M3 plan 18.3, D76): `nadir_fill`, `nadir_patch` and
//! `zenith_fill` on synth's tripod scene, with their controls (cap 0; the
//! patch turned 10° and the patch mirrored), as a row list of the goldens
//! binary with its own directory (`tests/goldens/caps/`, no stored PNG,
//! every picture held by `pictures_fnv64`), run on lavapipe by `caps_rows`
//! and on a GPU by `caps_on_radv` under D32's other-driver rule, and four
//! plain tests beside them. A module of the goldens binary, as
//! `dfish/rung2.rs` is.
//!

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use glam::DVec3;
use serde_json::{Value, json};
use spherecut_core::project::file::{fnv1a64, head_hash};
use spherecut_core::project::{Cap, CapMode, Caps, Fingerprint};
use spherecut_render::AdapterChoice;
use spherecut_render::caps::{CapsSpec, MediaCaps};
use spherecut_render::project::SourceRef;
use spherecut_render::readback::{f16_to_f32, read_texture};
use spherecut_render::reference::{self, CapsRef, ImageF64, RigOptions};
use spherecut_render::{
    DebugMode, Filter, Framing, Gpu, GpuFrame, Image, LinearTarget, Placement, PlaneSource,
    Projector, RenderError, SlotShape, SourceFrames, StillOptions, StillRenderer, Uploader,
    ViewParams,
};
use spherecut_synth::rung::{self, LensFrame, far};
use spherecut_synth::{
    Pattern, RgbImage, SECTOR_COLORS, SECTOR_DEG, capped_color, capped_uv, color, glyph_layout,
    glyph_rgba, render_equirect, render_view_with,
};
use spherecut_testkit::control::{above, must_fail};
use spherecut_testkit::{bench, bless, tier2};

use super::common::rung1::{self, Pair, UNIT, both, ready, whole_view, x5};
use super::common::{Frame, Kind, frame, gpu, hardware_gpu, hardware_gpus};
use super::{
    CPU_FLOOR_DB, CPU_MARGIN_DB, CPU_MAX_CHANNEL, Driver, FLOOR_DROP_DB, IDEAL_MARGIN_DB, LOWER,
    Mode, OTHER_MAX_LSB, OTHER_PAST_LSB, OTHER_PIXELS_PAST, OTHER_STEPS, PairSource, Row, Run,
    Source, UPDATE, diff_dir_beside, drift_in, ideal_dir_in, judge, limited709, max_diff,
    pair_geometry, psnr_of, rgb_unit, run_these, unit, view_about,
};

/// Where the rows' manifest lives: no PNG, every picture held by
/// `pictures_fnv64`.
pub(super) const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/goldens/caps");

/// What their manifest says it is.
pub(super) const ABOUT: &str = "The caps' goldens (M3 plan 18.3 and 10.5, DECISIONS D32 and \
                                D76): synth's tripod scene drawn on lavapipe with a nadir or \
                                zenith fill and synth's glyph as a patch at both poles, through \
                                a lens pair's fs_rig and an equirect's fs_project_caps, held to \
                                the CPU reference and synth's capped ideal, with each check's \
                                thresholds and what it measured when blessed; no stored \
                                picture.";

/// The rows, in 18.3's order.
pub(super) const ROWS: &[(&str, Row)] = &[
    ("nadir_fill", nadir_fill),
    ("nadir_patch", nadir_patch),
    ("zenith_fill", zenith_fill),
];

#[test]
fn caps_rows() {
    let start = Instant::now();
    let gpu = gpu();
    assert_eq!(gpu.caps.info.device_type, wgpu::DeviceType::Cpu);
    let diffs = diff_dir_beside("caps");
    let _ = std::fs::remove_dir_all(&diffs);
    let mode = Mode::Golden {
        bless: bless::on(UPDATE),
    };
    let mut run = Run::at(gpu, mode, Path::new(DIR), &diffs);
    run.about = ABOUT;
    run.lower_floors = bless::lower(UPDATE);
    run.tell = true;
    std::thread::scope(|s| {
        // The CPU's share, beside the GPU's draws.
        s.spawn(|| ready(tripod_pair()));
        s.spawn(ideals);
        let (projector, filter) = (run.renderer.projector(), StillOptions::default().filter);
        std::thread::scope(|p| {
            p.spawn(move || projector.prepare_rig(filter, DebugMode::Off));
            p.spawn(move || projector.prepare_caps(filter, DebugMode::Off));
        });
        run_these(&mut run, ROWS, None);
    });
    // caps_on_radv's control, its Tier 1 half: the mirrored patch fails
    // the other-driver rule on lavapipe by the margin every driver needs.
    if let Err(e) = mirror_fails_on_every_driver(gpu) {
        run.failures.push(format!(
            "caps_on_radv's control: the mirrored patch could pass on another driver: {e}"
        ));
    }
    eprintln!("caps rows: {:.1} s", start.elapsed().as_secs_f64());
    run.finish();
}

/// The rows' pictures on every hardware GPU (or the one
/// `SPHERECUT_ADAPTER` names) against the host's lavapipe by D32's
/// other-driver rule (`drift_in` and `judge`): PSNR at least 48 dB, SSIM
/// at least 0.995, at most 4 pixels past 4 LSB and none past 8 (M3 plan
/// 19.2's "on RADV"). Control, on lavapipe first: the mirrored patch
/// against the upright fails that rule by the margin that fails it on
/// every driver the rule admits ([`mirror_fails_on_every_driver`]).
#[test]
#[ignore = "tier2: needs a GPU (RADV or ANV)"]
fn caps_on_radv() {
    tier2::require_hw_run();
    let began = Instant::now();
    let gpus = if AdapterChoice::from_env().is_some() {
        vec![hardware_gpu()]
    } else {
        let (gpus, seen) = hardware_gpus();
        if gpus.is_empty() {
            tier2::skip(format!("no GPU: Vulkan lists only {}", seen.join(", ")));
        }
        gpus
    };
    let lavapipe = gpu();
    if let Err(e) = mirror_fails_on_every_driver(lavapipe) {
        panic!("the mirrored patch, the control each GPU must fail, could pass on lavapipe: {e}");
    }
    let pictures = radv_pictures();
    let mut renderer = StillRenderer::new(lavapipe);
    let theirs: Vec<Image> = pictures
        .iter()
        .map(|(_, entry, caps, k)| still(&mut renderer, lavapipe, *entry, caps, *k).unwrap())
        .collect();
    let mut failures = Vec::new();
    for g in &gpus {
        let name = Driver::of(g).describe();
        let mut renderer = StillRenderer::new(g);
        let mut worst = (f64::INFINITY, 0.0f64);
        for ((what, entry, caps, k), want) in pictures.iter().zip(&theirs) {
            let got = match still(&mut renderer, g, *entry, caps, *k) {
                Ok(got) => got,
                Err(e) => {
                    failures.push(format!("{what} on {name}: {e}"));
                    continue;
                }
            };
            match drift_in(&got, want, OTHER_STEPS) {
                Ok(d) => {
                    worst = (worst.0.min(d.psnr), worst.1.max(d.max_lsb));
                    if let Err(e) = judge(&d, false) {
                        failures.push(format!("{what} on {name} against lavapipe: {e}"));
                    }
                }
                Err(e) => failures.push(format!("{what} on {name}: {e}")),
            }
        }
        bench::note(format!(
            "caps_on_radv on {name}: {} pictures against lavapipe, worst PSNR {:.2} dB, most \
             {:.0} LSB off",
            pictures.len(),
            worst.0,
            worst.1
        ));
    }
    bench::note(format!(
        "caps_on_radv ran in {:.1} s",
        began.elapsed().as_secs_f64()
    ));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The rows' main pictures, as `caps_on_radv` draws them on each GPU: each
/// fill at its pole and the glyph at both poles, upright and turned 90°,
/// on both entry points, by what, entry point, caps and whole view.
fn radv_pictures() -> Vec<(String, Entry, Caps, usize)> {
    let mut out = Vec::new();
    for entry in Entry::BOTH {
        for (pole, p) in POLE_NAME.into_iter().enumerate() {
            let k = POLE_VIEW[pole];
            let e = entry.name();
            out.push((
                format!("{p}_fill {e}"),
                entry,
                fill_at(pole, RING_DEG, EDGE_DEG),
                k,
            ));
            for rotation in IDEAL_TURNS {
                out.push((
                    format!("nadir_patch {e} {p} at {rotation:.0}°"),
                    entry,
                    patch_both(Glyph::Upright, EDGE_DEG, rotation),
                    k,
                ));
            }
        }
    }
    out
}

#[test]
fn set_caps_none_draws_as_a_fresh_renderer() {
    let gpu = gpu();
    let (path, fingerprint) = glyph_file();
    let patch = CapMode::Patch {
        path: path.clone(),
        fingerprint: fingerprint.clone(),
    };
    let caps = nadir(patch, 20.0, 2.0, 0.0);
    let spec = CapsSpec::load(&caps, |_, p| p.to_path_buf()).unwrap();
    let (down, size) = whole_view(3);
    let (up, _) = whole_view(2);
    let opts = StillOptions::default();
    let f = tripod_frame();
    let mut used = StillRenderer::new(gpu);
    used.set_caps(gpu, Some(&spec)).unwrap();
    used.set_caps(gpu, Some(&spec)).unwrap();
    assert_eq!(used.caps_remade(), 1, "one key, one MediaCaps");
    // A numbers-only change writes the uniform alone.
    let turned = CapsSpec::load(&nadir_turned(&caps, 90.0), |_, p| p.to_path_buf()).unwrap();
    used.set_caps(gpu, Some(&turned)).unwrap();
    assert_eq!(used.caps_remade(), 1, "a turn makes no MediaCaps");
    used.set_caps(gpu, Some(&spec)).unwrap();
    let _a = used.render(gpu, f, &up, size, &opts).unwrap();
    let held = used.render(gpu, f, &down, size, &opts).unwrap();
    used.set_caps(gpu, None).unwrap();
    let b = used.render(gpu, f, &down, size, &opts).unwrap();
    let fresh = StillRenderer::new(gpu)
        .render(gpu, f, &down, size, &opts)
        .unwrap();
    assert!(
        b == fresh,
        "after set_caps(None), a renderer draws as a fresh one"
    );
    // Control: without the set_caps(None), the cap is drawn.
    must_fail("the caps kept", held == fresh);
}

#[test]
fn fs_project_caps_with_both_poles_off_draws_fs_projects_bytes() {
    let gpu = gpu();
    let projector = Projector::new(gpu);
    let slot = tripod_slot();
    let off = CapsSpec::new(&Caps::default(), [None, None]).unwrap();
    assert!(off.is_off());
    let off = MediaCaps::new(gpu, &off).unwrap();
    let fill = CapsSpec::new(
        &nadir(CapMode::Fill { ring_deg: 2.0 }, 20.0, 2.0, 0.0),
        [None, None],
    );
    let fill = MediaCaps::new(gpu, &fill.unwrap()).unwrap();
    let (down, size) = whole_view(3);
    for filter in [Filter::Isotropic, Filter::Anisotropic] {
        let plain = project(&projector, &slot, None, &down, size, filter);
        let capped = project(&projector, &slot, Some(&off), &down, size, filter);
        assert!(
            plain == capped,
            "{filter:?}: fs_project_caps with both poles off isn't fs_project's picture"
        );
        // Control: a nadir fill differs inside the cap.
        let filled = project(&projector, &slot, Some(&fill), &down, size, filter);
        must_fail(
            "a nadir fill draws fs_project's picture",
            centre(&filled, size) == centre(&plain, size),
        );
    }
}

/// The D76 review's fifth finding: `fs_project_caps` samples the cap's
/// patch with a sampler that clamps U on every slot, so that, on a
/// wrapping slot with anisotropic filtering, a tap past the patch's left
/// edge never reads its right one. Two patches alike but for their
/// rightmost 16 columns (red in one, blue in the other) are drawn at the
/// nadir of the tripod's wrapping slot, anisotropic, into equirect
/// targets 4096 wide and 60 to 100 rows high, whose footprints near the
/// cap's edge are long along α (up to 16 to 1) and λ steps through its
/// fractions: every pixel well inside the cap whose uv lies in the
/// patch's left quarter is the same in both, to the byte.
///
/// Control: the pixels whose uv lies in the coloured columns differ.
#[test]
fn a_caps_patch_is_never_sampled_across_its_u_edge() {
    let gpu = gpu();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("caps-edges");
    std::fs::create_dir_all(&dir).unwrap();
    let side = 256usize;
    let cap_deg = 20.0;
    let caps_of = |name: &str, right: [u8; 4]| {
        let mut rgba = vec![0; side * side * 4];
        for (i, px) in rgba.chunks_mut(4).enumerate() {
            let x = i % side;
            px.copy_from_slice(if x >= side - 16 {
                &right
            } else {
                &[128, 128, 128, 255]
            });
        }
        let png = spherecut_render::caps::patch_png(side as u32, side as u32, &rgba).unwrap();
        let path = dir.join(format!("{name}.{}.png", std::process::id()));
        std::fs::write(&path, &png).unwrap();
        let fingerprint = Fingerprint {
            bytes: png.len() as u64,
            head: head_hash(&path).unwrap(),
        };
        let caps = nadir(CapMode::Patch { path, fingerprint }, cap_deg, 0.0, 0.0);
        MediaCaps::new(gpu, &CapsSpec::load(&caps, |_, p| p.to_path_buf()).unwrap()).unwrap()
    };
    let (red, blue) = (
        caps_of("red", [255, 0, 0, 255]),
        caps_of("blue", [0, 0, 255, 255]),
    );
    let projector = Projector::new(gpu);
    let slot = tripod_slot();
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for h in (60..=100).step_by(4) {
        let size = (4096, h);
        let view = ViewParams {
            out: spherecut_render::OutKind::Equirect,
            framing: None,
            ..whole_view(3).0
        };
        let a = project(
            &projector,
            &slot,
            Some(&red),
            &view,
            size,
            Filter::Anisotropic,
        );
        let b = project(
            &projector,
            &slot,
            Some(&blue),
            &view,
            size,
            Filter::Anisotropic,
        );
        let texel = a.len() / (size.0 * size.1) as usize;
        for y in 0..size.1 {
            for x in 0..size.0 {
                let d = reference::sphere_dir(&view, size, f64::from(x) + 0.5, f64::from(y) + 0.5);
                let (alpha, phi) = polar(0, d);
                if alpha > cap_deg - 0.5 {
                    continue;
                }
                let u = 0.5 + 0.5 * (alpha / cap_deg) * phi.to_radians().cos();
                let i = (y * size.0 + x) as usize * texel;
                let same = a[i..i + texel] == b[i..i + texel];
                if u < 0.25 {
                    left.push((h, x, y, same));
                } else if u > 1.0 - 8.0 / side as f64 {
                    right.push(same);
                }
            }
        }
    }
    eprintln!(
        "{} pixels in the patch's left quarter, {} in its coloured columns",
        left.len(),
        right.len()
    );
    assert!(left.len() > 1000 && !right.is_empty());
    let crossed: Vec<_> = left.iter().filter(|p| !p.3).collect();
    assert!(
        crossed.is_empty(),
        "{} of {} pixels in the patch's left quarter read its right edge: {:?}",
        crossed.len(),
        left.len(),
        &crossed[..crossed.len().min(8)]
    );
    // Control: where the patches differ, the pictures do.
    must_fail(
        "the coloured columns drawn alike",
        right.iter().all(|&same| same),
    );
}

/// The D76 review's first finding: a fill draws the ring at its own
/// azimuth. On synth's sectors scene (the tripod's discs, its ground and
/// sky each in six coloured sectors), with a fill at each pole as the
/// rows draw it, through both entry points on lavapipe and in the CPU
/// reference: in the middle 30° of each sector, the mean display colour
/// of the pixels just inside the cap's edge (α from α_cap − edge − 1.5°
/// to α_cap − edge − 0.5°, where the fill alone shows) is synth's colour
/// of the ring at the sector's middle azimuth, within
/// [`SECTOR_MARGIN`] on every channel.
///
/// Controls: the same means held to the ring at φ + 180°, and to the
/// ring mirrored (at −φ), fail.
#[test]
fn a_fill_draws_the_ring_at_its_own_azimuth() {
    let gpu = gpu();
    static PAIR: OnceLock<[LensFrame; 2]> = OnceLock::new();
    static FRAME: OnceLock<Frame> = OnceLock::new();
    let pair = both(PAIR.get_or_init(|| rung::pair(Pattern::Sectors)));
    let equirect = FRAME.get_or_init(|| {
        let img = render_equirect(Pattern::Sectors, 1024, 512, 0, 2);
        frame(&img, Kind::Nv12, limited709(), 0)
    });
    let mut renderer = StillRenderer::new(gpu);
    let opts = StillOptions::default();
    // Each picture's display RGB, by pole, then entry point, GPU and CPU.
    let mut pictures: Vec<(String, usize, Vec<f64>)> = Vec::new();
    for pole in 0..2 {
        let caps = fill_at(pole, RING_DEG, EDGE_DEG);
        let spec = spec_of(&caps);
        let (view, size) = whole_view(POLE_VIEW[pole]);
        renderer.set_caps(gpu, Some(&spec)).unwrap();
        let lenses = pair.map(|frame| spherecut_render::LensFrame {
            frame,
            from: PlaneSource::Bytes,
        });
        let source = SourceFrames::Pair {
            lenses,
            rig: &x5().rig,
            gains: UNIT,
        };
        let rig = renderer
            .render_blurred(gpu, source, std::slice::from_ref(&view), size, &opts)
            .unwrap();
        let flat = renderer.render(gpu, equirect, &view, size, &opts).unwrap();
        renderer.set_caps(gpu, None).unwrap();
        let caps_ref = CapsRef::new(&caps, &spec);
        let rig_cpu = reference::render_rig_caps_of(
            &ready(pair),
            &x5().rig,
            UNIT,
            &view,
            size,
            &RigOptions::default(),
            Some(&caps_ref),
        )
        .unwrap();
        let flat_cpu = reference::render_caps(
            equirect,
            &view,
            size,
            &reference::Options {
                level0: false,
                placement: Placement::FULL,
            },
            Some(&caps_ref),
        )
        .unwrap();
        let name = POLE_NAME[pole];
        pictures.push((format!("{name} fs_rig"), pole, unit(&rig)));
        pictures.push((format!("{name} fs_project_caps"), pole, unit(&flat)));
        pictures.push((format!("{name} rig reference"), pole, rig_cpu.data));
        pictures.push((format!("{name} equirect reference"), pole, flat_cpu.data));
    }
    // Whether every picture's fill, sector by sector, is the ring at the
    // azimuth `at` maps the sector's middle to.
    let holds = |at: &dyn Fn(f64) -> f64| -> Result<(), String> {
        let (mut wrong, mut worst) = (Vec::new(), 0.0f64);
        for (name, pole, rgb) in &pictures {
            for (sector, mean) in fill_by_sector(*pole, rgb).into_iter().enumerate() {
                let middle = SECTOR_DEG * (sector as f64 + 0.5);
                let ring = color(
                    Pattern::Sectors,
                    at_pole(*pole, CAP_DEG + RING_DEG, at(middle)),
                    0,
                );
                let off = (0..3)
                    .map(|c| (mean[c] - ring[c]).abs())
                    .fold(0.0, f64::max);
                worst = worst.max(off);
                if off > SECTOR_MARGIN {
                    wrong.push(format!("{name} sector {sector}: {off:.3}"));
                }
            }
        }
        eprintln!("the fills' means against the ring: at most {worst:.3} off");
        if wrong.is_empty() {
            Ok(())
        } else {
            Err(wrong.join("; "))
        }
    };
    holds(&|phi| phi).unwrap();
    must_fail("the ring at φ + 180°", holds(&|phi| phi + 180.0));
    must_fail("the ring mirrored", holds(&|phi| -phi));
}

/// How far a fill's mean colour in a sector's middle may be from synth's
/// ring there, on any display channel: the sectors differ from their
/// opposite and their mirror by at least 0.25.
const SECTOR_MARGIN: f64 = 0.05;

/// The mean display RGB of `rgb`, pole `pole`'s view, in each of synth's
/// sectors' middle 30° of azimuth, over the pixels from α_cap − edge −
/// 1.5° to α_cap − edge − 0.5°, where the fill alone shows.
fn fill_by_sector(pole: usize, rgb: &[f64]) -> Vec<[f64; 3]> {
    let n = SECTOR_COLORS.len();
    let mut sum = vec![[0.0f64; 4]; n];
    let (from, to) = (CAP_DEG - EDGE_DEG - 1.5, CAP_DEG - EDGE_DEG - 0.5);
    for (&d, px) in dirs(POLE_VIEW[pole]).iter().zip(rgb.chunks(3)) {
        let (alpha, phi) = polar(pole, d);
        if alpha < from || alpha > to {
            continue;
        }
        let phi = phi.rem_euclid(360.0);
        let sector = ((phi / SECTOR_DEG) as usize).min(n - 1);
        let middle = SECTOR_DEG * (sector as f64 + 0.5);
        if (phi - middle).abs() > 15.0 {
            continue;
        }
        let cell = &mut sum[sector];
        for c in 0..3 {
            cell[c] += px[c];
        }
        cell[3] += 1.0;
    }
    sum.iter()
        .map(|s| {
            assert!(s[3] >= 20.0, "{} pixels in a sector's middle", s[3]);
            [s[0] / s[3], s[1] / s[3], s[2] / s[3]]
        })
        .collect()
}

#[test]
fn a_media_caps_made_on_another_thread_draws_its_cap() {
    let gpu = gpu();
    let (path, fingerprint) = glyph_file();
    let caps = Caps {
        zenith: Some(Box::new(Cap {
            mode: CapMode::Patch {
                path: path.clone(),
                fingerprint: fingerprint.clone(),
            },
            cap_deg: 20.0,
            edge_deg: 2.0,
            rotation_deg: 0.0,
        })),
        ..nadir(CapMode::Fill { ring_deg: 2.0 }, 20.0, 2.0, 0.0)
    };
    // As the window's job: loaded and made off the thread that draws.
    let there = std::thread::spawn({
        let caps = caps.clone();
        move || {
            let spec = CapsSpec::load(&caps, |_, p| p.to_path_buf()).unwrap();
            MediaCaps::new(gpu, &spec).unwrap()
        }
    })
    .join()
    .unwrap();
    let here =
        MediaCaps::new(gpu, &CapsSpec::load(&caps, |_, p| p.to_path_buf()).unwrap()).unwrap();
    assert_eq!(there.key(), here.key());
    let projector = Projector::new(gpu);
    let slot = tripod_slot();
    for k in [3, 2] {
        let (view, size) = whole_view(k);
        let filter = Filter::Isotropic;
        let off = project(&projector, &slot, None, &view, size, filter);
        let drawn = project(&projector, &slot, Some(&there), &view, size, filter);
        let own = project(&projector, &slot, Some(&here), &view, size, filter);
        assert!(
            drawn == own,
            "view {k}: the other thread's caps draw otherwise"
        );
        assert!(
            centre(&drawn, size) != centre(&off, size),
            "view {k}: the cap's pixels are caps off's"
        );
        if k == 3 {
            // The fill hides the nadir's disc; control: the same draw
            // with none shows it.
            assert!(!disc_shows(&drawn, size), "the nadir fill leaves the disc");
            must_fail("the disc hidden with no caps", !disc_shows(&off, size));
        }
    }
}

/// The caps are drawn in the plain picture alone (M3 plan 18.3, 10.3):
/// with a nadir fill held, every debug mode's picture looking down, the
/// pair's in each of `DebugMode::RIG` and the equirect's in each of
/// `DebugMode::ALL`, is the uncapped renderer's to the byte.
///
/// Control: the plain picture (`DebugMode::Off`) differs.
#[test]
fn the_caps_draw_in_the_plain_picture_alone() {
    let gpu = gpu();
    let caps = fill_at(0, RING_DEG, EDGE_DEG);
    let mut capped = StillRenderer::new(gpu);
    capped.set_caps(gpu, Some(&spec_of(&caps))).unwrap();
    let mut plain = StillRenderer::new(gpu);
    for (entry, modes) in [
        (Entry::Rig, &DebugMode::RIG[..]),
        (Entry::Equirect, &DebugMode::ALL[..]),
    ] {
        for &debug in modes {
            let opts = StillOptions {
                debug,
                ..StillOptions::default()
            };
            let a = render_entry(&mut capped, gpu, entry, 3, &opts).unwrap();
            let b = render_entry(&mut plain, gpu, entry, 3, &opts).unwrap();
            if debug == DebugMode::Off {
                must_fail("the plain picture uncapped", a == b);
            } else {
                assert!(a == b, "{} in {debug:?} draws the caps", entry.name());
            }
        }
    }
}

/// The fill's soft edge lies inside α_cap, smoothstepped over e (M3 plan
/// 18.3): with the ring at the pole (`ring_deg` −20, the disc's dark),
/// where the edge shows against the ground as a fill matched to the
/// ground hides it, each pole's 20° fill with its 2° edge on both entry
/// points is the CPU reference's within D32's CPU rule at its fixed
/// numbers (no channel past 0.1, at least 36 dB).
///
/// Control: the same pictures against the CPU reference's edge 0 (a hard
/// edge at α_cap, as an edge outside α_cap draws there) fail it.
#[test]
fn the_fills_edge_lies_inside_the_cap() {
    let gpu = gpu();
    let mut renderer = StillRenderer::new(gpu);
    for (pole, &k) in POLE_VIEW.iter().enumerate() {
        let soft = fill_at(pole, -20.0, EDGE_DEG);
        let hard = fill_at(pole, -20.0, 0.0);
        for entry in Entry::BOTH {
            let got = unit(&still(&mut renderer, gpu, entry, &soft, k).unwrap());
            let size = whole_view(k).1;
            let held = |want: &ImageF64| {
                let (p, m) = (psnr_of(size, &got, &want.data), max_diff(&got, &want.data));
                if p >= CPU_FLOOR_DB && m <= CPU_MAX_CHANNEL {
                    Ok(())
                } else {
                    Err(format!("{p:.2} dB, {m:.4} at most"))
                }
            };
            let what = format!("{} {}", POLE_NAME[pole], entry.name());
            if let Err(e) = held(&cpu(entry, &soft, k)) {
                panic!("{what}: the soft edge against the reference's: {e}");
            }
            must_fail(
                &format!("{what} against a hard edge"),
                held(&cpu(entry, &hard, k)),
            );
        }
    }
}

/// A pair's capped pixels carry its exposure match, and its picture the
/// output frame's dim (M3.21's review; neither was compared with the
/// reference on a pair before): the nadir fill under unlike gains, in a
/// frame half the view's width with 40 % past it, is the CPU reference's
/// within D32's CPU rule at its fixed numbers (no channel past 0.1, at
/// least 36 dB), and so are the cap's own pixels alone.
///
/// Controls, each the reference with one thing lost: the gains inside the
/// cap, which a fill stitched at unit gains would draw; the gains
/// everywhere; the frame, so that nothing is dimmed.
#[test]
fn a_fill_carries_the_pairs_gains_and_its_frames_dim() {
    const GAINS: [[f64; 3]; 2] = [[1.5, 1.4, 1.3], [0.6, 0.7, 0.8]];
    let gpu = gpu();
    let caps = fill_at(0, RING_DEG, EDGE_DEG);
    let spec = spec_of(&caps);
    let k = POLE_VIEW[0];
    let (whole, size) = whole_view(k);
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    let framed = whole.framed(Framing {
        rect: [w / 4.0, 0.0, w / 2.0, h],
        dim: 0.4,
    });
    // The view's lens spans the frame's width, half the target's, so the
    // whole view's pixels aren't the framed one's: the cap's are found in
    // the framed view itself.
    let inside: Vec<bool> = {
        let dir = super::ideal_dir(&framed, size);
        (0..size.1)
            .flat_map(|j| (0..size.0).map(move |i| (i, j)))
            .map(|(i, j)| {
                dir(f64::from(i) + 0.5, f64::from(j) + 0.5)
                    .is_some_and(|d| polar(0, d).0 < CAP_DEG - EDGE_DEG)
            })
            .collect()
    };
    assert!(
        inside.iter().filter(|m| **m).count() > 500,
        "the cap is in view"
    );
    let reference = |view: &ViewParams, gains: [[f64; 3]; 2]| {
        let caps = CapsRef::new(&caps, &spec);
        let opts = RigOptions::default();
        let pair = ready(tripod_pair());
        reference::render_rig_caps_of(&pair, &x5().rig, gains, view, size, &opts, Some(&caps))
            .unwrap()
    };
    let ((want, unit_gains), (undimmed, got)) = std::thread::scope(|s| {
        let want = s.spawn(|| reference(&framed, GAINS));
        let unit_gains = s.spawn(|| reference(&framed, UNIT));
        let undimmed = s.spawn(|| {
            let whole = Framing {
                rect: [w / 4.0, 0.0, w / 2.0, h],
                dim: 1.0,
            };
            reference(&whole_view(k).0.framed(whole), GAINS)
        });
        let lenses = tripod_pair().map(|frame| spherecut_render::LensFrame {
            frame,
            from: PlaneSource::Bytes,
        });
        let source = SourceFrames::Pair {
            lenses,
            rig: &x5().rig,
            gains: GAINS,
        };
        let mut renderer = StillRenderer::new(gpu);
        renderer.set_caps(gpu, Some(&spec)).unwrap();
        let views = std::slice::from_ref(&framed);
        let got = renderer
            .render_blurred(gpu, source, views, size, &StillOptions::default())
            .unwrap();
        (
            (want.join().unwrap(), unit_gains.join().unwrap()),
            (undimmed.join().unwrap(), unit(&got)),
        )
    });
    let held = |want: &ImageF64| {
        let (p, m) = (psnr_of(size, &got, &want.data), max_diff(&got, &want.data));
        let cap = masked_psnr(&got, want, &inside);
        if p.min(cap) >= CPU_FLOOR_DB && m <= CPU_MAX_CHANNEL {
            Ok((p, cap, m))
        } else {
            Err(format!("{p:.2} dB, {cap:.2} dB in the cap, {m:.4} at most"))
        }
    };
    match held(&want) {
        Ok(read) => eprintln!("(dB, dB in the cap, largest channel): {read:.4?}"),
        Err(e) => panic!("against the reference: {e}"),
    }
    let mut lost_in_the_cap = want.clone();
    for (at, _) in inside.iter().enumerate().filter(|(_, m)| **m) {
        let px = 3 * at..3 * at + 3;
        lost_in_the_cap.data[px.clone()].copy_from_slice(&unit_gains.data[px]);
    }
    for (what, control) in [
        ("the cap at unit gains", &lost_in_the_cap),
        ("the whole pair at unit gains", &unit_gains),
        ("nothing dimmed past the frame", &undimmed),
    ] {
        eprintln!("control, {what}: {}", must_fail(what, held(control)));
    }
}

/// Caps with `mode` at the nadir alone, `cap_deg` wide with an edge of
/// `edge_deg`, turned `rotation_deg`.
fn nadir(mode: CapMode, cap_deg: f64, edge_deg: f64, rotation_deg: f64) -> Caps {
    Caps {
        nadir: Some(Box::new(Cap {
            mode,
            cap_deg,
            edge_deg,
            rotation_deg,
        })),
        zenith: None,
    }
}

/// `caps` with the nadir turned `rotation_deg`.
fn nadir_turned(caps: &Caps, rotation_deg: f64) -> Caps {
    let mut caps = caps.clone();
    if let Some(cap) = caps.nadir.as_mut() {
        cap.rotation_deg = rotation_deg;
    }
    caps
}

/// synth's tripod scene's equirect, 1024 × 512, as 8-bit limited-range
/// NV12, BT.709, made once per binary, with what the manifest records of
/// it.
fn equirect_source() -> &'static Source {
    static S: OnceLock<Source> = OnceLock::new();
    S.get_or_init(|| {
        let img: RgbImage = render_equirect(Pattern::Tripod, 1024, 512, 0, 2);
        Source::new("tripod", frame(&img, Kind::Nv12, limited709(), 0))
    })
}

/// [`equirect_source`]'s frame.
fn tripod_frame() -> &'static Frame {
    &equirect_source().frame
}

/// The X5-like camera's pair of the tripod scene, infinitely far, by
/// track.
fn tripod_pair() -> Pair {
    static FRAMES: OnceLock<[LensFrame; 2]> = OnceLock::new();
    both(FRAMES.get_or_init(|| rung::pair(Pattern::Tripod)))
}

/// [`tripod_pair`] as the manifest records it, under `x5().rig` at unit
/// gains.
fn pair_source() -> PairSource<'static> {
    let x5 = x5();
    let geometry = pair_geometry(&x5.planted, &far(), f64::INFINITY);
    let [a, b] = tripod_pair();
    PairSource::new("tripod", [a, b], &x5.cal, geometry, &x5.rig, UNIT)
}

/// [`tripod_frame`] uploaded into a slot of its own, with its mips.
fn tripod_slot() -> GpuFrame {
    let gpu = gpu();
    let f = tripod_frame();
    let shape = SlotShape::of(&f.layout, f.size).unwrap();
    let slot = GpuFrame::new(gpu, &shape).unwrap();
    Uploader::new(gpu).upload(gpu, f, &slot).unwrap();
    slot
}

/// synth's glyph as a PNG in the target's scratch, written once per
/// binary, with its fingerprint: never stored in the tree.
fn glyph_file() -> &'static (PathBuf, Fingerprint) {
    &glyph_files()[Glyph::Upright as usize].file
}

/// The glyph as drawn, and as the controls draw it wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Glyph {
    Upright,
    /// Flipped left to right: 18.3's mirrored patch.
    Mirrored,
    /// Flipped top to bottom: a wrong sign of z at one pole.
    Flipped,
}

impl Glyph {
    const ALL: [Glyph; 3] = [Glyph::Upright, Glyph::Mirrored, Glyph::Flipped];

    fn name(self) -> &'static str {
        match self {
            Glyph::Upright => "glyph",
            Glyph::Mirrored => "mirrored",
            Glyph::Flipped => "flipped",
        }
    }

    /// Its RGBA8 pixels at [`GLYPH_SIDE`]².
    fn rgba(self) -> Vec<u8> {
        let side = GLYPH_SIDE as usize;
        let upright = glyph_rgba(GLYPH_SIDE);
        let mut out = vec![0; upright.len()];
        for y in 0..side {
            for x in 0..side {
                let (sx, sy) = match self {
                    Glyph::Upright => (x, y),
                    Glyph::Mirrored => (side - 1 - x, y),
                    Glyph::Flipped => (x, side - 1 - y),
                };
                let (to, from) = (4 * (y * side + x), 4 * (sy * side + sx));
                out[to..to + 4].copy_from_slice(&upright[from..from + 4]);
            }
        }
        out
    }
}

/// The glyph's side in pixels.
const GLYPH_SIDE: u32 = 256;

/// A glyph's PNG on disk, its fingerprint and its FNV-64.
struct GlyphFile {
    file: (PathBuf, Fingerprint),
    fnv64: u64,
}

/// Each of [`Glyph::ALL`] as a PNG in the target's scratch, written once
/// per binary: never stored in the tree.
fn glyph_files() -> &'static [GlyphFile; 3] {
    static G: OnceLock<[GlyphFile; 3]> = OnceLock::new();
    G.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("caps-glyph");
        std::fs::create_dir_all(&dir).unwrap();
        Glyph::ALL.map(|g| {
            let png = spherecut_render::caps::patch_png(GLYPH_SIDE, GLYPH_SIDE, &g.rgba()).unwrap();
            let path = dir.join(format!("{}.png", g.name()));
            let part = dir.join(format!("{}.png.{}", g.name(), std::process::id()));
            std::fs::write(&part, &png).unwrap();
            std::fs::rename(&part, &path).unwrap();
            let fingerprint = Fingerprint {
                bytes: png.len() as u64,
                head: head_hash(&path).unwrap(),
            };
            GlyphFile {
                file: (path, fingerprint),
                fnv64: fnv1a64(&png),
            }
        })
    })
}

/// `slot` through `view` by the projector, with `caps` through
/// `fs_project_caps` or none through `fs_project`: the linear target's
/// f16 bytes.
fn project(
    projector: &Projector,
    slot: &GpuFrame,
    caps: Option<&MediaCaps>,
    view: &ViewParams,
    size: (u32, u32),
    filter: Filter,
) -> Vec<u8> {
    let gpu = gpu();
    let target = LinearTarget::new(gpu, size).unwrap();
    let source = match caps {
        Some(caps) => SourceRef::EquirectCaps { slot, caps },
        None => SourceRef::Equirect(slot),
    };
    let mut enc = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    projector
        .record(
            &mut enc,
            source,
            view,
            &target,
            filter,
            DebugMode::Off,
            None,
        )
        .unwrap();
    gpu.queue.submit([enc.finish()]);
    read_texture(gpu, target.texture(), 0).unwrap().data
}

/// The half side of the box at a view's middle that [`centre`] reads: 12
/// px of a 90° view at 256², within α 7.6° of the pole, inside the
/// tripod's 10° disc and a 20° cap.
const CENTRE_HALF: u32 = 12;

/// The linear RGB of the box at the middle of a drawn target's f16 bytes.
fn centre(bytes: &[u8], (w, h): (u32, u32)) -> Vec<[f32; 3]> {
    let texel = bytes.len() / (w * h) as usize;
    let (cx, cy) = (w / 2, h / 2);
    let mut out = Vec::new();
    for y in cy - CENTRE_HALF..cy + CENTRE_HALF {
        for x in cx - CENTRE_HALF..cx + CENTRE_HALF {
            let i = (y * w + x) as usize * texel;
            let c =
                |k: usize| f16_to_f32(u16::from_le_bytes([bytes[i + 2 * k], bytes[i + 2 * k + 1]]));
            out.push([c(0), c(1), c(2)]);
        }
    }
    out
}

/// Whether the tripod's dark disc shows at the view's middle: its mean
/// linear luma under 0.03, where the disc's is about 0.004 and the
/// ground's about 0.11.
fn disc_shows(bytes: &[u8], size: (u32, u32)) -> bool {
    let c = centre(bytes, size);
    let mean = c
        .iter()
        .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
        .sum::<f32>()
        / c.len() as f32;
    mean < 0.03
}

/// Caps of `mode` at both poles, `cap_deg` wide with an edge of
/// `edge_deg`, turned `rotation_deg`.
fn both_poles(mode: CapMode, cap_deg: f64, edge_deg: f64, rotation_deg: f64) -> Caps {
    let cap = || {
        Some(Box::new(Cap {
            mode: mode.clone(),
            cap_deg,
            edge_deg,
            rotation_deg,
        }))
    };
    Caps {
        nadir: cap(),
        zenith: cap(),
    }
}

/// 18.3's sentence's directions at α = α_cap / 2 of a 20° cap, by hand,
/// at φ = 0°, 90°, 180° and 270° and at the pole, for the nadir then the
/// zenith; φ runs from the PNG's right towards its bottom, atan2(z, x) at
/// the nadir and atan2(−z, x) at the zenith.
fn hand_built() -> [[DVec3; 5]; 2] {
    let (s, c) = 10f64.to_radians().sin_cos();
    [
        [
            DVec3::new(s, -c, 0.0),
            DVec3::new(0.0, -c, s),
            DVec3::new(-s, -c, 0.0),
            DVec3::new(0.0, -c, -s),
            DVec3::NEG_Y,
        ],
        [
            DVec3::new(s, c, 0.0),
            DVec3::new(0.0, c, -s),
            DVec3::new(-s, c, 0.0),
            DVec3::new(0.0, c, s),
            DVec3::Y,
        ],
    ]
}

/// The uv 18.3 gives [`hand_built`]'s directions, at rotation 0.
const HAND_UV: [[f64; 2]; 5] = [
    [0.75, 0.5],
    [0.5, 0.75],
    [0.25, 0.5],
    [0.5, 0.25],
    [0.5, 0.5],
];

/// Whether `got` is `want` to 1e-12.
fn near(got: [f64; 2], want: [f64; 2]) -> bool {
    (got[0] - want[0]).abs() < 1e-12 && (got[1] - want[1]).abs() < 1e-12
}

/// 18.3's mapping written wrong, for the controls: φ at the zenith taken
/// as the nadir's, or the turn's sign flipped.
fn uv_wrong(d: DVec3, rotation_deg: f64, zenith_as_nadir: bool, turn_back: bool) -> [f64; 2] {
    let rho = d.x.hypot(d.z);
    let (alpha, phi) = if d.y < 0.0 || zenith_as_nadir {
        (rho.atan2(d.y.abs()), d.z.atan2(d.x))
    } else {
        (rho.atan2(d.y), (-d.z).atan2(d.x))
    };
    let r = rotation_deg.to_radians() * if turn_back { -1.0 } else { 1.0 };
    let s = alpha / 20f64.to_radians();
    [
        0.5 + 0.5 * s * (phi - r).cos(),
        0.5 + 0.5 * s * (phi - r).sin(),
    ]
}

#[test]
fn the_references_map_18_3s_directions_to_their_uv() {
    let fill = CapMode::Fill { ring_deg: 2.0 };
    for rotation in [0.0, 90.0] {
        let caps = both_poles(fill.clone(), 20.0, 0.0, rotation);
        let spec = spherecut_render::caps::CapsSpec::new(&caps, [None, None]).unwrap();
        let reference = CapsRef::new(&caps, &spec);
        for (pole, dirs) in hand_built().into_iter().enumerate() {
            let want_pole = spherecut_render::caps::Pole::ALL[pole];
            for (k, d) in dirs.into_iter().enumerate() {
                // At 90° only φ = 0 (+X, the view's right looking down or
                // up) is asked: the PNG's top, (0.5, 0.25).
                let want = if rotation == 0.0 {
                    HAND_UV[k]
                } else if k == 0 {
                    [0.5, 0.25]
                } else {
                    continue;
                };
                let (p, uv) = reference.uv(d).unwrap();
                assert_eq!(p, want_pole);
                assert!(near(uv, want), "the reference, {d} at {rotation}°: {uv:?}");
                let (p, uv) = capped_uv(&caps, d).unwrap();
                assert_eq!(p, pole);
                assert!(near(uv, want), "synth, {d} at {rotation}°: {uv:?}");
            }
        }
    }
    // Past the cap and at a pole with none, no uv.
    let caps = Caps {
        zenith: None,
        ..both_poles(fill, 20.0, 0.0, 0.0)
    };
    let spec = spherecut_render::caps::CapsSpec::new(&caps, [None, None]).unwrap();
    let reference = CapsRef::new(&caps, &spec);
    assert!(reference.uv(DVec3::Y).is_none());
    let (s, c) = 20.5f64.to_radians().sin_cos();
    assert!(reference.uv(DVec3::new(s, -c, 0.0)).is_none());
    // Controls: the zenith's φ taken as the nadir's fails at 90° and 270°,
    // and the turn's sign flipped puts +X at the PNG's bottom.
    let zenith = hand_built()[1];
    for k in [1, 3] {
        must_fail(
            "the zenith's φ as atan2(z, x)",
            near(uv_wrong(zenith[k], 0.0, true, false), HAND_UV[k]),
        );
    }
    for dirs in hand_built() {
        let wrong = uv_wrong(dirs[0], 90.0, false, true);
        assert!(near(wrong, [0.5, 0.75]), "{wrong:?}");
        must_fail("the turn's sign flipped", near(wrong, [0.5, 0.25]));
    }
}

// The rows' scene and draws.

/// The caps' numbers in every row, the agent reference's example: a cap
/// of 20° with an edge of 2° and a ring 2° past it, outside the tripod's
/// 10° discs.
const CAP_DEG: f64 = 20.0;
const EDGE_DEG: f64 = 2.0;
const RING_DEG: f64 = 2.0;

/// The poles by index, nadir first, as `Pole::ALL` orders them, the
/// whole view that looks at each (rung 1's −Y and +Y) and its name in the
/// manifest's keys.
const POLE_VIEW: [usize; 2] = [3, 2];
const POLE_NAME: [&str; 2] = ["nadir", "zenith"];

/// The two entry points a row draws: the tripod pair through `fs_rig`
/// and the tripod equirect through `fs_project_caps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    Rig,
    Equirect,
}

impl Entry {
    const BOTH: [Entry; 2] = [Entry::Rig, Entry::Equirect];

    fn name(self) -> &'static str {
        match self {
            Entry::Rig => "rig",
            Entry::Equirect => "equirect",
        }
    }
}

/// One cap of `mode`.
fn one_cap(mode: CapMode, edge_deg: f64, rotation_deg: f64) -> Option<Box<Cap>> {
    Some(Box::new(Cap {
        mode,
        cap_deg: CAP_DEG,
        edge_deg,
        rotation_deg,
    }))
}

/// A fill at `pole` alone, `ring_deg` past the cap, with an edge of
/// `edge_deg`.
fn fill_at(pole: usize, ring_deg: f64, edge_deg: f64) -> Caps {
    let cap = one_cap(CapMode::Fill { ring_deg }, edge_deg, 0.0);
    if pole == 0 {
        Caps {
            nadir: cap,
            zenith: None,
        }
    } else {
        Caps {
            nadir: None,
            zenith: cap,
        }
    }
}

/// `glyph` as a patch at both poles.
fn patch_both(glyph: Glyph, edge_deg: f64, rotation_deg: f64) -> Caps {
    let (path, fingerprint) = &glyph_files()[glyph as usize].file;
    let mode = CapMode::Patch {
        path: path.clone(),
        fingerprint: fingerprint.clone(),
    };
    Caps {
        nadir: one_cap(mode.clone(), edge_deg, rotation_deg),
        zenith: one_cap(mode, edge_deg, rotation_deg),
    }
}

/// The spec of `caps`, its patches read from their files, made once per
/// binary for each caps (loading a patch and building its chain takes a
/// few milliseconds, and the rows ask for each caps' spec several times).
fn spec_of(caps: &Caps) -> Arc<CapsSpec> {
    static SPECS: Mutex<Vec<(Caps, Arc<CapsSpec>)>> = Mutex::new(Vec::new());
    let mut specs = SPECS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, spec)) = specs.iter().find(|(c, _)| c == caps) {
        return spec.clone();
    }
    let spec = CapsSpec::load(caps, |_, p| p.to_path_buf())
        .unwrap_or_else(|(pole, e)| panic!("the {} patch: {e}", pole.name()));
    let spec = Arc::new(spec);
    specs.push((caps.clone(), spec.clone()));
    spec
}

/// What a row's manifest entry records of its caps beside its source's:
/// each pole's numbers, a patch by its PNG's FNV-64 (never its path,
/// which is the run's scratch), and the controls' PNGs' too.
fn caps_about(caps: &Caps) -> Value {
    let pole = |cap: &Option<Box<Cap>>| match cap.as_deref() {
        None => Value::Null,
        Some(cap) => {
            let mut v = json!({
                "cap_deg": cap.cap_deg,
                "edge_deg": cap.edge_deg,
                "rotation_deg": cap.rotation_deg,
            });
            match &cap.mode {
                CapMode::Fill { ring_deg } => {
                    v["kind"] = json!("fill");
                    v["ring_deg"] = json!(ring_deg);
                }
                CapMode::Patch { path, .. } => {
                    v["kind"] = json!("patch");
                    let fnv = glyph_files()
                        .iter()
                        .find(|g| &g.file.0 == path)
                        .map(|g| g.fnv64);
                    v["png_fnv64"] = json!(fnv.map(|f| format!("{f:016x}")));
                }
            }
            v
        }
    };
    let mut about = json!({ "nadir": pole(&caps.nadir), "zenith": pole(&caps.zenith) });
    if [&caps.nadir, &caps.zenith].iter().any(|c| {
        matches!(
            c.as_deref(),
            Some(Cap {
                mode: CapMode::Patch { .. },
                ..
            })
        )
    }) {
        for (g, file) in Glyph::ALL.iter().zip(glyph_files()) {
            about["pngs_fnv64"][g.name()] = json!(format!("{:016x}", file.fnv64));
        }
    }
    about
}

/// The views a row draws, for its manifest entry.
fn views_about(poles: &[usize]) -> Vec<Value> {
    poles
        .iter()
        .map(|&p| {
            let (view, size) = whole_view(POLE_VIEW[p]);
            view_about(&view, size)
        })
        .collect()
}

/// `caps` on `entry` through whole view `k` by `renderer`, as the rows
/// draw it outside a run (`caps_on_radv` and its Tier 1 half).
fn still(
    renderer: &mut StillRenderer,
    gpu: &Gpu,
    entry: Entry,
    caps: &Caps,
    k: usize,
) -> Result<Image, RenderError> {
    renderer.set_caps(gpu, Some(&spec_of(caps)))?;
    let got = render_entry(renderer, gpu, entry, k, &StillOptions::default());
    renderer.set_caps(gpu, None)?;
    got
}

/// `entry` through whole view `k` by `renderer` with `opts`, with
/// whatever caps the renderer holds.
fn render_entry(
    renderer: &mut StillRenderer,
    gpu: &Gpu,
    entry: Entry,
    k: usize,
    opts: &StillOptions,
) -> Result<Image, RenderError> {
    let (view, size) = whole_view(k);
    match entry {
        Entry::Rig => {
            let lenses = tripod_pair().map(|frame| spherecut_render::LensFrame {
                frame,
                from: PlaneSource::Bytes,
            });
            let source = SourceFrames::Pair {
                lenses,
                rig: &x5().rig,
                gains: UNIT,
            };
            renderer.render_blurred(gpu, source, std::slice::from_ref(&view), size, opts)
        }
        Entry::Equirect => renderer.render(gpu, tripod_frame(), &view, size, opts),
    }
}

/// `caps` on `entry` through whole view `k` by the run's renderer, the
/// picture held by the row's `pictures_fnv64`; the renderer's caps are
/// set first and taken away after, so the rows after it draw none.
fn draw(run: &mut Run<'_>, entry: Entry, caps: &Caps, k: usize) -> Option<Image> {
    if let Err(e) = run.renderer.set_caps(run.gpu, Some(&spec_of(caps))) {
        run.fail(format!("set_caps: {e} ({})", e.code()));
        return None;
    }
    let (view, size) = whole_view(k);
    let opts = StillOptions::default();
    let got = match entry {
        Entry::Rig => {
            let pair = pair_source();
            run.render_pair(&pair, &x5().rig, UNIT, &view, size, opts)
                .map(|s| s.image)
        }
        Entry::Equirect => run.render_held(tripod_frame(), &view, size, opts),
    };
    if let Err(e) = run.renderer.set_caps(run.gpu, None) {
        run.fail(format!("set_caps(None): {e} ({})", e.code()));
    }
    got
}

/// The CPU reference's picture of `caps` on `entry` through whole view
/// `k`: `render_rig_caps_of` of the pair or `render_caps` of the frame.
fn cpu(entry: Entry, caps: &Caps, k: usize) -> ImageF64 {
    let spec = spec_of(caps);
    let caps = CapsRef::new(caps, &spec);
    let (view, size) = whole_view(k);
    match entry {
        Entry::Rig => reference::render_rig_caps_of(
            &ready(tripod_pair()),
            &x5().rig,
            UNIT,
            &view,
            size,
            &RigOptions::default(),
            Some(&caps),
        ),
        Entry::Equirect => reference::render_caps(
            tripod_frame(),
            &view,
            size,
            &reference::Options {
                level0: false,
                placement: Placement::FULL,
            },
            Some(&caps),
        ),
    }
    .unwrap()
}

/// A render against the CPU reference's picture by D32's CPU rule, as
/// `dfish_views`' `cpu_rule` holds a pair's: a PSNR floor calibrated when
/// blessing (3 dB under what it measured, never below 36 dB) and no
/// channel more than 0.1 off.
fn cpu_rule(run: &mut Run<'_>, key: &str, got: &Image, cpu: &ImageF64) {
    let size = (got.width, got.height);
    let got = unit(got);
    let p = psnr_of(size, &got, &cpu.data);
    let ok = run.calibrated(&format!("{key}_psnr_db"), p, CPU_MARGIN_DB, CPU_FLOOR_DB);
    let m = max_diff(&got, &cpu.data);
    let ok = run.at_most(&format!("{key}_max_channel"), m, CPU_MAX_CHANNEL) && ok;
    if !ok {
        run.write_diffs(key, size, &got, &cpu.data);
    }
}

/// `v` held at a floor calibrated, when blessing, from `reference`, the
/// CPU reference's own figure against synth's ideal, `margin` under it
/// (to 0.01 dB), and read from the manifest otherwise: the floor comes
/// from the reference and the ideal, never from the shader's pictures.
fn calibrated_from(run: &mut Run<'_>, key: &str, v: f64, reference: f64, margin: f64) -> bool {
    let tkey = format!("{key}_min");
    run.measure(&format!("{key}_cpu_reference"), reference);
    let min = if run.blessing() {
        let new = ((reference - margin) * 100.0).floor() / 100.0;
        let old = run.blessed(&tkey).ok();
        run.floors.push(format!(
            "{} {tkey}: {} → {new}",
            run.row,
            old.map_or_else(|| "new".into(), |o| o.to_string())
        ));
        if let Some(old) = old
            && new < old - FLOOR_DROP_DB
            && !run.lower_floors
        {
            run.fail(format!(
                "blessing would lower {tkey} from {old} to {new}, by more than {FLOOR_DROP_DB} \
                 dB; to accept it, bless with {UPDATE}={LOWER}"
            ));
        }
        new
    } else {
        match run.blessed(&tkey) {
            Ok(m) => m,
            Err(e) => {
                run.measure(key, v);
                run.fail(e);
                return false;
            }
        }
    };
    run.at_least(key, v, min)
}

// The geometry the checks read.

/// The direction about `pole` at `alpha_deg` from it and azimuth
/// `phi_deg`, φ by 18.3's words: atan2(z, x) at the nadir and
/// atan2(−z, x) at the zenith.
fn at_pole(pole: usize, alpha_deg: f64, phi_deg: f64) -> DVec3 {
    let (sa, ca) = alpha_deg.to_radians().sin_cos();
    let (sp, cp) = phi_deg.to_radians().sin_cos();
    if pole == 0 {
        DVec3::new(sa * cp, -ca, sa * sp)
    } else {
        DVec3::new(sa * cp, ca, -sa * sp)
    }
}

/// `d`'s angle from `pole` and its azimuth about it, in degrees.
fn polar(pole: usize, d: DVec3) -> (f64, f64) {
    let rho = d.x.hypot(d.z);
    if pole == 0 {
        (rho.atan2(-d.y).to_degrees(), d.z.atan2(d.x).to_degrees())
    } else {
        (rho.atan2(d.y).to_degrees(), (-d.z).atan2(d.x).to_degrees())
    }
}

/// The direction at each pixel's centre of whole view `k`, row-major.
fn dirs(k: usize) -> &'static [DVec3] {
    static D: [OnceLock<Vec<DVec3>>; 4] = [const { OnceLock::new() }; 4];
    D[k].get_or_init(|| {
        let (view, size) = whole_view(k);
        (0..size.1)
            .flat_map(|y| (0..size.0).map(move |x| (x, y)))
            .map(|(x, y)| {
                reference::sphere_dir(&view, size, f64::from(x) + 0.5, f64::from(y) + 0.5)
            })
            .collect()
    })
}

/// The pixels of pole `pole`'s view within `alpha_deg` of the pole.
fn within(pole: usize, alpha_deg: f64) -> Vec<bool> {
    dirs(POLE_VIEW[pole])
        .iter()
        .map(|&d| polar(pole, d).0 < alpha_deg)
        .collect()
}

/// BT.709's luma of a pixel's display values, as `dfish_views`' `luma`.
fn luma(rgb: &[f64]) -> f64 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

/// One 8-bit step.
const LSB: f64 = 1.0 / 255.0;

// The fills' checks.

/// The fill's ideal spread: the variance of synth's tripod luma over the
/// ring at α_cap + ring about `pole`, by azimuth at 0.1°, from the scene
/// alone.
fn ring_variance(pole: usize) -> f64 {
    let l: Vec<f64> = (0..3600)
        .map(|i| {
            let d = at_pole(pole, CAP_DEG + RING_DEG, f64::from(i) / 10.0);
            luma(&color(Pattern::Tripod, d, 0))
        })
        .collect();
    variance(&l)
}

fn variance(l: &[f64]) -> f64 {
    let n = l.len() as f64;
    let mean = l.iter().sum::<f64>() / n;
    l.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n
}

/// The luma variance of `rgb`'s pixels in `mask`.
fn luma_variance(mask: &[bool], rgb: &[f64]) -> f64 {
    let l: Vec<f64> = mask
        .iter()
        .zip(rgb.chunks(3))
        .filter(|(m, _)| **m)
        .map(|(_, px)| luma(px))
        .collect();
    variance(&l)
}

/// The edge check's figure: in each 30° azimuth sector about `pole`, the
/// mean luma of `rgb` in α bins 0.5° wide from α_cap − edge − 1° to
/// α_cap + 1°, and the largest difference of two neighbouring bins in any
/// sector, in 8-bit steps.
fn edge_step_lsb(pole: usize, rgb: &[f64]) -> f64 {
    const SECTORS: usize = 12;
    let from = CAP_DEG - EDGE_DEG - 1.0;
    let bins = ((CAP_DEG + 1.0 - from) / 0.5).round() as usize;
    let mut sum = vec![[0.0f64; 2]; SECTORS * bins];
    for (&d, px) in dirs(POLE_VIEW[pole]).iter().zip(rgb.chunks(3)) {
        let (alpha, phi) = polar(pole, d);
        if alpha < from || alpha >= CAP_DEG + 1.0 {
            continue;
        }
        let b = (((alpha - from) / 0.5) as usize).min(bins - 1);
        let s = ((phi.rem_euclid(360.0) / 30.0) as usize).min(SECTORS - 1);
        let cell = &mut sum[s * bins + b];
        cell[0] += luma(px);
        cell[1] += 1.0;
    }
    let mut worst: f64 = 0.0;
    for s in 0..SECTORS {
        let mean = |b: usize| {
            let [l, n] = sum[s * bins + b];
            l / n
        };
        for b in 1..bins {
            worst = worst.max((mean(b) - mean(b - 1)).abs() / LSB);
        }
    }
    worst
}

/// How many times the fill's bound the variance must exceed with the cap
/// taken away: the disc's dark against the ground is hundreds of times
/// the bound, so the control fails by orders of magnitude.
const CAP0_TIMES: f64 = 100.0;

/// How far past the edge check's 2 LSB its control must step: the ring at
/// the pole draws the disc's dark against the ground, tens of steps.
const EDGE_CONTROL_LSB: f64 = 20.0;

/// A fill row at `pole`: (a) the luma variance inside α_cap − edge, in
/// 8-bit steps squared, at most the ideal ring's plus 1; (b) no step over
/// 2 LSB across the edge; (c) the CPU rule; on both entry points.
/// Controls, on both: cap 0 (the pole off, the disc showing) fails (a) by
/// over a hundredfold, and `ring_deg` −20 with edge 0 (the ring at the
/// pole, the disc's dark) fails (b) by over 20 LSB. The CPU reference's
/// pictures are made on a thread beside the GPU's draws.
fn fill_row(run: &mut Run<'_>, pole: usize) {
    let k = POLE_VIEW[pole];
    let caps = fill_at(pole, RING_DEG, EDGE_DEG);
    let ideal = ring_variance(pole) / (LSB * LSB);
    run.measure("ideal_ring_luma_variance_lsb2", ideal);
    let bound = ideal + 1.0;
    let inside = within(pole, CAP_DEG - EDGE_DEG);
    let variance_lsb2 = |rgb: &[f64]| luma_variance(&inside, rgb) / (LSB * LSB);
    let dark = fill_at(pole, -20.0, 0.0);
    let (drawn, cpus) = std::thread::scope(|s| {
        let cpus = s.spawn(|| Entry::BOTH.map(|entry| cpu(entry, &caps, k)));
        let mut drawn = Vec::new();
        for entry in Entry::BOTH {
            for c in [&caps, &Caps::default(), &dark] {
                drawn.push(draw(run, entry, c, k));
            }
        }
        (drawn, cpus.join().unwrap())
    });
    for ((entry, drawn), cpu) in Entry::BOTH.into_iter().zip(drawn.chunks(3)).zip(&cpus) {
        let [Some(got), Some(off), Some(dark)] = drawn else {
            return;
        };
        let e = entry.name();
        let g = unit(got);
        run.at_most(
            &format!("{e}_interior_luma_variance_lsb2"),
            variance_lsb2(&g),
            bound,
        );
        run.at_most(&format!("{e}_edge_step_lsb"), edge_step_lsb(pole, &g), 2.0);
        cpu_rule(run, &format!("{e}_cpu"), got, cpu);
        run.over(
            &format!("control_cap0_{e}_interior_luma_variance_lsb2"),
            variance_lsb2(&unit(off)),
            CAP0_TIMES * bound,
        );
        run.over(
            &format!("control_ring_minus_20_{e}_edge_step_lsb"),
            edge_step_lsb(pole, &unit(dark)),
            EDGE_CONTROL_LSB,
        );
    }
    let what = format!(
        "a {} fill on synth's tripod scene through the X5-like pair's fs_rig and the \
         equirect's fs_project_caps, against its ideal ring's spread, a smooth edge and the CPU \
         reference",
        POLE_NAME[pole]
    );
    run.end_caps_check(
        &what,
        &pair_source(),
        equirect_source(),
        &caps_about(&caps),
        views_about(&[pole]),
    );
}

fn nadir_fill(run: &mut Run<'_>) {
    fill_row(run, 0);
}

fn zenith_fill(run: &mut Run<'_>) {
    fill_row(run, 1);
}

// The patch's checks.

/// synth's capped ideal of the upright glyph at both poles turned
/// `rotation_deg`, through pole `pole`'s view, n = 8, out to 1.5° past
/// the cap (black beyond, which no check reads).
fn ideal_of(pole: usize, rotation_deg: f64) -> ImageF64 {
    let caps = patch_both(Glyph::Upright, EDGE_DEG, rotation_deg);
    let rgba = Glyph::Upright.rgba();
    let patch = Some((GLYPH_SIDE, &rgba[..]));
    let (view, size) = whole_view(POLE_VIEW[pole]);
    let near = within(pole, CAP_DEG + 1.5);
    let img = render_view_with(
        |d| capped_color(Pattern::Tripod, d, 0, &caps, [patch, patch]),
        ideal_dir_in(&view, size, &near),
        size,
        8,
    );
    ImageF64 {
        width: img.width,
        height: img.height,
        data: rgb_unit(&img),
    }
}

/// The rotations the ideal is drawn at.
const IDEAL_TURNS: [f64; 2] = [0.0, 90.0];

/// [`ideal_of`] by pole and by [`IDEAL_TURNS`], made once per binary.
fn ideal(pole: usize, turn: usize) -> &'static ImageF64 {
    static I: [[OnceLock<ImageF64>; 2]; 2] = [const { [const { OnceLock::new() }; 2] }; 2];
    I[pole][turn].get_or_init(|| ideal_of(pole, IDEAL_TURNS[turn]))
}

/// Every [`ideal`], for a thread beside the GPU's draws.
fn ideals() {
    for pole in 0..2 {
        for turn in 0..2 {
            ideal(pole, turn);
        }
    }
}

/// The PSNR of `rgb` against `want` over the pixels of `mask`.
fn masked_psnr(rgb: &[f64], want: &ImageF64, mask: &[bool]) -> f64 {
    let weights: Vec<f64> = mask.iter().map(|&m| f64::from(u8::from(m))).collect();
    let got = ImageF64 {
        width: want.width,
        height: want.height,
        data: rgb.to_vec(),
    };
    rung1::psnr(&got, &want.data, &weights)
}

/// How far a glyph cell's centre pixel may be from the ideal's in luma
/// and still match: the ink is 0.97 and what lies under the glyph at
/// most 0.55, so a cell drawn where the ideal has none, or none where it
/// has ink, is off by 0.4 or more.
const CELL_MATCH: f64 = 0.2;

/// How many of the glyph's 35 cells (5 × 7) have a centre pixel in pole
/// `pole`'s view whose luma is within [`CELL_MATCH`] of the ideal's
/// there, the glyph turned `rotation_deg`: each cell's centre taken
/// through 18.3's mapping, inverted, to the pixel whose direction is
/// nearest.
fn cells_matching(pole: usize, rotation_deg: f64, rgb: &[f64], want: &ImageF64) -> f64 {
    let layout = glyph_layout(GLYPH_SIDE);
    let dirs = dirs(POLE_VIEW[pole]);
    let mut n = 0;
    for row in 0..7 {
        for col in 0..5 {
            let [u, v] = layout.centre_uv(GLYPH_SIDE, (col, row));
            let (du, dv) = (u - 0.5, v - 0.5);
            let alpha = 2.0 * du.hypot(dv) * CAP_DEG;
            let phi = dv.atan2(du).to_degrees() + rotation_deg;
            let d = at_pole(pole, alpha, phi);
            let (i, _) = dirs
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.dot(d).total_cmp(&b.1.dot(d)))
                .unwrap();
            let px = &rgb[3 * i..3 * i + 3];
            let ideal = &want.data[3 * i..3 * i + 3];
            if (luma(px) - luma(ideal)).abs() <= CELL_MATCH {
                n += 1;
            }
        }
    }
    f64::from(n)
}

/// How far under the ideal's floor a control's PSNR must be, and the most
/// cells it may match.
const CONTROL_UNDER_DB: f64 = 3.0;
const CONTROL_CELLS_MAX: f64 = 33.0;

/// The patch row's controls: for (2), at rotation 0, the glyph turned
/// 10°, mirrored left to right and flipped top to bottom; for (3), at 90,
/// rotation −90. Each by its name, its glyph, its rotation, and whether
/// its cell count is held: a 10° turn moves at most two cells' centres
/// off their ink (34 of 35 at the zenith), so the turned control is held
/// by its PSNR alone and its cells are measured.
const PATCH_CONTROLS: [&[(&str, Glyph, f64, bool)]; 2] = [
    &[
        ("turned_10", Glyph::Upright, 10.0, false),
        ("mirrored", Glyph::Mirrored, 0.0, true),
        ("flipped", Glyph::Flipped, 0.0, true),
    ],
    &[("rotation_minus_90", Glyph::Upright, -90.0, true)],
];

/// The patch row: synth's glyph at both poles. (1) Against the CPU
/// reference by the CPU rule at both poles on both entry points, edge 0
/// and 2°, rotation 0 and 90. (2) At rotation 0 against synth's capped
/// ideal over the cap's pixels, its PSNR at a floor 1 dB under the CPU
/// reference's own against the ideal, and 35 of 35 cells matching. (3)
/// The same at rotation 90 against the ideal at 90. Controls
/// ([`PATCH_CONTROLS`]), at both poles on both entry points: each 3 dB or
/// more under the floor and, but for the 10° turn, at most 33 cells. The
/// GPU draws everything first, the CPU reference's pictures made on a
/// thread beside it.
fn nadir_patch(run: &mut Run<'_>) {
    // (edge, turn, entry, pole) for (1), and (turn, entry, pole, control)
    // for the controls, in the order they are drawn.
    let mut mapping = Vec::new();
    for edge in [0.0, EDGE_DEG] {
        for turn in 0..2 {
            for entry in Entry::BOTH {
                for pole in 0..2 {
                    mapping.push((edge, turn, entry, pole));
                }
            }
        }
    }
    let caps_of = |edge: f64, turn: usize| patch_both(Glyph::Upright, edge, IDEAL_TURNS[turn]);
    let (drawn, controls, cpus) = std::thread::scope(|s| {
        let cpus = s.spawn(|| {
            mapping
                .iter()
                .map(|&(edge, turn, entry, pole)| cpu(entry, &caps_of(edge, turn), POLE_VIEW[pole]))
                .collect::<Vec<_>>()
        });
        let drawn: Vec<Option<Image>> = mapping
            .iter()
            .map(|&(edge, turn, entry, pole)| {
                draw(run, entry, &caps_of(edge, turn), POLE_VIEW[pole])
            })
            .collect();
        let mut controls = Vec::new();
        for of_turn in PATCH_CONTROLS {
            for entry in Entry::BOTH {
                for k in POLE_VIEW {
                    for &(_, glyph, rotation, _) in of_turn {
                        let caps = patch_both(glyph, EDGE_DEG, rotation);
                        controls.push(draw(run, entry, &caps, k));
                    }
                }
            }
        }
        (drawn, controls, cpus.join().unwrap())
    });
    // (1).
    for ((&(edge, turn, entry, pole), got), reference) in mapping.iter().zip(&drawn).zip(&cpus) {
        let Some(got) = got else {
            return;
        };
        let key = format!(
            "{}_{}_edge_{edge:.0}_rotation_{:.0}_cpu",
            entry.name(),
            POLE_NAME[pole],
            IDEAL_TURNS[turn]
        );
        cpu_rule(run, &key, got, reference);
    }
    // (2) and (3), with their controls.
    let mut controls = controls.into_iter();
    for turn in 0..2 {
        for entry in Entry::BOTH {
            for (pole, pole_name) in POLE_NAME.into_iter().enumerate() {
                let i = mapping
                    .iter()
                    .position(|m| *m == (EDGE_DEG, turn, entry, pole))
                    .unwrap();
                let (Some(got), reference) = (&drawn[i], &cpus[i]) else {
                    return;
                };
                let got = unit(got);
                let want = ideal(pole, turn);
                let cap = within(pole, CAP_DEG);
                let rotation = IDEAL_TURNS[turn];
                let key = format!("{}_{pole_name}_rotation_{rotation:.0}_ideal", entry.name());
                let psnr = masked_psnr(&got, want, &cap);
                let reference_psnr = masked_psnr(&reference.data, want, &cap);
                calibrated_from(
                    run,
                    &format!("{key}_psnr_db"),
                    psnr,
                    reference_psnr,
                    IDEAL_MARGIN_DB,
                );
                let floor = run
                    .thresholds
                    .get(&format!("{key}_psnr_db_min"))
                    .and_then(Value::as_f64);
                run.measure(
                    &format!("{key}_cells_cpu_reference"),
                    cells_matching(pole, rotation, &reference.data, want),
                );
                run.at_least(
                    &format!("{key}_cells"),
                    cells_matching(pole, rotation, &got, want),
                    35.0,
                );
                for &(name, _, _, cells_held) in PATCH_CONTROLS[turn] {
                    let Some(Some(bad)) = controls.next() else {
                        return;
                    };
                    let bad = unit(&bad);
                    let control = format!("control_{name}_{key}");
                    let p = masked_psnr(&bad, want, &cap);
                    run.measure(&format!("{control}_psnr_db"), p);
                    if let Some(floor) = floor {
                        run.over(
                            &format!("{control}_under_floor_db"),
                            floor - p,
                            CONTROL_UNDER_DB,
                        );
                    }
                    let cells = cells_matching(pole, rotation, &bad, want);
                    if cells_held {
                        run.at_most(&format!("{control}_cells"), cells, CONTROL_CELLS_MAX);
                    } else {
                        run.measure(&format!("{control}_cells"), cells);
                    }
                }
            }
        }
    }
    run.end_caps_check(
        "synth's glyph as a patch at both poles of synth's tripod scene, through the X5-like \
         pair's fs_rig and the equirect's fs_project_caps, against the CPU reference and synth's \
         capped ideal, upright and turned 90°",
        &pair_source(),
        equirect_source(),
        &caps_about(&patch_both(Glyph::Upright, EDGE_DEG, 0.0)),
        views_about(&[0, 1]),
    );
}

// caps_on_radv's control.

/// Each pixel's largest channel difference between two 8-bit pictures,
/// in 8-bit steps.
fn steps_apart(a: &Image, b: &Image) -> Vec<Option<f64>> {
    unit(a)
        .chunks(3)
        .zip(unit(b).chunks(3))
        .map(|(p, q)| {
            let d = p
                .iter()
                .zip(q)
                .map(|(x, y)| ((x - y).abs() * 255.0).round())
                .fold(0.0, f64::max);
            Some(d)
        })
        .collect()
}

/// `caps_on_radv`'s control on `gpu`: the mirrored glyph at both poles on
/// both entry points against the upright, by the margin that fails D32's
/// other-driver rule on every driver it admits, as `rung2`'s
/// `fails_on_every_driver` asks: more than twice [`OTHER_PIXELS_PAST`]
/// pixels more than twice [`OTHER_PAST_LSB`] off, and one more than twice
/// [`OTHER_MAX_LSB`]. Err names the first picture that doesn't.
fn mirror_fails_on_every_driver(gpu: &Gpu) -> Result<(), String> {
    let mut renderer = StillRenderer::new(gpu);
    let upright = patch_both(Glyph::Upright, EDGE_DEG, 0.0);
    let mirrored = patch_both(Glyph::Mirrored, EDGE_DEG, 0.0);
    for entry in Entry::BOTH {
        for pole in 0..2 {
            let k = POLE_VIEW[pole];
            let draw = |r: &mut StillRenderer, caps: &Caps| {
                still(r, gpu, entry, caps, k).map_err(|e| format!("{e}"))
            };
            let a = draw(&mut renderer, &upright)?;
            let b = draw(&mut renderer, &mirrored)?;
            let off = steps_apart(&b, &a);
            let settled = || off.iter().flatten().copied();
            let twice = settled().filter(|d| *d > 2.0 * OTHER_PAST_LSB).count() as f64;
            let most = settled().fold(0.0, f64::max);
            let count = above(twice, 2.0 * OTHER_PIXELS_PAST);
            let worst = above(most, 2.0 * OTHER_MAX_LSB);
            if count.passes() != Some(true) || worst.passes() != Some(true) {
                return Err(format!(
                    "{} {}: {twice:.0} pixels more than {} LSB off and {most:.0} LSB at most",
                    entry.name(),
                    POLE_NAME[pole],
                    2.0 * OTHER_PAST_LSB
                ));
            }
        }
    }
    Ok(())
}
