//! Render jobs (a2-plan sections 5 and 9.3), on lavapipe: `render`
//! answers within a second and `job` follows it to a checked file;
//! cancelling and the server's end leave nothing; ids of another
//! server; the queue's limit and its reserved names; ranges and drafts;
//! the media a render reads; and a link planted at a queued render's
//! name.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use common::{Session, request};
use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::limits::{CANCEL_WAIT, EXIT_GRACE, QUEUED_RENDERS};
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::tools::Spherecut;
use spherecut_agent::{Roots, ToolError};
use spherecut_core::project::timeline::{self, Cut, Planned};
use spherecut_core::project::{
    AnyValue, Aspect, AudioChoice, Clip, ClipAudio, ClipId, Codec, Edit, EncoderChoice,
    ExportSettings, INITIAL_VIEW, KeyId, Orient, Orientation, Output, Problem, Project, Quality,
    Range, file,
};
use spherecut_core::video::VideoPlanes;
use spherecut_core::{FrameRate, Rounding, StopToken, Time};
use spherecut_export::{Decoder, Export, ExportJob};
use spherecut_media::backend::{
    FfmpegBackend, MediaBackend, NextFrame, SeekMode, SeekOutcome, VideoRequest,
};
use spherecut_render::compare::{Plane, psnr_plane, ssim_plane};
use spherecut_render::{AdapterChoice, Gpu};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::rig::Tune;
use spherecut_synth::media::{self, Spec};
use spherecut_synth::project::{StitchFixture, stitch_fixture};
use spherecut_testkit::control::must_fail;

/// The test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// `clip.mp4`, a 2-second 512×256 equirect at 30 fps, written once for
/// the tests' directories to copy (made for each, it took some 1.8 s of
/// every test; the M5.9 review's seventh finding), beside the target's
/// other test clips, as the export tests keep theirs.
fn the_clip() -> &'static Path {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        // Named by its shape, so that a change of it isn't met by a
        // clip kept from before.
        let spec = Spec {
            name: "clip-512x256-60f".into(),
            width: 512,
            height: 256,
            frames: 60,
            spherical: true,
            ..Spec::default()
        };
        let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).join("agent-render-media");
        let path = cache.join(spec.file_name());
        if !path.exists() {
            // Written aside and renamed, so no run meets half a clip.
            let aside = cache.join(format!("writing-{}", std::process::id()));
            std::fs::remove_dir_all(&aside).ok();
            let written = media::write(&spec, &aside).unwrap();
            std::fs::rename(written, &path).unwrap();
            std::fs::remove_dir_all(&aside).ok();
        }
        path
    })
}

