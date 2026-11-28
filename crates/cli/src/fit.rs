//! `rig-fit`, the developer tool that fits a camera's geometry to one of
//! its clips (M3 plan 8.9): it decodes the frames it is told to in
//! software, builds the candidates through `spherecut-camera`, calls
//! `render::seam::fit`, and prints the ranking, the classes, σ, the
//! directions the clip leaves undetermined, the rules that fired and the
//! refinement. `--json` writes the report, and `--known-row` prints the
//! table's row that follows from it.
//!
//! The module is always built, so that its tests run with the rest; the
//! `fit` feature gates the binary alone (`src/bin/rig-fit.rs`).
//!
//! ```text
//! cargo run -p spherecut-cli --features fit --bin rig-fit --release -- \
//!   <insv> --frames 0:300:30 --kind wall --wall 1.5 --clutter 3:5 \
//!   --json out.json
//! ```

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use spherecut_camera::insta360::known::Known;
use spherecut_render::seam::StripSpec;
use spherecut_render::seam::fit::{Entry, FitError, FitInput, FitReport, FramePair, Kind, Turn};
use spherecut_sphere::rig::Geometry;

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
    /// Print the row of the table of cameras that follows, as Rust
    /// source.
    #[arg(long)]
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
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
fn kind(s: &str) -> Result<Kind, String> {
    todo!()
}

/// `--clutter`'s value: NEAR:FAR in metres, near first.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
fn clutter(s: &str) -> Result<[f64; 2], String> {
    todo!()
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
    todo!()
}

/// Everything [`main`] does after parsing: the run `args` ask for, what
/// it prints written to `out`, and what it wrote handed back, so that a
/// test runs it in process.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn run(args: &Args, out: &mut dyn Write) -> Result<RunOutput, FitCliError> {
    todo!()
}

/// `--frames`' value as frame indices, in order: FIRST:END:STEP, END not
/// included, or a list of frames separated by commas. An error says
/// what is wrong with it.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn frames(spec: &str) -> Result<Vec<u32>, String> {
    todo!()
}

/// The named frames of `insv`, decoded in software: both tracks' planes
/// of each, and, where `next` is given, the frame after it on that
/// track, for the at-rest test.
///
/// Unit (c) shapes the arguments.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn decode(
    insv: &Path,
    frames: &[u32],
    next: Option<u8>,
) -> Result<Vec<FramePair>, FitCliError> {
    todo!()
}

/// How far lens 0 turns from each named frame of `insv` to its next,
/// under the table's geometry for the file: one pair of frames decoded
/// and unwrapped at a time, and nothing held past its frame.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn turns(
    insv: &Path,
    frames: &[u32],
    spec: &StripSpec,
) -> Result<Vec<(u32, Turn)>, FitCliError> {
    todo!()
}

/// What a fit reads of `insv`: its calibration and the table's entry
/// for its camera, as `spherecut-camera` gives them, the default tune,
/// track 0 in front, the candidates (`given`'s, or the whole space) and
/// `frames`.
///
/// Unit (c) shapes the arguments.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn input(
    insv: &Path,
    frames: Vec<FramePair>,
    given: Option<Vec<Geometry>>,
) -> Result<FitInput, FitCliError> {
    todo!()
}

/// The row of camera's table that `entry` makes of `base`, as Rust
/// source: a `Row` literal as `known.rs` writes the X5's. `field_2` is
/// the file's own field 2, the model as record 1 names it, which a row
/// holds and a [`Known`] doesn't; the rest of `base` is kept, and the
/// geometry and `stitchable` are `entry`'s.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn known_row(field_2: &str, base: &Known, entry: &Entry) -> String {
    todo!()
}
