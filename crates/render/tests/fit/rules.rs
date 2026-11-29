//! 8.6's rules as `fit::verdict` applies them to reports (M3 plan 8.6,
//! 22.3).
//!
//! The reports here are written by hand, as take 14 (a tripod in the
//! open, two headings) and clips 8 and 10 (a wall, then turns) would
//! give them, and passed through `fit::rejudge`, so that each question's
//! conditions are the decisiveness rule's own on the numbers written. A
//! row's control is the same report with one number moved across the
//! row's threshold.

use glam::{DQuat, DVec3};
use proptest::prelude::*;
use spherecut_render::seam::fit::{
    self, Answer, Class, Cover, Entry, Fine, FitReport, FitTest, Gross, Horizon, Judge, Kind,
    Outcome, Param, ParamId, Question, QuestionId, Ranked, Reading, ReadingRow, Registration,
    Rules, Suspect, UprightRow, UprightTurn, verdict,
};
use spherecut_render::seam::predict::SceneDepth;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Angle, Binding, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn, Sign,
    Status, TranslationConv, TurnAxis,
};
use spherecut_testkit::control::must_fail;

use super::timed;

/// The placeholder a camera's entry starts as (5.3).
fn base() -> Geometry {
    Geometry {
        binding: Binding::Reversed,
        canvas: CanvasMap::C,
        extrinsics: Extrinsics::Stored(EulerConv::PLACEHOLDER),
        turn: TurnAxis::Y,
        tz: TranslationConv::AsStored,
        upright: QuarterTurn::Zero,
        generation: Generation::V6,
        v6: V6Reading::RADIAL_ONLY,
        status: Status::Provisional,
        evidence: "the placeholder".to_owned(),
    }
}

/// The V6 reading the reports' camera has: one with terms past d4.
fn reading() -> V6Reading {
    V6Reading::all().nth(7).unwrap()
}

/// The geometry the reports' fits find: the placeholder's composition
/// with no roll offset, bound directly, under [`reading`].
fn found() -> Geometry {
    Geometry {
        binding: Binding::Direct,
        extrinsics: Extrinsics::Stored(EulerConv {
            roll_offset: QuarterTurn::Zero,
            ..EulerConv::PLACEHOLDER
        }),
        v6: reading(),
        ..base()
    }
}

/// [`found`]'s twin, which predicts the same rotation with two signs
/// flipped.
fn twin() -> Geometry {
    Geometry {
        extrinsics: Extrinsics::Stored(EulerConv {
            signs: [Sign::Minus, Sign::Minus, Sign::Plus],
            roll_offset: QuarterTurn::Zero,
            ..EulerConv::PLACEHOLDER
        }),
        ..found()
    }
}

/// A member of [`found`]'s class on a clip that leaves the tilts open:
/// its angles composed in another order.
fn tilted() -> Geometry {
    Geometry {
        extrinsics: Extrinsics::Stored(EulerConv {
            order: [Angle::Pitch, Angle::Yaw, Angle::Roll],
            roll_offset: QuarterTurn::Zero,
            ..EulerConv::PLACEHOLDER
        }),
        ..found()
    }
}

/// A geometry of another gross class: turned about the other axis.
fn elsewhere() -> Geometry {
    Geometry {
        turn: TurnAxis::X,
        ..found()
    }
}

/// A question the decisiveness rule judges, its conditions still to be
/// worked by `rejudge`.
fn ranked(id: QuestionId, answers: [Answer; 2], px: [f64; 2]) -> Question {
    Question {
        id,
        best: Some(answers[0]),
        runner_up: Some(answers[1]),
        best_px: px[0],
        runner_up_px: px[1],
        sigma_px: 0.05,
        wins: 5,
        sets: 5,
        conditions: [false; 3],
        allowance_deg: 0.0,
        settled: false,
    }
}

/// A question with a rule of its own.
fn ruled(id: QuestionId, best: Option<Answer>, settled: bool) -> Question {
    Question {
        id,
        best,
        runner_up: None,
        best_px: f64::NAN,
        runner_up_px: f64::NAN,
        sigma_px: f64::NAN,
        wins: 0,
        sets: 0,
        conditions: [false; 3],
        allowance_deg: f64::NAN,
        settled,
    }
}

/// One quarter turn's horizon: level, with the sky up where `up`.
fn horizon(turn: QuarterTurn, up: bool) -> UprightTurn {
    UprightTurn {
        turn,
        horizon: Horizon {
            tilt_deg: if up { 1.0 } else { 40.0 },
            upper_over_lower: if up { 1.6 } else { 0.7 },
            level: DQuat::IDENTITY,
        },
    }
}

/// The parts a fit of either kind fills: stage G with one gross class
/// far ahead, the classes (the best one's members listed out of order),
/// stage J's 21 readings with [`reading`] 0.7 px under `RadialOnly`,
/// and the horizon rule picking +90°.
fn fitted(kind: Kind, members: Vec<Geometry>) -> FitReport {
    let mut report = FitReport::new(kind, base());
    report.gross = Some(Gross {
        space: 4608,
        dropped: 2304,
        scored: 2304,
        frames: vec![0, 30],
        best_ncc: 0.9,
        survivors: 2,
        ranking: vec![
            Ranked {
                geometry: found(),
                ncc: 0.9,
                relative_deg: [0.0, 180.0, 0.0],
            },
            Ranked {
                geometry: elsewhere(),
                ncc: 0.3,
                relative_deg: [180.0, 0.0, 0.0],
            },
        ],
    });
    let class = |members: Vec<Geometry>, px: f64| Class {
        members,
        relative_deg: [0.0, 180.0, 0.0],
        residual_px: px,
        set_residuals_px: vec![px; 5],
        wins: 5,
    };
    report.classes = vec![class(members, 0.1), class(vec![elsewhere()], 1.2)];
    // Each member with the quarter turn the fit gives it: the rule's
    // here, none of them a twin held another way up.
    for member in report.classes.iter_mut().flat_map(|c| &mut c.members) {
        member.upright = QuarterTurn::Plus90;
    }
    // Each V6 reading's field 12 px from the best's, as Pat's numbers
    // move a seam pixel 12 to 32 px along the seam (8.2).
    let row = |reading: Reading, px: f64, apart_px: f64| ReadingRow {
        reading,
        residual_px: px,
        along_px: px,
        set_residuals_px: vec![px; 5],
        apart_px,
    };
    let mut readings = vec![row(Reading::V6(reading()), 0.1, 0.0)];
    readings.push(row(Reading::V3, 0.9, f64::NAN));
    for v6 in V6Reading::all().filter(|v6| *v6 != reading()) {
        let px = if v6 == V6Reading::RADIAL_ONLY {
            0.8
        } else {
            0.7
        };
        readings.push(row(Reading::V6(v6), px, 12.0));
    }
    report.judge = Some(Judge {
        readings,
        class: Some(0),
        extrinsics: found().extrinsics,
        fitted_under: None,
        tolerance_deg: 0.05,
        tolerances_deg: [0.05; 3],
    });
    report.upright = Some(UprightRow {
        choice: Some(QuarterTurn::Plus90),
        turns: QuarterTurn::all()
            .map(|turn| horizon(turn, turn == QuarterTurn::Plus90))
            .collect(),
        registration: Some(Registration {
            rotation_deg: [0.0, 0.3, 0.0],
            angle_deg: 0.3,
            ncc: 0.9,
        }),
    });
    let other = V6Reading::all()
        .find(|v6| *v6 != reading() && *v6 != V6Reading::RADIAL_ONLY)
        .unwrap();
    report.questions = vec![
        ruled(QuestionId::Gross, None, true),
        ranked(
            QuestionId::Q2b,
            [Binding::Direct, Binding::Reversed].map(Answer::Binding),
            [0.1, 1.5],
        ),
        ranked(
            QuestionId::Q5,
            [reading(), other].map(Answer::Reading),
            [0.1, 0.7],
        ),
        ranked(QuestionId::Q6, [0, 1].map(Answer::Class), [0.1, 1.2]),
        ranked(
            QuestionId::V3V6,
            [Generation::V6, Generation::V3].map(Answer::Generation),
            [0.1, 0.9],
        ),
        ranked(
            QuestionId::Tz,
            [TranslationConv::AsStored, TranslationConv::CameraCentre].map(Answer::Tz),
            [0.1, 0.9],
        ),
        ruled(
            QuestionId::Upright,
            Some(Answer::Upright(QuarterTurn::Plus90)),
            true,
        ),
    ];
    report
}

/// `report` with its questions in [`QuestionId::ALL`]'s order and the
/// decisiveness rule's conditions worked from its numbers.
fn judged(mut report: FitReport) -> FitReport {
    let place = |id: QuestionId| QuestionId::ALL.iter().position(|other| *other == id);
    report.questions.sort_by_key(|q| place(q.id));
    fit::rejudge(&report, &FitTest::default())
}

/// Take 14 as a fit reports it: a tripod in the open, every direction
/// determined, the scale at C's reading and the tripod at 1.5 m.
fn take_14() -> FitReport {
    let mut report = fitted(Kind::Open, vec![twin(), found()]);
    report.tripod_height_m = Some(1.5);
    let param = |id: ParamId, value: f64, sigma: f64| Param {
        id,
        value,
        se: sigma,
        spread: sigma,
        sigma,
    };
    report.fine = Some(Fine {
        params: vec![
            param(ParamId::RotationX, 0.01, 0.004),
            param(ParamId::RotationY, -0.01, 0.004),
            param(ParamId::RotationZ, 0.0, 0.003),
            param(ParamId::Scale, 1.0004, 0.0003),
            param(ParamId::Height, 1.52, 0.03),
        ],
        covariance: vec![0.0; 16],
        depth: SceneDepth::Ground {
            h_m: 1.5,
            down: DVec3::NEG_Y,
        },
        depths_by_canvas: Vec::new(),
        sector_across_deg: vec![0.02; fit::SECTORS],
        median_residual_px: 0.1,
        undetermined: Vec::new(),
    });
    report.questions.extend([
        ruled(QuestionId::Usable, None, true),
        ruled(QuestionId::Q4, Some(Answer::Canvas(CanvasMap::C)), true),
        ruled(QuestionId::Floor, None, true),
    ]);
    report
}

/// Clip 8 as a fit reports it: a wall 1.5 m off, q free in each sector
/// (0.67 m⁻¹ at the median), both tilts open, so that the best class
/// holds a member that differs only in tilt; no record 2 registered.
fn clip_8() -> FitReport {
    let mut report = fitted(Kind::Wall, vec![tilted(), twin(), found()]);
    report.fine = Some(Fine {
        params: Vec::new(),
        covariance: Vec::new(),
        depth: SceneDepth::Sectors(vec![0.67; fit::SECTORS]),
        depths_by_canvas: Vec::new(),
        sector_across_deg: vec![0.02; fit::SECTORS],
        median_residual_px: 0.1,
        undetermined: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    });
    if let Some(row) = &mut report.upright {
        row.registration = None;
    }
    report
}

