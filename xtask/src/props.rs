//! `cargo xtask props`: the property tests of the crates a slice
//! touched, and of the crates that depend on them, at 100,000 cases (M3
//! plan 4.1 rule 6; the review's F060).
//!
//! `cargo xtask check` runs every property at its default, 256 cases,
//! and before this command the 100,000-case run was asked only of a
//! property whose own test file a slice touched, so a change to the code
//! a property holds reran it at 256. The command plans its run in three
//! steps, and `--list` prints the plan and runs nothing.
//!
//! **The touched crates** come from `git diff --name-only --no-renames`
//! against `--base` (by default the merge base of `HEAD` and `main`),
//! with the working tree's untracked files: a path in a workspace
//! crate's folder (`crates/<folder>/` or `xtask/`) touches that crate,
//! and a file moved from one crate to another is a path in each, so it
//! touches both. Outside every
//! crate, the root `Cargo.toml`, `Cargo.lock`, a `rust-toolchain` file
//! and `.cargo/` touch every crate, since each changes what every crate
//! is built from; any other path (a doc, a script, a lint's
//! configuration) touches none. `--crates a,b` names the touched crates
//! outright, by package name, and reads no diff.
//!
//! **Their dependents** are the workspace crates whose tests link a
//! touched crate, from `cargo metadata`: a crate that reaches it through
//! its own dependencies or dev-dependencies and, past those, through
//! normal dependencies, since a dependency's dev-dependencies are linked
//! into its own tests alone. Build dependencies link into no test.
//!
//! **The property targets** of each such crate are its library target
//! and its test targets whose sources name `proptest` or read
//! `PROPTEST_CASES`. A target's sources are its root file, and with a
//! root named `lib.rs` or `main.rs` every `.rs` file under the root's
//! folder (a crate's `src/`, or a test target's own folder such as
//! `tests/lock/`). A module a test target takes from a folder beside it
//! (`mod common;`) isn't followed, so a property belongs in the
//! target's own file or folder. A target that only mentions the words is
//! run as well, which costs its usual time.
//!
//! Each target runs alone, as `PROPTEST_CASES=100000 cargo test -p
//! <package> --lib` or `--test <name>`, in the dev profile, and the
//! command prints each target's tests and wall time and the total. It
//! exits non-zero when a target's test fails, when a chosen target ran
//! no test, when a test binary dies, and, before anything runs, while a
//! variable that blesses is on. A diff that touches no crate exits 0 and
//! says so. It runs no other xtask command.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;

use crate::fit_matrix::cargo_teed;
use crate::hw_test::{self, Outcome};
use crate::workspace_root;

/// How many cases each property runs.
const CASES: &str = "100000";

/// The words that make a target a property target.
const NEEDLES: [&str; 2] = ["proptest", "PROPTEST_CASES"];

/// The paths outside every crate that touch every crate: a path equal
/// to one, or under one that ends in `/`.
const TOUCH_ALL: [&str; 5] = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain",
    "rust-toolchain.toml",
    ".cargo/",
];

#[derive(clap::Args)]
pub struct Args {
    /// The diff's other end, a commit, branch or tag: the crates touched
    /// are those the working tree changes against it. By default, the
    /// merge base of HEAD and main.
    #[arg(long, value_name = "REV", conflicts_with = "crates")]
    base: Option<String>,
    /// The touched crates, by package name, in place of a diff.
    #[arg(long, value_name = "A,B", value_delimiter = ',')]
    crates: Vec<String>,
    /// Print the plan, and run nothing.
    #[arg(long)]
    list: bool,
}

/// A dependency of a workspace crate on another.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dep {
    /// The package depended on.
    name: String,
    /// A dev-dependency: linked into the crate's tests alone.
    dev: bool,
}

/// What a target is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Lib,
    Test,
}

/// A library or test target of a workspace crate.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Target {
    package: String,
    kind: Kind,
    /// The target's name: a test target's is what `--test` takes.
    name: String,
    /// Its root source file.
    src: PathBuf,
}

impl Target {
    /// The cargo arguments that run the target's tests alone.
    fn cargo_args(&self) -> Vec<&str> {
        let mut args = vec!["test", "-p", &self.package];
        match self.kind {
            Kind::Lib => args.push("--lib"),
            Kind::Test => args.extend(["--test", &self.name]),
        }
        args.extend(["--color", "never"]);
        args
    }

    /// The target as the plan and the results name it.
    fn label(&self) -> String {
        match self.kind {
            Kind::Lib => format!("{} --lib", self.package),
            Kind::Test => format!("{} --test {}", self.package, self.name),
        }
    }
}

