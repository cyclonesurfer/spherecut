//! The fit (M3 plan 8.4): which of a camera's geometries its own footage
//! bears out, through the seam instrument and the CPU reference alone.
//!
//! [`fit`] takes decoded frames of one clip and the candidates, and runs
//! three stages. **Stage G** ([`gross`]) scores every candidate on small
//! luma pictures and keeps those near the best. **Stage F** ([`fine`])
//! fits, on the frames at rest ([`rest`]), the relative rotation, a
//! common scale and the relative centre to the strips' shifts, stepping
//! on predicted fields ([`super::predict`]). **Stage J** ([`judge`])
//! holds the stored centres, sorts the candidates into equivalence
//! classes by the rotation each predicts, and asks 8.6's questions of
//! them under the decisiveness rule. What comes of it is a [`FitReport`],
//! which is data and JSON: [`verdict()`] reads one or two of them and
//! always returns a camera's table entry, and the checks from outside
//! the seam ([`outside`], [`offset`]) fill their parts of it.
//!
//! Nothing here applies what it finds: a refinement is a suggestion, and
//! an entry is a row for the table of cameras that a person reads first.

pub mod fine;
pub mod gross;
pub mod judge;
pub mod offset;
pub mod outside;
pub mod rest;
pub mod verdict;

use glam::DQuat;
use serde::{Deserialize, Serialize};
use spherecut_core::video::VideoPlanes;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, Calibration, CanvasMap, Extrinsics, Generation, Geometry, QuarterTurn, RigError,
    TranslationConv, Tune,
};

use super::StripSpec;
use super::predict::SceneDepth;
use super::shifts::{Method, TERMS};
use crate::RenderError;

pub use gross::candidates;
pub use judge::{allowance, rejudge};
pub use outside::{Circle, Cover, Horizon, Registration, UprightRow, UprightTurn};
pub use rest::{Turn, turn};
pub use verdict::{Entry, Fired, Outcome, Rules, verdict};

/// The version a [`FitReport`] is written with, and the [`Entry`] the
/// rules make of it, and the only one this build reads: a report is a
/// note's evidence, and one of another shape is refused rather than
/// read by this shape's rules.
pub const VERSION: u32 = 1;

/// 8.6's scale for a residual: pixels a degree at 3840² a lens, across
/// the seam and along it. Every residual a report gives in px is its
/// degrees times these.
pub const PX_PER_DEG: [f64; 2] = [19.0, 30.0];

/// How many 15° sectors of φ a per-sector depth and a per-sector
/// residual have, from φ = 0.
pub const SECTORS: usize = 24;

/// What a clip shows, which says what its fit may free and which of
/// 8.6's rules it can speak to (8.9's `--kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A tripod in the open with nothing near (take 14): the ground is
    /// modelled as a plane under the tripod, the far field lies at
    /// q = 0, and the scale is free.
    Open,
    /// A tripod beside a wall (clip 8): q is free in each 15° sector and
    /// the scale is held.
    Wall,
    /// A camera that turns, on a tripod or in the hand (clips 9 and 10):
    /// as [`Kind::Wall`], on the frames at rest.
    Turn,
    /// One lens covered and then uncovered (take 15). No fit runs: the
    /// report's `cover` is filled from [`outside::cover`], and the
    /// verdict's Q2a reads it.
    Cover,
}

/// A clip's stated depths, in metres: what Pat's note says stood in view
/// (`docs/SAMPLES.md`). Condition 1's parallax allowance reads them on
/// [`Kind::Wall`] and [`Kind::Turn`] ([`allowance`]; the review's F019),
/// and the report keeps them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Depths {
    /// How far off the wall is.
    pub wall_m: f64,
    /// The nearest and the farthest of what else stands in view; `None`
    /// where the note names nothing else.
    #[serde(deserialize_with = "Option::deserialize")]
    pub clutter_m: Option<[f64; 2]>,
}

/// Where the rotation from the rig's axes to level comes from, which the
/// ground model and the nadir's bins read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Level {
    /// From the stitched horizon ([`outside::horizon`]): footage.
    Horizon,
    /// As given: a synthetic rig, level by construction.
    Given(DQuat),
}

/// Where the quarter turn that puts the picture upright comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upright {
    /// 8.6's up-and-down rule ([`outside::upright`]).
    Rule,
    /// As given.
    Given(QuarterTurn),
}

/// Switches for the fit's own tests, each of which takes one part away
/// so that the control of the test that holds the part fails. All off by
/// default; nothing but a test sets one.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FitTest {
    /// Stage F's loss is the plain square, with no Huber loss.
    pub no_huber: bool,
    /// A bin's weight is its information alone, with no mismatch in it.
    pub flat_weights: bool,
    /// Stage F unwraps the strips again at every step instead of
    /// stepping on predicted fields.
    pub unwrap_every_step: bool,
    /// `Some(true)` settles every question and `Some(false)` none: 8.5's
    /// controls on a rule that always settles, or never does.
    pub settle: Option<bool>,
    /// Stands in for condition 1's parallax allowance, in degrees, in
    /// [`fit`] and in [`rejudge`]: the allowance's controls.
    pub allowance_deg: Option<f64>,
}

/// How a fit runs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FitOptions {
    pub kind: Kind,
    /// How stage F's strips are unwrapped and binned.
    pub spec: StripSpec,
    /// How a bin's shift is measured.
    pub method: Method,
    /// The tripod's height in metres, from Pat's note: the ground
    /// model's h on [`Kind::Open`], where the fitted height is checked
    /// against it.
    pub tripod_height_m: Option<f64>,
    /// The clip's stated depths; `None` where its note states none.
    pub depths: Option<Depths>,
    /// Whether [`Kind::Open`] models the ground under the tripod. Off,
    /// the ground's parallax is left in the terms (8.5's control).
    pub ground: bool,
    pub level: Level,
    pub upright: Upright,
    /// A bin whose NCC is under this is left out of stage F, whatever
    /// its information (D65: a valid bin may have matched nothing).
    /// `None` leaves such bins to the Huber loss alone.
    pub ncc_gate: Option<f64>,
    /// The least mismatch, 2 (1 − NCC), a bin's weight divides its
    /// information by, so that a bin that matches exactly doesn't
    /// outweigh the rest without bound.
    pub mismatch_floor: f64,
    /// A bin whose patch's mean, in linear light, is under this in
    /// either lens is left out: footage's dark samples are noise.
    /// `None` leaves none out.
    pub dark_floor: Option<f64>,
    /// How many disjoint sets the frames at rest are dealt into, for
    /// the spread and for condition 3.
    pub sets: usize,
    /// How many frames at rest stage G scores, spread over the sets.
    pub gross_frames: usize,
    #[doc(hidden)]
    pub test: FitTest,
}