/// Clip 10's frames at rest: as clip 8 reports, on [`Kind::Turn`].
fn clip_10() -> FitReport {
    FitReport {
        kind: Kind::Turn,
        ..clip_8()
    }
}

/// The rules as takes 14 and 15 are judged.
fn rules() -> Rules {
    Rules {
        provisional: false,
        evidence: "docs/formats/insta360.md, the fit report of take 14".to_owned(),
        tripod_height_m: Some(1.5),
        clear_to_10m: Some(true),
        scale_settled: true,
    }
}

/// The rules as clips 8 to 10 stand in for the takes.
fn stand_in() -> Rules {
    Rules {
        provisional: true,
        evidence: "docs/formats/insta360.md, the fit reports of clips 8 and 10".to_owned(),
        tripod_height_m: None,
        clear_to_10m: None,
        scale_settled: false,
    }
}

/// The rule that spoke on `id`.
fn fired(entry: &Entry, id: QuestionId) -> Result<&fit::Fired, String> {
    entry
        .fired
        .iter()
        .find(|fired| fired.question == id)
        .ok_or(format!("{id:?} didn't speak"))
}

/// Whether `id`'s rule came out as `outcome`, or how it came out.
fn says(entry: &Entry, id: QuestionId, outcome: Outcome) -> Result<(), String> {
    let fired = fired(entry, id)?;
    if fired.outcome == outcome {
        Ok(())
    } else {
        Err(format!("{id:?} is {:?}: {}", fired.outcome, fired.text))
    }
}

/// `id`'s question in a report.
fn q(report: &mut FitReport, id: QuestionId) -> &mut Question {
    report.questions.iter_mut().find(|q| q.id == id).unwrap()
}

/// The verdict on a take of two headings that report alike.
fn of_take(heading: &FitReport, rules: &Rules) -> Entry {
    let heading = judged(heading.clone());
    verdict(&heading, Some(&heading), rules)
}

// A seeded generator of reports that hold anything.

/// xorshift64*.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// One of 0 to `n` − 1.
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 33) as usize % n
    }

    fn coin(&mut self) -> bool {
        self.below(2) == 1
    }

    /// A number a report could hold or a broken one could: the rules'
    /// thresholds and the values beside them, NaN, the infinities, and
    /// anything from −2 to 2.
    fn float(&mut self) -> f64 {
        const NAMED: [f64; 24] = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.0,
            -0.0,
            -1.0,
            1e-12,
            0.05,
            0.29,
            0.3,
            0.4,
            0.59,
            0.6,
            0.8,
            0.9,
            1.0,
            1.0025,
            1.012,
            1.49,
            1.5,
            1.51,
            5.0,
            180.0,
            1e300,
        ];
        match self.below(3) {
            0 => NAMED[self.below(NAMED.len())],
            1 => self.below(4001) as f64 / 1000.0 - 2.0,
            _ => self.below(2001) as f64 / 1000.0,
        }
    }

    fn option<T>(&mut self, of: impl FnOnce(&mut Rng) -> T) -> Option<T> {
        self.coin().then(|| of(self))
    }

    fn list<T>(&mut self, most: usize, mut of: impl FnMut(&mut Rng) -> T) -> Vec<T> {
        (0..self.below(most + 1)).map(|_| of(self)).collect()
    }

    fn quarter(&mut self) -> QuarterTurn {
        QuarterTurn::all().nth(self.below(4)).unwrap()
    }

    fn v6(&mut self) -> V6Reading {
        V6Reading::all().nth(self.below(21)).unwrap()
    }

    fn canvas(&mut self) -> CanvasMap {
        match self.below(4) {
            0 => CanvasMap::A,
            1 => CanvasMap::B,
            2 => CanvasMap::C,
            _ => CanvasMap::Fitted {
                scale: self.float(),
            },
        }
    }

    fn vec3(&mut self) -> [f64; 3] {
        [self.float(), self.float(), self.float()]
    }

    fn extrinsics(&mut self) -> Extrinsics {
        if self.below(4) == 0 {
            Extrinsics::Fitted {
                relative: DQuat::from_xyzw(self.float(), self.float(), self.float(), self.float()),
                translation_m: DVec3::from(self.vec3()),
            }
        } else {
            Extrinsics::Stored(EulerConv::all().nth(self.below(1152)).unwrap())
        }
    }

    fn geometry(&mut self) -> Geometry {
        Geometry {
            binding: Binding::all().nth(self.below(2)).unwrap(),
            canvas: self.canvas(),
            extrinsics: self.extrinsics(),
            turn: TurnAxis::all().nth(self.below(2)).unwrap(),
            tz: TranslationConv::all().nth(self.below(2)).unwrap(),
            upright: self.quarter(),
            generation: Generation::all().nth(self.below(2)).unwrap(),
            v6: self.v6(),
            status: [
                Status::Provisional,
                Status::Settled,
                Status::Fitted,
                Status::User,
            ][self.below(4)],
            evidence: format!("evidence {}", self.below(10)),
        }
    }

    fn answer(&mut self) -> Answer {
        match self.below(8) {
            0 => Answer::Class(self.below(5)),
            1 => Answer::Binding(Binding::all().nth(self.below(2)).unwrap()),
            2 => Answer::Canvas(self.canvas()),
            3 => Answer::Generation(Generation::all().nth(self.below(2)).unwrap()),
            4 => Answer::Reading(self.v6()),
            5 => Answer::Tz(TranslationConv::all().nth(self.below(2)).unwrap()),
            6 => Answer::Upright(self.quarter()),
            _ => Answer::Track(self.below(3) as u8),
        }
    }

    /// The answer `id`'s question would name, more often than not.
    fn answer_to(&mut self, id: QuestionId) -> Answer {
        if self.below(4) == 0 {
            return self.answer();
        }
        match id {
            QuestionId::Q2b => Answer::Binding(Binding::all().nth(self.below(2)).unwrap()),
            QuestionId::Q4 => Answer::Canvas(self.canvas()),
            QuestionId::Q5 => Answer::Reading(self.v6()),
            QuestionId::Q6 => Answer::Class(self.below(5)),
            QuestionId::V3V6 => Answer::Generation(Generation::all().nth(self.below(2)).unwrap()),
            QuestionId::Tz => Answer::Tz(TranslationConv::all().nth(self.below(2)).unwrap()),
            QuestionId::Upright => Answer::Upright(self.quarter()),
            QuestionId::Usable | QuestionId::Gross | QuestionId::Q2a | QuestionId::Floor => {
                self.answer()
            }
        }
    }

    fn question(&mut self, id: QuestionId) -> Question {
        Question {
            id,
            best: self.option(|rng| rng.answer_to(id)),
            runner_up: self.option(|rng| rng.answer_to(id)),
            best_px: self.float(),
            runner_up_px: self.float(),
            sigma_px: self.float(),
            wins: self.below(7),
            sets: self.below(7),
            conditions: [self.coin(), self.coin(), self.coin()],
            allowance_deg: self.float(),
            settled: self.below(3) > 0,
        }
    }

    fn horizon(&mut self) -> UprightTurn {
        UprightTurn {
            turn: self.quarter(),
            horizon: Horizon {
                tilt_deg: self.float(),
                upper_over_lower: self.float(),
                level: DQuat::IDENTITY,
            },
        }
    }

    fn depth(&mut self) -> SceneDepth {
        match self.below(4) {
            0 => SceneDepth::Far,
            1 => SceneDepth::Uniform(self.float()),
            2 => SceneDepth::Sectors(self.list(24, Rng::float)),
            _ => SceneDepth::Ground {
                h_m: self.float(),
                down: DVec3::from(self.vec3()),
            },
        }
    }

    /// A report that holds anything: any part absent or empty, any
    /// number broken, a class named that isn't there, a question asked
    /// twice or with another question's answer.
    fn report(&mut self) -> FitReport {
        let kind = [Kind::Open, Kind::Wall, Kind::Turn, Kind::Cover][self.below(4)];
        let mut report = FitReport::new(kind, self.geometry());
        report.tripod_height_m = self.option(Rng::float);
        report.gross = self.option(|rng| Gross {
            space: rng.below(5000),
            dropped: rng.below(5000),
            scored: rng.below(5000),
            frames: Vec::new(),
            best_ncc: rng.float(),
            survivors: rng.below(5),
            ranking: rng.list(3, |rng| Ranked {
                geometry: rng.geometry(),
                ncc: rng.float(),
                relative_deg: rng.vec3(),
            }),
        });
        report.classes = self.list(3, |rng| Class {
            members: rng.list(3, Rng::geometry),
            relative_deg: rng.vec3(),
            residual_px: rng.float(),
            set_residuals_px: rng.list(5, Rng::float),
            wins: rng.below(6),
        });
        report.fine = self.option(|rng| Fine {
            params: rng.list(5, |rng| Param {
                id: [
                    ParamId::RotationX,
                    ParamId::RotationZ,
                    ParamId::Scale,
                    ParamId::CentreX,
                    ParamId::Height,
                ][rng.below(5)],
                value: rng.float(),
                se: rng.float(),
                spread: rng.float(),
                sigma: rng.float(),
            }),
            covariance: rng.list(4, Rng::float),
            depth: rng.depth(),
            depths_by_canvas: Vec::new(),
            sector_across_deg: rng.list(24, Rng::float),
            median_residual_px: rng.float(),
            undetermined: rng.list(2, Rng::vec3),
        });
        report.judge = self.option(|rng| Judge {
            readings: rng.list(4, |rng| ReadingRow {
                reading: if rng.below(4) == 0 {
                    Reading::V3
                } else {
                    Reading::V6(rng.v6())
                },
                residual_px: rng.float(),
                along_px: rng.float(),
                set_residuals_px: rng.list(5, Rng::float),
                apart_px: rng.float(),
            }),
            class: rng.option(|rng| rng.below(4)),
            extrinsics: rng.extrinsics(),
            fitted_under: rng.option(Rng::geometry),
            tolerance_deg: rng.float(),
            tolerances_deg: rng.vec3(),
        });
        for id in QuestionId::ALL {
            for _ in 0..[0, 1, 1, 1, 2][self.below(5)] {
                report.questions.push(self.question(id));
            }
        }
        report.upright = self.option(|rng| UprightRow {
            choice: rng.option(Rng::quarter),
            turns: rng.list(4, Rng::horizon),
            registration: rng.option(|rng| Registration {
                rotation_deg: rng.vec3(),
                angle_deg: rng.float(),
                ncc: rng.float(),
            }),
        });
        report.cover = self.option(|rng| Cover {
            early: [rng.float(), rng.float()],
            late: [rng.float(), rng.float()],
        });
        report
    }

    fn rules(&mut self) -> Rules {
        Rules {
            provisional: self.coin(),
            evidence: "docs/formats/insta360.md".to_owned(),
            tripod_height_m: self.option(Rng::float),
            clear_to_10m: self.option(Rng::coin),
            scale_settled: self.coin(),
        }
    }
}

