//! Agents cut a timeline (m5-plan 8, M5.3): each of the timeline's
//! operations through `edit` is the list `core::project::timeline` plans
//! for it, one undo step that `undo` takes back, with its clamp and the
//! ids it made; refusals name `edits[i]` and save nothing; `dry_run` and
//! `if_revision` hold as for the other ops; and `project`'s part
//! `sequence` lists the tracks and clips, a page at a time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::limits::{
    EDITS_PER_CALL, PROJECT_EDITS_PER_CALL, SEQUENCE_CLIPS, SUMMARY_CLIPS, VIEW_CHARS,
};
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::tools::Spherecut;
use spherecut_agent::{Roots, ToolError, reference};
use spherecut_core::project::folder::ProjectFolder;
use spherecut_core::project::timeline::{self, Cut, Edge, Planned};
use spherecut_core::project::{
    Clip, ClipAudio, ClipId, Edit, INITIAL_VIEW, MediaId, Origin, Problem, Project, Range, Track,
    TrackId, TrackKind, file,
};
use spherecut_core::{Rational, Time};
use spherecut_testkit::control::must_fail;

/// The test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("cut-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }

    fn tools(&self) -> Spherecut {
        Spherecut::new(Roots::new(std::slice::from_ref(&self.0), Some(&self.0)).unwrap())
    }

    /// `name`, the reference's project of `a.mp4` (10 s at 30 fps, not
    /// on disk: no op here opens a media file) cut into a timeline, as
    /// the user made it in one step:
    ///
    /// - V1 (track 3): clip 4 of a.mp4 from 0 to 4 s at 0; clip 15 of
    ///   b.mp4 (media 12, 10 s) from 0 to 3 s at 4 s; a gap from 7 s to
    ///   8 s; clip 19 of a.mp4 from 6 to 9 s at 8 s.
    /// - A1 (track 13): clip 23, clip 4's linked sound.
    /// - V2 (track 14): empty.
    fn timeline(&self, name: &str) -> PathBuf {
        let (mut project, mut history) =
            reference::project(reference::media(&self.path("a.mp4")), None).unwrap();
        let sequence = project.the_sequence().id;
        let track = |kind| Track {
            id: TrackId::NEW,
            kind,
            name: String::new(),
            muted: false,
            locked: false,
            clips: Vec::new(),
        };
        let made = vec![
            Edit::AddMedia {
                media: reference::media(&self.path("b.mp4")),
            },
            Edit::AddTrack {
                sequence,
                track: track(TrackKind::Audio),
                index: None,
            },
            Edit::AddTrack {
                sequence,
                track: track(TrackKind::Video),
                index: None,
            },
            Edit::SetClip {
                clip: CLIP_A,
                at: None,
                start: None,
                end: Some(s(4)),
                track: None,
                // Its sound is A1's clip's, as an insert lays it.
                audio: Some(ClipAudio::OFF),
            },
            Edit::AddClip {
                track: V1,
                clip: cut(MEDIA_B, 4, 0, 3).clip,
            },
            Edit::AddClip {
                track: V1,
                clip: cut(MEDIA_A, 8, 6, 9).clip,
            },
            Edit::AddClip {
                track: A1,
                clip: Clip {
                    link: Some(CLIP_A),
                    ..cut(MEDIA_A, 0, 0, 4).clip
                },
            },
        ];
        history
            .record(&mut project, "Set up", Origin::User, &made)
            .unwrap();
        let s = project.the_sequence();
        let ids: Vec<(u64, Vec<u64>)> = s
            .tracks
            .iter()
            .map(|t| (t.id.0, t.clips.iter().map(|c| c.id.0).collect()))
            .collect();
        assert_eq!(
            ids,
            [(3, vec![4, 15, 19]), (13, vec![23]), (14, vec![])],
            "the fixture's ids"
        );
        let folder = ProjectFolder::open(&self.0).unwrap();
        folder.create(OsStr::new(name), &project, &history).unwrap();
        self.path(name)
    }
}

const MEDIA_A: MediaId = MediaId(1);
const MEDIA_B: MediaId = MediaId(12);
const V1: TrackId = TrackId(3);
const A1: TrackId = TrackId(13);
const V2: TrackId = TrackId(14);
const CLIP_A: ClipId = ClipId(4);
const CLIP_B: ClipId = ClipId(15);
const CLIP_C: ClipId = ClipId(19);
const SOUND: ClipId = ClipId(23);

/// `n` seconds.
fn s(n: i64) -> Time {
    Time::from_secs(n)
}

/// `n` frames at 30 fps.
fn f(n: i64) -> Time {
    Time::seconds(Rational::new(n, 30).unwrap())
}

/// A cut of `media` from `start` to `end` s at `at` s, with the view a
/// new clip gets, as an insert without a view makes it.
fn cut(media: MediaId, at: i64, start: i64, end: i64) -> Cut {
    Cut {
        clip: Clip {
            id: ClipId::NEW,
            media,
            source: Range {
                start: s(start),
                end: s(end),
            },
            at: s(at),
            markers: Vec::new(),
            view: INITIAL_VIEW.anim(s(start)),
            link: None,
            audio: ClipAudio::ON,
        },
        audio: None,
    }
}

fn call(tools: &Spherecut, tool: &str, args: Value) -> Result<Value, ToolError> {
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    tools.call(tool, args, &cx).map(|o| o.result)
}

fn ok(tools: &Spherecut, tool: &str, args: Value) -> Value {
    call(tools, tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e:?}"))
}

fn load(p: &Path) -> Project {
    file::load(p).unwrap()
}

fn edit(p: &Path, edits: Value) -> Value {
    json!({"file": p, "edits": edits})
}

/// How many of the project's steps are done (not undone).
fn steps(tools: &Spherecut, p: &Path) -> u64 {
    let h = ok(tools, "project", json!({"file": p, "part": "history"}));
    h["done"].as_u64().unwrap()
}

