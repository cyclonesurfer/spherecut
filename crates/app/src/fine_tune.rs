//! The seam drag, Measure seam and Estimate distance (M3 plan 13.4; D70):
//! the gestures that turn lens B and set the distance in one undo step
//! each, and the two jobs, which never make the UI wait. Measure seam
//! draws its strips from the viewer's slots into targets of its own and
//! reads them back on a worker; Estimate distance decodes on a worker and
//! stands aside while the viewer plays, before each frame it decodes, on
//! a pace of its own beside the export's. Its fit, which follows, doesn't
//! stand aside: play pressed then shows [`WAITING`] while the fit runs on.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use glam::{DQuat, DVec2, DVec3};
use spherecut_core::project::{DualFisheye, Edit, History, MediaId, bounds};
use spherecut_core::video::{ColorInfo, PixelLayout, PlaneData, VideoPlanes};
use spherecut_core::{Rational, Rounding, StopToken, Time};
use spherecut_export::Pace;
use spherecut_media::backend::{
    NextFrame, SeekMode, SeekOutcome, VideoDecode, VideoFrame, VideoRequest,
};
use spherecut_media::seek::FfmpegVideo;
use spherecut_render::seam::fit::FramePair;
use spherecut_render::seam::fit::distance::{
    Distance, DistanceError, DistanceInput, DistanceTest, sector_q_with,
};
use spherecut_render::seam::{self, Reading, RigBuild, bin_shifts, tier_for};
use spherecut_render::still::SlotStrips;
use spherecut_render::{Gpu, GpuFrame};
use spherecut_sphere::grab::{self, GrabStart};
use spherecut_sphere::perspective::Lens;
use spherecut_sphere::rig::{Calibration, Geometry, Rig, Tune};

use crate::app::AppState;
use crate::jobs::{Job, Poll, Threads};
use crate::stitch::StitchPane;
use crate::viewer::ViewerSource;

/// The undo step of an Alt-drag of lens B at the seam.
pub const SEAM_DRAG_STEP: &str = "Drag lens B at the seam";
/// The undo step of a Shift+Alt drag of the distance.
pub const DISTANCE_DRAG_STEP: &str = "Drag distance";
/// The undo step of Estimate distance's answer: 13.4's "labelled with its
/// name".
pub const ESTIMATE_STEP: &str = "Estimate distance";
/// Measure seam's button.
pub const MEASURE_SEAM: &str = "Measure seam";
/// Estimate distance's button.
pub const ESTIMATE_DISTANCE: &str = "Estimate distance";
/// The button that ends Estimate distance: before its next frame,
/// decoded or fitted, or once the fit's solve in hand returns.
pub const CANCEL: &str = "Cancel";
/// The pane's line while Measure seam runs.
pub const MEASURING: &str = "Measuring the seam…";
/// The pane's line while Estimate distance runs.
pub const ESTIMATING: &str = "Estimating the distance…";
/// The pane's line while Estimate distance stands aside: 13.4's and
/// section 16's words.
pub const WAITING: &str = "Waiting while the viewer plays";
/// Why Measure seam and Estimate distance can't be pressed: the viewer
/// shows no stitched pair.
pub const NEEDS_PAIR: &str = "Needs the pair stitched in the viewer";
/// Why an estimate was dropped: the stitch it was pressed on changed
/// while it ran, by an edit, an undo or a redo of the source (its tune,
/// gains or geometry), a number of the pane's being changed, or a rig
/// built again.
pub const STITCH_CHANGED: &str = "The stitch changed while it ran: press it again";
/// Why Measure seam can't measure while the viewer plays: it reads the
/// two frames on screen, and its reading goes as soon as they move.
pub const PAUSE_TO_MEASURE: &str = "Pause to measure the seam";
/// Why Measure seam can't measure while the LRV plays in its master's
/// place (M3 plan 15): it would measure the LRV's slots, each half 832
/// pixels a side on the X5, not the master's.
pub const PROXY_MEASURE: &str = "Turn proxies off to measure the seam";
/// What Estimate distance's line adds once its step is undone, until it
/// is redone.
pub const UNDONE: &str = "(undone)";
/// What Estimate distance's line adds where its fit stopped at its bound,
/// 3 m⁻¹ (`Distance::at_bound`): a scene nearer than about 0.33 m reads
/// as 0.33 m.
pub const MAY_BE_NEARER: &str = "the fit's nearest: the scene may be nearer";

/// An Alt-press turns lens B only within this many degrees of the seam's
/// plane, the strips' band of ±8°, and where lens B sees the point;
/// elsewhere it is an ordinary look drag.
pub const NEAR_SEAM_DEG: f64 = 8.0;
/// The q drag's change in m⁻¹ for each point dragged; up is nearer.
pub const Q_PER_POINT: f64 = 0.005;
/// The least turn of lens B a seam drag's move takes, in radians; a
/// smaller one is none, and the move previews the press's tune. A move
/// back to the press solves to the identity only within rounding, and
/// `Rig::turned_tune` of that, through the Ypr round trip, left lens B's
/// roll 6e-15° off the stored 0.5° on the window tests' `rolled()`,
/// which the release then recorded as a step that changed nothing to be
/// seen (the review's T20). 1e-9 rad
/// is far under a texel (a lens image 4,000 texels across 190° spans
/// about 1,200 texels a radian, so 1.2e-6 of one) and far over
/// rounding's 1e-16.
pub const LEAST_TURN_RAD: f64 = 1e-9;
/// Estimate distance's reach either side of the current time, in
/// seconds: 13.4's ±1 s.
pub const ESTIMATE_REACH_S: f64 = 1.0;
/// How many frames of that window Estimate distance fits, spread evenly.
pub const ESTIMATE_FRAMES: usize = 5;

/// Which seam drag a press starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeamDragKind {
    /// Alt: lens B turned so that the point it shows under the cursor
    /// stays there.
    Turn,
    /// Shift+Alt, vertical: the distance, as q.
    Distance,
}

/// A seam drag under way: what it started from, so that each move is
/// measured from the press and a cancel restores the tune.
#[derive(Debug, Clone)]
pub struct SeamDrag {
    /// Which drag it is, fixed at the press: Shift or Alt let go of
    /// mid-drag changes nothing.
    kind: SeamDragKind,
    /// The source's stored tune at the press, which every move starts
    /// from.
    start_tune: Tune,
    /// The press: the rig direction under it (`world`), with the view it
    /// was taken through held for the drag.
    grab: GrabStart,
    /// The view's orientation and lens at the press, which each move's
    /// [`grab::solve_free`] solves under: the seam drag turns lens B, never
    /// the view.
    view: (DQuat, Lens),
    /// Lens B's ray under the press under the start rig
    /// ([`Rig::ray`]), in lens B's frame: its texel there is this ray's
    /// projection, which the drag keeps under the cursor.
    ray: DVec3,
    /// The pointer's height at the press, in points, for the q drag.
    y: f32,
    /// The project's revision at the press: an edit, an undo or a redo
    /// since ends the drag, unkept.
    revision: u64,
    /// The smoke driver holds the drag ([`hold_seam_drag_for_driver`]):
    /// no pointer drags it, so [`crate::app::AppState`]'s lost drags'
    /// let-go passes over it.
    driver: bool,
}

impl SeamDrag {
    /// Whether the smoke driver holds this drag.
    pub(crate) fn driver(&self) -> bool {
        self.driver
    }
}

/// Measure seam under way: its job, and what its answer is for.
#[derive(Debug)]
pub struct Measuring {
    /// The worker that draws the strips from the slots on screen, reads
    /// them back and reads the seam ([`measured`]); or why it couldn't.
    job: Job<Result<Reading, String>>,
    /// What the reading is taken of.
    key: MeasureKey,
}

/// What a reading or an estimate was taken of: a reading whose key no
/// longer holds is dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasureKey {
    /// The project's [`crate::reframe::Reframe`] generation.
    generation: u64,
    /// The media whose seam it is.
    media: MediaId,
    /// The rig's revision ([`crate::doc::Doc::rig_rev`]).
    rig_rev: u64,
    /// Both shown frames' slot and clip time, by track, as the overview's
    /// [`crate::viewer::DrawKey`] holds them.
    shown: [(usize, Time); 2],
}

/// Estimate distance under way.
#[derive(Debug)]
pub struct Estimating {
    /// The worker's run ([`estimate`]), or why it gave no distance.
    job: Job<Result<Distance, EstimateError>>,
    /// Set by Cancel: the decoders' interrupt and the fit's stop.
    cancelled: Arc<AtomicBool>,
    /// The frames the worker has decoded.
    decoded: Arc<AtomicU64>,
    /// What the estimate is taken of: its answer is taken while the
    /// generation, the media and the rig's revision hold, and the source
    /// and the tune being changed below.
    key: MeasureKey,
    /// The source as stored at the press: an edit, an undo or a redo
    /// since, of the source's tune, gains or geometry, drops the answer
    /// in the pass it lands, before the rig is built again of it and its
    /// revision moves.
    source: DualFisheye,
    /// The pane's number being changed at the press, if one was
    /// (`Doc::tune_preview`).
    preview: Option<Tune>,
    /// The rig the worker unwraps the master's own frames through: the
    /// doc's, or while the LRV plays in its master's place the same rig
    /// at the master's sides ([`crate::proxy::master_rig`]).
    rig: Rig,
}

/// Why [`estimate`] gave no distance. Its words are the pane's line.
#[derive(Debug, thiserror::Error)]
pub enum EstimateError {
    /// The fit's own error
    /// ([`spherecut_render::seam::fit::distance::sector_q`]), once the
    /// frames were read: its refusals ([`DistanceError::TooFewSectors`]
    /// and [`DistanceError::PastReach`]) are the answers it gave of them;
    /// no frames, a stop or the reference's refusal mean it gave none.
    #[error(transparent)]
    Fit(#[from] DistanceError),
    /// Cancel was pressed, or the project let go, before the fit.
    #[error("Estimate distance was cancelled")]
    Cancelled,
    /// The frames couldn't be read: a track's decoder wouldn't open, seek
    /// or decode, or the window's times couldn't be taken; in words.
    #[error("{0}")]
    Read(String),
}

/// The step Estimate distance's last answer made, followed through the
/// history so that the pane marks its line [`UNDONE`] only while the step
/// is undone (M3.13's fix round, the review's T21, and its review).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EstimateStep {
    /// The project's revision after the step (`Step::after`), which names
    /// it in the history: a revision is never given twice.
    after: u64,
    /// Whether the step was done when a pass last found it in the
    /// history ([`poll_estimate`] looks each pass, and
    /// `crate::exposure::poll` for the Exposure line's).
    pub(crate) done: bool,
}

