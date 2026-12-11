//! Tier 1's cost (DECISIONS D84): the everyday check's hard total.
//!
//! `cargo xtask check` runs Tier 1 but the heavy set (`heavy.rs`) and
//! then holds the run to [`TOTAL_S`]: its test binaries' times, summed,
//! as libtest times each (`finished in`, from a binary's first test to
//! its last, its tests on libtest's threads). Cargo's build and its time
//! between binaries are left out. Over the total the check fails, naming
//! the slowest binaries; a suite too slow for the total moves to the
//! heavy set as a `Why::Cost` line and runs before every push to main,
//! in `cargo xtask check --merge`, and no test is deleted to make room
//! (Pat's choice of 2026-12-10, D82). Under it the check prints the sum
//! and the slowest, so that the cost of a new suite shows in every run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::hw_test;

/// The everyday check's total, in seconds of libtest's time summed over
/// Tier 1's test binaries, on four cores: the cloud box the building
/// agent runs on and CI's `ubuntu-24.04` runner, each four cores and
/// 16 GB. With D84's lines in the heavy set the sum was 543 s and 556 s
/// in two runs at the slice's tip (1,086 to 1,320 s before), and the
/// total is about a quarter over the higher, since the same tests vary
/// by a fifth from run to run there (D84).
pub(crate) const TOTAL_S: f64 = 700.0;

/// How many of the slowest binaries a verdict names.
const SLOWEST: usize = 5;

/// A test binary's time in a run.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Timed {
    /// Its name as hw-test's reports give it: the executable's without
    /// cargo's hash (`parity`, `spherecut_export` for a library's own
    /// tests), or `<package>/<target>` where two packages' share it.
    pub(crate) binary: String,
    /// libtest's `finished in`.
    pub(crate) seconds: f64,
}

/// libtest's time in one binary's part of a run: the `finished in` of
/// its `test result:` line, none where it printed none (it didn't
/// finish).
fn finished_in(text: &str) -> Option<f64> {
    let line = text.lines().find(|l| l.starts_with("test result:"))?;
    let (_, time) = line.rsplit_once("; finished in ")?;
    time.trim().strip_suffix('s')?.parse().ok()
}

/// Each test binary's time in `output`, the output of a `cargo test` run
/// in `dir`, in the order they ran, named with `packages` (each test
/// executable's package, by its absolute path) where two share a name.
/// A binary that printed no result line is left out: it didn't finish,
/// and the run failed on it.
pub(crate) fn times(output: &str, packages: &BTreeMap<PathBuf, String>, dir: &Path) -> Vec<Timed> {
    let parts = hw_test::split_by_binary(output);
    let names = hw_test::binary_names(parts.iter().map(|(bin, _)| bin), packages, dir);
    parts
        .iter()
        .filter_map(|(bin, text)| {
            Some(Timed {
                binary: names.get(bin)?.clone(),
                seconds: finished_in(text)?,
            })
        })
        .collect()
}

