//! `cargo xtask check`: everything that must pass before a commit is
//! pushed, but the heavy set (`xtask/src/heavy.rs`), which its Tier 1 run
//! leaves out and says so. `cargo xtask check --merge` runs the heavy set
//! too, after the doc tests: the run before every push to main (Pat's
//! choices of 2026-12-01, DECISIONS D60's note of that day). The Tier 1
//! run is held to the everyday total (`xtask/src/cost.rs`, D84) in both.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};

use crate::fit_matrix::{cargo_teed_in, last_lines};
use crate::heavy::{self, HEAVY, Heavy, TestTarget};
use crate::{cost, have_cargo_subcommand, hw_test, run_step};

#[derive(clap::Args)]
pub struct Args {
    /// Rewrite files with rustfmt instead of only checking them.
    #[arg(long)]
    fix: bool,
    /// Skip cargo-deny and cargo-audit (they need the advisory database).
    #[arg(long)]
    no_supply_chain: bool,
    /// Also run the heavy set (the fit's recovery and end to end, rung
    /// 4's export comparisons and M4.8's stabilised end to end tests),
    /// after the doc tests: the run before every push to main.
    #[arg(long)]
    merge: bool,
}

/// One of the check's test runs.
#[derive(Debug)]
pub(crate) enum TestRun {
    /// `cargo` with `args` in the workspace root, which passes when cargo
    /// exits 0.
    Cargo {
        name: &'static str,
        args: Vec<String>,
    },
    /// Tier 1: `cargo` with `args` in the workspace root, which passes
    /// when cargo exits 0 and its test binaries' times, summed, are
    /// within the everyday total ([`tier1`]).
    Tier1 { args: Vec<String> },
    /// The heavy set, each line as its own run ([`heavy::run_all`]).
    Heavy,
}

impl TestRun {
    /// The step's name, as the check prints it.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            TestRun::Cargo { name, .. } => name,
            TestRun::Tier1 { .. } => "tests (Tier 1)",
            TestRun::Heavy => "the heavy set",
        }
    }

    /// The cargo command line of a run that is one, none for the heavy
    /// set's.
    #[cfg(test)]
    pub(crate) fn args(&self) -> Option<&[String]> {
        match self {
            TestRun::Cargo { args, .. } | TestRun::Tier1 { args } => Some(args),
            TestRun::Heavy => None,
        }
    }
}

/// The Tier 1 run's cargo command line in a workspace whose test targets
/// are `targets`: every test of the workspace, `--all-targets`, but
/// `set`'s. A whole binary of the set is left out by naming every other
/// test target ([`heavy::kept_targets`]) beside the libraries, binaries,
/// examples and benches `--all-targets` takes, so that it isn't built,
/// and a named test by its name ([`heavy::skip_args`]).
pub(crate) fn tier1_args(targets: &[TestTarget], set: &[Heavy]) -> Result<Vec<String>> {
    let mut args: Vec<String> = ["test", "--workspace"].map(String::from).to_vec();
    if set.iter().any(|h| matches!(h.tests, heavy::Tests::All)) {
        args.extend(["--lib", "--bins", "--examples", "--benches"].map(String::from));
        for name in heavy::kept_targets(targets, set)? {
            args.push("--test".into());
            args.push(name);
        }
    } else {
        args.push("--all-targets".into());
    }
    let skip = heavy::skip_args(set);
    if !skip.is_empty() {
        args.push("--".into());
        args.extend(skip.into_iter().map(String::from));
    }
    Ok(args)
}

/// The check's test runs, in order: Tier 1 as `tier1` gives it, the doc
/// tests, and with `merge` the heavy set.
pub(crate) fn test_runs(merge: bool, tier1: Vec<String>) -> Vec<TestRun> {
    let mut runs = vec![
        TestRun::Tier1 { args: tier1 },
        TestRun::Cargo {
            name: "doc tests",
            args: ["test", "--workspace", "--doc"].map(String::from).to_vec(),
        },
    ];
    if merge {
        runs.push(TestRun::Heavy);
    }
    runs
}

