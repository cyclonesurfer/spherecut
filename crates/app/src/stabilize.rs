//! The Stabilize pane and the viewer's stabilisation (M4.9, design 5.1 to
//! 5.3): the open media's `stabilize` block as one undo step a control
//! (the mode, Smoothing, Heading offset, "Lock here", Max correction,
//! Sync), a status line, and the telemetry strip; and [`StabState`], the
//! `Stabilizer` the viewer turns its view by (`ViewParams::turned`, D109),
//! made off the UI thread one job at a time, the last one shown until the
//! next is ready.
//!
//! The viewer and the overview draw a camera's stitched pair turned by
//! `S` at the presented frame's clip time ([`StabState::turn`]), so the
//! draw key changes with `S` and a paused frame doesn't redraw. Picking
//! (the viewer's drag, its keys and targets) stays in the display frame;
//! a pick in the rig's frame goes through `AppState::rig_view`
//! (viewer.rs), the view the picture was drawn by.
//!
//! The pane's held values (Smoothing, Heading offset, Max correction)
//! are checked at each change on a clone of the project through core's
//! [`Gesture`], as the Stitch pane's are: one the clone takes is the
//! doc's `stabilize_preview`, which the job makes a stabiliser of while
//! the control goes on moving; the change is one undo step when its
//! control lets go. Sync is a job of its own that stands aside while the
//! viewer plays, reads its frames through its own decoders
//! (`spherecut_export::visual::visual_pairs`, never the player's), and
//! ends in one edit "Sync" or a notice in its refusal's words.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;

use glam::DQuat;
use spherecut_core::project::{
    Edit, Fingerprint, Gesture, Media, MediaId, MediaVideo, Origin, Project, Range, Source,
    Stabilize, StabilizeMode,
};
use spherecut_core::{Rational, StopSource, StopToken, Time};
use spherecut_export::stabilize::{not_stabilized, outside_why};
use spherecut_media::backend::SeekMode;
use spherecut_media::doctor::Severity;
use spherecut_media::motion::{self, MediaMotion, Stabilizer};
use spherecut_motion::{BiasSource, SyncParams, VisualPair};
use spherecut_render::project::ViewParams;

use crate::app::AppState;
use crate::jobs::{Job, Poll, Threads};
use crate::notices::{Notice, NoticeKind};

/// The pane's region in the accessibility tree, which holds its controls.
pub const PANE: &str = "Stabilize pane";

/// What the pane said until unit 9A filled it; kept for M4.9's docs.
pub const ARRIVES: &str = "Stabilize arrives with M4.9";

/// The pane with no project open.
pub const NO_PROJECT: &str = "Open a camera's file to stabilise it.";

/// The status line while the job reads the clip's motion.
pub const ANALYSING: &str = "Analysing motion…";

/// The mode buttons' words, in the order the pane shows them.
pub const MODES: [(StabilizeMode, &str); 4] = [
    (StabilizeMode::Off, "Off"),
    (StabilizeMode::Lock, "Lock"),
    (StabilizeMode::Follow, "Follow heading"),
    (StabilizeMode::Free, "Free"),
];

/// The Smoothing slider's label and its undo step.
pub const SMOOTHING: &str = "Smoothing (s)";
pub const SMOOTHING_STEP: &str = "Smoothing";
/// The Heading offset's label and its undo step.
pub const HEADING: &str = "Heading offset (°)";
pub const HEADING_STEP: &str = "Heading offset";
/// "Lock here", the button and its undo step.
pub const LOCK_HERE: &str = "Lock here";
/// Max correction: the switch, the number and the undo step.
pub const LIMIT: &str = "Limit correction";
pub const MAX_CORRECTION: &str = "Max correction (°)";
pub const MAX_CORRECTION_STEP: &str = "Max correction";
/// Sync: the button, its Cancel, its Reset and the undo step.
pub const SYNC: &str = "Sync";
pub const CANCEL_SYNC: &str = "Cancel sync";
pub const RESET_SYNC: &str = "Reset sync";
pub const SYNC_STEP: &str = "Sync";
/// Sync's refusal's notice ([`NoticeKind::Sync`]), its words the impact.
pub const SYNC_NOT_DONE: &str = "Sync: not done";
/// The telemetry strip's region.
pub const STRIP: &str = "Telemetry strip";

/// The controls' bounds: core's (`Stabilize::problems`), which the
/// pane's widgets clamp to so that a value set is never refused.
const SMOOTHING_RANGE: (f64, f64) = (0.0, 10.0);
const HEADING_RANGE: (f64, f64) = (-180.0, 180.0);
const CORRECTION_RANGE: (f64, f64) = (0.0, 180.0);

/// The strip's columns, made in the job: the pane draws them across its
/// width, so drawing is O(columns) whatever the clip's length.
pub const STRIP_COLUMNS: usize = 512;

/// Sync's span around the playhead, seconds (design 5.3).
pub const SYNC_AROUND_S: f64 = 10.0;

/// Sync's span a chunk, seconds: it stands aside between chunks while
/// the viewer plays. Each chunk opens its own decoders and seeks from the
/// keyframe before it (`visual_pairs`), so a chunk of about a GOP keeps
/// that cost to a small part of the chunk's own decoding.
pub const SYNC_CHUNK_S: f64 = 1.0;

/// Sync's equirect, as the CLI's Tier 2c rerun renders it.
const SYNC_SIZE: [u32; 2] = [256, 128];

/// The undo step a mode's button makes: "Stabilize: Lock".
pub fn mode_step(mode: StabilizeMode) -> String {
    format!("Stabilize: {}", mode_word(mode))
}

