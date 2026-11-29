//! The checks from outside the seam (M3 plan 8.6, 8.8 and 4.3's P-TRK):
//! the horizon rule, the thumbnail's registration, the image circle and
//! the lens offset.
//!
//! Every picture here is made from a function of direction, and every
//! row of numbers by hand: nothing is rendered or decoded.

use std::f64::consts::PI;

use glam::{DQuat, DVec3};
use spherecut_render::ViewParams;
use spherecut_render::reference::ImageF64;
use spherecut_render::seam::fit::offset::{
    self, OffsetRow, OffsetTurn, regress, regress_turns, sweep,
};
use spherecut_render::seam::fit::outside::{self, AGREES_DEG, LEVEL_DEG, horizon, register};
use spherecut_render::seam::fit::{FitError, Turn};
use spherecut_render::seam::{Strip, StripSpec};
use spherecut_sphere::rig::QuarterTurn;
use spherecut_testkit::control::{at_most, must_fail};

use super::timed;
use crate::common::Rng;

/// A number in [0, 1) from `rng`.
fn unit(rng: &mut Rng) -> f64 {
    (rng.next() >> 11) as f64 / (1u64 << 53) as f64
}

/// An equirect of `scene`, a function of the direction each pixel's
/// centre looks along, `width` × `width`/2 pixels.
fn equirect(width: u32, scene: impl Fn(DVec3) -> f64) -> ImageF64 {
    let size = (width, width / 2);
    let view = ViewParams::equirect(DQuat::IDENTITY);
    let mut data = Vec::with_capacity(3 * (size.0 * size.1) as usize);
    for j in 0..size.1 {
        for i in 0..size.0 {
            let luma = scene(view.dir(size, f64::from(i) + 0.5, f64::from(j) + 0.5));
            data.extend([luma; 3]);
        }
    }
    ImageF64 {
        width: size.0,
        height: size.1,
        data,
    }
}

/// A scene with the sky up: brighter above the horizon than below it,
/// with a dark block standing on the horizon to one side, a sun, and
/// ground that isn't even.
fn outdoors(d: DVec3) -> f64 {
    let (lon, lat) = (d.x.atan2(-d.z), d.y.asin());
    if lat > 0.0 {
        let block = (0.3..0.9).contains(&lon) && lat < 0.25;
        let sun = d.dot(DVec3::new(-0.5, 0.6, 0.62).normalize()) > 0.995;
        match (block, sun) {
            (true, _) => 0.2,
            (_, true) => 1.0,
            _ => 0.62 + 0.15 * lat,
        }
    } else {
        0.25 + 0.05 * (5.0 * lon).sin() * (3.0 * lat).cos()
    }
}

/// A quarter turn about −Z, as a stitch's `upright` turns its picture.
fn about_neg_z(degrees: f64) -> DQuat {
    DQuat::from_rotation_z(-degrees.to_radians())
}

/// The stitch of [`outdoors`] under each quarter turn, for a camera
/// whose picture is upright under `planted`, with the whole scene then
/// turned `extra` degrees about the lens's axis: the rule's row.
fn rule_on(planted: QuarterTurn, extra: f64) -> outside::UprightRow {
    outside::upright_of(|turn| {
        let off = about_neg_z(turn.degrees() - planted.degrees() + extra);
        Ok::<_, FitError>(equirect(256, |d| outdoors(off * d)))
    })
    .unwrap()
}

/// Whether `found` gives a level of its own: a rotation other than the
/// identity, and one of at most the rule's 5°.
fn takes_a_level(found: &outside::Horizon) -> Result<(), String> {
    let turn = found.level.angle_between(DQuat::IDENTITY).to_degrees();
    if found.level == DQuat::IDENTITY {
        Err(format!("no level is taken: {found:?}"))
    } else if turn > LEVEL_DEG + 0.5 {
        Err(format!("a level {turn}° from the rig's own: {found:?}"))
    } else {
        Ok(())
    }
}

/// Whether the rule picks `planted` of a scene turned `extra` degrees.
fn picks(planted: QuarterTurn, extra: f64) -> Result<(), String> {
    match rule_on(planted, extra).choice {
        Some(turn) if turn == planted => Ok(()),
        other => Err(format!("the rule chose {other:?}, not {planted:?}")),
    }
}

