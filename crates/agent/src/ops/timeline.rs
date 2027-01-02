//! The timeline's editing operations as `edit` ops (m5-plan 8, M5.3):
//! `insert`, `overwrite`, `razor`, `lift`, `ripple_delete`, `trim`,
//! `roll`, `slip`, `slide` and `move_clips`, each read from the agent's
//! form here and planned by the matching function of
//! `spherecut_core::project::timeline` (D121) against the project the
//! call's earlier edits leave, so that one wire edit becomes the list of
//! core edits the window would make for the same operation.
//!
//! Times: `at` is the sequence's time, frames at its rate, as `add_clip`'s
//! `at` is; `source` is the media's time, frames at its rate; `by` is a
//! signed time at the sequence's rate (`signed`).

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use spherecut_core::project::timeline::{self, Cut, Edge, Planned};
use spherecut_core::project::{
    Clip, ClipAudio, ClipId, Code, EditError, INITIAL_VIEW, MediaId, Problem, Project, Range,
    TrackId, ViewAnim,
};
use spherecut_core::{FrameRate, Rational, Time};

use super::edit::{times, wire_time};
use super::look::TimeArg;
use super::project as proj;
use crate::error::{ToolError, codes};

/// The operations' names, in the order the edit reference lists them.
pub(crate) const OPERATIONS: [&str; 10] = [
    "insert",
    "overwrite",
    "razor",
    "lift",
    "ripple_delete",
    "trim",
    "roll",
    "slip",
    "slide",
    "move_clips",
];

/// `op`, if it names an operation, as the reference's own `&'static str`.
pub(crate) fn operation(op: Option<&str>) -> Option<&'static str> {
    let op = op?;
    OPERATIONS.iter().copied().find(|o| *o == op)
}

/// What a wire operation asks, its times in the file's form.
#[derive(Debug)]
pub(crate) struct Asked {
    op: &'static str,
    what: What,
}

