//! The stabilisation's round trip through the renderer (M4.8, m4-plan
//! 7.4's rung 2, design 4.5): a turning rig's pictures, turned back by
//! their `S`, hold still. Tier 1 on lavapipe.

/// m4-plan 7.4's rung 2 on the GPU (design 4.5): motion's synth
/// trajectories, the smooth scene drawn at each frame's `C(t)` into a
/// 256×128 equirect, rendered through `ViewParams::equirect(I).turned(S)`
/// in Lock: every frame against frame 0 at ≥ 40 dB within ±60° latitude;
/// controls `S⁻¹` for `S`, and Off. The same through `fs_rig` with synth's
/// lens pair at each `C(t)`, and the equirect case at O = 90° yaw against
/// frame 0 at O, control `q · S⁻¹`.
#[test]
#[ignore = "M4 unit 8B"]
fn stabilized_lock_holds_frame_0_on_the_gpu() {
    todo!()
}
