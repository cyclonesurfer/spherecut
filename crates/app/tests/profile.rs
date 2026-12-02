//! The Stitch pane's Profile line (M3 plan 13.3, 17): Save profile as…,
//! Apply ▾ and Use for this camera, each stitch profile job off the UI
//! thread, and a new project of the same camera opening with its default,
//! with a notice and an undo. One window, on lavapipe. M3.16 unit (b)
//! builds it.
//!
//! Budget (4.1 rule 5, 19.6): unit (b)'s 1.3 s share of 19.6's "exposure
//! and profiles ≤ 3 s each", for crates/app/src/profile.rs's unit tests,
//! this binary's window and tests/never_blocks_profile.rs's, likely
//! overrun, since a window costs about 1.3 s here: unmeasured, measured
//! by the unit and reported, and never met by cutting a check, a control,
//! a fixture or a window.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

/// The binary's share, in seconds, of M3 plan 19.6's profiles row: printed
/// against, never enforced.
const BUDGET_S: f64 = 1.3;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its share. The tests run side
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
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s share of profiles' 3 s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

#[test]
#[ignore = "M3.16 unit (b)"]
fn the_profile_line_saves_applies_and_marks_and_a_new_project_opens_with_the_default() {
    let _time =
        timed("the_profile_line_saves_applies_and_marks_and_a_new_project_opens_with_the_default");
    todo!()
}
