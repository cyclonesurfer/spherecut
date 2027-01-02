//! The viewer's paint callback (M1 plan section 7.3): the frame on
//! screen projected into a linear target of the viewer's physical size,
//! then encoded into egui's own render pass, one pixel per pixel. A
//! projection's time to record and its time on the GPU go to the
//! player's numbers (section 10), with the draws that projected and
//! those that only encoded.
//!
//! A camera's locked pair with a rig is stitched (M3 plan 13.2): both
//! lenses' slots, by track, projected through the rig's uniform, the
//! viewer's own projection and the overview's 360 thumbnail alike. A
//! source that isn't equirect, or has more than one video stream and
//! isn't stitched, is shown in the raw view instead: each stream's
//! picture flat, in a column of its own, as large as its aspect fits,
//! each in a target of its own size.
//!
//! The textures drawn into are the viewer's target, the overview's, the
//! raw view's columns' and egui's surface, which `paint` encodes into:
//! the slots are only sampled (D77).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use egui::epaint::ViewportInPixels;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};
use glam::{DQuat, DVec2};
use spherecut_playback::{Counter, PerfStats, SlotFrame, Stage};
use spherecut_render::caps::MediaCaps;
use spherecut_render::readback::Texels;
use spherecut_render::rig::RigUniform;
use spherecut_render::{
    DebugMode, Encoder, Filter, Gpu, GpuFrame, GpuTimers, LinearTarget, Projector, RenderError,
    SourceRef, ViewParams,
};
use spherecut_sphere::pixel;
use spherecut_sphere::rig::Rig;

/// What a projection drew (M3 plan 13.2): the slots and the frames in
/// them, by track, through a view, a filter and a debug mode, with the
/// revision of the rig a camera's pair is stitched by, so that a change
/// of the tune redraws. A source of one stream repeats its slot and its
/// frame in both places, with [`DebugMode::Off`] and a revision of 0
/// ([`DrawKey::one`]). A draw with the key of the last one, at the same
/// size, only encodes (section 7.3), so a 30 fps video on a 144 Hz
/// display projects 30 times a second. `prepare` compares keys itself,
/// so a UI pass that is never painted (egui discards some) can't lose a
/// redraw; and a projection counts as drawn only once `paint` ran after
/// it, since egui-wgpu records `prepare`'s commands before it acquires
/// the window's surface, and drops them when that fails.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawKey {
    pub slots: [usize; 2],
    pub frames: [SlotFrame; 2],
    pub view: ViewParams,
    pub filter: Filter,
    pub debug: DebugMode,
    pub rig_rev: u64,
    /// The revision of the media's caps drawn ([`crate::caps`]): 0 with
    /// none, and a new one for each change of them, so that an undone
    /// `set_caps` or a patch's job landing redraws a paused frame.
    pub caps_rev: u64,
    /// The player the frames came from: 0 for the window's one player,
    /// 1 and 2 for a sequence's players A and B (M5.5), whose slots and
    /// opens are counted apart, so that two players' frames of one slot,
    /// open and time are never taken for each other.
    pub source: u64,
}

impl DrawKey {
    /// The key of one stream's frame, held in slot `slot`, through `view`
    /// and `filter`: its slot and its frame in both places,
    /// [`DebugMode::Off`] and a rig revision of 0.
    pub fn one(slot: usize, frame: SlotFrame, view: ViewParams, filter: Filter) -> DrawKey {
        DrawKey {
            slots: [slot; 2],
            frames: [frame; 2],
            view,
            filter,
            debug: DebugMode::Off,
            rig_rev: 0,
            caps_rev: 0,
            source: 0,
        }
    }
}

/// What the viewer projects (M3 plan 13.2): one stream's frame, or a
/// camera's two lenses by track, as [`SourceRef::Rig`] takes them, with
/// the rig packed for the shader for those slots' own sizes.
#[derive(Debug, Clone)]
pub enum ViewerSource {
    One(Arc<GpuFrame>),
    Pair {
        lenses: [Arc<GpuFrame>; 2],
        rig: Box<RigUniform>,
        /// The media's caps, drawn in the rig's frame before the view
        /// (M3 plan 18.3); `None` draws none.
        caps: Option<Arc<MediaCaps>>,
    },
    /// One equirect frame with its media's caps, as
    /// [`SourceRef::EquirectCaps`] takes them (M3 plan 18.3).
    OneCaps {
        frame: Arc<GpuFrame>,
        caps: Arc<MediaCaps>,
    },
}

