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

use glam::DVec2;
use serde::Deserialize;
use serde_json::Value;
use spherecut_core::video::VideoPlanes;
use spherecut_render::compare::{View, psnr, sample_diff};
use spherecut_render::seam::fit::distance::{
    Distance, DistanceError, DistanceInput, DistanceTest, MIN_SECTORS, REACH_PER_M, sector_q,
    sector_q_with,
};
use spherecut_render::seam::fit::fine::Q_BOUNDS;
use spherecut_render::seam::fit::{FramePair, SECTORS, nan};
use spherecut_render::seam::reading::{
    self, Dominant, LUMA, NAMED_DEG, NO_MISREGISTRATION, NO_SHIFT, NO_STEP, NO_TERM, Reading,
    RigBuild, TOO_FEW, Tier, WITHIN_NOISE, source_px_per_deg, tier_for,
};
use spherecut_render::seam::{
    BinShift, Signature, StripSpec, Strips, bin_shifts, signature, strip_coverage, strips_of,
};
use spherecut_render::still::SlotStrips;
use spherecut_render::{
    GpuFrame, LensFrame as StillLens, PlaneSource, SlotShape, StillRenderer, Uploader,
};
use spherecut_sphere::rig::{Calibration, Geometry, Rig, Tune};
use spherecut_synth::Pattern;
use spherecut_synth::insv::InsvSpec;
use spherecut_synth::lens::{RigTruth, x5_like};
use spherecut_synth::project::{near_spec, truth_tune, x5_row_spec};
use spherecut_synth::rung::{FRONT_TRACK, LensFrame, SIDES, far, track_through};
use spherecut_testkit::control::{Comparison, at_most, must_fail};

use common::Frame;
use common::attribution::{MISREGISTRATION_PX, Plant, SPEC, Seam};
use common::budget::terms;
use common::gpu;
use common::predict::predict_bins;
use common::rig::{calibration, geometry, lens_frame, sphere_rig};
use common::rung1::{UNIT, both, lines, ready, x5};

/// The fine-tune tests' budget in seconds. No row of M3 plan 19.6 gives
/// M3.13 a share (amendment 12: "M3.13's share of the row is gone"), so
/// the suite's time is reported as growth of M3's 137.5 s, and this is
/// printed against, never enforced: the largest suite time of three runs
/// of the binary alone once its nine tests were written, 4.157 s (the
/// others 4.082 and 4.151 s; 4.41, 4.33 and 4.37 s real and 14.2 to
/// 14.3 s user, on four free cores with lavapipe), plus 20 %, 4.99 s,
/// rounded. M3.13's fix round (2026-12-02) brought it to 16 tests: the
/// reading's (T2, T8 and the terms' standard errors) took 11 tests to
/// 4.16 to 4.64 s, and with Estimate distance's (T1, T6 and T7) three
/// runs alone of the merged binary took 12.675, 12.947 and 12.664 s by
/// its clock (real 12.84, 13.14 and 12.85 s, user 49.3 to 50.5 s, on the
/// same box with nothing beside it), the grid,
/// `estimate_distance_gives_the_truth_or_refuses`, 11.4 to 11.9 s of it
/// and `estimate_distance_never_answers_past_its_reach` 8.8 to 9.2 s
/// beside it. The budget isn't raised: the overrun is reported as M3's
/// growth, with that cause.
const BUDGET_S: f64 = 5.0;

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

/// `Reading::line`'s first form, kept as the controls of the line's
/// words: every figure written as it is, with no guard but the no-bin
/// one, so a term short of rank is written "NaN" and a roll that rounds
/// to nothing "-0.00".
fn unguarded_line(r: &Reading) -> String {
    if r.valid_bins == 0 {
        return NO_SHIFT.to_owned();
    }
    let [a0, a1, b1, _, _, c0, _, _] = r.terms_deg;
    format!(
        "{:.1} px rms; roll {c0:+.2}°, scale or distance {a0:+.2}°, tilt {:.2}°; \
         photometric step {:+.1} EV",
        r.misregistration_px,
        a1.hypot(b1),
        r.step_ev_luma
    )
}

/// Whether `line` writes no figure that rounds to zero with a minus sign
/// ("-0.00°", "-0.0 EV"): a signed zero reads +0.00.
fn no_negative_zero(line: &str) -> Result<(), String> {
    for (i, _) in line.match_indices('-') {
        let figure: String = line[i + 1..]
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        if figure.contains('0') && figure.chars().all(|c| c == '0' || c == '.') {
            return Err(format!("{line:?} writes -{figure}"));
        }
    }
    Ok(())
}

/// Whether `line` writes every figure of `r` that isn't finite in words:
/// no "NaN" and no "inf"; with no valid bin, [`NO_SHIFT`] alone; else the
/// terms short of rank as [`TOO_FEW`] after how many valid bins had
/// texture, a misregistration that isn't finite as
/// [`NO_MISREGISTRATION`] and a step as [`NO_STEP`].
fn in_words(r: &Reading, line: &str) -> Result<(), String> {
    if line.contains("NaN") || line.contains("inf") {
        return Err(format!("{line:?} writes a number that isn't finite"));
    }
    if r.valid_bins == 0 {
        return if line == NO_SHIFT {
            Ok(())
        } else {
            Err(format!("{line:?} with no valid bin, for {NO_SHIFT:?}"))
        };
    }
    let [a0, a1, b1, _, _, c0, _, _] = r.terms_deg;
    let words = [
        (
            [a0, a1, b1, c0].iter().any(|t| !t.is_finite()),
            format!(
                "{} of {} bins had texture, {TOO_FEW}",
                r.informed_bins, r.valid_bins
            ),
        ),
        (
            !r.misregistration_px.is_finite(),
            NO_MISREGISTRATION.to_owned(),
        ),
        (!r.step_ev_luma.is_finite(), NO_STEP.to_owned()),
    ];
    for (owed, said) in words {
        if owed && !line.contains(&said) {
            return Err(format!("{line:?} doesn't say {said:?}"));
        }
    }
    Ok(())
}

/// Plant::Roll's pair (far `SeamLines`, lens B's tune rolled +0.5°)
/// read at Tier 1 on the CPU's strips with unit gains: c0 +0.5° ±
/// 0.05°, roll named, and a hint that rolls lens B back by 0.5° (on
/// planted_geometry, where a tune roll of +0.5° reads as c0 +0.5°). The
/// control: the true rig's pair through the same check, c0 near 0 and
/// nothing named. And the line writes a roll that rounds to nothing as
/// +0.00°, never -0.00°, its control the line's first form, which wrote
/// the sign.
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
    // A roll, a scale and a step that round to nothing read +0.00° and
    // +0.0 EV, never -0.00° or -0.0 EV: measured with no error, so that
    // each stands clear of it and is written.
    let mut faint = r.clone();
    faint.terms_deg[0] = -0.001;
    faint.terms_deg[5] = -0.004;
    faint.term_se_deg = [0.0; 8];
    faint.step_ev_luma = -0.04;
    eprintln!("a roll of -0.004°: {}", faint.line());
    no_negative_zero(&faint.line()).unwrap();
    assert!(faint.line().contains("roll +0.00°"), "{}", faint.line());
    // Control: the line's first form, which writes the sign.
    let why = must_fail(
        "the unguarded line's signed zero",
        no_negative_zero(&unguarded_line(&faint)),
    );
    eprintln!("unguarded: {why}");
}

/// A signature of the terms `deg` with the standard errors `se_deg`,
/// what the fit leaves `rest_deg`, and `informed` bins with information
/// of `valid`.
fn seen(
    deg: [f64; 8],
    se_deg: [f64; 8],
    rest_deg: f64,
    valid: usize,
    informed: usize,
) -> Signature {
    let [a0, a1, b1, a2, b2, c0, c1, d1] = deg;
    Signature {
        a0,
        a1,
        b1,
        a2,
        b2,
        c0,
        c1,
        d1,
        term_se_deg: se_deg,
        rest_rms_deg: rest_deg,
        valid_bins: valid,
        informed_bins: informed,
        median_ncc: 0.9,
        log_gain: [0.0; 3],
    }
}

