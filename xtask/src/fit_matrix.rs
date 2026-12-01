//! `cargo xtask fit-matrix`: the fit's planted-truth matrix (M3 plan
//! 8.5). It runs render's `fit_matrix` test, which fits each seeded
//! geometry and each planted truth and holds the verdict to the one
//! expected, prints the report and writes it; a slice that touches
//! `render::seam`, `sphere::rig` or `synth::lens` runs it before a push
//! (4.1 rule 6).
//!
//! The run is one cargo command, in release as 8.5 writes it, or in the
//! dev profile with `--dev` (which builds render at opt-level 2 and
//! sphere and synth at 3):
//!
//! ```text
//! SPHERECUT_FIT_MATRIX_OUT=<report> \
//!   cargo test --release -p spherecut-render --test fit_matrix -- --ignored --nocapture
//! ```
//!
//! The test writes its report to the file `SPHERECUT_FIT_MATRIX_OUT`
//! names, and skips without the variable. The command sets it to the
//! caller's own value, made absolute, or to `fit-matrix/report.json` in
//! cargo's target directory, removes what a run before left there, and
//! after the run prints the file as the test wrote it, whatever its rows
//! hold, and then its path. `--only` goes to the test unread, as
//! `SPHERECUT_FIT_MATRIX_ONLY`: a truth, a geometry or the push subset's
//! name, which the test tells apart. The flag alone narrows a run:
//! without it the variable is taken out of cargo's environment, so a
//! value left in the caller's shell can't run part of the matrix under
//! the whole one's name, and the command says which value it dropped.
//!
//! After the matrix, whatever came of it and with `--only` or without,
//! the command runs the fit's lines of the heavy set in the same profile
//! (`xtask/src/heavy.rs`: render's `fit_recovery` and cli's
//! `rig_fit_e2e`, each binary whole), Tier 1 tests too slow for every
//! check, which run before every push to main and here (Pat's choice of
//! 2026-12-01).
//!
//! The command exits non-zero when the test fails, is skipped, is
//! ignored or filtered out, when its target is missing, or when it
//! passes without writing a report, and when the fit's heavy set fails. Cargo's
//! and libtest's output is read as `hw-test` reads it, so cargo runs with
//! fixed terminal settings.

use std::ffi::{OsStr, OsString};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use crate::hw_test::{self, Outcome, PLAIN_OUTPUT, SKIP_MARKER};
use crate::workspace_root;

/// Where the test writes its report: the variable render's `fit_matrix`
/// reads, and skips without.
const OUT: &str = "SPHERECUT_FIT_MATRIX_OUT";

/// `--only`'s value, for the test.
const ONLY: &str = "SPHERECUT_FIT_MATRIX_ONLY";

/// The test, and its target in `spherecut-render`.
const TEST: &str = "fit_matrix";

#[derive(clap::Args)]
pub struct Args {
    /// Run one truth, one geometry or the push subset alone, by the
    /// name the matrix gives it.
    #[arg(long, value_name = "NAME")]
    only: Option<String>,
    /// Build in the dev profile: slower fits, no release build.
    #[arg(long)]
    dev: bool,
}

/// The cargo command line of the run.
fn cargo_args(dev: bool) -> Vec<&'static str> {
    let mut args = vec!["test"];
    if !dev {
        args.push("--release");
    }
    args.extend([
        "-p",
        "spherecut-render",
        "--test",
        TEST,
        "--color",
        "never",
        "--",
        "--ignored",
        "--nocapture",
    ]);
    args
}

/// The run's own variables in cargo's environment: the ones it sets,
/// and the ones it takes out whatever the caller's shell holds.
struct MatrixEnv {
    set: Vec<(&'static str, OsString)>,
    unset: Vec<&'static str>,
}

impl MatrixEnv {
    /// The variables set, as [`cargo_teed`] takes them.
    fn given(&self) -> Vec<(&str, &OsStr)> {
        self.set.iter().map(|(k, v)| (*k, v.as_os_str())).collect()
    }

