//! The decode workers, one per video stream, and the open worker that
//! starts them (M1 plan sections 8.1, 8.3 and 8.4, DECISIONS D34).
//!
//! **Opening.** The UI's `open` starts an open worker, which picks each
//! stream's decoder ([`crate::decoder::choose`], probing the file and,
//! the first time a stream needs them, running doctor's decode checks),
//! opens the file's audio through the seam slice 6 fills, then clears
//! what the file before left in the cache and the slots, and starts a
//! `decode-v{i}` worker per stream. Each worker opens its own decoder,
//! with the player's shutdown flag as its interrupt.
//!
//! A pair opened locked ([`crate::Player::open_locked`]) has both
//! streams' timing tables read through the backend first, whatever the
//! decoder preference, and its lock group pending in the status. The
//! worker that opens second compares the lenses, under the status lock
//! as it adds its stream's info, and locks the group or refuses it by
//! the field that differs. A member that can't open, or fails before it
//! has handed out a frame of the open, refuses the group with `"open"`,
//! pending or locked, and the other lens plays on alone (M3 plan
//! section 9).
//!
//! **Requests.** A worker takes one request at a time, the latest
//! winning: the UI stops the ones before with a new [`StopToken`]
//! generation before it sends the next, so a seek or a wait for room in
//! the cache that the next one makes pointless stops at its next frame.
//! A seek first moves the cache's playhead to its time (which frees the
//! frame the seek lands on from waiting for room), then looks in the
//! cache: a run holding the frame shown at the time answers it, and
//! decoding goes on from the end of that run. Otherwise the decoder seeks
//! and its frame starts a new run in the cache. A step follows the run
//! links in the cache, decoding only the frames they don't reach. The
//! frame a request lands on is pinned in the cache until the upload
//! thread has it in a slot ([`crate::FrameCache::pin`]).
//!
//! **Decoding ahead.** Between requests the worker decodes on, frame
//! after frame, into the cache, which holds it back once the window ahead
//! of the playhead is full. While the clock runs and the newest frame
//! decoded is more than two frames behind it, the decoder catches up
//! ([`VideoDecode::catch_up`]): it skips frames nothing refers to and
//! never hands out (so never downloads) a frame before the clock's time;
//! the frames it passed over count as decode-dropped. Once a frame at or
//! after that time is out, catching up ends. A worker that reached its
//! stream's end, or failed, is idle until a request comes. A seek or a
//! step the cache answers gives it a place to go on from, the end of the
//! run its landing is in, and it decodes on from there, so that playback
//! goes on past the run; one whose run reaches the stream's last frame
//! stays ended, and says so no second time. After a failure the decoder
//! is sought to that place, not taken to be at its last frame.
//!
//! **Backwards** (M5.7). Playing backwards, a worker decodes the
//! stretch before the frames held back from the playhead: it seeks to
//! the keyframe before the earliest of them ([`FrameCache::back_reach`])
//! and decodes forward from there into the cache, without waiting for
//! room, until it reaches that frame, which joins the new run to the old
//! one ([`Insert::Known`]), so that the upload thread and a step find the
//! frames before by their links. It waits while the window before the
//! playhead is full, and at the stream's first frame. When the clock has
//! run more than two frames before the earliest frame held, it decodes
//! the stretch holding the clock's time instead, and the frames between
//! count as decode-dropped: reverse plays at what the decoder reaches,
//! and the presenter says when it falls short. Forward again, decoding
//! goes on from the end of the run holding the frame at the playhead.
//!
//! **A locked pair** (M3 plan section 9). Once the group locks, the cache
//! runs both members from the group base ([`FrameCache::set_group`]), and
//! a request's playhead holds the base until both have landed it. The
//! members catch up to one time, the group's `until`, which a member more
//! than two frames behind the clock raises. When every member is that
//! far behind, it rises to the clock's time, so that the pair trails
//! together and catches up together, as an unlocked stream does;
//! otherwise to the clock's time or the newest frame the other holds,
//! whichever is earlier, so that the member behind catches up to the one
//! that leads and no further. Each member whose newest frame is before
//! it catches up to it, so that both skip to the same frame. A seek or a
//! step clears it. Decoding ahead, a member waiting for room may be told
//! by the cache's backstop to seek exactly to the trailing member's
//! newest frame instead ([`Insert::Resync`]). A member that can't decode
//! on once it has handed out a frame of the open, the group pending or
//! locked, ends the pair at its last frame, as a shorter lens does: the
//! stream's end is set there for the presenter, until a frame decoded
//! past it (a seek past the damage) puts back what was there. A seek or
//! a step at or past that end lands the pair on that last frame. Locked,
//! the pair takes every GPU slot.
//!
//! **Fallback.** A decoder that goes on in software says so with an
//! event, which the worker puts in the stream's status and the player's
//! events, so that the snapshot and the GUI's notice show it.
//!
//! [`FrameCache::set_group`]: crate::FrameCache::set_group

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use spherecut_core::{Clock, StopToken, Time, may_block};
use spherecut_media::backend::{
    DecodeMode, DecodeStats, DecoderEvent, Exactness, HwKind, HwOutput, MediaBackend, NextFrame,
    SeekMode, SeekOutcome, VaapiDrain, VideoDecode, VideoFrame, VideoRequest,
};
use spherecut_media::hw::GpuIds;
use spherecut_media::mp4::TrackTiming;
use spherecut_media::{HwDevice, MediaError};
use spherecut_render::vkshare::SharedVideo;

use crate::audio::{AudioOutputFactory, PlayerThreads};
use crate::cache::{Insert, WAIT_SLICE};
use crate::decoder::{self, DecoderChoice, DecoderPreference, HwSupport, StreamFormat};
use crate::lock::{LockSpec, LockStatus};
use crate::perf::{Counter, Stage};
use crate::player::{PlayerError, PlayerEvent};
use crate::shared::{
    Command, Landed, LockGroup, Place, Request, Shared, StreamStatus, Want, frames_between, lock,
};

/// How long an idle worker waits for a command before it looks at the
/// shutdown flag again.
const IDLE_WAIT: Duration = Duration::from_millis(50);

/// How long an open waits for the GUI's hardware checks before it runs
/// them itself. They take a few seconds; a minute means they hung.
const HW_LATER: Duration = Duration::from_secs(60);

