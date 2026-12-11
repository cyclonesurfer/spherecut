//! Checks from outside the seam (M3 plan 8.6 and 8.8): which way is up,
//! by the stitched horizon and the sky; the camera's own thumbnail
//! against our stitch; take 15's covered lens; and the image circle's
//! centre (3.2's U13).
//!
//! The horizon and the registration read a stitched equirect's luma,
//! BT.709's weights of the picture's values as they are, and each pixel
//! counts by the solid angle it covers. Neither is fitted to: they say
//! which way a camera calls up and forward.

use std::f64::consts::PI;

use glam::{DMat3, DQuat, DVec2, DVec3};
use serde::{Deserialize, Serialize};
use spherecut_sphere::equirect;
use spherecut_sphere::rig::{QuarterTurn, Rig, RigError};

use super::{FitError, nan};
use crate::ViewParams;
use crate::reference::{ImageF64, LensPair, RigOptions, render_rig_of};

/// How far from the equator the up-and-down rule lets the stitched
/// horizon lie, in degrees (8.6).
pub const LEVEL_DEG: f64 = 5.0;

/// How far from identity the thumbnail's registration may lie and still
/// agree with our stitch, in degrees (8.6).
pub const AGREES_DEG: f64 = 1.0;

/// The size of the equirect the up-and-down rule stitches under each
/// quarter turn.
const UPRIGHT_SIZE: (u32, u32) = (512, 256);

/// The least contrast across a great circle that counts as a horizon:
/// the brighter side's mean luma less the darker's, over their sum.
const MIN_CONTRAST: f64 = 0.02;

/// An equirect's luma, row after row from the top.
#[derive(Debug, Clone)]
struct Luma {
    width: usize,
    height: usize,
    values: Vec<f64>,
}

impl Luma {
    /// BT.709's luma of each pixel of `image`, from its values as they
    /// are. A picture whose data isn't its size's is taken as empty.
    fn of(image: &ImageF64) -> Luma {
        let (width, height) = (image.width as usize, image.height as usize);
        if image.data.len() != 3 * width * height {
            return Luma {
                width: 0,
                height: 0,
                values: Vec::new(),
            };
        }
        Luma {
            width,
            height,
            values: image
                .data
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
                .collect(),
        }
    }

    /// The picture at half the size, each pixel the mean of four, or
    /// `None` where a side is odd or would vanish.
    fn halved(&self) -> Option<Luma> {
        let even = self.width.is_multiple_of(2) && self.height.is_multiple_of(2);
        if !even || self.width < 4 || self.height < 4 {
            return None;
        }
        let (width, height) = (self.width / 2, self.height / 2);
        let at = |x: usize, y: usize| self.values[y * self.width + x];
        let values = (0..width * height)
            .map(|i| {
                let (x, y) = (2 * (i % width), 2 * (i / width));
                0.25 * (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1))
            })
            .collect();
        Some(Luma {
            width,
            height,
            values,
        })
    }

    /// The picture halved until it is at most `width` wide, or as far as
    /// it halves.
    fn at_most(&self, width: usize) -> Luma {
        let mut small = self.clone();
        while small.width > width {
            match small.halved() {
                Some(half) => small = half,
                None => break,
            }
        }
        small
    }

    /// Every `stride`th pixel of every `stride`th row: the direction its
    /// centre looks along, the solid angle it stands for, and its luma.
    fn samples(&self, stride: usize) -> Vec<Sample> {
        let stride = stride.max(1);
        // A pixel's direction is its column's on the equator, drawn in
        // towards the axis by its row's latitude.
        let columns: Vec<DVec3> = (0..self.width)
            .map(|x| equirect::to_dir(DVec2::new((x as f64 + 0.5) / self.width as f64, 0.5)))
            .collect();
        let mut samples = Vec::new();
        for y in (stride / 2..self.height).step_by(stride) {
            let latitude = (0.5 - (y as f64 + 0.5) / self.height as f64) * PI;
            let (sin, cos) = latitude.sin_cos();
            for x in (stride / 2..self.width).step_by(stride) {
                samples.push(Sample {
                    dir: DVec3::new(columns[x].x * cos, sin, columns[x].z * cos),
                    weight: cos,
                    luma: self.values[y * self.width + x],
                });
            }
        }
        samples
    }

    /// The luma along `dir`, between the four pixels about it: the
    /// columns wrap, and the rows stop at the poles.
    fn along(&self, dir: DVec3) -> f64 {
        let uv = equirect::from_dir(dir);
        let x = uv.x * self.width as f64 - 0.5;
        let y = (uv.y * self.height as f64 - 0.5).clamp(0.0, self.height as f64 - 1.0);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let column = |x: f64| (x.rem_euclid(self.width as f64)) as usize % self.width;
        let row = |y: f64| (y as usize).min(self.height - 1);
        let at = |x: f64, y: f64| self.values[row(y) * self.width + column(x)];
        let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
        let bottom = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    /// The angle a pixel spans along the equator, in radians.
    fn pixel(&self) -> f64 {
        2.0 * PI / self.width.max(1) as f64
    }
}