/// A mode's button's words.
pub fn mode_word(mode: StabilizeMode) -> &'static str {
    MODES
        .iter()
        .find(|(m, _)| *m == mode)
        .map_or("Off", |(_, w)| w)
}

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
    /// The job making the next one, at most one at a time, with the block
    /// it makes it for.
    pub making: Option<Making>,
    /// The block the next job is to make, when it changed while one ran:
    /// the media's own, or the pane's preview (`Doc.stabilize_preview`).
    pub wanted: Option<Wanted>,
    /// What [`StabState::shown`], the strip and the status were made for,
    /// or failed for: a job starts only when the wanted block differs.
    pub made_for: Option<Wanted>,
    /// The telemetry strip of the media's motion.
    pub strip: Option<Strip>,
    /// Why the block asks for stabilisation and none is shown: the
    /// `not_stabilized` words, also raised as a notice.
    pub why_not: Option<String>,
    /// What the viewer last drew through `S` ([`StabState::turn`]).
    pub drawn: Option<Drawn>,
    /// Sync's job, while it runs.
    pub sync: Option<Syncing>,
    /// Whether the viewer plays, which Sync stands aside by.
    pub aside: Arc<Aside>,
    /// The pane was drawn since the last pass's `stab_tick`, which
    /// takes it: while the pane is on screen the motion is read for its
    /// status and strip, at Off too. Otherwise it is read only for a mode
    /// other than Off, so a camera's file opened and played at Off with
    /// the pane hidden (closed, or another tab in front) costs nothing.
    pub pane_seen: bool,
    /// The pane's held value being changed, checked on a clone.
    drag: Option<Drag>,
    /// The last value `validate` refused, by its undo step, with the
    /// words.
    pub refusal: Option<(&'static str, String)>,
    /// Jobs given up before they ended, for the join at exit.
    threads: Threads,
    /// The tests' switches.
    #[doc(hidden)]
    pub controls: StabControls,
}

/// The tests' switches: the app never sets them.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct StabControls {
    /// Each job waits on this before it reads anything: the never-blocks
    /// test holds the read while the window goes on.
    pub hold: Option<Hold>,
    /// Sync doesn't stand aside while the viewer plays: the control of
    /// `sync_stands_aside_while_playing_and_ends_in_one_edit`.
    pub sync_never_aside: bool,
}

/// The longest Sync stands aside without a UI pass: a window that stops
/// drawing (minimised, occluded) doesn't keep it waiting. Longer than the
/// export's pace allows (100 ms), since a pass of a busy window on a slow
/// renderer can take longer, and Sync is never in a hurry.
pub const ASIDE_AT_MOST: std::time::Duration = std::time::Duration::from_secs(1);

/// Whether the viewer plays, as the UI says it once a pass, for Sync to
/// stand aside by (design 5.3, as M3.15's analysis stands aside).
#[derive(Debug, Default)]
pub struct Aside {
    /// Playing, and when the UI last said so.
    state: Mutex<(bool, Option<std::time::Instant>)>,
    moved: Condvar,
}

impl Aside {
    /// The UI, once a pass. Never waits: a pass that finds Sync holding
    /// the state changes nothing.
    pub fn pass(&self, playing: bool) {
        let mut st = match self.state.try_lock() {
            Ok(st) => st,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        *st = (playing, Some(std::time::Instant::now()));
        drop(st);
        self.moved.notify_all();
    }

    /// Sync, before each chunk: while the viewer plays, until it stops,
    /// `stopped` says so, or the UI hasn't passed for [`ASIDE_AT_MOST`].
    /// Never on the UI thread.
    #[expect(
        clippy::disallowed_methods,
        reason = "Sync's own thread waits while the viewer plays"
    )]
    pub fn stand_aside(&self, stopped: impl Fn() -> bool) {
        spherecut_core::may_block("Sync standing aside while the viewer plays");
        let mut st = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let (playing, Some(last)) = *st else {
                return;
            };
            let until = last + ASIDE_AT_MOST;
            let now = std::time::Instant::now();
            if !playing || now >= until || stopped() {
                return;
            }
            st = self
                .moved
                .wait_timeout(st, until - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// A gate a job waits at until it is released (tests only).
#[doc(hidden)]
#[derive(Debug, Clone, Default)]
pub struct Hold(Arc<(Mutex<bool>, Condvar)>);

impl Hold {
    /// A hold, closed.
    pub fn closed() -> Hold {
        Hold(Arc::new((Mutex::new(true), Condvar::new())))
    }

    /// Let every waiting job go, and every later one through. The lock
    /// is held by a waiter only between its checks, never across a wait.
    #[expect(
        clippy::disallowed_methods,
        reason = "a test's gate, held for no longer than a flag's write"
    )]
    pub fn release(&self) {
        let (m, c) = &*self.0;
        *m.lock().unwrap_or_else(PoisonError::into_inner) = false;
        c.notify_all();
    }

    /// Wait until released. Never on the UI thread.
    #[expect(
        clippy::disallowed_methods,
        reason = "a job's thread waits at a test's gate"
    )]
    fn wait(&self) {
        spherecut_core::may_block("a test's hold on the motion job");
        let (m, c) = &*self.0;
        let mut held = m.lock().unwrap_or_else(PoisonError::into_inner);
        while *held {
            held = c.wait(held).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// What the viewer last drew through a stabiliser: the presented frame's
/// time, the view before `S` and after.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub time: Time,
    pub base: ViewParams,
    pub turned: ViewParams,
}

/// What a [`StabState`] job is asked to make: one media's file and one
/// block.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub media: MediaId,
    pub path: PathBuf,
    pub fingerprint: Fingerprint,
    pub video: MediaVideo,
    pub stabilize: Stabilize,
}

/// A [`StabState`] job under way, and the block it is making the
/// stabiliser for: its end, a failure too, is that block's.
#[derive(Debug)]
pub struct Making {
    pub wanted: Wanted,
    pub job: Job<Result<Made, String>>,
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
    /// The clip's length the columns span, seconds.
    pub duration_s: f64,
}

