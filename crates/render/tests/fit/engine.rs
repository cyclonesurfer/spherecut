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

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Instant;

use glam::{DQuat, DVec2, DVec3};
use spherecut_core::video::VideoPlanes;
use spherecut_render::reference::LensPair;
use spherecut_render::seam::fit::gross::{Lumas, Plan};
use spherecut_render::seam::fit::{
    self, Answer, Candidates, Depths, FitError, FitInput, FitOptions, FitReport, Footage,
    FramePair, Horizon, Kind, Knobs, Level, Measured, Outcome, Param, ParamId, Question,
    QuestionId, Reading, Rules, Turn, Upright, UprightRow,
};
use spherecut_render::seam::predict::{SceneDepth, predict, shows, shows_at};
use spherecut_render::seam::shifts::{Method, patch};
use spherecut_render::seam::{BinShift, Strip, StripSpec, Strips, bin_shifts, strips_of};
use spherecut_sphere::fisheye::{PairOrder, Tangential, V6Reading};
use spherecut_sphere::rig::{
    Angle, Binding, CanvasMap, EulerConv, Extrinsics, Geometry, QuarterTurn, Rig, RigError,
    RigLens, Status, TranslationConv, TurnAxis,
};
use spherecut_synth::Pattern;
use spherecut_synth::lens::{
    CalibTruth, Generation as TruthGeneration, Planted, StoredDist, TruthBinding, compose,
    x5_like_planted, x5_like_v6,
};
use spherecut_synth::rung::{FRONT_TRACK, LensFrame, SIDES, far, pair_through};
use spherecut_testkit::control::{Comparison, at_least, at_most, must_fail};

use super::common::fit as seeds;
use super::common::predict::predict_bins;
use super::common::rig::{calibration, geometry, pats};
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

/// The camera's pair of `Grid`: stage G's scene, whose colours and discs
/// tell a quarter turn from none, as `SeamLines`' checker can't.
fn grid() -> &'static Rendered {
    static PAIR: OnceLock<Rendered> = OnceLock::new();
    PAIR.get_or_init(|| Rendered::of(Pattern::Grid))
}

/// The worst difference between two fields' shifts over the bins both
/// hold valid, in Tier 1's strip pixels, and how many bins those are,
/// whichever bins either holds alone.
fn shifts_apart_px(a: &[BinShift], b: &[BinShift]) -> (f64, usize) {
    let [sx, sy] = strip_px_per_deg();
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).filter(|(a, b)| a.valid && b.valid).fold(
        (0.0, 0),
        |(worst, n): (f64, usize), (a, b)| {
            assert!((a.phi_deg - b.phi_deg).abs() < 1e-12);
            let apart =
                ((a.across_deg - b.across_deg) * sy).hypot((a.along_deg - b.along_deg) * sx);
            (worst.max(apart), n + 1)
        },
    )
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
/// `shows` fed the model's block index in place of its track, which
/// leaves other bins valid and, on the bins both fields hold, shifts
/// them by more than ten times 0.01 px ([`shifts_apart_px`]).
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
    // And on the bins both hold, where the valid sets can't tell them
    // apart: the shifts alone.
    let (common_off, common) = shifts_apart_px(&by_block, &theirs);
    let common_off = must_fail(
        "shows fed the model's block for its track, on the bins both hold",
        at_most(common_off, WITHIN_PX),
    );
    assert!(
        common >= 10 && common_off >= 10.0 * WITHIN_PX,
        "{common} bins in common, {common_off} px apart"
    );
    eprintln!(
        "predict against the tests' prediction: R = ∞ {at_far}, R = 1.5 m {at_near}, the other \
         binding {other} with {} bins valid; by block {off:.3} px off, and {common_off:.3} px \
         on the {common} bins both hold; {predicts} predicts, one at Tier 1 in {:.1} ms",
        valid(&mine),
        one_predict_s * 1e3
    );
}

/// Stepping on a predicted field stands in for a fresh unwrap: the bins
/// a pair measures under a rig R0, less the field `predict` gives for a
/// candidate R0 + δ against R0 (0.2° of rotation, 0.3 % of scale and a
/// pixel of centre), are the bins a fresh `strips_of` measures under
/// R0 + δ, within 0.05 strip px on the bins with information. A tenth
/// of that step, which moves no bin further than the fit lets a step
/// move before it unwraps again (`fine::REUNWRAP_DEG`), is within 0.01
/// strip px: 0.05 px at 3840², σ's floor.
///
/// Control: the bins under R0 as they are, against the fresh unwrap.
#[test]
fn stepping_on_predicted_fields_matches_a_fresh_unwrap() {
    let _time = timed("stepping_on_predicted_fields_matches_a_fresh_unwrap");
    const WITHIN_PX: f64 = 0.05;
    const SAFE_WITHIN_PX: f64 = 0.01;
    let scene = lines();
    let pair = scene.pair();
    let r0 = &scene.rig;
    let measure = |rig: &Rig| bin_shifts(&strips_of(&pair, rig, &SPEC).unwrap(), &SPEC);
    let began = Instant::now();
    let under_r0 = measure(r0);
    let unwrap_s = began.elapsed().as_secs_f64();
    let [sx, sy] = strip_px_per_deg();
    // The worst difference from a fresh unwrap under the rig a share of
    // the step away, over the bins both unwraps inform: of the bins
    // under R0 less the predicted field, and of those bins as they are.
    // With them, the largest shift the field holds, in degrees.
    let stepped = |share: f64| {
        let moved = candidate_moved(r0, share);
        let fresh = measure(&moved);
        let field = predict(r0, &SPEC, |b, px| {
            shows(&moved, &SceneDepth::Far, r0.lenses[b].track, px)
        });
        let (mut worst, mut unchanged, mut largest, mut informed) = (0.0_f64, 0.0_f64, 0.0_f64, 0);
        for (k, (a, b)) in under_r0.iter().zip(&fresh).enumerate() {
            if a.informed() && b.informed() && field[k].valid {
                let apart = |across: f64, along: f64| {
                    ((across - b.across_deg) * sy).hypot((along - b.along_deg) * sx)
                };
                worst = worst.max(apart(
                    a.across_deg - field[k].across_deg,
                    a.along_deg - field[k].along_deg,
                ));
                unchanged = unchanged.max(apart(a.across_deg, a.along_deg));
                largest = largest.max(field[k].across_deg.abs().max(field[k].along_deg.abs()));
                informed += 1;
            }
        }
        (worst, unchanged, largest, informed)
    };
    let began = Instant::now();
    let field = predict(r0, &SPEC, |b, px| {
        shows(r0, &SceneDepth::Far, r0.lenses[b].track, px)
    });
    let predict_s = began.elapsed().as_secs_f64();
    assert!(
        field
            .iter()
            .all(|b| b.valid && b.across_deg.hypot(b.along_deg) < 1e-9)
    );

    let (whole, unchanged, largest, informed) = stepped(1.0);
    assert!(informed >= 60, "{informed} bins with information");
    let held = at_most(whole, WITHIN_PX);
    assert!(held.passes() == Some(true), "{held}");
    // Control: the field left out.
    let off = must_fail(
        "the bins under R0 taken for those under R0 + δ",
        at_most(unchanged, WITHIN_PX),
    );
    assert!(off > 0.5, "{off}");
    // A step inside the fit's own radius.
    let (safe, _, safe_largest, _) = stepped(0.1);
    assert!(safe_largest <= fit::fine::REUNWRAP_DEG, "{safe_largest}");
    assert!(
        fit::fine::REUNWRAP_DEG < 1.5 * safe_largest,
        "{safe_largest}"
    );
    let safe_held = at_most(safe, SAFE_WITHIN_PX);
    assert!(safe_held.passes() == Some(true), "{safe_held}");
    // What a predict of a field that isn't zero takes, at each tier.
    let moved = candidate_moved(r0, 0.1);
    let [tier1_s, tier2_s] = [SPEC, StripSpec::TIER2].map(|spec| {
        let began = Instant::now();
        let field = predict(r0, &spec, |b, px| {
            shows(&moved, &SceneDepth::Far, r0.lenses[b].track, px)
        });
        assert!(field.iter().all(|bin| bin.valid));
        began.elapsed().as_secs_f64()
    });
    eprintln!(
        "stepping against a fresh unwrap: {whole:.4} strip px at the worst over {informed} \
         bins ({:.3} px at 3840² across) for a field of up to {largest:.3}°, and {safe:.4} \
         ({:.3} px) for one of up to {safe_largest:.3}°; unchanged {off:.3} px; an unwrap \
         with its bins {:.1} ms, a predict of no field {:.1} ms, of a field {:.1} ms at Tier 1 \
         and {:.1} ms at Tier 2",
        whole / sy * 19.0,
        safe / sy * 19.0,
        unwrap_s * 1e3,
        predict_s * 1e3,
        tier1_s * 1e3,
        tier2_s * 1e3
    );
}

/// `rig` as a candidate `share` of a step away: block 1 turned 0.2°,
/// both focals 0.3 % longer and block 1's centre a pixel off, each times
/// `share`.
fn candidate_moved(rig: &Rig, share: f64) -> Rig {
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
    let turned = lens_1_turned(rig, DVec3::new(0.5, -0.4, 0.75), 0.2 * share);
    let scale = 1.0 + 0.003 * share;
    Rig {
        lenses: [
            scaled(&turned.lenses[0], scale, DVec2::ZERO),
            scaled(&turned.lenses[1], scale, DVec2::new(0.8, -0.6) * share),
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

/// The bins of the `SeamLines` pair under its own rig, with what the
/// fit reads of their patches: the information, the NCC and the gains
/// that planted bins take.
fn template() -> &'static [Measured] {
    static BINS: OnceLock<Vec<Measured>> = OnceLock::new();
    BINS.get_or_init(|| {
        let scene = lines();
        let strips = strips_of(&scene.pair(), &scene.rig, &SPEC).unwrap();
        fit::measured(&strips, &SPEC, &Method::PLAN)
    })
}

/// The scene a planted clip shows: the q, in m⁻¹, along a direction of
/// the truth's rig.
type SceneQ = Box<dyn Fn(DVec3) -> f64 + Sync>;

/// What a test does to frame k's planted bins.
type Spoil = Box<dyn Fn(usize, &mut [Measured]) + Sync>;

/// A clip planted as predicted bins: what a camera whose rig is `truth`
/// would measure of a scene at `q_of`, under whatever rig the fit asks
/// for, with seeded noise. A bin's information, NCC, gains and patch
/// are the rendered pair's own ([`template`]), and its noise is
/// `noise_deg` where its information is the pair's median, more where
/// it has less. `spoil` changes frame k's bins after that.
struct Clip {
    truth: Rig,
    q_of: SceneQ,
    frames: usize,
    noise_deg: f64,
    seed: u64,
    /// The shift, across and along in degrees, that a bin whose true
    /// shift lies past the search measures in its place, valid and at a
    /// high NCC: a match a period of the texture away. `None` leaves
    /// such a bin invalid.
    alias_deg: Option<[f64; 2]>,
    spoil: Spoil,
    /// What the up-and-down rule finds on the clip, for a fit that asks
    /// it; `None` for a test that gives the quarter turn.
    upright: Option<UprightRow>,
    /// What the horizon of a stitch shows, whichever rig stitched it,
    /// for a fit that takes its level from it; `None` for a test that
    /// gives the level.
    horizon: Option<Horizon>,
    /// The rigs whose stitch's horizon the fit asked for.
    levelled: Mutex<Vec<Rig>>,
    /// A gain planted on the lens of track 1 over that of track 0, the
    /// natural log of each of R, G and B, which a bin measured under a
    /// rig reads by its blocks: as it is where the rig's block 1 is
    /// track 1, and negated where it is track 0. `None` keeps the
    /// rendered pair's own gains.
    gain: Option<[f64; 3]>,
    /// Each rig's field, predicted once: the scene stands still.
    fields: Mutex<Vec<(Rig, Vec<BinShift>)>>,
    predicts: AtomicU64,
}

impl Clip {
    /// `frames` frames of a scene infinitely far, noise at σ's floor a
    /// frame's bin (0.0026°, 0.05 px at 3840² across).
    fn of(truth: Rig, frames: usize) -> Clip {
        Clip {
            truth,
            q_of: Box::new(|_| 0.0),
            frames,
            noise_deg: 0.05 / 19.0,
            seed: 14,
            alias_deg: None,
            spoil: Box::new(|_, _| {}),
            upright: None,
            horizon: None,
            levelled: Mutex::new(Vec::new()),
            gain: None,
            fields: Mutex::new(Vec::new()),
            predicts: AtomicU64::new(0),
        }
    }

    fn predicts(&self) -> u64 {
        self.predicts.load(Ordering::Relaxed)
    }

    fn field(&self, rig: &Rig) -> Vec<BinShift> {
        let mut fields = self.fields.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, field)) = fields.iter().find(|(known, _)| known == rig) {
            return field.clone();
        }
        let field = predict(rig, &SPEC, |b, px| {
            shows_at(&self.truth, rig.lenses[b].track, px, &self.q_of)
        });
        self.predicts.fetch_add(1, Ordering::Relaxed);
        fields.push((*rig, field.clone()));
        field
    }

    fn bins(&self, k: usize, rig: &Rig) -> Vec<Measured> {
        let template = template();
        let typical = {
            let mut across: Vec<f64> = template.iter().map(|m| m.bin.info[0][0]).collect();
            across.sort_by(f64::total_cmp);
            across[across.len() / 2]
        };
        let mut noise = Noise(self.seed.wrapping_mul(1_000_003).wrapping_add(k as u64));
        let by_block = if rig.lenses[1].track == 1 { 1.0 } else { -1.0 };
        let mut bins: Vec<Measured> = self
            .field(rig)
            .iter()
            .zip(template)
            .map(|(predicted, like)| {
                // Drawn for every bin, so that a bin's noise is the
                // same whatever rig it is measured under.
                let drawn = [noise.normal(), noise.normal()];
                let scale = |axis: usize| {
                    let info = like.bin.info[axis][axis].max(1e-3 * typical);
                    self.noise_deg * (typical / info).sqrt()
                };
                let shift = match self.alias_deg {
                    Some(alias) if !predicted.valid => alias,
                    _ => [predicted.across_deg, predicted.along_deg],
                };
                Measured {
                    bin: BinShift {
                        across_deg: shift[0] + drawn[0] * scale(0),
                        along_deg: shift[1] + drawn[1] * scale(1),
                        valid: shift[0].is_finite() && like.bin.valid,
                        phi_deg: predicted.phi_deg,
                        log_gain: self
                            .gain
                            .map_or(like.bin.log_gain, |gain| gain.map(|g| by_block * g)),
                        ..like.bin
                    },
                    ..*like
                }
            })
            .collect();
        (self.spoil)(k, &mut bins);
        bins
    }
}

impl Footage for Clip {
    fn frames(&self) -> usize {
        self.frames
    }

    fn index(&self, k: usize) -> u32 {
        30 * k as u32
    }

    fn rest(
        &self,
        k: usize,
        rig: &Rig,
        _: &FitOptions,
    ) -> Result<(Option<Turn>, Vec<Measured>), FitError> {
        Ok((None, self.bins(k, rig)))
    }

    /// Every candidate stitches alike: stage G reads pictures, in its
    /// own test.
    fn scores(&self, _: usize, plan: &Plan) -> Result<Vec<f64>, FitError> {
        Ok(vec![0.9; plan.rigs.len()])
    }

    fn measure(
        &self,
        k: usize,
        rigs: &[Rig],
        _: &FitOptions,
    ) -> Result<Vec<Vec<Measured>>, FitError> {
        Ok(rigs.iter().map(|rig| self.bins(k, rig)).collect())
    }

    fn upright(
        &self,
        _: usize,
        _: &dyn Fn(QuarterTurn) -> Result<Rig, RigError>,
    ) -> Result<UprightRow, FitError> {
        Ok(self
            .upright
            .clone()
            .expect("the test gives the quarter turn, or the rule's row"))
    }

    fn horizon(&self, _: usize, rig: &Rig) -> Result<Horizon, FitError> {
        let mut levelled = self.levelled.lock().unwrap_or_else(PoisonError::into_inner);
        levelled.push(*rig);
        Ok(self
            .horizon
            .expect("the test gives the level, or the horizon"))
    }
}

/// The X5-like camera as a V6 calibration under rung 1's planted
/// conventions: the pair's own.
fn camera() -> (CalibTruth, Planted) {
    (x5_like_v6(), x5_like_planted())
}

/// The camera's geometry as the pair was rendered: rung 1's planted
/// conventions.
fn own() -> Geometry {
    let (cal, planted) = camera();
    geometry(&planted, cal.generation())
}

/// What a fit of the camera reads, from a base geometry and its
/// candidates: the frames are a [`Clip`]'s.
fn input(base: Geometry, candidates: Vec<Geometry>) -> FitInput {
    FitInput {
        calibration: calibration(&camera().0),
        base,
        tune: far(),
        front_track: FRONT_TRACK,
        sides: SIDES,
        candidates: Candidates::Given(candidates),
        frames: Vec::new(),
    }
}

/// The tests' options for a clip of `kind`: Tier 1's strips, the rig
/// level and upright as it is built.
fn options(kind: Kind) -> FitOptions {
    FitOptions {
        spec: SPEC,
        level: Level::Given(DQuat::IDENTITY),
        upright: Upright::Given(QuarterTurn::Zero),
        ..FitOptions::new(kind)
    }
}

/// The knobs of a test that asks nothing of the V6 readings.
fn quick() -> Knobs {
    Knobs {
        readings: false,
        ..Knobs::default()
    }
}