/// One pixel of an equirect, as a point of the sphere.
#[derive(Debug, Clone, Copy)]
struct Sample {
    dir: DVec3,
    /// The solid angle the pixel covers, over a pixel's at the equator.
    weight: f64,
    luma: f64,
}

/// The horizon of a stitched equirect.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Horizon {
    /// How far the horizon's plane tilts from the equator, in degrees,
    /// from 0 to 90 whichever side of it the sky is on; NaN where the
    /// picture shows no horizon.
    #[serde(with = "nan")]
    pub tilt_deg: f64,
    /// The mean luma of the picture's upper hemisphere over its lower
    /// hemisphere's: above 1 with the sky up. NaN for a black picture.
    #[serde(with = "nan")]
    pub upper_over_lower: f64,
    /// The rotation from the rig's axes to level, which `Level::Horizon`
    /// reads: the one that puts the horizon on the equator with its
    /// brighter side up, a turn of [`LEVEL_DEG`] at most. It is taken
    /// only from a horizon that is [`Horizon::upright`]. Any other
    /// gives the identity, as a picture with no horizon does, and the
    /// rig's own down stands: indoors the great circle of the most
    /// contrast is a wall's or a window's, and a level from it would
    /// put the nadir where the tripod isn't.
    pub level: DQuat,
}

impl Horizon {
    /// Whether the picture is the right way up by 8.6's rule: the
    /// horizon within [`LEVEL_DEG`] of the equator, and the upper
    /// hemisphere brighter than the lower.
    pub fn upright(&self) -> bool {
        self.tilt_deg <= LEVEL_DEG && self.upper_over_lower > 1.0
    }
}

/// The sums a contrast is made of: each side's luma and weight.
#[derive(Debug, Clone, Copy, Default)]
struct Sides {
    above: [f64; 2],
    below: [f64; 2],
}

impl Sides {
    /// `sample` counted to the sides of the great circle about `up`. A
    /// sample within `edge` of the circle (the sine of its angle from
    /// it) counts partly to each side, so that the contrast changes
    /// smoothly as the circle turns through the pixels.
    fn count(&mut self, sample: &Sample, up: DVec3, edge: f64) {
        let side = (0.5 + 0.5 * sample.dir.dot(up) / edge).clamp(0.0, 1.0);
        self.above[0] += sample.weight * side * sample.luma;
        self.above[1] += sample.weight * side;
        self.below[0] += sample.weight * (1.0 - side) * sample.luma;
        self.below[1] += sample.weight * (1.0 - side);
    }

    /// How much brighter the upper side is than the lower: the two
    /// sides' mean lumas' difference over their sum.
    fn contrast(&self) -> f64 {
        let (above, below) = (self.above[0] / self.above[1], self.below[0] / self.below[1]);
        (above - below) / (above + below)
    }
}

/// How much brighter the side of the great circle about `up` is than
/// the other ([`Sides`]).
fn contrast(samples: &[Sample], up: DVec3, edge: f64) -> f64 {
    let mut sides = Sides::default();
    for sample in samples {
        sides.count(sample, up, edge);
    }
    sides.contrast()
}

/// How far a pole may lie from the one a [`Near`] was made about, as a
/// chord of the unit sphere: 4°.
const NEAR_REACH: f64 = 0.07;

/// A picture's samples near one great circle, with the rest summed to
/// its sides: the contrast about a pole within [`NEAR_REACH`] of the
/// circle's own reads the near samples alone, a twelfth of the picture.
struct Near {
    about: DVec3,
    far: Sides,
    near: Vec<Sample>,
}

impl Near {
    fn about(samples: &[Sample], about: DVec3, edge: f64) -> Near {
        // A pole within the reach moves no sample's distance from the
        // circle by more than the reach, so a sample further from the
        // anchor's circle than the reach and the edge stays whole on
        // its side.
        let band = NEAR_REACH + edge;
        let mut far = Sides::default();
        let mut near = Vec::new();
        for sample in samples {
            if sample.dir.dot(about).abs() < band {
                near.push(*sample);
            } else {
                far.count(sample, about, edge);
            }
        }
        Near { about, far, near }
    }

    /// [`contrast`] of the whole picture about `up`, made anew about
    /// `up` where that is out of reach.
    fn contrast(&mut self, samples: &[Sample], up: DVec3, edge: f64) -> f64 {
        if (up - self.about).length() > NEAR_REACH {
            *self = Near::about(samples, up, edge);
        }
        let mut sides = self.far;
        for sample in &self.near {
            sides.count(sample, up, edge);
        }
        sides.contrast()
    }
}

/// `count` directions spread evenly over the sphere (a Fibonacci
/// lattice).
fn lattice(count: usize) -> impl Iterator<Item = DVec3> {
    let golden = PI * (3.0 - 5f64.sqrt());
    (0..count).map(move |i| {
        let y = 1.0 - (2.0 * i as f64 + 1.0) / count as f64;
        let r = (1.0 - y * y).max(0.0).sqrt();
        let (sin, cos) = (golden * i as f64).sin_cos();
        DVec3::new(r * cos, y, r * sin)
    })
}