/// What an open worker needs.
pub(crate) struct OpenJob {
    pub(crate) shared: Arc<Shared>,
    pub(crate) backend: Arc<dyn MediaBackend>,
    pub(crate) audio: Option<Arc<dyn AudioOutputFactory>>,
    pub(crate) path: PathBuf,
    pub(crate) epoch: u64,
    /// Each stream asked for, by its index in the file (`None` for the
    /// best), with the channel its worker takes requests from.
    pub(crate) streams: Vec<(Option<usize>, Receiver<Command>)>,
    pub(crate) decoder: DecoderPreference,
    /// The open's first request's token.
    pub(crate) token: StopToken,
    /// Stops when a newer open starts, or at shutdown.
    pub(crate) open_token: StopToken,
    /// The clock the player plays on, when the file has no audio.
    pub(crate) clock: Arc<dyn Clock>,
    /// Whether the GPU that renders is a discrete one, and its ids, which
    /// find its render node for doctor's checks.
    pub(crate) discrete: bool,
    pub(crate) gpu_ids: GpuIds,
    pub(crate) render_node: Option<PathBuf>,
    /// VA-API streams decode to DMA-BUFs (slice 5b): zero copy is on and
    /// the device imports them.
    pub(crate) zero_copy: bool,
    /// Vulkan Video streams decode on the renderer's device, shared so
    /// (path B): zero copy is on and the device was made shared.
    pub(crate) shared_video: Option<Arc<SharedVideo>>,
    /// Whether VA-API decoders wait for the pictures queued on their
    /// device ([`PlayerConfig::vaapi_drain`](crate::PlayerConfig::vaapi_drain)).
    pub(crate) vaapi_drain: VaapiDrain,
    /// How the two streams are locked, for a pair opened with
    /// [`Player::open_locked`](crate::Player::open_locked).
    pub(crate) lock: Option<LockSpec>,
}

impl OpenJob {
    fn stale(&self) -> bool {
        !self.shared.is_current(self.epoch)
    }

    pub(crate) fn run(self) {
        // A locked pair's tables, read through the backend before the
        // decoders are chosen, whatever the preference: `choose` probes
        // the file only under Auto.
        let group = self
            .lock
            .map(|spec| LockGroup::pending(spec, [0, 1].map(|m| self.timing(m))));
        let choices = self.choose();
        if self.stale() {
            return;
        }
        let audio = match &self.audio {
            Some(factory) => match factory.open(
                &self.path,
                &self.open_token,
                &PlayerThreads::new(
                    self.shared.handles.clone(),
                    self.shared.stop.shutdown_flag(),
                ),
            ) {
                Ok(a) => {
                    if !self.stale() {
                        self.shared.event(match &a {
                            Some(a) => PlayerEvent::AudioOpened {
                                output: a.stats().map(Box::new),
                            },
                            None => PlayerEvent::NoAudio,
                        });
                    }
                    a
                }
                Err(error) => {
                    tracing::warn!("no audio from {}: {error}", self.path.display());
                    if !self.stale() {
                        self.shared.event(PlayerEvent::AudioFailed { error });
                    }
                    None
                }
            },
            None => None,
        };
        let shared = self.shared.clone();
        let _open = lock(&shared.open_lock, "waiting for the open before");
        if self.stale() {
            return;
        }
        shared.cache.clear();
        shared.slots.discard_all();
        // A file with sound plays at the rates other than 1 on the
        // player's clock, with the sound muted (M5.7): the workers and the
        // presenter follow the one clock that switches.
        let audio = audio.map(|a| crate::rate::RatedOutput::wrap(a, self.clock.clone()));
        let clock = audio.as_ref().map_or(self.clock.clone(), |a| a.clock());
        let old_audio = {
            let mut st = shared.status();
            st.epoch = self.epoch;
            st.path = Some(self.path.clone());
            st.streams = self
                .streams
                .iter()
                .zip(&choices)
                .map(|((asked, _), c)| StreamStatus {
                    asked: *asked,
                    choice: Some(c.why.clone()),
                    ..StreamStatus::default()
                })
                .collect();
            // A locked pair's group, pending until both members open; none
            // for an unlocked open. The cache's group and the slots' pair
            // go under the same lock, so that a worker of the open before,
            // settling its group as this runs, never leaves them set.
            st.lock = group;
            shared.cache.set_group(None);
            shared.slots.set_pair(false);
            std::mem::replace(&mut st.audio, audio)
        };
        // The last open's audio, if this holds it last, outside the lock.
        drop(old_audio);
        shared.live.store(self.epoch, Ordering::Release);
        // An import the driver refused for an open before stays refused:
        // this one's frames are downloaded by the decoder, as without zero
        // copy, not one by one by the upload thread.
        let refused = shared.status().import_refused.clone();
        if let (Some(why), true) = (&refused, self.zero_copy || self.shared_video.is_some()) {
            tracing::info!("zero copy is off for this file: {why}");
        }
        let zero_copy = refused.is_none();
        let dmabuf = zero_copy && self.zero_copy;
        let wants_vulkan = choices.iter().any(|c| {
            matches!(
                c.mode,
                DecodeMode::Hardware {
                    kind: HwKind::Vulkan,
                    device: None,
                    ..
                }
            )
        });
        let vulkan = match &self.shared_video {
            Some(video) if zero_copy && wants_vulkan => shared.vulkan_device(video),
            _ => None,
        };
        for (stream, ((asked, rx), choice)) in self.streams.into_iter().zip(choices).enumerate() {
            tracing::info!(stream, "decoding {}", choice.why);
            let (mode, output) = member_on_device(
                choice.mode,
                dmabuf,
                vulkan.as_ref(),
                self.lock.as_ref(),
                stream,
            );
            let worker = Worker {
                shared: shared.clone(),
                backend: self.backend.clone(),
                epoch: self.epoch,
                stream,
                path: self.path.clone(),
                asked,
                mode,
                output,
                vaapi_drain: self.vaapi_drain,
                rx,
                clock: clock.clone(),
                token: self.token.clone(),
                pending: None,
                working: None,
                last: None,
                unsaved: false,
                resume: None,
                at_end: false,
                failed: false,
                reported: false,
                failed_end: None,
                frame_length: None,
                catching_up: None,
                seen: DecodeStats::default(),
                spec: self.lock,
                went_back: false,
                back_stuck: None,
            };
            if let Err(e) = shared.spawn(format!("decode-v{stream}"), move || worker.run()) {
                let error = PlayerError::new("thread_failed", format!("starting a decoder: {e}"));
                let group = shared.stream_and_group(
                    self.epoch,
                    stream,
                    |s| s.error = Some(error.clone()),
                    |st| st.member_failed(stream, false),
                );
                shared.event(PlayerEvent::OpenFailed { stream, error });
                for e in group {
                    shared.event(e);
                }
            }
        }
        shared.repaint();
    }

    /// Player stream `stream`'s timing tables, for its lock group: `None`
    /// for a track with no tables, or whose tables couldn't be read,
    /// which refuses the lock with `"timing"`.
    fn timing(&self, stream: usize) -> Option<TrackTiming> {
        let index = self.streams.get(stream).and_then(|(asked, _)| *asked)?;
        match self.backend.track_timing(&self.path, index) {
            Ok(Some(t)) => Some(t),
            Ok(None) => {
                tracing::info!(stream, "stream {index} has no timing tables to compare");
                None
            }
            Err(e) => {
                tracing::warn!(stream, "can't read stream {index}'s timing tables: {e}");
                None
            }
        }
    }

    /// Each stream's decoder, by the preference.
    fn choose(&self) -> Vec<DecoderChoice> {
        let auto = self.decoder == DecoderPreference::Auto;
        let report = if auto {
            self.backend.probe(&self.path).ok()
        } else {
            None
        };
        let formats: Vec<Option<StreamFormat>> = self
            .streams
            .iter()
            .map(|(asked, _)| report.as_ref().and_then(|r| StreamFormat::of(r, *asked)))
            .collect();
        let checked = formats.iter().flatten().any(|f| f.check_format().is_some());
        let support = if auto && checked {
            self.hw_support()
        } else {
            None
        };
        formats
            .iter()
            .map(|f| decoder::choose(self.decoder, support.as_ref(), f.as_ref(), self.discrete))
            .collect()
    }

