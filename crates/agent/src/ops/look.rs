//! `look` (a1-plan section 6.2; amendments 2, 7, 12, 14, 16, 19, 23, 27
//! and 31): frames of a video as one image of labelled tiles, and the JSON
//! that says what each tile holds, so that a client that drops the image
//! still knows what was in it.
//!
//! Each time is decoded once, in the order the file plays (the times
//! sorted), with frame's decoder and the copy path ([`still`]), and all of
//! its tiles are rendered from that frame on the one GPU a process keeps.
//! A camera's pair of lenses whose calibration reads (probe's
//! `camera_file`, [`still::pair_reads`]) is opened as frame opens it,
//! [`Still::open_pair`], and each tile but raw's is its stitch through
//! one view (M3.7); one with no calibration is shown as its lenses, raw,
//! with a `no_calibration` warning. Mode seam (M3 plan 14) takes a
//! camera's pair alone, a file's or a project's: it tiles both side seams
//! and both poles with lens A, lens B and their difference × 4 (each
//! lens tile black where its lens doesn't see, so outside the band both
//! see the difference is one lens's picture × 4, mostly white, where the
//! window's Seam difference view, debug mode 7, is black), and returns
//! the seam's numbers in the JSON (misregistration, terms, NCC,
//! photometric step, the dominant term and its hint), read on the CPU
//! reference's strips ([`StillPair::reading`]); what it can't measure it
//! refuses, never falling back to raw.
//! `crate::image` lays the tiles out and labels them; the whole is
//! encoded in memory, then returned inline within the image budget or
//! written to `output` under the write root.
//!
//! still's messages name the file and quote its metadata, so none reaches
//! the agent: each failure is put in look's own words by its code, at the
//! argument it is about (`file`, `times[2]`, `size`). So are its warnings,
//! but for the few whose words come from Spherecut alone.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;
use serde_json::{Map, Value, json};
use spherecut_core::project::Source as MediaSource;
use spherecut_core::{FrameTime, Rational, Rounding, Time, TimeSpec};
use spherecut_media::backend::{SeekMode, Timing, VideoStreamInfo};
use spherecut_media::detect::Layout as CameraLayout;
use spherecut_media::probe::{ProbeReport, StreamInfo, StreamKind};
use spherecut_render::reference::{RigDebug, RigOptions};
use spherecut_render::{AdapterChoice, Depth, Filter, Gpu, Image, OutKind, Pixels, ViewParams};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::perspective::{Lens, Projection as LensProjection};

use super::{Ctx, sequence};
use crate::contract::{self, Warning};
use crate::error::{ToolError, codes};
use crate::image::{self as picture, Canvas, Layout};
use crate::limits::{
    DIFF_GAIN, IMAGE_DEFAULT_EDGE, IMAGE_MAX_EDGE, JPEG_QSCALE, JPEG_QSCALE_MAX, MAX_TILES,
    RAW_STREAMS,
};
use crate::still::{
    self, Decoded, DecodedPair, Draw, Failure, PairUnopened, Still, StillPair, number, seconds,
};
use crate::{rpc, schema, text, tools};

/// What each tile shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// A virtual camera.
    #[default]
    View,
    /// The whole equirect, under a labelled 30° grid.
    Sphere,
    /// The six faces of a cube around the camera.
    Cube,
    /// A small tile a time, for an overview.
    Sheet,
    /// The picture as coded, each video stream side by side.
    Raw,
    /// Both side seams and both poles, lens A, lens B and their
    /// difference, with the seam's numbers (M3 plan 14).
    Seam,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::View => "view",
            Mode::Sphere => "sphere",
            Mode::Cube => "cube",
            Mode::Sheet => "sheet",
            Mode::Raw => "raw",
            Mode::Seam => "seam",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    #[default]
    Jpeg,
    Png,
}

impl Format {
    fn name(self) -> &'static str {
        match self {
            Format::Jpeg => "jpeg",
            Format::Png => "png",
        }
    }

    fn mime(self) -> &'static str {
        match self {
            Format::Jpeg => "image/jpeg",
            Format::Png => "image/png",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seek {
    /// The frame each time names.
    #[default]
    Exact,
    /// The keyframe a seek to each time lands on: faster, and near it.
    Keyframe,
}

impl Seek {
    fn mode(self) -> SeekMode {
        match self {
            Seek::Exact => SeekMode::Exact,
            Seek::Keyframe => SeekMode::Keyframe,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Seek::Exact => "exact",
            Seek::Keyframe => "keyframe",
        }
    }
}

/// A virtual camera's lens (`sphere::perspective`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Projection {
    #[default]
    Rectilinear,
    Fisheye,
    Stereographic,
}

impl Projection {
    fn lens(self) -> LensProjection {
        match self {
            Projection::Rectilinear => LensProjection::Rectilinear,
            Projection::Fisheye => LensProjection::Fisheye,
            Projection::Stereographic => LensProjection::Stereographic,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Projection::Rectilinear => "rectilinear",
            Projection::Fisheye => "fisheye",
            Projection::Stereographic => "stereographic",
        }
    }

    /// What a label adds for it.
    fn tag(self) -> &'static str {
        match self {
            Projection::Rectilinear => "",
            Projection::Fisheye => " fish",
            Projection::Stereographic => " stereo",
        }
    }

    /// The widest `fov`, in degrees, as `frame --fov` has it.
    fn max_fov(self) -> f64 {
        self.lens().max_hfov().to_degrees().round()
    }

    /// The field of view down a tile `aspect` times as wide as it is tall
    /// for `fov` across: the angle at the top edge's normalised radius,
    /// `1 / aspect`, through the projection's own θ(ρ) (amendment 31).
    fn vfov(self, fov: f64, aspect: f64) -> f64 {
        let half = (fov.min(self.max_fov()) / 2.0).to_radians();
        2.0 * self.lens().theta(1.0 / aspect, half).to_degrees()
    }

    /// The field of view across whose [`vfov`](Self::vfov) is `vfov`.
    fn fov(self, vfov: f64, aspect: f64) -> f64 {
        let h = (vfov / 2.0).to_radians();
        let half = match self {
            Projection::Rectilinear => (aspect * h.tan()).atan(),
            Projection::Fisheye => aspect * h,
            Projection::Stereographic => 2.0 * (aspect * (h / 2.0).tan()).atan(),
        };
        2.0 * half.to_degrees()
    }
}

/// A camera as the agent gives it, in degrees (D33's axes).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    #[serde(default)]
    pub yaw: f64,
    #[serde(default)]
    pub pitch: f64,
    #[serde(default)]
    pub roll: f64,
    pub fov: Option<f64>,
    pub vfov: Option<f64>,
    #[serde(default)]
    pub projection: Projection,
}

/// A time as an agent writes it (a1-plan section 4.1): a string, or a
/// `[num, den]` pair of seconds, which `time` checks; or, where a
/// schema takes one (`compare`'s `from`, the M5.9 review's third
/// finding), a time as a result gives it, `{exact, seconds}`, read by
/// its `exact`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum TimeArg {
    Text(String),
    Pair(Vec<Value>),
    Given(serde_json::Map<String, Value>),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub file: Option<PathBuf>,
    /// Instead of `file`: the frames a render of the project makes.
    pub project: Option<PathBuf>,
    #[serde(default)]
    pub mode: Mode,
    pub times: Option<Vec<TimeArg>>,
    /// Times spread evenly: between `times`' two, or over the clip.
    pub count: Option<u32>,
    pub view: Option<View>,
    /// Each checked against `view`'s schema here: the schema gives its
    /// items no properties of their own, so that `tools/list` stays small.
    pub views: Option<Vec<Value>>,
    pub size: Option<u32>,
    #[serde(default)]
    pub format: Format,
    #[serde(default)]
    pub seek: Seek,
    pub output: Option<PathBuf>,
    #[serde(default)]
    pub assume_equirect: bool,
}

/// A view tile's shape: a video frame's.
const VIEW_ASPECT: f64 = 16.0 / 9.0;

/// The shape the whole image comes closest to: a screen's, or for
/// `sphere` an equirect's (a1-plan section 6.2).
const SCREEN: f64 = 16.0 / 9.0;

/// The `fov` a camera has when none is given.
const FOV: f64 = 90.0;

/// The six faces of `cube`, by D33's yaw and pitch, each 90° square.
const FACES: [(&str, f64, f64); 6] = [
    ("front", 0.0, 0.0),
    ("right", 90.0, 0.0),
    ("back", 180.0, 0.0),
    ("left", -90.0, 0.0),
    ("up", 0.0, 90.0),
    ("down", 0.0, -90.0),
];

/// The most times `cube` takes: six tiles each.
const CUBE_TIMES: usize = MAX_TILES / FACES.len();

/// The places `seam` tiles, by D33's yaw and pitch as [`FACES`] gives
/// them: both side seams and both poles.
const SEAM_PLACES: [(&str, f64, f64); 4] = [
    ("right", 90.0, 0.0),
    ("left", -90.0, 0.0),
    ("up", 0.0, 90.0),
    ("down", 0.0, -90.0),
];

/// What `seam` shows at each place: lens A, lens B and their difference.
const SEAM_SHOWS: [&str; 3] = ["lens_a", "lens_b", "difference"];

/// The most times `seam` takes: twelve tiles each.
const SEAM_TIMES: usize = MAX_TILES / (SEAM_PLACES.len() * SEAM_SHOWS.len());

/// The tiles `seam` draws a time: each place's lens A, lens B and their
/// difference.
const SEAM_TILES: usize = SEAM_PLACES.len() * SEAM_SHOWS.len();

/// The times a sheet spreads over the clip when none are given.
const SHEET_TIMES: u32 = 12;

/// How far before the end the last of a spread stops when the frames
/// can't be counted: less than any frame lasts, at up to 2,000 fps.
const BEFORE_END: (i64, i64) = (1, 2000);

/// The ways a time is written, for `valid`.
const TIME_FORMS: &str =
    "\"12.5\", \"1:02.5\", \"30000/1001\", \"370f\" (frame 370), or [num, den] of seconds";

/// What to try when the call runs out of time (amendment 2).
const FASTER: &str = "seek \"keyframe\", fewer times, or a clip's files.proxy from probe";

/// A camera as rendered: both fields of view, for the tile's shape.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Camera {
    yaw: f64,
    pitch: f64,
    roll: f64,
    fov: f64,
    vfov: f64,
    projection: Projection,
}

impl Camera {
    /// `v`, the argument `arg`, on tiles `aspect` wide for each unit
    /// tall.
    fn new(v: &View, aspect: f64, arg: &str) -> Result<Camera, ToolError> {
        let p = v.projection;
        let max = p.max_fov();
        let (fov, vfov) = match (v.fov, v.vfov) {
            (Some(_), Some(_)) => {
                return Err(ToolError::new(codes::BAD_ARGUMENT, "can't come with fov")
                    .at(format!("{arg}.vfov"))
                    .valid("fov (across) or vfov (down), not both"));
            }
            (Some(f), None) => (f, p.vfov(f, aspect)),
            (None, Some(vf)) => (p.fov(vf, aspect), vf),
            (None, None) => (FOV, p.vfov(FOV, aspect)),
        };
        // A NaN from vfov's conversion fails here too.
        if !(fov > 0.0 && fov <= max) {
            let e = ToolError::new(codes::OUT_OF_RANGE, format!("too wide for {}", p.name()));
            return Err(if v.vfov.is_some() {
                e.at(format!("{arg}.vfov")).valid(format!(
                    "at most {} on these tiles, which give a fov of {} at most",
                    number(p.vfov(max, aspect)),
                    number(max)
                ))
            } else {
                e.at(format!("{arg}.fov"))
                    .valid(format!("more than 0 and at most {}", number(max)))
            });
        }
        Ok(Camera {
            yaw: v.yaw,
            pitch: v.pitch,
            roll: v.roll,
            fov,
            vfov,
            projection: p,
        })
    }