/// `s` as a reading: the planted roll's, with `s`'s terms, standard
/// errors, rest and bins, a misregistration of `px`, a step of `step_ev`,
/// and the term `reading::dominant` names of `s` (no hint).
fn reading_of(s: &Signature, px: f64, step_ev: f64) -> Reading {
    let mut r = roll().clone();
    r.terms_deg = terms(s);
    r.term_se_deg = s.term_se_deg;
    r.rest_rms_deg = s.rest_rms_deg;
    r.valid_bins = s.valid_bins;
    r.informed_bins = s.informed_bins;
    r.misregistration_px = px;
    r.step_ev_luma = step_ev;
    r.dominant = reading::dominant(s);
    r.hint = None;
    r
}

/// `reading::dominant`'s first rule, kept as the control of the standard
/// error's: the largest finite term, or the rest where it is larger, from
/// 0.03°, whatever the term's standard error.
fn unguarded_dominant(s: &Signature) -> Option<Dominant> {
    use Dominant::{A0, A1, A2, B1, B2, C0, C1, D1};
    let t = terms(s);
    let largest = (0..8)
        .filter(|&i| t[i].is_finite())
        .max_by(|&a, &b| t[a].abs().total_cmp(&t[b].abs()))?;
    let (named, size) = if s.rest_rms_deg > t[largest].abs() {
        (Dominant::Rest, s.rest_rms_deg)
    } else {
        ([A0, A1, B1, A2, B2, C0, C1, D1][largest], t[largest].abs())
    };
    (size >= NAMED_DEG).then_some(named)
}

/// Whether `rule` names `want` of `s`.
fn names(
    rule: fn(&Signature) -> Option<Dominant>,
    s: &Signature,
    want: Option<Dominant>,
) -> Result<(), String> {
    let got = rule(s);
    if got == want {
        Ok(())
    } else {
        Err(format!("it names {got:?}, for {want:?}"))
    }
}

/// Whether `line` writes `word` with a figure after it: "roll -0.63°",
/// not "roll, scale or distance and tilt within the noise".
fn writes(line: &str, word: &str) -> bool {
    line.match_indices(&format!("{word} ")).any(|(i, w)| {
        line[i + w.len()..]
            .chars()
            .next()
            .is_some_and(|c| c == '+' || c == '-' || c.is_ascii_digit())
    })
}

/// Whether `line` names roll (c0), scale or distance (a0) and tilt (a1
/// and b1) only where they stand clear of twice their standard errors,
/// the factor clip 8's readings give: each that does with its figure,
/// the tilt that of the ones of a1 and b1 that do; each that doesn't
/// left out; and with none of the three, [`NO_TERM`] where no term
/// stands clear and [`WITHIN_NOISE`] where another does.
fn names_only_clear(r: &Reading, line: &str) -> Result<(), String> {
    let t = r.terms_deg;
    let clear = |i: usize| t[i].abs() >= 2.0 * r.term_se_deg[i];
    let tilt = [1, 2]
        .into_iter()
        .filter(|&i| clear(i))
        .map(|i| t[i])
        .fold(0.0, f64::hypot);
    let said = [
        ("roll", clear(5), format!("roll {:+.2}°", t[5])),
        (
            "scale or distance",
            clear(0),
            format!("scale or distance {:+.2}°", t[0]),
        ),
        ("tilt", clear(1) || clear(2), format!("tilt {tilt:.2}°")),
    ];
    for (word, owed, figure) in &said {
        if *owed && !line.contains(figure.as_str()) {
            return Err(format!("{line:?} doesn't say {figure:?}"));
        }
        if !*owed && writes(line, word) {
            return Err(format!(
                "{line:?} writes {word}, within twice its standard error"
            ));
        }
    }
    let none = if (0..8).any(clear) {
        WITHIN_NOISE
    } else {
        NO_TERM
    };
    if said.iter().all(|(_, owed, _)| !owed) && !line.contains(none) {
        return Err(format!("{line:?} doesn't say {none:?}"));
    }
    Ok(())
}

/// A term is named only where it stands clear of its standard error, by
/// twice it: clip 8's seam under the X5 row (`spherecut call look` in mode
/// seam, after M3.13's fix round), its terms rounded to a thousandth of
/// a degree. At 0.97 s, on 10 of 52 bins, no term is within 1.2 standard
/// errors of clear, so nothing is named and the line says so ([`NO_TERM`])
/// where it said "roll -22.92°, scale or distance -279.13°, tilt 324.88°"
/// and named a1 at 0.53 of its error. At 15.98 s, on 14 of 29, a0, the
/// largest term (-2.561°), is at 0.90 of its error and is left out: a1
/// (2.85 errors) is named and the line writes the roll (2.11) and the
/// tilt of a1 alone. With only d1 clear (0.97 s's, d1 at 50°), d1 is
/// named and the line says that roll, scale and tilt are within the
/// noise ([`WITHIN_NOISE`]). The controls: the first rule, the largest
/// finite term whatever its error, through the named-term check; and the
/// line's first form, which writes the three figures, through the line's.
#[test]
fn a_term_is_named_only_clear_of_its_standard_error() {
    let _t = timed("a_term_is_named_only_clear_of_its_standard_error");
    let at_1 = seen(
        [
            -279.132, 302.936, 117.382, -53.333, -27.769, -22.918, 16.397, 13.972,
        ],
        [
            473.035, 575.398, 208.153, 105.392, 83.842, 21.378, 18.683, 11.608,
        ],
        0.0126,
        52,
        10,
    );
    let at_16 = seen(
        [-2.561, 1.477, 1.594, -0.221, -0.583, -0.632, 0.053, 0.613],
        [2.835, 0.519, 3.096, 0.985, 0.476, 0.299, 0.146, 0.297],
        0.0139,
        29,
        14,
    );
    let d1_alone = Signature { d1: 50.0, ..at_1 };
    let cases = [
        (
            "clip 8 at 0.97 s",
            at_1,
            5.665,
            0.086,
            None,
            format!("5.7 px rms on 10 of 52 bins; {NO_TERM}; photometric step +0.1 EV"),
        ),
        (
            "clip 8 at 15.98 s",
            at_16,
            37.157,
            0.018,
            Some(Dominant::A1),
            "37.2 px rms on 14 of 29 bins; roll -0.63°, tilt 1.48°; photometric step +0.0 EV"
                .to_owned(),
        ),
        (
            "d1 alone clear",
            d1_alone,
            5.665,
            0.086,
            Some(Dominant::D1),
            format!("5.7 px rms on 10 of 52 bins; {WITHIN_NOISE}; photometric step +0.1 EV"),
        ),
    ];
    for (name, s, px, step_ev, want, line) in &cases {
        let r = reading_of(s, *px, *step_ev);
        eprintln!(
            "{name}: {:?}, named {:?}; by the first rule {:?}, {:?}",
            r.line(),
            r.dominant,
            unguarded_dominant(s),
            unguarded_line(&r)
        );
        names(reading::dominant, s, *want).unwrap_or_else(|e| panic!("{name}: {e}"));
        names_only_clear(&r, &r.line()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(r.line(), *line, "{name}");
        // Controls: the first rule, and the line's first form.
        let why = must_fail(
            &format!("{name}: the first rule"),
            names(unguarded_dominant, s, *want),
        );
        let said = must_fail(
            &format!("{name}: the line's first form"),
            names_only_clear(&r, &unguarded_line(&r)),
        );
        eprintln!("    controls: {why}; {said}");
    }
}

// SlotStrips against the CPU's strips.

/// An f16's rounding of a value, relative: half its spacing, 2⁻¹¹.
const HALF_ULP: f64 = 1.0 / 2048.0;

/// The CPU rule's floor on PSNR, in dB, and its most any channel may be
/// off, in unit scale: `tests/rig_shader.rs`' `RULE_DB` and
/// `RULE_CHANNEL`, which `gpu_strips_match_strips_of` holds the strip
/// pass to.
const RULE_DB: f64 = 40.0;
const RULE_CHANNEL: f64 = 0.1;

/// `got` against `want`, R, G and B in unit scale, three a sample, under
/// the CPU rule: PSNR 40 dB or more and no channel more than 0.1 off. A
/// private copy of `tests/rig_shader.rs`' `rule`, with the PSNR and the
/// worst channel it came to.
fn rule(got: &[f64], want: &[f64]) -> Result<(f64, f64), String> {
    assert_eq!(got.len(), want.len(), "the pictures' sizes");
    let n = got.len() / 3;
    let db = psnr(View::new(n, 1, 3, got), View::new(n, 1, 3, want)).unwrap();
    let worst = got
        .iter()
        .zip(want)
        .map(|(a, b)| sample_diff(*a, *b))
        .fold(0.0, f64::max);
    if db >= RULE_DB && worst <= RULE_CHANNEL {
        Ok((db, worst))
    } else {
        Err(format!(
            "{db:.2} dB, a channel {worst:.4} off: the rule is {RULE_DB} dB and {RULE_CHANNEL}"
        ))
    }
}

/// The valid samples of `got` and `want`, R, G and B one after another,
/// where both strips hold them; `got`'s masks are `want`'s.
fn valid_samples(got: &Strips, want: &Strips) -> (Vec<f64>, Vec<f64>) {
    let (mut ours, mut theirs) = (Vec::new(), Vec::new());
    for (g, w) in got.lenses.iter().zip(&want.lenses) {
        assert_eq!(g.valid, w.valid, "the masks");
        for (n, valid) in g.valid.iter().enumerate() {
            if *valid {
                ours.extend(g.rgb[n]);
                theirs.extend(w.rgb[n]);
            } else {
                assert_eq!(g.rgb[n], [0.0; 3], "sample {n}");
            }
        }
    }
    (ours, theirs)
}

/// The most a valid sample of `got` lies from `want`'s, and the most
/// relative to `want`'s.
fn apart(got: &Strips, want: &Strips) -> (f64, f64) {
    let (ours, theirs) = valid_samples(got, want);
    ours.iter()
        .zip(&theirs)
        .fold((0.0, 0.0), |(most, relative), (g, w)| {
            let off = (g - w).abs();
            (
                most.max(off),
                relative.max(off / w.abs().max(f64::MIN_POSITIVE)),
            )
        })
}

/// Rung 1's pair (far `SeamLines`, 768² a lens) uploaded into two slots
/// of its own, as the viewer's slots hold a frame, by track.
fn slots() -> &'static [GpuFrame; 2] {
    static SLOTS: OnceLock<[GpuFrame; 2]> = OnceLock::new();
    SLOTS.get_or_init(|| {
        let gpu = gpu();
        let mut uploader = Uploader::new(gpu);
        lines().each_ref().map(|frame| {
            let shape = SlotShape::of(frame.layout(), frame.size()).unwrap();
            let slot = GpuFrame::new(gpu, &shape).unwrap();
            uploader.upload(gpu, frame, &slot).unwrap();
            slot
        })
    })
}

