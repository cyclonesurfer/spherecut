//! Estimate distance's fit (M3 plan 13.4): the q of each 15° sector over
//! a few frames of one time's neighbourhood, the rig held whole (geometry
//! and tune, both lenses' rotations and centres), and their median. Each
//! frame pairs both lenses at one time, so a moving camera measures depth
//! as a still one does, and no frame is asked to be at rest.

use spherecut_sphere::rig::Rig;

use super::{FramePair, SECTORS};
use crate::RenderError;
use crate::seam::StripSpec;

/// The fewest sectors whose median a distance is taken from: with fewer,
/// [`sector_q`] refuses ([`DistanceError::TooFewSectors`]). The design's
/// number until it is measured. M3.13 unit (a) measures it on the 1.5 m
/// fixture and states its margin here.
pub const MIN_SECTORS: usize = 8;

/// What the fit reads.
#[derive(Debug)]
pub struct DistanceInput {
    /// The rig the strips are unwrapped under: the project's, as built.
    pub rig: Rig,
    /// The frames, by track, with [`FramePair::next`] unread.
    pub frames: Vec<FramePair>,
}

/// The distance the seam shows at one time.
#[derive(Debug, Clone, PartialEq)]
pub struct Distance {
    /// The sectors' median q in m⁻¹ (`judge::median_q`), not clamped: the
    /// caller clamps it to the tune's bounds (`validate`'s 0 to 3.34).
    pub q_per_m: f64,
    /// Each sector's q in m⁻¹, from φ = 0, NaN where no bin measured it.
    pub sectors: [f64; SECTORS],
    /// How many sectors measured one.
    pub measured: usize,
    /// How many frames were read.
    pub frames: usize,
    /// The strips' spec ([`crate::seam::tier_for`]'s tier).
    pub spec: StripSpec,
}

/// Why [`sector_q`] gave no distance.
#[derive(Debug, thiserror::Error)]
pub enum DistanceError {
    /// No frames were given.
    #[error("no frames to measure")]
    NoFrames,
    /// Fewer than [`MIN_SECTORS`] sectors measured a q.
    #[error(
        "only {measured} of the seam's {SECTORS} sectors measured a distance, and {need} are \
         needed"
    )]
    TooFewSectors { measured: usize, need: usize },
    /// `stopped` said to stop before a frame.
    #[error("stopped")]
    Stopped,
    /// The reference refused the frames' planes.
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// The per-sector q over `input`'s frames, on strips of the spec of
/// [`crate::seam::tier_for`]'s tier for `input.rig`, the rig held whole
/// and each sector's q free in the fit's bounds, asking `stopped` before
/// each frame; and their median over the sectors that measured one.
#[expect(unused_variables, reason = "M3.13 unit (a) writes the body")]
pub fn sector_q(
    input: &DistanceInput,
    stopped: &dyn Fn() -> bool,
) -> Result<Distance, DistanceError> {
    todo!("M3.13 unit (a)")
}