    fn face(yaw: f64, pitch: f64) -> Camera {
        Camera {
            yaw,
            pitch,
            roll: 0.0,
            fov: 90.0,
            vfov: 90.0,
            projection: Projection::Rectilinear,
        }
    }

    fn params(&self) -> ViewParams {
        ViewParams::new(
            Ypr::from_degrees(self.yaw, self.pitch, self.roll).to_quat(),
            Lens::new(self.projection.lens(), self.fov.to_radians()),
        )
    }

    fn json(&self) -> Value {
        let round = |v: f64| (v * 1000.0).round() / 1000.0;
        json!({
            "yaw": self.yaw,
            "pitch": self.pitch,
            "roll": self.roll,
            "fov": round(self.fov),
            "vfov": round(self.vfov),
            "projection": self.projection.name(),
        })
    }

    /// A label's second line: `y90 p-20 f100`, then the roll and the
    /// projection when they aren't the default (amendment 16).
    fn label(&self) -> String {
        let short = |v: f64| {
            if (v - v.round()).abs() < 0.05 {
                format!("{}", v.round() as i64)
            } else {
                format!("{v:.1}")
            }
        };
        let mut s = format!(
            "y{} p{} f{}",
            short(self.yaw),
            short(self.pitch),
            short(self.fov)
        );
        if self.roll != 0.0 {
            s.push_str(&format!(" r{}", short(self.roll)));
        }
        s.push_str(self.projection.tag());
        s
    }
}

/// What one tile shows of its time.
#[derive(Debug, Clone, Copy)]
enum Shows {
    Camera(Camera),
    /// Face `n` of [`FACES`].
    Face(usize),
    /// The equirect, under a grid: labelled for `sphere`, light for a
    /// sheet.
    Equirect {
        labelled: bool,
    },
    /// The `n`th video stream raw shows, as coded.
    Stream(usize),
    /// Place `place` of [`SEAM_PLACES`], showing `show` of [`SEAM_SHOWS`]:
    /// a lens alone, or the two lenses' difference.
    Seam {
        place: usize,
        show: usize,
    },
}

#[derive(Debug, Clone, Copy)]
struct Tile {
    /// Which of the times.
    time: usize,
    shows: Shows,
}

/// A time to show, and the argument that asked for it.
#[derive(Debug, Clone)]
struct When {
    arg: String,
    spec: TimeSpec,
}

/// How the request asks for its times, before the file says how long it
/// is.
#[derive(Debug, Clone)]
enum Times {
    /// As given.
    Given(Vec<When>),
    /// `count` spread evenly between two times, or over the clip.
    Spread {
        arg: &'static str,
        count: u32,
        ends: Option<(When, When)>,
    },
}

impl Times {
    fn len(&self) -> usize {
        match self {
            Times::Given(w) => w.len(),
            Times::Spread { count, .. } => *count as usize,
        }
    }
}

/// The request checked, as far as it can be without the file.
#[derive(Debug)]
struct Plan {
    times: Times,
    /// The cameras of `view`, or each of `views`; none for the other
    /// modes, and for a sheet without a view.
    cameras: Vec<Camera>,
    edge: u32,
    /// The argument a tile count past the limits is blamed on.
    tiles_arg: &'static str,
}

/// What a file is open as for its tiles.
enum Opened<'g> {
    /// A still a stream: the file's one for the modes that render it as
    /// an equirect, each video stream's for raw.
    Streams(Vec<Still<'g>>),
    /// A camera's pair of lenses whose calibration reads, stitched on the
    /// GPU (M3.7).
    Pair(Box<StillPair<'g>>),
}

impl Opened<'_> {
    /// The stream whose times the request's are: the first still's, or
    /// the pair's track 0.
    fn info(&self) -> &VideoStreamInfo {
        match self {
            Opened::Streams(stills) => stills[0].info(),
            Opened::Pair(pair) => pair.lens(0).info(),
        }
    }

    /// The streams raw shows a tile each of.
    fn streams(&self) -> usize {
        match self {
            Opened::Streams(stills) => stills.len(),
            Opened::Pair(_) => 0,
        }
    }
}

/// The frames of one time: one a still, or the pair's two.
enum Frames {
    Streams(Vec<Decoded>),
    Pair(DecodedPair),
}

/// The narrowest a stitched equirect tile is rendered before it is
/// scaled down (amendment 5): from 160 pixels across, about 2.25° a
/// pixel, the seam leaves no pixel that no lens covers.
const STITCH_MIN_WIDTH: u32 = 160;

/// look's own warnings, whose words are Spherecut's alone.
const STREAMS_LEFT_OUT: &str = "streams_left_out";
const NO_CALIBRATION: &str = "no_calibration";
/// The warning of a camera's pair whose camera the built-in table
/// refuses to stitch: shown as its lenses, as one with no calibration
/// is, in the refusal's words.
const NOT_STITCHABLE: &str = "not_stitchable";

fn bad(arg: impl Into<String>, message: impl Into<String>) -> ToolError {
    ToolError::new(codes::BAD_ARGUMENT, message).at(arg)
}

/// `t`, the argument `arg`, as a time.
pub(crate) fn time(arg: &str, t: &TimeArg) -> Result<TimeSpec, ToolError> {
    match t {
        TimeArg::Text(s) => s.parse::<TimeSpec>().map_err(|e| {
            ToolError::new(codes::BAD_ARGUMENT, e.to_string())
                .at(arg)
                .valid(TIME_FORMS)
        }),
        TimeArg::Pair(v) => {
            let pair = || {
                bad(arg, "a pair is two integers, seconds as [num, den]")
                    .valid("such as [30000, 1001] for 30000/1001 s")
            };
            let (Some(num), Some(den)) = (
                v.first().and_then(Value::as_i64),
                v.get(1).and_then(Value::as_i64),
            ) else {
                return Err(pair());
            };
            if v.len() != 2 {
                return Err(pair());
            }
            if den <= 0 {
                return Err(bad(arg, "the denominator must be 1 or more"));
            }
            if num < 0 {
                return Err(bad(arg, "a time can't be negative: the clip starts at 0"));
            }
            let r = Rational::new(num, den).map_err(|_| pair())?;
            Ok(TimeSpec::Time(Time::seconds(r)))
        }
        TimeArg::Given(m) => match m.get("exact").and_then(Value::as_str) {
            Some(exact) => match exact.parse::<Rational>() {
                Ok(r) if r < Rational::ZERO => Err(bad(
                    format!("{arg}.exact"),
                    "a time can't be negative: the clip starts at 0",
                )),
                Ok(r) => Ok(TimeSpec::Time(Time::seconds(r))),
                Err(e) => Err(bad(format!("{arg}.exact"), e.to_string())),
            },
            None => Err(bad(
                arg,
                "an object is a time as a result gives it, with its exact",
            )
            .valid("such as {\"exact\": \"1001/30000\", \"seconds\": 0.0333}")),
        },
    }
}

/// `views[i]` checked against `view`'s schema, then read.
fn view_at(i: usize, v: &Value) -> Result<View, ToolError> {
    let arg = format!("views[{i}]");
    let shape = tools::schema("look").map(|s| &s["properties"]["view"]);
    if let Some(shape) = shape {
        schema::validate(shape, v).map_err(|mut e| {
            e.argument = Some(match e.argument.take() {
                Some(a) => format!("{arg}.{a}"),
                None => arg.clone(),
            });
            e
        })?;
    }
    serde_json::from_value(v.clone()).map_err(|_| bad(arg, "isn't a view").valid("as view"))
}

/// Check what can be checked before the file is opened.
fn plan(req: &Request, cx: &Ctx) -> Result<Plan, ToolError> {
    let mode = req.mode;
    if req.view.is_some() && req.views.is_some() {
        return Err(bad("views", "can't come with view").valid("view, or views, not both"));
    }
    let wants_camera = req.view.is_some() || req.views.is_some();
    if wants_camera && !matches!(mode, Mode::View | Mode::Sheet) {
        let arg = if req.view.is_some() { "view" } else { "views" };
        return Err(
            bad(arg, format!("isn't used by mode {}", mode.name())).valid("mode view or sheet")
        );
    }
    if mode == Mode::Seam && req.assume_equirect {
        return Err(bad(
            "assume_equirect",
            "isn't used by mode seam: seam measures a camera's two lenses as they are stitched",
        ));
    }
    if mode == Mode::Sheet && req.views.is_some() {
        return Err(bad("views", "a sheet shows one view at every time")
            .valid("view")
            .next("mode view shows several views of one time"));
    }
    let given = |ts: &[TimeArg]| -> Result<Vec<When>, ToolError> {
        ts.iter()
            .enumerate()
            .map(|(i, t)| {
                let arg = format!("times[{i}]");
                Ok(When {
                    spec: time(&arg, t)?,
                    arg,
                })
            })
            .collect()
    };
    let times = match (&req.times, req.count) {
        (Some(ts), Some(count)) => {
            if ts.len() != 2 {
                return Err(bad("times", "with count, times are the first and the last")
                    .valid("two times, or none to spread count over the clip"));
            }
            let mut w = given(ts)?.into_iter();
            let (Some(a), Some(b)) = (w.next(), w.next()) else {
                return Err(ToolError::internal("two times went missing"));
            };
            Times::Spread {
                arg: "count",
                count,
                ends: Some((a, b)),
            }
        }
        (None, Some(count)) => Times::Spread {
            arg: "count",
            count,
            ends: None,
        },
        (Some(ts), None) => Times::Given(given(ts)?),
        (None, None) if mode == Mode::Sheet => Times::Spread {
            arg: "times",
            count: SHEET_TIMES,
            ends: None,
        },
        (None, None) => Times::Given(vec![When {
            arg: "times".into(),
            spec: TimeSpec::default(),
        }]),
    };
    let n = times.len();
    if req.views.is_some() && n != 1 {
        return Err(bad("views", "views are of one time")
            .valid("one time with views, or one view with several times"));
    }
    if mode == Mode::Cube && n > CUBE_TIMES {
        return Err(ToolError::new(
            codes::OUT_OF_RANGE,
            format!("cube takes {CUBE_TIMES} times at most, six faces each"),
        )
        .at("times")
        .valid(format!("1 to {CUBE_TIMES} times")));
    }
    if mode == Mode::Sheet && n < 2 {
        return Err(bad("times", "a sheet shows 2 times or more")
            .valid(format!("2 to {MAX_TILES} times, or count"))
            .next("mode view or sphere shows one time"));
    }
    let aspect = if mode == Mode::Cube { 1.0 } else { VIEW_ASPECT };
    let cameras = match (&req.view, &req.views) {
        (Some(v), _) => vec![Camera::new(v, aspect, "view")?],
        (None, Some(vs)) => vs
            .iter()
            .enumerate()
            .map(|(i, v)| Camera::new(&view_at(i, v)?, aspect, &format!("views[{i}]")))
            .collect::<Result<_, _>>()?,
        (None, None) if mode == Mode::View => vec![Camera::new(&View::default(), aspect, "view")?],
        (None, None) => Vec::new(),
    };
    let per_time = match mode {
        Mode::View => cameras.len(),
        Mode::Cube => FACES.len(),
        // raw's streams are known once the file is open.
        Mode::Sphere | Mode::Sheet | Mode::Raw => 1,
        Mode::Seam => SEAM_TILES,
    };
    let tiles_arg = match (&req.views, &times) {
        (Some(_), _) => "views",
        (None, Times::Spread { arg, .. }) => *arg,
        (None, Times::Given(_)) => "times",
    };
    if mode == Mode::Seam && n > SEAM_TIMES {
        return Err(ToolError::new(
            codes::OUT_OF_RANGE,
            format!("seam takes {SEAM_TIMES} times at most, twelve tiles each"),
        )
        .at(tiles_arg)
        .valid(format!("1 to {SEAM_TIMES} times")));
    }
    if n * per_time > MAX_TILES {
        return Err(too_many(n * per_time, tiles_arg));
    }
    let edge = req.size.unwrap_or(IMAGE_DEFAULT_EDGE);
    if edge > IMAGE_MAX_EDGE && req.output.is_none() {
        return Err(ToolError::new(
            codes::IMAGE_TOO_LARGE,
            format!("past the {IMAGE_MAX_EDGE} pixels an image inline may have"),
        )
        .at("size")
        .valid(format!("64 to {IMAGE_MAX_EDGE}, or up to 4096 with output"))
        .next(if cx.roots.writes() {
            "give output, a new file under the write root, for the larger image".to_owned()
        } else {
            format!(
                "size {IMAGE_MAX_EDGE} or less; a larger image needs the user to start the \
                 server with --allow-write --write-root DIR, then output"
            )
        }));
    }
    if let Some(out) = &req.output {
        check_output(out, req.format)?;
        if !cx.roots.writes() {
            // The error create gives without writing on, before the work.
            cx.roots.create("output", out)?;
        }
    }
    Ok(Plan {
        times,
        cameras,
        edge,
        tiles_arg,
    })
}