/// `p` with `planned`'s edits applied, as core's own plan of the
/// operation gives it.
fn applied(p: &Project, planned: Result<Planned, Problem>) -> Project {
    let planned = planned.unwrap();
    let mut p = p.clone();
    p.apply(&planned.edits).unwrap();
    p
}

/// One operation through `edit`: the wire edit, its default label, and
/// core's plan of the same operation on the project as it was.
struct Case {
    wire: Value,
    label: &'static str,
    core: fn(&Project) -> Result<Planned, Problem>,
}

/// Each operation applies as core plans it, is one undo step named for
/// it, and `undo` gives back the project as it was. Control: each
/// changed the project, so the undo's check isn't vacuous.
#[test]
fn each_operation_is_cores_plan_as_one_step_that_undo_takes_back() {
    let dir = TempDir::new("each");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    let cases = [
        Case {
            wire: json!({"op": "insert", "track": 3, "at": "2", "media": 12,
                         "source": {"start": "5", "end": "6"}, "audio": 13}),
            label: "Insert",
            core: |p| {
                let mut c = cut(MEDIA_B, 0, 5, 6);
                c.audio = Some(A1);
                timeline::insert(p, V1, s(2), &c)
            },
        },
        Case {
            wire: json!({"op": "overwrite", "track": 3, "at": "1", "media": 12,
                         "source": {"start": "0", "end": "1"}}),
            label: "Overwrite",
            core: |p| timeline::overwrite(p, V1, s(1), &cut(MEDIA_B, 0, 0, 1)),
        },
        Case {
            wire: json!({"op": "razor", "at": "1"}),
            label: "Razor",
            core: |p| timeline::razor(p, s(1), &[V1, A1, V2]),
        },
        Case {
            wire: json!({"op": "razor", "at": "30f", "tracks": [3]}),
            label: "Razor",
            core: |p| timeline::razor(p, s(1), &[V1]),
        },
        Case {
            wire: json!({"op": "lift", "clips": [4]}),
            label: "Lift",
            core: |p| timeline::lift(p, &[CLIP_A], true),
        },
        Case {
            wire: json!({"op": "lift", "clips": [4], "linked": false}),
            label: "Lift",
            core: |p| timeline::lift(p, &[CLIP_A], false),
        },
        Case {
            wire: json!({"op": "ripple_delete", "clips": [15]}),
            label: "Ripple delete",
            core: |p| timeline::ripple_delete(p, &[CLIP_B], true),
        },
        Case {
            wire: json!({"op": "ripple_delete", "clips": [4]}),
            label: "Ripple delete",
            core: |p| timeline::ripple_delete(p, &[CLIP_A], true),
        },
        Case {
            wire: json!({"op": "trim", "clip": 4, "edge": "head", "by": "10f"}),
            label: "Trim",
            core: |p| timeline::trim(p, CLIP_A, Edge::Head, f(10), false, true),
        },
        Case {
            wire: json!({"op": "trim", "clip": 15, "edge": "tail", "by": "-1", "ripple": true}),
            label: "Trim",
            core: |p| timeline::trim(p, CLIP_B, Edge::Tail, s(-1), true, true),
        },
        Case {
            wire: json!({"op": "roll", "clip": 4, "by": "10f"}),
            label: "Roll",
            core: |p| timeline::roll(p, CLIP_A, f(10), true),
        },
        Case {
            wire: json!({"op": "slip", "clip": 15, "by": "1"}),
            label: "Slip",
            core: |p| timeline::slip(p, CLIP_B, s(1), true),
        },
        Case {
            wire: json!({"op": "slide", "clip": 15, "by": "-10f"}),
            label: "Slide",
            core: |p| timeline::slide(p, CLIP_B, f(-10), true),
        },
        Case {
            wire: json!({"op": "move_clips", "clips": [19], "by": "-2"}),
            label: "Move clips",
            core: |p| timeline::move_clips(p, &[CLIP_C], s(-2), None, true),
        },
        Case {
            wire: json!({"op": "move_clips", "clips": [19], "by": "0", "to": 14}),
            label: "Move clips",
            core: |p| timeline::move_clips(p, &[CLIP_C], Time::ZERO, Some(V2), true),
        },
    ];
    for case in &cases {
        let op = &case.wire["op"];
        let before = load(&p);
        let (n, revision) = (steps(&tools, &p), before.revision());
        let r = ok(&tools, "edit", edit(&p, json!([case.wire])));
        let after = load(&p);
        let want = applied(&before, (case.core)(&before));
        assert!(after.same_content(&want), "{op}: not core's plan: {r}");
        assert_eq!(r["label"], case.label, "{op}: {r}");
        assert_eq!(r["revision"], revision + 1, "{op}: {r}");
        assert_eq!(steps(&tools, &p), n + 1, "{op}: one step");
        assert_eq!(r["undo"]["agent_may"], true, "{op}: {r}");
        must_fail(
            &format!("{op} changed nothing"),
            after.same_content(&before),
        );
        let u = ok(&tools, "undo", json!({"file": p}));
        assert_eq!(u["undone"], case.label, "{op}: {u}");
        assert!(
            load(&p).same_content(&before),
            "{op}: undo didn't give back what was there"
        );
    }
}

