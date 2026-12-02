//! What Measure seam and `look`'s mode seam say of one frame's seam (M3
//! plan 13.4 and 14; D65): the signature's terms, the misregistration in
//! the source's own pixels, the photometric step in EV less the frame's
//! gains, the dominant term and a hint, in one set of words. The window
//! shows [`Reading::line`] and [`Reading::hint_line`] as they are and
//! `look` returns the same strings beside the numbers, so Pat and an
//! agent are told the same thing of one seam.

use glam::DVec2;
use serde::Serialize;
use spherecut_sphere::rig::{Calibration, Geometry, Rig, RigError, Tune};

use super::predict::{SceneDepth, predict, shows};
use super::shifts::{TERMS, bin_count, patch};
use super::{BinShift, Signature, StripSpec, signature};

/// A term under this many degrees is not named: amendment 5's 0.03°
/// (`tests/common/attribution.rs`' `TERM_DEG`).
pub const NAMED_DEG: f64 = 0.03;

/// Rec. 709's luma weights, by which the three channels' steps make one
/// figure (M3 plan amendment 5).
pub const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];

/// What [`Reading::line`] says of a reading with no valid bin: there is
/// nothing to read.
pub const NO_SHIFT: &str = "no bin measured a shift";

/// What [`Reading::line`] says in place of the terms where the bins leave
/// the fit short of rank for c0, a0, a1 or b1 (a term is NaN only then,
/// [`Signature`]), after how many of the valid bins had texture:
/// "0 of 72 bins had texture, too few to read the terms".
pub const TOO_FEW: &str = "too few to read the terms";

/// What [`Reading::line`] says in place of a misregistration that isn't
/// finite, which no bin with information gives, or a rig that builds no
/// rig ([`read`]).
pub const NO_MISREGISTRATION: &str = "misregistration not measured";

/// What [`Reading::line`] says in place of a photometric step that isn't
/// finite: no valid bin measured a log gain.
pub const NO_STEP: &str = "photometric step not measured";

/// How many of its standard errors a term must stand from zero to be
/// named ([`stands_clear`]). Clip 8's seam under the X5 row, read at 8
/// times from 0.97 s to 28.0 s, set it: the two terms never 2 errors
/// clear (a2, c1) read from −1.54 to +1.85 errors, changing sign, and
/// every term that stood 2 clear at some time (a0, a1, b1, b2, c0, d1)
/// kept that sign wherever it stood 1 clear; each term's scatter over
/// the seven times after 1 s was 0.57 to 1.48 times its median error,
/// so the errors are about the noise's size.
pub const CLEAR_SE: f64 = 2.0;

/// What [`Reading::line`] says in place of the terms where none stands
/// clear of its standard error ([`stands_clear`]).
pub const NO_TERM: &str = "no term stands clear of the noise";

/// What [`Reading::line`] says in place of the terms where some term
/// stands clear of its standard error but not roll, scale or distance,
/// or tilt.
pub const WITHIN_NOISE: &str = "roll, scale or distance and tilt within the noise";

/// Whether a term of `deg` with a standard error of `se_deg` stands
/// clear of it: both finite and |term| at least [`CLEAR_SE`] times it.
pub fn stands_clear(deg: f64, se_deg: f64) -> bool {
    deg.is_finite() && se_deg.is_finite() && deg.abs() >= CLEAR_SE * se_deg
}

/// The strip a reading is taken on (M3 plan amendment 5: Measure seam
/// takes a tier's size, and a spec gains no second scale).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// [`StripSpec::TIER1`], 1372 × 61 at 3.81 px/°.
    Tier1,
    /// [`StripSpec::TIER2`], 2880 × 128 at 8 px/°.
    Tier2,
}

impl Tier {
    /// The tier's strip spec: [`StripSpec::TIER1`] or
    /// [`StripSpec::TIER2`], as they are.
    pub fn spec(self) -> StripSpec {
        match self {
            Tier::Tier1 => StripSpec::TIER1,
            Tier::Tier2 => StripSpec::TIER2,
        }
    }
}