fn too_many(n: usize, arg: &str) -> ToolError {
    ToolError::new(
        codes::OUT_OF_RANGE,
        format!("{n} tiles, past the {MAX_TILES} an image holds"),
    )
    .at(arg)
    .valid(format!(
        "{MAX_TILES} tiles at most: times × views, × 6 for cube, × 12 for seam, × streams for \
         raw"
    ))
}

/// More tiles than an image holds because a camera's pair that isn't
/// stitched is shown as its `lenses`, raw, in the mode asked for, which
/// the plan counted as a tile a time: one whose calibration doesn't
/// read, or one the table refuses to stitch, `refused` in the table's
/// words for why (`still::pair_refused`), which never says the file has
/// no calibration (M3 plan amendment 10's "Handed on").
fn lenses_too_many(n: usize, lenses: usize, arg: &str, refused: Option<&str>) -> ToolError {
    let why = match refused {
        Some(why) => format!("the file isn't stitched ({why}), so it is"),
        None => "with no calibration the file is".to_owned(),
    };
    ToolError::new(
        codes::OUT_OF_RANGE,
        format!(
            "{n} tiles, past the {MAX_TILES} an image holds: {why} shown as its {lenses} lenses, \
             {lenses} tiles a time"
        ),
    )
    .at(arg)
    .valid(format!(
        "{} times at most for this file",
        MAX_TILES / lenses.max(1)
    ))
}

/// An output named for one format can't take the other.
fn check_output(out: &Path, format: Format) -> Result<(), ToolError> {
    let ext = out
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let named = match ext.as_deref() {
        Some("jpg" | "jpeg") => Format::Jpeg,
        Some("png") => Format::Png,
        _ => return Ok(()),
    };
    if named == format {
        return Ok(());
    }
    Err(
        bad("output", format!("is named for {}", named.name())).valid(format!(
            "format {}, or a name for {}",
            named.name(),
            format.name()
        )),
    )
}

/// The one GPU a process renders on (a1-plan section 6.2): made by the
/// first call that needs it, on `SPHERECUT_ADAPTER`'s choice, and made
/// again after it is lost.
static GPU: Mutex<Option<Arc<Gpu>>> = Mutex::new(None);

pub(crate) fn gpu() -> Result<Arc<Gpu>, ToolError> {
    let mut slot = GPU.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(g) = slot.as_ref().filter(|g| !g.is_lost()) {
        return Ok(g.clone());
    }
    let adapter = AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto);
    let g =
        Arc::new(still::gpu(&adapter, &still::Options::default()).map_err(|f| render_failed(&f))?);
    *slot = Some(g.clone());
    Ok(g)
}

/// Forget `g` when it is lost, so that the next call makes another.
fn forget_if_lost(g: &Arc<Gpu>) {
    if g.is_lost() {
        let mut slot = GPU.lock().unwrap_or_else(PoisonError::into_inner);
        if slot.as_ref().is_some_and(|s| Arc::ptr_eq(s, g)) {
            *slot = None;
        }
    }
}

/// A failure opening or probing the file, in look's words (doctor's too).
pub(crate) fn file_failed(f: &Failure) -> ToolError {
    let (code, message, next) = match f.code {
        contract::codes::NOT_EQUIRECT => (
            codes::NOT_EQUIRECT,
            "isn't a tagged equirect",
            "mode \"raw\" shows the picture as coded; assume_equirect: true renders a stitched \
             file without spherical metadata",
        ),
        "decode_failed" | "no_stream" => (codes::NO_VIDEO, "has no video stream", "probe it"),
        "no_decoder" => (
            codes::DECODE_FAILED,
            "has video this FFmpeg has no decoder for",
            "call doctor: it lists the decoders; spherecut doctor in a terminal says what to \
             install",
        ),
        "too_large" => (
            codes::DECODE_FAILED,
            "has a picture larger than Spherecut decodes",
            "a clip's files.proxy from probe",
        ),
        "unsupported_pixel_format" | "not_implemented" => (
            codes::DECODE_FAILED,
            "has video in a form Spherecut doesn't decode yet",
            "probe it with detail \"full\"",
        ),
        "hw_unsupported" | "hw_failed" | "hw_unavailable" => (
            codes::DECODE_FAILED,
            "failed to decode on the GPU",
            "call doctor",
        ),
        code => {
            let (code, message) = super::probe::words(code);
            (
                code,
                message,
                "probe it with detail \"full\" for FFmpeg's own words",
            )
        }
    };
    ToolError::new(code, message).at("file").next(next)
}

/// A failure at a time, the argument `arg`, in look's words. A stop is
/// the caller's to word.
pub(crate) fn time_failed(f: &Failure, arg: &str, info: &VideoStreamInfo) -> ToolError {
    match f.code {
        codes::OUT_OF_RANGE => {
            let mut e = ToolError::new(codes::OUT_OF_RANGE, "is past the end of the video").at(arg);
            if let Some(d) = info.duration {
                e = e.valid(format!("under {} s", seconds(d)));
            }
            e
        }
        "truncated" => ToolError::new(codes::DAMAGED, "the video is cut short before this time")
            .at(arg)
            .next("an earlier time"),
        "damaged" => ToolError::new(codes::DAMAGED, "the video is damaged at this time")
            .at(arg)
            .next("a time a few seconds away"),
        "io_error" => ToolError::new(codes::DAMAGED, "the file can't be read at this time")
            .at(arg)
            .next("a time a few seconds away"),
        codes::INTERNAL => ToolError::internal("a seek didn't land where it should").at(arg),
        _ => ToolError::new(
            codes::DECODE_FAILED,
            "the frame at this time doesn't decode",
        )
        .at(arg)
        .next("a time a few seconds away"),
    }
}

/// A GPU's failure, in look's words.
fn render_failed(f: &Failure) -> ToolError {
    match f.code {
        "no_gpu" => ToolError::new(
            codes::NO_GPU,
            "no GPU here, not even Mesa's software Vulkan (lavapipe)",
        )
        .next("ask the user to install mesa-vulkan-drivers; doctor says more"),
        "adapter_not_found" => {
            ToolError::new(codes::NO_GPU, "the GPU SPHERECUT_ADAPTER names isn't here")
                .next("ask the user to change SPHERECUT_ADAPTER or unset it")
        }
        "out_of_gpu_memory" => ToolError::new(codes::RENDER_FAILED, "the GPU ran out of memory")
            .at("size")
            .next("a smaller size, or fewer tiles"),
        _ => ToolError::new(codes::RENDER_FAILED, "the GPU failed to render a tile")
            .next("call again; doctor checks the GPU"),
    }
}

/// A stop, as the call's deadline or cancel has it, with how far it got.
fn halted(cx: &Ctx, done: usize, total: usize) -> ToolError {
    match cx.call.check() {
        Err(e) if e.code == codes::TIMED_OUT && total == 0 => e.next(FASTER),
        Err(e) if e.code == codes::TIMED_OUT => ToolError::new(
            codes::TIMED_OUT,
            format!("{} after {done} of {total} tiles", e.message),
        )
        .next(FASTER),
        Err(e) => e,
        Ok(()) => ToolError::new(codes::CANCELLED, "the call was stopped"),
    }
}

/// The video streams of the file, cover pictures aside, as raw shows them.
fn videos(probed: &still::Probed) -> Vec<StreamInfo> {
    probed
        .report
        .streams
        .iter()
        .filter(|s| {
            s.kind == StreamKind::Video && !s.disposition.iter().any(|d| d == "attached_pic")
        })
        .cloned()
        .collect()
}

/// `count` times spread evenly over `info`'s stream: by frame on a
/// constant-rate stream that says how many it has, else by time, the last
/// a moment before the end.
fn over_clip(count: u32, arg: &str, info: &VideoStreamInfo) -> Result<Vec<When>, ToolError> {
    let last = count.saturating_sub(1).max(1);
    let when = |spec| When {
        arg: arg.to_owned(),
        spec,
    };
    if let Timing::Constant(rate) = info.timing {
        let frames = info.frame_count.or_else(|| {
            let d = info.duration?;
            let n = d.as_rational().checked_mul(rate.as_rational()).ok()?;
            u64::try_from(n.round(Rounding::Ceil)).ok()
        });
        if let Some(n) = frames.filter(|&n| n > 0) {
            let (n, last) = (n - 1, u64::from(last));
            return Ok((0..u64::from(count))
                .map(|i| when(TimeSpec::Frame((n * i + last / 2) / last)))
                .collect());
        }
    }
    let Some(d) = info.duration else {
        return Err(bad(arg, "the video doesn't say how long it is")
            .next("give two times, the first and the last, for count to spread between"));
    };
    let end = Rational::new(BEFORE_END.0, BEFORE_END.1)
        .ok()
        .and_then(|e| d.as_rational().checked_sub(e).ok())
        .filter(|e| e.is_positive())
        .map_or(Time::ZERO, Time::seconds);
    Ok((0..count)
        .map(|i| when(TimeSpec::Time(lerp(Time::ZERO, end, i, last))))
        .collect())
}

