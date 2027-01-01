//! What a Tier 1 test leaves out on this machine (the 2026-11-11 project
//! review's F056 and F065). A Tier 1 test passes or fails, so one that
//! checks what happens without a render node, say, can only return early
//! where there is one, and libtest then counts it passed with its output
//! hidden. [`not_run_here`] says so where hw-test's report reads it.

use std::io::Write;
use std::path::Path;

/// The file [`not_run_here`] adds its lines to, which `cargo xtask
/// hw-test` names for Tier 1 and lists under "Tier 1 on this machine".
pub const NOT_RUN_ENV: &str = "SPHERECUT_NOT_RUN_OUT";

/// Say that the test on this thread leaves `what` unchecked on this
/// machine, and why: a line on stderr, and one in [`NOT_RUN_ENV`]'s file
/// where that is set. The test goes on, or returns, as its caller does.
/// Its name is its thread's, as libtest names it; on a thread without one
/// the line has the caller's place alone.
#[track_caller]
pub fn not_run_here(what: impl std::fmt::Display) {
    let thread = std::thread::current();
    let line = line(
        thread.name(),
        std::panic::Location::caller().file(),
        &what.to_string(),
    );
    eprintln!("not run here: {line}");
    let Some(out) = std::env::var_os(NOT_RUN_ENV) else {
        return;
    };
    if let Err(e) = add(Path::new(&out), &line) {
        eprintln!("could not add to {}: {e}", out.to_string_lossy());
    }
}

/// "`test` (file): what", on one line.
fn line(test: Option<&str>, file: &str, what: &str) -> String {
    let what: Vec<&str> = what.split_whitespace().collect();
    let what = what.join(" ");
    match test {
        Some(t) => format!("`{t}` ({file}): {what}"),
        None => format!("{file}: {what}"),
    }
}

fn add(out: &Path, line: &str) -> std::io::Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)?;
    f.write_all(format!("{line}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each call adds its one line, whatever lines its reason had.
    #[test]
    fn each_line_names_its_test_and_file() {
        let out = std::env::temp_dir().join(format!("spherecut-not-run-{}", std::process::id()));
        let _ = std::fs::remove_file(&out);
        add(
            &out,
            &line(Some("a::test"), "crates/a.rs", "a node\n  is there"),
        )
        .unwrap();
        add(&out, &line(None, "crates/b.rs", "no clear_refs")).unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        std::fs::remove_file(&out).unwrap();
        assert_eq!(
            text,
            "`a::test` (crates/a.rs): a node is there\ncrates/b.rs: no clear_refs\n"
        );
    }
}
