//! Whether one lens runs late (M3 plan 4.3's P-TRK, on pixels): a sweep
//! of whole frames between the tracks, and a regression of the seam's
//! rigid terms on the camera's turn for the part of a frame.
//!
//! Lens 1 runs late by k frames where its frame n + k shows the moment
//! lens 0's frame n does: its frame n then shows the camera k frames
//! earlier, turned k frames' turn less. Both checks read frames in which
//! the camera turns, which a fit never does (8.4's frames at rest), and
//! neither reads the gyro.
//!
//! Lens 0 and lens 1 are the calibration's blocks 0 and 1 throughout, as
//! the seam instrument numbers a pair's strips ([`Strips::lenses`]), and
//! not the file's tracks: which track a block reads is the rig's binding
//! (`Rig::lenses[b].track`), and under a reversed one lens 1 is track 0.
//! So a result here says which block runs late, and whoever prints one
//! names the block's track beside it, as `cli::fit`'s `LensOffset` holds
//! it (`block_tracks`).

use std::ops::Range;

use glam::DVec3;

use super::Turn;
use crate::seam::shifts::{Method, TERMS, bin_shifts_by, signature_of};
use crate::seam::{Strip, StripSpec, Strips};

/// A frame is one in which the camera turns when lens 0 turns by more
/// than this, in degrees, by the next frame: five times what a frame at
/// rest may ([`super::rest::AT_REST_DEG`]).
pub const TURNING_DEG: f64 = 0.1;

/// A margin is real at this many of its standard errors.
pub const SWEEP_SIGMAS: f64 = 5.0;

/// A sweep of the lenses' offset in whole frames: for each k from −2 to
/// 2, how well lens 0's frame n matches lens 1's frame n + k at the
/// seam, against how well it matches lens 1's frame n. The lenses are
/// calibration blocks 0 and 1, whichever tracks they read.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sweep {
    /// Each k's margin, k = −2 first: the mean over the windows of the
    /// seam's rms at k less its rms at k = 0, in the strips' linear
    /// light. It is 0 at k = 0, positive where k = 0 matches better, and
    /// negative at a k that matches better than 0 does.
    pub margin: [f64; 5],
    /// Each margin's standard error over the windows: the standard
    /// deviation of the windows' differences over the square root of
    /// their number. NaN with fewer than two windows, and 0 at k = 0.
    pub se: [f64; 5],
    /// How many windows of frames the sweep read: those with a finite
    /// score at every k.
    pub windows: usize,
}

impl Sweep {
    /// Whether k = 0 wins: at least two windows, and every other k's
    /// margin positive by [`SWEEP_SIGMAS`] of its standard error. One
    /// window has no standard error, so nothing passes on one.
    pub fn zero_wins(&self) -> bool {
        self.windows >= 2
            && (0..5)
                .filter(|&i| i != 2)
                .all(|i| self.margin[i] > 0.0 && self.margin[i] >= SWEEP_SIGMAS * self.se[i])
    }
}

/// The sweep over windows of frames: each of `scores` is one window's
/// seam rms ([`seam_rms`]) at each k, k = −2 first. A window with a
/// score that isn't finite is left out.
///
/// The margin is taken window by window, so that a window's own level
/// (its exposure, its texture, its parallax) cancels, and what is left
/// to vary between the windows is what an offset costs in each.
pub fn sweep(scores: &[[f64; 5]]) -> Sweep {
    let read: Vec<&[f64; 5]> = scores
        .iter()
        .filter(|row| row.iter().all(|v| v.is_finite()))
        .collect();
    let n = read.len() as f64;
    let mut margin = [f64::NAN; 5];
    let mut se = [f64::NAN; 5];
    for i in 0..5 {
        if read.is_empty() {
            continue;
        }
        let over = |row: &[f64; 5]| row[i] - row[2];
        let mean = read.iter().map(|row| over(row)).sum::<f64>() / n;
        margin[i] = mean;
        if read.len() >= 2 {
            let squares: f64 = read.iter().map(|row| (over(row) - mean).powi(2)).sum();
            se[i] = (squares / (n - 1.0) / n).sqrt();
        }
    }
    Sweep {
        margin,
        se,
        windows: read.len(),
    }
}

