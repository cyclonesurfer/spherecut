//! What Measure seam and `look`'s mode seam say of one frame's seam (M3
//! plan 13.4 and 14; D65): the signature's terms, the misregistration in
//! the source's own pixels, the photometric step in EV less the frame's
//! gains, the dominant term and a hint, in one set of words. The window
//! shows [`Reading::line`] and [`Reading::hint_line`] as they are and
//! `look` returns the same strings beside the numbers, so Pat and an
//! agent are told the same thing of one seam.

use serde::Serialize;
use spherecut_sphere::rig::Rig;

use super::{BinShift, Signature, StripSpec};

/// A term under this many degrees is not named: amendment 5's 0.03°
/// (`tests/common/attribution.rs`' `TERM_DEG`).
pub const NAMED_DEG: f64 = 0.03;

/// Rec. 709's luma weights, by which the three channels' steps make one
/// figure (M3 plan amendment 5).
pub const LUMA: [f64; 3] = [0.2126, 0.7152, 0.0722];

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
        todo!("M3.13 unit (a)")
    }
}

/// The tier a reading of `rig`'s seam is taken at: Tier 2 where both
/// lenses' least scale across the seam ([`source_px_per_deg`]) reaches
/// Tier 2's 8 px/°, else Tier 1. So a 768² X5-like pair reads at Tier 1,
/// its own scale ([`StripSpec::TIER1`]'s doc), and an 8K master at Tier
/// 2 (M3 plan amendment 5's first option: a tier's size, and no second
/// scale).
#[expect(unused_variables, reason = "M3.13 unit (a) writes the body")]
pub fn tier_for(rig: &Rig) -> Tier {
    todo!("M3.13 unit (a)")
}

/// The source's own pixels a degree at the seam, [across, along]: from
/// `Rig::texel` of both lenses at the seam's bins, the least of the two
/// lenses' medians over φ. 3.81 and 6.0 at 768² a lens
/// (`tests/common/budget.rs`' `ACROSS_PX` and `ALONG_PX`).
#[expect(unused_variables, reason = "M3.13 unit (a) writes the body")]
pub fn source_px_per_deg(rig: &Rig) -> [f64; 2] {
    todo!("M3.13 unit (a)")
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
        todo!("M3.13 unit (a)")
    }

    /// The word a person reads: "scale or distance" for a0, which carries
    /// focal scale and parallax together and so reads in degrees, never
    /// as 13.4's percentage; "tilt", "roll" and so on.
    pub fn word(self) -> &'static str {
        todo!("M3.13 unit (a)")
    }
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
    /// The change to `field`, in its own unit, that undoes the term;
    /// `None` where the term doesn't map one for one (a0: scale and
    /// distance share it).
    pub change: Option<f64>,
}

/// One frame's seam, as Measure seam and `look seam` report it (M3 plan
/// 13.4 and 14). A number that isn't finite is written as null, through
/// the fit's one NaN convention ([`super::fit::nan`]).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    /// The strip the reading was taken on ([`tier_for`]).
    pub tier: Tier,
    /// The rms over valid bins of the shifts in the source's pixels,
    /// through [`source_px_per_deg`]: 13.4's "px rms". NaN, written
    /// null, with no valid bin.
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
    /// reaches [`NAMED_DEG`].
    pub dominant: Option<Dominant>,
    /// What undoes it ([`hint`]), `None` with no dominant term.
    pub hint: Option<Hint>,
}

impl Reading {
    /// The reading in one line, as the window shows it and `look`
    /// returns it, for example "1.9 px rms; roll +0.50°, scale or distance
    /// −0.01°, tilt 0.01°; photometric step +0.02 EV".
    pub fn line(&self) -> String {
        todo!("M3.13 unit (a)")
    }

    /// The hint in one line, for example "Mostly roll: drag lens B along
    /// the seam", or `None` with no dominant term.
    pub fn hint_line(&self) -> Option<String> {
        todo!("M3.13 unit (a)")
    }
}

/// The reading of `bins`, measured on strips of `spec` under `rig`, with
/// the frame's `gains` by calibration block (unit gains for a file's
/// pair): the signature fitted to them ([`super::signature`]), its terms
/// named by [`dominant`] and [`hint`], the misregistration in the
/// source's pixels and the strip's, and the photometric step less the
/// gains.
#[expect(unused_variables, reason = "M3.13 unit (a) writes the body")]
pub fn read(bins: &[BinShift], spec: &StripSpec, rig: &Rig, gains: [[f64; 3]; 2]) -> Reading {
    todo!("M3.13 unit (a)")
}

/// The term `s` names: the largest finite term by |term| in degrees,
/// [`Dominant::Rest`] where `s.rest_rms_deg` exceeds it, `None` where it
/// is under [`NAMED_DEG`] or every term is NaN. It is the rule
/// `attribute_to` (`tests/common/attribution.rs`) holds in
/// `tests/instrument.rs`' attribution matrix, so that the matrix holds
/// the product's rule.
#[expect(unused_variables, reason = "M3.13 unit (a) writes the body")]
pub fn dominant(s: &Signature) -> Option<Dominant> {
    todo!("M3.13 unit (a)")
}

/// The hint for `d`: its words, and the field and change that undo it,
/// the change from `s`'s term.
#[expect(unused_variables, reason = "M3.13 unit (a) writes the body")]
pub fn hint(d: Dominant, s: &Signature) -> Hint {
    todo!("M3.13 unit (a)")
}
