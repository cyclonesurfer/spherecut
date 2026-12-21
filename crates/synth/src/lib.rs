//! Synthetic test media.
//!
//! Every scene is a function of direction on the unit sphere, so the same
//! scene can be rendered into any projection (equirect now; dual fisheye
//! and EAC for the stitching round trips in M3) and compared against itself.
//! Rendering is pure CPU `f64` math with fixed supersampling and no
//! randomness or clock (rows are split across threads, which changes no
//! byte), so a given build renders the same bytes on every run. Other
//! machines should agree but aren't guaranteed to: the trigonometry (in
//! `LonLat` and the marker and frame-code geometry) comes from the
//! platform's libm, which may round the last bit differently and so flip
//! a sample at an edge. Agreement across machines has not been
//! checked, so tests compare against frames rendered by the same build,
//! not stored ones.

#![forbid(unsafe_code)]

use glam::DVec3;
use spherecut_core::project::{Cap, CapMode, Caps};
use spherecut_sphere::{LonLat, equirect};

pub mod audio;
pub mod code;
pub mod fake;
pub mod insv;
pub mod lens;
pub mod media;
pub mod project;
pub mod rung;
pub mod yuv;

pub use glam::DVec2;

/// The test scenes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Pattern {
    /// Smooth direction-coded colors, a 15° graticule, bright equator and
    /// prime meridian, labelled axis discs, a marker moving along the
    /// equator, and a binary frame counter. The general-purpose scene.
    Grid,
    /// A 1°-cell checkerboard in longitude/latitude: maximal aliasing in
    /// wide views and around the poles.
    HighFrequency,
    /// Thin stripes straddling the ±180° seam plus a horizontal gradient,
    /// so a seam line or a half-texel wrap error is obvious.
    Seam,
    /// The stitching round trip's scene (M3 plan 4.2): tilted great
    /// circles across both of a back-to-back rig's side seams (the great
    /// circle through ±X and ±Y, where lenses looking along ∓Z meet), a
    /// 1° checker within ±15° of that seam, and a luminance ramp for the
    /// exposure checks.
    SeamLines,
    /// A static scene for the caps (M3 plan 18.3): a smooth ground below
    /// the horizon with a dark tripod disc about −Y, and a smooth sky above
    /// with a dark disc about +Y, each [`TRIPOD_DISC_DEG`] across from its
    /// pole. Static: it is the same at every frame.
    Tripod,
    /// [`Pattern::Tripod`] with its ground and sky each in six coloured
    /// sectors of azimuth about their own pole ([`SECTOR_COLORS`], each
    /// [`SECTOR_DEG`] wide), its dark discs kept: a ring that varies with
    /// azimuth, so that a cap's fill that draws the ring at another
    /// azimuth (turned by 180° or mirrored) shows it (the D76 review's
    /// first finding). Static.
    Sectors,
}

impl Pattern {
    pub const ALL: [Pattern; 6] = [
        Pattern::Grid,
        Pattern::HighFrequency,
        Pattern::Seam,
        Pattern::SeamLines,
        Pattern::Tripod,
        Pattern::Sectors,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Pattern::Grid => "grid",
            Pattern::HighFrequency => "hifreq",
            Pattern::Seam => "seam",
            Pattern::SeamLines => "seamlines",
            Pattern::Tripod => "tripod",
            Pattern::Sectors => "sectors",
        }
    }
}

/// The angular radius of [`Pattern::Tripod`]'s dark discs about −Y and
/// +Y, in degrees: what a cap at least this wide hides (M3 plan 18.3's
/// tripod disc).
pub const TRIPOD_DISC_DEG: f64 = 10.0;

/// How [`Pattern::Tripod`]'s ground and sky brighten away from their poles:
/// this much on every channel a degree of α, the angle from the pole of
/// their own half (0.26 LSB a degree), so that a cap's soft edge meets
/// the ground with no step.
pub const TRIPOD_RISE_PER_DEG: f64 = 0.001;

/// How much [`Pattern::Tripod`]'s ground and sky lean towards +X: `d.x`
/// times this on every channel. Over a ring at α about either pole the
/// luma is then `L(α) + TRIPOD_TILT · sin α · cos φ`, whose variance over
/// φ is `(TRIPOD_TILT · sin α)² / 2`: at the caps' 22° ring
/// (0.02 · 0.375)² / 2 = 2.8e-5, 1.8 LSB², the fill's ideal spread.
pub const TRIPOD_TILT: f64 = 0.02;

/// Display-referred RGB in `[0, 1]`.
pub type Rgb = [f64; 3];

/// Axis marker colors, used by orientation tests. Each disc also carries
/// its letter from [`AXIS_LABELS`]; the centre of the disc stays its color.
pub const AXIS_MARKERS: [(DVec3, Rgb); 6] = [
    (DVec3::NEG_Z, [1.0, 0.0, 0.0]), // front: red
    (DVec3::X, [0.0, 1.0, 0.0]),     // right: green
    (DVec3::Z, [0.0, 0.0, 1.0]),     // back: blue
    (DVec3::NEG_X, [1.0, 1.0, 0.0]), // left: yellow
    (DVec3::Y, [1.0, 1.0, 1.0]),     // up: white
    (DVec3::NEG_Y, [0.0, 0.0, 0.0]), // down: black
];
/// Angular radius of the axis discs.
pub const AXIS_MARKER_RADIUS: f64 = 8.0 * std::f64::consts::PI / 180.0;

/// The letter in each axis disc, in [`AXIS_MARKERS`] order.
pub const AXIS_LABELS: [char; 6] = ['F', 'R', 'B', 'L', 'U', 'D'];

/// Which way is up in each label, seen from the centre of the sphere. The
/// side labels are upright; up and down read as they do after tilting the
/// head from the front, so their tops point back and front.
pub const AXIS_LABEL_UP: [DVec3; 6] = [
    DVec3::Y,
    DVec3::Y,
    DVec3::Y,
    DVec3::Y,
    DVec3::Z,
    DVec3::NEG_Z,
];

/// Side of a label cell, as the tangent of its angle at the sphere's centre
/// (about 1.6°). A 5×7-cell glyph then fits inside its disc.
pub const AXIS_LABEL_CELL: f64 = 0.028;

/// 5×7 glyphs for [`AXIS_LABELS`], row by row from the top, side by side.
/// The centre cell (row 3, column 2) is empty in all six, so a marker's
/// centre direction keeps the marker color.
const AXIS_GLYPHS: [[&str; 6]; 7] = [
    //  F        R        B        L        U        D
    ["#####", "####.", "####.", "#....", "#...#", "###.."],
    ["#....", "#...#", "#...#", "#....", "#...#", "#..#."],
    ["####.", "####.", "####.", "#....", "#...#", "#...#"],
    ["#....", "##...", "#...#", "#....", "#...#", "#...#"],
    ["#....", "#.#..", "#...#", "#....", "#...#", "#...#"],
    ["#....", "#..#.", "#...#", "#....", "#...#", "#..#."],
    ["#....", "#...#", "####.", "#####", ".###.", "###.."],
];

/// The ink of a label: black on light discs, white on dark ones.
pub fn axis_label_ink(disc: Rgb) -> Rgb {
    let luma = 0.2126 * disc[0] + 0.7152 * disc[1] + 0.0722 * disc[2];
    if luma > 0.5 { [0.0; 3] } else { [1.0; 3] }
}

/// The label cell `(column, row)` that `d` falls in for marker `i`, given
/// `along = d·axis > 0`. Gnomonic coordinates: plain arithmetic, so the
/// glyphs render the same everywhere.
pub fn axis_label_cell(i: usize, d: DVec3, along: f64) -> Option<(usize, usize)> {
    let (axis, _) = AXIS_MARKERS.get(i)?;
    let up = AXIS_LABEL_UP[i];
    let right = axis.cross(up);
    let x = d.dot(right) / along / AXIS_LABEL_CELL + 2.5;
    let y = 3.5 - d.dot(up) / along / AXIS_LABEL_CELL;
    ((0.0..5.0).contains(&x) && (0.0..7.0).contains(&y)).then_some((x as usize, y as usize))
}

