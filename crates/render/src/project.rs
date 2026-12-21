//! The projection pass (M1 plan section 4.3): a slot, seen through a
//! view, into a linear `Rgba16Float` target; and its flat twin, the GUI's
//! raw view of a source that isn't equirect. A lens pair's two slots are
//! stitched by the same pass's `fs_rig` (M3 plan 10.1 to 10.4), and
//! unwrapped about their seam by its strip pass.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use glam::{DMat3, DQuat, DVec2, DVec3};
use spherecut_sphere::equirect;
use spherecut_sphere::perspective::{Lens, Projection};

use crate::caps::MediaCaps;
use crate::error::RenderError;
use crate::frame::GpuFrame;
use crate::gpu::Gpu;
use crate::layouts;
use crate::reference::RigDebug;
use crate::rig::RigUniform;
use crate::seam::StripSpec;
use crate::timers::GpuTimers;

/// Where the virtual camera looks and through what lens. `orientation`
/// turns view space (+X right, +Y up, looking down −Z) into the world
/// ([`spherecut_sphere::orient`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewParams {
    pub orientation: DQuat,
    pub lens: Lens,
    /// What the target shows: the lens's picture, or the whole sphere.
    pub out: OutKind,
    /// Where the lens's frame is in the target; `None` is all of it.
    pub framing: Option<Framing>,
}

/// What a view draws into its target (M2 plan section 7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OutKind {
    /// The lens's picture, its frame `p.x = ±1` at the frame's sides.
    #[default]
    Lens,
    /// The whole sphere as equirect: pixel `(x, y)` of a `w × h` target
    /// is the direction at longitude `(x + ½)/w · 2π − π` and latitude
    /// `π/2 − (y + ½)/h · π`, turned by the orientation. The lens goes
    /// unused.
    Equirect,
}

/// The output frame inside a larger target (M2 plan section 7.1): the
/// reframer's viewer draws the output's frame as `rect` and the same
/// lens past its edges, multiplied by `dim`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Framing {
    /// Left, top, width and height in pixels.
    pub rect: [f64; 4],
    /// In linear light, what is past the frame is multiplied by this.
    pub dim: f64,
}

impl ViewParams {
    pub fn new(orientation: DQuat, lens: Lens) -> ViewParams {
        ViewParams {
            orientation,
            lens,
            out: OutKind::Lens,
            framing: None,
        }
    }

    /// The whole sphere as equirect, turned by `orientation`.
    pub fn equirect(orientation: DQuat) -> ViewParams {
        ViewParams {
            out: OutKind::Equirect,
            ..ViewParams::new(
                orientation,
                Lens::new(Projection::Rectilinear, 90f64.to_radians()),
            )
        }
    }

    /// This view with its frame at `framing` in the target.
    pub fn framed(self, framing: Framing) -> ViewParams {
        ViewParams {
            framing: Some(framing),
            ..self
        }
    }

    /// The view turned by a stabilisation `s` (display from rig, D109):
    /// the orientation the projection samples the rig with, `s⁻¹ · q`
    /// (normalised), never `q · s⁻¹`. A view `q` in the display frame then
    /// samples the rig at `s⁻¹ · q · v`, through the uniform's `rot` as
    /// any view does, so the WGSL is unchanged. Keys, look-at targets and
    /// an equirect output's orientation stay in the display frame.
    ///
    /// Off never calls this: `stabilizer_for` gives `None` for Off, so the
    /// view is M3's exactly (D101). `s = DQuat::IDENTITY` still returns
    /// `self` unchanged bit for bit, since normalising would rescale a `q`
    /// whose length is not exactly 1 and change its bits. Only `+I` is
    /// bit-identical: `-I`, the same rotation, goes through the formula
    /// and gives `-q` renormalised, the same view with other bits.
    pub fn turned(self, s: DQuat) -> ViewParams {
        if s == DQuat::IDENTITY {
            return self;
        }
        ViewParams {
            orientation: (s.inverse() * self.orientation).normalize(),
            ..self
        }
    }

    /// The frame's rectangle in a `size` target: `framing`'s, or the
    /// whole target.
    pub fn frame(&self, size: (u32, u32)) -> [f64; 4] {
        self.framing
            .map_or([0.0, 0.0, f64::from(size.0), f64::from(size.1)], |f| f.rect)
    }

    /// The lens point at `(x, y)` of a `size` target, in pixels from the
    /// top-left corner: [`spherecut_sphere::pixel::to_lens`] over the
    /// frame.
    pub fn lens_point(&self, size: (u32, u32), x: f64, y: f64) -> DVec2 {
        let [fx, fy, fw, fh] = self.frame(size);
        DVec2::new(
            2.0 * (x - fx) / fw - 1.0,
            (1.0 - 2.0 * (y - fy) / fh) * fh / fw,
        )
    }

    /// The world direction through `(x, y)` of a `size` target.
    pub fn dir(&self, size: (u32, u32), x: f64, y: f64) -> DVec3 {
        let d = match self.out {
            OutKind::Lens => self.lens.unproject(self.lens_point(size, x, y)),
            OutKind::Equirect => {
                equirect::to_dir(DVec2::new(x / f64::from(size.0), y / f64::from(size.1)))
            }
        };
        (self.orientation * d).normalize()
    }

    /// Where in a `size` target the world direction `d` is shown, the
    /// inverse of [`Self::dir`]; `None` where the lens can't show it.
    pub fn pixel_of(&self, size: (u32, u32), d: DVec3) -> Option<DVec2> {
        let v = self.orientation.inverse() * d;
        match self.out {
            OutKind::Lens => {
                let p = self.lens.project_morph(v)?;
                let [fx, fy, fw, fh] = self.frame(size);
                Some(DVec2::new(
                    fx + (p.x + 1.0) * fw / 2.0,
                    fy + (fh - p.y * fw) / 2.0,
                ))
            }
            OutKind::Equirect => {
                let uv = equirect::from_dir(v);
                Some(DVec2::new(
                    uv.x * f64::from(size.0),
                    uv.y * f64::from(size.1),
                ))
            }
        }
    }

    /// The angle from the lens's axis at `(x, y)`: 0 for equirect.
    pub fn theta(&self, size: (u32, u32), x: f64, y: f64) -> f64 {
        match self.out {
            OutKind::Lens => self.lens.theta(self.lens_point(size, x, y).length()),
            OutKind::Equirect => 0.0,
        }
    }

    /// What linear light at `(x, y)` is multiplied by: the framing's dim
    /// past the frame, else 1.
    pub fn dim_at(&self, x: f64, y: f64) -> f64 {
        match (self.out, self.framing) {
            (OutKind::Lens, Some(f)) => {
                let [fx, fy, fw, fh] = f.rect;
                let inside = (fx..=fx + fw).contains(&x) && (fy..=fy + fh).contains(&y);
                if inside { 1.0 } else { f.dim }
            }
            _ => 1.0,
        }
    }
}

