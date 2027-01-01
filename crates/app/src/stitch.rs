//! The Stitch pane (M3 plan 13.3): a camera pair's geometry with its
//! status and evidence, Swap lenses and the table's geometry when 11.4
//! applies, the conventions as switches behind Advanced, each lens's
//! numbers, and the seam's width, distance and view. Each number is the
//! Inspector's `number()` on a form of the pane's own, and each edit one
//! undo step; the seam view edits nothing.
//!
//! The pane edits the project's source as the project holds it, whatever
//! the picture shows, raw lenses or a lock still pending among it. A
//! number held (dragged, or holding the focus) is checked at each change
//! by applying its `set_stitch` to a clone of the project through core's
//! [`Gesture`]: one the clone takes becomes the doc's tune preview, which
//! the rig is built from, and one it refuses sends no preview and shows
//! `validate`'s words beside its control. The change is recorded when its
//! field lets go, as one `set_stitch` of the whole tune through
//! [`AppState::edit`], and a value set in one go, as AccessKit sets one,
//! on the next pass with no preview between; a geometry's switch is one
//! `set_source` there at once. The viewer's seam drag (M3 plan 13.4,
//! [`crate::fine_tune`]) previews through the same clone and records
//! through the same step. The pane's numbers read no file, the table's
//! geometry being the built-in table's.
//!
//! Under the seam, Measure seam draws the strips of the pair on screen
//! from the viewer's slots into targets of its own on a worker and reads
//! them back there, so the pane renders into no slot (D77); Estimate
//! distance reads the media's file in software on a worker, standing
//! aside while the viewer plays. Their answers show only while what they
//! were taken of holds.

use std::ops::RangeInclusive;

use glam::DVec3;
use serde::Serialize;
use spherecut_core::project::{
    DualFisheye, Edit, Gesture, MediaId, Origin, Project, Source, bounds,
};
use spherecut_media::camera::status_word;
use spherecut_media::project::superseded_by_table;
use spherecut_render::DebugMode;
use spherecut_render::seam::Reading;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn, Rig, Sign,
    Status, TranslationConv, Tune, TurnAxis,
};

use crate::app::AppState;
use crate::doc::Doc;
use crate::fine_tune::{
    DISTANCE_DRAG_STEP, EstimateStep, Estimating, MeasureKey, Measuring, SEAM_DRAG_STEP, SeamDrag,
};
use crate::inspector::{Action, Field, Form, stitch_speed};
use crate::notices::{Notice, NoticeKind};
use crate::source::{self, SWAP_LENSES};

/// The Stitch pane's own state (M3 plan 13.3), which
/// [`crate::reframe::Reframe`] holds.
#[derive(Debug, Default)]
pub struct StitchPane {
    /// The seam view the pane shows (13.3's "off, weights, difference").
    pub seam: SeamView,
    /// Advanced, the geometry's conventions, is open.
    pub advanced: bool,
    /// The pane's number being changed, kept here and never in the
    /// Inspector's own: the Inspector's form lets go of a change to a
    /// field it didn't draw, and its tab is on screen beside this one.
    pub editing: Option<crate::inspector::Editing>,
    /// The last value `validate` refused, by the undo step it would have
    /// been, with the refusal's words: shown beside its control until a
    /// value is taken.
    refusal: Option<Refusal>,
    /// The change under way's check on a clone of the project.
    drag: Option<Drag>,
    /// The pane was drawn this pass: [`let_go_unless_drawn`] reads it
    /// once the tiles are drawn, and clears it.
    drawn: bool,
    /// The seam drag under way (M3 plan 13.4: Alt or Shift+Alt near the
    /// seam in the viewer).
    pub seam_drag: Option<SeamDrag>,
    /// Measure seam's job while it runs.
    pub measuring: Option<Measuring>,
    /// Measure seam's last answer, with the key it was taken under: the
    /// reading, or why it couldn't measure. The pane drops it once the key
    /// no longer holds.
    pub reading: Option<(MeasureKey, Result<Reading, String>)>,
    /// Estimate distance's job while it runs.
    pub estimating: Option<Estimating>,
    /// The last estimate's line: the distance it set, or why it set none;
    /// shown until the next press, marked undone while the step it made
    /// is (M3.13's fix round, the review's T21).
    pub estimate_said: Option<String>,
    /// The step the last estimate made, followed through the history: the
    /// pane marks [`Self::estimate_said`] undone while it is undone
    /// ([`EstimateStep`]). `None` for a line of no step.
    pub estimate_step: Option<EstimateStep>,
    /// The Exposure line's own state (M3 plan 13.3, 16): its jobs, its
    /// last answer and the quiet count ([`crate::exposure`]).
    pub exposure: crate::exposure::ExposurePane,
}

/// A value `validate` refused, and where.
#[derive(Debug, Clone)]
struct Refusal {
    /// The undo step it would have been, which names its control.
    at: &'static str,
    /// The `Problem`'s words, [`drawable`].
    words: String,
}

/// A number's change under way, checked at each change on a clone of the
/// project (M3 plan 11.3: "the pane's drags are Gestures on a clone").
#[derive(Debug)]
struct Drag {
    gesture: Gesture,
    /// The clone with the last change the gesture took.
    shown: Project,
    /// The project's revision when the change began: an edit, an undo or
    /// a redo since begins another.
    revision: u64,
    /// The undo step the change would be.
    step: &'static str,
}

/// The seam view (M3 plan 13.3): the stitched picture, the weights the
/// lenses blend by, or their difference where both cover.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SeamView {
    #[default]
    Off,
    Weights,
    Difference,
}

impl SeamView {
    /// The projection's debug mode for this view: [`DebugMode::Off`],
    /// [`DebugMode::Weights`] (mode 6) or [`DebugMode::SeamDiff`] (mode
    /// 7), the last two a lens pair's alone ([`DebugMode::RIG`]).
    pub fn debug(self) -> DebugMode {
        match self {
            SeamView::Off => DebugMode::Off,
            SeamView::Weights => DebugMode::Weights,
            SeamView::Difference => DebugMode::SeamDiff,
        }
    }
}

/// A number of the Stitch pane (M3 plan 13.3): one lens's, by calibration
/// block as [`Tune::lenses`](spherecut_sphere::rig::Tune::lenses) is
/// indexed, or the seam's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StitchField {
    /// A lens's yaw, in degrees.
    Yaw(usize),
    /// A lens's pitch, in degrees.
    Pitch(usize),
    /// A lens's roll, in degrees.
    Roll(usize),
    /// A lens's centre shift across, in canvas pixels.
    CentreX(usize),
    /// A lens's centre shift down, in canvas pixels.
    CentreY(usize),
    /// A lens's radius scale, as a percentage.
    Radius(usize),
    /// A lens's field of view, twice its θ_max, in degrees.
    Fov(usize),
    /// The band where both lenses weigh, in degrees.
    SeamWidth,
    /// The stitch distance, in metres, stored as q.
    Distance,
}

impl StitchField {
    /// A lens's seven numbers, in the pane's order.
    pub fn of_lens(b: usize) -> [StitchField; 7] {
        use StitchField::{CentreX, CentreY, Fov, Pitch, Radius, Roll, Yaw};
        [
            Yaw(b),
            Pitch(b),
            Roll(b),
            CentreX(b),
            CentreY(b),
            Radius(b),
            Fov(b),
        ]
    }

    /// Its control's AccessKit label, the label it is drawn with.
    pub fn label(self) -> &'static str {
        match self.lens() {
            Some((b, i)) => LENS_LABELS[b][i],
            None if self == StitchField::SeamWidth => SEAM_WIDTH,
            None => DISTANCE,
        }
    }

    /// The undo step a change of it is.
    pub fn step(self) -> &'static str {
        match self.lens() {
            Some((b, i)) => LENS_STEPS[b][i],
            None if self == StitchField::SeamWidth => SEAM_WIDTH_STEP,
            None => DISTANCE_STEP,
        }
    }

    /// The block and the place among [`StitchField::of_lens`] of a lens's
    /// number; `None` for the seam's. A block past 1 is block 1.
    fn lens(self) -> Option<(usize, usize)> {
        use StitchField::{CentreX, CentreY, Distance, Fov, Pitch, Radius, Roll, SeamWidth, Yaw};
        let (b, i) = match self {
            Yaw(b) => (b, 0),
            Pitch(b) => (b, 1),
            Roll(b) => (b, 2),
            CentreX(b) => (b, 3),
            CentreY(b) => (b, 4),
            Radius(b) => (b, 5),
            Fov(b) => (b, 6),
            SeamWidth | Distance => return None,
        };
        Some((b.min(1), i))
    }

    /// What it shows of `tune`, in the unit it shows: the angles and the
    /// centre as stored, the radius as 100 × the scale, the field of view
    /// as 2 × θ_max, the seam width as 2 × the feather's half width and
    /// the distance as q.
    pub fn value(self, tune: &Tune) -> f64 {
        use StitchField::{CentreX, CentreY, Distance, Fov, Pitch, Radius, Roll, SeamWidth, Yaw};
        match self {
            Yaw(b) => tune.lenses[b].ypr_deg[0],
            Pitch(b) => tune.lenses[b].ypr_deg[1],
            Roll(b) => tune.lenses[b].ypr_deg[2],
            CentreX(b) => tune.lenses[b].centre_px[0],
            CentreY(b) => tune.lenses[b].centre_px[1],
            Radius(b) => 100.0 * tune.lenses[b].radius_scale,
            Fov(b) => 2.0 * tune.lenses[b].theta_max_deg,
            SeamWidth => 2.0 * tune.feather_deg,
            Distance => tune.q_per_m,
        }
    }

    /// `tune` with this number set to `v`, in the unit it shows, turned
    /// back into the tune's unit and held within `validate`'s bounds of
    /// that unit (`spherecut_core::project::bounds`), so that a value
    /// shown at its range's end stores the bound itself; every other
    /// field, ξ's delta among them, as it was.
    pub fn with(self, mut tune: Tune, v: f64) -> Tune {
        use StitchField::{CentreX, CentreY, Distance, Fov, Pitch, Radius, Roll, SeamWidth, Yaw};
        let ypr = |v: f64| v.clamp(-bounds::YPR_DEG, bounds::YPR_DEG);
        let centre = |v: f64| v.clamp(-bounds::CENTRE_PX, bounds::CENTRE_PX);
        match self {
            Yaw(b) => tune.lenses[b].ypr_deg[0] = ypr(v),
            Pitch(b) => tune.lenses[b].ypr_deg[1] = ypr(v),
            Roll(b) => tune.lenses[b].ypr_deg[2] = ypr(v),
            CentreX(b) => tune.lenses[b].centre_px[0] = centre(v),
            CentreY(b) => tune.lenses[b].centre_px[1] = centre(v),
            Radius(b) => {
                tune.lenses[b].radius_scale = (v / 100.0).clamp(bounds::RADIUS.0, bounds::RADIUS.1);
            }
            Fov(b) => {
                tune.lenses[b].theta_max_deg =
                    (v / 2.0).clamp(bounds::THETA_MAX_DEG.0, bounds::THETA_MAX_DEG.1);
            }
            SeamWidth => {
                tune.feather_deg = (v / 2.0).clamp(bounds::FEATHER_DEG.0, bounds::FEATHER_DEG.1);
            }
            Distance => tune.q_per_m = v.clamp(bounds::Q_PER_M.0, bounds::Q_PER_M.1),
        }
        tune
    }

    /// Its control's range, `validate`'s bounds in the unit shown, and
    /// the unit's suffix.
    pub fn range(self) -> (RangeInclusive<f64>, &'static str) {
        use StitchField::{CentreX, CentreY, Distance, Fov, Pitch, Radius, Roll, SeamWidth, Yaw};
        match self {
            Yaw(_) | Pitch(_) | Roll(_) => (-bounds::YPR_DEG..=bounds::YPR_DEG, "°"),
            CentreX(_) | CentreY(_) => (-bounds::CENTRE_PX..=bounds::CENTRE_PX, " px"),
            Radius(_) => (100.0 * bounds::RADIUS.0..=100.0 * bounds::RADIUS.1, " %"),
            Fov(_) => (
                2.0 * bounds::THETA_MAX_DEG.0..=2.0 * bounds::THETA_MAX_DEG.1,
                "°",
            ),
            SeamWidth => (
                2.0 * bounds::FEATHER_DEG.0..=2.0 * bounds::FEATHER_DEG.1,
                "°",
            ),
            Distance => (bounds::Q_PER_M.0..=bounds::Q_PER_M.1, PER_METRE),
        }
    }
}