    /// The variables set, as the run prints them before its command.
    fn echo(&self) -> String {
        let set: Vec<String> = self
            .set
            .iter()
            .map(|(k, v)| format!("{k}={}", Path::new(v).display()))
            .collect();
        set.join(" ")
    }
}

/// The variables of a run that writes its report to `report`: [`OUT`],
/// and [`ONLY`] as `--only` gave it. Without `--only` the variable is
/// taken out, so that the test reads the flag and never the caller's
/// shell: a value left there would narrow a run that claims the whole
/// matrix, which is what a push waits on (4.1 rule 6).
fn matrix_env(report: &Path, only: Option<&str>) -> MatrixEnv {
    let mut env = MatrixEnv {
        set: vec![(OUT, report.as_os_str().to_owned())],
        unset: Vec::new(),
    };
    match only {
        Some(only) => env.set.push((ONLY, only.into())),
        None => env.unset.push(ONLY),
    }
    env
}

/// What the run says of the caller's own [`ONLY`], `inherited`, where it
/// drops one: there is no `--only`, and the variable holds a value.
fn dropped_only(only: Option<&str>, inherited: Option<&OsStr>) -> Option<String> {
    let inherited = inherited.filter(|value| !value.is_empty())?;
    if only.is_some() {
        return None;
    }
    let value = Path::new(inherited).display();
    Some(format!(
        "{ONLY}={value} in the environment is not passed on, and the whole matrix runs: --only \
         {value} runs that part alone"
    ))
}

/// What a command printed, and how it ended.
pub(crate) struct Teed {
    /// Whether it exited with status 0.
    pub(crate) ok: bool,
    /// Its stdout and stderr, in the order they were written.
    pub(crate) text: String,
    pub(crate) elapsed: Duration,
}

/// `cargo` with `args` in `dir`, with [`PLAIN_OUTPUT`] over the caller's
/// terminal settings, `env` set and each of `unset` taken out of the
/// environment it inherits.
fn cargo_command(dir: &Path, args: &[&str], env: &[(&str, &OsStr)], unset: &[&str]) -> Command {
    let mut cargo = Command::new("cargo");
    cargo
        .args(args)
        .envs(PLAIN_OUTPUT.iter().map(|&(k, v)| (k, OsStr::new(v))))
        .envs(env.iter().copied())
        .current_dir(dir)
        .stdin(Stdio::null());
    for name in unset {
        cargo.env_remove(name);
    }
    cargo
}

/// Runs `cargo` with `args` in the workspace root, as [`cargo_teed_in`]
/// runs it.
pub(crate) fn cargo_teed(
    args: &[&str],
    env: &[(&str, &OsStr)],
    unset: &[&str],
    echo: bool,
) -> Teed {
    cargo_teed_in(&workspace_root(), args, env, unset, echo)
}

/// Runs `cargo` with `args` in `dir` ([`cargo_command`]), its stdout and
/// stderr on one pipe, as `hw-test` reads a run. With `echo`, what it
/// prints goes to stderr as it comes, since a run takes minutes.
pub(crate) fn cargo_teed_in(
    dir: &Path,
    args: &[&str],
    env: &[(&str, &OsStr)],
    unset: &[&str],
    echo: bool,
) -> Teed {
    let start = Instant::now();
    let run = || -> std::io::Result<(bool, Vec<u8>)> {
        let (mut reader, writer) = std::io::pipe()?;
        // The Command is a temporary, so its copies of the write end
        // close once the child has started and the read ends at EOF.
        let mut child = cargo_command(dir, args, env, unset)
            .stdout(writer.try_clone()?)
            .stderr(writer)
            .spawn()?;
        let mut bytes = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let n = reader.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            if echo {
                // A closed stderr loses the echo, not the run.
                let _ = std::io::stderr().write_all(&chunk[..n]);
            }
            bytes.extend_from_slice(&chunk[..n]);
        }
        Ok((child.wait()?.success(), bytes))
    };
    let (ok, text) = match run() {
        Ok((ok, bytes)) => (ok, String::from_utf8_lossy(&bytes).into_owned()),
        Err(e) => (false, format!("could not run `cargo`: {e}")),
    };
    Teed {
        ok,
        text,
        elapsed: start.elapsed(),
    }
}

/// The message of the first panic in `output`, a test run under
/// `--nocapture`: the lines after libtest's `thread '…' panicked at
/// file:line:col:`, up to its note on backtraces or a blank line.
fn panic_message(output: &str) -> Option<String> {
    let mut lines = output.lines().skip_while(|l| !l.contains(" panicked at "));
    lines.next()?;
    let message: Vec<&str> = lines
        .take_while(|l| !l.trim().is_empty() && !l.starts_with("note: "))
        .collect();
    (!message.is_empty()).then(|| message.join("\n"))
}

