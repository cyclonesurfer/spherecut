//! Backends that stand in for `FfmpegBackend` in tests (M1 plan section
//! 3.2): [`SyntheticBackend`] makes frames in memory, as slowly as a test
//! asks, [`GatedBackend`] holds another backend's opens and decodes
//! until its [`Gate`] is released, and [`StreamHold`] holds one stream's
//! frames of another backend past a count, until its [`Hold`] is
//! released, while every other stream goes straight through (M3 plan
//! amendment 6's lens held back).
//!
//! None of them reads a file: the path a test opens is only a name. They
//! let the playback engine's tests (a decoder that takes 50 ms a frame,
//! one that never answers) run without FFmpeg or a clock that matters.
//!
//! The M1 plan's third, `FaultBackend`, which has a device fail a chosen
//! frame, needs media's `fault-injection` feature, which only this
//! crate's dev-dependency turns on (DECISIONS D30), so it lives with the
//! tests that use it, in `tests/fallback.rs`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use spherecut_core::video::{ColorFamily, PixelLayout, PlaneDesc, SampleBytes, VideoPlanes};
use spherecut_core::{FrameRate, Rounding, StopToken, Time};
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioChunk, AudioDecode, AudioRequest, AudioStreamInfo, DecodePath, DecodeStats, DecoderEvent,
    Exactness, MediaBackend, NextAudio, NextFrame, SeekCost, SeekMode, SeekOutcome, SourceMapping,
    Timing, VideoDecode, VideoFrame, VideoRequest, VideoStreamInfo,
};
use spherecut_media::color::{self, ColorContext};
use spherecut_media::mp4::TrackTiming;
use spherecut_media::probe::{ProbeError, ProbeReport};
use spherecut_media::spherical::Projection;

use crate::media::CLIP_COLOR;

/// A clip [`SyntheticBackend`] decodes: `frames` frames of `width` ×
/// `height` 8-bit 4:2:0 at `rate`, a keyframe every `keyint`, each taking
/// `frame_cost` to decode. Frame `n` has pts `n` in a time base of one
/// frame, and says which it is (see [`frame_index`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntheticClip {
    pub width: u32,
    pub height: u32,
    pub rate: FrameRate,
    pub frames: u64,
    pub keyint: u64,
    pub frame_cost: Duration,
}

impl Default for SyntheticClip {
    /// 30 frames of 64x32 at 30 fps, a keyframe every 8, decoded at once.
    fn default() -> Self {
        SyntheticClip {
            width: 64,
            height: 32,
            rate: FrameRate::FPS_30,
            frames: 30,
            keyint: 8,
            frame_cost: Duration::ZERO,
        }
    }
}

/// Decodes [`SyntheticClip`]s, whatever the path. A seek decodes from the
/// keyframe before its target, or forward from the frame last handed out
/// when that is closer, at `frame_cost` a frame, and stops between frames
/// (and every millisecond within one) once its token says to. With
/// `audio`, the clip has [`SyntheticAudio`]; without, it has no audio
/// stream. Every stream asked for is the clip, as stream 0, and its
/// timing tables are those an MP4 track of the clip would have
/// ([`MediaBackend::track_timing`]).
#[derive(Debug, Clone, Default)]
pub struct SyntheticBackend {
    pub clip: SyntheticClip,
    pub audio: Option<SyntheticAudio>,
}

impl SyntheticBackend {
    pub fn new(clip: SyntheticClip) -> Self {
        SyntheticBackend { clip, audio: None }
    }

    /// `clip`, with `audio`.
    pub fn with_audio(clip: SyntheticClip, audio: SyntheticAudio) -> Self {
        SyntheticBackend {
            clip,
            audio: Some(audio),
        }
    }
}

/// The audio a [`SyntheticBackend`] decodes, at whatever rate and channel
/// count the output asks for: from clip time 0 for `duration`, sample `i`
/// is [`audio_sample`]`(i)` in every channel, in chunks of
/// [`AUDIO_CHUNK`] frames; before 0 it is silence. A seek lands exactly
/// on sample round(at × rate). While `valve` is closed, decoding waits
/// (a decode stall).
#[derive(Debug, Clone)]
pub struct SyntheticAudio {
    pub duration: Time,
    pub valve: Gate,
}

impl SyntheticAudio {
    /// `duration` of audio, its valve open.
    pub fn new(duration: Time) -> Self {
        let valve = Gate::new();
        valve.release();
        SyntheticAudio { duration, valve }
    }
}

/// Frames in a [`SyntheticAudio`] chunk.
pub const AUDIO_CHUNK: usize = 1024;

/// The ticks a second of [`SyntheticBackend`]'s timing tables, as MP4
/// muxers' 90 kHz, wherever a frame lasts a whole number of them.
pub const TIMESCALE: u32 = 90_000;

/// Sample `i` of [`SyntheticAudio`]: a ramp that says which it is, exactly
/// (see [`audio_index`]), and stays within ±1.
pub fn audio_sample(i: i64) -> f32 {
    (i.rem_euclid(1 << 20) as f32) / (1 << 20) as f32 * 2.0 - 1.0
}