/// How the projection samples the source's mips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Filter {
    /// Trilinear at the shader's own LOD: what `spherecut frame`, the
    /// goldens and the CPU reference use.
    #[default]
    Isotropic,
    /// `textureSampleGrad` with a 16× anisotropic sampler: sharper where a
    /// view squeezes the source one way, implementation-defined, the
    /// GUI's default.
    Anisotropic,
}

/// What the projection writes instead of the picture, for checks. Modes
/// 4 to 7 are a lens pair's alone ([`SourceKind::Rig`]): the reference
/// draws them as [`RigDebug`], which [`DebugMode::rig`] and
/// [`RigDebug::mode`] join to these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DebugMode {
    #[default]
    Off,
    /// `textureSample` with the hardware's derivatives: the goldens'
    /// negative control for the seam.
    ImplicitLod,
    /// Level 0 only: the negative control for minification.
    Level0,
    /// The LOD: red luma's and green chroma's as sampled, blue luma's
    /// before clamping. Read it back with [`crate::Depth::Linear`]. For a
    /// lens pair, the LOD of the lens that weighs more
    /// ([`crate::reference::rig_lod_map`]).
    LodHeatmap,
    /// Mode 4: calibration block 0's lens alone, wherever its mask covers,
    /// with no feather; black elsewhere. In the strip pass, the block
    /// whose strip is drawn, in linear light at unit gain.
    Lens0,
    /// Mode 5: block 1's lens alone, as [`DebugMode::Lens0`].
    Lens1,
    /// Mode 6: the weights the lenses blend by, block 0's in red and
    /// block 1's in blue. They are values, not light, each the nearest
    /// f16 with no dim and no OETF, as the reference codes them: read them
    /// back with [`crate::Depth::Linear`], since an 8- or 16-bit read
    /// passes them through the OETF.
    Weights,
    /// Mode 7: the seam difference, |g0·lin0 − g1·lin1| × 8 in linear
    /// light, the frame's gains applied, where both lenses cover; black
    /// elsewhere. Values as [`DebugMode::Weights`] are, unclamped (they
    /// pass 1): read them back with [`crate::Depth::Linear`].
    SeamDiff,
}

impl Filter {
    pub const ALL: [Filter; 2] = [Filter::Isotropic, Filter::Anisotropic];

    fn code(self) -> f64 {
        match self {
            Filter::Isotropic => 0.0,
            Filter::Anisotropic => 1.0,
        }
    }
}

impl DebugMode {
    /// The modes `fs_project` draws, an equirect frame's.
    pub const ALL: [DebugMode; 4] = [
        DebugMode::Off,
        DebugMode::ImplicitLod,
        DebugMode::Level0,
        DebugMode::LodHeatmap,
    ];

    /// The modes `fs_rig` draws, a lens pair's: [`DebugMode::ALL`] and
    /// modes 4 to 7.
    pub const RIG: [DebugMode; 8] = [
        DebugMode::Off,
        DebugMode::ImplicitLod,
        DebugMode::Level0,
        DebugMode::LodHeatmap,
        DebugMode::Lens0,
        DebugMode::Lens1,
        DebugMode::Weights,
        DebugMode::SeamDiff,
    ];

    fn code(self) -> f64 {
        match self {
            DebugMode::Off => 0.0,
            DebugMode::ImplicitLod => 1.0,
            DebugMode::Level0 => 2.0,
            DebugMode::LodHeatmap => 3.0,
            DebugMode::Lens0 => 4.0,
            DebugMode::Lens1 => 5.0,
            DebugMode::Weights => 6.0,
            DebugMode::SeamDiff => 7.0,
        }
    }

    /// This mode as the reference draws it for a lens pair: `Off` and
    /// modes 4 to 7 as [`RigDebug`]'s, and `None` for modes 1 to 3, which
    /// [`crate::reference::RigOptions`] carries otherwise (level 0 as its
    /// own flag) or not at all. The inverse of [`RigDebug::mode`].
    pub fn rig(self) -> Option<RigDebug> {
        match self {
            DebugMode::Off => Some(RigDebug::Off),
            DebugMode::Lens0 => Some(RigDebug::Lens0),
            DebugMode::Lens1 => Some(RigDebug::Lens1),
            DebugMode::Weights => Some(RigDebug::Weights),
            DebugMode::SeamDiff => Some(RigDebug::SeamDiff),
            DebugMode::ImplicitLod | DebugMode::Level0 | DebugMode::LodHeatmap => None,
        }
    }

    /// Whether the projection draws this mode for a source of `kind`:
    /// every mode for a lens pair, modes 0 to 3 for an equirect frame,
    /// capped or not.
    fn draws(self, kind: SourceKind) -> bool {
        match kind {
            SourceKind::Rig => true,
            SourceKind::Equirect | SourceKind::EquirectCaps => DebugMode::ALL.contains(&self),
        }
    }
}

/// The projection shader's fragment stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Pass {
    /// `fs_project`, or a lens pair's `fs_rig`: through the view's lens.
    Project,
    /// `fs_flat`: the picture as coded.
    Flat,
    /// `fs_rig_strip`: one lens of a pair unwrapped about the seam
    /// ([`StripSpec`]).
    Strip,
}

/// Which bind group layouts a fragment stage takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Groups {
    /// `[view, source, sampler]`: an equirect frame's.
    Equirect,
    /// `[view, source, sampler_caps]`: an equirect frame's with its
    /// media's caps.
    EquirectCaps,
    /// `[view_rig, source, sampler_caps, source]`: a lens pair's.
    Pair,
}

/// What a projection draws from: the pipeline it takes and the bind
/// groups it binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// One equirect frame's slot ([`SourceRef::Equirect`]).
    Equirect,
    /// A lens pair's two slots and its rig ([`SourceRef::Rig`]).
    Rig,
    /// One equirect frame's slot with its media's caps
    /// ([`SourceRef::EquirectCaps`]).
    EquirectCaps,
}

