//! The fit's engine (M3 plan 8.4): `seam::predict`, the frames at rest,
//! stages G, F and J, the decisiveness rule and the gain.
//!
//! Two pairs are rendered, each once for the binary, through
//! `RenderCache::shared()`: synth's X5-like camera as a V6 calibration
//! (`x5_like_v6`) under rung 1's planted conventions, seeing `SeamLines`
//! and `Grid` infinitely far. Everything else runs on predicted bins,
//! with seeded noise whose information is a rendered pair's own bins'.
//!
//! A shift is in degrees, as a `BinShift` holds it; a residual in px at
//! 3840² is its degrees times `fit::PX_PER_DEG` (19.0 across, 30.0
//! along), and a strip pixel of Tier 1 is 1/3.81°.

use std::sync::OnceLock;
use std::time::Instant;

use glam::{DVec2, DVec3};
use spherecut_render::reference::LensPair;
use spherecut_render::seam::fit;
use spherecut_render::seam::predict::{SceneDepth, predict, shows};
use spherecut_render::seam::{BinShift, StripSpec, bin_shifts, strips_of};
use spherecut_sphere::rig::{Rig, RigLens};
use spherecut_synth::Pattern;
use spherecut_synth::lens::{Planted, TruthBinding, compose, x5_like_planted, x5_like_v6};
use spherecut_synth::rung::{FRONT_TRACK, LensFrame, SIDES, far, pair_through};
use spherecut_testkit::control::{Comparison, at_most, must_fail};

use super::common::predict::predict_bins;
use super::common::rung1::{NEAR_M, rig_as, turned, with_lens, x5};
use super::timed;

/// Tier 1's strips.
const SPEC: StripSpec = StripSpec::TIER1;

/// Tier 1's strip pixels a degree, along the seam and across it.
fn strip_px_per_deg() -> [f64; 2] {
    let (width, height) = SPEC.size();
    [
        f64::from(width) / 360.0,
        f64::from(height) / (2.0 * SPEC.half_band_deg),
    ]
}

/// A rendered pair of the X5-like camera as a V6 calibration, under rung
/// 1's planted conventions, infinitely far.
struct Rendered {
    frames: [LensFrame; 2],
    /// sphere's rig of the camera, stitched infinitely far.
    rig: Rig,
}

impl Rendered {
    fn of(pattern: Pattern) -> Rendered {
        let (cal, planted) = (x5_like_v6(), x5_like_planted());
        let truth = compose(&cal, &planted, FRONT_TRACK, SIDES);
        Rendered {
            frames: pair_through(pattern, &truth),
            rig: rig_as(&cal, &planted, &far()),
        }
    }

    fn pair(&self) -> LensPair {
        LensPair::new([&self.frames[0], &self.frames[1]]).unwrap()
    }
}

/// The camera's pair of `SeamLines`: the strips' scene.
fn lines() -> &'static Rendered {
    static PAIR: OnceLock<Rendered> = OnceLock::new();
    PAIR.get_or_init(|| Rendered::of(Pattern::SeamLines))
}

/// The worst difference between two fields over the bins both hold, in
/// Tier 1's strip pixels, or infinity where one holds a bin the other
/// doesn't: the same bins are valid, and each agrees.
fn fields_apart_px(a: &[BinShift], b: &[BinShift]) -> f64 {
    let [sx, sy] = strip_px_per_deg();
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).fold(0.0, |worst: f64, (a, b)| {
        if a.valid != b.valid {
            return f64::INFINITY;
        }
        if !a.valid {
            return worst;
        }
        assert!((a.phi_deg - b.phi_deg).abs() < 1e-12);
        let apart = ((a.across_deg - b.across_deg) * sy).hypot((a.along_deg - b.along_deg) * sx);
        worst.max(apart)
    })
}

/// `rig` with its block 1 turned `deg` about `about`, an axis of the rig.
fn lens_1_turned(rig: &Rig, about: DVec3, deg: f64) -> Rig {
    with_lens(rig, 1, turned(&rig.lenses[1], about.normalize(), deg))
}

