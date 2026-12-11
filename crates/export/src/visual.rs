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

use std::sync::Arc;

use spherecut_core::project::{Media, Range, Source};
use spherecut_core::{StopToken, Time, may_block};
use spherecut_media::backend::{
    FfmpegBackend, MediaBackend, NextFrame, SeekMode, SeekOutcome, VideoDecode, VideoFrame,
    VideoRequest,
};
use spherecut_media::motion;
use spherecut_motion::{Equirect, VisualError, VisualPair, rotation_between};
use spherecut_render::reference::{self, LensPair, RigOptions};
use spherecut_render::{RenderError, ViewParams};
use spherecut_sphere::DQuat;
use spherecut_sphere::rig::Rig;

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
    /// The media's source isn't one it renders: a GoPro EAC pair, which
    /// a project renders from M3.18.
    #[error("{0}")]
    Source(String),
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
/// **The file's clock** is the one a stabilisation places frames on
/// before its `sync_offset_ms` (`media::motion::ClipClock::imu_time` at
/// offset 0): a camera's exposure stamps plus its model's δ_cam, where
/// the file has them, so that the offset Sync fits to these pairs is the
/// block's `sync_offset_ms`; else, and for a file with no motion M4 can
/// read, the frame's clip time. A Sync caller fitting `sync_offset_ms`
/// therefore centres its search on 0, not on δ_cam; one that wants
/// m4-plan 3.4's δ (the stamps' offset) takes δ_cam from each pair's
/// times and centres on δ_cam, as cli's `tier2_sync` does.
///
/// A dual-fisheye source is stitched by its own rig and gains at each
/// frame's time on render's CPU reference; an equirect one is drawn as
/// it is.
///
/// A pair whose rotation can't be measured for its picture (too few
/// usable pixels, no texture about an axis, or an alignment that
/// diverged) is left out, as Sync would leave it; every frame is still
/// paired with the next.
///
/// # Errors
///
/// [`VisualPairsError`]'s cases.
pub fn visual_pairs(
    media: &Media,
    span: Range,
    size: [u32; 2],
    stop: &StopToken,
) -> Result<Vec<VisualPair>, VisualPairsError> {
    may_block("rendering a clip's frames for its visual rotations");
    let file_time = match motion::cached(&media.path, &media.fingerprint, &media.video) {
        Ok(m) => Some(m),
        Err(e) => {
            tracing::info!(
                "{}: the visual pairs' times are clip times: {e}",
                media.path.display()
            );
            None
        }
    };
    let time_of = |t: Time| {
        let clip = t.to_secs_f64();
        file_time
            .as_ref()
            .map_or(clip, |m| m.clock.imu_time(clip, 0.0))
    };
    let size = (size[0], size[1]);
    let view = ViewParams::equirect(DQuat::IDENTITY);
    let mut frames = Frames::open(media, span, stop)?;
    let mut prev: Option<(f64, Equirect)> = None;
    let mut pairs = Vec::new();
    while let Some(shown) = frames.next(stop)? {
        let image = match (&shown, &frames.rig) {
            (Shown::One(f), _) => {
                reference::render(f.as_ref(), &view, size, &reference::Options::default())?
            }
            (Shown::Pair(p), Some((rig, gains))) => reference::render_rig_of(
                &LensPair::new([p[0].as_ref(), p[1].as_ref()])?,
                rig,
                gains.at(p[0].time),
                &view,
                size,
                &RigOptions::default(),
            )?,
            (Shown::Pair(_), None) => {
                return Err(RenderError::Invalid("a pair of frames with no rig".into()).into());
            }
        };
        if stop.is_stopped() {
            return Err(VisualPairsError::Cancelled);
        }
        // Rec. 601's luma of the encoded picture, as Sync's pairs were
        // measured (motion's tier2_visual).
        let luma: Vec<f32> = image
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| (0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]) as f32)
            .collect();
        let cur = Equirect::from_f32(size.0 as usize, size.1 as usize, &luma)?;
        let t = time_of(shown.time());
        if let Some((t0, a)) = &prev {
            match rotation_between(a, &cur) {
                Ok(r) => pairs.push(VisualPair {
                    t0: *t0,
                    t1: t,
                    phi: r.phi,
                }),
                Err(
                    e @ (VisualError::TooFewPixels { .. }
                    | VisualError::Untextured { .. }
                    | VisualError::Diverged { .. }),
                ) => tracing::info!("no visual rotation from {t0} s to {t} s: {e}"),
                Err(e) => return Err(e.into()),
            }
        }
        prev = Some((t, cur));
    }
    Ok(pairs)
}