/// The pane's region in the accessibility tree, which holds its controls.
pub const PANE: &str = "Stitch pane";

/// The distance's unit, q's, as the window writes it, "/m": egui's own
/// fonts have no glyph for the "⁻" of "m⁻¹", and draw a box for it
/// (M3.13's fix round, the pane rendered).
pub const PER_METRE: &str = "/m";

/// Words of core's, a `Problem`'s, as the window draws them: its
/// per-metre unit, " m⁻¹", written [`PER_METRE`] ("at q = 3.34/m"), and
/// the rest as written. The words of the bound on q and of the coverage
/// rule carry it, which the pane's refusal line, an edit's "not done"
/// notice and a project file's "This project can't be opened" notice
/// show (a file a hand or an older build left with q past the bound).
pub fn drawable(words: &str) -> String {
    words.replace(" m⁻¹", PER_METRE).replace("m⁻¹", PER_METRE)
}

/// The pane's line with no file open.
pub const NO_FILE: &str = "No file: open a camera's file to stitch its lenses";
/// The pane's line while a file opens and nothing is known of it yet.
pub const OPENING: &str = "The file is opening: nothing to stitch yet";
/// The pane's line for a project whose media is one picture.
pub const EQUIRECT: &str = "Nothing to stitch: the project treats its file as one picture";
/// The pane's line for a project whose media is a camera's EAC pair,
/// which it doesn't tune.
pub const EAC_PAIR: &str = "Nothing to stitch here: the media is a camera's two EAC tracks";
/// The pane's line for a camera's source whose rig waits on its tracks'
/// sizes.
pub const NO_RIG_YET: &str = "The lenses are stitched once both of their tracks have opened";

/// The label before the stored geometry's status.
pub const STATUS: &str = "Status";
/// The label before the stored geometry's evidence.
pub const EVIDENCE: &str = "Evidence";
/// The button that takes the built-in table's geometry when its entry is
/// settled (11.4).
pub const USE_MEASURED: &str = "Use measured geometry";
/// The button that takes the built-in table's geometry when its entry is
/// provisional, a different guess: neither measured nor newer.
pub const USE_TABLES: &str = "Use the table's geometry";
/// The collapsing section of the geometry's conventions.
pub const ADVANCED: &str = "Advanced";

/// The conventions' names: Advanced's switches' labels and
/// [`convention_lines`]' names.
pub const BINDING: &str = "Binding";
pub const CANVAS: &str = "Canvas map";
pub const EXTRINSICS: &str = "Extrinsics";
pub const TURN: &str = "Turn axis";
pub const TZ: &str = "Translation (tz)";
pub const UPRIGHT: &str = "Upright";
pub const GENERATION: &str = "Generation";
pub const V6: &str = "V6 reading";
/// The stored extrinsics' Euler convention's parts, each a switch of its
/// own (`EulerConv` has 1152 values).
pub const EULER_AXES: &str = "Euler axes";
pub const EULER_ORDER: &str = "Euler order";
pub const EULER_SIGNS: [&str; 3] = ["Yaw's sign", "Pitch's sign", "Roll's sign"];
pub const ROLL_OFFSET: &str = "Roll offset";

/// The undo steps of Advanced's switches; the binding's is
/// [`SWAP_LENSES`], the same edit as the button's.
pub const CANVAS_STEP: &str = "Set the canvas map";
pub const EULER_AXES_STEP: &str = "Set the Euler axes";
pub const EULER_ORDER_STEP: &str = "Set the Euler order";
pub const EULER_SIGN_STEPS: [&str; 3] = ["Set yaw's sign", "Set pitch's sign", "Set roll's sign"];
pub const ROLL_OFFSET_STEP: &str = "Set the roll offset";
pub const TURN_STEP: &str = "Set the turn axis";
pub const TZ_STEP: &str = "Set the translation";
pub const UPRIGHT_STEP: &str = "Set the upright";
pub const GENERATION_STEP: &str = "Set the generation";
pub const V6_STEP: &str = "Set the V6 reading";
/// Advanced's line under fitted extrinsics, whose turn axis's and
/// translation's switches it shows disabled.
pub const FITTED_UNREAD: &str = "Under fitted extrinsics the turn axis and the translation aren't \
                                 read: the measured rotation and translation stand in for them";

/// The lenses' letters, by calibration block.
const LETTERS: [&str; 2] = ["A", "B"];

/// Each lens's seven numbers' labels, by block, in
/// [`StitchField::of_lens`]' order.
pub const LENS_LABELS: [[&str; 7]; 2] = [
    [
        "Lens A yaw",
        "Lens A pitch",
        "Lens A roll",
        "Lens A centre x",
        "Lens A centre y",
        "Lens A radius",
        "Lens A FOV",
    ],
    [
        "Lens B yaw",
        "Lens B pitch",
        "Lens B roll",
        "Lens B centre x",
        "Lens B centre y",
        "Lens B radius",
        "Lens B FOV",
    ],
];
/// Their undo steps.
pub const LENS_STEPS: [[&str; 7]; 2] = [
    [
        "Set lens A yaw",
        "Set lens A pitch",
        "Set lens A roll",
        "Set lens A centre x",
        "Set lens A centre y",
        "Set lens A radius",
        "Set lens A FOV",
    ],
    [
        "Set lens B yaw",
        "Set lens B pitch",
        "Set lens B roll",
        "Set lens B centre x",
        "Set lens B centre y",
        "Set lens B radius",
        "Set lens B FOV",
    ],
];
/// The seam width's label and undo step.
pub const SEAM_WIDTH: &str = "Seam width";
pub const SEAM_WIDTH_STEP: &str = "Set seam width";
/// The distance's slider, linear in q, and its metres, which take ∞.
pub const DISTANCE: &str = "Distance";
pub const DISTANCE_METRES: &str = "Distance in metres";
pub const DISTANCE_STEP: &str = "Set distance";
/// What each lens's band, where the weights make it other than the seam
/// width asked for, is shown after, its least and greatest width round
/// the seam ([`band_line`]): "Band about lens A: 9.43° to 10.57°".
pub const BANDS: [&str; 2] = ["Band about lens A", "Band about lens B"];
/// What a band's line adds where its least width is 0: at some azimuths
/// the lenses' axes lean so far apart that no direction has both
/// weighing, and the picture switches from one lens to the other there
/// with no blend.
pub const NO_BAND_SOMEWHERE: &str = "none at some azimuths (a hard switch)";
/// A band's line where it has no width at any azimuth: a feather of 0, or
/// a lens whose mask ends short of its band's centre.
pub const NO_BAND: &str = "none (a hard switch all round the seam)";
/// The seam views' radio buttons.
pub const SEAM_VIEWS: [(SeamView, &str); 3] = [
    (SeamView::Off, "No seam view"),
    (SeamView::Weights, "Seam weights"),
    (SeamView::Difference, "Seam difference"),
];

/// The heading of block `b`'s lens: its letter, then the track it reads,
/// `track`, as the rig's binding gives it ("Lens A, track 1").
pub fn lens_heading(b: usize, track: usize) -> String {
    format!("Lens {}, track {track}", LETTERS[b.min(1)])
}

