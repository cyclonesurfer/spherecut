//! The engine's numbers (M1 plan section 10): what the performance
//! overlay shows, what the smoke run writes to its JSON and what the
//! Tier 2 benchmarks report, from one source, so that they agree.
//!
//! Each [`Stage`] keeps its last [`RING`] samples in milliseconds, and
//! each [`Counter`] a running count. Every thread records into its own
//! stages (the decode worker its decode and download times, the upload
//! thread its upload times, the UI thread its frame and render times),
//! and anyone reads them, at any time. Recording and reading are atomic
//! stores and loads, never a lock: the UI thread records too, and reads
//! once a frame.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// Samples kept per stage: about 4 s of UI frames at 60 Hz, 8 s of
/// video frames at 30 fps.
pub const RING: usize = 256;

/// A timed step, in milliseconds per sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Decoding a frame, without its download (decode worker).
    Decode,
    /// Copying a frame from the device (decode worker; 0 in software).
    Download,
    /// Converting a frame swscale converts (decode worker).
    Convert,
    /// Copying planes in, recording and submitting (upload thread).
    UploadCpu,
    /// Ingest and mips on the GPU, from timestamps (upload thread).
    UploadGpu,
    /// Recording the projection (UI thread).
    RenderCpu,
    /// The projection on the GPU, from timestamps.
    RenderGpu,
    /// Between one UI frame and the next (UI thread).
    UiFrame,
    /// Between one video frame shown and the next (presenter).
    ShownInterval,
    /// How far the clock is from the shown frame's interval: 0 inside
    /// it, positive when the frame is late, negative when early
    /// (presenter).
    AvOffset,
    /// How far the clock's time a present is for, without the A/V
    /// offset, is past the end of the pair a locked group shows: 0 while
    /// the pair's interval holds it, never negative. Recorded at each
    /// present while the clock runs and the pair is locked, and at no
    /// other (presenter, M3 plan section 9).
    PairWait,
    /// Waiting for the pictures queued on a VA-API decoder's device: the
    /// drain before a frame's download, and with `picture` the drains
    /// after the packets sent for it (`VaapiDrain`, decode worker). Only
    /// a frame whose drains took some time records one; with the drain
    /// off, none does.
    Drain,
}

impl Stage {
    pub const ALL: [Stage; 12] = [
        Stage::Decode,
        Stage::Download,
        Stage::Convert,
        Stage::UploadCpu,
        Stage::UploadGpu,
        Stage::RenderCpu,
        Stage::RenderGpu,
        Stage::UiFrame,
        Stage::ShownInterval,
        Stage::AvOffset,
        Stage::PairWait,
        Stage::Drain,
    ];

    /// Its name in the smoke run's JSON and the benchmark reports.
    pub fn name(self) -> &'static str {
        match self {
            Stage::Decode => "decode",
            Stage::Download => "download",
            Stage::Convert => "convert",
            Stage::UploadCpu => "upload_cpu",
            Stage::UploadGpu => "upload_gpu",
            Stage::RenderCpu => "render_cpu",
            Stage::RenderGpu => "render_gpu",
            Stage::UiFrame => "ui_frame",
            Stage::ShownInterval => "shown_interval",
            Stage::AvOffset => "av_offset",
            Stage::PairWait => "pair_wait",
            Stage::Drain => "drain",
        }
    }
}