/// Which sample of [`SyntheticAudio`] `v` is, modulo 2^20.
pub fn audio_index(v: f32) -> i64 {
    (((f64::from(v) + 1.0) / 2.0) * f64::from(1u32 << 20)).round() as i64
}

impl MediaBackend for SyntheticBackend {
    fn name(&self) -> &'static str {
        "synthetic"
    }

    /// Always an error: a synthetic clip has no file.
    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        Err(ProbeError::from(MediaError::Decode {
            path: path.to_path_buf(),
            reason: "a synthetic clip has no file to probe".into(),
        }))
    }

    fn open_video(
        &self,
        path: &Path,
        _req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        Ok(Box::new(SyntheticVideo::new(path, self.clip.clone())?))
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        let Some(audio) = &self.audio else {
            return Err(MediaError::NoStream {
                path: path.to_path_buf(),
                kind: "audio",
            });
        };
        let rate = req.out.rate.max(1);
        let tick =
            spherecut_core::Rational::new(1, i64::from(rate)).map_err(|e| MediaError::Decode {
                path: path.to_path_buf(),
                reason: e.to_string(),
            })?;
        let end = audio.duration.to_pts(tick, Rounding::Nearest).unwrap_or(0);
        Ok(Box::new(SyntheticAudioDecode {
            info: AudioStreamInfo {
                index: 1,
                codec: "synthetic".into(),
                rate,
                channels: req.out.channels.max(1),
                layout: None,
                ambisonic: false,
                start: Time::ZERO,
            },
            tick,
            channels: usize::from(req.out.channels.max(1)),
            pos: 0,
            end,
            valve: audio.valve.clone(),
        }))
    }

    /// The tables of an MP4 track holding the clip, whatever the stream:
    /// [`TIMESCALE`], with each frame its duration in those ticks where
    /// that is whole, else the rate's numerator with each frame its
    /// denominator; every frame shown at its decode time from 0, with no
    /// edit list or composition offsets; and a sync sample every `keyint`
    /// frames from the first.
    fn track_timing(&self, path: &Path, _stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        let clip = &self.clip;
        let invalid = |reason: &str| MediaError::Decode {
            path: path.to_path_buf(),
            reason: reason.into(),
        };
        if clip.frames == 0 || clip.keyint == 0 {
            return Err(invalid(
                "a synthetic clip needs frames and a keyframe interval",
            ));
        }
        // A frame lasts den / num seconds, the rate reduced.
        let rate = clip.rate.as_rational();
        let ticks = i64::from(TIMESCALE)
            .checked_mul(rate.den())
            .ok_or_else(|| invalid("the frame rate's denominator is too large"))?;
        let (timescale, delta) = if ticks % rate.num() == 0 {
            (i64::from(TIMESCALE), ticks / rate.num())
        } else {
            (rate.num(), rate.den())
        };
        let too_large = || invalid("the frame rate doesn't fit an MP4's 32-bit tables");
        let timescale = u32::try_from(timescale).map_err(|_| too_large())?;
        let delta = u32::try_from(delta).map_err(|_| too_large())?;
        let frames = u32::try_from(clip.frames)
            .map_err(|_| invalid("too many frames for an MP4's 32-bit tables"))?;
        let keyint = usize::try_from(clip.keyint).unwrap_or(usize::MAX);
        Ok(Some(TrackTiming {
            timescale,
            count: clip.frames,
            first_shown: 0,
            first_pts: 0,
            edit: None,
            stts: vec![(frames, delta)],
            ctts_hash: None,
            stss: Some((1..=frames).step_by(keyint).collect()),
        }))
    }
}

#[derive(Debug)]
struct SyntheticAudioDecode {
    info: AudioStreamInfo,
    tick: spherecut_core::Rational,
    channels: usize,
    /// The next chunk's first sample.
    pos: i64,
    end: i64,
    valve: Gate,
}

impl AudioDecode for SyntheticAudioDecode {
    fn info(&self) -> &AudioStreamInfo {
        &self.info
    }

    fn seek(&mut self, at: Time, _stop: &StopToken) -> Result<(), MediaError> {
        self.pos = at.to_pts(self.tick, Rounding::Nearest).unwrap_or(0);
        Ok(())
    }

    fn next_chunk(&mut self, stop: &StopToken) -> Result<NextAudio, MediaError> {
        if !self.valve.wait(|| stop.is_stopped()) {
            return Ok(NextAudio::Stopped);
        }
        if self.pos >= self.end {
            return Ok(NextAudio::End);
        }
        let n = (self.end - self.pos).min(AUDIO_CHUNK as i64);
        let data = (self.pos..self.pos + n)
            .flat_map(|i| {
                let v = if i < 0 { 0.0 } else { audio_sample(i) };
                std::iter::repeat_n(v, self.channels)
            })
            .collect();
        let chunk = AudioChunk {
            start: self.pos,
            channels: self.info.channels,
            data,
        };
        self.pos += n;
        Ok(NextAudio::Chunk(chunk))
    }
}