/// The windows a sweep reads: of a clip cut into windows of `frames`
/// frames from frame 0 (a second of them), those in which the camera
/// turns, at most `most` of them, spread evenly over the ones there are.
///
/// `turns` holds lens 0's turn at each frame measured, by frame number.
/// The camera turns in a window when at least two of its frames were
/// measured and every one of them turned by more than [`TURNING_DEG`]: a
/// frame the strips couldn't measure (a NaN turn) rules its window out,
/// since nothing says the camera turned there.
pub fn windows(turns: &[(u32, Turn)], frames: u32, most: usize) -> Vec<Range<u32>> {
    if frames == 0 || most == 0 {
        return Vec::new();
    }
    let last = turns.iter().map(|(n, _)| n / frames).max();
    let turning: Vec<Range<u32>> = (0..=last.map_or(0, |w| w))
        .map(|w| w * frames..(w + 1) * frames)
        .filter(|window| {
            let mut inside = turns.iter().filter(|(n, _)| window.contains(n));
            let measured = inside.clone().count();
            measured >= 2 && inside.all(|(_, turn)| turn.deg > TURNING_DEG)
        })
        .collect();
    if last.is_none() || turning.len() <= most {
        return if last.is_none() { Vec::new() } else { turning };
    }
    if most == 1 {
        return vec![turning[turning.len() / 2].clone()];
    }
    (0..most)
        .map(|i| turning[i * (turning.len() - 1) / (most - 1)].clone())
        .collect()
}

/// One frame's part of a seam rms: the sum of the squared differences of
/// the two strips' luma (Rec. 709's, of the strips' linear light at unit
/// gain) over the samples both lenses cover, and how many those are.
///
/// The strips are lens 0's of one frame and lens 1's of the frame the
/// sweep pairs it with, under one rig and spec. Strips of different
/// sizes share no sample.
pub fn seam_square(lens0: &Strip, lens1: &Strip) -> (f64, usize) {
    if (lens0.width, lens0.height) != (lens1.width, lens1.height) {
        return (0.0, 0);
    }
    let luma = |p: &[f64; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
    let both = lens0.valid.iter().zip(&lens1.valid);
    lens0
        .rgb
        .iter()
        .zip(&lens1.rgb)
        .zip(both)
        .filter(|(_, (a, b))| **a && **b)
        .fold((0.0, 0), |(sum, n), ((a, b), _)| {
            (sum + (luma(a) - luma(b)).powi(2), n + 1)
        })
}

/// A window's seam rms from its frames' parts ([`seam_square`]): the
/// root of the sums over the counts. NaN where no frame has a sample
/// both lenses cover.
pub fn seam_rms(parts: impl IntoIterator<Item = (f64, usize)>) -> f64 {
    let (sum, n) = parts
        .into_iter()
        .fold((0.0, 0usize), |(sum, n), (s, k)| (sum + s, n + k));
    if n == 0 {
        f64::NAN
    } else {
        (sum / n as f64).sqrt()
    }
}

/// The rigid rotation between two strips, as the signature's a1, b1 and
/// c0 in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rigid {
    /// a1, b1 and c0: the rotation that carries the first strip onto the
    /// second shows across the seam as a1 cos φ + b1 sin φ and along it
    /// as c0. NaN where the bins don't determine a term.
    pub terms: [f64; 3],
    /// Each term's standard error, in degrees.
    pub se: [f64; 3],
}

/// The rigid terms of `prev` against `next` under one rig and `spec`, as
/// [`super::turn`] measures them (8.2's bins, with a1, b1 and c0 alone
/// free), kept apart and signed: [`super::turn`] gives their length.
///
/// Of lens 0's strips of a frame and the next it is the camera's turn,
/// and of lens 0's and lens 1's of one frame the seam's rigid part: the
/// two sides of [`regress_turns`]' rows, in one measure.
pub fn rigid(prev: &Strip, next: &Strip, spec: &StripSpec) -> Rigid {
    const FREE: [bool; TERMS] = [false, true, true, false, false, true, false, false];
    let strips = Strips {
        lenses: [prev.clone(), next.clone()],
    };
    let bins = bin_shifts_by(&strips, spec, &Method::PLAN);
    let found = signature_of(&bins, FREE);
    let [_, se_a1, se_b1, _, _, se_c0, _, _] = found.term_se_deg;
    Rigid {
        terms: [found.a1, found.b1, found.c0],
        se: [se_a1, se_b1, se_c0],
    }
}

/// One frame's row of the regression: how fast the camera turned, and
/// the seam's rigid terms there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OffsetRow {
    /// Lens 0's turn to the next frame, in degrees (`fit::turn`).
    pub turn_deg: f64,
    /// The signature's a1, b1 and c0, in degrees.
    pub a1: f64,
    pub b1: f64,
    pub c0: f64,
}

/// One frame's row with the turn's own three terms: the camera's turn to
/// the next frame and the seam's rigid part, each as a1, b1 and c0 in
/// degrees ([`rigid`]). Lens 0 and lens 1 are calibration blocks 0 and
/// 1, not tracks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OffsetTurn {
    /// Lens 0's strip of the frame against its strip of the next.
    pub turn: [f64; 3],
    /// Lens 0's strip of the frame against lens 1's.
    pub seam: [f64; 3],
}

/// How late lens 1 runs, in frames: calibration block 1, which is the
/// track the rig's binding gives it and not always track 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slope {
    /// The part of a frame: the slope of the rigid terms on the turn.
    /// NaN where the rows don't determine one.
    pub frames: f64,
    /// Its standard error.
    pub se_frames: f64,
}

