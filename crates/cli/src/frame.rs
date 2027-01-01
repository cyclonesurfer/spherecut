//! `spherecut frame`: one frame of a stitched equirect, rendered through a
//! virtual camera into a PNG (M1 plan section 5, DECISIONS D27); or with
//! `--project`, the frame of a project's sequence at a time, as `spherecut
//! render` renders it (M2 plan amendment 2 item 5, D51).
//!
//! The steps, in order:
//!
//! 1. the command line, which clap parses and [`FrameArgs::check`] checks
//!    further (exit 2);
//! 2. the output, before any work: something already there is refused
//!    unless `--overwrite` is given, and a directory, pipe or device
//!    either way ([`check_output`]);
//! 3. the SIGINT handler (`crate::interrupt`), then the temporary file;
//!    the work runs on a worker thread while this one waits for it, and
//!    the first Ctrl+C stops it (exit 4, no output);
//! 4. with `--project`, the project and its media, loaded as `render`
//!    loads them (a GoPro EAC pair is refused `not_yet` until M3.18,
//!    before the offline check, and any `provisional_geometry` warning is
//!    given; an offline clip is exit 1), and the sequence's frame at the
//!    time asked for, in sequence time (`out_of_range` past its end): the
//!    source frame it shows, the output's size, and its views, as
//!    [`frame_views`] gives the export them; then probe, through the
//!    confinement (D24), and what the export refuses on it, in its words
//!    and naming the media (`render`'s refusal, `not_equirect` for an
//!    equirect source of a camera's pair and a camera the table won't
//!    stitch); a project's dual-fisheye source renders stitched by the
//!    project's own numbers ([`Still::open_project_pair`]), refused
//!    `not_equirect` in the export's words once its lenses open where the
//!    frame lock refuses them, as `render` refuses it, and its
//!    equirect source as an equirect whatever its metadata says; and for
//!    a file, the layout: only a stitched equirect renders, unless
//!    `--equirect` says it is one, or a camera's pair of lenses (an
//!    Insta360 file): stitched
//!    ([`Still::open_pair`], with `--geometry`, `--stitch-distance` and
//!    `--seam`) on the GPU, or on the CPU under `--reference`, both
//!    lenses decoded as any stream is (M3.7), or one lens raw with
//!    `--lens`; a pair that can't be stitched (no calibration, or one
//!    that can't be read) is `not_equirect` with `--lens 0|1`'s hint;
//!    the pair's flags on any other file are a usage error, and probe's
//!    `bad_trailer` warnings are the run's too;
//! 5. the GPU, unless `--reference` renders on the CPU (exit 3 without
//!    one);
//! 6. the decoder, on the render node of the GPU that renders (D39 has the
//!    order `auto` tries);
//! 7. the seek, which must be exact;
//! 8. the render;
//! 9. the PNG, written next to the output and published only if nothing
//!    has appeared there meanwhile (D16), or over it with `--overwrite`;
//! 10. the report: one line on stdout, or the `--json` document.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use anyhow::Result;
use clap::{Args, ValueEnum};
use spherecut_agent::still::{
    self, DecodedPair, Failure, PairOptions, PairUnopened, Still, StillPair, about, failure,
    number, seconds,
};
use spherecut_cli::contract::{
    self, Envelope, Exit, FrameResult, FrameShown, FrameStabilize, GeometryInfo, LensFrame,
    SequenceFrame, Size, StitchInfo, ViewInfo, Warning, codes,
};
use spherecut_core::cancel::StopSource;
use spherecut_core::fs::{TempFile, follow_links, replaceable};
use spherecut_core::project::file;
use spherecut_core::project::{
    ClipId, DualFisheye, Media, MediaId, MediaVideo, Output, Range, Stabilize, StabilizeMode,
};
use spherecut_core::video::VideoPlanes;
use spherecut_core::{FrameRate, FrameTime, Rounding, Time, TimeSpec};
use spherecut_export::plan::{FramePlan, SequencePlan, Shot as PlanShot};
use spherecut_media::Source;
use spherecut_media::backend::SeekMode;
use spherecut_media::camera::status_word;
use spherecut_media::detect::Layout;
use spherecut_media::motion::{self, MotionError, Stabilizer};
use spherecut_media::probe::{ProbeReport, codes as probe_codes};
use spherecut_render::caps::CapsSpec;
use spherecut_render::output::{frame_views, view_at};
use spherecut_render::project::OutKind;
use spherecut_render::reference::{RigDebug, RigOptions};
use spherecut_render::{AdapterChoice, Depth, Filter, Gpu, Image, Pixels, ViewParams};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::perspective::{Lens, Projection};
use spherecut_sphere::rig::{
    Binding, CanvasMap, Generation, Geometry, QuarterTurn, Status, TranslationConv, Tune, TurnAxis,
};

use crate::{emit, interrupt, print_json, render, to_stderr};

/// How often the main thread looks for a Ctrl+C while the worker works.
const POLL: Duration = Duration::from_millis(10);

/// The smallest and largest side of the picture `--size` asks for.
const SIDES: std::ops::RangeInclusive<u32> = 16..=16384;

#[derive(Args, Debug, Clone)]
pub struct FrameArgs {
    /// The video: a stitched equirect, tagged with spherical metadata or
    /// treated as one with --equirect, or a camera's pair of lenses (an
    /// Insta360 file), stitched on the GPU, or on the CPU with --reference.
    /// Not with --project.
    #[arg(required_unless_present = "project")]
    pub file: Option<PathBuf>,
    /// A project file: render its sequence's frame at --time or --frame,
    /// in sequence time, as `spherecut render` renders it: the sequence's
    /// output size, its keyed view and its motion blur, with the export's
    /// filter. The view, --size, --filter and --stream flags are the
    /// project's then.
    #[arg(
        long,
        value_name = "PROJECT",
        conflicts_with_all = [
            "file", "yaw", "pitch", "roll", "fov", "projection", "morph_to", "morph", "size",
            "filter", "equirect", "stream", "reference", "lens", "seam", "geometry",
            "stitch_distance", "stabilize", "smoothing", "heading_offset", "lock_at",
            "sync_offset",
        ],
    )]
    pub project: Option<PathBuf>,
    /// The PNG to write. Something already there is refused unless
    /// --overwrite is given.
    #[arg(short, long, value_name = "OUT.png")]
    pub output: PathBuf,
    /// When, in clip time from the first frame (with --project, in
    /// sequence time from its start): 12, 12.5, 1:02.5, 01:02:03.250,
    /// 30000/1001, or a frame number such as 370f [default: 0]
    // Hyphens too, so that a negative time gets its own message.
    #[arg(long, value_name = "T", value_parser = time_spec, conflicts_with = "frame", allow_hyphen_values = true)]
    pub time: Option<TimeSpec>,
    /// Frame N, counting the first frame shown as 0 (the same as --time Nf);
    /// with --project, the sequence's frame N at its rate.
    #[arg(long, value_name = "N", value_parser = frame_number, allow_negative_numbers = true)]
    pub frame: Option<u64>,
    /// Degrees to the right.
    #[arg(long, value_name = "DEG", default_value_t = 0.0, value_parser = angle, allow_negative_numbers = true)]
    pub yaw: f64,
    /// Degrees up.
    #[arg(long, value_name = "DEG", default_value_t = 0.0, value_parser = angle, allow_negative_numbers = true)]
    pub pitch: f64,
    /// Degrees clockwise, as seen from behind the camera.
    #[arg(long, value_name = "DEG", default_value_t = 0.0, value_parser = angle, allow_negative_numbers = true)]
    pub roll: f64,
    /// The horizontal field of view in degrees: at most 170 rectilinear,
    /// 360 fisheye and 340 stereographic [default: 100]. Not with
    /// --projection equirect, which is the whole sphere.
    #[arg(long, value_name = "DEG", value_parser = angle, allow_negative_numbers = true)]
    pub fov: Option<f64>,
    /// The virtual camera's projection; equirect is the whole sphere,
    /// turned by --yaw, --pitch and --roll, drawn at --size (2:1, such as
    /// 2048x1024, for a standard equirect).
    #[arg(long, value_enum, default_value_t = ProjectionArg::Rectilinear)]
    pub projection: ProjectionArg,
    /// A projection to morph towards, by --morph.
    #[arg(long, value_enum, value_name = "PROJECTION", requires = "morph")]
    pub morph_to: Option<ProjectionArg>,
    /// How far towards --morph-to: 0 is --projection, 1 is --morph-to.
    #[arg(long, value_name = "0..1", value_parser = unit, requires = "morph_to")]
    pub morph: Option<f64>,
    /// The picture's width and height, each 16 to 16384 and within the
    /// GPU's limit.
    #[arg(long, value_name = "WxH", default_value = "1920x1080", value_parser = size)]
    pub size: (u32, u32),
    /// Bits per channel of the PNG.
    #[arg(long, value_enum, default_value_t = DepthArg::Eight)]
    pub depth: DepthArg,
    /// iso is the same on every driver; aniso is sharper where the view
    /// squeezes the source, and the driver's own.
    #[arg(long, value_enum, default_value_t = FilterArg::Iso)]
    pub filter: FilterArg,
    /// auto tries VA-API on the GPU's render node and falls back to
    /// software; vaapi and vulkan fail instead (exit 3). A camera's pair
    /// decodes each lens so, stitched on the GPU or with --reference, as
    /// --lens does its one.
    #[arg(long, value_enum, default_value_t = DecoderArg::Auto)]
    pub decoder: DecoderArg,
    /// The DRM render node to decode on [default: the rendering GPU's,
    /// else /dev/dri/renderD128].
    #[arg(long, value_name = "PATH")]
    pub render_node: Option<PathBuf>,
    /// The Vulkan adapter to render on: auto (a GPU, else lavapipe), cpu
    /// (lavapipe), or part of an adapter's name or its PCI bus id
    /// [default: $SPHERECUT_ADAPTER, else auto].
    #[arg(long, value_name = "auto|cpu|NAME", conflicts_with = "reference")]
    pub adapter: Option<String>,
    /// Treat the file as a stitched equirect whatever its metadata says.
    #[arg(long)]
    pub equirect: bool,
    /// The video stream, by FFmpeg's index [default: the first].
    #[arg(long, value_name = "N")]
    pub stream: Option<usize>,
    /// Render with the CPU reference (f64, slow) instead of the GPU, a
    /// camera's pair of lenses (an Insta360 file) stitched so too.
    #[arg(long)]
    pub reference: bool,
    /// A camera's pair: lens N alone (0 or 1, by probe's lenses.tracks),
    /// raw, as its track codes it, with no stitch and no calibration;
    /// the view flags go unused.
    #[arg(
        long,
        value_name = "N",
        value_parser = clap::value_parser!(u8).range(0..=1),
        conflicts_with_all = ["seam", "geometry", "stitch_distance", "equirect", "stream"],
    )]
    pub lens: Option<u8>,
    /// A camera's pair's seam, through the view, on the GPU or with
    /// --reference: weights paints calibration block 0's weight red and
    /// block 1's blue; difference paints |lens 0 − lens 1| × 8 in linear
    /// light where both see, black elsewhere, clipped at 1 in the PNG.
    #[arg(long, value_enum, conflicts_with_all = ["equirect", "stream"])]
    pub seam: Option<SeamArg>,
    /// A camera's pair's geometry, key by key over the built-in table's
    /// entry for the camera: binding=direct|reversed, canvas=a|b|c,
    /// turn=y|x, tz=as-stored|camera-centre,
    /// upright=zero|plus90|minus90|half, generation=v3|v6. file=PATH
    /// takes the whole geometry from a JSON file in the entry's place,
    /// as rig-fit --json writes it, with the other keys over it. Its
    /// status is then user.
    #[arg(
        long,
        value_name = "K=V,...",
        value_parser = geometry_edits,
        conflicts_with_all = ["equirect", "stream"],
    )]
    pub geometry: Option<GeometryEdits>,
    /// How far away a camera's pair's lenses are stitched to meet: metres,
    /// 0.3 or more, such as 2m, or inf [default: 2m].
    #[arg(
        long,
        value_name = "Nm|inf",
        value_parser = distance,
        allow_hyphen_values = true,
        conflicts_with_all = ["equirect", "stream"],
    )]
    pub stitch_distance: Option<Distance>,
    /// Stabilise a camera's pair by its own IMU: lock keeps the world
    /// still (level, the heading at --lock-at), follow levels the horizon
    /// and smooths the heading, free smooths the whole turn; off draws
    /// the frame as the lenses saw it [default: off]. A file with no IMU
    /// Spherecut can use is refused (no_imu). Not with --project, whose
    /// media's own block is used; lock, follow and free not with
    /// --equirect, --stream or --lens, and off with none of the four
    /// flags below.
    #[arg(long, value_enum, value_name = "MODE")]
    pub stabilize: Option<StabilizeArg>,
    /// How long follow and free smooth the camera's turns over, seconds, 0
    /// to 10 [default: 1].
    #[arg(long, value_name = "SECONDS", value_parser = smoothing, requires = "stabilize")]
    pub smoothing: Option<f64>,
    /// Degrees to turn the stabilised picture to the right about its own
    /// up, -180 to 180 [default: 0].
    #[arg(
        long,
        value_name = "DEG",
        value_parser = heading_offset,
        allow_negative_numbers = true,
        requires = "stabilize"
    )]
    pub heading_offset: Option<f64>,
    /// Lock's heading is the camera's at this clip time, as --time takes
    /// it, from 0 to the file's end [default: 0, the first frame].
    #[arg(
        long,
        value_name = "T",
        value_parser = time_spec,
        allow_hyphen_values = true,
        requires = "stabilize"
    )]
    pub lock_at: Option<TimeSpec>,
    /// Milliseconds added to the file's frame clock to place its frames
    /// on the IMU's, as Sync measures it, at most an hour either way
    /// [default: 0].
    #[arg(
        long,
        value_name = "MS",
        value_parser = sync_offset,
        allow_negative_numbers = true,
        requires = "stabilize"
    )]
    pub sync_offset: Option<f64>,
    /// Keep the frame on the device, with no copy through the CPU (slice
    /// 5b): VA-API exports it as DMA-BUFs and the GPU imports them, or,
    /// with `--decoder vulkan`, Vulkan Video decodes on the renderer's own
    /// device and the frame is copied out on the GPU; a camera's pair
    /// keeps both lenses so. Fails (exit 3) when the device, its driver
    /// or the decoder can't.
    #[arg(long, conflicts_with = "reference")]
    pub zero_copy: bool,
    /// Replace what is at the output, if it is a regular file.
    #[arg(long)]
    pub overwrite: bool,
    /// Print one JSON document instead of text (docs/cli-json.md).
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ProjectionArg {
    Rectilinear,
    Fisheye,
    Stereographic,
    /// The whole sphere, through the turn alone: --projection only, never
    /// --morph-to.
    Equirect,
}

