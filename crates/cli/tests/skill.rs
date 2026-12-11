//! `spherecut agents install-skill --dry-run` finds its folders through
//! `spherecut_core::dirs` (M3 plan 17's first sentence and 22.1's
//! done-when, "`skill.rs` on `core::dirs` with its tests unchanged"): the
//! binary run under a cleared environment of the test's own, with `HOME`
//! a folder of the test's and `XDG_DATA_HOME` absolute, relative and
//! unset. Nothing is written, and nothing outside the test's folder is
//! read.
//!
//! Budget (4.1 rule 5, 19.6): its 0.1 s share of 19.6's "exposure and
//! profiles ≤ 3 s each", unmeasured: the unit measures it and reports
//! what it takes, and never meets it by cutting a check or a control.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;
use std::time::Instant;

use spherecut_testkit::control::must_fail;

/// The suite's share, in seconds, of M3 plan 19.6's profiles row: printed
/// against, never enforced.
const BUDGET_S: f64 = 0.1;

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

/// A folder of the test's own under cargo's temporary folder, removed
/// with what it holds when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("skill-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// `spherecut agents install-skill --dry-run`, run in `dir` under an
/// environment of `vars` alone, but for the loader's path where this
/// process has one (`cargo xtask compat` finds its FFmpeg through it, as
/// `tests/mcp.rs`'s `codex_s_environment_is_enough` keeps it).
fn dry_run(dir: &Path, vars: &[(&str, &OsStr)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_spherecut"));
    c.args(["agents", "install-skill", "--dry-run"])
        .current_dir(dir)
        .env_clear();
    if let Some(v) = std::env::var_os("LD_LIBRARY_PATH") {
        c.env("LD_LIBRARY_PATH", v);
    }
    for (k, v) in vars {
        c.env(k, v);
    }
    c.output().unwrap()
}

/// Every path under `dir`, sorted.
fn listing(dir: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let path = e.unwrap().path();
            if path.symlink_metadata().unwrap().is_dir() {
                todo.push(path.clone());
            }
            all.push(path);
        }
    }
    all.sort();
    all
}

/// The check: the run's "would write" line, compared whole, names
/// `file`.
fn writes(out: &Output, file: &Path) -> Result<(), String> {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let want = format!("would write {}", file.display());
    match stdout.lines().find(|l| l.starts_with("would write ")) {
        Some(line) if line == want => Ok(()),
        other => Err(format!("{other:?}, not {want:?}")),
    }
}

/// `install-skill` takes its folders from `spherecut_core::dirs` as it
/// took them by hand: the skill under an absolute `XDG_DATA_HOME`, else
/// under `HOME/.local/share` when the value is relative, empty or unset,
/// and the links under `HOME`; and no run without an absolute `HOME`,
/// in the words it always had. Each run is in a folder of the test's
/// own, so that even a relative value would land inside it, and none
/// writes anything. Control: the check of the "would write" line,
/// handed the folder a rule that kept the relative value would name,
/// fails on that run.
#[test]
fn install_skill_finds_its_folders_through_core_dirs() {
    let _time = timed("install_skill_finds_its_folders_through_core_dirs");
    let t = Dir::new("dirs");
    let (home, data) = (t.0.join("home"), t.0.join("data"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let before = listing(&t.0);

    let skill = |data: &Path| data.join("spherecut/skills/spherecut");
    let said = |data: &Path| {
        let folder = skill(data);
        format!(
            "would write {}\nwould link {} to {}\nwould link {} to {}\n",
            folder.join("SKILL.md").display(),
            home.join(".claude/skills/spherecut").display(),
            folder.display(),
            home.join(".agents/skills/spherecut").display(),
            folder.display(),
        )
    };

    // An absolute XDG_DATA_HOME is the data folder.
    let out = dry_run(
        &t.0,
        &[
            ("HOME", home.as_os_str()),
            ("XDG_DATA_HOME", data.as_os_str()),
        ],
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    eprintln!("absolute: {:?}\n{stdout}", out.status);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert_eq!(stdout, said(&data));
    writes(&out, &skill(&data).join("SKILL.md")).unwrap();

    // A relative, an empty or an unset one is HOME's .local/share.
    let local = home.join(".local/share");
    for value in [Some("data"), Some(""), None] {
        let mut vars = vec![("HOME", home.as_os_str())];
        if let Some(v) = value {
            vars.push(("XDG_DATA_HOME", OsStr::new(v)));
        }
        let out = dry_run(&t.0, &vars);
        let stdout = String::from_utf8_lossy(&out.stdout);
        eprintln!("XDG_DATA_HOME {value:?}: {:?}\n{stdout}", out.status);
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        assert_eq!(stdout, said(&local), "XDG_DATA_HOME {value:?}");
        writes(&out, &skill(&local).join("SKILL.md")).unwrap();
        if value == Some("data") {
            // The control: the folder a rule that kept the relative value
            // would name, taken from the run's folder.
            let kept = Path::new("data/spherecut/skills/spherecut/SKILL.md");
            let e = must_fail("the relative XDG_DATA_HOME kept", writes(&out, kept));
            eprintln!("control: {e}");
        }
    }

    // No absolute HOME, no run, whatever XDG_DATA_HOME is.
    for value in [Some("home"), None] {
        let mut vars = vec![("XDG_DATA_HOME", data.as_os_str())];
        if let Some(v) = value {
            vars.push(("HOME", OsStr::new(v)));
        }
        let out = dry_run(&t.0, &vars);
        let stderr = String::from_utf8_lossy(&out.stderr);
        eprintln!("HOME {value:?}: {:?}\n{stderr}", out.status);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert_eq!(stderr, "error: HOME isn't set to an absolute path\n");
        assert!(out.stdout.is_empty(), "{out:?}");
    }

    // A dry run writes nothing.
    assert_eq!(listing(&t.0), before);
}
