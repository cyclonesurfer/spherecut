//! `media::motion`, the join of camera's IMU reader and motion's maths
//! (M4.8, D108; design 1.1 to 1.3 and 6.2), on synth's camera files: the
//! master's clock, an LRV's and a lead-in's place on it, the caches, and
//! `imu_present`'s index-only read.

/// A synth `.insv`'s master frame n is at `E[i0 + n] + δ` on the IMU's
/// clock; control: pts in their place put every frame outside.
#[test]
#[ignore = "M4 unit 8A"]
fn the_clock_places_every_frame_on_the_imu() {
    todo!()
}

/// `clip_time` inverts `imu_time`, at frames, between them and past the
/// ends.
#[test]
#[ignore = "M4 unit 8A"]
fn clip_times_round_trip() {
    todo!()
}

/// Synth's 190-frame 59.94 master and its 95-frame LRV on a turning rig:
/// `at_clip` and `imu_time` equal bit for bit at every LRV frame's clip
/// time; control: the LRV's own-rate clock is off by 2× and `S` by over 1°.
#[test]
#[ignore = "M4 unit 8A"]
fn an_lrv_and_its_master_give_the_same_s_at_equal_clip_times() {
    todo!()
}

/// An edit list hiding 3 frames: clip time 0 is record 4's `i0 + 3`;
/// control: `i0 + 0` misplaces every frame by 3.
#[test]
#[ignore = "M4 unit 8A"]
fn a_lead_in_hidden_by_the_edit_list_is_not_frame_0() {
    todo!()
}

/// Two `cached` calls give one `Arc`; control: a rewritten file reads
/// again.
#[test]
#[ignore = "M4 unit 8A"]
fn motion_is_read_once_per_fingerprint() {
    todo!()
}

/// `read` panics on a thread marked as the UI's.
#[test]
#[ignore = "M4 unit 8A"]
fn reading_motion_may_block() {
    todo!()
}

/// A camera file whose record 3 is absent or empty is `NoImu`.
#[test]
#[ignore = "M4 unit 8A"]
fn an_insv_without_imu_is_no_imu() {
    todo!()
}

/// A field 2 no `ImuModel` names is `UnmeasuredModel`, naming it.
#[test]
#[ignore = "M4 unit 8A"]
fn an_unmeasured_model_is_refused_by_its_field_2() {
    todo!()
}

/// Record 3 replaced by unreadable bytes of the same length:
/// `imu_present` is `Ok`; control: `cached` refuses the same file.
#[test]
#[ignore = "M4 unit 8A"]
fn imu_present_reads_no_payload() {
    todo!()
}

/// `Stabilizer::at_clip`'s cost, printed; bound 50 µs in the debug
/// build.
#[test]
#[ignore = "M4 unit 8A"]
fn at_clip_costs_under_5_us() {
    todo!()
}
