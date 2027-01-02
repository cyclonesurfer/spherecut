//! The engine's face (M1 plan sections 8.2, 8.4 and 8.5, DECISIONS D34):
//! [`Player`], which the GUI's viewer drives from its UI thread, and the
//! Tier 2 benchmarks and M2's export drive headless.
//!
//! **Never blocks.** Every method but [`Player::join`] is for the UI
//! thread and returns at once: commands go to the threads on unbounded
//! channels, and what the threads report is read with `try_lock` and
//! atomics. A lock that is taken costs a frame's freshness, never a wait:
//! the presenter shows the frame on screen one refresh longer, and the
//! snapshot is the copy from before.
//!
//! **The presenter** ([`Player::present`]), once a UI frame, picks each
//! stream's slot for the clock's time when the frame will be on screen
//! (the time now plus one UI frame, plus the A/V offset while playing):
//! the Ready slot with the latest time at or before it, which suits
//! variable frame rates. After a seek or a step it keeps the frame on
//! screen until every stream's request has landed and its frame is
//! Ready, then shows them together, sets the clock to the time and, if
//! playback is wanted, starts it once each stream has the frames after
//! its own Ready too ([`PREROLL_FRAMES`]) and the audio, once there is
//! some, holds [`PREROLL_AUDIO`]. Showing every stream's new frame
//! together while the old ones stay up takes two slots a stream; with
//! fewer live (a small setting, or slots out of memory), each stream's
//! new frame goes up as soon as it is Ready, which gives its old slot
//! back for the next stream's.
//! A locked pair ([`Player::open_locked`], M3 plan section 9) shows only
//! as a pair: at the clock's time, the newest time both lenses hold at
//! or before it ([`pick_pair`]); after a seek or a step, both landings
//! together once they are at one time; both slots or neither
//! ([`show_pair_over`]), never a lens's frame as it arrives, and the
//! pair on screen stays up until another can go up whole.
//! It counts what the overlay shows: UI frame times and hitches (an
//! interval over 1.5 times the median of the last ones), frames shown,
//! the frames passed over while playing (by run places, else by the time
//! between), as skipped up to the presents' cadence, the frames a
//! display slower than the clip passes over, and as dropped beyond it
//! (once a pair for a locked pair, once a stream otherwise), the interval
//! between frames shown, the A/V offset, the presents at which the
//! streams shown are at different clip times (`unpaired_presents`,
//! locked or not), and how far the running clock is past the end of a
//! locked pair on screen (`pair_wait`).
//!
//! **Rates** (M5.7, D124): [`Player::set_rate`] plays fast (2, 4 and 8),
//! slowly (½ and ¼) and backwards at each, as the clock does
//! ([`spherecut_core::clock::RATES`]). Fast, the decoder catches up as
//! it does at 1 when it falls behind, and the frames a present passes
//! over for the rate alone count as skipped, not dropped. Backwards, the
//! workers decode the stretches before the playhead and the upload
//! thread uploads the frames before the one shown; the presenter shows
//! the frame holding the clock's time, or while that one is not made
//! yet the nearest after it (never one before it, which the clock has
//! not come back to), and says when the frame on screen is more than a
//! frame after the clock ([`PlayerSnapshot::behind`]): reverse plays at
//! what the decoder reaches. It stops at the stream's start, and at a
//! span's start when it crosses it, where a looping span goes on from
//! its last frame. A file with sound is muted at every
//! rate but 1 (its clock paused, the video on the player's own clock at
//! the rate), and at 1 again its sound starts from the time reached.
//!
//! **Steps** of one frame either way are instant when the slots hold the
//! frame next to the one shown in its run (which the upload thread sees
//! to while paused): it is shown at once, so a second step before the
//! next present goes on from it. Other steps go to the workers, which
//! follow the cache's run links. A step made while a seek or step is on
//! its way goes on from where that lands: its frames add to a step's,
//! and a seek's time is its frame.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use spherecut_core::clock::is_rate;
use spherecut_core::{Clock, Rational, StopSource, StopToken, Time, may_block};
use spherecut_media::MediaError;
use spherecut_media::backend::{
    DecoderEvent, Exactness, FallbackReason, HwKind, MediaBackend, SeekMode, VideoStreamInfo,
};
use spherecut_media::hw::GpuIds;
use spherecut_render::vkshare::SharedVideo;
use spherecut_render::{Gpu, GpuFrame, RenderError};
use thiserror::Error;

use crate::audio::{AudioOutput, AudioOutputFactory, PREROLL_AUDIO, PREROLL_LIMIT};
use crate::budget::{AUTO_MIN, AutoBudget, CacheBudget, read_auto_budget};
use crate::cache::{CacheStats, FrameCache};
use crate::decoder::{DecoderPreference, HwPromise, HwSupport};
use crate::lock::{
    LockSnapshot, LockSpec, LockStatus, LockTest, ends_after, pick_pair, pick_pair_back,
    shortest_duration, show_pair_over,
};
use crate::perf::{Counter, MemoryStats, PerfSnapshot, PerfStats, Stage};
use crate::shared::{
    BudgetStatus, Command, Place, Repaint, Request, Shared, Status, StreamStatus, Want, av_offset,
    frames_between, ms, spawn_into, time_of,
};
use crate::slots::{DEFAULT_SLOTS, SlotFrame, SlotRing, SlotState, SlotStats, SlotView};
use crate::upload::{UploadCommand, UploadThread};
use crate::worker::OpenJob;

/// Why something can't open, decode or show, with the stable code of the
/// CLI's JSON contract (DECISIONS D27) where it has one.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{message}")]
pub struct PlayerError {
    pub code: &'static str,
    pub message: String,
}

impl PlayerError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        PlayerError {
            code,
            message: message.into(),
        }
    }
}

impl From<&MediaError> for PlayerError {
    fn from(e: &MediaError) -> Self {
        PlayerError::new(e.code(), e.to_string())
    }
}

impl From<&RenderError> for PlayerError {
    fn from(e: &RenderError) -> Self {
        PlayerError::new(e.code(), e.to_string())
    }
}

/// What happened, for the GUI's notices and logs, oldest first from
/// [`Player::events`]. Streams are numbered by their place in what was
/// opened.
#[derive(Debug, Clone)]
pub enum PlayerEvent {
    Opened {
        stream: usize,
        info: Box<VideoStreamInfo>,
    },
    OpenFailed {
        stream: usize,
        error: PlayerError,
    },
    /// Hardware decoding went on in software (D14's notice).
    FellBack {
        stream: usize,
        from: HwKind,
        reason: FallbackReason,
    },
    /// What else a decoder said: damage, a layout change, a conversion.
    Decoder {
        stream: usize,
        event: DecoderEvent,
    },
    DecodeFailed {
        stream: usize,
        error: PlayerError,
    },
    /// A stream's decoder reached its end.
    StreamEnded {
        stream: usize,
    },
    /// Playback reached the end, and paused there.
    Ended,
    /// The file's audio can't be played; video plays on its own clock.
    AudioFailed {
        error: PlayerError,
    },
    /// The file's audio plays on this output (on the null output, with
    /// no device: "No audio output device: playing silently").
    AudioOpened {
        output: Option<Box<spherecut_audio::OutputStats>>,
    },
    /// The file has no audio: video plays on its own clock.
    NoAudio,
    /// A preroll waited [`PREROLL_LIMIT`] for the
    /// audio: video plays on the system clock until it comes.
    AudioLate,
    /// The GPU had no memory for a slot: playback goes on with one fewer
    /// (risk 11), `live` of them. With no more than the file's streams, a
    /// seek or a step never lands (D34): the viewer takes that as the
    /// GPU failing.
    SlotDropped {
        slot: usize,
        error: PlayerError,
        live: usize,
    },
    /// A frame can't be uploaded; it isn't tried again.
    UploadFailed {
        stream: usize,
        time: Time,
        error: PlayerError,
    },
    /// The GPU device failed: nothing more is uploaded.
    GpuFailed {
        error: PlayerError,
    },
    /// The cache's budget holds fewer than [`crate::MIN_FRAMES`] frames
    /// of the source; it plays on.
    CacheTooSmall {
        budget: u64,
        frame_bytes: u64,
    },
    /// A pair opened with [`Player::open_locked`] isn't locked, by the
    /// [`field`](crate::lock::field) that differs between its lenses
    /// (`"timing"` for a track with no tables, `"open"` for a member that
    /// couldn't open), or unlocked (`"slots"`, the GPU's memory below two
    /// live slots a member): its streams show unlocked, as raw lenses.
    LockRefused {
        field: &'static str,
    },
    /// Stream `stream` of a locked pair has `frames` fewer frames than
    /// the other, so the pair ends at its last; said once, at open.
    LensShort {
        stream: usize,
        frames: u64,
    },
}

/// The player's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerConfig {
    /// Settings, `--cache-mb` or `SPHERECUT_FRAME_CACHE_MIB`, as
    /// [`CacheBudget::choose`] picks them.
    pub cache: CacheBudget,
    /// How far ahead of the playhead to decode.
    pub ahead: Duration,
    /// GPU slots, 3 to 6. A locked pair uses 6 whatever this says
    /// ([`Player::open_locked`]).
    pub gpu_slots: u8,
    /// For the files opened after it is set.
    pub decoder: DecoderPreference,
    /// While playing, shows the frame due this much after the clock's
    /// time: video this much ahead of the audio (behind it when
    /// negative). Paused, the frame at the clock's time shows, as a
    /// frame-exact seek or step put it. The end and a span's out point
    /// are the video's time, so a positive offset ends playback (or
    /// loops the span) that much early in the audio's time, and the
    /// audio's last `av_offset_ms` before them isn't heard; a negative
    /// one plays the audio that much past them.
    pub av_offset_ms: i32,
    /// Slice 5b: which frames stay on the decoder's device and reach
    /// their slots on the GPU, instead of downloaded and uploaded. Vulkan
    /// Video frames are decoded on the renderer's own device and copied
    /// out there (path B) when that device was made shared
    /// (`Gpu::for_window_shared`), by default (D25); with
    /// [`ZeroCopy::All`], VA-API frames are exported as DMA-BUFs and
    /// imported (path A) too, when the device can import them.
    /// [`ZERO_COPY_ENV`] sets it.
    pub zero_copy: ZeroCopy,
    /// Whether a VA-API decoder waits for the pictures it has queued on
    /// its device before each download, or after each packet too: the
    /// fix for the copy path's stall on AMD (D79). It waits for its own
    /// pictures only, so another decoder on the device (a locked pair's
    /// other lens) may still have pictures queued. Its default is what
    /// [`VAAPI_DRAIN_ENV`] says, read when the config is made, so that the
    /// window and the headless benchmarks both honour it; unset, it is
    /// [`VaapiDrain::Download`], the working choice until Pat picks one.
    /// Software and Vulkan decoders never drain. On path A a frame that
    /// is exported is not drained unless it is [`VaapiDrain::Picture`],
    /// but a frame path A fails to export, and so downloads, is.
    pub vaapi_drain: VaapiDrain,
}

/// `SPHERECUT_ZERO_COPY` sets [`PlayerConfig::zero_copy`]; media has
/// them, for doctor to say so too.
pub use spherecut_media::backend::{ZERO_COPY_ENV, ZeroCopy, zero_copy_from_env};

/// `SPHERECUT_VAAPI_DRAIN` sets [`PlayerConfig::vaapi_drain`]'s default;
/// media has them, where the decoders drain.
pub use spherecut_media::backend::{VAAPI_DRAIN_ENV, VaapiDrain, vaapi_drain_from_env};

/// The frames exported from a VA-API decoder each stream's cache holds
/// at most: its pool's spare surfaces less 8 for the frames on their way
/// (the decoder's next, the upload thread's, those the GPU still reads).
pub const SURFACE_CAP: usize = spherecut_media::backend::ZERO_COPY_SURFACES as usize - 8;

impl Default for PlayerConfig {
    fn default() -> Self {
        PlayerConfig {
            cache: CacheBudget::Auto,
            ahead: Duration::from_secs(1),
            gpu_slots: DEFAULT_SLOTS,
            decoder: DecoderPreference::Auto,
            av_offset_ms: 0,
            zero_copy: ZeroCopy::default(),
            vaapi_drain: vaapi_drain_from_env(|k| std::env::var(k).ok()),
        }
    }
}

/// What a player is made of.
pub struct PlayerParts {
    pub backend: Arc<dyn MediaBackend>,
    /// The device frames are uploaded to and drawn with.
    pub gpu: Gpu,
    /// The clock video plays on when a file has no audio: a
    /// `SystemClock`, or a `ManualClock` in tests and M2's export.
    pub clock: Arc<dyn Clock>,
    /// Opens a file's audio, whose clock video then follows (slice 6).
    pub audio: Option<Arc<dyn AudioOutputFactory>>,
    pub repaint: Option<Repaint>,
    /// Doctor's decode checks, if the GUI ran them already; otherwise the
    /// first open that needs them runs them, on its own thread.
    pub hw: Option<HwSupport>,
    /// The checks the GUI is running, which that open waits for instead.
    pub hw_later: Option<HwPromise>,
    /// The render node hardware decoding uses (`--render-node`), for
    /// doctor's checks; otherwise the GPU's.
    pub render_node: Option<PathBuf>,
}

impl std::fmt::Debug for PlayerParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlayerParts")
            .field("backend", &self.backend.name())
            .field("clock", &self.clock)
            .field("audio", &self.audio)
            .field("hw", &self.hw)
            .field("hw_later", &self.hw_later)
            .field("render_node", &self.render_node)
            .finish_non_exhaustive()
    }
}

impl PlayerParts {
    /// Parts with no audio, no repaint and doctor's checks left to run.
    pub fn new(backend: Arc<dyn MediaBackend>, gpu: Gpu, clock: Arc<dyn Clock>) -> Self {
        PlayerParts {
            backend,
            gpu,
            clock,
            audio: None,
            repaint: None,
            hw: None,
            hw_later: None,
            render_node: None,
        }
    }
}

/// Where playback is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlayState {
    /// Nothing opened.
    #[default]
    Empty,
    /// A file is being opened: no frame of it yet.
    Opening,
    /// A seek or step hasn't landed, or its preroll isn't done.
    Seeking,
    Paused,
    Playing,
    /// No stream can be decoded: the streams' errors say why.
    Failed,
}

