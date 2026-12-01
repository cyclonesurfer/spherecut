//! The export's audio (M2 plan section 8.5, amendment 2 items 7 and 27):
//! AAC from the trim's start to its end, to within a sample, with the
//! edit list that says so in a movie timescale of 48 kHz; the source's
//! own AAC or PCM packets copied and cut as exactly, at the source's rate;
//! what can't be copied exactly encoded again or refused; ambiX kept as
//! four channels in order with its `SA3D` box; and no track when there
//! is no audio or none is asked for.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::{Scratch, clip, export, open, project, run, secs, try_export, with_audio};
use spherecut_core::cancel::StopToken;
use spherecut_core::project::{
    Aspect, AudioChoice, Codec, Edit as ProjectEdit, EncoderChoice, ExportSettings, Orientation,
    Output, Quality, Range, Stabilize, StabilizeMode,
};
use spherecut_core::time::{FrameRate, Time};
use spherecut_export::{AudioReport, ExportError, ExportJob, Warning, warning};
use spherecut_media::audio::FfmpegAudio;
use spherecut_media::backend::{AudioDecode, AudioOutFormat, AudioRequest, NextAudio};
use spherecut_media::encode::{
    AudioSettings, ColorTags, Mp4Writer, PixelLayout, VideoSettings, has_encoder,
};
use spherecut_media::inject::{EntryEdit, TrackKind};
use spherecut_media::mp4::{self, Edit};
use spherecut_media::packets::{NextPacket, PacketReader};
use spherecut_media::probe::{self, StreamKind};
use spherecut_media::spherical::{StereoMode, write};
use spherecut_sphere::orient::Ypr;
use spherecut_synth::Pattern;
use spherecut_synth::audio::{AMBIX_TONES_HZ, ambix_direction, tone_level};
use spherecut_synth::insv::{self, InsvAudio, InsvSpec, Records};
use spherecut_synth::lens::{compose, x5_like, x5_like_planted};
use spherecut_synth::media as synth_media;
use spherecut_synth::media::{Audio, AudioCodec, Spec};
use spherecut_synth::project::{StitchFixture, moving_spec, stitch_fixture_of};
use spherecut_testkit::control::must_fail;

const FLAT_1080: Output = Output::Flat {
    aspect: Aspect::Wide,
    short_side: 1080,
};

const SPHERE_4K: Output = Output::Equirect {
    width: 3840,
    orientation: Orientation::IDENTITY,
};

/// 2 s of the grid at 30 fps, 1024×512, with `audio` as AAC at 48 kHz.
fn source(name: &str, audio: Audio) -> std::path::PathBuf {
    source_as(name, audio, AudioCodec::Aac, 48_000)
}

/// [`source`], with the audio coded as `codec` at `rate`.
fn source_as(name: &str, audio: Audio, codec: AudioCodec, rate: u32) -> std::path::PathBuf {
    clip(&Spec {
        name: name.into(),
        pattern: Pattern::Grid,
        width: 1024,
        height: 512,
        rate: FrameRate::FPS_30,
        frames: 60,
        audio,
        audio_codec: codec,
        sample_rate: rate,
        spherical: true,
        ..Spec::default()
    })
}

/// The largest difference between `a` and `b`, sample by sample, over
/// the shorter.
fn worst_difference(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max)
}

/// The sizes of the packets of stream `index` that the demuxer shows and
/// that cover a tick from `from` to `to` (not included).
fn packet_sizes(path: &Path, index: usize, from: i64, to: i64) -> Vec<usize> {
    let mut r = PacketReader::open(path, index, Arc::new(AtomicBool::new(false))).unwrap();
    let mut out = Vec::new();
    loop {
        match r.next_packet() {
            NextPacket::Packet(p) => {
                let pts = p.pts.unwrap();
                if pts + p.duration > from && pts < to {
                    out.push(p.size);
                }
            }
            NextPacket::End { damaged } => {
                assert!(!damaged, "{} is damaged", path.display());
                return out;
            }
            NextPacket::Stopped => panic!("stopped"),
        }
    }
}

/// Every channel of `path`'s audio from clip time `from` to the end,
/// planar: stereo at 48 kHz, or `raw`, the stream's own channels. Clip
/// time 0 is the video's first frame.
fn decode(path: &Path, raw: bool, from: Time) -> Vec<Vec<f32>> {
    let origin = open(path).info().origin().unwrap();
    let req = AudioRequest {
        stream: None,
        out: AudioOutFormat {
            rate: 48_000,
            channels: 2,
        },
        origin: Some(origin),
        interrupt: Arc::new(AtomicBool::new(false)),
    };
    let mut dec = if raw {
        FfmpegAudio::open_raw(path, &req).unwrap()
    } else {
        FfmpegAudio::open(path, &req).unwrap()
    };
    let stop = StopToken::never();
    dec.seek(from, &stop).unwrap();
    let channels = if raw {
        usize::from(dec.info().channels)
    } else {
        2
    };
    let mut out = vec![Vec::new(); channels];
    loop {
        match dec.next_chunk(&stop).unwrap() {
            NextAudio::Chunk(c) => {
                for (i, v) in c.data.iter().enumerate() {
                    out[i % channels].push(*v);
                }
            }
            NextAudio::End => break,
            NextAudio::Stopped => panic!("stopped"),
        }
    }
    out
}

