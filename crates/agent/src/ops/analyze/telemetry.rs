//! `analyze telemetry` (M4.9, design 5.4): a camera file's IMU over the
//! span, in buckets: the rotation rate's mean and largest, |a|'s least and
//! largest, the seconds of freefall and of high g (fusion's spans, |a|
//! under 0.5 g and over 1.5 g), and how far gravity was trusted; the
//! IMU's report (model, rate, gaps, bias and where it came from, the
//! clock); and the events (freefall, high g, a fast turn of 1000 °/s or
//! more), at most [`crate::limits::LISTED`]. Every time is look's exact
//! clip time, through `ClipClock::clip_time`. A file without an IMU is
//! `no_imu` in the file's words.
//!
//! M4.9's types commit (T3) fixes the signature; unit 9B fills it. Until
//! then `analyze` refuses the kind before it reads the file
//! ([`not_yet`]).

use serde_json::Value;
use spherecut_media::Source;
use spherecut_media::probe::ProbeReport;

use super::{Measured, Span};
use crate::error::{ToolError, codes};
use crate::ops::Ctx;

/// The refusal of the kind until unit 9B.
pub(super) fn not_yet() -> ToolError {
    ToolError::new(codes::NOT_YET, "telemetry arrives with M4.9")
}

/// The buckets of `span` measured from `src`'s IMU, the IMU's report and
/// the events in the summary.
#[expect(dead_code, reason = "M4 unit 9B calls it")]
pub(super) fn run(
    src: Source<'_>,
    report: &ProbeReport,
    span: &Span,
    cx: &Ctx,
) -> Result<Measured, ToolError> {
    let _ = (src, report, span, cx);
    todo!("M4 unit 9B")
}

/// One event of the list, as the result's JSON holds it.
#[expect(dead_code, reason = "M4 unit 9B calls it")]
fn event(kind: &str, from_s: f64, to_s: Option<f64>, value: Option<f64>) -> Value {
    let _ = (kind, from_s, to_s, value);
    todo!("M4 unit 9B")
}
