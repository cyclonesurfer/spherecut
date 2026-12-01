//! Stage J, judge (M3 plan 8.4): with both centres held at their stored
//! values and the rotation alone free, the candidates sorted into
//! equivalence classes by the relative rotation each predicts, and
//! 8.6's questions asked of them under the decisiveness rule.

use glam::{DQuat, DVec2, DVec3};
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Calibration, CanvasMap, Extrinsics, Generation, Geometry, Rig, Status, TranslationConv,
};

use super::fine::{Meter, median};
use super::{
    Answer, Depths, FitReport, FitTest, Gross, Kind, PX_PER_DEG, Question, QuestionId, Reading,
    SECTORS,
};
use crate::seam::StripSpec;
use crate::seam::predict::{predict, sector_of, shows_at};

/// 8.4's parallax allowance on a take in the open, in degrees across
/// the seam: what something 10 m off leaves.
pub const OPEN_ALLOWANCE_DEG: f64 = 0.18;

/// 8.6's gross rule: the least stage-G NCC a camera that stitches at all
/// reaches.
pub const GROSS_NCC: f64 = 0.6;

/// 8.6's residual floor, in px at 3840².
pub const FLOOR_PX: f64 = 1.5;

/// How far apart two predicted relative rotations may lie, in degrees,
/// and still be told apart by stage J: past it they are stage G's
/// (8.6's Q6).
pub const GROSS_APART_DEG: f64 = 10.0;

/// The q, in m⁻¹, of a clip's stated depths along the rig direction
/// `d`: a plane wall `wall_m` off to the seam's +X side, and before it
/// and round the rest of the seam whatever else stands in view, at the
/// `nearest` end of its stated range or at the farthest. The nearer of
/// the two is what a direction shows.
fn stated_q(depths: &Depths, nearest: bool, d: DVec3) -> f64 {
    let wall = d.normalize().x.max(0.0) / depths.wall_m;
    let clutter = depths
        .clutter_m
        .map_or(0.0, |[near, far]| 1.0 / if nearest { near } else { far });
    wall.max(clutter)
}

/// Condition 1's parallax allowance for a clip, in degrees across the
/// seam: what the scene's depth may leave in the best class's residual
/// that no candidate could take up, so that the class isn't refused for
/// it (the review's F019).
///
/// On [`Kind::Open`] it is [`OPEN_ALLOWANCE_DEG`]. On [`Kind::Wall`] and
/// [`Kind::Turn`] it is the most that one q for each 15° sector can
/// leave at the clip's stated `depths`, through `rig`'s baseline at
/// `spec`'s bins: a wall whose q varies inside a sector, and whatever
/// else stands in the same sector anywhere in its stated range. With no
/// depths stated it is 0, as it is on [`Kind::Cover`].
///
/// `rig`'s field is predicted twice, with what else stands in view at
/// the nearest and at the farthest of its range. In each sector the
/// shifts its bins may show lie between those two fields' values, and
/// whatever one q puts at the sector's middle, half of its bins lie
/// within half that spread of it: half the greatest distance between
/// any two of the sector's shifts, in px at 3840². The allowance is the
/// median of that over the bins more than 30° from φ = 270°, given at
/// 19 px a degree.
pub fn allowance(kind: Kind, depths: Option<&Depths>, rig: &Rig, spec: &StripSpec) -> f64 {
    allowance_by(kind, depths, rig, spec, &Meter::default())
}

