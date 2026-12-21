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
use std::sync::OnceLock;

use glam::DVec3;
use spherecut_core::project::file::head_hash;
use spherecut_core::project::{Cap, CapMode, Caps, Fingerprint};
use spherecut_render::caps::{CapsSpec, MediaCaps};
use spherecut_render::project::SourceRef;
use spherecut_render::readback::{f16_to_f32, read_texture};
use spherecut_render::reference::CapsRef;
use spherecut_render::{
    DebugMode, Filter, GpuFrame, LinearTarget, Projector, SlotShape, StillOptions, StillRenderer,
    Uploader, ViewParams,
};
use spherecut_synth::{Pattern, RgbImage, capped_uv, glyph_rgba, render_equirect};
use spherecut_testkit::control::must_fail;

use crate::common::rung1::whole_view;
use crate::common::{Frame, Kind, frame, gpu};

#[test]
#[ignore = "M3.20 unit (a)"]
fn caps_rows() {
    todo!()
}

#[test]
#[ignore = "M3.20 unit (a)"]
fn caps_on_radv() {
    todo!()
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
        let plain = draw(&projector, &slot, None, &down, size, filter);
        let capped = draw(&projector, &slot, Some(&off), &down, size, filter);
        assert!(
            plain == capped,
            "{filter:?}: fs_project_caps with both poles off isn't fs_project's picture"
        );
        // Control: a nadir fill differs inside the cap.
        let filled = draw(&projector, &slot, Some(&fill), &down, size, filter);
        must_fail(
            "a nadir fill draws fs_project's picture",
            centre(&filled, size) == centre(&plain, size),
        );
    }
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
        let off = draw(&projector, &slot, None, &view, size, filter);
        let drawn = draw(&projector, &slot, Some(&there), &view, size, filter);
        let own = draw(&projector, &slot, Some(&here), &view, size, filter);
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

/// synth's tripod scene, 1024 × 512, made once per binary.
fn tripod() -> &'static RgbImage {
    static T: OnceLock<RgbImage> = OnceLock::new();
    T.get_or_init(|| render_equirect(Pattern::Tripod, 1024, 512, 0, 2))
}

/// The tripod scene as 8-bit limited-range NV12, BT.709.
fn tripod_frame() -> &'static Frame {
    static F: OnceLock<Frame> = OnceLock::new();
    F.get_or_init(|| frame(tripod(), Kind::Nv12, crate::limited709(), 0))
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
    static G: OnceLock<(PathBuf, Fingerprint)> = OnceLock::new();
    G.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("caps-glyph");
        std::fs::create_dir_all(&dir).unwrap();
        let png = spherecut_render::caps::patch_png(256, 256, &glyph_rgba(256)).unwrap();
        let path = dir.join("glyph.png");
        let part = dir.join(format!("glyph.png.{}", std::process::id()));
        std::fs::write(&part, &png).unwrap();
        std::fs::rename(&part, &path).unwrap();
        let fingerprint = Fingerprint {
            bytes: png.len() as u64,
            head: head_hash(&path).unwrap(),
        };
        (path, fingerprint)
    })
}

/// `slot` through `view` by the projector, with `caps` through
/// `fs_project_caps` or none through `fs_project`: the linear target's
/// f16 bytes.
fn draw(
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