/// `seam::predict::predict` fed from sphere (`shows` of sphere's rig of
/// the truth, at its depth) gives the field the tests' own prediction
/// gives through synth's lens model (`common::predict::predict_bins`),
/// bin for bin within 0.01 strip px at Tier 1 and with the same bins
/// valid: with lens 1 turned in the model at R = ∞, with the scene 1.5 m
/// off, and where the model's binding is the other one from the truth's.
///
/// Controls: the 1.5 m case fed at q = 0; and, on the other binding,
/// `shows` fed the model's block index in place of its track.
#[test]
fn predict_matches_the_tests_prediction() {
    let _time = timed("predict_matches_the_tests_prediction");
    const WITHIN_PX: f64 = 0.01;
    let x5 = x5();
    // sphere's rig of the truth: the same calibration under the same
    // conventions, through the boundary.
    let truth_rig = &x5.rig;
    let held = |mine: &[BinShift], theirs: &[BinShift]| -> Comparison<f64> {
        at_most(fields_apart_px(mine, theirs), WITHIN_PX)
    };
    let valid = |bins: &[BinShift]| bins.iter().filter(|b| b.valid).count();
    let largest = |bins: &[BinShift]| {
        bins.iter()
            .filter(|b| b.valid)
            .map(|b| b.across_deg.hypot(b.along_deg))
            .fold(0.0, f64::max)
    };
    let mut predicts = 0;

    // R = ∞, lens 1 turned 0.4° about an axis that is none of the rig's.
    let model = lens_1_turned(truth_rig, DVec3::new(1.0, 0.6, -0.8), 0.4);
    let theirs = predict_bins(&x5.truth, 0, &model, &SPEC);
    let began = Instant::now();
    let mine = predict(&model, &SPEC, |b, px| {
        shows(truth_rig, &SceneDepth::Far, model.lenses[b].track, px)
    });
    let one_predict_s = began.elapsed().as_secs_f64();
    predicts += 1;
    let at_far = held(&mine, &theirs);
    assert!(at_far.passes() == Some(true), "R = ∞: {at_far}");
    assert_eq!(valid(&mine), 72);
    assert!(largest(&mine) > 0.3, "{}", largest(&mine));

    // R = 1.5 m, the model stitched infinitely far.
    let theirs = predict_bins(&x5.near, 0, truth_rig, &SPEC);
    let depth = SceneDepth::Uniform(1.0 / NEAR_M);
    let mine = predict(truth_rig, &SPEC, |b, px| {
        shows(truth_rig, &depth, truth_rig.lenses[b].track, px)
    });
    predicts += 1;
    let at_near = held(&mine, &theirs);
    assert!(at_near.passes() == Some(true), "R = 1.5 m: {at_near}");
    assert_eq!(valid(&mine), 72);
    // The parallax of a 32 mm baseline at 1.5 m: about 1.2°.
    assert!(largest(&mine) > 1.0, "{}", largest(&mine));
    // Control: the same scene fed at q = 0.
    let at_q_0 = predict(truth_rig, &SPEC, |b, px| {
        shows(truth_rig, &SceneDepth::Far, truth_rig.lenses[b].track, px)
    });
    predicts += 1;
    let off = must_fail("the 1.5 m scene fed at q = 0", held(&at_q_0, &theirs));
    assert!(off > 3.0, "{off}");

    // The model bound the other way: bins past the search are invalid in
    // both, and the rest agree.
    let reversed = Planted {
        binding: TruthBinding::Reversed,
        ..x5.planted
    };
    let model = rig_as(&x5.cal, &reversed, &far());
    assert_ne!(model.lenses[0].track, truth_rig.lenses[0].track);
    let theirs = predict_bins(&x5.truth, 0, &model, &SPEC);
    let mine = predict(&model, &SPEC, |b, px| {
        shows(truth_rig, &SceneDepth::Far, model.lenses[b].track, px)
    });
    predicts += 1;
    let other = held(&mine, &theirs);
    assert!(other.passes() == Some(true), "the other binding: {other}");
    assert!((20..72).contains(&valid(&mine)), "{}", valid(&mine));
    // Control: the truth asked by the model's block index, which names
    // the other track here.
    let by_block = predict(&model, &SPEC, |b, px| {
        shows(truth_rig, &SceneDepth::Far, b, px)
    });
    predicts += 1;
    let off = must_fail(
        "shows fed the model's block for its track",
        held(&by_block, &theirs),
    );
    eprintln!(
        "predict against the tests' prediction: R = ∞ {at_far}, R = 1.5 m {at_near}, the other \
         binding {other} with {} bins valid; by block {off:.3} px off; {predicts} predicts, \
         one at Tier 1 in {:.1} ms",
        valid(&mine),
        one_predict_s * 1e3
    );
}

