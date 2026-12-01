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
//! Stages F and J are a pass, and a fit may take several. The first
//! leads with stage G's best group, under the base geometry's V3 or V6
//! reading and its reading of the translation. A group that shows
//! itself the best without leading is asked to lead, so that it is
//! fitted on its own strips; and where stage J tells another reading
//! from the one a pass ran under, by the margin of the decisiveness
//! rule's condition 2, the pass runs again with every candidate under
//! that reading. Each of those steps leans on the other being right: a
//! pass ranks the classes under the readings it runs under, and the
//! readings on the class it ranks first. So passes that end on a class
//! whose residual fails condition 1 are followed, once, by a search over
//! the classes and the readings together, and the stages run again from
//! what it finds; that pass's report is kept where its best class fits
//! better by condition 2's margin, or passes condition 1 and fits better
//! at all, and the earlier one's otherwise.
//!
//! Nothing here applies what it finds: a refinement is a suggestion, and
//! an entry is a row for the table of cameras that a person reads first.

pub mod distance;
pub mod fine;
pub mod gross;
pub mod judge;
pub mod offset;
pub mod outside;
pub mod rest;
pub mod verdict;

use std::time::Instant;

use glam::{DQuat, DVec2, DVec3};
use serde::{Deserialize, Serialize};
use spherecut_core::video::VideoPlanes;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, Calibration, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn, Rig,
    RigError, RigLens, Sign, Status, TranslationConv, Tune, TurnAxis,
};

use self::fine::{
    CX, CY, Data, Fit, INV_H, MAX_STEPS, Meter, Model, Point, REUNWRAP_DEG, RX, RY, RZ, SCALE,
    SIGMA_FLOOR_PX, Scene, Solved, fields_apart_px, moved,
};
use super::predict::SceneDepth;
use super::shifts::{Method, Patch, TERMS, bin_shifts_by, patch, signature};
use super::strips::strips_of;
use super::{BinShift, Strip, StripSpec, Strips};
use crate::reference::{LensPair, RigOptions, render_rig_of};
use crate::{RenderError, ViewParams};

pub use gross::candidates;
pub use judge::{allowance, rejudge};
pub use outside::{Circle, Cover, Horizon, Registration, UprightRow, UprightTurn};
pub use rest::{Turn, turn};
pub use verdict::{
    Entry, Fired, Outcome, Rules, SUSPECT_FAR_Q_PER_M, Suspect, suspect_scale, verdict,
};

/// The version a [`FitReport`] is written with, and the [`Entry`] the
/// rules make of it, and the only one this build reads: a report is a
/// note's evidence, and one of another shape is refused rather than
/// read by this shape's rules. Version 2, M3.6's fix round, adds to
/// stage J's part each reading's distance from the best's field, the
/// geometry fitted extrinsics are read under and each direction's
/// tolerance. Version 3, its polish round, gives the entry the rules'
/// full text as [`Entry::ruling`], beside an evidence for people.
pub const VERSION: u32 = 3;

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
    /// As given, from the axes of the base geometry's rig
    /// ([`FitInput::base`]): a synthetic rig, level by construction.
    /// Stage G's best candidate may hold the camera another way up (a
    /// twin does), so its rig's axes are none a caller can give a level
    /// in.
    Given(DQuat),
}

/// Where the quarter turn that puts the picture upright comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upright {
    /// 8.6's up-and-down rule ([`outside::upright`]), read on stage G's
    /// best candidate. A twin holds the camera another way up, so each
    /// other candidate takes the quarter turn that holds the nadir where
    /// that one's does, and a class's members say their own.
    ///
    /// Where the rule picks no quarter turn (a room, a porch: no
    /// horizon), the base's up and down is kept: the nadir is the one
    /// the base geometry's rig holds, levelled by the horizon of its
    /// own stitch where that shows one, and each candidate takes the
    /// quarter turn that holds it below its own rig. A member is then
    /// the way up the base is, whichever twin it is, where the same
    /// quarter turn on every candidate would lay a twin's picture on
    /// its side.
    Rule,
    /// As given, of every candidate.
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
    /// What lies past the search costs nothing: a row whose bin a step
    /// carries past it drops out of stage F's cost, where it counts as
    /// a residual as long as the search, and stage J ranks an answer on
    /// however few bins its fit reads, where one that reads under half
    /// has no residual.
    pub past_free: bool,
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
    /// no dark floor. M3.6, where the estimator first met coded noise
    /// and footage (the plan's amendment 5), left them as they are: two
    /// stand-in clips can't tell a scene with little texture at the seam
    /// from a floor too high for coded footage, and take 14 is the first
    /// clip that can (D65's note of 2026-11-28). A caller that depends on
    /// one names it.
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
    /// These alone. Stage G scores each as it is given; stages F and J
    /// read its binding, turn axis, extrinsics and canvas map, and take
    /// the generation, the V6 reading and the translation's reading
    /// from [`FitInput::base`], as they do for the whole space.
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
///
/// The order is: every frame's turn and signature under the base
/// geometry, and the frames at rest dealt into the sets; stage G on
/// `gross_frames` of them, its survivors grouped by the relative
/// rotation each predicts; the up-and-down rule and the level on stage
/// G's best group; stage F on that group's strips, unwrapped again
/// where the fit moved past [`fine::REUNWRAP_DEG`]; each group's
/// residual with its predicted rotation held, on predicted fields of
/// the same strips, and stage F again from the group with the least
/// where it isn't stage G's; stage J's fit with the centres held, the
/// equivalence classes, and each convention's other values on the same
/// strips; then the questions.
///
/// A fit reads a bin only where its candidate's shift lies inside the
/// strips' search. What lies past it counts against a candidate: in
/// stage F's cost a row whose bin can't be read is a residual as long
/// as the search, and an answer of stage J whose fit reads fewer than
/// half the bins the strips inform has no residual and ranks last.
///
/// Stages F and J run again with every candidate under a V3 or V6
/// reading, or a reading of the translation, that stage J tells from the
/// one they ran under by condition 2's margin, at most three times.
/// Where they end on a best class whose residual fails condition 1, a
/// search follows, once: stage F on stage G's best group of each
/// binding, and the groups of that binding nearest the rotation it
/// finds (in the open the six nearest; where q is free in each sector
/// every group of the two nearest rolls, whatever its tilt), each read
/// where it stands, its centres and its rotation held, under every V6
/// reading, under V3 where the calibration holds it, and beside a wall
/// under each reading of the translation. The stages then run again
/// from the class and the readings that leave the least, and their
/// report is the fit's where its best class's residual lies under the
/// earlier one's by condition 2's margin, or passes condition 1 and lies
/// under it at all; otherwise the earlier report stands. A search that
/// ends on the class and the readings the stages ended on runs nothing
/// again.
///
/// One `LensPair` is alive at a time: a frame's pair is made, read and
/// dropped before the next.
pub fn fit(input: &FitInput, opts: &FitOptions) -> Result<FitReport, FitError> {
    fit_on(input, &Clip(&input.frames), opts, &Knobs::default())
}

/// One bin as the fit reads it: its shift, and what of its patch the
/// fit gates and weighs by.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measured {
    pub bin: BinShift,
    /// Each lens's mean luma over the bin's patch, in linear light, by
    /// block: what `FitOptions::dark_floor` reads. NaN where it isn't
    /// known, which no floor leaves out.
    pub mean: [f64; 2],
    /// The share of the patch's columns that hold its texture, the
    /// lesser of the two lenses': what [`fine::part_sky`] reads. NaN
    /// where it isn't known, which keeps the bin's whole weight.
    pub textured: f64,
}

impl Measured {
    /// A bin of whose patch nothing is known.
    pub fn of(bin: BinShift) -> Measured {
        Measured {
            bin,
            mean: [f64::NAN; 2],
            textured: f64::NAN,
        }
    }
}

/// A clip as the fit reads it, frame `k` of [`Footage::frames`]: what
/// [`fit`] does with decoded frames, and what the fit's own tests plant
/// as predicted bins. Each call makes ready what it needs of one frame
/// and drops it.
#[doc(hidden)]
pub trait Footage {
    fn frames(&self) -> usize;
    /// Frame `k`'s index in the clip.
    fn index(&self, k: usize) -> u32;
    /// How far `rig`'s block 0 turned by the next frame, `None` for a
    /// frame without its next, and the frame's bins under `rig`.
    fn rest(
        &self,
        k: usize,
        rig: &Rig,
        opts: &FitOptions,
    ) -> Result<(Option<Turn>, Vec<Measured>), FitError>;
    /// Stage G's score of each of `plan`'s rigs on the frame.
    fn scores(&self, k: usize, plan: &gross::Plan) -> Result<Vec<f64>, FitError>;
    /// The frame's bins under each of `rigs`.
    fn measure(
        &self,
        k: usize,
        rigs: &[Rig],
        opts: &FitOptions,
    ) -> Result<Vec<Vec<Measured>>, FitError>;
    /// 8.6's up-and-down rule on the frame ([`outside::upright`]).
    fn upright(
        &self,
        k: usize,
        rig_of: &dyn Fn(QuarterTurn) -> Result<Rig, RigError>,
    ) -> Result<UprightRow, FitError>;
    /// The horizon of the frame stitched under `rig`
    /// ([`outside::horizon`]).
    fn horizon(&self, k: usize, rig: &Rig) -> Result<Horizon, FitError>;
}

/// What the fit's own tests change of a run beside [`FitTest`].
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knobs {
    /// The least tolerance a prediction is held to, in degrees: stage
    /// J's 0.05°.
    pub class_floor_deg: f64,
    /// Every rig is built with both lenses' centres negated: the stored
    /// translation with its sign flipped, which is no reading (F021).
    pub negate_t: bool,
    /// Whether stage J tries every V6 reading, and V3 beside V6. Off,
    /// it keeps to the geometry's own: a test that asks nothing of Q5
    /// saves the 20 predicts.
    pub readings: bool,
    /// How many times a group other than the leading one may be asked
    /// to lead, its strips unwrapped under its own rig: once. At 0, a
    /// best group that doesn't lead is fitted on the leader's strips
    /// with a Jacobian of its own, as it is once the changes are spent.
    pub releads: usize,
    /// A best group that doesn't lead is fitted on the leader's strips
    /// and on the leader's Jacobian, as if its rig's axes and its block
    /// 1 were the leader's: the control of fitting it on its own.
    pub lead_jacobian: bool,
    /// How many times the stages may run again under a V3 or V6
    /// reading, or a reading of the translation, that stage J tells
    /// from the one they ran under. At 0 they keep to the base's: the
    /// control of judging the classes under the reading that fits. At
    /// 0 the search is off as well.
    pub switches: usize,
    /// Whether passes that end on a class that fails condition 1 are
    /// followed by the search over the classes and the readings
    /// together. Off, the report is those passes': the search's control.
    pub seek: bool,
    /// Every direction stage J determines is held to the loosest of
    /// their tolerances, as one: the control of holding each to its
    /// own.
    pub one_tolerance: bool,
    /// The fits after stage F's hold the ground's height where stage F
    /// frees it, at the height each starts from, the leader's or the
    /// best group's: the control of freeing it in each.
    pub held_height: bool,
}