impl FitOptions {
    /// The options for a clip of `kind` at Tier 2's strips, 8.2's
    /// method, 5 sets and 2 frames for stage G, with the ground modelled
    /// on [`Kind::Open`], the level from the horizon and the quarter
    /// turn from the rule.
    ///
    /// The gate and the two floors start at an NCC of 0.5 (8.2's line
    /// under which a stitch has failed grossly), a mismatch of 0.01 and
    /// no dark floor. They are M3.6's to set where the estimator first
    /// meets coded noise and footage (the plan's amendment 5), and a
    /// caller that depends on one names it.
    pub fn new(kind: Kind) -> FitOptions {
        FitOptions {
            kind,
            spec: StripSpec::TIER2,
            method: Method::PLAN,
            tripod_height_m: None,
            depths: None,
            ground: kind == Kind::Open,
            level: Level::Horizon,
            upright: Upright::Rule,
            ncc_gate: Some(0.5),
            mismatch_floor: 0.01,
            dark_floor: None,
            sets: 5,
            gross_frames: 2,
            test: FitTest::default(),
        }
    }
}

/// One frame of a clip, decoded: both tracks' planes, and the planes of
/// the frame after it on one track, by which the fit tells whether the
/// camera was at rest ([`turn`]).
#[derive(Debug)]
pub struct FramePair {
    /// The frame's index in the clip.
    pub index: u32,
    /// The two tracks' planes, by track: what `LensPair::new` takes.
    pub lenses: [Box<dyn VideoPlanes>; 2],
    /// Frame `index + 1` of the track that calibration block 0 reads
    /// under [`FitInput::base`]; `None` at the clip's end, and where the
    /// caller doesn't ask whether the frame is at rest.
    pub next: Option<Box<dyn VideoPlanes>>,
}

/// The geometries a fit tries.
#[derive(Debug, Clone, PartialEq)]
pub enum Candidates {
    /// Stage G's whole space ([`candidates`]).
    All,
    /// These alone.
    Given(Vec<Geometry>),
}

/// What a fit reads: a file's calibration and its camera's table entry,
/// and frames of one clip.
#[derive(Debug)]
pub struct FitInput {
    pub calibration: Calibration,
    /// The table's geometry for the file, as camera's `stitching` gives
    /// it: the candidates vary its open conventions, and the report
    /// keeps it.
    pub base: Geometry,
    pub tune: Tune,
    /// The track of the lens that looks along −Z, as `Rig::build` takes
    /// it.
    pub front_track: u8,
    /// Each track's picture's side in pixels.
    pub sides: [u32; 2],
    pub candidates: Candidates,
    /// The frames, in the clip's order. The fit makes one `LensPair` at
    /// a time from them (D65: a pair of 3840² holds 470 MB).
    pub frames: Vec<FramePair>,
}

/// Why a fit didn't run.
#[derive(Debug, thiserror::Error)]
pub enum FitError {
    /// The reference refused the frames' planes.
    #[error(transparent)]
    Render(#[from] RenderError),
    /// The base geometry builds no rig on the calibration.
    #[error("the camera's geometry builds no rig: {0}")]
    Rig(#[from] RigError),
    /// No frames were given.
    #[error("no frames to fit on")]
    NoFrames,
    /// Too few of the frames show the camera at rest.
    #[error(
        "{found} of the frames show the camera at rest, and the fit needs {needed}: name \
         frames from a stretch where it stands still"
    )]
    TooFewAtRest { found: usize, needed: usize },
}

/// Fit `input`'s candidates to its frames (8.4) and ask 8.6's questions
/// of what the clip can speak to. [`Kind::Cover`] runs no fit and gives
/// [`FitReport::new`]'s report.
///
/// A report says what the clip shows; it changes nothing, and
/// [`verdict()`] makes a table entry of it.
#[expect(unused_variables, reason = "M3.6 unit (a) writes the body")]
pub fn fit(input: &FitInput, opts: &FitOptions) -> Result<FitReport, FitError> {
    todo!()
}

/// One of 8.6's questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionId {
    /// Whether the take can be used at all.
    Usable,
    /// Whether any candidate stitches: the best stage-G NCC.
    Gross,
    /// The screen's side, from take 15.
    Q2a,
    /// The binding.
    Q2b,
    /// The canvas map's scale.
    Q4,
    /// The V6 reading.
    Q5,
    /// The Euler class, the turn axis and the roll offset.
    Q6,
    /// V3 or V6.
    V3V6,
    /// The translation's reading (8.6's "tz sign" row, restated for
    /// `TranslationConv`'s two readings; the review's F021).
    Tz,
    /// The residual floor.
    Floor,
    /// Up and down.
    Upright,
}

impl QuestionId {
    /// Every question, in 8.6's order.
    pub const ALL: [QuestionId; 11] = [
        QuestionId::Usable,
        QuestionId::Gross,
        QuestionId::Q2a,
        QuestionId::Q2b,
        QuestionId::Q4,
        QuestionId::Q5,
        QuestionId::Q6,
        QuestionId::V3V6,
        QuestionId::Tz,
        QuestionId::Floor,
        QuestionId::Upright,
    ];
}

/// What a question's candidates are: one value of the convention it
/// asks about.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Answer {
    /// An equivalence class, by its place in [`FitReport::classes`] (Q6).
    Class(usize),
    /// Q2b.
    Binding(Binding),
    /// Q4.
    Canvas(CanvasMap),
    /// V3 or V6.
    Generation(Generation),
    /// Q5.
    Reading(V6Reading),
    /// The translation's reading.
    Tz(TranslationConv),
    /// Up and down.
    Upright(QuarterTurn),
    /// Q2a: the track of the lens on the screen's side.
    Track(u8),
}