/// One frame of the media: an equirect's, or a pair's two lenses at one
/// time, by their place in the source's tracks.
enum Shown {
    One(Arc<VideoFrame>),
    Pair([Arc<VideoFrame>; 2]),
}

impl Shown {
    fn time(&self) -> Time {
        match self {
            Shown::One(f) => f.time,
            Shown::Pair(p) => p[0].time,
        }
    }
}

/// The media's decoders over a span, and a pair's rig and gains.
struct Frames {
    decs: Vec<Box<dyn VideoDecode>>,
    rig: Option<(Rig, spherecut_core::project::Gains)>,
    /// Each decoder's next frame, already read.
    next: Vec<Option<Arc<VideoFrame>>>,
    end: Time,
    path: std::path::PathBuf,
}

impl Frames {
    fn open(media: &Media, span: Range, stop: &StopToken) -> Result<Frames, VisualPairsError> {
        let streams: Vec<u32> = match &media.source {
            Source::Equirect {} => vec![media.video.stream],
            Source::DualFisheye(d) => d.tracks.to_vec(),
            Source::EacPair(_) => {
                return Err(VisualPairsError::Source(format!(
                    "{} is a GoPro EAC pair, which a project renders from M3.18",
                    media.path.display()
                )));
            }
        };
        let backend = FfmpegBackend::new();
        let mut decs = Vec::new();
        let mut next = Vec::new();
        for &stream in &streams {
            let request = VideoRequest {
                stream: Some(stream as usize),
                ..VideoRequest::default()
            };
            let mut dec = backend.open_video(&media.path, &request)?;
            match dec.seek(span.start, SeekMode::Exact, stop)? {
                SeekOutcome::Frame { frame, .. } => next.push(Some(frame)),
                SeekOutcome::Stopped => return Err(VisualPairsError::Cancelled),
            }
            decs.push(dec);
        }
        let rig = match &media.source {
            Source::DualFisheye(d) => {
                let sides = [decs[0].info().size.0, decs[1].info().size.0];
                let rig = d.rig(sides).map_err(|e| {
                    RenderError::Invalid(format!(
                        "{}'s source makes no rig: {e}",
                        media.path.display()
                    ))
                })?;
                Some((rig, d.gains.clone()))
            }
            _ => None,
        };
        Ok(Frames {
            decs,
            rig,
            next,
            end: span.end,
            path: media.path.clone(),
        })
    }

    /// Decoder `k`'s next frame, the one read ahead first.
    fn pull(
        &mut self,
        k: usize,
        stop: &StopToken,
    ) -> Result<Option<Arc<VideoFrame>>, VisualPairsError> {
        if let Some(f) = self.next[k].take() {
            return Ok(Some(f));
        }
        match self.decs[k].next_frame(stop)? {
            NextFrame::Frame(f) => Ok(Some(f)),
            NextFrame::End => Ok(None),
            NextFrame::Stopped => Err(VisualPairsError::Cancelled),
        }
    }

    /// The next frame shown before the span's end: a pair's two lenses at
    /// one time, the earlier lens read on until the two meet.
    fn next(&mut self, stop: &StopToken) -> Result<Option<Shown>, VisualPairsError> {
        if stop.is_stopped() {
            return Err(VisualPairsError::Cancelled);
        }
        let end = self.end;
        let before_end = move |f: &Arc<VideoFrame>| f.time < end;
        if self.decs.len() == 1 {
            return Ok(self.pull(0, stop)?.filter(before_end).map(Shown::One));
        }
        let (Some(mut a), Some(mut b)) = (self.pull(0, stop)?, self.pull(1, stop)?) else {
            return Ok(None);
        };
        while a.time != b.time {
            if a.time < b.time {
                let Some(f) = self.pull(0, stop)? else {
                    return Ok(None);
                };
                a = f;
            } else {
                let Some(f) = self.pull(1, stop)? else {
                    return Ok(None);
                };
                b = f;
            }
        }
        if !before_end(&a) {
            return Ok(None);
        }
        Ok(Some(Shown::Pair([a, b])))
    }
}

impl std::fmt::Debug for Frames {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Frames").field("path", &self.path).finish()
    }
}
