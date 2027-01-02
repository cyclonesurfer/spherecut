//! The timeline's thumbnails and waveforms (m5-plan 6.1, M5.5, D125).
//!
//! For each media file a clip of the sequence uses, a job of its own
//! ([`crate::jobs`]) makes a [`Peek`]: a small picture at each of up to
//! [`THUMBS`] times spread over the file, and the peaks of its first
//! audio stream, [`WAVE_RATE`] a second. The job first looks in the
//! config folder's cache ([`root_for`]), keyed by the file's path, its
//! fingerprint and its video stream, and writes what it made there. The
//! pane draws a clip's pictures at its two ends from the nearest times,
//! and an audio clip's peaks under it; until its job is done a clip is
//! drawn without them. The UI thread only polls, and at most [`RUNNING`]
//! jobs run at once.
//!
//! A picture is the frame scaled down by nearest samples and turned to
//! RGB by the stream's matrix and range, without its transfer: enough to
//! tell shots apart. A pair of lenses shows as it is stored, side by side.

use std::collections::HashMap;
use std::ffi::OsString;
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use spherecut_core::project::{Media, Project};
use spherecut_core::video::{ColorFamily, Range, VideoPlanes};
use spherecut_core::{StopToken, Time};
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioOutFormat, AudioRequest, MediaBackend, NextAudio, SeekMode, SeekOutcome, VideoRequest,
};

use crate::jobs::{Job, Poll, Threads};

/// A picture's size, in pixels: 2 : 1, as an equirect frame is.
pub const THUMB_W: u32 = 64;
pub const THUMB_H: u32 = 32;
/// The most pictures a file gets, spread over it.
pub const THUMBS: usize = 32;
/// Peaks a second of audio.
pub const WAVE_RATE: u32 = 50;
/// The rate the audio is decoded at for its peaks.
const AUDIO_RATE: u32 = 8000;
/// Jobs that may run at once.
pub const RUNNING: usize = 2;
/// The cache file's first bytes, with its version.
const MAGIC: &[u8; 8] = b"SCPEEK1\n";

/// A file's pictures and peaks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Peek {
    /// Each picture's time in the file, in seconds, and its RGBA pixels,
    /// [`THUMB_W`] × [`THUMB_H`], in time order.
    pub thumbs: Vec<(f64, Vec<u8>)>,
    /// The audio's largest absolute sample in each 1 / [`WAVE_RATE`] s
    /// from clip time 0, 0 to 255; empty for a file without audio.
    pub wave: Vec<u8>,
}

impl Peek {
    /// The picture nearest `secs`, as its index.
    pub fn nearest(&self, secs: f64) -> Option<usize> {
        let k = self.thumbs.partition_point(|(t, _)| *t < secs);
        let before = k.checked_sub(1);
        match (before, self.thumbs.get(k)) {
            (Some(b), Some((t, _))) if secs - self.thumbs[b].0 <= t - secs => Some(b),
            (_, Some(_)) => Some(k),
            (b, None) => b,
        }
    }

    /// The pictures one above the other, for one texture.
    pub fn sheet(&self) -> egui::ColorImage {
        let rows = self.thumbs.len().max(1);
        let mut pixels = Vec::with_capacity(rows * (THUMB_W * THUMB_H * 4) as usize);
        for (_, rgba) in &self.thumbs {
            pixels.extend_from_slice(rgba);
        }
        pixels.resize(rows * (THUMB_W * THUMB_H * 4) as usize, 0);
        egui::ColorImage::from_rgba_unmultiplied(
            [THUMB_W as usize, THUMB_H as usize * rows],
            &pixels,
        )
    }
}

/// Where the cache is: `timeline` in spherecut's folder of the config
/// home `var` gives, as [`crate::profile::root_for`] finds the stitch
/// profiles' folder; none under `--smoke`.
pub fn root_for(var: impl Fn(&str) -> Option<OsString>, smoke: bool) -> Option<PathBuf> {
    if smoke {
        return None;
    }
    Some(
        spherecut_core::dirs::config_home_from(var)?
            .join("spherecut")
            .join("timeline"),
    )
}

/// What the cache knows a file by.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    path: PathBuf,
    bytes: u64,
    head: String,
    stream: u32,
}