/// Whether cell `(column, row)` of marker `i`'s glyph is inked.
pub fn axis_label_inked(i: usize, (col, row): (usize, usize)) -> bool {
    AXIS_GLYPHS
        .get(row)
        .and_then(|r| r.get(i))
        .and_then(|g| g.as_bytes().get(col))
        == Some(&b'#')
}

/// 18.3's asymmetric glyph as a patch's pixels: the 'F' of
/// [`AXIS_LABELS`], marker 0's glyph ([`axis_label_inked`] with `i` 0),
/// upright and inked opaque on a clear ground, as straight-alpha RGBA8
/// sRGB, `side × side` pixels, row-major from the top-left. 'F' reads
/// differently under either mirror and under a quarter turn, where 'D' is
/// the same mirrored top to bottom. synth writes no PNG: render's
/// `caps::patch_png` encodes it, so that synth takes no `image`.
///
/// Each of the glyph's 5 × 7 cells is [`glyph_layout`]'s `cell` texels a
/// side, whole and hard-edged (21 at a side of 256), and the glyph is
/// centred, so that it lies well inside the disc a patch is drawn on: its
/// corners reach 0.70 of the disc's radius, inside a 20° cap's 2° edge.
/// An inked texel is [`GLYPH_INK`], opaque; every other is (0, 0, 0, 0).
pub fn glyph_rgba(side: u32) -> Vec<u8> {
    let g = glyph_layout(side);
    let mut rgba = vec![0u8; side as usize * side as usize * 4];
    for y in 0..side {
        for x in 0..side {
            if g.cell_at(x, y)
                .is_some_and(|cell| axis_label_inked(0, cell))
            {
                let i = 4 * (y as usize * side as usize + x as usize);
                rgba[i..i + 4].copy_from_slice(&GLYPH_INK);
            }
        }
    }
    rgba
}

/// The colour of [`glyph_rgba`]'s ink, straight-alpha RGBA8 sRGB: a light,
/// opaque white.
pub const GLYPH_INK: [u8; 4] = [250, 248, 240, 255];

/// Where [`glyph_rgba`] puts its 5 × 7 cells in a `side × side` patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphLayout {
    /// A cell's side in texels: `side / 12`, rounded down.
    pub cell: u32,
    /// The glyph's left edge and top edge, in texels: centred.
    pub left: u32,
    pub top: u32,
}

impl GlyphLayout {
    /// The cell `(column, row)` texel `(x, y)` lies in, if any.
    pub fn cell_at(&self, x: u32, y: u32) -> Option<(usize, usize)> {
        let c = self.cell.max(1);
        let (dx, dy) = (x.checked_sub(self.left)?, y.checked_sub(self.top)?);
        let (col, row) = ((dx / c) as usize, (dy / c) as usize);
        (col < 5 && row < 7).then_some((col, row))
    }

    /// The centre of cell `(column, row)` as a patch uv: u to the right
    /// and v down, each 0 to 1 across the patch.
    pub fn centre_uv(&self, side: u32, (col, row): (usize, usize)) -> [f64; 2] {
        let c = f64::from(self.cell);
        let s = f64::from(side);
        [
            (f64::from(self.left) + (col as f64 + 0.5) * c) / s,
            (f64::from(self.top) + (row as f64 + 0.5) * c) / s,
        ]
    }
}

/// [`glyph_rgba`]'s cells at `side`: each `side / 12` texels, the glyph
/// centred (at 256: cells of 21, the glyph from (75, 54) to (180, 201)).
pub fn glyph_layout(side: u32) -> GlyphLayout {
    let cell = side / 12;
    GlyphLayout {
        cell,
        left: side.saturating_sub(5 * cell) / 2,
        top: side.saturating_sub(7 * cell) / 2,
    }
}

/// Frame counter: bit `i` is a square centred at latitude −20°,
/// longitude `FRAME_CODE_LON0 + i·FRAME_CODE_STEP` degrees. White = 1.
pub const FRAME_CODE_BITS: u32 = 16;
pub const FRAME_CODE_LAT: f64 = -20.0;
pub const FRAME_CODE_LON0: f64 = -45.0;
pub const FRAME_CODE_STEP: f64 = 6.0;
const FRAME_CODE_HALF: f64 = 2.2;

/// `SeamLines`' great circles, as `(α, τ)` in degrees. Each crosses the
/// seam, the great circle z = 0, at azimuth α (atan2(y, x), from +X
/// towards +Y) and again at α + 180°, so every one crosses both side
/// seams, near +X and near −X. At α it runs at τ to the seam, rising
/// towards +Z as α grows for τ > 0. Neighbours tilt opposite ways, so
/// that a misregistration shows along the seam as well as across it, and
/// are far enough apart that no two meet within the checker band.
pub const SEAM_LINES: [(f64, f64); 5] = [
    (-48.0, 55.0),
    (-24.0, -55.0),
    (0.0, 55.0),
    (24.0, -55.0),
    (48.0, 55.0),
];
/// Half the width of a `SeamLines` line, in degrees.
pub const SEAM_LINE_HALF_WIDTH: f64 = 0.3;
/// The colors of `SeamLines`' lines, taken in turn. No channel passes
/// [`SEAM_LINES_PEAK`].
pub const SEAM_LINE_COLORS: [Rgb; 2] = [[0.8, 0.1, 0.1], [0.1, 0.4, 0.8]];
/// How far `SeamLines`' 1° checker reaches each side of the seam, in
/// degrees.
pub const SEAM_CHECKER_BAND: f64 = 15.0;
/// How far a `SeamLines` checker cell lies above or below the ramp.
pub const SEAM_CHECKER_CONTRAST: f64 = 0.15;

/// The brightest value `SeamLines` shows on any channel: the brightest
/// line channel, and a bright checker cell at −X. 4.2's exposure control
/// puts lens 1 at +0.5 EV and +5 % red, which takes a display value above
/// 0.840 past white (in linear light 1/(√2 · 1.05) = 0.673), so the scene
/// stays below that, and lens 1 can be matched back to lens 0 everywhere
/// on it. Its darkest value, a dark cell at +X, is 0.05, which is 0.0039
/// in linear light: within 20° of +X the dark cells lie under the 0.01
/// that 8.2's and section 16's estimators leave out of their log ratios,
/// which read the bright cells there (0.35, in linear light 0.10).
pub const SEAM_LINES_PEAK: f64 = 0.8;

/// `SeamLines`' luminance ramp at azimuth `along` degrees: 0.2 at +X up
/// to 0.65 at −X, the same either way round, so it has no step. With the
/// checker's contrast it reaches [`SEAM_LINES_PEAK`].
pub fn seam_ramp(along: f64) -> f64 {
    0.2 + 0.45 * along.abs() / 180.0
}

/// Longitude (degrees) of the moving equator marker at frame `n`.
pub fn moving_marker_lon(frame: u32) -> f64 {
    (frame as f64 * 3.0 + 180.0).rem_euclid(360.0) - 180.0
}

fn deg(r: f64) -> f64 {
    r.to_degrees()
}

/// Distance in degrees from `x` to the nearest multiple of `step`.
fn dist_to_multiple(x: f64, step: f64) -> f64 {
    let r = x.rem_euclid(step);
    r.min(step - r)
}