/// A running count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Counter {
    /// Frames the decoders made.
    FramesDecoded,
    /// Frames uploaded into GPU slots.
    FramesUploaded,
    /// Video frames shown.
    FramesShown,
    /// Frames passed over between two shown ones while playing (from run
    /// links, else from gaps in pts), beyond those [`Counter::Skipped`]
    /// counts: a locked pair's once a pair, by its member 0, and an
    /// unlocked player's once a stream.
    Dropped,
    /// Of the frames passed over between two shown ones while playing,
    /// those the presents' cadence passes over because the display
    /// presents slower than the clip: up to one fewer than the clip's
    /// frames in the median present interval, rounded up, at each present
    /// (none at or below the present rate, one for a 120 fps clip at
    /// 60 Hz). Counted as [`Counter::Dropped`] is, once a pair or once a
    /// stream.
    Skipped,
    /// Frames catch-up skipped in the decoder: each stream's decode
    /// worker adds its own, so a locked pair's count is its lenses' summed,
    /// not once a pair as [`Counter::Dropped`]'s is.
    DecodeDropped,
    /// UI frames over 1.5 times the median interval.
    Hitches,
    /// Seeks started, and of those, ones a newer one stopped.
    Seeks,
    SeeksSuperseded,
    /// Times a decode worker waited for room in the frame cache.
    CacheWaits,
    /// Times the audio ring ran dry while playing (slice 6).
    AudioUnderruns,
    /// Of the frames uploaded, those whose planes were imported as
    /// DMA-BUFs and copied on the GPU (slice 5b's path A), those copied
    /// out of the Vulkan decoder's images on the GPU (path B), and those
    /// left on the decoder's device that the GPU refused, which the
    /// upload thread downloaded instead.
    FramesImported,
    VulkanCopies,
    ImportsRefused,
    /// Draws of the viewer that projected its frame, and those that only
    /// encoded the projection already in its target (UI thread, section
    /// 7.3).
    Projected,
    EncodedOnly,
    /// Presents at which the player's streams show frames of different
    /// clip times, over every stream it shows, locked or not (presenter,
    /// M3 plan section 9). It compares the slots' time tags, not their
    /// pictures.
    UnpairedPresents,
    /// Times a locked group sought both lenses to the trailing lens's
    /// newest frame because no time both held lay ahead (the backstop of
    /// section 9).
    PairResyncs,
    /// Of the surfaces the VA-API drains synced, those not yet ready (a
    /// sync of 0.5 ms or more), those whose sync failed, and those a
    /// decoder forgot because it had seen more than it keeps (decode
    /// worker, [`Stage::Drain`]).
    DrainWaited,
    DrainErrors,
    DrainOverflow,
    /// Decoders opened that were asked to drain on a VA-API device and
    /// found no `vaSyncSurface` in the process to call, so drain nothing.
    DrainUnavailable,
}

impl Counter {
    pub const ALL: [Counter; 22] = [
        Counter::FramesDecoded,
        Counter::FramesUploaded,
        Counter::FramesShown,
        Counter::Dropped,
        Counter::Skipped,
        Counter::DecodeDropped,
        Counter::Hitches,
        Counter::Seeks,
        Counter::SeeksSuperseded,
        Counter::CacheWaits,
        Counter::AudioUnderruns,
        Counter::FramesImported,
        Counter::VulkanCopies,
        Counter::ImportsRefused,
        Counter::Projected,
        Counter::EncodedOnly,
        Counter::UnpairedPresents,
        Counter::PairResyncs,
        Counter::DrainWaited,
        Counter::DrainErrors,
        Counter::DrainOverflow,
        Counter::DrainUnavailable,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Counter::FramesDecoded => "frames_decoded",
            Counter::FramesUploaded => "frames_uploaded",
            Counter::FramesShown => "frames_shown",
            Counter::Dropped => "dropped",
            Counter::Skipped => "skipped",
            Counter::DecodeDropped => "decode_dropped",
            Counter::Hitches => "hitches",
            Counter::Seeks => "seeks",
            Counter::SeeksSuperseded => "seeks_superseded",
            Counter::CacheWaits => "cache_waits",
            Counter::AudioUnderruns => "audio_underruns",
            Counter::FramesImported => "frames_imported",
            Counter::VulkanCopies => "vulkan_copies",
            Counter::ImportsRefused => "imports_refused",
            Counter::Projected => "projected",
            Counter::EncodedOnly => "encoded_only",
            Counter::UnpairedPresents => "unpaired_presents",
            Counter::PairResyncs => "pair_resyncs",
            Counter::DrainWaited => "drain_waited",
            Counter::DrainErrors => "drain_errors",
            Counter::DrainOverflow => "drain_overflow",
            Counter::DrainUnavailable => "drain_unavailable",
        }
    }
}