/// A report's parameter.
fn param(report: &FitReport, id: ParamId) -> Param {
    let fine = report.fine.as_ref().unwrap();
    *fine.params.iter().find(|p| p.id == id).unwrap()
}

/// How many of its σ a fitted parameter lies from `planted`.
fn sigmas_off(report: &FitReport, id: ParamId, planted: f64) -> f64 {
    let found = param(report, id);
    (found.value - planted).abs() / found.sigma
}

/// One line of what a fit cost: its own predicts and time, and the
/// clip's.
fn cost(report: &FitReport, clip: &Clip) -> String {
    let cost = &report.cost;
    format!(
        "{} predicts in {:.0} ms and {} bins' fields of the clip's in {:.0} ms, {:.0} ms in all",
        cost.predicts,
        cost.predict_s * 1e3,
        cost.unwraps,
        cost.unwrap_s * 1e3,
        cost.wall_s * 1e3
    ) + &format!(" ({} planted fields)", clip.predicts())
}

/// The camera's rig with block 1 turned by `turn_deg` about the rig's
/// axes, both focals times `scale` and block 1's centre `centre_px`
/// canvas pixels off: a truth a step from the calibration's own.
fn off_calibration(rig: &Rig, turn_deg: DVec3, scale: f64, centre_px: DVec2) -> Rig {
    use spherecut_sphere::fisheye::LensModel;
    let cal = calibration(&camera().0);
    let slot_per_canvas = f64::from(SIDES[0]) / f64::from(cal.src);
    let turned = if turn_deg == DVec3::ZERO {
        *rig
    } else {
        lens_1_turned(rig, turn_deg, turn_deg.length())
    };
    let lens = |b: usize, shift: DVec2| {
        let lens = &turned.lenses[b];
        let LensModel::Mei(mut mei) = lens.model else {
            panic!("a Mei lens");
        };
        mei.fx *= scale;
        mei.fy *= scale;
        mei.cx += shift.x * slot_per_canvas;
        mei.cy += shift.y * slot_per_canvas;
        RigLens::new(
            lens.track,
            LensModel::Mei(mei),
            lens.lens_from_rig,
            lens.centre_m,
            lens.theta_max,
            lens.side,
        )
    };
    Rig {
        lenses: [lens(0, DVec2::ZERO), lens(1, centre_px)],
        ..turned
    }
}

/// Stage G's space and its filter under Pat's angles: of the 4608
/// candidates, `fit::candidates` keeps the 2304 that put block 0's lens
/// within 5° of −Z before the upright turn, under V3's angles and under
/// V6's, and the same ones whichever binding the base holds. The rig
/// agrees, under either front track: built for every seventh candidate
/// of the space, a kept one's block 0 looks within 5° of the way its
/// track faces, and a dropped one's doesn't.
///
/// Control: the space unfiltered, which doesn't hold 2304.
#[test]
fn stage_g_filters_block_0s_lens_to_minus_z() {
    let _time = timed("stage_g_filters_block_0s_lens_to_minus_z");
    let mut built = 0;
    let mut counts = Vec::new();
    for generation in [TruthGeneration::V3, TruthGeneration::V6] {
        let cal = calibration(&pats(generation));
        let base = geometry(&x5_like_planted(), generation);
        let space = fit::gross::space(&base);
        assert_eq!(space.len(), fit::gross::SPACE);
        let kept = fit::candidates(&cal, &base);
        assert_eq!(kept.len(), 2304, "{generation:?}");
        let other = Geometry {
            binding: Binding::Reversed,
            ..base.clone()
        };
        assert_ne!(other, base);
        assert_eq!(fit::candidates(&cal, &other), kept);
        // The kept ones are the space's, in its order.
        let mut next = 0;
        for (i, geo) in space.iter().enumerate() {
            let is_kept = kept.get(next) == Some(geo);
            next += usize::from(is_kept);
            if i % 7 != 0 {
                continue;
            }
            for front_track in [0, 1] {
                let rig = Rig::build(&cal, geo, &far(), front_track, SIDES).unwrap();
                let axis = rig.lenses[0].lens_from_rig.inverse() * DVec3::Z;
                let faces = if rig.lenses[0].track == usize::from(front_track) {
                    DVec3::NEG_Z
                } else {
                    DVec3::Z
                };
                let off = axis.angle_between(faces).to_degrees();
                assert_eq!(off <= 5.0, is_kept, "{geo:?} under {front_track}: {off}°");
                built += 1;
            }
        }
        assert_eq!(next, kept.len());
        counts.push(kept.len());
    }
    let unfiltered = fit::gross::space(&own()).len();
    must_fail("the space unfiltered holding 2304", unfiltered == 2304);
    let own_kept = fit::candidates(&calibration(&camera().0), &own()).len();
    eprintln!(
        "stage G's space: {unfiltered} candidates, of which {counts:?} are kept at Pat's V3 and \
         V6 angles and {own_kept} at the X5-like camera's; {built} rigs built against the \
         filter"
    );
}

/// How many candidates the stage-G test draws from the space, and how
/// many of them at least lie more than 10° from the planted rotation.
const DRAWN: usize = 20;
const DRAWN_FAR: usize = 10;

/// Stage G ranks the planted class first on a rendered pair: the camera
/// seeing `Grid`, one frame, with the candidates given. They are the
/// planted geometry, three of the space within 2° of its rotation under
/// its binding (its twins, to 480² luma), the planted geometry under
/// the other binding, and 20 more drawn from `fit::candidates` by a
/// seeded shuffle, 10 or more of them over 10° away. The best scores a
/// band NCC of 0.6 or more and is of the planted class; the planted
/// geometry itself survives, above its binding swapped; and every
/// candidate more than 10° away scores at most half the best, which is
/// 8.6's halving test, so the gross question settles. The driver is
/// `fit` itself on the pair's frames, the one test that reads pictures
/// from end to end: the frame is at rest, and stages F and J on its own
/// strips keep the planted geometry and rank its binding first, past
/// condition 2's margin from the other; one frame, which is one set,
/// settles no question the decisiveness rule judges.
///
/// Control: lens 1's picture from another scene (`SeamLines`), on which
/// no candidate reaches 0.6.
#[test]
fn stage_g_ranks_the_planted_class_first() {
    let _time = timed("stage_g_ranks_the_planted_class_first");
    let scene = grid();
    let planted = own();
    let at = relative(&scene.rig);
    let off = |geo: &Geometry| apart_deg(relative(&rig_of(geo)), at);
    let in_class = |geo: &Geometry| geo.binding == planted.binding && off(geo) <= 2.0;
    let swapped = Geometry {
        binding: Binding::Reversed,
        ..planted.clone()
    };
    assert_ne!(swapped, planted);

    // The draw: a seeded shuffle of the space's kept candidates.
    let all = fit::candidates(&calibration(&camera().0), &planted);
    assert!(all.contains(&planted));
    let mut order: Vec<usize> = (0..all.len()).collect();
    let mut noise = Noise(36);
    for i in (1..order.len()).rev() {
        order.swap(i, (noise.uniform() * (i + 1) as f64) as usize);
    }
    let (mut twins, mut far, mut rest) = (Vec::new(), Vec::new(), Vec::new());
    for geo in order.into_iter().map(|i| &all[i]) {
        if far.len() >= DRAWN_FAR && far.len() + rest.len() >= DRAWN && twins.len() >= 3 {
            break;
        }
        if *geo == planted || *geo == swapped {
            continue;
        }
        let apart = off(geo);
        if in_class(geo) && twins.len() < 3 {
            twins.push(geo.clone());
        } else if apart > 10.0 && far.len() + rest.len() < DRAWN {
            far.push(geo.clone());
        } else if !in_class(geo) && far.len() < DRAWN_FAR && rest.len() < DRAWN - DRAWN_FAR {
            rest.push(geo.clone());
        }
    }
    assert_eq!((twins.len(), far.len() + rest.len()), (3, DRAWN));
    assert!(far.len() >= DRAWN_FAR);
    let given: Vec<Geometry> = [planted.clone()]
        .into_iter()
        .chain(twins)
        .chain([swapped.clone()])
        .chain(far.iter().cloned())
        .chain(rest)
        .collect();

    // Stage G itself: what it works out before a picture, then the
    // scores on the pair's small pictures.
    let began = Instant::now();
    let plan = Plan::new(given.iter().map(rig_of).collect());
    let plan_s = began.elapsed().as_secs_f64();
    let began = Instant::now();
    let scores = plan.scores(&Lumas::of(&scene.pair()));
    let scores_s = began.elapsed().as_secs_f64();
    let best = scores.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    assert!(best >= 0.6, "{scores:?}");
    let first = scores.iter().position(|score| *score == best).unwrap();
    assert!(in_class(&given[first]), "{:?}: {scores:?}", given[first]);
    assert!(
        scores[0] >= 0.8 * best && scores[0] > scores[4],
        "{scores:?}"
    );
    let worst_far = given
        .iter()
        .zip(&scores)
        .filter(|(geo, _)| off(geo) > 10.0)
        .map(|(_, score)| *score)
        .fold(f64::NEG_INFINITY, f64::max);
    assert!(worst_far <= 0.5 * best, "{worst_far} of {best}: {scores:?}");

    // The same through the driver, whose ranking keeps the survivors,
    // the best of the rest and the best of those over 10° away.
    let boxed = |track: usize| -> Box<dyn VideoPlanes> { Box::new(scene.frames[track].clone()) };
    let input = FitInput {
        frames: vec![FramePair {
            index: 7,
            lenses: [boxed(0), boxed(1)],
            next: Some(boxed(scene.rig.lenses[0].track)),
        }],
        ..input(planted.clone(), given.clone())
    };
    let opts = FitOptions {
        ground: false,
        sets: 1,
        gross_frames: 1,
        ..options(Kind::Open)
    };
    let report = fit::fit(&input, &opts).unwrap();
    let gross = report.gross.as_ref().unwrap();
    assert_eq!(
        (gross.space, gross.dropped, gross.scored),
        (given.len(), 0, given.len())
    );
    assert_eq!(gross.frames, [7]);
    assert_eq!(gross.best_ncc, best);
    assert!(in_class(&gross.ranking[0].geometry), "{gross:?}");
    assert!(
        gross.survivors >= 1 && gross.survivors < given.len(),
        "{gross:?}"
    );
    let place = |geo: &Geometry| gross.ranking.iter().position(|r| r.geometry == *geo);
    assert!(place(&planted).is_some_and(|at| at < gross.survivors));
    assert!(place(&swapped).is_none_or(|at| at > place(&planted).unwrap()));
    let far_ranked: Vec<f64> = gross
        .ranking
        .iter()
        .filter(|r| off(&r.geometry) > 10.0)
        .map(|r| r.ncc)
        .collect();
    assert_eq!(far_ranked, [worst_far], "{gross:?}");
    assert!(asked(&report, QuestionId::Gross).settled);
    // The rest of the fit ran on the frame's own strips: at rest
    // against its next frame, which is itself, the planted geometry
    // first of the classes, its binding told from the other, and the
    // planted rotation left where it is.
    let row = &report.frames[0];
    assert!(
        row.at_rest && row.turn_deg < 1e-6 && row.set == Some(0),
        "{row:?}"
    );
    assert_eq!(report.classes[0].members[0], planted);
    let q2b = asked(&report, QuestionId::Q2b);
    assert_eq!(q2b.best, Some(Answer::Binding(planted.binding)));
    // One frame is one set, which settles nothing.
    assert_eq!(q2b.conditions, [true, true, false], "{q2b:?}");
    assert!(!q2b.settled, "{q2b:?}");
    let turned = [ParamId::RotationX, ParamId::RotationY, ParamId::RotationZ]
        .map(|id| sigmas_off(&report, id, 0.0))
        .into_iter()
        .fold(0.0, f64::max);
    assert!(turned <= 3.0, "{:?}", report.fine);

    // Control: lens 1's picture of another scene.
    let mixed = LensPair::new([&scene.frames[0], &lines().frames[1]]).unwrap();
    let other = plan.scores(&Lumas::of(&mixed));
    let other_best = other.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    must_fail(
        "a pair whose lens 1 saw another scene scoring 0.6",
        at_least(other_best, 0.6),
    );
    eprintln!(
        "stage G on {} candidates, {} of them over 10° from the planted rotation: the best \
         {best:.3} (the planted {:.3}, its binding swapped {:.3}), the best over 10° away \
         {worst_far:.3}, {} survive; lens 1 of another scene {other_best:.3} at the best; where \
         the samples fall {:.0} ms, the scores on one frame {:.0} ms; the fit of the frame, \
         whose rotation comes back {turned:.2} σ from the planted one at the worst, {} unwraps \
         in {:.0} ms and {} predicts in {:.0} ms, {:.0} ms in all",
        given.len(),
        far.len(),
        scores[0],
        scores[4],
        gross.survivors,
        plan_s * 1e3,
        scores_s * 1e3,
        report.cost.unwraps,
        report.cost.unwrap_s * 1e3,
        report.cost.predicts,
        report.cost.predict_s * 1e3,
        report.cost.wall_s * 1e3
    );
}

/// A geometry's rig on the camera's calibration, as a fit builds it.
fn rig_of(geo: &Geometry) -> Rig {
    Rig::build(&calibration(&camera().0), geo, &far(), FRONT_TRACK, SIDES).unwrap()
}

/// The rotation that takes a rig's lens 0 frame to its lens 1 frame, by
/// block.
fn relative(rig: &Rig) -> DQuat {
    rig.lenses[1].lens_from_rig * rig.lenses[0].lens_from_rig.inverse()
}

/// How far two rotations lie apart, in degrees.
fn apart_deg(a: DQuat, b: DQuat) -> f64 {
    a.angle_between(b).to_degrees()
}

/// The camera read with its roll applied first, and its twin: the same
/// with the roll offset a half turn on, which turns both lenses about
/// the rig's Z and leaves the seam as it was (6.2).
fn twins() -> [Geometry; 2] {
    let conv = EulerConv {
        order: [Angle::Roll, Angle::Yaw, Angle::Pitch],
        ..EulerConv::PLACEHOLDER
    };
    [conv.roll_offset, QuarterTurn::Plus90].map(|roll_offset| Geometry {
        extrinsics: Extrinsics::Stored(EulerConv {
            roll_offset,
            ..conv
        }),
        ..own()
    })
}

/// A candidate no convention gives: `geo` with lens 1 rolled `roll_deg`
/// about its own axis, as measured extrinsics.
fn rolled(geo: &Geometry, roll_deg: f64) -> Geometry {
    let rig = rig_of(geo);
    let [lens_0, lens_1] = &rig.lenses;
    Geometry {
        extrinsics: Extrinsics::Fitted {
            relative: DQuat::from_rotation_z(roll_deg.to_radians()) * relative(&rig),
            translation_m: lens_0.lens_from_rig * (lens_1.centre_m - lens_0.centre_m),
        },
        ..geo.clone()
    }
}

/// The scene Pat's note states for clip 8, in the rig's axes: a wall
/// 1.5 m off along +X, and the rest of the room 3 to 5 m off.
fn clip_8s_scene() -> SceneQ {
    Box::new(|d| {
        let wall = d.normalize().x.max(0.0) / 1.5;
        let swing = 0.5 + 0.5 * (9.0 * d.y.atan2(d.x)).sin();
        wall.max(1.0 / 5.0 + (1.0 / 3.0 - 1.0 / 5.0) * swing)
    })
}

/// A fit beside [`clip_8s_scene`] of a camera whose canvas map is
/// `canvas`, under the camera's own geometry with canvas map C as the
/// only candidate: what M3.6's run on clip 8 does, where the truth's
/// scale is the question (the review's F017). Five frames with noise at
/// σ's floor, the translation as stored.
pub(super) fn fitted_at_c_beside_clip_8s_wall(canvas: CanvasMap) -> FitReport {
    assert_eq!(own().canvas, CanvasMap::C);
    let truth = rig_of(&Geometry { canvas, ..own() });
    let clip = Clip {
        q_of: clip_8s_scene(),
        ..Clip::of(truth, 5)
    };
    let knobs = Knobs {
        seek: false,
        ..quick()
    };
    fit::fit_on(
        &input(own(), vec![own()]),
        &clip,
        &options(Kind::Wall),
        &knobs,
    )
    .unwrap()
}

/// A report's sectors' median q, in m⁻¹.
fn median_q(report: &FitReport) -> f64 {
    let SceneDepth::Sectors(q) = &report.fine.as_ref().unwrap().depth else {
        panic!("a q for each sector");
    };
    fit::judge::median_q(q)
}

/// A report's question.
fn asked(report: &FitReport, id: QuestionId) -> Question {
    report.question(id).unwrap().clone()
}