/// The color of `pattern` in direction `d` at frame `frame`.
pub fn color(pattern: Pattern, d: DVec3, frame: u32) -> Rgb {
    let d = d.normalize();
    let ll = LonLat::from_dir(d);
    let (lon, lat) = (deg(ll.lon), deg(ll.lat));
    match pattern {
        Pattern::Grid => {
            // Dot-product tests: cheaper than angles, and this is the
            // innermost loop of every synthetic frame.
            let cos_axis = AXIS_MARKER_RADIUS.cos();
            for (i, (axis, c)) in AXIS_MARKERS.into_iter().enumerate() {
                let along = d.dot(axis);
                if along > cos_axis {
                    return match axis_label_cell(i, d, along) {
                        Some(cell) if axis_label_inked(i, cell) => axis_label_ink(c),
                        _ => c,
                    };
                }
            }
            // Frame code.
            if (lat - FRAME_CODE_LAT).abs() < FRAME_CODE_HALF {
                for bit in 0..FRAME_CODE_BITS {
                    let c = FRAME_CODE_LON0 + bit as f64 * FRAME_CODE_STEP;
                    if (lon - c).abs() < FRAME_CODE_HALF {
                        let on = (frame >> bit) & 1 == 1;
                        return if on { [1.0; 3] } else { [0.0; 3] };
                    }
                }
            }
            // Moving marker on the equator.
            let m = LonLat {
                lon: moving_marker_lon(frame).to_radians(),
                lat: 0.0,
            }
            .to_dir();
            if d.dot(m) > 3f64.to_radians().cos() {
                return [1.0, 0.0, 1.0];
            }
            // Equator and prime meridian.
            if lat.abs() < 0.6 || (lon.abs() < 0.6 && lat.abs() < 80.0) {
                return [1.0; 3];
            }
            // 15° graticule (meridians stop short of the poles).
            let on_parallel = dist_to_multiple(lat, 15.0) < 0.35;
            let on_meridian = dist_to_multiple(lon, 15.0) < 0.35 && lat.abs() < 75.0;
            let base = [0.5 + 0.35 * d.x, 0.5 + 0.35 * d.y, 0.5 + 0.35 * d.z];
            if on_parallel || on_meridian {
                base.map(|v| v * 0.35)
            } else {
                base
            }
        }
        Pattern::HighFrequency => {
            let a = (lon.floor() as i64 + 1000) % 2;
            let b = (lat.floor() as i64 + 1000) % 2;
            if a == b { [0.9; 3] } else { [0.1; 3] }
        }
        Pattern::Seam => {
            let behind = 180.0 - lon.abs(); // 0 at the seam
            if behind < 3.0 {
                // 0.5°-wide stripes: 6 on each side of the seam.
                if (behind / 0.5).floor() as i64 % 2 == 0 {
                    [1.0, 0.2, 0.2]
                } else {
                    [0.2, 0.2, 1.0]
                }
            } else {
                let t = (lon + 180.0) / 360.0;
                [t, 0.5 + 0.4 * (lat / 90.0), 1.0 - t]
            }
        }
        Pattern::SeamLines => {
            // A line's plane has the normal cos τ ẑ − sin τ e, where e =
            // (−sin α, cos α, 0) runs along the seam at its crossing.
            let width = SEAM_LINE_HALF_WIDTH.to_radians().sin();
            for (k, (along, tilt)) in SEAM_LINES.into_iter().enumerate() {
                let (sa, ca) = along.to_radians().sin_cos();
                let (st, ct) = tilt.to_radians().sin_cos();
                if d.dot(DVec3::new(st * sa, -st * ca, ct)).abs() < width {
                    return SEAM_LINE_COLORS[k % SEAM_LINE_COLORS.len()];
                }
            }
            // Azimuth along the seam and elevation off it, in degrees.
            let along = deg(d.y.atan2(d.x));
            let off = deg(d.z.clamp(-1.0, 1.0).asin());
            let level = seam_ramp(along);
            if off.abs() < SEAM_CHECKER_BAND {
                let cell = (along.floor() as i64 + off.floor() as i64).rem_euclid(2);
                let sign = if cell == 0 { 1.0 } else { -1.0 };
                [level + sign * SEAM_CHECKER_CONTRAST; 3]
            } else {
                [level; 3]
            }
        }
        Pattern::Tripod => tripod_color(d, [true, true]),
        Pattern::Sectors => sectors_color(d),
    }
}

/// [`Pattern::Sectors`]' colours, by sector of azimuth φ from 0°, φ as
/// the caps take it about each pole (`atan2(z, x)` below the horizon,
/// `atan2(−z, x)` above): no two alike, nor any sector like the one
/// opposite it or its mirror's (φ → −φ), by at least 0.25 on a channel.
pub const SECTOR_COLORS: [Rgb; 6] = [
    [0.60, 0.30, 0.25],
    [0.55, 0.55, 0.20],
    [0.25, 0.55, 0.30],
    [0.25, 0.50, 0.60],
    [0.30, 0.30, 0.65],
    [0.60, 0.30, 0.55],
];

/// How wide each of [`Pattern::Sectors`]' sectors is, in degrees.
pub const SECTOR_DEG: f64 = 60.0;

/// [`Pattern::Sectors`] at the unit direction `d`: [`Pattern::Tripod`]'s
/// dark disc within [`TRIPOD_DISC_DEG`] of either pole, and elsewhere its
/// sector's colour.
fn sectors_color(d: DVec3) -> Rgb {
    let alpha = deg(d.x.hypot(d.z).atan2(d.y.abs()));
    if alpha < TRIPOD_DISC_DEG {
        return tripod_color(d, [true, true]);
    }
    let z = if d.y < 0.0 { d.z } else { -d.z };
    let phi = deg(z.atan2(d.x)).rem_euclid(360.0);
    SECTOR_COLORS[((phi / SECTOR_DEG) as usize).min(SECTOR_COLORS.len() - 1)]
}

/// [`Pattern::Tripod`] at the unit direction `d`, with its dark discs
/// about −Y and +Y where `discs` says (the nadir's first): below the
/// horizon a ground, above it a sky, each its colour plus
/// [`TRIPOD_RISE_PER_DEG`] a degree of α from its own pole and
/// [`TRIPOD_TILT`] times `d.x`, on every channel.
fn tripod_color(d: DVec3, discs: [bool; 2]) -> Rgb {
    let below = d.y < 0.0;
    // α from the pole of d's own half, by atan2, which keeps its digits
    // there.
    let alpha = deg(d.x.hypot(d.z).atan2(d.y.abs()));
    let (base, dark, disc) = if below {
        ([0.40, 0.34, 0.26], [0.05, 0.045, 0.04], discs[0])
    } else {
        ([0.42, 0.52, 0.66], [0.04, 0.04, 0.06], discs[1])
    };
    if disc && alpha < TRIPOD_DISC_DEG {
        return dark;
    }
    let shade = TRIPOD_RISE_PER_DEG * alpha + TRIPOD_TILT * d.x;
    base.map(|v| v + shade)
}

/// An RGB image, row-major, `[r, g, b]` per pixel in `[0, 1]`.
#[derive(Debug, Clone)]
pub struct RgbImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<Rgb>,
}

impl RgbImage {
    pub fn get(&self, x: u32, y: u32) -> Rgb {
        self.pixels[(y * self.width + x) as usize]
    }

    /// Nearest-texel lookup at a direction, for equirect images.
    pub fn sample_equirect(&self, d: DVec3) -> Rgb {
        let uv = equirect::from_dir(d);
        let x = ((uv.x * self.width as f64) as u32).min(self.width - 1);
        let y = ((uv.y * self.height as f64) as u32).min(self.height - 1);
        self.get(x, y)
    }
}

/// Render an equirect frame with `ss × ss` supersampling per pixel, split
/// across threads by rows. The result does not depend on the thread count.
pub fn render_equirect(pattern: Pattern, width: u32, height: u32, frame: u32, ss: u32) -> RgbImage {
    let ss = ss.max(1);
    let inv = 1.0 / (ss * ss) as f64;
    let mut pixels = vec![[0.0; 3]; (width * height) as usize];
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(16);
    let rows_per = (height as usize).div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (chunk_i, chunk) in pixels.chunks_mut(rows_per * width as usize).enumerate() {
            s.spawn(move || {
                for (i, px) in chunk.iter_mut().enumerate() {
                    let x = (i % width as usize) as u32;
                    let y = (chunk_i * rows_per + i / width as usize) as u32;
                    let mut acc = [0.0; 3];
                    for sy in 0..ss {
                        for sx in 0..ss {
                            let u = (x as f64 + (sx as f64 + 0.5) / ss as f64) / width as f64;
                            let v = (y as f64 + (sy as f64 + 0.5) / ss as f64) / height as f64;
                            let c = color(pattern, equirect::to_dir(DVec2::new(u, v)), frame);
                            for k in 0..3 {
                                acc[k] += c[k];
                            }
                        }
                    }
                    *px = acc.map(|v| v * inv);
                }
            });
        }
    });
    RgbImage {
        width,
        height,
        pixels,
    }
}