/// Of a stitch's four quarter turns, the horizon rule picks the one
/// with the horizon level and the sky up, and none where none passes or
/// two do. The horizon it finds is the planted one within half a
/// degree, with the level that undoes its tilt where the rule passes it
/// and none where it doesn't. The controls: the same pictures turned a
/// quarter, of which the rule picks another turn; and a horizon 12° off
/// level and a room's bright wall, neither of which gives a level.
#[test]
fn the_horizon_rule_picks_one_quarter_turn() {
    let _time = timed("the_horizon_rule_picks_one_quarter_turn");
    for planted in QuarterTurn::all() {
        let row = rule_on(planted, 0.0);
        assert_eq!(row.choice, Some(planted), "{row:?}");
        assert_eq!(row.registration, None);
        let turns: Vec<QuarterTurn> = row.turns.iter().map(|t| t.turn).collect();
        assert_eq!(turns, QuarterTurn::all().collect::<Vec<_>>());
        for found in &row.turns {
            let h = found.horizon;
            assert_eq!(found.turn == planted, h.upright(), "{found:?}");
            // Only the turn that passes gives a level: a horizon on its
            // side, or with the sky below, levels nothing.
            assert_eq!(
                found.turn == planted,
                takes_a_level(&h).is_ok(),
                "{found:?}"
            );
            // The turns that fail show the horizon on its side or the
            // sky below, and the rule reads each for what it is.
            let (tilt, sky_up) = match (found.turn.degrees() - planted.degrees()).rem_euclid(360.0)
            {
                0.0 => (0.0, true),
                180.0 => (0.0, false),
                _ => (90.0, h.upper_over_lower > 1.0),
            };
            assert!((h.tilt_deg - tilt).abs() <= 2.5, "{found:?}");
            assert_eq!(h.upper_over_lower > 1.0, sky_up, "{found:?}");
        }
    }
    // The control: the rule on pictures turned a quarter.
    must_fail(
        "the image turned a quarter, the planted turn chosen",
        picks(QuarterTurn::Zero, 90.0),
    );
    picks(QuarterTurn::Plus90, 0.0).unwrap();

    // A tilted horizon is found where it lies, on a picture as wide as
    // the rule's own, whichever way the tilt leans against the block and
    // the sun. One the rule passes gives the level that puts the sky's
    // pole back on +Y; one past the rule's 5° gives none, and the rig's
    // own down stands.
    let skew = DVec3::new(0.6, 0.0, -0.8);
    for (tilt_deg, axis) in [
        (3.0f64, DVec3::X),
        (4.0, DVec3::Z),
        (12.0, DVec3::X),
        (2.0, skew),
    ] {
        let tilt = DQuat::from_axis_angle(axis, tilt_deg.to_radians());
        let found = horizon(&equirect(512, |d| outdoors(tilt.inverse() * d)));
        assert!(
            (found.tilt_deg - tilt_deg).abs() <= 0.5,
            "{tilt_deg}: {found:?}"
        );
        assert_eq!(found.upright(), tilt_deg <= LEVEL_DEG, "{found:?}");
        let levelled = || {
            let up = found.level * (tilt * DVec3::Y);
            at_most(up.angle_between(DVec3::Y).to_degrees(), 0.5)
        };
        if found.upright() {
            takes_a_level(&found).unwrap();
            let off = levelled();
            assert_eq!(off.passes(), Some(true), "{tilt_deg}: {off}, {found:?}");
        } else {
            let why = must_fail(
                "a horizon 12° off level, a level taken",
                takes_a_level(&found),
            );
            assert!(why.contains("no level"), "{why}");
            let by = must_fail("a horizon 12° off level, levelled", levelled());
            assert!(by >= 11.0, "{by}");
        }
    }
    // A room has no horizon, and the great circle its luma steps across
    // is a wall's or a window's: found for what it is, on its side, and
    // no level is taken from it, where one would put the nadir 80° from
    // the tripod.
    let room = horizon(&equirect(256, |d| if d.x > 0.2 { 0.8 } else { 0.3 }));
    assert!(room.tilt_deg >= 80.0 && !room.upright(), "{room:?}");
    let why = must_fail("a room's bright wall, a level taken", takes_a_level(&room));
    assert!(why.contains("no level"), "{why}");
    let down = room.level.inverse() * DVec3::NEG_Y;
    assert_eq!(down, DVec3::NEG_Y, "{room:?}");
    // None passes with the camera 12° off level under every turn, and
    // two pass where two turns show the same upright picture.
    let tilted = outside::upright_of(|turn| {
        let off = DQuat::from_rotation_x(12f64.to_radians()) * about_neg_z(turn.degrees());
        Ok::<_, FitError>(equirect(256, |d| outdoors(off * d)))
    })
    .unwrap();
    assert_eq!(tilted.choice, None, "{tilted:?}");
    let twice = outside::upright_of(|turn| {
        let upright = matches!(turn, QuarterTurn::Zero | QuarterTurn::Plus90);
        let off = about_neg_z(if upright { 0.0 } else { 180.0 });
        Ok::<_, FitError>(equirect(256, |d| outdoors(off * d)))
    })
    .unwrap();
    assert_eq!(twice.choice, None, "{twice:?}");
    assert_eq!(
        twice.turns.iter().filter(|t| t.horizon.upright()).count(),
        2
    );
    // A picture with no horizon has no tilt and no level, and passes
    // under no turn.
    let flat = horizon(&equirect(256, |_| 0.4));
    assert!(flat.tilt_deg.is_nan() && !flat.upright(), "{flat:?}");
    assert_eq!(flat.level, DQuat::IDENTITY);
}

