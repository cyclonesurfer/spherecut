//! The exposure match's analysis on synth's twins (M3 plan 16; D72),
//! Tier 1: `export::analysis`'s driver over files written by synth's
//! `project::gained_spec`, its strips on the CPU reference (4.1 rule 2)
//! and no pace. Its eleven tests: the planted gain recovered on the twin
//! (`the_analysis_recovers_a_planted_gain_on_the_twin`), Rule B's
//! targets reached past the frames it skips
//! (`rule_b_reaches_each_target_past_frames_it_skips`), Rule B reading a
//! stream that reorders as Rule A does
//! (`rule_b_reads_a_stream_that_reorders_as_rule_a_does`), record 4's
//! steps restarting the track and a file without one read as one segment
//! (`record_4s_steps_restart_the_track_and_a_file_without_one_is_one_segment`),
//! the pair opened as the export opens it
//! (`the_analysis_opens_the_pair_as_the_export_does`), a lens read a
//! frame late failing apart and naming it
//! (`a_lens_read_a_frame_late_fails_apart_naming_it`), a walk to its
//! stream's end counting no frame twice
//! (`a_walk_to_the_streams_end_counts_no_frame_twice`), a verified LRV
//! read by its halves (`the_analysis_reads_a_verified_lrv_by_its_halves`),
//! an LRV under tracks named in the other order read as its master is
//! (`an_lrv_under_tracks_in_the_other_order_reads_as_its_master_does`),
//! an LRV that isn't verified passed over for the master
//! (`an_lrv_that_isnt_verified_is_passed_over_for_the_master`), and the
//! keyframes alone (`keyframes_alone_reads_each_keyframe_and_no_other_frame`).
//!
//! Each twin is written once a binary into a folder of its own under
//! the binary's run folder, its bytes printed; the record test's five
//! are written and removed one at a time, so that the run holds under
//! M3 plan 19's 50 MB of Tier 1 media at once. Every analysis runs with
//! its strips on the CPU, no pace and `Decoder::Auto`, unless the test
//! says otherwise.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use spherecut_core::project::file::head_hash;
use spherecut_core::project::{
    Analysed, Aspect, Codec, DualFisheye, Edit, Fingerprint, Gains, INITIAL_VIEW, Media, Output,
    Project, Range, Sampling, Source, gains_basis,
};
use spherecut_core::time::{FrameRate, Rounding, Time};
use spherecut_core::video::VideoPlanes;
use spherecut_export::DecodeReport;
use spherecut_export::Decoder;
use spherecut_export::analysis::{
    self, AnalysisError, AnalysisFault, Frames, Outcome, Point, Progress, Request, StripsOn,
};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoFrame, VideoRequest};
use spherecut_media::camera::{ExposureRecordError, exposure_record, verify_companion};
use spherecut_media::encode::{
    ColorTags, Mp4Writer, PixelLayout, VideoSettings, YuvPlanes, mux_video_streams,
};
use spherecut_media::mp4;
use spherecut_media::probe::probe;
use spherecut_media::project::{camera_source, project_media};
use spherecut_render::seam::gain;
use spherecut_sphere::rig::Binding;
use spherecut_synth::insv::{
    ExposureItem, InsvFault, InsvSpec, LrvSpec, Quality, Value, write_insv,
};
use spherecut_synth::project::gained_spec;
use spherecut_testkit::control::{at_most, must_fail};
use spherecut_testkit::not_run_here;

/// The binary's budget, in seconds: the largest of its runs alone at
/// 9e360fa, where unit (a) wrote it, plus 20 %. There three runs took
/// real 13.38, 12.50 and 13.21 s (user 42.8 to 45.6 s, sys 2.6 to
/// 2.8 s) and three more, their clock lines printed, 12.53, 12.77 and
/// 12.85 s, the machine otherwise quiet. M3 plan 19.6's exposure row
/// gives the unit 1.0 s in all; the overrun is in the unit's report,
/// test by test: the record test, its five twins written and read one
/// at a time, takes 12.5 to 12.8 s of it, the others running beside it.
///
/// M3.15's fix round added three tests (611a1b1), and the binary now
/// runs past this budget: with the tests as 611a1b1 has them, three
/// runs alone took real 17.59, 17.90 and 18.25 s (user 57.6 to 60.9 s,
/// sys 3.3 to 3.6 s), the other lane not building. The value is left as
/// it was for the orchestrator to bless again or not, since raising it
/// would loosen a bound. It is printed against, never enforced.
const BUDGET_S: f64 = 16.1;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget. The tests run side
/// by side, so none of them can time the rest: the last line printed is
/// the binary's time.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    BEGAN.get_or_init(Instant::now);
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        let binary = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

// The twins.

/// The planted gain, block 1's over block 0's, by channel: 5 % more red
/// than green and blue, half a stop in all.
const G: [f64; 3] = [
    1.05 * std::f64::consts::SQRT_2,
    std::f64::consts::SQRT_2,
    std::f64::consts::SQRT_2,
];

/// ln of [`G`]: what the analysis should store, block 1 over block 0
/// (0.39536, 0.34657, 0.34657).
fn ln_g() -> [f64; 3] {
    G.map(f64::ln)
}

/// Record 4's item of field 24's frame at 29.97 (the X5's margin before
/// it, `X5_EXPOSURE_MARGINS`).
const I0_29_97: usize = 5;
/// The same at 59.94.
const I0_59_94: usize = 6;

/// The name of a run's folder, before the id of its process.
const RUN: &str = "export-analysis-";

/// A folder of this test binary's for its twins, kept for the run. The
/// folders of runs that have ended go first, so that they don't pile up.
fn files_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        if let Ok(entries) = std::fs::read_dir(root) {
            for e in entries.flatten() {
                let name = e.file_name();
                let pid = name
                    .to_str()
                    .and_then(|n| n.strip_prefix(RUN))
                    .and_then(|p| p.parse::<u32>().ok());
                if let Some(pid) = pid
                    && !Path::new(&format!("/proc/{pid}")).exists()
                {
                    std::fs::remove_dir_all(e.path()).ok();
                }
            }
        }
        let d = root.join(format!("{RUN}{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

/// A twin written to disk, with its source made as synth's
/// `stitch_fixture_with` makes one: the master probed, track 0 opened
/// for its timing, `project_media` of it for the fingerprint, and
/// `camera_source` on the report (the X5 row's, `Binding::Reversed`).
struct Twin {
    dir: PathBuf,
    master: PathBuf,
    lrv: Option<PathBuf>,
    media: Media,
    source: DualFisheye,
    fingerprint: Fingerprint,
}

impl Twin {
    /// `spec` written into `dir` under the run's folder, its bytes
    /// printed as `what`.
    fn write(spec: &InsvSpec, dir: &str, what: &str) -> Twin {
        let began = Instant::now();
        let dir = files_dir().join(dir);
        std::fs::remove_dir_all(&dir).ok();
        let files = write_insv(spec, &dir).unwrap();
        let t = Twin::of(&dir, &files.master, files.lrv.clone());
        let bytes = |p: &Path| std::fs::metadata(p).unwrap().len();
        eprintln!(
            "{what}: the master {} bytes{}, written in {:.3} s",
            bytes(&t.master),
            t.lrv
                .as_deref()
                .map_or(String::new(), |l| format!(", its LRV {} bytes", bytes(l))),
            began.elapsed().as_secs_f64()
        );
        t
    }

    /// The twin whose master is at `master` in `dir`.
    fn of(dir: &Path, master: &Path, lrv: Option<PathBuf>) -> Twin {
        let report = probe(master).unwrap();
        let lenses = report.camera_file.lenses.as_ref().expect("a camera's pair");
        let request = VideoRequest {
            stream: Some(lenses.tracks[0]),
            ..VideoRequest::default()
        };
        let info = FfmpegBackend::new()
            .open_video(master, &request)
            .unwrap()
            .info()
            .clone();
        let src = spherecut_media::Source::path(master);
        let media = project_media(src, master, &info).unwrap();
        let source = camera_source(src, &report)
            .unwrap()
            .expect("a calibration a stitch reads");
        assert_eq!(source.geometry.binding, Binding::Reversed);
        Twin {
            dir: dir.to_path_buf(),
            master: master.to_path_buf(),
            lrv,
            fingerprint: media.fingerprint.clone(),
            media,
            source,
        }
    }

    /// A request to analyse the twin's master under `source`, with the
    /// file's defaults: the 4 Hz instants, the master, strips on the CPU,
    /// `Decoder::Auto`, no pace, no hook and no fault.
    fn request<'a>(&'a self, source: &'a DualFisheye) -> Request<'a> {
        Request {
            path: &self.master,
            fingerprint: self.fingerprint.clone(),
            source,
            frames: Frames::FourHz,
            prefer_lrv: false,
            strips_on: StripsOn::Cpu,
            decoder: Decoder::Auto,
            decode_checks: None,
            pace: None,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Progress::default()),
            at: None,
            fault: AnalysisFault::default(),
        }
    }

    /// The project of the twin with `gains` in its source, validated.
    fn validates_with(&self, gains: &Gains) -> Result<(), String> {
        let mut media = self.media.clone();
        media.source = Source::DualFisheye(Box::new(DualFisheye {
            gains: gains.clone(),
            ..self.source.clone()
        }));
        let p = Project::untitled(media, INITIAL_VIEW).map_err(|e| e.to_string())?;
        p.validate().map_err(|e| e.to_string())
    }
}

/// A file's own fingerprint: its length and core's head hash.
fn fingerprint_of(path: &Path) -> Fingerprint {
    Fingerprint {
        bytes: std::fs::metadata(path).unwrap().len(),
        head: head_hash(path).unwrap(),
    }
}

/// The 2 × 768² twin of 60 frames at 29.97 with [`G`] on block 1, which
/// the first, fifth and sixth tests share.
fn t768() -> &'static Twin {
    static T: OnceLock<Twin> = OnceLock::new();
    T.get_or_init(|| {
        Twin::write(
            &gained_spec(768, 60, FrameRate::FPS_29_97, G),
            "t768",
            "gained_spec(768, 60, 29.97)",
        )
    })
}