/// A J cut and an L cut (M5.9): with clip 4 and its sound cut at 2 s, a
/// `roll` of the sound's clip with `linked: false` moves the sound's cut
/// alone: 10 frames back is a J cut (the next clip's sound comes in under
/// clip 4's picture), 10 frames on an L cut; each is core's roll of the
/// audio clip alone, one step labelled "Roll" that `undo` takes back, the
/// picture's cut staying at 2 s and each pair in sync. Control: the same
/// roll linked moves the picture's cut too.
#[test]
fn a_roll_of_the_sound_alone_is_a_j_or_an_l_cut() {
    let dir = TempDir::new("split");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    ok(
        &tools,
        "edit",
        edit(&p, json!([{"op": "razor", "at": "2", "tracks": [3, 13]}])),
    );
    let cuts = |p: &Project| -> (Time, Time) {
        let end = |t: TrackId| p.track(t).unwrap().1.clips[0].end();
        (end(V1), end(A1))
    };
    let in_sync = |p: &Project| {
        let d = |c: &Clip| c.at.checked_sub(c.source.start).unwrap();
        p.the_sequence()
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter_map(|c| Some(d(c) == d(p.clip(c.link?)?)))
            .all(|same| same)
    };
    let before = load(&p);
    assert_eq!(cuts(&before), (s(2), s(2)));
    for (by, d, sound) in [("-10f", f(-10), f(50)), ("10f", f(10), f(70))] {
        let n = steps(&tools, &p);
        let r = ok(
            &tools,
            "edit",
            edit(
                &p,
                json!([{"op": "roll", "clip": 23, "by": by, "linked": false}]),
            ),
        );
        let after = load(&p);
        let want = applied(&before, timeline::roll(&before, SOUND, d, false));
        assert!(after.same_content(&want), "{by}: not core's plan: {r}");
        assert_eq!(cuts(&after), (s(2), sound), "{by}");
        assert!(in_sync(&after), "{by}: a pair out of sync");
        assert_eq!(r["label"], "Roll", "{r}");
        assert_eq!(steps(&tools, &p), n + 1, "{by}: one step");
        let linked = applied(&before, timeline::roll(&before, SOUND, d, true));
        must_fail("the linked roll", cuts(&linked).0 == s(2));
        let u = ok(&tools, "undo", json!({"file": p}));
        assert_eq!(u["undone"], "Roll", "{u}");
        assert!(load(&p).same_content(&before), "{by}: undo");
    }
}

/// The sequence's own markers and saved range through `edit` (M5.9,
/// D130), in the sequence's time: a dry run of add_sequence_marker gives
/// its id and saves nothing; applied it is one step, its id in the
/// answer, that `undo` takes back; set_marker, rename and remove_marker
/// take it by id; set_range saves In and Out, `{}` clearing them; an In
/// after the Out, a marker before the start and a sequence that isn't
/// there are refused at `edits[i]`, saving nothing. `project`'s part
/// sequence lists the markers and the range, a null for an end not set.
/// Control: the clip's marker 9 of the reference isn't in the sequence's
/// list (none is here), and the list is empty before the add.
#[test]
fn sequence_markers_and_the_saved_range_through_edit() {
    let dir = TempDir::new("marks");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    let sequence = load(&p).the_sequence().id.0;
    let part = |tools: &Spherecut| ok(tools, "project", json!({"file": p, "part": "sequence"}));
    let listed = part(&tools);
    assert_eq!(listed["markers"], json!([]), "{listed}");
    assert_eq!(listed["range"], json!({"start": null, "end": null}));
    let add = json!([{"op": "add_sequence_marker", "sequence": sequence,
                      "marker": {"at": "60f", "name": "the drop"}}]);
    let bytes = std::fs::read(&p).unwrap();
    let mut args = edit(&p, add.clone());
    args["dry_run"] = json!(true);
    let r = ok(&tools, "edit", args);
    assert_eq!(r["ids"][0]["ids"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(std::fs::read(&p).unwrap(), bytes, "a dry run saved");

    let before = load(&p);
    let n = steps(&tools, &p);
    let r = ok(&tools, "edit", edit(&p, add.clone()));
    assert_eq!(r["label"], "Add sequence marker", "{r}");
    assert_eq!(steps(&tools, &p), n + 1);
    let after = load(&p);
    let markers = &after.the_sequence().markers;
    assert_eq!(markers.len(), 1);
    assert_eq!(
        (markers[0].at, markers[0].name.as_str()),
        (s(2), "the drop")
    );
    let id = markers[0].id.0;
    assert_eq!(r["ids"][0]["ids"][0], id, "{r}");
    let u = ok(&tools, "undo", json!({"file": p}));
    assert_eq!(u["undone"], "Add sequence marker", "{u}");
    assert!(load(&p).same_content(&before));
    let r = ok(&tools, "edit", edit(&p, add));
    let id = r["ids"][0]["ids"][0].as_u64().unwrap();

    // By id, as a clip's marker is taken.
    ok(
        &tools,
        "edit",
        edit(&p, json!([{"op": "set_marker", "marker": id, "at": "3"}])),
    );
    ok(
        &tools,
        "edit",
        edit(&p, json!([{"op": "rename", "id": id, "name": "landing"}])),
    );
    let m = load(&p).the_sequence().markers[0].clone();
    assert_eq!((m.at, m.name.as_str()), (s(3), "landing"));

    // The saved range.
    ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "set_range", "sequence": sequence, "range": {"start": "1", "end": "90f"}}]),
        ),
    );
    let saved = load(&p).the_sequence().range;
    assert_eq!((saved.start, saved.end), (Some(s(1)), Some(s(3))));
    let listed = part(&tools);
    assert_eq!(listed["markers"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["markers"][0]["id"], id);
    assert_eq!(listed["markers"][0]["name"], "landing");
    assert_eq!(listed["marker_count"], 1);
    assert_eq!(listed["range"]["start"]["exact"], "1", "{listed}");
    assert_eq!(listed["range"]["end"]["exact"], "3", "{listed}");

    // Refusals, saving nothing.
    let bytes = std::fs::read(&p).unwrap();
    for (edits, at) in [
        (
            json!([{"op": "set_range", "sequence": sequence, "range": {"start": "3", "end": "1"}}]),
            "edits[0]",
        ),
        (
            json!([{"op": "add_sequence_marker", "sequence": sequence, "marker": {"at": "1"}},
                   {"op": "set_marker", "marker": id, "at": {"exact": "-1"}}]),
            "edits[1]",
        ),
        (
            json!([{"op": "add_sequence_marker", "sequence": 99, "marker": {"at": "1"}}]),
            "edits[0]",
        ),
    ] {
        let e = call(&tools, "edit", edit(&p, edits.clone())).unwrap_err();
        assert_eq!(e.argument.as_deref(), Some(at), "{edits}: {e:?}");
        assert_eq!(std::fs::read(&p).unwrap(), bytes, "{edits}: saved");
    }

    // Cleared, and the marker removed.
    ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "set_range", "sequence": sequence, "range": {}},
                   {"op": "remove_marker", "marker": id}]),
        ),
    );
    let done = load(&p);
    assert!(done.the_sequence().range.is_empty());
    must_fail(
        "a marker left on the sequence",
        !done.the_sequence().markers.is_empty(),
    );
    let listed = part(&tools);
    assert_eq!(listed["range"], json!({"start": null, "end": null}));
}