/// Sync's job (design 5.3).
#[derive(Debug)]
pub struct Syncing {
    /// The media it syncs, and its file: an end for a media that is no
    /// longer the open doc's (another opened whose media has the same id)
    /// is dropped.
    pub media: MediaId,
    pub path: PathBuf,
    /// Its end: the offset found, in ms, or why not.
    pub job: Job<SyncEnd>,
    /// Stops it (Cancel).
    stop: StopSource,
    /// Frames it has decoded and measured so far.
    pub progress: Arc<AtomicUsize>,
}

impl Syncing {
    /// A Sync of `media` (its file at `path`) whose end comes from `job`:
    /// for a test that hands the pane an end without decoding anything.
    pub fn of(media: MediaId, path: PathBuf, job: Job<SyncEnd>) -> Syncing {
        Syncing {
            media,
            path,
            job,
            stop: StopSource::new(),
            progress: Arc::default(),
        }
    }
}

/// How Sync ended.
#[derive(Debug, Clone, PartialEq)]
pub enum SyncEnd {
    /// The offset to set, ms.
    Offset(f64),
    /// Sync's refusal, or why it couldn't run, in its words.
    Refused(String),
    /// Cancelled.
    Cancelled,
}

/// A held value's change under way, checked at each change on a clone
/// of the project (as the Stitch pane's drags are).
#[derive(Debug)]
struct Drag {
    gesture: Gesture,
    shown: Project,
    revision: u64,
    step: &'static str,
}

impl StabState {
    /// `view` turned by the shown stabiliser at the presented frame's
    /// time `t`, recorded as what the viewer drew: the viewer's own draw.
    pub fn turn(&mut self, view: ViewParams, t: Time) -> ViewParams {
        let turned = self.turned_at(view, t);
        self.drawn = self.shown.as_ref().map(|_| Drawn {
            time: t,
            base: view,
            turned,
        });
        turned
    }

    /// `view` turned by the shown stabiliser at the frame time `t`, or as
    /// it is with none.
    pub fn turned_at(&self, view: ViewParams, t: Time) -> ViewParams {
        turned(view, self.shown.as_deref(), t.to_secs_f64())
    }

    /// The threads of jobs still running, given up, for the join at
    /// exit.
    pub fn take_threads(&mut self) -> Vec<JoinHandle<()>> {
        if let Some(m) = self.making.take() {
            self.threads.keep(m.job);
        }
        if let Some(sy) = self.sync.take() {
            sy.stop.shutdown();
            self.threads.keep(sy.job);
        }
        self.threads.take()
    }

    /// Whether Sync runs.
    pub fn syncing(&self) -> bool {
        self.sync.is_some()
    }

    /// Stop Sync at once: its job is given up, its thread kept for the
    /// join, and nothing it found is applied.
    pub fn cancel_sync(&mut self) {
        if let Some(sy) = self.sync.take() {
            sy.stop.shutdown();
            self.threads.keep(sy.job);
        }
    }

    /// Everything of a media let go of: another opened, or none. Its
    /// Motion notice goes with it ([`let_go`]).
    fn forget(&mut self) {
        if let Some(m) = self.making.take() {
            self.threads.keep(m.job);
        }
        self.cancel_sync();
        self.motion = None;
        self.shown = None;
        self.wanted = None;
        self.made_for = None;
        self.strip = None;
        self.why_not = None;
        self.drawn = None;
        self.drag = None;
        self.refusal = None;
    }
}

/// The open project's media and the block the viewer is to show: the
/// pane's preview while there is one, else the media's own. `None`
/// without a project, or for a media that isn't a camera's pair.
fn wanted_now(s: &AppState) -> Option<Wanted> {
    let doc = s.reframe.doc.as_ref()?;
    let media = doc.media()?;
    if !matches!(media.source, Source::DualFisheye(_)) {
        return None;
    }
    Some(Wanted {
        media: media.id,
        path: media.path.clone(),
        fingerprint: media.fingerprint.clone(),
        video: media.video,
        stabilize: doc
            .stabilize_preview
            .clone()
            .unwrap_or_else(|| media.stabilize.clone()),
    })
}

/// Once a pass, from `logic`: start the job for the open media's block
/// (or the pane's preview) when it changed, one at a time, and take its
/// result; a failure raises `NoticeKind::Motion` in `not_stabilized`'s
/// words. Sync's pace hears whether the viewer plays, and its end is
/// applied. Never waits.
pub(crate) fn stab_tick(s: &mut AppState) {
    s.stab.aside.pass(s.snapshot.want_play);
    sync_tick(s);
    // Whether the pane was drawn since the last pass: taken, so that a
    // pane closed or behind another tab stops asking.
    let seen = std::mem::take(&mut s.stab.pane_seen);
    let want = wanted_now(s);
    let Some(want) = want else {
        if s.stab.made_for.is_some() || s.stab.making.is_some() || s.stab.motion.is_some() {
            let_go(s);
        }
        return;
    };
    // Another media: its stabiliser isn't this one's.
    if s.stab
        .made_for
        .as_ref()
        .or(s.stab.making.as_ref().map(|m| &m.wanted))
        .is_some_and(|m| m.media != want.media || m.path != want.path)
    {
        let_go(s);
    }
    // The job's end, for the block it was made for.
    if let Some(m) = &s.stab.making {
        let end = match m.job.poll() {
            Poll::Pending => None,
            Poll::Done(r) => Some(r),
            Poll::Lost => Some(Err(not_stabilized(
                m.wanted.media,
                "the motion's job ended without a result",
            ))),
        };
        if let Some(r) = end
            && let Some(m) = s.stab.making.take()
        {
            took(s, m.wanted, r);
        }
    }
    let asked = want.stabilize.mode != StabilizeMode::Off || seen;
    if !asked {
        // Off, the pane unseen: nothing to read, nothing to turn by, and
        // nothing made for any block, so that a later block (the same
        // one again, after an undo) is made afresh.
        s.stab.shown = None;
        s.stab.made_for = None;
        s.stab.wanted = None;
        s.stab.why_not = None;
        clear_motion(s);
        return;
    }
    if s.stab.made_for.as_ref() == Some(&want) {
        s.stab.wanted = None;
        return;
    }
    if s.stab.making.is_some() {
        s.stab.wanted = Some(want);
        return;
    }
    let hold = s.stab.controls.hold.clone();
    let job_want = want.clone();
    s.stab.wanted = None;
    s.stab.making = Some(Making {
        wanted: want,
        job: Job::spawn("stabilize", move || {
            if let Some(h) = hold {
                h.wait();
            }
            make(job_want, STRIP_COLUMNS)
        }),
    });
}

