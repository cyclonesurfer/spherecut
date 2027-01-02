//! The sequence's sound (m5-plan 5.2, D123): `audio-mix`, the thread
//! that reads every heard clip's audio ahead across the cuts, mixes them
//! into the output's ring, and owns the output whose clock the sequence
//! then plays on.
//!
//! The clips heard are core's ([`heard`](spherecut_core::project::plan::heard)),
//! as the export's: every clip on an unmuted track but a video clip
//! linked to an audio clip. Each fills the sequence's samples
//! `[round(at · R), round(end · R))`, each end rounded once from its
//! exact time, never from the clip before it, and reads its media from
//! sample `round(start · R)` on, on the clip's axis (0 at the media's
//! first video frame): the export's rule, so that what plays is what
//! exports. Its players open their files with no audio.
//!
//! The thread opens the output only once a sequence has sound, and only
//! on a device: with no sound, or no device, the sequence plays on the
//! clock a silent file plays on. Each epoch the clock starts (a seek, a
//! play after a pause, a cut the sequence held at) it mixes from the
//! epoch's first sample, in blocks, readers opened as the blocks reach
//! their clips and seeked exactly; a gap is silence. The output's
//! callback is the audio crate's, unchanged: it takes no lock and makes
//! nothing.
//!
//! A scrub grain asked for (M5.7, [`spherecut_audio::grain`]) is mixed
//! from readers of its own, opened at its sample, and handed over; the
//! epoch's readers stay where they were.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use spherecut_audio::{Output, Sink};
use spherecut_core::project::{ClipId, MediaId};
use spherecut_core::{Rational, Rounding, StopSource, StopToken, Time};
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioChunk, AudioDecode, AudioOutFormat, AudioRequest, DecodeMode, MediaBackend, NextAudio,
    VideoRequest,
};

use crate::audio::AudioDevice;
use crate::player::PlayerError;

/// How long the thread sleeps while the ring is full, or the epoch's
/// audio has all been pushed.
const FULL_SLEEP: Duration = Duration::from_millis(5);

/// Frames mixed at a time: two of the ring's chunks.
const BLOCK: usize = 1024;

/// A clip heard, as the UI thread hands it over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MixClip {
    pub clip: ClipId,
    pub media: MediaId,
    pub path: PathBuf,
    /// The video stream whose first frame is the media's time 0, as its
    /// player opens it (`None` for the best).
    pub video: Option<usize>,
    /// Its span in the sequence, `[at, end)`, and where it starts in its
    /// media.
    pub at: Time,
    pub end: Time,
    pub start: Time,
}

/// What the sequence sounds: its clips heard and its end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MixPlan {
    pub clips: Vec<MixClip>,
    pub end: Time,
}

/// What the thread tells the sequence's player.
#[derive(Debug)]
pub(crate) enum MixNews {
    /// The sound plays on this output: the sequence follows its clock.
    Opened(Arc<Output>),
    /// The sequence has no sound: it plays on its own clock.
    NoAudio,
    /// No output opened: it plays silently on its own clock.
    Failed(PlayerError),
}

/// The sample at `rate` that `t` falls on, rounded to the nearest: the
/// export's rounding.
fn sample(t: Time, rate: u32) -> Option<i64> {
    t.as_rational()
        .checked_mul(Rational::from_integer(i64::from(rate)))
        .map(|r| r.round(Rounding::Nearest))
        .ok()
}

/// A clip placed at the output's rate.
#[derive(Debug, Clone)]
struct Placed {
    clip: MixClip,
    /// The sequence's samples it fills, `[first, last)`.
    first: i64,
    last: i64,
    /// Its media's sample at `first`, on the clip's axis.
    source: i64,
}

fn place(plan: &MixPlan, rate: u32) -> (Vec<Placed>, i64) {
    let clips = plan
        .clips
        .iter()
        .filter_map(|c| {
            let first = sample(c.at, rate)?;
            let last = sample(c.end, rate)?;
            let source = sample(c.start, rate)?;
            (last > first).then(|| Placed {
                clip: c.clone(),
                first,
                last,
                source,
            })
        })
        .collect();
    (clips, sample(plan.end, rate).unwrap_or(0))
}

/// One clip's audio, read on from where it was seeked.
struct Reader {
    dec: Box<dyn AudioDecode>,
    held: Option<(AudioChunk, usize)>,
    ended: bool,
}