/// Stepping on a predicted field stands in for a fresh unwrap: the bins
/// a pair measures under a rig R0, less the field `predict` gives for a
/// candidate R0 + δ against R0 (0.2° of rotation, 0.3 % of scale and a
/// pixel of centre), are the bins a fresh `strips_of` measures under
/// R0 + δ, within 0.05 strip px on the bins with information.
///
/// Control: the bins under R0 as they are, against the fresh unwrap.
#[test]
fn stepping_on_predicted_fields_matches_a_fresh_unwrap() {
    let _time = timed("stepping_on_predicted_fields_matches_a_fresh_unwrap");
    const WITHIN_PX: f64 = 0.05;
    let scene = lines();
    let pair = scene.pair();
    let r0 = &scene.rig;
    let moved = candidate_moved(r0);
    let measure = |rig: &Rig| bin_shifts(&strips_of(&pair, rig, &SPEC).unwrap(), &SPEC);
    let began = Instant::now();
    let under_r0 = measure(r0);
    let unwrap_s = began.elapsed().as_secs_f64();
    let fresh = measure(&moved);
    let began = Instant::now();
    let field = predict(r0, &SPEC, |b, px| {
        shows(&moved, &SceneDepth::Far, r0.lenses[b].track, px)
    });
    let predict_s = began.elapsed().as_secs_f64();
    let [sx, sy] = strip_px_per_deg();
    // The worst difference over the bins both unwraps inform.
    let apart = |stepped: &dyn Fn(usize) -> [f64; 2]| {
        let mut worst = 0.0_f64;
        let mut informed = 0;
        for (k, (a, b)) in under_r0.iter().zip(&fresh).enumerate() {
            if a.informed() && b.informed() && field[k].valid {
                let [across, along] = stepped(k);
                worst = worst.max(((across - b.across_deg) * sy).hypot((along - b.along_deg) * sx));
                informed += 1;
            }
        }
        (worst, informed)
    };
    let (stepped, informed) = apart(&|k| {
        [
            under_r0[k].across_deg - field[k].across_deg,
            under_r0[k].along_deg - field[k].along_deg,
        ]
    });
    assert!(informed >= 60, "{informed} bins with information");
    let held = at_most(stepped, WITHIN_PX);
    assert!(held.passes() == Some(true), "{held}");
    // Control: the field left out.
    let (unchanged, _) = apart(&|k| [under_r0[k].across_deg, under_r0[k].along_deg]);
    let off = must_fail(
        "the bins under R0 taken for those under R0 + δ",
        at_most(unchanged, WITHIN_PX),
    );
    assert!(off > 0.5, "{off}");
    eprintln!(
        "stepping against a fresh unwrap: {stepped:.4} strip px at the worst over {informed} \
         bins ({:.3} px at 3840² across); unchanged {off:.3} px; an unwrap with its bins \
         {:.1} ms, a predict {:.1} ms",
        stepped / sy * 19.0,
        unwrap_s * 1e3,
        predict_s * 1e3
    );
}

