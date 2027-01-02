//! A sequence of several clips from several files, with gaps, exported
//! through the library (m5-plan 4, M5.2, D122): each output frame from
//! the clip the sequence shows then, rendered from its own file through
//! its own view, a gap's frames black, the frames counted from the
//! sequence; and the audio mixed across the cuts, each clip's sound
//! starting within an AAC frame of its cut and never drifting.
//!
//! The comparison of every frame with `frame --project`'s still is the
//! CLI's (`crates/cli/tests/render.rs`); here each clip's frames are held
//! to the parity reference of its own one-clip project at the draft's
//! floors.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use common::{Scratch, clip, frames, gpu, luma, measure, open, project, references_at, run, worst};
use spherecut_core::cancel::StopToken;
use spherecut_core::project::{
    Aspect, AudioChoice, Clip, ClipAudio, ClipId, Codec, Edit, ExportSettings, KeyId, MediaId,
    Output, Project, Range, Track, TrackId, TrackKind, ViewAnim,
};
use spherecut_core::time::{FrameRate, Time};
use spherecut_export::{Decoder, ExportJob, warning};
use spherecut_media::audio::FfmpegAudio;
use spherecut_media::backend::{AudioDecode, AudioOutFormat, AudioRequest, NextAudio, VideoFrame};
use spherecut_render::YuvLayout;
use spherecut_synth::Pattern;
use spherecut_synth::audio::tone_level;
use spherecut_synth::media::{Audio, Spec};
use spherecut_testkit::control::must_fail;

const FLAT_1080: Output = Output::Flat {
    aspect: Aspect::Wide,
    short_side: 1080,
};

/// export's parity floors for a draft (`tests/parity.rs`'s
/// `DRAFT_FLOORS`): luma PSNR, then SSIM, of the worst frame.
const DRAFT_FLOORS: (f64, f64) = (48.0, 0.994);

/// `frames` of `pattern` at `rate`, `width` × `width / 2` equirect, with
/// `audio` as AAC at 48 kHz.
fn source(
    name: &str,
    pattern: Pattern,
    width: u32,
    rate: FrameRate,
    frames: u32,
    audio: Audio,
) -> PathBuf {
    clip(&Spec {
        name: name.into(),
        pattern,
        width,
        height: width / 2,
        rate,
        frames,
        audio,
        spherical: true,
        ..Spec::default()
    })
}

/// Frames `n` of `rate` as a time.
fn at(rate: FrameRate, n: i64) -> Time {
    rate.frame_to_time(n).unwrap()
}

/// `view` with its keys' ids new, so that it can join another project.
fn fresh(view: &ViewAnim) -> ViewAnim {
    let mut v = view.clone();
    for k in &mut v.orientation.keys {
        k.id = KeyId::NEW;
    }
    for k in &mut v.fov.keys {
        k.id = KeyId::NEW;
    }
    for k in &mut v.projection.keys {
        k.id = KeyId::NEW;
    }
    v
}

/// A new clip of `media` over `source`, at `at` in the sequence, looking
/// as `view` does.
fn new_clip(media: MediaId, source: Range, at: Time, view: &ViewAnim) -> Clip {
    Clip {
        id: ClipId::NEW,
        media,
        source,
        at,
        markers: Vec::new(),
        view: fresh(view),
        link: None,
        audio: ClipAudio::ON,
    }
}

/// The media of `p` at `path`.
fn media_at(p: &Project, path: &Path) -> MediaId {
    p.media().iter().find(|m| m.path == path).unwrap().id
}

