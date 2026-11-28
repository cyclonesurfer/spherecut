//! The checks from outside the seam (M3 plan 8.6, 8.8 and 4.3's P-TRK):
//! the horizon rule, the thumbnail's registration, the image circle and
//! the lens offset.

use super::timed;

/// Of a stitch's four quarter turns, the horizon rule picks the one
/// with the horizon level and the sky up, and none where two pass.
#[test]
#[ignore = "M3.6 unit (c)"]
fn the_horizon_rule_picks_one_quarter_turn() {
    let _time = timed("the_horizon_rule_picks_one_quarter_turn");
    todo!()
}

/// `outside::register` finds a planted rotation between two equirects
/// of one scene within a degree.
#[test]
#[ignore = "M3.6 unit (c)"]
fn the_thumbnail_registers_within_a_degree() {
    let _time = timed("the_thumbnail_registers_within_a_degree");
    todo!()
}

/// `offset::sweep` finds the whole frames a lens was planted late by.
#[test]
#[ignore = "M3.6 unit (c)"]
fn the_offset_sweep_finds_the_planted_k() {
    let _time = timed("the_offset_sweep_finds_the_planted_k");
    todo!()
}

/// `offset::regress` reads a planted half frame from the rigid terms'
/// slope on the turn.
#[test]
#[ignore = "M3.6 unit (c)"]
fn the_offset_regression_reads_a_planted_half_frame() {
    let _time = timed("the_offset_regression_reads_a_planted_half_frame");
    todo!()
}

/// `outside::circle` finds a planted image circle's centre from the
/// black arcs in a frame's corners (3.2's U13).
#[test]
#[ignore = "M3.6 unit (d)"]
fn the_circle_fit_finds_a_planted_centre() {
    let _time = timed("the_circle_fit_finds_a_planted_centre");
    todo!()
}