/// What every entry holds, whatever its reports: this build's version;
/// each rule at most once, in [`QuestionId::ALL`]'s order; unstitchable
/// exactly where every clip that asked the gross rule fails it, and then
/// the base as given with the gross rule alone; and otherwise the fit's
/// own extrinsics, whether or not a question stays open: those of a
/// member of the class stage J names, or stage J's own where it names
/// none; or, where Q2b's rule keeps another binding than that class's,
/// those of a member of that binding in the best class that has one.
/// A settled status comes with no open rule, never from stand-ins, and
/// with an evidence that names no question open ([`none_open`]).
fn holds(
    entry: &Entry,
    primary: &FitReport,
    second: Option<&FitReport>,
    rules: &Rules,
) -> Result<(), String> {
    if entry.version != fit::VERSION {
        return Err(format!("version {}", entry.version));
    }
    let places: Vec<usize> = entry
        .fired
        .iter()
        .map(|fired| {
            let at = |id: &QuestionId| *id == fired.question;
            QuestionId::ALL.iter().position(at).unwrap()
        })
        .collect();
    if !places.windows(2).all(|pair| pair[0] < pair[1]) {
        return Err(format!("the rules spoke out of order: {places:?}"));
    }
    let gross = |report: &FitReport| Some(report.question(QuestionId::Gross)?.settled);
    let asked: Vec<bool> = [Some(primary), second]
        .into_iter()
        .flatten()
        .filter_map(gross)
        .collect();
    let failed = !asked.is_empty() && asked.iter().all(|pass| !pass);
    if entry.stitchable == failed {
        return Err(format!(
            "stitchable {} with the gross rule at {asked:?}",
            entry.stitchable
        ));
    }
    if failed {
        let alone = entry.fired.len() == 1 && entry.fired[0].outcome == Outcome::Redirect;
        // NaN isn't equal to itself, so the geometries are compared as
        // they print.
        let as_given = format!("{:?}", entry.geometry) == format!("{:?}", primary.base);
        return if as_given && alone {
            Ok(())
        } else {
            Err("a failed gross rule didn't keep the base as given".to_owned())
        };
    }
    // The clip the rules read: the second where the first alone fails.
    let first = match second {
        Some(second) if gross(primary) == Some(false) => second,
        _ => primary,
    };
    if let Some(judge) = &first.judge {
        let named = judge.class.and_then(|class| first.classes.get(class));
        let got = entry.geometry.extrinsics;
        let same = |a: &Extrinsics, b: &Extrinsics| format!("{a:?}") == format!("{b:?}");
        // The best class with a member of the entry's binding: the one
        // a member is taken from again when Q2b's rule keeps a binding
        // the named class isn't of.
        let kept = entry.geometry.binding;
        let residual = |class: &Class| match class.residual_px.is_nan() {
            true => f64::INFINITY,
            false => class.residual_px,
        };
        let rebound = first
            .classes
            .iter()
            .filter(|class| class.members.iter().any(|m| m.binding == kept))
            .min_by(|a, b| residual(a).total_cmp(&residual(b)));
        let of_kept = |m: &Geometry| m.binding == kept && same(&m.extrinsics, &got);
        let fits = match named.filter(|class| !class.members.is_empty()) {
            Some(class) => {
                class.members.iter().any(|m| same(&m.extrinsics, &got))
                    || rebound.is_some_and(|class| class.members.iter().any(of_kept))
            }
            None => same(&judge.extrinsics, &got),
        };
        if !fits {
            return Err(format!(
                "the entry's extrinsics {got:?} aren't the fit's own outcome"
            ));
        }
    }
    let open = entry.fired.iter().any(|f| f.outcome == Outcome::Open);
    if entry.geometry.status == Status::Settled && primary.base.status != Status::Settled {
        if open || rules.provisional {
            return Err("settled with a rule open, or from stand-ins".to_owned());
        }
        if let Err(open) = none_open(&entry.geometry.evidence) {
            return Err(format!("settled, with an evidence that says {open:?}"));
        }
    }
    Ok(())
}

/// A verdict that keeps the placeholder wherever a question stays open:
/// what "there is always an entry" rules out.
fn timid(primary: &FitReport, second: Option<&FitReport>, rules: &Rules) -> Entry {
    let entry = verdict(primary, second, rules);
    if entry.fired.iter().any(|f| f.outcome == Outcome::Open) {
        Entry {
            geometry: primary.base.clone(),
            ..entry
        }
    } else {
        entry
    }
}

/// How many cases the property runs: `PROPTEST_CASES`, or 256.
fn cases() -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// [`verdict_always_returns_an_entry`]'s cases.
    fn verdict_always_returns_an_entry_cases(seed in any::<u64>(), two in any::<bool>()) {
        let mut rng = Rng(seed | 1);
        let primary = rng.report();
        let second = two.then(|| rng.report());
        let rules = rng.rules();
        let entry = verdict(&primary, second.as_ref(), &rules);
        let held = holds(&entry, &primary, second.as_ref(), &rules);
        prop_assert!(held.is_ok(), "{}", held.unwrap_err());
        // And on the clip's own second scene, where more settles.
        let entry = verdict(&primary, Some(&primary), &rules);
        let held = holds(&entry, &primary, Some(&primary), &rules);
        prop_assert!(held.is_ok(), "{}", held.unwrap_err());
    }
}

/// Whatever the reports hold, NaN and empty parts included, `verdict`
/// returns an entry, at `fit::VERSION`, and never panics; and the entry
/// is the fit's own outcome wherever the gross rule holds ([`holds`]),
/// over [`cases`] seeded pairs of reports. A failing seed is kept in
/// `proptest-regressions`. The control is [`timid`], a verdict that
/// keeps the placeholder on any open question, on take 14 with its two
/// best classes too close to tell apart. Its time is the fit tests'.
#[test]
fn verdict_always_returns_an_entry() {
    let _time = timed("verdict_always_returns_an_entry");
    verdict_always_returns_an_entry_cases();
}

/// [`verdict_always_returns_an_entry`]'s control, and its check on the
/// hand-written reports: an entry of a take whose class isn't decisive
/// still holds the best class's simplest member, and [`timid`], which
/// keeps the placeholder there, fails the property's own check.
#[test]
fn a_verdict_that_keeps_the_placeholder_fails_the_property() {
    let _time = timed("a_verdict_that_keeps_the_placeholder_fails_the_property");
    let mut close = take_14();
    q(&mut close, QuestionId::Q6).runner_up_px = 0.3;
    let close = judged(close);
    let entry = verdict(&close, Some(&close), &rules());
    assert_eq!(says(&entry, QuestionId::Q6, Outcome::Open), Ok(()));
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);
    assert_eq!(entry.geometry.status, Status::Provisional);
    assert_eq!(holds(&entry, &close, Some(&close), &rules()), Ok(()));
    let kept = timid(&close, Some(&close), &rules());
    let why = must_fail(
        "a verdict that keeps the placeholder on an open question",
        holds(&kept, &close, Some(&close), &rules()),
    );
    assert!(why.contains("aren't the fit's own outcome"), "{why}");
    // The generator reaches every outcome and both kinds of entry.
    let mut seen = [0usize; 5];
    for seed in 0..2000u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (primary, rules) = (rng.report(), rng.rules());
        let entry = verdict(&primary, Some(&primary), &rules);
        for fired in &entry.fired {
            seen[fired.outcome as usize] += 1;
        }
        seen[3 + usize::from(entry.stitchable)] += 1;
    }
    assert!(seen.iter().all(|n| *n > 50), "{seen:?}");
}

