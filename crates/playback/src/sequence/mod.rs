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
//! that finished opens (or seeks, for the same file) the run after.
//! Every cut that is not a razor's is a switch of players, a slip of the
//! same file too: a seek in the player that shows the file would pause
//! the clock and hold the frame until the seek's frame were up. When the
//! waiting player has not landed by the cut, the sequence holds there,
//! on the last frame shown, until it has. A player that leaves its run's
//! first frame (a seek elsewhere) no longer waits for the run.
//!
//! **One clock.** The sequence's time is its own clock's: the clock a
//! silent file plays on ([`PlayerParts::clock`]). Each player's clock is
//! a view of it, `start + (t − at)` for the clip it shows, so a seek
//! within a run, the preroll that follows and the latency work as they
//! do for one file; the waiting player's clock is its own, and its seeks
//! never touch the sequence's. The sequence works out the time for each
//! present once, and gives it, held to the sequence's frame there as the
//! export shows it, to the player it shows, so that the clip it says is
//! under the playhead is the one whose frame is on screen. The sequence
//! owns its time: a keyframe seek that lands outside its clip's run is
//! sought again exactly, a frame that starts before its run (a file
//! slower than the sequence) is the run's, and a file that ends before
//! its clip does shows its last frame over the rest of the clip while
//! the sequence's clock runs on.
//!
//! **A file that can't open** (or none of whose streams decode) is
//! offline: its clips show as [`SequenceShown::Offline`] (the viewer
//! draws black) on the sequence's own clock, as a gap plays, and
//! playback goes on past them; [`SequenceEvent::Offline`] says so once.
//! They stay offline until the opens are given again
//! ([`SequencePlayer::set_opens`]). Playing on over them, rather than
//! pausing there, keeps the rest of the sequence watchable with a file
//! missing.
//!
//! **Rates** (M5.7, D124): [`set_rate`](SequencePlayer::set_rate) plays
//! fast, slowly and backwards, as a file's player does: the sequence's
//! clock takes the rate, each player follows it, and the sound is muted
//! at every rate but 1. Backwards, the player that waits does so at the
//! last frame of the run before, and the playhead crosses each cut back
//! into it as it crosses forward into the next; playback stops at the
//! sequence's first frame.
//!
//! **The loop** (M5.7, D124): with [`set_loop`](SequencePlayer::set_loop)
//! given a span (the window's In to Out), playback that crosses its end
//! goes to its start and plays on, as a file's looping span does (a
//! seek); backwards, crossing its start goes to its last frame. Played
//! from outside the span, it plays on as without one.
//!
//! No UI type is in here, and every method but [`join`](SequencePlayer::join)
//! returns at once, as the [`Player`]'s do.

mod audio;
mod clock;
mod runs;

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spherecut_audio::{Output, OutputStats};
use spherecut_core::clock::is_rate;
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

/// How far ahead of the playhead an edit's change to the sound restarts
/// it: past the ring `audio-mix` fills (about half a second), so that no
/// sound queued before the edit plays after it.
const SOUND_AHEAD: Time = Time(Rational::from_integer(2));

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
    /// `clip`, of `media`, whose frames at media time `time` are on
    /// screen, from player `side` (0 for A, 1 for B), whose
    /// [`SequenceEvent::Player`] events (its `Opened` stream infos among
    /// them) are about the file shown.
    Clip {
        side: usize,
        clip: ClipId,
        media: MediaId,
        time: Time,
        presented: Presented,
    },
    /// `clip`, whose media's file can't open: the viewer draws black (and
    /// may say the media is offline).
    Offline { clip: ClipId, media: MediaId },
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
    /// Player `side` (0 for A, 1 for B) said so of the file of `media` it
    /// had open.
    Player {
        side: usize,
        media: Option<MediaId>,
        event: PlayerEvent,
    },
    /// Playback reached the sequence's end, and paused on its last frame.
    Ended,
    /// `media`'s file can't open: its clips show as
    /// [`SequenceShown::Offline`], and playback goes on past them.
    Offline { media: MediaId },
    /// `clip`'s file ended before the clip does (a truncated file, or a
    /// locked pair's shorter lens): its last frame shows over the rest.
    ClipShort { clip: ClipId, media: MediaId },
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
    /// The rate it plays at ([`SequencePlayer::set_rate`]).
    pub rate: Rational,
    /// Playing backwards, the active player's frame on screen is more
    /// than a frame after the clock's time ([`PlayerSnapshot::behind`]).
    pub behind: bool,
}

/// The run whose frames a side shows, as it was when they landed: its
/// media and offset, and its frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ShownRun {
    media: MediaId,
    offset: Time,
    first: u64,
    end: u64,
}

