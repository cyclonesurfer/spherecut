//! Stitch profiles at the store's level (M3 plan 17): section 17's tests
//! 1, 2, 3, 5 and 6 (save then load is identity; another serial's stitch
//! profile isn't offered; editing a stitch profile leaves a project
//! unchanged; a corrupt one is listed with its error, never applied; an
//! atomic write under a full-disk fake leaves no file), and the store's
//! own rules: its place under a config home, the geometry kept only when
//! fitted or the user's, the edits that apply a stitch profile as one
//! undo step, another calibration's warning, another camera's refusal,
//! the camera's folder and a stitch profile's name, a link in the store,
//! a read's cap, the per-camera default, and every call's `may_block`.
//! Section 17's test 4, a project whose stitch profile was deleted
//! rendering the same, is render's (tests/project.rs).
//!
//! The suite's source is a `DualFisheye` built by hand, with camera
//! strings of its own and never Pat's, and the suite writes no camera
//! file: its stitch profiles go in folders of its own under the target's
//! temporary folder, never under the user's config home.
//!
//! Budget (4.1 rule 5, 19.6): its 0.7 s share of 19.6's "exposure and
//! profiles ≤ 3 s each", not camera's 1 s, which camera's other suites
//! keep. Each test prints its time and the suite's against the share,
//! which is never met by cutting a check, a control or a fixture. The
//! property's 100,000-case run is apart, under `cargo xtask props`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{self, Cursor, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