/// SlotStrips' strips of rung 1's pair, drawn from slots under its true
/// rig at Tier 1, are `StillRenderer::strips`' of the same pair, rig and
/// spec: the masks are strip_coverage's and strips_of's, and each valid
/// value within 2⁻¹¹ of `StillRenderer::strips`' (one strip pass and one
/// readback, so bit for bit is what the shared steps should give);
/// against strips_of, the CPU reference, unrounded, each valid value
/// holds the rule `gpu_strips_match_strips_of` holds the strip pass to
/// (40 dB, no channel 0.1 off), the f16's 2⁻¹¹ relative being less than
/// the pass and the reference differ by; and the two readings agree
/// within 0.002° on every term. Under Plant::Roll's rig its reading reads
/// the planted roll as the CPU's does. It prints new's, draw's and
/// read's times at 768² on lavapipe. The control: the lenses passed
/// swapped, [b, a], through the check against `StillRenderer::strips`.
#[test]
fn slot_strips_match_the_cpu_strips() {
    let _t = timed("slot_strips_match_the_cpu_strips");
    let gpu = gpu();
    let rig = &x5().rig;
    let [a, b] = slots();
    let began = Instant::now();
    let mut strips = SlotStrips::new(gpu, SPEC).unwrap();
    let new_s = began.elapsed().as_secs_f64();
    let unread = strips.read(gpu);
    assert!(unread.is_err(), "a read before any draw: {unread:?}");
    let began = Instant::now();
    strips.draw(gpu, [a, b], rig).unwrap();
    let draw_s = began.elapsed().as_secs_f64();
    let began = Instant::now();
    let got = strips.read(gpu).unwrap();
    let read_s = began.elapsed().as_secs_f64();
    eprintln!(
        "SlotStrips at 768², Tier 1, on lavapipe: new {:.1} ms, draw {:.1} ms, read {:.1} ms",
        new_s * 1e3,
        draw_s * 1e3,
        read_s * 1e3
    );
    let lenses = lines().each_ref().map(|frame| StillLens {
        frame,
        from: PlaneSource::Bytes,
    });
    let drawn = StillRenderer::new(gpu)
        .strips(gpu, lenses, rig, &SPEC)
        .unwrap();
    let cpu = strips_of(&ready(both(lines())), rig, &SPEC).unwrap();
    let coverage = strip_coverage(rig, &SPEC).unwrap();
    for (b, covered) in coverage.iter().enumerate() {
        assert_eq!((got.lenses[b].width, got.lenses[b].height), SPEC.size());
        assert_eq!(&got.lenses[b].valid, covered, "block {b}'s valid");
        assert_eq!(
            got.lenses[b].valid, cpu.lenses[b].valid,
            "block {b}'s valid"
        );
    }
    let (most, _) = apart(&got, &drawn);
    let (from_cpu, relative) = apart(&got, &cpu);
    let (ours, theirs) = valid_samples(&got, &cpu);
    let (db, worst) = rule(&ours, &theirs).unwrap();
    eprintln!(
        "{} valid samples: {most:e} at most from StillRenderer::strips'; from strips_of's \
         {from_cpu:.5} at most, {relative:.5} relative, {db:.2} dB",
        ours.len() / 3
    );
    holds("against StillRenderer::strips", at_most(most, HALF_ULP));
    assert!(worst <= RULE_CHANNEL);
    let built = Built::planted(far());
    let read_of = |s: &Strips| reading::read(&bin_shifts(s, &SPEC), &SPEC, &built.at(), UNIT);
    let (on_slots, on_cpu) = (read_of(&got), read_of(&cpu));
    let terms_apart = (0..8)
        .map(|i| (on_slots.terms_deg[i] - on_cpu.terms_deg[i]).abs())
        .fold(0.0, f64::max);
    eprintln!(
        "the readings: {}; on strips_of's, {}; {terms_apart:.5}° apart at most",
        on_slots.line(),
        on_cpu.line()
    );
    holds("the readings' terms", at_most(terms_apart, 0.002));
    // The planted roll on SlotStrips' strips.
    let rolled = Built::planted(raised(far(), 2, 0.5));
    strips.draw(gpu, [a, b], &rolled.rig()).unwrap();
    let roll_strips = strips.read(gpu).unwrap();
    let on_roll = reading::read(&bin_shifts(&roll_strips, &SPEC), &SPEC, &rolled.at(), UNIT);
    eprintln!("Plant::Roll on SlotStrips: {}", on_roll.line());
    reads_the_roll(&on_roll).unwrap();
    // Control: the lenses swapped.
    strips.draw(gpu, [b, a], rig).unwrap();
    let swapped = strips.read(gpu).unwrap();
    let (off, _) = apart(&swapped, &drawn);
    must_fail("the lenses passed swapped", at_most(off, HALF_ULP));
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

/// 72 valid bins with information, at φ 2.5° + 5° i as `bin_shifts`
/// places Tier 1's, each shifted `across` and `along` degrees: a reading's
/// input with no strips.
fn shifted(across: f64, along: f64) -> Vec<BinShift> {
    (0..72)
        .map(|i| BinShift {
            phi_deg: 2.5 + 5.0 * f64::from(i),
            across_deg: across,
            along_deg: along,
            info: [[1.0, 0.0], [0.0, 1.0]],
            ncc: 0.99,
            contrast: [0.1; 2],
            log_gain: [0.0; 3],
            valid: true,
        })
        .collect()
}

/// The rms over the bins `keep` keeps of each shift in pixels of
/// `[across, along]` a degree: the tests' own, which the controls give
/// the rules the reading must not take.
fn rms_px(bins: &[BinShift], scale: [f64; 2], keep: impl Fn(&BinShift) -> bool) -> f64 {
    let (mut sum, mut n) = (0.0, 0.0);
    for bin in bins.iter().filter(|b| keep(b)) {
        sum += (bin.across_deg * scale[0]).powi(2) + (bin.along_deg * scale[1]).powi(2);
        n += 1.0;
    }
    (sum / n).sqrt()
}

/// Whether `got` lies within a billionth of `want`, relative: the same
/// sum, written two ways.
fn same_px(got: f64, want: f64) -> Comparison<f64> {
    at_most(((got - want) / want).abs(), 1e-9)
}

/// The misregistration is in the source's pixels: rung 1's camera has
/// 3.4's 3.81 px/° across the seam and 6.0 along at 768² a lens, within
/// 2 %, and both doubled at 1536²; and on the planted roll's reading,
/// whose shifts lie along the seam, misregistration_px is
/// misregistration_strip_px times the source's along scale over the
/// strip's own (its width over 360°), within 2 %. The control: the 768²
/// scales given for the 1536² rig, through the doubling check.
///
/// Both scales, each by itself: bins shifted 0.2° across and nothing
/// along read 0.2° times the source's scale across (and the strip's own,
/// its height over the band's 16°), bins shifted 0.2° along read it times
/// the scale along (and the strip's width over 360°), and bins shifted
/// both ways read the two together, each within a billionth. The
/// control: the scales swapped, the along scale on the across shift,
/// through the across check (at 768² a lens, 1.20 px for 0.76).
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
    let (width, height) = SPEC.size();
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
    // Each scale by itself, and both.
    let built = Built::planted(far());
    let source = source_px_per_deg(&built.rig());
    let strip = [
        f64::from(height) / (2.0 * SPEC.half_band_deg),
        f64::from(width) / 360.0,
    ];
    for (name, across, along) in [
        ("across", 0.2, 0.0),
        ("along", 0.0, 0.2),
        ("both ways", 0.2, 0.1),
    ] {
        let read = reading::read(&shifted(across, along), &SPEC, &built.at(), UNIT);
        let want = |s: [f64; 2]| (across * s[0]).hypot(along * s[1]);
        eprintln!(
            "{across}° across and {along}° along: {:.6} source px rms for {:.6}, {:.6} strip px \
             rms for {:.6}",
            read.misregistration_px,
            want(source),
            read.misregistration_strip_px,
            want(strip)
        );
        holds(
            &format!("{name} in the source's pixels"),
            same_px(read.misregistration_px, want(source)),
        );
        holds(
            &format!("{name} in the strip's pixels"),
            same_px(read.misregistration_strip_px, want(strip)),
        );
    }
    // Control: the scales swapped, through the across check.
    let swapped = rms_px(&shifted(0.2, 0.0), [source[1], source[0]], |_| true);
    eprintln!(
        "0.2° across on the along scale: {swapped:.4} px, for {:.4}",
        0.2 * source[0]
    );
    must_fail(
        "the scales swapped, across",
        same_px(swapped, 0.2 * source[0]),
    );
}