impl Default for Knobs {
    fn default() -> Knobs {
        Knobs {
            class_floor_deg: 0.05,
            negate_t: false,
            readings: true,
            releads: 1,
            lead_jacobian: false,
            switches: 3,
            seek: true,
            one_tolerance: false,
            held_height: false,
        }
    }
}

/// A clip's decoded frames as [`Footage`].
struct Clip<'a>(&'a [FramePair]);

impl Clip<'_> {
    fn pair(&self, k: usize) -> Result<LensPair, FitError> {
        let frame = &self.0[k];
        Ok(LensPair::new([
            frame.lenses[0].as_ref(),
            frame.lenses[1].as_ref(),
        ])?)
    }
}

impl Footage for Clip<'_> {
    fn frames(&self) -> usize {
        self.0.len()
    }

    fn index(&self, k: usize) -> u32 {
        self.0[k].index
    }

    fn rest(
        &self,
        k: usize,
        rig: &Rig,
        opts: &FitOptions,
    ) -> Result<(Option<Turn>, Vec<Measured>), FitError> {
        let strips = strips_of(&self.pair(k)?, rig, &opts.spec)?;
        let bins = measured(&strips, &opts.spec, &opts.method);
        let frame = &self.0[k];
        let Some(next) = &frame.next else {
            return Ok((None, bins));
        };
        // The next frame of block 0's track, beside this frame's other
        // track: block 0's strip of it is all that is read.
        let mut lenses = [frame.lenses[0].as_ref(), frame.lenses[1].as_ref()];
        if let Some(lens) = lenses.get_mut(rig.lenses[0].track) {
            *lens = next.as_ref();
        }
        let after = strips_of(&LensPair::new(lenses)?, rig, &opts.spec)?;
        let turn = turn(&strips.lenses[0], &after.lenses[0], &opts.spec);
        Ok((Some(turn), bins))
    }

    fn scores(&self, k: usize, plan: &gross::Plan) -> Result<Vec<f64>, FitError> {
        // The small pictures are copied out and the pair dropped before
        // any candidate is scored.
        let lumas = gross::Lumas::of(&self.pair(k)?);
        Ok(plan.scores(&lumas))
    }

    fn measure(
        &self,
        k: usize,
        rigs: &[Rig],
        opts: &FitOptions,
    ) -> Result<Vec<Vec<Measured>>, FitError> {
        let pair = self.pair(k)?;
        rigs.iter()
            .map(|rig| {
                let strips = strips_of(&pair, rig, &opts.spec)?;
                Ok(measured(&strips, &opts.spec, &opts.method))
            })
            .collect()
    }

    fn upright(
        &self,
        k: usize,
        rig_of: &dyn Fn(QuarterTurn) -> Result<Rig, RigError>,
    ) -> Result<UprightRow, FitError> {
        outside::upright(&self.pair(k)?, rig_of)
    }

    fn horizon(&self, k: usize, rig: &Rig) -> Result<Horizon, FitError> {
        let stitched = render_rig_of(
            &self.pair(k)?,
            rig,
            [[1.0; 3]; 2],
            &ViewParams::equirect(DQuat::IDENTITY),
            HORIZON_SIZE,
            &RigOptions::default(),
        )?;
        Ok(outside::horizon(&stitched))
    }
}

/// The size of the equirect the level's horizon is found on.
const HORIZON_SIZE: (u32, u32) = (512, 256);

/// A pair of strips' bins by `method`, each with its patch's mean luma
/// in each lens and the share of its columns that hold texture.
#[doc(hidden)]
pub fn measured(strips: &Strips, spec: &StripSpec, method: &Method) -> Vec<Measured> {
    bin_shifts_by(strips, spec, method)
        .into_iter()
        .enumerate()
        .map(|(bin, shift)| {
            let patch = patch(spec, bin);
            let [(mean_0, share_0), (mean_1, share_1)] =
                [0, 1].map(|b| patch_marks(&strips.lenses[b], &patch));
            Measured {
                bin: shift,
                mean: [mean_0, mean_1],
                textured: share_0.min(share_1),
            }
        })
        .collect()
}

/// A patch's mean luma over the samples its lens covers, and the share
/// of its columns that hold its texture: each column's energy is the
/// sum down its rows of the luma's squared central differences, both
/// ways; the energies are smoothed over a sixteenth of the patch's
/// width either way, so that the gaps between a texture's own edges
/// don't count as sky; and a column holds texture where its smoothed
/// energy is at least a quarter of the patch's greatest. NaN for a
/// patch with no sample, and the share NaN for one with no texture.
fn patch_marks(strip: &Strip, patch: &Patch) -> (f64, f64) {
    let (width, height) = (strip.width as usize, strip.height as usize);
    if width == 0 || strip.rgb.len() != width * height || strip.valid.len() != width * height {
        return (f64::NAN, f64::NAN);
    }
    let luma = |x: usize, y: usize| {
        let i = y * width + x % width;
        let [r, g, b] = strip.rgb[i];
        strip.valid[i].then_some(0.2126 * r + 0.7152 * g + 0.0722 * b)
    };
    let rows = (patch.rows.start as usize)..(patch.rows.end as usize).min(height);
    let (mut sum, mut samples) = (0.0, 0usize);
    let energy: Vec<f64> = patch
        .columns
        .clone()
        .map(|x| {
            let x = x as usize;
            let mut energy = 0.0;
            for y in rows.clone() {
                if let Some(here) = luma(x, y) {
                    sum += here;
                    samples += 1;
                }
                if let (Some(left), Some(right)) = (luma(x + width - 1, y), luma(x + 1, y)) {
                    energy += (right - left).powi(2);
                }
                if y > 0
                    && y + 1 < height
                    && let (Some(up), Some(down)) = (luma(x, y - 1), luma(x, y + 1))
                {
                    energy += (down - up).powi(2);
                }
            }
            energy
        })
        .collect();
    let mean = if samples > 0 {
        sum / samples as f64
    } else {
        f64::NAN
    };
    let reach = (energy.len() / 16).max(1);
    let smoothed: Vec<f64> = (0..energy.len())
        .map(|c| {
            let window = &energy[c.saturating_sub(reach)..(c + reach + 1).min(energy.len())];
            window.iter().sum::<f64>() / window.len() as f64
        })
        .collect();
    let greatest = smoothed.iter().copied().fold(0.0, f64::max);
    let share = if greatest > 0.0 {
        smoothed.iter().filter(|e| **e >= 0.25 * greatest).count() as f64 / smoothed.len() as f64
    } else {
        f64::NAN
    };
    (mean, share)
}

/// [`fit`] on any [`Footage`], under a test's [`Knobs`]: `input`'s
/// frames aren't read.
#[doc(hidden)]
pub fn fit_on(
    input: &FitInput,
    footage: &dyn Footage,
    opts: &FitOptions,
    knobs: &Knobs,
) -> Result<FitReport, FitError> {
    let began = Instant::now();
    let mut report = FitReport::new(opts.kind, input.base.clone());
    report.tripod_height_m = opts.tripod_height_m;
    report.depths = opts.depths;
    if opts.kind == Kind::Cover {
        return Ok(report);
    }
    if footage.frames() == 0 {
        return Err(FitError::NoFrames);
    }
    let meter = Meter::default();
    let run = Run {
        input,
        footage,
        opts,
        knobs,
        meter: &meter,
    };
    run.fit(&mut report)?;
    report.cost = meter.cost(began.elapsed().as_secs_f64());
    Ok(report)
}

/// A group of stage G's survivors that predict one relative rotation
/// under one binding: twins, and candidates the stored angles don't
/// tell apart.
struct Group {
    /// Its members, the simplest first, with the quarter turn that puts
    /// the picture upright.
    members: Vec<Geometry>,
    /// The first member's rig.
    rig: Rig,
    /// The nadir in the rig's axes.
    down: DVec3,
}

/// What a fit's stages share.
struct Run<'a> {
    input: &'a FitInput,
    footage: &'a dyn Footage,
    opts: &'a FitOptions,
    knobs: &'a Knobs,
    meter: &'a Meter,
}

/// The frames at rest, by their places among the footage's frames, and
/// the set each was dealt to.
struct Rest {
    frames: Vec<usize>,
    sets: Vec<usize>,
    n_sets: usize,
}

/// A geometry's place among those of one class, the simplest first:
/// the fewest minus signs, then the placeholder's axes and order, the
/// least roll offset and turn axis Y.
fn simplicity(geo: &Geometry) -> (usize, bool, bool, u32, bool) {
    match geo.extrinsics {
        Extrinsics::Stored(conv) => (
            conv.signs.iter().filter(|s| **s == Sign::Minus).count(),
            conv.axes != EulerConv::PLACEHOLDER.axes,
            conv.order != EulerConv::PLACEHOLDER.order,
            conv.roll_offset.degrees().abs() as u32,
            geo.turn != TurnAxis::Y,
        ),
        Extrinsics::Fitted { .. } => (usize::MAX, true, true, u32::MAX, true),
    }
}

/// The lens of `rig` that reads track 0, which every candidate has:
/// what carries a direction from one candidate's rig to another's.
fn track_0(rig: &Rig) -> &RigLens {
    let b = usize::from(rig.lenses[0].track != 0);
    &rig.lenses[b]
}

