//! `rig-fit`'s library half (`spherecut_cli::fit`; M3 plan 8.9): its
//! arguments, the frames it decodes, the candidates it builds through
//! `spherecut-camera`, and what it writes. The tests run it in process,
//! through `fit::run`; the binary itself is behind the `fit` feature.
//!
//! A whole run, from a file to its entry, is `tests/rig_fit_e2e.rs`:
//! here `fit::run` runs `--turns` and what it refuses, and each part of
//! a fit's run is held on its own. The files are synth's
//! `InsvSpec::small()` (2 × 384², 30 lossless frames of a camera at
//! rest), written once a binary; the same tracks under trailers with a
//! thumbnail (record 2); a file of the same camera at 2 × 256², seeing
//! `Grid` and turning 0.3° a frame about its lenses' axis, 9 frames,
//! composed under the table's own binding; and the small file's tracks
//! with no trailer.
//!
//! Budget (M3 plan 4.1 rule 5): 3 s for the suite, which each test
//! prints its time against. 19.6 has no row for it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use clap::Parser as _;
use glam::{DQuat, DVec3};
use serde_json::{Value, json};
use spherecut_agent::still;
use spherecut_camera::insta360::known;
use spherecut_cli::fit::{self, Args, FitCliError, OffsetPlan, RunOutput, Written};
use spherecut_core::FrameRate;
use spherecut_core::video::VideoPlanes;
use spherecut_media::Source;
use spherecut_render::ViewParams;
use spherecut_render::reference::{LensPair, RigOptions, render_rig_of};
use spherecut_render::seam::fit::offset::{seam_rms, seam_square};
use spherecut_render::seam::fit::rest::AT_REST_DEG;
use spherecut_render::seam::fit::{
    self as engine, Candidates, CanvasDepth, Class, Entry, Fine, Fired, FitReport, FramePair,
    FrameRow, Gain, Gross, Horizon, Judge, Kind, Outcome, Param, ParamId, QuestionId, Ranked,
    Reading, ReadingRow, Refinement, Registration, UprightRow, UprightTurn,
};
use spherecut_render::seam::predict::SceneDepth;
use spherecut_render::seam::shifts::TERMS;
use spherecut_render::seam::{StripSpec, strips_of};
use spherecut_sphere::fisheye::{PairOrder, Prism, PrismAt, PrismOrder, Tangential, V6Reading};
use spherecut_sphere::rig::{
    Angle, Axis, Binding, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn, Rig,
    Sign, Status, Tune,
};
use spherecut_synth::Pattern;
use spherecut_synth::code::{CornerCode, Luma, Samples, read_corner_code};
use spherecut_synth::insv::{Field, InsvSpec, Records, Thumbnail, append_trailer, write_insv};
use spherecut_synth::lens::{Motion, TruthBinding, Turn, compose, x5_like, x5_like_planted};
use spherecut_testkit::control::{at_most, must_fail};
use spherecut_testkit::fnv64;

/// The suite's budget, in seconds.
const BUDGET_S: f64 = 3.0;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the suite has run, against the suite's budget. The tests run
/// side by side, so the last line printed is the suite's time.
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
        let suite = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

// The files.

/// The start of the name of each run's folder, before its process id.
const RUN: &str = "rig-fit-";

/// A folder of this test binary's, kept for the run. The folders of
/// runs that have ended go first, so that they don't pile up.
fn tmp() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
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
        let d = root.join(format!("{RUN}{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

/// A folder of `tmp()`'s.
fn folder(name: &str) -> PathBuf {
    let d = tmp().join(name);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `spec` written into a folder of its own, and the MP4 before its
/// trailer beside it. It prints how long the file took to write, that
/// share of the budget.
fn written(spec: &InsvSpec, into: &str) -> (PathBuf, PathBuf) {
    let began = Instant::now();
    let dir = folder(into);
    let files = write_insv(spec, &dir).unwrap();
    let bytes = std::fs::read(&files.master).unwrap();
    let tracks = dir.join("tracks.mp4");
    let inst = usize::try_from(files.layout.payload_start - 8).unwrap();
    std::fs::write(&tracks, &bytes[..inst]).unwrap();
    eprintln!("{into}: written in {:.3} s", began.elapsed().as_secs_f64());
    (files.master, tracks)
}

/// `InsvSpec::small()`'s master and its tracks alone.
fn small() -> &'static (PathBuf, PathBuf) {
    static FILE: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
    FILE.get_or_init(|| written(&InsvSpec::small(), "small"))
}

fn small_file() -> &'static Path {
    &small().0
}

/// How far the turning camera turns in a frame, in degrees, and how
/// many frames its file has.
const TURN_DEG: f64 = 0.3;
const TURNING_FRAMES: u32 = 9;
/// Its lenses' side, in pixels.
const TURNING_SIDE: u32 = 256;

/// The conventions the turning file is drawn under: synth's
/// `x5_like_planted` bound the other way round, block 0 on track 1 as
/// the X5's row binds its blocks.
fn turning_planted() -> spherecut_synth::lens::Planted {
    spherecut_synth::lens::Planted {
        binding: TruthBinding::Reversed,
        ..x5_like_planted()
    }
}

/// The turning file's own geometry, value by value from what it
/// planted through the boundary: what stitches it, and what a check
/// that trusts a geometry is given for it. The table's row for its
/// camera was this before M3.6's fit and is another composition since.
fn turning_geometry() -> Geometry {
    spherecut_boundary::geometry(&turning_planted(), x5_like().generation())
}

/// `InsvSpec::small()`'s camera at [`TURNING_SIDE`]², turning
/// [`TURN_DEG`] a frame about the lenses' axis, which moves the scene
/// along the seam; [`TURNING_FRAMES`] frames, composed under
/// [`turning_planted`].
///
/// It sees `Grid`, not the small file's `SeamLines`, whose 1° checker
/// is finer than lenses of 256² show (1.3 px/°): strips of it at 2 px/°
/// measure no turn (0.2° ± 0.5° for this one).
fn turning_file() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let small = InsvSpec::small();
        let planted = turning_planted();
        let mut rig = compose(&x5_like(), &planted, 0, [TURNING_SIDE; 2]);
        let still = Motion::still();
        rig.motion = Motion {
            fps: still.fps,
            turns: vec![Turn {
                start_s: 0.0,
                end_s: 10.0,
                axis: DVec3::Z,
                deg_per_s: TURN_DEG * still.fps,
            }],
        };
        let rate = FrameRate::FPS_29_97;
        let spec = InsvSpec {
            name: "VID_20250101_120000_00_003.insv".into(),
            rig,
            pattern: Pattern::Grid,
            frames: TURNING_FRAMES,
            records: Records::x5_like(&[x5_like()], &planted, TURNING_FRAMES, rate),
            calib: planted,
            ..small
        };
        written(&spec, "turning").0
    })
}

/// A decoded picture's first plane as synth's code reader takes it.
fn luma_of(picture: &dyn VideoPlanes) -> (Vec<u8>, u32, u32, usize, u32, bool) {
    let layout = picture.layout();
    let plane = picture.plane(0).unwrap();
    let bytes = layout.planes[0].bytes.get();
    let row = plane.width as usize * bytes;
    let mut out = Vec::new();
    for y in 0..plane.height {
        out.extend_from_slice(plane.row(y, row).unwrap());
    }
    (
        out,
        plane.width,
        plane.height,
        bytes,
        u32::from(layout.bit_depth),
        layout.msb_aligned,
    )
}

/// Whether `picture`'s corner code names track `track`'s frame `n`.
fn code_is(picture: &dyn VideoPlanes, track: usize, n: u32) -> Result<(), String> {
    let (bytes, width, height, sample, bits, msb_aligned) = luma_of(picture);
    let samples = match sample {
        1 => Samples::U8(&bytes),
        _ => Samples::Le16 {
            bytes: &bytes,
            msb_aligned,
        },
    };
    let luma = Luma {
        samples,
        width,
        height,
        stride: width as usize,
        bits,
    };
    let code = read_corner_code(&luma).map_err(|e| format!("{e:?}"))?;
    if code == CornerCode::of(track, n) {
        Ok(())
    } else {
        Err(format!(
            "the code is {code:?}, not track {track}'s frame {n}"
        ))
    }
}