/// The pole `score` is greatest at, stepping from `up` (where it is
/// `found`) by `step` radians each way about two axes square to the
/// pole, and by half as much whenever no step gains, down to `finest`.
fn climb(
    mut up: DVec3,
    mut found: f64,
    mut step: f64,
    finest: f64,
    mut score: impl FnMut(DVec3) -> f64,
) -> (f64, DVec3) {
    while step >= finest {
        let first = up.any_orthonormal_vector();
        let mut best = (found, up);
        for axis in [first, up.cross(first)] {
            for by in [step, -step] {
                let pole = (DQuat::from_axis_angle(axis, by) * up).normalize();
                let scored = score(pole);
                if scored > best.0 {
                    best = (scored, pole);
                }
            }
        }
        if best.0 > found {
            (found, up) = best;
        } else {
            step /= 2.0;
        }
    }
    (found, up)
}

/// The horizon of `equirect`, a stitch of the whole sphere: the great
/// circle its luma steps across, and which side of it is brighter.
///
/// The circle is the one with the greatest contrast between its two
/// sides, the sides' mean lumas' difference over their sum: the best of
/// 600 poles spread over the sphere on the picture at 64 pixels wide,
/// stepped about there down to 1.4°, then on the picture at up to 512
/// wide until a step of 0.02° gains nothing. A pixel the circle crosses
/// counts partly to each side. On a picture 512 wide, a scene brighter
/// above its horizon is found within about a quarter of a degree, a
/// third of a pixel, with something standing on the horizon to one side
/// and a sun in the sky.
///
/// The circle is found wherever it lies, and its tilt says so; the
/// level is given only where the rule would pass the picture
/// ([`Horizon::level`]).
pub fn horizon(equirect: &ImageF64) -> Horizon {
    let none = |upper_over_lower: f64| Horizon {
        tilt_deg: f64::NAN,
        upper_over_lower,
        level: DQuat::IDENTITY,
    };
    let luma = Luma::of(equirect);
    if luma.values.is_empty() {
        return none(f64::NAN);
    }
    let fine = luma.at_most(512);
    let samples = fine.samples(1);
    let half = |upper: bool| {
        let (sum, weight) = samples
            .iter()
            .filter(|s| (s.dir.y > 0.0) == upper)
            .fold((0.0, 0.0), |(sum, weight), s| {
                (sum + s.weight * s.luma, weight + s.weight)
            });
        sum / weight
    };
    let (upper, lower) = (half(true), half(false));
    let upper_over_lower = if upper > 0.0 || lower > 0.0 {
        // A black lower half is still a sky that is up.
        upper / lower.max(1e-6 * upper)
    } else {
        f64::NAN
    };

    // A circle's contrast about the opposite pole is its negative, so
    // 300 poles try 600.
    let coarse = fine.at_most(64);
    let coarse_samples = coarse.samples(1);
    let coarse_edge = (0.5 * coarse.pixel()).sin();
    let best = lattice(300)
        .map(|pole| (contrast(&coarse_samples, pole, coarse_edge), pole))
        .filter(|(found, _)| found.is_finite())
        .map(|(found, pole)| (found.abs(), pole * found.signum()))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let Some((found, up)) = best else {
        return none(upper_over_lower);
    };
    let handover = 1.4f64.to_radians();
    let (_, up) = climb(up, found, 6f64.to_radians(), handover, |pole| {
        contrast(&coarse_samples, pole, coarse_edge)
    });
    let edge = (0.5 * fine.pixel()).sin();
    let mut near = Near::about(&samples, up, edge);
    let found = near.contrast(&samples, up, edge);
    let (found, up) = climb(up, found, handover, 0.02f64.to_radians(), |pole| {
        near.contrast(&samples, pole, edge)
    });
    if found.is_nan() || found < MIN_CONTRAST {
        return none(upper_over_lower);
    }
    let found = Horizon {
        tilt_deg: up.y.abs().clamp(0.0, 1.0).acos().to_degrees(),
        upper_over_lower,
        level: DQuat::IDENTITY,
    };
    // A horizon the rule passes has its brighter side's pole within 5°
    // of +Y, unless its two sides and the picture's two halves disagree
    // on which is brighter, and then nothing says which way is up.
    if found.upright() && up.y > 0.0 {
        Horizon {
            level: DQuat::from_rotation_arc(up, DVec3::Y),
            ..found
        }
    } else {
        found
    }
}

/// One quarter turn's horizon.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UprightTurn {
    pub turn: QuarterTurn,
    pub horizon: Horizon,
}