impl ViewerSource {
    /// The source as the projector takes it.
    fn source_ref(&self) -> SourceRef<'_> {
        match self {
            ViewerSource::One(frame) => SourceRef::Equirect(frame),
            ViewerSource::Pair { lenses, rig, caps } => SourceRef::Rig {
                lenses: [&lenses[0], &lenses[1]],
                rig,
                caps: caps.as_deref(),
            },
            ViewerSource::OneCaps { frame, caps } => SourceRef::EquirectCaps { slot: frame, caps },
        }
    }
}

/// The view the overview draws a stitched pair through: the rig's frame
/// as a 360 picture, front at its middle (M3 plan 13.2).
pub fn overview_view() -> ViewParams {
    ViewParams::equirect(DQuat::IDENTITY)
}

impl crate::app::AppState {
    /// The view the picture on screen was drawn by, in the rig's frame:
    /// the display's view turned by the stabiliser at the presented
    /// frame's time (`S⁻¹ q`, M4 design 1.4 and 5.1), or the display's
    /// view itself at Off. A pick that must land on the rig (a seam
    /// drag's point) maps the pointer through it; the viewer's own drag,
    /// keys and look-at targets stay in the display frame. `None` before
    /// a projected frame is shown.
    pub fn rig_view(&self) -> Option<ViewParams> {
        self.shown.as_ref().map(|k| k.view)
    }

    /// The display's orientation `q` in the rig's frame, as
    /// [`rig_view`](crate::app::AppState::rig_view) draws it: turned by
    /// the stabiliser at the shown frame's time (`S⁻¹ q`), or `q` itself
    /// at Off or before a frame is shown. The seam drag takes its press and its moves
    /// through it (M4 unit 9A), so that under Lock lens B is turned at the
    /// rig direction under the pointer, not the display's.
    pub fn rig_q(&self, q: DQuat) -> DQuat {
        match &self.shown {
            Some(k) => {
                let view = ViewParams {
                    orientation: q,
                    ..k.view
                };
                self.stab.turned_at(view, k.frames[0].time).orientation
            }
            None => q,
        }
    }
}

/// What a raw view's column drew: the slot and the frame in it, with a
/// filter.
#[derive(Debug, Clone, PartialEq)]
pub struct RawKey {
    pub slot: usize,
    pub frame: SlotFrame,
    pub filter: Filter,
}

/// One stream's picture in the raw view, in its column.
pub struct RawDraw {
    pub column: usize,
    /// Held as [`ViewerCallback::shown`]'s is.
    pub frame: Arc<GpuFrame>,
    pub key: RawKey,
}

impl std::fmt::Debug for RawDraw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawDraw")
            .field("column", &self.column)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// What a raw view column shows: its frame, where in the viewer, and how
/// large, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct RawShown {
    pub key: RawKey,
    pub origin: [u32; 2],
    pub size: (u32, u32),
}

/// A raw view column's target, where it sits in the viewer, and what it
/// holds.
struct RawTarget {
    target: LinearTarget,
    origin: [u32; 2],
    last: Option<RawKey>,
}

/// The overview's target and what it holds: an equirect frame drawn flat,
/// or a pair stitched, by the key the app gave it.
struct OverviewTarget {
    target: LinearTarget,
    last: Option<DrawKey>,
}

/// Where column `column` of `columns` puts a `picture` in a viewer of
/// `size` pixels: the columns split the width, and the picture is as
/// large as its aspect fits in its column, centred. The origin, and the
/// size, at least 1 × 1.
pub fn raw_place(
    size: (u32, u32),
    columns: usize,
    column: usize,
    picture: (u32, u32),
) -> ([u32; 2], (u32, u32)) {
    let n = columns.max(1) as u64;
    let c = (column as u64).min(n - 1);
    let (w, h) = (u64::from(size.0.max(1)), u64::from(size.1.max(1)));
    let x0 = w * c / n;
    let cw = (w * (c + 1) / n - x0).max(1);
    let (pw, ph) = (u64::from(picture.0.max(1)), u64::from(picture.1.max(1)));
    let (tw, th) = if pw * h <= ph * cw {
        ((pw * h / ph).clamp(1, cw), h)
    } else {
        (cw, (ph * cw / pw).clamp(1, h))
    };
    let int = |v: u64| u32::try_from(v).unwrap_or(u32::MAX);
    (
        [int(x0 + (cw - tw) / 2), int((h - th) / 2)],
        (int(tw), int(th)),
    )
}

