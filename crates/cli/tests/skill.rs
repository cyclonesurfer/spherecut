//! `spherecut agents install-skill --dry-run` finds its folders through
//! `spherecut_core::dirs` (M3 plan 17's first sentence and 22.1's
//! done-when, "`skill.rs` on `core::dirs` with its tests unchanged"): the
//! binary run under a cleared environment of the test's own, with `HOME`
//! a folder of the test's and `XDG_DATA_HOME` absolute, relative and
//! unset. Nothing is written, and nothing outside the test's folder is
//! read. M3.16 unit (a) builds it.
//!
//! Budget (4.1 rule 5, 19.6): its 0.1 s share of 19.6's "exposure and
//! profiles ≤ 3 s each", unmeasured: the unit measures it and reports
//! what it takes, and never meets it by cutting a check or a control.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::OnceLock;
use std::time::Instant;

/// The suite's share, in seconds, of M3 plan 19.6's profiles row: printed
/// against, never enforced.
const BUDGET_S: f64 = 0.1;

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
#[ignore = "M3.16 unit (a)"]
fn install_skill_finds_its_folders_through_core_dirs() {
    let _time = timed("install_skill_finds_its_folders_through_core_dirs");
    todo!()
}
