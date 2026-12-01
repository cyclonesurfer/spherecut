//! Tier 2c: the picture's own rotation (`motion::visual`, m4-plan 8.2)
//! on frame pairs of Pat's takes 009 and 010, against an independent
//! measurement of the same pairs (SIFT features, RANSAC and Kabsch), and
//! Sync on them against the gyro. They need a directory of pairs named by
//! `SPHERECUT_M4_PAIRS` (and `SPHERECUT_SAMPLES` for Sync), and the CPU
//! only:
//!
//! ```text
//! SPHERECUT_M4_PAIRS=/path/to/pairs SPHERECUT_SAMPLES=/path/to/samples \
//!   cargo test -p spherecut-motion --release --test tier2_visual -- --ignored
//! ```
//!
//! # The pairs directory
//!
//! * `sel<tag>.txt` for each take (`009`, `010`): frame numbers `n`,
//!   separated by white space; each names the pair `n`, `n + 1`.
//! * `luma512/<tag>_<n>.raw` for every `n` and `n + 1`: the frame's luma,
//!   512 × 256, 8 bits, row by row from the top, no header.
//! * `sift-pairs.json`: `{"<tag>": {"<n>": {"phi_rad": [x, y, z],
//!   "inliers": k}}}`, the rotation vector with `d_{n+1} = exp(φ) d_n` in
//!   the rig frame (D33: +X right, +Y up, −Z forward), measured by SIFT.
//!
//! To make it: render each frame as a stitched equirect at Off,
//! `spherecut frame <take>.insv --frame <n> --projection equirect --size
//! 1024x512 -o fr/<tag>_<n>.png`; take its luma with Rec. 601's weights
//! (0.299, 0.587, 0.114), average it over 2 × 2 blocks to 512 × 256 and
//! write the bytes, rounded, to `luma512/<tag>_<n>.raw`. The SIFT
//! reference comes from the same 1024 × 512 PNGs: OpenCV's SIFT (4000
//! features, the bottom 20 % masked), Lowe's ratio test at 0.75, RANSAC
//! over three-point Kabsch fits with inliers within 0.6°, then Kabsch on
//! the inliers; the rotation's vector is `phi_rad`. The pairs used for
//! M4's measurement were spread over each take, not consecutive: 50 on
//! 009, and 60 on 010, the first 25 (39 55 92 193 233 288 343 413 519 535
//! 551 595 611 627 643 659 693 709 747 790 817 837 862 890 909) and 35
//! more for Sync (44 51 66 104 161 227 242 293 336 402 417 514 529 544
//! 558 599 607 622 636 651 666 680 703 718 735 755 782 801 822 841 849
//! 858 881 898 914; 23 of them turn over 1°).
//!
//! # What is checked
//!
//! * `visual_turns_match_sift`: over all pairs the median of `|φ_vis −
//!   φ_SIFT|` is at most 0.15°, and so on take 009 alone; on each take the
//!   median of `|φ_vis| / |φ_SIFT|` is within 0.97 to 1.03; every pair of
//!   take 009 converges. Least squares alone (before the robust weights)
//!   measured 0.43° and 0.79 on 009. Take 010 (the camera handled, hands
//!   over the lenses) is printed: its median is 0.16° (0.18° on the first
//!   25), but SIFT's own is 0.27° from the gyro there against the
//!   visual's 0.10°, so on 010 the reference is the worse of the two; 4
//!   of its pairs don't converge (module docs of `motion::visual`,
//!   "Cost"). Each take's step counts and median time a pair are
//!   printed (with four threads, and Sync's test beside it, so above
//!   the one-core figures there).
//! * `sync_on_takes_009_and_010`: Sync on each take's pairs, the frames'
//!   exposure stamps as the video clock, the search centred on the X5's
//!   δ_cam: with D107's mount and with the mount fitted, δ within 2 ms of
//!   3.4's −1.5 ms and (fitted) the mount within 1° of `RIG_FROM_BODY`,
//!   m4-plan 8.3's bounds. Measured: 009 −1.22 ms and −2.32 ms (0.68°);
//!   010 (36 usable pairs) −3.44 ms and −3.26 ms (0.76°), its δ with
//!   D107's mount 0.06 ms inside the bound. 010's first 25 pairs alone
//!   have only 19 that turn over 1°, and Sync refuses them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::File;
use std::path::{Path, PathBuf};