/// `rig` as a candidate a step away: block 1 turned 0.2°, both focals
/// 0.3 % longer and block 1's centre a pixel off.
fn candidate_moved(rig: &Rig) -> Rig {
    use spherecut_sphere::fisheye::LensModel;
    let scaled = |lens: &RigLens, scale: f64, shift: DVec2| {
        let LensModel::Mei(mut mei) = lens.model else {
            panic!("a Mei lens");
        };
        mei.fx *= scale;
        mei.fy *= scale;
        mei.cx += shift.x;
        mei.cy += shift.y;
        RigLens::new(
            lens.track,
            LensModel::Mei(mei),
            lens.lens_from_rig,
            lens.centre_m,
            lens.theta_max,
            lens.side,
        )
    };
    let turned = lens_1_turned(rig, DVec3::new(0.5, -0.4, 0.75), 0.2);
    Rig {
        lenses: [
            scaled(&turned.lenses[0], 1.003, DVec2::ZERO),
            scaled(&turned.lenses[1], 1.003, DVec2::new(0.8, -0.6)),
        ],
        ..turned
    }
}

/// Seeded noise: splitmix64's stream, as uniform numbers in [0, 1) and
/// as standard normal ones (Box–Muller).
struct Noise(u64);

impl Noise {
    fn uniform(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        let (u, v) = (self.uniform().max(f64::MIN_POSITIVE), self.uniform());
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

/// `fit::turn` on lens 0's strip against itself a frame later finds the
/// frames at rest of a rig that turns between rests, at 0.02°: a turn
/// of 0.05° a frame, about an axis that is none of the rig's, is
/// measured within 0.005°, and a frame whose next differs by noise
/// alone is at rest.
///
/// A lens turned in the rig shows the picture a camera turned the other
/// way would, so one rendered frame unwrapped under lens 0 turned
/// stands for the frame after it.
///
/// Control: a turn of 0.03° a frame called at rest.
#[test]
fn lens_0s_own_strip_finds_the_frames_at_rest() {
    let _time = timed("lens_0s_own_strip_finds_the_frames_at_rest");
    const WITHIN_DEG: f64 = 0.005;
    let scene = lines();
    let pair = scene.pair();
    let rig = &scene.rig;
    let about = DVec3::new(0.6, -0.5, 0.62);
    let strip_at = |deg: f64| {
        let turned = with_lens(rig, 0, turned(&rig.lenses[0], about.normalize(), deg));
        let [lens_0, _] = strips_of(&pair, &turned, &SPEC).unwrap().lenses;
        lens_0
    };
    let prev = strip_at(0.0);
    let measured = |deg: f64| fit::turn(&prev, &strip_at(deg), &SPEC);

    let turning = measured(0.05);
    let held = at_most((turning.deg - 0.05).abs(), WITHIN_DEG);
    assert!(held.passes() == Some(true), "0.05° a frame: {held}");
    assert!(turning.se_deg < WITHIN_DEG, "{turning:?}");
    assert!(!turning.at_rest());

    // At rest: the same frame again under noise of 1 % of full scale.
    let mut noise = Noise(36);
    let mut next = prev.clone();
    for rgb in &mut next.rgb {
        for c in rgb {
            *c += 0.01 * noise.normal();
        }
    }
    let still = fit::turn(&prev, &next, &SPEC);
    assert!(still.at_rest(), "{still:?}");

    // Control: a slower turn, still past the line, called at rest.
    let slow = measured(0.03);
    let off = must_fail(
        "a turn of 0.03° a frame called at rest",
        at_most(slow.deg, fit::rest::AT_REST_DEG),
    );
    eprintln!(
        "the frames at rest: 0.05° measured {:.4}° ± {:.4}°, the same frame under noise \
         {:.4}° ± {:.4}°, 0.03° measured {off:.4}°",
        turning.deg, turning.se_deg, still.deg, still.se_deg
    );
}

/// `fit::candidates` keeps the candidates that put block 0's lens
/// within 5° of −Z, the same under either binding and front track:
/// 2304 of the 4608 at Pat's angles.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_g_filters_block_0s_lens_to_minus_z() {
    let _time = timed("stage_g_filters_block_0s_lens_to_minus_z");
    todo!()
}

/// Stage G ranks the planted class first, and its twins with it.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_g_ranks_the_planted_class_first() {
    let _time = timed("stage_g_ranks_the_planted_class_first");
    todo!()
}