/// 8.6's up-and-down rule as it ran.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UprightRow {
    /// The one quarter turn that puts the stitched horizon within 5° of
    /// the equator with the upper hemisphere brighter; `None` where none
    /// does, or several do. It is the rule's own choice: whether up and
    /// down settle on it is the verdict's, which also reads
    /// `registration`.
    #[serde(deserialize_with = "Option::deserialize")]
    pub choice: Option<QuarterTurn>,
    /// Each quarter turn's horizon, in `QuarterTurn::all`'s order.
    pub turns: Vec<UprightTurn>,
    /// The camera's own thumbnail (record 2) against frame 0's stitch
    /// under stage G's best candidate at the quarter turn the fit gave
    /// it: the chosen one, or the one that keeps the base's up and down
    /// where none was chosen. `None` where the file has no record 2,
    /// and until `rig-fit` fills it. A record 2 that couldn't be
    /// registered is [`Registration::NONE`], never `None`.
    #[serde(deserialize_with = "Option::deserialize")]
    pub registration: Option<Registration>,
}

/// 8.6's up-and-down rule on a frame's stitch under each quarter turn,
/// `stitched`'s: each stitch's [`horizon`], and the one turn whose
/// horizon is [`Horizon::upright`], if there is exactly one. Its
/// `registration` is `None`.
pub fn upright_of<E: Into<FitError>>(
    mut stitched: impl FnMut(QuarterTurn) -> Result<ImageF64, E>,
) -> Result<UprightRow, FitError> {
    let mut turns = Vec::new();
    for turn in QuarterTurn::all() {
        let picture = stitched(turn).map_err(Into::into)?;
        turns.push(UprightTurn {
            turn,
            horizon: horizon(&picture),
        });
    }
    let mut upright = turns.iter().filter(|t| t.horizon.upright());
    let choice = match (upright.next(), upright.next()) {
        (Some(one), None) => Some(one.turn),
        _ => None,
    };
    Ok(UprightRow {
        choice,
        turns,
        registration: None,
    })
}

/// 8.6's up-and-down rule on one pair of frames: the pair stitched at
/// 512 × 256 under each quarter turn's rig, `rig_of`'s, and each
/// stitch's [`horizon`] ([`upright_of`]). Its `registration` is `None`.
pub fn upright(
    pair: &LensPair,
    rig_of: impl Fn(QuarterTurn) -> Result<Rig, RigError>,
) -> Result<UprightRow, FitError> {
    upright_of(|turn| {
        let rig = rig_of(turn)?;
        let stitched = render_rig_of(
            pair,
            &rig,
            [[1.0; 3]; 2],
            &ViewParams::equirect(DQuat::IDENTITY),
            UPRIGHT_SIZE,
            &RigOptions::default(),
        )?;
        Ok::<ImageF64, FitError>(stitched)
    })
}

/// How another stitch of the same frame sits against ours.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registration {
    /// The rotation that carries ours onto theirs, as its axis times
    /// its angle in degrees, in our stitch's axes: what ours shows
    /// along d, theirs shows along that rotation of d.
    #[serde(with = "nan")]
    pub rotation_deg: [f64; 3],
    /// Its angle, in degrees: 0 where the two agree.
    #[serde(with = "nan")]
    pub angle_deg: f64,
    /// The NCC of the two pictures' luma under it.
    #[serde(with = "nan")]
    pub ncc: f64,
}

impl Registration {
    /// No registration: every number NaN, which agrees with nothing.
    /// It is what [`register`] gives of a picture that is empty or
    /// flat, and what `rig-fit` records of a thumbnail it can't read or
    /// can't stitch a frame against.
    pub const NONE: Registration = Registration {
        rotation_deg: [f64::NAN; 3],
        angle_deg: f64::NAN,
        ncc: f64::NAN,
    };

    /// Whether theirs registers within [`AGREES_DEG`] of identity: the
    /// two stitches call the same way up and forward.
    pub fn agrees(&self) -> bool {
        self.angle_deg <= AGREES_DEG
    }
}

/// The NCC of `ours`' samples with `theirs`' luma along each sample's
/// direction turned by `turn`, each sample by its solid angle.
fn ncc(ours: &[Sample], theirs: &Luma, turn: DQuat) -> f64 {
    let mut sums = [0.0; 6];
    for sample in ours {
        let (w, a, b) = (sample.weight, sample.luma, theirs.along(turn * sample.dir));
        for (sum, term) in sums.iter_mut().zip([1.0, a, b, a * a, b * b, a * b]) {
            *sum += w * term;
        }
    }
    let [w, a, b, aa, bb, ab] = sums;
    let (mean_a, mean_b) = (a / w, b / w);
    let (var_a, var_b) = (aa / w - mean_a * mean_a, bb / w - mean_b * mean_b);
    (ab / w - mean_a * mean_b) / (var_a * var_b).sqrt()
}

/// The 24 rotations that take the axes to the axes: every quarter turn
/// and every swap of axes a stitch can be off by.
fn axis_turns() -> Vec<DQuat> {
    let axes = [DVec3::X, DVec3::Y, DVec3::Z];
    let mut turns = Vec::new();
    for (i, x) in axes.iter().enumerate() {
        for (j, y) in axes.iter().enumerate() {
            if i == j {
                continue;
            }
            for (sx, sy) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                let (x, y) = (*x * sx, *y * sy);
                turns.push(DQuat::from_mat3(&DMat3::from_cols(x, y, x.cross(y))));
            }
        }
    }
    turns
}