/// The tier a reading of `rig`'s seam is taken at: Tier 2 where both
/// lenses' least scale across the seam ([`source_px_per_deg`]) reaches
/// Tier 2's 8 px/°, else Tier 1. So a 768² X5-like pair reads at Tier 1,
/// its own scale ([`StripSpec::TIER1`]'s doc), and an 8K master at Tier
/// 2 (M3 plan amendment 5's first option: a tier's size, and no second
/// scale).
pub fn tier_for(rig: &Rig) -> Tier {
    tier_at(source_px_per_deg(rig)[0])
}

/// Tier 2 at its own 8 px/° or more, Tier 1 below and at NaN.
fn tier_at(px_per_deg: f64) -> Tier {
    if px_per_deg >= StripSpec::TIER2.px_per_deg {
        Tier::Tier2
    } else {
        Tier::Tier1
    }
}

/// The source's own pixels a degree at the seam, [across, along]: from
/// `Rig::texel` of both lenses at the seam's bins, the least of the two
/// lenses' medians over φ. 3.81 and 6.0 at 768² a lens
/// (`tests/common/budget.rs`' `ACROSS_PX` and `ALONG_PX`).
///
/// At each of [`StripSpec::TIER1`]'s 72 bins, on the seam at the middle
/// of the bin's columns ([`StripSpec::dir`] at the strip's middle row),
/// each lens's texel moves by central differences half a strip pixel
/// either way across the seam (ε, the strip's height) and along it (φ,
/// its width), over the degrees that strip pixel spans. A bin where
/// either side's direction has no texel in a lens is left out of that
/// lens's median; a lens with no bin left gives the other's scales, and
/// NaN where neither has one.
pub fn source_px_per_deg(rig: &Rig) -> [f64; 2] {
    let spec = StripSpec::TIER1;
    let (width, height) = spec.size();
    // The degrees one strip pixel spans, along and across.
    let along_deg = 360.0 / f64::from(width);
    let across_deg = 2.0 * spec.half_band_deg / f64::from(height);
    let y = 0.5 * f64::from(height);
    let per_lens: [[f64; 2]; 2] = std::array::from_fn(|b| {
        let mut scales: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        for bin in 0..bin_count(&spec) {
            let columns = patch(&spec, bin).columns;
            let x = 0.5 * f64::from(columns.start + columns.end);
            let texel = |at: DVec2| rig.texel(b, spec.dir(at.x, at.y));
            let moved = |step: DVec2| {
                Some((texel(DVec2::new(x, y) + step)? - texel(DVec2::new(x, y) - step)?).length())
            };
            if let Some(px) = moved(DVec2::new(0.0, 0.5)) {
                scales[0].push(px / across_deg);
            }
            if let Some(px) = moved(DVec2::new(0.5, 0.0)) {
                scales[1].push(px / along_deg);
            }
        }
        scales.map(|mut s| median(&mut s))
    });
    [0, 1].map(|i| per_lens[0][i].min(per_lens[1][i]))
}

/// The median of `values`, NaN of none: the mean of the middle two of an
/// even count.
fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    match n {
        0 => f64::NAN,
        _ if n % 2 == 1 => values[n / 2],
        _ => 0.5 * (values[n / 2 - 1] + values[n / 2]),
    }
}

/// The term a reading names: one of the signature's eight (8.2), or what
/// the fit leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Dominant {
    /// Across, uniform: a focal scale or parallax at a uniform depth.
    A0,
    /// Across, first harmonic, cos φ.
    A1,
    /// Across, first harmonic, sin φ.
    B1,
    /// Across, second harmonic, cos 2φ.
    A2,
    /// Across, second harmonic, sin 2φ.
    B2,
    /// Along, uniform: a relative roll.
    C0,
    /// Along, first harmonic, cos φ.
    C1,
    /// Along, first harmonic, sin φ.
    D1,
    /// What the fit leaves ([`Signature::rest_rms_deg`]): depth that
    /// varies with azimuth, or a rolling shutter's part that isn't rigid.
    Rest,
}

