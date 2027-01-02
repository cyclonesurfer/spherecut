//! The edit reference (a2-plan 4.2): every `Edit` op, then the ops the
//! server expands with no `Edit` of their own ([`SERVER_OPS`]: a stitch
//! profile, and the timeline's operations, M5.3), each with what it does
//! and one example, as `project`'s `edits` part gives them and the tests
//! apply them.
//!
//! The examples are written as an agent writes them (4.1: A1's times, ids
//! left out of new things) and name the ids of [`project`], the untitled
//! project of a 10 s clip with a few things added, so that each applies.

use serde_json::{Value, json};
use spherecut_core::project::{
    Caps, Edit, Fingerprint, History, INITIAL_VIEW, Media, MediaId, MediaVideo, Origin, Project,
    Source, Stabilize,
};
use spherecut_core::{FrameRate, Time};

/// One op: its name, what it does, and an example.
#[derive(Debug, Clone, Copy)]
pub struct Op {
    pub op: &'static str,
    pub does: &'static str,
    pub example: &'static str,
}

/// What the ids in the examples are.
pub const IDS: &str = "The examples name media 1, sequence 2, track 3, clip 4 (the whole 10 s \
                       file at 0), its fov key 6, an orientation key 8 at 5 s, a marker 9, a \
                       target 10 and a camera's two-lens file, media 12. roll's, slip's, \
                       slide's, lift's and ripple_delete's apply once razor's has cut clip 4.";

/// How times are written, word for word everywhere a time is described.
pub const TIMES: &str = "A time (at, start, end) is the file's time, not the render's: \"12.5\", \
                         \"1:02.5\", \"30000/1001\", \"120f\" (frames at the media's rate; a \
                         sequence's rate for add_clip's, set_clip's and the operations' at, \
                         and for the sequence's own markers and range, which are in its time), \
                         [num, den], or {\"exact\": \"25/2\"} as project gives them. A bare \
                         number is refused. by, the operations' change, is a signed time in the \
                         sequence, frames at its rate: \"-10f\" is ten frames earlier.";