/// The ids each wire edit made: an insert's clip first, then its linked
/// sound, then the second halves of the clips it cut; a razor's second
/// halves; none for an operation that adds nothing. An operation is
/// planned against what the call's earlier edits leave: a razor cuts the
/// clip an add_clip of the same call laid. Control: in core's own order
/// the insert's clip isn't first.
#[test]
fn an_operation_names_the_ids_it_made_and_sees_the_calls_earlier_edits() {
    let dir = TempDir::new("ids");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    let r = ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([
                {"op": "set_trim", "clip": 19, "end": "8.5"},
                {"op": "insert", "track": 3, "at": "2", "media": 12,
                 "source": {"start": "5", "end": "6"}, "audio": 13},
            ]),
        ),
    );
    assert_eq!(r["label"], "2 edits", "{r}");
    assert_eq!(r["ids"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["ids"][0]["edit"], 1, "{r}");
    let ids: Vec<u64> = r["ids"][0]["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(ids.len(), 4, "the clip, its sound and two halves: {r}");
    let project = load(&p);
    let (_, track) = project.track_of(ClipId(ids[0])).unwrap();
    let clip = project.clip(ClipId(ids[0])).unwrap();
    assert_eq!(
        (track.id, clip.at, clip.media, clip.link),
        (V1, s(2), MEDIA_B, Some(ClipId(ids[1]))),
        "{r}"
    );
    let (_, track) = project.track_of(ClipId(ids[1])).unwrap();
    assert_eq!(track.id, A1, "{r}");
    for half in &ids[2..] {
        assert_eq!(project.clip(ClipId(*half)).unwrap().at, s(3), "{r}");
    }
    // Control: core's own order lays the clip after the halves.
    let planned = {
        let before = {
            let u = ok(&tools, "undo", json!({"file": p}));
            assert_eq!(u["undone"], "2 edits");
            load(&p)
        };
        let mut c = cut(MEDIA_B, 0, 5, 6);
        c.audio = Some(A1);
        let mut trimmed = before.clone();
        trimmed
            .apply(&[Edit::SetTrim {
                clip: CLIP_C,
                start: None,
                end: Some(Time::seconds(Rational::new(17, 2).unwrap())),
            }])
            .unwrap();
        timeline::insert(&trimmed, V1, s(2), &c).unwrap()
    };
    let first_added = planned.edits.iter().find_map(|e| match e {
        Edit::AddClip { track, clip } => Some((*track, clip.media)),
        _ => None,
    });
    must_fail(
        "core's first added clip taken for the insert's",
        first_added == Some((V1, MEDIA_B)),
    );

    // A razor's second halves, one a track it cut, the linked pair's
    // linked.
    let r = ok(
        &tools,
        "edit",
        edit(&p, json!([{"op": "razor", "at": "1"}])),
    );
    let halves: Vec<u64> = r["ids"][0]["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    assert_eq!(halves.len(), 2, "{r}");
    let project = load(&p);
    let (a, b) = (
        project.clip(ClipId(halves[0])).unwrap(),
        project.clip(ClipId(halves[1])).unwrap(),
    );
    assert_eq!((a.at, b.at), (s(1), s(1)), "{r}");
    assert_eq!(a.link, Some(b.id), "{r}");
    // The halves keep clip 4's keys and markers by design (D121): no
    // outside_trim warning for marker 9 at 3 s, past clip 4's new end.
    assert!(
        r.get("warnings")
            .is_none_or(|w| w.as_array().is_some_and(Vec::is_empty)),
        "{r}"
    );
    ok(&tools, "undo", json!({"file": p}));

    // A trim adds nothing: no ids. A razor sees the clip an add_clip of
    // the same call laid on V2.
    let r = ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([
                {"op": "trim", "clip": 4, "edge": "tail", "by": "-5f"},
                {"op": "add_clip", "track": 14, "clip": {"media": 1,
                 "source": {"start": "0", "end": "2"}, "at": "20", "markers": [],
                 "view": {"mode": "level",
                          "orientation": [{"at": "0", "value": {"view": {"ypr_deg": [0, 0, 0]}}}],
                          "fov": [{"at": "0", "value": 100}],
                          "projection": [{"at": "0", "value": "rectilinear"}]}}},
                {"op": "razor", "at": "21", "tracks": [14]},
            ]),
        ),
    );
    let entries: Vec<u64> = r["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["edit"].as_u64().unwrap())
        .collect();
    assert_eq!(entries, [1, 2], "{r}");
    let laid = r["ids"][0]["ids"][0].as_u64().unwrap();
    let half = r["ids"][1]["ids"][0].as_u64().unwrap();
    let project = load(&p);
    assert_eq!(project.clip(ClipId(laid)).unwrap().end(), s(21), "{r}");
    assert_eq!(project.clip(ClipId(half)).unwrap().at, s(21), "{r}");
}

/// A trim past its media's end stops there and says by how much, with
/// its wire index; one that would change nothing at all is refused, as
/// is a razor over a gap. Control: the trim's clamp, asked within reach,
/// leaves nothing out.
#[test]
fn a_clamp_is_reported_and_a_plan_of_nothing_is_refused() {
    let dir = TempDir::new("clamp");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    // Clip 19 shows a.mp4 from 6 to 9 s of its 10: 2 s asked, 1 s left
    // out.
    let r = ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([
                {"op": "set_trim", "clip": 4, "end": "3"},
                {"op": "trim", "clip": 19, "edge": "tail", "by": "2"},
            ]),
        ),
    );
    assert_eq!(r["clamped"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(r["clamped"][0]["edit"], 1, "{r}");
    assert_eq!(r["clamped"][0]["by"]["exact"], "1", "{r}");
    assert_eq!(load(&p).clip(CLIP_C).unwrap().source.end, s(10));
    ok(&tools, "undo", json!({"file": p}));
    // A backward trim's clamp keeps its sign: clip 19's head stops at
    // clip 15's end, a second back.
    let r = ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "trim", "clip": 19, "edge": "head", "by": "-7"}]),
        ),
    );
    assert_eq!(r["clamped"][0]["by"]["exact"], "-6", "{r}");
    ok(&tools, "undo", json!({"file": p}));
    // Control: within reach, nothing is clamped.
    let r = ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "trim", "clip": 19, "edge": "tail", "by": "1"}]),
        ),
    );
    must_fail("a trim within reach clamped", r.get("clamped").is_some());
    ok(&tools, "undo", json!({"file": p}));

    // Changes nothing: refused at its index, nothing saved.
    let bytes = std::fs::read(&p).unwrap();
    for (bad, words) in [
        (
            json!({"op": "slip", "clip": 4, "by": "-1"}),
            "slip refused, out_of_range: the whole of by (-1.000 s) was clamped",
        ),
        (
            json!({"op": "razor", "at": "7.5"}),
            "razor refused, invalid: no clip on those tracks runs across 7.500 s",
        ),
        (
            json!({"op": "trim", "clip": 4, "edge": "tail", "by": "0"}),
            "trim refused, invalid: by is 0",
        ),
        (
            json!({"op": "ripple_delete", "clips": [4], "linked": false}),
            "ripple_delete refused, exists: clip 23 sits in the gap",
        ),
        (
            json!({"op": "roll", "clip": 99, "by": "1f"}),
            "roll refused, not_found: there is no clip 99",
        ),
    ] {
        let args = edit(&p, json!([{"op": "set_trim", "clip": 4, "end": "3"}, bad]));
        let e = call(&tools, "edit", args).unwrap_err();
        assert_eq!(e.code, codes::BAD_EDIT, "{bad}: {e:?}");
        assert_eq!(e.argument.as_deref(), Some("edits[1]"), "{bad}");
        assert!(e.message.starts_with(words), "{bad}: {}", e.message);
        assert_eq!(std::fs::read(&p).unwrap(), bytes, "{bad} saved something");
    }
    // Control: the call without the refused edit saves.
    ok(
        &tools,
        "edit",
        edit(&p, json!([{"op": "set_trim", "clip": 4, "end": "3"}])),
    );
    must_fail(
        "the call without the refused edit left the file as it was",
        std::fs::read(&p).unwrap() == bytes,
    );

    // After an operation that made several of core's edits, a refusal
    // still names its own wire index, never a count of core's edits.
    let bytes = std::fs::read(&p).unwrap();
    let args = edit(
        &p,
        json!([
            {"op": "insert", "track": 3, "at": "2", "media": 12,
             "source": {"start": "5", "end": "6"}, "audio": 13},
            {"op": "set_trim", "clip": 19, "end": "8.5"},
            {"op": "roll", "clip": 99, "by": "1f"},
        ]),
    );
    let e = call(&tools, "edit", args).unwrap_err();
    assert_eq!(e.code, codes::BAD_EDIT, "{e:?}");
    assert_eq!(e.argument.as_deref(), Some("edits[2]"), "{e:?}");
    assert!(
        e.message.starts_with("roll refused, not_found"),
        "{}",
        e.message
    );
    assert_eq!(std::fs::read(&p).unwrap(), bytes, "the refused call saved");
    // Control: the insert is more than one of core's edits, so a core
    // index would differ from the wire's.
    let mut c = cut(MEDIA_B, 0, 5, 6);
    c.audio = Some(A1);
    let made = timeline::insert(&load(&p), V1, s(2), &c)
        .unwrap()
        .edits
        .len();
    must_fail("the insert is one core edit", made <= 1);
}