pub fn run(a: Args) -> Result<()> {
    crate::refuse_blessing(&|name: &str| std::env::var_os(name))?;
    for (sub, pkg) in [("fmt", "rustfmt"), ("clippy", "clippy")] {
        if !have_cargo_subcommand(sub) {
            bail!(
                "`cargo {sub}` is not installed: run `rustup component add {pkg}` \
                 (or, with a distro toolchain, install the `{pkg}` package)"
            );
        }
    }
    // The Tier 1 tests run probe and doctor under strace to check that
    // they open no network socket (D24), and fail without it.
    let strace = Command::new("strace")
        .arg("-V")
        .output()
        .is_ok_and(|o| o.status.success());
    if !strace {
        bail!(
            "strace is not installed, and the Tier 1 tests need it: \
             sudo dnf install strace (Fedora), sudo pacman -S strace (Arch) \
             or sudo apt install strace (Ubuntu)"
        );
    }
    // cpal's ALSA host, always built on Linux, links libasound (D35):
    // without its headers the build fails in alsa-sys.
    let alsa = Command::new("pkg-config")
        .args(["--exists", "alsa"])
        .status()
        .is_ok_and(|s| s.success());
    if !alsa {
        bail!(
            "the ALSA development headers are not installed (pkg-config finds no `alsa`), \
             and the audio output links libasound: \
             sudo dnf install alsa-lib-devel (Fedora), sudo pacman -S alsa-lib (Arch) \
             or sudo apt install libasound2-dev (Ubuntu)"
        );
    }
    let mut fmt = Command::new("cargo");
    fmt.args(["fmt", "--all"]);
    if !a.fix {
        fmt.arg("--check");
    }
    run_step("rustfmt", &mut fmt)?;
    run_step(
        "clippy",
        Command::new("cargo").args([
            "clippy",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ]),
    )?;
    // The network lints must fail a crate that reaches the network (D32).
    crate::controls::clippy_controls(&crate::workspace_root())?;
    // Every crate's docs, with their intra-doc links and HTML, and a
    // warning an error even under the caller's `-A warnings` (D8).
    let vars: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    run_step("rustdoc", &mut rustdoc_command(None, rustdocflags(&vars)))?;
    crate::controls::rustdoc_controls()?;
    msrv(&crate::workspace_root())?;
    // The FFmpeg bindings differ between releases (D2).
    crate::compat::from_check()?;
    // The Tier 1 run leaves the heavy set out, and the merge's step must
    // fail a heavy test that fails.
    crate::controls::heavy_controls(a.merge)?;
    let targets = heavy::test_targets(&crate::workspace_root(), &[])?;
    let tier1_run = tier1_args(&targets, HEAVY)?;
    if !a.merge {
        eprintln!("==> {}", heavy::left_out(HEAVY));
    }
    for test_run in test_runs(a.merge, tier1_run) {
        match &test_run {
            TestRun::Cargo { args, .. } => {
                run_step(test_run.name(), Command::new("cargo").args(args))?;
            }
            TestRun::Tier1 { args } => {
                eprintln!("==> {}", test_run.name());
                let said = tier1(&crate::workspace_root(), args, &[], cost::TOTAL_S, true)?;
                eprintln!("==> {said}");
            }
            TestRun::Heavy => {
                eprintln!("==> {}", test_run.name());
                heavy::run_all(HEAVY, false)?;
            }
        }
    }
    if a.no_supply_chain {
        eprintln!("==> skipping cargo-deny and cargo-audit (--no-supply-chain)");
        return Ok(());
    }
    for tool in ["deny", "audit"] {
        if !have_cargo_subcommand(tool) {
            bail!("cargo-{tool} is not installed: run `cargo install --locked cargo-{tool}`");
        }
    }
    run_step("cargo-deny", Command::new("cargo").args(["deny", "check"]))?;
    // And the network bans a workspace that depends on it (D32).
    crate::controls::deny_controls(&crate::workspace_root())?;
    run_step(
        "cargo-audit",
        Command::new("cargo").args(["audit", "--deny", "warnings"]),
    )?;
    eprintln!("==> all checks passed");
    Ok(())
}

/// Tier 1 in the cargo workspace at `dir`: `cargo` with `args` and `env`
/// added to its environment, what it prints going to stderr as it comes
/// with `echo`, then its test binaries' times held to `total_s`
/// ([`cost::judge`]), each binary named after its package where two
/// packages' share a name (a `--no-run` of the same selection, which
/// builds nothing more, gives each executable's package). It fails when
/// cargo does, and when the times are over the total or can't be read,
/// saying why; it gives the line the check prints when it passes.
pub(crate) fn tier1(
    dir: &Path,
    args: &[String],
    env: &[(&str, &OsStr)],
    total_s: f64,
    echo: bool,
) -> Result<String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let ran = cargo_teed_in(dir, &args, env, &[], echo);
    if !ran.ok {
        bail!(
            "tests (Tier 1) failed{}",
            if echo {
                String::new()
            } else {
                format!(":\n{}", last_lines(&ran.text, 30))
            }
        );
    }
    let cargo = match args.iter().position(|a| *a == "--") {
        Some(at) => &args[..at],
        None => &args[..],
    };
    let packages = hw_test::packages_of(dir, cargo, env);
    cost::judge(&cost::times(&ran.text, &packages, dir), total_s).map_err(|why| anyhow!(why))
}

