//! Parity (M2 plan section 11, amendment 2 item 31, D52): an export,
//! decoded again, against the parity reference, `StillRenderer` of the
//! same views of the same source frame in the encoder's own planes. The
//! views take in the moving marker's path and the frame counter, so a
//! frame shifted by one fails, as a view turned by 1° does.
//!
//! On lavapipe with the software encoders: flat through libx264 from an
//! 8-bit source, every frame of 2 s; 360 through libx265 from a 10-bit
//! one, every frame of half a second; and libsvtav1 at the smallest
//! preset, 1:1 at 1080, from each source, every frame of half a second
//! (amendment 2 item 4).

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{
    Scratch, best, caps_spec, export, frames, glyph_caps, gpu, grid, held, measure, measure_rows,
    media_path, project, references, references_at, references_capped_at, run, secs, worst,
};
use spherecut_core::project::{Aspect, Caps, Codec, Edit, Orientation, Output, Project, Range};
use spherecut_core::time::Time;
use spherecut_export::{ExportJob, FramePlan, Report};
use spherecut_render::YuvLayout;
use spherecut_sphere::orient::Ypr;
use spherecut_synth::media as synth;
use spherecut_testkit::control::must_fail;

/// The export of `project` holds to the reference, and the two controls
/// fall below the floors: `turned` (the same keys 1° further round) and
/// the frames shifted by one.
fn parity(
    name: &str,
    project: &Project,
    turned: &Project,
    yuv: YuvLayout,
    floors: (f64, f64),
) -> Report {
    let scratch = Scratch::new(name);
    let out = scratch.0.join(format!("{name}.mp4"));
    let report = export(project, &out);
    let got = frames(&out);
    assert_eq!(got.len() as u64, report.frames, "frames decoded");
    let src = frames(&media_path(project));
    // The source is at the sequence's rate from the trim's start: frame
    // n is shown at its own time.
    let clip = project.the_clip();
    let plan = FramePlan::new(clip.source, project.the_sequence().rate).unwrap();
    for n in 0..report.frames {
        let t = plan.source_time(n).unwrap();
        assert_eq!(held(&src, t).time, t, "{name}: frame {n}");
    }
    let decoded = || got.iter().map(|g| g.as_ref());
    let all: Vec<u64> = (0..report.frames).collect();
    let want = references(project, &src, yuv, &all);
    let m = measure(decoded().zip(want.iter().map(Vec::as_slice)));
    let (psnr, ssim) = worst(&m);
    eprintln!(
        "{name}: worst luma PSNR {psnr:.2} dB, SSIM {ssim:.5} over {} frames",
        m.len()
    );
    // The turned view on about ten frames: one is enough to fail.
    let step = (report.frames as usize / 10).max(1);
    let sampled: Vec<u64> = all.iter().copied().step_by(step).collect();
    let turned_want = references(turned, &src, yuv, &sampled);
    let at = |n: &u64| got[*n as usize].as_ref();
    let off = measure(
        sampled
            .iter()
            .map(at)
            .zip(turned_want.iter().map(Vec::as_slice)),
    );
    let (off_psnr, off_ssim) = best(&off);
    eprintln!("{name}: turned 1°, best PSNR {off_psnr:.2} dB, SSIM {off_ssim:.5}");
    let shifted = measure(decoded().zip(want.iter().skip(1).map(Vec::as_slice)));
    let (sh_psnr, sh_ssim) = best(&shifted);
    eprintln!("{name}: shifted a frame, best PSNR {sh_psnr:.2} dB, SSIM {sh_ssim:.5}");
    let (floor_psnr, floor_ssim) = floors;
    assert!(
        psnr >= floor_psnr && ssim >= floor_ssim,
        "{name}: worst {psnr:.2} dB, SSIM {ssim:.5}, below the floors {floor_psnr} dB, {floor_ssim}"
    );
    assert!(
        off_psnr < floor_psnr,
        "{name}: a view 1° off still reaches {off_psnr:.2} dB"
    );
    assert!(
        sh_psnr < floor_psnr,
        "{name}: frames shifted by one still reach {sh_psnr:.2} dB"
    );
    report
}

