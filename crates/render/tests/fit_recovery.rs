//! 8.5's recovery (M3 plan 8.5): the fit, on coded files of the X5-like
//! rig with camera-like noise, gives back the geometry planted in them,
//! and each expected verdict is a `must_fail` control on its rule.
//!
//! Budget (M3 plan 4.1 rule 5, 19.6): 15 s, which the test prints its
//! time against, with what each clip and each fit took of it. In the dev
//! profile it takes some 85 s, 54 s of it the five fits' strips and 30 s
//! their predicted fields: over its budget, as the slice note says, with
//! no check cut to fit.
//!
//! Its binary is in the heavy set, whole (`xtask/src/heavy.rs`, Pat's
//! choice of 2026-12-01): `cargo xtask check` leaves it out and says so,
//! and `cargo xtask check --merge`, run before every push to main, `cargo
//! xtask fit-matrix` and `cargo xtask heavy` run it. Plain `cargo test`
//! runs it as it runs any other test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::time::Instant;

use common::fit::{self as planted, Clip, Neighbours, Truth};
use spherecut_render::seam::fit::gross::{self, Lumas, Plan};
use spherecut_render::seam::fit::judge::median_q;
use spherecut_render::seam::fit::{
    self, Answer, Candidates, Entry, FitOptions, FitReport, FitTest, Kind, Knobs, Outcome,
    QuestionId, Rules,
};
use spherecut_render::seam::predict::SceneDepth;
use spherecut_sphere::rig::{CanvasMap, Extrinsics, Geometry, Status};
use spherecut_synth::lens::CalibTruth;
use spherecut_testkit::control::must_fail;

/// The recovery's budget, in seconds (19.6).
const BUDGET_S: f64 = 15.0;

/// A test's clock, which prints as the test ends how long it took.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        eprintln!(
            "{}: {:.3} s, of the recovery's {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// The seeds of the two planted geometries, and of their files' noise:
/// the open clip's [`NOISE`], and the near clip's [`NOISE_STEP`] on. A
/// file's lenses take its seed and the seed + 2, and its LRV the seed +
/// 4 (synth's `InsvSpec::noise`), and seeds that differ in their lowest
/// bit alone give the same noise (`add_noise` sets it), so the near
/// clip's seed one on shared the open clip's noise.
const OPEN_SEED: u64 = 1;
const NEAR_SEED: u64 = 2;
const NOISE: u64 = 40;
const NOISE_STEP: u64 = 8;

/// How far the yaw case moves lens 1's stored yaw, in degrees. 8.5 asks
/// for a truth no candidate predicts within 0.3°. Half a degree either
/// way doesn't give one on this calibration: the space's conventions
/// read its stored angles (0.3, −0.2, 90.5) and (−0.25, 0.35, 89.3) some
/// 0.15° from a truth so moved. At −1° the nearest of the space is
/// 0.47° off, and of the 30 given 0.99°.
const YAW_DEG: f64 = -1.0;

/// The test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// One fit of a clip, and its wall time.
fn fitted(
    stored: &CalibTruth,
    clip: &Clip,
    given: &[Geometry],
    opts: &FitOptions,
) -> (FitReport, f64) {
    let began = Instant::now();
    let input = planted::input(stored, Candidates::Given(given.to_vec()));
    let report = fit::fit_on(&input, clip, opts, &Knobs::default()).unwrap();
    (report, began.elapsed().as_secs_f64())
}

/// The rules as the takes are judged, and as stand-in clips are.
fn rules(provisional: bool) -> Rules {
    Rules {
        provisional,
        evidence: "tests/fit_recovery.rs".to_owned(),
        tripod_height_m: Some(planted::TRIPOD_M),
        clear_to_10m: Some(true),
        // The planted scale is the one the fit holds: Q4 is settled
        // wherever the clips aren't stand-ins.
        scale_settled: !provisional,
    }
}