/// [`allowance`], its predicts counted by `meter`.
pub(super) fn allowance_by(
    kind: Kind,
    depths: Option<&Depths>,
    rig: &Rig,
    spec: &StripSpec,
    meter: &Meter,
) -> f64 {
    let depths = match (kind, depths) {
        (Kind::Open, _) => return OPEN_ALLOWANCE_DEG,
        (Kind::Wall | Kind::Turn, Some(depths)) => depths,
        (Kind::Wall | Kind::Turn, None) | (Kind::Cover, _) => return 0.0,
    };
    let ends = [true, false].map(|nearest| {
        meter.predict(|| {
            predict(rig, spec, |b, px| {
                shows_at(rig, rig.lenses[b].track, px, |d| {
                    stated_q(depths, nearest, d)
                })
            })
        })
    });
    // Each sector's shifts, in px at 3840².
    let mut shifts: Vec<Vec<DVec2>> = vec![Vec::new(); SECTORS];
    for bin in ends.iter().flatten().filter(|bin| bin.valid) {
        shifts[sector_of(bin.phi_deg)].push(DVec2::new(
            bin.across_deg * PX_PER_DEG[0],
            bin.along_deg * PX_PER_DEG[1],
        ));
    }
    let spread = |sector: usize| {
        let of = &shifts[sector];
        of.iter()
            .flat_map(|a| of.iter().map(move |b| a.distance(*b)))
            .fold(0.0, f64::max)
    };
    let [nearest, _] = &ends;
    median(
        nearest
            .iter()
            .filter(|bin| bin.valid && off_nadir(bin.phi_deg, DVec3::NEG_Y))
            .map(|bin| 0.5 * spread(sector_of(bin.phi_deg))),
    ) / PX_PER_DEG[0]
}

/// Whether the seam's point at `phi_deg` lies more than 30° from
/// `down`, the nadir in the rig's axes: the tripod's bins are left out
/// on every take.
pub(super) fn off_nadir(phi_deg: f64, down: DVec3) -> bool {
    let (sin, cos) = phi_deg.to_radians().sin_cos();
    DVec3::new(cos, sin, 0.0).dot(down.normalize_or_zero()) < 30f64.to_radians().cos()
}

/// The relative rotation a rig holds, by block: what takes lens 0's
/// frame to lens 1's.
pub(super) fn relative(rig: &Rig) -> DQuat {
    (rig.lenses[1].lens_from_rig * rig.lenses[0].lens_from_rig.inverse()).normalize()
}

/// A rotation as its axis times its angle in degrees, the angle at most
/// 180°.
pub(super) fn axis_angle_deg(q: DQuat) -> DVec3 {
    let q = if q.w < 0.0 { -q } else { q };
    q.to_scaled_axis() * (180.0 / std::f64::consts::PI)
}

/// The rotation an axis times an angle in degrees is.
fn from_axis_angle_deg(v: [f64; 3]) -> DQuat {
    DQuat::from_scaled_axis(DVec3::from(v) * (std::f64::consts::PI / 180.0))
}

/// How far two rotations lie apart, in degrees.
pub(super) fn apart_deg(a: DQuat, b: DQuat) -> f64 {
    axis_angle_deg(a * b.inverse()).length()
}

/// The relative rotation `other` as a turn of `rig`'s block 1 about the
/// rig's axes, in degrees: where `fine::moved` would put `rig` to make
/// its relative rotation `other`.
pub(super) fn offset_deg(rig: &Rig, other: DQuat) -> DVec3 {
    let turn = axis_angle_deg(other * relative(rig).inverse());
    -(rig.lenses[1].lens_from_rig.inverse() * turn)
}

/// Condition 2's margin (8.4): the residual, in px at 3840², that an
/// answer is told from the best at. The larger of twice the best, the
/// best plus 5σ and the best plus 0.3 px.
pub(super) fn margin(best_px: f64, sigma_px: f64) -> f64 {
    (2.0 * best_px)
        .max(best_px + 5.0 * sigma_px)
        .max(best_px + 0.3)
}