impl Reader {
    /// The next `n` frames added into `out`, silence once the stream has
    /// ended. `false` when stopped.
    fn add(&mut self, out: &mut [f32], n: usize, ch: usize, token: &StopToken) -> bool {
        let mut done = 0;
        while done < n {
            let (chunk, at) = match self.held.take() {
                Some(h) => h,
                None if self.ended => break,
                None => match self.dec.next_chunk(token) {
                    Ok(NextAudio::Chunk(c)) => (c, 0),
                    Ok(NextAudio::End) => {
                        self.ended = true;
                        break;
                    }
                    Ok(NextAudio::Stopped) => return false,
                    Err(e) => {
                        if token.is_stopped() {
                            return false;
                        }
                        tracing::warn!("a clip's audio: {e}");
                        self.ended = true;
                        break;
                    }
                },
            };
            let frames = chunk.data.len() / ch.max(1);
            let k = frames.saturating_sub(at).min(n - done);
            let to = out.get_mut(done * ch..(done + k) * ch).unwrap_or_default();
            let from = chunk.data.get(at * ch..(at + k) * ch).unwrap_or_default();
            for (o, v) in to.iter_mut().zip(from) {
                *o += v;
            }
            done += k;
            if at + k < frames {
                self.held = Some((chunk, at + k));
            }
        }
        true
    }
}

/// The UI thread's side of `audio-mix`.
#[derive(Debug)]
pub(crate) struct SequenceAudio {
    plans: Sender<MixPlan>,
    news: Receiver<MixNews>,
    stop: StopSource,
    thread: Option<JoinHandle<()>>,
    /// The output's thread, handed over as `audio-mix` ends.
    handles: Receiver<JoinHandle<()>>,
}

impl SequenceAudio {
    /// Start `audio-mix`, which opens an output on `device` once a plan
    /// with sound comes.
    pub fn start(
        backend: Arc<dyn MediaBackend>,
        device: AudioDevice,
    ) -> Result<SequenceAudio, PlayerError> {
        let (plans_tx, plans) = mpsc::channel();
        let (news_tx, news) = mpsc::channel();
        let (handles_tx, handles) = mpsc::channel();
        let stop = StopSource::new();
        let mixer = Mixer {
            backend,
            device,
            plans,
            news: news_tx,
            token: stop.next(),
            interrupt: stop.shutdown_flag(),
            handles: handles_tx,
            sound: BTreeMap::new(),
            origins: BTreeMap::new(),
        };
        let thread = std::thread::Builder::new()
            .name("audio-mix".into())
            .spawn(move || mixer.run())
            .map_err(|e| PlayerError::new("thread_failed", format!("starting audio-mix: {e}")))?;
        Ok(SequenceAudio {
            plans: plans_tx,
            news,
            stop,
            thread: Some(thread),
            handles,
        })
    }

    /// Sound `plan` from now on. Never waits.
    pub fn plan(&self, plan: MixPlan) {
        let _ = self.plans.send(plan);
    }

    /// What the thread said since the last call, if anything. Never
    /// waits.
    pub fn news(&self) -> Option<MixNews> {
        self.news.try_recv().ok()
    }

    /// Tell `audio-mix` to stop. Never waits.
    pub fn begin_shutdown(&self) {
        self.stop.shutdown();
    }

    /// `audio-mix`, to join; the output's thread follows from
    /// [`output_thread`](Self::output_thread) once it has ended.
    pub fn take_thread(&mut self) -> Option<JoinHandle<()>> {
        self.thread.take()
    }

    /// The output's thread, which `audio-mix` hands over as it ends.
    pub fn output_thread(&self) -> Option<JoinHandle<()>> {
        self.handles.try_recv().ok()
    }
}

impl Drop for SequenceAudio {
    /// `audio-mix` stops with the sequence player, joined or not. Never
    /// waits.
    fn drop(&mut self) {
        self.stop.shutdown();
    }
}

/// `audio-mix`.
struct Mixer {
    backend: Arc<dyn MediaBackend>,
    device: AudioDevice,
    plans: Receiver<MixPlan>,
    news: Sender<MixNews>,
    token: StopToken,
    interrupt: Arc<AtomicBool>,
    handles: Sender<JoinHandle<()>>,
    /// Whether each media has audio the backend can decode.
    sound: BTreeMap<MediaId, bool>,
    /// Each media's time 0 in its file's time.
    origins: BTreeMap<MediaId, Option<Time>>,
}