    /// Doctor's checks: the player's, the GUI's once they end, or run now
    /// on the GPU's render node; kept for the opens after.
    fn hw_support(&self) -> Option<HwSupport> {
        let mut hw = lock(&self.shared.hw, "waiting for doctor's checks");
        if hw.is_none()
            && !self.stale()
            && let Some(later) = &self.shared.hw_later
        {
            *hw = later.wait(HW_LATER);
            if hw.is_none() {
                tracing::warn!("the GUI's hardware checks didn't come; running them again");
            }
        }
        if hw.is_none() && !self.stale() {
            let node =
                spherecut_media::hw::render_node(Some(&self.gpu_ids), self.render_node.as_deref());
            tracing::info!("checking hardware decoding on {node}");
            *hw = Some(HwSupport::check(&node.path));
        }
        hw.clone()
    }
}

/// A stream's decoder and what it hands frames out as, with zero copy
/// on: VA-API's exported as DMA-BUFs when `dmabuf`, Vulkan Video's left
/// on the renderer's device when FFmpeg's context on it is `vulkan`. A
/// VA-API member that shows `columns` of its picture (a packed LRV's
/// half) is downloaded even with `dmabuf`, since an imported DMA-BUF
/// can't be cut by the copies; a Vulkan one stays on the device, its
/// columns cut on the way out of the copier's buffer.
fn on_device(
    mode: DecodeMode,
    dmabuf: bool,
    vulkan: Option<&Arc<HwDevice>>,
    columns: Option<(u32, u32)>,
) -> (DecodeMode, HwOutput) {
    match (mode, vulkan) {
        (
            DecodeMode::Hardware {
                kind: HwKind::Vulkan,
                device: None,
                fallback,
            },
            Some(dev),
        ) => (
            DecodeMode::Hardware {
                kind: HwKind::Vulkan,
                device: Some(dev.clone()),
                fallback,
            },
            HwOutput::Vulkan,
        ),
        (
            mode @ DecodeMode::Hardware {
                kind: HwKind::VaApi,
                ..
            },
            _,
        ) if dmabuf && columns.is_none() => (mode, HwOutput::DrmPrime),
        (mode, _) => (mode, HwOutput::Download),
    }
}

/// [`on_device`] for the member at `place` (the spawn loop's index) of
/// an open locked by `lock`, with that member's columns.
fn member_on_device(
    mode: DecodeMode,
    dmabuf: bool,
    vulkan: Option<&Arc<HwDevice>>,
    lock: Option<&LockSpec>,
    place: usize,
) -> (DecodeMode, HwOutput) {
    on_device(mode, dmabuf, vulkan, spec_columns(lock, place))
}

/// The columns `lock` gives the member at `place`: the spec's for places
/// 0 and 1, the members of a pair opened locked; `None` without a lock,
/// for a spec without columns and for a place that is no member.
fn spec_columns(lock: Option<&LockSpec>, place: usize) -> Option<(u32, u32)> {
    lock?.columns?.get(place).copied()
}

/// Why a step of a request didn't get its frame.
enum Halt {
    /// A newer request, or shutdown, stopped it.
    Stopped,
    /// The decoder failed: the stream's status says why.
    Failed,
    /// Decoding ahead, a locked pair's member was told to seek exactly to
    /// this time by the cache's backstop ([`Insert::Resync`]).
    Resync(Time),
}

/// A decode worker.
struct Worker {
    shared: Arc<Shared>,
    backend: Arc<dyn MediaBackend>,
    epoch: u64,
    /// Its place in what was opened, the cache's key for it.
    stream: usize,
    path: PathBuf,
    asked: Option<usize>,
    mode: DecodeMode,
    /// What a device decoder hands frames out as.
    output: HwOutput,
    /// The VA-API drain its decoder is asked for.
    vaapi_drain: VaapiDrain,
    rx: Receiver<Command>,
    clock: Arc<dyn Clock>,
    /// The latest request's token: decoding ahead after it stops with it.
    token: StopToken,
    /// The request to work on next, and the one being worked on.
    pending: Option<Request>,
    working: Option<u64>,
    /// The frame the decoder handed out last, where it goes on from, and
    /// whether the cache hasn't taken it yet (a newer request stopped its
    /// wait for room).
    last: Option<Arc<VideoFrame>>,
    unsaved: bool,
    /// Decoding goes on from the end of the run holding the frame at
    /// this time, which a request found in the cache.
    resume: Option<Time>,
    at_end: bool,
    failed: bool,
    /// Whether the stream's status holds a failure, which a frame decoded
    /// after it (a seek past it) clears.
    reported: bool,
    /// The end a failure set for a locked pair's member, and the end and
    /// last frame it replaced, which a frame decoded at or past it puts
    /// back ([`Status::end_member`]).
    ///
    /// [`Status::end_member`]: crate::shared::Status::end_member
    failed_end: Option<(Time, Option<Time>, Option<Time>)>,
    /// A frame's length at the stream's rate, once open, for a frame that
    /// gives none.
    frame_length: Option<Time>,
    /// The clock time the decoder is catching up to.
    catching_up: Option<Time>,
    /// The decoder's numbers when last read.
    seen: DecodeStats,
    /// How the pair is locked, for a pair opened locked.
    spec: Option<LockSpec>,
    /// It decoded backwards last: forward again, it goes on from the end
    /// of the run holding the frame at the playhead.
    went_back: bool,
    /// Backwards, a pass before the frame at this time, with the playhead
    /// at the second, put no frame in: no pass again until one moves.
    back_stuck: Option<(Time, Time)>,
}

impl Worker {
    fn run(mut self) {
        let Some(mut dec) = self.open() else {
            return;
        };
        loop {
            let back = self.backwards();
            let idle = self.pending.is_none()
                && if back {
                    self.idle_back()
                } else {
                    self.is_idle()
                };
            if !self.take_commands(idle) {
                break;
            }
            if let Some(req) = self.pending.take() {
                self.resolve(dec.as_mut(), req);
            } else if self.backwards() {
                if !self.idle_back() {
                    let token = self.token.clone();
                    let _ = self.go_back(dec.as_mut(), &token);
                }
            } else if !self.is_idle() {
                self.decode_ahead(dec.as_mut());
            }
        }
        tracing::debug!(stream = self.stream, "decode worker ends");
    }

    /// Whether playback goes backwards. Forward again after it went
    /// backwards, decoding goes on from the end of the run holding the
    /// frame at the playhead, not from where the decoder was.
    fn backwards(&mut self) -> bool {
        let back = self.shared.reverse.load(Ordering::Acquire);
        if self.went_back && !back {
            let cache = &self.shared.cache;
            self.resume = cache
                .at_or_before(self.stream, cache.playhead())
                .map(|f| f.time);
        }
        self.went_back = back;
        back
    }