/// One player's part in the sequence.
#[derive(Debug, Clone, Copy, Default)]
struct Side {
    /// The media whose file it has open.
    media: Option<MediaId>,
    /// The run it shows, as the active side, or waits at the first frame
    /// of (playing backwards, the last): never a run it has left.
    run: Option<usize>,
    /// The frames it shows: its run's, once its seek to it has landed.
    shown: Option<ShownRun>,
    /// The time it was last given, in its media.
    last_pick: Option<Time>,
    /// Its file ended before its run did, said once a run.
    short: bool,
}

/// Where the frames last presented came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Out {
    Gap,
    Offline(ClipId),
    Side(usize, Time),
}

/// What to show at a present: where it comes from, what it is, the
/// sequence's frame it is, and its clip.
type Choice = (Out, SequenceShown, u64, Option<ClipId>);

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
    /// The active side's seek on its way is a keyframe seek, whose
    /// landing may be outside the run.
    loose: bool,
    /// What was last presented, its frame and its clip.
    out: Option<Out>,
    shown_frame: Option<u64>,
    shown_clip: Option<ClipId>,
    last_present: Option<Instant>,
    intervals: VecDeque<f32>,
    /// The clock's time at the last present's instant and ahead of it,
    /// while playing.
    ahead: Option<(Time, Time)>,
    /// Media whose files can't open.
    offline: BTreeSet<MediaId>,
    /// What `audio-mix` was last given.
    mix: Option<MixPlan>,
    /// A test's switch: the next run's file is opened only at the cut.
    prepare_at_the_cut: bool,
    events: Vec<SequenceEvent>,
    /// The sound's output, once `audio-mix` has opened it.
    output: Option<Arc<Output>>,
    /// The rate it plays at.
    rate: Rational,
    /// Where the last scrub grain was asked ([`crate::scrub`]).
    scrubbed: crate::scrub::Scrubbed,
    /// The loop's span, `[start, end)`, if it loops.
    looping: Option<(Time, Time)>,
    /// The time the last present was for (stopped or held, the time it
    /// will play from): the loop goes round when the clock crosses its
    /// end from before it. None after a seek.
    loop_prev: Option<Time>,
}

impl SeqUi {
    /// A scrub grain of the sequence's sound at `t` while paused, at the
    /// pace [`crate::scrub`] keeps.
    fn grain(&mut self, t: Time, now: Instant) {
        if self.want_play {
            return;
        }
        if let Some(o) = &self.output
            && self.scrubbed.wants(t, now)
        {
            o.grain(t);
        }
    }

    fn shot(&self, r: usize) -> Option<RunShot> {
        self.runs.get(r).map(|r| r.shot)
    }

    /// Whether run `r` shows a clip whose file can open.
    fn playable(&self, r: usize) -> bool {
        matches!(self.shot(r), Some(RunShot::Clip { media, .. }) if !self.offline.contains(&media))
    }

    /// Run `r`'s first frame's time.
    fn from(&self, r: usize) -> Option<Time> {
        let first = self.runs.get(r)?.first;
        self.plan.as_ref()?.sequence_time(first).ok()
    }

    /// Run `r`'s last frame's time.
    fn last_of(&self, r: usize) -> Option<Time> {
        let end = self.runs.get(r)?.end;
        self.plan.as_ref()?.sequence_time(end.checked_sub(1)?).ok()
    }

    /// Where a player waits for run `r`, and the playhead crosses into
    /// it: its first frame, or playing backwards its last.
    fn entry(&self, r: usize) -> Option<Time> {
        if self.backwards() {
            self.last_of(r)
        } else {
            self.from(r)
        }
    }

    fn backwards(&self) -> bool {
        !self.rate.is_positive()
    }