/// A frame on screen.
#[derive(Debug, Clone)]
pub struct ShownFrame {
    pub stream: usize,
    pub slot: usize,
    pub frame: SlotFrame,
    /// What the viewer draws from. While a clone is held (until the paint
    /// callback that draws it is submitted), the slot isn't reused.
    pub gpu: Arc<GpuFrame>,
}

/// The part of the source playback keeps to (M2 plan section 10.3): a
/// clip's trim. Playing stops on the last frame before `end`, or with
/// `looping` goes on from `start`; a play at or past `end` starts at
/// `start`. Seeks and steps still reach the whole source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaySpan {
    pub start: Time,
    pub end: Time,
    pub looping: bool,
}

/// What [`Player::present`] picked. Drop it once it is drawn: while it
/// is held, so are its frames' slots ([`ShownFrame::gpu`]), and with two
/// streams on four slots, holding one keeps both from their next frames.
#[derive(Debug, Clone)]
pub struct Presented {
    /// Each stream's frame on screen, in stream order; a stream without
    /// one yet is left out.
    pub frames: Vec<ShownFrame>,
    /// Whether any stream's frame changed since the last call.
    pub changed: bool,
    /// The clock time the frames were picked for.
    pub time: Time,
}

/// The player's state, for the GUI and the overlay.
#[derive(Debug, Clone)]
pub struct PlayerSnapshot {
    pub state: PlayState,
    pub path: Option<PathBuf>,
    /// Bumped by every open.
    pub epoch: u64,
    /// The clock runs.
    pub playing: bool,
    /// Playback is wanted: it runs, or will once a seek lands.
    pub want_play: bool,
    pub at_end: bool,
    pub clock: Time,
    /// The frame on screen per stream.
    pub shown: Vec<Option<SlotFrame>>,
    pub streams: Vec<StreamStatus>,
    pub has_audio: bool,
    pub cache: Option<CacheStats>,
    pub budget: Option<BudgetStatus>,
    pub slots: SlotStats,
    pub perf: PerfSnapshot,
    pub gpu_error: Option<PlayerError>,
    /// Why the GPU wouldn't take a frame left on the decoder's device (zero
    /// copy, slice 5b), once it hasn't: the frames are copied from then
    /// on.
    pub import_refused: Option<String>,
    /// The process's memory and the GPU's, read once a second.
    pub memory: Option<MemoryStats>,
    /// The open's lock group, for a pair opened with
    /// [`Player::open_locked`].
    pub lock: Option<LockSnapshot>,
    /// Whether what the threads report was read now; false when its lock
    /// was taken, and it is the copy from before.
    pub fresh: bool,
    /// The rate it plays at ([`Player::set_rate`]).
    pub rate: Rational,
    /// Playing backwards, the frame on screen is more than a frame after
    /// the clock's time: the decoder hasn't reached back to it.
    pub behind: bool,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        PlayerSnapshot {
            state: PlayState::Empty,
            path: None,
            epoch: 0,
            playing: false,
            want_play: false,
            at_end: false,
            clock: Time::ZERO,
            shown: Vec::new(),
            streams: Vec::new(),
            has_audio: false,
            cache: None,
            budget: None,
            slots: SlotStats::default(),
            perf: PerfSnapshot::default(),
            gpu_error: None,
            import_refused: None,
            memory: None,
            lock: None,
            fresh: false,
            rate: Rational::ONE,
            behind: false,
        }
    }
}

/// What [`Player::join`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShutdownReport {
    /// Threads that ended, by name.
    pub joined: Vec<String>,
    pub panicked: Vec<String>,
    /// Threads still running when the budget ran out, left detached.
    pub still_running: Vec<String>,
    pub took: Duration,
}

impl ShutdownReport {
    /// Every thread ended, and none panicked.
    pub fn is_clean(&self) -> bool {
        self.panicked.is_empty() && self.still_running.is_empty()
    }
}

/// The longest a UI frame is taken to last, for the present latency.
pub(crate) const MAX_LATENCY: Duration = Duration::from_millis(50);

/// Frames after a seek's own that its preroll waits to have in slots
/// before the clock starts, as far as the stream's share of the slots
/// holds them: a decoder only just faster than real time then has them
/// in hand, where with the seek's frame alone each next one came late
/// (odin's loop points at H1, D34).
pub const PREROLL_FRAMES: usize = 2;

/// The frames after a landing's own that its preroll waits to have in
/// Ready slots, from the slots free for each stream: what is left of
/// `active` live slots for each of `streams` streams once each holds the
/// frame it shows, and at most [`PREROLL_FRAMES`] (the project review's
/// F044: with two streams on three slots, each preroll waited the full
/// limit for frames no slot was free to hold). The preroll's check of
/// the video and the upload thread's quota both read it. 0 for no
/// streams.
pub(crate) fn preroll_need(active: usize, streams: usize) -> usize {
    if streams == 0 {
        return 0;
    }
    (active.saturating_sub(streams) / streams).min(PREROLL_FRAMES)
}

/// Whether every stream of an open, each given as whether it opened and
/// whether it has an error, has failed, as [`PlayState::Failed`] says:
/// `None` for no streams, or while one is still opening.
fn failed_of(streams: impl Iterator<Item = (bool, bool)>) -> Option<bool> {
    let mut any = false;
    let mut all = true;
    for (opened, error) in streams {
        any = true;
        if !opened && !error {
            return None;
        }
        all &= error;
    }
    any.then_some(all)
}

/// UI frame intervals kept for their median.
pub(crate) const INTERVALS: usize = 32;

/// A request the presenter waits for.
#[derive(Debug, Clone, Copy)]
struct Target {
    id: u64,
    /// A seek's time, or stream 0's frame a step starts from.
    at: Time,
    /// A step's frames, from the frames in `Ui::step_from`.
    step: Option<i32>,
    /// How a seek finds its frame, and a step the frame it starts from:
    /// `Keyframe` when it goes on from a keyframe seek on its way.
    mode: SeekMode,
}

/// Where a stream's frame for the request the presenter waits for is.
#[derive(Debug, Clone, Copy)]
enum TargetSlot {
    /// The stream failed the request, or can't open: it shows no new
    /// frame for it.
    Out,
    /// Not landed yet, or not in a slot yet.
    Waiting,
    Ready(SlotView),
}

/// A slot the presenter shows, and its frame for the viewer.
#[derive(Debug, Clone)]
struct Shown {
    view: SlotView,
    gpu: Arc<GpuFrame>,
}

/// What the presenter reads of a stream's status, each frame it can.
#[derive(Debug, Clone, Copy, Default)]
struct StreamView {
    opened: bool,
    error: bool,
    failed_request: Option<u64>,
    landed: Option<crate::shared::Landed>,
    end: Option<Time>,
    /// Its last frame's time, once decoding reached it.
    last: Option<Time>,
}

/// The UI thread's own state.
struct Ui {
    config: PlayerConfig,
    /// The latest open, its path and its workers' channels.
    epoch: u64,
    path: Option<PathBuf>,
    workers: Vec<Sender<Command>>,
    last_id: u64,
    target: Option<Target>,
    /// Each stream's frame the step the presenter waits for starts from.
    step_from: Vec<Time>,
    /// A frame changed outside `present` (an instant step), which the
    /// next `present` reports.
    unpresented: bool,
    /// The target is shown, and playback waits for the frames after it
    /// ([`PREROLL_FRAMES`]) and the audio, since this instant.
    preroll: bool,
    preroll_since: Option<Instant>,
    want_play: bool,
    /// A play was let through without knowing whether the open's streams
    /// had all failed (the status lock was busy, or the open's workers
    /// hadn't reported): the presenter takes it back if they had.
    play_unchecked: bool,
    at_end: bool,
    /// The clock video plays on now: the player's, or the open file's
    /// audio's.
    clock: Arc<dyn Clock>,
    /// The clock's time at the last present's instant and ahead of it,
    /// while playing ([`Ui::clock_time`]).
    ahead: Option<(Time, Time)>,
    audio: Option<Arc<dyn AudioOutput>>,
    shown: Vec<Option<Shown>>,
    /// The status as last read: its open, and each stream's part.
    view_epoch: u64,
    view: Vec<StreamView>,
    /// The open's lock group's status as last read, for a pair opened
    /// locked, its members and its test switches.
    lock: Option<LockStatus>,
    members: [usize; 2],
    lock_test: LockTest,
    last_present: Option<Instant>,
    intervals: VecDeque<f32>,
    /// Whether what is presented is painted: frames passed over while
    /// it isn't (the window hidden) aren't dropped.
    painted: bool,
    /// When stream 0's frame last changed while playing.
    last_new: Option<Instant>,
    /// The playhead the presenter last gave the cache.
    playhead: Option<Time>,
    span: Option<PlaySpan>,
    /// The time of the last present while playing since the last seek,
    /// open or pause: a play crosses the span's end from here, and its
    /// first from the clock's own time.
    span_prev: Option<Time>,
    snapshot: PlayerSnapshot,
    /// The open the snapshot's streams are about.
    snapshot_epoch: u64,
    /// A close still has the slots' pair and the cache's group to let go
    /// of, under the status lock, which was busy ([`Player::unpair`]).
    unpair: bool,
    /// The time the next present picks its frames for, given by a
    /// sequence's player ([`Player::present_for`]), in place of the
    /// clock's time plus the latency and the A/V offset.
    pick: Option<Time>,
    /// The rate it plays at, and the direction the cache was last given
    /// (true backwards), `None` while its lock was busy.
    rate: Rational,
    reverse_given: Option<bool>,
    /// Playing backwards, the frame on screen is more than a frame after
    /// the clock's time.
    behind: bool,
    /// Where the last scrub grain was asked ([`crate::scrub`]).
    scrubbed: crate::scrub::Scrubbed,
}

impl Ui {
    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    /// The median of the last UI frame intervals, in milliseconds.
    fn median_interval(&self) -> Option<f32> {
        let mut v: Vec<f32> = self.intervals.iter().copied().collect();
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).map(|m| m.max(0.0))
    }

    /// The frames each present passes over because the UI presents
    /// slower than the clip shows frames lasting `duration`: one fewer
    /// than the frames in the median present interval, rounded up, so 0
    /// at or below the present rate, and 1 for a 120 fps clip at 60 Hz.
    /// Rounding up from a hair over a whole number of frames (a thousandth
    /// of a frame) is the numbers' error, not a frame. A clip just faster
    /// than a whole multiple of the present rate (60 fps on a 59.94 Hz
    /// panel, a ratio of 1.001) sits on that line, and past it takes the
    /// next whole frame a present, though the display passes one over
    /// only every thousand or so presents: a drop a present there counts
    /// as skipped. The X5's own rates on a 60 Hz panel come out right.
    fn cadence(&self, duration: Option<Time>) -> u64 {
        let (Some(interval), Some(d)) = (self.median_interval(), duration) else {
            return 0;
        };
        // At another rate a frame lasts its duration over the rate's size
        // on screen: at 4x, a 30 fps clip shows 120 frames a second.
        let frame = f64::from(ms(d)) / self.rate.to_f64().abs().max(f64::MIN_POSITIVE);
        if frame <= 0.0 {
            return 0;
        }
        let frames = (f64::from(interval) / frame - 1e-3).ceil();
        if frames.is_finite() && frames >= 1.0 {
            frames as u64 - 1
        } else {
            0
        }
    }

    /// The median UI frame interval, at most [`MAX_LATENCY`]: how long
    /// until a frame presented now is on screen.
    fn latency(&self) -> Duration {
        self.median_interval().map_or(Duration::ZERO, |m| {
            Duration::from_secs_f32(m / 1000.0).min(MAX_LATENCY)
        })
    }

    /// The clock's time for a present at `now`: at `now` plus the
    /// latency, and while playing never less than the last present's
    /// unless the clock itself went back at its instant (a seek, a set,
    /// another file). The audio clock never goes back at the instant it
    /// is read, but a correction it takes when a callback comes late
    /// can bring a time read ahead of it below the one read before
    /// (D35); the frame on screen would go back one.
    fn clock_time(&mut self, now: Instant) -> Time {
        let at = self.clock.time_at(now);
        let mut ahead = self.clock.time_at(now + self.latency());
        if self.clock.is_running() {
            if let Some((at0, ahead0)) = self.ahead
                && at >= at0
                && ahead < ahead0
            {
                ahead = ahead0;
            }
            self.ahead = Some((at, ahead));
        } else {
            self.ahead = None;
        }
        ahead
    }

    /// The members of the open's lock group, while it is locked: they
    /// show only as pairs.
    fn locked(&self) -> Option<[usize; 2]> {
        (self.lock == Some(LockStatus::Locked)).then_some(self.members)
    }

    /// Stream `i`'s frame for the viewer, if it shows slot `v` already.
    fn on_screen(&self, i: usize, v: &SlotView) -> Option<Arc<GpuFrame>> {
        let s = self.shown.get(i)?.as_ref()?;
        (s.view.index == v.index && s.view.frame == v.frame).then(|| s.gpu.clone())
    }
}

/// The playback engine. Make it, open a file, and call
/// [`present`](Player::present) once a UI frame.
pub struct Player {
    shared: Arc<Shared>,
    backend: Arc<dyn MediaBackend>,
    audio: Option<Arc<dyn AudioOutputFactory>>,
    discrete: bool,
    gpu_ids: GpuIds,
    render_node: Option<PathBuf>,
    /// The device imports DMA-BUFs ([`PlayerConfig::zero_copy`]).
    dmabuf_import: bool,
    /// The device was made shared with FFmpeg's Vulkan Video.
    shared_video: Option<Arc<SharedVideo>>,
    base_clock: Arc<dyn Clock>,
    upload: Sender<UploadCommand>,
    handles_tx: Sender<(String, JoinHandle<()>)>,
    handles: Receiver<(String, JoinHandle<()>)>,
    events: Receiver<PlayerEvent>,
    ui: RefCell<Ui>,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player")
            .field("backend", &self.backend.name())
            .finish_non_exhaustive()
    }
}

impl Player {
    /// A player with nothing open, and its upload thread started. Never
    /// waits: the upload thread builds its pipelines and reads the
    /// memory available on its own.
    pub fn new(parts: PlayerParts, config: PlayerConfig) -> Result<Player, PlayerError> {
        Self::with_memory(parts, config, read_auto_budget)
    }