/// Each of 8.6's rows settles on a report that meets its "settled
/// when", redirects on one that meets its "redirect when", and stays
/// open on neither. Each row's control is the same report with one
/// number moved across the row's threshold, on which the row's settled
/// check must fail; the tz row's is the stored translation negated,
/// under which the sectors' q comes out negative.
#[test]
fn each_rule_settles_or_redirects_as_8_6_says() {
    let _time = timed("each_rule_settles_or_redirects_as_8_6_says");
    use Outcome::{Open, Redirect, Settled};
    use QuestionId as Id;

    // Take 14, two headings alike: every row it speaks to settles, and
    // the entry is the simplest member of the class, settled.
    let entry = of_take(&take_14(), &rules());
    for id in [
        Id::Usable,
        Id::Gross,
        Id::Q2b,
        Id::Q4,
        Id::Q5,
        Id::Q6,
        Id::V3V6,
        Id::Floor,
        Id::Upright,
    ] {
        assert_eq!(says(&entry, id, Settled), Ok(()));
    }
    let want = Geometry {
        upright: QuarterTurn::Plus90,
        status: Status::Settled,
        evidence: entry.geometry.evidence.clone(),
        ..found()
    };
    assert_eq!(entry.geometry, want);
    assert!(entry.stitchable);
    assert!(
        entry.geometry.evidence.ends_with(&rules().evidence),
        "{}",
        entry.geometry.evidence
    );
    // The translation's row is clip 8's: take 14 doesn't speak to it.
    assert!(fired(&entry, Id::Tz).is_err());

    // A row's control: `moved` crosses its threshold, and the row's
    // settled check fails with `outcome` instead.
    let crossed = |name: &str, moved: &FitReport, rules: &Rules, id: Id, outcome: Outcome| {
        let entry = of_take(moved, rules);
        let why = must_fail(name, says(&entry, id, Settled));
        assert_eq!(says(&entry, id, outcome), Ok(()), "{name}: {why}");
        entry
    };

    // The usable take: each thing it asks for, taken away in turn.
    let mut few = take_14();
    q(&mut few, Id::Usable).settled = false;
    let entry = crossed(
        "a side with 11 valid bins",
        &few,
        &rules(),
        Id::Usable,
        Redirect,
    );
    // An unusable take settles nothing it was asked.
    for id in [Id::Q2b, Id::Q4, Id::Q5, Id::Q6] {
        assert_eq!(says(&entry, id, Open), Ok(()));
    }
    assert_eq!(entry.geometry.status, Status::Provisional);
    let mut tilted_horizon = take_14();
    for turn in &mut tilted_horizon.upright.as_mut().unwrap().turns {
        turn.horizon.tilt_deg = turn.horizon.tilt_deg.max(5.1);
    }
    crossed(
        "the horizon 5.1° off level",
        &tilted_horizon,
        &rules(),
        Id::Usable,
        Redirect,
    );
    let no_height = Rules {
        tripod_height_m: None,
        ..rules()
    };
    crossed(
        "a note without the tripod's height",
        &take_14(),
        &no_height,
        Id::Usable,
        Redirect,
    );
    let not_clear = Rules {
        clear_to_10m: Some(false),
        ..rules()
    };
    let entry = crossed(
        "something nearer than 10 m",
        &take_14(),
        &not_clear,
        Id::Usable,
        Redirect,
    );
    assert!(fired(&entry, Id::Usable).unwrap().text.contains("10 m"));
    // One heading alone: no second one, and no condition 4.
    let one = judged(take_14());
    let entry = verdict(&one, None, &rules());
    must_fail(
        "take 14 with one heading",
        says(&entry, Id::Usable, Settled),
    );
    must_fail(
        "condition 4 with no second scene",
        says(&entry, Id::Q6, Settled),
    );
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);

    // Q2a, from take 15's lumas beside a fit's report.
    let covered = |early: [f64; 2]| {
        let mut take = take_14();
        take.cover = Some(Cover {
            early,
            late: [100.0, 100.0],
        });
        take
    };
    let entry = of_take(&covered([29.0, 80.0]), &rules());
    assert_eq!(says(&entry, Id::Q2a, Settled), Ok(()));
    assert!(fired(&entry, Id::Q2a).unwrap().text.starts_with("track 0"));
    let entry = of_take(&covered([95.0, 10.0]), &rules());
    assert!(fired(&entry, Id::Q2a).unwrap().text.starts_with("track 1"));
    crossed(
        "a lens at 30 % of its later luma",
        &covered([30.0, 80.0]),
        &rules(),
        Id::Q2a,
        Redirect,
    );
    crossed(
        "the other lens at 79 %",
        &covered([29.0, 79.0]),
        &rules(),
        Id::Q2a,
        Redirect,
    );
    crossed(
        "both lenses covered",
        &covered([10.0, 10.0]),
        &rules(),
        Id::Q2a,
        Redirect,
    );
    // A cover report alone speaks to Q2a and nothing else.
    let mut alone = FitReport::new(Kind::Cover, base());
    alone.cover = covered([29.0, 80.0]).cover;
    let entry = verdict(&alone, None, &rules());
    assert_eq!(entry.fired.len(), 1);
    assert_eq!(says(&entry, Id::Q2a, Settled), Ok(()));
    assert_eq!(
        Geometry {
            evidence: base().evidence,
            ..entry.geometry.clone()
        },
        base()
    );

    // Q2b: the runner-up inside condition 2's margin (0.4 px at a best
    // of 0.1) is indistinguishable, and Reversed is kept.
    let mut near = take_14();
    q(&mut near, Id::Q2b).runner_up_px = 0.39;
    let entry = crossed(
        "the swapped binding 0.29 px behind",
        &near,
        &rules(),
        Id::Q2b,
        Redirect,
    );
    assert_eq!(entry.geometry.binding, Binding::Reversed);
    assert!(
        entry
            .geometry
            .evidence
            .contains("indistinguishable at the seam"),
        "{}",
        entry.geometry.evidence
    );
    // Told apart, but on 3 sets of 5: open, and the fit's own binding.
    let mut unsure = take_14();
    q(&mut unsure, Id::Q2b).wins = 3;
    let entry = crossed(
        "the binding winning 3 sets of 5",
        &unsure,
        &rules(),
        Id::Q2b,
        Open,
    );
    assert_eq!(entry.geometry.binding, Binding::Direct);
    assert!(
        fired(&entry, Id::Q2b)
            .unwrap()
            .text
            .starts_with("best of 2, not decisive")
    );

    // Q4: the scale at A's reading settles A; between the readings it
    // is the fitted scale; a height 20 % off Pat's leaves it open.
    let named = |canvas: CanvasMap, settled: bool| {
        let mut take = take_14();
        *q(&mut take, Id::Q4) = ruled(Id::Q4, Some(Answer::Canvas(canvas)), settled);
        take
    };
    let entry = of_take(&named(CanvasMap::A, true), &rules());
    assert_eq!(says(&entry, Id::Q4, Settled), Ok(()));
    assert_eq!(entry.geometry.canvas, CanvasMap::A);
    assert_eq!(entry.geometry.status, Status::Settled);
    let between = named(CanvasMap::Fitted { scale: 1.006 }, false);
    let entry = crossed("a scale of 1.006", &between, &rules(), Id::Q4, Redirect);
    assert_eq!(entry.geometry.canvas, CanvasMap::Fitted { scale: 1.006 });
    assert_eq!(entry.geometry.status, Status::Fitted);
    // Q4 naming A and left open by its own rule. The verdict reads its
    // `settled` alone; why the scale rule leaves it open, a scale
    // correlated with a tilt or one within 5σ of another reading, is
    // held by judge.rs's own tests of that rule.
    let correlated = named(CanvasMap::A, false);
    let entry = crossed(
        "Q4 naming A, left open by its own rule",
        &correlated,
        &rules(),
        Id::Q4,
        Open,
    );
    assert_eq!(entry.geometry.canvas, CanvasMap::C);
    // Q4 has a rule of its own and holds none of conditions 1 to 3: what
    // it failed is that rule, and is worded so.
    let own_rule = |entry: &Entry, id: Id| {
        let text = &fired(entry, id).unwrap().text;
        if text.contains("its own rule doesn't hold") && !text.contains("fails condition") {
            Ok(())
        } else {
            Err(text.clone())
        }
    };
    assert_eq!(own_rule(&entry, Id::Q4), Ok(()));
    let tall = Rules {
        tripod_height_m: Some(1.9),
        ..rules()
    };
    let entry = crossed("a tripod Pat calls 1.9 m", &take_14(), &tall, Id::Q4, Open);
    assert_eq!(entry.geometry.canvas, CanvasMap::C);
    // Condition 4: the second heading reading as the other map.
    let (one, other) = (judged(take_14()), judged(named(CanvasMap::A, true)));
    let entry = verdict(&one, Some(&other), &rules());
    must_fail(
        "two headings naming two maps",
        says(&entry, Id::Q4, Settled),
    );

    // Q6: no class predicting the rotation is the fitted extrinsics;
    // a class with open directions is the gross class, redirected;
    // a runner-up inside the margin is the best class, open.
    let mut outside = take_14();
    let measured = Extrinsics::Fitted {
        relative: DQuat::from_rotation_y(3.15),
        translation_m: DVec3::new(0.0, 0.0, -0.03),
    };
    // The rotation was measured on a reversed group, and under the
    // up-and-down rule the rig the extrinsics build holds the nadir
    // below it at no quarter turn, while the best class's first member
    // is direct and was given a quarter turn for a rig with its stored
    // angles.
    let fitted_under = |binding: Binding, upright: QuarterTurn| Geometry {
        binding,
        extrinsics: measured,
        upright,
        status: Status::Fitted,
        ..twin()
    };
    let stage_j = outside.judge.as_mut().unwrap();
    (stage_j.class, stage_j.extrinsics, stage_j.fitted_under) = (
        None,
        measured,
        Some(fitted_under(Binding::Reversed, QuarterTurn::Zero)),
    );
    assert_eq!(
        (
            outside.classes[0].members[0].binding,
            outside.classes[0].members[0].upright
        ),
        (Binding::Direct, QuarterTurn::Plus90)
    );
    let entry = crossed(
        "a rotation no candidate predicts",
        &outside,
        &rules(),
        Id::Q6,
        Redirect,
    );
    assert_eq!(entry.geometry.extrinsics, measured);
    assert_eq!(entry.geometry.status, Status::Fitted);
    let text = &fired(&entry, Id::Q6).unwrap().text;
    assert!(
        text.contains("within 0.050° about X, 0.050° about Y and 0.050° about Z,"),
        "{text}"
    );
    let read_under = |entry: &Entry| (entry.geometry.binding, entry.geometry.upright);
    assert_eq!(
        read_under(&entry),
        (Binding::Reversed, QuarterTurn::Zero),
        "{entry:?}"
    );
    // Control: read under the best class's first member, as the entry
    // was before.
    let mut as_before = outside.clone();
    as_before.judge.as_mut().unwrap().fitted_under =
        Some(fitted_under(Binding::Direct, QuarterTurn::Plus90));
    let before = of_take(&as_before, &rules());
    must_fail(
        "a fitted entry read under the best class's first member",
        read_under(&before) == (Binding::Reversed, QuarterTurn::Zero),
    );
    let mut tilts_open = take_14();
    tilts_open.fine.as_mut().unwrap().undetermined = vec![[1.0, 0.0, 0.0]];
    let entry = crossed(
        "a tilt the take leaves open",
        &tilts_open,
        &rules(),
        Id::Q6,
        Redirect,
    );
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);
    assert_eq!(entry.geometry.status, Status::Provisional);
    let mut close = take_14();
    q(&mut close, Id::Q6).runner_up_px = 0.39;
    let entry = crossed(
        "a second class 0.29 px behind",
        &close,
        &rules(),
        Id::Q6,
        Open,
    );
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);
    assert!(
        fired(&entry, Id::Q6)
            .unwrap()
            .text
            .starts_with("best of 2 classes, not decisive")
    );
    // The wording's control: Q6 is the decisiveness rule's, and what it
    // failed is condition 2.
    let why = must_fail("Q6 worded as a rule of its own", own_rule(&entry, Id::Q6));
    assert!(why.contains("it fails condition 2"), "{why}");
    // The simplest member is by its signs and the rest, not by its
    // place: with the twin alone the entry is the twin.
    let mut only_twin = take_14();
    only_twin.classes[0].members = vec![twin()];
    let entry = of_take(&only_twin, &rules());
    assert_eq!(entry.geometry.extrinsics, twin().extrinsics);
    // The halving test is the row's own: a far candidate at 0.5 of the
    // best NCC passes it and one at 0.51 doesn't.
    let mut rival = take_14();
    rival.gross.as_mut().unwrap().ranking[1].ncc = 0.45;
    assert_eq!(says(&of_take(&rival, &rules()), Id::Q6, Settled), Ok(()));
    rival.gross.as_mut().unwrap().ranking[1].ncc = 0.46;
    crossed(
        "a far candidate at 0.51 of the best NCC",
        &rival,
        &rules(),
        Id::Q6,
        Open,
    );

    // Q5: a best reading over the residual floor fits nothing listed;
    // readings whose predicted fields lie within σ's floor of the
    // best's aren't measurable; readings whose fields differ, with the
    // residuals inside the margin, are open whether or not any is told
    // from the best.
    let mut misfit = take_14();
    (
        q(&mut misfit, Id::Q5).best_px,
        q(&mut misfit, Id::Q5).runner_up_px,
    ) = (1.51, 4.0);
    let entry = crossed(
        "a best reading at 1.51 px",
        &misfit,
        &rules(),
        Id::Q5,
        Redirect,
    );
    let text = &fired(&entry, Id::Q5).unwrap().text;
    assert!(
        text.starts_with("no listed reading fits, residual 1.51 px"),
        "{text}"
    );
    assert_eq!(entry.geometry.v6, reading());
    // The residual floor's branch is named where the floor's rule
    // redirects, and not where it holds, as it does here.
    let names_floor = |entry: &Entry| {
        let text = &fired(entry, Id::Q5).unwrap().text;
        text.contains("the residual floor's branch follows")
    };
    assert!(!names_floor(&entry), "{text}");
    let mut misfit_rough = misfit.clone();
    q(&mut misfit_rough, Id::Floor).settled = false;
    let rough_entry = of_take(&misfit_rough, &rules());
    assert_eq!(says(&rough_entry, Id::Floor, Redirect), Ok(()));
    must_fail(
        "a floor that redirects left unnamed",
        !names_floor(&rough_entry),
    );
    // 21 readings within 0.29 px, 5.8σ at σ's floor, whose fields lie
    // 12 px apart: the residuals don't tell them, and the seam could.
    let mut flat = take_14();
    for row in &mut flat.judge.as_mut().unwrap().readings {
        row.residual_px = row.residual_px.min(0.39);
    }
    q(&mut flat, Id::Q5).runner_up_px = 0.39;
    let entry = crossed(
        "21 readings within 0.29 px, their fields 12 px apart",
        &flat,
        &rules(),
        Id::Q5,
        Open,
    );
    let text = &fired(&entry, Id::Q5).unwrap().text;
    assert!(text.starts_with("best of 21, not decisive"), "{text}");
    assert_eq!(entry.geometry.v6, reading());
    assert_eq!(entry.geometry.status, Status::Provisional);
    // Control: the same residuals with every reading's field within
    // σ's floor of the best's, where d5 to d12 aren't measurable.
    let alike = |apart_px: f64| {
        let mut alike = flat.clone();
        for row in &mut alike.judge.as_mut().unwrap().readings {
            if matches!(row.reading, Reading::V6(_)) && row.apart_px > 0.0 {
                row.apart_px = apart_px;
            }
        }
        alike
    };
    let entry = of_take(&alike(0.049), &rules());
    must_fail(
        "Q5 open with the readings' fields 0.049 px apart",
        says(&entry, Id::Q5, Open),
    );
    assert_eq!(says(&entry, Id::Q5, Redirect), Ok(()));
    let text = &fired(&entry, Id::Q5).unwrap().text;
    assert!(
        text.starts_with("d5 to d12 not measurable at the seam on this unit"),
        "{text}"
    );
    assert_eq!(entry.geometry.v6, V6Reading::RADIAL_ONLY);
    // Past the floor, or unknown, the fields may tell the readings.
    for apart_px in [0.051, f64::NAN] {
        let entry = of_take(&alike(apart_px), &rules());
        assert_eq!(says(&entry, Id::Q5, Open), Ok(()), "{apart_px}");
    }
    let mut two_lead = take_14();
    q(&mut two_lead, Id::Q5).runner_up_px = 0.39;
    let entry = crossed(
        "a second reading 0.29 px behind",
        &two_lead,
        &rules(),
        Id::Q5,
        Open,
    );
    assert_eq!(entry.geometry.v6, reading());
    assert!(
        fired(&entry, Id::Q5)
            .unwrap()
            .text
            .starts_with("best of 21, not decisive")
    );
    // RadialOnly must lie 0.3 px behind the best: at 0.29 it doesn't,
    // though every other reading is told.
    let mut radial_near = take_14();
    for row in &mut radial_near.judge.as_mut().unwrap().readings {
        if row.reading == Reading::V6(V6Reading::RADIAL_ONLY) {
            row.residual_px = 0.39;
        }
    }
    let entry = of_take(&radial_near, &rules());
    assert_eq!(says(&entry, Id::Q5, Open), Ok(()));

    // V3 or V6: V3 lower by 0.7 px settles V3; by 0.29 px it is V6.
    let v3 = |runner_up_px: f64| {
        let mut take = take_14();
        *q(&mut take, Id::V3V6) = ranked(
            Id::V3V6,
            [Generation::V3, Generation::V6].map(Answer::Generation),
            [0.1, runner_up_px],
        );
        take
    };
    let entry = of_take(&v3(0.9), &rules());
    assert_eq!(says(&entry, Id::V3V6, Settled), Ok(()));
    assert_eq!(entry.geometry.generation, Generation::V3);
    let entry = crossed(
        "V3 lower by 0.29 px",
        &v3(0.39),
        &rules(),
        Id::V3V6,
        Redirect,
    );
    assert_eq!(entry.geometry.generation, Generation::V6);

    // The residual floor.
    let mut rough = take_14();
    rough.fine.as_mut().unwrap().median_residual_px = 1.51;
    q(&mut rough, Id::Floor).settled = false;
    let entry = crossed(
        "a median residual of 1.51 px",
        &rough,
        &rules(),
        Id::Floor,
        Redirect,
    );
    assert!(
        fired(&entry, Id::Floor)
            .unwrap()
            .text
            .contains("own calibration")
    );
    assert_eq!(entry.geometry.status, Status::Provisional);
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);

    // Up and down: the horizon rule and record 2 must agree.
    let seen = |angle_deg: Option<f64>, choice: Option<QuarterTurn>| {
        let mut take = take_14();
        let row = take.upright.as_mut().unwrap();
        row.choice = choice;
        row.registration = angle_deg.map(|angle_deg| Registration {
            rotation_deg: [0.0, angle_deg, 0.0],
            angle_deg,
            ncc: 0.9,
        });
        *q(&mut take, Id::Upright) =
            ruled(Id::Upright, choice.map(Answer::Upright), choice.is_some());
        take
    };
    let plus = Some(QuarterTurn::Plus90);
    let entry = of_take(&seen(Some(1.0), plus), &rules());
    assert_eq!(says(&entry, Id::Upright, Settled), Ok(()));
    let off = seen(Some(1.01), plus);
    let entry = crossed(
        "record 2 registering 1.01° off",
        &off,
        &rules(),
        Id::Upright,
        Redirect,
    );
    // Open, at the horizon rule's turn: 0 would be no turn on whichever
    // twin the entry took, which is no way up at all.
    assert_eq!(entry.geometry.upright, QuarterTurn::Plus90);
    let text = &fired(&entry, Id::Upright).unwrap().text;
    assert!(
        text.starts_with("open at the horizon rule's Plus90, the two checks disagreeing"),
        "{text}"
    );
    // No quarter turn passing: the member's own, which the fit carried
    // there by the base's nadir, a half turn here.
    let mut none = seen(Some(0.3), None);
    for member in none.classes.iter_mut().flat_map(|c| &mut c.members) {
        member.upright = QuarterTurn::Half;
    }
    let entry = crossed(
        "no quarter turn passing",
        &none,
        &rules(),
        Id::Upright,
        Redirect,
    );
    assert_eq!(entry.geometry.upright, QuarterTurn::Half);
    let text = &fired(&entry, Id::Upright).unwrap().text;
    assert!(
        text.starts_with("open at Half, which keeps the base's up and down"),
        "{text}"
    );
    must_fail(
        "no turn at all on a member the fit turned a half turn",
        entry.geometry.upright == QuarterTurn::Zero,
    );
    // And the base's own where the entry took no member: a fit that got
    // no further than stage G.
    let mut gross_only = none.clone();
    (gross_only.judge, gross_only.fine) = (None, None);
    gross_only.classes.clear();
    gross_only.base.upright = QuarterTurn::Minus90;
    let entry = of_take(&gross_only, &rules());
    assert_eq!(says(&entry, Id::Upright, Redirect), Ok(()));
    assert_eq!(entry.geometry.upright, QuarterTurn::Minus90);
    let entry = of_take(&seen(None, plus), &rules());
    assert_eq!(says(&entry, Id::Upright, Settled), Ok(()));
    assert_eq!(entry.geometry.upright, QuarterTurn::Plus90);
    assert!(
        fired(&entry, Id::Upright)
            .unwrap()
            .text
            .contains("by the horizon rule alone")
    );
    // The rule's turn is that of the candidate it was read on: where
    // the class's members are twins held another way up, the entry's
    // turn is its own member's.
    let mut twins = seen(None, plus);
    for member in &mut twins.classes[0].members {
        member.upright = QuarterTurn::Half;
    }
    let entry = of_take(&twins, &rules());
    assert_eq!(says(&entry, Id::Upright, Settled), Ok(()));
    assert_eq!(entry.geometry.upright, QuarterTurn::Half);
    must_fail(
        "the rule's own turn on a member held another way up",
        entry.geometry.upright == QuarterTurn::Plus90,
    );
    // A quarter turn is a rig's, and the entry's rig is of the binding
    // Q2b's rule keeps. Where the two bindings can't be told apart
    // Reversed is kept, whichever class stage J named, and the entry's
    // turn is that of the Reversed member with its extrinsics.
    let reversed = |upright: QuarterTurn, member: Geometry| Geometry {
        binding: Binding::Reversed,
        upright,
        ..member
    };
    let bound = |with_reversed: bool, choice: Option<QuarterTurn>| {
        let mut take = seen(None, choice);
        *q(&mut take, Id::Q2b) = ranked(
            Id::Q2b,
            [Binding::Direct, Binding::Reversed].map(Answer::Binding),
            [0.1, 0.11],
        );
        if with_reversed {
            let mut class = take.classes[0].clone();
            class.members = vec![
                reversed(QuarterTurn::Half, twin()),
                reversed(QuarterTurn::Minus90, found()),
            ];
            class.residual_px = 0.11;
            take.classes.push(class);
        }
        take
    };
    for (choice, outcome) in [(plus, Settled), (None, Redirect)] {
        let entry = of_take(&bound(true, choice), &rules());
        assert!(
            fired(&entry, Id::Q2b)
                .unwrap()
                .text
                .contains("Reversed is kept")
        );
        assert_eq!(entry.geometry.binding, Binding::Reversed);
        assert_eq!(entry.geometry.extrinsics, found().extrinsics);
        assert_eq!(says(&entry, Id::Upright, outcome), Ok(()));
        assert_eq!(entry.geometry.upright, QuarterTurn::Minus90, "{choice:?}");
        // Control: a report with no member of the binding kept, where
        // the Direct member's own turn stands.
        let entry = of_take(&bound(false, choice), &rules());
        assert_eq!(entry.geometry.binding, Binding::Reversed);
        must_fail(
            "the Reversed member's turn from a report that holds none",
            entry.geometry.upright == QuarterTurn::Minus90,
        );
        assert_eq!(entry.geometry.upright, QuarterTurn::Plus90);
    }

    // The translation's row, on the wall with the scale fixed: the
    // camera-centre reading, ranked first with the wall at 0.67 m⁻¹.
    let wall = |px: [f64; 2], q_per_m: f64| {
        let mut clip = clip_8();
        *q(&mut clip, Id::Tz) = ranked(
            Id::Tz,
            [TranslationConv::CameraCentre, TranslationConv::AsStored].map(Answer::Tz),
            px,
        );
        clip.fine.as_mut().unwrap().depth = SceneDepth::Sectors(vec![q_per_m; fit::SECTORS]);
        for member in &mut clip.classes[0].members {
            member.tz = TranslationConv::CameraCentre;
        }
        clip
    };
    let entry = of_take(&wall([0.1, 0.9], 0.67), &rules());
    assert_eq!(says(&entry, Id::Tz, Settled), Ok(()));
    assert_eq!(entry.geometry.tz, TranslationConv::CameraCentre);
    for edge in [0.4, 1.0] {
        assert_eq!(
            says(&of_take(&wall([0.1, 0.9], edge), &rules()), Id::Tz, Settled),
            Ok(())
        );
    }
    // Its control: the stored translation negated fits the wall at −q.
    let entry = crossed(
        "the stored translation negated",
        &wall([0.1, 0.9], -0.67),
        &rules(),
        Id::Tz,
        Redirect,
    );
    assert_eq!(entry.geometry.tz, TranslationConv::AsStored);
    // The q is the reading ranked first's alone, and the text says so.
    let outside = |entry: &Entry| {
        let text = &fired(entry, Id::Tz).unwrap().text;
        text.starts_with("the reading ranked first puts the wall outside 0.4 to 1.0 m⁻¹")
            && text.contains("to be fitted")
    };
    assert!(outside(&entry), "{:?}", fired(&entry, Id::Tz));
    for edge in [0.39, 1.01] {
        let entry = crossed(
            "a wall outside 0.4 to 1.0 m⁻¹",
            &wall([0.1, 0.9], edge),
            &rules(),
            Id::Tz,
            Redirect,
        );
        assert!(outside(&entry), "{:?}", fired(&entry, Id::Tz));
    }
    let entry = crossed(
        "the two readings 0.29 px apart",
        &wall([0.1, 0.39], 0.67),
        &rules(),
        Id::Tz,
        Redirect,
    );
    // Control: a wall inside the range, which the text doesn't put
    // outside it.
    must_fail("a wall at 0.67 m⁻¹ put outside 0.4 to 1.0", outside(&entry));
    assert_eq!(entry.geometry.tz, TranslationConv::AsStored);
    assert!(
        fired(&entry, Id::Tz)
            .unwrap()
            .text
            .starts_with("AsStored, not decisive")
    );
    // Before Q4 is settled the row is AsStored, whatever the wall ranks
    // first: on the takes themselves, where nothing else stands in the
    // rule's way, and on stand-in clips, which never have it.
    let before_q4 = Rules {
        scale_settled: false,
        ..rules()
    };
    for (name, rules) in [
        ("the wall before Q4 is settled", before_q4),
        ("a stand-in's wall", stand_in()),
    ] {
        let entry = crossed(name, &wall([0.1, 0.9], 0.67), &rules, Id::Tz, Redirect);
        assert_eq!(entry.geometry.tz, TranslationConv::AsStored);
        let text = &fired(&entry, Id::Tz).unwrap().text;
        assert!(text.contains("before Q4 is settled"), "{name}: {text}");
    }
}