/// One of 8.6's questions as one clip answers it: the two best answers
/// with the numbers the decisiveness rule reads, and what the rule made
/// of them on this scene. Conditions 1 to 3 are a clip's own; condition
/// 4, a second scene, is [`verdict()`]'s.
///
/// The rules that read no residual (the usable take, the gross rule, the
/// screen's side, the scale's two bounds and the residual floor) take
/// their numbers from the report's other parts; such a question has no
/// answers, NaN residuals, and `settled` for whether its rule held.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: QuestionId,
    /// The answer with the least residual; `None` where the clip gives
    /// the question no candidates.
    #[serde(deserialize_with = "Option::deserialize")]
    pub best: Option<Answer>,
    /// The next best; `None` where there is no other.
    #[serde(deserialize_with = "Option::deserialize")]
    pub runner_up: Option<Answer>,
    /// The best answer's residual, in px at 3840² ([`PX_PER_DEG`]).
    #[serde(with = "nan")]
    pub best_px: f64,
    /// The runner-up's.
    #[serde(with = "nan")]
    pub runner_up_px: f64,
    /// The noise floor σ the rule used, in px at 3840²: the larger of the
    /// spread over the sets and stage F's standard error, and never
    /// under 0.05 px.
    #[serde(with = "nan")]
    pub sigma_px: f64,
    /// On how many of the sets the best answer wins.
    pub wins: usize,
    /// Of how many sets.
    pub sets: usize,
    /// Whether conditions 1, 2 and 3 of the decisiveness rule hold.
    pub conditions: [bool; 3],
    /// The parallax allowance condition 1 took, in degrees across the
    /// seam ([`allowance`], or the test's own).
    #[serde(with = "nan")]
    pub allowance_deg: f64,
    /// Whether the question is settled on this scene: conditions 1 to 3
    /// for a question the decisiveness rule judges, its own rule for the
    /// others.
    pub settled: bool,
}

/// One frame of the clip, as the fit found it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameRow {
    /// The frame's index in the clip.
    pub index: u32,
    /// How far lens 0 turned by the next frame, in degrees ([`turn`]);
    /// NaN where the frame came without its next.
    #[serde(with = "nan")]
    pub turn_deg: f64,
    /// The turn's standard error.
    #[serde(with = "nan")]
    pub turn_se_deg: f64,
    /// Whether the camera was at rest: a turn under 0.02°.
    pub at_rest: bool,
    /// Which of the disjoint sets the frame went to; `None` for a frame
    /// the fit left out.
    #[serde(deserialize_with = "Option::deserialize")]
    pub set: Option<usize>,
    /// The frame's signature under the base geometry: how many bins
    /// measured a shift,
    pub valid_bins: usize,
    /// how many of them had information,
    pub informed_bins: usize,
    /// their median NCC (NaN with no valid bin),
    #[serde(with = "nan")]
    pub median_ncc: f64,
    /// and each term's standard error, in degrees (NaN where the bins
    /// leave a term undetermined).
    #[serde(with = "nan")]
    pub term_se_deg: [f64; TERMS],
}

/// Stage G's part of a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gross {
    /// How many candidates the space holds before the filter.
    pub space: usize,
    /// How many the filter dropped: those that put block 0's lens more
    /// than 5° from −Z.
    pub dropped: usize,
    /// How many were scored.
    pub scored: usize,
    /// The frames they were scored on, by index.
    pub frames: Vec<u32>,
    /// The best band NCC.
    #[serde(with = "nan")]
    pub best_ncc: f64,
    /// How many scored within 0.8 of the best.
    pub survivors: usize,
    /// The survivors, best first, then the best of the rest.
    pub ranking: Vec<Ranked>,
}

/// One candidate of stage G's ranking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ranked {
    pub geometry: Geometry,
    /// Its band NCC.
    #[serde(with = "nan")]
    pub ncc: f64,
    /// The relative rotation it predicts from the stored angles: the
    /// rotation that takes lens 0's frame to lens 1's, as its axis times
    /// its angle in degrees.
    #[serde(with = "nan")]
    pub relative_deg: [f64; 3],
}

/// An equivalence class: the candidates whose predicted relative
/// rotations stage F can't tell apart. Twins are one class.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Class {
    /// Its members, the simplest first.
    pub members: Vec<Geometry>,
    /// The relative rotation its first member predicts, as
    /// [`Ranked::relative_deg`].
    #[serde(with = "nan")]
    pub relative_deg: [f64; 3],
    /// Its residual, in px at 3840².
    #[serde(with = "nan")]
    pub residual_px: f64,
    /// Its residual on each set.
    #[serde(with = "nan")]
    pub set_residuals_px: Vec<f64>,
    /// On how many of the sets it has the least residual of the classes.
    pub wins: usize,
}

/// One of stage F's free parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamId {
    /// The relative rotation's delta from the best class's prediction,
    /// about the rig's +X, +Y and +Z, in degrees: the two tilts and the
    /// roll about the lens axis.
    RotationX,
    RotationY,
    RotationZ,
    /// The common focal scale, a ratio: 1 is the canvas map's own.
    Scale,
    /// The relative centre, lens 1's less lens 0's, in canvas pixels.
    CentreX,
    CentreY,
    /// The tripod's height in metres, where it is freed as a check.
    Height,
}

/// A parameter as stage F fitted it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub id: ParamId,
    #[serde(with = "nan")]
    pub value: f64,
    /// Its standard error from the information matrix, after the
    /// division by the weighted residuals' mean square.
    #[serde(with = "nan")]
    pub se: f64,
    /// Its standard deviation over the sets.
    #[serde(with = "nan")]
    pub spread: f64,
    /// σ: the larger of the two, and never under the floor.
    #[serde(with = "nan")]
    pub sigma: f64,
}

/// The depth the sectors take under one canvas map, with the stored
/// translation read as stored: what ranks A against C on a clip whose
/// depths are stated (the review's F017).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CanvasDepth {
    pub canvas: CanvasMap,
    pub depth: SceneDepth,
}

/// Stage F's part of a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fine {
    /// The free parameters.
    pub params: Vec<Param>,
    /// Their covariance, row by row in `params`' order: the inverse of
    /// JᵀWJ after the profiling, times the weighted residuals' mean
    /// square.
    #[serde(with = "nan")]
    pub covariance: Vec<f64>,
    /// The depth the fit took or found: the ground with its height on
    /// [`Kind::Open`], each sector's q on [`Kind::Wall`] and
    /// [`Kind::Turn`].
    pub depth: SceneDepth,
    /// Where q is free in each sector, the sectors' q under each canvas
    /// map that the calibration tells apart; empty otherwise.
    pub depths_by_canvas: Vec<CanvasDepth>,
    /// What the fit leaves across the seam in each 15° sector, in
    /// degrees ([`SECTORS`] of them; NaN for a sector with no bin).
    #[serde(with = "nan")]
    pub sector_across_deg: Vec<f64>,
    /// The median of the bins' residuals, in px at 3840².
    #[serde(with = "nan")]
    pub median_residual_px: f64,
    /// The directions of the relative rotation the clip doesn't
    /// determine, as unit vectors in the rig's axes: those whose σ
    /// exceeds the spacing of the competing predictions, and both tilts
    /// by rule wherever q is free in each sector.
    pub undetermined: Vec<[f64; 3]>,
}