    /// [`new`](Self::new), with the memory available read by `read`.
    pub(crate) fn with_memory(
        parts: PlayerParts,
        config: PlayerConfig,
        read: fn() -> AutoBudget,
    ) -> Result<Player, PlayerError> {
        let (events_tx, events) = mpsc::channel();
        let (handles_tx, handles) = mpsc::channel();
        let (upload, upload_rx) = mpsc::channel();
        let budget = match config.cache {
            CacheBudget::Bytes(b) => b,
            // Until the upload thread has read the memory available.
            CacheBudget::Auto => AUTO_MIN,
        };
        let cache =
            FrameCache::new(budget, time_of(config.ahead)).with_surface_cap(Some(SURFACE_CAP));
        let shared = Arc::new(Shared {
            cache: Arc::new(cache),
            slots: Arc::new(SlotRing::new(config.gpu_slots)),
            perf: Arc::new(PerfStats::new()),
            status: Mutex::new(Status::default()),
            stop: StopSource::new(),
            opens: StopSource::new(),
            epoch: AtomicU64::new(0),
            live: AtomicU64::new(0),
            slot_faults: AtomicU64::new(0),
            old_idle: AtomicBool::new(false),
            old_preroll: AtomicBool::new(false),
            target: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            reverse: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            open_lock: Mutex::new(()),
            hw: Mutex::new(parts.hw),
            hw_later: parts.hw_later,
            vulkan_device: OnceLock::new(),
            events: events_tx,
            handles: handles_tx.clone(),
            repaint: parts.repaint,
        });
        let info = &parts.gpu.caps.info;
        let discrete = info.device_type == spherecut_render::wgpu::DeviceType::DiscreteGpu;
        let gpu_ids = GpuIds {
            pci_bus_id: info.device_pci_bus_id.clone(),
            vendor: info.vendor,
            device: info.device,
        };
        let dmabuf_import = parts.gpu.caps.dmabuf_import;
        let shared_video = parts.gpu.shared_video().ok().cloned();
        if config.zero_copy.dmabuf() && !dmabuf_import {
            tracing::info!(
                "zero copy is on, but this device can't import DMA-BUFs: VA-API frames are copied"
            );
        }
        if config.zero_copy.vulkan() && shared_video.is_none() {
            tracing::info!(
                "the device isn't shared with the decoder, so Vulkan Video frames are copied ({})",
                parts.gpu.shared_video().err().unwrap_or_default()
            );
        }
        let thread = UploadThread {
            shared: shared.clone(),
            gpu: parts.gpu,
            rx: upload_rx,
            configured: config.cache,
            read,
        };
        spawn_into(&handles_tx, "upload".into(), move || thread.run()).map_err(|e| {
            PlayerError::new("thread_failed", format!("starting the upload thread: {e}"))
        })?;
        let clock = parts.clock;
        Ok(Player {
            shared,
            backend: parts.backend,
            audio: parts.audio,
            discrete,
            gpu_ids,
            render_node: parts.render_node,
            dmabuf_import,
            shared_video,
            base_clock: clock.clone(),
            upload,
            handles_tx,
            handles,
            events,
            ui: RefCell::new(Ui {
                config,
                epoch: 0,
                path: None,
                workers: Vec::new(),
                last_id: 0,
                target: None,
                step_from: Vec::new(),
                unpresented: false,
                preroll: false,
                preroll_since: None,
                want_play: false,
                play_unchecked: false,
                at_end: false,
                clock,
                ahead: None,
                audio: None,
                shown: Vec::new(),
                view_epoch: 0,
                view: Vec::new(),
                lock: None,
                members: [0, 1],
                lock_test: LockTest::default(),
                unpair: false,
                last_present: None,
                intervals: VecDeque::with_capacity(INTERVALS),
                painted: true,
                last_new: None,
                playhead: None,
                span: None,
                span_prev: None,
                snapshot: PlayerSnapshot::default(),
                snapshot_epoch: 0,
                pick: None,
                rate: Rational::ONE,
                reverse_given: None,
                behind: false,
                scrubbed: crate::scrub::Scrubbed::default(),
            }),
        })
    }

    /// Open `path`'s best video stream, paused at its first frame, at
    /// rate 1.
    pub fn open(&self, path: PathBuf) {
        self.open_streams(path, vec![None]);
    }

    /// Open these video streams of `path`, by their indices in the file
    /// (`None` for the best), paused at their first frames, at rate 1.
    pub fn open_streams(&self, path: PathBuf, streams: Vec<Option<usize>>) {
        self.reset_rate();
        self.open_with(path, streams, None, Time::ZERO);
    }

    /// Open video streams `streams` of `path`, by their indices in the
    /// file, as a frame-locked pair (M3 plan section 9), paused at their
    /// first frames: player streams 0 and 1, the group's members. The two
    /// may name one stream (a packed LRV, its lenses side by side), each
    /// member then showing its columns of the picture
    /// ([`LockSpec::columns`]) at full placement. Each
    /// stream's timing is read through the backend whatever the decoder,
    /// and nothing of the pair shows until the lenses agree and the group
    /// forms, or the lock is refused ([`PlayerEvent::LockRefused`]) and
    /// they show unlocked, as [`open_streams`](Self::open_streams) shows
    /// them. Locked, they show only as pairs of one clip time, on all six
    /// GPU slots whatever [`PlayerConfig::gpu_slots`] says (until the
    /// next open or a close), and end at the shorter lens
    /// ([`PlayerEvent::LensShort`]), or at the last frame of a lens that
    /// can't decode on. A hardware failure moves only its own lens to
    /// software. Should the GPU's memory leave fewer than two live slots
    /// a lens, the pair unlocks (`LockRefused` with `"slots"`) and shows
    /// as unlocked streams do, each lens's frame as it comes.
    pub fn open_locked(&self, path: PathBuf, streams: [usize; 2], lock: LockSpec) {
        self.reset_rate();
        self.open_with(path, streams.map(Some).to_vec(), Some(lock), Time::ZERO);
    }

    /// Open `streams` of `path`, locked as a pair by `lock` if given,
    /// paused at the frame shown at `at` instead of the first: for a
    /// sequence's player, which opens a file at a cut's frame, with no
    /// seek to the first frame on the way, and keeps the sequence's rate.
    pub(crate) fn open_at(
        &self,
        path: PathBuf,
        streams: Vec<Option<usize>>,
        lock: Option<LockSpec>,
        at: Time,
    ) {
        self.open_with(path, streams, lock, at);
    }

    /// Open `streams` of `path`, locked as a pair by `lock` if given,
    /// paused at the frame shown at `at`.
    fn open_with(
        &self,
        path: PathBuf,
        streams: Vec<Option<usize>>,
        lock: Option<LockSpec>,
        at: Time,
    ) {
        let now = Instant::now();
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        if self.shared.is_shut_down() || streams.is_empty() {
            return;
        }
        let (epoch, token) = self.end_open(&mut ui, now);
        ui.clock.set(at, now);
        // The open's job lets the pair and the group go under the status
        // lock, as a close does.
        ui.unpair = false;
        ui.shown = vec![None; streams.len()];
        ui.path = Some(path.clone());
        let id = ui.next_id();
        ui.target = Some(Target {
            id,
            at,
            step: None,
            mode: SeekMode::Exact,
        });
        self.shared.target.store(id, Ordering::Release);
        self.shared.playing.store(false, Ordering::Release);
        let mut channels = Vec::with_capacity(streams.len());
        for asked in streams {
            let (tx, rx) = mpsc::channel();
            let _ = tx.send(Command::Request(Request {
                id,
                want: Want::Seek {
                    at,
                    mode: SeekMode::Exact,
                },
                token: token.clone(),
            }));
            ui.workers.push(tx);
            channels.push((asked, rx));
        }
        let job = OpenJob {
            shared: self.shared.clone(),
            backend: self.backend.clone(),
            audio: self.audio.clone(),
            path,
            epoch,
            streams: channels,
            decoder: ui.config.decoder,
            token,
            open_token: self.shared.opens.next(),
            clock: self.base_clock.clone(),
            discrete: self.discrete,
            gpu_ids: self.gpu_ids.clone(),
            render_node: self.render_node.clone(),
            zero_copy: ui.config.zero_copy.dmabuf() && self.dmabuf_import,
            shared_video: self
                .shared_video
                .clone()
                .filter(|_| ui.config.zero_copy.vulkan()),
            vaapi_drain: ui.config.vaapi_drain,
            lock,
        };
        if let Err(e) = spawn_into(&self.handles_tx, "open".into(), move || job.run()) {
            self.shared.event(PlayerEvent::OpenFailed {
                stream: 0,
                error: PlayerError::new("thread_failed", format!("starting the open: {e}")),
            });
        }
    }

    /// Close the open file: its threads stopped, its audio's among them,
    /// nothing shown, and the player [`PlayState::Empty`] until the next
    /// open, at rate 1. Never waits.
    pub fn close(&self) {
        self.reset_rate();
        let now = Instant::now();
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        if self.shared.is_shut_down() {
            return;
        }
        self.end_open(&mut ui, now);
        // The open's audio ends with its token, as a newer open's would
        // end it: `audio-decode` stops at its next chunk and stops its
        // output's thread, and an open still on its worker opens none
        // (the project review's F045). An atomic step: it never waits.
        let _ = self.shared.opens.next();
        // No group without a pair, and the slots go back to the setting.
        ui.unpair = true;
        self.unpair(&mut ui);
        ui.path = None;
        ui.target = None;
        self.shared.playing.store(false, Ordering::Release);
    }

    /// After a close, let go of the slots' pair and the cache's group,
    /// under the status lock, if it and the cache's lock are free: a
    /// worker of the open the close ended sets them under that lock only
    /// while its open is current, so once the close has bumped the epoch
    /// none sets them again after this. Busy, the next
    /// [`present`](Self::present) tries again. Never waits.
    fn unpair(&self, ui: &mut Ui) {
        if !ui.unpair {
            return;
        }
        let Some(_status) = self.shared.try_status() else {
            return;
        };
        if self.shared.cache.try_set_group(None) {
            self.shared.slots.set_pair(false);
            ui.unpair = false;
        }
    }

    /// The open file's threads told to stop, its frames unshown and the
    /// clock back at 0, paused: a new epoch, and its stop token.
    fn end_open(&self, ui: &mut Ui, now: Instant) -> (u64, StopToken) {
        ui.epoch += 1;
        let epoch = ui.epoch;
        self.shared.epoch.store(epoch, Ordering::Release);
        let token = self.shared.stop.next();
        for w in ui.workers.drain(..) {
            let _ = w.send(Command::Close);
        }
        self.shared.cache.notify();
        for s in std::mem::take(&mut ui.shown).into_iter().flatten() {
            self.shared.slots.unshow(s.view.index, s.view.word);
        }
        // The last file's audio goes quiet now; its threads end when the
        // open's token stops, which the open that follows this or a
        // close does (`Shared::opens`).
        ui.clock.pause(now);
        ui.clock = self.base_clock.clone();
        ui.clock.pause(now);
        ui.clock.set(Time::ZERO, now);
        ui.ahead = None;
        ui.audio = None;
        ui.want_play = false;
        ui.play_unchecked = false;
        ui.at_end = false;
        ui.preroll = false;
        ui.view_epoch = 0;
        ui.view.clear();
        ui.lock = None;
        ui.lock_test = LockTest::default();
        ui.playhead = None;
        ui.last_new = None;
        ui.span = None;
        ui.span_prev = None;
        (epoch, token)
    }

    /// Play, from the start when at the end. A seek in flight plays once
    /// it lands.
    pub fn play(&self) {
        self.play_at(Instant::now());
    }

    /// [`play`](Self::play) at the instant `now`, as the presents are
    /// given theirs: for a caller on scripted time (the A/V tests). A file
    /// whose streams all failed, as the snapshot's [`PlayState::Failed`]
    /// says, isn't played, as no file isn't: nothing would end it (the
    /// project review's F047). Never waits: when that isn't known yet,
    /// the play goes ahead and the next present takes it back if it was
    /// so.
    pub fn play_at(&self, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        if ui.path.is_none() {
            return;
        }
        match self.all_failed(&ui) {
            Some(true) => return,
            Some(false) => ui.play_unchecked = false,
            None => ui.play_unchecked = true,
        }
        ui.want_play = true;
        self.shared.playing.store(true, Ordering::Release);
        // A scrub grain asked just before plays no more: off 1 the sound's
        // clock stays paused, where the output plays grains.
        if let Some(audio) = &ui.audio {
            audio.drop_grains();
        }
        let past = ui
            .span
            .filter(|s| ui.target.is_none() && ui.clock.time_at(now) >= s.end);
        if !ui.rate.is_positive() {
            // Backwards from the end is where reverse starts.
            ui.at_end = false;
        } else if ui.at_end || past.is_some() {
            let start = ui.span.map_or(Time::ZERO, |s| s.start);
            self.seek_with(&mut ui, start, SeekMode::Exact, now);
        }
        if ui.target.is_none() && !ui.preroll {
            ui.clock.play(now);
        }
    }

    /// Whether every stream of the open has failed, as far as is known
    /// without waiting: from the status, if its lock is free and it is
    /// this open's, else from the presenter's last read of it. `None`
    /// while neither knows: the open's workers haven't reported, or a
    /// stream is still opening.
    fn all_failed(&self, ui: &Ui) -> Option<bool> {
        if let Some(st) = self.shared.try_status()
            && st.epoch == ui.epoch
        {
            return failed_of(st.streams.iter().map(|s| (s.opened, s.error.is_some())));
        }
        (ui.view_epoch == ui.epoch)
            .then(|| failed_of(ui.view.iter().map(|v| (v.opened, v.error))))
            .flatten()
    }

    pub fn pause(&self) {
        self.pause_at(Instant::now());
    }

    /// [`pause`](Self::pause) at the instant `now`.
    pub fn pause_at(&self, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        Self::pause_ui(&self.shared, &mut ui, now);
    }

    fn pause_ui(shared: &Shared, ui: &mut Ui, now: Instant) {
        ui.want_play = false;
        ui.preroll = false;
        ui.behind = false;
        shared.playing.store(false, Ordering::Release);
        ui.clock.pause(now);
    }

    /// Play at `rate` from now on: one of
    /// [`RATES`](spherecut_core::clock::RATES), negative backwards (see
    /// the module docs), playing or paused as before. False, changing
    /// nothing, for a rate not listed or one the clock refuses (a
    /// player built on an audio clock of its own). Seeks and steps keep
    /// the rate; an open and a close set it back to 1. Never waits.
    pub fn set_rate(&self, rate: Rational) -> bool {
        self.set_rate_at(rate, Instant::now())
    }