/// One stage's last samples, and how many were ever recorded, whose
/// remainder by [`RING`] is where the next one goes. Each slot holds the
/// sample's f32 bits with the low 32 bits of its number, so that a
/// reader tells a slot written for that number from one still holding
/// the sample it replaces.
#[derive(Debug)]
struct Ring {
    samples: [AtomicU64; RING],
    recorded: AtomicU64,
}

/// A slot no sample has been written to: its number is no index's until
/// 2^32 - 1 samples have been, and by then every slot has been written.
const EMPTY: u64 = 0xffff_ffff << 32;

impl Ring {
    fn new() -> Self {
        Ring {
            samples: std::array::from_fn(|_| AtomicU64::new(EMPTY)),
            recorded: AtomicU64::new(0),
        }
    }

    fn push(&self, v: f32) {
        let i = self.claim();
        self.store(i, v);
    }

    /// The next sample's number, counted as recorded.
    fn claim(&self) -> u64 {
        self.recorded.fetch_add(1, Ordering::AcqRel)
    }

    /// Sample `i`'s value `v` in its slot, unless a later sample's is
    /// there already: two threads that claim a ring apart store in one
    /// slot, and the older store, landing last, would otherwise put back
    /// a number the reader takes for one not yet written. Numbers are
    /// compared as the low 32 bits the slot keeps, by their wrapping
    /// difference; [`EMPTY`]'s reads as older than any number until 2^31
    /// samples have been recorded, by when every slot holds one.
    fn store(&self, i: u64, v: f32) {
        let word = (u64::from(i as u32) << 32) | u64::from(v.to_bits());
        let slot = &self.samples[(i % RING as u64) as usize];
        let mut held = slot.load(Ordering::Acquire);
        loop {
            let later = ((held >> 32) as u32).wrapping_sub(i as u32) as i32 > 0;
            if later {
                return;
            }
            match slot.compare_exchange_weak(held, word, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return,
                Err(now) => held = now,
            }
        }
    }

    /// The samples kept, oldest first, each with its number, and the
    /// first number still being recorded while this reads (or how many
    /// were recorded): a reader counts as read only those before it, and
    /// gets the rest in a later read.
    fn read(&self) -> (u64, Vec<(u64, f32)>) {
        let recorded = self.recorded.load(Ordering::Acquire);
        let first = recorded.saturating_sub(RING as u64);
        let mut upto = recorded;
        let mut kept = Vec::with_capacity((recorded - first) as usize);
        for i in first..recorded {
            let word = self.samples[(i % RING as u64) as usize].load(Ordering::Acquire);
            let number = (word >> 32) as u32;
            if number == i as u32 {
                kept.push((i, f32::from_bits(word as u32)));
            } else if number != (i + RING as u64) as u32 {
                // Not yet written; one a ring later replaced it otherwise.
                upto = upto.min(i);
            }
        }
        (upto, kept)
    }

    /// The samples kept, oldest first, and how many were ever recorded.
    fn samples(&self) -> (u64, Vec<f32>) {
        let recorded = self.recorded.load(Ordering::Acquire);
        let (_, kept) = self.read();
        (recorded, kept.into_iter().map(|(_, v)| v).collect())
    }
}

/// The engine's stages and counters. Shared in an `Arc` by every thread
/// that records or reads.
#[derive(Debug)]
pub struct PerfStats {
    rings: [Ring; Stage::ALL.len()],
    /// Each of the first [`DECODE_STREAMS`] video streams' decode times
    /// ([`PerfStats::decode_of`]).
    decodes: [Ring; DECODE_STREAMS],
    counters: [AtomicU64; Counter::ALL.len()],
    /// [`DrainWaits::frames`], counted as they come.
    drain_waits: [AtomicU64; WAIT_BUCKETS],
}

/// The video streams whose decode times are kept apart, by their place
/// in the open's list ([`PerfStats::decode_of`]): a camera's two lenses.
const DECODE_STREAMS: usize = 2;