/// Stage F gives back a planted relative rotation, scale and relative
/// centre, each within 3 of its σ, and no σ is under its floor: a truth
/// with block 1 turned about all three axes, the focals 0.2 % longer
/// and block 1's centre off by most of a canvas pixel, on a take in the
/// open with nothing near and the ground left out of the scene and the
/// model. The same holds with a tenth of the bins a degree off in every
/// frame, as bins locked a period of their texture away are. Stepping
/// on predicted fields ends within a tenth of a σ of where a fit that
/// unwraps again at every step does (`FitTest::unwrap_every_step`).
///
/// Control: those bins under the plain square, with no Huber loss.
#[test]
fn stage_f_recovers_rotation_scale_and_centre() {
    let _time = timed("stage_f_recovers_rotation_scale_and_centre");
    const TURN_DEG: DVec3 = DVec3::new(0.08, -0.06, 0.1);
    const SCALE: f64 = 1.002;
    const CENTRE_PX: DVec2 = DVec2::new(0.9, -0.6);
    let input = input(own(), vec![own()]);
    let truth = off_calibration(&lines().rig, TURN_DEG, SCALE, CENTRE_PX);
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let planted_at = [
        (ParamId::RotationX, TURN_DEG.x),
        (ParamId::RotationY, TURN_DEG.y),
        (ParamId::RotationZ, TURN_DEG.z),
        (ParamId::Scale, SCALE),
        (ParamId::CentreX, CENTRE_PX.x),
        (ParamId::CentreY, CENTRE_PX.y),
    ];
    // The most of its σ any parameter lies from what was planted.
    let worst = |report: &FitReport| {
        planted_at
            .iter()
            .map(|(id, planted)| sigmas_off(report, *id, *planted))
            .fold(0.0, f64::max)
    };

    let clip = Clip::of(truth, 5);
    let report = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
    let held = at_most(worst(&report), 3.0);
    assert!(held.passes() == Some(true), "{held}: {:?}", report.fine);
    // σ's floor: 0.05 px at 3840², 0.0026° of tilt and 0.0017° of roll.
    for (id, floor) in [
        (ParamId::RotationX, 0.05 / 19.0),
        (ParamId::RotationY, 0.05 / 19.0),
        (ParamId::RotationZ, 0.05 / 30.0),
    ] {
        let found = param(&report, id);
        assert!(found.sigma >= 0.999 * floor, "{found:?}");
        assert!(
            found.sigma >= found.se && found.sigma >= found.spread,
            "{found:?}"
        );
    }
    let refinement = report.refinement.unwrap();
    assert!((refinement.scale - param(&report, ParamId::Scale).value).abs() < 1e-12);
    // The fit moved past a step's reach of its first strips and
    // unwrapped again: twice the frames at rest, and each frame's own.
    assert_eq!(report.cost.unwraps, 15, "{:?}", report.cost);
    // Unwrapping again at every step, the fit ends where stepping on
    // the predicted fields of two unwraps left it.
    let every_step = FitOptions {
        test: fit::FitTest {
            unwrap_every_step: true,
            ..fit::FitTest::default()
        },
        ..opts
    };
    let unwrapped = fit::fit_on(&input, &clip, &every_step, &quick()).unwrap();
    let stepped_off = planted_at
        .iter()
        .map(|(id, _)| {
            let stepped = param(&report, *id);
            (param(&unwrapped, *id).value - stepped.value).abs() / stepped.sigma
        })
        .fold(0.0, f64::max);
    assert!(stepped_off <= 0.1, "{stepped_off}: {:?}", unwrapped.fine);
    assert!(unwrapped.cost.unwraps > report.cost.unwraps);

    // A tenth of the bins a degree off across the seam, in every frame.
    let aliased = Clip {
        spoil: Box::new(|_, bins| {
            for m in bins.iter_mut().skip(3).step_by(10) {
                m.bin.across_deg += 1.0;
            }
        }),
        ..Clip::of(truth, 5)
    };
    let with_huber = fit::fit_on(&input, &aliased, &opts, &quick()).unwrap();
    let held_aliased = at_most(worst(&with_huber), 3.0);
    assert!(
        held_aliased.passes() == Some(true),
        "{held_aliased}: {:?}",
        with_huber.fine
    );
    // Control: the same bins under the plain square.
    let plain = FitOptions {
        test: fit::FitTest {
            no_huber: true,
            ..fit::FitTest::default()
        },
        ..opts
    };
    let without = fit::fit_on(&input, &aliased, &plain, &quick()).unwrap();
    let off = must_fail(
        "the aliased bins fitted with no Huber loss",
        at_most(worst(&without), 3.0),
    );
    eprintln!(
        "stage F on planted bins: the worst parameter {held} σ off, {held_aliased} with a tenth \
         of the bins aliased and {off:.1} σ with no Huber loss; unwrapping at every step ({} \
         unwraps for {}) moves it {stepped_off:.3} σ at the most; σ of the tilts {:.4}° and \
         {:.4}°, of the roll {:.4}°, of the scale {:.2e}, of the centre {:.3} px; {}",
        unwrapped.cost.unwraps,
        report.cost.unwraps,
        param(&report, ParamId::RotationX).sigma,
        param(&report, ParamId::RotationY).sigma,
        param(&report, ParamId::RotationZ).sigma,
        param(&report, ParamId::Scale).sigma,
        param(&report, ParamId::CentreX).sigma,
        cost(&report, &clip)
    );
}

/// The most of its σ a fitted relative rotation lies from `planted`,
/// about the rig's three axes.
fn rotation_off(report: &FitReport, planted: DVec3) -> f64 {
    [
        (ParamId::RotationX, planted.x),
        (ParamId::RotationY, planted.y),
        (ParamId::RotationZ, planted.z),
    ]
    .iter()
    .map(|(id, planted)| sigmas_off(report, *id, *planted))
    .fold(0.0, f64::max)
}

/// Stages F and J fit the best group from its own rig, whichever group
/// stage G put first: a group's rig has its own axes and its own block
/// 1, so the change of a field for a tilt of the leader's block 1 isn't
/// the change for a tilt of another group's.
///
/// Behind a leader of the other binding: the planted geometry and its
/// binding swapped, the truth the swapped one's rig with lens 1 turned
/// 0.1°, 0.05° and 0.02° about its axes. And behind a leader whose rig
/// axes lie a half turn about Z from the best group's: the camera read
/// roll first with the roll offset a half turn on, behind a neighbour
/// 0.3° off in roll that is given as measured extrinsics, the truth the
/// first one's rig with lens 1 turned the same way. Each time the best
/// group leads in the end, its strips unwrapped under its own rig, the
/// planted turn comes back within 3σ, the binding question names the
/// truth's, and the translation's readings, which a scene infinitely
/// far can't tell apart, stay open. The same holds with no change of
/// leader (`Knobs::releads` at 0), where the best group is fitted on
/// the leader's strips with a Jacobian of its own.
///
/// Control: the best group fitted on the leader's Jacobian
/// (`Knobs::lead_jacobian`) with the readings kept. Its steps go
/// uphill, it stays where it began, and beside it the translation's
/// other reading, fitted, passes condition 2.
#[test]
fn the_best_group_is_fitted_from_its_own_rig_whoever_leads() {
    let _time = timed("the_best_group_is_fitted_from_its_own_rig_whoever_leads");
    const TURN_DEG: DVec3 = DVec3::new(0.1, 0.05, 0.02);
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let fitted = |input: &FitInput, truth: &Rig, knobs: &Knobs| {
        let clip = Clip::of(*truth, 5);
        let report = fit::fit_on(input, &clip, &opts, knobs).unwrap();
        let line = cost(&report, &clip);
        (report, line)
    };
    let open_tz = |report: &FitReport| {
        let tz = asked(report, QuestionId::Tz);
        assert!(!tz.settled && !tz.conditions[1], "{tz:?}");
        assert!(tz.best_px <= 3.0 * tz.sigma_px, "{tz:?}");
    };

    // Behind a leader of the other binding.
    let planted = own();
    let swapped = Geometry {
        binding: Binding::Reversed,
        ..planted.clone()
    };
    assert_ne!(swapped, planted);
    let truth = off_calibration(&rig_of(&swapped), TURN_DEG, 1.0, DVec2::ZERO);
    let behind = input(planted.clone(), vec![planted.clone(), swapped.clone()]);
    let (report, _) = fitted(&behind, &truth, &quick());
    let bound = at_most(rotation_off(&report, TURN_DEG), 3.0);
    assert!(bound.passes() == Some(true), "{bound}: {:?}", report.fine);
    assert_eq!(report.classes[0].members[0], swapped);
    let q2b = asked(&report, QuestionId::Q2b);
    assert_eq!(q2b.best, Some(Answer::Binding(Binding::Reversed)));
    assert!(q2b.best_px <= 3.0 * q2b.sigma_px, "{q2b:?}");
    open_tz(&report);

    // Behind a leader whose rig's axes are turned from the best
    // group's.
    let [_, turned_twin] = twins();
    let leader = rolled(&twins()[0], 0.3);
    let frames_apart = apart_deg(
        rig_of(&turned_twin).lenses[0].lens_from_rig,
        rig_of(&leader).lenses[0].lens_from_rig,
    );
    assert!(frames_apart > 170.0, "{frames_apart}");
    let truth = off_calibration(&rig_of(&turned_twin), TURN_DEG, 1.0, DVec2::ZERO);
    let behind = input(twins()[0].clone(), vec![leader, turned_twin.clone()]);
    let (led, led_cost) = fitted(&behind, &truth, &quick());
    let turned = at_most(rotation_off(&led, TURN_DEG), 3.0);
    assert!(turned.passes() == Some(true), "{turned}: {:?}", led.fine);
    assert_eq!(led.classes[0].members[0], turned_twin);
    open_tz(&led);
    // With no change of leader, on the leader's strips.
    let stay = Knobs {
        releads: 0,
        ..quick()
    };
    let (stayed, _) = fitted(&behind, &truth, &stay);
    let unled = at_most(rotation_off(&stayed, TURN_DEG), 3.0);
    assert!(unled.passes() == Some(true), "{unled}: {:?}", stayed.fine);
    assert!(stayed.cost.unwraps < led.cost.unwraps);
    open_tz(&stayed);

    // Control: the leader's Jacobian for the best group, with the
    // readings kept: the translation's reading that such a fit tells
    // from the base's, wrongly, would start the stages again with the
    // best group leading.
    let shared = Knobs {
        lead_jacobian: true,
        switches: 0,
        ..quick()
    };
    let (wrong, _) = fitted(&behind, &truth, &shared);
    let off = must_fail(
        "the best group fitted on the leader's Jacobian",
        at_most(rotation_off(&wrong, TURN_DEG), 3.0),
    );
    let wrong_tz = asked(&wrong, QuestionId::Tz);
    assert!(wrong_tz.conditions[1], "{wrong_tz:?}");
    eprintln!(
        "a best group that doesn't lead: behind the other binding the planted turn comes back \
         {bound} σ off at the worst, and behind a leader whose axes lie {frames_apart:.1}° from \
         its own {turned} σ off ({} unwraps), {unled} σ off with no change of leader ({} \
         unwraps); on the leader's Jacobian {off:.0} σ off; {led_cost}",
        led.cost.unwraps, stayed.cost.unwraps
    );
}

/// Stage J judges the best group at the height stage F found for it,
/// not at the leader's: on a tripod over the ground with no height
/// given, the planted geometry behind a leader of the other binding,
/// with no change of leader (`Knobs::releads` at 0), and the truth the
/// planted rig with lens 1 turned 0.1°, 0.05° and 0.02° about its axes,
/// stage J names no class, since no candidate predicts that turn
/// within 0.05°, and the best group's residual is that of the fit led
/// by the best group itself, within 0.05 px.
///
/// Control: the truth at the planted prediction, which stage J names.
#[test]
fn stage_j_judges_at_the_best_groups_own_height() {
    let _time = timed("stage_j_judges_at_the_best_groups_own_height");
    const TURN_DEG: DVec3 = DVec3::new(0.1, 0.05, 0.02);
    let planted = own();
    let swapped = Geometry {
        binding: Binding::Reversed,
        ..planted.clone()
    };
    let behind = input(planted.clone(), vec![swapped, planted.clone()]);
    let opts = options(Kind::Open);
    assert!(opts.ground && opts.tripod_height_m.is_none());
    let fitted = |turn_deg: DVec3, releads: usize| {
        let truth = off_calibration(&rig_of(&planted), turn_deg, 1.0, DVec2::ZERO);
        let clip = Clip {
            q_of: Box::new(|d| d.normalize().dot(DVec3::NEG_Y).max(0.0) / 1.5),
            ..Clip::of(truth, 5)
        };
        let knobs = Knobs { releads, ..quick() };
        fit::fit_on(&behind, &clip, &opts, &knobs).unwrap()
    };
    let in_no_class = |report: &FitReport| report.judge.as_ref().unwrap().class.is_none();
    let judged_px = |report: &FitReport| asked(report, QuestionId::Q2b).best_px;

    let stayed = fitted(TURN_DEG, 0);
    assert_eq!(stayed.classes[0].members[0], planted);
    let led = fitted(TURN_DEG, 1);
    assert!(stayed.cost.unwraps < led.cost.unwraps);
    let (px, own_px) = (judged_px(&stayed), judged_px(&led));
    assert!(
        in_no_class(&stayed),
        "a class named, the best group's residual {px:.4} px against {own_px:.4} px led by \
         itself: {:?}",
        stayed.judge
    );
    let held = at_most((px - own_px).abs(), 0.05);
    assert!(held.passes() == Some(true), "{held}");

    // Control: the truth at the prediction.
    let predicted = fitted(DVec3::ZERO, 0);
    must_fail(
        "the planted prediction in no class",
        in_no_class(&predicted),
    );
    eprintln!(
        "stage J at the best group's own height: behind the other binding with no change of \
         leader the best group leaves {px:.4} px, {own_px:.4} px when it leads, at a height of \
         {:.4} m; the fit {:.0} ms",
        param(&stayed, ParamId::Height).value,
        stayed.cost.wall_s * 1e3
    );
}

/// The classes are ranked with the ground's height free in each held
/// fit where stage F frees it, as each sector's q is: on a tripod over
/// the ground with no height given, the planted geometry behind a leader
/// of the other binding, with no change of leader, and the truth at the
/// planted prediction, the planted class ranks first with the residual
/// it has when it leads, within 0.05 px.
///
/// Control: the held fits at the height of the fit each starts from
/// (`Knobs::held_height`), the leader's, as they were before.
#[test]
fn the_classes_are_ranked_at_each_groups_own_height() {
    let _time = timed("the_classes_are_ranked_at_each_groups_own_height");
    let planted = own();
    let swapped = Geometry {
        binding: Binding::Reversed,
        ..planted.clone()
    };
    let behind = input(planted.clone(), vec![swapped, planted.clone()]);
    let opts = options(Kind::Open);
    assert!(opts.ground && opts.tripod_height_m.is_none());
    let truth = rig_of(&planted);
    let fitted = |knobs: &Knobs| {
        let clip = Clip {
            q_of: Box::new(|d| d.normalize().dot(DVec3::NEG_Y).max(0.0) / 1.5),
            ..Clip::of(truth, 5)
        };
        fit::fit_on(&behind, &clip, &opts, knobs).unwrap()
    };
    let class_px = |report: &FitReport| {
        let first = &report.classes[0];
        assert_eq!(first.members[0], planted, "{:?}", report.classes);
        first.residual_px
    };
    let stayed = fitted(&Knobs {
        releads: 0,
        ..quick()
    });
    let led = fitted(&quick());
    assert!(stayed.cost.unwraps < led.cost.unwraps);
    let (px, own_px) = (class_px(&stayed), class_px(&led));
    let ranked = at_most((px - own_px).abs(), 0.05);
    assert!(
        ranked.passes() == Some(true),
        "{ranked}: the planted class {px:.4} px behind the other binding, {own_px:.4} px when \
         it leads"
    );

    // Control: the held fits at the leader's height.
    let held = fitted(&Knobs {
        releads: 0,
        held_height: true,
        ..quick()
    });
    let held_px = class_px(&held);
    must_fail(
        "the planted class held at the leader's height",
        at_most((held_px - own_px).abs(), 0.05),
    );
    eprintln!(
        "the classes at each group's own height: behind the other binding with no change of \
         leader the planted class leaves {px:.4} px, {own_px:.4} px when it leads, and {held_px:.4} \
         px at the leader's height; the fit {:.0} ms",
        stayed.cost.wall_s * 1e3
    );
}

