//! The audio decoder (M1 plan sections 9.1 and 12.1, DECISIONS D35), on
//! clips synth writes: exact sample counts and rates, the tones' pitches,
//! AAC's priming gone and the audio on the video's time axis, seeks that
//! give a sequential decode's samples in MP4 and Matroska (its priming a
//! first block or a CodecDelay, and nothing from before the stream's
//! first sample handed out after a seek), a Matroska remux with every
//! sample of the MP4's, 44.1 kHz resampled to 48 kHz to the sample, mono
//! duplicated, ambiX decoded to two cardioids, the output's channels,
//! origins before and after the audio, `sync-flash-beep`'s beeps on its
//! white frames, and raw and unmixed decoding.

// Test helpers outside #[test] functions; panicking is the point here.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use spherecut_core::{FrameRate, Rational, StopToken, Time};
use spherecut_media::MediaError;
use spherecut_media::audio::{AudioFault, FfmpegAudio};
use spherecut_media::backend::{
    AudioDecode, AudioOutFormat, AudioRequest, FfmpegBackend, MediaBackend, NextAudio, NextFrame,
    VideoRequest,
};
use spherecut_synth::audio::{AMBIX_TONES_HZ, tone_level};
use spherecut_synth::media::{self, Audio, Spec};
use spherecut_testkit::control::must_fail;

