//! Estimate distance's decode and fit timed on clip 8 at 8K30 (M3 plan
//! 13.4: "5 to 10 s in software at 8K30 on odin [C]"), recorded and not
//! gated: Tier 2, run by the orchestrator through `cargo xtask hw-test`,
//! never by a unit. M3.13 unit (d) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "tier2: M3.13 unit (d): needs the samples (tripod_seam)"]
fn estimate_distance_times_clip_8() {
    todo!()
}
