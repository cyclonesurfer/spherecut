//! Frames into slots (M1 plan section 4.4): plane bytes into level 0,
//! deep planes through the ingest pass, then the mip chain, in one
//! submission per frame that never waits on the GPU. Planes already on
//! the GPU (slice 5b's DMA-BUF imports) take the same way, copied there,
//! and so do planes a copier put in a GPU buffer (path B). An 8-bit
//! plane's mips are a compute pass a level into a buffer and a copy, so
//! that nothing renders to it (DECISIONS D77); a deep plane's are a
//! render pass a level. A [`Columns`] view of a frame's columns, such as
//! a packed LRV's half, goes up as a frame of those columns alone would,
//! by copies only: through [`Uploader::upload_placed`]'s texture writes
//! or staging belt, and through [`Uploader::upload_from_buffer`] with
//! [`Columns::buffer_planes`]. [`Uploader::upload_imported`] refuses it,
//! its textures being the whole picture's.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use spherecut_core::video::{ColorInfo, PixelLayout, PlaneData, VideoPlanes};

use crate::color::Placement;
use crate::error::RenderError;
use crate::frame::{GpuFrame, PlaneTexture};
use crate::gpu::Gpu;
use crate::layouts;
use crate::plane::{PlaneFormat, PlaneShape, SlotShape};
use crate::timers::GpuTimers;
use crate::vkshare::{BufferPlane, PlaneRegion};

/// The ingest pass's uniform (`shaders/ingest.wgsl`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct IngestUniform {
    pub shift: u32,
    pub max_code: u32,
    pub _pad: [u32; 2],
}

/// How plane bytes reach the GPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UploadPath {
    /// `Queue::write_texture` from the frame's own memory: wgpu stages it
    /// in a buffer of its own per call. The default, and the baseline
    /// `bench_upload_5k7` measures.
    #[default]
    WriteTexture,
    /// A `wgpu::util::StagingBelt`: the rows copied into mapped chunks
    /// that are reused, then `copy_buffer_to_texture`. What the uploader
    /// switches to if the bench's trigger holds (DECISIONS D31).
    StagingBelt,
}

/// What one upload cost.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct UploadStats {
    /// The CPU time of [`Uploader::upload`]: copies, recording and the
    /// submit.
    pub cpu_ms: f32,
    /// Plane bytes copied.
    pub bytes: u64,
    /// The GPU time of the latest upload whose timestamps are back (not
    /// necessarily this one's): its ingest passes and mips, on either
    /// path (the belt's copies come before the span, as `write_texture`'s
    /// do). `None` without timestamps, or before any is back. Each
    /// reading is given once, here or by a later [`Uploader::poll`],
    /// never both: another thread's poll of the device can bring this
    /// upload's own back before the upload returns.
    pub gpu_ms: Option<f32>,
}

/// How [`Uploader::record_mips`] makes an 8-bit plane's levels. Only
/// tests ask for anything but `Compute`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EightBitMips {
    /// A compute pass a level into a buffer, then a copy into the level
    /// (DECISIONS D77).
    #[default]
    Compute,
    /// A render pass a level, as before D77, into a slot made by
    /// [`GpuFrame::renderable`]: the reference the compute pass is held
    /// to, and the old layout the upload bench's test of a step's own
    /// blocks runs on.
    RenderPass,
    /// The compute pass with each mean truncated, one code off wherever it
    /// rounds up: the control that holding it to the reference fails.
    Truncated,
}

/// The work-group size of `shaders/mips8.wgsl`'s `cs_mip8`: words of a
/// row across, rows down.
const MIP8_GROUP: (u32, u32) = (64, 4);

/// An integer texture a deep plane is uploaded into, with the ingest
/// pass's bind group for it.
#[derive(Debug)]
struct Scratch {
    format: wgpu::TextureFormat,
    size: (u32, u32),
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// The buffer the 8-bit mip pass writes a plane's levels into, one region
/// a level from level 1, each copied into its level once written.
#[derive(Debug)]
struct MipScratch {
    format: PlaneFormat,
    size: (u32, u32),
    buffer: wgpu::Buffer,
    regions: Vec<MipRegion>,
}

/// Where one level sits in a [`MipScratch`]: its rows, each padded to
/// `COPY_BYTES_PER_ROW_ALIGNMENT`, and the pass's bind group for exactly
/// them, from which the shader takes the row pitch.
#[derive(Debug)]
struct MipRegion {
    offset: u64,
    bytes_per_row: u32,
    size: (u32, u32),
    output: wgpu::BindGroup,
}

/// The pipelines and buffers that fill slots. One per upload thread.
#[derive(Debug)]
pub struct Uploader {
    path: UploadPath,
    /// One per plane index, since a frame's planes are all written before
    /// its passes run.
    scratch: Vec<Option<Scratch>>,
    ingest_uniform: wgpu::Buffer,
    ingest_layout: wgpu::BindGroupLayout,
    ingest: HashMap<PlaneFormat, wgpu::RenderPipeline>,
    /// The render pass a level: deep formats, and 8-bit ones only under
    /// [`EightBitMips::RenderPass`].
    mips: HashMap<PlaneFormat, wgpu::RenderPipeline>,
    /// The compute pass a level, for 8-bit formats.
    mips8: HashMap<PlaneFormat, wgpu::ComputePipeline>,
    mip_output: wgpu::BindGroupLayout,
    /// For the buffers of `mip_scratch`.
    device: wgpu::Device,
    /// One per plane index, made or remade to fit when the mips are
    /// recorded, which takes `&self`.
    mip_scratch: Mutex<Vec<Option<MipScratch>>>,
    eight_bit: EightBitMips,
    belt: Option<wgpu::util::StagingBelt>,
    timers: Option<GpuTimers>,
}

impl Uploader {
    pub fn new(gpu: &Gpu) -> Uploader {
        Self::with_path(gpu, UploadPath::default())
    }

    pub fn with_path(gpu: &Gpu, path: UploadPath) -> Uploader {
        Self::with_eight_bit_mips(gpu, path, EightBitMips::default())
    }