/// A calibration generation with its reading: what stage J compares
/// with the stored intrinsics and centres held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reading {
    V3,
    V6(V6Reading),
}

/// One reading's residuals in stage J.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadingRow {
    pub reading: Reading,
    /// The median residual, in px at 3840².
    #[serde(with = "nan")]
    pub residual_px: f64,
    /// The along-seam part alone, which Q5 reads on a clip whose tilts
    /// are undetermined.
    #[serde(with = "nan")]
    pub along_px: f64,
    /// The residual on each set.
    #[serde(with = "nan")]
    pub set_residuals_px: Vec<f64>,
}

/// Stage J's part of a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Judge {
    /// V3, where the calibration holds it, and each V6 reading.
    pub readings: Vec<ReadingRow>,
    /// The class whose members predict stage F's rotation, by its place
    /// in [`FitReport::classes`]; `None` where no candidate does.
    #[serde(deserialize_with = "Option::deserialize")]
    pub class: Option<usize>,
    /// The extrinsics that follow: the class's simplest member's, or
    /// `Extrinsics::Fitted` with the measured rotation where no
    /// candidate predicts it.
    pub extrinsics: Extrinsics,
    /// How near a prediction had to lie, in degrees: max(0.05°, 3σ).
    #[serde(with = "nan")]
    pub tolerance_deg: f64,
}

/// What the calibration would need, with the convention fixed (8.4's
/// refinement): stage F's deltas. A suggestion, never applied here.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refinement {
    /// The relative rotation's delta, about the rig's +X, +Y and +Z, in
    /// degrees.
    #[serde(with = "nan")]
    pub rotation_deg: [f64; 3],
    /// The common focal scale.
    #[serde(with = "nan")]
    pub scale: f64,
    /// The relative centre's delta, in canvas pixels.
    #[serde(with = "nan")]
    pub centre_px: [f64; 2],
}

/// The gain between the lenses in the band (4.3's P-GAIN): for R, G and
/// B, the natural log of lens 1's value over lens 0's.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gain {
    /// The median over the frames at rest.
    #[serde(with = "nan")]
    pub log_ratio: [f64; 3],
    /// How much it moves: its standard deviation over the sets.
    #[serde(with = "nan")]
    pub spread: [f64; 3],
}

/// What a fit cost.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    /// The whole run, in seconds.
    pub wall_s: f64,
    /// How many times a pair's strips were unwrapped, and the seconds
    /// that took.
    pub unwraps: u64,
    pub unwrap_s: f64,
    /// How many fields were predicted, and the seconds that took.
    pub predicts: u64,
    pub predict_s: f64,
}

/// What one clip's fit found: what `rig-fit` prints and a slice's note
/// quotes, and what [`verdict()`] reads.
///
/// In JSON every key is written and required, an absent part as null,
/// and a number that isn't finite is null too ([`nan`]). A report of
/// another [`VERSION`] is refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FitReport {
    /// [`VERSION`].
    #[serde(deserialize_with = "version")]
    pub version: u32,
    pub kind: Kind,
    /// [`FitInput::base`] as given, which [`verdict()`] keeps where the
    /// gross rule fails.
    pub base: Geometry,
    /// The tripod's height as given, in metres.
    #[serde(deserialize_with = "Option::deserialize")]
    pub tripod_height_m: Option<f64>,
    /// The clip's stated depths as given: `None` where it states none,
    /// so that an allowance of 0 can be told from one not asked for.
    #[serde(deserialize_with = "Option::deserialize")]
    pub depths: Option<Depths>,
    /// Every frame given, in the clip's order.
    pub frames: Vec<FrameRow>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub gross: Option<Gross>,
    /// The equivalence classes of stage G's survivors, the least
    /// residual first.
    pub classes: Vec<Class>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub fine: Option<Fine>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub judge: Option<Judge>,
    /// The questions the clip speaks to, in [`QuestionId::ALL`]'s order.
    pub questions: Vec<Question>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub refinement: Option<Refinement>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub gain: Option<Gain>,
    /// The up-and-down rule's numbers; `None` where it didn't run.
    #[serde(deserialize_with = "Option::deserialize")]
    pub upright: Option<UprightRow>,
    /// Take 15's lumas, which `rig-fit` fills on [`Kind::Cover`].
    #[serde(deserialize_with = "Option::deserialize")]
    pub cover: Option<Cover>,
    pub cost: Cost,
}

impl FitReport {
    /// A report of no fit: `base` as given, no frames, no stage and no
    /// question. It is what [`Kind::Cover`] starts from, and what a
    /// stage fills.
    pub fn new(kind: Kind, base: Geometry) -> FitReport {
        FitReport {
            version: VERSION,
            kind,
            base,
            tripod_height_m: None,
            depths: None,
            frames: Vec::new(),
            gross: None,
            classes: Vec::new(),
            fine: None,
            judge: None,
            questions: Vec::new(),
            refinement: None,
            gain: None,
            upright: None,
            cover: None,
            cost: Cost {
                wall_s: 0.0,
                unwraps: 0,
                unwrap_s: 0.0,
                predicts: 0,
                predict_s: 0.0,
            },
        }
    }

    /// The report's answer to one question, if the clip speaks to it.
    pub fn question(&self, id: QuestionId) -> Option<&Question> {
        self.questions.iter().find(|q| q.id == id)
    }
}

/// Reads a report's version, and refuses any but [`VERSION`].
fn version<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    version_of(d, "report")
}

/// Reads the version of `what`, a report or an entry, and refuses any
/// but [`VERSION`], saying both.
fn version_of<'de, D: serde::Deserializer<'de>>(d: D, what: &str) -> Result<u32, D::Error> {
    let found = u32::deserialize(d)?;
    if found == VERSION {
        Ok(found)
    } else {
        Err(serde::de::Error::custom(format!(
            "a fit {what} of version {found}, and this build reads version {VERSION}: run \
             rig-fit again"
        )))
    }
}