impl Dominant {
    /// The term's name, "a0" to "d1" as `tests/common/budget.rs`' `NAMES`
    /// spells them, or "rest".
    pub fn name(self) -> &'static str {
        match self {
            Dominant::A0 => "a0",
            Dominant::A1 => "a1",
            Dominant::B1 => "b1",
            Dominant::A2 => "a2",
            Dominant::B2 => "b2",
            Dominant::C0 => "c0",
            Dominant::C1 => "c1",
            Dominant::D1 => "d1",
            Dominant::Rest => "rest",
        }
    }

    /// The word a person reads: "scale or distance" for a0, which carries
    /// focal scale and parallax together and so reads in degrees, never
    /// as 13.4's percentage; "tilt" for a1 and b1, "roll" for c0, "focal
    /// aspect" for a2 and b2 (fx ≠ fy), "centre or lens terms" for c1
    /// and d1 (the centres' difference, and V6's tangential and prism
    /// terms), and "depth or motion" for what the fit leaves ([`Signature`]'s
    /// docs).
    pub fn word(self) -> &'static str {
        match self {
            Dominant::A0 => "scale or distance",
            Dominant::A1 | Dominant::B1 => "tilt",
            Dominant::A2 | Dominant::B2 => "focal aspect",
            Dominant::C0 => "roll",
            Dominant::C1 | Dominant::D1 => "centre or lens terms",
            Dominant::Rest => "depth or motion",
        }
    }
}

/// The eight terms in [`Signature`]'s order, a0 to d1.
const NAMED: [Dominant; TERMS] = [
    Dominant::A0,
    Dominant::A1,
    Dominant::B1,
    Dominant::A2,
    Dominant::B2,
    Dominant::C0,
    Dominant::C1,
    Dominant::D1,
];

/// `s`'s eight terms, in [`Signature`]'s order.
fn terms(s: &Signature) -> [f64; TERMS] {
    [s.a0, s.a1, s.b1, s.a2, s.b2, s.c0, s.c1, s.d1]
}

/// What undoes the dominant term: the window's words and, where one tune
/// field of lens B undoes it one for one, that field and its change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hint {
    /// The window's words, for example "roll: drag lens B along the seam"
    /// (13.4's).
    pub words: &'static str,
    /// The tune field, as `set_stitch`'s JSON spells it, for example
    /// `"lenses[1].ypr_deg[2]"`; `None` where no one field undoes it.
    pub field: Option<&'static str>,
    /// The change to `field`, in its own unit, that undoes the term, its
    /// sign from the term's predicted response to the field nudged
    /// ([`hint`]); `None` where the term doesn't map one for one (a0:
    /// scale and distance share it).
    pub change: Option<f64>,
}

/// One frame's seam, as Measure seam and `look seam` report it (M3 plan
/// 13.4 and 14). A number that isn't finite is written as null, through
/// the fit's one NaN convention ([`super::fit::nan`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    /// The strip the reading was taken on ([`tier_for`]).
    pub tier: Tier,
    /// The rms of the shifts in the source's pixels, through
    /// [`source_px_per_deg`], over the bins with information
    /// ([`BinShift::informed`]), the bins the terms are fitted to: 13.4's
    /// "px rms". A valid bin with none matched at a shift its noise
    /// picked and counts only in `valid_bins`, `median_ncc` and
    /// `log_gain` (M3 plan amendment 5, a bin's three states). NaN,
    /// written null, with no bin informed.
    #[serde(with = "super::fit::nan")]
    pub misregistration_px: f64,
    /// The same in the strip's pixels: 4.2's unit, and the tests'.
    #[serde(with = "super::fit::nan")]
    pub misregistration_strip_px: f64,
    /// The source's pixels a degree at the seam, [across, along]
    /// ([`source_px_per_deg`]).
    #[serde(with = "super::fit::nan")]
    pub source_px_per_deg: [f64; 2],
    /// a0, a1, b1, a2, b2, c0, c1 and d1 in degrees, in [`Signature`]'s
    /// order.
    #[serde(with = "super::fit::nan")]
    pub terms_deg: [f64; 8],
    /// Each term's standard error, in degrees, in the same order
    /// ([`Signature::term_se_deg`]).
    #[serde(with = "super::fit::nan")]
    pub term_se_deg: [f64; 8],
    /// The rms of what the fit leaves, in degrees
    /// ([`Signature::rest_rms_deg`]).
    #[serde(with = "super::fit::nan")]
    pub rest_rms_deg: f64,
    /// How many bins measured a shift.
    pub valid_bins: usize,
    /// How many of those had information: the bins the terms are fitted
    /// to.
    pub informed_bins: usize,
    /// The median of the valid bins' NCC ([`Signature::median_ncc`]).
    #[serde(with = "super::fit::nan")]
    pub median_ncc: f64,
    /// ln(lens B / lens A) for R, G and B at unit gain, as the strips
    /// hold them ([`Signature::log_gain`]).
    #[serde(with = "super::fit::nan")]
    pub log_gain: [f64; 3],
    /// The step the picture shows, in EV, for R, G and B: (`log_gain` +
    /// ln g_B − ln g_A) / ln 2, g the frame's gains by block (M3 plan
    /// amendment 5: the log gains at unit gain, less the frame's gains).
    #[serde(with = "super::fit::nan")]
    pub step_ev: [f64; 3],
    /// The three steps made one by [`LUMA`]'s weights, in EV.
    #[serde(with = "super::fit::nan")]
    pub step_ev_luma: f64,
    /// The term the reading names ([`dominant`]), `None` where none
    /// that stands clear of its standard error ([`stands_clear`]), nor
    /// the rest, reaches [`NAMED_DEG`].
    pub dominant: Option<Dominant>,
    /// What undoes it ([`hint`]), `None` with no dominant term.
    pub hint: Option<Hint>,
}

