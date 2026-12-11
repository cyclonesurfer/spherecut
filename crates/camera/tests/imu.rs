//! camera's IMU reader (m4-plan section 10, D107; M4.1) against synth's
//! trailer writer, which shares no code with it (M3 plan 4.1 rule 2):
//! record 3 in both forms, read through the trailer as a file's would
//! be, the frames' clock by rate, the LRV's IMU its master's, and a
//! moving IMU written in the rig frame through the test's own copy of the
//! X5's axes and read back through [`X5_IMU`]. The properties run
//! 100,000 cases at `PROPTEST_CASES=100000`.
//!
//! synth's `x5_like` writes a 1 kHz IMU at rest (−1 g on the body's first
//! axis, as an upright X5 reads it, which `rig_from_body` turns to rig +Y,
//! up: M4.8's fix of synth's rest, which put it on the body's third axis,
//! the camera on its right side); the moving IMU of most tests here is
//! this file's own items, counted from the truth by the X5's scales
//! (insta360.md §3.4: offset binary, 32768 / range counts a unit), and
//! handed to synth's writer as its records. synth's own moving IMU
//! (`Records::follow`, M4.8) is integrated back to its rig's motion.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;
use std::io::Cursor;

use proptest::prelude::*;
use spherecut_camera::CameraError;
use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{
    FrameClockError, ImuForm, ImuRanges, ImuRecord, Metadata, X5_IMU, frame_times, imu_span,
    parse_exposure, parse_imu, parse_metadata, read_record, read_trailer,
};
use spherecut_core::{FrameRate, Rational};
use spherecut_sphere::DQuat;
use spherecut_synth::insv::{self, Field, ImuItem, RawRecord, Records};
use spherecut_synth::lens::{Motion, Turn, x5_like_planted};
use spherecut_testkit::control::{at_most, must_fail};

fn cases() -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256)
}

/// A file's records as camera reads them back from synth's trailer.
struct Read {
    metadata: Metadata,
    /// Record 3's payload, or none.
    imu: Option<Vec<u8>>,
    /// Record 4's payload, or none.
    exposure: Option<Vec<u8>>,
}

/// `records` laid out by synth's writer, then read by camera's reader:
/// record 3 with the largest size its form allows.
fn read_back(records: &Records) -> Read {
    let (bytes, _) = insv::inst_box(records, 0, 1, None);
    let len = bytes.len() as u64;
    let mut r = Cursor::new(bytes);
    let t = read_trailer(&mut r, len).unwrap().unwrap();
    let meta = read_record(&mut r, &t, 1, MAX_METADATA).unwrap().unwrap();
    let metadata = parse_metadata(&meta).unwrap();
    let max = ImuForm::of(&metadata).max_bytes();
    let imu = read_record(&mut r, &t, 3, max).unwrap();
    let exposure = read_record(&mut r, &t, 4, 1 << 20).unwrap();
    Read {
        metadata,
        imu,
        exposure,
    }
}

fn rate_119_88() -> FrameRate {
    FrameRate::new(Rational::new(120000, 1001).unwrap()).unwrap()
}

/// The X5's rates and the exposure item field 24's frame is, by rate
/// (m4-plan 3.3: 5 at 25 and 29.97 fps, 6 at 59.94 and 10 at 119.88).
fn rates() -> [(FrameRate, usize); 4] {
    [
        (FrameRate::FPS_25, 5),
        (FrameRate::FPS_29_97, 5),
        (FrameRate::FPS_59_94, 6),
        (rate_119_88(), 10),
    ]
}

/// synth's X5-like records for `frames` frames at `rate`, with no
/// calibration.
fn x5_like(frames: u32, rate: FrameRate) -> Records {
    Records::x5_like(&[], &x5_like_planted(), frames, rate)
}