/// What [`Projector::record`] draws: one equirect frame's slot, or a lens
/// pair's two slots with the rig they are stitched by.
#[derive(Debug, Clone, Copy)]
pub enum SourceRef<'a> {
    Equirect(&'a GpuFrame),
    Rig {
        /// By track, as `reference::render_rig` takes the pictures.
        lenses: [&'a GpuFrame; 2],
        /// [`crate::rig::pack`]'s, whose `tracks` say which slot each
        /// calibration block reads, packed for these slots' own sizes
        /// ([`crate::rig::SlotGeom::of`]).
        rig: &'a RigUniform,
        /// The media's caps, drawn by `fs_rig`'s cap step in rig space;
        /// `None` draws none and binds the projector's caps-off group, as
        /// every pair did before M3.20 (M3 plan 18.3, 10.2).
        caps: Option<&'a MediaCaps>,
    },
    /// One equirect frame's slot with its media's caps, drawn by
    /// `fs_project_caps`, the twin entry point that keeps `fs_project`'s
    /// layout and goldens as they are (M3 plan 10.1, 18.3).
    EquirectCaps {
        /// The frame's slot, as [`SourceRef::Equirect`]'s.
        slot: &'a GpuFrame,
        /// The media's caps.
        caps: &'a MediaCaps,
    },
}

impl<'a> From<&'a GpuFrame> for SourceRef<'a> {
    fn from(slot: &'a GpuFrame) -> SourceRef<'a> {
        SourceRef::Equirect(slot)
    }
}

/// A generic parameter gets no deref coercion, and the viewer and the
/// player hold their shown slot in an `Arc`.
impl<'a> From<&'a Arc<GpuFrame>> for SourceRef<'a> {
    fn from(slot: &'a Arc<GpuFrame>) -> SourceRef<'a> {
        SourceRef::Equirect(slot)
    }
}

impl SourceRef<'_> {
    /// Which pipeline and bind groups this source draws with.
    pub fn kind(&self) -> SourceKind {
        match self {
            SourceRef::Equirect(_) => SourceKind::Equirect,
            SourceRef::Rig { .. } => SourceKind::Rig,
            SourceRef::EquirectCaps { .. } => SourceKind::EquirectCaps,
        }
    }

    /// A pair's slots by calibration block, from its rig's `tracks`;
    /// `None` unless they name tracks 0 and 1, one each.
    fn blocks(&self) -> Option<[&GpuFrame; 2]> {
        match self {
            SourceRef::Equirect(_) | SourceRef::EquirectCaps { .. } => None,
            SourceRef::Rig { lenses, rig, .. } => match rig.tracks {
                [0, 1] => Some([lenses[0], lenses[1]]),
                [1, 0] => Some([lenses[1], lenses[0]]),
                _ => None,
            },
        }
    }

    /// Refuses a source that `debug` has no form for, a pair whose rig
    /// doesn't read tracks 0 and 1, one each, and a pair whose rig was
    /// packed for a slot of another size than the one its block reads:
    /// `fs_rig` divides a texel by the packed size, so it would sample
    /// the wrong place (the M3.7 review's N1 and N3).
    fn check(&self, debug: DebugMode) -> Result<(), RenderError> {
        if !debug.draws(self.kind()) {
            return Err(RenderError::Invalid(format!(
                "debug mode {debug:?} draws a lens pair: an equirect frame has no such mode"
            )));
        }
        let SourceRef::Rig { rig, .. } = self else {
            return Ok(());
        };
        let Some(blocks) = self.blocks() else {
            return Err(RenderError::Invalid(format!(
                "the rig's blocks read tracks {:?}: a pair has tracks 0 and 1, one a block",
                rig.tracks
            )));
        };
        for (b, slot) in blocks.into_iter().enumerate() {
            let (w, h) = slot.shape().size;
            let [pw, ph, ..] = rig.lens[b].slot;
            if pw != w as f32 || ph != h as f32 {
                return Err(RenderError::Invalid(format!(
                    "block {b}'s lens was packed for a {pw}x{ph} slot, and track {}'s slot is \
                     {w}x{h}: rig::pack takes each slot's own size",
                    rig.tracks[b]
                )));
            }
        }
        Ok(())
    }
}

/// One pole's cap in the caps uniform (M3 plan 18.3, D76), as
/// `shaders/rig.wgsl`'s `Pole`; all zeros is the pole off.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PoleUniform {
    /// α_cap, the soft edge's width e, cos α_cap, and α_r = α_cap + the
    /// ring, in radians; α_r a fill's alone.
    pub cap: [f32; 4],
    /// cos r and sin r of the rotation r, clockwise as seen, and a fill's
    /// footprint in radians ([`crate::caps::FILL_FOOTPRINT_DEG`]); w 0.
    pub turn: [f32; 4],
    /// A patch's layer in the cap texture, its mip levels and its side in
    /// texels; w 0.
    pub shape: [f32; 4],
    /// x: 0 off, 1 fill, 2 patch; y to w 0.
    pub mode: [u32; 4],
}

/// The caps uniform `fs_rig` and `fs_project_caps` read at group 2,
/// binding 1 (`shaders/rig.wgsl`'s `Caps`): each pole's [`PoleUniform`],
/// the nadir's (−Y) first and the zenith's (+Y) second, as
/// [`crate::caps::pack`] writes them (M3 plan 18.3, D76). All zeros, the
/// default, is caps off, which the projector's own buffer holds.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CapsUniform {
    /// By pole, nadir first.
    pub pole: [PoleUniform; 2],
}

/// The projection shader's `View` uniform (`shaders/project.wgsl`; a naga
/// test checks every offset).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ViewUniform {
    pub rot0: [f32; 4],
    pub rot1: [f32; 4],
    pub rot2: [f32; 4],
    pub size: [f32; 2],
    pub k: [f32; 2],
    pub proj: [u32; 2],
    pub morph: f32,
    /// 0 the lens, 1 equirect ([`OutKind`]); 2 a seam strip, which the
    /// strip pass alone reads ([`ViewUniform::strip`]).
    pub out_kind: u32,
    /// The lens's frame in the target: left, top, width, height.
    pub frame: [f32; 4],
    pub dim: f32,
    pub _pad: [f32; 3],
}

impl ViewUniform {
    /// `view` drawn `size` pixels large.
    pub fn new(view: &ViewParams, size: (u32, u32)) -> ViewUniform {
        let m = DMat3::from_quat(view.orientation.normalize());
        let col = |c: glam::DVec3| [c.x as f32, c.y as f32, c.z as f32, 0.0];
        let lens = &view.lens;
        let morph = if lens.from == lens.to {
            0.0
        } else {
            lens.morph.clamp(0.0, 1.0)
        };
        ViewUniform {
            rot0: col(m.x_axis),
            rot1: col(m.y_axis),
            rot2: col(m.z_axis),
            size: [size.0 as f32, size.1 as f32],
            k: [k_of(lens, lens.from) as f32, k_of(lens, lens.to) as f32],
            proj: [proj_code(lens.from), proj_code(lens.to)],
            morph: morph as f32,
            out_kind: match view.out {
                OutKind::Lens => 0,
                OutKind::Equirect => 1,
            },
            frame: view.frame(size).map(|v| v as f32),
            dim: view.framing.map_or(1.0, |f| f.dim) as f32,
            _pad: [0.0; 3],
        }
    }