/// The supersampled analytic truth of a view (M1 plan section 6): each
/// of the `size` output pixels is the mean of `n × n` samples of
/// `pattern` itself at frame 0, not of an equirect texture of it, at
/// the points `(i + (a + ½) / n, j + (b + ½) / n)` for `a, b < n`.
/// `view_fn` maps such a point, in pixels from the top-left corner (a
/// pixel's centre at i + 0.5), to the direction seen there, or to `None`
/// where the view shows nothing (a fisheye past θ = π), which counts as
/// black. The render goldens hold minified views to it: what a renderer
/// that doesn't alias would show. Rows are dealt to threads in turn, so
/// a view whose costly rows bunch together still spreads; the result
/// doesn't depend on how many threads there are.
pub fn render_view_ideal(
    pattern: Pattern,
    view_fn: impl Fn(f64, f64) -> Option<DVec3> + Sync,
    size: (u32, u32),
    n: u32,
) -> RgbImage {
    render_view_with(|d| color(pattern, d, 0), view_fn, size, n)
}

/// [`render_view_ideal`] of any scene: each pixel the mean of `n × n`
/// samples of `color` at the directions `view_fn` gives, black where it
/// gives none, in rows dealt to threads. [`render_view_ideal`] is this
/// with `color(pattern, d, 0)`, and the caps' ideal this with
/// [`capped_color`].
pub fn render_view_with(
    color: impl Fn(DVec3) -> Rgb + Sync,
    view_fn: impl Fn(f64, f64) -> Option<DVec3> + Sync,
    size: (u32, u32),
    n: u32,
) -> RgbImage {
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(16);
    ideal_on_threads(color, view_fn, size, n, threads)
}

/// [`render_view_with`] on `threads` threads.
fn ideal_on_threads(
    color: impl Fn(DVec3) -> Rgb + Sync,
    view_fn: impl Fn(f64, f64) -> Option<DVec3> + Sync,
    size: (u32, u32),
    n: u32,
    threads: usize,
) -> RgbImage {
    let (width, height) = size;
    let n = n.max(1);
    let threads = threads.max(1);
    let inv = 1.0 / f64::from(n * n);
    let mut pixels = vec![[0.0; 3]; width as usize * height as usize];
    let mut dealt: Vec<Vec<(usize, &mut [Rgb])>> = (0..threads).map(|_| Vec::new()).collect();
    for (j, row) in pixels.chunks_mut(width.max(1) as usize).enumerate() {
        dealt[j % threads].push((j, row));
    }
    let view_fn = &view_fn;
    let color = &color;
    std::thread::scope(|s| {
        for rows in dealt {
            s.spawn(move || {
                for (j, row) in rows {
                    for (i, px) in row.iter_mut().enumerate() {
                        let mut acc = [0.0; 3];
                        for b in 0..n {
                            for a in 0..n {
                                let x = i as f64 + (f64::from(a) + 0.5) / f64::from(n);
                                let y = j as f64 + (f64::from(b) + 0.5) / f64::from(n);
                                if let Some(d) = view_fn(x, y) {
                                    let c = color(d);
                                    for (acc, c) in acc.iter_mut().zip(c) {
                                        *acc += c;
                                    }
                                }
                            }
                        }
                        *px = acc.map(|v| v * inv);
                    }
                }
            });
        }
    });
    RgbImage {
        width,
        height,
        pixels,
    }
}

// The caps' ideal (M3 plan 18.3), written from 18.3's words alone and
// never from render's code: the shader and the CPU reference are held to
// it.

/// Where `d` falls in a cap of `caps`, by 18.3's words: the pole of d's
/// half (0 the nadir about −Y, 1 the zenith about +Y), and its patch uv,
/// u to the PNG's right and v down its rows. With α the angle from that
/// pole and φ = atan2(z, x) at the nadir and atan2(−z, x) at the zenith,
/// uv = ½ + ½ (α / α_cap) (cos(φ − r), sin(φ − r)), r the cap's
/// `rotation_deg` in radians: forward (−Z) at the nadir PNG's top and the
/// zenith PNG's bottom, +X at the right of both (sphere's `Down` and `Up`
/// faces), `rotation_deg` > 0 turning the patch clockwise as seen. `None`
/// for a pole with no cap and past its cap (α > α_cap). The cap's kind
/// doesn't matter: a fill has the same uv.
pub fn capped_uv(caps: &Caps, d: DVec3) -> Option<(usize, [f64; 2])> {
    let (pole, cap) = cap_of(caps, d)?;
    let (alpha, phi) = polar(pole, d);
    let a_cap = cap.cap_deg.to_radians();
    if alpha > a_cap {
        return None;
    }
    let r = cap.rotation_deg.to_radians();
    let s = alpha / a_cap;
    Some((
        pole,
        [
            0.5 + 0.5 * s * (phi - r).cos(),
            0.5 + 0.5 * s * (phi - r).sin(),
        ],
    ))
}

/// The pole of `d`'s half, 0 below the horizon and 1 above, and its cap
/// in `caps`, if it has one.
fn cap_of(caps: &Caps, d: DVec3) -> Option<(usize, &Cap)> {
    let pole = usize::from(d.y >= 0.0);
    let cap = if pole == 0 { &caps.nadir } else { &caps.zenith };
    Some((pole, cap.as_deref()?))
}

/// α, the angle of `d` from pole `pole`, and 18.3's φ: atan2(z, x) at
/// the nadir, atan2(−z, x) at the zenith.
fn polar(pole: usize, d: DVec3) -> (f64, f64) {
    let rho = d.x.hypot(d.z);
    if pole == 0 {
        (rho.atan2(-d.y), d.z.atan2(d.x))
    } else {
        (rho.atan2(d.y), (-d.z).atan2(d.x))
    }
}

/// The direction at α and 18.3's φ from pole `pole`: [`polar`]'s inverse.
fn from_polar(pole: usize, alpha: f64, phi: f64) -> DVec3 {
    let (sa, ca) = alpha.sin_cos();
    let (sp, cp) = phi.sin_cos();
    if pole == 0 {
        DVec3::new(sa * cp, -ca, sa * sp)
    } else {
        DVec3::new(sa * cp, ca, -sa * sp)
    }
}

/// A patch for [`capped_color`]: its side and its pixels, straight-alpha
/// RGBA8 sRGB, `side × side`, row-major from the top-left, as
/// [`glyph_rgba`] makes them.
pub type PatchPixels<'a> = (u32, &'a [u8]);