/// A sequence of three clips of two files and a gap, at 30 fps: the grid
/// file's frames 0 to 4 at 0, the small file's (a grid too, 768 wide, so
/// that each frame differs from the one before) 10 to 14 at frame 5, a gap
/// of 3 frames, and the grid file's 20 to 23 at frame 13; 17 frames. Each
/// clip looks as its one-clip project (`common::project`) does, panning
/// from its own yaw, and those projects are returned too, in order.
fn three_clips(grid: &Path, small: &Path) -> (Project, [Project; 3]) {
    let r = FrameRate::FPS_30;
    let trim = |from: i64, frames: i64| Range {
        start: at(r, from),
        end: at(r, from + frames),
    };
    let ones = [
        project(grid, trim(0, 5), FLAT_1080, Codec::H264, 0.0),
        project(small, trim(10, 5), FLAT_1080, Codec::H264, 40.0),
        project(grid, trim(20, 4), FLAT_1080, Codec::H264, 80.0),
    ];
    let mut p = ones[0].clone();
    let track = p.the_sequence().tracks[0].id;
    let small_media = ones[1].media()[0].clone();
    p.apply(&[Edit::AddMedia {
        media: spherecut_core::project::Media {
            id: MediaId::NEW,
            ..small_media
        },
    }])
    .unwrap();
    let (g, s) = (media_at(&p, grid), media_at(&p, small));
    p.apply(&[
        Edit::AddClip {
            track,
            clip: new_clip(s, trim(10, 5), at(r, 5), &ones[1].the_clip().view),
        },
        Edit::AddClip {
            track,
            clip: new_clip(g, trim(20, 4), at(r, 13), &ones[2].the_clip().view),
        },
    ])
    .unwrap();
    (p, ones)
}

/// Whether every luma sample of `frame` is black's code, 16 in 8 bits,
/// within 2 codes.
fn black(frame: &VideoFrame) -> bool {
    let (_, _, y) = luma(frame);
    y.iter().all(|v| (v * 255.0 - 16.0).abs() <= 2.0)
}

/// Three clips of two files and a gap, through the library at the
/// draft's size: 17 frames, the sequence's; each clip's frames its own
/// one-clip project's parity reference within the draft's floors, the
/// gap's black; `copy` asked for, the audio mixed as AAC with
/// `audio_mixed`, as long as the frames. The frames of the small file's
/// clip come from a decoder the export opened for it after the first
/// cut, and the grid file's last clip, 16 frames past where the first
/// left it, from a decoder sought again.
///
/// Controls: the small file's clip's frames against its reference one
/// frame late, and against the grid's first clip's reference, each given
/// to the floors' check, miss; a clip's frame given to the gap's check
/// isn't black.
#[test]
fn three_clips_of_two_files_and_a_gap_export_each_from_its_own_clip() {
    let grid = source(
        "seq-grid",
        Pattern::Grid,
        1024,
        FrameRate::FPS_30,
        30,
        Audio::Stereo,
    );
    let small = source(
        "seq-small",
        Pattern::Grid,
        768,
        FrameRate::FPS_30,
        30,
        Audio::Mono,
    );
    let (mut p, ones) = three_clips(&grid, &small);
    let sequence = p.the_sequence();
    let export = ExportSettings {
        audio: AudioChoice::Copy,
        ..sequence.export
    };
    let id = sequence.id;
    p.apply(&[Edit::SetExport {
        sequence: id,
        export,
    }])
    .unwrap();
    let scratch = Scratch::new("sequence-three");
    let out = scratch.0.join("three.mp4");
    let mut job = ExportJob::new(p, &out, gpu().clone());
    job.draft = true;
    job.decoder = Decoder::Software;
    let r = run(job).unwrap();
    assert_eq!((r.frames, r.size), (17, (960, 544)));
    assert!(
        r.warnings
            .iter()
            .any(|w| w.code == warning::codes::AUDIO_MIXED),
        "{:?}",
        r.warnings
    );
    let audio = r.audio.as_ref().unwrap();
    assert_eq!(
        (audio.codec.as_str(), audio.channels, audio.samples),
        ("aac", 2, 17 * 1600)
    );
    let got = frames(&out);
    assert_eq!(got.len(), 17);

    // Each clip's frames, against its own project's reference.
    let spans: [(usize, u64, u64); 3] = [(0, 0, 5), (1, 5, 5), (2, 13, 4)];
    let mut refs = Vec::new();
    for (k, first, count) in spans {
        let one = &ones[k];
        let src = frames(&common::media_path(one));
        let which: Vec<u64> = (0..count).collect();
        let want = references_at(gpu(), one, &src, YuvLayout::I420, &which, r.size);
        let m = measure(
            got[first as usize..(first + count) as usize]
                .iter()
                .map(|g| g.as_ref())
                .zip(want.iter().map(Vec::as_slice)),
        );
        let (psnr, ssim) = worst(&m);
        eprintln!(
            "clip {k}: frames {first} to {}: worst {psnr:.2} dB, SSIM {ssim:.5}",
            first + count - 1
        );
        assert!(
            psnr >= DRAFT_FLOORS.0 && ssim >= DRAFT_FLOORS.1,
            "clip {k}: {psnr:.2} dB, SSIM {ssim:.5}"
        );
        refs.push(want);
    }
    for (n, frame) in got.iter().enumerate().take(13).skip(10) {
        assert!(black(frame), "frame {n}, in the gap, isn't black");
    }

    let floors = |m: &[(f64, f64)]| {
        let (psnr, ssim) = worst(m);
        psnr >= DRAFT_FLOORS.0 && ssim >= DRAFT_FLOORS.1
    };
    // The small file's clip's frames 6 to 9 against its reference of the
    // frame before: one frame late.
    let late = measure(
        got[6..10]
            .iter()
            .map(|g| g.as_ref())
            .zip(refs[1][0..4].iter().map(Vec::as_slice)),
    );
    eprintln!("control, one frame late: worst {:?}", worst(&late));
    must_fail("the second clip one frame late", floors(&late));
    let other = measure(
        got[5..10]
            .iter()
            .map(|g| g.as_ref())
            .zip(refs[0].iter().map(Vec::as_slice)),
    );
    eprintln!("control, the other file's clip: worst {:?}", worst(&other));
    must_fail("the second clip as the first's", floors(&other));
    must_fail("a clip's frame as the gap's", black(&got[9]));
}