    /// The strip pass's view of `spec` (M3 plan amendment 5): its size,
    /// half its band in radians in `k`'s first, and `out_kind` 2, which
    /// `fs_rig_strip` alone reads; so pixel (i, j) looks along
    /// [`StripSpec::dir`] at (i + ½, j + ½) in the rig frame.
    pub fn strip(spec: &StripSpec) -> ViewUniform {
        let (w, h) = spec.size();
        ViewUniform {
            size: [w as f32, h as f32],
            k: [spec.half_band_deg.to_radians() as f32, 0.0],
            out_kind: 2,
            frame: [0.0, 0.0, w as f32, h as f32],
            dim: 1.0,
            ..ViewUniform::default()
        }
    }
}

/// The constant of `p`'s θ(ρ) at this lens's field of view, as the
/// shader's `theta_of` takes it.
fn k_of(lens: &Lens, p: Projection) -> f64 {
    let half = lens.half(p);
    match p {
        Projection::Rectilinear => half.tan(),
        Projection::Fisheye => half,
        Projection::Stereographic => (half / 2.0).tan(),
    }
}

fn proj_code(p: Projection) -> u32 {
    match p {
        Projection::Rectilinear => 0,
        Projection::Fisheye => 1,
        Projection::Stereographic => 2,
    }
}

/// The `Rgba16Float` texture a view is projected into, linear light,
/// with the uniforms and bind groups that go with it. Its texture is
/// reallocated only when a view outgrows it ([`LinearTarget::resize`]);
/// the projection draws its top-left `extent`.
#[derive(Debug)]
pub struct LinearTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    extent: (u32, u32),
    view_uniform: wgpu::Buffer,
    /// Group 0 of an equirect frame's draw: the view.
    view_group: wgpu::BindGroup,
    /// A lens pair's [`RigUniform`], written as the view uniform is.
    rig_uniform: wgpu::Buffer,
    /// Group 0 of a lens pair's draw: the view, and the rig at binding 1.
    rig_group: wgpu::BindGroup,
    pub(crate) place: wgpu::Buffer,
    pub(crate) encode_group: wgpu::BindGroup,
}

impl LinearTarget {
    pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

    /// A target `size` pixels large. `Invalid` for an empty size,
    /// `TooLarge` past the device's textures.
    pub fn new(gpu: &Gpu, size: (u32, u32)) -> Result<LinearTarget, RenderError> {
        gpu.check()?;
        Self::new_unchecked(gpu, size)
    }

    /// [`Self::new`] without checking the device first: for the GUI's
    /// viewer, as [`Projector::record_unchecked`].
    pub fn new_unchecked(gpu: &Gpu, size: (u32, u32)) -> Result<LinearTarget, RenderError> {
        if size.0 == 0 || size.1 == 0 {
            return Err(RenderError::Invalid(format!(
                "a {}x{} view has no pixels",
                size.0, size.1
            )));
        }
        gpu.check_size(size)?;
        let device = &gpu.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("linear target"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let view_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view uniform"),
            size: size_of::<ViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let view_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view"),
            layout: &layouts::view(device),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: view_uniform.as_entire_binding(),
            }],
        });
        let rig_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rig uniform"),
            size: size_of::<RigUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let rig_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("view and rig"),
            layout: &layouts::view_rig(device),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: view_uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: rig_uniform.as_entire_binding(),
                },
            ],
        });
        let place = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("place uniform"),
            size: size_of::<crate::encode::PlaceUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let encode_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("encode input"),
            layout: &layouts::encode_input(device),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: place.as_entire_binding(),
                },
            ],
        });
        Ok(LinearTarget {
            texture,
            view,
            extent: size,
            view_uniform,
            view_group,
            rig_uniform,
            rig_group,
            place,
            encode_group,
        })
    }

    /// Makes the drawn part `size`, reallocating only when the texture is
    /// smaller than that.
    pub fn resize(&mut self, gpu: &Gpu, size: (u32, u32)) -> Result<(), RenderError> {
        self.resize_with(gpu, size, LinearTarget::new)
    }

    /// [`Self::resize`] without checking the device first: for the GUI's
    /// viewer, as [`Projector::record_unchecked`].
    pub fn resize_unchecked(&mut self, gpu: &Gpu, size: (u32, u32)) -> Result<(), RenderError> {
        self.resize_with(gpu, size, LinearTarget::new_unchecked)
    }

    fn resize_with(
        &mut self,
        gpu: &Gpu,
        size: (u32, u32),
        make: fn(&Gpu, (u32, u32)) -> Result<LinearTarget, RenderError>,
    ) -> Result<(), RenderError> {
        let have = (self.texture.width(), self.texture.height());
        if size.0 == 0 || size.1 == 0 {
            return Err(RenderError::Invalid(format!(
                "a {}x{} view has no pixels",
                size.0, size.1
            )));
        }
        if size.0 > have.0 || size.1 > have.1 {
            *self = make(gpu, (size.0.max(have.0), size.1.max(have.1)))?;
        }
        self.extent = size;
        Ok(())
    }

    /// The part the projection draws, from the top left.
    pub fn extent(&self) -> (u32, u32) {
        self.extent
    }

    /// The whole texture, which may be larger than [`LinearTarget::extent`].
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    /// A view of the whole texture, for passes that read it.
    pub fn texture_view(&self) -> &wgpu::TextureView {
        &self.view
    }
}

/// The projection's samplers, by whether U wraps and whether they are
/// anisotropic: linear in every filter, V clamped, U repeated or
/// clamped. [`Projector::new`] and [`crate::caps::MediaCaps::new`] make
/// theirs from it, so that a media's caps groups sample as the
/// projector's own.
pub(crate) fn sampler_descriptor(wrap: bool, aniso: bool) -> wgpu::SamplerDescriptor<'static> {
    wgpu::SamplerDescriptor {
        label: Some("projection"),
        address_mode_u: if wrap {
            wgpu::AddressMode::Repeat
        } else {
            wgpu::AddressMode::ClampToEdge
        },
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: if aniso { 16 } else { 1 },
        ..Default::default()
    }
}