impl Reading {
    /// The reading in one line, as the window shows it and `look`
    /// returns it: the misregistration in the source's pixels, c0, a0,
    /// and a1 and b1 together as one tilt, each where it stands clear of
    /// its standard error ([`stands_clear`]), and the step in EV less the
    /// frame's gains, by [`LUMA`]. Of `Plant::Roll`'s pair (lens B rolled
    /// +0.5° at 768² a lens, `tests/fine_tune.rs`) it is "3.0 px rms; roll
    /// +0.50°, scale or distance +0.00°; photometric step +0.0 EV": a0,
    /// 0.0018°, stands clear of its 0.0004°, and a1 and b1 don't. A
    /// figure that rounds to zero is written with a plus sign. Where
    /// fewer bins had information than matched, the misregistration says
    /// over how many of the valid bins it was taken: "36.8 px rms on 14
    /// of 34 bins; …".
    ///
    /// The tilt is that of the ones of a1 and b1 that stand clear. Where
    /// none of the three does, the line says [`WITHIN_NOISE`] if another
    /// term stands clear and [`NO_TERM`] if none does: clip 8 at 0.97 s,
    /// on 10 informed bins of 52, read a0 -279.13° with an error of
    /// 473.04°, and its line is "5.7 px rms on 10 of 52 bins; no term
    /// stands clear of the noise; photometric step +0.1 EV".
    ///
    /// Nothing that isn't finite is written as a number. With no valid
    /// bin there is nothing to read: [`NO_SHIFT`]. Where the bins leave
    /// the fit short of rank for c0, a0, a1 or b1 (valid bins with no
    /// texture, [`BinShift::informed`]), the terms are said to be
    /// unread, after how many of the valid bins had texture, which the
    /// misregistration then doesn't repeat; with none, nothing measured a
    /// misregistration either: "misregistration not measured; 0 of 72
    /// bins had texture, too few to read the terms; photometric step
    /// +0.0 EV" ([`NO_MISREGISTRATION`], [`TOO_FEW`]). A step that isn't
    /// finite is [`NO_STEP`].
    pub fn line(&self) -> String {
        if self.valid_bins == 0 {
            return NO_SHIFT.to_owned();
        }
        let [a0, a1, b1, _, _, c0, _, _] = self.terms_deg;
        let read = [a0, a1, b1, c0].iter().all(|t| t.is_finite());
        let misregistration = if !self.misregistration_px.is_finite() {
            NO_MISREGISTRATION.to_owned()
        } else if read && self.informed_bins < self.valid_bins {
            format!(
                "{:.1} px rms on {} of {} bins",
                self.misregistration_px, self.informed_bins, self.valid_bins
            )
        } else {
            format!("{:.1} px rms", self.misregistration_px)
        };
        let terms = if read {
            let clear = |i: usize| stands_clear(self.terms_deg[i], self.term_se_deg[i]);
            let tilt = [(1, a1), (2, b1)]
                .into_iter()
                .filter(|&(i, _)| clear(i))
                .fold(0.0, |tilt, (_, t)| f64::hypot(tilt, t));
            let named: Vec<String> = [
                clear(5).then(|| format!("roll {}°", signed(c0, 2))),
                clear(0).then(|| format!("scale or distance {}°", signed(a0, 2))),
                (clear(1) || clear(2)).then(|| format!("tilt {tilt:.2}°")),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !named.is_empty() {
                named.join(", ")
            } else if (0..TERMS).any(clear) {
                WITHIN_NOISE.to_owned()
            } else {
                NO_TERM.to_owned()
            }
        } else {
            format!(
                "{} of {} bins had texture, {TOO_FEW}",
                self.informed_bins, self.valid_bins
            )
        };
        let step = if self.step_ev_luma.is_finite() {
            format!("photometric step {} EV", signed(self.step_ev_luma, 1))
        } else {
            NO_STEP.to_owned()
        };
        format!("{misregistration}; {terms}; {step}")
    }

    /// The hint in one line, for example "Mostly roll: drag lens B along
    /// the seam", or `None` with no dominant term.
    pub fn hint_line(&self) -> Option<String> {
        self.hint.as_ref().map(|h| format!("Mostly {}", h.words))
    }
}

/// `v`, finite, to `places` places with its sign: a figure that rounds to
/// zero is written "+0.00", never "-0.00".
fn signed(v: f64, places: usize) -> String {
    let written = format!("{v:+.places$}");
    if written.parse::<f64>() == Ok(0.0) {
        format!("{:+.places$}", 0.0)
    } else {
        written
    }
}

/// What a rig is built of: [`Rig::build`]'s inputs, as the window keeps
/// them for its rig and `look` builds its own of. [`read`] and [`hint`]
/// take them, not the [`Rig`] they build: a hint's sign is the response
/// of its term to its tune field nudged, and a `Rig` keeps neither the
/// tune nor the frames each lens's tune turns it in.
#[derive(Debug, Clone, Copy)]
pub struct RigBuild<'a> {
    /// The two lenses' calibration blocks, as [`Rig::build`] reads them.
    pub calibration: &'a Calibration,
    /// How the blocks sit in the body: the binding, the conventions and
    /// the extrinsics [`Rig::build`] reads.
    pub geometry: &'a Geometry,
    /// The tune the rig is built under: each lens's yaw, pitch and roll,
    /// the stitch distance and the feather. A hint nudges one of lens B's
    /// angles in a copy of it.
    pub tune: &'a Tune,
    /// The media's front track, 0 or 1 (M3 plan 11.1).
    pub front_track: u8,
    /// Each track's side in pixels, by track.
    pub sides: [u32; 2],
}