impl Run<'_> {
    /// A geometry's rig on the input's calibration.
    fn build(&self, geo: &Geometry) -> Result<Rig, RigError> {
        let input = self.input;
        let rig = Rig::build(
            &input.calibration,
            geo,
            &input.tune,
            input.front_track,
            input.sides,
        )?;
        Ok(if self.knobs.negate_t {
            let mut lenses = rig.lenses;
            for lens in &mut lenses {
                lens.centre_m = -lens.centre_m;
            }
            Rig { lenses, ..rig }
        } else {
            rig
        })
    }

    /// Slot pixels a canvas pixel, under the base's canvas map.
    fn slot_per_canvas(&self) -> f64 {
        let cal = &self.input.calibration;
        let side = self.input.sides[0];
        let at = |x: f64| {
            self.input
                .base
                .canvas
                .to_slot(DVec2::new(x, 0.0), cal.src, cal.dst, side)
                .x
        };
        at(1.0) - at(0.0)
    }

    /// The frames at rest under `rig`, each frame's bins measured.
    fn measure(&self, rest: &Rest, rig: &Rig) -> Result<Vec<Vec<Measured>>, FitError> {
        rest.frames
            .iter()
            .map(|&k| {
                let began = Instant::now();
                let mut bins = self
                    .footage
                    .measure(k, std::slice::from_ref(rig), self.opts)?;
                self.meter.unwrapped(1, began);
                Ok(bins.pop().unwrap_or_default())
            })
            .collect()
    }

    fn fit(&self, report: &mut FitReport) -> Result<(), FitError> {
        let (input, opts) = (self.input, self.opts);
        let base = self.build(&input.base)?;

        // Every frame's turn and signature under the base geometry.
        let mut at_rest = Vec::new();
        for k in 0..self.footage.frames() {
            let began = Instant::now();
            let (turn, bins) = self.footage.rest(k, &base, opts)?;
            self.meter.unwrapped(1 + usize::from(turn.is_some()), began);
            let shifts: Vec<BinShift> = bins.iter().map(|m| m.bin).collect();
            let found = signature(&shifts);
            let rests = turn.is_none_or(|turn| turn.at_rest());
            if rests {
                at_rest.push(k);
            }
            report.frames.push(FrameRow {
                index: self.footage.index(k),
                turn_deg: turn.map_or(f64::NAN, |turn| turn.deg),
                turn_se_deg: turn.map_or(f64::NAN, |turn| turn.se_deg),
                at_rest: rests,
                set: None,
                valid_bins: found.valid_bins,
                informed_bins: found.informed_bins,
                median_ncc: found.median_ncc,
                term_se_deg: found.term_se_deg,
            });
        }
        let n_sets = opts.sets.max(1);
        if at_rest.len() < n_sets {
            return Err(FitError::TooFewAtRest {
                found: at_rest.len(),
                needed: n_sets,
            });
        }
        let rest = Rest {
            sets: (0..at_rest.len()).map(|i| i % n_sets).collect(),
            frames: at_rest,
            n_sets,
        };
        for (k, set) in rest.frames.iter().zip(&rest.sets) {
            report.frames[*k].set = Some(*set);
        }

        // Stage G, on frames of different sets.
        let (geos, space) = match &input.candidates {
            Candidates::All => (candidates(&input.calibration, &input.base), gross::SPACE),
            Candidates::Given(geos) => (geos.clone(), geos.len()),
        };
        let dropped = space.saturating_sub(geos.len());
        // 480² can't see V3 against V6, nor a reading: every candidate
        // is scored under one.
        let scored_as = |geo: &Geometry| {
            if input.calibration.v6.is_some() {
                Geometry {
                    generation: Generation::V6,
                    v6: V6Reading::RADIAL_ONLY,
                    ..geo.clone()
                }
            } else {
                Geometry {
                    generation: Generation::V3,
                    ..geo.clone()
                }
            }
        };
        let (mut geos, mut rigs): (Vec<Geometry>, Vec<Rig>) = geos
            .into_iter()
            .filter_map(|geo| {
                let rig = self.build(&scored_as(&geo)).ok()?;
                Some((geo, rig))
            })
            .unzip();
        if geos.is_empty() {
            (geos, rigs) = (vec![input.base.clone()], vec![base]);
        }
        let plan = gross::plan(rigs);
        let on: Vec<usize> = rest
            .frames
            .iter()
            .copied()
            .take(opts.gross_frames.max(1))
            .collect();
        let mut scores = vec![0.0; geos.len()];
        for &k in &on {
            for (sum, score) in scores.iter_mut().zip(self.footage.scores(k, &plan)?) {
                *sum += score / on.len() as f64;
            }
        }
        let relatives: Vec<DQuat> = plan.rigs.iter().map(judge::relative).collect();
        let on = on.iter().map(|&k| self.footage.index(k)).collect();
        let ranking = gross::rank(&geos, &relatives, &scores, on, space, dropped);
        let survivors: Vec<Geometry> = ranking.survivors.iter().map(|&c| geos[c].clone()).collect();
        report.gross = Some(ranking.gross);

        // Which way is up, and where the nadir lies, on stage G's best.
        let mut under = Under::of(&input.base);
        let first = rest.frames[0];
        let lead = under.put(&survivors[0]);
        let (turn, ruled) = match opts.upright {
            Upright::Given(turn) => (turn, false),
            Upright::Rule => {
                let rig_of = |turn| {
                    self.build(&Geometry {
                        upright: turn,
                        ..lead.clone()
                    })
                };
                let row = self.footage.upright(first, &rig_of)?;
                let choice = row.choice;
                report.upright = Some(row);
                (choice.unwrap_or(lead.upright), choice.is_some())
            }
        };
        // A level that is given is the base geometry's rig's, the one
        // rig a caller can know before the fit; the horizon's is that
        // of the candidate the quarter turn was read on, under that
        // turn, whose stitch it is found on. A rule that picked no turn
        // read no candidate the right way up, and the horizon is then
        // the base's own stitch's: its level where it shows one, and
        // the base's own down where it shows none.
        let led = self.build(&Geometry {
            upright: turn,
            ..lead
        })?;
        let rule = opts.upright == Upright::Rule;
        let (level, of) = match opts.level {
            Level::Given(level) => (level, &base),
            Level::Horizon if rule && !ruled => (self.footage.horizon(first, &base)?.level, &base),
            Level::Horizon => (self.footage.horizon(first, &led)?.level, &led),
        };
        // The nadir is one direction of the camera, kept in the frame
        // of the lens of track 0: each group's rig holds it where its
        // own lens of that track puts it, under whatever reading.
        let down = track_0(of).lens_from_rig * (level.inverse() * DVec3::NEG_Y);
        // The rule's turn is that of the candidate it was read on. A
        // twin holds the camera another way up, so each candidate takes
        // the quarter turn that holds the nadir below its own rig: the
        // nadir the rule found, or the base's where it picked no turn,
        // so that every member is the way up the base is.
        let nadir = rule.then_some(down);
        let mut groups = self.groups(&survivors, &under, turn, nadir)?;
        let place = |groups: &mut [Group]| {
            for group in groups {
                group.down = track_0(&group.rig).lens_from_rig.inverse() * down;
            }
        };
        place(&mut groups);

        // Stages F and J, from stage G's best group; again from another
        // that shows itself the best, on its own strips; and again with
        // every candidate under a reading stage J tells from theirs.
        let mut lead = 0;
        let mut may = May {
            releads: self.knobs.releads,
            switches: self.knobs.switches,
        };
        // A pass ranks the classes under the readings it runs under,
        // and the readings on the class that ranks first. Where both
        // are wrong to begin with, neither ranking need lead to the
        // other: under a V6 reading 15 px off, or a translation misread
        // (the review's F021), the planted class misfits by more than a
        // wrong one, and stage J asks its readings of that one. So
        // passes that end on a class that fails condition 1 are followed
        // once by a search that leans on neither ([`Run::seek`]), and
        // its passes are kept where their best class fits better by
        // condition 2's margin, or passes condition 1 and fits better
        // at all.
        let mut before: Option<FitReport> = None;
        let mut sought = false;
        let fresh = May {
            releads: self.knobs.releads,
            switches: self.knobs.switches,
        };
        loop {
            let next = self.fine(report, &rest, &groups, lead, may)?;
            match next {
                Next::Done => {
                    let best = |report: &FitReport| {
                        let q = report.question(QuestionId::Q6);
                        q.map_or((false, f64::INFINITY, SIGMA_FLOOR_PX), |q| {
                            (q.conditions[0], judge::or_last(q.best_px), q.sigma_px)
                        })
                    };
                    if let Some(first) = before.take() {
                        let (fits, found, sigma) = best(report);
                        let was = best(&first).1;
                        let wins = was >= judge::margin(found, sigma) || (fits && found < was);
                        if !wins {
                            *report = first;
                        }
                        break;
                    }
                    let may_seek = self.knobs.seek && self.knobs.switches > 0;
                    if sought || !may_seek || best(report).0 {
                        break;
                    }
                    sought = true;
                    let Some(found) = self.seek(&rest, &groups, &under)? else {
                        break;
                    };
                    // The search ends where the passes did: nothing to
                    // run again.
                    let ended = match report.question(QuestionId::Q6).and_then(|q| q.best) {
                        Some(Answer::Class(class)) => report.classes.get(class),
                        _ => None,
                    };
                    let same = |member: &Geometry| {
                        let of = |geo: &Geometry| (geo.binding, geo.extrinsics, geo.turn);
                        of(member) == of(&found.member)
                    };
                    if found.to == under
                        && ended.is_some_and(|class| class.members.iter().any(same))
                    {
                        break;
                    }
                    before = Some(report.clone());
                    under = found.to;
                    groups = self.groups(&survivors, &under, turn, nadir)?;
                    place(&mut groups);
                    lead = groups
                        .iter()
                        .position(|group| group.members.iter().any(same))
                        .unwrap_or(0);
                    may = fresh;
                }
                Next::Lead(other) => {
                    lead = other;
                    may.releads = may.releads.saturating_sub(1);
                }
                Next::Under(to, best) => {
                    let kept = to.put(&groups[best].members[0]);
                    under = to;
                    groups = self.groups(&survivors, &under, turn, nadir)?;
                    place(&mut groups);
                    let holds = |group: &Group| group.members.contains(&kept);
                    lead = groups.iter().position(holds).unwrap_or(0);
                    may = May {
                        releads: self.knobs.releads,
                        switches: may.switches.saturating_sub(1),
                    };
                }
            }
        }
        Ok(())
    }

    /// The quarter turn under which `geo`'s rig holds `down`, the nadir
    /// in the frame of the lens of track 0, nearest its own −Y.
    fn upright_of(&self, geo: &Geometry, down: DVec3) -> Result<QuarterTurn, RigError> {
        let mut best = (f64::NEG_INFINITY, geo.upright);
        for turn in QuarterTurn::all() {
            let rig = self.build(&Geometry {
                upright: turn,
                ..geo.clone()
            })?;
            let below = (track_0(&rig).lens_from_rig.inverse() * down).dot(DVec3::NEG_Y);
            if below > best.0 {
                best = (below, turn);
            }
        }
        Ok(best.1)
    }

    /// Stage G's `survivors`, best first, as groups under the readings
    /// `under`, each member with the quarter turn that puts the picture
    /// upright: the one that holds `nadir` below its own rig
    /// ([`Run::upright_of`]), or `turn` where no nadir is given. A
    /// survivor joins the first group of its binding whose predicted
    /// relative rotation lies within the class's floor of its own, and a
    /// group's rig is its simplest member's. A survivor that builds no
    /// rig under the readings is left out, and the first one's refusal
    /// is the error where none builds.
    fn groups(
        &self,
        survivors: &[Geometry],
        under: &Under,
        turn: QuarterTurn,
        nadir: Option<DVec3>,
    ) -> Result<Vec<Group>, RigError> {
        let mut grouped: Vec<(DQuat, Vec<Geometry>)> = Vec::new();
        let mut refused = None;
        for survivor in survivors {
            let put = under.put(survivor);
            let upright = match nadir {
                Some(down) => self.upright_of(&put, down),
                None => Ok(turn),
            };
            let built = upright.and_then(|upright| {
                let geo = Geometry { upright, ..put };
                Ok((self.build(&geo)?, geo))
            });
            let (relative, geo) = match built {
                Ok((rig, geo)) => (judge::relative(&rig), geo),
                Err(refusal) => {
                    refused.get_or_insert(refusal);
                    continue;
                }
            };
            let place = grouped.iter().position(|(at, members)| {
                members[0].binding == geo.binding
                    && judge::apart_deg(relative, *at) <= self.knobs.class_floor_deg
            });
            match place {
                // Given twice, or apart only in what `under` holds.
                Some(place) if grouped[place].1.contains(&geo) => {}
                Some(place) => grouped[place].1.push(geo),
                None => grouped.push((relative, vec![geo])),
            }
        }
        if let (true, Some(refusal)) = (grouped.is_empty(), refused) {
            return Err(refusal);
        }
        grouped
            .into_iter()
            .map(|(_, mut members)| {
                members.sort_by_key(simplicity);
                let rig = self.build(&members[0])?;
                Ok(Group {
                    members,
                    rig,
                    down: DVec3::NEG_Y,
                })
            })
            .collect()
    }
}