/// The steps round a lens's axis that [`lens_circles`] takes: half a
/// degree each, so that on a slot of 3840² a chord strays under a
/// fortieth of a pixel from its circle, and on the raw view's smaller
/// pictures the line drawn through them stays close to its points.
const CIRCLE_STEPS: usize = 720;

/// Calibration block `block`'s two circles in the raw view (M3 plan
/// 13.2), in the pixels of its slot: the directions 90° and θ_max off
/// the +z axis of the lens's own frame, round that axis half a degree a
/// step, through the lens's own model. They are the lens's own angles, which
/// θ_max is, and not where the rig's parallax-corrected ray
/// (`Rig::texel`) puts a rig direction 90° off its axis, which at the
/// default q lies about 0.46° further out. A direction the model has no
/// image for is left out. The column that shows block `block` is its
/// track's, `rig.lenses[block].track`.
pub fn lens_circles(rig: &Rig, block: usize) -> [Vec<DVec2>; 2] {
    let lens = &rig.lenses[block];
    [std::f64::consts::FRAC_PI_2, lens.theta_max].map(|theta| {
        let (s, c) = theta.sin_cos();
        (0..CIRCLE_STEPS)
            .filter_map(|i| {
                let phi = std::f64::consts::TAU * i as f64 / CIRCLE_STEPS as f64;
                let (sp, cp) = phi.sin_cos();
                lens.model.project(glam::DVec3::new(s * cp, s * sp, c))
            })
            .collect()
    })
}

/// What the callbacks share, kept in egui-wgpu's `callback_resources`:
/// inserted once, on the UI thread, before the first frame.
pub struct ViewerResources {
    gpu: Gpu,
    projector: Projector,
    encoder: Encoder,
    /// The projection pass's GPU time, when the device has timestamps.
    timers: Option<GpuTimers>,
    target: Option<LinearTarget>,
    /// What the target holds, if a projection: `paint` encodes it.
    last: Option<DrawKey>,
    /// The raw view's targets, by column.
    raw: Vec<Option<RawTarget>>,
    /// The sphere overview's thumbnail (M2 plan section 10.5), and
    /// whether a pass with its last draw was painted.
    overview: Option<OverviewTarget>,
    overview_painted: AtomicBool,
    /// `paint` ran since `last` was recorded, so the projection was
    /// submitted with it. Set by `paint`, which has the resources only
    /// shared.
    painted: AtomicBool,
    /// Draws that projected, and draws that only encoded: for the tests.
    pub projected: u64,
    pub encoded_only: u64,
}

impl std::fmt::Debug for ViewerResources {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewerResources")
            .field("format", &self.encoder.format())
            .field("target", &self.target.as_ref().map(LinearTarget::extent))
            .field("last", &self.last)
            .field("raw", &self.raw_last())
            .field("painted", &self.painted)
            .field("projected", &self.projected)
            .field("encoded_only", &self.encoded_only)
            .finish_non_exhaustive()
    }
}

impl ViewerResources {
    /// Pipelines for egui's `target_format`, built now so the first frame
    /// doesn't wait for them: for each filter, the equirect projection's,
    /// with and without caps, the flat pass's, and a lens pair's in the
    /// seam views' three modes (M3 plan 13.3: off, weights and
    /// difference).
    pub fn new(gpu: &Gpu, target_format: wgpu::TextureFormat) -> ViewerResources {
        let projector = Projector::new(gpu);
        for filter in [Filter::Anisotropic, Filter::Isotropic] {
            projector.prepare(filter, DebugMode::Off);
            projector.prepare_caps(filter, DebugMode::Off);
            projector.prepare_flat(filter);
            for debug in [DebugMode::Off, DebugMode::Weights, DebugMode::SeamDiff] {
                projector.prepare_rig(filter, debug);
            }
        }
        ViewerResources {
            gpu: gpu.clone(),
            projector,
            encoder: Encoder::new(gpu, target_format),
            timers: GpuTimers::new(gpu, "projection"),
            target: None,
            last: None,
            raw: Vec::new(),
            overview: None,
            overview_painted: AtomicBool::new(false),
            painted: AtomicBool::new(false),
            projected: 0,
            encoded_only: 0,
        }
    }