impl EstimateStep {
    /// The step made at revision `after`, done: the Exposure line's
    /// answer's step, followed through the history as Estimate
    /// distance's is.
    pub(crate) fn new(after: u64) -> EstimateStep {
        EstimateStep { after, done: true }
    }

    /// Whether the step is done in `history`: below its cursor if the
    /// history holds it. A step it no longer holds is undone where it
    /// holds a step older than it, since steps leave its bottom only
    /// oldest first (past its limit), so this one went as an edit took
    /// its place once it was undone; with none older held, it is as a
    /// pass last found it, since a done step leaves only from the bottom
    /// and an undone one only as an edit takes its place. Only an undo or
    /// a redo of it and its leaving in the one pass would be missed.
    pub(crate) fn done_in(self, history: &History) -> bool {
        let steps = history.steps();
        match steps.iter().position(|s| s.after == self.after) {
            Some(i) => i < history.cursor(),
            None if steps.first().is_some_and(|s| s.after < self.after) => false,
            None => self.done,
        }
    }
}

/// Whether the rig direction `d` is near the seam: within
/// [`NEAR_SEAM_DEG`] of the seam's plane, the rig frame's z = 0
/// (`spherecut_render::seam`), and where lens B (block 1) sees it.
fn near_seam(rig: &Rig, d: DVec3) -> bool {
    let off = d.normalize().z.clamp(-1.0, 1.0).asin().to_degrees().abs();
    off <= NEAR_SEAM_DEG && rig.texel(1, d).is_some()
}

/// Starts a seam drag of `kind` at the frame point `p`, as
/// [`crate::viewer::frame_point`] gives it, with the pointer's height `y`
/// in points for the q drag, if the window is stitched and `p` is near
/// the seam ([`NEAR_SEAM_DEG`]); false leaves the press to the look drag.
///
/// The press's rig direction is the view's: the stitched viewer and its
/// overview look at the rig's frame through the view's orientation
/// (`viewer::overview_view` is that frame as a 360 picture), turned by
/// the stabiliser's `S` at the shown frame where the media has one
/// (`AppState::rig_q`, M4 unit 9A), the output frame mapping only the
/// point. Nothing is previewed until the first
/// move. False too with a number of the Stitch pane's being changed, no
/// camera source or no rig.
///
/// A press on the seam stops a projection switch where it is and keeps a
/// change of the view under way at once (`AppState::settle_look`): a
/// zoom still waiting on `reframe::SETTLE` is its own step, "Reframe",
/// before the drag's, and the drag's press, revision and start tune are
/// read after it. The view then holds still while the drag is up
/// (`AppState::view_held`). `Controls::seam_drag_unsettled` keeps
/// neither, as before the review's T3; `Controls::seam_drag_switching`
/// leaves the switch running and keeps the rest.
pub(crate) fn seam_drag_start(s: &mut AppState, kind: SeamDragKind, p: DVec2, y: f32) -> bool {
    if s.reframe.stitch.editing.is_some() || !s.stitched() {
        return false;
    }
    let Some(doc) = &s.reframe.doc else {
        return false;
    };
    let (Some(_), Some((rig, _))) = (doc.camera(), doc.rig.as_ref()) else {
        return false;
    };
    // The rig's frame, as the viewer drew it: under a stabiliser the
    // display's view turned by `S` at the shown frame (M4 unit 9A).
    let grab = grab::start(s.rig_q(s.view.q), &s.view.lens, p);
    if !near_seam(rig, grab.world) {
        return false;
    }
    if !s.controls.seam_drag_unsettled {
        // Neither changes the view: the press's grab holds.
        if !s.controls.seam_drag_switching {
            s.view.cancel_morph();
        }
        s.settle_look();
    }
    let Some(doc) = &s.reframe.doc else {
        return false;
    };
    let (Some(source), Some((rig, _))) = (doc.camera(), doc.rig.as_ref()) else {
        return false;
    };
    let drag = SeamDrag {
        kind,
        start_tune: source.tune,
        grab,
        view: (s.rig_q(s.view.q), s.view.lens),
        ray: rig.ray(1, grab.world),
        y,
        revision: doc.project.revision(),
        driver: false,
    };
    s.reframe.stitch.seam_drag = Some(drag);
    true
}

/// The seam drag under way held by the smoke driver (unit (d)'s smoke
/// step, M3 plan 13.5's `gui_smoke` with a seam drag), right after
/// [`seam_drag_start`] returns true: no pointer drags it, so the window's
/// let-go of drags egui no longer drags passes over it, and it stays up
/// across passes until the driver's release. Escape, play, seek, step,
/// the release and the cancel end it as any other. Nothing in the window
/// calls it; a no-op with no seam drag up.
pub(crate) fn hold_seam_drag_for_driver(s: &mut AppState) {
    if let Some(d) = &mut s.reframe.stitch.seam_drag {
        d.driver = true;
    }
}

/// The undo step a seam drag of `kind` is.
fn step_of(kind: SeamDragKind) -> &'static str {
    match kind {
        SeamDragKind::Turn => SEAM_DRAG_STEP,
        SeamDragKind::Distance => DISTANCE_DRAG_STEP,
    }
}

/// Each track's side, by track, as the rig was built for them.
fn sides_of(rig: &Rig) -> [u32; 2] {
    let mut sides = [0; 2];
    for lens in rig.lenses {
        sides[lens.track] = lens.side;
    }
    sides
}

/// `start`'s tune with lens B turned by `turn` in the rig frame so that
/// what it showed along the press's direction `d0`, its ray `ray` there
/// under `start`'s rig, it shows along `turn · d0`; lens B's angles held
/// to ±`bounds::YPR_DEG` each, where the promise gives way. None where
/// `start` gives `Rig::build` nothing to turn.
///
/// [`Rig::turned_tune`] turns lens B's rays from its own centre c_b by
/// `turn`. That alone keeps the point at q where c_b turns with the lens:
/// under stored extrinsics read as `TranslationConv::CameraCentre`, where
/// both centres, ±c₁/2, turn, and lens A's point at q moves by the
/// parallax of its own centre's turn. Elsewhere c_b stays put and lens
/// B's point lands off `turn · d0` by the parallax of
/// q · (turn · c_b − c_b): under `TranslationConv::AsStored`, which the
/// X5's row and synth's fixtures read, and under fitted extrinsics, which
/// read t₁ as stored. So a second pass builds the rig under the first
/// tune and turns lens B once more, by the turn that carries the rig
/// direction lens B now takes `ray` along onto the one from c_b towards
/// the point along `turn · d0`. Where c_b stays put that lands lens B's
/// ray along `turn · d0` on `ray` to rounding; where it turns with the
/// lens the second turn is the identity. The lib test
/// `the_second_pass_keeps_the_point_where_the_centre_stays` holds both on
/// synth's X5-like camera for a 5° turn at q 3.34 m⁻¹: the two passes
/// 6e-14 texels off where the first alone is 0.22 texels off, and lens
/// A's point moved 0.24 texels under CameraCentre.
fn turned(start: &RigBuild<'_>, turn: DQuat, d0: DVec3, ray: DVec3) -> Option<Tune> {
    let (cal, geo, front) = (start.calibration, start.geometry, start.front_track);
    let first = Rig::turned_tune(cal, geo, start.tune, front, 1, turn).ok()?;
    let rig = Rig::build(cal, geo, &first, front, start.sides).ok()?;
    // The ray lens B now takes along the cursor's direction, against the
    // press's: the turn that brings the first onto the second.
    let b = &rig.lenses[1];
    let along = (turn * d0).normalize() - rig.q * b.centre_m;
    let want = b.lens_from_rig.inverse() * ray;
    let fix = match along.try_normalize() {
        Some(u) => DQuat::from_rotation_arc(want.normalize(), u),
        None => DQuat::IDENTITY,
    };
    let mut tune = Rig::turned_tune(cal, geo, start.tune, front, 1, fix * turn).ok()?;
    let most = bounds::YPR_DEG;
    for a in &mut tune.lenses[1].ypr_deg {
        *a = a.clamp(-most, most);
    }
    Some(tune)
}

/// The angle of the rotation `turn`, in radians, from 0 to π: from its
/// vector part, which holds a turn of 1e-16 rad where the scalar part's
/// `acos` rounds it to 0 or 1.5e-8.
fn turn_angle(turn: DQuat) -> f64 {
    2.0 * turn.xyz().length().atan2(turn.w.abs())
}