/// The decisiveness rule's conditions 1 to 3 (8.4), on residuals in px
/// at 3840²: the best is at most 3σ plus the allowance; the runner-up
/// is at least [`margin`], or there is no other; and the best wins on
/// at least 4 of 5 sets, of two sets or more: one set alone repeats
/// nothing, so a clip dealt into one settles no question.
pub(super) fn conditions(
    best_px: f64,
    runner_up_px: Option<f64>,
    sigma_px: f64,
    wins: usize,
    sets: usize,
    allowance_deg: f64,
) -> [bool; 3] {
    [
        best_px <= 3.0 * sigma_px + allowance_deg * PX_PER_DEG[0],
        best_px.is_finite() && runner_up_px.is_none_or(|px| px >= margin(best_px, sigma_px)),
        wins * 5 >= sets * 4 && sets >= 2,
    ]
}

/// Whether a question is settled on its conditions, under `test`.
fn settled(conditions: [bool; 3], test: &FitTest) -> bool {
    test.settle
        .unwrap_or_else(|| conditions.iter().all(|held| *held))
}

/// One answer to a question, as stage J found it.
#[derive(Debug, Clone)]
pub(super) struct Ranked {
    pub answer: Answer,
    /// Its residual, in px at 3840²; NaN where its prediction lies past
    /// the search.
    pub px: f64,
    pub set_px: Vec<f64>,
}

/// Infinity for a residual that isn't a number: an answer whose
/// prediction lies past the search ranks last.
pub(super) fn or_last(px: f64) -> f64 {
    if px.is_nan() { f64::INFINITY } else { px }
}

/// A question the decisiveness rule judges: its answers ranked by
/// residual, and the rule's conditions on the two best. `also` is what
/// the question's own row asks beside the rule (Q6's halving test).
pub(super) fn question(
    id: QuestionId,
    answers: &[Ranked],
    sigma_px: f64,
    allowance_deg: f64,
    also: bool,
    test: &FitTest,
) -> Option<Question> {
    let mut order: Vec<&Ranked> = answers.iter().collect();
    order.sort_by(|a, b| or_last(a.px).total_cmp(&or_last(b.px)));
    let best = order.first()?;
    let runner_up = order.get(1);
    let sets = best.set_px.len();
    // The sets on which the best has the least residual of them all.
    let wins = (0..sets)
        .filter(|&s| {
            best.set_px[s].is_finite()
                && order[1..].iter().all(|other| {
                    // A set an answer has no residual on isn't its win.
                    other
                        .set_px
                        .get(s)
                        .is_none_or(|px| px.is_nan() || *px > best.set_px[s])
                })
        })
        .count();
    let held = conditions(
        best.px,
        runner_up.map(|r| or_last(r.px)),
        sigma_px,
        wins,
        sets,
        allowance_deg,
    );
    Some(Question {
        id,
        best: Some(best.answer),
        runner_up: runner_up.map(|r| r.answer),
        best_px: best.px,
        runner_up_px: runner_up.map_or(f64::NAN, |r| r.px),
        sigma_px,
        wins,
        sets,
        conditions: held,
        allowance_deg,
        settled: settled(held, test) && (also || test.settle == Some(true)),
    })
}

/// A question with a rule of its own, which reads no residual.
pub(super) fn ruled(id: QuestionId, held: bool, test: &FitTest) -> Question {
    Question {
        id,
        best: None,
        runner_up: None,
        best_px: f64::NAN,
        runner_up_px: f64::NAN,
        sigma_px: f64::NAN,
        wins: 0,
        sets: 0,
        conditions: [false; 3],
        allowance_deg: f64::NAN,
        settled: test.settle.unwrap_or(held),
    }
}