/// The floors (D52): the worst frame measured on lavapipe with Ubuntu
/// 24.04's FFmpeg 6.1, libx264 0.164.3108, libx265 3.5 and SVT-AV1
/// 1.7.0, less 3 dB of PSNR and 0.003 of SSIM, so above PLAN's 40 dB and
/// 0.98. Measured: flat 52.27 dB and 0.99811; 360 58.83 dB and 0.99961;
/// AV1 50.06 dB and 0.99754 in 8 bits, 51.49 dB and 0.99888 in 10.
const FLAT_FLOORS: (f64, f64) = (49.0, 0.995);
const SPHERE_FLOORS: (f64, f64) = (55.5, 0.996);
const AV1_FLOORS: (f64, f64) = (47.0, 0.9945);
const AV1_TEN_BIT_FLOORS: (f64, f64) = (48.5, 0.9958);
const DRAFT_FLOORS: (f64, f64) = (48.0, 0.994);

#[test]
fn a_flat_export_through_libx264_matches_the_reference() {
    let src = grid("parity-grid-h264-8", synth::Codec::H264, 8);
    let output = Output::Flat {
        aspect: Aspect::Wide,
        short_side: 1080,
    };
    let trim = Range {
        start: Time::ZERO,
        end: Time::from_secs(2),
    };
    let p = project(&src, trim, output, Codec::H264, 0.0);
    let turned = project(&src, trim, output, Codec::H264, 1.0);
    let r = parity("flat-x264", &p, &turned, YuvLayout::I420, FLAT_FLOORS);
    assert_eq!((r.frames, r.size, r.encoder), (60, (1920, 1080), "libx264"));
    assert!(!r.ten_bit);
    assert_eq!(r.duration, Time::from_secs(2));
}

/// `--draft` (M2 plan section 9): the whole picture at the draft's size,
/// as the reference renders it there, not the full size's top left.
#[test]
fn a_draft_is_the_whole_picture_at_its_size() {
    let src = grid("parity-grid-h264-8", synth::Codec::H264, 8);
    let output = Output::Flat {
        aspect: Aspect::Wide,
        short_side: 1080,
    };
    let trim = Range {
        start: Time::ZERO,
        end: secs(1, 2),
    };
    let p = project(&src, trim, output, Codec::H264, 0.0);
    let scratch = Scratch::new("draft-x264");
    let out = scratch.0.join("draft.mp4");
    let mut job = ExportJob::new(p.clone(), &out, gpu().clone());
    job.draft = true;
    let r = run(job).unwrap();
    assert_eq!((r.frames, r.size, r.encoder), (15, (960, 544), "libx264"));
    let got = frames(&out);
    assert_eq!(got.len() as u64, r.frames);
    let source = frames(&media_path(&p));
    let all: Vec<u64> = (0..r.frames).collect();
    let want = references_at(gpu(), &p, &source, YuvLayout::I420, &all, r.size);
    let m = measure(
        got.iter()
            .map(|g| g.as_ref())
            .zip(want.iter().map(Vec::as_slice)),
    );
    let (psnr, ssim) = worst(&m);
    eprintln!("draft: worst luma PSNR {psnr:.2} dB, SSIM {ssim:.5}");
    let (floor_psnr, floor_ssim) = DRAFT_FLOORS;
    assert!(
        psnr >= floor_psnr && ssim >= floor_ssim,
        "draft: worst {psnr:.2} dB, SSIM {ssim:.5}, below {floor_psnr} dB, {floor_ssim}"
    );
}

#[test]
fn a_360_export_through_libx265_matches_the_reference_in_10_bits() {
    let src = grid("parity-grid-hevc-10", synth::Codec::Hevc, 10);
    let at = |yaw: f64| Output::Equirect {
        width: 3840,
        orientation: Orientation::from_ypr(Ypr::from_degrees(yaw, 0.0, 0.0)).unwrap(),
    };
    let trim = Range {
        start: Time::ZERO,
        end: secs(1, 2),
    };
    let p = project(&src, trim, at(30.0), Codec::Hevc, 0.0);
    let turned = project(&src, trim, at(31.0), Codec::Hevc, 0.0);
    let r = parity("360-x265", &p, &turned, YuvLayout::I010, SPHERE_FLOORS);
    assert_eq!((r.frames, r.size, r.encoder), (15, (3840, 1920), "libx265"));
    assert!(r.ten_bit);
    assert_eq!(p.the_clip().source, trim);
}

