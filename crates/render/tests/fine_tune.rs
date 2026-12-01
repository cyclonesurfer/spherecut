//! Fine-tuning the stitch (M3 plan 13.4 and 14; amendment 5): the
//! seam's reading, its words, its tier and its units, `SlotStrips`'
//! strips held to the CPU's, and `sector_q` on the 1.5 m fixture.
//!
//! The readings here are taken on the CPU reference's strips
//! (`strips_of`) of rung 1's X5-like pair at 768² a lens, under the
//! rigs `Rig::build` makes of the inputs [`Built`] keeps, as the window
//! and `look` build theirs; the hint's signs are proven against the
//! tests' own prediction (`common::predict`, through synth's lens
//! model) under the planted conventions and under the X5 row's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

use serde::Deserialize;
use serde_json::Value;
use spherecut_render::seam::fit::nan;
use spherecut_render::seam::reading::{
    self, Dominant, LUMA, Reading, RigBuild, Tier, source_px_per_deg, tier_for,
};
use spherecut_render::seam::{BinShift, Signature, StripSpec, bin_shifts, signature, strips_of};
use spherecut_sphere::rig::{Calibration, Geometry, Rig, Tune};
use spherecut_synth::Pattern;
use spherecut_synth::lens::{RigTruth, x5_like};
use spherecut_synth::project::{truth_tune, x5_row_spec};
use spherecut_synth::rung::{FRONT_TRACK, LensFrame, SIDES, far, track_through};
use spherecut_testkit::control::{Comparison, at_most, must_fail};

use common::attribution::{Plant, SPEC};
use common::budget::terms;
use common::predict::predict_bins;
use common::rig::{calibration, geometry, sphere_rig};
use common::rung1::{UNIT, lines, ready, x5};

/// The fine-tune tests' budget in seconds: a placeholder, since no row of
/// M3 plan 19.6 gives M3.13 a share (amendment 12: "M3.13's share of the
/// row is gone"), so the suite's time is reported as growth of M3's
/// 137.5 s. It is printed against, never enforced. M3.13 unit (a) sets it
/// from three runs plus 20 %.
const BUDGET_S: f64 = 1.0;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and how
/// long the suite has run. The tests run side by side, so none of them
/// can time the rest: the last line printed is the suite's time.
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
        let suite = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the suite {suite:.3} s so far, of the fine-tune tests' {BUDGET_S} s \
             budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

// What a reading is taken under.

/// `Rig::build`'s inputs, owned: what the window and `look` build their
/// rigs of, and what [`reading::read`] and [`reading::hint`] rebuild the
/// rig of with a tune field nudged.
struct Built {
    cal: Calibration,
    geo: Geometry,
    tune: Tune,
    front_track: u8,
    sides: [u32; 2],
}

impl Built {
    /// Rung 1's camera (`x5()`): synth's X5-like calibration under its
    /// planted conventions (`planted_geometry`, the direct binding and the
    /// placeholder Euler convention), at 768² a lens, under `tune`.
    fn planted(tune: Tune) -> Built {
        let x5 = x5();
        Built {
            cal: calibration(&x5.cal),
            geo: geometry(&x5.planted, x5.cal.generation()),
            tune,
            front_track: FRONT_TRACK,
            sides: SIDES,
        }
    }

    /// The same calibration under the X5 row's geometry, as
    /// `x5_row_spec(0.0)` draws it (synth's
    /// `the_x5_row_spec_is_the_rows_geometry` holds it to the table's
    /// row), under `tune`.
    fn row(tune: Tune) -> Built {
        let cal = x5_like();
        Built {
            cal: calibration(&cal),
            geo: geometry(&x5_row_spec(0.0).calib, cal.generation()),
            tune,
            front_track: FRONT_TRACK,
            sides: SIDES,
        }
    }

    fn at(&self) -> RigBuild<'_> {
        RigBuild {
            calibration: &self.cal,
            geometry: &self.geo,
            tune: &self.tune,
            front_track: self.front_track,
            sides: self.sides,
        }
    }

    fn rig(&self) -> Rig {
        self.at().rig().unwrap()
    }
}

/// Rung 1's far tune with lens B's (block 1's) yaw, pitch or roll, by
/// `angle`, raised by `deg`.
fn raised(mut tune: Tune, angle: usize, deg: f64) -> Tune {
    tune.lenses[1].ypr_deg[angle] += deg;
    tune
}