/// The canvas map stage F's scale names (8.6's Q4), which the question
/// carries as its answer so that [`super::verdict()`] needs no
/// calibration: the listed map whose reading `scale` lies within
/// max(0.25 %, 3σ) of, where that is one reading and every other lies
/// 5σ off or more, and otherwise `CanvasMap::Fitted` with the scale
/// over C's focal. The readings are each listed map's focal over that
/// of `canvas`, the map the fit ran under: 1, and 5376/5312 or its
/// inverse, on the X5. A reading of 1 names `canvas` itself where it is
/// a listed map; another names the first listed map that has it, A
/// before B, which share a focal.
pub(super) fn scale_names(
    cal: &Calibration,
    canvas: CanvasMap,
    side: u32,
    (scale, sigma): (f64, f64),
) -> CanvasMap {
    let own = canvas.focal_scale(cal.src, cal.dst, side);
    let mut readings: Vec<(CanvasMap, f64)> = Vec::new();
    for map in CanvasMap::all() {
        let reading = map.focal_scale(cal.src, cal.dst, side) / own;
        if !readings
            .iter()
            .any(|(_, known)| (known - reading).abs() < 1e-9)
        {
            let listed = !matches!(canvas, CanvasMap::Fitted { .. });
            let named = if listed && (reading - 1.0).abs() < 1e-9 {
                canvas
            } else {
                map
            };
            readings.push((named, reading));
        }
    }
    let near = |reading: f64| (scale - reading).abs() <= (3.0 * sigma).max(0.0025);
    let clear = readings
        .iter()
        .filter(|(_, reading)| !near(*reading))
        .all(|(_, reading)| (scale - reading).abs() >= 5.0 * sigma);
    let mut named = readings.iter().filter(|(_, reading)| near(*reading));
    match (named.next(), named.next()) {
        (Some((map, _)), None) if clear => *map,
        _ => CanvasMap::Fitted {
            scale: scale * own / CanvasMap::C.focal_scale(cal.src, cal.dst, side),
        },
    }
}

/// 8.6's Q4 on stage F's scale: `scale`, with its σ, is within
/// max(0.25 %, 3σ) of one canvas map's reading and at least 5σ from
/// every other ([`scale_names`] names a listed map); its correlation
/// with each tilt is under 0.9 in size; and the fitted tripod height,
/// over Pat's, is within 10 % of it.
pub(super) fn scale_rule(
    cal: &Calibration,
    canvas: CanvasMap,
    side: u32,
    scale: (f64, f64),
    tilt_correlation: [f64; 2],
    height_over_stated: Option<f64>,
) -> bool {
    !matches!(
        scale_names(cal, canvas, side, scale),
        CanvasMap::Fitted { .. }
    ) && tilt_correlation.iter().all(|c| c.abs() < 0.9)
        && height_over_stated.is_some_and(|ratio| (ratio - 1.0).abs() <= 0.1)
}

/// Q6's halving test (8.6) on stage G's ranking: every candidate whose
/// predicted relative rotation lies more than 10° from the best's
/// scores at most half the best NCC.
pub(super) fn halving(gross: &Gross) -> bool {
    let Some(best) = gross.ranking.first() else {
        return false;
    };
    let at = from_axis_angle_deg(best.relative_deg);
    gross.ranking.iter().all(|ranked| {
        apart_deg(from_axis_angle_deg(ranked.relative_deg), at) <= GROSS_APART_DEG
            || ranked.ncc <= 0.5 * best.ncc
    })
}

/// Whether a question has a rule of its own, which reads no residual
/// ([`ruled`]): the usable take, the gross rule, the screen's side, the
/// scale's bounds, the residual floor and up and down. The others are
/// the decisiveness rule's.
pub(super) fn rules_itself(id: QuestionId) -> bool {
    match id {
        QuestionId::Usable
        | QuestionId::Gross
        | QuestionId::Q2a
        | QuestionId::Q4
        | QuestionId::Floor
        | QuestionId::Upright => true,
        QuestionId::Q2b | QuestionId::Q5 | QuestionId::Q6 | QuestionId::V3V6 | QuestionId::Tz => {
            false
        }
    }
}

/// The readings a report's classes were judged under: those of its
/// first class's first member, which every member shares. `None` for a
/// report without classes.
fn judged_under(report: &FitReport) -> Option<&Geometry> {
    report.classes.first()?.members.first()
}

