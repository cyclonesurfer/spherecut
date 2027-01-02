//! The upload thread (M1 plan sections 8.1 and 8.3, DECISIONS D34): it
//! puts the frames the presenter will want next into GPU slots, and
//! keeps the cache's budget.
//!
//! **What it uploads**, per stream, in order, as far as its share of the
//! slots (the active slots over the streams, at least 2):
//!
//! - after a seek or a step, nothing until the request lands (the frame
//!   on screen stays up meanwhile), then the frame it landed on, and
//!   while any stream's frame for it isn't in a slot, nothing more: the
//!   frames a stream that landed first would want next must not take
//!   the slot another stream's needs. A stream that failed the request
//!   wants nothing;
//! - otherwise the frame at the playhead, the latest at or before it,
//!   which is the one shown or about to be;
//! - while playing, the frames after it, in order, as far as they follow
//!   on: linked to the one before, or starting where it ends. A later
//!   frame past a gap (one a seek back left ahead of the playhead) waits
//!   until the frames between are in;
//! - while paused, the frame after it and the one before (by the run
//!   links, so the one adjacent in the stream), so that a step either
//!   way is instant, then more frames after;
//! - playing backwards (M5.7), the same with before for after: the
//!   frames before it while playing, and while paused the one before,
//!   the one after, then more before.
//!
//! A Ready slot holding a frame no longer wanted (passed by the
//! playhead, or of a run a seek left) is freed for the next; a Shown one
//! never is. One frame is uploaded per pass. With nothing to do it waits
//! for the cache to change, 20 ms at most, so that it looks at slots a
//! draw has let go of, its commands and the shutdown flag.
//!
//! **Frames on the device** (slice 5b): a frame a VA-API decoder
//! exported as DMA-BUFs has its planes imported and copied on the GPU
//! ([`spherecut_render::dmabuf`]), and is held until the GPU has read
//! them (`Queue::on_submitted_work_done`), since its decoder writes the
//! surface again once it is let go. A Vulkan Video frame decoded on the
//! renderer's own device (path B) is copied out of FFmpeg's image into a
//! buffer by the device's copier ([`spherecut_render::vkshare`]), waited
//! for here, and let go at once; the slot is filled from the buffer,
//! which goes back to the copier once the GPU has read it. When the
//! import or the copy is refused, the frame is downloaded here and
//! uploaded as bytes, and the reason, kept in the status, turns zero copy
//! off for the opens after. When the copier has no memory for its
//! buffer, that frame alone is downloaded ([`fallback_for`]).
//!
//! **GPU memory** (risk 11): a slot is made the first time a frame of
//! its shape goes in, inside the out-of-memory error scope
//! [`GpuFrame::new`] pushes. A slot the GPU has no memory for is dropped
//! for good (Dead), and playback goes on with one fewer, with an event.
//! A locked pair left with fewer than two live slots a lens unlocks (M3
//! plan section 9): it shows only as pairs, so with three its pair on
//! screen and one lens's next frame would hold every slot, and the other
//! lens's next frame would never get one.
//!
//! **The budget**: set when the thread starts, and rechecked every 5 s
//! against the memory available, with the cache's own bytes counted as
//! free ([`crate::budget::recheck`]).
//!
//! **The memory**, for the overlay: the process's resident set and minor
//! faults, and wgpu's allocator report, read once a second.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use spherecut_core::video::VideoPlanes;
use spherecut_core::{Time, may_block};
use spherecut_media::backend::{VideoFrame, VideoStreamInfo};
use spherecut_media::spherical::StereoMode;
use spherecut_render::dmabuf::{self, Importer};
use spherecut_render::{
    Gpu, GpuFrame, Placement, RenderError, SlotShape, Stereo, UploadPath, UploadStats, Uploader,
    upload,
};

use crate::budget::{self, CacheBudget};
use crate::cache::WAIT_SLICE;
use crate::lock::LockStatus;
use crate::perf::{self, Counter, MemoryStats, Stage};
use crate::player::{PlayerError, PlayerEvent, preroll_need};
use crate::shared::{BudgetStatus, Landed, LockGroup, Place, Shared, frames_between, time_of};
use crate::slots::{Claim, SlotFrame, SlotState, SlotView};

/// How often the budget is rechecked against the memory available.
pub const BUDGET_RECHECK: Duration = Duration::from_secs(5);

/// How often the cache's numbers are read for the counters and the "too
/// small" notice.
const STATS_EVERY: Duration = Duration::from_millis(250);

/// How often the memory is read for the overlay.
const MEMORY_EVERY: Duration = Duration::from_secs(1);

/// How long the thread waits at shutdown for the GPU to finish its work.
const FINISH: Duration = Duration::from_secs(1);

/// The frames a stream of `streams` on `active` live slots wants in
/// slots, its frame at the playhead first: 1 while `waiting` (a stream's
/// frame for the target, or with fewer than two slots a stream its frame
/// at the playhead, isn't in a slot yet), else its share of the slots, at
/// least 2. Outside the waiting case it is never fewer than the frame on
/// screen and the [`preroll_need`] frames after it, which a landing's
/// preroll waits for: `1 + preroll_need` is at most `active / streams`,
/// so the share alone holds them and the bound changes no number, but
/// written so, the preroll can't wait for a frame the quota never brings
/// (the project review's F044).
pub(crate) fn quota(active: usize, streams: usize, waiting: bool) -> usize {
    if waiting {
        return 1;
    }
    (active / streams.max(1))
        .max(2)
        .max(1 + preroll_need(active, streams))
}