/// A cut to a later part of the same file, within 2 s of where its
/// decoder is, decodes on from there rather than seeking (m5-plan
/// amendment 2), and shows the frames the cut asks for (the M5.2 review's
/// eighth finding: no test reached that branch): the grid file's clip over
/// frames 0 to 11 cut by the razor at frame 5, its second half then
/// starting at the file's frame 7, so that the decoder reads on past
/// frames 5 and 6; 10 frames, each its one-clip project's reference
/// (frames 0 to 4, then 7 to 11) within the draft's floors.
///
/// Control: the second clip's frames against the references of frames 5
/// to 9, what a decoder that read on without skipping would give, miss.
///
/// In xtask's heavy set by its name (`xtask/src/heavy.rs`, `Why::Cost`):
/// some 7 s here, with Tier 1's total at its limit.
#[test]
fn a_cut_to_later_in_the_same_file_decodes_on_to_the_right_frame() {
    let grid = source(
        "seq-on",
        Pattern::Grid,
        1024,
        FrameRate::FPS_30,
        30,
        Audio::None,
    );
    let r = FrameRate::FPS_30;
    let trim = Range {
        start: Time::ZERO,
        end: at(r, 12),
    };
    let one = project(&grid, trim, FLAT_1080, Codec::H264, 0.0);
    let mut p = one.clone();
    let track = p.the_sequence().tracks[0].id;
    let cut = spherecut_core::project::timeline::razor(&p, at(r, 5), &[track]).unwrap();
    p.apply(&cut.edits).unwrap();
    let second = p.the_sequence().tracks[0].clips[1].id;
    p.apply(&[Edit::SetClip {
        clip: second,
        at: None,
        start: Some(at(r, 7)),
        end: None,
        track: None,
        audio: None,
    }])
    .unwrap();
    assert_eq!(p.the_sequence().end(), at(r, 10));
    let scratch = Scratch::new("sequence-on");
    let out = scratch.0.join("on.mp4");
    let mut job = ExportJob::new(p, &out, gpu().clone());
    job.draft = true;
    job.decoder = Decoder::Software;
    let report = run(job).unwrap();
    assert_eq!(report.frames, 10);
    let got = frames(&out);
    assert_eq!(got.len(), 10);
    let src = frames(&common::media_path(&one));
    let which: Vec<u64> = vec![0, 1, 2, 3, 4, 7, 8, 9, 10, 11];
    let want = references_at(gpu(), &one, &src, YuvLayout::I420, &which, report.size);
    let floors = |m: &[(f64, f64)]| {
        let (psnr, ssim) = worst(m);
        psnr >= DRAFT_FLOORS.0 && ssim >= DRAFT_FLOORS.1
    };
    let m = measure(
        got.iter()
            .map(|g| g.as_ref())
            .zip(want.iter().map(Vec::as_slice)),
    );
    eprintln!("decoded on across the cut: worst {:?}", worst(&m));
    assert!(floors(&m), "{:?}", worst(&m));

    // Control: read on without skipping frames 5 and 6.
    let unskipped = references_at(
        gpu(),
        &one,
        &src,
        YuvLayout::I420,
        &[5, 6, 7, 8, 9],
        report.size,
    );
    let late = measure(
        got[5..10]
            .iter()
            .map(|g| g.as_ref())
            .zip(unskipped.iter().map(Vec::as_slice)),
    );
    eprintln!("control, frames 5 to 9: worst {:?}", worst(&late));
    must_fail("the second clip read on without skipping", floors(&late));
}