impl Mixer {
    fn stopped(&self) -> bool {
        self.token.is_stopped() || self.interrupt.load(Ordering::Acquire)
    }

    /// The newest plan sent, waiting for one as long as `wait` says.
    fn next_plan(&self, wait: bool) -> Option<MixPlan> {
        let mut plan = None;
        if wait {
            while plan.is_none() && !self.stopped() {
                match self.plans.recv_timeout(Duration::from_millis(50)) {
                    Ok(p) => plan = Some(p),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return None,
                }
            }
        }
        while let Ok(p) = self.plans.try_recv() {
            plan = Some(p);
        }
        plan
    }

    fn run(mut self) {
        let Some(mut plan) = self.next_plan(true) else {
            return;
        };
        // No output until a plan has sound.
        while !plan.clips.iter().any(|c| self.has_sound(c)) {
            let _ = self.news.send(MixNews::NoAudio);
            match self.next_plan(true) {
                Some(p) => plan = p,
                None => return,
            }
        }
        let (output, sink) = match self.output() {
            Ok(o) => o,
            Err(e) => {
                tracing::warn!("{e}: the sequence plays silently");
                let _ = self.news.send(MixNews::Failed(e));
                return;
            }
        };
        let output = Arc::new(output);
        let _ = self.news.send(MixNews::Opened(output.clone()));
        self.mix(plan, &sink);
        if let Some(t) = output.stop() {
            let _ = self.handles.send(t);
        }
    }

    fn output(&self) -> Result<(Output, Sink), PlayerError> {
        match &self.device {
            AudioDevice::Default => Output::open_device()
                .map_err(|e| PlayerError::new("audio_failed", format!("no audio output: {e}"))),
            AudioDevice::Null { rate, channels } => Ok(Output::null(*rate, *channels)),
            AudioDevice::Given(given) => given
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
                .ok_or_else(|| PlayerError::new("audio_failed", "the given output is in use")),
        }
    }

    /// Whether `c`'s media has audio the backend can decode, asked once
    /// per media.
    fn has_sound(&mut self, c: &MixClip) -> bool {
        if let Some(s) = self.sound.get(&c.media) {
            return *s;
        }
        let check = AudioRequest {
            stream: None,
            out: AudioOutFormat {
                rate: 48_000,
                channels: 2,
            },
            origin: None,
            interrupt: self.interrupt.clone(),
        };
        let s = match self.backend.open_audio(&c.path, &check) {
            Ok(_) => true,
            Err(MediaError::NoStream { .. }) => false,
            Err(e) => {
                tracing::warn!("no audio from {}: {e}", c.path.display());
                false
            }
        };
        self.sound.insert(c.media, s);
        s
    }

    /// `c`'s media's time 0 in its file's time: its video stream's first
    /// frame, as its player opens it, read once per media.
    fn origin(&mut self, c: &MixClip) -> Option<Time> {
        if let Some(o) = self.origins.get(&c.media) {
            return *o;
        }
        let req = VideoRequest {
            stream: c.video,
            decode: DecodeMode::Software,
            interrupt: self.interrupt.clone(),
            ..VideoRequest::default()
        };
        let o = match self.backend.open_video(&c.path, &req) {
            Ok(dec) => dec.info().origin().ok(),
            Err(e) => {
                tracing::warn!("the audio's origin in {}: {e}", c.path.display());
                None
            }
        };
        self.origins.insert(c.media, o);
        o
    }

