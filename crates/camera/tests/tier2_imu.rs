//! Tier 2c: the IMU of Pat's 14 X5 files read by camera's reader (m4-plan
//! section 10; D107), re-checking section 3's numbers, which a
//! throwaway script measured on the same bytes. They need
//! `SPHERECUT_SAMPLES` and the CPU only:
//!
//! ```text
//! SPHERECUT_SAMPLES=/path/to/spherecut-samples \
//!   cargo test -p spherecut-camera --test tier2_imu -- --ignored
//! ```
//!
//! On every master and its LRV: record 3 parses in the raw form at field
//! 65's `{32, 2000}`, its count and first and last stamps are
//! `imu_span`'s, and the LRV's samples are its master's; i0 is 5, 6 or
//! 10 by the take's rate (m4-plan 3.3) and field 28 is 1.6 ms with field
//! 29 set. On take 008, the tripod: |a| at rest is 1 g within 0.01 g
//! (m4-plan 3.1), and its resting gravity turned into the rig by
//! `X5_IMU.rig_from_body` is within 0.5° of (−0.110, 0.970, 0.218),
//! normalised, wherever in the take it is measured.
//!
//! m4-plan 3.4 gives (−0.066, 0.979, 0.204) for that gravity, which is
//! 2.67° from what the permutation gives on these bytes, so a 2° test of
//! it can't hold. The plan's vector is about 2.6° about the rig's Z from
//! this one, as the free Kabsch fit is 2.8° from the permutation "about
//! the rig's −Z mostly" (3.4): it reads as the reading turned by the free
//! fit, not by `RIG_FROM_BODY`. Under the permutation the tripod stood
//! 14.1° off vertical, not 12°. The test holds the permutation's value and
//! prints the plan's angle; the plan's amendment is the orchestrator's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs::File;
use std::path::Path;
use std::time::Instant;

use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{
    ImuForm, ImuRanges, ImuRecord, ImuSample, Metadata, X5_IMU, frame_times, imu_span,
    parse_exposure, parse_imu, parse_metadata, read_record, read_trailer,
};
use spherecut_sphere::DQuat;
use spherecut_testkit::control::{at_most, must_fail};
use spherecut_testkit::samples;
use spherecut_testkit::tier2;

/// The exposure item that is field 24's, by take: 5 at 25 and 29.97 fps,
/// 6 at 59.94 (006) and 10 at 119.88 (007) (m4-plan 3.3).
const I0: [(&str, usize); 7] = [
    ("004", 5),
    ("005", 5),
    ("006", 6),
    ("007", 10),
    ("008", 5),
    ("009", 5),
    ("010", 5),
];

/// Take 008's resting acceleration in the rig frame through
/// `RIG_FROM_BODY`, read on its bytes (2026-12-01, M4.1): the same to
/// 0.1° in each sixteenth of the take. The body reads (−0.9715, −0.2185,
/// −0.1102) g.
const REST_008_RIG: [f64; 3] = [-0.110, 0.970, 0.218];
/// m4-plan 3.4's value for it, printed beside it (see the module's doc).
const REST_008_PLAN: [f64; 3] = [-0.066, 0.979, 0.204];

/// A sample at rest: a rate under 0.6 °/s on every axis, as m4-plan 3.1
/// took take 008's (97.6 % of its samples), the gyro's bias included.
const STILL_RAD_S: f64 = 0.6 * std::f64::consts::PI / 180.0;

/// One file's records, read as a caller would: the metadata, record 3
/// parsed and its payload, and record 4.
struct Imu {
    metadata: Metadata,
    payload: Vec<u8>,
    record: ImuRecord,
    exposure: Vec<spherecut_camera::insta360::Exposure>,
}

fn read(path: &Path) -> Imu {
    let name = path.file_name().unwrap().to_string_lossy();
    let mut f = File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let t = read_trailer(&mut f, len)
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .unwrap_or_else(|| panic!("{name} has no trailer"));
    let record = |f: &mut File, id: u8, max: usize| {
        read_record(f, &t, id, max)
            .unwrap_or_else(|e| panic!("{name}: {e}"))
            .unwrap_or_else(|| panic!("{name} has no record {id}"))
    };
    let metadata = parse_metadata(&record(&mut f, 1, MAX_METADATA)).unwrap();
    let payload = record(&mut f, 3, ImuForm::of(&metadata).max_bytes());
    let parsed = parse_imu(&payload, &metadata).unwrap_or_else(|e| panic!("{name}: {e}"));
    let exposure = parse_exposure(&record(&mut f, 4, 1 << 24)).unwrap();
    Imu {
        metadata,
        payload,
        record: parsed,
        exposure,
    }
}

