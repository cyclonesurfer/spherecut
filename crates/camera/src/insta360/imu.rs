//! Record 3, the IMU, read sample by sample (m4-plan section 10; D100,
//! D107): M4.1's unit. M3's [`super::imu_span`] read its length and
//! stamps; this reads the samples, and the two exposure facts that tie
//! them to the frames.
//!
//! Record 3 comes in two forms, which field 62 (`is_raw_gyro`) tells
//! apart (insta360.md §3.4): the raw form, 20-byte items `{u64 t, u16 ax,
//! ay, az, gx, gy, gz}` in offset binary (`v − 32768`), which the X5
//! writes, and the float form, 56-byte items `{u64 t, f64 ax, ay, az (g),
//! f64 gx, gy, gz (rad/s)}`, which older cameras such as the ONE X2 do.
//! Both put the accelerometer first. The raw form's full scales are field
//! 65's (`{1 acc_range g, 2 gyro_range °/s}`, `{32, 2000}` on the X5: 1024
//! counts a g, 16.384 a °/s); without it [`parse_imu`] takes
//! telemetry-parser's defaults, 16 g and 2000 °/s, and says so
//! ([`ImuRanges::assumed`]), since on the X5 the 16 g default would read
//! gravity as 0.5 g. The stamps are µs in the raw form and ms in the float
//! form (§3.4: telemetry-parser's rule, which Pat's X5 bears out for the
//! raw form and the ONE X2's reports for the float).
//!
//! What comes out is plain data, so that this crate needn't depend on
//! `spherecut-motion` nor it on this crate (D100): each sample's stamp as
//! the camera wrote it (an `i64` in camera-clock ticks) and in seconds,
//! the accelerometer in g and the gyro in rad/s, as `[f64; 3]` in the
//! IMU's own body axes. Turning them into the rig frame is the caller's,
//! with [`X5_IMU`]'s `rig_from_body` (m4-plan section 4, D101).
//!
//! [`frame_times`] gives the frames' clock (m4-plan 3.3 and 8.1): frame
//! n was exposed at record 4's stamp `E[i0 + n]`, with i0 the index of
//! field 24's stamp in record 4 (5 at 25 and 29.97 fps, 6 at 59.94 and
//! 10 at 119.88 on Pat's X5), and the file's own field 28 when field 29
//! says it holds. [`X5_IMU`] holds what was measured of the X5's IMU
//! against its picture (m4-plan 3.4, D107): the rotation from the IMU's
//! body to the rig and the offset δ_cam between a frame's stamp and the
//! gyro's time of its picture, each with its evidence, as data in the
//! way [`super::known`] holds geometry (D61), kept here so that M3's
//! edits of `known.rs` don't collide with it.
//!
//! [`parse_imu`] and [`frame_times`] call [`spherecut_core::may_block`]
//! first (D34): an hour's IMU is 3.6 million samples. A record of more
//! than [`MAX_IMU_SAMPLES`] items is refused before anything is
//! allocated for it, in D15's style.

use std::f64::consts::PI;

use spherecut_core::may_block;
use spherecut_sphere::DQuat;
use thiserror::Error;

use super::limits::MAX_IMU_SAMPLES;
use super::{Exposure, Metadata, le64};
use crate::{CameraError, Part};

/// The IMU's record id (insta360.md §3.3).
const IMU: u8 = 3;
/// The raw form's offset: a count of 32768 is 0.
const OFFSET: i32 = 32768;
/// The raw form's counts for a full scale: `32768 / range` counts a unit.
const FULL_SCALE: f64 = 32768.0;
/// telemetry-parser's full scales when field 65 is missing (insta360.md
/// §3.4; m4-plan section 10): 16 g and 2000 °/s.
pub const DEFAULT_ACCEL_RANGE_G: f64 = 16.0;
pub const DEFAULT_GYRO_RANGE_DPS: f64 = 2000.0;

/// Which of record 3's two forms a file writes (insta360.md §3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImuForm {
    /// 20-byte items, `{u64 t_us, u16 × 6}` in offset binary: field 62
    /// set, as on the X5.
    Raw,
    /// 56-byte items, `{u64 t_ms, f64 × 6}` in g and rad/s: field 62
    /// absent or false, as on the ONE X2.
    Float,
}

impl ImuForm {
    /// The form `metadata` says record 3 holds: [`ImuForm::Raw`] when
    /// field 62 is set, [`ImuForm::Float`] otherwise.
    pub fn of(metadata: &Metadata) -> ImuForm {
        if metadata.raw_imu == Some(true) {
            ImuForm::Raw
        } else {
            ImuForm::Float
        }
    }

    /// One item's bytes: 20 raw, 56 float.
    pub const fn item_bytes(self) -> usize {
        match self {
            ImuForm::Raw => 20,
            ImuForm::Float => 56,
        }
    }