    /// The run of the sequence's frame at `t`.
    fn run_at(&self, t: Time) -> Option<usize> {
        Some(run_of(&self.runs, self.plan.as_ref()?.frame_at(t)))
    }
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

/// What `plan` sounds over `[from, to)`: its clips heard there, without
/// their ids, and its end if it falls there.
fn sound_over(plan: &MixPlan, from: Time, to: Time) -> (Vec<MixClip>, Option<Time>) {
    let mut clips: Vec<MixClip> = plan
        .clips
        .iter()
        .filter(|c| c.at < to && c.end > from)
        .map(|c| MixClip {
            clip: ClipId(0),
            ..c.clone()
        })
        .collect();
    clips.sort_by_key(|c| (c.at, c.media, c.start));
    (
        clips,
        (plan.end >= from && plan.end < to).then_some(plan.end),
    )
}

/// The time `pick` in `player`'s file, held to its last frame when the
/// file ends before it, so that the player never reaches its own end
/// and pauses the sequence's clock; and whether it was held.
fn held_pick(player: &Player, pick: Time) -> (Time, bool) {
    match player.ends_at() {
        Some((end, last)) if pick >= end => {
            let tick = Time(Rational::new(1, 1_000_000).unwrap_or(Rational::ZERO));
            (last.unwrap_or_else(|| minus(end, tick)), true)
        }
        _ => (pick, false),
    }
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
                loose: false,
                out: None,
                shown_frame: None,
                shown_clip: None,
                last_present: None,
                intervals: VecDeque::with_capacity(INTERVALS),
                ahead: None,
                offline: BTreeSet::new(),
                mix: None,
                prepare_at_the_cut: false,
                events: Vec::new(),
                output: None,
                rate: Rational::ONE,
                scrubbed: crate::scrub::Scrubbed::default(),
                looping: None,
                loop_prev: None,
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
    /// to the sequence), playing if it played. When the run under the
    /// playhead is one of the last sequence's (the same media at the same
    /// offset from the same time, at the same rate), it plays on with no
    /// seek, and a player waiting at the next run's first frame keeps
    /// waiting if that run is one of the last sequence's too; otherwise
    /// it is a seek to the playhead. The sound starts again from the
    /// playhead only if it changed within a couple of seconds of it.
    /// Files a player has open stay open.
    ///
    /// Every media a clip of it shows or sounds needs an open:
    /// `media_missing` otherwise, `sequence_empty` for a sequence with no
    /// frames, and `sequence_invalid` for times that overflow. On any of
    /// these, nothing plays or shows (the last sequence is dropped, and
    /// [`present`](Self::present) returns `None`) until a sequence is
    /// given that can. Never waits.
    pub fn set_sequence(&self, sequence: &Sequence, now: Instant) -> Result<(), PlayerError> {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return Err(PlayerError::new("busy", "the sequence player is in use"));
        };
        let ui = &mut *ui;
        let planned = SequencePlan::new(sequence, None, &|_| None)
            .map_err(|e| plan_error(&e))
            .and_then(|plan| {
                let shown = plan.segments().iter().filter_map(|s| s.shot.media());
                let sounded = heard(sequence).map(|c| c.media);
                if let Some(m) = shown.chain(sounded).find(|m| !ui.opens.contains_key(m)) {
                    return Err(PlayerError::new(
                        "media_missing",
                        format!("media {} has no file to open", m.0),
                    ));
                }
                let runs =
                    runs(&plan).map_err(|e| PlayerError::new("sequence_invalid", e.to_string()))?;
                Ok((plan, runs))
            });
        let (plan, runs) = match planned {
            Ok(p) => p,
            Err(e) => {
                self.clear(ui, now);
                return Err(e);
            }
        };
        let was = if ui.plan.is_some() {
            self.master.time_at(now)
        } else {
            plan.span().start
        };
        let t = Self::held(&plan, was);
        let n = plan.frame_at(t);
        let run = run_of(&runs, n);
        let mix = Self::mix_plan(sequence, &plan, &ui.opens);
        let sound_changed = ui.mix.as_ref().is_none_or(|old| {
            let to = plus(t, SOUND_AHEAD);
            sound_over(old, t, to) != sound_over(&mix, t, to)
        });
        if let Some(audio) = &self.audio {
            audio.plan(mix.clone());
        }
        // A run of the new plan that is one of the old: the same shot
        // from the same time.
        let key = |plan: &SequencePlan, r: &Run| (r.shot, plan.sequence_time(r.first).ok());
        let same = |r: usize| -> Option<usize> {
            let old = ui.plan.as_ref().filter(|old| old.rate() == plan.rate())?;
            let k = key(old, ui.runs.get(r)?);
            runs.iter().position(|nr| key(&plan, nr) == k)
        };
        let keep = t == was
            && same(ui.cur) == Some(run)
            && match runs.get(run).map(|r| r.shot) {
                Some(RunShot::Clip { media, .. }) if !ui.offline.contains(&media) => {
                    ui.active.is_some_and(|a| ui.sides[a].run == Some(ui.cur))
                }
                _ => ui.active.is_none(),
            };
        let remapped = ui.sides.map(|s| s.run.and_then(same));
        ui.at_end = ui.at_end && keep && n + 1 == plan.count();
        ui.plan = Some(plan);
        ui.runs = runs;
        ui.mix = Some(mix);
        if keep {
            for (s, r) in ui.sides.iter_mut().zip(remapped) {
                s.run = r;
            }
            ui.cur = run;
        } else {
            for s in &mut ui.sides {
                s.run = None;
            }
            ui.aim = Some(n);
            self.go_to(ui, run, t, SeekMode::Exact, now);
        }
        if sound_changed {
            self.master.restart(now);
        }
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

    /// Replace the opens: for media added to the project, or files found
    /// again. Files open stay open; media offline are tried again, the
    /// one under the playhead by a seek there now. Never waits.
    pub fn set_opens(&self, opens: BTreeMap<MediaId, MediaOpen>, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        let ui = &mut *ui;
        ui.opens = opens;
        let here = match ui.shot(ui.cur) {
            Some(RunShot::Clip { media, .. }) => ui.offline.contains(&media),
            _ => false,
        };
        ui.offline.clear();
        if here {
            let t = self.master.time_at(now);
            self.go_to(ui, ui.cur, t, SeekMode::Exact, now);
        }
    }

    /// Drop the sequence and close both players' files, as an error of
    /// [`set_sequence`](Self::set_sequence) drops it, but with the files
    /// let go too: nothing plays or shows, and no slot or decoder is held,
    /// until a sequence is given again, whose files then open afresh. For
    /// the window, which goes back to one file's player when a project
    /// becomes one clip again (M5.5). The players' events so far are kept
    /// for [`events`](Self::events). Never waits.
    pub fn close_at(&self, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        let ui = &mut *ui;
        self.clear(ui, now);
        for s in 0..2 {
            self.take_events(ui, s);
            self.players[s].close();
            ui.sides[s] = Side::default();
        }
        ui.offline.clear();
        ui.mix = None;
        self.rate_with(ui, Rational::ONE, now);
    }

    /// Play at `rate` from now on: one of
    /// [`RATES`](spherecut_core::clock::RATES), negative backwards (see
    /// the module docs), playing or paused as before. False, changing
    /// nothing, for a rate not listed. Seeks and steps keep it; a
    /// [`close_at`](Self::close_at) sets it back to 1. Never waits.
    pub fn set_rate_at(&self, rate: Rational, now: Instant) -> bool {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return false;
        };
        is_rate(rate) && self.rate_with(&mut ui, rate, now)
    }