/// Everything of the open media let go of ([`StabState::forget`]), and
/// its Motion notice.
fn let_go(s: &mut AppState) {
    s.stab.forget();
    clear_motion(s);
}

/// The stabiliser's Motion notice taken down: its block is at Off, or
/// stabilised, or its media is gone. Sync's refusal is a notice of its
/// own kind ([`NoticeKind::Sync`]) and stays.
fn clear_motion(s: &mut AppState) {
    s.notices.retain(|k| *k != NoticeKind::Motion);
}

/// A job's end taken, for `made_for`, the block it was made for: the
/// shown stabiliser, the motion, the strip, and a notice for a block that
/// asks for stabilisation it can't have, or none (Off, or stabilised).
fn took(s: &mut AppState, made_for: Wanted, r: Result<Made, String>) {
    match r {
        Ok(made) => {
            let id = made.wanted.media;
            let why = made
                .stabilizer
                .as_deref()
                .and_then(outside_why)
                .map(|why| not_stabilized(id, why));
            s.stab.motion = Some(Ok(made.motion));
            s.stab.strip = Some(made.strip);
            s.stab.shown = if why.is_some() { None } else { made.stabilizer };
            match &why {
                Some(w) => s.notices.push(motion_notice(w)),
                None => clear_motion(s),
            }
            s.stab.why_not = why;
            s.stab.made_for = Some(made.wanted);
        }
        Err(words) => {
            s.stab.shown = None;
            s.stab.strip = None;
            let on = made_for.stabilize.mode != StabilizeMode::Off;
            if on {
                s.notices.push(motion_notice(&words));
            } else {
                clear_motion(s);
            }
            s.stab.why_not = on.then(|| words.clone());
            s.stab.motion = Some(Err(words));
            s.stab.made_for = Some(made_for);
        }
    }
}

/// The Motion notice, in `words`.
fn motion_notice(words: &str) -> Notice {
    Notice::new(NoticeKind::Motion, Severity::Warning, words)
}

/// A job's work, on its own thread: the file's motion (`motion::cached`),
/// then `Stabilizer::new` for the block and the strip at `columns`.
fn make(wanted: Wanted, columns: usize) -> Result<Made, String> {
    let id = wanted.media;
    let motion = motion::cached(&wanted.path, &wanted.fingerprint, &wanted.video)
        .map_err(|e| not_stabilized(id, e))?;
    let stabilizer = motion::stabilizer_for(
        &wanted.path,
        &wanted.fingerprint,
        &wanted.video,
        &wanted.stabilize,
    )
    .map_err(|e| not_stabilized(id, e))?;
    let strip = strip(
        &motion,
        columns,
        wanted.video.duration.to_secs_f64(),
        wanted.stabilize.sync_offset_ms / 1000.0,
    );
    Ok(Made {
        wanted,
        motion,
        stabilizer,
        strip,
    })
}

/// `view` turned by `stab` at the presented frame's clip time `clip_s`
/// (`ViewParams::turned`), or as it is with none.
pub(crate) fn turned(view: ViewParams, stab: Option<&Stabilizer>, clip_s: f64) -> ViewParams {
    match stab {
        Some(s) => view.turned(s.at_clip(clip_s)),
        None => view,
    }
}

/// The strip's columns for `motion` across `columns` points over the
/// clip's `duration_s`, the samples placed in clip time at the block's
/// sync offset `offset_s`.
fn strip(motion: &MediaMotion, columns: usize, duration_s: f64, offset_s: f64) -> Strip {
    let columns = columns.max(1);
    let mut rate = vec![(f32::INFINITY, f32::NEG_INFINITY); columns];
    let mut accel = vec![(f32::INFINITY, f32::NEG_INFINITY); columns];
    let mut trust = vec![(0.0f64, 0usize); columns];
    let clip = &motion.clip;
    let bias = clip.bias.bias;
    let clock = &motion.clock;
    let span = duration_s.max(1e-9);
    let column = |t_imu: f64| {
        let t = clock.clip_time(t_imu, offset_s);
        let c = (t / span * columns as f64).floor();
        (c >= 0.0 && c < columns as f64).then_some(c as usize)
    };
    let weights = &clip.fused.trust;
    for (i, sample) in clip.series.samples().iter().enumerate() {
        let Some(c) = column(sample.t) else {
            continue;
        };
        let r = ((sample.gyro - bias).length().to_degrees()) as f32;
        let a = sample.accel.length() as f32;
        rate[c] = (rate[c].0.min(r), rate[c].1.max(r));
        accel[c] = (accel[c].0.min(a), accel[c].1.max(a));
        if let Some(w) = weights.get(i) {
            trust[c] = (trust[c].0 + w, trust[c].1 + 1);
        }
    }
    let empty = |v: (f32, f32)| if v.0 > v.1 { (0.0, 0.0) } else { v };
    let times = &clip.fused.times;
    let spans = |ranges: &[std::ops::Range<usize>]| -> Vec<(f64, f64)> {
        ranges
            .iter()
            .filter_map(|r| {
                let a = *times.get(r.start)?;
                let b = *times.get(r.end.saturating_sub(1).max(r.start))?;
                Some((clock.clip_time(a, offset_s), clock.clip_time(b, offset_s)))
            })
            .collect()
    };
    let report = &clip.fused.report;
    Strip {
        rate_dps: rate.into_iter().map(empty).collect(),
        accel_g: accel.into_iter().map(empty).collect(),
        trust: trust
            .into_iter()
            .map(|(sum, n)| if n == 0 { 0.0 } else { (sum / n as f64) as f32 })
            .collect(),
        freefall: spans(&report.freefall_spans),
        high_g: spans(&report.high_g_spans),
        duration_s,
    }
}