/// A hash of every plane of `picture`.
fn hash(picture: &dyn VideoPlanes) -> u64 {
    let mut bytes = Vec::new();
    for (index, desc) in picture.layout().planes.iter().enumerate() {
        let plane = picture.plane(index).unwrap();
        for y in 0..plane.height {
            bytes.extend_from_slice(plane.row(y, desc.row_bytes(plane.width)).unwrap());
        }
    }
    fnv64(&bytes)
}

/// Whether two decodings of the same frames hold the same planes.
fn same_planes(a: &[FramePair], b: &[FramePair]) -> Result<(), String> {
    let of = |pairs: &[FramePair]| -> Vec<(u32, [u64; 2], Option<u64>)> {
        pairs
            .iter()
            .map(|p| {
                (
                    p.index,
                    [hash(p.lenses[0].as_ref()), hash(p.lenses[1].as_ref())],
                    p.next.as_ref().map(|n| hash(n.as_ref())),
                )
            })
            .collect()
    };
    if of(a) == of(b) {
        Ok(())
    } else {
        Err("the planes differ".into())
    }
}

/// `rig-fit`'s arguments from a command line, without its name.
fn args(line: &[&str]) -> Result<Args, clap::Error> {
    Args::try_parse_from(std::iter::once("rig-fit").chain(line.iter().copied()))
}

/// A run of `line`, and what it printed.
fn run(line: &[&str]) -> (Result<RunOutput, FitCliError>, String) {
    let mut out = Vec::new();
    let ran = fit::run(&args(line).unwrap(), &mut out);
    (ran, String::from_utf8(out).unwrap())
}

/// Whether a run of `line` is refused as no run at all, before any file
/// is opened: the file it names isn't there.
fn refused_as_usage(line: &[&str]) -> Result<(), String> {
    let mut whole = vec!["/nonexistent/clip.insv"];
    whole.extend_from_slice(line);
    match run(&whole).0 {
        Err(FitCliError::Usage(_)) => Ok(()),
        other => Err(format!("{line:?} gave {other:?}")),
    }
}