/// Bins at an alias past the search, and bins of another scene (valid,
/// with information, at an NCC near 0), don't move the fit: the
/// prediction's own validity, the NCC gate and the Huber loss hold them
/// out (D65).
///
/// The truth's lens 1 is tilted 3.2° from the candidate's, so the bins
/// about the tilt's two ends hold shifts past the 3° search under the
/// candidate's rig, and measure 0.2° there at a high NCC, a period of
/// the texture away. And one frame of six shows another scene in lens
/// 1: 59 of its bins valid, with the pair's information, at an NCC
/// near 0 and shifts anywhere in the search. Stage F still gives the
/// planted rotation, scale and centre within 3σ, and the tilt's
/// standard error stays under σ's floor.
///
/// Control: every bin weighed by its information alone, with the gate
/// off. The Huber loss alone then still holds the values, within 3σ
/// and the tilt within the floor of where it was; what fails is the
/// standard error, which the other scene's bins carry past the floor.
#[test]
fn bins_at_an_alias_or_of_another_scene_dont_move_the_fit() {
    let _time = timed("bins_at_an_alias_or_of_another_scene_dont_move_the_fit");
    const TURN_DEG: DVec3 = DVec3::new(3.2, 0.05, -0.04);
    const CENTRE_PX: DVec2 = DVec2::new(0.5, -0.3);
    const OTHER_SCENE: usize = 5;
    // σ's floor for a tilt: 0.05 px at 3840².
    const FLOOR_DEG: f64 = 0.05 / 19.0;
    let input = input(own(), vec![own()]);
    let truth = off_calibration(&lines().rig, TURN_DEG, 1.001, CENTRE_PX);
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let clip = Clip {
        alias_deg: Some([0.2, 0.0]),
        spoil: Box::new(|k, bins| {
            if k == OTHER_SCENE {
                let mut noise = Noise(59);
                for m in bins.iter_mut().take(59) {
                    m.bin.across_deg = 6.0 * noise.uniform() - 3.0;
                    m.bin.along_deg = 6.0 * noise.uniform() - 3.0;
                    m.bin.ncc = 0.1 * noise.uniform() - 0.03;
                    m.bin.valid = true;
                }
            }
        }),
        ..Clip::of(truth, 6)
    };
    // Under the candidate's own rig the alias is there to be read.
    let first = clip.bins(0, &lines().rig);
    let aliased = first
        .iter()
        .filter(|m| m.bin.valid && (m.bin.across_deg - 0.2).abs() < 0.05)
        .count();
    assert!((8..24).contains(&aliased), "{aliased} bins at the alias");
    let worst = |report: &FitReport| {
        [
            (ParamId::RotationX, TURN_DEG.x),
            (ParamId::RotationY, TURN_DEG.y),
            (ParamId::RotationZ, TURN_DEG.z),
            (ParamId::Scale, 1.001),
            (ParamId::CentreX, CENTRE_PX.x),
            (ParamId::CentreY, CENTRE_PX.y),
        ]
        .iter()
        .map(|(id, planted)| sigmas_off(report, *id, *planted))
        .fold(0.0, f64::max)
    };
    let report = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
    let held = at_most(worst(&report), 3.0);
    assert!(held.passes() == Some(true), "{held}: {:?}", report.fine);
    // Nor do they move its σ: the tilt's standard error stays under the
    // floor.
    let tilt = |report: &FitReport| param(report, ParamId::RotationX);
    let se = at_most(tilt(&report).se, FLOOR_DEG);
    assert!(se.passes() == Some(true), "{se}");
    // No candidate predicts a lens 3.2° off: the outcome is the fit's.
    let judge = report.judge.as_ref().unwrap();
    assert_eq!(judge.class, None);

    // Control: the other scene's bins weighed as the rest.
    let flat = FitOptions {
        ncc_gate: None,
        test: fit::FitTest {
            flat_weights: true,
            ..fit::FitTest::default()
        },
        ..opts
    };
    let ungated = fit::fit_on(&input, &clip, &flat, &quick()).unwrap();
    // The Huber loss alone holds the values; what the gate holds is σ.
    let values = at_most(worst(&ungated), 3.0);
    assert!(values.passes() == Some(true), "{values}");
    let moved = (tilt(&ungated).value - tilt(&report).value).abs();
    assert!(moved < FLOOR_DEG, "{moved}");
    let off = must_fail(
        "another scene's bins weighed by their information alone, the gate off",
        at_most(tilt(&ungated).se, FLOOR_DEG),
    );
    eprintln!(
        "aliases and another scene: {aliased} bins at the alias under the candidate's rig and \
         59 of another scene in one frame of 6 leave the worst parameter {held} σ off and the \
         tilt's standard error {se}°; ungated and weighed flat the tilt moves {moved:.5}° and \
         its standard error is {off:.4}°; {}",
        cost(&report, &clip)
    );
}

/// With the ground modelled, a plane under the tripod leaves the terms
/// alone: a scene infinitely far over a ground 1.5 m below a level rig
/// leaves the tilt about X, the signature's b1, within 3σ of none, and
/// the height freed as a check comes back within 10 % of the tripod's.
/// 8.6's Q4 holds on it: the scale is C's and its correlation with the
/// tilts is small. With the tripod's height stated as 1.2 m the freed
/// height is still the ground's 1.5 m, and Q4 stays open.
///
/// Controls: the ground left out of the model (`FitOptions::ground`),
/// where the tilt carries its bias, about 0.6°; and Q4 under the
/// misstated height, which the check that it settles must fail on.
#[test]
fn the_ground_model_takes_the_grounds_bias() {
    let _time = timed("the_ground_model_takes_the_grounds_bias");
    const HEIGHT_M: f64 = 1.5;
    let input = input(own(), vec![own()]);
    let ground = SceneDepth::Ground {
        h_m: HEIGHT_M,
        down: DVec3::NEG_Y,
    };
    let clip = Clip {
        q_of: Box::new(move |d| ground.q(d)),
        ..Clip::of(lines().rig, 5)
    };
    let opts = FitOptions {
        tripod_height_m: Some(HEIGHT_M),
        ..options(Kind::Open)
    };
    let report = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
    let b1 = at_most(sigmas_off(&report, ParamId::RotationX, 0.0), 3.0);
    assert!(b1.passes() == Some(true), "{b1}: {:?}", report.fine);
    let height = param(&report, ParamId::Height);
    assert!((height.value / HEIGHT_M - 1.0).abs() <= 0.1, "{height:?}");
    let fine = report.fine.as_ref().unwrap();
    assert!(matches!(fine.depth, SceneDepth::Ground { h_m, .. } if h_m == HEIGHT_M));
    // 6 parameters with the height held, and the height as the 7th.
    assert_eq!(fine.params.len(), 7);
    assert_eq!(fine.covariance.len(), 36);
    assert!(fine.undetermined.is_empty(), "{:?}", fine.undetermined);
    for id in [QuestionId::Q4, QuestionId::Usable, QuestionId::Floor] {
        assert!(asked(&report, id).settled, "{id:?}");
    }

    // The tripod's height stated as 1.2 m: the height freed as a check
    // still comes back as the ground's own, 20 % from the stated one,
    // and Q4 stays open.
    let misstated = FitOptions {
        tripod_height_m: Some(1.2),
        ..opts
    };
    let checked = fit::fit_on(&input, &clip, &misstated, &quick()).unwrap();
    let found = param(&checked, ParamId::Height);
    assert!((found.value / HEIGHT_M - 1.0).abs() <= 0.1, "{found:?}");
    must_fail(
        "Q4 settled with the tripod's height stated as 1.2 m",
        asked(&checked, QuestionId::Q4).settled,
    );

    // Control: the same clip with the ground left out of the model.
    let unmodelled = FitOptions {
        ground: false,
        ..opts
    };
    let without = fit::fit_on(&input, &clip, &unmodelled, &quick()).unwrap();
    let off = must_fail(
        "the ground left out of the model",
        at_most(sigmas_off(&without, ParamId::RotationX, 0.0), 3.0),
    );
    let carried = param(&without, ParamId::RotationX).value;
    assert!((0.3..0.9).contains(&carried.abs()), "{carried}");
    // No height was checked there, so Q4 stays open.
    assert!(!asked(&without, QuestionId::Q4).settled);
    eprintln!(
        "the ground model: the tilt {:.4}° ± {:.4}° ({b1} σ) and the height {:.3} m ± {:.3} m \
         with the ground modelled, the tilt {carried:.3}° ({off:.0} σ) with it left out, where \
         Q4 is open; stated as 1.2 m, the height comes back {:.3} m; {}",
        param(&report, ParamId::RotationX).value,
        param(&report, ParamId::RotationX).sigma,
        height.value,
        height.sigma,
        found.value,
        cost(&report, &clip)
    );
}

/// Where q is free in each sector, both tilts are reported undetermined
/// whatever σ says, and a fitted outcome keeps the best class's tilt: a
/// scene 1.5 m off all round, a truth whose lens 1 is tilted 0.1° and
/// rolled 0.3° from the candidate's, on a clip beside a wall. The 20
/// sectors off the nadir take a q whose median is within 10 % of 1/1.5,
/// the roll comes back within 3σ, and the outcome, which no candidate
/// predicts, is the candidate's rotation with the roll alone.
///
/// Control: q held at 0, on a take in the open of the same truth far
/// off, where the tilts are determined and come back within 3σ.
#[test]
fn sector_q_leaves_both_tilts_undetermined() {
    let _time = timed("sector_q_leaves_both_tilts_undetermined");
    const TURN_DEG: DVec3 = DVec3::new(0.1, 0.0, 0.3);
    const TILTS: [[f64; 3]; 2] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let input = input(own(), vec![own()]);
    let rig = &lines().rig;
    let truth = off_calibration(rig, TURN_DEG, 1.0, DVec2::ZERO);
    let clip = Clip {
        q_of: Box::new(|_| 1.0 / NEAR_M),
        ..Clip::of(truth, 5)
    };
    let report = fit::fit_on(&input, &clip, &options(Kind::Wall), &quick()).unwrap();
    let fine = report.fine.as_ref().unwrap();
    let both = |report: &FitReport| report.fine.as_ref().unwrap().undetermined == TILTS;
    assert!(both(&report), "{:?}", fine.undetermined);
    let SceneDepth::Sectors(q) = &fine.depth else {
        panic!("a q for each sector");
    };
    assert_eq!(q.iter().filter(|q| q.is_finite()).count(), 20, "{q:?}");
    let median = median_q(&report);
    assert!((median * NEAR_M - 1.0).abs() <= 0.1, "{median}");
    // The scale is held and the centres free: a 5 × 5 solve.
    assert_eq!(fine.params.len(), 5);
    let roll = at_most(sigmas_off(&report, ParamId::RotationZ, TURN_DEG.z), 3.0);
    assert!(roll.passes() == Some(true), "{roll}");
    // The outcome is the fit's own, and keeps the candidate's tilt.
    let judge = report.judge.as_ref().unwrap();
    assert_eq!(judge.class, None);
    let Extrinsics::Fitted {
        relative: found, ..
    } = judge.extrinsics
    else {
        panic!("{:?}", judge.extrinsics);
    };
    let turned = apart_deg(found, relative(rig));
    assert!((turned - TURN_DEG.z).abs() < 0.008, "{turned}");
    assert!(apart_deg(relative(&truth), relative(rig)) > TURN_DEG.z + 0.015);
    assert_eq!(fit::judge::outcome(&report).unwrap().status, Status::Fitted);

    // Control: the same truth far off, in the open, with q held at 0.
    let far_clip = Clip::of(truth, 5);
    let open = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let held = fit::fit_on(&input, &far_clip, &open, &quick()).unwrap();
    must_fail("both tilts undetermined with q held at 0", both(&held));
    let tilt = at_most(sigmas_off(&held, ParamId::RotationX, TURN_DEG.x), 3.0);
    assert!(tilt.passes() == Some(true), "{tilt}");
    eprintln!(
        "sector q: the median q {median:.3} m⁻¹ (1/1.5 = 0.667), the tilt fitted at {:.3}° of \
         the planted {}° and reported undetermined, the roll {roll} σ off, the outcome {turned:.4}° \
         from the candidate's; with q held at 0 the tilt is {tilt} σ off; {}",
        param(&report, ParamId::RotationX).value,
        TURN_DEG.x,
        cost(&report, &clip)
    );
}

/// σ is the larger of the spread over the sets and stage F's standard
/// error, and never under 0.05 px at 3840²: bins with no noise give the
/// floor, 0.0026° for a tilt and 0.0017° for the roll; and frames whose
/// sets are rolled apart, 0.02° from one set to the next, give the
/// roll's σ as their spread, 0.032°.
///
/// Control: σ taken from the information alone, the standard error,
/// covering that spread.
#[test]
fn sigma_is_the_larger_and_never_under_the_floor() {
    let _time = timed("sigma_is_the_larger_and_never_under_the_floor");
    const STEP_DEG: f64 = 0.02;
    let input = input(own(), vec![own()]);
    let rig = lines().rig;
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let clean = Clip {
        noise_deg: 0.0,
        ..Clip::of(rig, 5)
    };
    let report = fit::fit_on(&input, &clean, &opts, &quick()).unwrap();
    for (id, floor) in [
        (ParamId::RotationX, 0.05 / 19.0),
        (ParamId::RotationY, 0.05 / 19.0),
        (ParamId::RotationZ, 0.05 / 30.0),
    ] {
        let found = param(&report, id);
        assert!((found.sigma / floor - 1.0).abs() < 2e-3, "{found:?}");
        // Nothing, or not a number where one set is all there is.
        let nothing = |x: f64| x.is_nan() || x <= 1e-6;
        assert!(nothing(found.se) && nothing(found.spread), "{found:?}");
    }
    // The rule's σ has the same floor, in px.
    assert_eq!(asked(&report, QuestionId::Q6).sigma_px, 0.05);

    // Two frames a set, each set rolled a step on from the last.
    let apart = Clip {
        spoil: Box::new(|k, bins| {
            for m in bins.iter_mut() {
                m.bin.along_deg += STEP_DEG * ((k % 5) as f64 - 2.0);
            }
        }),
        ..Clip::of(rig, 10)
    };
    let spread_out = fit::fit_on(&input, &apart, &opts, &quick()).unwrap();
    let roll = param(&spread_out, ParamId::RotationZ);
    // The sample deviation of −2, −1, 0, 1 and 2 steps.
    let planted = STEP_DEG * 2.5_f64.sqrt();
    assert!((roll.spread / planted - 1.0).abs() < 0.1, "{roll:?}");
    assert_eq!(roll.sigma, roll.spread);
    // Control: the standard error alone.
    let off = must_fail(
        "σ taken from the information alone",
        at_least(roll.se, roll.spread),
    );
    eprintln!(
        "σ: the floor {:.5}° for a tilt and {:.5}° for the roll on bins with no noise; sets \
         rolled {STEP_DEG}° apart give the roll a spread of {:.4}° (planted {planted:.4}°) and \
         a standard error of {off:.4}°; {}",
        param(&report, ParamId::RotationX).sigma,
        param(&report, ParamId::RotationZ).sigma,
        roll.spread,
        cost(&spread_out, &apart)
    );
}

/// One frame settles nothing, and can't take what the model leaves for
/// noise: no bin has a second frame to scatter about, so the noise
/// isn't measured, σ is its floor, and one set is no win repeated.
///
/// The clip is one frame of a camera whose V6 numbers are read another
/// way than the one candidate reads them, in the open and far off, with
/// the readings not tried. The class's residual, several px, fails
/// condition 1 at σ's floor, condition 3 fails on the one set, no
/// question the rule judges settles, and the parameters' standard
/// errors aren't numbers.
///
/// Controls: the same residual judged at a σ of its own size, which is
/// what one frame's mean square would give, passing condition 1; and
/// five sets' wins in place of the one, passing condition 3.
#[test]
fn one_frame_settles_nothing() {
    let _time = timed("one_frame_settles_nothing");
    let truth = Geometry {
        v6: another_reading(PairOrder::D6D5),
        ..own()
    };
    let clip = Clip::of(rig_of(&truth), 1);
    let opts = FitOptions {
        ground: false,
        sets: 1,
        gross_frames: 1,
        ..options(Kind::Open)
    };
    let report = fit::fit_on(&input(own(), vec![own()]), &clip, &opts, &quick()).unwrap();
    let q6 = asked(&report, QuestionId::Q6);
    assert_eq!((q6.wins, q6.sets), (1, 1), "{q6:?}");
    // The misfit is past what the open's allowance covers.
    let limit = 3.0 * 0.05 + 19.0 * q6.allowance_deg;
    assert!(q6.best_px > limit + 1.0, "{q6:?} against {limit}");
    assert_eq!(q6.sigma_px, 0.05, "{q6:?}");
    assert_eq!(q6.conditions, [false, true, false], "{q6:?}");
    for q in report.questions.iter().filter(|q| q.sets > 0) {
        assert!(!q.settled && !q.conditions[2], "{q:?}");
    }
    let fine = report.fine.as_ref().unwrap();
    for found in &fine.params {
        assert!(found.se.is_nan() && found.sigma > 0.0, "{found:?}");
    }
    assert!(fine.covariance.iter().all(|c| c.is_nan()));
    // The class's tolerance is the floor's, whatever the fit leaves.
    assert_eq!(report.judge.as_ref().unwrap().tolerance_deg, 0.05);

    // Controls, on the same numbers judged again.
    let rejudged = |change: &dyn Fn(&mut Question)| {
        let mut changed = report.clone();
        for q in &mut changed.questions {
            if q.id == QuestionId::Q6 {
                change(q);
            }
        }
        asked(
            &fit::rejudge(&changed, &fit::FitTest::default()),
            QuestionId::Q6,
        )
    };
    let inflated = rejudged(&|q| q.sigma_px = q.best_px);
    must_fail(
        "condition 1 failing at a σ the misfit has made its own size",
        !inflated.conditions[0],
    );
    let five = rejudged(&|q| (q.wins, q.sets) = (5, 5));
    must_fail(
        "condition 3 failing on five sets' wins",
        !five.conditions[2],
    );
    eprintln!(
        "one frame: the class leaves {:.2} px at σ = {} px on {} of {} sets, conditions {:?}; \
         {}",
        q6.best_px,
        q6.sigma_px,
        q6.wins,
        q6.sets,
        q6.conditions,
        cost(&report, &clip)
    );
}

/// A V6 reading that isn't the camera's own: d5 and d6 as a tangential
/// pair, in `pair`'s order.
fn another_reading(pair: PairOrder) -> V6Reading {
    let reading = V6Reading {
        tangential: Some(Tangential {
            pair,
            extension: false,
        }),
        prism: None,
    };
    assert_ne!(reading, own().v6);
    reading
}

