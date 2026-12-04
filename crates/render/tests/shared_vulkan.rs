//! Tier 1, on lavapipe: slice 5b's path B end to end, but for the
//! decoder. FFmpeg's Vulkan context is made on the renderer's own device,
//! a frame is uploaded into one of its images by FFmpeg, the copier
//! copies it out under FFmpeg's frame lock, and the uploader fills a slot
//! from the copy, byte for byte as the copy path fills one from the
//! frame's bytes. FFmpeg then downloads the frame again, after the copy
//! (its next use waits for the copier's signal), and gets the bytes back.
//! FFmpeg's queue locks, the copier and the uploader each wait at the
//! device's submit gate while it is closed (DECISIONS D41). The packed
//! case, an LRV's two halves side by side (M3 plan 15), fills each half's
//! slot from one copy of the whole picture through `Columns::buffer_planes`,
//! byte for byte as the copy path fills it from that half's bytes, inside
//! the same test on the same queue.
//!
//! lavapipe has one queue, so FFmpeg, the copier and wgpu share it, which
//! `vkshare::single_queue_gpu` allows only one thing at a time from one
//! thread: this binary holds one test.
//!
//! Under the Khronos validation layer (1.3.275 here) it reports none of
//! the copier's or wgpu's work. It does report FFmpeg's own uploads:
//! FFmpeg's frame barriers name a multi-planar image's colour aspect,
//! which the layer tracks apart from the planes its copies name (FFmpeg
//! 6.1 and 8.1 alike, `ff_vk_frame_barrier`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::Arc;
use std::time::{Duration, Instant};

use common::Kind;
use spherecut_core::Time;
use spherecut_core::video::{ChromaSiting, Matrix, Range, SampleBytes, VideoPlanes};
use spherecut_media::HwDevice;
use spherecut_media::backend::{Transfer, VideoFrame};
use spherecut_render::readback::read_texture;
use spherecut_render::{
    AdapterChoice, Gpu, GpuFrame, Placement, SlotShape, Uploader, upload, vkshare,
};
use spherecut_testkit::control::must_fail;

/// A `kind` frame of `size` with every sample from a hash of its place,
/// rows `pad` bytes longer than they need be.
fn frame(kind: Kind, size: (u32, u32), pad: usize) -> VideoFrame {
    let layout = kind.layout();
    let mut planes = Vec::new();
    let mut strides = Vec::new();
    for (p, desc) in layout.planes.iter().enumerate() {
        let (w, h) = desc.size(size.0, size.1);
        let row = desc.row_bytes(w);
        let stride = row + pad;
        let mut bytes = vec![0u8; stride * h as usize];
        for y in 0..h as usize {
            for x in 0..row {
                let n = (p * 7919 + y * 104_729 + x * 31) as u32;
                bytes[y * stride + x] = (n.wrapping_mul(2_654_435_761) >> 24) as u8;
            }
        }
        if desc.bytes == SampleBytes::Two {
            // P010's codes are in the high ten bits; the low six stay as
            // the hash made them, as a decoder would leave them zero, so
            // that a copy that drops or shifts them shows.
            assert!(layout.msb_aligned);
        }
        planes.push(bytes);
        strides.push(stride);
    }
    VideoFrame::owned(
        Arc::new(layout),
        size,
        planes,
        strides,
        common::color(Range::Limited, Matrix::Bt709, ChromaSiting::Left),
        (0, Time::ZERO),
    )
    .unwrap()
}

/// Every level of every plane of `slot`, as `gpu` reads it back.
fn levels(gpu: &Gpu, slot: &GpuFrame) -> Vec<Vec<Vec<u8>>> {
    slot.shape()
        .planes
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let t = slot.plane_texture(i).unwrap();
            (0..p.levels)
                .map(|l| read_texture(gpu, t, l).unwrap().data)
                .collect()
        })
        .collect()
}