impl Key {
    fn of(media: &Media) -> Key {
        Key {
            path: media.path.clone(),
            bytes: media.fingerprint.bytes,
            head: media.fingerprint.head.clone(),
            stream: media.video.stream,
        }
    }

    /// The cache file's name.
    fn file_name(&self) -> String {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.hash(&mut h);
        format!("{:016x}.peek", h.finish())
    }
}

enum Entry {
    /// Waiting for a free job.
    Queued(Media),
    Loading(Job<Result<Peek, String>>),
    Ready {
        peek: Arc<Peek>,
        /// The sheet, once drawn.
        texture: Option<egui::TextureHandle>,
    },
    /// The job failed; the clip is drawn without.
    Failed(String),
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Entry::Queued(m) => write!(f, "Queued({})", m.path.display()),
            Entry::Loading(_) => f.write_str("Loading"),
            Entry::Ready { peek, texture } => write!(
                f,
                "Ready({} pictures, {} peaks, texture {})",
                peek.thumbs.len(),
                peek.wave.len(),
                texture.is_some()
            ),
            Entry::Failed(why) => write!(f, "Failed({why})"),
        }
    }
}

/// The window's pictures and peaks, by file.
#[derive(Debug)]
pub struct Peeks {
    backend: Arc<dyn MediaBackend>,
    /// The cache's folder; none keeps nothing.
    pub root: Option<PathBuf>,
    entries: HashMap<Key, Entry>,
    /// What the files were last asked for at ([`Peeks::poll`]).
    asked: Option<(u64, u64)>,
    /// Set at shutdown: the jobs stop between frames.
    stop: Arc<AtomicBool>,
    threads: Threads,
}

impl Peeks {
    pub fn new(backend: Arc<dyn MediaBackend>) -> Peeks {
        Peeks {
            backend,
            root: None,
            entries: HashMap::new(),
            asked: None,
            stop: Arc::new(AtomicBool::new(false)),
            threads: Threads::default(),
        }
    }

    /// Queue a job for each file of `project`'s sequence not yet asked
    /// for, when `asked` (the project's generation and revision, say) is
    /// new, start queued jobs while fewer than [`RUNNING`] run, and take
    /// in those done. Called every pass; never waits.
    pub fn poll(&mut self, project: &Project, asked: (u64, u64)) {
        if self.asked != Some(asked) {
            self.asked = Some(asked);
            let sequence = project.the_sequence();
            for clip in sequence.tracks.iter().flat_map(|t| &t.clips) {
                if let Some(m) = project.media_by_id(clip.media) {
                    self.entries
                        .entry(Key::of(m))
                        .or_insert_with(|| Entry::Queued(m.clone()));
                }
            }
        }
        let mut running = 0;
        for entry in self.entries.values_mut() {
            if let Entry::Loading(job) = entry {
                match job.poll() {
                    Poll::Pending => running += 1,
                    Poll::Done(Ok(peek)) => {
                        *entry = Entry::Ready {
                            peek: Arc::new(peek),
                            texture: None,
                        };
                    }
                    Poll::Done(Err(why)) => *entry = Entry::Failed(why),
                    Poll::Lost => *entry = Entry::Failed("its job ended without an answer".into()),
                }
            }
        }
        for (key, entry) in &mut self.entries {
            if running >= RUNNING {
                break;
            }
            if let Entry::Queued(media) = entry {
                let (backend, root, stop) =
                    (self.backend.clone(), self.root.clone(), self.stop.clone());
                let (media, key) = (media.clone(), key.clone());
                *entry = Entry::Loading(Job::spawn("timeline peek", move || {
                    load_or_make(&*backend, root.as_deref(), &key, &media, &stop)
                }));
                running += 1;
            }
        }
    }

