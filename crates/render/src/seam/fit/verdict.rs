//! 8.6's rules as one function (M3 plan 8.6, 22.3): what a camera's
//! table entry becomes after one or two clips' reports. A rule that is
//! decisive settles its convention; one that isn't takes its row's
//! redirect value or stays open, and says so. There is always an entry.

use serde::{Deserialize, Serialize};
use spherecut_sphere::rig::Geometry;

use super::{FitReport, QuestionId};

/// What the rules are told beside the reports.
#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    /// Whether the clips are stand-ins for the takes the rules were
    /// written for (clips 8 to 10 before takes 14 and 15): what settles
    /// is then recorded as provisional evidence.
    pub provisional: bool,
    /// What the entry's evidence cites: the report's docs path.
    pub evidence: String,
    /// The tripod's height from Pat's note, in metres, which the usable
    /// take's rule asks for and Q4 checks the fitted height against.
    pub tripod_height_m: Option<f64>,
    /// Whether Pat's note says nothing stood nearer than 10 m (the
    /// usable take's rule); `None` where the note doesn't say.
    pub clear_to_10m: Option<bool>,
}

/// How one rule came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The rule's "settled when" held, and the entry takes its answer.
    Settled,
    /// Its "redirect when" held, and the entry takes the row's redirect
    /// value.
    Redirect,
    /// Neither: the entry keeps what it had, and the question stays
    /// open with its numbers.
    Open,
}

/// One rule that spoke, in words a note can quote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fired {
    pub question: QuestionId,
    pub outcome: Outcome,
    /// What it found, with its numbers.
    pub text: String,
}

/// A camera's table entry as the rules leave it.
///
/// Its JSON is in a report's form: every key required, unknown keys
/// refused, and an entry of another [`super::VERSION`] refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// [`super::VERSION`]: the version of the reports it was made from
    /// and of the rules that made it.
    #[serde(deserialize_with = "version")]
    pub version: u32,
    /// The conventions, with their status and evidence.
    pub geometry: Geometry,
    /// Whether the app stitches the camera's files: false only where
    /// the gross rule fails, and the geometry is then the report's base
    /// as given.
    pub stitchable: bool,
    /// Every rule that spoke, in [`QuestionId::ALL`]'s order.
    pub fired: Vec<Fired>,
}

/// Reads an entry's version, and refuses any but [`super::VERSION`].
fn version<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    super::version_of(d, "entry")
}

/// 8.6's rules on `primary`'s report, with `second` as the second scene
/// that condition 4 of the decisiveness rule asks for: each question the
/// reports speak to is settled, redirected or left open as its row says,
/// and the entry takes what follows, from `primary`'s base geometry, at
/// this build's [`super::VERSION`].
///
/// It always returns an entry (8.6's "M3.6 always writes an entry"): it
/// never fails and never panics, whatever the reports hold, NaN
/// included, and whether or not they are of one camera.
#[expect(unused_variables, reason = "M3.6 unit (b) writes the body")]
pub fn verdict(primary: &FitReport, second: Option<&FitReport>, rules: &Rules) -> Entry {
    todo!()
}