/// The projection's pipelines, one per [`Filter`], [`DebugMode`], pass
/// and [`SourceKind`], built when first used, and its samplers. One
/// serves every slot and target of a device.
#[derive(Debug)]
pub struct Projector {
    gpu: Gpu,
    module: wgpu::ShaderModule,
    view_layout: wgpu::BindGroupLayout,
    view_rig_layout: wgpu::BindGroupLayout,
    source_layout: wgpu::BindGroupLayout,
    sampler_layout: wgpu::BindGroupLayout,
    sampler_caps_layout: wgpu::BindGroupLayout,
    pipelines: Mutex<HashMap<(Filter, DebugMode, Pass, SourceKind), wgpu::RenderPipeline>>,
    /// Indexed by whether U wraps, then by whether it is anisotropic.
    samplers: [[wgpu::BindGroup; 2]; 2],
    /// A lens pair's group 2, indexed as `samplers`: each sampler with
    /// the caps off and a 1×1 transparent cap texture, for every source
    /// that brings no caps of its own (all of them until M3.20).
    caps_off: [[wgpu::BindGroup; 2]; 2],
}

impl Projector {
    pub fn new(gpu: &Gpu) -> Projector {
        let device = &gpu.device;
        let sampler_layout = layouts::sampler(device);
        let sampler_caps_layout = layouts::sampler_caps(device);
        let caps_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("caps off"),
            size: size_of::<CapsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(
            &caps_uniform,
            0,
            bytemuck::bytes_of(&CapsUniform::default()),
        );
        let cap = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("no cap"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            cap.as_image_copy(),
            &[0; 4],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: None,
            },
            cap.size(),
        );
        // The cap binding is a `texture_2d_array` (M3.20), and this is its
        // one transparent layer.
        let cap_view = cap.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = |wrap: bool, aniso: bool| {
            let s = device.create_sampler(&sampler_descriptor(wrap, aniso));
            // The cap's own, U clamped (layouts::sampler_caps' binding 3).
            let clamped = device.create_sampler(&sampler_descriptor(false, aniso));
            let plain = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("projection sampler"),
                layout: &sampler_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&s),
                }],
            });
            let caps_off = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("projection sampler, caps off"),
                layout: &sampler_caps_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Sampler(&s),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: caps_uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&cap_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&clamped),
                    },
                ],
            });
            (plain, caps_off)
        };
        let [[(s00, c00), (s01, c01)], [(s10, c10), (s11, c11)]] = [
            [sampler(false, false), sampler(false, true)],
            [sampler(true, false), sampler(true, true)],
        ];
        Projector {
            gpu: gpu.clone(),
            module: layouts::module(device, "project", layouts::PROJECT_WGSL),
            view_layout: layouts::view(device),
            view_rig_layout: layouts::view_rig(device),
            source_layout: layouts::source(device),
            sampler_layout,
            sampler_caps_layout,
            pipelines: Mutex::new(HashMap::new()),
            samplers: [[s00, s01], [s10, s11]],
            caps_off: [[c00, c01], [c10, c11]],
        }
    }

    /// Builds the pipeline for `filter` and `debug` now rather than at its
    /// first draw.
    pub fn prepare(&self, filter: Filter, debug: DebugMode) {
        self.pipeline(filter, debug, Pass::Project, SourceKind::Equirect);
    }

    /// Builds a capped equirect frame's pipeline, `fs_project_caps`'s,
    /// for `filter` and `debug`, one of [`DebugMode::ALL`], now: the first
    /// capped draw of a media otherwise builds it.
    pub fn prepare_caps(&self, filter: Filter, debug: DebugMode) {
        self.pipeline(filter, debug, Pass::Project, SourceKind::EquirectCaps);
    }

    /// Builds the flat pass's pipeline for `filter` now.
    pub fn prepare_flat(&self, filter: Filter) {
        self.pipeline(filter, DebugMode::Off, Pass::Flat, SourceKind::Equirect);
    }

    /// Builds a lens pair's pipeline, `fs_rig`'s, for `filter` and
    /// `debug`, one of [`DebugMode::RIG`], now.
    pub fn prepare_rig(&self, filter: Filter, debug: DebugMode) {
        self.pipeline(filter, debug, Pass::Project, SourceKind::Rig);
    }

    /// Builds the strip pass's pipelines for `filter` now, one for each
    /// lens ([`DebugMode::Lens0`] and [`DebugMode::Lens1`]).
    pub fn prepare_strip(&self, filter: Filter) {
        for debug in [DebugMode::Lens0, DebugMode::Lens1] {
            self.pipeline(filter, debug, Pass::Strip, SourceKind::Rig);
        }
    }

    /// The pipeline for `filter`, `debug`, `pass` and `kind`, built the
    /// first time it is asked for. It is built outside the map's lock, so
    /// threads preparing different pipelines build them side by side; two
    /// asking for one at once may both build it, and the first kept wins.
    fn pipeline(
        &self,
        filter: Filter,
        debug: DebugMode,
        pass: Pass,
        kind: SourceKind,
    ) -> wgpu::RenderPipeline {
        let key = (filter, debug, pass, kind);
        let map = || {
            self.pipelines
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        if let Some(made) = map().get(&key) {
            return made.clone();
        }
        let (label, entry, takes) = match (pass, kind) {
            (Pass::Project, SourceKind::Equirect) => ("project", "fs_project", Groups::Equirect),
            (Pass::Project, SourceKind::Rig) => ("rig", "fs_rig", Groups::Pair),
            (Pass::Project, SourceKind::EquirectCaps) => {
                ("project_caps", "fs_project_caps", Groups::EquirectCaps)
            }
            (Pass::Flat, _) => ("flat", "fs_flat", Groups::Equirect),
            (Pass::Strip, _) => ("strip", "fs_rig_strip", Groups::Pair),
        };
        // A lens pair's: the view with the rig, lens A's slot, the sampler
        // with the caps, and lens B's slot.
        let rig = [
            &self.view_rig_layout,
            &self.source_layout,
            &self.sampler_caps_layout,
            &self.source_layout,
        ];
        let equirect = [&self.view_layout, &self.source_layout, &self.sampler_layout];
        let equirect_caps = [
            &self.view_layout,
            &self.source_layout,
            &self.sampler_caps_layout,
        ];
        let groups: &[&wgpu::BindGroupLayout] = match takes {
            Groups::Equirect => &equirect,
            Groups::EquirectCaps => &equirect_caps,
            Groups::Pair => &rig,
        };
        let made = layouts::fullscreen_pipeline(
            &self.gpu.device,
            label,
            &self.module,
            entry,
            &[("FILTER", filter.code()), ("DEBUG_MODE", debug.code())],
            groups,
            LinearTarget::FORMAT,
        );
        map().entry(key).or_insert(made).clone()
    }

    /// Records `source` seen through `view` into `target`'s extent, timed
    /// by `timers` when given: an equirect frame's slot, or a lens pair
    /// stitched. The view uniform, and a pair's rig uniform, are written
    /// through the queue, so they take effect at the next submit: one
    /// projection per target per submission. `Device` when the device is
    /// lost ([`Gpu::check`]); `Invalid` for a mode the source has no form
    /// for (4 to 7 with an equirect frame), and for a pair whose rig
    /// doesn't read tracks 0 and 1, one each, or was packed for slots of
    /// other sizes than those bound.
    #[allow(clippy::too_many_arguments)]
    pub fn record<'s>(
        &self,
        enc: &mut wgpu::CommandEncoder,
        source: impl Into<SourceRef<'s>>,
        view: &ViewParams,
        target: &LinearTarget,
        filter: Filter,
        debug: DebugMode,
        timers: Option<&mut GpuTimers>,
    ) -> Result<(), RenderError> {
        self.gpu.check()?;
        let source = source.into();
        source.check(debug)?;
        self.record_unchecked(enc, source, view, target, filter, debug, timers);
        Ok(())
    }

    /// [`Self::record`] without checking the device first: for the GUI's
    /// viewer, which records on the UI thread inside egui's frame, where
    /// [`Gpu::check`]'s poll and locks have no place, and which leaves the
    /// device's health to the player's upload thread (a lost device, or
    /// an error no scope caught, comes back as its `GpuFailed`). What
    /// [`Self::record`] refuses it draws nothing for.
    #[allow(clippy::too_many_arguments)]
    pub fn record_unchecked<'s>(
        &self,
        enc: &mut wgpu::CommandEncoder,
        source: impl Into<SourceRef<'s>>,
        view: &ViewParams,
        target: &LinearTarget,
        filter: Filter,
        debug: DebugMode,
        timers: Option<&mut GpuTimers>,
    ) {
        let source = source.into();
        if source.check(debug).is_err() {
            return;
        }
        self.write_uniforms(source, &ViewUniform::new(view, target.extent), target);
        let pipeline = self.pipeline(filter, debug, Pass::Project, source.kind());
        self.draw(enc, source, target, &pipeline, filter, timers, None);
    }

    /// [`Self::record`] of `rows` of `target`'s extent alone, its other
    /// rows left as they were: a large view drawn in bands, a submission
    /// each, so that a window that shares the queue waits behind one band
    /// of it, not the whole (M2 plan item 22). The bands of one view draw
    /// what one [`Self::record`] would.
    #[allow(clippy::too_many_arguments)]
    pub fn record_rows<'s>(
        &self,
        enc: &mut wgpu::CommandEncoder,
        source: impl Into<SourceRef<'s>>,
        view: &ViewParams,
        target: &LinearTarget,
        filter: Filter,
        debug: DebugMode,
        rows: Range<u32>,
    ) -> Result<(), RenderError> {
        self.gpu.check()?;
        let source = source.into();
        source.check(debug)?;
        let (w, h) = target.extent;
        if rows.start >= rows.end || rows.end > h {
            return Err(RenderError::Invalid(format!(
                "rows {rows:?} of a {w}x{h} target"
            )));
        }
        self.write_uniforms(source, &ViewUniform::new(view, (w, h)), target);
        let pipeline = self.pipeline(filter, debug, Pass::Project, source.kind());
        self.draw(enc, source, target, &pipeline, filter, None, Some(rows));
        Ok(())
    }

    /// Records one lens of the pair `lenses` (by track) unwrapped about
    /// its seam into `target`, whose extent is `spec`'s size: the strip
    /// pass, its pixel (i, j) looking along [`StripSpec::dir`] at
    /// (i + ½, j + ½) in the rig frame, in linear light at unit gain,
    /// with no dim. `block` is [`DebugMode::Lens0`] or
    /// [`DebugMode::Lens1`], the calibration block whose strip is drawn.
    /// One strip per target per submission, as [`Self::record`].
    /// `Invalid` for another mode, a target of another extent, and a rig
    /// that doesn't read tracks 0 and 1, one each, or was packed for slots
    /// of other sizes than `lenses`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_strip(
        &self,
        enc: &mut wgpu::CommandEncoder,
        lenses: [&GpuFrame; 2],
        rig: &RigUniform,
        spec: &StripSpec,
        target: &LinearTarget,
        filter: Filter,
        block: DebugMode,
    ) -> Result<(), RenderError> {
        self.gpu.check()?;
        if !matches!(block, DebugMode::Lens0 | DebugMode::Lens1) {
            return Err(RenderError::Invalid(format!(
                "the strip pass draws one lens, Lens0 or Lens1, not {block:?}"
            )));
        }
        if target.extent != spec.size() {
            return Err(RenderError::Invalid(format!(
                "a {:?} strip in a {:?} target",
                spec.size(),
                target.extent
            )));
        }
        let source = SourceRef::Rig {
            lenses,
            rig,
            caps: None,
        };
        source.check(block)?;
        self.write_uniforms(source, &ViewUniform::strip(spec), target);
        let pipeline = self.pipeline(filter, block, Pass::Strip, SourceKind::Rig);
        self.draw(enc, source, target, &pipeline, filter, None, None);
        Ok(())
    }

    /// Records `slot`'s picture flat into `target`'s extent, scaled to
    /// fill it: the GUI's raw view, which keeps the picture's aspect by
    /// the extent it gives. Unchecked, as
    /// [`Self::record_unchecked`]; one draw per target per submission.
    pub fn record_flat_unchecked(
        &self,
        enc: &mut wgpu::CommandEncoder,
        slot: &GpuFrame,
        target: &LinearTarget,
        filter: Filter,
        timers: Option<&mut GpuTimers>,
    ) {
        let (w, h) = target.extent;
        let uniform = ViewUniform {
            size: [w as f32, h as f32],
            frame: [0.0, 0.0, w as f32, h as f32],
            dim: 1.0,
            ..ViewUniform::default()
        };
        self.gpu
            .queue
            .write_buffer(&target.view_uniform, 0, bytemuck::bytes_of(&uniform));
        let pipeline = self.pipeline(filter, DebugMode::Off, Pass::Flat, SourceKind::Equirect);
        // Clamped at the picture's edges: its sides don't meet.
        self.draw_groups(
            enc,
            target,
            &pipeline,
            [
                &target.view_group,
                &slot.bind_group,
                &self.samplers[0][usize::from(filter == Filter::Anisotropic)],
            ],
            None,
            timers,
            None,
        );
    }

    /// Writes `view`, and a pair's rig, into `target`'s uniforms.
    fn write_uniforms(&self, source: SourceRef<'_>, view: &ViewUniform, target: &LinearTarget) {
        let queue = &self.gpu.queue;
        queue.write_buffer(&target.view_uniform, 0, bytemuck::bytes_of(view));
        if let SourceRef::Rig { rig, .. } = source {
            queue.write_buffer(&target.rig_uniform, 0, bytemuck::bytes_of(rig));
        }
    }

    /// Draws `source` with `pipeline`. An equirect frame's slot is sampled
    /// with U wrapping as its placement says. A lens pair's slots are
    /// bound by calibration block, block 0's at group 1 and block 1's at
    /// group 3, and sampled with U clamped whatever their placement says:
    /// a lens's picture has no seam to wrap across, and a tap past its
    /// edge clamps, as the reference's does. A pair whose rig doesn't
    /// read tracks 0 and 1 draws nothing ([`SourceRef::check`]).
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        enc: &mut wgpu::CommandEncoder,
        source: SourceRef<'_>,
        target: &LinearTarget,
        pipeline: &wgpu::RenderPipeline,
        filter: Filter,
        timers: Option<&mut GpuTimers>,
        rows: Option<Range<u32>>,
    ) {
        let aniso = usize::from(filter == Filter::Anisotropic);
        match source {
            SourceRef::Equirect(slot) => {
                let wraps = slot.wraps.load(Ordering::Acquire);
                let sampler = &self.samplers[usize::from(wraps)][aniso];
                let groups = [&target.view_group, &slot.bind_group, sampler];
                self.draw_groups(enc, target, pipeline, groups, None, timers, rows);
            }
            SourceRef::Rig { caps, .. } => {
                let Some([a, b]) = source.blocks() else {
                    return;
                };
                // A lens's picture has no seam to wrap across.
                let caps_group = match caps {
                    None => &self.caps_off[0][aniso],
                    Some(caps) => &caps.groups[0][aniso],
                };
                let groups = [&target.rig_group, &a.bind_group, caps_group];
                self.draw_groups(
                    enc,
                    target,
                    pipeline,
                    groups,
                    Some(&b.bind_group),
                    timers,
                    rows,
                );
            }
            SourceRef::EquirectCaps { slot, caps } => {
                let wraps = slot.wraps.load(Ordering::Acquire);
                let groups = [
                    &target.view_group,
                    &slot.bind_group,
                    &caps.groups[usize::from(wraps)][aniso],
                ];
                self.draw_groups(enc, target, pipeline, groups, None, timers, rows);
            }
        }
    }

    /// One draw of `pipeline` into `target`'s extent, or `rows` of it,
    /// with `groups` at 0 to 2 and `last` at 3.
    #[allow(clippy::too_many_arguments)]
    fn draw_groups(
        &self,
        enc: &mut wgpu::CommandEncoder,
        target: &LinearTarget,
        pipeline: &wgpu::RenderPipeline,
        groups: [&wgpu::BindGroup; 3],
        last: Option<&wgpu::BindGroup>,
        timers: Option<&mut GpuTimers>,
        rows: Option<Range<u32>>,
    ) {
        let (w, h) = target.extent;
        let mut timers = timers;
        let span = timers.as_deref_mut().and_then(|t| t.begin(enc));
        {
            let mut pass = match &rows {
                None => layouts::fullscreen_pass(enc, "project", &target.view),
                Some(_) => layouts::fullscreen_pass_over(enc, "project rows", &target.view),
            };
            pass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
            if let Some(r) = &rows {
                pass.set_scissor_rect(0, r.start, w, r.end - r.start);
            }
            pass.set_pipeline(pipeline);
            for (i, group) in groups.into_iter().enumerate() {
                pass.set_bind_group(i as u32, group, &[]);
            }
            if let Some(group) = last {
                pass.set_bind_group(3, group, &[]);
            }
            pass.draw(0..3, 0..1);
        }
        if let (Some(t), Some(span)) = (timers, span) {
            t.end(enc, span);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frames_sides_are_the_lens_edges() {
        let v = ViewParams::new(DQuat::IDENTITY, Lens::new(Projection::Rectilinear, 1.0)).framed(
            Framing {
                rect: [30.0, 10.0, 90.0, 160.0],
                dim: 0.4,
            },
        );
        let size = (200, 180);
        assert_eq!(v.lens_point(size, 30.0, 90.0), DVec2::new(-1.0, 0.0));
        assert_eq!(
            v.lens_point(size, 120.0, 10.0),
            DVec2::new(1.0, 160.0 / 90.0)
        );
        assert_eq!(v.lens_point(size, 75.0, 90.0), DVec2::ZERO);
        // Past the frame the lens goes on, dimmed.
        assert_eq!(v.lens_point(size, 165.0, 90.0), DVec2::new(2.0, 0.0));
        assert_eq!((v.dim_at(75.0, 90.0), v.dim_at(150.0, 90.0)), (1.0, 0.4));
        // Unframed, the frame is the target.
        let plain = ViewParams { framing: None, ..v };
        assert_eq!(plain.frame(size), [0.0, 0.0, 200.0, 180.0]);
        assert_eq!(
            plain.lens_point(size, 13.0, 47.0),
            spherecut_sphere::pixel::to_lens(size, 13.0, 47.0)
        );
        assert_eq!(plain.dim_at(-5.0, 0.0), 1.0);
        // `pixel_of` undoes `dir`, framed or not.
        for view in [v, plain] {
            for (x, y) in [(31.0, 12.0), (75.0, 90.0), (160.0, 170.0)] {
                let back = view.pixel_of(size, view.dir(size, x, y)).unwrap();
                assert!(back.abs_diff_eq(DVec2::new(x, y), 1e-9), "{back}");
            }
        }
    }

    #[test]
    fn equirect_output_is_the_sphere_turned() {
        let size = (360, 180);
        let v = ViewParams::equirect(DQuat::IDENTITY);
        // The middle is forward, the left edge behind, the top the zenith.
        assert!(v.dir(size, 180.0, 90.0).abs_diff_eq(DVec3::NEG_Z, 1e-12));
        assert!(v.dir(size, 0.0, 90.0).abs_diff_eq(DVec3::Z, 1e-12));
        assert!(v.dir(size, 180.0, 0.0).abs_diff_eq(DVec3::Y, 1e-12));
        // Turned 90° right, the middle looks east (+X).
        let q = DQuat::from_rotation_y(-std::f64::consts::FRAC_PI_2);
        let east = ViewParams::equirect(q).dir(size, 180.0, 90.0);
        assert!(east.abs_diff_eq(DVec3::X, 1e-12), "{east}");
        assert_eq!(v.theta(size, 3.0, 4.0), 0.0);
        assert_eq!(
            v.framed(Framing {
                rect: [0.0; 4],
                dim: 0.0
            })
            .dim_at(1.0, 1.0),
            1.0
        );
        let u = ViewUniform::new(&v, size);
        assert_eq!(
            (u.out_kind, u.frame, u.dim),
            (1, [0.0, 0.0, 360.0, 180.0], 1.0)
        );
        let back = ViewParams::equirect(q).pixel_of(size, east).unwrap();
        assert!(back.abs_diff_eq(DVec2::new(180.0, 90.0), 1e-9), "{back}");
    }

    /// A grey equirect `w × h` picture whose code at each pixel is
    /// [`rig_grey`] of its centre's direction: a rig's picture for the
    /// CPU reference to sample.
    #[derive(Debug)]
    struct Grey {
        layout: spherecut_core::video::PixelLayout,
        size: (u32, u32),
        bytes: Vec<u8>,
        color: spherecut_core::video::ColorInfo,
    }

    impl spherecut_core::video::VideoPlanes for Grey {
        fn layout(&self) -> &spherecut_core::video::PixelLayout {
            &self.layout
        }

        fn size(&self) -> (u32, u32) {
            self.size
        }

        fn plane(&self, index: usize) -> Option<spherecut_core::video::PlaneData<'_>> {
            (index == 0).then_some(spherecut_core::video::PlaneData {
                bytes: &self.bytes,
                stride: self.size.0 as usize,
                width: self.size.0,
                height: self.size.1,
            })
        }

        fn color(&self) -> &spherecut_core::video::ColorInfo {
            &self.color
        }
    }

    /// The rig's picture by direction (rig frame): smooth, and unlike
    /// itself under any turn the test makes, a code in `[0, 1]`.
    fn rig_grey(d: DVec3) -> f64 {
        0.5 + 0.3 * d.x + 0.12 * d.y - 0.05 * d.z
    }

    fn grey(w: u32, h: u32) -> Grey {
        use spherecut_core::video::{
            Assumed, ChromaSiting, ColorCodes, ColorFamily, ColorInfo, Matrix, PixelLayout,
            PlaneDesc, Primaries, Range, SampleBytes, Transfer,
        };
        let bytes = (0..h)
            .flat_map(|j| (0..w).map(move |i| (i, j)))
            .map(|(i, j)| {
                let uv = DVec2::new(
                    (f64::from(i) + 0.5) / f64::from(w),
                    (f64::from(j) + 0.5) / f64::from(h),
                );
                (rig_grey(equirect::to_dir(uv)) * 255.0).round() as u8
            })
            .collect();
        Grey {
            layout: PixelLayout {
                name: "gray".into(),
                planes: vec![PlaneDesc {
                    components: 1,
                    bytes: SampleBytes::One,
                    log2_sub: (0, 0),
                }],
                family: ColorFamily::Gray,
                bit_depth: 8,
                msb_aligned: false,
            },
            size: (w, h),
            bytes,
            color: ColorInfo {
                codes: ColorCodes::UNSPECIFIED,
                range: Range::Full,
                matrix: Matrix::Bt709,
                transfer: Transfer::Sdr,
                primaries: Primaries::Bt709,
                siting: ChromaSiting::Left,
                assumed: Assumed::default(),
            },
        }
    }

    /// A view `q` (a 90° yaw) turned by `S` (a 30° roll) samples the rig at
    /// `S⁻¹ · q · v` on the CPU reference; controls: `s` for `s⁻¹`, and
    /// `q · S⁻¹` (design 6.2).
    #[test]
    fn turned_views_sample_the_rig_at_s_inverse() {
        use spherecut_testkit::control::{at_most, must_fail};

        let rig = grey(1024, 512);
        let size = (48, 48);
        let lens = Lens::new(Projection::Rectilinear, 70f64.to_radians());
        // Non-commuting: q's yaw is about +Y, S's roll about −Z, so
        // `q · S⁻¹` is the roll carried to a pitch, not `S⁻¹ · q`.
        let q = DQuat::from_rotation_y(-std::f64::consts::FRAC_PI_2);
        let s = DQuat::from_rotation_z(30f64.to_radians());
        let view = ViewParams::new(q, lens);
        let turned = view.turned(s);
        assert_eq!(
            (turned.lens, turned.out, turned.framing),
            (lens, OutKind::Lens, None)
        );
        let shown = crate::reference::render_level0(&rig, &turned, size).unwrap();
        // The worst pixel's distance from the rig's code at `r · v`, `v`
        // the pixel's view-space ray.
        let local = ViewParams::new(DQuat::IDENTITY, lens);
        let worst = |r: DQuat| {
            let mut worst = 0f64;
            for j in 0..size.1 {
                for i in 0..size.0 {
                    let c = spherecut_sphere::pixel::centre(i, j);
                    let v = local.dir(size, c.x, c.y);
                    worst = worst.max((shown.at(i, j)[0] - rig_grey(r * v)).abs());
                }
            }
            worst
        };
        // The bound: the source's 8-bit codes and a bilinear tap in
        // linear light of a smooth picture, at 0.35° a source texel.
        let bound = 4e-3;
        let held = worst(s.inverse() * q);
        assert_eq!(at_most(held, bound).passes(), Some(true), "{held}");
        let wrong_way = must_fail("s for s⁻¹", at_most(worst(s * q), bound));
        let wrong_order = must_fail("q · s⁻¹", at_most(worst(q * s.inverse()), bound));
        // Each differs by far more than the bound.
        assert!(wrong_way > 10.0 * bound, "{wrong_way}");
        assert!(wrong_order > 10.0 * bound, "{wrong_order}");
        println!("turned: worst {held:.2e}; s for s⁻¹ {wrong_way:.3}; q · s⁻¹ {wrong_order:.3}");
    }

    /// Off never turns a view, but `s = I` must leave it as it was, to the
    /// bit, even for a `q` whose length is not exactly 1, which
    /// normalising would change.
    #[test]
    fn turning_by_identity_leaves_the_view_bit_for_bit() {
        use spherecut_testkit::control::must_fail;

        let lens = Lens::new(Projection::Stereographic, 2.0);
        // A turn whose length is 1 to within an ulp or two, not exactly.
        let q = (1..=7).fold(DQuat::IDENTITY, |q, k| {
            q * DQuat::from_euler(glam::EulerRot::YXZ, 0.3 * f64::from(k), 0.17, -0.41)
        });
        assert_ne!(q.length_squared(), 1.0, "the test needs a q off length 1");
        for view in [
            ViewParams::new(q, lens),
            ViewParams::equirect(q),
            ViewParams::new(q, lens).framed(Framing {
                rect: [3.0, 4.0, 50.0, 60.0],
                dim: 0.3,
            }),
        ] {
            assert_eq!(view.turned(DQuat::IDENTITY), view);
        }
        // Control: the turn's formula with no exception for I changes
        // `q`'s bits.
        let formula = (DQuat::IDENTITY.inverse() * q).normalize();
        must_fail("normalising q", formula == q);
        // Any other turn is `s⁻¹ · q`, normalised.
        let s = DQuat::from_rotation_x(0.2);
        let t = ViewParams::new(q, lens).turned(s);
        assert_eq!(t.orientation, (s.inverse() * q).normalize());
    }
}
