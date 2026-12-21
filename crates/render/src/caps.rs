//! A media's nadir and zenith caps as the GPU and the CPU reference read
//! them (M3 plan 18.3, D76).
//!
//! A patch PNG is read through `image` as RGBA8 sRGB within
//! [`MAX_PATCH_BYTES`] and [`MAX_PATCH_SIDE`], checked against the
//! fingerprint it was set with in core's `media_status`'s words and
//! refused quoting none of its bytes, then held as premultiplied linear
//! f16 RGBA with its mip chain ([`load_patch`], [`Patch`]). [`pack`] puts
//! each pole's numbers into the caps uniform in radians, the nadir first.
//! A [`CapsSpec`] is the caps and their patches made ready on any thread;
//! a [`MediaCaps`] is the GPU's copy: its uniform buffer, its cap texture
//! (a `texture_2d_array` with a layer a patch) and its four group 2 bind
//! groups of `layouts::sampler_caps`, one per sampler variant (M3 plan
//! 10.2), made off the UI thread when the PNG loads and passed through
//! [`SourceRef`](crate::project::SourceRef). [`patch_png`] writes a PNG for
//! the tests of crates with no `image` of their own.
//!
//! The radial mapping is nadir-patcher's polar equidistant one
//! (Apache-2.0; M3 plan 20, and 4.1 rule 7's provenance list); the
//! orientation is ours, from sphere's `Face::Down` and `Face::Up`
//! (`crates/sphere/src/cube.rs`): at the nadir forward (−Z) at the PNG's
//! top and +X at its right, at the zenith forward at its bottom and +X at
//! its right, `rotation_deg` > 0 turning the patch clockwise as seen.
//!
//! M3.20 unit (a) builds it: until then every function is a `todo!()` but
//! [`Pole`]'s items and the getters.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use spherecut_core::project::{Cap, Caps, Fingerprint};

use crate::error::RenderError;
use crate::gpu::Gpu;
use crate::project::CapsUniform;

/// A pole: the nadir about −Y, the zenith about +Y.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pole {
    /// About −Y, the caps uniform's pole 0.
    Nadir,
    /// About +Y, the caps uniform's pole 1.
    Zenith,
}

impl Pole {
    /// Both poles, in the caps uniform's order.
    pub const ALL: [Pole; 2] = [Pole::Nadir, Pole::Zenith];

    /// "nadir" or "zenith", core's `Caps`' field names.
    pub fn name(self) -> &'static str {
        match self {
            Pole::Nadir => "nadir",
            Pole::Zenith => "zenith",
        }
    }

    /// This pole's cap in `caps`, if it has one.
    pub fn of(self, caps: &Caps) -> Option<&Cap> {
        match self {
            Pole::Nadir => caps.nadir.as_deref(),
            Pole::Zenith => caps.zenith.as_deref(),
        }
    }
}

/// A fill's footprint, the angle it samples the ring over, in degrees
/// (D76).
pub const FILL_FOOTPRINT_DEG: f64 = 2.0;
/// A patch PNG's largest file, refused before it is read.
pub const MAX_PATCH_BYTES: u64 = 16 << 20;
/// A patch's largest width or height, refused from the PNG's header
/// before its pixels are allocated.
pub const MAX_PATCH_SIDE: u32 = 4096;
/// The largest level the cap texture holds; larger levels of the chain
/// are dropped.
pub const MAX_DRAWN_SIDE: u32 = 2048;

/// One patch made ready: side × side texels at level 0 and every level of
/// its chain to 1 × 1, premultiplied linear RGBA in f16 bits (four `u16` a
/// texel, row-major from the top-left, as `readback`'s `f16_to_f32` reads
/// them). Made by [`load_patch`] alone.
pub struct Patch {
    /// The side of level 0, in texels.
    side: u32,
    /// Each level's texels, level 0 first.
    levels: Vec<Vec<u16>>,
}

impl std::fmt::Debug for Patch {
    /// The side and the number of levels, never a texel.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Patch")
            .field("side", &self.side)
            .field("levels", &self.levels.len())
            .finish_non_exhaustive()
    }
}

impl Patch {
    /// The side of level 0, in texels.
    pub fn side(&self) -> u32 {
        self.side
    }

    /// Each level's texels, level 0 first, in f16 bits.
    pub fn levels(&self) -> &[Vec<u16>] {
        &self.levels
    }
}