/// `by` is a signed time, refused in words that say so; a form that
/// doesn't read is refused at the edit; `dry_run` gives the ids and
/// clamps and saves nothing; `if_revision` refuses a stale call.
#[test]
fn by_dry_run_and_if_revision_hold_for_the_operations() {
    let dir = TempDir::new("forms");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    let bytes = std::fs::read(&p).unwrap();
    let e = call(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "trim", "clip": 4, "edge": "tail", "by": -10}]),
        ),
    )
    .unwrap_err();
    assert_eq!(e.code, codes::BAD_ARGUMENT, "{e:?}");
    assert_eq!(e.argument.as_deref(), Some("edits[0].by"), "{e:?}");
    assert!(e.message.starts_with("by is a signed time"), "{e:?}");
    let e = call(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "trim", "clip": 4, "edge": "middle", "by": "1f"}]),
        ),
    )
    .unwrap_err();
    assert_eq!(
        (e.code, e.argument.as_deref()),
        (codes::BAD_ARGUMENT, Some("edits[0]")),
        "{e:?}"
    );
    assert!(e.message.starts_with("doesn't read as trim"), "{e:?}");
    let e = call(
        &tools,
        "edit",
        edit(&p, json!([{"op": "razor", "at": "-1"}])),
    )
    .unwrap_err();
    assert_eq!(e.argument.as_deref(), Some("edits[0].at"), "{e:?}");

    let mut args = edit(
        &p,
        json!([{"op": "razor", "at": "1"}, {"op": "trim", "clip": 19, "edge": "tail", "by": "2"}]),
    );
    args["dry_run"] = json!(true);
    let r = ok(&tools, "edit", args);
    assert_eq!(r["dry_run"], true, "{r}");
    assert_eq!(r["ids"][0]["ids"].as_array().unwrap().len(), 2, "{r}");
    assert_eq!(r["clamped"][0]["edit"], 1, "{r}");
    assert_eq!(std::fs::read(&p).unwrap(), bytes, "a dry run saved");

    let revision = load(&p).revision();
    let mut args = edit(&p, json!([{"op": "razor", "at": "1"}]));
    args["if_revision"] = json!(revision + 1);
    let e = call(&tools, "edit", args.clone()).unwrap_err();
    assert_eq!(e.code, codes::STALE_REVISION, "{e:?}");
    assert_eq!(std::fs::read(&p).unwrap(), bytes);
    args["if_revision"] = json!(revision);
    ok(&tools, "edit", args);
}

