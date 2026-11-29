//! The fit's planted-truth matrix (M3 plan 8.5): the seeded geometries
//! over the whole space, each in two headings and at 1.5 m, and the
//! truths with their expected verdicts. It takes minutes, so it runs
//! through `cargo xtask fit-matrix`, never with the suite.
//!
//! `SPHERECUT_FIT_MATRIX_OUT` names the report's path, and without it
//! the test skips. `SPHERECUT_FIT_MATRIX_ONLY` names what runs:
//! `geometry-1` to `geometry-6` (a geometry's three cases, which share
//! stage G), one truth by its name ([`TRUTHS`]), or `push`, the subset a
//! push runs ([`PUSH`]); unset, the whole matrix runs.
//!
//! The report is JSON: `{"version": 1, "profile", "only", "rows": [..]}`
//! with a row per truth: `truth`, `expected`, `got`, `pass`, `ncc` (stage
//! G's best) with `stage_g_best_binding` (the binding of the candidate
//! that has it, which the first pass leads with), `sigma_px` (Q6's),
//! `informed_bins` (the least a frame at rest has), `judged_under` (the
//! generation, the V6 reading and the translation's reading the last
//! pass's classes were judged under), `q6` and `tz` (each question's
//! best answer, its residual and the runner-up's in px, and its
//! conditions), `planted_class` (where the truth has a planted geometry
//! in the space: the rank and the residual of the class that holds it),
//! `never_settling` and `always_settling` (what the expected verdict
//! comes to on the report rejudged under each rule, with no new fit:
//! `"holds"`, or why it fails; under the first the gross rule and the
//! usable take stay as the fit found them, so that a row fails by its
//! own rule), and the times in seconds: `write_s`
//! and `decode_s` (the clip's file), `wall_s` (the fit), `rest_s` (the
//! frames at rest, before stage G), `stage_g_s` with `stage_g_shared`
//! (whether the fit took a plan another had built), `stage_fj_s` (stages
//! F and J, which the fit's own clock doesn't tell apart: everything
//! after stage G), and of that `strips_s` over `unwraps` and `predict_s`
//! over `predicts`, from the report's cost.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use common::fit::{self as planted, Clip, Truth};
use glam::{DQuat, DVec2, DVec3};
use serde_json::{Value, json};
use spherecut_render::reference::LensPair;
use spherecut_render::seam::Signature;
use spherecut_render::seam::fit::gross::Lumas;
use spherecut_render::seam::fit::gross::{self, Plan};
use spherecut_render::seam::fit::offset::{self, OffsetRow};
use spherecut_render::seam::fit::{
    self, Answer, Candidates, Entry, FitError, FitOptions, FitReport, FitTest, Footage, Horizon,
    Kind, Knobs, Measured, Outcome, QuestionId, Rules, Turn, UprightRow,
};
use spherecut_render::seam::fit::{Depths, FitInput};
use spherecut_render::seam::predict::SceneDepth;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Angle, Axis, Binding, CanvasMap, EulerConv, Extrinsics, Geometry, QuarterTurn, Rig, RigError,
    Sign, Status, TranslationConv, TurnAxis,
};
use spherecut_synth::Pattern;
use spherecut_synth::lens::{
    BlockTruth, CalibTruth, IMAGE_CIRCLE_DEG, KbBase, Planted, StoredDist, TruthBinding,
    TruthModel, TruthTurn, TruthTz, TruthV6, Turn as Pan, x5_like_v6,
};
use spherecut_testkit::control::must_fail;
use spherecut_testkit::tier2;

/// The variable that names the report's path, and the one that names
/// what runs.
const OUT: &str = "SPHERECUT_FIT_MATRIX_OUT";
const ONLY: &str = "SPHERECUT_FIT_MATRIX_ONLY";

/// The seeded geometries, by the seed each is planted from.
const GEOMETRIES: [u64; 6] = [1, 2, 3, 4, 5, 6];

/// The truths beside the geometries, by the names
/// `SPHERECUT_FIT_MATRIX_ONLY` takes.
const TRUTHS: [&str; 11] = [
    "rotation-0.3",
    "scale-1.006",
    "radial-only",
    "binding-common",
    "kb-as-mei",
    "rolling-shutter",
    "f019-wall-clutter",
    "f021-camera-centre",
    "f026-mirrored",
    "sliver",
    "gross-control",
];

/// What a push runs (4.1 rule 6): one geometry in its three cases,
/// which a rule that never settles must fail, with the check of what
/// lies past the search; F019's truth; the cheapest truth a rule that
/// always settles must fail; and F026's. Over two minutes in the dev
/// profile: 132 s as measured in one run on four threads (81 s, 30 s,
/// 20 s and 11 s each run alone), and 130 s at `0510bea`, after M3.6's
/// fix round.
const PUSH: [&str; 4] = [
    "geometry-1",
    "f019-wall-clutter",
    "binding-common",
    "f026-mirrored",
];

/// The noise seed of a truth's first file; each file after takes one
/// [`NOISE_STEP`] on.
const NOISE: u64 = 400;

/// How far apart two files' noise seeds lie: a file's lenses take its
/// seed and the seed + 2, and its LRV the seed + 4 (synth's
/// `InsvSpec::noise`), and seeds that differ in their lowest bit alone
/// give the same noise (`add_noise` sets it), so files a seed apart
/// shared their noise.
const NOISE_STEP: u64 = 8;

/// The noise seed of the wall clip that [`Matrix::past_the_search`] reads:
/// geometry 1's wall as it was written when files took seeds a step
/// apart, the third file, on which what lies past the search was found
/// to rank first. On the wall written [`NOISE_STEP`]s on that fault
/// leaves the planted reading first (0.134 px along the seam, 0.449 px
/// the next, on 2026-11-29), so its control would pass; the control
/// keeps the draw the fault was found on, in a file of its own that
/// takes no take number or seed from the rows'.
const PAST_NOISE: u64 = NOISE + 3;

/// The test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// When a fit's stages began and ended, in seconds from its start, as
/// its calls to the footage show them.
#[derive(Debug, Default, Clone, Copy)]
struct Marks {
    /// The end of the last call.
    last: f64,
    /// Stage G: from the end of the last call before its first scores
    /// (its candidates, their rigs and its plan are worked out there) to
    /// the end of its last scores.
    g: Option<[f64; 2]>,
}

/// A clip that clocks the fit reading it.
struct Clocked<'a> {
    clip: &'a Clip,
    began: Instant,
    marks: Mutex<Marks>,
}

impl Clocked<'_> {
    fn call<T>(&self, scores: bool, call: impl FnOnce() -> T) -> T {
        let out = call();
        let now = self.began.elapsed().as_secs_f64();
        let mut marks = self.marks.lock().unwrap();
        if scores {
            let from = marks.g.map_or(marks.last, |g| g[0]);
            marks.g = Some([from, now]);
        }
        marks.last = now;
        out
    }
}

impl Footage for Clocked<'_> {
    fn frames(&self) -> usize {
        self.clip.frames()
    }

    fn index(&self, k: usize) -> u32 {
        self.clip.index(k)
    }

    fn rest(
        &self,
        k: usize,
        rig: &Rig,
        opts: &FitOptions,
    ) -> Result<(Option<Turn>, Vec<Measured>), FitError> {
        self.call(false, || self.clip.rest(k, rig, opts))
    }

    fn scores(&self, k: usize, plan: &Plan) -> Result<Vec<f64>, FitError> {
        self.call(true, || self.clip.scores(k, plan))
    }

    fn measure(
        &self,
        k: usize,
        rigs: &[Rig],
        opts: &FitOptions,
    ) -> Result<Vec<Vec<Measured>>, FitError> {
        self.call(false, || self.clip.measure(k, rigs, opts))
    }

    fn upright(
        &self,
        k: usize,
        rig_of: &dyn Fn(QuarterTurn) -> Result<Rig, RigError>,
    ) -> Result<UprightRow, FitError> {
        self.call(false, || self.clip.upright(k, rig_of))
    }

    fn horizon(&self, k: usize, rig: &Rig) -> Result<Horizon, FitError> {
        self.call(false, || self.clip.horizon(k, rig))
    }
}

/// One fit of the matrix: its report and what it cost.
struct Fit {
    report: FitReport,
    wall_s: f64,
    marks: Marks,
    /// Whether it took a stage G plan another fit had built.
    shared: bool,
    /// The clip's file: seconds to write and to decode, where this fit
    /// is the first of its clip.
    file_s: [f64; 2],
}

/// Fits `clip` under the stored calibration `stored`, over `candidates`.
fn fit_of(
    stored: &CalibTruth,
    clip: &Clip,
    candidates: Candidates,
    opts: &FitOptions,
    knobs: &Knobs,
) -> Fit {
    let input = planted::input(stored, candidates);
    let taken = gross::shared().map_or(0, |(_, reused)| reused);
    let clocked = Clocked {
        clip,
        began: Instant::now(),
        marks: Mutex::new(Marks::default()),
    };
    let report = fit::fit_on(&input, &clocked, opts, knobs).unwrap();
    Fit {
        report,
        wall_s: clocked.began.elapsed().as_secs_f64(),
        marks: *clocked.marks.lock().unwrap(),
        shared: gross::shared().is_some_and(|(_, reused)| reused > taken),
        file_s: [clip.write_s, clip.decode_s],
    }
}

