//! The fit's tests (M3 plan 8.4 to 8.8), in one binary:
//!
//! - `engine`: the prediction, the frames at rest, stages G, F and J,
//!   the decisiveness rule and the gain, each on fields and strips whose
//!   truth is planted;
//! - `rules`: 8.6's rules as `fit::verdict` applies them to reports;
//! - `outside`: the checks from outside the seam, the horizon, the
//!   thumbnail, the image circle and the lens offset.
//!
//! The recovery of a planted geometry from coded files is
//! `tests/fit_recovery.rs`, and the matrix of truths `tests/fit_matrix.rs`.
//!
//! Budget (M3 plan 4.1 rule 5): 3 s for the suite, which each test
//! prints its time against. 19.6 has no row for it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../common/mod.rs"]
mod common;

mod engine;
mod outside;
mod rules;

use std::sync::OnceLock;
use std::time::Instant;

/// The suite's budget, in seconds.
const BUDGET_S: f64 = 3.0;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and how
/// long the suite has run. The tests run side by side, so none of them
/// can time the rest: the last line printed is the suite's time.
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
            "{}: {:.3} s; the suite {suite:.3} s so far, of the fit tests' {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}