use proptest::array::{uniform2, uniform3, uniform4};
use proptest::prelude::*;
use spherecut_camera::profile::{
    self, Applying, CameraPart, Listed, Loaded, OtherCalibration, Profile, ProfileError, Saved,
};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with};
use spherecut_core::brand::APP_SLUG;
use spherecut_core::fs::is_temp_name;
use spherecut_core::project::{
    CalibSnapshot, Camera, Caps, DualFisheye, Edit, EditError, Fingerprint, Gains, History,
    INITIAL_VIEW, Media, MediaId, MediaVideo, Origin, ProfileRef, Project, RawStrings, Source,
    Stabilize, file,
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
        stabilize: Stabilize::default(),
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

/// Section 17's test 1: three stitch profiles of the suite's source, one
/// with a fitted geometry, one with the user's and one with none, each
/// saved and loaded back equal, its reference the file's bytes as they
/// are on disk, and the loaded profile writing those bytes again.
/// Controls, each the same check: the file with one digit of a tune
/// number changed by hand, and the profile saved again one second later.
#[test]
fn save_then_load_is_identity() {
    let _time = timed("save_then_load_is_identity");
    let dir = Temp::new("identity");
    let root = profile::root(&dir.0);
    let mut fitted = suite_source();
    fitted.geometry.canvas = CanvasMap::Fitted {
        scale: FITTED_SCALE,
    };
    fitted.geometry.status = Status::Fitted;
    fitted.geometry.evidence = "fitted by the suite".into();
    fitted.tune.feather_deg = 2.0;
    let mut user = suite_source();
    user.geometry.status = Status::User;
    user.geometry.evidence = "the suite's own".into();
    user.tune.q_per_m = 0.8;
    let mut plain = suite_source();
    plain.tune.feather_deg = 3.25;
    let saved_at = 1_700_000_000;
    let profiles = [
        profile::of_source("Fitted", &fitted, saved_at).unwrap(),
        profile::of_source("Mine", &user, saved_at).unwrap(),
        profile::of_source("Tune only", &plain, saved_at).unwrap(),
    ];
    let kept = profiles
        .each_ref()
        .map(|p| p.geometry.as_ref().map(|g| g.status));
    assert_eq!(kept, [Some(Status::Fitted), Some(Status::User), None]);
    let saved = profiles
        .each_ref()
        .map(|p| profile::save(&root, p).unwrap());
    for (p, s) in profiles.iter().zip(&saved) {
        loads_back(p, s).unwrap();
    }

    // The control: a digit of the feather changed by hand.
    let (plain, at) = (&profiles[2], &saved[2]);
    let text = std::fs::read_to_string(&at.path).unwrap();
    assert_eq!(text.matches("\"feather_deg\": 3.25").count(), 1, "{text}");
    std::fs::write(
        &at.path,
        text.replace("\"feather_deg\": 3.25", "\"feather_deg\": 3.35"),
    )
    .unwrap();
    let e = must_fail("the file edited by hand", loads_back(plain, at));
    eprintln!("control: {e}");
    // The control: the same profile saved one second later.
    let later = Profile {
        saved: plain.saved + 1,
        ..plain.clone()
    };
    let again = profile::save(&root, &later).unwrap();
    let e = must_fail("the profile saved again later", loads_back(plain, &again));
    eprintln!("control: {e}");
}

/// The store's root is `<config home>/spherecut/stitch`, built from
/// core's `APP_SLUG`, and a save leaves exactly one file under the config
/// home, at 17's place. A save of what wouldn't read back (a name holding
/// a `/`, a hash in upper case, a settled geometry, a number that isn't
/// finite) or of a camera with no folder is refused, writing nothing.
/// Controls: the same place check handed the place without
/// `spherecut/stitch` fails, and the refusal check run on a good stitch
/// profile, which the save writes, fails.
#[test]
fn the_store_is_the_config_homes_spherecut_stitch() {
    let _time = timed("the_store_is_the_config_homes_spherecut_stitch");
    let c = Temp::new("store");
    let root = profile::root(&c.0);
    assert_eq!(root, c.0.join(APP_SLUG).join("stitch"));
    assert_eq!(root, c.0.join("spherecut/stitch"));
    let p = profile::of_source("Indoor", &suite_source(), 1).unwrap();
    let saved = profile::save(&root, &p).unwrap();
    let folder = profile::folder_name(&p.camera).unwrap();
    let place =
        c.0.join("spherecut/stitch")
            .join(&folder)
            .join("Indoor.json");
    assert_eq!(saved.path, place);
    at_its_place(&c.0, &place).unwrap();
    // The control: the place without spherecut/stitch.
    let e = must_fail(
        "the root without spherecut/stitch",
        at_its_place(&c.0, &c.0.join(&folder).join("Indoor.json")),
    );
    eprintln!("control: {e}");

    // What wouldn't read back is refused before anything is made, so a
    // stitch profile built by hand writes nowhere outside its folder and
    // leaves no file a list would refuse.
    let escape = Profile {
        name: "../escape".into(),
        ..p.clone()
    };
    let upper = Profile {
        calibration_hash: p.calibration_hash.to_uppercase(),
        ..p.clone()
    };
    assert_ne!(upper.calibration_hash, p.calibration_hash);
    let mut geometry = suite_source().geometry;
    geometry.status = Status::Settled;
    let settled = Profile {
        geometry: Some(geometry),
        ..p.clone()
    };
    let not_finite = Profile {
        tune: Tune {
            feather_deg: f64::NAN,
            ..p.tune
        },
        ..p.clone()
    };
    let mut no_serial = p.clone();
    no_serial.camera.serial = None;
    let refusals = [
        ("a name holding a /", &escape),
        ("a hash in upper case", &upper),
        ("a settled geometry", &settled),
        ("a feather that isn't a number", &not_finite),
        ("a camera with no serial", &no_serial),
    ];
    let refused = refusals.map(|(what, bad)| match refused_unwritten(&c.0, &root, bad) {
        Ok(e) => {
            eprintln!("{what}: {e}");
            e
        }
        Err(e) => panic!("{what}: {e}"),
    });
    assert!(
        matches!(
            refused,
            [
                ProfileError::BadName("holds a /"),
                ProfileError::BadHash,
                ProfileError::GeometryNotOwn,
                ProfileError::Damaged { .. },
                ProfileError::NoFolder,
            ]
        ),
        "{refused:?}"
    );
    // The control: a good stitch profile is saved, and writes.
    let good = profile::of_source("Outdoor", &suite_source(), 1).unwrap();
    let e = must_fail(
        "a good stitch profile",
        refused_unwritten(&c.0, &root, &good),
    );
    eprintln!("control: {e}");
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

/// Section 17's test 2: a stitch profile of the same make and model with
/// another serial isn't offered, and its file copied by hand into this
/// camera's folder is listed as another camera's by its serial, with
/// nothing to apply. Control: the same check run on the list of the
/// other serial, which offers it, fails.
#[test]
fn another_serials_profile_isnt_offered() {
    let _time = timed("another_serials_profile_isnt_offered");
    let dir = Temp::new("serials");
    let root = profile::root(&dir.0);
    let own = profile::of_source("Indoor", &suite_source(), 1).unwrap();
    let mut theirs = profile::of_source("Outdoor", &suite_source(), 1).unwrap();
    theirs.camera.serial = Some("STITCHSUITE2".into());
    let own_saved = profile::save(&root, &own).unwrap();
    let their_saved = profile::save(&root, &theirs).unwrap();
    let listed = profile::list(&root, &own.camera).unwrap();
    assert_eq!(
        offered(&listed),
        [("Indoor", &own_saved.reference)],
        "{listed:?}"
    );
    not_offered(&listed, "Outdoor").unwrap();
    // Their file copied by hand into this camera's folder.
    let copy = own_saved.path.with_file_name("Outdoor.json");
    std::fs::copy(&their_saved.path, &copy).unwrap();
    let listed = profile::list(&root, &own.camera).unwrap();
    let names = listed.iter().map(|l| l.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, ["Indoor", "Outdoor"]);
    assert_eq!(listed[1].path, copy);
    assert_eq!(
        listed[1].read,
        Err(ProfileError::OtherCamera {
            part: CameraPart::Serial
        })
    );
    not_offered(&listed, "Outdoor").unwrap();
    // The control: the other serial's own list offers it.
    let other = profile::list(&root, &theirs.camera).unwrap();
    let e = must_fail(
        "the other serial's own list",
        not_offered(&other, "Outdoor"),
    );
    eprintln!("control: {e}");
}

/// Section 17's test 3: a project that applied a stitch profile keeps
/// its reference and its tune when the file is saved again with another
/// tune: the project file's bytes are as they were, it loads with the
/// first reference and tune, and saves to the same bytes. Control: the
/// same check run on the project with the edited stitch profile applied
/// as a second step fails.
#[test]
fn editing_a_profile_leaves_a_project_unchanged() {
    let _time = timed("editing_a_profile_leaves_a_project_unchanged");
    let dir = Temp::new("editing");
    let root = profile::root(&dir.0);
    let mut project = suite_project();
    let (id, source) = fisheye(&project);
    let mut own = source.clone();
    own.tune.feather_deg = 3.0;
    own.tune.q_per_m = 1.0;
    let first = profile::of_source("Indoor", &own, 1).unwrap();
    let saved = profile::save(&root, &first).unwrap();
    let applied = profile::load(&saved.path).unwrap();
    let edits = profile::edits(id, &source, &applied).unwrap().edits;
    let mut history = record(&mut project, &edits).unwrap();
    let path = dir.0.join("p.spherecut");
    file::save(&project, &path).unwrap();
    let was = std::fs::read(&path).unwrap();

    // The stitch profile saved again under its name with another tune.
    let edited = Profile {
        tune: Tune {
            feather_deg: 4.0,
            ..first.tune
        },
        saved: 2,
        ..first.clone()
    };
    let again = profile::save(&root, &edited).unwrap();
    assert_eq!(again.path, saved.path);
    assert_ne!(again.reference.hash, saved.reference.hash);
    unchanged(&was, &path, &applied.reference, &first.tune).unwrap();

    // The control: the edited stitch profile applied as a second step.
    let reapplied = profile::load(&again.path).unwrap();
    let edits = profile::edits(id, &source, &reapplied).unwrap().edits;
    history
        .record(&mut project, "Apply profile", Origin::User, &edits)
        .unwrap();
    let later = dir.0.join("later.spherecut");
    file::save(&project, &later).unwrap();
    let e = must_fail(
        "the edited stitch profile applied again",
        unchanged(&was, &later, &applied.reference, &first.tune),
    );
    eprintln!("control: {e}");
}

/// Section 17's test 5: beside one good stitch profile, one file of each
/// corruption (a schema below 1 or not a whole number among them, never
/// called newer) is listed with its error and nothing to apply, in the
/// byte order of the names, the FIFO never waited on, and no error
/// quoting the file's text. A dot-file, whose name no stitch profile can
/// have (an editor's lock link, say), isn't listed, and load refuses one
/// by its name. Controls: the "listed with its error" check run on the
/// good entry fails (which applies as one set_stitch), the "not listed"
/// check run on the good entry's name fails, the "refused by its name"
/// check run on the good entry's file fails, and the no-text search run
/// on serde_json's own words for an unknown key fails.
#[test]
fn a_corrupt_profile_is_listed_with_its_error_never_applied() {
    let _time = timed("a_corrupt_profile_is_listed_with_its_error_never_applied");
    let dir = Temp::new("corrupt");
    let root = profile::root(&dir.0);
    let camera = suite_camera();
    let good = profile::of_source("Good", &suite_source(), 1).unwrap();
    let good_saved = profile::save(&root, &good).unwrap();
    let folder = profile::folder(&root, &camera).unwrap();

    // Each holds the planted model and a name equal to its stem, so that
    // it reaches the check it is made for.
    let planted = |stem: &str| {
        let mut p = profile::of_source(stem, &suite_source(), 1).unwrap();
        p.camera.model = Some("PLANTEDMODEL".into());
        p
    };
    let edited = |stem: &str, change: &dyn Fn(&mut serde_json::Value)| {
        let mut v: serde_json::Value =
            serde_json::from_slice(&profile::to_bytes(&planted(stem))).unwrap();
        change(&mut v);
        serde_json::to_vec_pretty(&v).unwrap()
    };
    let half = {
        let bytes = profile::to_bytes(&planted("damaged"));
        bytes[..bytes.len() / 2].to_vec()
    };
    let mut settled = planted("settled");
    let mut geometry = suite_source().geometry;
    geometry.status = Status::Settled;
    settled.geometry = Some(geometry);
    let mut large = profile::to_bytes(&planted("too large"));
    large.resize(profile::MAX_BYTES as usize + 1, b' ');
    let files: Vec<(&str, Vec<u8>)> = vec![
        ("damaged", half),
        (
            "format",
            edited("format", &|v| v["format"] = "spherecut.other".into()),
        ),
        ("newer", edited("newer", &|v| v["schema"] = 2.into())),
        // A schema below 1, or not a whole number, is no schema number,
        // and never a newer one.
        ("schema 0", edited("schema 0", &|v| v["schema"] = 0.into())),
        (
            "schema -1",
            edited("schema -1", &|v| v["schema"] = (-1).into()),
        ),
        (
            "schema 1.5",
            edited("schema 1.5", &|v| v["schema"] = 1.5.into()),
        ),
        (
            "unknown key",
            edited("unknown key", &|v| v["PLANTEDKEY"] = true.into()),
        ),
        (
            "no geometry",
            edited("no geometry", &|v| {
                v.as_object_mut().unwrap().remove("geometry");
            }),
        ),
        (
            "name differs",
            edited("name differs", &|v| v["name"] = "PLANTEDNAME".into()),
        ),
        (
            "short hash",
            edited("short hash", &|v| {
                v["calibration_hash"] = "0123456789abcde".into()
            }),
        ),
        (
            "upper hash",
            edited("upper hash", &|v| {
                v["calibration_hash"] = "0123456789ABCDEF".into()
            }),
        ),
        ("settled", profile::to_bytes(&settled)),
        ("too large", large),
        // Beyond the corruptions: a dot-file, a stem that check_name
        // refuses, holding the good profile's bytes, which list leaves out
        // and load refuses.
        (".hidden", profile::to_bytes(&good)),
    ];
    for (stem, bytes) in &files {
        if *stem != ".hidden" {
            let text = String::from_utf8_lossy(bytes);
            assert!(text.contains("PLANTEDMODEL"), "{stem}");
        }
        std::fs::write(folder.join(format!("{stem}.json")), bytes).unwrap();
    }
    let fifo = folder.join("x.json");
    let made = std::process::Command::new("mkfifo").arg(&fifo).status();
    assert!(made.as_ref().is_ok_and(|s| s.success()), "mkfifo: {made:?}");
    std::fs::create_dir(folder.join("y.json")).unwrap();
    // A name that isn't UTF-8, holding the good profile's bytes: skipped.
    let not_utf8 = folder.join(OsStr::from_bytes(b"\xff.json"));
    std::fs::write(&not_utf8, profile::to_bytes(&good)).unwrap();
    // The lock link Emacs makes while Good.json is open, dangling: a
    // dot-file, skipped.
    std::os::unix::fs::symlink("user@host.1234:1", folder.join(".#Good.json")).unwrap();

    // The list runs on a thread of its own, so that a wait on the FIFO
    // shows as a timeout.
    let (tx, rx) = mpsc::channel();
    let (r, c) = (root.clone(), camera.clone());
    std::thread::spawn(move || {
        tx.send(profile::list(&r, &c)).ok();
    });
    let listed = match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(listed) => listed.unwrap(),
        Err(_) => {
            // Let the stuck open go before failing.
            std::fs::OpenOptions::new().write(true).open(&fifo).ok();
            panic!("listing stitch profiles waited on a FIFO for 5 s");
        }
    };
    let damaged = || Some(ProfileError::Damaged { line: 0, column: 0 });
    let want = [
        ("Good", None),
        ("damaged", damaged()),
        ("format", Some(ProfileError::NotAProfile)),
        ("name differs", Some(ProfileError::NameDiffers)),
        ("newer", Some(ProfileError::Newer { schema: 2 })),
        ("no geometry", damaged()),
        ("schema -1", Some(ProfileError::NotAProfile)),
        ("schema 0", Some(ProfileError::NotAProfile)),
        ("schema 1.5", Some(ProfileError::NotAProfile)),
        ("settled", Some(ProfileError::GeometryNotOwn)),
        ("short hash", Some(ProfileError::BadHash)),
        ("too large", Some(ProfileError::TooLarge)),
        ("unknown key", damaged()),
        ("upper hash", Some(ProfileError::BadHash)),
        ("x", Some(ProfileError::NotAFile)),
        ("y", Some(ProfileError::NotAFile)),
    ];
    // The dot-files aren't listed; load refuses one by its name.
    not_listed(&listed, ".hidden").unwrap();
    not_listed(&listed, ".#Good").unwrap();
    let refused_by_its_name = |path: &Path| match profile::load(path) {
        Err(ProfileError::BadName("begins with a dot")) => Ok(()),
        other => Err(format!("{other:?}")),
    };
    refused_by_its_name(&folder.join(".hidden.json")).unwrap();
    // The controls: the good entry is listed, and its file loads.
    let e = must_fail("the good entry", not_listed(&listed, "Good"));
    eprintln!("control: {e}");
    let e = must_fail("the good file", refused_by_its_name(&good_saved.path));
    eprintln!("control: {e}");
    let names = listed.iter().map(|l| l.name.as_str()).collect::<Vec<_>>();
    assert_eq!(
        names,
        want.iter().map(|(name, _)| *name).collect::<Vec<_>>()
    );
    let good_loaded = profile::load(&good_saved.path).unwrap();
    for (l, (name, error)) in listed.iter().zip(&want) {
        assert_eq!(l.path, folder.join(format!("{name}.json")));
        match (error, &l.read) {
            (None, read) => assert_eq!(read, &Ok(good_loaded.clone())),
            (Some(ProfileError::Damaged { .. }), Err(ProfileError::Damaged { .. })) => {}
            (Some(error), read) => assert_eq!(read, &Err(error.clone()), "{name}"),
        }
        if error.is_some() {
            listed_with_its_error(l).unwrap();
            let words = l.read.as_ref().unwrap_err().to_string();
            eprintln!("{name}: {words}");
            quotes_no_file_text(&words).unwrap();
        }
    }
    // The name that isn't UTF-8 is a stitch profile no list offers, which
    // load refuses by its name.
    assert_eq!(
        profile::load(&not_utf8),
        Err(ProfileError::BadName("isn't UTF-8"))
    );

    // The control: the good entry isn't listed with an error, and
    // applies as one set_stitch.
    let good_entry = listed.iter().find(|l| l.name == "Good").unwrap();
    let e = must_fail("the good entry", listed_with_its_error(good_entry));
    eprintln!("control: {e}");
    let (id, source) = fisheye(&suite_project());
    let applying = profile::edits(id, &source, good_entry.read.as_ref().unwrap()).unwrap();
    assert!(
        matches!(applying.edits.as_slice(), [Edit::SetStitch { .. }]),
        "{applying:?}"
    );
    // The control: serde_json's own words name the unknown key.
    let theirs = serde_json::from_str::<Camera>(
        r#"{"make": null, "model": null, "firmware": null, "serial": null, "PLANTEDKEY": 1}"#,
    )
    .unwrap_err()
    .to_string();
    let e = must_fail("serde_json's own words", quotes_no_file_text(&theirs));
    eprintln!("control: {e}");
}

/// A read takes at most `MAX_BYTES` and one byte more from its reader
/// before it calls the stitch profile too large, so a file that grows
/// after its size is checked, or a reader that never ends, is never read
/// whole: the reader here fails any read past that byte. The cap on
/// `default_of`'s mark is the same `take`, and this stands for it.
/// Control: the same check run on a read with no cap fails at the
/// tripwire.
#[test]
fn a_read_takes_at_most_one_byte_past_max_bytes() {
    let _time = timed("a_read_takes_at_most_one_byte_past_max_bytes");
    stops_at_the_cap(|r| profile::read(r, None).map(drop)).unwrap();
    // The control: the same reader read whole, then parsed.
    let e = must_fail(
        "a read with no cap",
        stops_at_the_cap(|mut r| {
            let mut bytes = Vec::new();
            r.read_to_end(&mut bytes).map_err(|e| ProfileError::Io {
                doing: "reading with no cap",
                kind: e.kind(),
            })?;
            profile::parse(&bytes, None).map(drop)
        }),
    );
    eprintln!("control: {e}");
}

/// Section 17's test 6 (D16): a save whose write fails halfway with
/// ENOSPC leaves no stitch profile and no temporary file, and leaves an
/// older stitch profile of that name as it was. The fake is the writer,
/// so the failing save stops before core's `persist_replace` and its
/// temporary file goes with `TempFile`'s drop. Controls, each the same
/// "no file" check: with a temporary file's name left in the folder,
/// after the test writes the same half with a plain create, and after a
/// save whose writer writes every byte.
#[test]
fn an_atomic_write_under_a_full_disk_fake_leaves_no_file() {
    let _time = timed("an_atomic_write_under_a_full_disk_fake_leaves_no_file");
    let dir = Temp::new("full");
    let root = profile::root(&dir.0);
    let p = profile::of_source("Indoor", &suite_source(), 1).unwrap();
    let folder = profile::folder(&root, &p.camera).unwrap();
    let path = folder.join("Indoor.json");
    let full = |f: &mut std::fs::File, bytes: &[u8]| -> io::Result<()> {
        f.write_all(&bytes[..bytes.len() / 2])?;
        Err(io::Error::from_raw_os_error(28))
    };
    let e = profile::save_with(&root, &p, full).unwrap_err();
    assert!(
        matches!(
            e,
            ProfileError::Io {
                kind: io::ErrorKind::StorageFull,
                ..
            }
        ),
        "{e:?}"
    );
    eprintln!("{e}");
    no_file(&folder, "Indoor").unwrap();

    // The control: a temporary file's name, as core's TempFile makes
    // one, left in the folder.
    let left = folder.join(".spherecut-0123456789abcdef.tmp");
    assert!(is_temp_name(".spherecut-0123456789abcdef.tmp"));
    std::fs::write(&left, &profile::to_bytes(&p)[..10]).unwrap();
    let e = must_fail("a temporary file left", no_file(&folder, "Indoor"));
    eprintln!("control: {e}");
    std::fs::remove_file(&left).unwrap();
    // The control: the same half written with a plain create.
    let bytes = profile::to_bytes(&p);
    std::fs::File::create(&path)
        .unwrap()
        .write_all(&bytes[..bytes.len() / 2])
        .unwrap();
    let e = must_fail("a plain create stopped halfway", no_file(&folder, "Indoor"));
    eprintln!("control: {e}");
    std::fs::remove_file(&path).unwrap();
    // The control: a writer that writes every byte.
    profile::save_with(&root, &p, |f, bytes| f.write_all(bytes)).unwrap();
    let e = must_fail(
        "a writer that writes every byte",
        no_file(&folder, "Indoor"),
    );
    eprintln!("control: {e}");

    // An older stitch profile of that name stays as it was.
    let older = std::fs::read(&path).unwrap();
    let newer = Profile {
        tune: Tune {
            feather_deg: 4.0,
            ..p.tune
        },
        ..p.clone()
    };
    let e = profile::save_with(&root, &newer, full).unwrap_err();
    assert!(
        matches!(
            e,
            ProfileError::Io {
                kind: io::ErrorKind::StorageFull,
                ..
            }
        ),
        "{e:?}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), older);
    assert_eq!(names_in(&folder), ["Indoor.json"]);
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

    // A geometry of the other binding reads each block from the other
    // track, and the media's gains, by block, go with their pictures
    // (M3.21's review). Control: gains that differ between the blocks.
    let mut other = own.clone();
    other.geometry.binding = match source.geometry.binding {
        Binding::Direct => Binding::Reversed,
        Binding::Reversed => Binding::Direct,
    };
    let l_other = loaded(&profile::of_source("Other", &other, 1).unwrap());
    let applying = profile::edits(id, &source, &l_other).unwrap();
    let [
        Edit::SetSource {
            source: swapped, ..
        },
    ] = applying.edits.as_slice()
    else {
        panic!("{:?}", applying.edits)
    };
    let Source::DualFisheye(swapped) = swapped else {
        panic!("{swapped:?}")
    };
    assert_eq!(swapped.gains, source.gains.swapped());
    must_fail(
        "the media's gains are the same of either block",
        source.gains.swapped() == source.gains,
    );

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

/// A camera's folder is named one to one from its make, model and
/// serial, each escaped, and is a child of the root by name (a folder
/// that is a link is followed, as the linked profile's test holds); a
/// missing or empty part, or a name past 255 bytes, gives none. Control:
/// two cameras whose parts joined with '-' alone collide get two folders,
/// and the same one-to-one check run on that plain join fails.
#[test]
fn the_camera_folder_is_named_one_to_one_and_stays_inside_the_root() {
    let _time = timed("the_camera_folder_is_named_one_to_one_and_stays_inside_the_root");
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("profile-root");
    assert_eq!(
        profile::folder_name(&suite_camera()).as_deref(),
        Some("Insta360-Insta360 X5-STITCHSUITE1")
    );
    let camera = |make: Option<&str>, model: Option<&str>, serial: Option<&str>| Camera {
        make: make.map(Into::into),
        model: model.map(Into::into),
        firmware: Some("v1".into()),
        serial: serial.map(Into::into),
    };
    for (part, escaped) in [
        ("a/b", "a%2Fb"),
        ("a-b", "a%2Db"),
        ("a%b", "a%25b"),
        ("a\0b", "a%00b"),
        ("a\nb", "a%0Ab"),
        ("\u{1f}", "%1F"),
        ("\u{7f}", "%7F"),
        (".", "%2E"),
        ("..", "%2E."),
        (".x", "%2Ex"),
        ("x.y", "x.y"),
        ("é ½", "é ½"),
        ("Insta360 X5", "Insta360 X5"),
    ] {
        for (c, want) in [
            (
                camera(Some(part), Some("m"), Some("s")),
                format!("{escaped}-m-s"),
            ),
            (
                camera(Some("k"), Some(part), Some("s")),
                format!("k-{escaped}-s"),
            ),
            (
                camera(Some("k"), Some("m"), Some(part)),
                format!("k-m-{escaped}"),
            ),
        ] {
            assert_eq!(profile::folder_name(&c), Some(want), "{part:?}");
            inside(&root, &c).unwrap();
        }
    }
    for missing in [None, Some("")] {
        for c in [
            camera(missing, Some("m"), Some("s")),
            camera(Some("k"), missing, Some("s")),
            camera(Some("k"), Some("m"), missing),
        ] {
            assert_eq!(profile::folder_name(&c), None, "{c:?}");
            assert_eq!(profile::folder(&root, &c), None, "{c:?}");
        }
    }
    // The bound is on the escaped name: 255 bytes kept, 256 none.
    let a = "a".repeat(251);
    let dashes = "-".repeat(83);
    for (c, len) in [
        (camera(Some(&*a), Some("m"), Some("s")), 255),
        (camera(Some(&*dashes), Some("bc"), Some("de")), 255),
    ] {
        assert_eq!(profile::folder_name(&c).map(|n| n.len()), Some(len));
        inside(&root, &c).unwrap();
    }
    let a = "a".repeat(252);
    for c in [
        camera(Some(&*a), Some("m"), Some("s")),
        camera(Some(&*dashes), Some("bc"), Some("def")),
    ] {
        assert_eq!(profile::folder_name(&c), None);
    }
    // Every camera of the parts below, in each place, gets its own folder,
    // inside the root.
    let parts: &[&str] = &[
        "a", "b", "c", "d", "a-b", "b-c", "a-b-c", "a/b", "a%2Fb", "a%b", "%", "%25", "%2D",
        "a\0b", "a\nb", ".", "..", ".x", "%2Ex", "x.", "\u{7f}", "é",
    ];
    let cameras = parts
        .iter()
        .flat_map(|&make| {
            parts.iter().flat_map(move |&model| {
                parts
                    .iter()
                    .map(move |&serial| camera(Some(make), Some(model), Some(serial)))
            })
        })
        .collect::<Vec<_>>();
    one_to_one(&cameras, profile::folder_name).unwrap();
    for c in &cameras {
        inside(&root, c).unwrap();
    }
    // The control: two cameras the plain join can't tell apart.
    let two = [
        camera(Some("a-b"), Some("c"), Some("d")),
        camera(Some("a"), Some("b-c"), Some("d")),
    ];
    one_to_one(&two, profile::folder_name).unwrap();
    let plain = |c: &Camera| {
        Some(
            [&c.make, &c.model, &c.serial]
                .map(|p| p.clone().unwrap_or_default())
                .join("-"),
        )
    };
    let e = must_fail("the parts joined with '-' alone", one_to_one(&two, plain));
    eprintln!("control: {e}");
}

/// A link in the store: a stitch profile's file that is a symbolic link
/// is read through it, and a save of that name replaces the link with the
/// new file, never writing through it as D16 writes an output, so the
/// link's target is left as it was and a save writes nothing outside the
/// camera's folder; a dangling link is replaced the same way, its target
/// never made, and a link to what isn't a regular file refuses the save
/// and stays, with no temporary file left: `Io` with `InvalidInput` for
/// `/dev/null`, and with `IsADirectory` for a folder. The camera's folder
/// is inside the root by name only: one that is itself a link is
/// followed. Controls, each the same check: the listing check on the
/// folder listed before the link was made; the "replaced" check and the
/// new bytes' check on the link before the save; the dangling check on
/// the dangling link before its save, and handed a target that is there;
/// the refusal check on a save of a plain name, handed a regular file for
/// the link, with a temporary file left in the folder, and handed the
/// other refusal's kind; and the linked folder's check before that
/// camera's save.
#[test]
fn a_linked_profile_is_read_through_and_replaced_by_a_save() {
    let _time = timed("a_linked_profile_is_read_through_and_replaced_by_a_save");
    let dir = Temp::new("links");
    let root = profile::root(&dir.0);
    let camera = suite_camera();
    let folder = profile::folder(&root, &camera).unwrap();
    std::fs::create_dir_all(&folder).unwrap();
    let outside = dir.0.join("outside");
    std::fs::create_dir(&outside).unwrap();

    // A stitch profile linked in from outside the folder is read through.
    let p = profile::of_source("Linked", &suite_source(), 1).unwrap();
    let target = outside.join("Linked.json");
    let was = profile::to_bytes(&p);
    std::fs::write(&target, &was).unwrap();
    let link = folder.join("Linked.json");
    let unlinked = profile::list(&root, &camera).unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let listed = profile::list(&root, &camera).unwrap();
    let want = ProfileRef::of("Linked", &was);
    let offers_the_link = |listed: &[Listed]| offered(listed) == [("Linked", &want)];
    assert!(offers_the_link(&listed), "{:?}", offered(&listed));
    // The control: the folder listed before the link was made.
    must_fail("the folder before the link", offers_the_link(&unlinked));
    eprintln!("control: {:?} offered", offered(&unlinked));
    // A save of its name replaces the link, not its target.
    let later = Profile {
        saved: 2,
        ..p.clone()
    };
    // The controls: before the save, the link is there, and reads as the
    // target's bytes.
    let e = must_fail("the link before the save", replaced(&link, &target, &was));
    eprintln!("control: {e}");
    let e = must_fail("the link's bytes before the save", holds(&link, &later));
    eprintln!("control: {e}");
    let saved = profile::save(&root, &later).unwrap();
    assert_eq!(saved.path, link);
    replaced(&link, &target, &was).unwrap();
    holds(&link, &later).unwrap();

    // A dangling link is replaced too, and its target never made.
    let nowhere = outside.join("nowhere.json");
    let dangling = folder.join("Dangling.json");
    std::os::unix::fs::symlink(&nowhere, &dangling).unwrap();
    // The control: the dangling link before its save.
    let e = must_fail(
        "the dangling link before its save",
        replaced_unmade(&dangling, &nowhere),
    );
    eprintln!("control: {e}");
    let named = |name: &str| Profile {
        name: name.into(),
        ..p.clone()
    };
    profile::save(&root, &named("Dangling")).unwrap();
    replaced_unmade(&dangling, &nowhere).unwrap();
    // The control: the same check handed a target that is there.
    let e = must_fail(
        "a target that is there",
        replaced_unmade(&dangling, &target),
    );
    eprintln!("control: {e}");

    // A link to what isn't a regular file refuses the save, and stays,
    // with no temporary file left: a device, and a folder.
    let null = folder.join("Null.json");
    std::os::unix::fs::symlink("/dev/null", &null).unwrap();
    let refused = profile::save(&root, &named("Null"));
    let device = io::ErrorKind::InvalidInput;
    refused_and_left(&refused, device, &null, &folder).unwrap();
    eprintln!("{}", refused.as_ref().unwrap_err());
    let to_folder = folder.join("Folder.json");
    std::os::unix::fs::symlink(&outside, &to_folder).unwrap();
    let refused_folder = profile::save(&root, &named("Folder"));
    let a_folder = io::ErrorKind::IsADirectory;
    refused_and_left(&refused_folder, a_folder, &to_folder, &folder).unwrap();
    eprintln!("{}", refused_folder.as_ref().unwrap_err());
    // The controls: a save of a plain name, which is made; a regular file
    // handed as the link; a temporary file left in the folder; and the
    // device's refusal handed the folder's kind.
    let plain = profile::save(&root, &named("Plain"));
    let e = must_fail(
        "a save of a plain name",
        refused_and_left(&plain, device, &null, &folder),
    );
    eprintln!("control: {e}");
    let e = must_fail(
        "a regular file for the link",
        refused_and_left(&refused, device, &dangling, &folder),
    );
    eprintln!("control: {e}");
    let left = folder.join(".spherecut-0123456789abcdef.tmp");
    std::fs::write(&left, b"").unwrap();
    let e = must_fail(
        "a temporary file left",
        refused_and_left(&refused, device, &null, &folder),
    );
    eprintln!("control: {e}");
    std::fs::remove_file(&left).unwrap();
    let e = must_fail(
        "the device's refusal taken for the folder's",
        refused_and_left(&refused, a_folder, &null, &folder),
    );
    eprintln!("control: {e}");

    // A camera's folder that is a link is followed out of the root.
    let mut other = camera.clone();
    other.serial = Some("STITCHSUITE3".into());
    let away = dir.0.join("away");
    std::fs::create_dir(&away).unwrap();
    std::os::unix::fs::symlink(&away, profile::folder(&root, &other).unwrap()).unwrap();
    let theirs = Profile {
        camera: other,
        ..p.clone()
    };
    // The control: the folder it points to, before that camera's save.
    let e = must_fail(
        "the linked folder before its save",
        holds(&away.join("Linked.json"), &theirs),
    );
    eprintln!("control: {e}");
    profile::save(&root, &theirs).unwrap();
    holds(&away.join("Linked.json"), &theirs).unwrap();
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

/// "Use for this camera" (M3 plan 17): the mark names the stitch profile
/// a camera's new project applies, in a file that holds the name and a
/// newline, which no list offers; another serial and a camera with no
/// folder have none; a mark naming a deleted profile is that file's
/// error, never none, as is one naming a corrupt or another camera's
/// profile; a bad mark is a bad name, and a mark that isn't a regular
/// file is no file. The list beside the mark is in the names' byte
/// order, "Indoor" before "Indoor 2" though "Indoor 2.json" sorts before
/// "Indoor.json". Controls: the same "gives the marked profile" check run
/// before any mark, the name-order check run on the file names' order,
/// and the no-file check run on a mark that is a regular file, each
/// fails.
#[test]
fn the_default_is_marked_and_read_per_camera() {
    let _time = timed("the_default_is_marked_and_read_per_camera");
    let dir = Temp::new("default");
    let root = profile::root(&dir.0);
    let camera = suite_camera();
    let indoor = profile::save(
        &root,
        &profile::of_source("Indoor", &suite_source(), 1).unwrap(),
    )
    .unwrap();
    let mut outdoor = suite_source();
    outdoor.tune.feather_deg = 3.0;
    let outdoor =
        profile::save(&root, &profile::of_source("Outdoor", &outdoor, 1).unwrap()).unwrap();
    // A name that "Indoor" begins, whose next byte sorts before the '.'
    // of ".json".
    let mut indoor_2 = suite_source();
    indoor_2.tune.feather_deg = 2.5;
    profile::save(
        &root,
        &profile::of_source("Indoor 2", &indoor_2, 1).unwrap(),
    )
    .unwrap();
    let folder = profile::folder(&root, &camera).unwrap();
    let mark = folder.join(profile::DEFAULT_FILE);

    // The control: before any mark there is none.
    assert_eq!(profile::default_of(&root, &camera), Ok(None));
    let e = must_fail(
        "default_of before any mark",
        gives(profile::default_of(&root, &camera), &indoor.path),
    );
    eprintln!("control: {e}");

    profile::mark_default(&root, &camera, "Indoor").unwrap();
    gives(profile::default_of(&root, &camera), &indoor.path).unwrap();
    assert_eq!(std::fs::read(&mark).unwrap(), b"Indoor\n");
    let listed = profile::list(&root, &camera).unwrap();
    let names = listed.iter().map(|l| l.name.as_str()).collect::<Vec<_>>();
    in_name_order(&names).unwrap();
    assert_eq!(names, ["Indoor", "Indoor 2", "Outdoor"]);
    // The control: the file names' own order, ".json" and all.
    let files = names_in(&folder);
    let by_file = files
        .iter()
        .filter_map(|n| n.strip_suffix(".json"))
        .collect::<Vec<_>>();
    assert_eq!(by_file, ["Indoor 2", "Indoor", "Outdoor"]);
    let e = must_fail("the file names' order", in_name_order(&by_file));
    eprintln!("control: {e}");

    // Another serial, its folder there, has no mark; a camera with no
    // serial has no folder.
    let mut other = camera.clone();
    other.serial = Some("STITCHSUITE2".into());
    let mut theirs = profile::of_source("Theirs", &suite_source(), 1).unwrap();
    theirs.camera = other.clone();
    let their_saved = profile::save(&root, &theirs).unwrap();
    assert_eq!(profile::default_of(&root, &other), Ok(None));
    let mut no_serial = camera.clone();
    no_serial.serial = None;
    assert_eq!(profile::default_of(&root, &no_serial), Ok(None));
    assert_eq!(
        profile::mark_default(&root, &no_serial, "Indoor"),
        Err(ProfileError::NoFolder)
    );

    // Marking another name replaces the mark, and leaves no temporary
    // file.
    profile::mark_default(&root, &camera, "Outdoor").unwrap();
    gives(profile::default_of(&root, &camera), &outdoor.path).unwrap();
    assert_eq!(std::fs::read(&mark).unwrap(), b"Outdoor\n");
    assert_eq!(
        names_in(&folder),
        [
            "Indoor 2.json",
            "Indoor.json",
            "Outdoor.json",
            profile::DEFAULT_FILE
        ]
    );

    // A bad name is refused and writes nothing.
    let before = listing(&dir.0);
    for (name, why) in [
        (".x", "begins with a dot"),
        ("a/b", "holds a /"),
        ("", "is empty"),
    ] {
        assert_eq!(
            profile::mark_default(&root, &camera, name),
            Err(ProfileError::BadName(why))
        );
    }
    assert_eq!(listing(&dir.0), before);

    // A mark whose stitch profile is gone is its file's error.
    std::fs::remove_file(&outdoor.path).unwrap();
    let gone = profile::default_of(&root, &camera);
    assert!(
        matches!(
            gone,
            Err(ProfileError::Io {
                kind: io::ErrorKind::NotFound,
                ..
            })
        ),
        "{gone:?}"
    );
    // So is one naming a corrupt stitch profile, or another camera's.
    let broken = folder.join("broken.json");
    std::fs::write(&broken, b"{").unwrap();
    profile::mark_default(&root, &camera, "broken").unwrap();
    let corrupt = profile::default_of(&root, &camera);
    assert_eq!(corrupt, Err(profile::load(&broken).unwrap_err()));
    assert!(
        matches!(corrupt, Err(ProfileError::Damaged { .. })),
        "{corrupt:?}"
    );
    std::fs::copy(&their_saved.path, folder.join("Theirs.json")).unwrap();
    profile::mark_default(&root, &camera, "Theirs").unwrap();
    assert_eq!(
        profile::default_of(&root, &camera),
        Err(ProfileError::OtherCamera {
            part: CameraPart::Serial
        })
    );

    // A mark written by hand: its one newline is taken off, and what is
    // left must be a name.
    let hundred = "a".repeat(100);
    let long = format!("{}\n", "a".repeat(101));
    assert_eq!(long.len(), 102);
    for (text, want) in [
        (b"Indoor".to_vec(), Ok(())),
        (format!("{hundred}\n").into_bytes(), Err(None)),
        (b"a/b\n".to_vec(), Err(Some("holds a /"))),
        (
            b"Indoor\n\n".to_vec(),
            Err(Some("holds a control character")),
        ),
        (b"\n".to_vec(), Err(Some("is empty"))),
        (long.into_bytes(), Err(Some("is longer than 100 bytes"))),
        (b"\xff\n".to_vec(), Err(Some("isn't UTF-8"))),
    ] {
        std::fs::write(&mark, &text).unwrap();
        let got = profile::default_of(&root, &camera);
        match want {
            Ok(()) => gives(got, &indoor.path).unwrap(),
            // A name of 100 bytes passes, and its file isn't there.
            Err(None) => assert!(
                matches!(
                    got,
                    Err(ProfileError::Io {
                        kind: io::ErrorKind::NotFound,
                        ..
                    })
                ),
                "{got:?}"
            ),
            Err(Some(why)) => assert_eq!(got, Err(ProfileError::BadName(why))),
        }
    }

    // A mark that isn't a regular file, a folder here, is no file. The
    // control: the same check on the mark as it is, a regular file.
    let e = must_fail(
        "a mark that is a regular file",
        not_a_file(profile::default_of(&root, &camera)),
    );
    eprintln!("control: {e}");
    std::fs::remove_file(&mark).unwrap();
    std::fs::create_dir(&mark).unwrap();
    not_a_file(profile::default_of(&root, &camera)).unwrap();
}

/// Every call that reads or writes the store calls `may_block` before
/// anything else (M3 plan 5.1; D62): on a thread marked as the UI thread
/// each of the seven panics with words of its own and writes nothing,
/// while `edits`, which is pure, returns. Control: unmarked, each
/// returns.
#[test]
fn every_profile_call_panics_on_the_ui_thread() {
    let _time = timed("every_profile_call_panics_on_the_ui_thread");
    let dir = Temp::new("ui");
    let root = profile::root(&dir.0);
    let camera = suite_camera();
    let p = profile::of_source("Indoor", &suite_source(), 1).unwrap();
    let saved = profile::save(&root, &p).unwrap();
    profile::mark_default(&root, &camera, "Indoor").unwrap();
    let other = profile::of_source("Other", &suite_source(), 1).unwrap();
    let bytes = profile::to_bytes(&p);
    type Call = Arc<dyn Fn() + Send + Sync>;
    let calls: [(&str, Call); 7] = [
        ("listing stitch profiles", {
            let (root, camera) = (root.clone(), camera.clone());
            Arc::new(move || {
                let _ = profile::list(&root, &camera);
            })
        }),
        ("loading a stitch profile", {
            let path = saved.path.clone();
            Arc::new(move || {
                let _ = profile::load(&path);
            })
        }),
        ("reading a stitch profile", {
            let bytes = bytes.clone();
            Arc::new(move || {
                let _ = profile::read(Cursor::new(bytes.clone()), None);
            })
        }),
        ("saving a stitch profile", {
            let (root, other) = (root.clone(), other.clone());
            Arc::new(move || {
                let _ = profile::save(&root, &other);
            })
        }),
        ("saving a stitch profile", {
            let (root, other) = (root.clone(), other.clone());
            Arc::new(move || {
                let _ = profile::save_with(&root, &other, |f, b| f.write_all(b));
            })
        }),
        ("marking a camera's default stitch profile", {
            let (root, camera) = (root.clone(), camera.clone());
            Arc::new(move || {
                let _ = profile::mark_default(&root, &camera, "Other");
            })
        }),
        ("reading a camera's default stitch profile", {
            let (root, camera) = (root.clone(), camera.clone());
            Arc::new(move || {
                let _ = profile::default_of(&root, &camera);
            })
        }),
    ];
    let before = listing(&dir.0);
    for (words, call) in &calls {
        let call = call.clone();
        let said = panics_on(true, move || call()).expect("returned on the UI thread");
        assert!(
            said.starts_with(&format!("{words} would block the UI thread")),
            "{said}"
        );
    }
    assert_eq!(listing(&dir.0), before, "a call wrote on the UI thread");
    // edits is pure.
    let (id, source) = fisheye(&suite_project());
    let l = loaded(&p);
    assert_eq!(
        panics_on(true, move || {
            profile::edits(id, &source, &l).unwrap();
        }),
        None
    );
    // The control: unmarked, each returns.
    for (words, call) in &calls {
        let call = call.clone();
        must_fail(
            &format!("{words} on a thread not marked"),
            panics_on(false, move || call()).is_some(),
        );
    }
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

/// A folder of the test's own under the target's temporary folder,
/// removed when dropped.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("profile-{}-{name}", std::process::id()));
        // One a killed run left.
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// Everything under `dir`, by path relative to it, sorted: a folder with
/// a trailing `/` and no bytes, a file with its bytes, anything else
/// (a FIFO) with none read.
fn listing(dir: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                out.push((format!("{rel}/"), Vec::new()));
                walk(base, &path, out);
            } else if kind.is_file() {
                out.push((rel, std::fs::read(&path).unwrap()));
            } else {
                out.push((rel, b"(not a file)".to_vec()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// The names in `folder`, sorted.
fn names_in(folder: &Path) -> Vec<String> {
    let mut names = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

/// Section 17's test 1's check: the file `saved` names loads back as `p`,
/// with the reference to its bytes as they are on disk, which `saved`
/// gave too, and the loaded profile writes those bytes again.
fn loads_back(p: &Profile, saved: &Saved) -> Result<(), String> {
    let bytes = std::fs::read(&saved.path).map_err(|e| e.to_string())?;
    let l = profile::load(&saved.path).map_err(|e| e.to_string())?;
    let reference = ProfileRef::of(&p.name, &bytes);
    if l.profile != *p {
        return Err(format!(
            "it loads as another stitch profile: {:?}",
            l.profile
        ));
    }
    if l.reference != reference || saved.reference != reference {
        return Err(format!(
            "its reference isn't its bytes': {:?}, {:?}, {reference:?}",
            l.reference, saved.reference
        ));
    }
    if profile::to_bytes(&l.profile) != bytes {
        return Err("the loaded stitch profile writes other bytes".into());
    }
    Ok(())
}

/// The store's check: the one file under the config home `c` is `place`,
/// and the only folders are the ones above it.
fn at_its_place(c: &Path, place: &Path) -> Result<(), String> {
    let rel = place.strip_prefix(c).map_err(|e| e.to_string())?;
    let mut want = rel
        .ancestors()
        .skip(1)
        .filter(|a| !a.as_os_str().is_empty())
        .map(|a| format!("{}/", a.display()))
        .collect::<Vec<_>>();
    want.push(rel.display().to_string());
    want.sort();
    let got = listing(c)
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    if got == want {
        Ok(())
    } else {
        Err(format!("{got:?}, not {want:?}"))
    }
}

/// The refusal check: `save` refuses `p` and leaves everything under the
/// config home `c` as it was; the error.
fn refused_unwritten(c: &Path, root: &Path, p: &Profile) -> Result<ProfileError, String> {
    let before = listing(c);
    let saved = profile::save(root, p);
    if listing(c) != before {
        return Err(format!("{saved:?}, and it wrote under the config home"));
    }
    match saved {
        Err(e) => Ok(e),
        Ok(s) => Err(format!("it saved {:?}", s.path)),
    }
}

/// The names `list` offers, each with its reference: the entries with a
/// stitch profile to apply.
fn offered(listed: &[Listed]) -> Vec<(&str, &ProfileRef)> {
    listed
        .iter()
        .filter_map(|l| Some((l.name.as_str(), &l.read.as_ref().ok()?.reference)))
        .collect()
}

/// Section 17's test 2's check: no entry named `name` has a stitch
/// profile to apply.
fn not_offered(listed: &[Listed], name: &str) -> Result<(), String> {
    match listed.iter().find(|l| l.name == name && l.read.is_ok()) {
        Some(l) => Err(format!("{} is offered", l.name)),
        None => Ok(()),
    }
}

/// The dot-file check: no entry of `listed`, with or without a stitch
/// profile to apply, is named `name`.
fn not_listed(listed: &[Listed], name: &str) -> Result<(), String> {
    match listed.iter().find(|l| l.name == name) {
        Some(l) => Err(format!("{} is listed: {:?}", l.name, l.read)),
        None => Ok(()),
    }
}

/// Section 17's test 3's check: the project file at `path` holds `was`,
/// loads with `reference` and `tune` on its media, and saves again to
/// `was`.
fn unchanged(was: &[u8], path: &Path, reference: &ProfileRef, tune: &Tune) -> Result<(), String> {
    if std::fs::read(path).map_err(|e| e.to_string())? != was {
        return Err("the project file's bytes differ".into());
    }
    let project = file::load(path).map_err(|e| e.to_string())?;
    let (_, source) = fisheye(&project);
    if source.profile.as_ref() != Some(reference) || source.tune != *tune {
        return Err(format!(
            "it loads with {:?} and {:?}",
            source.profile, source.tune
        ));
    }
    let again = path.with_extension("again");
    file::save(&project, &again).map_err(|e| e.to_string())?;
    if std::fs::read(&again).map_err(|e| e.to_string())? != was {
        return Err("saved again, its bytes differ".into());
    }
    Ok(())
}

/// Section 17's test 5's check: `l` is listed with its error and no
/// stitch profile to apply.
fn listed_with_its_error(l: &Listed) -> Result<(), String> {
    match &l.read {
        Err(_) => Ok(()),
        Ok(_) => Err(format!(
            "{} is listed with a stitch profile to apply",
            l.name
        )),
    }
}

/// The search for file text in an error's words: the planted name,
/// model and key.
fn quotes_no_file_text(words: &str) -> Result<(), String> {
    match ["PLANTEDNAME", "PLANTEDMODEL", "PLANTEDKEY"]
        .into_iter()
        .find(|planted| words.contains(planted))
    {
        Some(planted) => Err(format!("{words:?} quotes {planted}")),
        None => Ok(()),
    }
}

/// Section 17's test 6's check: `folder` holds no `<name>.json` and no
/// temporary file.
fn no_file(folder: &Path, name: &str) -> Result<(), String> {
    let left = names_in(folder)
        .into_iter()
        .filter(|n| *n == format!("{name}.json") || is_temp_name(n))
        .collect::<Vec<_>>();
    if left.is_empty() {
        Ok(())
    } else {
        Err(format!("{left:?} left in the folder"))
    }
}

/// The link check: `link` is a regular file now, and `target`, which it
/// pointed to, still holds `was`.
fn replaced(link: &Path, target: &Path, was: &[u8]) -> Result<(), String> {
    let kind = std::fs::symlink_metadata(link)
        .map_err(|e| e.to_string())?
        .file_type();
    if !kind.is_file() {
        return Err(format!("{} isn't a regular file: {kind:?}", link.display()));
    }
    if std::fs::read(target).map_err(|e| e.to_string())? != was {
        return Err(format!("{} was written", target.display()));
    }
    Ok(())
}

/// The bytes' check: `file`, read as a read follows links, holds `p`'s
/// bytes.
fn holds(file: &Path, p: &Profile) -> Result<(), String> {
    let got = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    if got == profile::to_bytes(p) {
        Ok(())
    } else {
        Err(format!("{} holds other bytes", file.display()))
    }
}

/// The dangling link's check: `link` is a regular file now, and `target`,
/// which it pointed to, isn't there.
fn replaced_unmade(link: &Path, target: &Path) -> Result<(), String> {
    let kind = std::fs::symlink_metadata(link)
        .map_err(|e| e.to_string())?
        .file_type();
    if !kind.is_file() {
        return Err(format!("{} isn't a regular file: {kind:?}", link.display()));
    }
    if std::fs::symlink_metadata(target).is_ok() {
        return Err(format!("{} is there", target.display()));
    }
    Ok(())
}

/// The refusal check: `refused`, a save over `link`, a link to what isn't
/// a regular file, is `Io` with `kind`; `link` is still a link; and no
/// temporary file is left in `folder`.
fn refused_and_left(
    refused: &Result<Saved, ProfileError>,
    kind: io::ErrorKind,
    link: &Path,
    folder: &Path,
) -> Result<(), String> {
    if !matches!(refused, Err(ProfileError::Io { kind: k, .. }) if *k == kind) {
        return Err(format!("{refused:?}, not Io with {kind:?}"));
    }
    let kind = std::fs::symlink_metadata(link)
        .map_err(|e| e.to_string())?
        .file_type();
    if !kind.is_symlink() {
        return Err(format!("{} isn't a link: {kind:?}", link.display()));
    }
    let left = names_in(folder)
        .into_iter()
        .filter(|n| is_temp_name(n))
        .collect::<Vec<_>>();
    if !left.is_empty() {
        return Err(format!("{left:?} left in the folder"));
    }
    Ok(())
}

/// The folder check: `camera`'s folder is one name below `root`.
fn inside(root: &Path, camera: &Camera) -> Result<(), String> {
    let folder = profile::folder(root, camera).ok_or("no folder")?;
    let below = folder.strip_prefix(root).map_err(|e| e.to_string())?;
    let parts = below.components().collect::<Vec<_>>();
    if folder.parent() == Some(root) && matches!(parts.as_slice(), [Component::Normal(_)]) {
        Ok(())
    } else {
        Err(format!("{folder:?} isn't one name below the root"))
    }
}

/// The one-to-one check: `name` gives each of `cameras` a name, and no
/// two cameras the same.
fn one_to_one(cameras: &[Camera], name: impl Fn(&Camera) -> Option<String>) -> Result<(), String> {
    let mut seen: HashMap<String, &Camera> = HashMap::new();
    for c in cameras {
        let n = name(c).ok_or_else(|| format!("{c:?} has no name"))?;
        if let Some(other) = seen.insert(n.clone(), c)
            && other != c
        {
            return Err(format!("{other:?} and {c:?} are both {n:?}"));
        }
    }
    Ok(())
}

/// The default's check: `got` is the stitch profile at `path`, as `load`
/// gives it.
fn gives(got: Result<Option<Loaded>, ProfileError>, path: &Path) -> Result<(), String> {
    let want = profile::load(path).map_err(|e| e.to_string())?;
    match got {
        Ok(Some(l)) if l == want => Ok(()),
        other => Err(format!("{other:?}")),
    }
}

/// A reader that fails any read: what follows [`past_the_cap`]'s bytes.
struct Tripwire;

impl Read for Tripwire {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("read past MAX_BYTES and one byte"))
    }
}

/// `MAX_BYTES` and one spaces, then a [`Tripwire`].
fn past_the_cap() -> impl Read {
    Cursor::new(vec![b' '; profile::MAX_BYTES as usize + 1]).chain(Tripwire)
}

/// The cap's check: `read`, given [`past_the_cap`], calls it too large
/// without reaching the tripwire.
fn stops_at_the_cap(
    read: impl FnOnce(Box<dyn Read>) -> Result<(), ProfileError>,
) -> Result<(), String> {
    match read(Box::new(past_the_cap())) {
        Err(ProfileError::TooLarge) => Ok(()),
        other => Err(format!("{other:?}")),
    }
}

/// The list's order check: `names` are in their own byte order, as a
/// String sorts.
fn in_name_order(names: &[&str]) -> Result<(), String> {
    let mut sorted = names.to_vec();
    sorted.sort_unstable();
    if sorted == names {
        Ok(())
    } else {
        Err(format!("{names:?}, not {sorted:?}"))
    }
}

/// The mark's check: `got` is [`ProfileError::NotAFile`].
fn not_a_file(got: Result<Option<Loaded>, ProfileError>) -> Result<(), String> {
    match got {
        Err(ProfileError::NotAFile) => Ok(()),
        other => Err(format!("{other:?}")),
    }
}

/// What `f` panicked with, run on a thread of its own, marked as the UI
/// thread when `marked`; `None` if it returned (as companions.rs has it).
fn panics_on(marked: bool, f: impl FnOnce() + Send + 'static) -> Option<String> {
    std::thread::spawn(move || {
        if marked {
            mark_ui_thread_with(OnBlock::Panic);
        }
        f();
    })
    .join()
    .err()
    .map(|e| e.downcast_ref::<String>().cloned().unwrap_or_default())
}