/// The readings stage J asks after with the class fixed, which every
/// candidate of a pass is built under: the base's to begin with, and
/// after that the ones stage J tells from them ([`judge::told`]).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Under {
    v6: V6Reading,
    generation: Generation,
    tz: TranslationConv,
}

impl Under {
    fn of(geo: &Geometry) -> Under {
        Under {
            v6: geo.v6,
            generation: geo.generation,
            tz: geo.tz,
        }
    }

    /// `geo` read under these.
    fn put(&self, geo: &Geometry) -> Geometry {
        Geometry {
            v6: self.v6,
            generation: self.generation,
            tz: self.tz,
            ..geo.clone()
        }
    }
}

/// How many classes [`Run::seek`] tries with each reading, of each
/// binding, in the open: those nearest the rotation stage F finds.
const SEEK_CLASSES: usize = 6;

/// How many rolls [`Run::seek`] tries the groups of, of each binding,
/// on a clip with sectors: those nearest the roll stage F finds.
const SEEK_ROLLS: usize = 2;

/// The most groups [`Run::seek`] tries of each binding: two rolls of
/// the whole space hold about 40.
const SEEK_GROUPS: usize = 64;

/// What [`Run::seek`] found: a group's first member under the readings
/// it fits best with, and its residual there, in px at 3840².
#[derive(Debug, Clone)]
struct Sought {
    px: f64,
    to: Under,
    member: Geometry,
}

/// How many times [`again`] predicts a candidate's field anew.
const AGAIN: usize = 2;

/// What takes a turn of `led`'s block 1 about `led`'s axes to the same
/// turn of `rig`'s block 1 about `rig`'s own: both are one turn in the
/// frame of the lens, which the two rigs' axes may hold differently (a
/// twin's lie a quarter or a half turn about Z from its twin's).
fn own_turn(led: &Rig, rig: &Rig) -> DQuat {
    rig.lenses[1].lens_from_rig.inverse() * led.lenses[1].lens_from_rig
}

/// `rig`'s fit from `start` on `fit`'s Jacobian ([`Fit::with`] and
/// [`Fit::solve_linear`]), with its field predicted again where the
/// steps ended, as long as they turned its block 1 more than
/// [`REUNWRAP_DEG`] and at most [`AGAIN`] times. Steps on a Jacobian
/// hold to the first order, and a clip that leaves the tilts open may
/// take a candidate a degree along them, where the field they give is
/// half a pixel from the candidate's own: enough to rank a reading that
/// fits under one that doesn't.
///
/// `turn` is [`own_turn`] from `fit`'s candidate to `rig`, in which the
/// steps, which are the Jacobian's, are read as turns of `rig`'s own
/// block 1; `None` for a candidate whose block 1 is the other lens,
/// which keeps to one predict.
fn again(
    fit: &Fit<'_>,
    rig: &Rig,
    scene: Scene,
    free: &[usize],
    start: &Point,
    turn: Option<DQuat>,
    meter: &Meter,
) -> Solved {
    let mut from = *start;
    let mut solved = fit
        .with_own_slope(rig, scene, free, &from, meter)
        .solve_linear(&from, meter);
    let Some(turn) = turn else {
        return solved;
    };
    for _ in 0..AGAIN {
        let stepped = DVec3::new(
            solved.at[RX] - from[RX],
            solved.at[RY] - from[RY],
            solved.at[RZ] - from[RZ],
        );
        // A step that is NaN has nowhere to predict again.
        if stepped.length().is_nan() || stepped.length() <= REUNWRAP_DEG {
            break;
        }
        let own = turn * stepped;
        let mut next = solved.at;
        (next[RX], next[RY], next[RZ]) = (from[RX] + own.x, from[RY] + own.y, from[RZ] + own.z);
        from = next;
        solved = fit
            .with_own_slope(rig, scene, free, &from, meter)
            .solve_linear(&from, meter);
    }
    solved
}

/// What a pass of stages F and J may still ask of the driver.
#[derive(Debug, Clone, Copy)]
struct May {
    /// How many more times another group may be asked to lead.
    releads: usize,
    /// How many more times the readings may change.
    switches: usize,
}

/// What a pass of stages F and J asks of the driver.
enum Next {
    /// Nothing: the report is written.
    Done,
    /// The pass again with this group leading, its strips unwrapped
    /// under its own rig.
    Lead(usize),
    /// The pass again with every candidate under these readings, which
    /// stage J tells from the pass's own, and the group that holds this
    /// pass's best group's first member leading.
    Under(Under, usize),
}

/// What a clip's kind frees in stage F, and what it takes its scene
/// to be.
struct Shape {
    /// A q for each sector: [`Kind::Wall`] and [`Kind::Turn`].
    sectors: bool,
    open: bool,
    /// The ground is modelled.
    ground: bool,
    /// Stage F's free numbers, and those with the ground's height, which
    /// is freed as a check where the tripod's is given.
    free: Vec<usize>,
    all: Vec<usize>,
}

impl Shape {
    fn of(opts: &FitOptions) -> Shape {
        let open = opts.kind == Kind::Open;
        let ground = open && opts.ground;
        let mut free = vec![RX, RY, RZ];
        if open {
            free.push(SCALE);
        }
        free.extend([CX, CY]);
        if ground && opts.tripod_height_m.is_none() {
            free.push(INV_H);
        }
        let mut all = free.clone();
        if ground && !all.contains(&INV_H) {
            all.push(INV_H);
        }
        Shape {
            sectors: matches!(opts.kind, Kind::Wall | Kind::Turn),
            open,
            ground,
            free,
            all,
        }
    }

    /// The ground's height where stage F frees it, no tripod's being
    /// given: every fit that judges a candidate frees it as well, as
    /// each sector's q is profiled out in each (8.4's stage J frees "the
    /// scale and q as above"). A height held at another group's fit
    /// would judge a candidate over a ground its own rig doesn't put
    /// there: the planted class, held at the height a leader of the
    /// other binding found, leaves 0.34 px where it leaves 0.04 px when
    /// it leads.
    fn height(&self, knobs: &Knobs) -> Option<usize> {
        (self.free.contains(&INV_H) && !knobs.held_height).then_some(INV_H)
    }

    /// The scene of a candidate whose rig holds the nadir at `down`.
    fn scene(&self, down: DVec3) -> Scene {
        if self.sectors {
            Scene::Sectors
        } else if self.ground {
            Scene::Ground { down }
        } else {
            Scene::Far
        }
    }
}

/// Stage F's fit of the leading group, with the strips it read.
struct Fitted<'a> {
    rest: &'a Rest,
    groups: &'a [Group],
    lead: usize,
    may: May,
    shape: &'a Shape,
    full: &'a Fit<'a>,
    frames: &'a [Vec<Measured>],
    first: Solved,
}

/// The 1/h a ground of no stated height starts from, in m⁻¹.
const START_INV_H: f64 = 0.5;

