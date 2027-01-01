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
//! The patch's texels are premultiplied before anything averages them:
//! the mip chain's box means, the samplers' bilinear taps and the blend,
//! so that a transparent texel never darkens its neighbour's edge. A
//! PNG that isn't square is drawn centred in a transparent square of its
//! longer side, so that the logo keeps its shape; two patches of
//! different sides are drawn at the larger, the smaller resampled
//! bilinearly before its chain is built again, since the cap texture's
//! layers share a size.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use spherecut_core::project::file::{HEAD_BYTES, fnv1a64};
use spherecut_core::project::{Cap, CapMode, Caps, Fingerprint};

use crate::error::RenderError;
use crate::gpu::Gpu;
use crate::project::{CapsUniform, PoleUniform};
use crate::readback::{f16_to_f32, round_f16};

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
    /// FNV-1a 64 of level 0's side and texels, for [`CapsSpec::key`].
    fnv: u64,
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
///
/// In this order: the open (`Unreadable`, whose `NotFound` is a missing
/// file); the opened file's size, then the bytes read, past
/// [`MAX_PATCH_BYTES`] (`TooLarge`); the size and then the first MiB of
/// the bytes read against `fingerprint` (`NotTheFileSet`); the PNG's
/// signature (`NotPng`) and its header's sides (`TooManyPixels`), read
/// from the bytes before the decoder is made; the decode itself, with
/// `image`'s limits set to the same sides and its allocation to
/// [`MAX_DECODE_BYTES`] (`NotPng` for a PNG cut short or broken,
/// `TooManyPixels` for one past the limits). No word of any error quotes
/// the file or names the path.
pub fn load_patch(path: &Path, fingerprint: &Fingerprint) -> Result<Patch, PatchError> {
    let data = read_patch(path)?;
    let now = fingerprint_of(&data);
    if now.bytes != fingerprint.bytes {
        return Err(PatchError::NotTheFileSet {
            why: format!("its size is {} bytes, not {}", now.bytes, fingerprint.bytes),
        });
    }
    if now.head != fingerprint.head {
        return Err(PatchError::NotTheFileSet {
            why: "its first MiB is different".into(),
        });
    }
    let (w, h, rgba) = decode_png(&data)?;
    Ok(patch_of_rgba(w, h, &rgba))
}

/// The fingerprint of the PNG at `path`, to set a cap with: the file read
/// and decoded as [`load_patch`] reads it, so that one it would refuse is
/// refused here, in the same words. Never on the UI thread.
pub fn fingerprint_patch(path: &Path) -> Result<Fingerprint, PatchError> {
    let data = read_patch(path)?;
    decode_png(&data)?;
    Ok(fingerprint_of(&data))
}

/// The size and the first MiB's hash of a patch's whole bytes, as core's
/// `media_status` takes a media's.
fn fingerprint_of(data: &[u8]) -> Fingerprint {
    let head = &data[..data.len().min(HEAD_BYTES as usize)];
    Fingerprint {
        bytes: data.len() as u64,
        head: format!("{:016x}", fnv1a64(head)),
    }
}

/// The bytes of the regular file at `path`, at most [`MAX_PATCH_BYTES`].
fn read_patch(path: &Path) -> Result<Vec<u8>, PatchError> {
    // may_block("opening a file") first, then O_NONBLOCK and a regular
    // file only; the size is judged here on the opened file.
    let file = spherecut_core::fs::open_regular(path, u64::MAX).map_err(PatchError::Unreadable)?;
    let bytes = file.metadata().map_err(PatchError::Unreadable)?.len();
    if bytes > MAX_PATCH_BYTES {
        return Err(PatchError::TooLarge { bytes });
    }
    let mut data = Vec::new();
    file.take(MAX_PATCH_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(PatchError::Unreadable)?;
    let read = data.len() as u64;
    if read > MAX_PATCH_BYTES {
        return Err(PatchError::TooLarge { bytes: read });
    }
    Ok(data)
}

/// The most `image` may allocate to decode a patch: a 4096² RGBA picture
/// at 16 bits a channel, and a MiB more.
pub const MAX_DECODE_BYTES: u64 = 4096 * 4096 * 8 + (1 << 20);

/// The PNG signature.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

/// `data` decoded as a PNG to straight-alpha RGBA8 sRGB: its width, its
/// height and its pixels. The sides are read from the header first and
/// refused past [`MAX_PATCH_SIDE`] before a decoder is made.
fn decode_png(data: &[u8]) -> Result<(u32, u32, Vec<u8>), PatchError> {
    // The signature, then IHDR's length, its name, its width and height.
    if data.len() < 24 || data[..8] != PNG_SIGNATURE || &data[12..16] != b"IHDR" {
        return Err(PatchError::NotPng);
    }
    let side = |at: usize| u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    let (width, height) = (side(16), side(20));
    if width > MAX_PATCH_SIDE || height > MAX_PATCH_SIDE {
        return Err(PatchError::TooManyPixels { width, height });
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(data), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PATCH_SIDE);
    limits.max_image_height = Some(MAX_PATCH_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => PatchError::TooManyPixels { width, height },
        _ => PatchError::NotPng,
    })?;
    if (img.width(), img.height()) != (width, height) || width == 0 || height == 0 {
        return Err(PatchError::NotPng);
    }
    Ok((width, height, img.into_rgba8().into_raw()))
}

/// The sRGB EOTF of each 8-bit code, for the patch's texels.
fn srgb_table() -> &'static [f64; 256] {
    static TABLE: std::sync::OnceLock<[f64; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| std::array::from_fn(|k| crate::reference::srgb_eotf(k as f64 / 255.0)))
}

/// `v`, a value an f16 holds exactly or any other, as the nearest f16's
/// bits, ties to even ([`round_f16`]); values at or below 0 are +0.
pub(crate) fn f16_bits(v: f64) -> u16 {
    let r = round_f16(v);
    if r <= 0.0 || r.is_nan() {
        return 0;
    }
    if r.is_infinite() {
        return 0x7c00;
    }
    let e = r.log2().floor() as i32;
    if e < -14 {
        // A subnormal: a multiple of 2^-24.
        return (r * 2f64.powi(24)).round() as u16;
    }
    let mant = ((r / 2f64.powi(e) - 1.0) * 1024.0).round() as u16;
    (((e + 15) as u16) << 10) | mant
}

