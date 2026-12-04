//! The window never waits with a camera's `.insv` beside its LRV, the
//! proxy found, played and toggled off and on (M3 plan 13.5's M3.14
//! case): the whole app over a backend that holds every open and decode,
//! the harness thread marked so that any wait through `may_block` panics,
//! with `read_trailer` called on that thread as its control, and each
//! step within 250 ms, as in tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as tests/never_blocks_camera.rs, tests/never_blocks_refused.rs,
//! tests/never_blocks_seam.rs, tests/never_blocks_profile.rs and
//! tests/never_blocks_exposure.rs are: M3 plan amendment 14 gave M3.16's
//! case a binary of its own, since a fourth window test in that binary
//! pushed M3.10's undo step past the 250 ms bound in 8 of 13 quiet runs,
//! and handed M3.14's case on the same way; it is kept apart for that
//! cause, at the cost of a binary's start.
//!
//! M3.14 unit (b) builds it; at this commit it holds only its test's
//! name.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.14 unit (b)"]
fn the_app_never_waits_with_an_insv_beside_its_lrv_and_the_proxy_toggled() {
    todo!()
}