/// The rules as the takes are judged, and as stand-in clips are.
fn rules(provisional: bool) -> Rules {
    Rules {
        provisional,
        evidence: "tests/fit_matrix.rs".to_owned(),
        tripod_height_m: Some(planted::TRIPOD_M),
        clear_to_10m: Some(true),
        // The planted scale is the one the fit holds: Q4 is settled
        // wherever the clips aren't stand-ins.
        scale_settled: !provisional,
    }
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

/// Whether two geometries are one candidate: one binding, composition
/// and turn axis.
fn same(a: &Geometry, b: &Geometry) -> bool {
    (a.binding, a.extrinsics, a.turn) == (b.binding, b.extrinsics, b.turn)
}

/// Whether `geo` is of the class the report's Q6 ranks first.
fn in_best_class(report: &FitReport, geo: &Geometry) -> Result<(), String> {
    let best = match report.question(QuestionId::Q6).and_then(|q| q.best) {
        Some(Answer::Class(class)) => report.classes.get(class),
        _ => None,
    };
    let best = best.ok_or("Q6 ranks no class")?;
    if best.members.iter().any(|member| same(member, geo)) {
        Ok(())
    } else {
        let at = report
            .classes
            .iter()
            .position(|class| class.members.iter().any(|member| same(member, geo)));
        Err(format!(
            "the geometry is of class {at:?}, not of the best ({:.3} px against {:?} px)",
            best.residual_px,
            at.map(|at| report.classes[at].residual_px)
        ))
    }
}

/// `ok`, or `why`.
fn held(ok: bool, why: impl FnOnce() -> String) -> Result<(), String> {
    if ok { Ok(()) } else { Err(why()) }
}

/// What a truth is checked against: the planted geometry as the space
/// holds it, its V6 reading, and its clip and stored calibration, for
/// the picture's way up.
struct Want<'a> {
    geo: Geometry,
    truth: &'a Truth,
    clip: &'a Clip,
}

impl Want<'_> {
    /// The entry holds the planted class's conventions, and puts the
    /// picture upright.
    fn planted(&self, report: &FitReport, entry: &Entry) -> Result<(), String> {
        in_best_class(report, &self.geo)?;
        in_best_class(report, &entry.geometry)?;
        let geo = &entry.geometry;
        held(geo.binding == self.geo.binding, || {
            format!("the entry's binding is {:?}", geo.binding)
        })?;
        let reading = planted::calibration_reading(self.truth);
        held(geo.v6 == reading, || {
            format!("the entry's reading is {:?}, not {reading:?}", geo.v6)
        })?;
        let rig = planted::rig_of(&self.truth.calibration(), geo);
        let off = self.clip.nadir_off_deg(&rig);
        held(off <= 5.0, || {
            format!("the entry holds the nadir {off:.1}° from −Y")
        })
    }

    /// 8.5's verdict at R = ∞: over the two headings every rule settles
    /// on the planted class, binding, reading and canvas map, with the
    /// scale within 0.1 %, and the entry is settled.
    fn far(&self, a: &FitReport, b: &FitReport) -> Result<(), String> {
        let entry = fit::verdict(a, Some(b), &rules(false));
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
            says(&entry, id, Outcome::Settled)?;
        }
        self.planted(a, &entry)?;
        let geo = &entry.geometry;
        held(geo.canvas == CanvasMap::C, || {
            format!("the entry's canvas map is {:?}", geo.canvas)
        })?;
        held(geo.status == Status::Settled, || {
            format!("the entry is {:?}", geo.status)
        })?;
        let scale = a.refinement.map_or(f64::NAN, |fitted| fitted.scale);
        held((scale - 1.0).abs() <= 1e-3, || {
            format!("the scale is {scale}")
        })
    }

    /// 8.5's verdict at R = 1.5 m, with a far heading as its second
    /// scene: the gross class, the relative roll, the binding and the
    /// reading settle, and the fine class stays open.
    fn near(&self, near: &FitReport, far: &FitReport) -> Result<(), String> {
        let entry = fit::verdict(near, Some(far), &rules(true));
        for id in [QuestionId::Gross, QuestionId::Q2b, QuestionId::Q5] {
            says(&entry, id, Outcome::Settled)?;
        }
        says(&entry, QuestionId::Q6, Outcome::Redirect)?;
        let undetermined = near.fine.as_ref().map_or(0, |fine| fine.undetermined.len());
        held(undetermined == 2, || {
            format!("{undetermined} directions are undetermined")
        })?;
        self.planted(near, &entry)?;
        held(entry.geometry.status == Status::Provisional, || {
            format!("the entry is {:?}", entry.geometry.status)
        })
    }
}

/// A rule that always settles, and one that never does.
fn settling(settle: bool) -> FitTest {
    FitTest {
        settle: Some(settle),
        ..FitTest::default()
    }
}

/// `report` with no rule of the residuals settling: rejudged under a
/// rule that never settles, with the gross rule and the usable take as
/// the fit found them, as `fit_recovery`'s control has it. The verdict
/// then still reads the clip, and a row's expected verdict fails by the
/// row's own rule or holds: left unsettled as well, those two gates fail
/// every row alike, whatever its rule.
fn unsettled(report: &FitReport) -> FitReport {
    let mut never = fit::rejudge(report, &settling(false));
    for q in &mut never.questions {
        if matches!(q.id, QuestionId::Gross | QuestionId::Usable)
            && let Some(found) = report.question(q.id)
        {
            *q = found.clone();
        }
    }
    never
}

/// F021's row ([`Matrix::camera_centre`]): `report`'s Tz question ranks
/// the camera-centre reading first, and the verdict's row settles on it.
fn takes_centre(report: &FitReport) -> Result<(), String> {
    let q = report.question(QuestionId::Tz).ok_or("Tz wasn't asked")?;
    let planted = Answer::Tz(TranslationConv::CameraCentre);
    held(q.best == Some(planted), || {
        format!("Tz ranks {:?} first", q.best)
    })?;
    let entry = fit::verdict(report, Some(report), &rules(false));
    says(&entry, QuestionId::Tz, Outcome::Settled)?;
    let tz = entry.geometry.tz;
    held(tz == TranslationConv::CameraCentre, || {
        format!("the row settles on {tz:?}")
    })
}

/// A row of the report, and the controls its truth owes.
struct Row {
    truth: String,
    expected: &'static str,
    got: Result<(), String>,
    /// The expected verdict on the reports rejudged under a rule that
    /// never settles, and under one that always does.
    never: Result<(), String>,
    always: Result<(), String>,
    /// Which of the two must fail on this truth.
    fails: [bool; 2],
    fit: Fit,
    /// The planted geometry as the space holds it, where the truth has
    /// one.
    planted: Option<Geometry>,
}

impl Row {
    /// A row of `fit`, judged by `check` on the reports as they are and
    /// as each settle rule rejudges them.
    fn of(
        truth: String,
        expected: &'static str,
        fails: [bool; 2],
        fit: Fit,
        check: impl Fn(&dyn Fn(&FitReport) -> FitReport) -> Result<(), String>,
    ) -> Row {
        Row {
            truth,
            expected,
            got: check(&FitReport::clone),
            never: check(&unsettled),
            always: check(&|report| fit::rejudge(report, &settling(true))),
            fails,
            fit,
            planted: None,
        }
    }

    /// The row of a truth planted as `geo`.
    fn planted(self, geo: &Geometry) -> Row {
        Row {
            planted: Some(geo.clone()),
            ..self
        }
    }

    fn json(&self) -> Value {
        let said = |outcome: &Result<(), String>| match outcome {
            Ok(()) => "holds".to_owned(),
            Err(why) => why.clone(),
        };
        let report = &self.fit.report;
        let [from, to] = self.fit.marks.g.unwrap_or([f64::NAN; 2]);
        let informed = report
            .frames
            .iter()
            .filter(|row| row.at_rest)
            .map(|row| row.informed_bins)
            .min();
        // What the last pass's classes were judged under: every member
        // carries it.
        let under = report
            .classes
            .first()
            .and_then(|class| class.members.first());
        let asked = |id: QuestionId| {
            report.question(id).map(|q| {
                json!({
                    "best": q.best.map(|best| format!("{best:?}")),
                    "best_px": q.best_px,
                    "runner_up_px": q.runner_up_px,
                    "conditions": q.conditions,
                    "settled": q.settled,
                })
            })
        };
        let planted_class = self.planted.as_ref().and_then(|geo| {
            let holds = |class: &fit::Class| class.members.iter().any(|m| same(m, geo));
            let rank = report.classes.iter().position(holds)?;
            Some(json!({"rank": rank, "residual_px": report.classes[rank].residual_px}))
        });
        let gross = report.gross.as_ref();
        let led = gross.and_then(|gross| gross.ranking.first());
        json!({
            "truth": self.truth,
            "expected": self.expected,
            "got": said(&self.got),
            "pass": self.got.is_ok(),
            "ncc": gross.map(|gross| gross.best_ncc),
            "stage_g_best_binding": led.map(|led| format!("{:?}", led.geometry.binding)),
            "survivors": gross.map(|gross| gross.survivors),
            "classes": report.classes.len(),
            "sigma_px": report.question(QuestionId::Q6).map(|q| q.sigma_px),
            "informed_bins": informed,
            "judged_under": under.map(|geo| json!({
                "generation": format!("{:?}", geo.generation),
                "v6": format!("{:?}", geo.v6),
                "tz": format!("{:?}", geo.tz),
            })),
            "q6": asked(QuestionId::Q6),
            "tz": asked(QuestionId::Tz),
            "planted_class": planted_class,
            "never_settling": said(&self.never),
            "always_settling": said(&self.always),
            "write_s": self.fit.file_s[0],
            "decode_s": self.fit.file_s[1],
            "wall_s": self.fit.wall_s,
            "rest_s": from,
            "stage_g_s": to - from,
            "stage_g_shared": self.fit.shared,
            "stage_fj_s": self.fit.wall_s - to,
            "strips_s": report.cost.unwrap_s,
            "unwraps": report.cost.unwraps,
            "predict_s": report.cost.predict_s,
            "predicts": report.cost.predicts,
        })
    }
}