/// The time `i / last` of the way from `a` to `b`: exact, or to the
/// microsecond where the fraction would overflow.
pub(crate) fn lerp(a: Time, b: Time, i: u32, last: u32) -> Time {
    let exact = || {
        let f = Rational::new(i64::from(i), i64::from(last))?;
        let d = b
            .as_rational()
            .checked_sub(a.as_rational())?
            .checked_mul(f)?;
        a.as_rational().checked_add(d).map(Time::seconds)
    };
    exact().unwrap_or_else(|_| {
        let s =
            a.to_secs_f64() + (b.to_secs_f64() - a.to_secs_f64()) * f64::from(i) / f64::from(last);
        Rational::new((s * 1e6).round() as i64, 1_000_000).map_or(a, Time::seconds)
    })
}

/// `count` times spread evenly from `a` to `b`, both included.
fn between(count: u32, a: &When, b: &When, info: &VideoStreamInfo) -> Result<Vec<When>, ToolError> {
    let as_time = |w: &When| match w.spec {
        TimeSpec::Time(t) => Ok(t),
        TimeSpec::Frame(n) => info
            .frame_rate()
            .and_then(|r| FrameTime::at(r, n).ok())
            .map(|f| f.time)
            .ok_or_else(|| {
                bad(
                    &w.arg,
                    "count spreads times, not frames, on a video whose frame rate varies",
                )
                .valid("a time in seconds")
            }),
    };
    let (ta, tb) = (as_time(a)?, as_time(b)?);
    if tb <= ta {
        return Err(bad(
            &b.arg,
            "must come after times[0], for count to spread between them",
        ));
    }
    let last = count.saturating_sub(1).max(1);
    Ok((0..count)
        .map(|i| When {
            arg: "count".into(),
            spec: TimeSpec::Time(lerp(ta, tb, i, last)),
        })
        .collect())
}

/// Whether `w` is past what the stream says it holds, before any seek.
fn check_time(w: &When, info: &VideoStreamInfo) -> Result<(), ToolError> {
    match w.spec {
        TimeSpec::Time(t) => match info.duration {
            Some(d) if t >= d => Err(ToolError::new(
                codes::OUT_OF_RANGE,
                "is past the end of the video",
            )
            .at(&w.arg)
            .valid(format!("under {} s", seconds(d)))),
            _ => Ok(()),
        },
        TimeSpec::Frame(n) => match info.frame_count {
            Some(c) if n >= c => Err(ToolError::new(
                codes::OUT_OF_RANGE,
                format!("the video has {c} frames"),
            )
            .at(&w.arg)
            .valid(format!("0f to {}f", c.saturating_sub(1)))),
            _ => Ok(()),
        },
    }
}

/// Seconds into the clip, near enough to sort times by.
fn order(spec: TimeSpec, info: &VideoStreamInfo) -> f64 {
    match spec {
        TimeSpec::Time(t) => t.to_secs_f64(),
        TimeSpec::Frame(n) => {
            let rate = match info.timing {
                Timing::Constant(r) => Some(r),
                Timing::Variable { average } => average,
            };
            n as f64 / rate.map_or(30.0, |r| r.to_f64())
        }
    }
}

/// Look's words for a still's warning: Spherecut's own words are kept,
/// and the rest, whose messages can quote the file, are said by code.
/// `warnings` in look's words, each once.
pub(crate) fn warnings_json(warnings: &[Warning]) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    warnings
        .iter()
        .map(warning)
        .filter(|w| seen.insert(w.clone()))
        .map(|(code, message)| json!({"code": code, "message": message}))
        .collect()
}

fn warning(w: &Warning) -> (&'static str, String) {
    if contract::codes::warnings::ALL.contains(&w.code)
        || [STREAMS_LEFT_OUT, NO_CALIBRATION, NOT_STITCHABLE].contains(&w.code)
    {
        return (w.code, w.message.clone());
    }
    let message = match w.code {
        "truncated" => "the file is cut short: probe says where",
        "io_error" => "parts of the file couldn't be read",
        _ => "the file is damaged in places: probe with detail \"full\" says where",
    };
    (w.code, message.into())
}

/// `img` letterboxed into a `tile`: its top left, and its size there.
fn fit(size: (u32, u32), tile: (u32, u32)) -> ((u32, u32), (u32, u32)) {
    let s = (f64::from(tile.0) / f64::from(size.0.max(1)))
        .min(f64::from(tile.1) / f64::from(size.1.max(1)));
    let w = ((f64::from(size.0) * s).round() as u32).clamp(1, tile.0);
    let h = ((f64::from(size.1) * s).round() as u32).clamp(1, tile.1);
    (((tile.0 - w) / 2, (tile.1 - h) / 2), (w, h))
}

/// The encoded image.
struct Encoded {
    bytes: Vec<u8>,
    /// JPEG's quantizer scale.
    quality: Option<u8>,
}

/// The base64 length of `n` bytes.
fn b64_len(n: usize) -> usize {
    n.div_ceil(3) * 4
}

/// `canvas` as `format`; inline, within `budget` bytes of base64: JPEG's
/// quantizer rises from [`JPEG_QSCALE`] until it fits, up to
/// [`JPEG_QSCALE_MAX`] (amendment 19).
fn encode(canvas: Canvas, format: Format, budget: Option<usize>) -> Result<Encoded, ToolError> {
    let over = |n: usize, budget: usize| {
        ToolError::new(
            codes::IMAGE_TOO_LARGE,
            format!(
                "the image would take {} KB of base64, past the {} KB a result may carry",
                n.div_ceil(1000),
                budget / 1000
            ),
        )
        .at("size")
        .next(
            "a smaller size or fewer tiles; output, a new file under the write root; or ask \
             the user to raise --image-budget-kb",
        )
    };
    match format {
        Format::Png => {
            let bytes = canvas
                .into_image()
                .to_png()
                .map_err(|e| ToolError::internal(format!("PNG: {e}")))?;
            if let Some(b) = budget
                && b64_len(bytes.len()) > b
            {
                return Err(over(b64_len(bytes.len()), b).at("format").next(
                    "format \"jpeg\", a smaller size, or output, a new file under the write root",
                ));
            }
            Ok(Encoded {
                bytes,
                quality: None,
            })
        }
        Format::Jpeg => {
            let steps = [3u8, 4, 5, 6, 8, 10, 12]
                .into_iter()
                .filter(|q| (JPEG_QSCALE..=JPEG_QSCALE_MAX).contains(q));
            let mut last = 0;
            for q in steps {
                let bytes = spherecut_media::encode::encode_jpeg(
                    canvas.rgb(),
                    canvas.width,
                    canvas.height,
                    q,
                )
                .map_err(|e| {
                    tracing::warn!("look: JPEG: {e}");
                    ToolError::new(codes::RENDER_FAILED, "FFmpeg's JPEG encoder failed")
                        .at("format")
                        .next("format \"png\"")
                })?;
                last = b64_len(bytes.len());
                match budget {
                    Some(b) if last > b => continue,
                    _ => {
                        return Ok(Encoded {
                            bytes,
                            quality: Some(q),
                        });
                    }
                }
            }
            Err(over(last, budget.unwrap_or(0)))
        }
    }
}

/// A tile's first label line: `12.512s f375`.
pub(crate) fn when_label(t: &FrameTime) -> String {
    match t.frame {
        Some(n) => format!("{}s f{n}", seconds(t.time)),
        None => format!("{}s", seconds(t.time)),
    }
}

