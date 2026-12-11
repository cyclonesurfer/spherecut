//! The check's own controls (DECISIONS D32): a lint or a ban that can't
//! fail proves nothing, so `cargo xtask check` also runs clippy's network
//! lints and cargo-deny's network bans (D8, D24), rustdoc's gate and the
//! MSRV build (D1) on scratch crates made to fail them, and on clean ones
//! that must pass. So too the heavy set's two gates (D60's note of
//! 2026-12-01): the Tier 1 run, which must leave a planted failing heavy
//! test and a planted failing heavy binary out and fail both once the set
//! is left off, and with `--merge` the heavy step, which must fail them;
//! and the everyday total on that run (D84), which must fail a planted
//! binary slower than the total it is given.
//! The scratch crates go under the target directory's `xtask-controls/`.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use spherecut_testkit::control::Outcome;

use crate::fit_matrix::{cargo_teed_in, last_lines};
use crate::heavy::{self, Heavy, Runner, Why};

/// Where the scratch crates go.
const DIR: &str = "xtask-controls";

/// Writes a scratch crate (or workspace) `name` for a control under
/// `<target>/xtask-controls/`, emptied first: each of `files` is a path
/// relative to it and its text. Its `Cargo.toml` must have a
/// `[workspace]` of its own, so that cargo never takes it for part of
/// ours. Returns its directory.
pub fn scratch_crate(name: &str, files: &[(&str, &str)]) -> Result<PathBuf> {
    scratch_crate_in(&base(), name, files)
}

/// `<target>/xtask-controls/`.
fn base() -> PathBuf {
    crate::hw_test::target_dir(&crate::workspace_root()).join(DIR)
}

fn scratch_crate_in(base: &Path, name: &str, files: &[(&str, &str)]) -> Result<PathBuf> {
    let own = files
        .iter()
        .any(|(path, text)| *path == "Cargo.toml" && text.contains("[workspace]"));
    if !own {
        bail!("scratch crate {name}: its Cargo.toml must have a [workspace] of its own");
    }
    let dir = base.join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).with_context(|| format!("emptying {}", dir.display()))?;
    }
    for (path, text) in files {
        let at = dir.join(path);
        if let Some(parent) = at.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&at, text).with_context(|| format!("writing {}", at.display()))?;
    }
    Ok(dir)
}

/// What `cmd` came to: its stderr, `Ok` when it passed and `Err` when it
/// failed, as [`must_fail`] reads a check.
fn outcome(cmd: &mut Command) -> Result<Result<String, String>> {
    let out = cmd
        .output()
        .with_context(|| format!("could not start {cmd:?}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    Ok(if out.status.success() {
        Ok(stderr)
    } else {
        Err(stderr)
    })
}

/// The failure of control `name`, which must fail; a control that
/// passes fails the check, in D32's words.
pub fn must_fail<O: Outcome>(name: &str, outcome: O) -> Result<O::Failure> {
    outcome.into_failure().map_err(|why| {
        anyhow!(
            "control `{name}` did not fail ({why}): a control that stops failing fails the \
             check (DECISIONS D32)"
        )
    })
}

/// A package's manifest: `name`, private, MIT, edition 2021, its own
/// workspace if `alone`, and `rest` after.
fn manifest(name: &str, version: &str, alone: bool, rest: &str) -> String {
    format!(
        "[package]\nname = \"{name}\"\nversion = \"{version}\"\nedition = \"2021\"\n\
         publish = false\nlicense = \"MIT\"\n{}{rest}",
        if alone { "\n[workspace]\n" } else { "" }
    )
}