    /// `media`'s pictures and peaks, with the sheet's texture (made now
    /// if need be), when its job is done.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        media: &Media,
    ) -> Option<(Arc<Peek>, egui::TextureHandle)> {
        let Some(Entry::Ready { peek, texture }) = self.entries.get_mut(&Key::of(media)) else {
            return None;
        };
        let texture = texture.get_or_insert_with(|| {
            ctx.load_texture(
                format!("timeline peek {}", media.path.display()),
                peek.sheet(),
                egui::TextureOptions::LINEAR,
            )
        });
        Some((peek.clone(), texture.clone()))
    }

    /// Whether a job runs or waits to: the window repaints meanwhile, so
    /// that its answer and the queued jobs after it come in an idle
    /// window too (review finding 6).
    pub fn pending(&self) -> bool {
        self.entries
            .values()
            .any(|e| matches!(e, Entry::Queued(_) | Entry::Loading(_)))
    }

    /// Whether every file asked for has its answer, or failed.
    pub fn settled(&self) -> bool {
        self.entries
            .values()
            .all(|e| matches!(e, Entry::Ready { .. } | Entry::Failed(_)))
    }

    /// Why `media`'s job failed, if it did.
    pub fn failed(&self, media: &Media) -> Option<&str> {
        match self.entries.get(&Key::of(media)) {
            Some(Entry::Failed(why)) => Some(why),
            _ => None,
        }
    }

    /// Stop the jobs, for the window's close.
    pub fn begin_shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// The jobs' threads, to join once the window has gone.
    pub fn take_threads(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        for (_, entry) in self.entries.drain() {
            if let Entry::Loading(job) = entry {
                self.threads.keep(job);
            }
        }
        self.threads.take()
    }
}

/// The cached peek of `key`, else one made and cached. A peek made
/// while the window closed is a failure and is never cached (review
/// finding 4): its job may have been cut short.
fn load_or_make(
    backend: &dyn MediaBackend,
    root: Option<&Path>,
    key: &Key,
    media: &Media,
    stop: &AtomicBool,
) -> Result<Peek, String> {
    let file = root.map(|r| r.join(key.file_name()));
    if let Some(peek) = file.as_deref().and_then(|f| read(f).ok()) {
        return Ok(peek);
    }
    let peek = make(backend, media, stop)?;
    if stop.load(Ordering::SeqCst) {
        return Err(CLOSED.into());
    }
    if let (Some(root), Some(file)) = (root, &file) {
        // A cache that can't be written costs only the next open's time.
        if let Err(e) = std::fs::create_dir_all(root).and_then(|()| write(file, &peek)) {
            tracing::warn!(error = %e, file = %file.display(), "a timeline peek wasn't cached");
        }
    }
    Ok(peek)
}

/// Why a peek's job gave up at the window's close.
const CLOSED: &str = "the window closed";

/// `media`'s pictures and peaks, decoded. A file without audio has no
/// peaks; audio that can't be read fails the peek, as a stop does.
pub fn make(backend: &dyn MediaBackend, media: &Media, stop: &AtomicBool) -> Result<Peek, String> {
    let (thumbs, origin) = thumbs(backend, media, stop)?;
    let wave = wave(backend, media, Some(origin), stop)?;
    Ok(Peek { thumbs, wave })
}

/// Pictures by the seconds of their frames, as [`Peek::thumbs`] holds them.
type Thumbs = Vec<(f64, Vec<u8>)>;

/// The pictures: at [`THUMBS`] times spread over the file, or one a
/// frame for a shorter one; with clip time 0 in the file's time, its
/// first presented frame's, which the audio counts from.
fn thumbs(
    backend: &dyn MediaBackend,
    media: &Media,
    stop: &AtomicBool,
) -> Result<(Thumbs, Time), String> {
    let request = VideoRequest {
        stream: Some(media.video.stream as usize),
        interrupt: Arc::new(AtomicBool::new(false)),
        ..VideoRequest::default()
    };
    let mut decoder = backend
        .open_video(&media.path, &request)
        .map_err(|e| e.to_string())?;
    let origin = decoder.info().origin().map_err(|e| e.to_string())?;
    let rate = media.video.rate;
    let frames = rate
        .time_to_frame(media.video.duration, spherecut_core::Rounding::Floor)
        .unwrap_or(1)
        .max(1);
    let count = usize::try_from(frames).unwrap_or(THUMBS).clamp(1, THUMBS);
    // Keyframes are near enough between pictures two seconds or more
    // apart; closer ones, in a short file, are decoded exactly, else
    // they would all be its first keyframe's.
    let apart = media.video.duration.to_secs_f64() / count as f64;
    let mode = if apart >= 2.0 {
        SeekMode::Keyframe
    } else {
        SeekMode::Exact
    };
    let mut out: Thumbs = Vec::with_capacity(count);
    for k in 0..count {
        if stop.load(Ordering::SeqCst) {
            return Err(CLOSED.into());
        }
        // Frame k × (frames - 1) / (count - 1), the last a whole frame in.
        let n = if count == 1 {
            0
        } else {
            (k as i64 * (frames - 1)) / (count as i64 - 1)
        };
        let Ok(at) = rate.frame_to_time(n) else {
            continue;
        };
        let frame = match decoder.seek(at, mode, &StopToken::never()) {
            Ok(SeekOutcome::Frame { frame, .. }) => frame,
            Ok(SeekOutcome::Stopped) => return Err("the seek stopped".into()),
            Err(e) => return Err(e.to_string()),
        };
        if let Some(rgba) = picture(&*frame, THUMB_W, THUMB_H) {
            let secs = frame.time.to_secs_f64();
            // A keyframe seek can land on the same frame twice.
            if out.last().is_none_or(|(t, _)| *t < secs) {
                out.push((secs, rgba));
            }
        }
    }
    Ok((out, origin))
}

