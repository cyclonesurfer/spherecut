//! Stitch profiles at the store's level (M3 plan 17): section 17's tests
//! 1, 2, 3, 5 and 6 (save then load is identity; another serial's stitch
//! profile isn't offered; editing a stitch profile leaves a project
//! unchanged; a corrupt one is listed with its error, never applied; an
//! atomic write under a full-disk fake leaves no file), and the store's
//! own rules: its place under a config home, the geometry kept only when
//! fitted or the user's, the edits that apply a stitch profile as one
//! undo step, another calibration's warning, another camera's refusal,
//! the camera's folder and a stitch profile's name, the per-camera
//! default, and every call's `may_block`. Section 17's test 4, a project
//! whose stitch profile was deleted rendering the same, is render's
//! (tests/project.rs).
//!
//! The suite's source is a `DualFisheye` built by hand, with camera
//! strings of its own and never Pat's, and the suite writes no camera
//! file. M3.16 unit (a) builds it.
//!
//! Budget (4.1 rule 5, 19.6): its 0.7 s share of 19.6's "exposure and
//! profiles ≤ 3 s each", not camera's 1 s, which camera's other suites
//! keep. The share is unmeasured: the unit measures it and reports what
//! it takes, and never meets it by cutting a check, a control or a
//! fixture. The property's 100,000-case run is apart, under
//! `cargo xtask props`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use proptest::array::{uniform2, uniform3, uniform4};
use proptest::prelude::*;
use spherecut_camera::profile::{
    self, Applying, CameraPart, Loaded, OtherCalibration, Profile, ProfileError,
};
use spherecut_core::project::{
    CalibSnapshot, Camera, Caps, DualFisheye, Edit, EditError, Fingerprint, Gains, History,
    INITIAL_VIEW, Media, MediaId, MediaVideo, Origin, Project, RawStrings, Source,
};
use spherecut_core::{FrameRate, Time};
use spherecut_sphere::DQuat;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, CalibTerms, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, LensCalib,
    LensTune, QuarterTurn, Status, TranslationConv, Tune, TurnAxis,
};
use spherecut_testkit::control::must_fail;

/// The suite's share, in seconds, of M3 plan 19.6's profiles row: printed
/// against, never enforced.
const BUDGET_S: f64 = 0.7;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the suite has run, against the suite's share. The tests run
/// side by side, so the last line printed is the suite's time.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    BEGAN.get_or_init(Instant::now);
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        let suite = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s share of profiles' 3 s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// The suite's camera: the X5's make and model and synth's firmware, as
/// core's `x5_shaped` names them, with a serial of the suite's own, never
/// Pat's (F137).
fn suite_camera() -> Camera {
    Camera {
        make: Some("Insta360".into()),
        model: Some("Insta360 X5".into()),
        firmware: Some("v1.1.22_build1".into()),
        serial: Some("STITCHSUITE1".into()),
    }
}

/// The suite's source: a camera file's two lenses in the X5's shape,
/// built by hand as core's `x5_shaped` builds one (its calibration, the
/// repo's own: synth's `x5_like_v6` numbers with their last digits
/// changed and the distortion cut to the radial terms), the suite's
/// camera, and Fixed gains, so that a change to the gains would show.
fn suite_source() -> DualFisheye {
    let block = |fx: f64, fy: f64, cx: f64, cy: f64, ypr_deg, t_m, d: [f64; 4]| LensCalib {
        xi: 2.0,
        fx,
        fy,
        cx,
        cy,
        ypr_deg,
        t_m,
        terms: CalibTerms::V6 {
            d: std::array::from_fn(|i| d.get(i).copied().unwrap_or(0.0)),
        },
    };
    let raw = RawStrings {
        v1: None,
        v2: None,
        v3: None,
        v6: Some("a V6 string of the suite's own".into()),
    };
    DualFisheye {
        camera: suite_camera(),
        tracks: [0, 1],
        front_track: 0,
        calibration: CalibSnapshot {
            canvas: [10752, 5376],
            window: [5312, 5312],
            window_offset: [0, 0],
            hash: raw.hash(),
            raw,
            v3: None,
            v6: Some([
                block(
                    4277.56,
                    4277.23,
                    2704.7,
                    2673.4,
                    [0.31, -0.22, 90.47],
                    [0.0; 3],
                    [0.28032991, 0.89045402, 2.04927581, -8.05179784],
                ),
                block(
                    4284.44,
                    4284.72,
                    2669.2,
                    2703.3,
                    [-0.26, 0.33, 89.32],
                    [-0.00447, 0.000018, -0.0322],
                    [0.27665338, 0.98522977, 1.83605261, -7.99374482],
                ),
            ]),
        },
        geometry: Geometry {
            binding: Binding::Reversed,
            canvas: CanvasMap::C,
            extrinsics: Extrinsics::Stored(EulerConv::PLACEHOLDER),
            turn: TurnAxis::Y,
            tz: TranslationConv::AsStored,
            upright: QuarterTurn::Zero,
            generation: Generation::V6,
            v6: V6Reading::RADIAL_ONLY,
            status: Status::Provisional,
            evidence: "placeholder until the fit".into(),
        },
        tune: Tune::default(),
        gains: Gains::Fixed {
            rgb: [[1.05, 1.0, 0.95], [0.97, 1.0, 1.03]],
        },
        profile: None,
    }
}