/// Clippy with the workspace's `clippy.toml` (in `root`) on two scratch
/// crates: a clean one passes, and one that opens a TCP stream and looks
/// up a name must fail on both, `disallowed_types` and
/// `disallowed_methods`.
pub fn clippy_controls(root: &Path) -> Result<()> {
    let lint = |dir: &Path| {
        outcome(
            Command::new("cargo")
                .arg("clippy")
                .arg("--manifest-path")
                .arg(dir.join("Cargo.toml"))
                .args(["--offline", "--quiet", "--", "-D", "warnings"])
                .env("CLIPPY_CONF_DIR", root)
                .env("CARGO_TARGET_DIR", dir.join("target")),
        )
    };
    let clean = scratch_crate(
        "clippy-clean",
        &[
            ("Cargo.toml", &manifest("control-clean", "0.1.0", true, "")),
            (
                "src/lib.rs",
                "//! A clean crate.\n\npub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n",
            ),
        ],
    )?;
    if let Err(stderr) = lint(&clean)? {
        bail!("clippy fails a clean scratch crate, so its controls say nothing:\n{stderr}");
    }
    let net = scratch_crate(
        "clippy-net",
        &[
            ("Cargo.toml", &manifest("control-net", "0.1.0", true, "")),
            (
                "src/lib.rs",
                "//! A crate that reaches the network.\n\n\
                 use std::net::{TcpStream, ToSocketAddrs};\n\n\
                 pub fn reach() -> std::io::Result<()> {\n    \
                 let _addrs = \"h:1\".to_socket_addrs()?;\n    \
                 let _stream = TcpStream::connect(\"h:1\")?;\n    \
                 Ok(())\n}\n",
            ),
        ],
    )?;
    let stderr = must_fail(
        "clippy on a crate that opens a TCP stream and looks up a name",
        lint(&net)?,
    )?;
    for lint in ["disallowed_types", "disallowed_methods"] {
        if !stderr.contains(lint) {
            bail!("clippy failed the network control, but not on {lint}:\n{stderr}");
        }
    }
    eprintln!("==> clippy's controls failed as they must");
    Ok(())
}

/// cargo-deny's bans from `root`'s `deny.toml` on two scratch
/// workspaces: one without dependencies passes, and one whose member
/// depends on crates named socket2 0.5.0, reqwest 0.12.0 and tokio 1.0.0
/// with its `net` feature must fail, naming all three.
pub fn deny_controls(root: &Path) -> Result<()> {
    let deny = |dir: &Path| {
        outcome(
            Command::new("cargo")
                .arg("deny")
                .arg("--manifest-path")
                .arg(dir.join("Cargo.toml"))
                .arg("--config")
                .arg(root.join("deny.toml"))
                .args(["--offline", "check", "bans"]),
        )
    };
    let banned = ["socket2", "reqwest", "tokio"];
    let workspace = |deps: &str| -> Vec<(String, String)> {
        let mut files = vec![
            (
                "Cargo.toml".to_string(),
                format!(
                    "[workspace]\nmembers = [\"app\"]\nexclude = {banned:?}\nresolver = \"2\"\n"
                ),
            ),
            (
                "app/Cargo.toml".into(),
                manifest(
                    "control-app",
                    "0.1.0",
                    false,
                    &format!("\n[dependencies]\n{deps}"),
                ),
            ),
            ("app/src/lib.rs".into(), String::new()),
        ];
        for (name, version) in banned.into_iter().zip(["0.5.0", "0.12.0", "1.0.0"]) {
            let features = if name == "tokio" {
                "\n[features]\nnet = []\n"
            } else {
                ""
            };
            files.push((
                format!("{name}/Cargo.toml"),
                manifest(name, version, false, features),
            ));
            files.push((format!("{name}/src/lib.rs"), String::new()));
        }
        files
    };
    let write = |name: &str, files: &[(String, String)]| {
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        scratch_crate(name, &files)
    };
    let clean = write("deny-clean", &workspace(""))?;
    if let Err(stderr) = deny(&clean)? {
        bail!(
            "cargo-deny fails a workspace without dependencies, so its controls say nothing:\n{stderr}"
        );
    }
    let net = write(
        "deny-net",
        &workspace(
            "socket2 = { path = \"../socket2\", version = \"0.5.0\" }\n\
             reqwest = { path = \"../reqwest\", version = \"0.12.0\" }\n\
             tokio = { path = \"../tokio\", version = \"1.0.0\", features = [\"net\"] }\n",
        ),
    )?;
    let stderr = must_fail(
        "cargo-deny on a workspace that depends on socket2, reqwest and tokio's net",
        deny(&net)?,
    )?;
    for name in banned {
        if !stderr.contains(&format!("'{name} = ")) {
            bail!("cargo-deny failed the network control, but didn't name {name}:\n{stderr}");
        }
    }
    eprintln!("==> cargo-deny's controls failed as they must");
    Ok(())
}

/// A scratch crate for rustdoc's controls, `rustdoc/<name>`: a lib
/// `doc_gate_control` from `lib` and a bin `doc-gate-control-bin` from
/// `bin`, no dependencies, and an empty `[workspace]` of its own.
fn doc_crate(name: &str, lib: &str, bin: &str) -> Result<PathBuf> {
    let toml = manifest(
        "doc-gate-control",
        "0.1.0",
        true,
        "\n[[bin]]\nname = \"doc-gate-control-bin\"\npath = \"src/main.rs\"\n",
    );
    scratch_crate(
        &format!("rustdoc/{name}"),
        &[
            ("Cargo.toml", &toml),
            ("src/lib.rs", lib),
            ("src/main.rs", bin),
        ],
    )
}