/// The counts of a run: samples done, samples to do, frames handed out
/// and frames decoded.
fn counts(p: &Progress) -> [u64; 4] {
    [
        p.samples_done.load(Ordering::Relaxed),
        p.samples_total.load(Ordering::Relaxed),
        p.frames_out.load(Ordering::Relaxed),
        p.frames_decoded.load(Ordering::Relaxed),
    ]
}

/// The 2 × 384² twin of 120 frames at 59.94 with [`G`] on block 1,
/// which the two Rule B tests share.
fn b384() -> &'static Twin {
    static T: OnceLock<Twin> = OnceLock::new();
    T.get_or_init(|| {
        Twin::write(
            &gained_spec(384, 120, FrameRate::FPS_59_94, G),
            "rule-b",
            "gained_spec(384, 120, 59.94)",
        )
    })
}

/// [`t768`]'s default analysis, run once a binary, with its counts.
fn t768_outcome() -> &'static (Result<Outcome, AnalysisError>, [u64; 4]) {
    static O: OnceLock<(Result<Outcome, AnalysisError>, [u64; 4])> = OnceLock::new();
    O.get_or_init(|| {
        let t = t768();
        let r = t.request(&t.source);
        let progress = Arc::clone(&r.progress);
        let began = Instant::now();
        let out = analysis::analyse(r);
        eprintln!(
            "t768's analysis: {:.3} s, counts {:?}",
            began.elapsed().as_secs_f64(),
            counts(&progress)
        );
        (out, counts(&progress))
    })
}

/// The 2 × 384² twin of 60 frames at 29.97 with [`G`] on block 1 and its
/// LRV, 2 × 192 by 192, lossless, which the eighth, ninth and tenth
/// tests share.
fn l1() -> &'static Twin {
    static T: OnceLock<Twin> = OnceLock::new();
    T.get_or_init(|| {
        let mut spec = gained_spec(384, 60, FrameRate::FPS_29_97, G);
        spec.lrv = Some(LrvSpec {
            side: 192,
            quality: Quality::Lossless,
        });
        Twin::write(&spec, "l1", "gained_spec(384, 60, 29.97) with its LRV")
    })
}

/// [`l1`]'s analysis with `prefer_lrv`, run once a binary.
fn l1_outcome() -> &'static Result<Outcome, AnalysisError> {
    static O: OnceLock<Result<Outcome, AnalysisError>> = OnceLock::new();
    O.get_or_init(|| {
        let t = l1();
        let mut r = t.request(&t.source);
        r.prefer_lrv = true;
        analysis::analyse(r)
    })
}

/// Whether each stored ratio of `gains` lies within ln 1.01 of `sign`
/// times ln [`G`], channel by channel, saying where not.
fn reads(gains: &Gains, sign: f64) -> Result<(), String> {
    reads_within(gains, sign, [1.01_f64.ln(); 3])
}

/// The LRV's bounds by channel: ln 1.01 for red and green, ln 1.015 for
/// blue. The twin's files are 4:2:0 (yuvj420p), and [`G`]'s red, 5 %
/// over green and blue, reaches blue through the shared chroma: blue
/// reads high by 0.0079 on the 768² master, 0.0088 on the 384² master
/// and 0.0102 on its LRV's 192² halves, red and green within 0.0012
/// throughout, where a twin of one gain in every channel (√2, or 1)
/// reads within 0.001 in every channel on masters and LRVs alike, so
/// the bias is the coding's, not the analysis's (a probe run once
/// while this test was written, its numbers in the unit's report).
fn lrv_tol() -> [f64; 3] {
    [1.01_f64.ln(), 1.01_f64.ln(), 1.015_f64.ln()]
}

/// Whether each stored ratio of `gains` lies within `tol[c]` of `sign`
/// times ln [`G`] in channel `c`, saying where not.
fn reads_within(gains: &Gains, sign: f64, tol: [f64; 3]) -> Result<(), String> {
    let Gains::Auto { log_ratio, .. } = gains else {
        return Err(format!("not an Auto track: {gains:?}"));
    };
    let want = ln_g().map(|l| sign * l);
    let off: Vec<(usize, usize, f32)> = log_ratio
        .iter()
        .enumerate()
        .flat_map(|(s, l)| (0..3).map(move |c| (s, c, l[c])))
        .filter(|&(_, c, l)| (f64::from(l) - want[c]).abs() > tol[c])
        .collect();
    if log_ratio.is_empty() {
        Err("no samples".into())
    } else if off.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "(sample, channel, L) farther than {tol:.5?} from {want:.5?}: {off:?}"
        ))
    }
}

/// The track's input and rate, or a panic for a track that isn't Auto.
fn auto(gains: &Gains) -> (f64, &Vec<[f32; 3]>, &spherecut_core::project::AnalysisInput) {
    match gains {
        Gains::Auto {
            rate_hz,
            log_ratio,
            input,
            ..
        } => (*rate_hz, log_ratio, input),
        other => panic!("not an Auto track: {other:?}"),
    }
}

/// The frame index of `frame` at `rate`, as the walk reads it.
fn index(rate: FrameRate, frame: &VideoFrame) -> u64 {
    rate.time_to_frame(frame.time, Rounding::Nearest).unwrap() as u64
}

/// `frame`'s index at `rate` and a hash of its planes' pictures.
fn picture(rate: FrameRate, frame: &VideoFrame) -> (u64, u64) {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for k in 0..3 {
        let p = frame.plane(k).unwrap();
        for y in 0..p.height as usize {
            p.bytes[y * p.stride..y * p.stride + p.width as usize].hash(&mut h);
        }
    }
    (index(rate, frame), h.finish())
}