/// The status line: what the job is doing, what was read, or why the
/// clip isn't stabilised.
pub fn status(st: &StabState) -> String {
    if let Some(why) = &st.why_not {
        return why.clone();
    }
    match &st.motion {
        None if st.making.is_some() => ANALYSING.to_owned(),
        None => String::new(),
        Some(Err(why)) => why.clone(),
        Some(Ok(m)) => {
            let bias = match m.report.bias {
                BiasSource::StillSpans { .. } => "bias from a still span",
                BiasSource::NoStillSpan => "bias unmeasured (no still span)",
            };
            let clock = if m.clock.from_pts() {
                ", frames placed by their pts: Sync it"
            } else {
                ""
            };
            let busy = if st.making.is_some() {
                " (updating…)"
            } else {
                ""
            };
            format!(
                "{}, {:.0} Hz, {bias}{clock}{busy}",
                m.model.model, m.report.rate_hz
            )
        }
    }
}

/// The Stabilize pane (design 5.2).
pub fn stabilize_ui(s: &mut AppState, ui: &mut egui::Ui) {
    s.stab.pane_seen = true;
    ui.scope_builder(egui::UiBuilder::new().accessibility_label(PANE), |ui| {
        egui::ScrollArea::vertical()
            .id_salt("stabilize scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| pane_ui(s, ui));
    });
}

fn pane_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let Some(doc) = s.reframe.doc.as_ref() else {
        ui.label(NO_PROJECT);
        return;
    };
    let Some(media) = doc.media().cloned() else {
        ui.label(NO_PROJECT);
        return;
    };
    let stored = media.stabilize.clone();
    let shown_block = doc
        .stabilize_preview
        .clone()
        .unwrap_or_else(|| stored.clone());
    let camera = matches!(media.source, Source::DualFisheye(_));
    // A picture that isn't a camera's pair: validate's words for a mode
    // other than Off, every control off. A camera's whose motion can't be
    // read: its words, every control off but Off itself while the block
    // asks for more, so that it can always be set back.
    let off_words = if camera {
        match &s.stab.motion {
            Some(Err(why)) => Some(why.clone()),
            _ => None,
        }
    } else {
        Stabilize {
            mode: StabilizeMode::Lock,
            ..Stabilize::default()
        }
        .problems(media.id, false, media.video.duration)
        .map(|p| p.message)
    };
    let enabled = off_words.is_none();
    if let Some(w) = &off_words {
        ui.label(egui::RichText::new(w).weak());
    } else {
        ui.label(status(&s.stab));
    }
    let mut asked: Option<(String, Stabilize)> = None;
    ui.horizontal_wrapped(|ui| {
        for (mode, word) in MODES {
            let back_to_off = mode == StabilizeMode::Off && stored.mode != StabilizeMode::Off;
            if ui
                .add_enabled(
                    enabled || back_to_off,
                    egui::Button::selectable(shown_block.mode == mode, word),
                )
                .clicked()
                && stored.mode != mode
            {
                asked = Some((
                    mode_step(mode),
                    Stabilize {
                        mode,
                        ..stored.clone()
                    },
                ));
            }
        }
    });
    let on = enabled && shown_block.mode != StabilizeMode::Off;
    let smoothing_on = on
        && matches!(
            shown_block.mode,
            StabilizeMode::Follow | StabilizeMode::Free
        );
    // Smoothing: one gesture, previewed while held.
    let mut v = shown_block.smoothing_s;
    let r = ui.add_enabled(
        smoothing_on,
        egui::Slider::new(&mut v, SMOOTHING_RANGE.0..=SMOOTHING_RANGE.1).text(SMOOTHING),
    );
    held(
        s,
        &r,
        SMOOTHING_STEP,
        Stabilize {
            smoothing_s: v,
            ..shown_block.clone()
        },
        &stored,
    );
    // Heading offset.
    let mut v = shown_block.heading_offset_deg;
    let r = ui
        .horizontal(|ui| {
            let l = ui.label(HEADING);
            ui.add_enabled(
                on,
                egui::DragValue::new(&mut v)
                    .range(HEADING_RANGE.0..=HEADING_RANGE.1)
                    .speed(0.5)
                    .suffix("°"),
            )
            .labelled_by(l.id)
        })
        .inner;
    held(
        s,
        &r,
        HEADING_STEP,
        Stabilize {
            heading_offset_deg: v,
            ..shown_block.clone()
        },
        &stored,
    );
    // Lock here: Lock's reference at the frame on screen.
    let lock = enabled && shown_block.mode == StabilizeMode::Lock;
    if ui.add_enabled(lock, egui::Button::new(LOCK_HERE)).clicked() {
        let t = s.frame_time().to_secs_f64();
        let t = t.clamp(0.0, media.video.duration.to_secs_f64());
        asked = Some((
            LOCK_HERE.to_owned(),
            Stabilize {
                reference_s: t,
                ..stored.clone()
            },
        ));
    }
    // Max correction: none, or 0 to 180°.
    let mut limited = shown_block.max_correction_deg.is_some();
    let corr_on = on && shown_block.mode != StabilizeMode::Lock;
    if ui
        .add_enabled(corr_on, egui::Checkbox::new(&mut limited, LIMIT))
        .changed()
    {
        asked = Some((
            MAX_CORRECTION_STEP.to_owned(),
            Stabilize {
                max_correction_deg: limited.then_some(30.0),
                ..stored.clone()
            },
        ));
    }
    let mut v = shown_block.max_correction_deg.unwrap_or(30.0);
    let r = ui
        .horizontal(|ui| {
            let l = ui.label(MAX_CORRECTION);
            ui.add_enabled(
                corr_on && limited,
                egui::DragValue::new(&mut v)
                    .range(CORRECTION_RANGE.0..=CORRECTION_RANGE.1)
                    .speed(0.5)
                    .suffix("°"),
            )
            .labelled_by(l.id)
        })
        .inner;
    if shown_block.max_correction_deg.is_some() {
        held(
            s,
            &r,
            MAX_CORRECTION_STEP,
            Stabilize {
                max_correction_deg: Some(v),
                ..shown_block.clone()
            },
            &stored,
        );
    }
    if let Some((at, words)) = &s.stab.refusal {
        ui.label(egui::RichText::new(format!("{at}: {words}")).weak());
    }
    // Sync.
    ui.horizontal_wrapped(|ui| {
        if s.stab.syncing() {
            if ui.button(CANCEL_SYNC).clicked() {
                s.stab.cancel_sync();
            }
            let n = s
                .stab
                .sync
                .as_ref()
                .map_or(0, |sy| sy.progress.load(Ordering::Relaxed));
            ui.label(format!("Syncing… {n} frames"));
        } else if ui
            .add_enabled(enabled && camera, egui::Button::new(SYNC))
            .clicked()
        {
            start_sync(s, &media);
        }
        ui.label(format!("offset {:.1} ms", stored.sync_offset_ms));
        if ui
            .add_enabled(
                enabled && stored.sync_offset_ms != 0.0,
                egui::Button::new(RESET_SYNC),
            )
            .clicked()
        {
            asked = Some((
                SYNC_STEP.to_owned(),
                Stabilize {
                    sync_offset_ms: 0.0,
                    ..stored.clone()
                },
            ));
        }
    });
    strip_ui(s, ui);
    if let Some((label, block)) = asked {
        record(s, &label, media.id, block);
    }
}

