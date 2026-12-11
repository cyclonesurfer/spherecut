//! A stitch profile end to end through the binaries (M3 plan 17, 14's
//! `apply_profile` row): applied through `spherecut call edit` and
//! rendered by `spherecut frame --project` the same, byte for byte, after
//! its file is edited and after it is deleted; and reached only beneath
//! a read root (D45). Every step is a run of the binary on the CLI
//! tests' synthetic master (synth's serial, never Pat's), in a folder of
//! the test's own: `clip/` holds the master and the projects and is the
//! read root and the write root of every call, and `config/`, beside it,
//! is every binary's `XDG_CONFIG_HOME`, so its stitch profile store
//! (`camera::profile::root`) is the one any binary would find a stitch
//! profile in; a call reaches it only when it names it as a second read
//! root.
//!
//! Budget (4.1 rule 5, 19.6): its 0.2 s share of 19.6's "exposure and
//! profiles ≤ 3 s each", which it overruns: each test runs the binary
//! several times, and the first renders four frames on lavapipe, each
//! `frame` a process that opens its own device. The measured times are
//! in the slice note; the share is never met by cutting a check, a
//! control or a frame.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::Instant;

use serde_json::{Value, json};
use spherecut_camera::profile::{self, Saved};
use spherecut_core::dirs;
use spherecut_core::project::{DualFisheye, MediaId, Source, file};
use spherecut_testkit::control::must_fail;

#[allow(dead_code)]
mod insv;

/// The suite's share, in seconds, of M3 plan 19.6's profiles row: printed
/// against, never enforced.
const BUDGET_S: f64 = 0.2;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the suite has run, against the suite's share. The tests run
/// side by side, so the last line printed is the suite's time.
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
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s share of profiles' 3 s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

// ---------------------------------------------------------------------
// Folders and runs

/// A test's own directory, removed with what it holds when dropped, so
/// also when the test fails.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("profile-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        TempDir(d)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// A test's folders, each absolute: `clip`, the master's and the
/// projects', every call's read root and write root; `config`, beside it
/// and outside it, every binary's config home (its `XDG_CONFIG_HOME`,
/// [`spherecut`]), whose stitch profile store is `root`; and `out`, the
/// frames'.
struct Layout {
    dir: TempDir,
    clip: PathBuf,
    config: PathBuf,
    root: PathBuf,
    out: PathBuf,
    master: PathBuf,
}

fn layout(name: &str) -> Layout {
    let dir = TempDir::new(name);
    let clip = dir.0.join("clip");
    let config = dir.0.join("config");
    let out = dir.0.join("out");
    for d in [&clip, &config, &out] {
        std::fs::create_dir_all(d).unwrap();
    }
    let master = insv::master(&clip, insv::MASTER, None).path;
    let root = profile::root(&config);
    let l = Layout {
        root,
        dir,
        clip,
        config,
        out,
        master,
    };
    // The link: the command `spherecut` builds, read for the environment
    // its binary would run with, finds its stitch profile store at
    // `root`, so editing or deleting a stitch profile there is what any
    // binary would see, and dropping `config/` from that command fails
    // here. Control: the same check on the runner's own environment,
    // which `spherecut` gave every binary before the M3.16 review's P1,
    // names another store.
    let cmd = spherecut(&l);
    store_at(|name| as_run(&cmd, name), &l.root).unwrap();
    let e = must_fail(
        "the runner's own environment, read as naming the test's store",
        store_at(|name| std::env::var_os(name), &l.root),
    );
    assert!(e.starts_with("the binaries' store is "), "{e}");
    eprintln!("  control: the runner's own environment: {e}");
    l
}

/// The variable `name` as the binary `cmd` runs would read it: `cmd`'s
/// own setting where it sets or removes it (a removed variable reads as
/// unset), else the test's, since `cmd` inherits the test's environment
/// ([`spherecut`] clears none of it).
fn as_run(cmd: &Command, name: &str) -> Option<OsString> {
    match cmd.get_envs().find(|(n, _)| *n == name) {
        Some((_, value)) => value.map(OsStr::to_owned),
        None => std::env::var_os(name),
    }
}

/// Whether a binary whose environment `var` gives finds its stitch
/// profile store at `root`, by core's own rule for the config home
/// (`dirs::config_home_from`, which `dirs::config_home` reads the
/// process's environment through).
fn store_at(var: impl Fn(&str) -> Option<OsString>, root: &Path) -> Result<(), String> {
    let found = dirs::config_home_from(var).map(|home| profile::root(&home));
    if found.as_deref() == Some(root) {
        Ok(())
    } else {
        Err(format!(
            "the binaries' store is {found:?}, not {}",
            root.display()
        ))
    }
}