/// `pattern` at `d` with 18.3's caps over it, display-referred as
/// [`color`] is: the scene's colour taken to linear light by the sRGB
/// EOTF, then the cap of d's pole blended over it with the weight
/// w = 1 − smoothstep(α_cap − e, α_cap, α), e the cap's soft edge (a step
/// of ½ at α_cap when e is 0), so that the edge lies inside α_cap. A patch
/// (its pixels from `patches`, by pole, nadir first) is sampled at
/// [`capped_uv`] bilinearly between its own texels' centres, clamped at
/// its edges, each texel taken to linear light and premultiplied by its
/// alpha, and blended as pic · (1 − w · a) + w · rgb; a fill blends
/// pic · (1 − w) + w · ring, ring the scene at (φ, α_cap + `ring_deg`),
/// that angle clamped to [0°, 180°]. Then the sRGB OETF. A pole whose
/// cap is a patch with no pixels given draws no cap.
pub fn capped_color(
    pattern: Pattern,
    d: DVec3,
    frame: u32,
    caps: &Caps,
    patches: [Option<PatchPixels<'_>>; 2],
) -> Rgb {
    capped_color_by(pattern, d, frame, caps, patches, capped_uv)
}

/// [`capped_color`] with the patch's uv from `uv_of`: its own tests' way
/// to hold a mapping written wrong to the same checks.
fn capped_color_by(
    pattern: Pattern,
    d: DVec3,
    frame: u32,
    caps: &Caps,
    patches: [Option<PatchPixels<'_>>; 2],
    uv_of: impl Fn(&Caps, DVec3) -> Option<(usize, [f64; 2])>,
) -> Rgb {
    let d = d.normalize();
    let pic = color(pattern, d, frame);
    let Some((pole, cap)) = cap_of(caps, d) else {
        return pic;
    };
    let (alpha, phi) = polar(pole, d);
    let a_cap = cap.cap_deg.to_radians();
    let e = cap.edge_deg.to_radians();
    let w = if e > 0.0 {
        1.0 - smoothstep(a_cap - e, a_cap, alpha)
    } else if alpha < a_cap {
        1.0
    } else if alpha == a_cap {
        0.5
    } else {
        0.0
    };
    if w <= 0.0 {
        return pic;
    }
    let lin = pic.map(srgb_to_linear);
    let out = match &cap.mode {
        CapMode::Fill { ring_deg } => {
            let a_r = (a_cap + ring_deg.to_radians()).clamp(0.0, std::f64::consts::PI);
            let ring = color(pattern, from_polar(pole, a_r, phi), frame).map(srgb_to_linear);
            [0, 1, 2].map(|k| lin[k] * (1.0 - w) + w * ring[k])
        }
        CapMode::Patch { .. } => {
            let (Some((side, pixels)), Some((_, uv))) = (patches[pole], uv_of(caps, d)) else {
                return pic;
            };
            let t = patch_bilinear(side, pixels, uv);
            [0, 1, 2].map(|k| lin[k] * (1.0 - w * t[3]) + w * t[k])
        }
    };
    out.map(|v| linear_to_srgb(v.clamp(0.0, 1.0)))
}

/// Hermite's smoothstep from `a` to `b`.
fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A patch's premultiplied linear RGBA at `uv`, bilinear between its
/// texels' centres at ((i + ½) / side, (j + ½) / side), clamped at its
/// edges.
fn patch_bilinear(side: u32, pixels: &[u8], uv: [f64; 2]) -> [f64; 4] {
    let n = i64::from(side);
    let texel = |i: i64, j: i64| {
        let (i, j) = (i.clamp(0, n - 1) as usize, j.clamp(0, n - 1) as usize);
        let k = 4 * (j * side as usize + i);
        let a = f64::from(pixels[k + 3]) / 255.0;
        [
            srgb_to_linear(f64::from(pixels[k]) / 255.0) * a,
            srgb_to_linear(f64::from(pixels[k + 1]) / 255.0) * a,
            srgb_to_linear(f64::from(pixels[k + 2]) / 255.0) * a,
            a,
        ]
    };
    let x = uv[0] * f64::from(side) - 0.5;
    let y = uv[1] * f64::from(side) - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let (a, b, c, e) = (
        texel(x0, y0),
        texel(x0 + 1, y0),
        texel(x0, y0 + 1),
        texel(x0 + 1, y0 + 1),
    );
    [0, 1, 2, 3].map(|k| {
        let top = a[k] * (1.0 - fx) + b[k] * fx;
        let bottom = c[k] * (1.0 - fx) + e[k] * fx;
        top * (1.0 - fy) + bottom * fy
    })
}

/// The sRGB EOTF: a display value to linear light.
fn srgb_to_linear(v: f64) -> f64 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// The sRGB OETF: linear light to a display value.
fn linear_to_srgb(l: f64) -> f64 {
    if l <= 0.003_130_8 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

/// Read the frame counter back from an equirect image (e.g. a decoded
/// frame). `None` if any bit is ambiguous.
pub fn decode_frame_code(img: &RgbImage) -> Option<u32> {
    let mut n = 0;
    for bit in 0..FRAME_CODE_BITS {
        let d = LonLat {
            lon: (FRAME_CODE_LON0 + bit as f64 * FRAME_CODE_STEP).to_radians(),
            lat: FRAME_CODE_LAT.to_radians(),
        }
        .to_dir();
        let c = img.sample_equirect(d);
        let l = (c[0] + c[1] + c[2]) / 3.0;
        if l > 0.75 {
            n |= 1 << bit;
        } else if l > 0.25 {
            return None;
        }
    }
    Some(n)
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::*;

    #[test]
    fn rendering_is_deterministic() {
        let a = render_equirect(Pattern::Grid, 64, 32, 7, 2);
        let b = render_equirect(Pattern::Grid, 64, 32, 7, 2);
        assert_eq!(a.pixels, b.pixels);
    }

    #[test]
    fn axis_markers_are_where_documented() {
        let img = render_equirect(Pattern::Grid, 360, 180, 0, 1);
        for (axis, c) in AXIS_MARKERS {
            assert_eq!(img.sample_equirect(axis), c, "{axis:?}");
        }
    }

    #[test]
    fn axis_labels_are_drawn_in_their_discs() {
        for (i, (axis, c)) in AXIS_MARKERS.into_iter().enumerate() {
            let up = AXIS_LABEL_UP[i];
            let right = axis.cross(up);
            let mut glyph = String::new();
            for row in 0..7 {
                for col in 0..5 {
                    // Cell centre, in the disc's tangent plane.
                    let x = (col as f64 - 2.0) * AXIS_LABEL_CELL;
                    let y = (3.0 - row as f64) * AXIS_LABEL_CELL;
                    let d = (axis + right * x + up * y).normalize();
                    let got = color(Pattern::Grid, d, 0);
                    glyph.push(if got == c {
                        '.'
                    } else {
                        assert_eq!(got, axis_label_ink(c), "{} ({col}, {row})", AXIS_LABELS[i]);
                        '#'
                    });
                }
                glyph.push('\n');
            }
            let want: String = AXIS_GLYPHS.iter().map(|r| format!("{}\n", r[i])).collect();
            assert_eq!(glyph, want, "{}", AXIS_LABELS[i]);
            // Inked somewhere, and never at the centre.
            assert!(glyph.contains('#'));
            assert_eq!(&glyph[3 * 6 + 2..3 * 6 + 3], ".");
            assert_ne!(axis_label_ink(c), c);
        }
    }

    #[test]
    fn frame_code_round_trips() {
        for n in [0u32, 1, 2, 5, 255, 1234, 65535] {
            let img = render_equirect(Pattern::Grid, 720, 360, n, 1);
            assert_eq!(decode_frame_code(&img), Some(n));
        }
    }

    /// A view of the 1° checker in which pixel column `i` spans longitude
    /// `[i + shift, i + 1 + shift)` degrees and every row lies inside one
    /// cell's latitudes, (10°, 11°): a pixel per cell, offset by `shift`.
    fn checker_strip(shift: f64) -> impl Fn(f64, f64) -> Option<DVec3> + Sync {
        move |x: f64, y: f64| {
            Some(
                LonLat {
                    lon: (x + shift).to_radians(),
                    lat: (10.0 + y.fract().clamp(0.01, 0.99)).to_radians(),
                }
                .to_dir(),
            )
        }
    }

    #[test]
    fn the_ideal_is_the_mean_of_the_pattern_over_each_pixel() {
        // Aligned with the cells, each pixel is one cell: 0.9 and 0.1 in
        // turn. Half a cell off, each pixel is half of two: their mean,
        // 0.5, for any even n. n = 1 samples the centre only, one cell.
        let aligned = render_view_ideal(Pattern::HighFrequency, checker_strip(0.0), (8, 2), 4);
        for x in 0..8 {
            let want = if x % 2 == 0 { 0.9 } else { 0.1 };
            for y in 0..2 {
                for c in aligned.get(x, y) {
                    assert!((c - want).abs() < 1e-12, "({x}, {y}): {c}");
                }
            }
        }
        let halves = render_view_ideal(Pattern::HighFrequency, checker_strip(0.5), (8, 2), 4);
        assert!(
            halves
                .pixels
                .iter()
                .flatten()
                .all(|c| (c - 0.5).abs() < 1e-12)
        );
        let centre = render_view_ideal(Pattern::HighFrequency, checker_strip(0.25), (8, 1), 1);
        assert_eq!(centre.get(0, 0), [0.9; 3]);
        assert_eq!(centre.get(1, 0), [0.1; 3]);
        // A third of a cell off with 3 × 3 samples: two thirds of one
        // cell and one third of the next.
        let thirds = render_view_ideal(Pattern::HighFrequency, checker_strip(1.0 / 3.0), (2, 1), 3);
        assert!((thirds.get(0, 0)[0] - (2.0 * 0.9 + 0.1) / 3.0).abs() < 1e-12);
        assert!((thirds.get(1, 0)[0] - (2.0 * 0.1 + 0.9) / 3.0).abs() < 1e-12);
    }

    #[test]
    fn the_ideal_shows_black_where_the_view_shows_nothing() {
        // Only the left half of each pixel shows the front marker (red).
        let half = |x: f64, _y: f64| (x.fract() < 0.5).then_some(DVec3::NEG_Z);
        let img = render_view_ideal(Pattern::Grid, half, (3, 2), 4);
        for p in &img.pixels {
            assert_eq!(*p, [0.5, 0.0, 0.0]);
        }
        let none = render_view_ideal(Pattern::Grid, |_, _| None, (2, 2), 2);
        assert!(none.pixels.iter().flatten().all(|&c| c == 0.0));
        assert_eq!(
            render_view_ideal(Pattern::Grid, |_, _| None, (0, 3), 2)
                .pixels
                .len(),
            0
        );
    }

    #[test]
    fn the_ideal_is_the_same_on_every_run() {
        // Rows are dealt to threads in turn and each pixel is worked out
        // on its own, so neither the run nor the thread count changes a
        // byte, and a shorter picture agrees on the rows it shares.
        let view = |x: f64, y: f64| {
            Some(
                LonLat {
                    lon: (x * 3.7).to_radians(),
                    lat: (y * 2.9 - 40.0).to_radians(),
                }
                .to_dir(),
            )
        };
        let a = render_view_ideal(Pattern::Grid, view, (24, 37), 3);
        let b = render_view_ideal(Pattern::Grid, view, (24, 37), 3);
        assert_eq!(a.pixels, b.pixels);
        for threads in [1, 3, 16, 40] {
            let c = ideal_on_threads(|d| color(Pattern::Grid, d, 0), view, (24, 37), 3, threads);
            assert_eq!(a.pixels, c.pixels, "{threads} threads");
        }
        let top = render_view_ideal(Pattern::Grid, view, (24, 2), 3);
        assert_eq!(top.pixels[..], a.pixels[..48]);
    }

    #[test]
    fn seam_stripes_meet_across_the_seam() {
        // Directly behind, the two sides of the seam are the same stripe.
        let l = color(
            Pattern::Seam,
            LonLat {
                lon: (179.9f64).to_radians(),
                lat: 0.0,
            }
            .to_dir(),
            0,
        );
        let r = color(
            Pattern::Seam,
            LonLat {
                lon: (-179.9f64).to_radians(),
                lat: 0.0,
            }
            .to_dir(),
            0,
        );
        assert_eq!(l, r);
    }

    /// The direction at azimuth `along` (from +X towards +Y) and elevation
    /// `off` off the seam z = 0, both in degrees.
    fn seam_dir(along: f64, off: f64) -> DVec3 {
        let (sa, ca) = along.to_radians().sin_cos();
        let (so, co) = off.to_radians().sin_cos();
        DVec3::new(co * ca, co * sa, so)
    }

    /// Whether `SeamLines` shows line `k`'s color at `along` and `off`.
    fn on_line(k: usize, along: f64, off: f64) -> bool {
        color(Pattern::SeamLines, seam_dir(along, off), 0) == SEAM_LINE_COLORS[k % 2]
    }

    /// `SeamLines` draws tilted great circles that cross both side seams
    /// (the great circle z = 0).
    #[test]
    fn seam_lines_cross_both_side_seams() {
        for (k, (along, tilt)) in SEAM_LINES.into_iter().enumerate() {
            // Within 50° of +X, so the far crossing is within 50° of −X.
            assert!(along.abs() <= 50.0, "line {k}");
            for far in [false, true] {
                let at = if far { along + 180.0 } else { along };
                assert!(on_line(k, at, 0.0), "line {k} at {at}°");
                // At elevation β the line lies at azimuth α + δ, where
                // its plane's normal (sin τ sin α, −sin τ cos α, cos τ)
                // meets cos β (cos(α + δ), sin(α + δ), 0) + sin β ẑ at a
                // right angle: cos τ sin β = sin τ cos β sin δ, so sin δ
                // = tan β / tan τ. On the far side sin(180° + δ) = −sin δ,
                // so the line leans the other way.
                for off in [-10.0f64, -5.0, 5.0, 10.0] {
                    let lean = (off.to_radians().tan() / tilt.to_radians().tan())
                        .asin()
                        .to_degrees();
                    let shift = if far { -lean } else { lean };
                    assert!(on_line(k, at + shift, off), "line {k} at {at}°, {off}°");
                    // Control: a line square to the seam would pass here.
                    must_fail("a line square to the seam", on_line(k, at, off));
                }
            }
            // Control: half a degree along the seam is 0.5° · sin 55° =
            // 0.41° from the line, beyond its half-width of 0.3°.
            must_fail("half a degree off the line", on_line(k, along + 0.5, 0.0));
        }
    }

    /// Whether `pattern` shows `SeamLines`' checker at `along` and `off`:
    /// gray, the ramp plus or minus the contrast, with the same sign
    /// across the cell and the other a cell along and a cell across.
    fn checker_at(pattern: Pattern, along: f64, off: f64) -> bool {
        let at = |a: f64, o: f64| color(pattern, seam_dir(a, o), 0);
        let term = |a: f64, o: f64| at(a, o)[0] - seam_ramp(a);
        let c = at(along, off);
        let across = if off + 1.0 < SEAM_CHECKER_BAND {
            off + 1.0
        } else {
            off - 1.0
        };
        c[0] == c[1]
            && c[1] == c[2]
            && (term(along, off).abs() - SEAM_CHECKER_CONTRAST).abs() < 1e-12
            && (term(along + 0.3, off + 0.3) - term(along, off)).abs() < 1e-12
            && (term(along + 1.0, off) + term(along, off)).abs() < 1e-12
            && (term(along, across) + term(along, off)).abs() < 1e-12
    }

    /// `SeamLines` holds a 1° checker within ±15° of the seam and a
    /// luminance ramp beyond it.
    #[test]
    fn seam_lines_has_a_checker_near_the_seam_and_a_ramp() {
        // No line comes within 15° of the seam between 62° and 118° of
        // azimuth either way round: a line at τ = 55° reaches 15° off the
        // seam asin(tan 15° / tan 55°) = 10.8° along it, so the lines
        // crossing at 48° and 132° (48° + 180°) stop at 58.8° and 121.2°.
        for along in [62.5, 80.5, 100.5, 116.5, -63.5, -99.5] {
            for off in [-14.5, -7.5, -0.5, 0.5, 7.5, 14.5] {
                assert!(
                    checker_at(Pattern::SeamLines, along, off),
                    "{along}°, {off}°"
                );
            }
            // Beyond the band, the ramp alone.
            for off in [15.5, 16.5, 40.0, -15.5, -60.0] {
                // The azimuth comes back from the direction within a few
                // ulps, so the level does too.
                let c = color(Pattern::SeamLines, seam_dir(along, off), 0);
                assert!(
                    c.iter().all(|v| (v - seam_ramp(along)).abs() < 1e-12),
                    "{along}°, {off}°: {c:?}"
                );
                // Control: no checker there.
                must_fail(
                    "a checker beyond the band",
                    checker_at(Pattern::SeamLines, along, off),
                );
            }
        }
        // The ramp runs from 0.2 at +X to 0.65 at −X, through 0.425 at
        // ±Y, the same either way round, so it has no step. Its bright
        // cells at −X reach 0.65 + 0.15, the peak.
        assert_eq!(seam_ramp(0.0), 0.2);
        assert!((seam_ramp(90.0) - 0.425).abs() < 1e-15);
        assert_eq!(seam_ramp(-90.0), seam_ramp(90.0));
        assert!((seam_ramp(180.0) - 0.65).abs() < 1e-15);
        assert_eq!(seam_ramp(-180.0), seam_ramp(180.0));
        assert!((seam_ramp(180.0) + SEAM_CHECKER_CONTRAST - SEAM_LINES_PEAK).abs() < 1e-15);
        let far_off = |along: f64| color(Pattern::SeamLines, seam_dir(along, 30.0), 0)[0];
        assert!(far_off(100.0) > far_off(80.0));
        assert!((far_off(100.0) - far_off(80.0) - 0.45 * 20.0 / 180.0).abs() < 1e-12);
        // Control: the Seam pattern has no checker there.
        must_fail(
            "the Seam pattern's checker",
            checker_at(Pattern::Seam, 80.5, 0.5),
        );
    }

    /// BT.709's luma of a display value.
    fn luma(c: Rgb) -> f64 {
        0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
    }

    /// The direction at α degrees from pole `pole` (0 −Y, 1 +Y) and
    /// azimuth `az` degrees about it.
    fn at_pole(pole: usize, alpha: f64, az: f64) -> DVec3 {
        let (sa, ca) = alpha.to_radians().sin_cos();
        let (sz, cz) = az.to_radians().sin_cos();
        let y = if pole == 0 { -ca } else { ca };
        DVec3::new(sa * cz, y, sa * sz)
    }

    /// The largest luma variance over the 1°-wide rings about either pole
    /// from 12° to 45° of `scene`, each sampled at 10 α by 360 azimuths.
    fn worst_ring_variance(scene: impl Fn(DVec3) -> Rgb) -> f64 {
        let mut worst: f64 = 0.0;
        for pole in 0..2 {
            for a in 12..45 {
                let mut l = Vec::with_capacity(3600);
                for k in 0..10 {
                    for az in 0..360 {
                        let alpha = f64::from(a) + (f64::from(k) + 0.5) / 10.0;
                        l.push(luma(scene(at_pole(pole, alpha, f64::from(az)))));
                    }
                }
                let n = l.len() as f64;
                let mean = l.iter().sum::<f64>() / n;
                let var = l.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n;
                worst = worst.max(var);
            }
        }
        worst
    }

    /// The bound on that variance, from the scene's formula: over a ring
    /// at α the luma is L(α) + TILT · sin α · cos φ, whose variance is
    /// (TILT · sin α)² / 2, at most at the outer ring's 46°; and α's own
    /// spread across 1° adds RISE² / 12 a degree². Both times 1.01 for
    /// the sampling.
    fn ring_variance_bound() -> f64 {
        let tilt = (TRIPOD_TILT * 46f64.to_radians().sin()).powi(2) / 2.0;
        let rise = TRIPOD_RISE_PER_DEG.powi(2) / 12.0;
        (tilt + rise) * 1.01
    }

    /// The darkest luma a tripod disc may have: 0.06, where the ground
    /// and the sky are 0.34 and more.
    const DISC_LUMA_MAX: f64 = 0.06;

    /// Whether every direction within the disc's radius of pole `pole`,
    /// on a 0.5° grid of α and azimuth, is darker than [`DISC_LUMA_MAX`].
    fn disc_is_dark(scene: impl Fn(DVec3) -> Rgb, pole: usize) -> bool {
        (0..20).all(|a| {
            (0..720).all(|z| {
                let d = at_pole(pole, f64::from(a) * 0.5, f64::from(z) * 0.5);
                luma(scene(d)) < DISC_LUMA_MAX
            })
        })
    }

    #[test]
    fn the_tripod_scene_has_its_discs_on_a_smooth_ground() {
        let tripod = |d: DVec3| color(Pattern::Tripod, d, 0);
        // Static, as moves() says.
        let d = at_pole(0, 30.0, 40.0);
        assert_eq!(color(Pattern::Tripod, d, 0), color(Pattern::Tripod, d, 17));
        // The discs: dark within TRIPOD_DISC_DEG of each pole, and their
        // edges where TRIPOD_DISC_DEG says.
        for pole in 0..2 {
            assert!(disc_is_dark(tripod, pole), "pole {pole}'s disc");
            assert!(luma(tripod(at_pole(pole, TRIPOD_DISC_DEG - 0.01, 10.0))) < DISC_LUMA_MAX);
            assert!(luma(tripod(at_pole(pole, TRIPOD_DISC_DEG + 0.01, 10.0))) > 0.3);
        }
        // Between 12° and 45° of either pole, the ground's or the sky's
        // luma: its colour's, plus RISE · α, plus TILT · d.x.
        for (pole, base) in [(0, [0.40, 0.34, 0.26]), (1, [0.42, 0.52, 0.66])] {
            for a in 24..=90 {
                let alpha = f64::from(a) * 0.5;
                for z in 0..72 {
                    let d = at_pole(pole, alpha, f64::from(z) * 5.0);
                    let want = luma(base) + TRIPOD_RISE_PER_DEG * alpha + TRIPOD_TILT * d.x;
                    let got = luma(tripod(d));
                    assert!(
                        (got - want).abs() < 1e-9,
                        "pole {pole} at {alpha}°: {got} {want}"
                    );
                }
            }
        }
        // Smooth: every ring's luma variance under the formula's bound.
        let bound = ring_variance_bound();
        let worst = worst_ring_variance(tripod);
        eprintln!(
            "tripod: worst ring variance {worst:.3e} ({:.2} LSB²) against {bound:.3e} ({:.2} LSB²)",
            worst * 65025.0,
            bound * 65025.0
        );
        assert!(worst <= bound, "{worst} > {bound}");
        // Controls: Grid's axis discs, graticule and colours sit in those
        // rings, and a scene with its +Y disc left out has no dark disc
        // there.
        let grid = worst_ring_variance(|d| color(Pattern::Grid, d, 0));
        must_fail("Grid's rings as smooth as the ground", grid <= bound);
        eprintln!("tripod: Grid's worst ring variance {grid:.3e}");
        must_fail(
            "the tripod scene with its +Y disc left out",
            disc_is_dark(|d| tripod_color(d.normalize(), [true, false]), 1),
        );
    }

    /// The caps of the patch rows: a patch at each pole, 20° wide with no
    /// edge, turned by `rotation_deg`.
    fn glyph_caps(rotation_deg: f64) -> Caps {
        let cap = || {
            Some(Box::new(Cap {
                mode: CapMode::Patch {
                    path: "/glyph.png".into(),
                    fingerprint: spherecut_core::project::Fingerprint {
                        bytes: 0,
                        head: String::new(),
                    },
                },
                cap_deg: 20.0,
                edge_deg: 0.0,
                rotation_deg,
            }))
        };
        Caps {
            nadir: cap(),
            zenith: cap(),
        }
    }

    /// `rgba` (`side × side`) mirrored left to right, or top to bottom.
    fn flipped(rgba: &[u8], side: u32, left_right: bool) -> Vec<u8> {
        let s = side as usize;
        let mut out = vec![0; rgba.len()];
        for y in 0..s {
            for x in 0..s {
                let (sx, sy) = if left_right {
                    (s - 1 - x, y)
                } else {
                    (x, s - 1 - y)
                };
                out[4 * (y * s + x)..4 * (y * s + x) + 4]
                    .copy_from_slice(&rgba[4 * (sy * s + sx)..4 * (sy * s + sx) + 4]);
            }
        }
        out
    }

    /// How many of F's 35 cells a view of a patched pole shows as 18.3
    /// says it must: upright and unmirrored, the PNG's top at the view's
    /// top, turned clockwise as seen by `rotation_deg`. Each cell's centre
    /// is put where the view shows it, from the view's own geometry alone
    /// (a 90° rectilinear view centred on the pole: a point α from the
    /// pole lies 128 · tan α px from its middle), and the picture there is
    /// read as ink (luma over 0.7) or not, against F's glyph.
    fn upright_cells(img: &RgbImage, rotation_deg: f64) -> usize {
        let side = 256;
        let g = glyph_layout(side);
        let (sr, cr) = rotation_deg.to_radians().sin_cos();
        let mut right = 0;
        for row in 0..7 {
            for col in 0..5 {
                let [u, v] = g.centre_uv(side, (col, row));
                let (ox, oy) = (u - 0.5, v - 0.5);
                // Clockwise as seen, y down.
                let (sx, sy) = (ox * cr - oy * sr, ox * sr + oy * cr);
                let r = sx.hypot(sy);
                let alpha = 2.0 * 20f64.to_radians() * r;
                let px = 128.0 * alpha.tan() / r;
                let (x, y) = ((128.0 + sx * px) as u32, (128.0 + sy * px) as u32);
                let ink = luma(img.get(x, y)) > 0.7;
                if ink == axis_label_inked(0, (col, row)) {
                    right += 1;
                }
            }
        }
        right
    }

    /// The caps' ideal through rung's view `k` (2 up, 3 down), with
    /// `patch` at both poles turned by `rotation_deg` and the uv by
    /// `uv_of`, at 2 samples a side: the cells' centres are 7 px apart.
    fn capped_view(k: usize, patch: &[u8], rotation_deg: f64, uv_of: UvOf) -> RgbImage {
        let shot = crate::rung::whole_view(k);
        let lens = shot.lens.unwrap();
        let caps = glyph_caps(rotation_deg);
        let p = Some((256, patch));
        render_view_with(
            |d| capped_color_by(Pattern::Tripod, d, 0, &caps, [p, p], uv_of),
            |x, y| {
                Some(shot.turn * lens.unproject(spherecut_sphere::pixel::to_lens(shot.size, x, y)))
            },
            shot.size,
            2,
        )
    }

    /// A patch's uv by pole, as [`capped_uv`] gives it.
    type UvOf = fn(&Caps, DVec3) -> Option<(usize, [f64; 2])>;

    /// 18.3's uv with the zenith's φ taken as the nadir's, atan2(z, x).
    fn uv_zenith_as_nadir(caps: &Caps, d: DVec3) -> Option<(usize, [f64; 2])> {
        let (pole, _) = capped_uv(caps, d)?;
        let flipped = DVec3::new(d.x, -d.y.abs(), d.z);
        let (_, uv) = capped_uv(caps, flipped)?;
        Some((pole, uv))
    }

    /// 18.3's uv with the turn's sign flipped: φ + r.
    fn uv_turned_back(caps: &Caps, d: DVec3) -> Option<(usize, [f64; 2])> {
        let (pole, [u, v]) = capped_uv(caps, d)?;
        let cap = if pole == 0 { &caps.nadir } else { &caps.zenith };
        let r = 2.0 * cap.as_deref()?.rotation_deg.to_radians();
        // (cos(φ − r), sin(φ − r)) turned by 2r is (cos(φ + r), sin(φ + r)).
        let (x, y) = (u - 0.5, v - 0.5);
        let (s, c) = r.sin_cos();
        Some((pole, [0.5 + x * c - y * s, 0.5 + x * s + y * c]))
    }

    #[test]
    fn the_capped_ideal_shows_f_upright_at_both_poles() {
        let glyph = glyph_rgba(256);
        // Looking down (rung's view 3) −Z is at the view's top and +X at
        // its right; looking up (2) +Z is at the top: so the bar, at the
        // view's top, points forward at the nadir and backward at the
        // zenith, as 18.3 puts forward at the nadir PNG's top and the
        // zenith PNG's bottom.
        for (k, z) in [(3, -1.0), (2, 1.0)] {
            let shot = crate::rung::whole_view(k);
            let lens = shot.lens.unwrap();
            let at = |x: f64, y: f64| {
                shot.turn * lens.unproject(spherecut_sphere::pixel::to_lens(shot.size, x, y))
            };
            assert!(at(128.0, 0.0).z * z > 0.6, "view {k}'s top");
            assert!(at(256.0, 128.0).x > 0.6, "view {k}'s right");
        }
        for k in [3, 2] {
            for rotation in [0.0, 90.0] {
                let img = capped_view(k, &glyph, rotation, capped_uv);
                let right = upright_cells(&img, rotation);
                eprintln!("capped ideal, view {k} at {rotation}°: {right} of 35 cells");
                assert_eq!(right, 35, "view {k} at {rotation}°");
            }
            // Controls: the glyph mirrored either way, and at 90° the turn
            // the wrong way round.
            for lr in [true, false] {
                let img = capped_view(k, &flipped(&glyph, 256, lr), 0.0, capped_uv);
                let right = upright_cells(&img, 0.0);
                eprintln!("control, view {k}, flipped (left-right {lr}): {right} of 35 cells");
                must_fail("a flipped glyph read upright", right == 35);
            }
            let img = capped_view(k, &glyph, 90.0, uv_turned_back);
            must_fail("the turn's sign flipped", upright_cells(&img, 90.0) == 35);
        }
        // Control: the zenith mapped with the nadir's φ shows F mirrored.
        let img = capped_view(2, &glyph, 0.0, uv_zenith_as_nadir);
        must_fail(
            "the zenith's φ as the nadir's",
            upright_cells(&img, 0.0) == 35,
        );
        // The references' hand-built directions, at α_cap / 2 = 10°.
        let (s, c) = 10f64.to_radians().sin_cos();
        let caps = glyph_caps(0.0);
        let want = [
            (0.75, 0.5),
            (0.5, 0.75),
            (0.25, 0.5),
            (0.5, 0.25),
            (0.5, 0.5),
        ];
        let nadir = [
            DVec3::new(s, -c, 0.0),
            DVec3::new(0.0, -c, s),
            DVec3::new(-s, -c, 0.0),
            DVec3::new(0.0, -c, -s),
            DVec3::NEG_Y,
        ];
        let zenith = [
            DVec3::new(s, c, 0.0),
            DVec3::new(0.0, c, -s),
            DVec3::new(-s, c, 0.0),
            DVec3::new(0.0, c, s),
            DVec3::Y,
        ];
        for (pole, dirs) in [(0, nadir), (1, zenith)] {
            for (d, (u, v)) in dirs.into_iter().zip(want) {
                let (p, uv) = capped_uv(&caps, d).unwrap();
                assert_eq!(p, pole);
                assert!(
                    (uv[0] - u).abs() < 1e-12 && (uv[1] - v).abs() < 1e-12,
                    "{d}: {uv:?}"
                );
            }
            let (_, uv) = capped_uv(&glyph_caps(90.0), dirs[0]).unwrap();
            assert!(
                (uv[0] - 0.5).abs() < 1e-12 && (uv[1] - 0.25).abs() < 1e-12,
                "{uv:?}"
            );
        }
    }

    #[test]
    fn glyph_rgba_is_f_on_a_clear_ground() {
        let side = 256;
        let g = glyph_layout(side);
        assert!(g.cell >= 16, "{g:?}");
        assert!(g.left >= g.cell && g.top >= g.cell, "{g:?}");
        let rgba = glyph_rgba(side);
        assert_eq!(rgba.len(), 256 * 256 * 4);
        // Each texel is ink, opaque, exactly where F's cells are, and
        // clear elsewhere.
        let matches = |rgba: &[u8], letter: usize| {
            (0..side).all(|y| {
                (0..side).all(|x| {
                    let i = 4 * (y * side + x) as usize;
                    let ink = g.cell_at(x, y).is_some_and(|c| axis_label_inked(letter, c));
                    rgba[i + 3] == if ink { 255 } else { 0 }
                })
            })
        };
        let clear = |rgba: &[u8]| rgba.chunks(4).all(|t| t == GLYPH_INK || t == [0, 0, 0, 0]);
        assert!(matches(&rgba, 0));
        assert!(clear(&rgba));
        // Controls: the texels read as R, and one ground texel's alpha 1.
        must_fail("F read as R", matches(&rgba, 1));
        let mut touched = rgba.clone();
        touched[3] = 1;
        must_fail("a ground texel at alpha 1", clear(&touched));
    }
}