/// synth's X5-like IMU, at rest, reads 1 g on the body's third axis and
/// no rotation at the X5's `{32, 2000}`, sample for sample, its stamps
/// synth's and `imu_span`'s; and the frames' clock finds field 24 at the
/// X5's item by rate. The controls: without field 65 the same counts
/// read 0.5 g, flagged; and field 24 a µs off is no stamp.
#[test]
fn x5_like_imu_reads_at_rest() {
    for (rate, i0) in rates() {
        let records = x5_like(30, rate);
        let read = read_back(&records);
        let payload = read.imu.unwrap();
        let r = parse_imu(&payload, &read.metadata).unwrap();
        assert_eq!(r.form, ImuForm::Raw);
        assert_eq!(r.ticks_per_s, 1_000_000);
        assert_eq!(
            r.ranges,
            Some(ImuRanges {
                accel_g: 32.0,
                gyro_dps: 2000.0,
                assumed: false
            })
        );
        assert_eq!(r.samples.len(), records.imu.len());
        let span = imu_span(&payload).unwrap().unwrap();
        assert_eq!(r.samples.len() as u64, span.samples);
        assert_eq!(r.samples[0].t, span.first_us as i64);
        assert_eq!(r.samples.last().unwrap().t, span.last_us as i64);
        for (s, item) in r.samples.iter().zip(&records.imu) {
            assert_eq!(s.t, item.t_us as i64);
            assert_eq!(s.t_s, item.t_us as f64 / 1e6);
            assert_eq!(s.accel_g, [-1.0, 0.0, 0.0]);
            assert_eq!(s.gyro_rad_s, [0.0; 3]);
        }

        let exposure = parse_exposure(&read.exposure.unwrap()).unwrap();
        let clock = frame_times(&exposure, &read.metadata).unwrap();
        assert_eq!(clock.i0, i0, "{rate:?}");
        let first = read.metadata.first_frame_us.unwrap();
        assert_eq!(clock.stamp(0), Some(first));
        assert_eq!(clock.time_s(0), Some(first as f64 / 1e6));
        // synth writes no field 28 or 29: δ_cam is the measured −1.5 ms.
        assert_eq!(clock.gyro_offset_s, None);
        assert_eq!(X5_IMU.delta_cam_s(&clock), -0.0015);
        // Every frame has IMU on both sides (m4-plan 3.3).
        for n in 0..30 {
            let t = clock.stamp(n).unwrap();
            assert!(r.samples[0].t < t && t < r.samples.last().unwrap().t);
        }

        let mut no_65 = read.metadata.clone();
        no_65.imu_ranges = None;
        let guessed = parse_imu(&payload, &no_65).unwrap();
        assert!(guessed.ranges.unwrap().assumed);
        must_fail(
            "the X5's gravity at telemetry-parser's 16 g default",
            guessed.samples[0].accel_g == [-1.0, 0.0, 0.0],
        );
        let mut off = read.metadata.clone();
        off.first_frame_us = Some(first + 1);
        let e = must_fail("field 24 a µs late", frame_times(&exposure, &off));
        assert_eq!(
            e,
            FrameClockError::FirstFrameNotExposed { first: first + 1 }
        );
    }
}

/// The LRV's IMU is its master's, sample for sample (insta360.md §2.4,
/// m4-plan 8.1), read by the LRV's own metadata.
#[test]
fn the_lrvs_imu_is_its_masters() {
    let master = x5_like(40, FrameRate::FPS_59_94);
    let lrv = Records::x5_lrv(&master, 20);
    let (m, l) = (read_back(&master), read_back(&lrv));
    let parse = |r: &Read| parse_imu(r.imu.as_deref().unwrap(), &r.metadata).unwrap();
    assert_eq!(parse(&l), parse(&m));
    let em = parse_exposure(&m.exposure.unwrap()).unwrap();
    let el = parse_exposure(&l.exposure.unwrap()).unwrap();
    assert_eq!(
        frame_times(&el, &l.metadata).unwrap(),
        frame_times(&em, &m.metadata).unwrap()
    );
}