/// The slots, by index, of the Ready `views` of this `epoch` to free: a
/// frame its stream's `wanted` frames, when they say, leave out, or a
/// frame another slot holds already, Shown, or Ready and read before it.
///
/// A frame gets into two slots when the presenter shows its slot while a
/// pass reads the slots: [`SlotRing::view`] leaves out a slot whose state
/// changed during the read, so the pass doesn't see the frame and
/// uploads it again. Kept as wanted, the second slot held one the
/// frames after it needed, and with every slot taken the frame a
/// landing's preroll waited for never came.
///
/// [`SlotRing::view`]: crate::slots::SlotRing::view
fn to_free(views: &[SlotView], epoch: u64, wanted: &[Option<Vec<Time>>]) -> Vec<usize> {
    let same = |a: &SlotView, b: &SlotView| {
        a.frame.epoch == b.frame.epoch
            && a.frame.stream == b.frame.stream
            && a.frame.time == b.frame.time
    };
    views
        .iter()
        .enumerate()
        .filter(|&(k, v)| {
            let unwanted = wanted
                .get(v.frame.stream)
                .and_then(Option::as_ref)
                .is_some_and(|w| !w.contains(&v.frame.time));
            let twice = views
                .iter()
                .enumerate()
                .any(|(j, o)| j != k && same(v, o) && (o.state == SlotState::Shown || j < k));
            v.state == SlotState::Ready && v.frame.epoch == epoch && (unwanted || twice)
        })
        .map(|(_, v)| v.index)
        .collect()
}

/// What the UI tells the upload thread.
#[derive(Debug)]
pub(crate) enum UploadCommand {
    Budget(CacheBudget),
    Ahead(Duration),
}

pub(crate) struct UploadThread {
    pub(crate) shared: Arc<Shared>,
    pub(crate) gpu: Gpu,
    pub(crate) rx: Receiver<UploadCommand>,
    pub(crate) configured: CacheBudget,
    /// Reads the memory available: [`budget::read_auto_budget`], or a
    /// test's reading.
    pub(crate) read: fn() -> budget::AutoBudget,
}

/// What a pass reads of a stream's status.
struct StreamPass {
    landed: Option<Landed>,
    /// It failed the target's request, or can't open: it shows no new
    /// frame for it.
    out: bool,
    /// How long to wait before each of its frames is published, as a
    /// locked pair's member under the test switch
    /// [`LockTest::publish_delay`]: `None` without it.
    ///
    /// [`LockTest::publish_delay`]: crate::LockTest::publish_delay
    delay: Option<Duration>,
    /// The columns of its picture it shows, `(first column, width)`, as
    /// a member of a group whose spec gives them (a packed LRV's half):
    /// `None` for the whole picture. Unlike `delay`, whatever the group's
    /// status, so that they hold while it is pending and after a refusal.
    columns: Option<(u32, u32)>,
}

/// The upload thread's own state.
struct State {
    uploader: Uploader,
    importer: Importer,
    /// Frames that failed to upload, which aren't tried again.
    failed: HashSet<(u64, usize, Time)>,
    /// The open the "too small" notice was given for.
    too_small: u64,
    /// Per stream, the request whose landing was last unpinned.
    unpinned: Vec<u64>,
    waits: u64,
    resyncs: u64,
    budget_at: Instant,
    stats_at: Instant,
    memory_at: Instant,
    /// The minor faults at the last reading, and when.
    faults: Option<(Instant, u64)>,
    /// The GPU failed: nothing more is uploaded.
    lost: bool,
}

impl UploadThread {
    pub(crate) fn run(mut self) {
        let mut st = State {
            // The belt, not `write_texture`: wgpu holds the queue's
            // pending writes locked through `write_texture`'s copy of a
            // frame, which the UI thread's own writes and submit then
            // wait for (D31, odin's GUI in slice 9).
            uploader: Uploader::with_path(&self.gpu, UploadPath::StagingBelt),
            importer: Importer::new(),
            failed: HashSet::new(),
            too_small: 0,
            unpinned: Vec::new(),
            waits: 0,
            resyncs: 0,
            budget_at: Instant::now(),
            stats_at: Instant::now(),
            memory_at: Instant::now(),
            faults: None,
            lost: false,
        };
        self.recheck(&mut st);
        self.memory(&mut st);
        while !self.shared.is_shut_down() {
            if !self.commands(&mut st) {
                break;
            }
            if st.budget_at.elapsed() >= BUDGET_RECHECK {
                self.recheck(&mut st);
            }
            if st.stats_at.elapsed() >= STATS_EVERY {
                self.cache_stats(&mut st);
            }
            if st.memory_at.elapsed() >= MEMORY_EVERY {
                self.memory(&mut st);
            }
            let seen = self.shared.cache.generation();
            let did = !st.lost && self.pass(&mut st);
            if !did {
                self.shared.cache.wait_for_change(seen, WAIT_SLICE);
            }
        }
        // The current submit has returned; let the GPU finish with it,
        // without wgpu's own wait (render's `Gpu::wait_for_submitted`).
        may_block("waiting for the GPU at shutdown");
        match self
            .gpu
            .wait_for_submitted_until(Some(Instant::now() + FINISH))
        {
            Ok(true) => {}
            Ok(false) => tracing::debug!("the GPU's last work at shutdown took over {FINISH:?}"),
            Err(e) => tracing::debug!("the GPU's last work at shutdown: {e}"),
        }
        self.shared.cache.close();
        tracing::debug!("upload thread ends");
    }

