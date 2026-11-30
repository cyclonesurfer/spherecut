//! Rung 4 of the M3 plan's 4.2: the export of a camera's pair, stitched,
//! on 11.5's fixture and on its moving twin (synth's
//! `project::moving_spec`), flat on a side seam and 360, against
//! `render_still` of the reference rig built from synth's truth through
//! `spherecut_boundary::sphere_rig`, never read from the project (4.1
//! rule 2). Section 12's four controls must each miss: lens 1 a frame
//! late, both a frame late, the tune dropped, and gains off on the Auto
//! twin; the frame-late controls run on the moving twin, where a late
//! frame differs. M3.11 unit (c) builds it.
//!
//! The suite prints each test's time against its budget (4.1 rule 5),
//! its share of 19.6's "export parity and controls ≤ 15 s (M3.11)".

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

/// The suite's budget in seconds: rung 4 with every control, a share of
/// 19.6's 15 s that nobody has measured yet. It is printed against,
/// never met by cutting a check, a control or a fixture.
const BUDGET_S: f64 = 5.5;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A Tier 1 test's clock, which prints as the test ends how long it took
/// and how long the suite has run, against the suite's budget.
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
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

#[test]
#[ignore = "M3.11 unit (c)"]
fn rung4_flat_on_a_side_seam_matches_the_reference_rig() {
    let _time = timed("rung4_flat_on_a_side_seam_matches_the_reference_rig");
    todo!()
}

#[test]
#[ignore = "M3.11 unit (c)"]
fn rung4_360_matches_the_reference_rig() {
    let _time = timed("rung4_360_matches_the_reference_rig");
    todo!()
}

#[test]
#[ignore = "M3.11 unit (c)"]
fn rung4_auto_twin_reads_its_gains_at_each_frame() {
    let _time = timed("rung4_auto_twin_reads_its_gains_at_each_frame");
    todo!()
}