impl Run<'_> {
    /// The bins of `frames` more than 30° from `down`.
    fn off_nadir(frames: &[Vec<Measured>], down: DVec3) -> Vec<bool> {
        frames.first().map_or_else(Vec::new, |bins| {
            bins.iter()
                .map(|m| judge::off_nadir(m.bin.phi_deg, down))
                .collect()
        })
    }

    /// Stage F on `groups[lead]`'s strips and what follows from it,
    /// into `report`, or what the pass asks of the driver instead, as
    /// far as `may` lets it.
    fn fine(
        &self,
        report: &mut FitReport,
        rest: &Rest,
        groups: &[Group],
        lead: usize,
        may: May,
    ) -> Result<Next, FitError> {
        self.led(rest, groups, lead, may, &mut |fitted| {
            self.judge(report, fitted)
        })
    }

    /// Stage F on `groups[lead]`'s strips, unwrapped again where the
    /// fit moved past [`fine::REUNWRAP_DEG`], and what `then` makes of
    /// it.
    fn led<T>(
        &self,
        rest: &Rest,
        groups: &[Group],
        lead: usize,
        may: May,
        then: &mut dyn FnMut(Fitted<'_>) -> Result<T, FitError>,
    ) -> Result<T, FitError> {
        let opts = self.opts;
        let slot = self.slot_per_canvas();
        let shape = Shape::of(opts);
        let group = &groups[lead];
        // Unwrapping again at every step is the control of stepping on
        // predicted fields.
        let (radius, steps, rounds) = if opts.test.unwrap_every_step {
            (1e-4, 1, 8)
        } else {
            (REUNWRAP_DEG, MAX_STEPS, 2)
        };
        let mut start: Point = [0.0; 7];
        start[INV_H] = opts.tripod_height_m.map_or(START_INV_H, |h| 1.0 / h);
        let mut under = group.rig;
        let mut round = 0;
        loop {
            let frames = self.measure(rest, &under)?;
            let keep = Run::off_nadir(&frames, group.down);
            let data = Data::new(&frames, &rest.sets, rest.n_sets, &keep, opts);
            let model = Model {
                under: &under,
                truth: &group.rig,
                spec: &opts.spec,
                scene: shape.scene(group.down),
                slot_per_canvas: slot,
            };
            let full = Fit::new(model, &data, opts, &shape.all, &start, self.meter);
            let first = full
                .with(&group.rig, model.scene, &shape.free, &start, self.meter)
                .solve(&start, steps, self.meter);
            if first.moved_deg > radius && round < rounds {
                round += 1;
                start = first.at;
                under = moved(&group.rig, &start, slot);
                continue;
            }
            let fitted = Fitted {
                rest,
                groups,
                lead,
                may,
                shape: &shape,
                full: &full,
                frames: &frames,
                first,
            };
            return then(fitted);
        }
    }

    /// The class and the readings by a search that needs neither to
    /// begin with, for passes that ended on a class that doesn't fit.
    ///
    /// Stage F frees both centres, which take up most of what a wrong
    /// V6 reading or a misread translation leaves, so the roll it finds
    /// is nearly the camera's whatever the readings; and a lead of
    /// either binding finds one, the centres taking up the other lens.
    /// So for each binding, stage F runs on stage G's best group of it,
    /// and the classes whose predicted rotations lie nearest the one it
    /// finds are each tried, centres held, under every reading
    /// ([`Run::sought`]). What is returned is the group and the readings
    /// with the least residual of all; `None` where no candidate could
    /// be tried.
    fn seek(
        &self,
        rest: &Rest,
        groups: &[Group],
        under: &Under,
    ) -> Result<Option<Sought>, FitError> {
        let none = May {
            releads: 0,
            switches: 0,
        };
        let mut found: Option<Sought> = None;
        for binding in Binding::all() {
            let Some(lead) = groups.iter().position(|g| g.members[0].binding == binding) else {
                continue;
            };
            let one = self.led(rest, groups, lead, none, &mut |fitted| {
                Ok(self.sought(fitted, under))
            })?;
            if let Some(one) = one
                && found.as_ref().is_none_or(|best| one.px < best.px)
            {
                found = Some(one);
            }
        }
        Ok(found)
    }

    /// [`Run::seek`]'s part on one lead's strips: the groups of the
    /// lead's binding nearest stage F's rotation, each tried under each
    /// V6 reading, V3 where the calibration holds it, and on a clip with
    /// sectors each reading of the translation.
    ///
    /// In the open the rotation is determined, and the nearest
    /// [`SEEK_CLASSES`] groups are tried. Where q is free in each sector
    /// the roll alone is, and every group of the nearest [`SEEK_ROLLS`]
    /// rolls is tried, whatever its tilt, up to [`SEEK_GROUPS`]: beside a
    /// wall two groups a tilt apart are not one candidate with its
    /// tilts open, since each holds the lenses' centres another way
    /// about its lens 0 (half a degree is half a pixel along the seam at
    /// 1.5 m).
    ///
    /// A candidate is read where it stands: its centres and the whole
    /// of its predicted rotation held, by one predict of its own field
    /// on the lead's strips, with each sector's q profiled and in the
    /// open the scale stepped. Nothing of the rotation is free, the
    /// tilts beside a wall included: the lead's strips may lie degrees
    /// and tens of pixels of centre from the camera, where a step on
    /// its Jacobian is a tenth of a pixel out for a tenth of a degree,
    /// and the candidate that is the camera's needs none. What its
    /// field leaves is then its own residual, and the stages that
    /// follow fit whatever is found on strips of its own.
    fn sought(&self, on: Fitted<'_>, under: &Under) -> Option<Sought> {
        let Fitted {
            groups,
            lead,
            shape,
            full,
            first,
            ..
        } = on;
        let meter = self.meter;
        let led = &groups[lead];
        let binding = led.members[0].binding;
        let floor = self.knobs.class_floor_deg;
        let offsets: Vec<DVec3> = groups
            .iter()
            .map(|g| judge::offset_deg(&led.rig, judge::relative(&g.rig)))
            .collect();
        let fitted = DVec3::new(first.at[RX], first.at[RY], first.at[RZ]);
        let determined: &[usize] = if shape.sectors { &[RZ] } else { &[RX, RY, RZ] };
        let apart = |a: DVec3, b: DVec3| {
            let square = |axis: &usize| (a[*axis] - b[*axis]).powi(2);
            determined.iter().map(square).sum::<f64>().sqrt()
        };
        let mut order: Vec<usize> = (0..groups.len())
            .filter(|g| groups[*g].members[0].binding == binding)
            .collect();
        order.sort_by(|a, b| apart(offsets[*a], fitted).total_cmp(&apart(offsets[*b], fitted)));
        // The groups of the nearest determined rotations: `heads` holds
        // the first group of each.
        let rotations = if shape.sectors {
            SEEK_ROLLS
        } else {
            SEEK_CLASSES
        };
        let (mut heads, mut tried): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        for g in order {
            if tried.len() == SEEK_GROUPS {
                break;
            }
            if heads.iter().all(|h| apart(offsets[g], offsets[*h]) > floor) {
                if heads.len() == rotations {
                    break;
                }
                heads.push(g);
            }
            tried.push(g);
        }

        let cal = &self.input.calibration;
        let mut readings: Vec<(Generation, V6Reading)> = Vec::new();
        if self.knobs.readings {
            if cal.v3.is_some() {
                readings.push((Generation::V3, under.v6));
            }
            if cal.v6.is_some() {
                readings.extend(V6Reading::all().map(|v6| (Generation::V6, v6)));
            }
        }
        if !readings.contains(&(under.generation, under.v6)) {
            readings.push((under.generation, under.v6));
        }
        let translations: Vec<TranslationConv> = if shape.sectors {
            TranslationConv::all().collect()
        } else {
            vec![under.tz]
        };
        let free: Vec<usize> = shape
            .open
            .then_some(SCALE)
            .into_iter()
            .chain(shape.height(self.knobs))
            .collect();
        let mut zero: Point = [0.0; 7];
        zero[INV_H] = first.at[INV_H];

        // Each group under each translation, with its rig under each
        // reading: the rigs are built here, and only the predicts run
        // side by side.
        struct Job {
            scene: Scene,
            readings: Vec<(Under, Rig)>,
            member: Geometry,
        }
        let mut jobs: Vec<Job> = Vec::new();
        for &g in &tried {
            let group = &groups[g];
            for &tz in &translations {
                let member = Geometry {
                    tz,
                    ..group.members[0].clone()
                };
                let readings: Vec<(Under, Rig)> = readings
                    .iter()
                    .filter_map(|&(generation, v6)| {
                        let geo = Geometry {
                            generation,
                            v6,
                            ..member.clone()
                        };
                        let to = Under { v6, generation, tz };
                        Some((to, self.build(&geo).ok()?))
                    })
                    .collect();
                if readings.is_empty() {
                    continue;
                }
                jobs.push(Job {
                    scene: shape.scene(group.down),
                    readings,
                    member,
                });
            }
        }
        let reach = first.stats.bins;
        let (free, zero) = (&free, &zero);
        let tried = |job: &Job| -> Option<(f64, Under)> {
            let mut least: Option<(f64, Under)> = None;
            for (to, rig) in &job.readings {
                let solved = full
                    .with_own_slope(rig, job.scene, free, zero, meter)
                    .solve_linear(zero, meter);
                let px = solved.stats.median_px;
                if solved.stats.bins * 2 >= reach
                    && px.is_finite()
                    && least.as_ref().is_none_or(|(best, _)| px < *best)
                {
                    least = Some((px, *to));
                }
            }
            least
        };
        // As many at once as the machine has threads for.
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let mut found: Vec<Option<(f64, Under)>> = Vec::with_capacity(jobs.len());
        for some in jobs.chunks(threads.max(1)) {
            found.extend(std::thread::scope(|s| {
                let spawned: Vec<_> = some.iter().map(|job| s.spawn(move || tried(job))).collect();
                spawned
                    .into_iter()
                    .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                    .collect::<Vec<_>>()
            }));
        }
        jobs.iter()
            .zip(found)
            .filter_map(|(job, found)| {
                let (px, to) = found?;
                Some(Sought {
                    px,
                    to,
                    member: to.put(&job.member),
                })
            })
            .min_by(|a, b| a.px.total_cmp(&b.px))
    }

    /// Each group's residual with its predicted rotation held, stage F
    /// from the group with the least, stage J's fit, the classes, each
    /// convention's other values and the questions, into `report`.
    ///
    /// A best group that doesn't lead is asked to lead, so that its
    /// strips are unwrapped under its own rig. Where it may not be, it
    /// is fitted on the leader's strips with a Jacobian of its own
    /// ([`Fit::own`]): the leader's is the change of a field for a turn
    /// of the leader's block 1 about the leader's axes, which another
    /// group's rig needn't share.
    fn judge(&self, report: &mut FitReport, on: Fitted<'_>) -> Result<Next, FitError> {
        let (input, opts, meter) = (self.input, self.opts, self.meter);
        let Fitted {
            rest,
            groups,
            lead,
            may,
            shape,
            full,
            frames,
            first,
        } = on;
        let slot = self.slot_per_canvas();
        let test = &opts.test;
        let mut zero: Point = [0.0; 7];
        zero[INV_H] = first.at[INV_H];
        let scale = shape.open.then_some(SCALE);
        let height = shape.height(self.knobs);

        // Each group's residual with its predicted rotation held and
        // `axes` of it free, with the scale and the ground's height where
        // stage F frees them, on predicted fields of the leading group's
        // strips; on its own strips where its prediction lies past
        // their search, which the flag says.
        let held = |axes: &[usize]| -> Result<Vec<(Solved, bool)>, FitError> {
            let free: Vec<usize> = axes.iter().copied().chain(scale).chain(height).collect();
            let near: Vec<Solved> = groups
                .iter()
                .map(|g| {
                    full.with(&g.rig, shape.scene(g.down), &free, &zero, meter)
                        .solve_linear(&zero, meter)
                })
                .collect();
            let reach = near[lead].stats.bins;
            near.into_iter()
                .zip(groups)
                .map(|(solved, g)| {
                    if solved.stats.bins * 2 >= reach {
                        return Ok((solved, false));
                    }
                    let frames = self.measure(rest, &g.rig)?;
                    let keep = Run::off_nadir(&frames, g.down);
                    let data = Data::new(&frames, &rest.sets, rest.n_sets, &keep, opts);
                    let model = Model {
                        under: &g.rig,
                        truth: &g.rig,
                        spec: &opts.spec,
                        scene: shape.scene(g.down),
                        slot_per_canvas: slot,
                    };
                    let own = Fit::new(model, &data, opts, &free, &zero, meter);
                    Ok((own.solve(&zero, MAX_STEPS, meter), true))
                })
                .collect()
        };
        let least = |helds: &[(Solved, bool)], far: bool| {
            (0..helds.len())
                .filter(|g| far || !helds[*g].1)
                .min_by(|a, b| {
                    let px = |g: &usize| judge::or_last(helds[*g].0.stats.median_px);
                    px(a).total_cmp(&px(b))
                })
                .unwrap_or(lead)
        };
        let mut axes: Vec<usize> = if shape.sectors {
            vec![RX, RY]
        } else {
            Vec::new()
        };
        let mut helds = held(&axes)?;
        let mut best = least(&helds, true);
        if best != lead {
            // A group past the search has its residual from its own
            // strips, and can't be fitted on these.
            let far = helds[best].1;
            if may.releads > 0 && (far || !self.knobs.lead_jacobian) {
                return Ok(Next::Lead(best));
            }
            if far {
                best = least(&helds, false);
            }
        }

        // Stage F, from the best group: the leader's fit, or one with a
        // Jacobian of its own on the leader's strips.
        let group = &groups[best];
        let binding = group.members[0].binding;
        let down_in = |rig: &Rig| {
            track_0(rig).lens_from_rig.inverse() * (track_0(&group.rig).lens_from_rig * group.down)
        };
        let scene = shape.scene(group.down);
        let own;
        let (fit, fine): (&Fit<'_>, Solved) = if best == lead {
            (full, first)
        } else {
            let fit = if self.knobs.lead_jacobian {
                full
            } else {
                own = full.own(&group.rig, scene, &zero, meter);
                &own
            };
            let fine = fit
                .with(&group.rig, scene, &shape.free, &zero, meter)
                .solve(&zero, MAX_STEPS, meter);
            (fit, fine)
        };

        // The directions the clip leaves undetermined: both tilts where
        // q is free in each sector, and any whose σ exceeds the spacing
        // of the groups' predictions along it.
        let offsets: Vec<DVec3> = groups
            .iter()
            .map(|g| judge::offset_deg(&group.rig, judge::relative(&g.rig)))
            .collect();
        let spacing = |axis: usize| {
            offsets
                .iter()
                .zip(groups)
                .filter(|(_, g)| g.members[0].binding == binding)
                .map(|(offset, _)| offset[axis].abs())
                .filter(|apart| *apart > self.knobs.class_floor_deg)
                .fold(f64::INFINITY, f64::min)
        };
        let undetermined: Vec<usize> = [RX, RY, RZ]
            .into_iter()
            .filter(|&axis| (shape.sectors && axis != RZ) || fine.sigma(axis) > spacing(axis))
            .collect();
        if undetermined != axes {
            axes.clone_from(&undetermined);
            helds = held(&axes)?;
        }
        let determined: Vec<usize> = [RX, RY, RZ]
            .into_iter()
            .filter(|axis| !undetermined.contains(axis))
            .collect();

        // Stage J: the centres held, the rotation free, from the
        // rotation and the scale stage F found, and from the height it
        // found for the best group, which is the leader's only where the
        // best group leads; the height free where stage F frees it, as
        // in every fit that judges a candidate here.
        let free_j: Vec<usize> = [RX, RY, RZ]
            .into_iter()
            .chain(scale)
            .chain(height)
            .collect();
        let mut from = zero;
        from[INV_H] = fine.at[INV_H];
        for &id in &free_j {
            from[id] = fine.at[id];
        }
        let judged = fit
            .with(&group.rig, scene, &free_j, &from, meter)
            .solve(&from, MAX_STEPS, meter);
        // Each direction the clip determines is held to its own
        // tolerance (8.4): 3σ of stage J's fit along it, and never under
        // the class's floor.
        let mut tolerances = [f64::NAN; 3];
        for &axis in &determined {
            tolerances[axis] = (3.0 * judged.sigma(axis)).max(self.knobs.class_floor_deg);
        }
        let tolerance = determined
            .iter()
            .map(|&axis| tolerances[axis])
            .fold(self.knobs.class_floor_deg, f64::max);
        let held_to = |axis: usize| {
            if self.knobs.one_tolerance {
                tolerance
            } else {
                tolerances[axis]
            }
        };
        let fitted = DVec3::new(judged.at[RX], judged.at[RY], judged.at[RZ]);
        let close = |a: DVec3, b: DVec3| {
            (a - b).length() <= judge::GROSS_APART_DEG
                && determined
                    .iter()
                    .all(|&axis| (a[axis] - b[axis]).abs() <= held_to(axis))
        };

        // The equivalence classes, the least residual first.
        let px = |g: usize| judge::or_last(helds[g].0.stats.median_px);
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by(|a, b| px(*a).total_cmp(&px(*b)));
        let mut classes: Vec<Vec<usize>> = Vec::new();
        for g in order {
            let place = classes.iter().position(|class| {
                groups[class[0]].members[0].binding == groups[g].members[0].binding
                    && close(offsets[g], offsets[class[0]])
            });
            match place {
                Some(place) => classes[place].push(g),
                None => classes.push(vec![g]),
            }
        }
        let set_px = |g: usize| &helds[g].0.stats.set_px;
        report.classes = classes
            .iter()
            .map(|class| {
                let head = class[0];
                let mut members: Vec<(&Geometry, usize)> = class
                    .iter()
                    .flat_map(|&g| groups[g].members.iter().map(move |m| (m, g)))
                    .collect();
                members.sort_by_key(|(member, _)| simplicity(member));
                let wins = (0..rest.n_sets)
                    .filter(|&s| {
                        let mine = set_px(head)[s];
                        let beaten = |theirs: f64| theirs.is_nan() || theirs > mine;
                        mine.is_finite()
                            && classes
                                .iter()
                                .all(|other| other[0] == head || beaten(set_px(other[0])[s]))
                    })
                    .count();
                Class {
                    relative_deg: judge::axis_angle_deg(judge::relative(&groups[members[0].1].rig))
                        .to_array(),
                    members: members
                        .iter()
                        .map(|(member, _)| (*member).clone())
                        .collect(),
                    residual_px: helds[head].0.stats.median_px,
                    set_residuals_px: set_px(head).clone(),
                    wins,
                }
            })
            .collect();
        let class = classes.iter().position(|class| {
            class
                .iter()
                .any(|&g| groups[g].members[0].binding == binding && close(offsets[g], fitted))
        });
        let (extrinsics, fitted_under) = match class {
            Some(class) => (report.classes[class].members[0].extrinsics, None),
            None => {
                // The measured rotation, with the class's own tilt where
                // the clip determines none.
                let mut at: Point = [0.0; 7];
                for &axis in &determined {
                    at[axis] = judged.at[axis];
                }
                let rig = moved(&group.rig, &at, slot);
                let [lens_0, lens_1] = &rig.lenses;
                let extrinsics = Extrinsics::Fitted {
                    relative: judge::relative(&rig),
                    translation_m: lens_0.lens_from_rig * (lens_1.centre_m - lens_0.centre_m),
                };
                // The rotation is between the blocks of the group it was
                // measured on, so the entry is read under that group's
                // binding; and the rig the extrinsics build keeps no
                // stored angles, so the quarter turn that holds the
                // nadir below it is its own, not its member's.
                let geo = Geometry {
                    extrinsics,
                    status: Status::Fitted,
                    ..group.members[0].clone()
                };
                let upright = match opts.upright {
                    Upright::Rule => {
                        self.upright_of(&geo, track_0(&group.rig).lens_from_rig * group.down)?
                    }
                    Upright::Given(_) => geo.upright,
                };
                (extrinsics, Some(Geometry { upright, ..geo }))
            }
        };

        // Each convention's other values, the best group's own among
        // them, by stage J's fit on the same strips. Another reading of
        // the best group's own rig starts where stage J's fit of the
        // group ended, as the group's own does, and from the group's
        // prediction as well where the two lie apart, and keeps the fit
        // that leaves less: on a clip that leaves the tilts open the
        // group's own fit may end a degree or two from its prediction,
        // the loss has more than one minimum that far apart, and the
        // reading that is the camera's fits at one of the two. The
        // other binding's block 1 is the other track's lens, which that
        // turn isn't one of, so it starts from its own prediction.
        let rep = &group.members[0];
        let mut ended = zero;
        ended[INV_H] = judged.at[INV_H];
        for &id in &free_j {
            ended[id] = judged.at[id];
        }
        // An answer whose fit reads fewer than half the bins the strips
        // inform lies past their search and has no residual: what it
        // leaves on the few it reads is no measure of it, and it ranks
        // last.
        let reach = fit.bins();
        let read = |mut solved: Solved| {
            if !test.past_free && solved.stats.bins * 2 < reach {
                solved.stats = solved.stats.unread();
            }
            solved
        };
        let other = |geo: Geometry| -> Option<Solved> {
            let rig = self.build(&geo).ok()?;
            Some(if rig == group.rig {
                read(judged.clone())
            } else {
                let scene = shape.scene(down_in(&rig));
                let again = |start: &Point, turn: Option<DQuat>| {
                    read(again(fit, &rig, scene, &free_j, start, turn, meter))
                };
                if geo.binding != rep.binding {
                    return Some(again(&zero, None));
                }
                let turn = Some(own_turn(&group.rig, &rig));
                let from_end = again(&ended, turn);
                let tilted = (ended[RX].hypot(ended[RY])).hypot(ended[RZ]) > REUNWRAP_DEG;
                if !tilted {
                    return Some(from_end);
                }
                let from_zero = again(&zero, turn);
                let px = |solved: &Solved| judge::or_last(solved.stats.median_px);
                if px(&from_zero) < px(&from_end) {
                    from_zero
                } else {
                    from_end
                }
            })
        };
        let ranked = |answer: Answer, solved: &Solved| judge::Ranked {
            answer,
            px: solved.stats.median_px,
            set_px: solved.stats.set_px.clone(),
        };
        let allowance = test.allowance_deg.unwrap_or_else(|| {
            judge::allowance_by(
                opts.kind,
                opts.depths.as_ref(),
                &group.rig,
                &opts.spec,
                meter,
            )
        });
        let sigma_px = judged.stats.sigma_px();
        let mut questions: Vec<Question> = Vec::new();
        let gross = report.gross.as_ref();
        questions.push(judge::ruled(
            QuestionId::Gross,
            gross.is_some_and(|gross| gross.best_ncc >= judge::GROSS_NCC),
            test,
        ));

        let bindings: Vec<judge::Ranked> = Binding::all()
            .filter_map(|binding| {
                let solved = other(Geometry {
                    binding,
                    ..rep.clone()
                })?;
                Some(ranked(Answer::Binding(binding), &solved))
            })
            .collect();
        questions.extend(judge::question(
            QuestionId::Q2b,
            &bindings,
            sigma_px,
            allowance,
            true,
            test,
        ));

        let in_class: Vec<judge::Ranked> = classes
            .iter()
            .enumerate()
            .map(|(i, class)| ranked(Answer::Class(i), &helds[class[0]].0))
            .collect();
        // What Q6's own row asks beside the rule is read off the whole
        // report, below.
        let class_sigma_px = helds[classes[0][0]].0.stats.sigma_px();
        questions.extend(judge::question(
            QuestionId::Q6,
            &in_class,
            class_sigma_px,
            allowance,
            true,
            test,
        ));

        // V3, and each V6 reading: all 21 unless a test asks for the
        // geometry's own alone.
        let cal = &input.calibration;
        let mut rows: Vec<(Reading, Solved)> = Vec::new();
        if cal.v3.is_some()
            && (cal.v6.is_none() || self.knobs.readings || rep.generation == Generation::V3)
        {
            let v3 = other(Geometry {
                generation: Generation::V3,
                ..rep.clone()
            });
            rows.extend(v3.map(|solved| (Reading::V3, solved)));
        }
        if cal.v6.is_some() {
            for v6 in V6Reading::all() {
                let own = rep.generation == Generation::V6 && rep.v6 == v6;
                if own || self.knobs.readings {
                    let solved = other(Geometry {
                        generation: Generation::V6,
                        v6,
                        ..rep.clone()
                    });
                    rows.extend(solved.map(|solved| (Reading::V6(v6), solved)));
                }
            }
        }
        let own_reading = match rep.generation {
            Generation::V3 => Reading::V3,
            Generation::V6 => Reading::V6(rep.v6),
        };
        if self.knobs.readings {
            // Q5 reads the along-seam part where the tilts are open.
            let readings: Vec<judge::Ranked> = rows
                .iter()
                .filter_map(|(reading, solved)| match reading {
                    Reading::V6(v6) if shape.sectors => Some(judge::Ranked {
                        answer: Answer::Reading(*v6),
                        px: solved.stats.along_px,
                        set_px: solved.stats.set_along_px.clone(),
                    }),
                    Reading::V6(v6) => Some(ranked(Answer::Reading(*v6), solved)),
                    Reading::V3 => None,
                })
                .collect();
            if readings.len() > 1 {
                questions.extend(judge::question(
                    QuestionId::Q5,
                    &readings,
                    sigma_px,
                    allowance,
                    true,
                    test,
                ));
            }
        }
        if cal.v3.is_some() && cal.v6.is_some() {
            let generations: Vec<judge::Ranked> = Generation::all()
                .filter_map(|generation| {
                    let solved = other(Geometry {
                        generation,
                        ..rep.clone()
                    })?;
                    Some(ranked(Answer::Generation(generation), &solved))
                })
                .collect();
            questions.extend(judge::question(
                QuestionId::V3V6,
                &generations,
                sigma_px,
                allowance,
                true,
                test,
            ));
        }

        // The translation's two readings, and the sectors' q under the
        // one that fits best.
        let mut depth_q = fine.q;
        if matches!(rep.extrinsics, Extrinsics::Stored(_)) {
            let readings: Vec<(TranslationConv, Solved)> = TranslationConv::all()
                .filter_map(|tz| Some((tz, other(Geometry { tz, ..rep.clone() })?)))
                .collect();
            let answers: Vec<judge::Ranked> = readings
                .iter()
                .map(|(tz, solved)| ranked(Answer::Tz(*tz), solved))
                .collect();
            let asked = judge::question(QuestionId::Tz, &answers, sigma_px, allowance, true, test);
            if let Some(Answer::Tz(best)) = asked.as_ref().and_then(|q| q.best)
                && best != rep.tz
                && let Some((_, solved)) = readings.iter().find(|(tz, _)| *tz == best)
            {
                depth_q = solved.q;
            }
            questions.extend(asked);
        }

        // Stage F's part of the report.
        let param = |id: usize, solved: &Solved, i: usize| {
            let (value, to) = match id {
                SCALE => (1.0 + solved.at[SCALE], 1.0),
                // h is 1/x, and its errors x's over x².
                INV_H => (1.0 / solved.at[INV_H], solved.at[INV_H].powi(-2)),
                _ => (solved.at[id], 1.0),
            };
            Param {
                id: PARAMS[id],
                value,
                se: solved.se[i] * to,
                spread: solved.spread[i] * to,
                sigma: solved.sigma(i) * to,
            }
        };
        let mut params: Vec<Param> = shape
            .free
            .iter()
            .enumerate()
            .map(|(i, &id)| param(id, &fine, i))
            .collect();
        // The height the check found, where it ran.
        let mut checked_m = None;
        if shape.all.len() > shape.free.len() {
            // The height freed as a check.
            let check = fit
                .with(&group.rig, scene, &shape.all, &fine.at, meter)
                .solve(&fine.at, MAX_STEPS, meter);
            let last = shape.all.len() - 1;
            let height = param(INV_H, &check, last);
            checked_m = Some(height.value);
            params.push(height);
        }
        let depth = if shape.sectors {
            SceneDepth::Sectors(depth_q.to_vec())
        } else if shape.ground {
            SceneDepth::Ground {
                h_m: 1.0 / fine.at[INV_H],
                down: group.down,
            }
        } else {
            SceneDepth::Far
        };
        // The sectors' q under each canvas map, with the rotation held
        // where the entry will have it: the class's own tilts, and what
        // stage J measured about an axis the clip determines. With the
        // tilts free a row is read in whatever gauge its fit ended in,
        // since a tilt trades against a cos φ of the q's (8.4), and
        // stage F's free centres leave it a tilt wherever the scale is
        // off; rows in two gauges can't be ranked (the review's F017).
        let mut depths_by_canvas: Vec<CanvasDepth> = Vec::new();
        if shape.sectors {
            let free_d: Vec<usize> = scale.into_iter().collect();
            let mut start = zero;
            for &axis in &determined {
                start[axis] = judged.at[axis];
            }
            let mut seen: Vec<Rig> = Vec::new();
            for canvas in CanvasMap::all() {
                let geo = Geometry {
                    canvas,
                    tz: TranslationConv::AsStored,
                    ..rep.clone()
                };
                let Ok(rig) = self.build(&geo) else { continue };
                if seen.contains(&rig) {
                    continue;
                }
                seen.push(rig);
                let scene = shape.scene(down_in(&rig));
                let turn = Some(own_turn(&group.rig, &rig));
                let solved = again(fit, &rig, scene, &free_d, &start, turn, meter);
                depths_by_canvas.push(CanvasDepth {
                    canvas,
                    depth: SceneDepth::Sectors(solved.q.to_vec()),
                });
            }
        }
        let axis = |id: usize| {
            let mut unit = [0.0; 3];
            unit[id] = 1.0;
            unit
        };

        if shape.open {
            let stats = &fine.stats;
            let usable = stats.side_bins.iter().all(|bins| *bins >= USABLE_BINS)
                && stats
                    .sector_across_deg
                    .iter()
                    .all(|across| across.is_nan() || across.abs() <= judge::OPEN_ALLOWANCE_DEG);
            questions.push(judge::ruled(QuestionId::Usable, usable, test));
            let scale_at = shape.free.iter().position(|id| *id == SCALE);
            let q4 = scale_at.is_some_and(|at| {
                judge::scale_rule(
                    cal,
                    rep.canvas,
                    input.sides[0],
                    (1.0 + fine.at[SCALE], fine.sigma(at)),
                    [RX, RY].map(|tilt| {
                        let n = shape.free.len();
                        fine.covariance[at * n + tilt]
                            / (fine.covariance[at * n + at] * fine.covariance[tilt * n + tilt])
                                .sqrt()
                    }),
                    opts.tripod_height_m
                        .zip(checked_m)
                        .map(|(h, found)| found / h),
                )
            });
            // Q4 names the canvas map its scale reads as, for `verdict`.
            let named = scale_at.map(|at| {
                judge::scale_names(
                    cal,
                    rep.canvas,
                    input.sides[0],
                    (1.0 + fine.at[SCALE], fine.sigma(at)),
                )
            });
            questions.push(Question {
                best: named.map(Answer::Canvas),
                ..judge::ruled(QuestionId::Q4, q4, test)
            });
            questions.push(judge::ruled(
                QuestionId::Floor,
                stats.median_px <= judge::FLOOR_PX,
                test,
            ));
        }
        if let Some(row) = &report.upright {
            questions.push(Question {
                best: row.choice.map(Answer::Upright),
                ..judge::ruled(QuestionId::Upright, row.choice.is_some(), test)
            });
        }
        let place = |id: QuestionId| QuestionId::ALL.iter().position(|other| *other == id);
        questions.sort_by_key(|q| place(q.id));
        report.questions = questions;

        report.refinement = Some(Refinement {
            rotation_deg: [fine.at[RX], fine.at[RY], fine.at[RZ]],
            scale: 1.0 + fine.at[SCALE],
            centre_px: [fine.at[CX], fine.at[CY]],
        });
        report.fine = Some(Fine {
            params,
            covariance: fine.covariance.clone(),
            depth,
            depths_by_canvas,
            sector_across_deg: fine.stats.sector_across_deg.clone(),
            median_residual_px: fine.stats.median_px,
            undetermined: undetermined.iter().map(|id| axis(*id)).collect(),
        });
        let own = rows.iter().position(|(reading, _)| *reading == own_reading);
        if let Some(own) = own {
            rows.swap(0, own);
        }
        report.judge = Some(Judge {
            readings: rows
                .iter()
                .map(|(reading, solved)| ReadingRow {
                    reading: *reading,
                    residual_px: solved.stats.median_px,
                    along_px: solved.stats.along_px,
                    set_residuals_px: solved.stats.set_px.clone(),
                    apart_px: f64::NAN,
                })
                .collect(),
            class,
            extrinsics,
            fitted_under,
            tolerance_deg: tolerance,
            tolerances_deg: tolerances,
        });
        report.gain = Some(gain(frames, &rest.sets, rest.n_sets, full.model.under));

        // The classes, the refinement and the questions are those of
        // the readings the candidates were built under. Where stage J
        // tells another from them, the stages run again under it; where
        // they may not, the class isn't settled.
        if may.switches > 0
            && let Some((v6, generation, tz)) = judge::told(report)
        {
            let to = Under { v6, generation, tz };
            return Ok(Next::Under(to, best));
        }

        // How far each V6 reading's field lies from that of the reading
        // Q5 ranks first, at stage J's rotation, scale and q: what tells
        // the readings apart at the seam, whatever the residuals the
        // footage leaves them.
        let q5_best = report
            .questions
            .iter()
            .find(|q| q.id == QuestionId::Q5)
            .and_then(|q| q.best);
        if let (Some(Answer::Reading(first)), Some(judge)) = (q5_best, report.judge.as_mut()) {
            let rigs: Vec<Option<Rig>> = judge
                .readings
                .iter()
                .map(|row| match row.reading {
                    Reading::V6(v6) => self
                        .build(&Geometry {
                            generation: Generation::V6,
                            v6,
                            ..rep.clone()
                        })
                        .ok(),
                    Reading::V3 => None,
                })
                .collect();
            let fields: Vec<Option<Vec<BinShift>>> = std::thread::scope(|s| {
                let handles: Vec<_> = rigs
                    .iter()
                    .map(|rig| {
                        rig.as_ref().map(|rig| {
                            s.spawn(|| {
                                let turn = own_turn(&group.rig, rig);
                                let own = turn * DVec3::new(ended[RX], ended[RY], ended[RZ]);
                                let mut at = ended;
                                (at[RX], at[RY], at[RZ]) = (own.x, own.y, own.z);
                                let depth = if shape.sectors {
                                    SceneDepth::Sectors(judged.q.to_vec())
                                } else if shape.ground {
                                    SceneDepth::Ground {
                                        h_m: 1.0 / judged.at[INV_H],
                                        down: down_in(rig),
                                    }
                                } else {
                                    SceneDepth::Far
                                };
                                let model = Model {
                                    truth: rig,
                                    ..fit.model
                                };
                                model.field_at(&at, &depth, meter)
                            })
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))))
                    .collect()
            });
            let read = fit.read_bins();
            let best = judge
                .readings
                .iter()
                .position(|row| row.reading == Reading::V6(first));
            if let Some(Some(best)) = best.map(|best| &fields[best]) {
                for (row, field) in judge.readings.iter_mut().zip(&fields) {
                    if let Some(field) = field {
                        row.apart_px = fields_apart_px(field, best, &read, shape.sectors);
                    }
                }
            }
        }
        let stands = judge::class_stands(report);
        if let Some(q6) = report.questions.iter_mut().find(|q| q.id == QuestionId::Q6) {
            q6.settled = q6.settled && (stands || test.settle == Some(true));
        }
        Ok(Next::Done)
    }
}