pub fn run(req: Request, cx: &Ctx) -> Result<(Value, Vec<rpc::Image>), ToolError> {
    let file = match (&req.file, &req.project) {
        (Some(_), Some(_)) => {
            return Err(bad("project", "can't come with file").valid("file, or project, not both"));
        }
        (None, None) => {
            return Err(
                bad("file", "is missing").valid("a video as file, or a .spherecut file as project")
            );
        }
        (None, Some(p)) => return run_project(&req, p, cx),
        (Some(f), None) => f.clone(),
    };
    let plan = plan(&req, cx)?;
    cx.call.check()?;
    let opened = cx.roots.open_file("file", &file)?;
    let stop = still::Stop::new(cx.call.token(), cx.call.interrupt());
    let mut warnings: Vec<Warning> = Vec::new();
    let stopped = |f: &Failure| f.code == codes::CANCELLED;
    let failed = |f: Failure| {
        if stopped(&f) {
            halted(cx, 0, 0)
        } else {
            file_failed(&f)
        }
    };
    let report = still::probe_report(opened.source(), &stop).map_err(failed)?;
    // A camera's pair of lenses (M3.7): stitched when its calibration
    // reads, else shown as its lenses, raw. raw and assume_equirect read
    // it as any file.
    let pair = !req.assume_equirect
        && req.mode != Mode::Raw
        && report
            .camera
            .as_ref()
            .is_some_and(|c| c.layout == CameraLayout::Insta360DualFisheye);
    let stitched = pair && still::pair_reads(&report);
    // Seam measures a stitch, and never falls back to raw.
    if req.mode == Mode::Seam && !stitched {
        return Err(seam_unmeasured(&report, pair));
    }
    let mode = if pair && !stitched {
        warnings.push(match still::pair_refused(&report) {
            Some(why) => Warning::new(
                NOT_STITCHABLE,
                format!("the file is {}", still::insta360_refused(why)),
            ),
            None => Warning::new(
                NO_CALIBRATION,
                format!("the file is {}", still::INSTA360_NO_CALIBRATION),
            ),
        });
        Mode::Raw
    } else {
        req.mode
    };
    let opts = still::Options {
        // The equirect check is mode's: raw renders anything.
        equirect: req.assume_equirect || mode == Mode::Raw,
        ..still::Options::default()
    };
    let gpu = gpu()?;
    let mut source = if stitched {
        let pair = Still::open_pair(
            opened.source(),
            &report,
            Some(&gpu),
            &opts,
            &still::PairOptions::default(),
            &stop,
            &mut warnings,
        )
        .map_err(failed)?;
        Opened::Pair(Box::new(pair))
    } else {
        let probed = still::probed(report, &opts, &stop, &mut warnings).map_err(failed)?;
        let streams = match mode {
            Mode::Raw => {
                let all = videos(&probed);
                if all.len() > RAW_STREAMS {
                    warnings.push(Warning::new(
                        STREAMS_LEFT_OUT,
                        format!(
                            "the file has {} video streams: raw shows the first {RAW_STREAMS}",
                            all.len()
                        ),
                    ));
                }
                all.into_iter().take(RAW_STREAMS).collect()
            }
            _ => vec![probed.stream.clone()],
        };
        // The tiles the mode draws, a time each stream's, counted before
        // the stills open: a pair that isn't stitched, with no
        // calibration or of a camera the table refuses, draws its lenses
        // for each time, more than the plan counted for its mode.
        let tiles = plan.times.len() * streams.len();
        if tiles > MAX_TILES {
            return Err(if mode == req.mode {
                too_many(tiles, plan.tiles_arg)
            } else {
                lenses_too_many(
                    tiles,
                    streams.len(),
                    plan.tiles_arg,
                    still::pair_refused(&probed.report),
                )
            });
        }
        let mut stills = Vec::with_capacity(streams.len());
        for s in streams {
            let p = still::Probed {
                report: probed.report.clone(),
                stream: s,
            };
            let opened_still =
                Still::open(opened.source(), &p, Some(&gpu), &opts, &stop, &mut warnings)
                    .map_err(failed)?;
            stills.push(opened_still);
        }
        if stills.is_empty() {
            return Err(ToolError::new(codes::NO_VIDEO, "has no video stream").at("file"));
        }
        Opened::Streams(stills)
    };
    let info = source.info().clone();
    let whens = match &plan.times {
        Times::Given(w) => w.clone(),
        Times::Spread { arg, count, ends } => match ends {
            Some((a, b)) => between(*count, a, b, &info)?,
            None => over_clip(*count, arg, &info)?,
        },
    };
    for w in &whens {
        check_time(w, &info)?;
    }

    // The tiles, in the order the request lists them.
    let mut tiles = Vec::new();
    for t in 0..whens.len() {
        match mode {
            Mode::View => tiles.extend(plan.cameras.iter().map(|&c| Tile {
                time: t,
                shows: Shows::Camera(c),
            })),
            Mode::Cube => tiles.extend((0..FACES.len()).map(|f| Tile {
                time: t,
                shows: Shows::Face(f),
            })),
            Mode::Sphere => tiles.push(Tile {
                time: t,
                shows: Shows::Equirect { labelled: true },
            }),
            Mode::Sheet => tiles.push(Tile {
                time: t,
                shows: match plan.cameras.first() {
                    Some(&c) => Shows::Camera(c),
                    None => Shows::Equirect { labelled: false },
                },
            }),
            Mode::Raw => tiles.extend((0..source.streams()).map(|s| Tile {
                time: t,
                shows: Shows::Stream(s),
            })),
            // Place by place, each place's lenses before their
            // difference: the order `seam_time` draws them in.
            Mode::Seam => tiles.extend((0..SEAM_PLACES.len()).flat_map(|place| {
                (0..SEAM_SHOWS.len()).map(move |show| Tile {
                    time: t,
                    shows: Shows::Seam { place, show },
                })
            })),
        }
    }
    if tiles.len() > MAX_TILES {
        return Err(too_many(tiles.len(), plan.tiles_arg));
    }
    let (aspect, target) = match (mode, plan.cameras.is_empty()) {
        (Mode::Cube | Mode::Seam, _) => (1.0, SCREEN),
        (Mode::Sphere, _) => (2.0, 2.0),
        (Mode::Sheet, true) => (2.0, SCREEN),
        (Mode::Raw, _) => {
            let (w, h) = info.size;
            (f64::from(w.max(1)) / f64::from(h.max(1)), SCREEN)
        }
        _ => (VIEW_ASPECT, SCREEN),
    };
    let n = tiles.len() as u32;
    let Some(layout) = picture::layout(n, aspect, plan.edge, target) else {
        let most = picture::most_tiles(aspect, plan.edge, target, MAX_TILES as u32);
        return Err(ToolError::new(
            codes::OUT_OF_RANGE,
            format!(
                "{n} tiles don't fit at size {}: a tile would be under {} pixels wide",
                plan.edge,
                crate::limits::MIN_TILE_WIDTH
            ),
        )
        .at("size")
        .valid(if most == 0 {
            "a larger size".to_owned()
        } else {
            format!("{most} tiles at most at this size")
        })
        .next("a larger size, or fewer times or views"));
    };

    let mut canvas = Canvas::new(layout.size.0, layout.size.1);
    let mut entries: Vec<Option<Value>> = vec![None; tiles.len()];
    let total = tiles.len();
    let mut done = 0;
    let mut order_of: Vec<usize> = (0..whens.len()).collect();
    order_of.sort_by(|&a, &b| order(whens[a].spec, &info).total_cmp(&order(whens[b].spec, &info)));
    // The frames of the last time decoded, for a repeat.
    let mut last: Option<(TimeSpec, Frames)> = None;
    // Mode seam's numbers, a time each, in the request's order.
    let mut seams: Vec<Option<Value>> = vec![None; whens.len()];
    for t in order_of {
        let w = &whens[t];
        let at_time = |f: Failure, info: &VideoStreamInfo| {
            if stopped(&f) {
                halted(cx, done, total)
            } else {
                time_failed(&f, &w.arg, info)
            }
        };
        let decoded = match last.take() {
            Some((spec, d)) if spec == w.spec => d,
            _ => match &mut source {
                Opened::Streams(stills) => {
                    let mut d = Vec::with_capacity(stills.len());
                    for s in stills.iter_mut() {
                        cx.call.check().map_err(|_| halted(cx, done, total))?;
                        let frame = s
                            .seek(w.spec, req.seek.mode(), &mut warnings)
                            .map_err(|f| at_time(f, s.info()))?;
                        d.push(frame);
                    }
                    Frames::Streams(d)
                }
                // Both lenses at one time; with seek "keyframe", track 0's
                // keyframe and track 1's frame at its time.
                Opened::Pair(pair) => {
                    cx.call.check().map_err(|_| halted(cx, done, total))?;
                    let d = pair
                        .seek(w.spec, req.seek.mode(), &mut warnings)
                        .map_err(|f| at_time(f, pair.lens(0).info()))?;
                    Frames::Pair(d)
                }
            },
        };
        if mode == Mode::Seam {
            let (Opened::Pair(pair), Frames::Pair(d)) = (&mut source, &decoded) else {
                return Err(ToolError::internal("a seam's frames aren't a pair's"));
            };
            cx.call.check().map_err(|_| halted(cx, done, total))?;
            let at = SeamAt {
                first: seam_first(&tiles, t)?,
                label: when_label(&d.shown),
                arg: &w.arg,
            };
            let mut tick = || {
                done += 1;
                cx.call.progress(done as f64, Some(total as f64), None);
                cx.call.check().map_err(|_| halted(cx, done, total))
            };
            let drawn = seam_time(&mut canvas, &layout, &at, pair, d, &mut tick)
                .inspect_err(|_| forget_if_lost(&gpu))?;
            for (i, mut entry) in (at.first..).zip(drawn.tiles) {
                pair_times(&mut entry, pair, d)?;
                entries[i] = Some(entry);
            }
            seams[t] = Some(json!({"time": d.shown, "seam": drawn.seam}));
        } else {
            for (i, tile) in tiles.iter().enumerate().filter(|(_, tile)| tile.time == t) {
                cx.call.check().map_err(|_| halted(cx, done, total))?;
                let entry = draw(&mut canvas, &layout, i, tile, &mut source, &decoded)
                    .inspect_err(|_| forget_if_lost(&gpu))?;
                entries[i] = Some(entry);
                done += 1;
                cx.call.progress(done as f64, Some(total as f64), None);
            }
        }
        last = Some((w.spec, decoded));
    }
    drop(source);

    let (image, images) = deliver(canvas, req.format, req.output.as_deref(), cx)?;
    let warnings = warnings_json(&warnings);
    let mut result = json!({
        "file": text::field(&file.to_string_lossy()),
        "mode": mode.name(),
        "seek": req.seek.name(),
        "tiles": entries.into_iter().flatten().collect::<Vec<_>>(),
        "image": image,
        "warnings": warnings,
    });
    if mode == Mode::Seam {
        result["seams"] = json!(seams.into_iter().flatten().collect::<Vec<_>>());
    }
    // A fallback's reason can carry FFmpeg's words.
    text::untrusted_under(&mut result, "reason");
    Ok((result, images))
}

/// look with `project` (a2-plan 7.2, D59): the frames a render of it
/// makes at the times, in the render's time, each rendered as the export
/// renders it (its views, its blur, its filter) at the tile's size. The
/// source's modes and cameras are refused: a look at the media file
/// shows the source.
fn run_project(
    req: &Request,
    path: &Path,
    cx: &Ctx,
) -> Result<(Value, Vec<rpc::Image>), ToolError> {
    if !matches!(req.mode, Mode::View | Mode::Sheet | Mode::Seam) {
        return Err(bad(
            "mode",
            format!(
                "{} shows the source, and project the render",
                req.mode.name()
            ),
        )
        .valid("view, sheet or seam")
        .next("look at the project's media file to see the source"));
    }
    let given = [
        ("view", req.view.is_some()),
        ("views", req.views.is_some()),
        ("seek", req.seek != Seek::Exact),
        ("assume_equirect", req.assume_equirect),
    ];
    if let Some((arg, _)) = given.into_iter().find(|(_, g)| *g) {
        return Err(bad(
            arg,
            "isn't used with project: the project says how a frame is rendered",
        )
        .next("look at the project's media file for another view"));
    }
    let plan = plan(req, cx)?;
    cx.call.check()?;
    let loaded = sequence::load(cx, "project", path)?;
    // The render's frames, the saved In to Out when it takes them (the
    // M5.9 review's third finding).
    let frames = sequence::Frames::new(&loaded.project, None, "project")?;
    if req.mode == Mode::Seam {
        return seam_project(req, path, &plan, &loaded, frames, cx);
    }
    let aspect = frames.aspect();
    let n = plan.times.len() as u32;
    let Some(layout) = picture::layout(n, aspect, plan.edge, SCREEN) else {
        return Err(ToolError::new(
            codes::OUT_OF_RANGE,
            format!("{n} tiles don't fit at size {}", plan.edge),
        )
        .at("size")
        .next("a larger size, or fewer times"));
    };

    let gpu = gpu()?;
    let stop = still::Stop::new(cx.call.token(), cx.call.interrupt());
    let mut warnings: Vec<Warning> = Vec::new();
    warnings.extend(sequence::range_unused(&loaded.project));
    let stopped = |f: &Failure| f.code == codes::CANCELLED;
    let failed = |f: &Failure| {
        if stopped(f) {
            halted(cx, 0, 0)
        } else {
            file_failed(f).at("project")
        }
    };
    let mut renderers = sequence::Renderers::open(
        &loaded,
        &frames.media(),
        "project",
        &gpu,
        &stop,
        &mut warnings,
    )
    .map_err(|u| match u {
        sequence::Unopened::Refused(e) => e,
        sequence::Unopened::Failed(f) => failed(&f),
    })?;
    // A camera's pair's frames end where the pair does, as the export's
    // (the M3.11 review's R6): its times are resolved on those.
    let frames = renderers
        .ended(
            frames,
            &loaded,
            "project",
            "project",
            &gpu,
            &stop,
            &mut warnings,
        )
        .map_err(|u| match u {
            sequence::Unopened::Refused(e) => e,
            sequence::Unopened::Failed(f) => failed(&f),
        })?;
    let ns = render_frames(&plan.times, &frames)?;
    let mut canvas = Canvas::new(layout.size.0, layout.size.1);
    let mut entries: Vec<Option<Value>> = vec![None; ns.len()];
    let mut order: Vec<usize> = (0..ns.len()).collect();
    order.sort_by_key(|&i| ns[i]);
    let total = ns.len();
    let mut last_decoded: Option<(u64, sequence::Decoded)> = None;
    for (done, i) in order.into_iter().enumerate() {
        cx.call.check().map_err(|_| halted(cx, done, total))?;
        let k = ns[i];
        let (x, y) = layout.origin(i);
        let (row, column) = layout.cell(i);
        let at = (x, y + layout.band);
        let views = frames.views(&loaded.project, k, layout.tile);
        // A frame in a gap is black, as the export's; any other, its
        // clip's media at the time it shows.
        let (img, source) = match frames.source(k) {
            None => (sequence::black(layout.tile, Depth::Eight), None),
            Some((media, t)) => {
                let renderer = renderers.get(media)?;
                let decoded = match last_decoded.take() {
                    Some((m, d)) if m == k => d,
                    _ => renderer.seek(t, &mut warnings).map_err(|f| {
                        if stopped(&f) {
                            halted(cx, done, total)
                        } else {
                            time_failed(&f, &format!("times[{i}]"), renderer.info())
                        }
                    })?,
                };
                let img = renderer
                    .render(&decoded, &views, Depth::Eight)
                    .map_err(|f| render_failed(&f))
                    .inspect_err(|_| forget_if_lost(&gpu))?;
                let source = decoded.shown;
                last_decoded = Some((k, decoded));
                (img, Some(source))
            }
        };
        canvas.put(at.0, at.1, &img);
        let shown = FrameTime {
            time: frames.shown(k),
            frame: Some(k),
        };
        picture::caption(
            &mut canvas,
            (x, y),
            layout.tile.0,
            layout.scale,
            [&when_label(&shown), "render"],
        );
        let mut entry = json!({
            "index": i,
            "row": row,
            "column": column,
            "rect": [at.0, at.1, layout.tile.0, layout.tile.1],
            "time": shown,
            "source": source,
        });
        if views.views.len() > 1 {
            entry["blur_views"] = json!(views.views.len());
        }
        entries[i] = Some(entry);
        cx.call
            .progress((done + 1) as f64, Some(total as f64), None);
    }
    drop(renderers);

    let (image, images) = deliver(canvas, req.format, req.output.as_deref(), cx)?;
    let mut result = json!({
        "project": text::field(&path.to_string_lossy()),
        "mode": req.mode.name(),
        "frames": frames.count(),
        "tiles": entries.into_iter().flatten().collect::<Vec<_>>(),
        "image": image,
        "warnings": warnings_json(&warnings),
    });
    text::untrusted_under(&mut result, "reason");
    Ok((result, images))
}

