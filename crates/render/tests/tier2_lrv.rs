//! The LRV against its master (M3 plan 15, 19.4's row, VERIFY-13).
//!
//! `lrv_matches_master` is a Tier 2c record on Pat's seven X5 pairs,
//! gated first on testkit's `tier2::require_samples_cpu` and reading the
//! samples through `SPHERECUT_SAMPLES`: each pair's median SSIM and σ over
//! 20 instants, each LRV frame matched to its master frame by pts through
//! `spherecut_media::lrv`'s maps, both decoded in software and stitched on
//! lavapipe at 1664 × 832, with its two controls on clip 9 (the halves
//! swapped, a one-frame offset) and P-TRK's LRV offset swept on every
//! pair. It is recorded and never gated, until a reviewed change sets its
//! gate at the lowest median less 3σ. Unit (d) runs it alone, one test at
//! a time, after the merges (`cargo test -p spherecut-render --test
//! tier2_lrv -- --ignored --exact lrv_matches_master --nocapture`, with
//! `SPHERECUT_SAMPLES` set), and odin runs it only through M3.17's full
//! hw-test. Once filled, its ignore reason is "tier2: Pat's X5 samples
//! (Tier 2c: SPHERECUT_SAMPLES and the CPU only)", as the CLI's Tier 2c
//! fit test words it, so that xtask's lists find it.
//!
//! Its three Tier 1 halves, `the_lrv_gate_is_the_lowest_median_less_three_sigma`,
//! `twenty_instants_a_pair_meet_their_master_frames_by_pts` and
//! `the_lrv_comparison_runs_on_a_synthetic_pair`, run in every
//! `cargo test` once filled, with no ignore.
//!
//! M3.14 unit (c) builds it; at this commit it holds only its tests'
//! names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.14 unit (c)"]
fn lrv_matches_master() {
    todo!()
}

#[test]
#[ignore = "M3.14 unit (c)"]
fn the_lrv_gate_is_the_lowest_median_less_three_sigma() {
    todo!()
}

#[test]
#[ignore = "M3.14 unit (c)"]
fn twenty_instants_a_pair_meet_their_master_frames_by_pts() {
    todo!()
}

#[test]
#[ignore = "M3.14 unit (c)"]
fn the_lrv_comparison_runs_on_a_synthetic_pair() {
    todo!()
}