impl Default for PerfStats {
    fn default() -> Self {
        Self::new()
    }
}

impl PerfStats {
    pub fn new() -> Self {
        PerfStats {
            rings: std::array::from_fn(|_| Ring::new()),
            decodes: std::array::from_fn(|_| Ring::new()),
            counters: std::array::from_fn(|_| AtomicU64::new(0)),
            drain_waits: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }

    /// Record `ms` for `stage`. A NaN isn't recorded.
    pub fn record(&self, stage: Stage, ms: f32) {
        if !ms.is_nan() {
            self.rings[stage as usize].push(ms);
        }
    }

    /// Record the milliseconds since `start` for `stage`, and return them.
    pub fn record_since(&self, stage: Stage, start: Instant) -> f32 {
        let ms = start.elapsed().as_secs_f32() * 1000.0;
        self.record(stage, ms);
        ms
    }

    pub fn add(&self, counter: Counter, n: u64) {
        self.counters[counter as usize].fetch_add(n, Ordering::Relaxed);
    }

    pub fn count(&self, counter: Counter) -> u64 {
        self.counters[counter as usize].load(Ordering::Relaxed)
    }

    /// The samples `stage` keeps, oldest first: for sparklines.
    pub fn samples(&self, stage: Stage) -> Vec<f32> {
        self.rings[stage as usize].samples().1
    }

    /// The samples of `stage` recorded after the first `seen`, as far as
    /// the ring still keeps them, oldest first, and how many were ever
    /// recorded: a reader that passes back that count each time gathers
    /// every sample, but for those it was a ring's worth too late for
    /// (the smoke run).
    pub fn samples_after(&self, stage: Stage, seen: u64) -> (u64, Vec<f32>) {
        let (upto, kept) = self.rings[stage as usize].read();
        let new = kept
            .into_iter()
            .filter(|(i, _)| *i >= seen && *i < upto)
            .map(|(_, v)| v)
            .collect();
        (upto.max(seen), new)
    }

    pub fn summary(&self, stage: Stage) -> StageSummary {
        let (recorded, samples) = self.rings[stage as usize].samples();
        StageSummary::of(recorded, samples)
    }

    /// Video stream `stream`'s decode times, summed up as
    /// [`summary`](Self::summary) sums a stage's, where [`Stage::Decode`]
    /// keeps every stream's together: M3 plan 13.2's "decode ms per
    /// lens". `stream` is the stream's place in the open's list, 0 and 1
    /// for a pair, as [`PlayerEvent::Opened`](crate::PlayerEvent::Opened)
    /// numbers it, and the times are in milliseconds, each a frame the
    /// stream's worker handed out. The first two, a camera's two lenses,
    /// have a ring; a stream that recorded nothing, or lies past them,
    /// gives the default summary. Like the stages' rings, these are never
    /// cleared: an open's times follow the open before's.
    pub fn decode_of(&self, stream: usize) -> StageSummary {
        match self.decodes.get(stream) {
            Some(ring) => {
                let (recorded, samples) = ring.samples();
                StageSummary::of(recorded, samples)
            }
            None => StageSummary::default(),
        }
    }

    /// Record `ms` for one decode of video stream `stream`, as
    /// [`record`](Self::record) records a stage's, for M3 plan 13.2's
    /// "decode ms per lens": the decode worker calls it beside its
    /// [`Stage::Decode`] sample. A NaN isn't recorded, nor a stream past
    /// the first two.
    pub fn record_decode(&self, stream: usize, ms: f32) {
        if !ms.is_nan()
            && let Some(ring) = self.decodes.get(stream)
        {
            ring.push(ms);
        }
    }

    /// Count a frame whose VA-API drains found `waited` surfaces not yet
    /// ready ([`DrainWaits`]).
    pub fn record_drain_waits(&self, waited: u64) {
        let bucket = usize::try_from(waited).map_or(WAIT_BUCKETS - 1, |w| w.min(WAIT_BUCKETS - 1));
        self.drain_waits[bucket].fetch_add(1, Ordering::Relaxed);
    }

    /// The frames counted by [`record_drain_waits`](Self::record_drain_waits)
    /// so far.
    pub fn drain_waits(&self) -> DrainWaits {
        DrainWaits {
            frames: std::array::from_fn(|i| self.drain_waits[i].load(Ordering::Relaxed)),
        }
    }

    /// Every stage's summary and every count, read now.
    pub fn snapshot(&self) -> PerfSnapshot {
        PerfSnapshot {
            stages: Stage::ALL.map(|s| self.summary(s)),
            counters: Counter::ALL.map(|c| self.count(c)),
        }
    }
}

/// A stage's samples, summed up. The percentiles are of the samples kept
/// (the last [`RING`]), by the nearest rank; `None` with none.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StageSummary {
    /// Samples ever recorded.
    pub recorded: u64,
    pub last: Option<f32>,
    pub mean: Option<f32>,
    pub p50: Option<f32>,
    pub p95: Option<f32>,
    pub p99: Option<f32>,
    pub max: Option<f32>,
}

