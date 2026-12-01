//! The seam drag, Measure seam and Estimate distance (M3 plan 13.4; D70):
//! the gestures that turn lens B and set the distance in one undo step
//! each, and the two jobs, which never make the UI wait. Measure seam
//! draws its strips from the viewer's slots into targets of its own and
//! reads them back on a worker; Estimate distance decodes on a worker and
//! stands aside while the viewer plays, on a pace of its own beside the
//! export's.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};

use glam::{DQuat, DVec2, DVec3};
use spherecut_core::Time;
use spherecut_core::project::{DualFisheye, Edit, MediaId, bounds};
use spherecut_export::Pace;
use spherecut_render::seam::Reading;
use spherecut_render::seam::fit::distance::Distance;
use spherecut_sphere::grab::{self, GrabStart};
use spherecut_sphere::perspective::Lens;
use spherecut_sphere::rig::{Rig, Tune};

use crate::app::AppState;
use crate::jobs::Job;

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
/// The button that ends Estimate distance at once.
pub const CANCEL: &str = "Cancel";
/// The pane's line while Measure seam runs.
pub const MEASURING: &str = "Measuring the seam…";
/// The pane's line while Estimate distance runs.
pub const ESTIMATING: &str = "Estimating the distance…";
/// The pane's line while Estimate distance stands aside: 13.4's and
/// section 16's words.
pub const WAITING: &str = "Waiting while the viewer plays";
/// Why Measure seam can't measure: the viewer shows no stitched pair.
pub const NEEDS_PAIR: &str = "Measure seam needs the pair stitched in the viewer";
/// Why an answer was dropped: the tune changed while its job ran.
pub const TUNE_CHANGED: &str = "The tune changed while it ran: press it again";

/// An Alt-press turns lens B only within this many degrees of the seam's
/// plane, the strips' band of ±8°, and where lens B sees the point;
/// elsewhere it is an ordinary look drag.
pub const NEAR_SEAM_DEG: f64 = 8.0;
/// The q drag's change in m⁻¹ for each point dragged; up is nearer.
pub const Q_PER_POINT: f64 = 0.005;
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
    /// them back and reads the seam; or why it couldn't. Nothing reads it
    /// before M3.13 unit (b).
    #[expect(dead_code, reason = "M3.13 unit (b) uses it")]
    job: Job<Result<Reading, String>>,
    /// What the reading is taken of. Nothing reads it before
    /// M3.13 unit (b).
    #[expect(dead_code, reason = "M3.13 unit (b) uses it")]
    key: MeasureKey,
}

/// What a reading or an estimate was taken of: a reading whose key no
/// longer holds is dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasureKey {
    /// The project's [`crate::reframe::Reframe`] generation. Nothing reads
    /// it before M3.13 unit (b).
    generation: u64,
    /// The media whose seam it is. Nothing reads it before
    /// M3.13 unit (b).
    media: MediaId,
    /// The rig's revision ([`crate::doc::Doc::rig_rev`]). Nothing reads it
    /// before M3.13 unit (b).
    rig_rev: u64,
    /// Both shown frames' slot and clip time, by track. Nothing reads it
    /// before M3.13 unit (b).
    shown: [(usize, Time); 2],
}

/// Estimate distance under way.
#[derive(Debug)]
pub struct Estimating {
    /// The worker's run ([`estimate`]), or why it gave no distance.
    /// Nothing reads it before M3.13 unit (b).
    #[expect(dead_code, reason = "M3.13 unit (b) uses it")]
    job: Job<Result<Distance, String>>,
    /// Set by Cancel: the decoders' interrupt and the fit's stop. Nothing
    /// reads it before M3.13 unit (b).
    #[expect(dead_code, reason = "M3.13 unit (b) uses it")]
    cancelled: Arc<AtomicBool>,
    /// The frames the worker has decoded. Nothing reads it before
    /// M3.13 unit (b).
    #[expect(dead_code, reason = "M3.13 unit (b) uses it")]
    decoded: Arc<AtomicU64>,
    /// What the estimate is taken of. Nothing reads it before
    /// M3.13 unit (b).
    #[expect(dead_code, reason = "M3.13 unit (b) uses it")]
    key: MeasureKey,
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
/// (`viewer::overview_view` is that frame as a 360 picture), the output
/// frame mapping only the point. Nothing is previewed until the first
/// move. False too with a number of the Stitch pane's being changed, no
/// camera source or no rig.
pub(crate) fn seam_drag_start(s: &mut AppState, kind: SeamDragKind, p: DVec2, y: f32) -> bool {
    if s.reframe.stitch.editing.is_some() || !s.stitched() {
        return false;
    }
    let Some(doc) = &s.reframe.doc else {
        return false;
    };
    let (Some(source), Some((rig, _))) = (doc.camera(), doc.rig.as_ref()) else {
        return false;
    };
    let grab = grab::start(s.view.q, &s.view.lens, p);
    if !near_seam(rig, grab.world) {
        return false;
    }
    let drag = SeamDrag {
        kind,
        start_tune: source.tune,
        grab,
        view: (s.view.q, s.view.lens),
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
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "M3.13 unit (d)'s smoke step calls it")
)]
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