/// The peaks of the file's first audio stream, mixed to one channel,
/// from clip time 0 at `origin` in the file's time (the video's first
/// frame, as playback and the export count the sound from; review
/// finding 5), or from the audio's first sample with `None`. Empty for a
/// file without audio; a stream that can't be read, or the window's
/// close, fails.
fn wave(
    backend: &dyn MediaBackend,
    media: &Media,
    origin: Option<Time>,
    stop: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let request = AudioRequest {
        stream: None,
        out: AudioOutFormat {
            rate: AUDIO_RATE,
            channels: 1,
        },
        origin,
        interrupt: Arc::new(AtomicBool::new(false)),
    };
    let mut decoder = match backend.open_audio(&media.path, &request) {
        Ok(d) => d,
        Err(MediaError::NoStream { .. }) => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let per = i64::from(AUDIO_RATE / WAVE_RATE);
    let mut peaks: Vec<u8> = Vec::new();
    loop {
        if stop.load(Ordering::SeqCst) {
            return Err(CLOSED.into());
        }
        match decoder
            .next_chunk(&StopToken::never())
            .map_err(|e| e.to_string())?
        {
            NextAudio::Chunk(chunk) => {
                let channels = usize::from(chunk.channels.max(1));
                for (k, frame) in chunk.data.chunks(channels).enumerate() {
                    // Sound before clip time 0 is before the pictures.
                    let i = chunk.start + k as i64;
                    if i < 0 {
                        continue;
                    }
                    let Ok(b) = usize::try_from(i / per) else {
                        continue;
                    };
                    if b >= peaks.len() {
                        peaks.resize(b + 1, 0);
                    }
                    let v = frame.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                    peaks[b] = peaks[b].max((v.min(1.0) * 255.0).round() as u8);
                }
            }
            NextAudio::End => break,
            NextAudio::Stopped => return Err("the audio stopped".into()),
        }
    }
    Ok(peaks)
}

/// `frame` scaled to `w` × `h` by nearest samples, as RGBA, or `None`
/// for a picture still on its device or a plane that can't be read.
pub fn picture(frame: &dyn VideoPlanes, w: u32, h: u32) -> Option<Vec<u8>> {
    let layout = frame.layout();
    let (fw, fh) = frame.size();
    if fw == 0 || fh == 0 {
        return None;
    }
    let planes: Vec<_> = (0..layout.planes.len())
        .map(|i| frame.plane(i))
        .collect::<Option<_>>()?;
    let max = f32::from(u16::MAX >> (16 - layout.bit_depth.clamp(8, 16)));
    // Sample `c` (component) of plane `p` at picture pixel (x, y), 0..1.
    let sample = |p: usize, c: usize, x: u32, y: u32| -> Option<f32> {
        let desc = layout.planes.get(p)?;
        let data = planes.get(p)?;
        let (sx, sy) = (u32::from(desc.log2_sub.0), u32::from(desc.log2_sub.1));
        let (px, py) = (
            (x >> sx).min(data.width - 1),
            (y >> sy).min(data.height - 1),
        );
        let bytes = desc.bytes.get();
        let comps = usize::from(desc.components);
        let row = data.row(py, desc.row_bytes(data.width))?;
        let at = (px as usize * comps + c) * bytes;
        let v = match bytes {
            1 => f32::from(*row.get(at)?),
            _ => {
                let raw = u16::from_le_bytes([*row.get(at)?, *row.get(at + 1)?]);
                let raw = if layout.msb_aligned {
                    raw >> (16 - layout.bit_depth.clamp(8, 16))
                } else {
                    raw
                };
                f32::from(raw)
            }
        };
        Some(v / max)
    };
    let color = frame.color();
    let full = color.range == Range::Full;
    let (kr, kb) = color
        .matrix
        .kr_kb()
        .map_or((0.2126, 0.0722), |(r, b)| (r as f32, b as f32));
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for j in 0..h {
        let y = ((f64::from(j) + 0.5) * f64::from(fh) / f64::from(h)) as u32;
        for i in 0..w {
            let x = ((f64::from(i) + 0.5) * f64::from(fw) / f64::from(w)) as u32;
            let (r, g, b) = match layout.family {
                ColorFamily::Rgb => (
                    sample(2, 0, x, y)?,
                    sample(0, 0, x, y)?,
                    sample(1, 0, x, y)?,
                ),
                ColorFamily::Gray => {
                    let v = sample(0, 0, x, y)?;
                    (v, v, v)
                }
                ColorFamily::Yuv => {
                    let luma = sample(0, 0, x, y)?;
                    let (u, v) = if layout.semi_planar() {
                        (sample(1, 0, x, y)?, sample(1, 1, x, y)?)
                    } else {
                        (sample(1, 0, x, y)?, sample(2, 0, x, y)?)
                    };
                    let (luma, u, v) = if full {
                        (luma, u - 0.5, v - 0.5)
                    } else {
                        (
                            (luma - 16.0 / 255.0) * 255.0 / 219.0,
                            (u - 128.0 / 255.0) * 255.0 / 224.0,
                            (v - 128.0 / 255.0) * 255.0 / 224.0,
                        )
                    };
                    let r = luma + 2.0 * (1.0 - kr) * v;
                    let b = luma + 2.0 * (1.0 - kb) * u;
                    let g = (luma - kr * r - kb * b) / (1.0 - kr - kb);
                    (r, g, b)
                }
            };
            for c in [r, g, b] {
                out.push((c.clamp(0.0, 1.0) * 255.0).round() as u8);
            }
            out.push(255);
        }
    }
    Some(out)
}

/// `peek` as the cache file holds it: [`MAGIC`], the pictures' count
/// and size, each picture's time (f64 seconds) and pixels, the peaks'
/// count and the peaks, all little-endian.
fn write(file: &Path, peek: &Peek) -> std::io::Result<()> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(MAGIC);
    let len = |n: usize| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    bytes.extend_from_slice(&len(peek.thumbs.len()));
    bytes.extend_from_slice(&THUMB_W.to_le_bytes());
    bytes.extend_from_slice(&THUMB_H.to_le_bytes());
    for (t, rgba) in &peek.thumbs {
        bytes.extend_from_slice(&t.to_le_bytes());
        bytes.extend_from_slice(rgba);
    }
    bytes.extend_from_slice(&len(peek.wave.len()));
    bytes.extend_from_slice(&peek.wave);
    // Written aside and renamed, so that a reader never sees half.
    let part = file.with_extension("part");
    std::fs::File::create(&part)?.write_all(&bytes)?;
    std::fs::rename(&part, file)
}