/// The lag, from −`max` to `max` samples, at which `b` matches `a` best,
/// and the normalized correlation there.
fn best_lag(a: &[f32], b: &[f32], max: i64) -> (i64, f64) {
    let n = a.len().min(b.len()) as i64 - 2 * max;
    assert!(n > 1000, "too little audio to compare");
    (-max..=max)
        .map(|lag| {
            let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
            for i in max..max + n {
                let (x, y) = (f64::from(a[i as usize]), f64::from(b[(i + lag) as usize]));
                ab += x * y;
                aa += x * x;
                bb += y * y;
            }
            (lag, ab / (aa * bb).sqrt().max(1e-12))
        })
        .fold((0, f64::MIN), |best, c| if c.1 > best.1 { c } else { best })
}

/// The audio track's edit list and the movie's timescale.
fn audio_edits(path: &Path) -> (Vec<Edit>, u32) {
    let tree = mp4::read(&mut std::fs::File::open(path).unwrap()).unwrap();
    let trak = tree
        .tracks()
        .find(|t| mp4::handler_type(t).is_some_and(|h| h.0 == *b"soun"))
        .expect("an audio track");
    (
        mp4::edit_list(trak).expect("an edit list"),
        mp4::movie_timescale(&tree).unwrap(),
    )
}

fn audio_streams(path: &Path) -> Vec<probe::StreamInfo> {
    probe::probe(path)
        .unwrap()
        .streams
        .into_iter()
        .filter(|s| s.kind == StreamKind::Audio)
        .collect()
}

#[test]
fn stereo_aac_starts_and_ends_within_a_sample_of_the_trim() {
    let src = source("audio-stereo", Audio::Stereo);
    let scratch = Scratch::new("audio-stereo");
    // On no frame, sample or AAC packet boundary.
    let trim = Range {
        start: secs(51_234, 100_000),
        end: secs(108_111, 100_000),
    };
    let mut p = project(&src, trim, FLAT_1080, Codec::H264, 0.0);
    with_audio(&mut p, AudioChoice::Aac);
    let out = scratch.0.join("stereo.mp4");
    let report = export(&p, &out);
    // round(1.08111 × 48000) − round(0.51234 × 48000) = 51893 − 24592.
    let samples = 27_301;
    assert_eq!(
        report.audio,
        Some(AudioReport {
            stream: 1,
            encoder: "aac",
            codec: "aac".into(),
            rate: 48_000,
            channels: 2,
            ambix: false,
            samples,
        })
    );
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    // The edit shows exactly the trim's samples, after the priming.
    let (edits, timescale) = audio_edits(&out);
    assert_eq!(timescale, 48_000);
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!(edits[0].duration, samples);
    assert_eq!(edits[0].media_time, 1024, "AAC's priming");

    // Decoded, it is that long, and lines up with the source from the
    // trim's start: the lag of the best match is 0.
    let got = decode(&out, false, Time::ZERO);
    let n = got[0].len() as i64;
    assert!(
        (n - samples as i64).abs() <= 1,
        "{n} samples, want {samples}"
    );
    let want = decode(&src, false, trim.start);
    for ch in 0..2 {
        let (lag, r) = best_lag(&got[ch], &want[ch], 20);
        assert!(lag.abs() <= 1, "channel {ch}: best lag {lag} (r {r:.4})");
        assert!(r > 0.99, "channel {ch}: correlation {r:.4}");
    }
}

#[test]
fn ambix_in_a_360_export_stays_four_channels_in_order() {
    let src = source("audio-ambix-tones", Audio::AmbiXTones);
    let scratch = Scratch::new("audio-ambix");
    let trim = Range {
        start: secs(1, 4),
        end: secs(11, 20),
    };
    let mut p = project(&src, trim, SPHERE_4K, Codec::Hevc, 0.0);
    with_audio(&mut p, AudioChoice::Aac);
    let out = scratch.0.join("ambix.mp4");
    let report = export(&p, &out);
    let a = report.audio.unwrap();
    assert_eq!((a.channels, a.ambix, a.samples), (4, true, 14_400));

    let streams = audio_streams(&out);
    assert_eq!(streams.len(), 1);
    let sa3d = streams[0].spherical.spatial_audio.as_ref().expect("SA3D");
    assert!(sa3d.is_ambix() && sa3d.ambisonic_order == 1, "{sa3d:?}");

    // Each channel holds its own tone and not the others'.
    let got = decode(&out, true, Time::ZERO);
    assert_eq!(got.len(), 4);
    for (ch, samples) in got.iter().enumerate() {
        let levels: Vec<f64> = AMBIX_TONES_HZ
            .iter()
            .map(|&f| tone_level(samples, 48_000, f))
            .collect();
        let own = levels[ch];
        assert!((own - 0.25).abs() < 0.02, "channel {ch}: {levels:?}");
        for (other, &l) in levels.iter().enumerate() {
            if other != ch {
                assert!(l < own / 30.0, "channel {ch} has tone {other}: {levels:?}");
            }
        }
    }
}