/// How many samples of ours a registration's step reads at most.
const REGISTER_SAMPLES: usize = 12_000;

/// The rotation between two equirects of one scene, `ours` and `theirs`
/// (8.8: the camera's own thumbnail), fitted on luma: a picture's three
/// channels are read through BT.709's weights. It checks which way a
/// camera calls up and forward, and nothing is ever fitted to it.
///
/// The rotation is the one with the greatest NCC of the two lumas. The
/// search starts from the best of the 24 rotations that take the axes
/// to the axes, on the pictures at most 96 pixels wide, so that a
/// stitch a quarter turn off, upside down or with two axes swapped is
/// found as that; from there it steps about, on pictures twice as wide
/// each time up to 768 and on at most 12,000 of ours' pixels, until a
/// step of 0.02° gains nothing. Two renderings of one scene 320 wide
/// come out within 0.02° of the turn between them; pictures that share
/// nothing come out with a low `ncc` and a rotation that means nothing.
/// The rotation is the short way round, of 180° at most. Every number
/// is NaN where a picture is empty or flat.
pub fn register(ours: &ImageF64, theirs: &ImageF64) -> Registration {
    let (ours, theirs) = (Luma::of(ours), Luma::of(theirs));
    let none = Registration::NONE;
    if ours.values.is_empty() || theirs.values.is_empty() {
        return none;
    }
    // The levels, the coarsest first: both pictures at most 96, 192, 384
    // and 768 pixels wide, as far as each has the pixels for.
    let widest = ours.width.max(theirs.width);
    let levels: Vec<(Vec<Sample>, Luma)> = [96, 192, 384, 768]
        .into_iter()
        .filter(|width| *width == 96 || width / 2 < widest)
        .map(|width| {
            let (a, b) = (ours.at_most(width), theirs.at_most(width));
            let stride = (((a.width * a.height) as f64 / REGISTER_SAMPLES as f64)
                .sqrt()
                .ceil() as usize)
                .max(1);
            (a.samples(stride), b)
        })
        .collect();
    let Some((coarse, coarse_theirs)) = levels.first() else {
        return none;
    };
    let start = axis_turns()
        .into_iter()
        .map(|turn| (ncc(coarse, coarse_theirs, turn), turn))
        .filter(|(found, _)| found.is_finite())
        .max_by(|a, b| a.0.total_cmp(&b.0));
    let Some((mut found, mut turn)) = start else {
        return none;
    };
    let mut step = coarse_theirs.pixel();
    for (level, (samples, theirs)) in levels.iter().enumerate() {
        let last = level + 1 == levels.len();
        let finest = if last {
            0.02f64.to_radians()
        } else {
            theirs.pixel() / 8.0
        };
        found = ncc(samples, theirs, turn);
        while step >= finest {
            let tried = [DVec3::X, DVec3::Y, DVec3::Z]
                .into_iter()
                .flat_map(|axis| [step, -step].map(|by| DQuat::from_axis_angle(axis, by) * turn))
                .map(|turn| (ncc(samples, theirs, turn), turn))
                .max_by(|a, b| a.0.total_cmp(&b.0));
            match tried {
                Some((better, moved)) if better > found => {
                    (found, turn) = (better, moved.normalize());
                }
                _ => step /= 2.0,
            }
        }
        // The next level starts where this one could still have moved.
        step *= 4.0;
    }
    if !found.is_finite() {
        return none;
    }
    // The short way round: a quaternion and its negative are one
    // rotation, and the one with w ≥ 0 has the angle up to 180°.
    let turn = if turn.w < 0.0 { -turn } else { turn };
    let rotation = turn.to_scaled_axis() * (180.0 / PI);
    Registration {
        rotation_deg: rotation.to_array(),
        angle_deg: rotation.length(),
        ncc: found,
    }
}

/// Take 15's lumas: each track's mean luma while one lens is covered
/// and after, by track. 8.6's Q2a reads them: the screen's side is the
/// track whose early mean is under 30 % of its late one while the
/// other's is at least 80 %.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cover {
    /// Each track's mean luma over 0 to 2 s; NaN with no frame there.
    #[serde(with = "nan")]
    pub early: [f64; 2],
    /// Each track's mean luma over 3 to 10 s.
    #[serde(with = "nan")]
    pub late: [f64; 2],
}

/// Take 15's lumas from frames' means: each of `luma` is a frame's time
/// in seconds and its two tracks' mean luma, by track. A frame at 0 to
/// 2 s counts to `early` and one at 3 to 10 s to `late`, both ends
/// included; any other is left out.
pub fn cover(luma: &[(f64, [f64; 2])]) -> Cover {
    let mean = |from: f64, to: f64| -> [f64; 2] {
        let within: Vec<&[f64; 2]> = luma
            .iter()
            .filter(|(time, _)| (from..=to).contains(time))
            .map(|(_, means)| means)
            .collect();
        [0, 1].map(|track| {
            // No frame gives 0 / 0, the NaN the report writes as null.
            within.iter().map(|means| means[track]).sum::<f64>() / within.len() as f64
        })
    };
    Cover {
        early: mean(0.0, 2.0),
        late: mean(3.0, 10.0),
    }
}