/// Numbers that may not be finite, in JSON: `#[serde(with = "nan")]` on
/// an `f64`, a `[f64; N]` or a `Vec<f64>`.
///
/// serde_json writes a number that isn't finite as null and refuses a
/// null where it reads an `f64`, so a plain field that holds a NaN (a
/// term the bins leave undetermined, a median over no bins) writes a
/// file that doesn't read back. Through this, such a number is written
/// as null and a null is read as NaN. An infinity is written as null as
/// well, so it comes back as NaN: nothing a report holds is infinite.
/// Finite numbers are written and read as they are.
pub mod nan {
    use serde::de::Error as _;
    use serde::{Deserialize, Deserializer, Serializer};

    /// What the helper reads and writes.
    pub trait Floats: Sized {
        fn write<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error>;
        fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Self, D::Error>;
    }

    /// A finite number as itself, any other as none.
    fn finite(x: f64) -> Option<f64> {
        x.is_finite().then_some(x)
    }

    impl Floats for f64 {
        fn write<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            match finite(*self) {
                Some(x) => s.serialize_f64(x),
                None => s.serialize_none(),
            }
        }

        fn read<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
            Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
        }
    }

    impl Floats for Vec<f64> {
        fn write<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            s.collect_seq(self.iter().map(|x| finite(*x)))
        }

        fn read<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<f64>, D::Error> {
            let read = Vec::<Option<f64>>::deserialize(d)?;
            Ok(read.into_iter().map(|x| x.unwrap_or(f64::NAN)).collect())
        }
    }

    impl<const N: usize> Floats for [f64; N] {
        fn write<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            s.collect_seq(self.iter().map(|x| finite(*x)))
        }

        fn read<'de, D: Deserializer<'de>>(d: D) -> Result<[f64; N], D::Error> {
            let read = Vec::<f64>::read(d)?;
            let found = read.len();
            <[f64; N]>::try_from(read).map_err(|_| {
                D::Error::invalid_length(found, &format!("an array of {N} numbers").as_str())
            })
        }
    }

    pub fn serialize<T: Floats, S: Serializer>(value: &T, s: S) -> Result<S::Ok, S::Error> {
        value.write(s)
    }

    pub fn deserialize<'de, T: Floats, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
        T::read(d)
    }
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};
    use serde_json::json;
    use spherecut_sphere::rig::{
        Binding, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn, Status,
        TranslationConv, TurnAxis,
    };
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// Numbers through the helper, of each shape it takes.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Helped {
        #[serde(with = "nan")]
        one: f64,
        #[serde(with = "nan")]
        three: [f64; 3],
        #[serde(with = "nan")]
        many: Vec<f64>,
    }

    /// The same numbers as serde_json takes them by itself.
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Plain {
        one: f64,
        three: [f64; 3],
        many: Vec<f64>,
    }

    /// Whether two numbers are the same bits, or both NaN.
    fn same(a: f64, b: f64) -> bool {
        a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
    }

    fn all_same(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(*a, *b))
    }

    /// The geometry the tests' reports hold: the table's placeholder.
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
            evidence: "placeholder until the fit".into(),
        }
    }

    /// The helper writes a number that isn't finite as null and reads a
    /// null as NaN, in an `f64`, a `[f64; N]` and a `Vec<f64>`; a finite
    /// number comes back bit for bit, and an infinity comes back as NaN,
    /// as the helper's doc says. An array of another length is refused.
    ///
    /// Controls: the same numbers in plain fields write the same text
    /// and don't read back; and a NaN read back taken for the infinity
    /// that was written.
    #[test]
    fn non_finite_numbers_are_null_and_read_back_as_nan() {
        // Numbers whose shortest decimal form is long, and the extremes.
        let finite = [
            0.1 + 0.2,
            -1.0 / 3.0,
            f64::MIN_POSITIVE,
            f64::MAX,
            -0.0,
            5e-324,
        ];
        let helped = Helped {
            one: f64::NAN,
            three: [finite[0], f64::INFINITY, finite[1]],
            many: vec![
                f64::NEG_INFINITY,
                finite[2],
                f64::NAN,
                finite[3],
                finite[4],
                finite[5],
            ],
        };
        let text = serde_json::to_string(&helped).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["one"], json!(null), "{text}");
        assert_eq!(value["three"][1], json!(null), "{text}");
        assert_eq!(value["many"][0], json!(null), "{text}");
        assert_eq!(value["many"][2], json!(null), "{text}");
        assert!(
            value["three"][0].is_f64() && value["many"][3].is_f64(),
            "{text}"
        );

        let back: Helped = serde_json::from_str(&text).unwrap();
        assert!(back.one.is_nan());
        assert!(
            all_same(&back.three, &[finite[0], f64::NAN, finite[1]]),
            "{back:?}"
        );
        assert!(
            all_same(
                &back.many,
                &[
                    f64::NAN,
                    finite[2],
                    f64::NAN,
                    finite[3],
                    finite[4],
                    finite[5]
                ]
            ),
            "{back:?}"
        );
        // Written again it is the same text: the form is stable.
        assert_eq!(serde_json::to_string(&back).unwrap(), text);
        // All finite, nothing is null and every bit comes back.
        let whole = Helped {
            one: finite[0],
            three: [finite[1], finite[2], finite[3]],
            many: finite.to_vec(),
        };
        let text_whole = serde_json::to_string(&whole).unwrap();
        assert!(!text_whole.contains("null"), "{text_whole}");
        let back_whole: Helped = serde_json::from_str(&text_whole).unwrap();
        assert!(same(back_whole.one, whole.one));
        assert!(all_same(&back_whole.three, &whole.three));
        assert!(all_same(&back_whole.many, &whole.many));
        // The helper's text is serde_json's own for the same numbers.
        let plain = Plain {
            one: helped.one,
            three: helped.three,
            many: helped.many.clone(),
        };
        assert_eq!(serde_json::to_string(&plain).unwrap(), text);

        // An array of another length is refused, saying which.
        for wrong in [json!([1.0, null]), json!([1.0, null, 3.0, 4.0])] {
            let mut v = value.clone();
            v["three"] = wrong;
            let e = serde_json::from_value::<Helped>(v).unwrap_err();
            assert!(e.to_string().contains("an array of 3 numbers"), "{e}");
        }
        // And what is no number stays refused.
        let mut v = value.clone();
        v["one"] = json!("NaN");
        assert!(serde_json::from_value::<Helped>(v).is_err());

        // Control: plain fields don't read their own text back.
        let e = must_fail(
            "plain fields read back a number that isn't finite",
            serde_json::from_str::<Plain>(&text),
        );
        assert!(e.to_string().contains("null"), "{e}");
        // Control: the infinity doesn't come back as itself.
        must_fail(
            "an infinity read back as written",
            same(back.three[1], f64::INFINITY),
        );
    }

    /// A report of no fit writes every key, its absent parts as null,
    /// and reads back as itself; a report whose numbers aren't finite
    /// reads back with each of them NaN. A missing key, a stray key and
    /// another version are each refused.
    ///
    /// Controls: the report with its version changed, or a key taken
    /// out, read as the report.
    #[test]
    fn a_report_round_trips_with_every_key_required() {
        let mut report = FitReport::new(Kind::Wall, base());
        let text = serde_json::to_string_pretty(&report).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let keys: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        // serde_json's map keeps no order here: the set is what counts.
        let mut sorted = keys.clone();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            [
                "base",
                "classes",
                "cost",
                "cover",
                "depths",
                "fine",
                "frames",
                "gain",
                "gross",
                "judge",
                "kind",
                "questions",
                "refinement",
                "tripod_height_m",
                "upright",
                "version"
            ]
        );
        assert_eq!(value["version"], json!(1));
        assert_eq!(value["kind"], json!("wall"));
        assert_eq!(value["gross"], json!(null));
        assert_eq!(value["base"]["tz"], json!("as_stored"));
        assert_eq!(serde_json::from_str::<FitReport>(&text).unwrap(), report);

        // Each key is required, and a stray one refused.
        for key in &keys {
            let mut v = value.clone();
            v.as_object_mut().unwrap().remove(*key);
            let e = must_fail(
                &format!("the report without {key} read as the report"),
                serde_json::from_value::<FitReport>(v),
            );
            assert!(
                e.to_string().contains(&format!("missing field `{key}`")),
                "{e}"
            );
        }
        let mut v = value.clone();
        v["extra"] = json!(1);
        let e = serde_json::from_value::<FitReport>(v).unwrap_err();
        assert!(e.to_string().contains("unknown field `extra`"), "{e}");
        // Another version is refused, saying both.
        let mut v = value.clone();
        v["version"] = json!(2);
        let e = must_fail(
            "a report of version 2 read as this build's",
            serde_json::from_value::<FitReport>(v),
        );
        assert!(
            e.to_string().contains("report of version 2")
                && e.to_string().contains("reads version 1"),
            "{e}"
        );

        // With parts whose numbers aren't finite.
        report.tripod_height_m = Some(1.25);
        report.depths = Some(Depths {
            wall_m: 1.5,
            clutter_m: Some([3.0, 5.0]),
        });
        report.frames.push(FrameRow {
            index: 30,
            turn_deg: f64::NAN,
            turn_se_deg: f64::NAN,
            at_rest: false,
            set: None,
            valid_bins: 0,
            informed_bins: 0,
            median_ncc: f64::NAN,
            term_se_deg: [f64::NAN; TERMS],
        });
        report.fine = Some(Fine {
            params: vec![Param {
                id: ParamId::RotationZ,
                value: 0.25,
                se: f64::NAN,
                spread: 0.01,
                sigma: f64::NAN,
            }],
            covariance: vec![f64::NAN],
            depth: SceneDepth::Sectors(vec![0.67, f64::NAN]),
            depths_by_canvas: vec![CanvasDepth {
                canvas: CanvasMap::A,
                depth: SceneDepth::Ground {
                    h_m: f64::NAN,
                    down: glam::DVec3::NEG_Y,
                },
            }],
            sector_across_deg: vec![f64::NAN; SECTORS],
            median_residual_px: f64::NAN,
            undetermined: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        });
        report.questions.push(Question {
            id: QuestionId::Tz,
            best: Some(Answer::Tz(TranslationConv::CameraCentre)),
            runner_up: None,
            best_px: 0.4,
            runner_up_px: f64::NAN,
            sigma_px: 0.05,
            wins: 4,
            sets: 5,
            conditions: [true, false, true],
            allowance_deg: 0.0,
            settled: false,
        });
        let text = serde_json::to_string(&report).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["frames"][0]["median_ncc"], json!(null));
        assert_eq!(
            value["frames"][0]["term_se_deg"],
            serde_json::Value::Array(vec![serde_json::Value::Null; TERMS])
        );
        assert_eq!(value["fine"]["depth"], json!({"sectors": [0.67, null]}));
        assert_eq!(
            value["fine"]["depths_by_canvas"][0],
            json!({"canvas": "a", "depth": {"ground": {"h_m": null, "down": [0.0, -1.0, 0.0]}}})
        );
        assert_eq!(value["fine"]["params"][0]["id"], json!("rotation_z"));
        assert_eq!(
            value["depths"],
            json!({"wall_m": 1.5, "clutter_m": [3.0, 5.0]})
        );
        assert_eq!(
            value["questions"][0],
            json!({
                "id": "tz", "best": {"tz": "camera_centre"}, "runner_up": null,
                "best_px": 0.4, "runner_up_px": null, "sigma_px": 0.05, "wins": 4, "sets": 5,
                "conditions": [true, false, true], "allowance_deg": 0.0, "settled": false
            })
        );
        let back: FitReport = serde_json::from_str(&text).unwrap();
        // NaN isn't equal to itself, so the texts are compared.
        assert_eq!(serde_json::to_string(&back).unwrap(), text);
        assert!(back.frames[0].term_se_deg.iter().all(|x| x.is_nan()));
        let fine = back.fine.as_ref().unwrap();
        assert!(fine.params[0].se.is_nan() && fine.params[0].value == 0.25);
        assert_eq!(back.question(QuestionId::Tz).map(|q| q.wins), Some(4));
        assert!(back.question(QuestionId::Q4).is_none());
        must_fail(
            "a report with a NaN equal to what was written, by ==",
            back == report,
        );
    }

    /// The keys of `value`, an object, in order.
    fn keys(value: &serde_json::Value) -> Vec<String> {
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        keys
    }

    /// Every part of a report and of an entry writes the keys the notes
    /// and `rig-fit` read, in snake_case, and reads its own text back.
    ///
    /// Control: each part with one key misspelt is refused.
    #[test]
    fn every_part_writes_its_keys() {
        fn held<T>(part: &T, expected: &[&str])
        where
            T: Serialize + serde::de::DeserializeOwned + std::fmt::Debug,
        {
            let value = serde_json::to_value(part).unwrap();
            assert_eq!(keys(&value), expected, "{part:?}");
            let text = serde_json::to_string(part).unwrap();
            let back: T = serde_json::from_str(&text).unwrap();
            assert_eq!(serde_json::to_string(&back).unwrap(), text);
            // Control: the first key misspelt.
            let mut wrong = value.clone();
            let map = wrong.as_object_mut().unwrap();
            let v = map.remove(expected[0]).unwrap();
            map.insert(format!("{}s", expected[0]), v);
            must_fail(
                &format!("a part with {} misspelt read back", expected[0]),
                serde_json::from_value::<T>(wrong),
            );
        }
        let horizon = Horizon {
            tilt_deg: f64::NAN,
            upper_over_lower: 1.4,
            level: DQuat::IDENTITY,
        };
        held(&horizon, &["level", "tilt_deg", "upper_over_lower"]);
        assert_eq!(
            serde_json::to_value(horizon).unwrap(),
            json!({"tilt_deg": null, "upper_over_lower": 1.4, "level": [0.0, 0.0, 0.0, 1.0]})
        );
        let registration = Registration {
            rotation_deg: [0.1, 0.0, f64::NAN],
            angle_deg: 0.1,
            ncc: 0.9,
        };
        held(&registration, &["angle_deg", "ncc", "rotation_deg"]);
        let upright = UprightRow {
            choice: Some(QuarterTurn::Plus90),
            turns: vec![UprightTurn {
                turn: QuarterTurn::Minus90,
                horizon,
            }],
            registration: Some(registration),
        };
        held(&upright, &["choice", "registration", "turns"]);
        let value = serde_json::to_value(&upright).unwrap();
        assert_eq!(value["choice"], json!(90));
        assert_eq!(keys(&value["turns"][0]), ["horizon", "turn"]);
        held(
            &Cover {
                early: [0.01, 0.2],
                late: [0.2, f64::NAN],
            },
            &["early", "late"],
        );
        held(
            &Turn {
                deg: 0.01,
                se_deg: f64::NAN,
            },
            &["deg", "se_deg"],
        );
        held(
            &Depths {
                wall_m: 1.5,
                clutter_m: None,
            },
            &["clutter_m", "wall_m"],
        );
        held(
            &FrameRow {
                index: 30,
                turn_deg: 0.01,
                turn_se_deg: f64::NAN,
                at_rest: true,
                set: Some(2),
                valid_bins: 180,
                informed_bins: 150,
                median_ncc: 0.9,
                term_se_deg: [0.002; TERMS],
            },
            &[
                "at_rest",
                "index",
                "informed_bins",
                "median_ncc",
                "set",
                "term_se_deg",
                "turn_deg",
                "turn_se_deg",
                "valid_bins",
            ],
        );
        held(
            &Question {
                id: QuestionId::Q4,
                best: Some(Answer::Canvas(CanvasMap::C)),
                runner_up: Some(Answer::Canvas(CanvasMap::A)),
                best_px: 0.4,
                runner_up_px: 1.9,
                sigma_px: 0.05,
                wins: 5,
                sets: 5,
                conditions: [true; 3],
                allowance_deg: f64::NAN,
                settled: true,
            },
            &[
                "allowance_deg",
                "best",
                "best_px",
                "conditions",
                "id",
                "runner_up",
                "runner_up_px",
                "sets",
                "settled",
                "sigma_px",
                "wins",
            ],
        );
        held(
            &CanvasDepth {
                canvas: CanvasMap::C,
                depth: SceneDepth::Uniform(0.67),
            },
            &["canvas", "depth"],
        );
        let ranked = Ranked {
            geometry: base(),
            ncc: 0.8,
            relative_deg: [0.0, 180.0, f64::NAN],
        };
        held(&ranked, &["geometry", "ncc", "relative_deg"]);
        held(
            &Gross {
                space: 4608,
                dropped: 2304,
                scored: 2304,
                frames: vec![0, 150],
                best_ncc: 0.8,
                survivors: 1,
                ranking: vec![ranked],
            },
            &[
                "best_ncc",
                "dropped",
                "frames",
                "ranking",
                "scored",
                "space",
                "survivors",
            ],
        );
        held(
            &Class {
                members: vec![base()],
                relative_deg: [0.0, 180.0, 0.0],
                residual_px: 0.4,
                set_residuals_px: vec![0.4, f64::NAN],
                wins: 4,
            },
            &[
                "members",
                "relative_deg",
                "residual_px",
                "set_residuals_px",
                "wins",
            ],
        );
        held(
            &Param {
                id: ParamId::Scale,
                value: 1.0,
                se: 0.001,
                spread: 0.002,
                sigma: 0.002,
            },
            &["id", "se", "sigma", "spread", "value"],
        );
        held(
            &Fine {
                params: Vec::new(),
                covariance: Vec::new(),
                depth: SceneDepth::Far,
                depths_by_canvas: Vec::new(),
                sector_across_deg: vec![0.0; SECTORS],
                median_residual_px: 0.3,
                undetermined: Vec::new(),
            },
            &[
                "covariance",
                "depth",
                "depths_by_canvas",
                "median_residual_px",
                "params",
                "sector_across_deg",
                "undetermined",
            ],
        );
        assert_eq!(serde_json::to_value(SceneDepth::Far).unwrap(), json!("far"));
        assert_eq!(
            serde_json::to_value(SceneDepth::Uniform(f64::NAN)).unwrap(),
            json!({"uniform": null})
        );
        let row = ReadingRow {
            reading: Reading::V6(V6Reading::RADIAL_ONLY),
            residual_px: 0.3,
            along_px: 0.2,
            set_residuals_px: vec![0.3; 5],
        };
        held(
            &row,
            &["along_px", "reading", "residual_px", "set_residuals_px"],
        );
        assert_eq!(
            serde_json::to_value(row.reading).unwrap(),
            json!({"v6": {"tangential": null, "prism": null}})
        );
        assert_eq!(serde_json::to_value(Reading::V3).unwrap(), json!("v3"));
        held(
            &Judge {
                readings: vec![row],
                class: None,
                extrinsics: Extrinsics::Fitted {
                    relative: DQuat::from_rotation_y(std::f64::consts::PI),
                    translation_m: glam::DVec3::new(0.0, 0.0, 0.03),
                },
                tolerance_deg: 0.05,
            },
            &["class", "extrinsics", "readings", "tolerance_deg"],
        );
        held(
            &Refinement {
                rotation_deg: [0.0, 0.0, 0.5],
                scale: 1.0,
                centre_px: [0.0, f64::NAN],
            },
            &["centre_px", "rotation_deg", "scale"],
        );
        held(
            &Gain {
                log_ratio: [0.01, 0.0, f64::NAN],
                spread: [0.001; 3],
            },
            &["log_ratio", "spread"],
        );
        held(
            &FitReport::new(Kind::Cover, base()).cost,
            &["predict_s", "predicts", "unwrap_s", "unwraps", "wall_s"],
        );
        // An entry, and the rules it names.
        let fired = Fired {
            question: QuestionId::V3V6,
            outcome: Outcome::Redirect,
            text: "V6, the one field 136 marks in use".into(),
        };
        held(&fired, &["outcome", "question", "text"]);
        assert_eq!(
            serde_json::to_value(&fired).unwrap(),
            json!({"question": "v3_v6", "outcome": "redirect",
                   "text": "V6, the one field 136 marks in use"})
        );
        let entry = Entry {
            version: VERSION,
            geometry: base(),
            stitchable: false,
            fired: vec![fired],
        };
        held(&entry, &["fired", "geometry", "stitchable", "version"]);
        // An entry carries the version of the report it was made from,
        // and is refused as a report is: with another version, or none.
        let value = serde_json::to_value(&entry).unwrap();
        assert_eq!(value["version"], json!(1));
        let mut v = value.clone();
        v["version"] = json!(2);
        let e = must_fail(
            "an entry of version 2 read as this build's",
            serde_json::from_value::<Entry>(v),
        );
        assert!(
            e.to_string().contains("entry of version 2")
                && e.to_string().contains("reads version 1"),
            "{e}"
        );
        let mut v = value.clone();
        v.as_object_mut().unwrap().remove("version");
        let e = must_fail(
            "an entry without its version read as an entry",
            serde_json::from_value::<Entry>(v),
        );
        assert!(e.to_string().contains("missing field `version`"), "{e}");
        // Each answer's word.
        for (answer, written) in [
            (Answer::Class(2), json!({"class": 2})),
            (
                Answer::Binding(Binding::Direct),
                json!({"binding": "direct"}),
            ),
            (Answer::Canvas(CanvasMap::A), json!({"canvas": "a"})),
            (
                Answer::Generation(Generation::V3),
                json!({"generation": "v3"}),
            ),
            (
                Answer::Reading(V6Reading::RADIAL_ONLY),
                json!({"reading": {"tangential": null, "prism": null}}),
            ),
            (
                Answer::Tz(TranslationConv::AsStored),
                json!({"tz": "as_stored"}),
            ),
            (Answer::Upright(QuarterTurn::Half), json!({"upright": 180})),
            (Answer::Track(1), json!({"track": 1})),
        ] {
            assert_eq!(serde_json::to_value(answer).unwrap(), written);
            assert_eq!(serde_json::from_value::<Answer>(written).unwrap(), answer);
        }
        for (kind, written) in [
            (Kind::Open, "open"),
            (Kind::Wall, "wall"),
            (Kind::Turn, "turn"),
            (Kind::Cover, "cover"),
        ] {
            assert_eq!(serde_json::to_value(kind).unwrap(), json!(written));
        }
    }

    /// The options a clip starts from are as their doc says, and no
    /// test switch is on.
    ///
    /// Controls: a test with any one switch on taken for every switch
    /// off, and options that carry it taken for a clip's.
    #[test]
    fn the_options_start_with_every_test_switch_off() {
        /// Every switch off, each by its name.
        const OFF: FitTest = FitTest {
            no_huber: false,
            flat_weights: false,
            unwrap_every_step: false,
            settle: None,
            allowance_deg: None,
        };
        assert_eq!(FitTest::default(), OFF);
        for kind in [Kind::Open, Kind::Wall, Kind::Turn, Kind::Cover] {
            let opts = FitOptions::new(kind);
            assert_eq!(opts.kind, kind);
            assert_eq!(opts.ground, kind == Kind::Open);
            assert_eq!((opts.sets, opts.gross_frames), (5, 2));
            assert_eq!(opts.spec, StripSpec::TIER2);
            assert_eq!(opts.method, Method::PLAN);
            assert_eq!(opts.level, Level::Horizon);
            assert_eq!(opts.upright, Upright::Rule);
            assert_eq!(opts.test, OFF);
            // Control: each switch on, alone, isn't every switch off,
            // and the options that carry it aren't the ones a clip
            // starts from.
            for (name, on) in [
                (
                    "no_huber",
                    FitTest {
                        no_huber: true,
                        ..OFF
                    },
                ),
                (
                    "flat_weights",
                    FitTest {
                        flat_weights: true,
                        ..OFF
                    },
                ),
                (
                    "unwrap_every_step",
                    FitTest {
                        unwrap_every_step: true,
                        ..OFF
                    },
                ),
                (
                    "settle, to settle every question",
                    FitTest {
                        settle: Some(true),
                        ..OFF
                    },
                ),
                (
                    "settle, to settle none",
                    FitTest {
                        settle: Some(false),
                        ..OFF
                    },
                ),
                (
                    "allowance_deg",
                    FitTest {
                        allowance_deg: Some(0.0),
                        ..OFF
                    },
                ),
            ] {
                must_fail(
                    &format!("a test with {name} on taken for every switch off"),
                    on == OFF,
                );
                must_fail(
                    &format!(
                        "options with {name} on taken for the ones a {kind:?} clip starts from"
                    ),
                    FitOptions { test: on, ..opts } == FitOptions::new(kind),
                );
            }
        }
        assert_eq!(QuestionId::ALL.len(), 11);
        let words: Vec<String> = QuestionId::ALL
            .iter()
            .map(|q| {
                serde_json::to_value(q)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        assert_eq!(
            words,
            [
                "usable", "gross", "q2a", "q2b", "q4", "q5", "q6", "v3_v6", "tz", "floor",
                "upright"
            ]
        );
    }
}
