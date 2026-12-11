//! `rig-fit`, the developer tool that fits a camera's geometry to one of
//! its clips (M3 plan 8.9): it decodes the frames it is told to in
//! software, builds the candidates through `spherecut-camera`, calls
//! `render::seam::fit`, and prints the ranking, the classes, σ, the
//! directions the clip leaves undetermined, the rules that fired and the
//! refinement. `--json` writes the report, `--note` names the note under
//! `docs/` that records the run, which the entry's evidence cites, and
//! `--known-row` prints the table's row that follows from it, as the
//! table takes it.
//!
//! The module is always built, so that its tests run with the rest; the
//! `fit` feature gates the binary alone (`src/bin/rig-fit.rs`).
//!
//! ```text
//! cargo run -p spherecut-cli --features fit --bin rig-fit --release -- \
//!   <insv> --frames 0:300:30 --kind wall --wall 1.5 --clutter 3:5 \
//!   --json out.json --note docs/research/m3/fit-clip8.md --known-row
//! ```

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use clap::Parser as _;
use serde::{Deserialize, Serialize};
use spherecut_agent::contract::Warning;
use spherecut_agent::still::{self, Decoder, Options, PairOptions, Probed, Still, StillPair, Stop};
use spherecut_camera::insta360::known::{self, Known};
use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{
    Nv12Image, Stitching, parse_metadata, read_record, read_trailer, thumbnail,
};
use spherecut_core::cancel::StopSource;
use spherecut_core::fs::TempFile;
use spherecut_core::video::{ColorInfo, PixelLayout, PlaneData, SampleBytes, VideoPlanes};
use spherecut_core::{Time, TimeSpec};
use spherecut_media::Source;
use spherecut_media::backend::{SeekMode, VideoFrame};
use spherecut_media::probe::{ProbeReport, StreamInfo};
use spherecut_render::ViewParams;
use spherecut_render::reference::{ImageF64, LensPair, RigOptions, render_rig_of};
use spherecut_render::seam::fit::offset::{self, OffsetTurn, Slope, Sweep};
use spherecut_render::seam::fit::outside::{self, Cover, Registration};
use spherecut_render::seam::fit::{
    self, Candidates, CanvasDepth, Depths, Entry, FitError, FitInput, FitOptions, FitReport,
    FramePair, Kind, Level, Rules, Suspect, Turn, Upright,
};
use spherecut_render::seam::predict::SceneDepth;
use spherecut_render::seam::{Strip, StripSpec, strips_of};
use spherecut_sphere::DQuat;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, CanvasMap, EulerConv, Extrinsics, Geometry, QuarterTurn, Rig, Tune,
};

/// Whether `note` names a file under `docs/` from the repository's
/// root: relative, its first part `docs` and a name after it, with no
/// `..`, so that a row that cites it names the same file wherever it is
/// read.
fn docs_path(note: &str) -> bool {
    let mut parts = Path::new(note).components();
    let first = parts.next() == Some(Component::Normal("docs".as_ref()));
    let rest: Vec<Component> = parts.collect();
    first && !rest.is_empty() && rest.iter().all(|c| matches!(c, Component::Normal(_)))
}

/// `rig-fit`'s arguments.
#[derive(Debug, Clone, clap::Parser)]
#[command(
    name = "rig-fit",
    about = "Fit a camera's geometry to one of its clips (a developer tool)"
)]
pub struct Args {
    /// The camera's file, both lenses in one.
    pub insv: PathBuf,
    /// The frames to read: FIRST:END:STEP (0:300:30 is every 30th frame
    /// from 0 up to, not including, 300), or a list such as 0,30,45.
    #[arg(long, value_name = "A:B:S")]
    pub frames: String,
    /// What the clip shows: open (a tripod in the open, take 14), wall
    /// (a tripod beside a wall, clip 8), turn (a camera that turns,
    /// clips 9 and 10) or cover (one lens covered, take 15). Needed but
    /// with --turns.
    #[arg(long, value_name = "KIND", value_parser = kind)]
    pub kind: Option<Kind>,
    /// Write the report here, as JSON.
    #[arg(long, value_name = "PATH")]
    pub json: Option<PathBuf>,
    /// A second scene's report (a --json of another clip of the same
    /// camera), for the decisiveness rule's fourth condition.
    #[arg(long, value_name = "JSON")]
    pub second: Option<PathBuf>,
    /// The note under docs/ that records this run, as a path from the
    /// repository's root, such as docs/research/m3/fit-clip8.md: what the
    /// entry's evidence cites. Without it the evidence cites the --json
    /// report.
    #[arg(long, value_name = "DOCS PATH")]
    pub note: Option<String>,
    /// Print the row of the table of cameras that follows, as Rust
    /// source, its evidence citing --note's path, which it needs, so that
    /// the table takes the row as printed. Refused for a file that names
    /// no model, or one the table has no row for.
    #[arg(long, requires = "note")]
    pub known_row: bool,
    /// The tripod's height in metres, from the take's note (open).
    #[arg(long, value_name = "M")]
    pub tripod_height: Option<f64>,
    /// How far off the clip's wall is, in metres, from its note (wall
    /// and turn): what the parallax allowance reads.
    #[arg(long, value_name = "M")]
    pub wall: Option<f64>,
    /// The nearest and the farthest of what else stands in view, in
    /// metres, such as 3:5.
    #[arg(long, value_name = "NEAR:FAR", value_parser = clutter, requires = "wall")]
    pub clutter: Option<[f64; 2]>,
    /// Print how far lens 0 turns from each named frame to its next,
    /// and fit nothing.
    #[arg(long)]
    pub turns: bool,
    /// The candidates, as a JSON list of geometries, in place of the
    /// whole space: for the tests.
    #[doc(hidden)]
    #[arg(long, value_name = "JSON", hide = true)]
    pub given: Option<PathBuf>,
}

/// `--kind`'s value.
fn kind(s: &str) -> Result<Kind, String> {
    match s {
        "open" => Ok(Kind::Open),
        "wall" => Ok(Kind::Wall),
        "turn" => Ok(Kind::Turn),
        "cover" => Ok(Kind::Cover),
        _ => Err(format!("`{s}` isn't open, wall, turn or cover")),
    }
}

/// `--clutter`'s value: NEAR:FAR in metres, near first.
fn clutter(s: &str) -> Result<[f64; 2], String> {
    let metres = |part: &str| {
        part.trim()
            .parse::<f64>()
            .ok()
            .filter(|m| m.is_finite() && *m > 0.0)
            .ok_or_else(|| format!("`{part}` isn't a distance in metres above 0"))
    };
    let Some((near, far)) = s.split_once(':') else {
        return Err(format!("`{s}` isn't NEAR:FAR, such as 3:5"));
    };
    let (near, far) = (metres(near)?, metres(far)?);
    if near > far {
        return Err(format!(
            "{near} m is farther than {far} m: the nearer comes first"
        ));
    }
    Ok([near, far])
}

/// What a run wrote.
#[derive(Debug)]
pub enum RunOutput {
    /// A fit: the clip's report, and the entry 8.6's rules make of it
    /// (with `--second`'s report as the second scene).
    Fit {
        report: Box<FitReport>,
        entry: Box<Entry>,
    },
    /// `--turns`: each named frame's turn to its next.
    Turns(Vec<(u32, Turn)>),
}

/// Why a run failed.
#[derive(Debug, thiserror::Error)]
pub enum FitCliError {
    /// The arguments don't make a run.
    #[error("{0}")]
    Usage(String),
    /// A file couldn't be read or written.
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// The camera's file can't be fitted on: it isn't a pair of lenses,
    /// holds no calibration, or a frame named isn't in it.
    #[error("{}: {message}", path.display())]
    File { path: PathBuf, message: String },
    /// A report or a list of candidates isn't the JSON it should be.
    #[error("{}: {source}", path.display())]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    /// The fit refused.
    #[error(transparent)]
    Fit(#[from] FitError),
}

/// The binary's whole run: the arguments parsed, [`run`] called with
/// stdout, and its failure printed to stderr. 0 on success, 2 for
/// arguments that don't make a run, 1 otherwise.
pub fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        Err(e) => {
            // clap's own text: the usage to stderr, --help to stdout.
            let _ = e.print();
            return if e.use_stderr() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            };
        }
    };
    let mut out = std::io::stdout().lock();
    match run(&args, &mut out) {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rig-fit: {e}");
            ExitCode::from(if matches!(e, FitCliError::Usage(_)) {
                2
            } else {
                1
            })
        }
    }
}