impl RigBuild<'_> {
    /// [`Rig::build`] of these inputs.
    pub fn rig(&self) -> Result<Rig, RigError> {
        Rig::build(
            self.calibration,
            self.geometry,
            self.tune,
            self.front_track,
            self.sides,
        )
    }
}

/// The reading of `bins`, measured on strips of `spec` under the rig
/// `rig` builds, with the frame's `gains` by calibration block (unit
/// gains for a file's pair): the signature fitted to them
/// ([`super::signature`]), its terms named by [`dominant`] and [`hint`],
/// the misregistration in the source's pixels and the strip's, and the
/// photometric step less the gains.
///
/// `tier` is Tier 2 for a spec of 8 px/° or more and Tier 1 below, as
/// [`tier_for`] reads a source's scale, so a spec of neither tier reads
/// as the tier its scale reaches. Where `rig` builds no rig (which a rig
/// the strips were made under does), the source's scales and
/// `misregistration_px` are NaN and the hint has no change.
pub fn read(bins: &[BinShift], spec: &StripSpec, rig: &RigBuild, gains: [[f64; 3]; 2]) -> Reading {
    let s = signature(bins);
    let source = rig
        .rig()
        .map_or([f64::NAN; 2], |built| source_px_per_deg(&built));
    let (width, height) = spec.size();
    let strip = [
        f64::from(height) / (2.0 * spec.half_band_deg),
        f64::from(width) / 360.0,
    ];
    // The rms over the bins with information of each shift in pixels of
    // `[across, along]` a degree: NaN with none.
    let rms = |scale: [f64; 2]| {
        let (mut sum, mut n) = (0.0, 0.0);
        for bin in bins.iter().filter(|b| b.informed()) {
            sum += (bin.across_deg * scale[0]).powi(2) + (bin.along_deg * scale[1]).powi(2);
            n += 1.0;
        }
        (sum / n).sqrt()
    };
    let step_ev: [f64; 3] = std::array::from_fn(|c| {
        (s.log_gain[c] + gains[1][c].ln() - gains[0][c].ln()) / std::f64::consts::LN_2
    });
    let named = dominant(&s);
    Reading {
        tier: tier_at(spec.px_per_deg),
        misregistration_px: rms(source),
        misregistration_strip_px: rms(strip),
        source_px_per_deg: source,
        terms_deg: terms(&s),
        term_se_deg: s.term_se_deg,
        rest_rms_deg: s.rest_rms_deg,
        valid_bins: s.valid_bins,
        informed_bins: s.informed_bins,
        median_ncc: s.median_ncc,
        log_gain: s.log_gain,
        step_ev,
        step_ev_luma: (0..3).map(|c| LUMA[c] * step_ev[c]).sum(),
        dominant: named,
        hint: named.map(|d| hint(d, &s, rig)),
    }
}