    /// Backwards, nothing to decode until a request comes: a failure, no
    /// frame yet, or the latest request stopped. The end doesn't count.
    fn idle_back(&self) -> bool {
        self.failed || self.last.is_none() || self.token.is_stopped()
    }

    /// Decode the stretch before the frames held back from the playhead
    /// (see the module docs), or wait a slice for the playhead to move
    /// while the window before it is full, at the stream's first frame,
    /// or with no current frame held.
    fn go_back(&mut self, dec: &mut dyn VideoDecode, token: &StopToken) -> Result<(), Halt> {
        let cache = self.shared.cache.clone();
        let seen = cache.generation();
        let wait = |cache: &crate::cache::FrameCache| {
            cache.wait_for_change(seen, WAIT_SLICE);
            Ok(())
        };
        self.resume = None;
        self.end_catch_up(dec);
        // Backwards nothing waits for room: a frame that did is passed
        // over.
        self.unsaved = false;
        let Some((earliest, full)) = cache.back_reach(self.stream) else {
            return wait(&cache);
        };
        let playhead = cache.playhead();
        if self.back_stuck == Some((earliest.time, playhead)) {
            return wait(&cache);
        }
        self.back_stuck = None;
        let tick = Time::from_pts(1, dec.info().time_base).ok();
        let before = tick.and_then(|t| earliest.time.checked_sub(t).ok());
        let Some(before) = before.filter(|b| !full && *b >= Time::ZERO) else {
            return wait(&cache);
        };
        // More than two frames behind the clock, the stretch holding its
        // time instead.
        let frame = earliest.duration.or(self.frame_length);
        let now = self.clock.time_at(Instant::now());
        let behind = self.clock.is_running()
            && frame
                .and_then(|f| f.checked_add(f).ok())
                .and_then(|two| now.checked_add(two).ok())
                .is_some_and(|t| t < earliest.time);
        let (seek_to, stop_at) = if behind {
            (now.max(Time::ZERO), now.max(Time::ZERO))
        } else {
            (before, earliest.time)
        };
        // A time among a keyframe's leading pictures (an open GOP's
        // B-frames shown before it, decoded after it) lands on that
        // keyframe, at or after the frame to come before: further back,
        // by a frame and then twice as far each time, until a seek lands
        // before it or the start is asked for.
        let mut target = seek_to;
        let mut back = frame.or(tick).unwrap_or(Time::ZERO);
        let first = loop {
            let outcome = dec.seek(target, SeekMode::Keyframe, token);
            self.take_events(dec);
            let first = match outcome {
                Ok(SeekOutcome::Frame { frame, .. }) => frame,
                Ok(SeekOutcome::Stopped) => return Err(Halt::Stopped),
                Err(e) => return Err(self.fail(e)),
            };
            if first.time < earliest.time || target <= Time::ZERO || back <= Time::ZERO {
                break first;
            }
            let Ok(next) = target.checked_sub(back) else {
                break first;
            };
            self.took(dec, first);
            target = next.max(Time::ZERO);
            back = back.checked_add(back).unwrap_or(back);
        };
        // A keyframe at or after the frame it should come before, from
        // the start too: no stretch before it to decode.
        if first.time >= earliest.time {
            self.took(dec, first);
            self.unsaved = false;
            return wait(&cache);
        }
        let mut last = first;
        let mut stored = 0u64;
        loop {
            self.took(dec, last.clone());
            self.unsaved = false;
            match cache.try_insert_until(self.stream, last.clone(), token) {
                Insert::Stopped => return Err(Halt::Stopped),
                Insert::Stored => stored += 1,
                _ => {}
            }
            if last.time >= stop_at || !self.shared.reverse.load(Ordering::Acquire) {
                break;
            }
            match dec.next_frame(token) {
                Ok(NextFrame::Frame(f)) => last = f,
                Ok(NextFrame::End) => break,
                Ok(NextFrame::Stopped) => return Err(Halt::Stopped),
                Err(e) => return Err(self.fail(e)),
            }
            self.take_events(dec);
        }
        if behind {
            let passed = frames_between(&Place::of_frame(&last), &Place::of_frame(&earliest));
            self.shared.perf.add(Counter::DecodeDropped, passed);
        }
        if stored == 0 {
            // Nothing went in (the window took none of it): decoding the
            // same stretch again would put nothing in either, so wait for
            // the playhead or the window to move.
            self.back_stuck = Some((earliest.time, playhead));
            let seen = cache.generation();
            cache.wait_for_change(seen, WAIT_SLICE);
            return Ok(());
        }
        self.shared.cache.wake();
        self.shared.repaint();
        Ok(())
    }

    /// Nothing to decode until a request comes: the end or a failure was
    /// reached, unless a request the cache answered since says where to
    /// go on from (decoding goes on from the end of the run it found,
    /// which may lie before the end, or past the failure), or the latest
    /// request was stopped (the next is on its way). Under the test's
    /// hook ([`Player::old_idle_rule`]), the end or a failure keeps the
    /// worker idle whatever the cache answered since.
    ///
    /// [`Player::old_idle_rule`]: crate::Player::old_idle_rule
    fn is_idle(&self) -> bool {
        let stuck = self.at_end || self.failed;
        let resumes = self.resume.is_some() && !self.old_idle();
        (stuck && !resumes) || self.last.is_none() || self.token.is_stopped()
    }

    /// Whether the test's hook keeps the rules from before a request the
    /// cache answered could take a worker on from the end or a failure.
    fn old_idle(&self) -> bool {
        self.shared.old_idle.load(Ordering::Acquire)
    }

    fn open(&mut self) -> Option<Box<dyn VideoDecode>> {
        let req = VideoRequest {
            stream: self.asked,
            decode: self.mode.clone(),
            output: self.output,
            vaapi_drain: self.vaapi_drain,
            interrupt: self.shared.stop.shutdown_flag(),
            place: Some(self.stream),
            ..VideoRequest::default()
        };
        match self.backend.open_video(&self.path, &req) {
            Ok(mut dec) => {
                if self.vaapi_drain != VaapiDrain::Off && dec.stats().drain_unavailable {
                    self.shared.perf.add(Counter::DrainUnavailable, 1);
                }
                let info = dec.info().clone();
                let path = dec.decode_path().clone();
                self.frame_length = info.frame_rate().map(|r| r.frame_duration());
                // With the other member's open, a locked pair's lenses are
                // compared under the same lock.
                let group = self.shared.stream_and_group(
                    self.epoch,
                    self.stream,
                    |s| {
                        s.opened = true;
                        s.info = Some(info.clone());
                        s.decode = Some(path);
                    },
                    |st| {
                        let mut events = st.settle_lock();
                        let current = self.shared.is_current(self.epoch);
                        // Locked, the pair takes every slot, and the cache
                        // runs the members from the group base from now
                        // on. Slots that died before the lock, an earlier
                        // open's or this one's while its lenses opened,
                        // stay dead and count against the floor too: a
                        // pair locked below it would wait for good for a
                        // slot death that never comes.
                        if current
                            && st
                                .lock
                                .as_ref()
                                .is_some_and(|g| g.status == LockStatus::Locked)
                        {
                            self.shared.slots.set_pair(true);
                            // Unlocked at once, the pair never ends at its
                            // shorter lens: that isn't said.
                            if let Some(refused) = st.below_floor(self.shared.slots.stats().active)
                            {
                                events.retain(|e| !matches!(e, PlayerEvent::LensShort { .. }));
                                events.push(refused);
                            }
                        }
                        if let Some(members) = st.grouped()
                            && current
                        {
                            self.shared.cache.set_group(Some(members));
                        }
                        events
                    },
                );
                self.start_audio(info.origin().ok());
                self.take_events(dec.as_mut());
                self.tell(PlayerEvent::Opened {
                    stream: self.stream,
                    info: Box::new(info),
                });
                for e in group {
                    self.tell(e);
                }
                Some(dec)
            }
            Err(e) => {
                if !self.shared.is_shut_down() {
                    let error = PlayerError::from(&e);
                    tracing::warn!(stream = self.stream, "can't open: {e}");
                    let stream = self.stream;
                    let group = self.shared.stream_and_group(
                        self.epoch,
                        stream,
                        |s| s.error = Some(error.clone()),
                        |st| st.member_failed(stream, false),
                    );
                    self.tell(PlayerEvent::OpenFailed { stream, error });
                    for e in group {
                        self.tell(e);
                    }
                    self.start_audio(None);
                }
                None
            }
        }
    }