/// A held control's response: while it is dragged or holds the focus,
/// `block` checked on the change's clone and, taken, previewed; when it
/// lets go, or a value comes in one go (AccessKit), one undo step
/// `step` of the block, if it differs from the `stored` one.
fn held(
    s: &mut AppState,
    r: &egui::Response,
    step: &'static str,
    block: Stabilize,
    stored: &Stabilize,
) {
    let holding = r.dragged() || r.has_focus();
    if holding && r.changed() {
        preview(s, step, block);
        return;
    }
    let ending = r.drag_stopped() || r.lost_focus();
    let at_once = r.changed() && !holding;
    let ours = s.stab.drag.as_ref().is_some_and(|d| d.step == step);
    if (ending && ours) || at_once {
        s.stab.drag = None;
        let media = s.reframe.doc.as_ref().and_then(|d| d.media()).map(|m| m.id);
        if let Some(media) = media {
            if block != *stored {
                record(s, step, media, block);
            } else if let Some(doc) = &mut s.reframe.doc {
                doc.stabilize_preview = None;
            }
        }
    }
}

/// `block` checked by its `set_stabilize` on the change's clone of the
/// project: taken, it is the doc's preview; refused, the last preview
/// stays and the words are kept under `step`.
fn preview(s: &mut AppState, step: &'static str, block: Stabilize) {
    let Some(doc) = s.reframe.doc.as_mut() else {
        return;
    };
    let Some(media) = doc.media().map(|m| m.id) else {
        return;
    };
    let revision = doc.project.revision();
    let drag = match &mut s.stab.drag {
        Some(d) if d.revision == revision && d.step == step => d,
        slot => slot.insert(Drag {
            gesture: Gesture::start(&doc.project, step, Origin::User),
            shown: doc.project.clone(),
            revision,
            step,
        }),
    };
    let edits = [Edit::SetStabilize {
        media,
        stabilize: block.clone(),
    }];
    match drag.gesture.update(&mut drag.shown, &edits) {
        Ok(()) => {
            doc.stabilize_preview = Some(block);
            s.stab.refusal = None;
        }
        Err(e) => s.stab.refusal = Some((step, e.problem.message)),
    }
}

/// `block` as one undo step `label` (`AppState::edit`, which raises its
/// notice for a refusal); the preview and the change's clone dropped.
fn record(s: &mut AppState, label: &str, media: MediaId, block: Stabilize) {
    s.stab.drag = None;
    let taken = s.edit(
        label,
        &[Edit::SetStabilize {
            media,
            stabilize: block,
        }],
    );
    if taken {
        s.stab.refusal = None;
    }
    if let Some(doc) = &mut s.reframe.doc {
        doc.stabilize_preview = None;
    }
}