impl ProjectionArg {
    /// The lens's projection; `None` for equirect, which is no lens.
    fn projection(self) -> Option<Projection> {
        match self {
            ProjectionArg::Rectilinear => Some(Projection::Rectilinear),
            ProjectionArg::Fisheye => Some(Projection::Fisheye),
            ProjectionArg::Stereographic => Some(Projection::Stereographic),
            ProjectionArg::Equirect => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            ProjectionArg::Rectilinear => "rectilinear",
            ProjectionArg::Fisheye => "fisheye",
            ProjectionArg::Stereographic => "stereographic",
            ProjectionArg::Equirect => "equirect",
        }
    }

    /// The widest `--fov`, in degrees; `None` for equirect, which takes
    /// none.
    fn max_fov(self) -> Option<f64> {
        self.projection().map(|p| p.max_hfov().to_degrees().round())
    }
}

/// What `--seam` paints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SeamArg {
    /// Each calibration block's weight: block 0's red, block 1's blue.
    Weights,
    /// How far the two lenses disagree where both see.
    Difference,
}

/// `--stitch-distance`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Distance {
    Metres(f64),
    Infinite,
}

impl Distance {
    /// The stitch's q, in 1/m: 1/D, and 0 at infinity.
    fn q_per_m(self) -> f64 {
        match self {
            Distance::Metres(m) => 1.0 / m,
            Distance::Infinite => 0.0,
        }
    }
}

/// `--geometry`'s keys, each over the table's entry where given.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeometryEdits {
    /// The flag's value, as given, for the evidence.
    given: String,
    /// `file=`'s geometry, which the other keys change in the entry's
    /// place.
    file: Option<Box<Geometry>>,
    binding: Option<Binding>,
    canvas: Option<CanvasMap>,
    turn: Option<TurnAxis>,
    tz: Option<TranslationConv>,
    upright: Option<QuarterTurn>,
    generation: Option<Generation>,
}