/// The term `s` names: the largest by |term| in degrees of the terms
/// that stand clear of their standard errors ([`stands_clear`]),
/// [`Dominant::Rest`] where `s.rest_rms_deg` exceeds it, `None` where it
/// is under [`NAMED_DEG`] or every term is NaN. It is the rule
/// `attribute_to` and `largest_term` (`tests/common/attribution.rs`) take
/// the term they name from, in `tests/instrument.rs`' attribution matrix
/// and the dual-fisheye goldens' seam rows, so that the matrix holds the
/// product's rule.
///
/// A term nearer zero than [`CLEAR_SE`] of its standard errors is the
/// bins' noise as far as the fit can tell, whatever its size, and isn't
/// named: on clip 8 at 0.97 s, on 10 informed bins of 52, a1 read
/// 302.9° with an error of 575.4° and no term stood clear, and at 15.98
/// s the largest term, a0 at -2.56°, stood 0.90 of its error from zero
/// where a1 stood 2.85 (`tests/fine_tune.rs`,
/// `a_term_is_named_only_clear_of_its_standard_error`). The rest is
/// weighed first and the cut after: the larger of the largest clear term
/// (0 with none) and the rest is named where it reaches [`NAMED_DEG`]. So
/// a seam whose terms are all under 0.03°, or none clear, and whose rest
/// is over them names [`Dominant::Rest`] where the rest reaches 0.03°,
/// and nothing where it doesn't. Of two terms the same size, the later
/// in [`Signature`]'s order is named.
pub fn dominant(s: &Signature) -> Option<Dominant> {
    let t = terms(s);
    if t.iter().all(|t| !t.is_finite()) {
        return None;
    }
    let largest = (0..TERMS)
        .filter(|&i| stands_clear(t[i], s.term_se_deg[i]))
        .max_by(|&a, &b| t[a].abs().total_cmp(&t[b].abs()));
    let size = largest.map_or(0.0, |i| t[i].abs());
    let (named, size) = match largest {
        _ if s.rest_rms_deg > size => (Dominant::Rest, s.rest_rms_deg),
        Some(i) => (NAMED[i], size),
        None => return None,
    };
    (size >= NAMED_DEG).then_some(named)
}