/// `cargo doc` of every crate in the workspace, or in the one whose
/// manifest is `manifest`, without dependencies, with all features and
/// past a crate that fails, rustdoc taking `flags` (cargo's encoded form,
/// `CARGO_ENCODED_RUSTDOCFLAGS`, with `RUSTDOCFLAGS` removed so that
/// cargo reads nothing else). Cargo documents a bin's private items too.
pub(crate) fn rustdoc_command(manifest: Option<&Path>, flags: OsString) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.arg("doc");
    if let Some(manifest) = manifest {
        cmd.arg("--manifest-path").arg(manifest);
    }
    cmd.args(["--workspace", "--no-deps", "--all-features", "--keep-going"])
        .env("CARGO_ENCODED_RUSTDOCFLAGS", flags)
        .env_remove("RUSTDOCFLAGS");
    cmd
}

/// Rustdoc's flags for the check, in cargo's encoded form (separated by
/// 0x1f): the caller's own (`CARGO_ENCODED_RUSTDOCFLAGS` as given, else
/// `RUSTDOCFLAGS` split on spaces as cargo splits it), then `-D warnings`
/// last. A later lint level wins, so the caller's `-A warnings` can't
/// turn the gate off; a lint the caller allows by name, or
/// `--cap-lints`, still can.
pub(crate) fn rustdocflags(vars: &[(OsString, OsString)]) -> OsString {
    let get = |name: &str| vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
    let mut flags: Vec<OsString> = Vec::new();
    match (get("CARGO_ENCODED_RUSTDOCFLAGS"), get("RUSTDOCFLAGS")) {
        (Some(encoded), _) => {
            if !encoded.is_empty() {
                flags.push(encoded);
            }
        }
        (None, Some(plain)) => flags.extend(
            plain
                .to_string_lossy()
                .split(' ')
                .filter(|f| !f.trim().is_empty())
                .map(|f| OsString::from(f.trim())),
        ),
        (None, None) => {}
    }
    flags.push("-D".into());
    flags.push("warnings".into());
    let mut out = OsString::new();
    for (i, f) in flags.iter().enumerate() {
        if i > 0 {
            out.push("\x1f");
        }
        out.push(f);
    }
    out
}

/// The workspace's `rust-version`, from the `[workspace.package]` table
/// of the root manifest's text.
pub(crate) fn workspace_rust_version(manifest: &str) -> Option<String> {
    let mut table = "";
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            table = line;
            continue;
        }
        if table != "[workspace.package]" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "rust-version" {
            return Some(value.trim().trim_matches('"').to_owned());
        }
    }
    None
}

/// `cargo check` of every target and feature in the workspace, or in the
/// one whose manifest is `manifest`, with the toolchain rustup knows as
/// `version`, into `target`. `RUSTC`, `RUSTDOC` and
/// `RUSTC_WORKSPACE_WRAPPER` are removed: an inherited `RUSTC` would build
/// with another compiler and check nothing.
pub(crate) fn msrv_command(version: &str, manifest: Option<&Path>, target: &Path) -> Command {
    let mut cmd = Command::new("rustup");
    cmd.args(["run", version, "cargo", "check"]);
    if let Some(manifest) = manifest {
        cmd.arg("--manifest-path").arg(manifest);
    }
    cmd.args(["--workspace", "--all-targets", "--all-features"])
        .env("CARGO_TARGET_DIR", target)
        .env_remove("RUSTC")
        .env_remove("RUSTDOC")
        .env_remove("RUSTC_WORKSPACE_WRAPPER");
    cmd
}

