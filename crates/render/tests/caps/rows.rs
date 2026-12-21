//! The caps' rows (M3 plan 18.3, D76): `nadir_fill`, `nadir_patch` and
//! `zenith_fill` on synth's tripod scene, with their controls (cap 0; the
//! patch turned 10° and the patch mirrored), as a row list of the goldens
//! binary with its own directory (`tests/goldens/caps/`, no stored PNG,
//! every picture held by `pictures_fnv64`), run on lavapipe by `caps_rows`
//! and on a GPU by `caps_on_radv` under D32's other-driver rule, and four
//! plain tests beside them. A module of the goldens binary, as
//! `dfish/rung2.rs` is.
//!

use glam::DVec3;
use spherecut_core::project::{Cap, CapMode, Caps};
use spherecut_render::reference::CapsRef;
use spherecut_synth::capped_uv;
use spherecut_testkit::control::must_fail;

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
#[ignore = "M3.20 unit (a)"]
fn set_caps_none_draws_as_a_fresh_renderer() {
    todo!()
}

#[test]
#[ignore = "M3.20 unit (a)"]
fn fs_project_caps_with_both_poles_off_draws_fs_projects_bytes() {
    todo!()
}

#[test]
#[ignore = "M3.20 unit (a)"]
fn a_media_caps_made_on_another_thread_draws_its_cap() {
    todo!()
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
const HAND_UV: [[f64; 2]; 5] = [[0.75, 0.5], [0.5, 0.75], [0.25, 0.5], [0.5, 0.25], [0.5, 0.5]];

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
