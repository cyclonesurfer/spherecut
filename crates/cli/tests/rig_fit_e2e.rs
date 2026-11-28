//! `rig-fit` from a file to its report (M3 plan 8.9): a synthetic
//! camera's file with a planted geometry, decoded, fitted and judged in
//! one run of `spherecut_cli::fit::run`.
//!
//! Budget (M3 plan 4.1 rule 5): 3 s, until the run is measured; the
//! test prints its time against it. 19.6 has no row for it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Instant;

/// The run's budget, in seconds.
const BUDGET_S: f64 = 3.0;

/// A test's clock, which prints as the test ends how long it took.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        eprintln!(
            "{}: {:.3} s, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// A file of a planted geometry, given to `rig-fit` with the planted
/// one among its candidates, comes back with that geometry's class
/// first and an entry that names it.
#[test]
#[ignore = "M3.6 unit (d)"]
fn rig_fit_reports_a_planted_insv() {
    let _time = timed("rig_fit_reports_a_planted_insv");
    todo!()
}
