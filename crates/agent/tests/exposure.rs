//! An agent's Auto exposure match (M3 plan 16; D58, D72): `set_stitch`
//! with `{"mode": "auto"}` and no track answers with a D58 job and
//! decodes nothing inside `edit`; `job` reports on the analysis, waits
//! for it or cancels it; it ends in one "Exposure match" step, or fails
//! `stale_basis` when the tune changed meanwhile; every refusal of the
//! Auto form comes before anything is recorded or saved; and the
//! server's end stops it in time.
//!
//! Its twelve tests: `an_auto_set_stitch_answers_with_a_job_and_decodes_nothing`,
//! `an_auto_analysis_ends_in_one_exposure_match_step`,
//! `a_tune_changed_meanwhile_fails_stale_basis`,
//! `a_cancelled_analysis_records_nothing`,
//! `spherecut_call_refuses_an_auto_set_stitch`,
//! `a_dry_run_auto_starts_nothing`,
//! `job_reports_an_analysis_without_a_check`,
//! `a_whole_or_partial_auto_is_wired_as_before`,
//! `the_input_closing_mid_analysis_ends_the_server_in_time_and_records_nothing`,
//! `a_full_queue_refuses_an_auto_edit_busy_and_saves_nothing`,
//! `an_auto_edit_is_refused_before_anything_is_saved` and
//! `the_summary_marks_a_stale_auto_track`. Unit (c)'s review added two:
//! `a_panicking_analysis_fails_internal_and_the_queue_goes_on` and
//! `an_analysis_over_a_reset_history_says_so`. M3.15's review added two:
//! `a_job_stale_before_it_starts_fails_at_once` and
//! `a_cancel_while_the_project_is_locked_ends_the_job_cancelled`.
//!
//! Each test writes synth's stitch fixture (rung 3's 8-frame `.insv`,
//! 768 on a side, and its Fixed project) into a directory of its own,
//! and prints its time and the binary's so far against [`BUDGET_S`].

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use common::Session;
use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::limits::{CANCEL_WAIT, EXIT_GRACE, QUEUED_RENDERS};
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::tools::Spherecut;
use spherecut_agent::{Options, Roots, ToolError};
use spherecut_core::project::{
    Analysed, By, Gains, MediaId, Project, ProjectFolder, Sampling, Source, file, gains_basis,
};
use spherecut_render::seam::gain;
use spherecut_synth::project::{StitchFixture, stitch_fixture};
use spherecut_testkit::control::must_fail;

/// The binary's budget in seconds, printed beside each test's time and
/// never enforced: the largest of three runs of the binary alone, plus
/// 20 % (as crates/app/tests/estimate_pace.rs sets its own). With its
/// sixteen tests and the lock test's SETTLE (2026-12-03), its three
/// runs on four threads took 12.6, 12.7 and 13.0 s, nothing of the
/// other lane's running beside them, and 25.3 s one test at a time (the
/// lock test 4.6 s: its control waits out LOCK_WAIT, 2 s, and each leg
/// SETTLE). Before SETTLE, three runs that the other lane may have
/// slowed took 15.0, 12.0 and 11.2 s, and 23.3 s one at a time, and
/// the budget was 17.9 s; M3.15's review's two new tests and two new
/// legs took about 7 s of that. Its fourteen took 9.1 to 9.8 s on four
/// threads and 16.1 s one at a time that day, before them, and 8.5 to
/// 8.8 s on four threads when the budget was 10.6 s. M3 plan 19.6 gives
/// exposure 3 s, of which this binary and `labels_and_their_defaults`'
/// case are unit (c)'s 0.5 s share: the binary overruns it, each test
/// writing its fixture and most of them measuring it.
const BUDGET_S: f64 = 15.6;

/// When the first timed test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// Prints a test's wall time when dropped, and the binary's so far.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    BEGAN.get_or_init(Instant::now);
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        let suite = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// The test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl TempDir {
    fn path(&self, rel: &str) -> PathBuf {
        self.0.join(rel)
    }

    fn project(&self) -> PathBuf {
        self.path("trip.spherecut")
    }

    /// Spherecut reading and writing beneath the directory.
    fn tools(&self) -> Spherecut {
        Spherecut::new(self.roots())
    }

    fn roots(&self) -> Roots {
        Roots::new(std::slice::from_ref(&self.0), Some(&self.0)).unwrap()
    }

    /// Every name in the directory, hidden ones included.
    fn names(&self) -> BTreeSet<OsString> {
        std::fs::read_dir(&self.0)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect()
    }

    /// `edit`'s arguments for `edits` on the project.
    fn edit(&self, edits: Value) -> Value {
        json!({"file": self.project(), "edits": edits})
    }

    fn render(&self, output: &str) -> Value {
        json!({"project": self.project(), "output": self.path(output)})
    }
}