/// The render's frames `times` name, a time each, on `frames`, which end
/// where a camera's pair does: given times as they are, or `count`
/// spread evenly from the first to the last, both included.
fn render_frames(times: &Times, frames: &sequence::Frames) -> Result<Vec<u64>, ToolError> {
    let last = frames.count() - 1;
    let valid = || {
        format!(
            "0 to {} s, or frames 0f to {last}f: the render's time",
            seconds(frames.duration())
        )
    };
    let frame = |w: &When| {
        frames.at(w.spec).ok_or_else(|| {
            ToolError::new(codes::OUT_OF_RANGE, "is past the end of the render")
                .at(&w.arg)
                .valid(valid())
        })
    };
    Ok(match times {
        Times::Given(ws) => ws.iter().map(frame).collect::<Result<_, _>>()?,
        Times::Spread { count, ends, .. } => {
            let (a, b) = match ends {
                Some((a, b)) => (frame(a)?, frame(b)?),
                None => (0, last),
            };
            if b < a {
                return Err(bad("times", "the last comes before the first")
                    .valid("the first time, then the last"));
            }
            let steps = u64::from(count.saturating_sub(1).max(1));
            (0..u64::from(*count))
                .map(|i| a + ((b - a) * i + steps / 2) / steps)
                .collect()
        }
    })
}

/// look with `project` in mode seam (M3 plan 14): the project's own
/// pair, so that its tune and gains are the project's and a `set_stitch`
/// saved by edit is seen at the next look. The pair is opened as
/// `sequence::Renderer::open` opens it, its steps repeated here since a
/// renderer renders the export's views, not lenses: the file probed and
/// refused where the export refuses it (`sequence::refuse`), then its
/// lenses opened by [`Still::open_project_pair`] with the source's rig and
/// gains, a pair whose lenses the frame lock refuses refused at `project`
/// in the export's words, the media named by id; and the frames ended
/// where the pair ends (`spherecut_export::plan::pair_end`). A project of
/// one equirect has no pair to measure, and is refused at `mode`. Each
/// time is the render's frame, decoded at its media time exactly, and its
/// twelve tiles and seam are [`seam_time`]'s, as a file's are: each tile
/// and seam with its `time`, the render's, and its `source`, the media's.
fn seam_project(
    req: &Request,
    path: &Path,
    plan: &Plan,
    loaded: &sequence::Loaded,
    frames: sequence::Frames,
    cx: &Ctx,
) -> Result<(Value, Vec<rpc::Image>), ToolError> {
    // The seam of one clip's pair: a longer sequence isn't measured here.
    let loaded = loaded.one("project", "look's seam mode")?;
    let gpu = gpu()?;
    let stop = still::Stop::new(cx.call.token(), cx.call.interrupt());
    let mut warnings: Vec<Warning> = Vec::new();
    let stopped = |f: &Failure| f.code == codes::CANCELLED;
    let failed = |f: &Failure| {
        if stopped(f) {
            halted(cx, 0, 0)
        } else {
            file_failed(f).at("project")
        }
    };
    let src = loaded.opened.source();
    let report = still::probe_report(src, &stop).map_err(|f| failed(&f))?;
    sequence::refuse("project", &loaded.media, &report)?;
    let source = match &loaded.media.source {
        MediaSource::DualFisheye(source) => source,
        MediaSource::Equirect {} => {
            return Err(bad(
                "mode",
                "the project's media is one equirect picture, not a camera's pair of lenses: \
                 seam measures where a camera's two lenses meet",
            )
            .valid("a project of a camera's two-lens file")
            .next("look at the project with mode view or sheet"));
        }
        // `load` refuses it, and `refuse` again.
        MediaSource::EacPair(_) => return Err(ToolError::internal("a GoPro pair got past load")),
    };
    let mut pair = Still::open_project_pair(
        src,
        &report,
        Some(&gpu),
        &still::Options::default(),
        source,
        &stop,
        &mut warnings,
    )
    .map_err(|u| match u {
        PairUnopened::Refused(r) => ToolError::new(
            r.code(),
            r.message(Path::new(&sequence::media_named(loaded.media.id))),
        )
        .at("project")
        .next("look at the file itself with mode \"raw\""),
        PairUnopened::Failed(f) => failed(&f),
    })?;
    let end = spherecut_export::plan::pair_end([pair.lens(0).info(), pair.lens(1).info()])
        .map(|(_, end)| end);
    let frames = frames.ended(&|_| end, "project")?;
    let ns = render_frames(&plan.times, &frames)?;
    let n = (ns.len() * SEAM_TILES) as u32;
    let Some(layout) = picture::layout(n, 1.0, plan.edge, SCREEN) else {
        return Err(ToolError::new(
            codes::OUT_OF_RANGE,
            format!("{n} tiles don't fit at size {}", plan.edge),
        )
        .at("size")
        .next("a larger size, or fewer times"));
    };

    let mut canvas = Canvas::new(layout.size.0, layout.size.1);
    let mut entries: Vec<Option<Value>> = vec![None; n as usize];
    let mut seams: Vec<Option<Value>> = vec![None; ns.len()];
    let mut order: Vec<usize> = (0..ns.len()).collect();
    order.sort_by_key(|&i| ns[i]);
    let total = n as usize;
    let mut done = 0;
    let mut last: Option<(u64, DecodedPair)> = None;
    for i in order {
        cx.call.check().map_err(|_| halted(cx, done, total))?;
        let k = ns[i];
        let arg = format!("times[{i}]");
        let d = match last.take() {
            Some((m, d)) if m == k => d,
            _ => pair
                .seek(
                    TimeSpec::Time(frames.source(k).map_or(Time::ZERO, |(_, t)| t)),
                    SeekMode::Exact,
                    &mut warnings,
                )
                .map_err(|f| {
                    if stopped(&f) {
                        halted(cx, done, total)
                    } else {
                        time_failed(&f, &arg, pair.lens(0).info())
                    }
                })?,
        };
        let shown = FrameTime {
            time: frames.shown(k),
            frame: Some(k),
        };
        let at = SeamAt {
            first: i * SEAM_TILES,
            label: when_label(&shown),
            arg: &arg,
        };
        let mut tick = || {
            done += 1;
            cx.call.progress(done as f64, Some(total as f64), None);
            cx.call.check().map_err(|_| halted(cx, done, total))
        };
        let drawn = seam_time(&mut canvas, &layout, &at, &mut pair, &d, &mut tick)
            .inspect_err(|_| forget_if_lost(&gpu))?;
        for (j, mut entry) in (at.first..).zip(drawn.tiles) {
            entry["time"] = json!(shown);
            entry["source"] = json!(d.shown);
            entries[j] = Some(entry);
        }
        seams[i] = Some(json!({"time": shown, "source": d.shown, "seam": drawn.seam}));
        last = Some((k, d));
    }
    drop(pair);

    let (image, images) = deliver(canvas, req.format, req.output.as_deref(), cx)?;
    let mut result = json!({
        "project": text::field(&path.to_string_lossy()),
        "mode": req.mode.name(),
        "frames": frames.count(),
        "tiles": entries.into_iter().flatten().collect::<Vec<_>>(),
        "seams": seams.into_iter().flatten().collect::<Vec<_>>(),
        "image": image,
        "warnings": warnings_json(&warnings),
    });
    text::untrusted_under(&mut result, "reason");
    Ok((result, images))
}

/// `canvas` encoded as `format`, inline within the image budget or
/// written to `output` beneath the write root: the response's `image`,
/// and the image to send with it.
pub(crate) fn deliver(
    canvas: Canvas,
    format: Format,
    output: Option<&Path>,
    cx: &Ctx,
) -> Result<(Map<String, Value>, Vec<rpc::Image>), ToolError> {
    let budget = output.is_none().then_some(cx.image_budget);
    let (width, height) = (canvas.width, canvas.height);
    let encoded = encode(canvas, format, budget)?;
    let mut image = Map::new();
    image.insert("width".into(), json!(width));
    image.insert("height".into(), json!(height));
    image.insert("format".into(), json!(format.name()));
    image.insert("bytes".into(), json!(encoded.bytes.len()));
    if let Some(q) = encoded.quality {
        image.insert("quality".into(), json!(q));
    }
    let mut images = Vec::new();
    match output {
        Some(out) => {
            let mut file = cx.roots.create("output", out)?;
            let wrote = file.write_all(&encoded.bytes).and_then(|()| file.keep());
            if let Err(e) = wrote {
                tracing::warn!("look: writing the output: {e}");
                return Err(
                    ToolError::new(codes::WRITE_REFUSED, "couldn't be written in full")
                        .at("output")
                        .next("is the disk full? The partial file was removed"),
                );
            }
            image.insert("path".into(), json!(text::field(&out.to_string_lossy())));
        }
        None => images.push(rpc::Image {
            mime: format.mime(),
            data: encoded.bytes,
        }),
    }
    Ok((image, images))
}

/// Draw tile `i` of `layout`, its label and its picture, from `decoded`
/// (one frame a still, or the pair's two); its entry in the response.
fn draw(
    canvas: &mut Canvas,
    layout: &Layout,
    i: usize,
    tile: &Tile,
    source: &mut Opened<'_>,
    decoded: &Frames,
) -> Result<Value, ToolError> {
    let (row, column) = layout.cell(i);
    let (x, y) = layout.origin(i);
    let at = (x, y + layout.band);
    let size = layout.tile;
    let mut entry = json!({
        "index": i,
        "row": row,
        "column": column,
        // The tile's picture in the image, below its label.
        "rect": [at.0, at.1, size.0, size.1],
    });
    let (shown, line2) = match (source, decoded) {
        (Opened::Streams(stills), Frames::Streams(d)) => {
            still_tile(canvas, at, size, tile, stills, d, &mut entry)?
        }
        (Opened::Pair(pair), Frames::Pair(d)) => {
            pair_tile(canvas, at, size, tile, pair, d, &mut entry)?
        }
        _ => return Err(ToolError::internal("a tile's frames aren't its file's")),
    };
    picture::caption(
        canvas,
        (x, y),
        size.0,
        layout.scale,
        [&when_label(&shown), &line2],
    );
    Ok(entry)
}