/// Every channel of `path`'s audio from its start, planar, stereo at 48
/// kHz, clip time 0 being the video's first frame.
fn decoded_audio(path: &Path) -> Vec<Vec<f32>> {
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
    let mut dec = FfmpegAudio::open(path, &req).unwrap();
    let stop = StopToken::never();
    dec.seek(Time::ZERO, &stop).unwrap();
    let mut out = vec![Vec::new(); 2];
    loop {
        match dec.next_chunk(&stop).unwrap() {
            NextAudio::Chunk(c) => {
                for (i, v) in c.data.iter().enumerate() {
                    out[i % 2].push(*v);
                }
            }
            NextAudio::End => break,
            NextAudio::Stopped => panic!("stopped"),
        }
    }
    out
}

/// Where in `right`, the mix's right channel, the tone turns from
/// `before` to `after` near sample `cut`: the centre of the first window
/// of 512 samples, stepped 32 at a time from 2048 before the cut, in
/// which `after` is the louder.
fn turn(right: &[f32], cut: i64, before: f64, after: f64) -> Option<i64> {
    let (w, step) = (512i64, 32i64);
    let mut at = cut - 2048;
    while at + w <= cut + 2048 {
        let (a, b) = (at.max(0) as usize, (at + w).max(0) as usize);
        let s = &right[a..b.min(right.len())];
        if tone_level(s, 48_000, after) > tone_level(s, 48_000, before) {
            return Some(at + w / 2);
        }
        at += step;
    }
    None
}

/// Whether the turns found at `cuts` (their first samples, the
/// stereo file's clips' 660 Hz on the right and the mono file's 440 Hz)
/// are each within an AAC frame (1024 samples) of the cut, and all within
/// 128 samples of one another: no drift. The turns' offsets from the
/// cuts, or what misses.
fn turns_at(right: &[f32], cuts: &[i64]) -> Result<Vec<i64>, String> {
    let mut offsets = Vec::new();
    for (k, &cut) in cuts.iter().enumerate().skip(1) {
        // Clip k is the stereo file's when k is even.
        let (before, after) = if k % 2 == 0 {
            (440.0, 660.0)
        } else {
            (660.0, 440.0)
        };
        let Some(t) = turn(right, cut, before, after) else {
            return Err(format!("no turn near cut {k} at sample {cut}"));
        };
        offsets.push(t - cut);
    }
    let (lo, hi) = (
        *offsets.iter().min().unwrap(),
        *offsets.iter().max().unwrap(),
    );
    if lo < -1024 || hi > 1024 {
        return Err(format!(
            "a turn is {lo} to {hi} samples from its cut: {offsets:?}"
        ));
    }
    if hi - lo > 128 {
        return Err(format!(
            "the turns drift by {} samples: {offsets:?}",
            hi - lo
        ));
    }
    Ok(offsets)
}