/// The frame a [`SyntheticBackend`] frame is: the first 8 bytes of its
/// luma plane, little-endian.
pub fn frame_index(frame: &VideoFrame) -> Option<u64> {
    let luma = frame.plane(0)?;
    let bytes = luma.bytes.get(..8)?;
    Some(u64::from_le_bytes(bytes.try_into().ok()?))
}

/// A [`SyntheticClip`] being decoded.
#[derive(Debug)]
struct SyntheticVideo {
    clip: SyntheticClip,
    path: std::path::PathBuf,
    info: VideoStreamInfo,
    path_used: DecodePath,
    /// The frame last handed out.
    current: Option<Arc<VideoFrame>>,
    catch_up: Option<u64>,
    /// The run frames decoded now belong to, the last run number given
    /// out, and the next frame's place in the run: every frame decoded
    /// takes one, handed out or not, so that seqs that follow on are
    /// frames that follow on (D29).
    runs: u64,
    run: u64,
    seq: u64,
    stats: DecodeStats,
}

impl SyntheticVideo {
    fn new(path: &Path, clip: SyntheticClip) -> Result<Self, MediaError> {
        let invalid = |reason: &str| MediaError::Decode {
            path: path.to_path_buf(),
            reason: reason.into(),
        };
        if clip.frames == 0 || clip.keyint == 0 || clip.width < 4 || clip.height < 2 {
            return Err(invalid(
                "a synthetic clip needs frames, a keyframe interval and 4x2 pixels",
            ));
        }
        let frames = i64::try_from(clip.frames).map_err(|_| invalid("too many frames"))?;
        let one = PlaneDesc {
            components: 1,
            bytes: SampleBytes::One,
            log2_sub: (0, 0),
        };
        let chroma = PlaneDesc {
            log2_sub: (1, 1),
            ..one
        };
        let layout = Arc::new(PixelLayout {
            name: "yuv420p".into(),
            planes: vec![one, chroma, chroma],
            family: ColorFamily::Yuv,
            bit_depth: 8,
            msb_aligned: false,
        });
        let color = color::resolve(
            CLIP_COLOR.into(),
            &ColorContext {
                family: ColorFamily::Yuv,
                chroma_sub: (1, 1),
                pix_fmt: "yuv420p",
                codec: "synthetic",
                width: clip.width,
                height: clip.height,
            },
        );
        let info = VideoStreamInfo {
            index: 0,
            codec: "synthetic".into(),
            size: (clip.width, clip.height),
            time_base: clip.rate.frame_duration().as_rational(),
            origin_pts: 0,
            duration: clip.rate.frame_to_time(frames).ok(),
            timing: Timing::Constant(clip.rate),
            frame_count: Some(clip.frames),
            layout,
            source_pix_fmt: "yuv420p".into(),
            color,
            mapping: SourceMapping {
                projection: Some(Projection::Equirect {
                    top: 0,
                    bottom: 0,
                    left: 0,
                    right: 0,
                }),
                ..SourceMapping::default()
            },
            rotation_deg: None,
        };
        Ok(SyntheticVideo {
            clip,
            path: path.to_path_buf(),
            info,
            path_used: DecodePath::Software { threads: None },
            current: None,
            catch_up: None,
            runs: 0,
            run: 0,
            seq: 0,
            stats: DecodeStats::default(),
        })
    }

    /// Spend one frame's decode time, in slices of a millisecond so that a
    /// stop is seen soon. False when stopped.
    fn decode_one(&mut self, stop: &StopToken) -> bool {
        spherecut_core::may_block("decoding a synthetic frame");
        let started = Instant::now();
        loop {
            if stop.is_stopped() {
                return false;
            }
            let left = self.clip.frame_cost.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(Duration::from_millis(1)));
        }
        self.stats.frames_decoded += 1;
        self.stats.last_decode_ms = started.elapsed().as_secs_f64() * 1000.0;
        let n = self.stats.frames_decoded as f64;
        self.stats.mean_decode_ms += (self.stats.last_decode_ms - self.stats.mean_decode_ms) / n;
        true
    }

    /// Frame `n`: luma 16 + n × 37 mod 220 with `n` in its first 8 bytes,
    /// and grey chroma.
    fn frame(&mut self, n: u64) -> Result<Arc<VideoFrame>, MediaError> {
        let (w, h) = (self.clip.width as usize, self.clip.height as usize);
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let mut luma = vec![16 + (n.wrapping_mul(37) % 220) as u8; w * h];
        luma[..8].copy_from_slice(&n.to_le_bytes());
        let planes = vec![luma, vec![128; cw * ch], vec![128; cw * ch]];
        let pts = i64::try_from(n).unwrap_or(i64::MAX);
        let time = self
            .clip
            .rate
            .frame_to_time(pts)
            .map_err(|e| MediaError::Decode {
                path: self.path.clone(),
                reason: format!("frame {n}: {e}"),
            })?;
        let mut f = VideoFrame::owned(
            self.info.layout.clone(),
            self.info.size,
            planes,
            vec![w, cw, cw],
            self.info.color,
            (pts, time),
        )
        .map_err(|e| MediaError::Decode {
            path: self.path.clone(),
            reason: e.to_string(),
        })?;
        f.duration = Some(self.clip.rate.frame_duration());
        f.key = n.is_multiple_of(self.clip.keyint);
        f.run = self.run;
        f.seq = self.seq;
        self.seq += 1;
        self.stats.frames_returned += 1;
        let f = Arc::new(f);
        self.current = Some(f.clone());
        Ok(f)
    }

    /// Decode frames `from..=to`, handing out the last; `None` when
    /// stopped, leaving the frame last handed out where it was, and the
    /// run.
    fn decode_to(
        &mut self,
        from: u64,
        to: u64,
        stop: &StopToken,
        cost: &mut SeekCost,
    ) -> Result<Option<Arc<VideoFrame>>, MediaError> {
        for _ in from..=to {
            if !self.decode_one(stop) {
                return Ok(None);
            }
            cost.frames_decoded += 1;
        }
        self.seq += to - from;
        self.frame(to).map(Some)
    }

    /// Start a run at a seek, giving back the one before if it stops.
    fn start_run(&mut self) -> (u64, u64) {
        let before = (self.run, self.seq);
        self.runs += 1;
        (self.run, self.seq) = (self.runs, 0);
        before
    }
}

