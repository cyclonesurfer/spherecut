//! Stitch profiles at the store's level (M3 plan 17): section 17's tests
//! 1, 2, 3, 5 and 6 (save then load is identity; another serial's stitch
//! profile isn't offered; editing a stitch profile leaves a project
//! unchanged; a corrupt one is listed with its error, never applied; an
//! atomic write under a full-disk fake leaves no file), and the store's
//! own rules: its place under a config home, the geometry kept only when
//! fitted or the user's, the edits that apply a stitch profile as one
//! undo step, another calibration's warning, another camera's refusal,
//! the camera's folder and a stitch profile's name, the per-camera
//! default, and every call's `may_block`. Section 17's test 4, a project
//! whose stitch profile was deleted rendering the same, is render's
//! (tests/project.rs).
//!
//! The suite's source is a `DualFisheye` built by hand, with camera
//! strings of its own and never Pat's, and the suite writes no camera
//! file. M3.16 unit (a) builds it.
//!
//! Budget (4.1 rule 5, 19.6): its 0.7 s share of 19.6's "exposure and
//! profiles ≤ 3 s each", not camera's 1 s, which camera's other suites
//! keep. The share is unmeasured: the unit measures it and reports what
//! it takes, and never meets it by cutting a check, a control or a
//! fixture. The property's 100,000-case run is apart, under
//! `cargo xtask props`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::OnceLock;
use std::time::Instant;

/// The suite's share, in seconds, of M3 plan 19.6's profiles row: printed
/// against, never enforced.
const BUDGET_S: f64 = 0.7;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the suite has run, against the suite's share. The tests run
/// side by side, so the last line printed is the suite's time.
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
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s share of profiles' 3 s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn save_then_load_is_identity() {
    let _time = timed("save_then_load_is_identity");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn the_store_is_the_config_homes_spherecut_stitch() {
    let _time = timed("the_store_is_the_config_homes_spherecut_stitch");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn any_profile_reads_back_from_its_bytes() {
    let _time = timed("any_profile_reads_back_from_its_bytes");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn another_serials_profile_isnt_offered() {
    let _time = timed("another_serials_profile_isnt_offered");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn editing_a_profile_leaves_a_project_unchanged() {
    let _time = timed("editing_a_profile_leaves_a_project_unchanged");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn a_corrupt_profile_is_listed_with_its_error_never_applied() {
    let _time = timed("a_corrupt_profile_is_listed_with_its_error_never_applied");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn an_atomic_write_under_a_full_disk_fake_leaves_no_file() {
    let _time = timed("an_atomic_write_under_a_full_disk_fake_leaves_no_file");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn a_profile_holds_a_geometry_only_when_fitted_or_the_users() {
    let _time = timed("a_profile_holds_a_geometry_only_when_fitted_or_the_users");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn a_tune_only_profile_applies_as_one_set_stitch_with_its_reference() {
    let _time = timed("a_tune_only_profile_applies_as_one_set_stitch_with_its_reference");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn a_profile_with_a_geometry_applies_as_one_set_source() {
    let _time = timed("a_profile_with_a_geometry_applies_as_one_set_source");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn another_calibrations_profile_applies_with_both_hashes() {
    let _time = timed("another_calibrations_profile_applies_with_both_hashes");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn another_cameras_profile_isnt_applied() {
    let _time = timed("another_cameras_profile_isnt_applied");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn the_camera_folder_is_named_one_to_one_and_stays_inside_the_root() {
    let _time = timed("the_camera_folder_is_named_one_to_one_and_stays_inside_the_root");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn a_profile_name_is_checked() {
    let _time = timed("a_profile_name_is_checked");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn the_default_is_marked_and_read_per_camera() {
    let _time = timed("the_default_is_marked_and_read_per_camera");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn every_profile_call_panics_on_the_ui_thread() {
    let _time = timed("every_profile_call_panics_on_the_ui_thread");
    todo!()
}