#[test]
fn ambix_in_a_flat_export_is_heard_as_stereo() {
    let src = source("audio-ambix-tones", Audio::AmbiXTones);
    let scratch = Scratch::new("audio-ambix-flat");
    let trim = Range {
        start: Time::ZERO,
        end: secs(3, 10),
    };
    let mut p = project(&src, trim, FLAT_1080, Codec::H264, 0.0);
    with_audio(&mut p, AudioChoice::Aac);
    let out = scratch.0.join("flat.mp4");
    let a = export(&p, &out).audio.unwrap();
    assert_eq!((a.channels, a.ambix), (2, false));
    let streams = audio_streams(&out);
    assert!(streams[0].spherical.spatial_audio.is_none());
    // L = (W + Y) / 2 and R = (W − Y) / 2: W's tone in both, Y's in
    // both with opposite signs, nothing of Z or X.
    let got = decode(&out, true, Time::ZERO);
    for samples in &got {
        let level = |i: usize| tone_level(samples, 48_000, AMBIX_TONES_HZ[i]);
        assert!((level(0) - 0.125).abs() < 0.02, "W {}", level(0));
        assert!((level(1) - 0.125).abs() < 0.02, "Y {}", level(1));
        assert!(
            level(2) < 0.005 && level(3) < 0.005,
            "Z {}, X {}",
            level(2),
            level(3)
        );
    }
}

#[test]
fn no_audio_asked_for_or_none_there_makes_no_track() {
    let scratch = Scratch::new("audio-none");
    let trim = Range {
        start: Time::ZERO,
        end: secs(1, 5),
    };
    let src = source("audio-stereo", Audio::Stereo);
    let mut p = project(&src, trim, FLAT_1080, Codec::H264, 0.0);
    with_audio(&mut p, AudioChoice::None);
    let out = scratch.0.join("none.mp4");
    let report = export(&p, &out);
    assert_eq!(report.audio, None);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(audio_streams(&out).is_empty());

    let silent = source("audio-silent", Audio::None);
    let mut p = project(&silent, trim, FLAT_1080, Codec::H264, 0.0);
    with_audio(&mut p, AudioChoice::Aac);
    let out = scratch.0.join("silent.mp4");
    let report = export(&p, &out);
    assert_eq!(report.audio, None);
    assert_eq!(
        report.warnings,
        [Warning::new(
            warning::codes::NO_AUDIO,
            "the clip has no audio"
        )]
    );
    assert!(audio_streams(&out).is_empty());
}

#[test]
fn aac_copy_keeps_the_sources_packets_and_cuts_them_to_the_sample() {
    // On no frame, sample or AAC packet boundary.
    let trim = Range {
        start: secs(51_234, 100_000),
        end: secs(108_111, 100_000),
    };
    for rate in [48_000, 44_100] {
        let src = source_as(
            &format!("audio-stereo-{rate}"),
            Audio::Stereo,
            AudioCodec::Aac,
            rate,
        );
        let scratch = Scratch::new(&format!("audio-copy-aac-{rate}"));
        let mut p = project(&src, trim, FLAT_1080, Codec::H264, 0.0);
        with_audio(&mut p, AudioChoice::Copy);
        let out = scratch.0.join("copy.mp4");
        let report = export(&p, &out);
        // The trim's first sample and the one after its last, in the
        // stream. At 48 kHz: 24,592 and 51,893.
        let at = |t: Time| (t.to_secs_f64() * f64::from(rate)).round() as i64;
        let (first, end) = (at(trim.start), at(trim.end));
        let samples = (end - first) as u64;
        assert_eq!(
            report.audio,
            Some(AudioReport {
                stream: 1,
                encoder: "copy",
                codec: "aac".into(),
                rate,
                channels: 2,
                ambix: false,
                samples,
            }),
            "{rate} Hz"
        );
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);

        // The copy starts at the packet before the one with the first
        // sample, so the edit skips that packet and the first's samples
        // before the trim: at 48 kHz, 16 into the packet at 24,576 and
        // 1,040 in all. It ends on the trim's last sample, in a movie
        // timescale of the source's rate.
        let (edits, timescale) = audio_edits(&out);
        assert_eq!(timescale, rate);
        assert_eq!(edits.len(), 1, "{edits:?}");
        assert_eq!(edits[0].duration, samples, "{rate} Hz");
        assert_eq!(edits[0].media_time, first - (first / 1024 - 1) * 1024);

        // The packets are the source's, from the one with the first
        // sample to the one with the last.
        let index = audio_streams(&out)[0].index;
        assert_eq!(
            packet_sizes(&out, index, i64::MIN, i64::MAX),
            packet_sizes(&src, 1, first, end),
        );

        // Decoded, it is the trim's audio: as long, and the same samples
        // as the source's from the trim's start.
        let got = decode(&out, true, Time::ZERO);
        let want = decode(&src, true, trim.start);
        let n = got[0].len() as i64;
        assert!(
            (n - samples as i64).abs() <= 1,
            "{rate} Hz: {n} samples, want {samples}"
        );
        for ch in 0..2 {
            let worst = worst_difference(&got[ch], &want[ch]);
            assert!(worst < 1e-5, "{rate} Hz, channel {ch}: off by {worst}");
        }
    }
}