/// A directory of its own, `exposure-<name>-<pid>`, holding synth's
/// stitch fixture (rung 3's 8-frame `.insv`, 768 on a side) and its
/// Fixed project (gains `[[1; 3], [0.9; 3]]`) saved as `trip.spherecut`.
fn camera(name: &str) -> (TempDir, StitchFixture) {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("exposure-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let f = stitch_fixture(&dir).unwrap();
    file::save(&f.fixed, &dir.join("trip.spherecut")).unwrap();
    (TempDir(dir), f)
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

/// Running, and past the master's probe, where the samples are counted:
/// at the hold, when the analyses are held.
fn running(j: &Value) -> bool {
    j["state"] == "running" && j["samples"]["total"].as_u64().unwrap_or(0) > 0
}

fn ended(j: &Value) -> bool {
    ["done", "failed", "cancelled"].contains(&j["state"].as_str().unwrap_or_default())
}

/// The Auto edit of media `media`: gains `{"mode": "auto"}` alone.
fn auto(media: u64) -> Value {
    json!({"op": "set_stitch", "media": media, "gains": {"mode": "auto"}})
}

/// The project file's bytes, and the project they load as.
fn on_disk(dir: &TempDir) -> (Vec<u8>, Project) {
    (
        std::fs::read(dir.project()).unwrap(),
        file::load(&dir.project()).unwrap(),
    )
}

/// Each step of the project's history, oldest first: its label and its
/// `by` (`"user"`, or `{"agent": name}`), as `project`'s history part
/// gives them.
fn steps(tools: &Spherecut, dir: &TempDir) -> Vec<(String, Value)> {
    let h = ok(
        tools,
        "project",
        json!({"file": dir.project(), "part": "history"}),
    );
    h["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["label"].as_str().unwrap().to_owned(), s["by"].clone()))
        .collect()
}

/// Media `m`'s gains in `p`, where it is a camera's two lenses.
fn gains_of(p: &Project, m: MediaId) -> Option<Gains> {
    match &p.media_by_id(m)?.source {
        Source::DualFisheye(d) => Some(d.gains.clone()),
        Source::Equirect {} | Source::EacPair(_) => None,
    }
}

/// Whether `id` is a job's id: `j`, 8 hex digits, `-`, a number.
fn is_job_id(id: &str) -> bool {
    id.strip_prefix('j')
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(tag, n)| {
            tag.len() == 8
                && tag.bytes().all(|b| b.is_ascii_hexdigit())
                && !n.is_empty()
                && n.bytes().all(|b| b.is_ascii_digit())
        })
}

fn by_an_agent(by: &Value) -> bool {
    by.get("agent").is_some_and(Value::is_string)
}

/// Whether job `j`, an analysis stopped at the tests' hold, decoded no
/// frame and measured no sample: the job's stop flag reached the
/// analysis as its cancel, which it reads before its first decode. With
/// the flag not wired, the stop releases the hold and the analysis runs
/// the fixture to its end (the review's E1).
fn stopped_unread(j: &Value) -> Result<(), String> {
    if j["frames_decoded"] == 0 && j["samples"]["done"] == 0 {
        Ok(())
    } else {
        Err(format!(
            "frames_decoded {}, samples {}",
            j["frames_decoded"], j["samples"]
        ))
    }
}

/// The Auto edit answers within its call with a job, its step ("Set
/// stitch") keeping the gains as they were; the job hasn't decoded a
/// frame or measured a sample.
#[test]
fn an_auto_set_stitch_answers_with_a_job_and_decodes_nothing() {
    let _t = timed("an_auto_set_stitch_answers_with_a_job_and_decodes_nothing");
    let (dir, f) = camera("answers");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    tools.jobs().hold(true);
    let (_, before) = on_disk(&dir);
    assert!(steps(&tools, &dir).is_empty());
    let r = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    let id = r["job"].as_str().unwrap_or_default();
    assert!(is_job_id(id), "{r}");
    assert_eq!(r["revision"], before.revision() + 1, "{r}");
    assert_eq!(r["label"], "Set stitch", "{r}");
    let s = steps(&tools, &dir);
    assert_eq!(s.len(), 1, "{s:?}");
    assert_eq!(s[0].0, "Set stitch", "{s:?}");
    assert!(by_an_agent(&s[0].1), "{s:?}");

    // What the answer came before: the gains on disk still the fixture's
    // Fixed ones, and the job yet to measure or decode anything.
    let decodes_nothing = |j: &Value, p: &Project, m: MediaId| -> Result<(), String> {
        let mut why = Vec::new();
        if gains_of(p, m).as_ref() != Some(&f.fixed_gains) {
            why.push(format!("the gains on disk are {:?}", gains_of(p, m)));
        }
        if j["samples"]["done"] != 0 {
            why.push(format!("samples done {}", j["samples"]["done"]));
        }
        if j["frames_decoded"] != 0 {
            why.push(format!("frames_decoded {}", j["frames_decoded"]));
        }
        if !["queued", "running"].contains(&j["state"].as_str().unwrap_or_default()) {
            why.push(format!("the job is {}", j["state"]));
        }
        if why.is_empty() {
            Ok(())
        } else {
            Err(why.join("; "))
        }
    };
    let j = job(&tools, &r["job"]);
    decodes_nothing(&j, &on_disk(&dir).1, m).unwrap();
    tools.shutdown(Instant::now() + EXIT_GRACE);

    // Control: the analysis planted inside the call, so that the answer
    // comes after it ran.
    let (planted_dir, pf) = camera("answers-planted");
    let pm = pf.fixed.the_clip().media;
    let planted = planted_dir.tools();
    planted.jobs().plant_in_call(true);
    let r = ok(&planted, "edit", planted_dir.edit(json!([auto(pm.0)])));
    let j = job(&planted, &r["job"]);
    eprintln!("the planted analysis's job: {j}");
    let why = must_fail(
        "the analysis planted inside the call",
        decodes_nothing(&j, &on_disk(&planted_dir).1, pm),
    );
    for named in ["the gains on disk", "samples done", "frames_decoded"] {
        assert!(why.contains(named), "{why}");
    }
}

/// Released, the job ends in one more step, "Exposure match", by the
/// agent, storing the Auto track measured from the master under the
/// saved tune; undo takes it back.
#[test]
fn an_auto_analysis_ends_in_one_exposure_match_step() {
    let _t = timed("an_auto_analysis_ends_in_one_exposure_match_step");
    let (dir, f) = camera("matched");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    let r = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    let j = until(&tools, &r["job"], Duration::from_secs(60), ended);
    eprintln!("the analysis's job: {j}");
    assert_eq!(j["state"], "done", "{j}");
    assert_eq!(j["label"], "Exposure match", "{j}");
    assert_eq!(
        j["revision"].as_u64(),
        r["revision"].as_u64().map(|v| v + 1),
        "{j}"
    );
    let total = j["samples"]["total"].as_u64().unwrap();

    // The track as stored: measured from the master under the saved
    // tune, at the 4 Hz instants of the file's rate.
    let media = f.fixed.media_by_id(m).unwrap();
    let rate = media.video.rate;
    let n = gain::every_n(rate);
    let stored = |p: &Project| -> Result<(), String> {
        let g = gains_of(p, m).ok_or("not a camera's pair")?;
        let Gains::Auto {
            rate_hz,
            log_ratio,
            basis,
            input,
            estimator,
        } = g
        else {
            return Err(format!("the gains are {g:?}"));
        };
        let mut why = Vec::new();
        if basis != gains_basis(&f.tune) {
            why.push(format!("basis {basis}"));
        }
        if input.file != Analysed::Master {
            why.push(format!("read {:?}", input.file));
        }
        if input.fingerprint != media.fingerprint {
            why.push(format!("fingerprint {:?}", input.fingerprint));
        }
        if input.frames != (Sampling::Every { n }) {
            why.push(format!("sampled {:?}, not every {n}", input.frames));
        }
        if (rate_hz - rate.to_f64() / f64::from(n)).abs() > 1e-9 {
            why.push(format!("rate {rate_hz} Hz"));
        }
        if log_ratio.len() as u64 != total {
            why.push(format!("{} samples of {total}", log_ratio.len()));
        }
        if estimator != gain::ESTIMATOR {
            why.push(format!("estimator {estimator}"));
        }
        if why.is_empty() {
            Ok(())
        } else {
            Err(why.join("; "))
        }
    };
    // One step for the edit and one for the job, each the agent's, and
    // no step more.
    let one_match = |s: &[(String, Value)]| -> Result<(), String> {
        let labels: Vec<&str> = s.iter().map(|(l, _)| l.as_str()).collect();
        if labels != ["Set stitch", "Exposure match"] {
            return Err(format!("the steps are {labels:?}"));
        }
        if !s.iter().all(|(_, by)| by_an_agent(by)) {
            return Err(format!("not every step is the agent's: {s:?}"));
        }
        Ok(())
    };
    let (_, p) = on_disk(&dir);
    stored(&p).unwrap();
    let s = steps(&tools, &dir);
    one_match(&s).unwrap();
    eprintln!("{total} samples at n {n}: {:?}", gains_of(&p, m));

    let u = ok(&tools, "undo", json!({"file": dir.project()}));
    assert_eq!(u["undone"], "Exposure match", "{u}");
    assert_eq!(gains_of(&on_disk(&dir).1, m), Some(f.fixed_gains.clone()));

    // Controls: the same checks on a project whose analysis is held (one
    // "Set stitch" step, the gains Fixed), and the step check on the
    // track recorded twice and without history.
    let (held_dir, hf) = camera("matched-held");
    // The same fixture, so the same media: `stored` reads it by `m`.
    assert_eq!(hf.fixed.the_clip().media, m);
    let held = held_dir.tools();
    held.jobs().hold(true);
    ok(
        &held,
        "edit",
        held_dir.edit(json!([auto(hf.fixed.the_clip().media.0)])),
    );
    must_fail(
        "the track checked while its analysis is held",
        stored(&on_disk(&held_dir).1),
    );
    must_fail(
        "the steps checked while the analysis is held",
        one_match(&steps(&held, &held_dir)),
    );
    held.shutdown(Instant::now() + EXIT_GRACE);
    let agent = json!({"agent": "spherecut call"});
    let step = |label: &str| (label.to_owned(), agent.clone());
    must_fail(
        "the track recorded twice",
        one_match(&[
            step("Set stitch"),
            step("Exposure match"),
            step("Exposure match"),
        ]),
    );
    must_fail(
        "the track recorded without history",
        one_match(&[step("Set stitch")]),
    );
}

/// A tune whose basis changed while the analysis ran fails `stale_basis`
/// and records nothing; so do the gains changed meanwhile, and the
/// media's source.
#[test]
fn a_tune_changed_meanwhile_fails_stale_basis() {
    let _t = timed("a_tune_changed_meanwhile_fails_stale_basis");
    let (dir, f) = camera("stale");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    // An Auto edit held while `meanwhile` is applied, then released: the
    // job as it ended, and the labels of the steps after the ones before
    // the Auto edit.
    let leg = |meanwhile: Value| -> (Value, Vec<String>) {
        let before = steps(&tools, &dir).len();
        tools.jobs().hold(true);
        let r = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
        until(&tools, &r["job"], Duration::from_secs(30), running);
        ok(&tools, "edit", dir.edit(json!([meanwhile])));
        tools.jobs().hold(false);
        let j = until(&tools, &r["job"], Duration::from_secs(60), ended);
        eprintln!("the job after {meanwhile}: {j}");
        let labels = steps(&tools, &dir)[before..]
            .iter()
            .map(|(l, _)| l.clone())
            .collect();
        (j, labels)
    };
    let stale = |j: &Value, naming: &str| -> Result<(), String> {
        if j["state"] != "failed" || j["error"]["code"] != "stale_basis" {
            return Err(format!("the job is {} with {}", j["state"], j["error"]));
        }
        let message = j["error"]["message"].as_str().unwrap_or_default();
        if !message.contains(naming) {
            return Err(format!("{message:?} doesn't name {naming}"));
        }
        Ok(())
    };
    let tune = |t: &spherecut_sphere::rig::Tune| json!({"op": "set_stitch", "media": m.0, "tune": serde_json::to_value(t).unwrap()});

    // Control, first: only the feather changed, which the basis doesn't
    // hash, so the job ends done, with its step.
    let mut feathered = f.tune;
    feathered.feather_deg -= 1.0;
    let (j, labels) = leg(tune(&feathered));
    assert_eq!(j["state"], "done", "{j}");
    assert_eq!(labels, ["Set stitch", "Set stitch", "Exposure match"]);
    must_fail("only the feather changed", stale(&j, "lens angles"));

    // Lens 1 turned meanwhile: the basis moved, and nothing is recorded
    // after the two edits' steps.
    let mut turned = feathered;
    turned.lenses[1].ypr_deg[0] += 0.5;
    let gains_before = gains_of(&on_disk(&dir).1, m);
    let (j, labels) = leg(tune(&turned));
    stale(&j, "tune changed its lens angles or stitch distance").unwrap();
    assert_eq!(labels, ["Set stitch", "Set stitch"]);
    assert_eq!(gains_of(&on_disk(&dir).1, m), gains_before);

    // The gains set off meanwhile.
    let (j, labels) = leg(json!({"op": "set_stitch", "media": m.0, "gains": {"mode": "off"}}));
    stale(&j, "gains changed").unwrap();
    assert_eq!(labels, ["Set stitch", "Set stitch"]);
    assert_eq!(gains_of(&on_disk(&dir).1, m), Some(Gains::Off {}));

    // The pair changed meanwhile: the whole source set with the other
    // lens in front, all else as it was (the review's E22).
    let Some(Source::DualFisheye(mut pair)) =
        on_disk(&dir).1.media_by_id(m).map(|x| x.source.clone())
    else {
        panic!("media {m} isn't a camera's pair");
    };
    pair.front_track = 1 - pair.front_track;
    let source = serde_json::to_value(Source::DualFisheye(pair)).unwrap();
    let (j, labels) = leg(json!({"op": "set_source", "media": m.0, "source": source}));
    stale(&j, "tracks, front track, calibration or geometry changed").unwrap();
    must_fail("the pair changed, as the gains", stale(&j, "gains changed"));
    assert_eq!(labels, ["Set stitch", "Set source"]);
    assert_eq!(gains_of(&on_disk(&dir).1, m), Some(Gains::Off {}));

    // The media's source made equirect meanwhile.
    let (j, labels) =
        leg(json!({"op": "set_source", "media": m.0, "source": {"kind": "equirect"}}));
    stale(&j, "isn't a camera's two lenses any more").unwrap();
    assert_eq!(labels, ["Set stitch", "Set source"]);
    assert_eq!(gains_of(&on_disk(&dir).1, m), None);

    // The media gone meanwhile (the review's E22): no edit can take a
    // project's one clip away, so the project is rewritten by hand, as
    // something other than Spherecut might, with the media renumbered
    // and its clip following it; the job records nothing over it.
    let (gone_dir, gf) = camera("stale-gone");
    let gm = gf.fixed.the_clip().media;
    let gone_tools = gone_dir.tools();
    gone_tools.jobs().hold(true);
    let r = ok(&gone_tools, "edit", gone_dir.edit(json!([auto(gm.0)])));
    until(&gone_tools, &r["job"], Duration::from_secs(30), running);
    let gone = renumbered(&on_disk(&gone_dir).0, gm);
    std::fs::write(gone_dir.project(), &gone).unwrap();
    assert!(on_disk(&gone_dir).1.media_by_id(gm).is_none());
    gone_tools.jobs().hold(false);
    let j = until(&gone_tools, &r["job"], Duration::from_secs(60), ended);
    eprintln!("the job after its media went: {j}");
    stale(&j, "isn't in the project any more").unwrap();
    must_fail(
        "the media gone, as made equirect",
        stale(&j, "isn't a camera's two lenses any more"),
    );
    assert_eq!(on_disk(&gone_dir).0, gone, "something was recorded");
}

/// The project file `bytes` with media `m` given the next id, its clip
/// following it, so that the project holds no media `m`.
fn renumbered(bytes: &[u8], m: MediaId) -> Vec<u8> {
    let mut v: Value = serde_json::from_slice(bytes).unwrap();
    let p = &mut v["project"];
    let new = p["next_id"].as_u64().unwrap();
    p["next_id"] = json!(new + 1);
    for media in p["media"].as_array_mut().unwrap() {
        if media["id"] == m.0 {
            media["id"] = json!(new);
        }
    }
    for s in p["sequences"].as_array_mut().unwrap() {
        for t in s["tracks"].as_array_mut().unwrap() {
            for c in t["clips"].as_array_mut().unwrap() {
                if c["media"] == m.0 {
                    c["media"] = json!(new);
                }
            }
        }
    }
    serde_json::to_vec_pretty(&v).unwrap()
}

/// A job whose media changed before it started fails `stale_basis` at
/// once, having decoded nothing (the review's E6). A second Auto queued
/// behind a first that records its track finds the gains set meanwhile,
/// and its `next` sends the agent to the project, not to another Auto;
/// one queued behind an analysis held while the tune turns finds the
/// basis moved, and its `next` measures it anew. Control: the first
/// cancelled instead, the second runs to its end, decoding.
#[test]
fn a_job_stale_before_it_starts_fails_at_once() {
    let _t = timed("a_job_stale_before_it_starts_fails_at_once");
    let (dir, f) = camera("stale-first");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    // `j` failed stale_basis naming `naming`, having decoded no frame and
    // counted no sample, and says it measured nothing.
    let at_once = |j: &Value, naming: &str| -> Result<(), String> {
        if j["state"] != "failed" || j["error"]["code"] != "stale_basis" {
            return Err(format!("the job is {} with {}", j["state"], j["error"]));
        }
        let message = j["error"]["message"].as_str().unwrap_or_default();
        if !message.contains(naming) || !message.contains("before the job measured anything") {
            return Err(format!(
                "{message:?} doesn't name {naming} before measuring"
            ));
        }
        if j["frames_decoded"] != 0 || j["samples"]["total"] != 0 {
            return Err(format!(
                "it decoded {} frames and counted {} samples",
                j["frames_decoded"], j["samples"]["total"]
            ));
        }
        Ok(())
    };
    // `j`'s `next` doesn't send the agent to measure again.
    let not_again = |j: &Value| -> Result<(), String> {
        let next = j["error"]["next"].as_str().unwrap_or_default();
        if next.contains(r#"{"mode": "auto"}"#) {
            Err(format!("next says {next:?}"))
        } else {
            Ok(())
        }
    };
    // Two Autos, the second sent while the first is held so that it
    // queues behind it, then `between`, then the first cancelled when
    // `cancel_first`, then the release: both jobs as they ended.
    let two = |between: &dyn Fn(), cancel_first: bool| -> (Value, Value) {
        tools.jobs().hold(true);
        let first = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
        until(&tools, &first["job"], Duration::from_secs(30), running);
        let second = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
        let queued = job(&tools, &second["job"]);
        assert_eq!(queued["ahead"], 1, "{queued}");
        between();
        if cancel_first {
            ok(&tools, "job", json!({"job": first["job"], "cancel": true}));
        }
        tools.jobs().hold(false);
        let a = until(&tools, &first["job"], Duration::from_secs(60), ended);
        let b = until(&tools, &second["job"], Duration::from_secs(60), ended);
        eprintln!("the first: {a}\nthe second: {b}");
        (a, b)
    };

    // The first records its track over the fixture's Fixed gains: the
    // second finds the gains set. (A track recorded over the same track
    // leaves them as they were, the analysis being deterministic.)
    let before = steps(&tools, &dir).len();
    let (a, b) = two(&|| {}, false);
    assert_eq!(a["state"], "done", "{a}");
    at_once(&b, "gains changed").unwrap();
    not_again(&b).unwrap();
    let labels: Vec<String> = steps(&tools, &dir)[before..]
        .iter()
        .map(|(l, _)| l.clone())
        .collect();
    assert_eq!(labels, ["Set stitch", "Set stitch", "Exposure match"]);

    // Control: the same with the first cancelled, the second, whose media
    // is as its edit saved it, runs to its end, decoding.
    let (a, b) = two(&|| {}, true);
    assert_eq!(a["state"], "cancelled", "{a}");
    assert_eq!(b["state"], "done", "{b}");
    assert!(b["frames_decoded"].as_u64().unwrap_or(0) > 0, "{b}");
    let why = must_fail(
        "the second Auto with the first cancelled",
        at_once(&b, "gains changed"),
    );
    eprintln!("the control failed: {why}");

    // The tune turned while the second waited, the first cancelled: the
    // second finds the basis moved, and is sent to measure it anew.
    let mut turned = f.tune;
    turned.lenses[1].ypr_deg[0] += 0.5;
    let tune =
        json!({"op": "set_stitch", "media": m.0, "tune": serde_json::to_value(turned).unwrap()});
    let (_, b) = two(
        &|| {
            ok(&tools, "edit", dir.edit(json!([tune.clone()])));
        },
        true,
    );
    at_once(&b, "tune changed its lens angles or stitch distance").unwrap();
    must_fail("the second Auto after a tune turned", not_again(&b));
}

/// How long the lock test lets a job it has seen measured go on, into
/// its wait for the project's lock, before it cancels: the analysis's
/// end and the step to the lock take some milliseconds, the wait
/// LOCK_WAIT (2 s).
const SETTLE: Duration = Duration::from_millis(300);

/// The most a cancel may take while the job waits for the lock: the
/// job's try (LOCK_TRY, 100 ms, of tries of LOCK_POLL, 20 ms) with room
/// for a busy box, far under the 1.7 s that a wait which hears the stop
/// only once LOCK_WAIT has run out would take after SETTLE.
const QUICK: Duration = Duration::from_millis(600);

/// A cancel while the job waits for the project's lock, which another
/// call holds, ends the job cancelled within QUICK, recording nothing,
/// where before it waited out LOCK_WAIT and failed `project_locked`
/// (the review's E23): the job reads its stop flag before it takes the
/// lock and between short tries for it. The cancel comes SETTLE after
/// the job was seen measured, so that it finds the job inside the wait
/// (sent at once, it often came before the job reached the lock, and a
/// stop read only then passed); a wait that heard the stop only when
/// LOCK_WAIT ran out would take about 1.7 s. Controls: the same with no
/// cancel fails `project_locked`, the wait reached, and the same time
/// check on that leg, from the same point to its end, fails.
#[test]
fn a_cancel_while_the_project_is_locked_ends_the_job_cancelled() {
    let _t = timed("a_cancel_while_the_project_is_locked_ends_the_job_cancelled");
    // Measured, and past its analysis: every sample done.
    let measured = |j: &Value| running(j) && j["samples"]["done"] == j["samples"]["total"];
    let cancelled = |j: &Value| -> Result<(), String> {
        if j["state"] == "cancelled" && j["recorded"] == "nothing" {
            Ok(())
        } else {
            Err(format!("the job is {} with {}", j["state"], j["error"]))
        }
    };
    let quick = |took: Duration| -> Result<(), String> {
        if took < QUICK {
            Ok(())
        } else {
            Err(format!("it took {took:?}, QUICK being {QUICK:?}"))
        }
    };
    // An Auto edit's job, measured while another call (the test) holds
    // the project's lock, which it keeps, and SETTLE on: the job and the
    // lock.
    let (dir, f) = camera("locked");
    let tools = dir.tools();
    let locked = || {
        tools.jobs().hold(true);
        let r = ok(
            &tools,
            "edit",
            dir.edit(json!([auto(f.fixed.the_clip().media.0)])),
        );
        until(&tools, &r["job"], Duration::from_secs(30), running);
        let lock = ProjectFolder::open(&dir.0)
            .unwrap()
            .lock(OsStr::new("trip.spherecut"), By::Mcp, Duration::ZERO)
            .unwrap();
        tools.jobs().hold(false);
        until(&tools, &r["job"], Duration::from_secs(60), measured);
        std::thread::sleep(SETTLE);
        (r, lock)
    };

    let (r, lock) = locked();
    let (bytes, _) = on_disk(&dir);
    let asked = Instant::now();
    let c = ok(&tools, "job", json!({"job": r["job"], "cancel": true}));
    let took = asked.elapsed();
    eprintln!("the cancel while the project was locked took {took:?}: {c}");
    cancelled(&c).unwrap();
    quick(took).unwrap();
    drop(lock);
    assert_eq!(on_disk(&dir).0, bytes, "nothing saved");

    // Control: the same with no cancel, timed from the same point.
    let (r, lock) = locked();
    let settled = Instant::now();
    let j = until(&tools, &r["job"], Duration::from_secs(30), ended);
    let waited = settled.elapsed();
    drop(lock);
    eprintln!("the job not cancelled, {waited:?} on: {j}");
    assert_eq!(j["error"]["code"], codes::PROJECT_LOCKED, "{j}");
    must_fail("the job not cancelled", cancelled(&j));
    let why = must_fail("the job not cancelled, its time", quick(waited));
    eprintln!("the control failed: {why}");
}

/// `job` with `cancel` stops a running analysis, held at its probe,
/// within CANCEL_WAIT, and nothing is recorded. What it proves of the
/// cancel is that the job's stop flag is the analysis's cancel, heard
/// before the first decode: the cancelled job decoded no frame and
/// measured no sample (`stopped_unread`). The 8-frame fixture would be
/// decoded whole well inside CANCEL_WAIT, so the time alone holds
/// nothing; a cancel in the middle of a decode is export's
/// `tests/analysis_pace.rs`'s to prove.
#[test]
fn a_cancelled_analysis_records_nothing() {
    let _t = timed("a_cancelled_analysis_records_nothing");
    // The project on disk as the Auto edit `r` left it.
    let records_nothing = |dir: &TempDir, tools: &Spherecut, r: &Value| -> Result<(), String> {
        let (_, p) = on_disk(dir);
        if Some(p.revision()) != r["revision"].as_u64() {
            return Err(format!(
                "the project is at revision {}, the edit's {}",
                p.revision(),
                r["revision"]
            ));
        }
        let s = steps(tools, dir);
        match s.last() {
            Some((l, _)) if l == "Set stitch" => Ok(()),
            last => Err(format!("the last step is {last:?}")),
        }
    };
    let (dir, f) = camera("cancel");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    tools.jobs().hold(true);
    let r = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    until(&tools, &r["job"], Duration::from_secs(30), running);
    let asked = Instant::now();
    let c = ok(&tools, "job", json!({"job": r["job"], "cancel": true}));
    let took = asked.elapsed();
    eprintln!("cancel took {took:?}: {c}");
    assert!(took < CANCEL_WAIT, "cancel took {took:?}");
    assert_eq!(c["state"], "cancelled", "{c}");
    assert_eq!(c["recorded"], "nothing", "{c}");
    stopped_unread(&c).unwrap();
    tools.jobs().hold(false);
    records_nothing(&dir, &tools, &r).unwrap();

    // Control: the same, released without the cancel, through both
    // checks.
    let (done_dir, df) = camera("cancel-not");
    let done = done_dir.tools();
    done.jobs().hold(true);
    let r = ok(
        &done,
        "edit",
        done_dir.edit(json!([auto(df.fixed.the_clip().media.0)])),
    );
    until(&done, &r["job"], Duration::from_secs(30), running);
    done.jobs().hold(false);
    let j = until(&done, &r["job"], Duration::from_secs(60), ended);
    assert_eq!(j["state"], "done", "{j}");
    must_fail(
        "the analysis released without a cancel",
        records_nothing(&done_dir, &done, &r),
    );
    let why = must_fail(
        "the analysis released without a cancel, its counts",
        stopped_unread(&j),
    );
    eprintln!("the control's counts: {why}");
}

/// `spherecut call` refuses the Auto edit, whose analysis is a job and
/// would end with the call, before anything is saved.
#[test]
fn spherecut_call_refuses_an_auto_set_stitch() {
    let _t = timed("spherecut_call_refuses_an_auto_set_stitch");
    let (dir, f) = camera("call");
    let m = f.fixed.the_clip().media;
    let (bytes, _) = on_disk(&dir);
    let refusal = |r: Result<Value, ToolError>| -> Result<(), String> {
        match r {
            Err(e)
                if e.code == codes::BAD_ARGUMENT
                    && e.argument.as_deref() == Some("edits[0].gains")
                    && e.message.contains("spherecut call") =>
            {
                Ok(())
            }
            other => Err(format!("{other:?}")),
        }
    };
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    let r = spherecut_agent::call(
        "edit",
        dir.edit(json!([auto(m.0)])),
        Options::new(dir.roots()),
        &cx,
    )
    .map(|o| o.result);
    eprintln!("spherecut call: {r:?}");
    refusal(r).unwrap();
    assert_eq!(on_disk(&dir).0, bytes, "nothing saved");

    // Control: a server's Spherecut takes it, with a job.
    let tools = dir.tools();
    tools.jobs().hold(true);
    let r = call(&tools, "edit", dir.edit(json!([auto(m.0)])));
    let taken = r.clone().unwrap();
    assert!(
        is_job_id(taken["job"].as_str().unwrap_or_default()),
        "{taken}"
    );
    must_fail("the Auto edit through a server", refusal(r));
    tools.shutdown(Instant::now() + EXIT_GRACE);
}

/// A dry run checks the Auto edit and starts nothing: no job, no id
/// drawn, nothing saved.
#[test]
fn a_dry_run_auto_starts_nothing() {
    let _t = timed("a_dry_run_auto_starts_nothing");
    let (dir, f) = camera("dry");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    tools.jobs().hold(true);
    let (bytes, _) = on_disk(&dir);
    let no_job = |r: &Value| -> Result<(), String> {
        match r.get("job") {
            Some(j) => Err(format!("a job: {j}")),
            None => Ok(()),
        }
    };
    let mut args = dir.edit(json!([auto(m.0)]));
    args["dry_run"] = json!(true);
    let r = ok(&tools, "edit", args);
    assert_eq!(r["dry_run"], true, "{r}");
    no_job(&r).unwrap();
    assert_eq!(on_disk(&dir).0, bytes, "nothing saved");

    // Control: without dry_run the answer has a job, the first id drawn.
    let r = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    must_fail("the Auto edit without dry_run", no_job(&r));
    assert!(r["job"].as_str().unwrap().ends_with("-1"), "{r}");
    tools.shutdown(Instant::now() + EXIT_GRACE);
}

/// `job` of a done analysis gives its kind, file, media, samples,
/// revision and label, and no `check`, which is a render's file's.
#[test]
fn job_reports_an_analysis_without_a_check() {
    let _t = timed("job_reports_an_analysis_without_a_check");
    let (dir, f) = camera("report");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    let no_check = |j: &Value| -> Result<(), String> {
        match j.get("check") {
            Some(c) => Err(format!("a check: {c}")),
            None => Ok(()),
        }
    };
    let r = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    let j = until(&tools, &r["job"], Duration::from_secs(60), ended);
    eprintln!("the analysis's job: {j}");
    assert_eq!(j["state"], "done", "{j}");
    no_check(&j).unwrap();
    assert_eq!(j["kind"], "exposure_match", "{j}");
    assert_eq!(j["file"], dir.project().to_string_lossy().as_ref(), "{j}");
    assert_eq!(j["media"], m.0, "{j}");
    assert!(j["samples"]["total"].as_u64().unwrap() > 0, "{j}");
    assert_eq!(j["samples"]["done"], j["samples"]["total"], "{j}");
    assert!(j["frames_decoded"].as_u64().unwrap() > 0, "{j}");
    assert_eq!(
        j["revision"].as_u64(),
        r["revision"].as_u64().map(|v| v + 1),
        "{j}"
    );
    assert_eq!(j["label"], "Exposure match", "{j}");

    // Control: a done render of the same project has its check.
    let mut a = dir.render("out.mp4");
    a["draft"] = json!(true);
    a["range"] = json!({"to": "3f"});
    let rendered = ok(&tools, "render", a);
    let j = until(&tools, &rendered["job"], Duration::from_secs(60), ended);
    assert_eq!(j["state"], "done", "{j}");
    must_fail("a done render's job", no_check(&j));
}

/// A whole Auto track is stored as sent, and a partial one refused, as
/// before: only `{"mode": "auto"}` alone starts an analysis.
#[test]
fn a_whole_or_partial_auto_is_wired_as_before() {
    let _t = timed("a_whole_or_partial_auto_is_wired_as_before");
    let (dir, f) = camera("wired");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    tools.jobs().hold(true);
    let no_job = |r: &Value| -> Result<(), String> {
        match r.get("job") {
            Some(j) => Err(format!("a job: {j}")),
            None => Ok(()),
        }
    };
    let whole = json!({
        "op": "set_stitch",
        "media": m.0,
        "gains": serde_json::to_value(&f.auto_gains).unwrap(),
    });
    let r = ok(&tools, "edit", dir.edit(json!([whole])));
    no_job(&r).unwrap();
    assert_eq!(gains_of(&on_disk(&dir).1, m), Some(f.auto_gains.clone()));

    let (bytes, _) = on_disk(&dir);
    let partial =
        json!({"op": "set_stitch", "media": m.0, "gains": {"mode": "auto", "rate_hz": 4}});
    let e = refused(&tools, "edit", dir.edit(json!([partial])));
    assert_eq!(e.code, codes::BAD_ARGUMENT, "{e:?}");
    assert_eq!(e.argument.as_deref(), Some("edits[0]"), "{e:?}");
    assert!(e.message.starts_with("doesn't read as an edit: "), "{e:?}");
    assert_eq!(on_disk(&dir).0, bytes, "nothing saved");

    // Control: the exact {"mode": "auto"} is taken by the new branch.
    let r = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    must_fail("the exact {\"mode\": \"auto\"}", no_job(&r));
    tools.shutdown(Instant::now() + EXIT_GRACE);
}

/// The server's end cancels a running analysis, held at its probe,
/// within the grace, and nothing is recorded. What it proves of the
/// cancel is that the stop the server's end sets is the analysis's
/// cancel, heard before the first decode: the cancelled job decoded no
/// frame and measured no sample (`stopped_unread`), since the 8-frame
/// fixture would be decoded whole well inside the grace; a cancel in the
/// middle of a decode is export's `tests/analysis_pace.rs`'s to prove.
#[test]
fn the_input_closing_mid_analysis_ends_the_server_in_time_and_records_nothing() {
    let _t = timed("the_input_closing_mid_analysis_ends_the_server_in_time_and_records_nothing");
    // The project on disk as the Auto edit `r` left it.
    let records_nothing = |dir: &TempDir, tools: &Spherecut, r: &Value| -> Result<(), String> {
        let (_, p) = on_disk(dir);
        let s = steps(tools, dir);
        let labels: Vec<&str> = s.iter().map(|(l, _)| l.as_str()).collect();
        if Some(p.revision()) == r["revision"].as_u64() && labels == ["Set stitch"] {
            Ok(())
        } else {
            Err(format!(
                "revision {} (the edit's {}), steps {labels:?}",
                p.revision(),
                r["revision"]
            ))
        }
    };
    // A session on the directory's tools, the Auto edit sent through it
    // and its analysis running; `finish` lets it end before the close.
    let close_mid = |name: &str, finish: bool| {
        let (dir, f) = camera(name);
        let m = f.fixed.the_clip().media;
        let tools = Arc::new(dir.tools());
        tools.jobs().hold(true);
        let mut s = Session::start(tools.clone());
        s.initialize("2025-11-25");
        let r = s.call_tool(1, "edit", dir.edit(json!([auto(m.0)])));
        let r = r["result"]["structuredContent"].clone();
        assert!(r["job"].is_string(), "{r}");
        until(&tools, &r["job"], Duration::from_secs(30), running);
        if finish {
            tools.jobs().hold(false);
            until(&tools, &r["job"], Duration::from_secs(60), ended);
        }
        let closed = Instant::now();
        let end = s.close();
        let took = closed.elapsed();
        (dir, tools, r, end, took)
    };

    let (dir, tools, r, end, took) = close_mid("eof", false);
    eprintln!("the server ended in {took:?}");
    assert!(
        took < EXIT_GRACE + Duration::from_millis(400),
        "serve took {took:?}"
    );
    assert_eq!(end.stuck, 0);
    let j = job(&tools, &r["job"]);
    eprintln!("the job after the close: {j}");
    assert_eq!(j["state"], "cancelled");
    stopped_unread(&j).unwrap();
    records_nothing(&dir, &tools, &r).unwrap();

    // Control: the analysis released and done before the close, through
    // both checks.
    let (dir, tools, r, _, _) = close_mid("eof-done", true);
    let j = job(&tools, &r["job"]);
    assert_eq!(j["state"], "done");
    must_fail(
        "the analysis done before the close",
        records_nothing(&dir, &tools, &r),
    );
    let why = must_fail(
        "the analysis done before the close, its counts",
        stopped_unread(&j),
    );
    eprintln!("the control's counts: {why}");
}

/// With an analysis running and QUEUED_RENDERS renders waiting, an Auto
/// edit is `busy` and saves nothing; with one fewer waiting it is taken.
#[test]
fn a_full_queue_refuses_an_auto_edit_busy_and_saves_nothing() {
    let _t = timed("a_full_queue_refuses_an_auto_edit_busy_and_saves_nothing");
    let (dir, f) = camera("busy");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    tools.jobs().hold(true);
    let first = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    until(&tools, &first["job"], Duration::from_secs(30), running);
    let names = dir.names();
    let busy = |r: Result<Value, ToolError>| -> Result<(), String> {
        match r {
            Err(e) if e.code == codes::BUSY => Ok(()),
            other => Err(format!("{other:?}")),
        }
    };
    let queue = |i: usize| {
        let r = ok(&tools, "render", dir.render(&format!("r{i}.mp4")));
        assert_eq!(job(&tools, &r["job"])["state"], "queued", "{r}");
    };
    for i in 1..QUEUED_RENDERS {
        queue(i);
    }
    // Control: with one fewer waiting the Auto edit is taken; its job,
    // queued, is cancelled at once.
    let taken = call(&tools, "edit", dir.edit(json!([auto(m.0)])));
    let id = taken.clone().unwrap()["job"].clone();
    must_fail("an Auto edit with one fewer waiting", busy(taken));
    let c = ok(&tools, "job", json!({"job": id, "cancel": true}));
    assert_eq!(c["state"], "cancelled", "{c}");

    queue(QUEUED_RENDERS);
    let (bytes, _) = on_disk(&dir);
    let r = call(&tools, "edit", dir.edit(json!([auto(m.0)])));
    eprintln!("with {QUEUED_RENDERS} waiting: {r:?}");
    busy(r).unwrap();
    assert_eq!(on_disk(&dir).0, bytes, "nothing saved");
    // The server's end takes them all, leaving no file.
    tools.shutdown(Instant::now() + Duration::from_secs(5));
    assert_eq!(dir.names(), names);
}

/// Two Autos in one call, an Auto beside another edit of its media's
/// gains, an Auto whose media file is gone, and an Auto of a media the
/// project doesn't hold yet (one the call adds, or one it never held)
/// are each refused before anything is saved, and draw no job's id.
#[test]
fn an_auto_edit_is_refused_before_anything_is_saved() {
    let _t = timed("an_auto_edit_is_refused_before_anything_is_saved");
    let (dir, f) = camera("refused");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    tools.jobs().hold(true);
    let (bytes, _) = on_disk(&dir);
    // The refusal `code` at `argument`, naming `naming`, with nothing
    // saved.
    let refused_at = |r: Result<Value, ToolError>,
                      code: &str,
                      argument: &str,
                      naming: &str|
     -> Result<(), String> {
        let e = match r {
            Ok(v) => return Err(format!("taken: {v}")),
            Err(e) => e,
        };
        if e.code != code || e.argument.as_deref() != Some(argument) || !e.message.contains(naming)
        {
            return Err(format!("{e:?}"));
        }
        if on_disk(&dir).0 != bytes {
            return Err("the project was saved".into());
        }
        Ok(())
    };

    let r = call(&tools, "edit", dir.edit(json!([auto(m.0), auto(m.0)])));
    eprintln!("two Autos: {r:?}");
    refused_at(r, codes::BAD_ARGUMENT, "edits[1].gains", "one media").unwrap();

    let off = json!({"op": "set_stitch", "media": m.0, "gains": {"mode": "off"}});
    let r = call(&tools, "edit", dir.edit(json!([auto(m.0), off])));
    eprintln!("an Auto beside gains off: {r:?}");
    refused_at(r, codes::BAD_ARGUMENT, "edits[0].gains", "edits[1]").unwrap();

    let gone = f.files.master.with_extension("gone");
    std::fs::rename(&f.files.master, &gone).unwrap();
    let r = call(&tools, "edit", dir.edit(json!([auto(m.0)])));
    eprintln!("its media file gone: {r:?}");
    refused_at(
        r,
        codes::MEDIA_MISSING,
        "edits[0]",
        &format!("the project's media {m} isn't there"),
    )
    .unwrap();
    std::fs::rename(&gone, &f.files.master).unwrap();

    // A media the call adds before its Auto, and one the project never
    // held: the Auto measures a media the project holds already.
    let next = on_disk(&dir).1.next_id();
    std::fs::copy(&f.files.master, dir.path("b.insv")).unwrap();
    let added = json!({"op": "add_media", "path": dir.path("b.insv")});
    let r = call(&tools, "edit", dir.edit(json!([added, auto(next)])));
    eprintln!("an Auto of the media the call adds, {next}: {r:?}");
    refused_at(
        r,
        codes::BAD_ARGUMENT,
        "edits[1].gains",
        &format!("media {next} isn't in the project"),
    )
    .unwrap();
    let r = call(&tools, "edit", dir.edit(json!([auto(next + 90)])));
    eprintln!("an Auto of a media never held: {r:?}");
    refused_at(
        r,
        codes::BAD_ARGUMENT,
        "edits[0].gains",
        &format!("media {} isn't in the project", next + 90),
    )
    .unwrap();

    // Control: the lone Auto edit is taken, with the first id drawn.
    let r = call(&tools, "edit", dir.edit(json!([auto(m.0)])));
    let id = r.clone().unwrap()["job"].clone();
    assert!(id.as_str().unwrap().ends_with("-1"), "{id}");
    must_fail(
        "the lone Auto edit",
        refused_at(r, codes::BAD_ARGUMENT, "edits[0].gains", ""),
    );
    tools.shutdown(Instant::now() + EXIT_GRACE);
}

/// `project`'s summary marks an Auto track whose basis isn't its tune's
/// stale, and no other.
#[test]
fn the_summary_marks_a_stale_auto_track() {
    let _t = timed("the_summary_marks_a_stale_auto_track");
    let (dir, f) = camera("summary");
    let m = f.fixed.the_clip().media;
    file::save(&f.auto, &dir.project()).unwrap();
    file::save(&f.fixed, &dir.path("fixed.spherecut")).unwrap();
    let tools = dir.tools();
    let gains = |file: PathBuf| {
        let s = ok(&tools, "project", json!({"file": file}));
        let media = s["media"].as_array().unwrap();
        let ours = media.iter().find(|v| v["id"] == m.0).unwrap();
        ours["source"]["gains"].clone()
    };
    let stale = |g: &Value| -> Result<(), String> {
        if g["mode"] == "auto" && g["stale"] == true {
            Ok(())
        } else {
            Err(format!("{g} isn't marked stale"))
        }
    };
    let current = gains(dir.project());
    assert_eq!(current, json!({"mode": "auto"}));
    // Control: the check on the summary before the tune moved.
    must_fail("the Auto track under its own tune", stale(&current));

    let mut turned = f.tune;
    turned.lenses[1].ypr_deg[0] += 0.5;
    ok(
        &tools,
        "edit",
        dir.edit(json!([{"op": "set_stitch", "media": m.0, "tune": serde_json::to_value(turned).unwrap()}])),
    );
    let after = gains(dir.project());
    stale(&after).unwrap();
    assert_eq!(after, json!({"mode": "auto", "stale": true}));
    assert_eq!(gains(dir.path("fixed.spherecut")), json!({"mode": "fixed"}));
}

/// A job whose code panics fails `internal`, records nothing, and the
/// worker goes on: a render queued behind it runs (unit (c)'s review).
/// The panic is the tests' fault, `Jobs::panic_in_analysis`, at the
/// analysis's first point past the hold.
#[test]
fn a_panicking_analysis_fails_internal_and_the_queue_goes_on() {
    let _t = timed("a_panicking_analysis_fails_internal_and_the_queue_goes_on");
    let (dir, f) = camera("panic");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    // The analysis `a` failed `internal` and the render `r` queued
    // behind it is done.
    let went_on = |a: &Value, r: &Value| -> Result<(), String> {
        if a["state"] != "failed" || a["error"]["code"] != codes::INTERNAL {
            return Err(format!("the analysis: {a}"));
        }
        if r["state"] != "done" {
            return Err(format!("the render behind it: {r}"));
        }
        Ok(())
    };
    tools.jobs().hold(true);
    tools.jobs().panic_in_analysis(true);
    let e = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    until(&tools, &e["job"], Duration::from_secs(30), running);
    let mut d = dir.render("out.mp4");
    d["draft"] = json!(true);
    d["range"] = json!({"to": "3f"});
    let queued = ok(&tools, "render", d);
    assert_eq!(queued["ahead"], 1, "{queued}");
    tools.jobs().hold(false);
    let a = until(&tools, &e["job"], Duration::from_secs(60), ended);
    let r = until(&tools, &queued["job"], Duration::from_secs(60), ended);
    eprintln!("the panicked analysis: {a}\nthe render behind it: {r}");
    went_on(&a, &r).unwrap();
    let (_, p) = on_disk(&dir);
    assert_eq!(Some(p.revision()), e["revision"].as_u64());
    assert_eq!(gains_of(&p, m), Some(f.fixed_gains.clone()));
    let s = steps(&tools, &dir);
    assert_eq!(
        s.last().map(|(l, _)| l.as_str()),
        Some("Set stitch"),
        "{s:?}"
    );

    // Control: the fault off, the next analysis is done.
    tools.jobs().panic_in_analysis(false);
    let e = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    let a = until(&tools, &e["job"], Duration::from_secs(60), ended);
    let why = must_fail("the fault off", went_on(&a, &r));
    eprintln!("the control failed: {why}");
}

/// An analysis whose project's history was rewritten while it ran
/// records its step in a fresh history, as `edit` does, and its `job`
/// says so with `history_reset: true` (unit (c)'s review).
#[test]
fn an_analysis_over_a_reset_history_says_so() {
    let _t = timed("an_analysis_over_a_reset_history_says_so");
    let (dir, f) = camera("reset");
    let m = f.fixed.the_clip().media;
    let tools = dir.tools();
    let said = |j: &Value| -> Result<(), String> {
        if j["state"] == "done" && j["history_reset"] == true {
            Ok(())
        } else {
            Err(format!("{j}"))
        }
    };
    // Control: with the history as the edit left it, the job is done
    // and says nothing of a reset.
    let e = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    let j = until(&tools, &e["job"], Duration::from_secs(60), ended);
    assert_eq!(j["state"], "done", "{j}");
    let why = must_fail("the history as the edit left it", said(&j));
    eprintln!("the control failed: {why}");

    tools.jobs().hold(true);
    let e = ok(&tools, "edit", dir.edit(json!([auto(m.0)])));
    until(&tools, &e["job"], Duration::from_secs(30), running);
    std::fs::write(dir.path(".trip.spherecut.history"), b"not a history").unwrap();
    tools.jobs().hold(false);
    let j = until(&tools, &e["job"], Duration::from_secs(60), ended);
    eprintln!("over a rewritten history: {j}");
    said(&j).unwrap();
    let s = steps(&tools, &dir);
    let labels: Vec<&str> = s.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, ["Exposure match"], "{s:?}");
}