/// The telemetry strip: rotation rate (log scale), |a| with fusion's
/// hold-off lines at 0.5 g and 1.5 g, and trust shaded; freefall and
/// high-g spans marked; the playhead; a click seeks.
fn strip_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let Some(strip) = &s.stab.strip else {
        return;
    };
    let width = ui.available_width().max(64.0);
    let row = 22.0;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, row * 3.0), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, STRIP));
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 2.0, visuals.extreme_bg_color);
    let n = strip.rate_dps.len().max(1);
    let x = |c: usize| rect.left() + rect.width() * c as f32 / n as f32;
    let dur = strip.duration_s.max(1e-9) as f32;
    let tx = |t: f64| rect.left() + rect.width() * (t as f32 / dur).clamp(0.0, 1.0);
    let rows = [0.0, row, 2.0 * row].map(|y| {
        egui::Rect::from_min_size(rect.min + egui::vec2(0.0, y), egui::vec2(rect.width(), row))
    });
    let y_in = |r: egui::Rect, v: f32| r.bottom() - r.height() * v.clamp(0.0, 1.0);
    let ink = visuals.text_color();
    let log = |dps: f32| (1.0 + dps.max(0.0)).log10() / 2000f32.log10();
    for (c, &(lo, hi)) in strip.rate_dps.iter().enumerate() {
        painter.line_segment(
            [
                egui::pos2(x(c), y_in(rows[0], log(lo))),
                egui::pos2(x(c), y_in(rows[0], log(hi))),
            ],
            egui::Stroke::new(1.0, ink),
        );
    }
    for (c, &(lo, hi)) in strip.accel_g.iter().enumerate() {
        painter.line_segment(
            [
                egui::pos2(x(c), y_in(rows[1], lo / 3.0)),
                egui::pos2(x(c), y_in(rows[1], hi / 3.0)),
            ],
            egui::Stroke::new(1.0, ink),
        );
    }
    for g in [0.5f32, 1.5] {
        let y = y_in(rows[1], g / 3.0);
        painter.line_segment(
            [
                egui::pos2(rows[1].left(), y),
                egui::pos2(rows[1].right(), y),
            ],
            egui::Stroke::new(0.5, visuals.weak_text_color()),
        );
    }
    let accent = visuals.selection.bg_fill;
    for (c, &w) in strip.trust.iter().enumerate() {
        let r = egui::Rect::from_min_max(
            egui::pos2(x(c), rows[2].top()),
            egui::pos2(x(c + 1), rows[2].bottom()),
        );
        painter.rect_filled(r, 0.0, accent.gamma_multiply(w.clamp(0.0, 1.0)));
    }
    let mark = |spans: &[(f64, f64)], color: egui::Color32| {
        for &(a, b) in spans {
            let r = egui::Rect::from_min_max(
                egui::pos2(tx(a), rect.top()),
                egui::pos2(tx(b).max(tx(a) + 1.0), rect.bottom()),
            );
            painter.rect_filled(r, 0.0, color.gamma_multiply(0.35));
        }
    };
    mark(&strip.freefall, egui::Color32::from_rgb(80, 160, 255));
    mark(&strip.high_g, egui::Color32::from_rgb(255, 120, 60));
    let at = tx(s.frame_time().to_secs_f64());
    painter.line_segment(
        [egui::pos2(at, rect.top()), egui::pos2(at, rect.bottom())],
        egui::Stroke::new(1.5, visuals.warn_fg_color),
    );
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        let t = f64::from((p.x - rect.left()) / rect.width()) * strip.duration_s;
        s.seek(secs(t.max(0.0)), SeekMode::Exact);
    }
}

/// `s` seconds as a time, to the microsecond.
fn secs(s: f64) -> Time {
    Rational::new((s * 1e6).round() as i64, 1_000_000).map_or(Time::ZERO, Time::seconds)
}

/// Sync started for `media` at the frame on screen.
fn start_sync(s: &mut AppState, media: &Media) {
    s.stab.cancel_sync();
    let stop = StopSource::new();
    let token = stop.next();
    let progress = Arc::new(AtomicUsize::new(0));
    let pace = Arc::clone(&s.stab.aside);
    let aside = !s.stab.controls.sync_never_aside;
    let around = s.frame_time().to_secs_f64();
    let hold = s.stab.controls.hold.clone();
    let (m, n) = (media.clone(), Arc::clone(&progress));
    let job = Job::spawn("stabilize-sync", move || {
        if let Some(h) = hold {
            h.wait();
        }
        sync_job(&m, around, &pace, aside, &token, &n)
    });
    s.stab.sync = Some(Syncing {
        media: media.id,
        path: media.path.clone(),
        job,
        stop,
        progress,
    });
}

/// Sync's end, once there is one: one edit "Sync" of the offset found,
/// or a notice in the refusal's words. Never waits.
fn sync_tick(s: &mut AppState) {
    let Some(sy) = &s.stab.sync else {
        return;
    };
    let end = match sy.job.poll() {
        Poll::Pending => return,
        Poll::Done(e) => e,
        Poll::Lost => SyncEnd::Refused("Sync ended without a result".into()),
    };
    let (media, path) = (sy.media, sy.path.clone());
    s.stab.sync = None;
    match end {
        SyncEnd::Offset(ms) => {
            // The media Sync was started on, in the doc still open.
            let block = s
                .reframe
                .doc
                .as_ref()
                .and_then(|d| d.project.media_by_id(media))
                .filter(|m| m.path == path)
                .map(|m| m.stabilize.clone());
            if let Some(block) = block {
                record(
                    s,
                    SYNC_STEP,
                    media,
                    Stabilize {
                        sync_offset_ms: ms,
                        ..block
                    },
                );
            }
        }
        SyncEnd::Refused(words) => {
            s.notices.push(
                Notice::new(NoticeKind::Sync, Severity::Warning, SYNC_NOT_DONE).impact(words),
            );
        }
        SyncEnd::Cancelled => {}
    }
}

/// Sync's work (design 5.3), on its own thread: [`sync_measure`] in
/// chunks of [`SYNC_CHUNK_S`], standing aside before each while the
/// viewer plays.
fn sync_job(
    media: &Media,
    around_s: f64,
    pace: &Aside,
    aside: bool,
    stop: &StopToken,
    progress: &AtomicUsize,
) -> SyncEnd {
    let pace = aside.then_some(pace);
    sync_measure(media, around_s, None, pace, stop, progress).1
}