    /// [`set_rate`](Self::set_rate) at the instant `now`.
    pub fn set_rate_at(&self, rate: Rational, now: Instant) -> bool {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return false;
        };
        if !is_rate(rate) {
            return false;
        }
        if ui.rate != rate && !ui.clock.set_rate(rate, now) {
            return false;
        }
        self.follow(&mut ui, rate);
        // Playing on at another rate: a scrub grain asked before it plays
        // no more (at 1 the running clock drops it anyway).
        if ui.want_play
            && let Some(audio) = &ui.audio
        {
            audio.drop_grains();
        }
        true
    }

    /// The rate it plays at ([`set_rate`](Self::set_rate)): 1 while the
    /// state is in use. Never waits.
    pub fn rate(&self) -> Rational {
        self.ui.try_borrow().map_or(Rational::ONE, |ui| ui.rate)
    }

    /// Whether playback is wanted, as of the last call that changed it
    /// (a snapshot's `want_play` without the rest): false while the
    /// state is in use. Never waits.
    pub fn want_play(&self) -> bool {
        self.ui.try_borrow().is_ok_and(|ui| ui.want_play)
    }

    /// Play at `rate` as its clock does already: for a sequence's
    /// players, whose clocks are views of the sequence's, which the
    /// sequence sets. Never waits.
    pub(crate) fn follow_rate(&self, rate: Rational) {
        if let Ok(mut ui) = self.ui.try_borrow_mut() {
            self.follow(&mut ui, rate);
        }
    }

    /// Rate 1 again, on the player's own clock: at an open or a close.
    fn reset_rate(&self) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        if ui.rate != Rational::ONE {
            let now = Instant::now();
            ui.clock.set_rate(Rational::ONE, now);
            self.base_clock.set_rate(Rational::ONE, now);
            self.follow(&mut ui, Rational::ONE);
        }
    }

    /// The presenter, the workers, the upload thread and the cache go by
    /// `rate` from now on.
    fn follow(&self, ui: &mut Ui, rate: Rational) {
        // The time read a latency ahead moves at the rate: slowing down
        // it would fall back, which the last read holds off (a frame on
        // screen never goes back for a change of speed), unless the
        // direction turns.
        if ui.rate.is_positive() != rate.is_positive() {
            ui.ahead = None;
        }
        ui.rate = rate;
        ui.span_prev = None;
        ui.behind = false;
        let reverse = !rate.is_positive();
        if reverse {
            ui.at_end = false;
        }
        self.shared.reverse.store(reverse, Ordering::Release);
        self.give_direction(ui);
        self.shared.cache.notify();
        self.shared.repaint();
    }

    /// Give the cache the direction of play, if its lock is free; busy,
    /// the next present tries again.
    fn give_direction(&self, ui: &mut Ui) {
        let reverse = !ui.rate.is_positive();
        if ui.reverse_given != Some(reverse) {
            ui.reverse_given = self
                .shared
                .cache
                .try_set_reverse(reverse)
                .then_some(reverse);
            if ui.reverse_given.is_none() {
                self.shared.repaint();
            }
        }
    }

    /// Show the frame at `at`: [`SeekMode::Exact`], or the keyframe a seek
    /// lands on for scrubbing. Playback, if it runs, goes on from there
    /// once the frame is ready.
    pub fn seek(&self, at: Time, mode: SeekMode) {
        self.seek_at(at, mode, Instant::now());
    }

    /// [`seek`](Self::seek) at the instant `now`.
    pub fn seek_at(&self, at: Time, mode: SeekMode, now: Instant) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        if ui.path.is_some() {
            self.seek_with(&mut ui, at, mode, now);
            // A keyframe seek is a scrub's: its sound is heard.
            if mode == SeekMode::Keyframe {
                Self::grain(&mut ui, at, now);
            }
        }
    }

    /// A scrub grain of the sound at `at` while paused, at the pace
    /// [`crate::scrub`] keeps.
    fn grain(ui: &mut Ui, at: Time, now: Instant) {
        if ui.want_play {
            return;
        }
        if let Some(audio) = &ui.audio
            && ui.scrubbed.wants(at, now)
        {
            audio.grain(at);
        }
    }

    fn seek_with(&self, ui: &mut Ui, at: Time, mode: SeekMode, now: Instant) {
        self.shared.perf.add(Counter::Seeks, 1);
        if ui.target.is_some() {
            self.shared.perf.add(Counter::SeeksSuperseded, 1);
        }
        self.start_seek(ui, at, mode, now);
    }

    /// [`seek_with`](Self::seek_with) without counting it: for a locked
    /// pair's exact seek to one of its landings
    /// ([`relanding`](Self::relanding)), part of the seek counted
    /// already.
    fn start_seek(&self, ui: &mut Ui, at: Time, mode: SeekMode, now: Instant) {
        let shared = &self.shared;
        let token = shared.stop.next();
        let id = ui.next_id();
        ui.target = Some(Target {
            id,
            at,
            step: None,
            mode,
        });
        ui.preroll = false;
        ui.at_end = false;
        ui.span_prev = None;
        shared.target.store(id, Ordering::Release);
        ui.clock.pause(now);
        ui.clock.set(at, now);
        for w in &ui.workers {
            let _ = w.send(Command::Request(Request {
                id,
                want: Want::Seek { at, mode },
                token: token.clone(),
            }));
        }
        shared.cache.notify();
        Self::give_playhead(shared, ui, at);
    }

    /// Pause, and show the frame `frames` on (back, when negative) from
    /// the one shown, or from where the seek or step on its way lands: a
    /// step's frames add to it, and a seek's frame is found as the seek
    /// finds it (a keyframe seek's is its keyframe, unless the cache
    /// holds the frame shown at its time).
    pub fn step(&self, frames: i32) {
        let now = Instant::now();
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        let ui = &mut *ui;
        if frames == 0 || ui.path.is_none() {
            return;
        }
        Self::pause_ui(&self.shared, ui, now);
        ui.at_end = false;
        if frames.abs() == 1
            && ui.target.is_none()
            && let Some(next) = self.adjacent(ui, frames)
        {
            // Shown now, so that the next step goes on from it though no
            // present came between.
            ui.unpresented |= self.show_each(ui, &next, now);
            // A play from where a step put the playhead, past the span's
            // end too, plays on from there, as after a seek.
            ui.span_prev = None;
            if let Some(t) = next.first().map(|v| v.frame.time) {
                ui.clock.set(t, now);
                Self::give_playhead(&self.shared, ui, t);
                Self::grain(ui, t, now);
            }
            return;
        }
        let token = self.shared.stop.next();
        let id = ui.next_id();
        let clock = ui.clock.time_at(now);
        let n = ui.workers.len();
        let (frames, from, mode): (i32, Vec<Time>, SeekMode) = match ui.target {
            Some(Target {
                step: Some(f),
                mode,
                ..
            }) => (f.saturating_add(frames), ui.step_from.clone(), mode),
            Some(Target {
                at,
                step: None,
                mode,
                ..
            }) => (frames, vec![at; n], mode),
            None => (
                frames,
                (0..n)
                    .map(|i| {
                        ui.shown
                            .get(i)
                            .and_then(|s| s.as_ref())
                            .map_or(clock, |s| s.view.frame.time)
                    })
                    .collect(),
                SeekMode::Exact,
            ),
        };
        ui.target = Some(Target {
            id,
            at: from.first().copied().unwrap_or(clock),
            step: Some(frames),
            mode,
        });
        ui.step_from.clone_from(&from);
        self.shared.target.store(id, Ordering::Release);
        for (w, from) in ui.workers.iter().zip(from) {
            let _ = w.send(Command::Request(Request {
                id,
                want: Want::Step { frames, from, mode },
                token: token.clone(),
            }));
        }
        self.shared.cache.notify();
    }

    /// The slots of the frames next to each shown one in its run, `step`
    /// (±1) away, if every stream's is Ready.
    fn adjacent(&self, ui: &Ui, step: i32) -> Option<Vec<SlotView>> {
        let views = self.shared.slots.views();
        ui.shown
            .iter()
            .enumerate()
            .map(|(i, shown)| {
                let s = shown.as_ref()?.view.frame;
                let seq = s.seq.checked_add_signed(i64::from(step))?;
                views
                    .iter()
                    .find(|v| {
                        v.state == SlotState::Ready
                            && v.frame.epoch == ui.epoch
                            && v.frame.stream == i
                            && v.frame.run == s.run
                            && v.frame.seq == seq
                    })
                    .copied()
            })
            .collect::<Option<Vec<_>>>()
            .filter(|next| !next.is_empty())
    }

    /// Whether the frames [`present`](Self::present) picks are painted:
    /// false while the window is hidden, when eframe runs no UI, so that
    /// the frames passed over then aren't counted as dropped (plan
    /// section 10). True until said otherwise. Never waits.
    pub fn set_painted(&self, painted: bool) {
        if let Ok(mut ui) = self.ui.try_borrow_mut() {
            ui.painted = painted;
        }
    }

    /// The frames to draw now, picked for the clock's time when they will
    /// be on screen: `now` plus one UI frame. Call it once a UI frame.
    /// Never waits.
    pub fn present(&self, now: Instant) -> Option<Presented> {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return None;
        };
        let ui = &mut *ui;
        let shared = &self.shared;
        let perf = &shared.perf;
        if let Some(prev) = ui.last_present.replace(now) {
            let interval = now.saturating_duration_since(prev).as_secs_f32() * 1000.0;
            perf.record(Stage::UiFrame, interval);
            // Against the intervals as they are: a steady UI slower than
            // the latency's cap has no hitches.
            if ui.intervals.len() >= INTERVALS / 2
                && let Some(median) = ui.median_interval()
                && interval > 1.5 * median
            {
                perf.add(Counter::Hitches, 1);
            }
            if ui.intervals.len() == INTERVALS {
                ui.intervals.pop_front();
            }
            ui.intervals.push_back(interval);
        }
        self.unpair(ui);
        self.give_direction(ui);
        self.read_status(ui);
        if ui.view_epoch != ui.epoch || ui.path.is_none() {
            return None;
        }
        // A play let through before the streams were known to have all
        // failed is taken back once they are (`play_at`).
        if ui.play_unchecked {
            match failed_of(ui.view.iter().map(|v| (v.opened, v.error))) {
                Some(true) => {
                    ui.play_unchecked = false;
                    Self::pause_ui(shared, ui, now);
                }
                Some(false) => ui.play_unchecked = false,
                None => {}
            }
        }
        // Nothing of a locked pair shows until its lenses agree, or the
        // lock is refused and they show unlocked (M3 plan section 9).
        if ui.lock == Some(LockStatus::Pending) {
            return None;
        }
        // The offset applies while playing at 1, the one rate with sound:
        // paused, the frame at the clock's time shows, as a frame-exact
        // seek or step put it, and at any other rate there is no sound to
        // keep it to. A sequence's player gives the time itself, offset
        // and all.
        let offset = if ui.rate == Rational::ONE {
            Time(Rational::new(i64::from(ui.config.av_offset_ms), 1000).unwrap_or(Rational::ZERO))
        } else {
            Time::ZERO
        };
        let pick = ui.pick;
        let at = |ui: &mut Ui| {
            if let Some(t) = pick {
                return t;
            }
            let t = ui.clock_time(now);
            if ui.clock.is_running() {
                t.checked_add(offset).unwrap_or(t)
            } else {
                t
            }
        };
        if ui.target.is_none() {
            let t = at(ui);
            self.check_span(ui, t, now);
        }
        let mut changed = std::mem::take(&mut ui.unpresented);
        if let Some(target) = ui.target {
            if let Some(found) = self.target_slots(ui, target) {
                if found.iter().all(|f| !matches!(f, TargetSlot::Waiting)) {
                    let mut picked: Vec<Option<SlotView>> = found
                        .iter()
                        .map(|f| match f {
                            TargetSlot::Ready(v) => Some(*v),
                            _ => None,
                        })
                        .collect();
                    match ui.locked() {
                        None => changed |= self.show_target(ui, target, picked, now),
                        Some(members) => {
                            // A locked pair whose landings differ seeks
                            // both lenses exactly to one of them first;
                            // landings at one time go up together before
                            // the clock is set to them, or not yet.
                            if let Some(again) = Self::relanding(ui, target) {
                                ui.target = None;
                                self.start_seek(ui, again, SeekMode::Exact, now);
                            } else if let Some(up) = self.land_locked(ui, members, &mut picked, now)
                            {
                                changed |= up;
                                changed |= self.show_target(ui, target, picked, now);
                            }
                        }
                    }
                } else if ui.locked().is_none() && shared.slots.stats().active < 2 * ui.shown.len()
                {
                    // Too few slots for every stream's frame on screen and
                    // its new one at once: each stream's goes up as it
                    // comes, which gives its old slot back for the next.
                    // Never a locked pair's, whose slot floor keeps it
                    // from needing this.
                    for (i, f) in found.iter().enumerate() {
                        if let TargetSlot::Ready(v) = f {
                            changed |= self.show(ui, i, v, now, false);
                        }
                    }
                }
            }
        } else {
            if ui.preroll && ui.want_play {
                let ready = ui.audio.as_ref().is_none_or(|a| a.ready(PREROLL_AUDIO));
                let late = ui
                    .preroll_since
                    .is_some_and(|since| now.saturating_duration_since(since) >= PREROLL_LIMIT);
                if !ready
                    && late
                    && let Some(audio) = &ui.audio
                {
                    tracing::warn!("the audio is late: playing on without it");
                    audio.fall_back(now);
                    shared.event(PlayerEvent::AudioLate);
                }
                if (ready && self.video_ready(ui)) || late {
                    ui.preroll = false;
                    ui.clock.play(now);
                }
            }
            let t = at(ui);
            changed |= self.pick(ui, t, now);
            if ui.rate.is_positive() {
                self.check_end(ui, t, now);
            } else {
                ui.behind = ui.clock.is_running()
                    && ui.shown.first().and_then(|s| s.as_ref()).is_some_and(|s| {
                        let f = s.view.frame;
                        f.duration
                            .and_then(|d| t.checked_add(d).ok())
                            .is_some_and(|late| f.time > late)
                    });
                self.check_start(ui, t, now);
            }
        }
        let t = at(ui);
        let running = ui.clock.is_running();
        if running
            && let Some(Some(s)) = ui.shown.first()
            && let Some(d) = av_offset(t, s.view.frame.time, s.view.frame.duration)
        {
            perf.record(Stage::AvOffset, ms(d));
        }
        // How far the clock's time, without the A/V offset, is past the
        // end of a locked pair on screen, while it runs: 0 while the
        // pair's interval holds it, never less.
        if running
            && let Some(members) = ui.locked()
            && let Some(Some(s)) = ui.shown.get(members[0])
        {
            let frame = s.view.frame;
            let clock = ui.clock_time(now);
            if let Some(d) = av_offset(clock, frame.time, frame.duration) {
                perf.record(Stage::PairWait, ms(d.max(Time::ZERO)));
            }
        }
        // The playhead: the clock's time, or a seek's while it is on its
        // way. A step's moves with the worker, frame by frame.
        let playhead = match ui.target {
            None => Some(t),
            Some(target) if target.step.is_none() => Some(target.at),
            Some(_) => None,
        };
        if let Some(playhead) = playhead
            && ui.playhead != Some(playhead)
        {
            Self::give_playhead(shared, ui, playhead);
        }
        let frames: Vec<ShownFrame> = ui
            .shown
            .iter()
            .enumerate()
            .filter_map(|(stream, s)| {
                let s = s.as_ref()?;
                Some(ShownFrame {
                    stream,
                    slot: s.view.index,
                    frame: s.view.frame,
                    gpu: s.gpu.clone(),
                })
            })
            .collect();
        // By the slots' time tags, over every stream shown, locked or not.
        if frames.iter().any(|f| f.frame.time != frames[0].frame.time) {
            perf.add(Counter::UnpairedPresents, 1);
        }
        (!frames.is_empty()).then_some(Presented {
            frames,
            changed,
            time: t,
        })
    }

    /// [`present`](Self::present), with the frames picked for the
    /// player's time `pick` instead of the clock's time at `now` plus the
    /// latency and the A/V offset: for a sequence's player, which works
    /// the time out once for both its players from its own presents, so
    /// that the clip it says is under the playhead is the one whose frame
    /// shows (m5-plan 5.1). Never waits.
    pub(crate) fn present_for(&self, now: Instant, pick: Time) -> Option<Presented> {
        match self.ui.try_borrow_mut() {
            Ok(mut ui) => ui.pick = Some(pick),
            Err(_) => return None,
        }
        let presented = self.present(now);
        if let Ok(mut ui) = self.ui.try_borrow_mut() {
            ui.pick = None;
        }
        presented
    }

    /// Whether a file is open and its latest open, seek or step has
    /// landed, so that the frames on screen, if any, are its. Never waits.
    pub(crate) fn landed(&self) -> bool {
        self.ui
            .try_borrow()
            .is_ok_and(|ui| ui.path.is_some() && ui.target.is_none())
    }

    /// Whether play stopped at the stream's end ([`PlayerEvent::Ended`]),
    /// where a play starts again from 0. Never waits.
    pub(crate) fn at_end(&self) -> bool {
        self.ui.try_borrow().is_ok_and(|ui| ui.at_end)
    }

    /// Whether every stream of the open has failed, as far as is known
    /// now ([`PlayState::Failed`]): a file that can't open, or none of
    /// whose streams decode. Never waits.
    pub(crate) fn failed(&self) -> bool {
        self.ui
            .try_borrow()
            .is_ok_and(|ui| ui.path.is_some() && self.all_failed(&ui) == Some(true))
    }

    /// Where playback of the open ends, as [`check_end`](Self::check_end)
    /// reads it, and its last frame's time once decoding reached it:
    /// `None` until the status has said. Never waits.
    pub(crate) fn ends_at(&self) -> Option<(Time, Option<Time>)> {
        let ui = self.ui.try_borrow().ok()?;
        if ui.view_epoch != ui.epoch {
            return None;
        }
        Self::end_of(&ui).map(|(_, end, last)| (end, last))
    }

    /// Whether the open's first stream has the frame shown at `t` in a
    /// slot, Ready or Shown: the frame whose span holds `t`. Never waits.
    pub(crate) fn has_frame(&self, t: Time) -> bool {
        let Ok(ui) = self.ui.try_borrow() else {
            return false;
        };
        self.shared.slots.views().iter().any(|v| {
            let f = v.frame;
            f.epoch == ui.epoch
                && f.stream == 0
                && f.time <= t
                && f.duration
                    .and_then(|d| f.time.checked_add(d).ok())
                    .is_none_or(|end| t < end)
        })
    }

    /// Give the cache the playhead `at`, if its lock is free. If it
    /// isn't, the next [`present`](Self::present) tries again, and a
    /// repaint is asked for so that one comes: a paused GUI draws no
    /// other, and the upload thread would go on choosing frames around
    /// the old playhead.
    fn give_playhead(shared: &Shared, ui: &mut Ui, at: Time) {
        if shared.cache.try_set_playhead(at) {
            ui.playhead = Some(at);
        } else {
            ui.playhead = None;
            shared.repaint();
        }
    }

    /// Read what the presenter needs of the status, if its lock is free.
    fn read_status(&self, ui: &mut Ui) {
        let Some(st) = self.shared.try_status() else {
            return;
        };
        if st.epoch != ui.epoch {
            return;
        }
        ui.view_epoch = st.epoch;
        ui.lock = st.lock.as_ref().map(|g| g.status);
        if let Some(g) = &st.lock {
            ui.members = g.members;
            ui.lock_test = g.spec.test;
        }
        ui.view.resize(st.streams.len(), StreamView::default());
        for (v, s) in ui.view.iter_mut().zip(&st.streams) {
            *v = StreamView {
                opened: s.opened,
                error: s.error.is_some(),
                failed_request: s.failed_request,
                landed: s.landed,
                end: s.end.or_else(|| s.info.as_ref().and_then(|i| i.duration)),
                last: s.last,
            };
        }
        if ui.audio.is_none()
            && let Some(audio) = &st.audio
        {
            // The open's audio: video follows its clock from now on,
            // playing if the player's was.
            let now = Instant::now();
            let clock = audio.clock();
            clock.set(ui.clock.time_at(now), now);
            if ui.clock.is_running() {
                ui.clock.pause(now);
                clock.play(now);
            }
            ui.clock = clock;
            ui.audio = Some(audio.clone());
            // At another rate, video goes on at it, the sound muted.
            if ui.rate != Rational::ONE {
                ui.clock.set_rate(ui.rate, now);
            }
        }
    }

    /// Where each stream's frame for `target` is; `None` until the
    /// status of this open has been read.
    fn target_slots(&self, ui: &Ui, target: Target) -> Option<Vec<TargetSlot>> {
        if ui.view.len() != ui.shown.len() {
            return None;
        }
        let views = self.shared.slots.views();
        let found = ui.view.iter().enumerate().map(|(i, s)| {
            if s.failed_request == Some(target.id) || (!s.opened && s.error) {
                return TargetSlot::Out;
            }
            s.landed
                .filter(|l| l.id == target.id)
                .and_then(|landed| {
                    views.iter().find(|v| {
                        v.frame.epoch == ui.epoch
                            && v.frame.stream == i
                            && v.frame.time == landed.time
                    })
                })
                .map_or(TargetSlot::Waiting, |v| TargetSlot::Ready(*v))
        });
        Some(found.collect())
    }

    /// Show the target's frames, set the clock to its time, and play if
    /// that is wanted. Whether a frame changed.
    fn show_target(
        &self,
        ui: &mut Ui,
        target: Target,
        picked: Vec<Option<SlotView>>,
        now: Instant,
    ) -> bool {
        let mut changed = false;
        for (i, v) in picked.iter().enumerate() {
            if let Some(v) = v {
                changed |= self.show(ui, i, v, now, false);
            }
        }
        if let Some(t) = Self::landing_time(ui, target) {
            ui.clock.set(t, now);
            // A step the workers took is heard where it lands.
            if target.step.is_some() {
                Self::grain(ui, t, now);
            }
        }
        ui.target = None;
        self.shared.target.store(0, Ordering::Release);
        ui.playhead = None;
        if ui.want_play {
            if self.video_ready(ui) && ui.audio.as_ref().is_none_or(|a| a.ready(PREROLL_AUDIO)) {
                ui.clock.play(now);
            } else {
                ui.preroll = true;
                ui.preroll_since = Some(now);
            }
        }
        self.shared.repaint();
        changed
    }

    /// Whether every stream has the frames after the one on screen that
    /// a preroll waits for in Ready slots, [`preroll_need`]'s, following
    /// on from it (as the upload thread brings them), or as many as reach
    /// the stream's end. A stream that failed, or shows nothing, waits for
    /// none.
    fn video_ready(&self, ui: &Ui) -> bool {
        let n = ui.shown.len();
        if n == 0 {
            return true;
        }
        let active = self.shared.slots.stats().active;
        let need = if self.shared.old_preroll.load(Ordering::Acquire) {
            // a538778's rule, the project review's F044's control.
            let share = (active / n).max(2);
            PREROLL_FRAMES.min(share - 1)
        } else {
            preroll_need(active, n)
        };
        let views = self.shared.slots.views();
        if !ui.rate.is_positive() {
            return self.video_ready_back(ui, &views, need);
        }
        ui.shown.iter().enumerate().all(|(i, shown)| {
            let Some(shown) = shown else {
                return true;
            };
            let view = ui.view.get(i).copied().unwrap_or_default();
            if view.error {
                return true;
            }
            let mut ahead: Vec<SlotFrame> = views
                .iter()
                .filter(|v| {
                    v.state == SlotState::Ready
                        && v.frame.epoch == ui.epoch
                        && v.frame.stream == i
                        && v.frame.time > shown.view.frame.time
                })
                .map(|v| v.frame)
                .collect();
            ahead.sort_by_key(|f| f.time);
            let mut last = shown.view.frame;
            let mut have = 0;
            for f in ahead {
                if have == need || frames_between(&Place::of_slot(&last), &Place::of_slot(&f)) > 0 {
                    break;
                }
                last = f;
                have += 1;
            }
            have == need
                || view.end.is_some_and(|end| {
                    last.duration
                        .and_then(|d| last.time.checked_add(d).ok())
                        .is_some_and(|t| t >= end)
                })
        })
    }

    /// [`video_ready`](Self::video_ready) playing backwards: `need` frames
    /// before the one on screen, following on back from it, or as many as
    /// reach the stream's first frame.
    fn video_ready_back(&self, ui: &Ui, views: &[SlotView], need: usize) -> bool {
        ui.shown.iter().enumerate().all(|(i, shown)| {
            let Some(shown) = shown else {
                return true;
            };
            if ui.view.get(i).is_some_and(|v| v.error) {
                return true;
            }
            let mut back: Vec<SlotFrame> = views
                .iter()
                .filter(|v| {
                    v.state == SlotState::Ready
                        && v.frame.epoch == ui.epoch
                        && v.frame.stream == i
                        && v.frame.time < shown.view.frame.time
                })
                .map(|v| v.frame)
                .collect();
            back.sort_by_key(|f| std::cmp::Reverse(f.time));
            let mut first = shown.view.frame;
            let mut have = 0;
            for f in back {
                if have == need || frames_between(&Place::of_slot(&f), &Place::of_slot(&first)) > 0
                {
                    break;
                }
                first = f;
                have += 1;
            }
            have == need || first.time <= Time::ZERO
        })
    }

    /// Show each stream's latest Ready frame at or before `t`, or a
    /// locked group's pair at the largest time at or before it that both
    /// members hold ([`pick_pair`]), both frames or neither: a pair that
    /// can't show leaves the one on screen up. Whether a frame changed.
    /// Backwards it is the earliest frame that ends after `t`
    /// ([`ends_after`], [`pick_pair_back`]): the frame holding `t`, or the
    /// nearest after it while that one is not made yet, never one the
    /// clock has not come back to.
    fn pick(&self, ui: &mut Ui, t: Time, now: Instant) -> bool {
        let views = self.shared.slots.views();
        let count = ui.painted;
        let back = !ui.rate.is_positive();
        if let Some(members) = ui.locked() {
            let pair = if back {
                pick_pair_back(&views, members, ui.epoch, t)
            } else {
                pick_pair(&views, members, ui.epoch, t)
            };
            return pair
                .and_then(|pair| self.show_locked(ui, members, &pair, now, count))
                .unwrap_or(false);
        }
        let mut changed = false;
        for i in 0..ui.shown.len() {
            let ours = |v: &&SlotView| v.frame.epoch == ui.epoch && v.frame.stream == i;
            let best = if back {
                let fallback = shortest_duration(&views, i, ui.epoch);
                views
                    .iter()
                    .filter(ours)
                    .filter(|v| ends_after(v, t, fallback))
                    .min_by_key(|v| v.frame.time)
            } else {
                views
                    .iter()
                    .filter(ours)
                    .filter(|v| v.frame.time <= t)
                    .max_by_key(|v| v.frame.time)
            };
            if let Some(v) = best {
                changed |= self.show(ui, i, v, now, count);
            }
        }
        changed
    }

    /// Show slot `v` for stream `i`, giving back the one shown before.
    /// `count`: whether frames passed over count as skipped or dropped.
    fn show(&self, ui: &mut Ui, i: usize, v: &SlotView, now: Instant, count: bool) -> bool {
        if ui.on_screen(i, v).is_some() {
            return false;
        }
        let Some(gpu) = self.shared.slots.try_show(v) else {
            return false;
        };
        self.put_up(ui, i, *v, gpu, now, count);
        true
    }

    /// Stream `i` shows `view`, read before its slot was shown as `gpu`:
    /// the slot shown before is given back, and the frame and those
    /// passed over (with `count`, while playing) are counted: as skipped
    /// up to the presents' cadence ([`Ui::cadence`]), the frames a display
    /// slower than the clip passes over, and as dropped beyond it.
    fn put_up(
        &self,
        ui: &mut Ui,
        i: usize,
        view: SlotView,
        gpu: Arc<GpuFrame>,
        now: Instant,
        count: bool,
    ) {
        let slots = &self.shared.slots;
        let perf = &self.shared.perf;
        let before = ui.shown.get(i).and_then(|s| s.as_ref()).map(|s| s.view);
        // Kept as read: giving it back compares against its version.
        if let Some(b) = before {
            slots.unshow(b.index, b.word);
        }
        let running = ui.clock.is_running();
        // Frames passed over in the direction of play.
        let passed = before.filter(|_| count && running).and_then(|b| {
            let (from, to) = if ui.rate.is_positive() {
                (b.frame, view.frame)
            } else {
                (view.frame, b.frame)
            };
            (to.time > from.time)
                .then(|| frames_between(&Place::of_slot(&from), &Place::of_slot(&to)))
        });
        if let (Some(passed), Some(b)) = (passed, before) {
            let skipped = passed.min(ui.cadence(b.frame.duration.or(view.frame.duration)));
            perf.add(Counter::Skipped, skipped);
            perf.add(Counter::Dropped, passed - skipped);
        }
        perf.add(Counter::FramesShown, 1);
        if i == 0 {
            if running && let Some(last) = ui.last_new {
                perf.record(
                    Stage::ShownInterval,
                    now.saturating_duration_since(last).as_secs_f32() * 1000.0,
                );
            }
            ui.last_new = running.then_some(now);
        }
        if let Some(s) = ui.shown.get_mut(i) {
            *s = Some(Shown { view, gpu });
        }
    }

    /// Show a locked group's `pair`, `members`' slots at one clip time,
    /// both or neither ([`show_pair_over`]): `None` when neither went up (a
    /// slot moved on, or its lock was busy), else whether a frame
    /// changed. Frames passed over count once for the pair, by member
    /// 0's, as skipped or dropped ([`put_up`](Self::put_up)).
    fn show_locked(
        &self,
        ui: &mut Ui,
        members: [usize; 2],
        pair: &[SlotView; 2],
        now: Instant,
        count: bool,
    ) -> Option<bool> {
        let slots = &self.shared.slots;
        let up = [0, 1].map(|k| ui.on_screen(members[k], &pair[k]));
        if up.iter().all(Option::is_some) {
            return Some(false);
        }
        // A member's frame on screen is shown already; the other's slot
        // goes from Ready to Shown, and back if its partner's can't.
        let gpus = show_pair_over(
            pair,
            up.clone(),
            |v| slots.try_show(v),
            |v| slots.unshow(v.index, v.word),
        )?;
        for (k, gpu) in gpus.into_iter().enumerate() {
            if up[k].is_none() {
                self.put_up(ui, members[k], pair[k], gpu, now, count && k == 0);
            }
        }
        Some(true)
    }

    /// A locked group's landings for the request the presenter waits for,
    /// each stream's in `picked`: put up as a pair, before the clock is
    /// set to them. `None` while they can't go up yet (a slot moved on).
    /// Landings of different times that no exact seek of both mends
    /// ([`relanding`](Self::relanding)) are left in `picked` to go up as
    /// they came under the test switch that keeps keyframe landings, its
    /// control. Otherwise, or with a member that failed the request
    /// (`None` in `picked`), the pair on screen stays up: `picked` loses
    /// both members' landings, and the request ends with nothing of the
    /// pair shown.
    fn land_locked(
        &self,
        ui: &mut Ui,
        members: [usize; 2],
        picked: &mut [Option<SlotView>],
        now: Instant,
    ) -> Option<bool> {
        match members.map(|m| picked.get(m).copied().flatten()) {
            [Some(a), Some(b)] if a.frame.time == b.frame.time => {
                self.show_locked(ui, members, &[a, b], now, false)
            }
            [Some(_), Some(_)] if ui.lock_test.no_later_landing => Some(false),
            _ => {
                for m in members {
                    if let Some(p) = picked.get_mut(m) {
                        *p = None;
                    }
                }
                Some(false)
            }
        }
    }

    /// Show each stream's `views[i]` at once (an instant step's frames),
    /// a locked group's members as a pair, both or neither, and only at
    /// one clip time. Whether a frame changed.
    fn show_each(&self, ui: &mut Ui, views: &[SlotView], now: Instant) -> bool {
        let locked = ui.locked().filter(|m| m.iter().all(|&i| i < views.len()));
        let mut changed = false;
        for (i, v) in views.iter().enumerate() {
            if !locked.is_some_and(|m| m.contains(&i)) {
                changed |= self.show(ui, i, v, now, false);
            }
        }
        if let Some(members) = locked {
            let pair = members.map(|i| views[i]);
            if pair[0].frame.time == pair[1].frame.time {
                changed |= self
                    .show_locked(ui, members, &pair, now, false)
                    .unwrap_or(false);
            }
        }
        changed
    }

    /// Keep playback to the span: once a play crosses its end, pause on
    /// the frame before it, or with `looping` seek back to its start and
    /// play on; backwards, once it crosses the start, pause there, or with
    /// `looping` go on from the last frame. A play that a seek put past
    /// the end (backwards, before the start) plays on, to the stream's
    /// end or start.
    fn check_span(&self, ui: &mut Ui, t: Time, now: Instant) {
        let prev = if ui.clock.is_running() {
            // A present's time is ahead of the clock by the latency and
            // the A/V offset, so the first may already be past the end
            // (a play from just before it, or a loop shorter than that).
            let first = ui.clock.time_at(now).min(t);
            Some(ui.span_prev.replace(t).unwrap_or(first))
        } else {
            // Stopped, the time it will play from: a play that starts just
            // before the end crosses it even if its first present comes
            // late.
            ui.span_prev = Some(t);
            None
        };
        let (Some(span), Some(prev)) = (ui.span, prev) else {
            return;
        };
        if !ui.rate.is_positive() {
            if prev < span.start || t >= span.start {
                return;
            }
            if span.looping && span.end > span.start {
                let last = span
                    .end
                    .checked_sub(Time::seconds(
                        Rational::new(1, 1_000_000_000).unwrap_or(Rational::ZERO),
                    ))
                    .unwrap_or(span.start)
                    .max(span.start);
                self.seek_with(ui, last, SeekMode::Exact, now);
                return;
            }
            Self::pause_ui(&self.shared, ui, now);
            ui.clock.set(span.start, now);
            ui.span_prev = None;
            self.shared.event(PlayerEvent::Ended);
            return;
        }
        if prev >= span.end || t < span.end {
            return;
        }
        // At or past the stream's end, check_end stops it on its last
        // frame, which it knows.
        if ui
            .view
            .first()
            .and_then(|v| v.end)
            .is_some_and(|end| span.end >= end)
        {
            return;
        }
        if span.looping {
            self.seek_with(ui, span.start, SeekMode::Exact, now);
            return;
        }
        Self::pause_ui(&self.shared, ui, now);
        // The frame on screen just before the end is the last that starts
        // before it.
        let before = span
            .end
            .checked_sub(Time::seconds(
                Rational::new(1, 1_000_000_000).unwrap_or(Rational::ZERO),
            ))
            .unwrap_or(span.start)
            .max(span.start);
        ui.clock.set(before, now);
        ui.span_prev = None;
        ui.at_end = true;
        self.shared.event(PlayerEvent::Ended);
    }

    /// Playing backwards, stop on the first frame once the clock passes
    /// the stream's start (a span's start is [`check_span`]'s, crossed).
    ///
    /// [`check_span`]: Self::check_span
    fn check_start(&self, ui: &mut Ui, t: Time, now: Instant) {
        if !ui.clock.is_running() || t >= Time::ZERO {
            return;
        }
        Self::pause_ui(&self.shared, ui, now);
        ui.clock.set(Time::ZERO, now);
        ui.span_prev = None;
        self.shared.event(PlayerEvent::Ended);
    }

    /// The span playback keeps to, or none for the whole source. An open
    /// clears it.
    pub fn set_span(&self, span: Option<PlaySpan>) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        if ui.span != span {
            ui.span = span;
            ui.span_prev = None;
        }
    }

    /// Pause at the end, once the clock passes the first stream's, or for
    /// a locked pair the end of the member that ends first
    /// ([`end_of`](Self::end_of)), on its last frame: one whose upload
    /// came too late for its time comes up once it is uploaded. Before
    /// decoding reached the end (the end is the container's duration), a
    /// frame's length before it, as the frame on screen lasts.
    fn check_end(&self, ui: &mut Ui, t: Time, now: Instant) {
        if !ui.clock.is_running() {
            return;
        }
        let Some((stream, end, last)) = Self::end_of(ui) else {
            return;
        };
        if t >= end {
            if let Some(span) = ui.span.filter(|s| s.looping) {
                self.seek_with(ui, span.start, SeekMode::Exact, now);
                return;
            }
            Self::pause_ui(&self.shared, ui, now);
            let shown = ui.shown.get(stream).and_then(|s| s.as_ref());
            let at = last.or_else(|| {
                let f = shown?.view.frame;
                let before = f.duration.and_then(|d| end.checked_sub(d).ok());
                Some(before.map_or(f.time, |b| b.max(f.time)))
            });
            if let Some(at) = at {
                ui.clock.set(at, now);
            }
            ui.at_end = true;
            self.shared.event(PlayerEvent::Ended);
        }
    }

    /// The stream whose end ends playback, with that end and its last
    /// frame's time once decoding reached it: the first stream, or for a
    /// locked pair the member that ends first, so that a lens with fewer
    /// frames ends the pair on its last (M3 plan section 9).
    fn end_of(ui: &Ui) -> Option<(usize, Time, Option<Time>)> {
        if ui.lock == Some(LockStatus::Locked) {
            ui.view
                .iter()
                .enumerate()
                .filter_map(|(i, v)| Some((i, v.end?, v.last)))
                .min_by_key(|&(_, end, _)| end)
        } else {
            let v = ui.view.first()?;
            Some((0, v.end?, v.last))
        }
    }

    /// The clock's time once `target`'s frames are up: a landing's own
    /// time for a step, a landing after the time asked for, or one that
    /// says it isn't the frame shown there (past the end, short of
    /// damage, a keyframe); else the time asked for. Of the first stream
    /// that landed, or for a locked pair the earliest of its members'
    /// (M3 plan section 9), so that a lens that landed short sets it,
    /// a member that failed the request
    /// ([`failed_landings`](Self::failed_landings)) on its last frame.
    fn landing_time(ui: &Ui, target: Target) -> Option<Time> {
        let failed = Self::failed_landings(ui, target);
        let mut times = ui
            .view
            .iter()
            .filter_map(|s| s.landed.filter(|l| l.id == target.id))
            .map(|l| {
                if target.step.is_some()
                    || l.time > target.at
                    || matches!(
                        l.exactness,
                        Some(
                            Exactness::AfterLast
                                | Exactness::Truncated { .. }
                                | Exactness::KeyframeOnly
                        )
                    )
                {
                    l.time
                } else {
                    target.at
                }
            });
        if ui.lock == Some(LockStatus::Locked) {
            times.chain(failed).min()
        } else {
            times.next()
        }
    }

    /// A locked pair's members that failed `target`, each taken as landed
    /// on its last frame: the pair then lands where a lens that is short
    /// does, not where the live member landed (M3 plan section 9), whether
    /// the failure lies at or past the end it set (the time asked for, or
    /// a time another member landed on, lies at or past it) or short of
    /// it (amendment 6's open, which amendment 12 hands to M3.11). None
    /// under the test switch `no_failed_landing`; under
    /// `no_short_landing`, only those at or past their end.
    fn failed_landings(ui: &Ui, target: Target) -> Vec<Time> {
        let Some(members) = ui.locked().filter(|_| !ui.lock_test.no_failed_landing) else {
            return Vec::new();
        };
        let views = || members.iter().filter_map(|&m| ui.view.get(m));
        let reach = views()
            .filter_map(|v| v.landed.filter(|l| l.id == target.id))
            .map(|l| l.time)
            .fold(target.at, Time::max);
        let short_too = !ui.lock_test.no_short_landing;
        views()
            .filter(|v| v.failed_request == Some(target.id))
            .filter_map(|v| v.last.zip(v.end))
            .filter(|&(_, end)| short_too || end <= reach)
            .map(|(last, _)| last)
            .collect()
    }

    /// For a locked pair whose members landed `target` on frames of
    /// different times, a member that failed it counted as landed on its
    /// last frame ([`failed_landings`](Self::failed_landings)),
    /// the time both seek to exactly first (M3 plan section 9): after a
    /// step, or an exact seek whose earlier landing lies before its time,
    /// the earlier, where a lens with fewer frames ran out or a member's
    /// failure ended the pair (a seek to it then lands both on one frame,
    /// or one lens earlier still, so the seeks end); after a keyframe
    /// seek, or an exact seek whose landings both lie at or after its
    /// time, the later, unless the test switch `no_later_landing` keeps
    /// such landings (each such seek goes later than the last, so they
    /// end too). `None` otherwise: landings at one time, or none to mend.
    fn relanding(ui: &Ui, target: Target) -> Option<Time> {
        let members = ui.locked()?;
        let mut times: Vec<Time> = members
            .iter()
            .filter_map(|&m| ui.view.get(m)?.landed.filter(|l| l.id == target.id))
            .map(|l| l.time)
            .collect();
        times.extend(Self::failed_landings(ui, target));
        let (&first, &later) = (times.iter().min()?, times.iter().max()?);
        if first == later {
            return None;
        }
        let later = (!ui.lock_test.no_later_landing).then_some(later);
        match target.mode {
            SeekMode::Exact if target.step.is_some() || first < target.at => Some(first),
            SeekMode::Exact | SeekMode::Keyframe => later,
        }
    }

    /// The audio output's numbers, while a file with audio is open and
    /// the presenter has taken its clock. Never waits.
    pub fn audio_stats(&self) -> Option<spherecut_audio::OutputStats> {
        let ui = self.ui.try_borrow().ok()?;
        ui.audio.as_ref()?.stats()
    }

    /// The player's state. Never waits: when the threads' status is
    /// locked, their part is the copy from before.
    pub fn snapshot(&self) -> PlayerSnapshot {
        let status = self.shared.try_status();
        self.snapshot_from(status.as_deref())
    }

    /// [`snapshot`](Self::snapshot), waiting for the status lock: the
    /// negative control of the UI thread's guard (M1 plan section 8.6),
    /// which must panic on a marked thread.
    #[doc(hidden)]
    #[track_caller]
    pub fn snapshot_blocking(&self) -> PlayerSnapshot {
        let status = self.shared.status();
        self.snapshot_from(Some(&status))
    }

    fn snapshot_from(&self, status: Option<&Status>) -> PlayerSnapshot {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return PlayerSnapshot::default();
        };
        let ui = &mut *ui;
        let now = Instant::now();
        let shared = &self.shared;
        let mut s = std::mem::take(&mut ui.snapshot);
        s.fresh = status.is_some();
        if let Some(st) = status {
            s.budget = st.budget;
            s.gpu_error = st.gpu_error.clone();
            s.import_refused = st.import_refused.clone();
            s.memory = st.memory;
            s.streams = st.streams.clone();
            s.has_audio = st.audio.is_some();
            s.lock = st.lock.as_ref().map(|g| LockSnapshot {
                status: g.status,
                base: None,
                until: g.until,
            });
            ui.snapshot_epoch = st.epoch;
        }
        s.epoch = ui.epoch;
        let current = ui.snapshot_epoch == ui.epoch;
        if !current {
            s.streams.clear();
            s.has_audio = false;
            s.lock = None;
        }
        s.path = ui.path.clone();
        s.playing = ui.clock.is_running();
        s.want_play = ui.want_play;
        s.at_end = ui.at_end;
        s.rate = ui.rate;
        s.behind = ui.behind;
        s.clock = ui.clock.time_at(now);
        s.shown = ui
            .shown
            .iter()
            .map(|x| x.as_ref().map(|x| x.view.frame))
            .collect();
        if let Some(c) = shared.cache.try_stats() {
            s.cache = Some(c);
        }
        // The group base, as the cache last told it.
        if let Some(lock) = s.lock.as_mut() {
            lock.base = s.cache.and_then(|c| c.base);
        }
        s.slots = shared.slots.stats();
        s.perf = shared.perf.snapshot();
        s.state = if ui.path.is_none() {
            PlayState::Empty
        } else if !current || s.streams.is_empty() {
            PlayState::Opening
        } else if s.streams.iter().all(|x| x.error.is_some()) {
            PlayState::Failed
        } else if s.streams.iter().any(|x| !x.opened && x.error.is_none()) {
            PlayState::Opening
        } else if ui.target.is_some() || ui.preroll {
            PlayState::Seeking
        } else if s.playing {
            PlayState::Playing
        } else {
            PlayState::Paused
        };
        ui.snapshot = s.clone();
        s
    }

    /// What happened since the last call, oldest first. Never waits.
    pub fn events(&self) -> Vec<PlayerEvent> {
        let mut out = Vec::new();
        while let Ok(e) = self.events.try_recv() {
            out.push(e);
        }
        out
    }

    /// New settings: the budget and the window ahead at once (on the
    /// upload thread), the slot count as slots come free, the decoder for
    /// the next open, the A/V offset from the next frame.
    pub fn set_config(&self, config: PlayerConfig) {
        let Ok(mut ui) = self.ui.try_borrow_mut() else {
            return;
        };
        if config.cache != ui.config.cache {
            let _ = self.upload.send(UploadCommand::Budget(config.cache));
        }
        if config.ahead != ui.config.ahead {
            let _ = self.upload.send(UploadCommand::Ahead(config.ahead));
        }
        self.shared.slots.set_active(config.gpu_slots);
        ui.config = config;
    }

    pub fn config(&self) -> PlayerConfig {
        self.ui
            .try_borrow()
            .map(|ui| ui.config.clone())
            .unwrap_or_default()
    }

    /// A test's hook: the next `n` slot allocations fail as the GPU having
    /// no memory for them (`RenderError::OutOfMemory`), each slot then
    /// dropped for good, as [`PlayerEvent::SlotDropped`] says. While a
    /// failure is planted, a slot the upload thread claims has its GPU
    /// frame made again rather than reused, so that slots die mid-play
    /// too. Never waits.
    #[doc(hidden)]
    pub fn fail_slot_allocations(&self, n: u64) {
        self.shared.slot_faults.store(n, Ordering::Release);
        self.shared.cache.notify();
    }

    /// A test's hook, its controls' switch: with `on`, a decode worker
    /// that reached its stream's end or failed stays idle after a seek or
    /// a step the frame cache answers, and after a failure takes its
    /// decoder to be at the last frame it handed out, as before a request
    /// the cache answered could take it on from there. Never waits.
    #[doc(hidden)]
    pub fn old_idle_rule(&self, on: bool) {
        self.shared.old_idle.store(on, Ordering::Release);
    }

    /// A test's hook, the switch of the project review's F044's control:
    /// with `on`, a landing's preroll and the upload thread's quota keep
    /// the rule from before the frames a preroll waits for came from the
    /// slots free for each stream. Never waits.
    #[doc(hidden)]
    pub fn old_preroll_rule(&self, on: bool) {
        self.shared.old_preroll.store(on, Ordering::Release);
    }

    /// The GPU slots, for the viewer's paint callbacks and the tests.
    pub fn slots(&self) -> &Arc<SlotRing> {
        &self.shared.slots
    }

    pub fn cache(&self) -> &Arc<FrameCache> {
        &self.shared.cache
    }

    pub fn perf(&self) -> &Arc<PerfStats> {
        &self.shared.perf
    }

    /// Stop every thread, and return at once: the threads end on their
    /// own, within a frame or a read. [`join`](Self::join) waits for them.
    pub fn begin_shutdown(&self) {
        let shared = &self.shared;
        if shared.shutdown.swap(true, Ordering::AcqRel) {
            return;
        }
        shared.stop.shutdown();
        shared.opens.shutdown();
        if let Ok(mut ui) = self.ui.try_borrow_mut() {
            for w in ui.workers.drain(..) {
                let _ = w.send(Command::Close);
            }
            ui.clock.pause(Instant::now());
        }
        shared.cache.notify();
    }

    /// Shut down, and wait as long as `budget` for every thread to end.
    /// Blocks: off the UI thread (after eframe's `run_native` returns, or
    /// in a headless caller).
    #[track_caller]
    pub fn join(self, budget: Duration) -> ShutdownReport {
        may_block("joining the player's threads");
        self.begin_shutdown();
        let start = Instant::now();
        let deadline = start + budget;
        let mut report = ShutdownReport::default();
        let mut running: Vec<(String, JoinHandle<()>)> = Vec::new();
        loop {
            while let Ok(h) = self.handles.try_recv() {
                running.push(h);
            }
            let mut i = 0;
            while i < running.len() {
                if running[i].1.is_finished() {
                    let (name, handle) = running.swap_remove(i);
                    match handle.join() {
                        Ok(()) => report.joined.push(name),
                        Err(_) => report.panicked.push(name),
                    }
                } else {
                    i += 1;
                }
            }
            // Every thread that could start another has ended, and sent
            // its handles before it did.
            if running.is_empty() {
                match self.handles.try_recv() {
                    Ok(h) => {
                        running.push(h);
                        continue;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        report.still_running = running.into_iter().map(|(name, _)| name).collect();
        report.took = start.elapsed();
        if !report.is_clean() {
            tracing::warn!(
                "player shutdown: {:?} still running, {:?} panicked",
                report.still_running,
                report.panicked
            );
        }
        report
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.begin_shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_is_send() {
        fn send<T: Send>() {}
        send::<Player>();
    }

    /// The cases the preroll's rule is held to, as (live slots, streams).
    const PREROLL_CASES: [(usize, usize); 9] = [
        (2, 2),
        (3, 2),
        (4, 2),
        (5, 2),
        (6, 2),
        (2, 1),
        (3, 1),
        (4, 1),
        (6, 3),
    ];

    /// a538778's rule, before the project review's F044, kept for the
    /// control: the stream's share of the slots, at least 2, less its
    /// frame on screen, and at most [`PREROLL_FRAMES`].
    fn old_need(active: usize, streams: usize) -> usize {
        let share = (active / streams).max(2);
        PREROLL_FRAMES.min(share - 1)
    }

    /// Whether `need` fits every case: at most [`PREROLL_FRAMES`], every
    /// stream's frame on screen and the frames waited for after it in the
    /// live slots, and `quota` (the upload's, with its streams' live slots,
    /// its streams and whether it waits) outside its waiting case bringing
    /// a stream that many or more, at a538778's number. The last clause,
    /// with the slots', implies the one before it (a quota at a538778's
    /// ⌊active / streams⌋ holds the 1 + need frames that fit the slots),
    /// which stands for the day a538778's number is let go. The first case
    /// that doesn't, in words.
    fn fits(
        need: fn(usize, usize) -> usize,
        quota: fn(usize, usize, bool) -> usize,
    ) -> Result<(), String> {
        for (active, streams) in PREROLL_CASES {
            let n = need(active, streams);
            let quota = quota(active, streams, false);
            let old = (active / streams).max(2);
            if n > PREROLL_FRAMES {
                return Err(format!("({active}, {streams}): a need of {n}"));
            }
            if streams * (1 + n) > active {
                return Err(format!(
                    "({active}, {streams}): {streams} × (1 + {n}) frames on {active} slots"
                ));
            }
            if quota < 1 + n {
                return Err(format!(
                    "({active}, {streams}): a quota of {quota} brings fewer than the 1 + {n} \
                     frames the preroll waits for"
                ));
            }
            if quota != old {
                return Err(format!(
                    "({active}, {streams}): a quota of {quota} for a need of {n}, where \
                     a538778's was {old}"
                ));
            }
        }
        Ok(())
    }

    /// The frames a preroll waits for come from the slots free for each
    /// stream (the project review's F044), and the upload's quota brings
    /// them; the cases the review named give their own needs. Controls:
    /// a538778's rule asks for a frame at (2, 2) and (3, 2) that no slot
    /// is free to hold; the upload's waiting quota of 1 taken outside its
    /// case is off a538778's number at (2, 2); and a quota one short at
    /// (4, 2), at a538778's number elsewhere, brings fewer frames than the
    /// preroll waits for there.
    #[test]
    fn the_preroll_need_is_what_the_free_slots_hold() {
        use crate::upload::quota;
        use spherecut_testkit::control::must_fail;

        fits(preroll_need, quota).unwrap();
        for ((active, streams), want) in [((3, 2), 0), ((4, 2), 1), ((6, 2), 2), ((4, 1), 2)] {
            assert_eq!(preroll_need(active, streams), want, "({active}, {streams})");
        }
        assert_eq!(preroll_need(4, 0), 0, "no streams");
        assert_eq!(quota(3, 2, true), 1, "the waiting case");

        let why = must_fail("a538778's rule", fits(old_need, quota));
        assert!(why.starts_with("(2, 2): 2 × (1 + 1)"), "{why}");
        let why = must_fail(
            "the waiting quota outside its case",
            fits(preroll_need, |a, s, _| quota(a, s, true)),
        );
        assert!(
            why.starts_with("(2, 2): a quota of 1 for a need of 0"),
            "{why}"
        );
        let why = must_fail(
            "a quota one short at (4, 2)",
            fits(preroll_need, |a, s, w| match (a, s) {
                (4, 2) => quota(a, s, w) - 1,
                _ => quota(a, s, w),
            }),
        );
        assert!(
            why.starts_with("(4, 2): a quota of 1 brings fewer than the 1 + 1"),
            "{why}"
        );
    }

    #[test]
    fn a_playhead_the_cache_was_too_busy_for_asks_for_a_repaint() {
        use std::sync::atomic::AtomicUsize;

        use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
        use spherecut_core::{FrameRate, ManualClock};
        use spherecut_synth::fake::{SyntheticBackend, SyntheticClip};

        // The repaints asked for on this thread, the presenter's; the
        // upload thread asks for its own as frames come up.
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        let me = std::thread::current().id();
        let clock = Arc::new(ManualClock::new(FrameRate::FPS_30.frame_duration()));
        let gpu = spherecut_render::Gpu::headless(&spherecut_render::AdapterChoice::Cpu)
            .expect("lavapipe");
        let backend = SyntheticBackend::new(SyntheticClip {
            frames: 30,
            ..SyntheticClip::default()
        });
        let parts = PlayerParts {
            repaint: Some(Arc::new(move || {
                if std::thread::current().id() == me {
                    counter.fetch_add(1, Ordering::SeqCst);
                }
            })),
            ..PlayerParts::new(Arc::new(backend), gpu, clock.clone())
        };
        let config = PlayerConfig {
            decoder: DecoderPreference::Software,
            ..PlayerConfig::default()
        };
        let player = Player::new(parts, config).expect("a player");
        player.open("clip.synthetic".into());
        let start = Instant::now();
        while player.present(Instant::now()).is_none() {
            assert!(start.elapsed() < Duration::from_secs(20), "no first frame");
            std::thread::sleep(Duration::from_millis(1));
        }
        // Half a frame on, paused: the same frame stays up, and nothing
        // but the playhead changes, so a GUI would draw no other frame.
        let half = Time::seconds(Rational::new(1, 60).expect("1/60"));
        clock.set(half, Instant::now());
        let before = player.cache().playhead();
        let asked_before = asked.load(Ordering::SeqCst);
        {
            let _held = player.cache().hold_lock();
            mark_ui_thread_with(OnBlock::Panic);
            let shown = player.present(Instant::now());
            unmark_ui_thread();
            assert!(shown.is_some());
        }
        assert_eq!(player.cache().playhead(), before);
        assert_eq!(
            asked.load(Ordering::SeqCst),
            asked_before + 1,
            "a lost playhead asked for no repaint"
        );
        // The next frame gives it.
        let start = Instant::now();
        while player.cache().playhead() != half {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the playhead stayed"
            );
            let _ = player.present(Instant::now());
            std::thread::sleep(Duration::from_millis(1));
        }
        join(player);
    }

    /// Shut `player` down, failing with the report unless every thread
    /// ends in 10 s: under load the upload thread on lavapipe takes a
    /// while (tests/common's `JOIN`).
    fn join(player: Player) {
        let report = player.join(Duration::from_secs(10));
        assert!(report.is_clean(), "{report:?}");
    }

    #[test]
    fn two_streams_land_with_a_slot_dead() {
        use spherecut_core::{FrameRate, ManualClock};
        use spherecut_synth::fake::{SyntheticBackend, SyntheticClip};

        // Four slots, one of them dead before the open (risk 11: playback
        // goes on with one fewer). Two streams' frames on screen and the
        // two new ones need four, so each stream's goes up as it comes.
        let rate = FrameRate::FPS_30;
        let at = |k: i64| rate.frame_to_time(k).expect("a frame time");
        let gpu = spherecut_render::Gpu::headless(&spherecut_render::AdapterChoice::Cpu)
            .expect("lavapipe");
        let backend = SyntheticBackend::new(SyntheticClip {
            frames: 90,
            ..SyntheticClip::default()
        });
        let parts = PlayerParts::new(
            Arc::new(backend),
            gpu,
            Arc::new(ManualClock::new(rate.frame_duration())),
        );
        let config = PlayerConfig {
            cache: CacheBudget::Bytes(64 << 20),
            decoder: DecoderPreference::Software,
            ..PlayerConfig::default()
        };
        let player = Player::new(parts, config).expect("a player");
        let claim = player.shared.slots.claim().expect("a free slot");
        player.shared.slots.kill(claim);
        assert_eq!(player.slots().stats().active, 3);
        player.open_streams("two.synthetic".into(), vec![Some(0), Some(1)]);
        let shows = |k: i64| {
            let start = Instant::now();
            loop {
                let shown = player
                    .present(Instant::now())
                    .map(|p| p.frames.iter().map(|f| f.frame.pts).collect::<Vec<_>>());
                if shown.as_deref() == Some(&[k, k][..]) {
                    return;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "frame {k} never came up: showing {shown:?}, slots {:?}",
                    player.slots().views()
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        shows(0);
        player.seek(at(40), SeekMode::Exact);
        shows(40);
        player.step(1);
        shows(41);
        player.step(-3);
        shows(38);
        join(player);
    }

    #[test]
    fn two_streams_keyframe_seek_back_with_a_slot_dead_and_the_cache_full() {
        use spherecut_core::{Clock, FrameRate, ManualClock};
        use spherecut_synth::fake::{SyntheticBackend, SyntheticClip};

        // Four slots, one dead, a 16-frame cache full after playing: a
        // keyframe seek back shows each stream's keyframe as it comes, and
        // the one up first must stay in the cache until the other is.
        let rate = FrameRate::FPS_30;
        let at = |k: i64| rate.frame_to_time(k).expect("a frame time");
        let frame = 64 * 32 * 3 / 2;
        let gpu = spherecut_render::Gpu::headless(&spherecut_render::AdapterChoice::Cpu)
            .expect("lavapipe");
        let backend = SyntheticBackend::new(SyntheticClip {
            frames: 120,
            frame_cost: Duration::from_millis(5),
            ..SyntheticClip::default()
        });
        let clock = Arc::new(ManualClock::new(rate.frame_duration()));
        let parts = PlayerParts::new(Arc::new(backend), gpu, clock.clone());
        let config = PlayerConfig {
            cache: CacheBudget::Bytes(16 * frame),
            decoder: DecoderPreference::Software,
            ..PlayerConfig::default()
        };
        let player = Player::new(parts, config).expect("a player");
        let claim = player.shared.slots.claim().expect("a free slot");
        player.shared.slots.kill(claim);
        assert_eq!(player.slots().stats().active, 3);
        player.open_streams("two.synthetic".into(), vec![Some(0), Some(1)]);
        let shows = |k: i64| {
            let start = Instant::now();
            loop {
                let shown = player
                    .present(Instant::now())
                    .map(|p| p.frames.iter().map(|f| f.frame.pts).collect::<Vec<_>>());
                if shown.as_deref() == Some(&[k, k][..]) {
                    return;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "frame {k} never came up: showing {shown:?}, slots {:?}",
                    player.slots().views()
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        shows(0);
        player.play();
        for k in 1..=60 {
            clock.set(at(k), Instant::now());
            shows(k);
        }
        player.pause();
        for (k, key) in [(45, 40), (29, 24), (21, 16)] {
            player.seek(at(k), SeekMode::Keyframe);
            shows(key);
        }
        join(player);
    }

    #[test]
    fn steps_that_supersede_a_seek_before_its_worker_starts_it_land() {
        use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
        use spherecut_core::{FrameRate, ManualClock};
        use spherecut_synth::fake::{SyntheticBackend, SyntheticClip};

        // With the cache's lock taken, as a busy thread takes it, the
        // seek's playhead can't reach the cache, and the steps supersede
        // the seek before its worker, busy filling the window, starts it.
        // The step must move the playhead itself: from 0, the frames it
        // decodes on from the keyframe would wait for room for good.
        let rate = FrameRate::FPS_30;
        let at = |k: i64| rate.frame_to_time(k).expect("a frame time");
        let gpu = spherecut_render::Gpu::headless(&spherecut_render::AdapterChoice::Cpu)
            .expect("lavapipe");
        let backend = SyntheticBackend::new(SyntheticClip {
            frames: 240,
            frame_cost: Duration::from_millis(30),
            ..SyntheticClip::default()
        });
        let clock = Arc::new(ManualClock::new(rate.frame_duration()));
        let parts = PlayerParts::new(Arc::new(backend), gpu, clock);
        let config = PlayerConfig {
            decoder: DecoderPreference::Software,
            ..PlayerConfig::default()
        };
        let player = Player::new(parts, config).expect("a player");
        player.open("clip.synthetic".into());
        let shows = |k: i64| {
            let start = Instant::now();
            loop {
                let shown = player
                    .present(Instant::now())
                    .map(|p| p.frames[0].frame.pts);
                if shown == Some(k) {
                    return;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "frame {k} never came up: showing {shown:?}, cache {:?}",
                    player.cache().stats()
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        shows(0);
        {
            let _held = player.cache().hold_lock();
            mark_ui_thread_with(OnBlock::Panic);
            player.seek(at(213), SeekMode::Keyframe);
            player.step(1);
            player.step(1);
            unmark_ui_thread();
        }
        shows(210);
        join(player);
    }

    #[test]
    fn a_step_during_a_keyframe_seek_goes_on_from_where_the_seek_lands() {
        use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
        use spherecut_core::{FrameRate, ManualClock};
        use spherecut_synth::fake::{SyntheticBackend, SyntheticClip};

        // Keyframe 112 on screen and 115 in the cache, with the frame
        // after it: a keyframe seek to 115 lands on 115, from the cache,
        // and a step of 3 made before it lands goes on from there, to 118,
        // not from 112 on screen, which a keyframe seek to 115 would
        // decode from. With the cache's lock taken, as a busy thread takes
        // it, the seek can't land before the step, and 112 stays up
        // meanwhile: the lock tests' mixed run took it for the seek's
        // landing and wanted 115 ("never landed").
        let rate = FrameRate::FPS_30;
        let at = |k: i64| rate.frame_to_time(k).expect("a frame time");
        let gpu = spherecut_render::Gpu::headless(&spherecut_render::AdapterChoice::Cpu)
            .expect("lavapipe");
        let backend = SyntheticBackend::new(SyntheticClip {
            frames: 240,
            frame_cost: Duration::from_millis(1),
            ..SyntheticClip::default()
        });
        let clock = Arc::new(ManualClock::new(rate.frame_duration()));
        let parts = PlayerParts::new(Arc::new(backend), gpu, clock);
        let config = PlayerConfig {
            decoder: DecoderPreference::Software,
            ..PlayerConfig::default()
        };
        let player = Player::new(parts, config).expect("a player");
        player.open("clip.synthetic".into());
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !done() {
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "{what} never came: {:?}",
                    player.snapshot()
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let shows = |k: i64| {
            wait(&format!("frame {k}"), &|| {
                let shown = player
                    .present(Instant::now())
                    .map(|p| p.frames[0].frame.pts);
                shown == Some(k) && player.snapshot().state == PlayState::Paused
            });
        };
        shows(0);
        player.seek(at(112), SeekMode::Exact);
        shows(112);
        // The cache can tell 115 is the frame shown at its time once it
        // holds 116 linked after it; till then the seek lands on 112.
        wait("frame 115 in the cache", &|| {
            player
                .cache()
                .frame_at(0, at(115))
                .is_some_and(|f| f.time == at(115))
        });
        let (shown, state) = {
            let _held = player.cache().hold_lock();
            mark_ui_thread_with(OnBlock::Panic);
            player.seek(at(115), SeekMode::Keyframe);
            let shown = player
                .present(Instant::now())
                .map(|p| p.frames[0].frame.pts);
            let state = player.snapshot().state;
            player.step(3);
            unmark_ui_thread();
            (shown, state)
        };
        assert_eq!((shown, state), (Some(112), PlayState::Seeking));
        shows(118);
        join(player);
    }

    #[test]
    fn a_seek_decoded_after_a_step_the_cache_answered_goes_on_from_its_own_landing() {
        use spherecut_core::{FrameRate, ManualClock};
        use spherecut_synth::fake::{SyntheticBackend, SyntheticClip};

        // A step the cache answers leaves decoding to go on from the end
        // of the run it found. A seek that came while the step landed,
        // decoded before the worker went on, goes on from its own landing:
        // the lock tests' plays asked for during a seek found a lens's
        // worker gone on from an old run's end instead, and the frames
        // after the landing never decoded ("a play's clock never
        // started"). The step lands on 103 of the run from 100 to 129,
        // the clip's last frame, and the seek to 60 after it finds nothing
        // held (the open's frames end at 31): gone on from 129, the worker
        // would find the end and stop, and 61 never come.
        let rate = FrameRate::FPS_30;
        let at = |k: i64| rate.frame_to_time(k).expect("a frame time");
        let gpu = spherecut_render::Gpu::headless(&spherecut_render::AdapterChoice::Cpu)
            .expect("lavapipe");
        let backend = SyntheticBackend::new(SyntheticClip {
            frames: 130,
            frame_cost: Duration::from_millis(1),
            ..SyntheticClip::default()
        });
        let clock = Arc::new(ManualClock::new(rate.frame_duration()));
        let parts = PlayerParts::new(Arc::new(backend), gpu, clock);
        let config = PlayerConfig {
            decoder: DecoderPreference::Software,
            ..PlayerConfig::default()
        };
        let player = Player::new(parts, config).expect("a player");
        player.open("clip.synthetic".into());
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let start = Instant::now();
            while !done() {
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "{what} never came: {:?}",
                    player.snapshot()
                );
                std::thread::sleep(Duration::from_millis(1));
            }
        };
        let shows = |k: i64| {
            wait(&format!("frame {k}"), &|| {
                let shown = player
                    .present(Instant::now())
                    .map(|p| p.frames[0].frame.pts);
                shown == Some(k) && player.snapshot().state == PlayState::Paused
            });
        };
        let stream = || player.snapshot().streams.first().cloned();
        shows(0);
        player.seek(at(100), SeekMode::Exact);
        shows(100);
        // Decoded on to the clip's end, and idle there.
        wait("frames 100 to 129 in the cache", &|| {
            player.cache().get(0, at(129)).is_some()
                && stream().is_some_and(|s| s.newest == Some(at(129)))
        });
        std::thread::sleep(Duration::from_millis(50));
        let started = stream().map_or(0, |s| s.seeks.started);
        // The step's worker held at the cache's lock once it has started,
        // then at the status's, which its landing takes last, until the
        // seek is asked for.
        let status = player.shared.status();
        player.step(3);
        let cache = player.cache().hold_lock();
        drop(status);
        wait("the step's start", &|| {
            stream().is_some_and(|s| s.seeks.started > started)
        });
        let status = player.shared.status();
        drop(cache);
        wait("the step's playhead at 103", &|| {
            player.cache().stats().playhead == at(103)
        });
        std::thread::sleep(Duration::from_millis(50));
        player.seek(at(60), SeekMode::Exact);
        drop(status);
        shows(60);
        wait("frame 61 in the cache", &|| {
            player.cache().get(0, at(61)).is_some()
        });
        let seeks = stream().map(|s| s.seeks);
        assert_eq!(
            seeks.map(|s| (s.started, s.decoded, s.from_cache)),
            Some((started + 2, 3, 0)),
            "the step started, and the seek to 60 decoded: {seeks:?}"
        );
        join(player);
    }

    #[test]
    fn zero_copy_is_vulkan_unless_a_1_or_a_0_says_otherwise() {
        let env = |v: Option<&'static str>| {
            move |k: &str| {
                (k == ZERO_COPY_ENV)
                    .then_some(v)
                    .flatten()
                    .map(String::from)
            }
        };
        assert_eq!(zero_copy_from_env(env(Some("1"))), ZeroCopy::All);
        assert_eq!(zero_copy_from_env(env(Some(" 1\n"))), ZeroCopy::All);
        assert_eq!(zero_copy_from_env(env(Some("0"))), ZeroCopy::Off);
        assert_eq!(zero_copy_from_env(env(Some(" 0 "))), ZeroCopy::Off);
        for v in [None, Some(""), Some("yes"), Some("true"), Some("2")] {
            assert_eq!(zero_copy_from_env(env(v)), ZeroCopy::Vulkan, "{v:?}");
        }
        assert_eq!(PlayerConfig::default().zero_copy, ZeroCopy::Vulkan);
        assert!(ZeroCopy::Vulkan.vulkan() && !ZeroCopy::Vulkan.dmabuf());
        assert!(ZeroCopy::All.vulkan() && ZeroCopy::All.dmabuf());
        assert!(!ZeroCopy::Off.vulkan() && !ZeroCopy::Off.dmabuf());
        // The cap leaves room in the pool for the frames on their way.
        assert_eq!(SURFACE_CAP, 16);
    }

    #[test]
    fn a_set_budget_shrinks_too_when_memory_is_short() {
        // 512 MiB available, under the 1 GiB of pressure: a recheck sets
        // a quarter of it, 128 MiB, below the 256 MiB set (D34).
        fn short() -> AutoBudget {
            AutoBudget {
                bytes: AUTO_MIN,
                mem_available: Some(512 << 20),
                cgroup_room: None,
            }
        }
        let gpu = spherecut_render::Gpu::headless(&spherecut_render::AdapterChoice::Cpu)
            .expect("lavapipe");
        let parts = PlayerParts::new(
            Arc::new(spherecut_media::backend::FfmpegBackend::new()),
            gpu,
            Arc::new(spherecut_core::ManualClock::new(
                spherecut_core::FrameRate::FPS_30.frame_duration(),
            )),
        );
        let config = PlayerConfig {
            cache: CacheBudget::Bytes(256 << 20),
            ..PlayerConfig::default()
        };
        let player = Player::with_memory(parts, config, short).expect("a player");
        let start = Instant::now();
        while player.cache().stats().budget != 128 << 20 {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the budget stayed {}",
                player.cache().stats().budget
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let status = player.shared.status().budget.expect("a budget");
        assert_eq!(status.auto, Some(short()));
        join(player);
    }
}
