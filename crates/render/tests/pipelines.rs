//! Tier 1, on lavapipe: every pipeline builds, a lens pair's among them,
//! the uniforms match their WGSL structs, the equirect pass reads none of
//! a pair's bindings, readback handles any size, and sizes past the
//! device's textures are refused (M1 plan section 4.5, M3 plan 10.1 and
//! 10.4).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::mem::{offset_of, size_of};

use common::gpu;
use spherecut_render::blur::SumUniform;
use spherecut_render::layouts::{
    BLUR_WGSL, ENCODE_WGSL, INGEST_WGSL, MIPS_WGSL, MIPS8_WGSL, PROJECT_WGSL, YUV_WGSL,
};
use spherecut_render::readback::{read_region, read_region_in_bands, read_texture};
use spherecut_render::upload::EightBitMips;
use spherecut_render::yuv::YuvUniform;
use spherecut_render::{
    Blur, CapsUniform, DebugMode, Encoder, Filter, GpuFrame, IngestUniform, LensUniform,
    LinearTarget, PlaceUniform, PoleUniform, Projector, RenderError, RigUniform, SlotShape,
    SourceUniform, StillOptions, UploadPath, Uploader, ViewParams, ViewUniform, render_still,
};
use spherecut_sphere::perspective::{Lens, Projection};
use spherecut_testkit::control::must_fail;

/// Runs `f` inside a validation error scope and fails on any error, so
/// that a bad shader or pipeline is this test's failure with wgpu's
/// message rather than a panic in the device's error handler.
fn validated<T>(what: &str, f: impl FnOnce() -> T) -> T {
    let device = &gpu().device;
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let out = f();
    if let Some(e) = pollster::block_on(scope.pop()) {
        panic!("{what}: {e}");
    }
    out
}

#[test]
fn every_pipeline_builds() {
    let gpu = gpu();
    validated("projection", || {
        let p = Projector::new(gpu);
        for filter in Filter::ALL {
            for debug in DebugMode::ALL {
                p.prepare(filter, debug);
                // An equirect frame with its media's caps (M3.20).
                p.prepare_caps(filter, debug);
            }
            // A lens pair's stitch in each of its modes, and its strips
            // (M3 plan 10.1).
            for debug in DebugMode::RIG {
                p.prepare_rig(filter, debug);
            }
            p.prepare_strip(filter);
        }
    });
    // Ingest for both deep formats, the mip render pass for them and the
    // mip compute pass for both 8-bit ones (D77); and the render pass for
    // all four, as the test that holds the compute pass to it builds them.
    validated("uploader", || Uploader::new(gpu));
    validated("uploader with the 8-bit mips as render passes", || {
        Uploader::with_eight_bit_mips(gpu, UploadPath::default(), EightBitMips::RenderPass)
    });
    // Encode into every format whose codes it rounds to, and the f16 one
    // it rounds to halves.
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgb10a2Unorm,
        wgpu::TextureFormat::Rgba16Float,
    ] {
        validated("encode", || Encoder::new(gpu, format));
    }
    validated("yuv", || spherecut_render::YuvConverter::new(gpu));
    // The blur's compute pass and its resolve (the project review's F066).
    validated("blur", || Blur::new(gpu));
    // And each shader on its own through naga, for its messages.
    for (name, src) in [
        ("project", PROJECT_WGSL),
        ("blur", BLUR_WGSL),
        ("mips", MIPS_WGSL),
        ("mips8", MIPS8_WGSL),
        ("ingest", INGEST_WGSL),
        ("encode", ENCODE_WGSL),
        ("yuv", YUV_WGSL),
    ] {
        let module = naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{name}: {e}"));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
}

/// `(member, offset)` of the WGSL struct `name` in `src`, and its size.
fn wgsl_struct(src: &str, name: &str) -> (Vec<(String, u32)>, u32) {
    let module = naga::front::wgsl::parse_str(src).unwrap();
    for (_, ty) in module.types.iter() {
        if ty.name.as_deref() != Some(name) {
            continue;
        }
        if let naga::TypeInner::Struct { members, span } = &ty.inner {
            let m = members
                .iter()
                .map(|m| (m.name.clone().unwrap_or_default(), m.offset))
                .collect();
            return (m, *span);
        }
    }
    panic!("no struct {name}");
}