/// Reports as clips 8 and 10 give them make the provisional entry: the
/// binding, the V6 reading and the gross class where decisive, the
/// simplest member that fits the relative roll, `upright` from the
/// horizon rule, the fine class open, the scale C and the translation as
/// stored, with `Status::Provisional` and evidence that names the
/// reports. The control is Q4 settled from clip 8: a clip 8 that claims
/// the scale reads as A, which the real takes' rules would take.
#[test]
fn clips_8_and_10_give_the_provisional_entry() {
    let _time = timed("clips_8_and_10_give_the_provisional_entry");
    use QuestionId as Id;
    let (wall, turns) = (judged(clip_8()), judged(clip_10()));
    let entry = verdict(&wall, Some(&turns), &stand_in());
    assert!(entry.stitchable);
    assert_eq!(says(&entry, Id::Gross, Outcome::Settled), Ok(()));
    assert_eq!(says(&entry, Id::Q2b, Outcome::Settled), Ok(()));
    assert_eq!(says(&entry, Id::Q5, Outcome::Settled), Ok(()));
    // The gross class, with the fine class open until take 14.
    assert_eq!(says(&entry, Id::Q6, Outcome::Redirect), Ok(()));
    let text = &fired(&entry, Id::Q6).unwrap().text;
    let of_its_3 = |text: &str| text.contains("the simplest of its 3 members");
    assert!(of_its_3(text), "{text}");
    assert!(text.contains("the fine class open until take 14"), "{text}");
    // The simplest member the two scenes agree on: a second scene whose
    // best class holds the twin alone leaves the twin, and the class
    // still settles.
    let mut narrow = turns.clone();
    narrow.classes[0]
        .members
        .retain(|member| member.extrinsics == twin().extrinsics);
    assert_eq!(narrow.classes[0].members.len(), 1);
    let agreed = verdict(&wall, Some(&narrow), &stand_in());
    assert_eq!(says(&agreed, Id::Q6, Outcome::Redirect), Ok(()));
    assert_eq!(agreed.geometry.extrinsics, twin().extrinsics);
    must_fail(
        "the class's simplest member where the second scene holds its twin alone",
        agreed.geometry.extrinsics == found().extrinsics,
    );
    // Its text says which members it was the simplest of.
    let text = &fired(&agreed, Id::Q6).unwrap().text;
    assert!(
        text.contains("the simplest of the 1 of its 3 members the second scene's class holds too"),
        "{text}"
    );
    must_fail(
        "the simplest of the second scene's 1 called the simplest of all 3",
        of_its_3(text),
    );
    assert_eq!(says(&entry, Id::V3V6, Outcome::Redirect), Ok(()));
    assert_eq!(says(&entry, Id::Tz, Outcome::Redirect), Ok(()));
    assert_eq!(says(&entry, Id::Upright, Outcome::Settled), Ok(()));
    let want = Geometry {
        upright: QuarterTurn::Plus90,
        status: Status::Provisional,
        evidence: entry.geometry.evidence.clone(),
        ..found()
    };
    assert_eq!(entry.geometry, want);
    let evidence = &entry.geometry.evidence;
    assert!(
        evidence.starts_with("On stand-in clips, a wall and a turn: "),
        "{evidence}"
    );
    assert!(evidence.ends_with(&stand_in().evidence), "{evidence}");
    assert!(
        entry
            .ruling
            .starts_with("8.6's rules, provisional on stand-in clips: "),
        "{}",
        entry.ruling
    );
    assert!(entry.ruling.ends_with(&stand_in().evidence));

    // The scale stays C: the check, and its control.
    let scale_stays = |entry: &Entry| {
        if entry.geometry.canvas == CanvasMap::C {
            Ok(())
        } else {
            Err(format!("the canvas map is {:?}", entry.geometry.canvas))
        }
    };
    assert_eq!(scale_stays(&entry), Ok(()));
    let mut claims = clip_8();
    claims.questions.extend([
        ruled(Id::Q4, Some(Answer::Canvas(CanvasMap::A)), true),
        ruled(Id::Usable, None, true),
    ]);
    let param = |id: ParamId, value: f64| Param {
        id,
        value,
        se: 0.0003,
        spread: 0.0003,
        sigma: 0.0003,
    };
    claims.fine.as_mut().unwrap().params =
        vec![param(ParamId::Scale, 1.012), param(ParamId::Height, 1.5)];
    let claims = judged(claims);
    let entry = verdict(&claims, Some(&claims), &stand_in());
    assert_eq!(scale_stays(&entry), Ok(()));
    assert_eq!(says(&entry, Id::Q4, Outcome::Open), Ok(()));
    let taken = verdict(&claims, Some(&claims), &rules());
    let why = must_fail("Q4 settled from clip 8", scale_stays(&taken));
    assert_eq!(why, "the canvas map is A");

    // Not decisive: the row's redirect value, or the best candidate.
    let mut near = clip_8();
    q(&mut near, Id::Q2b).runner_up_px = 0.3;
    q(&mut near, Id::Q6).runner_up_px = 0.3;
    let near = judged(near);
    let entry = verdict(&near, Some(&turns), &stand_in());
    assert_eq!(entry.geometry.binding, Binding::Reversed);
    assert_eq!(says(&entry, Id::Q6, Outcome::Open), Ok(()));
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);
    assert_eq!(entry.geometry.status, Status::Provisional);
    assert!(
        fired(&entry, Id::Q6)
            .unwrap()
            .text
            .starts_with("best of 2 classes, not decisive")
    );
    // Condition 4: clip 10 naming another reading leaves Q5 open.
    let mut other = clip_10();
    q(&mut other, Id::Q5).best = Some(Answer::Reading(V6Reading::RADIAL_ONLY));
    let entry = verdict(&wall, Some(&judged(other)), &stand_in());
    must_fail(
        "clip 10 naming another reading",
        says(&entry, Id::Q5, Outcome::Settled),
    );
    assert_eq!(says(&entry, Id::Q2b, Outcome::Settled), Ok(()));
}