/// The seam drag's move to the frame point `p` and the pointer's height
/// `y`, its tune previewed through the Stitch pane's preview: a turn of
/// lens B ([`turned`]) by the rig-frame turn R = q · q′⁻¹ that carries the
/// press's direction to the one under `p`, q′ being
/// [`grab::solve_free`]'s view for `p` under the press's view q; or q at
/// the press's plus [`Q_PER_POINT`] for each point the pointer rose,
/// within `bounds::Q_PER_M`. A move that finds the project's revision
/// other than the press's (an edit, an undo or a redo came between) or
/// the window no longer stitched cancels the drag.
pub(crate) fn seam_drag_to(s: &mut AppState, p: DVec2, y: f32) {
    let Some(drag) = s.reframe.stitch.seam_drag.clone() else {
        return;
    };
    let current = s.reframe.doc.as_ref().map(|d| d.project.revision());
    if current != Some(drag.revision) || !s.stitched() {
        seam_drag_cancel(s);
        return;
    }
    let tune = match drag.kind {
        SeamDragKind::Turn => {
            let Some(doc) = &s.reframe.doc else {
                return;
            };
            let (Some(source), Some((rig, _))) = (doc.camera(), doc.rig.as_ref()) else {
                return;
            };
            let (q, lens) = drag.view;
            let turn = q * grab::solve_free(q, &drag.grab, &lens, p).inverse();
            if turn_angle(turn) < LEAST_TURN_RAD {
                crate::stitch::preview(s, drag.start_tune, step_of(drag.kind));
                return;
            }
            let cal = source.calibration.calibration();
            let start = RigBuild {
                calibration: &cal,
                geometry: &source.geometry,
                tune: &drag.start_tune,
                front_track: source.front_track,
                sides: sides_of(rig),
            };
            let Some(t) = turned(&start, turn, drag.grab.world, drag.ray) else {
                return;
            };
            t
        }
        SeamDragKind::Distance => {
            let (lo, hi) = bounds::Q_PER_M;
            let rose = f64::from(drag.y - y);
            Tune {
                q_per_m: (drag.start_tune.q_per_m + Q_PER_POINT * rose).clamp(lo, hi),
                ..drag.start_tune
            }
        }
    };
    crate::stitch::preview(s, tune, step_of(drag.kind));
}

/// The seam drag's release: one `set_stitch` of the whole tune through
/// the Stitch pane's record, labelled [`SEAM_DRAG_STEP`] or
/// [`DISTANCE_DRAG_STEP`], of the last tune the preview took; none if no
/// preview was taken or it is the start's tune. The preview and the
/// change's clone go either way.
pub(crate) fn seam_drag_release(s: &mut AppState) {
    let Some(drag) = s.reframe.stitch.seam_drag.take() else {
        return;
    };
    let edits = s
        .reframe
        .doc
        .as_ref()
        .and_then(|doc| {
            let media = doc.media()?.id;
            let tune = doc.tune_preview.filter(|t| *t != drag.start_tune)?;
            (doc.project.revision() == drag.revision).then_some(Edit::SetStitch {
                media,
                tune: Some(tune),
                gains: None,
                profile: None,
            })
        })
        .into_iter()
        .collect::<Vec<_>>();
    crate::stitch::record(s, step_of(drag.kind), &edits);
}

/// Escape, a lost drag, play, seek or step: the seam drag's preview
/// dropped, nothing kept. A no-op with no seam drag up.
pub(crate) fn seam_drag_cancel(s: &mut AppState) {
    let Some(drag) = s.reframe.stitch.seam_drag.take() else {
        return;
    };
    crate::stitch::record(s, step_of(drag.kind), &[]);
}

/// What the pane's seam rows show and allow this pass, read from the
/// window before the pane's form takes the doc ([`rows`]).
#[derive(Debug)]
pub(crate) struct Rows {
    /// The pass drew the stitched pair (`AppState::overview_frame` is a
    /// [`ViewerSource::Pair`]): both buttons need it ([`NEEDS_PAIR`]).
    pair: bool,
    /// The viewer plays (`Snapshot::want_play`): Measure seam waits for it
    /// to pause ([`PAUSE_TO_MEASURE`]), since the frames on screen it
    /// would read move; Estimate distance stands aside instead.
    playing: bool,
    /// The LRV plays in its master's place (`AppState::proxy_open`):
    /// Measure seam waits for the proxies to be turned off
    /// ([`PROXY_MEASURE`]), since it would read the LRV's frames; Estimate
    /// distance decodes the master and stays.
    /// It unwraps the master's frames through the doc's rig at the
    /// master's sides ([`crate::proxy::master_rig`]), not the viewer's at
    /// the LRV halves'.
    proxy: bool,
    /// The media has a file to read, which Estimate distance needs.
    path: bool,
    /// Measure seam runs.
    measuring: bool,
    /// Estimate distance runs: whether it stands aside while the viewer
    /// plays ([`WAITING`]) or works ([`ESTIMATING`]).
    estimating: Option<bool>,
    /// The reading whose key still holds: the frame time it was measured
    /// at, and its line and hint line, or why it couldn't measure.
    reading: Option<(Time, Answer)>,
    /// The last estimate's line, marked [`UNDONE`] while its step is
    /// undone.
    said: Option<String>,
}

/// Measure seam's answer as the pane shows it: the reading's line and
/// hint line, or why it couldn't measure.
type Answer = Result<(String, Option<String>), String>;

/// A press of one of the seam rows' buttons, acted on once the pane's
/// form has let go of the doc ([`press`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    Measure,
    Estimate,
    Cancel,
}

/// The key of what the viewer shows now: the generation, the media, the
/// rig's revision and both frames on screen of the pass's stitched pair;
/// `None` while the pass drew no pair.
fn key_now(s: &AppState) -> Option<MeasureKey> {
    let Some((ViewerSource::Pair { .. }, key)) = &s.overview_frame else {
        return None;
    };
    let doc = s.reframe.doc.as_ref()?;
    Some(MeasureKey {
        generation: s.reframe.generation(),
        media: doc.media()?.id,
        rig_rev: doc.rig_rev(),
        shown: [0, 1].map(|k| (key.slots[k], key.frames[k].time)),
    })
}

/// The seam rows' state for this pass, Measure seam's reading dropped
/// first unless its key is what the viewer shows now ([`key_now`]): a
/// reading of other frames, another rig or another project is never
/// shown. Called by the pane each pass it is drawn, before its form.
pub(crate) fn rows(s: &mut AppState) -> Rows {
    let now = key_now(s);
    let pane = &mut s.reframe.stitch;
    if pane
        .reading
        .as_ref()
        .is_some_and(|(key, _)| Some(key) != now.as_ref())
    {
        pane.reading = None;
    }
    let path = s
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.media())
        .is_some_and(|m| !m.path.as_os_str().is_empty());
    let pane = &s.reframe.stitch;
    let undone = match (pane.estimate_step, &s.reframe.doc) {
        (Some(step), Some(doc)) => !step.done_in(&doc.history),
        _ => false,
    };
    Rows {
        pair: now.is_some(),
        playing: s.snapshot.want_play,
        proxy: s.proxy_open(),
        path,
        measuring: pane.measuring.is_some(),
        estimating: pane.estimating.as_ref().map(|_| s.snapshot.want_play),
        reading: pane.reading.as_ref().map(|(key, r)| {
            let answer = r
                .as_ref()
                .map(|r| (r.line(), r.hint_line()))
                .map_err(Clone::clone);
            (key.shown[0].1, answer)
        }),
        said: pane.estimate_said.as_ref().map(|said| {
            if undone {
                format!("{said} {UNDONE}")
            } else {
                said.clone()
            }
        }),
    }
}

/// The seam rows, under the seam view's switches: Measure seam and
/// Estimate distance on one row, each disabled with [`NEEDS_PAIR`] as its
/// hover text while the pass drew no stitched pair, and while it runs,
/// and Measure seam with [`PAUSE_TO_MEASURE`] while the viewer plays;
/// and with [`PROXY_MEASURE`] while the LRV plays in its master's place;
/// under them Measure seam's line while it runs ([`MEASURING`]), then the
/// frame time it measured at and the reading's line and hint line in
/// `spherecut_render`'s words, or why it couldn't; and Estimate
/// distance's line while it runs ([`ESTIMATING`], or [`WAITING`] while
/// the viewer plays) with [`CANCEL`] beside it, then the line its answer
/// left. The press, if any.
pub(crate) fn rows_ui(ui: &mut egui::Ui, rows: &Rows) -> Option<Press> {
    let mut press = None;
    ui.horizontal_wrapped(|ui| {
        let measure = ui.add_enabled(
            rows.pair && !rows.measuring && !rows.playing && !rows.proxy,
            egui::Button::new(MEASURE_SEAM),
        );
        let why = if !rows.pair {
            Some(NEEDS_PAIR)
        } else if rows.proxy {
            Some(PROXY_MEASURE)
        } else if rows.playing {
            Some(PAUSE_TO_MEASURE)
        } else {
            None
        };
        if says_why(ui, &measure, why).clicked() {
            press = Some(Press::Measure);
        }
        let on = rows.pair && rows.path && rows.estimating.is_none();
        let estimate = ui.add_enabled(on, egui::Button::new(ESTIMATE_DISTANCE));
        let why = (!rows.pair).then_some(NEEDS_PAIR);
        if says_why(ui, &estimate, why).clicked() {
            press = Some(Press::Estimate);
        }
    });
    if rows.measuring {
        ui.label(MEASURING);
    } else if let Some((at, answer)) = &rows.reading {
        ui.weak(format!("Measured at {:.3} s", at.to_secs_f64()));
        match answer {
            Ok((line, hint)) => {
                ui.label(line);
                if let Some(hint) = hint {
                    ui.label(hint);
                }
            }
            Err(words) => {
                ui.label(words);
            }
        }
    }
    if let Some(waiting) = rows.estimating {
        ui.horizontal_wrapped(|ui| {
            ui.label(if waiting { WAITING } else { ESTIMATING });
            if ui.button(CANCEL).clicked() {
                press = Some(Press::Cancel);
            }
        });
    } else if let Some(said) = &rows.said {
        ui.label(said);
    }
    press
}

/// `button`, disabled, with `why` as its hover text and as its AccessKit
/// description (which egui gives only an enabled widget's hover text):
/// [`NEEDS_PAIR`] while the pass drew no pair, or [`PAUSE_TO_MEASURE`]
/// on Measure seam while the viewer plays.
/// Measure seam says [`PROXY_MEASURE`] while the LRV plays in its
/// master's place, ahead of [`PAUSE_TO_MEASURE`].
pub(crate) fn says_why(
    ui: &egui::Ui,
    button: &egui::Response,
    why: Option<&str>,
) -> egui::Response {
    let Some(why) = why else {
        return button.clone();
    };
    ui.ctx()
        .accesskit_node_builder(button.id, |node| node.set_description(why));
    button.clone().on_disabled_hover_text(why)
}