/// A scene with structure at every scale a registration reads, which no
/// rotation takes to itself.
fn textured(d: DVec3) -> f64 {
    0.5 + 0.16 * (3.0 * d.x + 1.0).sin() * (2.0 * d.y).cos()
        + 0.12 * (5.0 * d.z - 2.0 * d.x).sin()
        + 0.10 * (7.0 * d.y + 3.0 * d.z).cos()
        + 0.08 * (11.0 * d.x - 4.0 * d.y + 2.0 * d.z).sin()
        + 0.06 * (17.0 * d.z + 5.0 * d.y).sin() * (13.0 * d.x).cos()
}

/// Our stitch of [`textured`], and another camera's of the same scene
/// turned by `planted` and toned its own way: what ours shows along d,
/// theirs shows along `planted` · d.
fn stitches(planted: DQuat) -> (ImageF64, ImageF64) {
    let ours = equirect(320, textured);
    let theirs = equirect(320, |d| {
        0.8 * textured(planted.inverse() * d).powf(1.2) + 0.05
    });
    (ours, theirs)
}

/// `outside::register` finds a planted rotation between two equirects
/// of one scene: 0.6° to within 0.2° (8.8's "about 0.2°"), which is
/// within a degree of identity, and a quarter turn as a quarter turn.
/// The control: the scene turned 3°, which is no agreement.
#[test]
fn the_thumbnail_registers_within_a_degree() {
    let _time = timed("the_thumbnail_registers_within_a_degree");
    let axis = DVec3::new(0.4, -0.7, 0.59).normalize();
    let planted = DQuat::from_axis_angle(axis, 0.6f64.to_radians());
    let (ours, theirs) = stitches(planted);
    let found = register(&ours, &theirs);
    let off = (DVec3::from(found.rotation_deg) - axis * 0.6).length();
    assert!(off <= 0.2, "{off}° from the planted turn: {found:?}");
    assert!((found.angle_deg - 0.6).abs() <= 0.2, "{found:?}");
    assert!(found.ncc >= 0.95, "{found:?}");
    assert!(found.agrees(), "{found:?}");

    // The control: 3° is past the degree.
    let (ours, theirs) = stitches(DQuat::from_axis_angle(axis, 3f64.to_radians()));
    let turned = register(&ours, &theirs);
    assert!((turned.angle_deg - 3.0).abs() <= 0.2, "{turned:?}");
    let by = must_fail(
        "the scene turned 3°, within a degree",
        at_most(turned.angle_deg, AGREES_DEG),
    );
    assert!(by >= 2.5, "{by}");
    assert!(!turned.agrees());

    // A stitch a quarter turn off is found a quarter turn off, never
    // near identity.
    let quarter = about_neg_z(90.0) * planted;
    let (ours, theirs) = stitches(quarter);
    let found = register(&ours, &theirs);
    let (axis, angle) = quarter.to_axis_angle();
    let off = (DVec3::from(found.rotation_deg) - axis * angle.to_degrees()).length();
    assert!(
        off <= 0.3,
        "{off}° from the planted quarter turn: {found:?}"
    );
    assert!(!found.agrees(), "{found:?}");
}