/// Part `sequence` lists each track (its id, kind, label, name, muted,
/// locked) with its clips (id, media, at, end, source, link), `from` and
/// `to` narrow it to the clips that start between them, and the summary
/// gives each clip's track.
#[test]
fn the_sequence_part_lists_what_was_built() {
    let dir = TempDir::new("part");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "set_track", "track": 3, "name": "Main"},
                   {"op": "set_track", "track": 13, "muted": true}]),
        ),
    );
    let q = ok(&tools, "project", json!({"file": p, "part": "sequence"}));
    assert_eq!(q["clip_count"], 4, "{q}");
    assert_eq!(q["end"]["exact"], "11", "{q}");
    assert_eq!(q["more"], false, "{q}");
    let tracks: Vec<(u64, &str, &str, &str, bool)> = q["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["id"].as_u64().unwrap(),
                t["kind"].as_str().unwrap(),
                t["label"].as_str().unwrap(),
                t["name"].as_str().unwrap(),
                t["muted"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        tracks,
        [
            (3, "video", "Main", "Main", false),
            (13, "audio", "A1", "", true),
            (14, "video", "V2", "", false),
        ]
    );
    let v1 = &q["tracks"][0]["clips"];
    let c = &v1[1];
    assert_eq!(c["id"], 15, "{q}");
    assert_eq!(c["media"], 12, "{q}");
    assert_eq!(
        (&c["at"]["exact"], &c["end"]["exact"]),
        (&json!("4"), &json!("7"))
    );
    assert_eq!(
        (&c["source"]["start"]["exact"], &c["source"]["end"]["exact"]),
        (&json!("0"), &json!("3"))
    );
    assert_eq!(v1[0]["link"], SOUND.0, "{q}");
    assert_eq!(q["tracks"][1]["clips"][0]["link"], 4, "{q}");
    assert_eq!(c["link"], Value::Null, "{q}");
    // A picture whose own sound is off says so; one whose sound is on,
    // and an audio clip, don't (the M5.9 review's first finding).
    assert_eq!(v1[0]["audio"], json!({"enabled": false}), "{q}");
    assert_eq!(c["audio"], Value::Null, "{q}");
    assert_eq!(q["tracks"][1]["clips"][0]["audio"], Value::Null, "{q}");
    // set_clip's audio turns it on, one step; unlinked, it stays on,
    // and an audio clip's can't be off.
    let n = steps(&tools, &p);
    ok(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "set_clip", "clip": 4, "audio": {"enabled": true}},
                   {"op": "set_link", "clip": 4, "link": null}]),
        ),
    );
    assert_eq!(steps(&tools, &p), n + 1);
    let on = load(&p);
    assert!(on.clip(CLIP_A).unwrap().audio.is_on());
    let heard: Vec<ClipId> = spherecut_core::project::plan::heard(on.the_sequence())
        .map(|c| c.id)
        .collect();
    // A1 is muted above.
    assert_eq!(heard, [CLIP_A, CLIP_B, CLIP_C]);
    let q = ok(&tools, "project", json!({"file": p, "part": "sequence"}));
    assert_eq!(q["tracks"][0]["clips"][0]["audio"], Value::Null, "{q}");
    let e = call(
        &tools,
        "edit",
        edit(
            &p,
            json!([{"op": "set_clip", "clip": 23, "audio": {"enabled": false}}]),
        ),
    )
    .unwrap_err();
    assert!(e.message.contains("has its own sound off"), "{e:?}");
    assert_eq!(steps(&tools, &p), n + 1, "the refusal saved nothing");
    ok(&tools, "undo", json!({"file": p}));

    // From 4 s to 8 s (frames at the sequence's rate): the clips that
    // start there, 15 and 19, and not clip 4 or its sound.
    let q = ok(
        &tools,
        "project",
        json!({"file": p, "part": "sequence", "from": "120f", "to": "8"}),
    );
    let listed: Vec<u64> = q["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|t| t["clips"].as_array().unwrap().clone())
        .map(|c| c["id"].as_u64().unwrap())
        .collect();
    assert_eq!(listed, [15, 19], "{q}");
    assert_eq!(q["clip_count"], 4, "{q}");

    let summary = ok(&tools, "project", json!({"file": p}));
    let by_track: Vec<(u64, u64)> = summary["clips"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| (c["id"].as_u64().unwrap(), c["track"].as_u64().unwrap()))
        .collect();
    assert_eq!(by_track, [(4, 3), (15, 3), (19, 3), (23, 13)], "{summary}");
    assert_eq!(summary["clips_left_out"], 0, "{summary}");
}

