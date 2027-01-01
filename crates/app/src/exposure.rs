//! The Stitch pane's Exposure line (M3 plan 13.3, 16): its analysis job,
//! its quiet rerun, Match now, and the tests' hold.
//!
//! The line shows the stored gains' mode as three radio buttons, Off,
//! Fixed and Auto, and the ratio of lens B's level to lens A's that the
//! gains at the frame on screen take out ([`ratio_words`]). Under Fixed,
//! [`MATCH_NOW`] measures that ratio from the two frames on screen and
//! records it as one [`MATCH_STEP`]. Under Auto, a track measured under
//! another tune of the lenses is stale ([`STALE`]): the viewer uses it
//! until [`ANALYSE`], or the quiet rerun an edit arms, records the
//! analysis's track as one [`EXPOSURE_STEP`].
//!
//! The analysis runs on a job of its own (`analyse`), on the window's
//! [`AppState::exposure_pace`], so that it stands aside while the viewer
//! plays, saying so ([`crate::fine_tune::WAITING`]), and ends on Cancel.
//! Its answer, and Match now's, is an edit: it is taken only while the
//! project, the media and the stored source it was asked on still hold
//! (`spherecut_export::analysis::still_holds`), and held while a number
//! of the pane's is being changed. The UI thread never waits on either
//! (D34): their workers read files and the GPU on their own threads.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use spherecut_core::Time;
use spherecut_core::project::{Analysed, DualFisheye, Edit, Gains, MediaId};
use spherecut_export::Decoder;
use spherecut_export::analysis::{
    self, AnalysisError, AnalysisFault, Frames, Outcome, Progress, Request, StripsOn,
};
use spherecut_render::seam::{StripSpec, gain};
use spherecut_render::still::SlotStrips;
use spherecut_render::{Gpu, GpuFrame};
use spherecut_sphere::rig::Rig;

use crate::app::AppState;
use crate::fine_tune::{
    CANCEL, EstimateStep, NEEDS_PAIR, STITCH_CHANGED, UNDONE, WAITING, says_why,
};
use crate::jobs::{Job, Poll, Threads};
use crate::stitch::StitchPane;
use crate::viewer::ViewerSource;

/// The line's label, and its AccessKit region's, which every query of
/// the line's words is made inside.
pub const EXPOSURE: &str = "Exposure";
/// The mode of no matching: every gain 1 (M3 plan 13.3).
pub const OFF: &str = "Off";
/// The mode of one gain per lens and channel, set by hand or by
/// [`MATCH_NOW`].
pub const FIXED: &str = "Fixed";
/// The mode of the track an analysis measured.
pub const AUTO: &str = "Auto";
/// Fixed's button: the gains measured from the two frames on screen.
pub const MATCH_NOW: &str = "Match now";
/// The button that analyses the clip again, shown while the stored track
/// is stale.
pub const ANALYSE: &str = "Analyse";
/// The undo step of an analysis's track: the driver's own label, which
/// the agent's job names too.
pub const EXPOSURE_STEP: &str = spherecut_export::analysis::STEP_LABEL;
/// The undo step of Match now's gains, named after its button as
/// Estimate distance's is.
pub const MATCH_STEP: &str = "Match now";
/// The undo step of a mode chosen.
pub const MODE_STEP: &str = "Set the exposure mode";
/// The line's row while an analysis runs, with its count of samples.
pub const ANALYSING: &str = "Analysing the exposure…";
/// The line's row while Match now runs.
pub const MATCHING: &str = "Matching the exposure…";
/// The stale track's note (M3 plan 16): it was measured under another
/// tune of the lenses, and the viewer uses it until it is analysed again.
pub const STALE: &str = "Measured under another stitch: used until it is analysed again";
/// Why Match now can't be pressed while the viewer plays: it reads the
/// two frames on screen, which move.
pub const PAUSE_TO_MATCH: &str = "Pause to match";
/// Match now's line when a channel had too few samples at the seam to
/// measure: nothing is set, and the line names the channels after it.
pub const MATCH_UNMEASURED: &str = "Nothing set: too few samples at the seam";
/// How long the window is quiet before an armed rerun starts (M3 plan
/// 16): the viewer stopped, no number being changed, no seam drag up and
/// no revision made.
pub const QUIET: Duration = Duration::from_secs(1);

/// How often a job held at a [`Hold`] looks whether it may go on.
const HOLD_LOOK: Duration = Duration::from_millis(2);

/// The channels' names, in the order of a gain's.
const CHANNELS: [&str; 3] = ["red", "green", "blue"];

/// The stored gains' mode (M3 plan 13.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// [`Gains::Off`].
    Off,
    /// [`Gains::Fixed`].
    Fixed,
    /// [`Gains::Auto`].
    Auto,
}

impl Mode {
    /// The mode of `gains`.
    pub fn of(gains: &Gains) -> Mode {
        match gains {
            Gains::Off {} => Mode::Off,
            Gains::Fixed { .. } => Mode::Fixed,
            Gains::Auto { .. } => Mode::Auto,
        }
    }

    /// Its radio button's label: [`OFF`], [`FIXED`] or [`AUTO`].
    fn label(self) -> &'static str {
        match self {
            Mode::Off => OFF,
            Mode::Fixed => FIXED,
            Mode::Auto => AUTO,
        }
    }
}

/// The ratio of lens B's level to lens A's that gains take out, by
/// channel, from `log_ratio`, ln of block 1's level over block 0's:
/// "lens B / lens A: red 1.050, green 1.000, blue 0.952", each e^L to
/// three decimals, which is never negative, so never "-0.000".
pub fn ratio_words(log_ratio: [f64; 3]) -> String {
    let [r, g, b] = log_ratio.map(f64::exp);
    format!("lens B / lens A: red {r:.3}, green {g:.3}, blue {b:.3}")
}

/// An analysis under way, as the line shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Running {
    /// The viewer playing (`want_play`): the line reads the viewer's
    /// state, not the pace's, so it says the analysis waits whether or
    /// not its job stands aside (under `Controls::exposure_unpaced` it
    /// decodes meanwhile). The analysis's count is what shows it stood
    /// aside (the review's E19).
    Waiting,
    /// Measuring: samples done of samples to do, none known before the
    /// clip is probed.
    Counting { done: u64, total: u64 },
}

/// The Exposure line's whole state for one pass, read before the pane's
/// form borrows the doc (`line`).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// The stored gains' mode, which the radio buttons show: never Auto
    /// while an Auto analysis is only pending.
    mode: Mode,
    /// ln of lens B's level over lens A's that the stored gains take out
    /// at the frame on screen ([`Gains::at`]), by channel; none under
    /// Off.
    ratio: Option<[f64; 3]>,
    /// The stored track is stale: an Auto track whose basis isn't the
    /// stored tune's (`analysis::track_is_stale` of the stored source,
    /// never of the tune being changed).
    stale: bool,
    /// The analysis under way, if any.
    analysing: Option<Running>,
    /// Match now runs.
    matching: bool,
    /// The pass drew a stitched pair, whose two frames Match now reads.
    pair: bool,
    /// The viewer plays (`snapshot.want_play`).
    playing: bool,
    /// The last answer's line, marked [`UNDONE`] while its step is.
    said: Option<String>,
}

/// What the line asks for, acted on by `press` once the pane's form has
/// let go of the doc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// A mode's radio button.
    Mode(Mode),
    /// [`ANALYSE`].
    Analyse,
    /// [`CANCEL`]: the analysis under way ended.
    Cancel,
    /// [`MATCH_NOW`].
    MatchNow,
}

/// The Exposure line's own state, which `StitchPane::exposure` holds:
/// `Reframe::let_go` replaces the whole pane, so all of it goes with a
/// project, its jobs handed to the threads first (`let_jobs_go`).
#[derive(Debug, Default)]
pub struct ExposurePane {
    /// The analysis under way, its answer held in its job while a number
    /// is being changed.
    analysing: Option<Analysing>,
    /// An analysis asked for while a cancelled one still winds down, its
    /// worker not yet at its next stand-aside or read: [`poll`] starts it
    /// on the pass that drops that one, one job at a time. Cancel
    /// forgets it.
    again: bool,
    /// Match now under way, its answer held as the analysis's is.
    matching: Option<Matching>,
    /// The last answer's line: what it recorded, or why it recorded
    /// nothing.
    said: Option<String>,
    /// The step the last answer made, followed through the history so
    /// that [`ExposurePane::said`] is marked [`UNDONE`] only while it is
    /// undone (T21). `None` for a line of no step.
    step: Option<EstimateStep>,
    /// The quiet count of the rerun.
    quiet: Quiet,
}

/// The quiet rerun's count (M3 plan 16).
#[derive(Debug, Default)]
struct Quiet {
    /// The project's revision at the last pass.
    revision: Option<u64>,
    /// When the window last became quiet, while it still is.
    since: Option<Instant>,
    /// A recorded step left the track stale: an analysis starts once the
    /// window has been quiet for [`QUIET`].
    armed: bool,
}

/// What an answer was asked for: it is taken only while the project's
/// generation, the media and the stored source hold. The source is
/// compared through `analysis::still_holds`, the tune's basis, then the
/// pair's tracks, calibration and geometry, then the gains, and never
/// through the rig's revision, which a gains-only or a feather edit moves
/// and on which the track doesn't rest.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    /// The project's `Reframe` generation.
    generation: u64,
    /// The media analysed.
    media: MediaId,
    /// The source as stored at the press.
    source: DualFisheye,
}

impl Key {
    /// The key of what `s` stores now; none with no camera's pair.
    fn now(s: &AppState) -> Option<Key> {
        let doc = s.reframe.doc.as_ref()?;
        Some(Key {
            generation: s.reframe.generation(),
            media: doc.media()?.id,
            source: doc.camera()?.clone(),
        })
    }

    /// Whether an answer asked under this key may be taken in `s` now.
    fn holds(&self, s: &AppState) -> bool {
        let Some(doc) = &s.reframe.doc else {
            return false;
        };
        let (Some(media), Some(source)) = (doc.media(), doc.camera()) else {
            return false;
        };
        s.reframe.generation() == self.generation
            && media.id == self.media
            && analysis::still_holds(&self.source, source).is_ok()
    }
}