/// A seam row's press acted on.
pub(crate) fn press(s: &mut AppState, press: Press) {
    match press {
        Press::Measure => measure_seam(s),
        Press::Estimate => estimate_distance(s),
        Press::Cancel => cancel_estimate(s),
    }
}

/// Whether Measure seam or Estimate distance runs: the window asks for
/// passes meanwhile, so that an answer lands with no input.
pub(crate) fn pending(s: &AppState) -> bool {
    let pane = &s.reframe.stitch;
    pane.measuring.is_some() || pane.estimating.is_some()
}

/// Both jobs given up, as the project is let go or the window closes:
/// Estimate distance's cancel set first, so that its worker stops at its
/// next read, then each job's thread kept for the join at exit.
pub(crate) fn let_jobs_go(pane: &mut StitchPane, threads: &mut Threads) {
    if let Some(e) = pane.estimating.take() {
        e.cancelled.store(true, Ordering::Relaxed);
        threads.keep(e.job);
    }
    if let Some(m) = pane.measuring.take() {
        threads.keep(m.job);
    }
}

/// What a [`RigBuild`] borrows, owned, for a worker.
#[derive(Debug)]
struct Built {
    calibration: Calibration,
    geometry: Geometry,
    tune: Tune,
    front_track: u8,
    sides: [u32; 2],
}

impl Built {
    fn rig_build(&self) -> RigBuild<'_> {
        RigBuild {
            calibration: &self.calibration,
            geometry: &self.geometry,
            tune: &self.tune,
            front_track: self.front_track,
            sides: self.sides,
        }
    }
}

/// Measure seam (M3 plan 13.4; D77), on the press: the pass's stitched
/// pair's two frames, by track, the doc's rig, the frame's gains and what
/// the rig was built of, with the key of what is on screen
/// ([`MeasureKey`]); [`measured`] of them on a worker. The rig's tune is
/// the one `Doc::sync_rig` built it under: a tune being changed, else
/// `Tune::default()` under rung 5's control, else the stored one. With
/// `Controls.measure_on_the_ui_thread` the same runs here, on the UI
/// thread, never_blocks' control. Nothing while one runs, while the
/// viewer plays (its button is disabled then, [`PAUSE_TO_MEASURE`]: the
/// frames on screen move, and the reading would go as it landed) or with
/// no pair on screen; the last reading goes.
pub(crate) fn measure_seam(s: &mut AppState) {
    if s.reframe.stitch.measuring.is_some() || s.snapshot.want_play {
        return;
    }
    let Some(key) = key_now(s) else {
        return;
    };
    let Some((ViewerSource::Pair { lenses, .. }, draw)) = &s.overview_frame else {
        return;
    };
    let (lenses, time) = (lenses.clone(), draw.frames[0].time);
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let (Some(source), Some((rig, _))) = (doc.camera(), doc.rig.as_ref()) else {
        return;
    };
    let rig = *rig;
    let tune = match (doc.tune_preview, s.controls.default_tune) {
        (Some(t), _) => t,
        (None, true) => Tune::default(),
        (None, false) => source.tune,
    };
    let built = Built {
        calibration: source.calibration.calibration(),
        geometry: source.geometry.clone(),
        tune,
        front_track: source.front_track,
        sides: sides_of(&rig),
    };
    let gains = source.gains.at(time);
    let gpu = s.gpu.clone();
    let job = if s.controls.measure_on_the_ui_thread {
        Job::done(measured(&gpu, lenses, &rig, &built, gains))
    } else {
        Job::spawn("measure-seam", move || {
            measured(&gpu, lenses, &rig, &built, gains)
        })
    };
    let pane = &mut s.reframe.stitch;
    pane.reading = None;
    pane.measuring = Some(Measuring { job, key });
}

/// Measure seam's worker: a [`SlotStrips`] of its own at the rig's
/// tier's spec ([`tier_for`]), the pair's strips drawn into its targets
/// from the slots' frames, which are let go of as soon as the draw is
/// submitted, read back ([`SlotStrips::read`], which waits for the GPU),
/// then [`bin_shifts`] and [`seam::read`] under `built` with `gains`. A
/// render error in its words.
fn measured(
    gpu: &Gpu,
    lenses: [Arc<GpuFrame>; 2],
    rig: &Rig,
    built: &Built,
    gains: [[f64; 3]; 2],
) -> Result<Reading, String> {
    let spec = tier_for(rig).spec();
    let mut strips = SlotStrips::new(gpu, spec).map_err(|e| e.to_string())?;
    strips
        .draw(gpu, [&lenses[0], &lenses[1]], rig)
        .map_err(|e| e.to_string())?;
    drop(lenses);
    let read = strips.read(gpu).map_err(|e| e.to_string())?;
    let bins = bin_shifts(&read, &spec);
    Ok(seam::read(&bins, &spec, &built.rig_build(), gains))
}

/// Measure seam's answer taken into the pane with its key, once its job
/// has one; the pane shows it while the key holds ([`rows`]). A job that
/// ended without one is logged, as the Stitch it job's is.
pub(crate) fn poll_measure(s: &mut AppState) {
    let pane = &mut s.reframe.stitch;
    let Some(m) = pane.measuring.take() else {
        return;
    };
    match m.job.poll() {
        Poll::Pending => pane.measuring = Some(m),
        Poll::Done(answer) => pane.reading = Some((m.key, answer)),
        Poll::Lost => tracing::error!("Measure seam ended without an answer"),
    }
}

/// Estimate distance (M3 plan 13.4), on the press: [`estimate`] on a
/// worker of the media's file at the frame on screen's time, both of the
/// source's tracks, under the doc's rig, on the window's
/// [`AppState::estimate_pace`]. Nothing while one runs, with no pair on
/// screen or with no file; the last estimate's line goes.
/// While the LRV plays in its master's place, the doc's rig is taken at
/// the master's sides ([`crate::proxy::master_rig`]), since the viewer's
/// is at the LRV halves'.
pub(crate) fn estimate_distance(s: &mut AppState) {
    if s.reframe.stitch.estimating.is_some() {
        return;
    }
    let Some(key) = key_now(s) else {
        return;
    };
    let at = s.frame_time();
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let (Some(media), Some(source), Some((rig, _))) = (doc.media(), doc.camera(), doc.rig.as_ref())
    else {
        return;
    };
    if media.path.as_os_str().is_empty() {
        return;
    }
    let (path, tracks, rig) = (media.path.clone(), source.tracks, *rig);
    // While the LRV plays in its master's place the doc's rig is at the
    // LRV halves' sides, as the viewer draws them; the worker decodes the
    // master, so it takes the same rig at the master's sides.
    let rig = if s.proxy_open() {
        let Some(master) = crate::proxy::master_rig(s) else {
            return;
        };
        master
    } else {
        rig
    };
    let (source, preview) = (source.clone(), doc.tune_preview);
    let fit = s.controls.estimate_fit;
    let cancelled = Arc::new(AtomicBool::new(false));
    let decoded = Arc::new(AtomicU64::new(0));
    let (pace, stop, count) = (
        Arc::clone(&s.estimate_pace),
        Arc::clone(&cancelled),
        Arc::clone(&decoded),
    );
    let job = Job::spawn("estimate-distance", move || {
        estimate_with(&path, tracks, rig, at, &pace, &stop, &count, fit)
    });
    let pane = &mut s.reframe.stitch;
    pane.estimate_said = None;
    pane.estimate_step = None;
    pane.estimating = Some(Estimating {
        job,
        cancelled,
        decoded,
        key,
        source,
        preview,
        rig,
    });
}

/// Cancel: Estimate distance's flag set, which interrupts its decoders'
/// reads, ends its stand-aside at the UI's next pass and stops its fit
/// before the fit's next frame (a solve in hand runs to its end: it can't
/// be stopped); the job itself is polled away as it ends, showing nothing.
pub(crate) fn cancel_estimate(s: &mut AppState) {
    if let Some(e) = &s.reframe.stitch.estimating {
        e.cancelled.store(true, Ordering::Relaxed);
    }
}

/// Estimate distance's answer taken once its job has one, if the
/// generation, the media and the rig's revision it started on hold, and
/// the source and the tune being changed are as they were at the press
/// (the frames on screen may move meanwhile: the viewer may play): one
/// `set_stitch` of the stored tune with q the estimate's, clamped to
/// `bounds::Q_PER_M`, labelled [`ESTIMATE_STEP`], and the pane's line
/// [`estimate_line`] of it. The source is compared itself, not only
/// through the rig's revision, which moves only as the pass builds the
/// rig again, after this poll: an edit or an undo in the pass before the
/// answer lands would otherwise be written over. Otherwise
/// [`STITCH_CHANGED`] and no edit; an error's words; nothing for a run
/// the person cancelled. A job that ended without an answer is logged.
/// First, each pass, the last answer's step is looked for in the history
/// ([`EstimateStep::done_in`]), so that the pane still knows it as done
/// or undone once the history lets it go.
pub(crate) fn poll_estimate(s: &mut AppState) {
    if let (Some(step), Some(doc)) = (&mut s.reframe.stitch.estimate_step, &s.reframe.doc) {
        step.done = step.done_in(&doc.history);
    }
    let Some(e) = s.reframe.stitch.estimating.take() else {
        return;
    };
    let answer = match e.job.poll() {
        Poll::Pending => {
            s.reframe.stitch.estimating = Some(e);
            return;
        }
        Poll::Lost => {
            tracing::error!("Estimate distance ended without an answer");
            return;
        }
        Poll::Done(_) if e.cancelled.load(Ordering::Relaxed) => return,
        Poll::Done(answer) => answer,
    };
    let d = match answer {
        Ok(d) => d,
        Err(e) => {
            s.reframe.stitch.estimate_said = Some(e.to_string());
            s.reframe.stitch.estimate_step = None;
            return;
        }
    };
    let generation = s.reframe.generation();
    let edit = s.reframe.doc.as_ref().and_then(|doc| {
        let media = doc.media()?.id;
        let source = doc.camera()?;
        let holds = generation == e.key.generation
            && media == e.key.media
            && doc.rig_rev() == e.key.rig_rev
            && *source == e.source
            && doc.tune_preview == e.preview;
        holds.then(|| {
            let (lo, hi) = bounds::Q_PER_M;
            let q = d.q_per_m.clamp(lo, hi);
            let tune = Tune {
                q_per_m: q,
                ..source.tune
            };
            (
                q,
                Edit::SetStitch {
                    media,
                    tune: Some(tune),
                    gains: None,
                    profile: None,
                },
            )
        })
    });
    let Some((q, edit)) = edit else {
        s.reframe.stitch.estimate_said = Some(STITCH_CHANGED.to_owned());
        s.reframe.stitch.estimate_step = None;
        return;
    };
    if s.edit(ESTIMATE_STEP, &[edit]) {
        let step = s.reframe.doc.as_ref().and_then(|d| d.history.undo_step());
        s.reframe.stitch.estimate_step = step.map(|step| EstimateStep {
            after: step.after,
            done: true,
        });
        s.reframe.stitch.estimate_said = Some(estimate_line(d.q_per_m, q, d.frames, d.at_bound));
    }
}