/// A workspace crate, as `cargo metadata` gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Package {
    name: String,
    /// Its folder, which holds its manifest.
    dir: PathBuf,
    /// Its normal and dev-dependencies on other workspace crates.
    deps: Vec<Dep>,
    /// Its library and test targets.
    targets: Vec<Target>,
}

/// The workspace's crates.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Workspace {
    root: PathBuf,
    packages: Vec<Package>,
}

impl Workspace {
    /// The workspace `cargo metadata --format-version 1 --no-deps`
    /// describes in `json`.
    fn from_metadata(json: &str) -> Result<Workspace> {
        let doc: Value = serde_json::from_str(json).context("cargo metadata's JSON")?;
        let text = |v: &Value, key: &str| -> Result<String> {
            v[key]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| anyhow!("cargo metadata: no `{key}` in {v}"))
        };
        let list = |v: &Value, key: &str| -> Result<Vec<Value>> {
            v[key]
                .as_array()
                .cloned()
                .ok_or_else(|| anyhow!("cargo metadata: no `{key}` list"))
        };
        let root = PathBuf::from(text(&doc, "workspace_root")?);
        let found = list(&doc, "packages")?;
        // With --no-deps the packages are the workspace's own.
        let members: BTreeSet<String> = found
            .iter()
            .map(|p| text(p, "name"))
            .collect::<Result<_>>()?;
        let mut packages = Vec::new();
        for package in &found {
            let name = text(package, "name")?;
            let manifest = PathBuf::from(text(package, "manifest_path")?);
            let dir = manifest.parent().unwrap_or(&root).to_path_buf();
            let mut deps = Vec::new();
            for dep in list(package, "dependencies")? {
                let on = text(&dep, "name")?;
                let dev = match dep["kind"].as_str() {
                    None => false,
                    Some("dev") => true,
                    // A build script's dependency links into no test.
                    Some(_) => continue,
                };
                if members.contains(&on) {
                    deps.push(Dep { name: on, dev });
                }
            }
            let mut targets = Vec::new();
            for target in list(package, "targets")? {
                let kinds = list(&target, "kind")?;
                let is = |kind: &str| kinds.iter().any(|k| k.as_str() == Some(kind));
                let kind = if is("lib") {
                    Kind::Lib
                } else if is("test") {
                    Kind::Test
                } else {
                    continue;
                };
                targets.push(Target {
                    package: name.clone(),
                    kind,
                    name: text(&target, "name")?,
                    src: PathBuf::from(text(&target, "src_path")?),
                });
            }
            packages.push(Package {
                name,
                dir,
                deps,
                targets,
            });
        }
        Ok(Workspace { root, packages })
    }

    fn names(&self) -> BTreeSet<String> {
        self.packages.iter().map(|p| p.name.clone()).collect()
    }
}

/// The source files a plan reads.
trait Tree {
    /// Every `.rs` file under `dir`, at any depth.
    fn rust_files(&self, dir: &Path) -> Vec<PathBuf>;
    /// A file's text, if it can be read.
    fn read(&self, file: &Path) -> Option<String>;
}

/// The files on disk.
struct Disk;

impl Tree for Disk {
    fn rust_files(&self, dir: &Path) -> Vec<PathBuf> {
        let mut found = Vec::new();
        let mut folders = vec![dir.to_path_buf()];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension() == Some(OsStr::new("rs")) {
                    found.push(path);
                }
            }
        }
        found.sort();
        found
    }

    fn read(&self, file: &Path) -> Option<String> {
        std::fs::read_to_string(file).ok()
    }
}

/// Which crates a change touches.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Touched {
    crates: BTreeSet<String>,
    /// The first path that touches every crate, if one did.
    every: Option<String>,
    /// How many of the paths lie outside every crate and touch none.
    elsewhere: usize,
}

/// The crates `changed` touches: paths relative to the workspace's root,
/// as git prints them.
fn touched(ws: &Workspace, changed: &[String]) -> Touched {
    let mut found = Touched {
        crates: BTreeSet::new(),
        every: None,
        elsewhere: 0,
    };
    for path in changed {
        let full = ws.root.join(path);
        // The crate whose folder holds the path, the innermost if one
        // crate's folder lay in another's.
        let owner = ws
            .packages
            .iter()
            .filter(|p| full.starts_with(&p.dir))
            .max_by_key(|p| p.dir.components().count());
        let all = TOUCH_ALL.iter().any(|rule| match rule.strip_suffix('/') {
            Some(folder) => Path::new(path).starts_with(folder),
            None => path == rule,
        });
        match owner {
            Some(package) => {
                found.crates.insert(package.name.clone());
            }
            None if all => {
                found.every.get_or_insert_with(|| path.clone());
            }
            None => found.elsewhere += 1,
        }
    }
    if found.every.is_some() {
        found.crates = ws.names();
    }
    found
}

