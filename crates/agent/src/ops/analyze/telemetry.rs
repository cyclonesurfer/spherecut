//! `analyze telemetry` (M4.9, design 5.4): a camera file's IMU over the
//! span, in buckets: the rotation rate's mean and largest, |a|'s least and
//! largest, the seconds of freefall and of high g (fusion's spans, |a|
//! under 0.5 g and over 1.5 g), and how far gravity was trusted; the
//! IMU's report (model, rate, gaps, bias and where it came from, the
//! clock, and what was assumed: the full scales, the lead-in); and the events (freefall, high g, a fast turn of 1000 °/s or
//! more on a gyro axis), at most [`crate::limits::LISTED`]. Every time is
//! look's exact clip time, through `ClipClock::clip_time`. A file without
//! an IMU is `no_imu` in the file's words.
//!
//! The file's motion is read and fused once (`media::motion::read`), one
//! step against the call's deadline: buckets are cheap after it, so the
//! answer is always complete.

use std::ops::Range;

use serde_json::{Value, json};
use spherecut_core::project::MediaVideo;
use spherecut_core::{FrameRate, Rational, Time};
use spherecut_media::Source;
use spherecut_media::motion::{self, ClockKind, MediaMotion, MotionError};
use spherecut_media::probe::{ProbeReport, StreamInfo};
use spherecut_motion::BiasSource;
use spherecut_motion::fuse::DOUBT_RATE;

use super::{Measured, Span, round, secs};
use crate::error::{ToolError, codes};
use crate::limits::LISTED;
use crate::ops::Ctx;

/// The buckets of `span` measured from `src`'s IMU (video `stream`'s
/// clock), the IMU's report and the events in the summary, which
/// `analyze` lifts to the result's top level.
pub(super) fn run(
    src: Source<'_>,
    report: &ProbeReport,
    stream: &StreamInfo,
    span: &Span,
    cx: &Ctx,
) -> Result<Measured, ToolError> {
    let video = media_video(report, stream, span)?;
    let read = motion::read(src.open, &video).map_err(|e| no_imu(&e))?;
    // The read is the one step; the buckets after it are cheap, so a read
    // that ends past the deadline still answers whole (as `Pace::stop`
    // takes `timed_out`). A cancel ends the call.
    match cx.call.check() {
        Err(e) if e.code != codes::TIMED_OUT => return Err(e),
        _ => {}
    }
    Ok(measure(&read, span))
}

/// The video whose clock places the frames when the file's record 4
/// can't (a pts clock): the stream's index, size, rate and length.
fn media_video(
    report: &ProbeReport,
    stream: &StreamInfo,
    span: &Span,
) -> Result<MediaVideo, ToolError> {
    let rate = stream
        .avg_frame_rate
        .or(stream.r_frame_rate)
        .and_then(|r| FrameRate::new(r).ok())
        .ok_or_else(|| {
            ToolError::new(
                codes::NO_IMU,
                "has no frame rate to place its IMU's samples on",
            )
            .at("file")
        })?;
    let (width, height) = stream
        .video
        .as_ref()
        .map_or((0, 0), |v| (v.width, v.height));
    Ok(MediaVideo {
        stream: u32::try_from(stream.index).unwrap_or(u32::MAX),
        width,
        height,
        rate,
        duration: stream
            .duration
            .or(report.container.duration)
            .unwrap_or(span.to),
    })
}

/// `no_imu`, in the words of why the file's motion can't be read: the
/// file's, never its bytes' (field 2 is Spherecut's quotation of it).
fn no_imu(e: &MotionError) -> ToolError {
    let next = match e {
        MotionError::NotACamera | MotionError::NoImu => "analyze a camera's own file (.insv)",
        MotionError::UnmeasuredModel { .. } => "probe it for the camera's model",
        MotionError::Camera(_) | MotionError::Clip(_) => "probe it for what its trailer holds",
    };
    ToolError::new(codes::NO_IMU, format!("has no IMU Spherecut can read: {e}"))
        .at("file")
        .next(next)
}

/// One bucket's sums.
#[derive(Debug, Clone, Copy)]
struct Bucket {
    samples: usize,
    rate_sum: f64,
    rate_max: f64,
    accel_min: f64,
    accel_max: f64,
    freefall: usize,
    high_g: usize,
    trust_sum: f64,
}

impl Default for Bucket {
    fn default() -> Bucket {
        Bucket {
            samples: 0,
            rate_sum: 0.0,
            rate_max: 0.0,
            accel_min: f64::INFINITY,
            accel_max: 0.0,
            freefall: 0,
            high_g: 0,
            trust_sum: 0.0,
        }
    }
}