/// Rustdoc as the check runs it ([`crate::check::rustdoc_command`], the
/// check's flags) on scratch crates built offline into
/// `xtask-controls/target`: a clean one passes, and four must fail, each
/// naming its fault: a link to nothing, a link to a name that is both a
/// module and a macro, an unclosed HTML tag in a bin's private item's
/// docs, and the first again under `RUSTDOCFLAGS=-A warnings`, which the
/// check's `-D warnings` comes after.
pub fn rustdoc_controls() -> Result<()> {
    let target = base().join("target");
    let doc = |dir: &Path, flags: OsString| {
        outcome(
            crate::check::rustdoc_command(Some(&dir.join("Cargo.toml")), flags)
                .arg("--offline")
                .env("CARGO_TARGET_DIR", &target),
        )
    };
    let ours = || crate::check::rustdocflags(&[]);
    let lib =
        "//! A clean crate.\n\n/// Adds.\npub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n";
    let bin = "//! Its bin.\n\n/// Says hello.\nfn hello() -> &'static str {\n    \"hello\"\n}\n\n\
               fn main() {\n    println!(\"{}\", hello());\n}\n";
    let clean = doc_crate("clean", lib, bin)?;
    if let Err(stderr) = doc(&clean, ours())? {
        bail!("rustdoc fails a clean scratch crate, so its controls say nothing:\n{stderr}");
    }
    let nowhere = "//! See [`nowhere`].\n";
    let both = "//! [`file`] saves it.\n\n/// Files.\npub mod file {}\n";
    let html = "//! Its bin.\n\n/// spherecut-look-<ms>-<n>.jpg\nfn hello() -> &'static str {\n    \
                \"hello\"\n}\n\nfn main() {\n    println!(\"{}\", hello());\n}\n";
    let allowed = vec![(
        OsString::from("RUSTDOCFLAGS"),
        OsString::from("-A warnings"),
    )];
    let controls = [
        (
            "a link to nothing",
            "nowhere",
            nowhere,
            bin,
            ours(),
            "unresolved link",
        ),
        (
            "a link to both a module and a macro",
            "ambiguous",
            both,
            bin,
            ours(),
            "both a module and a macro",
        ),
        (
            "an unclosed HTML tag in a bin's private docs",
            "html",
            lib,
            html,
            ours(),
            "unclosed HTML tag `ms`",
        ),
        (
            "a link to nothing under RUSTDOCFLAGS=-A warnings",
            "allowed",
            nowhere,
            bin,
            crate::check::rustdocflags(&allowed),
            "unresolved link",
        ),
    ];
    let count = controls.len();
    for (what, name, lib, bin, flags, says) in controls {
        let dir = doc_crate(name, lib, bin)?;
        let stderr = must_fail(&format!("rustdoc on {what}"), doc(&dir, flags)?)?;
        if !stderr.contains(says) {
            bail!("rustdoc failed the control `{what}`, but not with \"{says}\":\n{stderr}");
        }
    }
    eprintln!("==> rustdoc's {count} controls failed as they must");
    Ok(())
}

/// The MSRV build's command ([`crate::check::msrv_command`]) on two
/// scratch crates built offline into `xtask-controls/target`: one whose
/// `rust-version` is `version` passes, and one a minor release past it
/// must fail, cargo saying that it requires that rustc.
pub fn msrv_controls(version: &str) -> Result<()> {
    let (major, minor) = crate::machine::rustc_version(&format!("rustc {version}"))
        .with_context(|| format!("{version:?} isn't a version"))?;
    let past = format!("{major}.{}", minor + 1);
    let target = base().join("target");
    let at = |name: &str, rust: &str| -> Result<Result<String, String>> {
        let dir = scratch_crate(
            &format!("msrv/{name}"),
            &[
                (
                    "Cargo.toml",
                    &format!(
                        "[package]\nname = \"msrv-control\"\nversion = \"0.1.0\"\n\
                         edition = \"2021\"\nrust-version = \"{rust}\"\npublish = false\n\
                         license = \"MIT\"\n\n[workspace]\n"
                    ),
                ),
                ("src/lib.rs", "//! A crate for the MSRV build's controls.\n"),
            ],
        )?;
        outcome(
            crate::check::msrv_command(version, Some(&dir.join("Cargo.toml")), &target)
                .arg("--offline"),
        )
    };
    if let Err(stderr) = at("at", version)? {
        bail!(
            "the MSRV build fails a crate whose rust-version is {version}, so its controls \
             say nothing:\n{stderr}"
        );
    }
    let stderr = must_fail(
        &format!("the MSRV build of a crate that needs Rust {past}"),
        at("past", &past)?,
    )?;
    let says = format!("requires rustc {past}");
    if !stderr.contains(&says) {
        bail!("the MSRV build failed its control, but not with \"{says}\":\n{stderr}");
    }
    eprintln!("==> the MSRV build's controls failed as they must");
    Ok(())
}