/// Each WGSL member against the Rust field at the same position: how
/// they differ, if they do.
fn layout_matches(
    src: &str,
    name: &str,
    rust: &[(&str, usize)],
    size: usize,
) -> Result<(), String> {
    let (wgsl, span) = wgsl_struct(src, name);
    if span as usize != size {
        return Err(format!("{name}'s size: {span} in WGSL, {size} in Rust"));
    }
    if wgsl.len() != rust.len() {
        return Err(format!("{name}'s members: {wgsl:?} against {rust:?}"));
    }
    for ((w, off), (r, roff)) in wgsl.iter().zip(rust) {
        if *off as usize != *roff {
            return Err(format!("{name}.{w} at {off} against {r} at {roff}"));
        }
        // Padding is named differently on each side; the rest match.
        if !w.starts_with('_') && w != r {
            return Err(format!(
                "{name}'s members are in another order: {w} against {r}"
            ));
        }
    }
    Ok(())
}

/// Checks each WGSL member against the Rust field at the same position.
fn same_layout(src: &str, name: &str, rust: &[(&str, usize)], size: usize) {
    if let Err(e) = layout_matches(src, name, rust, size) {
        panic!("{e}");
    }
}

#[test]
fn uniforms_match_their_wgsl_structs() {
    macro_rules! fields {
        ($t:ty: $($f:ident),*) => { &[$((stringify!($f), offset_of!($t, $f))),*] };
    }
    // `_pad: [f32; 3]` is WGSL's `_pad0` to `_pad2`.
    let mut view: Vec<(&str, usize)> =
        fields!(ViewUniform: rot0, rot1, rot2, size, k, proj, morph, out_kind, frame, dim).to_vec();
    view.extend((0..3).map(|i| ("_pad", offset_of!(ViewUniform, _pad) + 4 * i)));
    same_layout(PROJECT_WGSL, "View", &view, size_of::<ViewUniform>());
    same_layout(
        PROJECT_WGSL,
        "Source",
        fields!(SourceUniform: m0, m1, m2, cover, uv_scale, uv_offset, chroma_scale,
            chroma_offset, size0, size1, levels, kind, transfer),
        size_of::<SourceUniform>(),
    );
    // `_pad: [u32; 2]` is WGSL's `_pad0` and `_pad1`.
    let ingest: &[(&str, usize)] = &[
        ("shift", offset_of!(IngestUniform, shift)),
        ("max_code", offset_of!(IngestUniform, max_code)),
        ("_pad", offset_of!(IngestUniform, _pad)),
        ("_pad", offset_of!(IngestUniform, _pad) + 4),
    ];
    same_layout(INGEST_WGSL, "Ingest", ingest, size_of::<IngestUniform>());
    same_layout(
        ENCODE_WGSL,
        "Place",
        fields!(PlaceUniform: origin, extent),
        size_of::<PlaceUniform>(),
    );
    let mut yuv: Vec<(&str, usize)> =
        fields!(YuvUniform: offsets, strides, size, bits, planar, shift).to_vec();
    yuv.extend((0..3).map(|i| ("_pad", offset_of!(YuvUniform, _pad) + 4 * i)));
    same_layout(YUV_WGSL, "Yuv", &yuv, size_of::<YuvUniform>());
    // The blur's (F066).
    same_layout(
        BLUR_WGSL,
        "Sum",
        fields!(SumUniform: size, n, _pad),
        size_of::<SumUniform>(),
    );
    // A lens pair's (M3 plan 10.4).
    same_layout(
        PROJECT_WGSL,
        "Lens",
        fields!(LensUniform: rot, centre, focal, radial, tan, ext, prism, frame, slot, gain),
        size_of::<LensUniform>(),
    );
    same_layout(
        PROJECT_WGSL,
        "Rig",
        fields!(RigUniform: lens, q, feather, margin, model, tracks, _pad),
        size_of::<RigUniform>(),
    );
    same_layout(
        PROJECT_WGSL,
        "Caps",
        fields!(CapsUniform: pole),
        size_of::<CapsUniform>(),
    );
    same_layout(
        PROJECT_WGSL,
        "Pole",
        fields!(PoleUniform: cap, turn, shape, mode),
        size_of::<PoleUniform>(),
    );
    // Control: the same fields with two swapped, so that the shader would
    // read its count where Rust put the size's second half.
    #[repr(C)]
    struct Swapped {
        n: f32,
        size: [u32; 2],
        _pad: f32,
    }
    must_fail(
        "Sum's size and n swapped",
        layout_matches(
            BLUR_WGSL,
            "Sum",
            fields!(Swapped: n, size, _pad),
            size_of::<Swapped>(),
        ),
    );
    // And the rig as 10.2 sketched it, without the tracks the shader's
    // struct holds.
    #[repr(C)]
    struct Sketch {
        lens: [LensUniform; 2],
        q: f32,
        feather: f32,
        margin: f32,
        model: u32,
    }
    let e = must_fail(
        "the rig without its tracks",
        layout_matches(
            PROJECT_WGSL,
            "Rig",
            fields!(Sketch: lens, q, feather, margin, model),
            size_of::<Sketch>(),
        ),
    );
    assert_eq!(e, "Rig's size: 416 in WGSL, 400 in Rust");
    // And the caps as one vector, as they were before M3.20.
    #[repr(C)]
    struct OneVector {
        caps: [f32; 4],
    }
    let e = must_fail(
        "the caps as one vector",
        layout_matches(
            PROJECT_WGSL,
            "Caps",
            fields!(OneVector: caps),
            size_of::<OneVector>(),
        ),
    );
    assert_eq!(e, "Caps's size: 128 in WGSL, 16 in Rust");
}