/// A lens's image circle, as fitted to a frame (3.2's U13).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    /// The centre, in the track's pixels: from the frame's top left
    /// corner, x to the right and y down, with pixel (i, j) covering
    /// [i, i + 1) × [j, j + 1), as `CanvasMap::to_slot` counts a slot's.
    pub centre_px: [f64; 2],
    /// The radius, in pixels, of the edge at half its height.
    pub radius_px: f64,
    /// The centre's standard error, in pixels, both axes together: the
    /// larger of what the least squares give from the points' residuals
    /// and what leaving one corner's arc out at a time gives. The first
    /// takes each point's error for its own; the second sees an error a
    /// whole arc shares, such as an edge that is softer on one side.
    pub se_px: f64,
    /// The root mean square of the kept points' distances from the
    /// circle, in pixels.
    pub rms_px: f64,
    /// How many points of the circle's edge the fit kept in each corner
    /// of the frame: top left, top right, bottom left, bottom right.
    pub points: [usize; 4],
}

impl Circle {
    /// No circle: every number NaN and no point kept. It is what
    /// [`circle`] gives of a frame without black corners.
    pub const NONE: Circle = Circle {
        centre_px: [f64::NAN; 2],
        radius_px: f64::NAN,
        se_px: f64::NAN,
        rms_px: f64::NAN,
        points: [0; 4],
    };
}

/// The side of the block of pixels in each corner that says how black
/// the frame is outside the circle.
const CORNER_BLOCK: usize = 16;

/// A corner is black where its block's mean luma is under this share of
/// the whole frame's.
const DARK_SHARE: f64 = 0.1;

/// The least by which a sample must stand above the black to count as
/// lit, and how many of the black's standard deviations it must.
const LIT: f64 = 0.02;
const LIT_SIGMAS: f64 = 5.0;

/// How far, in pixels, the light must last inwards from a ray's first
/// lit sample for that to be the image's edge and not a speck.
const LIT_RUN_PX: f64 = 6.0;

/// Where a ray reads the level of the image inside its edge: over this
/// span of pixels inwards from its first lit sample.
const INSIDE_PX: [f64; 2] = [6.0, 20.0];

/// The least step from the black to the level inside for a ray to give
/// a point: where the scene is dark at the edge there is no edge to
/// find.
const MIN_STEP: f64 = 0.06;

/// How far apart a ray's samples are, in pixels.
const RAY_STEP_PX: f64 = 0.5;

/// How far apart along the circle the rays lie, in pixels, between the
/// fewest and the most rays a fit casts.
const RAY_APART_PX: f64 = 8.0;
const RAYS: [usize; 2] = [360, 1440];

/// The fewest points an arc must keep to count as one, and the fewest
/// arcs a circle is fitted to.
const MIN_ARC: usize = 8;
const MIN_ARCS: usize = 3;

/// A point of the image circle's edge, and the corner its arc lies in.
#[derive(Debug, Clone, Copy)]
struct EdgePoint {
    at: DVec2,
    corner: usize,
}

