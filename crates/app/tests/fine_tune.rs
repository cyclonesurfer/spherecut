//! M3.13's end to end on one fixture (M3 plan 13.4 and 14): the seam
//! drag, Measure seam, `look seam` and Estimate distance agreeing on one
//! seam. M3.13 unit (d) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

/// The binary's budget, in seconds: a placeholder, since M3 plan 19.6's
/// "app kittests ≤ 10 s" row has no share left for M3.13 (amendment 12:
/// "M3.13's share of the row is gone"), so the binary's time is reported
/// as growth of M3's 137.5 s. It is printed against, never enforced.
/// M3.13 unit (d) sets it from three runs plus 20 %.
const BUDGET_S: f64 = 1.0;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget. The tests run side
/// by side, so none of them can time the rest: the last line printed is
/// the binary's time.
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
        let binary = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

#[test]
#[ignore = "M3.13 unit (d)"]
fn fine_tune_end_to_end_on_one_fixture() {
    let _t = timed("fine_tune_end_to_end_on_one_fixture");
    todo!()
}