    /// The overview's thumbnail as its target holds it (M3 plan 13.2's
    /// overview), read back with the resources' own device, for tests:
    /// `None` before one was drawn.
    /// The read waits for the GPU, so the viewer's draw never makes it.
    /// It reads the extent drawn, the target's top left, which may be
    /// smaller than its texture.
    #[doc(hidden)]
    pub fn read_overview(&self) -> Option<Result<Texels, RenderError>> {
        let t = self.overview.as_ref().filter(|t| t.last.is_some())?;
        Some(spherecut_render::readback::read_region(
            &self.gpu,
            t.target.texture(),
            0,
            t.target.extent(),
        ))
    }

    /// What the overview's thumbnail holds and its size, once painted.
    pub fn overview_last(&self) -> Option<(DrawKey, (u32, u32))> {
        let t = self.overview.as_ref()?;
        let key = t.last.clone()?;
        self.overview_painted
            .load(Ordering::Relaxed)
            .then(|| (key, t.target.extent()))
    }

    /// The linear target's size, for tests.
    pub fn target_extent(&self) -> Option<(u32, u32)> {
        self.target.as_ref().map(LinearTarget::extent)
    }

    /// What the target holds, once a pass with it was painted.
    pub fn last(&self) -> Option<&DrawKey> {
        self.last
            .as_ref()
            .filter(|_| self.painted.load(Ordering::Relaxed))
    }

    /// What each raw view column holds, by column.
    pub fn raw_last(&self) -> Vec<Option<RawShown>> {
        self.raw
            .iter()
            .map(|t| {
                let t = t.as_ref()?;
                Some(RawShown {
                    key: t.last.clone()?,
                    origin: t.origin,
                    size: t.target.extent(),
                })
            })
            .collect()
    }
}

/// One frame's draw of the viewer.
pub struct ViewerCallback {
    /// The viewer's rect in points, as `ui()` laid it out.
    pub rect: egui::Rect,
    /// What to show and the key to draw it with. Holding each frame
    /// keeps its slot from being reused until egui has submitted this
    /// frame and dropped the callback.
    pub shown: Option<(ViewerSource, DrawKey)>,
    /// The raw view's pictures, in `columns` columns; when there are
    /// any, `shown` isn't drawn.
    pub raw: Vec<RawDraw>,
    pub columns: usize,
    /// The player's numbers, which the draw adds to.
    pub perf: Option<Arc<PerfStats>>,
}

impl std::fmt::Debug for ViewerCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewerCallback")
            .field("rect", &self.rect)
            .field("shown", &self.shown.as_ref().map(|(_, k)| k))
            .field(
                "raw",
                &self
                    .raw
                    .iter()
                    .map(|d| (d.column, &d.key))
                    .collect::<Vec<_>>(),
            )
            .field("columns", &self.columns)
            .finish_non_exhaustive()
    }
}

/// The viewer's size in physical pixels, at least 1 × 1, by the rounding
/// egui-wgpu gives the callback.
pub fn physical(vp: &ViewportInPixels) -> (u32, u32) {
    let w = u32::try_from(vp.width_px).unwrap_or(0).max(1);
    let h = u32::try_from(vp.height_px).unwrap_or(0).max(1);
    (w, h)
}

/// The viewer's rect in `area`: rounded inward to whole physical pixels
/// and one pixel in from each side, so that its edges fall on pixel
/// boundaries at any scale and no line egui draws beside it (the tiles'
/// gap, a panel's separator) spills its antialiasing onto the picture.
/// At 1.25 points a pixel, the tiles' gap line otherwise blends into the
/// picture's last column.
pub fn pixel_rect(area: egui::Rect, ppp: f32) -> egui::Rect {
    let left = (area.left() * ppp).ceil() + 1.0;
    let top = (area.top() * ppp).ceil() + 1.0;
    let right = ((area.right() * ppp).floor() - 1.0).max(left);
    let bottom = ((area.bottom() * ppp).floor() - 1.0).max(top);
    egui::Rect::from_min_max(
        egui::pos2(left / ppp, top / ppp),
        egui::pos2(right / ppp, bottom / ppp),
    )
}

/// `rect`'s pixels, rounded as `prepare` rounds them: the window's size
/// in pixels is its content rect in points times `pixels_per_point`,
/// rounded, as egui-wgpu's screen descriptor has it.
pub fn viewport(rect: egui::Rect, ctx: &egui::Context) -> ViewportInPixels {
    let ppp = ctx.pixels_per_point();
    let screen = ctx.content_rect().size() * ppp;
    ViewportInPixels::from_points(
        &rect,
        ppp,
        [screen.x.round() as u32, screen.y.round() as u32],
    )
}