    /// Take the UI's commands. False once the player is gone.
    fn commands(&mut self, st: &mut State) -> bool {
        loop {
            match self.rx.try_recv() {
                Ok(UploadCommand::Budget(b)) => {
                    self.configured = b;
                    self.recheck(st);
                }
                Ok(UploadCommand::Ahead(d)) => self.shared.cache.set_ahead(time_of(d)),
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    /// Set the budget from the memory available now: what the setting
    /// stands for, and with memory short, less, below an explicit size
    /// too ([`budget::recheck`]).
    fn recheck(&self, st: &mut State) {
        st.budget_at = Instant::now();
        let now = (self.read)();
        let held = self.shared.cache.stats().bytes;
        let bytes = budget::recheck(self.configured, &now, held);
        let mut status = self.shared.status();
        if status.budget.is_none_or(|b| b.bytes != bytes) {
            tracing::info!("frame cache budget: {} MiB", bytes >> 20);
            self.shared.cache.set_budget(bytes);
        }
        status.budget = Some(BudgetStatus {
            configured: self.configured,
            bytes,
            auto: Some(now),
        });
    }

    /// The cache's numbers: its waits and a locked pair's resyncs for the
    /// counters, and the notice when the budget holds too few frames. And
    /// the GPU memory of slots the setting no longer uses, once nothing
    /// holds them.
    fn cache_stats(&self, st: &mut State) {
        st.stats_at = Instant::now();
        self.shared.slots.trim();
        let stats = self.shared.cache.stats();
        let perf = &self.shared.perf;
        perf.add(Counter::CacheWaits, stats.waits.saturating_sub(st.waits));
        perf.add(
            Counter::PairResyncs,
            stats.resyncs.saturating_sub(st.resyncs),
        );
        st.waits = stats.waits;
        st.resyncs = stats.resyncs;
        let live = self.shared.live.load(Ordering::Acquire);
        if stats.too_small && st.too_small != live && self.shared.is_current(live) {
            st.too_small = live;
            self.shared.event(PlayerEvent::CacheTooSmall {
                budget: stats.budget,
                frame_bytes: stats.frame_bytes,
            });
        }
    }

    /// Read the process's memory and the GPU's into the status.
    fn memory(&self, st: &mut State) {
        let now = Instant::now();
        st.memory_at = now;
        let read = |path: &str| std::fs::read_to_string(path).ok();
        let faults = read("/proc/self/stat")
            .as_deref()
            .and_then(perf::minor_faults_of);
        let per_s = st.faults.zip(faults).and_then(|((at, before), n)| {
            let dt = now.duration_since(at).as_secs_f64();
            (dt > 0.0).then(|| n.saturating_sub(before) as f64 / dt)
        });
        if let Some(n) = faults {
            st.faults = Some((now, n));
        }
        let report = self.gpu.device.generate_allocator_report();
        let memory = MemoryStats {
            rss: read("/proc/self/status").as_deref().and_then(perf::rss_of),
            minor_faults: faults,
            minor_faults_per_s: per_s,
            gpu_allocated: report.as_ref().map(|r| r.total_allocated_bytes),
            gpu_reserved: report.as_ref().map(|r| r.total_reserved_bytes),
        };
        self.shared.status().memory = Some(memory);
    }

    /// Free what isn't wanted and upload the next frame that is. Whether
    /// it did anything.
    fn pass(&self, st: &mut State) -> bool {
        let shared = &self.shared;
        let epoch = shared.live.load(Ordering::Acquire);
        let target = shared.target.load(Ordering::Acquire);
        let (streams, placements): (Vec<StreamPass>, Vec<Placement>) = {
            let status = shared.status();
            if status.epoch != epoch {
                return false;
            }
            let delay = status
                .lock
                .as_ref()
                .filter(|g| g.status == LockStatus::Locked)
                .and_then(|g| Some((g.members, g.spec.test.publish_delay?)));
            status
                .streams
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let pass = StreamPass {
                        landed: s.landed,
                        out: target != 0
                            && (s.failed_request == Some(target)
                                || (!s.opened && s.error.is_some())),
                        delay: delay.filter(|(m, _)| m.contains(&i)).map(|(_, d)| d),
                        columns: member_columns(status.lock.as_ref(), i),
                    };
                    (pass, placement_of(s.info.as_ref()))
                })
                .unzip()
        };
        let slots = &shared.slots;
        let mut did = false;
        for v in slots.views() {
            if v.state == SlotState::Ready && v.frame.epoch != epoch {
                did |= slots.discard(&v);
            }
        }
        let n = streams.len();
        if n == 0 {
            return did;
        }
        let playing = shared.playing.load(Ordering::Acquire);
        let reverse = shared.reverse.load(Ordering::Acquire);
        let views = slots.views();
        let in_slot = |i: usize, t: Time| {
            views
                .iter()
                .any(|v| v.frame.epoch == epoch && v.frame.stream == i && v.frame.time == t)
        };
        // A landing stays pinned while its request is the target: until
        // the presenter has put every stream's up and cleared the target,
        // or a newer request has taken its place. In a slot isn't enough:
        // with too few slots the presenter shows each stream's as it
        // comes, and a stream whose landing had left the cache would want
        // nothing and keep the slot another stream's needs. The target is
        // read again after the status, since a landing published there
        // came after its request's target was stored.
        let current = shared.target.load(Ordering::Acquire);
        st.unpinned.resize(n, 0);
        for (i, s) in streams.iter().enumerate() {
            if let Some(l) = s.landed
                && st.unpinned[i] != l.id
                && l.id != current
            {
                shared.cache.unpin(i, l.time);
                st.unpinned[i] = l.id;
            }
        }
        // While a stream's frame for the target isn't in a slot, every
        // stream wants its own alone: the frames a stream that landed
        // first would want after its own must leave the slot the others
        // need free (each stream's frame on screen stays up meanwhile).
        // With fewer than two slots a stream, the same holds for each
        // stream's frame at the playhead: one stream's next frame took the
        // slot another's needed when that one was decoded later, and
        // while the clock waited (paused, or for that frame) nothing
        // freed it.
        let active = slots.stats().active;
        // A locked pair's group base, so that both members' frames from
        // the newest time both hold stay wanted.
        let playhead = shared.cache.playhead();
        let waiting = if target != 0 {
            streams.iter().enumerate().any(|(i, s)| {
                !s.out
                    && !s
                        .landed
                        .is_some_and(|l| l.id == target && in_slot(i, l.time))
            })
        } else {
            active < 2 * n
                && (0..n).any(|i| {
                    self.at_playhead(i, playhead)
                        .is_some_and(|f| !in_slot(i, f.time))
                })
        };
        let quota = if shared.old_preroll.load(Ordering::Acquire) {
            // a538778's rule, the project review's F044's control.
            if waiting { 1 } else { (active / n).max(2) }
        } else {
            quota(active, n, waiting)
        };
        let wanted: Vec<Option<Vec<Arc<VideoFrame>>>> = streams
            .iter()
            .enumerate()
            .map(|(i, s)| self.wanted(i, target, s, (playing, reverse), playhead, quota))
            .collect();
        let times: Vec<Option<Vec<Time>>> = wanted
            .iter()
            .map(|w| w.as_ref().map(|w| w.iter().map(|f| f.time).collect()))
            .collect();
        let views = slots.views();
        let free = to_free(&views, epoch, &times);
        for v in views.iter().filter(|v| free.contains(&v.index)) {
            did |= slots.discard(v);
        }
        let views = slots.views();
        let have = |i: usize, t: Time| {
            views
                .iter()
                .any(|v| v.frame.epoch == epoch && v.frame.stream == i && v.frame.time == t)
        };
        for rank in 0..quota {
            for (i, w) in wanted.iter().enumerate() {
                let Some(f) = w.as_ref().and_then(|w| w.get(rank)) else {
                    continue;
                };
                if have(i, f.time) || st.failed.contains(&(epoch, i, f.time)) {
                    continue;
                }
                let placement = placements.get(i).copied().unwrap_or(Placement::FULL);
                return self.upload(st, epoch, i, f, &placement, streams.get(i)) || did;
            }
        }
        did
    }

    /// The frames of stream `i` to have in slots, most wanted first;
    /// `None` to leave its slots as they are (its request hasn't landed).
    /// A stream out of the target (it failed it) wants none. `how`:
    /// whether playback is wanted, and whether it goes backwards.
    fn wanted(
        &self,
        i: usize,
        target: u64,
        stream: &StreamPass,
        how: (bool, bool),
        playhead: Time,
        quota: usize,
    ) -> Option<Vec<Arc<VideoFrame>>> {
        let (playing, reverse) = how;
        let cache = &self.shared.cache;
        let base = if target != 0 {
            if stream.out {
                return Some(Vec::new());
            }
            match stream.landed {
                Some(l) if l.id == target => cache.get(i, l.time),
                _ => return None,
            }
        } else if reverse {
            // Backwards, not a frame left far before the playhead.
            cache.current_frame(i)
        } else {
            self.at_playhead(i, playhead)
        }?;
        if reverse {
            return Some(Self::wanted_back(cache, i, base, playing, quota));
        }
        let mut out = vec![base.clone()];
        let mut ahead = base.clone();
        let mut more = |out: &mut Vec<Arc<VideoFrame>>| {
            // The frame after `ahead` in the stream: linked to it, or of
            // another run but starting where it ends (decoding went on
            // from the end of a run held). One past a gap waits for the
            // frames between: it is a run a seek left, and would hold the
            // slot they need (the frames past a seek back, at a loop).
            let next = cache
                .following(i, ahead.time)
                .filter(|(f, linked)| {
                    *linked || frames_between(&Place::of_frame(&ahead), &Place::of_frame(f)) == 0
                })
                .map(|(f, _)| f);
            if let Some(f) = &next {
                ahead = f.clone();
                out.push(f.clone());
            }
            next.is_some()
        };
        if !playing {
            more(&mut out);
            if out.len() < quota
                && let Some(p) = cache.prev_before(i, base.time)
            {
                out.push(p);
            }
        }
        while out.len() < quota && more(&mut out) {}
        out.truncate(quota);
        Some(out)
    }

    /// [`wanted`](Self::wanted)'s frames from `base` playing backwards:
    /// the frames before it as far as they follow on back (linked to the
    /// one after, or ending where it starts), and while paused the one
    /// after too, second.
    fn wanted_back(
        cache: &crate::cache::FrameCache,
        i: usize,
        base: Arc<VideoFrame>,
        playing: bool,
        quota: usize,
    ) -> Vec<Arc<VideoFrame>> {
        let mut out = vec![base.clone()];
        let mut back = base.clone();
        let mut less = |out: &mut Vec<Arc<VideoFrame>>| {
            let prev = cache
                .preceding(i, back.time)
                .filter(|(f, linked)| {
                    *linked || frames_between(&Place::of_frame(f), &Place::of_frame(&back)) == 0
                })
                .map(|(f, _)| f);
            if let Some(f) = &prev {
                back = f.clone();
                out.push(f.clone());
            }
            prev.is_some()
        };
        if !playing {
            less(&mut out);
            if out.len() < quota
                && let Some(n) = cache.next_after(i, base.time)
            {
                out.push(n);
            }
        }
        while out.len() < quota && less(&mut out) {}
        out.truncate(quota);
        out
    }

    /// Stream `i`'s frame at the playhead, as the cache holds it: the
    /// latest at or before it, else the first after it.
    fn at_playhead(&self, i: usize, playhead: Time) -> Option<Arc<VideoFrame>> {
        let cache = &self.shared.cache;
        cache
            .at_or_before(i, playhead)
            .or_else(|| cache.following(i, playhead).map(|(f, _)| f))
    }

    /// Upload frame `f` of stream `i` into a free slot, as its `pass`
    /// says: the columns it shows, if any, and the delay before it is
    /// published (a test's switch). Whether it did anything (false when no
    /// slot is free).
    ///
    /// A member's columns go up at full placement whatever the stream's
    /// mapping: they are a packed LRV's half, and no LRV carries spherical
    /// side data, so [`placement_of`] answers full for one anyway. Columns
    /// the picture can't give fail the frame's upload, as any frame that
    /// can't go up does: the open can't know the picture's size.
    fn upload(
        &self,
        st: &mut State,
        epoch: u64,
        i: usize,
        f: &Arc<VideoFrame>,
        placement: &Placement,
        pass: Option<&StreamPass>,
    ) -> bool {
        let shared = &self.shared;
        let slots = &shared.slots;
        let delay = pass.and_then(|p| p.delay);
        let columns = pass.and_then(|p| p.columns);
        let cols = match columns.map(|(x0, w)| upload::Columns::new(f.as_ref(), x0, w)) {
            Some(Err(e)) => {
                self.upload_failed(st, epoch, i, f, &e);
                return true;
            }
            Some(Ok(c)) => Some(c),
            None => None,
        };
        let (shown, placement) = match &cols {
            Some(c) => (c.size(), &Placement::FULL),
            None => (placement.shown(f.size()), placement),
        };
        let shape = match SlotShape::of(f.layout(), shown) {
            Ok(s) => s,
            Err(e) => {
                self.upload_failed(st, epoch, i, f, &e);
                return true;
            }
        };
        let Some(claim) = slots.claim() else {
            return false;
        };
        // A test's planted failure makes the slot's frame again, and fails.
        let fault = shared.slot_fault();
        let made = || {
            if fault {
                Err(RenderError::OutOfMemory("a GPU slot (a planted failure)"))
            } else {
                GpuFrame::new(&self.gpu, &shape)
            }
        };
        let gpu_frame = match slots.frame_of(&claim) {
            Some(g) if !fault && g.shape().fits(&shape) => g,
            _ => match made() {
                Ok(g) => {
                    let g = Arc::new(g);
                    slots.replace(&claim, g.clone());
                    g
                }
                Err(e @ RenderError::OutOfMemory(_)) => {
                    self.slot_died(claim, &e);
                    return true;
                }
                Err(e) => {
                    slots.abandon(claim);
                    self.render_failed(st, epoch, i, f, e);
                    return true;
                }
            },
        };
        let uploaded = if f.dmabuf().is_some() || f.vulkan().is_some() {
            self.upload_on_device(st, i, f, placement, columns, &gpu_frame)
        } else {
            match &cols {
                Some(c) => st
                    .uploader
                    .upload_placed(&self.gpu, c, placement, &gpu_frame),
                None => st
                    .uploader
                    .upload_placed(&self.gpu, f.as_ref(), placement, &gpu_frame),
            }
        };
        match uploaded {
            Ok(stats) => {
                drop(gpu_frame);
                if let Some(delay) = delay {
                    may_block("a test's delay before a locked pair's frame is published");
                    std::thread::sleep(delay);
                }
                slots.publish(
                    claim,
                    &SlotFrame {
                        stream: i,
                        epoch,
                        time: f.time,
                        pts: f.pts,
                        run: f.run,
                        seq: f.seq,
                        duration: f.duration,
                    },
                );
                shared.perf.record(Stage::UploadCpu, stats.cpu_ms);
                if let Some(ms) = stats.gpu_ms {
                    shared.perf.record(Stage::UploadGpu, ms);
                }
                shared.perf.add(Counter::FramesUploaded, 1);
                shared.repaint();
            }
            Err(e @ RenderError::OutOfMemory(_)) => {
                drop(gpu_frame);
                self.slot_died(claim, &e);
            }
            Err(e) => {
                drop(gpu_frame);
                slots.abandon(claim);
                self.render_failed(st, epoch, i, f, e);
            }
        }
        true
    }

    /// The GPU had no memory for the slot `claim` holds (`e`): it is
    /// dropped for good, which the player says, and a locked pair left
    /// below its floor of live slots unlocks (M3 plan section 9), its
    /// frame cache's group let go under the same status lock. The slots
    /// serve every open, so the pair checked is the status's, whatever
    /// open the dying slot's frame was for; the player says so only while
    /// that pair's open is the latest.
    fn slot_died(&self, claim: Claim, e: &RenderError) {
        let shared = &self.shared;
        let slot = claim.index;
        shared.slots.kill(claim);
        let live = shared.slots.stats().active;
        tracing::warn!("GPU slot {slot} dropped, {live} live: {e}");
        shared.event(PlayerEvent::SlotDropped {
            slot,
            error: PlayerError::from(e),
            live,
        });
        let unlocked = {
            let mut st = shared.status();
            let unlocked = st.below_floor(live).map(|e| (st.epoch, e));
            if unlocked.is_some() {
                shared.cache.set_group(None);
            }
            unlocked
        };
        if let Some((open, e)) = unlocked
            && shared.is_current(open)
        {
            shared.event(e);
        }
    }

    /// Uploads `f`, left on its decoder's device, into `slot`: imported
    /// (DMA-BUFs) or copied out on the GPU (a Vulkan image), or
    /// downloaded when that fails as [`fallback_for`] says: for good when
    /// the GPU refuses it (whose reason the status keeps, the first time),
    /// or for this frame when the copier had no memory. Stream `i`'s
    /// `columns`, if any, are cut out by the copies, at `placement`, which
    /// is then full.
    fn upload_on_device(
        &self,
        st: &mut State,
        i: usize,
        f: &Arc<VideoFrame>,
        placement: &Placement,
        columns: Option<(u32, u32)>,
        slot: &GpuFrame,
    ) -> Result<UploadStats, RenderError> {
        let taken = if f.vulkan().is_some() {
            self.copy_out(st, f, placement, columns, slot)
        } else {
            self.import(st, i, f, placement, columns, slot)
                .map_err(|e| (e, false))
        };
        let (e, from_copier) = match taken {
            Ok(stats) => return Ok(stats),
            Err(failed) => failed,
        };
        let what = match (fallback_for(&e, from_copier), e) {
            (Fallback::Sticky, RenderError::Import(why)) => {
                self.shared.perf.add(Counter::ImportsRefused, 1);
                let mut status = self.shared.status();
                if status.import_refused.is_none() {
                    tracing::warn!(
                        "the GPU can't take the decoder's frames ({why}): downloading them"
                    );
                    status.import_refused = Some(why);
                }
                "a frame the GPU can't import"
            }
            (Fallback::ThisFrame, e) => {
                tracing::warn!("downloading a frame the copier had no memory for: {e}");
                "a frame the copier had no memory for"
            }
            (_, e) => return Err(e),
        };
        let start = Instant::now();
        let down = match f.to_system() {
            Some(Ok(d)) => d,
            Some(Err(e)) => {
                // The frame doesn't know its file; the open does.
                let path = self.shared.status().path.clone().unwrap_or_default();
                return Err(RenderError::Invalid(format!(
                    "downloading {what}: {}",
                    e.or_path(&path)
                )));
            }
            None => return Err(RenderError::Invalid("a frame without planes".into())),
        };
        let mut stats = match columns {
            Some((x0, w)) => st.uploader.upload_placed(
                &self.gpu,
                &upload::Columns::new(&down, x0, w)?,
                placement,
                slot,
            )?,
            None => st
                .uploader
                .upload_placed(&self.gpu, &down, placement, slot)?,
        };
        stats.cpu_ms = start.elapsed().as_secs_f32() * 1e3;
        Ok(stats)
    }

    /// `f`'s planes imported and copied into `slot`, and `f` held until
    /// the GPU has read them. `Import` when the device or its driver
    /// can't take them. A frame of stream `i` that shows `columns` is
    /// refused (`Invalid`, which fails its upload): an imported picture
    /// would show whole as a half, and the copies can't cut it. The
    /// workers download such a member's frames, so none comes here.
    fn import(
        &self,
        st: &mut State,
        i: usize,
        f: &Arc<VideoFrame>,
        placement: &Placement,
        columns: Option<(u32, u32)>,
        slot: &GpuFrame,
    ) -> Result<UploadStats, RenderError> {
        if let Some((x0, w)) = columns {
            return Err(RenderError::Invalid(format!(
                "member {i} shows columns {x0} to {} of its picture, which an imported \
                 frame can't be cut to",
                u64::from(x0) + u64::from(w)
            )));
        }
        let layers = f.dmabuf().unwrap_or_default();
        let whole = SlotShape::of(f.layout(), f.size())?;
        let planes = dmabuf::plan(&whole, layers).map_err(RenderError::Import)?;
        let textures = st.importer.import(&self.gpu, f.as_ref(), &planes)?;
        let stats =
            st.uploader
                .upload_imported(&self.gpu, f.as_ref(), &textures, placement, slot)?;
        // The decoder writes the surface again once the frame is let go:
        // not before the GPU has read it. The textures wgpu keeps itself.
        let keep = f.clone();
        self.gpu.queue.on_submitted_work_done(move || drop(keep));
        self.shared.perf.add(Counter::FramesImported, 1);
        Ok(stats)
    }

    /// `f`'s planes copied out of its Vulkan image by the device's copier
    /// and into `slot`. The copy is waited for, so that `f` can go back to
    /// its decoder; the buffer is held until the GPU has read it. `Import`
    /// when the device isn't shared or the copier can't take the frame.
    /// An error comes with whether the copier gave it (`true`), which
    /// [`fallback_for`] tells apart from the slot's. With `columns`, the
    /// whole picture is copied and the slot filled from the columns'
    /// planes of the buffer.
    fn copy_out(
        &self,
        st: &mut State,
        f: &Arc<VideoFrame>,
        placement: &Placement,
        columns: Option<(u32, u32)>,
        slot: &GpuFrame,
    ) -> Result<UploadStats, (RenderError, bool)> {
        let start = Instant::now();
        let shared = self
            .gpu
            .shared_video()
            .map_err(|why| (RenderError::Import(why), false))?;
        let picture = f.vulkan().ok_or_else(|| {
            (
                RenderError::Invalid("a frame without a Vulkan image".into()),
                false,
            )
        })?;
        let regions = upload::shown_regions(f.as_ref(), placement).map_err(|e| (e, false))?;
        let copied = shared
            .copier
            .copy(picture, &regions)
            .map_err(|e| (e, true))?;
        shared.copier.wait(&copied).map_err(|e| (e, true))?;
        shared.copier.order_before(&self.gpu.queue, &copied);
        let uploaded = match columns {
            Some((x0, w)) => upload::Columns::new(f.as_ref(), x0, w).and_then(|cols| {
                let planes = cols.buffer_planes(&copied.planes)?;
                st.uploader.upload_from_buffer(
                    &self.gpu,
                    &cols,
                    &copied.buffer,
                    &planes,
                    placement,
                    slot,
                )
            }),
            None => st.uploader.upload_from_buffer(
                &self.gpu,
                f.as_ref(),
                &copied.buffer,
                &copied.planes,
                placement,
                slot,
            ),
        };
        let mut stats = uploaded.map_err(|e| (e, false))?;
        self.gpu.queue.on_submitted_work_done(move || drop(copied));
        stats.cpu_ms = start.elapsed().as_secs_f32() * 1e3;
        self.shared.perf.add(Counter::VulkanCopies, 1);
        Ok(stats)
    }

    /// An upload failed with `e`: the GPU, which stops uploading, or the
    /// frame, which isn't tried again.
    fn render_failed(&self, st: &mut State, epoch: u64, i: usize, f: &VideoFrame, e: RenderError) {
        if matches!(e, RenderError::Device(_)) {
            tracing::error!("the GPU failed: {e}");
            st.lost = true;
            let error = PlayerError::from(&e);
            self.shared.status().gpu_error = Some(error.clone());
            self.shared.event(PlayerEvent::GpuFailed { error });
        } else {
            self.upload_failed(st, epoch, i, f, &e);
        }
    }

    fn upload_failed(&self, st: &mut State, epoch: u64, i: usize, f: &VideoFrame, e: &RenderError) {
        tracing::warn!(stream = i, "can't upload the frame at {:?}: {e}", f.time);
        st.failed.retain(|&(ep, _, _)| ep == epoch);
        st.failed.insert((epoch, i, f.time));
        if self.shared.is_current(epoch) {
            self.shared.event(PlayerEvent::UploadFailed {
                stream: i,
                time: f.time,
                error: PlayerError::from(e),
            });
        }
    }
}

/// Where a stream's picture sits on the sphere, from its mapping, as
/// `spherecut frame` places it (an unknown stereo layout as mono).
pub(crate) fn placement_of(info: Option<&VideoStreamInfo>) -> Placement {
    let Some(info) = info else {
        return Placement::FULL;
    };
    let m = &info.mapping;
    let stereo = match m.stereo {
        StereoMode::TopBottom => Stereo::TopBottom,
        StereoMode::LeftRight => Stereo::LeftRight,
        _ => Stereo::Mono,
    };
    let [u0, v0, u1, v1] = m.cover;
    Placement {
        left: u0,
        top: v0,
        right: 1.0 - u1,
        bottom: 1.0 - v1,
        stereo,
    }
}

/// What becomes of a frame on its decoder's device that failed to go
/// into a slot there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fallback {
    /// Downloaded, and zero copy off for the opens after: the GPU
    /// refuses the decoder's frames.
    Sticky,
    /// Downloaded, this frame alone: the copier ran out of memory, which
    /// says nothing of the slot or of the next frame.
    ThisFrame,
    /// The upload fails as any other does: a slot without memory dies,
    /// a lost device stops uploads, and anything else drops the frame.
    Fail,
}