/// Made seam rms rows, one a window, at k = −2 to 3: each window's own
/// level, a rise of `rise` a frame of offset from `lowest`, and noise.
fn rms_rows(windows: usize, lowest: i32, rise: f64, rng: &mut Rng) -> Vec<[f64; 6]> {
    (0..windows)
        .map(|w| {
            let level = 0.02 + 0.01 * w as f64;
            std::array::from_fn(|i| {
                let k = i as i32 - 2;
                level
                    + rise * f64::from((k - lowest).abs()) * (1.0 + 0.2 * w as f64)
                    + 0.0004 * (unit(rng) - 0.5)
            })
        })
        .collect()
}

/// A window's rows at k = −2 to 2, read `on` frames on: lens 1's frame
/// n + k + `on` beside lens 0's frame n, which is lens 1 taken `on`
/// frames early.
fn at_ks(rows: &[[f64; 6]], on: usize) -> Vec<[f64; 5]> {
    rows.iter()
        .map(|row| std::array::from_fn(|i| row[i + on]))
        .collect()
}

/// `offset::sweep` finds the whole frames a lens was planted late by:
/// on rows lowest at k = 0 it is k = 0 by 5σ, each margin the rows' own
/// rise. The controls: rows lowest at k = 1, and the same rows read a
/// frame on, as if lens 1 ran a frame early, neither of which has k = 0
/// lowest; one window; and a rise within the noise, whose margins come
/// out negative at some k.
///
/// The rule's 5σ ([`offset::SWEEP_SIGMAS`]) is pinned on sweeps made by
/// hand, every margin positive and each k's standard error a fifth of
/// its margin over `s`: k = 0 wins at s = 5.01 and doesn't at s = 4.99.
#[test]
fn the_offset_sweep_finds_the_planted_k() {
    let _time = timed("the_offset_sweep_finds_the_planted_k");
    let mut rng = Rng(0x5eed_0ff5);
    let rows = rms_rows(6, 0, 0.004, &mut rng);
    let found = sweep(&at_ks(&rows, 0));
    assert_eq!(found.windows, 6);
    assert!(found.zero_wins(), "{found:?}");
    assert_eq!((found.margin[2], found.se[2]), (0.0, 0.0));
    for (i, k) in [-2i32, -1, 0, 1, 2].into_iter().enumerate() {
        // A window's rise is 0.004 × (1 + 0.2 w) a frame: 0.006 on
        // average over the six.
        let expected = 0.006 * f64::from(k.abs());
        assert!(
            (found.margin[i] - expected).abs() <= 0.0005,
            "k = {k}: {found:?}"
        );
        assert!(
            k == 0 || found.margin[i] >= offset::SWEEP_SIGMAS * found.se[i],
            "k = {k}: {found:?}"
        );
    }
    // The controls.
    let at_one = sweep(&at_ks(&rms_rows(6, 1, 0.004, &mut rng), 0));
    must_fail("rows lowest at k = 1", at_one.zero_wins());
    assert!(at_one.margin[3] < 0.0, "{at_one:?}");
    let early = sweep(&at_ks(&rows, 1));
    must_fail("the rows read a frame on", early.zero_wins());
    assert!(early.margin[1] < 0.0, "{early:?}");
    // One window has no standard error, and nothing passes on it; a
    // rise within the noise doesn't pass either, on a margin that comes
    // out negative.
    must_fail("one window", sweep(&at_ks(&rows[..1], 0)).zero_wins());
    let faint = sweep(&at_ks(&rms_rows(6, 0, 0.00002, &mut rng), 0));
    must_fail("a rise within the noise", faint.zero_wins());
    assert!(faint.margin.iter().any(|m| *m < 0.0), "{faint:?}");
    // The rule's σ, on margins all positive: s of each one's standard
    // errors.
    let at = |s: f64| offset::Sweep {
        margin: [0.02 * s, 0.01 * s, 0.0, 0.01 * s, 0.02 * s],
        se: [0.02, 0.01, 0.0, 0.01, 0.02],
        windows: 6,
    };
    assert!(at(5.01).zero_wins(), "{:?}", at(5.01));
    must_fail("every margin 4.99 σ", at(4.99).zero_wins());

    // The windows: whole seconds in which every measured frame turns by
    // more than 0.1°, at most as many as asked, spread over the clip.
    let turn = |deg: f64| Turn { deg, se_deg: 0.01 };
    let turns: Vec<(u32, Turn)> = (0..300)
        .step_by(3)
        .map(|n| {
            let deg = match n / 30 {
                // At rest, then a second that starts at rest.
                0 | 1 => 0.01,
                2 if n < 66 => 0.05,
                // A second with a frame the strips couldn't measure.
                5 if n == 156 => f64::NAN,
                _ => 0.4,
            };
            (n, turn(deg))
        })
        .collect();
    assert_eq!(
        offset::windows(&turns, 30, 100),
        [90..120, 120..150, 180..210, 210..240, 240..270, 270..300]
    );
    assert_eq!(
        offset::windows(&turns, 30, 3),
        [90..120, 180..210, 270..300]
    );
    assert!(offset::windows(&turns[..20], 30, 6).is_empty());
}