/// The strips `--turns` and the fit's own test of rest measure a turn
/// on: Tier 2's, the fit's ([`FitOptions::new`]).
pub const TURN_SPEC: StripSpec = StripSpec::TIER2;

/// What `args` ask for beside the file and its frames, checked: a fit
/// of one kind with what its note states, or `--turns`.
fn asked(args: &Args) -> Result<Option<FitOptions>, FitCliError> {
    let usage = |message: &str| Err(FitCliError::Usage(message.to_owned()));
    let positive = |value: Option<f64>| value.is_none_or(|v| v.is_finite() && v > 0.0);
    if args.turns {
        let fits = args.kind.is_some()
            || args.json.is_some()
            || args.second.is_some()
            || args.note.is_some()
            || args.known_row
            || args.tripod_height.is_some()
            || args.wall.is_some()
            || args.given.is_some();
        return if fits {
            usage(
                "--turns fits nothing: it goes with <insv> and --frames alone, and every \
                 other flag is a fit's",
            )
        } else {
            Ok(None)
        };
    }
    let Some(kind) = args.kind else {
        return usage("--kind is needed (open, wall, turn or cover), unless --turns is given");
    };
    if !positive(args.tripod_height) || !positive(args.wall) {
        return usage("--tripod-height and --wall are distances in metres above 0");
    }
    if args.note.as_deref().is_some_and(|note| !docs_path(note)) {
        return usage(
            "--note is the path of the run's note from the repository's root, under docs/, \
             such as docs/research/m3/fit-clip8.md: a row cites it, so never a path of this \
             machine's",
        );
    }
    if args.tripod_height.is_some() && kind != Kind::Open {
        return usage("--tripod-height is the ground model's, which only --kind open has");
    }
    if args.wall.is_some() && !matches!(kind, Kind::Wall | Kind::Turn) {
        return usage("--wall and --clutter are for --kind wall and --kind turn");
    }
    let mut opts = FitOptions::new(kind);
    opts.tripod_height_m = args.tripod_height;
    opts.depths = args.wall.map(|wall_m| Depths {
        wall_m,
        clutter_m: args.clutter,
    });
    opts.level = Level::Horizon;
    opts.upright = Upright::Rule;
    Ok(Some(opts))
}

/// Everything [`main`] does after parsing: the run `args` ask for, what
/// it prints written to `out`, and what it wrote handed back, so that a
/// test runs it in process.
///
/// A fit decodes the named frames, each with the frame after it on the
/// track of calibration block 0; fits ([`fit::fit`]) with the level
/// from the horizon and the quarter turn from the rule; fills the
/// report's `cover` on `--kind cover` and its registration of the
/// camera's thumbnail (record 2) where the file has one, against stage
/// G's best candidate at the quarter turn the fit gave it, a thumbnail
/// that can't be registered counting as one that agrees with nothing
/// ([`Registration::NONE`]) and warned of, never ending the run; and
/// gives the report to 8.6's rules ([`fit::verdict()`]) with
/// `--second`'s report.
/// Clips of kind wall and turn are stand-ins for takes 14 and 15, so
/// what they settle is provisional; the entry's evidence ends with the
/// note `--note` names, the docs path the table's row cites ([`Rules`]'s
/// `evidence`), or, without one, the report written (`--json`).
///
/// `--known-row`, which needs `--note`, prints [`known_row`] of the
/// entry, under the model the file names in field 2 of its metadata
/// (record 1): the row the table takes as printed, its evidence the
/// verdict's sentence and the note's path, with no path of the machine
/// the run was made on in it (the M3.6 review's R17). It is refused,
/// before any frame is read, on a file that names no model and on one
/// whose model the table has no row of its own for: such a file is
/// fitted on the X5's row, and a row printed from that would carry the
/// X5's name, its firmware and its LRV's halves with another camera's
/// field 2.
pub fn run(args: &Args, out: &mut dyn Write) -> Result<RunOutput, FitCliError> {
    run_on(args, out, &TURN_SPEC)
}

/// [`run`] on `spec`'s strips, which `--turns` measures on and a fit
/// reads: a test's files are small, and a strip of Tier 2's costs as
/// much on them as on footage (half a second here) and is finer than
/// their lenses' pictures, which shows a fit nothing.
#[doc(hidden)]
pub fn run_on(
    args: &Args,
    out: &mut dyn Write,
    spec: &StripSpec,
) -> Result<RunOutput, FitCliError> {
    let turn_spec = spec;
    let frames = frames(&args.frames).map_err(FitCliError::Usage)?;
    let opts = asked(args)?.map(|opts| FitOptions {
        spec: *spec,
        ..opts
    });
    let printed = |source| FitCliError::Io {
        path: PathBuf::from("the output"),
        source,
    };
    let mut clip = Clip::open(&args.insv)?;
    let Some(opts) = opts else {
        let turns = clip.turns(&frames, turn_spec, &mut |n, turn| {
            if turn.deg.is_nan() {
                return writeln!(out, "frame {n}: no turn measured");
            }
            let rest = if turn.at_rest() { "at rest" } else { "turning" };
            writeln!(
                out,
                "frame {n}: {:.4}° ± {:.4}°, {rest}",
                turn.deg, turn.se_deg
            )
        })?;
        let at_rest = turns.iter().filter(|(_, turn)| turn.at_rest()).count();
        writeln!(out, "{at_rest} of {} frames at rest", turns.len()).map_err(printed)?;
        clip.print_warnings(out).map_err(printed)?;
        return Ok(RunOutput::Turns(turns));
    };
    if args.known_row {
        // Before the fit, which takes minutes: its row couldn't be
        // printed.
        clip.own_row()?;
    }
    let second = match &args.second {
        Some(path) => Some(read_json(path)?.report),
        None => None,
    };
    let given = match &args.given {
        Some(path) => Some(read_candidates(path)?),
        None => None,
    };
    // A covered lens is told by its lumas alone, and nothing is fitted.
    let (pairs, cover) = if opts.kind == Kind::Cover {
        (Vec::new(), Some(clip.cover(&frames)?))
    } else {
        let next = block0_track(&clip.stitching.known.geometry);
        let stitchable = clip.stitching.known.stitchable;
        (clip.decode(&frames, Some(next), stitchable)?, None)
    };
    let input = clip.input(pairs, given);
    let mut report = fit::fit(&input, &opts)?;
    report.cover = cover;
    let mut unregistered = None;
    let under = registered_under(&report);
    if let (Some(row), Some(geometry)) = (report.upright.as_mut(), under) {
        (row.registration, unregistered) = clip.registered(&geometry);
    }
    let rules = Rules {
        provisional: matches!(opts.kind, Kind::Wall | Kind::Turn),
        evidence: match (&args.note, &args.json) {
            (Some(note), _) => note.clone(),
            (None, Some(path)) => format!("rig-fit's report {}", path.display()),
            (None, None) => "rig-fit, with no report written".to_owned(),
        },
        tripod_height_m: args.tripod_height,
        clear_to_10m: None,
        // Take 14's verdict settles Q4, and no flag tells a run that it
        // has: until M3.12 reads that take, the translation stays as
        // stored (8.6's tz row).
        scale_settled: false,
    };
    let entry = fit::verdict(&report, second.as_ref(), &rules);
    print(out, &report, &entry).map_err(printed)?;
    if let Some(why) = &unregistered {
        writeln!(
            out,
            "warning: the camera's thumbnail (record 2) couldn't be registered, which counts as \
             no agreement: {why}"
        )
        .map_err(printed)?;
    }
    clip.print_warnings(out).map_err(printed)?;
    let written = Written { report, entry };
    if let Some(path) = &args.json {
        write_json(path, &written)?;
        writeln!(out, "wrote {}", path.display()).map_err(printed)?;
    }
    if args.known_row {
        let row = known_row(&clip.field_2, &clip.stitching.known, &written.entry);
        writeln!(out, "{row}").map_err(printed)?;
    }
    Ok(RunOutput::Fit {
        report: Box::new(written.report),
        entry: Box::new(written.entry),
    })
}