/// The entry of a clip that stands for its own second scene: condition
/// 4 is the fit matrix's, with its two headings.
fn entry(report: &FitReport, provisional: bool) -> Entry {
    fit::verdict(report, Some(report), &rules(provisional))
}

/// Whether the verdict's rule on `id` came out as `outcome`.
fn says(entry: &Entry, id: QuestionId, outcome: Outcome) -> Result<(), String> {
    let fired = entry.fired.iter().find(|fired| fired.question == id);
    match fired {
        Some(fired) if fired.outcome == outcome => Ok(()),
        Some(fired) => Err(format!("{id:?} is {:?}: {}", fired.outcome, fired.text)),
        None => Err(format!("{id:?} didn't speak")),
    }
}

/// The yawed case's entry: the rotation fitted (`Extrinsics::Fitted`),
/// the entry `Status::Fitted`, and Q6 redirected to it.
fn fitted_rotation(entry: &Entry) -> Result<(), String> {
    if !matches!(entry.geometry.extrinsics, Extrinsics::Fitted { .. }) {
        return Err(format!(
            "the extrinsics are {:?}",
            entry.geometry.extrinsics
        ));
    }
    if entry.geometry.status != Status::Fitted {
        return Err(format!("the entry is {:?}", entry.geometry.status));
    }
    says(entry, QuestionId::Q6, Outcome::Redirect)
}

/// Whether two geometries are one candidate: one binding, composition
/// and turn axis.
fn same(a: &Geometry, b: &Geometry) -> bool {
    (a.binding, a.extrinsics, a.turn) == (b.binding, b.extrinsics, b.turn)
}

/// Whether `geo` is of the class the report's Q6 ranks first.
fn in_best_class(report: &FitReport, geo: &Geometry) -> bool {
    let best = match report.question(QuestionId::Q6).and_then(|q| q.best) {
        Some(Answer::Class(class)) => report.classes.get(class),
        _ => None,
    };
    best.is_some_and(|class| class.members.iter().any(|member| same(member, geo)))
}

/// Whether the report holds `geo` in a class apart from the best one.
fn separated(report: &FitReport, geo: &Geometry) -> Result<(), String> {
    let held = |class: &fit::Class| class.members.iter().any(|member| same(member, geo));
    if in_best_class(report, geo) {
        Err("it is of the best class".to_owned())
    } else if report.classes.iter().any(held) {
        Ok(())
    } else {
        Err("no class holds it".to_owned())
    }
}

/// Whether a clip's own conditions 1 to 3 settle `id` on the answer
/// `want` asks for.
fn settles(
    report: &FitReport,
    id: QuestionId,
    want: impl Fn(Answer) -> bool,
) -> Result<(), String> {
    let q = report.question(id).ok_or(format!("{id:?} wasn't asked"))?;
    if !q.best.is_some_and(want) {
        return Err(format!("{id:?} ranks {:?} first", q.best));
    }
    if q.settled {
        Ok(())
    } else {
        Err(format!("{id:?} isn't settled: {q:?}"))
    }
}

/// A rule that never settles.
fn never_settling() -> FitTest {
    FitTest {
        settle: Some(false),
        ..FitTest::default()
    }
}

/// `report` with no rule of the residuals settling: rejudged under a
/// rule that never settles, with the gross rule and the usable take as
/// the fit found them, so the verdict still reads the clip.
fn unsettled(report: &FitReport) -> FitReport {
    let mut never = fit::rejudge(report, &never_settling());
    for q in &mut never.questions {
        if matches!(q.id, QuestionId::Gross | QuestionId::Usable) {
            *q = report.question(q.id).unwrap().clone();
        }
    }
    never
}