/// The audio across 20 cuts (m5-plan 4): 21 clips of 7 frames each at
/// 29.97 fps, 11,211.2 samples, alternating a stereo file (440 Hz left,
/// 660 Hz right) and a mono one (440 Hz), on an audio track, each from
/// another place in its file, the picture a gap: the right channel turns
/// from one clip's tone to the next's within an AAC frame of each cut,
/// each cut's first sample rounded once from its exact time, and the
/// turns don't drift; the track is as long as the frames.
///
/// Control: the same check at the cuts 30 fps would put them (7 × 1600
/// samples a clip), 11.2 samples a cut early, drifts by 224 over the 20
/// cuts and misses.
#[test]
fn the_mix_turns_at_each_cut_within_an_aac_frame_and_doesnt_drift() {
    let rate = FrameRate::FPS_29_97;
    let stereo = source("mix-stereo", Pattern::Grid, 256, rate, 240, Audio::Stereo);
    let mono = source("mix-mono", Pattern::Grid, 256, rate, 240, Audio::Mono);
    let mut p = project(
        &stereo,
        Range {
            start: Time::ZERO,
            end: at(rate, 240),
        },
        FLAT_1080,
        Codec::H264,
        0.0,
    );
    let sequence = p.the_sequence().id;
    let first = p.the_clip().clone();
    let mono_media = project(
        &mono,
        Range {
            start: Time::ZERO,
            end: at(rate, 240),
        },
        FLAT_1080,
        Codec::H264,
        0.0,
    )
    .media()[0]
        .clone();
    p.apply(&[
        Edit::AddMedia {
            media: spherecut_core::project::Media {
                id: MediaId::NEW,
                ..mono_media
            },
        },
        Edit::AddTrack {
            sequence,
            track: Track {
                id: TrackId::NEW,
                kind: TrackKind::Audio,
                name: String::new(),
                muted: false,
                locked: false,
                clips: Vec::new(),
            },
            index: None,
        },
    ])
    .unwrap();
    let audio_track = p.the_sequence().tracks[1].id;
    let (s, m) = (media_at(&p, &stereo), media_at(&p, &mono));
    let mut clips: Vec<Edit> = (0..21i64)
        .map(|k| {
            let media = if k % 2 == 0 { s } else { m };
            // Each from another place in its file.
            let from = 3 + 5 * k;
            Edit::AddClip {
                track: audio_track,
                clip: new_clip(
                    media,
                    Range {
                        start: at(rate, from),
                        end: at(rate, from + 7),
                    },
                    at(rate, 7 * k),
                    &first.view,
                ),
            }
        })
        .collect();
    // The template's video clip goes last, so that the sequence always
    // holds one: the picture is a gap throughout.
    clips.push(Edit::RemoveClip { clip: first.id });
    p.apply(&clips).unwrap();
    let export = ExportSettings {
        audio: AudioChoice::Aac,
        ..p.the_sequence().export
    };
    p.apply(&[Edit::SetExport { sequence, export }]).unwrap();

    let scratch = Scratch::new("sequence-mix");
    let out = scratch.0.join("mix.mp4");
    let mut job = ExportJob::new(p, &out, gpu().clone());
    job.draft = true;
    job.decoder = Decoder::Software;
    let r = run(job).unwrap();
    assert_eq!(r.frames, 147);
    let audio = r.audio.as_ref().unwrap();
    // 147 frames at 29.97: 147 × 1001 / 30000 s, 235,435.2 samples,
    // rounded once.
    assert_eq!((audio.codec.as_str(), audio.samples), ("aac", 235_435));
    let mix = decoded_audio(&out);
    let right = &mix[1];
    assert!(
        right.len() as u64 >= audio.samples - 1024,
        "{}",
        right.len()
    );

    // Cut k's first sample, rounded once from its exact time.
    let exact = |k: i64| (k as f64 * 7.0 * 1001.0 / 30000.0 * 48_000.0).round() as i64;
    let cuts: Vec<i64> = (0..21).map(exact).collect();
    let offsets = turns_at(right, &cuts).unwrap();
    eprintln!("the turns' offsets from the cuts: {offsets:?}");

    let thirty: Vec<i64> = (0..21).map(|k| k * 7 * 1600).collect();
    let control = must_fail("the cuts at 30 fps's times", turns_at(right, &thirty));
    eprintln!("control: {control}");
}

