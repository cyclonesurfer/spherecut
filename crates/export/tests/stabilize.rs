//! The export turned by the media's stabilisation (M4.8, design 4.2 and
//! 6.2): `S` at each held frame's clip time, never the output's, the
//! held pair's under a late lens, and an Off project's bytes as M3's.

/// M3.11's `moving_spec` at Lock: each output frame against frame 0 at
/// ≥ 40 dB on the rig's band; control: Off fails.
#[test]
#[ignore = "M4 unit 8C"]
fn a_locked_export_of_the_moving_twin_holds_still() {
    todo!()
}

/// A 60 fps export of the 29.97 fixture: repeated source frames get
/// identical `S`, bit for bit; control: `S` at `plan.source_time` differs.
#[test]
#[ignore = "M4 unit 8C"]
fn s_follows_the_shown_frame_not_the_output_time() {
    todo!()
}

/// The moving twin at Lock with the equirect output at O = 90° yaw: each
/// frame against frame 0 at the same O; control: `q · S⁻¹`.
#[test]
#[ignore = "M4 unit 8C"]
fn a_locked_export_under_an_orientation_holds_still() {
    todo!()
}

/// Under the fault `late[0] = 1`, `S` is `S(pair[0].time)` bit for bit;
/// control: `S(shown[0].time)` differs.
#[test]
#[ignore = "M4 unit 8C"]
fn a_late_frame_takes_the_held_pairs_s() {
    todo!()
}

/// M3.11's export fixture project, loaded from a schema 3 file and saved
/// as schema 4 at Off: both exports' bytes equal the SHA-256 pinned at
/// 8C's base; control: `S` forced to a 1e-4 rad yaw differs.
#[test]
#[ignore = "M4 unit 8C"]
fn an_off_project_exports_the_same_bytes_as_m3() {
    todo!()
}

/// Lock on a media whose file has no IMU exports as at Off with a
/// `not_stabilized` warning saying why.
#[test]
#[ignore = "M4 unit 8C"]
fn an_export_without_imu_warns_not_stabilized() {
    todo!()
}