/// What the matrix has run so far.
struct Matrix {
    dir: TempDir,
    rows: Vec<Row>,
    /// What a truth measured beside its rows, by its name.
    tables: Vec<(&'static str, Value)>,
    /// What a truth checks beside its rows.
    checks: Vec<(&'static str, Result<(), String>)>,
    /// Outcomes that must fail, each a control of its truth.
    controls: Vec<(&'static str, Result<(), String>)>,
    /// The next file's take number and noise seed.
    files: u32,
    /// Geometry 1's first heading fitted over the whole space from its
    /// own calibration, which the redirect truths' controls read
    /// ([`Matrix::plain`]).
    plain: Option<FitReport>,
}

impl Matrix {
    /// `truth`'s clip, written and decoded.
    fn clip(&mut self, truth: &Truth) -> Clip {
        self.files += 1;
        Clip::write(
            truth,
            &self.dir.0,
            self.files,
            NOISE + NOISE_STEP * u64::from(self.files),
        )
    }

    /// A seeded geometry in its three cases, which share stage G: R = ∞
    /// in two headings, each the other's second scene, and R = 1.5 m.
    fn geometry(&mut self, seed: u64) {
        let name = |case: &str| format!("geometry-{seed}/{case}");
        let knobs = Knobs::default();
        let far_a = Truth::of(planted::planted(seed)).open();
        let far_b = far_a.clone().turned();
        let near = Truth::of(planted::planted(seed)).near();
        let clips = [&far_a, &far_b, &near].map(|truth| self.clip(truth));
        let fits = [Kind::Open, Kind::Open, Kind::Wall].map(planted::options);
        let [a, b, wall] =
            [0, 1, 2].map(|at| fit_of(&far_a.cal, &clips[at], Candidates::All, &fits[at], &knobs));
        let geo = space(&far_a);
        if seed == 1 {
            // Take 0, which no row's file takes ([`Matrix::clip`] counts
            // from 1).
            let found = Clip::write(&near, &self.dir.0, 0, PAST_NOISE);
            self.past_the_search(&near, &found, &geo);
        }
        let wants = [&far_a, &far_b, &near].map(|truth| Want {
            geo: geo.clone(),
            truth,
            clip: &clips[0],
        });
        let (ra, rb, rw) = (a.report.clone(), b.report.clone(), wall.report.clone());
        if seed == GEOMETRIES[0] && self.plain.is_none() {
            self.plain = Some(ra.clone());
        }
        const FAR: &str = "every rule settles on the planted class, binding, reading and \
                           canvas map over the two headings, the scale within 0.1 %";
        const NEAR: &str = "the gross class, the relative roll, the binding and the reading \
                            settle, the fine class open";
        let rows = [
            Row::of(name("far-a"), FAR, [true, false], a, |judged| {
                wants[0].far(&judged(&ra), &judged(&rb))
            }),
            Row::of(name("far-b"), FAR, [true, false], b, |judged| {
                Want {
                    clip: &clips[1],
                    ..Want {
                        geo: geo.clone(),
                        truth: &far_b,
                        clip: &clips[1],
                    }
                }
                .far(&judged(&rb), &judged(&ra))
            }),
            Row::of(name("near"), NEAR, [true, false], wall, |judged| {
                Want {
                    geo: geo.clone(),
                    truth: &near,
                    clip: &clips[2],
                }
                .near(&judged(&rw), &judged(&ra))
            }),
        ];
        self.rows.extend(rows.map(|row| row.planted(&geo)));
    }

    /// What lies past the search ranks nothing: the fault that failed
    /// geometry 1's wall once stage J read each answer from where the
    /// group's own fit ended. `clip`, the wall's on the draw that fault
    /// was found on ([`PAST_NOISE`]), is fitted to one group
    /// that isn't the camera's, from the placeholder and kept to its
    /// readings. Under d0 to d4 alone the group's fit with its centres
    /// held leaves 12 px and ends 3° from its unwrap, and from there a
    /// reading that isn't the camera's carries all but a few bins past
    /// the strips' search and fits those exactly: it ranked first at
    /// 0.0001 px along the seam, the passes switched to it, and under it
    /// stage F's own steps ended on one bin of sixty. Q5 ranks the
    /// planted reading first.
    ///
    /// Control: the fit as it was (`FitTest::past_free`), under which
    /// another reading ranks first.
    fn past_the_search(&mut self, truth: &Truth, clip: &Clip, planted: &Geometry) {
        let stray = Geometry {
            binding: Binding::Reversed,
            extrinsics: Extrinsics::Stored(EulerConv {
                axes: [Axis::X, Axis::Z, Axis::Y],
                order: [Angle::Yaw, Angle::Pitch, Angle::Roll],
                signs: [Sign::Plus, Sign::Plus, Sign::Minus],
                roll_offset: QuarterTurn::Minus90,
            }),
            turn: TurnAxis::Y,
            ..planted::base()
        };
        assert!(!same(&stray, planted), "the stray group is the camera's");
        let alone = Knobs {
            switches: 0,
            seek: false,
            ..Knobs::default()
        };
        let reading = planted::calibration_reading(truth);
        let mut table = Vec::new();
        let mut ranked = |past_free: bool| {
            let opts = FitOptions {
                test: FitTest {
                    past_free,
                    ..FitTest::default()
                },
                ..planted::options(Kind::Wall)
            };
            let given = Candidates::Given(vec![stray.clone()]);
            let fit = fit_of(&truth.cal, clip, given, &opts, &alone);
            let q5 = fit.report.question(QuestionId::Q5).cloned();
            let q5 = q5.ok_or("Q5 wasn't asked")?;
            let q6 = fit.report.question(QuestionId::Q6);
            table.push(json!({
                "past_free": past_free,
                "class_px": q6.map(|q| q.best_px),
                "q5_best": q5.best.map(|best| format!("{best:?}")),
                "q5_best_along_px": q5.best_px,
                "q5_runner_up_along_px": q5.runner_up_px,
                "wall_s": fit.wall_s,
            }));
            held(q5.best == Some(Answer::Reading(reading)), || {
                format!(
                    "Q5 ranks {:?} first at {:.4} px along the seam, {:.4} px the next",
                    q5.best, q5.best_px, q5.runner_up_px
                )
            })
        };
        let (check, control) = (ranked(false), ranked(true));
        self.checks.push((
            "past the search: the planted reading ranks first on a group that isn't the camera's",
            check,
        ));
        self.controls.push((
            "past the search: the planted reading first with what lies past the search free",
            control,
        ));
        self.tables.push(("past-the-search", json!(table)));
    }

    /// Geometry 1's first heading, with no lens turned and its stored
    /// calibration the one it was drawn under, fitted over the whole
    /// space: the fit a redirect truth's row must fail, since every rule
    /// settles on it. Geometry 1's run fits it already, as its `far-a`,
    /// and so does `scale-1.006`'s control; a truth run without either
    /// fits it here.
    fn plain(&mut self) -> FitReport {
        if let Some(report) = &self.plain {
            return report.clone();
        }
        let truth = Truth::of(planted::planted(GEOMETRIES[0])).open();
        let (_clip, fit) = self.whole(&truth, &planted::options(Kind::Open));
        self.plain = Some(fit.report.clone());
        fit.report
    }

    /// A scale of 1.006 at R = ∞: geometry 1's first heading under
    /// stored focals 1.006 times too short, which no listed canvas map
    /// makes up. Q4 names a fitted map and the entry is `Fitted`.
    ///
    /// Control: the same clip fitted under the stored calibration it was
    /// drawn under, on which the row's check must fail; Q4 settles there
    /// on a listed map.
    fn scale(&mut self) {
        let truth = Truth::of(planted::planted(GEOMETRIES[0])).open();
        let clip = self.clip(&truth);
        let mut stored = truth.cal;
        for block in &mut stored.blocks {
            block.fx /= 1.006;
            block.fy /= 1.006;
        }
        let opts = planted::options(Kind::Open);
        let fit = fit_of(&stored, &clip, Candidates::All, &opts, &Knobs::default());
        let report = fit.report.clone();
        let fitted_scale = |report: &FitReport| {
            let entry = fit::verdict(report, Some(report), &rules(false));
            says(&entry, QuestionId::Q4, Outcome::Redirect)?;
            let CanvasMap::Fitted { scale } = entry.geometry.canvas else {
                return Err(format!("the canvas map is {:?}", entry.geometry.canvas));
            };
            held((scale - 1.006).abs() <= 1e-3, || {
                format!("the fitted map's scale is {scale}")
            })?;
            held(entry.geometry.status == Status::Fitted, || {
                format!("the entry is {:?}", entry.geometry.status)
            })
        };
        let true_fit = fit_of(&truth.cal, &clip, Candidates::All, &opts, &Knobs::default());
        let unscaled = true_fit.report;
        let entry = fit::verdict(&unscaled, Some(&unscaled), &rules(false));
        self.checks.push((
            "scale-1.006: Q4 settled under the calibration the clip was drawn under",
            says(&entry, QuestionId::Q4, Outcome::Settled),
        ));
        self.controls.push((
            "scale-1.006: the row's check under the calibration the clip was drawn under",
            fitted_scale(&unscaled),
        ));
        if self.plain.is_none() {
            self.plain = Some(unscaled);
        }
        const WANT: &str = "Q4 redirects to a fitted canvas map of scale 1.006, and the entry \
                            is Fitted";
        let row = Row::of(
            "scale-1.006".to_owned(),
            WANT,
            REDIRECT_FAILS,
            fit,
            |judged| fitted_scale(&judged(&report)),
        );
        self.rows.push(row);
    }

    /// `truth`'s own clip, fitted over the whole space from the truth's
    /// stored calibration.
    fn whole(&mut self, truth: &Truth, opts: &FitOptions) -> (Clip, Fit) {
        let clip = self.clip(truth);
        let fit = fit_of(&truth.cal, &clip, Candidates::All, opts, &Knobs::default());
        (clip, fit)
    }

    /// A relative rotation 0.3° from every prediction: geometry 1 over
    /// the ground with the lens of block 1 turned 0.3° about the axis,
    /// of 13, that takes it farthest from every candidate's prediction.
    ///
    /// Control: the row's check of the fit on geometry 1 with no lens
    /// turned ([`Matrix::plain`]), against that clip's own relative
    /// rotation, which a candidate predicts. Beside it, a check that Q6
    /// settles on that clip: a stage J that never names a class passes
    /// the control, and a verdict that redirects Q6 on every fit, with
    /// the member's stored extrinsics, fails the check.
    fn rotation(&mut self) {
        let mut truth = Truth::of(planted::planted(GEOMETRIES[0])).open();
        let (cal, geo) = (truth.calibration(), space(&truth));
        let rig = planted::rig_of(&cal, &geo);
        let at = planted::relative(&rig);
        let predicted: Vec<DQuat> = fit::candidates(&cal, &geo)
            .iter()
            .filter(|other| other.binding == geo.binding)
            .map(|other| planted::relative(&planted::rig_of(&cal, other)))
            .collect();
        let nearest = |moved: DQuat| {
            let off = predicted.iter().map(|at| apart_deg(*at, moved));
            off.fold(f64::INFINITY, f64::min)
        };
        let mut best = (0.0, DQuat::IDENTITY);
        for axis in AXES {
            let turn = DQuat::from_axis_angle(DVec3::from(axis).normalize(), 0.3f64.to_radians());
            let off = nearest(turn.inverse() * at);
            if off > best.0 {
                best = (off, turn);
            }
        }
        let (off, turn) = best;
        // Block 1's lens, on its track: to_rig is lens_from_rig's
        // inverse, so the relative rotation becomes turn⁻¹ · at.
        let lens = &mut truth.rig.lenses[rig.lenses[1].track];
        lens.to_rig *= turn;
        let moved = turn.inverse() * at;
        let (_clip, fit) = self.whole(&truth, &planted::options(Kind::Open));
        let report = fit.report.clone();
        self.tables.push((
            "rotation-0.3",
            json!({"nearest_prediction_deg": off, "candidates_of_the_binding": predicted.len()}),
        ));
        // The fit's half of the row's check, against the relative
        // rotation of the clip's truth.
        let fitted_rotation = |report: &FitReport, truth: DQuat| {
            let entry = fit::verdict(report, Some(report), &rules(false));
            says(&entry, QuestionId::Q6, Outcome::Redirect)?;
            let Extrinsics::Fitted { relative, .. } = entry.geometry.extrinsics else {
                return Err(format!(
                    "the extrinsics are {:?}",
                    entry.geometry.extrinsics
                ));
            };
            let miss = apart_deg(relative.normalize(), truth);
            held(miss <= 0.05, || {
                format!("the fitted rotation is {miss}° from the truth")
            })?;
            held(entry.geometry.status == Status::Fitted, || {
                format!("the entry is {:?}", entry.geometry.status)
            })
        };
        let plain = self.plain();
        self.checks.push((
            "rotation-0.3: Q6 settled on geometry 1 with no lens turned",
            says(
                &fit::verdict(&plain, Some(&plain), &rules(false)),
                QuestionId::Q6,
                Outcome::Settled,
            ),
        ));
        self.controls.push((
            "rotation-0.3: the row's check on geometry 1 with no lens turned, against its own \
             relative rotation",
            fitted_rotation(&plain, at),
        ));
        const WANT: &str = "no candidate predicts the rotation: Extrinsics::Fitted within \
                            0.05° of the truth's, the entry Fitted";
        let row = Row::of(
            "rotation-0.3".to_owned(),
            WANT,
            REDIRECT_FAILS,
            fit,
            |judged| {
                held(off >= 0.2, || format!("a candidate predicts within {off}°"))?;
                fitted_rotation(&judged(&report), moved)
            },
        );
        self.rows.push(row);
    }

    /// d5 to d12 = 0: geometry 1 over the ground on a camera whose
    /// stored V6 terms past d4 are all 0, so that the 21 readings are
    /// one lens. Q5 redirects to radial only, "not measurable".
    ///
    /// Control: the row's check on geometry 1 with `x5_like_v6`'s d5 to
    /// d12 kept ([`Matrix::plain`]), where Q5 settles on its reading.
    fn radial(&mut self) {
        let mut cal = x5_like_v6();
        let StoredDist::V6 { d } = &mut cal.dist else {
            panic!("x5_like_v6 is V6");
        };
        for term in d.iter_mut().flat_map(|block| &mut block[5..]) {
            *term = 0.0;
        }
        let truth = Truth::with(cal, planted::planted(GEOMETRIES[0])).open();
        let (_clip, fit) = self.whole(&truth, &planted::options(Kind::Open));
        let report = fit.report.clone();
        let radial_only = |report: &FitReport| {
            let entry = fit::verdict(report, Some(report), &rules(false));
            says(&entry, QuestionId::Q5, Outcome::Redirect)?;
            let text = text_of(&entry, QuestionId::Q5);
            held(text.contains("not measurable"), || text.clone())?;
            held(entry.geometry.v6 == V6Reading::RADIAL_ONLY, || {
                format!("the entry's reading is {:?}", entry.geometry.v6)
            })
        };
        let plain = self.plain();
        self.controls.push((
            "radial-only: the row's check on geometry 1 with its d5 to d12 kept",
            radial_only(&plain),
        ));
        const WANT: &str = "Q5 redirects to radial only: d5 to d12 not measurable at the seam";
        let row = Row::of(
            "radial-only".to_owned(),
            WANT,
            REDIRECT_FAILS,
            fit,
            |judged| radial_only(&judged(&report)),
        );
        self.rows.push(row);
    }

    /// A binding swap that is a common rotation: a camera whose blocks
    /// are equal but for their rolls, far off with no ground. The two
    /// bindings are one rig turned about block 1's turn axis, so Q2b
    /// can't tell them and keeps `Reversed`, "indistinguishable".
    fn binding(&mut self) {
        let mut cal = x5_like_v6();
        let (first, square) = (cal.blocks[0], f64::from(cal.canvas[1]));
        let [yaw, pitch, _] = first.ypr_deg;
        cal.blocks[1] = BlockTruth {
            cx: first.cx + square,
            ypr_deg: [yaw, pitch, cal.blocks[1].ypr_deg[2]],
            t_m: cal.blocks[1].t_m,
            ..first
        };
        if let StoredDist::V6 { d } = &mut cal.dist {
            d[1] = d[0];
        }
        let mut truth = Truth::with(cal, planted::planted(GEOMETRIES[0]));
        truth.rig.scene_radius_m = None;
        truth.rig.ground_m = None;
        let opts = FitOptions {
            ground: false,
            tripod_height_m: None,
            ..planted::options(Kind::Open)
        };
        let (_clip, fit) = self.whole(&truth, &opts);
        let report = fit.report.clone();
        const WANT: &str = "Q2b redirects: indistinguishable at the seam, Reversed kept";
        let row = Row::of(
            "binding-common".to_owned(),
            WANT,
            [false, true],
            fit,
            |judged| {
                let report = judged(&report);
                let entry = fit::verdict(&report, Some(&report), &rules(false));
                says(&entry, QuestionId::Q2b, Outcome::Redirect)?;
                let text = text_of(&entry, QuestionId::Q2b);
                held(text.contains("indistinguishable"), || text.clone())?;
                held(entry.geometry.binding == Binding::Reversed, || {
                    format!("the entry's binding is {:?}", entry.geometry.binding)
                })
            },
        );
        self.rows.push(row);
    }

    /// Kannala–Brandt with vignetting, fitted as Mei: geometry 1 over
    /// the ground with each lens an equisolid KB lens that has the Mei
    /// lens's radius and slope at 90° off its axis (r = 2f sin(θ/2) with
    /// f = r(90°)/√2: ξ = 2 gives the same slope there), and a falloff
    /// of 1 − 0.1 θ². No class settles, or the residual floor redirects.
    fn kb(&mut self) {
        let mut truth = Truth::of(planted::planted(GEOMETRIES[0])).open();
        for lens in &mut truth.rig.lenses {
            let (TruthModel::Mei { fx, fy, cx, cy, .. } | TruthModel::MeiV6 { fx, fy, cx, cy, .. }) =
                lens.model
            else {
                panic!("x5_like_v6's lenses are Mei's");
            };
            let seam = lens.model.forward(DVec3::X).unwrap();
            let scale = (seam.x - cx) / fx / std::f64::consts::SQRT_2;
            lens.model = TruthModel::Kb {
                base: KbBase::Equisolid,
                fx: fx * scale,
                fy: fy * scale,
                cx,
                cy,
                k: [0.0; 5],
                p: [0.0; 2],
                pe: [0.0; 2],
                s: [0.0; 4],
            };
            lens.vignette = [-0.1, 0.0, 0.0];
        }
        let (_clip, fit) = self.whole(&truth, &planted::options(Kind::Open));
        let report = fit.report.clone();
        let said = fit::verdict(&report, Some(&report), &rules(false));
        self.tables.push((
            "kb-as-mei",
            json!({
                "stitchable": said.stitchable,
                "q6": text_of(&said, QuestionId::Q6),
                "floor": text_of(&said, QuestionId::Floor),
                "usable": text_of(&said, QuestionId::Usable),
                "status": format!("{:?}", said.geometry.status),
            }),
        ));
        const WANT: &str = "no class settles, or the residual floor redirects";
        let row = Row::of("kb-as-mei".to_owned(), WANT, KB_FAILS, fit, |judged| {
            let report = judged(&report);
            let entry = fit::verdict(&report, Some(&report), &rules(false));
            let class = says(&entry, QuestionId::Q6, Outcome::Settled);
            let floor = says(&entry, QuestionId::Floor, Outcome::Redirect);
            held(!entry.stitchable || class.is_err() || floor.is_ok(), || {
                format!(
                    "a class settles with the floor held: {} / {}",
                    text_of(&entry, QuestionId::Q6),
                    text_of(&entry, QuestionId::Floor)
                )
            })
        });
        self.rows.push(row);
    }

    /// Lens 1 half a frame late with a 21 ms readout, the rig panning
    /// between two rests: geometry 1 over the ground, at rest through
    /// frame 2.2, turning about +Y at 10°/s to frame 3.6 and at 20°/s to
    /// frame 5, and at rest from there, 0.93° on. A track's rows are
    /// read down it over the readout, 0.63 of a frame (U16), track 1's
    /// half a frame after track 0's, and a frame's turn is track 0's to
    /// its next frame: frames 1 to 4 turn 0.04°, 0.33°, 0.57° and 0.46°,
    /// and the other six are at rest.
    ///
    /// On the frames the fit finds at rest the verdict is the planted
    /// one, and the fit deals no moving frame to a set, so nothing it
    /// settles reads one (control: the same asked of the frames at
    /// rest).
    ///
    /// Of the moving frames 8.5 asks the half frame within 0.1 frame. A
    /// lens late by Δt under a turn ω shows a rigid relative rotation
    /// ωΔt, so the slope of the seam's rigid terms on the turn is Δt in
    /// frames. The rows are each frame's turn and the a1, b1 and c0 of
    /// its seam under the planted rig, written to the table; the slope
    /// is the test's own least squares of each term on the turn, the
    /// three slopes' length ([`plain_slope`]), and must be half a frame
    /// within 0.1. Control: the frames at rest alone, which turn through
    /// nothing. `fit::offset::regress` on the same rows must give half a
    /// frame within 0.1 with a standard error of 0.1 frame at most, and
    /// fail that on the frames at rest alone, whose slope is noise:
    /// 2.93 ± 0.54 frames on 2026-11-29 and 0.95 ± 0.82 on an earlier
    /// draw, a spread that puts it in the band its size alone was held
    /// to about one draw in ten; the moving frames give 0.527 ± 0.059.
    /// The sign of a late lens's slope is `regress`'s to say, so both
    /// checks hold its size.
    fn rolling(&mut self) {
        let mut truth = Truth::of(planted::planted(GEOMETRIES[0])).open();
        truth.rig.late_frames = [0.0, LATE_FRAMES];
        truth.rig.readout_s = 0.021;
        let fps = truth.rig.motion.fps;
        let pan = |from: f64, to: f64, deg_per_s: f64| Pan {
            start_s: from / fps,
            end_s: to / fps,
            axis: DVec3::Y,
            deg_per_s,
        };
        truth.rig.motion.turns = vec![pan(2.2, 3.6, 10.0), pan(3.6, 5.0, 20.0)];
        let (clip, fit) = self.whole(&truth, &planted::options(Kind::Open));
        let report = fit.report.clone();
        let at_rest: Vec<u32> = report
            .frames
            .iter()
            .filter(|row| row.at_rest)
            .map(|row| row.index)
            .collect();
        let turns: Vec<f64> = report.frames.iter().map(|row| row.turn_deg).collect();
        // The regression's rows: each frame's turn, and its seam's rigid
        // terms under the planted rig.
        let rig = planted::rig_of(&truth.calibration(), &truth.geometry());
        let rows: Vec<(bool, OffsetRow)> = report
            .frames
            .iter()
            .enumerate()
            .filter_map(|(k, row)| {
                let seam = planted::seam_signature(&planted::pair(&clip, k), &rig).ok()?;
                let at = OffsetRow {
                    turn_deg: row.turn_deg,
                    a1: seam.a1,
                    b1: seam.b1,
                    c0: seam.c0,
                };
                Some((row.at_rest, at))
            })
            .collect();
        let of = |rest_only: bool| -> Vec<OffsetRow> {
            let kept = rows.iter().filter(|(rest, _)| *rest || !rest_only);
            kept.map(|(_, row)| *row).collect()
        };
        let half = |frames: f64| {
            held((frames.abs() - LATE_FRAMES).abs() <= 0.1, || {
                format!("the slope is {frames} frames")
            })
        };
        // `regress`'s slope, determined: half a frame, and told within
        // 0.1 frame.
        let determined = |slope: offset::Slope| {
            half(slope.frames).and(held(slope.se_frames <= 0.1, || {
                format!("the slope is {} ± {} frames", slope.frames, slope.se_frames)
            }))
        };
        let plain = plain_slope(&of(false));
        let mut moving = plain.clone().and_then(half);
        self.controls.push((
            "rolling-shutter: half a frame read from the frames at rest alone",
            plain_slope(&of(true)).and_then(half),
        ));
        let dealt = |moving: bool| {
            let of = report.frames.iter().filter(|row| row.at_rest != moving);
            of.filter(|row| row.set.is_some()).count()
        };
        moving = moving.and(held(dealt(true) == 0, || {
            format!("{} moving frames are in a set", dealt(true))
        }));
        self.controls.push((
            "rolling-shutter: no frame at rest dealt to a set",
            held(dealt(false) == 0, || {
                format!("{} frames at rest are in a set", dealt(false))
            }),
        ));
        let mut table = json!({
            "at_rest": at_rest,
            "turn_deg": turns,
            "moving_frames_in_a_set": dealt(true),
            "plain_slope_frames": plain.clone().ok(),
            "regression_rows": rows
                .iter()
                .map(|(rest, row)| json!({
                    "at_rest": rest,
                    "turn_deg": row.turn_deg,
                    "a1": row.a1,
                    "b1": row.b1,
                    "c0": row.c0,
                }))
                .collect::<Vec<Value>>(),
        });
        let slope = offset::regress(&of(false));
        table["regress_frames"] = json!([slope.frames, slope.se_frames]);
        moving = moving.and(determined(slope));
        let rest = offset::regress(&of(true));
        table["regress_rest_frames"] = json!([rest.frames, rest.se_frames]);
        self.controls.push((
            "rolling-shutter: half a frame by regress from the frames at rest alone",
            determined(rest),
        ));
        self.tables.push(("rolling-shutter", table));
        let want = Want {
            geo: space(&truth),
            truth: &truth,
            clip: &clip,
        };
        const WANT: &str = "on the frames at rest, every rule settles on the planted geometry; \
                            the moving frames are in no set and give half a frame within 0.1";
        let row = Row::of(
            "rolling-shutter".to_owned(),
            WANT,
            [true, false],
            fit,
            |judged| {
                held(at_rest == [0, 5, 6, 7, 8, 9], || {
                    format!("the frames at rest are {at_rest:?}")
                })?;
                moving.clone()?;
                want.far(&judged(&report), &judged(&report))
            },
        );
        self.rows.push(row.planted(&space(&truth)));
    }

    /// The review's F019: a wall 1.5 m off with clutter at 3 to 5 m, as
    /// clip 8's note states its scene, on geometry 1. The wall is
    /// synth's ground plane, 1.5 m from a rig that a turn ended before
    /// frame 0 has rolled a quarter turn about its lenses' axis, so the
    /// plane stands off one side of the seam; the clutter is the scene's
    /// sphere at 4 m behind it. Every frame is at rest.
    ///
    /// The gross class, the relative roll, the binding and the reading
    /// settle under the allowance the stated depths give, and the fine
    /// class stays open. Condition 1 then lets in the planted class's
    /// roll neighbour, 0.05° off in roll, and no class whose roll lies
    /// farther than 0.1° from the planted one's. Controls, on the report
    /// rejudged: under a whole degree's allowance a class farther off in
    /// roll meets condition 1, and under none the planted class fails
    /// it.
    fn wall_and_clutter(&mut self) {
        let mut truth = Truth::of(planted::planted(GEOMETRIES[0]));
        truth.rig.scene_radius_m = Some(4.0);
        truth.rig.ground_m = Some(planted::WALL_M);
        truth.rig.motion.turns = vec![Pan {
            start_s: -2.0,
            end_s: -1.0,
            axis: DVec3::Z,
            deg_per_s: 90.0,
        }];
        let opts = FitOptions {
            depths: Some(Depths {
                wall_m: planted::WALL_M,
                clutter_m: Some([3.0, 5.0]),
            }),
            ..planted::options(Kind::Wall)
        };
        let (clip, fit) = self.whole(&truth, &opts);
        let report = fit.report.clone();
        let geo = space(&truth);
        // Condition 1 as the tests hold it (8.4): a class's residual at
        // most 3σ and the allowance, at 19 px a degree.
        let bound = |q: &fit::Question| 3.0 * q.sigma_px + q.allowance_deg * 19.0;
        let cal = truth.calibration();
        let at = planted::rig_of(&cal, &geo);
        // The classes other than the planted one that meet condition 1,
        // each with how far its prediction's roll about the lens axis
        // lies from the planted one's: the tilts a wall leaves open.
        let others = |report: &FitReport| -> Vec<(f64, f64)> {
            let Some(q) = report.question(QuestionId::Q6) else {
                return Vec::new();
            };
            let meets = report.classes.iter().filter(|class| {
                class.residual_px <= bound(q) && !class.members.iter().any(|m| same(m, &geo))
            });
            meets
                .map(|class| {
                    let rig = planted::rig_of(&cal, &class.members[0]);
                    (class.residual_px, planted::offset_deg(&at, &rig).z.abs())
                })
                .collect()
        };
        // Condition 1 lets in no class whose roll lies more than 0.1°
        // from the planted one's: its roll neighbour, 0.05° off, it does.
        let none_far = |report: &FitReport| -> Result<(), String> {
            match others(report).iter().find(|(_, off)| *off > 0.1) {
                None => Ok(()),
                Some((px, off)) => Err(format!(
                    "a class {off:.3}° in roll from the planted one meets condition 1, at {px:.3} px"
                )),
            }
        };
        let allowed = |deg: f64| {
            let test = FitTest {
                allowance_deg: Some(deg),
                ..FitTest::default()
            };
            fit::rejudge(&report, &test)
        };
        let (whole, none) = (allowed(1.0), allowed(0.0));
        let q6 = report.question(QuestionId::Q6).cloned();
        let without = none.question(QuestionId::Q6).map(|q| q.conditions[0]);
        let residuals: Vec<f64> = report.classes.iter().map(|c| c.residual_px).collect();
        self.tables.push((
            "f019-wall-clutter",
            json!({
                "best_px": q6.as_ref().map(|q| q.best_px),
                "sigma_px": q6.as_ref().map(|q| q.sigma_px),
                "allowance_deg": q6.as_ref().map(|q| q.allowance_deg),
                "conditions": q6.as_ref().map(|q| q.conditions),
                "condition_1_at_allowance_0": without,
                "others_meeting_condition_1_px_deg": others(&report),
                "others_at_allowance_1_px_deg": others(&whole),
                "class_residuals_px": residuals.iter().take(8).collect::<Vec<_>>(),
            }),
        ));
        self.controls.push((
            "F019: no class far in roll from the planted one meeting condition 1 under a whole \
             degree's allowance",
            none_far(&whole),
        ));
        if F019_NEEDS_ITS_ALLOWANCE {
            let q = none.question(QuestionId::Q6);
            self.controls.push((
                "F019: the planted class's condition 1 with no allowance",
                held(q.is_some_and(|q| q.conditions[0]), || {
                    "condition 1 fails".to_owned()
                }),
            ));
        }
        let want = Want {
            geo: geo.clone(),
            truth: &truth,
            clip: &clip,
        };
        const WANT: &str = "the gross class, the relative roll, the binding and the reading \
                            settle under the clip's allowance, the fine class open, and no \
                            class over 0.1° in roll from the planted one meets condition 1";
        let row = Row::of(
            "f019-wall-clutter".to_owned(),
            WANT,
            [true, false],
            fit,
            |judged| {
                let report = judged(&report);
                want.near(&report, &report)?;
                none_far(&report)
            },
        );
        self.rows.push(row);
    }

    /// The review's F021: a geometry planted under the camera-centre
    /// reading of the translation with block 1's turn about X, at
    /// R = 1.5 m. The Tz question ranks the planted reading first, and
    /// the verdict's row settles on it ([`takes_centre`]), which a rule
    /// that never settles must fail. Controls: the same clip fitted with
    /// every rig's t negated, on which the row must not settle; and the
    /// row's own check on that fit, which ranks the camera-centre reading
    /// first too.
    fn camera_centre(&mut self) {
        let seed = (1..)
            .find(|seed| planted::planted(*seed).turn == TruthTurn::X)
            .unwrap();
        let conventions = Planted {
            tz: TruthTz::CameraCentre,
            ..planted::planted(seed)
        };
        let truth = Truth::of(conventions).near();
        let opts = planted::options(Kind::Wall);
        let (clip, fit) = self.whole(&truth, &opts);
        let knobs = Knobs {
            negate_t: true,
            ..Knobs::default()
        };
        let negated = fit_of(&truth.cal, &clip, Candidates::All, &opts, &knobs);
        let settles = |report: &FitReport| {
            let entry = fit::verdict(report, Some(report), &rules(false));
            says(&entry, QuestionId::Tz, Outcome::Settled).map(|()| entry.geometry.tz)
        };
        let ranked = |report: &FitReport| report.question(QuestionId::Tz).cloned();
        let median = |report: &FitReport| match report.fine.as_ref().map(|fine| &fine.depth) {
            Some(SceneDepth::Sectors(q)) => Some(fit::judge::median_q(q)),
            _ => None,
        };
        self.tables.push((
            "f021-camera-centre",
            json!({
                "seed": seed,
                "tz": ranked(&fit.report).map(|q| format!("{q:?}")),
                "row": format!("{:?}", settles(&fit.report)),
                "median_q": median(&fit.report),
                "negated_tz": ranked(&negated.report).map(|q| format!("{q:?}")),
                "negated_row": format!("{:?}", settles(&negated.report)),
                "negated_median_q": median(&negated.report),
            }),
        ));
        self.controls.push((
            "F021: the tz row settling on the negated t",
            settles(&negated.report).map(|_| ()),
        ));
        self.controls.push((
            "F021: the row's check on the negated t",
            takes_centre(&negated.report),
        ));
        let (report, other) = (fit.report.clone(), negated.report.clone());
        const WANT: &str = "Tz ranks the camera-centre reading first, and the row settles on it";
        let row = Row::of(
            "f021-camera-centre".to_owned(),
            WANT,
            [true, false],
            fit,
            |judged| takes_centre(&judged(&report)),
        );
        self.rows.push(row);
        const NOT: &str = "with every rig's t negated, the tz row doesn't settle";
        let row = Row::of(
            "f021-camera-centre/negated-t".to_owned(),
            NOT,
            [false, false],
            negated,
            |judged| match settles(&judged(&other)) {
                Ok(tz) => Err(format!("the row settles on {tz:?}")),
                Err(_) => Ok(()),
            },
        );
        self.rows.push(row);
    }

    /// The review's F026: a truth mirrored on both lenses, which the
    /// seam can't tell from the camera and a handedness check can.
    ///
    /// The camera is `common::fit::self_mirror`'s, its own mirror image
    /// in X, and the mirrored truth is its pair with each lens's picture
    /// flipped left for right: the same camera seeing the scene
    /// reflected in X. No file is coded (`Clip::uncoded`), since the
    /// truth measures handedness and not noise, and each is fitted over
    /// the ground as itself (`Candidates::Given`, the planted geometry
    /// alone, which is the base).
    ///
    /// - That the two flips are one reflection: on the scene infinitely
    ///   far, the seam's terms under the true rig are within 4.2's
    ///   0.03° of zero for the pair as rendered and for the pair
    ///   flipped. Control: one lens flipped alone.
    /// - The row: the gross rule passes on both, each rule comes out the
    ///   same and the two entries hold one geometry, of the planted
    ///   composition, stage G's best NCC is the same within
    ///   [`MIRROR_NCC`] and the median residual within Q6's σ. (The
    ///   entries' binding is Reversed where the planted one is Direct:
    ///   this camera's blocks are all but equal, so Q2b finds its
    ///   bindings indistinguishable and keeps Reversed, on both.)
    /// - The handedness check (`common::fit::handedness`), on frame 0 of
    ///   the same camera seeing `Grid`, stitched under each fit's entry:
    ///   the unmirrored truth reads the right way round. Control: the
    ///   mirrored one. `SeamLines`' own two readings are in the table.
    fn mirrored(&mut self) {
        let far = planted::self_mirror();
        let truth = far.clone().open();
        let across = match planted::mirror_axis(&truth) {
            Ok(across) => across,
            Err(why) => {
                self.checks
                    .push(("f026-mirrored: one reflection", Err(why)));
                return;
            }
        };
        let (cal, geo) = (truth.calibration(), truth.geometry());
        let rig = planted::rig_of(&cal, &geo);
        let seam = |flipped: [bool; 2]| {
            let clip = Clip::uncoded(&far, flipped);
            planted::nothing_planted(&planted::pair(&clip, 0), &rig)
        };
        let seams = [[false; 2], [true; 2], [true, false]].map(seam);
        let terms = |seam: &Result<Signature, String>| match seam {
            Ok(s) => json!({
                "terms_deg": [s.a0, s.a1, s.b1, s.a2, s.b2, s.c0, s.c1, s.d1],
                "informed_bins": s.informed_bins,
                "median_ncc": s.median_ncc,
            }),
            Err(why) => json!(why),
        };
        let [plain, both, one] = &seams;
        let nothing = |seam: &Result<Signature, String>| seam.clone().map(|_| ());
        self.checks.push((
            "f026-mirrored: nothing planted in the seam of the pair as rendered",
            nothing(plain),
        ));
        self.checks.push((
            "f026-mirrored: nothing planted in the seam of the pair flipped",
            nothing(both),
        ));
        self.controls.push((
            "F026: nothing planted in the seam with one lens flipped alone",
            nothing(one),
        ));

        // The two fits, and each one's entry.
        let opts = planted::options(Kind::Open);
        let clips = [false, true].map(|flip| Clip::uncoded(&truth, [flip; 2]));
        let given = || Candidates::Given(vec![geo.clone()]);
        let [fit, mirrored] =
            [0, 1].map(|at| fit_of(&truth.cal, &clips[at], given(), &opts, &Knobs::default()));
        let entry = |report: &FitReport| fit::verdict(report, Some(report), &rules(false));
        let reports = [fit.report.clone(), mirrored.report.clone()];

        // The handedness check, under each fit's entry.
        let grid = Truth {
            pattern: Pattern::Grid,
            ..truth.clone()
        };
        let grids = [false, true].map(|flip| Clip::uncoded(&grid, [flip; 2]));
        let handed = |at: usize, clips: &[Clip; 2], pattern: Pattern| {
            let rig = planted::rig_of(&cal, &entry(&reports[at]).geometry);
            planted::handedness(&planted::pair(&clips[at], 0), &rig, pattern, across)
        };
        let on_grid = [0, 1].map(|at| handed(at, &grids, Pattern::Grid));
        let on_lines = [0, 1].map(|at| handed(at, &clips, Pattern::SeamLines));
        self.checks.push((
            "f026-mirrored: the unmirrored truth reads the right way round",
            on_grid[0].right_way_round(),
        ));
        self.controls.push((
            "F026: the mirrored truth reads the right way round",
            on_grid[1].right_way_round(),
        ));
        let rms = |handed: &planted::Handed| json!([handed.as_drawn, handed.mirrored]);
        let numbers = |report: &FitReport| {
            let fine = report.fine.as_ref();
            json!({
                "ncc": report.gross.as_ref().map(|gross| gross.best_ncc),
                "median_residual_px": fine.map(|fine| fine.median_residual_px),
                "sigma_px": report.question(QuestionId::Q6).map(|q| q.sigma_px),
                "status": format!("{:?}", entry(report).geometry.status),
            })
        };
        self.tables.push((
            "f026-mirrored",
            json!({
                "reflected_in": across.to_array(),
                "seam_as_rendered": terms(plain),
                "seam_both_flipped": terms(both),
                "seam_one_flipped": terms(one),
                "unmirrored": numbers(&reports[0]),
                "mirrored": numbers(&reports[1]),
                "rms_from_grid_and_its_mirror_image": {
                    "unmirrored": rms(&on_grid[0]),
                    "mirrored": rms(&on_grid[1]),
                },
                "rms_from_seamlines_and_its_mirror_image": {
                    "unmirrored": rms(&on_lines[0]),
                    "mirrored": rms(&on_lines[1]),
                },
            }),
        ));

        const WANT: &str = "the gross rule passes on the mirrored truth as on the unmirrored, \
                            each rule comes out the same and the entries hold one geometry, \
                            the best NCC and the median residual the same within their bounds";
        let row = Row::of(
            "f026-mirrored".to_owned(),
            WANT,
            [false, false],
            mirrored,
            |judged| {
                let [plain, mirrored] = [0, 1].map(|at| judged(&reports[at]));
                let [a, b] = [&plain, &mirrored].map(entry);
                for said in [&a, &b] {
                    says(said, QuestionId::Gross, Outcome::Settled)?;
                }
                let rules = |entry: &Entry| -> Vec<(QuestionId, Outcome)> {
                    let fired = entry.fired.iter();
                    fired.map(|fired| (fired.question, fired.outcome)).collect()
                };
                held(rules(&a) == rules(&b), || {
                    format!("the rules differ: {:?} and {:?}", rules(&a), rules(&b))
                })?;
                // The evidence is left out: it is the rules held above
                // in words, and the geometry held here.
                let conventions = |entry: &Entry| Geometry {
                    evidence: String::new(),
                    ..entry.geometry.clone()
                };
                held(conventions(&a) == conventions(&b), || {
                    format!("the entries differ: {:?} and {:?}", a.geometry, b.geometry)
                })?;
                // The binding aside: this camera's blocks are all but
                // equal, so Q2b can't tell its bindings apart and keeps
                // Reversed on both truths, as 8.6's row has it.
                let composed = |of: &Geometry| (of.extrinsics, of.turn);
                held(composed(&a.geometry) == composed(&geo), || {
                    format!("the entry isn't the planted composition: {:?}", a.geometry)
                })?;
                let ncc = |report: &FitReport| {
                    let gross = report.gross.as_ref();
                    gross.map_or(f64::NAN, |gross| gross.best_ncc)
                };
                let apart = (ncc(&plain) - ncc(&mirrored)).abs();
                held(apart <= MIRROR_NCC, || {
                    format!("the best NCCs are {apart} apart")
                })?;
                let px = |report: &FitReport| {
                    let fine = report.fine.as_ref();
                    fine.map_or(f64::NAN, |fine| fine.median_residual_px)
                };
                let sigma = |report: &FitReport| {
                    let q = report.question(QuestionId::Q6);
                    q.map_or(f64::NAN, |q| q.sigma_px)
                };
                let (apart, sigma) = ((px(&plain) - px(&mirrored)).abs(), sigma(&plain));
                held(apart <= sigma, || {
                    format!("the median residuals are {apart} px apart, σ {sigma} px")
                })
            },
        );
        self.rows.push(row.planted(&geo));
    }

    /// `x5_like_v6` leaves block 0's circle uncut under two of the 21
    /// V6 readings (`common::fit::UNCUT`): a sliver of black at the
    /// middle of the bottom edge of the track that shows block 0, which
    /// is track 1 here, geometry 1 binding the blocks reversed. Geometry
    /// 1's conventions over the ground under each reading, fitted as
    /// itself (`Candidates::Given`, the base the planted geometry, no
    /// other reading tried): each reading's valid and informed bins,
    /// median NCC and median residual, and how far off its axis each
    /// track's lens sees the middle of its bottom edge. The two uncut
    /// ones are no worse than the other 19, and the strips, which end
    /// 101° off a lens's axis, never reach past the circle's 106°, where
    /// the sliver lies. That the sliver is where the table says is held
    /// too: block 0's track sees that point past the circle's end, or
    /// not at all, under the two uncut readings and inside it under the
    /// other 19, the last being the first's control.
    fn sliver(&mut self) {
        let knobs = Knobs {
            readings: false,
            switches: 0,
            ..Knobs::default()
        };
        let opts = planted::options(Kind::Open);
        let reach = 90.0 + opts.spec.half_band_deg + opts.spec.search_deg;
        let mut table = Vec::new();
        let mut seen: Vec<(bool, [f64; 4])> = Vec::new();
        let mut slivers: Vec<(bool, bool, Option<f64>)> = Vec::new();
        for v6 in TruthV6::all() {
            let conventions = Planted {
                v6,
                ..planted::planted(GEOMETRIES[0])
            };
            let truth = Truth::of(conventions).open();
            let clip = self.clip(&truth);
            let geo = truth.geometry();
            let input = FitInput {
                base: geo.clone(),
                ..planted::input(&truth.cal, Candidates::Given(vec![geo]))
            };
            let report = fit::fit_on(&input, &clip, &opts, &knobs).unwrap();
            let rows = || report.frames.iter().filter(|row| row.at_rest);
            let valid = rows().map(|row| row.valid_bins).min().unwrap_or(0);
            let informed = rows().map(|row| row.informed_bins).min().unwrap_or(0);
            let mut nccs: Vec<f64> = rows().map(|row| row.median_ncc).collect();
            nccs.sort_by(f64::total_cmp);
            let ncc = nccs.get(nccs.len() / 2).copied().unwrap_or(f64::NAN);
            let px = report
                .fine
                .as_ref()
                .map_or(f64::NAN, |fine| fine.median_residual_px);
            // How far off its axis each track's lens sees the middle of
            // its bottom edge, the edge itself and not its last pixel's
            // centre, where the model has an image there. The
            // rig's lenses are by track, and a reversed binding puts
            // block 0, whose circle the two readings leave uncut, on
            // track 1.
            let edge = [0, 1].map(|track| {
                let lens = &truth.rig.lenses[track];
                let side = f64::from(lens.side);
                lens.model
                    .inverse(DVec2::new(side / 2.0, side))
                    .map(|d| d.angle_between(DVec3::Z).to_degrees())
            });
            let block_0 = usize::from(truth.planted.binding == TruthBinding::Reversed);
            let uncut = planted::UNCUT.contains(&v6);
            // The sliver: the circle ends before the edge's middle.
            let shows = edge[block_0].is_none_or(|deg| deg > IMAGE_CIRCLE_DEG);
            slivers.push((uncut, shows, edge[block_0]));
            seen.push((uncut, [valid as f64, informed as f64, ncc, px]));
            table.push(json!({
                "reading": format!("{v6:?}"),
                "uncut": uncut,
                "valid_bins": valid,
                "informed_bins": informed,
                "median_ncc": ncc,
                "median_residual_px": px,
                "block_0_track": block_0,
                "bottom_edge_deg_by_track": edge,
            }));
        }
        let cut = |at: usize, worst: fn(f64, f64) -> f64, from: f64| {
            let of = seen.iter().filter(|(uncut, _)| !uncut);
            of.map(|(_, row)| row[at]).fold(from, worst)
        };
        let least = [0, 1, 2].map(|at| cut(at, f64::min, f64::INFINITY));
        let most_px = cut(3, f64::max, 0.0);
        let mut check = held(reach < IMAGE_CIRCLE_DEG, || {
            format!("the strips reach {reach}°, past the circle")
        });
        for (_, row) in seen.iter().filter(|(uncut, _)| *uncut) {
            let no_worse = row[0] >= least[0]
                && row[1] >= least[1]
                && row[2] >= least[2] - 0.01
                && row[3] <= most_px + 0.05;
            check = check.and(held(no_worse, || {
                format!("an uncut reading reads {row:?}, the others at least {least:?} and at most {most_px} px")
            }));
        }
        self.tables.push((
            "sliver",
            json!({"strips_reach_deg": reach, "circle_deg": IMAGE_CIRCLE_DEG, "readings": table}),
        ));
        self.checks.push(("sliver", check));
        // Where the sliver is: on block 0's track under the uncut
        // readings, and under no other.
        let shown = |uncut: bool| -> Result<(), String> {
            match slivers.iter().find(|(is, shows, _)| *is == uncut && !shows) {
                None => Ok(()),
                Some((_, _, edge)) => Err(format!(
                    "block 0's track sees the middle of its bottom edge {edge:?}° off its axis"
                )),
            }
        };
        self.checks
            .push(("sliver: the uncut readings leave one", shown(true)));
        self.controls
            .push(("sliver: the other 19 readings leave one", shown(false)));
    }

    /// Whether a gross control, lens 1 from another scene, drops stage
    /// G's NCC: the planted rig's score on frame 0 of geometry 1 over
    /// the ground, and with lens 1 from the second heading's clip, on
    /// `Grid`, which doesn't repeat inside the search, and on
    /// `SeamLines`, whose checker does.
    fn gross_control(&mut self) {
        let mut table = serde_json::Map::new();
        let mut check = Ok(());
        for pattern in [Pattern::Grid, Pattern::SeamLines] {
            let mut own = Truth::of(planted::planted(GEOMETRIES[0])).open();
            own.pattern = pattern;
            let other = own.clone().turned();
            let (a, b) = (self.clip(&own), self.clip(&other));
            let rig = planted::scored_rig(&own.calibration(), &space(&own));
            let plan = Plan::new(vec![rig]);
            let score = |pair: &LensPair| plan.scores(&Lumas::of(pair))[0];
            let (same, swapped) = (
                score(&planted::pair(&a, 0)),
                score(&planted::pair_of(&a, &b, 0)),
            );
            table.insert(
                pattern.name().to_owned(),
                json!({"own_lens_1": same, "another_scenes_lens_1": swapped}),
            );
            if pattern == Pattern::Grid {
                check = held(swapped < same && swapped < GROSS_NCC, || {
                    format!("on Grid the control scores {swapped} against {same}")
                });
            }
        }
        self.tables.push(("gross-control", Value::Object(table)));
        self.checks.push(("gross-control", check));
    }
}

/// The planted conventions under the base's readings, as the space of
/// candidates holds them.
fn space(truth: &Truth) -> Geometry {
    let base = planted::base();
    Geometry {
        generation: base.generation,
        v6: base.v6,
        ..truth.geometry()
    }
}

/// How far apart two rotations are, in degrees.
fn apart_deg(a: DQuat, b: DQuat) -> f64 {
    let q = a * b.inverse();
    let (one, other) = (q.to_scaled_axis().length(), (-q).to_scaled_axis().length());
    one.min(other).to_degrees()
}

/// What a rule said of `id`, or that it didn't speak.
fn text_of(entry: &Entry, id: QuestionId) -> String {
    let fired = entry.fired.iter().find(|fired| fired.question == id);
    fired.map_or_else(
        || format!("{id:?} didn't speak"),
        |fired| fired.text.clone(),
    )
}

/// The 13 axes through a cube's faces, edges and corners.
const AXES: [[f64; 3]; 13] = [
    [1.0, 0.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, 1.0],
    [1.0, 1.0, 0.0],
    [1.0, -1.0, 0.0],
    [1.0, 0.0, 1.0],
    [1.0, 0.0, -1.0],
    [0.0, 1.0, 1.0],
    [0.0, 1.0, -1.0],
    [1.0, 1.0, 1.0],
    [1.0, 1.0, -1.0],
    [1.0, -1.0, 1.0],
    [1.0, -1.0, -1.0],
];

/// Stage G's gross rule, as the tests hold it (8.6): a best NCC of 0.6.
const GROSS_NCC: f64 = 0.6;

/// Which settle controls the KB truth's verdict must fail, as its run
/// showed.
const KB_FAILS: [bool; 2] = [false, false];

/// Which settle controls a truth whose expected verdict is a redirect
/// must fail: neither. A redirect is what its rule says where the
/// residuals settle nothing, so with no rule of them settling it stands,
/// and it reads conditions a rule that always settles doesn't touch.
/// Each such truth has a control of its own among the matrix's
/// (`Matrix::controls`): its row's check on a fit it must fail, of the
/// same clip under the calibration it was drawn under for
/// `scale-1.006`, and of geometry 1 with nothing changed for
/// `rotation-0.3` and `radial-only` ([`Matrix::plain`]).
const REDIRECT_FAILS: [bool; 2] = [false, false];

/// Whether the planted class of F019's truth fails condition 1 with no
/// allowance, as its run showed: the control is held where it does.
const F019_NEEDS_ITS_ALLOWANCE: bool = true;

/// How far apart stage G's best NCC may lie on F026's two truths. They
/// see two scenes, one the other's mirror image, so the two scores are
/// of different textures and no σ of the fit's bounds them: a hundredth,
/// as the sliver's table holds its readings' median NCCs, where the gross
/// rule's 0.6 lies a third below either.
const MIRROR_NCC: f64 = 0.01;

/// How late the rolling-shutter truth's lens 1 runs, in frames.
const LATE_FRAMES: f64 = 0.5;

/// How late a lens runs by a plain least squares of the seam's rigid
/// terms on the turn: each of a1, b1 and c0 fitted as a line in the
/// turn, and the three slopes' length, in frames. An error where the
/// rows' turns spread less than 0.02°, the turn under which a frame is
/// at rest: such rows have no slope to read.
fn plain_slope(rows: &[OffsetRow]) -> Result<f64, String> {
    let n = rows.len() as f64;
    let mean = |of: &dyn Fn(&OffsetRow) -> f64| rows.iter().map(of).sum::<f64>() / n;
    let turn = mean(&|row| row.turn_deg);
    let spread = rows
        .iter()
        .map(|row| (row.turn_deg - turn).powi(2))
        .sum::<f64>();
    let rms = (spread / n).sqrt();
    if rows.is_empty() || rms.is_nan() || rms < 0.02 {
        return Err(format!("the rows' turns spread {rms}°"));
    }
    let slope = |of: &dyn Fn(&OffsetRow) -> f64| {
        let at = mean(of);
        let with = rows
            .iter()
            .map(|row| (row.turn_deg - turn) * (of(row) - at));
        with.sum::<f64>() / spread
    };
    let slopes = [
        slope(&|row| row.a1),
        slope(&|row| row.b1),
        slope(&|row| row.c0),
    ];
    Ok(slopes.iter().map(|s| s * s).sum::<f64>().sqrt())
}

/// Every geometry and truth of the matrix comes to its expected
/// verdict; the report is printed and written.
///
/// - **`geometry-1` to `geometry-6`**: a seeded planted geometry of the
///   X5-like rig over the whole space (`Candidates::All`), from the
///   placeholder: R = ∞ over a ground 1.5 m below in two headings (the
///   second a half turn about +Y, not 8.5's quarter: `SeamLines` has
///   its checker on the scene's z = 0 circle, which a quarter turn takes
///   off the rig's seam, as `Truth::turned` says), each the other's
///   second scene, so that condition 4 is exercised, and R = 1.5 m with
///   the first heading as its second scene. The three share stage G's
///   plan. Control: a rule that never settles, on which each case's
///   verdict must fail. Geometry 1's wall is also fitted to one group
///   that isn't the camera's, where a reading that carries its bins
///   past the search ranked first ([`Matrix::past_the_search`]).
/// - **`rotation-0.3`**: block 1's lens turned 0.3° from every
///   prediction: `Extrinsics::Fitted`, within 0.05° of the truth's.
/// - **`scale-1.006`**: geometry 1's first heading under stored focals
///   1.006 times too short: `CanvasMap::Fitted`.
/// - **`radial-only`**: d5 to d12 = 0: Q5's "not measurable".
/// - **`binding-common`**: the blocks equal but for their rolls, so a
///   binding swap is a common rotation: Q2b's "indistinguishable".
///   Control: a rule that always settles, which settles it.
/// - **`kb-as-mei`**: an equisolid Kannala–Brandt lens with vignetting,
///   fitted as Mei: no class settles, or the residual floor redirects.
/// - **`rolling-shutter`**: lens 1 half a frame late, a 21 ms readout
///   and a pan at 10°/s and 20°/s between two rests: the planted
///   verdict on the frames at rest, and from the moving frames half a
///   frame within 0.1, by the test's own least squares and by
///   `fit::offset::regress` ([`Matrix::rolling`]).
/// - **`f019-wall-clutter`**, **`f021-camera-centre`**,
///   **`f026-mirrored`**: the review's F019, F021 and F026
///   ([`Matrix::wall_and_clutter`], [`Matrix::camera_centre`],
///   [`Matrix::mirrored`]), each with its controls.
/// - **`sliver`**: the 21 V6 readings, the two that leave block 0's
///   circle uncut beside the other 19 ([`Matrix::sliver`]).
/// - **`gross-control`**: lens 1 from another scene, on `Grid` and on
///   `SeamLines` ([`Matrix::gross_control`]).
///
/// Every truth but `f026-mirrored` and the last two runs over the whole
/// space, and each row's verdict is judged again on its reports
/// rejudged under a rule that never settles (the gross rule and the
/// usable take as the fit found them) and one that always does, with no
/// new fit: the geometries, among others, must fail the first by their
/// own rules, and `binding-common` the second. A truth whose expected
/// verdict is a redirect fails neither, and has a control of its own.
///
/// On a push, `push` runs [`PUSH`].
///
/// `cargo xtask hw-test` lists and runs every ignored test of the
/// workspace, whatever its reason (`xtask/src/hw_test.rs`'s
/// `list_tier2`), and this is the first that isn't a Tier 2 test: its
/// gate is the report's path, without which it skips as a Tier 2 test
/// does.
#[test]
#[ignore = "fit-matrix: run by cargo xtask fit-matrix"]
fn fit_matrix() {
    let Some(out) = std::env::var_os(OUT) else {
        tier2::skip(format!(
            "not running under `cargo xtask fit-matrix` ({OUT} unset)"
        ));
    };
    let only = std::env::var(ONLY).ok();
    let names: Vec<String> = match only.as_deref() {
        None => GEOMETRIES
            .iter()
            .map(|seed| format!("geometry-{seed}"))
            .chain(TRUTHS.iter().map(|name| (*name).to_owned()))
            .collect(),
        Some("push") => PUSH.iter().map(|name| (*name).to_owned()).collect(),
        Some(name) => vec![name.to_owned()],
    };
    let began = Instant::now();
    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("fit-matrix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut matrix = Matrix {
        dir: TempDir(dir),
        rows: Vec::new(),
        tables: Vec::new(),
        checks: Vec::new(),
        controls: Vec::new(),
        files: 0,
        plain: None,
    };
    gross::share(true);
    for name in &names {
        let seed = name
            .strip_prefix("geometry-")
            .and_then(|seed| seed.parse::<u64>().ok())
            .filter(|seed| GEOMETRIES.contains(seed));
        match (seed, name.as_str()) {
            (Some(seed), _) => matrix.geometry(seed),
            (None, "rotation-0.3") => matrix.rotation(),
            (None, "scale-1.006") => matrix.scale(),
            (None, "radial-only") => matrix.radial(),
            (None, "binding-common") => matrix.binding(),
            (None, "kb-as-mei") => matrix.kb(),
            (None, "rolling-shutter") => matrix.rolling(),
            (None, "f019-wall-clutter") => matrix.wall_and_clutter(),
            (None, "f021-camera-centre") => matrix.camera_centre(),
            (None, "f026-mirrored") => matrix.mirrored(),
            (None, "sliver") => matrix.sliver(),
            (None, "gross-control") => matrix.gross_control(),
            (None, other) => panic!("{ONLY} names no truth: {other}"),
        }
    }
    let plans = gross::shared();
    gross::share(false);

    let rows: Vec<Value> = matrix.rows.iter().map(Row::json).collect();
    let report = json!({
        "version": 1,
        "profile": if cfg!(debug_assertions) { "dev" } else { "release" },
        "only": only,
        "wall_s": began.elapsed().as_secs_f64(),
        "stage_g_plans": plans.map(|(built, reused)| json!({"built": built, "reused": reused})),
        "rows": rows,
        "tables": matrix
            .tables
            .iter()
            .map(|(name, table)| ((*name).to_owned(), table.clone()))
            .collect::<serde_json::Map<String, Value>>(),
        "checks": matrix
            .checks
            .iter()
            .map(|(name, check)| json!({"check": name, "got": check.clone().err()}))
            .collect::<Vec<Value>>(),
        "controls": matrix
            .controls
            .iter()
            .map(|(name, outcome)| json!({"must_fail": name, "got": outcome.clone().err()}))
            .collect::<Vec<Value>>(),
    });
    let text = serde_json::to_string_pretty(&report).unwrap();
    std::fs::write(&out, &text).unwrap();
    eprintln!("{text}");

    for row in &matrix.rows {
        assert_eq!(row.got, Ok(()), "{}: expected {}", row.truth, row.expected);
    }
    for (name, check) in &matrix.checks {
        assert_eq!(*check, Ok(()), "{name}");
    }
    // The whole matrix and a push hold a truth for each settle control.
    if matches!(only.as_deref(), None | Some("push")) {
        for (rule, name) in ["never", "always"].into_iter().enumerate() {
            let fails = matrix.rows.iter().any(|row| row.fails[rule]);
            assert!(fails, "no truth must fail a rule that {name} settles");
        }
    }
    for (name, outcome) in &matrix.controls {
        must_fail(name, outcome.clone());
    }
    for row in &matrix.rows {
        if row.fails[0] {
            let name = format!("{} with no rule settling", row.truth);
            must_fail(&name, row.never.clone());
        }
        if row.fails[1] {
            let name = format!("{} with every rule settling", row.truth);
            must_fail(&name, row.always.clone());
        }
    }
}