    /// [`set_rate_at`](Self::set_rate_at) now.
    pub fn set_rate(&self, rate: Rational) -> bool {
        self.set_rate_at(rate, Instant::now())
    }

    /// The rate it plays at: 1 while the state is in use. Never waits.
    pub fn rate(&self) -> Rational {
        self.ui.try_borrow().map_or(Rational::ONE, |ui| ui.rate)
    }

    /// Whether playback is wanted, as of the last call that changed it:
    /// false while the state is in use. Never waits.
    pub fn want_play(&self) -> bool {
        self.ui.try_borrow().is_ok_and(|ui| ui.want_play)
    }

    fn rate_with(&self, ui: &mut SeqUi, rate: Rational, now: Instant) -> bool {
        if ui.rate == rate {
            return true;
        }
        if !self.master.set_rate(rate, now) {
            return false;
        }
        let turned = ui.rate.is_positive() != rate.is_positive();
        ui.rate = rate;
        ui.ahead = None;
        if !rate.is_positive() {
            ui.at_end = false;
        }
        for p in &self.players {
            p.follow_rate(rate);
        }
        // Playing on at another rate: a grain asked before plays no more.
        if ui.want_play
            && let Some(o) = &ui.output
        {
            o.drop_grains();
        }
        // The other player waits for the run the new direction reaches.
        if turned {
            for (i, side) in ui.sides.iter_mut().enumerate() {
                if ui.active != Some(i) {
                    side.run = None;
                }
            }
        }
        true
    }

    /// `t` held to the plan's frames: its start to its last frame's time.
    fn held(plan: &SequencePlan, t: Time) -> Time {
        let last = plan
            .sequence_time(plan.count() - 1)
            .unwrap_or(plan.span().start);
        t.max(plan.span().start).min(last)
    }

    /// Nothing to play: both players detached and paused, and no sound.
    fn clear(&self, ui: &mut SeqUi, now: Instant) {
        self.detach_active(ui, now);
        self.master.pause(now);
        ui.plan = None;
        ui.runs.clear();
        ui.cur = 0;
        ui.want_play = false;
        ui.at_end = false;
        ui.aim = None;
        ui.loose = false;
        ui.out = None;
        ui.shown_frame = None;
        ui.shown_clip = None;
        for s in &mut ui.sides {
            s.run = None;
        }
        let silence = MixPlan {
            clips: Vec::new(),
            end: Time::ZERO,
        };
        if let Some(audio) = &self.audio {
            audio.plan(silence.clone());
        }
        ui.mix = Some(silence);
        self.master.restart(now);
    }

    /// The side showing the run under the playhead hands the sequence's
    /// clock back: detached at the time it was last given, so that it
    /// keeps its frame, and paused. It no longer holds its run: it is
    /// somewhere in it, not at its first frame.
    fn detach_active(&self, ui: &mut SeqUi, now: Instant) {
        if let Some(a) = ui.active.take() {
            let own = ui.sides[a]
                .last_pick
                .unwrap_or_else(|| self.clocks[a].time_at(now));
            self.clocks[a].detach(own);
            self.players[a].pause_at(now);
            ui.sides[a].run = None;
        }
    }

    /// Side `s`'s player's events so far, said of the media it has open.
    fn take_events(&self, ui: &mut SeqUi, s: usize) {
        let media = ui.sides[s].media;
        ui.events.extend(
            self.players[s]
                .events()
                .into_iter()
                .map(|event| SequenceEvent::Player {
                    side: s,
                    media,
                    event,
                }),
        );
    }