/// `start` with lens B turned by `turn` in the rig frame so that what it
/// showed along the press's direction `d0`, its ray `ray` there, it shows
/// along `turn · d0`: [`Rig::turned_tune`] of the turn, then once more
/// through the rig rebuilt under that tune, since lens B's centre turns
/// with it (`TranslationConv::CameraCentre`) and moves the point by the
/// parallax at q; lens B's angles held to ±`bounds::YPR_DEG` each. None
/// where the source gives `Rig::build` nothing to turn.
fn turned(
    source: &DualFisheye,
    start: &Tune,
    sides: [u32; 2],
    turn: DQuat,
    d0: DVec3,
    ray: DVec3,
) -> Option<Tune> {
    let cal = source.calibration.calibration();
    let geo = &source.geometry;
    let first = Rig::turned_tune(&cal, geo, start, source.front_track, 1, turn).ok()?;
    let rig = Rig::build(&cal, geo, &first, source.front_track, sides).ok()?;
    // The ray lens B now takes along the cursor's direction, against the
    // press's: the turn that brings the first onto the second.
    let b = &rig.lenses[1];
    let along = (turn * d0).normalize() - rig.q * b.centre_m;
    let want = b.lens_from_rig.inverse() * ray;
    let fix = match along.try_normalize() {
        Some(u) => DQuat::from_rotation_arc(want.normalize(), u),
        None => DQuat::IDENTITY,
    };
    let mut tune = Rig::turned_tune(&cal, geo, start, source.front_track, 1, fix * turn).ok()?;
    let most = bounds::YPR_DEG;
    for a in &mut tune.lenses[1].ypr_deg {
        *a = a.clamp(-most, most);
    }
    Some(tune)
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
            let sides = sides_of(rig);
            let Some(t) = turned(
                source,
                &drag.start_tune,
                sides,
                turn,
                drag.grab.world,
                drag.ray,
            ) else {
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

/// Measure seam's job, started from the frames on screen: their strips
/// drawn on a worker into targets of its own, never into a slot (D77).
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn measure_seam(s: &mut AppState) {
    todo!("M3.13 unit (b)")
}

/// Measure seam's answer taken, if its key still holds.
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn poll_measure(s: &mut AppState) {
    todo!("M3.13 unit (b)")
}

/// Estimate distance's job started ([`estimate`] on a worker).
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn estimate_distance(s: &mut AppState) {
    todo!("M3.13 unit (b)")
}

/// Cancel: Estimate distance ended at once, its decoders interrupted.
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn cancel_estimate(s: &mut AppState) {
    todo!("M3.13 unit (b)")
}

/// Estimate distance's answer taken, if its key still holds, as one
/// `set_stitch` of the whole tune labelled [`ESTIMATE_STEP`], q clamped
/// to the tune's bounds.
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn poll_estimate(s: &mut AppState) {
    todo!("M3.13 unit (b)")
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
/// fit's error, or why a decode failed, in words. M3.13 unit (d)'s Tier 2
/// test times it on clip 8.
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub fn estimate(
    path: &Path,
    tracks: [u32; 2],
    rig: Rig,
    at: Time,
    pace: &Pace,
    cancelled: &Arc<AtomicBool>,
    decoded: &AtomicU64,
) -> Result<Distance, String> {
    todo!("M3.13 unit (b)")
}

/// The frames the running estimate has decoded, `None` with none running:
/// the count Estimate distance's stand-aside kittest reads.
#[doc(hidden)]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub fn estimate_decoded(s: &AppState) -> Option<u64> {
    todo!("M3.13 unit (b)")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::{DQuat, DVec3};
    use spherecut_boundary::sphere_rig;
    use spherecut_media::backend::FfmpegBackend;
    use spherecut_playback::PlayerConfig;
    use spherecut_render::Gpu;
    use spherecut_sphere::grab;
    use spherecut_sphere::perspective::{Lens, Projection};
    use spherecut_sphere::rig::{Rig, Tune};
    use spherecut_synth::lens::{X5_LIKE_SIDE, x5_like, x5_like_planted};
    use spherecut_testkit::control::must_fail;

    use super::{
        SeamDrag, SeamDragKind, hold_seam_drag_for_driver, near_seam, seam_drag_cancel,
        seam_drag_release,
    };
    use crate::app::{AppParts, AppState, DoctorRun, SpherecutApp};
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
}