    /// An uploader on `path` whose 8-bit mips are made as `eight_bit`
    /// says, for tests only: the one that holds the compute pass to the
    /// render passes it replaced, and the upload bench's test of a step's
    /// own blocks.
    #[doc(hidden)]
    pub fn with_eight_bit_mips(gpu: &Gpu, path: UploadPath, eight_bit: EightBitMips) -> Uploader {
        let device = &gpu.device;
        let ingest_layout = layouts::ingest_input(device);
        let mip_layout = layouts::mip_input(device);
        let mip_output = layouts::mip_output(device);
        let ingest_module = layouts::module(device, "ingest", layouts::INGEST_WGSL);
        let mips_module = layouts::module(device, "mips", layouts::MIPS_WGSL);
        let mips8_module = layouts::module(device, "mips8", layouts::MIPS8_WGSL);
        let ingest = [PlaneFormat::R16F, PlaneFormat::Rg16F]
            .into_iter()
            .map(|f| {
                let p = layouts::fullscreen_pipeline(
                    device,
                    "ingest",
                    &ingest_module,
                    "fs_ingest",
                    &[],
                    &[&ingest_layout],
                    f.texture(),
                );
                (f, p)
            })
            .collect();
        let mips = PlaneFormat::ALL
            .into_iter()
            .filter(|f| f.is_deep() || eight_bit == EightBitMips::RenderPass)
            .map(|f| {
                let f16 = if f.is_deep() { 1.0 } else { 0.0 };
                let p = layouts::fullscreen_pipeline(
                    device,
                    "mips",
                    &mips_module,
                    "fs_mip",
                    &[("F16_TARGET", f16)],
                    &[&mip_layout],
                    f.texture(),
                );
                (f, p)
            })
            .collect();
        let mips8_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mips8"),
            bind_group_layouts: &[Some(&mip_layout), Some(&mip_output)],
            immediate_size: 0,
        });
        let truncate = if eight_bit == EightBitMips::Truncated {
            1.0
        } else {
            0.0
        };
        let mips8 = [PlaneFormat::R8, PlaneFormat::Rg8]
            .into_iter()
            .map(|f| {
                let constants = [
                    ("COMPONENTS", f64::from(f.components())),
                    ("TRUNCATE", truncate),
                ];
                let p = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("mips8"),
                    layout: Some(&mips8_layout),
                    module: &mips8_module,
                    entry_point: Some("cs_mip8"),
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &constants,
                        ..Default::default()
                    },
                    cache: None,
                });
                (f, p)
            })
            .collect();
        let ingest_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ingest uniform"),
            size: size_of::<IngestUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        // 64 MiB chunks: a 10-bit 8K plane pair fits one.
        let belt = (path == UploadPath::StagingBelt)
            .then(|| wgpu::util::StagingBelt::new(device.clone(), 64 << 20));
        Uploader {
            path,
            scratch: Vec::new(),
            ingest_uniform,
            ingest_layout,
            ingest,
            mips,
            mips8,
            mip_output,
            device: device.clone(),
            mip_scratch: Mutex::new(Vec::new()),
            eight_bit,
            belt,
            timers: GpuTimers::new(gpu, "upload"),
        }
    }

    pub fn path(&self) -> UploadPath {
        self.path
    }

    /// Uploads `frame`, a picture of the whole sphere, into `slot`.
    pub fn upload(
        &mut self,
        gpu: &Gpu,
        frame: &dyn VideoPlanes,
        slot: &GpuFrame,
    ) -> Result<UploadStats, RenderError> {
        self.upload_placed(gpu, frame, &Placement::FULL, slot)
    }

    /// Copies `frame`'s planes into `slot`, records the ingest and mip
    /// passes, and submits them once. Never waits on the GPU. Of a stereo
    /// frame only the shown eye is copied, so `slot` is made for
    /// [`Placement::shown`]'s size. `slot` must be one nothing draws from
    /// until the submission (slice 5's slots are reused only when no draw
    /// holds them; wgpu orders this submission after every earlier one
    /// that sampled the slot).
    pub fn upload_placed(
        &mut self,
        gpu: &Gpu,
        frame: &dyn VideoPlanes,
        placement: &Placement,
        slot: &GpuFrame,
    ) -> Result<UploadStats, RenderError> {
        let start = Instant::now();
        let (whole, shape) = shapes(gpu, frame, placement, slot)?;
        // Every plane is checked, whole, before any is written, so a bad
        // frame leaves the slot as it was. What is copied is the shown
        // part's rows, from the top-left corner.
        let planes = shape
            .planes
            .iter()
            .zip(&whole.planes)
            .enumerate()
            .map(|(i, (p, w))| {
                let data = frame.plane(i).ok_or_else(|| {
                    RenderError::Invalid(format!("{} has no plane {i}", frame.layout().name))
                })?;
                let bpt = p.format.bytes_per_texel() as usize;
                check_plane(&data, w.size, w.size.0 as usize * bpt, i)?;
                Ok((data, p.size.0 as usize * bpt))
            })
            .collect::<Result<Vec<_>, RenderError>>()?;
        let device = &gpu.device;
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("upload"),
        });
        let mut bytes = 0u64;
        self.write_ingest_uniform(gpu, &shape);
        // The planes first: deep ones into their scratch textures. Then
        // the GPU's own work, timed: the ingest passes and the mips.
        for (i, (p, (data, row))) in shape.planes.iter().zip(&planes).enumerate() {
            bytes += (row * p.size.1 as usize) as u64;
            let texture = if p.format.is_deep() {
                self.scratch_for(gpu, i, p.format, p.size).texture.clone()
            } else {
                slot.planes[i].texture.clone()
            };
            self.write_plane(gpu, &mut enc, data, *row, &texture, p.size)?;
        }
        let span = self.timers.as_mut().and_then(|t| t.begin(&mut enc));
        for (i, p) in shape.planes.iter().enumerate() {
            if let Some(Some(scratch)) = self.scratch.get(i).filter(|_| p.format.is_deep()) {
                let input = &scratch.bind_group;
                self.record_ingest(&mut enc, p.format, input, &slot.planes[i].levels[0]);
            }
        }
        self.record_mips(&mut enc, slot);
        if let (Some(t), Some(span)) = (self.timers.as_mut(), span) {
            t.end(&mut enc, span);
        }
        // The frame's own depth, with the slot's mip counts.
        slot.set_source(gpu, shape.bit_depth, frame.color(), placement);
        if let Some(belt) = self.belt.as_mut() {
            belt.finish_and_recall_on_submit(&enc);
        }
        // Not while the UI presents (D41).
        gpu.submit_gate().wait();
        gpu.queue.submit([enc.finish()]);
        Ok(UploadStats {
            cpu_ms: start.elapsed().as_secs_f32() * 1e3,
            bytes,
            gpu_ms: self.timers.as_mut().and_then(GpuTimers::poll),
        })
    }

    /// Fills `slot` from planes already on the GPU, one texture a plane in
    /// [`dmabuf::imported_format`](crate::dmabuf::imported_format) at the
    /// frame's whole plane sizes, with [`dmabuf::USAGE`](crate::dmabuf::USAGE):
    /// a DMA-BUF import, or any texture made so. An 8-bit plane's shown
    /// part is copied into level 0, a deep one goes through the ingest
    /// pass; then the mips, all in one submission, as
    /// [`upload_placed`](Self::upload_placed) does from bytes. `frame`
    /// gives the layout, size and colour; its bytes aren't read. The GPU
    /// time covers the copies too, since they replace the CPU's. Never
    /// waits on the GPU; the planes must stay as they are until it is
    /// done (`Queue::on_submitted_work_done`).
    pub fn upload_imported(
        &mut self,
        gpu: &Gpu,
        frame: &dyn VideoPlanes,
        planes: &[wgpu::Texture],
        placement: &Placement,
        slot: &GpuFrame,
    ) -> Result<UploadStats, RenderError> {
        let start = Instant::now();
        let (whole, shape) = shapes(gpu, frame, placement, slot)?;
        if planes.len() != whole.planes.len() {
            return Err(RenderError::Invalid(format!(
                "{} textures for {}'s {} planes",
                planes.len(),
                frame.layout().name,
                whole.planes.len()
            )));
        }
        for (i, (t, w)) in planes.iter().zip(&whole.planes).enumerate() {
            let want = crate::dmabuf::imported_format(w.format);
            let size = (t.width(), t.height());
            if t.format() != want
                || size != w.size
                || t.mip_level_count() != 1
                || t.sample_count() != 1
                || t.depth_or_array_layers() != 1
                || !t.usage().contains(crate::dmabuf::USAGE)
            {
                return Err(RenderError::Invalid(format!(
                    "plane {i}'s texture is {:?} {}x{}, where {want:?} {}x{} with {:?} is wanted",
                    t.format(),
                    size.0,
                    size.1,
                    w.size.0,
                    w.size.1,
                    crate::dmabuf::USAGE
                )));
            }
        }
        let device = &gpu.device;
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("upload imported"),
        });
        self.write_ingest_uniform(gpu, &shape);
        let span = self.timers.as_mut().and_then(|t| t.begin(&mut enc));
        for (i, (p, t)) in shape.planes.iter().zip(planes).enumerate() {
            let target = &slot.planes[i];
            if p.format.is_deep() {
                let view = t.create_view(&wgpu::TextureViewDescriptor::default());
                let input = self.ingest_bind_group(gpu, &view);
                self.record_ingest(&mut enc, p.format, &input, &target.levels[0]);
            } else {
                enc.copy_texture_to_texture(
                    t.as_image_copy(),
                    target.texture.as_image_copy(),
                    wgpu::Extent3d {
                        width: p.size.0,
                        height: p.size.1,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        self.record_mips(&mut enc, slot);
        if let (Some(t), Some(span)) = (self.timers.as_mut(), span) {
            t.end(&mut enc, span);
        }
        slot.set_source(gpu, shape.bit_depth, frame.color(), placement);
        gpu.submit_gate().wait();
        gpu.queue.submit([enc.finish()]);
        Ok(UploadStats {
            cpu_ms: start.elapsed().as_secs_f32() * 1e3,
            bytes: 0,
            gpu_ms: self.timers.as_mut().and_then(GpuTimers::poll),
        })
    }

    /// Fills `slot` from planes already in a GPU buffer, laid out as
    /// `planes` say (slice 5b's path B: a [`Copier`](crate::vkshare::Copier)
    /// copied the decoder's picture there, each plane the shown part, from
    /// the top-left corner). The rest is the copy path's: an 8-bit plane
    /// into level 0, a deep one into its scratch texture and the ingest
    /// pass, then the mips, in one submission. `frame` gives the layout,
    /// size and colour; its bytes aren't read. The GPU time covers the
    /// copies too. Never waits on the GPU; `buffer` must stay as it is
    /// until it is done (`Queue::on_submitted_work_done`). Each plane must
    /// end inside `buffer` by wgpu's own rule for a buffer-to-texture
    /// copy, offset + bytes per row × (height − 1) + one row of texels, its
    /// offset a multiple of its bytes per texel, so that a [`Columns`]
    /// view's right half, whose planes start a half's width into the
    /// copy's rows, fits the buffer the whole picture was copied into.
    pub fn upload_from_buffer(
        &mut self,
        gpu: &Gpu,
        frame: &dyn VideoPlanes,
        buffer: &wgpu::Buffer,
        planes: &[BufferPlane],
        placement: &Placement,
        slot: &GpuFrame,
    ) -> Result<UploadStats, RenderError> {
        let start = Instant::now();
        let (_, shape) = shapes(gpu, frame, placement, slot)?;
        if planes.len() != shape.planes.len() {
            return Err(RenderError::Invalid(format!(
                "{} buffer planes for {}'s {} planes",
                planes.len(),
                frame.layout().name,
                shape.planes.len()
            )));
        }
        for (i, (b, p)) in planes.iter().zip(&shape.planes).enumerate() {
            let row = u64::from(p.size.0) * u64::from(p.format.bytes_per_texel());
            if b.size != p.size
                || b.bytes_per_texel != p.format.bytes_per_texel()
                || u64::from(b.bytes_per_row) < row
                || b.bytes_per_row % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT != 0
                || !buffer_plane_fits(b, buffer.size())
            {
                return Err(RenderError::Invalid(format!(
                    "buffer plane {i} is {}x{} at {} with {}-byte rows in {} bytes, for a \
                     {}x{} plane of {row}-byte rows",
                    b.size.0,
                    b.size.1,
                    b.offset,
                    b.bytes_per_row,
                    buffer.size(),
                    p.size.0,
                    p.size.1
                )));
            }
        }
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("upload from buffer"),
            });
        self.write_ingest_uniform(gpu, &shape);
        let span = self.timers.as_mut().and_then(|t| t.begin(&mut enc));
        for (i, (p, b)) in shape.planes.iter().zip(planes).enumerate() {
            let texture = if p.format.is_deep() {
                self.scratch_for(gpu, i, p.format, p.size).texture.clone()
            } else {
                slot.planes[i].texture.clone()
            };
            enc.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: b.offset,
                        bytes_per_row: Some(b.bytes_per_row),
                        rows_per_image: Some(p.size.1),
                    },
                },
                texture.as_image_copy(),
                wgpu::Extent3d {
                    width: p.size.0,
                    height: p.size.1,
                    depth_or_array_layers: 1,
                },
            );
        }
        for (i, p) in shape.planes.iter().enumerate() {
            if let Some(Some(scratch)) = self.scratch.get(i).filter(|_| p.format.is_deep()) {
                let input = &scratch.bind_group;
                self.record_ingest(&mut enc, p.format, input, &slot.planes[i].levels[0]);
            }
        }
        self.record_mips(&mut enc, slot);
        if let (Some(t), Some(span)) = (self.timers.as_mut(), span) {
            t.end(&mut enc, span);
        }
        slot.set_source(gpu, shape.bit_depth, frame.color(), placement);
        gpu.submit_gate().wait();
        gpu.queue.submit([enc.finish()]);
        Ok(UploadStats {
            cpu_ms: start.elapsed().as_secs_f32() * 1e3,
            bytes: 0,
            gpu_ms: self.timers.as_mut().and_then(GpuTimers::poll),
        })
    }

    /// Runs map callbacks (the timers' read-backs, the belt's chunks)
    /// without waiting, and gives the GPU time read since the last call,
    /// if any. On a lost device it reads nothing more. A reading an
    /// upload's [`UploadStats::gpu_ms`] gave is not given again here.
    pub fn poll(&mut self, gpu: &Gpu) -> Option<f32> {
        if gpu.is_lost() {
            return None;
        }
        self.timers.as_mut().and_then(GpuTimers::poll)
    }

    /// Records the mip chain of every plane of `slot` from its level 0:
    /// what an upload ends with, and what a frame that filled level 0 on
    /// the GPU needs (see [`GpuFrame`]). A deep plane's levels are a render
    /// pass each; an 8-bit plane's a compute pass each, into a buffer of
    /// this uploader's, and a copy from it into the level (D77).
    pub fn record_mips(&self, enc: &mut wgpu::CommandEncoder, slot: &GpuFrame) {
        for (i, (p, shape)) in slot.planes.iter().zip(&slot.shape().planes).enumerate() {
            if !shape.format.is_deep() && self.eight_bit != EightBitMips::RenderPass {
                self.record_mips8(enc, i, p, shape);
                continue;
            }
            let Some(pipeline) = self.mips.get(&shape.format) else {
                continue;
            };
            for (target, input) in p.levels[1..].iter().zip(&p.mip_inputs) {
                let mut pass = layouts::fullscreen_pass(enc, "mip", target);
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, input, &[]);
                pass.draw(0..3, 0..1);
            }
        }
    }

    /// Levels 1 and on of 8-bit plane `i`, `plane`, each from the one
    /// above: the compute pass into the level's region of the plane's
    /// [`MipScratch`], then the region copied into the level, which the
    /// next level's pass reads.
    fn record_mips8(
        &self,
        enc: &mut wgpu::CommandEncoder,
        i: usize,
        plane: &PlaneTexture,
        shape: &PlaneShape,
    ) {
        if shape.levels < 2 {
            return;
        }
        let Some(pipeline) = self.mips8.get(&shape.format) else {
            return;
        };
        let mut all = self
            .mip_scratch
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if all.len() <= i {
            all.resize_with(i + 1, || None);
        }
        let fits = matches!(&all[i], Some(s) if s.format == shape.format
            && s.size == shape.size
            && s.regions.len() + 1 >= shape.levels as usize);
        if !fits {
            all[i] = Some(self.mip_scratch(shape));
        }
        let Some(scratch) = &all[i] else {
            unreachable!("made just above");
        };
        for (l, (region, input)) in scratch.regions.iter().zip(&plane.mip_inputs).enumerate() {
            let (w, h) = region.size;
            let words = (w * shape.format.components()).div_ceil(4);
            {
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("mip"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, input, &[]);
                pass.set_bind_group(1, &region.output, &[]);
                pass.dispatch_workgroups(words.div_ceil(MIP8_GROUP.0), h.div_ceil(MIP8_GROUP.1), 1);
            }
            enc.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer: &scratch.buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: region.offset,
                        bytes_per_row: Some(region.bytes_per_row),
                        rows_per_image: Some(h),
                    },
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &plane.texture,
                    mip_level: l as u32 + 1,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// A [`MipScratch`] for an 8-bit plane of `shape`: a region for each
    /// of its levels from 1, one after another, every offset a multiple
    /// of 256 bytes, as both a copy and a storage binding take it.
    fn mip_scratch(&self, shape: &PlaneShape) -> MipScratch {
        let device = &self.device;
        let bpt = shape.format.bytes_per_texel();
        let mut offset = 0u64;
        let mut layout = Vec::new();
        for l in 1..shape.levels {
            let size = ((shape.size.0 >> l).max(1), (shape.size.1 >> l).max(1));
            let bytes_per_row = (size.0 * bpt).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
            layout.push((offset, bytes_per_row, size));
            offset += u64::from(bytes_per_row) * u64::from(size.1);
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mip scratch"),
            size: offset.max(4),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let regions = layout
            .into_iter()
            .map(|(offset, bytes_per_row, size)| {
                let bytes = u64::from(bytes_per_row) * u64::from(size.1);
                let output = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("mip output"),
                    layout: &self.mip_output,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &buffer,
                            offset,
                            size: wgpu::BufferSize::new(bytes),
                        }),
                    }],
                });
                MipRegion {
                    offset,
                    bytes_per_row,
                    size,
                    output,
                }
            })
            .collect();
        MipScratch {
            format: shape.format,
            size: shape.size,
            buffer,
            regions,
        }
    }

    /// The ingest pass from `input` (integers of a deep plane, and the
    /// uniform) into `target`, a level 0 of `format`.
    fn record_ingest(
        &self,
        enc: &mut wgpu::CommandEncoder,
        format: PlaneFormat,
        input: &wgpu::BindGroup,
        target: &wgpu::TextureView,
    ) {
        let Some(pipeline) = self.ingest.get(&format) else {
            return;
        };
        let mut pass = layouts::fullscreen_pass(enc, "ingest", target);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, input, &[]);
        pass.draw(0..3, 0..1);
    }

    /// The ingest uniform for `shape`'s depth and alignment, when it has a
    /// deep plane.
    fn write_ingest_uniform(&self, gpu: &Gpu, shape: &SlotShape) {
        if !shape.planes.iter().any(|p| p.format.is_deep()) {
            return;
        }
        let uniform = IngestUniform {
            shift: if shape.msb_aligned {
                16 - u32::from(shape.bit_depth)
            } else {
                0
            },
            max_code: (1u32 << shape.bit_depth) - 1,
            _pad: [0; 2],
        };
        gpu.queue
            .write_buffer(&self.ingest_uniform, 0, bytemuck::bytes_of(&uniform));
    }

    /// The ingest pass's input: `view` of a deep plane's integers, and the
    /// uniform.
    fn ingest_bind_group(&self, gpu: &Gpu, view: &wgpu::TextureView) -> wgpu::BindGroup {
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ingest input"),
            layout: &self.ingest_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: self.ingest_uniform.as_entire_binding(),
                },
            ],
        })
    }

    /// The scratch texture for plane `i`, made or remade to fit.
    fn scratch_for(
        &mut self,
        gpu: &Gpu,
        i: usize,
        format: PlaneFormat,
        size: (u32, u32),
    ) -> &Scratch {
        let Some(want) = format.scratch() else {
            unreachable!("only deep planes have scratch textures");
        };
        if self.scratch.len() <= i {
            self.scratch.resize_with(i + 1, || None);
        }
        let fits = matches!(&self.scratch[i], Some(s) if s.format == want && s.size == size);
        if !fits {
            let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ingest scratch"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: want,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = self.ingest_bind_group(gpu, &view);
            self.scratch[i] = Some(Scratch {
                format: want,
                size,
                texture,
                bind_group,
            });
        }
        match &self.scratch[i] {
            Some(s) => s,
            None => unreachable!("made just above"),
        }
    }

    /// Plane bytes into level 0 of `texture`, by this uploader's path.
    fn write_plane(
        &mut self,
        gpu: &Gpu,
        enc: &mut wgpu::CommandEncoder,
        data: &PlaneData<'_>,
        row: usize,
        texture: &wgpu::Texture,
        size: (u32, u32),
    ) -> Result<(), RenderError> {
        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let dest = wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        };
        match self.belt.as_mut() {
            None => {
                // Rows `stride` apart; the last may end without padding,
                // which wgpu accepts.
                let len = data.stride * (size.1 as usize - 1) + row;
                gpu.queue.write_texture(
                    dest,
                    &data.bytes[..len],
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(data.stride as u32),
                        rows_per_image: None,
                    },
                    extent,
                );
            }
            Some(belt) => {
                let pitch = row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize);
                let total = (pitch * size.1 as usize).next_multiple_of(4) as u64;
                let Some(total) = wgpu::BufferSize::new(total) else {
                    return Err(RenderError::Invalid("an empty plane".into()));
                };
                let align = wgpu::BufferSize::new(256).unwrap_or(wgpu::BufferSize::MIN);
                let slice = belt.allocate(total, align);
                let offset = slice.offset();
                let buffer = slice.buffer().clone();
                let mut mapped = slice
                    .get_mapped_range_mut()
                    .map_err(|e| RenderError::Device(format!("mapping the staging belt: {e}")))?;
                if data.stride == pitch {
                    let n = pitch * (size.1 as usize - 1) + row;
                    mapped.slice(..n).copy_from_slice(&data.bytes[..n]);
                } else {
                    for y in 0..size.1 as usize {
                        let src = &data.bytes[y * data.stride..y * data.stride + row];
                        mapped
                            .slice(y * pitch..y * pitch + row)
                            .copy_from_slice(src);
                    }
                }
                drop(mapped);
                enc.copy_buffer_to_texture(
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset,
                            bytes_per_row: Some(pitch as u32),
                            rows_per_image: None,
                        },
                    },
                    dest,
                    extent,
                );
            }
        }
        Ok(())
    }
}