/// Where the gross rule fails, the entry is the report's base as given,
/// the placeholder, with `stitchable` false. The control is the gross
/// rule failing on one clip only, either one: the entry then stitches,
/// from the clip that holds it.
#[test]
fn a_failed_gross_rule_keeps_the_placeholder_unstitchable() {
    let _time = timed("a_failed_gross_rule_keeps_the_placeholder_unstitchable");
    let failing = |mut clip: FitReport, ncc: f64| {
        clip.gross.as_mut().unwrap().best_ncc = ncc;
        q(&mut clip, QuestionId::Gross).settled = ncc >= 0.6;
        judged(clip)
    };
    let kept = |entry: &Entry| {
        let only = entry.fired.len() == 1 && entry.fired[0].question == QuestionId::Gross;
        if !entry.stitchable && entry.geometry == base() && only {
            Ok(())
        } else {
            Err(format!("stitchable {}", entry.stitchable))
        }
    };
    let (wall, turns) = (failing(clip_8(), 0.59), failing(clip_10(), 0.41));
    let entry = verdict(&wall, Some(&turns), &stand_in());
    assert_eq!(kept(&entry), Ok(()));
    assert_eq!(says(&entry, QuestionId::Gross, Outcome::Redirect), Ok(()));
    let text = &entry.fired[0].text;
    assert!(text.contains("0.59 and 0.41"), "{text}");
    // One clip alone, failing, is the same; and so under the takes'
    // rules.
    assert_eq!(kept(&verdict(&wall, None, &stand_in())), Ok(()));
    assert_eq!(kept(&verdict(&wall, Some(&turns), &rules())), Ok(()));

    // Controls: one clip of the two at 0.6.
    let holds_gross = failing(clip_10(), 0.6);
    let entry = verdict(&wall, Some(&holds_gross), &stand_in());
    must_fail("the gross rule failing on clip 8 only", kept(&entry));
    assert_eq!(says(&entry, QuestionId::Gross, Outcome::Open), Ok(()));
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);
    let entry = verdict(&holds_gross, Some(&wall), &stand_in());
    must_fail("the gross rule failing on clip 10 only", kept(&entry));
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);
    assert_eq!(entry.geometry.status, Status::Provisional);
}
/// The entry's member is of the binding Q2b's rule keeps. Classes are
/// of one binding each, and where the seam can't tell the bindings
/// apart Reversed is kept, whichever class stage J names: the member is
/// then the simplest that the best Reversed classes of the two scenes
/// both hold, as M3.6's run on clips 8 and 10 needed, where clip 8 named
/// its direct class and clip 10 its reversed one. Here the first scene
/// names a direct class of three members and holds the same three bound
/// the other way round at a residual a hundredth of a pixel worse, and
/// the second scene's best class is reversed and holds one of them, not
/// the simplest: the entry is that one, at the quarter turn the first
/// scene's fit gave it.
///
/// Control: a second scene with no reversed class, on which the entry
/// is the simplest reversed member of the first.
#[test]
fn the_member_is_of_the_binding_kept() {
    let _time = timed("the_member_is_of_the_binding_kept");
    use QuestionId as Id;
    let reversed = |upright: QuarterTurn, member: Geometry| Geometry {
        binding: Binding::Reversed,
        upright,
        ..member
    };
    let mut first = clip_8();
    assert!(
        first.classes[0]
            .members
            .iter()
            .all(|m| m.binding == Binding::Direct)
    );
    *q(&mut first, Id::Q2b) = ranked(
        Id::Q2b,
        [Binding::Direct, Binding::Reversed].map(Answer::Binding),
        [0.1, 0.11],
    );
    let mut other_way = first.classes[0].clone();
    other_way.members = vec![
        reversed(QuarterTurn::Minus90, found()),
        reversed(QuarterTurn::Half, tilted()),
        reversed(QuarterTurn::Minus90, twin()),
    ];
    other_way.residual_px = 0.11;
    // Listed last, after a class that fits worse.
    first.classes.push(other_way);
    let first = judged(first);

    let mut second = clip_10();
    second.classes[0].members = vec![reversed(QuarterTurn::Zero, tilted())];
    let second = judged(second);
    let entry = verdict(&first, Some(&second), &stand_in());
    let text = &fired(&entry, Id::Q2b).unwrap().text;
    assert!(text.contains("Reversed is kept"), "{text}");
    assert_eq!(entry.geometry.binding, Binding::Reversed);
    let agreed =
        (entry.geometry.extrinsics, entry.geometry.turn) == (tilted().extrinsics, tilted().turn);
    assert!(agreed, "{:?}", entry.geometry);
    assert_eq!(entry.geometry.upright, QuarterTurn::Half);
    let text = &fired(&entry, Id::Q6).unwrap().text;
    assert!(
        text.contains("the member is the best Reversed class's"),
        "{text}"
    );

    // Control: a second scene whose classes are all direct.
    let direct = judged(clip_10());
    let entry = verdict(&first, Some(&direct), &stand_in());
    assert_eq!(entry.geometry.binding, Binding::Reversed);
    must_fail(
        "a member the scenes agree on, from a second scene with no class of the binding kept",
        entry.geometry.extrinsics == tilted().extrinsics,
    );
    assert_eq!(entry.geometry.extrinsics, found().extrinsics);
    assert_eq!(entry.geometry.upright, QuarterTurn::Minus90);
}

