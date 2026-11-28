//! 8.5's recovery (M3 plan 8.5): the fit, on coded files of the X5-like
//! rig with camera-like noise, gives back the geometry planted in them,
//! and each expected verdict is a `must_fail` control on its rule.
//!
//! Budget (M3 plan 4.1 rule 5, 19.6): 15 s, which the test prints its
//! time against.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::Instant;

/// The recovery's budget, in seconds (19.6).
const BUDGET_S: f64 = 15.0;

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
            "{}: {:.3} s, of the recovery's {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// Under 2 seeded planted geometries, one at R = ∞ over a ground plane
/// and one at R = 1.5 m, among the planted one's hard neighbours and 24
/// random candidates, the fit settles what 8.5 says each can settle and
/// leaves open what it says each can't.
#[test]
#[ignore = "M3.6 unit (b)"]
fn fit_recovers_planted_geometry() {
    let _time = timed("fit_recovers_planted_geometry");
    todo!()
}