#[test]
fn pcm_copy_cuts_at_the_exact_samples() {
    let src = source_as("audio-stereo-pcm", Audio::Stereo, AudioCodec::Pcm, 48_000);
    let scratch = Scratch::new("audio-copy-pcm");
    let trim = Range {
        start: secs(51_234, 100_000),
        end: secs(108_111, 100_000),
    };
    let mut p = project(&src, trim, FLAT_1080, Codec::H264, 0.0);
    with_audio(&mut p, AudioChoice::Copy);
    let out = scratch.0.join("copy.mp4");
    let report = export(&p, &out);
    let samples = 27_301;
    let a = report.audio.unwrap();
    assert_eq!(
        (a.encoder, a.rate, a.channels, a.samples),
        ("copy", 48_000, 2, samples)
    );
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);

    // No samples to skip: the edit is the whole track.
    let (edits, _) = audio_edits(&out);
    assert_eq!(edits.len(), 1, "{edits:?}");
    assert_eq!((edits[0].media_time, edits[0].duration), (0, samples));

    let got = decode(&out, true, Time::ZERO);
    let want = decode(&src, true, trim.start);
    for ch in 0..2 {
        assert_eq!(got[ch].len() as u64, samples);
        assert_eq!(worst_difference(&got[ch], &want[ch]), 0.0, "channel {ch}");
    }
}

#[test]
fn ambix_copied_into_a_360_export_keeps_its_four_channels_in_order() {
    let src = source("audio-ambix-tones", Audio::AmbiXTones);
    let scratch = Scratch::new("audio-copy-ambix");
    let trim = Range {
        start: secs(1, 4),
        end: secs(11, 20),
    };
    let mut p = project(&src, trim, SPHERE_4K, Codec::Hevc, 0.0);
    with_audio(&mut p, AudioChoice::Copy);
    let out = scratch.0.join("ambix.mp4");
    let report = export(&p, &out);
    let a = report.audio.unwrap();
    assert_eq!(
        (a.encoder, a.channels, a.ambix, a.samples),
        ("copy", 4, true, 14_400)
    );
    let streams = audio_streams(&out);
    let sa3d = streams[0].spherical.spatial_audio.as_ref().expect("SA3D");
    assert!(sa3d.is_ambix() && sa3d.ambisonic_order == 1, "{sa3d:?}");
    let got = decode(&out, true, Time::ZERO);
    assert_eq!(got.len(), 4);
    for (ch, samples) in got.iter().enumerate() {
        let levels: Vec<f64> = AMBIX_TONES_HZ
            .iter()
            .map(|&f| tone_level(samples, 48_000, f))
            .collect();
        assert!((levels[ch] - 0.25).abs() < 0.02, "channel {ch}: {levels:?}");
    }
}