/// Each plane's bytes, row by row without the padding.
fn rows(frame: &VideoFrame) -> Vec<Vec<u8>> {
    (0..frame.layout().planes.len())
        .map(|i| {
            let p = frame.plane(i).unwrap();
            let row = frame.layout().planes[i].row_bytes(p.width);
            (0..p.height as usize)
                .flat_map(|y| p.bytes[y * p.stride..][..row].to_vec())
                .collect()
        })
        .collect()
}

#[test]
fn ffmpegs_vulkan_frames_fill_a_slot_as_their_bytes_do() {
    // SAFETY: this test is its binary's only one, and does one thing at a
    // time on the device from this thread, waiting for each.
    let gpu = unsafe { vkshare::single_queue_gpu(&AdapterChoice::Cpu) }
        .expect("lavapipe, Mesa's Vulkan CPU driver, is needed for the render tests");
    let shared = gpu.shared_video().unwrap().clone();
    let device =
        HwDevice::vulkan_shared(&shared.handles).expect("FFmpeg's context on wgpu's device");
    assert_eq!(device.kind(), "vulkan");
    let mut uploader = Uploader::new(&gpu);
    let top_bottom = Placement {
        stereo: spherecut_render::Stereo::TopBottom,
        ..Placement::FULL
    };
    for kind in [Kind::Nv12, Kind::P010] {
        for (size, pad) in [((96u32, 48u32), 0usize), ((70, 34), 34)] {
            let frame = frame(kind, size, pad);
            let vk = frame.uploaded_to_vulkan(&device).unwrap();
            assert_eq!(vk.transfer, Transfer::Vulkan);
            assert!(vk.on_device() && vk.plane(0).is_none() && vk.dmabuf().is_none());
            let picture = vk.vulkan().unwrap();
            assert_eq!(picture.planes().len(), 2, "{kind:?}");
            for placement in [Placement::FULL, top_bottom] {
                let what = format!("{kind:?} {size:?} {:?}", placement.stereo);
                let shape =
                    SlotShape::of(&frame.layout_arc().as_ref().clone(), placement.shown(size))
                        .unwrap()
                        .with_levels(4);
                let uploaded = GpuFrame::new(&gpu, &shape).unwrap();
                uploader
                    .upload_placed(&gpu, &frame, &placement, &uploaded)
                    .unwrap();
                let regions = upload::shown_regions(&vk, &placement).unwrap();
                let copied = shared.copier.copy(picture, &regions).unwrap();
                shared.copier.wait(&copied).unwrap();
                shared.copier.order_before(&gpu.queue, &copied);
                let slot = GpuFrame::new(&gpu, &shape).unwrap();
                let stats = uploader
                    .upload_from_buffer(
                        &gpu,
                        &vk,
                        &copied.buffer,
                        &copied.planes,
                        &placement,
                        &slot,
                    )
                    .unwrap();
                assert_eq!(stats.bytes, 0, "{what}");
                assert_eq!(levels(&gpu, &slot), levels(&gpu, &uploaded), "{what}");
            }
            // FFmpeg's own next use of the frame, after two copies.
            let back = vk.to_system().unwrap().unwrap();
            assert_eq!(
                rows(&back),
                rows(&frame),
                "{kind:?} {size:?} downloaded again"
            );
        }
    }

    // The packed case (M3 plan 15): one copy of the whole picture, and
    // each half's slot filled from it through Columns::buffer_planes, as
    // the copy path fills one from that half's bytes. (70, 34)'s halves
    // are 35 wide, which 4:2:0 refuses, so the sizes are the halves' own.
    for kind in [Kind::Nv12, Kind::P010] {
        for (size, pad) in [((192u32, 48u32), 0usize), ((140, 34), 34)] {
            let frame = frame(kind, size, pad);
            let vk = frame.uploaded_to_vulkan(&device).unwrap();
            let regions = upload::shown_regions(&vk, &Placement::FULL).unwrap();
            let copied = shared.copier.copy(vk.vulkan().unwrap(), &regions).unwrap();
            shared.copier.wait(&copied).unwrap();
            shared.copier.order_before(&gpu.queue, &copied);
            let half = size.0 / 2;
            let shape = SlotShape::of(&frame.layout_arc().as_ref().clone(), (half, size.1))
                .unwrap()
                .with_levels(4);
            for x0 in [0, half] {
                let what = format!("{kind:?} {size:?}, columns {x0} + {half}");
                let uploaded = GpuFrame::new(&gpu, &shape).unwrap();
                let bytes = upload::Columns::new(&frame, x0, half).unwrap();
                uploader
                    .upload_placed(&gpu, &bytes, &Placement::FULL, &uploaded)
                    .unwrap();
                let cols = upload::Columns::new(&vk, x0, half).unwrap();
                let moved = cols.buffer_planes(&copied.planes).unwrap();
                let slot = GpuFrame::new(&gpu, &shape).unwrap();
                uploader
                    .upload_from_buffer(
                        &gpu,
                        &cols,
                        &copied.buffer,
                        &moved,
                        &Placement::FULL,
                        &slot,
                    )
                    .unwrap();
                assert_eq!(levels(&gpu, &slot), levels(&gpu, &uploaded), "{what}");
                if x0 == half {
                    // Control: the right half's planes cut from the copy
                    // but left at the whole picture's offsets.
                    let unshifted: Vec<_> = copied
                        .planes
                        .iter()
                        .zip(&moved)
                        .map(|(whole, cut)| vkshare::BufferPlane {
                            offset: whole.offset,
                            ..*cut
                        })
                        .collect();
                    let left = GpuFrame::new(&gpu, &shape).unwrap();
                    uploader
                        .upload_from_buffer(
                            &gpu,
                            &cols,
                            &copied.buffer,
                            &unshifted,
                            &Placement::FULL,
                            &left,
                        )
                        .unwrap();
                    must_fail(
                        "the right half's planes left unshifted",
                        levels(&gpu, &left) == levels(&gpu, &uploaded),
                    );
                }
            }
            let back = vk.to_system().unwrap().unwrap();
            assert_eq!(
                rows(&back),
                rows(&frame),
                "{kind:?} {size:?} downloaded again after its halves"
            );
        }
    }

    // Each submitter waits at a closed gate: one that no acquire follows
    // opens CLOSED_AT_MOST after it closed.
    let gate = gpu.submit_gate();
    assert!(Arc::ptr_eq(gate, &shared.handles.gate), "one gate a device");
    let closed = |what: &str, f: &mut dyn FnMut()| {
        let before = gate.stats().waits;
        gate.close();
        let start = Instant::now();
        f();
        let took = start.elapsed();
        assert!(
            gate.stats().waits > before,
            "{what} didn't wait at the gate"
        );
        assert!(
            took + Duration::from_millis(2) >= spherecut_core::gate::CLOSED_AT_MOST,
            "{what} took {took:?}"
        );
    };
    let size = (96u32, 48u32);
    let frame = frame(Kind::Nv12, size, 0);
    let mut vk = None;
    closed("FFmpeg's upload", &mut || {
        vk = Some(frame.uploaded_to_vulkan(&device).unwrap());
    });
    let vk = vk.unwrap();
    let regions = upload::shown_regions(&vk, &Placement::FULL).unwrap();
    let mut copied = None;
    closed("the copier", &mut || {
        copied = Some(shared.copier.copy(vk.vulkan().unwrap(), &regions).unwrap());
    });
    let copied = copied.unwrap();
    shared.copier.wait(&copied).unwrap();
    shared.copier.order_before(&gpu.queue, &copied);
    let shape = SlotShape::of(
        &frame.layout_arc().as_ref().clone(),
        Placement::FULL.shown(size),
    )
    .unwrap();
    let slot = GpuFrame::new(&gpu, &shape).unwrap();
    closed("the uploader", &mut || {
        uploader
            .upload_from_buffer(
                &gpu,
                &vk,
                &copied.buffer,
                &copied.planes,
                &Placement::FULL,
                &slot,
            )
            .unwrap();
    });
}