impl TempDir {
    /// A directory holding `clip.mp4`, a 2-second equirect at 30 fps, and
    /// `trip.spherecut`, a project of it.
    fn new(name: &str) -> TempDir {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("render-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(the_clip(), dir.join("clip.mp4")).unwrap();
        let d = TempDir(dir);
        ok(
            &d.tools(),
            "project",
            json!({"file": d.project(), "create": {"media": d.path("clip.mp4")}}),
        );
        d
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }

    fn project(&self) -> PathBuf {
        self.path("trip.spherecut")
    }

    /// Spherecut reading and writing beneath the directory.
    fn tools(&self) -> Spherecut {
        Spherecut::new(Roots::new(std::slice::from_ref(&self.0), Some(&self.0)).unwrap())
    }

    /// Every name in the directory, hidden ones included.
    fn names(&self) -> BTreeSet<OsString> {
        std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect()
    }

    fn render(&self, output: &str) -> Value {
        json!({"project": self.project(), "output": self.path(output)})
    }
}

fn call(tools: &Spherecut, tool: &str, args: Value) -> Result<Value, ToolError> {
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    tools.call(tool, args, &cx).map(|o| o.result)
}

fn ok(tools: &Spherecut, tool: &str, args: Value) -> Value {
    call(tools, tool, args.clone()).unwrap_or_else(|e| panic!("{tool} {args}: {e:?}"))
}

fn refused(tools: &Spherecut, tool: &str, args: Value) -> ToolError {
    match call(tools, tool, args.clone()) {
        Ok(v) => panic!("{tool} {args} wasn't refused: {v}"),
        Err(e) => e,
    }
}

fn job(tools: &Spherecut, id: &Value) -> Value {
    ok(tools, "job", json!({"job": id}))
}

/// Poll job `id` until `done` says so, or panic after `within`.
fn until(tools: &Spherecut, id: &Value, within: Duration, done: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + within;
    loop {
        let j = job(tools, id);
        if done(&j) {
            return j;
        }
        assert!(Instant::now() < end, "timed out: {j}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn running(j: &Value) -> bool {
    j["state"] == "running" && j["frames"]["done"].as_u64().unwrap_or(0) > 0
}

/// PLAN's A2 render: the id within a second, frames that only grow, and
/// a file whose report and check pass.
#[test]
fn render_answers_within_a_second_and_job_follows_it_to_a_checked_file() {
    let dir = TempDir::new("follow");
    let tools = dir.tools();
    let asked = Instant::now();
    let r = ok(&tools, "render", {
        let mut a = dir.render("out.mp4");
        a["draft"] = json!(true);
        a
    });
    let took = asked.elapsed();
    assert!(took < Duration::from_secs(1), "render took {took:?}");
    assert_eq!(r["frames"], 60, "{r}");
    assert_eq!(r["ahead"], 0, "{r}");
    assert_eq!(r["draft"], true);
    assert!(r["estimate_bytes"].as_u64().unwrap() > 0, "{r}");
    let id = r["job"].clone();
    assert!(
        id.as_str().unwrap().starts_with('j'),
        "{id} isn't an id of ours"
    );

    let mut last = 0;
    let mut polls = 0;
    let done = loop {
        let j = job(&tools, &id);
        let n = j["frames"]["done"].as_u64().unwrap();
        assert!(n >= last, "frames went back from {last} to {n}: {j}");
        assert_eq!(j["frames"]["total"], 60, "{j}");
        last = n;
        polls += 1;
        match j["state"].as_str().unwrap() {
            "done" => break j,
            "queued" | "running" | "finishing" => {}
            s => panic!("{s}: {j}"),
        }
        assert!(polls < 6000, "{j}");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(polls >= 2, "{polls} polls");
    let report = &done["report"];
    assert_eq!(report["frames"], 60, "{done}");
    assert_eq!(report["draft"], true);
    assert_eq!(
        report["file"].as_str().map(PathBuf::from),
        Some(dir.path("out.mp4"))
    );
    let bytes = std::fs::metadata(dir.path("out.mp4")).unwrap().len();
    assert_eq!(report["bytes"], bytes);
    assert_eq!(done["check"]["pass"], true, "{}", done["check"]);
    // The check is made once; later calls give it again.
    assert_eq!(job(&tools, &id)["check"], done["check"]);
    // Nothing else is left: no temporary file.
    let names: Vec<String> = dir
        .names()
        .into_iter()
        .map(|n| n.to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|n| !n.starts_with(".spherecut-")),
        "{names:?}"
    );
}

#[test]
fn a_cancelled_render_stops_within_two_seconds_and_leaves_nothing() {
    let dir = TempDir::new("cancel");
    let tools = dir.tools();
    let before = dir.names();
    let r = ok(&tools, "render", dir.render("out.mp4"));
    let id = r["job"].clone();
    let polled = until(&tools, &id, Duration::from_secs(30), running);
    let asked = Instant::now();
    let j = ok(&tools, "job", json!({"job": id, "cancel": true}));
    let took = asked.elapsed();
    assert_eq!(j["state"], "cancelled", "{j}");
    // F049: each result has its warnings, [] when nothing warned.
    for said in [&r, &polled, &j] {
        assert_eq!(said["warnings"], json!([]), "{said}");
    }
    assert!(took <= CANCEL_WAIT, "cancel took {took:?}");
    assert_eq!(dir.names(), before);
    // A cancelled job stays cancelled.
    assert_eq!(job(&tools, &id)["state"], "cancelled");
    let again = ok(&tools, "job", json!({"job": id, "cancel": true}));
    assert_eq!(again["state"], "cancelled");
}

/// The server's end cancels its renders, within the grace, leaving no
/// file.
#[test]
fn the_input_closing_mid_render_ends_the_server_in_time_and_leaves_nothing() {
    let dir = TempDir::new("eof");
    let before = dir.names();
    let tools = Arc::new(dir.tools());
    let mut s = Session::start(tools.clone());
    s.initialize("2025-11-25");
    let r = s.call_tool(1, "render", dir.render("out.mp4"));
    let id = r["result"]["structuredContent"]["job"].clone();
    assert!(id.is_string(), "{r}");
    until(&tools, &id, Duration::from_secs(30), running);
    let closed = Instant::now();
    let ended = s.close();
    let took = closed.elapsed();
    assert!(
        took < EXIT_GRACE + Duration::from_millis(400),
        "serve took {took:?}"
    );
    assert_eq!(ended.stuck, 0);
    assert_eq!(dir.names(), before);
    assert_eq!(job(&tools, &id)["state"], "cancelled");
    // Nothing more is queued once the server has ended.
    let e = refused(&tools, "render", dir.render("later.mp4"));
    assert_eq!(e.code, codes::CANCELLED, "{e:?}");
}

/// A wait sends progress while it waits; a second call waiting at the
/// same time answers at once, so a worker is always free.
#[test]
fn one_call_waits_at_a_time_with_progress() {
    let dir = TempDir::new("wait");
    let tools = Arc::new(dir.tools());
    let mut s = Session::start(tools.clone());
    s.initialize("2025-11-25");
    let r = s.call_tool(1, "render", dir.render("out.mp4"));
    let id = r["result"]["structuredContent"]["job"].clone();
    s.send(&request(
        2,
        "tools/call",
        json!({"name": "job", "arguments": {"job": id, "wait": 40},
               "_meta": {"progressToken": "p"}}),
    ));
    let mut progress = Vec::new();
    let first = loop {
        let m = s.recv_for(Duration::from_secs(5)).expect("a message");
        if m["method"] == "notifications/progress" {
            progress.push(m["params"]["progress"].as_f64().unwrap());
            if progress.len() == 2 {
                break None;
            }
            continue;
        }
        break Some(m);
    };
    assert!(first.is_none(), "{first:?}");
    let other = s.call_method(
        3,
        "tools/call",
        json!({"name": "job", "arguments": {"job": id, "wait": 40}}),
    );
    let other = &other["result"]["structuredContent"];
    assert!(
        other["note"].as_str().unwrap().contains("another call"),
        "{other}"
    );
    let done = loop {
        let m = s
            .recv_for(Duration::from_secs(45))
            .expect("the wait's answer");
        if m["method"] == "notifications/progress" {
            progress.push(m["params"]["progress"].as_f64().unwrap());
            continue;
        }
        break m;
    };
    assert_eq!(done["id"], 2, "{done}");
    let done = &done["result"]["structuredContent"];
    assert_eq!(done["state"], "done", "{done}");
    assert!(progress.windows(2).all(|w| w[0] < w[1]), "{progress:?}");
    s.close();
}

#[test]
fn an_id_of_another_server_is_lost_and_an_unknown_one_not_found() {
    let dir = TempDir::new("ids");
    let first = dir.tools();
    let id = ok(&first, "render", {
        let mut a = dir.render("out.mp4");
        a["draft"] = json!(true);
        a["range"] = json!({"to": "3f"});
        a
    })["job"]
        .as_str()
        .unwrap()
        .to_owned();
    let second = dir.tools();
    let e = refused(&second, "job", json!({"job": id}));
    assert_eq!(e.code, codes::JOB_LOST, "{e:?}");
    assert!(e.next.unwrap().contains("render again"));
    let (tag, _) = id.split_once('-').unwrap();
    let e = refused(&first, "job", json!({"job": format!("{tag}-99")}));
    assert_eq!(e.code, codes::NOT_FOUND, "{e:?}");
    for bad in ["x", "j-1", "jzzzzzzzz-1", "j0123abcd-x"] {
        let e = refused(&first, "job", json!({"job": bad}));
        assert_eq!(e.code, codes::BAD_ARGUMENT, "{bad}: {e:?}");
        assert_eq!(e.argument.as_deref(), Some("job"));
    }
    let e = refused(&first, "job", json!({"job": id, "wait": 46}));
    assert_eq!(e.code, codes::OUT_OF_RANGE, "{e:?}");
    let e = refused(&first, "job", json!({"job": id, "wait": 1, "cancel": true}));
    assert_eq!(e.argument.as_deref(), Some("wait"), "{e:?}");
}

/// One runs and four wait: a fifth waiting is `busy`, and a waiting
/// render's file is refused to another render.
#[test]
fn a_fifth_queued_render_is_busy_and_a_queued_name_is_reserved() {
    let dir = TempDir::new("busy");
    let before = dir.names();
    let tools = dir.tools();
    let first = ok(&tools, "render", dir.render("r0.mp4"));
    until(&tools, &first["job"], Duration::from_secs(30), running);
    for i in 1..=QUEUED_RENDERS {
        let r = ok(&tools, "render", dir.render(&format!("r{i}.mp4")));
        assert_eq!(r["ahead"], i, "{r}");
        assert_eq!(job(&tools, &r["job"])["state"], "queued");
    }
    let e = refused(&tools, "render", dir.render("r9.mp4"));
    assert_eq!(e.code, codes::BUSY, "{e:?}");
    let e = refused(&tools, "render", dir.render("r2.mp4"));
    assert_eq!(e.code, codes::OUTPUT_EXISTS, "{e:?}");
    assert!(e.message.contains("not yet finished"), "{e:?}");
    // The server's end takes them all, leaving nothing.
    tools.shutdown(Instant::now() + Duration::from_secs(5));
    assert_eq!(dir.names(), before);
}

#[test]
fn a_range_and_a_draft_give_what_was_asked_and_a_range_outside_the_trim_is_refused() {
    let dir = TempDir::new("range");
    let tools = dir.tools();
    let mut a = dir.render("part.mp4");
    a["draft"] = json!(true);
    a["range"] = json!({"from": "10f", "to": "20f"});
    let r = ok(&tools, "render", a);
    assert_eq!(r["frames"], 10, "{r}");
    let full = ok(
        &tools,
        "render",
        json!({"project": dir.project(), "output": dir.path("whole.mp4"), "range": {"to": "2f"}}),
    );
    // A draft is half the preset's size, each side to a multiple of 8.
    let (w, h) = (
        full["size"][0].as_u64().unwrap(),
        full["size"][1].as_u64().unwrap(),
    );
    assert_eq!(r["size"], json!([w.div_ceil(16) * 8, h.div_ceil(16) * 8]));
    let done = ok(&tools, "job", json!({"job": r["job"], "wait": 40}));
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["report"]["frames"], 10);
    assert_eq!(done["report"]["size"], r["size"]);

    for (range, arg) in [
        (json!({"to": "3"}), "range.to"),
        (json!({"from": "1", "to": "1"}), "range.to"),
        (json!({"from": "61f"}), "range.from"),
    ] {
        let mut a = dir.render("no.mp4");
        a["range"] = range.clone();
        let e = refused(&tools, "render", a);
        assert_eq!(e.code, codes::OUT_OF_RANGE, "{range}: {e:?}");
        assert_eq!(e.argument.as_deref(), Some(arg), "{range}");
    }
    let e = refused(
        &tools,
        "render",
        json!({"project": dir.project(), "output": dir.path("a.mov")}),
    );
    assert_eq!(e.argument.as_deref(), Some("output"), "{e:?}");
    let e = refused(
        &tools,
        "render",
        json!({"project": dir.project(), "output": dir.path("clip.mp4")}),
    );
    assert_eq!(e.code, codes::OUTPUT_EXISTS, "{e:?}");
}

/// The saved range as `render` takes it (M5.9, D130; the M5.9 review's
/// second finding), on the file cut in two at 30f: a render without a
/// range takes the saved In at 10f to Out at 16f, six frames, and says
/// so; `range: {}` renders all of it. A saved In past the end marks
/// nothing: the render takes all of it, saying why
/// (`saved_range_unused`). A project of one clip takes its trim, whatever
/// is saved: `set_range` says so (`sequence_marks_unused`) and its render
/// is all 60 frames, with `saved_range_unused`. `compare`'s `from` takes
/// render's answer's `{exact, seconds}`, refused where its time is.
/// Each render is a draft, cancelled once answered: what the saved pair
/// renders, `compare` and `look` from it, is
/// `compare_and_look_of_a_project_start_at_its_saved_in`, in the heavy
/// set (the review's seventh finding).
#[test]
fn a_render_without_a_range_takes_the_saved_in_and_out() {
    let dir = TempDir::new("saved");
    let tools = dir.tools();
    let edit = |edits: Value| {
        ok(
            &tools,
            "edit",
            json!({"file": dir.project(), "edits": edits}),
        )
    };
    let set = |range: Value| edit(json!([{"op": "set_range", "sequence": 2, "range": range}]));
    let draft = |name: &str, range: Option<Value>| {
        let mut a = dir.render(name);
        a["draft"] = json!(true);
        if let Some(r) = range {
            a["range"] = r;
        }
        let r = ok(&tools, "render", a);
        let j = ok(&tools, "job", json!({"job": r["job"], "cancel": true}));
        assert!(j["state"] == "cancelled" || j["state"] == "done", "{j}");
        r
    };

    // One clip: its trim, whatever is saved, and both calls say so.
    let e = set(json!({"start": "10f", "end": "16f"}));
    assert!(warned(&e, "sequence_marks_unused"), "{e}");
    let r = draft("one.mp4", None);
    assert_eq!(r["frames"], 60, "{r}");
    assert!(r.get("range").is_none(), "{r}");
    assert!(warned(&r, "saved_range_unused"), "{r}");

    // Two clips: the saved range.
    let e = edit(json!([{"op": "razor", "at": "30f", "tracks": [3]}]));
    assert!(!warned(&e, "sequence_marks_unused"), "{e}");
    let r = draft("saved.mp4", None);
    assert_eq!(r["frames"], 6, "{r}");
    assert_eq!(r["range"]["saved"], true, "{r}");
    assert_eq!(r["range"]["from"]["exact"], "1/3", "{r}");
    assert!(!warned(&r, "saved_range_unused"), "{r}");
    let all = draft("all.mp4", Some(json!({})));
    assert_eq!(all["frames"], 60, "{all}");
    assert!(!warned(&all, "saved_range_unused"), "{all}");
    // compare's `from` as the answer gives it, refused at its own name
    // before anything is rendered.
    let e = refused(
        &tools,
        "compare",
        json!({"file": dir.path("clip.mp4"), "against_project": dir.project(),
               "from": {"exact": "-1/3", "seconds": -0.333}}),
    );
    assert_eq!(e.argument.as_deref(), Some("from.exact"), "{e:?}");

    // An In past the end: all of it, and why.
    set(json!({"start": "70f"}));
    let r = draft("past.mp4", None);
    assert_eq!(r["frames"], 60, "{r}");
    assert!(warned(&r, "saved_range_unused"), "{r}");
}

/// Whether `v`'s warnings hold one of `code`.
fn warned(v: &Value, code: &str) -> bool {
    v["warnings"]
        .as_array()
        .is_some_and(|w| w.iter().any(|w| w["code"] == code))
}

/// `compare` and `look` of a project follow the saved range as `render`
/// does (M5.9, D130; the M5.9 review's third finding), on the file cut
/// in two at 30f with its In at 10f and Out at 16f: the render of the
/// saved pair, compared against the project without `from` and with the
/// answer's `range.from` as it came, starts where the render did and is
/// above the export's floor; `look`'s time 0 is the saved In's frame.
/// Control: compared from the sequence's start, the render is under the
/// floor. In the heavy set: a render waited for, three compares and a
/// look, some 4 s (the review's seventh finding).
#[test]
fn compare_and_look_of_a_project_start_at_its_saved_in() {
    let dir = TempDir::new("saved-compare");
    let tools = dir.tools();
    ok(
        &tools,
        "edit",
        json!({"file": dir.project(), "edits": [
            {"op": "razor", "at": "30f", "tracks": [3]},
            {"op": "set_range", "sequence": 2, "range": {"start": "10f", "end": "16f"}},
        ]}),
    );
    let mut a = dir.render("saved.mp4");
    a["draft"] = json!(true);
    let r = ok(&tools, "render", a);
    assert_eq!(r["frames"], 6, "{r}");
    let done = ok(&tools, "job", json!({"job": r["job"], "wait": 40}));
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["report"]["frames"], 6, "{done}");
    let out = dir.path("saved.mp4");
    let compare = |from: Option<Value>| {
        let mut a = json!({"file": out, "against_project": dir.project(), "count": 1});
        if let Some(f) = from {
            a["from"] = f;
        }
        let c = ok(&tools, "compare", a);
        let worst = &c["worst"]["psnr"]["psnr"];
        let db = match worst {
            Value::String(s) if s == "inf" => f64::INFINITY,
            v => v.as_f64().unwrap_or_else(|| panic!("a PSNR: {c}")),
        };
        (c, db)
    };
    // PLAN's floor for a render against its project.
    const FLOOR: f64 = 40.0;
    for (what, from) in [
        ("without from", None),
        (
            "from the answer's range.from",
            Some(r["range"]["from"].clone()),
        ),
    ] {
        let (c, db) = compare(from);
        assert_eq!(c["against"]["from"]["exact"], "1/3", "{what}: {c}");
        assert!(db >= FLOOR, "{what}: {db} dB: {c}");
    }
    let (_, wrong) = compare(Some(json!("0")));
    must_fail(
        "the render compared from the sequence's start",
        wrong >= FLOOR,
    );
    let l = ok(
        &tools,
        "look",
        json!({"project": dir.project(), "times": ["0"], "size": 256, "format": "png"}),
    );
    assert_eq!(l["tiles"][0]["source"]["frame"], 10, "{l}");
}

#[test]
fn a_render_reads_the_media_the_project_was_made_with() {
    let dir = TempDir::new("media");
    let tools = dir.tools();
    let clip = dir.path("clip.mp4");
    let held = dir.path("held.mp4");
    std::fs::rename(&clip, &held).unwrap();
    let e = refused(&tools, "render", dir.render("out.mp4"));
    assert_eq!(e.code, codes::MEDIA_MISSING, "{e:?}");
    assert_eq!(e.argument.as_deref(), Some("project"));

    // The same size, another first MiB.
    let mut bytes = std::fs::read(&held).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0xff;
    std::fs::write(&clip, &bytes).unwrap();
    let e = refused(&tools, "render", dir.render("out.mp4"));
    assert_eq!(e.code, codes::MEDIA_CHANGED, "{e:?}");
    assert!(e.message.contains("first MiB"), "{e:?}");

    std::fs::write(&clip, &bytes[..mid]).unwrap();
    let e = refused(&tools, "render", dir.render("out.mp4"));
    assert_eq!(e.code, codes::MEDIA_CHANGED, "{e:?}");
    assert!(e.message.contains("size"), "{e:?}");
    assert!(!dir.path("out.mp4").exists());
}

/// A link put at a waiting render's name isn't followed: the render
/// fails `output_exists`, and nothing reaches the link's target.
#[test]
fn a_link_planted_at_a_queued_renders_name_is_not_followed() {
    let dir = TempDir::new("link");
    let tools = dir.tools();
    let first = ok(&tools, "render", dir.render("first.mp4"));
    until(&tools, &first["job"], Duration::from_secs(30), running);
    let mut a = dir.render("second.mp4");
    a["draft"] = json!(true);
    a["range"] = json!({"to": "3f"});
    let second = ok(&tools, "render", a);
    let elsewhere =
        std::env::temp_dir().join(format!("render-elsewhere-{}.mp4", std::process::id()));
    std::os::unix::fs::symlink(&elsewhere, dir.path("second.mp4")).unwrap();
    ok(&tools, "job", json!({"job": first["job"], "cancel": true}));
    let j = ok(&tools, "job", json!({"job": second["job"], "wait": 40}));
    assert_eq!(j["state"], "failed", "{j}");
    assert_eq!(j["error"]["code"], codes::OUTPUT_EXISTS, "{j}");
    assert!(!elsewhere.exists());
    assert!(
        std::fs::symlink_metadata(dir.path("second.mp4"))
            .unwrap()
            .file_type()
            .is_symlink()
    );
}

#[test]
fn spherecut_call_refuses_render_and_job() {
    let dir = TempDir::new("call");
    for tool in ["render", "job"] {
        let roots = Roots::new(std::slice::from_ref(&dir.0), Some(&dir.0)).unwrap();
        let cx = CallCx::standalone(Instant::now() + Duration::from_secs(5));
        let e = spherecut_agent::call(
            tool,
            dir.render("out.mp4"),
            spherecut_agent::Options::new(roots),
            &cx,
        )
        .unwrap_err();
        assert_eq!(e.code, codes::BAD_ARGUMENT, "{e:?}");
        assert_eq!(e.argument.as_deref(), Some("tool"));
        assert!(e.next.unwrap().contains("spherecut render"));
    }
}

/// F053 (M3 plan amendment 7): a render names the file the kernel
/// opened, never the path as the agent wrote it. In the write root, a
/// folder `a/b`, a link `link -> a/b`, and a stale file at `x.mp4`, a
/// copy of the clip: `link/../x.mp4` opens `a/x.mp4`, since the link
/// resolves before its `..`. The render's answer, the job and its report
/// name `a/x.mp4`; the file there is the render's (its draft size and 3
/// frames, not the clip's 512×256 and 60); the job's check read it and
/// passes, where the stale clip, 2:1 under a flat 16:9 target, would
/// fail; and the stale `x.mp4` is as it was. Control: the same check of
/// the lexical path, `x.mp4`, which must fail.
#[test]
fn a_render_reports_the_path_the_kernel_opened() {
    let began = Instant::now();
    let dir = TempDir::new("kernel");
    let tools = dir.tools();
    std::fs::create_dir_all(dir.path("a/b")).unwrap();
    std::os::unix::fs::symlink("a/b", dir.path("link")).unwrap();
    let stale = dir.path("x.mp4");
    std::fs::copy(dir.path("clip.mp4"), &stale).unwrap();
    let was = std::fs::read(&stale).unwrap();
    let r = ok(
        &tools,
        "render",
        json!({
            "project": dir.project(),
            "output": dir.path("link/../x.mp4"),
            "draft": true,
            "range": {"to": "3f"},
        }),
    );
    let done = ok(&tools, "job", json!({"job": r["job"], "wait": 40}));
    assert_eq!(done["state"], "done", "{done}");
    eprintln!(
        "render answered {}, the job {} and its report {}; the check's pass {}",
        r["output"], done["output"], done["report"]["file"], done["check"]["pass"]
    );
    // The file the render wrote, as each answer names it, and its probe:
    // the render's size and frames.
    let wrote = |named: &Path| -> Result<(), String> {
        let said = [
            ("render's output", &r["output"]),
            ("the job's output", &done["output"]),
            ("the report's file", &done["report"]["file"]),
        ];
        for (what, v) in said {
            if v.as_str().map(Path::new) != Some(named) {
                return Err(format!("{what} is {v}, not {}", named.display()));
            }
        }
        let report = spherecut_media::probe::probe(named).map_err(|e| e.to_string())?;
        let video = report
            .streams
            .iter()
            .find_map(|s| s.video.as_ref().map(|v| (s, v)))
            .ok_or("no video stream")?;
        let shape = (
            json!([video.1.width, video.1.height]),
            video.0.frames.unwrap_or(-1),
        );
        if shape != (r["size"].clone(), 3) {
            return Err(format!(
                "{} is {shape:?}, not the render's {} and 3 frames",
                named.display(),
                r["size"]
            ));
        }
        Ok(())
    };
    wrote(&dir.path("a/x.mp4")).unwrap();
    assert_eq!(done["check"]["pass"], true, "{}", done["check"]);
    assert_eq!(std::fs::read(&stale).unwrap(), was, "the stale x.mp4");
    spherecut_testkit::control::must_fail("the lexical path", wrote(&stale));
    eprintln!(
        "a_render_reports_the_path_the_kernel_opened: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

// Rung 4 end to end (M3 plan 4.2's rung 4; 22.1's M3.11 row).

/// export's `RUNG4_FLAT_X264` (crates/export/tests/common/mod.rs): rung
/// 4's floor for 11.5's fixture's Fixed project flat, 1080 × 1080 on a
/// side seam, in libx264, luma PSNR then SSIM of the worst frame.
const RUNG4_FLAT_X264: (f64, f64) = (45.0, 0.9937);

/// export's `RUNG4_360_X265`: the Fixed project 360, 3840 × 1920, in
/// libx265.
const RUNG4_360_X265: (f64, f64) = (46.5, 0.994);

/// Unit (d)'s share of M3 plan 19.6's "export parity and controls ≤ 15
/// s (M3.11)" row for the CLI's and agents' rung 4 end-to-end tests
/// together, in seconds: printed against, never enforced. Both tests
/// are in xtask's heavy set since the M3.11 fix round, so the share is
/// spent in `cargo xtask check --merge`, not in every check.
const RUNG4_SHARE_S: f64 = 1.0;

/// 11.5's fixture's Fixed project (`f.fixed`) exporting `output` in
/// `codec` at High quality through the software encoder without audio,
/// as export's rung 4 cells export it: a flat one with its first key
/// turned 90° in yaw onto the side seam (the fixture's view sees one
/// lens), and with the media's tune set to `tune` (`Edit::SetStitch`)
/// when one is given. Saved at `dir/name`; the project as saved and
/// loaded again.
fn rung4_project(
    f: &StitchFixture,
    dir: &Path,
    name: &str,
    output: Output,
    codec: Codec,
    tune: Option<Tune>,
) -> (PathBuf, Project) {
    let mut p = f.fixed.clone();
    let (sequence, media) = (p.the_sequence().id, p.the_clip().media);
    let mut edits = vec![
        Edit::SetOutput { sequence, output },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec,
                quality: Quality::High,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
    ];
    if matches!(output, Output::Flat { .. }) {
        let first = p
            .the_clip()
            .view
            .orientation
            .keys
            .first()
            .expect("a key")
            .clone();
        let Orient::View(o) = first.value else {
            panic!("the first key is an aim");
        };
        let y = o.ypr();
        let turned = Orientation::from_ypr(Ypr::new(
            y.yaw + std::f64::consts::FRAC_PI_2,
            y.pitch,
            y.roll,
        ))
        .unwrap();
        edits.push(Edit::SetKey {
            key: first.id,
            at: None,
            value: Some(AnyValue::Orientation(Orient::View(turned))),
            ease: None,
            spin: None,
        });
    }
    if let Some(tune) = tune {
        edits.push(Edit::SetStitch {
            media,
            tune: Some(tune),
            gains: None,
            profile: None,
        });
    }
    p.apply(&edits).unwrap();
    let path = dir.join(name);
    file::save(&p, &path).unwrap();
    let loaded = file::load(&path).unwrap();
    (path, loaded)
}

/// The library's export of `project` to `out`: `ExportJob::new` of it on
/// lavapipe, decoded in software, run through `Export::start` and `wait`.
fn library_export(project: &Project, out: &Path) -> spherecut_export::Report {
    let gpu = Gpu::headless(&AdapterChoice::Cpu).unwrap();
    let mut job = ExportJob::new(project.clone(), out, gpu);
    job.decoder = Decoder::Software;
    let mut e = Export::start(job).unwrap();
    e.wait(Duration::from_secs(600))
        .expect("the library's export ends")
        .unwrap()
}

/// One decoded frame's luma plane: its size, its bits a sample, and its
/// samples' bytes row after row with no padding, two a sample (little
/// endian) past 8 bits.
struct Luma {
    width: usize,
    height: usize,
    bits: u8,
    bytes: Vec<u8>,
}

impl Luma {
    /// The samples in unit scale.
    fn unit(&self) -> Vec<f64> {
        let max = f64::from((1u32 << self.bits) - 1);
        match self.bits {
            8 => self.bytes.iter().map(|&v| f64::from(v) / max).collect(),
            _ => self
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| f64::from(u16::from_le_bytes([v[0], v[1]])) / max)
                .collect(),
        }
    }
}

/// Every frame's luma of the 8-bit or 10-bit file at `path`, from its
/// start, decoded by FfmpegBackend's own decoder in software.
fn file_luma(path: &Path) -> Vec<Luma> {
    let mut d = FfmpegBackend::new()
        .open_video(path, &VideoRequest::default())
        .unwrap();
    let stop = StopToken::never();
    let SeekOutcome::Frame { frame, .. } = d.seek(Time::ZERO, SeekMode::Exact, &stop).unwrap()
    else {
        panic!("the seek stopped");
    };
    let mut frames = vec![frame];
    while let NextFrame::Frame(f) = d.next_frame(&stop).unwrap() {
        frames.push(f);
    }
    frames
        .iter()
        .map(|f| {
            let p = f.plane(0).unwrap();
            let (width, height) = (p.width as usize, p.height as usize);
            let bits = f.layout().bit_depth;
            let row = width * if bits > 8 { 2 } else { 1 };
            let mut bytes = Vec::with_capacity(row * height);
            for y in 0..height {
                bytes.extend_from_slice(&p.bytes[y * p.stride..][..row]);
            }
            Luma {
                width,
                height,
                bits,
                bytes,
            }
        })
        .collect()
}

/// Whether the file at `got`, a surface's export, is the library's
/// export at `want` within `floor` (rung 4's for the cell, PSNR then
/// SSIM), as export's rung 4 measures a cell: each frame's luma PSNR and
/// SSIM, every frame's printed under `what`, and the worst frame's held
/// to the floor, both. A frame whose luma is the library's byte for byte
/// is at an infinite PSNR and an SSIM of 1, which it is said to be
/// without measuring. The two files must have as many frames, of one
/// size and depth. Decoded, and each frame measured, on threads of their
/// own. The worst frame's numbers, or what it misses.
fn matches_library(
    what: &str,
    got: &Path,
    want: &Path,
    floor: (f64, f64),
) -> Result<(f64, f64), String> {
    let began = std::time::Instant::now();
    let (got, want) = std::thread::scope(|s| {
        let a = s.spawn(|| file_luma(got));
        let b = s.spawn(|| file_luma(want));
        (a.join().unwrap(), b.join().unwrap())
    });
    if got.len() != want.len() {
        return Err(format!(
            "{} frames against the library's {}",
            got.len(),
            want.len()
        ));
    }
    for (n, (a, b)) in got.iter().zip(&want).enumerate() {
        if (a.width, a.height, a.bits) != (b.width, b.height, b.bits) {
            return Err(format!(
                "frame {n} is {}x{} at {} bits, the library's {}x{} at {}",
                a.width, a.height, a.bits, b.width, b.height, b.bits
            ));
        }
    }
    // Each frame that differs is measured on a thread of its own, as many
    // at once as the machine has cores.
    let at_once = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut measured = Vec::with_capacity(got.len());
    for (a, b) in got.chunks(at_once).zip(want.chunks(at_once)) {
        measured.extend(std::thread::scope(|s| {
            let each: Vec<_> = a
                .iter()
                .zip(b)
                .map(|(a, b)| s.spawn(move || (a.bytes != b.bytes).then(|| luma_psnr_ssim(a, b))))
                .collect();
            each.into_iter()
                .map(|t| t.join().unwrap())
                .collect::<Vec<_>>()
        }));
    }
    let mut worst = (f64::INFINITY, 1.0f64);
    for (n, m) in measured.into_iter().enumerate() {
        let Some(m) = m else {
            eprintln!("{what}: frame {n}: its luma the library's byte for byte");
            continue;
        };
        eprintln!(
            "{what}: frame {n}: luma PSNR {:.2} dB, SSIM {:.5} against the library's",
            m.0, m.1
        );
        worst = (worst.0.min(m.0), worst.1.min(m.1));
    }
    eprintln!(
        "{what}: {} frames, the worst {:.2} dB, {:.5}; the floor {} dB, {}; decoded and measured \
         in {:.3} s",
        got.len(),
        worst.0,
        worst.1,
        floor.0,
        floor.1,
        began.elapsed().as_secs_f64()
    );
    match (worst.0 >= floor.0, worst.1 >= floor.1) {
        (true, true) => Ok(worst),
        (false, true) => Err(format!("PSNR {:.2} < {}", worst.0, floor.0)),
        (true, false) => Err(format!("SSIM {:.5} < {}", worst.1, floor.1)),
        (false, false) => Err(format!(
            "PSNR {:.2} < {} and SSIM {:.5} < {}",
            worst.0, floor.0, worst.1, floor.1
        )),
    }
}

/// Two frames' luma PSNR and SSIM, of one size and depth, in unit scale.
fn luma_psnr_ssim(a: &Luma, b: &Luma) -> (f64, f64) {
    let (la, lb) = (a.unit(), b.unit());
    let plane = |data| Plane {
        width: a.width,
        height: a.height,
        data,
    };
    let (pa, pb) = (plane(&la[..]), plane(&lb[..]));
    (psnr_plane(pa, pb).unwrap(), ssim_plane(pa, pb).unwrap())
}

/// An agent's render of the project at `p` to `out`, through the tools
/// `render` and `job`, followed to its end: done, its check passed.
fn agents_render(tools: &Spherecut, p: &Path, out: &Path) -> Value {
    let r = ok(tools, "render", json!({"project": p, "output": out}));
    let done = until(tools, &r["job"], Duration::from_secs(600), |j| {
        !matches!(
            j["state"].as_str(),
            Some("queued" | "running" | "finishing")
        )
    });
    assert_eq!(done["state"], "done", "{done}");
    assert_eq!(done["check"]["pass"], true, "{}", done["check"]);
    done
}

/// Rung 4 from an agent's render (M3 plan 4.2's rung 4, end to end):
/// 11.5's fixture's Fixed project, saved as [`rung4_project`] makes it,
/// rendered through the tools `render` and `job` on lavapipe (the
/// render's own decoder choice, which decodes in software here), flat
/// 1080 × 1080 on the side seam in libx264, then 360 at 3840 × 1920 in
/// libx265: each file is within its cell's rung 4 floor
/// (`RUNG4_FLAT_X264`, `RUNG4_360_X265`) of the library's export of the
/// same project, loaded from the file the render read
/// ([`matches_library`]). Export's tests/stitched.rs holds the library's
/// export to the reference rig.
///
/// Controls: the flat render and the 360 render of the project with the
/// media's tune set to `Tune::default()` in the saved project
/// (`Edit::SetStitch`), each given to the same check against the
/// library's export of the tuned project, must miss. Rung 4's other
/// controls are export's tests/stitched.rs's, on the library's export,
/// and aren't repeated.
///
/// In xtask's heavy set by its name (`xtask/src/heavy.rs`, Pat's choice
/// of 2026-12-01, DECISIONS D60): `cargo xtask check` skips it, and
/// `cargo xtask check --merge`, before every push to main, and `cargo
/// xtask heavy` run it.
#[test]
fn rung4_from_an_agents_render_matches_the_library_export() {
    let began = Instant::now();
    let root =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("render-rung4-{}", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(&root).unwrap();
    let dir = TempDir(root);
    let tools = dir.tools();
    let f = stitch_fixture(&dir.path("fixture")).unwrap();
    let flat = Output::Flat {
        aspect: Aspect::Square,
        short_side: 1080,
    };
    let sphere = Output::Equirect {
        width: 3840,
        orientation: Orientation::IDENTITY,
    };
    let cells = [
        ("flat", flat, Codec::H264, RUNG4_FLAT_X264),
        ("360", sphere, Codec::Hevc, RUNG4_360_X265),
    ];
    let mut libraries = Vec::new();
    for (name, output, codec, floor) in cells {
        let (p, project) = rung4_project(
            &f,
            &dir.0,
            &format!("{name}.spherecut"),
            output,
            codec,
            None,
        );
        let out = dir.path(&format!("{name}.mp4"));
        let since = Instant::now();
        let done = agents_render(&tools, &p, &out);
        let rendered = since.elapsed().as_secs_f64();
        let library = dir.path(&format!("{name}-library.mp4"));
        let since = Instant::now();
        library_export(&project, &library);
        eprintln!(
            "the {name} cell: the agent's render {rendered:.3} s, {} frames; the library's export \
             {:.3} s",
            done["report"]["frames"],
            since.elapsed().as_secs_f64()
        );
        let worst =
            matches_library(&format!("the agent's {name} file"), &out, &library, floor).unwrap();
        eprintln!("the agent's {name} file: the worst frame {worst:?}");
        libraries.push(library);
    }

    // Controls: each cell under Tune::default().
    for ((name, output, codec, floor), library) in cells.into_iter().zip(&libraries) {
        let (p, _) = rung4_project(
            &f,
            &dir.0,
            &format!("{name}-default-tune.spherecut"),
            output,
            codec,
            Some(Tune::default()),
        );
        let out = dir.path(&format!("{name}-default-tune.mp4"));
        agents_render(&tools, &p, &out);
        let why = must_fail(
            &format!("the agent's {name} file under Tune::default() matches the library's"),
            matches_library(
                &format!("the agent's {name} file under Tune::default()"),
                &out,
                library,
                floor,
            ),
        );
        eprintln!("the {name} Tune::default() control: {why}");
    }
    eprintln!(
        "rung4_from_an_agents_render_matches_the_library_export: {:.3} s against M3 plan 19.6's \
         \"export parity and controls ≤ 15 s (M3.11)\", of unit (d)'s {RUNG4_SHARE_S} s for the \
         CLI's and agents' rung 4 tests together",
        began.elapsed().as_secs_f64()
    );
}

/// The project at `dir/name`: `trip.spherecut`'s with `b.mp4` added, made
/// a sequence of three clips of two files and a gap at 30 fps, flat
/// 1080 × 1080 at the high preset in software without audio: the clip's
/// frames 0 to 4 at 0, `b.mp4`'s from `b_from` for 5 frames at frame 5, a
/// gap of 3 frames, then the clip's 20 to 23 at frame 13; 17 frames.
fn sequence_project(dir: &TempDir, name: &str, b_from: i64) -> (PathBuf, Project) {
    let r = FrameRate::FPS_30;
    let at = |n: i64| r.frame_to_time(n).unwrap();
    let mut p = file::load(&dir.project()).unwrap();
    let (sequence, track, first) = (
        p.the_sequence().id,
        p.the_sequence().tracks[0].id,
        p.the_clip().clone(),
    );
    let b = p
        .media()
        .iter()
        .find(|m| m.path == dir.path("b.mp4"))
        .unwrap()
        .id;
    let mut view = first.view.clone();
    for k in &mut view.orientation.keys {
        k.id = KeyId::NEW;
    }
    for k in &mut view.fov.keys {
        k.id = KeyId::NEW;
    }
    for k in &mut view.projection.keys {
        k.id = KeyId::NEW;
    }
    let clip = |media, from: i64, frames: i64, start: i64| Clip {
        id: ClipId::NEW,
        media,
        source: Range {
            start: at(from),
            end: at(from + frames),
        },
        at: at(start),
        markers: Vec::new(),
        view: view.clone(),
        link: None,
        audio: ClipAudio::ON,
    };
    p.apply(&[
        Edit::SetOutput {
            sequence,
            output: Output::Flat {
                aspect: Aspect::Square,
                short_side: 1080,
            },
        },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec: Codec::H264,
                quality: Quality::High,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
        Edit::SetClip {
            clip: first.id,
            track: None,
            at: None,
            start: None,
            end: Some(at(5)),
            audio: None,
        },
        Edit::AddClip {
            track,
            clip: clip(b, b_from, 5, 5),
        },
        Edit::AddClip {
            track,
            clip: clip(first.media, 20, 4, 13),
        },
    ])
    .unwrap();
    let path = dir.path(name);
    file::save(&p, &path).unwrap();
    let loaded = file::load(&path).unwrap();
    (path, loaded)
}

/// The floors an agent's render of a sequence meets against the
/// library's export of the same project: luma PSNR, then SSIM, of the
/// worst frame. Not equal bytes: libx264 under the export's rate cap
/// with frame threads makes rate choices that hang on its threads'
/// timing (D86, part 2), and with this binary's tests running side by
/// side one frame of the two files read 60.1 dB (M5.8). A clip a frame
/// late in its file reads about 23.6 dB, far under.
const SEQUENCE_FLOORS: (f64, f64) = (45.0, 0.99);

/// The floors a range's frames meet against the same frames of the
/// whole render, each encoded apart at the high preset: luma PSNR, then
/// SSIM, of the worst frame.
const RANGE_FLOORS: (f64, f64) = (40.0, 0.98);

/// An agent's render of a sequence (M5.2): three clips of two files and
/// a gap, added through `edit` and saved, rendered through `render` and
/// `job` to 17 frames, its check passed, the library's export of the same
/// project within [`SEQUENCE_FLOORS`] ([`matches_library`]); a range
/// is the sequence's frames, across the gap, and one past the
/// sequence's end is refused.
///
/// Control: the file given to the same check against the library's
/// export of the project with `b.mp4`'s clip a frame late in its file
/// misses. Some 12 s here, so in xtask's heavy set by its name
/// (`xtask/src/heavy.rs`, `Why::Cost`).
#[test]
fn an_agents_render_of_a_sequence_is_the_librarys_export() {
    let began = Instant::now();
    let dir = TempDir::new("sequence");
    let tools = dir.tools();
    let spec = Spec {
        name: "b".into(),
        width: 384,
        height: 192,
        frames: 30,
        spherical: true,
        ..Spec::default()
    };
    media::write(&spec, &dir.0).unwrap();
    ok(
        &tools,
        "edit",
        json!({"file": dir.project(), "edits": [{"op": "add_media", "path": dir.path("b.mp4")}]}),
    );
    let (p, project) = sequence_project(&dir, "seq.spherecut", 10);
    let out = dir.path("seq.mp4");
    let done = agents_render(&tools, &p, &out);
    assert_eq!(done["report"]["frames"], 17, "{done}");
    let library = dir.path("seq-library.mp4");
    library_export(&project, &library);
    matches_library("the agent's sequence", &out, &library, SEQUENCE_FLOORS).unwrap();

    // A range is the sequence's: frames 8 to 14, the gap's among them.
    let r = ok(
        &tools,
        "render",
        json!({"project": p, "output": dir.path("part.mp4"), "range": {"from": "8f", "to": "15f"}}),
    );
    assert_eq!(r["frames"], 7, "{r}");
    let part = ok(&tools, "job", json!({"job": r["job"], "wait": 40}));
    assert_eq!(part["state"], "done", "{part}");
    // Its frames are the whole render's 8 to 14 (the M5.2 review's eighth
    // finding: a count alone didn't say which), each encoded apart, so
    // within an encode's loss; a frame later they miss.
    let (whole, got) = (file_luma(&out), file_luma(&dir.path("part.mp4")));
    assert_eq!(got.len(), 7);
    let worst_from = |first: usize| {
        got.iter()
            .enumerate()
            .map(|(k, a)| luma_psnr_ssim(a, &whole[first + k]))
            .fold((f64::INFINITY, 1.0f64), |w, m| (w.0.min(m.0), w.1.min(m.1)))
    };
    let same = |w: (f64, f64)| w.0 >= RANGE_FLOORS.0 && w.1 >= RANGE_FLOORS.1;
    let at_8 = worst_from(8);
    eprintln!("the range against the whole's frames 8 to 14: worst {at_8:?}");
    assert!(same(at_8), "{at_8:?}");
    let at_9 = worst_from(9);
    eprintln!("control, against frames 9 to 15: worst {at_9:?}");
    must_fail("the range's frames as the whole's from frame 9", same(at_9));
    let e = refused(
        &tools,
        "render",
        json!({"project": p, "output": dir.path("no.mp4"), "range": {"from": "18f"}}),
    );
    assert_eq!(e.code, codes::OUT_OF_RANGE, "{e:?}");
    assert_eq!(e.argument.as_deref(), Some("range.from"), "{e:?}");

    // Control: the library's export of the project with b.mp4's clip a
    // frame late.
    let (_, late) = sequence_project(&dir, "late.spherecut", 11);
    let late_library = dir.path("late-library.mp4");
    library_export(&late, &late_library);
    let why = must_fail(
        "the agent's sequence matches the library's export of the late project",
        matches_library(
            "the agent's sequence against the late project's",
            &out,
            &late_library,
            SEQUENCE_FLOORS,
        ),
    );
    eprintln!("the late control: {why}");
    eprintln!(
        "an_agents_render_of_a_sequence_is_the_librarys_export: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// `p` with the edits `plan` makes of it applied, and the ids `apply`
/// gave the clips they added, in order.
fn apply_plan(
    p: &mut Project,
    plan: impl FnOnce(&Project) -> Result<Planned, Problem>,
) -> Vec<ClipId> {
    let planned = plan(p).unwrap();
    let applied = p.apply(&planned.edits).unwrap();
    applied
        .edits
        .iter()
        .filter_map(|e| match e {
            Edit::AddClip { clip, .. } => Some(clip.id),
            _ => None,
        })
        .collect()
}

/// `trip.spherecut` as `base` holds it, cut with core's timeline
/// functions as the agent cuts it in [`an_agents_cut_renders_as_the_library_exports_it`],
/// `b.mp4` (media `b`) laid from its frame `b_from`: flat 1080 × 1080 at
/// the high preset in software without audio; razors at frames 5, 8, 20
/// and 24; a ripple delete of frames 8 to 20, lifts of frames 5 to 8 and
/// of 24 on; then `b.mp4`'s 5 frames inserted at frame 5. Saved at
/// `dir/name` and loaded again.
fn cut_by_core(
    dir: &TempDir,
    base: &Project,
    b: spherecut_core::project::MediaId,
    b_from: i64,
    name: &str,
) -> (PathBuf, Project) {
    let r = FrameRate::FPS_30;
    let at = |n: i64| r.frame_to_time(n).unwrap();
    let mut p = base.clone();
    let (sequence, track) = (p.the_sequence().id, p.the_sequence().tracks[0].id);
    p.apply(&[
        Edit::SetOutput {
            sequence,
            output: Output::Flat {
                aspect: Aspect::Square,
                short_side: 1080,
            },
        },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec: Codec::H264,
                quality: Quality::High,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
    ])
    .unwrap();
    let mut halves = Vec::new();
    for n in [5, 8, 20, 24] {
        let made = apply_plan(&mut p, |p| timeline::razor(p, at(n), &[track]));
        halves.push(made[0]);
    }
    let [from_5, from_8, _, from_24] = halves[..] else {
        panic!("{halves:?}");
    };
    apply_plan(&mut p, |p| timeline::ripple_delete(p, &[from_8], true));
    apply_plan(&mut p, |p| timeline::lift(p, &[from_5], true));
    apply_plan(&mut p, |p| timeline::lift(p, &[from_24], true));
    let cut = Cut {
        clip: Clip {
            id: ClipId::NEW,
            media: b,
            source: Range {
                start: at(b_from),
                end: at(b_from + 5),
            },
            at: Time::ZERO,
            markers: Vec::new(),
            view: INITIAL_VIEW.anim(at(b_from)),
            link: None,
            audio: ClipAudio::ON,
        },
        audio: None,
    };
    apply_plan(&mut p, |p| timeline::insert(p, track, at(5), &cut));
    let path = dir.path(name);
    file::save(&p, &path).unwrap();
    let loaded = file::load(&path).unwrap();
    (path, loaded)
}

/// An agent cuts a film through `edit` (M5.3): `trip.spherecut`'s clip
/// razored at frames 5, 8, 20 and 24 in one call, then in another a
/// ripple delete, two lifts and an insert of `b.mp4`'s frames 10 to 14
/// at frame 5, each naming the clips the razors' ids gave: three clips
/// of two files and a gap of 3 frames, 17 frames. The saved project is
/// core's timeline functions' of the same operations, and the agent's
/// `render` of it is the library's export of that project within
/// [`SEQUENCE_FLOORS`] ([`matches_library`]).
///
/// Control: the file given to the same check against the library's
/// export of the project with `b.mp4` laid a frame later in its file
/// misses. Some 10 s here, so in xtask's heavy set by its name
/// (`xtask/src/heavy.rs`, `Why::Cost`).
#[test]
fn an_agents_cut_renders_as_the_library_exports_it() {
    let began = Instant::now();
    let dir = TempDir::new("cut");
    let tools = dir.tools();
    let spec = Spec {
        name: "b".into(),
        width: 384,
        height: 192,
        frames: 30,
        spherical: true,
        ..Spec::default()
    };
    media::write(&spec, &dir.0).unwrap();
    let p = dir.project();
    let r = ok(
        &tools,
        "edit",
        json!({"file": p, "edits": [{"op": "add_media", "path": dir.path("b.mp4")}]}),
    );
    let b = r["ids"][0]["ids"][0].as_u64().unwrap();
    let base = file::load(&p).unwrap();
    let r = ok(
        &tools,
        "edit",
        json!({"file": p, "label": "Cut", "edits": [
            {"op": "set_output", "sequence": 2,
             "output": {"kind": "flat", "aspect": "1:1", "short_side": 1080}},
            {"op": "set_export", "sequence": 2, "export": {"codec": "h264", "quality": "high",
             "encoder": "software", "audio": "none", "motion_blur": false}},
            {"op": "razor", "at": "5f"},
            {"op": "razor", "at": "8f"},
            {"op": "razor", "at": "20f"},
            {"op": "razor", "at": "24f"},
        ]}),
    );
    let half = |edit: usize| -> u64 {
        let entry = r["ids"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["edit"] == edit)
            .unwrap_or_else(|| panic!("edit {edit}: {r}"));
        entry["ids"][0].as_u64().unwrap()
    };
    let (from_5, from_8, from_24) = (half(2), half(3), half(5));
    let r = ok(
        &tools,
        "edit",
        json!({"file": p, "edits": [
            {"op": "ripple_delete", "clips": [from_8]},
            {"op": "lift", "clips": [from_5]},
            {"op": "lift", "clips": [from_24]},
            {"op": "insert", "track": 3, "at": "5f", "media": b,
             "source": {"start": "10f", "end": "15f"}},
        ]}),
    );
    assert_eq!(r["ids"][0]["edit"], 3, "{r}");
    let (_, library_project) = cut_by_core(
        &dir,
        &base,
        spherecut_core::project::MediaId(b),
        10,
        "core.spherecut",
    );
    let agents = file::load(&p).unwrap();
    assert!(
        agents.same_content(&library_project),
        "the agent's cut isn't core's: {:?}",
        agents.the_sequence().tracks
    );
    let clips: Vec<(i64, i64)> = agents
        .clips()
        .map(|c| {
            let frame = |t: Time| {
                FrameRate::FPS_30
                    .time_to_frame(t, Rounding::Nearest)
                    .unwrap()
            };
            (frame(c.at), frame(c.end()))
        })
        .collect();
    assert_eq!(clips, [(0, 5), (5, 10), (13, 17)], "three clips and a gap");

    let out = dir.path("cut.mp4");
    let done = agents_render(&tools, &p, &out);
    assert_eq!(done["report"]["frames"], 17, "{done}");
    let library = dir.path("cut-library.mp4");
    library_export(&library_project, &library);
    matches_library("the agent's cut", &out, &library, SEQUENCE_FLOORS).unwrap();

    // Control: b.mp4 a frame later in its file.
    let (_, late) = cut_by_core(
        &dir,
        &base,
        spherecut_core::project::MediaId(b),
        11,
        "late.spherecut",
    );
    let late_library = dir.path("late-library.mp4");
    library_export(&late, &late_library);
    let why = must_fail(
        "the agent's cut matches the library's export of the late project",
        matches_library(
            "the agent's cut against the late project's",
            &out,
            &late_library,
            SEQUENCE_FLOORS,
        ),
    );
    eprintln!("the late control: {why}");
    eprintln!(
        "an_agents_cut_renders_as_the_library_exports_it: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}