/// The ops the server expands with no `Edit` variant of their own, which
/// [`OPS`] lists after `Edit`'s: `apply_profile` reads a stitch profile
/// and records the `Edit` it stands for (M3 plan 14 and 17), and the
/// timeline's operations are planned by `core::project::timeline` into
/// the edits the window makes for them (M5.3, D121).
pub const SERVER_OPS: &[&str] = &[
    "apply_profile",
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

/// Every op: `Edit`'s, in its order, then the server's own
/// ([`SERVER_OPS`]).
pub const OPS: &[Op] = &[
    Op {
        op: "add_media",
        does: "Add a video to the project, by path (probed beneath the roots); add_clip puts \
               it in the sequence.",
        example: r#"{"op": "add_media", "path": "clips/b.mp4"}"#,
    },
    Op {
        op: "remove_media",
        does: "Remove a video no clip uses.",
        example: r#"{"op": "remove_media", "media": 1}"#,
    },
    Op {
        op: "add_clip",
        does: "Add a clip to a track where no clip is; at counts the sequence's frames. \
               render and the window show one clip until M5.2; a clip whose link names an \
               unlinked clip of the other track kind links the two.",
        example: r#"{"op": "add_clip", "track": 3, "clip": {"media": 1, "source": {"start": "0", "end": "5"}, "at": "10", "markers": [], "view": {"mode": "level", "orientation": [{"at": "0", "value": {"view": {"ypr_deg": [0, 0, 0]}}}], "fov": [{"at": "0", "value": 100}], "projection": [{"at": "0", "value": "rectilinear"}]}}}"#,
    },
    Op {
        op: "remove_clip",
        does: "Remove a clip with its keys and markers; its linked clip is unlinked, its \
               own sound left as it is (removing a picture's sound silences it).",
        example: r#"{"op": "remove_clip", "clip": 4}"#,
    },
    Op {
        op: "set_clip",
        does: "Move or trim a clip: at (the sequence's frames), start and end (its file's), \
               track (same kind, same sequence); audio, {\"enabled\": false} or true, a \
               video clip's own sound, which an insert with its sound on an audio track \
               turns off (part sequence shows it off); any left out stay. It may not \
               overlap another clip on its track.",
        example: r#"{"op": "set_clip", "clip": 4, "at": "30f", "end": "8"}"#,
    },
    Op {
        op: "set_link",
        does: "Unlink a clip, then link it to link, an unlinked clip of the same media on a \
               track of the other kind; leave link out to unlink. What is heard stays: a \
               picture's own sound is set_clip's audio.",
        example: r#"{"op": "set_link", "clip": 4}"#,
    },
    Op {
        op: "add_track",
        does: "Add an empty video or audio track at index among the sequence's tracks (the \
               end if left out); the last video track is drawn on top.",
        example: r#"{"op": "add_track", "sequence": 2, "track": {"kind": "audio", "clips": []}}"#,
    },
    Op {
        op: "remove_track",
        does: "Remove a track with no clips.",
        example: r#"{"op": "remove_track", "track": 3}"#,
    },
    Op {
        op: "set_track",
        does: "A track's name, muted or locked (a locked track's clips stay put).",
        example: r#"{"op": "set_track", "track": 3, "name": "Main", "locked": true}"#,
    },
    Op {
        op: "set_trim",
        does: "The clip's in and out in its file; either may be left out.",
        example: r#"{"op": "set_trim", "clip": 4, "start": "45f", "end": "9.5"}"#,
    },
    Op {
        op: "set_output",
        does: "What the sequence renders: flat (aspect 16:9, 9:16, 1:1 or 4:5; short_side \
               1080, 1440 or 2160) or equirect (width 3840, 5760 or 7680, and orientation, \
               the direction at its centre: {\"ypr_deg\": [0, 0, 0]} keeps look's yaw \
               0 there).",
        example: r#"{"op": "set_output", "sequence": 2, "output": {"kind": "flat", "aspect": "9:16", "short_side": 1440}}"#,
    },
    Op {
        op: "set_rate",
        does: "The sequence's frame rate.",
        example: r#"{"op": "set_rate", "sequence": 2, "rate": "60"}"#,
    },
    Op {
        op: "set_export",
        does: "Codec (h264, hevc, av1), quality (high, medium, small), encoder (auto, vaapi, \
               software), audio (copy, aac, none) and motion blur.",
        example: r#"{"op": "set_export", "sequence": 2, "export": {"codec": "hevc", "quality": "high", "encoder": "auto", "audio": "copy", "motion_blur": true}}"#,
    },
    Op {
        op: "add_key",
        does: "A key on one of the clip's three view tracks (orientation, fov in degrees, \
               projection), at a time without one. Ease into and out of it: smooth, linear \
               or stop.",
        example: r#"{"op": "add_key", "clip": 4, "key": {"orientation": {"at": "2.5", "value": {"view": {"ypr_deg": [90, -10, 0]}}, "ease": {"into": "smooth", "out": "linear"}}}}"#,
    },
    Op {
        op: "set_key",
        does: "Change a key's time, value, ease or spin (extra whole turns to the next key); \
               what is left out stays.",
        example: r#"{"op": "set_key", "key": 8, "at": [11, 2], "value": {"orientation": {"aim": {"target": 10, "roll_deg": 0}}}}"#,
    },
    Op {
        op: "remove_key",
        does: "Remove a key; a track keeps at least one.",
        example: r#"{"op": "remove_key", "key": 8}"#,
    },
    Op {
        op: "set_keys",
        does: "Replace all of one track's keys; a key keeps its id when given one of the \
               track's.",
        example: r#"{"op": "set_keys", "clip": 4, "keys": {"fov": [{"id": 6, "at": "0", "value": 100}, {"at": "4", "value": 70}]}}"#,
    },
    Op {
        op: "set_orient_mode",
        does: "How orientation keys join: level (yaw, pitch and roll as numbers, so level \
               moves stay level) or free (along the sphere).",
        example: r#"{"op": "set_orient_mode", "clip": 4, "mode": "free"}"#,
    },
    Op {
        op: "set_view_path",
        does: "Many orientation keys at once, one a point, with a fov key where a point has \
               one: following something. With replace, the keys from the first point to the \
               last go first.",
        example: r#"{"op": "set_view_path", "clip": 4, "points": [{"at": "6", "orientation": {"ypr_deg": [10, 0, 0]}, "fov": 90}, {"at": "6.5", "orientation": {"ypr_deg": [20, -2, 0]}}], "replace": true}"#,
    },
    Op {
        op: "add_marker",
        does: "A named moment.",
        example: r#"{"op": "add_marker", "clip": 4, "marker": {"at": "2", "name": "the jump"}}"#,
    },
    Op {
        op: "set_marker",
        does: "Move or rename a marker, a clip's (at in its file's time) or the sequence's \
               (in the sequence's).",
        example: r#"{"op": "set_marker", "marker": 9, "at": "3.5", "name": "landing"}"#,
    },
    Op {
        op: "remove_marker",
        does: "Remove a marker, a clip's or the sequence's.",
        example: r#"{"op": "remove_marker", "marker": 9}"#,
    },
    Op {
        op: "add_target",
        does: "Something to look at, in one video, as yaw and pitch over its time: one key \
               for a fixed point, more for a moving one. Orientation keys aim at it.",
        example: r#"{"op": "add_target", "target": {"name": "boat", "media": 1, "path": [{"at": "0", "value": {"yaw_deg": 45, "pitch_deg": -5}}]}}"#,
    },
    Op {
        op: "set_target",
        does: "Rename a target or replace its path.",
        example: r#"{"op": "set_target", "target": 10, "path": [{"at": "0", "value": {"yaw_deg": 30, "pitch_deg": -10}}, {"at": "4", "value": {"yaw_deg": 60, "pitch_deg": -8}}]}"#,
    },
    Op {
        op: "remove_target",
        does: "Remove a target no key aims at.",
        example: r#"{"op": "remove_target", "target": 10}"#,
    },
    Op {
        op: "rename",
        does: "Rename the sequence, a marker (a clip's or the sequence's) or a target.",
        example: r#"{"op": "rename", "id": 2, "name": "Cliff jump"}"#,
    },
    Op {
        op: "set_source",
        does: "What a video is: {\"kind\": \"equirect\"}, or {\"kind\": \"camera\"} to \
               stitch a camera's two lenses with the calibration read from its file, with \
               binding direct or reversed to say which lens each track holds.",
        example: r#"{"op": "set_source", "media": 12, "source": {"kind": "camera", "binding": "direct"}}"#,
    },
    Op {
        op: "set_stitch",
        does: "A camera video's whole tune (each lens's ypr_deg, centre_px, radius_scale, \
               xi_delta and theta_max_deg, then feather_deg and q_per_m, 1 over the stitch \
               distance in metres), its whole gains (off, fixed rgb by lens, or auto), or both. \
               Gains {\"mode\": \"auto\"} alone measure the match: the edit keeps the gains as \
               they were and gives a job, which job follows; it ends in one \"Exposure match\" \
               step, or fails stale_basis if the media's stitch or gains changed meanwhile.",
        example: r#"{"op": "set_stitch", "media": 12, "tune": {"lenses": [{"ypr_deg": [0, 0, 0], "centre_px": [0, 0], "radius_scale": 1, "xi_delta": 0, "theta_max_deg": 100}, {"ypr_deg": [0.5, 0, 0], "centre_px": [0, 0], "radius_scale": 1, "xi_delta": 0, "theta_max_deg": 100}], "feather_deg": 5, "q_per_m": 0.5}, "gains": {"mode": "fixed", "rgb": [[1, 1, 1], [0.9, 0.9, 0.9]]}}"#,
    },
    Op {
        op: "set_caps",
        does: "A video's nadir and zenith caps: filled from the ring around the pole, or a \
               patch image, a PNG beneath the roots ({\"kind\": \"patch\", \"path\": P}) whose \
               fingerprint the server takes from the file (one given must match it).",
        example: r#"{"op": "set_caps", "media": 12, "caps": {"nadir": {"mode": {"kind": "fill", "ring_deg": 2}, "cap_deg": 20, "edge_deg": 2, "rotation_deg": 0}, "zenith": null}}"#,
    },
    Op {
        op: "set_stabilize",
        does: "A camera video's stabilization: mode off, lock (level, fixed heading), follow \
               (level, smoothed heading) or free (all smoothed); smoothing_s 0 to 10; \
               heading_offset_deg; max_correction_deg or null; reference_s, where lock takes \
               its heading; sync_offset_ms. Fields left out keep their values.",
        example: r#"{"op": "set_stabilize", "media": 12, "stabilize": {"mode": "lock", "smoothing_s": 1, "heading_offset_deg": 0, "max_correction_deg": null, "reference_s": 0, "sync_offset_ms": 0}}"#,
    },
    Op {
        op: "set_media_path",
        does: "Point a video at its file where it now is, by path (probed beneath the roots): \
               it must hold the same video (stream, size, rate, length within a frame); \
               another copy or encode of it applies with a warning.",
        example: r#"{"op": "set_media_path", "media": 12, "path": "moved/cam.insv"}"#,
    },
    Op {
        op: "add_sequence_marker",
        does: "A named moment in the sequence, at in its time; it may lie past the end. \
               set_marker, remove_marker and rename take it by id. project's part sequence \
               lists them. A project of one clip keeps them, unshown until it has more clips \
               (a warning says so).",
        example: r#"{"op": "add_sequence_marker", "sequence": 2, "marker": {"at": "4", "name": "the drop"}}"#,
    },
    Op {
        op: "set_range",
        does: "The sequence's saved In and Out, in its time, both replaced: start alone marks \
               to the end, end alone from 0, {} clears them, start before end. render, compare \
               and look without a range take it, as the window's Export and loop do (render's \
               range {} renders all). A project of one clip takes its trim instead, and an In \
               at or past the end marks nothing, so all of it is taken; each with a warning.",
        example: r#"{"op": "set_range", "sequence": 2, "range": {"start": "1", "end": "9.5"}}"#,
    },
    Op {
        op: "apply_profile",
        does: "A camera video's tune, and its geometry if it has one (then with no other edit \
               of that media in the call but set_caps), from the stitch profile at path beneath \
               the roots, as one step that names the profile. The same camera's only (make, \
               model, serial); another calibration's applies with a warning.",
        example: r#"{"op": "apply_profile", "media": 12, "path": "profiles/indoor.json"}"#,
    },
    Op {
        op: "insert",
        does: "A new clip of media from source.start to source.end (its file's time) at at \
               on video track track, its length made whole frames of the sequence (one fewer \
               where that passes the file's end); every unlocked track is cut at at and what \
               follows moves right by its length. audio, an audio track, adds its linked sound and \
               turns the picture's own sound off. view \
               as add_clip's clip.view, else a new project's view. ids: the clip, its sound, \
               then any clip it cut.",
        example: r#"{"op": "insert", "track": 3, "at": "2.5", "media": 1, "source": {"start": "0", "end": "4"}}"#,
    },
    Op {
        op: "overwrite",
        does: "As insert, but laid over what is there: clips under it are trimmed, cut or \
               removed, and nothing moves.",
        example: r#"{"op": "overwrite", "track": 3, "at": "2", "media": 1, "source": {"start": "6", "end": "7"}}"#,
    },
    Op {
        op: "razor",
        does: "Cut every clip that runs across at in two, on tracks (every track if left \
               out; a locked one is left alone); a linked clip is cut too, and the two second \
               halves linked. ids: the second halves, each with the whole clip's keys and \
               markers.",
        example: r#"{"op": "razor", "at": "5"}"#,
    },
    Op {
        op: "lift",
        does: "Remove clips, with their linked clips unless linked is false, leaving gaps.",
        example: r#"{"op": "lift", "clips": [4]}"#,
    },
    Op {
        op: "ripple_delete",
        does: "As lift, then close each gap: what follows on every unlocked track moves \
               left. Refused where a clip on another track sits in the gap: lock its track, \
               or lift.",
        example: r#"{"op": "ripple_delete", "clips": [4]}"#,
    },
    Op {
        op: "trim",
        does: "Move clip's edge, head or tail, by by. With ripple (false if left out) what \
               follows on every unlocked track moves with the clip's end; without, the edge \
               stops at a neighbour. A linked clip's edge at the same time moves too unless \
               linked is false (which leaves the pair out of sync; for a J or L cut, roll).",
        example: r#"{"op": "trim", "clip": 4, "edge": "tail", "by": "-10f"}"#,
    },
    Op {
        op: "roll",
        does: "Move the cut between clip and the clip that starts where it ends by by: one's \
               out and the other's in together, the linked clips' cut too unless linked is \
               false. A roll of an audio clip with linked false is a split edit, each pair kept \
               in sync: by later is an L cut (this clip's sound plays on under the next \
               picture), earlier a J cut (the next clip's sound comes in under this one's).",
        example: r#"{"op": "roll", "clip": 4, "by": "-10f"}"#,
    },
    Op {
        op: "slip",
        does: "Move the file's time under clip by by, the clip held in place (and its linked \
               clip's unless linked is false).",
        example: r#"{"op": "slip", "clip": 4, "by": "1"}"#,
    },
    Op {
        op: "slide",
        does: "Move clip by by between its neighbours, each trimmed to keep touching it; into \
               a gap, but never past the sequence's end. Its linked clip slides too unless \
               linked is false.",
        example: r#"{"op": "slide", "clip": 4, "by": "10f"}"#,
    },
    Op {
        op: "move_clips",
        does: "Move clips (with their linked clips unless linked is false) by by, never \
               before the sequence's start, and with to the clips named, all on one track, to \
               track to of the same kind; what is where they land is overwritten.",
        example: r#"{"op": "move_clips", "clips": [4], "by": "1"}"#,
    },
];

/// `project`'s `edits` part.
pub fn part() -> Value {
    json!({
        "note": "Edits are applied in order, all or none, as one undo step. Ids are \
                 project's; give none (or 0) for something new, and the result gives the \
                 ids made. Orientations are {\"ypr_deg\": [yaw, pitch, roll]} (look's angles) \
                 or {\"quat\": [x, y, z, w]}. The operations, insert to move_clips, are \
                 planned against what the call's earlier edits leave: each becomes the \
                 set_clip, add_clip, remove_clip and set_link edits the window makes, a \
                 locked track is never changed, and a move or trim cut short by a file's \
                 end, a neighbour, the sequence's start or a clip's one frame is clamped, \
                 the result's clamped giving what was left out; one that would change \
                 nothing is refused.",
        "times": TIMES,
        "ids": IDS,
        "ops": OPS
            .iter()
            .map(|o| json!({
                "op": o.op,
                "does": o.does,
                "example": example(o),
            }))
            .collect::<Vec<_>>(),
    })
}

/// `o`'s example as JSON. The examples are constants, which the tests
/// parse, so a failure here is a bug.
pub fn example(o: &Op) -> Value {
    serde_json::from_str(o.example).unwrap_or_else(|e| {
        tracing::error!("mcp: {}'s example doesn't parse: {e}", o.op);
        Value::Null
    })
}

/// The project the examples' ids name: the untitled project of `media`
/// (10 s at 30 fps, if it is the [`media`] here) with an orientation key
/// at 5 s (8), a marker (9) and a target (10, its one key 11), made as
/// the user would make them, then `camera` added last as media 12 when
/// given (M3 plan 11.3: D57's test probes a camera file for it, so that
/// the stitch ops' examples apply; other callers give none), and the
/// history that made them.
pub fn project(media: Media, camera: Option<Media>) -> Result<(Project, History), String> {
    let mut project = Project::untitled(media, INITIAL_VIEW).map_err(|p| p.to_string())?;
    let mut history = History::new();
    let mut made: Vec<Edit> = serde_json::from_value(json!([
        {"op": "add_key", "clip": 4, "key": {"orientation": {
            "at": {"exact": "5"}, "value": {"view": {"ypr_deg": [45, 0, 0]}}}}},
        {"op": "add_marker", "clip": 4, "marker": {"at": {"exact": "3"}, "name": "drop"}},
        {"op": "add_target", "target": {"name": "rider", "media": 1, "path": [
            {"at": {"exact": "0"}, "value": {"yaw_deg": 20, "pitch_deg": -5}}]}},
    ]))
    .map_err(|e| e.to_string())?;
    made.extend(camera.map(|media| Edit::AddMedia { media }));
    history
        .record(&mut project, "Set up", Origin::User, &made)
        .map_err(|e| e.to_string())?;
    Ok((project, history))
}

/// A media entry of `path`, 3840×1920 at 30 fps for 10 s, for tests and
/// for [`project`] without a file to probe.
pub fn media(path: &std::path::Path) -> Media {
    Media {
        id: MediaId::NEW,
        path: path.to_path_buf(),
        fingerprint: Fingerprint {
            bytes: 1,
            head: "0000000000000000".into(),
        },
        video: MediaVideo {
            stream: 0,
            width: 3840,
            height: 1920,
            rate: FrameRate::FPS_30,
            duration: Time::from_secs(10),
        },
        source: Source::default(),
        caps: Caps::default(),
        stabilize: Stabilize::default(),
    }
}