/// The MSRV build (D1): the workspace checked with the toolchain its
/// `rust-version` names, in `msrv/` in cargo's target directory, after
/// its controls. Without that toolchain it is skipped with a line saying
/// how to install it, as compat is skipped without its prefixes, except
/// under CI (`CI` set), where it fails.
fn msrv(root: &Path) -> Result<()> {
    let manifest = std::fs::read_to_string(root.join("Cargo.toml"))
        .with_context(|| format!("reading {}", root.join("Cargo.toml").display()))?;
    let version = workspace_rust_version(&manifest)
        .context("the workspace's Cargo.toml has no rust-version in [workspace.package]")?;
    let want = crate::machine::rustc_version(&format!("rustc {version}"))
        .with_context(|| format!("the workspace's rust-version {version:?} isn't a version"))?;
    let have = Command::new("rustup")
        .args(["run", &version, "rustc", "--version"])
        .output();
    let missing = match have {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            if crate::machine::rustc_version(&text) != Some(want) {
                bail!(
                    "rustup's {version} toolchain says it is {}, not {version}",
                    text.trim()
                );
            }
            None
        }
        Ok(_) => Some(format!(
            "rustup has no {version} toolchain \
             (rustup toolchain install {version} --profile minimal)"
        )),
        Err(_) => Some(format!(
            "rustup isn't installed, and the build runs Rust {version} through it"
        )),
    };
    if let Some(why) = missing {
        if std::env::var_os("CI").is_some_and(|v| !v.is_empty()) {
            bail!("the MSRV build must run under CI, but {why}");
        }
        eprintln!("==> skipping the MSRV build: {why}");
        return Ok(());
    }
    crate::controls::msrv_controls(&version)?;
    let target = crate::hw_test::target_dir(root).join("msrv");
    run_step(
        &format!("MSRV build (Rust {version})"),
        &mut msrv_command(&version, None, &target),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use spherecut_testkit::control::must_fail;

    fn vars(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs
            .iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .collect()
    }

    /// Whether `flags`, in cargo's encoded form, end in `-D warnings`.
    fn ends_in_deny_warnings(flags: &OsString) -> bool {
        let text = flags.to_string_lossy();
        let parts: Vec<&str> = text.split('\x1f').collect();
        parts.len() >= 2 && parts[parts.len() - 2..] == ["-D", "warnings"]
    }

    #[test]
    fn rustdocflags_put_deny_warnings_last() {
        let cases = [
            (vars(&[]), "-D\x1fwarnings"),
            (
                vars(&[("RUSTDOCFLAGS", " --cfg x -A warnings ")]),
                "--cfg\x1fx\x1f-A\x1fwarnings\x1f-D\x1fwarnings",
            ),
            // Cargo takes the encoded form over the plain one, as given.
            (
                vars(&[
                    ("RUSTDOCFLAGS", "-Aignored"),
                    ("CARGO_ENCODED_RUSTDOCFLAGS", "--cfg\x1fa b"),
                ]),
                "--cfg\x1fa b\x1f-D\x1fwarnings",
            ),
            (
                vars(&[("CARGO_ENCODED_RUSTDOCFLAGS", "")]),
                "-D\x1fwarnings",
            ),
        ];
        for (vars, want) in cases {
            let flags = rustdocflags(&vars);
            assert_eq!(flags, OsString::from(want), "{vars:?}");
            assert!(ends_in_deny_warnings(&flags), "{flags:?}");
        }
        // The control: flags that let warnings through.
        must_fail(
            "flags ending in -A warnings",
            ends_in_deny_warnings(&OsString::from("-A\x1fwarnings")),
        );
    }

    /// Whether `run` builds and runs test target `target`: the heavy step
    /// runs each line of the set, and a cargo run every target its
    /// selection takes, `--all-targets`, `--tests` or `--test` with the
    /// target's name, but none under `--doc`.
    fn builds(run: &TestRun, target: &str) -> bool {
        let Some(args) = run.args() else {
            return true;
        };
        let cargo = match args.iter().position(|a| a == "--") {
            Some(at) => &args[..at],
            None => args,
        };
        !cargo.iter().any(|a| a == "--doc")
            && (cargo.iter().any(|a| a == "--all-targets" || a == "--tests")
                || cargo.windows(2).any(|w| w[0] == "--test" && w[1] == target))
    }

    /// Whether `run` runs `test` of `target`, a test at the top of its
    /// binary: the run builds the target ([`builds`]), and its libtest
    /// arguments don't skip the test. A `--skip` takes each test whose
    /// name holds its word, or with `--exact` the test of that name
    /// alone; the check's runs have no other filter.
    fn runs(run: &TestRun, target: &str, test: &str) -> bool {
        if !builds(run, target) {
            return false;
        }
        let Some(args) = run.args() else {
            return true;
        };
        let libtest = match args.iter().position(|a| a == "--") {
            Some(at) => &args[at + 1..],
            None => &[][..],
        };
        let exact = libtest.iter().any(|a| a == "--exact");
        !libtest.windows(2).any(|w| {
            w[0] == "--skip"
                && if exact {
                    w[1] == test
                } else {
                    test.contains(w[1].as_str())
                }
        })
    }

    /// Whether `plan` leaves each line of `set` out: the first run that
    /// runs a whole binary of it or a test it names, if any.
    fn leaves_out(plan: &[TestRun], set: &[Heavy]) -> Result<(), String> {
        for (h, name) in set.iter().zip(heavy::names(set)) {
            match h.tests {
                heavy::Tests::All => {
                    if let Some(run) = plan.iter().find(|run| builds(run, h.target)) {
                        return Err(format!("{} runs {name}", run.name()));
                    }
                }
                heavy::Tests::Named(tests) => {
                    for test in tests {
                        if let Some(run) = plan.iter().find(|run| runs(run, h.target, test)) {
                            return Err(format!(
                                "{} runs {}'s {}::{test}",
                                run.name(),
                                h.package,
                                h.target
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The check's plan of runs leaves each heavy test out, whole
    /// binaries and named tests, and still runs every other test target
    /// of the workspace; the merge's runs each, in its heavy step alone
    /// (Pat's choices of 2026-12-01). The control: the check's runs as
    /// they were at 2b841a9, Tier 1 (`--all-targets`) and the doc tests
    /// with nothing left out, which ran the heavy set in every check.
    #[test]
    fn the_checks_plan_leaves_each_heavy_test_out() {
        let targets = heavy::test_targets(&crate::workspace_root(), &[]).unwrap();
        assert!(targets.len() > 100, "{} test targets", targets.len());
        let tier1 = tier1_args(&targets, HEAVY).unwrap();
        let check = test_runs(false, tier1.clone());
        leaves_out(&check, HEAVY).unwrap();
        for t in &targets {
            let whole = HEAVY
                .iter()
                .any(|h| h.target == t.name && matches!(h.tests, heavy::Tests::All));
            assert_eq!(builds(&check[0], &t.name), !whole, "{t:?}");
        }
        let merge = test_runs(true, tier1);
        // Each control names the set's first line it finds run, whatever
        // lines the set holds.
        let first = &heavy::names(HEAVY)[0];
        let why = must_fail("the merge's plan", leaves_out(&merge, HEAVY));
        assert_eq!(why, format!("the heavy set runs {first}"));
        let (heavy, rest): (Vec<TestRun>, Vec<TestRun>) = merge
            .into_iter()
            .partition(|run| matches!(run, TestRun::Heavy));
        assert_eq!(heavy.len(), 1, "{heavy:?}");
        leaves_out(&rest, HEAVY).unwrap();
        let before = test_runs(
            false,
            ["test", "--workspace", "--all-targets"]
                .map(String::from)
                .to_vec(),
        );
        let why = must_fail("the check's runs as they were", leaves_out(&before, HEAVY));
        assert_eq!(why, format!("tests (Tier 1) runs {first}"));
        // The named tests alone, the whole binaries kept: the skips bite.
        let named: Vec<Heavy> = HEAVY
            .iter()
            .filter(|h| matches!(h.tests, heavy::Tests::Named(_)))
            .copied()
            .collect();
        let skips = test_runs(false, tier1_args(&targets, &named).unwrap());
        leaves_out(&skips, &named).unwrap();
        let why = must_fail(
            "the check's runs without the named tests' skips",
            leaves_out(&before, &named),
        );
        assert_eq!(
            why,
            format!("tests (Tier 1) runs {}", heavy::names(&named)[0])
        );
        // Without the set the Tier 1 run is as it was.
        assert_eq!(
            tier1_args(&targets, &[]).unwrap(),
            ["test", "--workspace", "--all-targets"]
        );
    }

    #[test]
    fn the_rust_version_is_read_from_the_workspace_package() {
        let root = std::fs::read_to_string(crate::workspace_root().join("Cargo.toml")).unwrap();
        assert_eq!(workspace_rust_version(&root).as_deref(), Some("1.95"));
        assert_eq!(
            crate::machine::rustc_version("rustc 1.95"),
            Some(crate::machine::MIN_RUST),
            "machine::MIN_RUST and the workspace's rust-version differ"
        );
        // The control: a rust-version in a package's own table isn't the
        // workspace's.
        must_fail(
            "a rust-version outside [workspace.package]",
            workspace_rust_version("[package]\nrust-version = \"1.90\"\n").ok_or(()),
        );
    }
}