/// Half a second of `src` through libsvtav1 at 1:1 1080, held to
/// `floors`.
fn av1(name: &str, src: &std::path::Path, yuv: YuvLayout, floors: (f64, f64)) -> Report {
    let output = Output::Flat {
        aspect: Aspect::Square,
        short_side: 1080,
    };
    let trim = Range {
        start: Time::ZERO,
        end: secs(1, 2),
    };
    let p = project(src, trim, output, Codec::Av1, 0.0);
    let turned = project(src, trim, output, Codec::Av1, 1.0);
    let r = parity(name, &p, &turned, yuv, floors);
    assert_eq!(
        (r.frames, r.size, r.encoder),
        (15, (1080, 1080), "libsvtav1")
    );
    r
}

#[test]
fn a_flat_export_through_libsvtav1_matches_the_reference() {
    let src = grid("parity-grid-h264-8", synth::Codec::H264, 8);
    let r = av1("flat-svtav1-8", &src, YuvLayout::I420, AV1_FLOORS);
    assert!(!r.ten_bit);
}

#[test]
fn a_flat_export_through_libsvtav1_matches_the_reference_in_10_bits() {
    let src = grid("parity-grid-hevc-10", synth::Codec::Hevc, 10);
    let r = av1("flat-svtav1-10", &src, YuvLayout::I010, AV1_TEN_BIT_FLOORS);
    assert!(r.ten_bit);
}

/// The capped cell's floors (D52), whole-frame and inside each cap's rows
/// (the worst of the two caps), the worst of three runs less 3 dB and
/// 0.003. Measured at M3.20 on lavapipe, the same each run: whole
/// 53.21 dB 0.99785; nadir rows 52.73 dB 0.99858, zenith rows 55.81 dB
/// 0.99789.
const CAPPED_FLOORS: (f64, f64) = (50.21, 0.99485);
const CAPPED_ROW_FLOORS: (f64, f64) = (49.73, 0.99489);

/// The capped 360 cell's share of 19.6's "the caps' rows and parity ≤ 3
/// s" (M3.20): 1 s, printed against its measured time.
const CAPPED_SHARE_S: f64 = 1.0;