impl Luma {
    /// The luma at a point of the picture in its pixels, a pixel's
    /// centre at its index plus a half, between the four pixels about
    /// it and clamped at the picture's edges.
    fn at_px(&self, at: DVec2) -> f64 {
        let x = (at.x - 0.5).clamp(0.0, self.width as f64 - 1.0);
        let y = (at.y - 0.5).clamp(0.0, self.height as f64 - 1.0);
        let (x0, y0) = (
            (x.floor() as usize).min(self.width.saturating_sub(2)),
            (y.floor() as usize).min(self.height.saturating_sub(2)),
        );
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let value = |x: usize, y: usize| self.values[y * self.width + x];
        let top = value(x0, y0) * (1.0 - fx) + value(x1, y0) * fx;
        let bottom = value(x0, y1) * (1.0 - fx) + value(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }

    /// The mean and the standard deviation of the corners' blocks that
    /// are black beside the frame, pooled; `None` where no corner is.
    fn black(&self) -> Option<(f64, f64)> {
        let block = CORNER_BLOCK.min(self.width).min(self.height);
        let whole = self.values.iter().sum::<f64>() / self.values.len().max(1) as f64;
        let (mut n, mut sum, mut squares) = (0.0, 0.0, 0.0);
        for (right, bottom) in [(false, false), (true, false), (false, true), (true, true)] {
            let x0 = if right { self.width - block } else { 0 };
            let y0 = if bottom { self.height - block } else { 0 };
            let values = (0..block * block)
                .map(|i| self.values[(y0 + i / block) * self.width + x0 + i % block]);
            let mean = values.clone().sum::<f64>() / (block * block) as f64;
            // NaN, a frame of no numbers at all, is no black corner.
            if mean > DARK_SHARE * whole || mean.is_nan() {
                continue;
            }
            for value in values {
                n += 1.0;
                sum += value;
                squares += value * value;
            }
        }
        if n == 0.0 {
            return None;
        }
        let mean = sum / n;
        Some((mean, (squares / n - mean * mean).max(0.0).sqrt()))
    }

    /// The points where rays from `centre` cross the image circle's
    /// edge, one a ray that ends in the black: where the luma, read
    /// inwards from the frame's edge, crosses half the step from
    /// `black` to the image's level just inside.
    fn edge_points(&self, centre: DVec2, rays: usize, black: (f64, f64)) -> Vec<EdgePoint> {
        let (width, height) = (self.width as f64, self.height as f64);
        let lit = black.0 + LIT.max(LIT_SIGMAS * black.1);
        let run = (LIT_RUN_PX / RAY_STEP_PX).ceil() as usize;
        let inside = INSIDE_PX.map(|px| (px / RAY_STEP_PX).round() as usize);
        let mut points = Vec::new();
        let mut values: Vec<f64> = Vec::new();
        for ray in 0..rays {
            let azimuth = 2.0 * PI * (ray as f64 + 0.5) / rays as f64;
            let dir = DVec2::new(azimuth.cos(), azimuth.sin());
            // How far the ray runs to the last pixels' centres.
            let reach = |from: f64, by: f64, side: f64| match by {
                by if by > 0.0 => (side - 0.5 - from) / by,
                by if by < 0.0 => (0.5 - from) / by,
                _ => f64::INFINITY,
            };
            let far = reach(centre.x, dir.x, width).min(reach(centre.y, dir.y, height));
            if !far.is_finite() || far <= 0.0 {
                continue;
            }
            // The samples, from the frame's edge inwards.
            let count = (0.7 * far / RAY_STEP_PX) as usize;
            let radius = |i: usize| far - i as f64 * RAY_STEP_PX;
            let sample = |i: usize| self.at_px(centre + dir * radius(i));
            values.clear();
            // A ray that ends in the image has no edge to give.
            values.extend((0..run.min(count)).map(sample));
            if values.len() < run || values.iter().any(|v| *v > lit || v.is_nan()) {
                continue;
            }
            // The first sample from which the light lasts.
            let mut first = None;
            let mut lasted = 0;
            for i in run..count {
                values.push(sample(i));
                lasted = if values[i] > lit { lasted + 1 } else { 0 };
                if lasted == run {
                    first = Some(i + 1 - run);
                    break;
                }
            }
            let Some(first) = first else { continue };
            if first + inside[1] > count {
                continue;
            }
            for i in values.len()..first + inside[1] {
                values.push(sample(i));
            }
            let mut within = values[first + inside[0]..first + inside[1]].to_vec();
            within.sort_by(f64::total_cmp);
            let level = within[within.len() / 2];
            let half = black.0 + 0.5 * (level - black.0);
            if level - black.0 < MIN_STEP || half <= lit || level.is_nan() {
                continue;
            }
            // The crossing lies inwards of the last sample under the
            // half: the one before the first lit one, or further in.
            let Some(under) = (first - 1..first + inside[1] - 1).find(|i| values[i + 1] >= half)
            else {
                continue;
            };
            let (low, high) = (values[under], values[under + 1]);
            let part = if high > low {
                (half - low) / (high - low)
            } else {
                0.0
            };
            let at = centre + dir * (radius(under) - part.clamp(0.0, 1.0) * RAY_STEP_PX);
            let corner = usize::from(at.x >= width / 2.0) + 2 * usize::from(at.y >= height / 2.0);
            points.push(EdgePoint { at, corner });
        }
        points
    }
}

/// A circle fitted to points: its centre, its radius, which points it
/// kept, and the centre's standard error from their residuals.
struct FittedCircle {
    centre: DVec2,
    radius: f64,
    kept: Vec<bool>,
    se: f64,
    rms: f64,
}

/// The circle through `points` by least squares on their distances from
/// it, from `start`: Gauss–Newton steps, each on the points within
/// three robust standard deviations of the last circle (a quarter of a
/// pixel at least), so that a point found on something else than the
/// edge is left out. `None` where the points don't determine one.
fn fit_circle(points: &[DVec2], start: DVec2) -> Option<FittedCircle> {
    if points.len() < 3 {
        return None;
    }
    let median = |mut values: Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    };
    let mut centre = start;
    let mut radius = median(points.iter().map(|p| (*p - centre).length()).collect());
    let mut kept = vec![true; points.len()];
    let mut normal = DMat3::ZERO;
    for _ in 0..30 {
        let left: Vec<f64> = points
            .iter()
            .map(|p| (*p - centre).length() - radius)
            .collect();
        let middle = median(left.clone());
        let spread = 1.4826 * median(left.iter().map(|r| (r - middle).abs()).collect());
        let reach = (3.0 * spread).max(0.25);
        for (keep, r) in kept.iter_mut().zip(&left) {
            *keep = (r - middle).abs() <= reach;
        }
        if kept.iter().filter(|keep| **keep).count() < 3 {
            return None;
        }
        // Each point's residual falls as the centre moves towards it
        // and as the radius grows.
        normal = DMat3::ZERO;
        let mut right = DVec3::ZERO;
        for i in (0..points.len()).filter(|i| kept[*i]) {
            let towards = (points[i] - centre).normalize_or_zero();
            let row = DVec3::new(-towards.x, -towards.y, -1.0);
            normal += DMat3::from_cols(row * row.x, row * row.y, row * row.z);
            right -= row * left[i];
        }
        if normal.determinant().abs() <= 1e-9 || normal.is_nan() {
            return None;
        }
        let step = normal.inverse() * right;
        centre += DVec2::new(step.x, step.y);
        radius += step.z;
        if step.abs().max_element() < 1e-9 {
            break;
        }
    }
    let squares: f64 = (0..points.len())
        .filter(|i| kept[*i])
        .map(|i| ((points[i] - centre).length() - radius).powi(2))
        .sum();
    let n = kept.iter().filter(|keep| **keep).count();
    if n <= 3 {
        return None;
    }
    let covariance = normal.inverse() * (squares / (n - 3) as f64);
    Some(FittedCircle {
        centre,
        radius,
        kept,
        se: (covariance.x_axis.x + covariance.y_axis.y).max(0.0).sqrt(),
        rms: (squares / n as f64).sqrt(),
    })
}