/// How a planner widens the touched crates to the crates it runs.
type Reach = fn(&Workspace, &BTreeSet<String>) -> BTreeSet<String>;

/// The touched crates and every crate whose tests link one: through its
/// own normal and dev-dependencies and, past those, through normal
/// dependencies.
fn linked_by_tests(ws: &Workspace, touched: &BTreeSet<String>) -> BTreeSet<String> {
    // The crates whose libraries link a touched one: the touched crates
    // and whatever reaches one through normal dependencies.
    let mut linked: BTreeSet<String> = touched
        .iter()
        .filter(|name| ws.packages.iter().any(|p| &p.name == *name))
        .cloned()
        .collect();
    loop {
        let more: Vec<String> = ws
            .packages
            .iter()
            .filter(|p| !linked.contains(&p.name))
            .filter(|p| p.deps.iter().any(|d| !d.dev && linked.contains(&d.name)))
            .map(|p| p.name.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        linked.extend(more);
    }
    // A crate's tests link its dev-dependencies as well, and theirs are
    // not linked by anything further on.
    let by_dev: Vec<String> = ws
        .packages
        .iter()
        .filter(|p| p.deps.iter().any(|d| d.dev && linked.contains(&d.name)))
        .map(|p| p.name.clone())
        .collect();
    linked.extend(by_dev);
    linked
}

/// Whether `target`'s sources name proptest or read `PROPTEST_CASES`.
fn is_property(target: &Target, tree: &dyn Tree) -> bool {
    let root = target.src.file_name().and_then(OsStr::to_str);
    let files = match (root, target.src.parent()) {
        (Some("lib.rs" | "main.rs"), Some(folder)) => tree.rust_files(folder),
        _ => vec![target.src.clone()],
    };
    files.iter().any(|file| {
        tree.read(file)
            .is_some_and(|text| NEEDLES.iter().any(|needle| text.contains(needle)))
    })
}

/// What a run would do.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    touched: Touched,
    /// The touched crates with their dependents.
    crates: BTreeSet<String>,
    /// The property targets of those crates, by package and target.
    targets: Vec<Target>,
}

/// The plan for a change of `changed`: the crates it touches, those
/// `reach` adds, and their property targets.
fn plan(ws: &Workspace, changed: &[String], tree: &dyn Tree, reach: Reach) -> Plan {
    plan_of(ws, touched(ws, changed), tree, reach)
}

/// The plan for `touched`.
fn plan_of(ws: &Workspace, touched: Touched, tree: &dyn Tree, reach: Reach) -> Plan {
    let crates = reach(ws, &touched.crates);
    let mut targets: Vec<Target> = ws
        .packages
        .iter()
        .filter(|p| crates.contains(&p.name))
        .flat_map(|p| &p.targets)
        .filter(|t| is_property(t, tree))
        .cloned()
        .collect();
    targets.sort();
    Plan {
        touched,
        crates,
        targets,
    }
}

/// One target's run.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ran {
    /// The tests that passed, by name.
    passed: Vec<String>,
}

/// What a target's run came to: `cargo_ok` is cargo's exit status and
/// `output` what cargo and libtest printed. An error names what failed:
/// a test, a binary that died, a build that didn't finish, or a target
/// that ran no test.
fn judged(cargo_ok: bool, output: &str) -> Result<Ran, String> {
    let binaries: Vec<hw_test::BinaryRun> = hw_test::split_by_binary(output)
        .iter()
        .map(|(_, text)| hw_test::parse_run(text))
        .collect();
    if binaries.is_empty() {
        return Err("cargo ran no test binary".into());
    }
    let mut passed = Vec::new();
    let mut failed = Vec::new();
    for binary in &binaries {
        for (name, outcome) in &binary.results {
            match outcome {
                Outcome::Passed => passed.push(name.clone()),
                _ => failed.push(name.clone()),
            }
        }
        if let Some(problem) = binary.problem() {
            return Err(format!("the test binary {problem}"));
        }
    }
    if !failed.is_empty() {
        return Err(format!("{} failed", failed.join(", ")));
    }
    if !cargo_ok {
        return Err("cargo failed though no test did".into());
    }
    if passed.is_empty() {
        return Err("the target ran no test".into());
    }
    Ok(Ran { passed })
}