/// Parity with a patch is an export (M3 plan 22.1, M3.20): the grid's
/// 8-bit H.264 clip with a nadir glyph patch (written at run time) and a
/// zenith fill, both 25°, exported as a 3840-wide equirect at its draft's
/// 1920 × 960 through libx264, every frame of 4/15 s; held to the
/// reference `StillRenderer` renders with the caps the test loaded
/// itself, whole-frame and inside each cap's rows (the bottom and top
/// 20°), above the floors (D52).
///
/// Controls, each below the floors whole-frame and in a cap's rows: the
/// reference with its caps off (the whole frame and both caps' rows);
/// with the patch turned 10° (the whole frame and the nadir's rows); and
/// the frames shifted by one (the whole frame only: the caps are the same
/// in every frame).
#[test]
fn a_capped_export_matches_the_reference() {
    let began = std::time::Instant::now();
    let src = grid("parity-grid-h264-8", synth::Codec::H264, 8);
    let scratch = Scratch::new("capped-x264");
    let output = Output::Equirect {
        width: 3840,
        orientation: Orientation::IDENTITY,
    };
    let trim = Range {
        start: Time::ZERO,
        end: secs(4, 15),
    };
    let png = scratch.0.join("glyph.png");
    let caps = glyph_caps(&png, 128, 25.0, 30.0);
    let with_caps = |caps: &Caps| {
        let mut p = project(&src, trim, output, Codec::H264, 0.0);
        let media = p.the_clip().media;
        p.apply(&[Edit::SetCaps {
            media,
            caps: caps.clone(),
        }])
        .unwrap();
        p
    };
    let p = with_caps(&caps);
    let out = scratch.0.join("capped.mp4");
    let mut job = ExportJob::new(p.clone(), &out, gpu().clone());
    job.draft = true;
    let r = run(job).unwrap();
    assert_eq!((r.frames, r.size, r.encoder), (8, (1920, 960), "libx264"));
    let got = frames(&out);
    assert_eq!(got.len() as u64, r.frames);
    let source = frames(&media_path(&p));
    let all: Vec<u64> = (0..r.frames).collect();
    let refs = |caps: Option<&Caps>| {
        let spec = caps.map(caps_spec);
        references_capped_at(
            gpu(),
            &p,
            &source,
            YuvLayout::I420,
            &all,
            r.size,
            spec.as_ref(),
        )
    };
    let want = refs(Some(&caps));
    let h = r.size.1 as usize;
    let rows = (f64::from(r.size.1) * 20.0 / 180.0).floor() as usize;
    let (zenith, nadir) = (0..rows, h - rows..h);
    // The worst whole-frame, nadir-row and zenith-row measures of the
    // decoded frames against `want`, frame n against `want[n + shift]`.
    let worst_of = |want: &[Vec<f64>], shift: usize| {
        let pairs = || got.iter().zip(want.iter().skip(shift));
        let whole = worst(&measure(pairs().map(|(g, w)| (g.as_ref(), w.as_slice()))));
        let row = |rows: &std::ops::Range<usize>| {
            worst(
                &pairs()
                    .map(|(g, w)| measure_rows(g, w, rows.clone()))
                    .collect::<Vec<_>>(),
            )
        };
        (whole, row(&nadir), row(&zenith))
    };
    let below = |(psnr, ssim): (f64, f64), (fp, fs): (f64, f64)| psnr < fp || ssim < fs;
    let (whole, n_rows, z_rows) = worst_of(&want, 0);
    eprintln!(
        "capped 360: worst whole {:.2} dB {:.5}, nadir rows {:.2} dB {:.5}, zenith rows {:.2} dB \
         {:.5}; margins {:.2} dB, {:.2} dB, {:.2} dB",
        whole.0,
        whole.1,
        n_rows.0,
        n_rows.1,
        z_rows.0,
        z_rows.1,
        whole.0 - CAPPED_FLOORS.0,
        n_rows.0 - CAPPED_ROW_FLOORS.0,
        z_rows.0 - CAPPED_ROW_FLOORS.0
    );
    assert!(!below(whole, CAPPED_FLOORS), "whole {whole:?}");
    assert!(!below(n_rows, CAPPED_ROW_FLOORS), "nadir rows {n_rows:?}");
    assert!(!below(z_rows, CAPPED_ROW_FLOORS), "zenith rows {z_rows:?}");

    // Controls.
    // Each control must fail the parts it names: the whole frame, the
    // nadir rows, the zenith rows. (A still patch and fill are the same
    // in every frame, so the shifted frames fail only the whole frame;
    // the turned patch leaves the zenith's fill as it was.)
    let check = |name: &str,
                 (whole, n, z): ((f64, f64), (f64, f64), (f64, f64)),
                 [w_too, n_too, z_too]: [bool; 3]| {
        eprintln!(
            "{name}: whole {:.2} dB {:.5}, nadir rows {:.2} dB {:.5}, zenith rows {:.2} dB {:.5}",
            whole.0, whole.1, n.0, n.1, z.0, z.1
        );
        if w_too {
            must_fail(&format!("{name}, whole"), !below(whole, CAPPED_FLOORS));
        }
        if n_too {
            must_fail(&format!("{name}, nadir rows"), !below(n, CAPPED_ROW_FLOORS));
        }
        if z_too {
            must_fail(
                &format!("{name}, zenith rows"),
                !below(z, CAPPED_ROW_FLOORS),
            );
        }
    };
    check(
        "the reference with its caps off",
        worst_of(&refs(None), 0),
        [true; 3],
    );
    let turned = glyph_caps(&scratch.0.join("turned.png"), 128, 25.0, 40.0);
    check(
        "the patch turned 10°",
        worst_of(&refs(Some(&turned)), 0),
        [true, true, false],
    );
    check(
        "the frames shifted by one",
        worst_of(&want, 1),
        [true, false, false],
    );
    let took = began.elapsed().as_secs_f64();
    eprintln!(
        "a_capped_export_matches_the_reference: {took:.2} s against its share of {CAPPED_SHARE_S} s"
    );
}