/// The image circle of one track's frame, fitted to the black arcs in
/// its corners, to hold a canvas map's principal point against (U13).
///
/// `lens` is the track's picture, read through BT.709's weights as it
/// is (a luma plane's codes in all three channels read as themselves).
/// The frame must cut the circle so that it shows as an arc against a
/// black corner; a corner counts as black where a block of its pixels
/// is under a tenth of the frame's mean. Rays go out from the frame's
/// middle, about 8 px apart along the circle; each that ends in the
/// black is read inwards to the first light that lasts 6 px, and gives
/// the point where the luma crosses half the step from the black to
/// the image's level 6 to 20 px further in. A ray whose image is dark
/// at its edge gives none. A circle is fitted to the points by least
/// squares on their distances from it, leaving out those more than
/// three robust standard deviations off, and the rays are cast twice
/// more from the centre found, so that each crosses the edge squarely.
///
/// It is the edge of the light that is fitted, where the lens's own
/// barrel cuts it off: its centre is the principal point only as far
/// as the lens sits centred in its barrel, which the fit doesn't know.
///
/// Every number is NaN, [`Circle::NONE`], where the frame has no black
/// corner, or fewer than three corners keep eight points of an arc.
pub fn circle(lens: &ImageF64) -> Circle {
    let luma = Luma::of(lens);
    if luma.width < 2 * CORNER_BLOCK || luma.height < 2 * CORNER_BLOCK {
        return Circle::NONE;
    }
    let Some(black) = luma.black() else {
        return Circle::NONE;
    };
    let (width, height) = (luma.width as f64, luma.height as f64);
    let rays = ((PI * width.hypot(height) / RAY_APART_PX) as usize).clamp(RAYS[0], RAYS[1]);
    let mut centre = DVec2::new(width / 2.0, height / 2.0);
    let mut found = None;
    for _ in 0..3 {
        let points = luma.edge_points(centre, rays, black);
        let at: Vec<DVec2> = points.iter().map(|p| p.at).collect();
        let Some(fitted) = fit_circle(&at, centre) else {
            return Circle::NONE;
        };
        centre = fitted.centre;
        found = Some((points, fitted));
    }
    let Some((points, fitted)) = found else {
        return Circle::NONE;
    };
    let mut kept = [0usize; 4];
    for (point, _) in points.iter().zip(&fitted.kept).filter(|(_, keep)| **keep) {
        kept[point.corner] += 1;
    }
    let arcs: Vec<usize> = (0..4).filter(|corner| kept[*corner] >= MIN_ARC).collect();
    if arcs.len() < MIN_ARCS {
        return Circle::NONE;
    }
    // The centre with each arc left out in turn: what an error that a
    // whole arc shares does to it.
    let without: Vec<DVec2> = arcs
        .iter()
        .filter_map(|left_out| {
            let rest: Vec<DVec2> = points
                .iter()
                .zip(&fitted.kept)
                .filter(|(point, keep)| **keep && point.corner != *left_out)
                .map(|(point, _)| point.at)
                .collect();
            fit_circle(&rest, fitted.centre).map(|fitted| fitted.centre)
        })
        .collect();
    let m = without.len() as f64;
    let mean = without.iter().copied().sum::<DVec2>() / m;
    let jackknife = if without.len() == arcs.len() {
        ((m - 1.0) / m
            * without
                .iter()
                .map(|c| (*c - mean).length_squared())
                .sum::<f64>())
        .sqrt()
    } else {
        f64::NAN
    };
    Circle {
        centre_px: fitted.centre.to_array(),
        radius_px: fitted.radius,
        // NaN where an arc left out leaves no circle: such a fit hangs
        // on that arc, and has no error to give.
        se_px: if jackknife.is_nan() {
            f64::NAN
        } else {
            fitted.se.max(jackknife)
        },
        rms_px: fitted.rms,
        points: kept,
    }
}