/// The stages run under the V3 or V6 reading that stage J tells from
/// the base's, so that the class, the outcome and the refinement are
/// those of the reading the report ranks first: the camera's V6 numbers
/// read with d5 and d6 as a tangential pair, fitted from a base that
/// reads d0 to d4 alone, in the open and far off. Q5 ranks the planted
/// reading first and settles on it, the report's first reading row is
/// it, the class is the planted geometry's with nothing to refine
/// within 3σ, and Q6 settles.
///
/// Control: the stages kept to the base's reading (`Knobs::switches` at
/// 0), where stage J names a class. There the fit takes the reading's
/// error for a tilt and a centre, names no class, and leaves Q6 open
/// beside a Q5 that names the other reading.
#[test]
fn the_classes_are_judged_under_the_reading_stage_j_tells() {
    let _time = timed("the_classes_are_judged_under_the_reading_stage_j_tells");
    let base = own();
    let planted = Geometry {
        v6: another_reading(PairOrder::D5D6),
        ..base.clone()
    };
    let input = input(base.clone(), vec![base.clone()]);
    let clip = Clip::of(rig_of(&planted), 5);
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let named = |report: &FitReport| report.judge.as_ref().unwrap().class.is_some();
    let first_reading = |report: &FitReport| report.judge.as_ref().unwrap().readings[0].reading;
    let q5_best = |report: &FitReport| asked(report, QuestionId::Q5).best;

    let report = fit::fit_on(&input, &clip, &opts, &Knobs::default()).unwrap();
    assert_eq!(q5_best(&report), Some(Answer::Reading(planted.v6)));
    assert!(asked(&report, QuestionId::Q5).settled);
    assert_eq!(first_reading(&report), Reading::V6(planted.v6));
    assert!(named(&report), "{:?}", report.judge);
    assert_eq!(report.classes[0].members, std::slice::from_ref(&planted));
    assert_eq!(fit::judge::outcome(&report), Some(planted.clone()));
    let refined = [
        (ParamId::RotationX, 0.0),
        (ParamId::RotationY, 0.0),
        (ParamId::RotationZ, 0.0),
        (ParamId::Scale, 1.0),
        (ParamId::CentreX, 0.0),
        (ParamId::CentreY, 0.0),
    ]
    .iter()
    .map(|(id, planted)| sigmas_off(&report, *id, *planted))
    .fold(0.0, f64::max);
    let held = at_most(refined, 3.0);
    assert!(held.passes() == Some(true), "{held}: {:?}", report.fine);
    let q6 = asked(&report, QuestionId::Q6);
    assert!(q6.settled, "{q6:?}");

    // Control: the base's reading kept.
    let kept = Knobs {
        switches: 0,
        ..Knobs::default()
    };
    let stale = fit::fit_on(&input, &clip, &opts, &kept).unwrap();
    must_fail(
        "a class named under a reading stage J tells another from",
        named(&stale),
    );
    assert_eq!(first_reading(&stale), Reading::V6(base.v6));
    assert_eq!(q5_best(&stale), Some(Answer::Reading(planted.v6)));
    assert!(!asked(&stale, QuestionId::Q6).settled);
    let taken = [ParamId::RotationX, ParamId::RotationY, ParamId::CentreX]
        .map(|id| param(&stale, id).value);
    eprintln!(
        "the reading stage J tells: planted with d5 and d6 as a tangential pair under a base of \
         d0 to d4 alone, Q5 leaves {:.3} px against {:.3} px and the class {:.3} px, the \
         refinement {refined:.2} σ from none; kept to the base's reading the class leaves {:.2} px \
         and the fit takes tilts of {:.3}° and {:.3}° and {:.2} px of centre; {}",
        asked(&report, QuestionId::Q5).best_px,
        asked(&report, QuestionId::Q5).runner_up_px,
        q6.best_px,
        asked(&stale, QuestionId::Q6).best_px,
        taken[0],
        taken[1],
        taken[2],
        cost(&report, &clip)
    );
}

/// Q5 tells the V6 readings apart by their predicted fields at stage
/// J's rotation, scale and q, and not by the residuals a clip leaves
/// them: on the camera's V6 numbers, in the open and far off, the
/// field of the reading Q5 ranks first lies 0 px from its own and each
/// other reading's lies past σ's floor of it, and the verdict doesn't
/// call d5 to d12 not measurable.
///
/// Control: the same camera with d5 to d12 at 0, where the 21 readings
/// are one lens: every field lies within the floor of the best's, and
/// the verdict calls them not measurable and keeps `RadialOnly`.
#[test]
fn q5_tells_the_readings_apart_by_their_fields() {
    let _time = timed("q5_tells_the_readings_apart_by_their_fields");
    let base = own();
    let rules = Rules {
        provisional: false,
        evidence: "a planted camera".to_owned(),
        tripod_height_m: None,
        clear_to_10m: None,
        scale_settled: false,
    };
    let fitted = |truth: &CalibTruth| {
        let cal = calibration(truth);
        let rig = Rig::build(&cal, &base, &far(), FRONT_TRACK, SIDES).unwrap();
        let input = FitInput {
            calibration: cal,
            ..input(base.clone(), vec![base.clone()])
        };
        let opts = FitOptions {
            ground: false,
            ..options(Kind::Open)
        };
        let report = fit::fit_on(&input, &Clip::of(rig, 5), &opts, &Knobs::default()).unwrap();
        let rows = &report.judge.as_ref().unwrap().readings;
        let Some(Answer::Reading(best)) = asked(&report, QuestionId::Q5).best else {
            panic!("Q5 names no reading: {:?}", asked(&report, QuestionId::Q5));
        };
        let apart = |of: &dyn Fn(Reading) -> bool| -> Vec<f64> {
            rows.iter()
                .filter(|row| of(row.reading))
                .map(|row| row.apart_px)
                .collect()
        };
        let own = apart(&|reading| reading == Reading::V6(best));
        let others = apart(&|reading| matches!(reading, Reading::V6(v6) if v6 != best));
        // A NaN is no distance, and tells nothing.
        let nearest = if others.iter().any(|apart| apart.is_nan()) {
            f64::NAN
        } else {
            others.iter().copied().fold(f64::INFINITY, f64::min)
        };
        let farthest = others.iter().copied().fold(0.0, f64::max);
        let entry = fit::verdict(&report, Some(&report), &rules);
        let q5 = entry
            .fired
            .iter()
            .find(|fired| fired.question == QuestionId::Q5)
            .unwrap()
            .clone();
        (
            others.len() + own.len(),
            own,
            nearest,
            farthest,
            q5,
            entry.geometry.v6,
        )
    };
    let not_measurable = |q5: &fit::Fired| q5.text.starts_with("d5 to d12 not measurable");

    let (n, own, nearest, farthest, q5, _) = fitted(&x5_like_v6());
    assert_eq!(n, 21);
    assert_eq!(own, [0.0], "the best's own field from itself");
    let told = at_least(nearest, fit::fine::SIGMA_FLOOR_PX);
    assert!(told.passes() == Some(true), "{told}");
    assert!(!not_measurable(&q5), "{q5:?}");

    // Control: d5 to d12 at 0.
    let mut radial = x5_like_v6();
    if let StoredDist::V6 { d } = &mut radial.dist {
        for lens in d.iter_mut() {
            lens[5..].fill(0.0);
        }
    }
    let (_, _, _, alike, alike_q5, alike_v6) = fitted(&radial);
    must_fail(
        "the readings' fields past σ's floor with d5 to d12 at 0",
        at_least(alike, fit::fine::SIGMA_FLOOR_PX),
    );
    assert!(not_measurable(&alike_q5), "{alike_q5:?}");
    assert_eq!(alike_v6, V6Reading::RADIAL_ONLY);
    eprintln!(
        "Q5 by the fields: on the camera's V6 numbers the readings' fields lie {nearest:.2} to \
         {farthest:.2} px from the best's, which Q5 calls {:?}; with d5 to d12 at 0 within \
         {alike:.1e} px, {:?}",
        q5.outcome, alike_q5.outcome
    );
}

/// A fit of the camera read roll first, in the open and far off, whose
/// candidates are that reading, its twin and a neighbour 0.3° off in
/// roll, with every V6 reading tried and the up-and-down rule asked,
/// which finds the rig upright as it is built: the report three tests
/// read.
fn judged() -> &'static FitReport {
    static REPORT: OnceLock<FitReport> = OnceLock::new();
    REPORT.get_or_init(|| {
        let [planted, twin] = twins();
        let neighbour = rolled(&planted, 0.3);
        let input = input(planted.clone(), vec![planted.clone(), neighbour, twin]);
        let opts = FitOptions {
            ground: false,
            upright: Upright::Rule,
            ..options(Kind::Open)
        };
        let clip = Clip {
            upright: Some(UprightRow {
                choice: Some(QuarterTurn::Zero),
                turns: Vec::new(),
                registration: None,
            }),
            ..Clip::of(rig_of(&planted), 5)
        };
        let report = fit::fit_on(&input, &clip, &opts, &Knobs::default()).unwrap();
        eprintln!("the judged fit: {}", cost(&report, &clip));
        report
    })
}

/// Stage J puts twins in one class, and a rotation no candidate
/// predicts comes out as `Extrinsics::Fitted`, never a settled class:
/// the planted reading and its twin, whose rigs differ by a half turn
/// about Z, are one class of two members, the fit's class, and Q6
/// settles on it against the neighbour 0.3° off in roll; with lens 1
/// 0.5° from every prediction the fit names no class, its outcome is
/// the measured rotation with `Status::Fitted`, and Q6 stays open. So
/// it does with lens 1 tilted 0.12° from the planted reading, where the
/// planted class's residual passes the rule's three conditions and
/// stage J still names no class: Q6 settles on the class stage J names,
/// or on none.
///
/// Controls: a tolerance of 1° in place of 0.05°, under which the 0.5°
/// rotation is taken into a class; and the 0.12° tilt's report with
/// stage J naming the planted class, judged again (`fit::rejudge`), on
/// whose numbers Q6 then settles.
#[test]
fn stage_j_classes_twins_and_falls_back_to_fitted() {
    let _time = timed("stage_j_classes_twins_and_falls_back_to_fitted");
    let [planted, twin] = twins();
    let (rig, twin_rig) = (rig_of(&planted), rig_of(&twin));
    // Twins: one relative rotation, and a common half turn about Z.
    assert!(apart_deg(relative(&rig), relative(&twin_rig)) < 1e-5);
    let common = twin_rig.lenses[0].lens_from_rig.inverse() * rig.lenses[0].lens_from_rig;
    assert!(apart_deg(common, DQuat::from_rotation_z(std::f64::consts::PI)) < 1e-5);
    assert_ne!(rig, twin_rig);

    let report = judged();
    assert_eq!(report.classes.len(), 2, "{:?}", report.classes);
    // The up-and-down rule was read on the planted rig. The twin's is
    // that rig a half turn about Z, so the quarter turn that holds the
    // nadir below it is its own.
    let upright_twin = Geometry {
        upright: QuarterTurn::Half,
        ..twin.clone()
    };
    assert_eq!(report.classes[0].members, [planted.clone(), upright_twin]);
    let judge = report.judge.as_ref().unwrap();
    assert_eq!(judge.class, Some(0));
    assert_eq!(judge.extrinsics, planted.extrinsics);
    assert_eq!(judge.tolerance_deg, 0.05);
    assert_eq!(fit::judge::outcome(report), Some(planted.clone()));
    let q6 = asked(report, QuestionId::Q6);
    assert_eq!(
        (q6.best, q6.runner_up),
        (Some(Answer::Class(0)), Some(Answer::Class(1)))
    );
    assert!(q6.settled, "{q6:?}");
    // The neighbour's residual is its roll: 0.3° at 30 px a degree.
    assert!((q6.runner_up_px / 9.0 - 1.0).abs() < 0.1, "{q6:?}");

    // Lens 1 turned 0.5° from the planted reading, 0.4° from the
    // neighbour.
    let neighbour = rolled(&planted, 0.3);
    let input = input(planted.clone(), vec![planted.clone(), neighbour, twin]);
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let turn = DVec3::splat(0.5 / 3f64.sqrt());
    let truth = lens_1_turned(&rig, turn, 0.5);
    let clip = Clip::of(truth, 5);
    let fitted = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
    let in_no_class = |report: &FitReport| report.judge.as_ref().unwrap().class.is_none();
    assert!(in_no_class(&fitted), "{:?}", fitted.judge);
    let Extrinsics::Fitted {
        relative: found, ..
    } = fitted.judge.as_ref().unwrap().extrinsics
    else {
        panic!("{:?}", fitted.judge);
    };
    let apart = apart_deg(found, relative(&truth));
    assert!(apart < 0.01, "{apart}");
    let outcome = fit::judge::outcome(&fitted).unwrap();
    assert_eq!(outcome.status, Status::Fitted);
    assert!(matches!(outcome.extrinsics, Extrinsics::Fitted { .. }));
    assert!(!asked(&fitted, QuestionId::Q6).settled);

    // Lens 1 tilted 0.12° from the planted reading: past the class's
    // tolerance, and inside what condition 1 allows a take in the open.
    // The rule's three conditions hold for the planted class, stage J
    // names none, and Q6 stays open.
    let tilted = Clip::of(lens_1_turned(&rig, DVec3::X, 0.12), 5);
    let between = fit::fit_on(&input, &tilted, &opts, &quick()).unwrap();
    assert!(in_no_class(&between), "{:?}", between.judge);
    assert_eq!(
        fit::judge::outcome(&between).unwrap().status,
        Status::Fitted
    );
    let open = asked(&between, QuestionId::Q6);
    assert_eq!(open.best, Some(Answer::Class(0)), "{open:?}");
    assert!(!open.settled, "{open:?}");
    assert_eq!(open.conditions, [true; 3], "{open:?}");
    // Control: the same numbers with stage J naming the planted class,
    // judged again, so that stage J's class alone holds Q6 open.
    let mut named = between.clone();
    named.judge.as_mut().unwrap().class = Some(0);
    let named = asked(
        &fit::rejudge(&named, &fit::FitTest::default()),
        QuestionId::Q6,
    );
    must_fail(
        "Q6 open on the 0.12° tilt's numbers with stage J naming the planted class",
        !named.settled,
    );

    // Control: a tolerance of 1°.
    let loose = Knobs {
        class_floor_deg: 1.0,
        ..quick()
    };
    let taken = fit::fit_on(&input, &clip, &opts, &loose).unwrap();
    must_fail(
        "a rotation 0.5° from every prediction in no class, at a tolerance of 1°",
        in_no_class(&taken),
    );
    eprintln!(
        "stage J: twins in one class of {} members at {:.3} px, the roll neighbour at {:.2} px; \
         a lens 0.5° off comes out fitted, {apart:.4}° from the truth, and is taken into class \
         {:?} at a tolerance of 1°; {}",
        report.classes[0].members.len(),
        q6.best_px,
        q6.runner_up_px,
        taken.judge.as_ref().unwrap().class,
        cost(&fitted, &clip)
    );
}

/// Stage J holds each direction the clip determines to its own
/// tolerance, 3σ of its fit along it and never under 0.05° (8.4): a
/// take in the open whose tilt about X wanders 0.04° from set to set
/// has a σ about X of 0.06° and one about Z at its floor, so that two
/// candidates 0.16° apart in roll are two classes, and a lens 1 rolled
/// halfway between them lies 0.08° from each, past the roll's
/// tolerance, and comes out `Extrinsics::Fitted`.
///
/// Control: every direction held to the loosest tolerance, as one, as
/// stage J did before: the two candidates are one class, and the fit
/// is taken into it.
#[test]
fn stage_j_holds_each_direction_to_its_own_tolerance() {
    let _time = timed("stage_j_holds_each_direction_to_its_own_tolerance");
    let planted = twins()[0].clone();
    let neighbour = rolled(&planted, 0.16);
    let truth = rig_of(&rolled(&planted, 0.08));
    // What a turn of lens 1 about the rig's X moves each bin by, a
    // degree: the field of the truth turned 0.1°, less its own.
    let shown = |camera: &Rig| {
        predict(&truth, &SPEC, |b, px| {
            shows_at(camera, truth.lenses[b].track, px, |_| 0.0)
        })
    };
    let still = shown(&truth);
    let turned = shown(&lens_1_turned(&truth, DVec3::X, 0.1));
    let column: Vec<[f64; 2]> = turned
        .iter()
        .zip(&still)
        .map(|(t, s)| {
            [
                (t.across_deg - s.across_deg) / 0.1,
                (t.along_deg - s.along_deg) / 0.1,
            ]
        })
        .collect();
    // Frame k is set k of 5, turned 0.04° (k − 2) about X.
    let clip = Clip {
        spoil: Box::new(move |k, bins| {
            let tilt = 0.04 * (k as f64 - 2.0);
            for (m, c) in bins.iter_mut().zip(&column) {
                if c[0].is_finite() && c[1].is_finite() {
                    m.bin.across_deg += tilt * c[0];
                    m.bin.along_deg += tilt * c[1];
                }
            }
        }),
        ..Clip::of(truth, 5)
    };
    let input = input(planted.clone(), vec![planted.clone(), neighbour]);
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let in_no_class = |report: &FitReport| report.judge.as_ref().unwrap().class.is_none();

    let report = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
    let judge = report.judge.as_ref().unwrap();
    let [about_x, _, about_z] = judge.tolerances_deg;
    assert!(about_x > 0.16, "{:?}", judge.tolerances_deg);
    assert_eq!(about_z, 0.05, "{:?}", judge.tolerances_deg);
    assert_eq!(judge.tolerance_deg, about_x);
    assert_eq!(report.classes.len(), 2, "{:?}", report.classes);
    assert!(in_no_class(&report), "{judge:?}");
    assert_eq!(fit::judge::outcome(&report).unwrap().status, Status::Fitted);

    // Control: one tolerance, the loosest.
    let one = Knobs {
        one_tolerance: true,
        ..quick()
    };
    let merged = fit::fit_on(&input, &clip, &opts, &one).unwrap();
    must_fail(
        "a lens 0.08° from two candidates in roll in no class, at one tolerance",
        in_no_class(&merged),
    );
    assert_eq!(merged.classes.len(), 1, "{:?}", merged.classes);
    eprintln!(
        "each direction its own tolerance: {:.3?}° about X, Y and Z, the roll's neighbours two \
         classes and the lens between them fitted; at one tolerance of {:.3}° one class, which \
         takes it; {}",
        judge.tolerances_deg,
        merged.judge.as_ref().unwrap().tolerance_deg,
        cost(&report, &clip)
    );
}