impl Slope {
    const NONE: Slope = Slope {
        frames: f64::NAN,
        se_frames: f64::NAN,
    };
}

/// Turns that differ by less than this over the rows, as a sum of
/// squares in degrees², determine no slope.
const NO_SPREAD: f64 = 1e-12;

/// The offset between the lenses as a part of a frame: a lens late by
/// Δt under a turn ω shows a rigid relative rotation ωΔt, so the rigid
/// terms' slope on the turn is Δt in frames.
///
/// A row's turn is its size alone, so each of the three terms is fitted
/// to it with its own constant (the rig's static misfit) and its own
/// slope, and the offset is the three slopes' length: under a pan about
/// one axis the slopes are the axis's parts times Δt. It is a size
/// without a sign, biased up by the slopes' noise, and it reads a camera
/// that turns back and forth, or about more than one axis, too small;
/// [`regress_turns`] reads those, and the sign. The standard error is
/// that of the length along the slopes found. Both are NaN where the
/// turn doesn't vary over the rows, or fewer than three rows are finite.
pub fn regress(rows: &[OffsetRow]) -> Slope {
    let rows: Vec<&OffsetRow> = rows
        .iter()
        .filter(|r| [r.turn_deg, r.a1, r.b1, r.c0].iter().all(|v| v.is_finite()))
        .collect();
    let n = rows.len() as f64;
    if rows.len() < 3 {
        return Slope::NONE;
    }
    let mean = rows.iter().map(|r| r.turn_deg).sum::<f64>() / n;
    let spread: f64 = rows.iter().map(|r| (r.turn_deg - mean).powi(2)).sum();
    if spread <= NO_SPREAD {
        return Slope::NONE;
    }
    let mut slopes = DVec3::ZERO;
    let mut errors = DVec3::ZERO;
    for (c, term) in [
        |r: &OffsetRow| r.a1,
        |r: &OffsetRow| r.b1,
        |r: &OffsetRow| r.c0,
    ]
    .into_iter()
    .enumerate()
    {
        let level = rows.iter().map(|r| term(r)).sum::<f64>() / n;
        let slope = rows
            .iter()
            .map(|r| (r.turn_deg - mean) * (term(r) - level))
            .sum::<f64>()
            / spread;
        let left: f64 = rows
            .iter()
            .map(|r| (term(r) - level - slope * (r.turn_deg - mean)).powi(2))
            .sum();
        slopes[c] = slope;
        errors[c] = (left / (n - 2.0) / spread).sqrt();
    }
    let frames = slopes.length();
    // The length's error along the slopes found; where they are all
    // zero, the errors' own length bounds it.
    let se_frames = if frames > 0.0 {
        (slopes * errors).length() / frames
    } else {
        errors.length()
    };
    Slope { frames, se_frames }
}

/// The offset in frames, signed, from rows that keep the turn's three
/// terms: the seam's rigid part is the rig's static misfit less Δt times
/// the turn (lens 1 late by Δt shows the camera Δt of a turn back), so
/// one slope is fitted to all three terms at once, each with its own
/// constant, and Δt is its negative. Positive is lens 1 late: the track
/// calibration block 1 reads, whichever that is.
///
/// Rows with a term that isn't finite are left out. Both numbers are NaN
/// where the turns don't vary over the rows or fewer than two rows are
/// left, and the standard error is from what the fit leaves over its
/// 3n − 4 degrees of freedom.
pub fn regress_turns(rows: &[OffsetTurn]) -> Slope {
    let rows: Vec<&OffsetTurn> = rows
        .iter()
        .filter(|r| r.turn.iter().chain(&r.seam).all(|v| v.is_finite()))
        .collect();
    let n = rows.len() as f64;
    if rows.len() < 2 {
        return Slope::NONE;
    }
    let mean = |of: fn(&OffsetTurn) -> DVec3| rows.iter().map(|r| of(r)).sum::<DVec3>() / n;
    let turn = |r: &OffsetTurn| DVec3::from(r.turn);
    let seam = |r: &OffsetTurn| DVec3::from(r.seam);
    let (turn_mean, seam_mean) = (mean(turn), mean(seam));
    let spread: f64 = rows
        .iter()
        .map(|r| (turn(r) - turn_mean).length_squared())
        .sum();
    if spread <= NO_SPREAD {
        return Slope::NONE;
    }
    let slope = rows
        .iter()
        .map(|r| (turn(r) - turn_mean).dot(seam(r) - seam_mean))
        .sum::<f64>()
        / spread;
    let left: f64 = rows
        .iter()
        .map(|r| (seam(r) - seam_mean - slope * (turn(r) - turn_mean)).length_squared())
        .sum();
    Slope {
        frames: -slope,
        se_frames: (left / (3.0 * n - 4.0) / spread).sqrt(),
    }
}