/// An analysis under way ([`analyse`]).
#[derive(Debug)]
pub(crate) struct Analysing {
    /// The worker's run of `analysis::analyse`, or why it gave no track.
    job: Job<Result<Outcome, AnalysisError>>,
    /// Set by Cancel: the driver's stand-aside and its decoders'
    /// interrupt read it.
    cancel: Arc<AtomicBool>,
    /// How far it has got.
    progress: Arc<Progress>,
    /// What it was asked on.
    key: Key,
}

/// Match now under way.
#[derive(Debug)]
pub(crate) struct Matching {
    /// The worker's reading of the two frames' ratio
    /// (`gain::frame_log_ratio`), or a render error in its words.
    job: Job<Result<[Option<f64>; 3], String>>,
    /// What it was asked on.
    key: Key,
    /// The frame on screen's clip time at the press.
    at: Time,
}

/// The tests' slow exposure analysis (M3 plan 13.5's M3.15 case), set
/// through `Controls::exposure_hold`: the analysis's and Match now's
/// workers wait at it first, on their own threads, while it is shut. Two
/// atomics and no lock, since the app's clippy.toml bans the lock and the
/// condition variable's waits, in `crate::profile::ProfileHold`'s shape;
/// shut again after a release, so that one test holds two phases' jobs.
#[derive(Debug, Default)]
pub struct Hold {
    /// Jobs may go on.
    open: AtomicBool,
    /// How many jobs wait now.
    waiting: AtomicUsize,
}

impl Hold {
    /// A hold, shut.
    pub fn new() -> Hold {
        Hold::default()
    }

    /// Shut: a job that comes to it from now waits.
    pub fn close(&self) {
        self.open.store(false, Ordering::SeqCst);
    }

    /// Open: every job waiting goes on, and none waits until it is shut
    /// again.
    pub fn release(&self) {
        self.open.store(true, Ordering::SeqCst);
    }

    /// Whether it is open.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// How many jobs wait at it now, so that a test steps until the jobs
    /// it expects are held rather than guessing.
    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }

    /// A job's first step: counted in, a look every 2 ms until the hold
    /// is open, counted out. It calls `spherecut_core::may_block` first,
    /// so that the UI thread never waits here.
    #[expect(
        clippy::disallowed_methods,
        reason = "an exposure job's test hold, on the job's thread"
    )]
    pub(crate) fn wait(&self) {
        spherecut_core::may_block("an exposure job's test hold");
        self.waiting.fetch_add(1, Ordering::SeqCst);
        while !self.open.load(Ordering::SeqCst) {
            std::thread::sleep(HOLD_LOOK);
        }
        self.waiting.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The line's state for this pass, from the stored source, the jobs and
/// the frame on screen. Called by the pane each pass it is drawn, before
/// its form.
pub(crate) fn line(s: &AppState) -> Line {
    let source = s.reframe.doc.as_ref().and_then(|d| d.camera());
    let pane = &s.reframe.stitch.exposure;
    let undone = match (pane.step, &s.reframe.doc) {
        (Some(step), Some(doc)) => !step.done_in(&doc.history),
        _ => false,
    };
    let playing = s.snapshot.want_play;
    let ratio = source.and_then(|d| match d.gains {
        Gains::Off {} => None,
        Gains::Fixed { .. } | Gains::Auto { .. } => {
            let g = d.gains.at(s.frame_time());
            Some([0, 1, 2].map(|c| (g[0][c] / g[1][c]).ln()))
        }
    });
    Line {
        mode: source.map_or(Mode::Off, |d| Mode::of(&d.gains)),
        ratio,
        stale: source.is_some_and(analysis::track_is_stale),
        analysing: pane.analysing.as_ref().map(|a| {
            if playing {
                Running::Waiting
            } else {
                Running::Counting {
                    done: a.progress.samples_done.load(Ordering::Relaxed),
                    total: a.progress.samples_total.load(Ordering::Relaxed),
                }
            }
        }),
        matching: pane.matching.is_some(),
        pair: pair_on_screen(s),
        playing,
        said: pane.said.as_ref().map(|said| {
            if undone {
                format!("{said} {UNDONE}")
            } else {
                said.clone()
            }
        }),
    }
}

/// Whether the pass drew a stitched pair, whose two frames Match now
/// reads, as Measure seam reads them.
fn pair_on_screen(s: &AppState) -> bool {
    matches!(&s.overview_frame, Some((ViewerSource::Pair { .. }, _)))
}

/// The running row's words: [`WAITING`] while the viewer plays, which
/// the paced job stands aside for ([`Running::Waiting`]), else
/// [`ANALYSING`] with its count once it is known.
fn running_words(running: Running) -> String {
    match running {
        Running::Waiting => WAITING.to_owned(),
        Running::Counting { total: 0, .. } => ANALYSING.to_owned(),
        Running::Counting { done, total } => format!("{ANALYSING} {done} of {total} samples"),
    }
}

/// The Exposure line, in the pane's pair branch between Estimate
/// distance's rows and the Profile line, inside an AccessKit region of
/// its own labelled [`EXPOSURE`]: its label, the three modes as radio
/// buttons showing the stored mode, the ratio's words, then Fixed's
/// [`MATCH_NOW`], disabled with its reason ([`NEEDS_PAIR`] with no pair
/// on screen, [`PAUSE_TO_MATCH`] while the viewer plays, none while it
/// runs), or a stale track's [`STALE`] note and [`ANALYSE`], disabled
/// while an analysis runs; wrapping at the pane's width on screen, or on
/// one row when `unwrapped` (`Controls::exposure_unwrapped`, a test's
/// control). Under them, while an analysis runs, its row
/// ([`running_words`]) with [`CANCEL`]; while Match now runs,
/// [`MATCHING`]; then the last answer's line. The press, if any.
pub(crate) fn line_ui(ui: &mut egui::Ui, line: &Line, unwrapped: bool) -> Option<Press> {
    let mut press = None;
    ui.scope_builder(egui::UiBuilder::new().accessibility_label(EXPOSURE), |ui| {
        // The pane's own width, what of it is on screen, as Advanced's
        // lines under its grid take it (`stitch::geometry_section`): the
        // grid, in a column narrowed past its switches, has widened the
        // pane's ui past it. Never less than a point.
        let width = (ui.clip_rect().right() - ui.cursor().left()).max(1.0);
        ui.set_max_width(width);
        let row = |ui: &mut egui::Ui| {
            ui.label(format!("{EXPOSURE}:"));
            for mode in [Mode::Off, Mode::Fixed, Mode::Auto] {
                if ui.radio(line.mode == mode, mode.label()).clicked() {
                    press = Some(Press::Mode(mode));
                }
            }
            if let Some(ratio) = line.ratio {
                ui.label(ratio_words(ratio));
            }
            if line.mode == Mode::Fixed {
                let on = line.pair && !line.playing && !line.matching;
                let button = ui.add_enabled(on, egui::Button::new(MATCH_NOW));
                let why = if !line.pair {
                    Some(NEEDS_PAIR)
                } else if line.playing {
                    Some(PAUSE_TO_MATCH)
                } else {
                    None
                };
                if says_why(ui, &button, why).clicked() {
                    press = Some(Press::MatchNow);
                }
            }
            if line.stale {
                ui.weak(STALE);
                let button = ui.add_enabled(line.analysing.is_none(), egui::Button::new(ANALYSE));
                if button.clicked() {
                    press = Some(Press::Analyse);
                }
            }
        };
        if unwrapped {
            ui.horizontal(row);
        } else {
            ui.horizontal_wrapped(row);
        }
        if let Some(running) = line.analysing {
            ui.horizontal_wrapped(|ui| {
                ui.label(running_words(running));
                if ui.button(CANCEL).clicked() {
                    press = Some(Press::Cancel);
                }
            });
        }
        if line.matching {
            ui.label(MATCHING);
        }
        if let Some(said) = &line.said {
            ui.label(said);
        }
        // The region's rect on screen, which egui gives a widget's node
        // and not a region's, for AccessKit: what of the line is in view.
        let shown = ui.min_rect().intersect(ui.clip_rect());
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_bounds(egui::accesskit::Rect {
                x0: shown.min.x.into(),
                y0: shown.min.y.into(),
                x1: shown.max.x.into(),
                y1: shown.max.y.into(),
            });
        });
    });
    press
}

/// A press of the line's acted on, now that the pane's form has let go
/// of the doc.
pub(crate) fn press(s: &mut AppState, press: Press) {
    match press {
        Press::Mode(mode) => choose(s, mode),
        Press::Analyse => analyse(s),
        Press::Cancel => cancel(s),
        Press::MatchNow => match_now(s),
    }
}

/// A mode chosen (M3 plan 13.3; DECISIONS D72's window bullet). Off or
/// Fixed cancels a running analysis first, whose answer would otherwise
/// land on gains the choice left as they were, then records the mode as
/// one [`MODE_STEP`] unless it is stored already: Off as `Gains::Off`,
/// Fixed as the stored gains at the frame on screen (ones from Off, the
/// track's value from Auto, so that the picture doesn't jump). Auto
/// records nothing: it starts an analysis, unless Auto is stored or one
/// runs (one cancelled and still winding down, it starts once that one
/// has ended), and the track is stored only by its answer's step, since
/// validate refuses an Auto track with no samples; Cancel leaves the
/// stored mode. The line's last answer stays as it is.
fn choose(s: &mut AppState, mode: Mode) {
    let Some(stored) = s.reframe.doc.as_ref().and_then(|d| d.camera()) else {
        return;
    };
    let was = Mode::of(&stored.gains);
    let gains = match mode {
        Mode::Auto => {
            if was != Mode::Auto {
                analyse(s);
            }
            return;
        }
        Mode::Off => Gains::Off {},
        Mode::Fixed => Gains::Fixed {
            rgb: stored.gains.at(s.frame_time()),
        },
    };
    cancel(s);
    if was != mode {
        record(s, MODE_STEP, gains);
    }
}