/// Stage F gives back a planted relative rotation, scale and relative
/// centre, each within its σ.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_f_recovers_rotation_scale_and_centre() {
    let _time = timed("stage_f_recovers_rotation_scale_and_centre");
    todo!()
}

/// Bins at an alias past the search, and bins of another scene (valid,
/// with information, at an NCC near 0), don't move the fit: the
/// prediction's own validity, the NCC gate and the Huber loss hold them
/// out (D65).
#[test]
#[ignore = "M3.6 unit (a)"]
fn bins_at_an_alias_or_of_another_scene_dont_move_the_fit() {
    let _time = timed("bins_at_an_alias_or_of_another_scene_dont_move_the_fit");
    todo!()
}

/// With the ground modelled, a plane under the tripod leaves the terms
/// alone; with the model off (`FitOptions::ground`), b1 carries the
/// ground's bias.
#[test]
#[ignore = "M3.6 unit (a)"]
fn the_ground_model_takes_the_grounds_bias() {
    let _time = timed("the_ground_model_takes_the_grounds_bias");
    todo!()
}

/// Where q is free in each sector, both tilts are reported undetermined
/// whatever σ says, and a fitted outcome keeps the best class's tilt.
#[test]
#[ignore = "M3.6 unit (a)"]
fn sector_q_leaves_both_tilts_undetermined() {
    let _time = timed("sector_q_leaves_both_tilts_undetermined");
    todo!()
}

/// σ is the larger of the spread over the sets and stage F's standard
/// error, and never under 0.05 px at 3840².
#[test]
#[ignore = "M3.6 unit (a)"]
fn sigma_is_the_larger_and_never_under_the_floor() {
    let _time = timed("sigma_is_the_larger_and_never_under_the_floor");
    todo!()
}

/// Stage J puts twins in one class, and a rotation no candidate
/// predicts comes out as `Extrinsics::Fitted`, never a settled class.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_j_classes_twins_and_falls_back_to_fitted() {
    let _time = timed("stage_j_classes_twins_and_falls_back_to_fitted");
    todo!()
}

/// A question settles only when conditions 1, 2 and 3 all hold: each
/// one failed alone leaves it open (`fit::rejudge`).
#[test]
#[ignore = "M3.6 unit (a)"]
fn the_decisiveness_rule_needs_each_condition() {
    let _time = timed("the_decisiveness_rule_needs_each_condition");
    todo!()
}

/// Condition 1 takes the clip's parallax allowance (`fit::allowance`):
/// 0.18° in the open, what one q a sector leaves at a wall's and its
/// clutter's stated depths, and 0 with none stated (the review's F019).
#[test]
#[ignore = "M3.6 unit (a)"]
fn condition_1_takes_the_clips_parallax_allowance() {
    let _time = timed("condition_1_takes_the_clips_parallax_allowance");
    todo!()
}

/// Stage J ranks the translation's two readings, as stored and the
/// camera centre, on a truth whose stored translation tells them apart
/// (the review's F021); the negated t is the control.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_j_ranks_the_translation_readings() {
    let _time = timed("stage_j_ranks_the_translation_readings");
    todo!()
}

/// The log gain a bin reports holds at its minimum of 16 samples.
#[test]
#[ignore = "M3.6 unit (a)"]
fn the_log_gain_holds_at_its_sample_minimum() {
    let _time = timed("the_log_gain_holds_at_its_sample_minimum");
    todo!()
}