/// A sample's pair as a walk hands it over: the sample and each lens's
/// [`picture`].
type Handed = (usize, (u64, u64), (u64, u64));

/// Each lens's frames named in `points`' `Decoded` points, in order.
fn decoded(points: &[Point]) -> [Vec<u64>; 2] {
    let mut out = [Vec::new(), Vec::new()];
    for p in points {
        if let Point::Decoded { lens, frame } = *p {
            out[lens].push(frame);
        }
    }
    out
}

/// Whether every pair handed over, (sample, lens 0's frame, lens 1's
/// frame), is its target's frame on both lenses, and every target's
/// pair came.
fn each_its_target(handed: &[(usize, u64, u64)], targets: &[u64]) -> Result<(), String> {
    let want: Vec<(usize, u64, u64)> = targets
        .iter()
        .enumerate()
        .map(|(s, &m)| (s, m, m))
        .collect();
    if handed == want.as_slice() {
        Ok(())
    } else {
        Err(format!("handed {handed:?}, not {want:?}"))
    }
}

// The tests.

/// M3 plan 16's "a constant planted gain recovered within 1 %", on the
/// 2 × 768² twin of 60 frames at 29.97 with 1.05·√2, √2, √2 on block 1:
/// the 4 Hz instants every 7th frame (Sampling::Every { n: 7 }, 9
/// samples at 30000/7007 Hz by ==), each stored L within ln 1.01 of ln g
/// by block, the track's basis, input and estimator, one segment (synth
/// shutters every frame alike), nothing lost, the project holding it
/// valid, and the counts: 9 of 9 samples, 18 frames handed out, and
/// every frame decoded (each open's first included) counted alike in the
/// outcome and the progress. Control: the same file read under
/// `Binding::Direct` reads −ln g (D65's "the other signs double the
/// mismatch", Appendix B).
#[test]
fn the_analysis_recovers_a_planted_gain_on_the_twin() {
    let _t = timed("the_analysis_recovers_a_planted_gain_on_the_twin");
    let t = t768();
    let (out, c) = t768_outcome();
    let out = out.as_ref().unwrap();
    let (rate_hz, l, input) = auto(&out.gains);
    eprintln!("stored L by sample: {l:?}");
    eprintln!("ln g: {:?}", ln_g());
    assert_eq!(input.frames, Sampling::Every { n: 7 });
    assert_eq!(rate_hz, 30000.0 / 7007.0);
    assert_eq!(l.len(), 9);
    reads(&out.gains, 1.0).unwrap();
    let Gains::Auto {
        basis, estimator, ..
    } = &out.gains
    else {
        unreachable!()
    };
    assert_eq!(*basis, gains_basis(&t.source.tune));
    assert_eq!(*estimator, gain::ESTIMATOR);
    assert_eq!(input.file, Analysed::Master);
    assert_eq!(input.fingerprint, t.fingerprint);
    assert_eq!(out.starts, vec![0]);
    assert_eq!(out.one_segment, None);
    assert!(out.lost.is_empty(), "{:?}", out.lost);
    assert_eq!(out.lrv_passed_over, None);
    t.validates_with(&out.gains).unwrap();
    let [done, total, frames_out, frames_decoded] = *c;
    assert_eq!((done, total, frames_out), (9, 9, 18));
    assert_eq!(out.frames_decoded, frames_decoded);
    eprintln!(
        "frames decoded: {frames_decoded} (both decoders' counts at the end, each open's first \
         frame included), against 2 × 57 up to the last target"
    );
    assert!(frames_decoded >= 2 * 57, "{frames_decoded}");
    // Each frame is decoded at most once: the walk reads each stream from
    // its open on, so no frame is counted twice (frame 0 was, under Rule
    // A, when its first read sought back to the open's frame).
    assert!(
        frames_decoded <= 2 * 60,
        "{frames_decoded} decoded of the two streams' 2 × 60 frames"
    );

    // Control: block 1 read on track 1, the binding taken as Direct.
    let direct = DualFisheye {
        geometry: spherecut_sphere::rig::Geometry {
            binding: Binding::Direct,
            ..t.source.geometry.clone()
        },
        ..t.source.clone()
    };
    let crossed = analysis::analyse(t.request(&direct)).unwrap();
    eprintln!(
        "control, the binding taken as Direct: L {:?}",
        auto(&crossed.gains).1
    );
    must_fail("the binding taken as Direct", reads(&crossed.gains, 1.0));
    reads(&crossed.gains, -1.0).unwrap();
}

/// M3 plan 16's Rule B: at 59.94 the walk catches each lens up to each
/// 4 Hz instant (every 15th frame, 8 targets from 0 to 105 of 120
/// frames), handing over frame m_k on both lenses and receiving no
/// other frame. Synth codes every frame as a reference, so the decoder
/// has nothing to skip here (the skip is asserted on Pat's takes 006 and
/// 007 by unit (d)'s `p_gain_on_pats_takes`): frames decoded is printed
/// beside the 2 × 106 frames up to the last target. Controls: the frame
/// check against targets a frame late fails; and Rule A at 59.94
/// (`AnalysisFault::rule_a_always`) receives every frame from 0 to 105,
/// which the "targets alone" check sees.
#[test]
fn rule_b_reaches_each_target_past_frames_it_skips() {
    let _t = timed("rule_b_reaches_each_target_past_frames_it_skips");
    let rate = FrameRate::FPS_59_94;
    let t = b384();
    let targets = analysis::targets(rate, 120, Frames::FourHz, &[]).unwrap();
    assert_eq!(targets, (0..8).map(|k| 15 * k).collect::<Vec<u64>>());

    // A walk, its pairs' frames and its Decoded points.
    let run = |fault: AnalysisFault| {
        let points = Mutex::new(Vec::new());
        let hook = |p: Point| points.lock().unwrap().push(p);
        let mut r = t.request(&t.source);
        r.at = Some(&hook);
        r.fault = fault;
        let progress = Arc::clone(&r.progress);
        let mut handed = Vec::new();
        analysis::walk(&r, &targets, &mut |s, [a, b]| {
            handed.push((s, index(rate, a), index(rate, b)));
            Ok(())
        })
        .unwrap();
        drop(r);
        (
            handed,
            decoded(&points.into_inner().unwrap()),
            counts(&progress),
        )
    };
    let alone = |seen: &[Vec<u64>; 2]| -> Result<(), String> {
        if seen.iter().all(|s| *s == targets) {
            Ok(())
        } else {
            Err(format!(
                "lens 0 received {} frames and lens 1 {}, not the targets alone: {seen:?}",
                seen[0].len(),
                seen[1].len()
            ))
        }
    };

    let (handed, seen, c) = run(AnalysisFault::default());
    each_its_target(&handed, &targets).unwrap();
    alone(&seen).unwrap();
    assert_eq!(c[2], 16, "frames out");
    eprintln!(
        "Rule B: frames decoded {} against 2 × 106 up to the last target",
        c[3]
    );

    // Control 1: the targets a frame late.
    let late: Vec<u64> = targets.iter().map(|m| m + 1).collect();
    let e = must_fail("targets a frame late", each_its_target(&handed, &late));
    eprintln!("control, targets a frame late: {e}");

    // Control 2: Rule A at 59.94.
    let (_, every, c) = run(AnalysisFault {
        rule_a_always: true,
        ..AnalysisFault::default()
    });
    let e = must_fail("Rule A at 59.94", alone(&every));
    assert!(every.iter().all(|s| *s == (0..=105).collect::<Vec<u64>>()));
    eprintln!("control, Rule A at 59.94: {e}; frames decoded {}", c[3]);
}