/// An event, at its clip time.
#[derive(Debug, Clone, PartialEq)]
enum Event {
    Freefall { from: f64, to: f64 },
    HighG { at: f64, g: f64 },
    FastTurn { at: f64, dps: f64 },
}

impl Event {
    fn start(&self) -> f64 {
        match *self {
            Event::Freefall { from, .. } => from,
            Event::HighG { at, .. } | Event::FastTurn { at, .. } => at,
        }
    }

    fn json(&self) -> Value {
        match *self {
            Event::Freefall { from, to } => event("freefall", from, Some(to), None),
            Event::HighG { at, g } => event("high_g", at, None, Some(("g", round(g, 2)))),
            Event::FastTurn { at, dps } => {
                event("fast_turn", at, None, Some(("dps", round(dps, 1))))
            }
        }
    }
}

/// What the motion's samples say over `span`.
fn measure(m: &MediaMotion, span: &Span) -> Measured {
    let samples = m.clip.series.samples();
    let fused = &m.clip.fused;
    let fr = &fused.report;
    let bias = fr.bias;
    // Each sample's share of a second: the mean spacing.
    let dt = 1.0 / m.report.rate_hz.max(f64::MIN_POSITIVE);
    // The clip clock's times. No project, so no sync offset.
    let clip: Vec<f64> = samples
        .iter()
        .map(|s| m.clock.clip_time(s.t, 0.0))
        .collect();
    let in_spans = |spans: &[Range<usize>]| {
        let mut mark = vec![false; samples.len()];
        for r in spans {
            for x in &mut mark[r.start.min(samples.len())..r.end.min(samples.len())] {
                *x = true;
            }
        }
        mark
    };
    let freefall = in_spans(&fr.freefall_spans);
    let high_g = in_spans(&fr.high_g_spans);
    let (start, end) = (span.start(), span.end());
    let mut buckets = vec![Bucket::default(); span.n];
    for (i, s) in samples.iter().enumerate() {
        let t = clip[i];
        if t < start || t >= end {
            continue;
        }
        let k = (((t - start) / span.width()).floor() as usize).min(span.n - 1);
        let b = &mut buckets[k];
        let rate = (s.gyro - bias).length().to_degrees();
        let a = s.accel.length();
        b.samples += 1;
        b.rate_sum += rate;
        b.rate_max = b.rate_max.max(rate);
        b.accel_min = b.accel_min.min(a);
        b.accel_max = b.accel_max.max(a);
        b.freefall += usize::from(freefall[i]);
        b.high_g += usize::from(high_g[i]);
        b.trust_sum += fused.trust.get(i).copied().unwrap_or(0.0);
    }
    let within = |t: f64| t >= start && t < end;
    let mut events = Vec::new();
    // A freefall the span cuts is listed from its first sample in the
    // span to its last: never a time before the span (a negative clip
    // time before the first frame) or after it, which look can't take.
    for r in &fr.freefall_spans {
        let mut inside = r
            .clone()
            .filter_map(|i| clip.get(i).copied())
            .filter(|&t| within(t));
        let Some(from) = inside.next() else {
            continue;
        };
        let to = inside.next_back().unwrap_or(from);
        events.push(Event::Freefall { from, to });
    }
    for r in &fr.high_g_spans {
        let peak = r.clone().filter(|&i| i < samples.len()).max_by(|&a, &b| {
            samples[a]
                .accel
                .length()
                .total_cmp(&samples[b].accel.length())
        });
        if let Some(i) = peak.filter(|&i| within(clip[i])) {
            events.push(Event::HighG {
                at: clip[i],
                g: samples[i].accel.length(),
            });
        }
    }
    // Runs of samples with a gyro axis at fusion's DOUBT_RATE (1000 °/s,
    // half the X5's range, where a gyro nears clipping) or more, each at
    // its fastest.
    let axis = |i: usize| samples[i].gyro.abs().max_element();
    let axis_dps = |i: usize| axis(i).to_degrees();
    let mut run: Option<usize> = None;
    for i in 0..=samples.len() {
        let fast = i < samples.len() && axis(i) >= DOUBT_RATE;
        match (fast, run) {
            (true, None) => run = Some(i),
            (false, Some(first)) => {
                run = None;
                let peak = (first..i).max_by(|&a, &b| axis_dps(a).total_cmp(&axis_dps(b)));
                if let Some(p) = peak.filter(|&p| within(clip[p])) {
                    events.push(Event::FastTurn {
                        at: clip[p],
                        dps: axis_dps(p),
                    });
                }
            }
            _ => {}
        }
    }
    events.sort_by(|a, b| a.start().total_cmp(&b.start()));

    let buckets_json: Vec<Value> = buckets
        .iter()
        .enumerate()
        .map(|(k, b)| bucket_json(span, k, b, dt))
        .collect();
    let total = buckets.iter().fold(Bucket::default(), |mut t, b| {
        t.samples += b.samples;
        t.rate_sum += b.rate_sum;
        t.rate_max = t.rate_max.max(b.rate_max);
        t.accel_min = t.accel_min.min(b.accel_min);
        t.accel_max = t.accel_max.max(b.accel_max);
        t.freefall += b.freefall;
        t.high_g += b.high_g;
        t.trust_sum += b.trust_sum;
        t
    });
    let r = &m.report;
    let bias_from = match (&fr.refit, fr.bias_source) {
        (Some(_), _) => "refit",
        (None, BiasSource::StillSpans { .. }) => "still",
        (None, BiasSource::NoStillSpan) => "none",
    };
    let bias_dps = [bias.x, bias.y, bias.z].map(|v| round(v.to_degrees(), 4));
    let imu = json!({
        "model": m.model.model,
        "rate_hz": round(r.rate_hz, 1),
        "samples": r.samples,
        "gaps": r.gaps,
        "long_gaps": m.clip.series.report().long_gaps,
        "ranges_assumed": r.ranges_assumed,
        "lead_in_assumed": r.lead_in_assumed,
        "bias_dps": bias_dps,
        "bias_from": bias_from,
        "clock": match m.clock.from_pts() {
            true => ClockKind::Pts,
            false => ClockKind::Exposure,
        },
    });
    let listed: Vec<Value> = events.iter().take(LISTED).map(Event::json).collect();
    let summary = json!({
        "imu": imu,
        "events": listed,
        "event_count": events.len(),
        "rate_dps": {
            "mean": mean(total.rate_sum, total.samples, 1),
            "max": round(total.rate_max, 1),
        },
        "accel_g": accel(&total),
        "freefall_s": secs(total.freefall as f64 * dt),
        "high_g_s": secs(total.high_g as f64 * dt),
        "trusted": mean(total.trust_sum, total.samples, 2),
    });
    Measured {
        buckets: buckets_json,
        summary,
        stopped: None,
        warnings: Vec::new(),
    }
}

