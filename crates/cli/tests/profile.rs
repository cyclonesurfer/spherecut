//! A stitch profile end to end through the binaries (M3 plan 17, 14's
//! `apply_profile` row): applied through `spherecut call` and rendered by
//! `spherecut frame --project` before and after its file is deleted, the
//! same bytes both times; and reached only beneath a read root (D45).
//! M3.16 unit (d) builds it.
//!
//! Budget (4.1 rule 5, 19.6): its 0.2 s share of 19.6's "exposure and
//! profiles ≤ 3 s each", unmeasured and likely overrun, since each test
//! runs the binary several times and renders on lavapipe: the unit
//! measures it and reports what it takes, and never meets it by cutting
//! a check or a control.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::OnceLock;
use std::time::Instant;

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

#[test]
#[ignore = "M3.16 unit (d)"]
fn a_profile_applied_through_the_cli_renders_the_same_after_its_file_is_deleted() {
    let _time =
        timed("a_profile_applied_through_the_cli_renders_the_same_after_its_file_is_deleted");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (d)"]
fn the_cli_reaches_a_profile_only_beneath_a_read_root() {
    let _time = timed("the_cli_reaches_a_profile_only_beneath_a_read_root");
    todo!()
}
