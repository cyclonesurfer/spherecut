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

use glam::DVec2;
use spherecut_core::Time;
use spherecut_core::project::MediaId;
use spherecut_export::Pace;
use spherecut_render::seam::Reading;
use spherecut_render::seam::fit::distance::Distance;
use spherecut_sphere::rig::Rig;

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
    /// Which drag it is. Nothing reads it before M3.13 unit (b).
    #[expect(dead_code, reason = "M3.13 unit (b) uses it")]
    kind: SeamDragKind,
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

/// Starts a seam drag of `kind` at the frame point `p`, as
/// [`crate::viewer::frame_point`] gives it, with the pointer's height `y`
/// in points for the q drag, if the window is stitched and `p` is near
/// the seam ([`NEAR_SEAM_DEG`]); false leaves the press to the look drag.
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn seam_drag_start(s: &mut AppState, kind: SeamDragKind, p: DVec2, y: f32) -> bool {
    todo!("M3.13 unit (b)")
}

/// The seam drag's move to the frame point `p` and the pointer's height
/// `y`, its tune previewed through the Stitch pane's preview.
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn seam_drag_to(s: &mut AppState, p: DVec2, y: f32) {
    todo!("M3.13 unit (b)")
}

/// The seam drag's release: one `set_stitch` of the whole tune through
/// the Stitch pane's record, labelled [`SEAM_DRAG_STEP`] or
/// [`DISTANCE_DRAG_STEP`]; none if nothing changed.
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn seam_drag_release(s: &mut AppState) {
    todo!("M3.13 unit (b)")
}

/// Escape, a lost drag, play, seek or step: the seam drag's preview
/// dropped, nothing kept.
#[expect(dead_code, reason = "M3.13 unit (b) uses it")]
#[expect(unused_variables, reason = "M3.13 unit (b) writes the body")]
pub(crate) fn seam_drag_cancel(s: &mut AppState) {
    todo!("M3.13 unit (b)")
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
    #[test]
    #[ignore = "M3.13 unit (b)"]
    fn a_seam_drag_holds_the_export() {
        todo!()
    }

    #[test]
    #[ignore = "M3.13 unit (b)"]
    fn near_the_seam_is_within_the_band_where_lens_b_sees() {
        todo!()
    }
}