/// A fit that starts from a member keeps it. Where the base geometry
/// is itself one of the members the entry may take (those the two
/// scenes' classes both hold, or the class's own where they share
/// none), the entry takes the base's and not the simplest: a class's
/// members are what the fit can't tell apart, so nothing it found moves
/// the base off itself, and a fit started from the row it wrote steps to
/// that row again. M3.6's gate on clips 8 and 10 needed it: started from
/// its own entry the fit named a simpler member of the same classes,
/// and from that one a third.
///
/// The class here holds [`tilted`], [`twin`] and [`found`] on both
/// scenes, and `found` is the simplest. From a base that is `twin` the
/// entry is `twin`, and its rule says so. It is the same where the
/// member is taken again under the binding kept: the first scene names
/// a direct class and holds the three bound the other way round, the
/// second scene's best reversed class holds `tilted` and `twin`, and
/// from `twin` reversed the entry is that, at the quarter turn the fit
/// gave it.
///
/// Controls: from the placeholder, which no class holds, the entry is
/// the simplest the scenes agree on; and from a base the first scene's
/// class holds and the second's doesn't, it is the simplest they agree
/// on too, not the base.
#[test]
fn a_fit_that_starts_from_a_member_keeps_it() {
    let _time = timed("a_fit_that_starts_from_a_member_keeps_it");
    use QuestionId as Id;
    let of = |geo: &Geometry| (geo.binding, geo.extrinsics, geo.turn);
    let from = |base: Geometry, mut report: FitReport| {
        report.base = base;
        judged(report)
    };

    // The class stage J names holds the base.
    let (wall, turns) = (from(twin(), clip_8()), from(twin(), clip_10()));
    let entry = verdict(&wall, Some(&turns), &stand_in());
    assert_eq!(of(&entry.geometry), of(&twin()), "{:?}", entry.geometry);
    let text = &fired(&entry, Id::Q6).unwrap().text;
    assert!(text.contains("the base's own of its 3 members"), "{text}");
    // Control: the placeholder, which the class doesn't hold.
    let placed = verdict(&judged(clip_8()), Some(&judged(clip_10())), &stand_in());
    must_fail(
        "a base no class holds, kept as the entry's member",
        of(&placed.geometry) == of(&base()),
    );
    assert_eq!(of(&placed.geometry), of(&found()));
    let text = &fired(&placed, Id::Q6).unwrap().text;
    assert!(text.contains("the simplest of its 3 members"), "{text}");
    // Control: a base the second scene's best class doesn't hold.
    let mut narrow = clip_10();
    narrow.classes[0]
        .members
        .retain(|member| member.extrinsics != twin().extrinsics);
    assert_eq!(narrow.classes[0].members.len(), 2);
    let moved = verdict(&wall, Some(&from(twin(), narrow)), &stand_in());
    must_fail(
        "a base the second scene's class doesn't hold, kept as the entry's member",
        of(&moved.geometry) == of(&twin()),
    );
    assert_eq!(of(&moved.geometry), of(&found()));

    // The member taken again under the binding kept.
    let reversed = |upright: QuarterTurn, member: Geometry| Geometry {
        binding: Binding::Reversed,
        upright,
        ..member
    };
    let other_way = |base: Geometry| {
        let mut first = clip_8();
        *q(&mut first, Id::Q2b) = ranked(
            Id::Q2b,
            [Binding::Direct, Binding::Reversed].map(Answer::Binding),
            [0.1, 0.11],
        );
        let mut class = first.classes[0].clone();
        class.members = vec![
            reversed(QuarterTurn::Minus90, found()),
            reversed(QuarterTurn::Half, tilted()),
            reversed(QuarterTurn::Minus90, twin()),
        ];
        class.residual_px = 0.11;
        first.classes.push(class);
        let mut second = clip_10();
        second.classes[0].members = vec![
            reversed(QuarterTurn::Zero, tilted()),
            reversed(QuarterTurn::Zero, twin()),
        ];
        verdict(
            &from(base.clone(), first),
            Some(&from(base, second)),
            &stand_in(),
        )
    };
    let started = reversed(QuarterTurn::Zero, twin());
    let entry = other_way(started.clone());
    assert_eq!(of(&entry.geometry), of(&started), "{:?}", entry.geometry);
    assert_eq!(entry.geometry.upright, QuarterTurn::Minus90);
    let text = &fired(&entry, Id::Q6).unwrap().text;
    assert!(text.contains("the base's own"), "{text}");
    // Control: from the placeholder the two agree on the simpler one.
    let placed = other_way(base());
    must_fail(
        "the twin, taken from a base that isn't it",
        of(&placed.geometry) == of(&started),
    );
    assert_eq!(
        of(&placed.geometry),
        of(&reversed(QuarterTurn::Zero, tilted()))
    );
    assert_eq!(placed.geometry.upright, QuarterTurn::Half);
}

/// The rules' full text of an entry, with each rule's answer and the
/// counts in it.
fn ruling(entry: &Entry) -> &str {
    &entry.ruling
}

/// Whether `text` is in words for people: none of the code's spellings
/// of a value, no count of classes or members, and no "base", which a
/// reader of the table can't see.
fn for_people(text: &str) -> Result<(), String> {
    let code = "base classes members 8.6 { AsStored CameraCentre Zero Plus90 Minus90 Half \
                Reversed Direct RadialOnly V6Reading";
    match code.split(' ').find(|word| text.contains(word)) {
        Some(word) => Err(format!("{text:?} says {word:?}")),
        None => Ok(()),
    }
}

/// The entry's evidence is a sentence for people, which the table of
/// cameras holds and `probe`, `frame`, `doctor` and `check` show: the
/// scenes, what each rule settled or found, the questions left open,
/// the status and the run's note, with no counts. Two rulings on clips 8
/// and 10 that differ only in how many classes and members the fit told
/// apart, and in whether the member is the base's own or the simplest,
/// give the same words and the same geometry; a ruling whose Q6 is
/// decisive gives other words, on the stand-ins and on take 14.
///
/// Controls: the same equality on the rules' full text, which names the
/// counts and must differ; and the full text read as words for people.
#[test]
fn the_evidence_is_the_ruling_without_its_counts() {
    let _time = timed("the_evidence_is_the_ruling_without_its_counts");
    use QuestionId as Id;
    // Q6 not decisive on clip 8: its runner-up inside the margin.
    let near = |mut wall: FitReport| {
        q(&mut wall, Id::Q6).runner_up_px = 0.3;
        wall
    };
    let holds_twin = || {
        let mut narrow = clip_10();
        narrow.classes[0]
            .members
            .retain(|member| member.extrinsics == twin().extrinsics);
        judged(narrow)
    };
    // From the placeholder, against a clip 10 whose class holds the twin
    // alone: the simplest of the 1 of its 3 members, of 2 classes.
    let placed = verdict(&judged(near(clip_8())), Some(&holds_twin()), &stand_in());
    // From the twin, with a fourth member and two more classes: the
    // base's own of the 3 of its 4 members, of 4 classes.
    let mut more = near(clip_8());
    more.base = twin();
    more.classes[0].members.push(Geometry {
        extrinsics: Extrinsics::Stored(EulerConv {
            signs: [Sign::Minus, Sign::Plus, Sign::Minus],
            roll_offset: QuarterTurn::Zero,
            ..EulerConv::PLACEHOLDER
        }),
        upright: QuarterTurn::Plus90,
        ..found()
    });
    let wider = more.classes[1].clone();
    for residual_px in [1.3, 1.4] {
        more.classes.push(Class {
            residual_px,
            ..wider.clone()
        });
    }
    let based = verdict(&judged(more), Some(&judged(clip_10())), &stand_in());
    for entry in [&placed, &based] {
        assert_eq!(says(entry, Id::Q6, Outcome::Open), Ok(()));
        assert_eq!(entry.geometry.extrinsics, twin().extrinsics);
    }
    let texts = [&placed, &based].map(|entry| fired(entry, Id::Q6).unwrap().text.clone());
    assert!(
        texts[0].contains("best of 2 classes")
            && texts[0].contains("the simplest of the 1 of its 3 members")
            && texts[1].contains("best of 4 classes")
            && texts[1].contains("the base's own of the 3 of its 4 members"),
        "{texts:?}"
    );
    let evidence = &placed.geometry.evidence;
    println!("the evidence: {evidence}");
    println!("the rules' full text: {}", ruling(&placed));
    assert_eq!(placed.geometry, based.geometry);
    assert!(evidence.ends_with(&stand_in().evidence), "{evidence}");
    for_people(evidence).unwrap();
    must_fail(
        "the rules' full text, of 2 classes and of 4, alike",
        ruling(&placed) == ruling(&based),
    );
    must_fail(
        "the rules' full text read as words for people",
        for_people(ruling(&placed)),
    );

    // Q6 decisive: the gross class, the fine class open until take 14.
    let decisive = verdict(&judged(clip_8()), Some(&holds_twin()), &stand_in());
    assert_eq!(says(&decisive, Id::Q6, Outcome::Redirect), Ok(()));
    assert_eq!(decisive.geometry.extrinsics, twin().extrinsics);
    println!("Q6 decisive: {}", decisive.geometry.evidence);
    assert_ne!(decisive.geometry.evidence, *evidence);
    for_people(&decisive.geometry.evidence).unwrap();
    // On take 14, Q6 settled against Q6 not decisive.
    let settled = of_take(&take_14(), &rules());
    let open = of_take(&near(take_14()), &rules());
    assert_eq!(says(&settled, Id::Q6, Outcome::Settled), Ok(()));
    assert_eq!(says(&open, Id::Q6, Outcome::Open), Ok(()));
    println!("take 14: {}", settled.geometry.evidence);
    assert_ne!(settled.geometry.evidence, open.geometry.evidence);
    for_people(&settled.geometry.evidence).unwrap();
}