/// A sequence of many clips comes in pages of at most `SEQUENCE_CLIPS`
/// that miss nothing and repeat nothing, and the summary lists its first
/// `SUMMARY_CLIPS`. Control: the sequence is past one page.
#[test]
fn a_long_sequence_pages_from_next_from() {
    let dir = TempDir::new("pages");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    // 250 clips of a third of a second on V2, from 20 s on.
    let edits: Vec<Value> = (0..250)
        .map(|i| {
            json!({"op": "insert", "track": 14, "at": format!("{}f", 600 + 10 * i),
                   "media": 1, "source": {"start": "0", "end": "10f"}})
        })
        .collect();
    ok(&tools, "edit", edit(&p, json!(edits)));
    let total = load(&p).clips().count();
    assert_eq!(total, 254);
    let mut seen = Vec::new();
    let mut from: Option<Value> = None;
    let mut first = None;
    for page in 0.. {
        assert!(page < 5, "too many pages");
        let mut args = json!({"file": p, "part": "sequence"});
        if let Some(f) = &from {
            args["from"] = f.clone();
        }
        let q = ok(&tools, "project", args);
        let listed: Vec<u64> = q["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|t| t["clips"].as_array().unwrap().clone())
            .map(|c| c["id"].as_u64().unwrap())
            .collect();
        assert!(listed.len() <= SEQUENCE_CLIPS, "{}", listed.len());
        first.get_or_insert(listed.len());
        seen.extend(listed);
        if q["more"] != true {
            break;
        }
        from = Some(q["next_from"].clone());
    }
    let mut unique = seen.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), seen.len(), "a clip listed twice");
    assert_eq!(seen.len(), total);
    must_fail("one page holds every clip", first == Some(total));

    let summary = ok(&tools, "project", json!({"file": p}));
    assert_eq!(
        summary["clips"].as_array().unwrap().len(),
        SUMMARY_CLIPS,
        "{summary}"
    );
    assert_eq!(summary["clips_left_out"], total - SUMMARY_CLIPS);
}

/// Every page of a sequence whose tracks and markers alone pass the
/// page moves on (the M5.9 review's fourth finding): 32 tracks of
/// 200-character names and 20 markers of 200 four-byte characters, with
/// the timeline's clips; the pages list every clip and marker once each,
/// each `next_from` past its page's `from`, and no marker is counted as
/// skipped for being past where a page stops; with 25 more at one time,
/// past the cap, the page that reaches them lists 20 and says 5 were
/// skipped, once. Control: the tracks' and
/// markers' entries alone pass `VIEW_CHARS`, where the build's pages,
/// counting all the markers before any clip, listed no clip and gave
/// their own `from` as `next_from`.
#[test]
fn every_page_of_a_sequence_moves_on() {
    let dir = TempDir::new("wide");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    let name = |k: usize| format!("{k:03}{}", "n".repeat(197));
    let mut edits: Vec<Value> = [3, 13, 14]
        .iter()
        .enumerate()
        .map(|(k, t)| json!({"op": "set_track", "track": t, "name": name(k)}))
        .collect();
    // The most a sequence holds: 16 of each kind.
    edits.extend((3..32).map(|k| {
        let kind = if k < 17 { "video" } else { "audio" };
        json!({"op": "add_track", "sequence": 2,
               "track": {"kind": kind, "name": name(k), "clips": []}})
    }));
    let wide = "\u{1F3AC}".repeat(200);
    edits.extend((0..20).map(|k| {
        json!({"op": "add_sequence_marker", "sequence": 2,
               "marker": {"at": format!("{}f", 15 * k), "name": wide}})
    }));
    ok(&tools, "edit", edit(&p, json!(edits)));
    let project = load(&p);
    assert_eq!(project.the_sequence().tracks.len(), 32);
    let total = project.clips().count();
    let ids = |v: &Value, key: &str| -> Vec<u64> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x[key].as_u64().unwrap())
            .collect()
    };
    // Every page from the start: the clips and markers listed, the
    // markers skipped, and the first page's tracks' characters.
    let pages = || {
        let (mut clips, mut markers, mut skipped) = (Vec::new(), Vec::new(), 0);
        let mut from: Option<Value> = None;
        let mut tracks_chars = 0;
        for page in 0.. {
            assert!(page < 30, "too many pages");
            let mut args = json!({"file": p, "part": "sequence"});
            if let Some(f) = &from {
                args["from"] = f.clone();
            }
            let q = ok(&tools, "project", args);
            skipped += q["markers_skipped"].as_u64().unwrap_or(0);
            if page == 0 {
                tracks_chars = q["tracks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| {
                        let mut t = t.clone();
                        t["clips"] = json!([]);
                        t.to_string().len()
                    })
                    .sum();
            }
            for t in q["tracks"].as_array().unwrap() {
                clips.extend(ids(&t["clips"], "id"));
            }
            markers.extend(ids(&q["markers"], "id"));
            if q["more"] != true {
                break;
            }
            let next = q["next_from"].clone();
            let at = |v: Option<&Value>| {
                v.map_or(Time::ZERO, |v| {
                    Time::seconds(v.as_str().unwrap().parse::<Rational>().unwrap())
                })
            };
            assert!(
                at(Some(&next)) > at(from.as_ref()),
                "page {page} didn't move on"
            );
            from = Some(next);
        }
        (clips, markers, skipped, tracks_chars)
    };
    let sorted = |v: &[u64]| {
        let mut v = v.to_vec();
        v.sort_unstable();
        v
    };
    let (clips, markers, skipped, tracks_chars) = pages();
    let mut unique = sorted(&clips);
    unique.dedup();
    assert_eq!((unique.len(), clips.len()), (total, total), "{clips:?}");
    let all: Vec<u64> = load(&p)
        .the_sequence()
        .markers
        .iter()
        .map(|m| m.id.0)
        .collect();
    assert_eq!(sorted(&markers), sorted(&all));
    assert_eq!(skipped, 0);
    let marks_chars: usize = project
        .the_sequence()
        .markers
        .iter()
        .map(|m| {
            json!({"id": m.id.0, "at": m.at, "name": m.name})
                .to_string()
                .len()
        })
        .sum();
    must_fail(
        "the tracks and markers within one page",
        tracks_chars + marks_chars <= VIEW_CHARS,
    );

    // 25 more at 10 s, past the cap at one time: the page that reaches
    // them lists 20 and says 5 were skipped, once.
    let more: Vec<Value> = (0..25)
        .map(|k| {
            json!({"op": "add_sequence_marker", "sequence": 2,
                   "marker": {"at": "300f", "name": format!("m{k}")}})
        })
        .collect();
    ok(&tools, "edit", edit(&p, json!(more)));
    let (clips, markers, skipped, _) = pages();
    assert_eq!(clips.len(), total);
    assert_eq!((markers.len(), skipped), (40, 5));
}