/// A strip of `scene` as a lens turned by `pose` sees it: the strip's
/// direction at each pixel, turned, with every sample valid.
fn strip_of(spec: &StripSpec, pose: DQuat, scene: impl Fn(DVec3) -> f64) -> Strip {
    let (width, height) = spec.size();
    let mut rgb = Vec::with_capacity((width * height) as usize);
    for j in 0..height {
        for i in 0..width {
            let d = spec.dir(f64::from(i) + 0.5, f64::from(j) + 0.5);
            rgb.push([scene(pose * d); 3]);
        }
    }
    Strip {
        width,
        height,
        valid: vec![true; rgb.len()],
        rgb,
    }
}

/// Whether `found` is `planted` frames within twice its standard error,
/// which is itself under a twentieth of a frame.
fn reads(found: offset::Slope, planted: f64) -> Result<(), String> {
    if (found.frames - planted).abs() <= 2.0 * found.se_frames && found.se_frames <= 0.05 {
        Ok(())
    } else {
        Err(format!("{found:?}, not {planted} frames"))
    }
}

/// `offset::regress` reads a planted half frame from the rigid terms'
/// slope on the turn: from made rows of a steady pan, from made rows of
/// a camera that turns every way, and, signed, from strips of a scene
/// under a lens that runs half a frame late. The control: rows of slope
/// 0, which don't read as half a frame.
#[test]
fn the_offset_regression_reads_a_planted_half_frame() {
    let _time = timed("the_offset_regression_reads_a_planted_half_frame");
    let mut rng = Rng(0x000f_f5e7);
    let mut noise = |scale: f64| scale * (unit(&mut rng) - 0.5);
    // A pan about one axis at speeds from rest to 0.6° a frame: each
    // rigid term is its static part less the lateness times the turn.
    let axis = DVec3::new(0.2, 0.95, -0.24).normalize();
    let fixed = [0.11, -0.07, 0.19];
    let pan = |late: f64, noise: &mut dyn FnMut(f64) -> f64| -> Vec<OffsetRow> {
        (0..40)
            .map(|i| {
                let turn_deg = 0.6 * f64::from(i % 8) / 7.0;
                let term = |c: usize, n: f64| fixed[c] - late * turn_deg * axis.to_array()[c] + n;
                OffsetRow {
                    turn_deg,
                    a1: term(0, noise(0.02)),
                    b1: term(1, noise(0.02)),
                    c0: term(2, noise(0.02)),
                }
            })
            .collect()
    };
    reads(regress(&pan(0.5, &mut noise)), 0.5).unwrap();
    // A pan's rows carry no sign: the lens early by as much reads alike.
    reads(regress(&pan(-0.5, &mut noise)), 0.5).unwrap();
    must_fail(
        "rows of slope 0, read as half a frame",
        reads(regress(&pan(0.0, &mut noise)), 0.5),
    );

    // A camera that turns every way, back and forth: the turn's own
    // three terms, and the sign with them.
    let free = |late: f64, noise: &mut dyn FnMut(f64) -> f64| -> Vec<OffsetTurn> {
        (0..40)
            .map(|i| {
                let t = f64::from(i);
                let turn = [
                    0.5 * (0.7 * t).sin(),
                    0.4 * (1.3 * t).cos(),
                    0.3 * (2.1 * t).sin(),
                ];
                OffsetTurn {
                    turn,
                    seam: std::array::from_fn(|c| fixed[c] - late * turn[c] + noise(0.02)),
                }
            })
            .collect()
    };
    reads(regress_turns(&free(0.5, &mut noise)), 0.5).unwrap();
    reads(regress_turns(&free(-0.5, &mut noise)), -0.5).unwrap();
    must_fail(
        "turns of slope 0, read as half a frame",
        reads(regress_turns(&free(0.0, &mut noise)), 0.5),
    );
    // Rows that never turn, or too few, determine no slope.
    let still: Vec<OffsetRow> = pan(0.5, &mut noise)
        .into_iter()
        .map(|row| OffsetRow {
            turn_deg: 0.2,
            ..row
        })
        .collect();
    assert!(regress(&still).frames.is_nan());
    assert!(regress_turns(&free(0.5, &mut noise)[..1]).frames.is_nan());

    // The sign, on strips: a camera turning by `step` a frame, lens 0's
    // strip of frame n and n + 1, and frame n of a lens 1 that runs half
    // a frame late, which shows the camera half a step back.
    let spec = StripSpec {
        px_per_deg: 2.0,
        bin_deg: 15.0,
        ..StripSpec::TIER1
    };
    let scene = |d: DVec3| {
        0.5 + textured(d * 6.0) * 0.4 + 0.2 * (40.0 * d.x).sin() * (37.0 * d.y + 31.0 * d.z).sin()
    };
    let steps = [
        DVec3::new(0.0, 0.5, 0.0),
        DVec3::new(0.3, -0.4, 0.2),
        DVec3::new(-0.2, 0.1, -0.45),
        DVec3::new(0.1, 0.35, 0.3),
    ];
    let turned = |by: DVec3| DQuat::from_scaled_axis(by * (PI / 180.0));
    let rows: Vec<OffsetTurn> = steps
        .iter()
        .map(|&step| {
            let lens_0 = strip_of(&spec, DQuat::IDENTITY, scene);
            let next = strip_of(&spec, turned(step), scene);
            let lens_1_late = strip_of(&spec, turned(-0.5 * step), scene);
            OffsetTurn {
                turn: offset::rigid(&lens_0, &next, &spec).terms,
                seam: offset::rigid(&lens_0, &lens_1_late, &spec).terms,
            }
        })
        .collect();
    let found = regress_turns(&rows);
    assert!(
        (found.frames - 0.5).abs() <= 0.05,
        "{found:?} from {rows:?}"
    );
}