/// The Stitch pane: with a camera's pair and its rig, the geometry, the
/// lenses' numbers and the seam; otherwise one line that says why there
/// is nothing to stitch ([`no_pair_line`]).
pub fn stitch_ui(s: &mut AppState, ui: &mut egui::Ui) {
    s.reframe.stitch.drawn = true;
    let editing = s.reframe.stitch.editing;
    let refusal = s.reframe.stitch.refusal.clone();
    let mut seam = s.reframe.stitch.seam;
    let mut advanced = s.reframe.stitch.advanced;
    let in_grid = s.controls.fitted_in_grid;
    let rows = crate::fine_tune::rows(s);
    let line = crate::profile::line(s);
    let exposure = crate::exposure::line(s);
    let mut press = None;
    let mut exposed = None;
    let mut ask = None;
    let mut actions = Vec::new();
    ui.scope_builder(egui::UiBuilder::new().accessibility_label(PANE), |ui| {
        // The region's rect on screen, which egui gives a widget's node
        // and not a region's, for AccessKit: what of the pane is in view.
        let shown = ui.max_rect().intersect(ui.clip_rect());
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_bounds(egui::accesskit::Rect {
                x0: shown.min.x.into(),
                y0: shown.min.y.into(),
                x1: shown.max.x.into(),
                y1: shown.max.y.into(),
            });
        });
        egui::ScrollArea::vertical()
            .id_salt("stitch-pane")
            .auto_shrink(false)
            .show(ui, |ui| {
                let pair = s.reframe.doc.as_ref().and_then(|doc| {
                    let media = doc.media()?.id;
                    let source = doc.camera()?;
                    let (rig, _) = doc.rig.as_ref()?;
                    Some((doc, media, source, rig))
                });
                let Some((doc, media, source, rig)) = pair else {
                    ui.weak(no_pair_line(s).unwrap_or_default());
                    if editing.is_some() {
                        actions.push(Action::Editing(None));
                        actions.push(Action::Tune(None));
                    }
                    return;
                };
                let mut form = Form {
                    doc,
                    editing,
                    drawn: false,
                    actions: Vec::new(),
                };
                let refusal = refusal.as_ref();
                geometry_section(
                    ui,
                    &mut form,
                    media,
                    source,
                    refusal,
                    &mut advanced,
                    in_grid,
                );
                ui.separator();
                for b in 0..2 {
                    lens_section(ui, &mut form, source, rig, b, refusal);
                }
                ui.separator();
                seam_section(ui, &mut form, source, rig, refusal, &mut seam);
                press = crate::fine_tune::rows_ui(ui, &rows);
                exposed = crate::exposure::line_ui(ui, &exposure, s.controls.exposure_unwrapped);
                refusal_line(
                    ui,
                    refusal,
                    &[
                        crate::exposure::EXPOSURE_STEP,
                        crate::exposure::MATCH_STEP,
                        crate::exposure::MODE_STEP,
                    ],
                );
                ask = crate::profile::line_ui(ui, &line);
                // A number that went away mid-change is let go, the
                // project unchanged.
                if form.editing.is_some() && !form.drawn {
                    form.actions.push(Action::Editing(None));
                    form.actions.push(Action::Tune(None));
                }
                actions = form.actions;
            });
    });
    s.reframe.stitch.seam = seam;
    s.reframe.stitch.advanced = advanced;
    apply(s, actions);
    // Measure seam's, Estimate distance's or Cancel's press, now that the
    // form has let go of the doc.
    if let Some(p) = press {
        crate::fine_tune::press(s, p);
    }
    // The Exposure line's press, likewise.
    if let Some(e) = exposed {
        crate::exposure::press(s, e);
    }
    // The Profile line's ask, and its Save stitch profile window.
    crate::profile::answer(s, ui.ctx(), ask);
}

/// A change of the pane's under way kept, as one `set_stitch` step of its
/// value, when the pane wasn't drawn this pass: its tab is behind another.
/// The rule is one however the tab went behind (the M3.10 review's R33):
/// a change whose number loses the focus is kept, as a number let go of
/// is. A pointer's click on another tab takes the focus from the number
/// in the pass the pane is last drawn, and [`Form::settle`] keeps the
/// change there; an assistive technology's click brings the tab forward
/// with the focus left on the number, so that [`stitch_ui`] isn't called
/// and its settle can't run, and this keeps it instead. A value
/// `validate` refuses is refused as its release would be, the project
/// unchanged and the refusal's words shown by its control. Without this
/// the tune previewed would stay on screen with no step behind it. The
/// app calls it once the tiles are drawn, every pass; it clears the
/// pass's mark.
pub(crate) fn let_go_unless_drawn(s: &mut AppState) {
    let drawn = std::mem::take(&mut s.reframe.stitch.drawn);
    let Some(e) = s.reframe.stitch.editing.filter(|_| !drawn) else {
        return;
    };
    let mut actions = vec![Action::Editing(None), Action::Tune(None)];
    if let (Field::Stitch(f), Some(doc)) = (e.field, s.reframe.doc.as_ref()) {
        actions.push(Action::Edit(f.step(), set_stitch(doc, f, e.value)));
    }
    apply(s, actions);
}

/// Why the pane has nothing to stitch, the one line it then shows, or
/// `None` when it has a camera's pair and its rig: [`NO_FILE`] with no
/// file; [`EQUIRECT`] or [`EAC_PAIR`] for a project whose media isn't a
/// dual fisheye; for a dual fisheye with no rig, the Rig notice's words
/// where the rig was refused and else [`NO_RIG_YET`]; and for a camera's
/// file shown as its lenses with no project, the window's own notice of
/// why, in its words (its Unstitchable, NoCalibration, Rig or Lenses
/// notice, the first of them up), or [`OPENING`] before any is.
pub fn no_pair_line(s: &AppState) -> Option<String> {
    let notice =
        |kinds: &[NoticeKind]| kinds.iter().find_map(|k| s.notices.get(k)).map(notice_line);
    let Some(doc) = &s.reframe.doc else {
        if s.snapshot.path.is_none() {
            return Some(NO_FILE.into());
        }
        let why = notice(&[
            NoticeKind::Unstitchable,
            NoticeKind::NoCalibration,
            NoticeKind::Rig,
            NoticeKind::Lenses,
        ]);
        return Some(why.unwrap_or_else(|| OPENING.into()));
    };
    match doc.media().map(|m| &m.source) {
        Some(Source::DualFisheye(_)) if doc.rig.is_some() => None,
        Some(Source::DualFisheye(_)) => {
            Some(notice(&[NoticeKind::Rig]).unwrap_or_else(|| NO_RIG_YET.into()))
        }
        Some(Source::EacPair(_)) => Some(EAC_PAIR.into()),
        Some(Source::Equirect {}) | None => Some(EQUIRECT.into()),
    }
}

/// A notice as one line: what it says, and its impact after it.
fn notice_line(n: &Notice) -> String {
    if n.impact.is_empty() {
        n.what.clone()
    } else {
        format!("{} ({})", n.what, n.impact)
    }
}

/// The refusal's words, where they belong to one of `steps`, in the
/// window's warning colour.
fn refusal_line(ui: &mut egui::Ui, refusal: Option<&Refusal>, steps: &[&str]) {
    if let Some(r) = refusal.filter(|r| steps.contains(&r.at)) {
        ui.colored_label(ui.visuals().warn_fg_color, &r.words);
    }
}

/// Geometry, read-only (13.3), with Swap lenses, the table's geometry
/// where 11.4 applies, and Advanced; `in_grid` is the tests' switch
/// [`Controls::fitted_in_grid`](crate::app::Controls::fitted_in_grid).
fn geometry_section(
    ui: &mut egui::Ui,
    form: &mut Form<'_>,
    media: MediaId,
    source: &DualFisheye,
    refusal: Option<&Refusal>,
    advanced: &mut bool,
    in_grid: bool,
) {
    let g = &source.geometry;
    ui.strong("Geometry");
    ui.label(format!("{STATUS}: {}", status_word(g.status)));
    ui.label(format!("{EVIDENCE}: {}", g.evidence));
    let superseded = superseded_by_table(source);
    ui.horizontal_wrapped(|ui| {
        if ui.button(SWAP_LENSES).clicked() {
            form.actions.push(Action::Edit(
                SWAP_LENSES,
                source::swap_lenses(media, source),
            ));
        }
        if let Some(sup) = &superseded {
            let words = match sup.status {
                Status::Settled => USE_MEASURED,
                Status::Provisional | Status::Fitted | Status::User => USE_TABLES,
            };
            if ui.button(words).on_hover_text(&sup.evidence).clicked()
                && let Some((label, edits)) = source::table_geometry_edit(media, source)
            {
                form.actions.push(Action::Edit(label, edits));
            }
        }
    });
    let steps = [
        SWAP_LENSES,
        crate::source::GEOMETRY_MEASURED,
        crate::source::GEOMETRY_OTHER,
    ];
    refusal_line(ui, refusal, &steps);
    let section = egui::CollapsingHeader::new(ADVANCED)
        .id_salt("stitch-advanced")
        .open(Some(*advanced))
        .show(ui, |ui| {
            advanced_ui(ui, form, media, source, refusal, in_grid)
        });
    if section.header_response.clicked() {
        *advanced = !*advanced;
    }
}

/// A switch of Advanced, in its grid: `label`'s row, a combo box showing
/// `now`, enabled or not, whose choices `choices` lists when it opens.
/// The value chosen, where it isn't `now`.
fn switch<T: Copy + PartialEq + Serialize>(
    ui: &mut egui::Ui,
    label: &'static str,
    now: T,
    enabled: bool,
    choices: impl FnOnce() -> Vec<T>,
) -> Option<T> {
    let l = ui.label(label);
    let mut picked = now;
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt(label)
            .selected_text(convention_word(&now))
            .truncate()
            .show_ui(ui, |ui| {
                for c in choices() {
                    ui.selectable_value(&mut picked, c, convention_word(&c));
                }
            })
            .response
            .labelled_by(l.id);
    });
    ui.end_row();
    (picked != now).then_some(picked)
}

/// A convention shown as it is, with no switch: a fitted canvas map or
/// extrinsics, which the pane makes none of. Its line, "Extrinsics:
/// fitted (relative (…); translation_m (…))", goes to `below`, which
/// Advanced draws under its grid as lines that wrap at the width of the
/// pane on screen, however narrow (the M3.10 review's R7): the grid lays
/// a cell's words out on one line, and a fitted extrinsics' run past the
/// pane's edge, 505 points of them in a pane 232 wide at 960 × 600. With
/// `in_grid`, the tests' switch, it is a row of the grid, label and
/// words, as it was before.
fn read_only(ui: &mut egui::Ui, below: &mut Vec<String>, in_grid: bool, label: &str, word: String) {
    if in_grid {
        ui.label(label);
        ui.label(word);
        ui.end_row();
    } else {
        below.push(format!("{label}: {word}"));
    }
}