/// How far `geo`'s rig holds `down`, a direction in the frame of the
/// lens of track 0, from its own −Y, in degrees.
fn nadir_off_deg(geo: &Geometry, down: DVec3) -> f64 {
    let rig = rig_of(geo);
    let lens = rig.lenses.iter().find(|lens| lens.track == 0).unwrap();
    let held = lens.lens_from_rig.inverse() * down;
    held.angle_between(DVec3::NEG_Y).to_degrees()
}

/// Where the up-and-down rule picks no quarter turn, the base's up and
/// down is kept (M3.6's run on clips 8 and 10, whose porch and room
/// show no horizon): every member of a class takes the quarter turn
/// that holds the base's nadir below its own rig, and the entry shows
/// the picture the way up the base does, whichever member it takes. The
/// base here is the camera read roll first; its candidates are its twin
/// a quarter turn about Z off with no roll offset, which is the
/// simplest of the three, as the member clip 8's entry took was, its
/// twin a half turn off, and itself. The entry keeps the base's own
/// member (`a_fit_that_starts_from_a_member_keeps_it`); from a class
/// that holds the twins alone it takes the simplest, the quarter twin,
/// which is the case the turn matters for.
///
/// So it is with the level given and with the level from the horizon,
/// which is then read on the base's own stitch, never on that of stage
/// G's best candidate, the quarter twin here: a stitch that shows no
/// horizon leaves the base's own down standing, and one that shows the
/// base's rig 3° off level moves the nadir by that.
///
/// Control: that entry at no quarter turn, which is what the rule's
/// redirect wrote before: the picture a quarter turn round.
#[test]
fn a_rule_that_picks_no_turn_keeps_the_bases_up_and_down() {
    let _time = timed("a_rule_that_picks_no_turn_keeps_the_bases_up_and_down");
    let [planted, half] = twins();
    let Extrinsics::Stored(conv) = planted.extrinsics else {
        panic!("{:?}", planted.extrinsics);
    };
    let quarter = Geometry {
        extrinsics: Extrinsics::Stored(EulerConv {
            roll_offset: QuarterTurn::Zero,
            ..conv
        }),
        turn: match planted.turn {
            TurnAxis::X => TurnAxis::Y,
            TurnAxis::Y => TurnAxis::X,
        },
        ..planted.clone()
    };
    // A twin: one relative rotation, and a common quarter turn about Z.
    let (rig, quarter_rig) = (rig_of(&planted), rig_of(&quarter));
    assert!(apart_deg(relative(&rig), relative(&quarter_rig)) < 1e-5);
    let common = quarter_rig.lenses[0].lens_from_rig.inverse() * rig.lenses[0].lens_from_rig;
    let (axis, angle) = common.to_axis_angle();
    assert!((angle.to_degrees() - 90.0).abs() < 1e-5, "{angle}");
    assert!(axis.z.abs() > 1.0 - 1e-9, "{axis}");

    let input = input(
        planted.clone(),
        vec![quarter.clone(), half.clone(), planted.clone()],
    );
    let rules = Rules {
        provisional: false,
        evidence: "a planted camera".to_owned(),
        tripod_height_m: None,
        clear_to_10m: None,
        scale_settled: false,
    };
    let track_0 = rig.lenses.iter().find(|lens| lens.track == 0).unwrap();
    let of = |geo: &Geometry| (geo.extrinsics, geo.turn);
    let none = Horizon {
        tilt_deg: f64::NAN,
        upper_over_lower: 0.9,
        level: DQuat::IDENTITY,
    };
    let tilted = Horizon {
        tilt_deg: 3.0,
        upper_over_lower: 1.4,
        level: DQuat::from_rotation_x(3f64.to_radians()),
    };
    for (name, level, horizon) in [
        ("the level given", Level::Given(DQuat::IDENTITY), None),
        ("no horizon", Level::Horizon, Some(none)),
        ("a horizon 3° off", Level::Horizon, Some(tilted)),
    ] {
        let opts = FitOptions {
            ground: false,
            level,
            upright: Upright::Rule,
            ..options(Kind::Open)
        };
        let clip = Clip {
            upright: Some(UprightRow {
                choice: None,
                turns: Vec::new(),
                registration: None,
            }),
            horizon,
            ..Clip::of(rig, 5)
        };
        let report = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
        // The horizon is the base's stitch's.
        let levelled = clip.levelled.lock().unwrap().clone();
        assert_eq!(
            levelled,
            vec![rig; usize::from(horizon.is_some())],
            "{name}"
        );
        // The base's nadir, in the frame of the lens of track 0.
        let level = horizon.map_or(DQuat::IDENTITY, |horizon| horizon.level);
        let down = track_0.lens_from_rig * (level.inverse() * DVec3::NEG_Y);
        // What a quarter turn can't take up of the level stays.
        let slack = level.to_axis_angle().1.to_degrees() + 1e-3;
        let members = &report.classes[0].members;
        assert_eq!(
            members.iter().map(of).collect::<Vec<_>>(),
            [&quarter, &half, &planted].map(of),
            "{name}: {members:?}"
        );
        for member in members {
            let held = at_most(nadir_off_deg(member, down), slack);
            assert!(held.passes() == Some(true), "{name}: {held}: {member:?}");
        }
        // The base's own member stays as the base is.
        assert_eq!(members[2].upright, planted.upright, "{name}");

        // The base is a member, and the entry keeps it as it is.
        let own = fit::verdict(&report, None, &rules);
        assert_eq!(of(&own.geometry), of(&planted), "{name}: {own:?}");
        assert_eq!(own.geometry.upright, planted.upright, "{name}");
        // Of the twins alone the entry takes the simplest, a quarter
        // turn about Z from the base.
        let mut twins_alone = report.clone();
        twins_alone.classes[0]
            .members
            .retain(|member| of(member) != of(&planted));
        let entry = fit::verdict(&twins_alone, None, &rules);
        assert_eq!(of(&entry.geometry), of(&quarter), "{name}: {entry:?}");
        let off = nadir_off_deg(&entry.geometry, down);
        let held = at_most(off, slack);
        assert!(held.passes() == Some(true), "{name}: {held}: {entry:?}");
        let said = entry
            .fired
            .iter()
            .find(|fired| fired.question == QuestionId::Upright)
            .unwrap();
        assert_eq!(said.outcome, Outcome::Redirect, "{name}: {said:?}");
        assert!(said.text.contains("the base's up and down"), "{said:?}");

        // Control: the same entry at no quarter turn.
        let flat = Geometry {
            upright: QuarterTurn::Zero,
            ..entry.geometry.clone()
        };
        let flat_off = nadir_off_deg(&flat, down);
        must_fail(
            "an entry at no quarter turn on a twin a quarter turn from the base",
            at_most(flat_off, slack),
        );
        assert!((flat_off - 90.0).abs() < slack, "{name}: {flat_off}");
        eprintln!(
            "up and down with no turn picked, {name}: the entry takes {:?} on the twin a \
             quarter turn off and holds the base's nadir {off:.5}° from its own −Y, where at \
             no quarter turn it lies {flat_off:.3}° off; {}",
            entry.geometry.upright,
            cost(&report, &clip)
        );
    }
}

/// A fitted entry shows the picture the way up the base does, its
/// relative rotation between the tracks the fit measured it between.
/// The rig `Extrinsics::Fitted` builds keeps no stored angles (6.2), so
/// the quarter turn a member was given for its own rig, angles and all,
/// needn't hold the nadir below it: under the up-and-down rule, which
/// picks no turn here, the entry's turn is the one that holds the base's
/// nadir below the fitted rig, and its binding that of the group the
/// rotation was measured on. The candidates are the camera read roll
/// first, its twin a quarter turn about Z off with no roll offset (the
/// simplest) and its twin a half turn off, with lens 1 turned 0.5° from
/// all three, so that stage J names no class. The base is the quarter
/// turn's twin at the quarter turn that holds the camera's nadir below
/// it, so that the base's own turn isn't the one the rule finds under
/// the fitted rig.
///
/// Controls: the entry at the quarter turn of the best class's first
/// member, which the verdict wrote before, and at the base's own: each
/// the picture a quarter turn round.
#[test]
fn a_fitted_entry_keeps_the_bases_up_and_down() {
    let _time = timed("a_fitted_entry_keeps_the_bases_up_and_down");
    let [planted, half] = twins();
    let Extrinsics::Stored(conv) = planted.extrinsics else {
        panic!("{:?}", planted.extrinsics);
    };
    let quarter = Geometry {
        extrinsics: Extrinsics::Stored(EulerConv {
            roll_offset: QuarterTurn::Zero,
            ..conv
        }),
        turn: match planted.turn {
            TurnAxis::X => TurnAxis::Y,
            TurnAxis::Y => TurnAxis::X,
        },
        ..planted.clone()
    };
    let rig = rig_of(&planted);
    let truth = lens_1_turned(&rig, DVec3::splat(0.5 / 3f64.sqrt()), 0.5);
    // The base's nadir, in the frame of the lens of track 0.
    let track_0 = rig.lenses.iter().find(|lens| lens.track == 0).unwrap();
    let down = track_0.lens_from_rig * DVec3::NEG_Y;
    let base = QuarterTurn::all()
        .map(|upright| Geometry {
            upright,
            ..quarter.clone()
        })
        .min_by(|a, b| nadir_off_deg(a, down).total_cmp(&nadir_off_deg(b, down)))
        .unwrap();
    let base_off = nadir_off_deg(&base, down);
    assert!(
        base.upright != QuarterTurn::Zero && base_off < 1e-6,
        "{:?}, {base_off}°",
        base.upright
    );
    let input = input(
        base.clone(),
        vec![quarter.clone(), half.clone(), planted.clone()],
    );
    let opts = FitOptions {
        ground: false,
        upright: Upright::Rule,
        ..options(Kind::Open)
    };
    let clip = Clip {
        upright: Some(UprightRow {
            choice: None,
            turns: Vec::new(),
            registration: None,
        }),
        ..Clip::of(truth, 5)
    };
    let report = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
    let judge = report.judge.as_ref().unwrap();
    assert_eq!(judge.class, None, "{judge:?}");
    let rules = Rules {
        provisional: false,
        evidence: "a planted camera".to_owned(),
        tripod_height_m: None,
        clear_to_10m: None,
        scale_settled: false,
    };
    let entry = fit::verdict(&report, None, &rules);
    assert!(
        matches!(entry.geometry.extrinsics, Extrinsics::Fitted { .. }),
        "{entry:?}"
    );
    assert_eq!(entry.geometry.status, Status::Fitted);
    // The truth's rotation from track 0's lens to track 1's.
    let by_track = |rig: &Rig| {
        let lens = |track: usize| rig.lenses.iter().find(|lens| lens.track == track).unwrap();
        lens(1).lens_from_rig * lens(0).lens_from_rig.inverse()
    };
    let off = nadir_off_deg(&entry.geometry, down);
    let held = at_most(off, 1.0);
    assert!(held.passes() == Some(true), "{held}: {entry:?}");
    let apart = apart_deg(by_track(&rig_of(&entry.geometry)), by_track(&truth));
    assert!(apart < 0.01, "{apart}° from the truth's, track by track");

    // Controls: the best class's first member's quarter turn, and the
    // base's.
    let at = |upright: QuarterTurn| {
        nadir_off_deg(
            &Geometry {
                upright,
                ..entry.geometry.clone()
            },
            down,
        )
    };
    let first = &report.classes[0].members[0];
    let before_off = at(first.upright);
    must_fail(
        "a fitted entry at the quarter turn its class's first member was given",
        at_most(before_off, 1.0),
    );
    let base_turn_off = at(base.upright);
    must_fail(
        "a fitted entry at the base's own quarter turn",
        at_most(base_turn_off, 1.0),
    );
    eprintln!(
        "a fitted entry: {:?} under the rule, the base's nadir {off:.3}° from its own −Y and \
         the rotation {apart:.4}° from the truth's track by track; at the {:?} of the class's \
         first member it lies {before_off:.2}° off, and at the base's own {:?} \
         {base_turn_off:.2}° off; {}",
        entry.geometry.upright,
        first.upright,
        base.upright,
        cost(&report, &clip)
    );
}

/// A fitted entry is read under the binding of the group its rotation
/// was measured on, not that of the class that ranks first. The group
/// with the least residual can differ from the one stages F and J fit:
/// a group whose prediction lies past the leader's search is ranked by
/// its own strips, and where it may not lead (`Knobs::releads` at 0)
/// the stages fit the best group the leader's strips can read. The
/// leader is the camera's own geometry; the other candidate is the other
/// binding with lens 1 rolled 5° on, past the 3° search, whose own
/// strips match at no shift where the truth's lies past the search
/// (`Clip::alias_deg`): a candidate with the noise's residual on them.
/// The truth is the camera's rig with lens 1 turned 0.5°, so that stage
/// J names no class. The entry's rotation from track 0's lens to track
/// 1's is the truth's.
///
/// Control: the entry under the binding of the class that ranks first.
#[test]
fn a_fitted_entry_takes_the_binding_it_was_measured_under() {
    let _time = timed("a_fitted_entry_takes_the_binding_it_was_measured_under");
    let planted = own();
    let other = Binding::all().find(|b| *b != planted.binding).unwrap();
    let past = Geometry {
        binding: other,
        ..rolled(&planted, 5.0)
    };
    let rig = rig_of(&planted);
    let truth = lens_1_turned(&rig, DVec3::splat(0.5 / 3f64.sqrt()), 0.5);
    let input = input(planted.clone(), vec![planted.clone(), past]);
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let clip = Clip {
        alias_deg: Some([0.0, 0.0]),
        ..Clip::of(truth, 5)
    };
    let knobs = Knobs {
        releads: 0,
        ..quick()
    };
    let report = fit::fit_on(&input, &clip, &opts, &knobs).unwrap();
    let judge = report.judge.as_ref().unwrap();
    assert_eq!(judge.class, None, "{judge:?}");
    let first = &report.classes[0];
    assert_eq!(
        first.members[0].binding, other,
        "the class past the search ranks first: {:?}",
        report.classes
    );
    let rules = Rules {
        provisional: false,
        evidence: "a planted camera".to_owned(),
        tripod_height_m: None,
        clear_to_10m: None,
        scale_settled: false,
    };
    let entry = fit::verdict(&report, None, &rules);
    assert!(
        matches!(entry.geometry.extrinsics, Extrinsics::Fitted { .. }),
        "{entry:?}"
    );
    assert_eq!(entry.geometry.binding, planted.binding, "{entry:?}");
    let by_track = |rig: &Rig| {
        let lens = |track: usize| rig.lenses.iter().find(|lens| lens.track == track).unwrap();
        lens(1).lens_from_rig * lens(0).lens_from_rig.inverse()
    };
    let apart = apart_deg(by_track(&rig_of(&entry.geometry)), by_track(&truth));
    let held = at_most(apart, 0.01);
    assert!(held.passes() == Some(true), "{held}: {entry:?}");

    // Control: the first class's binding.
    let wrong = Geometry {
        binding: first.members[0].binding,
        ..entry.geometry.clone()
    };
    let wrong_apart = must_fail(
        "a fitted entry under the binding of the class that ranks first",
        at_most(apart_deg(by_track(&rig_of(&wrong)), by_track(&truth)), 0.01),
    );
    eprintln!(
        "a fitted entry under its group's binding: the class past the search ranks first at \
         {:.4} px, the fitted group's at {:.4} px; the entry {apart:.4}° from the truth's \
         rotation track by track, and {wrong_apart:.3}° under the first class's binding; {}",
        first.residual_px,
        report.classes[1].residual_px,
        cost(&report, &clip)
    );
}