    /// Open `media`'s file in side `s`, detached, at the frame shown at
    /// `at` in the media: an open lands there as a seek would.
    fn open_side(&self, ui: &mut SeqUi, s: usize, media: MediaId, at: Time) {
        let Some(open) = ui.opens.get(&media) else {
            return;
        };
        let path = open.path.clone();
        let (streams, lock) = match &open.how {
            OpenHow::Plain => (vec![None], None),
            OpenHow::Streams(streams) => (streams.clone(), None),
            OpenHow::Locked { streams, lock } => (streams.map(Some).to_vec(), Some(*lock)),
        };
        // The events of the file it had open are that file's.
        self.take_events(ui, s);
        self.clocks[s].detach(at);
        self.players[s].open_at(path, streams, lock, at);
        ui.sides[s] = Side {
            media: Some(media),
            ..Side::default()
        };
    }

    /// The side to show `run` of `media` in: one waiting at its first
    /// frame already, else the active side if it has the file open, else
    /// one that has it, else one that is not active.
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

    /// Show run `run` from sequence time `t`, found as `mode` finds it
    /// (exactly while playback is wanted): a seek. A gap, or an offline
    /// clip, shows at once on the sequence's own clock; a clip's run
    /// seeks the side it goes to, which holds the sequence's clock at `t`
    /// until it lands, and plays on then if playback is wanted.
    fn go_to(&self, ui: &mut SeqUi, run: usize, t: Time, mode: SeekMode, now: Instant) {
        ui.loop_prev = None;
        let Some(shot) = ui.shot(run) else {
            return;
        };
        ui.cur = run;
        ui.loose = false;
        let playable = ui.playable(run);
        match shot {
            RunShot::Clip { media, offset } if playable => {
                let mode = if ui.want_play { SeekMode::Exact } else { mode };
                let s = Self::side_for(ui, run, media);
                if ui.active != Some(s) {
                    self.detach_active(ui, now);
                }
                let at = plus(t, offset);
                if ui.sides[s].media == Some(media) {
                    self.clocks[s].attach(offset);
                    self.players[s].seek_at(at, mode, now);
                    ui.loose = mode == SeekMode::Keyframe;
                } else {
                    // The open holds the sequence's clock at `t`, as the
                    // seek does, until it lands.
                    self.open_side(ui, s, media, at);
                    self.clocks[s].attach(offset);
                    self.master.pause(now);
                    self.master.set(t, now);
                }
                ui.active = Some(s);
                if ui.sides[s].run != Some(run) {
                    ui.sides[s].short = false;
                }
                ui.sides[s].run = Some(run);
                ui.sides[s].last_pick = None;
                if ui.want_play {
                    self.players[s].play_at(now);
                }
            }
            _ => {
                self.detach_active(ui, now);
                self.master.pause(now);
                self.master.set(t, now);
                if ui.want_play {
                    self.master.play(now);
                }
            }
        }
    }

    /// Playing across the loop's end (backwards, its start) since the
    /// last present: the playhead goes to its start (backwards, its last
    /// frame) and plays on. The time to present then.
    fn round_the_loop(&self, ui: &mut SeqUi, t: Time, back: bool, now: Instant) -> Option<Time> {
        if !self.master.is_running() {
            // Stopped or held, the time it will play from: a play from
            // just before the end crosses it even if its first present
            // comes late.
            ui.loop_prev = Some(t);
            return None;
        }
        let prev = ui.loop_prev.replace(t)?;
        let (a, b) = ui.looping?;
        let plan = ui.plan.as_ref()?;
        let to = if !back && prev < b && t >= b {
            a
        } else if back && prev >= a && t < a {
            let last = plan.frame_at(b).saturating_sub(1);
            plan.sequence_time(last).ok()?
        } else {
            return None;
        };
        let to = Self::held(plan, to);
        let n = plan.frame_at(to);
        let run = run_of(&ui.runs, n);
        ui.at_end = false;
        ui.aim = Some(n);
        self.go_to(ui, run, to, SeekMode::Exact, now);
        Some(to)
    }

    /// Loop over `span`, `[start, end)` of the sequence's time, or not
    /// (`None`); a span that holds no frame is none. Never waits.
    pub fn set_loop(&self, span: Option<(Time, Time)>) {
        if let Ok(mut ui) = self.ui.try_borrow_mut() {
            let span = span.filter(|(a, b)| b > a);
            if ui.looping != span {
                ui.looping = span;
                ui.loop_prev = None;
            }
        }
    }