/// The V6 reading, the generation and the translation's reading that
/// stage J tells from the ones `report`'s classes were judged under:
/// for each of Q5, V3 against V6 and the translation's question, the
/// answer it ranks first where that isn't the classes' own and the
/// classes' own lies at condition 2's [`margin`] from it or past it.
/// An answer that merely ranks first among answers the clip can't tell
/// apart is no reason to judge the classes again.
///
/// `None` where the classes stand under their own readings. Under V3
/// no V6 reading is read, and Q5 tells none.
pub(super) fn told(report: &FitReport) -> Option<(V6Reading, Generation, TranslationConv)> {
    let own = judged_under(report)?;
    let sectors = matches!(report.kind, Kind::Wall | Kind::Turn);
    // The residual of the classes' own answer, as the question read it.
    let own_px = |q: &Question, answer: Answer| {
        if q.runner_up == Some(answer) {
            return q.runner_up_px;
        }
        let rows = report.judge.as_ref().map(|judge| &judge.readings[..]);
        let row = rows.unwrap_or_default().iter().find(|row| match answer {
            Answer::Reading(v6) => row.reading == Reading::V6(v6),
            _ => false,
        });
        row.map_or(f64::NAN, |row| {
            if sectors {
                row.along_px
            } else {
                row.residual_px
            }
        })
    };
    let tells = |id: QuestionId, answer: Answer| {
        let q = report.question(id)?;
        let best = q.best.filter(|best| *best != answer)?;
        (or_last(own_px(q, answer)) >= margin(q.best_px, q.sigma_px)).then_some(best)
    };
    let mut to = (own.v6, own.generation, own.tz);
    if own.generation == Generation::V6
        && let Some(Answer::Reading(v6)) = tells(QuestionId::Q5, Answer::Reading(own.v6))
    {
        to.0 = v6;
    }
    if let Some(Answer::Generation(generation)) =
        tells(QuestionId::V3V6, Answer::Generation(own.generation))
    {
        to.1 = generation;
    }
    if let Some(Answer::Tz(tz)) = tells(QuestionId::Tz, Answer::Tz(own.tz)) {
        to.2 = tz;
    }
    (to != (own.v6, own.generation, own.tz)).then_some(to)
}

/// What Q6's own row asks beside the decisiveness rule (8.6), on a
/// report's parts: stage G's [`halving`] test; that stage J names the
/// class Q6 ranks first, since a rotation no candidate predicts is
/// `Extrinsics::Fitted` and never a settled class (8.4); and that the
/// classes were judged under the readings stage J ranks first, or ones
/// it can't tell from them ([`told`]).
pub(super) fn class_stands(report: &FitReport) -> bool {
    let named = report
        .judge
        .as_ref()
        .and_then(|judge| judge.class)
        .map(Answer::Class);
    let first = report.question(QuestionId::Q6).and_then(|q| q.best);
    report.gross.as_ref().is_some_and(halving)
        && named.is_some()
        && named == first
        && told(report).is_none()
}

/// The decisiveness rule's conditions 1 to 3 applied again to a
/// finished report's own numbers, with `test`'s `settle` and
/// `allowance_deg`: each question's `conditions`, `allowance_deg` and
/// `settled` as [`super::fit`] would have left them under that test. No
/// stage runs and nothing is unwrapped, so the settle and allowance
/// controls cost nothing.
///
/// Q6 keeps what its own row asks beside the rule ([`class_stands`]),
/// from the report's own parts. A question with a rule of its own
/// ([`rules_itself`]), whether or not it names an answer, keeps what
/// its rule found, but under `settle`, and takes no allowance.
#[doc(hidden)]
pub fn rejudge(report: &FitReport, test: &FitTest) -> FitReport {
    let mut out = report.clone();
    let class_stands = class_stands(report);
    for q in &mut out.questions {
        if rules_itself(q.id) {
            q.settled = test.settle.unwrap_or(q.settled);
            continue;
        }
        q.allowance_deg = test.allowance_deg.unwrap_or(q.allowance_deg);
        q.conditions = conditions(
            q.best_px,
            q.runner_up.map(|_| or_last(q.runner_up_px)),
            q.sigma_px,
            q.wins,
            q.sets,
            q.allowance_deg,
        );
        let also = q.id != QuestionId::Q6 || class_stands;
        q.settled = settled(q.conditions, test) && (also || test.settle == Some(true));
    }
    out
}