/// The reading of `plant`'s pair on the CPU's strips at Tier 1, under the
/// rig `Rig::build` makes of `tune` on rung 1's camera, with the frame's
/// `gains`.
fn read_plant(plant: Plant, tune: Tune, gains: [[f64; 3]; 2]) -> Reading {
    let setup = plant.setup();
    let built = Built::planted(tune);
    assert_eq!(
        built.rig(),
        setup.rig,
        "{plant:?}'s rig is Rig::build's of the inputs"
    );
    let strips = strips_of(&ready(setup.frames), &setup.rig, &SPEC).unwrap();
    reading::read(&bin_shifts(&strips, &SPEC), &SPEC, &built.at(), gains)
}

/// `Plant::Roll`'s reading (lens B rolled +0.5° by the tune), once a
/// binary.
fn roll() -> &'static Reading {
    static READING: OnceLock<Reading> = OnceLock::new();
    READING.get_or_init(|| read_plant(Plant::Roll, raised(far(), 2, 0.5), UNIT))
}

/// Whether `r` reads 13.4's planted roll: c0 at +0.5° ± 0.05°, roll
/// named, and a hint that rolls lens B back by 0.5° ± 0.05° in the
/// window's words.
fn reads_the_roll(r: &Reading) -> Result<(), String> {
    let c0 = r.terms_deg[5];
    if (c0 - 0.5).abs() > 0.05 {
        return Err(format!("c0 {c0:+.4}°, for +0.5° ± 0.05°"));
    }
    if r.dominant != Some(Dominant::C0) {
        return Err(format!("it names {:?}", r.dominant));
    }
    let change = r.hint.as_ref().and_then(|h| h.change);
    if !change.is_some_and(|c| (c + 0.5).abs() <= 0.05) {
        return Err(format!("the hint's change is {change:?}, for -0.5 ± 0.05"));
    }
    match r.hint_line() {
        Some(line) if line.contains("roll") => Ok(()),
        line => Err(format!("the hint line is {line:?}")),
    }
}

/// How far `got` lies from `want`, as a fraction of `want`, the larger of
/// the two components'.
fn off_by(got: [f64; 2], want: [f64; 2]) -> f64 {
    (0..2)
        .map(|i| ((got[i] - want[i]) / want[i]).abs())
        .fold(0.0, f64::max)
}

/// The rig of rung 1's camera under the far tune at `side`² a lens.
fn x5_at(side: u32) -> Rig {
    sphere_rig(&x5().cal, &x5().planted, &far(), FRONT_TRACK, [side; 2]).unwrap()
}

/// Whether `rule` reads `rig` at `want`.
fn reads_tier(rule: impl Fn(&Rig) -> Tier, rig: &Rig, want: Tier) -> Result<(), String> {
    let got = rule(rig);
    if got == want {
        Ok(())
    } else {
        Err(format!("{got:?}, for {want:?}"))
    }
}

/// Rung 1's camera with lens 1's gain [1.1; 3], and its track 1 drawn
/// through it, once a binary.
fn brighter() -> &'static LensFrame {
    static FRAME: OnceLock<LensFrame> = OnceLock::new();
    FRAME.get_or_init(|| {
        let mut truth = x5().truth.clone();
        truth.lenses[1].gain = [1.1; 3];
        track_through(Pattern::SeamLines, &truth, 1)
    })
}

/// Whether every channel's step lies within 0.01 EV of `want`.
fn steps_at(r: &Reading, want: f64) -> Result<(), String> {
    let off = r
        .step_ev
        .iter()
        .map(|s| (s - want).abs())
        .fold(0.0, f64::max);
    if off <= 0.01 {
        Ok(())
    } else {
        Err(format!("steps {:?} EV, for {want:.4} ± 0.01", r.step_ev))
    }
}

/// The predicted signature, with no images, of `truth`'s pictures
/// unwrapped by `built`'s rig: `Seam::of`'s prediction.
fn predicted(truth: &RigTruth, built: &Built) -> Signature {
    signature(&predict_bins(truth, 0, &built.rig(), &SPEC))
}