impl StageSummary {
    fn of(recorded: u64, samples: Vec<f32>) -> StageSummary {
        let last = samples.last().copied();
        let mut sorted = samples;
        sorted.sort_by(f32::total_cmp);
        let rank = |p: f32| {
            let n = sorted.len();
            (n > 0).then(|| sorted[((p * n as f32).ceil() as usize).clamp(1, n) - 1])
        };
        let mean = (!sorted.is_empty()).then(|| {
            (sorted.iter().map(|&v| f64::from(v)).sum::<f64>() / sorted.len() as f64) as f32
        });
        StageSummary {
            recorded,
            last,
            mean,
            p50: rank(0.50),
            p95: rank(0.95),
            p99: rank(0.99),
            max: sorted.last().copied(),
        }
    }
}

/// [`PerfStats`] read at one moment, to show or write out.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PerfSnapshot {
    /// In [`Stage::ALL`]'s order.
    pub stages: [StageSummary; Stage::ALL.len()],
    /// In [`Counter::ALL`]'s order.
    pub counters: [u64; Counter::ALL.len()],
}

impl PerfSnapshot {
    pub fn stage(&self, stage: Stage) -> &StageSummary {
        &self.stages[stage as usize]
    }

    pub fn counter(&self, counter: Counter) -> u64 {
        self.counters[counter as usize]
    }
}

/// The buckets of [`DrainWaits`]: one for each count of surfaces from 0
/// to 63, and one for 64 or more, which a decoder never keeps.
pub const WAIT_BUCKETS: usize = 65;

/// How many surfaces each frame's VA-API drains found not yet ready
/// (`DecodeStats::last_drain_waited`), as a histogram with a bucket for
/// each count, so that its percentiles are exact: with `download`, a
/// frame's drain is the one before its download, and with `picture` the
/// ones after the packets sent for it too. Only frames that record a
/// [`Stage::Drain`] sample are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrainWaits {
    /// Frames by the surfaces their drains waited for: `frames[n]` found
    /// `n` not ready, and the last bucket 64 or more.
    pub frames: [u64; WAIT_BUCKETS],
}

impl Default for DrainWaits {
    fn default() -> Self {
        DrainWaits {
            frames: [0; WAIT_BUCKETS],
        }
    }
}

impl DrainWaits {
    /// Frames counted.
    pub fn frames(&self) -> u64 {
        self.frames.iter().sum()
    }

    /// What was counted after `earlier`, a reading of the same stats
    /// taken before this one.
    pub fn since(&self, earlier: &DrainWaits) -> DrainWaits {
        DrainWaits {
            frames: std::array::from_fn(|i| self.frames[i].saturating_sub(earlier.frames[i])),
        }
    }

