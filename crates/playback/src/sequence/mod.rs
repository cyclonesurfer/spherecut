//! Playback of a sequence (m5-plan 5.1 to 5.3, D123): the
//! [`SequencePlayer`], which plays a sequence's cuts as one file plays,
//! from the plan the export renders by
//! ([`spherecut_core::project::plan`]).
//!
//! **Two players.** It drives two [`Player`]s, A and B, built from the
//! same parts. The plan is cut into runs, the stretches that show one
//! media at one offset and that one player plays straight through, so a
//! razor's cut, where the media's frames follow on, costs nothing. While
//! one player shows the run under the playhead, the other waits with the
//! next run's file open, paused at its first frame (an open lands there
//! as an exact seek does); at the cut the sequence hands the playhead to
//! it in the same [`present`](SequencePlayer::present), and the player
//! that finished opens (or seeks, for the same file) the run after. Every cut that is not a razor's is a switch of players,
//! a slip of the same file too: a seek in the player that shows the
//! file would pause the clock and hold the frame until the seek's frame
//! were up. When the waiting player has not landed by the cut, the
//! sequence holds there, on the last frame shown, until it has.
//!
//! **One clock.** The sequence's time is its own clock's: the clock a
//! silent file plays on ([`PlayerParts::clock`]). Each
//! player's clock is a view of it, `start + (t − at)` for the clip it
//! shows, so a seek within a run, the preroll that follows and the
//! latency work as they do for one file; the waiting player's clock is
//! its own, and its seeks never touch the sequence's. The sequence works
//! out the time for each present once, and gives it, held to the
//! sequence's frame there as the export shows it, to the player it
//! shows, so that the clip it says is under the playhead is the one
//! whose frame is on screen.
//!
//! No UI type is in here, and every method but [`join`](SequencePlayer::join)
//! returns at once, as the [`Player`]'s do.

mod audio;
mod clock;
mod runs;

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spherecut_audio::{Output, OutputStats};
use spherecut_core::project::plan::{PlanError, SequencePlan, Shot, heard};
use spherecut_core::project::{ClipId, MediaId, Sequence};
use spherecut_core::{Clock, Rational, Time, may_block};
use spherecut_media::backend::SeekMode;

use crate::audio::AudioDevice;
use crate::lock::LockSpec;
use crate::player::{
    INTERVALS, MAX_LATENCY, Player, PlayerConfig, PlayerError, PlayerEvent, PlayerParts,
    PlayerSnapshot, Presented, ShutdownReport,
};
use audio::{MixClip, MixNews, MixPlan, SequenceAudio};
use clock::{ClipClock, Master};
use runs::{Run, RunShot, run_of, runs};

/// How a media's file opens in a sequence's player: as the viewer opens
/// it when it plays the file alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaOpen {
    pub path: PathBuf,
    pub how: OpenHow,
}

/// Which of a file's video streams open ([`Player::open`],
/// [`Player::open_streams`], [`Player::open_locked`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenHow {
    /// The best video stream.
    Plain,
    /// These streams, by their indices in the file (`None` for the best).
    Streams(Vec<Option<usize>>),
    /// A camera's two lenses, locked as a pair.
    Locked { streams: [usize; 2], lock: LockSpec },
}

impl MediaOpen {
    /// The file's best video stream.
    pub fn plain(path: impl Into<PathBuf>) -> Self {
        MediaOpen {
            path: path.into(),
            how: OpenHow::Plain,
        }
    }
}

/// What a sequence shows at a present.
#[derive(Debug, Clone)]
pub enum SequenceShown {
    /// No video clip: the viewer draws black.
    Gap,
    /// `clip`, of `media`, whose frames at media time `time` are on screen.
    Clip {
        clip: ClipId,
        media: MediaId,
        time: Time,
        presented: Presented,
    },
}

/// What [`SequencePlayer::present`] picked. Drop it once it is drawn, as
/// a [`Presented`].
#[derive(Debug, Clone)]
pub struct SequencePresented {
    /// The sequence's time the frames were picked for.
    pub time: Time,
    /// The sequence's frame under the playhead, the plan's numbering.
    pub frame: u64,
    /// Whether what is on screen changed since the last call.
    pub changed: bool,
    pub shown: SequenceShown,
}

/// What happened, oldest first from [`SequencePlayer::events`].
#[derive(Debug, Clone)]
pub enum SequenceEvent {
    /// Player `side` (0 for A, 1 for B) said so of the file it had open.
    Player { side: usize, event: PlayerEvent },
    /// Playback reached the sequence's end, and paused on its last frame.
    Ended,
    /// The sequence's sound plays on this output, whose clock the
    /// sequence follows from now on.
    AudioOpened { output: Box<OutputStats> },
    /// The sequence has no sound: it plays on its own clock.
    NoAudio,
    /// The sequence's sound can't play (no output device): it plays
    /// silently on its own clock.
    AudioFailed { error: PlayerError },
}