/// The float form, written as record 3's bytes by this file: 56-byte
/// items read as stored, stamps in ms, with field 62 left out; and the
/// same bytes with field 62 set are no whole raw items.
#[test]
fn the_float_form_through_the_trailer() {
    let mut records = x5_like(10, FrameRate::FPS_29_97);
    records.imu.clear();
    records.metadata.retain(|f| !matches!(f.number, 62 | 65));
    let values: Vec<(u64, [f64; 6])> = (0..7u32)
        .map(|i| {
            let x = f64::from(i);
            (
                1000 + 2 * u64::from(i),
                [0.1 * x, -1.0, 0.25, 0.01 * x, -0.5 * x, 3.5],
            )
        })
        .collect();
    let payload: Vec<u8> = values
        .iter()
        .flat_map(|(t, v)| {
            let mut b = t.to_le_bytes().to_vec();
            b.extend(v.iter().flat_map(|x| x.to_le_bytes()));
            b
        })
        .collect();
    records.others.push(RawRecord {
        id: 3,
        format: 0,
        payload: payload.clone(),
    });
    let read = read_back(&records);
    assert_eq!(read.metadata.raw_imu, None);
    let r = parse_imu(read.imu.as_deref().unwrap(), &read.metadata).unwrap();
    assert_eq!(r.form, ImuForm::Float);
    assert_eq!(r.ranges, None);
    assert_eq!(r.samples.len(), values.len());
    for (s, (t, v)) in r.samples.iter().zip(&values) {
        assert_eq!(s.t, *t as i64);
        assert_eq!(s.t_s, *t as f64 / 1e3);
        assert_eq!(s.accel_g, [v[0], v[1], v[2]]);
        assert_eq!(s.gyro_rad_s, [v[3], v[4], v[5]]);
    }
    // 392 bytes are 19 raw items and 12 bytes: the part item at 380.
    let mut raw = read.metadata.clone();
    raw.raw_imu = Some(true);
    let e = must_fail("float items read as raw", parse_imu(&payload, &raw));
    assert!(
        matches!(
            e,
            CameraError::BadSize {
                id: 3,
                size: 392,
                offset: 380
            }
        ),
        "{e:?}"
    );
    // A record that is no whole raw items, written as given.
    let mut bad = x5_like(10, FrameRate::FPS_29_97);
    bad.imu.clear();
    bad.others.push(RawRecord {
        id: 3,
        format: 0,
        payload: vec![0; 41],
    });
    let read = read_back(&bad);
    let e = parse_imu(read.imu.as_deref().unwrap(), &read.metadata).unwrap_err();
    assert!(
        matches!(
            e,
            CameraError::BadSize {
                id: 3,
                size: 41,
                offset: 40
            }
        ),
        "{e:?}"
    );
}

/// Field 62 alone chooses the form (the reader's doc): 14 raw items, 280
/// bytes, with field 62 gone read as 5 float items, unflagged, while 13
/// (260 bytes) are no whole float items. This pins the documented
/// behaviour, so that a change to it is a decision.
#[test]
fn without_field_62_raw_items_read_as_float() {
    for (items, floats) in [(14, Some(5)), (13, None)] {
        let mut records = x5_like(10, FrameRate::FPS_29_97);
        records.imu.truncate(items);
        let read = read_back(&records);
        let payload = read.imu.unwrap();
        assert_eq!(payload.len(), 20 * items);
        let mut no_62 = read.metadata.clone();
        no_62.raw_imu = None;
        let got = parse_imu(&payload, &no_62);
        match floats {
            Some(n) => {
                let r = got.unwrap();
                assert_eq!(r.form, ImuForm::Float);
                assert_eq!(r.samples.len(), n);
            }
            None => assert!(
                matches!(got, Err(CameraError::BadSize { id: 3, .. })),
                "{got:?}"
            ),
        }
    }
}

/// The X5's rig from body as m4-plan 3.4 writes it, by rows: `d_rig = M ·
/// d_body`. This file's own copy, so that a body reading is counted from
/// a rig truth by `Mᵀ` without camera's quaternion.
const M: [[f64; 3]; 3] = [[0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]];

/// `Mᵀ · v`: a rig direction in the body's axes.
fn body_from_rig(v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|j| (0..3).map(|i| M[i][j] * v[i]).sum())
}

/// `q` turning `v`.
fn turn(q: DQuat, v: [f64; 3]) -> [f64; 3] {
    let p = q * DQuat::from_xyzw(v[0], v[1], v[2], 0.0) * q.conjugate();
    [p.x, p.y, p.z]
}

/// The offset-binary count nearest `v` at `range` units full scale.
fn count(v: f64, range: f64) -> u16 {
    let c = (v * 32768.0 / range).round() + 32768.0;
    c.clamp(0.0, 65535.0) as u16
}

/// A moving X5: per sample, a rig rate in °/s and a rig specific force
/// in g, written as the X5's raw counts in its body axes, at 1 kHz.
fn moving(rig: &[([f64; 3], [f64; 3])]) -> Records {
    let mut records = x5_like(10, FrameRate::FPS_29_97);
    let t0 = records.imu[0].t_us;
    records.imu = rig
        .iter()
        .zip(0..)
        .map(|((rate_dps, force_g), i)| ImuItem {
            t_us: t0 + 1000 * i,
            accel: body_from_rig(*force_g).map(|v| count(v, 32.0)),
            gyro: body_from_rig(*rate_dps).map(|v| count(v, 2000.0)),
        })
        .collect();
    records
}

