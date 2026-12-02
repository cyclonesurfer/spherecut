//! The window never waits on a slow stitch profile directory (M3 plan
//! 13.5's M3.16 case): the whole app with the Stitch pane's Profile line
//! open over a stitch profile folder whose every job is held, the harness
//! thread marked so that any wait through `may_block` panics, and each
//! step within 250 ms, as in tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as tests/never_blocks_camera.rs, tests/never_blocks_refused.rs and
//! tests/never_blocks_seam.rs are: M3 plan amendment 14 hands M3.16 its
//! `never_blocks` case so, since a fourth window test in that binary
//! pushed M3.10's undo step past the 250 ms bound in 8 of 13 quiet runs.
//! M3.16 unit (b) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

#[test]
#[ignore = "M3.16 unit (b)"]
fn the_app_never_waits_on_a_slow_profile_directory() {
    todo!()
}
