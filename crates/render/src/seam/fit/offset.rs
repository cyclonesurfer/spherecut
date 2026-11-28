//! Whether one lens runs late (M3 plan 4.3's P-TRK, on pixels): a sweep
//! of whole frames between the tracks, and a regression of the seam's
//! rigid terms on the camera's turn for the part of a frame.

/// A sweep of the tracks' offset in whole frames: for each k from −2 to
/// 2, how well lens 0's frame n matches lens 1's frame n + k at the
/// seam.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sweep {
    /// Each k's margin over the best of the other offsets, k = −2 first:
    /// positive for the k that wins.
    pub margin: [f64; 5],
    /// Each margin's standard error over the windows.
    pub se: [f64; 5],
    /// How many windows of frames the sweep read.
    pub windows: usize,
}

/// The sweep over windows of frames: each of `scores` is one window's
/// score at each k, k = −2 first.
///
/// Unit (c) shapes the arguments.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn sweep(scores: &[[f64; 5]]) -> Sweep {
    todo!()
}

/// One frame's row of the regression: how fast the camera turned, and
/// the seam's rigid terms there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OffsetRow {
    /// Lens 0's turn to the next frame, in degrees (`fit::turn`).
    pub turn_deg: f64,
    /// The signature's a1, b1 and c0, in degrees.
    pub a1: f64,
    pub b1: f64,
    pub c0: f64,
}

/// How late lens 1 runs, in frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slope {
    /// The part of a frame: the slope of the rigid terms on the turn.
    pub frames: f64,
    /// Its standard error.
    pub se_frames: f64,
}

/// The offset between the lenses as a part of a frame: a lens late by
/// Δt under a turn ω shows a rigid relative rotation ωΔt, so the rigid
/// terms' slope on the turn is Δt in frames.
#[expect(unused_variables, reason = "M3.6 unit (c) writes the body")]
pub fn regress(rows: &[OffsetRow]) -> Slope {
    todo!()
}