    /// `p`'s reader, seeked to its media's sample for the sequence's
    /// sample `from`; `None` for a clip with no sound.
    fn reader(&mut self, p: &Placed, from: i64, rate: u32, channels: u16) -> Option<Reader> {
        if !self.has_sound(&p.clip) {
            return None;
        }
        let origin = self.origin(&p.clip);
        let req = AudioRequest {
            stream: None,
            out: AudioOutFormat { rate, channels },
            origin,
            interrupt: self.interrupt.clone(),
        };
        let mut dec = match self.backend.open_audio(&p.clip.path, &req) {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!("clip {}'s audio: {e}", p.clip.clip);
                self.sound.insert(p.clip.media, false);
                return None;
            }
        };
        // Exactly at its sample: the seek lands at round(at × rate).
        let at = Rational::new(p.source + (from - p.first), i64::from(rate))
            .map(Time::seconds)
            .ok()?;
        if let Err(e) = dec.seek(at, &self.token) {
            if !self.stopped() {
                tracing::warn!("clip {}'s audio: seeking to {at:?}: {e}", p.clip.clip);
            }
            return None;
        }
        Some(Reader {
            dec,
            held: None,
            ended: false,
        })
    }

    /// Mix each epoch the clock starts into the ring, until stopped.
    fn mix(&mut self, plan: MixPlan, sink: &Sink) {
        let rate = sink.rate();
        let channels = sink.channels();
        let ch = usize::from(channels);
        let (mut placed, mut end) = place(&plan, rate);
        let mut epoch = 0;
        let mut pos: i64 = 0;
        let mut readers: BTreeMap<usize, Option<Reader>> = BTreeMap::new();
        // A block mixed, where it starts, and the frames the ring took.
        let mut pending: Option<(Vec<f32>, i64, usize)> = None;
        let mut ended = false;
        let mut grains = 0;
        while !self.stopped() {
            if let Some((id, at)) = sink.grain_asked(grains) {
                grains = id;
                // A grain's own readers, opened at its sample: the
                // epoch's stay where they are.
                let from = sink.sample_at(at);
                let mut block = vec![0.0; sink.grain_frames() * ch];
                let mut own = BTreeMap::new();
                if !self.fill(&placed, &mut own, &mut block, from, (rate, channels)) {
                    return;
                }
                sink.put_grain(id, from, &block);
                continue;
            }
            if let Some(p) = self.next_plan(false) {
                (placed, end) = place(&p, rate);
                readers.clear();
                if let Some((_, start, taken)) = pending.take() {
                    pos = start + i64::try_from(taken).unwrap_or(0);
                }
                ended = false;
            }
            let want = sink.want();
            if want.epoch != epoch {
                epoch = want.epoch;
                pos = want.start;
                readers.clear();
                pending = None;
                ended = false;
                continue;
            }
            if ended {
                std::thread::sleep(FULL_SLEEP);
                continue;
            }
            let Some((block, start, taken)) = &mut pending else {
                if pos >= end {
                    sink.end(epoch, pos);
                    ended = true;
                    continue;
                }
                let n = usize::try_from(end - pos).unwrap_or(BLOCK).min(BLOCK);
                let mut block = vec![0.0; n * ch];
                if !self.fill(&placed, &mut readers, &mut block, pos, (rate, channels)) {
                    return;
                }
                pending = Some((block, pos, 0));
                continue;
            };
            let n = sink.push(epoch, *start + i64::try_from(*taken).unwrap_or(0), {
                block.get(*taken * ch..).unwrap_or_default()
            });
            *taken += n;
            if *taken * ch >= block.len() {
                pos = *start + i64::try_from(*taken).unwrap_or(0);
                pending = None;
            } else if n == 0 {
                std::thread::sleep(FULL_SLEEP);
            }
        }
    }

    /// The sequence's samples from `pos`, `block.len()` frames of them
    /// in all, mixed from every clip heard there. `false` when stopped.
    fn fill(
        &mut self,
        placed: &[Placed],
        readers: &mut BTreeMap<usize, Option<Reader>>,
        block: &mut [f32],
        pos: i64,
        (rate, channels): (u32, u16),
    ) -> bool {
        let ch = usize::from(channels);
        let n = i64::try_from(block.len() / ch.max(1)).unwrap_or(0);
        for (i, p) in placed.iter().enumerate() {
            let (from, to) = (p.first.max(pos), p.last.min(pos + n));
            if from >= to {
                continue;
            }
            if let Entry::Vacant(e) = readers.entry(i) {
                e.insert(self.reader(p, from, rate, channels));
            }
            let Some(Some(r)) = readers.get_mut(&i) else {
                continue;
            };
            let (a, b) = (
                usize::try_from(from - pos).unwrap_or(0),
                usize::try_from(to - pos).unwrap_or(0),
            );
            let Some(out) = block.get_mut(a * ch..b * ch) else {
                continue;
            };
            if !r.add(out, b - a, ch, &self.token) {
                return false;
            }
        }
        // Readers past their clip's end are done with.
        readers.retain(|&i, _| placed.get(i).is_some_and(|p| p.last > pos + n));
        true
    }
}
