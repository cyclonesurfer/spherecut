//! The built-in geometry table (M3 plan 5.3): for each camera model, the
//! conventions its files leave open, as sphere's [`Geometry`] with its
//! status and evidence, and what else a file's own bytes don't say.
//!
//! The X5's entry is what M3.6's fit on clips 8 and 10 left of plan
//! 3.2's Meanwhile column (8.6; `docs/research/m3/fit-clip8.md`): the
//! gross rule held on both clips and no convention was decisive, so each
//! value is its rule's redirect or the best candidate, provisional until
//! takes 14 and 15 (M3.12). Before the fit its extrinsics were a
//! placeholder, [`EulerConv::PLACEHOLDER`]. A firmware update or a
//! later body needs a row here, not code.

use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Angle, Axis, Binding, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn,
    Sign, Status, TranslationConv, TurnAxis,
};

/// What the table knows of a camera, as [`lookup`] gives it for one
/// file's model and firmware.
///
/// [`Geometry`] owns its evidence, a `String` that `lookup` words for the
/// file it was asked about, so a `Known` is made for each lookup rather
/// than held in a static.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// The model the entry is for, by the table's name for it: `"X5"`,
    /// whose files' field 2 says `"Insta360 X5"`. A model with no entry
    /// gets the X5's, so this is `"X5"` then too, beside the notice.
    pub model: String,
    /// The firmware the entry's evidence covers (`["v1.1.22_build1"]` on
    /// the X5). A file on firmware it doesn't list gets the entry as
    /// provisional, with evidence that says so.
    pub measured_on: &'static [&'static str],
    /// The conventions, with their status and evidence. Its generation
    /// is the table's from a bare [`lookup`]; [`super::stitching`] sets
    /// it from the file's field 136.
    pub geometry: Geometry,
    /// The track each half of the LRV shows, left half first: `[1, 0]` on
    /// the X5, whose left half is track 1 (plan 3.1).
    pub lrv_half_track: [u8; 2],
    /// The track of the lens on the screen's side, once a take settles it
    /// (take 15, M3.12); `None` until then.
    pub screen_side_track: Option<u8>,
    /// Whether the app stitches the model's files. False when M3.6's
    /// clips fail 8.6's gross rule, and the app then shows such files as
    /// lenses (13.2).
    pub stitchable: bool,
    /// What a user is told about the entry, such as "geometry assumed
    /// from the X5" for a model with no entry of its own; `None` when
    /// there is nothing to say.
    pub notice: Option<&'static str>,
}

impl Known {
    /// Why the table doesn't stitch the model's files, when it says so
    /// ([`Known::stitchable`] false), in the words each refusal of them
    /// gives: frame's (`agent::still::Still::open_pair`) and doctor
    /// `--file`'s, through probe. `None` when the table stitches them.
    pub fn refusal(&self) -> Option<String> {
        (!self.stitchable).then(|| {
            format!(
                "Spherecut's table of cameras says the {}'s files aren't stitchable",
                self.model
            )
        })
    }
}

/// One row of the table: a camera body, by the model its files' field
/// 2 names, with the conventions its files leave open and what its
/// evidence covers. A firmware update or a later body is a row.
struct Row {
    /// The table's name for the body.
    model: &'static str,
    /// Field 2 as the body's files hold it.
    field_2: &'static str,
    measured_on: &'static [&'static str],
    binding: Binding,
    canvas: CanvasMap,
    extrinsics: Extrinsics,
    turn: TurnAxis,
    tz: TranslationConv,
    upright: QuarterTurn,
    /// The generation a bare [`lookup`] gives. [`super::stitching`]
    /// always replaces it with the one field 136 names, and refuses a
    /// file without field 136, so it never reaches a stitch.
    generation: Generation,
    v6: V6Reading,
    status: Status,
    evidence: &'static str,
    lrv_half_track: [u8; 2],
    screen_side_track: Option<u8>,
    stitchable: bool,
}