/// A patch of straight-alpha RGBA8 sRGB pixels, `w × h`: centred in a
/// transparent square of the longer side, linearised, premultiplied,
/// rounded to f16, and its chain built ([`Patch::with_chain`]).
pub(crate) fn patch_of_rgba(w: u32, h: u32, rgba: &[u8]) -> Patch {
    let side = w.max(h);
    let (x0, y0) = ((side - w) / 2, (side - h) / 2);
    let table = srgb_table();
    let mut level = vec![0u16; side as usize * side as usize * 4];
    for y in 0..h {
        for x in 0..w {
            let k = 4 * (y as usize * w as usize + x as usize);
            let a = f64::from(rgba[k + 3]) / 255.0;
            let t = 4 * ((y + y0) as usize * side as usize + (x + x0) as usize);
            for c in 0..3 {
                level[t + c] = f16_bits(table[rgba[k + c] as usize] * a);
            }
            level[t + 3] = f16_bits(a);
        }
    }
    Patch::with_chain(side, level)
}

impl Patch {
    /// The patch whose level 0 is `level` (`side²` texels of f16 bits) and
    /// whose chain is built from it to 1 × 1, each level the area mean of
    /// the one above (a 2 × 2 box at even sides, as the mip pass weighs
    /// an odd one), rounded to f16; levels past [`MAX_DRAWN_SIDE`] are
    /// dropped from the top.
    pub(crate) fn with_chain(side: u32, level: Vec<u16>) -> Patch {
        let mut fnv_bytes = Vec::with_capacity(4 + level.len() * 2);
        let mut levels = vec![level];
        let mut s = side;
        while s > 1 {
            let next = halve(&levels[levels.len() - 1], s);
            s = (s / 2).max(1);
            levels.push(next);
        }
        let mut side = side;
        while side > MAX_DRAWN_SIDE {
            levels.remove(0);
            side = (side / 2).max(1);
        }
        fnv_bytes.extend_from_slice(&side.to_le_bytes());
        for t in &levels[0] {
            fnv_bytes.extend_from_slice(&t.to_le_bytes());
        }
        Patch {
            side,
            levels,
            fnv: fnv1a64(&fnv_bytes),
        }
    }

    /// This patch resampled to `side` texels: level 0 bilinear between its
    /// texels' centres, clamped at its edges, in premultiplied values,
    /// then the chain built again.
    fn resampled(&self, side: u32) -> Patch {
        let from = &self.levels[0];
        let n = i64::from(self.side);
        let texel = |i: i64, j: i64, c: usize| {
            let (i, j) = (i.clamp(0, n - 1) as usize, j.clamp(0, n - 1) as usize);
            f64::from(f16_to_f32(from[4 * (j * self.side as usize + i) + c]))
        };
        let scale = f64::from(self.side) / f64::from(side);
        let mut level = vec![0u16; side as usize * side as usize * 4];
        for y in 0..side {
            let sy = (f64::from(y) + 0.5) * scale - 0.5;
            let (y0, fy) = (sy.floor(), sy - sy.floor());
            for x in 0..side {
                let sx = (f64::from(x) + 0.5) * scale - 0.5;
                let (x0, fx) = (sx.floor(), sx - sx.floor());
                let (i, j) = (x0 as i64, y0 as i64);
                for c in 0..4 {
                    let top = texel(i, j, c) * (1.0 - fx) + texel(i + 1, j, c) * fx;
                    let bottom = texel(i, j + 1, c) * (1.0 - fx) + texel(i + 1, j + 1, c) * fx;
                    level[4 * (y as usize * side as usize + x as usize) + c] =
                        f16_bits(top * (1.0 - fy) + bottom * fy);
                }
            }
        }
        Patch::with_chain(side, level)
    }
}