/// Why a patch PNG can't be drawn, in core's `media_status`'s words, never
/// quoting a byte of the file.
#[derive(Debug, thiserror::Error)]
pub enum PatchError {
    /// The file can't be opened or read; a missing file is this with
    /// `io::ErrorKind::NotFound`, which each surface turns into its media
    /// rule's missing code.
    #[error("it can't be read: {0}")]
    Unreadable(std::io::Error),
    /// The file is past [`MAX_PATCH_BYTES`].
    #[error("it is {bytes} bytes, more than a cap patch's 16 MiB")]
    TooLarge {
        /// The file's size.
        bytes: u64,
    },
    /// The file isn't the one its fingerprint was taken of.
    #[error("{why}")]
    NotTheFileSet {
        /// `media_status`'s own words: "its size is N bytes, not M" or
        /// "its first MiB is different".
        why: String,
    },
    /// The file isn't a whole PNG.
    #[error("it isn't a whole PNG")]
    NotPng,
    /// The PNG's header is past [`MAX_PATCH_SIDE`] a side.
    #[error("it is {width} × {height} pixels, more than a cap patch's 4096 a side")]
    TooManyPixels {
        /// The header's width.
        width: u32,
        /// The header's height.
        height: u32,
    },
}

/// Reads the PNG at `path`, which may be an opened file's `/proc` path.
/// It calls `blocking::may_block` first, so that a call on the window's
/// marked thread panics; opens it as a regular file through core's
/// `fs::open_regular`, which refuses a FIFO without blocking, and refuses
/// one past [`MAX_PATCH_BYTES`]; checks its size and first MiB against
/// `fingerprint` as core's `media_status` does; decodes it through `image`
/// as a PNG and nothing else, to RGBA8 sRGB, refusing one past
/// [`MAX_PATCH_SIDE`] from its header; linearises and premultiplies it,
/// rounded to f16, and builds its chain, each level the premultiplied box
/// mean of the one above, dropping the levels past [`MAX_DRAWN_SIDE`].
/// Never on the UI thread.
#[expect(unused_variables, reason = "M3.20 unit (a) writes the body")]
pub fn load_patch(path: &Path, fingerprint: &Fingerprint) -> Result<Patch, PatchError> {
    todo!("M3.20 unit (a)")
}

/// A loaded patch's place in the cap texture: its layer, its number of mip
/// levels and its side in texels, as [`pack`] writes them into the
/// uniform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PatchShape {
    /// Its layer in the cap texture.
    pub layer: u32,
    /// Its number of mip levels.
    pub levels: u32,
    /// The side of its level 0, in texels.
    pub side: u32,
}

/// Each pole's numbers in radians, by [`Pole::ALL`]'s order (pole 0 the
/// nadir, pole 1 the zenith): cap (α_cap, the edge e, cos α_cap, and for a
/// fill α_r = α_cap + `ring_deg`, clamped to [0°, 180°]), turn (cos r and
/// sin r of `rotation_deg`, a fill's footprint [`FILL_FOOTPRINT_DEG`], 0),
/// shape (a patch's layer, levels and side from `shapes`, by pole, as
/// f32) and mode (x: 0 off, 1 fill, 2 patch). A pole the caps don't hold
/// is all zeros, caps off. `Invalid` for a patch pole whose shape is
/// `None`. Reads no file.
#[expect(unused_variables, reason = "M3.20 unit (a) writes the body")]
pub fn pack(caps: &Caps, shapes: [Option<PatchShape>; 2]) -> Result<CapsUniform, RenderError> {
    todo!("M3.20 unit (a)")
}

/// The caps and their patches made ready for a GPU or the CPU reference,
/// on any thread: the uniform [`pack`] gave, the patches as the cap
/// texture's layers in order, the caps it was made of, and a key that
/// differs whenever the uniform or the layers do.
pub struct CapsSpec {
    /// [`pack`]'s uniform.
    uniform: CapsUniform,
    /// The patches, as the cap texture's layers in order.
    layers: Vec<Arc<Patch>>,
    /// The caps it was made of.
    made_of: Caps,
    /// Differs whenever the uniform or the layers do.
    key: u64,
}

impl std::fmt::Debug for CapsSpec {
    /// Each layer by [`Patch`]'s `Debug`: no texel.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CapsSpec")
            .field("uniform", &self.uniform)
            .field("layers", &self.layers)
            .field("made_of", &self.made_of)
            .field("key", &self.key)
            .finish()
    }
}

impl CapsSpec {
    /// Cheap: the patches by pole, already loaded, two of different sides
    /// resampled to the larger, then [`pack`]. `Invalid` for a patch pole
    /// with no patch and for a patch given for a pole that isn't one.
    #[expect(unused_variables, reason = "M3.20 unit (a) writes the body")]
    pub fn new(caps: &Caps, patches: [Option<Arc<Patch>>; 2]) -> Result<CapsSpec, RenderError> {
        todo!("M3.20 unit (a)")
    }

    /// [`load_patch`] for each patch pole, at `path_of(pole, the path the
    /// caps hold)`, which lets an agent read an opened file's `/proc` path
    /// while the words name the media; the first pole that fails, with its
    /// error. Never on the UI thread.
    #[expect(unused_variables, reason = "M3.20 unit (a) writes the body")]
    pub fn load(
        caps: &Caps,
        path_of: impl Fn(Pole, &Path) -> PathBuf,
    ) -> Result<CapsSpec, (Pole, PatchError)> {
        todo!("M3.20 unit (a)")
    }