/// Sync's work: the file's motion, the span (10 s around `around_s`, the
/// clip when the motion there is too small), its frames' visual
/// rotations through Sync's own decoders `chunk` frames at a time (a
/// second's by default), standing aside before each while `pace` says
/// the viewer plays, then `motion::sync` with the file's mount. Pairs
/// are on the file's clock (`visual_pairs`), so the offset found is
/// `sync_offset_ms`. The pairs measured are given beside the end, for a
/// test.
#[doc(hidden)]
pub fn sync_measure(
    media: &Media,
    around_s: f64,
    chunk: Option<i64>,
    pace: Option<&Aside>,
    stop: &StopToken,
    progress: &AtomicUsize,
) -> (Vec<VisualPair>, SyncEnd) {
    let m = match motion::cached(&media.path, &media.fingerprint, &media.video) {
        Ok(m) => m,
        Err(e) => return (Vec::new(), SyncEnd::Refused(e.to_string())),
    };
    let params = sync_params(&m);
    let rate = media.video.rate.as_rational();
    let (num, den) = (rate.num(), rate.den());
    let fps = num as f64 / den as f64;
    let chunk = chunk.unwrap_or((fps * SYNC_CHUNK_S).ceil() as i64).max(1);
    let duration = media.video.duration.to_secs_f64();
    let (a, b) = sync_span(&m, fps, duration, around_s, &params);
    let first = (a * fps).floor() as i64;
    let last = ((b * fps).ceil() as i64).max(first + 1);
    let at = |n: i64| Rational::new(n * den, num).map_or(Time::ZERO, Time::seconds);
    let mut pairs: Vec<VisualPair> = Vec::new();
    let mut n = first;
    while n < last {
        if let Some(pace) = pace {
            pace.stand_aside(|| stop.is_stopped());
        }
        if stop.is_stopped() {
            return (pairs, SyncEnd::Cancelled);
        }
        let to = (n + chunk).min(last);
        // Frames n to `to` inclusive: the pair across chunks is measured
        // once.
        let span = Range {
            start: at(n),
            end: Rational::new(2 * to * den + den, 2 * num).map_or(at(to), Time::seconds),
        };
        match spherecut_export::visual::visual_pairs(media, span, SYNC_SIZE, stop) {
            Ok(p) => pairs.extend(p),
            Err(spherecut_export::visual::VisualPairsError::Cancelled) => {
                return (pairs, SyncEnd::Cancelled);
            }
            Err(e) => return (pairs, SyncEnd::Refused(e.to_string())),
        }
        progress.fetch_add((to - n) as usize, Ordering::Relaxed);
        n = to;
    }
    let end =
        match spherecut_motion::sync(&pairs, &m.clip.series, Some(&m.clip.fused.mount), &params) {
            Ok(est) => SyncEnd::Offset(est.delta_s * 1000.0),
            Err(e) => SyncEnd::Refused(e.to_string()),
        };
    (pairs, end)
}

/// Sync's settings for `m`: the bias measured, and the search centred
/// where the offset is to be found. On an exposure clock the pairs are
/// already on the IMU's clock but for the offset, so around 0; on a pts
/// clock (`ClipClock::from_pts`, a file with no usable record 4) the
/// offset is the whole gap from the frames' pts to the IMU's clock (tens
/// of seconds on the X5, `spherecut_motion::sync`'s "The clocks"), so
/// around the IMU's first sample less the first frame's time.
#[doc(hidden)]
pub fn sync_params(m: &MediaMotion) -> SyncParams {
    let centre_s = match m.clip.series.samples().first() {
        Some(first) if m.clock.from_pts() => first.t - m.clock.imu_time(0.0, 0.0),
        _ => 0.0,
    };
    SyncParams {
        bias: m.clip.bias.bias,
        centre_s,
        ..SyncParams::default()
    }
}

/// Sync's span, clip seconds: [`SYNC_AROUND_S`] around `around_s` within
/// the clip, or the whole clip when fewer frames there turn between
/// Sync's limits by the gyro than it needs. The gyro is read at the
/// search's centre: the frames' place on the IMU's clock before Sync.
fn sync_span(
    m: &MediaMotion,
    fps: f64,
    duration: f64,
    around_s: f64,
    params: &SyncParams,
) -> (f64, f64) {
    let half = SYNC_AROUND_S / 2.0;
    let mut a = (around_s - half).max(0.0);
    let b = (a + SYNC_AROUND_S).min(duration);
    a = (b - SYNC_AROUND_S).max(0.0);
    let samples = m.clip.series.samples();
    let bias = m.clip.bias.bias;
    let turn = |t0: f64, t1: f64| {
        let i = samples.partition_point(|s| s.t < t0);
        let j = samples.partition_point(|s| s.t < t1);
        let k = samples.get(i..j).unwrap_or_default();
        k.windows(2)
            .map(|w| (w[0].gyro - bias).length() * (w[1].t - w[0].t))
            .sum::<f64>()
    };
    let frame = 1.0 / fps;
    let mut usable = 0;
    let mut t = a;
    while t + frame <= b {
        let (t0, t1) = (
            m.clock.imu_time(t, params.centre_s),
            m.clock.imu_time(t + frame, params.centre_s),
        );
        let r = turn(t0, t1);
        if r > params.min_turn && r < params.max_turn {
            usable += 1;
        }
        t += frame;
    }
    if usable < params.min_pairs {
        (0.0, duration)
    } else {
        (a, b)
    }
}

/// `S` at clip time `clip_s` of the shown stabiliser, the identity with
/// none: what a check of the viewer's draw compares with.
pub fn s_at(st: &StabState, clip_s: f64) -> DQuat {
    st.shown
        .as_deref()
        .map_or(DQuat::IDENTITY, |s| s.at_clip(clip_s))
}