/// The next level of a `side²` level of f16 RGBA: each texel the area
/// mean of those it covers ([`crate::reference::overlaps`]'s weights, a
/// 2 × 2 box at an even side), rounded to f16.
fn halve(level: &[u16], side: u32) -> Vec<u16> {
    let next = (side / 2).max(1);
    let weights: Vec<Vec<(u32, f64)>> = (0..next)
        .map(|j| {
            crate::reference::overlaps(j, side, next)
                .map(|(x, o)| (x, f64::from(o) / f64::from(side)))
                .collect()
        })
        .collect();
    let mut out = Vec::with_capacity(next as usize * next as usize * 4);
    for wy in &weights {
        for wx in &weights {
            for c in 0..4 {
                let mut acc = 0.0;
                for &(y, a) in wy {
                    for &(x, b) in wx {
                        let t = level[4 * (y as usize * side as usize + x as usize) + c];
                        acc += a * b * f64::from(f16_to_f32(t));
                    }
                }
                out.push(f16_bits(acc));
            }
        }
    }
    out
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
pub fn pack(caps: &Caps, shapes: [Option<PatchShape>; 2]) -> Result<CapsUniform, RenderError> {
    for (pole, shape) in Pole::ALL.into_iter().zip(shapes) {
        if let Some(Cap {
            mode: CapMode::Patch { .. },
            ..
        }) = pole.of(caps)
            && shape.is_none()
        {
            return Err(RenderError::Invalid(format!(
                "the {} cap is a patch, and its patch has no place in the cap texture",
                pole.name()
            )));
        }
    }
    Ok(pack_shaped(caps, shapes))
}

/// [`pack`] with a patch pole whose shape is `None` left off.
fn pack_shaped(caps: &Caps, shapes: [Option<PatchShape>; 2]) -> CapsUniform {
    let mut u = CapsUniform::default();
    for (i, pole) in Pole::ALL.into_iter().enumerate() {
        let Some(cap) = pole.of(caps) else {
            continue;
        };
        let a = cap.cap_deg.to_radians();
        let (sin_r, cos_r) = cap.rotation_deg.to_radians().sin_cos();
        let (mode, ring, shape) = match (&cap.mode, shapes[i]) {
            (CapMode::Fill { ring_deg }, _) => (
                1,
                (a + ring_deg.to_radians()).clamp(0.0, std::f64::consts::PI),
                [0.0; 3],
            ),
            (CapMode::Patch { .. }, Some(s)) => {
                (2, 0.0, [s.layer as f32, s.levels as f32, s.side as f32])
            }
            (CapMode::Patch { .. }, None) => continue,
        };
        u.pole[i] = PoleUniform {
            cap: [
                a as f32,
                cap.edge_deg.to_radians() as f32,
                a.cos() as f32,
                ring as f32,
            ],
            turn: [
                cos_r as f32,
                sin_r as f32,
                FILL_FOOTPRINT_DEG.to_radians() as f32,
                0.0,
            ],
            shape: [shape[0], shape[1], shape[2], 0.0],
            mode: [mode, 0, 0, 0],
        };
    }
    u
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
    pub fn new(caps: &Caps, patches: [Option<Arc<Patch>>; 2]) -> Result<CapsSpec, RenderError> {
        for (pole, patch) in Pole::ALL.into_iter().zip(&patches) {
            let is_patch = matches!(
                pole.of(caps),
                Some(Cap {
                    mode: CapMode::Patch { .. },
                    ..
                })
            );
            match (is_patch, patch.is_some()) {
                (true, false) => {
                    return Err(RenderError::Invalid(format!(
                        "the {} cap is a patch, and no patch was given for it",
                        pole.name()
                    )));
                }
                (false, true) => {
                    return Err(RenderError::Invalid(format!(
                        "a patch was given for the {}, whose cap isn't a patch",
                        pole.name()
                    )));
                }
                _ => {}
            }
        }
        Ok(CapsSpec::assembled(caps, patches))
    }

    /// The spec of `caps` with `patches`, which [`CapsSpec::new`] has
    /// checked or [`CapsSpec::load`] loaded: one for each patch pole and
    /// none for another.
    fn assembled(caps: &Caps, patches: [Option<Arc<Patch>>; 2]) -> CapsSpec {
        let side = patches.iter().flatten().map(|p| p.side).max().unwrap_or(1);
        let mut layers = Vec::new();
        let mut shapes = [None; 2];
        for (shape, patch) in shapes.iter_mut().zip(patches) {
            let Some(patch) = patch else {
                continue;
            };
            let patch = if patch.side == side {
                patch
            } else {
                Arc::new(patch.resampled(side))
            };
            *shape = Some(PatchShape {
                layer: layers.len() as u32,
                levels: patch.levels.len() as u32,
                side,
            });
            layers.push(patch);
        }
        let uniform = pack_shaped(caps, shapes);
        let mut key = bytemuck::bytes_of(&uniform).to_vec();
        for layer in &layers {
            key.extend_from_slice(&layer.fnv.to_le_bytes());
        }
        CapsSpec {
            uniform,
            layers,
            made_of: caps.clone(),
            key: fnv1a64(&key),
        }
    }

    /// [`load_patch`] for each patch pole, at `path_of(pole, the path the
    /// caps hold)`, which lets an agent read an opened file's `/proc` path
    /// while the words name the media; the first pole that fails, with its
    /// error. Never on the UI thread.
    pub fn load(
        caps: &Caps,
        path_of: impl Fn(Pole, &Path) -> PathBuf,
    ) -> Result<CapsSpec, (Pole, PatchError)> {
        let mut patches = [None, None];
        for (slot, pole) in patches.iter_mut().zip(Pole::ALL) {
            if let Some(Cap {
                mode: CapMode::Patch { path, fingerprint },
                ..
            }) = pole.of(caps)
            {
                let patch = load_patch(&path_of(pole, path), fingerprint).map_err(|e| (pole, e))?;
                *slot = Some(Arc::new(patch));
            }
        }
        Ok(CapsSpec::assembled(caps, patches))
    }

    /// Whether both poles are off.
    pub fn is_off(&self) -> bool {
        self.uniform.pole.iter().all(|p| p.mode[0] == 0)
    }

    /// Each pole's patch, by pole, nadir first, as the cap texture holds
    /// it (resampled where two patches' sides differ).
    pub(crate) fn patches(&self) -> [Option<Arc<Patch>>; 2] {
        std::array::from_fn(|i| {
            let pole = self.uniform.pole[i];
            if pole.mode[0] == 2 {
                self.layers.get(pole.shape[0] as usize).cloned()
            } else {
                None
            }
        })
    }

    /// Differs whenever the uniform or the layers do.
    pub fn key(&self) -> u64 {
        self.key
    }

    /// The caps it was made of.
    pub(crate) fn made_of(&self) -> &Caps {
        &self.made_of
    }

    /// Differs whenever the layers do, the numbers aside: a renderer whose
    /// media's caps hold the same layers and [fit](MediaCaps::fits) new
    /// caps writes their uniform alone.
    pub(crate) fn layers_key(&self) -> u64 {
        let mut bytes = Vec::with_capacity(8 * self.layers.len());
        for layer in &self.layers {
            bytes.extend_from_slice(&layer.fnv.to_le_bytes());
        }
        fnv1a64(&bytes)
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
    /// Each pole's patch's place in the cap texture, by pole, for
    /// [`MediaCaps::update`]'s uniform.
    shapes: [Option<PatchShape>; 2],
    /// Its spec's [`CapsSpec::layers_key`].
    layers_key: u64,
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
            .field("shapes", &self.shapes)
            .field("layers_key", &self.layers_key)
            .finish()
    }
}

impl MediaCaps {
    /// Makes a media's caps on `gpu` from `spec`. It stages its texture and
    /// buffer writes on the queue and submits nothing, so a window job
    /// never meets D41's submit gate.
    pub fn new(gpu: &Gpu, spec: &CapsSpec) -> Result<MediaCaps, RenderError> {
        gpu.check()?;
        let device = &gpu.device;
        let scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let layout = crate::layouts::sampler_caps(device);
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("caps"),
            size: size_of::<CapsUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        gpu.queue
            .write_buffer(&buffer, 0, bytemuck::bytes_of(&spec.uniform));
        // With no patch, one transparent texel, as the projector's caps-off
        // groups bind.
        let clear = [Patch::with_chain(1, vec![0; 4])];
        let layers: Vec<&Patch> = if spec.layers.is_empty() {
            clear.iter().collect()
        } else {
            spec.layers.iter().map(|p| &**p).collect()
        };
        let side = layers[0].side;
        let levels = layers[0].levels.len() as u32;
        if let Some(odd) = layers
            .iter()
            .find(|p| p.side != side || p.levels.len() as u32 != levels)
        {
            return Err(RenderError::Invalid(format!(
                "a {}-texel patch of {} levels beside a {side}-texel one of {levels}",
                odd.side,
                odd.levels.len()
            )));
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("caps"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: layers.len() as u32,
            },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (z, patch) in layers.iter().enumerate() {
            for (l, texels) in patch.levels.iter().enumerate() {
                let s = (side >> l).max(1);
                gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: l as u32,
                        origin: wgpu::Origin3d {
                            x: 0,
                            y: 0,
                            z: z as u32,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(texels),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(s * 8),
                        rows_per_image: Some(s),
                    },
                    wgpu::Extent3d {
                        width: s,
                        height: s,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("caps"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let group = |wrap: bool, aniso: bool| {
            let sampler = device.create_sampler(&crate::project::sampler_descriptor(wrap, aniso));
            // The cap's own, U clamped whatever the source's does
            // (`layouts::sampler_caps`' binding 3).
            let clamped = device.create_sampler(&crate::project::sampler_descriptor(false, aniso));
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("projection sampler, caps"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&clamped),
                    },
                ],
            })
        };
        let groups = [
            [group(false, false), group(false, true)],
            [group(true, false), group(true, true)],
        ];
        if pollster::block_on(scope.pop()).is_some() {
            return Err(RenderError::OutOfMemory("a media's caps"));
        }
        let shapes = std::array::from_fn(|i| {
            let pole = spec.uniform.pole[i];
            (pole.mode[0] == 2).then_some(PatchShape {
                layer: pole.shape[0] as u32,
                levels: pole.shape[1] as u32,
                side: pole.shape[2] as u32,
            })
        });
        Ok(MediaCaps {
            buffer,
            texture,
            view,
            groups,
            made_of: spec.made_of.clone(),
            key: spec.key,
            shapes,
            layers_key: spec.layers_key(),
        })
    }

    /// Whether `caps` has the same kinds, paths and fingerprints as the
    /// caps these were made of, the numbers alone differing.
    pub fn fits(&self, caps: &Caps) -> bool {
        Pole::ALL.into_iter().all(|pole| {
            match (
                pole.of(&self.made_of).map(|c| &c.mode),
                pole.of(caps).map(|c| &c.mode),
            ) {
                (None, None) => true,
                (Some(CapMode::Fill { .. }), Some(CapMode::Fill { .. })) => true,
                (
                    Some(CapMode::Patch {
                        path: a,
                        fingerprint: fa,
                    }),
                    Some(CapMode::Patch {
                        path: b,
                        fingerprint: fb,
                    }),
                ) => a == b && fa == fb,
                _ => false,
            }
        })
    }

    /// Writes a numbers-only change into the buffer, reading no file;
    /// `Invalid` for caps that don't [`fit`](MediaCaps::fits).
    pub fn update(&self, gpu: &Gpu, caps: &Caps) -> Result<(), RenderError> {
        if !self.fits(caps) {
            return Err(RenderError::Invalid(
                "the caps changed more than their numbers: their media's caps have to be made again"
                    .into(),
            ));
        }
        let uniform = pack(caps, self.shapes)?;
        gpu.queue
            .write_buffer(&self.buffer, 0, bytemuck::bytes_of(&uniform));
        Ok(())
    }

    /// Its spec's [`CapsSpec::layers_key`].
    pub(crate) fn layers_key(&self) -> u64 {
        self.layers_key
    }

    /// Takes `spec`'s caps and key after [`update`](MediaCaps::update)
    /// wrote its uniform.
    pub(crate) fn rekey(&mut self, spec: &CapsSpec) {
        self.made_of = spec.made_of.clone();
        self.key = spec.key;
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
pub fn patch_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, RenderError> {
    use image::ImageEncoder;
    if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(RenderError::Invalid(format!(
            "{} bytes aren't a {width}x{height} RGBA picture",
            rgba.len()
        )));
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| RenderError::Invalid(format!("writing a PNG: {e}")))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use spherecut_core::project::file::{HEAD_BYTES, fnv1a64};
    use spherecut_core::project::{Cap, CapMode, Caps, Fingerprint};
    use spherecut_testkit::control::must_fail;

    use super::*;
    use crate::readback::f16_to_f32;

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

    /// A test's own folder in the system's temp dir, removed with what it
    /// holds when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir =
                std::env::temp_dir().join(format!("spherecut-caps-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        /// `bytes` written to `name` in the folder, and the fingerprint
        /// core takes of it.
        fn file(&self, name: &str, bytes: &[u8]) -> (PathBuf, Fingerprint) {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).unwrap();
            (path, fingerprint_of(bytes))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// core's fingerprint of a file of `bytes`, as `head_hash` takes it.
    fn fingerprint_of(bytes: &[u8]) -> Fingerprint {
        let head = &bytes[..bytes.len().min(HEAD_BYTES as usize)];
        Fingerprint {
            bytes: bytes.len() as u64,
            head: format!("{:016x}", fnv1a64(head)),
        }
    }

    // A PNG by hand, for the colour types `image`'s encoder doesn't write
    // (a palette with tRNS) and for headers that lie: zlib's stored blocks
    // and the chunks' CRC-32, from the PNG and zlib specifications.

    fn crc32(bytes: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in bytes {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }

    fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut named = name.to_vec();
        named.extend_from_slice(data);
        out.extend_from_slice(&named);
        out.extend_from_slice(&crc32(&named).to_be_bytes());
    }

    /// `raw` as a zlib stream of stored blocks.
    fn zlib_stored(raw: &[u8]) -> Vec<u8> {
        let mut out = vec![0x78, 0x01];
        let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
        for (i, b) in blocks.iter().enumerate() {
            out.push(u8::from(i + 1 == blocks.len()));
            let n = b.len() as u16;
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(&(!n).to_le_bytes());
            out.extend_from_slice(b);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &x in raw {
            a = (a + u32::from(x)) % 65521;
            b = (b + a) % 65521;
        }
        out.extend_from_slice(&((b << 16) | a).to_be_bytes());
        out
    }

    /// A PNG of `rows` (each a row's samples, without its filter byte) of
    /// colour type `colour` at `depth` bits, `width × height`, with
    /// `extra` chunks before its data.
    fn png_by_hand(
        (width, height): (u32, u32),
        (colour, depth): (u8, u8),
        extra: &[(&[u8; 4], Vec<u8>)],
        rows: &[Vec<u8>],
    ) -> Vec<u8> {
        let mut out = PNG_SIGNATURE.to_vec();
        let mut ihdr = width.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[depth, colour, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        for (name, data) in extra {
            chunk(&mut out, name, data);
        }
        let raw: Vec<u8> = rows
            .iter()
            .flat_map(|r| std::iter::once(0).chain(r.iter().copied()))
            .collect();
        chunk(&mut out, b"IDAT", &zlib_stored(&raw));
        chunk(&mut out, b"IEND", &[]);
        out
    }

    /// One 2 × 2 picture: grey and alpha by texel, the half-transparent
    /// one first.
    const GREY_ALPHA: [(u8, u8); 4] = [(128, 128), (255, 255), (0, 0), (64, 200)];

    /// [`GREY_ALPHA`] as straight RGBA8.
    fn grey_rgba() -> Vec<u8> {
        GREY_ALPHA.iter().flat_map(|&(g, a)| [g, g, g, a]).collect()
    }

    /// The texels [`GREY_ALPHA`] loads to, written by hand: each grey's
    /// sRGB EOTF times its alpha, and its alpha, to the nearest f16
    /// (sRGB 128 is 0.2158605 linear, times 128/255 is 0.1083535).
    const GREY_TEXELS: [[f64; 2]; 4] = [
        [0.108_337_402_343_75, 0.501_953_125],
        [1.0, 1.0],
        [0.0, 0.0],
        [0.040_222_167_968_75, 0.784_179_687_5],
    ];

    /// Level 0 of `patch` as f32 RGBA by texel.
    fn texels(patch: &Patch) -> Vec<[f32; 4]> {
        patch.levels()[0]
            .chunks(4)
            .map(|t| [0, 1, 2, 3].map(|c| f16_to_f32(t[c])))
            .collect()
    }

    fn load_bytes(dir: &Scratch, name: &str, bytes: &[u8]) -> Result<Patch, PatchError> {
        let (path, fp) = dir.file(name, bytes);
        load_patch(&path, &fp)
    }

    #[test]
    fn a_patch_loads_premultiplied_linear_with_its_alpha() {
        let dir = Scratch::new("premultiplied");
        let png = patch_png(2, 2, &grey_rgba()).unwrap();
        let patch = load_bytes(&dir, "grey.png", &png).unwrap();
        assert_eq!((patch.side(), patch.levels().len()), (2, 2));
        let want: Vec<[f32; 4]> = GREY_TEXELS
            .iter()
            .map(|&[c, a]| [c as f32, c as f32, c as f32, a as f32])
            .collect();
        assert_eq!(texels(&patch), want);
        // Controls: render's own PNG reader drops the alpha, and a texel
        // changed is another picture.
        let img = crate::Image::from_png(&png).unwrap();
        let samples = match &img.pixels {
            crate::Pixels::Rgb8(p) => p.len(),
            crate::Pixels::Rgb16(p) => p.len(),
            crate::Pixels::LinearF32(p) => p.len(),
        };
        must_fail(
            "Image::from_png keeps an alpha channel",
            samples == 2 * 2 * 4,
        );
        let mut other = grey_rgba();
        other[0] = 129;
        let other = load_bytes(&dir, "other.png", &patch_png(2, 2, &other).unwrap()).unwrap();
        must_fail("a texel changed loads the same", texels(&other) == want);
    }

    #[test]
    fn every_png_colour_type_loads_to_the_same_texels() {
        let dir = Scratch::new("colour-types");
        let rgba = load_bytes(&dir, "rgba.png", &patch_png(2, 2, &grey_rgba()).unwrap()).unwrap();
        let rows = |f: &dyn Fn((u8, u8)) -> Vec<u8>| -> Vec<Vec<u8>> {
            GREY_ALPHA
                .chunks(2)
                .map(|r| r.iter().flat_map(|&t| f(t)).collect())
                .collect()
        };
        let grey_alpha = png_by_hand((2, 2), (4, 8), &[], &rows(&|(g, a)| vec![g, a]));
        let deep = png_by_hand(
            (2, 2),
            (6, 16),
            &[],
            &rows(&|(g, a)| {
                let (g, a) = (u16::from(g) * 257, u16::from(a) * 257);
                [g, g, g, a].iter().flat_map(|v| v.to_be_bytes()).collect()
            }),
        );
        let plte: Vec<u8> = GREY_ALPHA.iter().flat_map(|&(g, _)| [g, g, g]).collect();
        let trns: Vec<u8> = GREY_ALPHA.iter().map(|&(_, a)| a).collect();
        let index = [vec![0, 1], vec![2, 3]];
        let palette = png_by_hand(
            (2, 2),
            (3, 8),
            &[(b"PLTE", plte.clone()), (b"tRNS", trns)],
            &index,
        );
        let want = texels(&rgba);
        for (name, png) in [
            ("grey_alpha", &grey_alpha),
            ("rgba16", &deep),
            ("palette", &palette),
        ] {
            let got = load_bytes(&dir, &format!("{name}.png"), png).unwrap();
            assert_eq!(texels(&got), want, "{name}");
        }
        // Control: the palette without its tRNS is opaque.
        let opaque = png_by_hand((2, 2), (3, 8), &[(b"PLTE", plte)], &index);
        let opaque = load_bytes(&dir, "opaque.png", &opaque).unwrap();
        must_fail(
            "a palette without tRNS loads the same",
            texels(&opaque) == want,
        );
    }

    #[test]
    fn a_patch_not_the_file_it_was_set_with_is_refused() {
        let dir = Scratch::new("fingerprint");
        let png = patch_png(2, 2, &grey_rgba()).unwrap();
        let (path, fp) = dir.file("grey.png", &png);
        let longer = Fingerprint {
            bytes: fp.bytes + 1,
            ..fp.clone()
        };
        let e = load_patch(&path, &longer).unwrap_err();
        assert!(matches!(e, PatchError::NotTheFileSet { .. }), "{e:?}");
        assert_eq!(
            e.to_string(),
            format!("its size is {} bytes, not {}", fp.bytes, fp.bytes + 1)
        );
        let other_head = Fingerprint {
            head: "0123456789abcdef".into(),
            ..fp.clone()
        };
        let e = load_patch(&path, &other_head).unwrap_err();
        assert!(matches!(e, PatchError::NotTheFileSet { .. }), "{e:?}");
        assert_eq!(e.to_string(), "its first MiB is different");
        // Control: the fingerprint it was taken with loads, which is the
        // one a cap is set with.
        load_patch(&path, &fp).unwrap();
        assert_eq!(fingerprint_patch(&path).unwrap(), fp);
        must_fail(
            "a fingerprint a byte longer is the file's",
            fingerprint_patch(&path).unwrap() == longer,
        );
        // What can't be drawn gives no fingerprint, in the loader's words.
        let (junk, junk_fp) = dir.file("junk.png", b"not a picture");
        assert_eq!(
            fingerprint_patch(&junk).unwrap_err().to_string(),
            load_patch(&junk, &junk_fp).unwrap_err().to_string()
        );
    }

    #[test]
    fn a_file_that_isnt_a_whole_png_is_refused_quoting_none_of_it() {
        let dir = Scratch::new("not-png");
        let png = patch_png(16, 16, &synth_free_rgba(16)).unwrap();
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
        jpeg.extend_from_slice(b"JFIF\0QUOTEDJPEGWORDS");
        let text = b"QUOTEDTEXTWORDS: not a picture".to_vec();
        let mut cut = png[..png.len() / 2].to_vec();
        cut.extend_from_slice(b"QUOTEDTAILWORDS");
        for (name, bytes, marker) in [
            ("jpeg", &jpeg, "QUOTEDJPEG"),
            ("text", &text, "QUOTEDTEXT"),
            ("cut", &cut, "QUOTEDTAIL"),
        ] {
            let e = load_bytes(&dir, name, bytes).unwrap_err();
            assert!(matches!(e, PatchError::NotPng), "{name}: {e:?}");
            let words = format!("{e} {e:?}");
            assert!(!words.contains(marker), "{name}: {words}");
            assert!(!words.contains(name), "{name}: the path in {words}");
        }
        // Control: the whole PNG loads.
        load_bytes(&dir, "whole", &png).unwrap();
    }

    /// Straight RGBA8 of no picture in particular, `side × side`.
    fn synth_free_rgba(side: u32) -> Vec<u8> {
        (0..side * side * 4).map(|i| (i * 37 % 251) as u8).collect()
    }

    #[test]
    fn a_patch_past_the_limits_is_refused_before_its_pixels_are_allocated() {
        let dir = Scratch::new("limits");
        // A header claiming 100000 × 100000 RGBA, with a row of data: its
        // pixels would be 40 GB.
        let huge = png_by_hand((100_000, 100_000), (6, 8), &[], &[vec![0; 16]]);
        let started = Instant::now();
        let e = load_bytes(&dir, "huge.png", &huge).unwrap_err();
        let took = started.elapsed();
        eprintln!("100000 × 100000 refused in {took:?}");
        assert!(
            matches!(
                e,
                PatchError::TooManyPixels {
                    width: 100_000,
                    height: 100_000
                }
            ),
            "{e:?}"
        );
        assert!(e.to_string().contains("100000 × 100000"), "{e}");
        assert!(took < Duration::from_secs(1), "{took:?}");
        // One side past the limit is enough, and image's own limits say
        // the same of a picture that passes the header's.
        let wide = png_by_hand((4097, 1), (6, 8), &[], &[vec![0; 4097 * 4]]);
        let e = load_bytes(&dir, "wide.png", &wide).unwrap_err();
        assert!(
            matches!(e, PatchError::TooManyPixels { width: 4097, .. }),
            "{e:?}"
        );
        // A file past MAX_PATCH_BYTES is refused before it is read whole.
        let big = vec![0u8; MAX_PATCH_BYTES as usize + 1];
        let e = load_bytes(&dir, "big.png", &big).unwrap_err();
        assert!(
            matches!(e, PatchError::TooLarge { bytes } if bytes == MAX_PATCH_BYTES + 1),
            "{e:?}"
        );
        // Controls: at the limits a file is read and decoded, here to
        // what isn't a whole PNG: 4096 × 4096 passes the header's check,
        // and MAX_PATCH_BYTES bytes pass the size's.
        let at_side = png_by_hand((4096, 4096), (6, 8), &[], &[vec![0; 16]]);
        let e = load_bytes(&dir, "at-side.png", &at_side).unwrap_err();
        must_fail(
            "4096 × 4096 refused for its sides",
            matches!(e, PatchError::TooManyPixels { .. }),
        );
        assert!(matches!(e, PatchError::NotPng), "{e:?}");
        let e = load_bytes(&dir, "at-size.png", &big[1..]).unwrap_err();
        must_fail(
            "MAX_PATCH_BYTES refused for its size",
            matches!(e, PatchError::TooLarge { .. }),
        );
        assert!(matches!(e, PatchError::NotPng), "{e:?}");
    }

    #[test]
    fn a_fifo_patch_is_refused_without_blocking() {
        let dir = Scratch::new("fifo");
        let fifo = dir.0.join("patch.png");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        let fp = Fingerprint {
            bytes: 0,
            head: String::new(),
        };
        let started = Instant::now();
        let e = load_patch(&fifo, &fp).unwrap_err();
        let took = started.elapsed();
        eprintln!("a FIFO refused in {took:?}: {e}");
        assert!(
            matches!(&e, PatchError::Unreadable(io) if io.kind() == std::io::ErrorKind::InvalidInput),
            "{e:?}"
        );
        assert!(took < Duration::from_secs(1), "{took:?}");
        // Control: a regular file loads.
        let png = patch_png(2, 2, &grey_rgba()).unwrap();
        load_bytes(&dir, "regular.png", &png).unwrap();
    }

    #[test]
    fn loading_a_patch_on_a_marked_ui_thread_panics() {
        let dir = Scratch::new("ui-thread");
        let png = patch_png(2, 2, &grey_rgba()).unwrap();
        let (path, fp) = dir.file("grey.png", &png);
        let load = |mark: bool| {
            let (path, fp) = (path.clone(), fp.clone());
            std::thread::spawn(move || {
                if mark {
                    spherecut_core::blocking::mark_ui_thread_with(
                        spherecut_core::blocking::OnBlock::Panic,
                    );
                }
                load_patch(&path, &fp)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            })
            .join()
        };
        let panicked = load(true).unwrap_err();
        let words = panicked
            .downcast_ref::<String>()
            .cloned()
            .unwrap_or_default();
        assert!(words.contains("opening a file"), "{words}");
        // Control: unmarked, it loads.
        assert_eq!(load(false).unwrap(), Ok(()));
    }

    #[test]
    fn each_mip_level_is_the_premultiplied_mean_of_the_one_above() {
        // 8 × 8, the right half clear and the left half a mid grey at
        // three quarters' alpha with a coloured column.
        let side = 8u32;
        let mut rgba = vec![0u8; 8 * 8 * 4];
        for y in 0..8 {
            for x in 0..4 {
                let i = 4 * (y * 8 + x);
                rgba[i..i + 4].copy_from_slice(&[200, 120 + 20 * x as u8, 60, 191]);
            }
        }
        let patch = patch_of_rgba(side, side, &rgba);
        assert_eq!(patch.levels().len(), 4);
        let value = |level: &[u16], s: u32, x: u32, y: u32, c: usize| {
            f64::from(f16_to_f32(level[4 * (y * s + x) as usize + c]))
        };
        let mut s = side;
        for l in 1..patch.levels().len() {
            let (above, here) = (&patch.levels()[l - 1], &patch.levels()[l]);
            let n = s / 2;
            assert_eq!(here.len(), (n * n * 4) as usize);
            for y in 0..n {
                for x in 0..n {
                    for c in 0..4 {
                        let mean = (value(above, s, 2 * x, 2 * y, c)
                            + value(above, s, 2 * x + 1, 2 * y, c)
                            + value(above, s, 2 * x, 2 * y + 1, c)
                            + value(above, s, 2 * x + 1, 2 * y + 1, c))
                            / 4.0;
                        assert_eq!(value(here, n, x, y, c), round_f16(mean), "level {l}");
                    }
                }
            }
            s = n;
        }
        // Control: means of straight alpha, premultiplied after, differ
        // at the clear half's edge, where they keep the grey whole.
        let straight = |x: u32, c: usize| {
            let t = &rgba[4 * x as usize..4 * x as usize + 4];
            let a = f64::from(t[3]) / 255.0;
            if c == 3 {
                a
            } else {
                crate::reference::srgb_eotf(f64::from(t[c]) / 255.0)
            }
        };
        let level1 = &patch.levels()[1];
        let edge = |c: usize| {
            let a = (straight(3, 3) + straight(4, 3)) / 2.0;
            let colour = if c == 3 {
                a
            } else {
                (straight(3, c) + straight(4, c)) / 2.0 * a
            };
            round_f16(colour)
        };
        must_fail(
            "a chain of straight alpha premultiplied after",
            (0..4).all(|c| value(level1, 4, 1, 0, c) == edge(c)),
        );
        // A 4096 patch, made in memory, keeps its levels from 2048 down.
        let big = patch_of_rgba(4096, 4096, &vec![0; 4096 * 4096 * 4]);
        assert_eq!(big.side(), MAX_DRAWN_SIDE);
        assert_eq!(big.levels().len(), 12);
        assert_eq!(big.levels()[0].len(), 2048 * 2048 * 4);
    }

    #[test]
    fn patch_png_loads_back_texel_for_texel() {
        let dir = Scratch::new("patch-png");
        let side = 64;
        let rgba = synth_free_rgba(side);
        let patch = load_bytes(&dir, "p.png", &patch_png(side, side, &rgba).unwrap()).unwrap();
        let want = patch_of_rgba(side, side, &rgba);
        assert_eq!(patch.levels(), want.levels());
        assert!(patch_png(2, 2, &[0; 15]).is_err());
        // Control: a texel changed differs.
        let mut other = rgba.clone();
        other[4 * 100] ^= 0x40;
        let other = load_bytes(&dir, "o.png", &patch_png(side, side, &other).unwrap()).unwrap();
        must_fail(
            "a texel changed loads the same",
            other.levels() == want.levels(),
        );
    }

    /// A cap of `mode`, `cap_deg` wide with a 2° edge, turned
    /// `rotation_deg`.
    fn cap(mode: CapMode, cap_deg: f64, rotation_deg: f64) -> Option<Box<Cap>> {
        Some(Box::new(Cap {
            mode,
            cap_deg,
            edge_deg: 2.0,
            rotation_deg,
        }))
    }

    fn patch_mode() -> CapMode {
        CapMode::Patch {
            path: "/p.png".into(),
            fingerprint: Fingerprint {
                bytes: 1,
                head: "0000000000000000".into(),
            },
        }
    }

    /// `pack` written another way, for its controls: the poles swapped,
    /// in degrees, or with the ring unclamped.
    fn pack_wrong(caps: &Caps, shapes: [Option<PatchShape>; 2], how: &str) -> CapsUniform {
        let mut u = pack(caps, shapes).unwrap();
        match how {
            "swapped" => u.pole.swap(0, 1),
            "degrees" => {
                for (p, pole) in u.pole.iter_mut().zip(Pole::ALL) {
                    if let Some(c) = pole.of(caps) {
                        p.cap[0] = c.cap_deg as f32;
                    }
                }
            }
            _ => {
                for (p, pole) in u.pole.iter_mut().zip(Pole::ALL) {
                    if let Some(Cap {
                        mode: CapMode::Fill { ring_deg },
                        cap_deg,
                        ..
                    }) = pole.of(caps)
                    {
                        p.cap[3] = (cap_deg + ring_deg).to_radians() as f32;
                    }
                }
            }
        }
        u
    }

    #[test]
    fn pack_writes_each_poles_numbers_in_radians_nadir_first() {
        let caps = Caps {
            nadir: cap(CapMode::Fill { ring_deg: 3.0 }, 20.0, 0.0),
            zenith: cap(patch_mode(), 30.0, 90.0),
        };
        let shape = PatchShape {
            layer: 0,
            levels: 9,
            side: 256,
        };
        let shapes = [None, Some(shape)];
        // What each field must hold, from the caps' numbers by hand.
        let nadir = |u: &CapsUniform| {
            let p = u.pole[0];
            let r = |deg: f64| deg.to_radians() as f32;
            p.mode == [1, 0, 0, 0]
                && p.cap == [r(20.0), r(2.0), 20f64.to_radians().cos() as f32, r(23.0)]
                && p.turn == [1.0, 0.0, r(FILL_FOOTPRINT_DEG), 0.0]
                && p.shape == [0.0; 4]
        };
        let zenith = |u: &CapsUniform| {
            let p = u.pole[1];
            let r = |deg: f64| deg.to_radians() as f32;
            p.mode == [2, 0, 0, 0]
                && p.cap == [r(30.0), r(2.0), 30f64.to_radians().cos() as f32, 0.0]
                && p.turn[0].abs() < 1e-7
                && p.turn[1] == 1.0
                && p.shape == [0.0, 9.0, 256.0, 0.0]
        };
        let u = pack(&caps, shapes).unwrap();
        assert!(nadir(&u), "{:?}", u.pole[0]);
        assert!(zenith(&u), "{:?}", u.pole[1]);
        assert_eq!(size_of::<CapsUniform>(), 128);
        // A patch pole with no place in the texture is refused.
        assert!(pack(&caps, [None, None]).is_err());
        // Controls: the poles swapped, and degrees for radians.
        must_fail(
            "the poles swapped",
            nadir(&pack_wrong(&caps, shapes, "swapped")),
        );
        must_fail("degrees", nadir(&pack_wrong(&caps, shapes, "degrees")));
    }

    #[test]
    fn pack_clamps_the_ring_and_leaves_an_absent_pole_off() {
        let ring = |ring_deg: f64| {
            let caps = Caps {
                nadir: cap(CapMode::Fill { ring_deg }, 20.0, 0.0),
                zenith: None,
            };
            (caps.clone(), pack(&caps, [None, None]).unwrap())
        };
        let (_, low) = ring(-50.0);
        assert_eq!(low.pole[0].cap[3], 0.0);
        let (_, high) = ring(200.0);
        assert_eq!(high.pole[0].cap[3], std::f64::consts::PI as f32);
        let (_, mid) = ring(-20.0);
        assert_eq!(mid.pole[0].cap[3], 0.0);
        assert_eq!(low.pole[1], PoleUniform::default());
        assert_eq!(
            pack(&Caps::default(), [None, None]).unwrap(),
            CapsUniform::default()
        );
        // Control: unclamped, the ring runs past the pole.
        let (caps, _) = ring(-50.0);
        let wrong = pack_wrong(&caps, [None, None], "unclamped");
        must_fail("an unclamped ring", wrong.pole[0].cap[3] == 0.0);
    }

    #[test]
    fn a_spec_holds_its_layers_by_pole_and_keys_them() {
        let dir = Scratch::new("spec");
        let small = load_bytes(&dir, "s.png", &patch_png(2, 2, &grey_rgba()).unwrap()).unwrap();
        let big = patch_of_rgba(4, 4, &synth_free_rgba(4));
        let caps = Caps {
            nadir: cap(patch_mode(), 20.0, 0.0),
            zenith: cap(patch_mode(), 25.0, 0.0),
        };
        let spec = CapsSpec::new(&caps, [Some(Arc::new(small)), Some(Arc::new(big))]).unwrap();
        // Both at the larger side, in pole order, the smaller resampled.
        assert_eq!(spec.layers.len(), 2);
        assert!(
            spec.layers
                .iter()
                .all(|l| l.side() == 4 && l.levels().len() == 3)
        );
        assert_eq!(spec.uniform.pole[0].shape, [0.0, 3.0, 4.0, 0.0]);
        assert_eq!(spec.uniform.pole[1].shape, [1.0, 3.0, 4.0, 0.0]);
        assert!(!spec.is_off());
        let off = CapsSpec::new(&Caps::default(), [None, None]).unwrap();
        assert!(off.is_off());
        assert_ne!(off.key(), spec.key());
        // A patch pole needs its patch, and a fill takes none.
        assert!(CapsSpec::new(&caps, [None, None]).is_err());
        let fill = Caps {
            nadir: cap(CapMode::Fill { ring_deg: 2.0 }, 20.0, 0.0),
            zenith: None,
        };
        let p = Arc::new(patch_of_rgba(2, 2, &grey_rgba()));
        assert!(CapsSpec::new(&fill, [Some(p), None]).is_err());
        // The key moves with the numbers and the texels, not with a remake.
        let again = CapsSpec::new(&fill, [None, None]).unwrap();
        assert_eq!(
            again.key(),
            CapsSpec::new(&fill, [None, None]).unwrap().key()
        );
        let turned = Caps {
            nadir: cap(CapMode::Fill { ring_deg: 3.0 }, 20.0, 0.0),
            zenith: None,
        };
        assert_ne!(
            again.key(),
            CapsSpec::new(&turned, [None, None]).unwrap().key()
        );
    }

    #[test]
    fn a_non_square_patch_is_drawn_centred_in_a_clear_square() {
        // 4 × 2, opaque white: rows 1 and 2 of a 4 × 4 square.
        let patch = patch_of_rgba(4, 2, &[255; 4 * 2 * 4]);
        assert_eq!(patch.side(), 4);
        let alpha: Vec<f32> = texels(&patch).iter().map(|t| t[3]).collect();
        assert_eq!(
            alpha,
            [
                0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0
            ]
        );
    }
}