/// The geometry a run registers the camera's thumbnail under: stage G's
/// best candidate at the quarter turn the fit gave it, which the class
/// that holds it says. That is the up-and-down rule's turn, or, where
/// the rule picked none, the one that keeps the base's up and down
/// (`fit::Upright::Rule`): a candidate's own turn is whatever its
/// convention was listed with, and a twin's stitch at it lies a quarter
/// or a half turn round. Where no class holds the candidate, it is at
/// the rule's turn, or its own. `None` for a report with no stage G.
pub fn registered_under(report: &FitReport) -> Option<Geometry> {
    let best = &report.gross.as_ref()?.ranking.first()?.geometry;
    let of = |geo: &Geometry| (geo.binding, geo.extrinsics, geo.turn);
    let mut members = report.classes.iter().flat_map(|class| &class.members);
    let carried = members.find(|m| of(m) == of(best)).map(|m| m.upright);
    let chosen = report.upright.as_ref().and_then(|row| row.choice);
    Some(Geometry {
        upright: carried.or(chosen).unwrap_or(best.upright),
        ..best.clone()
    })
}

/// `--frames`' value as frame indices, in order: FIRST:END:STEP, END not
/// included, or a list of frames separated by commas. An error says
/// what is wrong with it.
///
/// A list names its frames in the clip's order, each once: the fit
/// deals them into its sets in that order.
pub fn frames(spec: &str) -> Result<Vec<u32>, String> {
    let number = |part: &str| {
        part.trim()
            .parse::<u32>()
            .map_err(|_| format!("`{part}` isn't a frame's number"))
    };
    if spec.contains(':') {
        let parts: Vec<&str> = spec.split(':').collect();
        let [first, end, step] = parts[..] else {
            return Err(format!("`{spec}` isn't FIRST:END:STEP, such as 0:300:30"));
        };
        let (first, end, step) = (number(first)?, number(end)?, number(step)?);
        if step == 0 {
            return Err(format!("`{spec}` steps by 0 frames"));
        }
        if first >= end {
            return Err(format!(
                "`{spec}` names no frame: END is the first frame left out"
            ));
        }
        return Ok((first..end).step_by(step as usize).collect());
    }
    let list = spec
        .split(',')
        .map(number)
        .collect::<Result<Vec<u32>, _>>()?;
    if let Some(pair) = list.windows(2).find(|pair| pair[0] >= pair[1]) {
        return Err(format!(
            "frame {} comes after frame {}: a list names its frames in order, each once",
            pair[1], pair[0]
        ));
    }
    Ok(list)
}

/// The track that calibration block 0 reads under `base`: the one whose
/// next frame the fit's test of rest wants ([`FramePair::next`]).
pub fn block0_track(base: &Geometry) -> u8 {
    match base.binding {
        Binding::Direct => 0,
        Binding::Reversed => 1,
    }
}

/// The named frames of `insv`, decoded in software: both tracks' planes
/// of each, and, where `next` is given, the frame after it on that
/// track, for the at-rest test (`None` for the track's last frame).
///
/// The pair is opened as `spherecut frame` opens it
/// (`agent::still::Still::open_pair`, with no GPU and the software
/// decoder, under the file's own geometry), and each frame is a seek of
/// its own, exact, with both lenses held to one time. A file whose row
/// of the table says its camera isn't stitchable, which `open_pair`
/// refuses, is read a track at a time instead ([`decode_by_track`]): a
/// fit is how such a row gets its geometry.
pub fn decode(
    insv: &Path,
    frames: &[u32],
    next: Option<u8>,
) -> Result<Vec<FramePair>, FitCliError> {
    let mut clip = Clip::open(insv)?;
    let stitchable = clip.stitching.known.stitchable;
    clip.decode(frames, next, stitchable)
}

/// [`decode`] with each lens track opened on its own (`Still::open` of
/// its stream), whatever the table says of the camera: the two frames
/// of a time are checked to show one time here.
#[doc(hidden)]
pub fn decode_by_track(
    insv: &Path,
    frames: &[u32],
    next: Option<u8>,
) -> Result<Vec<FramePair>, FitCliError> {
    Clip::open(insv)?.decode(frames, next, false)
}

/// How far lens 0 turns from each named frame of `insv` to its next,
/// under the table's geometry for the file: one pair of frames decoded
/// and unwrapped at a time, and nothing held past its frame.
///
/// Lens 0 is calibration block 0, and only its track is decoded: the
/// frame and the one after it are made ready as one pair, and block 0's
/// strip is unwrapped from each ([`fit::turn`]). The track's last frame
/// has no next, and its turn is NaN.
pub fn turns(
    insv: &Path,
    frames: &[u32],
    spec: &StripSpec,
) -> Result<Vec<(u32, Turn)>, FitCliError> {
    Clip::open(insv)?.turns(frames, spec, &mut |_, _| Ok(()))
}

/// How many frames `insv`'s track 0 has, where its index lists them
/// all, as an MP4's does.
#[doc(hidden)]
pub fn frame_count(insv: &Path) -> Result<Option<u32>, FitCliError> {
    let mut clip = Clip::open(insv)?;
    let count = clip.track(0)?.info().frame_count;
    Ok(count.map(|c| u32::try_from(c).unwrap_or(u32::MAX)))
}

/// What a fit reads of `insv`: its calibration and the table's entry
/// for its camera, as `spherecut-camera` gives them, the default tune,
/// track 0 in front, the candidates (`given`'s, or the whole space) and
/// `frames`.
///
/// The base is `camera::insta360::stitching`'s, whose generation is the
/// one the file's field 136 names, never the table's bare row. Each
/// track's side is its decoded frames', or probe's where no frame is
/// given.
pub fn input(
    insv: &Path,
    frames: Vec<FramePair>,
    given: Option<Vec<Geometry>>,
) -> Result<FitInput, FitCliError> {
    Ok(Clip::open(insv)?.input(frames, given))
}

/// Take 15's lumas from the named frames of `insv` ([`outside::cover`]):
/// each frame's time, and each track's mean luma, the mean of its first
/// plane's codes over the largest code.
#[doc(hidden)]
pub fn cover(insv: &Path, frames: &[u32]) -> Result<Cover, FitCliError> {
    Clip::open(insv)?.cover(frames)
}

/// The camera's own thumbnail (record 2) against frame 0 of `insv`
/// stitched under `geometry` at 1280 × 640 ([`outside::register`]);
/// `None` where the file has no record 2.
///
/// The thumbnail's luma plane is read as it is, a code over 255 (full
/// range, as the X5 codes its video), and its chroma isn't read. It
/// says which way the camera calls up and forward: nothing is fitted to
/// it.
#[doc(hidden)]
pub fn registration(insv: &Path, geometry: &Geometry) -> Result<Option<Registration>, FitCliError> {
    Clip::open(insv)?.registration(geometry)
}

/// [`registration`] as a run takes it, which has its fit in hand by
/// then and doesn't lose it to a check from outside: a record 2 that
/// can't be read as a thumbnail, or a frame 0 that can't be stitched
/// against it, is [`Registration::NONE`], which agrees with nothing,
/// beside the reason. `None` stays what a file without a record 2
/// gives, and only that: 8.6's rules settle up and down on the horizon
/// alone where they find `None`.
#[doc(hidden)]
pub fn registered(
    insv: &Path,
    geometry: &Geometry,
) -> Result<(Option<Registration>, Option<String>), FitCliError> {
    Ok(Clip::open(insv)?.registered(geometry))
}

/// Field 2 of `insv`'s metadata (record 1): the model as the file
/// names it, which `--known-row`'s row holds. Empty where the file
/// names none, and `--known-row` is then refused.
#[doc(hidden)]
pub fn field_2(insv: &Path) -> Result<String, FitCliError> {
    Ok(Clip::open(insv)?.field_2)
}

/// What `--json` writes and `--second` reads: a clip's report, and the
/// entry 8.6's rules made of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Written {
    pub report: FitReport,
    pub entry: Entry,
}

/// The most of a JSON file `--second` and `--given` read.
const MAX_JSON: u64 = 64 << 20;

/// `path`'s bytes, up to [`MAX_JSON`] of them.
fn read_capped(path: &Path) -> Result<Vec<u8>, FitCliError> {
    let io = |source| FitCliError::Io {
        path: path.to_path_buf(),
        source,
    };
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(io)?
        .take(MAX_JSON + 1)
        .read_to_end(&mut bytes)
        .map_err(io)?;
    if bytes.len() as u64 > MAX_JSON {
        return Err(io(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("it is over {} MiB, which no report is", MAX_JSON >> 20),
        )));
    }
    Ok(bytes)
}

/// `--json`'s file read back.
pub fn read_json(path: &Path) -> Result<Written, FitCliError> {
    serde_json::from_slice(&read_capped(path)?).map_err(|source| FitCliError::Json {
        path: path.to_path_buf(),
        source,
    })
}

