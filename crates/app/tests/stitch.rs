//! The window with a camera's pair (M3 plan 13.2 and 13.5): the open
//! flow's answers and their notices, a camera the table doesn't stitch,
//! "Treat as equirect" and "Stitch it", the stitched viewer held to the
//! still renderer (rung 5 of section 4.2, on 11.5's fixture), the
//! overview, Raw lenses, and the lock's notices. One window a test, on
//! lavapipe; rung 5 on the hardware adapter is Tier 2.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

/// The binary's budget, in seconds: with tests/stitch_pane.rs's, M3.10's
/// share of M3 plan 19.6's "app kittests ≤ 10 s" row, on paper and
/// unmeasured. It is printed against, never enforced.
const BUDGET_S: f64 = 5.5;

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
#[ignore = "M3.10 unit (a)"]
fn a_camera_file_opens_stitched_or_as_its_lenses_and_says_why() {
    let _t = timed("a_camera_file_opens_stitched_or_as_its_lenses_and_says_why");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn an_unstitchable_cameras_file_shows_its_lenses_with_the_tables_words() {
    let _t = timed("an_unstitchable_cameras_file_shows_its_lenses_with_the_tables_words");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn treat_as_equirect_is_one_undo_step_and_the_export_stays_refused() {
    let _t = timed("treat_as_equirect_is_one_undo_step_and_the_export_stays_refused");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn stitch_it_is_one_undo_step_and_a_refusal_changes_nothing() {
    let _t = timed("stitch_it_is_one_undo_step_and_a_refusal_changes_nothing");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn a_superseded_geometry_is_offered_and_only_an_edit_takes_it() {
    let _t = timed("a_superseded_geometry_is_offered_and_only_an_edit_takes_it");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn a_file_whose_streams_all_failed_holds_nothing_back() {
    let _t = timed("a_file_whose_streams_all_failed_holds_nothing_back");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn the_viewers_pair_is_the_still_renderers_within_1_lsb() {
    let _t = timed("the_viewers_pair_is_the_still_renderers_within_1_lsb");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn a_changed_tune_or_gain_redraws_and_raw_lenses_shows_the_circles() {
    let _t = timed("a_changed_tune_or_gain_redraws_and_raw_lenses_shows_the_circles");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn the_overview_draws_the_stitched_equirect_at_160_px_or_more() {
    let _t = timed("the_overview_draws_the_stitched_equirect_at_160_px_or_more");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn each_lock_refusal_says_why_and_shows_the_lenses() {
    let _t = timed("each_lock_refusal_says_why_and_shows_the_lenses");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn a_last_files_lock_events_dont_land_on_the_next_file() {
    let _t = timed("a_last_files_lock_events_dont_land_on_the_next_file");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn a_short_lens_is_said_once() {
    let _t = timed("a_short_lens_is_said_once");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn a_slots_refusal_says_so_and_never_draws_a_pair_apart() {
    let _t = timed("a_slots_refusal_says_so_and_never_draws_a_pair_apart");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn the_lock_notices_fit_a_960_by_600_window() {
    let _t = timed("the_lock_notices_fit_a_960_by_600_window");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (d)"]
fn the_viewer_matches_the_still_renderer_on_the_stitch_fixture() {
    let _t = timed("the_viewer_matches_the_still_renderer_on_the_stitch_fixture");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (d)"]
fn the_viewer_follows_the_auto_gains_frame_by_frame() {
    let _t = timed("the_viewer_follows_the_auto_gains_frame_by_frame");
    todo!()
}

#[test]
#[ignore = "tier2: rung 5 on the hardware adapter; M3.10 unit (d)"]
fn rung5_on_the_hardware_adapter() {
    todo!()
}