/// `sum / n` rounded, or null for no samples.
fn mean(sum: f64, n: usize, places: i32) -> Value {
    if n == 0 {
        return Value::Null;
    }
    json!(round(sum / n as f64, places))
}

/// |a|'s least and largest, or null for no samples.
fn accel(b: &Bucket) -> Value {
    if b.samples == 0 {
        return Value::Null;
    }
    json!({"min": round(b.accel_min, 2), "max": round(b.accel_max, 2)})
}

/// Bucket `k` as the result holds it.
fn bucket_json(span: &Span, k: usize, b: &Bucket, dt: f64) -> Value {
    let to = if k + 1 == span.n {
        span.end()
    } else {
        span.bucket_start(k + 1)
    };
    json!({
        "from": secs(span.bucket_start(k)),
        "to": secs(to),
        "samples": b.samples,
        "rate_dps": if b.samples == 0 {
            Value::Null
        } else {
            json!({"mean": round(b.rate_sum / b.samples as f64, 1), "max": round(b.rate_max, 1)})
        },
        "accel_g": accel(b),
        "freefall_s": secs(b.freefall as f64 * dt),
        "high_g_s": secs(b.high_g as f64 * dt),
        "trusted": mean(b.trust_sum, b.samples, 2),
    })
}

/// A clip time in seconds as look's exact time: to the microsecond, which
/// the IMU's stamps are in.
fn exact(s: f64) -> Time {
    Rational::new((s * 1e6).round() as i64, 1_000_000).map_or(Time::ZERO, Time::seconds)
}

/// One event of the list, as the result's JSON holds it: `from` and `to`
/// for a span, `at` for a moment, with its value.
fn event(kind: &str, from_s: f64, to_s: Option<f64>, value: Option<(&str, f64)>) -> Value {
    let mut v = json!({"kind": kind});
    match to_s {
        Some(to) => {
            v["from"] = json!(exact(from_s));
            v["to"] = json!(exact(to));
        }
        None => v["at"] = json!(exact(from_s)),
    }
    if let Some((k, x)) = value {
        v[k] = json!(x);
    }
    v
}