/// `frame`'s shape whole and as `placement` shows it, after checking the
/// device (which polls it too, running map callbacks: the belt's chunks
/// and the timers' read-backs) and that the shown part fits `slot`.
/// What a [`Copier`](crate::vkshare::Copier) copies of `frame` for
/// `placement`, plane by plane: the shown part from the top-left corner,
/// as [`Uploader::upload_from_buffer`] takes it.
pub fn shown_regions(
    frame: &dyn VideoPlanes,
    placement: &Placement,
) -> Result<Vec<PlaneRegion>, RenderError> {
    let shape = SlotShape::of(frame.layout(), placement.shown(frame.size()))?;
    Ok(shape
        .planes
        .iter()
        .map(|p| PlaneRegion {
            bytes_per_texel: p.format.bytes_per_texel(),
            size: p.size,
        })
        .collect())
}

/// A view of a frame's columns `x0` to `x0 + width`, as a frame of its
/// own: the packed LRV's half (M3 plan 15, D71). Each plane starts at its
/// first column (`x0` shifted by the plane's subsampling, times its bytes
/// per sample position), with the frame's stride; `dmabuf` and `vulkan`
/// are `None`.
#[derive(Debug, Clone, Copy)]
pub struct Columns<'a> {
    /// The frame viewed.
    frame: &'a dyn VideoPlanes,
    /// The first column, in pixels.
    x0: u32,
    /// The width, in pixels.
    width: u32,
}

