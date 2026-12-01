//! Fine-tuning the stitch (M3 plan 13.4 and 14; amendment 5): the
//! seam's reading, its words, its tier and its units, `SlotStrips`'
//! strips held to the CPU's, and `sector_q` on the 1.5 m fixture.
//! M3.13 unit (a) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

/// The fine-tune tests' budget in seconds: a placeholder, since no row of
/// M3 plan 19.6 gives M3.13 a share (amendment 12: "M3.13's share of the
/// row is gone"), so the suite's time is reported as growth of M3's
/// 137.5 s. It is printed against, never enforced. M3.13 unit (a) sets it
/// from three runs plus 20 %.
const BUDGET_S: f64 = 1.0;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and how
/// long the suite has run. The tests run side by side, so none of them
/// can time the rest: the last line printed is the suite's time.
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
        let suite = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the suite {suite:.3} s so far, of the fine-tune tests' {BUDGET_S} s \
             budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn the_reading_names_a_planted_roll() {
    let _t = timed("the_reading_names_a_planted_roll");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn slot_strips_match_the_cpu_strips() {
    let _t = timed("slot_strips_match_the_cpu_strips");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn the_tier_follows_the_sources_scale() {
    let _t = timed("the_tier_follows_the_sources_scale");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn misregistration_is_in_the_sources_pixels() {
    let _t = timed("misregistration_is_in_the_sources_pixels");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn the_step_is_in_ev_less_the_frames_gains() {
    let _t = timed("the_step_is_in_ev_less_the_frames_gains");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn each_term_has_its_hint_and_sign() {
    let _t = timed("each_term_has_its_hint_and_sign");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn a_reading_writes_nan_as_null() {
    let _t = timed("a_reading_writes_nan_as_null");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn sector_q_finds_a_wall_at_1_5_m() {
    let _t = timed("sector_q_finds_a_wall_at_1_5_m");
    todo!()
}

#[test]
#[ignore = "M3.13 unit (a)"]
fn sector_q_refuses_too_few_sectors() {
    let _t = timed("sector_q_refuses_too_few_sectors");
    todo!()
}