/// The `(group, binding)` of each global that `entry`, an entry point of
/// the projection's module, uses, by naga's analysis.
fn globals_of(entry: &str) -> Vec<(u32, u32)> {
    let module = naga::front::wgsl::parse_str(PROJECT_WGSL).unwrap();
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::empty(),
    )
    .validate(&module)
    .unwrap();
    let i = module
        .entry_points
        .iter()
        .position(|e| e.name == entry)
        .unwrap_or_else(|| panic!("no entry point {entry}"));
    let uses = info.get_entry_point(i);
    module
        .global_variables
        .iter()
        .filter(|(h, _)| !uses[*h].is_empty())
        .filter_map(|(_, g)| g.binding.as_ref().map(|b| (b.group, b.binding)))
        .collect()
}

/// Refuses `used` if it holds a lens pair's own bindings: the rig at
/// group 0, binding 1, the caps at group 2, bindings 1 and 2, and lens
/// B's slot, group 3.
fn no_pair_bindings(used: &[(u32, u32)]) -> Result<(), String> {
    let pair: Vec<_> = used
        .iter()
        .filter(|&&(g, b)| (g, b) == (0, 1) || (g == 2 && (b == 1 || b == 2)) || g == 3)
        .collect();
    match pair.as_slice() {
        [] => Ok(()),
        _ => Err(format!("uses a lens pair's bindings {pair:?}")),
    }
}