/// The arguments parse as 8.9 gives them, `--frames` as a range or a
/// list, `--wall` and `--clutter` as a clip's stated depths, and what
/// doesn't make a run is refused, `--clutter` without `--wall` among
/// it, `--known-row` without `--note`, and a `--note` that isn't a docs
/// path from the repository's root.
#[test]
fn rig_fit_parses_its_arguments() {
    let _time = timed("rig_fit_parses_its_arguments");
    let whole = args(&[
        "clip.insv",
        "--frames",
        "0:300:30",
        "--kind",
        "wall",
        "--wall",
        "1.5",
        "--clutter",
        "3:5",
        "--json",
        "out.json",
        "--second",
        "other.json",
        "--note",
        "docs/research/m3/fit-clip8.md",
        "--known-row",
        "--given",
        "candidates.json",
    ])
    .unwrap();
    assert_eq!(whole.insv, Path::new("clip.insv"));
    assert_eq!(whole.frames, "0:300:30");
    assert_eq!(whole.kind, Some(Kind::Wall));
    assert_eq!((whole.wall, whole.clutter), (Some(1.5), Some([3.0, 5.0])));
    assert_eq!(whole.json.as_deref(), Some(Path::new("out.json")));
    assert_eq!(whole.second.as_deref(), Some(Path::new("other.json")));
    assert_eq!(whole.note.as_deref(), Some("docs/research/m3/fit-clip8.md"));
    assert_eq!(whole.given.as_deref(), Some(Path::new("candidates.json")));
    assert!(whole.known_row && !whole.turns && whole.tripod_height.is_none());
    for (word, kind) in [
        ("open", Kind::Open),
        ("wall", Kind::Wall),
        ("turn", Kind::Turn),
        ("cover", Kind::Cover),
    ] {
        let parsed = args(&["clip.insv", "--frames", "0", "--kind", word]).unwrap();
        assert_eq!(parsed.kind, Some(kind));
    }
    let open = args(&[
        "a.insv",
        "--frames",
        "0,30",
        "--kind",
        "open",
        "--tripod-height",
        "1.2",
    ]);
    assert_eq!(open.unwrap().tripod_height, Some(1.2));
    let turns = args(&["a.insv", "--frames", "0:90:3", "--turns"]).unwrap();
    assert!(turns.turns && turns.kind.is_none());

    // --frames: END isn't included, and a list is as given.
    let range_is = |spec: &str, frames: &[u32]| match fit::frames(spec) {
        Ok(found) if found == frames => Ok(()),
        other => Err(format!("{spec} gave {other:?}")),
    };
    range_is("0:300:30", &[0, 30, 60, 90, 120, 150, 180, 210, 240, 270]).unwrap();
    must_fail(
        "0:300:30 with frame 300 among its frames",
        range_is(
            "0:300:30",
            &[0, 30, 60, 90, 120, 150, 180, 210, 240, 270, 300],
        ),
    );
    range_is("4:9:2", &[4, 6, 8]).unwrap();
    range_is("0,30,45", &[0, 30, 45]).unwrap();
    range_is("7", &[7]).unwrap();
    for bad in [
        "",
        "a",
        "0:300",
        "0:300:30:1",
        "0:300:0",
        "30:30:1",
        "5,3",
        "5,5",
        "1,,2",
        "-1",
    ] {
        assert!(
            fit::frames(bad).is_err(),
            "{bad:?} gave {:?}",
            fit::frames(bad)
        );
    }

    // What clap refuses: --clutter without --wall, a clutter that isn't
    // NEAR:FAR with the nearer first, a kind that isn't one, no frames.
    let refuses = |line: &[&str]| match args(line) {
        Err(_) => Ok(()),
        Ok(parsed) => Err(format!("{line:?} parsed: {parsed:?}")),
    };
    let wall = ["a.insv", "--frames", "0", "--kind", "wall"];
    let with = |more: &[&'static str]| [&wall[..], more].concat();
    refuses(&with(&["--clutter", "3:5"])).unwrap();
    must_fail(
        "--clutter beside --wall, refused",
        refuses(&with(&["--wall", "1.5", "--clutter", "3:5"])),
    );
    refuses(&with(&["--wall", "1.5", "--clutter", "5:3"])).unwrap();
    refuses(&with(&["--wall", "1.5", "--clutter", "3"])).unwrap();
    refuses(&with(&["--wall", "1.5", "--clutter", "0:5"])).unwrap();
    refuses(&["a.insv", "--frames", "0", "--kind", "floor"]).unwrap();
    refuses(&["a.insv", "--kind", "wall"]).unwrap();
    refuses(&["--frames", "0", "--kind", "wall"]).unwrap();
    // --known-row prints a row to paste, whose evidence cites a docs
    // path, never a report's (the M3.6 review's R17): it needs --note.
    refuses(&with(&["--known-row"])).unwrap();
    refuses(&with(&["--known-row", "--json", "out.json"])).unwrap();
    must_fail(
        "--known-row beside --note, refused",
        refuses(&with(&[
            "--known-row",
            "--note",
            "docs/research/m3/fit-clip8.md",
        ])),
    );

    // What a run refuses before it opens the file: no kind and no
    // --turns, --turns beside a fit's flags, a flag of another kind's,
    // a distance that isn't one, and frames that name none.
    refused_as_usage(&["--frames", "0:300:30"]).unwrap();
    refused_as_usage(&["--frames", "0:300:30", "--turns", "--kind", "wall"]).unwrap();
    refused_as_usage(&["--frames", "0:300:30", "--turns", "--json", "out.json"]).unwrap();
    refused_as_usage(&["--frames", "0", "--kind", "open", "--wall", "1.5"]).unwrap();
    refused_as_usage(&["--frames", "0", "--kind", "cover", "--wall", "1.5"]).unwrap();
    refused_as_usage(&["--frames", "0", "--kind", "wall", "--tripod-height", "1.2"]).unwrap();
    refused_as_usage(&["--frames", "0", "--kind", "wall", "--wall=-1.5"]).unwrap();
    refused_as_usage(&["--frames", "0", "--kind", "open", "--tripod-height", "nan"]).unwrap();
    refused_as_usage(&["--frames", "0:300:0", "--kind", "wall"]).unwrap();
    // --note is a docs path from the repository's root, which a row
    // can cite: not a path of the machine the run was made on, nor one
    // outside docs/, and it is a fit's flag.
    let note = |note: &'static str| ["--frames", "0", "--kind", "wall", "--note", note];
    for bad in [
        "/tmp/fit-clip8.md",
        "fit-clip8.md",
        "research/m3/fit-clip8.md",
        "docs",
        "docs/../fit-clip8.md",
        "./docs/research/m3/fit-clip8.md",
        "",
    ] {
        refused_as_usage(&note(bad)).unwrap();
    }
    refused_as_usage(&["--frames", "0", "--turns", "--note", "docs/x.md"]).unwrap();
    // The control: a run whose arguments make one gets as far as the
    // file, which isn't there, the note's among them.
    must_fail(
        "a wall's run with its depths, refused as no run",
        refused_as_usage(&["--frames", "0:300:30", "--kind", "wall", "--wall", "1.5"]),
    );
    must_fail(
        "a wall's run with its note, refused as no run",
        refused_as_usage(&note("docs/research/m3/fit-clip8.md")),
    );
    let (missing, _) = run(&["/nonexistent/clip.insv", "--frames", "0", "--turns"]);
    assert!(
        matches!(missing, Err(FitCliError::File { .. })),
        "{missing:?}"
    );
}

/// The rig of `input`'s base for its sides, as `Still::open_pair`
/// builds it.
fn base_rig(input: &engine::FitInput) -> Rig {
    Rig::build(
        &input.calibration,
        &input.base,
        &input.tune,
        input.front_track,
        input.sides,
    )
    .unwrap()
}

/// `fit::decode` gives the frames named, both tracks of each and the
/// next frame of the track asked for; `fit::turns` reads each frame's
/// turn holding one pair at a time, and `--turns` prints them; and the
/// lens offset's sweep reads each window's frames once.
#[test]
fn rig_fit_decodes_the_frames_it_names() {
    let _time = timed("rig_fit_decodes_the_frames_it_names");
    // The turning file is written beside the small one.
    std::thread::spawn(turning_file);
    let named = [0, 7, 29];
    let pairs = fit::decode(small_file(), &named, Some(1)).unwrap();
    assert_eq!(pairs.iter().map(|p| p.index).collect::<Vec<_>>(), named);
    for pair in &pairs {
        let n = pair.index;
        for track in 0..2 {
            let lens = pair.lenses[track].as_ref();
            assert_eq!(lens.size(), (384, 384));
            code_is(lens, track, n).unwrap();
        }
        match (&pair.next, n) {
            // The file's last frame has none after it.
            (None, 29) => {}
            (Some(next), _) => {
                code_is(next.as_ref(), 1, n + 1).unwrap();
                must_fail(
                    "the next frame, read as the frame itself",
                    code_is(next.as_ref(), 1, n),
                );
            }
            (next, _) => panic!("frame {n} came with {next:?}"),
        }
        must_fail(
            "track 0's planes, read as track 1's",
            code_is(pair.lenses[0].as_ref(), 1, n),
        );
    }
    // The next frames are the track's that is asked for, or none.
    let other = fit::decode(small_file(), &[7], Some(0)).unwrap();
    code_is(other[0].next.as_ref().unwrap().as_ref(), 0, 8).unwrap();
    let none = fit::decode(small_file(), &named, None).unwrap();
    assert!(none.iter().all(|p| p.next.is_none()));
    // A track at a time, as a file the table doesn't stitch is read,
    // gives the same planes.
    let by_track = fit::decode_by_track(small_file(), &named, Some(1)).unwrap();
    same_planes(&pairs, &by_track).unwrap();
    must_fail(
        "frames with no next, the same as those with",
        same_planes(&pairs, &none),
    );
    // A frame the file hasn't, and a track a pair hasn't.
    let beyond = fit::decode(small_file(), &[30], None);
    assert!(
        matches!(&beyond, Err(FitCliError::File { message, .. }) if message.contains("frame 30")),
        "{beyond:?}"
    );
    let third = fit::decode(small_file(), &[0], Some(2));
    assert!(matches!(third, Err(FitCliError::Usage(_))), "{third:?}");
    drop((pairs, by_track, none, other));

    // The turns: none on the camera at rest, and the planted one on the
    // camera that turns, whose last frame has no next. The strips are
    // at 2 px/°, more than the turning file's lenses have.
    let spec = StripSpec {
        px_per_deg: 2.0,
        ..StripSpec::TIER1
    };
    let rest = fit::turns(small_file(), &[0, 12], &spec).unwrap();
    for (n, turn) in &rest {
        assert!(turn.at_rest(), "frame {n}: {turn:?}");
    }
    let last = TURNING_FRAMES - 1;
    let turning = fit::turns(turning_file(), &[0, 1, 5, last], &spec).unwrap();
    assert_eq!(
        turning.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
        [0, 1, 5, last]
    );
    for (n, turn) in &turning[..3] {
        assert!((turn.deg - TURN_DEG).abs() <= 0.03, "frame {n}: {turn:?}");
        let by = must_fail(
            "the turning camera's frame, at rest",
            at_most(turn.deg, AT_REST_DEG),
        );
        assert!(by >= 0.25, "{by}");
    }
    assert!(
        turning[3].1.deg.is_nan() && !turning[3].1.at_rest(),
        "{:?}",
        turning[3]
    );
    // The fit's own test of rest, which makes a pair of the frame and
    // another of its next beside the frame's other track, finds the
    // same turn in the same frames.
    let frames = fit::decode(turning_file(), &[1, 5], Some(1)).unwrap();
    let input = fit::input(turning_file(), frames, None).unwrap();
    let rig = base_rig(&input);
    assert_eq!(rig.lenses[0].track, 1, "block 0's track under the X5's row");
    let by_the_fit = |pair: &FramePair, next: &dyn VideoPlanes| {
        let both = [pair.lenses[0].as_ref(), pair.lenses[1].as_ref()];
        let here = strips_of(&LensPair::new(both).unwrap(), &rig, &spec).unwrap();
        let after = strips_of(&LensPair::new([both[0], next]).unwrap(), &rig, &spec).unwrap();
        engine::turn(&here.lenses[0], &after.lenses[0], &spec)
    };
    for (pair, (n, found)) in input.frames.iter().zip(&turning[1..3]) {
        assert_eq!(pair.index, *n);
        let expected = by_the_fit(pair, pair.next.as_ref().unwrap().as_ref());
        assert_eq!(*found, expected, "frame {n}");
        // The control: the frame against itself is no turn.
        let against_itself = by_the_fit(pair, pair.lenses[1].as_ref());
        must_fail(
            "the frame against itself, the turn found",
            at_most((found.deg - against_itself.deg).abs(), 0.01),
        );
    }

    // The lens offset's rows on the turning file: two windows of two
    // frames, each frame measured, with lens 1 shifted by −2 to 3. The
    // scene is infinitely far, and the strips are unwrapped there,
    // under the geometry the file was drawn under: the sweep trusts its
    // geometry, and the table's row isn't this file's.
    let planted = turning_geometry();
    assert_eq!(planted.binding, input.base.binding);
    let plan = OffsetPlan {
        window: 2,
        stride: 1,
        most: 6,
        spec,
        scan: None,
        q_per_m: 0.0,
        geometry: Some(planted.clone()),
    };
    let began = Instant::now();
    let found = fit::lens_offset(turning_file(), &plan).unwrap();
    eprintln!("the turning file's turns at 2 px/°: {turning:?}");
    eprintln!(
        "the lens offset on the turning file: windows {:?}, rows {:.5?}, margins {:.5?} ± \
         {:.5?}, the same rows a frame on {:.5?} ± {:.5?}, slope {:?}; the scan {:.3} s for {} turns, {} \
         pairs' strips {:.3} s, {:.3} s in all",
        found.windows,
        found.rows,
        found.sweep.margin,
        found.sweep.se,
        found.late.margin,
        found.late.se,
        found.slope,
        found.scan_s,
        found.turns.len(),
        found.unwrapped,
        found.strips_s,
        began.elapsed().as_secs_f64()
    );
    assert_eq!(found.turns.len(), TURNING_FRAMES as usize - 1);
    // Its lens 0 and lens 1 are calibration blocks, and the file's
    // geometry binds them reversed, as the X5's row does: the lens 1 it
    // shifts is track 0.
    assert_eq!(
        found.block_tracks,
        [rig.lenses[0].track, rig.lenses[1].track]
    );
    let tracks_named = |tracks: [usize; 2]| match tracks == found.block_tracks {
        true => Ok(()),
        false => Err(format!("block 0 reads track {}", found.block_tracks[0])),
    };
    tracks_named([1, 0]).unwrap();
    must_fail("lens 1 named as track 1", tracks_named([0, 1]));
    assert_eq!(found.windows, [2..4, 4..6]);
    assert_eq!(found.unwrapped, 2 * 7);
    assert!(found.sweep.zero_wins(), "{:?}", found.sweep);
    // The rows read a frame on (`late`) are the sweep's own with k moved
    // by one, so their k = −1 is the sweep's k = +1 negated: an identity,
    // which tells nothing the sweep doesn't, and no control. The control
    // is the composition below.
    assert_eq!(found.late.windows, found.sweep.windows);
    assert_eq!(
        found.late.margin[1], -found.sweep.margin[3],
        "{:?}",
        found.late
    );
    assert_eq!(found.late.se[1], found.sweep.se[3]);
    assert_eq!(found.frames.len(), 4);
    // The control on the geometry: a composition that isn't the file's
    // (yaw about Z, pitch about Y and roll about X negated, written out
    // here) puts the lenses' relative roll off by a part of a degree
    // about the axis this camera turns about, and the sweep reads that
    // as a part of a frame: k = 0 doesn't win.
    let other = Geometry {
        extrinsics: Extrinsics::Stored(EulerConv {
            axes: [Axis::Z, Axis::Y, Axis::X],
            order: [Angle::Yaw, Angle::Pitch, Angle::Roll],
            signs: [Sign::Plus, Sign::Plus, Sign::Minus],
            roll_offset: QuarterTurn::Minus90,
        }),
        ..planted.clone()
    };
    let off = OffsetPlan {
        geometry: Some(other),
        ..plan.clone()
    };
    let off = fit::lens_offset(turning_file(), &off).unwrap();
    eprintln!(
        "under a composition that isn't the file's: margins {:.5?} ± {:.5?}",
        off.sweep.margin, off.sweep.se
    );
    must_fail(
        "k = 0 under a composition that isn't the file's",
        off.sweep.zero_wins(),
    );
    // A row's k = 0 is the rms of the frames' own strips, unwrapped at
    // the plan's distance.
    let far = Rig::build(
        &input.calibration,
        &planted,
        &Tune {
            q_per_m: plan.q_per_m,
            ..input.tune
        },
        input.front_track,
        input.sides,
    )
    .unwrap();
    let frames = fit::decode(turning_file(), &[2, 3], None).unwrap();
    let own_under = |rig: &Rig| {
        seam_rms(frames.iter().map(|pair| {
            let both = [pair.lenses[0].as_ref(), pair.lenses[1].as_ref()];
            let strips = strips_of(&LensPair::new(both).unwrap(), rig, &spec).unwrap();
            seam_square(&strips.lenses[0], &strips.lenses[1])
        }))
    };
    let own = own_under(&far);
    assert_eq!(found.rows[0][2], own);
    must_fail(
        "the row at k = 1, the frames' own rms",
        at_most((found.rows[0][3] - own).abs(), 1e-6),
    );
    // The control on the distance: at the default tune's 2 m the lenses
    // sit 0.9° apart on this scene, and the rms is another.
    let at_2_m = Rig::build(
        &input.calibration,
        &planted,
        &input.tune,
        input.front_track,
        input.sides,
    )
    .unwrap();
    must_fail(
        "the row's rms, the frames' at 2 m",
        at_most((own_under(&at_2_m) - own).abs(), 1e-6),
    );

    // --turns through a run: the turns `fit::turns` reads, a line a
    // frame, and how many are at rest. A run measures on Tier 2's
    // strips, the fit's own, where a turn costs half a second whatever
    // the file: so the lines with a turn in them are `run_on`'s, on the
    // test's strips, and `run` itself is held on the last frame, which
    // has no turn to measure.
    assert_eq!(fit::TURN_SPEC, engine::FitOptions::new(Kind::Turn).spec);
    let file = turning_file().to_str().unwrap();
    let line = [file, "--frames", "0,5,8", "--turns"];
    let mut out = Vec::new();
    let ran = fit::run_on(&args(&line).unwrap(), &mut out, &spec);
    let Ok(RunOutput::Turns(ran)) = ran else {
        panic!("{ran:?}");
    };
    assert_eq!(ran[..2], [turning[0], turning[2]]);
    assert_eq!(ran[2].0, last);
    assert!(ran[2].1.deg.is_nan());
    let printed = String::from_utf8(out).unwrap();
    let lines: Vec<&str> = printed.lines().collect();
    let turn_line = |n: u32, turn: &engine::Turn| {
        format!("frame {n}: {:.4}° ± {:.4}°, turning", turn.deg, turn.se_deg)
    };
    assert_eq!(
        lines,
        [
            turn_line(0, &turning[0].1).as_str(),
            turn_line(5, &turning[2].1).as_str(),
            "frame 8: no turn measured",
            "0 of 3 frames at rest"
        ]
    );
    assert!(lines[0].starts_with("frame 0: 0.2"), "{printed}");
    // At rest, on the small file.
    let small = small_file().to_str().unwrap();
    let mut out = Vec::new();
    let rested = fit::run_on(
        &args(&[small, "--frames", "12", "--turns"]).unwrap(),
        &mut out,
        &spec,
    );
    assert!(
        matches!(&rested, Ok(RunOutput::Turns(turns)) if turns[..] == rest[1..]),
        "{rested:?}"
    );
    let printed = String::from_utf8(out).unwrap();
    assert!(
        printed.contains(", at rest\n") && printed.ends_with("1 of 1 frames at rest\n"),
        "{printed}"
    );
    must_fail(
        "the turning file's lines, with a frame at rest",
        if lines.iter().any(|line| line.ends_with(", at rest")) {
            Ok(())
        } else {
            Err("none at rest")
        },
    );
    // `run` itself.
    let (ran, printed) = run(&[file, "--frames", "8", "--turns"]);
    assert!(
        matches!(&ran, Ok(RunOutput::Turns(turns)) if turns.len() == 1 && turns[0].0 == last),
        "{ran:?}"
    );
    assert_eq!(
        printed,
        "frame 8: no turn measured\n0 of 1 frames at rest\n"
    );
}

/// A geometry other than the table's.
fn other_geometry(base: &Geometry) -> Geometry {
    Geometry {
        binding: Binding::Direct,
        canvas: CanvasMap::Fitted { scale: 1.0004 },
        extrinsics: Extrinsics::Stored(EulerConv {
            axes: [Axis::X, Axis::Y, Axis::Z],
            order: [Angle::Roll, Angle::Yaw, Angle::Pitch],
            signs: [Sign::Plus, Sign::Minus, Sign::Plus],
            roll_offset: QuarterTurn::Plus90,
        }),
        v6: V6Reading {
            tangential: Some(Tangential {
                pair: PairOrder::D6D5,
                extension: true,
            }),
            prism: Some(Prism {
                at: PrismAt::D9,
                order: PrismOrder::Interleaved,
            }),
        },
        status: Status::Fitted,
        evidence: "best of 12, not \"decisive\" (docs/research/m3/fit-clip8.md)".into(),
        ..base.clone()
    }
}

/// Whether `space` is the whole space stage G scores on `input`'s file
/// (`Candidates::All`): as many candidates as half of `gross::SPACE`
/// (stage G keeps the half that puts block 0's lens within 5° of −Z;
/// this counts them and doesn't read their lenses), each keeping the
/// base's generation, V6 reading and upright, and each building a rig
/// on the file's calibration.
fn whole_space(input: &engine::FitInput, space: &[Geometry]) -> Result<(), String> {
    if space.len() != engine::gross::SPACE / 2 {
        return Err(format!("{} candidates", space.len()));
    }
    let base = &input.base;
    let kept = |geo: &Geometry| {
        (geo.generation, geo.v6, geo.upright) == (base.generation, base.v6, base.upright)
    };
    if let Some(geo) = space.iter().find(|geo| !kept(geo)) {
        return Err(format!("a candidate off the base: {geo:?}"));
    }
    for geo in space {
        Rig::build(
            &input.calibration,
            geo,
            &input.tune,
            input.front_track,
            input.sides,
        )
        .map_err(|e| format!("{geo:?} builds no rig: {e}"))?;
    }
    Ok(())
}

/// `fit::input` takes the calibration and the table's entry from the
/// file through `spherecut-camera`, and the candidates from the whole
/// space or from `--given`. The whole space is stage G's from that
/// entry ([`whole_space`]); control: the table's bare row's, under V6,
/// on a file that holds V3 alone.
#[test]
fn rig_fit_builds_candidates_through_camera() {
    let _time = timed("rig_fit_builds_candidates_through_camera");
    let stitching = still::pair_stitching(Source::path(small_file())).unwrap();
    let input = fit::input(small_file(), Vec::new(), None).unwrap();
    assert_eq!(input.calibration, stitching.calibration);
    assert_eq!(input.base, stitching.known.geometry);
    assert_eq!(input.tune, Tune::default());
    assert_eq!((input.front_track, input.sides), (0, [384, 384]));
    assert_eq!(input.candidates, Candidates::All);
    assert!(input.frames.is_empty());
    assert_eq!(
        fit::block0_track(&input.base),
        1,
        "the X5's row binds block 0 to track 1"
    );
    assert_eq!(fit::field_2(small_file()).unwrap(), "Insta360 X5");

    // The base is stitching's, whose generation is the file's own: the
    // small file holds V3 alone and is fitted from V3, where the table's
    // bare row reads V6, which builds no rig on it.
    assert!(input.calibration.v6.is_none() && input.calibration.v3.is_some());
    let row = known::lookup("Insta360 X5", "v1.1.22_build1").geometry;
    let is_the_rows = |base: &Geometry, generation: Generation| {
        let expected = Geometry {
            generation,
            ..row.clone()
        };
        match *base == expected {
            true => Ok(()),
            false => Err(format!("{base:?}")),
        }
    };
    is_the_rows(&input.base, Generation::V3).unwrap();
    must_fail(
        "a V3 file's base, the table's bare row",
        is_the_rows(&input.base, row.generation),
    );
    base_rig(&input);
    let built = Rig::build(&input.calibration, &row, &input.tune, 0, input.sides);
    must_fail("the table's bare row on a V3 file, a rig built", built);

    // The whole space, which stage G scores from that base: the
    // candidates camera's base gives, each under the file's own
    // generation.
    let began = Instant::now();
    let space = engine::gross::candidates(&input.calibration, &input.base);
    whole_space(&input, &space).unwrap();
    eprintln!(
        "the whole space from camera's base: {} of {} candidates, held in {:.3} s",
        space.len(),
        engine::gross::SPACE,
        began.elapsed().as_secs_f64()
    );
    must_fail(
        "the table's bare row's space on a V3 file, the space stage G scores",
        whole_space(&input, &engine::gross::candidates(&input.calibration, &row)),
    );

    // The candidates given, in their order, and the sides the frames'.
    let given = vec![other_geometry(&input.base), input.base.clone()];
    let frames = fit::decode(turning_file(), &[0], None).unwrap();
    let with = fit::input(turning_file(), frames, Some(given.clone())).unwrap();
    assert_eq!(with.candidates, Candidates::Given(given.clone()));
    assert_eq!((with.frames.len(), with.sides), (1, [TURNING_SIDE; 2]));
    // --given's file is a JSON list of geometries as sphere writes them.
    let path = folder("given").join("candidates.json");
    std::fs::write(&path, serde_json::to_vec(&given).unwrap()).unwrap();
    assert_eq!(fit::read_candidates(&path).unwrap(), given);
    let mut misspelt = serde_json::to_value(&given).unwrap();
    let first = misspelt[0].as_object_mut().unwrap();
    let binding = first.remove("binding").unwrap();
    first.insert("bindings".into(), binding);
    std::fs::write(&path, serde_json::to_vec(&misspelt).unwrap()).unwrap();
    let refused = must_fail(
        "candidates with a key misspelt",
        fit::read_candidates(&path),
    );
    assert!(matches!(refused, FitCliError::Json { .. }), "{refused:?}");

    // A file with no trailer is no camera's pair to fit on.
    let bare = fit::input(&small().1, Vec::new(), None);
    assert!(
        matches!(&bare, Err(FitCliError::File { message, .. }) if message.contains("calibration")),
        "{bare:?}"
    );
}

/// A report with every part a run prints, and the entry made of it.
fn report_and_entry(base: &Geometry) -> Written {
    let mut report = FitReport::new(Kind::Wall, base.clone());
    report.depths = Some(engine::Depths {
        wall_m: 1.5,
        clutter_m: Some([3.0, 5.0]),
    });
    report.frames = vec![
        FrameRow {
            index: 0,
            turn_deg: 0.004,
            turn_se_deg: 0.002,
            at_rest: true,
            set: Some(0),
            valid_bins: 41,
            informed_bins: 12,
            median_ncc: 0.93,
            term_se_deg: [0.01; TERMS],
        },
        // A frame with no valid bin and no next: no turn, no NCC to
        // take a median of, and no term determined.
        FrameRow {
            index: 30,
            turn_deg: f64::NAN,
            turn_se_deg: f64::NAN,
            at_rest: false,
            set: None,
            valid_bins: 0,
            informed_bins: 0,
            median_ncc: f64::NAN,
            term_se_deg: [f64::NAN; TERMS],
        },
    ];
    report.gross = Some(Gross {
        space: 4608,
        dropped: 2304,
        scored: 2304,
        frames: vec![0, 150],
        best_ncc: 0.9321,
        survivors: 2,
        ranking: vec![
            Ranked {
                geometry: base.clone(),
                ncc: 0.9321,
                relative_deg: [0.1, 179.9, -0.2],
            },
            Ranked {
                geometry: other_geometry(base),
                ncc: 0.4,
                relative_deg: [f64::NAN; 3],
            },
        ],
    });
    report.classes = vec![Class {
        members: vec![base.clone()],
        relative_deg: [0.1, 179.9, -0.2],
        residual_px: 0.412,
        set_residuals_px: vec![0.4, 0.42, f64::NAN],
        wins: 2,
    }];
    let param = |id, value, sigma| Param {
        id,
        value,
        se: sigma / 2.0,
        spread: sigma,
        sigma,
    };
    report.fine = Some(Fine {
        params: vec![
            param(ParamId::RotationX, 0.0123, 0.0042),
            param(ParamId::RotationZ, -0.0456, 0.0017),
        ],
        covariance: vec![1.0e-5, 0.0, 0.0, 3.0e-6],
        depth: SceneDepth::Sectors(vec![0.667; 24]),
        depths_by_canvas: [
            (CanvasMap::A, [0.2, f64::NAN, 0.667, 0.3]),
            (CanvasMap::B, [0.2, -0.3, f64::NAN, -0.1]),
            (CanvasMap::C, [1.41, f64::NAN, 1.88, 1.5]),
        ]
        .into_iter()
        .map(|(canvas, q)| CanvasDepth {
            canvas,
            depth: SceneDepth::Sectors(q.to_vec()),
        })
        .collect(),
        sector_across_deg: vec![f64::NAN; 24],
        median_residual_px: 0.412,
        undetermined: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    });
    report.judge = Some(Judge {
        readings: vec![ReadingRow {
            reading: Reading::V6(V6Reading::RADIAL_ONLY),
            residual_px: 0.412,
            along_px: 0.2,
            set_residuals_px: vec![0.4, 0.42],
            apart_px: 0.0,
        }],
        class: Some(0),
        extrinsics: base.extrinsics,
        fitted_under: None,
        tolerance_deg: 0.05,
        tolerances_deg: [f64::NAN, f64::NAN, 0.05],
    });
    report.questions = vec![engine::Question {
        id: QuestionId::Gross,
        best: None,
        runner_up: None,
        best_px: f64::NAN,
        runner_up_px: f64::NAN,
        sigma_px: f64::NAN,
        wins: 0,
        sets: 5,
        conditions: [false; 3],
        allowance_deg: 0.123,
        settled: true,
    }];
    report.refinement = Some(Refinement {
        rotation_deg: [0.0123, 0.0, -0.0456],
        scale: 1.000_21,
        centre_px: [0.4, -1.3],
    });
    report.gain = Some(Gain {
        log_ratio: [0.031, 0.029, 0.035],
        spread: [0.001; 3],
    });
    report.upright = Some(UprightRow {
        choice: Some(QuarterTurn::Zero),
        turns: vec![UprightTurn {
            turn: QuarterTurn::Zero,
            horizon: Horizon {
                tilt_deg: 1.7,
                upper_over_lower: 2.4,
                level: DQuat::IDENTITY,
            },
        }],
        registration: Some(Registration {
            rotation_deg: [0.1, 0.2, -0.1],
            angle_deg: 0.245,
            ncc: 0.91,
        }),
    });
    let entry = Entry {
        version: engine::VERSION,
        geometry: other_geometry(base),
        stitchable: true,
        ruling: "8.6's rules: gross held. docs/research/m3/fit-clip8.md".into(),
        fired: vec![Fired {
            question: QuestionId::Gross,
            outcome: Outcome::Settled,
            text: "the best candidate's band NCC is 0.9321, above 0.5".into(),
        }],
    };
    Written { report, entry }
}

/// `text` without its white space, and without the comma rustfmt leaves
/// before a closing bracket.
fn tokens(text: &str) -> String {
    let dense: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    dense
        .replace(",}", "}")
        .replace(",]", "]")
        .replace(",)", ")")
}

/// The X5's row as `known.rs` writes it, from the constant's name to
/// its closing bracket.
fn x5_row() -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../camera/src/insta360/known.rs"
    );
    let source = std::fs::read_to_string(path).unwrap();
    let from = source.find("const X5: Row = Row {").unwrap();
    let len = source[from..].find("\n};").unwrap() + 3;
    source[from..from + len].to_owned()
}