#[test]
fn copy_encodes_again_or_refuses_what_it_cant_cut_exactly() {
    let scratch = Scratch::new("audio-copy-not");
    let trim = Range {
        start: secs(1, 4),
        end: secs(11, 20),
    };

    // A flat export can't carry ambiX, so it hears it as stereo.
    let ambix = source("audio-ambix-tones", Audio::AmbiXTones);
    let mut p = project(&ambix, trim, FLAT_1080, Codec::H264, 0.0);
    with_audio(&mut p, AudioChoice::Copy);
    let report = export(&p, &scratch.0.join("flat.mp4"));
    let a = report.audio.unwrap();
    assert_eq!((a.encoder, a.channels, a.ambix), ("aac", 2, false));
    assert_eq!(
        report.warnings,
        [Warning::new(
            warning::codes::AUDIO_ENCODED,
            "the ambiX audio is encoded again as stereo AAC: a flat export can't carry ambiX"
        )]
    );

    // How Opus's pre-skip and the edit combine is unverified.
    if has_encoder("opus") {
        let opus = source_as("audio-stereo-opus", Audio::Stereo, AudioCodec::Opus, 48_000);
        {
            let mut p = project(&opus, trim, FLAT_1080, Codec::H264, 0.0);
            with_audio(&mut p, AudioChoice::Copy);
            let report = export(&p, &scratch.0.join("opus.mp4"));
            assert_eq!(report.audio.unwrap().encoder, "aac");
            assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
            assert_eq!(report.warnings[0].code, warning::codes::AUDIO_ENCODED);
            assert!(
                report.warnings[0]
                    .message
                    .starts_with("the audio is encoded again as AAC: Opus audio isn't copied"),
                "{:?}",
                report.warnings
            );
        }
    } else {
        eprintln!("no Opus source: this FFmpeg has no `opus` encoder");
    }

    // YouTube takes PCM spatial audio only in a MOV.
    let pcm = source_as(
        "audio-ambix-tones-pcm",
        Audio::AmbiXTones,
        AudioCodec::Pcm,
        48_000,
    );
    let mut p = project(&pcm, trim, SPHERE_4K, Codec::Hevc, 0.0);
    with_audio(&mut p, AudioChoice::Copy);
    let out = scratch.0.join("pcm-ambix.mp4");
    match try_export(&p, &out) {
        Err(ExportError::Invalid(why)) => assert!(why.contains("MOV"), "{why}"),
        r => panic!("{r:?}"),
    }
    assert!(!out.exists());
}

// ---- ambiX turned with the picture (M4.9, design 5.5, D111) ----

/// The rig's frame rate in this section's camera files: the X5's.
const X5_RATE: FrameRate = FrameRate::FPS_29_97;

/// A first-order ambiX frame `(W, Y, Z, X)` of a 1 kHz plane wave of
/// amplitude 0.25 at sample `i`, from azimuth `az` (degrees, ambiX's:
/// counter-clockwise from the front) on the horizon.
fn plane_wave(i: usize, az: f64) -> [f32; 4] {
    let s = 0.25 * (std::f64::consts::TAU * 1000.0 * i as f64 / 48_000.0).sin();
    let a = az.to_radians();
    [s, s * a.sin(), 0.0, s * a.cos()].map(|v| v as f32)
}

/// A 360 camera file of `frames` frames at [`X5_RATE`]: a small
/// equirect H.264 picture (Spherical Video V2), a four-channel ambiX AAC
/// track (`SA3D`) whose source is at rig azimuth `az(t)` at clip time t,
/// and synth's X5 trailer with `records` (`insv::append_trailer`), so
/// that `media::motion` reads its IMU. Cheaper than a stitched `.insv`:
/// the export takes it as an equirect source, turned by `S` alike.
fn ambix_camera_file(
    name: &str,
    frames: u32,
    az: impl Fn(f64) -> f64,
    records: &Records,
) -> std::path::PathBuf {
    let dir = common::media_dir();
    std::fs::create_dir_all(&dir).unwrap();
    let spec = Spec {
        name: format!("{name}-picture"),
        pattern: Pattern::Grid,
        width: 256,
        height: 128,
        rate: X5_RATE,
        frames,
        spherical: true,
        ..Spec::default()
    };
    let picture = dir.join(format!("{name}-picture.mp4"));
    let video = VideoSettings {
        encoder: "libx264".into(),
        width: spec.width,
        height: spec.height,
        rate: X5_RATE,
        layout: PixelLayout::Yuv420p,
        options: vec![("preset".into(), "ultrafast".into())],
        color: ColorTags::BT709_LIMITED,
        edit_start: 0,
        time_base: None,
        crop_left: 0,
        device: None,
    };
    let audio = AudioSettings {
        encoder: "aac".into(),
        sample_rate: 48_000,
        channels: 4,
        bit_rate: 384_000,
        options: vec![
            ("aac_pns".into(), "0".into()),
            ("aac_is".into(), "0".into()),
        ],
    };
    let r = X5_RATE.as_rational();
    let at = |k: u32| (u64::from(k) * 48_000 * r.den() as u64 / r.num() as u64) as usize;
    let mut w = Mp4Writer::create(&picture, &video, Some(&audio)).unwrap();
    for k in 0..frames {
        w.push_video(&synth_media::frame_planes(&spec, None, k).unwrap())
            .unwrap();
        let block: Vec<[f32; 4]> = (at(k)..at(k + 1))
            .map(|i| plane_wave(i, az(i as f64 / 48_000.0)))
            .collect();
        let planar: Vec<Vec<f32>> = (0..4)
            .map(|c| block.iter().map(|f| f[c]).collect())
            .collect();
        w.push_audio(&planar).unwrap();
    }
    w.finish_with_edits(&[
        EntryEdit {
            track: TrackKind::Video,
            boxes: [
                write::st3d(StereoMode::Mono),
                write::sv3d_equirect("spherecut-tests"),
            ]
            .concat(),
        },
        EntryEdit {
            track: TrackKind::Audio,
            boxes: write::sa3d_first_order_ambix(),
        },
    ])
    .unwrap();
    let out = dir.join(format!("{name}.insv"));
    insv::append_trailer(&picture, &out, records, None).unwrap();
    out
}