impl<'a> Columns<'a> {
    /// The view of `frame`'s columns `x0` to `x0 + width` (M3 plan 15,
    /// D71): [`RenderError::Invalid`] ("invalid_input") for a width of 0,
    /// `x0 + width` past the picture, or `x0` or `width` not a multiple of
    /// the layout's largest horizontal subsampling (2 under 4:2:0 and
    /// 4:2:2). It reads only [`VideoPlanes::layout`] and
    /// [`VideoPlanes::size`], so that a picture still on the device is
    /// viewed the same way.
    pub fn new(
        frame: &'a dyn VideoPlanes,
        x0: u32,
        width: u32,
    ) -> Result<Columns<'a>, RenderError> {
        let layout = frame.layout();
        let picture = frame.size().0;
        let step = layout
            .planes
            .iter()
            .map(|p| 1u32 << p.log2_sub.0.min(31))
            .max()
            .unwrap_or(1);
        let why = if width == 0 {
            Some("its width is 0".to_owned())
        } else if x0.checked_add(width).is_none_or(|end| end > picture) {
            Some("it ends past the picture".to_owned())
        } else if !x0.is_multiple_of(step) || !width.is_multiple_of(step) {
            Some(format!(
                "its first column and width must be multiples of {step}, the layout's \
                 subsampling across"
            ))
        } else {
            None
        };
        match why {
            Some(why) => Err(RenderError::Invalid(format!(
                "columns from x0 {x0}, {width} wide, of a {picture}-wide {} picture: {why}",
                layout.name
            ))),
            None => Ok(Columns { frame, x0, width }),
        }
    }

    /// The frame viewed.
    pub fn frame(&self) -> &'a dyn VideoPlanes {
        self.frame
    }

    /// The view's first column, in pixels.
    pub fn x0(&self) -> u32 {
        self.x0
    }

    /// The view's width, in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The Copier's planes of the whole picture (`copied.planes`), moved
    /// to the view's first column and cut to its size: path B's planes
    /// for [`Uploader::upload_from_buffer`] (M3 plan 15, D71). It reads no
    /// buffer and touches no device. [`RenderError::Invalid`] unless
    /// `planes` are as many as the layout's and each is its plane's size
    /// in the whole picture.
    pub fn buffer_planes(&self, planes: &[BufferPlane]) -> Result<Vec<BufferPlane>, RenderError> {
        let layout = self.frame.layout();
        let (w, h) = self.frame.size();
        if planes.len() != layout.planes.len() {
            return Err(RenderError::Invalid(format!(
                "{} buffer planes for {}'s {} planes",
                planes.len(),
                layout.name,
                layout.planes.len()
            )));
        }
        layout
            .planes
            .iter()
            .zip(planes)
            .enumerate()
            .map(|(i, (desc, b))| {
                let whole = desc.size(w, h);
                if b.size != whole {
                    return Err(RenderError::Invalid(format!(
                        "buffer plane {i} is {}x{}, not the whole picture's {}x{}",
                        b.size.0, b.size.1, whole.0, whole.1
                    )));
                }
                let col0 = self.x0 >> desc.log2_sub.0.min(31);
                Ok(BufferPlane {
                    offset: b.offset + u64::from(col0) * u64::from(b.bytes_per_texel),
                    size: desc.size(self.width, h),
                    ..*b
                })
            })
            .collect()
    }
}