/// `Plant::Truth`'s strips with a quarter of the ring, the columns from φ
/// 90° to 180°, made flat and noisy in both lenses, the noise
/// independent in each, as a sky under coded noise is: its bins there
/// still match at whatever shift the noise favours, so stay valid, but
/// carry no information ([`BinShift::informed`]). Made once a binary.
fn flat_quarter() -> &'static Strips {
    static STRIPS: OnceLock<Strips> = OnceLock::new();
    STRIPS.get_or_init(|| {
        let setup = Plant::Truth.setup();
        let mut strips = strips_of(&ready(setup.frames), &setup.rig, &SPEC).unwrap();
        let (width, height) = SPEC.size();
        let w = width as usize;
        let mut rng = common::Rng(0x9e37_79b9_7f4a_7c15);
        for lens in &mut strips.lenses {
            for y in 0..height as usize {
                for x in w / 4..w / 2 {
                    let unit = (rng.next() >> 11) as f64 / (1u64 << 53) as f64;
                    lens.rgb[y * w + x] = [0.5 + 0.02 * (unit - 0.5); 3];
                }
            }
        }
        strips
    })
}

/// Whether `r`'s line gives its misregistration's count of bins where
/// fewer had information than matched, after the figure ("… px rms on
/// 54 of 66 bins;"), unless the terms, short of rank, give it already,
/// and gives none otherwise.
fn counts_its_bins(r: &Reading, line: &str) -> Result<(), String> {
    let count = format!(" px rms on {} of {} bins;", r.informed_bins, r.valid_bins);
    let [a0, a1, b1, _, _, c0, _, _] = r.terms_deg;
    let owed = r.misregistration_px.is_finite()
        && r.informed_bins < r.valid_bins
        && [a0, a1, b1, c0].iter().all(|t| t.is_finite());
    match (owed, line.contains(&count)) {
        (true, false) => Err(format!("{line:?} doesn't say {count:?}")),
        (false, true) => Err(format!("{line:?} says {count:?}, which isn't owed")),
        _ => Ok(()),
    }
}

