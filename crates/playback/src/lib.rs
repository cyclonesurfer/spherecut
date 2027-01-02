//! The headless playback engine (M1 plan section 8, DECISIONS D34): the
//! [`Player`] that the GUI's viewer, the Tier 2 benchmarks and M2's
//! export drive; its decode workers, one per video stream; the bounded
//! frame cache between them and the upload thread, and the budget it is
//! sized by; the GPU slots the upload thread fills and the presenter
//! shows from; a camera's two lenses locked into pairs ([`lock`], M3
//! plan section 9); the numbers the performance overlay, the smoke run
//! and the benchmarks read; and the [`SequencePlayer`], which plays a
//! sequence's cuts on two players and mixes its sound across them
//! ([`sequence`], m5-plan section 5, D123).
//!
//! Threads (plan section 8.1): the UI thread, which only sends commands
//! and reads with `try_lock` and atomics; a transient `open` worker per
//! file; `decode-v{i}` per stream; one `upload` thread; and, for a file
//! with audio, `audio-decode` and the output's (`audio-out`, or
//! `audio-null` with no device) from [`audio`]. A sequence player has
//! two players' threads and, with sound, `audio-mix` and its output's.
//!
//! No UI type is in here: the GUI, `spherecut render` and the Tier 2
//! benchmarks drive the same engine, the last two with no window
//! (DECISIONS D28).

#![forbid(unsafe_code)]

pub mod audio;
pub mod budget;
pub mod cache;
pub mod decoder;
pub mod lock;
pub mod perf;
pub mod player;
mod rate;
pub mod scrub;
pub mod sequence;
mod shared;
pub mod slots;
mod upload;
mod worker;

pub use audio::{
    AudioDevice, AudioOutput, AudioOutputFactory, DeviceAudio, PREROLL_AUDIO, PREROLL_LIMIT,
    PlayerThreads, PlayingAudio,
};
pub use budget::{AutoBudget, BudgetError, CacheBudget, auto_budget, read_auto_budget};
pub use cache::{CacheStats, FrameCache, Insert, MIN_FRAMES};
pub use decoder::{
    DecoderChoice, DecoderPreference, HwDecodeCheck, HwKeeper, HwPromise, HwSupport, StreamFormat,
};
pub use lock::{LockSnapshot, LockSpec, LockStatus, LockTest};
pub use perf::{
    Counter, DrainWaits, MemoryStats, PerfSnapshot, PerfStats, Stage, StageSummary, WAIT_BUCKETS,
};
pub use player::{
    PREROLL_FRAMES, PlaySpan, PlayState, Player, PlayerConfig, PlayerError, PlayerEvent,
    PlayerParts, PlayerSnapshot, Presented, SURFACE_CAP, ShownFrame, ShutdownReport,
    VAAPI_DRAIN_ENV, VaapiDrain, ZERO_COPY_ENV, ZeroCopy, vaapi_drain_from_env, zero_copy_from_env,
};
pub use sequence::{
    MediaOpen, OpenHow, SequenceEvent, SequencePlayer, SequencePresented, SequenceShown,
    SequenceSnapshot,
};
pub use shared::{BudgetStatus, Landed, Repaint, SeekCounts, StreamStatus};
pub use slots::{SlotFrame, SlotRing, SlotState, SlotStats, SlotView};
pub use upload::BUDGET_RECHECK;