    /// The playhead moved, playing, into run `run`: the side waiting at
    /// its first frame (playing backwards, its last) takes the sequence's
    /// clock, at once if it has landed, else holding the clock there
    /// until it does; with none, the run is seeked to. A gap or an
    /// offline clip plays on the sequence's own clock.
    fn cross(&self, ui: &mut SeqUi, run: usize, now: Instant) {
        let Some(from) = ui.entry(run) else {
            return;
        };
        let offset = match ui.shot(run) {
            Some(RunShot::Clip { offset, .. }) if ui.playable(run) => offset,
            _ => {
                self.detach_active(ui, now);
                ui.cur = run;
                return;
            }
        };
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

    /// The first run after the one under the playhead that shows a clip
    /// whose file can open; playing backwards, the first before it.
    fn next_clip_run(ui: &SeqUi) -> Option<usize> {
        if ui.backwards() {
            (0..ui.cur).rev().find(|&r| ui.playable(r))
        } else {
            (ui.cur + 1..ui.runs.len()).find(|&r| ui.playable(r))
        }
    }

    /// Seek a side that is not active to the first frame of the next run
    /// that shows a clip (playing backwards, the last frame of the run
    /// before), opening its file if the side hasn't it open, once the
    /// active side has landed: the player that finished goes on to the
    /// run after the next.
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
        let (Some(RunShot::Clip { media, offset }), Some(from)) = (ui.shot(next), ui.entry(next))
        else {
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
        ui.sides[s].short = false;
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
        // The A/V offset keeps the picture to the sound, which plays at 1
        // alone.
        if ui.rate != Rational::ONE {
            return ahead;
        }
        let offset =
            Time(Rational::new(i64::from(ui.config.av_offset_ms), 1000).unwrap_or(Rational::ZERO));
        plus(ahead, offset)
    }

    /// Playback reached the end: paused on the last frame, the last run's
    /// (sought to, if the run under the playhead was another: one shorter
    /// than a UI frame).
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
        if let Some(run) = ui.run_at(last)
            && run != ui.cur
        {
            ui.aim = ui.plan.as_ref().map(|p| p.frame_at(last));
            self.go_to(ui, run, last, SeekMode::Exact, now);
        }
    }

    /// Playing backwards reached the start: paused on the first frame.
    fn stop_at_start(&self, ui: &mut SeqUi, start: Time, now: Instant) {
        if let Some(a) = ui.active {
            self.players[a].pause_at(now);
        }
        self.master.pause(now);
        self.master.set(start, now);
        ui.want_play = false;
        ui.ahead = None;
        ui.events.push(SequenceEvent::Ended);
        if let Some(run) = ui.run_at(start)
            && run != ui.cur
        {
            ui.aim = Some(0);
            self.go_to(ui, run, start, SeekMode::Exact, now);
        }
    }

