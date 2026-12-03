//! An agent's Auto exposure match (M3 plan 16; D58, D72): `set_stitch`
//! with `{"mode": "auto"}` and no track answers with a D58 job and
//! decodes nothing inside `edit`; `job` reports on the analysis, waits
//! for it or cancels it; it ends in one "Exposure match" step, or fails
//! `stale_basis` when the tune changed meanwhile; every refusal of the
//! Auto form comes before anything is recorded or saved; and the
//! server's end stops it in time.
//!
//! Its twelve tests: `an_auto_set_stitch_answers_with_a_job_and_decodes_nothing`,
//! `an_auto_analysis_ends_in_one_exposure_match_step`,
//! `a_tune_changed_meanwhile_fails_stale_basis`,
//! `a_cancelled_analysis_records_nothing`,
//! `spherecut_call_refuses_an_auto_set_stitch`,
//! `a_dry_run_auto_starts_nothing`,
//! `job_reports_an_analysis_without_a_check`,
//! `a_whole_or_partial_auto_is_wired_as_before`,
//! `the_input_closing_mid_analysis_ends_the_server_in_time_and_records_nothing`,
//! `a_full_queue_refuses_an_auto_edit_busy_and_saves_nothing`,
//! `an_auto_edit_is_refused_before_anything_is_saved` and
//! `the_summary_marks_a_stale_auto_track`.
//!
//! M3.15 unit (c) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[test]
#[ignore = "M3.15 unit (c)"]
fn an_auto_set_stitch_answers_with_a_job_and_decodes_nothing() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn an_auto_analysis_ends_in_one_exposure_match_step() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn a_tune_changed_meanwhile_fails_stale_basis() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn a_cancelled_analysis_records_nothing() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn spherecut_call_refuses_an_auto_set_stitch() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn a_dry_run_auto_starts_nothing() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn job_reports_an_analysis_without_a_check() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn a_whole_or_partial_auto_is_wired_as_before() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn the_input_closing_mid_analysis_ends_the_server_in_time_and_records_nothing() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn a_full_queue_refuses_an_auto_edit_busy_and_saves_nothing() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn an_auto_edit_is_refused_before_anything_is_saved() {
    todo!()
}

#[test]
#[ignore = "M3.15 unit (c)"]
fn the_summary_marks_a_stale_auto_track() {
    todo!()
}