/// What a report's frames say of the noise floors: the fewest informed
/// bins a frame has and the largest standard error of a term, in
/// degrees, and then each frame at rest's own, as `index: informed bins,
/// the largest SE of its terms`.
fn floors(report: &FitReport) -> String {
    let informed = report.frames.iter().map(|row| row.informed_bins).min();
    let largest = |row: &fit::FrameRow| row.term_se_deg.into_iter().fold(0.0, f64::max);
    let se = report.frames.iter().map(largest).fold(0.0, f64::max);
    let at_rest: Vec<String> = report
        .frames
        .iter()
        .filter(|row| row.at_rest)
        .map(|row| format!("{}: {}, {:.4}°", row.index, row.informed_bins, largest(row)))
        .collect();
    format!(
        "{} frames at rest, {} informed bins at the least, a term's SE {se:.4}° at the most \
         (each frame at rest: {})",
        at_rest.len(),
        informed.unwrap_or(0),
        at_rest.join("; ")
    )
}

/// One line of what a fit cost.
fn cost(name: &str, report: &FitReport, wall_s: f64) -> String {
    let cost = &report.cost;
    format!(
        "{name}: {wall_s:.2} s ({} strips' bins asked for in {:.2} s, {} predicts in {:.2} s)",
        cost.unwraps, cost.unwrap_s, cost.predicts, cost.predict_s
    )
}

