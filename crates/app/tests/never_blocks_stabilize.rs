//! The Stabilize pane's work never waits on the UI thread (M4.9,
//! integration design 5.1 and 6.3): the whole app over FFmpeg's backend,
//! the harness thread marked as tests/never_blocks_camera.rs marks it, in
//! a test binary of its own as that one is.

/// A camera clip set to Lock plays with its motion read and its
/// stabiliser made off the UI thread (the read gated), each step within
/// tests/never_blocks.rs's bound. Control: `read_trailer` on the UI
/// thread panics under the mark.
#[test]
#[ignore = "M4 unit 9A"]
fn the_app_never_waits_on_a_clips_motion() {
    todo!()
}