/// `fs_project`, and `fs_flat` beside it, use none of a lens pair's
/// bindings (M3 plan 10.1): their pipelines' layout is the view, the
/// source and the sampler, which a pair's extends.
///
/// Control: `fs_rig`'s entry point uses them.
#[test]
fn fs_project_holds_no_rig_global() {
    for entry in ["fs_project", "fs_flat"] {
        let used = globals_of(entry);
        assert!(
            used.contains(&(0, 0)) && used.contains(&(1, 0)),
            "{entry}: {used:?}"
        );
        no_pair_bindings(&used).unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    let e = must_fail("fs_rig's globals", no_pair_bindings(&globals_of("fs_rig")));
    assert_eq!(
        e,
        "uses a lens pair's bindings [(0, 1), (2, 1), (2, 2), (3, 0), (3, 1), (3, 2), (3, 3)]"
    );
}

/// Refuses `used` unless it is an equirect frame's with its caps: the
/// view (group 0, binding 0), the source (1, 0), the sampler and the caps
/// (2, 0 to 2), and neither the rig (0, 1) nor lens B's slot (group 3).
fn caps_bindings_alone(used: &[(u32, u32)]) -> Result<(), String> {
    let missing: Vec<_> = [(0, 0), (1, 0), (2, 0), (2, 1), (2, 2)]
        .into_iter()
        .filter(|b| !used.contains(b))
        .collect();
    let pair: Vec<_> = used
        .iter()
        .filter(|&&(g, b)| (g, b) == (0, 1) || g == 3)
        .collect();
    match (missing.as_slice(), pair.as_slice()) {
        ([], []) => Ok(()),
        _ => Err(format!(
            "lacks {missing:?} and uses a lens pair's bindings {pair:?}"
        )),
    }
}

/// `fs_project_caps` uses the view, the source, the sampler and the
/// caps, and none of a lens pair's own bindings (M3 plan 10.1, 18.3): its
/// pipelines' layout is `fs_project`'s with the caps' group 2.
///
/// Control: `fs_rig`'s entry point uses the rig and lens B's slot.
#[test]
fn fs_project_caps_holds_no_pair_global() {
    let used = globals_of("fs_project_caps");
    caps_bindings_alone(&used).unwrap_or_else(|e| panic!("fs_project_caps: {e}: {used:?}"));
    let e = must_fail(
        "fs_rig's globals",
        caps_bindings_alone(&globals_of("fs_rig")),
    );
    assert_eq!(
        e,
        "lacks [] and uses a lens pair's bindings [(0, 1), (3, 0), (3, 1), (3, 2), (3, 3)]"
    );
}

/// The first capped draw's pipelines built on lavapipe, each by a fresh
/// projector, three times: `fs_project_caps` at both filters and `fs_rig`
/// (whose step the caps joined) at both, printed for the window's facts
/// (the window unit's first capped draw). Nothing is held: the
/// figures are the driver's.
#[test]
fn the_first_capped_pipelines_build_in() {
    let gpu = gpu();
    for run in 1..=3 {
        for filter in Filter::ALL {
            let p = Projector::new(gpu);
            let t = std::time::Instant::now();
            validated("fs_project_caps", || p.prepare_caps(filter, DebugMode::Off));
            let caps = t.elapsed();
            let t = std::time::Instant::now();
            validated("fs_rig", || p.prepare_rig(filter, DebugMode::Off));
            eprintln!(
                "capped pipelines, run {run}, {filter:?}: fs_project_caps {:.1} ms, fs_rig {:.1} ms",
                caps.as_secs_f64() * 1e3,
                t.elapsed().as_secs_f64() * 1e3
            );
        }
    }
}

/// Writes `w`×`h` texels of `format` with a pattern, and reads them back.
fn round_trip(format: wgpu::TextureFormat, w: u32, h: u32) {
    let gpu = gpu();
    let bpt = format.block_copy_size(None).unwrap();
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("readback test"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let row = (w * bpt) as usize;
    // f16 bit patterns of finite numbers only (no NaN to compare).
    let data: Vec<u8> = (0..row * h as usize)
        .map(|i| (i * 7 % 251) as u8 & 0x7b)
        .collect();
    gpu.queue.write_texture(
        texture.as_image_copy(),
        &data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row as u32),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    let back = read_texture(gpu, &texture, 0).unwrap();
    assert_eq!((back.width, back.height, back.bytes_per_texel), (w, h, bpt));
    assert_eq!(back.data, data, "{format:?} {w}x{h}");
    // And in bands of one or two padded rows.
    let banded = read_region_in_bands(gpu, &texture, 0, (w, h), 512).unwrap();
    assert_eq!(banded, back, "{format:?} {w}x{h} in bands");
    // A region of it, from the top left.
    if w > 1 && h > 1 {
        let part = read_region(gpu, &texture, 0, (w - 1, h - 1)).unwrap();
        for y in 0..h - 1 {
            let at = y as usize * row;
            let len = ((w - 1) * bpt) as usize;
            assert_eq!(part.data[y as usize * len..][..len], data[at..at + len]);
        }
    }
}

#[test]
fn readback_handles_odd_sizes() {
    for format in [
        wgpu::TextureFormat::R8Unorm,
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Rgba16Float,
    ] {
        for (w, h) in [(1, 1), (3, 5), (63, 2), (65, 3), (257, 1), (1, 70)] {
            round_trip(format, w, h);
        }
    }
    let gpu = gpu();
    let t = LinearTarget::new(gpu, (4, 4)).unwrap();
    assert_eq!(
        read_texture(gpu, t.texture(), 1).unwrap_err().code(),
        "invalid_input"
    );
    assert_eq!(
        read_region(gpu, t.texture(), 0, (5, 1)).unwrap_err().code(),
        "invalid_input"
    );
}

#[test]
fn readback_passes_wgpus_buffer_limit() {
    // 8193×8192 RGBA8 needs 270 532 608 bytes of padded rows, past the
    // 256 MiB a wgpu buffer may have by default: 3a's first readback, one
    // buffer for the whole picture, failed with gpu_failed at sizes the
    // device's textures take (a 16-bit still of 4097×8192, say).
    let gpu = gpu();
    let (w, h) = (8193u32, 8192u32);
    let pitch = u64::from(w * 4).next_multiple_of(256);
    assert!(pitch * u64::from(h) > gpu.device.limits().max_buffer_size);
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("large readback test"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    // Three rows written, at the top, across a band's edge and at the
    // bottom; the rest is the zeros wgpu clears a texture to.
    let row = |y: u32| -> Vec<u8> {
        (0..w * 4)
            .map(|i| ((i * 7 + y * 13) % 251) as u8 + 1)
            .collect()
    };
    let band_rows = (spherecut_render::readback::BAND_BYTES / pitch) as u32;
    let written = [0, band_rows, h - 1];
    for &y in &written {
        gpu.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &row(y),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: w,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    let back = read_texture(gpu, &texture, 0).unwrap();
    assert_eq!(back.data.len(), (w * 4) as usize * h as usize);
    let at = |y: u32| &back.data[(y * w * 4) as usize..][..(w * 4) as usize];
    for &y in &written {
        assert!(at(y) == row(y), "row {y}");
    }
    for y in [1, band_rows - 1, band_rows + 1, h - 2] {
        assert!(at(y).iter().all(|&b| b == 0), "row {y}");
    }
}

#[test]
fn sizes_past_the_device_are_too_large() {
    let gpu = gpu();
    let max = gpu.caps.max_texture_2d;
    assert!(max >= 8192, "{max}");
    let too_large = |e: RenderError| {
        assert_eq!(e.code(), "too_large", "{e}");
        assert!(e.to_string().contains(&format!("{max}x{max}")), "{e}");
    };
    too_large(LinearTarget::new(gpu, (max + 1, 16)).unwrap_err());
    let mut t = LinearTarget::new(gpu, (16, 16)).unwrap();
    too_large(t.resize(gpu, (16, max + 1)).unwrap_err());
    let nv12 = common::Kind::Nv12.layout();
    let shape = SlotShape::of(&nv12, (max + 2, 64)).unwrap();
    too_large(GpuFrame::new(gpu, &shape).unwrap_err());
    let img = spherecut_synth::render_equirect(spherecut_synth::Pattern::Grid, 64, 32, 0, 1);
    let frame = common::frame(
        &img,
        common::Kind::Nv12,
        common::color(
            spherecut_core::video::Range::Limited,
            spherecut_core::video::Matrix::Bt709,
            spherecut_core::video::ChromaSiting::Left,
        ),
        0,
    );
    let view = ViewParams::new(
        glam::DQuat::IDENTITY,
        Lens::new(Projection::Rectilinear, 1.5),
    );
    too_large(render_still(gpu, &frame, &view, (max + 1, 8), StillOptions::default()).unwrap_err());
    let e = render_still(gpu, &frame, &view, (0, 8), StillOptions::default()).unwrap_err();
    assert_eq!(e.code(), "invalid_input");
}