/// Under 2 seeded planted geometries of the X5-like rig, each a coded
/// file of 10 frames at rest with camera-like noise (CRF 23, an IDR
/// every 2 frames, so 5 GOPs), the fit settles what 8.5 says each can
/// settle and leaves open what it says each can't. The candidates are
/// the planted geometry, its hard neighbours (its binding swapped, two
/// twins, the nearest candidate that differs in tilt alone and the one
/// nearest in roll) and 24 drawn from the space; the base is the
/// placeholder. Each clip's frames are decoded once and read as
/// `fit::fit` reads them, with the level and the quarter turn from the
/// truth, the horizon rule being another unit's (`common::fit::Clip`).
/// A verdict is `fit::verdict`'s with the clip as its own second scene:
/// condition 4 is the fit matrix's.
///
/// - **R = ∞ over a ground 1.5 m below:** the planted class, binding,
///   V6 reading and canvas map win under conditions 1 to 3, with the
///   scale within 0.1 %; the tilt-only and the roll neighbour are each
///   in a class of their own. Controls: the ground model off, under
///   which the planted class settling must fail (the ground's parallax
///   goes into the fit's tilt and scale, and stage J names no class);
///   and the same report rejudged so that no rule of the residuals
///   settles, on which each settled verdict must fail.
/// - **R = 1.5 m, q free in each sector:** the gross class, the
///   relative roll, the binding and the reading win, and the sectors'
///   median q is within 10 % of 1/1.5 m; the tilt-only neighbour stays
///   in the planted class, whose fine class stays open, and the roll
///   neighbour is separated. Controls: the separation asked of the
///   tilt-only neighbour, and the report rejudged so that no rule of
///   the residuals settles, on which each of its verdicts must fail.
/// - **f × 1.012:** the open clip under a stored calibration whose
///   focals make map A exact: Q4 picks A. Control: no rule settling.
/// - **Lens 1 yawed 1°:** the open clip under a stored yaw moved by
///   [`YAW_DEG`], with no candidate predicting within 0.3° of the truth,
///   of those the fit is given or of the whole space:
///   `Extrinsics::Fitted`, `Status::Fitted` and Q6 redirected to it
///   ([`fitted_rotation`]), and the fitted rotation the truth's, 1° from
///   the planted prediction; with every rule made to settle the entry is
///   still the fitted one. Control: the same check on the open clip's
///   own fit, under the stored yaw it was drawn under, where Q6 settles
///   on the planted class.
///
/// Every fit is given the same 30 candidates of its clip.
///
/// Stage G's plan is shared between the open clip's fit and its
/// ground-off control (the review's F020): the second takes the first's
/// plan, and its survivors, NCCs and ranking are those of stage G worked
/// alone. Control: the same against the f × 1.012 fit's stage G, on the
/// same candidates and frames, whose stored calibration alone is
/// another.
#[test]
fn fit_recovers_planted_geometry() {
    let _time = timed("fit_recovers_planted_geometry");
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fit-recovery-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = TempDir(dir);
    gross::share(true);
    let mut lines: Vec<String> = Vec::new();

    // R = ∞ over the ground.
    let truth = Truth::of(planted::planted(OPEN_SEED)).open();
    let clip = Clip::write(&truth, &dir.0, 1, NOISE);
    let (given, near) = planted::candidates(&truth, OPEN_SEED);
    let Neighbours { tilted, rolled, .. } = &near;
    let want = &given[0];
    let reading = planted::calibration_reading(&truth);
    let opts = planted::options(Kind::Open);
    let (open, open_s) = fitted(&truth.cal, &clip, &given, &opts);
    lines.push(format!(
        "R = ∞: the file {:.2} s, decoded {:.2} s; {}",
        clip.write_s,
        clip.decode_s,
        floors(&open)
    ));
    lines.push(cost("R = ∞", &open, open_s));
    let planted_class =
        |report: &FitReport| settles(report, QuestionId::Q6, |_| in_best_class(report, want));
    let binding = |report: &FitReport| {
        settles(report, QuestionId::Q2b, |best| {
            best == Answer::Binding(want.binding)
        })
    };
    let reads = |report: &FitReport| {
        settles(report, QuestionId::Q5, |best| {
            best == Answer::Reading(reading)
        })
    };
    let canvas = |report: &FitReport, map: CanvasMap| {
        settles(report, QuestionId::Q4, |best| best == Answer::Canvas(map))
    };
    assert_eq!(planted_class(&open), Ok(()));
    assert_eq!(binding(&open), Ok(()));
    assert_eq!(reads(&open), Ok(()));
    assert_eq!(canvas(&open, CanvasMap::C), Ok(()));
    for id in [QuestionId::Q2b, QuestionId::Q5, QuestionId::Q6] {
        let q = open.question(id).unwrap();
        assert_eq!(q.conditions, [true; 3], "{q:?}");
    }
    let scale = open.refinement.unwrap().scale;
    assert!((scale - 1.0).abs() <= 1e-3, "scale {scale}");
    assert_eq!(separated(&open, &tilted.0), Ok(()));
    assert_eq!(separated(&open, &rolled.0), Ok(()));
    let taken = entry(&open, false);
    for id in [
        QuestionId::Usable,
        QuestionId::Gross,
        QuestionId::Q2b,
        QuestionId::Q4,
        QuestionId::Q5,
        QuestionId::Q6,
        QuestionId::Floor,
        QuestionId::Upright,
    ] {
        assert_eq!(says(&taken, id, Outcome::Settled), Ok(()));
    }
    assert!(
        in_best_class(&open, &taken.geometry),
        "{:?}",
        taken.geometry
    );
    assert_eq!(taken.geometry.binding, want.binding);
    assert_eq!(taken.geometry.v6, reading);
    assert_eq!(taken.geometry.canvas, CanvasMap::C);
    assert_eq!(taken.geometry.status, Status::Settled);
    // Control: the rules of the residuals never settling.
    let never = unsettled(&open);
    must_fail(
        "the planted class with no rule settling",
        planted_class(&never),
    );
    let untaken = entry(&never, false);
    for id in [
        QuestionId::Q2b,
        QuestionId::Q4,
        QuestionId::Q5,
        QuestionId::Q6,
    ] {
        must_fail(
            &format!("{id:?} settled with no rule settling"),
            says(&untaken, id, Outcome::Settled),
        );
    }
    assert!(in_best_class(&open, &untaken.geometry));
    assert_eq!(untaken.geometry.status, Status::Provisional);
    // With the gross rule not settling either, the base stays as given.
    let nothing = fit::rejudge(&open, &never_settling());
    let kept = entry(&nothing, false);
    assert!(!kept.stitchable);
    assert_eq!(kept.geometry, planted::base());

    // Its control: the ground model off, on the same strips.
    let held = clip.held();
    let off = FitOptions {
        ground: false,
        ..opts
    };
    let (unmodelled, off_s) = fitted(&truth.cal, &clip, &given, &off);
    lines.push(cost("R = ∞ with the ground model off", &unmodelled, off_s));
    let why = must_fail(
        "the planted class settling with the ground model off",
        planted_class(&unmodelled),
    );
    let q6 = unmodelled.question(QuestionId::Q6).unwrap();
    // The ground's parallax goes into the fit's tilt and scale, and no
    // candidate predicts what it finds: stage J names no class.
    assert_eq!(unmodelled.judge.as_ref().unwrap().class, None, "{why}");
    let biased = unmodelled.refinement.unwrap();
    let tilt = biased.rotation_deg[0].hypot(biased.rotation_deg[1]);
    assert!(tilt > 0.3, "{biased:?}");
    lines.push(format!(
        "the ground model off: the best class {:.2} px against {:.2} px with it, the fit's \
         tilt {tilt:.3}° and its scale {:.5}; the clip held {held} strips' bins and {} after",
        q6.best_px,
        open.question(QuestionId::Q6).unwrap().best_px,
        biased.scale,
        clip.held()
    ));
    // A rule that always settles would settle it.
    let always = fit::rejudge(
        &unmodelled,
        &FitTest {
            settle: Some(true),
            ..FitTest::default()
        },
    );
    assert_eq!(planted_class(&always), Ok(()));

    // F020: the control took the first fit's plan, and stage G shared
    // is stage G alone.
    assert_eq!(gross::shared(), Some((1, 1)));
    let alone = |report: &FitReport, other: &FitReport| {
        if report.gross == other.gross {
            Ok(())
        } else {
            Err("stage G differs".to_owned())
        }
    };
    assert_eq!(alone(&unmodelled, &open), Ok(()));
    let began = Instant::now();
    let cal = truth.calibration();
    let plan = Plan::new(
        given
            .iter()
            .map(|geo| planted::scored_rig(&cal, geo))
            .collect(),
    );
    let plan_s = began.elapsed().as_secs_f64();
    let began = Instant::now();
    let mut scores = vec![0.0; given.len()];
    for k in 0..2 {
        let frame = Lumas::of(&planted::pair(&clip, k));
        for (sum, score) in scores.iter_mut().zip(plan.scores(&frame)) {
            *sum += score / 2.0;
        }
    }
    let scores_s = began.elapsed().as_secs_f64();
    let stage_g = open.gross.as_ref().unwrap();
    for ranked in &stage_g.ranking {
        let at = given
            .iter()
            .position(|geo| *geo == ranked.geometry)
            .unwrap();
        assert_eq!(ranked.ncc, scores[at], "candidate {at}");
    }
    lines.push(format!(
        "stage G alone on {} candidates: the plan {:.0} ms, 2 frames' scores {:.0} ms; the \
         best NCC {:.3}, {} survive",
        given.len(),
        plan_s * 1e3,
        scores_s * 1e3,
        stage_g.best_ncc,
        stage_g.survivors
    ));

    // f × 1.012: the stored focals under which map A is the truth's.
    let mut short = truth.cal;
    let a_over_c = f64::from(short.dst) / f64::from(short.canvas[1]);
    for block in &mut short.blocks {
        block.fx *= a_over_c;
        block.fy *= a_over_c;
    }
    let (scaled, scaled_s) = fitted(&short, &clip, &given, &opts);
    lines.push(cost("f × 1.012", &scaled, scaled_s));
    assert_eq!(canvas(&scaled, CanvasMap::A), Ok(()));
    let found = scaled.refinement.unwrap().scale;
    assert!((found * a_over_c - 1.0).abs() <= 1e-3, "scale {found}");
    let taken = entry(&scaled, false);
    assert_eq!(says(&taken, QuestionId::Q4, Outcome::Settled), Ok(()));
    assert_eq!(taken.geometry.canvas, CanvasMap::A);
    let never = unsettled(&scaled);
    must_fail(
        "Q4 picking the other reading with no rule settling",
        says(&entry(&never, false), QuestionId::Q4, Outcome::Settled),
    );
    assert_eq!(entry(&never, false).geometry.canvas, CanvasMap::C);
    // F020's control: another calibration's stage G is another. The
    // candidates and the frames are the shared fits', so the stored
    // calibration is all that tells the two apart.
    let (ours, theirs) = (scaled.gross.as_ref().unwrap(), stage_g);
    assert_eq!(
        (ours.space, ours.dropped, ours.scored),
        (theirs.space, theirs.dropped, theirs.scored)
    );
    must_fail(
        "the f × 1.012 fit's stage G taken for the shared one",
        alone(&scaled, &open),
    );
    assert_eq!(gross::shared(), Some((2, 1)));

    // Lens 1 yawed 1°: the stored yaw moved, the truth where it was.
    let mut yawed = truth.cal;
    yawed.blocks[1].ypr_deg[0] += YAW_DEG;
    let moved = planted::calibration_of(&yawed);
    let at = planted::relative(&planted::rig_of(&cal, want));
    let apart = |rig: &spherecut_sphere::rig::Rig| {
        let q = planted::relative(rig) * at.inverse();
        q.to_scaled_axis()
            .length()
            .min((-q).to_scaled_axis().length())
            .to_degrees()
    };
    let nearest_of = |geos: &[Geometry]| {
        geos.iter()
            .filter(|geo| geo.binding == want.binding)
            .map(|geo| apart(&planted::rig_of(&moved, geo)))
            .fold(f64::INFINITY, f64::min)
    };
    // 8.5's "no candidate within 0.3°": of the candidates the fit is
    // given, and of the whole space.
    let nearest_given = nearest_of(&given);
    assert!(
        nearest_given > 0.3,
        "a candidate the fit is given predicts within {nearest_given}°"
    );
    let nearest = nearest_of(&fit::candidates(&moved, want));
    assert!(nearest > 0.3, "a candidate predicts within {nearest}°");
    let (turned, turned_s) = fitted(&yawed, &clip, &given, &opts);
    lines.push(cost("lens 1 yawed", &turned, turned_s));
    let taken = entry(&turned, false);
    assert_eq!(fitted_rotation(&taken), Ok(()), "{:?}", turned.judge);
    let Extrinsics::Fitted { relative, .. } = taken.geometry.extrinsics else {
        panic!("{:?}: {:?}", taken.geometry.extrinsics, turned.judge);
    };
    must_fail(
        "the yawed case's check on the open clip's own fit, its yaw as drawn",
        fitted_rotation(&entry(&open, false)),
    );
    // The fitted rotation is the truth's, a degree from what the
    // planted convention reads of the moved angles.
    let off_truth = {
        let q = relative.normalize() * at.inverse();
        q.to_scaled_axis()
            .length()
            .min((-q).to_scaled_axis().length())
            .to_degrees()
    };
    let predicted = apart(&planted::rig_of(&moved, want));
    assert!(off_truth <= 0.05, "{off_truth}° from the truth");
    assert!((predicted - YAW_DEG.abs()).abs() <= 0.01, "{predicted}°");
    let always = fit::rejudge(
        &turned,
        &FitTest {
            settle: Some(true),
            ..FitTest::default()
        },
    );
    let forced = entry(&always, false);
    assert_eq!(fitted_rotation(&forced), Ok(()));
    lines.push(format!(
        "lens 1 yawed {YAW_DEG}°: the nearest of the {} candidates given {nearest_given:.3}° from \
         the truth and the nearest of the space {nearest:.3}°, the fitted rotation \
         {off_truth:.4}° from it and {predicted:.3}° from the planted prediction; the \
         refinement {:?}",
        given.len(),
        turned.refinement.map(|r| r.rotation_deg)
    ));
    drop(clip);

    // R = 1.5 m, q free in each sector.
    let truth = Truth::of(planted::planted(NEAR_SEED)).near();
    let clip = Clip::write(&truth, &dir.0, 2, NOISE + NOISE_STEP);
    let (given, near) = planted::candidates(&truth, NEAR_SEED);
    let Neighbours { tilted, rolled, .. } = &near;
    let want = &given[0];
    let reading = planted::calibration_reading(&truth);
    let (wall, wall_s) = fitted(&truth.cal, &clip, &given, &planted::options(Kind::Wall));
    lines.push(format!(
        "R = 1.5 m: the file {:.2} s, decoded {:.2} s; {}",
        clip.write_s,
        clip.decode_s,
        floors(&wall)
    ));
    lines.push(cost("R = 1.5 m", &wall, wall_s));
    assert_eq!(
        settles(&wall, QuestionId::Q6, |_| in_best_class(&wall, want)),
        Ok(())
    );
    assert_eq!(
        settles(&wall, QuestionId::Q2b, |best| best
            == Answer::Binding(want.binding)),
        Ok(())
    );
    assert_eq!(
        settles(&wall, QuestionId::Q5, |best| best
            == Answer::Reading(reading)),
        Ok(())
    );
    let fine = wall.fine.as_ref().unwrap();
    assert_eq!(fine.undetermined.len(), 2, "{:?}", fine.undetermined);
    let SceneDepth::Sectors(q) = &fine.depth else {
        panic!("{:?}", fine.depth);
    };
    let median = median_q(q);
    assert!((median * planted::WALL_M - 1.0).abs() <= 0.1, "{median}");
    // The tilt-only neighbour stays in the planted class, and the roll
    // neighbour doesn't.
    assert!(in_best_class(&wall, &tilted.0));
    assert_eq!(separated(&wall, &rolled.0), Ok(()));
    let why = must_fail(
        "the tilt-only neighbour separated at 1.5 m",
        separated(&wall, &tilted.0),
    );
    assert_eq!(why, "it is of the best class");
    let taken = entry(&wall, true);
    assert_eq!(says(&taken, QuestionId::Q2b, Outcome::Settled), Ok(()));
    assert_eq!(says(&taken, QuestionId::Q5, Outcome::Settled), Ok(()));
    // The gross class, its fine class open.
    assert_eq!(says(&taken, QuestionId::Q6, Outcome::Redirect), Ok(()));
    assert!(in_best_class(&wall, &taken.geometry));
    assert_eq!(taken.geometry.status, Status::Provisional);
    // Control: the rules of the residuals never settling, the gross rule
    // as the fit found it.
    let never = unsettled(&wall);
    let untaken = entry(&never, true);
    assert_eq!(says(&untaken, QuestionId::Gross, Outcome::Settled), Ok(()));
    for id in [QuestionId::Q2b, QuestionId::Q5] {
        must_fail(
            &format!("{id:?} settled at 1.5 m with no rule settling"),
            says(&untaken, id, Outcome::Settled),
        );
    }
    must_fail(
        "the gross class and the relative roll at 1.5 m with no rule settling",
        says(&untaken, QuestionId::Q6, Outcome::Redirect),
    );
    lines.push(format!(
        "R = 1.5 m: the sectors' median q {median:.3} m⁻¹; the tilt-only neighbour \
         {:.3}° off and the roll neighbour {:.3}°",
        tilted.1, rolled.1
    ));
    gross::share(false);
    for line in lines {
        eprintln!("{line}");
    }
}