/// The misregistration is over the bins with information (M3 plan
/// amendment 5, "a bin's three states": a valid bin with none keeps its
/// shift but counts only in `valid_bins`, `median_ncc` and `log_gain`,
/// and is fitted to by nothing). `Plant::Truth`'s strips with a flat,
/// noisy quarter ([`flat_quarter`]), whose bins there are valid at
/// shifts the noise picks, read 0.5 source px rms or less, and the line
/// says on how many of the valid bins; a reading where every valid bin
/// is informed (the planted roll's) gives no count. The tests'
/// `Seam::of_strips`, 4.2's misregistration between the two lenses'
/// strips, is the same number in the strip's pixels, and holds 4.2's 0.1
/// px. The controls: the rule over every valid bin, which the reading
/// and `Seam::of_strips` took first, through the 0.5 px and the 0.1 px
/// checks, and the line's first form, which gave no count, through the
/// count check.
#[test]
fn misregistration_reads_only_informed_bins() {
    let _t = timed("misregistration_reads_only_informed_bins");
    let setup = Plant::Truth.setup();
    let strips = flat_quarter();
    let bins = bin_shifts(strips, &SPEC);
    let built = Built::planted(far());
    assert_eq!(built.rig(), setup.rig);
    let r = reading::read(&bins, &SPEC, &built.at(), UNIT);
    let uninformed: Vec<String> = bins
        .iter()
        .filter(|b| b.valid && !b.informed())
        .map(|b| {
            format!(
                "φ {:.1}° {:+.3}°/{:+.3}°",
                b.phi_deg, b.across_deg, b.along_deg
            )
        })
        .collect();
    let valid_px = rms_px(&bins, r.source_px_per_deg, |b| b.valid);
    eprintln!(
        "a flat, noisy quarter: {}\n    {} valid bins, {} informed; {:.4} source px rms, {:.4} \
         over every valid bin\n    the valid bins without information, across/along: {}",
        r.line(),
        r.valid_bins,
        r.informed_bins,
        r.misregistration_px,
        valid_px,
        uninformed.join(", ")
    );
    assert!(
        r.informed_bins < r.valid_bins && r.informed_bins >= 36,
        "the quarter leaves {} of {} valid bins informed",
        r.informed_bins,
        r.valid_bins
    );
    holds(
        "over the informed bins, in the source's pixels",
        at_most(r.misregistration_px, 0.5),
    );
    counts_its_bins(&r, &r.line()).unwrap();
    counts_its_bins(roll(), &roll().line()).unwrap();
    // 4.2's misregistration, by the tests' Seam::of_strips.
    let seam = Seam::of_strips(&setup.truth, &setup.rig, strips);
    eprintln!(
        "Seam::of_strips: {:.4} strip px rms; the reading's {:.4}",
        seam.misregistration_px, r.misregistration_strip_px
    );
    holds(
        "Seam::of_strips is the reading's, in the strip's pixels",
        same_px(seam.misregistration_px, r.misregistration_strip_px),
    );
    holds(
        "4.2's misregistration between the strips",
        at_most(seam.misregistration_px, MISREGISTRATION_PX),
    );
    // Controls: every valid bin, and the line's first form.
    must_fail(
        "every valid bin, in the source's pixels",
        at_most(valid_px, 0.5),
    );
    let (width, height) = SPEC.size();
    let strip = [
        f64::from(height) / (2.0 * SPEC.half_band_deg),
        f64::from(width) / 360.0,
    ];
    must_fail(
        "every valid bin, 4.2's misregistration",
        at_most(rms_px(&bins, strip, |b| b.valid), MISREGISTRATION_PX),
    );
    let why = must_fail(
        "the line's first form",
        counts_its_bins(&r, &unguarded_line(&r)),
    );
    eprintln!("the line's first form: {why}");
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
///
/// And the line writes in words what isn't finite: [`NO_SHIFT`] with no
/// valid bin; terms short of rank, which valid bins with no texture give
/// (`BinShift::informed`), as how many had texture and [`TOO_FEW`]; and
/// a misregistration or a step that isn't finite as
/// [`NO_MISREGISTRATION`] and [`NO_STEP`]. Their control is the line's
/// first form, which wrote "NaN". Those valid bins with no texture sit
/// at shifts the noise picked, as such bins do, and with none informed
/// the misregistration isn't measured: NaN, and "misregistration not
/// measured" in the line, which a rule over every valid bin fails.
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
    // The line, in words.
    assert_eq!(empty.line(), NO_SHIFT);
    in_words(&empty, &empty.line()).unwrap();
    // Valid bins with no texture, each at a shift the noise picked: the
    // fit is short of rank, every term NaN, and with no bin informed the
    // misregistration isn't measured either.
    let flat: Vec<BinShift> = (0..72)
        .map(|i| BinShift {
            phi_deg: 2.5 + 5.0 * f64::from(i),
            across_deg: if i % 2 == 0 { 1.5 } else { -0.75 },
            along_deg: if i % 3 == 0 { -2.0 } else { 0.5 },
            info: [[0.0; 2]; 2],
            ncc: 0.9,
            contrast: [0.0; 2],
            log_gain: [0.0; 3],
            valid: true,
        })
        .collect();
    let short = reading::read(&flat, &SPEC, &built.at(), UNIT);
    eprintln!(
        "valid bins with no texture: {}; {:?}",
        short.line(),
        short.hint_line()
    );
    assert_eq!((short.valid_bins, short.informed_bins), (72, 0));
    assert!(short.terms_deg.iter().all(|t| t.is_nan()) && short.dominant.is_none());
    assert!(
        short.misregistration_px.is_nan() && short.misregistration_strip_px.is_nan(),
        "no bin informed: {} source px, {} strip px",
        short.misregistration_px,
        short.misregistration_strip_px
    );
    assert_eq!(
        short.line(),
        format!(
            "{NO_MISREGISTRATION}; 0 of 72 bins had texture, {TOO_FEW}; photometric step +0.0 EV"
        )
    );
    written_as(&serde_json::to_value(&short).unwrap(), &Floats::of(&short)).unwrap();
    in_words(&short, &short.line()).unwrap();
    // A misregistration and a step that aren't finite.
    let mut unmeasured = roll().clone();
    unmeasured.misregistration_px = f64::NAN;
    unmeasured.step_ev_luma = f64::NAN;
    eprintln!("no scale, no step: {}", unmeasured.line());
    in_words(&unmeasured, &unmeasured.line()).unwrap();
    // Controls: the line's first form.
    for (name, r) in [("short of rank", &short), ("unmeasured", &unmeasured)] {
        let why = must_fail(
            &format!("the unguarded line {name}"),
            in_words(r, &unguarded_line(r)),
        );
        assert!(why.contains("NaN"), "{why}");
        eprintln!("unguarded, {name}: {why}");
    }
}

// sector_q on the near fixtures.

/// How many frames of a near fixture `sector_q` reads: frames 0 to 2 of
/// its 8, a tenth of a second of one time's neighbourhood at 29.97. The
/// rig is at rest and the scene still, so every frame's planes are the
/// first's: the frames time a frame, and add no bin.
const NEAR_FRAMES: u32 = 3;

/// 22.1's bound on Estimate distance's q at 1.5 m, in m⁻¹.
const NEAR_Q_BOUND: f64 = 0.05;

/// The stitch distance the near fixtures' rigs are built at, in m⁻¹
/// (5 m): neither scene's, so that a fit that kept to the rig's q
/// would miss both.
const RIG_Q_PER_M: f64 = 0.2;

/// The seam's φ, in degrees from φ = 0 in the rig frame, that a quarter
/// of the ring keeps: 6 of the 24 sectors.
const QUARTER_DEG: [f64; 2] = [0.0, 90.0];

/// A near fixture as `sector_q` reads it: the rig its project builds
/// (`sphere_rig` of its calibration and planted conventions, at front
/// track 0 and 2 × 768²) under its truth's tune with the stitch distance
/// at [`RIG_Q_PER_M`], and each frame's pictures by track: each lens's
/// planes as `InsvSpec::planes` gives them, what its lossless file
/// decodes to, so nothing is coded or decoded, each made a frame by
/// `lens_frame`.
struct Near {
    rig: Rig,
    frames: Vec<[Frame; 2]>,
    /// The seconds the pictures took, rendered once a lens.
    render_s: f64,
}

fn near(radius_m: f64) -> Near {
    let began = Instant::now();
    let spec = near_spec(radius_m);
    let tune = Tune {
        q_per_m: RIG_Q_PER_M,
        ..truth_tune(&spec)
    };
    let rig = sphere_rig(&x5_like(), &spec.calib, &tune, FRONT_TRACK, SIDES).unwrap();
    let frames = (0..NEAR_FRAMES)
        .map(|k| [0, 1].map(|track| lens_frame(&spec.planes(track, k).unwrap(), SIDES[track])))
        .collect();
    Near {
        rig,
        frames,
        render_s: began.elapsed().as_secs_f64(),
    }
}

/// The 1.5 m fixture, made once a binary.
fn near_1_5() -> &'static Near {
    static NEAR: OnceLock<Near> = OnceLock::new();
    NEAR.get_or_init(|| near(1.5))
}

/// What `sector_q` gave, and its seconds a frame.
type Sectors = (Result<Distance, DistanceError>, f64);

/// What `sector_q` reads of `frames` under `rig`.
fn input_of(rig: &Rig, frames: &[[Frame; 2]]) -> DistanceInput {
    DistanceInput {
        rig: *rig,
        frames: frames
            .iter()
            .zip(0..)
            .map(|(pair, index)| FramePair {
                index,
                lenses: pair.clone().map(|f| Box::new(f) as Box<dyn VideoPlanes>),
                next: None,
            })
            .collect(),
    }
}

/// `sector_q` on `frames` under `rig`, never stopped.
fn distance_of(rig: &Rig, frames: &[[Frame; 2]]) -> Sectors {
    let input = input_of(rig, frames);
    let began = Instant::now();
    let got = sector_q(&input, &|| false);
    (got, began.elapsed().as_secs_f64() / frames.len() as f64)
}

/// The whole ring at 1.5 m, measured once a binary.
fn whole_1_5() -> &'static Sectors {
    static WHOLE: OnceLock<Sectors> = OnceLock::new();
    WHOLE.get_or_init(|| {
        let near = near_1_5();
        distance_of(&near.rig, &near.frames)
    })
}

fn shown(name: &str, (got, frame_s): &Sectors) {
    match got {
        Ok(d) => {
            let (w, h) = d.spec.size();
            eprintln!(
                "{name}: q {:.4} m⁻¹ (1/q {:.3} m) on {} of the {SECTORS} sectors, {} frames, \
                 {frame_s:.3} s a frame on {w}x{h} strips at {:.2} px/°",
                d.q_per_m,
                1.0 / d.q_per_m,
                d.measured,
                d.frames,
                d.spec.px_per_deg,
            );
            let each: Vec<String> = d.sectors.iter().map(|q| format!("{q:.4}")).collect();
            eprintln!("  each sector's q from φ = 0, in m⁻¹: {}", each.join(" "));
        }
        Err(e) => eprintln!("{name}: refused, {e}; {frame_s:.3} s a frame"),
    }
}