/// A pointer position in points → the lens point under it, with the
/// rounding `prepare` gets: into physical pixels by `ppp`, less the
/// viewport's rounded origin, over its pixel size.
pub fn lens_point(pos: egui::Pos2, vp: &ViewportInPixels, ppp: f32) -> DVec2 {
    let x = f64::from(pos.x) * f64::from(ppp) - f64::from(vp.left_px);
    let y = f64::from(pos.y) * f64::from(ppp) - f64::from(vp.top_px);
    pixel::to_lens(physical(vp), x, y)
}

/// [`lens_point`] through `view`'s output frame, as the renderer maps
/// it (amendment 2 item 29): the frame's edges are ±1 across.
pub fn frame_point(
    pos: egui::Pos2,
    vp: &ViewportInPixels,
    ppp: f32,
    view: &spherecut_render::ViewParams,
) -> DVec2 {
    let x = f64::from(pos.x) * f64::from(ppp) - f64::from(vp.left_px);
    let y = f64::from(pos.y) * f64::from(ppp) - f64::from(vp.top_px);
    view.lens_point(physical(vp), x, y)
}

impl CallbackTrait for ViewerCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        sd: &ScreenDescriptor,
        enc: &mut wgpu::CommandEncoder,
        res: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let start = Instant::now();
        let Some(r) = res.get_mut::<ViewerResources>() else {
            return Vec::new();
        };
        // egui-wgpu acquires the surface after the callbacks' prepare:
        // from here to the present, no other thread submits (D41).
        r.gpu.submit_gate().close();
        // The rounding paint gets, from the surface's real size.
        let vp = ViewportInPixels::from_points(&self.rect, sd.pixels_per_point, sd.size_in_pixels);
        let size = physical(&vp);
        if !self.raw.is_empty() {
            self.prepare_raw(r, enc, size, start);
            return Vec::new();
        }
        r.raw.clear();
        let mut resized = false;
        match &mut r.target {
            Some(t) if t.extent() == size => {}
            Some(t) => {
                if let Err(e) = t.resize_unchecked(&r.gpu, size) {
                    tracing::warn!(error = %e, ?size, "the viewer's target can't be resized");
                    r.last = None;
                    return Vec::new();
                }
                resized = true;
            }
            None => match LinearTarget::new_unchecked(&r.gpu, size) {
                Ok(t) => {
                    r.target = Some(t);
                    resized = true;
                }
                Err(e) => {
                    tracing::warn!(error = %e, ?size, "the viewer's target can't be made");
                    return Vec::new();
                }
            },
        }
        let Some((source, key)) = &self.shown else {
            r.last = None;
            return Vec::new();
        };
        if !resized && r.last.as_ref() == Some(key) && r.painted.load(Ordering::Relaxed) {
            r.encoded_only += 1;
            if let Some(perf) = &self.perf {
                perf.add(Counter::EncodedOnly, 1);
            }
            return Vec::new();
        }
        let Some(target) = &r.target else {
            return Vec::new();
        };
        // Both filters' pipelines were built with the resources. The
        // device's health is the upload thread's to check (D36).
        // A pair is drawn in the key's seam view, one stream in no debug
        // mode: what the projector's check refuses draws nothing, and the
        // app packs each pair's rig for the very slots it hands over.
        let debug = match source {
            ViewerSource::One(_) | ViewerSource::OneCaps { .. } => DebugMode::Off,
            ViewerSource::Pair { .. } => key.debug,
        };
        r.projector.record_unchecked(
            enc,
            source.source_ref(),
            &key.view,
            target,
            key.filter,
            debug,
            r.timers.as_mut(),
        );
        r.last = Some(key.clone());
        r.painted.store(false, Ordering::Relaxed);
        r.projected += 1;
        if let Some(perf) = &self.perf {
            perf.record_since(Stage::RenderCpu, start);
            perf.add(Counter::Projected, 1);
            // The latest span read back, a frame or two old: the device is
            // polled by the upload thread and by every submit.
            if let Some(ms) = r.timers.as_mut().and_then(GpuTimers::poll) {
                perf.record(Stage::RenderGpu, ms);
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        res: &CallbackResources,
    ) {
        let Some(r) = res.get::<ViewerResources>() else {
            return;
        };
        // The surface is acquired; egui's submit and the present follow.
        r.gpu.submit_gate().acquired();
        if !self.raw.is_empty() {
            paint_raw(r, &info, pass);
            r.painted.store(true, Ordering::Relaxed);
            return;
        }
        if self.shown.is_none() || r.last.is_none() {
            return;
        }
        let Some(target) = &r.target else {
            return;
        };
        let vp = info.viewport_in_pixels();
        let origin = [
            u32::try_from(vp.left_px).unwrap_or(0),
            u32::try_from(vp.top_px).unwrap_or(0),
        ];
        r.encoder.draw(pass, target, origin);
        r.painted.store(true, Ordering::Relaxed);
    }
}