/// `--given`'s candidates: a JSON list of geometries, each as sphere
/// writes one.
#[doc(hidden)]
pub fn read_candidates(path: &Path) -> Result<Vec<Geometry>, FitCliError> {
    serde_json::from_slice(&read_capped(path)?).map_err(|source| FitCliError::Json {
        path: path.to_path_buf(),
        source,
    })
}

/// `written` as `--json` writes it to `path`: indented JSON, whole or
/// not at all, replacing a file there.
pub fn write_json(path: &Path, written: &Written) -> Result<(), FitCliError> {
    let io = |source| FitCliError::Io {
        path: path.to_path_buf(),
        source,
    };
    let mut bytes = serde_json::to_vec_pretty(written).map_err(|source| FitCliError::Json {
        path: path.to_path_buf(),
        source,
    })?;
    bytes.push(b'\n');
    let mut file = TempFile::create(path).map_err(io)?;
    file.file_mut().write_all(&bytes).map_err(io)?;
    file.persist_replace().map_err(io)
}

/// `value` as compact JSON, for a line of the printout.
fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_else(|e| format!("(not JSON: {e})"))
}

/// One canvas map's row of the sectors' q, and whether they make the
/// map's scale suspect (the review's F017, [`fit::suspect_scale`]).
fn print_sectors(out: &mut dyn Write, under: &CanvasDepth) -> std::io::Result<()> {
    let SceneDepth::Sectors(q) = &under.depth else {
        return Ok(());
    };
    let mut held: Vec<f64> = q.iter().copied().filter(|q| !q.is_nan()).collect();
    held.sort_by(f64::total_cmp);
    let (Some(least), Some(greatest)) = (held.first(), held.last()) else {
        return writeln!(
            out,
            "  under canvas map {:?}: no sector holds a q",
            under.canvas
        );
    };
    let verdict = match fit::suspect_scale(q) {
        None => "physical".to_owned(),
        Some(Suspect::Behind { sector, q_per_m }) => format!(
            "the scale is suspect, sector {sector} lies behind infinity at {q_per_m:.3} m⁻¹"
        ),
        Some(Suspect::NothingFar { sector, q_per_m }) => format!(
            "the scale is suspect, the farthest sector, {sector}, is at {q_per_m:.3} m⁻¹, above \
             {} m⁻¹",
            fit::SUSPECT_FAR_Q_PER_M
        ),
    };
    writeln!(
        out,
        "  under canvas map {:?}: q {least:.3} to {greatest:.3} m⁻¹, median {:.3}, in {} \
         sectors: {verdict}",
        under.canvas,
        held[held.len() / 2],
        held.len()
    )?;
    writeln!(out, "    {q:.3?}")
}

/// What a run prints of its report and entry (8.9): stage G's ranking,
/// the classes, each parameter with its σ, the sectors' q under each
/// canvas map with the scale's flag, the directions the clip
/// leaves undetermined, stage J, the questions, the refinement, the
/// gain, up and down, the cover, the cost, and the entry: its status
/// beside the rules' full text ([`Entry::ruling`]), its geometry with
/// the evidence for people the table takes, and every rule that fired.
pub fn print(out: &mut dyn Write, report: &FitReport, entry: &Entry) -> std::io::Result<()> {
    let at_rest = report.frames.iter().filter(|f| f.at_rest).count();
    writeln!(
        out,
        "{} on {} frames, {at_rest} at rest; base {}",
        json(&report.kind),
        report.frames.len(),
        json(&report.base)
    )?;
    if let Some(depths) = &report.depths {
        writeln!(out, "stated depths: {}", json(depths))?;
    }
    if let Some(height) = report.tripod_height_m {
        writeln!(out, "stated tripod height: {height} m")?;
    }
    if let Some(gross) = &report.gross {
        writeln!(
            out,
            "stage G: {} candidates, {} dropped, {} scored on frames {:?}; best NCC {:.4}, {} \
             survive",
            gross.space, gross.dropped, gross.scored, gross.frames, gross.best_ncc, gross.survivors
        )?;
        writeln!(out, "ranking:")?;
        for (place, ranked) in gross.ranking.iter().enumerate() {
            writeln!(
                out,
                "  {}. NCC {:.4}, relative {:.3?}°: {}",
                place + 1,
                ranked.ncc,
                ranked.relative_deg,
                json(&ranked.geometry)
            )?;
        }
    }
    writeln!(out, "classes: {}", report.classes.len())?;
    for (place, class) in report.classes.iter().enumerate() {
        writeln!(
            out,
            "  class {place}: {:.3} px (sets {:.3?}), wins {}, relative {:.3?}°, {} members, \
             the simplest {}",
            class.residual_px,
            class.set_residuals_px,
            class.wins,
            class.relative_deg,
            class.members.len(),
            class
                .members
                .first()
                .map_or_else(|| "none".to_owned(), json)
        )?;
    }
    if let Some(fine) = &report.fine {
        writeln!(
            out,
            "stage F: median residual {:.3} px",
            fine.median_residual_px
        )?;
        for param in &fine.params {
            writeln!(
                out,
                "  {}: {:.6} ± σ {:.6} (standard error {:.6}, spread over the sets {:.6})",
                json(&param.id),
                param.value,
                param.sigma,
                param.se,
                param.spread
            )?;
        }
        writeln!(out, "  depth: {}", json(&fine.depth))?;
        for under in &fine.depths_by_canvas {
            print_sectors(out, under)?;
        }
        if fine.undetermined.is_empty() {
            writeln!(out, "undetermined directions: none")?;
        } else {
            writeln!(out, "undetermined directions: {:.3?}", fine.undetermined)?;
        }
    }
    if let Some(judge) = &report.judge {
        writeln!(
            out,
            "stage J: class {:?} within {:.4}° at the loosest, {:.4?}° about the rig's X, Y and \
             Z; extrinsics {}",
            judge.class,
            judge.tolerance_deg,
            judge.tolerances_deg,
            json(&judge.extrinsics)
        )?;
        for row in &judge.readings {
            writeln!(
                out,
                "  {}: {:.3} px, {:.3} px along, its field {:.3} px from Q5's best's",
                json(&row.reading),
                row.residual_px,
                row.along_px,
                row.apart_px
            )?;
        }
    }
    writeln!(out, "questions:")?;
    for q in &report.questions {
        writeln!(
            out,
            "  {}: {} at {:.3} px over {} at {:.3} px, σ {:.3} px, wins {} of {}, conditions \
             {:?}, allowance {:.4}°: {}",
            json(&q.id),
            q.best.as_ref().map_or_else(|| "none".to_owned(), json),
            q.best_px,
            q.runner_up.as_ref().map_or_else(|| "none".to_owned(), json),
            q.runner_up_px,
            q.sigma_px,
            q.wins,
            q.sets,
            q.conditions,
            q.allowance_deg,
            if q.settled {
                "settled on this scene"
            } else {
                "open"
            }
        )?;
    }
    if let Some(refinement) = &report.refinement {
        writeln!(
            out,
            "refinement (a suggestion): rotation {:.4?}°, scale {:.6}, centre {:.3?} px",
            refinement.rotation_deg, refinement.scale, refinement.centre_px
        )?;
    }
    if let Some(gain) = &report.gain {
        writeln!(
            out,
            "gain, ln of track 1's lens over track 0's for R, G and B: {:.4?}, spread {:.4?}",
            gain.log_ratio, gain.spread
        )?;
    }
    if let Some(upright) = &report.upright {
        writeln!(out, "up and down: the rule chose {:?}", upright.choice)?;
        for turn in &upright.turns {
            writeln!(
                out,
                "  {:?}: horizon {:.2}° off level, upper over lower {:.3}",
                turn.turn, turn.horizon.tilt_deg, turn.horizon.upper_over_lower
            )?;
        }
        match &upright.registration {
            Some(found) if found.angle_deg.is_nan() => writeln!(
                out,
                "  the camera's thumbnail: not registered, which is no agreement"
            )?,
            Some(found) => writeln!(
                out,
                "  the camera's thumbnail: {:.3}° from our stitch ({:.3?}°), NCC {:.3}: {}",
                found.angle_deg,
                found.rotation_deg,
                found.ncc,
                if found.agrees() {
                    "agrees"
                } else {
                    "disagrees"
                }
            )?,
            None => writeln!(out, "  the camera's thumbnail: none in the file")?,
        }
    }
    if let Some(cover) = &report.cover {
        writeln!(
            out,
            "cover: mean luma by track {:.4?} over 0 to 2 s, {:.4?} over 3 to 10 s",
            cover.early, cover.late
        )?;
    }
    let cost = &report.cost;
    writeln!(
        out,
        "cost: {:.1} s; {} unwraps in {:.1} s, {} predicts in {:.1} s",
        cost.wall_s, cost.unwraps, cost.unwrap_s, cost.predicts, cost.predict_s
    )?;
    writeln!(
        out,
        "entry: {}, {}: {}",
        if entry.stitchable {
            "stitchable"
        } else {
            "not stitchable"
        },
        json(&entry.geometry.status),
        entry.ruling
    )?;
    writeln!(out, "  {}", json(&entry.geometry))?;
    writeln!(out, "rules fired: {}", entry.fired.len())?;
    for fired in &entry.fired {
        writeln!(
            out,
            "  {} {}: {}",
            json(&fired.question),
            json(&fired.outcome),
            fired.text
        )?;
    }
    Ok(())
}