/// The field's azimuth in each 0.1 s of `path`'s ambiX, by synth's
/// intensity-vector estimate, with each window's middle time.
fn azimuths(path: &Path) -> Vec<(f64, f64)> {
    let ch = decode(path, true, Time::ZERO);
    assert_eq!(ch.len(), 4);
    let n = 4800;
    (0..ch[0].len() / n)
        .map(|k| {
            let w: Vec<Vec<f32>> = ch.iter().map(|c| c[k * n..(k + 1) * n].to_vec()).collect();
            let (az, el) = ambix_direction(&w).unwrap();
            assert!(el.abs() < 2.0, "elevation {el}");
            ((k as f64 + 0.5) * 0.1, az)
        })
        .collect()
}

/// The difference of two azimuths in degrees, in −180 to 180.
fn apart(a: f64, b: f64) -> f64 {
    (a - b + 540.0).rem_euclid(360.0) - 180.0
}

/// Every window's azimuth within `tol` of `want(t)`.
fn follows(got: &[(f64, f64)], want: impl Fn(f64) -> f64, tol: f64) -> Result<(), String> {
    if got.is_empty() {
        return Err("no audio".into());
    }
    for &(t, az) in got {
        let off = apart(az, want(t));
        if off.abs() > tol {
            return Err(format!(
                "at {t:.2} s the field is at {az:.2}°, {off:.2}° off"
            ));
        }
    }
    Ok(())
}

/// A 360 export of `project` at `orientation`, `audio` as asked, at the
/// draft's size (the field doesn't care).
fn sphere_job(
    path: &Path,
    seconds: (i64, i64),
    orientation: Orientation,
    audio: AudioChoice,
    stabilize: StabilizeMode,
    out: &Path,
) -> ExportJob {
    let output = Output::Equirect {
        width: 3840,
        orientation,
    };
    let trim = Range {
        start: Time::ZERO,
        end: secs(seconds.0, seconds.1),
    };
    let mut p = project(path, trim, output, Codec::H264, 0.0);
    with_audio(&mut p, audio);
    let media = p.the_clip().media;
    p.apply(&[ProjectEdit::SetStabilize {
        media,
        stabilize: Stabilize {
            mode: stabilize,
            ..Stabilize::default()
        },
    }])
    .unwrap();
    let mut job = ExportJob::new(p, out, common::gpu().clone());
    job.draft = true;
    job
}

/// synth's `moving_spec` (the rig yawing left, counter-clockwise from
/// above, at 30 °/s from its first frame, its IMU following) with an
/// ambiX source fixed in the rig at azimuth `az`, its lenses 128² and
/// `frames` frames: a camera's pair, which M4 stabilises (D110 refuses
/// an equirect picture).
fn yawing_pair(name: &str, az: f64, frames: u32) -> StitchFixture {
    let moving = moving_spec();
    let mut rig = compose(&x5_like(), &x5_like_planted(), 0, [128; 2]);
    rig.motion = moving.rig.motion.clone();
    let spec = InsvSpec {
        name: name.into(),
        rig,
        frames,
        records: Records::x5_like(
            std::slice::from_ref(&x5_like()),
            &x5_like_planted(),
            frames,
            moving.rate,
        ),
        audio: InsvAudio::Ambix {
            azimuth_deg: az,
            elevation_deg: 0.0,
        },
        ..moving
    };
    let dir = common::media_dir().join(format!("pair-{name}"));
    std::fs::remove_dir_all(&dir).ok();
    stitch_fixture_of(spec, &dir).unwrap()
}