/// A question settles only when conditions 1, 2 and 3 all hold: each
/// one failed alone leaves it open (`fit::rejudge`). On the judged
/// fit's Q6 all three hold and it is settled; with the best residual
/// past 3σ plus the allowance, the runner-up within the margin, or the
/// best winning on 3 sets of 5, the one condition fails and the
/// question is open. A rule that always settles settles every question,
/// and one that never does settles none. The judged fit tried every V6
/// reading, and asks Q5 of the 21. A question with a rule of its own,
/// the up-and-down rule's among them, though it names an answer, keeps
/// what its rule found when it is judged again.
///
/// Controls: the question open with its runner-up 0.31 px behind, just
/// past the margin's 0.3 px, where 0.29 px leaves it open: the margin is
/// what holds the close runner-up's question open, and a margin moved
/// either way fails one or the other; and Q6 keeping its own allowance
/// when it is judged again under another.
#[test]
fn the_decisiveness_rule_needs_each_condition() {
    let _time = timed("the_decisiveness_rule_needs_each_condition");
    let report = judged();
    let plain = fit::FitTest::default();
    let q6 = asked(report, QuestionId::Q6);
    assert_eq!(q6.conditions, [true; 3], "{q6:?}");
    assert!(q6.settled);
    assert_eq!((q6.wins, q6.sets), (5, 5));
    // The same numbers judged again give the same answer.
    let written = |report: &FitReport| serde_json::to_string(report).unwrap();
    assert_eq!(written(&fit::rejudge(report, &plain)), written(report));
    // Q6 with its numbers changed, judged again.
    let rejudged = |change: &dyn Fn(&mut Question)| {
        let mut changed = report.clone();
        for q in &mut changed.questions {
            if q.id == QuestionId::Q6 {
                change(q);
            }
        }
        asked(&fit::rejudge(&changed, &plain), QuestionId::Q6)
    };
    let limit = 3.0 * q6.sigma_px + 19.0 * q6.allowance_deg;
    let past = rejudged(&|q| {
        q.best_px = limit + 0.01;
        q.runner_up_px = 100.0;
    });
    assert_eq!(
        (past.conditions, past.settled),
        ([false, true, true], false)
    );
    let close = rejudged(&|q| q.runner_up_px = q.best_px + 0.29);
    assert_eq!(
        (close.conditions, close.settled),
        ([true, false, true], false)
    );
    let split = rejudged(&|q| q.wins = 3);
    assert_eq!(
        (split.conditions, split.settled),
        ([true, true, false], false)
    );
    // Each of the margin's three parts binds: twice the best, the best
    // plus 5σ, and the best plus 0.3 px.
    let doubled = rejudged(&|q| {
        q.best_px = limit;
        q.runner_up_px = 1.99 * limit;
    });
    assert!(
        !doubled.conditions[1] && doubled.conditions[0],
        "{doubled:?}"
    );
    let by_sigma = rejudged(&|q| {
        q.sigma_px = 0.2;
        q.runner_up_px = q.best_px + 0.99;
    });
    assert!(!by_sigma.conditions[1], "{by_sigma:?}");

    // A rule that always settles, and one that never does.
    let under = |settle: bool| {
        fit::rejudge(
            report,
            &fit::FitTest {
                settle: Some(settle),
                ..plain
            },
        )
    };
    assert!(report.questions.iter().any(|q| !q.settled));
    assert!(under(true).questions.iter().all(|q| q.settled));
    assert!(under(false).questions.iter().all(|q| !q.settled));

    // The up-and-down rule's question has an answer and a rule of its
    // own: judged again it keeps what its rule found, and takes no
    // allowance, which a question the decisiveness rule judges does.
    let upright = asked(report, QuestionId::Upright);
    assert_eq!(upright.best, Some(Answer::Upright(QuarterTurn::Zero)));
    assert!(upright.settled && upright.sets == 0, "{upright:?}");
    let allowed = fit::rejudge(
        report,
        &fit::FitTest {
            allowance_deg: Some(0.5),
            ..plain
        },
    );
    let keeps = |id: QuestionId| {
        let (was, is) = (asked(report, id), asked(&allowed, id));
        is.settled == was.settled && is.allowance_deg.to_bits() == was.allowance_deg.to_bits()
    };
    assert!(keeps(QuestionId::Upright), "{allowed:?}");
    assert!(keeps(QuestionId::Gross), "{allowed:?}");
    must_fail(
        "a question the rule judges keeping its own allowance under the test's",
        keeps(QuestionId::Q6),
    );

    // Every V6 reading was tried.
    let judge = report.judge.as_ref().unwrap();
    assert_eq!(judge.readings.len(), 21);
    assert_eq!(judge.readings[0].reading, Reading::V6(twins()[0].v6));
    let q5 = asked(report, QuestionId::Q5);
    assert_eq!(q5.best, Some(Answer::Reading(twins()[0].v6)), "{q5:?}");

    // Control: the runner-up just past the margin, which settles.
    let past_margin = rejudged(&|q| q.runner_up_px = q.best_px + 0.31);
    must_fail(
        "the runner-up 0.31 px behind, past the margin, leaving the question open",
        !past_margin.settled,
    );
    eprintln!(
        "the decisiveness rule: Q6's best {:.3} px against {:.2} px at σ = {} px on {} of {} \
         sets; Q5's best reading {:.3} px against {:.3} px, {}; no fit of its own",
        q6.best_px,
        q6.runner_up_px,
        q6.sigma_px,
        q6.wins,
        q6.sets,
        q5.best_px,
        q5.runner_up_px,
        if q5.settled { "settled" } else { "open" }
    );
}

/// Condition 1 takes the clip's parallax allowance (`fit::allowance`):
/// 0.18° in the open, the most one q a sector leaves at a wall's and
/// its clutter's stated depths, and 0 with none stated (the review's
/// F019). At clip 8's depths it is half of what lies between 3 m and
/// 5 m on the side away from the wall, within 5 %.
///
/// The clip is beside a plane wall 1.5 m off the seam's +X side, with
/// what else stands in view between 3 m and 5 m off, a depth that
/// swings between the two nine times round the seam, and noise at σ's
/// floor; its stated depths are clip 8's. The planted class's residual
/// is past 3σ, which alone would refuse it, and within 3σ plus the
/// allowance, so condition 1 holds; the class 0.3° off in roll is past
/// both. The report keeps the depths, and each question the rule
/// judges the allowance it took.
///
/// Controls: an allowance of 0 with the planted class's condition 1
/// holding; and one of 1° with the roll class's failing.
#[test]
fn condition_1_takes_the_clips_parallax_allowance() {
    let _time = timed("condition_1_takes_the_clips_parallax_allowance");
    const DEPTHS: Depths = Depths {
        wall_m: 1.5,
        clutter_m: Some([3.0, 5.0]),
    };
    let rig = &lines().rig;
    let input = input(own(), vec![own(), rolled(&own(), 0.3)]);
    let clip = Clip {
        q_of: clip_8s_scene(),
        ..Clip::of(*rig, 5)
    };
    let opts = FitOptions {
        depths: Some(DEPTHS),
        ..options(Kind::Wall)
    };
    let began = Instant::now();
    let allowance = fit::allowance(Kind::Wall, Some(&DEPTHS), rig, &SPEC);
    let allowance_s = began.elapsed().as_secs_f64();
    assert_eq!(fit::allowance(Kind::Open, Some(&DEPTHS), rig, &SPEC), 0.18);
    assert_eq!(fit::allowance(Kind::Open, None, rig, &SPEC), 0.18);
    assert_eq!(fit::allowance(Kind::Wall, None, rig, &SPEC), 0.0);
    assert_eq!(fit::allowance(Kind::Turn, None, rig, &SPEC), 0.0);
    assert_eq!(fit::allowance(Kind::Cover, Some(&DEPTHS), rig, &SPEC), 0.0);
    assert_eq!(
        fit::allowance(Kind::Turn, Some(&DEPTHS), rig, &SPEC),
        allowance
    );
    // Half the spread between the clutter's two ends, at φ = 182.5°.
    let across = |m: f64| {
        let depth = SceneDepth::Uniform(1.0 / m);
        predict(rig, &SPEC, |b, px| {
            shows(rig, &depth, rig.lenses[b].track, px)
        })[36]
            .across_deg
    };
    let half = 0.5 * (across(3.0) - across(5.0));
    assert!((allowance / half - 1.0).abs() < 0.05, "{allowance} {half}");

    let report = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
    assert_eq!(report.depths, Some(DEPTHS));
    for q in report.questions.iter().filter(|q| q.best.is_some()) {
        assert_eq!(q.allowance_deg, allowance, "{q:?}");
    }
    let q6 = asked(&report, QuestionId::Q6);
    assert_eq!(report.classes[0].members[0], own());
    let (planted_px, roll_px) = (q6.best_px, q6.runner_up_px);
    let three_sigma = 3.0 * q6.sigma_px;
    assert!(planted_px > three_sigma, "{q6:?}");
    assert!(planted_px <= three_sigma + 19.0 * allowance, "{q6:?}");
    assert!(q6.conditions[0] && q6.settled, "{q6:?}");
    assert!(roll_px > three_sigma + 19.0 * allowance, "{q6:?}");

    // The rule on the roll class's own numbers: it fails condition 1.
    let as_roll = {
        let mut changed = report.clone();
        for q in &mut changed.questions {
            if q.id == QuestionId::Q6 {
                q.best_px = roll_px;
                q.runner_up_px = 100.0;
            }
        }
        changed
    };
    let with = |report: &FitReport, allowance_deg: Option<f64>| {
        let test = fit::FitTest {
            allowance_deg,
            ..fit::FitTest::default()
        };
        asked(&fit::rejudge(report, &test), QuestionId::Q6)
    };
    assert!(!with(&as_roll, None).conditions[0]);
    // Controls: no allowance, and one of a degree.
    must_fail(
        "the planted class's condition 1 with an allowance of 0",
        with(&report, Some(0.0)).conditions[0],
    );
    must_fail(
        "the roll class failing condition 1 under an allowance of 1°",
        !with(&as_roll, Some(1.0)).conditions[0],
    );
    eprintln!(
        "the allowance at clip 8's depths (a wall at 1.5 m, the rest at 3 to 5 m): \
         {allowance:.4}° ({:.2} px), found in {:.0} ms; the planted class leaves {:.4}° \
         ({planted_px:.2} px) against 3σ = {three_sigma:.2} px, the class 0.3° off in roll \
         {:.3}° ({roll_px:.2} px); {}",
        19.0 * allowance,
        allowance_s * 1e3,
        planted_px / 19.0,
        roll_px / 19.0,
        cost(&report, &clip)
    );
}

/// Stage J ranks the translation's two readings, as stored and the
/// camera centre, on a truth whose stored translation tells them apart
/// (the review's F021); the negated t is the control.
///
/// The camera with block 1's turn about X, whose stored tx of 4.46 mm
/// the camera centre flips, 1.5 m from everything, beside a wall, with
/// noise at σ's floor. Planted as the camera centre, that reading is
/// first, the stored one's residual is above it by more than condition
/// 2's margin, and the question settles; the sectors' median q under it
/// is within 10 % of 1/1.5; and the stages have run again under it, so
/// the report's outcome is the planted geometry. Planted as stored, as
/// stored is first.
///
/// Controls: the same truth infinitely far, with the two told apart by
/// condition 2; and the stored translation negated, taken for a
/// reading: it fits as well as the stored one, with the sectors' median
/// q in 8.6's range of 0.4 to 1.0 m⁻¹.
#[test]
fn stage_j_ranks_the_translation_readings() {
    let _time = timed("stage_j_ranks_the_translation_readings");
    let stored = Geometry {
        turn: TurnAxis::X,
        ..own()
    };
    let centre = Geometry {
        tz: TranslationConv::CameraCentre,
        ..stored.clone()
    };
    let input = input(stored.clone(), vec![stored.clone()]);
    let near = |truth: &Geometry| Clip {
        q_of: Box::new(|_| 1.0 / NEAR_M),
        ..Clip::of(rig_of(truth), 5)
    };
    let opts = options(Kind::Wall);
    let ranked = |q: &Question| (q.best, q.runner_up);
    let (as_stored, camera_centre) = (
        Some(Answer::Tz(TranslationConv::AsStored)),
        Some(Answer::Tz(TranslationConv::CameraCentre)),
    );

    let clip = near(&centre);
    let report = fit::fit_on(&input, &clip, &opts, &quick()).unwrap();
    let tz = asked(&report, QuestionId::Tz);
    assert_eq!(ranked(&tz), (camera_centre, as_stored), "{tz:?}");
    assert!(tz.conditions[1] && tz.settled, "{tz:?}");
    let median = median_q(&report);
    assert!((median * NEAR_M - 1.0).abs() <= 0.1, "{median}");
    // The stages ran again under the reading stage J told from the
    // base's: the class is the planted geometry's, camera centre and
    // all.
    assert_eq!(report.judge.as_ref().unwrap().class, Some(0));
    assert_eq!(fit::judge::outcome(&report), Some(centre.clone()));

    let stored_clip = near(&stored);
    let report_stored = fit::fit_on(&input, &stored_clip, &opts, &quick()).unwrap();
    let tz_stored = asked(&report_stored, QuestionId::Tz);
    assert_eq!(
        ranked(&tz_stored),
        (as_stored, camera_centre),
        "{tz_stored:?}"
    );
    assert!(tz_stored.settled, "{tz_stored:?}");
    let median_stored = median_q(&report_stored);
    assert!(
        (median_stored * NEAR_M - 1.0).abs() <= 0.1,
        "{median_stored}"
    );

    // What tells them apart: the field one reading's rig shows of the
    // other's pictures at 1.5 m, which lies along the seam.
    let (model, truth) = (rig_of(&stored), rig_of(&centre));
    let depth = SceneDepth::Uniform(1.0 / NEAR_M);
    let shown = |truth: &Rig| {
        predict(&model, &SPEC, |b, px| {
            shows(truth, &depth, model.lenses[b].track, px)
        })
    };
    let (theirs, ours) = (shown(&truth), shown(&model));
    let differs = theirs
        .iter()
        .zip(&ours)
        .map(|(a, b)| (a.along_deg - b.along_deg).abs())
        .fold(0.0, f64::max);
    assert!(differs > 0.05, "{differs}");

    // Control: infinitely far, the two readings predict one field.
    let far_clip = Clip::of(rig_of(&centre), 5);
    let far_report = fit::fit_on(&input, &far_clip, &opts, &quick()).unwrap();
    let far_tz = asked(&far_report, QuestionId::Tz);
    must_fail(
        "the translation's readings told apart infinitely far",
        far_tz.conditions[1],
    );
    // Control: −t for a reading. It fits as the stored one does, at −q.
    let negated = Knobs {
        negate_t: true,
        ..quick()
    };
    let report_negated = fit::fit_on(&input, &stored_clip, &opts, &negated).unwrap();
    let tz_negated = asked(&report_negated, QuestionId::Tz);
    assert!(
        tz_negated.best_px <= 3.0 * tz_negated.sigma_px,
        "{tz_negated:?}"
    );
    let median_negated = median_q(&report_negated);
    must_fail(
        "the negated translation's median q in 0.4 to 1.0 m⁻¹",
        (0.4..=1.0).contains(&median_negated),
    );
    assert!(
        (median_negated * NEAR_M + 1.0).abs() <= 0.1,
        "{median_negated}"
    );
    eprintln!(
        "the translation's readings at 1.5 m: planted as the camera centre, it leaves {:.3} px \
         and as stored {:.3} px (σ {} px; they differ by up to {differs:.4}° along the seam, \
         {:.2} px), median q {median:.3} m⁻¹; planted as stored, {:.3} px against {:.3} px, \
         median q {median_stored:.3}; infinitely far {:.3} px against {:.3} px; −t leaves \
         {:.3} px at a median q of {median_negated:.3}; {}",
        tz.best_px,
        tz.runner_up_px,
        tz.sigma_px,
        30.0 * differs,
        tz_stored.best_px,
        tz_stored.runner_up_px,
        far_tz.best_px,
        far_tz.runner_up_px,
        tz_negated.best_px,
        cost(&report, &clip)
    );
}

/// A seeded truth of `common/fit.rs` as the engine's tests plant it: the
/// camera's rig under the planted conventions with the translation read
/// as `tz`, and the candidates a recovery names beside it (the planted
/// geometry under the base's readings, its binding swapped, two twins,
/// its tilt-only neighbour and its relative-roll neighbour).
fn seeded(seed: u64, tz: TranslationConv) -> (Geometry, Vec<Geometry>) {
    let truth = seeds::Truth::of(seeds::planted(seed));
    let (given, _) = seeds::candidates(&truth, seed);
    let hard = given.len() - 24;
    let planted = Geometry {
        tz,
        ..truth.geometry()
    };
    (planted, given[..hard].to_vec())
}

/// A clip of `truth` 1.5 m from everything, with noise at σ's floor.
fn beside_a_wall(truth: &Geometry) -> Clip {
    Clip {
        q_of: Box::new(|_| 1.0 / NEAR_M),
        ..Clip::of(rig_of(truth), 5)
    }
}

/// Whether a report's first class holds `planted`'s binding, extrinsics
/// and turn axis, and its residual passes condition 1: the class is the
/// camera's and fits.
fn fits(report: &FitReport, planted: &Geometry) -> bool {
    let of = |geo: &Geometry| (geo.binding, geo.extrinsics, geo.turn);
    let holds = report
        .classes
        .first()
        .is_some_and(|class| class.members.iter().any(|m| of(m) == of(planted)));
    holds && asked(report, QuestionId::Q6).conditions[0]
}

/// A camera that turns about X is recovered beside a wall from the
/// placeholder, which holds neither its class nor its readings (M3.6's
/// review: the matrix's two geometries that turn about X failed at
/// 1.5 m, and nothing in Tier 1 fitted one there). Seed 5's planted
/// geometry, bound in reverse with the prism at d7 by axis, among its
/// named candidates, from a base bound directly that reads d0 to d4
/// alone: the first class is the planted one and its residual passes
/// condition 1, stage J names it, and Q2b, Q5 and the translation's
/// question each rank the planted answer first and settle.
///
/// Control: the stages kept to the base's readings (`Knobs::switches`
/// at 0), under which the planted class doesn't fit.
#[test]
fn a_wall_turned_about_x_is_recovered_from_the_placeholder() {
    let _time = timed("a_wall_turned_about_x_is_recovered_from_the_placeholder");
    let (planted, candidates) = seeded(5, TranslationConv::AsStored);
    assert_eq!(
        (planted.binding, planted.turn),
        (Binding::Reversed, TurnAxis::X)
    );
    let base = seeds::base();
    assert_ne!((base.binding, base.v6), (planted.binding, planted.v6));
    let input = input(base, candidates);
    let clip = beside_a_wall(&planted);
    let opts = options(Kind::Wall);

    let report = fit::fit_on(&input, &clip, &opts, &Knobs::default()).unwrap();
    assert!(fits(&report, &planted), "{:?}", report.questions);
    assert_eq!(report.judge.as_ref().unwrap().class, Some(0));
    let (q2b, q5, tz) = (
        asked(&report, QuestionId::Q2b),
        asked(&report, QuestionId::Q5),
        asked(&report, QuestionId::Tz),
    );
    assert_eq!(q2b.best, Some(Answer::Binding(planted.binding)), "{q2b:?}");
    assert_eq!(q5.best, Some(Answer::Reading(planted.v6)), "{q5:?}");
    assert_eq!(tz.best, Some(Answer::Tz(planted.tz)), "{tz:?}");
    assert!(
        q2b.settled && q5.settled && tz.settled,
        "{q2b:?} {q5:?} {tz:?}"
    );

    // Control: the base's readings kept.
    let kept = Knobs {
        switches: 0,
        ..Knobs::default()
    };
    let stale = fit::fit_on(&input, &clip, &opts, &kept).unwrap();
    must_fail(
        "the planted class fitting under the base's readings",
        fits(&stale, &planted),
    );
    let q6 = asked(&report, QuestionId::Q6);
    eprintln!(
        "a wall turned about X: the planted class leaves {:.3} px (σ {:.3} px) against {:.3} px, \
         the binding {:.3} px against {:.2} px, the reading {:.3} px against {:.3} px along the \
         seam and the translation {:.3} px against {:.2} px; kept to the base's readings the \
         first class leaves {:.2} px; {}",
        q6.best_px,
        q6.sigma_px,
        q6.runner_up_px,
        q2b.best_px,
        q2b.runner_up_px,
        q5.best_px,
        q5.runner_up_px,
        tz.best_px,
        tz.runner_up_px,
        asked(&stale, QuestionId::Q6).best_px,
        cost(&report, &clip)
    );
}