/// A decoded frame as the fit takes its planes.
#[derive(Debug)]
struct Planes(Arc<VideoFrame>);

impl VideoPlanes for Planes {
    fn layout(&self) -> &PixelLayout {
        self.0.layout()
    }

    fn size(&self) -> (u32, u32) {
        self.0.size()
    }

    fn plane(&self, index: usize) -> Option<PlaneData<'_>> {
        self.0.plane(index)
    }

    fn color(&self) -> &ColorInfo {
        self.0.color()
    }
}

/// The mean of a picture's first plane, its luma, as a code over the
/// largest its depth holds; NaN for a picture with no plane in memory.
fn mean_luma(picture: &dyn VideoPlanes) -> f64 {
    let layout = picture.layout();
    let (Some(plane), Some(desc)) = (picture.plane(0), layout.planes.first()) else {
        return f64::NAN;
    };
    let row_bytes = desc.row_bytes(plane.width);
    let shift = if layout.msb_aligned {
        16u32.saturating_sub(u32::from(layout.bit_depth))
    } else {
        0
    };
    let (mut sum, mut count) = (0u64, 0u64);
    for y in 0..plane.height {
        let Some(row) = plane.row(y, row_bytes) else {
            return f64::NAN;
        };
        match desc.bytes {
            SampleBytes::One => sum += row.iter().map(|b| u64::from(*b)).sum::<u64>(),
            SampleBytes::Two => {
                sum += row
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| u64::from(u16::from_le_bytes([b[0], b[1]]) >> shift))
                    .sum::<u64>();
            }
        }
        count += u64::from(plane.width) * u64::from(desc.components);
    }
    let largest = (1u64 << u32::from(layout.bit_depth).min(16)) - 1;
    sum as f64 / count as f64 / largest as f64
}

/// Record 2's cap: a 4096 × 2048 thumbnail in NV12 with its header and
/// room to spare. The X5's is 1280 × 640, 1.2 MB.
const MAX_THUMBNAIL: usize = 16 << 20;

/// The stitch a thumbnail is registered against.
const REGISTER_SIZE: (u32, u32) = (1280, 640);

/// A camera's file open for a fit: probe's report, its two lens streams
/// by track, and what its trailer gives a stitch.
struct Clip {
    path: PathBuf,
    report: ProbeReport,
    /// The lens streams, by track.
    streams: [StreamInfo; 2],
    stitching: Stitching,
    /// Field 2 of the metadata, the model as the file names it.
    field_2: String,
    /// Kept so that the stop it hands the decoders stays live.
    _stop_source: StopSource,
    stop: Stop,
    warnings: Vec<Warning>,
}

/// The decoders a clip's frames come from.
enum Reader {
    /// `Still::open_pair`'s, with one more decoder on the track whose
    /// next frames are asked for.
    Pair(Box<(StillPair<'static>, Option<Still<'static>>)>),
    /// One a track.
    Each(Box<[Still<'static>; 2]>),
}

impl Clip {
    fn refused(&self, message: impl Into<String>) -> FitCliError {
        FitCliError::File {
            path: self.path.clone(),
            message: message.into(),
        }
    }

    /// `insv` probed, its lens tracks found and its trailer read, each
    /// through the confinement as `spherecut frame` reads them.
    fn open(insv: &Path) -> Result<Clip, FitCliError> {
        let refused = |message: String| FitCliError::File {
            path: insv.to_path_buf(),
            message,
        };
        let failed = |e: still::Failure| refused(e.message);
        let stop_source = StopSource::new();
        let stop = Stop::of(&stop_source);
        let src = Source::path(insv);
        let report = still::probe_report(src, &stop).map_err(failed)?;
        // The trailer's own refusal first, which names the part at fault.
        let stitching = still::pair_stitching(src).map_err(failed)?;
        let Some(lenses) = &report.camera_file.lenses else {
            return Err(refused(
                "it isn't a camera's pair of lenses: probe finds no two lens tracks in it".into(),
            ));
        };
        let stream = |index: usize| {
            report
                .streams
                .iter()
                .find(|s| s.index == index)
                .cloned()
                .ok_or_else(|| refused(format!("probe names lens stream {index} but has none")))
        };
        let streams = [stream(lenses.tracks[0])?, stream(lenses.tracks[1])?];
        let field_2 = match record(insv, 1, MAX_METADATA)? {
            Some(bytes) => parse_metadata(&bytes)
                .map_err(|e| refused(format!("the metadata (record 1): {e}")))?
                .model
                .unwrap_or_default(),
            None => String::new(),
        };
        Ok(Clip {
            path: insv.to_path_buf(),
            report,
            streams,
            stitching,
            field_2,
            _stop_source: stop_source,
            stop,
            warnings: Vec::new(),
        })
    }

    fn failed(&self, e: still::Failure) -> FitCliError {
        self.refused(e.message)
    }

    /// Refuses `--known-row` on a file whose row can't be written: one
    /// that names no model, or one whose model the table has no row of
    /// its own for.
    fn own_row(&self) -> Result<(), FitCliError> {
        if self.field_2.is_empty() {
            return Err(self.refused(
                "--known-row writes the row of the camera a file names in field 2 of its \
                 metadata (record 1), and this file names no model",
            ));
        }
        if !has_row(&self.field_2) {
            return Err(self.refused(format!(
                "--known-row rewrites a row the table of cameras has, and it has none for \
                 `{}`, this file's model: the file is fitted on the {}'s row, whose name, \
                 firmware and LRV halves aren't this camera's. Add a row for the model to \
                 crates/camera/src/insta360/known.rs first, then fit again",
                self.field_2, self.stitching.known.model
            )));
        }
        Ok(())
    }

    /// The warnings the decoders gave, each once.
    fn print_warnings(&self, out: &mut dyn Write) -> std::io::Result<()> {
        let mut said = BTreeMap::new();
        for warning in &self.warnings {
            *said.entry(warning.message.as_str()).or_insert(0usize) += 1;
        }
        for (message, times) in said {
            match times {
                1 => writeln!(out, "warning: {message}")?,
                _ => writeln!(out, "warning ({times} times): {message}")?,
            }
        }
        Ok(())
    }

    /// The software decoder, whatever the host has.
    fn options() -> Options {
        Options {
            decoder: Decoder::Software,
            ..Options::default()
        }
    }

    /// A decoder of `track`'s stream alone.
    fn track(&mut self, track: usize) -> Result<Still<'static>, FitCliError> {
        let probed = Probed {
            report: self.report.clone(),
            stream: self.streams[track].clone(),
        };
        Still::open(
            Source::path(&self.path),
            &probed,
            None,
            &Clip::options(),
            &self.stop,
            &mut self.warnings,
        )
        .map_err(|e| self.failed(e))
    }

    /// The pair as `spherecut frame` opens it, on the CPU.
    fn pair(&mut self) -> Result<StillPair<'static>, FitCliError> {
        let pair = PairOptions {
            geometry: Some(self.stitching.known.geometry.clone()),
            ..PairOptions::default()
        };
        Still::open_pair(
            Source::path(&self.path),
            &self.report,
            None,
            &Clip::options(),
            &pair,
            &self.stop,
            &mut self.warnings,
        )
        .map_err(|e| self.failed(e))
    }

    /// Frame `n` of `still`'s track, exactly.
    fn seek(&mut self, still: &mut Still<'static>, n: u32) -> Result<Arc<VideoFrame>, FitCliError> {
        still
            .seek(
                TimeSpec::Frame(u64::from(n)),
                SeekMode::Exact,
                &mut self.warnings,
            )
            .map(|decoded| decoded.frame)
            .map_err(|e| self.failed(e))
    }