/// The source is fixed in the rig (synth's ambiX track), so Lock, which
/// holds the scene still in the picture while the rig yaws left at
/// 30 °/s, must carry it left with the rig: heard at `az + 30 t` (ambiX
/// azimuths are counter-clockwise), within 2°. That is the design's
/// "holds its direction" seen from the other side: the field turns by
/// `S` exactly as the scene does. Control: the unturned field, the
/// source's own (as a copy or an Off export keeps it), stays at `az`.
#[test]
fn ambix_turns_with_the_stabilised_picture() {
    let scratch = Scratch::new("audio-ambix-lock");
    let az = 40.0;
    let fixture = yawing_pair("VID_20250101_120000_00_019.insv", az, 15);
    let mut p = fixture.fixed.clone();
    let (sequence, clip, media) = (p.the_sequence().id, p.the_clip().id, p.the_clip().media);
    p.apply(&[
        ProjectEdit::SetOutput {
            sequence,
            output: Output::Equirect {
                width: 3840,
                orientation: Orientation::IDENTITY,
            },
        },
        ProjectEdit::SetExport {
            sequence,
            export: ExportSettings {
                codec: Codec::H264,
                quality: Quality::High,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::Aac,
                motion_blur: false,
            },
        },
        ProjectEdit::SetTrim {
            clip,
            start: Some(Time::ZERO),
            end: Some(secs(1, 2)),
        },
        ProjectEdit::SetStabilize {
            media,
            stabilize: Stabilize {
                mode: StabilizeMode::Lock,
                ..Stabilize::default()
            },
        },
    ])
    .unwrap();
    let out = scratch.0.join("lock.mp4");
    let mut job = ExportJob::new(p, &out, common::gpu().clone());
    job.draft = true;
    let began = std::time::Instant::now();
    let report = run(job).unwrap();
    eprintln!(
        "the Lock export took {:.2} s",
        began.elapsed().as_secs_f64()
    );
    assert!(report.stabilize.is_some(), "{:?}", report.warnings);
    let a = report.audio.unwrap();
    assert_eq!((a.channels, a.ambix), (4, true));
    let got = azimuths(&out);
    assert!(got.len() >= 4, "{got:?}");
    follows(&got, |t| az + 30.0 * t, 2.0).unwrap();

    let unturned = azimuths(&fixture.files.master);
    must_fail(
        "the unturned field",
        follows(&unturned[..got.len()], |t| az + 30.0 * t, 2.0),
    );
    follows(&unturned[..got.len()], |_| az, 2.0).unwrap();
}

/// The no-IMU case: O = 90° yaw. A source where the output's centre looks
/// (`O · front`) is heard in front.
#[test]
fn ambix_turns_by_the_outputs_orientation() {
    let scratch = Scratch::new("audio-ambix-orientation");
    let o = Orientation::from_ypr(Ypr::from_degrees(90.0, 0.0, 0.0)).unwrap();
    // The output's centre in the rig, as an ambiX azimuth (D33's −Z is
    // ambiX's front, −X its left).
    let centre = o.quat() * glam::DVec3::NEG_Z;
    let az = (-centre.x).atan2(-centre.z).to_degrees();
    assert!((apart(az, 0.0).abs() - 90.0).abs() < 1e-6, "{az}");
    let frames = 15;
    let mut records = Records::x5_like(&[], &x5_like_planted(), frames, X5_RATE);
    records.imu.clear();
    let src = ambix_camera_file("ambix-still-no-imu", frames, |_| az, &records);
    let out = scratch.0.join("turned.mp4");
    let job = sphere_job(&src, (1, 2), o, AudioChoice::Aac, StabilizeMode::Off, &out);
    let report = run(job).unwrap();
    assert_eq!(report.audio.unwrap().channels, 4);
    assert!(
        report
            .warnings
            .iter()
            .all(|w| w.code != warning::codes::AMBIX_NOT_TURNED),
        "{:?}",
        report.warnings
    );
    let got = azimuths(&out);
    follows(&got, |_| 0.0, 2.0).unwrap();
    // Control: unturned, it stays where the rig heard it.
    must_fail("the unturned field", follows(&got, |_| az, 2.0));
}

/// The run's audio as `planned` and `needed_bytes` foresee it.
fn foreseen(job: &ExportJob) -> (Option<u64>, Vec<Warning>, u64) {
    let prepared = spherecut_export::prepare(job).unwrap();
    let planned = spherecut_export::planned(job, &prepared).unwrap();
    let needed = spherecut_export::needed_bytes(job, &prepared).unwrap();
    (planned.audio_bits, planned.warnings, needed)
}