/// The distinct values of `all`, in its order.
fn distinct<T: PartialEq>(all: impl Iterator<Item = T>) -> Vec<T> {
    let mut out = Vec::new();
    for v in all {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

/// One `set_source` of `source` with `geometry` in place of its own
/// through `source::user_geometry`, under `step`, its evidence naming the
/// convention `name` and its new `value`: "Upright set to 90".
fn user_edit(
    media: MediaId,
    source: &DualFisheye,
    step: &'static str,
    name: &str,
    value: &impl Serialize,
    geometry: Geometry,
) -> Action {
    let what = format!("{name} set to {}", convention_word(value));
    Action::Edit(step, source::user_geometry(media, source, geometry, &what))
}

/// Advanced (13.3's engineering switches): one switch for each convention
/// [`Geometry`] holds, its choices the type's own list, each change one
/// `set_source` through `source::user_geometry` under its step, the
/// binding's [`SWAP_LENSES`]'s. A fitted canvas map or fitted extrinsics
/// show as they are, with no switch, under the grid ([`read_only`]);
/// under fitted extrinsics the turn axis's and the translation's switches
/// show the stored values, disabled, since the rig reads neither, and
/// the V6 reading's shows only under V6, which alone reads it.
fn advanced_ui(
    ui: &mut egui::Ui,
    form: &mut Form<'_>,
    media: MediaId,
    source: &DualFisheye,
    refusal: Option<&Refusal>,
    in_grid: bool,
) {
    let g = &source.geometry;
    let fitted = matches!(g.extrinsics, Extrinsics::Fitted { .. });
    let actions = &mut form.actions;
    let mut below = Vec::new();
    egui::Grid::new("stitch-advanced-grid")
        .num_columns(2)
        .show(ui, |ui| {
            if switch(ui, BINDING, g.binding, true, || Binding::all().collect()).is_some() {
                actions.push(Action::Edit(
                    SWAP_LENSES,
                    source::swap_lenses(media, source),
                ));
            }
            match g.canvas {
                CanvasMap::Fitted { .. } => {
                    read_only(ui, &mut below, in_grid, CANVAS, convention_word(&g.canvas));
                }
                canvas => {
                    if let Some(v) = switch(ui, CANVAS, canvas, true, || CanvasMap::all().collect())
                    {
                        let geometry = Geometry {
                            canvas: v,
                            ..g.clone()
                        };
                        actions.push(user_edit(media, source, CANVAS_STEP, CANVAS, &v, geometry));
                    }
                }
            }
            match g.extrinsics {
                Extrinsics::Stored(conv) => euler_switches(ui, actions, media, source, conv),
                Extrinsics::Fitted { .. } => {
                    let word = convention_word(&g.extrinsics);
                    read_only(ui, &mut below, in_grid, EXTRINSICS, word);
                }
            }
            if let Some(v) = switch(ui, TURN, g.turn, !fitted, || TurnAxis::all().collect()) {
                let geometry = Geometry {
                    turn: v,
                    ..g.clone()
                };
                actions.push(user_edit(media, source, TURN_STEP, TURN, &v, geometry));
            }
            if let Some(v) = switch(ui, TZ, g.tz, !fitted, || TranslationConv::all().collect()) {
                let geometry = Geometry { tz: v, ..g.clone() };
                actions.push(user_edit(media, source, TZ_STEP, TZ, &v, geometry));
            }
            if let Some(v) = switch(ui, UPRIGHT, g.upright, true, || {
                QuarterTurn::all().collect()
            }) {
                let geometry = Geometry {
                    upright: v,
                    ..g.clone()
                };
                actions.push(user_edit(
                    media,
                    source,
                    UPRIGHT_STEP,
                    UPRIGHT,
                    &v,
                    geometry,
                ));
            }
            if let Some(v) = switch(ui, GENERATION, g.generation, true, || {
                Generation::all().collect()
            }) {
                let geometry = Geometry {
                    generation: v,
                    ..g.clone()
                };
                actions.push(user_edit(
                    media,
                    source,
                    GENERATION_STEP,
                    GENERATION,
                    &v,
                    geometry,
                ));
            }
            if g.generation == Generation::V6
                && let Some(v) = switch(ui, V6, g.v6, true, || V6Reading::all().collect())
            {
                let geometry = Geometry { v6: v, ..g.clone() };
                actions.push(user_edit(media, source, V6_STEP, V6, &v, geometry));
            }
        });
    // Wrapped at the pane's own width, what of it is on screen: a grid
    // wider than the pane, as Advanced's is in a column narrowed past its
    // switches, has widened this ui past it. Down to egui_tiles' least
    // tile, 32 points, 14 of them right of Advanced's indent, where a
    // line holds two or three letters; never less than a point.
    let width = (ui.clip_rect().right() - ui.cursor().left()).max(1.0);
    let fitted_note = fitted.then(|| egui::RichText::new(FITTED_UNREAD).weak());
    for text in below
        .into_iter()
        .map(egui::RichText::new)
        .chain(fitted_note)
    {
        ui.scope(|ui| {
            ui.set_max_width(width);
            ui.add(egui::Label::new(text).wrap());
        });
    }
    // The binding's step is Swap lenses's, whose refusal shows once, under
    // the buttons above.
    let steps = [
        CANVAS_STEP,
        EULER_AXES_STEP,
        EULER_ORDER_STEP,
        EULER_SIGN_STEPS[0],
        EULER_SIGN_STEPS[1],
        EULER_SIGN_STEPS[2],
        ROLL_OFFSET_STEP,
        TURN_STEP,
        TZ_STEP,
        UPRIGHT_STEP,
        GENERATION_STEP,
        V6_STEP,
    ];
    refusal_line(ui, refusal, &steps);
}

/// The stored extrinsics' Euler convention `conv`, a switch for each
/// part: its axes and its order, each from the distinct values
/// `EulerConv::all()` yields, so that every value a switch makes is one
/// of the 1152, and its three signs and its roll offset from
/// `Sign::all()` and `QuarterTurn::all()`.
fn euler_switches(
    ui: &mut egui::Ui,
    actions: &mut Vec<Action>,
    media: MediaId,
    source: &DualFisheye,
    conv: EulerConv,
) {
    let g = &source.geometry;
    let with = |conv: EulerConv| Geometry {
        extrinsics: Extrinsics::Stored(conv),
        ..g.clone()
    };
    if let Some(axes) = switch(ui, EULER_AXES, conv.axes, true, || {
        distinct(EulerConv::all().map(|c| c.axes))
    }) {
        let geometry = with(EulerConv { axes, ..conv });
        actions.push(user_edit(
            media,
            source,
            EULER_AXES_STEP,
            EULER_AXES,
            &axes,
            geometry,
        ));
    }
    if let Some(order) = switch(ui, EULER_ORDER, conv.order, true, || {
        distinct(EulerConv::all().map(|c| c.order))
    }) {
        let geometry = with(EulerConv { order, ..conv });
        actions.push(user_edit(
            media,
            source,
            EULER_ORDER_STEP,
            EULER_ORDER,
            &order,
            geometry,
        ));
    }
    for (i, label) in EULER_SIGNS.into_iter().enumerate() {
        if let Some(sign) = switch(ui, label, conv.signs[i], true, || Sign::all().collect()) {
            let mut signs = conv.signs;
            signs[i] = sign;
            let geometry = with(EulerConv { signs, ..conv });
            actions.push(user_edit(
                media,
                source,
                EULER_SIGN_STEPS[i],
                label,
                &sign,
                geometry,
            ));
        }
    }
    if let Some(roll_offset) = switch(ui, ROLL_OFFSET, conv.roll_offset, true, || {
        QuarterTurn::all().collect()
    }) {
        let geometry = with(EulerConv {
            roll_offset,
            ..conv
        });
        actions.push(user_edit(
            media,
            source,
            ROLL_OFFSET_STEP,
            ROLL_OFFSET,
            &roll_offset,
            geometry,
        ));
    }
}

/// One of the pane's numbers through the Inspector's `number()`, on the
/// pane's form: `f`'s label, range and unit, its value in `tune`, a
/// change previewed as the whole tune with that one field changed, and
/// kept as one `set_stitch` of it under `f`'s step.
fn number(ui: &mut egui::Ui, form: &mut Form<'_>, f: StitchField, tune: &Tune) {
    let (range, suffix) = f.range();
    let step = f.step();
    form.number(
        ui,
        f.label(),
        Field::Stitch(f),
        f.value(tune),
        true,
        range,
        suffix,
        &move |d, v| (step, set_stitch(d, f, v)),
        &move |d, v| d.camera().map(|c| Action::Tune(Some(f.with(c.tune, v)))),
    );
}

/// The one `set_stitch` that stores `doc`'s camera's tune with `f` set to
/// `v` (11.3): the whole tune, with no gains and no profile, which a tune
/// sent without one clears. None where that is the tune stored.
fn set_stitch(doc: &Doc, f: StitchField, v: f64) -> Vec<Edit> {
    let (Some(media), Some(camera)) = (doc.media(), doc.camera()) else {
        return Vec::new();
    };
    let tune = f.with(camera.tune, v);
    if tune == camera.tune {
        return Vec::new();
    }
    vec![Edit::SetStitch {
        media: media.id,
        tune: Some(tune),
        gains: None,
        profile: None,
    }]
}

/// Lens A or lens B (13.3): block `b`'s heading, with the track it reads,
/// and its seven numbers.
fn lens_section(
    ui: &mut egui::Ui,
    form: &mut Form<'_>,
    source: &DualFisheye,
    rig: &Rig,
    b: usize,
    refusal: Option<&Refusal>,
) {
    ui.strong(lens_heading(b, rig.lenses[b].track));
    egui::Grid::new(("stitch-lens", b))
        .num_columns(2)
        .show(ui, |ui| {
            for f in StitchField::of_lens(b) {
                number(ui, form, f, &source.tune);
            }
        });
    refusal_line(ui, refusal, &LENS_STEPS[b]);
}

/// The seam (13.3; F025): its width, each lens's band where the weights
/// make it other than the width asked for, its least and greatest round
/// the seam (the M3.10 review's R3), the distance and the seam view;
/// [`crate::fine_tune::rows_ui`] draws Measure seam's and Estimate
/// distance's rows under it.
fn seam_section(
    ui: &mut egui::Ui,
    form: &mut Form<'_>,
    source: &DualFisheye,
    rig: &Rig,
    refusal: Option<&Refusal>,
    seam: &mut SeamView,
) {
    ui.strong("Seam");
    egui::Grid::new("stitch-seam")
        .num_columns(2)
        .show(ui, |ui| {
            number(ui, form, StitchField::SeamWidth, &source.tune);
            distance(ui, form, &source.tune);
        });
    // The rig's own feather, the previewed one while it is changed.
    let asked = 2.0 * rig.feather.to_degrees();
    for b in 0..2 {
        if let Some(line) = band_line(b, band_range(rig, b), asked) {
            ui.label(line);
        }
    }
    refusal_line(
        ui,
        refusal,
        &[
            SEAM_WIDTH_STEP,
            DISTANCE_STEP,
            SEAM_DRAG_STEP,
            DISTANCE_DRAG_STEP,
        ],
    );
    ui.horizontal_wrapped(|ui| {
        ui.label("Seam view");
        for (view, label) in SEAM_VIEWS {
            ui.radio_value(seam, view, label);
        }
    });
}

/// The distance (13.3's Seam line): a slider linear in q from
/// `bounds::Q_PER_M`'s 0, ∞, to its 3.34 m⁻¹, 0.3 m, and the metres
/// beside it, which are typed in, "∞" among them; both one field, a
/// change of either one change under way, kept when neither is dragged or
/// has the focus.
fn distance(ui: &mut egui::Ui, form: &mut Form<'_>, tune: &Tune) {
    let f = StitchField::Distance;
    let field = Field::Stitch(f);
    let (lo, hi) = bounds::Q_PER_M;
    let mut q = form.shown(field, tune.q_per_m);
    let l = ui.label(DISTANCE);
    let slider = ui
        .add(
            egui::Slider::new(&mut q, lo..=hi)
                .show_value(false)
                .smart_aim(false),
        )
        .labelled_by(l.id);
    ui.end_row();
    let lm = ui.label(DISTANCE_METRES);
    let mut m = metres_of_q(q).unwrap_or(f64::INFINITY);
    let metres = ui
        .add(
            egui::DragValue::new(&mut m)
                .range(1.0 / hi..=f64::INFINITY)
                .speed(stitch_speed(f))
                .custom_formatter(|m, _| {
                    if m.is_infinite() {
                        "∞".into()
                    } else {
                        format!("{m:.3}")
                    }
                })
                .custom_parser(parse_metres),
        )
        .labelled_by(lm.id);
    ui.end_row();
    let (v, changed) = if slider.changed() {
        (q, true)
    } else if metres.changed() {
        (q_of_metres(m), true)
    } else {
        (q, false)
    };
    let active = slider.dragged() || slider.has_focus() || metres.dragged() || metres.has_focus();
    let step = f.step();
    form.settle(
        field,
        v,
        changed,
        active,
        &move |d, v| (step, set_stitch(d, f, v)),
        &move |d, v| d.camera().map(|c| Action::Tune(Some(f.with(c.tune, v)))),
    );
}

/// Metres as typed: "∞" (or "inf", "infinity") for an infinite distance,
/// or a number, with or without its "m".
fn parse_metres(text: &str) -> Option<f64> {
    let t = text.trim();
    if t == "∞" || t.eq_ignore_ascii_case("inf") || t.eq_ignore_ascii_case("infinity") {
        return Some(f64::INFINITY);
    }
    t.trim_end_matches('m').trim().parse().ok()
}

/// The pane's form's actions, applied by the pane itself, never by the
/// Inspector's `apply`: a change under way to [`StitchPane::editing`]; a
/// tune to preview checked first on a clone of the project, and the
/// doc's `tune_preview` when the clone takes it; an edit through
/// [`AppState::edit`], after which the tune preview is dropped, taken or
/// refused. The Inspector's view and front previews are its own and left
/// alone.
fn apply(s: &mut AppState, actions: Vec<Action>) {
    let mut field = s.reframe.stitch.editing.map(|e| e.field);
    for a in actions {
        match a {
            Action::Editing(e) => {
                if let Some(e) = e {
                    field = Some(e.field);
                }
                s.reframe.stitch.editing = e;
            }
            Action::Tune(Some(tune)) => {
                if let Some(Field::Stitch(f)) = field {
                    preview(s, tune, f.step());
                }
            }
            Action::Tune(None) => {
                s.reframe.stitch.drag = None;
                if let Some(doc) = &mut s.reframe.doc {
                    doc.tune_preview = None;
                }
            }
            Action::Edit(label, edits) => record(s, label, &edits),
            Action::Preview(_)
            | Action::Front(_)
            | Action::Caps(_)
            | Action::Rename(_)
            | Action::MorphTo(_)
            | Action::Seek(_) => {}
        }
    }
    // A change let go elsewhere (`end_look`) needs no clone kept.
    if s.reframe.stitch.editing.is_none() {
        s.reframe.stitch.drag = None;
    }
}

/// `tune` checked by its `set_stitch` on the change's clone of the
/// project ([`Gesture::update`], one clone of the project a changed
/// frame, and one more as a change begins): taken, it is the doc's tune
/// preview and any refusal goes; refused, the last preview taken stays
/// and the refusal's words are kept under `step`.
pub(crate) fn preview(s: &mut AppState, tune: Tune, step: &'static str) {
    let r = &mut s.reframe;
    let pane = &mut r.stitch;
    let Some(doc) = r.doc.as_mut() else {
        return;
    };
    let Some(media) = doc.media().map(|m| m.id) else {
        return;
    };
    let revision = doc.project.revision();
    let drag = match &mut pane.drag {
        Some(d) if d.revision == revision && d.step == step => d,
        slot => slot.insert(Drag {
            gesture: Gesture::start(&doc.project, step, Origin::User),
            shown: doc.project.clone(),
            revision,
            step,
        }),
    };
    let edits = [Edit::SetStitch {
        media,
        tune: Some(tune),
        gains: None,
        profile: None,
    }];
    match drag.gesture.update(&mut drag.shown, &edits) {
        Ok(()) => {
            doc.tune_preview = Some(tune);
            pane.refusal = None;
        }
        Err(e) => {
            pane.refusal = Some(Refusal {
                at: step,
                words: drawable(&e.problem.message),
            });
        }
    }
}

/// `edits` as one undo step `label` through [`AppState::edit`], which
/// raises its "not done" notice for a refusal; the refusal's words, the
/// `Problem`'s from the same edits on a clone of the project, are kept
/// under `label`, and a step taken clears them. The tune preview and the
/// change's clone are dropped either way.
pub(crate) fn record(s: &mut AppState, label: &'static str, edits: &[Edit]) {
    let taken = s.edit(label, edits);
    let r = &mut s.reframe;
    r.stitch.drag = None;
    if taken {
        if !edits.is_empty() {
            r.stitch.refusal = None;
        }
    } else if let Some(doc) = &r.doc {
        let words = doc.project.clone().apply(edits).err();
        r.stitch.refusal = words.map(|e| Refusal {
            at: label,
            words: drawable(&e.problem.message),
        });
    }
    if let Some(doc) = &mut r.doc {
        doc.tune_preview = None;
    }
}

/// The least and the greatest width, in degrees, of the band where both
/// lenses weigh about block `b`'s lens, over the seam's azimuths, at the
/// rig's own q and LOD 0: what the pane shows beside that lens (the
/// project review's F025; M3 plan amendments 7 and 10; the M3.10
/// review's R3). Never 2h by formula, since [`Rig::feather_at`] shrinks h
/// where the band would pass the mask, and never one figure, since a tilt
/// between the lenses' axes widens the band on one side of the seam and
/// narrows it on the other.
///
/// Under [`Rig::weights`] lens k weighs a direction while its θ on the
/// parallax-corrected ray ([`Rig::ray`]) is under its band's centre
/// ([`Rig::band_centre`]) plus its own half width, `feather_at(k, 0)`,
/// and the weights are normalised, so both lenses weigh where both are
/// under. For a centre on its lens's axis that edge E_k on the ray is a
/// cone about the axis among the rig's directions too, of the half angle
/// α_k at which the corrected ray reaches E_k: sin(α_k − E_k) = −s_k sin
/// E_k, s_k being q times the centre's part along the axis, so that α_k
/// is 90° at the band's centre. Two caps of half angles α_0 and α_1
/// about axes τ from opposite overlap, along a great circle through
/// either axis, by α_0 + α_1 − 180° less τ where the axes lean towards
/// each other and plus τ where they lean apart, and by a width between
/// at every other azimuth: the range's two ends, never under 0, the same
/// about either lens. With opposite axes both ends are h_0 + h_1, and 2h
/// where `feather_at` shrinks neither. The X5's stored axes miss being
/// opposite by about 0.57°, and a lens's yaw or pitch in the tune tilts
/// its axis further (`Rig::build` folds the tune into the lens's
/// rotation), so a tilt past h_0 + h_1 leaves azimuths where the lenses
/// switch hard, with no band, as the least of 0 says.
///
/// A centre off its axis tips that cone. Lens k's centre lies p_k across
/// its axis: 2.2 mm on synth's X5-like rig, and other than that where the
/// tune's yaw or pitch turns an axis and not the centre (lens B's 1.6 mm
/// and 5.6 mm with the lenses yawed 6.5° apart one way and the other). To
/// first order in q p_k the edge is a circle of the same half angle about
/// the axis tipped towards that part by β_k = q p_k cos E_k / (r_k + s_k
/// cos E_k), r_k = |d − q c_k| at the edge, so away from it where E_k is
/// past 90°, and the range is taken about the tipped axes. Left out, the
/// tip puts the greatest end 0.10° to 0.12° short of the weights' at
/// 3.34 m⁻¹ on lenses yawed 6.5° apart near the coverage rule's bound;
/// what the first order leaves out was under 0.001° on every tune its
/// test holds, against a sweep of the weights every 0.5° of azimuth.
///
/// That is the whole of it unless `feather_at`'s 0.5° floor passes a
/// lens's room, where its mask ends short of its feather: a tune
/// `validate` takes, since its feather's bound, min(θ_max, θ_frame) − 90°,
/// holds neither δ_b nor the margin (at q = 3.34 m⁻¹, a θ_max of 93° on
/// lens A with a 3° feather is one, on synth's X5-like rig as on 11.5's
/// fixture, where its room is −0.61°).
/// There [`Rig::covers`] ends that lens's weight before its feather does,
/// so the lens reaches only its room, less than nothing where its mask
/// ends short of its band's centre. Sphere has no method that gives that
/// room, so this is a copy of `feather_at`'s own term (sphere's
/// `rig.rs`, `feather_at`), read from the rig's public fields:
/// min(θ_max, θ_frame) less the margin over
/// [`band_texels_per_radian`](spherecut_sphere::rig::RigLens::band_texels_per_radian)
/// less the band's centre. `covers` cuts at θ_max less the margin over
/// [`texels_per_radian`](spherecut_sphere::rig::RigLens::texels_per_radian), and
/// at the slot's footprint, so the copy is where the weights end only
/// where θ_max binds on a slope that falls towards θ_max, as on synth's
/// X5-like lenses, whose two slopes are the same number; where the slope
/// rises or the frame binds, the clipped width can fall short of the
/// weights'. A method of sphere's beside `feather_at` that gives a lens's
/// reach past its band's centre would take this copy's place, and is
/// sphere's to add. It is arithmetic on the rig's fields alone, with no
/// sweep, so the pane finds it every pass; `b` is 0 or 1.
pub fn band_range(rig: &Rig, b: usize) -> (f64, f64) {
    ends(rig, b, true)
}

/// [`band_range`], with each edge's circle tipped by its centre's part
/// across its axis where `tip` holds, and drawn about the lens's own axis
/// where it doesn't: the band as the M3.10 review's R3 first gave it, its
/// test's control.
fn ends(rig: &Rig, b: usize, tip: bool) -> (f64, f64) {
    // Block k's edge among the rig's directions: the half angle of its
    // circle, and the axis that circle is drawn about.
    let edge = |k: usize| {
        let lens = &rig.lenses[k];
        let axis = lens.lens_from_rig.inverse() * DVec3::Z;
        // Rig::feather_at's room, copied: sphere gives no method for it.
        let room = lens.theta_max.min(lens.theta_frame)
            - rig.margin_texels / lens.band_texels_per_radian
            - rig.band_centre(k);
        let on_ray = rig.band_centre(k) + rig.feather_at(k, 0.0).min(room);
        let along = lens.centre_m.dot(axis);
        let s = rig.q * along;
        let alpha = on_ray - (s * on_ray.sin()).clamp(-1.0, 1.0).asin();
        // The centre's part across the axis tips the circle, by β to
        // first order in q p: towards that part where cos E > 0, away
        // where the edge lies past 90°.
        let across = lens.centre_m - along * axis;
        let p = across.length();
        let reach = (1.0 - 2.0 * s * alpha.cos() + s * s).sqrt();
        let beta = rig.q * p * on_ray.cos() / (reach + s * on_ray.cos());
        let tipped = if tip && p > 0.0 && beta.is_finite() {
            axis * beta.cos() + across / p * beta.sin()
        } else {
            axis
        };
        (alpha, tipped)
    };
    let ((alpha_b, axis_b), (alpha_o, axis_o)) = (edge(b), edge(1 - b));
    let tilt = axis_b.angle_between(-axis_o);
    let overlap = alpha_b + alpha_o - std::f64::consts::PI;
    let deg = |w: f64| w.max(0.0).to_degrees();
    (deg(overlap - tilt), deg(overlap + tilt))
}

/// The line the pane shows of block `b`'s band, `range` as
/// [`band_range`] gives it, where either end parts from the width
/// `asked` by 0.005° or more: its label from [`BANDS`] and the two ends
/// ("Band about lens A: 9.43° to 10.57°"), one figure where they meet,
/// with [`NO_BAND_SOMEWHERE`] after them where the least is 0, and
/// [`NO_BAND`] in their place where the greatest is. `None` where both
/// ends are the width asked for. Each "is" is to the label's 0.01°: an
/// end under 0.005° is 0, as it prints.
pub fn band_line(b: usize, range: (f64, f64), asked: f64) -> Option<String> {
    const HALF_A_HUNDREDTH: f64 = 0.005;
    let (least, greatest) = range;
    if (least - asked).abs() < HALF_A_HUNDREDTH && (greatest - asked).abs() < HALF_A_HUNDREDTH {
        return None;
    }
    let label = BANDS[b.min(1)];
    if greatest < HALF_A_HUNDREDTH {
        return Some(format!("{label}: {NO_BAND}"));
    }
    let widths = if greatest - least < HALF_A_HUNDREDTH {
        format!("{least:.2}°")
    } else {
        format!("{least:.2}° to {greatest:.2}°")
    };
    Some(if least >= HALF_A_HUNDREDTH {
        format!("{label}: {widths}")
    } else {
        format!("{label}: {widths}; {NO_BAND_SOMEWHERE}")
    })
}

/// The stitch distance `m`, in metres, as q = 1/D in m⁻¹, the unit the
/// tune stores it in ([`Tune::q_per_m`](spherecut_sphere::rig::Tune::q_per_m)):
/// 0 for an infinite distance (13.3's Seam line, whose slider is linear
/// in q). It is held within `bounds::Q_PER_M`, so that a distance closer
/// than 0.3 m, 0 or less among them, is the closest, 3.34 m⁻¹.
pub fn q_of_metres(m: f64) -> f64 {
    let (lo, hi) = bounds::Q_PER_M;
    if m > 0.0 { (1.0 / m).clamp(lo, hi) } else { hi }
}

/// The stitch distance in metres for `q` in m⁻¹, as the pane shows it
/// (13.3's Seam line): `None` for q = 0, an infinite distance, which the
/// pane shows as ∞, and for a q under 0, which `validate` refuses.
pub fn metres_of_q(q: f64) -> Option<f64> {
    (q > 0.0).then(|| 1.0 / q)
}

/// Advanced's lines (M3 plan 13.3): each convention a [`Geometry`] holds,
/// by its name, with what `g` holds for it, read from the type and from
/// `g` and never from a list written beside them. The geometry is taken
/// apart field by field, so that a convention added to the type is a
/// line missing here until it is given one; its status and its evidence
/// aren't conventions, and the pane shows them above. Each value is
/// [`convention_word`]'s.
pub fn convention_lines(g: &Geometry) -> Vec<(&'static str, String)> {
    let Geometry {
        binding,
        canvas,
        extrinsics,
        turn,
        tz,
        upright,
        generation,
        v6,
        status: _,
        evidence: _,
    } = g;
    vec![
        (BINDING, convention_word(binding)),
        (CANVAS, convention_word(canvas)),
        (EXTRINSICS, convention_word(extrinsics)),
        (TURN, convention_word(turn)),
        (TZ, convention_word(tz)),
        (UPRIGHT, convention_word(upright)),
        (GENERATION, convention_word(generation)),
        (V6, convention_word(v6)),
    ]
}

/// A convention's value as the pane words it, from what a project file
/// holds of it: its own name for a name ("reversed", "c", "as_stored"),
/// its number for a number (an upright of "90", a sign of "-1"), a list's
/// items between commas, "none" for an absent part, and a value with
/// parts as each part's name and value between semicolons, a part with
/// parts of its own in brackets: a fitted canvas map is "fitted (scale
/// 1.0125)".
pub fn convention_word<T: Serialize + ?Sized>(v: &T) -> String {
    serde_json::to_value(v).map_or_else(|e| e.to_string(), |v| plain(&v))
}

/// [`convention_word`] of a JSON value.
fn plain(v: &serde_json::Value) -> String {
    use serde_json::Value;
    match v {
        Value::Null => "none".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Object(parts) => parts
            .iter()
            .map(|(k, v)| match v {
                Value::Array(_) | Value::Object(_) => format!("{k} ({})", plain(v)),
                _ => format!("{k} {}", plain(v)),
            })
            .collect::<Vec<_>>()
            .join("; "),
    }
}

#[cfg(test)]
mod tests {
    use glam::{DQuat, DVec3};
    use proptest::test_runner::{Config, TestCaseError, TestRunner};
    use spherecut_boundary::{geometry, sphere_rig};
    use spherecut_core::project::bounds;
    use spherecut_sphere::rig::{CanvasMap, Extrinsics, Geometry, QuarterTurn, Rig, Tune};
    use spherecut_synth::lens::{X5_LIKE_SIDE, x5_like, x5_like_planted};
    use spherecut_testkit::control::must_fail;

    use super::{
        BANDS, NO_BAND, NO_BAND_SOMEWHERE, PER_METRE, StitchField, band_line, band_range,
        convention_lines, convention_word, drawable, ends, metres_of_q, q_of_metres,
    };

    /// Whether egui's own fonts, as a window has them, hold a glyph for
    /// each of `words`' characters in the body's font: those they lack.
    fn drawable_by_egui(words: &str) -> Result<(), String> {
        let ctx = egui::Context::default();
        // One pass loads the fonts; its textures go nowhere.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let id = egui::TextStyle::Body.resolve(&ctx.global_style());
        let lacking: Vec<char> =
            ctx.fonts_mut(|f| words.chars().filter(|c| !f.has_glyph(&id, *c)).collect());
        if lacking.is_empty() {
            Ok(())
        } else {
            Err(format!("no glyph for {lacking:?} in {words:?}"))
        }
    }

    /// The pane's units and core's words with q's unit are drawn with
    /// glyphs egui's own fonts have (M3.13's fix round, the pane
    /// rendered): every field's suffix, [`PER_METRE`] among them, and
    /// the bound on q's words and the coverage rule's, [`drawable`],
    /// "m⁻¹" written "/m". Control: core's words as written.
    #[test]
    fn the_units_and_refusals_are_drawn_with_egui_s_own_glyphs() {
        let mut fields = vec![StitchField::SeamWidth, StitchField::Distance];
        fields.extend(StitchField::of_lens(0));
        fields.extend(StitchField::of_lens(1));
        for f in fields {
            drawable_by_egui(f.range().1).unwrap();
        }
        assert_eq!(StitchField::Distance.range().1, PER_METRE);
        let bound = "media 1's source.tune.q_per_m of 5 m⁻¹ is outside 0 m⁻¹ to 3.34 m⁻¹";
        let coverage = "media 1's source.tune leaves directions covered by neither lens at q = \
                        3.3333333333333335 m⁻¹: the lenses' masks hold caps";
        for words in [bound, coverage] {
            let shown = drawable(words);
            drawable_by_egui(&shown).unwrap();
            assert!(!shown.contains('⁻'), "{shown}");
            eprintln!("{shown}");
        }
        let why = must_fail("core's words as written", drawable_by_egui(coverage));
        eprintln!("core's words: {why}");
    }

    /// The distance's round trip over every q `validate` takes, through
    /// `to_metres` in place of [`metres_of_q`]: q back within 1e-12 for q
    /// above 0, and q = 0 an infinite distance both ways.
    fn round_trips(to_metres: fn(f64) -> Option<f64>) -> impl Fn(f64) -> Result<(), TestCaseError> {
        move |q| {
            let back = q_of_metres(to_metres(q).unwrap_or(f64::INFINITY));
            if q > 0.0 {
                proptest::prop_assert!((back - q).abs() <= 1e-12, "{q} m⁻¹ came back as {back}");
            } else {
                proptest::prop_assert_eq!(to_metres(q), None);
                proptest::prop_assert_eq!(back, 0.0);
            }
            Ok(())
        }
    }

    /// q and the metres shown turn into each other (13.3's Seam line): a
    /// property over `bounds::Q_PER_M`, at `PROPTEST_CASES` cases, its
    /// failures kept beside this file as the `proptest!` macro keeps
    /// them; and 0 is ∞ both ways. Control: a conversion that rounds the
    /// metres to 3 places, run as the same property with nothing kept.
    #[test]
    fn q_and_metres_round_trip() {
        let qs = bounds::Q_PER_M.0..=bounds::Q_PER_M.1;
        let kept = Config {
            source_file: Some(file!()),
            ..Config::default()
        };
        if let Err(e) = TestRunner::new(kept).run(&qs, round_trips(metres_of_q)) {
            panic!("{e}");
        }
        assert_eq!(metres_of_q(0.0), None);
        assert_eq!(q_of_metres(f64::INFINITY), 0.0);
        let rounded = |q: f64| metres_of_q(q).map(|m: f64| (m * 1000.0).round() / 1000.0);
        let forgotten = Config {
            failure_persistence: None,
            ..Config::default()
        };
        must_fail(
            "the metres rounded to 3 places",
            TestRunner::new(forgotten).run(&qs, round_trips(rounded)),
        );
    }

    /// A degree, in radians.
    const DEG: f64 = std::f64::consts::PI / 180.0;

    /// synth's X5-like camera under the conventions synth plants in it,
    /// rung 1's, at `tune`, as sphere builds it through the boundary: the
    /// rig M3.7's band was measured on.
    fn x5_rig(tune: &Tune) -> Rig {
        sphere_rig(&x5_like(), &x5_like_planted(), tune, 0, [X5_LIKE_SIDE; 2]).unwrap()
    }

    /// The width, in degrees, of the band where both lenses weigh more
    /// than 0 under [`Rig::weights`] at LOD 0, across the seam at every
    /// 10° of azimuth about lens `b`'s axis: along the great circle from
    /// the direction square to that axis towards it, a scan every 0.1°
    /// from 60° away to 60° towards it for a direction where both weigh,
    /// and from there each end of the band found by bisection to 1e-10
    /// rad. 0 at an azimuth where the scan finds none. 60° holds a band
    /// on lenses tilted apart by as much as `validate` lets the tune tilt
    /// them, 15° each, with its widest feather. Written for this test, as
    /// sphere's tests' own `band_widths` is for theirs, and sharing
    /// nothing with [`band_range`].
    fn swept(rig: &Rig, b: usize) -> Vec<f64> {
        const REACH: f64 = 60.0;
        let to_rig = rig.lenses[b].lens_from_rig.inverse();
        let axis = to_rig * DVec3::Z;
        let both = |d: DVec3| {
            let w = rig.weights(d, [0.0; 2]);
            w[0] > 0.0 && w[1] > 0.0
        };
        (0..36)
            .map(|j| {
                let phi = f64::from(j) * 10.0 * DEG;
                let across = to_rig * DVec3::new(phi.cos(), phi.sin(), 0.0);
                let at = |t: f64| t.cos() * across + t.sin() * axis;
                let steps = (REACH * 10.0) as i32;
                let Some(inside) = (-steps..=steps)
                    .map(|i| f64::from(i) * 0.1 * DEG)
                    .find(|&t| both(at(t)))
                else {
                    return 0.0;
                };
                let end = |towards: f64| {
                    let (mut inside, mut outside) = (inside, towards * REACH * DEG);
                    while (outside - inside).abs() > 1e-10 {
                        let mid = 0.5 * (inside + outside);
                        if both(at(mid)) {
                            inside = mid;
                        } else {
                            outside = mid;
                        }
                    }
                    inside
                };
                (end(1.0) - end(-1.0)) / DEG
            })
            .collect()
    }

    /// The least, the mean and the greatest of `widths`.
    fn spread(widths: &[f64]) -> (f64, f64, f64) {
        let least = widths.iter().copied().fold(f64::INFINITY, f64::min);
        let greatest = widths.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let mean = widths.iter().sum::<f64>() / widths.len() as f64;
        (least, mean, greatest)
    }

    /// `shown`, the least and the greatest width the pane would show
    /// about lens `b`, against the least and the greatest of the widths
    /// swept about that lens, each within 0.1°.
    fn within_the_sweep(rig: &Rig, b: usize, shown: (f64, f64)) -> Result<(), String> {
        let (least, _, greatest) = spread(&swept(rig, b));
        if (shown.0 - least).abs() <= 0.1 && (shown.1 - greatest).abs() <= 0.1 {
            Ok(())
        } else {
            Err(format!(
                "{:.4}° to {:.4}° shown about lens {b}, {least:.4}° to {greatest:.4}° swept",
                shown.0, shown.1
            ))
        }
    }

    /// The angle, in degrees, by which the lenses' axes miss being
    /// opposite, from the rig's own rotations.
    fn tilt(rig: &Rig) -> f64 {
        let axis = |b: usize| rig.lenses[b].lens_from_rig.inverse() * DVec3::Z;
        axis(0).angle_between(-axis(1)) / DEG
    }

    /// One width, in degrees, given the tilt's spread about it, never
    /// under 0: what a rule that gets the tilt right and the width wrong
    /// would show.
    fn tilted(rig: &Rig, width: f64) -> (f64, f64) {
        let t = tilt(rig);
        ((width - t).max(0.0), width + t)
    }

    /// Each lens's 2 × `feather_at`, in degrees.
    fn own(rig: &Rig) -> [f64; 2] {
        [0, 1].map(|b| 2.0 * rig.feather_at(b, 0.0) / DEG)
    }

    /// `band_range` and the sweep about lens 0 of `rig`, printed.
    fn print(what: &str, rig: &Rig) {
        let (least, mean, greatest) = spread(&swept(rig, 0));
        let (lo, hi) = band_range(rig, 0);
        eprintln!(
            "{what}: the axes {:.4}° from opposite; feather_at {:.4}° and {:.4}°; band_range \
             {lo:.4}° to {hi:.4}°; swept {least:.4}° to {greatest:.4}°, {mean:.4}° on average",
            tilt(rig),
            rig.feather_at(0, 0.0) / DEG,
            rig.feather_at(1, 0.0) / DEG,
        );
    }

    /// The band the pane shows is the width the weights give, its least
    /// and its greatest over the seam's azimuths (F025; the review's "the
    /// blend width at q = 3.34 equals the shown width"; the M3.10 review's
    /// R3), on the X5-like rig, whose stored axes miss being opposite by
    /// about 0.57°: at q = 3.34 m⁻¹ and h = 5°; at θ_max 95° on both
    /// lenses, where `feather_at` is under the feather; at θ_max 95° and
    /// 100°, where the two lenses' `feather_at` part, about either lens; at
    /// θ_max 91° and 110° with h = 1° and at θ_max 93° and 100° with h =
    /// 3°, where lens A's mask ends short of its band's centre and the
    /// feather's 0.5° floor would claim a band the weights don't give, each
    /// a feather within `validate`'s bound, min(θ_max, θ_frame) − 90°,
    /// which `band_range`'s copy of `feather_at`'s room is held by here;
    /// and with lens B's yaw raised, which tilts its axis against lens A's
    /// (`Rig::build` folds a lens's tune into its rotation): by 3° at h =
    /// 5° and q = 0.5 m⁻¹, where the band runs from narrower to wider than
    /// 2h round the seam, and by 8° at h = 2° and q = 0.5 m⁻¹ and by 2° at
    /// h = 0.25°, where at some azimuths it has no width at all; and at
    /// 3.34 m⁻¹, where a tilt in the tune moves each lens's centre across
    /// its axis and that tips its edge (the review of R3's fix), with the
    /// lenses yawed 6.5° apart one way and the other, the second at h = 5°
    /// and 9.5°, near the coverage rule's bound, and with lens A pitched
    /// 8°. Each tune's yaw and feather are within `validate`'s bounds, the
    /// last four by its feather's bound and coverage rule too, and the
    /// window test stores the 8° one. Controls, each a band a rule gets
    /// wrong, the first three as the tilt's spread about a width: 2 × the
    /// feather on the second tune (a pane showing 2h); 2 × the smaller
    /// `feather_at` on the third; the two `feather_at` summed on the
    /// floor's two; on the
    /// tilted tunes, h_0 + h_1 as one figure at both ends, the band as the
    /// pane gave it before R3; and on the two near the bound, each edge
    /// about its lens's own axis, the band as R3's fix first gave it. And
    /// the coverage rule's copy refuses the lenses yawed 6.8° apart.
    #[test]
    fn the_band_shown_is_the_width_the_weights_give() {
        let at = |q: f64, h: f64, theta: [f64; 2]| {
            let mut t = Tune {
                feather_deg: h,
                q_per_m: q,
                ..Tune::default()
            };
            for (lens, theta) in t.lenses.iter_mut().zip(theta) {
                lens.theta_max_deg = theta;
            }
            t
        };
        for q in [0.0, 0.5, 3.34] {
            let rig = x5_rig(&at(q, 5.0, [100.0; 2]));
            print(
                &format!("x5_like at q = {q} m⁻¹, h = 5° (M3.7: 10.0522° on average at 3.34)"),
                &rig,
            );
        }
        let closest = x5_rig(&at(3.34, 5.0, [100.0; 2]));
        for b in 0..2 {
            within_the_sweep(&closest, b, band_range(&closest, b)).unwrap();
        }

        let short = at(3.34, 5.0, [95.0; 2]);
        let rig = x5_rig(&short);
        let [own_a, own_b] = own(&rig);
        print(
            &format!("θ_max 95° on both at 3.34 m⁻¹, 2 × feather_at {own_a:.4}° and {own_b:.4}°"),
            &rig,
        );
        assert!(
            rig.feather_at(0, 0.0) < rig.feather - 0.1 * DEG,
            "feather_at isn't shrunk"
        );
        for b in 0..2 {
            within_the_sweep(&rig, b, band_range(&rig, b)).unwrap();
        }
        must_fail(
            "2 × the feather shown",
            within_the_sweep(&rig, 0, tilted(&rig, 2.0 * short.feather_deg)),
        );

        let parted = x5_rig(&at(3.34, 5.0, [95.0, 100.0]));
        let [own_a, own_b] = own(&parted);
        print(
            &format!("θ_max 95° and 100° at 3.34 m⁻¹, 2 × feather_at {own_a:.4}° and {own_b:.4}°"),
            &parted,
        );
        assert!(
            (own_a - own_b).abs() > 0.2,
            "the lenses' feather_at don't part"
        );
        for b in 0..2 {
            within_the_sweep(&parted, b, band_range(&parted, b)).unwrap();
        }
        must_fail(
            "2 × the smaller feather_at shown",
            within_the_sweep(&parted, 0, tilted(&parted, own_a.min(own_b))),
        );

        for (h, theta) in [(1.0, [91.0, 110.0]), (3.0, [93.0, 100.0])] {
            let floor = x5_rig(&at(3.34, h, theta));
            let summed = (floor.feather_at(0, 0.0) + floor.feather_at(1, 0.0)) / DEG;
            print(
                &format!(
                    "θ_max {}° and {}° at 3.34 m⁻¹, h = {h}°, the two feather_at summed \
                     {summed:.4}°",
                    theta[0], theta[1]
                ),
                &floor,
            );
            assert!(
                h <= theta[0] - 90.0 && floor.feather_at(0, 0.0) > 0.5 * DEG - 1e-12,
                "lens A's feather isn't at the floor under validate's bound"
            );
            for b in 0..2 {
                within_the_sweep(&floor, b, band_range(&floor, b)).unwrap();
            }
            must_fail(
                "the two feather_at summed",
                within_the_sweep(&floor, 0, tilted(&floor, summed)),
            );
        }

        for (h, q, yaw, none_somewhere) in [
            (5.0, 0.5, 3.0, false),
            (2.0, 0.5, 8.0, true),
            (0.25, 0.5, 2.0, true),
        ] {
            let mut tune = at(q, h, [100.0; 2]);
            tune.lenses[1].ypr_deg[0] = yaw;
            assert!(
                yaw <= bounds::YPR_DEG && h <= bounds::FEATHER_DEG.1,
                "a tune past validate's bounds"
            );
            let rig = x5_rig(&tune);
            print(
                &format!("lens B yawed {yaw}° at q = {q} m⁻¹, h = {h}°"),
                &rig,
            );
            let (least, _, greatest) = spread(&swept(&rig, 0));
            assert!(
                greatest - least > yaw,
                "the band doesn't part round the seam: {least:.4}° to {greatest:.4}°"
            );
            assert_eq!(least == 0.0, none_somewhere, "{least:.4}° at the narrowest");
            for b in 0..2 {
                within_the_sweep(&rig, b, band_range(&rig, b)).unwrap();
            }
            let one = (rig.feather_at(0, 0.0) + rig.feather_at(1, 0.0)) / DEG;
            must_fail(
                "h_0 + h_1 at both ends, the band before R3",
                within_the_sweep(&rig, 0, (one, one)),
            );
        }

        let tilted_at = |h: f64, ypr: [[f64; 3]; 2]| {
            let mut tune = at(3.34, h, [100.0; 2]);
            for (lens, ypr) in tune.lenses.iter_mut().zip(ypr) {
                lens.ypr_deg = ypr;
            }
            x5_rig(&tune)
        };
        let apart = [[-6.5, 0.0, 0.0], [6.5, 0.0, 0.0]];
        for (what, h, ypr, near_the_bound) in [
            (
                "lens A yawed 6.5° and lens B −6.5°",
                5.0,
                [[6.5, 0.0, 0.0], [-6.5, 0.0, 0.0]],
                false,
            ),
            ("lens A yawed −6.5° and lens B 6.5°", 5.0, apart, true),
            ("lens A yawed −6.5° and lens B 6.5°", 9.5, apart, true),
            ("lens A pitched 8°", 5.0, [[0.0, 8.0, 0.0], [0.0; 3]], false),
        ] {
            let rig = tilted_at(h, ypr);
            print(&format!("{what} at 3.34 m⁻¹, h = {h}°"), &rig);
            validate_takes(&rig).unwrap();
            for b in 0..2 {
                within_the_sweep(&rig, b, band_range(&rig, b)).unwrap();
            }
            if near_the_bound {
                let (lo, hi) = ends(&rig, 0, false);
                eprintln!("  about the lenses' own axes: {lo:.4}° to {hi:.4}°");
                must_fail(
                    "each edge about its lens's own axis, its centre's part across left out",
                    within_the_sweep(&rig, 0, (lo, hi)),
                );
            }
        }
        must_fail(
            "a tilt past the coverage rule's bound",
            validate_takes(&tilted_at(5.0, [[-6.8, 0.0, 0.0], [6.8, 0.0, 0.0]])),
        );
    }

    /// Whether `validate` takes the tune `rig` was built at, by the two
    /// rules a tilt or a feather here could pass (core's `check_rig`,
    /// copied, since it is private): the feather at most max(0, min(θ_max,
    /// θ_frame) − 90°) on each lens, and the coverage rule, each lens's
    /// mask holding a cap of min(θ_max, θ_frame) − asin(min(1, q |c_b|))
    /// about its axis and the two caps summing to 360° less the angle
    /// between the axes or more. θ_frame scales with the side, so the
    /// rig's slots give `validate`'s caps.
    fn validate_takes(rig: &Rig) -> Result<(), String> {
        let held = |b: usize| {
            let lens = &rig.lenses[b];
            lens.theta_max.min(lens.theta_frame)
        };
        for b in 0..2 {
            let bound = (held(b) - 90.0 * DEG).max(0.0);
            if rig.feather > bound {
                return Err(format!(
                    "a feather of {:.3}° past lens {b}'s {:.3}°",
                    rig.feather / DEG,
                    bound / DEG
                ));
            }
        }
        let cap = [0, 1].map(|b| {
            let parallax = (rig.q * rig.lenses[b].centre_m.length()).min(1.0).asin();
            held(b) - parallax
        });
        let axis = |b: usize| rig.lenses[b].lens_from_rig.inverse() * DVec3::Z;
        let need = 2.0 * std::f64::consts::PI - axis(0).angle_between(axis(1));
        if cap[0] + cap[1] >= need {
            Ok(())
        } else {
            Err(format!(
                "caps of {:.3}° and {:.3}°, short of {:.3}°",
                cap[0] / DEG,
                cap[1] / DEG,
                need / DEG
            ))
        }
    }

    /// Whether [`band_line`] gives `range` about lens `b`, at the width
    /// `asked`, as `want`.
    fn line_is(b: usize, range: (f64, f64), asked: f64, want: Option<&str>) -> Result<(), String> {
        let got = band_line(b, range, asked);
        if got.as_deref() == want {
            Ok(())
        } else {
            Err(format!("{range:?} at {asked}°: {got:?}, where {want:?}"))
        }
    }

    /// The band's line says each range as it prints, to the label's
    /// 0.01°, at every arm of [`band_line`] (the M3.10 review of R3's
    /// fix): no band at all, by 0 or by an end under 0.005°; one figure
    /// where the ends meet; no line where both are the width asked; a
    /// range; and a range whose least is 0, or under 0.005° and printed
    /// 0.00°, with [`NO_BAND_SOMEWHERE`]. Each case's control is a range
    /// just past its arm, given the same line: a greatest of 0.01°, ends
    /// 0.01° apart, a greatest 0.01° past the width asked, ends 0.004°
    /// apart, and a least of 0.01° or of 0.005°, which prints 0.01°.
    #[test]
    fn the_band_line_says_each_range_as_it_prints() {
        let [a, b] = BANDS;
        let none = format!("{a}: {NO_BAND}");
        let one = format!("{b}: 3.00°");
        let range = format!("{a}: 9.43° to 9.44°");
        let somewhere = format!("{a}: 0.00° to 12.55°; {NO_BAND_SOMEWHERE}");
        for (what, lens, range, asked, want, past) in [
            ("no band", 0, (0.0, 0.0), 10.0, Some(&none), (0.0, 0.01)),
            (
                "no band to 0.01°",
                0,
                (0.0, 0.004),
                10.0,
                Some(&none),
                (0.0, 0.01),
            ),
            ("one figure", 1, (3.0, 3.0), 10.0, Some(&one), (3.0, 3.01)),
            (
                "the width asked",
                0,
                (10.0, 10.0),
                10.0,
                None,
                (10.0, 10.01),
            ),
            (
                "the width asked to 0.01°",
                0,
                (9.996, 10.004),
                10.0,
                None,
                (10.0, 10.01),
            ),
            (
                "a range",
                0,
                (9.43, 9.44),
                10.0,
                Some(&range),
                (9.43, 9.434),
            ),
            (
                "none somewhere",
                0,
                (0.0, 12.55),
                4.0,
                Some(&somewhere),
                (0.01, 12.55),
            ),
            (
                "none somewhere to 0.01°",
                0,
                (0.003, 12.55),
                4.0,
                Some(&somewhere),
                (0.005, 12.55),
            ),
        ] {
            let want = want.map(String::as_str);
            if let Err(e) = line_is(lens, range, asked, want) {
                panic!("{what}: {e}");
            }
            must_fail(
                &format!("{what}'s line given {past:?}"),
                line_is(lens, past, asked, want),
            );
        }
    }

    /// The lines [`convention_lines`] should print of `g`, each formatted
    /// here from `g`'s own field.
    fn lines_of(g: &Geometry) -> Vec<(&'static str, String)> {
        vec![
            (super::BINDING, convention_word(&g.binding)),
            (super::CANVAS, convention_word(&g.canvas)),
            (super::EXTRINSICS, convention_word(&g.extrinsics)),
            (super::TURN, convention_word(&g.turn)),
            (super::TZ, convention_word(&g.tz)),
            (super::UPRIGHT, convention_word(&g.upright)),
            (super::GENERATION, convention_word(&g.generation)),
            (super::V6, convention_word(&g.v6)),
        ]
    }

    /// Whether `lines` are `g`'s.
    fn printed(lines: &[(&'static str, String)], g: &Geometry) -> Result<(), String> {
        let want = lines_of(g);
        if lines == want.as_slice() {
            Ok(())
        } else {
            Err(format!("{lines:?}, where {want:?}"))
        }
    }

    /// Advanced's lines print what the geometry holds, one line a
    /// convention: for synth's planted geometry, stored extrinsics, and
    /// for a fitted one, whose canvas map's scale and extrinsics' rotation
    /// and translation show as they are. Control: a geometry with another
    /// upright given to the first's lines.
    #[test]
    fn convention_lines_print_what_the_geometry_holds() {
        let stored = geometry(&x5_like_planted(), x5_like().generation());
        let fitted = Geometry {
            canvas: CanvasMap::Fitted { scale: 1.0125 },
            extrinsics: Extrinsics::Fitted {
                relative: DQuat::from_rotation_y(std::f64::consts::PI),
                translation_m: DVec3::new(0.0, 0.0, -0.0315),
            },
            ..stored.clone()
        };
        for g in [&stored, &fitted] {
            let lines = convention_lines(g);
            eprintln!("{lines:#?}");
            printed(&lines, g).unwrap();
        }
        assert_eq!(
            convention_lines(&stored).len(),
            8,
            "a line for each of 8 conventions"
        );
        assert!(convention_lines(&fitted)[1].1.contains("1.0125"));
        let other = QuarterTurn::all().find(|&u| u != stored.upright).unwrap();
        let turned = Geometry {
            upright: other,
            ..stored.clone()
        };
        must_fail(
            "another upright's lines",
            printed(&convention_lines(&turned), &stored),
        );
    }
}