    /// The `p`th percentile (0 to 100) of the frames' waits, by the
    /// nearest rank as [`StageSummary`]'s; 64 stands for 64 or more.
    /// `None` with no frames.
    pub fn percentile(&self, p: f64) -> Option<u64> {
        let n = self.frames();
        if n == 0 {
            return None;
        }
        let rank = ((p / 100.0 * n as f64).ceil() as u64).clamp(1, n);
        let mut seen = 0;
        self.frames.iter().enumerate().find_map(|(waited, &k)| {
            seen += k;
            (seen >= rank).then_some(waited as u64)
        })
    }

    /// The most a frame waited for (64 for 64 or more); `None` with no
    /// frames.
    pub fn max(&self) -> Option<u64> {
        self.frames.iter().rposition(|&k| k > 0).map(|w| w as u64)
    }
}

/// The process's memory and the GPU's, read by the upload thread once a
/// second (M1 plan section 10).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MemoryStats {
    /// The resident set: `VmRSS` in `/proc/self/status`.
    pub rss: Option<u64>,
    /// Minor page faults since the process started (`/proc/self/stat`),
    /// and per second since the reading before.
    pub minor_faults: Option<u64>,
    pub minor_faults_per_s: Option<f64>,
    /// What wgpu's allocator has handed out of its blocks, and the
    /// blocks' size (`Device::generate_allocator_report`); `None` when
    /// the backend keeps no report.
    pub gpu_allocated: Option<u64>,
    pub gpu_reserved: Option<u64>,
}

/// `VmRSS` from the text of `/proc/self/status`, in bytes.
pub fn rss_of(status: &str) -> Option<u64> {
    let kb = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    let kb: u64 = kb.trim().strip_suffix("kB")?.trim_end().parse().ok()?;
    kb.checked_mul(1024)
}

