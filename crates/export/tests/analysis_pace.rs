//! The exposure match's analysis stands aside once play starts while it
//! decodes, with no window (M3 plan 16 and 13.5; D56, D72):
//! `analysis_stands_aside_once_play_starts_mid_decode`, on the driver
//! the window's job and the agent's call (`export::analysis`), holding
//! each stand-aside a window can't reach: at the master's probe, between
//! the two lenses' opens, inside a target's frames and past half the
//! targets, under Rule A and Rule B. A job pressed while the viewer
//! already plays reaches only its first stand-aside (M3 plan amendment
//! 14's hand-on), so play starts here while the worker already decodes.
//!
//! A timing test, alone in its binary, so that no other test shares its
//! passes' time against the pace's `AT_MOST` (100 ms,
//! `crates/export/src/pace.rs`), as `crates/app/tests/estimate_pace.rs`
//! keeps its own; a failure counts only after it fails again run alone.
//!
//! M3.15 unit (a) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.15 unit (a)"]
fn analysis_stands_aside_once_play_starts_mid_decode() {
    todo!()
}