/// A number of mean 0 and variance 1 from four of `rng`'s: near enough
/// the normal for a frame's noise, and cheap.
fn noise(rng: &mut Rng) -> f64 {
    let sum: f64 = (0..4).map(|_| unit(rng)).sum();
    (sum - 2.0) * 3f64.sqrt()
}

/// One track's frame as a camera writes it, `side` pixels square: a
/// scene inside the lens's image circle, about `centre` with `radius`
/// (in the frame's pixels, from its top left corner), and black outside
/// it. The frame cuts the circle on all four sides, so that it shows
/// only as an arc in each corner. Its edge falls off over six pixels,
/// one sector of it, 16° of the top left arc, lies in the dark, and
/// every pixel has noise of 2 % of full scale, the black corners too,
/// where it clips at 0.
fn track_frame(side: u32, centre: [f64; 2], radius: f64, rng: &mut Rng) -> ImageF64 {
    let wave = |period: f64, turn: fn(f64) -> f64| -> Vec<f64> {
        (0..side)
            .map(|i| turn((f64::from(i) + 0.5) / period))
            .collect()
    };
    let (sin_x, cos_y) = (wave(37.0, f64::sin), wave(29.0, f64::cos));
    let (fine_x, fine_y) = (wave(7.0, f64::sin), wave(11.0, f64::cos));
    let (inner, outer) = ((radius - 3.0).powi(2), (radius + 3.0).powi(2));
    let mut data = Vec::with_capacity(3 * (side * side) as usize);
    for j in 0..side as usize {
        for i in 0..side as usize {
            let (dx, dy) = (i as f64 + 0.5 - centre[0], j as f64 + 0.5 - centre[1]);
            // A scene of uneven brightness, unlit between 200° and 216°
            // about the centre.
            let unlit = dx < 0.0 && dy < 0.0 && (0.364..0.727).contains(&(dy / dx));
            let scene = if unlit {
                0.02
            } else {
                0.45 + 0.2 * sin_x[i] * cos_y[j] + 0.1 * fine_x[i] * fine_y[j]
            };
            let d2 = dx * dx + dy * dy;
            let edge = if d2 <= inner {
                1.0
            } else if d2 >= outer {
                0.0
            } else {
                (radius + 3.0 - d2.sqrt()) / 6.0
            };
            let value = (scene * edge + 0.02 * noise(rng)).clamp(0.0, 1.0);
            data.extend([value; 3]);
        }
    }
    ImageF64 {
        width: side,
        height: side,
        data,
    }
}