/// The geometry stage J's outcome names: the simplest member of the
/// class that predicts the fitted rotation, or, where no candidate
/// does, the geometry the fitted extrinsics are read under
/// ([`super::Judge::fitted_under`]), and the report's base with them
/// and [`Status::Fitted`] where it holds none. `None` for a report
/// without stage J.
#[doc(hidden)]
pub fn outcome(report: &FitReport) -> Option<Geometry> {
    let judge = report.judge.as_ref()?;
    match judge.class.and_then(|class| report.classes.get(class)) {
        Some(class) => class.members.first().cloned(),
        None if judge.fitted_under.is_some() => judge.fitted_under.clone(),
        None => Some(Geometry {
            extrinsics: judge.extrinsics,
            status: match judge.extrinsics {
                Extrinsics::Fitted { .. } => Status::Fitted,
                Extrinsics::Stored(_) => report.base.status,
            },
            ..report.base.clone()
        }),
    }
}

/// The median of a sectors' q that hold one: the q Estimate distance
/// sets (M3 plan 13.4; [`super::distance::sector_q`]'s
/// [`super::distance::Distance::q_per_m`]), and what the verdict's
/// translation rule reads of a fit's sectors.
#[doc(hidden)]
pub fn median_q(q: &[f64]) -> f64 {
    median(q.iter().copied())
}

#[cfg(test)]
mod tests {
    use spherecut_sphere::rig::{Calibration, CanvasMap};
    use spherecut_testkit::control::must_fail;

    use super::{scale_names, scale_rule};

    /// The X5's canvas and window, under which A and B read a focal
    /// 5376/5312 of C's, 1.2 % apart.
    const CAL: Calibration = Calibration {
        src: 5376,
        dst: 5312,
        v3: None,
        v6: None,
    };
    const SIDE: u32 = 3840;

    /// Q4's rule (8.6) on stage F's scale, fitted under C: a scale of 1,
    /// C's own reading, names C and holds with the height as stated and
    /// each tilt's correlation with it under 0.9; and a scale of 1.004,
    /// within 0.25 % of C's reading and 0.008 from A's, names C and holds
    /// at a σ of 0.0015, where 0.008 is more than 5σ.
    ///
    /// Controls: that scale at a σ of 0.002, where it lies 4σ from A's
    /// reading and names no map; and a scale of 1 correlated 0.95 with
    /// the first tilt, and −0.9 with the second.
    #[test]
    fn q4_needs_its_clearance_and_no_tilt() {
        let rule = |scale: (f64, f64), correlation: [f64; 2]| {
            scale_rule(&CAL, CanvasMap::C, SIDE, scale, correlation, Some(1.0))
        };
        assert_eq!(
            scale_names(&CAL, CanvasMap::C, SIDE, (1.0, 0.002)),
            CanvasMap::C
        );
        assert!(rule((1.0, 0.002), [0.0; 2]));
        assert!(rule((1.0, 0.002), [0.89, -0.89]));
        assert_eq!(
            scale_names(&CAL, CanvasMap::C, SIDE, (1.004, 0.0015)),
            CanvasMap::C
        );
        assert!(rule((1.004, 0.0015), [0.0; 2]));
        must_fail(
            "a scale 4σ from A's reading, naming C",
            rule((1.004, 0.002), [0.0; 2]),
        );
        must_fail(
            "a scale correlated 0.95 with the first tilt",
            rule((1.0, 0.002), [0.95, 0.0]),
        );
        must_fail(
            "a scale correlated −0.9 with the second tilt",
            rule((1.0, 0.002), [0.0, -0.9]),
        );
    }
}