/// Whether `got` found the 1.5 m wall: its q within [`NEAR_Q_BOUND`] of
/// 1/1.5 on at least [`MIN_SECTORS`] sectors.
fn finds_1_5(got: &Result<Distance, DistanceError>) -> Result<(), String> {
    let d = got.as_ref().map_err(|e| format!("refused: {e}"))?;
    let off = (d.q_per_m - 1.0 / 1.5).abs();
    if off <= NEAR_Q_BOUND && d.measured >= MIN_SECTORS {
        Ok(())
    } else {
        Err(format!(
            "q {:.4} m⁻¹, {off:.4} from 1/1.5, on {} sectors",
            d.q_per_m, d.measured
        ))
    }
}

/// Estimate distance's fit on the 1.5 m fixture (M3 plan 13.4, 22.1):
/// [`NEAR_FRAMES`] frames of `near_spec(1.5)` under its rig at 5 m find
/// q within 0.05 m⁻¹ of 1/1.5 on at least `MIN_SECTORS` sectors.
/// Control: the same at 3.0 m, q 0.333, through the 1.5 m check.
#[test]
fn sector_q_finds_a_wall_at_1_5_m() {
    let _t = timed("sector_q_finds_a_wall_at_1_5_m");
    let whole = whole_1_5();
    eprintln!(
        "the 1.5 m pictures: {:.3} s, rendered once a lens",
        near_1_5().render_s
    );
    shown("1.5 m", whole);
    finds_1_5(&whole.0).unwrap();
    // Control: a wall twice as far.
    let near_3 = near(3.0);
    let far = distance_of(&near_3.rig, &near_3.frames);
    eprintln!(
        "the 3.0 m pictures: {:.3} s, rendered once a lens",
        near_3.render_s
    );
    shown("3.0 m", &far);
    let why = must_fail("the 3.0 m wall", finds_1_5(&far.0));
    eprintln!("the 3.0 m wall through the 1.5 m check: {why}");
}

/// `frames`' pictures blanked to grey, codes 128, wherever their pixel's
/// direction under `rig`, from its lens's own centre (`Rig::unproject`),
/// lies outside [`QUARTER_DEG`] of φ, and where it has none: each chroma
/// sample by the direction at its centre.
fn quarter_of(rig: &Rig, frames: &[[Frame; 2]]) -> Vec<[Frame; 2]> {
    let keeps: [Vec<Vec<bool>>; 2] = [0, 1].map(|track| {
        let b = usize::from(rig.lenses[0].track != track);
        frames[0][track]
            .planes
            .iter()
            .enumerate()
            .map(|(i, (_, _, (w, h)))| {
                let sub = if i == 0 { 1.0 } else { 2.0 };
                (0..*h)
                    .flat_map(|y| (0..*w).map(move |x| (x, y)))
                    .map(|(x, y)| {
                        let px = DVec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5) * sub;
                        rig.unproject(b, px).is_some_and(|d| {
                            let phi = d.y.atan2(d.x).to_degrees().rem_euclid(360.0);
                            (QUARTER_DEG[0]..QUARTER_DEG[1]).contains(&phi)
                        })
                    })
                    .collect()
            })
            .collect()
    });
    frames
        .iter()
        .map(|pair| {
            let mut pair = pair.clone();
            for (frame, keeps) in pair.iter_mut().zip(&keeps) {
                for ((bytes, stride, (w, _)), keep) in frame.planes.iter_mut().zip(keeps) {
                    for (i, kept) in keep.iter().enumerate() {
                        if !kept {
                            let (x, y) = (i % *w as usize, i / *w as usize);
                            bytes[y * *stride + x] = 128;
                        }
                    }
                }
            }
            pair
        })
        .collect()
}

/// Whether `got` is the refusal of too few sectors: fewer measured than
/// [`MIN_SECTORS`], which it needs, in its words: the types commit's,
/// and since M3.13's fix round (the review's T1) both causes, the reach
/// about the rig's q at [`RIG_Q_PER_M`] and too little texture.
fn refuses(got: &Result<Distance, DistanceError>) -> Result<(usize, usize), String> {
    match got {
        Err(
            e @ DistanceError::TooFewSectors {
                measured,
                need,
                from,
            },
        ) => {
            let words = format!(
                "only {measured} of the seam's {SECTORS} sectors measured a distance, and {need} \
                 are needed: the others' bins matched nothing within this estimate's reach of \
                 the q {RIG_Q_PER_M:.3}/m set now (about ±{REACH_PER_M:.0}/m), or had too little \
                 texture"
            );
            if *from != RIG_Q_PER_M {
                return Err(format!(
                    "refused from q {from}, not the rig's {RIG_Q_PER_M}"
                ));
            }
            if *need == MIN_SECTORS && *measured < *need && e.to_string() == words {
                Ok((*measured, *need))
            } else {
                Err(format!("refused as {e:?}: {e}"))
            }
        }
        Err(e) => Err(format!("refused otherwise: {e}")),
        Ok(d) => Err(format!(
            "gave q {:.4} m⁻¹ on {} sectors",
            d.q_per_m, d.measured
        )),
    }
}

/// Too few sectors (M3 plan 13.4): the 1.5 m fixture's frames with each
/// lens's picture blanked outside a quarter turn of the seam's φ, 0° to
/// 90° in the frame of the rig `sector_q` reads, measure 6 of the 24
/// sectors at most, and `sector_q` refuses with both counts. Control:
/// the whole ring through the refusal check.
#[test]
fn sector_q_refuses_too_few_sectors() {
    let _t = timed("sector_q_refuses_too_few_sectors");
    let near = near_1_5();
    let quarter = distance_of(&near.rig, &quarter_of(&near.rig, &near.frames));
    shown("a quarter of the ring", &quarter);
    let (measured, need) = refuses(&quarter.0).unwrap();
    eprintln!("refused: {measured} sectors measured, {need} needed");
    // Control: the whole ring.
    let why = must_fail("the whole ring", refuses(&whole_1_5().0));
    eprintln!("the whole ring through the refusal check: {why}");
}

// Estimate distance's reach, rounds and bound (M3.13's fix round of
// 2026-12-02, lane A: the review's T1, T6 and T7).

/// The grid's scenes by their radius in metres, the far one first: q 0,
/// 0.667, 1.0, 2.0, 2.778 and 3.34 m⁻¹.
///
/// The review's T1 asked for 0.2, 1.5 and 3.0 m⁻¹ too, and for rig q
/// 3.34 beside [`GRID_RIG_Q`]'s. The whole grid of 54 cells, run once
/// in this binary when these tests were written, took 22.9 s of the
/// binary's 23.0 s against the fine-tune tests' [`BUDGET_S`] (19.6 has
/// no row for them), so it was cut to the 30 cells kept: on that run
/// each row and column cut gave what one kept gives, cell for cell (0.2
/// as 0; 1.5 as 2.0; 3.0 as 3.34; rig q 3.34 as 3.0), its 31 answers
/// right and its 23 refusals the same, and the fit as it was answered
/// 9 cells wrongly, 6 of them in the cells kept.
const GRID_RADII_M: [f64; 6] = [f64::INFINITY, 1.5, 1.0, 0.5, 0.36, 1.0 / 3.34];

/// The rig q in m⁻¹ the grid presses from: far to the fit's nearest.
const GRID_RIG_Q: [f64; 5] = [0.0, 0.5, 1.0, 2.0, 3.0];

/// The radii in metres the other reach tests read beside the grid's.
const OTHER_RADII_M: [f64; 2] = [0.4, 0.31];

/// The fit as it was at 2b9c23b: one unwrap at the rig's q, each
/// sector's q against the far field, its median taken whatever it is.
const ONE_FROM_FAR: DistanceTest = DistanceTest {
    one_pass_from_far: true,
    one_pass: false,
    no_floor: false,
};

/// One unwrap at the rig's q, its sectors about it, its median taken
/// whatever it is.
const ONE_ABOUT: DistanceTest = DistanceTest {
    one_pass_from_far: false,
    one_pass: true,
    no_floor: false,
};

/// The rounds, with an answer taken once it settles, whatever residual
/// it leaves.
const NO_FLOOR: DistanceTest = DistanceTest {
    one_pass_from_far: false,
    one_pass: false,
    no_floor: true,
};

/// A still scene's one frame, by track, as [`Near`]'s are made: rung 3's
/// far file for an infinite radius, else `near_spec`'s. One frame, since
/// the scene is still and a second adds no bin.
struct Still {
    spec: InsvSpec,
    frames: Vec<[Frame; 2]>,
}