impl ViewerCallback {
    /// The raw view's `prepare`: each column's target made or resized to
    /// its picture's place, and drawn flat when its frame changed or its
    /// last draw wasn't painted.
    fn prepare_raw(
        &self,
        r: &mut ViewerResources,
        enc: &mut wgpu::CommandEncoder,
        size: (u32, u32),
        start: Instant,
    ) {
        r.last = None;
        let columns = self.columns.max(1);
        r.raw.resize_with(columns, || None);
        r.raw.truncate(columns);
        let painted = r.painted.load(Ordering::Relaxed);
        let mut drawn = vec![false; columns];
        let mut recorded = false;
        for d in &self.raw {
            let Some(slot) = r.raw.get_mut(d.column) else {
                continue;
            };
            drawn[d.column] = true;
            let (origin, extent) = raw_place(size, columns, d.column, d.frame.shape().size);
            let t = match slot {
                Some(t) if t.target.extent() == extent => t,
                Some(t) => {
                    if let Err(e) = t.target.resize_unchecked(&r.gpu, extent) {
                        tracing::warn!(error = %e, ?extent, "a raw view target can't be resized");
                        *slot = None;
                        continue;
                    }
                    t.last = None;
                    t
                }
                None => match LinearTarget::new_unchecked(&r.gpu, extent) {
                    Ok(target) => slot.insert(RawTarget {
                        target,
                        origin,
                        last: None,
                    }),
                    Err(e) => {
                        tracing::warn!(error = %e, ?extent, "a raw view target can't be made");
                        continue;
                    }
                },
            };
            t.origin = origin;
            if painted && t.last.as_ref() == Some(&d.key) {
                continue;
            }
            r.projector.record_flat_unchecked(
                enc,
                &d.frame,
                &t.target,
                d.key.filter,
                r.timers.as_mut(),
            );
            t.last = Some(d.key.clone());
            recorded = true;
        }
        // A column with no picture this draw shows none.
        for (t, drawn) in r.raw.iter_mut().zip(drawn) {
            if !drawn && let Some(t) = t {
                t.last = None;
            }
        }
        if recorded {
            r.painted.store(false, Ordering::Relaxed);
            r.projected += 1;
        } else {
            r.encoded_only += 1;
        }
        if let Some(perf) = &self.perf {
            if recorded {
                perf.record_since(Stage::RenderCpu, start);
                perf.add(Counter::Projected, 1);
                if let Some(ms) = r.timers.as_mut().and_then(GpuTimers::poll) {
                    perf.record(Stage::RenderGpu, ms);
                }
            } else {
                perf.add(Counter::EncodedOnly, 1);
            }
        }
    }
}

/// The sphere overview's thumbnail: the frame on screen drawn flat by the
/// viewer's own projector (an equirect source is its own thumbnail), or a
/// stitched pair's two lenses projected as a 360 picture through
/// [`overview_view`] in no debug mode, whatever the seam view (M3 plan
/// 13.2), with the rig's uniform the viewer's draw takes; no second
/// decode. It draws only when its key or its size changes: a pair's key
/// holds both slots and frames, the filter and the rig's revision, so a
/// tune or a gain change redraws it.
pub struct OverviewCallback {
    pub rect: egui::Rect,
    /// Held as [`ViewerCallback::shown`]'s is.
    pub shown: Option<(ViewerSource, DrawKey)>,
}

impl std::fmt::Debug for OverviewCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OverviewCallback")
            .field("rect", &self.rect)
            .field("shown", &self.shown.as_ref().map(|(_, k)| k))
            .finish()
    }
}

