//! The window never waits on a slow exposure analysis (M3 plan 13.5's
//! M3.15 case): the whole app with the Stitch pane's Exposure line over
//! an analysis whose job is held, the harness thread marked so that any
//! wait through `may_block` panics, and each step within 250 ms, as in
//! tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as tests/never_blocks_camera.rs, tests/never_blocks_refused.rs,
//! tests/never_blocks_seam.rs and tests/never_blocks_profile.rs are:
//! M3 plan amendment 14 gave M3.16's case a binary of its own, since a
//! fourth window test in that binary pushed M3.10's undo step past the
//! 250 ms bound in 8 of 13 quiet runs, and this case is kept apart for
//! the same cause, at the cost of a binary's start (M3 plan amendment
//! 15's hand-on).
//!
//! M3.15 unit (b) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.15 unit (b)"]
fn the_app_never_waits_on_a_slow_exposure_analysis() {
    todo!()
}