    /// The stamps' ticks a second: µs (10⁶) raw, ms (10³) float
    /// (insta360.md §3.4).
    pub const fn ticks_per_s(self) -> i64 {
        match self {
            ImuForm::Raw => 1_000_000,
            ImuForm::Float => 1000,
        }
    }

    /// The largest record 3 of this form that [`parse_imu`] takes,
    /// [`MAX_IMU_SAMPLES`] items: what to pass `read_record` as its
    /// `max` for it.
    pub const fn max_bytes(self) -> usize {
        MAX_IMU_SAMPLES * self.item_bytes()
    }
}

/// The raw form's full scales (field 65), as [`parse_imu`] scaled by
/// them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImuRanges {
    /// The accelerometer's, in g: 32 on the X5.
    pub accel_g: f64,
    /// The gyro's, in °/s: 2000 on the X5.
    pub gyro_dps: f64,
    /// True when either is telemetry-parser's default
    /// ([`DEFAULT_ACCEL_RANGE_G`], [`DEFAULT_GYRO_RANGE_DPS`]) because
    /// field 65 is missing, lacks the item or gives 0 for it; the samples
    /// are then scaled by a guess, which a caller should say.
    pub assumed: bool,
}

impl ImuRanges {
    /// The full scales `metadata`'s field 65 gives, each item missing or
    /// 0 taken as its default and flagged.
    pub fn of(metadata: &Metadata) -> ImuRanges {
        let [accel, gyro] = metadata.imu_ranges.unwrap_or([0, 0]);
        let or = |v: u32, default: f64| match v {
            0 => default,
            v => f64::from(v),
        };
        ImuRanges {
            accel_g: or(accel, DEFAULT_ACCEL_RANGE_G),
            gyro_dps: or(gyro, DEFAULT_GYRO_RANGE_DPS),
            assumed: accel == 0 || gyro == 0,
        }
    }
}

/// One IMU sample, in the IMU's own body axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImuSample {
    /// The stamp as the camera wrote it, in its clock's ticks (µs raw, ms
    /// float: [`ImuRecord::ticks_per_s`]). The file's u64 is read as
    /// field 24 is: a stamp past `i64::MAX` wraps, which no camera's
    /// clock comes near.
    pub t: i64,
    /// The stamp in seconds on the camera's clock: `t / ticks_per_s`.
    pub t_s: f64,
    /// The accelerometer, in g: what it reads at rest is about 1 g up.
    pub accel_g: [f64; 3],
    /// The rotation rate, in rad/s, right-handed (m4-plan 3.2:
    /// `dR_wb/dt = R_wb [ω_b]×`).
    pub gyro_rad_s: [f64; 3],
}

/// Record 3, read.
#[derive(Debug, Clone, PartialEq)]
pub struct ImuRecord {
    /// The form it was read in, by field 62.
    pub form: ImuForm,
    /// Its stamps' ticks a second, by its form.
    pub ticks_per_s: i64,
    /// The full scales the raw form was scaled by; `None` for the float
    /// form, whose values are in g and rad/s already.
    pub ranges: Option<ImuRanges>,
    /// The samples in the order stored. Neither their order nor their
    /// values are checked: a float item's NaN stays a NaN.
    pub samples: Vec<ImuSample>,
}

/// Reads record 3's payload in the form `metadata` names ([`ImuForm::of`],
/// field 62), scaling a raw one by field 65's ranges ([`ImuRanges::of`]).
///
/// A payload of more than [`MAX_IMU_SAMPLES`] items is
/// [`CameraError::TooLarge`] in `Part::Record(3)`, at the first byte past
/// the limit and before anything is allocated; one that isn't whole items
/// of its form is [`CameraError::BadSize`] at the first byte of the part
/// item. An empty record is one with no samples.
///
/// Field 62 alone chooses the form, as telemetry-parser's does: a raw
/// record whose metadata lacks field 62 (an edited or rewritten file) is
/// read as float. Its length is `BadSize` unless it is a multiple of 280
/// bytes (14 raw items, 5 float ones), when its bytes come back as float
/// samples of nonsense. Nothing here flags that; a caller that must can
/// check the samples' rate against [`super::imu_span`]'s.
///
/// It calls [`spherecut_core::may_block`] first, so on the UI thread it
/// panics in a debug build.
pub fn parse_imu(bytes: &[u8], metadata: &Metadata) -> Result<ImuRecord, CameraError> {
    may_block("parsing an Insta360 file's IMU record");
    parse_up_to(bytes, metadata, MAX_IMU_SAMPLES)
}