/// The sequence player's state, for the GUI and the tests.
#[derive(Debug, Clone)]
pub struct SequenceSnapshot {
    /// The sequence's clock.
    pub time: Time,
    pub playing: bool,
    /// Playback is wanted: it runs, or will once a seek or a cut lands.
    pub want_play: bool,
    pub at_end: bool,
    /// The sequence's frame on screen, and its clip (`None` in a gap).
    pub frame: Option<u64>,
    pub clip: Option<ClipId>,
    /// The player that shows the run under the playhead, if any.
    pub active: Option<usize>,
    pub players: [PlayerSnapshot; 2],
    /// The sound's output's numbers, once it has one.
    pub audio: Option<OutputStats>,
    /// Whether both players' snapshots were read now.
    pub fresh: bool,
}

/// One player's part in the sequence.
#[derive(Debug, Clone, Copy, Default)]
struct Side {
    /// The media whose file it has open.
    media: Option<MediaId>,
    /// The run it shows or was seeked to the first frame of.
    run: Option<usize>,
    /// The media and offset of the frames it shows: its run's, once its
    /// seek to it has landed.
    shown: Option<(MediaId, Time)>,
    /// The time it was last given, in its media.
    last_pick: Option<Time>,
}

/// Where the frames last presented came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Out {
    Gap,
    Side(usize, Time),
}

/// The UI thread's own state.
struct SeqUi {
    config: PlayerConfig,
    opens: BTreeMap<MediaId, MediaOpen>,
    plan: Option<SequencePlan>,
    runs: Vec<Run>,
    /// The run under the playhead.
    cur: usize,
    /// The side showing it, attached to the sequence's clock.
    active: Option<usize>,
    sides: [Side; 2],
    want_play: bool,
    at_end: bool,
    /// The frame a seek or a step on its way goes to.
    aim: Option<u64>,
    /// What was last presented, its frame and its clip.
    out: Option<Out>,
    shown_frame: Option<u64>,
    shown_clip: Option<ClipId>,
    last_present: Option<Instant>,
    intervals: VecDeque<f32>,
    /// The clock's time at the last present's instant and ahead of it,
    /// while playing.
    ahead: Option<(Time, Time)>,
    /// A test's switch: the next run's file is opened only at the cut.
    prepare_at_the_cut: bool,
    events: Vec<SequenceEvent>,
    /// The sound's output, once `audio-mix` has opened it.
    output: Option<Arc<Output>>,
}

/// Plays a sequence (see the module docs). Make it, give it the
/// sequence, and call [`present`](Self::present) once a UI frame.
pub struct SequencePlayer {
    master: Arc<Master>,
    clocks: [Arc<ClipClock>; 2],
    players: [Player; 2],
    /// `audio-mix`, for a sequence player made with a device.
    audio: Option<SequenceAudio>,
    ui: RefCell<SeqUi>,
}

impl std::fmt::Debug for SequencePlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SequencePlayer")
            .field("master", &self.master)
            .field("players", &self.players)
            .finish_non_exhaustive()
    }
}

/// `t`, or `t` moved by `d`, when that overflows.
fn plus(t: Time, d: Time) -> Time {
    t.checked_add(d).unwrap_or(t)
}

fn minus(t: Time, d: Time) -> Time {
    t.checked_sub(d).unwrap_or(t)
}

fn plan_error(e: &PlanError) -> PlayerError {
    let code = match e {
        PlanError::NoFrames { .. } => "sequence_empty",
        PlanError::Time(_) => "sequence_invalid",
    };
    PlayerError::new(code, e.to_string())
}

impl SequencePlayer {
    /// A sequence player with nothing to play, its two players' upload
    /// threads started, opening each media's file as `opens` says. Its
    /// players have no audio: the sequence plays on `parts.clock`.
    pub fn new(
        parts: PlayerParts,
        config: PlayerConfig,
        opens: BTreeMap<MediaId, MediaOpen>,
    ) -> Result<SequencePlayer, PlayerError> {
        let master = Arc::new(Master::new(parts.clock.clone()));
        let clocks = [
            Arc::new(ClipClock::new(master.clone())),
            Arc::new(ClipClock::new(master.clone())),
        ];
        let player = |clock: &Arc<ClipClock>| {
            let clock: Arc<dyn Clock> = clock.clone();
            Player::new(
                PlayerParts {
                    backend: parts.backend.clone(),
                    gpu: parts.gpu.clone(),
                    clock,
                    audio: None,
                    repaint: parts.repaint.clone(),
                    hw: parts.hw.clone(),
                    hw_later: parts.hw_later.clone(),
                    render_node: parts.render_node.clone(),
                },
                config.clone(),
            )
        };
        let players = [player(&clocks[0])?, player(&clocks[1])?];
        Ok(SequencePlayer {
            master,
            clocks,
            players,
            audio: None,
            ui: RefCell::new(SeqUi {
                config,
                opens,
                plan: None,
                runs: Vec::new(),
                cur: 0,
                active: None,
                sides: [Side::default(); 2],
                want_play: false,
                at_end: false,
                aim: None,
                out: None,
                shown_frame: None,
                shown_clip: None,
                last_present: None,
                intervals: VecDeque::with_capacity(INTERVALS),
                ahead: None,
                prepare_at_the_cut: false,
                events: Vec::new(),
                output: None,
            }),
        })
    }