/// The largest difference, per component, between `a` turned by
/// `X5_IMU.rig_from_body` (or `q`) and `b`.
fn worst(q: DQuat, a: [f64; 3], b: [f64; 3]) -> f64 {
    let a = turn(q, a);
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max)
}

/// Half a count at each scale, as the reading's quantisation allows, and
/// a margin for the arithmetic's rounding far below it.
const HALF_COUNT_G: f64 = 0.5 * 32.0 / 32768.0 * (1.0 + 1e-9);
const HALF_COUNT_RAD_S: f64 = 0.5 * 2000.0 / 32768.0 * (PI / 180.0) * (1.0 + 1e-9);

/// `moving(rig)` read back, each sample turned into the rig: the largest
/// error of the force in g and of the rate in rad/s.
fn rig_errors(rig: &[([f64; 3], [f64; 3])], q: DQuat) -> (f64, f64) {
    let read = read_back(&moving(rig));
    let r: ImuRecord = parse_imu(read.imu.as_deref().unwrap(), &read.metadata).unwrap();
    assert_eq!(r.samples.len(), rig.len());
    let mut e = (0.0f64, 0.0f64);
    for (s, (rate_dps, force_g)) in r.samples.iter().zip(rig) {
        e.0 = e.0.max(worst(q, s.accel_g, *force_g));
        e.1 =
            e.1.max(worst(q, s.gyro_rad_s, rate_dps.map(f64::to_radians)));
    }
    e
}

/// A moving X5 read back and turned by `X5_IMU.rig_from_body` is the rig
/// truth to half a count: an upright camera at rest reads (−1, 0, 0) g in
/// its body and +Y in the rig (insta360.md, "The X5's IMU against the
/// picture"), and a yaw, a pitch and a roll come back about the rig's Y,
/// X and Z. The controls: the same read through body from rig, and
/// through no rotation, are off by whole g and whole rates.
#[test]
fn a_moving_imu_comes_back_in_the_rig() {
    let rig = [
        ([0.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 90.0, 0.0], [0.0, 1.0, 0.0]),
        ([-45.0, 0.0, 0.0], [0.3, 0.9, -0.2]),
        ([0.0, 0.0, 270.0], [-4.4, 0.0, 2.0]),
        ([1500.0, -1200.0, 800.0], [25.0, -20.0, 10.0]),
    ];
    let read = read_back(&moving(&rig));
    let r = parse_imu(read.imu.as_deref().unwrap(), &read.metadata).unwrap();
    assert_eq!(r.samples[0].accel_g, [-1.0, 0.0, 0.0]);
    let (g, w) = rig_errors(&rig, X5_IMU.rig_from_body);
    assert_eq!(at_most(g, HALF_COUNT_G).passes(), Some(true), "{g} g");
    assert_eq!(
        at_most(w, HALF_COUNT_RAD_S).passes(),
        Some(true),
        "{w} rad/s"
    );
    for (what, q) in [
        ("body from rig", X5_IMU.rig_from_body.conjugate()),
        ("no rotation", DQuat::IDENTITY),
    ] {
        let (g, w) = rig_errors(&rig, q);
        must_fail(
            &format!("the force read through {what}"),
            at_most(g, HALF_COUNT_G),
        );
        must_fail(
            &format!("the rate read through {what}"),
            at_most(w, HALF_COUNT_RAD_S),
        );
    }
}