/// The pane's line for an estimate that set q to `stored_q` m⁻¹ from a
/// measured `measured_q` over `frames` frames: "Distance 1.50 m (q
/// 0.667/m) from 5 frames"; "∞" for q 0, the pane's own word for it
/// (`crate::stitch::metres_of_q`); where the measured q was clamped to
/// the tune's bounds, "clamped from" it, which only a median below 0
/// reaches, raised to 0, since each sector is held within the fit's −1
/// to 3; and where the fit stopped at its 3 (`at_bound`,
/// `Distance::at_bound`), [`MAY_BE_NEARER`]: "Distance 0.33 m (q
/// 3.000/m, the fit's nearest: the scene may be nearer) from 5 frames".
/// The unit is written "/m": egui's own fonts have no glyph for "⁻".
#[doc(hidden)]
pub fn estimate_line(measured_q: f64, stored_q: f64, frames: usize, at_bound: bool) -> String {
    let metres = crate::stitch::metres_of_q(stored_q)
        .map_or_else(|| "∞".to_owned(), |m| format!("{m:.2} m"));
    let q = if stored_q != measured_q {
        format!("q {stored_q:.3}/m, clamped from {measured_q:.3}/m")
    } else if at_bound {
        format!("q {stored_q:.3}/m, {MAY_BE_NEARER}")
    } else {
        format!("q {stored_q:.3}/m")
    };
    let of = if frames == 1 { "frame" } else { "frames" };
    format!("Distance {metres} ({q}) from {frames} {of}")
}

/// A decoded frame held for the fit, as `FramePair` takes its planes.
#[derive(Debug)]
struct Planes(Arc<VideoFrame>);

impl VideoPlanes for Planes {
    fn layout(&self) -> &PixelLayout {
        self.0.layout()
    }

    fn size(&self) -> (u32, u32) {
        self.0.size()
    }

    fn plane(&self, index: usize) -> Option<PlaneData<'_>> {
        self.0.plane(index)
    }

    fn color(&self) -> &ColorInfo {
        self.0.color()
    }
}

/// One track's frames kept by [`estimate`]: the decoded frame nearest
/// each of the window's [`ESTIMATE_FRAMES`] times, spread evenly over it.
#[derive(Debug)]
struct Nearest {
    /// The times wanted, in seconds of clip time.
    targets: Vec<f64>,
    /// The nearest frame to each so far, with its distance from it.
    kept: Vec<Option<(f64, Arc<VideoFrame>)>>,
}

impl Nearest {
    fn new(from: f64, to: f64) -> Nearest {
        let n = ESTIMATE_FRAMES;
        let targets = (0..n)
            .map(|i| {
                if n == 1 {
                    (from + to) / 2.0
                } else {
                    from + (to - from) * i as f64 / (n - 1) as f64
                }
            })
            .collect();
        Nearest {
            targets,
            kept: vec![None; n],
        }
    }

    fn offer(&mut self, frame: &Arc<VideoFrame>) {
        let t = frame.time.to_secs_f64();
        for (target, kept) in self.targets.iter().zip(&mut self.kept) {
            let off = (t - target).abs();
            if kept.as_ref().is_none_or(|(was, _)| off < *was) {
                *kept = Some((off, Arc::clone(frame)));
            }
        }
    }

    /// The frames kept, each once, in time order.
    fn frames(self) -> Vec<Arc<VideoFrame>> {
        let mut frames: Vec<Arc<VideoFrame>> =
            self.kept.into_iter().flatten().map(|(_, f)| f).collect();
        frames.sort_by_key(|f| f.pts);
        frames.dedup_by_key(|f| f.pts);
        frames
    }
}

/// Estimate distance's worker's whole run, outside the window: the frames
/// from the keyframe before `at` − [`ESTIMATE_REACH_S`] to `at` +
/// [`ESTIMATE_REACH_S`] of both tracks of `path`, `tracks[k]` the stream
/// of track k, decoded in software
/// ([`spherecut_media::seek::FfmpegVideo::open`], with a
/// [`spherecut_media::backend::VideoRequest`] whose stream is the track's
/// and whose interrupt is `Arc::clone(cancelled)`, since the request owns
/// its interrupt); `pace.stand_aside` ([`Pace::stand_aside`]) before the
/// decoders open and before each frame, so that it starts nothing while
/// the viewer plays; each frame counted in `decoded`; then
/// [`spherecut_render::seam::fit::distance::sector_q`] under `rig`. The
/// fit's error, Cancel, or why the frames couldn't be read
/// ([`EstimateError`]). The app's `tests/tier2_fine_tune.rs` times it on
/// clip 8.
///
/// It keeps [`ESTIMATE_FRAMES`] pairs spread evenly over the window, the
/// window clipped to the clip: track 0's decoded frame nearest each of as
/// many evenly spaced times, each once, then track 1's frame at each of
/// their times in the file, as `StillPair::seek` pairs a camera's lenses;
/// no other frame is held. The decoders' seeks and reads take
/// `StopToken::never()`: a cancel ends a read in flight through the
/// interrupt, and is seen at the next stand-aside.
pub fn estimate(
    path: &Path,
    tracks: [u32; 2],
    rig: Rig,
    at: Time,
    pace: &Pace,
    cancelled: &Arc<AtomicBool>,
    decoded: &AtomicU64,
) -> Result<Distance, EstimateError> {
    estimate_with(
        path,
        tracks,
        rig,
        at,
        pace,
        cancelled,
        decoded,
        DistanceTest::default(),
    )
}

/// [`estimate`] with the fit's test switches `fit`: the window's, from
/// `Controls::estimate_fit`.
#[expect(
    clippy::too_many_arguments,
    reason = "estimate's seven and the fit's switches, for the window's worker alone"
)]
fn estimate_with(
    path: &Path,
    tracks: [u32; 2],
    rig: Rig,
    at: Time,
    pace: &Pace,
    cancelled: &Arc<AtomicBool>,
    decoded: &AtomicU64,
    fit: DistanceTest,
) -> Result<Distance, EstimateError> {
    let stopped = || cancelled.load(Ordering::Relaxed);
    let cancel = || EstimateError::Cancelled;
    let read = |e: String| EstimateError::Read(e);
    let stop = StopToken::never();
    let reach = Rational::new((ESTIMATE_REACH_S * 1000.0).round() as i64, 1000)
        .map(Time::seconds)
        .map_err(|e| read(e.to_string()))?;
    let from = at
        .checked_sub(reach)
        .map_err(|e| read(e.to_string()))?
        .max(Time::ZERO);
    let mut chosen: Vec<(Time, Arc<VideoFrame>)> = Vec::new();
    let mut pairs = Vec::new();
    for (k, track) in tracks.into_iter().enumerate() {
        pace.stand_aside(stopped);
        if stopped() {
            return Err(cancel());
        }
        let request = VideoRequest {
            stream: Some(usize::try_from(track).map_err(|e| read(e.to_string()))?),
            interrupt: Arc::clone(cancelled),
            ..VideoRequest::default()
        };
        let mut dec = FfmpegVideo::open(path, &request)
            .map_err(|e| read(format!("track {k} (stream {track}) won't open: {e}")))?;
        let (time_base, rate, end) = {
            let info = dec.info();
            (info.time_base, info.frame_rate(), info.duration)
        };
        let mut to = at.checked_add(reach).map_err(|e| read(e.to_string()))?;
        if let Some(end) = end {
            to = to.min(end);
        }
        let in_file = |f: &VideoFrame| Time::from_pts(f.pts, time_base).ok();
        let mut nearest = Nearest::new(from.to_secs_f64(), to.to_secs_f64());
        // Each frame decoded taken, and whether the track has more to
        // give: none past the window, and on track 1 none once every
        // frame of track 0's has its pair.
        let mut take = |frame: Arc<VideoFrame>| {
            decoded.fetch_add(1, Ordering::Relaxed);
            if frame.time > to {
                return false;
            }
            if frame.time < from {
                return true;
            }
            if k == 0 {
                nearest.offer(&frame);
            } else if let Some(t) = in_file(&frame)
                && let Some(i) = chosen.iter().position(|(c, _)| *c == t)
            {
                let (_, first) = chosen.remove(i);
                let index = rate
                    .and_then(|r| r.time_to_frame(frame.time, Rounding::Nearest).ok())
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0);
                pairs.push(FramePair {
                    index,
                    lenses: [Box::new(Planes(first)), Box::new(Planes(frame))],
                    next: None,
                });
            }
            k == 0 || !chosen.is_empty()
        };
        let mut more = match dec
            .seek(from, SeekMode::Keyframe, &stop)
            .map_err(|e| read(format!("track {k} (stream {track}) won't seek: {e}")))?
        {
            SeekOutcome::Frame { frame, .. } => take(frame),
            SeekOutcome::Stopped => return Err(cancel()),
        };
        while more {
            pace.stand_aside(stopped);
            if stopped() {
                return Err(cancel());
            }
            match dec.next_frame(&stop) {
                Ok(NextFrame::Frame(frame)) => more = take(frame),
                Ok(NextFrame::End) => more = false,
                Ok(NextFrame::Stopped) => return Err(cancel()),
                Err(_) if stopped() => return Err(cancel()),
                Err(e) => {
                    return Err(read(format!(
                        "track {k} (stream {track}) won't decode: {e}"
                    )));
                }
            }
        }
        if k == 0 {
            chosen = nearest
                .frames()
                .into_iter()
                .filter_map(|f| Some((in_file(&f)?, f)))
                .collect();
        }
    }
    Ok(sector_q_with(
        &DistanceInput { rig, frames: pairs },
        &stopped,
        fit,
    )?)
}