    /// [`new`](Self::new), with the sequence's sound played on `device`:
    /// the thread `audio-mix` reads every clip heard ahead across the
    /// cuts and mixes them into the output, opened once a sequence has
    /// sound, whose clock the sequence follows from then on (m5-plan
    /// 5.2). With no sound, or no device, the sequence plays on
    /// `parts.clock`.
    pub fn with_audio(
        parts: PlayerParts,
        config: PlayerConfig,
        opens: BTreeMap<MediaId, MediaOpen>,
        device: AudioDevice,
    ) -> Result<SequencePlayer, PlayerError> {
        let backend = parts.backend.clone();
        let mut sp = Self::new(parts, config, opens)?;
        sp.audio = Some(SequenceAudio::start(backend, device)?);
        Ok(sp)
    }

    /// Play `sequence` from now on, from the time the playhead is at (held
    /// to the sequence), playing if it played. Every media a clip of it
    /// shows or sounds needs an open: `media_missing` otherwise, and
    /// `sequence_empty` for a sequence with no frames, when nothing is
    /// shown until the next. Files a player has open stay open. Never
    /// waits.
    pub fn set_sequence(&self, sequence: &Sequence, now: Instant) -> Result<(), PlayerError> {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return Err(PlayerError::new("busy", "the sequence player is in use"));
        };
        let ui = &mut *ui;
        let plan = match SequencePlan::new(sequence, None, &|_| None) {
            Ok(p) => p,
            Err(e) => {
                self.clear(ui, now);
                return Err(plan_error(&e));
            }
        };
        let shown = plan.segments().iter().filter_map(|s| s.shot.media());
        let sounded = heard(sequence).map(|c| c.media);
        if let Some(m) = shown.chain(sounded).find(|m| !ui.opens.contains_key(m)) {
            return Err(PlayerError::new(
                "media_missing",
                format!("media {} has no file to open", m.0),
            ));
        }
        let runs = runs(&plan).map_err(|e| PlayerError::new("sequence_invalid", e.to_string()))?;
        if let Some(audio) = &self.audio {
            audio.plan(Self::mix_plan(sequence, &plan, &ui.opens));
        }
        let t = if ui.plan.is_some() {
            self.master.time_at(now)
        } else {
            plan.span().start
        };
        let t = Self::held(&plan, t);
        let n = plan.frame_at(t);
        let run = run_of(&runs, n);
        ui.plan = Some(plan);
        ui.runs = runs;
        for s in &mut ui.sides {
            s.run = None;
        }
        ui.at_end = false;
        ui.aim = Some(n);
        self.go_to(ui, run, t, SeekMode::Exact, now);
        Ok(())
    }

    /// What `sequence` sounds, for `audio-mix`: its clips heard, core's
    /// rule as the export's, with their files.
    fn mix_plan(
        sequence: &Sequence,
        plan: &SequencePlan,
        opens: &BTreeMap<MediaId, MediaOpen>,
    ) -> MixPlan {
        let clips = heard(sequence)
            .filter_map(|c| {
                let open = opens.get(&c.media)?;
                let video = match &open.how {
                    OpenHow::Plain => None,
                    OpenHow::Streams(s) => s.first().copied().flatten(),
                    OpenHow::Locked { streams, .. } => Some(streams[0]),
                };
                Some(MixClip {
                    clip: c.id,
                    media: c.media,
                    path: open.path.clone(),
                    video,
                    at: c.at,
                    end: c.end(),
                    start: c.source.start,
                })
            })
            .collect();
        MixPlan {
            clips,
            end: plan.span().end,
        }
    }

    /// Replace the opens: for media added to the project. Files open stay
    /// open.
    pub fn set_opens(&self, opens: BTreeMap<MediaId, MediaOpen>) {
        if let Ok(mut ui) = self.ui.try_borrow_mut() {
            ui.opens = opens;
        }
    }

    /// `t` held to the plan's frames: its start to its last frame's time.
    fn held(plan: &SequencePlan, t: Time) -> Time {
        let last = plan
            .sequence_time(plan.count() - 1)
            .unwrap_or(plan.span().start);
        t.max(plan.span().start).min(last)
    }

    /// Nothing to play: both players detached and paused.
    fn clear(&self, ui: &mut SeqUi, now: Instant) {
        self.detach_active(ui, now);
        self.master.pause(now);
        ui.plan = None;
        ui.runs.clear();
        ui.want_play = false;
        ui.at_end = false;
        ui.aim = None;
        for s in &mut ui.sides {
            s.run = None;
        }
    }

    /// The side showing the run under the playhead hands the sequence's
    /// clock back: detached at the time it was last given, so that it
    /// keeps its frame, and paused.
    fn detach_active(&self, ui: &mut SeqUi, now: Instant) {
        if let Some(a) = ui.active.take() {
            let own = ui.sides[a]
                .last_pick
                .unwrap_or_else(|| self.clocks[a].time_at(now));
            self.clocks[a].detach(own);
            self.players[a].pause_at(now);
        }
    }

    /// Open `media`'s file in side `s`, detached, at the frame shown at
    /// `at` in the media: an open lands there as a seek would.
    fn open_side(&self, ui: &mut SeqUi, s: usize, media: MediaId, at: Time) {
        let Some(open) = ui.opens.get(&media) else {
            return;
        };
        self.clocks[s].detach(at);
        let path = open.path.clone();
        let (streams, lock) = match &open.how {
            OpenHow::Plain => (vec![None], None),
            OpenHow::Streams(streams) => (streams.clone(), None),
            OpenHow::Locked { streams, lock } => (streams.map(Some).to_vec(), Some(*lock)),
        };
        self.players[s].open_at(path, streams, lock, at);
        ui.sides[s] = Side {
            media: Some(media),
            ..Side::default()
        };
    }

    /// The side to show `run` of `media` in: one seeked to it already,
    /// else the active side if it has the file open, else one that has
    /// it, else one that is not active.
    fn side_for(ui: &SeqUi, run: usize, media: MediaId) -> usize {
        let has = |i: usize| ui.sides[i].media == Some(media);
        if let Some(i) = (0..2).find(|&i| ui.sides[i].run == Some(run)) {
            return i;
        }
        if let Some(a) = ui.active.filter(|&a| has(a)) {
            return a;
        }
        if let Some(i) = (0..2).find(|&i| has(i)) {
            return i;
        }
        match ui.active {
            Some(a) => 1 - a,
            None => (0..2).find(|&i| ui.sides[i].run.is_none()).unwrap_or(0),
        }
    }

    /// Show run `run` from sequence time `t`, found as `mode` finds it:
    /// a seek. A gap shows at once; a clip's run seeks the side it goes
    /// to, which holds the sequence's clock at `t` until it lands, and
    /// plays on then if playback is wanted.
    fn go_to(&self, ui: &mut SeqUi, run: usize, t: Time, mode: SeekMode, now: Instant) {
        let Some(shot) = ui.runs.get(run).map(|r| r.shot) else {
            return;
        };
        ui.cur = run;
        match shot {
            RunShot::Gap => {
                self.detach_active(ui, now);
                self.master.pause(now);
                self.master.set(t, now);
                if ui.want_play {
                    self.master.play(now);
                }
            }
            RunShot::Clip { media, offset } => {
                let s = Self::side_for(ui, run, media);
                if ui.active != Some(s) {
                    self.detach_active(ui, now);
                }
                let at = plus(t, offset);
                if ui.sides[s].media == Some(media) {
                    self.clocks[s].attach(offset);
                    self.players[s].seek_at(at, mode, now);
                } else {
                    // The open holds the sequence's clock at `t`, as the
                    // seek does, until it lands.
                    self.open_side(ui, s, media, at);
                    self.clocks[s].attach(offset);
                    self.master.pause(now);
                    self.master.set(t, now);
                }
                ui.active = Some(s);
                ui.sides[s].run = Some(run);
                ui.sides[s].last_pick = None;
                if ui.want_play {
                    self.players[s].play_at(now);
                }
            }
        }
    }

    /// The playhead moved, playing, into run `run`: the side seeked to
    /// its first frame takes the sequence's clock, at once if it has
    /// landed, else holding the clock at the run's first frame until it
    /// does; with none, the run is seeked to.
    fn cross(&self, ui: &mut SeqUi, run: usize, now: Instant) {
        let Some((shot, first)) = ui.runs.get(run).map(|r| (r.shot, r.first)) else {
            return;
        };
        let Some(from) = ui.plan.as_ref().and_then(|p| p.sequence_time(first).ok()) else {
            return;
        };
        match shot {
            RunShot::Gap => {
                self.detach_active(ui, now);
                ui.cur = run;
            }
            RunShot::Clip { offset, .. } => {
                let Some(s) = (0..2).find(|&i| ui.sides[i].run == Some(run)) else {
                    self.go_to(ui, run, from, SeekMode::Exact, now);
                    return;
                };
                if ui.active != Some(s) {
                    self.detach_active(ui, now);
                }
                self.clocks[s].attach(offset);
                ui.active = Some(s);
                ui.cur = run;
                if !self.players[s].landed() {
                    self.master.pause(now);
                    self.master.set(from, now);
                }
                if ui.want_play {
                    self.players[s].play_at(now);
                }
            }
        }
    }

    /// The first run after the one under the playhead that shows a clip.
    fn next_clip_run(ui: &SeqUi) -> Option<usize> {
        (ui.cur + 1..ui.runs.len()).find(|&r| ui.runs[r].shot != RunShot::Gap)
    }

    /// Seek a side that is not active to the first frame of the next run
    /// that shows a clip, opening its file if the side hasn't it open,
    /// once the active side has landed: the player that finished goes on
    /// to the run after the next.
    fn prepare(&self, ui: &mut SeqUi, now: Instant) {
        if ui.prepare_at_the_cut {
            return;
        }
        let Some(next) = Self::next_clip_run(ui) else {
            return;
        };
        if ui.sides.iter().any(|s| s.run == Some(next)) {
            return;
        }
        if ui.active.is_some_and(|a| !self.players[a].landed()) {
            return;
        }
        let Some((RunShot::Clip { media, offset }, first)) =
            ui.runs.get(next).map(|r| (r.shot, r.first))
        else {
            return;
        };
        let Some(from) = ui.plan.as_ref().and_then(|p| p.sequence_time(first).ok()) else {
            return;
        };
        let free: Vec<usize> = (0..2).filter(|&i| Some(i) != ui.active).collect();
        let Some(s) = free
            .iter()
            .copied()
            .find(|&i| ui.sides[i].media == Some(media))
            .or_else(|| free.first().copied())
        else {
            return;
        };
        let at = plus(from, offset);
        if ui.sides[s].media == Some(media) {
            self.players[s].seek_at(at, SeekMode::Exact, now);
        } else {
            self.open_side(ui, s, media, at);
        }
        ui.sides[s].run = Some(next);
        ui.sides[s].last_pick = None;
    }

    /// The median UI frame interval, at most [`MAX_LATENCY`]: how long
    /// until a frame presented now is on screen.
    fn latency(ui: &SeqUi) -> Duration {
        let mut v: Vec<f32> = ui.intervals.iter().copied().collect();
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).map_or(Duration::ZERO, |m| {
            Duration::from_secs_f32(m.max(0.0) / 1000.0).min(MAX_LATENCY)
        })
    }

    /// The sequence's time for a present at `now`, as a file's player
    /// works out its clock's: at `now` plus the latency, never less than
    /// the last present's while playing unless the clock went back at its
    /// instant, and moved by the A/V offset while playing.
    fn present_time(&self, ui: &mut SeqUi, now: Instant) -> Time {
        let at = self.master.time_at(now);
        let mut ahead = self.master.time_at(now + Self::latency(ui));
        if !self.master.is_running() {
            ui.ahead = None;
            return ahead;
        }
        if let Some((at0, ahead0)) = ui.ahead
            && at >= at0
            && ahead < ahead0
        {
            ahead = ahead0;
        }
        ui.ahead = Some((at, ahead));
        let offset =
            Time(Rational::new(i64::from(ui.config.av_offset_ms), 1000).unwrap_or(Rational::ZERO));
        plus(ahead, offset)
    }

    /// Playback reached the end: paused on the last frame.
    fn end(&self, ui: &mut SeqUi, last: Time, now: Instant) {
        if let Some(a) = ui.active {
            self.players[a].pause_at(now);
        }
        self.master.pause(now);
        self.master.set(last, now);
        ui.want_play = false;
        ui.at_end = true;
        ui.ahead = None;
        ui.events.push(SequenceEvent::Ended);
    }

    /// The clip whose frames side `i` shows in `p`, and their media time:
    /// the clip of the first sequence frame that shows them.
    fn clip_of(ui: &SeqUi, i: usize, p: &Presented) -> Option<(ClipId, MediaId, Time, u64)> {
        let plan = ui.plan.as_ref()?;
        let (media, offset) = ui.sides[i].shown?;
        let time = p.frames.first()?.frame.time;
        let t = minus(time, offset);
        let mut n = plan.frame_at(t);
        if plan.sequence_time(n).is_ok_and(|s| s < t) && n + 1 < plan.count() {
            n += 1;
        }
        match plan.shot(n)? {
            Shot::Clip { clip, media: m, .. } if m == media => Some((clip, media, time, n)),
            _ => None,
        }
    }

    /// What `audio-mix` said: once it has an output, the sequence follows
    /// its clock. Never waits.
    fn hear(&self, ui: &mut SeqUi, now: Instant) {
        let Some(audio) = &self.audio else {
            return;
        };
        while let Some(news) = audio.news() {
            match news {
                MixNews::Opened(output) => {
                    self.master.adopt(output.clock(), now);
                    ui.ahead = None;
                    ui.events.push(SequenceEvent::AudioOpened {
                        output: Box::new(output.stats()),
                    });
                    ui.output = Some(output);
                }
                MixNews::NoAudio => ui.events.push(SequenceEvent::NoAudio),
                MixNews::Failed(error) => ui.events.push(SequenceEvent::AudioFailed { error }),
            }
        }
    }

    /// The frames to draw now, picked for the sequence's time when they
    /// will be on screen: `now` plus one UI frame. Call it once a UI
    /// frame; `None` before there is anything to show. Never waits.
    pub fn present(&self, now: Instant) -> Option<SequencePresented> {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return None;
        };
        let ui = &mut *ui;
        if let Some(prev) = ui.last_present.replace(now) {
            let interval = now.saturating_duration_since(prev).as_secs_f32() * 1000.0;
            if ui.intervals.len() == INTERVALS {
                ui.intervals.pop_front();
            }
            ui.intervals.push_back(interval);
        }
        self.hear(ui, now);
        let (start, end, last) = {
            let plan = ui.plan.as_ref()?;
            (
                plan.span().start,
                plan.span().end,
                Self::held(plan, plan.span().end),
            )
        };
        let mut t = self.present_time(ui, now);
        if self.master.is_running() && t >= end {
            self.end(ui, last, now);
            t = last;
        }
        let t = t.max(start);
        let n = ui.plan.as_ref()?.frame_at(t);
        let run = run_of(&ui.runs, n);
        let (t, n) = if run == ui.cur {
            (t, n)
        } else {
            self.cross(ui, run, now);
            if self.master.is_running() {
                (t, n)
            } else {
                // Held at the cut.
                let t = self.master.time_at(now);
                (t, ui.plan.as_ref()?.frame_at(t))
            }
        };
        let frame_time = ui.plan.as_ref()?.sequence_time(n).ok()?;
        let mut presented: [Option<Presented>; 2] = [None, None];
        for (i, out) in presented.iter_mut().enumerate() {
            *out = if ui.active == Some(i) {
                let pick = plus(frame_time, self.clocks[i].offset().unwrap_or(Time::ZERO));
                ui.sides[i].last_pick = Some(pick);
                self.players[i].present_for(now, pick)
            } else {
                self.players[i].present(now)
            };
            if let Some(r) = ui.sides[i].run
                && self.players[i].landed()
                && let Some(RunShot::Clip { media, offset }) = ui.runs.get(r).map(|r| r.shot)
            {
                ui.sides[i].shown = Some((media, offset));
            }
        }
        if ui.active.is_none_or(|a| self.players[a].landed()) {
            ui.aim = None;
        }
        self.prepare(ui, now);
        // The active side's frames once it has landed, or while it was
        // the one shown; else what was shown before stays up.
        let gap = ui.runs.get(ui.cur).is_some_and(|r| r.shot == RunShot::Gap);
        let mut pick = |i: usize| -> Option<(Out, SequenceShown, u64, Option<ClipId>)> {
            let p = presented[i].take()?;
            let (clip, media, time, k) = Self::clip_of(ui, i, &p)?;
            let shown = SequenceShown::Clip {
                clip,
                media,
                time,
                presented: p,
            };
            Some((Out::Side(i, time), shown, k, Some(clip)))
        };
        let chosen = if gap {
            Some((Out::Gap, SequenceShown::Gap, n, None))
        } else {
            let active = ui.active.filter(|&a| {
                self.players[a].landed() || matches!(ui.out, Some(Out::Side(j, _)) if j == a)
            });
            match active.and_then(&mut pick) {
                Some(c) => Some(c),
                None => match ui.out {
                    Some(Out::Gap) => Some((Out::Gap, SequenceShown::Gap, n, None)),
                    Some(Out::Side(j, _)) => pick(j),
                    None => None,
                },
            }
        };
        let (out, shown, k, clip) = chosen?;
        let changed = ui.out != Some(out)
            || matches!(&shown, SequenceShown::Clip { presented, .. } if presented.changed);
        ui.out = Some(out);
        ui.shown_frame = Some(k);
        ui.shown_clip = clip;
        Some(SequencePresented {
            time: t,
            frame: n,
            changed,
            shown,
        })
    }

    /// Play, from the start when at the end. A seek or a cut on its way
    /// plays once it lands. Never waits.
    pub fn play_at(&self, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        let ui = &mut *ui;
        let Some(start) = ui.plan.as_ref().map(|p| p.span().start) else {
            return;
        };
        ui.want_play = true;
        if ui.at_end {
            ui.at_end = false;
            ui.aim = Some(0);
            self.go_to(ui, 0, start, SeekMode::Exact, now);
            return;
        }
        match ui.active {
            Some(a) if self.players[a].at_end() => {
                let t = self.master.time_at(now);
                self.go_to(ui, ui.cur, t, SeekMode::Exact, now);
            }
            Some(a) => self.players[a].play_at(now),
            None => self.master.play(now),
        }
    }

    pub fn play(&self) {
        self.play_at(Instant::now());
    }

    /// Pause. Never waits.
    pub fn pause_at(&self, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        Self::pause_ui(self, &mut ui, now);
    }

    pub fn pause(&self) {
        self.pause_at(Instant::now());
    }

    fn pause_ui(&self, ui: &mut SeqUi, now: Instant) {
        ui.want_play = false;
        if let Some(a) = ui.active {
            self.players[a].pause_at(now);
        }
        self.master.pause(now);
    }

    /// Show the sequence's frame at `t`, held to its frames, found as
    /// `mode` finds it; playback, if it runs, goes on from there once it
    /// is up. Never waits.
    pub fn seek_at(&self, t: Time, mode: SeekMode, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        let ui = &mut *ui;
        let Some(plan) = ui.plan.as_ref() else {
            return;
        };
        let t = Self::held(plan, t);
        let n = plan.frame_at(t);
        let run = run_of(&ui.runs, n);
        ui.at_end = false;
        ui.aim = Some(n);
        self.go_to(ui, run, t, mode, now);
    }

    pub fn seek(&self, t: Time, mode: SeekMode) {
        self.seek_at(t, mode, Instant::now());
    }

    /// Pause, and show the sequence's frame `frames` on (back, when
    /// negative) from the one shown, or from the one a seek or step on
    /// its way goes to, across cuts as within a clip. Never waits.
    pub fn step_at(&self, frames: i32, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        let ui = &mut *ui;
        if frames == 0 {
            return;
        }
        let Some(plan) = ui.plan.as_ref() else {
            return;
        };
        let from = ui
            .aim
            .or(ui.shown_frame)
            .unwrap_or_else(|| plan.frame_at(self.master.time_at(now)));
        let last = plan.count() - 1;
        let n = u64::try_from(i64::try_from(from).unwrap_or(0) + i64::from(frames))
            .unwrap_or(0)
            .min(last);
        let Ok(t) = plan.sequence_time(n) else {
            return;
        };
        let run = run_of(&ui.runs, n);
        self.pause_ui(ui, now);
        ui.at_end = false;
        ui.aim = Some(n);
        self.go_to(ui, run, t, SeekMode::Exact, now);
    }

    pub fn step(&self, frames: i32) {
        self.step_at(frames, Instant::now());
    }

    /// Settings for both players, and the A/V offset for the sequence.
    pub fn set_config(&self, config: PlayerConfig) {
        for p in &self.players {
            p.set_config(config.clone());
        }
        if let Ok(mut ui) = self.ui.try_borrow_mut() {
            ui.config = config;
        }
    }

    /// The sequence's clock's time at `now`.
    pub fn time_at(&self, now: Instant) -> Time {
        self.master.time_at(now)
    }

    /// The state now. Never waits: `fresh` says whether the players'
    /// parts were read now.
    pub fn snapshot(&self) -> SequenceSnapshot {
        let players = [self.players[0].snapshot(), self.players[1].snapshot()];
        let fresh = players.iter().all(|p| p.fresh);
        let now = Instant::now();
        let ui = self.ui.try_borrow().ok();
        SequenceSnapshot {
            time: self.master.time_at(now),
            playing: self.master.is_running(),
            want_play: ui.as_ref().is_some_and(|u| u.want_play),
            at_end: ui.as_ref().is_some_and(|u| u.at_end),
            frame: ui.as_ref().and_then(|u| u.shown_frame),
            clip: ui.as_ref().and_then(|u| u.shown_clip),
            active: ui.as_ref().and_then(|u| u.active),
            players,
            audio: ui
                .as_ref()
                .and_then(|u| u.output.as_ref())
                .map(|o| o.stats()),
            fresh: fresh && ui.is_some(),
        }
    }

    /// What happened since the last call, oldest first: the sequence's
    /// own, then each player's.
    pub fn events(&self) -> Vec<SequenceEvent> {
        let mut out = match self.ui.try_borrow_mut() {
            Ok(mut ui) => std::mem::take(&mut ui.events),
            Err(_) => Vec::new(),
        };
        for (side, p) in self.players.iter().enumerate() {
            out.extend(
                p.events()
                    .into_iter()
                    .map(|event| SequenceEvent::Player { side, event }),
            );
        }
        out
    }

    /// The two players, A and B: for the overlay's numbers and the tests.
    pub fn players(&self) -> [&Player; 2] {
        [&self.players[0], &self.players[1]]
    }

    /// Whether every side has landed on what it was seeked to, the
    /// active one on the run under the playhead and the other on the
    /// next run that shows a clip (unless
    /// [`prepare_at_the_cut`](Self::prepare_at_the_cut) says not to):
    /// for the tests, which wait for it before a cut. Never waits.
    #[doc(hidden)]
    pub fn settled(&self) -> bool {
        let Ok(ui) = self.ui.try_borrow() else {
            return false;
        };
        if ui.plan.is_none() {
            return true;
        }
        let landed = (0..2).all(|i| ui.sides[i].run.is_none() || self.players[i].landed());
        let on_cur = match ui.runs.get(ui.cur).map(|r| r.shot) {
            Some(RunShot::Clip { .. }) => {
                ui.active.is_some_and(|a| ui.sides[a].run == Some(ui.cur))
            }
            _ => true,
        };
        let next = ui.prepare_at_the_cut
            || Self::next_clip_run(&ui).is_none_or(|r| ui.sides.iter().any(|s| s.run == Some(r)));
        landed && on_cur && next
    }

    /// Whether the frame the sequence shows at `t` is in a slot of the
    /// side seeked to its run (always, in a gap): for the tests, which
    /// wait for it before moving the clock there. Never waits.
    #[doc(hidden)]
    pub fn frame_ready(&self, t: Time) -> bool {
        let Ok(ui) = self.ui.try_borrow() else {
            return false;
        };
        let Some(plan) = ui.plan.as_ref() else {
            return false;
        };
        let n = plan.frame_at(t);
        let run = run_of(&ui.runs, n);
        let Some(RunShot::Clip { offset, .. }) = ui.runs.get(run).map(|r| r.shot) else {
            return true;
        };
        let Ok(at) = plan.sequence_time(n) else {
            return false;
        };
        (0..2).any(|i| ui.sides[i].run == Some(run) && self.players[i].has_frame(plus(at, offset)))
    }

    /// A test's switch: open (or seek) the next run's file only at its
    /// cut, instead of ahead of it: the control of the cut tests.
    #[doc(hidden)]
    pub fn prepare_at_the_cut(&self, on: bool) {
        if let Ok(mut ui) = self.ui.try_borrow_mut() {
            ui.prepare_at_the_cut = on;
        }
    }

    /// Tell both players' threads, and `audio-mix`, to stop. Never
    /// waits.
    pub fn begin_shutdown(&self) {
        for p in &self.players {
            p.begin_shutdown();
        }
        if let Some(a) = &self.audio {
            a.begin_shutdown();
        }
    }

    /// Shut down, and wait as long as `budget` for every thread of both
    /// players and of the sound to end; each player's threads are named
    /// with its side, `a/` or `b/`. Blocks, as [`Player::join`] does.
    #[track_caller]
    pub fn join(self, budget: Duration) -> ShutdownReport {
        may_block("joining the sequence player's threads");
        self.begin_shutdown();
        let start = Instant::now();
        let SequencePlayer { players, audio, .. } = self;
        let mut report = ShutdownReport::default();
        if let Some(mut audio) = audio {
            // `audio-mix` hands the output's thread over before it ends.
            let mut threads: Vec<JoinHandle<()>> = audio.take_thread().into_iter().collect();
            loop {
                threads.extend(audio.output_thread());
                if let Some(i) = threads.iter().position(JoinHandle::is_finished) {
                    let t = threads.swap_remove(i);
                    let name = t.thread().name().unwrap_or("unnamed").to_owned();
                    match t.join() {
                        Ok(()) => report.joined.push(name),
                        Err(_) => report.panicked.push(name),
                    }
                    continue;
                }
                if threads.is_empty() || start.elapsed() >= budget {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            report.still_running.extend(
                threads
                    .iter()
                    .map(|t| t.thread().name().unwrap_or("unnamed").to_owned()),
            );
        }
        for (p, side) in players.into_iter().zip(["a", "b"]) {
            let r = p.join(budget.saturating_sub(start.elapsed()));
            let named = |v: Vec<String>| v.into_iter().map(move |n| format!("{side}/{n}"));
            report.joined.extend(named(r.joined));
            report.panicked.extend(named(r.panicked));
            report.still_running.extend(named(r.still_running));
        }
        report.took = start.elapsed();
        report
    }
}
