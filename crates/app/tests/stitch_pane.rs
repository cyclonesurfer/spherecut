//! The Stitch pane (M3 plan 13.3): the geometry's status, evidence and
//! buttons, each lens's numbers and the seam's, each change one undo
//! step, the pane with no pair to stitch, its fit in a 960 by 600 window,
//! and its edits reaching the picture. One window a test, on lavapipe.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

/// The binary's budget, in seconds: with tests/stitch.rs's, M3.10's share
/// of M3 plan 19.6's "app kittests ≤ 10 s" row, on paper and unmeasured.
/// It is printed against, never enforced.
const BUDGET_S: f64 = 1.5;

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
#[ignore = "M3.10 unit (c)"]
fn the_panes_geometry_is_the_sources_and_each_button_is_one_step() {
    let _t = timed("the_panes_geometry_is_the_sources_and_each_button_is_one_step");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (c)"]
fn a_lens_number_edits_only_its_lens_in_one_undo_step() {
    let _t = timed("a_lens_number_edits_only_its_lens_in_one_undo_step");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (c)"]
fn the_seam_width_distance_and_seam_view_are_the_rigs() {
    let _t = timed("the_seam_width_distance_and_seam_view_are_the_rigs");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (c)"]
fn the_pane_says_so_when_theres_no_pair_to_stitch() {
    let _t = timed("the_pane_says_so_when_theres_no_pair_to_stitch");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (c)"]
fn the_pane_fits_a_960_by_600_window() {
    let _t = timed("the_pane_fits_a_960_by_600_window");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (d)"]
fn the_panes_edits_reach_the_picture() {
    let _t = timed("the_panes_edits_reach_the_picture");
    todo!()
}