/// A thumbnail of `ours`, a stitch in linear light, as a camera codes
/// one: its luma under a gamma, its columns shifted `columns` to the
/// right, and grey chroma.
fn thumbnail_of(ours: &spherecut_render::reference::ImageF64, columns: usize) -> Thumbnail {
    let (width, height) = (ours.width as usize, ours.height as usize);
    let mut y = vec![0u8; width * height];
    for (i, pixel) in ours.data.as_chunks::<3>().0.iter().enumerate() {
        let luma = 0.2126 * pixel[0] + 0.7152 * pixel[1] + 0.0722 * pixel[2];
        let (row, column) = (i / width, (i % width + columns) % width);
        y[row * width + column] = (luma.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
    }
    Thumbnail {
        width: ours.width,
        height: ours.height,
        y,
        uv: vec![128; width * height / 2],
    }
}

/// A run writes its report as JSON that reads back, prints what 8.9
/// lists, and `--known-row` prints the table's row with the entry's
/// geometry.
#[test]
fn rig_fit_writes_its_report_and_the_known_row() {
    let _time = timed("rig_fit_writes_its_report_and_the_known_row");
    let input = fit::input(small_file(), Vec::new(), None).unwrap();
    let written = report_and_entry(&input.base);

    // --json's file: a report and an entry, which read back as written
    // (a NaN as null), and which --second reads.
    let path = folder("json").join("out.json");
    fit::write_json(&path, &written).unwrap();
    let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        value.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["entry", "report"]
    );
    assert_eq!(value, serde_json::to_value(&written).unwrap());
    assert_eq!(
        value["report"]["gross"]["ranking"][1]["relative_deg"],
        json!([null, null, null])
    );
    let back = fit::read_json(&path).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), value);
    assert_eq!(back.entry, written.entry);
    // The frame with no valid bin among them: its NaN terms are written
    // as null and read back as NaN, beside a frame that reads back as
    // it was.
    let empty = &value["report"]["frames"][1];
    assert_eq!(empty["valid_bins"], json!(0));
    assert_eq!(empty["median_ncc"], Value::Null);
    assert_eq!(empty["term_se_deg"], Value::Array(vec![Value::Null; TERMS]));
    assert_eq!(back.report.frames.len(), 2);
    assert_eq!(back.report.frames[0], written.report.frames[0]);
    let read = &back.report.frames[1];
    assert_eq!((read.index, read.valid_bins, read.set), (30, 0, None));
    assert!(
        read.median_ncc.is_nan()
            && read.turn_deg.is_nan()
            && read.term_se_deg.iter().all(|se| se.is_nan()),
        "{read:?}"
    );
    // A number the report holds plainly isn't one that may be NaN: its
    // null doesn't read back, which is what the guarded fields are
    // guarded against.
    let mut unguarded = written.clone();
    unguarded.report.cost.wall_s = f64::NAN;
    let nan_path = folder("json").join("nan.json");
    fit::write_json(&nan_path, &unguarded).unwrap();
    let nan_value: Value = serde_json::from_slice(&std::fs::read(&nan_path).unwrap()).unwrap();
    assert_eq!(nan_value["report"]["cost"]["wall_s"], Value::Null);
    let unread = must_fail(
        "a plain number written as NaN, read back",
        fit::read_json(&nan_path),
    );
    assert!(matches!(unread, FitCliError::Json { .. }), "{unread:?}");
    // A file of another shape or another version isn't read.
    let rewrite = |change: &dyn Fn(&mut Value)| {
        let mut changed = value.clone();
        change(&mut changed);
        let path = folder("json").join("changed.json");
        std::fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
        fit::read_json(&path)
    };
    rewrite(&|_| {}).unwrap();
    for (name, change) in [
        (
            "a report with an unknown field, read back",
            (&|v: &mut Value| v["report"]["seams"] = json!(2)) as &dyn Fn(&mut Value),
        ),
        (
            "a frame's row with an unknown field, read back",
            &|v: &mut Value| v["report"]["frames"][1]["seams"] = json!(2),
        ),
        (
            "an entry with an unknown field, read back",
            &|v: &mut Value| v["entry"]["seams"] = json!(2),
        ),
    ] {
        let unknown = must_fail(name, rewrite(change));
        assert!(
            unknown.to_string().contains("unknown field `seams`"),
            "{name}: {unknown}"
        );
    }
    let no_entry = must_fail(
        "a report alone, read as --json's file",
        rewrite(&|v| *v = v["report"].clone()),
    );
    assert!(matches!(no_entry, FitCliError::Json { .. }), "{no_entry:?}");
    let old = must_fail(
        "a report of version 0",
        rewrite(&|v| v["report"]["version"] = json!(0)),
    );
    assert!(old.to_string().contains("version 0"), "{old}");
    let missing = fit::read_json(&folder("json").join("none.json"));
    assert!(
        matches!(missing, Err(FitCliError::Io { .. })),
        "{missing:?}"
    );

    // What a run prints of them.
    let prints = |written: &Written, needle: &str| {
        let mut out = Vec::new();
        fit::print(&mut out, &written.report, &written.entry).unwrap();
        let text = String::from_utf8(out).unwrap();
        match text.contains(needle) {
            true => Ok(()),
            false => Err(format!("no {needle:?} in:\n{text}")),
        }
    };
    for needle in [
        "\"wall\" on 2 frames, 1 at rest",
        "stated depths: {\"wall_m\":1.5,\"clutter_m\":[3.0,5.0]}",
        "stage G: 4608 candidates, 2304 dropped, 2304 scored on frames [0, 150]; best NCC 0.9321",
        "  1. NCC 0.9321",
        "  2. NCC 0.4000",
        "class 0: 0.412 px",
        "\"rotation_x\": 0.012300 ± σ 0.004200",
        "\"rotation_z\": -0.045600 ± σ 0.001700",
        "under canvas map A: q 0.200 to 0.667 m⁻¹, median 0.300, in 3 sectors: physical",
        "under canvas map B: q -0.300 to 0.200 m⁻¹, median -0.100, in 3 sectors: the scale is \
         suspect, sector 1 lies behind infinity at -0.300 m⁻¹",
        "under canvas map C: q 1.410 to 1.880 m⁻¹, median 1.500, in 3 sectors: the scale is \
         suspect, the farthest sector, 0, is at 1.410 m⁻¹, above 1 m⁻¹",
        "    [1.410, NaN, 1.880, 1.500]",
        "undetermined directions: [[1.000, 0.000, 0.000], [0.000, 1.000, 0.000]]",
        "stage J: class Some(0) within 0.0500° at the loosest, [NaN, NaN, 0.0500]° about the \
         rig's X, Y and Z",
        "0.200 px along, its field 0.000 px from Q5's best's",
        "\"gross\": none at NaN px",
        "settled on this scene",
        "refinement (a suggestion): rotation [0.0123, 0.0000, -0.0456]°, scale 1.000210",
        "gain, ln of track 1's lens over track 0's for R, G and B: [0.0310, 0.0290, 0.0350]",
        "up and down: the rule chose Some(Zero)",
        "the camera's thumbnail: 0.245° from our stitch",
        "agrees",
        "entry: stitchable, \"fitted\": 8.6's rules: gross held. docs/research/m3/fit-clip8.md",
        "\"evidence\":\"best of 12, not \\\"decisive\\\" (docs/research/m3/fit-clip8.md)\"}",
        "rules fired: 1",
        "\"gross\" \"settled\": the best candidate's band NCC is 0.9321, above 0.5",
    ] {
        prints(&written, needle).unwrap();
    }
    let mut bare = written.clone();
    bare.report.fine = None;
    bare.entry.fired.clear();
    must_fail(
        "a report with no stage F, its undetermined directions printed",
        prints(&bare, "undetermined directions"),
    );
    prints(&bare, "rules fired: 0").unwrap();
    // The sectors' q by canvas map and the scale's flag (F017) are
    // printed where the fit has them: a room read at the camera's map,
    // and not at one whose scale is off.
    let mut one_map = written.clone();
    if let Some(fine) = &mut one_map.report.fine {
        fine.depths_by_canvas.truncate(1);
    }
    prints(&one_map, "under canvas map A").unwrap();
    must_fail(
        "a physical row printed as a suspect scale",
        prints(&one_map, "the scale is suspect"),
    );
    must_fail(
        "a row printed for a map the report doesn't hold",
        prints(&one_map, "under canvas map C"),
    );
    // A record 2 that couldn't be registered is printed as that, and
    // reads back from the file as the registration that agrees with
    // nothing, never as a file without a record 2.
    let mut unregistered = written.clone();
    unregistered.report.upright.as_mut().unwrap().registration = Some(Registration::NONE);
    prints(&unregistered, "the camera's thumbnail: not registered").unwrap();
    must_fail(
        "a thumbnail that registered, printed as not registered",
        prints(&written, "not registered"),
    );
    let unregistered_path = folder("json").join("unregistered.json");
    fit::write_json(&unregistered_path, &unregistered).unwrap();
    let read = fit::read_json(&unregistered_path).unwrap();
    let read = read.report.upright.unwrap().registration;
    assert!(
        matches!(read, Some(found) if found.angle_deg.is_nan() && !found.agrees()),
        "{read:?}"
    );

    // The thumbnail is registered under stage G's best candidate at the
    // quarter turn the fit gave it, which the class that holds it says:
    // the candidate's own turn is the one its convention was listed
    // with, whatever way up its rig holds the camera.
    let mut turned = written.report.clone();
    turned.upright.as_mut().unwrap().choice = None;
    let best = turned.gross.as_ref().unwrap().ranking[0].geometry.clone();
    assert_eq!(turned.classes[0].members[0], best);
    let carried = match best.upright {
        QuarterTurn::Plus90 => QuarterTurn::Minus90,
        _ => QuarterTurn::Plus90,
    };
    turned.classes[0].members[0].upright = carried;
    let under = fit::registered_under(&turned).unwrap();
    assert_eq!(under.upright, carried);
    assert_eq!(
        (under.binding, under.extrinsics, under.turn),
        (best.binding, best.extrinsics, best.turn)
    );
    // Control: a report whose classes don't hold that candidate, where
    // it is at the rule's turn, and at its own where the rule picked
    // none.
    let mut unheld = turned.clone();
    unheld.classes.clear();
    must_fail(
        "a candidate no class holds, at a turn the fit gave it",
        fit::registered_under(&unheld).unwrap().upright == carried,
    );
    assert_eq!(
        fit::registered_under(&unheld).unwrap().upright,
        best.upright
    );
    unheld.upright.as_mut().unwrap().choice = Some(QuarterTurn::Half);
    assert_eq!(
        fit::registered_under(&unheld).unwrap().upright,
        QuarterTurn::Half
    );
    unheld.gross = None;
    assert_eq!(fit::registered_under(&unheld), None);

    // --known-row: the table's own entry comes back as the table's own
    // row, token for token, with the file's field 2.
    let field_2 = fit::field_2(small_file()).unwrap();
    let known = known::lookup(&field_2, "v1.1.22_build1");
    let entry_of = |geometry: &Geometry, stitchable: bool| Entry {
        version: engine::VERSION,
        geometry: geometry.clone(),
        stitchable,
        ruling: String::new(),
        fired: Vec::new(),
    };
    let is_the_tables = |row: &str| match tokens(row) == tokens(&x5_row()) {
        true => Ok(()),
        false => Err(format!("{row}\nisn't the table's\n{}", x5_row())),
    };
    let own = fit::known_row(
        &field_2,
        &known,
        &entry_of(&known.geometry, known.stitchable),
    );
    is_the_tables(&own).unwrap();
    must_fail(
        "the row of an entry stitchable where the table's isn't, the table's own",
        is_the_tables(&fit::known_row(
            &field_2,
            &known,
            &entry_of(&known.geometry, !known.stitchable),
        )),
    );
    must_fail(
        "the row with another field 2, the table's own",
        is_the_tables(&fit::known_row(
            "Insta360 X9",
            &known,
            &entry_of(&known.geometry, known.stitchable),
        )),
    );
    // Any other entry's row names every field, with the entry's values.
    let fitted = Geometry {
        extrinsics: Extrinsics::Fitted {
            relative: DQuat::from_xyzw(0.001, 0.9999, -0.002, 0.01),
            translation_m: DVec3::new(0.0001, -0.0002, -0.0315),
        },
        ..written.entry.geometry.clone()
    };
    let row = fit::known_row(&field_2, &known, &entry_of(&fitted, false));
    let fields: Vec<&str> = row
        .lines()
        .filter_map(|line| {
            line.strip_prefix("    ")?
                .split_once(": ")
                .map(|(name, _)| name)
        })
        .collect();
    assert_eq!(
        fields,
        [
            "model",
            "field_2",
            "measured_on",
            "binding",
            "canvas",
            "extrinsics",
            "turn",
            "tz",
            "upright",
            "generation",
            "v6",
            "status",
            "evidence",
            "lrv_half_track",
            "screen_side_track",
            "stitchable"
        ]
    );
    for line in [
        "const X5: Row = Row {",
        "    field_2: \"Insta360 X5\",",
        "    binding: Binding::Direct,",
        "    canvas: CanvasMap::Fitted { scale: 1.0004 },",
        "    extrinsics: Extrinsics::Fitted { relative: DQuat::from_xyzw(0.001, 0.9999, -0.002, \
         0.01), translation_m: DVec3::new(0.0001, -0.0002, -0.0315) },",
        "    v6: V6Reading { tangential: Some(Tangential { pair: PairOrder::D6D5, extension: \
         true }), prism: Some(Prism { at: PrismAt::D9, order: PrismOrder::Interleaved }) },",
        "    status: Status::Fitted,",
        "    evidence: \"best of 12, not \\\"decisive\\\" (docs/research/m3/fit-clip8.md)\",",
        "    stitchable: false,",
        "};",
    ] {
        assert!(row.lines().any(|l| l == line), "no line {line:?} in\n{row}");
    }
    let stored = fit::known_row(&field_2, &known, &entry_of(&written.entry.geometry, true));
    let conv = "    extrinsics: Extrinsics::Stored(EulerConv { axes: [Axis::X, Axis::Y, Axis::Z], \
                order: [Angle::Roll, Angle::Yaw, Angle::Pitch], signs: [Sign::Plus, Sign::Minus, \
                Sign::Plus], roll_offset: QuarterTurn::Plus90 }),";
    assert!(stored.lines().any(|l| l == conv), "{stored}");

    // A run prints the row only of a camera the table has a row of its
    // own for, under the model the file names in field 2 of record 1. A
    // file that names none, or one the table doesn't list, was fitted on
    // the X5's row, whose name and firmware aren't its camera's: its
    // run is refused, and before a frame is read, which frame 30 of
    // these 30-frame files would fail.
    let renamed = |into: &str, model: Option<&str>| {
        let mut records = InsvSpec::small().records;
        match model {
            Some(model) => {
                let named = records.metadata.iter_mut().find(|f| f.number == 2);
                *named.unwrap() = Field::string(2, model);
            }
            None => records.metadata.retain(|f| f.number != 2),
        }
        let path = folder(into).join("VID_20250101_120000_00_004.insv");
        append_trailer(&small().1, &path, &records, None).unwrap();
        path
    };
    let nameless = renamed("nameless", None);
    let unlisted = renamed("unlisted", Some("Insta360 X9"));
    assert_eq!(fit::field_2(&nameless).unwrap(), "");
    assert_eq!(fit::field_2(&unlisted).unwrap(), "Insta360 X9");
    let row_refused = |file: &Path, says: &str| {
        let file = file.to_str().unwrap();
        let line = [
            file,
            "--frames",
            "30",
            "--kind",
            "wall",
            "--known-row",
            "--note",
            "docs/research/m3/fit-clip8.md",
        ];
        match run(&line).0 {
            Err(FitCliError::File { message, .. })
                if message.contains("--known-row") && message.contains(says) =>
            {
                Ok(())
            }
            other => Err(format!("{other:?}")),
        }
    };
    row_refused(&nameless, "names no model").unwrap();
    row_refused(&unlisted, "`Insta360 X9`").unwrap();
    // The controls: the X5's own file gets as far as its frames, and so
    // does a file of no listed model that isn't asked for a row.
    let frames_read = must_fail(
        "the X5's own file, its row refused",
        row_refused(small_file(), ""),
    );
    assert!(frames_read.contains("frame 30"), "{frames_read}");
    let unlisted_line = [
        unlisted.to_str().unwrap(),
        "--frames",
        "30",
        "--kind",
        "wall",
    ];
    let (no_row_asked, _) = run(&unlisted_line);
    assert!(
        matches!(&no_row_asked, Err(FitCliError::File { message, .. })
            if message.contains("frame 30") && !message.contains("--known-row")),
        "{no_row_asked:?}"
    );

    // The thumbnail: the small file has none; one made of our own
    // stitch of frame 0, shifted a column (0.5625° about the vertical),
    // registers there, which is within the degree that agrees.
    assert_eq!(fit::registration(small_file(), &input.base).unwrap(), None);
    assert_eq!(
        fit::registered(small_file(), &input.base).unwrap(),
        (None, None)
    );
    let frames = fit::decode(small_file(), &[0], None).unwrap();
    let both = [frames[0].lenses[0].as_ref(), frames[0].lenses[1].as_ref()];
    let ours = render_rig_of(
        &LensPair::new(both).unwrap(),
        &base_rig(&input),
        [[1.0; 3]; 2],
        &ViewParams::equirect(DQuat::IDENTITY),
        (640, 320),
        &RigOptions::default(),
    )
    .unwrap();
    let with_thumbnail = |columns: usize| {
        let mut records = InsvSpec::small().records;
        records.thumbnail = Some(thumbnail_of(&ours, columns));
        let path = folder("thumbnail").join("VID_20250101_120000_00_002.insv");
        append_trailer(&small().1, &path, &records, None).unwrap();
        // As a run registers it.
        let (found, why) = fit::registered(&path, &input.base).unwrap();
        assert_eq!(why, None);
        found.unwrap()
    };
    let began = Instant::now();
    let near = with_thumbnail(1);
    eprintln!(
        "a thumbnail registered against frame 0's stitch at 1280 × 640: {:.3} s; {near:?}",
        began.elapsed().as_secs_f64()
    );
    assert!((near.angle_deg - 0.5625).abs() <= 0.2, "{near:?}");
    assert!(
        near.rotation_deg[1].abs() >= near.angle_deg - 0.05,
        "{near:?}"
    );
    assert!(near.agrees() && near.ncc >= 0.9, "{near:?}");
    // The control: the column is seen, and isn't taken for no turn.
    let by = must_fail(
        "a thumbnail a column off, within 0.2° of our stitch",
        at_most(near.angle_deg, 0.2),
    );
    assert!(by >= 0.3, "{by}");
    // A record 2 that is no thumbnail (its planes aren't its header's
    // size): read strictly it is refused, and a run, which has its fit
    // in hand by then, records it as the registration that agrees with
    // nothing and says why, never as a file with no record 2.
    let mut records = InsvSpec::small().records;
    records.thumbnail = Some(Thumbnail {
        width: 640,
        height: 320,
        y: vec![128; 100],
        uv: Vec::new(),
    });
    let damaged = folder("damaged-thumbnail").join("VID_20250101_120000_00_005.insv");
    append_trailer(&small().1, &damaged, &records, None).unwrap();
    let strict = fit::registration(&damaged, &input.base);
    assert!(
        matches!(&strict, Err(FitCliError::File { message, .. }) if message.contains("record 2")),
        "{strict:?}"
    );
    let unregistered = |found: &(Option<Registration>, Option<String>)| match found {
        (Some(registration), Some(why))
            if registration.angle_deg.is_nan()
                && !registration.agrees()
                && why.contains("record 2") =>
        {
            Ok(())
        }
        other => Err(format!("{other:?}")),
    };
    unregistered(&fit::registered(&damaged, &input.base).unwrap()).unwrap();
    must_fail(
        "a thumbnail a column off, recorded as not registered",
        unregistered(&(Some(near), None)),
    );

    // The cover's lumas: each track's mean code over the largest, over
    // the frames in 0 to 2 s, and none at 3 to 10 s in a second's clip.
    let covered = [0, 10, 20];
    let cover = fit::cover(small_file(), &covered).unwrap();
    let frames = fit::decode(small_file(), &covered, None).unwrap();
    let mean = |picture: &dyn VideoPlanes| {
        let (bytes, _, _, sample, bits, msb_aligned) = luma_of(picture);
        let shift = if msb_aligned { 16 - bits } else { 0 };
        let codes: Vec<f64> = match sample {
            1 => bytes.iter().map(|b| f64::from(*b)).collect(),
            _ => bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| f64::from(u16::from_le_bytes([b[0], b[1]]) >> shift))
                .collect(),
        };
        codes.iter().sum::<f64>() / codes.len() as f64 / f64::from((1u32 << bits) - 1)
    };
    let expected = [0, 1].map(|track| {
        let of_frames = frames.iter().map(|pair| mean(pair.lenses[track].as_ref()));
        of_frames.sum::<f64>() / frames.len() as f64
    });
    for track in 0..2 {
        assert!(
            (cover.early[track] - expected[track]).abs() <= 1e-12,
            "{cover:?} {expected:?}"
        );
        assert!(
            cover.early[track] > 0.05 && cover.early[track] < 0.95,
            "{cover:?}"
        );
    }
    assert!(cover.late.iter().all(|l| l.is_nan()), "{cover:?}");
    // The control: the tracks' lumas, each taken for the other's.
    must_fail(
        "track 1's luma, read as track 0's",
        at_most((cover.early[0] - expected[1]).abs(), 1e-4),
    );
    eprintln!("the small file's lumas by track: {:?}", cover.early);
}