/// The frames the running estimate has decoded, `None` with none running:
/// the count Estimate distance's stand-aside kittest reads.
#[doc(hidden)]
pub fn estimate_decoded(s: &AppState) -> Option<u64> {
    s.reframe
        .stitch
        .estimating
        .as_ref()
        .map(|e| e.decoded.load(Ordering::Relaxed))
}

/// Whether the running estimate's worker has ended, its answer sent and
/// not yet taken by a pass; `None` with none running: what a test waits
/// on while it runs no pass.
#[doc(hidden)]
pub fn estimate_finished(s: &AppState) -> Option<bool> {
    s.reframe
        .stitch
        .estimating
        .as_ref()
        .map(|e| e.job.finished())
}

/// The rig the running estimate's worker was handed, `None` with none
/// running: what the proxy's window test reads of a press under the LRV.
#[doc(hidden)]
pub fn estimate_rig(s: &AppState) -> Option<Rig> {
    s.reframe.stitch.estimating.as_ref().map(|e| e.rig)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::{DQuat, DVec3};
    use spherecut_boundary::{calibration, geometry, sphere_rig};
    use spherecut_core::project::bounds;
    use spherecut_media::backend::FfmpegBackend;
    use spherecut_playback::PlayerConfig;
    use spherecut_render::Gpu;
    use spherecut_render::seam::RigBuild;
    use spherecut_sphere::grab;
    use spherecut_sphere::perspective::{Lens, Projection};
    use spherecut_sphere::rig::{Geometry, Rig, TranslationConv, Tune};
    use spherecut_synth::lens::{X5_LIKE_SIDE, x5_like, x5_like_planted};
    use spherecut_testkit::control::must_fail;

    use super::{
        ESTIMATE_STEP, Estimating, MAY_BE_NEARER, MeasureKey, STITCH_CHANGED, SeamDrag,
        SeamDragKind, UNDONE, estimate_line, hold_seam_drag_for_driver, near_seam, poll_estimate,
        rows, seam_drag_cancel, seam_drag_release, turned,
    };
    use super::{MEASURE_SEAM, PROXY_MEASURE, Rows, rows_ui};
    use crate::app::{AppParts, AppState, DoctorRun, SpherecutApp};
    use crate::doc::Doc;
    use crate::jobs::Job;
    use crate::settings::Settings;

    /// synth's X5-like camera as the Stitch pane's lib tests build it:
    /// rung 1's conventions, front track 0, through the boundary.
    fn x5_rig() -> Rig {
        sphere_rig(
            &x5_like(),
            &x5_like_planted(),
            &Tune::default(),
            0,
            [X5_LIKE_SIDE; 2],
        )
        .unwrap()
    }

    /// The rig direction `deg` off the seam's plane at azimuth `az` on it.
    fn off_the_seam(az: f64, deg: f64) -> DVec3 {
        let (az, el) = (az.to_radians(), deg.to_radians());
        DVec3::new(el.cos() * az.cos(), el.cos() * az.sin(), el.sin())
    }

    /// Whether `d` is near the seam by [`near_seam`], as `what`.
    fn near(rig: &Rig, d: DVec3, what: &str) -> Result<(), String> {
        if near_seam(rig, d) {
            Ok(())
        } else {
            Err(format!("{what} ({d:?}) is not near the seam"))
        }
    }

    /// Whether `line` says the fit stopped at its bound ([`MAY_BE_NEARER`]).
    fn says_nearer(line: &str) -> Result<(), String> {
        if line.contains(MAY_BE_NEARER) {
            Ok(())
        } else {
            Err(format!("{line:?} doesn't say {MAY_BE_NEARER:?}"))
        }
    }

    /// Estimate distance's line (M3.13's fix round, the review's T7): at
    /// the fit's bound, q 3, it says the scene may be nearer; a negative
    /// median raised to 0 says "clamped from" it; an answer between says
    /// neither. Control: the answer at 1.5 m given the at-bound check.
    #[test]
    fn the_estimate_line_says_when_the_scene_may_be_nearer() {
        let bound = estimate_line(3.0, 3.0, 5, true);
        assert_eq!(
            bound,
            "Distance 0.33 m (q 3.000/m, the fit's nearest: the scene may be nearer) from 5 \
             frames"
        );
        says_nearer(&bound).unwrap();
        assert_eq!(
            estimate_line(-0.01, 0.0, 5, false),
            "Distance ∞ (q 0.000/m, clamped from -0.010/m) from 5 frames"
        );
        let between = estimate_line(2.0 / 3.0, 2.0 / 3.0, 1, false);
        assert_eq!(between, "Distance 1.50 m (q 0.667/m) from 1 frame");
        let why = must_fail("the answer at 1.5 m", says_nearer(&between));
        eprintln!("at 1.5 m: {why}");
    }

    /// Lens `b`'s texel along `d` under the rig `start` builds with `tune`
    /// in place of its own.
    fn texel(start: &RigBuild<'_>, tune: &Tune, b: usize, d: DVec3) -> glam::DVec2 {
        let (cal, geo) = (start.calibration, start.geometry);
        Rig::build(cal, geo, tune, start.front_track, start.sides)
            .unwrap()
            .texel(b, d)
            .expect("the lens sees the direction")
    }

    /// Whether lens B shows along `turn · d0` under `tune` what it showed
    /// along `d0` under `start`'s own tune, within 1e-6 texels: how far
    /// off it is.
    fn keeps_the_point(
        start: &RigBuild<'_>,
        tune: &Tune,
        turn: DQuat,
        d0: DVec3,
    ) -> Result<f64, String> {
        let off = (texel(start, tune, 1, turn * d0) - texel(start, start.tune, 1, d0)).length();
        if off <= 1e-6 {
            Ok(off)
        } else {
            Err(format!("lens B's point {off:.4} texels off"))
        }
    }

    /// Whether the tunes `first` and `second` are one: lens B's angles
    /// within 1e-9° each, and the rest the same.
    fn one_turn(first: &Tune, second: &Tune) -> Result<(), String> {
        let (a, b) = (first.lenses[1].ypr_deg, second.lenses[1].ypr_deg);
        let mut rest = *second;
        rest.lenses[1].ypr_deg = a;
        if a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-9) && rest == *first {
            Ok(())
        } else {
            Err(format!("lens B's angles {b:?} against {a:?}"))
        }
    }

    /// [`turned`]'s second pass (M3 plan 13.4; the review's T10), on
    /// synth's X5-like camera with front track 0 at q 3.34 m⁻¹
    /// (`bounds::Q_PER_M`'s top): a 5° turn about the seam's normal Z
    /// of the press's direction X, on the seam.
    /// - Under the camera's own `TranslationConv::AsStored`, where lens
    ///   B's centre stays put as lens B turns, lens B shows along turn · X
    ///   under [`turned`]'s tune what it showed along X under the start's,
    ///   within 1e-6 texels. Control: `Rig::turned_tune` alone, the first
    ///   pass, given the same check.
    /// - Under `CameraCentre`, where lens B's centre turns with it, the
    ///   second turn is the identity: [`turned`]'s tune is the first
    ///   pass's within 1e-9°, and keeps the point. Control: the AsStored
    ///   pair of tunes given that check. How far lens A's point moves
    ///   there, its centre turning too, is printed.
    #[test]
    fn the_second_pass_keeps_the_point_where_the_centre_stays() {
        let camera = x5_like();
        let cal = calibration(&camera);
        let stored = geometry(&x5_like_planted(), camera.generation());
        assert_eq!(stored.tz, TranslationConv::AsStored, "synth's X5-like tz");
        let centre = Geometry {
            tz: TranslationConv::CameraCentre,
            ..stored.clone()
        };
        let tune = Tune {
            q_per_m: bounds::Q_PER_M.1,
            ..Tune::default()
        };
        let (d0, turn) = (DVec3::X, DQuat::from_rotation_z(5f64.to_radians()));
        let start = |geo| RigBuild {
            calibration: &cal,
            geometry: geo,
            tune: &tune,
            front_track: 0,
            sides: [X5_LIKE_SIDE; 2],
        };
        // The first pass alone and both, from the press's ray.
        let passes = |start: &RigBuild<'_>| {
            let rig = Rig::build(&cal, start.geometry, &tune, 0, start.sides).unwrap();
            let first = Rig::turned_tune(&cal, start.geometry, &tune, 0, 1, turn).unwrap();
            let both = turned(start, turn, d0, rig.ray(1, d0)).expect("a tune");
            (first, both)
        };

        let held = start(&stored);
        let (first, both) = passes(&held);
        let off = keeps_the_point(&held, &both, turn, d0).unwrap();
        let why = must_fail(
            "the first pass alone where lens B's centre stays",
            keeps_the_point(&held, &first, turn, d0),
        );
        eprintln!(
            "AsStored: both passes {off:.2e} texels off; the first alone: {why}; lens B's \
             angles {:?} from the first pass's {:?}",
            both.lenses[1].ypr_deg, first.lenses[1].ypr_deg
        );

        let turning = start(&centre);
        let (first_c, both_c) = passes(&turning);
        one_turn(&first_c, &both_c).unwrap();
        let off = keeps_the_point(&turning, &both_c, turn, d0).unwrap();
        let why = must_fail(
            "the AsStored passes given the one-turn check",
            one_turn(&first, &both),
        );
        let a = (texel(&turning, &both_c, 0, d0) - texel(&turning, &tune, 0, d0)).length();
        eprintln!(
            "CameraCentre: the second turn the identity, {off:.2e} texels off; AsStored: {why}; \
             lens A's point moved {a:.4} texels"
        );
    }

    /// Near the seam (M3 plan 13.4): within `NEAR_SEAM_DEG` of the seam's
    /// plane where lens B sees the direction. On synth's X5-like rig, 7°
    /// off the plane on lens B's side is near and 9° isn't; a direction
    /// lens B doesn't see (its own axis's opposite, which `Rig::texel`
    /// gives no texel) isn't. Control: the 9° direction given the near
    /// check.
    #[test]
    fn near_the_seam_is_within_the_band_where_lens_b_sees() {
        let rig = x5_rig();
        // Lens B's side of the plane: the half lens B's axis points into.
        let axis = rig.lenses[1].lens_from_rig.inverse() * DVec3::Z;
        let side = axis.z.signum();
        for az in [0.0, 90.0, 200.0] {
            near(&rig, off_the_seam(az, side * 7.0), "7° off").unwrap();
            assert!(
                !near_seam(&rig, off_the_seam(az, side * 9.0)),
                "9° off at {az}°"
            );
        }
        let unseen = -axis;
        assert!(rig.texel(1, unseen).is_none(), "lens B sees {unseen:?}");
        assert!(!near_seam(&rig, unseen), "a direction lens B doesn't see");
        let why = must_fail(
            "the 9° direction given the near check",
            near(&rig, off_the_seam(0.0, side * 9.0), "9° off"),
        );
        eprintln!("9° off: {why}");
    }

    /// An app on lavapipe with no file, as export.rs's lib test builds
    /// its own.
    fn app() -> SpherecutApp {
        let gpu = Gpu::headless(&spherecut_render::AdapterChoice::Cpu).expect("lavapipe");
        SpherecutApp::new(AppParts {
            gpu,
            backend: Arc::new(FfmpegBackend::new()),
            clock: Arc::new(spherecut_core::SystemClock::new()),
            audio: None,
            repaint: None,
            config: PlayerConfig::default(),
            doctor: DoctorRun::Never,
            list_dirs: false,
            settings: Settings::default(),
            cache_override: None,
            tree: None,
            open: Vec::new(),
        })
    }

    /// A seam drag of no consequence, set on `s`'s pane.
    fn set_drag(s: &mut AppState) {
        let lens = Lens::new(Projection::Rectilinear, 100f64.to_radians());
        s.reframe.stitch.seam_drag = Some(SeamDrag {
            kind: SeamDragKind::Turn,
            start_tune: Tune::default(),
            grab: grab::start(DQuat::IDENTITY, &lens, glam::DVec2::ZERO),
            view: (DQuat::IDENTITY, lens),
            ray: DVec3::Z,
            y: 0.0,
            revision: 0,
            driver: false,
        });
    }

    /// Whether the export is held, as `what`.
    fn held(s: &AppState, what: &str) -> Result<(), String> {
        if s.export_held() {
            Ok(())
        } else {
            Err(format!("{what}: the export isn't held"))
        }
    }

    /// Whether no seam drag is up and the export isn't held, as `what`.
    fn let_go(s: &AppState, what: &str) -> Result<(), String> {
        match (&s.reframe.stitch.seam_drag, s.export_held()) {
            (None, false) => Ok(()),
            (d, h) => Err(format!(
                "{what}: a seam drag of {:?} up, the export held {h}",
                d.as_ref().map(|d| d.kind)
            )),
        }
    }

    /// A seam drag holds the export to a frame a UI pass, as the window's
    /// other drags do (`export_held`), until its release or its cancel.
    /// Control: the state with the field cleared, given the "held" check.
    /// A seam drag up when egui drags nothing is let go, unkept, by
    /// `let_go_of_lost_drags`; control: the same let-go check after the
    /// call on a context that drags something, where it lets go of
    /// nothing. The smoke driver's drag, marked through
    /// `hold_seam_drag_for_driver`, is passed over and still holds the
    /// export until its release; control: an unmarked drag through the
    /// same survival check.
    #[test]
    fn a_seam_drag_holds_the_export() {
        let mut app = app();
        let s = &mut app.state;
        held(s, "no seam drag").unwrap_err();
        for (end, how) in [
            (seam_drag_release as fn(&mut AppState), "the release"),
            (seam_drag_cancel, "the cancel"),
        ] {
            set_drag(s);
            held(s, "a seam drag up").unwrap();
            end(s);
            let_go(s, how).unwrap();
        }
        set_drag(s);
        s.reframe.stitch.seam_drag = None;
        let why = must_fail("the field cleared", held(s, "the field cleared"));
        eprintln!("cleared: {why}");

        // A lost drag.
        set_drag(s);
        s.let_go_of_lost_drags(&egui::Context::default());
        let_go(s, "a seam drag egui doesn't drag").unwrap();
        set_drag(s);
        let dragging = egui::Context::default();
        dragging.set_dragged_id(egui::Id::unique("a drag"));
        s.let_go_of_lost_drags(&dragging);
        let why = must_fail("a context that drags something", let_go(s, "egui dragging"));
        eprintln!("egui dragging: {why}");
        seam_drag_cancel(s);

        // The smoke driver's drag.
        let survives = |s: &AppState| match &s.reframe.stitch.seam_drag {
            Some(d) if s.export_held() => Ok(d.driver()),
            other => Err(format!("let go: {other:?}")),
        };
        set_drag(s);
        hold_seam_drag_for_driver(s);
        s.let_go_of_lost_drags(&egui::Context::default());
        assert!(survives(s).unwrap(), "the driver's mark");
        seam_drag_release(s);
        let_go(s, "the driver's drag released").unwrap();
        set_drag(s);
        s.let_go_of_lost_drags(&egui::Context::default());
        let why = must_fail("an unmarked drag", survives(s));
        eprintln!("unmarked: {why}");
    }

    // M3.13's fix round's review: Estimate distance's answer as the window
    // takes it, through `poll_estimate`, with no file decoded and no fit
    // run, and its line as `rows` shows it.

    /// A history's limit with room for every step a test here makes.
    const ROOM: usize = 100;

    /// An app whose project is a camera's pair, its source read from a
    /// small synth file's trailer as export.rs's lock test reads one, in a
    /// folder named after `name` (the file gone after; nothing here
    /// decodes it), its history keeping at most `limit` steps.
    fn camera_app(name: &str, limit: usize) -> SpherecutApp {
        use spherecut_core::project::{
            Caps, Fingerprint, History, Media, MediaId, MediaVideo, Source, Stabilize,
        };
        use spherecut_core::{FrameRate, Time};
        use spherecut_media::project::camera_source;
        use spherecut_synth::insv::{InsvSpec, write_insv};

        let dir = std::env::temp_dir().join(format!(
            "spherecut-app-fine-tune-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let spec = InsvSpec {
            frames: 2,
            ..InsvSpec::small()
        };
        let path = write_insv(&spec, &dir).unwrap().master;
        let report = spherecut_media::probe::probe(&path).unwrap();
        let camera = camera_source(spherecut_media::Source::path(&path), &report)
            .unwrap()
            .expect("a camera's source");
        std::fs::remove_dir_all(&dir).ok();
        let media = Media {
            id: MediaId::NEW,
            path: "/clips/VID_20250101_120000_00_002.insv".into(),
            fingerprint: Fingerprint {
                bytes: 1,
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 384,
                height: 384,
                rate: FrameRate::FPS_30,
                duration: Time::from_secs(10),
            },
            source: Source::DualFisheye(Box::new(camera)),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        };
        let mut doc = Doc::untitled(media, crate::doc::INITIAL_VIEW).unwrap();
        doc.history = History::with_limit(limit);
        let mut app = app();
        app.state.reframe.doc = Some(doc);
        app
    }

    /// The fit's answer of `q` m⁻¹ from 5 frames, at the fit's bound or
    /// not: what `poll_estimate` reads of it.
    fn answer(q: f64, at_bound: bool) -> spherecut_render::seam::fit::distance::Distance {
        use spherecut_render::seam::StripSpec;
        use spherecut_render::seam::fit::SECTORS;

        spherecut_render::seam::fit::distance::Distance {
            q_per_m: q,
            sectors: [q; SECTORS],
            measured: SECTORS,
            frames: 5,
            spec: StripSpec::TIER1,
            at_bound,
            residual_px: 0.1,
            unwrapped_at: vec![q],
        }
    }

    /// Estimate distance pressed on what `s` holds now, its job already
    /// done with `answer`: the key, the source and the tune being changed
    /// taken as the press takes them, the frames on screen none.
    fn pressed(s: &mut AppState, d: spherecut_render::seam::fit::distance::Distance) {
        use spherecut_core::Time;
        use std::sync::atomic::{AtomicBool, AtomicU64};

        let doc = s.reframe.doc.as_ref().unwrap();
        let key = MeasureKey {
            generation: s.reframe.generation(),
            media: doc.media().unwrap().id,
            rig_rev: doc.rig_rev(),
            shown: [(0, Time::ZERO); 2],
        };
        let (source, preview) = (doc.camera().unwrap().clone(), doc.tune_preview);
        let rig = source.rig([384, 384]).unwrap();
        s.reframe.stitch.estimating = Some(Estimating {
            job: Job::done(Ok(d)),
            cancelled: Arc::new(AtomicBool::new(false)),
            decoded: Arc::new(AtomicU64::new(0)),
            key,
            source,
            preview,
            rig,
        });
    }

    /// How many steps are done.
    fn done(s: &AppState) -> usize {
        s.reframe.doc.as_ref().unwrap().history.cursor()
    }

    /// The stored tune.
    fn stored(s: &AppState) -> Tune {
        s.reframe.doc.as_ref().unwrap().camera().unwrap().tune
    }

    /// The stored tune with q `q`, as `label`'s own step.
    fn store_q(s: &mut AppState, label: &str, q: f64) {
        let doc = s.reframe.doc.as_ref().unwrap();
        let media = doc.media().unwrap().id;
        let tune = Tune {
            q_per_m: q,
            ..stored(s)
        };
        let edits = [spherecut_core::project::Edit::SetStitch {
            media,
            tune: Some(tune),
            gains: None,
            profile: None,
        }];
        assert!(s.edit(label, &edits), "{label}");
    }

    /// Whether the answer polled since `before` steps landed: one step,
    /// [`ESTIMATE_STEP`], q `q` stored.
    fn landed(s: &AppState, before: usize, q: f64) -> Result<(), String> {
        let doc = s.reframe.doc.as_ref().unwrap();
        let label = doc.history.undo_step().map(|step| step.label.clone());
        if done(s) != before + 1 || label.as_deref() != Some(ESTIMATE_STEP) {
            return Err(format!(
                "{} steps after {before}, the last {label:?}",
                done(s)
            ));
        }
        match stored(s).q_per_m {
            now if now == q => Ok(()),
            now => Err(format!("q {now}, not the answer's {q}")),
        }
    }

    /// Estimate distance's answer at the fit's bound, polled as the window
    /// polls it (M3.13's fix round, the review's T7, and its review): one
    /// step of q 3, and the pane's line says the scene may be nearer.
    /// Control: the same answer not at the bound, given the same check.
    #[test]
    fn a_polled_answer_at_the_fits_bound_says_the_scene_may_be_nearer() {
        let mut app = camera_app("bound", ROOM);
        let s = &mut app.state;
        let said = |s: &AppState| s.reframe.stitch.estimate_said.clone().unwrap_or_default();
        for (at_bound, what) in [(true, "at the bound"), (false, "not at the bound")] {
            let before = done(s);
            pressed(s, answer(3.0, at_bound));
            poll_estimate(s);
            landed(s, before, 3.0).unwrap();
            eprintln!("{what}: {:?}", said(s));
            if at_bound {
                says_nearer(&said(s)).unwrap();
            } else {
                let why = must_fail("the answer not at the bound", says_nearer(&said(s)));
                eprintln!("not at the bound: {why}");
            }
        }
    }

    /// Whether a late answer kept what the person changed while it ran:
    /// no step since `before`, q `q` stored, the tune being changed
    /// `preview`, and the pane's line [`STITCH_CHANGED`].
    fn kept(s: &AppState, before: usize, q: f64, preview: Option<Tune>) -> Result<(), String> {
        let doc = s.reframe.doc.as_ref().unwrap();
        if done(s) != before {
            return Err(format!("{} steps after {before}", done(s)));
        }
        if stored(s).q_per_m != q {
            return Err(format!("q {}, not the person's {q}", stored(s).q_per_m));
        }
        if doc.tune_preview != preview {
            return Err(format!(
                "the tune being changed {:?}, not {preview:?}",
                doc.tune_preview
            ));
        }
        match &s.reframe.stitch.estimate_said {
            Some(said) if said == STITCH_CHANGED => Ok(()),
            other => Err(format!("the pane says {other:?}, not {STITCH_CHANGED:?}")),
        }
    }

    /// A late answer keeps what the person changed while it ran (M3.13's
    /// fix round, the review's T12, and its review), each change made
    /// with no pass between it and the poll, as the window's pass polls
    /// before it builds the rig again: (source) the stored q set to 0.4,
    /// its own step; (preview) the pane's number being changed to q 0.4
    /// (`Doc::tune_preview`), which the answer's step would end. Each
    /// leaves the person's change as it was, no step of the estimate's,
    /// and the line [`STITCH_CHANGED`]. Control: the same preview already
    /// set at the press, given the same check: the answer lands, as one
    /// step, and the preview ends.
    #[test]
    fn a_late_answer_keeps_the_stored_tune_and_the_tune_being_changed() {
        let mut app = camera_app("late", ROOM);
        let s = &mut app.state;

        // (source) The stored q changed after the press.
        pressed(s, answer(2.0 / 3.0, false));
        store_q(s, "The person's distance", 0.4);
        let before = done(s);
        poll_estimate(s);
        kept(s, before, 0.4, None).unwrap();

        // (preview) The tune being changed after the press.
        let preview = Some(Tune {
            q_per_m: 0.5,
            ..stored(s)
        });
        pressed(s, answer(2.0 / 3.0, false));
        s.reframe.doc.as_mut().unwrap().tune_preview = preview;
        let before = done(s);
        poll_estimate(s);
        kept(s, before, 0.4, preview).unwrap();

        // Control: the same preview at the press.
        pressed(s, answer(2.0 / 3.0, false));
        let before = done(s);
        poll_estimate(s);
        let why = must_fail("the preview at the press", kept(s, before, 0.4, preview));
        eprintln!("the preview at the press: {why}");
        landed(s, before, 2.0 / 3.0).unwrap();
    }

    /// Whether `rows` shows Estimate distance's line `said` as it was.
    fn plain(s: &mut AppState, said: &str) -> Result<(), String> {
        match rows(s).said {
            Some(shown) if shown == said => Ok(()),
            other => Err(format!("the pane shows {other:?}, not {said:?}")),
        }
    }

    /// Whether `rows` shows `said` marked [`UNDONE`].
    fn marked(s: &mut AppState, said: &str) -> Result<(), String> {
        let want = format!("{said} {UNDONE}");
        match rows(s).said {
            Some(shown) if shown == want => Ok(()),
            other => Err(format!("the pane shows {other:?}, not {want:?}")),
        }
    }

    /// One pass's `poll_estimate`, with nothing to poll.
    fn pass(s: &mut AppState) {
        poll_estimate(s);
    }

    /// Estimate distance's line is marked [`UNDONE`] only while its step
    /// is undone (M3.13's fix round, the review's T21, and its review),
    /// on a history of at most 3 steps, a pass between each change: as it
    /// was with another step made after it (the person's own), marked
    /// once that step and its own are undone, as it was once redone, and
    /// still as it was once 3 more steps let it go from the history's
    /// bottom, done. Then, its step undone and an edit made in its place
    /// at the history's bottom, it stays marked; and with a step older
    /// than it below, undone and replaced with no pass between, so that no
    /// pass found it undone, marked. Controls: those two, and the undone
    /// line, given the as-it-was check.
    #[test]
    fn an_estimates_line_is_marked_undone_only_while_its_step_is() {
        let mut app = camera_app("undone", 3);
        let s = &mut app.state;
        pressed(s, answer(2.0 / 3.0, false));
        poll_estimate(s);
        let said = s.reframe.stitch.estimate_said.clone().unwrap();
        plain(s, &said).unwrap();

        // A step after it.
        store_q(s, "A step after it", 0.6);
        pass(s);
        plain(s, &said).unwrap();
        // Both undone.
        s.undo();
        pass(s);
        s.undo();
        pass(s);
        marked(s, &said).unwrap();
        let why = must_fail("the estimate undone", plain(s, &said));
        eprintln!("undone: {why}");
        // Redone, then let go from the bottom while done.
        s.redo();
        pass(s);
        plain(s, &said).unwrap();
        for k in 0..3 {
            store_q(s, "A step after", 1.0 + f64::from(k));
            pass(s);
        }
        let held = s.reframe.doc.as_ref().unwrap().history.steps().len();
        assert_eq!(held, 3, "the history's steps");
        plain(s, &said).unwrap();

        // Undone, and replaced at the history's bottom.
        let mut app = camera_app("bottom", 3);
        let s = &mut app.state;
        pressed(s, answer(2.0 / 3.0, false));
        poll_estimate(s);
        let said = s.reframe.stitch.estimate_said.clone().unwrap();
        s.undo();
        pass(s);
        store_q(s, "In its place", 0.3);
        pass(s);
        marked(s, &said).unwrap();
        let why = must_fail("undone and replaced at the bottom", plain(s, &said));
        eprintln!("replaced at the bottom: {why}");

        // Undone and replaced, a step older than it below.
        let mut app = camera_app("older", 3);
        let s = &mut app.state;
        store_q(s, "Before it", 0.3);
        pressed(s, answer(2.0 / 3.0, false));
        poll_estimate(s);
        let said = s.reframe.stitch.estimate_said.clone().unwrap();
        s.undo();
        store_q(s, "In its place", 0.2);
        pass(s);
        marked(s, &said).unwrap();
        let why = must_fail("undone and replaced above an older step", plain(s, &said));
        eprintln!("replaced above an older step: {why}");
    }

    /// The seam rows of a stitched pair on screen, paused, with nothing
    /// running, `proxy` whether the LRV plays.
    fn paused_rows(proxy: bool) -> Rows {
        Rows {
            pair: true,
            playing: false,
            proxy,
            path: true,
            measuring: false,
            estimating: None,
            reading: None,
            said: None,
        }
    }

    /// Whether Measure seam's button, as [`rows_ui`] draws `rows`, is
    /// disabled with [`PROXY_MEASURE`] as its AccessKit description, read
    /// as exposure.rs's lib tests read a disabled button's.
    fn says_proxies_off(rows: &Rows) -> Result<(), String> {
        use egui_kittest::kittest::{NodeT, Queryable};
        let mut h = egui_kittest::Harness::new_ui(|ui| {
            rows_ui(ui, rows);
        });
        h.run();
        let button = h.get_by_role_and_label(egui::Role::Button, MEASURE_SEAM);
        let node = button.accesskit_node();
        match (node.is_disabled(), node.description()) {
            (true, Some(d)) if d == PROXY_MEASURE => Ok(()),
            (off, d) => Err(format!("{MEASURE_SEAM} disabled {off}, described {d:?}")),
        }
    }

    /// Reaches [`rows_ui`]'s rule and its `why` under a proxy.
    #[test]
    fn measure_seam_says_turn_proxies_off() {
        // Control first: the same rows with no proxy.
        let why = must_fail(
            "the rows with no proxy",
            says_proxies_off(&paused_rows(false)),
        );
        println!("no proxy: {why}");

        says_proxies_off(&paused_rows(true)).unwrap();
    }
}