/// `gains` recorded as one `set_stitch` step `label` of the media's,
/// which keeps the tune and the stitch profile (M3 plan amendment 9),
/// through `stitch::record`, which shows a refusal's words by the line.
/// The revision after the step, or none when nothing was recorded.
fn record(s: &mut AppState, label: &'static str, gains: Gains) -> Option<u64> {
    let doc = s.reframe.doc.as_ref()?;
    let (media, revision) = (doc.media()?.id, doc.project.revision());
    let edits = [Edit::SetStitch {
        media,
        tune: None,
        gains: Some(gains),
        profile: None,
    }];
    crate::stitch::record(s, label, &edits);
    let doc = s.reframe.doc.as_ref()?;
    let now = doc.project.revision();
    let step = doc.history.undo_step()?;
    (now != revision && step.after == now).then_some(step.after)
}

/// An answer's `gains` recorded as one step `label`, and the line's last
/// answer `said` with the step it made, followed through the history;
/// no line and no step when nothing was recorded, the refusal's words
/// shown by the line instead.
fn take_answer(s: &mut AppState, label: &'static str, gains: Gains, said: String) {
    let made = record(s, label, gains);
    let pane = &mut s.reframe.stitch.exposure;
    pane.said = made.map(|_| said);
    pane.step = made.map(EstimateStep::new);
}

/// Each pass, from `tick`: the last answer's step looked for in the
/// history (`EstimateStep::done_in`), so that the line still knows it as
/// done or undone once the history lets it go; then the analysis's answer
/// ([`poll_analysis`]), an analysis asked for while a cancelled one wound
/// down started once that one is dropped ([`ExposurePane::again`]),
/// Match now's answer ([`poll_matching`]), and the quiet count
/// ([`quiet`]).
pub(crate) fn poll(s: &mut AppState) {
    if let (Some(step), Some(doc)) = (&mut s.reframe.stitch.exposure.step, &s.reframe.doc) {
        step.done = step.done_in(&doc.history);
    }
    poll_analysis(s);
    let pane = &mut s.reframe.stitch.exposure;
    if pane.analysing.is_none() && std::mem::take(&mut pane.again) {
        analyse(s);
    }
    poll_matching(s);
    quiet(s);
}

/// Whether a number of the pane's is being changed, which holds an
/// answer: taking it would record over the change, and `stitch::record`
/// drops the change's preview.
fn changing(s: &AppState) -> bool {
    s.reframe
        .doc
        .as_ref()
        .is_some_and(|d| d.tune_preview.is_some())
}

/// The analysis's answer, once its job has one and no number is being
/// changed: a job that ended without one logged; an answer after Cancel
/// ignored; an error's words the line's; a track taken by [`take_track`].
fn poll_analysis(s: &mut AppState) {
    let held = changing(s);
    let pane = &mut s.reframe.stitch.exposure;
    let Some(a) = pane.analysing.take() else {
        return;
    };
    let cancelled = a.cancel.load(Ordering::Relaxed);
    if held && !cancelled {
        pane.analysing = Some(a);
        return;
    }
    let answer = match a.job.poll() {
        Poll::Pending => {
            pane.analysing = Some(a);
            return;
        }
        Poll::Lost => {
            tracing::error!("the exposure analysis ended without an answer");
            return;
        }
        Poll::Done(_) if cancelled => return,
        Poll::Done(answer) => answer,
    };
    match answer {
        Ok(outcome) => take_track(s, &a.key, outcome),
        Err(e) => {
            pane.said = Some(crate::stitch::drawable(&e.to_string()));
            pane.step = None;
        }
    }
}

/// An analysis's track taken: while its key holds, one [`EXPOSURE_STEP`]
/// of it, which keeps the tune and its profile, and the answered line
/// ([`analysed_line`]); otherwise [`STITCH_CHANGED`] and no edit. Its
/// caller holds it while a number is being changed.
fn take_track(s: &mut AppState, key: &Key, outcome: Outcome) {
    if !key.holds(s) {
        let pane = &mut s.reframe.stitch.exposure;
        pane.said = Some(STITCH_CHANGED.to_owned());
        pane.step = None;
        return;
    }
    let said = analysed_line(&outcome);
    take_answer(s, EXPOSURE_STEP, outcome.gains, said);
}

/// An analysis's answered line: the samples it measured, of the file or
/// its LRV, and the exposure changes and lost frames it read.
fn analysed_line(outcome: &Outcome) -> String {
    let (samples, file) = match &outcome.gains {
        Gains::Auto {
            log_ratio, input, ..
        } => (
            log_ratio.len(),
            match input.file {
                Analysed::Master => "the file",
                Analysed::Lrv => "its LRV",
            },
        ),
        Gains::Off {} | Gains::Fixed { .. } => (outcome.raw.len(), "the file"),
    };
    let mut said = format!("Analysed {samples} samples of {file}");
    let changes = outcome.starts.len().saturating_sub(1);
    if changes > 0 {
        said.push_str(&format!(", {changes} exposure changes among them"));
    }
    if !outcome.lost.is_empty() {
        said.push_str(&format!(
            ", {} held over a frame that never came or is damaged",
            outcome.lost.len()
        ));
    }
    said
}

/// Match now's answer, once its job has one and no number is being
/// changed: while its key holds, with every channel measured, one
/// [`MATCH_STEP`] of `Gains::Fixed` at e^(+L/2) for lens A and e^(−L/2)
/// for lens B by channel, so that the two meet at √(L0·L1) as
/// `Gains::at` splits an Auto ratio, and the matched line
/// ([`matched_line`]); with a channel unmeasured, nothing and
/// [`unmeasured_line`]; [`STITCH_CHANGED`] when the key no longer holds;
/// a render error's words. A job that ended without an answer is logged.
///
/// L isn't clamped. Past ln 16 in a channel (|L| > `gain::LOG_RATIO_MAX`)
/// the split is a gain past validate's 0.25 to 4, so the step is refused:
/// nothing is recorded, the line shows no matched line, and the pane
/// shows validate's words under the Exposure line, as for any refused
/// edit (`crate::stitch::record`). The Auto analysis clamps a track's
/// smoothed ratio there instead (`gain::to_f32`); Match now's one pair
/// of gains, clamped, would be recorded as a match while leaving a step
/// at the seam it was pressed to take out (the review's E17; D72).
fn poll_matching(s: &mut AppState) {
    let held = changing(s);
    let pane = &mut s.reframe.stitch.exposure;
    let Some(m) = pane.matching.take() else {
        return;
    };
    if held {
        pane.matching = Some(m);
        return;
    }
    let answer = match m.job.poll() {
        Poll::Pending => {
            pane.matching = Some(m);
            return;
        }
        Poll::Lost => {
            tracing::error!("Match now ended without an answer");
            return;
        }
        Poll::Done(answer) => answer,
    };
    let said = match answer {
        Err(words) => crate::stitch::drawable(&words),
        Ok(_) if !m.key.holds(s) => STITCH_CHANGED.to_owned(),
        Ok([Some(r), Some(g), Some(b)]) => {
            let l = [r, g, b];
            let rgb = [l.map(|l| (l / 2.0).exp()), l.map(|l| (-l / 2.0).exp())];
            take_answer(s, MATCH_STEP, Gains::Fixed { rgb }, matched_line(m.at));
            return;
        }
        Ok(l) => unmeasured_line(l),
    };
    let pane = &mut s.reframe.stitch.exposure;
    pane.said = Some(said);
    pane.step = None;
}

/// Match now's answered line: the clip time of the frames it measured.
fn matched_line(at: Time) -> String {
    format!("Matched at {:.3} s", at.to_secs_f64())
}

/// Match now's line when a channel had too few samples:
/// [`MATCH_UNMEASURED`] and the channels.
fn unmeasured_line(log_ratio: [Option<f64>; 3]) -> String {
    let lacking: Vec<&str> = CHANNELS
        .iter()
        .zip(log_ratio)
        .filter(|(_, l)| l.is_none())
        .map(|(name, _)| *name)
        .collect();
    format!("{MATCH_UNMEASURED} ({})", lacking.join(", "))
}

/// The quiet rerun (M3 plan 16), each pass with a camera's pair: when the
/// project's revision differs from the last pass's (a saved project's
/// load sets it as loaded, [`loaded`]), the count starts
/// again, and the rerun is armed if the stored track is stale and the
/// revision was made by a recorded step (`undo_step().after` is it; an
/// undo and a redo each make a revision of their own, which it isn't),
/// or by any revision under `Controls::rerun_on_undo`; a track no longer
/// stale disarms. The count runs only while the window is quiet: the
/// viewer stopped, no number being changed and no seam drag up, whatever
/// tab is forward. [`QUIET`] (or `Controls::exposure_quiet`) after it
/// began, an armed rerun: an analysis running, not cancelled, whose key
/// still holds is left to land and disarms it; one keyed on another
/// source is cancelled, and the rerun waits for the pass that drops it,
/// as it waits out one already cancelled, which never lands; with none
/// running, [`analyse`], which disarms it.
fn quiet(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let Some(source) = doc.camera() else {
        return;
    };
    let revision = doc.project.revision();
    let stale = analysis::track_is_stale(source);
    let by_step = doc
        .history
        .undo_step()
        .is_some_and(|st| st.after == revision);
    let calm = !s.snapshot.want_play
        && doc.tune_preview.is_none()
        && s.reframe.stitch.editing.is_none()
        && s.reframe.stitch.seam_drag.is_none();
    let on_undo = s.controls.rerun_on_undo;
    let length = s.controls.exposure_quiet.unwrap_or(QUIET);
    let now = Instant::now();
    let q = &mut s.reframe.stitch.exposure.quiet;
    if q.revision != Some(revision) {
        q.revision = Some(revision);
        q.since = None;
        q.armed = stale && (by_step || on_undo);
    }
    if !stale {
        q.armed = false;
    }
    if !calm {
        q.since = None;
        return;
    }
    let since = *q.since.get_or_insert(now);
    if !q.armed || now.duration_since(since) < length {
        return;
    }
    let running = s.reframe.stitch.exposure.analysing.as_ref().map(|a| {
        let holds = !a.cancel.load(Ordering::Relaxed) && a.key.holds(s);
        if !holds {
            a.cancel.store(true, Ordering::Relaxed);
        }
        holds
    });
    match running {
        Some(true) => s.reframe.stitch.exposure.quiet.armed = false,
        Some(false) => {}
        None => {
            analyse(s);
            s.reframe.stitch.exposure.quiet.armed = false;
        }
    }
}