/// How far `found`'s centre lies from `centre`, in pixels.
fn off_centre(found: &outside::Circle, centre: [f64; 2]) -> f64 {
    (found.centre_px[0] - centre[0]).hypot(found.centre_px[1] - centre[1])
}

/// `outside::circle` finds a planted image circle's centre from the
/// black arcs in a frame's corners (3.2's U13): on frames 768 pixels
/// square whose circle is cut by all four sides, with a soft edge, a
/// sector in the dark and noise, the centre comes back within 3 of its
/// standard errors of the planted one, on each of eight seeded frames,
/// with the radius within a pixel; and the standard error is small
/// enough to tell reading D's centre from the others', 23 px apart at
/// 3840², 4.6 px here, at 3 standard errors each side.
///
/// Controls: a frame whose circle is planted 23 px off (4.6 px here),
/// held to the first centre; a frame whose circle, 54 px off its middle
/// on each axis and 480 px in radius, covers its top left corner and
/// shows arcs in the other three, whose standard error can't tell the
/// same 4.6 px apart; and a frame
/// whose circle is wider than its diagonal, so that no corner is black,
/// in which the fit must find no circle.
#[test]
fn the_circle_fit_finds_a_planted_centre() {
    let _time = timed("the_circle_fit_finds_a_planted_centre");
    const SIDE: u32 = 768;
    // 23 px at 3840², in this frame's pixels.
    let apart = 23.0 * f64::from(SIDE) / 3840.0;
    let tells_apart = |se: f64| at_most(6.0 * se, apart);
    let mut rng = Rng(0x5eed_c1c1e);
    let mut worst = (0.0f64, 0.0f64);
    for _ in 0..8 {
        let centre = [
            384.0 + 12.0 * (unit(&mut rng) - 0.5),
            384.0 + 12.0 * (unit(&mut rng) - 0.5),
        ];
        let radius = 396.0 + 8.0 * unit(&mut rng);
        let frame = track_frame(SIDE, centre, radius, &mut rng);
        let found = outside::circle(&frame);
        let off = off_centre(&found, centre);
        assert!(
            at_most(off, 3.0 * found.se_px).passes() == Some(true),
            "{found:?} against {centre:?}, {off} px off"
        );
        assert!(tells_apart(found.se_px).passes() == Some(true), "{found:?}");
        assert!(
            (found.radius_px - radius).abs() <= 1.0,
            "{found:?} against {radius}"
        );
        assert!(found.points.iter().all(|n| *n >= 8), "{found:?}");
        worst = (worst.0.max(off), worst.1.max(found.se_px));

        // The control: the same frame with its circle 23 px off, held
        // to this centre.
        let moved = [centre[0] + apart, centre[1]];
        let other = outside::circle(&track_frame(SIDE, moved, radius, &mut rng));
        must_fail(
            "a circle planted 23 px off, held to the first centre",
            at_most(off_centre(&other, centre), 3.0 * other.se_px),
        );
        assert!(off_centre(&other, moved) <= 3.0 * other.se_px, "{other:?}");
    }
    eprintln!(
        "the circle fit, 768² with 2 % noise: at most {:.3} px off the planted centre, with a \
         standard error of at most {:.3} px, against {apart:.1} px between the readings",
        worst.0, worst.1
    );
    // Three arcs: a circle off the frame's middle that covers its top
    // left corner, fitted, and its standard error too large.
    let three = outside::circle(&track_frame(SIDE, [330.0, 330.0], 480.0, &mut rng));
    assert!(
        three.points[0] == 0 && three.points[1..].iter().all(|n| *n >= 8),
        "{three:?}"
    );
    let three_se = must_fail(
        "a circle with arcs in three corners, telling 4.6 px apart",
        tells_apart(three.se_px),
    );
    eprintln!(
        "a circle with arcs in three corners: a standard error of {:.3} px, 6 of it {three_se:.2} \
         px; points by corner {:?}",
        three.se_px, three.points
    );

    // No black corner, no circle.
    let whole = outside::circle(&track_frame(SIDE, [384.0, 384.0], 600.0, &mut rng));
    assert!(
        whole.centre_px[0].is_nan() && whole.se_px.is_nan() && whole.points == [0; 4],
        "{whole:?}"
    );
}