/// The verdict on a Tier 1 run's `times` against `total_s`: the line the
/// check prints, with the sum and the slowest binaries, or over the total
/// why it fails, with what to do. A run with no binary's time fails: the
/// total can't be judged, and a check that read none would pass any run.
pub(crate) fn judge(times: &[Timed], total_s: f64) -> Result<String, String> {
    if times.is_empty() {
        return Err(
            "the Tier 1 run printed no test binary's time (libtest's `finished in`), so it \
             can't be held to the everyday total (D84)"
                .into(),
        );
    }
    let sum: f64 = times.iter().map(|t| t.seconds).sum();
    let mut slowest: Vec<&Timed> = times.iter().collect();
    slowest.sort_by(|a, b| {
        b.seconds
            .total_cmp(&a.seconds)
            .then_with(|| a.binary.cmp(&b.binary))
    });
    let named: Vec<String> = slowest
        .iter()
        .take(SLOWEST)
        .map(|t| format!("{} {:.1} s", t.binary, t.seconds))
        .collect();
    let said = format!(
        "Tier 1's {} test binaries took {sum:.0} s summed, against the everyday total of \
         {total_s:.0} s (D84); the slowest: {}",
        times.len(),
        named.join(", ")
    );
    if sum <= total_s {
        Ok(said)
    } else {
        Err(format!(
            "{said}. That is over the total: move a slow suite to the heavy set, a `Why::Cost` \
             line in xtask/src/heavy.rs that `cargo xtask check --merge` runs before every \
             push to main, and say so in D84's notes; no test is deleted to make room"
        ))
    }
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// One binary's part of a canned `cargo test` run.
    fn part(running: &str, exe: &str, tests: &[&str], seconds: &str) -> String {
        let mut text = format!(
            "     Running {running} ({exe})\n\nrunning {} tests\n",
            tests.len()
        );
        for test in tests {
            text.push_str(&format!("test {test} ... ok\n"));
        }
        text.push_str(&format!(
            "\ntest result: ok. {} passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; \
             finished in {seconds}s\n\n",
            tests.len()
        ));
        text
    }

    /// A canned Tier 1 run: compiler output, a library's tests, a binary
    /// whose name no other package's has, two packages' `render`, and a
    /// binary that died before its result line.
    fn canned() -> String {
        [
            "   Compiling spherecut-export v0.1.0 (/w/crates/export)\n    Finished `test` \
             profile [unoptimized + debuginfo] target(s) in 1.00s\n"
                .to_string(),
            part(
                "unittests src/lib.rs",
                "target/debug/deps/spherecut_export-0123456789abcdef",
                &["a", "b"],
                "15.44",
            ),
            part(
                "tests/parity.rs",
                "target/debug/deps/parity-0123456789abcdef",
                &["finished_in_its_name"],
                "107.05",
            ),
            part(
                "tests/render.rs",
                "target/debug/deps/render-1111111111111111",
                &["c"],
                "66.50",
            ),
            part(
                "tests/render.rs",
                "target/debug/deps/render-2222222222222222",
                &["d"],
                "16.54",
            ),
            "     Running tests/died.rs (target/debug/deps/died-3333333333333333)\n\nrunning 1 \
             test\ntest e has been running for over 60 seconds\nerror: test failed, to rerun \
             pass `--test died`\n"
                .to_string(),
        ]
        .concat()
    }

    /// The packages of the canned run's two `render` binaries, in `dir`.
    fn packages(dir: &Path) -> BTreeMap<PathBuf, String> {
        [
            ("render-1111111111111111", "spherecut-cli"),
            ("render-2222222222222222", "spherecut-agent"),
        ]
        .into_iter()
        .map(|(exe, package)| (dir.join("target/debug/deps").join(exe), package.to_string()))
        .collect()
    }

    /// A run's binaries are timed by libtest's `finished in`, in the order
    /// they ran, and named as hw-test's reports name them: two packages'
    /// `render` after their packages. A binary with no result line is
    /// left out. The control: without the packages, the two `render`s
    /// keep cargo's hashes instead.
    #[test]
    fn each_binary_is_timed_by_libtests_finished_in() {
        let dir = Path::new("/w");
        let got = times(&canned(), &packages(dir), dir);
        let want = [
            ("spherecut_export", 15.44),
            ("parity", 107.05),
            ("spherecut-cli/render", 66.5),
            ("spherecut-agent/render", 16.54),
        ]
        .map(|(binary, seconds)| Timed {
            binary: binary.into(),
            seconds,
        });
        assert_eq!(got, want);
        let bare = times(&canned(), &BTreeMap::new(), dir);
        let names: Vec<&str> = bare.iter().map(|t| t.binary.as_str()).collect();
        assert_eq!(
            names,
            [
                "spherecut_export",
                "parity",
                "render-1111111111111111",
                "render-2222222222222222"
            ]
        );
        let empty = "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; \
                     finished in 0.00s";
        assert_eq!(finished_in(empty), Some(0.0));
        assert_eq!(finished_in("running 1 test\ntest a ... ok\n"), None);
    }

    /// Under the total, or at it, the check passes and says the sum and
    /// the five slowest, slowest first; over it, it fails saying the same
    /// and where a slow suite goes; a run with no times fails. The
    /// controls: the canned run's sum, 205.53 s, against its own sum and
    /// against 204 s.
    #[test]
    fn the_everyday_total_fails_a_run_over_it_naming_the_slowest() {
        let dir = Path::new("/w");
        let got = times(&canned(), &packages(dir), dir);
        let said = judge(&got, 206.0).unwrap();
        assert_eq!(
            said,
            "Tier 1's 4 test binaries took 206 s summed, against the everyday total of 206 s \
             (D84); the slowest: parity 107.0 s, spherecut-cli/render 66.5 s, spherecut-agent/\
             render 16.5 s, spherecut_export 15.4 s"
        );
        judge(&got, 205.53).unwrap();
        let why = must_fail("the canned run against 204 s", judge(&got, 204.0));
        assert!(
            why.starts_with(
                "Tier 1's 4 test binaries took 206 s summed, against the everyday total of 204 \
                 s (D84); the slowest: parity 107.0 s"
            ),
            "{why}"
        );
        assert!(
            why.contains("`Why::Cost` line in xtask/src/heavy.rs"),
            "{why}"
        );
        assert!(why.contains("no test is deleted"), "{why}");
        // Five slowest at most, ties by name.
        let many: Vec<Timed> = (0..7)
            .map(|i| Timed {
                binary: format!("b{}", 6 - i),
                seconds: if i < 2 { 9.0 } else { f64::from(i) },
            })
            .collect();
        let said = judge(&many, 100.0).unwrap();
        assert!(
            said.ends_with("the slowest: b5 9.0 s, b6 9.0 s, b0 6.0 s, b1 5.0 s, b2 4.0 s"),
            "{said}"
        );
        let why = must_fail("a run with no times", judge(&[], 600.0));
        assert!(why.contains("printed no test binary's time"), "{why}");
    }
}