impl CallbackTrait for OverviewCallback {
    fn prepare(
        &self,
        _device: &wgpu::Device,
        _queue: &wgpu::Queue,
        sd: &ScreenDescriptor,
        enc: &mut wgpu::CommandEncoder,
        res: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(r) = res.get_mut::<ViewerResources>() else {
            return Vec::new();
        };
        let Some((source, key)) = &self.shown else {
            if let Some(t) = &mut r.overview {
                t.last = None;
            }
            return Vec::new();
        };
        // The thumbnail's own size, past the window's edge too: a
        // stitched pair's is never under 160 px, and a pane narrower than
        // that clips it.
        let unclamped = [u32::MAX >> 1; 2];
        let vp = ViewportInPixels::from_points(&self.rect, sd.pixels_per_point, unclamped);
        let size = physical(&vp);
        let t = match &mut r.overview {
            Some(t) if t.target.extent() == size => t,
            Some(t) => {
                if let Err(e) = t.target.resize_unchecked(&r.gpu, size) {
                    tracing::warn!(error = %e, ?size, "the overview's target can't be resized");
                    r.overview = None;
                    return Vec::new();
                }
                t.last = None;
                t
            }
            None => match LinearTarget::new_unchecked(&r.gpu, size) {
                Ok(target) => r.overview.insert(OverviewTarget { target, last: None }),
                Err(e) => {
                    tracing::warn!(error = %e, ?size, "the overview's target can't be made");
                    return Vec::new();
                }
            },
        };
        if t.last.as_ref() == Some(key) && r.overview_painted.load(Ordering::Relaxed) {
            return Vec::new();
        }
        match source {
            ViewerSource::One(frame) => {
                r.projector
                    .record_flat_unchecked(enc, frame, &t.target, key.filter, None);
            }
            // A capped equirect is re-projected at the overview's view,
            // as a pair is, so that the thumbnail hides the tripod too.
            ViewerSource::Pair { .. } | ViewerSource::OneCaps { .. } => {
                r.projector.record_unchecked(
                    enc,
                    source.source_ref(),
                    &overview_view(),
                    &t.target,
                    key.filter,
                    DebugMode::Off,
                    None,
                )
            }
        }
        t.last = Some(key.clone());
        r.overview_painted.store(false, Ordering::Relaxed);
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        res: &CallbackResources,
    ) {
        let Some(r) = res.get::<ViewerResources>() else {
            return;
        };
        let Some(t) = &r.overview else {
            return;
        };
        if self.shown.is_none() || t.last.is_none() {
            return;
        }
        let vp = info.viewport_in_pixels();
        let origin = [
            u32::try_from(vp.left_px).unwrap_or(0),
            u32::try_from(vp.top_px).unwrap_or(0),
        ];
        r.encoder.draw(pass, &t.target, origin);
        r.overview_painted.store(true, Ordering::Relaxed);
    }
}