use glam::{DQuat, DVec3};
use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{
    FrameClock, ImuForm, ImuModel, X5_IMU, frame_times, parse_exposure, parse_imu, parse_metadata,
    read_record, read_trailer,
};
use spherecut_motion::{
    Equirect, ImuSample, ImuSeries, Mount, SyncParams, SyncRefusal, VisualPair, rotation_between,
    sync,
};
use spherecut_sphere::spline;
use spherecut_testkit::samples;
use spherecut_testkit::tier2;

const W: usize = 512;
const H: usize = 256;

/// The pairs directory, or skip.
fn pairs_dir() -> PathBuf {
    let Some(dir) = std::env::var_os("SPHERECUT_M4_PAIRS").map(PathBuf::from) else {
        tier2::skip("SPHERECUT_M4_PAIRS unset: it names the directory of frame pairs");
    };
    if !dir.join("sift-pairs.json").is_file() {
        tier2::skip(format!("{} holds no sift-pairs.json", dir.display()));
    }
    dir
}

/// One pair: its first frame, SIFT's rotation and the visual one.
struct Pair {
    n: usize,
    sift: DVec3,
    visual: DVec3,
    /// Whether the full-size level converged.
    converged: bool,
    /// Full-size Gauss-Newton steps.
    steps: usize,
    /// Seconds for `rotation_between`.
    secs: f64,
}

/// The take's pairs, each measured by `rotation_between` (in parallel).
fn measure(dir: &Path, tag: &str) -> Vec<Pair> {
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("sift-pairs.json")).unwrap())
            .unwrap();
    let sel = std::fs::read_to_string(dir.join(format!("sel{tag}.txt"))).unwrap();
    let wanted: Vec<(usize, DVec3)> = sel
        .split_whitespace()
        .map(|s| s.parse::<usize>().unwrap())
        .map(|n| {
            let phi = &json[tag][n.to_string()]["phi_rad"];
            let c = |k: usize| {
                phi[k]
                    .as_f64()
                    .unwrap_or_else(|| panic!("{tag} {n}: no phi_rad"))
            };
            (n, DVec3::new(c(0), c(1), c(2)))
        })
        .collect();
    let load = |n: usize| {
        let path = dir.join("luma512").join(format!("{tag}_{n}.raw"));
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        Equirect::from_u8(W, H, &data).unwrap()
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let chunk = wanted.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let handles: Vec<_> = wanted
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .map(|&(n, sift)| {
                            let (a, b) = (load(n), load(n + 1));
                            let start = std::time::Instant::now();
                            let r = rotation_between(&a, &b)
                                .unwrap_or_else(|e| panic!("{tag} {n}: {e}"));
                            Pair {
                                n,
                                sift,
                                visual: r.phi,
                                converged: r.converged,
                                steps: r.iterations[1],
                                secs: start.elapsed().as_secs_f64(),
                            }
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    })
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

/// The median vector difference (degrees) and magnitude ratio.
fn stats(pairs: &[Pair]) -> (f64, f64) {
    (
        median(
            pairs
                .iter()
                .map(|p| (p.visual - p.sift).length().to_degrees())
                .collect(),
        ),
        median(
            pairs
                .iter()
                .map(|p| p.visual.length() / p.sift.length())
                .collect(),
        ),
    )
}

/// See the module docs.
#[test]
#[ignore = "tier2: frame pairs of takes 009 and 010 (Tier 2c: SPHERECUT_M4_PAIRS and the CPU only)"]
fn visual_turns_match_sift() {
    let dir = pairs_dir();
    let mut all = Vec::new();
    for tag in ["009", "010"] {
        let pairs = measure(&dir, tag);
        let (diff, ratio) = stats(&pairs);
        let stuck: Vec<usize> = pairs.iter().filter(|p| !p.converged).map(|p| p.n).collect();
        eprintln!(
            "take {tag}: {} pairs, median |φ_vis − φ_SIFT| {diff:.3}°, median ratio {ratio:.3}; \
             full-size steps {} to {}, median {:.3} s a pair; not converged: {stuck:?}",
            pairs.len(),
            pairs.iter().map(|p| p.steps).min().unwrap(),
            pairs.iter().map(|p| p.steps).max().unwrap(),
            median(pairs.iter().map(|p| p.secs).collect()),
        );
        if tag == "009" {
            assert!(stuck.is_empty(), "take 009: not converged on {stuck:?}");
        }
        assert!((0.97..=1.03).contains(&ratio), "take {tag}: ratio {ratio}");
        if tag == "009" {
            assert!(diff <= 0.15, "take 009: {diff}°");
        }
        all.extend(pairs);
    }
    let (diff, ratio) = stats(&all);
    eprintln!(
        "all: {} pairs, median {diff:.3}°, ratio {ratio:.3}",
        all.len()
    );
    assert!(diff <= 0.15, "{diff}°");
}

/// A take's IMU and its frame clock.
fn read(path: &Path) -> (ImuSeries, FrameClock, &'static ImuModel) {
    let mut f = File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len).unwrap().unwrap();
    let mut record = |id: u8, max: usize| read_record(&mut f, &t, id, max).unwrap().unwrap();
    let metadata = parse_metadata(&record(1, MAX_METADATA)).unwrap();
    let payload = record(3, ImuForm::of(&metadata).max_bytes());
    let imu = parse_imu(&payload, &metadata).unwrap();
    let exposure = parse_exposure(&record(4, 1 << 24)).unwrap();
    let clock = frame_times(&exposure, &metadata).unwrap();
    let model = ImuModel::of(&metadata).unwrap();
    let series = ImuSeries::new(
        imu.samples
            .iter()
            .map(|s| ImuSample::new(s.t_s, s.gyro_rad_s, s.accel_g)),
    )
    .unwrap();
    (series, clock, model)
}