#[derive(Debug)]
enum What {
    /// `insert` (`overwrite` false) or `overwrite`.
    Lay {
        overwrite: bool,
        track: TrackId,
        at: Time,
        cut: Cut,
    },
    Razor {
        at: Time,
        tracks: Vec<TrackId>,
    },
    /// `lift` (`ripple` false) or `ripple_delete`.
    Remove {
        ripple: bool,
        clips: Vec<ClipId>,
        linked: bool,
    },
    Trim {
        clip: ClipId,
        edge: Edge,
        by: Time,
        ripple: bool,
        linked: bool,
    },
    Roll {
        clip: ClipId,
        by: Time,
        linked: bool,
    },
    Slip {
        clip: ClipId,
        by: Time,
        linked: bool,
    },
    Slide {
        clip: ClipId,
        by: Time,
        linked: bool,
    },
    Move {
        clips: Vec<ClipId>,
        by: Time,
        to: Option<TrackId>,
        linked: bool,
    },
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayForm {
    #[serde(rename = "op")]
    _op: String,
    track: TrackId,
    at: Value,
    media: MediaId,
    source: SourceForm,
    audio: Option<TrackId>,
    view: Option<Value>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceForm {
    start: Value,
    end: Value,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RazorForm {
    #[serde(rename = "op")]
    _op: String,
    at: Value,
    tracks: Option<Vec<TrackId>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipsForm {
    #[serde(rename = "op")]
    _op: String,
    clips: Vec<ClipId>,
    #[serde(default = "yes")]
    linked: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum EdgeForm {
    Head,
    Tail,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TrimForm {
    #[serde(rename = "op")]
    _op: String,
    clip: ClipId,
    edge: EdgeForm,
    by: Value,
    #[serde(default)]
    ripple: bool,
    #[serde(default = "yes")]
    linked: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ByForm {
    #[serde(rename = "op")]
    _op: String,
    clip: ClipId,
    by: Value,
    #[serde(default = "yes")]
    linked: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveForm {
    #[serde(rename = "op")]
    _op: String,
    clips: Vec<ClipId>,
    by: Value,
    to: Option<TrackId>,
    #[serde(default = "yes")]
    linked: bool,
}

/// The forms of `by`, as a refusal gives them.
const BY_FORMS: &str = "a signed time at the sequence's rate: \"-10f\" (ten frames earlier), \
                        \"0.5\", \"+1:02.5\", \"-30000/1001\" or [-1, 2]";

/// Wire edit `i`, the operation `op`, read against `p` (the project the
/// call's earlier edits leave): its fields, its times turned into the
/// file's. A form that doesn't read is `bad_argument` at `edits[i]`, a
/// time that doesn't at its field.
pub(crate) fn read(i: usize, op: &'static str, v: Value, p: &Project) -> Result<Asked, ToolError> {
    let arg = format!("edits[{i}]");
    let what = match op {
        "insert" | "overwrite" => {
            let f: LayForm = form(&arg, op, v)?;
            let sequence = p.track(f.track).map(|(s, _)| s.rate);
            let at = time(&format!("{arg}.at"), &f.at, sequence.or(one_rate(p)))?;
            let media = p.media_by_id(f.media).map(|m| m.video.rate);
            let start = time(&format!("{arg}.source.start"), &f.source.start, media)?;
            let end = time(&format!("{arg}.source.end"), &f.source.end, media)?;
            // Its length made whole frames of the sequence, as the window
            // cuts (the M5.6 review's second finding).
            let source = match (sequence, p.media_by_id(f.media)) {
                (Some(rate), Some(m)) if end > start => {
                    timeline::on_sequence_grid(Range { start, end }, m.video.duration, rate)
                        .ok_or_else(|| {
                            ToolError::new(
                                codes::BAD_ARGUMENT,
                                "source holds less than one of the sequence's frames before \
                                 the file's end",
                            )
                            .at(format!("{arg}.source"))
                            .next("start it earlier")
                        })?
                }
                _ => Range { start, end },
            };
            let view = match f.view {
                Some(mut view) => {
                    let here = format!("{arg}.view");
                    times(&mut view, &here, &|_| media)?;
                    serde_json::from_value::<ViewAnim>(view).map_err(|e| {
                        ToolError::new(codes::BAD_ARGUMENT, format!("doesn't read as a view: {e}"))
                            .at(&here)
                            .next("give it as add_clip's clip.view, or leave it out")
                    })?
                }
                None => INITIAL_VIEW.anim(start),
            };
            What::Lay {
                overwrite: op == "overwrite",
                track: f.track,
                at,
                cut: Cut {
                    clip: Clip {
                        id: ClipId::NEW,
                        media: f.media,
                        source,
                        at: Time::ZERO,
                        markers: Vec::new(),
                        view,
                        link: None,
                        audio: ClipAudio::ON,
                    },
                    audio: f.audio,
                },
            }
        }
        "razor" => {
            let f: RazorForm = form(&arg, op, v)?;
            let tracks = match f.tracks {
                Some(t) => t,
                None => p.the_sequence().tracks.iter().map(|t| t.id).collect(),
            };
            let rate = tracks
                .first()
                .and_then(|t| p.track(*t))
                .map(|(s, _)| s.rate)
                .or(one_rate(p));
            What::Razor {
                at: time(&format!("{arg}.at"), &f.at, rate)?,
                tracks,
            }
        }
        "lift" | "ripple_delete" => {
            let f: ClipsForm = form(&arg, op, v)?;
            What::Remove {
                ripple: op == "ripple_delete",
                clips: f.clips,
                linked: f.linked,
            }
        }
        "trim" => {
            let f: TrimForm = form(&arg, op, v)?;
            What::Trim {
                clip: f.clip,
                edge: match f.edge {
                    EdgeForm::Head => Edge::Head,
                    EdgeForm::Tail => Edge::Tail,
                },
                by: signed(&format!("{arg}.by"), &f.by, clip_rate(p, f.clip))?,
                ripple: f.ripple,
                linked: f.linked,
            }
        }
        "roll" | "slip" | "slide" => {
            let f: ByForm = form(&arg, op, v)?;
            let by = signed(&format!("{arg}.by"), &f.by, clip_rate(p, f.clip))?;
            let (clip, linked) = (f.clip, f.linked);
            match op {
                "roll" => What::Roll { clip, by, linked },
                "slip" => What::Slip { clip, by, linked },
                _ => What::Slide { clip, by, linked },
            }
        }
        _ => {
            let f: MoveForm = form(&arg, op, v)?;
            let rate = f.clips.first().and_then(|c| clip_rate(p, *c));
            What::Move {
                by: signed(&format!("{arg}.by"), &f.by, rate.or(one_rate(p)))?,
                clips: f.clips,
                to: f.to,
                linked: f.linked,
            }
        }
    };
    Ok(Asked { op, what })
}

impl Asked {
    /// The operation planned on `p`: core's list of edits and its clamp.
    /// Core's refusal, and a plan that would change nothing (the whole
    /// move clamped, a razor where no clip runs across `at`, a delta of
    /// 0), are wire edit `i`'s refusal by its own op: an agent that asked
    /// for a change nothing makes is told so, rather than given a step
    /// that does nothing (m5-plan amendment 3).
    pub(crate) fn plan(&self, i: usize, p: &Project) -> Result<Planned, EditError> {
        let err = |problem| EditError {
            index: i,
            op: self.op,
            problem,
        };
        let planned = match &self.what {
            What::Lay {
                overwrite,
                track,
                at,
                cut,
            } => {
                if *overwrite {
                    timeline::overwrite(p, *track, *at, cut)
                } else {
                    timeline::insert(p, *track, *at, cut)
                }
            }
            What::Razor { at, tracks } => timeline::razor(p, *at, tracks),
            What::Remove {
                ripple,
                clips,
                linked,
            } => {
                if *ripple {
                    timeline::ripple_delete(p, clips, *linked)
                } else {
                    timeline::lift(p, clips, *linked)
                }
            }
            What::Trim {
                clip,
                edge,
                by,
                ripple,
                linked,
            } => timeline::trim(p, *clip, *edge, *by, *ripple, *linked),
            What::Roll { clip, by, linked } => timeline::roll(p, *clip, *by, *linked),
            What::Slip { clip, by, linked } => timeline::slip(p, *clip, *by, *linked),
            What::Slide { clip, by, linked } => timeline::slide(p, *clip, *by, *linked),
            What::Move {
                clips,
                by,
                to,
                linked,
            } => timeline::move_clips(p, clips, *by, *to, *linked),
        }
        .map_err(err)?;
        if planned.edits.is_empty() {
            return Err(err(self.nothing(planned.clamped)));
        }
        Ok(planned)
    }

    /// How many of the ids the plan's edits add go first in the result:
    /// an insert's or overwrite's new clip and its linked sound, which
    /// `timeline::insert` and `overwrite` add last, after any clip they
    /// cut in two.
    pub(crate) fn lead(&self) -> usize {
        match &self.what {
            What::Lay { cut, .. } => 1 + usize::from(cut.audio.is_some()),
            _ => 0,
        }
    }

    /// Why a plan with no edits, whose clamp left out `clamped`, changes
    /// nothing.
    fn nothing(&self, clamped: Time) -> Problem {
        let clamp = |why: String| {
            Problem::new(
                Code::OutOfRange,
                format!(
                    "the whole of by ({}) was clamped: {why}, so nothing would change",
                    secs(clamped)
                ),
            )
        };
        let zero =
            |what: &str| Problem::new(Code::Invalid, format!("{what}: nothing would change"));
        match &self.what {
            What::Trim { clip, edge, .. } if clamped != Time::ZERO => clamp(format!(
                "clip {clip}'s {} is at its media's end or start, a neighbour, the sequence's \
                 start or a frame from its other edge",
                match edge {
                    Edge::Head => "head",
                    Edge::Tail => "tail",
                }
            )),
            What::Roll { clip, .. } if clamped != Time::ZERO => clamp(format!(
                "a clip at the cut after clip {clip} is a frame long or at its media's end or start"
            )),
            What::Slip { clip, .. } if clamped != Time::ZERO => clamp(format!(
                "clip {clip}'s source is at its media's start or end"
            )),
            What::Slide { clip, .. } if clamped != Time::ZERO => clamp(format!(
                "a neighbour of clip {clip} is a frame long or at its media's end or start, or \
                 the clip is at the sequence's start or end"
            )),
            What::Move { .. } if clamped != Time::ZERO => {
                clamp("the clips are at the sequence's start".into())
            }
            What::Razor { at, .. } => zero(&format!(
                "no clip on those tracks runs across {} (a gap, or a clip's edge, is there)",
                secs(*at)
            )),
            What::Remove { .. } => zero("it names no clip"),
            What::Move { .. } => zero("by is 0 and the clips stay on their tracks"),
            _ => zero("by is 0"),
        }
    }
}

/// `t` in seconds, as the refusals give a time.
fn secs(t: Time) -> String {
    format!("{:.3} s", t.to_secs_f64())
}

/// Wire edit `arg`, `op`, as its form `T`.
fn form<T: DeserializeOwned>(arg: &str, op: &str, v: Value) -> Result<T, ToolError> {
    serde_json::from_value(v).map_err(|e| {
        ToolError::new(codes::BAD_ARGUMENT, format!("doesn't read as {op}: {e}"))
            .at(arg)
            .next("project with part \"edits\" gives every op with an example")
    })
}

/// The rate of the project's one sequence, where an id names nothing to
/// take one from: core refuses the id, and frames still count.
fn one_rate(p: &Project) -> Option<FrameRate> {
    p.sequences().first().map(|s| s.rate)
}

/// The rate of `clip`'s sequence, or [`one_rate`].
fn clip_rate(p: &Project, clip: ClipId) -> Option<FrameRate> {
    p.track_of(clip).map(|(s, _)| s.rate).or(one_rate(p))
}

/// The time `v`, the argument `arg`, frames at `rate`: A1's forms, or
/// the file's `{"exact": …}`.
fn time(arg: &str, v: &Value, rate: Option<FrameRate>) -> Result<Time, ToolError> {
    let mut v = v.clone();
    if v.is_null() {
        return Err(ToolError::new(codes::BAD_ARGUMENT, "a time is needed here").at(arg));
    }
    wire_time(&mut v, arg, rate)?;
    serde_json::from_value(v).map_err(|e| {
        ToolError::new(codes::BAD_ARGUMENT, format!("doesn't read as a time: {e}")).at(arg)
    })
}

/// `by`, the argument `arg`: a time with an optional sign before it,
/// frames at `rate` (the sequence's), or `[num, den]` of seconds with a
/// signed `num`, or the file's `{"exact": …}`. Every other time an agent
/// gives is 0 or later, which [`super::look::time`] holds; a delta alone may be
/// negative, so its refusals say it is a signed time.
pub(crate) fn signed(arg: &str, v: &Value, rate: Option<FrameRate>) -> Result<Time, ToolError> {
    let bad = |why: String| {
        ToolError::new(codes::BAD_ARGUMENT, format!("by is a signed time: {why}"))
            .at(arg)
            .valid(BY_FORMS)
    };
    let t = match v {
        Value::String(s) => {
            let (minus, rest) = match s.trim().as_bytes().first() {
                Some(b'-') => (true, &s.trim()[1..]),
                Some(b'+') => (false, &s.trim()[1..]),
                _ => (false, s.trim()),
            };
            if rest.starts_with(['-', '+']) {
                return Err(bad(format!("{s:?} has two signs")));
            }
            let t =
                proj::at(arg, &TimeArg::Text(rest.to_owned()), rate).map_err(|e| bad(e.message))?;
            if minus { negative(t) } else { t }
        }
        Value::Array(a) => {
            let (Some(num), Some(den), 2) = (
                a.first().and_then(Value::as_i64),
                a.get(1).and_then(Value::as_i64),
                a.len(),
            ) else {
                return Err(bad("a pair is two integers, seconds as [num, den]".into()));
            };
            if den <= 0 {
                return Err(bad("the denominator must be 1 or more".into()));
            }
            Rational::new(num, den)
                .map(Time::seconds)
                .map_err(|e| bad(e.to_string()))?
        }
        Value::Object(_) => serde_json::from_value(v.clone())
            .map_err(|e| bad(format!("doesn't read as the file's time: {e}")))?,
        _ => return Err(bad("a bare number is refused".into())),
    };
    // The operations clamp a move by its size, `-by` for one to the left:
    // a time whose negation doesn't fit (a numerator of i64::MIN) would
    // skip the clamp, so it is refused here, as past any move.
    if Time::ZERO.checked_sub(t).is_err() {
        return Err(bad("is past any move a sequence holds".into()));
    }
    Ok(t)
}

/// `-t`: every time `look::time` gives is small enough to negate.
fn negative(t: Time) -> Time {
    Time::ZERO.checked_sub(t).unwrap_or(Time::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use spherecut_testkit::control::must_fail;

    use crate::ops::look;
    use crate::reference;

    /// A `by` whose negation doesn't fit is refused, never handed to the
    /// clamp, which would read its size as 0 (the M5.3 review's fifth
    /// finding). Control: one more than it reads.
    #[test]
    fn a_by_of_the_least_numerator_is_refused() {
        for v in [
            json!([i64::MIN, 1]),
            json!({"exact": format!("{}", i64::MIN)}),
        ] {
            let e = signed("edits[0].by", &v, None).unwrap_err();
            assert_eq!(e.code, codes::BAD_ARGUMENT, "{v}: {e:?}");
            assert!(e.message.contains("past any move"), "{v}: {e:?}");
        }
        must_fail(
            "a numerator of i64::MIN + 1, refused",
            signed("edits[0].by", &json!([i64::MIN + 1, 1]), None).is_err(),
        );
    }

    fn project() -> Project {
        reference::project(reference::media(std::path::Path::new("/m/a.mp4")), None)
            .unwrap()
            .0
    }

    /// `by` takes a sign before any of A1's forms, frames at the
    /// sequence's rate, and a pair or the file's form with a negative
    /// numerator; a bare number, two signs and a denominator of 0 are
    /// refused in words that say it is a signed time. Control: look's
    /// own time refuses the minus, which is why `by` has a form of its
    /// own.
    #[test]
    fn by_is_a_signed_time() {
        let r = Some(FrameRate::FPS_30);
        let s = |v: Value| signed("edits[0].by", &v, r).map(Time::to_secs_f64);
        assert_eq!(s(json!("-10f")).unwrap(), -10.0 / 30.0);
        assert_eq!(s(json!("+15f")).unwrap(), 0.5);
        assert_eq!(s(json!("0.5")).unwrap(), 0.5);
        assert_eq!(s(json!("-1:02.5")).unwrap(), -62.5);
        assert_eq!(s(json!([-1, 2])).unwrap(), -0.5);
        assert_eq!(s(json!({"exact": "-1/4"})).unwrap(), -0.25);
        for bad in [
            json!(-1),
            json!("--1"),
            json!("-+1"),
            json!([1, 0]),
            json!("x"),
        ] {
            let e = s(bad.clone()).unwrap_err();
            assert_eq!(e.code, codes::BAD_ARGUMENT, "{bad}");
            assert_eq!(e.argument.as_deref(), Some("edits[0].by"), "{bad}");
            assert!(e.message.starts_with("by is a signed time"), "{bad}: {e:?}");
        }
        must_fail(
            "look's time of \"-10f\"",
            look::time("t", &TimeArg::Text("-10f".into())),
        );
    }

    /// In a 30 fps sequence, a 25 fps file's clip: an insert's `at`
    /// counts the sequence's frames and its `source` the file's, and a
    /// trim's `by` on that clip the sequence's (the M5.3 review's fourth
    /// finding: every other fixture is 30 fps throughout, where reading
    /// either at the other's rate passes). Control: the same check of the
    /// times read at the other rates fails.
    #[test]
    fn frames_count_the_sequences_rate_for_at_and_by_and_the_files_for_source() {
        let mut p = project();
        let mut slow = reference::media(std::path::Path::new("/m/b.mp4"));
        slow.video.rate = FrameRate::FPS_25;
        p.apply(&[spherecut_core::project::Edit::AddMedia { media: slow }])
            .unwrap();
        let b = p
            .media()
            .iter()
            .find(|m| m.video.rate == FrameRate::FPS_25)
            .unwrap()
            .id;
        let a = read(
            0,
            "insert",
            json!({"op": "insert", "track": 3, "at": "30f", "media": b.0,
                   "source": {"start": "5f", "end": "30f"}}),
            &p,
        )
        .unwrap();
        let What::Lay { at, cut, .. } = &a.what else {
            panic!("{a:?}")
        };
        let secs = |t: Time| t.to_secs_f64();
        let read_at = (
            secs(*at),
            secs(cut.clip.source.start),
            secs(cut.clip.source.end),
        );
        let expected = |r: (f64, f64, f64)| {
            (r.0 - 1.0).abs() < 1e-12 && (r.1 - 0.2).abs() < 1e-12 && (r.2 - 1.2).abs() < 1e-12
        };
        assert!(expected(read_at), "{read_at:?}");
        must_fail(
            "at read at the file's rate and source at the sequence's",
            expected((30.0 / 25.0, 5.0 / 30.0, 1.0)),
        );
        let planned = a.plan(0, &p).unwrap();
        p.apply(&planned.edits).unwrap();
        let clip = p.clips().find(|c| c.media == b).map(|c| c.id).unwrap();
        let t = read(
            1,
            "trim",
            json!({"op": "trim", "clip": clip.0, "edge": "tail", "by": "-5f"}),
            &p,
        )
        .unwrap();
        let What::Trim { by, .. } = t.what else {
            panic!("{t:?}")
        };
        assert!((secs(by) + 5.0 / 30.0).abs() < 1e-12, "{}", secs(by));
        must_fail(
            "by read at the file's rate",
            (secs(by) + 5.0 / 25.0).abs() < 1e-12,
        );
    }

    /// A new clip without a view gets the view a new project starts
    /// with, its keys at the source's start; `at` counts the sequence's
    /// frames and `source` the media's.
    #[test]
    fn insert_reads_its_clip_and_gives_the_initial_view() {
        let p = project();
        let a = read(
            0,
            "insert",
            json!({"op": "insert", "track": 3, "at": "15f", "media": 1,
                   "source": {"start": "60f", "end": "3"}}),
            &p,
        )
        .unwrap();
        let What::Lay { at, cut, .. } = &a.what else {
            panic!("{a:?}")
        };
        assert_eq!(at.to_secs_f64(), 0.5);
        assert_eq!(cut.clip.source.start.to_secs_f64(), 2.0);
        assert_eq!(cut.clip.view, INITIAL_VIEW.anim(Time::from_secs(2)));
        assert_eq!(a.lead(), 1);
        // An unknown field is refused at the edit.
        let e = read(
            1,
            "insert",
            json!({"op": "insert", "track": 3, "at": "0", "media": 1,
                   "source": {"start": "0", "end": "1"}, "speed": 2}),
            &p,
        )
        .unwrap_err();
        assert_eq!(e.argument.as_deref(), Some("edits[1]"), "{e:?}");
    }

    /// A 29.97 fps file's six frames inserted at frame 4 of a 30 fps
    /// sequence: the source's length is made six frames of the
    /// sequence's, so the clip ends at frame 10 and every edge of the
    /// sequence stays on its grid (the M5.6 review's second finding);
    /// less than one of the sequence's frames before the file's end is
    /// refused at `source`. Control: the raw range's insert leaves edges
    /// off the grid.
    #[test]
    fn a_cut_at_another_rate_keeps_the_sequence_on_its_grid() {
        use spherecut_core::Rounding;

        let mut p = project();
        let mut ntsc = reference::media(std::path::Path::new("/m/ntsc.mp4"));
        ntsc.video.rate = FrameRate::FPS_29_97;
        ntsc.video.duration = FrameRate::FPS_29_97.frame_to_time(18).unwrap();
        p.apply(&[spherecut_core::project::Edit::AddMedia { media: ntsc }])
            .unwrap();
        let id = p.media().last().unwrap().id;
        let ask = |end: &str| {
            read(
                0,
                "insert",
                json!({"op": "insert", "track": 3, "at": "4f", "media": id.0,
                       "source": {"start": "0f", "end": end}}),
                &p,
            )
        };
        let a = ask("6f").unwrap();
        let What::Lay { cut, .. } = &a.what else {
            panic!("{a:?}")
        };
        let rate = FrameRate::FPS_30;
        assert_eq!(cut.clip.source.end, rate.frame_to_time(6).unwrap());
        let on_grid = |q: &Project| -> Result<(), String> {
            for c in q.clips() {
                let end = c.at.checked_add(c.duration()).unwrap();
                for t in [c.at, end] {
                    let n = rate.time_to_frame(t, Rounding::Nearest).unwrap();
                    if rate.frame_to_time(n).unwrap() != t {
                        return Err(format!("clip {} has an edge off the grid at {t:?}", c.id));
                    }
                }
            }
            Ok(())
        };
        let mut q = p.clone();
        q.apply(&a.plan(0, &p).unwrap().edits).unwrap();
        on_grid(&q).unwrap();
        let mut raw = cut.clone();
        raw.clip.source.end = FrameRate::FPS_29_97.frame_to_time(6).unwrap();
        let mut r = p.clone();
        r.apply(
            &timeline::insert(&p, TrackId(3), rate.frame_to_time(4).unwrap(), &raw)
                .unwrap()
                .edits,
        )
        .unwrap();
        must_fail("the raw range's insert", on_grid(&r));
        // From the file's last frame less a sliver: refused at source.
        let e = read(
            0,
            "insert",
            json!({"op": "insert", "track": 3, "at": "4f", "media": id.0,
                   "source": {"start": {"exact": "17718/30000"}, "end": "18f"}}),
            &p,
        )
        .unwrap_err();
        assert_eq!(e.argument.as_deref(), Some("edits[0].source"), "{e:?}");
    }
}