/// The frame's layout and color, the view's size, and each plane's bytes
/// from the view's first column at the frame's stride.
impl VideoPlanes for Columns<'_> {
    fn layout(&self) -> &PixelLayout {
        self.frame.layout()
    }

    fn size(&self) -> (u32, u32) {
        (self.width, self.frame.size().1)
    }

    fn plane(&self, index: usize) -> Option<PlaneData<'_>> {
        let desc = self.frame.layout().planes.get(index)?;
        let p = self.frame.plane(index)?;
        let col0 = self.x0 >> desc.log2_sub.0.min(31);
        Some(PlaneData {
            bytes: p.bytes.get(desc.row_bytes(col0)..)?,
            stride: p.stride,
            width: desc.size(self.width, self.frame.size().1).0,
            height: p.height,
        })
    }

    fn color(&self) -> &ColorInfo {
        self.frame.color()
    }
}

fn shapes(
    gpu: &Gpu,
    frame: &dyn VideoPlanes,
    placement: &Placement,
    slot: &GpuFrame,
) -> Result<(SlotShape, SlotShape), RenderError> {
    gpu.check()?;
    let whole = SlotShape::of(frame.layout(), frame.size())?;
    let shape = SlotShape::of(frame.layout(), placement.shown(frame.size()))?;
    if !slot.shape().fits(&shape) {
        return Err(RenderError::WrongSlot {
            got: shape.describe(),
            slot: slot.shape().describe(),
        });
    }
    Ok((whole, shape))
}

/// `Invalid` unless plane `i` holds `size.1` rows of `row` bytes.
fn check_plane(
    data: &PlaneData<'_>,
    size: (u32, u32),
    row: usize,
    i: usize,
) -> Result<(), RenderError> {
    let need = data
        .stride
        .checked_mul(size.1 as usize - 1)
        .and_then(|n| n.checked_add(row));
    if (data.width, data.height) != size
        || data.stride < row
        || need.is_none_or(|n| n > data.bytes.len())
    {
        return Err(RenderError::Invalid(format!(
            "plane {i} is {}x{} in {} bytes with rows {} apart, where {}x{} of {row}-byte rows are wanted",
            data.width,
            data.height,
            data.bytes.len(),
            data.stride,
            size.0,
            size.1
        )));
    }
    if u32::try_from(data.stride).is_err() {
        return Err(RenderError::Invalid(format!(
            "plane {i}'s rows are too far apart"
        )));
    }
    Ok(())
}

