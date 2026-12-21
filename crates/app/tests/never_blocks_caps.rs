//! The window never waits on a slow cap patch (M3 plan 18.3's "loaded as
//! a job", under 13.5's rule that file reads in app code run only in
//! jobs, so that `may_block` guards them): the whole app over a media
//! whose patch's read is held, the harness thread marked so that any wait
//! through `may_block` panics, and each step within 250 ms, as in
//! tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as the other tests/never_blocks_*.rs are, for the cause M3 plan
//! amendment 14 gives (a fourth window test in that binary pushed M3.10's
//! undo step past its 250 ms bound in 8 of 13 quiet runs), at the cost of
//! a binary's start.
//!
//! M3.20 unit (b) builds it; at this commit it holds only its test's
//! name.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.20 unit (b)"]
fn the_app_never_waits_on_a_slow_cap_patch() {
    todo!()
}