/// [`parse_imu`] with `max` items for its limit, which the tests lower.
fn parse_up_to(bytes: &[u8], metadata: &Metadata, max: usize) -> Result<ImuRecord, CameraError> {
    let form = ImuForm::of(metadata);
    let item = form.item_bytes();
    let limit = max.saturating_mul(item);
    if bytes.len() > limit {
        return Err(CameraError::TooLarge {
            part: Part::Record(IMU),
            size: bytes.len() as u64,
            limit: limit as u64,
            offset: limit as u64,
        });
    }
    let part = bytes.len() % item;
    if part != 0 {
        return Err(CameraError::BadSize {
            id: IMU,
            size: bytes.len() as u64,
            offset: (bytes.len() - part) as u64,
        });
    }
    let ticks_per_s = form.ticks_per_s();
    let stamp = |item: &[u8]| {
        let t = le64(item, 0) as i64;
        (t, t as f64 / ticks_per_s as f64)
    };
    let (ranges, samples) = match form {
        ImuForm::Raw => {
            let r = ImuRanges::of(metadata);
            let accel = r.accel_g / FULL_SCALE;
            let gyro = r.gyro_dps / FULL_SCALE * (PI / 180.0);
            let samples = bytes
                .chunks_exact(item)
                .map(|item| {
                    let (t, t_s) = stamp(item);
                    let v = |k: usize| f64::from(i32::from(le16(item, 8 + 2 * k)) - OFFSET);
                    ImuSample {
                        t,
                        t_s,
                        accel_g: [0, 1, 2].map(|k| v(k) * accel),
                        gyro_rad_s: [3, 4, 5].map(|k| v(k) * gyro),
                    }
                })
                .collect();
            (Some(r), samples)
        }
        ImuForm::Float => {
            let samples = bytes
                .chunks_exact(item)
                .map(|item| {
                    let (t, t_s) = stamp(item);
                    let v = |k: usize| f64::from_bits(le64(item, 8 + 8 * k));
                    ImuSample {
                        t,
                        t_s,
                        accel_g: [0, 1, 2].map(v),
                        gyro_rad_s: [3, 4, 5].map(v),
                    }
                })
                .collect();
            (None, samples)
        }
    };
    Ok(ImuRecord {
        form,
        ticks_per_s,
        ranges,
        samples,
    })
}

/// The little-endian u16 at byte `at` of `b`, or 0 past its end, which
/// its callers' lengths rule out.
fn le16(b: &[u8], at: usize) -> u16 {
    b.get(at..)
        .and_then(|b| b.first_chunk::<2>())
        .map_or(0, |w| u16::from_le_bytes(*w))
}

/// The frames' clock, from record 4 and the metadata (m4-plan 3.3, 8.1).
#[derive(Debug, Clone, PartialEq)]
pub struct FrameClock {
    /// The index of field 24's stamp, the first frame's, in record 4: 5
    /// at 25 and 29.97 fps, 6 at 59.94 and 10 at 119.88 on Pat's X5.
    pub i0: usize,
    /// Record 4's stamps, every item's, in the IMU's ticks (µs on the
    /// X5): frame n's is `stamps[i0 + n]` ([`FrameClock::stamp`]). The
    /// record runs a few items past the last frame, so its length isn't
    /// the frame count.
    pub stamps: Vec<i64>,
    /// The stamps' ticks a second, as the IMU's ([`ImuForm::ticks_per_s`]
    /// of the file's form).
    pub ticks_per_s: i64,
    /// Field 28 in seconds when field 29 says it holds (0.0016 on Pat's
    /// X5), else `None`: the file's own offset, recorded. What M4 uses is
    /// [`ImuModel::delta_cam_s`].
    pub gyro_offset_s: Option<f64>,
}

impl FrameClock {
    /// Frame `n`'s exposure stamp, `E[i0 + n]`, in ticks; `None` past
    /// record 4's end.
    pub fn stamp(&self, n: usize) -> Option<i64> {
        self.stamps.get(self.i0.checked_add(n)?).copied()
    }

    /// Frame `n`'s exposure stamp in seconds on the camera's clock.
    pub fn time_s(&self, n: usize) -> Option<f64> {
        self.stamp(n).map(|t| t as f64 / self.ticks_per_s as f64)
    }

    /// Where the gyro saw frame `n`'s picture, seconds on the IMU's clock:
    /// the exposure stamp plus the model's δ_cam for this file,
    /// `E[i0 + n] + δ_cam` ([`ImuModel::delta_cam_s`], m4-plan 3.3 and
    /// 3.4). This is the frame time motion's stabilisation and Sync take:
    /// the IMU's samples' `t_s` are on the same clock, and a video's pts
    /// seconds are not (field 24 alone puts them 32.75 s apart on Pat's
    /// X5). `None` past record 4's end.
    pub fn imu_time_s(&self, n: usize, model: &ImuModel) -> Option<f64> {
        self.time_s(n).map(|t| t + model.delta_cam_s(self))
    }
}