/// How many of the 18 bins within 45° of a side 8.6's usable take
/// asks for.
const USABLE_BINS: usize = 12;

/// A fit's numbers as a report names them, by their places in a
/// [`Point`].
const PARAMS: [ParamId; 7] = [
    ParamId::RotationX,
    ParamId::RotationY,
    ParamId::RotationZ,
    ParamId::Scale,
    ParamId::CentreX,
    ParamId::CentreY,
    ParamId::Height,
];

/// The gain between the lenses over the frames at rest, measured under
/// `under`: for each channel, the median of the log gains of the bins
/// with information, and its standard deviation over the sets' own
/// medians. A bin's log gain is its strips' block 1 over block 0, and
/// it is taken as track 1's over track 0's: negated where `under`'s
/// block 1 is the lens of track 0, so that the gain's sign doesn't turn
/// with the binding of the group that leads.
fn gain(frames: &[Vec<Measured>], sets: &[usize], n_sets: usize, under: &Rig) -> Gain {
    let sign = if under.lenses[1].track == 0 {
        -1.0
    } else {
        1.0
    };
    let of = |channel: usize, set: Option<usize>| {
        sign * fine::median(
            frames
                .iter()
                .zip(sets)
                .filter(|(_, s)| set.is_none_or(|set| **s == set))
                .flat_map(|(bins, _)| bins.iter())
                .filter(|m| m.bin.informed())
                .map(|m| m.bin.log_gain[channel]),
        )
    };
    Gain {
        log_ratio: [0, 1, 2].map(|channel| of(channel, None)),
        spread: [0, 1, 2].map(|channel| {
            let by_set: Vec<f64> = (0..n_sets).map(|set| of(channel, Some(set))).collect();
            fine::deviation(&by_set)
        }),
    }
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
    /// Every question, in the order of 8.6's table but for Q5, which
    /// comes before Q6 here.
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
/// screen's side, the scale's two bounds, the residual floor and up and
/// down) take their numbers from the report's other parts; such a
/// question has NaN residuals, and `settled` for whether its rule held.
/// Of them the scale and up and down name an answer: the canvas map the
/// fitted scale reads as (`CanvasMap::Fitted` where it reads as none),
/// and the quarter turn the horizon rule chose.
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
    /// spread over the sets of the median bin's residual and the median
    /// over the bins of the standard error of a bin's mean residual, as
    /// far as its rows inform it, of stage J's judged fit (Q6's: of its
    /// best class's head), and never under 0.05 px.
    #[serde(with = "nan")]
    pub sigma_px: f64,
    /// On how many of the sets the best answer wins.
    pub wins: usize,
    /// Of how many sets.
    pub sets: usize,
    /// Whether conditions 1, 2 and 3 of the decisiveness rule hold.
    /// Condition 3 needs two sets at least: one set repeats nothing.
    pub conditions: [bool; 3],
    /// The parallax allowance condition 1 took, in degrees across the
    /// seam ([`allowance`], or the test's own).
    #[serde(with = "nan")]
    pub allowance_deg: f64,
    /// Whether the question is settled on this scene: conditions 1 to 3
    /// for a question the decisiveness rule judges, its own rule for the
    /// others. Q6 asks more: that stage G's ranking halves, that its
    /// best class is the one stage J names ([`Judge::class`]), and that
    /// stage J tells no reading from the one the classes were judged
    /// under.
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
    /// Its members, the simplest first. Each carries the generation,
    /// the V6 reading and the translation's reading the classes were
    /// judged under: the base's, or the ones stage J told from them.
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
    /// division by the weighted residuals' mean square: the residuals'
    /// about each bin's own mean over its frames, so that it measures
    /// the noise and not what the model leaves in every frame alike.
    /// NaN where no bin has a second frame: one frame's residuals can't
    /// be told from the misfit.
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
/// translation read as stored and the rotation held where the entry
/// has it (the class's own tilts, which the q's would otherwise trade
/// against): what ranks A against C on a clip whose depths are stated
/// (the review's F017, [`suspect_scale`]).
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
    /// square ([`Param::se`]), and NaN where that is. A height freed as
    /// a check, the last of `params` where the tripod's is given, has
    /// no row here.
    #[serde(with = "nan")]
    pub covariance: Vec<f64>,
    /// The depth the fit took or found: the ground with its height on
    /// [`Kind::Open`], each sector's q on [`Kind::Wall`] and
    /// [`Kind::Turn`].
    pub depth: SceneDepth,
    /// Where q is free in each sector, the sectors' q under each canvas
    /// map that the calibration tells apart, the rotation held; empty
    /// otherwise.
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
    /// How far this reading's predicted field lies from that of the
    /// reading Q5 ranks first, both at stage J's rotation, scale and q
    /// and under the same unwrap: the root mean square of the two
    /// fields' difference over the bins the fit reads, in px at 3840²,
    /// its along-seam part alone where Q5 reads that. 0 for the reading
    /// Q5 ranks first, and NaN for V3 and where Q5 wasn't asked. Q5's
    /// "not measurable" is for readings whose fields all lie within
    /// σ's floor of it (8.6).
    #[serde(with = "nan")]
    pub apart_px: f64,
}