    /// The first stream's first frame is clip time 0 for the audio too:
    /// start it decoding from there (only the first open counts).
    fn start_audio(&self, origin: Option<Time>) {
        if self.stream != 0 {
            return;
        }
        let audio = {
            let st = self.shared.status();
            (st.epoch == self.epoch).then(|| st.audio.clone()).flatten()
        };
        if let Some(audio) = audio {
            audio.start(origin);
        }
    }

    /// Take the commands waiting, the latest request winning, waiting for
    /// one first when `wait`. False once the worker should end.
    fn take_commands(&mut self, wait: bool) -> bool {
        if self.shared.is_shut_down() {
            return false;
        }
        let mut got = if wait {
            may_block("waiting for a decode request");
            match self.rx.recv_timeout(IDLE_WAIT) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        } else {
            None
        };
        loop {
            match got.take() {
                Some(Command::Close) => return false,
                Some(Command::Request(r)) => {
                    if self.pending.replace(r.clone()).is_some() {
                        self.count(|s| s.superseded += 1);
                    }
                    self.token = r.token;
                }
                None => {}
            }
            match self.rx.try_recv() {
                Ok(c) => got = Some(c),
                Err(TryRecvError::Empty) => return !self.shared.is_shut_down(),
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    fn resolve(&mut self, dec: &mut dyn VideoDecode, req: Request) {
        if req.token.is_stopped() {
            self.count(|s| s.superseded += 1);
            return;
        }
        self.count(|s| s.started += 1);
        self.working = Some(req.id);
        self.clear_until();
        let done = match req.want {
            Want::Seek { at, mode } => self.seek(dec, req.id, at, mode, &req.token),
            Want::Step { frames, from, mode } => {
                self.step(dec, req.id, frames, from, mode, &req.token)
            }
        };
        if let Err(Halt::Stopped) = done {
            self.count(|s| s.superseded += 1);
        }
        self.working = None;
    }

    fn seek(
        &mut self,
        dec: &mut dyn VideoDecode,
        id: u64,
        at: Time,
        mode: SeekMode,
        token: &StopToken,
    ) -> Result<(), Halt> {
        let cache = self.shared.cache.clone();
        // The frame the seek lands on is at or behind the playhead then,
        // so it never waits for room.
        self.playhead_for(id, at);
        if let Some(f) = cache.frame_at(self.stream, at) {
            self.count(|s| s.from_cache += 1);
            self.land(id, &f, None, token)?;
            self.resume = Some(f.time);
            return Ok(());
        }
        // The decoder moves: decoding goes on from where it lands, not
        // from the end of a run an earlier request found in the cache.
        self.resume = None;
        self.end_catch_up(dec);
        let outcome = dec.seek(at, mode, token);
        self.take_events(dec);
        match outcome {
            Ok(SeekOutcome::Frame {
                frame, exactness, ..
            }) => {
                self.count(|s| s.decoded += 1);
                self.took(dec, frame.clone());
                self.save(token)?;
                self.land(id, &frame, Some(exactness), token)
            }
            Ok(SeekOutcome::Stopped) => Err(Halt::Stopped),
            Err(e) => Err(self.fail(e)),
        }
    }

    fn step(
        &mut self,
        dec: &mut dyn VideoDecode,
        id: u64,
        frames: i32,
        from: Time,
        mode: SeekMode,
        token: &StopToken,
    ) -> Result<(), Halt> {
        let cache = self.shared.cache.clone();
        // From where it starts, as a seek's, so that the frames found on
        // the way never wait for room: the presenter leaves a step's
        // playhead to the worker, and the playhead a seek superseded
        // before it started gave may never have reached the cache.
        self.playhead_for(id, from);
        let start = match mode {
            SeekMode::Exact => cache.get(self.stream, from),
            // Where `seek` would land: the frame shown there if the
            // cache can tell, else the keyframe.
            SeekMode::Keyframe => cache.frame_at(self.stream, from),
        };
        let mut cur = match start {
            Some(f) => f,
            None => self.position(dec, from, mode, token)?,
        };
        for _ in 0..frames.unsigned_abs() {
            if token.is_stopped() {
                return Err(Halt::Stopped);
            }
            let linked = if frames > 0 {
                cache.next_after(self.stream, cur.time)
            } else {
                cache.prev_before(self.stream, cur.time)
            };
            let next = match linked {
                Some(f) => Some(f),
                None if frames > 0 => self.decode_after(dec, &cur, token)?,
                None => self.decode_before(dec, &cur, token)?,
            };
            let Some(next) = next else {
                break;
            };
            cur = next;
            self.playhead_for(id, cur.time);
        }
        self.land(id, &cur, None, token)?;
        self.resume = Some(cur.time);
        Ok(())
    }

    /// The decoder at the frame a seek to `at` by `mode` lands on: where
    /// it is, or sought there. After a failure the decoder is wherever
    /// the failed call left it, not at the last frame it handed out, so
    /// it is sought.
    fn position(
        &mut self,
        dec: &mut dyn VideoDecode,
        at: Time,
        mode: SeekMode,
        token: &StopToken,
    ) -> Result<Arc<VideoFrame>, Halt> {
        if mode == SeekMode::Exact
            && (!self.failed || self.old_idle())
            && let Some(last) = &self.last
            && last.time == at
        {
            return Ok(last.clone());
        }
        self.end_catch_up(dec);
        let outcome = dec.seek(at, mode, token);
        self.take_events(dec);
        match outcome {
            Ok(SeekOutcome::Frame { frame, .. }) => {
                self.took(dec, frame.clone());
                self.save(token)?;
                Ok(frame)
            }
            Ok(SeekOutcome::Stopped) => Err(Halt::Stopped),
            Err(e) => Err(self.fail(e)),
        }
    }

    /// The frame after `cur`, decoded; `None` at the end.
    fn decode_after(
        &mut self,
        dec: &mut dyn VideoDecode,
        cur: &VideoFrame,
        token: &StopToken,
    ) -> Result<Option<Arc<VideoFrame>>, Halt> {
        self.position(dec, cur.time, SeekMode::Exact, token)?;
        if self.at_end {
            return Ok(None);
        }
        self.end_catch_up(dec);
        self.next(dec, token)
    }

    /// The frame before `cur`, decoded: the one shown a tick before it;
    /// `None` at the first.
    fn decode_before(
        &mut self,
        dec: &mut dyn VideoDecode,
        cur: &VideoFrame,
        token: &StopToken,
    ) -> Result<Option<Arc<VideoFrame>>, Halt> {
        let tick = Time::from_pts(1, dec.info().time_base);
        let Some(before) = tick.ok().and_then(|t| cur.time.checked_sub(t).ok()) else {
            return Ok(None);
        };
        let f = self.position(dec, before, SeekMode::Exact, token)?;
        Ok((f.time < cur.time).then_some(f))
    }

    /// The decoder's next frame, into the cache.
    fn next(
        &mut self,
        dec: &mut dyn VideoDecode,
        token: &StopToken,
    ) -> Result<Option<Arc<VideoFrame>>, Halt> {
        let got = dec.next_frame(token);
        self.take_events(dec);
        match got {
            Ok(NextFrame::Frame(f)) => {
                if self.catching_up.is_some()
                    && let Some(prev) = &self.last
                {
                    let skipped = frames_between(&Place::of_frame(prev), &Place::of_frame(&f));
                    self.shared.perf.add(Counter::DecodeDropped, skipped);
                }
                if self.catching_up.is_some_and(|until| f.time >= until) {
                    self.end_catch_up(dec);
                }
                self.took(dec, f.clone());
                self.save(token)?;
                Ok(Some(f))
            }
            Ok(NextFrame::End) => {
                self.at_end = true;
                let last = self.last.as_ref().map(|l| l.time);
                let end = self
                    .last
                    .as_ref()
                    .and_then(|l| l.time.checked_add(l.duration?).ok());
                self.shared.stream(self.epoch, self.stream, |s| {
                    s.end = end;
                    s.last = last;
                });
                self.tell(PlayerEvent::StreamEnded {
                    stream: self.stream,
                });
                Ok(None)
            }
            Ok(NextFrame::Stopped) => Err(Halt::Stopped),
            Err(e) => Err(self.fail(e)),
        }
    }

    fn decode_ahead(&mut self, dec: &mut dyn VideoDecode) {
        let token = self.token.clone();
        let mut went = self.go_ahead(dec, &token);
        while let Err(Halt::Resync(at)) = went {
            went = self.resync(dec, at, &token);
        }
    }

    /// Decode the next frame ahead into the cache, going on first from
    /// where a request left off.
    fn go_ahead(&mut self, dec: &mut dyn VideoDecode, token: &StopToken) -> Result<(), Halt> {
        let cache = self.shared.cache.clone();
        if let Some(t) = self.resume.take() {
            // A frame the cache had no room for is passed over unless it
            // fits now: the run in the cache says where to go on from.
            if self.unsaved
                && let Some(last) = self.last.clone()
            {
                if cache.try_insert_until(self.stream, last, token) == Insert::Stopped {
                    self.resume = Some(t);
                    return Err(Halt::Stopped);
                }
                self.unsaved = false;
            }
            if let Some(end) = cache.run_end(self.stream, t) {
                match self.position(dec, end.time, SeekMode::Exact, token) {
                    Ok(_) => {}
                    Err(Halt::Stopped) => {
                        self.resume = Some(t);
                        return Err(Halt::Stopped);
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        self.save(token)?;
        if self.is_idle() {
            return Ok(());
        }
        self.catch_up(dec);
        self.next(dec, token).map(|_| ())
    }

    /// The cache's backstop held a locked pair's base at `at`, the
    /// trailing member's newest frame: put this member's frame there in,
    /// seeking exactly to it unless it is the frame that waited for room
    /// (which is passed over otherwise), and decode on from it. The
    /// clock stays where it is.
    fn resync(
        &mut self,
        dec: &mut dyn VideoDecode,
        at: Time,
        token: &StopToken,
    ) -> Result<(), Halt> {
        self.resume = None;
        let went = if self.last.as_ref().is_some_and(|l| l.time == at) {
            self.save(token)
        } else {
            self.unsaved = false;
            self.position(dec, at, SeekMode::Exact, token).map(|_| ())
        };
        // Done or failed, the backstop no longer waits for this member; a
        // newer request that stopped it holds the base instead.
        if !matches!(went, Err(Halt::Stopped)) {
            self.shared.cache.landed(self.stream, None);
        }
        went
    }

    /// Start or go on catching up when the newest frame is more than two
    /// frames behind the running clock.
    fn catch_up(&mut self, dec: &mut dyn VideoDecode) {
        if !self.clock.is_running() {
            self.end_catch_up(dec);
            return;
        }
        let Some(last) = &self.last else {
            return;
        };
        let newest = last.time;
        let Some(frame) = last
            .duration
            .or_else(|| dec.info().frame_rate().map(|r| r.frame_duration()))
        else {
            return;
        };
        let now = self.clock.time_at(Instant::now());
        let behind = now
            .checked_sub(newest)
            .ok()
            .zip(frame.checked_add(frame).ok())
            .is_some_and(|(lag, two)| lag > two);
        let until = match self.group_until(now, frame, behind) {
            // A locked pair's member catches up only to the group's time,
            // whichever member raised it, so that both skip to one frame.
            Some(until) => until.filter(|&u| newest < u && self.catching_up != Some(u)),
            None => (behind && self.catching_up.is_none_or(|until| now > until)).then_some(now),
        };
        if let Some(until) = until {
            dec.catch_up(Some(until));
            if self.catching_up.replace(until).is_none() {
                self.shared
                    .stream(self.epoch, self.stream, |s| s.catching_up = true);
            }
        }
    }

    /// A locked pair's catch-up time, given the clock's time `now`, a
    /// frame's length `frame`, and whether this member's newest frame is
    /// more than two frames behind `now`: the group's `until`, which a
    /// member behind raises to `now` when every other member's newest is
    /// behind too, so that a pair trailing the clock together catches up
    /// to it; else to `now` or the newest frame every other member holds,
    /// whichever is earlier, so that the member behind catches up to the
    /// one that leads and no further. `None` unless the pair is locked
    /// with its group base on: the stream then catches up on its own.
    /// Under the test switch `old_until`, every rise is capped at the
    /// newest frame the others hold.
    fn group_until(&self, now: Time, frame: Time, behind: bool) -> Option<Option<Time>> {
        let spec = self.spec.filter(|s| !s.test.no_group_base)?;
        let two = frame.checked_add(frame).ok()?;
        let cache = &self.shared.cache;
        let mut st = self.shared.status();
        if st.epoch != self.epoch {
            return None;
        }
        let members = st.grouped().filter(|m| m.contains(&self.stream))?;
        let others = || members.iter().filter(|&&m| m != self.stream);
        // Each other member's newest frame in the cache, at or before
        // the newest it handed out (frames a seek back left ahead lie
        // past it).
        let held = others()
            .map(|&m| {
                let newest = st.streams.get(m)?.newest?;
                Some(cache.at_or_before(m, newest)?.time)
            })
            .collect::<Option<Vec<Time>>>()
            .and_then(|h| h.into_iter().min());
        // Whether every other member's newest frame handed out is more
        // than two frames behind `now` too.
        let all_behind = others().all(|&m| {
            st.streams
                .get(m)
                .and_then(|s| s.newest)
                .and_then(|n| now.checked_sub(n).ok())
                .is_some_and(|lag| lag > two)
        });
        let g = st.lock.as_mut()?;
        if behind && let Some(held) = held {
            let to = if all_behind && !spec.test.old_until {
                now
            } else {
                now.min(held)
            };
            if g.until.is_none_or(|u| u < to) {
                g.until = Some(to);
            }
        }
        Some(g.until)
    }

    /// A seek or a step clears a locked pair's catch-up time.
    fn clear_until(&self) {
        if !self.spec.is_some_and(|s| !s.test.no_group_base) {
            return;
        }
        let mut st = self.shared.status();
        if st.epoch == self.epoch
            && let Some(g) = st.lock.as_mut()
        {
            g.until = None;
        }
    }

    /// Move the cache's playhead to `at` for request `id`: as a seek's,
    /// which a locked pair's group base follows until every member has
    /// landed it, unless the test's switch keeps the old common time.
    fn playhead_for(&self, id: u64, at: Time) {
        let cache = &self.shared.cache;
        if self.spec.is_some_and(|s| s.test.old_base_in_seeks) {
            cache.set_playhead(at);
        } else {
            cache.seek_playhead(self.stream, id, at);
        }
    }

    fn end_catch_up(&mut self, dec: &mut dyn VideoDecode) {
        if self.catching_up.take().is_some() {
            dec.catch_up(None);
            self.shared
                .stream(self.epoch, self.stream, |s| s.catching_up = false);
        }
    }

    /// The decoder handed out `f`: counted in the stream's status, with
    /// the frames decoded since the last, which clears a failure it
    /// reported.
    fn took(&mut self, dec: &mut dyn VideoDecode, f: Arc<VideoFrame>) {
        let time = f.time;
        self.last = Some(f);
        self.unsaved = true;
        self.at_end = false;
        self.failed = false;
        let stats = dec.stats();
        let perf = &self.shared.perf;
        let decoded = stats
            .frames_decoded
            .saturating_sub(self.seen.frames_decoded);
        perf.add(Counter::FramesDecoded, decoded);
        perf.record(Stage::Decode, stats.last_decode_ms as f32);
        perf.record_decode(self.stream, stats.last_decode_ms as f32);
        if stats.last_download_ms > 0.0 {
            perf.record(Stage::Download, stats.last_download_ms as f32);
        }
        if stats.last_convert_ms > 0.0 {
            perf.record(Stage::Convert, stats.last_convert_ms as f32);
        }
        // A VA-API decoder's drains since the frame before; none with the
        // drain off.
        if stats.drains > self.seen.drains {
            if stats.last_drain_ms > 0.0 {
                perf.record(Stage::Drain, stats.last_drain_ms as f32);
                perf.record_drain_waits(stats.last_drain_waited);
            }
            let since = |now: u64, then: u64| now.saturating_sub(then);
            perf.add(
                Counter::DrainWaited,
                since(stats.drain_waited, self.seen.drain_waited),
            );
            perf.add(
                Counter::DrainErrors,
                since(stats.drain_errors, self.seen.drain_errors),
            );
            perf.add(
                Counter::DrainOverflow,
                since(stats.drain_overflow, self.seen.drain_overflow),
            );
        }
        self.seen = stats;
        let cleared = std::mem::take(&mut self.reported);
        // Decoding went on past the end a failure set: it wasn't the end.
        let unended = self.failed_end.filter(|&(end, ..)| time >= end);
        if unended.is_some() {
            self.failed_end = None;
        }
        self.shared.stream(self.epoch, self.stream, |s| {
            s.handed_out += 1;
            s.newest = Some(time);
            s.decoded += decoded;
            if cleared {
                s.error = None;
                s.failed_request = None;
            }
            if let Some((end, before_end, before_last)) = unended
                && s.end == Some(end)
            {
                s.end = before_end;
                s.last = before_last;
            }
        });
    }

    /// Put the frame last handed out in the cache, waiting for room;
    /// stopped, it stays to put in later. Decoding ahead, a locked pair's
    /// member may be told to seek to the backstop's time instead.
    fn save(&mut self, token: &StopToken) -> Result<(), Halt> {
        let Some(f) = self.last.clone().filter(|_| self.unsaved) else {
            return Ok(());
        };
        let cache = &self.shared.cache;
        let got = if self.working.is_none() && !self.spec.is_some_and(|s| s.test.no_resync) {
            cache.insert_ahead(self.stream, f, token)
        } else {
            cache.insert(self.stream, f, token)
        };
        match got {
            Insert::Stopped => Err(Halt::Stopped),
            Insert::Resync { at } => Err(Halt::Resync(at)),
            _ => {
                self.unsaved = false;
                Ok(())
            }
        }
    }

    /// Tell the presenter that request `id` found `f`, pinned in the cache
    /// while `id` is the target (until the presenter has every stream's
    /// up, or a newer request comes): the frames decoded on from a
    /// keyframe behind the time asked for, or another stream's worker
    /// moving the playhead, would otherwise have it evicted first.
    fn land(
        &self,
        id: u64,
        f: &Arc<VideoFrame>,
        exactness: Option<Exactness>,
        token: &StopToken,
    ) -> Result<(), Halt> {
        if self.shared.cache.pin(self.stream, f.clone(), token) == Insert::Stopped {
            return Err(Halt::Stopped);
        }
        self.shared.cache.landed(self.stream, Some(id));
        let landed = Landed {
            id,
            time: f.time,
            pts: f.pts,
            exactness,
        };
        self.shared
            .stream(self.epoch, self.stream, |s| s.landed = Some(landed));
        // The upload thread looks again, for the frame to upload first.
        self.shared.cache.wake();
        self.shared.repaint();
        Ok(())
    }

    /// The decoder failed with `e`, after any fallback to software: say
    /// so, unless it was shut down. A lock group, pending or locked, of
    /// a member that failed before it handed out a frame of the open is
    /// refused with `"open"` ([`Status::member_failed`]), its cache group
    /// let go under the same lock, so that the other lens plays on alone;
    /// the pair of one that handed out a frame ends at its last
    /// ([`Status::end_member`]).
    ///
    /// [`Status::member_failed`]: crate::shared::Status::member_failed
    /// [`Status::end_member`]: crate::shared::Status::end_member
    fn fail(&mut self, e: MediaError) -> Halt {
        self.failed = true;
        if self.shared.is_shut_down() {
            return Halt::Stopped;
        }
        tracing::warn!(stream = self.stream, "decoding failed: {e}");
        self.reported = true;
        let error = PlayerError::from(&e);
        let working = self.working;
        let stream = self.stream;
        // Where this member's last frame starts and ends, if it handed one
        // out: a frame without a duration lasts a frame of the stream's
        // rate.
        let last = self.last.as_ref().and_then(|l| {
            let length = l.duration.or(self.frame_length)?;
            Some((l.time.checked_add(length).ok()?, l.time))
        });
        let handed_out = self.last.is_some();
        let cache = &self.shared.cache;
        let mut ended = None;
        let group = self.shared.stream_and_group(
            self.epoch,
            stream,
            |s| {
                s.error = Some(error.clone());
                s.failed_request = working;
            },
            |st| {
                if let Some((end, at)) = last
                    && let Some(before) = st.end_member(stream, end, at)
                {
                    ended = Some((end, before.0, before.1));
                }
                let refused = st.member_failed(stream, handed_out);
                if refused.is_some() {
                    cache.set_group(None);
                }
                refused
            },
        );
        if ended.is_some() {
            self.failed_end = ended;
        }
        // A locked pair's base no longer waits for this member's landing.
        if let Some(id) = working {
            self.shared.cache.landed(stream, Some(id));
        }
        self.tell(PlayerEvent::DecodeFailed { stream, error });
        for e in group {
            self.tell(e);
        }
        Halt::Failed
    }

    fn take_events(&mut self, dec: &mut dyn VideoDecode) {
        for e in dec.take_events() {
            match e {
                DecoderEvent::FellBack { from, reason } => {
                    tracing::warn!(
                        stream = self.stream,
                        "{from} decoding goes on in software: {reason}"
                    );
                    let path = dec.decode_path().clone();
                    let fallback = (from, reason.clone());
                    self.shared.stream(self.epoch, self.stream, |s| {
                        s.fallback = Some(fallback);
                        s.decode = Some(path);
                    });
                    self.tell(PlayerEvent::FellBack {
                        stream: self.stream,
                        from,
                        reason,
                    });
                }
                event => self.tell(PlayerEvent::Decoder {
                    stream: self.stream,
                    event,
                }),
            }
        }
    }

    fn count(&self, f: impl FnOnce(&mut crate::shared::SeekCounts)) {
        self.shared
            .stream(self.epoch, self.stream, |s| f(&mut s.seeks));
    }

    /// An event, if this open is still the latest.
    fn tell(&self, e: PlayerEvent) {
        if self.shared.is_current(self.epoch) {
            self.shared.event(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use spherecut_media::backend::Fallback;
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// What `member_on_device` gives, as the table reads it.
    type OnDevice = fn(
        DecodeMode,
        bool,
        Option<&Arc<HwDevice>>,
        Option<&LockSpec>,
        usize,
    ) -> (DecodeMode, HwOutput);

    /// A mode's kind, and whether it names a device.
    fn kind(mode: &DecodeMode) -> (Option<HwKind>, bool) {
        match mode {
            DecodeMode::Software => (None, false),
            DecodeMode::Hardware { kind, device, .. } => (Some(*kind), device.is_some()),
        }
    }

    /// Every decoder over dmabuf on and off, a spec with columns, one
    /// without and no lock, at places 0, 1 and 2 (no member): a VA-API
    /// member with columns is downloaded even with dmabuf on, one without
    /// (or no member) exported as DMA-BUFs; Vulkan on the renderer's
    /// device stays there with columns; the rest as without a lock.
    #[test]
    fn a_vaapi_member_with_columns_is_downloaded() {
        let device = Arc::new(
            HwDevice::open("vulkan", Some("llvmpipe")).unwrap_or_else(|e| {
                panic!(
                    "{e}; Tier 1 needs FFmpeg's Vulkan device on Mesa's lavapipe \
                     (mesa-vulkan-drivers on Fedora and Ubuntu, vulkan-swrast on Arch)"
                )
            }),
        );
        let hardware = |kind| DecodeMode::Hardware {
            kind,
            device: None,
            fallback: Fallback::Software,
        };
        // Each decoder, with the renderer's device as FFmpeg's context or
        // without it.
        let decoders = [
            ("VA-API", hardware(HwKind::VaApi), None),
            (
                "Vulkan with a device",
                hardware(HwKind::Vulkan),
                Some(&device),
            ),
            ("Vulkan without one", hardware(HwKind::Vulkan), None),
            ("software", DecodeMode::Software, None),
        ];
        let cropped = LockSpec {
            columns: Some([(64, 64), (0, 64)]),
            ..LockSpec::default()
        };
        let whole = LockSpec::default();
        let specs = [
            ("a spec with columns", Some(&cropped)),
            ("a spec without", Some(&whole)),
            ("no lock", None),
        ];
        // The check: every row's decoder and output.
        let table = |member_on_device: OnDevice| -> Result<usize, String> {
            let mut rows = 0;
            for (name, mode, vulkan) in &decoders {
                for dmabuf in [true, false] {
                    for (spec_name, spec) in specs {
                        for place in 0..3 {
                            let (got, output) =
                                member_on_device(mode.clone(), dmabuf, *vulkan, spec, place);
                            let has_columns =
                                spec.is_some_and(|s| s.columns.is_some()) && place < 2;
                            let want = match (kind(mode).0, vulkan) {
                                (Some(HwKind::VaApi), _) if dmabuf && !has_columns => {
                                    ((Some(HwKind::VaApi), false), HwOutput::DrmPrime)
                                }
                                (Some(HwKind::VaApi), _) => {
                                    ((Some(HwKind::VaApi), false), HwOutput::Download)
                                }
                                (Some(HwKind::Vulkan), Some(_)) => {
                                    ((Some(HwKind::Vulkan), true), HwOutput::Vulkan)
                                }
                                (k, _) => ((k, false), HwOutput::Download),
                            };
                            let same_device = match (&got, vulkan) {
                                (
                                    DecodeMode::Hardware {
                                        device: Some(d), ..
                                    },
                                    Some(v),
                                ) => Arc::ptr_eq(d, v),
                                _ => true,
                            };
                            if (kind(&got), output) != want || !same_device {
                                return Err(format!(
                                    "{name}, dmabuf {dmabuf}, {spec_name}, place {place}: \
                                     {:?} as {output:?}, not {want:?}",
                                    kind(&got)
                                ));
                            }
                            rows += 1;
                        }
                    }
                }
            }
            Ok(rows)
        };
        assert_eq!(table(member_on_device), Ok(4 * 2 * 3 * 3));
        // Control: a call site that passes on_device no columns, as one
        // at the spawn loop that passed none would.
        fn uncropped(
            mode: DecodeMode,
            dmabuf: bool,
            vulkan: Option<&Arc<HwDevice>>,
            _lock: Option<&LockSpec>,
            _place: usize,
        ) -> (DecodeMode, HwOutput) {
            on_device(mode, dmabuf, vulkan, None)
        }
        let why = must_fail("on_device passed no columns", table(uncropped));
        assert_eq!(
            why,
            "VA-API, dmabuf true, a spec with columns, place 0: (Some(VaApi), false) as DrmPrime, \
             not ((Some(VaApi), false), Download)"
        );
    }
}