/// A 10 s camera file of two 3840² lenses whose source is
/// [`suite_source`], as core's `common::media` and `camera_project` make
/// one, at a path in the suite's own temporary folder, which need not
/// exist.
fn suite_media() -> Media {
    Media {
        id: MediaId::NEW,
        path: Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("profile-suite")
            .join("VID_20250101_120000_00_001.insv"),
        fingerprint: Fingerprint {
            bytes: 1_000_000,
            head: "0123456789abcdef".into(),
        },
        video: MediaVideo {
            stream: 0,
            width: 3840,
            height: 3840,
            rate: FrameRate::FPS_30,
            duration: Time::from_secs(10),
        },
        source: Source::DualFisheye(Box::new(suite_source())),
        caps: Caps::default(),
    }
}

/// A new project of [`suite_media`].
fn suite_project() -> Project {
    Project::untitled(suite_media(), INITIAL_VIEW).unwrap()
}

/// The project's one media's id and source.
fn fisheye(p: &Project) -> (MediaId, DualFisheye) {
    let m = &p.media()[0];
    match &m.source {
        Source::DualFisheye(d) => (m.id, (**d).clone()),
        other => panic!("{other:?}"),
    }
}

/// `p` read back from its bytes as a surface reads one, with no file.
fn loaded(p: &Profile) -> Loaded {
    profile::read(Cursor::new(profile::to_bytes(p)), Some(&p.name)).unwrap()
}