/// What is left of the quiet count while the rerun is armed, the window
/// quiet and no analysis running, so that the window asks for the pass
/// that starts it.
pub(crate) fn quiet_left(s: &AppState) -> Option<Duration> {
    let pane = &s.reframe.stitch.exposure;
    if pane.analysing.is_some() {
        // [`pending`] asks for the passes until it is dropped.
        return None;
    }
    let q = &pane.quiet;
    let since = q.since.filter(|_| q.armed)?;
    let length = s.controls.exposure_quiet.unwrap_or(QUIET);
    Some(length.saturating_sub(since.elapsed()))
}

/// Whether an analysis or Match now runs, or holds its answer while a
/// number is being changed: the window asks for passes meanwhile, so that
/// an answer lands with no input. Public and hidden, as
/// [`analysis_decoded`] is, for the tests' binaries, which wait on it.
#[doc(hidden)]
pub fn pending(s: &AppState) -> bool {
    let pane = &s.reframe.stitch.exposure;
    pane.analysing.is_some() || pane.matching.is_some()
}

/// The frames the running analysis has decoded
/// (`Progress::frames_decoded`); none with none running. For the tests'
/// binaries, as `fine_tune::estimate_decoded` is.
#[doc(hidden)]
pub fn analysis_decoded(s: &AppState) -> Option<u64> {
    let a = s.reframe.stitch.exposure.analysing.as_ref()?;
    Some(a.progress.frames_decoded.load(Ordering::Relaxed))
}

/// Both jobs given up, as the project is let go or the window closes:
/// the analysis's cancel set first, so that its worker stops at its next
/// stand-aside or read, then each job's thread kept for the join at
/// exit; an analysis asked for while a cancelled one winds down
/// ([`ExposurePane::again`]) is forgotten.
pub(crate) fn let_jobs_go(pane: &mut StitchPane, threads: &mut Threads) {
    let pane = &mut pane.exposure;
    pane.again = false;
    if let Some(a) = pane.analysing.take() {
        a.cancel.store(true, Ordering::Relaxed);
        threads.keep(a.job);
    }
    if let Some(m) = pane.matching.take() {
        threads.keep(m.job);
    }
}

/// The analysis (M3 plan 16), on [`ANALYSE`], on Auto chosen or by the
/// quiet rerun: `analysis::analyse` on a worker of the media's file and
/// the stored source, at the 4 Hz instants, its verified LRV preferred,
/// on the window's [`AppState::exposure_pace`] (none under
/// `Controls::exposure_unpaced`) with the doctor's decode checks when
/// they are in. The worker waits at `Controls::exposure_hold` first when
/// one is set, then opens a GPU device of its own (`Gpu::beside`, on its
/// own thread, never the window's), else takes its strips on the CPU,
/// saying why in the log. Nothing while one runs, with no camera's pair
/// or with no file; while a cancelled one still winds down, asked for
/// again ([`ExposurePane::again`]), which [`poll`] starts on the pass
/// that drops that one. The last answer's line goes, and the quiet rerun
/// is disarmed at this revision: the job does its work.
pub(crate) fn analyse(s: &mut AppState) {
    let pane = &mut s.reframe.stitch.exposure;
    if let Some(a) = &pane.analysing {
        pane.again |= a.cancel.load(Ordering::Relaxed);
        return;
    }
    let Some(key) = Key::now(s) else {
        return;
    };
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let Some(media) = doc.media() else {
        return;
    };
    if media.path.as_os_str().is_empty() {
        return;
    }
    let revision = doc.project.revision();
    let (path, fingerprint) = (media.path.clone(), media.fingerprint.clone());
    let source = key.source.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    let progress = Arc::new(Progress::default());
    let pace = (!s.controls.exposure_unpaced).then(|| Arc::clone(&s.exposure_pace));
    let hold = s.controls.exposure_hold.clone();
    let decode_checks = crate::export::doctor_decode_checks(&s.doctor);
    let gpu = s.gpu.clone();
    let (stop, count) = (Arc::clone(&cancel), Arc::clone(&progress));
    let job = Job::spawn("exposure-analysis", move || {
        if let Some(hold) = hold {
            hold.wait();
        }
        if stop.load(Ordering::Relaxed) {
            return Err(AnalysisError::Cancelled);
        }
        let opening = Instant::now();
        let strips_on = match gpu.beside("exposure analysis") {
            Ok(device) => {
                tracing::info!(took = ?opening.elapsed(), "the exposure analysis's device opened");
                StripsOn::Gpu(device)
            }
            Err(e) => {
                tracing::warn!(error = %e, "the exposure analysis takes its strips on the CPU");
                StripsOn::Cpu
            }
        };
        analysis::analyse(Request {
            path: &path,
            fingerprint,
            source: &source,
            frames: Frames::FourHz,
            prefer_lrv: true,
            strips_on,
            decoder: Decoder::Auto,
            decode_checks,
            pace: pace.as_deref(),
            cancel: stop,
            progress: count,
            at: None,
            fault: AnalysisFault::default(),
        })
    });
    let pane = &mut s.reframe.stitch.exposure;
    pane.said = None;
    pane.step = None;
    pane.quiet.revision = Some(revision);
    pane.quiet.since = None;
    pane.quiet.armed = false;
    pane.analysing = Some(Analysing {
        job,
        cancel,
        progress,
        key,
    });
}

/// A new project made and opened (the making job's Ready arm, after the
/// stitch profile's default, `crate::profile::opened`): with
/// `AppState::exposure_on_open` set, its analysis started ([`analyse`],
/// nothing with no camera's pair or no file), keyed on the source as the
/// default's step left it, so that its "Exposure match" lands as a step
/// of its own after the default's and is undone on its own (M3 plan
/// 16's default; DECISIONS D72's window bullet). The profile's notice is
/// left as it is.
pub(crate) fn opened(s: &mut AppState) {
    if s.exposure_on_open {
        analyse(s);
    }
}

/// A saved project opened (the load's arm, `poll_loading`, once its doc
/// is set): the quiet count starts from the project's revision as
/// loaded, not armed, so that its first pass sees no new revision and
/// arms no rerun, even when its history comes back with a step on top
/// that left the Auto track stale (the review's E3; D72): opening a
/// saved project never arms the rerun, and Analyse reruns a stale track.
/// The next recorded step arms it as any does. Under
/// `Controls::rerun_on_load` the count is left as `Reframe::let_go` left
/// it.
pub(crate) fn loaded(s: &mut AppState) {
    if s.controls.rerun_on_load {
        return;
    }
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let revision = doc.project.revision();
    let q = &mut s.reframe.stitch.exposure.quiet;
    q.revision = Some(revision);
    q.since = None;
    q.armed = false;
}

/// Cancel: the analysis's flag set, which its stand-aside and its
/// decoders' interrupt read; the job is polled away as it ends, recording
/// nothing, and an analysis asked for while it winds down
/// ([`ExposurePane::again`]) is forgotten.
pub(crate) fn cancel(s: &mut AppState) {
    let pane = &mut s.reframe.stitch.exposure;
    pane.again = false;
    if let Some(a) = &pane.analysing {
        a.cancel.store(true, Ordering::Relaxed);
    }
}

/// Match now (M3 plan 13.3), on the press, under Fixed with the viewer
/// paused: the pass's stitched pair's two frames, the doc's rig and the
/// key of what is stored, read by [`matched`] on a worker that waits at
/// `Controls::exposure_hold` first when one is set; under
/// `Controls::match_on_the_ui_thread` the same runs here, on the UI
/// thread, never_blocks' control. Nothing while one runs, while the
/// viewer plays, with no pair on screen or under another mode. It never
/// cancels a running analysis: whichever answer lands second finds the
/// gains changed and is dropped by its key. The last answer's line goes.
fn match_now(s: &mut AppState) {
    if s.reframe.stitch.exposure.matching.is_some() || s.snapshot.want_play {
        return;
    }
    let Some(key) = Key::now(s) else {
        return;
    };
    if Mode::of(&key.source.gains) != Mode::Fixed {
        return;
    }
    let Some((ViewerSource::Pair { lenses, .. }, draw)) = &s.overview_frame else {
        return;
    };
    let (lenses, at) = (lenses.clone(), draw.frames[0].time);
    let Some((rig, _)) = s.reframe.doc.as_ref().and_then(|d| d.rig.as_ref()) else {
        return;
    };
    let rig = *rig;
    let gpu = s.gpu.clone();
    let job = if s.controls.match_on_the_ui_thread {
        Job::done(matched(&gpu, lenses, &rig))
    } else {
        let hold = s.controls.exposure_hold.clone();
        Job::spawn("match-now", move || {
            if let Some(hold) = hold {
                hold.wait();
            }
            matched(&gpu, lenses, &rig)
        })
    };
    let pane = &mut s.reframe.stitch.exposure;
    pane.said = None;
    pane.step = None;
    pane.matching = Some(Matching { job, key, at });
}