/// Why [`frame_times`] can't place the frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum FrameClockError {
    /// The metadata has no field 24, the first frame's stamp.
    #[error("the metadata has no first-frame time (field 24), so the frames can't be placed")]
    NoFirstFrame,
    /// Field 24's stamp is none of record 4's.
    #[error("the first frame's time (field 24, {first}) is none of the exposure record's stamps")]
    FirstFrameNotExposed { first: i64 },
}

/// The frames' clock: record 4's stamps (`exposure`, from
/// [`super::parse_exposure`]), the index i0 of field 24's stamp among
/// them (the first, should two be equal), and field 28 in seconds when
/// field 29 is set.
///
/// No field 24 is [`FrameClockError::NoFirstFrame`], and a field 24
/// that no stamp equals [`FrameClockError::FirstFrameNotExposed`]: an
/// edited file's, whose frames need Sync (m4-plan 8.2). It calls
/// [`spherecut_core::may_block`] first.
pub fn frame_times(
    exposure: &[Exposure],
    metadata: &Metadata,
) -> Result<FrameClock, FrameClockError> {
    may_block("placing an Insta360 file's frames on its IMU's clock");
    let first = metadata
        .first_frame_us
        .ok_or(FrameClockError::NoFirstFrame)?;
    let stamps: Vec<i64> = exposure.iter().map(|e| e.t_us as i64).collect();
    let i0 = stamps
        .iter()
        .position(|&t| t == first)
        .ok_or(FrameClockError::FirstFrameNotExposed { first })?;
    let gyro_offset_s = match (metadata.has_gyro_timestamp, metadata.gyro_timestamp_ms) {
        (Some(true), Some(ms)) => Some(ms / 1000.0),
        _ => None,
    };
    Ok(FrameClock {
        i0,
        stamps,
        ticks_per_s: ImuForm::of(metadata).ticks_per_s(),
        gyro_offset_s,
    })
}

/// What was measured of a camera model's IMU against its picture
/// (m4-plan 3.4, D107), as data with its evidence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImuModel {
    /// The model, by `known`'s name for it.
    pub model: &'static str,
    /// Field 2 as the model's files hold it (`"Insta360 X5"`), which
    /// [`ImuModel::of`] finds the model by.
    pub field_2: &'static str,
    /// `M = R_rb`, rig from body: a direction in the IMU's axes `d_body`
    /// is `M · d_body` in the rig's (D33's +X right, +Y up, −Z forward,
    /// lens 0 forward), and a body rate turns the same way.
    pub rig_from_body: DQuat,
    /// Where `rig_from_body` comes from.
    pub rig_from_body_evidence: &'static str,
    /// δ_cam when the file gives no field 28: frame n's picture is the
    /// gyro's at `E[i0 + n] + δ_cam`, in seconds.
    pub delta_cam_default_s: f64,
    /// Where δ_cam comes from.
    pub delta_cam_evidence: &'static str,
}

impl ImuModel {
    /// The model whose files' field 2 is `metadata`'s, among
    /// [`IMU_MODELS`]; `None` for a model nothing was measured of, whose
    /// mount and δ then come from Sync (m4-plan 8.2), never assumed from
    /// another model's (unlike `known`'s geometry, a wrong mount turns
    /// the stabilisation the wrong way).
    pub fn of(metadata: &Metadata) -> Option<&'static ImuModel> {
        let field_2 = metadata.model.as_deref()?;
        IMU_MODELS.iter().find(|m| m.field_2 == field_2)
    }

    /// The model by `known`'s name for it (`"X5"`), among [`IMU_MODELS`].
    pub fn named(model: &str) -> Option<&'static ImuModel> {
        IMU_MODELS.iter().find(|m| m.model == model)
    }

    /// δ_cam for a file whose frames' clock is `clock`, in seconds: minus
    /// the file's field 28 when field 29 sets it
    /// ([`FrameClock::gyro_offset_s`]) and that is finite, else
    /// [`ImuModel::delta_cam_default_s`] (m4-plan 3.4, D107).
    pub fn delta_cam_s(&self, clock: &FrameClock) -> f64 {
        match clock.gyro_offset_s {
            Some(s) if s.is_finite() => -s,
            _ => self.delta_cam_default_s,
        }
    }
}

/// Every camera model whose IMU was measured against its picture, one row
/// a model: what [`ImuModel::of`] and [`ImuModel::named`] look in.
pub const IMU_MODELS: &[ImuModel] = &[X5_IMU];