/// The still at `radius_m`, one of [`GRID_RADII_M`] or
/// [`OTHER_RADII_M`], rendered once a binary.
fn still(radius_m: f64) -> &'static Still {
    static STILLS: [OnceLock<Still>; 8] = [const { OnceLock::new() }; 8];
    let i = GRID_RADII_M
        .iter()
        .chain(&OTHER_RADII_M)
        .position(|r| *r == radius_m)
        .unwrap_or_else(|| panic!("no still at {radius_m} m"));
    STILLS[i].get_or_init(|| {
        let spec = if radius_m.is_finite() {
            near_spec(radius_m)
        } else {
            InsvSpec::rung3()
        };
        let frames =
            vec![[0, 1].map(|track| lens_frame(&spec.planes(track, 0).unwrap(), SIDES[track]))];
        Still { spec, frames }
    })
}

/// `sector_q` under `test` on the still at `radius_m`, from its rig
/// ([`near`]'s) with the stitch distance at `rig_q` m⁻¹.
fn pressed(radius_m: f64, rig_q: f64, test: DistanceTest) -> Result<Distance, DistanceError> {
    pressed_turned(radius_m, rig_q, 0.0, test)
}

/// [`pressed`] with lens B's (block 1's) roll in the rig's tune raised by
/// `roll_deg` from its truth.
fn pressed_turned(
    radius_m: f64,
    rig_q: f64,
    roll_deg: f64,
    test: DistanceTest,
) -> Result<Distance, DistanceError> {
    let s = still(radius_m);
    let mut tune = Tune {
        q_per_m: rig_q,
        ..truth_tune(&s.spec)
    };
    tune.lenses[1].ypr_deg[2] += roll_deg;
    let rig = sphere_rig(&x5_like(), &s.spec.calib, &tune, FRONT_TRACK, SIDES).unwrap();
    sector_q_with(&input_of(&rig, &s.frames), &|| false, test)
}

/// What a press gave, in a line.
fn said(got: &Result<Distance, DistanceError>) -> String {
    match got {
        Ok(d) => format!(
            "q {:.4} m⁻¹{} on {} sectors, {:.3} px left, unwrapped at {:.3?}",
            d.q_per_m,
            if d.at_bound { " (at the bound)" } else { "" },
            d.measured,
            d.residual_px,
            d.unwrapped_at
        ),
        Err(DistanceError::PastReach { unwrapped_at, .. }) => {
            format!("refused past the reach, unwrapped at {unwrapped_at:.3?}")
        }
        Err(e) => format!("refused: {e}"),
    }
}

/// Whether `got` gives `truth` m⁻¹ within [`NEAR_Q_BOUND`] or refuses as
/// `sector_q` refuses (past its reach, or too few sectors), never another
/// answer. An answer at the fit's bound, [`Q_BOUNDS`]' 3, must say so
/// (`at_bound`), and gives a scene at or past it; one under it must not.
/// The answer's q, or `None` for a refusal.
fn truth_or_refusal(
    truth: f64,
    got: &Result<Distance, DistanceError>,
) -> Result<Option<f64>, String> {
    match got {
        Err(DistanceError::PastReach { .. } | DistanceError::TooFewSectors { .. }) => Ok(None),
        Err(e) => Err(format!("failed: {e}")),
        Ok(d) => {
            let right = if d.q_per_m == Q_BOUNDS[1] {
                d.at_bound && truth >= Q_BOUNDS[1] - NEAR_Q_BOUND
            } else {
                !d.at_bound && (d.q_per_m - truth).abs() <= NEAR_Q_BOUND
            };
            if right {
                Ok(Some(d.q_per_m))
            } else {
                Err(format!("{} for a scene at q {truth:.4} m⁻¹", said(got)))
            }
        }
    }
}

/// Whether `got` gives `truth` m⁻¹ as [`truth_or_refusal`] takes it,
/// and refuses nothing.
fn finds(truth: f64, got: &Result<Distance, DistanceError>) -> Result<f64, String> {
    truth_or_refusal(truth, got)?.ok_or_else(|| said(got))
}

/// Whether `got` refuses past the reach in its words: they name the q
/// set now, `from`, and the reach, say what to do, and say nothing of the
/// footage (its sectors or texture).
fn past_reach(from: f64, got: &Result<Distance, DistanceError>) -> Result<(), String> {
    let Err(e @ DistanceError::PastReach { from: was, .. }) = got else {
        return Err(said(got));
    };
    let words = e.to_string();
    let wanted = [
        format!("the q {from:.3}/m set now"),
        format!("about ±{REACH_PER_M:.0}/m"),
        "set the distance by hand".to_owned(),
        "press again".to_owned(),
    ];
    let missing: Vec<&String> = wanted.iter().filter(|w| !words.contains(*w)).collect();
    if *was != from || !missing.is_empty() {
        return Err(format!("from q {was}, without {missing:?}: {words}"));
    }
    if ["sector", "texture", "footage"]
        .iter()
        .any(|w| words.contains(w))
    {
        return Err(format!("blames the footage: {words}"));
    }
    Ok(())
}

/// Estimate distance from a rig q above 1.72 m⁻¹ (the review's T1): the
/// 0.5 m scene from rig q 2.0 finds 2.0 within [`NEAR_Q_BOUND`], and the
/// 1.5 m scene from 2.0 finds 1/1.5 or refuses, never one unwrap's 1.739.
/// Controls: the fit as it was ([`ONE_FROM_FAR`]), whose far field from
/// q 2.0 lies past the search, so that it measured none of the 24
/// sectors at 0.5 m; and one unwrap about the rig's q ([`ONE_ABOUT`]),
/// which reads the checker's alias at 1.5 m.
#[test]
fn estimate_distance_reaches_from_a_near_rig_q() {
    let _t = timed("estimate_distance_reaches_from_a_near_rig_q");
    let got = pressed(0.5, 2.0, DistanceTest::default());
    eprintln!("0.5 m from q 2.0: {}", said(&got));
    finds(2.0, &got).unwrap();
    let why = must_fail(
        "0.5 m from q 2.0, one unwrap against the far field",
        finds(2.0, &pressed(0.5, 2.0, ONE_FROM_FAR)),
    );
    eprintln!("0.5 m from q 2.0, one unwrap against the far field: {why}");
    let got = pressed(1.5, 2.0, DistanceTest::default());
    eprintln!("1.5 m from q 2.0: {}", said(&got));
    truth_or_refusal(1.0 / 1.5, &got).unwrap();
    let why = must_fail(
        "1.5 m from q 2.0, one unwrap about it",
        truth_or_refusal(1.0 / 1.5, &pressed(1.5, 2.0, ONE_ABOUT)),
    );
    eprintln!("1.5 m from q 2.0, one unwrap about it: {why}");
}

/// Scenes nearer than one unwrap reaches (the review's T6, and T1's
/// 0.36 m): the 0.5 m scene from rig q 0, the 0.4 m one from 0.5 and the
/// 0.36 m one from 0.5 each give their q within [`NEAR_Q_BOUND`] or
/// refuse past the reach in its own words. Controls: the fit as it was
/// ([`ONE_FROM_FAR`]) gives each a wrong q, all 24 sectors counted; and
/// rounds that take an answer once it settles, whatever it leaves
/// ([`NO_FLOOR`]), take the 0.36 m scene's 2.21.
#[test]
fn estimate_distance_never_answers_past_its_reach() {
    let _t = timed("estimate_distance_never_answers_past_its_reach");
    for (radius_m, from) in [(0.5, 0.0), (0.4, 0.5), (0.36, 0.5)] {
        let truth = 1.0 / radius_m;
        let got = pressed(radius_m, from, DistanceTest::default());
        eprintln!("{radius_m} m from q {from}: {}", said(&got));
        if truth_or_refusal(truth, &got).unwrap().is_none() {
            past_reach(from, &got).unwrap();
        }
        let why = must_fail(
            &format!("{radius_m} m from q {from}, one unwrap against the far field"),
            truth_or_refusal(truth, &pressed(radius_m, from, ONE_FROM_FAR)),
        );
        eprintln!("{radius_m} m from q {from}, one unwrap against the far field: {why}");
    }
    let why = must_fail(
        "0.36 m from q 0.5, settled whatever it leaves",
        truth_or_refusal(1.0 / 0.36, &pressed(0.36, 0.5, NO_FLOOR)),
    );
    eprintln!("0.36 m from q 0.5, settled whatever it leaves: {why}");
}