/// Whether the run came to a matrix that passed and wrote its report:
/// `cargo_ok` is cargo's exit status, `output` what cargo and libtest
/// printed, and `report` what the test left at the report's path, if
/// anything. The error says what went wrong, with the failing truth's
/// own words where the test gave them.
fn verdict(cargo_ok: bool, output: &str, report: Option<&str>) -> Result<(), String> {
    let binaries: Vec<hw_test::BinaryRun> = hw_test::split_by_binary(output)
        .iter()
        .map(|(_, text)| hw_test::parse_run(text))
        .collect();
    let Some(binary) = binaries.iter().find(|b| b.results.contains_key(TEST)) else {
        return Err(if binaries.is_empty() {
            // Cargo's own refusal: a build that failed, or no such target.
            format!("cargo ran no test binary:\n{}", last_lines(output, 20))
        } else {
            format!(
                "the `{TEST}` test didn't run: it was ignored or filtered out, or its binary \
                 holds no test of that name"
            )
        });
    };
    match &binary.results[TEST] {
        Outcome::Passed => {}
        _ => {
            let message = panic_message(output);
            return Err(
                match message.as_deref().map(|m| m.strip_prefix(SKIP_MARKER)) {
                    Some(Some(reason)) => {
                        format!("the `{TEST}` test was skipped: {}", reason.trim())
                    }
                    Some(None) => {
                        format!("the `{TEST}` test failed:\n{}", message.unwrap_or_default())
                    }
                    None => format!("the `{TEST}` test failed:\n{}", last_lines(output, 20)),
                },
            );
        }
    }
    if let Some(problem) = binary.problem() {
        return Err(format!("the `{TEST}` test's binary {problem}"));
    }
    if !cargo_ok {
        return Err(format!(
            "cargo failed though the `{TEST}` test passed:\n{}",
            last_lines(output, 20)
        ));
    }
    match report {
        Some(text) if !text.trim().is_empty() => Ok(()),
        _ => Err(format!(
            "the `{TEST}` test passed, but wrote no report where {OUT} names"
        )),
    }
}

/// The last `n` lines of `text` that aren't blank.
pub(crate) fn last_lines(text: &str, n: usize) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

pub fn run(a: Args) -> Result<()> {
    let root = workspace_root();
    let report = match std::env::var_os(OUT).filter(|path| !path.is_empty()) {
        // The test runs in render's folder, not in the caller's.
        Some(path) => std::path::absolute(&path)
            .with_context(|| format!("{OUT}={} names no path", Path::new(&path).display()))?,
        None => default_report(&hw_test::target_dir(&root)),
    };
    clear(&report)?;
    let env = matrix_env(&report, a.only.as_deref());
    if let Some(dropped) = dropped_only(a.only.as_deref(), std::env::var_os(ONLY).as_deref()) {
        eprintln!("==> {dropped}");
    }
    let args = cargo_args(a.dev);
    eprintln!("==> {} cargo {}", env.echo(), args.join(" "));
    let ran = cargo_teed(&args, &env.given(), &env.unset, true);
    let written = std::fs::read_to_string(&report).ok();
    if let Some(text) = &written {
        eprintln!("==> the matrix's report");
        println!("{}", text.trim_end());
        eprintln!("==> written to {}", report.display());
    }
    eprintln!(
        "==> fit-matrix took {:.0} s{}",
        ran.elapsed.as_secs_f64(),
        if a.dev { " in the dev profile" } else { "" }
    );
    let matrix = verdict(ran.ok, &ran.text, written.as_deref());
    // The fit's heavy set, whatever came of the matrix, in its profile.
    let heavy = crate::heavy::run_all(&crate::heavy::of(crate::heavy::Why::Fit), !a.dev);
    match (matrix, heavy) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(why), Ok(())) => bail!("fit-matrix failed: {why}"),
        (Ok(()), Err(e)) => bail!("fit-matrix failed: {e}"),
        (Err(why), Err(e)) => bail!("fit-matrix failed: {why}\nand {e}"),
    }
}

/// Removes the report a run before left at `report`, and makes its
/// folder, so that a report there after the run is this run's.
fn clear(report: &Path) -> Result<()> {
    match std::fs::remove_file(report) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            return Err(e).with_context(|| format!("could not remove {}", report.display()));
        }
    }
    if let Some(dir) = report.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("could not make {}", dir.display()))?;
    }
    Ok(())
}