impl GeometryEdits {
    /// `entry`, or `file=`'s geometry in its place, with each key given
    /// changed, its status `user` and its evidence saying so: the flag
    /// as given, and the evidence of the geometry the keys went over,
    /// which is the file's own where there is a file, since the entry's
    /// is then of a geometry nothing was rendered under.
    fn apply(&self, entry: &Geometry) -> Geometry {
        let mut g = match &self.file {
            Some(file) => Geometry::clone(file),
            None => entry.clone(),
        };
        if let Some(v) = self.binding {
            g.binding = v;
        }
        if let Some(v) = self.canvas {
            g.canvas = v;
        }
        if let Some(v) = self.turn {
            g.turn = v;
        }
        if let Some(v) = self.tz {
            g.tz = v;
        }
        if let Some(v) = self.upright {
            g.upright = v;
        }
        if let Some(v) = self.generation {
            g.generation = v;
        }
        g.status = Status::User;
        g.evidence = match &self.file {
            Some(file) => format!(
                "--geometry {}: the file's geometry ({}) in place of the table's entry",
                self.given, file.evidence
            ),
            None => format!(
                "--geometry {} over the table's entry ({})",
                self.given, entry.evidence
            ),
        };
        g
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DepthArg {
    #[value(name = "8")]
    Eight,
    #[value(name = "16")]
    Sixteen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FilterArg {
    Iso,
    Aniso,
}

impl FilterArg {
    /// The filter as the JSON result names it.
    fn word(self) -> &'static str {
        match self {
            FilterArg::Iso => "iso",
            FilterArg::Aniso => "aniso",
        }
    }
}

impl From<FilterArg> for Filter {
    fn from(f: FilterArg) -> Filter {
        match f {
            FilterArg::Iso => Filter::Isotropic,
            FilterArg::Aniso => Filter::Anisotropic,
        }
    }
}

/// `--stabilize`'s modes, the project block's (m4-plan 7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StabilizeArg {
    Off,
    Lock,
    Follow,
    Free,
}

impl From<StabilizeArg> for StabilizeMode {
    fn from(m: StabilizeArg) -> StabilizeMode {
        match m {
            StabilizeArg::Off => StabilizeMode::Off,
            StabilizeArg::Lock => StabilizeMode::Lock,
            StabilizeArg::Follow => StabilizeMode::Follow,
            StabilizeArg::Free => StabilizeMode::Free,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DecoderArg {
    Auto,
    Software,
    Vaapi,
    Vulkan,
}

fn time_spec(s: &str) -> Result<TimeSpec, String> {
    s.parse()
        .map_err(|e: spherecut_core::TimeSpecError| e.to_string())
}

fn frame_number(s: &str) -> Result<u64, String> {
    match s.parse::<u64>() {
        Ok(n) => Ok(n),
        Err(_)
            if s.strip_prefix('-')
                .is_some_and(|n| n.parse::<u64>().is_ok()) =>
        {
            Err("a frame number can't be negative: the first frame is 0".into())
        }
        Err(_) => Err("expected a frame number, counting the first frame as 0".into()),
    }
}

fn angle(s: &str) -> Result<f64, String> {
    match s.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(v),
        _ => Err("expected a number of degrees".into()),
    }
}

fn unit(s: &str) -> Result<f64, String> {
    match s.parse::<f64>() {
        Ok(v) if (0.0..=1.0).contains(&v) => Ok(v),
        _ => Err("expected a number from 0 to 1".into()),
    }
}

/// `--smoothing`: the block's `smoothing_s`, 0 to 10 seconds.
fn smoothing(s: &str) -> Result<f64, String> {
    match s.parse::<f64>() {
        Ok(v) if (0.0..=10.0).contains(&v) => Ok(v),
        _ => Err("expected seconds from 0 to 10".into()),
    }
}

/// `--heading-offset`: the block's `heading_offset_deg`, −180 to 180.
fn heading_offset(s: &str) -> Result<f64, String> {
    match s.parse::<f64>() {
        Ok(v) if (-180.0..=180.0).contains(&v) => Ok(v),
        _ => Err("expected degrees from -180 to 180".into()),
    }
}

/// The largest `--sync-offset` either way: an hour, the block's bound.
const SYNC_OFFSET_MS: f64 = 3_600_000.0;

/// `--sync-offset`: the block's `sync_offset_ms`, at most an hour
/// either way.
fn sync_offset(s: &str) -> Result<f64, String> {
    match s.parse::<f64>() {
        Ok(v) if (-SYNC_OFFSET_MS..=SYNC_OFFSET_MS).contains(&v) => Ok(v),
        _ => Err("expected milliseconds, at most 3600000 (an hour) either way".into()),
    }
}

fn size(s: &str) -> Result<(u32, u32), String> {
    let syntax = || "expected a width and a height, such as 1920x1080".to_string();
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(syntax)?;
    let side = |v: &str| v.parse::<u32>().map_err(|_| syntax());
    let (w, h) = (side(w)?, side(h)?);
    if !SIDES.contains(&w) || !SIDES.contains(&h) {
        return Err(format!(
            "each side is {} to {} pixels",
            SIDES.start(),
            SIDES.end()
        ));
    }
    Ok((w, h))
}

/// The nearest `--stitch-distance`, in metres: plan 11.2's bound on q,
/// 1/D at most 3.34.
const NEAREST_M: f64 = 0.3;

/// The field of view without `--fov`, in degrees.
const DEFAULT_FOV: f64 = 100.0;

fn distance(s: &str) -> Result<Distance, String> {
    if s == "inf" {
        return Ok(Distance::Infinite);
    }
    let metres = s
        .strip_suffix('m')
        .and_then(|n| n.parse::<f64>().ok())
        .filter(|n| n.is_finite());
    match metres {
        Some(m) if m >= NEAREST_M => Ok(Distance::Metres(m)),
        Some(_) => Err(format!(
            "{s} is nearer than the stitch reaches: give {NEAREST_M}m or more, or inf"
        )),
        None => Err(format!("expected metres such as 2m, or inf, not {s}")),
    }
}

/// The most of `--geometry file=`'s file that is read: no geometry, and
/// no report of `rig-fit`'s, is as large.
const MAX_GEOMETRY_FILE: u64 = 16 << 20;

/// `--geometry file=`'s geometry: the file's JSON as a [`Geometry`], or
/// the `entry.geometry` of what `rig-fit --json` writes. The Euler
/// convention, the V6 reading and fitted extrinsics have no key of
/// their own (D64): the fit chooses among them, and this takes what it
/// wrote.
fn geometry_file(path: &str) -> Result<Geometry, String> {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_GEOMETRY_FILE + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().map_err(|e| format!("file={path}: the file can't be read: {e}"))?;
    if bytes.len() as u64 > MAX_GEOMETRY_FILE {
        return Err(format!(
            "file={path}: the file is larger than 16 MiB, which no geometry is"
        ));
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("file={path}: the file isn't JSON: {e}"))?;
    let geometry = match value.get("entry").and_then(|entry| entry.get("geometry")) {
        Some(geometry) => geometry.clone(),
        None => value,
    };
    serde_json::from_value(geometry).map_err(|e| {
        format!(
            "file={path}: the file holds no geometry, neither as its whole JSON nor as rig-fit \
             --json's entry: {e}"
        )
    })
}

/// `--geometry`'s value: `key=value` pairs, comma-separated, each key
/// once. A key or value Spherecut doesn't know is named in the error,
/// with the ones it does. `file=`'s file is read here, so one that
/// can't be read, or holds no geometry, is a usage error too; its path
/// can hold no comma.
fn geometry_edits(s: &str) -> Result<GeometryEdits, String> {
    fn pick<T: Copy>(key: &str, value: &str, values: &[(&str, T)]) -> Result<T, String> {
        values
            .iter()
            .find(|(name, _)| *name == value)
            .map(|(_, v)| *v)
            .ok_or_else(|| {
                let names: Vec<&str> = values.iter().map(|(name, _)| *name).collect();
                format!("{key}={value}: {key} is one of {}", names.join(", "))
            })
    }
    fn once<T>(slot: &mut Option<T>, key: &str, v: T) -> Result<(), String> {
        if slot.replace(v).is_some() {
            return Err(format!("{key} is given twice"));
        }
        Ok(())
    }
    const KEYS: &str = "binding, canvas, turn, tz, upright, generation and file";
    let mut e = GeometryEdits {
        given: s.to_string(),
        ..GeometryEdits::default()
    };
    for pair in s.split(',') {
        let Some((key, value)) = pair.split_once('=') else {
            return Err(format!(
                "{pair}: expected key=value, such as binding=direct"
            ));
        };
        match key {
            "binding" => {
                let v = pick(
                    key,
                    value,
                    &[("direct", Binding::Direct), ("reversed", Binding::Reversed)],
                )?;
                once(&mut e.binding, key, v)?;
            }
            "canvas" => {
                let v = pick(
                    key,
                    value,
                    &[
                        ("a", CanvasMap::A),
                        ("b", CanvasMap::B),
                        ("c", CanvasMap::C),
                    ],
                )?;
                once(&mut e.canvas, key, v)?;
            }
            "turn" => {
                let v = pick(key, value, &[("y", TurnAxis::Y), ("x", TurnAxis::X)])?;
                once(&mut e.turn, key, v)?;
            }
            "tz" => {
                let v = pick(
                    key,
                    value,
                    &[
                        ("as-stored", TranslationConv::AsStored),
                        ("camera-centre", TranslationConv::CameraCentre),
                    ],
                )?;
                once(&mut e.tz, key, v)?;
            }
            "upright" => {
                let v = pick(
                    key,
                    value,
                    &[
                        ("zero", QuarterTurn::Zero),
                        ("plus90", QuarterTurn::Plus90),
                        ("minus90", QuarterTurn::Minus90),
                        ("half", QuarterTurn::Half),
                    ],
                )?;
                once(&mut e.upright, key, v)?;
            }
            "generation" => {
                let v = pick(
                    key,
                    value,
                    &[("v3", Generation::V3), ("v6", Generation::V6)],
                )?;
                once(&mut e.generation, key, v)?;
            }
            "file" => {
                let v = Box::new(geometry_file(value)?);
                once(&mut e.file, key, v)?;
            }
            other => {
                return Err(format!("no key {other}: the keys are {KEYS}"));
            }
        }
    }
    Ok(e)
}

impl FrameArgs {
    /// What clap can't check alone: the field of view the projection
    /// allows, and the filter the CPU reference has. The message is a
    /// usage error's.
    pub fn check(&self) -> Result<(), String> {
        if self.morph_to == Some(ProjectionArg::Equirect) {
            return Err(
                "--morph-to equirect: a lens morphs to rectilinear, fisheye or stereographic; \
                 --projection equirect is the whole sphere"
                    .into(),
            );
        }
        match self.projection.max_fov() {
            None => {
                if let Some(fov) = self.fov {
                    return Err(format!(
                        "--fov {}: --projection equirect is the whole sphere, and takes no --fov",
                        number(fov)
                    ));
                }
                if self.morph_to.is_some() {
                    return Err(
                        "--morph: --projection equirect is the whole sphere, and morphs to \
                         nothing"
                            .into(),
                    );
                }
            }
            Some(max) => {
                let fov = self.fov();
                if fov <= 0.0 || fov > max {
                    return Err(format!(
                        "--fov {}: {} takes more than 0 and at most {max} degrees",
                        number(fov),
                        self.projection.name()
                    ));
                }
            }
        }
        if self.reference && self.filter == FilterArg::Aniso {
            return Err("--reference renders with --filter iso only".into());
        }
        if self.zero_copy && self.decoder == DecoderArg::Software {
            return Err(
                "--zero-copy decodes on the GPU: give --decoder auto, vaapi or vulkan with it"
                    .into(),
            );
        }
        self.check_stabilize()
    }

    /// `--stabilize`'s flags by its value, which clap's `requires` and
    /// conflicts can't see: off takes no tuning flag (it would be
    /// ignored), and the other modes, which turn a camera's pair through
    /// its view, take no `--equirect`, `--stream` or `--lens`; off takes
    /// them, as it asks for nothing.
    fn check_stabilize(&self) -> Result<(), String> {
        let given = |flags: &[(&'static str, bool)]| {
            flags
                .iter()
                .find(|(_, given)| *given)
                .map(|(flag, _)| *flag)
        };
        match self.stabilize {
            None => Ok(()),
            Some(StabilizeArg::Off) => match given(&[
                ("--smoothing", self.smoothing.is_some()),
                ("--heading-offset", self.heading_offset.is_some()),
                ("--lock-at", self.lock_at.is_some()),
                ("--sync-offset", self.sync_offset.is_some()),
            ]) {
                Some(flag) => Err(format!(
                    "{flag}: --stabilize off stabilises nothing; give lock, follow or free with it"
                )),
                None => Ok(()),
            },
            Some(mode) => match given(&[
                ("--equirect", self.equirect),
                ("--stream", self.stream.is_some()),
                ("--lens", self.lens.is_some()),
            ]) {
                Some(flag) => Err(format!(
                    "--stabilize {} turns a camera's pair through its view, and takes no {flag}",
                    mode.to_possible_value()
                        .map_or_else(String::new, |v| v.get_name().to_owned())
                )),
                None => Ok(()),
            },
        }
    }

    /// What `--time` or `--frame` asks for.
    fn when(&self) -> TimeSpec {
        match (self.frame, self.time) {
            (Some(n), _) => TimeSpec::Frame(n),
            (None, Some(t)) => t,
            (None, None) => TimeSpec::default(),
        }
    }

    /// `--fov`, or its default.
    fn fov(&self) -> f64 {
        self.fov.unwrap_or(DEFAULT_FOV)
    }

    /// The virtual camera's lens; `None` for `--projection equirect`.
    fn lens(&self) -> Option<Lens> {
        let from = self.projection.projection()?;
        Some(Lens {
            from,
            to: self
                .morph_to
                .and_then(ProjectionArg::projection)
                .unwrap_or(from),
            morph: self.morph.unwrap_or(0.0),
            hfov: self.fov().to_radians(),
        })
    }

    /// The view: the turn through the lens, or with `--projection
    /// equirect` the whole sphere through the turn.
    fn view(&self) -> ViewParams {
        let turn = Ypr::from_degrees(self.yaw, self.pitch, self.roll).to_quat();
        match self.lens() {
            Some(lens) => ViewParams::new(turn, lens),
            None => ViewParams::equirect(turn),
        }
    }

    fn view_info(&self) -> ViewInfo {
        match self.projection {
            ProjectionArg::Equirect => ViewInfo {
                yaw: self.yaw,
                pitch: self.pitch,
                roll: self.roll,
                fov: 360.0,
                projection: self.projection.name(),
                morph_to: None,
                morph: 0.0,
            },
            _ => ViewInfo {
                yaw: self.yaw,
                pitch: self.pitch,
                roll: self.roll,
                fov: self.fov(),
                projection: self.projection.name(),
                morph_to: self.morph_to.map(ProjectionArg::name),
                morph: self.morph.unwrap_or(0.0),
            },
        }
    }

    /// The first flag given that only a camera's pair takes.
    fn pair_flag(&self) -> Option<&'static str> {
        [
            (self.lens.is_some(), "--lens"),
            (self.seam.is_some(), "--seam"),
            (self.geometry.is_some(), "--geometry"),
            (self.stitch_distance.is_some(), "--stitch-distance"),
        ]
        .into_iter()
        .find_map(|(given, flag)| given.then_some(flag))
    }

    /// The distance the stitch reports, in metres: null for `inf`.
    fn distance_m(&self) -> Option<f64> {
        match self.stitch_distance {
            Some(Distance::Metres(m)) => Some(m),
            Some(Distance::Infinite) => None,
            None => Some(1.0 / Tune::default().q_per_m),
        }
    }

    /// Whether `--stabilize` asks for a mode other than off.
    fn stabilizes(&self) -> bool {
        self.stabilize.is_some_and(|m| m != StabilizeArg::Off)
    }

    /// The block `--stabilize` and its flags make for a file whose lens 0
    /// runs at `rate` for `duration`, checked as a project's is
    /// (`Stabilize::problems`): `--lock-at` past the file's end is a usage
    /// error. `None` without `--stabilize` or at off.
    fn stabilize_block(
        &self,
        rate: Option<FrameRate>,
        duration: Time,
    ) -> Result<Option<Stabilize>, Failure> {
        let Some(mode) = self.stabilize.filter(|m| *m != StabilizeArg::Off) else {
            return Ok(None);
        };
        let reference = match self.lock_at {
            None => Time::ZERO,
            Some(TimeSpec::Time(t)) => t,
            Some(TimeSpec::Frame(n)) => {
                let rate = rate.ok_or_else(|| {
                    failure(
                        codes::USAGE,
                        format!("--lock-at {n}f: the file's frame rate isn't known; give a time"),
                    )
                })?;
                FrameTime::at(rate, n)
                    .map_err(|e| failure(codes::USAGE, format!("--lock-at {n}f: {e}")))?
                    .time
            }
        };
        if reference < Time::ZERO || reference > duration {
            return Err(failure(
                codes::USAGE,
                format!(
                    "--lock-at {} s: Lock's reference is a time from 0 to the file's end at {} s",
                    seconds(reference),
                    seconds(duration)
                ),
            ));
        }
        let defaults = Stabilize::default();
        let block = Stabilize {
            mode: mode.into(),
            smoothing_s: self.smoothing.unwrap_or(defaults.smoothing_s),
            heading_offset_deg: self.heading_offset.unwrap_or(defaults.heading_offset_deg),
            max_correction_deg: None,
            reference_s: reference.to_secs_f64(),
            sync_offset_ms: self.sync_offset.unwrap_or(defaults.sync_offset_ms),
        };
        // The flags' parsers hold each bound; this is the project's own
        // check, which `Stabilizer::new` asks for.
        if let Some(p) = block.problems(MediaId::NEW, true, duration) {
            return Err(failure(codes::USAGE, format!("--stabilize: {}", p.message)));
        }
        Ok(Some(block))
    }

    fn depth(&self) -> Depth {
        match self.depth {
            DepthArg::Eight => Depth::Eight,
            DepthArg::Sixteen => Depth::Sixteen,
        }
    }

    fn adapter(&self) -> AdapterChoice {
        match &self.adapter {
            Some(a) => AdapterChoice::parse(a),
            None => AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto),
        }
    }

    /// What the flags render: the file, through their view.
    fn shot(&self) -> Result<Shot, Failure> {
        let Some(file) = self.file.clone() else {
            return Err(failure(codes::USAGE, "give a FILE, or --project"));
        };
        Ok(Shot {
            file,
            opts: self.still_options(),
            when: self.when(),
            size: self.size,
            views: vec![self.view()],
            view: Some(self.view_info()),
            filter: Some(self.filter),
            requested: None,
            sequence: None,
            media: None,
            asked: None,
            gap: false,
            stab: None,
            caps: None,
        })
    }

    fn still_options(&self) -> still::Options {
        still::Options {
            decoder: match self.decoder {
                DecoderArg::Auto => still::Decoder::Auto,
                DecoderArg::Software => still::Decoder::Software,
                DecoderArg::Vaapi => still::Decoder::Vaapi,
                DecoderArg::Vulkan => still::Decoder::Vulkan,
            },
            render_node: self.render_node.clone(),
            equirect: self.equirect,
            stream: self.stream,
            zero_copy: self.zero_copy,
        }
    }
}

/// What a run renders: the flags' view of the file, or with `--project`
/// the sequence's frame.
struct Shot {
    file: PathBuf,
    opts: still::Options,
    /// What the seek goes to.
    when: TimeSpec,
    size: (u32, u32),
    /// One, or a frame's over the shutter for motion blur; none for a
    /// gap.
    views: Vec<ViewParams>,
    /// `None` for a gap.
    view: Option<ViewInfo>,
    /// The filter asked for; `None` is the export's, anisotropic where
    /// the GPU filters so (D49).
    filter: Option<FilterArg>,
    /// What `--time` or `--frame` asked for, when the seek's time is
    /// another: the sequence's time, not the source's.
    requested: Option<FrameTime>,
    sequence: Option<SequenceFrame>,
    /// With `--project`, the clip's media, whose source says how its file
    /// renders.
    media: Option<Media>,
    /// With `--project`, what a camera's pair's end is checked against:
    /// its frames end where the pair ends, which only its opened lenses
    /// tell (`Run::run_project_pair`).
    asked: Option<Asked>,
    /// With `--project`, a frame in a gap of the sequence, where no clip
    /// shows: black, as the export's (m5-plan 4), with no file read.
    gap: bool,
    /// The stabilisation the frame is turned by (M4.8, design 4.3): with
    /// `--project` the media's block, `None` at Off or where it can't be
    /// applied; `--stabilize`'s is read once the pair opens
    /// ([`Job::file_stab`]).
    stab: Option<Arc<Stabilizer>>,
    /// With `--project`, the clip's media's caps, their PNGs read on the
    /// run's thread by the media rule ([`render::patches`]); `None` for a
    /// media with none, and for a file (M3.20).
    caps: Option<Arc<CapsSpec>>,
}

/// What `frame --project` checks a camera's pair's end against.
#[derive(Debug, Clone, Copy)]
enum Asked {
    /// One clip at the sequence's start: its trim, the sequence's rate and
    /// what `--time` or `--frame` asked for, as M3 refused it.
    Trim(Range, FrameRate, TimeSpec),
    /// A clip of a longer sequence, and the clip time its frame shows.
    Clip(ClipId, Time),
}

/// Step 4 with `--project`: the project at `path`, and the sequence's
/// frame at `when` (m5-plan 4): in a gap, black; else the clip it shows,
/// whose media is loaded as `render` loads it, and the source frame
/// there, at the output's size, through the views the export renders it
/// through ([`frame_views`]), so that the PNG is the export's frame
/// before its encode.
fn project_shot(
    args: &FrameArgs,
    path: &Path,
    warnings: &mut Vec<Warning>,
) -> Result<Shot, Failure> {
    let mut project = file::load(path).map_err(|e| render::project_error(path, &e))?;
    let single = project.single_clip("rendering").is_ok();
    let sequence = project.the_sequence();
    let plan = SequencePlan::new(sequence, None, &|_| None)
        .map_err(|e| failure(codes::INVALID_PROJECT, e.to_string()))?;
    let (n, requested) = sequence_frame(plan.rate(), plan.count(), plan.span().end, args.when())?;
    // Every frame of the plan has a time that fits.
    let fits = |e| failure(codes::INTERNAL, format!("frame {n}'s time: {e}"));
    let shown = plan.sequence_time(n).map_err(fits)?;
    let output = match sequence.output {
        Output::Flat { .. } => "flat",
        Output::Equirect { .. } => "equirect",
    };
    let frame = |views: usize, capped: bool| SequenceFrame {
        project: path.to_string_lossy().into_owned(),
        frame: FrameTime {
            time: shown,
            frame: Some(n),
        },
        output,
        views,
        capped,
    };
    let (clip, id, at) = match (plan.shot(n), plan.source_time(n).map_err(fits)?) {
        (Some(PlanShot::Clip { clip, media, .. }), Some(at)) => (clip, media, at),
        _ => {
            // No clip shows: black, at the output's size.
            return Ok(Shot {
                file: PathBuf::new(),
                opts: args.still_options(),
                when: TimeSpec::Time(shown),
                size: sequence.output.size(),
                views: Vec::new(),
                view: None,
                filter: None,
                requested: Some(requested),
                sequence: Some(frame(0, false)),
                media: None,
                asked: None,
                gap: true,
                stab: None,
                caps: None,
            });
        }
    };
    let status = file::media_status(&project);
    let named = (!single).then_some(clip);
    let id = render::media_of(&project, &status, id, named, "rendering", warnings)?.id;
    // The caps' patches on the run's thread, by the media rule: the run's
    // copy takes a changed PNG's present fingerprint.
    let caps = render::patches(&mut project, id, "rendering", warnings)?;
    let media = project
        .media_by_id(id)
        .ok_or_else(|| failure(codes::INTERNAL, "the clip's media went"))?;
    // The media's block, as the export applies it: what can't be applied
    // is a warning, and the frame is drawn as at Off.
    let applied = spherecut_export::stabilize::applied(media);
    if let Some(w) = applied.warning {
        tracing::warn!("{w}");
        warnings.push(Warning::new(codes::warnings::NOT_STABILIZED, w));
    }
    let sequence = project.the_sequence();
    let c = project
        .clip(clip)
        .ok_or_else(|| failure(codes::INTERNAL, "the clip went"))?;
    let t = at.to_secs_f64();
    let frame_s = sequence.rate.frame_duration().to_secs_f64();
    let (anim, targets) = (&c.view, project.targets());
    let views = frame_views(
        anim,
        targets,
        &sequence.output,
        t,
        frame_s,
        sequence.export.motion_blur,
    );
    // A clip held as an equirect is one, whatever its metadata says; a
    // camera's pair's lenses are the source's tracks.
    let opts = still::Options {
        stream: Some(media.video.stream as usize),
        equirect: matches!(media.source, spherecut_core::project::Source::Equirect {}),
        ..args.still_options()
    };
    Ok(Shot {
        file: media.path.clone(),
        opts,
        when: TimeSpec::Time(at),
        size: views.size,
        view: Some(shown_view(&view_at(anim, targets, &sequence.output, t))),
        filter: None,
        requested: Some(requested),
        sequence: Some(frame(views.views.len(), views.capped)),
        views: views.views,
        media: Some(media.clone()),
        asked: Some(if single {
            Asked::Trim(c.source, sequence.rate, args.when())
        } else {
            Asked::Clip(clip, at)
        }),
        gap: false,
        stab: applied.stab,
        caps,
    })
}

/// `asked` (`Shot::asked`) refused as [`sequence_frame`] refuses a frame
/// past the sequence's end, where a camera's pair ends at `end`, before
/// the trim: the export's frames of the pair end there
/// (`spherecut_export::plan::ended_at`, the M3.11 review's R6), so frame
/// --project's do too. A pair that ends at or before the trim's start
/// has no frame at all.
fn within_the_pair(asked: Asked, end: Option<Time>) -> Result<(), Failure> {
    let (trim, rate, when) = match asked {
        Asked::Trim(trim, rate, when) => (trim, rate, when),
        // A clip of a longer sequence: its frame is refused where the
        // pair has ended, which the export fills with what is under the
        // clip (the slice note's one difference).
        Asked::Clip(clip, at) => {
            return match end {
                Some(end) if end <= at => Err(failure(
                    codes::OUT_OF_RANGE,
                    format!(
                        "no frame: clip {clip}'s camera's pair ends at {} s, where its shorter \
                         lens ends, at or before this frame's {} s",
                        seconds(end),
                        seconds(at)
                    ),
                )),
                _ => Ok(()),
            };
        }
    };
    let ended = spherecut_export::plan::ended_at(trim, end);
    if ended == trim {
        return Ok(());
    }
    let length = ended
        .end
        .checked_sub(ended.start)
        .ok()
        .filter(|l| *l > Time::ZERO);
    let plan = length.and_then(|_| FramePlan::new(ended, rate).ok());
    match (plan, length) {
        (Some(plan), Some(length)) => {
            sequence_frame(plan.rate(), plan.count(), length, when).map(|_| ())
        }
        _ => Err(failure(
            codes::OUT_OF_RANGE,
            format!(
                "no frame: the camera's pair ends at {} s, where its shorter lens ends, at or \
                 before the clip's in-point",
                seconds(ended.end)
            ),
        )),
    }
}

/// The frame of a sequence's `count` frames at `rate` that `when`
/// names, and what was asked for, in sequence time: frame N at the
/// sequence's rate, or the frame on screen at a time, the last that
/// starts at or before it. `out_of_range` at or past `length`, where the
/// sequence ends.
fn sequence_frame(
    rate: FrameRate,
    count: u64,
    length: Time,
    when: TimeSpec,
) -> Result<(u64, FrameTime), Failure> {
    let out = |message: String| failure(codes::OUT_OF_RANGE, message);
    match when {
        TimeSpec::Frame(n) => {
            if n >= count {
                return Err(out(format!(
                    "no frame {n}: the sequence's frames are 0 to {}",
                    count - 1
                )));
            }
            let requested = FrameTime::at(rate, n).map_err(|e| out(format!("frame {n}: {e}")))?;
            Ok((n, requested))
        }
        TimeSpec::Time(t) => {
            let n = (t >= Time::ZERO && t < length)
                .then(|| rate.time_to_frame(t, Rounding::Floor).ok())
                .flatten()
                .and_then(|n| u64::try_from(n).ok())
                .filter(|&n| n < count);
            let Some(n) = n else {
                let last = i64::try_from(count - 1)
                    .ok()
                    .and_then(|n| rate.frame_to_time(n).ok())
                    .map_or_else(|| "?".into(), seconds);
                return Err(out(format!(
                    "no frame at {} s: the sequence runs from 0 to {} s (its last frame starts at \
                     {last} s)",
                    seconds(t),
                    seconds(length)
                )));
            };
            Ok((
                n,
                FrameTime {
                    time: t,
                    frame: None,
                },
            ))
        }
    }
}

/// The view a sequence's frame is rendered through, as `view` reports
/// it: the keyed camera of a flat output at the frame's time (its FOV
/// the output frame's), or the turn of an equirect one, whose picture
/// is the whole sphere (`projection` is then `equirect`, 360°).
fn shown_view(v: &ViewParams) -> ViewInfo {
    // Degrees to a millionth, so that a keyed 30° isn't 29.999999999999996.
    let deg = |r: f64| (r.to_degrees() * 1e6).round() / 1e6 + 0.0;
    let ypr = Ypr::from_quat(v.orientation);
    let (yaw, pitch, roll) = (deg(ypr.yaw), deg(ypr.pitch), deg(ypr.roll));
    match v.out {
        OutKind::Equirect => ViewInfo {
            yaw,
            pitch,
            roll,
            fov: 360.0,
            projection: "equirect",
            morph_to: None,
            morph: 0.0,
        },
        OutKind::Lens => {
            let morphs = v.lens.to != v.lens.from;
            ViewInfo {
                yaw,
                pitch,
                roll,
                fov: deg(v.lens.hfov),
                projection: lens_name(v.lens.from),
                morph_to: morphs.then(|| lens_name(v.lens.to)),
                morph: if morphs { v.lens.morph } else { 0.0 },
            }
        }
    }
}

fn lens_name(p: Projection) -> &'static str {
    match p {
        Projection::Rectilinear => "rectilinear",
        Projection::Fisheye => "fisheye",
        Projection::Stereographic => "stereographic",
    }
}

/// `views` turned by `stab`'s `S` at the decoded frame's own clip time
/// `t` (D109: `S⁻¹ · q`, every sub-view by the one `S`), and what frame
/// prints of it; as they are, and nothing printed, with none.
fn turned(
    stab: Option<&Arc<Stabilizer>>,
    views: &[ViewParams],
    t: Time,
) -> (Vec<ViewParams>, Option<FrameStabilize>) {
    match stab {
        None => (views.to_vec(), None),
        Some(stab) => {
            let clip = t.to_secs_f64();
            let s = stab.at_clip(clip);
            (
                views.iter().map(|v| v.turned(s)).collect(),
                Some(FrameStabilize::of(stab, clip, s)),
            )
        }
    }
}

/// `no_imu` (exit 1) for `--stabilize` on `path`, whose motion `e` says
/// why there is none Spherecut can use.
fn no_imu(path: &Path, e: &MotionError) -> Failure {
    about(
        failure(
            codes::NO_IMU,
            format!("--stabilize: {} can't be stabilised: {e}", path.display()),
        ),
        path,
    )
}

/// Run `spherecut frame`, and print its report.
pub fn run(args: FrameArgs) -> Result<Exit> {
    let json = args.json;
    let (warnings, outcome) = work(args);
    match outcome {
        Ok(done) => {
            if json {
                let envelope =
                    Envelope::new(contract::FRAME, Some(done.result), None).with_warnings(warnings);
                print_json(&envelope, Exit::Ok)
            } else {
                emit(&format!("{}\n", done.line))?;
                Ok(Exit::Ok)
            }
        }
        Err(e) => {
            let exit = contract::frame_exit(e.code);
            if json {
                let envelope = Envelope::<FrameResult>::new(contract::FRAME, None, Some(e))
                    .with_warnings(warnings);
                print_json(&envelope, exit)
            } else {
                to_stderr(&format!(
                    "error: {}\n{}",
                    e.message,
                    spherecut_media::probe::ffmpeg_lines(&e.ffmpeg_log)
                ));
                Ok(exit)
            }
        }
    }
}

/// What a run that wrote its frame reports.
struct Done {
    result: FrameResult,
    /// The line for people.
    line: String,
}

/// Steps 2 and 3, and the worker for the rest: the warnings, and what the
/// run came to.
fn work(args: FrameArgs) -> (Vec<Warning>, Result<Done, Failure>) {
    let dest = match check_output(&args.output, args.overwrite) {
        Ok(dest) => dest,
        Err(e) => return (Vec::new(), Err(e)),
    };
    // Before the temporary file, so that the first Ctrl+C never leaves
    // one behind.
    if let Err(e) = interrupt::install() {
        return (
            Vec::new(),
            Err(failure(
                codes::INTERNAL,
                format!("cannot install the SIGINT handler: {e}"),
            )),
        );
    }
    let tmp = match TempFile::create(&dest) {
        Ok(tmp) => tmp,
        Err(e) => return (Vec::new(), Err(cannot_write(&args.output, &e))),
    };
    let stop = StopSource::new();
    let (tx, rx) = mpsc::channel();
    let mut job = Job {
        args,
        stop: stop.clone(),
        warnings: Vec::new(),
    };
    let spawned = std::thread::Builder::new()
        .name("frame".into())
        .spawn(move || {
            let outcome = job.run(tmp);
            // The receiver is waiting; it never goes away first.
            let _ = tx.send((job.warnings, outcome));
        });
    let worker = match spawned {
        Ok(w) => w,
        Err(e) => {
            return (
                Vec::new(),
                Err(failure(
                    codes::INTERNAL,
                    format!("cannot start the worker thread: {e}"),
                )),
            );
        }
    };
    let sent = loop {
        match rx.recv_timeout(POLL) {
            Ok(sent) => break Some(sent),
            Err(RecvTimeoutError::Timeout) => {
                if interrupt::interrupted() && !stop.is_shut_down() {
                    tracing::info!("interrupted: stopping");
                    // Stops seeks, and FFmpeg inside a read.
                    stop.shutdown();
                }
            }
            Err(RecvTimeoutError::Disconnected) => break None,
        }
    };
    // A panic on the worker is the run's, as on this thread: under --json
    // the panic hook has already written the document.
    if let Err(panic) = worker.join() {
        std::panic::resume_unwind(panic);
    }
    let Some((warnings, outcome)) = sent else {
        return (
            Vec::new(),
            Err(failure(
                codes::INTERNAL,
                "the worker thread ended without a result",
            )),
        );
    };
    let outcome = match outcome {
        // Whatever stopped the work, the interrupt did.
        Err(_) if stop.is_shut_down() => Err(cancelled()),
        o => o,
    };
    (warnings, outcome)
}

fn cancelled() -> Failure {
    failure(codes::CANCELLED, "interrupted: no frame written")
}

/// `io_error` for the output `out`.
fn cannot_write(out: &Path, e: &std::io::Error) -> Failure {
    about(
        failure("io_error", format!("cannot write {}: {e}", out.display())),
        out,
    )
}

/// Step 2: where the PNG goes, once nothing is in the way, before any
/// work. Without `--overwrite`, anything at the output is refused, a link
/// included (`output_exists`); with it, links are followed and a regular
/// file there is replaced. A directory, pipe, socket or device is refused
/// either way (`not_a_file`), since a rename would replace the node
/// instead of writing to it (D16), and so is a name that ends in `/`,
/// which names a directory whether or not there is one.
pub(crate) fn check_output(out: &Path, overwrite: bool) -> Result<PathBuf, Failure> {
    use std::os::unix::ffi::OsStrExt;
    let io = |e: std::io::Error| cannot_write(out, &e);
    let not_a_file = |e: std::io::Error| {
        let why = match e.kind() {
            std::io::ErrorKind::IsADirectory => "it is a directory".to_string(),
            _ => e.to_string(),
        };
        about(
            failure(
                "not_a_file",
                format!("cannot write {}: {why}", out.display()),
            ),
            out,
        )
    };
    let name = out.as_os_str().as_bytes();
    if name.ends_with(b"/") || name.ends_with(b"/.") || out.file_name().is_none() {
        return Err(about(
            failure(
                "not_a_file",
                format!(
                    "cannot write {}: the name is a directory's, not a file's",
                    out.display()
                ),
            ),
            out,
        ));
    }
    let dest = if overwrite {
        follow_links(out).map_err(io)?
    } else {
        match std::fs::symlink_metadata(out) {
            Ok(_) => {
                replaceable(out).map_err(not_a_file)?;
                return Err(about(
                    failure(
                        codes::OUTPUT_EXISTS,
                        format!("{} exists; pass --overwrite to replace it", out.display()),
                    ),
                    out,
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => out.to_path_buf(),
            Err(e) => return Err(io(e)),
        }
    };
    replaceable(&dest).map_err(not_a_file)?;
    Ok(dest)
}

/// Steps 4 to 9, on the worker thread. Steps 4 to 8 are
/// [`spherecut_agent::still`]'s, which `look` renders with too.
struct Job {
    args: FrameArgs,
    stop: StopSource,
    warnings: Vec<Warning>,
}

impl Job {
    fn warn(&mut self, code: &'static str, message: String) {
        tracing::warn!("{message}");
        self.warnings.push(Warning::new(code, message));
    }

    fn run(&mut self, tmp: TempFile) -> Result<Done, Failure> {
        let stop = still::Stop::of(&self.stop);

        // Step 4.
        let shot = match self.args.project.clone() {
            Some(p) => project_shot(&self.args, &p, &mut self.warnings)?,
            None => self.args.shot()?,
        };
        stop.go_on()?;
        if shot.gap {
            return self.run_gap(tmp, shot);
        }
        let src = Source::path(&shot.file);
        let report = still::probe_report(src, &stop)?;
        let file = shot.file.display().to_string();
        // The trailer's faults, which a stitch or a lens's track would
        // have read, said on the run that renders the file.
        for w in &report.warnings {
            if w.code == probe_codes::BAD_TRAILER {
                self.warn(w.code, format!("{file}: {}", w.message));
            }
        }
        // --stabilize on a file with no IMU Spherecut can use, from its
        // trailer's index alone, before anything opens.
        if shot.media.is_none() && self.args.stabilizes() {
            match motion::imu_present(&shot.file) {
                Ok(p) if p.bytes > 0 => {}
                Ok(_) => return Err(no_imu(&shot.file, &MotionError::NoImu)),
                Err(e) => return Err(no_imu(&shot.file, &e)),
            }
        }
        // A project's media: what the export refuses of its probe, then
        // its pair, whose lenses the lock may still refuse once they open.
        if let Some(m) = &shot.media {
            render::refuse(m, &report)?;
            if let spherecut_core::project::Source::DualFisheye(source) = &m.source {
                return self.run_project_pair(tmp, &shot, source, src, &report, &stop);
            }
        }
        let pair = shot.sequence.is_none()
            && !shot.opts.equirect
            && shot.opts.stream.is_none()
            && report
                .camera
                .as_ref()
                .is_some_and(|c| c.layout == Layout::Insta360DualFisheye);
        if let (false, Some(flag)) = (pair, self.args.pair_flag()) {
            return Err(failure(
                codes::USAGE,
                format!(
                    "{flag}: {file} isn't a camera's pair of lenses (an Insta360 dual fisheye \
                     file), the only file {flag} takes"
                ),
            ));
        }
        if !pair && self.args.stabilizes() {
            return Err(about(
                failure(
                    codes::NO_IMU,
                    format!(
                        "--stabilize: {file} isn't a camera's pair of lenses (an Insta360 dual \
                         fisheye file), the only file Spherecut stabilises"
                    ),
                ),
                &shot.file,
            ));
        }
        let lens = self.args.lens.filter(|_| pair);
        if pair && lens.is_none() {
            return self.run_pair(tmp, &shot, src, &report, &stop);
        }
        let opts = match lens {
            // One lens's own track, raw: no equirect to check.
            Some(n) => still::Options {
                equirect: true,
                stream: Some(lens_stream(&report, n)?),
                ..shot.opts.clone()
            },
            None => shot.opts.clone(),
        };
        let probed = still::probed(report, &opts, &stop, &mut self.warnings)
            .map_err(|e| self.flags(e, pair))?;

        // Step 5.
        let (gpu, filter) = self.gpu(&shot, &opts)?;
        stop.go_on()?;

        // Step 6.
        let mut still = Still::open(src, &probed, gpu.as_ref(), &opts, &stop, &mut self.warnings)?;
        if let Some(m) = &shot.media {
            still.set_caps(&m.caps, shot.caps.clone());
        }
        stop.go_on()?;

        // Step 7.
        let decoded = still.seek(shot.when, SeekMode::Exact, &mut self.warnings)?;
        stop.go_on()?;

        // Step 8. --lens draws the track as it is coded, with no view.
        let size = shot.size;
        let look = still::Look {
            draw: match lens {
                Some(_) => still::Draw::Coded,
                None => still::Draw::View,
            },
            filter: filter.into(),
            depth: self.args.depth(),
        };
        let (views, stabilize) = turned(shot.stab.as_ref(), &shot.views, decoded.frame.time);
        let image = still.render(&decoded, &views, size, look)?;
        stop.go_on()?;

        // Step 9.
        self.publish(tmp, &image)?;

        // Step 10.
        let result = FrameResult {
            output: self.args.output.to_string_lossy().into_owned(),
            frame: Some(FrameShown {
                pts: decoded.frame.pts,
                time: decoded.shown,
            }),
            requested: shot.requested.unwrap_or(decoded.requested),
            exactness: "exact",
            size: Size {
                width: size.0,
                height: size.1,
            },
            depth: self.depth_bits(),
            view: shot.view,
            filter: filter.word(),
            renderer: if gpu.is_some() { "gpu" } else { "reference" },
            decode: Some(still.decode_info(&decoded)),
            gpu: gpu.as_ref().map(|g| still::gpu_info(&g.caps.info)),
            color: Some(*decoded.frame.color()),
            source: Some(still.source_info()),
            sequence: shot.sequence,
            stitch: None,
            stabilize,
        };
        let line = summary(&result, lens);
        Ok(Done { result, line })
    }

    /// Steps 9 and 10 for a frame in a gap of the sequence: black at the
    /// output's size and `--depth`, as the export's gap is (m5-plan 4),
    /// with no file, decoder or GPU; the result says no frame was
    /// decoded (`frame`, `view`, `decode`, `color` and `source` null,
    /// `filter` and `renderer` `none`).
    fn run_gap(&mut self, tmp: TempFile, shot: Shot) -> Result<Done, Failure> {
        let (width, height) = shot.size;
        let samples = 3 * width as usize * height as usize;
        let image = Image {
            width,
            height,
            pixels: match self.args.depth {
                DepthArg::Eight => Pixels::Rgb8(vec![0; samples]),
                DepthArg::Sixteen => Pixels::Rgb16(vec![0; samples]),
            },
        };
        self.publish(tmp, &image)?;
        let requested = shot
            .requested
            .ok_or_else(|| failure(codes::INTERNAL, "a gap's frame with nothing asked for"))?;
        let result = FrameResult {
            output: self.args.output.to_string_lossy().into_owned(),
            frame: None,
            requested,
            exactness: "exact",
            size: Size { width, height },
            depth: self.depth_bits(),
            view: None,
            filter: "none",
            renderer: "none",
            decode: None,
            gpu: None,
            color: None,
            source: None,
            sequence: shot.sequence,
            stitch: None,
            stabilize: None,
        };
        let line = summary(&result, None);
        Ok(Done { result, line })
    }

    /// Step 5: the GPU, unless `--reference` renders on the CPU, and the
    /// filter rendered with: iso where aniso was asked for and the device
    /// can't, with a warning; with `--project`, the export's.
    fn gpu(
        &mut self,
        shot: &Shot,
        opts: &still::Options,
    ) -> Result<(Option<Gpu>, FilterArg), Failure> {
        if self.args.reference {
            return Ok((None, shot.filter.unwrap_or(FilterArg::Iso)));
        }
        let gpu = still::gpu(&self.args.adapter(), opts)?;
        gpu.check_size(shot.size).map_err(|e| match shot.sequence {
            None => failure(codes::USAGE, format!("--size: {e}")),
            Some(_) => still::render_error(e),
        })?;
        still::check_gpu(&gpu, opts)?;
        let filter = match shot.filter {
            Some(FilterArg::Aniso) if !gpu.caps.anisotropy => {
                self.warn(
                    codes::warnings::ANISOTROPY_UNAVAILABLE,
                    format!(
                        "{} has no anisotropic filtering: rendering with --filter iso",
                        gpu.caps.info.name
                    ),
                );
                FilterArg::Iso
            }
            Some(f) => f,
            None if gpu.caps.anisotropy => FilterArg::Aniso,
            None => FilterArg::Iso,
        };
        Ok((Some(gpu), filter))
    }

    /// Steps 5 to 10 for a camera's pair: both lens tracks decoded as any
    /// stream is (`--decoder`, `--render-node` and `--zero-copy`, which
    /// keeps both lenses on the GPU: imported from VA-API, or under
    /// `--decoder vulkan` copied out of FFmpeg's images, path B) and
    /// stitched ([`Still::open_pair`]) on the GPU, or on the CPU
    /// reference under `--reference`, by the file's calibration and the
    /// table's geometry, or `--geometry`'s over it, at
    /// `--stitch-distance`, through the view or `--seam`'s debug mode.
    /// A pair that can't be stitched is refused with the flags that
    /// answer it ([`Self::flags`]), before the GPU is opened.
    fn run_pair(
        &mut self,
        tmp: TempFile,
        shot: &Shot,
        src: Source<'_>,
        report: &ProbeReport,
        stop: &still::Stop,
    ) -> Result<Done, Failure> {
        // The pair's refusal comes before the GPU, as a one-stream file's
        // not_equirect does: a file that can't be stitched is refused for
        // that, with its flags, on a host with no GPU too.
        still::check_pair(src, report).map_err(|e| self.flags(e, true))?;
        let pair_opts = self.pair_options(src)?;
        let (gpu, filter) = self.gpu(shot, &shot.opts)?;
        stop.go_on()?;
        let mut pair = Still::open_pair(
            src,
            report,
            gpu.as_ref(),
            &shot.opts,
            &pair_opts,
            stop,
            &mut self.warnings,
        )
        .map_err(|e| self.flags(e, true))?;
        stop.go_on()?;
        // A pair opens only on a calibration that parses, which probe
        // hashes too.
        let Some(calibration) = report.camera_file.calibration.as_ref() else {
            return Err(failure(
                codes::INTERNAL,
                format!(
                    "{}'s pair opened, but probe's report has no calibration",
                    src.name.display()
                ),
            ));
        };
        let stab = self.file_stab(src.name, &pair)?;
        let decoded = pair.seek(shot.when, SeekMode::Exact, &mut self.warnings)?;
        stop.go_on()?;
        let look = still::Look {
            draw: still::Draw::View,
            filter: filter.into(),
            depth: self.args.depth(),
        };
        let (views, stabilize) = turned(stab.as_ref(), &shot.views, decoded.frames[0].time);
        let image = pair.render(&decoded, &views, shot.size, look)?;
        stop.go_on()?;
        self.publish(tmp, &image)?;
        let geometry = pair.geometry();
        let stitch = StitchInfo {
            geometry: GeometryInfo {
                status: status_word(geometry.status),
                evidence: geometry.evidence.clone(),
                // The table's notice for the file's entry, which
                // --geometry's edits start from.
                notice: report.camera_file.geometry.as_ref().and_then(|g| g.notice),
            },
            calibration: calibration.hash.clone(),
            distance_m: self.args.distance_m(),
            lenses: (0..2)
                .map(|t| LensFrame {
                    track: t,
                    stream: pair.lens(t).stream().index,
                    pts: decoded.frames[t].pts,
                })
                .collect(),
        };
        Ok(self.pair_done(
            shot,
            gpu.as_ref(),
            filter,
            &pair,
            &decoded,
            stitch,
            stabilize,
        ))
    }

    /// Steps 5 to 10 for a project's camera pair (M3 plan 12): both lens
    /// tracks of the project's `source` decoded as `--decoder` says and
    /// stitched on the GPU ([`Still::open_project_pair`]) by the
    /// project's own numbers, as the export stitches them: its
    /// calibration snapshot, geometry, tune, front track, and gains at the
    /// frame's time, never the file's trailer or the table's row, through
    /// the sequence frame's views. A pair whose lenses the frame lock
    /// refuses is refused once they open, before any seek, in the
    /// export's words and code (`spherecut_export::source::pair_refusal`),
    /// as `spherecut render` refuses it.
    fn run_project_pair(
        &mut self,
        tmp: TempFile,
        shot: &Shot,
        source: &DualFisheye,
        src: Source<'_>,
        report: &ProbeReport,
        stop: &still::Stop,
    ) -> Result<Done, Failure> {
        let (gpu, filter) = self.gpu(shot, &shot.opts)?;
        stop.go_on()?;
        // The export's refusal of lenses that don't lock, in its words
        // about the media's path, as `render::refuse` gives the others.
        let mut pair = Still::open_project_pair(
            src,
            report,
            gpu.as_ref(),
            &shot.opts,
            source,
            stop,
            &mut self.warnings,
        )
        .map_err(|e| match e {
            PairUnopened::Refused(r) => render::refused(src.name, &r),
            PairUnopened::Failed(f) => f,
        })?;
        if let Some(m) = &shot.media {
            pair.set_caps(&m.caps, shot.caps.clone());
        }
        // The sequence's frames end where the pair does, as the export's.
        if let Some(asked) = shot.asked {
            let end = spherecut_export::plan::pair_end([pair.lens(0).info(), pair.lens(1).info()]);
            within_the_pair(asked, end.map(|(_, t)| t))?;
        }
        stop.go_on()?;
        let decoded = pair.seek(shot.when, SeekMode::Exact, &mut self.warnings)?;
        stop.go_on()?;
        let look = still::Look {
            draw: still::Draw::View,
            filter: filter.into(),
            depth: self.args.depth(),
        };
        let (views, stabilize) = turned(shot.stab.as_ref(), &shot.views, decoded.frames[0].time);
        let image = pair.render(&decoded, &views, shot.size, look)?;
        stop.go_on()?;
        self.publish(tmp, &image)?;
        let q = source.tune.q_per_m;
        let stitch = StitchInfo {
            geometry: GeometryInfo {
                status: status_word(source.geometry.status),
                evidence: source.geometry.evidence.clone(),
                // The project's own geometry, which no table entry's
                // notice is about.
                notice: None,
            },
            calibration: source.calibration.hash.clone(),
            distance_m: (q > 0.0).then(|| 1.0 / q),
            lenses: (0..2)
                .map(|t| LensFrame {
                    track: t,
                    stream: pair.lens(t).stream().index,
                    pts: decoded.frames[t].pts,
                })
                .collect(),
        };
        Ok(self.pair_done(
            shot,
            gpu.as_ref(),
            filter,
            &pair,
            &decoded,
            stitch,
            stabilize,
        ))
    }

    /// Step 10 for a stitched pair: the result, lens 0's frame, decode
    /// and source standing for the pair's, and its line.
    #[expect(clippy::too_many_arguments, reason = "one stitched pair's result")]
    fn pair_done(
        &self,
        shot: &Shot,
        gpu: Option<&Gpu>,
        filter: FilterArg,
        pair: &StillPair<'_>,
        decoded: &DecodedPair,
        stitch: StitchInfo,
        stabilize: Option<FrameStabilize>,
    ) -> Done {
        let first = pair.lens(0);
        let result = FrameResult {
            output: self.args.output.to_string_lossy().into_owned(),
            frame: Some(FrameShown {
                pts: decoded.frames[0].pts,
                time: decoded.shown,
            }),
            requested: shot.requested.unwrap_or(decoded.requested),
            exactness: "exact",
            size: Size {
                width: shot.size.0,
                height: shot.size.1,
            },
            depth: self.depth_bits(),
            view: shot.view.clone(),
            filter: filter.word(),
            renderer: if gpu.is_some() { "gpu" } else { "reference" },
            decode: Some(first.frame_decode_info(&decoded.frames[0])),
            gpu: gpu.map(|g| still::gpu_info(&g.caps.info)),
            color: Some(*decoded.frames[0].color()),
            source: Some(first.source_info()),
            sequence: shot.sequence.clone(),
            stitch: Some(stitch),
            stabilize,
        };
        let line = summary(&result, None);
        Done { result, line }
    }

    /// `--stabilize`'s stabiliser for the camera file `path`, whose pair
    /// opened as `pair` (M4.8, design 4.3): its motion read and analysed
    /// (`media::motion::read`, lens 0's stream for a pts clock) under the
    /// flags' block. `None` without `--stabilize`, and where the frames
    /// fall outside the IMU's span, which a `not_stabilized` warning says
    /// (the frame is drawn as at off). `no_imu` when the file's IMU can't
    /// be read or analysed.
    fn file_stab(
        &mut self,
        path: &Path,
        pair: &StillPair<'_>,
    ) -> Result<Option<Arc<Stabilizer>>, Failure> {
        if !self.args.stabilizes() {
            return Ok(None);
        }
        let info = pair.lens(0).info();
        let rate = info.frame_rate();
        let duration = info.duration.unwrap_or(Time::ZERO);
        let Some(block) = self.args.stabilize_block(rate, duration)? else {
            return Ok(None);
        };
        // The rate places the frames when the file's record 4 can't (the
        // pts clock): a guessed one would misplace them, so a pair whose
        // rate FFmpeg can't give (never a camera's, which records at a
        // constant rate) is refused rather than turned by a wrong `S`.
        let Some(rate) = rate else {
            return Err(about(
                failure(
                    codes::NO_IMU,
                    format!(
                        "--stabilize: {} can't be stabilised: its frame rate isn't known",
                        path.display()
                    ),
                ),
                path,
            ));
        };
        let video = MediaVideo {
            stream: info.index as u32,
            width: info.size.0,
            height: info.size.1,
            rate,
            duration,
        };
        let read = motion::read(path, &video).map_err(|e| no_imu(path, &e))?;
        let stab = Stabilizer::new(Arc::new(read), &block);
        if let Some(why) = spherecut_export::stabilize::outside_why(&stab) {
            let w = format!("{} is not stabilised: {why}", path.display());
            self.warn(codes::warnings::NOT_STABILIZED, w);
            return Ok(None);
        }
        Ok(Some(Arc::new(stab)))
    }

    /// How the pair is stitched: `--geometry` over the file's own entry
    /// ([`still::pair_stitching`]'s, never the table's row alone),
    /// `--stitch-distance`'s q, and `--seam`'s debug mode.
    fn pair_options(&self, src: Source<'_>) -> Result<PairOptions, Failure> {
        let geometry = match &self.args.geometry {
            Some(edits) => Some(edits.apply(&still::pair_stitching(src)?.known.geometry)),
            None => None,
        };
        let mut tune = Tune::default();
        if let Some(d) = self.args.stitch_distance {
            tune.q_per_m = d.q_per_m();
        }
        Ok(PairOptions {
            geometry,
            tune,
            rig: RigOptions {
                debug: match self.args.seam {
                    None => RigDebug::Off,
                    Some(SeamArg::Weights) => RigDebug::Weights,
                    Some(SeamArg::Difference) => RigDebug::SeamDiff,
                },
                ..RigOptions::default()
            },
        })
    }

    fn depth_bits(&self) -> u8 {
        match self.args.depth {
            DepthArg::Eight => 8,
            DepthArg::Sixteen => 16,
        }
    }

    /// Step 9: `image` as a PNG, written to the temporary file and
    /// published only if nothing has appeared at the output meanwhile
    /// (D16), or over it with `--overwrite`.
    fn publish(&self, mut tmp: TempFile, image: &Image) -> Result<(), Failure> {
        let out = &self.args.output;
        let io = |e: std::io::Error| cannot_write(out, &e);
        let png = image.to_png().map_err(still::render_error)?;
        tmp.file_mut().write_all(&png).map_err(io)?;
        self.stop_go_on()?;
        if self.args.overwrite {
            tmp.persist_replace().map_err(io)?;
        } else {
            #[cfg(debug_assertions)]
            debug_race(tmp.dest());
            tmp.persist_new().map_err(|e| {
                if e.kind() == std::io::ErrorKind::AlreadyExists {
                    about(
                        failure(
                            codes::OUTPUT_EXISTS,
                            format!(
                                "{} appeared while the frame was rendered, and is left alone; \
                                 pass --overwrite to replace it",
                                out.display()
                            ),
                        ),
                        out,
                    )
                } else {
                    io(e)
                }
            })?;
        }
        Ok(())
    }

    fn stop_go_on(&self) -> Result<(), Failure> {
        still::Stop::of(&self.stop).go_on()
    }

    /// Step 4's errors with the flags that answer them: for a file that
    /// isn't an equirect, `--equirect`, and for a camera's pair that
    /// can't be stitched (no calibration, or one that can't be read)
    /// `--lens 0|1` first, which shows each lens as coded; `--stream` for
    /// a stream it hasn't.
    fn flags(&self, mut e: Failure, pair: bool) -> Failure {
        match (e.code, self.args.stream) {
            (codes::NOT_EQUIRECT, _) => {
                if pair {
                    e.message.push_str("; --lens 0|1 shows each lens as coded");
                }
                e.message
                    .push_str("; --equirect renders it as equirect anyway");
            }
            (codes::USAGE, Some(n)) => e.message = format!("--stream {n}: {}", e.message),
            _ => {}
        }
        e
    }
}

/// Lens `n`'s stream: probe's `lenses.tracks[n]`, or, when the trailer
/// can't be read for them, the file's video stream `n` as probe would
/// have named it (the first two that aren't cover pictures).
fn lens_stream(report: &ProbeReport, n: u8) -> Result<usize, Failure> {
    let k = usize::from(n);
    match &report.camera_file.lenses {
        Some(l) => Ok(l.tracks[k]),
        None => still::video_streams(report)
            .get(k)
            .map(|s| s.index)
            .ok_or_else(|| {
                about(
                    failure(
                        codes::NOT_EQUIRECT,
                        format!(
                            "--lens {n}: {} has no lens {n}: it has fewer than two video \
                             streams",
                            report.path.display()
                        ),
                    ),
                    &report.path,
                )
            }),
    }
}

/// The report's line: "wrote out.png: 1920×1080 rectilinear 100° at
/// 62.233 s (frame 1867, pts 186700), decoded on VA-API, rendered on AMD
/// Radeon 8060S (RADV)"; with `--project`, "... 1920×1080 rectilinear
/// 90° at 2.5 s of p.spherecut (its frame 75; the source's at 4.5 s,
/// frame 135, pts 135135), ..."; a camera's pair, "... 1024×512 equirect
/// stitched at 2 m (geometry provisional) at 1 s ..."; `--lens 0`, "...
/// 384×384 lens 0 raw (stream 0) at ...".
fn summary(r: &FrameResult, raw: Option<u8>) -> String {
    let (Some(view), Some(shown), Some(decode), Some(source)) =
        (&r.view, &r.frame, &r.decode, &r.source)
    else {
        // A gap of the sequence: nothing decoded or rendered.
        let at = match &r.sequence {
            Some(s) => format!(
                "at {} s of {} (its frame {}, in a gap: no clip shows)",
                seconds(s.frame.time),
                s.project,
                s.frame.frame.unwrap_or(0)
            ),
            None => String::new(),
        };
        return format!(
            "wrote {}: {}×{} black {at}",
            r.output, r.size.width, r.size.height
        );
    };
    let mut lens = match view.projection {
        "equirect" => "equirect".to_string(),
        p => format!("{p} {}°", number(view.fov)),
    };
    if let Some(to) = view.morph_to {
        lens.push_str(&format!(" morphed {} to {to}", number(view.morph)));
    }
    if let Some(n) = raw {
        lens = format!("lens {n} raw (stream {})", source.stream);
    }
    if let Some(s) = &r.stitch {
        let at = s
            .distance_m
            .map_or_else(|| "infinity".to_string(), |m| format!("{} m", number(m)));
        lens.push_str(&format!(
            " stitched at {at} (geometry {})",
            s.geometry.status
        ));
    }
    let frame = match shown.time.frame {
        Some(n) => format!("frame {n}, pts {}", shown.pts),
        None => format!("pts {}", shown.pts),
    };
    let at = match &r.sequence {
        Some(s) => format!(
            "at {} s of {} (its frame {}; the source's at {} s, {frame})",
            seconds(s.frame.time),
            s.project,
            s.frame.frame.unwrap_or(0),
            seconds(shown.time.time)
        ),
        None => format!("at {} s ({frame})", seconds(shown.time.time)),
    };
    let decoded = match (&decode.path, &decode.fallback) {
        (&"software", Some(f)) => {
            format!("decoded in software ({}: {})", hw_name(f.from), f.reason)
        }
        (&"software", None) => "decoded in software".to_string(),
        (path, _) => format!("decoded on {}", hw_name(path)),
    };
    let rendered = match &r.gpu {
        Some(g) if g.name.to_lowercase().contains(&g.driver.to_lowercase()) => {
            format!("rendered on {}", g.name)
        }
        Some(g) => format!("rendered on {} ({})", g.name, g.driver),
        None => "rendered by the CPU reference".to_string(),
    };
    format!(
        "wrote {}: {}×{} {lens} {at}, {decoded}, {rendered}",
        r.output, r.size.width, r.size.height
    )
}

/// "VA-API" or "Vulkan" for FFmpeg's name of the device type.
fn hw_name(ffmpeg: &str) -> &str {
    match ffmpeg {
        "vaapi" => "VA-API",
        "vulkan" => "Vulkan",
        other => other,
    }
}

/// In debug builds, when `SPHERECUT_DEBUG_FRAME_RACE` is set, write the
/// output just before the frame is published, as another program might:
/// the race the contract test shows `frame` losing without replacing
/// what appeared. Release builds have no such switch.
#[cfg(debug_assertions)]
fn debug_race(dest: &Path) {
    if std::env::var_os("SPHERECUT_DEBUG_FRAME_RACE").is_some() {
        let _ = std::fs::write(dest, b"written by someone else");
    }
}