/// Whether buffer plane `b` lies inside a buffer of `size` bytes as wgpu
/// reads it for a copy into a texture: its offset a multiple of its bytes
/// per texel, and offset + bytes per row × (height − 1) + one row of
/// texels within `size`, since the last row needs only its texels. A plane
/// of no rows, or of no bytes a texel, is refused, and so is an end past
/// `u64`.
fn buffer_plane_fits(b: &BufferPlane, size: u64) -> bool {
    let texel = u64::from(b.bytes_per_texel);
    if texel == 0 || !b.offset.is_multiple_of(texel) {
        return false;
    }
    let Some(rows_before) = b.size.1.checked_sub(1) else {
        return false;
    };
    u64::from(b.bytes_per_row)
        .checked_mul(u64::from(rows_before))
        .and_then(|n| n.checked_add(u64::from(b.size.0).checked_mul(texel)?))
        .and_then(|n| n.checked_add(b.offset))
        .is_some_and(|end| end <= size)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use proptest::prelude::*;
    use proptest::test_runner::TestCaseError;
    use spherecut_core::video::{
        Assumed, ChromaSiting, ColorCodes, ColorFamily, Matrix, PlaneDesc, Primaries, Range,
        SampleBytes, Transfer,
    };
    use spherecut_testkit::control::must_fail;

    use super::*;
    use crate::vkshare;

    /// How many cases a property runs: `PROPTEST_CASES`, or 256.
    fn cases() -> u32 {
        std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(256)
    }

    /// The config the property below runs under: [`cases`] cases, with
    /// proptest's own failure persistence, which names this source file.
    fn config() -> ProptestConfig {
        ProptestConfig {
            cases: cases(),
            ..ProptestConfig::default()
        }
    }

    /// A 4:2:0 layout of a luma plane and either one interleaved chroma
    /// plane (`semi`) or two, of `bytes` a sample.
    fn four_two_zero(name: &str, semi: bool, bytes: SampleBytes, depth: u8) -> PixelLayout {
        let plane = |components, log2_sub| PlaneDesc {
            components,
            bytes,
            log2_sub,
        };
        let planes = if semi {
            vec![plane(1, (0, 0)), plane(2, (1, 1))]
        } else {
            vec![plane(1, (0, 0)), plane(1, (1, 1)), plane(1, (1, 1))]
        };
        PixelLayout {
            name: name.into(),
            planes,
            family: ColorFamily::Yuv,
            bit_depth: depth,
            msb_aligned: depth > 8 && semi,
        }
    }

    /// I422: a luma plane and two chroma planes of one byte a sample,
    /// each half its width and its whole height, so that its subsampling
    /// across (2) and down (1) differ.
    fn four_two_two() -> PixelLayout {
        let plane = |log2_sub| PlaneDesc {
            components: 1,
            bytes: SampleBytes::One,
            log2_sub,
        };
        PixelLayout {
            name: "yuv422p".into(),
            planes: vec![plane((0, 0)), plane((1, 0)), plane((1, 0))],
            family: ColorFamily::Yuv,
            bit_depth: 8,
            msb_aligned: false,
        }
    }

    /// The four layouts the property draws: NV12, I420 and P010, and
    /// I422, the one whose subsampling across and down differ, so that a
    /// step or a first column taken from the subsampling down fails.
    fn layouts() -> [PixelLayout; 4] {
        [
            four_two_zero("nv12", true, SampleBytes::One, 8),
            four_two_zero("yuv420p", false, SampleBytes::One, 8),
            four_two_zero("p010le", true, SampleBytes::Two, 10),
            four_two_two(),
        ]
    }

    /// A frame that owns its planes: each one's bytes, stride and size in
    /// sample positions, as `VideoPlanes` hands them out.
    #[derive(Debug, Clone)]
    struct TestFrame {
        layout: PixelLayout,
        size: (u32, u32),
        planes: Vec<(Vec<u8>, usize, (u32, u32))>,
        color: ColorInfo,
    }

    impl VideoPlanes for TestFrame {
        fn layout(&self) -> &PixelLayout {
            &self.layout
        }

        fn size(&self) -> (u32, u32) {
            self.size
        }

        fn plane(&self, index: usize) -> Option<PlaneData<'_>> {
            self.planes
                .get(index)
                .map(|(bytes, stride, (width, height))| PlaneData {
                    bytes,
                    stride: *stride,
                    width: *width,
                    height: *height,
                })
        }

        fn color(&self) -> &ColorInfo {
            &self.color
        }
    }

    /// A colour no default would give, so that a view showing another
    /// frame's colour shows.
    fn color() -> ColorInfo {
        ColorInfo {
            codes: ColorCodes::UNSPECIFIED,
            range: Range::Full,
            matrix: Matrix::Bt601,
            transfer: Transfer::Sdr,
            primaries: Primaries::Bt709,
            siting: ChromaSiting::Center,
            assumed: Assumed::default(),
        }
    }

    /// A `layout` frame of `size` with every byte from `seed`, each row
    /// `pad` bytes longer than it needs be but the last, which ends with
    /// its samples.
    fn noise(layout: &PixelLayout, size: (u32, u32), pad: usize, seed: u64) -> TestFrame {
        let mut state = seed | 1;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        };
        let planes = layout
            .planes
            .iter()
            .map(|desc| {
                let (w, h) = desc.size(size.0, size.1);
                let row = desc.row_bytes(w);
                let stride = row + pad;
                let bytes = (0..stride * (h as usize - 1) + row)
                    .map(|_| next())
                    .collect();
                (bytes, stride, (w, h))
            })
            .collect();
        TestFrame {
            layout: layout.clone(),
            size,
            planes,
            color: color(),
        }
    }

    /// `frame`'s columns `x0` to `x0 + width`, copied sample by sample:
    /// a plane's sample position c′ is the frame's at
    /// `(x0 + (c′ << sx)) >> sx` for the plane's horizontal subsampling
    /// `sx`, every row, with no padding.
    fn cut_out(frame: &dyn VideoPlanes, x0: u32, width: u32) -> TestFrame {
        let layout = frame.layout().clone();
        let height = frame.size().1;
        let planes = layout
            .planes
            .iter()
            .enumerate()
            .map(|(i, desc)| {
                let src = frame.plane(i).unwrap();
                let sx = u32::from(desc.log2_sub.0);
                let (w, h) = desc.size(width, height);
                let sample = usize::from(desc.components) * desc.bytes.get();
                let mut bytes = Vec::new();
                for y in 0..h as usize {
                    for c in 0..w {
                        let at = ((x0 + (c << sx)) >> sx) as usize;
                        let from = y * src.stride + at * sample;
                        bytes.extend_from_slice(&src.bytes[from..from + sample]);
                    }
                }
                (bytes, w as usize * sample, (w, h))
            })
            .collect();
        TestFrame {
            layout,
            size: (width, height),
            planes,
            color: *frame.color(),
        }
    }

    /// Truth (b): `view` is `cut`, the frame's columns, row for row: its
    /// size, layout and colour, no device handles, each plane `frame`'s
    /// stride at the cut-out's width and height, `check_plane` accepting
    /// it, and every row of each plane the cut-out's. Err names the first
    /// thing that isn't.
    fn rows_truth(
        frame: &TestFrame,
        view: &dyn VideoPlanes,
        cut: &TestFrame,
    ) -> Result<(), String> {
        if view.size() != cut.size {
            return Err(format!(
                "{:?} where the cut-out is {:?}",
                view.size(),
                cut.size
            ));
        }
        if view.layout() != &frame.layout || view.color() != &frame.color {
            return Err("another layout or colour than the frame's".into());
        }
        if view.dmabuf().is_some() || view.vulkan().is_some() {
            return Err("a device handle".into());
        }
        let n = frame.layout.planes.len();
        if view.plane(n).is_some() {
            return Err(format!("a plane {n}, past the layout's"));
        }
        for (i, desc) in frame.layout.planes.iter().enumerate() {
            let v = view.plane(i).ok_or(format!("no plane {i}"))?;
            let c = cut.plane(i).unwrap();
            if (v.width, v.height, v.stride) != (c.width, c.height, frame.planes[i].1) {
                return Err(format!(
                    "plane {i} is {}x{} at stride {}, where the cut-out's is {}x{} at the \
                     frame's {}",
                    v.width, v.height, v.stride, c.width, c.height, frame.planes[i].1
                ));
            }
            let row = desc.row_bytes(c.width);
            check_plane(&v, (c.width, c.height), row, i).map_err(|e| e.to_string())?;
            for y in 0..c.height {
                if v.row(y, row) != c.row(y, row) {
                    return Err(format!(
                        "plane {i} row {y}: {:?} where the cut-out's is {:?}",
                        v.row(y, row),
                        c.row(y, row)
                    ));
                }
            }
        }
        Ok(())
    }

    /// `frame`'s whole planes in a buffer laid out as a Copier lays its
    /// copy out (`shown_regions` at `Placement::FULL` and
    /// `vkshare::buffer_layout`), filled as tests/upload.rs's `in_buffer`
    /// fills a GPU one: path B's buffer, on the CPU.
    fn copier_buffer(frame: &TestFrame) -> (Vec<u8>, Vec<BufferPlane>) {
        let regions = shown_regions(frame, &Placement::FULL).unwrap();
        let (planes, size) = vkshare::buffer_layout(&regions);
        let mut bytes = vec![0u8; usize::try_from(size).unwrap()];
        for (at, (data, stride, (w, h))) in planes.iter().zip(&frame.planes) {
            let row = (*w * at.bytes_per_texel) as usize;
            for y in 0..*h as usize {
                let dst = at.offset as usize + y * at.bytes_per_row as usize;
                bytes[dst..dst + row].copy_from_slice(&data[y * stride..y * stride + row]);
            }
        }
        (bytes, planes)
    }

    /// Truth (c): `planes`, a `width`-wide view's planes in `bytes` (a
    /// buffer as [`copier_buffer`] fills one), are path B's of the
    /// cut-out: as many as the slot's, each at an offset that is a
    /// multiple of its bytes per texel, rows a multiple of 256 apart, the
    /// size `SlotShape::of` gives the view, `buffer_plane_fits` accepting
    /// it, wgpu's end (offset + bytes per row × (height − 1) + one row of
    /// texels, computed here) within the buffer, and each row at offset +
    /// y × bytes per row the cut-out's. Err names the first thing that
    /// isn't.
    fn buffer_truth(
        frame: &TestFrame,
        bytes: &[u8],
        planes: &[BufferPlane],
        width: u32,
        cut: &TestFrame,
    ) -> Result<(), String> {
        let shape = SlotShape::of(&frame.layout, (width, frame.size.1)).unwrap();
        if planes.len() != shape.planes.len() {
            return Err(format!(
                "{} planes for {}",
                planes.len(),
                shape.planes.len()
            ));
        }
        for (i, (b, p)) in planes.iter().zip(&shape.planes).enumerate() {
            let texel = u64::from(b.bytes_per_texel);
            let row = u64::from(b.size.0) * texel;
            let end = b.offset + u64::from(b.bytes_per_row) * u64::from(b.size.1 - 1) + row;
            if b.offset % texel != 0
                || b.bytes_per_row % 256 != 0
                || b.size != p.size
                || !buffer_plane_fits(b, bytes.len() as u64)
                || end > bytes.len() as u64
            {
                return Err(format!(
                    "plane {i}, {b:?}, for a {:?} plane ending at {end} in {} bytes",
                    p.size,
                    bytes.len()
                ));
            }
            let c = cut.plane(i).unwrap();
            for y in 0..b.size.1 {
                let at = (b.offset + u64::from(y) * u64::from(b.bytes_per_row)) as usize;
                let got = &bytes[at..at + row as usize];
                if Some(got) != c.row(y, row as usize) {
                    return Err(format!(
                        "plane {i} row {y}: {got:?} where the cut-out's is {:?}",
                        c.row(y, row as usize)
                    ));
                }
            }
        }
        Ok(())
    }

    /// How a case's view is drawn: inside and even, or perturbed.
    #[derive(Debug, Clone, Copy)]
    enum Perturb {
        Inside,
        OddX0,
        OddWidth,
        Zero,
        Past,
        Overflow,
    }

    /// A case of the property: a layout of [`layouts`], a frame's size,
    /// padding and seed, and the view's first column and width.
    #[derive(Debug, Clone, Copy)]
    struct ViewCase {
        layout: usize,
        size: (u32, u32),
        pad: usize,
        seed: u64,
        x0: u32,
        width: u32,
    }

    /// Cases of the property: W in 1..=200 and H in 1..=24, odd sizes
    /// among them, rows padded by 0 to 40 bytes, and a view inside the
    /// picture with an even first column and width, perturbed now and
    /// then to an odd one, a width of 0, one past the picture's width or
    /// one whose end overflows.
    fn view_cases() -> impl Strategy<Value = ViewCase> {
        let perturb = prop_oneof![
            12 => Just(Perturb::Inside),
            1 => Just(Perturb::OddX0),
            1 => Just(Perturb::OddWidth),
            1 => Just(Perturb::Zero),
            1 => Just(Perturb::Past),
            1 => Just(Perturb::Overflow),
        ];
        (
            0..layouts().len(),
            (1u32..=200, 1u32..=24),
            0usize..=40,
            any::<u64>(),
            (any::<u32>(), any::<u32>()),
            perturb,
        )
            .prop_map(|(layout, size, pad, seed, (a, b), perturb)| {
                let pairs = size.0 / 2;
                let (x0, width) = if pairs == 0 {
                    (0, 2)
                } else {
                    let x0 = 2 * (a % pairs);
                    (x0, 2 * (1 + b % (pairs - x0 / 2)))
                };
                let (x0, width) = match perturb {
                    Perturb::Inside => (x0, width),
                    Perturb::OddX0 => (x0 + 1, width),
                    Perturb::OddWidth => (x0, width - 1),
                    Perturb::Zero => (x0, 0),
                    Perturb::Past => (x0, (size.0 - x0 + 1).next_multiple_of(2)),
                    Perturb::Overflow => (u32::MAX - 1, 4),
                };
                ViewCase {
                    layout,
                    size,
                    pad,
                    seed,
                    x0,
                    width,
                }
            })
    }

    proptest! {
        #![proptest_config(config())]

        /// Truth (a): `Columns::new` is Ok exactly when the width isn't 0,
        /// the view ends inside the picture and its first column and width
        /// are even (the largest subsampling across is 2 in all four
        /// layouts, 4:2:0 and 4:2:2 alike), else invalid_input; and,
        /// when it is, truth (b), [`rows_truth`], its planes against the
        /// cut-out, and truth (c), [`buffer_truth`], path B's planes from
        /// `buffer_planes` against it. Controls:
        /// `a_view_two_columns_off_is_not_its_cut_out` and
        /// `buffer_planes_left_unshifted_are_not_the_halfs`, whose views
        /// must fail truths (b) and (c).
        #[test]
        fn columns_are_their_cut_outs_row_for_row(c in view_cases()) {
            let layout = &layouts()[c.layout];
            let frame = noise(layout, c.size, c.pad, c.seed);
            let whole = c.width > 0
                && u64::from(c.x0) + u64::from(c.width) <= u64::from(c.size.0)
                && c.x0 % 2 == 0
                && c.width % 2 == 0;
            match Columns::new(&frame, c.x0, c.width) {
                Err(e) => {
                    prop_assert!(!whole, "{c:?} refused: {e}");
                    prop_assert_eq!(e.code(), "invalid_input");
                }
                Ok(view) => {
                    prop_assert!(whole, "{c:?} taken");
                    let cut = cut_out(&frame, c.x0, c.width);
                    rows_truth(&frame, &view, &cut)
                        .map_err(|e| TestCaseError::fail(format!("{c:?}: {e}")))?;
                    let (bytes, planes) = copier_buffer(&frame);
                    let moved = view
                        .buffer_planes(&planes)
                        .map_err(|e| TestCaseError::fail(format!("{c:?}: {e}")))?;
                    buffer_truth(&frame, &bytes, &moved, c.width, &cut)
                        .map_err(|e| TestCaseError::fail(format!("{c:?}: {e}")))?;
                }
            }
        }
    }

    /// A view two columns right of the cut-out it is judged against, on
    /// one seed's frame, fails the property's row truth (b): the control
    /// of truth (b), its first differing row printed.
    #[test]
    fn a_view_two_columns_off_is_not_its_cut_out() {
        for layout in layouts() {
            let frame = noise(&layout, (40, 6), 4, 7);
            let view = Columns::new(&frame, 12, 16).unwrap();
            rows_truth(&frame, &view, &cut_out(&frame, 12, 16)).unwrap();
            let off = Columns::new(&frame, 14, 16).unwrap();
            let e = must_fail(
                "a view two columns off",
                rows_truth(&frame, &off, &cut_out(&frame, 12, 16)),
            );
            eprintln!("{}: {e}", layout.name);
            assert!(e.starts_with("plane 0 row 0:"), "{e}");
        }
    }

    /// A right half's planes cut to its size but left at the whole
    /// picture's offsets fail the property's buffer truth (c): the
    /// control of truth (c), its first differing row printed. And
    /// `buffer_planes` refuses planes that aren't the whole picture's.
    #[test]
    fn buffer_planes_left_unshifted_are_not_the_halfs() {
        for layout in layouts() {
            let frame = noise(&layout, (40, 6), 4, 9);
            let (bytes, planes) = copier_buffer(&frame);
            let view = Columns::new(&frame, 20, 20).unwrap();
            let cut = cut_out(&frame, 20, 20);
            let moved = view.buffer_planes(&planes).unwrap();
            buffer_truth(&frame, &bytes, &moved, 20, &cut).unwrap();
            let unshifted: Vec<_> = planes
                .iter()
                .zip(&moved)
                .map(|(whole, half)| BufferPlane {
                    offset: whole.offset,
                    ..*half
                })
                .collect();
            let e = must_fail(
                "the right half's planes left unshifted",
                buffer_truth(&frame, &bytes, &unshifted, 20, &cut),
            );
            eprintln!("{}: {e}", layout.name);
            assert!(e.starts_with("plane 0 row 0:"), "{e}");

            // Planes that aren't the whole picture's: too few, or one cut.
            let refused = |planes: &[BufferPlane]| view.buffer_planes(planes).unwrap_err().code();
            assert_eq!(refused(&planes[1..]), "invalid_input");
            let mut cut_plane = planes.clone();
            cut_plane[1].size.0 -= 1;
            assert_eq!(refused(&cut_plane), "invalid_input");
            assert_eq!(refused(&moved), "invalid_input");
        }
    }

    /// The LRV's packed picture, 1664 × 832 NV12, as a Copier copies it:
    /// 2,236,416 bytes, planes at 0 and 1,490,944 with rows of 1792. The
    /// right half's planes are at 832 and 1,491,776, (832, 832) and
    /// (416, 416), and `buffer_plane_fits` takes both: the chroma plane
    /// ends at 2,236,288 by wgpu's rule, 128 bytes inside, where its end
    /// as bytes per row × height, the check's end before D71, is
    /// 2,237,248, past the buffer; so taking it shows the check keeps
    /// wgpu's rule. Controls: a buffer one byte short of wgpu's end, an
    /// offset that isn't a multiple of the bytes per texel and a plane of
    /// no rows are refused.
    #[test]
    fn the_lrvs_right_half_ends_inside_the_copiers_buffer() {
        let frame = TestFrame {
            layout: layouts()[0].clone(),
            size: (1664, 832),
            planes: Vec::new(),
            color: color(),
        };
        let regions = shown_regions(&frame, &Placement::FULL).unwrap();
        let (planes, size) = vkshare::buffer_layout(&regions);
        assert_eq!(size, 2_236_416);
        let at = |p: &[BufferPlane]| {
            p.iter()
                .map(|b| (b.offset, b.bytes_per_row, b.size))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            at(&planes),
            [(0, 1792, (1664, 832)), (1_490_944, 1792, (832, 416))]
        );
        let right = Columns::new(&frame, 832, 832)
            .unwrap()
            .buffer_planes(&planes)
            .unwrap();
        assert_eq!(
            at(&right),
            [(832, 1792, (832, 832)), (1_491_776, 1792, (416, 416))]
        );
        // wgpu's end, from its formula: the last row needs only its texels.
        let wgpu_end = |b: &BufferPlane| {
            b.offset
                + u64::from(b.bytes_per_row) * u64::from(b.size.1 - 1)
                + u64::from(b.size.0 * b.bytes_per_texel)
        };
        assert_eq!(wgpu_end(&right[1]), 2_236_288);
        // The chroma plane's end as bytes per row × height, the end before
        // D71, is past the buffer: the accept below is one that end refused.
        let chroma = right[1];
        let by_rows = chroma.offset + u64::from(chroma.bytes_per_row) * u64::from(chroma.size.1);
        assert!(
            by_rows > size,
            "the chroma plane ends at {by_rows} by rows, inside the buffer's {size}"
        );
        for b in &right {
            assert!(wgpu_end(b) <= size, "{b:?}");
            assert!(buffer_plane_fits(b, size), "{b:?} refused in {size} bytes");
        }

        // Controls: one byte short of wgpu's end, an offset off the texels
        // and no rows.
        assert!(buffer_plane_fits(&chroma, wgpu_end(&chroma)));
        must_fail(
            "a buffer one byte short",
            buffer_plane_fits(&chroma, wgpu_end(&chroma) - 1),
        );
        let off = BufferPlane {
            offset: chroma.offset + 1,
            ..chroma
        };
        must_fail("an offset off the texels", buffer_plane_fits(&off, size));
        let no_rows = BufferPlane {
            size: (416, 0),
            ..chroma
        };
        must_fail("a plane of no rows", buffer_plane_fits(&no_rows, size));
    }
}