/// Whether `evidence` names no question as open, or the clauses that
/// do: the list of those left open ("… are open") and a clause that
/// says one is ("the fine class, which is open until take 14").
fn none_open(evidence: &str) -> Result<(), String> {
    let open: Vec<&str> = evidence
        .split([';', ':'])
        .filter(|clause| clause.contains(" is open") || clause.contains(" are open"))
        .collect();
    match open.is_empty() {
        true => Ok(()),
        false => Err(open.join(";")),
    }
}

/// A settled entry's evidence leaves no question open. Where a rule's
/// redirect is its row's last word on the takes themselves, V6 where V3
/// or V6 isn't decisive and the stored translation where the wall's two
/// readings aren't told apart, the sentence says what the row took, as
/// it does for a rule that settles. Take 14 is one take at two
/// headings, and the lens angles, alone among the open questions, are
/// open.
///
/// Controls: the same reports under rules that leave the question to
/// another take or to Q4, the stand-ins' for V3 or V6 and those before
/// Q4 is settled for the translation, whose sentences name it open and
/// on which the same check must fail.
#[test]
fn a_settled_entry_leaves_no_question_open() {
    let _time = timed("a_settled_entry_leaves_no_question_open");
    use QuestionId as Id;
    // V3 lower by 0.29 px on take 14.
    let mut v3 = take_14();
    *q(&mut v3, Id::V3V6) = ranked(
        Id::V3V6,
        [Generation::V3, Generation::V6].map(Answer::Generation),
        [0.1, 0.39],
    );
    // The wall's two readings 0.29 px apart, the wall at 0.67 m⁻¹ and
    // every direction determined, so that Q6 settles.
    let mut wall = clip_8();
    wall.fine.as_mut().unwrap().undetermined.clear();
    *q(&mut wall, Id::Tz) = ranked(
        Id::Tz,
        [TranslationConv::CameraCentre, TranslationConv::AsStored].map(Answer::Tz),
        [0.1, 0.39],
    );
    for member in &mut wall.classes[0].members {
        member.tz = TranslationConv::CameraCentre;
    }
    let before_q4 = Rules {
        scale_settled: false,
        ..rules()
    };
    let cases = [
        (
            "V3 lower by 0.29 px",
            &v3,
            Id::V3V6,
            "V3 or V6 is V6, the one the file marks in use",
            stand_in(),
            "V3 or V6",
        ),
        (
            "the wall's two readings 0.29 px apart",
            &wall,
            Id::Tz,
            "the translation is read as stored, its two readings not told apart",
            before_q4,
            "the translation",
        ),
    ];
    for (name, report, id, took, elsewhere, open) in cases {
        let entry = of_take(report, &rules());
        let evidence = &entry.geometry.evidence;
        println!("{name}: {evidence}");
        assert_eq!(says(&entry, id, Outcome::Redirect), Ok(()), "{name}");
        assert_eq!(entry.geometry.status, Status::Settled, "{name}: {evidence}");
        assert_eq!(none_open(evidence), Ok(()), "{name}");
        assert!(evidence.contains(took), "{name}: {evidence}");
        for_people(evidence).unwrap();
        // The same check where the question is another take's or Q4's.
        let held = of_take(report, &elsewhere);
        let why = must_fail(name, none_open(&held.geometry.evidence));
        assert!(why.contains(open), "{name}: {why}");
    }
    let evidence = &of_take(&v3, &rules()).geometry.evidence;
    assert!(
        evidence.starts_with("On a take in the open at two headings: "),
        "{evidence}"
    );
    let mut close = take_14();
    q(&mut close, Id::Q6).runner_up_px = 0.3;
    let evidence = &of_take(&close, &rules()).geometry.evidence;
    assert!(
        evidence.contains("; the lens angles are open."),
        "{evidence}"
    );
}

/// The sectors' q of a report under one canvas map, in m⁻¹.
fn sectors_q(report: &FitReport, canvas: CanvasMap) -> Vec<f64> {
    let fine = report.fine.as_ref().unwrap();
    let under = fine
        .depths_by_canvas
        .iter()
        .find(|depth| depth.canvas == canvas)
        .unwrap();
    let SceneDepth::Sectors(q) = &under.depth else {
        panic!("a q for each sector");
    };
    q.clone()
}

/// A wall 1.5 m off under scale A, fitted at C, is flagged as a suspect
/// scale by the sectors' q; the same truth at C isn't (the review's
/// F017).
///
/// Clip 8's scene as Pat's note states it, a wall 1.5 m off and the rest
/// 3 to 5 m off, seen by the X5-like camera whose canvas map is A and
/// fitted under C with the translation as stored. Under C the farthest
/// sector's q is above [`fit::SUSPECT_FAR_Q_PER_M`], so nothing in the
/// room is as far as a metre and the flag names that sector; the same
/// report's q under A, the truth's map, is the scene's, 0.2 to 0.67 m⁻¹,
/// and isn't flagged. A and C move the median q by about 1.2 m⁻¹
/// (amendment 7).
///
/// Control: the same scene seen by a camera whose map is C. Its q under
/// C isn't flagged; its q under A lies behind infinity, which the flag's
/// other half names. And the flag on rows written by hand: a sector with
/// no bin is left out, the threshold isn't itself suspect, and a q below
/// 0 is named before a floor that is too near.
#[test]
fn a_wall_fitted_at_the_wrong_scale_is_flagged() {
    let _time = timed("a_wall_fitted_at_the_wrong_scale_is_flagged");
    let far_q = |q: &[f64]| q.iter().copied().fold(f64::INFINITY, f64::min);
    let at_a = super::engine::fitted_at_c_beside_clip_8s_wall(CanvasMap::A);
    let (under_c, under_a) = (
        sectors_q(&at_a, CanvasMap::C),
        sectors_q(&at_a, CanvasMap::A),
    );
    let flagged = fit::suspect_scale(&under_c);
    let Some(Suspect::NothingFar { sector, q_per_m }) = flagged else {
        panic!("{flagged:?} {under_c:?}");
    };
    assert_eq!(q_per_m, far_q(&under_c));
    assert_eq!(under_c[sector], q_per_m);
    assert!(q_per_m > fit::SUSPECT_FAR_Q_PER_M, "{q_per_m}");
    assert_eq!(fit::suspect_scale(&under_a), None, "{under_a:?}");
    // The truth's map gives the scene back: 1/5 to 1/1.5 m⁻¹, and the
    // two maps lie about 1.2 m⁻¹ apart.
    let in_the_room = |q: &[f64]| q.iter().all(|q| q.is_nan() || (0.15..0.75).contains(q));
    assert!(under_a.iter().filter(|q| !q.is_nan()).count() >= 12);
    assert!(in_the_room(&under_a), "{under_a:?}");
    let moved = fit::judge::median_q(&under_c) - fit::judge::median_q(&under_a);
    assert!((1.0..1.45).contains(&moved), "{moved}");

    // Control: the same scene, seen by a camera whose map is C.
    let at_c = super::engine::fitted_at_c_beside_clip_8s_wall(CanvasMap::C);
    let (own_c, own_a) = (
        sectors_q(&at_c, CanvasMap::C),
        sectors_q(&at_c, CanvasMap::A),
    );
    must_fail(
        "a truth at C flagged under C",
        fit::suspect_scale(&own_c).is_some(),
    );
    assert!(in_the_room(&own_c), "{own_c:?}");
    let behind = fit::suspect_scale(&own_a);
    let Some(Suspect::Behind { sector, q_per_m }) = behind else {
        panic!("{behind:?} {own_a:?}");
    };
    assert_eq!(q_per_m, far_q(&own_a));
    assert_eq!(own_a[sector], q_per_m);
    assert!(q_per_m < 0.0);

    // The flag on rows written by hand.
    let at = fit::SUSPECT_FAR_Q_PER_M;
    assert_eq!(fit::suspect_scale(&[]), None);
    assert_eq!(fit::suspect_scale(&[f64::NAN, f64::NAN]), None);
    assert_eq!(fit::suspect_scale(&[1.4, at, 2.0]), None);
    assert_eq!(fit::suspect_scale(&[0.0, 0.67, f64::NAN]), None);
    assert_eq!(
        fit::suspect_scale(&[1.4, f64::NAN, at + 0.01, 2.0]),
        Some(Suspect::NothingFar {
            sector: 2,
            q_per_m: at + 0.01
        })
    );
    assert_eq!(
        fit::suspect_scale(&[1.4, -0.01, 2.0, -0.3]),
        Some(Suspect::Behind {
            sector: 3,
            q_per_m: -0.3
        })
    );
    must_fail(
        "a room whose farthest sector is 5 m off flagged",
        fit::suspect_scale(&[0.67, 0.2, 0.33]).is_some(),
    );
    eprintln!(
        "F017: a camera at map A fitted at C beside clip 8's scene takes q {:.2} to {:.2} m⁻¹ \
         under C (flagged: {flagged:?}) and {:.2} to {:.2} under A; the maps move the median q \
         by {moved:.2} m⁻¹. A camera at map C takes {:.2} to {:.2} under C and {:.2} to {:.2} \
         under A ({behind:?})",
        far_q(&under_c),
        under_c.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        far_q(&under_a),
        under_a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        far_q(&own_c),
        own_c.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        far_q(&own_a),
        own_a.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    );
}