/// The scratch test target of the heavy set's controls whose heavy tests
/// are named: two planted heavy tests, one that passes and one that
/// fails, and a Tier 1 test.
const SLOW: &str = "//! The heavy set's controls: two planted heavy tests and a Tier 1 one.

#[test]
fn planted_passes() {}

#[test]
fn planted_fails() {
    panic!(\"a planted heavy failure\");
}

#[test]
fn tier1_here() {}
";

/// The scratch test target that is a planted heavy binary, whole: a test
/// that passes and one that fails.
const WHOLE: &str = "//! The heavy set's controls: a planted heavy binary.

#[test]
fn whole_passes() {}

#[test]
fn whole_fails() {
    panic!(\"a planted heavy binary's failure\");
}
";

/// The scratch test target that is a heavy binary that passes, and a
/// Tier 1 one where the set leaves it be.
const CALM: &str = "//! The heavy set's controls: a binary that passes.

#[test]
fn calm_passes() {}
";

/// The scratch test target that takes a known time, at least 0.4 s, for
/// the everyday total's control.
const PACED: &str = "//! The everyday total's control: a binary that takes a known time.

#[test]
fn paced() {
    std::thread::sleep(std::time::Duration::from_millis(400));
}
";

/// The planted heavy set: both of `slow`'s planted tests by name, and
/// `whole` whole.
const PLANTED: &[Heavy] = &[
    heavy::named(
        Why::Fit,
        "heavy-control",
        "slow",
        &["planted_passes", "planted_fails"],
    ),
    heavy::whole(Why::Rung4, "heavy-control", "whole"),
];

/// A heavy set that passes: `slow`'s test that passes, and `calm` whole.
const PASSING: &[Heavy] = &[
    heavy::named(Why::Fit, "heavy-control", "slow", &["planted_passes"]),
    heavy::whole(Why::Rung4, "heavy-control", "calm"),
];

/// Writes the heavy set's scratch workspace, `heavy` in `base`: package
/// `heavy-control`, whose test targets are `slow` ([`SLOW`]), `whole`
/// ([`WHOLE`]), `calm` ([`CALM`]) and `paced` ([`PACED`]).
fn heavy_scratch(base: &Path) -> Result<PathBuf> {
    scratch_crate_in(
        base,
        "heavy",
        &[
            ("Cargo.toml", &manifest("heavy-control", "0.1.0", true, "")),
            ("src/lib.rs", "//! A crate for the heavy set's controls.\n"),
            ("tests/slow.rs", SLOW),
            ("tests/whole.rs", WHOLE),
            ("tests/calm.rs", CALM),
            ("tests/paced.rs", PACED),
        ],
    )
}

/// What cargo gets for a run on the heavy set's scratch workspace: its
/// target directory, `target`, and no network.
fn heavy_env(target: &Path) -> [(&'static str, &OsStr); 2] {
    [
        ("CARGO_TARGET_DIR", target.as_os_str()),
        ("CARGO_NET_OFFLINE", OsStr::new("true")),
    ]
}

/// `text`, another cargo run's output, quoted for a message: as it is,
/// its status lines would read as a run's own to whatever reads this
/// one's, hw-test's Tier 1 run among them.
fn quoted(text: &str) -> String {
    last_lines(text, 30)
        .lines()
        .map(|l| format!("\n| {l}"))
        .collect()
}

/// The check's Tier 1 run ([`crate::check::tier1_args`]) on the heavy
/// set's scratch workspace in `dir`, built into `target`: with
/// [`PLANTED`] left out it passes, and runs the tests that aren't heavy;
/// with the planted binary left in it must fail on its failing test, and
/// with the planted named tests left in on theirs.
fn tier1_control(dir: &Path, target: &Path) -> Result<()> {
    let env = heavy_env(target);
    let targets = heavy::test_targets(dir, &env)?;
    let tier1 = |set: &[Heavy]| -> Result<Result<String, String>> {
        let args = crate::check::tier1_args(&targets, set)?;
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let ran = cargo_teed_in(dir, &args, &env, &[], false);
        Ok(if ran.ok { Ok(ran.text) } else { Err(ran.text) })
    };
    match tier1(PLANTED)? {
        Err(text) => bail!(
            "the check's Tier 1 run fails a scratch workspace whose failing tests are in its \
             heavy set, which it leaves out:{}",
            quoted(&text)
        ),
        Ok(text) => {
            for test in ["tier1_here", "calm_passes"] {
                if !text.contains(&format!("test {test} ... ok")) {
                    bail!(
                        "the check's Tier 1 run left {test}, which isn't heavy, out of a \
                         scratch workspace:{}",
                        quoted(&text)
                    );
                }
            }
        }
    }
    // Cargo stops at the first binary that fails, so each half of the set
    // is left in on its own: the whole binary, then the named tests.
    for (left_in, kept, test) in [
        ("the planted heavy binary", &PLANTED[..1], "whole_fails"),
        ("the planted heavy test", &PLANTED[1..], "planted_fails"),
    ] {
        let text = must_fail(
            &format!("the check's Tier 1 run on a scratch workspace, {left_in} left in"),
            tier1(kept)?,
        )?;
        if !text.contains(&format!("test {test} ... FAILED")) {
            bail!(
                "the check's Tier 1 run failed its control, but not on {test}:{}",
                quoted(&text)
            );
        }
    }
    Ok(())
}

/// The function that runs Tier 1 and holds it to a total:
/// [`crate::check::tier1`], or a control's stand-in for it.
type Tier1 = fn(&Path, &[String], &[(&str, &OsStr)], f64, bool) -> Result<String>;

/// The everyday total, through `tier1`, on the heavy set's scratch
/// workspace in `dir`, built into `target`, its Tier 1 run leaving
/// [`PLANTED`] out: held to a minute it passes, naming `paced` the
/// slowest, and held to 0.2 s, less than `paced` alone takes, it must
/// fail, naming `paced` and saying the run is over the total. It reads
/// libtest's times as this toolchain prints them, so a format that the
/// reading misses fails it.
fn cost_control(dir: &Path, target: &Path, tier1: Tier1) -> Result<()> {
    let env = heavy_env(target);
    let targets = heavy::test_targets(dir, &env)?;
    let args = crate::check::tier1_args(&targets, PLANTED)?;
    let said = tier1(dir, &args, &env, 60.0, false).map_err(|e| {
        anyhow!(
            "the everyday total of 60 s fails a scratch workspace whose tests take a second or \
             so, so its control says nothing: {e}"
        )
    })?;
    if !said.contains("; the slowest: paced ") {
        bail!(
            "the everyday total's run on a scratch workspace didn't name `paced` the slowest: {said}"
        );
    }
    let why = must_fail(
        "the everyday total of 0.2 s on a scratch workspace whose `paced` takes 0.4 s",
        tier1(dir, &args, &env, 0.2, false),
    )?
    .to_string();
    if !why.contains("; the slowest: paced ") || !why.contains("over the total") {
        bail!(
            "the everyday total failed its control, but not naming `paced` over the total: {why}"
        );
    }
    Ok(())
}

/// The merge's heavy step, `runner`, on the heavy set's scratch
/// workspace in `dir`, built into `target`: it passes [`PASSING`], and
/// must fail [`PLANTED`], naming its failing test and its failing
/// binary's, with their panics.
fn merge_control(dir: &Path, target: &Path, runner: Runner) -> Result<()> {
    let env = heavy_env(target);
    if let Err(why) = runner(dir, PASSING, false, &env, false) {
        bail!(
            "the merge's heavy step fails a planted heavy set that passes, so its control says \
             nothing:{}",
            quoted(&why)
        );
    }
    let why = must_fail(
        "the merge's heavy step on a planted failing heavy test and binary",
        runner(dir, PLANTED, false, &env, false),
    )?;
    let named = ["slow::planted_fails failed", "a planted heavy failure"];
    let whole = [
        "whole::whole_fails failed",
        "a planted heavy binary's failure",
    ];
    if !named.iter().chain(&whole).all(|said| why.contains(said)) || why.contains("whole_passes") {
        bail!(
            "the merge's heavy step failed its control, but not naming planted_fails and \
             whole_fails alone, with their panics:{}",
            quoted(&why)
        );
    }
    Ok(())
}

/// The heavy set's controls, on a scratch workspace whose planted heavy
/// set holds a test that fails and a binary that fails: the check's Tier
/// 1 run passes it, leaving both out, and must fail it once either is
/// left in; the everyday total on that run ([`crate::check::tier1`])
/// passes it under a minute and must fail it under 0.2 s, naming its
/// slowest binary; with `merge`, the merge's heavy step
/// ([`heavy::run_set`]) passes a set that passes and must fail the
/// planted one, naming both. They run in the dev profile, offline, built
/// into `xtask-controls/target`.
pub fn heavy_controls(merge: bool) -> Result<()> {
    let dir = heavy_scratch(&base())?;
    let target = base().join("target");
    tier1_control(&dir, &target)?;
    cost_control(&dir, &target, crate::check::tier1)?;
    if merge {
        merge_control(&dir, &target, heavy::run_set)?;
    }
    eprintln!("==> the heavy set's and the everyday total's controls failed as they must");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The merge's heavy step catches a planted failing heavy test and a
    /// planted failing heavy binary: on a scratch workspace it passes a
    /// set that passes and fails the planted one, through `must_fail`,
    /// naming each and its panic; and the check's Tier 1 run on the same
    /// workspace leaves both out, runs the rest, and fails each once it
    /// is left in; and the everyday total on that Tier 1 run passes it
    /// under a minute and fails it under 0.2 s, naming the planted
    /// `paced` binary. The controls: a heavy step that passes whatever it
    /// runs, as one that reads cargo's exit status of a run that ran
    /// nothing would, which the merge's control must fail, and a total
    /// that passes whatever it is given, which the total's must.
    #[test]
    fn the_merge_catches_a_planted_failing_heavy_test() {
        let base = std::env::temp_dir().join(format!("xtask-heavy-{}", std::process::id()));
        let dir = heavy_scratch(&base).unwrap();
        let target = base.join("target");
        merge_control(&dir, &target, heavy::run_set).unwrap();
        tier1_control(&dir, &target).unwrap();
        cost_control(&dir, &target, crate::check::tier1).unwrap();
        // The control's control: a total that passes whatever run it is
        // given, as one that read no times and summed none would.
        let e = must_fail(
            "an everyday total that passes whatever it runs",
            cost_control(&dir, &target, |_, _, _, _, _| {
                Ok("; the slowest: paced 0.4 s".into())
            }),
        )
        .unwrap();
        assert!(
            e.to_string().contains(
                "control `the everyday total of 0.2 s on a scratch workspace whose `paced` takes \
                 0.4 s` did not fail"
            ),
            "{e}"
        );
        let e = must_fail(
            "a heavy step that passes whatever it runs",
            merge_control(&dir, &target, |_, _, _, _, _| Ok(())),
        )
        .unwrap();
        assert!(
            e.to_string().contains(
                "control `the merge's heavy step on a planted failing heavy test and binary` \
                 did not fail"
            ),
            "{e}"
        );
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_scratch_crate_is_written_afresh_with_a_workspace_of_its_own() {
        let base = std::env::temp_dir().join(format!("xtask-scratch-{}", std::process::id()));
        let files = [
            ("Cargo.toml", "[package]\nname = \"x\"\n\n[workspace]\n"),
            ("src/lib.rs", "pub fn x() {}\n"),
        ];
        let dir = scratch_crate_in(&base, "one", &files).unwrap();
        assert_eq!(dir, base.join("one"));
        std::fs::write(dir.join("left-over"), "").unwrap();
        let dir = scratch_crate_in(&base, "one", &files).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("src/lib.rs")).unwrap(),
            "pub fn x() {}\n"
        );
        assert!(!dir.join("left-over").exists());
        // The control: a crate cargo would take for one of ours.
        let e = must_fail(
            "a scratch crate without a workspace of its own",
            scratch_crate_in(&base, "two", &[("Cargo.toml", "[package]\nname = \"y\"\n")]),
        )
        .unwrap();
        assert!(e.to_string().contains("[workspace] of its own"), "{e}");
        assert!(!base.join("two").exists());
        // A control that passes fails the check, in D32's words.
        let e = must_fail("a check that passes", true).unwrap_err();
        assert_eq!(
            e.to_string(),
            "control `a check that passes` did not fail (it passed): a control that stops \
             failing fails the check (DECISIONS D32)"
        );
        std::fs::remove_dir_all(&base).ok();
    }
}