/// Passes that end on a class that doesn't fit are followed by a search
/// over the classes and the readings together, and its pass is kept
/// where it fits and the earlier ones' where it doesn't (M3.6's review:
/// the reread it replaces had no test and no margin).
///
/// Seed 11's planted geometry with its translation read as the camera
/// centre, beside a wall, among its named candidates, from the
/// placeholder. It turns about Y, where the translation's two readings
/// lie 0.3 px apart at 1.5 m. The passes alone end on the planted class
/// under readings it misses condition 1 by, 0.8 px against 0.15 px, and
/// tell no others from them. The search reads every candidate under
/// every reading where it stands, finds the planted class under the
/// planted readings, and the stages run again from there: the first
/// class is the planted one and passes condition 1, and Q5 and the
/// translation's question rank the planted answers first.
///
/// A wall no candidate predicts keeps its earlier passes: the camera
/// with block 1 turning about X, lens 1 rolled 0.3° from its one
/// candidate. The search runs, which the predicts show, and the report
/// is the one the passes alone give.
///
/// Controls: the passes alone (`Knobs::seek` off) on the first clip,
/// where the planted class doesn't fit; and the first clip's report
/// taken for the one its passes alone give, as the second clip's is.
#[test]
fn a_search_follows_passes_that_end_on_a_class_that_doesnt_fit() {
    let _time = timed("a_search_follows_passes_that_end_on_a_class_that_doesnt_fit");
    let (planted, candidates) = seeded(11, TranslationConv::CameraCentre);
    assert_eq!(planted.turn, TurnAxis::Y);
    let input_11 = input(seeds::base(), candidates);
    let clip = beside_a_wall(&planted);
    let opts = options(Kind::Wall);
    let alone = |knobs: Knobs| Knobs {
        seek: false,
        ..knobs
    };
    // What a report says, its cost apart: as text, since a number that
    // isn't one is never equal to itself.
    let said = |report: &FitReport| {
        format!(
            "{:?} {:?} {:?}",
            report.questions, report.classes, report.judge
        )
    };

    let report = fit::fit_on(&input_11, &clip, &opts, &Knobs::default()).unwrap();
    assert!(fits(&report, &planted), "{:?}", report.questions);
    let (q5, tz) = (
        asked(&report, QuestionId::Q5),
        asked(&report, QuestionId::Tz),
    );
    assert_eq!(q5.best, Some(Answer::Reading(planted.v6)), "{q5:?}");
    assert_eq!(tz.best, Some(Answer::Tz(planted.tz)), "{tz:?}");
    // Control: the passes alone.
    let passes = fit::fit_on(&input_11, &clip, &opts, &alone(Knobs::default())).unwrap();
    must_fail(
        "the planted class fitting by the passes alone",
        fits(&passes, &planted),
    );
    assert!(report.cost.predicts > passes.cost.predicts);

    // A wall no candidate predicts.
    let stored = Geometry {
        turn: TurnAxis::X,
        ..own()
    };
    let input_x = input(stored.clone(), vec![stored.clone()]);
    let off = Clip {
        q_of: Box::new(|_| 1.0 / NEAR_M),
        ..Clip::of(rig_of(&rolled(&stored, 0.3)), 5)
    };
    let sought = fit::fit_on(&input_x, &off, &opts, &quick()).unwrap();
    let unsought = fit::fit_on(&input_x, &off, &opts, &alone(quick())).unwrap();
    assert!(!asked(&sought, QuestionId::Q6).conditions[0]);
    assert!(sought.cost.predicts > unsought.cost.predicts);
    assert_eq!(said(&sought), said(&unsought));
    must_fail(
        "the search's pass dropped where it fits",
        said(&report) == said(&passes),
    );
    eprintln!(
        "the search: planted as the camera centre under a turn about Y, the planted class \
         leaves {:.3} px after it and {:.3} px by the passes alone (3σ {:.3} px), and the \
         translation's readings {:.3} px and {:.3} px, in {} predicts against {}; a wall 0.3° \
         from its candidate keeps the passes' {:.2} px, in {} predicts against {}; {}",
        asked(&report, QuestionId::Q6).best_px,
        asked(&passes, QuestionId::Q6).best_px,
        3.0 * asked(&passes, QuestionId::Q6).sigma_px,
        tz.best_px,
        tz.runner_up_px,
        report.cost.predicts,
        passes.cost.predicts,
        asked(&sought, QuestionId::Q6).best_px,
        sought.cost.predicts,
        unsought.cost.predicts,
        cost(&report, &clip)
    );
}

/// A level that is given is read in the base geometry's axes, whichever
/// candidate's rig the fit runs under (M3.6's review: `Level::Given` had
/// no test of its own). A twin holds the camera a half turn about Z from
/// its twin, and a class's rig is its simplest member's, so one of the
/// two bases here gives its level in axes that aren't the fit's. The
/// ground model's clip, a far scene over a ground 1.5 m below the rig
/// read roll first, is fitted with both twins as candidates from each
/// twin as the base: from the planted reading with the level as the rig
/// is built, and from its twin with the level a half turn about Z on,
/// which is where the twin's axes hold the same nadir. Both leave the
/// tilt about X within 3σ of none and give the height back within 10 %.
///
/// Control: the twin as the base with the level as the planted reading's
/// rig is built, which puts the ground overhead.
#[test]
fn a_given_level_is_read_in_the_bases_axes() {
    let _time = timed("a_given_level_is_read_in_the_bases_axes");
    const HEIGHT_M: f64 = 1.5;
    let [planted, twin] = twins();
    let ground = SceneDepth::Ground {
        h_m: HEIGHT_M,
        down: DVec3::NEG_Y,
    };
    let clip = Clip {
        q_of: Box::new(move |d| ground.q(d)),
        ..Clip::of(rig_of(&planted), 5)
    };
    // The twins' rigs hold the nadir a half turn about Z apart.
    let nadir_in = |geo: &Geometry| {
        let (own, theirs) = (rig_of(geo), rig_of(&planted));
        own.lenses[0].lens_from_rig.inverse() * (theirs.lenses[0].lens_from_rig * DVec3::NEG_Y)
    };
    assert!(
        nadir_in(&twin).distance(DVec3::Y) < 1e-9,
        "{}",
        nadir_in(&twin)
    );
    let half_turn = DQuat::from_rotation_z(std::f64::consts::PI);
    let fitted = |base: &Geometry, level: DQuat| {
        let input = input(base.clone(), vec![planted.clone(), twin.clone()]);
        let opts = FitOptions {
            tripod_height_m: Some(HEIGHT_M),
            level: Level::Given(level),
            ..options(Kind::Open)
        };
        fit::fit_on(&input, &clip, &opts, &quick()).unwrap()
    };
    let level = |report: &FitReport| {
        let tilt = at_most(sigmas_off(report, ParamId::RotationX, 0.0), 3.0);
        let height = param(report, ParamId::Height).value;
        (
            tilt.passes() == Some(true) && (height / HEIGHT_M - 1.0).abs() <= 0.1,
            height,
        )
    };
    let own_base = fitted(&planted, DQuat::IDENTITY);
    let twin_base = fitted(&twin, half_turn);
    assert!(level(&own_base).0, "{:?}", own_base.fine);
    assert!(level(&twin_base).0, "{:?}", twin_base.fine);
    // The two fits ran under one rig, the class's simplest member's.
    assert_eq!(own_base.classes[0].members, twin_base.classes[0].members);

    // Control: the level in axes that aren't the base's.
    let overhead = fitted(&twin, DQuat::IDENTITY);
    must_fail(
        "a level read in another candidate's axes than the base's",
        level(&overhead).0,
    );
    eprintln!(
        "a given level: the height comes back {:.3} m from the planted reading as the base and \
         {:.3} m from its twin with the level a half turn on, of {HEIGHT_M} m; with the twin's \
         level as the planted reading's it comes back {:.3} m; {}",
        level(&own_base).1,
        level(&twin_base).1,
        level(&overhead).1,
        cost(&own_base, &clip)
    );
}

/// Two strips for the gain's test: lens 0's dark all over, a texture
/// about 0.004 that the shift is found on and the log ratio leaves out
/// (under `shifts`' 0.01), but for one block of `block` samples, across
/// by along, in the middle of each bin's patch, lifted by `lift` so
/// that after the bins' smoothing the block's samples alone come to
/// 0.01 or more: its corners are at 0.011 and the samples beside it at
/// 0.009. Lens 1's is lens 0's at `gain`, and every sample of either
/// has noise of `noise` of itself, drawn from `seed`.
fn gain_strips(block: (u32, u32), lift: f64, gain: f64, noise: f64, seed: u64) -> Strips {
    const DARK: f64 = 0.004;
    let (width, height) = SPEC.size();
    let mut draw = Noise(seed);
    let mut lens_0 = vec![[0.0; 3]; (width * height) as usize];
    for texel in &mut lens_0 {
        *texel = [DARK * (0.7 + 0.6 * draw.uniform()); 3];
    }
    for bin in 0..72 {
        let patch = patch(&SPEC, bin);
        let left = (patch.columns.start + patch.columns.end - block.1) / 2;
        let top = (patch.rows.start + patch.rows.end - block.0) / 2;
        assert!(left >= patch.columns.start && top >= patch.rows.start);
        for j in top..top + block.0 {
            for i in left..left + block.1 {
                for value in &mut lens_0[(j * width + i) as usize] {
                    *value += lift;
                }
            }
        }
    }
    let mut noisy = |scale: f64| Strip {
        width,
        height,
        rgb: lens_0
            .iter()
            .map(|texel| texel.map(|value| scale * value * (1.0 + noise * draw.normal())))
            .collect(),
        valid: vec![true; lens_0.len()],
    };
    Strips {
        lenses: [noisy(1.0), noisy(gain)],
    }
}

/// The report's gain is the lens of track 1's over track 0's whichever
/// binding leads: a gain of 3 %, 2 % and 5 % planted on track 1's lens
/// reads so from a fit of the camera bound directly and from one bound
/// the other way, whose strips' block 1 is track 0's lens and whose
/// bins read the gain negated (P-GAIN, 4.3).
///
/// Control: the reversed fit's bins' own gain, block 1's over block
/// 0's, which the report gave before.
#[test]
fn the_gain_is_track_1s_over_track_0s_whoever_leads() {
    let _time = timed("the_gain_is_track_1s_over_track_0s_whoever_leads");
    let planted = [1.03f64, 1.02, 1.05].map(f64::ln);
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let reads = |found: [f64; 3]| found.iter().zip(planted).all(|(f, p)| (f - p).abs() < 1e-9);
    let mut by_block = [f64::NAN; 3];
    for binding in [Binding::Direct, Binding::Reversed] {
        let geo = Geometry { binding, ..own() };
        let rig = rig_of(&geo);
        let clip = Clip {
            gain: Some(planted),
            ..Clip::of(rig, 5)
        };
        let report = fit::fit_on(&input(geo.clone(), vec![geo]), &clip, &opts, &quick()).unwrap();
        let found = report.gain.unwrap().log_ratio;
        assert!(reads(found), "{binding:?}: {found:?} against {planted:?}");
        if binding == Binding::Reversed {
            assert_eq!(rig.lenses[1].track, 0);
            // Every bin reads the one gain.
            let bins = clip.bins(0, &rig);
            by_block = bins.iter().find(|m| m.bin.valid).unwrap().bin.log_gain;
        }
    }
    must_fail(
        "the reversed fit's gain by its blocks read as track 1's over track 0's",
        reads(by_block),
    );
    eprintln!(
        "the gain whichever binding leads: {planted:.4?} planted on track 1's lens, read so \
         bound either way; by the reversed rig's blocks {by_block:.4?}"
    );
}

/// The log gain a bin reports holds at its minimum of 16 samples
/// (`shifts`' `MIN_GAIN_SAMPLES`, which nothing had measured): on
/// strips whose bins each hold 16 samples bright enough for the log
/// ratio, a gain of 3 % planted on lens 1 under noise of 2 % a sample
/// is read, over the 72 bins and the three channels, within the error
/// a median of 16 samples has, 1.2533 · √2 · 2 % / √16, and so are 32
/// and 64 samples within theirs; with 15 samples no bin reports a gain.
/// The report's gain is the median over a clip's bins, channel by
/// channel: of bins planted at 3 %, 2 % and 5 % it reads those.
///
/// Control: no gain planted, read as 3 %.
#[test]
fn the_log_gain_holds_at_its_sample_minimum() {
    let _time = timed("the_log_gain_holds_at_its_sample_minimum");
    const GAIN: f64 = 1.03;
    const NOISE: f64 = 0.02;
    // The rms error of the bins' log gains about `planted`, and how
    // many bins report one on every channel.
    let read = |block: (u32, u32), lift: f64, gain: f64, noise: f64, planted: f64| {
        let strips = gain_strips(block, lift, gain, noise, 61);
        let bins = bin_shifts(&strips, &SPEC);
        let gains: Vec<f64> = bins
            .iter()
            .filter(|bin| bin.valid)
            .flat_map(|bin| bin.log_gain)
            .collect();
        let reported: Vec<f64> = gains.iter().copied().filter(|g| g.is_finite()).collect();
        let rms = (reported.iter().map(|g| (g - planted).powi(2)).sum::<f64>()
            / reported.len() as f64)
            .sqrt();
        (rms, reported.len(), gains.len())
    };
    let stated = |samples: f64| 1.2533 * 2f64.sqrt() * NOISE / samples.sqrt();
    let planted = GAIN.ln();

    // One sample short of the minimum: no bin reports a gain.
    let (_, reported, valid) = read((3, 5), 0.0158, GAIN, 0.0, planted);
    assert_eq!((reported, valid), (0, 3 * 72));
    // At the minimum and above it.
    let mut errors = Vec::new();
    for (block, lift) in [((4, 4), 0.0165), ((4, 8), 0.0157), ((8, 8), 0.0157)] {
        let samples = f64::from(block.0 * block.1);
        if samples == 16.0 {
            // Without noise every bin reads the gain itself.
            let (exact, reported, _) = read(block, lift, GAIN, 0.0, planted);
            assert_eq!(reported, 3 * 72);
            assert!(exact < 1e-4, "{exact}");
        }
        let (rms, reported, _) = read(block, lift, GAIN, NOISE, planted);
        assert_eq!(reported, 3 * 72, "{block:?}");
        let held = at_most(rms, stated(samples));
        assert!(held.passes() == Some(true), "{block:?}: {held}");
        errors.push((samples, rms));
    }
    // Control: no gain planted.
    let (off, _, _) = read((4, 4), 0.0165, 1.0, NOISE, planted);
    must_fail("no gain, read as 3 %", at_most(off, stated(16.0)));

    // The report's gain: each channel's median over the clip's bins.
    let by_channel = [1.03f64, 1.02, 1.05].map(f64::ln);
    let clip = Clip {
        spoil: Box::new(move |k, bins| {
            let mut draw = Noise(100 + k as u64);
            for m in bins {
                m.bin.log_gain = by_channel.map(|gain| gain + 0.004 * draw.normal());
            }
        }),
        ..Clip::of(lines().rig, 5)
    };
    let opts = FitOptions {
        ground: false,
        ..options(Kind::Open)
    };
    let report = fit::fit_on(&input(own(), vec![own()]), &clip, &opts, &quick()).unwrap();
    let gain = report.gain.unwrap();
    for (channel, planted) in by_channel.into_iter().enumerate() {
        let (found, spread) = (gain.log_ratio[channel], gain.spread[channel]);
        assert!(
            (found - planted).abs() <= 3.0 * spread.max(2e-4),
            "{gain:?}"
        );
        assert!(spread > 0.0 && spread < 0.004, "{gain:?}");
    }
    eprintln!(
        "the log gain of a bin, 3 % planted under 2 % of noise a sample: off by {} (rms over \
         216 readings; a median of n samples has 1.2533·√2·2 %/√n = {:.5}, {:.5} and {:.5}); \
         no gain planted is {off:.4} off; the report's gains {:?} with spreads {:?}",
        errors
            .iter()
            .map(|(n, rms)| format!("{rms:.5} at {n} samples"))
            .collect::<Vec<_>>()
            .join(", "),
        stated(16.0),
        stated(32.0),
        stated(64.0),
        gain.log_ratio,
        gain.spread
    );
}