/// A git command's stdout, in the workspace's root.
fn git(args: &[&str]) -> Result<String> {
    git_in(&workspace_root(), args)
}

/// A git command's stdout, in `dir`.
fn git_in(dir: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .with_context(|| format!("could not run `git {}`", args.join(" ")))?;
    if !out.status.success() {
        bail!(
            "`git {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `git diff`'s arguments for the paths a tree changes against `base`.
///
/// `--no-renames`: git pairs a file removed with one added that is like
/// it, by default, and `--name-only` then lists the new path alone, so
/// a file moved out of a crate would leave that crate untouched and its
/// properties at 256 cases. Unpaired, the move is a path in each crate.
fn diff_args(base: &str) -> [&str; 5] {
    ["diff", "--name-only", "--no-renames", base, "--"]
}

/// The paths the working tree changes against `base`, untracked files
/// among them.
fn changed_against(base: &str) -> Result<Vec<String>> {
    changed_in(&workspace_root(), base)
}

/// [`changed_against`], for the repository at `dir`.
fn changed_in(dir: &Path, base: &str) -> Result<Vec<String>> {
    let tracked = git_in(dir, &diff_args(base))?;
    let untracked = git_in(dir, &["ls-files", "--others", "--exclude-standard"])?;
    let paths: BTreeSet<String> = tracked
        .lines()
        .chain(untracked.lines())
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    Ok(paths.into_iter().collect())
}

/// `secs` as the report prints a time.
fn seconds(elapsed: Duration) -> String {
    format!("{:.1} s", elapsed.as_secs_f64())
}

pub fn run(a: Args) -> Result<()> {
    if !a.list {
        crate::refuse_blessing(&|name: &str| std::env::var_os(name))?;
    }
    let metadata = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--no-deps"])
        .current_dir(workspace_root())
        .output()
        .context("could not run `cargo metadata`")?;
    if !metadata.status.success() {
        bail!(
            "`cargo metadata` failed: {}",
            String::from_utf8_lossy(&metadata.stderr).trim()
        );
    }
    let ws = Workspace::from_metadata(&String::from_utf8_lossy(&metadata.stdout))?;
    let plan = if a.crates.is_empty() {
        let base = match &a.base {
            Some(base) => base.clone(),
            None => git(&["merge-base", "HEAD", "main"])
                .context("no merge base of HEAD and main: name the diff's other end with --base")?
                .trim()
                .to_string(),
        };
        let changed = changed_against(&base)?;
        eprintln!("==> {} paths changed against {base}", changed.len());
        plan(&ws, &changed, &Disk, linked_by_tests)
    } else {
        let names = ws.names();
        if let Some(unknown) = a.crates.iter().find(|c| !names.contains(*c)) {
            bail!(
                "--crates {unknown}: no such crate in the workspace, whose crates are {}",
                names.into_iter().collect::<Vec<_>>().join(", ")
            );
        }
        let touched = Touched {
            crates: a.crates.iter().cloned().collect(),
            every: None,
            elsewhere: 0,
        };
        plan_of(&ws, touched, &Disk, linked_by_tests)
    };
    print_plan(&plan);
    if plan.targets.is_empty() {
        eprintln!("==> no property test to run: the change touches no crate that has one");
        return Ok(());
    }
    if a.list {
        return Ok(());
    }

    let mut failed: Vec<String> = Vec::new();
    let mut total = Duration::ZERO;
    for target in &plan.targets {
        eprintln!(
            "==> PROPTEST_CASES={CASES} cargo {}",
            target.cargo_args().join(" ")
        );
        let ran = cargo_teed(
            &target.cargo_args(),
            &[("PROPTEST_CASES", OsStr::new(CASES))],
            &[],
            false,
        );
        total += ran.elapsed;
        match judged(ran.ok, &ran.text) {
            Ok(found) => println!(
                "ok      {}: {} tests, {}",
                target.label(),
                found.passed.len(),
                seconds(ran.elapsed)
            ),
            Err(why) => {
                eprintln!("{}", ran.text.trim_end());
                println!(
                    "FAILED  {}: {why}, {}",
                    target.label(),
                    seconds(ran.elapsed)
                );
                failed.push(target.label());
            }
        }
    }
    println!(
        "{} property targets at {CASES} cases, {} failed, {}",
        plan.targets.len(),
        failed.len(),
        seconds(total)
    );
    if !failed.is_empty() {
        return Err(anyhow!("props failed: {}", failed.join("; ")));
    }
    Ok(())
}

/// Prints what a run would do: the touched crates and why, the crates
/// run, and each target's command.
fn print_plan(plan: &Plan) {
    let list = |names: &BTreeSet<String>| {
        if names.is_empty() {
            "none".to_string()
        } else {
            names.iter().cloned().collect::<Vec<_>>().join(", ")
        }
    };
    if let Some(path) = &plan.touched.every {
        println!("touched: every crate ({path} changed)");
    } else {
        println!("touched: {}", list(&plan.touched.crates));
    }
    if plan.touched.elsewhere > 0 {
        println!(
            "{} changed paths lie outside every crate and touch none",
            plan.touched.elsewhere
        );
    }
    let dependents: BTreeSet<String> = plan
        .crates
        .difference(&plan.touched.crates)
        .cloned()
        .collect();
    println!("their dependents: {}", list(&dependents));
    for target in &plan.targets {
        println!(
            "PROPTEST_CASES={CASES} cargo {}",
            target.cargo_args().join(" ")
        );
    }
    println!("{} property targets", plan.targets.len());
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use spherecut_testkit::control::must_fail;

    use super::*;

    /// A canned source tree: each file's text, by path.
    struct Canned(BTreeMap<PathBuf, String>);

    impl Tree for Canned {
        fn rust_files(&self, dir: &Path) -> Vec<PathBuf> {
            self.0
                .keys()
                .filter(|p| p.starts_with(dir) && p.extension() == Some(OsStr::new("rs")))
                .cloned()
                .collect()
        }

        fn read(&self, file: &Path) -> Option<String> {
            self.0.get(file).cloned()
        }
    }

    /// One crate of the canned workspace: its folder under `/w/crates`,
    /// its normal and dev-dependencies, and its sources with whether
    /// each names a property.
    struct Crate {
        folder: &'static str,
        deps: &'static [&'static str],
        dev: &'static [&'static str],
        /// Each source file under the folder, and its text.
        files: &'static [(&'static str, &'static str)],
    }

    /// Text that names a property through the macro, text that reads the
    /// case count without it, and text that does neither.
    const MACRO: &str = "use proptest::prelude::*;\nproptest! { }\n";
    const COUNT: &str = "fn cases() -> u32 { std::env::var(\"PROPTEST_CASES\").len() as u32 }\n";
    const PLAIN: &str = "#[test]\nfn holds() {}\n";

    /// Today's graph in small: camera on sphere; media on core and
    /// camera; synth on media; boundary on synth; and render on core and
    /// sphere, with media, synth and boundary among its
    /// dev-dependencies, so that render's tests link camera and its
    /// library doesn't.
    const CRATES: [Crate; 7] = [
        Crate {
            folder: "sphere",
            deps: &[],
            dev: &[],
            files: &[
                ("src/lib.rs", PLAIN),
                ("src/fisheye.rs", MACRO),
                ("tests/rig.rs", MACRO),
            ],
        },
        Crate {
            folder: "core",
            deps: &[],
            dev: &[],
            files: &[("src/lib.rs", PLAIN), ("tests/view_props.rs", MACRO)],
        },
        Crate {
            folder: "camera",
            deps: &["sphere"],
            dev: &[],
            files: &[
                ("src/lib.rs", PLAIN),
                ("tests/trailer.rs", MACRO),
                ("tests/strings.rs", MACRO),
                ("tests/records.rs", PLAIN),
            ],
        },
        Crate {
            folder: "media",
            deps: &["core", "camera"],
            dev: &[],
            files: &[
                ("src/lib.rs", PLAIN),
                ("src/mp4.rs", MACRO),
                ("tests/track_timing.rs", MACRO),
            ],
        },
        Crate {
            folder: "synth",
            deps: &["media"],
            dev: &["sphere"],
            files: &[
                ("src/lib.rs", PLAIN),
                ("tests/lens_against_sphere.rs", COUNT),
            ],
        },
        Crate {
            folder: "boundary",
            deps: &["synth", "sphere"],
            dev: &[],
            files: &[("src/lib.rs", PLAIN)],
        },
        Crate {
            folder: "render",
            deps: &["core", "sphere"],
            dev: &["media", "synth", "boundary"],
            files: &[
                ("src/lib.rs", PLAIN),
                ("tests/seam.rs", MACRO),
                ("tests/goldens.rs", PLAIN),
                // A target in a folder of its own, its property in a
                // module beside its root.
                ("tests/fit/main.rs", PLAIN),
                ("tests/fit/rules.rs", MACRO),
                // A folder two targets share isn't followed.
                ("tests/common/mod.rs", MACRO),
            ],
        },
    ];

    /// The canned workspace as `cargo metadata --no-deps` would print
    /// it, with a build dependency, a third-party dependency and a
    /// binary target that the planner must leave out.
    fn metadata() -> String {
        let packages: Vec<Value> = CRATES
            .iter()
            .map(|c| {
                let dir = format!("/w/crates/{}", c.folder);
                let dep = |name: &&str, kind: Value| {
                    serde_json::json!({
                        "name": format!("spherecut-{name}"),
                        "kind": kind,
                        "path": format!("/w/crates/{name}"),
                    })
                };
                let mut deps: Vec<Value> = c.deps.iter().map(|d| dep(d, Value::Null)).collect();
                deps.extend(c.dev.iter().map(|d| dep(d, "dev".into())));
                deps.push(serde_json::json!({"name": "glam", "kind": null}));
                if c.folder == "sphere" {
                    // A build script's dependency links into no test.
                    deps.push(dep(&"media", "build".into()));
                }
                let mut targets = vec![
                    serde_json::json!({
                        "kind": ["lib"],
                        "name": format!("spherecut_{}", c.folder),
                        "src_path": format!("{dir}/src/lib.rs"),
                    }),
                    serde_json::json!({
                        "kind": ["bin"],
                        "name": "tool",
                        "src_path": format!("{dir}/src/main.rs"),
                    }),
                ];
                for (file, _) in c.files {
                    let name = match file.strip_prefix("tests/") {
                        Some(rest) if rest.ends_with("/main.rs") => {
                            rest.trim_end_matches("/main.rs")
                        }
                        Some(rest) if !rest.contains('/') => rest.trim_end_matches(".rs"),
                        _ => continue,
                    };
                    targets.push(serde_json::json!({
                        "kind": ["test"],
                        "name": name,
                        "src_path": format!("{dir}/{file}"),
                    }));
                }
                serde_json::json!({
                    "name": format!("spherecut-{}", c.folder),
                    "manifest_path": format!("{dir}/Cargo.toml"),
                    "dependencies": deps,
                    "targets": targets,
                })
            })
            .collect();
        serde_json::json!({"packages": packages, "workspace_root": "/w"}).to_string()
    }

    fn tree() -> Canned {
        Canned(
            CRATES
                .iter()
                .flat_map(|c| {
                    c.files.iter().map(move |(file, text)| {
                        (
                            PathBuf::from(format!("/w/crates/{}/{file}", c.folder)),
                            (*text).to_string(),
                        )
                    })
                })
                .collect(),
        )
    }

    /// A plan's targets, as labels.
    fn labels(plan: &Plan) -> Vec<String> {
        plan.targets.iter().map(Target::label).collect()
    }

    /// Whether `reach` plans, for a change in camera's sources, camera's
    /// own property targets and those of the crates whose tests link
    /// it: the first difference, if any.
    fn plans_cameras_dependents(reach: Reach) -> Result<(), String> {
        let ws = Workspace::from_metadata(&metadata()).unwrap();
        let changed = ["crates/camera/src/insta360/calib.rs".to_string()];
        let found = labels(&plan(&ws, &changed, &tree(), reach));
        let expected = [
            "spherecut-camera --test strings",
            "spherecut-camera --test trailer",
            "spherecut-media --lib",
            "spherecut-media --test track_timing",
            "spherecut-render --test fit",
            "spherecut-render --test seam",
            "spherecut-synth --test lens_against_sphere",
        ];
        if found == expected {
            Ok(())
        } else {
            Err(format!("planned {found:?}, not {expected:?}"))
        }
    }

    /// A run of `tests` that all passed, as cargo and libtest print it.
    fn passed(tests: &[&str]) -> String {
        let lines: String = tests.iter().map(|t| format!("test {t} ... ok\n")).collect();
        format!(
            "    Finished `test` profile [unoptimized + debuginfo] target(s) in 0.21s\n     \
             Running tests/seam.rs (target/debug/deps/seam-0123456789abcdef)\n\n\
             running {n} tests\n{lines}\n\
             test result: ok. {n} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; \
             finished in 4.92s\n\n",
            n = tests.len()
        )
    }

    /// A run in which a property found a counterexample.
    const FAILED: &str = "     Running tests/seam.rs (target/debug/deps/seam-0123456789abcdef)

running 2 tests
test bins_are_blocks ... ok
test signature_recovers_any_field ... FAILED

failures:

---- signature_recovers_any_field stdout ----

thread 'signature_recovers_any_field' (77) panicked at crates/render/tests/seam.rs:2150:1:
Test failed: a1 off by 0.2; minimal failing input: planted = [0.0; 8]

failures:
    signature_recovers_any_field

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.61s

error: test failed, to rerun pass `-p spherecut-render --test seam`
";

    /// Whether `runner` fails a target that ran no test.
    fn refuses_an_empty_run(runner: fn(bool, &str) -> Result<Ran, String>) -> Result<(), String> {
        let none = passed(&[]);
        let ignored = "     Running tests/seam.rs (target/debug/deps/seam-0123456789abcdef)\n\n\
                       running 1 test\ntest bench_seam ... ignored, tier2: benchmark\n\n\
                       test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered \
                       out; finished in 0.00s\n\n";
        for (name, output) in [
            ("no test in the target", none.as_str()),
            ("every test ignored", ignored),
        ] {
            if runner(true, output).is_ok() {
                return Err(format!("{name} passes"));
            }
        }
        Ok(())
    }

    /// The run covers each touched crate and every crate whose tests
    /// link one, and no other (F060): the plan from canned changed paths
    /// and a canned `cargo metadata` document, and the runner's verdict
    /// on canned cargo and libtest output. It never runs git or cargo.
    ///
    /// A change in camera's sources plans camera's property targets,
    /// media's, synth's and render's `tests/seam.rs`, and neither
    /// sphere's nor core's; a doc alone plans nothing; a property that
    /// fails and a target that ran no test each fail. The controls: a
    /// planner that takes the touched crates alone, and one that follows
    /// normal dependencies only, each of which leaves render's seam
    /// tests out; and a runner that reads only cargo's exit status,
    /// which passes the target that ran nothing.
    #[test]
    fn props_runs_the_touched_crates_and_their_dependents() {
        let ws = Workspace::from_metadata(&metadata()).unwrap();
        let tree = tree();
        plans_cameras_dependents(linked_by_tests).unwrap();
        let on_camera = plan(
            &ws,
            &["crates/camera/tests/trailer.rs".to_string()],
            &tree,
            linked_by_tests,
        );
        let crates: Vec<&str> = on_camera.crates.iter().map(String::as_str).collect();
        // boundary links camera too, and has no property of its own.
        assert_eq!(
            crates,
            [
                "spherecut-boundary",
                "spherecut-camera",
                "spherecut-media",
                "spherecut-render",
                "spherecut-synth"
            ]
        );
        for spared in ["spherecut-sphere", "spherecut-core"] {
            assert!(
                labels(&on_camera).iter().all(|l| !l.starts_with(spared)),
                "{:?}",
                labels(&on_camera)
            );
        }

        // sphere is under nearly everything: only core's tests don't
        // link it.
        let on_sphere = plan(
            &ws,
            &["crates/sphere/src/rig.rs".to_string()],
            &tree,
            linked_by_tests,
        );
        assert!(on_sphere.crates.contains("spherecut-synth"));
        assert!(!on_sphere.crates.contains("spherecut-core"));
        assert!(labels(&on_sphere).contains(&"spherecut-sphere --lib".to_string()));

        // A doc touches no crate, and a run of it passes with nothing
        // planned; the lockfile touches them all.
        let docs = plan(
            &ws,
            &["docs/perf.md".to_string(), "README.md".to_string()],
            &tree,
            linked_by_tests,
        );
        assert!(
            docs.crates.is_empty() && docs.targets.is_empty(),
            "{docs:?}"
        );
        assert_eq!(docs.touched.elsewhere, 2);
        let lock = plan(&ws, &["Cargo.lock".to_string()], &tree, linked_by_tests);
        assert_eq!(lock.touched.every.as_deref(), Some("Cargo.lock"));
        assert_eq!(lock.crates, ws.names());
        assert_eq!(labels(&lock).len(), 10, "{:?}", labels(&lock));
        // A path that only starts like a crate's folder is outside it.
        let near = plan(
            &ws,
            &["crates/camera-notes/a.rs".to_string()],
            &tree,
            linked_by_tests,
        );
        assert!(near.crates.is_empty(), "{near:?}");

        // The planner's controls.
        fn alone(_: &Workspace, touched: &BTreeSet<String>) -> BTreeSet<String> {
            touched.clone()
        }
        fn normal_only(ws: &Workspace, touched: &BTreeSet<String>) -> BTreeSet<String> {
            let without_dev = Workspace {
                root: ws.root.clone(),
                packages: ws
                    .packages
                    .iter()
                    .map(|p| Package {
                        deps: p.deps.iter().filter(|d| !d.dev).cloned().collect(),
                        ..p.clone()
                    })
                    .collect(),
            };
            linked_by_tests(&without_dev, touched)
        }
        for (name, reach) in [
            ("the touched crates alone", alone as Reach),
            ("normal dependencies only", normal_only as Reach),
        ] {
            let why = must_fail(name, plans_cameras_dependents(reach));
            let planned = why.split(", not ").next().unwrap_or_default();
            assert!(
                planned.contains("spherecut-camera --test trailer"),
                "{name}: {why}"
            );
            assert!(!planned.contains("spherecut-render"), "{name}: {why}");
        }

        // The runner.
        let ran = judged(
            true,
            &passed(&["bins_are_blocks", "signature_recovers_any_field"]),
        );
        assert_eq!(ran.unwrap().passed.len(), 2);
        let why = judged(false, FAILED).unwrap_err();
        assert!(why.contains("signature_recovers_any_field"), "{why}");
        refuses_an_empty_run(judged).unwrap();
        let why = judged(false, "error: could not compile `spherecut-render`\n").unwrap_err();
        assert!(why.contains("no test binary"), "{why}");
        // Its control: cargo's exit status alone.
        fn by_status(cargo_ok: bool, _output: &str) -> Result<Ran, String> {
            if cargo_ok {
                Ok(Ran { passed: Vec::new() })
            } else {
                Err("cargo failed".into())
            }
        }
        by_status(false, FAILED).unwrap_err();
        let why = must_fail(
            "a runner that reads only cargo's exit status",
            refuses_an_empty_run(by_status),
        );
        assert!(why.contains("no test in the target"), "{why}");
    }

    /// A folder of this test run's own, emptied.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "spherecut-xtask-props-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A file a commit moved from one crate to another is changed in
    /// both: the diff is read with `--no-renames`, so the crate the file
    /// left is touched as the crate it went to is. Held on a repository
    /// made here, of two commits.
    ///
    /// The control: the same diff with rename detection on (`-M`, git's
    /// default), which lists the new path alone and leaves the first
    /// crate, and every property that held the moved code, out.
    #[test]
    fn props_reads_a_moved_file_as_both_its_paths() {
        let dir = scratch("moved");
        // The repository is made under no configuration but its own.
        let made = |args: &[&str]| {
            let out = Command::new("git")
                .args([
                    "-c",
                    "user.name=props",
                    "-c",
                    "user.email=props@example.invalid",
                ])
                .args(args)
                .current_dir(&dir)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        let (from, to) = ("crates/sphere/src/moved.rs", "crates/render/src/moved.rs");
        for folder in ["crates/sphere/src", "crates/render/src"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let text: String = (0..40)
            .map(|n| format!("pub const C{n}: u32 = {n};\n"))
            .collect();
        std::fs::write(dir.join(from), text).unwrap();
        std::fs::write(dir.join("crates/render/src/lib.rs"), "mod moved;\n").unwrap();
        made(&["init", "-q"]);
        made(&["add", "."]);
        made(&["commit", "-q", "-m", "base"]);
        made(&["mv", from, to]);
        made(&["commit", "-q", "-m", "moved"]);

        let changed = changed_in(&dir, "HEAD~1").unwrap();
        assert_eq!(changed, [to, from]);
        let names_both = |listed: &str| -> Result<(), String> {
            let listed: Vec<&str> = listed.lines().collect();
            match listed.contains(&from) && listed.contains(&to) {
                true => Ok(()),
                false => Err(format!("the diff lists {listed:?}")),
            }
        };
        names_both(&git_in(&dir, &diff_args("HEAD~1")).unwrap()).unwrap();
        let following = git_in(&dir, &["diff", "--name-only", "-M", "HEAD~1", "--"]).unwrap();
        let why = must_fail(
            "a diff that follows renames, naming both paths",
            names_both(&following),
        );
        assert!(why.contains(to) && !why.contains(from), "{why}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Each target runs alone, by its own cargo arguments.
    #[test]
    fn props_runs_each_target_alone() {
        let lib = Target {
            package: "spherecut-sphere".into(),
            kind: Kind::Lib,
            name: "spherecut_sphere".into(),
            src: "/w/crates/sphere/src/lib.rs".into(),
        };
        assert_eq!(
            lib.cargo_args().join(" "),
            "test -p spherecut-sphere --lib --color never"
        );
        let test = Target {
            package: "spherecut-playback".into(),
            kind: Kind::Test,
            name: "lock".into(),
            src: "/w/crates/playback/tests/lock/main.rs".into(),
        };
        assert_eq!(
            test.cargo_args().join(" "),
            "test -p spherecut-playback --test lock --color never"
        );
    }
}