/// Match now's worker, in Measure seam's shape: a [`SlotStrips`] of its
/// own at the analysis's strip spec ([`StripSpec::TIER1`]) on the
/// window's device, both lenses' strips drawn from the slots' frames,
/// which are let go of as soon as the draw is submitted, read back
/// ([`SlotStrips::read`], which waits for the GPU), then
/// `gain::frame_log_ratio`, block 1's level over block 0's. A render
/// error in its words.
fn matched(gpu: &Gpu, lenses: [Arc<GpuFrame>; 2], rig: &Rig) -> Result<[Option<f64>; 3], String> {
    let mut strips = SlotStrips::new(gpu, StripSpec::TIER1).map_err(|e| e.to_string())?;
    strips
        .draw(gpu, [&lenses[0], &lenses[1]], rig)
        .map_err(|e| e.to_string())?;
    drop(lenses);
    let read = strips.read(gpu).map_err(|e| e.to_string())?;
    Ok(gain::frame_log_ratio(&read))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    use spherecut_core::Time;
    use spherecut_core::project::{
        Analysed, AnalysisInput, DualFisheye, Edit, Gains, Sampling, gains_basis,
    };
    use spherecut_export::DecodeReport;
    use spherecut_export::analysis::{AnalysisError, Outcome, Progress};
    use spherecut_media::backend::FfmpegBackend;
    use spherecut_playback::PlayerConfig;
    use spherecut_render::Gpu;
    use spherecut_render::seam::gain;
    use spherecut_sphere::rig::Tune;
    use spherecut_testkit::control::must_fail;

    use super::{
        ANALYSE, ANALYSING, AUTO, Analysing, EXPOSURE, EXPOSURE_STEP, FIXED, Hold, Key, Line,
        MATCH_NOW, MATCH_STEP, MATCH_UNMEASURED, MATCHING, MODE_STEP, Matching, Mode, OFF,
        PAUSE_TO_MATCH, Press, STALE, analysed_line, let_jobs_go, line, line_ui, matched_line,
        pending, poll, press, ratio_words, running_words, take_track, unmeasured_line,
    };
    use crate::app::{AppParts, AppState, DoctorRun, DoctorState, SpherecutApp};
    use crate::doc::Doc;
    use crate::fine_tune::{CANCEL, NEEDS_PAIR, STITCH_CHANGED, UNDONE, WAITING};
    use crate::jobs::{Job, Threads};
    use crate::settings::Settings;
    use crate::stitch::SEAM_WIDTH_STEP;

    /// An app on lavapipe with no file, as fine_tune.rs's lib tests build
    /// theirs.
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

    /// An app whose project is a camera's pair, its source read from a
    /// small synth file's trailer as fine_tune.rs's lib tests read one, in
    /// a folder named after `name` (the file gone after; nothing here
    /// decodes it), its history keeping at most `limit` steps; the quiet
    /// count an hour long, so that no rerun starts unless a test asks.
    fn camera_app(name: &str, limit: usize) -> SpherecutApp {
        use spherecut_core::project::{
            Caps, Fingerprint, History, Media, MediaId, MediaVideo, Source, Stabilize,
        };
        use spherecut_core::{FrameRate, Time};
        use spherecut_media::project::camera_source;
        use spherecut_synth::insv::{InsvSpec, write_insv};

        let dir = std::env::temp_dir().join(format!(
            "spherecut-app-exposure-{name}-{}",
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
        app.state.controls.exposure_quiet = Some(Duration::from_secs(3600));
        app
    }

    /// The stored source.
    fn stored(s: &AppState) -> DualFisheye {
        s.reframe.doc.as_ref().unwrap().camera().unwrap().clone()
    }

    /// How many steps are done.
    fn done(s: &AppState) -> usize {
        s.reframe.doc.as_ref().unwrap().history.cursor()
    }

    /// The labels of the steps done, oldest first.
    fn labels(s: &AppState) -> Vec<String> {
        let history = &s.reframe.doc.as_ref().unwrap().history;
        history.steps()[..history.cursor()]
            .iter()
            .map(|step| step.label.clone())
            .collect()
    }

    /// `tune` and `gains`, if any, stored as `label`'s own step.
    fn store(s: &mut AppState, label: &str, tune: Option<Tune>, gains: Option<Gains>) {
        let media = s.reframe.doc.as_ref().unwrap().media().unwrap().id;
        let edits = [Edit::SetStitch {
            media,
            tune,
            gains,
            profile: None,
        }];
        assert!(s.edit(label, &edits), "{label}");
    }

    /// Lens B's yaw stored at `deg`, as its own step.
    fn turn_lens_b(s: &mut AppState, deg: f64) {
        let mut tune = stored(s).tune;
        tune.lenses[1].ypr_deg[0] = deg;
        store(s, "Lens B yaw", Some(tune), None);
    }

    /// An Auto track of the open media measured under `tune`: three
    /// samples of a ratio a few per cent each way.
    fn auto_track(s: &AppState, tune: &Tune) -> Gains {
        let media = s.reframe.doc.as_ref().unwrap().media().unwrap();
        Gains::Auto {
            rate_hz: 4.0,
            log_ratio: vec![[0.05, 0.0, -0.05]; 3],
            basis: gains_basis(tune),
            input: AnalysisInput {
                file: Analysed::Master,
                fingerprint: media.fingerprint.clone(),
                frames: Sampling::Every { n: 7 },
            },
            estimator: gain::ESTIMATOR,
        }
    }

    /// An analysis's answer of `gains`, decoded in software.
    fn outcome(gains: Gains) -> Outcome {
        Outcome {
            gains,
            raw: vec![[Some(0.05), Some(0.0), Some(-0.05)]; 3],
            starts: vec![0],
            one_segment: None,
            lost: Vec::new(),
            lrv_passed_over: None,
            decode: DecodeReport {
                path: "software",
                fallback: None,
            },
            frames_decoded: 15,
        }
    }

    /// The key of an answer asked for when `source` was stored.
    fn key_of(s: &AppState, source: DualFisheye) -> Key {
        let doc = s.reframe.doc.as_ref().unwrap();
        Key {
            generation: s.reframe.generation(),
            media: doc.media().unwrap().id,
            source,
        }
    }

    /// An analysis under `key`, its job already done with `outcome`.
    fn landing(s: &mut AppState, key: Key, outcome: Outcome) {
        s.reframe.stitch.exposure.analysing = Some(Analysing {
            job: Job::done(Ok(outcome)),
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Progress::default()),
            key,
        });
    }

    /// Whether nothing was recorded since `before` steps: as many steps
    /// done, and the source as `was`.
    fn nothing_recorded(s: &AppState, before: usize, was: &DualFisheye) -> Result<(), String> {
        if done(s) != before {
            return Err(format!("{} steps done, {before} before", done(s)));
        }
        if stored(s) != *was {
            return Err("the stored source changed".into());
        }
        Ok(())
    }

    /// An analysis's answer whose key no longer holds is dropped, the line
    /// saying the stitch changed (T12, M3 plan amendment 14): a yaw
    /// stored after the press moves the tune's basis, and nothing is
    /// recorded. Control: the key's source given the edited tune, so that
    /// the basis check is left out, writes the track over.
    #[test]
    fn an_answer_after_the_basis_moved_is_dropped_as_stale() {
        let mut app = camera_app("basis", 100);
        let s = &mut app.state;
        let then = stored(s);
        let key = key_of(s, then.clone());
        turn_lens_b(s, 1.0);
        let now = stored(s);
        let before = done(s);
        let track = auto_track(s, &then.tune);
        landing(s, key, outcome(track.clone()));
        poll(s);
        nothing_recorded(s, before, &now).unwrap();
        assert_eq!(line(s).said.as_deref(), Some(STITCH_CHANGED));
        assert!(!pending(s), "the answer is dropped");

        let key = key_of(
            s,
            DualFisheye {
                tune: now.tune,
                ..then
            },
        );
        landing(s, key, outcome(track));
        poll(s);
        let why = must_fail("the basis left out", nothing_recorded(s, before, &now));
        eprintln!("the basis left out: {why}");
    }

    /// Whether the doc's tune preview is `tune`.
    fn preview_kept(s: &AppState, tune: Tune) -> Result<(), String> {
        match s.reframe.doc.as_ref().unwrap().tune_preview {
            Some(t) if t == tune => Ok(()),
            other => Err(format!("the preview is {other:?}")),
        }
    }

    /// An answer landing while a number of the pane's is being changed is
    /// held, the preview kept, over several passes, and recorded once the
    /// change is committed: one [`EXPOSURE_STEP`] above the change's own
    /// step, the change kept. Control: the answer taken at once with the
    /// preview up, through the line's own record path, drops the preview.
    #[test]
    fn an_answer_while_a_number_is_changed_is_held_until_it_ends() {
        let mut app = camera_app("held", 100);
        let s = &mut app.state;
        let then = stored(s);
        let key = key_of(s, then.clone());
        let feathered = Tune {
            feather_deg: 3.0,
            ..then.tune
        };
        s.reframe.doc.as_mut().unwrap().tune_preview = Some(feathered);
        let before = done(s);
        let track = auto_track(s, &then.tune);
        landing(s, key.clone(), outcome(track.clone()));
        for _ in 0..5 {
            poll(s);
        }
        nothing_recorded(s, before, &then).unwrap();
        preview_kept(s, feathered).unwrap();
        assert!(pending(s), "the answer is held");

        // The change committed as the pane commits a number.
        let media = key.media;
        crate::stitch::record(
            s,
            SEAM_WIDTH_STEP,
            &[Edit::SetStitch {
                media,
                tune: Some(feathered),
                gains: None,
                profile: None,
            }],
        );
        poll(s);
        assert_eq!(done(s), before + 2);
        assert_eq!(
            labels(s)[before..],
            [SEAM_WIDTH_STEP.to_owned(), EXPOSURE_STEP.to_owned()]
        );
        let now = stored(s);
        assert_eq!(now.tune, feathered, "the change is kept");
        assert_eq!(now.gains, track);
        assert!(!pending(s));

        let mut app = camera_app("held-control", 100);
        let s = &mut app.state;
        let key = key_of(s, stored(s));
        s.reframe.doc.as_mut().unwrap().tune_preview = Some(feathered);
        let track = auto_track(s, &stored(s).tune);
        take_track(s, &key, outcome(track));
        let why = must_fail("the answer taken at once", preview_kept(s, feathered));
        eprintln!("taken at once: {why}");
    }

    /// An answer landing after a mode change to Off is dropped: the gains
    /// it was asked on are gone. Control: the key's source given the
    /// stored gains, so that the gains are left out, records it.
    #[test]
    fn an_answer_after_the_gains_changed_is_dropped() {
        let mut app = camera_app("gains", 100);
        let s = &mut app.state;
        let track = auto_track(s, &stored(s).tune);
        store(s, "An Auto track", None, Some(track.clone()));
        let then = stored(s);
        let key = key_of(s, then.clone());
        store(s, MODE_STEP, None, Some(Gains::Off {}));
        let now = stored(s);
        let before = done(s);
        landing(s, key, outcome(track.clone()));
        poll(s);
        nothing_recorded(s, before, &now).unwrap();
        assert_eq!(line(s).said.as_deref(), Some(STITCH_CHANGED));

        let key = key_of(
            s,
            DualFisheye {
                gains: now.gains.clone(),
                ..then
            },
        );
        landing(s, key, outcome(track));
        poll(s);
        let why = must_fail("the gains left out", nothing_recorded(s, before, &now));
        eprintln!("the gains left out: {why}");
    }

    /// An analysis answered on what `s` stores now, polled in.
    fn answered(s: &mut AppState) -> String {
        let key = key_of(s, stored(s));
        let track = auto_track(s, &stored(s).tune);
        landing(s, key, outcome(track));
        poll(s);
        line(s).said.unwrap()
    }

    /// Whether the line shows its last answer `said` as it was.
    fn plain(s: &AppState, said: &str) -> Result<(), String> {
        match line(s).said {
            Some(shown) if shown == said => Ok(()),
            other => Err(format!("the line shows {other:?}, not {said:?}")),
        }
    }

    /// Whether the line shows `said` marked [`UNDONE`].
    fn marked(s: &AppState, said: &str) -> Result<(), String> {
        let want = format!("{said} {UNDONE}");
        match line(s).said {
            Some(shown) if shown == want => Ok(()),
            other => Err(format!("the line shows {other:?}, not {want:?}")),
        }
    }

    /// The stored distance at `q`, as `label`'s own step.
    fn store_q(s: &mut AppState, label: &str, q: f64) {
        let tune = Tune {
            q_per_m: q,
            ..stored(s).tune
        };
        store(s, label, Some(tune), None);
    }

    /// The line's last answer is marked [`UNDONE`] only while its step is
    /// undone (T21, M3 plan amendment 14), as Estimate distance's is
    /// (`an_estimates_line_is_marked_undone_only_while_its_step_is`), on
    /// a history of at most 3 steps, a pass between each change: as it
    /// was with a step after it, marked once both are undone, as it was
    /// once redone and once 3 more steps let it go from the history's
    /// bottom, done; marked when undone and replaced at the bottom; and
    /// marked when undone and replaced above an older step with no pass
    /// between. Controls: the as-it-was check given each undone line.
    #[test]
    fn the_line_is_marked_undone_only_while_its_step_is() {
        let mut app = camera_app("undone", 3);
        let s = &mut app.state;
        let said = answered(s);
        plain(s, &said).unwrap();
        store_q(s, "A step after it", 0.6);
        poll(s);
        plain(s, &said).unwrap();
        s.undo();
        poll(s);
        s.undo();
        poll(s);
        marked(s, &said).unwrap();
        let why = must_fail("the answer undone", plain(s, &said));
        eprintln!("undone: {why}");
        s.redo();
        poll(s);
        plain(s, &said).unwrap();
        for k in 0..3 {
            store_q(s, "A step after", 1.0 + f64::from(k));
            poll(s);
        }
        assert_eq!(s.reframe.doc.as_ref().unwrap().history.steps().len(), 3);
        plain(s, &said).unwrap();

        let mut app = camera_app("bottom", 3);
        let s = &mut app.state;
        let said = answered(s);
        s.undo();
        poll(s);
        store_q(s, "In its place", 0.3);
        poll(s);
        marked(s, &said).unwrap();
        let why = must_fail("undone and replaced at the bottom", plain(s, &said));
        eprintln!("replaced at the bottom: {why}");

        let mut app = camera_app("older", 3);
        let s = &mut app.state;
        store_q(s, "Before it", 0.3);
        let said = answered(s);
        s.undo();
        store_q(s, "In its place", 0.2);
        poll(s);
        marked(s, &said).unwrap();
        let why = must_fail("undone and replaced above an older step", plain(s, &said));
        eprintln!("replaced above an older step: {why}");
    }

    /// Whether `stale` reads the track as current.
    fn current(stale: bool) -> Result<(), String> {
        if stale {
            Err("the track reads as stale".into())
        } else {
            Ok(())
        }
    }

    /// The line reads the track as stale from the stored tune's basis and
    /// never from the tune being changed (M3 plan 16): a preview of
    /// another yaw leaves it current, a stored feather leaves it current,
    /// and a stored yaw makes it stale. Control: the stale reading given
    /// the preview's tune marks the first stale.
    #[test]
    fn stale_is_the_stored_tunes_basis_never_the_previews() {
        let mut app = camera_app("stale", 100);
        let s = &mut app.state;
        let track = auto_track(s, &stored(s).tune);
        store(s, "An Auto track", None, Some(track));
        let mut turned = stored(s).tune;
        turned.lenses[1].ypr_deg[0] = 2.0;
        s.reframe.doc.as_mut().unwrap().tune_preview = Some(turned);
        current(line(s).stale).unwrap();
        let previewed = DualFisheye {
            tune: turned,
            ..stored(s)
        };
        let why = must_fail(
            "the preview's tune read",
            current(spherecut_export::analysis::track_is_stale(&previewed)),
        );
        eprintln!("the preview's tune: {why}");
        s.reframe.doc.as_mut().unwrap().tune_preview = None;

        let feathered = Tune {
            feather_deg: 2.5,
            ..stored(s).tune
        };
        store(s, SEAM_WIDTH_STEP, Some(feathered), None);
        current(line(s).stale).unwrap();
        turn_lens_b(s, 2.0);
        assert!(line(s).stale, "a stored yaw leaves the track stale");
    }

    /// Whether the quiet rerun is armed.
    fn armed(s: &AppState) -> Result<(), String> {
        if s.reframe.stitch.exposure.quiet.armed {
            Ok(())
        } else {
            Err("not armed".into())
        }
    }

    /// Whether the quiet rerun is not armed.
    fn not_armed(s: &AppState) -> Result<(), String> {
        match armed(s) {
            Ok(()) => Err("armed".into()),
            Err(_) => Ok(()),
        }
    }

    /// Whether the analysis running is the one whose cancel flag is
    /// `flag`, its flag unset, alone at `hold`, and the rerun disarmed.
    fn kept(s: &AppState, flag: &Arc<AtomicBool>, hold: &Hold) -> Result<(), String> {
        let Some(a) = &s.reframe.stitch.exposure.analysing else {
            return Err("no analysis runs".into());
        };
        if !Arc::ptr_eq(&a.cancel, flag) {
            return Err("another analysis runs".into());
        }
        if flag.load(Ordering::SeqCst) {
            return Err("it was cancelled".into());
        }
        if hold.waiting() != 1 {
            return Err(format!("{} jobs wait at the hold", hold.waiting()));
        }
        not_armed(s)
    }

    /// Until `hold` holds `n` jobs, or 10 s.
    fn until_held(hold: &Hold, n: usize) {
        let end = Instant::now() + Duration::from_secs(10);
        while hold.waiting() < n {
            assert!(Instant::now() < end, "{} of {n} jobs held", hold.waiting());
            std::thread::yield_now();
        }
    }

    /// The quiet rerun is armed by a recorded step that leaves the track
    /// stale, and never by an undo or a redo (M3 plan 16), each of which
    /// makes a revision of its own: armed after two yaws, not after an
    /// undo that leaves the track stale, not after its redo. Then, with
    /// the jobs held and the quiet count none, an Analyse pressed after a
    /// stale-making edit is the one analysis that runs, its cancel unset,
    /// and the rerun disarmed by it. Controls: `rerun_on_undo` arms on the
    /// undo; the press made before the edit, whose key no longer holds at
    /// the quiet second, is cancelled by the rerun.
    #[test]
    fn the_quiet_second_arms_on_an_edit_and_never_on_undo() {
        let mut app = camera_app("quiet", 100);
        let s = &mut app.state;
        let track = auto_track(s, &stored(s).tune);
        store(s, "An Auto track", None, Some(track));
        poll(s);
        not_armed(s).unwrap();
        turn_lens_b(s, 1.0);
        poll(s);
        armed(s).unwrap();
        turn_lens_b(s, 2.0);
        poll(s);
        armed(s).unwrap();
        s.undo();
        poll(s);
        assert!(line(s).stale);
        not_armed(s).unwrap();
        s.redo();
        poll(s);
        not_armed(s).unwrap();
        s.controls.rerun_on_undo = true;
        s.undo();
        poll(s);
        let why = must_fail("armed on the undo", not_armed(s));
        eprintln!("rerun_on_undo: {why}");

        let hold = Arc::new(Hold::new());
        s.controls.exposure_hold = Some(Arc::clone(&hold));
        s.controls.exposure_quiet = Some(Duration::ZERO);
        s.controls.rerun_on_undo = false;
        turn_lens_b(s, 3.0);
        press(s, Press::Analyse);
        let flag = Arc::clone(&s.reframe.stitch.exposure.analysing.as_ref().unwrap().cancel);
        until_held(&hold, 1);
        for _ in 0..5 {
            poll(s);
        }
        kept(s, &flag, &hold).unwrap();

        let mut threads = Threads::default();
        let_jobs_go(&mut s.reframe.stitch, &mut threads);
        press(s, Press::Analyse);
        let flag = Arc::clone(&s.reframe.stitch.exposure.analysing.as_ref().unwrap().cancel);
        until_held(&hold, 2);
        turn_lens_b(s, 4.0);
        poll(s);
        let why = must_fail("the press's job kept", kept(s, &flag, &hold));
        eprintln!("pressed before the edit: {why}");

        s.controls.exposure_quiet = Some(Duration::from_secs(3600));
        let_jobs_go(&mut s.reframe.stitch, &mut threads);
        hold.release();
    }

    /// A test's own directory, removed with what it holds when dropped,
    /// so also when the test fails.
    struct TempDir(std::path::PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    /// The project's jobs polled, as the window's pass polls them, until
    /// `done` holds, or 10 s, saying `what`.
    fn until_ticked(s: &mut AppState, what: &str, done: impl Fn(&AppState) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            s.reframe_tick();
            if done(s) {
                return;
            }
            assert!(Instant::now() < end, "{what}: not within 10 s");
            std::thread::yield_now();
        }
    }

    /// The project saved at `path` opened again through the app's own
    /// load, as File ▸ Open opens it, its jobs polled until it is open.
    fn reopened(s: &mut AppState, path: &std::path::Path) {
        s.open(path.to_path_buf());
        until_ticked(s, "opened again", |s| {
            !s.reframe.loading() && s.reframe.doc.is_some()
        });
    }

    /// A saved project opened again arms no quiet rerun (the review's
    /// E3; D72), though its history comes back with the yaw that left its
    /// Auto track stale on top, which in the session arms it: saved
    /// through `AppState::save_to` and opened through `AppState::open`,
    /// the history kept, the track stale, one pass after the load, not
    /// armed. Controls, each must fail: the same yaw in the session, not
    /// armed; the file opened again under `Controls::rerun_on_load`,
    /// which leaves the count as `Reframe::let_go` left it, not armed.
    #[test]
    fn a_saved_project_opened_again_arms_no_rerun() {
        let mut app = camera_app("reopen", 100);
        let s = &mut app.state;
        let track = auto_track(s, &stored(s).tune);
        store(s, "An Auto track", None, Some(track));
        poll(s);
        turn_lens_b(s, 1.0);
        poll(s);
        let why = must_fail("the yaw in the session", not_armed(s));
        eprintln!("the yaw in the session: {why}");

        let dir = std::env::temp_dir().join(format!(
            "spherecut-app-exposure-reopen-{}",
            std::process::id()
        ));
        let _guard = TempDir(dir.clone());
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!(
            "reopen.{}",
            spherecut_core::project::file::EXTENSION
        ));
        s.save_to(path.clone(), false);
        until_ticked(s, "saved", |s| {
            !s.reframe.saving() && s.reframe.doc.as_ref().is_some_and(|d| !d.dirty())
        });
        let steps = done(s);
        let top = labels(s).last().cloned();

        reopened(s, &path);
        assert_eq!(done(s), steps, "the history kept");
        assert_eq!(labels(s).last().cloned(), top, "the yaw on top");
        assert!(line(s).stale, "the track stale");
        poll(s);
        not_armed(s).unwrap();
        assert!(!s.reframe.doc.as_ref().unwrap().dirty(), "clean");

        s.controls.rerun_on_load = true;
        reopened(s, &path);
        assert_eq!(done(s), steps, "the control: the history kept");
        poll(s);
        let why = must_fail("opened under rerun_on_load", not_armed(s));
        eprintln!("rerun_on_load: {why}");
    }

    /// Whether an analysis runs that isn't the one whose cancel flag is
    /// `was`, its own flag unset, alone at `hold`.
    fn fresh(s: &AppState, was: &Arc<AtomicBool>, hold: &Hold) -> Result<(), String> {
        let Some(a) = &s.reframe.stitch.exposure.analysing else {
            return Err("no analysis runs".into());
        };
        if Arc::ptr_eq(&a.cancel, was) {
            return Err("the cancelled analysis still runs".into());
        }
        if a.cancel.load(Ordering::SeqCst) {
            return Err("it was cancelled".into());
        }
        if hold.waiting() != 1 {
            return Err(format!("{} jobs wait at the hold", hold.waiting()));
        }
        Ok(())
    }

    /// The running analysis's cancel flag.
    fn flag(s: &AppState) -> Arc<AtomicBool> {
        let a = s.reframe.stitch.exposure.analysing.as_ref();
        Arc::clone(&a.expect("an analysis runs").cancel)
    }

    /// The cancelled analysis whose flag is `was`, held at `hold`, let go
    /// past it, the hold shut again once it has left, and the passes run
    /// until the pane drops it, or 10 s. How many passes that took.
    fn let_out(s: &mut AppState, was: &Arc<AtomicBool>, hold: &Hold) -> usize {
        assert!(
            was.load(Ordering::SeqCst),
            "the analysis let out is cancelled"
        );
        let end = Instant::now() + Duration::from_secs(10);
        hold.release();
        while hold.waiting() > 0 {
            assert!(Instant::now() < end, "the analysis never left the hold");
            std::thread::yield_now();
        }
        hold.close();
        let mut passes = 0;
        while s
            .reframe
            .stitch
            .exposure
            .analysing
            .as_ref()
            .is_some_and(|a| Arc::ptr_eq(&a.cancel, was))
        {
            assert!(Instant::now() < end, "the cancelled analysis never ended");
            poll(s);
            passes += 1;
            std::thread::yield_now();
        }
        passes
    }

    /// An analysis asked for while a cancelled one still winds down (its
    /// worker not yet at its next stand-aside or read) starts on the pass
    /// that drops that one, one job at a time, rather than being lost:
    /// Auto, then Fixed, which cancels its analysis, then Auto again; and
    /// a quiet rerun armed by a step after a Cancel, at whose second the
    /// cancelled analysis's key still holds, waits it out rather than
    /// leaving it to land, since it never will. Cancel forgets an ask
    /// still waiting. Control: the same check after Auto asked again and
    /// Cancel pressed, the cancelled analysis dropped, must fail.
    #[test]
    fn an_analysis_asked_for_while_a_cancelled_one_ends_starts_after_it() {
        let mut app = camera_app("again", 100);
        let s = &mut app.state;
        let hold = Arc::new(Hold::new());
        s.controls.exposure_hold = Some(Arc::clone(&hold));

        // Auto, Fixed, Auto.
        press(s, Press::Mode(Mode::Auto));
        let first = flag(s);
        until_held(&hold, 1);
        press(s, Press::Mode(Mode::Fixed));
        assert_eq!(labels(s), [MODE_STEP], "Fixed recorded");
        press(s, Press::Mode(Mode::Auto));
        assert!(
            Arc::ptr_eq(&flag(s), &first),
            "one job at a time: the cancelled one still the pane's"
        );
        let passes = let_out(s, &first, &hold);
        until_held(&hold, 1);
        fresh(s, &first, &hold).unwrap();
        eprintln!("Auto again: a fresh analysis {passes} passes after the release");

        // Auto asked again while the second winds down, then Cancel.
        let second = flag(s);
        press(s, Press::Cancel);
        press(s, Press::Mode(Mode::Auto));
        press(s, Press::Cancel);
        let passes = let_out(s, &second, &hold);
        for _ in 0..5 {
            poll(s);
        }
        assert!(
            s.reframe.stitch.exposure.analysing.is_none(),
            "Cancel forgets the ask: no analysis runs"
        );
        let why = must_fail("the ask Cancel forgot", fresh(s, &second, &hold));
        eprintln!("Cancel after the ask, {passes} passes to the drop: {why}");

        // The quiet rerun at a cancelled analysis whose key holds.
        let track = auto_track(s, &stored(s).tune);
        store(s, "An Auto track", None, Some(track));
        turn_lens_b(s, 1.0);
        poll(s);
        armed(s).unwrap();
        press(s, Press::Analyse);
        let third = flag(s);
        until_held(&hold, 1);
        press(s, Press::Cancel);
        let feathered = Tune {
            feather_deg: 2.5,
            ..stored(s).tune
        };
        store(s, SEAM_WIDTH_STEP, Some(feathered), None);
        s.controls.exposure_quiet = Some(Duration::ZERO);
        poll(s);
        armed(s).unwrap();
        let passes = let_out(s, &third, &hold);
        until_held(&hold, 1);
        fresh(s, &third, &hold).unwrap();
        eprintln!("the quiet rerun: a fresh analysis {passes} passes after the release");

        s.controls.exposure_quiet = Some(Duration::from_secs(3600));
        let mut threads = Threads::default();
        let_jobs_go(&mut s.reframe.stitch, &mut threads);
        hold.release();
    }

    /// The delay of the repaint the idle window `s` asks for, if any: a
    /// fresh context, whose repaint delay starts at `Duration::MAX`,
    /// calls its callback for any shorter one asked for, as profile.rs's
    /// lib test reads it.
    fn repaint_asked(s: &AppState) -> Result<Duration, String> {
        let ctx = egui::Context::default();
        let delay = Arc::new(AtomicU64::new(u64::MAX));
        let seen = Arc::clone(&delay);
        ctx.set_request_repaint_callback(move |info| {
            let ms = u64::try_from(info.delay.as_millis()).unwrap_or(u64::MAX - 1);
            seen.store(ms, Ordering::SeqCst);
        });
        s.request_repaint(&ctx);
        match delay.load(Ordering::SeqCst) {
            u64::MAX => Err("no repaint asked for".into()),
            ms => Ok(Duration::from_millis(ms)),
        }
    }

    /// The idle window asks for the passes the line needs: every 50 ms
    /// while an analysis or Match now runs (`exposure::pending` in
    /// `AppState::request_repaint`'s idle arm), so that an answer lands
    /// with no input; and, while the quiet rerun is armed and the window
    /// quiet, one at the quiet count's end (`quiet_left`), which starts
    /// the rerun. Controls: the idle window with neither, and with the
    /// rerun armed but a number being changed, asks for nothing.
    #[test]
    fn the_idle_window_repaints_for_the_lines_jobs_and_its_quiet_second() {
        let mut app = camera_app("repaint", 100);
        let s = &mut app.state;
        // `DoctorRun::Never`'s report never comes, which asks for a pass
        // every 50 ms of its own: lost, as profile.rs's lib tests have it.
        s.doctor = DoctorState::Lost;
        let why = must_fail("a repaint with neither", repaint_asked(s));
        eprintln!("the idle window with neither: {why}");

        let key = Key::now(s).unwrap();
        let (_answer, rx) = mpsc::channel();
        s.reframe.stitch.exposure.analysing = Some(Analysing {
            job: Job::from_receiver(rx),
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Progress::default()),
            key: key.clone(),
        });
        assert_eq!(
            repaint_asked(s),
            Ok(Duration::from_millis(50)),
            "an analysis running"
        );
        s.reframe.stitch.exposure.analysing = None;
        let (_answer, rx) = mpsc::channel();
        s.reframe.stitch.exposure.matching = Some(Matching {
            job: Job::from_receiver(rx),
            key,
            at: Time::ZERO,
        });
        assert_eq!(
            repaint_asked(s),
            Ok(Duration::from_millis(50)),
            "Match now running"
        );
        s.reframe.stitch.exposure.matching = None;

        // camera_app's quiet count, an hour long.
        let length = Duration::from_secs(3600);
        let track = auto_track(s, &stored(s).tune);
        store(s, "An Auto track", None, Some(track));
        turn_lens_b(s, 1.0);
        let counted = Instant::now();
        poll(s);
        armed(s).unwrap();
        let asked = repaint_asked(s).unwrap();
        let elapsed = counted.elapsed();
        assert!(
            asked <= length && length.saturating_sub(elapsed) <= asked + Duration::from_millis(1),
            "the quiet count's end asked for in {asked:?}, {elapsed:?} into {length:?}"
        );
        eprintln!("the quiet count: a repaint asked for in {asked:?}");

        let mut previewed = stored(s).tune;
        previewed.feather_deg = 2.5;
        s.reframe.doc.as_mut().unwrap().tune_preview = Some(previewed);
        poll(s);
        armed(s).unwrap();
        let why = must_fail("a repaint while a number is changed", repaint_asked(s));
        eprintln!("armed, a number being changed: {why}");
        s.reframe.doc.as_mut().unwrap().tune_preview = None;
    }

    /// Whether `label`'s button, in `h`'s [`EXPOSURE`] region, is disabled
    /// and says `why` as its AccessKit description, as profile.rs's lib
    /// test reads its line's reasons.
    fn disabled_saying(
        h: &egui_kittest::Harness<'_>,
        label: &str,
        why: &str,
    ) -> Result<(), String> {
        use egui_kittest::kittest::{NodeT, Queryable};
        let region = h.get_by_label(EXPOSURE);
        let button = region.get_by_role_and_label(egui::Role::Button, label);
        let node = button.accesskit_node();
        match (node.is_disabled(), node.description()) {
            (true, Some(d)) if d == why => Ok(()),
            (off, d) => Err(format!("{label} disabled {off}, described {d:?}")),
        }
    }

    /// The line of Fixed gains of ones, with a pair on screen or not, the
    /// viewer playing or not.
    fn fixed(pair: bool, playing: bool) -> Line {
        Line {
            mode: Mode::Fixed,
            ratio: Some([0.0; 3]),
            stale: false,
            analysing: None,
            matching: false,
            pair,
            playing,
            said: None,
        }
    }

    /// Match now says why it can't be pressed, as its AccessKit
    /// description (M3 plan 13.3): [`PAUSE_TO_MATCH`] while the viewer
    /// plays, [`NEEDS_PAIR`] with no pair on screen. Control: the playing
    /// line's button read as enabled.
    #[test]
    fn match_now_says_why_it_is_disabled() {
        use egui_kittest::Harness;

        let says = |line: Line, why: &str| {
            let mut h = Harness::new_ui(|ui| {
                line_ui(ui, &line, false);
            });
            h.step();
            disabled_saying(&h, MATCH_NOW, why)
        };
        says(fixed(true, true), PAUSE_TO_MATCH).unwrap();
        says(fixed(false, false), NEEDS_PAIR).unwrap();
        let enabled = |line: Line| {
            use egui_kittest::kittest::{NodeT, Queryable};
            let mut h = Harness::new_ui(|ui| {
                line_ui(ui, &line, false);
            });
            h.step();
            let region = h.get_by_label(EXPOSURE);
            let button = region.get_by_role_and_label(egui::Role::Button, MATCH_NOW);
            if button.accesskit_node().is_disabled() {
                Err(format!("{MATCH_NOW} is disabled"))
            } else {
                Ok(())
            }
        };
        enabled(fixed(true, false)).unwrap();
        let why = must_fail(
            "the playing line read as enabled",
            enabled(fixed(true, true)),
        );
        eprintln!("enabled while playing: {why}");
    }

    /// Match now's job, already answered with `log_ratio` (L, lens B's
    /// level over lens A's, by channel), keyed on what `s` stores now.
    fn match_answered(s: &mut AppState, log_ratio: [Option<f64>; 3]) {
        let key = key_of(s, stored(s));
        s.reframe.stitch.exposure.matching = Some(Matching {
            job: Job::done(Ok(log_ratio)),
            key,
            at: Time::ZERO,
        });
    }

    /// Whether the Stitch pane, drawn in `h`, shows a label of `words`.
    fn shown(h: &egui_kittest::Harness<'_, SpherecutApp>, words: &str) -> Result<(), String> {
        use egui_kittest::kittest::{NodeT, Queryable};
        if h.query_by_label(words).is_some() {
            return Ok(());
        }
        let labels: Vec<String> = h
            .query_all_by_role(egui::Role::Label)
            .filter_map(|n| n.accesskit_node().value())
            .collect();
        Err(format!("no label {words:?} among {labels:?}"))
    }

    /// Match now's answer past ln 16 records nothing and the pane shows
    /// validate's words under the Exposure line (the review's E17; D72).
    /// Match now keeps the refusal where the Auto analysis clamps a
    /// track's ratio to ±ln 16 (`gain::LOG_RATIO_MAX`, through
    /// `gain::to_f32`): the split e^(±L/2) of an L past ln 16 is a gain
    /// past validate's 0.25 to 4, and a clamped one would be recorded as a
    /// match it isn't. Stored Fixed gains of ones; the answer L = ln 16 +
    /// 0.01 in red, nothing in green and blue; one pass: no step, the
    /// source as it was, no matched line, and the pane, drawn, shows the
    /// words `Project::apply` gives the same edit, naming
    /// `source.gains.rgb[0][0]` and its bound. Control, must fail: L =
    /// ln 16 − 0.01 in red records nothing, which it records as one
    /// [`MATCH_STEP`].
    #[test]
    fn a_match_past_ln_16_records_nothing_and_shows_validates_words() {
        use egui_kittest::Harness;

        let mut app = camera_app("past", 100);
        let s = &mut app.state;
        let ones = Gains::Fixed { rgb: [[1.0; 3]; 2] };
        store(s, MODE_STEP, None, Some(ones));
        let was = stored(s);
        let before = done(s);
        let past = 16_f64.ln() + 0.01;
        match_answered(s, [Some(past), Some(0.0), Some(0.0)]);
        poll(s);
        nothing_recorded(s, before, &was).unwrap();
        assert_eq!(line(s).said, None, "no matched line");
        let doc = s.reframe.doc.as_ref().unwrap();
        let media = doc.media().unwrap().id;
        let rgb = [
            [(past / 2.0).exp(), 1.0, 1.0],
            [(-past / 2.0).exp(), 1.0, 1.0],
        ];
        let edits = [Edit::SetStitch {
            media,
            tune: None,
            gains: Some(Gains::Fixed { rgb }),
            profile: None,
        }];
        let refused = doc.project.clone().apply(&edits).unwrap_err();
        let words = crate::stitch::drawable(&refused.problem.message);
        assert!(
            words.contains("source.gains.rgb[0][0]") && words.contains("is outside 0.25 to 4"),
            "validate's words: {words}"
        );
        // The rig the pane draws its sections with, of the small synth
        // file's 384-pixel sides.
        let doc = s.reframe.doc.as_mut().unwrap();
        doc.sync_rig(Some([384, 384]), false).unwrap();
        assert!(doc.rig.is_some(), "a rig to draw the pane with");
        let mut h = Harness::builder()
            .with_size(egui::vec2(900.0, 2400.0))
            .build_ui_state(
                |ui, app: &mut SpherecutApp| crate::stitch::stitch_ui(&mut app.state, ui),
                app,
            );
        h.step();
        shown(&h, &words).unwrap();
        eprintln!("past ln 16: {words}");

        let s = &mut h.state_mut().state;
        let inside = 16_f64.ln() - 0.01;
        match_answered(s, [Some(inside), Some(0.0), Some(0.0)]);
        poll(s);
        let why = must_fail("just inside ln 16", nothing_recorded(s, before, &was));
        eprintln!("just inside ln 16: {why}");
        assert_eq!(labels(s).last().map(String::as_str), Some(MATCH_STEP));
    }

    /// Whether egui's own fonts, as a window has them, hold a glyph for
    /// each of `words`' characters in the body's font: those they lack (a
    /// copy of stitch.rs's test helper, as profile.rs holds one).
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

    /// The line's words are drawn with glyphs egui's own fonts have: every
    /// const, the words of each of the analysis's errors, the ratio's
    /// words of a negative, a zero and a positive ratio, the running
    /// rows, and the answered, matched, unmeasured and undone lines.
    /// Control: "Apply ▾" isn't drawable.
    #[test]
    fn the_lines_words_are_drawn_with_egui_s_own_glyphs() {
        use spherecut_core::Time;

        let mut words: Vec<String> = [
            EXPOSURE,
            OFF,
            FIXED,
            AUTO,
            MATCH_NOW,
            ANALYSE,
            EXPOSURE_STEP,
            MATCH_STEP,
            MODE_STEP,
            ANALYSING,
            MATCHING,
            STALE,
            PAUSE_TO_MATCH,
            MATCH_UNMEASURED,
            WAITING,
            CANCEL,
            NEEDS_PAIR,
            STITCH_CHANGED,
        ]
        .map(str::to_owned)
        .to_vec();
        words.extend(
            [
                AnalysisError::Cancelled,
                AnalysisError::Refused("start".into()),
                AnalysisError::Open {
                    lens: 1,
                    why: "no such file".into(),
                },
                AnalysisError::Decode {
                    lens: 0,
                    why: "invalid data".into(),
                },
                AnalysisError::Apart {
                    lens: 1,
                    at: Time::from_secs(2),
                },
                AnalysisError::Unmeasured,
                AnalysisError::Strips("lost".into()),
            ]
            .map(|e| crate::stitch::drawable(&e.to_string())),
        );
        words.extend([-0.2, 0.0, 0.15].map(|l| ratio_words([l, -l, l / 2.0])));
        words.push(running_words(super::Running::Counting {
            done: 12,
            total: 40,
        }));
        words.push(running_words(super::Running::Waiting));
        let mut answer = outcome(Gains::Off {});
        answer.lost = vec![3];
        answer.starts = vec![0, 9];
        let said = analysed_line(&answer);
        words.push(format!("{said} {UNDONE}"));
        words.push(said);
        words.push(matched_line(Time::from_secs(1)));
        words.push(unmeasured_line([Some(0.1), None, None]));
        for w in &words {
            drawable_by_egui(w).unwrap();
        }
        let why = must_fail("a glyph egui lacks", drawable_by_egui("Apply ▾"));
        eprintln!("the control: {why}");
    }
}