/// The hint for `d`: its words, and the field and change that undo it,
/// the change from `s`'s term.
///
/// | term | words | field | change |
/// |---|---|---|---|
/// | c0 | roll: drag lens B along the seam | `lenses[1].ypr_deg[2]` | the nudge's |
/// | a1 | tilt: drag lens B across the seam | `lenses[1].ypr_deg[0]` | the nudge's |
/// | b1 | tilt: drag lens B across the seam | `lenses[1].ypr_deg[1]` | the nudge's |
/// | a0 | scale or distance: Shift+Alt-drag, or Estimate distance | `q_per_m` | none |
/// | a2, b2 | focal aspect: compare the lenses' numbers in the Stitch pane | none | none |
/// | c1, d1 | centre or lens terms: compare the lenses' numbers in the Stitch pane | none | none |
/// | rest | depth or motion: no one lens number undoes it; see the Stitch pane | none | none |
///
/// A rotation's change takes its sign from a prediction, never a fixed
/// table (M3 plan 13.4; design 3.1 item 2): the rig `rig` builds with the
/// field moved by +0.1°, against the same rig unmoved,
/// both predicted ([`predict`]) of pictures that the unmoved rig's own
/// unproject holds at its stitch distance (which predict no shift of
/// it), gives the term's response k to the nudge; the change that
/// undoes a term t is then −t · 0.1 / k. Which way a tune angle turns
/// lens B in the rig's frame depends on the geometry (block 1's view
/// frame is a half turn under the direct binding with track 0 in front,
/// and the identity under the reversed one), so no one sign holds for
/// every camera. The change is `None` where the nudged rig doesn't build
/// or the term answers the nudge by under a tenth of it, as no one field
/// undoes it then.
pub fn hint(d: Dominant, s: &Signature, rig: &RigBuild) -> Hint {
    const ROLL: &str = "roll: drag lens B along the seam";
    const TILT: &str = "tilt: drag lens B across the seam";
    let pane = |words| Hint {
        words,
        field: None,
        change: None,
    };
    // The words, lens B's angle that undoes the term (yaw, pitch or
    // roll) as `set_stitch` spells it and by index, and the term's place
    // in the signature's order.
    let (words, field, angle, i) = match d {
        Dominant::C0 => (ROLL, "lenses[1].ypr_deg[2]", 2, 5),
        Dominant::A1 => (TILT, "lenses[1].ypr_deg[0]", 0, 1),
        Dominant::B1 => (TILT, "lenses[1].ypr_deg[1]", 1, 2),
        Dominant::A0 => {
            return Hint {
                words: "scale or distance: Shift+Alt-drag, or Estimate distance",
                field: Some("q_per_m"),
                change: None,
            };
        }
        Dominant::A2 | Dominant::B2 => {
            return pane("focal aspect: compare the lenses' numbers in the Stitch pane");
        }
        Dominant::C1 | Dominant::D1 => {
            return pane("centre or lens terms: compare the lenses' numbers in the Stitch pane");
        }
        Dominant::Rest => {
            return pane("depth or motion: no one lens number undoes it; see the Stitch pane");
        }
    };
    let change = response(rig, angle, i).map(|k| -terms(s)[i] * NUDGE_DEG / k);
    Hint {
        words,
        field: Some(field),
        change: change.filter(|c| c.is_finite()),
    }
}

/// The nudge a hint's sign is read from, in degrees of lens B's tune.
const NUDGE_DEG: f64 = 0.1;

/// The response of term `i` to lens B's tune angle `angle` (yaw, pitch
/// or roll) moved by [`NUDGE_DEG`], in degrees, under the rig `rig`
/// builds: `None` where either rig doesn't build, or the response is
/// under a tenth of the nudge.
fn response(rig: &RigBuild, angle: usize, i: usize) -> Option<f64> {
    let at = rig.rig().ok()?;
    let mut tune = *rig.tune;
    tune.lenses[1].ypr_deg[angle] += NUDGE_DEG;
    let nudged = RigBuild {
        tune: &tune,
        ..*rig
    }
    .rig()
    .ok()?;
    // What the rig at hand predicts no shift of: its own unproject at its
    // stitch distance.
    let depth = SceneDepth::Uniform(at.q);
    let spec = StripSpec::TIER1;
    let term = |model: &Rig| {
        let bins = predict(model, &spec, |b, px| {
            shows(&at, &depth, model.lenses[b].track, px)
        });
        terms(&signature(&bins))[i]
    };
    let k = term(&nudged) - term(&at);
    (k.abs() >= 0.1 * NUDGE_DEG).then_some(k)
}