/// How look renders a tile's picture as `draw` asks.
fn look_as(draw: Draw) -> still::Look {
    still::Look {
        draw,
        filter: Filter::Isotropic,
        depth: Depth::Eight,
    }
}

/// [`draw`]'s picture of a file opened a still a stream, at `at` and
/// `size`, with its entry's fields; the time it shows and its label's
/// second line.
fn still_tile(
    canvas: &mut Canvas,
    at: (u32, u32),
    size: (u32, u32),
    tile: &Tile,
    stills: &mut [Still<'_>],
    decoded: &[Decoded],
    entry: &mut Value,
) -> Result<(FrameTime, String), ToolError> {
    let render = |s: &mut Still<'_>, d: &Decoded, cam: &Camera, size, draw| {
        s.render(d, &[cam.params()], size, look_as(draw))
            .map_err(|f| render_failed(&f))
    };
    let stream = match tile.shows {
        Shows::Stream(k) => k,
        _ => 0,
    };
    let (Some(s), Some(d)) = (stills.get_mut(stream), decoded.get(stream)) else {
        return Err(ToolError::internal("a tile without its stream"));
    };
    entry["time"] = json!(d.shown);
    entry["requested"] = json!(d.requested);
    let line2 = match tile.shows {
        Shows::Camera(cam) => {
            let img = render(s, d, &cam, size, Draw::View)?;
            canvas.put(at.0, at.1, &img);
            entry["view"] = cam.json();
            cam.label()
        }
        Shows::Face(f) => {
            let (name, yaw, pitch) = FACES[f];
            let cam = Camera::face(yaw, pitch);
            let img = render(s, d, &cam, size, Draw::View)?;
            canvas.put(at.0, at.1, &img);
            entry["face"] = json!(name);
            entry["view"] = cam.json();
            name.to_owned()
        }
        Shows::Equirect { labelled } => {
            let [u0, v0, u1, v1] = s.placement().cover();
            let (w, h) = (f64::from(size.0), f64::from(size.1));
            let sub = (
                (((u1 - u0) * w).round() as u32).clamp(1, size.0),
                (((v1 - v0) * h).round() as u32).clamp(1, size.1),
            );
            let img: Image = render(s, d, &Camera::face(0.0, 0.0), sub, Draw::Eye)?;
            canvas.put(
                at.0 + (u0 * w).round() as u32,
                at.1 + (v0 * h).round() as u32,
                &img,
            );
            let alpha = if labelled { 0.5 } else { 0.25 };
            picture::grid(canvas, at, size, alpha, labelled);
            "equirect".to_owned()
        }
        Shows::Stream(_) => {
            let index = s.stream().index;
            let (off, fitted) = fit(s.info().size, size);
            let img = render(s, d, &Camera::face(0.0, 0.0), fitted, Draw::Coded)?;
            canvas.put(at.0 + off.0, at.1 + off.1, &img);
            entry["stream"] = json!(index);
            format!("stream {index}")
        }
        Shows::Seam { .. } => return Err(ToolError::internal("a seam tile of a still")),
    };
    entry["decode"] = serde_json::to_value(s.decode_info(d))
        .map_err(|e| ToolError::internal(format!("decode info: {e}")))?;
    Ok((d.shown, line2))
}

/// [`draw`]'s picture of a camera's pair, stitched on the GPU through
/// [`StillPair::render`], one view a tile: a view's or a cube face's
/// camera, or the whole sphere as equirect, yaw 0 at the centre, which
/// under [`STITCH_MIN_WIDTH`] pixels wide is rendered a whole number of
/// times larger, at that width or more, and scaled down by area
/// ([`picture::shrink`]): the margin the seam leaves grows with the
/// footprint's LOD, so that an equirect coarser than about 2.5° a pixel
/// has pixels at the seam that no lens covers (amendment 5). The entry's
/// `decode` is track 0's, as frame's is.
fn pair_tile(
    canvas: &mut Canvas,
    at: (u32, u32),
    size: (u32, u32),
    tile: &Tile,
    pair: &mut StillPair<'_>,
    d: &DecodedPair,
    entry: &mut Value,
) -> Result<(FrameTime, String), ToolError> {
    let mut render = |view: ViewParams, size| {
        pair.render(d, &[view], size, look_as(Draw::View))
            .map_err(|f| render_failed(&f))
    };
    let line2 = match tile.shows {
        Shows::Camera(cam) => {
            canvas.put(at.0, at.1, &render(cam.params(), size)?);
            entry["view"] = cam.json();
            cam.label()
        }
        Shows::Face(f) => {
            let (name, yaw, pitch) = FACES[f];
            let cam = Camera::face(yaw, pitch);
            canvas.put(at.0, at.1, &render(cam.params(), size)?);
            entry["face"] = json!(name);
            entry["view"] = cam.json();
            name.to_owned()
        }
        Shows::Equirect { labelled } => {
            let k = STITCH_MIN_WIDTH.div_ceil(size.0.max(1)).max(1);
            let whole = ViewParams {
                out: OutKind::Equirect,
                ..Camera::face(0.0, 0.0).params()
            };
            let img = render(whole, (size.0 * k, size.1 * k))?;
            canvas.put(at.0, at.1, &picture::shrink(img, k));
            let alpha = if labelled { 0.5 } else { 0.25 };
            picture::grid(canvas, at, size, alpha, labelled);
            "equirect".to_owned()
        }
        Shows::Stream(_) => return Err(ToolError::internal("a pair's tile as coded")),
        // Drawn a place at a time, with its place's others.
        Shows::Seam { .. } => return Err(ToolError::internal("a seam tile alone")),
    };
    pair_times(entry, pair, d)?;
    Ok((d.shown, line2))
}

/// A file's pair's tile's times and decode, as [`pair_tile`] gives them:
/// `time`, the time both frames show, `requested`, and `decode`, track
/// 0's, as frame's is.
fn pair_times(entry: &mut Value, pair: &StillPair<'_>, d: &DecodedPair) -> Result<(), ToolError> {
    entry["time"] = json!(d.shown);
    entry["requested"] = json!(d.requested);
    entry["decode"] = serde_json::to_value(pair.lens(0).frame_decode_info(&d.frames[0]))
        .map_err(|e| ToolError::internal(format!("decode info: {e}")))?;
    Ok(())
}

/// Why mode seam can't measure a file that isn't a stitched camera's
/// pair, at `mode` (M3 plan 14), never falling back to raw as the other
/// modes do. A file that is no Insta360 camera's `pair` is judged by its
/// first video stream as view judges it ([`still::not_equirect_is`]): a
/// tagged equirect says how many video streams it has and is sent to the
/// modes that look at one; any other file is named in still's words for
/// what it is and sent to mode raw, which shows a DJI or GoPro file's
/// lenses and anything else as coded, since view, sphere and sheet refuse
/// it too; and a file with no video stream gets look's words for one, at
/// `file`, as any mode's look does. Each says what is valid
/// ([`SEAM_VALID`]). A camera's pair that doesn't stitch, for want of a
/// calibration or because the table refuses its camera, is said in
/// still's words for it ([`still::INSTA360_NO_CALIBRATION`],
/// [`still::insta360_refused`] with the table's why) without their
/// ": shown as its lenses", which a refusal makes untrue.
fn seam_unmeasured(report: &ProbeReport, pair: bool) -> ToolError {
    if !pair {
        let videos = still::video_streams(report);
        let Some(first) = videos.first() else {
            return file_failed(&still::failure("no_stream", "has no video stream"))
                .valid(SEAM_VALID);
        };
        let (message, next) = match still::not_equirect_is(report, first) {
            None => {
                let n = videos.len();
                let streams = if n == 1 { "stream" } else { "streams" };
                (
                    format!(
                        "the file isn't a camera's pair of lenses (it has {n} video {streams}): \
                         seam measures where a camera's two lenses meet"
                    ),
                    "mode view, sphere or sheet looks at it",
                )
            }
            Some(is) => (
                format!(
                    "the file is {is}; seam measures where an Insta360 camera's two lenses meet"
                ),
                match report.camera.as_ref().map(|c| c.layout) {
                    Some(CameraLayout::GoProEac | CameraLayout::DjiDualFisheye) => {
                        "mode raw shows its lenses"
                    }
                    _ => "mode raw shows the picture as coded",
                },
            ),
        };
        return bad("mode", message).valid(SEAM_VALID).next(next);
    }
    let is = match still::pair_refused(report) {
        Some(why) => still::insta360_refused(why),
        None => still::INSTA360_NO_CALIBRATION.to_owned(),
    };
    let is = is.strip_suffix(SHOWN_AS_LENSES).unwrap_or(&is);
    bad(
        "mode",
        format!("the file is {is}: seam has no stitch to measure"),
    )
    .valid("a camera's two-lens file that stitches, or a project of one")
    .next("mode raw shows its lenses")
}

/// The tail of still's words for a camera's pair shown as its lenses.
const SHOWN_AS_LENSES: &str = ": shown as its lenses";

/// What mode seam's refusal of a file that is no Insta360 camera's pair
/// says is valid.
const SEAM_VALID: &str = "an Insta360 camera's two-lens file, or a project of one";

/// The index of time `t`'s first tile in `tiles`, mode seam's, once its
/// twelve are seen to follow it in [`seam_time`]'s order: place by place,
/// lens A, lens B and their difference, as the tiles' arm in [`run`]
/// makes them.
fn seam_first(tiles: &[Tile], t: usize) -> Result<usize, ToolError> {
    let first = tiles.iter().position(|tile| tile.time == t);
    let in_order = |first: usize| {
        (0..SEAM_TILES).all(|k| {
            matches!(
                tiles.get(first + k),
                Some(Tile { time, shows: Shows::Seam { place, show } })
                    if *time == t && place * SEAM_SHOWS.len() + show == k
            )
        })
    };
    first
        .filter(|&f| in_order(f))
        .ok_or_else(|| ToolError::internal("a time's seam tiles out of their order"))
}

/// One time of mode seam, as [`seam_time`] draws it.
struct SeamAt<'a> {
    /// The index of the time's first tile: its twelve follow it.
    first: usize,
    /// Each tile's caption's first line: the time it shows.
    label: String,
    /// The argument that names the time, which a failed reading is
    /// blamed on.
    arg: &'a str,
}

/// What [`seam_time`] drew of one time: its twelve tiles' entries, in
/// their order, and its seam.
struct SeamDrawn {
    tiles: Vec<Value>,
    seam: Value,
}