    /// The clip whose frames side `i` shows in `p`, and their media time
    /// and sequence frame: the first sequence frame of the side's run
    /// that shows them, held to the run, so that a frame that starts
    /// before the run (of a file slower than the sequence, or a keyframe
    /// seek's landing) is the run's first clip's.
    fn clip_of(ui: &SeqUi, i: usize, p: &Presented) -> Option<(ClipId, MediaId, Time, u64)> {
        let plan = ui.plan.as_ref()?;
        let run = ui.sides[i].shown?;
        let time = p.frames.first()?.frame.time;
        let t = minus(time, run.offset);
        let mut n = plan.frame_at(t);
        if plan.sequence_time(n).is_ok_and(|s| s < t) && n + 1 < plan.count() {
            n += 1;
        }
        let n = n.clamp(run.first, run.end.saturating_sub(1).max(run.first));
        match plan.shot(n)? {
            Shot::Clip { clip, media, .. } if media == run.media => Some((clip, media, time, n)),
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

    /// A side whose file can't open takes its media offline: its clips
    /// play as offline ones from now on, on the sequence's clock, playing
    /// if playback is wanted (the failed player may have paused it).
    fn find_offline(&self, ui: &mut SeqUi, now: Instant) {
        for i in 0..2 {
            let Some(media) = ui.sides[i].media else {
                continue;
            };
            if !self.players[i].failed() {
                continue;
            }
            self.take_events(ui, i);
            if ui.offline.insert(media) {
                ui.events.push(SequenceEvent::Offline { media });
            }
            if ui.active == Some(i) {
                self.detach_active(ui, now);
                ui.loose = false;
                if ui.want_play {
                    self.master.play(now);
                }
            }
            ui.sides[i] = Side::default();
        }
    }

    /// The time the active side `a` is given for sequence frame `n` at
    /// `frame_time`: held to its file's last frame when the file ends
    /// before the run does ([`SequenceEvent::ClipShort`], once a run).
    fn pick_for(&self, ui: &mut SeqUi, a: usize, n: u64, frame_time: Time) -> Time {
        let pick = plus(frame_time, self.clocks[a].offset().unwrap_or(Time::ZERO));
        let (pick, short) = held_pick(&self.players[a], pick);
        if short
            && !ui.sides[a].short
            && let Some(Shot::Clip { clip, media, .. }) = ui.plan.as_ref().and_then(|p| p.shot(n))
        {
            ui.sides[a].short = true;
            ui.events.push(SequenceEvent::ClipShort { clip, media });
        }
        pick
    }

    /// The frames to draw now, picked for the sequence's time when they
    /// will be on screen: `now` plus one UI frame. Call it once a UI
    /// frame. `None` before there is anything to show, after a sequence
    /// that can't play, and mid-sequence while nothing shown can stand
    /// for the frame under the playhead (a file just opened with no frame
    /// up yet, and nothing shown before it): the viewer keeps what it drew
    /// last. Never waits.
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
        let back = ui.backwards();
        if let Some(to) = self.round_the_loop(ui, t, back, now) {
            t = to;
        }
        if self.master.is_running() && !back && t >= end {
            self.end(ui, last, now);
            t = last;
        }
        if self.master.is_running() && back && t < start {
            self.stop_at_start(ui, start, now);
            t = start;
        }
        let t = t.max(start);
        let n = ui.plan.as_ref()?.frame_at(t);
        let run = run_of(&ui.runs, n);
        // Playing on into a later run is a cut, and playing backwards into
        // an earlier one. A frame outside the run otherwise (a keyframe
        // seek's landing) is put right below.
        let onto = if back { run < ui.cur } else { run > ui.cur };
        let (t, n) = if onto && self.master.is_running() {
            self.cross(ui, run, now);
            if self.master.is_running() {
                (t, n)
            } else {
                // Held at the cut.
                let t = self.master.time_at(now);
                (t, ui.plan.as_ref()?.frame_at(t))
            }
        } else {
            (t, n)
        };
        let n = match ui.runs.get(ui.cur) {
            Some(r) if ui.active.is_some() => n.clamp(r.first, r.end.saturating_sub(1)),
            _ => n,
        };
        let frame_time = ui.plan.as_ref()?.sequence_time(n).ok()?;
        let mut presented: [Option<Presented>; 2] = [None, None];
        for (i, out) in presented.iter_mut().enumerate() {
            *out = if ui.active == Some(i) {
                let pick = self.pick_for(ui, i, n, frame_time);
                ui.sides[i].last_pick = Some(pick);
                self.players[i].present_for(now, pick)
            } else {
                self.players[i].present(now)
            };
            if let Some(r) = ui.sides[i].run
                && self.players[i].landed()
                && let Some(run) = ui.runs.get(r)
                && let RunShot::Clip { media, offset } = run.shot
            {
                ui.sides[i].shown = Some(ShownRun {
                    media,
                    offset,
                    first: run.first,
                    end: run.end,
                });
            }
        }
        self.find_offline(ui, now);
        // A keyframe seek that landed outside the run under the playhead
        // is sought again, exactly, at the frame asked for.
        if ui.loose
            && let Some(a) = ui.active
            && self.players[a].landed()
        {
            ui.loose = false;
            let cur = ui.cur;
            if ui.run_at(self.master.time_at(now)) != Some(cur)
                && let Some(r) = ui.runs.get(cur)
            {
                let k = ui
                    .aim
                    .filter(|k| (r.first..r.end).contains(k))
                    .unwrap_or(r.first);
                if let Some(at) = ui.plan.as_ref().and_then(|p| p.sequence_time(k).ok()) {
                    ui.aim = Some(k);
                    self.go_to(ui, cur, at, SeekMode::Exact, now);
                }
            }
        }
        if ui.active.is_none_or(|a| self.players[a].landed()) {
            ui.aim = None;
        }
        self.prepare(ui, now);
        let (out, shown, k, clip) = self.choose(ui, &mut presented, n)?;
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

    /// What to show for frame `n`: black for a gap or an offline clip;
    /// the active side's frames once it has landed, or while it was the
    /// one shown; else what was shown before stays up.
    fn choose(&self, ui: &SeqUi, presented: &mut [Option<Presented>; 2], n: u64) -> Option<Choice> {
        let offline = |ui: &SeqUi| -> Option<Choice> {
            match ui.plan.as_ref()?.shot(n)? {
                Shot::Clip { clip, media, .. } if ui.offline.contains(&media) => Some((
                    Out::Offline(clip),
                    SequenceShown::Offline { clip, media },
                    n,
                    Some(clip),
                )),
                _ => None,
            }
        };
        match ui.shot(ui.cur)? {
            RunShot::Gap => return Some((Out::Gap, SequenceShown::Gap, n, None)),
            RunShot::Clip { media, .. } if ui.offline.contains(&media) => return offline(ui),
            RunShot::Clip { .. } => {}
        }
        let mut pick = |i: usize| -> Option<Choice> {
            let p = presented[i].take()?;
            let (clip, media, time, k) = Self::clip_of(ui, i, &p)?;
            let shown = SequenceShown::Clip {
                side: i,
                clip,
                media,
                time,
                presented: p,
            };
            Some((Out::Side(i, time), shown, k, Some(clip)))
        };
        let active = ui.active.filter(|&a| {
            self.players[a].landed() || matches!(ui.out, Some(Out::Side(j, _)) if j == a)
        });
        if let Some(c) = active.and_then(&mut pick) {
            return Some(c);
        }
        match ui.out {
            Some(Out::Gap) => Some((Out::Gap, SequenceShown::Gap, n, None)),
            Some(Out::Offline(_)) => offline(ui),
            Some(Out::Side(j, _)) => pick(j),
            None => None,
        }
    }

    /// Play, from the start when at the end. A seek or a cut on its way
    /// plays once it lands (a keyframe seek is sought again exactly).
    /// Never waits.
    pub fn play_at(&self, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        let ui = &mut *ui;
        let Some(start) = ui.plan.as_ref().map(|p| p.span().start) else {
            return;
        };
        ui.want_play = true;
        // A scrub grain asked just before plays no more: off 1 the
        // output's clock stays paused, where it plays grains.
        if let Some(o) = &ui.output {
            o.drop_grains();
        }
        let back = ui.backwards();
        if ui.at_end && !back {
            ui.at_end = false;
            ui.aim = Some(0);
            self.go_to(ui, 0, start, SeekMode::Exact, now);
            return;
        }
        ui.at_end = false;
        match ui.active {
            Some(a) if !back && self.players[a].at_end() => {
                let t = self.master.time_at(now);
                self.go_to(ui, ui.cur, t, SeekMode::Exact, now);
            }
            Some(a) if ui.loose && !self.players[a].landed() => {
                let t = ui
                    .aim
                    .and_then(|k| ui.plan.as_ref()?.sequence_time(k).ok())
                    .unwrap_or_else(|| self.master.time_at(now));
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
    /// is up (found exactly). A keyframe seek (for scrubbing, paused)
    /// whose keyframe is outside the clip's run is sought again exactly.
    /// Never waits.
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
        // A keyframe seek is a scrub's: its sound is heard.
        if mode == SeekMode::Keyframe {
            ui.grain(t, now);
        }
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
        ui.grain(t, now);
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
            audio: ui
                .as_ref()
                .and_then(|u| u.output.as_ref())
                .map(|o| o.stats()),
            fresh: fresh && ui.is_some(),
            rate: ui.as_ref().map_or(Rational::ONE, |u| u.rate),
            behind: ui
                .as_ref()
                .and_then(|u| u.active)
                .is_some_and(|a| players[a].behind),
            players,
        }
    }

    /// What happened since the last call, oldest first: the sequence's
    /// own, and each player's said of the media whose file it had open
    /// (a player's events are taken as it opens another file, so an
    /// event is said of the file that raised it, but for one that file's
    /// threads raise after the next open).
    pub fn events(&self) -> Vec<SequenceEvent> {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return Vec::new();
        };
        for s in 0..2 {
            self.take_events(&mut ui, s);
        }
        std::mem::take(&mut ui.events)
    }

    /// The two players, A and B, for the tests' numbers. Opening,
    /// playing, seeking or presenting either behind the sequence's back
    /// breaks its hold on them: read them only.
    #[doc(hidden)]
    pub fn players(&self) -> [&Player; 2] {
        [&self.players[0], &self.players[1]]
    }

    /// Whether every side has landed on what it was seeked to, the
    /// active one on the run under the playhead and the other on the
    /// next run that shows a clip (unless
    /// [`prepare_at_the_cut`](Self::prepare_at_the_cut) says not to),
    /// and none of their files has failed unseen: for the tests, which
    /// wait for it before a cut. Never waits.
    #[doc(hidden)]
    pub fn settled(&self) -> bool {
        let Ok(ui) = self.ui.try_borrow() else {
            return false;
        };
        if ui.plan.is_none() {
            return true;
        }
        let landed = (0..2).all(|i| {
            ui.sides[i].run.is_none() || (self.players[i].landed() && !self.players[i].failed())
        });
        let on_cur =
            !ui.playable(ui.cur) || ui.active.is_some_and(|a| ui.sides[a].run == Some(ui.cur));
        let next = ui.prepare_at_the_cut
            || Self::next_clip_run(&ui).is_none_or(|r| ui.sides.iter().any(|s| s.run == Some(r)));
        landed && on_cur && next
    }

    /// Whether the frame the sequence shows at `t` is in a slot of the
    /// side seeked to its run (always, in a gap or an offline clip): for
    /// the tests, which wait for it before moving the clock there. Never
    /// waits.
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
        let Some(RunShot::Clip { offset, .. }) = ui.shot(run).filter(|_| ui.playable(run)) else {
            return true;
        };
        let Ok(at) = plan.sequence_time(n) else {
            return false;
        };
        (0..2).any(|i| {
            ui.sides[i].run == Some(run) && {
                let (pick, _) = held_pick(&self.players[i], plus(at, offset));
                self.players[i].has_frame(pick)
            }
        })
    }

    /// Whether the sound's output has `ahead` of sound queued from the
    /// clock's time (or the sound ends first): for the tests. Never
    /// waits.
    #[doc(hidden)]
    pub fn sound_queued(&self, ahead: Duration) -> bool {
        self.ui
            .try_borrow()
            .is_ok_and(|ui| ui.output.as_ref().is_some_and(|o| o.ready(ahead)))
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