    /// The frame after the last one `still` gave, or `None` at its end.
    fn after(
        &mut self,
        still: &mut Still<'static>,
    ) -> Result<Option<Arc<VideoFrame>>, FitCliError> {
        still.next(&mut self.warnings).map_err(|e| self.failed(e))
    }

    /// Frame `n` of both tracks, each from its own decoder, held to one
    /// time as `StillPair::seek` holds a pair.
    fn seek_each(
        &mut self,
        lenses: &mut [Still<'static>; 2],
        n: u32,
    ) -> Result<[Arc<VideoFrame>; 2], FitCliError> {
        let [first, second] = lenses;
        let frames = [self.seek(first, n)?, self.seek(second, n)?];
        self.one_time(&[first, second], &frames, n)?;
        Ok(frames)
    }

    /// Refuses two frames that don't show one time in the file.
    fn one_time(
        &self,
        lenses: &[&mut Still<'static>; 2],
        frames: &[Arc<VideoFrame>; 2],
        n: u32,
    ) -> Result<(), FitCliError> {
        let at = |t: usize| Time::from_pts(frames[t].pts, lenses[t].info().time_base).ok();
        let times = [at(0), at(1)];
        if times[0].is_none() || times[0] != times[1] {
            return Err(self.refused(format!(
                "the lenses don't show one time at frame {n}: track 0 at pts {} and track 1 at \
                 pts {}",
                frames[0].pts, frames[1].pts
            )));
        }
        Ok(())
    }

    fn decode(
        &mut self,
        frames: &[u32],
        next: Option<u8>,
        as_pair: bool,
    ) -> Result<Vec<FramePair>, FitCliError> {
        let next = match next {
            None => None,
            Some(track @ (0 | 1)) => Some(usize::from(track)),
            Some(track) => {
                return Err(FitCliError::Usage(format!(
                    "a pair has tracks 0 and 1, and no track {track}"
                )));
            }
        };
        let mut reader = if as_pair {
            let after = match next {
                Some(track) => Some(self.track(track)?),
                None => None,
            };
            Reader::Pair(Box::new((self.pair()?, after)))
        } else {
            Reader::Each(Box::new([self.track(0)?, self.track(1)?]))
        };
        let mut pairs = Vec::with_capacity(frames.len());
        for &n in frames {
            let (lenses, after) = match &mut reader {
                Reader::Pair(both) => {
                    let (pair, after) = &mut **both;
                    let decoded = pair
                        .seek(
                            TimeSpec::Frame(u64::from(n)),
                            SeekMode::Exact,
                            &mut self.warnings,
                        )
                        .map_err(|e| self.failed(e))?;
                    let after = match after {
                        Some(still) => {
                            self.seek(still, n)?;
                            self.after(still)?
                        }
                        None => None,
                    };
                    (decoded.frames, after)
                }
                Reader::Each(lenses) => {
                    let frames = self.seek_each(lenses, n)?;
                    let after = match next {
                        Some(track) => self.after(&mut lenses[track])?,
                        None => None,
                    };
                    (frames, after)
                }
            };
            let [first, second] = lenses;
            pairs.push(FramePair {
                index: n,
                lenses: [Box::new(Planes(first)), Box::new(Planes(second))],
                next: after.map(|frame| Box::new(Planes(frame)) as Box<dyn VideoPlanes>),
            });
        }
        Ok(pairs)
    }

    /// Each track's side as probe has it.
    fn sides(&self) -> [u32; 2] {
        [0, 1].map(|t| self.streams[t].video.as_ref().map_or(0, |v| v.width))
    }

    /// The rig `geometry` builds on the file's calibration, with the
    /// default tune and track 0 in front, as `Still::open_pair` builds
    /// it.
    fn rig(&self, geometry: &Geometry, sides: [u32; 2]) -> Result<Rig, FitCliError> {
        self.rig_at(geometry, sides, Tune::default().q_per_m)
    }

    /// [`Clip::rig`] with the stitch distance at `q_per_m`, in m⁻¹.
    fn rig_at(
        &self,
        geometry: &Geometry,
        sides: [u32; 2],
        q_per_m: f64,
    ) -> Result<Rig, FitCliError> {
        let tune = Tune {
            q_per_m,
            ..Tune::default()
        };
        Rig::build(&self.stitching.calibration, geometry, &tune, 0, sides)
            .map_err(|e| FitCliError::Fit(FitError::Rig(e)))
    }

    fn turns(
        &mut self,
        frames: &[u32],
        spec: &StripSpec,
        each: &mut dyn FnMut(u32, &Turn) -> std::io::Result<()>,
    ) -> Result<Vec<(u32, Turn)>, FitCliError> {
        let base = self.stitching.known.geometry.clone();
        let track = usize::from(block0_track(&base));
        let mut still = self.track(track)?;
        let (rig, twin) = self.rig_and_twin(&base, still.info().size.0)?;
        let mut turns = Vec::with_capacity(frames.len());
        for &n in frames {
            let frame = self.seek(&mut still, n)?;
            let turn = match self.after(&mut still)? {
                Some(after) => turn_of(&rig, &twin, &frame, &after, spec)?.0,
                None => Turn {
                    deg: f64::NAN,
                    se_deg: f64::NAN,
                },
            };
            each(n, &turn).map_err(|source| FitCliError::Io {
                path: PathBuf::from("the output"),
                source,
            })?;
            turns.push((n, turn));
        }
        Ok(turns)
    }

    /// The rig of `base` for pictures `side` wide on both tracks, and
    /// its twin with the blocks' tracks swapped: one pair that holds a
    /// frame of block 0's track in that track's place and another frame
    /// of the same track in the other's gives block 0's strip of the
    /// first under the rig and of the second under the twin.
    fn rig_and_twin(&self, base: &Geometry, side: u32) -> Result<(Rig, Rig), FitCliError> {
        let rig = self.rig(base, [side; 2])?;
        let mut twin = rig;
        twin.lenses[0].track = rig.lenses[1].track;
        twin.lenses[1].track = rig.lenses[0].track;
        Ok((rig, twin))
    }

    fn input(&self, frames: Vec<FramePair>, given: Option<Vec<Geometry>>) -> FitInput {
        let probed = self.sides();
        let sides = match frames.first() {
            Some(frame) => [frame.lenses[0].size().0, frame.lenses[1].size().0],
            None => probed,
        };
        FitInput {
            calibration: self.stitching.calibration,
            base: self.stitching.known.geometry.clone(),
            tune: Tune::default(),
            front_track: 0,
            sides,
            candidates: given.map_or(Candidates::All, Candidates::Given),
            frames,
        }
    }

    fn cover(&mut self, frames: &[u32]) -> Result<Cover, FitCliError> {
        let mut lenses = [self.track(0)?, self.track(1)?];
        let mut lumas = Vec::with_capacity(frames.len());
        for &n in frames {
            let pair = self.seek_each(&mut lenses, n)?;
            let means = [mean_luma(pair[0].as_ref()), mean_luma(pair[1].as_ref())];
            lumas.push((pair[0].time.to_secs_f64(), means));
        }
        Ok(outside::cover(&lumas))
    }

    /// [`Clip::registration`] for a run: its failure as a registration
    /// that agrees with nothing, and the reason.
    fn registered(&mut self, geometry: &Geometry) -> (Option<Registration>, Option<String>) {
        match self.registration(geometry) {
            Ok(found) => (found, None),
            Err(e) => (Some(Registration::NONE), Some(e.to_string())),
        }
    }

    fn registration(&mut self, geometry: &Geometry) -> Result<Option<Registration>, FitCliError> {
        let Some(bytes) = record(&self.path, 2, MAX_THUMBNAIL)? else {
            return Ok(None);
        };
        let theirs = thumbnail(&bytes)
            .map(|picture| luma_picture(&picture))
            .map_err(|e| self.refused(format!("the thumbnail (record 2): {e}")))?;
        let mut lenses = [self.track(0)?, self.track(1)?];
        let frames = self.seek_each(&mut lenses, 0)?;
        let rig = self.rig(geometry, [frames[0].size().0, frames[1].size().0])?;
        let pair =
            LensPair::new([frames[0].as_ref(), frames[1].as_ref()]).map_err(FitError::from)?;
        let ours = render_rig_of(
            &pair,
            &rig,
            [[1.0; 3]; 2],
            &ViewParams::equirect(DQuat::IDENTITY),
            REGISTER_SIZE,
            &RigOptions::default(),
        )
        .map_err(FitError::from)?;
        Ok(Some(outside::register(&ours, &theirs)))
    }
}

/// Whether camera's table has a row of its own for the model `field_2`
/// names. A model with no row gets another's, worded as such
/// (`known::lookup`), and so does the empty name, which no camera has:
/// a model the table answers as it answers that one has no row.
fn has_row(field_2: &str) -> bool {
    known::lookup(field_2, "") != known::lookup("", "")
}

/// Record `id` of `insv`'s trailer, up to `max` bytes of it; `None`
/// where the file has no trailer or no such record.
fn record(insv: &Path, id: u8, max: usize) -> Result<Option<Vec<u8>>, FitCliError> {
    let io = |source| FitCliError::Io {
        path: insv.to_path_buf(),
        source,
    };
    let refused = |message: String| FitCliError::File {
        path: insv.to_path_buf(),
        message,
    };
    let mut file = File::open(insv).map_err(io)?;
    let len = file.metadata().map_err(io)?.len();
    let Some(trailer) = read_trailer(&mut file, len)
        .map_err(|e| refused(format!("the Insta360 trailer can't be read: {e}")))?
    else {
        return Ok(None);
    };
    read_record(&mut file, &trailer, id, max)
        .map_err(|e| refused(format!("the trailer's record {id} can't be read: {e}")))
}

/// A thumbnail's luma as a picture: each pixel's code over 255, in all
/// three channels.
fn luma_picture(picture: &Nv12Image) -> ImageF64 {
    ImageF64 {
        width: picture.width,
        height: picture.height,
        data: picture
            .y
            .iter()
            .flat_map(|y| [f64::from(*y) / 255.0; 3])
            .collect(),
    }
}

/// Block 0's strips of two frames of its own track, `frame` and
/// `after`, and the turn between them ([`fit::turn`]): the two made
/// ready as one pair, `frame` in block 0's track's place, and unwrapped
/// under the rig and its twin ([`Clip::rig_and_twin`]).
fn turn_of(
    rig: &Rig,
    twin: &Rig,
    frame: &VideoFrame,
    after: &VideoFrame,
    spec: &StripSpec,
) -> Result<(Turn, [Strip; 2]), FitCliError> {
    let mut slots: [&dyn VideoPlanes; 2] = [after, after];
    if let Some(slot) = slots.get_mut(rig.lenses[0].track) {
        *slot = frame;
    }
    let pair = LensPair::new(slots).map_err(FitError::from)?;
    let [prev, _] = strips_of(&pair, rig, spec).map_err(FitError::from)?.lenses;
    let [next, _] = strips_of(&pair, twin, spec).map_err(FitError::from)?.lenses;
    let turn = fit::turn(&prev, &next, spec);
    Ok((turn, [prev, next]))
}

/// How the lens offset is looked for (M3 plan 4.3's P-TRK, on pixels).
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct OffsetPlan {
    /// A window's length in frames: a second of them.
    pub window: u32,
    /// Every how many frames one is measured.
    pub stride: u32,
    /// The most windows read.
    pub most: usize,
    pub spec: StripSpec,
    /// The frames scanned for windows; `None` for the whole clip.
    pub scan: Option<Range<u32>>,
    /// The stitch distance the windows' strips are unwrapped at, as
    /// q = 1/D in m⁻¹ (`Tune::q_per_m`): where the scene lies. A scene
    /// at another distance steps across the seam by the lenses'
    /// baseline over the difference, 0.9° between 2 m and infinitely
    /// far, which the sweep reads as it would a part of a frame's turn.
    pub q_per_m: f64,
    /// The geometry the strips are unwrapped under; `None` for the
    /// table's entry for the file's camera. The sweep trusts it: a
    /// rotation between the lenses that the geometry gets wrong, about
    /// the axis the camera turns about, is read as a part of a frame's
    /// turn too. A file drawn under other conventions than the table's
    /// row gives its own here.
    pub geometry: Option<Geometry>,
}

impl OffsetPlan {
    /// The plan for a clip at about 30 frames a second: windows of 30
    /// frames, every third frame measured, six windows at most, on Tier
    /// 1's strips at the default tune's stitch distance, 2 m.
    pub fn at_30() -> OffsetPlan {
        OffsetPlan {
            window: 30,
            stride: 3,
            most: 6,
            spec: StripSpec::TIER1,
            scan: None,
            q_per_m: Tune::default().q_per_m,
            geometry: None,
        }
    }
}

/// What the lens offset's check found, and what it cost.
///
/// Its lens 0 and lens 1 are the calibration's blocks 0 and 1, as
/// [`offset`] numbers them, and not the file's tracks: `block_tracks`
/// says which track each reads.
#[doc(hidden)]
#[derive(Debug, Clone, PartialEq)]
pub struct LensOffset {
    /// The track each calibration block reads under the table's
    /// geometry for the file, block 0's first: `[1, 0]` under a
    /// reversed binding, where the lens 1 that the sweep shifts and the
    /// slope calls late is track 0.
    pub block_tracks: [usize; 2],
    /// Lens 0's turn at each frame scanned.
    pub turns: Vec<(u32, Turn)>,
    /// The windows read.
    pub windows: Vec<Range<u32>>,
    /// Each window's seam rms with lens 1 shifted by k frames, k = −2
    /// to 3.
    pub rows: Vec<[f64; 6]>,
    /// The sweep over k = −2 to 2.
    pub sweep: Sweep,
    /// The sweep over the same rows read a frame on, lens 1's frame
    /// n + k + 1 against lens 0's frame n, so that a lens 1 on time
    /// reads here as a frame early, at k = −1. Its margin there is the
    /// sweep's at k = +1 negated, with the same standard error: an
    /// identity of the sweep, printed beside it and held to nothing, and
    /// no control. The offset rule's control is the Tier 2c gate's
    /// synthetic pair with lens 1 planted a frame late (`planted_late`
    /// in cli's `tests/tier2_fit.rs`).
    pub late: Sweep,
    /// Each measured frame's turn and seam, for the regression.
    pub frames: Vec<OffsetTurn>,
    pub slope: Slope,
    /// The seconds the scan for the windows took, and the frames it
    /// measured.
    pub scan_s: f64,
    /// The seconds the windows' strips took, and how many pairs of
    /// frames were decoded and unwrapped for them.
    pub strips_s: f64,
    pub unwrapped: usize,
}

/// The lens offset of `insv` from its pixels (4.3), lens 0 and lens 1
/// being calibration blocks 0 and 1 ([`LensOffset::block_tracks`] names
/// their tracks): lens 0's turn at every `stride`th frame; the windows
/// in which it turns
/// ([`offset::windows`]); each window's seam rms with lens 1 shifted by
/// k = −2 to 3 frames, from each frame's strips unwrapped once; the
/// sweep over k = −2 to 2 ([`offset::sweep`]) and, beside it, the same
/// over the rows read a frame on, an identity of the sweep and no
/// control ([`LensOffset::late`]); and the regression of the seam's
/// rigid terms on the turn over the windows' measured frames
/// ([`offset::regress_turns`]).
///
/// A window too near the clip's ends for every shift is left out. Both
/// tracks are read a decoder each, frame after frame.
#[doc(hidden)]
pub fn lens_offset(insv: &Path, plan: &OffsetPlan) -> Result<LensOffset, FitCliError> {
    Clip::open(insv)?.lens_offset(plan)
}

/// The shifts a sweep's rows hold: k = −2 to 3.
const SHIFTS: Range<i64> = -2..4;

impl Clip {
    fn lens_offset(&mut self, plan: &OffsetPlan) -> Result<LensOffset, FitCliError> {
        if plan.window == 0 || plan.stride == 0 {
            return Err(FitCliError::Usage(
                "a window and a stride are a frame at least".into(),
            ));
        }
        let base = match &plan.geometry {
            Some(given) => given.clone(),
            None => self.stitching.known.geometry.clone(),
        };
        let block0 = usize::from(block0_track(&base));
        let mut lenses = [self.track(0)?, self.track(1)?];
        let sides = [0, 1].map(|t| lenses[t].info().size.0);
        let (rig, twin) = self.rig_and_twin(&base, sides[block0])?;
        let block_tracks = [rig.lenses[0].track, rig.lenses[1].track];
        let count = lenses[block0]
            .info()
            .frame_count
            .map_or(u32::MAX, |c| u32::try_from(c).unwrap_or(u32::MAX));
        let scan = plan.scan.clone().unwrap_or(0..count);

        // The scan: block 0's track alone, frame after frame.
        let began = Instant::now();
        let mut turns = Vec::new();
        let mut held = Some(self.seek(&mut lenses[block0], scan.start)?);
        let mut n = scan.start;
        while let Some(frame) = held.take() {
            if n >= scan.end {
                break;
            }
            let after = self.after(&mut lenses[block0])?;
            if (n - scan.start).is_multiple_of(plan.stride)
                && let Some(after) = &after
            {
                turns.push((n, turn_of(&rig, &twin, &frame, after, &plan.spec)?.0));
            }
            held = after;
            n += 1;
        }
        let scan_s = began.elapsed().as_secs_f64();

        // The windows' strips: every frame a shift reaches, once.
        let began = Instant::now();
        let rig = self.rig_at(&base, sides, plan.q_per_m)?;
        let windows: Vec<Range<u32>> = offset::windows(&turns, plan.window, plan.most)
            .into_iter()
            .filter(|w| {
                w.start >= 2 && u64::from(w.end) + 3 <= u64::from(n.max(scan.end.min(count)))
            })
            .collect();
        let (mut rows, mut frames, mut unwrapped) = (Vec::new(), Vec::new(), 0);
        for window in &windows {
            let (first, end) = (window.start - 2, window.end + 3);
            let mut strips: BTreeMap<u32, [Strip; 2]> = BTreeMap::new();
            for m in first..end {
                let pair = if m == first {
                    self.seek_each(&mut lenses, m)?
                } else {
                    let [a, b] = &mut lenses;
                    let (Some(x), Some(y)) = (self.after(a)?, self.after(b)?) else {
                        return Err(self.refused(format!("no frame {m}, which a window reaches")));
                    };
                    let frames = [x, y];
                    self.one_time(&[a, b], &frames, m)?;
                    frames
                };
                let ready =
                    LensPair::new([pair[0].as_ref(), pair[1].as_ref()]).map_err(FitError::from)?;
                let unwrapped_strips =
                    strips_of(&ready, &rig, &plan.spec).map_err(FitError::from)?;
                strips.insert(m, unwrapped_strips.lenses);
                unwrapped += 1;
            }
            let measured: Vec<u32> = window.clone().step_by(plan.stride as usize).collect();
            let shifted = |n: u32, k: i64| {
                u32::try_from(i64::from(n) + k)
                    .ok()
                    .and_then(|m| strips.get(&m))
            };
            let mut row = [f64::NAN; 6];
            for (cell, k) in row.iter_mut().zip(SHIFTS) {
                *cell = offset::seam_rms(measured.iter().filter_map(|&n| {
                    let (lens0, lens1) = (&strips.get(&n)?[0], &shifted(n, k)?[1]);
                    Some(offset::seam_square(lens0, lens1))
                }));
            }
            rows.push(row);
            for &n in &measured {
                let (Some(here), Some(next)) = (strips.get(&n), strips.get(&(n + 1))) else {
                    continue;
                };
                frames.push(OffsetTurn {
                    turn: offset::rigid(&here[0], &next[0], &plan.spec).terms,
                    seam: offset::rigid(&here[0], &here[1], &plan.spec).terms,
                });
            }
        }
        let strips_s = began.elapsed().as_secs_f64();
        let at = |from: usize| -> Vec<[f64; 5]> {
            rows.iter()
                .map(|row: &[f64; 6]| std::array::from_fn(|i| row[i + from]))
                .collect()
        };
        Ok(LensOffset {
            sweep: offset::sweep(&at(0)),
            late: offset::sweep(&at(1)),
            slope: offset::regress_turns(&frames),
            block_tracks,
            turns,
            windows,
            rows,
            frames,
            scan_s,
            strips_s,
            unwrapped,
        })
    }
}

/// The row of camera's table that `entry` makes of `base`, as Rust
/// source: a `Row` literal as `known.rs` writes the X5's. `field_2` is
/// the file's own field 2, the model as record 1 names it, which a row
/// holds and a [`Known`] doesn't; the rest of `base` is kept, and the
/// geometry and `stitchable` are `entry`'s.
///
/// Every field is named. The placeholder `EulerConv` and the radial-only
/// V6 reading are written by their names, as the table writes them, and
/// any other value field by field; a fitted rotation and translation
/// are written through `DQuat::from_xyzw` and `DVec3::new`, which a
/// constant may call. The row's name is the model's, in capitals.
pub fn known_row(field_2: &str, base: &Known, entry: &Entry) -> String {
    let geometry = &entry.geometry;
    let name: String = base
        .model
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    let name = match name.chars().next() {
        Some(c) if c.is_ascii_alphabetic() => name,
        _ => format!("ROW_{name}"),
    };
    let canvas = match geometry.canvas {
        CanvasMap::Fitted { scale } => format!("CanvasMap::Fitted {{ scale: {scale:?} }}"),
        listed => format!("CanvasMap::{listed:?}"),
    };
    let quarter = |turn: QuarterTurn| format!("QuarterTurn::{turn:?}");
    let euler = |conv: EulerConv| {
        if conv == EulerConv::PLACEHOLDER {
            return "EulerConv::PLACEHOLDER".to_owned();
        }
        let [a, b, c] = conv.axes;
        let [first, second, third] = conv.order;
        let [yaw, pitch, roll] = conv.signs;
        format!(
            "EulerConv {{ axes: [Axis::{a:?}, Axis::{b:?}, Axis::{c:?}], order: \
             [Angle::{first:?}, Angle::{second:?}, Angle::{third:?}], signs: [Sign::{yaw:?}, \
             Sign::{pitch:?}, Sign::{roll:?}], roll_offset: {} }}",
            quarter(conv.roll_offset)
        )
    };
    let extrinsics = match geometry.extrinsics {
        Extrinsics::Stored(conv) => format!("Extrinsics::Stored({})", euler(conv)),
        Extrinsics::Fitted {
            relative,
            translation_m,
        } => format!(
            "Extrinsics::Fitted {{ relative: DQuat::from_xyzw({:?}, {:?}, {:?}, {:?}), \
             translation_m: DVec3::new({:?}, {:?}, {:?}) }}",
            relative.x,
            relative.y,
            relative.z,
            relative.w,
            translation_m.x,
            translation_m.y,
            translation_m.z
        ),
    };
    let v6 = if geometry.v6 == V6Reading::RADIAL_ONLY {
        "V6Reading::RADIAL_ONLY".to_owned()
    } else {
        let tangential = geometry.v6.tangential.map_or_else(
            || "None".to_owned(),
            |t| {
                format!(
                    "Some(Tangential {{ pair: PairOrder::{:?}, extension: {} }})",
                    t.pair, t.extension
                )
            },
        );
        let prism = geometry.v6.prism.map_or_else(
            || "None".to_owned(),
            |p| {
                format!(
                    "Some(Prism {{ at: PrismAt::{:?}, order: PrismOrder::{:?} }})",
                    p.at, p.order
                )
            },
        );
        format!("V6Reading {{ tangential: {tangential}, prism: {prism} }}")
    };
    let measured: Vec<String> = base.measured_on.iter().map(|f| format!("{f:?}")).collect();
    let fields = [
        ("model", format!("{:?}", base.model)),
        ("field_2", format!("{field_2:?}")),
        ("measured_on", format!("&[{}]", measured.join(", "))),
        ("binding", format!("Binding::{:?}", geometry.binding)),
        ("canvas", canvas),
        ("extrinsics", extrinsics),
        ("turn", format!("TurnAxis::{:?}", geometry.turn)),
        ("tz", format!("TranslationConv::{:?}", geometry.tz)),
        ("upright", quarter(geometry.upright)),
        (
            "generation",
            format!("Generation::{:?}", geometry.generation),
        ),
        ("v6", v6),
        ("status", format!("Status::{:?}", geometry.status)),
        ("evidence", format!("{:?}", geometry.evidence)),
        ("lrv_half_track", format!("{:?}", base.lrv_half_track)),
        ("screen_side_track", format!("{:?}", base.screen_side_track)),
        ("stitchable", format!("{}", entry.stitchable)),
    ];
    let mut row = format!("const {name}: Row = Row {{\n");
    for (field, value) in fields {
        row.push_str(&format!("    {field}: {value},\n"));
    }
    row.push_str("};");
    row
}
