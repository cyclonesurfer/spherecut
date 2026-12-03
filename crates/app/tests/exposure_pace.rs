//! The exposure analysis stands aside while the viewer plays (M3 plan
//! 13.5 and 16; D56, D72): `analysis_stands_aside_while_playing`, 13.5's
//! test, with an Auto analysis pending: 20 played steps decode no
//! analysis frame, the analysis then ends in one "Exposure match" step,
//! and Cancel while it waits ends it.
//!
//! A timing test, alone in its binary, so that no other kittest's
//! rendering shares its passes' time against the pace's `AT_MOST`
//! (100 ms, `crates/export/src/pace.rs`), as tests/estimate_pace.rs
//! keeps 13.4's; a failure counts only after it fails again run alone.
//!
//! M3.15 unit (b) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.15 unit (b)"]
fn analysis_stands_aside_while_playing() {
    todo!()
}
