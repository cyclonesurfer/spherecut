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
//! G's best), `sigma_px` (Q6's), `informed_bins` (the least a frame at
//! rest has), `never_settling` and `always_settling` (what the expected
//! verdict comes to on the report rejudged under each rule, with no new
//! fit: `"holds"`, or why it fails), and the times in seconds: `write_s`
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
use spherecut_render::seam::fit::gross::Lumas;
use spherecut_render::seam::fit::gross::{self, Plan};
use spherecut_render::seam::fit::{
    self, Answer, Candidates, Entry, FitError, FitOptions, FitReport, FitTest, Footage, Horizon,
    Kind, Knobs, Measured, Outcome, QuestionId, Rules, Turn, UprightRow,
};
use spherecut_render::seam::fit::{Depths, FitInput};
use spherecut_render::seam::predict::SceneDepth;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, CanvasMap, Extrinsics, Geometry, QuarterTurn, Rig, RigError, Status, TranslationConv,
};
use spherecut_synth::Pattern;
use spherecut_synth::lens::{
    BlockTruth, CalibTruth, IMAGE_CIRCLE_DEG, KbBase, Planted, StoredDist, TruthModel, TruthTurn,
    TruthTz, TruthV6, Turn as Pan, x5_like_v6,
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
const TRUTHS: [&str; 10] = [
    "rotation-0.3",
    "scale-1.006",
    "radial-only",
    "binding-common",
    "kb-as-mei",
    "rolling-shutter",
    "f019-wall-clutter",
    "f021-camera-centre",
    "sliver",
    "gross-control",
];

/// What a push runs (4.1 rule 6): one geometry in its three cases,
/// which a rule that never settles must fail; F019's truth; and the
/// cheapest truth a rule that always settles must fail. About 3 minutes
/// in the dev profile (115 s, 43 s and 22 s as measured).
const PUSH: [&str; 3] = ["geometry-1", "f019-wall-clutter", "binding-common"];

/// The noise seed of a truth's first file; each file after takes the
/// next.
const NOISE: u64 = 400;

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
            never: check(&|report| fit::rejudge(report, &settling(false))),
            always: check(&|report| fit::rejudge(report, &settling(true))),
            fails,
            fit,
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
        json!({
            "truth": self.truth,
            "expected": self.expected,
            "got": said(&self.got),
            "pass": self.got.is_ok(),
            "ncc": report.gross.as_ref().map(|gross| gross.best_ncc),
            "survivors": report.gross.as_ref().map(|gross| gross.survivors),
            "classes": report.classes.len(),
            "sigma_px": report.question(QuestionId::Q6).map(|q| q.sigma_px),
            "informed_bins": informed,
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
}

impl Matrix {
    /// `truth`'s clip, written and decoded.
    fn clip(&mut self, truth: &Truth) -> Clip {
        self.files += 1;
        Clip::write(
            truth,
            &self.dir.0,
            self.files,
            NOISE + u64::from(self.files),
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
        let wants = [&far_a, &far_b, &near].map(|truth| Want {
            geo: geo.clone(),
            truth,
            clip: &clips[0],
        });
        let (ra, rb, rw) = (a.report.clone(), b.report.clone(), wall.report.clone());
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
        self.rows.extend(rows);
    }

    /// A scale of 1.006 at R = ∞: geometry 1's first heading under
    /// stored focals 1.006 times too short, which no listed canvas map
    /// makes up. Q4 names a fitted map and the entry is `Fitted`.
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
        const WANT: &str = "Q4 redirects to a fitted canvas map of scale 1.006, and the entry \
                            is Fitted";
        let row = Row::of(
            "scale-1.006".to_owned(),
            WANT,
            [true, false],
            fit,
            |judged| {
                let report = judged(&report);
                let entry = fit::verdict(&report, Some(&report), &rules(false));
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
            },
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
        const WANT: &str = "no candidate predicts the rotation: Extrinsics::Fitted within \
                            0.05° of the truth's, the entry Fitted";
        let row = Row::of(
            "rotation-0.3".to_owned(),
            WANT,
            [true, false],
            fit,
            |judged| {
                held(off >= 0.2, || format!("a candidate predicts within {off}°"))?;
                let report = judged(&report);
                let entry = fit::verdict(&report, Some(&report), &rules(false));
                says(&entry, QuestionId::Q6, Outcome::Redirect)?;
                let Extrinsics::Fitted { relative, .. } = entry.geometry.extrinsics else {
                    return Err(format!(
                        "the extrinsics are {:?}",
                        entry.geometry.extrinsics
                    ));
                };
                let miss = apart_deg(relative.normalize(), moved);
                held(miss <= 0.05, || {
                    format!("the fitted rotation is {miss}° from the truth")
                })?;
                held(entry.geometry.status == Status::Fitted, || {
                    format!("the entry is {:?}", entry.geometry.status)
                })
            },
        );
        self.rows.push(row);
    }

    /// d5 to d12 = 0: geometry 1 over the ground on a camera whose
    /// stored V6 terms past d4 are all 0, so that the 21 readings are
    /// one lens. Q5 redirects to radial only, "not measurable".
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
        const WANT: &str = "Q5 redirects to radial only: d5 to d12 not measurable at the seam";
        let row = Row::of(
            "radial-only".to_owned(),
            WANT,
            [true, false],
            fit,
            |judged| {
                let report = judged(&report);
                let entry = fit::verdict(&report, Some(&report), &rules(false));
                says(&entry, QuestionId::Q5, Outcome::Redirect)?;
                let text = text_of(&entry, QuestionId::Q5);
                held(text.contains("not measurable"), || text.clone())?;
                held(entry.geometry.v6 == V6Reading::RADIAL_ONLY, || {
                    format!("the entry's reading is {:?}", entry.geometry.v6)
                })
            },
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
            [true, true],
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
    /// 10°/s between two rests: geometry 1 over the ground, at rest
    /// through frames 0 to 4.2 and from 5.2 on, a third of a degree
    /// apart. On the frames the fit finds at rest the verdict is the
    /// planted one. The moving frames' half, the half frame within 0.1
    /// frame by `fit::offset::regress`, isn't built here.
    fn rolling(&mut self) {
        let mut truth = Truth::of(planted::planted(GEOMETRIES[0])).open();
        truth.rig.late_frames = [0.0, 0.5];
        truth.rig.readout_s = 0.021;
        let fps = truth.rig.motion.fps;
        truth.rig.motion.turns = vec![Pan {
            start_s: 4.2 / fps,
            end_s: 5.2 / fps,
            axis: DVec3::Y,
            deg_per_s: 10.0,
        }];
        let (clip, fit) = self.whole(&truth, &planted::options(Kind::Open));
        let report = fit.report.clone();
        let at_rest: Vec<u32> = report
            .frames
            .iter()
            .filter(|row| row.at_rest)
            .map(|row| row.index)
            .collect();
        let turns: Vec<f64> = report.frames.iter().map(|row| row.turn_deg).collect();
        self.tables.push((
            "rolling-shutter",
            json!({"at_rest": at_rest, "turn_deg": turns}),
        ));
        let want = Want {
            geo: space(&truth),
            truth: &truth,
            clip: &clip,
        };
        const WANT: &str = "on the frames at rest, every rule settles on the planted geometry";
        let row = Row::of(
            "rolling-shutter".to_owned(),
            WANT,
            [true, false],
            fit,
            |judged| {
                held(!at_rest.contains(&4) && at_rest.len() >= 5, || {
                    format!("the frames at rest are {at_rest:?}")
                })?;
                want.far(&judged(&report), &judged(&report))
            },
        );
        self.rows.push(row);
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
    /// the verdict's row takes it, or says AsStored where its rule isn't
    /// decisive. Control: the same clip fitted with every rig's t
    /// negated, on which the row must not settle.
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
        let (report, other) = (fit.report.clone(), negated.report.clone());
        const WANT: &str = "Tz ranks the camera-centre reading first, and the row takes it or \
                            keeps AsStored as not decisive";
        let row = Row::of(
            "f021-camera-centre".to_owned(),
            WANT,
            [false, false],
            fit,
            |judged| {
                let report = judged(&report);
                let q = report.question(QuestionId::Tz).ok_or("Tz wasn't asked")?;
                let planted = Answer::Tz(TranslationConv::CameraCentre);
                held(q.best == Some(planted), || {
                    format!("Tz ranks {:?} first", q.best)
                })?;
                let entry = fit::verdict(&report, Some(&report), &rules(false));
                let tz = entry.geometry.tz;
                match says(&entry, QuestionId::Tz, Outcome::Settled) {
                    Ok(()) => held(tz == TranslationConv::CameraCentre, || {
                        format!("the row settles on {tz:?}")
                    }),
                    Err(_) => held(tz == TranslationConv::AsStored, || {
                        format!("the row is open on {tz:?}")
                    }),
                }
            },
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

    /// `x5_like_v6` leaves track 0's circle uncut under two of the 21
    /// V6 readings (`common::fit::UNCUT`): a sliver of black at the
    /// middle of its bottom edge. Geometry 1's conventions over the
    /// ground under each reading, fitted as itself (`Candidates::Given`,
    /// the base the planted geometry, no other reading tried): each
    /// reading's valid and informed bins, median NCC and median
    /// residual. The two uncut ones are no worse than the other 19, and
    /// the strips, which end 101° off a lens's axis, never reach past
    /// the circle's 106°, where the sliver lies.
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
            // How far off its axis track 0's lens sees the middle of
            // its bottom edge, where the model has an image there.
            let lens = &truth.rig.lenses[0];
            let side = f64::from(lens.side);
            let edge = lens
                .model
                .inverse(DVec2::new(side / 2.0, side - 0.5))
                .map(|d| d.angle_between(DVec3::Z).to_degrees());
            let uncut = planted::UNCUT.contains(&v6);
            seen.push((uncut, [valid as f64, informed as f64, ncc, px]));
            table.push(json!({
                "reading": format!("{v6:?}"),
                "uncut": uncut,
                "valid_bins": valid,
                "informed_bins": informed,
                "median_ncc": ncc,
                "median_residual_px": px,
                "bottom_edge_deg": edge,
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

/// Whether the planted class of F019's truth fails condition 1 with no
/// allowance, as its run showed: the control is held where it does.
const F019_NEEDS_ITS_ALLOWANCE: bool = true;

/// Every geometry and truth of the matrix comes to its expected
/// verdict; the report is printed and written.
///
/// - **`geometry-1` to `geometry-6`**: a seeded planted geometry of the
///   X5-like rig over the whole space (`Candidates::All`), from the
///   placeholder: R = ∞ over a ground 1.5 m below in two headings (the
///   scene turned 90° about +Y), each the other's second scene, so that
///   condition 4 is exercised, and R = 1.5 m with the first heading as
///   its second scene. The three share stage G's plan. Control: a rule
///   that never settles, on which each case's verdict must fail.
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
///   and a pan of 10°/s between two rests: the planted verdict on the
///   frames at rest. The moving frames' half, the half frame within 0.1
///   frame by `fit::offset::regress`, isn't built.
/// - **`f019-wall-clutter`**, **`f021-camera-centre`**: the review's
///   F019 and F021 ([`Matrix::wall_and_clutter`],
///   [`Matrix::camera_centre`]), each with its controls.
/// - **`sliver`**: the 21 V6 readings, the two that leave track 0's
///   circle uncut beside the other 19 ([`Matrix::sliver`]).
/// - **`gross-control`**: lens 1 from another scene, on `Grid` and on
///   `SeamLines` ([`Matrix::gross_control`]).
///
/// Every truth but the last two runs over the whole space, and each
/// row's verdict is judged again on its reports rejudged under a rule
/// that never settles and one that always does, with no new fit: the
/// geometries, among others, must fail the first, and `binding-common`
/// the second. The review's F026, a truth mirrored on both lenses with
/// a handedness check, isn't built.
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