#[test]
fn ambix_copy_is_encoded_again_when_it_turns() {
    let src = source("audio-ambix-tones", Audio::AmbiXTones);
    let scratch = Scratch::new("audio-ambix-copy-turned");
    let o = Orientation::from_ypr(Ypr::from_degrees(90.0, 0.0, 0.0)).unwrap();
    let out = scratch.0.join("turned.mp4");
    let job = sphere_job(&src, (1, 4), o, AudioChoice::Copy, StabilizeMode::Off, &out);
    let (bits, warned, needed) = foreseen(&job);
    let encoded = Warning::new(
        warning::codes::AUDIO_ENCODED,
        "the ambiX audio is encoded again to turn it with the picture",
    );
    let report = run(job).unwrap();
    let a = report.audio.clone().unwrap();
    assert_eq!((a.encoder, a.channels, a.ambix), ("aac", 4, true));
    assert_eq!(report.warnings, std::slice::from_ref(&encoded));
    // planned's warnings and its audio, and needed_bytes', are the run's.
    assert_eq!(warned, report.warnings);
    assert_eq!(bits, Some(384_000));

    // Control: the same job unturned copies, so what it foresees (turns
    // false at `planned`) disagrees with the turned run.
    let still = sphere_job(
        &src,
        (1, 4),
        Orientation::IDENTITY,
        AudioChoice::Copy,
        StabilizeMode::Off,
        &scratch.0.join("still.mp4"),
    );
    let (still_bits, still_warned, still_needed) = foreseen(&still);
    must_fail(
        "unturned, planned's warnings",
        still_warned == report.warnings,
    );
    assert_eq!(still_warned, []);
    // needed_bytes' audio is the encode's: the turned Copy foresees the
    // bytes the same job asking for AAC does.
    let aac = sphere_job(
        &src,
        (1, 4),
        o,
        AudioChoice::Aac,
        StabilizeMode::Off,
        &scratch.0.join("aac.mp4"),
    );
    let (aac_bits, _, aac_needed) = foreseen(&aac);
    assert_eq!(aac_bits, bits);
    assert_eq!(aac_needed, needed);
    // Control: the unturned copy's bits are the source's, not the
    // encode's, and so are the bytes it needs.
    assert_ne!(still_bits, bits);
    must_fail("unturned, needed_bytes", still_needed == needed);
}

/// The export window's word on Copy (`copy_refusal`) for a media whose
/// picture doesn't turn: ambiX copies into a 360 export, both through
/// the old call and through the one that is told whether it turns (M4.9
/// T3 fix round; the app moves to `copy_refusal_turning` in 9A).
#[test]
fn copy_refusal_with_no_turn_is_the_old_answer() {
    let src = source("audio-ambix-tones", Audio::AmbiXTones);
    assert_eq!(spherecut_export::copy_refusal(&src, &SPHERE_4K), None);
    assert_eq!(
        spherecut_export::copy_refusal_turning(&src, &SPHERE_4K, false),
        None
    );
    let flat = spherecut_export::copy_refusal_turning(&src, &FLAT_1080, false);
    assert_eq!(flat, spherecut_export::copy_refusal(&src, &FLAT_1080));
    assert!(flat.is_some(), "a flat export folds ambiX to stereo");
}

/// When the picture turns, the window says what the export will do:
/// ambiX is encoded again, in `AUDIO_ENCODED`'s words (design 5.5: the
/// window, `planned` and the run agree). Control: `turns` false says None.
#[test]
fn copy_refusal_says_ambix_is_encoded_again_when_it_turns() {
    let src = source("audio-ambix-tones", Audio::AmbiXTones);
    assert_eq!(
        spherecut_export::copy_refusal_turning(&src, &SPHERE_4K, true).as_deref(),
        Some("the ambiX audio is encoded again to turn it with the picture")
    );
    must_fail(
        "the window's word unturned",
        spherecut_export::copy_refusal_turning(&src, &SPHERE_4K, false).is_some(),
    );
    // A flat export's word is the same either way: it hears ambiX as
    // stereo, and nothing turns it.
    assert_eq!(
        spherecut_export::copy_refusal_turning(&src, &FLAT_1080, true),
        spherecut_export::copy_refusal_turning(&src, &FLAT_1080, false)
    );
}

/// The old call counts the output's orientation (M4.9 docs fix round): a
/// 360 export at yaw 90 turns the picture whether or not the media has a
/// stabiliser, so `run` and `planned` encode its ambiX again and the
/// window's Copy must say so. Only the stabiliser half waits for the app's
/// move to `copy_refusal_turning`. Control: the identity still copies.
#[test]
fn copy_refusal_counts_the_outputs_orientation() {
    let src = source("audio-ambix-tones", Audio::AmbiXTones);
    let oriented = Output::Equirect {
        width: 3840,
        orientation: Orientation::from_ypr(Ypr::from_degrees(90.0, 0.0, 0.0)).unwrap(),
    };
    assert_eq!(
        spherecut_export::copy_refusal(&src, &oriented).as_deref(),
        Some("the ambiX audio is encoded again to turn it with the picture")
    );
    must_fail(
        "the window's word at the identity",
        spherecut_export::copy_refusal(&src, &SPHERE_4K).is_some(),
    );
}

/// Tier 2c: take 19's ambiX axes against the rig's (m4-plan 9, risk 5).
#[test]
#[ignore = "tier2c: M4.9: needs take 19 (ambiX), not yet recorded"]
fn ambix_axes_on_take_019() {
    todo!()
}