/// The X5's IMU (m4-plan 3.4, D107).
///
/// Rig from body is the signed permutation rig +X = body +Z, rig +Y =
/// body −X, rig −Z = body +Y: as a matrix (rows) `[[0, 0, 1], [−1, 0, 0],
/// [0, −1, 0]]`, det +1, the quaternion `(x, y, z, w) = (−½, ½, −½, ½)`, a
/// turn of 120° about `(−1, 1, −1)/√3`. So an upright X5 at rest reads
/// about (−1, 0, 0) g. δ_cam is −1.5 ms, or minus field 28 (1.6 ms on
/// Pat's X5) when field 29 is set.
pub const X5_IMU: ImuModel = ImuModel {
    model: "X5",
    field_2: "Insta360 X5",
    rig_from_body: DQuat::from_xyzw(-0.5, 0.5, -0.5, 0.5),
    rig_from_body_evidence: "D107, m4-plan 3.4: measured on 75 pairs of consecutive frames of \
        takes 009 and 010 (Pat's X5, firmware v1.1.22_build1), the picture's rotation (SIFT, \
        RANSAC, Kabsch on M3.6's provisional stitch) against the integrated gyro: the free \
        Kabsch fit is 2.8° from this signed permutation, inside its bootstrap spread (1.0° at \
        the median, 2.1° at the 95th percentile), and the permutation's median residual \
        (0.117°) is below the free fit's (0.136°); the accelerometer shares the gyro's axes \
        (m4-plan 3.2); provisional until takes 14 and 15 settle the stitch (M3.12)",
    delta_cam_default_s: -0.0015,
    delta_cam_evidence: "D107, m4-plan 3.4: on the same 75 pairs the median residual is \
        lowest at −1.5 ms (0.136°) and within 0.01° of it from −3 to −1 ms, so δ_cam is known \
        to about ±2 ms; that is field 28's 1.6 ms with the sign \"gyro behind the stamp\", so \
        a file whose field 29 is set gives −field 28, and −1.5 ms is used otherwise",
};

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use proptest::prelude::*;
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// The X5's metadata as far as the IMU goes: raw, `{32, 2000}`, field
    /// 28 1.6 ms and field 29 set, field 24 at 1 s.
    fn x5() -> Metadata {
        Metadata {
            first_frame_us: Some(1_000_000),
            gyro_timestamp_ms: Some(1.6),
            has_gyro_timestamp: Some(true),
            raw_imu: Some(true),
            imu_ranges: Some([32, 2000]),
            ..Metadata::default()
        }
    }

    /// A raw item.
    fn raw(t: u64, v: [u16; 6]) -> Vec<u8> {
        let mut b = t.to_le_bytes().to_vec();
        b.extend(v.iter().flat_map(|v| v.to_le_bytes()));
        b
    }

    /// A float item.
    fn float(t: u64, v: [f64; 6]) -> Vec<u8> {
        let mut b = t.to_le_bytes().to_vec();
        b.extend(v.iter().flat_map(|v| v.to_le_bytes()));
        b
    }

    /// The raw form: offset binary, accelerometer first, 1024 counts a g
    /// and 16.384 a °/s at the X5's `{32, 2000}`, the stamps in µs.
    #[test]
    fn the_raw_form_is_scaled_by_field_65() {
        let bytes = [
            raw(
                1_000_000,
                [32768 - 1024, 32768, 32768 + 512, 32768 + 16384, 32768, 0],
            ),
            raw(1_001_000, [0, 65535, 32768, 32768, 32768 - 16384, 65535]),
        ]
        .concat();
        let r = parse_imu(&bytes, &x5()).unwrap();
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
        let [a, b] = &r.samples[..] else {
            panic!("{:?}", r.samples);
        };
        assert_eq!((a.t, a.t_s), (1_000_000, 1.0));
        assert_eq!((b.t, b.t_s), (1_001_000, 1.001));
        assert_eq!(a.accel_g, [-1.0, 0.0, 0.5]);
        // 16384 counts: 1000 °/s.
        let deg = PI / 180.0;
        assert_eq!(a.gyro_rad_s, [1000.0 * deg, 0.0, -2000.0 * deg]);
        // The ends of offset binary: 0 is −32768, 65535 is +32767.
        assert_eq!(b.accel_g, [-32.0, 32767.0 / 1024.0, 0.0]);
        assert_eq!(
            b.gyro_rad_s,
            [0.0, -1000.0 * deg, 32767.0 * (2000.0 / 32768.0 * deg)]
        );
        // The control: read as two's complement rather than offset
        // binary, the resting count isn't 0.
        let twos = |v: u16| f64::from(v as i16);
        must_fail("32768 read as two's complement", twos(32768) == 0.0);
    }

    /// Without field 65, or with an item missing or 0, the raw form takes
    /// telemetry-parser's 16 g and 2000 °/s for it, flagged.
    #[test]
    fn missing_ranges_are_the_defaults_flagged() {
        let bytes = raw(5, [32768 + 2048, 32768, 32768, 32768 + 16384, 32768, 32768]);
        for (ranges, accel, gyro) in [
            (None, 16.0, 2000.0),
            (Some([0, 0]), 16.0, 2000.0),
            (Some([32, 0]), 32.0, 2000.0),
            (Some([0, 500]), 16.0, 500.0),
        ] {
            let m = Metadata {
                imu_ranges: ranges,
                ..x5()
            };
            let r = parse_imu(&bytes, &m).unwrap();
            let want = ImuRanges {
                accel_g: accel,
                gyro_dps: gyro,
                assumed: true,
            };
            assert_eq!(r.ranges, Some(want), "{ranges:?}");
            assert_eq!(r.samples[0].accel_g[0], 2048.0 * accel / 32768.0);
            assert_eq!(
                r.samples[0].gyro_rad_s[0],
                16384.0 * gyro / 32768.0 * (PI / 180.0)
            );
        }
        // The control: the X5's own ranges aren't flagged, and at the
        // 16 g default its gravity reads 0.5 g.
        let x5_ranges = ImuRanges::of(&x5());
        must_fail("the X5's field 65 flagged", x5_ranges.assumed);
        let at_rest = raw(0, [32768 + 1024, 32768, 32768, 32768, 32768, 32768]);
        let defaulted = parse_imu(
            &at_rest,
            &Metadata {
                imu_ranges: None,
                ..x5()
            },
        )
        .unwrap();
        assert_eq!(defaulted.samples[0].accel_g[0], 0.5);
    }

    /// The float form (field 62 absent or false): 56-byte items, the
    /// values as stored in g and rad/s, the stamps in ms, no ranges.
    #[test]
    fn the_float_form_is_read_as_stored() {
        let v = [0.01, -0.98, 0.2, 0.5, -1.25, 3.0];
        let bytes = [float(2_000, v), float(2_002, v.map(|x| -x))].concat();
        for raw_imu in [None, Some(false)] {
            let m = Metadata { raw_imu, ..x5() };
            let r = parse_imu(&bytes, &m).unwrap();
            assert_eq!(r.form, ImuForm::Float);
            assert_eq!(r.ticks_per_s, 1000);
            assert_eq!(r.ranges, None);
            assert_eq!(r.samples.len(), 2);
            assert_eq!((r.samples[0].t, r.samples[0].t_s), (2000, 2.0));
            assert_eq!((r.samples[1].t, r.samples[1].t_s), (2002, 2.002));
            assert_eq!(r.samples[0].accel_g, [0.01, -0.98, 0.2]);
            assert_eq!(r.samples[0].gyro_rad_s, [0.5, -1.25, 3.0]);
            assert_eq!(r.samples[1].gyro_rad_s, [-0.5, 1.25, -3.0]);
        }
        // The control: the same bytes taken as raw aren't whole items
        // (112 = 5 × 20 + 12).
        let e = must_fail("float items read as raw", parse_imu(&bytes, &x5()));
        assert!(
            matches!(
                e,
                CameraError::BadSize {
                    id: 3,
                    size: 112,
                    offset: 100
                }
            ),
            "{e:?}"
        );
    }

    /// A payload that isn't whole items of its form is `BadSize` at the
    /// part item; an empty one has no samples.
    #[test]
    fn bad_sizes() {
        let float_m = Metadata {
            raw_imu: None,
            ..x5()
        };
        for (m, len, at) in [
            (x5(), 41, 40),
            (x5(), 19, 0),
            (x5(), 56, 40),
            (float_m.clone(), 57, 56),
            (float_m.clone(), 20, 0),
            (float_m.clone(), 60, 56),
        ] {
            let e = must_fail(&format!("{len} bytes"), parse_imu(&vec![0; len], &m));
            assert!(
                matches!(e, CameraError::BadSize { id: 3, size, offset }
                    if (size, offset) == (len as u64, at)),
                "{len}: {e:?}"
            );
        }
        for m in [x5(), float_m] {
            let r = parse_imu(&[], &m).unwrap();
            assert!(r.samples.is_empty());
        }
        let r = parse_imu(&[0; 40], &x5()).unwrap();
        assert_eq!(r.samples.len(), 2);
    }

    /// `MAX_IMU_SAMPLES` is 2 h at 2 kHz, and a record past the limit is
    /// `TooLarge` at the first byte past it; one at the limit parses.
    #[test]
    fn limits() {
        assert_eq!(MAX_IMU_SAMPLES, 14_400_000);
        assert_eq!(MAX_IMU_SAMPLES, 2 * 3600 * 2000);
        assert_eq!(ImuForm::Raw.max_bytes(), 288_000_000);
        assert_eq!(ImuForm::Float.max_bytes(), 806_400_000);
        let float_m = Metadata {
            raw_imu: None,
            ..x5()
        };
        for (m, item) in [(x5(), 20), (float_m, 56)] {
            let at_limit = vec![0; 3 * item];
            assert_eq!(parse_up_to(&at_limit, &m, 3).unwrap().samples.len(), 3);
            let over = vec![0; 4 * item];
            let e = must_fail("a record past the limit", parse_up_to(&over, &m, 3));
            assert!(
                matches!(e, CameraError::TooLarge { part: Part::Record(3), size, limit, offset }
                    if (size, limit, offset) == (4 * item as u64, 3 * item as u64, 3 * item as u64)),
                "{e:?}"
            );
            // Over the limit and not whole items: the limit first.
            let e = parse_up_to(&vec![0; 4 * item + 1], &m, 3).unwrap_err();
            assert!(matches!(e, CameraError::TooLarge { .. }), "{e:?}");
        }
    }

    /// The frames' clock: i0 is field 24's index in record 4, field 28 is
    /// kept only when field 29 is set, and a file without field 24 or
    /// whose field 24 isn't a stamp is refused.
    #[test]
    fn frame_times_place_the_frames() {
        let exposure: Vec<Exposure> = (0..12)
            .map(|i| Exposure {
                t_us: 1_000_000 - 5 * 33_367 + i * 33_367,
                seconds: 0.002,
            })
            .collect();
        let c = frame_times(&exposure, &x5()).unwrap();
        assert_eq!(c.i0, 5);
        assert_eq!(c.stamps.len(), 12);
        assert_eq!(c.stamp(0), Some(1_000_000));
        assert_eq!(c.stamp(1), Some(1_033_367));
        assert_eq!(c.stamp(6), Some(exposure[11].t_us as i64));
        assert_eq!(c.stamp(7), None);
        assert_eq!(c.stamp(usize::MAX), None);
        assert_eq!(c.time_s(0), Some(1.0));
        assert_eq!(c.ticks_per_s, 1_000_000);
        assert_eq!(c.gyro_offset_s, Some(0.0016));
        assert_eq!(X5_IMU.delta_cam_s(&c), -0.0016);
        // The frame's time on the IMU's clock: the stamp plus δ_cam, so
        // 1.6 ms before frame 0's stamp here; None past record 4.
        assert_eq!(c.imu_time_s(0, &X5_IMU), Some(1.0 - 0.0016));
        assert_eq!(c.imu_time_s(1, &X5_IMU), Some(1.033367 - 0.0016));
        assert_eq!(c.imu_time_s(7, &X5_IMU), None);

        // Field 28 without 29, or 29 false: not kept, and δ_cam is the
        // measured −1.5 ms.
        for (has, ms) in [
            (None, Some(1.6)),
            (Some(false), Some(1.6)),
            (Some(true), None),
        ] {
            let m = Metadata {
                has_gyro_timestamp: has,
                gyro_timestamp_ms: ms,
                ..x5()
            };
            let c = frame_times(&exposure, &m).unwrap();
            assert_eq!(c.gyro_offset_s, None, "{has:?} {ms:?}");
            assert_eq!(X5_IMU.delta_cam_s(&c), -0.0015);
        }
        let nan = Metadata {
            gyro_timestamp_ms: Some(f64::NAN),
            ..x5()
        };
        let c = frame_times(&exposure, &nan).unwrap();
        assert_eq!(X5_IMU.delta_cam_s(&c), -0.0015);

        let none = Metadata {
            first_frame_us: None,
            ..x5()
        };
        assert_eq!(
            must_fail("no field 24", frame_times(&exposure, &none)),
            FrameClockError::NoFirstFrame
        );
        let off = Metadata {
            first_frame_us: Some(1_000_001),
            ..x5()
        };
        assert_eq!(
            must_fail("field 24 a µs late", frame_times(&exposure, &off)),
            FrameClockError::FirstFrameNotExposed { first: 1_000_001 }
        );
        // The first of two equal stamps.
        let mut twice = exposure.clone();
        twice[7].t_us = 1_000_000;
        assert_eq!(frame_times(&twice, &x5()).unwrap().i0, 5);
    }

    /// The model's IMU by its files' field 2 or `known`'s name; none for
    /// a model nothing was measured of, and none without field 2.
    #[test]
    fn the_imu_model_by_field_2() {
        let named = Metadata {
            model: Some("Insta360 X5".to_owned()),
            ..x5()
        };
        assert_eq!(ImuModel::of(&named), Some(&X5_IMU));
        assert_eq!(ImuModel::named("X5"), Some(&X5_IMU));
        let x4 = Metadata {
            model: Some("Insta360 X4".to_owned()),
            ..x5()
        };
        assert_eq!(ImuModel::of(&x4), None);
        assert_eq!(ImuModel::of(&x5()), None);
        assert_eq!(ImuModel::named("Insta360 X5"), None);
    }

    /// `q` turning `v`, as a pure quaternion (`q v q*`): the camera crate
    /// has sphere's `DQuat` but not glam's vectors (D100's no new
    /// dependency).
    fn turn(q: DQuat, v: [f64; 3]) -> [f64; 3] {
        let p = q * DQuat::from_xyzw(v[0], v[1], v[2], 0.0) * q.conjugate();
        [p.x, p.y, p.z]
    }

    /// X5_IMU's rig from body is the permutation D107 names: rig +X =
    /// body +Z, rig +Y = body −X, rig −Z = body +Y, so the matrix m4-plan
    /// 3.4 gives, `[[0, 0, 1], [−1, 0, 0], [0, −1, 0]]` (det +1), column by
    /// column; a unit quaternion; and an upright X5's resting reading,
    /// (−1, 0, 0) g, is up in the rig.
    #[test]
    fn the_x5s_rig_from_body() {
        let q = X5_IMU.rig_from_body;
        assert_eq!(q.length_squared(), 1.0);
        assert_eq!(turn(q, [0.0, 0.0, 1.0]), [1.0, 0.0, 0.0]);
        assert_eq!(turn(q, [-1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
        assert_eq!(turn(q, [0.0, 1.0, 0.0]), [0.0, 0.0, -1.0]);
        // The plan's matrix, by rows, against q's columns.
        let m = [[0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]];
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        assert_eq!(det, 1.0);
        for (j, e) in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
            .iter()
            .enumerate()
        {
            let col = turn(q, *e);
            assert_eq!(col, [m[0][j], m[1][j], m[2][j]], "column {j}");
        }
        assert_eq!(turn(q, [-1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
        // The controls: body from rig taken for rig from body, and rig +Y
        // = body +X, aren't it.
        must_fail(
            "body from rig taken for rig from body",
            turn(q.conjugate(), [0.0, 0.0, 1.0]) == [1.0, 0.0, 0.0],
        );
        must_fail(
            "rig +Y = body +X",
            turn(q, [1.0, 0.0, 0.0]) == [0.0, 1.0, 0.0],
        );
        for evidence in [X5_IMU.rig_from_body_evidence, X5_IMU.delta_cam_evidence] {
            assert!(evidence.contains("D107"), "{evidence}");
            assert!(evidence.contains("m4-plan 3.4"), "{evidence}");
        }
        assert_eq!(X5_IMU.delta_cam_default_s, -0.0015);
    }

    proptest! {
        /// Property: every raw item reads as `(v − 32768) · range /
        /// 32768`, its stamp as the u64 written, whatever the counts and
        /// ranges; and a record reads as its items one by one.
        #[test]
        fn raw_items_read_as_written(
            items in proptest::collection::vec((any::<u64>(), any::<[u16; 6]>()), 0..20),
            accel in 1u32..=64,
            gyro in 1u32..=4000,
        ) {
            let m = Metadata { imu_ranges: Some([accel, gyro]), ..x5() };
            let bytes: Vec<u8> = items.iter().flat_map(|&(t, v)| raw(t, v)).collect();
            let r = parse_imu(&bytes, &m).unwrap();
            prop_assert_eq!(r.samples.len(), items.len());
            for (s, &(t, v)) in r.samples.iter().zip(&items) {
                prop_assert_eq!(s.t, t as i64);
                prop_assert_eq!(s.t_s, t as i64 as f64 / 1e6);
                for k in 0..3 {
                    let a = f64::from(i32::from(v[k]) - 32768) * (f64::from(accel) / 32768.0);
                    prop_assert_eq!(s.accel_g[k], a);
                    let g = f64::from(i32::from(v[k + 3]) - 32768)
                        * (f64::from(gyro) / 32768.0 * (PI / 180.0));
                    prop_assert_eq!(s.gyro_rad_s[k], g);
                    prop_assert!(s.accel_g[k].abs() <= f64::from(accel));
                    prop_assert!(s.gyro_rad_s[k].abs() <= f64::from(gyro).to_radians() * (1.0 + 1e-12));
                }
                let one = parse_imu(&raw(t, v), &m).unwrap();
                prop_assert_eq!(&one.samples[..], std::slice::from_ref(s));
            }
        }

        /// Property: every float item reads as its doubles, bit for bit.
        #[test]
        fn float_items_read_as_written(
            items in proptest::collection::vec((any::<u64>(), any::<[u64; 6]>()), 0..20),
        ) {
            let m = Metadata { raw_imu: None, ..x5() };
            let bytes: Vec<u8> = items
                .iter()
                .flat_map(|&(t, v)| float(t, v.map(f64::from_bits)))
                .collect();
            let r = parse_imu(&bytes, &m).unwrap();
            prop_assert_eq!(r.samples.len(), items.len());
            for (s, &(t, v)) in r.samples.iter().zip(&items) {
                prop_assert_eq!(s.t, t as i64);
                prop_assert_eq!(s.t_s, t as i64 as f64 / 1e3);
                let got: Vec<u64> = s.accel_g.iter().chain(&s.gyro_rad_s).map(|x| x.to_bits()).collect();
                prop_assert_eq!(&got[..], &v[..]);
            }
        }
    }
}
