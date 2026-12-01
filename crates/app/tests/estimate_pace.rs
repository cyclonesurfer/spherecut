//! Estimate distance stands aside while the viewer plays (M3 plan 13.4
//! and 16): `estimate_distance_stands_aside_while_playing`, 13.4's test,
//! alone, in a binary of its own so that no other kittest's rendering
//! shares its steps' time against the pace's `AT_MOST` (100 ms,
//! `crates/export/src/pace.rs`), as tests/never_blocks.rs keeps its own
//! and its camera file's case and the refused pair's keep theirs
//! (tests/never_blocks_camera.rs and tests/never_blocks_refused.rs).
//! M3.13 unit (b) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

/// The binary's budget, in seconds: a placeholder, since M3 plan 19.6's
/// "app kittests ≤ 10 s" row has no share left for M3.13 (amendment 12:
/// "M3.13's share of the row is gone"), so the binary's time is reported
/// as growth of M3's 137.5 s. It is printed against, never enforced.
/// M3.13 unit (b) sets it from three runs plus 20 %.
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
#[ignore = "M3.13 unit (b)"]
fn estimate_distance_stands_aside_while_playing() {
    let _t = timed("estimate_distance_stands_aside_while_playing");
    todo!()
}