/// `edits` recorded on `project` through core's history as one step, the
/// history given back.
fn record(project: &mut Project, edits: &[Edit]) -> Result<History, EditError> {
    let mut history = History::new();
    history.record(project, "Apply profile", Origin::User, edits)?;
    Ok(history)
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn save_then_load_is_identity() {
    let _time = timed("save_then_load_is_identity");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn the_store_is_the_config_homes_spherecut_stitch() {
    let _time = timed("the_store_is_the_config_homes_spherecut_stitch");
    todo!()
}

/// Any stitch profile reads back from its bytes as it was written, and
/// writes back to the same bytes (M3 plan 19.3; amendment 9's property
/// rule): 256 cases here, 100,000 under `cargo xtask props`. Pure, with
/// no file. Control: a reader that rounds every float through f32 reads
/// the bytes to another stitch profile, which the check catches.
#[test]
fn any_profile_reads_back_from_its_bytes() {
    let _time = timed("any_profile_reads_back_from_its_bytes");
    // The control: a reader that rounds every float through f32, as a
    // reader without float_roundtrip might lose digits, takes the bytes
    // and gives a stitch profile, which the check tells from the one
    // written.
    let mut p = profile::of_source("Indoor", &suite_source(), 1_700_000_000).unwrap();
    p.tune.q_per_m = 0.1;
    let bytes = profile::to_bytes(&p);
    assert!(reads_back(profile::parse(&bytes, Some(&p.name)), &p));
    let lossy = f32_rounded(&bytes, Some(&p.name));
    assert!(lossy.is_ok(), "{lossy:?}");
    must_fail("a reader that rounds through f32", reads_back(lossy, &p));
    any_profile_reads_back_from_its_bytes_cases();
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn another_serials_profile_isnt_offered() {
    let _time = timed("another_serials_profile_isnt_offered");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn editing_a_profile_leaves_a_project_unchanged() {
    let _time = timed("editing_a_profile_leaves_a_project_unchanged");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn a_corrupt_profile_is_listed_with_its_error_never_applied() {
    let _time = timed("a_corrupt_profile_is_listed_with_its_error_never_applied");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn an_atomic_write_under_a_full_disk_fake_leaves_no_file() {
    let _time = timed("an_atomic_write_under_a_full_disk_fake_leaves_no_file");
    todo!()
}

/// A stitch profile holds the source's geometry, with its status and
/// evidence, only when that is fitted or the user's (M3 plan 17, 8.7),
/// and bytes holding another are refused. Control: the check run on a
/// stitch profile that kept a settled geometry fails.
#[test]
fn a_profile_holds_a_geometry_only_when_fitted_or_the_users() {
    let _time = timed("a_profile_holds_a_geometry_only_when_fitted_or_the_users");
    let mut source = suite_source();
    for status in [
        Status::Provisional,
        Status::Settled,
        Status::Fitted,
        Status::User,
    ] {
        source.geometry.status = status;
        source.geometry.evidence = format!("{status:?}, by the suite");
        let p = profile::of_source("Indoor", &source, 7).unwrap();
        geometry_kept(&p, &source).unwrap();
        assert_eq!(
            (&p.name, &p.camera, &p.calibration_hash, p.tune, p.saved),
            (
                &"Indoor".to_owned(),
                &source.camera,
                &source.calibration.hash,
                source.tune,
                7
            )
        );
    }
    // Bytes holding a settled geometry are no stitch profile.
    source.geometry.status = Status::Settled;
    let mut kept = profile::of_source("Indoor", &source, 7).unwrap();
    kept.geometry = Some(source.geometry.clone());
    assert_eq!(
        profile::parse(&profile::to_bytes(&kept), Some("Indoor")),
        Err(ProfileError::GeometryNotOwn)
    );
    // The control: the rule inverted on a copy, a settled geometry kept.
    let e = must_fail("a settled geometry kept", geometry_kept(&kept, &source));
    eprintln!("control: {e}");
}

/// A stitch profile with no geometry applies as exactly one set_stitch
/// with its tune, no gains and its reference (M3 plan 17, 11.3): one
/// undo step, after which the media's tune and provenance are the stitch
/// profile's and its gains and geometry as they were, and undo gives the
/// project back. Control: the same record of a stitch profile whose tune
/// validate refuses fails, and leaves the project as it was.
#[test]
fn a_tune_only_profile_applies_as_one_set_stitch_with_its_reference() {
    let _time = timed("a_tune_only_profile_applies_as_one_set_stitch_with_its_reference");
    let mut project = suite_project();
    let (id, source) = fisheye(&project);
    let mut own = source.clone();
    own.tune.feather_deg = 3.0;
    own.tune.q_per_m = 1.0;
    let l = loaded(&profile::of_source("Indoor", &own, 1).unwrap());
    assert_eq!(l.profile.geometry, None);
    let applying = profile::edits(id, &source, &l).unwrap();
    assert_eq!(
        applying,
        Applying {
            edits: vec![Edit::SetStitch {
                media: id,
                tune: Some(own.tune),
                gains: None,
                profile: Some(l.reference.clone()),
            }],
            other_calibration: None,
        }
    );
    let before = project.clone();
    let mut history = record(&mut project, &applying.edits).unwrap();
    assert_eq!(history.steps().len(), 1);
    let (_, after) = fisheye(&project);
    assert_eq!(after.tune, own.tune);
    assert_eq!(after.profile, Some(l.reference.clone()));
    assert_eq!(after.gains, source.gains);
    assert_eq!(after.geometry, source.geometry);
    history.undo(&mut project).unwrap();
    assert!(project.same_content(&before));

    // The control: a stitch profile whose feather validate refuses (12°
    // where θ_max of 100° allows at most 10°) records nothing.
    own.tune.feather_deg = 12.0;
    let wide = loaded(&profile::of_source("Wide", &own, 1).unwrap());
    let edits = profile::edits(id, &source, &wide).unwrap().edits;
    let e = must_fail(
        "a stitch profile whose feather validate refuses",
        record(&mut project, &edits),
    );
    assert!(e.to_string().contains("feather"), "{e}");
    assert!(project.same_content(&before));
}

/// A stitch profile with a geometry applies as exactly one set_source,
/// whose source is the media's with the stitch profile's geometry, tune
/// and reference: its camera, calibration, tracks, front track and gains
/// stay the media's (M3 plan 17). One undo step, undone exactly.
/// Controls: the check run on a source whose gains aren't the media's
/// fails; and section 17's two edits, a set_source of the geometry then
/// a set_stitch of the tune, are refused at the first, whose state
/// between the two validate refuses, though the one edit's end state is
/// theirs.
#[test]
fn a_profile_with_a_geometry_applies_as_one_set_source() {
    let _time = timed("a_profile_with_a_geometry_applies_as_one_set_source");
    let mut project = suite_project();
    let (id, source) = fisheye(&project);
    // The user's geometry: C's focal scaled up, so each lens's θ_frame
    // falls between 92° and 95°, where a feather of at most 2° to 5° fits
    // under θ_max of 100°: the profile's 2° does, the media's 5° doesn't.
    let mut own = source.clone();
    own.geometry.canvas = CanvasMap::Fitted {
        scale: FITTED_SCALE,
    };
    own.geometry.status = Status::User;
    own.geometry.evidence = "the suite's own scale".into();
    own.tune.feather_deg = 2.0;
    own.tune.q_per_m = 0.8;
    let frames = spherecut_sphere::rig::theta_frame(
        &own.calibration.calibration(),
        &own.geometry,
        &own.tune,
    )
    .unwrap()
    .map(f64::to_degrees);
    eprintln!("θ_frame under the profile's geometry: {frames:?}");
    for f in frames {
        assert!((92.0..95.0).contains(&f), "{frames:?}");
    }
    let l = loaded(&profile::of_source("Measured", &own, 1).unwrap());
    assert_eq!(l.profile.geometry.as_ref(), Some(&own.geometry));
    let applying = profile::edits(id, &source, &l).unwrap();
    assert_eq!(applying.other_calibration, None);
    let [Edit::SetSource { media, source: new }] = applying.edits.as_slice() else {
        panic!("{:?}", applying.edits)
    };
    assert_eq!(*media, id);
    differs_only_as_applied(new, &source, &l).unwrap();
    let before = project.clone();
    let mut history = record(&mut project, &applying.edits).unwrap();
    assert_eq!(history.steps().len(), 1);
    assert_eq!(
        project.media()[0].source,
        *new,
        "the media's source is the edit's"
    );
    history.undo(&mut project).unwrap();
    assert!(project.same_content(&before));

    // The control the check needs no fixture for: a source with the
    // media's gains swapped for none differs in more.
    let Source::DualFisheye(d) = new else {
        panic!("{new:?}")
    };
    let gains_off = Source::DualFisheye(Box::new(DualFisheye {
        gains: Gains::Off {},
        ..(**d).clone()
    }));
    let e = must_fail(
        "a source whose gains aren't the media's",
        differs_only_as_applied(&gains_off, &source, &l),
    );
    eprintln!("control: {e}");

    // The control for the shape: section 17's two edits, the geometry's
    // set_source then the tune's set_stitch, pass through the profile's
    // geometry with the media's 5° feather, which validate refuses at
    // the first edit, though the end state is the one the one edit
    // records.
    let two = [
        Edit::SetSource {
            media: id,
            source: Source::DualFisheye(Box::new(DualFisheye {
                geometry: own.geometry.clone(),
                ..source.clone()
            })),
        },
        Edit::SetStitch {
            media: id,
            tune: Some(own.tune),
            gains: None,
            profile: Some(l.reference.clone()),
        },
    ];
    let e = must_fail("section 17's two edits", record(&mut project, &two));
    assert_eq!(e.index, 0, "{e}");
    assert!(e.to_string().contains("feather"), "{e}");
    assert!(project.same_content(&before));
}

/// A stitch profile saved for another calibration hash, a factory
/// recalibration, applies with a warning naming both hashes (M3 plan
/// 17), as one step. Control: the check run on the same stitch profile
/// with the media's hash, which warns of nothing, fails.
#[test]
fn another_calibrations_profile_applies_with_both_hashes() {
    let _time = timed("another_calibrations_profile_applies_with_both_hashes");
    let mut project = suite_project();
    let (id, source) = fisheye(&project);
    let mut p = profile::of_source("Indoor", &source, 1).unwrap();
    assert_ne!(source.calibration.hash, "0123456789abcdef");
    p.calibration_hash = "0123456789abcdef".into();
    let applying = profile::edits(id, &source, &loaded(&p)).unwrap();
    warns_of_both(&applying, &source).unwrap();
    let history = record(&mut project, &applying.edits).unwrap();
    assert_eq!(history.steps().len(), 1);
    // The control: the media's own hash gives no warning.
    p.calibration_hash.clone_from(&source.calibration.hash);
    let own = profile::edits(id, &source, &loaded(&p)).unwrap();
    assert_eq!(own.other_calibration, None);
    must_fail(
        "a stitch profile of the media's own calibration",
        warns_of_both(&own, &source),
    );
}

/// A stitch profile of another camera, whose make, model or serial
/// differs (a serial of none against some among them), is refused by
/// part, in words naming no value; another firmware applies. Control:
/// the refusal check run on the media's own camera fails.
#[test]
fn another_cameras_profile_isnt_applied() {
    let _time = timed("another_cameras_profile_isnt_applied");
    let (id, source) = fisheye(&suite_project());
    let p = profile::of_source("Indoor", &source, 1).unwrap();
    type Change = fn(&mut Camera);
    let cases: [(CameraPart, Change); 4] = [
        (CameraPart::Make, |c| c.make = Some("Insta361".into())),
        (CameraPart::Model, |c| c.model = Some("Insta360 X4".into())),
        (CameraPart::Serial, |c| {
            c.serial = Some("STITCHSUITE2".into())
        }),
        (CameraPart::Serial, |c| c.serial = None),
    ];
    for (part, change) in cases {
        let mut other = p.clone();
        change(&mut other.camera);
        let e = refused_as(&source, &other, part).unwrap();
        // Its words name the part and no value.
        for word in ["Insta36", "STITCHSUITE", "X4"] {
            assert!(!e.contains(word), "{e}");
        }
    }
    // Another firmware is the same camera, as is the media's own.
    let mut updated = p.clone();
    updated.camera.firmware = Some("v2.0.0_build9".into());
    for p in [&p, &updated] {
        assert_eq!(
            profile::edits(id, &source, &loaded(p)).unwrap().edits.len(),
            1
        );
    }
    // The control: the refusal check run on the media's own camera.
    let e = must_fail(
        "the media's own camera refused",
        refused_as(&source, &p, CameraPart::Serial),
    );
    eprintln!("control: {e}");
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn the_camera_folder_is_named_one_to_one_and_stays_inside_the_root() {
    let _time = timed("the_camera_folder_is_named_one_to_one_and_stays_inside_the_root");
    todo!()
}

/// A stitch profile's name is 1 to 100 bytes with no `/`, NUL or other
/// control character and no leading dot, each refusal in fixed words of
/// its own, and of_source refuses a bad name the same way. Control: the
/// refusal check run on a name of exactly 100 bytes fails.
#[test]
fn a_profile_name_is_checked() {
    let _time = timed("a_profile_name_is_checked");
    let long = "a".repeat(101);
    let two_byte = format!("{}é", "a".repeat(99));
    for (name, why) in [
        ("", "is empty"),
        (long.as_str(), "is longer than 100 bytes"),
        (two_byte.as_str(), "is longer than 100 bytes"),
        ("a/b", "holds a /"),
        ("a\0b", "holds a control character"),
        ("a\nb", "holds a control character"),
        ("\u{7f}", "holds a control character"),
        (".hidden", "begins with a dot"),
    ] {
        refused(name, why).unwrap();
        assert_eq!(
            profile::of_source(name, &suite_source(), 0),
            Err(ProfileError::BadName(why)),
            "{name:?}"
        );
    }
    let hundred = "a".repeat(100);
    for name in ["Indoor, 2 m", "Außen ½", hundred.as_str()] {
        assert_eq!(profile::check_name(name), Ok(()), "{name:?}");
    }
    // The control: the refusal check on a name inside the bound.
    let e = must_fail(
        "a name of exactly 100 bytes refused",
        refused(&hundred, "is longer than 100 bytes"),
    );
    eprintln!("control: {e}");
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn the_default_is_marked_and_read_per_camera() {
    let _time = timed("the_default_is_marked_and_read_per_camera");
    todo!()
}

#[test]
#[ignore = "M3.16 unit (a)"]
fn every_profile_call_panics_on_the_ui_thread() {
    let _time = timed("every_profile_call_panics_on_the_ui_thread");
    todo!()
}

/// The check of the round trip: `read` gave `p` back.
fn reads_back(read: Result<Profile, ProfileError>, p: &Profile) -> bool {
    read.as_ref() == Ok(p)
}

/// The control's reader: `bytes` with every float rounded through f32
/// (the integers, `schema` and `saved`, as they are, since `schema` is
/// read as a whole number), then parsed.
fn f32_rounded(bytes: &[u8], stem: Option<&str>) -> Result<Profile, ProfileError> {
    fn round(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Number(n) if n.is_f64() => {
                let x = n.as_f64().unwrap() as f32;
                *v = serde_json::json!(f64::from(x));
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(round),
            serde_json::Value::Object(o) => o.values_mut().for_each(round),
            _ => {}
        }
    }
    let mut v: serde_json::Value = serde_json::from_slice(bytes).unwrap();
    round(&mut v);
    profile::parse(&serde_json::to_vec_pretty(&v).unwrap(), stem)
}

/// A finite number of either sign, the zeros and subnormals among them.
fn finite() -> impl Strategy<Value = f64> {
    use proptest::num::f64::{NEGATIVE, NORMAL, POSITIVE, SUBNORMAL, ZERO};
    prop_oneof![
        1 => Just(-0.0),
        1 => Just(0.0),
        8 => POSITIVE | NEGATIVE | NORMAL | SUBNORMAL | ZERO,
    ]
}

/// One of `all`.
fn pick<T: Clone + std::fmt::Debug + 'static>(
    all: impl Iterator<Item = T>,
) -> impl Strategy<Value = T> {
    proptest::sample::select(all.collect::<Vec<_>>())
}

fn any_lens() -> impl Strategy<Value = LensTune> {
    (
        uniform3(finite()),
        uniform2(finite()),
        finite(),
        finite(),
        finite(),
    )
        .prop_map(
            |(ypr_deg, centre_px, radius_scale, xi_delta, theta_max_deg)| LensTune {
                ypr_deg,
                centre_px,
                radius_scale,
                xi_delta,
                theta_max_deg,
            },
        )
}

/// Any tune of finite numbers: the format holds any, validate judges.
fn any_tune() -> impl Strategy<Value = Tune> {
    (any_lens(), any_lens(), finite(), finite()).prop_map(|(a, b, feather_deg, q_per_m)| Tune {
        lenses: [a, b],
        feather_deg,
        q_per_m,
    })
}

/// A fitted or user geometry, each convention drawn from sphere's own
/// lists, or a fitted canvas scale or fitted extrinsics of any finite
/// numbers, and any evidence.
fn any_geometry() -> impl Strategy<Value = Geometry> {
    let canvas = prop_oneof![
        pick(CanvasMap::all()),
        finite().prop_map(|scale| CanvasMap::Fitted { scale }),
    ];
    let extrinsics = prop_oneof![
        pick(EulerConv::all()).prop_map(Extrinsics::Stored),
        (uniform4(finite()), uniform3(finite())).prop_map(|(q, [x, y, z])| Extrinsics::Fitted {
            relative: DQuat::from_array(q),
            // A DVec3 by way of the quaternion's vector part: sphere
            // gives the quaternion's type alone.
            translation_m: DQuat::from_xyzw(x, y, z, 0.0).xyz(),
        }),
    ];
    (
        pick(Binding::all()),
        canvas,
        extrinsics,
        pick(TurnAxis::all()),
        pick(TranslationConv::all()),
        pick(QuarterTurn::all()),
        pick(Generation::all()),
        pick(V6Reading::all()),
        prop_oneof![Just(Status::Fitted), Just(Status::User)],
        any::<String>(),
    )
        .prop_map(
            |(binding, canvas, extrinsics, turn, tz, upright, generation, v6, status, evidence)| {
                Geometry {
                    binding,
                    canvas,
                    extrinsics,
                    turn,
                    tz,
                    upright,
                    generation,
                    v6,
                    status,
                    evidence,
                }
            },
        )
}

/// Any camera: each part none or any string, control characters among
/// them, since the format holds any.
fn any_camera() -> impl Strategy<Value = Camera> {
    let part = || proptest::option::of(any::<String>());
    (part(), part(), part(), part()).prop_map(|(make, model, firmware, serial)| Camera {
        make,
        model,
        firmware,
        serial,
    })
}

/// Any stitch profile that reads back: a name `check_name` takes (ASCII
/// and other letters, spaces and punctuation, 1 to 100 bytes, no leading
/// dot), any camera, a hash of 16 lowercase hex digits, a fitted or user
/// geometry or none, a finite tune and any time.
fn any_profile() -> impl Strategy<Value = Profile> {
    (
        "[A-Za-z0-9ÄÖÜäöüßéñ½ ,;:!?()'_+=&-][A-Za-z0-9ÄÖÜäöüßéñ½ .,;:!?()'_+=&-]{0,49}",
        any_camera(),
        "[0-9a-f]{16}",
        proptest::option::of(any_geometry()),
        any_tune(),
        any::<u64>(),
    )
        .prop_map(
            |(name, camera, calibration_hash, geometry, tune, saved)| Profile {
                name,
                camera,
                calibration_hash,
                geometry,
                tune,
                saved,
            },
        )
}

fn cases() -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases()))]

    fn any_profile_reads_back_from_its_bytes_cases(p in any_profile()) {
        let bytes = profile::to_bytes(&p);
        prop_assert_eq!(profile::parse(&bytes, Some(&p.name)), Ok(p.clone()));
        let again = profile::parse(&bytes, None);
        prop_assert!(again.is_ok(), "{:?}", again);
        prop_assert_eq!(profile::to_bytes(&again.unwrap()), bytes);
    }
}

/// The geometry rule's check: `p` holds `source`'s geometry, status and
/// evidence included, when that is fitted or the user's, and none
/// otherwise.
fn geometry_kept(p: &Profile, source: &DualFisheye) -> Result<(), String> {
    let own = matches!(source.geometry.status, Status::Fitted | Status::User);
    let want = own.then(|| source.geometry.clone());
    if p.geometry == want {
        Ok(())
    } else {
        Err(format!(
            "a {:?} geometry kept as {:?}",
            source.geometry.status,
            p.geometry.as_ref().map(|g| g.status)
        ))
    }
}

/// The name check: `check_name` refuses `name` for `why`.
fn refused(name: &str, why: &'static str) -> Result<(), String> {
    match profile::check_name(name) {
        Err(ProfileError::BadName(w)) if w == why => Ok(()),
        other => Err(format!("{name:?} gave {other:?}")),
    }
}

/// The scale on C's focal under which the suite's calibration puts each
/// lens's θ_frame between 92° and 95° (the test checks it).
const FITTED_SCALE: f64 = 1.07;

/// The set_source check: `new` is the media's `old` source with the
/// stitch profile's geometry, tune and reference, and nothing else of it
/// changed.
fn differs_only_as_applied(new: &Source, old: &DualFisheye, l: &Loaded) -> Result<(), String> {
    let Source::DualFisheye(new) = new else {
        return Err(format!("{new:?}"));
    };
    let as_was = DualFisheye {
        geometry: old.geometry.clone(),
        tune: old.tune,
        profile: old.profile.clone(),
        ..(**new).clone()
    };
    if as_was != *old {
        let changed = [
            ("camera", as_was.camera != old.camera),
            ("tracks", as_was.tracks != old.tracks),
            ("front track", as_was.front_track != old.front_track),
            ("calibration", as_was.calibration != old.calibration),
            ("gains", as_was.gains != old.gains),
        ]
        .into_iter()
        .filter_map(|(name, changed)| changed.then_some(name))
        .collect::<Vec<_>>();
        return Err(format!("it changes the media's {}", changed.join(", ")));
    }
    if Some(&new.geometry) != l.profile.geometry.as_ref()
        || new.tune != l.profile.tune
        || new.profile.as_ref() != Some(&l.reference)
    {
        return Err("its geometry, tune or provenance isn't the stitch profile's".into());
    }
    Ok(())
}

/// The warning's check: `applying` warns of the stitch profile's hash
/// and the media's.
fn warns_of_both(applying: &Applying, source: &DualFisheye) -> Result<(), String> {
    match &applying.other_calibration {
        Some(OtherCalibration { profile, media })
            if profile == "0123456789abcdef" && *media == source.calibration.hash =>
        {
            Ok(())
        }
        other => Err(format!("{other:?}")),
    }
}

/// The camera check: `edits` refuses `p` on `source` as another camera's
/// for `part`; its words.
fn refused_as(source: &DualFisheye, p: &Profile, part: CameraPart) -> Result<String, String> {
    match profile::edits(MediaId::NEW, source, &loaded(p)) {
        Err(e @ ProfileError::OtherCamera { part: p }) if p == part => Ok(e.to_string()),
        other => Err(format!("{other:?}")),
    }
}