impl VideoDecode for SyntheticVideo {
    fn info(&self) -> &VideoStreamInfo {
        &self.info
    }

    fn decode_path(&self) -> &DecodePath {
        &self.path_used
    }

    fn seek(
        &mut self,
        at: Time,
        mode: SeekMode,
        stop: &StopToken,
    ) -> Result<SeekOutcome, MediaError> {
        self.catch_up = None;
        let last = self.clip.frames - 1;
        let index = self
            .clip
            .rate
            .time_to_frame(at, Rounding::Floor)
            .map_err(|e| MediaError::Decode {
                path: self.path.clone(),
                reason: format!("seeking to {at:?}: {e}"),
            })?;
        let n = u64::try_from(index.max(0)).unwrap_or(0).min(last);
        let exactness = match mode {
            _ if index < 0 => Exactness::BeforeFirst,
            SeekMode::Keyframe => Exactness::KeyframeOnly,
            SeekMode::Exact if index > last as i64 => Exactness::AfterLast,
            SeekMode::Exact => Exactness::Exact,
        };
        let key = n - n % self.clip.keyint;
        let mut cost = SeekCost::default();
        let here = self
            .current
            .as_ref()
            .and_then(|c| u64::try_from(c.pts).ok());
        let frame = match (mode, here) {
            (SeekMode::Exact, Some(c)) if c == n => self.current.clone(),
            // Forward within the GOP being decoded.
            (SeekMode::Exact, Some(c)) if c < n && key <= c => {
                cost.forward_only = true;
                self.decode_to(c + 1, n, stop, &mut cost)?
            }
            // From the keyframe.
            _ => {
                cost.seeks = 1;
                let before = self.start_run();
                let to = if mode == SeekMode::Keyframe { key } else { n };
                let frame = self.decode_to(key, to, stop, &mut cost)?;
                if frame.is_none() {
                    // Stopped: decoding goes on from the frame last handed
                    // out, in its run.
                    (self.run, self.seq) = before;
                }
                frame
            }
        };
        Ok(match frame {
            Some(frame) => SeekOutcome::Frame {
                frame,
                exactness,
                cost,
            },
            None => SeekOutcome::Stopped,
        })
    }

    fn next_frame(&mut self, stop: &StopToken) -> Result<NextFrame, MediaError> {
        let next = self
            .current
            .as_ref()
            .and_then(|c| u64::try_from(c.pts).ok())
            .map_or(0, |c| c + 1);
        // Catching up passes frames over until one is handed out; stopped,
        // it starts again from the frame after the last one.
        let mut n = next;
        if let Some(until) = self.catch_up {
            while n < until.min(self.clip.frames) {
                if !self.decode_one(stop) {
                    return Ok(NextFrame::Stopped);
                }
                n += 1;
            }
        }
        if n >= self.clip.frames {
            return Ok(NextFrame::End);
        }
        if !self.decode_one(stop) {
            return Ok(NextFrame::Stopped);
        }
        self.catch_up = None;
        self.seq += n - next;
        self.frame(n).map(NextFrame::Frame)
    }

    fn catch_up(&mut self, until: Option<Time>) {
        self.catch_up = until.and_then(|t| {
            let n = self.clip.rate.time_to_frame(t, Rounding::Ceil).ok()?;
            u64::try_from(n.max(0)).ok()
        });
    }

    fn take_events(&mut self) -> Vec<DecoderEvent> {
        Vec::new()
    }

    fn stats(&self) -> DecodeStats {
        self.stats
    }
}

/// Opens or closes a [`GatedBackend`]. Clones share it.
#[derive(Debug, Clone, Default)]
pub struct Gate(Arc<(Mutex<bool>, Condvar)>);