/// Where the report goes when the caller names no place: in cargo's
/// target directory, `target`.
fn default_report(target: &Path) -> PathBuf {
    target.join("fit-matrix").join("report.json")
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// Cargo's line for the test binary, as it runs it.
    const RUNNING: &str =
        "     Running tests/fit_matrix.rs (target/release/deps/fit_matrix-0123456789abcdef)\n";

    /// A run in which every truth came to its verdict.
    fn passed() -> String {
        format!(
            "    Finished `release` profile [optimized] target(s) in 0.31s\n{RUNNING}\n\
             running 1 test\n\
             fit-matrix: 24 rows, 24 as expected\n\
             test fit_matrix ... ok\n\n\
             test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; \
             finished in 612.40s\n\n"
        )
    }

    /// A run that stopped at `message`, the test's panic, as libtest
    /// prints it under `--nocapture`.
    fn panicked(message: &str) -> String {
        format!(
            "{RUNNING}\nrunning 1 test\n\n\
             thread 'fit_matrix' (4242) panicked at crates/render/tests/fit_matrix.rs:88:9:\n\
             {message}\n\
             note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace\n\
             test fit_matrix ... FAILED\n\n\
             failures:\n\nfailures:\n    fit_matrix\n\n\
             test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; \
             finished in 98.02s\n\n\
             error: test failed, to rerun pass `-p spherecut-render --test fit_matrix`\n"
        )
    }

    /// The run without `--ignored`: the test is there and isn't run.
    fn ignored() -> String {
        format!(
            "{RUNNING}\nrunning 1 test\n\
             test fit_matrix ... ignored, fit-matrix: run by cargo xtask fit-matrix\n\n\
             test result: ok. 0 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; \
             finished in 0.00s\n\n"
        )
    }

    /// The test renamed or filtered away: the binary runs nothing.
    fn none_run() -> String {
        format!(
            "{RUNNING}\nrunning 0 tests\n\n\
             test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; \
             finished in 0.00s\n\n"
        )
    }

    /// A report, as the test might write one.
    const REPORT: Option<&str> =
        Some("{\"rows\": [{\"truth\": \"scale_1006\", \"as_expected\": true}]}");

    /// The runs that end with cargo's exit status 0 and are no pass, by
    /// name, with what the test left as its report and what the verdict
    /// says of each.
    fn silent() -> [(&'static str, String, Option<&'static str>, &'static str); 3] {
        [
            ("the test ignored", ignored(), REPORT, "didn't run"),
            ("no test run", none_run(), REPORT, "didn't run"),
            ("no report written", passed(), None, "no report"),
        ]
    }

    /// Whether `runner` fails each of [`silent`]'s runs: the first it
    /// passes, if any.
    fn refuses_silent_runs(
        runner: fn(bool, &str, Option<&str>) -> Result<(), String>,
    ) -> Result<(), String> {
        for (name, output, report, _) in silent() {
            if runner(true, &output, report).is_ok() {
                return Err(format!("{name} passes"));
            }
        }
        Ok(())
    }

    /// Cargo's refusal when render has no such test target.
    const MISSING: &str =
        "error: no test target named `fit_matrix` in `spherecut-render` package\n";

    /// The command fails, naming the truth, when a truth's verdict isn't
    /// the one expected, and passes when every one is and the report was
    /// written: the runner's verdict on canned cargo and libtest output,
    /// which never runs cargo. It also fails when the test is skipped,
    /// ignored or filtered out, when its target is missing and when no
    /// report was written. The control: a runner that reads only cargo's
    /// exit status, which passes the runs that ran nothing or wrote
    /// nothing.
    #[test]
    fn fit_matrix_fails_when_a_truth_fails() {
        verdict(true, &passed(), REPORT).unwrap();

        let failed = panicked(
            "truth kb_as_mei: expected no class settled or the residual-floor redirect, found \
             Q6 settled",
        );
        let why = verdict(false, &failed, REPORT).unwrap_err();
        assert!(why.contains("truth kb_as_mei"), "{why}");
        assert!(why.contains("found Q6 settled"), "{why}");

        let skipped = panicked("TIER2-SKIP: SPHERECUT_FIT_MATRIX_OUT is unset");
        let why = verdict(false, &skipped, None).unwrap_err();
        assert!(why.contains("skipped"), "{why}");
        assert!(why.contains("SPHERECUT_FIT_MATRIX_OUT is unset"), "{why}");

        refuses_silent_runs(verdict).unwrap();
        for (name, output, report, says) in silent() {
            let why = verdict(true, &output, report).unwrap_err();
            assert!(why.contains(says), "{name}: {why}");
        }
        let why = verdict(true, &passed(), Some("  \n")).unwrap_err();
        assert!(why.contains("no report"), "an empty report: {why}");

        let why = verdict(false, MISSING, None).unwrap_err();
        assert!(why.contains("no test target named `fit_matrix`"), "{why}");

        // A binary that dies after its test reported is no pass either.
        let died = format!(
            "{}error: test failed, to rerun pass `-p spherecut-render --test fit_matrix`\n\n\
             Caused by:\n  process didn't exit successfully: `target/release/deps/fit_matrix-\
             0123456789abcdef --ignored --nocapture` (signal: 11, SIGSEGV: invalid memory \
             reference)\n",
            passed()
        );
        let why = verdict(false, &died, REPORT).unwrap_err();
        assert!(why.contains("SIGSEGV"), "{why}");

        // The control: a runner that reads cargo's exit status alone
        // fails the failed truth, and passes a run that ran nothing or
        // wrote nothing.
        fn by_status(cargo_ok: bool, _output: &str, _report: Option<&str>) -> Result<(), String> {
            if cargo_ok {
                Ok(())
            } else {
                Err("cargo failed".into())
            }
        }
        by_status(true, &passed(), REPORT).unwrap();
        by_status(false, &failed, REPORT).unwrap_err();
        let why = must_fail(
            "a runner that reads only cargo's exit status",
            refuses_silent_runs(by_status),
        );
        assert!(why.contains("the test ignored"), "{why}");
    }

    /// The run is 8.5's command, and `--dev` the same without
    /// `--release`.
    #[test]
    fn fit_matrix_runs_8_5s_command() {
        assert_eq!(
            cargo_args(false).join(" "),
            "test --release -p spherecut-render --test fit_matrix --color never -- --ignored \
             --nocapture"
        );
        assert_eq!(
            cargo_args(true).join(" "),
            "test -p spherecut-render --test fit_matrix --color never -- --ignored --nocapture"
        );
        assert_eq!(
            default_report(Path::new("/t")),
            Path::new("/t/fit-matrix/report.json")
        );
    }

    /// What a run's cargo is told of [`ONLY`]: `Some` of the value it is
    /// set to, `None` where it is taken out of the environment, and an
    /// error where the command says nothing of it, so that cargo and the
    /// test inherit whatever the caller's shell holds.
    fn told_of_only(cargo: &Command) -> Result<Option<String>, String> {
        cargo
            .get_envs()
            .find(|(name, _)| *name == OsStr::new(ONLY))
            .map(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()))
            .ok_or_else(|| format!("the command leaves the caller's {ONLY} as it is"))
    }

    /// `--only` alone narrows the matrix: its value reaches the test as
    /// `SPHERECUT_FIT_MATRIX_ONLY`, and without it the variable is taken
    /// out of cargo's environment, so a value left in the caller's shell
    /// can't run part of the matrix under the whole one's name. The run
    /// says so when it drops one.
    ///
    /// The control: the command as it was built before, with the
    /// report's path alone, which says nothing of the variable and so
    /// inherits it.
    #[test]
    fn fit_matrix_narrows_by_its_flag_alone() {
        let report = Path::new("/t/fit-matrix/report.json");
        let command = |only: Option<&str>| {
            let env = matrix_env(report, only);
            cargo_command(Path::new("/w"), &cargo_args(true), &env.given(), &env.unset)
        };
        assert_eq!(told_of_only(&command(None)), Ok(None));
        assert_eq!(
            told_of_only(&command(Some("push"))),
            Ok(Some("push".to_owned()))
        );
        for only in [None, Some("push")] {
            let cargo = command(only);
            let out = cargo
                .get_envs()
                .find(|(name, _)| *name == OsStr::new(OUT))
                .and_then(|(_, value)| value);
            assert_eq!(out, Some(report.as_os_str()), "{only:?}");
        }
        let before = cargo_command(
            Path::new("/w"),
            &cargo_args(true),
            &[(OUT, report.as_os_str())],
            &[],
        );
        let why = must_fail(
            "a run given the report's path alone, told of the variable",
            told_of_only(&before),
        );
        assert!(why.contains(ONLY), "{why}");

        // What the run says of a value it drops, and when.
        let dropped = dropped_only(None, Some(OsStr::new("q5"))).unwrap();
        assert!(
            dropped.contains("SPHERECUT_FIT_MATRIX_ONLY=q5") && dropped.contains("--only q5"),
            "{dropped}"
        );
        assert_eq!(dropped_only(None, None), None);
        assert_eq!(dropped_only(None, Some(OsStr::new(""))), None);
        // With the flag the flag's value runs, and nothing is dropped
        // that the run would have to speak of.
        assert_eq!(dropped_only(Some("push"), Some(OsStr::new("q5"))), None);
        assert_eq!(
            matrix_env(report, None).echo(),
            format!("{OUT}=/t/fit-matrix/report.json")
        );
        assert_eq!(
            matrix_env(report, Some("push")).echo(),
            format!("{OUT}=/t/fit-matrix/report.json {ONLY}=push")
        );
    }
}