const STEREO_48K: AudioOutFormat = AudioOutFormat {
    rate: 48_000,
    channels: 2,
};

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("spherecut-audio-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A small H.264 clip of `seconds` at 30 fps with `audio` at
/// `sample_rate`.
fn clip(name: &str, audio: Audio, sample_rate: u32, seconds: u32) -> PathBuf {
    let spec = Spec {
        name: name.into(),
        frames: seconds * 30,
        audio,
        sample_rate,
        ..Spec::default()
    };
    media::write(&spec, &dir(name)).unwrap()
}

fn request(out: AudioOutFormat, origin: Option<Time>) -> AudioRequest {
    AudioRequest {
        stream: None,
        out,
        origin,
        interrupt: Arc::new(AtomicBool::new(false)),
    }
}

fn open(path: &Path, out: AudioOutFormat, origin: Option<Time>) -> Box<dyn AudioDecode> {
    FfmpegBackend::default()
        .open_audio(path, &request(out, origin))
        .unwrap()
}

/// The video's clip time 0 in the file's time.
fn video_origin(path: &Path) -> Time {
    FfmpegBackend::default()
        .open_video(path, &VideoRequest::default())
        .unwrap()
        .info()
        .origin()
        .unwrap()
}

/// Chunks from the decoder's position on, up to `frames` frames (all of
/// them with `None`): the first chunk's start and the samples, checked to
/// follow on without a gap or an overlap.
fn drain(dec: &mut dyn AudioDecode, frames: Option<usize>) -> (i64, Vec<f32>) {
    let never = StopToken::never();
    let mut start = None;
    let mut next = 0;
    let mut out = Vec::new();
    loop {
        match dec.next_chunk(&never).unwrap() {
            NextAudio::Chunk(c) => {
                let ch = usize::from(c.channels);
                assert_eq!(c.data.len() % ch, 0);
                if let Some(s) = start {
                    assert_eq!(c.start, next, "chunks follow on (first at {s})");
                } else {
                    start = Some(c.start);
                }
                next = c.start + (c.data.len() / ch) as i64;
                out.extend_from_slice(&c.data);
                if frames.is_some_and(|f| out.len() / ch >= f) {
                    out.truncate(frames.unwrap() * ch);
                    break;
                }
            }
            NextAudio::End => break,
            NextAudio::Stopped => panic!("stopped with a token that never stops"),
        }
    }
    (start.unwrap_or(0), out)
}

fn channel(data: &[f32], channels: usize, c: usize) -> Vec<f32> {
    data.iter().skip(c).step_by(channels).copied().collect()
}

/// A tone's pitch from its upward zero crossings over `samples`.
fn pitch(samples: &[f32], rate: u32) -> f64 {
    let ups = samples
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    ups as f64 * f64::from(rate) / samples.len() as f64
}

fn energy(samples: &[f32]) -> f64 {
    samples.iter().map(|&x| f64::from(x) * f64::from(x)).sum()
}

#[test]
fn sample_counts_are_exact() {
    for (name, audio, rate) in [
        ("count-stereo-48", Audio::Stereo, 48_000),
        ("count-mono-48", Audio::Mono, 48_000),
        ("count-stereo-441", Audio::Stereo, 44_100),
    ] {
        let path = clip(name, audio, rate, 2);
        let mut dec = open(&path, STEREO_48K, Some(video_origin(&path)));
        assert_eq!(dec.info().rate, rate, "{name}");
        assert_eq!(dec.info().start, Time::ZERO, "{name}");
        let (start, data) = drain(dec.as_mut(), None);
        assert_eq!(start, 0, "{name}");
        assert_eq!(data.len() / 2, 96_000, "{name}: 2 s at 48 kHz");
    }
}

#[test]
fn the_tones_are_440_and_660_hz() {
    let path = clip("pitch", Audio::Stereo, 48_000, 2);
    let mut dec = open(&path, STEREO_48K, None);
    let (_, data) = drain(dec.as_mut(), None);
    let middle = &data[48_000..2 * 72_000];
    let (l, r) = (channel(middle, 2, 0), channel(middle, 2, 1));
    assert!(
        (pitch(&l, 48_000) - 440.0).abs() < 2.0,
        "{}",
        pitch(&l, 48_000)
    );
    assert!(
        (pitch(&r, 48_000) - 660.0).abs() < 2.0,
        "{}",
        pitch(&r, 48_000)
    );
}

#[test]
fn forty_four_one_khz_resamples_to_exactly_ten_seconds_at_48() {
    let path = clip("resample-10s", Audio::Stereo, 44_100, 10);
    let mut dec = open(&path, STEREO_48K, Some(video_origin(&path)));
    let (start, data) = drain(dec.as_mut(), None);
    assert_eq!(start, 0);
    assert_eq!(data.len() / 2, 480_000);
    let l = channel(&data[2 * 48_000..2 * 432_000], 2, 0);
    assert!(
        (pitch(&l, 48_000) - 440.0).abs() < 1.0,
        "{}",
        pitch(&l, 48_000)
    );
}

/// AAC's encoder delays its output by 1024 samples, which the MP4's edit
/// list and libavcodec take away again: the samples come out where the
/// source put them, on the video's axis, to the sample.
#[test]
fn priming_is_gone_and_the_audio_starts_on_the_video_axis() {
    let path = clip("priming", Audio::Stereo, 48_000, 2);
    assert_eq!(video_origin(&path), Time::ZERO);
    let mut dec = open(&path, STEREO_48K, Some(video_origin(&path)));
    let (start, data) = drain(dec.as_mut(), None);
    assert_eq!(start, 0);
    let source = &spherecut_synth::audio::stereo(48_000, 96_000)[0];
    let decoded = channel(&data, 2, 0);
    // The tone fades in from sample 0, so its first loud sample places
    // it; a tone repeats every period, so the lag is then searched only
    // within a period of 440 Hz.
    let loud = |s: &[f32]| s.iter().position(|x| x.abs() > 0.05).unwrap() as i64;
    assert!(
        (loud(&decoded) - loud(source)).abs() <= 3,
        "{} {}",
        loud(&decoded),
        loud(source)
    );
    let correlation = |lag: i64| -> f64 {
        (2000..90_000i64)
            .map(|i| f64::from(decoded[i as usize]) * f64::from(source[(i + lag) as usize]))
            .sum()
    };
    let best = (-50..=50).max_by(|&a, &b| correlation(a).total_cmp(&correlation(b)));
    assert_eq!(best, Some(0));
}

/// Seeks in the MP4 and in two Matroska copies, which hold AAC's priming
/// two ways ([`Priming`](spherecut_media::encode::Priming)): as samples
/// before the video's first frame and no CodecDelay, as FFmpeg before
/// 9.0 copies it from an MP4, and as the track's CodecDelay, as 9.0
/// copies it. FFmpeg's Matroska demuxer takes a CodecDelay's priming away
/// at open but not after a seek (8.1's and 9.0's do; 6.1's and 7.1's read
/// the CodecDelay and take nothing away), so that a seek near the start
/// decodes samples from before the stream's first. On any FFmpeg the
/// copy without one is also opened that way ([`AudioFault`]), and so is
/// the copy with one where the demuxer took nothing away; the controls
/// hand those samples out, from each copy.
#[test]
fn a_seek_gives_a_sequential_decodes_samples() {
    for (name, rate) in [("seek-48", 48_000), ("seek-441", 44_100)] {
        let path = clip(name, Audio::Stereo, rate, 3);
        let d = dir(&format!("{name}-mkv"));
        let mkv = media::remux_to_mkv_primed(&path, &d.join(format!("{name}.mkv")), 0).unwrap();
        let delayed =
            media::remux_to_mkv_primed(&path, &d.join(format!("{name}-delay.mkv")), 1024).unwrap();
        // 1024 samples in nanoseconds, rounded as FFmpeg's muxer rounds.
        let delay_ns = (1024 * 1_000_000_000 + u64::from(rate) / 2) / u64::from(rate);
        assert_eq!(codec_delay_ns(&mkv), None, "{name}");
        assert_eq!(codec_delay_ns(&delayed), Some(delay_ns), "{name}");

        let mut dec = open_at_origin(&path);
        assert_eq!(
            dec.info().start,
            Time::ZERO,
            "{name}: the edit list's start"
        );
        seek_parity(dec.as_mut(), &path).unwrap();

        // Starts in output samples: Matroska's milliseconds put the one
        // after the priming within a sample of 0, not on it, at 44.1 kHz.
        let mut dec = open_at_origin(&mkv);
        let block = at_48k(dec.info().start);
        assert!(block <= -1000, "{name}: the priming block at {block}");
        seek_parity(dec.as_mut(), &mkv).unwrap();

        let mut dec = open_at_origin(&delayed);
        let start = at_48k(dec.info().start);
        match avformat_major() {
            60 => assert_eq!(start, block, "{name}: 6.1 keeps the CodecDelay's priming"),
            62.. => assert_eq!(
                start, 0,
                "{name}: the CodecDelay's priming taken away at open"
            ),
            _ => {}
        }
        seek_parity(dec.as_mut(), &delayed).unwrap();

        let dropped = AudioFault {
            frames_dropped_at_open: 1,
            ..AudioFault::default()
        };
        let mut dec = open_faulted(&mkv, dropped);
        let opened = at_48k(dec.info().start);
        assert_eq!(opened, 0, "{name}: the priming dropped at open");
        seek_parity(&mut dec, &mkv).unwrap();

        // The CodecDelay copy as 8.1's and 9.0's demuxers open it: where
        // this FFmpeg's took nothing away at open (6.1's), the open drops
        // the priming block.
        let delay_dropped = if start == 0 {
            AudioFault::default()
        } else {
            dropped
        };
        if start != 0 {
            let mut dec = open_faulted(&delayed, delay_dropped);
            let opened = at_48k(dec.info().start);
            assert_eq!(
                opened, 0,
                "{name}: the CodecDelay's priming dropped at open"
            );
            seek_parity(&mut dec, &delayed).unwrap();
        }

        // The controls: the same decodes, handing out what a seek decodes
        // from before the stream's first sample, give the priming where a
        // seek before the start must give silence.
        for (what, path, fault) in [
            ("the priming handed out", &mkv, dropped),
            (
                "the CodecDelay's priming handed out",
                &delayed,
                delay_dropped,
            ),
        ] {
            let kept = AudioFault {
                keeps_samples_before_first: true,
                ..fault
            };
            let mut dec = open_faulted(path, kept);
            let e = must_fail(what, seek_parity(&mut dec, path));
            assert!(
                e.contains("not silent before the stream's first sample, 0:"),
                "{e}"
            );
        }
    }
}

/// `t` in output samples at 48 kHz.
fn at_48k(t: Time) -> i64 {
    (t.to_secs_f64() * 48_000.0).round() as i64
}

/// libavformat's major version: 60 for FFmpeg 6.1, 61 for 7.1, 62 for
/// 8.1 and 63 for 9.0.
fn avformat_major() -> u32 {
    spherecut_media::ff::format::version() >> 16
}

/// The CodecDelay of the first of a Matroska file's tracks that has one,
/// in nanoseconds, read from its EBML elements (Segment, Tracks,
/// TrackEntry, CodecDelay) rather than through FFmpeg, whose demuxers
/// read it differently.
fn codec_delay_ns(path: &Path) -> Option<u64> {
    let b = std::fs::read(path).unwrap();
    // An EBML variable-length number at `at`: its length and its value,
    // with the length marker for an ID and without it for a size.
    let vint = |at: usize, id: bool| {
        let len = b[at].leading_zeros() as usize + 1;
        let first = if id {
            b[at]
        } else {
            b[at] & (0xFF_u16 >> len) as u8
        };
        let v = b[at + 1..at + len]
            .iter()
            .fold(u64::from(first), |v, &x| v << 8 | u64::from(x));
        (len, v)
    };
    // The data of each child of the element whose data is `from..to`,
    // with its ID; a size of all ones (unknown) runs to `to`.
    let children = |from: usize, to: usize| {
        let mut out = Vec::new();
        let mut at = from;
        while at < to {
            let (n, id) = vint(at, true);
            let (m, size) = vint(at + n, false);
            let start = at + n + m;
            let end = if size == (1 << (7 * m)) - 1 {
                to
            } else {
                start + size as usize
            };
            out.push((id, start, end.min(to)));
            at = end;
        }
        out
    };
    let child = |id: u64, (from, to): (usize, usize)| {
        children(from, to)
            .into_iter()
            .filter(move |c| c.0 == id)
            .map(|c| (c.1, c.2))
    };
    let segment = child(0x1853_8067, (0, b.len())).next().unwrap();
    let tracks = child(0x1654_AE6B, segment).next().unwrap();
    child(0xAE, tracks)
        .flat_map(|entry| child(0x56AA, entry))
        .map(|(from, to)| b[from..to].iter().fold(0, |v, &x| v << 8 | u64::from(x)))
        .next()
}

/// `path` opened with `fault`, at its video's clip time 0, at 48 kHz
/// stereo.
fn open_faulted(path: &Path, fault: AudioFault) -> FfmpegAudio {
    let req = request(STEREO_48K, Some(video_origin(path)));
    FfmpegAudio::open_faulted(path, &req, fault).unwrap()
}

/// `path` opened at its video's clip time 0, at 48 kHz stereo.
fn open_at_origin(path: &Path) -> Box<dyn AudioDecode> {
    open(path, STEREO_48K, Some(video_origin(path)))
}

/// Seeks into `path`, opened as `dec`: each gives the samples a decode
/// from the start gives, from the seek's sample on, a seek before the
/// start gives silence before the stream's first sample, and one past the
/// end gives none.
fn seek_parity(dec: &mut dyn AudioDecode, path: &Path) -> Result<(), String> {
    let name = path.file_name().unwrap().to_string_lossy();
    let (first, all) = drain(dec, None);
    if first != 0 {
        return Err(format!("{name}: the decode starts at {first}"));
    }
    let never = StopToken::never();
    for at in [
        Time::seconds(Rational::new(1, 10).unwrap()),
        Time::seconds(Rational::new(1, 2).unwrap()),
        Time::seconds(Rational::new(1_234_567, 1_000_000).unwrap()),
        Time::seconds(Rational::new(1001, 30_000).unwrap()),
        Time::from_secs(2),
    ] {
        dec.seek(at, &never).unwrap();
        let (start, data) = drain(dec, Some(9600));
        let want = (at.to_secs_f64() * 48_000.0).round() as i64;
        if start != want {
            return Err(format!("{name} at {at:?}: starts at {start}, not {want}"));
        }
        let from = start as usize * 2;
        let worst = data
            .iter()
            .zip(&all[from..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        if worst > 1e-6 {
            return Err(format!("{name} at {at:?}: off by {worst}"));
        }
        if data.len() != 9600 * 2 {
            return Err(format!("{name} at {at:?}: {} samples", data.len() / 2));
        }
    }
    // Before the start, the samples before the stream's first are
    // silence (the stream's first is before 0 in a Matroska copy whose
    // priming is its first block); past the end there are none.
    dec.seek(Time::seconds(Rational::new(-1, 10).unwrap()), &never)
        .unwrap();
    let (start, data) = drain(dec, Some(9600));
    if start != -4800 {
        return Err(format!("{name} from before 0: starts at {start}"));
    }
    let first = at_48k(dec.info().start);
    let silent = (first.clamp(-4800, 0) + 4800) as usize;
    if let Some(i) = data[..silent * 2].iter().position(|&x| x != 0.0) {
        return Err(format!(
            "{name} from before 0: not silent before the stream's first sample, {first}: \
             {} at output sample {}",
            data[i],
            i as i64 / 2 - 4800
        ));
    }
    let worst = data[4800 * 2..]
        .iter()
        .zip(&all)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    if worst > 1e-6 {
        return Err(format!("{name} from before 0: off by {worst}"));
    }
    dec.seek(Time::from_secs(5), &never).unwrap();
    if !matches!(dec.next_chunk(&never).unwrap(), NextAudio::End) {
        return Err(format!("{name}: samples past the end"));
    }
    Ok(())
}

#[test]
fn mono_is_duplicated() {
    let path = clip("mono", Audio::Mono, 48_000, 1);
    let mut dec = open(&path, STEREO_48K, None);
    assert_eq!(dec.info().channels, 1);
    let (_, data) = drain(dec.as_mut(), None);
    assert!(data.as_chunks::<2>().0.iter().all(|f| f[0] == f[1]));
    let l = channel(&data[9600..86_400], 2, 0);
    assert!((pitch(&l, 48_000) - 440.0).abs() < 2.0);
}

/// 5.1 is mixed down by swresample's default matrix: the front pair's
/// tones stay on their sides.
#[test]
fn surround_is_mixed_down_to_stereo() {
    let path = clip("surround", Audio::Surround, 48_000, 1);
    let mut dec = open(&path, STEREO_48K, None);
    assert_eq!(dec.info().channels, 6);
    let (_, data) = drain(dec.as_mut(), None);
    assert_eq!(data.len(), 48_000 * 2);
    let middle = &data[9600..86_400];
    let (l, r) = (channel(middle, 2, 0), channel(middle, 2, 1));
    assert!(
        (pitch(&l, 48_000) - 440.0).abs() < 2.0,
        "{}",
        pitch(&l, 48_000)
    );
    assert!(
        (pitch(&r, 48_000) - 660.0).abs() < 2.0,
        "{}",
        pitch(&r, 48_000)
    );
}

/// Raw decoding (a1-plan amendment 11) keeps every channel at the
/// stream's own rate: 5.1 is six channels, the tones in the first two and
/// silence in the rest; 44.1 kHz stays 44.1 kHz; and ambiX stays four
/// channels, W loudest.
#[test]
fn raw_keeps_every_channel_at_the_streams_rate() {
    let path = clip("raw-surround", Audio::Surround, 48_000, 1);
    let mut dec = FfmpegAudio::open_raw(&path, &request(STEREO_48K, None)).unwrap();
    assert_eq!((dec.info().rate, dec.info().channels), (48_000, 6));
    let (_, data) = drain(&mut dec, None);
    assert_eq!(data.len(), 48_000 * 6);
    let middle = &data[9600 * 6..86_400 * 3];
    assert!((pitch(&channel(middle, 6, 0), 48_000) - 440.0).abs() < 2.0);
    assert!((pitch(&channel(middle, 6, 1), 48_000) - 660.0).abs() < 2.0);
    for c in 2..6 {
        let e = energy(&channel(middle, 6, c));
        assert!(e < 1e-6, "channel {c}: {e}");
    }

    let path = clip("raw-441", Audio::Stereo, 44_100, 2);
    let mut dec = FfmpegAudio::open_raw(&path, &request(STEREO_48K, None)).unwrap();
    assert_eq!((dec.info().rate, dec.info().channels), (44_100, 2));
    let (_, data) = drain(&mut dec, None);
    assert_eq!(data.len() / 2, 88_200, "2 s at 44.1 kHz");
    let l = channel(&data[44_100..88_200], 2, 0);
    assert!((pitch(&l, 44_100) - 440.0).abs() < 2.0);

    let ambix = Spec {
        name: "raw-ambix".into(),
        frames: 30,
        audio: Audio::AmbiX {
            azimuth: 90,
            elevation: 0,
        },
        spherical: true,
        ..Spec::default()
    };
    let path = media::write(&ambix, &dir(&ambix.name)).unwrap();
    let mut dec = FfmpegAudio::open_raw(&path, &request(STEREO_48K, None)).unwrap();
    assert_eq!(dec.info().channels, 4);
    let (_, data) = drain(&mut dec, None);
    // A source at +90° is all W and Y (ACN 0 and 1), with nothing in Z
    // or X.
    let e: Vec<f64> = (0..4).map(|c| energy(&channel(&data, 4, c))).collect();
    assert!(e[1] > e[0] * 0.5, "{e:?}");
    assert!(e[2] < e[0] * 0.01 && e[3] < e[0] * 0.01, "{e:?}");
}

/// Unmixed decoding (an export's ambiX, m2-plan amendment 2 item 27) is
/// raw at the output's rate: 44.1 kHz ambiX comes out as four channels
/// at 48 kHz, each with its own tone.
#[test]
fn unmixed_keeps_every_channel_at_the_outputs_rate() {
    let spec = Spec {
        name: "unmixed-441".into(),
        frames: 60,
        audio: Audio::AmbiXTones,
        sample_rate: 44_100,
        spherical: true,
        ..Spec::default()
    };
    let path = media::write(&spec, &dir(&spec.name)).unwrap();
    let mut dec = FfmpegAudio::open_unmixed(&path, &request(STEREO_48K, None)).unwrap();
    assert_eq!((dec.info().rate, dec.info().channels), (44_100, 4));
    assert!(dec.info().ambisonic);
    let (_, data) = drain(&mut dec, None);
    assert_eq!(data.len(), 96_000 * 4, "2 s at 48 kHz");
    // A second from the middle: a whole number of each tone's cycles.
    let middle = &data[24_000 * 4..72_000 * 4];
    for c in 0..4 {
        let ch = channel(middle, 4, c);
        for (t, &f) in AMBIX_TONES_HZ.iter().enumerate() {
            let level = tone_level(&ch, 48_000, f);
            if t == c {
                assert!((level - 0.25).abs() < 0.01, "channel {c}: {level}");
            } else {
                assert!(level < 0.005, "channel {c} has {f} Hz: {level}");
            }
        }
    }
}

/// A source at azimuth +90° is on the left, where the left cardioid
/// points, and one at -90° on the right.
#[test]
fn ambix_decodes_to_two_cardioids() {
    for (azimuth, louder) in [(90, 0), (-90, 1)] {
        let name = format!("ambix-{azimuth}");
        let path = clip(
            &name,
            Audio::AmbiX {
                azimuth,
                elevation: 0,
            },
            48_000,
            1,
        );
        // The SA3D box comes with spherical metadata only.
        let spherical = Spec {
            name: format!("{name}-tagged"),
            frames: 30,
            audio: Audio::AmbiX {
                azimuth,
                elevation: 0,
            },
            spherical: true,
            ..Spec::default()
        };
        let tagged = media::write(&spherical, &dir(&spherical.name)).unwrap();
        let mut dec = open(&tagged, STEREO_48K, None);
        assert!(dec.info().ambisonic, "{name}");
        let (_, data) = drain(dec.as_mut(), None);
        let (l, r) = (energy(&channel(&data, 2, 0)), energy(&channel(&data, 2, 1)));
        let ratio = if louder == 0 { l / r } else { r / l };
        assert!(ratio > 4.0, "{name}: L {l}, R {r}");
        // Without SA3D the four channels are 4.0 surround, mixed down by
        // swresample: not ambiX.
        let dec = open(&path, STEREO_48K, None);
        assert!(!dec.info().ambisonic, "{name}");
    }
}

#[test]
fn the_output_has_the_devices_channels() {
    let path = clip("channels", Audio::Stereo, 48_000, 1);
    let (_, stereo) = drain(open(&path, STEREO_48K, None).as_mut(), None);
    let one = AudioOutFormat {
        rate: 48_000,
        channels: 1,
    };
    let (_, mono) = drain(open(&path, one, None).as_mut(), None);
    assert_eq!(mono.len() * 2, stereo.len());
    for (m, s) in mono.iter().zip(stereo.as_chunks::<2>().0) {
        assert!((m - 0.5 * (s[0] + s[1])).abs() <= 1e-7);
    }
    let six = AudioOutFormat {
        rate: 48_000,
        channels: 6,
    };
    let (_, wide) = drain(open(&path, six, None).as_mut(), None);
    assert_eq!(wide.len(), stereo.len() * 3);
    for (w, s) in wide
        .as_chunks::<6>()
        .0
        .iter()
        .zip(stereo.as_chunks::<2>().0)
    {
        assert_eq!(&w[..2], s);
        assert!(w[2..].iter().all(|&x| x == 0.0));
    }
}

/// Clip time 0 is the video's: audio from before it is dropped, and audio
/// that starts after it is led by silence.
#[test]
fn audio_before_clip_time_0_is_dropped_and_audio_after_it_led_by_silence() {
    let path = clip("origins", Audio::Stereo, 48_000, 2);
    let (_, all) = drain(open(&path, STEREO_48K, None).as_mut(), None);
    let half = Time::seconds(Rational::new(1, 2).unwrap());
    let mut late = open(&path, STEREO_48K, Some(half));
    assert_eq!(
        late.info().start,
        Time::seconds(Rational::new(-1, 2).unwrap())
    );
    let (start, data) = drain(late.as_mut(), None);
    assert_eq!(start, 0);
    assert_eq!(data, all[24_000 * 2..]);
    let early = Time::seconds(Rational::new(-1, 2).unwrap());
    let mut early = open(&path, STEREO_48K, Some(early));
    assert_eq!(early.info().start, half);
    let (start, data) = drain(early.as_mut(), None);
    assert_eq!(start, 0);
    assert!(data[..24_000 * 2].iter().all(|&x| x == 0.0));
    assert_eq!(&data[24_000 * 2..], &all[..]);
}

#[test]
fn a_file_without_audio_has_no_stream() {
    let path = clip("silent", Audio::None, 48_000, 1);
    let e = FfmpegBackend::default()
        .open_audio(&path, &request(STEREO_48K, None))
        .unwrap_err();
    assert!(
        matches!(e, MediaError::NoStream { kind: "audio", .. }),
        "{e}"
    );
    assert_eq!(e.code(), "no_stream");
}

/// Matroska keeps times to the millisecond: a remux's samples are the
/// MP4's, every one from its first on, placed on the clip's axis within
/// a millisecond of where the MP4 puts them, and it ends where its last
/// block's duration says, since it has no count of AAC's padding. Each
/// is decoded at its own rate, so that no resampler's phase is between
/// them.
#[test]
fn a_matroska_remux_decodes_as_the_mp4_does_within_a_millisecond() {
    for (name, rate) in [("mkv-48", 48_000), ("mkv-441", 44_100)] {
        let out = AudioOutFormat { rate, channels: 2 };
        let path = clip(name, Audio::Stereo, rate, 2);
        let mkv = media::remux_to_mkv(&path, &dir(&format!("{name}-remux"))).unwrap();
        let (s0, mp4) = drain(open(&path, out, Some(video_origin(&path))).as_mut(), None);
        let (s1, data) = drain(open(&mkv, out, Some(video_origin(&mkv))).as_mut(), None);
        assert_eq!((s0, s1), (0, 0), "{name}");
        let (l0, l1) = (channel(&mp4, 2, 0), channel(&data, 2, 0));
        // Every sample both have, at one lag: none lost or repeated.
        let off = |lag: i64| {
            let to = (l1.len() as i64).min(l0.len() as i64 - lag);
            ((-lag).max(0)..to)
                .map(|i| (l1[i as usize] - l0[(i + lag) as usize]).abs())
                .fold(0.0f32, f32::max)
        };
        let ms = i64::from(rate) / 1000;
        let lag = (-ms..=ms).find(|&lag| off(lag) <= 1e-6);
        assert!(lag.is_some(), "{name}: no lag within 1 ms matches");
        assert!(
            l1.len().abs_diff(l0.len()) <= 1024 + ms as usize,
            "{name}: {} {}",
            l1.len(),
            l0.len()
        );
    }
}

/// `sync-flash-beep`: each beep starts within 1 ms of the white frame it
/// goes with, measured from what the decoders give.
#[test]
fn sync_flash_beep_beeps_on_its_white_frames() {
    let spec = media::sync_flash_beep();
    assert_eq!(spec.rate, FrameRate::FPS_29_97);
    assert_eq!(spec.white.len(), 10);
    let path = media::write(&spec, &dir("sync")).unwrap();
    let never = StopToken::never();
    let mut video = FfmpegBackend::default()
        .open_video(&path, &VideoRequest::default())
        .unwrap();
    let origin = video.info().origin().unwrap();
    let mut times = Vec::new();
    let mut index = 0u32;
    while let NextFrame::Frame(f) = video.next_frame(&never).unwrap() {
        if spec.white.contains(&index) {
            times.push(f.time.to_secs_f64());
        }
        index += 1;
    }
    assert_eq!(index, spec.frames);
    assert_eq!(times.len(), spec.white.len());
    let mut audio = open(&path, STEREO_48K, Some(origin));
    let (start, data) = drain(audio.as_mut(), None);
    assert_eq!(start, 0);
    let l = channel(&data, 2, 0);
    for (k, &t) in times.iter().enumerate() {
        // The first sample past a fifth of the beep's amplitude, looking
        // from 0.3 s before the frame.
        let from = ((t - 0.3).max(0.0) * 48_000.0) as usize;
        let onset = l[from..]
            .iter()
            .position(|&x| x.abs() > 0.1)
            .map(|i| (from + i) as f64 / 48_000.0)
            .unwrap();
        assert!(
            (onset - t).abs() <= 0.001,
            "beep {k}: at {onset:.5} s, its frame at {t:.5} s"
        );
        assert!(
            t >= k as f64 - 1.0 / 29.97 && t <= k as f64,
            "frame {k} at {t}"
        );
    }
}