/// A cache file [`write`] wrote. It calls `spherecut_core::may_block`
/// first: it reads the disk, on a peek's job.
#[expect(
    clippy::disallowed_methods,
    reason = "a peek's job reads its cache file, off the UI thread"
)]
fn read(file: &Path) -> std::io::Result<Peek> {
    spherecut_core::may_block("reading the timeline's cache");
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "not a timeline peek");
    let mut bytes = Vec::new();
    std::fs::File::open(file)?.read_to_end(&mut bytes)?;
    let mut at = 0usize;
    let mut take = |n: usize| -> std::io::Result<&[u8]> {
        let s = bytes.get(at..at + n).ok_or_else(bad)?;
        at += n;
        Ok(s)
    };
    if take(MAGIC.len())? != MAGIC {
        return Err(bad());
    }
    let u32_of = |s: &[u8]| -> std::io::Result<u32> {
        Ok(u32::from_le_bytes(s.try_into().map_err(|_| bad())?))
    };
    let count = u32_of(take(4)?)? as usize;
    let (w, h) = (u32_of(take(4)?)?, u32_of(take(4)?)?);
    if (w, h) != (THUMB_W, THUMB_H) || count > THUMBS {
        return Err(bad());
    }
    let mut thumbs = Vec::with_capacity(count);
    for _ in 0..count {
        let t = f64::from_le_bytes(take(8)?.try_into().map_err(|_| bad())?);
        thumbs.push((t, take((w * h * 4) as usize)?.to_vec()));
    }
    let n = u32_of(take(4)?)? as usize;
    let wave = take(n)?.to_vec();
    Ok(Peek { thumbs, wave })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peek() -> Peek {
        Peek {
            thumbs: (0..3)
                .map(|k| {
                    (
                        f64::from(k),
                        vec![k as u8; (THUMB_W * THUMB_H * 4) as usize],
                    )
                })
                .collect(),
            wave: vec![0, 128, 255],
        }
    }

    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "a test's file, on its own thread"
    )]
    fn a_peek_comes_back_from_its_cache_file_as_it_went() {
        let dir = std::env::temp_dir().join(format!("spherecut-peek-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.peek");
        write(&file, &peek()).unwrap();
        assert_eq!(read(&file).unwrap(), peek());
        // A file cut short, or of another kind, is no peek.
        let bytes = std::fs::read(&file).unwrap();
        std::fs::write(&file, &bytes[..bytes.len() - 1]).unwrap();
        assert!(read(&file).is_err());
        std::fs::write(&file, b"SCPEEK0\n").unwrap();
        assert!(read(&file).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_nearest_picture_is_the_one_nearest_in_time() {
        let p = peek();
        assert_eq!(p.nearest(-1.0), Some(0));
        assert_eq!(p.nearest(0.4), Some(0));
        assert_eq!(p.nearest(0.6), Some(1));
        assert_eq!(p.nearest(9.0), Some(2));
        assert_eq!(Peek::default().nearest(1.0), None);
    }

    use std::sync::OnceLock;

    use spherecut_media::backend::{AudioDecode, FfmpegBackend, VideoDecode};
    use spherecut_media::mp4::TrackTiming;
    use spherecut_media::probe::{ProbeError, ProbeReport};
    use spherecut_synth::media::{Audio, AudioCodec, Codec, Spec};
    use spherecut_testkit::control::must_fail;

    /// The tests' folder, of this process.
    fn dir(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join(format!("spherecut-peeks-{}", std::process::id()))
            .join(name)
    }

    /// 12 frames at 30 fps, 64 × 32, with a 440 Hz tone as long, in PCM;
    /// written once.
    fn file() -> &'static Path {
        static FILE: OnceLock<PathBuf> = OnceLock::new();
        FILE.get_or_init(|| {
            let spec = Spec {
                name: "toned".into(),
                width: 64,
                height: 32,
                frames: 12,
                codec: Codec::H264Lossless,
                audio: Audio::Mono,
                audio_codec: AudioCodec::Pcm,
                ..Spec::default()
            };
            spherecut_synth::media::write(&spec, &dir("files")).unwrap()
        })
    }

    fn media_of(path: &Path) -> Media {
        let request = VideoRequest {
            stream: Some(0),
            ..VideoRequest::default()
        };
        let decoder = FfmpegBackend::new().open_video(path, &request).unwrap();
        spherecut_media::project::project_media(
            spherecut_media::Source::path(path),
            path,
            decoder.info(),
        )
        .unwrap()
    }

    /// What a backend's audio open does.
    #[derive(Debug)]
    enum Fault {
        /// The window closes as the audio opens.
        Stop(Arc<AtomicBool>),
        /// The file has no audio.
        NoStream,
        /// The audio can't be read.
        Broken,
    }

    /// FFmpeg's backend, but for its audio open: `fault`.
    #[derive(Debug)]
    struct AudioFault {
        inner: FfmpegBackend,
        fault: Fault,
    }

    impl AudioFault {
        fn new(fault: Fault) -> AudioFault {
            AudioFault {
                inner: FfmpegBackend::new(),
                fault,
            }
        }
    }

    impl MediaBackend for AudioFault {
        fn name(&self) -> &'static str {
            "audio fault"
        }

        fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
            self.inner.probe(path)
        }

        fn open_video(
            &self,
            path: &Path,
            req: &VideoRequest,
        ) -> Result<Box<dyn VideoDecode>, MediaError> {
            self.inner.open_video(path, req)
        }

        fn open_audio(
            &self,
            path: &Path,
            req: &AudioRequest,
        ) -> Result<Box<dyn AudioDecode>, MediaError> {
            match &self.fault {
                Fault::Stop(stop) => {
                    stop.store(true, Ordering::SeqCst);
                    self.inner.open_audio(path, req)
                }
                Fault::NoStream => Err(MediaError::NoStream {
                    path: path.to_path_buf(),
                    kind: "audio",
                }),
                Fault::Broken => Err(MediaError::Decode {
                    path: path.to_path_buf(),
                    reason: "a broken stream".into(),
                }),
            }
        }

        fn track_timing(
            &self,
            path: &Path,
            stream: usize,
        ) -> Result<Option<TrackTiming>, MediaError> {
            self.inner.track_timing(path, stream)
        }
    }

    /// The peek `backend` makes of the file with the cache in a folder of
    /// its own, `name`, and whether it cached it there.
    fn made(
        backend: &dyn MediaBackend,
        stop: &AtomicBool,
        name: &str,
    ) -> (Result<Peek, String>, bool) {
        let media = media_of(file());
        let key = Key::of(&media);
        let root = dir(name);
        let _ = std::fs::remove_dir_all(&root);
        let peek = load_or_make(backend, Some(&root), &key, &media, stop);
        (peek, root.join(key.file_name()).exists())
    }

    /// Review finding 4: a window closed while the audio is read is a
    /// failure, never cached (its empty peaks would stand for good); a
    /// file without an audio stream is a peek without peaks, cached; an
    /// audio stream that can't be read fails, uncached. Control: without
    /// the close, the same file's peek has peaks and is cached.
    #[test]
    fn a_peek_cut_short_or_unread_is_a_failure_and_never_cached() {
        let closed = |backend: &dyn MediaBackend, stop: &AtomicBool| -> Result<(), String> {
            match made(backend, stop, "closed") {
                (Err(why), false) if why == CLOSED => Ok(()),
                (peek, cached) => Err(format!(
                    "{:?}, cached: {cached}",
                    peek.map(|p| p.wave.len())
                )),
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        closed(&AudioFault::new(Fault::Stop(stop.clone())), &stop).unwrap();

        let open = AtomicBool::new(false);
        let (peek, cached) = made(&AudioFault::new(Fault::NoStream), &open, "silent");
        let peek = peek.unwrap();
        assert!(peek.wave.is_empty() && !peek.thumbs.is_empty() && cached);

        let (peek, cached) = made(&AudioFault::new(Fault::Broken), &open, "broken");
        assert!(peek.unwrap_err().contains("a broken stream") && !cached);

        // Control.
        let plain = FfmpegBackend::new();
        let why = must_fail("the peek of a window left open", closed(&plain, &open));
        assert!(why.ends_with("cached: true"), "{why}");
        assert!(!made(&plain, &open, "plain").0.unwrap().wave.is_empty());
    }

    /// FFmpeg's backend, but its video's first frame reported 0.2 s
    /// into the file, as a file whose sound starts before its pictures
    /// has it. FFmpeg gives a synthetic file's edit list to every stream
    /// alike, so synth can't write such a file.
    #[derive(Debug)]
    struct LateVideo(FfmpegBackend);

    /// A decoder whose `info` is the inner one's with `origin_pts` later.
    #[derive(Debug)]
    struct Late {
        inner: Box<dyn VideoDecode>,
        info: spherecut_media::backend::VideoStreamInfo,
    }

    impl VideoDecode for Late {
        fn info(&self) -> &spherecut_media::backend::VideoStreamInfo {
            &self.info
        }

        fn decode_path(&self) -> &spherecut_media::backend::DecodePath {
            self.inner.decode_path()
        }

        fn seek(
            &mut self,
            target: Time,
            mode: SeekMode,
            stop: &StopToken,
        ) -> Result<SeekOutcome, MediaError> {
            self.inner.seek(target, mode, stop)
        }

        fn next_frame(
            &mut self,
            stop: &StopToken,
        ) -> Result<spherecut_media::backend::NextFrame, MediaError> {
            self.inner.next_frame(stop)
        }

        fn catch_up(&mut self, until: Option<Time>) {
            self.inner.catch_up(until);
        }

        fn take_events(&mut self) -> Vec<spherecut_media::backend::DecoderEvent> {
            self.inner.take_events()
        }

        fn stats(&self) -> spherecut_media::backend::DecodeStats {
            self.inner.stats()
        }
    }

    impl MediaBackend for LateVideo {
        fn name(&self) -> &'static str {
            "late video"
        }

        fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
            self.0.probe(path)
        }

        fn open_video(
            &self,
            path: &Path,
            req: &VideoRequest,
        ) -> Result<Box<dyn VideoDecode>, MediaError> {
            let inner = self.0.open_video(path, req)?;
            let mut info = inner.info().clone();
            // 0.2 s in the stream's ticks.
            let tb = info.time_base;
            info.origin_pts += tb.den() / (5 * tb.num());
            Ok(Box::new(Late { inner, info }))
        }

        fn open_audio(
            &self,
            path: &Path,
            req: &AudioRequest,
        ) -> Result<Box<dyn AudioDecode>, MediaError> {
            self.0.open_audio(path, req)
        }

        fn track_timing(
            &self,
            path: &Path,
            stream: usize,
        ) -> Result<Option<TrackTiming>, MediaError> {
            self.0.track_timing(path, stream)
        }
    }

    /// Review finding 5: the peaks start at the video's first frame, as
    /// the sound plays from there: a file of 0.4 s whose pictures start
    /// 0.2 s into its sound has 0.2 s of peaks, 10 at 50 a second.
    /// Control: read from the audio's first sample, as before, it has 20.
    #[test]
    fn the_peaks_start_at_the_videos_first_frame() {
        let media = media_of(file());
        let stop = AtomicBool::new(false);
        let backend = LateVideo(FfmpegBackend::new());
        let peek = make(&backend, &media, &stop).unwrap();
        let near = |n: usize| (9..=11).contains(&n);
        assert!(near(peek.wave.len()), "{} peaks", peek.wave.len());
        assert!(peek.wave.iter().all(|p| *p > 32), "{:?}", peek.wave);
        let whole = wave(&backend, &media, None, &stop).unwrap();
        must_fail("the peaks from the audio's start", near(whole.len()));
        assert!((19..=21).contains(&whole.len()), "{} peaks", whole.len());
    }

    /// Review finding 6: a job queued or running is pending, so that the
    /// window repaints until it answers; none once every file has its
    /// answer.
    #[test]
    fn peeks_are_pending_until_each_file_answers() {
        let media = media_of(file());
        let project = Project::untitled(media, spherecut_core::project::INITIAL_VIEW).unwrap();
        let mut peeks = Peeks::new(Arc::new(FfmpegBackend::new()));
        assert!(!peeks.pending(), "nothing asked for");
        peeks.poll(&project, (0, 0));
        assert!(peeks.pending(), "a file asked for");
        let start = std::time::Instant::now();
        while !peeks.settled() {
            assert!(start.elapsed().as_secs() < 20, "no answer in 20 s");
            std::thread::yield_now();
            peeks.poll(&project, (0, 0));
        }
        assert!(!peeks.pending());
        assert!(peeks.failed(project.media().first().unwrap()).is_none());
    }

    #[test]
    fn the_cache_is_in_spherecut_s_config_folder_and_none_under_smoke() {
        let var = |name: &str| (name == "XDG_CONFIG_HOME").then(|| OsString::from("/cfg"));
        assert_eq!(
            root_for(var, false),
            Some(PathBuf::from("/cfg/spherecut/timeline"))
        );
        assert_eq!(root_for(var, true), None);
    }
}