/// Mode seam's twelve tiles of one time and its seam (M3 plan 14),
/// drawn from `d` through `pair` at `at.first` and the eleven after it
/// in `layout`, for a file's pair and a project's alike. At each place of
/// [`SEAM_PLACES`], in order, through its face camera ([`Camera::face`]:
/// 90° square, rectilinear, the seam across its centre): lens A's tile,
/// `pair` rendered under `RigDebug::Lens0` (block 0's lens alone where its
/// mask covers, black elsewhere), lens B's under `Lens1`, and their
/// difference, each channel of each pixel min(255, [`DIFF_GAIN`] × |A −
/// B|) on the two tiles' 8-bit codes, compare's sheet's difference on the
/// same values, from the two renders kept in memory: no third render, and
/// a place's lenses are always drawn before its difference, by this
/// loop's own order. The pair's options are the default again after each
/// lens. Each tile's caption is `at.label` over its place and what it
/// shows ([`seam_caption`]); its entry holds `index`, `row`, `column`,
/// `rect`, `place`, `shows` and `view`, the caller adding its times.
/// `tick` runs after each place's three tiles are drawn, once a tile.
///
/// Then the seam: [`StillPair::reading`] of `d` as `seam::Reading`
/// serializes it, every number that isn't finite null, with its `line`
/// and `hint_line` beside, in the reading's own words; a reading that
/// fails is a render's failure at `at.arg`.
fn seam_time(
    canvas: &mut Canvas,
    layout: &Layout,
    at: &SeamAt<'_>,
    pair: &mut StillPair<'_>,
    d: &DecodedPair,
    tick: &mut dyn FnMut() -> Result<(), ToolError>,
) -> Result<SeamDrawn, ToolError> {
    let size = layout.tile;
    let mut tiles = Vec::with_capacity(SEAM_TILES);
    for (place, &(name, yaw, pitch)) in SEAM_PLACES.iter().enumerate() {
        let cam = Camera::face(yaw, pitch);
        let lens_a = seam_lens(pair, d, &cam, size, RigDebug::Lens0)?;
        let lens_b = seam_lens(pair, d, &cam, size, RigDebug::Lens1)?;
        let diff = difference(&lens_a, &lens_b)?;
        for (show, img) in [lens_a, lens_b, diff].iter().enumerate() {
            let i = at.first + place * SEAM_SHOWS.len() + show;
            let (row, column) = layout.cell(i);
            let (x, y) = layout.origin(i);
            let top = y + layout.band;
            canvas.put(x, top, img);
            picture::caption(
                canvas,
                (x, y),
                size.0,
                layout.scale,
                [&at.label, &seam_caption(name, show)],
            );
            tiles.push(json!({
                "index": i,
                "row": row,
                "column": column,
                "rect": [x, top, size.0, size.1],
                "place": name,
                "shows": SEAM_SHOWS[show],
                "view": cam.json(),
            }));
        }
        for _ in 0..SEAM_SHOWS.len() {
            tick()?;
        }
    }
    let reading = pair.reading(d).map_err(|f| render_failed(&f).at(at.arg))?;
    let mut seam = serde_json::to_value(&reading)
        .map_err(|e| ToolError::internal(format!("the seam's reading: {e}")))?;
    seam["line"] = json!(reading.line());
    seam["hint_line"] = json!(reading.hint_line());
    Ok(SeamDrawn { tiles, seam })
}

/// One lens of `pair` alone through `cam`, at `size`: the stitch under
/// `debug` (`RigDebug::Lens0` or `Lens1`), the default options again
/// after it.
fn seam_lens(
    pair: &mut StillPair<'_>,
    d: &DecodedPair,
    cam: &Camera,
    size: (u32, u32),
    debug: RigDebug,
) -> Result<Image, ToolError> {
    pair.set_rig_options(RigOptions {
        debug,
        ..RigOptions::default()
    });
    let img = pair.render(d, &[cam.params()], size, look_as(Draw::View));
    pair.set_rig_options(RigOptions::default());
    img.map_err(|f| render_failed(&f))
}

/// Mode seam's difference of lens A's tile `a` and lens B's `b`: each
/// channel of each pixel min(255, [`DIFF_GAIN`] × |a − b|) on their 8-bit
/// codes, which is compare's ((p − q).abs() × DIFF_GAIN).min(1.0) on the
/// same values as fractions of 255. It is taken over the whole tile, so
/// outside the band both lenses see, where one lens's tile is black, it
/// is the other's picture × [`DIFF_GAIN`], mostly white; the window's
/// Seam difference view (debug mode 7, [`RigDebug::SeamDiff`]) is black
/// there. Q7 settled this formula; only the band along the seam is read.
fn difference(a: &Image, b: &Image) -> Result<Image, ToolError> {
    match (&a.pixels, &b.pixels) {
        (Pixels::Rgb8(pa), Pixels::Rgb8(pb))
            if (a.width, a.height) == (b.width, b.height) && pa.len() == pb.len() =>
        {
            Ok(Image {
                width: a.width,
                height: a.height,
                pixels: Pixels::Rgb8(
                    pa.iter()
                        .zip(pb)
                        .map(|(&x, &y)| (f64::from(x.abs_diff(y)) * DIFF_GAIN).min(255.0) as u8)
                        .collect(),
                ),
            })
        }
        _ => Err(ToolError::internal(
            "a seam's lens tiles aren't two 8-bit pictures of one size",
        )),
    }
}

/// A seam tile's caption's second line: its place and what it shows,
/// "right lens A", "right lens B" or "right A-B x4".
fn seam_caption(place: &str, show: usize) -> String {
    match show {
        0 => format!("{place} lens A"),
        1 => format!("{place} lens B"),
        _ => format!("{place} A-B x{DIFF_GAIN}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn vfov_and_fov_are_inverse_for_every_projection() {
        for p in [
            Projection::Rectilinear,
            Projection::Fisheye,
            Projection::Stereographic,
        ] {
            for aspect in [1.0, 16.0 / 9.0, 2.0] {
                for fov in [10.0, 60.0, 90.0, 150.0] {
                    let v = p.vfov(fov, aspect);
                    assert!(close(p.fov(v, aspect), fov), "{p:?} {aspect} {fov}: {v}");
                }
            }
        }
        // A square tile is as tall as it is wide.
        assert!(close(Projection::Rectilinear.vfov(90.0, 1.0), 90.0));
        // 16:9 at 90° across is 58.7° down, rectilinear.
        let v = Projection::Rectilinear.vfov(90.0, 16.0 / 9.0);
        assert!((v - 58.7155).abs() < 1e-3, "{v}");
        // A fisheye's angle is proportional to the radius.
        assert!(close(Projection::Fisheye.vfov(160.0, 2.0), 80.0));
    }

    #[test]
    fn a_camera_takes_fov_or_vfov_within_the_projection() {
        let v = |fov, vfov, projection| View {
            fov,
            vfov,
            projection,
            ..View::default()
        };
        let c = Camera::new(&v(None, None, Projection::Rectilinear), VIEW_ASPECT, "view")
            .expect("the default camera");
        assert_eq!(c.fov, 90.0);
        let e = Camera::new(
            &v(Some(90.0), Some(50.0), Projection::Rectilinear),
            VIEW_ASPECT,
            "view",
        )
        .err();
        assert_eq!(e.and_then(|e| e.argument), Some("view.vfov".into()));
        let e = Camera::new(
            &v(Some(171.0), None, Projection::Rectilinear),
            VIEW_ASPECT,
            "views[2]",
        )
        .err()
        .map(|e| (e.code, e.argument));
        assert_eq!(e, Some((codes::OUT_OF_RANGE, Some("views[2].fov".into()))));
        assert!(
            Camera::new(
                &v(Some(340.0), None, Projection::Stereographic),
                1.0,
                "view"
            )
            .is_ok()
        );
        // vfov 170 rectilinear on 16:9 is past 170 across.
        let e = Camera::new(
            &v(None, Some(170.0), Projection::Rectilinear),
            VIEW_ASPECT,
            "view",
        )
        .err()
        .map(|e| e.argument);
        assert_eq!(e, Some(Some("view.vfov".into())));
        let c = Camera::new(&v(None, Some(90.0), Projection::Fisheye), 2.0, "view").expect("ok");
        assert!(close(c.fov, 180.0));
    }

    #[test]
    fn labels_are_short() {
        let c = Camera {
            yaw: 90.0,
            pitch: -20.0,
            roll: 0.0,
            fov: 100.0,
            vfov: 70.0,
            projection: Projection::Rectilinear,
        };
        assert_eq!(c.label(), "y90 p-20 f100");
        let c = Camera {
            yaw: 12.5,
            roll: 15.0,
            projection: Projection::Fisheye,
            ..c
        };
        assert_eq!(c.label(), "y12.5 p-20 f100 r15 fish");
        let t = FrameTime {
            time: Time::seconds(Rational::new(12512, 1000).expect("a time")),
            frame: Some(375),
        };
        assert_eq!(when_label(&t), "12.512s f375");
    }

    #[test]
    fn times_parse_as_strings_or_pairs() {
        let s = |v: Value| serde_json::from_value::<TimeArg>(v).expect("a time arg");
        assert_eq!(
            time("t", &s(json!("370f"))).ok(),
            Some(TimeSpec::Frame(370))
        );
        assert_eq!(
            time("t", &s(json!([30000, 1001]))).ok(),
            Some(TimeSpec::Time(Time::seconds(
                Rational::new(30000, 1001).expect("rational")
            )))
        );
        for bad in [
            json!("soon"),
            json!([1]),
            json!([1, 2, 3]),
            json!([1, 0]),
            json!([-1, 2]),
            json!([1.5, 2]),
        ] {
            let e = time("times[1]", &s(bad.clone())).err();
            assert_eq!(
                e.map(|e| (e.code, e.argument)),
                Some((codes::BAD_ARGUMENT, Some("times[1]".into()))),
                "{bad}"
            );
        }
        // A time as a result gives it (the M5.9 review's third finding),
        // read by its exact; without one, or negative, refused.
        let third = Time::seconds(Rational::new(1, 3).expect("rational"));
        assert_eq!(
            time("from", &s(serde_json::to_value(third).expect("json"))).ok(),
            Some(TimeSpec::Time(third))
        );
        for (bad, arg) in [
            (json!({"seconds": 0.5}), "from"),
            (json!({"exact": "-1/3", "seconds": -0.333}), "from.exact"),
            (json!({"exact": "soon"}), "from.exact"),
        ] {
            let e = time("from", &s(bad.clone())).err();
            assert_eq!(
                e.map(|e| (e.code, e.argument)),
                Some((codes::BAD_ARGUMENT, Some(arg.into()))),
                "{bad}"
            );
        }
    }

    #[test]
    fn letterboxing_keeps_the_shape() {
        assert_eq!(fit((3840, 3840), (200, 100)), ((50, 0), (100, 100)));
        assert_eq!(fit((1920, 1080), (160, 90)), ((0, 0), (160, 90)));
        assert_eq!(fit((100, 400), (100, 100)), ((37, 0), (25, 100)));
    }

    #[test]
    fn a_stop_says_how_far_the_call_got() {
        let roots = crate::Roots::new(&[], None).expect("roots");
        let call =
            rpc::CallCx::standalone(std::time::Instant::now() + std::time::Duration::from_secs(60));
        let cx = Ctx {
            roots: &roots,
            call: &call,
            image_budget: crate::limits::INLINE_IMAGE_BYTES,
        };
        let e = halted(&cx, 3, 24);
        assert_eq!(e.code, codes::CANCELLED, "not stopped, so stopped by still");
        call.expire();
        let e = halted(&cx, 3, 24);
        assert_eq!(e.code, codes::TIMED_OUT);
        assert!(e.message.ends_with("after 3 of 24 tiles"), "{}", e.message);
        assert_eq!(e.next.as_deref(), Some(FASTER));
        let e = halted(&cx, 0, 0);
        assert!(!e.message.contains("tiles"), "{}", e.message);
    }

    #[test]
    fn spreads_include_both_ends() {
        let a = Time::ZERO;
        let b = Time::from_secs(10);
        let t: Vec<f64> = (0..5).map(|i| lerp(a, b, i, 4).to_secs_f64()).collect();
        assert_eq!(t, vec![0.0, 2.5, 5.0, 7.5, 10.0]);
    }
}