/// A J cut and an L cut's sound (M5.9): three linked pairs of 6 frames
/// at 30 fps, a stereo file's (660 Hz on the right), a mono file's (440
/// Hz), the stereo file's again, laid by core's overwrite with their
/// sound; the sound's cut at frame 6 rolled alone two frames on (an L
/// cut: the outgoing sound over the incoming picture) and the one at 12
/// two frames back (a J cut: the incoming sound under the outgoing
/// picture), core's roll with `linked: false`. The export's right channel
/// turns within an AAC frame of the sound's cuts, frames 8 and 10, as
/// `plan::heard` hears a picture laid with its sound: through the audio
/// clip. 18 frames, not 36, for the everyday check's cost (the M5.9
/// review's seventh finding); each turn is still found in a clip of its
/// own sound at least 2048 samples long before it.
///
/// Control: the same check at the picture's cuts, frames 6 and 12,
/// misses.
#[test]
fn a_j_and_an_l_cuts_sound_turns_at_the_rolled_sound_cut() {
    use spherecut_core::project::timeline::{Cut, overwrite, roll};
    let rate = FrameRate::FPS_30;
    let stereo = source("split-stereo", Pattern::Grid, 256, rate, 60, Audio::Stereo);
    let mono = source("split-mono", Pattern::Grid, 256, rate, 60, Audio::Mono);
    let whole = Range {
        start: Time::ZERO,
        end: at(rate, 60),
    };
    let first = Range {
        start: Time::ZERO,
        end: at(rate, 18),
    };
    let mut p = project(&stereo, first, FLAT_1080, Codec::H264, 0.0);
    let sequence = p.the_sequence().id;
    let template = p.the_clip().clone();
    let mono_media = project(&mono, whole, FLAT_1080, Codec::H264, 0.0).media()[0].clone();
    p.apply(&[
        Edit::AddMedia {
            media: spherecut_core::project::Media {
                id: MediaId::NEW,
                ..mono_media
            },
        },
        Edit::AddTrack {
            sequence,
            track: Track {
                id: TrackId::NEW,
                kind: TrackKind::Audio,
                name: String::new(),
                muted: false,
                locked: false,
                clips: Vec::new(),
            },
            index: None,
        },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                audio: AudioChoice::Aac,
                ..p.the_sequence().export
            },
        },
    ])
    .unwrap();
    let (video, audio) = (p.the_sequence().tracks[0].id, p.the_sequence().tracks[1].id);
    let (s, m) = (media_at(&p, &stereo), media_at(&p, &mono));
    // The three pairs cover the template's clip, which goes.
    for (k, (media, from)) in [(s, 10), (m, 10), (s, 30)].into_iter().enumerate() {
        let source = Range {
            start: at(rate, from),
            end: at(rate, from + 6),
        };
        let cut = Cut {
            clip: new_clip(media, source, Time::ZERO, &template.view),
            audio: Some(audio),
        };
        let planned = overwrite(&p, video, at(rate, 6 * k as i64), &cut).unwrap();
        p.apply(&planned.edits).unwrap();
    }
    let sounds: Vec<ClipId> = p.the_sequence().tracks[1]
        .clips
        .iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(sounds.len(), 3);
    assert!(p.clip(template.id).is_none());
    let l_cut = roll(&p, sounds[0], at(rate, 2), false).unwrap();
    p.apply(&l_cut.edits).unwrap();
    let j_cut = roll(
        &p,
        sounds[1],
        Time::ZERO.checked_sub(at(rate, 2)).unwrap(),
        false,
    )
    .unwrap();
    p.apply(&j_cut.edits).unwrap();
    let ends = |track: usize| -> Vec<Time> {
        p.the_sequence().tracks[track]
            .clips
            .iter()
            .map(|c| c.end())
            .collect()
    };
    assert_eq!(ends(0), [at(rate, 6), at(rate, 12), at(rate, 18)]);
    assert_eq!(ends(1), [at(rate, 8), at(rate, 10), at(rate, 18)]);

    let scratch = Scratch::new("sequence-split");
    let out = scratch.0.join("split.mp4");
    let mut job = ExportJob::new(p, &out, gpu().clone());
    job.draft = true;
    job.decoder = Decoder::Software;
    let r = run(job).unwrap();
    assert_eq!(r.frames, 18);
    let mix = decoded_audio(&out);
    let right = &mix[1];
    let sound_cuts = [0, 8 * 1600, 10 * 1600];
    let offsets = turns_at(right, &sound_cuts).unwrap();
    eprintln!("the turns' offsets from the sound's cuts: {offsets:?}");
    let picture_cuts = [0, 6 * 1600, 12 * 1600];
    let control = must_fail("the picture's cuts", turns_at(right, &picture_cuts));
    eprintln!("control: {control}");
}
