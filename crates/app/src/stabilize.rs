//! The Stabilize pane and the viewer's stabilisation (M4.9, design 5.1 to
//! 5.3): the open media's `stabilize` block as one undo step a control
//! (the mode, Smoothing, Heading offset, "Lock here", Max correction,
//! Sync), a status line, and the telemetry strip; and [`StabState`], the
//! `Stabilizer` the viewer turns its view by (`ViewParams::turned`, D109),
//! made off the UI thread one job at a time, the last one shown until the
//! next is ready.
//!
//! M4.9's types commit (T3) fixes the state and the signatures; unit 9A
//! fills them. Until then the pane says so and edits nothing.

use std::path::PathBuf;
use std::sync::Arc;

use spherecut_core::project::{MediaId, Stabilize};
use spherecut_media::motion::{MediaMotion, Stabilizer};
use spherecut_render::project::ViewParams;

use crate::app::AppState;
use crate::jobs::Job;

/// The pane's region in the accessibility tree, which holds its controls.
pub const PANE: &str = "Stabilize pane";

/// What the pane says until unit 9A fills it.
pub const ARRIVES: &str = "Stabilize arrives with M4.9";

/// The viewer's stabilisation of the open media (design 5.1), which
/// [`AppState`] holds.
#[derive(Debug, Default)]
pub struct StabState {
    /// The open media's motion, read once (`motion::cached`): the error's
    /// words in `not_stabilized`'s form when it can't be read. `None`
    /// before the first job ends, or with no camera media open.
    pub motion: Option<Result<Arc<MediaMotion>, String>>,
    /// The stabiliser the viewer turns by now: the last one made, kept
    /// while the next is made. `None` for Off.
    pub shown: Option<Arc<Stabilizer>>,
    /// The job making the next one, at most one at a time.
    pub making: Option<Job<Result<Made, String>>>,
    /// The block the next job is to make, when it changed while one ran:
    /// the media's own, or the pane's preview (`Doc.stabilize_preview`).
    pub wanted: Option<Wanted>,
}

/// What a [`StabState`] job is asked to make: one media's file and one
/// block.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub media: MediaId,
    pub path: PathBuf,
    pub stabilize: Stabilize,
}

/// What a [`StabState`] job made: the file's motion, the stabiliser for
/// the block (none for Off), and the telemetry strip's columns.
#[derive(Debug)]
pub struct Made {
    pub wanted: Wanted,
    pub motion: Arc<MediaMotion>,
    pub stabilizer: Option<Arc<Stabilizer>>,
    pub strip: Strip,
}

/// The telemetry strip (design 5.2): the whole clip in the pane's width,
/// one column a point, each row's (min, max) precomputed in the job so
/// that drawing is O(width).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Strip {
    /// Rotation rate, °/s, (min, max) a column.
    pub rate_dps: Vec<(f32, f32)>,
    /// |a|, g, (min, max) a column.
    pub accel_g: Vec<(f32, f32)>,
    /// Fusion's trust of gravity, 0 to 1, a column.
    pub trust: Vec<f32>,
    /// Freefall spans, clip seconds.
    pub freefall: Vec<(f64, f64)>,
    /// High-g spans, clip seconds.
    pub high_g: Vec<(f64, f64)>,
}

/// The Stabilize pane. Until unit 9A it says when it arrives and edits
/// nothing.
pub fn stabilize_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let _ = &s.stab;
    ui.scope_builder(egui::UiBuilder::new().accessibility_label(PANE), |ui| {
        ui.label(ARRIVES);
    });
}

/// Once a pass, from `logic`: start the job for the open media's block
/// (or the pane's preview) when it changed, one at a time, and take its
/// result; a failure raises `NoticeKind::Motion` in `not_stabilized`'s
/// words. Never waits.
#[expect(dead_code, reason = "M4 unit 9A calls it")]
pub(crate) fn stab_tick(s: &mut AppState) {
    let _ = s;
    todo!("M4 unit 9A")
}

/// A job's work, on its own thread: the file's motion (`motion::cached`),
/// then `Stabilizer::new` for the block and the strip at `columns`.
#[expect(dead_code, reason = "M4 unit 9A calls it")]
fn make(wanted: Wanted, columns: usize) -> Result<Made, String> {
    let _ = (wanted, columns);
    todo!("M4 unit 9A")
}

/// `view` turned by `stab` at the presented frame's clip time `clip_s`
/// (`ViewParams::turned`), or as it is with none.
#[expect(dead_code, reason = "M4 unit 9A calls it")]
pub(crate) fn turned(view: ViewParams, stab: Option<&Stabilizer>, clip_s: f64) -> ViewParams {
    let _ = (stab, clip_s);
    let _ = view;
    todo!("M4 unit 9A")
}

/// The strip's columns for `motion` across `columns` points.
#[expect(dead_code, reason = "M4 unit 9A calls it")]
fn strip(motion: &MediaMotion, columns: usize) -> Strip {
    let _ = (motion, columns);
    todo!("M4 unit 9A")
}