/// The minor faults, the 10th field, from the text of `/proc/self/stat`.
/// The 2nd, the command's name, is in parentheses and may hold spaces
/// and parentheses itself, so the fields are counted from its last `)`.
pub fn minor_faults_of(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_ascii_whitespace().nth(7)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use spherecut_testkit::control::must_fail;

    use super::*;

    #[test]
    fn the_order_of_all_is_the_order_of_the_variants() {
        for (i, s) in Stage::ALL.iter().enumerate() {
            assert_eq!(*s as usize, i);
        }
        for (i, c) in Counter::ALL.iter().enumerate() {
            assert_eq!(*c as usize, i);
        }
        let names: std::collections::BTreeSet<_> = Stage::ALL.iter().map(|s| s.name()).collect();
        assert_eq!(names.len(), Stage::ALL.len());
        let names: std::collections::BTreeSet<_> = Counter::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(names.len(), Counter::ALL.len());
    }

    /// Each frame's drain waits go in the bucket of their count, 64 or
    /// more in the last, so that the percentiles are exact; a reading
    /// less an earlier one is what came between.
    ///
    /// Control: the whole run's reading, taken for what came after the
    /// earlier one, fails the same check.
    #[test]
    fn drain_waits_are_counted_exactly_by_frame() {
        let p = PerfStats::new();
        assert_eq!(p.drain_waits(), DrainWaits::default());
        assert_eq!(p.drain_waits().percentile(50.0), None);
        assert_eq!(p.drain_waits().max(), None);
        for w in [0, 0, 0, 2, 5, 70] {
            p.record_drain_waits(w);
        }
        let before = p.drain_waits();
        assert_eq!(before.frames(), 6);
        assert_eq!(before.frames[WAIT_BUCKETS - 1], 1, "70 is 64 or more");
        assert_eq!(before.percentile(50.0), Some(0));
        assert_eq!(before.percentile(80.0), Some(5));
        assert_eq!(before.max(), Some(64));
        for _ in 0..3 {
            p.record_drain_waits(3);
        }
        let after = p.drain_waits();
        // 0, 0, 0, 2, 3, 3, 3, 5 and 64.
        assert_eq!((after.frames(), after.percentile(50.0)), (9, Some(3)));
        let between =
            |w: &DrainWaits| w.frames() == 3 && w.percentile(50.0) == Some(3) && w.max() == Some(3);
        assert!(between(&after.since(&before)));
        assert_eq!(before.since(&after), DrainWaits::default());
        must_fail("the whole run taken for what came between", between(&after));
    }

    #[test]
    fn nothing_recorded_says_nothing() {
        let p = PerfStats::new();
        let s = p.summary(Stage::Decode);
        assert_eq!(s, StageSummary::default());
        assert!(p.samples(Stage::Decode).is_empty());
        assert_eq!(p.snapshot(), PerfSnapshot::default());
    }

    #[test]
    fn percentiles_by_nearest_rank() {
        let p = PerfStats::new();
        for v in 1..=100 {
            p.record(Stage::Decode, v as f32);
        }
        p.record(Stage::Decode, f32::NAN);
        let s = p.summary(Stage::Decode);
        assert_eq!(s.recorded, 100);
        assert_eq!(s.last, Some(100.0));
        assert_eq!(s.p50, Some(50.0));
        assert_eq!(s.p95, Some(95.0));
        assert_eq!(s.p99, Some(99.0));
        assert_eq!(s.max, Some(100.0));
        assert_eq!(s.mean, Some(50.5));
        // One sample is every percentile.
        p.record(Stage::AvOffset, -4.0);
        let s = p.summary(Stage::AvOffset);
        assert_eq!(
            (s.p50, s.p99, s.max, s.last),
            (Some(-4.0), Some(-4.0), Some(-4.0), Some(-4.0))
        );
    }

    #[test]
    fn the_ring_keeps_the_last_samples_in_order() {
        let p = PerfStats::new();
        for v in 0..(RING as u32 * 3 + 7) {
            p.record(Stage::UiFrame, v as f32);
        }
        let s = p.samples(Stage::UiFrame);
        assert_eq!(s.len(), RING);
        assert_eq!(s.first(), Some(&((RING * 2 + 7) as f32)));
        assert_eq!(s.last(), Some(&((RING * 3 + 6) as f32)));
        assert!(s.windows(2).all(|w| w[1] == w[0] + 1.0));
        assert_eq!(p.summary(Stage::UiFrame).recorded, RING as u64 * 3 + 7);
    }

    #[test]
    fn a_sample_being_recorded_is_read_later_not_as_the_one_it_replaces() {
        let p = PerfStats::new();
        for v in 0..RING + 3 {
            p.record(Stage::Decode, v as f32);
        }
        let (seen, _) = p.samples_after(Stage::Decode, 0);
        assert_eq!(seen, (RING + 3) as u64);
        // A push that has its number and hasn't stored its sample yet:
        // its slot still holds sample 3.
        let ring = &p.rings[Stage::Decode as usize];
        let i = ring.recorded.fetch_add(1, Ordering::AcqRel);
        assert_eq!(p.samples_after(Stage::Decode, seen), (seen, vec![]));
        assert!(!p.samples(Stage::Decode).contains(&3.0));
        let word = (u64::from(i as u32) << 32) | u64::from(99.0f32.to_bits());
        ring.samples[(i % RING as u64) as usize].store(word, Ordering::Release);
        assert_eq!(p.samples_after(Stage::Decode, seen), (seen + 1, vec![99.0]));
    }

    #[test]
    fn a_reader_gathers_each_sample_once_or_misses_it() {
        let p = PerfStats::new();
        assert_eq!(p.samples_after(Stage::Decode, 0), (0, vec![]));
        for v in 0..5 {
            p.record(Stage::Decode, v as f32);
        }
        let (seen, got) = p.samples_after(Stage::Decode, 0);
        assert_eq!((seen, got), (5, vec![0.0, 1.0, 2.0, 3.0, 4.0]));
        assert_eq!(p.samples_after(Stage::Decode, seen), (5, vec![]));
        p.record(Stage::Decode, 5.0);
        assert_eq!(p.samples_after(Stage::Decode, seen), (6, vec![5.0]));
        // Read a ring and ten too late: the ten oldest are gone.
        for v in 0..(RING as u32 + 10) {
            p.record(Stage::Decode, v as f32);
        }
        let (seen, got) = p.samples_after(Stage::Decode, 6);
        assert_eq!(seen, 6 + RING as u64 + 10);
        assert_eq!(got.len(), RING);
        assert_eq!(got.first(), Some(&10.0));
    }

    /// A sample whose store lands after one a ring later claimed and
    /// stored in its slot (one thread claims, another claims RING more and
    /// stores them, then the first stores) leaves the later one there: the
    /// ring keeps its last RING samples whatever order the stores land
    /// in, as counters_add_up_across_threads asks of four threads. The
    /// first run of the merged branch failed that test once, with 255 of
    /// 256 kept. Control: the late store forced in, as a plain store
    /// leaves it, loses the later sample.
    #[test]
    fn a_late_store_never_replaces_a_later_sample() {
        let ring = Ring::new();
        let late = ring.claim();
        for _ in 0..RING {
            let i = ring.claim();
            ring.store(i, 2.0);
        }
        ring.store(late, 1.0);
        let (upto, kept) = ring.read();
        let all_later = |kept: &[(u64, f32)]| {
            kept.len() == RING && kept.iter().all(|&(i, v)| i >= 1 && v == 2.0)
        };
        assert_eq!(upto, RING as u64 + 1);
        assert!(all_later(&kept), "{} kept: {kept:?}", kept.len());
        assert_eq!(ring.samples().1.len(), RING);
        // The control: the late sample's word written over the slot.
        let word = (u64::from(late as u32) << 32) | u64::from(1.0f32.to_bits());
        ring.samples[0].store(word, Ordering::Release);
        must_fail("a late store forced in", all_later(&ring.read().1));
    }

    #[test]
    fn counters_add_up_across_threads() {
        let p = Arc::new(PerfStats::new());
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let p = p.clone();
                std::thread::spawn(move || {
                    for _ in 0..10_000 {
                        p.add(Counter::FramesShown, 1);
                        p.record(Stage::Decode, 1.0);
                    }
                })
            })
            .collect();
        // Reading while they record never blocks or tears.
        for _ in 0..1000 {
            let s = p.snapshot();
            assert!(s.stage(Stage::Decode).max.is_none_or(|m| m == 1.0));
        }
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(p.count(Counter::FramesShown), 40_000);
        assert_eq!(p.snapshot().counter(Counter::FramesShown), 40_000);
        assert_eq!(p.summary(Stage::Decode).recorded, 40_000);
        assert_eq!(p.samples(Stage::Decode).len(), RING);
    }

    #[test]
    fn record_since_returns_what_it_recorded() {
        let p = PerfStats::new();
        let start = Instant::now() - std::time::Duration::from_millis(5);
        let ms = p.record_since(Stage::UploadCpu, start);
        assert!(ms >= 5.0, "{ms}");
        assert_eq!(p.summary(Stage::UploadCpu).last, Some(ms));
    }

    #[test]
    fn memory_from_procs_text() {
        let status = "Name:\tspherecut\nVmPeak:\t 9000 kB\nVmRSS:\t   2048 kB\nRssAnon:\t 1 kB\n";
        assert_eq!(rss_of(status), Some(2048 * 1024));
        assert_eq!(rss_of("Name:\tx\n"), None);
        assert_eq!(rss_of("VmRSS:\t lots kB\n"), None);
        // A name with spaces and parentheses of its own.
        let stat = "4242 (a (b) c) S 1 4242 4242 0 -1 4194560 12345 0 7 0 3 1 0 0 20 0 9 0 100";
        assert_eq!(minor_faults_of(stat), Some(12345));
        assert_eq!(minor_faults_of("4242 (x) S 1 2"), None);
        assert_eq!(minor_faults_of("no name"), None);
        // This process's own.
        let read = |p| std::fs::read_to_string(p).unwrap();
        assert!(rss_of(&read("/proc/self/status")).is_some_and(|b| b > 0));
        assert!(minor_faults_of(&read("/proc/self/stat")).is_some_and(|n| n > 0));
    }
}