    /// Whether both poles are off.
    pub fn is_off(&self) -> bool {
        todo!("M3.20 unit (a)")
    }

    /// Differs whenever the uniform or the layers do.
    pub fn key(&self) -> u64 {
        self.key
    }
}

/// A media's caps on the GPU (M3 plan 10.2, D66): the caps uniform's
/// buffer, the `Rgba16Float` cap texture with a layer a patch and its view
/// as a `D2Array`, and the four group 2 bind groups indexed as the
/// projector's samplers are, `[whether U wraps][whether anisotropic]`,
/// each a sampler with this media's caps. Made from its own
/// `layouts::sampler_caps` layout, so a job thread can make it with no
/// projector (wgpu dedups identical layouts).
pub struct MediaCaps {
    /// The caps uniform.
    buffer: wgpu::Buffer,
    /// The cap texture, a layer a patch.
    texture: wgpu::Texture,
    /// The cap texture viewed as a `D2Array`.
    view: wgpu::TextureView,
    /// Group 2 by `[whether U wraps][whether anisotropic]`, for the
    /// projector's draw.
    pub(crate) groups: [[wgpu::BindGroup; 2]; 2],
    /// The caps it was made of.
    made_of: Caps,
    /// Its spec's key.
    key: u64,
}

impl std::fmt::Debug for MediaCaps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaCaps")
            .field("buffer", &self.buffer)
            .field("texture", &self.texture)
            .field("view", &self.view)
            .field("groups", &self.groups)
            .field("made_of", &self.made_of)
            .field("key", &self.key)
            .finish()
    }
}

impl MediaCaps {
    /// Makes a media's caps on `gpu` from `spec`. It stages its texture and
    /// buffer writes on the queue and submits nothing, so a window job
    /// never meets D41's submit gate.
    #[expect(unused_variables, reason = "M3.20 unit (a) writes the body")]
    pub fn new(gpu: &Gpu, spec: &CapsSpec) -> Result<MediaCaps, RenderError> {
        todo!("M3.20 unit (a)")
    }

    /// Whether `caps` has the same kinds, paths and fingerprints as the
    /// caps these were made of, the numbers alone differing.
    #[expect(unused_variables, reason = "M3.20 unit (a) writes the body")]
    pub fn fits(&self, caps: &Caps) -> bool {
        todo!("M3.20 unit (a)")
    }

    /// Writes a numbers-only change into the buffer, reading no file;
    /// `Invalid` for caps that don't [`fit`](MediaCaps::fits).
    #[expect(unused_variables, reason = "M3.20 unit (a) writes the body")]
    pub fn update(&self, gpu: &Gpu, caps: &Caps) -> Result<(), RenderError> {
        todo!("M3.20 unit (a)")
    }

    /// Its spec's key.
    pub fn key(&self) -> u64 {
        self.key
    }
}

/// Straight-alpha RGBA8 sRGB pixels, row-major, encoded as a PNG through
/// `image`, for the tests of export and the CLI, which have no `image`
/// (`Image::to_png` writes RGB8 or RGB16 alone). `Invalid` when `rgba`
/// isn't `width × height × 4` bytes.
#[expect(unused_variables, reason = "M3.20 unit (a) writes the body")]
pub fn patch_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, RenderError> {
    todo!("M3.20 unit (a)")
}

#[cfg(test)]
mod tests {
    use super::{CapsSpec, MediaCaps, Patch};

    /// The window's job hands an `Arc<MediaCaps>` to the UI thread and the
    /// export loads a `CapsSpec` on its own thread: the compiler checks
    /// that each may.
    #[test]
    fn caps_types_are_send_and_sync() {
        fn both<T: Send + Sync>() {}
        both::<Patch>();
        both::<CapsSpec>();
        both::<MediaCaps>();
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn pack_writes_each_poles_numbers_in_radians_nadir_first() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn pack_clamps_the_ring_and_leaves_an_absent_pole_off() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn a_patch_loads_premultiplied_linear_with_its_alpha() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn every_png_colour_type_loads_to_the_same_texels() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn a_patch_not_the_file_it_was_set_with_is_refused() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn a_file_that_isnt_a_whole_png_is_refused_quoting_none_of_it() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn a_patch_past_the_limits_is_refused_before_its_pixels_are_allocated() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn a_fifo_patch_is_refused_without_blocking() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn loading_a_patch_on_a_marked_ui_thread_panics() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn each_mip_level_is_the_premultiplied_mean_of_the_one_above() {
        todo!()
    }

    #[test]
    #[ignore = "M3.20 unit (a)"]
    fn patch_png_loads_back_texel_for_texel() {
        todo!()
    }
}