/// The raw view's `paint`: each column's target at its place, scissored
/// to it, since the encode pass blacks out the rest of the viewport.
fn paint_raw(
    r: &ViewerResources,
    info: &egui::PaintCallbackInfo,
    pass: &mut wgpu::RenderPass<'static>,
) {
    let vp = info.viewport_in_pixels();
    let clip = info.clip_rect_in_pixels();
    for t in r.raw.iter().flatten() {
        if t.last.is_none() {
            continue;
        }
        let (w, h) = t.target.extent();
        let int = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
        let x = vp.left_px.saturating_add(int(t.origin[0]));
        let y = vp.top_px.saturating_add(int(t.origin[1]));
        let x0 = x.max(clip.left_px).max(0);
        let y0 = y.max(clip.top_px).max(0);
        let x1 = x
            .saturating_add(int(w))
            .min(clip.left_px.saturating_add(clip.width_px));
        let y1 = y
            .saturating_add(int(h))
            .min(clip.top_px.saturating_add(clip.height_px));
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let px = |v: i32| u32::try_from(v).unwrap_or(0);
        pass.set_scissor_rect(px(x0), px(y0), px(x1 - x0), px(y1 - y0));
        r.encoder
            .draw(pass, &t.target, [px(x.max(0)), px(y.max(0))]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_raw_view_fits_each_picture_in_its_column() {
        // Two square lenses in a wide viewer: side by side, full height.
        assert_eq!(
            raw_place((1000, 400), 2, 0, (3840, 3840)),
            ([50, 0], (400, 400))
        );
        assert_eq!(
            raw_place((1000, 400), 2, 1, (3840, 3840)),
            ([550, 0], (400, 400))
        );
        // In a tall one: full column width, centred down.
        assert_eq!(
            raw_place((600, 900), 2, 1, (100, 100)),
            ([300, 300], (300, 300))
        );
        // One 2:1 picture in a 4:3 viewer: full width, letterboxed.
        assert_eq!(
            raw_place((800, 600), 1, 0, (2000, 1000)),
            ([0, 100], (800, 400))
        );
        // An odd width: the columns cover it, none wider than its share.
        let a = raw_place((1001, 1000), 2, 0, (1, 1));
        let b = raw_place((1001, 1000), 2, 1, (1, 1));
        assert_eq!((a, b), (([0, 250], (500, 500)), ([500, 249], (501, 501))));
        // Nothing smaller than a pixel, nothing out of range.
        assert_eq!(raw_place((0, 0), 0, 5, (0, 0)), ([0, 0], (1, 1)));
        let (o, s) = raw_place((7, 3), 3, 2, (1000, 1));
        assert!(o[0] + s.0 <= 7 && o[1] + s.1 <= 3, "{o:?} {s:?}");
    }

    /// Whether every point of `circles`, block `b`'s lens's circles in
    /// its slot's pixels, put back through that lens (`Rig::unproject`),
    /// lies at its circle's angle off the lens's axis in the rig's frame,
    /// 90° for the first and θ_max for the second, within 0.05°, and the
    /// middle of the line between each two in a row within a pixel of its
    /// circle, so that the painted line follows it.
    fn on_the_lens(rig: &Rig, b: usize, circles: &[Vec<DVec2>; 2]) -> Result<(), String> {
        let lens = &rig.lenses[b];
        let axis = lens.lens_from_rig.inverse() * glam::DVec3::Z;
        let off = |p: DVec2| {
            rig.unproject(b, p)
                .map(|d| d.angle_between(axis))
                .ok_or_else(|| format!("block {b}'s lens has no direction at {p}"))
        };
        let want = [std::f64::consts::FRAC_PI_2, lens.theta_max];
        for (c, points) in circles.iter().enumerate() {
            if points.len() < 3 {
                return Err(format!(
                    "circle {c} of block {b} has {} points",
                    points.len()
                ));
            }
            for p in points {
                let at = off(*p)?;
                if (at - want[c]).abs().to_degrees() > 0.05 {
                    return Err(format!(
                        "{p} of block {b}'s circle {c} lies {:.4}° off its axis, not {:.4}°",
                        at.to_degrees(),
                        want[c].to_degrees()
                    ));
                }
            }
            // A chord's middle, measured across the circle in pixels: its
            // angle's miss over the angle a pixel outward spans there.
            let centre = points.iter().sum::<DVec2>() / points.len() as f64;
            let ring = points.iter().zip(points.iter().cycle().skip(1));
            for (a, z) in ring {
                let mid = (*a + *z) / 2.0;
                let out = (mid - centre).normalize_or_zero();
                let pixel = (off(mid + out)? - off(mid)?).abs();
                let miss = (off(mid)? - want[c]).abs() / pixel;
                if miss.is_nan() || miss > 1.0 {
                    return Err(format!(
                        "the line from {a} to {z} of circle {c} strays {miss:.2} px from it"
                    ));
                }
            }
        }
        Ok(())
    }

    /// The raw view's circles (M3 plan 13.2) on a rig of synth's X5-like
    /// truth, built through the boundary as rung 3 builds one: every
    /// point of each lens's two circles lies 90° or θ_max off that lens's
    /// own axis, by its own model, within 0.05°. They are the lens's own
    /// angles, not `Rig::texel`'s parallax-corrected ray's. Control: block
    /// 1's circles given to block 0's check.
    #[test]
    fn the_raw_lens_circles_lie_at_90_degrees_and_theta_max() {
        use spherecut_synth::rung;
        use spherecut_testkit::control::must_fail;

        let truth = rung::camera();
        let rig = spherecut_boundary::sphere_rig(
            &truth.cal,
            &truth.planted,
            &spherecut_sphere::rig::Tune::default(),
            rung::FRONT_TRACK,
            rung::SIDES,
        )
        .unwrap();
        for b in 0..2 {
            on_the_lens(&rig, b, &lens_circles(&rig, b)).unwrap();
        }

        // Control.
        must_fail(
            "block 1's circles as block 0's",
            on_the_lens(&rig, 0, &lens_circles(&rig, 1)),
        );
    }
}