/// Stage J's part of a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Judge {
    /// V3, where the calibration holds it, and each V6 reading: the
    /// one the classes were judged under first.
    pub readings: Vec<ReadingRow>,
    /// The class whose members predict stage F's rotation, by its place
    /// in [`FitReport::classes`]; `None` where no candidate does.
    #[serde(deserialize_with = "Option::deserialize")]
    pub class: Option<usize>,
    /// The extrinsics that follow: the class's simplest member's, or
    /// `Extrinsics::Fitted` with the measured rotation where no
    /// candidate predicts it.
    pub extrinsics: Extrinsics,
    /// Where no candidate predicts the rotation, the geometry the fitted
    /// extrinsics are read under: the simplest member of the group the
    /// rotation was measured on, which gives the binding between whose
    /// blocks it was measured, with the extrinsics, `Status::Fitted`,
    /// and under the up-and-down rule the quarter turn that holds the
    /// nadir below the rig they build, which keeps no stored angles;
    /// `None` where a class is named.
    #[serde(deserialize_with = "Option::deserialize")]
    pub fitted_under: Option<Geometry>,
    /// The loosest of [`Judge::tolerances_deg`], in degrees; the class's
    /// floor of 0.05° where the clip determines no direction.
    #[serde(with = "nan")]
    pub tolerance_deg: f64,
    /// How near a prediction had to lie about the rig's X, Y and Z, in
    /// degrees, each direction the clip determines on its own: max(0.05°,
    /// 3σ) of stage J's fit along it. NaN about a direction the clip
    /// leaves undetermined, which a class isn't held to.
    #[serde(with = "nan")]
    pub tolerances_deg: [f64; 3],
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
/// B, the natural log of the value of the lens of track 1 over that of
/// the lens of track 0, whichever binding the fit led with.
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
        assert_eq!(value["version"], json!(3));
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
        // Another version is refused, saying both: the one before
        // among them.
        let mut v = value.clone();
        v["version"] = json!(2);
        let e = must_fail(
            "a report of version 2 read as this build's",
            serde_json::from_value::<FitReport>(v),
        );
        assert!(
            e.to_string().contains("report of version 2")
                && e.to_string().contains("reads version 3"),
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
            apart_px: 12.0,
        };
        held(
            &row,
            &[
                "along_px",
                "apart_px",
                "reading",
                "residual_px",
                "set_residuals_px",
            ],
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
                fitted_under: None,
                tolerance_deg: 0.05,
                tolerances_deg: [0.05, f64::NAN, 0.05],
            },
            &[
                "class",
                "extrinsics",
                "fitted_under",
                "readings",
                "tolerance_deg",
                "tolerances_deg",
            ],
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
            ruling: "8.6's rules: V3 or V6 V6. a note".into(),
            fired: vec![fired],
        };
        held(
            &entry,
            &["fired", "geometry", "ruling", "stitchable", "version"],
        );
        // An entry carries the version of the report it was made from,
        // and is refused as a report is: with another version, or none.
        let value = serde_json::to_value(&entry).unwrap();
        assert_eq!(value["version"], json!(3));
        let mut v = value.clone();
        v["version"] = json!(2);
        let e = must_fail(
            "an entry of version 2 read as this build's",
            serde_json::from_value::<Entry>(v),
        );
        assert!(
            e.to_string().contains("entry of version 2")
                && e.to_string().contains("reads version 3"),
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
            past_free: false,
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
                (
                    "past_free",
                    FitTest {
                        past_free: true,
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