/// M3 plan 16's Rule B in a stream that reorders: two 384² tracks of
/// x264 at 59.94 with a B-frame between each two P-frames (`bf=1`, no
/// B-pyramid) that nothing refers to, so that frame 15's B-frame comes
/// after frame 16's P-frame, muxed into one MP4 read under [`b384`]'s
/// source. The walk asks the decoder to skip again after each target's
/// catch-up (`RearmSkip`), and hands over at every target the frames
/// Rule A (`AnalysisFault::rule_a_always`) hands over, picture for
/// picture: the decoder holds frames back to reorder them, so it skips
/// nothing after the packet that ends a catch-up. Control: skipping
/// again regardless (`AnalysisFault::rearm_reordered`) skips the
/// B-frames of targets 15, 45, 75 and 105, which come after the P-frames
/// that end their catch-ups, and loses those targets. The walks decode
/// in software, so that their pictures are in memory on every machine:
/// where `Auto` decodes in hardware, as Vulkan does on odin, a frame
/// stays on the GPU and has no planes to compare.
#[test]
fn rule_b_reads_a_stream_that_reorders_as_rule_a_does() {
    let _t = timed("rule_b_reads_a_stream_that_reorders_as_rule_a_does");
    let began = Instant::now();
    let rate = FrameRate::FPS_59_94;
    let t = b384();
    let dir = files_dir().join("rule-b-bframes");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let settings = VideoSettings {
        encoder: "libx264".into(),
        width: 384,
        height: 384,
        rate,
        layout: PixelLayout::Yuv420p,
        options: [
            ("bf", "1"),
            ("g", "121"),
            ("preset", "ultrafast"),
            (
                "x264-params",
                "b-adapt=0:b-pyramid=none:scenecut=0:log-level=error",
            ),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .to_vec(),
        color: ColorTags::BT709_LIMITED,
        edit_start: 0,
        time_base: None,
        crop_left: 0,
        device: None,
    };
    let lenses: Vec<PathBuf> = (0..2_usize)
        .map(|k| {
            let path = dir.join(format!("lens{k}.mp4"));
            let mut w = Mp4Writer::create(&path, &settings, None).unwrap();
            for i in 0..120_usize {
                let luma = (0..384 * 384)
                    .map(|p| (16 + (p % 384 + p / 384 + 2 * i + 40 * k) % 200) as u8)
                    .collect();
                let chroma = vec![(100 + i % 50) as u8; 192 * 192];
                w.push_video(&YuvPlanes::U8([luma, chroma.clone(), chroma]))
                    .unwrap();
            }
            w.finish().unwrap()
        })
        .collect();
    let muxed = mux_video_streams(&[&lenses[0], &lenses[1]], &dir.join("bframes.mp4")).unwrap();
    eprintln!(
        "two tracks of 120 frames with B-frames: {} bytes, written in {:.3} s",
        std::fs::metadata(&muxed).unwrap().len(),
        began.elapsed().as_secs_f64()
    );
    let source = DualFisheye {
        tracks: [0, 1],
        ..t.source.clone()
    };
    let targets = analysis::targets(rate, 120, Frames::FourHz, &[]).unwrap();

    // Each target's pair handed over: its sample and each lens's picture.
    let run = |fault: AnalysisFault| {
        let mut r = t.request(&source);
        r.path = &muxed;
        r.fingerprint = fingerprint_of(&muxed);
        r.decoder = Decoder::Software;
        r.fault = fault;
        let mut handed = Vec::new();
        analysis::walk(&r, &targets, &mut |s, [a, b]| {
            handed.push((s, picture(rate, a), picture(rate, b)));
            Ok(())
        })
        .unwrap();
        handed
    };
    let rule_a = run(AnalysisFault {
        rule_a_always: true,
        ..AnalysisFault::default()
    });
    assert_eq!(
        rule_a.iter().map(|h| h.1.0).collect::<Vec<u64>>(),
        targets,
        "Rule A's frames"
    );
    // The targets not handed over as Rule A hands them over.
    let alike = |got: &[Handed]| -> Result<(), Vec<u64>> {
        let wrong: Vec<u64> = rule_a
            .iter()
            .filter(|a| !got.contains(a))
            .map(|a| targets[a.0])
            .collect();
        if wrong.is_empty() && got.len() == rule_a.len() {
            Ok(())
        } else {
            Err(wrong)
        }
    };
    alike(&run(AnalysisFault::default())).unwrap();
    let lost = must_fail(
        "skipping again regardless",
        alike(&run(AnalysisFault {
            rearm_reordered: true,
            ..AnalysisFault::default()
        })),
    );
    eprintln!("control, skipping again regardless: targets {lost:?} not read as Rule A reads them");
    assert!(lost.iter().all(|m| m % 2 == 1), "{lost:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// M3 plan 16's restarts "at each of record 4's exposure steps", on
/// 2 × 384² twins of 60 frames at 29.97 (field 24's frame at item 5),
/// each written and removed in turn: the shutter scaled by 1.2 from item
/// i0 + 30 on (|Δ ln s| 0.18) steps at frame 30 alone, of 63 shutters to
/// the record's end, and restarts at sample 5 (frame 35); from item i0 +
/// 28, at frame 28 and sample 4 (frame 28 is sample 4's own); scaled by
/// 1.04 (0.039, under STEP_LN), no restart; no record 4, `NoRecord` and
/// one segment with its words; and field 24 a stamp no item has,
/// `NotPlaced` in `FrameClockError`'s words and one segment saying so.
/// Control: a reader taking frame n's shutter from item n, not i0 + n,
/// puts the first plant's step at frame 35 and the second's at 33, whose
/// restart is sample 5.
#[test]
fn record_4s_steps_restart_the_track_and_a_file_without_one_is_one_segment() {
    let _t = timed("record_4s_steps_restart_the_track_and_a_file_without_one_is_one_segment");
    let rate = FrameRate::FPS_29_97;
    let scaled = |from: usize, by: f64| {
        let mut spec = gained_spec(384, 60, rate, G);
        for e in &mut spec.records.exposure[I0_29_97 + from..] {
            e.seconds *= by;
        }
        spec
    };
    // The frames whose shutter steps by more than STEP_LN from the one
    // before.
    let steps = |s: &[f64]| -> Vec<usize> {
        (1..s.len())
            .filter(|&n| (s[n].ln() - s[n - 1].ln()).abs() > gain::STEP_LN)
            .collect()
    };
    // The record and the analysis of `spec`, its twin then removed.
    let run = |spec: &InsvSpec, dir: &str| {
        let t = Twin::write(spec, dir, dir);
        let record = exposure_record(&t.master);
        let out = analysis::analyse(t.request(&t.source)).unwrap();
        std::fs::remove_dir_all(&t.dir).unwrap();
        (record, out)
    };

    let a = scaled(30, 1.2);
    let (record, out) = run(&a, "record-30");
    let shutters = record.unwrap().shutter_s;
    assert_eq!(shutters.len(), 63);
    assert_eq!(steps(&shutters), vec![30]);
    assert_eq!(out.starts, vec![0, 5]);
    assert_eq!(out.one_segment, None);

    let b = scaled(28, 1.2);
    let (record, out) = run(&b, "record-28");
    assert_eq!(steps(&record.unwrap().shutter_s), vec![28]);
    assert_eq!(out.starts, vec![0, 4]);

    let (record, out) = run(&scaled(30, 1.04), "record-small");
    assert_eq!(steps(&record.unwrap().shutter_s), Vec::<usize>::new());
    assert_eq!(out.starts, vec![0]);

    let mut none = gained_spec(384, 60, rate, G);
    none.records.exposure.clear();
    let (record, out) = run(&none, "record-none");
    let e = record.unwrap_err();
    assert_eq!(e, ExposureRecordError::NoRecord);
    assert_eq!(out.starts, vec![0]);
    assert_eq!(out.one_segment, Some(e.to_string()));
    eprintln!("no record 4: {e}");

    let mut unplaced = gained_spec(384, 60, rate, G);
    for f in &mut unplaced.records.metadata {
        if let (24, Value::Varint(us)) = (f.number, &mut f.value) {
            *us += 1;
        }
    }
    let (record, out) = run(&unplaced, "record-unplaced");
    let e = record.unwrap_err();
    assert!(
        matches!(&e, ExposureRecordError::NotPlaced(w) if w.contains("is none of the exposure record's stamps")),
        "{e}"
    );
    assert_eq!(out.starts, vec![0]);
    assert_eq!(out.one_segment, Some(e.to_string()));
    eprintln!("field 24 a stamp no item has: {e}");

    // Control: frame n's shutter read from item n.
    let by_item =
        |items: &[ExposureItem]| -> Vec<f64> { items.iter().map(|e| e.seconds).collect() };
    let at_30 = |s: &[f64]| -> Result<(), String> {
        let found = steps(s);
        if found == [30] {
            Ok(())
        } else {
            Err(format!("steps at frames {found:?}, not at 30"))
        }
    };
    let e = must_fail(
        "frame n's shutter from item n",
        at_30(&by_item(&a.records.exposure)),
    );
    eprintln!("control, the first plant read by item: {e}");
    let targets = analysis::targets(rate, 60, Frames::FourHz, &[]).unwrap();
    let starts = gain::restarts(&by_item(&b.records.exposure), &targets);
    let e = must_fail(
        "frame n's shutter from item n, the frame-28 plant",
        if starts == [0, 4] {
            Ok(())
        } else {
            Err(format!(
                "a step at frame {:?} restarts {starts:?}",
                steps(&by_item(&b.records.exposure))
            ))
        },
    );
    eprintln!("control, the frame-28 plant read by item: {e}");
}

/// M3 plan 16's "on the export's path (K1's choice ...)": the analysis
/// of the 768² twin reports its decode as an export of the same twin
/// does on this machine: in hardware where the machine decodes HEVC
/// (Vulkan on odin), or in software with the fallback that says why
/// (on the cloud box `hw_unsupported` from Vulkan, the doctor's checks
/// finding lavapipe unable to decode HEVC and no VA-API device, its
/// words printed), and never in software without one; a source naming
/// one stream for both lenses is refused before any open, in
/// `check_tracks`'s words; and a pair whose lens 1 starts a frame late
/// (`InsvFault::StartPtsDiffer`, at 2 × 384² to keep the binary short)
/// is refused in the lock's words naming "start" before any frame is
/// read. Control: `Decoder::Software` reports no fallback, unlike the
/// export's `Auto`.
#[test]
fn the_analysis_opens_the_pair_as_the_export_does() {
    let _t = timed("the_analysis_opens_the_pair_as_the_export_does");
    let t = t768();
    let (out, _) = t768_outcome();
    let out = out.as_ref().unwrap();

    // The export of the same twin, its first three frames.
    let scratch = common::Scratch::new("analysis-decode");
    let trim = Range {
        start: Time::ZERO,
        end: common::secs(3003, 30000),
    };
    let flat = Output::Flat {
        aspect: Aspect::Square,
        short_side: 1080,
    };
    let mut p = common::project(&t.master, trim, flat, Codec::H264, 0.0);
    let media = p.the_clip().media;
    p.apply(&[Edit::SetSource {
        media,
        source: Source::DualFisheye(Box::new(t.source.clone())),
    }])
    .unwrap();
    let exported = common::export(&p, &scratch.0.join("pair.mp4")).decode;
    eprintln!("the analysis's decode: {:?}", out.decode);
    eprintln!("the export's decode: {exported:?}");
    assert_eq!(out.decode, exported);
    match &exported.fallback {
        Some(f) => {
            eprintln!("the fallback: {} from {}: {}", f.code, f.from, f.reason);
            assert_eq!(exported.path, "software");
        }
        None => assert_ne!(
            exported.path, "software",
            "Auto decoded in software without saying why"
        ),
    }

    // One stream named for both lenses.
    let points = Mutex::new(Vec::new());
    let hook = |p: Point| points.lock().unwrap().push(p);
    let t0 = t.source.tracks[0];
    let twice = DualFisheye {
        tracks: [t0, t0],
        ..t.source.clone()
    };
    let mut r = t.request(&twice);
    r.at = Some(&hook);
    let e = analysis::analyse(r).unwrap_err();
    eprintln!("one stream twice: {e}");
    assert_eq!(
        e,
        AnalysisError::Refused(format!(
            "the source's tracks name stream {t0} twice: each lens is a stream of its own"
        ))
    );
    let seen = std::mem::take(&mut *points.lock().unwrap());
    assert!(
        !seen.iter().any(|p| matches!(p, Point::Opened(_))),
        "{seen:?}"
    );

    // Lens 1 muxed a frame late.
    let mut late = gained_spec(384, 60, FrameRate::FPS_29_97, G);
    late.fault = Some(InsvFault::StartPtsDiffer);
    let lt = Twin::write(
        &late,
        "start-late",
        "gained_spec(384, 60, 29.97), lens 1 late",
    );
    let mut r = lt.request(&lt.source);
    r.at = Some(&hook);
    let progress = Arc::clone(&r.progress);
    let e = analysis::analyse(r).unwrap_err();
    eprintln!("lens 1 a frame late: {e}");
    assert!(
        matches!(&e, AnalysisError::Refused(w) if w.contains("(start)")),
        "{e}"
    );
    assert_eq!(counts(&progress)[2], 0, "frames out");
    let seen = std::mem::take(&mut *points.lock().unwrap());
    assert_eq!(decoded(&seen), [Vec::<u64>::new(), Vec::new()], "{seen:?}");
    std::fs::remove_dir_all(&lt.dir).unwrap();

    // Control: the decoder in software.
    let mut r = t.request(&t.source);
    r.decoder = Decoder::Software;
    let software = analysis::walk(&r, &[0], &mut |_, _| Ok(())).unwrap();
    eprintln!("control, Decoder::Software: {software:?}");
    let equal = |a: &DecodeReport| -> Result<(), String> {
        if *a == exported {
            Ok(())
        } else {
            Err(format!("{a:?} isn't the export's {exported:?}"))
        }
    };
    must_fail("Decoder::Software", equal(&software));
}

/// M3 plan 16's lockstep: lens 1 handed frame m_k + 1 from sample 3 on
/// (`AnalysisFault::late`, the drift the export's `Plant::Moved` plants
/// inside its crate) fails `Apart`, naming lens 1 and sample 3's time,
/// frame 21's. Control: the fault off, the same run ends Ok.
#[test]
fn a_lens_read_a_frame_late_fails_apart_naming_it() {
    let _t = timed("a_lens_read_a_frame_late_fails_apart_naming_it");
    let t = t768();
    let mut r = t.request(&t.source);
    r.fault.late = Some((1, 3));
    let e = analysis::analyse(r);
    let at = FrameRate::FPS_29_97.frame_to_time(21).unwrap();
    let apart = |r: &Result<Outcome, AnalysisError>| -> Result<(), String> {
        match r {
            Err(AnalysisError::Apart { lens: 1, at: a }) if *a == at => Ok(()),
            other => Err(format!(
                "not apart at lens 1, {at:?}: {:?}",
                other.as_ref().map(|_| ())
            )),
        }
    };
    eprintln!(
        "lens 1 a frame late from sample 3: {:?}",
        e.as_ref().map(|_| ())
    );
    apart(&e).unwrap();

    // Control: the fault off.
    let (out, _) = t768_outcome();
    must_fail("the fault off", apart(out));
}

/// A twin read to its stream's end counts no frame twice: the 2 × 384²
/// twin of 57 frames at 29.97, whose last target, frame 56, is its last
/// frame, decodes at most its two streams' 2 × 57 frames, each open's
/// first frame included. Control: Rule A's first read made by a seek to
/// the start, which decodes frame 0 again (`reread_first`), counts more.
#[test]
fn a_walk_to_the_streams_end_counts_no_frame_twice() {
    let _t = timed("a_walk_to_the_streams_end_counts_no_frame_twice");
    let t = Twin::write(
        &gained_spec(384, 57, FrameRate::FPS_29_97, G),
        "end",
        "gained_spec(384, 57, 29.97)",
    );
    let run = |fault: AnalysisFault| {
        let mut r = t.request(&t.source);
        r.fault = fault;
        let progress = Arc::clone(&r.progress);
        let out = analysis::analyse(r).unwrap();
        let c = counts(&progress);
        assert_eq!(out.frames_decoded, c[3]);
        (out, c)
    };
    let (out, [done, total, frames_out, frames_decoded]) = run(AnalysisFault::default());
    assert_eq!((done, total, frames_out), (9, 9, 18));
    reads(&out.gains, 1.0).unwrap();
    eprintln!("frames decoded: {frames_decoded}, of the two streams' 2 × 57 frames");
    assert!(frames_decoded <= 2 * 57, "{frames_decoded}");

    // Control: frame 0 decoded again by a seek back to it.
    let (_, [.., again]) = run(AnalysisFault {
        reread_first: true,
        ..AnalysisFault::default()
    });
    eprintln!("control, Rule A's first read a seek to the start: {again} decoded");
    must_fail("frame 0 read again by a seek", at_most(again, 2 * 57));
    std::fs::remove_dir_all(&t.dir).unwrap();
}

/// Where sample `n` (from 0) of the MP4 `bytes`' video track `track`
/// lies: its first byte and its size, by the track's own tables.
fn sample_at(bytes: &[u8], track: usize, n: usize) -> (usize, usize) {
    let tree = mp4::read(&mut std::io::Cursor::new(bytes)).unwrap();
    let video = |t: &&mp4::Mp4Box| mp4::handler_type(t).is_some_and(|h| h.0 == *b"vide");
    let trak = tree.tracks().filter(video).nth(track).unwrap();
    // A table's 32-bit words after its version and flags.
    let words = |name: &[u8; 4]| -> Option<Vec<usize>> {
        let table = trak.path(&[b"mdia", b"minf", b"stbl", name])?;
        let words = table.payload[4..].as_chunks::<4>().0;
        Some(
            words
                .iter()
                .map(|&w| u32::from_be_bytes(w) as usize)
                .collect(),
        )
    };
    let sizes = words(b"stsz").unwrap();
    assert_eq!(sizes[0], 0, "the twin's samples have a size each");
    let size = |s: usize| sizes[2 + s];
    let runs = words(b"stsc").unwrap();
    let runs: Vec<[usize; 3]> = runs[1..].as_chunks::<3>().0.to_vec();
    let chunks = words(b"stco").expect("the twin is under 4 GiB");
    let mut first = 0;
    for (c, &at) in chunks[1..].iter().enumerate() {
        let run = runs.iter().rev().find(|r| r[0] <= c + 1).unwrap();
        if n < first + run[1] {
            return (at + (first..n).map(size).sum::<usize>(), size(n));
        }
        first += run[1];
    }
    panic!("track {track} has no sample {n}");
}

/// The bytes of the first slice of `track`'s sample `n` in the MP4
/// `bytes`, past its NAL unit's header: NAL units with 4-byte lengths,
/// HEVC's with a 2-byte header and a type under 32, H.264's with a 1-byte
/// header and a type of 1 to 5.
fn slice_at(bytes: &[u8], track: usize, n: usize, hevc: bool) -> std::ops::Range<usize> {
    let (mut at, size) = sample_at(bytes, track, n);
    let end = at + size;
    while at + 4 < end {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let first = bytes[at + 4];
        let header = if hevc { 2 } else { 1 };
        if (hevc && (first >> 1) & 0x3f < 32) || (!hevc && (1..=5).contains(&(first & 0x1f))) {
            return at + 4 + header..at + 4 + len;
        }
        at += 4 + len;
    }
    panic!("sample {n} of track {track} has no slice");
}

/// A damaged file's samples are held, not measured, from the damage to
/// the next keyframe (M3.21's review), on the 2 × 384² twin of 60 frames
/// at 29.97 with an IDR every 30, and its LRV. The first GOP's damaged
/// samples are held, the second's are measured, and the track reads the
/// planted gain.
///
/// - The LRV (H.264), frame 0's slice data broken: the decoder conceals
///   it, flags that one picture, and predicts the rest of the GOP from
///   it, so the samples of frames 0 to 28 are held. (An IDR, since
///   concealment copies the picture before into any other, and the twin is
///   still.)
/// - The master (HEVC), frame 12's slice header zeroed on track 1, between
///   two samples: FFmpeg 6.1 says so and decodes the rest of the GOP from
///   a grey stand-in, and 8.0 and later drop it. The samples of frames 14,
///   21 and 28 are held, and so may be the two before them, which a
///   decoder of 16 threads hands out after it has met the damage. 7.1 says
///   nothing of it (D29's limits), so this half isn't run there.
///
/// Control: where the decoder hands such frames out, measuring them as
/// any other (`damage_kept`) reads another gain.
#[test]
fn a_damaged_gop_is_held_and_the_next_is_measured() {
    let _t = timed("a_damaged_gop_is_held_and_the_next_is_measured");
    let mut spec = gained_spec(384, 60, FrameRate::FPS_29_97, G);
    spec.keyint = Some(30);
    spec.lrv = Some(LrvSpec {
        side: 192,
        quality: Quality::Lossless,
    });
    let what = "gained_spec(384, 60, 29.97), an IDR every 30, with its LRV";
    let t = Twin::write(&spec, "damaged", what);
    let run = |prefer_lrv: bool, damage_kept: bool| {
        let mut r = t.request(&t.source);
        r.prefer_lrv = prefer_lrv;
        r.fault.damage_kept = damage_kept;
        analysis::analyse(r).unwrap()
    };
    for (what, lrv) in [("the LRV", true), ("the master", false)] {
        let path = if lrv {
            t.lrv.as_deref().unwrap()
        } else {
            &t.master
        };
        let tol = if lrv { lrv_tol() } else { [1.01_f64.ln(); 3] };
        let whole = run(lrv, false);
        assert!(whole.lost.is_empty(), "{what}, whole: {:?}", whole.lost);
        reads_within(&whole.gains, 1.0, tol).unwrap();

        let mut bytes = std::fs::read(path).unwrap();
        let slice = slice_at(&bytes, usize::from(!lrv), if lrv { 0 } else { 12 }, !lrv);
        if lrv {
            let third = slice.len() / 3;
            bytes[slice.start + third..slice.end - third].fill(0x55);
        } else {
            bytes[slice.start..slice.start + 6].fill(0);
        }
        std::fs::write(path, &bytes).unwrap();
        if !lrv && silent_on_lost_hevc() {
            not_run_here("the master's damaged GOP: this FFmpeg's HEVC decoder says nothing of it");
            continue;
        }

        let out = run(lrv, false);
        assert_eq!(out.lrv_passed_over, None, "{what}");
        eprintln!("{what}: held {:?}, of {} samples", out.lost, out.raw.len());
        let first = if lrv { 0 } else { 2 };
        assert!(
            (first..5).all(|s| out.lost.contains(&s)),
            "{what}: {:?}",
            out.lost
        );
        assert!(out.lost.iter().all(|&s| s < 5), "{what}: {:?}", out.lost);
        assert!(out.lost.iter().all(|&s| out.raw[s] == [None; 3]), "{what}");
        assert_eq!(out.raw[5..], whole.raw[5..], "{what}");
        reads_within(&out.gains, 1.0, tol).unwrap();

        // Control: the same frames measured.
        let kept = run(lrv, true);
        eprintln!(
            "control, {what}'s damage kept: held {:?}, raw {:.3?}",
            kept.lost,
            &kept.raw[..5]
        );
        if (first..5).all(|s| kept.lost.contains(&s)) {
            eprintln!("this FFmpeg drops the damaged pictures: nothing to measure by mistake");
        } else {
            let name = format!("{what}'s damaged frames measured as any other");
            must_fail(&name, reads_within(&kept.gains, 1.0, tol));
        }
    }
    std::fs::remove_dir_all(&t.dir).unwrap();
}

/// Above 30 fps, where the walk sees the target frames alone, a hold ends
/// at the file's keyframe all the same, though no target falls on one: the
/// 2 × 384² twin of 90 frames at 50 fps with an IDR every 40, its targets
/// every 13 frames, damaged on track 1 in frame 18. The samples of frames
/// 26 and 39 are held, and the one of frame 13 may be; those of frames 52
/// to 78 are measured. Control: a hold that ends only at a target that is
/// a keyframe would hold them too, none being one.
#[test]
fn above_30_fps_a_hold_ends_at_a_keyframe_no_target_falls_on() {
    let _t = timed("above_30_fps_a_hold_ends_at_a_keyframe_no_target_falls_on");
    if silent_on_lost_hevc() {
        not_run_here("a hold above 30 fps: this FFmpeg's HEVC decoder says nothing of the damage");
        return;
    }
    let mut spec = gained_spec(384, 90, FrameRate::FPS_50, G);
    spec.keyint = Some(40);
    let t = Twin::write(
        &spec,
        "damaged-50",
        "gained_spec(384, 90, 50), an IDR every 40",
    );
    let whole = analysis::analyse(t.request(&t.source)).unwrap();
    assert_eq!((whole.raw.len(), whole.lost.len()), (7, 0));
    let Gains::Auto { input, .. } = &whole.gains else {
        panic!("{:?}", whole.gains);
    };
    assert_eq!(input.frames, Sampling::Every { n: 13 });
    must_fail(
        "a target of frames 52 to 78 on a keyframe",
        [52, 65, 78].iter().any(|m| m % 40 == 0),
    );

    let mut bytes = std::fs::read(&t.master).unwrap();
    let slice = slice_at(&bytes, 1, 18, true);
    bytes[slice.start..slice.start + 6].fill(0);
    std::fs::write(&t.master, &bytes).unwrap();
    let out = analysis::analyse(t.request(&t.source)).unwrap();
    eprintln!("held {:?}, of {} samples", out.lost, out.raw.len());
    assert!(
        out.lost.contains(&2) && out.lost.contains(&3),
        "{:?}",
        out.lost
    );
    assert!(
        out.lost.iter().all(|s| (1..4).contains(s)),
        "{:?}",
        out.lost
    );
    assert_eq!(out.raw[4..], whole.raw[4..]);
    std::fs::remove_dir_all(&t.dir).unwrap();
}

/// Whether FFmpeg's HEVC decoder skips a picture whose slice header is
/// broken without an error or a flag on the pictures after it: from 7.1
/// (libavcodec 61.19) to before 8.0 (62.11), as synth's seek test has it.
fn silent_on_lost_hevc() -> bool {
    spherecut_media::lib_versions()
        .iter()
        .find(|v| v.0 == "libavcodec")
        .is_some_and(|&(_, major, minor, _)| ((61, 19)..(62, 11)).contains(&(major, minor)))
}

/// M3 plan 16's "on the LRV when verified": the 384² twin's LRV (2 ×
/// 192 by 192, r 1) read by its halves, the left track 1's and the right
/// track 0's, gives the planted gain with the LRV's own fingerprint and
/// the 4 Hz instants at its rate (red and green within ln 1.01, blue
/// within ln 1.015 for the 4:2:0 coding's bias, [`lrv_tol`]); and a
/// 59.94 master's LRV (r 2, 30
/// frames at 29.97) with the shutter scaled by 1.2 from master frame 30
/// restarts at LRV sample 3 (LRV frame 21, master frame 42, the first
/// whose master frame reaches 30). Control: the halves given to the
/// other tracks read −ln g.
#[test]
fn the_analysis_reads_a_verified_lrv_by_its_halves() {
    let _t = timed("the_analysis_reads_a_verified_lrv_by_its_halves");
    let t = l1();
    let out = l1_outcome().as_ref().unwrap();
    let (rate_hz, l, input) = auto(&out.gains);
    eprintln!("the LRV's L by sample: {l:?}");
    let lrv = t.lrv.as_deref().unwrap();
    assert_eq!(input.file, Analysed::Lrv);
    assert_eq!(input.fingerprint, fingerprint_of(lrv));
    assert_eq!(input.frames, Sampling::Every { n: 7 });
    assert_eq!(rate_hz, 30000.0 / 7007.0);
    let miss: Vec<f64> = (0..3).map(|c| f64::from(l[0][c]) - ln_g()[c]).collect();
    eprintln!(
        "the LRV's miss by channel: {miss:.5?}, against {:.5?}",
        lrv_tol()
    );
    reads_within(&out.gains, 1.0, lrv_tol()).unwrap();
    assert_eq!(out.lrv_passed_over, None);

    // r 2, a step at master frame 30.
    let mut spec = gained_spec(384, 60, FrameRate::FPS_59_94, G);
    spec.lrv = Some(LrvSpec {
        side: 192,
        quality: Quality::Lossless,
    });
    for e in &mut spec.records.exposure[I0_59_94 + 30..] {
        e.seconds *= 1.2;
    }
    let t2 = Twin::write(&spec, "l2", "gained_spec(384, 60, 59.94) with its LRV, r 2");
    let mut r = t2.request(&t2.source);
    r.prefer_lrv = true;
    let out2 = analysis::analyse(r).unwrap();
    let (rate_hz, l, input) = auto(&out2.gains);
    eprintln!(
        "r 2: L {l:?}, starts {:?}, the LRV's {} samples",
        out2.starts,
        l.len()
    );
    assert_eq!(input.file, Analysed::Lrv);
    assert_eq!(input.frames, Sampling::Every { n: 7 });
    assert_eq!(rate_hz, 30000.0 / 7007.0);
    assert_eq!(l.len(), 5, "the LRV's 30 frames at n 7");
    assert_eq!(out2.starts, vec![0, 3]);
    std::fs::remove_dir_all(&t2.dir).unwrap();

    // Control: the halves given to the other tracks.
    let mut r = t.request(&t.source);
    r.prefer_lrv = true;
    r.fault.lrv_halves_swapped = true;
    let swapped = analysis::analyse(r).unwrap();
    eprintln!(
        "control, the halves swapped: L {:?}",
        auto(&swapped.gains).1
    );
    must_fail(
        "the halves swapped",
        reads_within(&swapped.gains, 1.0, lrv_tol()),
    );
    reads_within(&swapped.gains, -1.0, lrv_tol()).unwrap();
}

/// A source naming its lenses in the other order, tracks [1, 0], reads
/// on the LRV as on the master: [`l1`] with `prefer_lrv` stores
/// `Analysed::Lrv`, each half at the place of the stream it shows (the
/// left, stream 1's, at place 0), so that both read about −ln g, block
/// 1's lens now at place 0: the master within ln 1.01, the LRV within
/// [`lrv_tol`]. Control: the halves placed by the file's tracks whatever
/// the source's order, as the walk placed them before, which on this
/// source is `lrv_halves_swapped`'s placing, read +ln g.
#[test]
fn an_lrv_under_tracks_in_the_other_order_reads_as_its_master_does() {
    let _t = timed("an_lrv_under_tracks_in_the_other_order_reads_as_its_master_does");
    let t = l1();
    let [t0, t1] = t.source.tracks;
    let reversed = DualFisheye {
        tracks: [t1, t0],
        ..t.source.clone()
    };
    let read = |prefer_lrv: bool, fault: AnalysisFault| {
        let mut r = t.request(&reversed);
        r.prefer_lrv = prefer_lrv;
        r.fault = fault;
        analysis::analyse(r).unwrap()
    };
    let master = read(false, AnalysisFault::default());
    let lrv = read(true, AnalysisFault::default());
    eprintln!(
        "tracks {:?}: the master's L {:?}, the LRV's {:?}",
        reversed.tracks,
        auto(&master.gains).1.first(),
        auto(&lrv.gains).1.first()
    );
    assert_eq!(auto(&master.gains).2.file, Analysed::Master);
    assert_eq!(auto(&lrv.gains).2.file, Analysed::Lrv);
    assert_eq!(lrv.lrv_passed_over, None);
    reads(&master.gains, -1.0).unwrap();
    reads_within(&lrv.gains, -1.0, lrv_tol()).unwrap();

    // Control: the halves placed by the file's tracks, as before.
    let by_track = read(
        true,
        AnalysisFault {
            lrv_halves_swapped: true,
            ..AnalysisFault::default()
        },
    );
    eprintln!(
        "control, the halves placed by the file's tracks: L {:?}",
        auto(&by_track.gains).1.first()
    );
    must_fail(
        "the halves placed by the file's tracks",
        reads_within(&by_track.gains, -1.0, lrv_tol()),
    );
}

/// M3 plan 16's "else on the master": the 384² twin's master beside the
/// LRV of another recording of its name, whose record 4 differs in one
/// shutter, is read as the master (its own fingerprint), with
/// `verify_companion`'s why in `lrv_passed_over`; and a master with no
/// LRV beside it is read with words saying there is none. Control: the
/// twin's own LRV is chosen.
#[test]
fn an_lrv_that_isnt_verified_is_passed_over_for_the_master() {
    let _t = timed("an_lrv_that_isnt_verified_is_passed_over_for_the_master");
    let t = l1();
    let mut other = gained_spec(384, 60, FrameRate::FPS_29_97, G);
    other.lrv = Some(LrvSpec {
        side: 192,
        quality: Quality::Lossless,
    });
    other.records.exposure[I0_29_97].seconds *= 1.1;
    let o = Twin::write(&other, "other", "another recording of l1's name");

    // l1's master beside the other's LRV, under l1's LRV's name.
    let name = |p: &Path| p.file_name().unwrap().to_owned();
    let dir = files_dir().join("unverified");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let master = dir.join(name(&t.master));
    std::fs::copy(&t.master, &master).unwrap();
    let lrv = dir.join(name(t.lrv.as_deref().unwrap()));
    std::fs::copy(o.lrv.as_deref().unwrap(), &lrv).unwrap();
    std::fs::remove_dir_all(&o.dir).unwrap();
    let c = verify_companion(
        &probe(&master).unwrap(),
        &master,
        spherecut_media::Source::path(&lrv),
    );
    eprintln!("verify_companion: {c:?}");
    assert!(!c.verified);
    let why = c.why.expect("why not");
    let beside = Twin::of(&dir, &master, Some(lrv));
    let mut r = beside.request(&beside.source);
    r.prefer_lrv = true;
    let out = analysis::analyse(r).unwrap();
    let (_, _, input) = auto(&out.gains);
    eprintln!(
        "passed over: {:?}; the master's L {:?}",
        out.lrv_passed_over,
        auto(&out.gains).1.first()
    );
    assert_eq!(input.file, Analysed::Master);
    assert_eq!(input.fingerprint, t.fingerprint);
    assert!(
        out.lrv_passed_over
            .as_deref()
            .is_some_and(|w| w.contains(&why)),
        "{:?} doesn't carry {why:?}",
        out.lrv_passed_over
    );
    std::fs::remove_dir_all(&dir).unwrap();

    // No LRV beside it.
    let dir = files_dir().join("alone");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let master = dir.join(name(&t.master));
    std::fs::copy(&t.master, &master).unwrap();
    let alone = Twin::of(&dir, &master, None);
    let mut r = alone.request(&alone.source);
    r.prefer_lrv = true;
    let out = analysis::analyse(r).unwrap();
    eprintln!("no LRV: {:?}", out.lrv_passed_over);
    assert_eq!(auto(&out.gains).2.file, Analysed::Master);
    assert!(
        out.lrv_passed_over
            .as_deref()
            .is_some_and(|w| w.contains("no LRV")),
        "{:?}",
        out.lrv_passed_over
    );
    std::fs::remove_dir_all(&dir).unwrap();

    // Control: the twin's own LRV.
    let own = l1_outcome().as_ref().unwrap();
    let master_read = |o: &Outcome| -> Result<(), String> {
        let file = auto(&o.gains).2.file;
        if file == Analysed::Master {
            Ok(())
        } else {
            Err(format!("read {file:?}"))
        }
    };
    let e = must_fail("the twin's own LRV", master_read(own));
    eprintln!("control, the twin's own LRV: {e}");
}

/// M3 plan 16's "keyframes alone (0.5 Hz at 8K30, recorded as `input:
/// keyframes`)", built and offered to no one: a 384² twin with an IDR
/// every 15 frames reads frames 0, 15, 30 and 45 on each lens and no
/// other, stored as `Sampling::Keyframes {}` at 30000/15015 Hz in a
/// project that validates; and an uneven sync, 0, 15 and 40, is refused.
/// Control: the walk given targets every 10 frames hands over keyframe 0
/// for target 10, which the test's own check of each frame against its
/// target sees, the walk making none.
#[test]
fn keyframes_alone_reads_each_keyframe_and_no_other_frame() {
    let _t = timed("keyframes_alone_reads_each_keyframe_and_no_other_frame");
    let rate = FrameRate::FPS_29_97;
    let mut spec = gained_spec(384, 60, rate, G);
    spec.keyint = Some(15);
    let t = Twin::write(&spec, "keyframes", "gained_spec(384, 60, 29.97), keyint 15");

    let points = Mutex::new(Vec::new());
    let hook = |p: Point| points.lock().unwrap().push(p);
    let mut r = t.request(&t.source);
    r.frames = Frames::Keyframes;
    r.at = Some(&hook);
    let progress = Arc::clone(&r.progress);
    let out = analysis::analyse(r).unwrap();
    let seen = decoded(&points.into_inner().unwrap());
    eprintln!(
        "keyframes: received {seen:?}, counts {:?}",
        counts(&progress)
    );
    let keys = vec![0, 15, 30, 45];
    assert_eq!(seen, [keys.clone(), keys.clone()]);
    assert_eq!(counts(&progress)[2], 8, "frames out");
    let (rate_hz, l, input) = auto(&out.gains);
    assert_eq!(input.frames, Sampling::Keyframes {});
    assert_eq!(rate_hz, 30000.0 / 15015.0);
    assert_eq!(l.len(), 4);
    t.validates_with(&out.gains).unwrap();

    let e = analysis::targets(rate, 60, Frames::Keyframes, &[0, 15, 40]).unwrap_err();
    eprintln!("an uneven sync: {e}");
    assert!(matches!(e, AnalysisError::Refused(_)), "{e}");

    // Control: targets that aren't keyframes.
    let tens: Vec<u64> = (0..6).map(|k| 10 * k).collect();
    let mut r = t.request(&t.source);
    r.frames = Frames::Keyframes;
    let mut handed = Vec::new();
    analysis::walk(&r, &tens, &mut |s, [a, b]| {
        handed.push((s, index(rate, a), index(rate, b)));
        Ok(())
    })
    .unwrap();
    let e = must_fail("targets every 10 frames", each_its_target(&handed, &tens));
    eprintln!("control, targets every 10 frames: {e}");
    assert_eq!(handed[1], (1, 0, 0), "target 10 is handed keyframe 0");
    std::fs::remove_dir_all(&t.dir).unwrap();
}