/// The binary, with none of the variables that would change what it
/// does and `config/` its `XDG_CONFIG_HOME`, run in the test's folder
/// (which is no root: a `--read-root` given replaces the working
/// directory). `HOME` stays the runner's: `XDG_CONFIG_HOME`, absolute, is
/// read first, and Mesa keeps its shader cache under `HOME`, so a fresh
/// one would compile the first `frame`'s shaders cold. [`layout`] reads
/// this command's environment to hold the link.
fn spherecut(l: &Layout) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_spherecut"));
    cmd.env_remove("SPHERECUT_LOG")
        .env_remove("SPHERECUT_ADAPTER")
        .env_remove("SPHERECUT_DEBUG_PANIC")
        .env_remove(spherecut_export::source::switch::SKIP_LOCK_ENV)
        .env("XDG_CONFIG_HOME", &l.config)
        .current_dir(&l.dir.0)
        .stdin(Stdio::null());
    cmd
}

/// What a `spherecut call` gave: its exit status and its one document.
struct Called {
    status: Option<i32>,
    doc: Value,
}

/// `spherecut call <tool> <args>` with `reads` its read roots and `clip`
/// its write root, every path absolute; it prints the run's time.
fn call(l: &Layout, tool: &str, args: &Value, reads: &[&Path]) -> Called {
    let mut cmd = spherecut(l);
    cmd.args(["call", tool, &args.to_string()]);
    for r in reads {
        cmd.arg("--read-root").arg(r);
    }
    cmd.arg("--allow-write").arg("--write-root").arg(&l.clip);
    let began = Instant::now();
    let out = cmd.output().unwrap();
    eprintln!(
        "  spherecut call {tool}: {:.3} s",
        began.elapsed().as_secs_f64()
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(stdout.lines().count(), 1, "one document: {stdout}");
    let doc: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(doc["schema"], "spherecut.call/1", "{doc}");
    assert_eq!(doc["ok"], doc.get("error").is_none(), "{doc}");
    Called {
        status: out.status.code(),
        doc,
    }
}

/// `call`, which must have run: its result.
fn ok(l: &Layout, tool: &str, args: &Value, reads: &[&Path]) -> Value {
    let c = call(l, tool, args, reads);
    assert_eq!(c.status, Some(0), "{tool}: {}", c.doc);
    assert_eq!(c.doc["ok"], true, "{tool}: {}", c.doc);
    assert_eq!(c.doc["warnings"], json!([]), "{tool}: {}", c.doc);
    c.doc["result"].clone()
}

/// The project `name` in `clip`, made by `project` with `create` from the
/// master, and its media's id.
fn created(l: &Layout, name: &str) -> (PathBuf, u64) {
    let p = l.clip.join(name);
    let r = ok(
        l,
        "project",
        &json!({"file": p, "create": {"media": l.master}}),
        &[&l.clip],
    );
    assert_eq!(r["created"], true, "{r}");
    assert_eq!(r["revision"], 0, "{r}");
    let media = r["media"].as_array().unwrap();
    assert_eq!(media.len(), 1, "{r}");
    assert_eq!(media[0]["source"]["kind"], "dual_fisheye", "{r}");
    (p, media[0]["id"].as_u64().unwrap())
}

/// Media `id`'s source in the project file at `p`, read on the test's
/// thread.
fn fisheye(p: &Path, id: u64) -> DualFisheye {
    let project = file::load(p).unwrap();
    let m = project.media_by_id(MediaId(id)).unwrap();
    match &m.source {
        Source::DualFisheye(d) => (**d).clone(),
        other => panic!("media {id} isn't a camera's pair: {other:?}"),
    }
}

/// `edit`'s arguments that apply the stitch profile at `path` to media
/// `id` of the project at `p`.
fn apply(p: &Path, id: u64, path: &Path) -> Value {
    json!({"file": p, "edits": [{"op": "apply_profile", "media": id, "path": path}]})
}

/// `spherecut frame --project <project> -o <out>`, on lavapipe and
/// decoding in software, which must write `out`; it prints the run's
/// time.
fn frame(l: &Layout, project: &Path, out: &Path) {
    let began = Instant::now();
    let o = spherecut(l)
        .args([
            OsStr::new("frame"),
            OsStr::new("--project"),
            project.as_os_str(),
            OsStr::new("-o"),
            out.as_os_str(),
            OsStr::new("--adapter"),
            OsStr::new("cpu"),
            OsStr::new("--decoder"),
            OsStr::new("software"),
            OsStr::new("--json"),
        ])
        .output()
        .unwrap();
    eprintln!(
        "  spherecut frame --project {}: {:.3} s",
        project.file_name().unwrap().to_string_lossy(),
        began.elapsed().as_secs_f64()
    );
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert_eq!(
        o.status.code(),
        Some(0),
        "frame --project {}: {stdout} / {stderr}",
        project.display()
    );
    assert!(
        out.is_file(),
        "{} written: {stdout} / {stderr}",
        out.display()
    );
}

/// Whether the frames at `a` and `b` are the same bytes, and if not, how
/// many bytes and which differ first.
fn same_bytes(a: &Path, b: &Path) -> Result<(), String> {
    let (x, y) = (std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    if x == y {
        return Ok(());
    }
    let first = x.iter().zip(&y).position(|(p, q)| p != q);
    Err(format!(
        "{} ({} bytes) and {} ({} bytes) differ, first at byte {first:?}",
        a.display(),
        x.len(),
        b.display(),
        y.len()
    ))
}

/// Whether `project`'s summary, as `project` gives it, names `name` as
/// its one media's stitch profile.
fn names_profile(summary: &Value, name: &str) -> Result<(), String> {
    let given = &summary["media"][0]["source"]["profile"];
    if given == name {
        Ok(())
    } else {
        Err(format!(
            "the stitch profile is {given}, not {name:?}: {summary}"
        ))
    }
}

/// `save`, which must write, of `profile`.
fn save(l: &Layout, profile: &profile::Profile) -> Saved {
    let saved = profile::save(&l.root, profile).unwrap();
    assert!(saved.path.starts_with(&l.root), "{}", saved.path.display());
    saved
}

// ---------------------------------------------------------------------
// The tests

/// M3 plan 17's "a later edit of the profile never changes an old
/// project" and test 4, "a project whose profile was deleted renders the
/// same", through the binaries: a stitch profile `warm` of the master's
/// camera (both lenses yawed 2°) is saved into the store under `config/`
/// and applied to project `p` by `spherecut call edit` with `config/` a
/// second read root (exit 0, revision 1, no warning, the calibration
/// being the media's own); `p` then renders the same frame after `warm`
/// is saved again with another tune (both lenses yawed −2°) and after the
/// store is removed, and its summary still names `warm` at revision 1.
/// `config/` is every binary's `XDG_CONFIG_HOME` ([`layout`] holds the
/// link with its control), so the store edited and removed is the one any
/// binary would look in, and the same frames show that no binary reads
/// the store to render. Controls: the same byte check on `p`'s frame
/// against twin project `q`'s, made the same way with the edited `warm`
/// applied, fails, so the check sees the tune; and the "names `warm`"
/// check on `q`'s summary before its apply fails, so it reads the stitch
/// profile's name and not a default.
#[test]
fn a_profile_applied_through_the_cli_renders_the_same_after_its_file_is_deleted() {
    let _time =
        timed("a_profile_applied_through_the_cli_renders_the_same_after_its_file_is_deleted");
    let l = layout("deleted");
    let (p, id) = created(&l, "p.spherecut");
    let (q, q_id) = created(&l, "q.spherecut");
    let roots: [&Path; 2] = [&l.clip, &l.config];

    // warm, of the media's own source: a tune alone, the X5's row being
    // provisional.
    let source = fisheye(&p, id);
    let mut warm = profile::of_source("warm", &source, 0).unwrap();
    assert_eq!(warm.geometry, None, "a provisional geometry isn't kept");
    for lens in &mut warm.tune.lenses {
        lens.ypr_deg = [2.0, 0.0, 0.0];
    }
    assert_ne!(warm.tune, source.tune, "warm's tune is its own");
    let saved = save(&l, &warm);

    let r = ok(&l, "edit", &apply(&p, id, &saved.path), &roots);
    assert_eq!(r["revision"], 1, "{r}");
    assert_eq!(r["label"], "Apply profile", "{r}");
    assert_eq!(r["warnings"], json!([]), "no other_calibration: {r}");
    let summary = ok(&l, "project", &json!({"file": p}), &[&l.clip]);
    names_profile(&summary, "warm").unwrap();
    assert_eq!(summary["media"][0]["source"]["tune"], json!(warm.tune));
    assert_eq!(fisheye(&p, id).profile, Some(saved.reference.clone()));
    let a = l.out.join("a.png");
    frame(&l, &p, &a);

    // warm edited: saved again under its name with another tune.
    let was = std::fs::read(&saved.path).unwrap();
    let mut edited = warm.clone();
    for lens in &mut edited.tune.lenses {
        lens.ypr_deg = [-2.0, 0.0, 0.0];
    }
    let saved_again = save(&l, &edited);
    assert_eq!(saved_again.path, saved.path, "the same file");
    assert_ne!(
        std::fs::read(&saved.path).unwrap(),
        was,
        "warm's file holds other bytes"
    );
    let b = l.out.join("b.png");
    frame(&l, &p, &b);
    same_bytes(&a, &b).unwrap();

    // Control: q, made as p was, with warm as edited applied, renders
    // other bytes; and q's summary named no stitch profile before.
    let before = ok(&l, "project", &json!({"file": q}), &[&l.clip]);
    let e = must_fail(
        "q's summary before its apply, read as naming warm",
        names_profile(&before, "warm"),
    );
    eprintln!("  control: {e}");
    let r = ok(&l, "edit", &apply(&q, q_id, &saved.path), &roots);
    assert_eq!(r["revision"], 1, "{r}");
    names_profile(&ok(&l, "project", &json!({"file": q}), &[&l.clip]), "warm").unwrap();
    let c = l.out.join("c.png");
    frame(&l, &q, &c);
    let e = must_fail(
        "p's frame against q's, made the same way with the edited tune applied",
        same_bytes(&a, &c),
    );
    eprintln!("  control: {e}");

    // The store removed, warm with it.
    std::fs::remove_dir_all(&l.config).unwrap();
    assert!(!saved.path.exists());
    let d = l.out.join("d.png");
    frame(&l, &p, &d);
    same_bytes(&a, &d).unwrap();
    let summary = ok(&l, "project", &json!({"file": p}), &[&l.clip]);
    assert_eq!(summary["revision"], 1, "{summary}");
    names_profile(&summary, "warm").unwrap();
}

/// The name `the_cli_reaches_a_profile_only_beneath_a_read_root` gives
/// its stitch profile, a marker used nowhere else in the test or its
/// folders.
const MARKER: &str = "zq7reach";

/// M3 plan 17's "Agents reach profiles only beneath a read root (D45)",
/// through the binary: a stitch profile saved in the store under
/// `config/`, which lies beneath no read root and outside the write root
/// (which is read from too), is refused `outside_roots` at the edit's
/// `edits[0].path`, exit 1, the document quoting nothing of the file (the
/// profile is named with a marker, absent from it), and the project is
/// left as it was: the same bytes, revision 0, no stitch profile.
/// Controls: the marker search, run on the profile file's own bytes,
/// finds it; and the same edit with `config/` a read root applies, so
/// the `outside_roots` check run on its document fails: the refusal is
/// the root's, not a broken command's.
#[test]
fn the_cli_reaches_a_profile_only_beneath_a_read_root() {
    let _time = timed("the_cli_reaches_a_profile_only_beneath_a_read_root");
    let l = layout("reach");
    assert!(!l.config.starts_with(&l.clip), "config/ isn't under clip/");
    assert!(
        !l.dir.0.to_string_lossy().contains(MARKER),
        "the marker is in no folder's name"
    );
    let (p, id) = created(&l, "p.spherecut");
    let marked = profile::of_source(MARKER, &fisheye(&p, id), 0).unwrap();
    let saved = save(&l, &marked);
    let file_text = String::from_utf8(std::fs::read(&saved.path).unwrap()).unwrap();

    let refused_outside = |c: &Called| -> Result<(), String> {
        let e = &c.doc["error"];
        if c.status == Some(1)
            && c.doc["ok"] == false
            && e["code"] == "outside_roots"
            && e["argument"] == "edits[0].path"
        {
            Ok(())
        } else {
            Err(format!("exit {:?}: {}", c.status, c.doc))
        }
    };
    let quotes_nothing = |text: &str| -> Result<(), String> {
        if text.contains(MARKER) {
            Err(format!("{MARKER} in {text}"))
        } else {
            Ok(())
        }
    };

    let kept = std::fs::read(&p).unwrap();
    let c = call(&l, "edit", &apply(&p, id, &saved.path), &[&l.clip]);
    refused_outside(&c).unwrap();
    quotes_nothing(&c.doc.to_string()).unwrap();
    let e = must_fail(
        "the stitch profile file's own text, searched for the marker",
        quotes_nothing(&file_text),
    );
    assert!(e.starts_with(MARKER), "{e}");
    eprintln!("  control: the marker is in the stitch profile file's text");
    assert_eq!(std::fs::read(&p).unwrap(), kept, "the project's bytes");
    let summary = ok(&l, "project", &json!({"file": p}), &[&l.clip]);
    assert_eq!(summary["revision"], 0, "{summary}");
    assert_eq!(
        summary["media"][0]["source"]["profile"],
        Value::Null,
        "{summary}"
    );

    // Control: with config/ a read root, the same edit applies.
    let c = call(
        &l,
        "edit",
        &apply(&p, id, &saved.path),
        &[&l.clip, &l.config],
    );
    assert_eq!(c.status, Some(0), "{}", c.doc);
    assert_eq!(c.doc["result"]["revision"], 1, "{}", c.doc);
    let e = must_fail(
        "the same edit with config/ a read root, read as outside the roots",
        refused_outside(&c),
    );
    eprintln!("  control: {e}");
}
