//! The fit's engine (M3 plan 8.4): `seam::predict`, the frames at rest,
//! stages G, F and J, the decisiveness rule and the gain.

use super::timed;

/// `seam::predict::predict` gives the field the tests' own prediction
/// gives (`common::predict`, through synth's lens model), bin for bin,
/// for planted differences of each kind.
#[test]
#[ignore = "M3.6 unit (a)"]
fn predict_matches_the_tests_prediction() {
    let _time = timed("predict_matches_the_tests_prediction");
    todo!()
}

/// Stage F stepping on predicted fields ends where it ends unwrapping
/// the strips again at every step (`FitTest::unwrap_every_step`).
#[test]
#[ignore = "M3.6 unit (a)"]
fn stepping_on_predicted_fields_matches_a_fresh_unwrap() {
    let _time = timed("stepping_on_predicted_fields_matches_a_fresh_unwrap");
    todo!()
}

/// `fit::turn` on lens 0's strip against itself a frame later finds the
/// frames at rest of a rig that turns between rests, at 0.02°.
#[test]
#[ignore = "M3.6 unit (a)"]
fn lens_0s_own_strip_finds_the_frames_at_rest() {
    let _time = timed("lens_0s_own_strip_finds_the_frames_at_rest");
    todo!()
}

/// `fit::candidates` keeps the candidates that put block 0's lens
/// within 5° of −Z, the same under either binding and front track:
/// 2304 of the 4608 at Pat's angles.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_g_filters_block_0s_lens_to_minus_z() {
    let _time = timed("stage_g_filters_block_0s_lens_to_minus_z");
    todo!()
}

/// Stage G ranks the planted class first, and its twins with it.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_g_ranks_the_planted_class_first() {
    let _time = timed("stage_g_ranks_the_planted_class_first");
    todo!()
}

/// Stage F gives back a planted relative rotation, scale and relative
/// centre, each within its σ.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_f_recovers_rotation_scale_and_centre() {
    let _time = timed("stage_f_recovers_rotation_scale_and_centre");
    todo!()
}

/// Bins at an alias past the search, and bins of another scene (valid,
/// with information, at an NCC near 0), don't move the fit: the
/// prediction's own validity, the NCC gate and the Huber loss hold them
/// out (D65).
#[test]
#[ignore = "M3.6 unit (a)"]
fn bins_at_an_alias_or_of_another_scene_dont_move_the_fit() {
    let _time = timed("bins_at_an_alias_or_of_another_scene_dont_move_the_fit");
    todo!()
}

/// With the ground modelled, a plane under the tripod leaves the terms
/// alone; with the model off (`FitOptions::ground`), b1 carries the
/// ground's bias.
#[test]
#[ignore = "M3.6 unit (a)"]
fn the_ground_model_takes_the_grounds_bias() {
    let _time = timed("the_ground_model_takes_the_grounds_bias");
    todo!()
}

/// Where q is free in each sector, both tilts are reported undetermined
/// whatever σ says, and a fitted outcome keeps the best class's tilt.
#[test]
#[ignore = "M3.6 unit (a)"]
fn sector_q_leaves_both_tilts_undetermined() {
    let _time = timed("sector_q_leaves_both_tilts_undetermined");
    todo!()
}

/// σ is the larger of the spread over the sets and stage F's standard
/// error, and never under 0.05 px at 3840².
#[test]
#[ignore = "M3.6 unit (a)"]
fn sigma_is_the_larger_and_never_under_the_floor() {
    let _time = timed("sigma_is_the_larger_and_never_under_the_floor");
    todo!()
}

/// Stage J puts twins in one class, and a rotation no candidate
/// predicts comes out as `Extrinsics::Fitted`, never a settled class.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_j_classes_twins_and_falls_back_to_fitted() {
    let _time = timed("stage_j_classes_twins_and_falls_back_to_fitted");
    todo!()
}

/// A question settles only when conditions 1, 2 and 3 all hold: each
/// one failed alone leaves it open (`fit::rejudge`).
#[test]
#[ignore = "M3.6 unit (a)"]
fn the_decisiveness_rule_needs_each_condition() {
    let _time = timed("the_decisiveness_rule_needs_each_condition");
    todo!()
}

/// Condition 1 takes the clip's parallax allowance (`fit::allowance`):
/// 0.18° in the open, what one q a sector leaves at a wall's and its
/// clutter's stated depths, and 0 with none stated (the review's F019).
#[test]
#[ignore = "M3.6 unit (a)"]
fn condition_1_takes_the_clips_parallax_allowance() {
    let _time = timed("condition_1_takes_the_clips_parallax_allowance");
    todo!()
}

/// Stage J ranks the translation's two readings, as stored and the
/// camera centre, on a truth whose stored translation tells them apart
/// (the review's F021); the negated t is the control.
#[test]
#[ignore = "M3.6 unit (a)"]
fn stage_j_ranks_the_translation_readings() {
    let _time = timed("stage_j_ranks_the_translation_readings");
    todo!()
}

/// The log gain a bin reports holds at its minimum of 16 samples.
#[test]
#[ignore = "M3.6 unit (a)"]
fn the_log_gain_holds_at_its_sample_minimum() {
    let _time = timed("the_log_gain_holds_at_its_sample_minimum");
    todo!()
}