/// Whether `got` is the fit's nearest, said so: [`Q_BOUNDS`]' 3 m⁻¹ on
/// all [`SECTORS`] sectors with `at_bound` set.
fn at_the_bound(got: &Result<Distance, DistanceError>) -> Result<(), String> {
    match got {
        Ok(d) if d.q_per_m == Q_BOUNDS[1] && d.at_bound && d.measured == SECTORS => Ok(()),
        _ => Err(said(got)),
    }
}

/// Estimate distance at its bound (the review's T7): the 0.31 m scene
/// (q 3.226) from rig q 1.6 gives [`Q_BOUNDS`]' 3 on all 24 sectors and
/// says it is the fit's nearest. Control: the 1.5 m scene from 1.6, which
/// isn't at it.
#[test]
fn estimate_distance_says_when_it_is_at_its_bound() {
    let _t = timed("estimate_distance_says_when_it_is_at_its_bound");
    let got = pressed(0.31, 1.6, DistanceTest::default());
    eprintln!("0.31 m from q 1.6: {}", said(&got));
    at_the_bound(&got).unwrap();
    let near = pressed(1.5, 1.6, DistanceTest::default());
    eprintln!("1.5 m from q 1.6: {}", said(&near));
    let why = must_fail("the 1.5 m scene", at_the_bound(&near));
    eprintln!("the 1.5 m scene through the bound's check: {why}");
}

/// Lens B's roll in degrees that the turned press puts in the rig's tune:
/// four times the most the 1.5 m scene was answered under from q 0.2,
/// 0.05°, whose residual along the seam left 1.495 px against
/// `judge::FLOOR_PX`' 1.5 (0.06° left 1.789 px and was refused).
const TURNED_ROLL_DEG: f64 = 0.2;

/// What a refusal says of a turn of lens B, the other cause of a seam no
/// distance lines up: that Measure seam names it, and the Alt-drag that
/// takes it out.
const TURN_WORDS: [&str; 3] = ["Measure seam", "a turn of lens B", "Alt-drag lens B"];

/// PastReach's words as 515c56b wrote them from q 0.2, which named the
/// distance alone: the control of [`names_the_turn`].
const REACH_WORDS_515C56B: &str = "no distance found within this estimate's reach of the q \
    0.200/m set now (about ±1/m): set the distance by hand, with Shift+Alt-drag or the Distance \
    field, until the seam nearly lines up, and press again";

/// Whether `words` name a turn of lens B and what to do about it, in
/// [`TURN_WORDS`].
fn names_the_turn(words: &str) -> Result<(), String> {
    let missing: Vec<&str> = TURN_WORDS
        .into_iter()
        .filter(|w| !words.contains(w))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("without {missing:?}: {words}"))
    }
}

/// Whether `got` gives `truth` m⁻¹ as [`truth_or_refusal`] takes it, or
/// refuses past the reach in words that name a turn of lens B
/// ([`names_the_turn`]). The answer's q, or `None` for the refusal.
fn truth_or_the_turn(
    truth: f64,
    got: &Result<Distance, DistanceError>,
) -> Result<Option<f64>, String> {
    match got {
        Ok(_) => truth_or_refusal(truth, got),
        Err(e @ DistanceError::PastReach { .. }) => names_the_turn(&e.to_string()).map(|()| None),
        Err(e) => Err(format!("refused otherwise: {e}")),
    }
}

/// A seam with a turn no distance explains (the distance review of
/// M3.13's fix round, 2026-12-02): the 1.5 m scene pressed from q 0.2
/// with lens B rolled [`TURNED_ROLL_DEG`] from its truth in the rig's
/// tune gives 1/1.5 within [`NEAR_Q_BOUND`], or refuses past the reach in
/// words that name the turn of lens B and what to do about it beside the
/// reach's own ([`past_reach`]). It prints what rounds that take an
/// answer whatever it leaves ([`NO_FLOOR`]) give: the right q, the roll
/// left along the seam. Control: PastReach's words as 515c56b wrote
/// them, which named the distance alone.
#[test]
fn estimate_distance_names_a_turn_no_distance_explains() {
    let _t = timed("estimate_distance_names_a_turn_no_distance_explains");
    let truth = 1.0 / 1.5;
    let got = pressed_turned(1.5, RIG_Q_PER_M, TURNED_ROLL_DEG, DistanceTest::default());
    eprintln!(
        "1.5 m from q {RIG_Q_PER_M}, lens B rolled {TURNED_ROLL_DEG}°: {}",
        said(&got)
    );
    if truth_or_the_turn(truth, &got).unwrap().is_none() {
        past_reach(RIG_Q_PER_M, &got).unwrap();
    }
    let free = pressed_turned(1.5, RIG_Q_PER_M, TURNED_ROLL_DEG, NO_FLOOR);
    eprintln!("the same, settled whatever it leaves: {}", said(&free));
    let why = must_fail("515c56b's words", names_the_turn(REACH_WORDS_515C56B));
    eprintln!("515c56b's words: {why}");
}

/// A grid's presses: each scene's radius, the rig's q and what it gave.
type Cells = Vec<(f64, f64, Result<Distance, DistanceError>)>;

/// Whether every cell of `cells` gives its scene's q or refuses
/// ([`truth_or_refusal`]): how many answered and how many refused, or
/// every cell that gave another answer.
fn every_cell(cells: &Cells) -> Result<(usize, usize), String> {
    let (mut answered, mut refused, mut wrong) = (0, 0, Vec::new());
    for (radius_m, rig_q, got) in cells {
        match truth_or_refusal(1.0 / radius_m, got) {
            Ok(Some(_)) => answered += 1,
            Ok(None) => refused += 1,
            Err(why) => wrong.push(format!("{radius_m:.3} m from q {rig_q}: {why}")),
        }
    }
    if wrong.is_empty() {
        Ok((answered, refused))
    } else {
        Err(format!("{} cells: {}", wrong.len(), wrong.join("; ")))
    }
}

/// Estimate distance's rule across its range (the review's T1 and T6):
/// each of [`GRID_RADII_M`]'s scenes from each of [`GRID_RIG_Q`] gives
/// its q within [`NEAR_Q_BOUND`] (at the bound, 3 with `at_bound` for a
/// scene at or past it) or refuses, never another answer. Control: the
/// fit as it was ([`ONE_FROM_FAR`]) on the same grid, which answers
/// wrongly. Each scene renders and presses on a thread of its own.
#[test]
fn estimate_distance_gives_the_truth_or_refuses() {
    let _t = timed("estimate_distance_gives_the_truth_or_refuses");
    let began = Instant::now();
    let (now, was): (Cells, Cells) = std::thread::scope(|s| {
        let rows: Vec<_> = GRID_RADII_M
            .iter()
            .map(|&radius_m| {
                s.spawn(move || {
                    let mut row = (Vec::new(), Vec::new());
                    for rig_q in GRID_RIG_Q {
                        let press = |test| (radius_m, rig_q, pressed(radius_m, rig_q, test));
                        row.0.push(press(DistanceTest::default()));
                        row.1.push(press(ONE_FROM_FAR));
                    }
                    row
                })
            })
            .collect();
        rows.into_iter().map(|row| row.join().unwrap()).fold(
            (Vec::new(), Vec::new()),
            |(mut now, mut was), row| {
                now.extend(row.0);
                was.extend(row.1);
                (now, was)
            },
        )
    });
    for ((radius_m, rig_q, got), (_, _, then)) in now.iter().zip(&was) {
        eprintln!(
            "q {:.3} m⁻¹ from q {rig_q}: {}; as it was, {}",
            1.0 / radius_m,
            said(got),
            said(then)
        );
    }
    let (answered, refused) = every_cell(&now).unwrap();
    eprintln!(
        "the grid: {answered} cells answered and {refused} refused of {}, in {:.3} s",
        now.len(),
        began.elapsed().as_secs_f64()
    );
    let why = must_fail("one unwrap against the far field", every_cell(&was));
    eprintln!("one unwrap against the far field: {why}");
}