impl Gate {
    /// A closed gate.
    pub fn new() -> Self {
        Gate::default()
    }

    /// Let everything waiting through, and everything after.
    pub fn release(&self) {
        let (open, cv) = &*self.0;
        *open.lock().unwrap_or_else(PoisonError::into_inner) = true;
        cv.notify_all();
    }

    /// Hold everything from now on, until released again.
    pub fn close(&self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = false;
    }

    pub fn is_open(&self) -> bool {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait until the gate opens (true) or `stopped` says to stop (false),
    /// looking every 2 ms.
    fn wait(&self, stopped: impl Fn() -> bool) -> bool {
        spherecut_core::may_block("waiting for a gated backend");
        let (open, cv) = &*self.0;
        let mut g = open.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if *g {
                return true;
            }
            if stopped() {
                return false;
            }
            g = cv
                .wait_timeout(g, Duration::from_millis(2))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// `inner`, with every video open and decode held until `gate` is
/// released: an open waits for the gate or the request's shutdown flag
/// (and fails on the flag), a seek or `next_frame` for the gate or its
/// stop token. Probing, audio and the timing tables pass straight
/// through.
#[derive(Debug, Clone)]
pub struct GatedBackend<B> {
    pub inner: B,
    pub gate: Gate,
}

impl<B: MediaBackend> GatedBackend<B> {
    /// `inner` behind a closed gate.
    pub fn new(inner: B) -> Self {
        GatedBackend {
            inner,
            gate: Gate::new(),
        }
    }
}

impl<B: MediaBackend> MediaBackend for GatedBackend<B> {
    fn name(&self) -> &'static str {
        "gated"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        let shutdown: &AtomicBool = &req.interrupt;
        if !self.gate.wait(|| shutdown.load(Ordering::Relaxed)) {
            return Err(MediaError::Decode {
                path: path.to_path_buf(),
                reason: "shut down while the gate was closed".into(),
            });
        }
        Ok(Box::new(GatedVideo {
            inner: self.inner.open_video(path, req)?,
            gate: self.gate.clone(),
        }))
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

#[derive(Debug)]
struct GatedVideo {
    inner: Box<dyn VideoDecode>,
    gate: Gate,
}

impl VideoDecode for GatedVideo {
    fn info(&self) -> &VideoStreamInfo {
        self.inner.info()
    }

    fn decode_path(&self) -> &DecodePath {
        self.inner.decode_path()
    }

    fn seek(
        &mut self,
        at: Time,
        mode: SeekMode,
        stop: &StopToken,
    ) -> Result<SeekOutcome, MediaError> {
        if !self.gate.wait(|| stop.is_stopped()) {
            return Ok(SeekOutcome::Stopped);
        }
        self.inner.seek(at, mode, stop)
    }

    fn next_frame(&mut self, stop: &StopToken) -> Result<NextFrame, MediaError> {
        if !self.gate.wait(|| stop.is_stopped()) {
            return Ok(NextFrame::Stopped);
        }
        self.inner.next_frame(stop)
    }

    fn catch_up(&mut self, until: Option<Time>) {
        self.inner.catch_up(until);
    }

    fn take_events(&mut self) -> Vec<DecoderEvent> {
        self.inner.take_events()
    }

    fn stats(&self) -> DecodeStats {
        self.inner.stats()
    }
}

/// Lets a stream's frames through up to a count, then holds the next
/// `next_frame` or `seek` until released or stopped. Clones share it, and
/// frames handed out by every decoder a [`StreamHold`] opens on its stream
/// count together.
#[derive(Debug, Clone)]
pub struct Hold(
    /// The frames still let through before the hold, and whether it is
    /// released, beside the condition its waits wake on.
    Arc<(Mutex<(u64, bool)>, Condvar)>,
);

/// What [`Hold::take`] gave a call that hands out a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// One of the frames let through, to give back if the call hands
    /// none out.
    Counted,
    /// The hold is released: nothing is counted.
    Released,
}

impl Hold {
    /// A hold that lets `frames` frames through, then holds.
    pub fn after(frames: u64) -> Hold {
        Hold(Arc::new((Mutex::new((frames, false)), Condvar::new())))
    }

    /// Let everything held through, and everything after.
    pub fn release(&self) {
        let (state, cv) = &*self.0;
        state.lock().unwrap_or_else(PoisonError::into_inner).1 = true;
        cv.notify_all();
    }

    /// A place for one frame: at once while frames are left or the hold
    /// is released; otherwise once it is released, or `None` when
    /// `stopped` says to stop, looking every 2 ms, as [`Gate`]'s wait
    /// does. Every call, whether it waits or not, calls `may_block`
    /// first, as [`Gate`]'s wait does, so that a held stream decoded on
    /// a thread marked as the UI thread panics at its first frame.
    fn take(&self, stopped: impl Fn() -> bool) -> Option<Place> {
        spherecut_core::may_block("waiting for a held stream's next frame");
        let (state, cv) = &*self.0;
        let mut g = state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let (left, released) = &mut *g;
            if *released {
                return Some(Place::Released);
            }
            if *left > 0 {
                *left -= 1;
                return Some(Place::Counted);
            }
            if stopped() {
                return None;
            }
            g = cv
                .wait_timeout(g, Duration::from_millis(2))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// `place`, taken for a call that handed out no frame, given back.
    fn give_back(&self, place: Place) {
        if place == Place::Counted {
            let (state, cv) = &*self.0;
            state.lock().unwrap_or_else(PoisonError::into_inner).0 += 1;
            cv.notify_all();
        }
    }
}

/// `inner`, with the decoders of `stream` behind `hold` and every other
/// request straight through: a decoder of `stream` hands out frames, from
/// `next_frame` or `seek`, until the hold's count, which every decoder of
/// `stream` it opens counts against together, then waits in the next one
/// for the hold's release or its stop token, giving `Stopped` on the
/// token. A call that ends the stream or fails counts nothing. Every
/// `next_frame` and `seek` of `stream` calls `may_block` first, within
/// the count and after the release as well, as a [`GatedBackend`]'s
/// decoders' do. Opens aren't held, unlike [`GatedBackend`]'s, and a
/// request for FFmpeg's best stream (`stream: None`) goes straight
/// through whichever stream that is. Probing, audio and the timing
/// tables pass straight through, as [`GatedBackend`]'s do, since a
/// backend that wraps another passes `track_timing` on (it has no
/// default body).
#[derive(Debug, Clone)]
pub struct StreamHold<B> {
    /// The backend behind it.
    pub inner: B,
    /// The video stream whose decoders the hold holds, numbered as
    /// `VideoRequest::stream` numbers it: the file's stream index, a
    /// lens's track as probe's `Lenses::tracks` gives it.
    pub stream: usize,
    /// The hold.
    pub hold: Hold,
}

impl<B: MediaBackend> MediaBackend for StreamHold<B> {
    fn name(&self) -> &'static str {
        "stream-hold"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        let inner = self.inner.open_video(path, req)?;
        if req.stream != Some(self.stream) {
            return Ok(inner);
        }
        Ok(Box::new(HeldVideo {
            inner,
            hold: self.hold.clone(),
        }))
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(&self, path: &Path, stream: usize) -> Result<Option<TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

/// A decoder of a [`StreamHold`]'s stream.
#[derive(Debug)]
struct HeldVideo {
    inner: Box<dyn VideoDecode>,
    hold: Hold,
}

impl VideoDecode for HeldVideo {
    fn info(&self) -> &VideoStreamInfo {
        self.inner.info()
    }

    fn decode_path(&self) -> &DecodePath {
        self.inner.decode_path()
    }

    fn seek(
        &mut self,
        at: Time,
        mode: SeekMode,
        stop: &StopToken,
    ) -> Result<SeekOutcome, MediaError> {
        let Some(place) = self.hold.take(|| stop.is_stopped()) else {
            return Ok(SeekOutcome::Stopped);
        };
        let out = self.inner.seek(at, mode, stop);
        if !matches!(out, Ok(SeekOutcome::Frame { .. })) {
            self.hold.give_back(place);
        }
        out
    }

    fn next_frame(&mut self, stop: &StopToken) -> Result<NextFrame, MediaError> {
        let Some(place) = self.hold.take(|| stop.is_stopped()) else {
            return Ok(NextFrame::Stopped);
        };
        let out = self.inner.next_frame(stop);
        if !matches!(out, Ok(NextFrame::Frame(_))) {
            self.hold.give_back(place);
        }
        out
    }

    fn catch_up(&mut self, until: Option<Time>) {
        self.inner.catch_up(until);
    }

    fn take_events(&mut self) -> Vec<DecoderEvent> {
        self.inner.take_events()
    }

    fn stats(&self) -> DecodeStats {
        self.inner.stats()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use spherecut_core::StopSource;

    use super::*;

    fn seek(d: &mut dyn VideoDecode, frame: i64, mode: SeekMode) -> (u64, Exactness, SeekCost) {
        let t = FrameRate::FPS_30.frame_to_time(frame).unwrap();
        match d.seek(t, mode, &StopToken::never()).unwrap() {
            SeekOutcome::Frame {
                frame,
                exactness,
                cost,
            } => (frame_index(&frame).unwrap(), exactness, cost),
            SeekOutcome::Stopped => panic!("stopped"),
        }
    }

    fn next(d: &mut dyn VideoDecode) -> Option<u64> {
        match d.next_frame(&StopToken::never()).unwrap() {
            NextFrame::Frame(f) => Some(frame_index(&f).unwrap()),
            NextFrame::End => None,
            NextFrame::Stopped => panic!("stopped"),
        }
    }

    #[test]
    fn synthetic_frames_seek_exactly_and_say_which_they_are() {
        let mut d = SyntheticBackend::default()
            .open_video(Path::new("synthetic"), &VideoRequest::default())
            .unwrap();
        assert_eq!(d.info().frame_count, Some(30));
        assert_eq!(d.info().timing, Timing::Constant(FrameRate::FPS_30));
        assert_eq!(next(&mut *d), Some(0));
        assert_eq!(next(&mut *d), Some(1));
        let (n, e, cost) = seek(&mut *d, 13, SeekMode::Exact);
        assert_eq!((n, e), (13, Exactness::Exact));
        // From the keyframe at 8.
        assert_eq!((cost.seeks, cost.frames_decoded), (1, 6));
        // Forward in the same GOP.
        let (n, _, cost) = seek(&mut *d, 15, SeekMode::Exact);
        assert_eq!(n, 15);
        assert!(cost.forward_only && cost.frames_decoded == 2);
        assert_eq!(next(&mut *d), Some(16));
        assert_eq!(seek(&mut *d, 20, SeekMode::Keyframe).0, 16);
        assert_eq!(seek(&mut *d, -3, SeekMode::Exact).1, Exactness::BeforeFirst);
        let (n, e, _) = seek(&mut *d, 31, SeekMode::Exact);
        assert_eq!((n, e), (29, Exactness::AfterLast));
        assert_eq!(next(&mut *d), None);
        // Catching up skips to the first frame at or after the time.
        seek(&mut *d, 0, SeekMode::Exact);
        d.catch_up(Some(FrameRate::FPS_30.frame_to_time(10).unwrap()));
        assert_eq!(next(&mut *d), Some(10));
        assert_eq!(next(&mut *d), Some(11));
    }

    /// Frames of one run whose seq follow on are frames that follow on, as
    /// `FfmpegVideo`'s are: a forward seek and catching up count each frame
    /// they pass over, and a stopped seek leaves the run as it was.
    #[test]
    fn synthetic_runs_link_only_frames_that_follow_on() {
        let mut d = SyntheticBackend::default()
            .open_video(Path::new("runs"), &VideoRequest::default())
            .unwrap();
        let d = &mut *d;
        let never = StopToken::never();
        let source = StopSource::new();
        let stopped = source.current();
        source.next();
        let at = |n: i64| FrameRate::FPS_30.frame_to_time(n).unwrap();
        let seek_to = |d: &mut dyn VideoDecode, n: i64, mode: SeekMode| {
            let got = d.seek(at(n), mode, &never).unwrap();
            let SeekOutcome::Frame { frame, .. } = got else {
                panic!("stopped");
            };
            frame
        };
        let next = |d: &mut dyn VideoDecode| match d.next_frame(&never).unwrap() {
            NextFrame::Frame(f) => f,
            got => panic!("{got:?}"),
        };
        // Frame by (run, seq), checked against the frames next to it.
        let mut runs = std::collections::HashMap::new();
        let mut note = |f: &VideoFrame| {
            let n = frame_index(f).unwrap();
            let key = (f.run, f.seq);
            if let Some(&m) = runs.get(&key) {
                assert_eq!(m, n, "run {key:?} was frame {m}");
            }
            if let Some(&m) = f.seq.checked_sub(1).and_then(|s| runs.get(&(f.run, s))) {
                assert_eq!(m + 1, n, "run {key:?} follows frame {m}");
            }
            if let Some(&m) = runs.get(&(f.run, f.seq + 1)) {
                assert_eq!(n + 1, m, "run {key:?} comes before frame {m}");
            }
            runs.insert(key, n);
            n
        };

        // Frame 9, forward in its GOP to 13, then catching up to 20.
        assert_eq!(note(&seek_to(d, 9, SeekMode::Exact)), 9);
        assert_eq!(note(&seek_to(d, 13, SeekMode::Exact)), 13);
        d.catch_up(Some(at(20)));
        assert_eq!(note(&next(d)), 20);
        let f21 = next(d);
        assert_eq!(note(&f21), 21);
        // A seek stopped before it began: the next frame goes on in the run.
        assert!(matches!(
            d.seek(at(3), SeekMode::Exact, &stopped).unwrap(),
            SeekOutcome::Stopped
        ));
        let f22 = next(d);
        assert_eq!(note(&f22), 22);
        assert_eq!((f22.run, f22.seq), (f21.run, f21.seq + 1));
        // Catching up stopped, then called off: the frame after 22.
        d.catch_up(Some(at(28)));
        assert!(matches!(
            d.next_frame(&stopped).unwrap(),
            NextFrame::Stopped
        ));
        d.catch_up(None);
        assert_eq!(note(&next(d)), 23);
        // A keyframe, then forward from it.
        assert_eq!(note(&seek_to(d, 27, SeekMode::Keyframe)), 24);
        assert_eq!(note(&seek_to(d, 26, SeekMode::Exact)), 26);
        assert_eq!(note(&next(d)), 27);
        // Back, and forward again over a catch-up to the end.
        assert_eq!(note(&seek_to(d, 2, SeekMode::Exact)), 2);
        assert_eq!(note(&seek_to(d, 5, SeekMode::Exact)), 5);
        d.catch_up(Some(at(29)));
        assert_eq!(note(&next(d)), 29);
        assert!(matches!(d.next_frame(&never).unwrap(), NextFrame::End));
    }

    /// The tables a synthetic clip answers are an MP4's of the clip: its
    /// rate in 90 kHz ticks, or in the rate's own where a frame isn't a
    /// whole number of them, its frames and its keyframes. Two clips the
    /// same but for their keyframes are told apart by `stss`, as the
    /// frame lock tells them.
    #[test]
    fn synthetic_tables_follow_the_clip() {
        let tables = |clip: SyntheticClip| {
            SyntheticBackend::new(clip)
                .track_timing(Path::new("tables"), 3)
                .unwrap()
                .unwrap()
        };
        let t = tables(SyntheticClip::default());
        assert_eq!(
            t,
            TrackTiming {
                timescale: 90_000,
                count: 30,
                first_shown: 0,
                first_pts: 0,
                edit: None,
                stts: vec![(30, 3000)],
                ctts_hash: None,
                stss: Some(vec![1, 9, 17, 25]),
            }
        );
        let at = |rate: FrameRate, frames: u64, keyint: u64| {
            tables(SyntheticClip {
                rate,
                frames,
                keyint,
                ..SyntheticClip::default()
            })
        };
        let ntsc = at(FrameRate::FPS_29_97, 20, 30);
        assert_eq!((ntsc.timescale, &ntsc.stts), (90_000, &vec![(20, 3003)]));
        assert_eq!(ntsc.stss, Some(vec![1]));
        let film = at(FrameRate::FPS_23_976, 5, 1);
        assert_eq!((film.timescale, &film.stts), (24_000, &vec![(5, 1001)]));
        assert_eq!(film.stss, Some(vec![1, 2, 3, 4, 5]));
        // A clip with no frames or no keyframe interval has no tables.
        let none = SyntheticBackend::new(SyntheticClip {
            keyint: 0,
            ..SyntheticClip::default()
        });
        assert!(none.track_timing(Path::new("none"), 0).is_err());

        // A clip agrees with a shorter one over their common prefix; GOPs
        // of 8 and 10 must not.
        let agree =
            |a: &TrackTiming, b: &TrackTiming| match (a.stts_mismatch(b), a.stss_mismatch(b)) {
                (None, None) => Ok(()),
                got => Err(got),
            };
        agree(&at(FrameRate::FPS_30, 90, 8), &at(FrameRate::FPS_30, 60, 8)).unwrap();
        let gop = spherecut_testkit::control::must_fail(
            "GOPs of 8 and 10",
            agree(
                &at(FrameRate::FPS_30, 90, 8),
                &at(FrameRate::FPS_30, 90, 10),
            ),
        );
        assert_eq!(gop, (None, Some(8)));
    }

    #[test]
    fn a_slow_synthetic_seek_stops_between_frames() {
        let backend = SyntheticBackend::new(SyntheticClip {
            frame_cost: Duration::from_millis(50),
            ..SyntheticClip::default()
        });
        let mut d = backend
            .open_video(Path::new("slow"), &VideoRequest::default())
            .unwrap();
        let source = StopSource::new();
        let token = source.next();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            source.next();
        });
        let started = Instant::now();
        // Frames 0 to 7: 400 ms unstopped.
        let t = FrameRate::FPS_30.frame_to_time(7).unwrap();
        assert!(matches!(
            d.seek(t, SeekMode::Exact, &token).unwrap(),
            SeekOutcome::Stopped
        ));
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "{:?}",
            started.elapsed()
        );
        stopper.join().unwrap();
    }

    #[test]
    fn a_gate_holds_opens_and_decodes_until_it_is_released() {
        let gated = Arc::new(GatedBackend::new(SyntheticBackend::default()));
        // A shutdown while the gate is closed fails the open.
        let req = VideoRequest::default();
        req.interrupt.store(true, Ordering::Relaxed);
        assert!(gated.open_video(Path::new("a"), &req).is_err());

        let (tx, rx) = std::sync::mpsc::channel();
        let g = gated.clone();
        let opener = std::thread::spawn(move || {
            let d = g.open_video(Path::new("b"), &VideoRequest::default());
            tx.send(d.is_ok()).unwrap();
            d
        });
        assert!(
            rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "opened while closed"
        );
        gated.gate.release();
        assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap());
        let mut d = opener.join().unwrap().unwrap();
        assert_eq!(next(&mut *d), Some(0));

        // A decode behind a closed gate waits, and stops with its token.
        let gate = Gate::new();
        let mut d = GatedVideo {
            inner: SyntheticBackend::default()
                .open_video(Path::new("c"), &VideoRequest::default())
                .unwrap(),
            gate: gate.clone(),
        };
        let source = StopSource::new();
        let token = source.next();
        let started = Instant::now();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            source.next();
        });
        assert!(matches!(d.next_frame(&token).unwrap(), NextFrame::Stopped));
        assert!(started.elapsed() >= Duration::from_millis(20));
        stopper.join().unwrap();
        gate.release();
        assert_eq!(next(&mut d), Some(0));
    }
}