/// The X5, as M3.6's fit on clips 8 and 10 left it (plan 8.6), written
/// from `rig-fit --known-row` on clip 8 with clip 10 as its second
/// scene (`docs/research/m3/fit-clip8.md`). The gross rule held on
/// both, and nothing else was decisive:
///
/// - block 0 on track 1 (U2: block 0 is the canvas's left, the LRV's
///   left half is track 1, record 22 agrees), kept, the seam not telling
///   the bindings apart;
/// - canvas map C (U3), which a wall and a turn can't settle;
/// - the stored angles composed as the simplest member that the best
///   reversed classes of the two clips both hold (U4): yaw about Z,
///   pitch about Y and roll about X, in that order, the roll negated,
///   with the −90° roll offset, and block 1's turn about Y. From the
///   placeholder clip 8 tells no rotation apart, and clip 10 measures
///   the relative roll and ranks this member's class first of its
///   eight, not decisively. Started from this row the fit keeps it,
///   which the Tier 2c gate `rig_fit_clip8_10_provisional` holds;
/// - the translation as stored (U5), the physical prior before Q4;
/// - V6 (U7: field 136 = 4), read radial only (U6): the reading the
///   classes were judged under, kept where Q5 is open, since the
///   readings' predicted fields differ and the seam's residuals don't
///   tell them apart by the margin on these clips;
/// - no upright turn: indoors the horizon rule passed no quarter turn,
///   so the placeholder's up and down is kept, which this member's rig
///   holds as it is.
///
/// The evidence is the verdict's own, as `rig-fit --known-row` prints
/// it from the row on clip 8 with clip 10's report as its second scene
/// and `--note docs/research/m3/fit-clip8.md`, the run the Tier 2c gate
/// makes: 8.6's rules as they fired, without their numbers, and the
/// note's path, pasted as printed, which the gate holds word for word.
/// The base it names is this row, and its counts are that run's: from
/// the row eight of clip 8's frames are at rest and eight classes are
/// told apart, the best of them with 108 members, where the first run,
/// from the placeholder, on which the row rests, found seven and two.
/// Its words are the verdict's, enum names among them, and `probe`,
/// `frame` and `doctor` show them whole. A change to the fit that moves
/// a count and no convention fails the gate until the new words are
/// pasted, and pasting them gives every project made under this row
/// `provisional_geometry`, its geometry the same, since media's
/// `superseded` reads a provisional entry whose evidence differs as a
/// different guess (the fix round's review of R17).
/// Until 2026-11-29 it was a summary written by hand, "best of 2 classes
/// on clips 8 and 10, not decisive; provisional until takes 14 and 15",
/// with the note's path, since `rig-fit` then cited its `--json` report
/// by the path it was written to (the M3.6 review's R17).
///
/// Before the fit the row was plan 3.2's Meanwhile column: the same
/// binding, map, translation, reading and turn axis with
/// [`EulerConv::PLACEHOLDER`], "placeholder until the fit".
const X5: Row = Row {
    model: "X5",
    field_2: "Insta360 X5",
    measured_on: &["v1.1.22_build1"],
    binding: Binding::Reversed,
    canvas: CanvasMap::C,
    extrinsics: Extrinsics::Stored(EulerConv {
        axes: [Axis::Z, Axis::Y, Axis::X],
        order: [Angle::Yaw, Angle::Pitch, Angle::Roll],
        signs: [Sign::Plus, Sign::Plus, Sign::Minus],
        roll_offset: QuarterTurn::Minus90,
    }),
    turn: TurnAxis::Y,
    tz: TranslationConv::AsStored,
    upright: QuarterTurn::Zero,
    generation: Generation::V6,
    v6: V6Reading::RADIAL_ONLY,
    status: Status::Provisional,
    evidence: "8.6's rules, provisional on stand-in clips: gross held; Q2b indistinguishable at the seam, so Reversed is kept; Q5 best of 21, not decisive, and the reading the classes were judged under is kept; Q6 best of 8 classes, not decisive, with the base's own of its 108 members; V3 or V6 V6, the one field 136 = 4 marks in use; tz AsStored, the physical prior, before Q4 is settled; up and down open at Zero, which keeps the base's up and down. docs/research/m3/fit-clip8.md",
    lrv_half_track: [1, 0],
    screen_side_track: None,
    stitchable: true,
};

/// Field 2 of [`REFUSED`]'s files, which no camera writes: what a
/// test's file names to be refused.
#[doc(hidden)]
pub const REFUSED_FIELD_2: &str = "Spherecut refused test body";

/// A body that doesn't exist, whose files the table refuses to stitch:
/// the X5's row with `stitchable: false` under a field 2 that no camera
/// writes. No real row refuses, and what each tool says of a refused
/// camera's file is tested through a file (M3 plan amendment 10's
/// "Handed on"), which this row is the seam for.
const REFUSED: Row = Row {
    model: "refused test body",
    field_2: REFUSED_FIELD_2,
    evidence: "a row for tests, of no camera",
    stitchable: false,
    ..X5
};

/// The table: one row a body, and [`REFUSED`], the tests' row of no
/// camera.
const ROWS: &[Row] = &[X5, REFUSED];

/// The notice a model with no row of its own gets.
const ASSUMED: &str = "geometry assumed from the X5";

/// The table's entry for `model` on `firmware`, as field 2 and field 3
/// name them. A firmware the entry's `measured_on` doesn't list gets the
/// entry as provisional, with evidence that says so; a model with no
/// entry gets the X5's conventions, provisional, with the notice
/// "geometry assumed from the X5". Neither string is quoted back: the
/// evidence names only what the table holds.
pub fn lookup(model: &str, firmware: &str) -> Known {
    let found = ROWS.iter().find(|r| r.field_2 == model);
    let row = found.unwrap_or(&X5);
    let measured = row.measured_on.contains(&firmware);
    let (status, evidence, notice) = match (found, measured) {
        (Some(_), true) => (row.status, row.evidence.to_owned(), None),
        (Some(_), false) => (
            Status::Provisional,
            format!(
                "{}; measured on firmware {}, not this file's",
                row.evidence,
                row.measured_on.join(", ")
            ),
            None,
        ),
        (None, _) => (
            Status::Provisional,
            format!(
                "{}; the {}'s row, as no row is for this file's model",
                row.evidence, row.model
            ),
            Some(ASSUMED),
        ),
    };
    Known {
        model: row.model.to_owned(),
        measured_on: row.measured_on,
        geometry: Geometry {
            binding: row.binding,
            canvas: row.canvas,
            extrinsics: row.extrinsics,
            turn: row.turn,
            tz: row.tz,
            upright: row.upright,
            generation: row.generation,
            v6: row.v6,
            status,
            evidence,
        },
        lrv_half_track: row.lrv_half_track,
        screen_side_track: row.screen_side_track,
        stitchable: row.stitchable,
        notice,
    }
}