/// The columns of its picture the member at `place` of `group` shows
/// (M3 plan 15, D71): the spec's for its index among the members,
/// whatever the group's status, so that they hold while the group is
/// pending and after a refusal; `None` for a place that is no member, a
/// spec without columns and no group.
fn member_columns(group: Option<&LockGroup>, place: usize) -> Option<(u32, u32)> {
    let g = group?;
    let k = g.members.iter().position(|&m| m == place)?;
    g.spec.columns?.get(k).copied()
}

/// The fallback for `e`, from the copier (`from_copier`) or not. Out of
/// memory kills the slot only when the slot ran out (D34); the copier's
/// buffer is its own.
fn fallback_for(e: &RenderError, from_copier: bool) -> Fallback {
    match e {
        RenderError::Import(_) => Fallback::Sticky,
        RenderError::OutOfMemory(_) if from_copier => Fallback::ThisFrame,
        _ => Fallback::Fail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Ready slot holding a frame another slot holds already is freed:
    /// beside the Shown one (the slot was being shown while a pass read
    /// the slots, so the pass didn't see it and uploaded the frame again),
    /// or after a Ready one. Kept as wanted, it held the last free slot,
    /// and the frame after it that a landing's preroll waited for never
    /// came (a stress run's seed 738: shown 95 for both streams, Ready
    /// 96, 96, 97 and a second 95, nothing free, the second stream's 97
    /// in the cache). Frames of another open, or of a stream that wants
    /// none yet, don't count as the same.
    #[test]
    fn a_frame_in_two_slots_frees_the_second() {
        use spherecut_core::Rational;
        let t = |k: i64| Time(Rational::from_integer(k));
        let view = |index: usize, state: SlotState, stream: usize, epoch: u64, k: i64| SlotView {
            index,
            state,
            word: index as u64,
            frame: SlotFrame {
                stream,
                epoch,
                time: t(k),
                pts: k,
                run: 1,
                seq: k as u64,
                duration: Some(Time(Rational::ONE)),
            },
        };
        use SlotState::{Ready, Shown};
        type Rule = fn(&[SlotView], u64, &[Option<Vec<Time>>]) -> Vec<usize>;
        type Wanted = Vec<Option<Vec<Time>>>;
        let rule = |to_free: Rule| -> Result<(), String> {
            let both = |ks: &[i64]| Some(ks.iter().map(|&k| t(k)).collect::<Vec<_>>());
            let cases: [(&str, Vec<SlotView>, Wanted, Vec<usize>); 5] = [
                (
                    "seed 738's slots",
                    vec![
                        view(0, Shown, 0, 1, 95),
                        view(1, Shown, 1, 1, 95),
                        view(2, Ready, 0, 1, 96),
                        view(3, Ready, 1, 1, 96),
                        view(4, Ready, 1, 1, 95),
                        view(5, Ready, 0, 1, 97),
                    ],
                    vec![both(&[95, 96, 97]), both(&[95, 96, 97])],
                    vec![4],
                ),
                (
                    "two Ready slots of one frame",
                    vec![
                        view(0, Shown, 0, 1, 10),
                        view(1, Ready, 0, 1, 11),
                        view(2, Ready, 0, 1, 12),
                        view(3, Ready, 0, 1, 11),
                    ],
                    vec![both(&[10, 11, 12])],
                    vec![3],
                ),
                (
                    "a frame its stream doesn't want",
                    vec![view(0, Shown, 0, 1, 10), view(1, Ready, 0, 1, 9)],
                    vec![both(&[10, 11, 12])],
                    vec![1],
                ),
                (
                    "the same time in another open or another stream",
                    vec![
                        view(0, Shown, 0, 1, 10),
                        view(1, Ready, 0, 2, 10),
                        view(2, Ready, 1, 1, 10),
                    ],
                    vec![both(&[10, 11]), both(&[10, 11])],
                    vec![],
                ),
                (
                    "a stream that wants none yet",
                    vec![
                        view(0, Ready, 0, 1, 20),
                        view(1, Ready, 0, 1, 21),
                        view(2, Ready, 0, 1, 20),
                    ],
                    vec![None],
                    vec![2],
                ),
            ];
            for (name, views, wanted, want) in cases {
                let got = to_free(&views, 1, &wanted);
                if got != want {
                    return Err(format!("{name}: frees {got:?}, not {want:?}"));
                }
            }
            Ok(())
        };
        rule(to_free).unwrap();
        // Its control: the rule before, which freed only what a stream
        // didn't want.
        fn old(views: &[SlotView], epoch: u64, wanted: &[Option<Vec<Time>>]) -> Vec<usize> {
            views
                .iter()
                .filter(|v| {
                    v.state == SlotState::Ready
                        && v.frame.epoch == epoch
                        && wanted
                            .get(v.frame.stream)
                            .and_then(Option::as_ref)
                            .is_some_and(|w| !w.contains(&v.frame.time))
                })
                .map(|v| v.index)
                .collect()
        }
        let why = spherecut_testkit::control::must_fail("a frame's second slot kept", rule(old));
        assert_eq!(why, "seed 738's slots: frees [], not [4]");
    }

    #[test]
    fn only_the_slots_own_lack_of_memory_kills_it() {
        let oom = || RenderError::OutOfMemory("a copy out of the decoder");
        // The check: each failure, from the copier and from elsewhere.
        let rule = |fallback: fn(&RenderError, bool) -> Fallback| -> Result<(), String> {
            let want = [
                (
                    RenderError::Import("refused".into()),
                    true,
                    Fallback::Sticky,
                ),
                (
                    RenderError::Import("refused".into()),
                    false,
                    Fallback::Sticky,
                ),
                (oom(), true, Fallback::ThisFrame),
                (oom(), false, Fallback::Fail),
                (RenderError::Device("lost".into()), true, Fallback::Fail),
                (RenderError::Invalid("odd".into()), false, Fallback::Fail),
            ];
            for (e, from_copier, wanted) in want {
                let got = fallback(&e, from_copier);
                if got != wanted {
                    return Err(format!(
                        "{e} (copier: {from_copier}) is {got:?}, not {wanted:?}"
                    ));
                }
            }
            Ok(())
        };
        rule(fallback_for).unwrap();
        // Its control: the old rule, under which any lack of memory killed
        // the slot.
        fn old(e: &RenderError, _from_copier: bool) -> Fallback {
            match e {
                RenderError::Import(_) => Fallback::Sticky,
                _ => Fallback::Fail,
            }
        }
        let why =
            spherecut_testkit::control::must_fail("every lack of memory the slot's", rule(old));
        assert!(
            why.starts_with(
                "the GPU ran out of memory for a copy out of the decoder (copier: true) is Fail"
            ),
            "{why}"
        );
    }

    /// Each member of a group pending, locked or refused gets its
    /// columns, by its index among the members; a place that is no
    /// member, a spec without columns and no group get none.
    #[test]
    fn a_members_columns_hold_whatever_the_groups_status() {
        use crate::lock::{LockSpec, field};
        let columns = [(64, 64), (0, 64)];
        let spec = LockSpec {
            columns: Some(columns),
            ..LockSpec::default()
        };
        let group = |spec: LockSpec, status: LockStatus| LockGroup {
            status,
            ..LockGroup::pending(spec, [None, None])
        };
        let statuses = [
            LockStatus::Pending,
            LockStatus::Locked,
            LockStatus::Refused {
                field: field::START,
            },
        ];
        // The check: every place of every group, and no group.
        type Rule = fn(Option<&LockGroup>, usize) -> Option<(u32, u32)>;
        let rule = |member_columns: Rule| -> Result<(), String> {
            for status in statuses {
                let g = group(spec, status);
                let bare = group(LockSpec::default(), status);
                for place in 0..3 {
                    let want = g
                        .members
                        .iter()
                        .position(|&m| m == place)
                        .map(|k| columns[k]);
                    for (what, g, want) in [("", &g, want), ("without columns ", &bare, None)] {
                        let got = member_columns(Some(g), place);
                        if got != want {
                            return Err(format!(
                                "place {place} of a {status:?} group {what}gets {got:?}, not {want:?}"
                            ));
                        }
                    }
                }
            }
            match (0..3).find_map(|place| member_columns(None, place).map(|c| (place, c))) {
                Some((place, c)) => Err(format!("place {place} of no group gets {c:?}")),
                None => Ok(()),
            }
        };
        rule(member_columns).unwrap();
        // Control: the columns filtered by the group's status as the
        // pass filters the publish delay.
        fn locked_only(group: Option<&LockGroup>, place: usize) -> Option<(u32, u32)> {
            let g = group.filter(|g| g.status == LockStatus::Locked)?;
            let k = g.members.iter().position(|&m| m == place)?;
            g.spec.columns?.get(k).copied()
        }
        let why = spherecut_testkit::control::must_fail(
            "columns of a locked group only",
            rule(locked_only),
        );
        assert_eq!(
            why,
            "place 0 of a Pending group gets None, not Some((64, 64))"
        );
    }
}