/// The tune field a hint names, moved by `change`: one of lens B's yaw,
/// pitch or roll.
fn moved(mut tune: Tune, field: &str, change: f64) -> Tune {
    let angle = match field {
        "lenses[1].ypr_deg[0]" => 0,
        "lenses[1].ypr_deg[1]" => 1,
        "lenses[1].ypr_deg[2]" => 2,
        other => panic!("no lens angle is {other}"),
    };
    tune.lenses[1].ypr_deg[angle] += change;
    tune
}

/// Whether `check` holds, by name.
fn holds<T: PartialOrd + std::fmt::Debug>(name: &str, check: Comparison<T>) {
    assert!(check.passes() == Some(true), "{name}: {check}");
}

/// Plant::Roll's pair (far `SeamLines`, lens B's tune rolled +0.5°)
/// read at Tier 1 on the CPU's strips with unit gains: c0 +0.5° ±
/// 0.05°, roll named, and a hint that rolls lens B back by 0.5° (on
/// planted_geometry, where a tune roll of +0.5° reads as c0 +0.5°). The
/// control: the true rig's pair through the same check, c0 near 0 and
/// nothing named.
#[test]
fn the_reading_names_a_planted_roll() {
    let _t = timed("the_reading_names_a_planted_roll");
    let r = roll();
    eprintln!(
        "Plant::Roll: {}; {:?}\n    terms {:?}\n    hint {:?}",
        r.line(),
        r.hint_line(),
        r.terms_deg,
        r.hint
    );
    reads_the_roll(r).unwrap();
    // Control: nothing planted.
    let truth = read_plant(Plant::Truth, far(), UNIT);
    eprintln!(
        "Plant::Truth: {}; {:?}, named {:?}",
        truth.line(),
        truth.hint_line(),
        truth.dominant
    );
    let why = must_fail("the true rig's pair", reads_the_roll(&truth));
    assert!(why.starts_with("c0"), "{why}");
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn slot_strips_match_the_cpu_strips() {
    let _t = timed("slot_strips_match_the_cpu_strips");
    todo!()
}

/// A reading's tier is the source's scale's (amendment 5's first
/// option): rung 1's camera at 768² a lens reads at Tier 1, and the same
/// calibration, geometry and tune at 3840² a lens at Tier 2. The
/// control: a rule taking Tier 2 from 3 px/° across, under the 768²
/// rig's own 3.81, through the Tier 1 check.
#[test]
fn the_tier_follows_the_sources_scale() {
    let _t = timed("the_tier_follows_the_sources_scale");
    assert_eq!(Tier::Tier1.spec(), StripSpec::TIER1);
    assert_eq!(Tier::Tier2.spec(), StripSpec::TIER2);
    assert_eq!(x5_at(768), x5().rig);
    for side in [768, 1536, 3840] {
        let rig = x5_at(side);
        let [across, along] = source_px_per_deg(&rig);
        eprintln!(
            "{side}² a lens: {across:.4} px/° across the seam, {along:.4} along; {:?}",
            tier_for(&rig)
        );
    }
    reads_tier(tier_for, &x5().rig, Tier::Tier1).unwrap();
    reads_tier(tier_for, &x5_at(3840), Tier::Tier2).unwrap();
    // Control: Tier 2 from 3 px/° across.
    let low = |rig: &Rig| {
        if source_px_per_deg(rig)[0] >= 3.0 {
            Tier::Tier2
        } else {
            Tier::Tier1
        }
    };
    must_fail(
        "Tier 2 from 3 px/°",
        reads_tier(low, &x5().rig, Tier::Tier1),
    );
}

/// The misregistration is in the source's pixels: rung 1's camera has
/// 3.4's 3.81 px/° across the seam and 6.0 along at 768² a lens, within
/// 2 %, and both doubled at 1536²; and on the planted roll's reading,
/// whose shifts lie along the seam, misregistration_px is
/// misregistration_strip_px times the source's along scale over the
/// strip's own (its width over 360°), within 2 %. The control: the 768²
/// scales given for the 1536² rig, through the doubling check.
#[test]
fn misregistration_is_in_the_sources_pixels() {
    let _t = timed("misregistration_is_in_the_sources_pixels");
    let at_768 = source_px_per_deg(&x5().rig);
    holds(
        "3.4's scales at 768²",
        at_most(off_by(at_768, [3.81, 6.0]), 0.02),
    );
    let at_1536 = source_px_per_deg(&x5_at(1536));
    let doubled = |given: [f64; 2]| at_most(off_by(given, at_768.map(|s| 2.0 * s)), 0.02);
    holds("doubled at 1536²", doubled(at_1536));
    let r = roll();
    let (width, _) = SPEC.size();
    let want = r.misregistration_strip_px * r.source_px_per_deg[1] / (f64::from(width) / 360.0);
    eprintln!(
        "768²: {at_768:.4?} px/°, 1536²: {at_1536:.4?}; the roll: {:.4} strip px rms, {:.4} \
         source px rms, for {want:.4}",
        r.misregistration_strip_px, r.misregistration_px
    );
    holds(
        "the roll in the source's pixels",
        at_most(((r.misregistration_px - want) / want).abs(), 0.02),
    );
    // Control: 768²'s scales for the 1536² rig.
    must_fail("the 768² scales given for the 1536² rig", doubled(at_768));
}

/// The photometric step is in EV less the frame's gains (amendment 5):
/// rung 1's pair with lens 1's gain [1.1; 3] drawn into its track 1,
/// unwrapped by the true rig on the CPU's strips, reads ln 1.1 / ln 2
/// (0.1375 EV) ± 0.01 in each channel with unit gains, and 0 ± 0.01 with
/// the frame's gains [[1; 3], [1/1.1; 3]], which undo it. The control:
/// that frame read with its gains left out, through the 0 ± 0.01 check.
#[test]
fn the_step_is_in_ev_less_the_frames_gains() {
    let _t = timed("the_step_is_in_ev_less_the_frames_gains");
    let strips = strips_of(&ready([&lines()[0], brighter()]), &x5().rig, &SPEC).unwrap();
    let bins = bin_shifts(&strips, &SPEC);
    let built = Built::planted(far());
    assert_eq!(built.rig(), x5().rig);
    let unit = reading::read(&bins, &SPEC, &built.at(), UNIT);
    let gains = [[1.0; 3], [1.0 / 1.1; 3]];
    let undone = reading::read(&bins, &SPEC, &built.at(), gains);
    let ev = 1.1f64.ln() / 2f64.ln();
    eprintln!(
        "lens 1 at 1.1: log gains {:.4?}; at unit gains {:.4?} EV (luma {:+.4}), for {ev:.4}; \
         under the frame's gains {:.4?} EV (luma {:+.4})",
        unit.log_gain, unit.step_ev, unit.step_ev_luma, undone.step_ev, undone.step_ev_luma
    );
    steps_at(&unit, ev).unwrap();
    steps_at(&undone, 0.0).unwrap();
    for r in [&unit, &undone] {
        let luma: f64 = (0..3).map(|c| LUMA[c] * r.step_ev[c]).sum();
        assert!((r.step_ev_luma - luma).abs() <= 1e-12, "{r:?}");
    }
    // Control: the frame's gains left out, which is the unit gains' read.
    let left_out = reading::read(&bins, &SPEC, &built.at(), UNIT);
    must_fail("the frame's gains left out", steps_at(&left_out, 0.0));
}

/// Each rotation term has its hint and sign: for c0, a1 and b1 (lens B's
/// tune rolled, yawed and pitched 0.5°), under planted_geometry (rung 1's
/// camera and truth, far, at q 0) and under the X5 row's geometry
/// (x5_row_spec(0.0)'s truth, its scene at 2 m, at truth_tune's 0.5
/// m⁻¹), predicted with no images as `Seam::of` predicts: the planted
/// term is named, and the tune with the hint's change put on the hint's
/// field cuts that term by 90 % or more. The control: the change with
/// its sign flipped, which grows it. It prints, for unit (c), the c0
/// that the row's rig under `Tune::default()` reads of x5_row_spec(0.5)'s
/// truth, and its reading of x5_row_spec(0.0)'s.
#[test]
fn each_term_has_its_hint_and_sign() {
    let _t = timed("each_term_has_its_hint_and_sign");
    let row = x5_row_spec(0.0);
    // Each geometry's name, its truth, its rig's inputs under a tune, and
    // the tune that stitches its truth as drawn.
    type Under<'a> = (&'a str, &'a RigTruth, fn(Tune) -> Built, Tune);
    let geometries: [Under<'_>; 2] = [
        ("planted_geometry", &x5().truth, Built::planted, far()),
        ("the X5 row", &row.rig, Built::row, truth_tune(&row)),
    ];
    // The term, its place in the signature's order, and lens B's angle
    // that plants it.
    let planted = [
        (Dominant::C0, 5, 2, "roll"),
        (Dominant::A1, 1, 0, "yaw"),
        (Dominant::B1, 2, 1, "pitch"),
    ];
    for (name, truth, built_of, base) in geometries {
        let at_rest = terms(&predicted(truth, &built_of(base)));
        eprintln!("{name}: nothing planted, {at_rest:+.4?}");
        for (term, i, angle, what) in planted {
            let built = built_of(raised(base, angle, 0.5));
            let s = predicted(truth, &built);
            let t = terms(&s)[i];
            assert_eq!(reading::dominant(&s), Some(term), "{name}, {what}: {s:?}");
            let hint = reading::hint(term, &s, &built.at());
            let field = hint.field.expect("a rotation's field");
            let change = hint.change.expect("a rotation's change");
            let after = terms(&predicted(
                truth,
                &built_of(moved(built.tune, field, change)),
            ))[i];
            let flipped = terms(&predicted(
                truth,
                &built_of(moved(built.tune, field, -change)),
            ))[i];
            eprintln!(
                "{name}: lens B's {what} +0.5°: {} {t:+.4}°; \"{}\", {field} {change:+.4} leaves \
                 {after:+.4}°, the change flipped {flipped:+.4}°",
                term.name(),
                hint.words
            );
            holds(
                &format!("{name}, {what}: the hint's change"),
                at_most(after.abs(), 0.1 * t.abs()),
            );
            // Control: the change's sign flipped grows the term.
            must_fail(
                &format!("{name}, {what}: the change flipped"),
                at_most(flipped.abs(), 0.1 * t.abs()),
            );
            assert!(
                flipped.abs() > t.abs(),
                "{name}, {what}: {flipped} against {t}"
            );
        }
    }
    // For unit (c)'s recipe: the X5 row's files under the project's rig at
    // Tune::default().
    let default_row = Built::row(Tune::default());
    for roll_deg in [0.0, 0.5] {
        let s = predicted(&x5_row_spec(roll_deg).rig, &default_row);
        eprintln!(
            "x5_row_spec({roll_deg}) under Tune::default(): {:+.4?}, rest {:.4}, named {:?}",
            terms(&s),
            s.rest_rms_deg,
            reading::dominant(&s)
        );
    }
}

/// The ten float fields a reading writes through the fit's NaN
/// convention, read back through it.
#[derive(Debug, Deserialize)]
struct Floats {
    #[serde(with = "nan")]
    misregistration_px: f64,
    #[serde(with = "nan")]
    misregistration_strip_px: f64,
    #[serde(with = "nan")]
    source_px_per_deg: [f64; 2],
    #[serde(with = "nan")]
    terms_deg: [f64; 8],
    #[serde(with = "nan")]
    term_se_deg: [f64; 8],
    #[serde(with = "nan")]
    rest_rms_deg: f64,
    #[serde(with = "nan")]
    median_ncc: f64,
    #[serde(with = "nan")]
    log_gain: [f64; 3],
    #[serde(with = "nan")]
    step_ev: [f64; 3],
    #[serde(with = "nan")]
    step_ev_luma: f64,
}

impl Floats {
    fn of(r: &Reading) -> Floats {
        Floats {
            misregistration_px: r.misregistration_px,
            misregistration_strip_px: r.misregistration_strip_px,
            source_px_per_deg: r.source_px_per_deg,
            terms_deg: r.terms_deg,
            term_se_deg: r.term_se_deg,
            rest_rms_deg: r.rest_rms_deg,
            median_ncc: r.median_ncc,
            log_gain: r.log_gain,
            step_ev: r.step_ev,
            step_ev_luma: r.step_ev_luma,
        }
    }

    /// Each field by its JSON key, its numbers in order.
    fn named(&self) -> [(&'static str, Vec<f64>); 10] {
        [
            ("misregistration_px", vec![self.misregistration_px]),
            (
                "misregistration_strip_px",
                vec![self.misregistration_strip_px],
            ),
            ("source_px_per_deg", self.source_px_per_deg.to_vec()),
            ("terms_deg", self.terms_deg.to_vec()),
            ("term_se_deg", self.term_se_deg.to_vec()),
            ("rest_rms_deg", vec![self.rest_rms_deg]),
            ("median_ncc", vec![self.median_ncc]),
            ("log_gain", self.log_gain.to_vec()),
            ("step_ev", self.step_ev.to_vec()),
            ("step_ev_luma", vec![self.step_ev_luma]),
        ]
    }
}

/// The same fields as plain numbers: serde_json's own form, which reads
/// no null as an `f64`.
#[derive(Debug, Deserialize)]
#[allow(dead_code, reason = "read for whether it reads")]
struct Plain {
    misregistration_px: f64,
    misregistration_strip_px: f64,
    source_px_per_deg: [f64; 2],
    terms_deg: [f64; 8],
    term_se_deg: [f64; 8],
    rest_rms_deg: f64,
    median_ncc: f64,
    log_gain: [f64; 3],
    step_ev: [f64; 3],
    step_ev_luma: f64,
}

/// Whether `json` holds `floats` as written: each finite number as it
/// is, and each that isn't as null.
fn written_as(json: &Value, floats: &Floats) -> Result<(), String> {
    for (key, numbers) in floats.named() {
        let field = &json[key];
        let written: Vec<&Value> = match field {
            Value::Array(items) => items.iter().collect(),
            other => vec![other],
        };
        if written.len() != numbers.len() {
            return Err(format!("{key}: {field}"));
        }
        for (w, &n) in written.iter().zip(&numbers) {
            let same = if n.is_finite() {
                w.as_f64() == Some(n)
            } else {
                w.is_null()
            };
            if !same {
                return Err(format!("{key}: {n} written as {w}"));
            }
        }
    }
    Ok(())
}

/// A reading of bins none of which is valid, written by serde_json, has
/// null for every NaN field, and those fields read back through
/// `seam::fit::nan` as NaN; a reading of finite numbers is written with
/// them as they are. The control is serde_json's own form on the read:
/// serde_json writes a NaN as null with or without `nan`, so the write
/// can't tell them apart, but it reads no null as a plain `f64`, so the
/// same JSON read into plain fields fails.
#[test]
fn a_reading_writes_nan_as_null() {
    let _t = timed("a_reading_writes_nan_as_null");
    let none: Vec<BinShift> = (0..72)
        .map(|i| BinShift {
            phi_deg: 2.5 + 5.0 * f64::from(i),
            across_deg: f64::NAN,
            along_deg: f64::NAN,
            info: [[0.0; 2]; 2],
            ncc: f64::NAN,
            contrast: [f64::NAN; 2],
            log_gain: [f64::NAN; 3],
            valid: false,
        })
        .collect();
    let built = Built::planted(far());
    let empty = reading::read(&none, &SPEC, &built.at(), UNIT);
    eprintln!("no valid bin: {}; {:?}", empty.line(), empty.hint_line());
    assert_eq!(empty.valid_bins, 0);
    assert!(empty.misregistration_px.is_nan() && empty.terms_deg[5].is_nan());
    let json = serde_json::to_value(&empty).unwrap();
    written_as(&json, &Floats::of(&empty)).unwrap();
    let back: Floats = serde_json::from_value(json.clone()).unwrap();
    for ((key, want), (_, got)) in Floats::of(&empty).named().iter().zip(back.named()) {
        let same = want
            .iter()
            .zip(&got)
            .all(|(w, g)| w.to_bits() == g.to_bits() || (w.is_nan() && g.is_nan()));
        assert!(same, "{key}: {want:?} read back as {got:?}");
    }
    // A reading of finite numbers.
    let finite = Floats::of(roll());
    assert!(
        finite
            .named()
            .iter()
            .all(|(_, n)| n.iter().all(|v| v.is_finite()))
    );
    written_as(&serde_json::to_value(roll()).unwrap(), &finite).unwrap();
    // Control: serde_json's own form on the read.
    let why = must_fail(
        "the NaN fields read as plain f64",
        serde_json::from_value::<Plain>(json),
    );
    eprintln!("read as plain f64: {why}");
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn sector_q_finds_a_wall_at_1_5_m() {
    let _t = timed("sector_q_finds_a_wall_at_1_5_m");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn sector_q_refuses_too_few_sectors() {
    let _t = timed("sector_q_refuses_too_few_sectors");
    todo!()
}