fn norm(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn turn(q: DQuat, v: [f64; 3]) -> [f64; 3] {
    let p = q * DQuat::from_xyzw(v[0], v[1], v[2], 0.0) * q.conjugate();
    [p.x, p.y, p.z]
}

/// The angle between `a` and `b` in degrees.
fn angle_deg(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dot: f64 = (0..3).map(|k| a[k] * b[k]).sum();
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    norm(cross).atan2(dot).to_degrees()
}

fn still(s: &ImuSample) -> bool {
    s.gyro_rad_s.iter().all(|w| w.abs() < STILL_RAD_S)
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The median |a| of `r`'s samples at rest, in g.
fn resting_g(r: &ImuRecord) -> f64 {
    median(
        r.samples
            .iter()
            .filter(|s| still(s))
            .map(|s| norm(s.accel_g))
            .collect(),
    )
}

/// The mean accelerometer reading of `r`'s samples at rest, in the
/// body's axes.
fn resting_mean(r: &ImuRecord) -> [f64; 3] {
    let rest: Vec<&ImuSample> = r.samples.iter().filter(|s| still(s)).collect();
    let n = rest.len() as f64;
    [0, 1, 2].map(|k| rest.iter().map(|s| s.accel_g[k]).sum::<f64>() / n)
}

/// Each master's and LRV's IMU, as the module's doc says, with take
/// 008's resting checks and their controls (D32): the 16 g default reads
/// half a g, and the reading not turned, or turned by body from rig, is
/// far from the rig's measured gravity.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_imu_parses() {
    let started = Instant::now();
    tier2::require_samples_cpu();
    let shot: Vec<_> = samples::roles()
        .iter()
        .filter(|r| r.file.is_some())
        .collect();
    assert_eq!(shot.len(), I0.len());
    let mut files = 0;
    for role in shot {
        let file = role.file.unwrap();
        let (_, i0) = I0.iter().find(|(f, _)| *f == file).unwrap();
        let master = read(&samples::role(role.name));
        let lrv = read(&samples::lrv(role.name));
        for (kind, imu) in [("master", &master), ("LRV", &lrv)] {
            let name = format!("take {file}'s {kind}");
            let r = &imu.record;
            assert_eq!(r.form, ImuForm::Raw, "{name}");
            assert_eq!(
                r.ranges,
                Some(ImuRanges {
                    accel_g: 32.0,
                    gyro_dps: 2000.0,
                    assumed: false
                }),
                "{name}"
            );
            let span = imu_span(&imu.payload).unwrap().unwrap();
            assert_eq!(r.samples.len() as u64, span.samples, "{name}");
            assert_eq!(r.samples[0].t, span.first_us as i64, "{name}");
            assert_eq!(r.samples.last().unwrap().t, span.last_us as i64, "{name}");
            let clock = frame_times(&imu.exposure, &imu.metadata).unwrap();
            assert_eq!(clock.i0, *i0, "{name}");
            assert_eq!(clock.gyro_offset_s, Some(0.0016), "{name}");
            assert_eq!(X5_IMU.delta_cam_s(&clock), -0.0016, "{name}");
            files += 1;
        }
        assert!(lrv.record == master.record, "take {file}: LRV ≠ master");
        eprintln!(
            "  take {file}: {} samples, {} to {} µs, i0 {i0}; the LRV's the master's",
            master.record.samples.len(),
            master.record.samples[0].t,
            master.record.samples.last().unwrap().t,
        );
        if file == "008" {
            check_008(&master);
        }
    }
    assert_eq!(files, 14);
    eprintln!(
        "samples_imu_parses: {files} files in {:.3} s",
        started.elapsed().as_secs_f64()
    );
}

/// Take 008, the tripod (m4-plan 3.1 and 3.4).
fn check_008(imu: &Imu) {
    let r = &imu.record;
    let at_rest = r.samples.iter().filter(|s| still(s)).count();
    let g = resting_g(r);
    eprintln!(
        "  take 008: {at_rest} of {} samples at rest, median |a| {g:.4} g",
        r.samples.len()
    );
    assert!(at_rest * 10 > r.samples.len() * 9, "{at_rest}");
    let one_g = |g: f64| at_most((g - 1.0).abs(), 0.01);
    assert_eq!(one_g(g).passes(), Some(true), "{g} g");
    // The control: at telemetry-parser's 16 g default, half a g.
    let mut defaulted = imu.metadata.clone();
    defaulted.imu_ranges = None;
    let guessed = parse_imu(&imu.payload, &defaulted).unwrap();
    must_fail("take 008 at the 16 g default", one_g(resting_g(&guessed)));

    let within = |rig: [f64; 3]| at_most(angle_deg(rig, REST_008_RIG), 0.5);
    let mean = resting_mean(r);
    let rig = turn(X5_IMU.rig_from_body, mean);
    let n = norm(rig);
    eprintln!(
        "  take 008's rest gravity in the rig: ({:.4}, {:.4}, {:.4}), {:.2}° from the table's, {:.2}° from m4-plan 3.4's; {:.1}° off vertical",
        rig[0] / n,
        rig[1] / n,
        rig[2] / n,
        angle_deg(rig, REST_008_RIG),
        angle_deg(rig, REST_008_PLAN),
        angle_deg(rig, [0.0, 1.0, 0.0]),
    );
    assert_eq!(within(rig).passes(), Some(true), "{rig:?}");
    // And in each quarter of the take: the tripod didn't move.
    let quarter = r.samples.len() / 4;
    for (k, part) in r.samples.chunks(quarter).take(4).enumerate() {
        let part = ImuRecord {
            samples: part.to_vec(),
            ..r.clone()
        };
        let rig = turn(X5_IMU.rig_from_body, resting_mean(&part));
        assert_eq!(within(rig).passes(), Some(true), "quarter {k}: {rig:?}");
    }
    // The controls: the body's reading itself, and turned by body from
    // rig, aren't the rig's gravity.
    must_fail("take 008's gravity in the body's axes", within(mean));
    must_fail(
        "take 008's gravity turned by body from rig",
        within(turn(X5_IMU.rig_from_body.conjugate(), mean)),
    );
}
