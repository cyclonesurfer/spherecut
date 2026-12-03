//! The exposure match on Pat's X5 samples (M3 plan 16, 19.4 and 4.3's
//! P-GAIN): two Tier 2c tests, CPU tests gated first on
//! `testkit::tier2::require_samples_cpu` (`crates/testkit/src/lib.rs`),
//! which read the samples through `SPHERECUT_SAMPLES`:
//! `exposure_step_after_match`, the step across the seam before and
//! after the match, recorded on clip 9 and on take 17 if it comes, each
//! p95 with its σ over disjoint 1 s windows (16; 19.4's row); and
//! `p_gain_on_pats_takes`, P-GAIN's numbers on each take and the
//! exposure default they set (4.3). Their ignore reason, once filled, is
//! the Tier 2c words of `crates/cli/tests/tier2_fit.rs`, so that
//! `cargo xtask hw-test`'s list finds them.
//!
//! They are run one at a time and alone, after the slice's merges:
//! `cargo test -p spherecut-export --test tier2_exposure -- --ignored
//! --exact <name> --nocapture` with `SPHERECUT_SAMPLES` set; and on odin
//! through `cargo xtask hw-test --no-tier1 --only <name>`. Their Tier 1
//! halves, `the_step_gate_needs_two_windows` and
//! `p_gains_numbers_are_read_by_block_and_by_track`, run in every
//! `cargo test` once M3.15 unit (d) fills them.
//!
//! M3.15 unit (d) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.15 unit (d)"]
fn exposure_step_after_match() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (d)"]
fn p_gain_on_pats_takes() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (d)"]
fn the_step_gate_needs_two_windows() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (d)"]
fn p_gains_numbers_are_read_by_block_and_by_track() {
    todo!()
}