/// D107's mount, as motion's type.
fn mount() -> Mount {
    let q = X5_IMU.rig_from_body;
    Mount::new(DQuat::from_xyzw(q.x, q.y, q.z, q.w))
}

/// Sync on a take's pairs, with D107's mount and with it fitted.
fn sync_take(
    dir: &Path,
    tag: &str,
    role: &str,
) -> [Result<spherecut_motion::SyncEstimate, SyncRefusal>; 2] {
    let (series, clock, model) = read(&samples::role(role));
    let pairs: Vec<VisualPair> = measure(dir, tag)
        .iter()
        .map(|p| VisualPair {
            t0: clock.time_s(p.n).unwrap(),
            t1: clock.time_s(p.n + 1).unwrap(),
            phi: p.visual,
        })
        .collect();
    let params = SyncParams {
        centre_s: model.delta_cam_s(&clock),
        ..SyncParams::default()
    };
    let m = mount();
    [
        sync(&pairs, &series, Some(&m), &params),
        sync(&pairs, &series, None, &params),
    ]
}

/// See the module docs.
#[test]
#[ignore = "tier2: frame pairs and Pat's X5 samples (Tier 2c: SPHERECUT_M4_PAIRS, SPHERECUT_SAMPLES and the CPU only)"]
fn sync_on_takes_009_and_010() {
    let dir = pairs_dir();
    tier2::require_samples_cpu();
    for (tag, role) in [("009", "handheld_flips"), ("010", "slow_turns")] {
        let [known, fitted] = sync_take(&dir, tag, role);
        for (what, r) in [("D107's mount", &known), ("the mount fitted", &fitted)] {
            let e = r
                .as_ref()
                .unwrap_or_else(|e| panic!("take {tag}, {what}: {e}"));
            let off = spline::log(e.mount.rig_from_body.inverse() * mount().rig_from_body)
                .length()
                .to_degrees();
            eprintln!(
                "take {tag}, {what}: δ {:.2} ms (coarse {:.1} ms, r {:.3}), median residual \
                 {:.3}°, {} pairs, mount {off:.3}° from D107's",
                e.delta_s * 1e3,
                e.coarse_delta_s * 1e3,
                e.correlation,
                e.median_residual_deg,
                e.pairs
            );
            assert!(
                (e.delta_s * 1e3 + 1.5).abs() <= 2.0,
                "take {tag}, {what}: δ {} ms",
                e.delta_s * 1e3
            );
            assert!(off <= 1.0, "take {tag}, {what}: mount {off}°");
        }
    }
}