/// A rig rate in °/s and force in g, inside the X5's scales.
fn sample() -> impl Strategy<Value = ([f64; 3], [f64; 3])> {
    (
        prop::array::uniform3(-1999.0f64..1999.0),
        prop::array::uniform3(-31.9f64..31.9),
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    /// Property: any moving X5, written in the rig through the plan's
    /// matrix and read back through `X5_IMU.rig_from_body`, is its truth
    /// to half a count of each scale.
    #[test]
    fn any_moving_imu_comes_back_in_the_rig(rig in prop::collection::vec(sample(), 1..8)) {
        let (g, w) = rig_errors(&rig, X5_IMU.rig_from_body);
        prop_assert!(g <= HALF_COUNT_G, "{} g", g);
        prop_assert!(w <= HALF_COUNT_RAD_S, "{} rad/s", w);
    }
}

/// Field 28 and 29 written as the X5 writes them (1.6 ms, set): the
/// frames' clock keeps 1.6 ms and δ_cam is −1.6 ms (m4-plan 3.4).
#[test]
fn field_28_gives_delta_cam() {
    let mut records = x5_like(10, FrameRate::FPS_29_97);
    records
        .metadata
        .extend([Field::double(28, 1.6), Field::varint(29, 1)]);
    records.metadata.sort_by_key(|f| f.number);
    let read = read_back(&records);
    let exposure = parse_exposure(&read.exposure.unwrap()).unwrap();
    let clock = frame_times(&exposure, &read.metadata).unwrap();
    assert_eq!(clock.gyro_offset_s, Some(0.0016));
    assert_eq!(X5_IMU.delta_cam_s(&clock), -0.0016);
    // The control: field 29 cleared, field 28 isn't used.
    records.metadata.retain(|f| f.number != 29);
    records.metadata.push(Field::varint(29, 0));
    records.metadata.sort_by_key(|f| f.number);
    let read = read_back(&records);
    let clock = frame_times(&exposure, &read.metadata).unwrap();
    must_fail(
        "field 28 used with field 29 cleared",
        X5_IMU.delta_cam_s(&clock) == -0.0016,
    );
}

/// `[x, y, z]` as glam's vector, which this crate names only through
/// sphere's quaternion (camera takes no glam of its own).
macro_rules! v3 {
    ($a:expr) => {{
        let a: [f64; 3] = $a;
        DQuat::from_xyzw(a[0], a[1], a[2], 0.0).xyz()
    }};
}

/// A turning rig for 10 s at the X5's 29.97: a yaw, a pitch, a roll and
/// then a turn about a slanted axis, with rests between, at rates up to
/// 120 °/s.
fn turning() -> Motion {
    let turn = |start_s, end_s, axis: [f64; 3], deg_per_s| Turn {
        start_s,
        end_s,
        axis: v3!(axis).normalize(),
        deg_per_s,
    };
    Motion {
        fps: 30000.0 / 1001.0,
        turns: vec![
            turn(0.5, 2.0, [0.0, 1.0, 0.0], 60.0),
            turn(2.5, 3.7, [1.0, 0.0, 0.0], -45.0),
            turn(4.0, 6.0, [0.0, 0.0, 1.0], 30.0),
            turn(6.5, 9.5, [1.0, 2.0, -0.5], 120.0),
        ],
    }
}

/// `records` read back by camera: its samples, and each sample's rig
/// time on the frames' clock, `t = (τ − E[i0] − δ_cam) · rate / fps` with
/// `rate` record 4's (frame n's picture is the rig at `n / fps`).
fn rig_times(records: &Records, fps: f64) -> (ImuRecord, Vec<f64>) {
    let read = read_back(records);
    let r = parse_imu(read.imu.as_deref().unwrap(), &read.metadata).unwrap();
    let exposure = parse_exposure(&read.exposure.unwrap()).unwrap();
    let clock = frame_times(&exposure, &read.metadata).unwrap();
    let frame_0 = clock.imu_time_s(0, &X5_IMU).unwrap();
    let rate = 1.0 / (clock.time_s(1).unwrap() - clock.time_s(0).unwrap());
    let times = r
        .samples
        .iter()
        .map(|s| (s.t_s - frame_0) * rate / fps)
        .collect();
    (r, times)
}

/// The rig's orientation, world from rig, from `records`' IMU read back
/// and integrated forward (each sample's rate held to the next sample)
/// through `mount`, started from `motion` at the first sample, against
/// `motion`'s own at each sample's rig time ([`rig_times`]): the largest
/// angle between the two, degrees, over the samples in `0..=10 s`.
fn integrated_error_deg(records: &Records, motion: &Motion, mount: DQuat) -> f64 {
    let (r, times) = rig_times(records, motion.fps);
    let mut world_from_body = motion.at(times[0]) * mount;
    let mut worst = 0.0f64;
    for (w, &t) in r.samples.windows(2).zip(&times[1..]) {
        let dt = w[1].t_s - w[0].t_s;
        let turned = v3!(w[0].gyro_rad_s) * dt;
        world_from_body = (world_from_body * DQuat::from_scaled_axis(turned)).normalize();
        if (0.0..=10.0).contains(&t) {
            let got = world_from_body * mount.inverse();
            worst = worst.max(got.angle_between(motion.at(t)).to_degrees());
        }
    }
    worst
}

/// The largest angle, degrees, between `records`' accelerometer turned
/// into the world through `mount` and `motion` and the world's up.
fn gravity_error_deg(records: &Records, motion: &Motion, mount: DQuat) -> f64 {
    let (r, times) = rig_times(records, motion.fps);
    r.samples
        .iter()
        .zip(&times)
        .map(|(s, &t)| {
            let world = motion.at(t) * mount * v3!(s.accel_g);
            world.angle_between(v3!([0.0, 1.0, 0.0])).to_degrees()
        })
        .fold(0.0f64, f64::max)
}

/// Synth's IMU items (`Records::follow`), integrated back through this
/// crate's parser and `X5_IMU`'s mount, follow `Motion::at` within 0.05°
/// over 10 s, its accelerometer reads up where the rig's up is to 0.1°,
/// and fields 28 and 29 give δ_cam; controls: the mount transposed, for
/// each (M4.8, design 4.4).
#[test]
fn synth_imu_follows_its_rigs_motion() {
    let started = std::time::Instant::now();
    let motion = turning();
    let mut records = x5_like(300, FrameRate::FPS_29_97);
    records.follow(&motion);
    let read = read_back(&records);
    assert_eq!(read.metadata.gyro_timestamp_ms, Some(insv::GYRO_OFFSET_MS));
    assert_eq!(read.metadata.has_gyro_timestamp, Some(true));
    let exposure = parse_exposure(&read.exposure.unwrap()).unwrap();
    let clock = frame_times(&exposure, &read.metadata).unwrap();
    assert_eq!(X5_IMU.delta_cam_s(&clock), -0.0016);

    let worst = integrated_error_deg(&records, &motion, X5_IMU.rig_from_body);
    let tilt = gravity_error_deg(&records, &motion, X5_IMU.rig_from_body);
    println!("synth's turning IMU integrated back: {worst:.4}° at worst over 10 s; up {tilt:.4}°");
    assert_eq!(at_most(worst, 0.05).passes(), Some(true), "{worst}°");
    assert_eq!(at_most(tilt, 0.1).passes(), Some(true), "{tilt}°");

    let transposed = X5_IMU.rig_from_body.conjugate();
    must_fail(
        "synth's IMU integrated through the mount transposed",
        at_most(integrated_error_deg(&records, &motion, transposed), 0.05),
    );
    must_fail(
        "synth's gravity through the mount transposed",
        at_most(gravity_error_deg(&records, &motion, transposed), 0.1),
    );
    println!("{:.0} ms", started.elapsed().as_secs_f64() * 1e3);
}

/// Synth's rest reads (−1, 0, 0) g in the body, display up through
/// `X5_IMU`'s mount, and a still rig's `follow` writes the same items
/// (M4.8, design 4.4); control: M4.1's rest, 1 g on the body's third
/// axis, reads as the rig's right.
#[test]
fn synth_rest_reads_up_through_the_x5_mount() {
    let records = x5_like(10, FrameRate::FPS_29_97);
    let read = read_back(&records);
    let r = parse_imu(read.imu.as_deref().unwrap(), &read.metadata).unwrap();
    let up = |accel_g: [f64; 3]| {
        (X5_IMU.rig_from_body * v3!(accel_g))
            .angle_between(v3!([0.0, 1.0, 0.0]))
            .to_degrees()
    };
    for s in &r.samples {
        assert_eq!(s.accel_g, [-1.0, 0.0, 0.0]);
        assert_eq!(at_most(up(s.accel_g), 1e-9).passes(), Some(true));
    }
    let mut followed = records.clone();
    followed.follow(&Motion::still());
    assert_eq!(followed.imu, records.imu);

    let old_rest = [0.0, 0.0, 1.0];
    must_fail(
        "M4.1's rest through the X5's mount",
        at_most(up(old_rest), 1e-9),
    );
    let right = X5_IMU.rig_from_body * v3!(old_rest);
    assert!(right.abs_diff_eq(v3!([1.0, 0.0, 0.0]), 1e-12), "{right}");
}