/// A page that ends inside a time where two clips start (a linked pair
/// on V2 and A1) leaves both to the next page, which lists both: no clip
/// is listed twice or missed. Control: the hundredth and hundred-and-
/// first clips in time order do start together, so the page's end does
/// fall inside such a time.
#[test]
fn a_page_that_ends_among_clips_that_start_together_leaves_them_all_to_the_next() {
    let dir = TempDir::new("pairs");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    // One clip on V2 at 12 s (past clip 19's end, so the insert cuts
    // nothing) makes five before the pairs, so the page's hundredth clip
    // is the first of a pair.
    let mut edits = vec![json!({"op": "insert", "track": 14, "at": "12", "media": 1,
                                "source": {"start": "0", "end": "10f"}})];
    edits.extend((0..60).map(|i| {
        json!({"op": "insert", "track": 14, "at": format!("{}f", 600 + 10 * i),
               "media": 1, "source": {"start": "0", "end": "10f"}, "audio": 13})
    }));
    ok(&tools, "edit", edit(&p, json!(edits)));
    let project = load(&p);
    let mut starts: Vec<Time> = project.clips().map(|c| c.at).collect();
    starts.sort_unstable();
    assert_eq!(starts.len(), 125);
    must_fail(
        "the page's end falls between two starts",
        starts[SEQUENCE_CLIPS - 1] != starts[SEQUENCE_CLIPS],
    );
    let mut seen = Vec::new();
    let mut pages = Vec::new();
    let mut from: Option<Value> = None;
    loop {
        assert!(pages.len() < 5, "too many pages");
        let mut args = json!({"file": p, "part": "sequence"});
        if let Some(f) = &from {
            args["from"] = f.clone();
        }
        let q = ok(&tools, "project", args);
        let listed: Vec<u64> = q["tracks"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|t| t["clips"].as_array().unwrap().clone())
            .map(|c| c["id"].as_u64().unwrap())
            .collect();
        pages.push(listed.len());
        seen.extend(listed);
        if q["more"] != true {
            break;
        }
        from = Some(q["next_from"].clone());
    }
    assert_eq!(
        pages,
        [SEQUENCE_CLIPS - 1, 26],
        "the first page leaves the pair"
    );
    let mut unique = seen.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), seen.len(), "a clip listed twice");
    assert_eq!(seen.len(), starts.len(), "a clip missed");
}

/// A call whose operations make more than `PROJECT_EDITS_PER_CALL` of
/// core's edits (each move of V2's eleven clips is eleven) is refused at
/// the wire edit that passes it, and saves nothing. Control: the same
/// call without that edit and those after it is taken, so the refusal came
/// where the count passed, not before. (Moves of a few clips, not
/// ripples over many: core validates the whole project after each of
/// its edits, so the test's cost goes with the clips as well as the
/// edits.)
#[test]
fn a_call_past_the_edits_a_call_may_make_is_refused_where_it_passes_them() {
    let dir = TempDir::new("cap");
    let tools = dir.tools();
    let p = dir.timeline("a.spherecut");
    let laid: Vec<Value> = (0..11)
        .map(|i| {
            json!({"op": "insert", "track": 14, "at": format!("{}", 20 + 2 * i), "media": 1,
                   "source": {"start": "0", "end": "1"}})
        })
        .collect();
    ok(&tools, "edit", edit(&p, json!(laid)));
    let on_v2: Vec<u64> = load(&p)
        .track(V2)
        .map(|(_, t)| t.clips.iter().map(|c| c.id.0).collect())
        .unwrap();
    assert_eq!(on_v2.len(), 11);
    let bytes = std::fs::read(&p).unwrap();
    let moves: Vec<Value> = (0..EDITS_PER_CALL)
        .map(|_| json!({"op": "move_clips", "clips": on_v2, "by": "1f"}))
        .collect();
    let e = call(&tools, "edit", edit(&p, json!(moves))).unwrap_err();
    assert_eq!(e.code, codes::OUT_OF_RANGE, "{e:?}");
    assert!(
        e.message
            .contains(&format!("past the {PROJECT_EDITS_PER_CALL}")),
        "{}",
        e.message
    );
    let i: usize = e
        .argument
        .as_deref()
        .and_then(|a| a.strip_prefix("edits[")?.strip_suffix(']')?.parse().ok())
        .unwrap_or_else(|| panic!("{e:?}"));
    assert!(i > 0 && i < moves.len(), "{e:?}");
    assert_eq!(std::fs::read(&p).unwrap(), bytes, "the refused call saved");
    // Control: the edits before it fit (a dry run, which plans as the
    // call does and skips only the save).
    let mut args = edit(&p, json!(moves[..i]));
    args["dry_run"] = json!(true);
    let fits = call(&tools, "edit", args);
    must_fail("the edits before the refused one, refused", fits.is_err());
}
