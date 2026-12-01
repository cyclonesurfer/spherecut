//! `Stabilize`'s own checks (M4.7, design 3.4 and 6.1): the source's
//! rule and the five bounds, held to motion's `Settings::check` where
//! motion bounds the same setting. Pure: no file, no `Media` field (that
//! is schema 4's, after M3.11).

/// Each of the five fields at its edge passes, one ULP past fails, NaN
/// fails.
#[test]
#[ignore = "M4 unit 7A"]
fn stabilize_bounds_are_held_at_each_edge() {
    todo!()
}

/// `smoothing_s` and `max_correction_deg` agree with motion's
/// `Settings::check` at each edge and one ULP past; `heading_offset_deg`'s
/// ±180 lies inside motion's finite range (181° passes motion, fails core);
/// control: a core bound moved by 1e-9 disagrees.
#[test]
#[ignore = "M4 unit 7A"]
fn stabilize_bounds_are_motions() {
    todo!()
}

/// Lock on an equirect or EAC source is `Invalid`, Off on either passes;
/// control: Lock on a dual-fisheye pair passes.
#[test]
#[ignore = "M4 unit 7A"]
fn stabilize_is_refused_on_a_non_camera_source() {
    todo!()
}

/// Each `StabilizeMode` serialises as motion's `Mode` of the same name.
#[test]
#[ignore = "M4 unit 7A"]
fn stabilize_modes_are_named_as_motions() {
    todo!()
}
