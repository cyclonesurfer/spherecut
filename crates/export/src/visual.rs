//! A camera file's frames as the visual rotations Sync fits the IMU to
//! (M4.8, integration design 4.7; D108): each decoded frame rendered at
//! `S = I` into a small equirect's luma, through render's CPU
//! `reference` (or a GPU `StillRenderer` the caller passes), and
//! `motion::visual::rotation_between` on consecutive frames, the times on
//! the file's clock.
//!
//! It lives here, not in `agent::still`, because the app cannot reach
//! agent (ARCHITECTURE.md's crate map): export is reached by app, agent
//! and cli alike, and already decodes (media) and renders (render). M4.9's
//! Sync job calls it as the CLI's Tier 2c rerun does.

use spherecut_core::StopToken;
use spherecut_core::project::{Media, Range};
use spherecut_motion::{VisualError, VisualPair};

/// Why [`visual_pairs`] gave no pairs.
#[derive(Debug, thiserror::Error)]
pub enum VisualPairsError {
    /// The file couldn't be opened or a frame decoded.
    #[error("{0}")]
    Media(#[from] spherecut_media::MediaError),
    /// A frame couldn't be rendered.
    #[error("{0}")]
    Render(#[from] spherecut_render::RenderError),
    /// Two frames' rotation couldn't be measured.
    #[error("{0}")]
    Visual(#[from] VisualError),
    /// `stop` stopped it.
    #[error("cancelled")]
    Cancelled,
}

/// The visual pairs of `media`'s frames over `span` (clip time), each
/// frame rendered at `S = I` to a `size` equirect's luma (256×128 for
/// Sync), consecutive frames paired, their times on the file's clock.
/// Stops with [`VisualPairsError::Cancelled`] when `stop` does. Calls
/// `may_block`: it decodes and renders every frame of the span.
///
/// # Errors
///
/// [`VisualPairsError`]'s cases.
#[expect(unused_variables, reason = "M4 unit 8C writes the body")]
pub fn visual_pairs(
    media: &Media,
    span: Range,
    size: [u32; 2],
    stop: &StopToken,
) -> Result<Vec<VisualPair>, VisualPairsError> {
    todo!("M4 unit 8C")
}
