//! The project file (M2 plan sections 5 and 11, M3 plan 11.2): save and
//! load, the checked-in schema 1 to 5 files, frozen, schema 6's
//! fixture, each opening to its project (M5.8), refusals, relative
//! paths, and media that has moved or changed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};

use common::*;
use proptest::prelude::*;
use spherecut_core::project::file::{self, FileError, MediaStatus};
use spherecut_core::project::*;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::perspective::{LensShape, Morph, Projection};
use spherecut_sphere::rig::{
    Binding, CalibTerms, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, LensCalib,
    LensTune, QuarterTurn, Status, TranslationConv, Tune, TurnAxis,
};
use spherecut_testkit::bless;
use spherecut_testkit::control::must_fail;

/// The checked-in file, and where its media is said to be.
fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

/// A project with something of every kind in it, made by edits.
fn rich() -> Project {
    let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/clips/VID_1.mp4");
    let mut p = project_at(media.to_str().unwrap());
    let c = clip(&p);
    let s = sequence(&p);
    p.apply(&[Edit::AddTarget {
        target: target(&p, "rider", 30.0, -10.0),
    }])
    .unwrap();
    let t = p.targets()[0].id;
    p.apply(&[
        Edit::SetTrim {
            clip: c,
            start: Some(frame(15)),
            end: Some(spherecut_core::Time(
                spherecut_core::Rational::new(29029, 3001).unwrap(),
            )),
        },
        Edit::AddKey {
            clip: c,
            key: orientation_key(frame(60), ypr(90.0, 10.0, 0.0)),
        },
        Edit::AddKey {
            clip: c,
            key: AnyKey::Orientation(Key {
                id: KeyId::NEW,
                at: frame(120),
                value: Orient::Aim {
                    target: t,
                    roll_deg: 2.5,
                },
                ease: Ease {
                    into: Side::Stop,
                    out: Side::Linear,
                    hold: false,
                },
                spin: 1,
            }),
        },
        Edit::AddKey {
            clip: c,
            key: fov_key(frame(60), 62.5),
        },
        Edit::AddKey {
            clip: c,
            key: projection_key(frame(150), Projection::Stereographic),
        },
        Edit::AddKey {
            clip: c,
            key: AnyKey::Projection(Key {
                id: KeyId::NEW,
                at: frame(200),
                value: LensShape::Morph(Morph {
                    from: Projection::Stereographic,
                    to: Projection::Fisheye,
                    morph: 0.25,
                }),
                ease: Ease::STOP,
                spin: 0,
            }),
        },
        Edit::SetOrientMode {
            clip: c,
            mode: OrientMode::Free,
        },
        Edit::AddMarker {
            clip: c,
            marker: Marker {
                id: MarkerId::NEW,
                at: frame(45),
                name: "the jump".into(),
            },
        },
        Edit::SetOutput {
            sequence: s,
            output: Output::Flat {
                aspect: Aspect::Portrait,
                short_side: 1440,
            },
        },
    ])
    .unwrap();
    p
}

/// The schema 2 and schema 3 fixtures' project, 11.1's worked example:
/// [`rich`] with a camera file added after its equirect one.
fn with_camera() -> Project {
    let mut p = rich();
    p.apply(&[Edit::AddMedia {
        media: camera_media(),
    }])
    .unwrap();
    p
}

/// The schema 4 fixture's project (M4.7): [`with_camera`] with its
/// camera media at Lock, every field of the block other than its default
/// so that the fixture shows each, and its equirect media at Off.
fn with_camera_locked() -> Project {
    let mut p = with_camera();
    let media = p.media()[1].id;
    p.apply(&[Edit::SetStabilize {
        media,
        stabilize: Stabilize {
            mode: StabilizeMode::Lock,
            smoothing_s: 2.5,
            heading_offset_deg: -30.0,
            max_correction_deg: Some(45.0),
            reference_s: 1.5,
            sync_offset_ms: -1.6,
        },
    }])
    .unwrap();
    p
}

/// The schema 5 fixture's project (M5.1, D120): [`with_camera_locked`]
/// with each of schema 5's timeline keys once. Its video track is named
/// "A"; a second video track, "B", locked, holds two seconds of the
/// camera media laid after the first clip; and an audio track, "Sound",
/// muted, holds that cut's sound, linked to its picture.
fn with_timeline() -> Project {
    let mut p = with_camera_locked();
    let s = sequence(&p);
    let a = p.the_sequence().tracks[0].id;
    let track = |kind, name: &str, muted| Track {
        id: TrackId::NEW,
        kind,
        clips: Vec::new(),
        name: name.into(),
        muted,
        locked: false,
    };
    p.apply(&[
        Edit::SetTrack {
            track: a,
            name: Some("A".into()),
            muted: None,
            locked: None,
        },
        Edit::AddTrack {
            sequence: s,
            track: track(TrackKind::Video, "B", false),
            index: None,
        },
        Edit::AddTrack {
            sequence: s,
            track: track(TrackKind::Audio, "Sound", true),
            index: None,
        },
    ])
    .unwrap();
    let [b, sound] = [1, 2].map(|i| p.the_sequence().tracks[i].id);
    // A plain view: the first clip's aims at a target in its own media.
    let clip = Clip {
        id: ClipId::NEW,
        media: p.media()[1].id,
        source: Range {
            start: spherecut_core::Time::ZERO,
            end: spherecut_core::Time::from_secs(2),
        },
        at: spherecut_core::Time::ZERO,
        markers: Vec::new(),
        view: ViewAnim {
            mode: OrientMode::Level,
            orientation: KeyTrack::one(KeyId::NEW, Orient::View(ypr(20.0, 0.0, 0.0)), Ease::SMOOTH),
            fov: KeyTrack::one(KeyId::NEW, 90.0, Ease::SMOOTH),
            projection: KeyTrack::one(
                KeyId::NEW,
                LensShape::Pure(Projection::Rectilinear),
                Ease::STOP,
            ),
        },
        link: None,
        audio: ClipAudio::ON,
    };
    let at = p.the_clip().end();
    let laid = timeline::overwrite(
        &p,
        b,
        at,
        &timeline::Cut {
            clip,
            audio: Some(sound),
        },
    )
    .unwrap();
    p.apply(&laid.edits).unwrap();
    p.apply(&[Edit::SetTrack {
        track: b,
        name: None,
        muted: None,
        locked: Some(true),
    }])
    .unwrap();
    p
}

/// The schema 6 fixture's project (M5.9, D130): [`with_timeline`] with
/// each of schema 6's sequence keys once: a marker named "the turn" at
/// 1 s, an unnamed one a second past the sequence's end, and a saved In
/// at 1 s and Out at 2.5 s.
fn with_marks() -> Project {
    let mut p = with_timeline();
    let s = sequence(&p);
    let past = p
        .the_sequence()
        .end()
        .checked_add(spherecut_core::Time::from_secs(1))
        .unwrap();
    let marker = |at, name: &str| Marker {
        id: MarkerId::NEW,
        at,
        name: name.into(),
    };
    p.apply(&[
        Edit::AddSequenceMarker {
            sequence: s,
            marker: marker(spherecut_core::Time::from_secs(1), "the turn"),
        },
        Edit::AddSequenceMarker {
            sequence: s,
            marker: marker(past, ""),
        },
        Edit::SetRange {
            sequence: s,
            range: InOut {
                start: Some(spherecut_core::Time::from_secs(1)),
                end: Some(spherecut_core::Time::seconds(
                    spherecut_core::Rational::new(5, 2).unwrap(),
                )),
            },
        },
    ])
    .unwrap();
    p
}

/// A camera file of two fisheye lenses, as `media::project::project_media`
/// would make it from an X5-shaped file, with a tune of its own.
///
/// The calibration is no camera's: its V3 and V6 sets are synth's
/// `x5_like` and `x5_like_v6` (`synth/src/lens.rs`) with every number
/// changed in its last printed digits, so that the file holds none of
/// Pat's numbers (F137; `testkit::pats` holds those once). Its raw
/// strings print those sets in `docs/formats/insta360.md` §4.1's token
/// layout and were written by hand: core can call neither synth nor
/// camera, so nothing here parses them. Unit (b)'s `camera_source` tests,
/// in media, are what hold a snapshot's strings to its sets. The geometry
/// is the X5 row's placeholder (`camera/src/insta360/known.rs`), the tune
/// is off the default and validates, the gains are Fixed and the nadir
/// is filled.
fn camera_media() -> Media {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/clips/VID_2.insv");
    // Block 1's centre counts from the canvas's left, its square 5376
    // further on, as camera's `to_calibration` takes it off.
    let src = 5376.0;
    let v3 = [
        LensCalib {
            xi: 2.000003,
            fx: 4284.617,
            fy: 4284.283,
            cx: 2704.806,
            cy: 2673.296,
            ypr_deg: [0.302, -0.197, 90.503],
            t_m: [0.0; 3],
            terms: CalibTerms::V3 {
                k: [0.18632047, 2.04984362, -3.24446911],
                p: [-0.00143571, -0.00339245],
            },
        },
        LensCalib {
            xi: 1.999996,
            fx: 4291.034,
            fy: 4291.027,
            cx: 8045.104 - src,
            cy: 2703.397,
            ypr_deg: [-0.253, 0.348, 89.302],
            t_m: [-0.004457, 0.000019, -0.032004],
            terms: CalibTerms::V3 {
                k: [0.18940831, 2.07073074, -3.24103338],
                p: [0.00013836, -0.00299869],
            },
        },
    ];
    let v6 = [
        LensCalib {
            xi: 2.000002,
            fx: 4277.523,
            fy: 4277.266,
            cx: 2704.812,
            cy: 2673.291,
            ypr_deg: [0.297, -0.204, 90.496],
            t_m: [0.0; 3],
            terms: CalibTerms::V6 {
                d: [
                    0.28032991,
                    0.89045412,
                    2.04927581,
                    -8.05179779,
                    0.0,
                    0.00120207,
                    -0.00259482,
                    0.02324713,
                    0.00533926,
                    -0.01560201,
                    0.00019351,
                    -0.04580529,
                    0.00197182,
                ],
            },
        },
        LensCalib {
            xi: 1.999997,
            fx: 4284.397,
            fy: 4284.764,
            cx: 8045.093 - src,
            cy: 2703.405,
            ypr_deg: [-0.246, 0.353, 89.297],
            t_m: [-0.004463, 0.000014, -0.031996],
            terms: CalibTerms::V6 {
                d: [
                    0.27665339,
                    0.98522968,
                    1.83605261,
                    -7.99374491,
                    0.0,
                    0.00021051,
                    -0.00147632,
                    0.01940419,
                    0.00331844,
                    -0.01330669,
                    0.00074517,
                    -0.02859293,
                    0.00888741,
                ],
            },
        },
    ];
    let raw = RawStrings {
        v1: None,
        v2: None,
        v3: Some(
            "2_2.000003_4284.617_4284.283_2704.806_2673.296_0.302_-0.197_90.503_0.000000_\
             0.000000_0.000000_0.18632047_2.04984362_-3.24446911_-0.00143571_-0.00339245_\
             10752_5376_113_1.999996_4291.034_4291.027_8045.104_2703.397_-0.253_0.348_\
             89.302_-0.004457_0.000019_-0.032004_0.18940831_2.07073074_-3.24103338_\
             0.00013836_-0.00299869_10752_5376_113_197632"
                .into(),
        ),
        v6: Some(
            "2_2.000002_4277.523_4277.266_2704.812_2673.291_0.297_-0.204_90.496_0.000000_\
             0.000000_0.000000_0.28032991_0.89045412_2.04927581_-8.05179779_0.00000000_\
             0.00120207_-0.00259482_0.02324713_0.00533926_-0.01560201_0.00019351_\
             -0.04580529_0.00197182_10752_5376_113_1.999997_4284.397_4284.764_8045.093_\
             2703.405_-0.246_0.353_89.297_-0.004463_0.000014_-0.031996_0.27665339_\
             0.98522968_1.83605261_-7.99374491_0.00000000_0.00021051_-0.00147632_\
             0.01940419_0.00331844_-0.01330669_0.00074517_-0.02859293_0.00888741_10752_\
             5376_113_394240"
                .into(),
        ),
    };
    let hash = raw.hash();
    let lens = |ypr_deg, centre_px, radius_scale, theta_max_deg| LensTune {
        ypr_deg,
        centre_px,
        radius_scale,
        xi_delta: 0.0,
        theta_max_deg,
    };
    Media {
        id: MediaId::NEW,
        path,
        fingerprint: Fingerprint {
            bytes: 2_000_000,
            head: "fedcba9876543210".into(),
        },
        video: MediaVideo {
            stream: 0,
            width: 3840,
            height: 3840,
            rate: spherecut_core::FrameRate::FPS_30,
            duration: spherecut_core::Time::from_secs(10),
        },
        source: Source::DualFisheye(Box::new(DualFisheye {
            camera: Camera {
                make: Some("Insta360".into()),
                model: Some("Insta360 X5".into()),
                firmware: Some("v1.0.31_build2".into()),
                serial: None,
            },
            tracks: [0, 1],
            front_track: 0,
            calibration: CalibSnapshot {
                canvas: [10752, 5376],
                window: [5312, 5312],
                window_offset: [0, 0],
                raw,
                hash,
                v3: Some(v3),
                v6: Some(v6),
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
            tune: Tune {
                lenses: [
                    lens([0.4, -0.3, 0.2], [1.5, -2.0], 1.002, 100.0),
                    lens([-0.3, 0.25, -0.1], [-1.0, 0.5], 0.998, 98.0),
                ],
                feather_deg: 4.0,
                q_per_m: 0.5,
            },
            gains: Gains::Fixed {
                rgb: [[1.0, 1.0, 1.0], [0.96, 1.0, 1.03]],
            },
            profile: Some(ProfileRef::of("indoor", b"{\"feather_deg\": 4.0}\n")),
        })),
        caps: Caps {
            nadir: Some(Box::new(Cap {
                mode: CapMode::Fill { ring_deg: 3.0 },
                cap_deg: 20.0,
                edge_deg: 2.0,
                rotation_deg: 0.0,
            })),
            zenith: None,
        },
        stabilize: Stabilize::default(),
    }
}

/// `text` without its `saved_by` line, which names the build.
fn without_saved_by(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("\"saved_by\""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The schema 1 file M2 checked in loads, unchanged, as the project it
/// was saved from, its media equirect with no caps (M3 plan 11.2). It is
/// frozen (F063): no switch rewrites it, and a change to the format is a
/// new schema with its own fixture, not an edit of this one.
///
/// Control: the same text with one media number changed doesn't load as
/// that project.
#[test]
fn the_checked_in_schema_1_file_loads_unchanged() {
    let path = data_dir().join("schema1.spherecut");
    let loaded = file::load(&path).unwrap();
    assert_eq!(loaded, rich());
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert_eq!(file::from_json(&on_disk, &data_dir()).unwrap(), rich());
    let changed = on_disk.replacen("\"bytes\": 1000000", "\"bytes\": 1000001", 1);
    assert_ne!(changed, on_disk);
    must_fail(
        "the file with its media's size changed loads as the project",
        file::from_json(&changed, &data_dir()).is_ok_and(|p| p == rich()),
    );
    // Media paths are written relative to the file's folder.
    assert!(
        on_disk.contains("\"path\": \"../clips/VID_1.mp4\""),
        "{on_disk}"
    );
    assert!(on_disk.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 1,\n"));
    assert!(on_disk.ends_with("}\n"));
}

/// The schema 6 fixture, `schema6.spherecut` (M5.9, D130: a sequence's
/// own markers and saved In and Out; M5.1's tracks with a name, a mute
/// and a lock, audio tracks and linked clips, D120; M4.7's `stabilize`
/// block, M3 plan 11.2's source and F021's translation convention before
/// them), holds two sequence markers and a saved range beside three
/// tracks, a linked pair and a dual-fisheye source at Lock, and loads and
/// saves the same; it alone may be blessed, through F055's
/// `testkit::bless` (F063). `schema2.spherecut` to `schema5.spherecut`
/// are frozen as `schema1.spherecut` is: no switch rewrites them
/// ([`a_schema_2_file_migrates_to_schema_3`] to
/// [`a_schema_5_file_migrates_to_schema_6`] read them). Marked schema 7
/// the fixture is refused as newer.
///
/// Controls: neither the schema 1 file's text nor the schema 2 to 5
/// file's is what a save of its own project writes ([`rich`]'s,
/// [`with_camera`]'s at Off, [`with_camera_locked`]'s and
/// [`with_timeline`]'s).
#[test]
fn the_checked_in_schema_6_file_loads_and_saves_the_same() {
    let path = data_dir().join("schema6.spherecut");
    let text = file::to_json(&with_marks(), &data_dir()).unwrap();
    // `testkit::bless`'s one rule (F055): unset, empty and "0" are off.
    if bless::on(bless::BLESS_PROJECT) {
        std::fs::write(&path, &text).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        without_saved_by(&text),
        without_saved_by(&on_disk),
        "schema6.spherecut isn't what a save writes: a change within schema 6 rewrites it \
         (SPHERECUT_BLESS_PROJECT=1), a new schema gets its own fixture"
    );
    let loaded = file::load(&path).unwrap();
    assert_eq!(loaded, with_marks());
    // A save of what it loads writes it again.
    let again = file::to_json(&loaded, &data_dir()).unwrap();
    assert_eq!(without_saved_by(&again), without_saved_by(&on_disk));
    for key in [
        "\"schema\": 6,",
        "\"name\": \"the turn\"",
        "\"range\": {",
        "\"name\": \"A\"",
        "\"name\": \"B\"",
        "\"name\": \"Sound\"",
        "\"kind\": \"audio\"",
        "\"muted\": true",
        "\"locked\": true",
        "\"link\": ",
        "\"stabilize\": {",
        "\"mode\": \"lock\"",
        "\"mode\": \"off\"",
        "\"kind\": \"dual_fisheye\"",
        "\"q_per_m\": 0.5",
        "\"window_offset\"",
        "\"tz\": \"as_stored\"",
        "\"path\": \"../clips/VID_2.insv\"",
    ] {
        assert!(on_disk.contains(key), "{key}");
    }
    let value: serde_json::Value = serde_json::from_str(&on_disk).unwrap();
    assert_eq!(
        value["project"]["media"][1]["source"]["geometry"]["extrinsics"],
        serde_json::json!({"stored": {
            "axes": ["y", "x", "z"],
            "order": ["yaw", "pitch", "roll"],
            "signs": [1, 1, 1],
            "roll_offset": -90
        }}),
        "11.1's extrinsics"
    );
    // The linked pair names each other.
    let sequence = &value["project"]["sequences"][0];
    let tracks = &sequence["tracks"];
    let (picture, sound) = (&tracks[1]["clips"][0], &tracks[2]["clips"][0]);
    assert_eq!(picture["link"], sound["id"]);
    assert_eq!(sound["link"], picture["id"]);
    // The sequence's markers, in time order, and its range.
    assert_eq!(sequence["markers"].as_array().unwrap().len(), 2);
    assert_eq!(sequence["markers"][0]["name"], "the turn");
    assert_eq!(sequence["range"]["start"]["exact"], "1");
    assert_eq!(sequence["range"]["end"]["exact"], "5/2");
    let seven = on_disk.replacen("\"schema\": 6,", "\"schema\": 7,", 1);
    assert!(matches!(
        file::from_json(&seven, &data_dir()),
        Err(FileError::NewerSchema { found: 7 })
    ));

    // Each frozen file against a save of its own project, so that its
    // control differs from the save by the schema number and the blocks
    // its schema lacks alone (a frozen file re-blessed to a schema 6 save
    // would fail it).
    let saved = file::to_json(&rich(), &data_dir()).unwrap();
    let camera_off = file::to_json(&with_camera(), &data_dir()).unwrap();
    let camera_locked = file::to_json(&with_camera_locked(), &data_dir()).unwrap();
    let timeline = file::to_json(&with_timeline(), &data_dir()).unwrap();
    for (frozen, of) in [
        ("schema1.spherecut", &saved),
        ("schema2.spherecut", &camera_off),
        ("schema3.spherecut", &camera_off),
        ("schema4.spherecut", &camera_locked),
        ("schema5.spherecut", &timeline),
    ] {
        let frozen_text = std::fs::read_to_string(data_dir().join(frozen)).unwrap();
        must_fail(
            &format!("{frozen} taken for what a save writes"),
            without_saved_by(&frozen_text) == without_saved_by(of),
        );
    }
}

/// Schema 5's migration (M5.9, D130): `schema5.spherecut`, frozen as M5.8
/// blessed it, loads as the project it was saved from ([`with_timeline`]:
/// no sequence markers, no saved range) and saves as schema 6, whose
/// sequence keys are written only when set, so the save is the schema 5
/// text with its schema number moved on. A file marked schema 5 whose
/// sequence holds `markers` or `range` is refused as edited or
/// mislabelled, in words that say to mark it schema 6. An older build
/// (schema 5's, M5.8) refused a schema 5 file holding the key as
/// malformed ("unknown field `markers`"), with no word of a newer
/// Spherecut, which is why the keys took a new schema (D130).
///
/// Controls: the schema 5 file marked with a schema no arm reads (0) is
/// refused, so the `5` in `file.rs`'s arm is what reads it; and each file
/// refused for a key, marked schema 6, loads.
#[test]
fn a_schema_5_file_migrates_to_schema_6() {
    let (five, value) = fixture("schema5.spherecut");
    assert!(five.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 5,\n"));
    let loaded = file::from_json(&five, &data_dir()).unwrap();
    assert_eq!(loaded, with_timeline());
    assert!(loaded.the_sequence().markers.is_empty());
    assert!(loaded.the_sequence().range.is_empty());
    // The review's first finding: schema 5 heard a linked picture through
    // its audio clip alone, so its own sound loads off, and what is heard
    // is the same.
    let own_sound = |p: &Project| -> Vec<(u64, bool)> {
        p.the_sequence()
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video)
            .flat_map(|t| &t.clips)
            .map(|c| (c.id.0, c.audio.is_on()))
            .collect()
    };
    let linked_picture = loaded.the_sequence().tracks[1].clips[0].id.0;
    assert!(loaded.the_sequence().tracks[1].clips[0].link.is_some());
    assert_eq!(
        own_sound(&loaded),
        vec![(loaded.the_clip().id.0, true), (linked_picture, false)]
    );
    let heard = |p: &Project| -> Vec<u64> {
        spherecut_core::project::plan::heard(p.the_sequence())
            .map(|c| c.id.0)
            .collect()
    };
    assert!(!heard(&loaded).contains(&linked_picture));
    let saved = file::to_json(&loaded, &data_dir()).unwrap();
    assert!(saved.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 6,\n"));
    // Saved, the file is schema 5's with the number moved on and the
    // linked picture's sound written off.
    let mut saved_value: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let picture = &mut saved_value["project"]["sequences"][0]["tracks"][1]["clips"][0];
    assert_eq!(picture["audio"], serde_json::json!({"enabled": false}));
    picture.as_object_mut().unwrap().remove("audio");
    assert_eq!(
        without_saved_by(&text_of(&saved_value)),
        without_saved_by(&text_of(&marked(&value, 6))),
        "a schema 5 project saves as its file with the number moved on"
    );
    assert_eq!(file::from_json(&saved, &data_dir()).unwrap(), loaded);

    // Each schema 6 key in a file that says it is older.
    let keyed = |key: &str, v: serde_json::Value| {
        let mut out = value.clone();
        out["project"]["next_id"] = 100.into();
        out["project"]["sequences"][0][key] = v;
        out
    };
    let time = |exact: &str, seconds: f64| serde_json::json!({"exact": exact, "seconds": seconds});
    let cases = [
        (
            "markers",
            keyed(
                "markers",
                serde_json::json!([{"id": 90, "at": time("1", 1.0), "name": "x"}]),
            ),
        ),
        (
            "range",
            keyed("range", serde_json::json!({"start": time("1", 1.0)})),
        ),
    ];
    for (key, v) in &cases {
        let e = file::from_json(&text_of(v), &data_dir()).unwrap_err();
        let words = e.to_string();
        for w in [
            &format!("a sequence holds \"{key}\""),
            "a schema 5 file never wrote",
            "mark it schema 6",
        ] {
            assert!(words.contains(w), "{key}: {words}");
        }
    }
    // A clip's "audio" (finding 1), on the first clip.
    let mut sounded = value.clone();
    sounded["project"]["sequences"][0]["tracks"][0]["clips"][0]["audio"] =
        serde_json::json!({"enabled": false});
    let words = file::from_json(&text_of(&sounded), &data_dir())
        .unwrap_err()
        .to_string();
    for w in [
        "a clip holds \"audio\"",
        "a schema 5 file never wrote",
        "mark it schema 6",
    ] {
        assert!(words.contains(w), "{words}");
    }

    // Controls.
    let no_arm = must_fail(
        "schema5.spherecut marked with a schema no arm reads, loaded",
        file::from_json(&text_of(&marked(&value, 0)), &data_dir()),
    );
    assert!(
        matches!(&no_arm, FileError::NotProject(w) if w.contains("not a schema number")),
        "{no_arm}"
    );
    for (key, v) in &cases {
        let p = file::from_json(&text_of(&marked(v, 6)), &data_dir())
            .unwrap_or_else(|e| panic!("{key}, marked schema 6: {e}"));
        assert!(
            !p.the_sequence().markers.is_empty() || !p.the_sequence().range.is_empty(),
            "{key}"
        );
    }
    let p = file::from_json(&text_of(&marked(&sounded, 6)), &data_dir()).unwrap();
    assert!(!p.the_clip().audio.is_on());
    // The schema 5 file read as schema 6, without the migration: the
    // linked picture's sound on, heard twice with its audio clip.
    let unmigrated = file::from_json(&text_of(&marked(&value, 6)), &data_dir()).unwrap();
    must_fail(
        "schema 5's linked picture read without the migration, unheard",
        !heard(&unmigrated).contains(&linked_picture),
    );
}

/// A history written beside a schema 5 file migrates with it (the M5.9
/// review's first finding): a lift of schema 5's linked picture, undone
/// after the file is opened by this build, brings the picture back with
/// its own sound off, as the file's own clips load, so the undo doesn't
/// make it heard twice. Through the project's folder, as the window and
/// agents open it. Control: the history as written, read alone, holds
/// the picture with its sound on.
#[test]
fn a_schema_5_history_migrates_with_its_file() {
    let dir = TempDir::new("history-5");
    let folder = ProjectFolder::open(&dir.0).unwrap();
    let name = std::ffi::OsStr::new("five.spherecut");
    let mut project = with_timeline();
    let picture = project.the_sequence().tracks[1].clips[0].id;
    let b = project.the_sequence().tracks[1].id;
    project
        .apply(&[Edit::SetTrack {
            track: b,
            name: None,
            muted: None,
            locked: Some(false),
        }])
        .unwrap();
    let mut history = History::new();
    history
        .record(
            &mut project,
            "Lift",
            Origin::User,
            &[Edit::RemoveClip { clip: picture }],
        )
        .unwrap();
    folder.create(name, &project, &history).unwrap();

    // As schema 5 wrote them: no "audio" anywhere, the file marked 5,
    // the history naming the file's new bytes.
    fn strip(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(m) => {
                // A clip's own sound, not the export's "audio" choice.
                if m.get("audio").is_some_and(|a| a.get("enabled").is_some()) {
                    m.remove("audio");
                }
                m.values_mut().for_each(strip);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let path = dir.0.join(name);
    let mut file_value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    strip(&mut file_value);
    file_value["schema"] = 5.into();
    let text = text_of(&file_value);
    std::fs::write(&path, &text).unwrap();
    let side = dir
        .0
        .join(spherecut_core::project::folder::side(name, "history"));
    let mut side_value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&side).unwrap()).unwrap();
    strip(&mut side_value);
    side_value["project_hash"] = format!("{:016x}", file::fnv1a64(text.as_bytes())).into();
    std::fs::write(&side, text_of(&side_value)).unwrap();

    let loaded = folder.load(name).unwrap();
    let Kept::Kept(mut history) = loaded.history else {
        panic!("{:?}", loaded.history);
    };
    let mut project = loaded.project;
    assert!(project.clip(picture).is_none());
    history.undo(&mut project).unwrap();
    let back = project.clip(picture).unwrap();
    assert!(back.link.is_some());
    assert!(!back.audio.is_on(), "the lifted picture came back heard");

    let written: History = serde_json::from_value(side_value["history"].clone()).unwrap();
    let as_written = written.undo_step().unwrap().inverse.iter().any(
        |e| matches!(e, Edit::AddClip { clip, .. } if clip.id == picture && !clip.audio.is_on()),
    );
    must_fail(
        "the history as schema 5 wrote it, its picture unheard",
        as_written,
    );
}

/// Every schema has its checked-in file, and each opens, through the
/// project's folder as the window and the agents open it and through
/// `file::load`, to the project it was saved from (M5.8's gap fill):
/// schema 1 to [`rich`], 2 and 3 to [`with_camera`] (the media at Off),
/// 4 to [`with_camera_locked`], 5 to [`with_timeline`] and 6 to
/// [`with_marks`], with no
/// history beside it. The list runs to the newest schema and no file is
/// there past it, so a schema added without a fixture fails here.
/// M5.8's `set_media_path` moved no schema (D129).
///
/// Control: schema 3's file isn't schema 4's project.
#[test]
fn every_schema_has_a_file_that_opens_to_its_project() {
    let expected = [
        (1, rich()),
        (2, with_camera()),
        (3, with_camera()),
        (4, with_camera_locked()),
        (5, with_timeline()),
        (6, with_marks()),
    ];
    assert_eq!(
        expected.len() as u64,
        file::SCHEMA,
        "a fixture for each schema"
    );
    let folder = ProjectFolder::open(&data_dir()).unwrap();
    let load = |n: u64| {
        folder
            .load(std::ffi::OsStr::new(&format!("schema{n}.spherecut")))
            .unwrap()
    };
    for (n, want) in &expected {
        let loaded = load(*n);
        assert_eq!(&loaded.project, want, "schema{n}.spherecut");
        assert!(
            matches!(loaded.history, Kept::Missing),
            "schema{n}.spherecut: {:?}",
            loaded.history
        );
        let path = data_dir().join(format!("schema{n}.spherecut"));
        assert_eq!(&file::load(&path).unwrap(), want, "schema{n}.spherecut");
    }
    assert!(
        !data_dir()
            .join(format!("schema{}.spherecut", file::SCHEMA + 1))
            .exists()
    );
    must_fail(
        "schema3.spherecut taken for schema 4's project",
        load(3).project == with_camera_locked(),
    );
}

/// Schema 4's migration (M5.1, D120): `schema4.spherecut`, frozen as M4.7
/// blessed it, loads as the project it was saved from
/// ([`with_camera_locked`]: one video track of one clip) and saves as
/// the newest schema, whose timeline keys (schema 5's) and sequence keys
/// (schema 6's) are written only when set, so the save is the schema 4
/// text with its schema number moved on. A file marked
/// schema 4 that holds a schema 5 key (a track's name, mute or
/// lock, an audio track or a clip's link) is refused as edited or
/// mislabelled, in words that say to mark it the newest schema.
///
/// Controls: the schema 4 file marked with a schema no arm reads (0) is
/// refused, so the `4` in `file.rs`'s arm is what reads it; and each file
/// refused for a key, marked schema 5, loads.
#[test]
fn a_schema_4_file_migrates_to_schema_5() {
    let (four, value) = fixture("schema4.spherecut");
    assert!(four.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 4,\n"));
    let loaded = file::from_json(&four, &data_dir()).unwrap();
    assert_eq!(loaded, with_camera_locked());
    assert_eq!(loaded.the_sequence().tracks.len(), 1);
    let saved = file::to_json(&loaded, &data_dir()).unwrap();
    assert!(saved.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 6,\n"));
    assert_eq!(
        without_saved_by(&saved),
        without_saved_by(&four.replacen("\"schema\": 4,", "\"schema\": 6,", 1)),
        "a schema 4 project saves as its file with the number moved on"
    );
    assert_eq!(file::from_json(&saved, &data_dir()).unwrap(), loaded);

    // Each schema 5 key in a file that says it is older.
    let keyed = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut v = value.clone();
        // Room for the new track's id and the link's partner.
        v["project"]["next_id"] = 100.into();
        edit(&mut v["project"]["sequences"][0]["tracks"]);
        v
    };
    let cases: [(&str, serde_json::Value); 5] = [
        ("a \"name\"", keyed(&|t| t[0]["name"] = "A".into())),
        ("a \"muted\"", keyed(&|t| t[0]["muted"] = true.into())),
        ("a \"locked\"", keyed(&|t| t[0]["locked"] = true.into())),
        (
            "the kind \"audio\"",
            keyed(&|t| {
                let tracks = t.as_array_mut().unwrap();
                tracks.push(serde_json::json!({"id": 90, "kind": "audio", "clips": []}));
            }),
        ),
        (
            "a \"link\"",
            keyed(&|t| t[0]["clips"][0]["link"] = 91.into()),
        ),
    ];
    for (what, v) in &cases {
        let e = file::from_json(&text_of(v), &data_dir()).unwrap_err();
        let words = e.to_string();
        for w in [*what, "a schema 4 file never wrote", "mark it schema 6"] {
            assert!(words.contains(w), "{what}: {words}");
        }
    }

    // Controls.
    let no_arm = must_fail(
        "schema4.spherecut marked with a schema no arm reads, loaded",
        file::from_json(&text_of(&marked(&value, 0)), &data_dir()),
    );
    assert!(
        matches!(&no_arm, FileError::NotProject(w) if w.contains("not a schema number")),
        "{no_arm}"
    );
    // Marked schema 5 each loads, but for the link to clip 91, which no
    // clip is: that one is refused for the missing partner instead.
    for (what, v) in &cases[..4] {
        file::from_json(&text_of(&marked(v, 5)), &data_dir())
            .unwrap_or_else(|e| panic!("{what}, marked schema 5: {e}"));
    }
    let e = file::from_json(&text_of(&marked(&cases[4].1, 5)), &data_dir()).unwrap_err();
    assert!(!e.to_string().contains("never wrote"), "{e}");
}

/// F021's migration: schema 3 reads lens 1's centre from the stored
/// translation by a convention of two readings, where schema 2 had a
/// sign. `schema2.spherecut`, byte for byte as M3.9 left it, loads with
/// its `"tz": "as_stored"` as the as-stored reading, the one meaning the
/// two schemas share, and saves as the schema 3 fixture does (as the
/// newest schema, its media at Off: what a save of `schema3.spherecut`
/// writes). A schema
/// 2 file whose `"tz"` is `"negated"` under stored extrinsics is refused
/// by its media's id and path: no reading of schema 3 is the stored
/// vector with its sign flipped, no table row ever wrote it, and reading
/// it as either would render the pair otherwise than it was saved. Under
/// fitted extrinsics schema 2 never read `"tz"`, the measured
/// translation being lens 1's centre as it stands, so there `"negated"`
/// loads as `"as_stored"`, which is what it rendered, and saves so (the
/// M3.6 review's R16). A file marked schema 2 that holds schema 3's
/// `"camera_centre"` is refused as edited, and a schema 3 file's
/// `"negated"` as malformed.
///
/// Controls: `schema1.spherecut`, which loads, doesn't save as the
/// schema 3 fixture ([`saves_as`]); the stored extrinsics' `"negated"`
/// doesn't save as their `"as_stored"` does, nor a fitted file whose
/// translation is flipped as the fitted file does, so the fitted case's
/// check would catch a migration of every `"negated"` and one that read
/// the sign onto the measured translation; and the file marked schema 2
/// that holds `"camera_centre"`, refused too and naming the same media,
/// isn't refused as the negated t is ([`refused_as_negated`]).
#[test]
fn a_schema_2_file_migrates_to_schema_3() {
    let two = std::fs::read_to_string(data_dir().join("schema2.spherecut")).unwrap();
    assert!(two.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 2,\n"));
    assert_eq!(two.matches("\"tz\": \"as_stored\"").count(), 1);
    let loaded = file::from_json(&two, &data_dir()).unwrap();
    assert_eq!(loaded, with_camera());
    assert_eq!(
        file::load(&data_dir().join("schema2.spherecut")).unwrap(),
        loaded
    );
    let Source::DualFisheye(camera) = &loaded.media()[1].source else {
        panic!("{:?}", loaded.media()[1].source);
    };
    assert_eq!(
        camera.geometry.tz,
        TranslationConv::AsStored,
        "the as-stored reading"
    );
    assert_eq!(
        serde_json::to_value(camera.geometry.tz).unwrap(),
        "as_stored"
    );

    let three = std::fs::read_to_string(data_dir().join("schema3.spherecut")).unwrap();
    // What a save of the schema 3 fixture writes now.
    let three_saved =
        file::to_json(&file::from_json(&three, &data_dir()).unwrap(), &data_dir()).unwrap();
    let saved = file::to_json(&loaded, &data_dir()).unwrap();
    assert!(saved.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 6,\n"));
    saves_as(&two, &three_saved).unwrap();
    let one = std::fs::read_to_string(data_dir().join("schema1.spherecut")).unwrap();
    must_fail(
        "schema1.spherecut, saved as the schema 3 fixture",
        saves_as(&one, &three_saved),
    );

    // The negated t: refused, naming the media.
    let negated = two.replacen("\"tz\": \"as_stored\"", "\"tz\": \"negated\"", 1);
    assert_ne!(negated, two);
    refused_as_negated(&negated).unwrap();
    must_fail(
        "the stored extrinsics' negated t, saved as their as-stored reading",
        saves_as(&negated, &three_saved),
    );

    // Under fitted extrinsics "tz" was never read: "negated" loads as
    // "as_stored", and saves so.
    let t = [0.0012, -0.0021, -0.0315];
    let fitted_as_stored = fitted(&two, "as_stored", t);
    let fitted_negated = fitted(&two, "negated", t);
    assert_ne!(fitted_as_stored, fitted_negated);
    let as_fitted = file::from_json(&fitted_as_stored, &data_dir()).unwrap();
    assert_ne!(as_fitted, loaded, "the fitted file is a project of its own");
    let fitted_saved = file::to_json(&as_fitted, &data_dir()).unwrap();
    assert_eq!(fitted_saved.matches("\"tz\": \"as_stored\"").count(), 1);
    assert_eq!(
        file::from_json(&fitted_negated, &data_dir()).map_err(|e| e.to_string()),
        Ok(as_fitted),
    );
    saves_as(&fitted_negated, &fitted_saved).unwrap();
    must_fail(
        "the fitted file with its translation flipped, saved as the fitted file",
        saves_as(&fitted(&two, "as_stored", t.map(|x| -x)), &fitted_saved),
    );

    // Schema 3's word in a file marked schema 2: edited or mislabelled,
    // and refused in words of its own.
    let centre = two.replacen("\"tz\": \"as_stored\"", "\"tz\": \"camera_centre\"", 1);
    match file::from_json(&centre, &data_dir()) {
        Err(FileError::Invalid(p)) => {
            for part in ["media 16", "\"camera_centre\"", "schema 2"] {
                assert!(p.message.contains(part), "{part}: {}", p.message);
            }
        }
        other => panic!("{other:?}"),
    }
    must_fail(
        "the schema 2 file holding schema 3's camera_centre, refused as the negated t",
        refused_as_negated(&centre),
    );
    // Marked schema 3, each word is its own: the camera-centre reading
    // loads, and the negated t is no value of the type.
    let centre_3 = three.replacen("\"tz\": \"as_stored\"", "\"tz\": \"camera_centre\"", 1);
    assert_ne!(centre_3, three);
    let moved = file::from_json(&centre_3, &data_dir()).unwrap();
    assert_ne!(moved, loaded);
    let negated_3 = three.replacen("\"tz\": \"as_stored\"", "\"tz\": \"negated\"", 1);
    let e = file::from_json(&negated_3, &data_dir()).unwrap_err();
    assert!(matches!(e, FileError::Malformed(_)), "{e}");
    assert!(e.to_string().contains("unknown variant `negated`"), "{e}");
}

/// The schema 2 file `text` with its camera media's extrinsics fitted, a
/// measured half turn about Y and lens 1's centre at `translation_m`,
/// and its `"tz"` the word `tz`.
fn fitted(text: &str, tz: &str, translation_m: [f64; 3]) -> String {
    let mut v: serde_json::Value = serde_json::from_str(text).unwrap();
    let geometry = &mut v["project"]["media"][1]["source"]["geometry"];
    assert!(geometry["extrinsics"]["stored"].is_object(), "{geometry}");
    geometry["extrinsics"] = serde_json::json!({"fitted": {
        "relative": [0.0, 1.0, 0.0, 0.0],
        "translation_m": translation_m,
    }});
    geometry["tz"] = tz.into();
    serde_json::to_string_pretty(&v).unwrap()
}

/// Whether `text` loads and saves as `fixture`'s text, but for the
/// version that saved it.
fn saves_as(text: &str, fixture: &str) -> Result<(), String> {
    let loaded = file::from_json(text, &data_dir()).map_err(|e| e.to_string())?;
    let saved = file::to_json(&loaded, &data_dir()).map_err(|e| e.to_string())?;
    match without_saved_by(&saved) == without_saved_by(fixture) {
        true => Ok(()),
        false => Err(format!("it saves as {saved}")),
    }
}

/// Whether `text` is refused as a schema 2 file whose `"tz"` is
/// `"negated"`: invalid, naming media 16 by its id and path, the field
/// and its word.
fn refused_as_negated(text: &str) -> Result<(), String> {
    match file::from_json(text, &data_dir()) {
        Err(FileError::Invalid(p)) => {
            if p.code != Code::Invalid {
                return Err(format!("{:?}: {}", p.code, p.message));
            }
            let parts = ["media 16", "../clips/VID_2.insv", "\"tz\"", "\"negated\""];
            match parts.iter().find(|part| !p.message.contains(**part)) {
                Some(part) => Err(format!("the refusal doesn't name {part}: {}", p.message)),
                None => Ok(()),
            }
        }
        Err(other) => Err(format!("refused otherwise: {other}")),
        Ok(_) => Err("it loads".into()),
    }
}

/// The schema 3 fixture's text and value: frozen, and the newest schema whose
/// media have `source` and `caps` but no `stabilize`.
fn schema3_fixture() -> (String, serde_json::Value) {
    let on_disk = std::fs::read_to_string(data_dir().join("schema3.spherecut")).unwrap();
    let value = serde_json::from_str(&on_disk).unwrap();
    (on_disk, value)
}

/// `v` marked schema 1, with every media's `source` and `caps` taken out,
/// as schema 1 wrote it.
fn as_schema_1(v: &serde_json::Value) -> serde_json::Value {
    let mut v = v.clone();
    v["schema"] = 1.into();
    for m in v["project"]["media"].as_array_mut().unwrap() {
        let m = m.as_object_mut().unwrap();
        m.remove("source").unwrap();
        m.remove("caps").unwrap();
    }
    v
}

/// The fixture's media paths, by index.
const FIXTURE_PATHS: [(usize, &str); 2] = [(0, "../clips/VID_1.mp4"), (1, "../clips/VID_2.insv")];

/// Whether loading `v` is refused as invalid, naming `path` and `key`.
fn refused_naming(v: &serde_json::Value, path: &str, key: &str) -> Result<(), String> {
    let text = serde_json::to_string_pretty(v).unwrap();
    match file::from_json(&text, &data_dir()) {
        Err(FileError::Invalid(p))
            if p.code == Code::Invalid
                && p.message.contains(path)
                && p.message.contains(&format!("\"{key}\"")) =>
        {
            Ok(())
        }
        other => Err(format!("{other:?}")),
    }
}

/// A media of a schema 2 or schema 3 file without a `source`, or `caps`
/// (N1), or with either null, is refused, naming its path and the key, so
/// a damaged file never defaults to equirect or to no caps silently
/// (11.2), and a save after never drops the caps it lost.
///
/// Controls: the whole fixture isn't refused, and the same text as schema
/// 1, which wrote neither key, loads, its media equirect with no caps.
#[test]
fn a_media_without_source_or_caps_is_refused_by_path() {
    let (on_disk, fixture) = schema3_fixture();
    let two: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(data_dir().join("schema2.spherecut")).unwrap(),
    )
    .unwrap();
    for (i, path) in FIXTURE_PATHS {
        for key in ["source", "caps"] {
            for (null, of) in [
                (false, &fixture),
                (true, &fixture),
                (false, &two),
                (true, &two),
            ] {
                let mut v = of.clone();
                let m = v["project"]["media"][i].as_object_mut().unwrap();
                if null {
                    m.insert(key.into(), serde_json::Value::Null);
                } else {
                    m.remove(key).unwrap();
                }
                let refused = refused_naming(&v, path, key);
                assert!(
                    refused.is_ok(),
                    "media {i}'s {key}, null {null}: {refused:?}"
                );
            }
        }
        must_fail(
            "the whole fixture refused for a key",
            refused_naming(&fixture, path, "caps"),
        );
    }
    let loaded = file::from_json(
        &serde_json::to_string_pretty(&as_schema_1(&fixture)).unwrap(),
        &data_dir(),
    )
    .unwrap();
    for m in loaded.media() {
        assert_eq!(m.source, Source::Equirect {});
        assert_eq!(m.caps, Caps::default());
    }
    file::from_json(&on_disk, &data_dir()).unwrap();
}

/// N3: a file marked schema 1 whose media carries schema 2's `source` or
/// `caps` is refused, naming the media's path and the key, rather than
/// read by a later schema's rules: schema 1 never wrote either, and a
/// schema 1 build refused both as unknown. Control: the same file without
/// them isn't refused.
#[test]
fn a_schema_1_file_with_schema_2_keys_is_refused() {
    let (_, fixture) = schema3_fixture();
    let one = as_schema_1(&fixture);
    for (i, path) in FIXTURE_PATHS {
        for key in ["source", "caps"] {
            let mut v = one.clone();
            v["project"]["media"][i][key] = fixture["project"]["media"][i][key].clone();
            let refused = refused_naming(&v, path, key);
            assert!(refused.is_ok(), "media {i}'s {key}: {refused:?}");
        }
        must_fail(
            "schema 1 without schema 2's keys refused",
            refused_naming(&one, path, "source"),
        );
    }
}

/// `deny_unknown_fields` still refuses a misspelt key in a source's
/// `tune` (11.5), with a message that names the key and gives a line and
/// column. serde reads a source whole to find its `kind` before its
/// fields, so an error inside one is placed at the source's closing
/// brace, not on the key's own line: the test checks that a position is
/// given, not which.
#[test]
fn a_misspelt_key_in_tune_is_refused() {
    let on_disk = std::fs::read_to_string(data_dir().join("schema3.spherecut")).unwrap();
    for (right, wrong) in [
        ("\"feather_deg\":", "\"feather_degs\":"),
        ("\"rgb\":", "\"rgbs\":"),
        ("\"cap_deg\":", "\"cap_degs\":"),
    ] {
        assert_eq!(on_disk.matches(right).count(), 1, "{right}");
        let text = on_disk.replacen(right, wrong, 1);
        let e = file::from_json(&text, &data_dir()).unwrap_err();
        let FileError::Malformed(json) = &e else {
            panic!("{wrong}: {e}");
        };
        let key = wrong.trim_end_matches(':');
        assert!(
            e.to_string()
                .contains(&format!("unknown field `{}`", key.trim_matches('"'))),
            "{e}"
        );
        assert!(json.line() > 0 && json.column() > 0, "{e}");
        assert!(e.to_string().contains(" at line "), "{e}");
        assert_eq!(e.code(), "malformed");
    }
    // The right keys load.
    file::from_json(&on_disk, &data_dir()).unwrap();
}

/// A project file in a folder reached through a link with a `../` target
/// finds its media from the file's real folder, while media paths stay
/// lexical as D47 intends (F031; the CLI's half is cli's
/// `a_project_in_a_linked_folder_renders_its_media`).
///
/// Two layouts, each read through `file::load` and
/// `ProjectFolder::of_file`: `link` names `real/sub`, whose project
/// keeps its media in `real` as `../clip.mp4`; and `home/proj` names
/// `nas/proj`, whose `current.spherecut` is a link to
/// `../archive/v3.spherecut`, kept with its media in `nas/archive`.
///
/// Control: the base's rule, the link's own folder taken lexically, puts
/// the media beside the link's parent, where it isn't.
#[cfg(unix)]
#[test]
fn a_project_in_a_linked_folder_finds_media_by_its_real_folder() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new("linked-folder");
    // Where the system's temp folder is reached through a link, its
    // real path.
    let root = std::fs::canonicalize(&dir.0).unwrap();
    let root = root.as_path();
    std::fs::create_dir_all(root.join("real/sub")).unwrap();
    std::fs::create_dir_all(root.join("nas/proj")).unwrap();
    std::fs::create_dir_all(root.join("nas/archive")).unwrap();
    std::fs::create_dir_all(root.join("home")).unwrap();
    symlink("real/sub", root.join("link")).unwrap();
    symlink("../nas/proj", root.join("home/proj")).unwrap();
    symlink(
        "../archive/v3.spherecut",
        root.join("nas/proj/current.spherecut"),
    )
    .unwrap();
    let cases = [
        // (the path a user gives, where the project is, its media)
        (
            root.join("link/p.spherecut"),
            root.join("real/sub/p.spherecut"),
            root.join("real/clip.mp4"),
        ),
        (
            root.join("home/proj/current.spherecut"),
            root.join("nas/archive/v3.spherecut"),
            root.join("nas/archive/clip.mp4"),
        ),
    ];
    for (given, real, media) in &cases {
        std::fs::write(media, b"a clip").unwrap();
        let p = project_at(media.to_str().unwrap());
        file::save(&p, real).unwrap();
        let text = std::fs::read_to_string(real).unwrap();
        assert!(!text.contains(root.to_str().unwrap()), "relative: {text}");

        let loaded = file::load(given).unwrap();
        assert_eq!(&loaded.media()[0].path, media, "{}", given.display());
        assert!(loaded.media()[0].path.exists());
        let (folder, name) = ProjectFolder::of_file(given).unwrap();
        assert_eq!(folder.path(), real.parent().unwrap(), "{}", given.display());
        assert_eq!(name, real.file_name().unwrap());
        let loaded = folder.load(&name).unwrap().project;
        assert_eq!(&loaded.media()[0].path, media, "{}", given.display());

        // The base's rule: the file's folder lexically from the link.
        let lexical = file::lexical(&spherecut_core::fs::follow_links(given).unwrap());
        let rel = Path::new(
            text.split("\"path\": \"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap(),
        );
        let there = file::lexical(&lexical.parent().unwrap().join(rel));
        must_fail(
            &format!("{}'s media found lexically", given.display()),
            there.exists(),
        );
    }
}

/// A media path is stored as it is named nearest the project's folder as
/// the kernel finds it (R8 and its review): `base/alias` names
/// `base/real`, and the project is saved by `file::save`, and by
/// `ProjectFolder::of_file` with `create` and then `save`.
///
/// * The media named `base/alias/trip/clip.mp4` (lexically, as
///   `std::path::absolute` names a clip the GUI opens), the project saved
///   as `base/alias/trip/p.spherecut`: `clip.mp4`, not a path that climbs
///   to the root and back down through the link.
/// * The same media, the project saved by its real path,
///   `base/real/trip/q.spherecut`: `clip.mp4` too.
/// * A folder linked within the project's, `trip/footage` naming
///   `base/nas/trip` (footage on another disk): `footage/f.mp4`, the
///   link kept, so the project's folder moved with its link keeps its
///   media (D47).
///
/// Controls: the base's save, the lexical media path made relative to
/// the folder's real path (`to_json`, which names nothing), climbs out
/// for the first; the R8 fix's first rule, each media's whole folder
/// named physically, climbs out through the link for the third.
#[cfg(unix)]
#[test]
fn a_media_named_through_a_linked_ancestor_is_stored_from_the_real_folder() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new("linked-ancestor");
    // Where the system's temp folder is reached through a link, its
    // real path, so that the links made here are the only ones.
    let base = std::fs::canonicalize(&dir.0).unwrap();
    std::fs::create_dir_all(base.join("real/trip")).unwrap();
    std::fs::create_dir_all(base.join("nas/trip")).unwrap();
    symlink("real", base.join("alias")).unwrap();
    symlink(base.join("nas/trip"), base.join("real/trip/footage")).unwrap();
    let media = base.join("alias/trip/clip.mp4");
    std::fs::write(&media, b"a clip").unwrap();
    std::fs::write(base.join("nas/trip/f.mp4"), b"footage").unwrap();
    let stored = |text: &str| -> PathBuf {
        let v: serde_json::Value = serde_json::from_str(text).unwrap();
        PathBuf::from(v["project"]["media"][0]["path"].as_str().unwrap())
    };
    // What each save stores for `p` saved as `given`, which is the file
    // `real`: `file::save`, then `of_file`'s `create` and `save`. Each
    // loads its media back from the real folder.
    let each = |p: &Project, given: &Path, real: &Path, back: &Path| -> [PathBuf; 3] {
        file::save(p, given).unwrap();
        let by_save = stored(&std::fs::read_to_string(real).unwrap());
        assert_eq!(file::load(given).unwrap().media()[0].path, back);
        std::fs::remove_file(real).unwrap();
        let (folder, name) = ProjectFolder::of_file(given).unwrap();
        let saved = folder.create(&name, p, &History::new()).unwrap();
        let by_create = stored(&std::fs::read_to_string(real).unwrap());
        let mut q = p.clone();
        let s = sequence(&q);
        q.apply(&[Edit::Rename {
            id: s.0,
            name: "Again".into(),
        }])
        .unwrap();
        folder
            .save(&name, &q, &History::new(), Some(&saved.identity))
            .unwrap();
        let by_folder = stored(&std::fs::read_to_string(real).unwrap());
        assert_eq!(folder.load(&name).unwrap().project.media()[0].path, back);
        [by_save, by_create, by_folder]
    };
    let clip = PathBuf::from("clip.mp4");
    let p = project_at(media.to_str().unwrap());
    let real = base.join("real/trip/p.spherecut");
    let back = base.join("real/trip/clip.mp4");
    let by_alias = each(&p, &base.join("alias/trip/p.spherecut"), &real, &back);
    assert_eq!(by_alias, [clip.clone(), clip.clone(), clip.clone()]);
    let q = base.join("real/trip/q.spherecut");
    assert_eq!(each(&p, &q, &q, &back), [clip.clone(), clip.clone(), clip]);

    let footage = PathBuf::from("footage/f.mp4");
    let in_footage = base.join("real/trip/footage/f.mp4");
    for (named, name) in [
        ("alias/trip/footage/f.mp4", "f1.spherecut"),
        ("real/trip/footage/f.mp4", "f2.spherecut"),
    ] {
        let f = project_at(base.join(named).to_str().unwrap());
        let given = base.join("alias/trip").join(name);
        let real = base.join("real/trip").join(name);
        let by = each(&f, &given, &real, &in_footage);
        assert_eq!(
            by,
            [footage.clone(), footage.clone(), footage.clone()],
            "{named}"
        );
    }
    // The folder moved, its footage link with it: the media is there.
    std::fs::create_dir_all(base.join("archive/2026")).unwrap();
    std::fs::rename(base.join("real/trip"), base.join("archive/2026/trip")).unwrap();
    let moved = file::load(&base.join("archive/2026/trip/f1.spherecut")).unwrap();
    assert_eq!(
        moved.media()[0].path,
        base.join("archive/2026/trip/footage/f.mp4")
    );
    assert!(moved.media()[0].path.exists());

    // The base's save: the folder's real path, the media's lexical one.
    let base_save = file::to_json(&p, real.parent().unwrap()).unwrap();
    must_fail(
        "the lexical media path stored from the real folder",
        stored(&base_save) == Path::new("clip.mp4"),
    );
    assert!(
        stored(&base_save).starts_with(".."),
        "{}",
        stored(&base_save).display()
    );
    // The R8 fix's first rule: the footage's whole folder named
    // physically, which names the link's target.
    let whole = std::fs::canonicalize(base.join("nas/trip")).unwrap();
    let first_rule = file::relative(&whole.join("f.mp4"), &base.join("real/trip"));
    must_fail(
        "the media's whole folder named physically",
        first_rule == footage,
    );
    assert!(first_rule.starts_with(".."), "{}", first_rule.display());
}

/// `file::load` behaves as `ProjectFolder::load` does (F034): it opens
/// without blocking, refuses what isn't a regular file (a FIFO at the
/// path), and calls a file that isn't UTF-8 `not_project`. The FIFO is
/// loaded on a thread held to a deadline, so a load that waits for a
/// writer fails the test rather than hanging it.
///
/// Control: a regular UTF-8 project at the same path loads.
#[cfg(unix)]
#[test]
fn a_fifo_or_bad_utf8_at_the_path_is_not_a_project() {
    use std::sync::mpsc;
    use std::time::Duration;

    use rustix::fs::{CWD, FileType, Mode, mknodat};
    // Whether loading the file at `path` is refused as no project for the
    // reason `why` names; what it was otherwise.
    fn refused_for(path: &Path, why: &str) -> Result<(), String> {
        match file::load(path) {
            Err(e) if e.code() == "not_project" && e.to_string().contains(why) => Ok(()),
            Err(e) => Err(format!("refused otherwise: {} {e}", e.code())),
            Ok(_) => Err("loaded".into()),
        }
    }
    let dir = TempDir::new("fifo");
    let path = dir.0.join("p.spherecut");
    mknodat(CWD, &path, FileType::Fifo, Mode::RUSR | Mode::WUSR, 0).unwrap();
    let (tx, rx) = mpsc::channel();
    let fifo = path.clone();
    std::thread::spawn(move || {
        tx.send(refused_for(&fifo, "not a regular file")).ok();
    });
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(r) => r.unwrap(),
        Err(_) => {
            // Let the stuck open go before failing.
            std::fs::OpenOptions::new().write(true).open(&path).ok();
            panic!("loading a FIFO waited for a writer for 5 s");
        }
    }
    std::fs::remove_file(&path).unwrap();
    // A regular file that is no project either is refused as one, but
    // not for being no regular file: the check reads the reason.
    std::fs::write(&path, b"[]").unwrap();
    let other = must_fail(
        "a regular file that is no project refused as not a regular file",
        refused_for(&path, "not a regular file"),
    );
    assert!(
        other.starts_with("refused otherwise: not_project"),
        "{other}"
    );

    // A whole project but for one byte in its name that isn't UTF-8.
    let text = sample();
    let at = text.find("\"name\": \"").unwrap() + "\"name\": \"".len();
    let mut bytes = text.as_bytes().to_vec();
    bytes.insert(at, 0xff);
    std::fs::write(&path, &bytes).unwrap();
    refused_for(&path, "UTF-8").unwrap();
    // The same file read as a lossy reader would, the byte made U+FFFD,
    // is a project: the byte alone is what the rule refuses.
    std::fs::write(&path, String::from_utf8_lossy(&bytes).as_bytes()).unwrap();
    let lossy = must_fail(
        "the same project with its byte made valid refused as not UTF-8",
        refused_for(&path, "UTF-8"),
    );
    assert_eq!(lossy, "loaded");
}

#[test]
fn save_then_load_is_equal() {
    let dir = TempDir::new("save");
    let p = rich();
    let path = dir.0.join("sub/../a.spherecut");
    std::fs::create_dir_all(dir.0.join("sub")).unwrap();
    file::save(&p, &path).unwrap();
    assert_eq!(file::load(&path).unwrap(), p);
    // A second save replaces the first, leaving no temporary file.
    let mut q = p.clone();
    let s = sequence(&q);
    q.apply(&[Edit::Rename {
        id: s.0,
        name: "Second".into(),
    }])
    .unwrap();
    file::save(&q, &path).unwrap();
    assert_eq!(file::load(&path).unwrap(), q);
    let names: Vec<String> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|n| !spherecut_core::fs::is_temp_name(n)),
        "{names:?}"
    );
}

#[test]
fn every_float_reads_back_bit_for_bit() {
    let mut p = project();
    let c = clip(&p);
    let mut keys = Vec::new();
    for n in 0..200i64 {
        let x = (n as f64 * 0.7368).sin();
        keys.push(Key {
            id: KeyId::NEW,
            at: frame(n),
            value: Orient::View(ypr(x * 179.9, x * 89.0, (x * 7.0).cos() * 33.3)),
            ease: Ease::SMOOTH,
            spin: 0,
        });
    }
    p.apply(&[Edit::SetKeys {
        clip: c,
        keys: AnyKeys::Orientation(keys),
    }])
    .unwrap();
    let text = file::to_json(&p, Path::new("/clips")).unwrap();
    let back = file::from_json(&text, Path::new("/clips")).unwrap();
    assert_eq!(back, p);
    for (a, b) in back
        .the_clip()
        .view
        .orientation
        .keys
        .iter()
        .zip(&p.the_clip().view.orientation.keys)
    {
        let (Orient::View(a), Orient::View(b)) = (a.value, b.value) else {
            unreachable!()
        };
        assert_eq!(
            a.quat().to_array().map(f64::to_bits),
            b.quat().to_array().map(f64::to_bits)
        );
    }
}

fn read(text: &str) -> Result<Project, FileError> {
    file::from_json(text, Path::new("/clips"))
}

fn sample() -> String {
    file::to_json(&project(), Path::new("/clips")).unwrap()
}

#[test]
fn refusals() {
    let s = sample();
    let e = read("not json").unwrap_err();
    assert_eq!(e.code(), "not_project");
    let e = read(r#"{"format": "something.else", "schema": 1}"#).unwrap_err();
    assert_eq!(e.code(), "not_project");
    assert!(e.to_string().contains("something.else"), "{e}");
    let e = read(&s.replace("\"schema\": 6", "\"schema\": 7")).unwrap_err();
    assert_eq!(e.code(), "newer_schema");
    assert_eq!(
        e.to_string(),
        "saved by a newer Spherecut (schema 7); this one reads schemas up to 6"
    );
    let e = read(&s.replace("\"schema\": 6", "\"schema\": \"6\"")).unwrap_err();
    assert_eq!(e.code(), "not_project");
    // A typo in a hand edit is caught, with where it is.
    let e = read(&s.replace("\"short_side\"", "\"shortside\"")).unwrap_err();
    assert_eq!(e.code(), "malformed");
    assert!(
        e.to_string().contains("shortside") && e.to_string().contains("line"),
        "{e}"
    );
    let e = read(&s.replace("\"revision\": 0,", "\"revision\": 0, \"extra\": 1,")).unwrap_err();
    assert_eq!(e.code(), "malformed");
    // A file that breaks a rule is refused by validate.
    let e = read(&s.replace("\"value\": 90.0", "\"value\": 4.0")).unwrap_err();
    assert_eq!(e.code(), "invalid");
    let e = read(&s.replace("\"next_id\": 8", "\"next_id\": 3")).unwrap_err();
    assert_eq!(e.code(), "invalid");
}

#[test]
fn hand_edits_of_the_readable_copies() {
    let s = sample();
    // The clip's end is 10 s: `"exact": "10", "seconds": 10.0`.
    let mut v: serde_json::Value = serde_json::from_str(&s).unwrap();
    fn end(v: &mut serde_json::Value) -> &mut serde_json::Value {
        &mut v["project"]["sequences"][0]["tracks"][0]["clips"][0]["source"]["end"]
    }
    assert_eq!(
        *end(&mut v),
        serde_json::json!({"exact": "10", "seconds": 10.0})
    );
    *end(&mut v) = serde_json::json!({"exact": "10", "seconds": 8.0});
    let e = read(&v.to_string()).unwrap_err();
    assert_eq!(e.code(), "malformed");
    let msg = e.to_string();
    assert!(
        msg.contains("at /project/sequences/0/tracks/0/clips/0/source/end:"),
        "{msg}"
    );
    assert!(msg.contains("edit it"), "{msg}");
    // Editing `exact` and leaving `seconds` is caught the same way.
    *end(&mut v) = serde_json::json!({"exact": "8", "seconds": 10.0});
    assert_eq!(read(&v.to_string()).unwrap_err().code(), "malformed");
    // `seconds` left out is fine; `exact` left out is not.
    v["project"]["sequences"][0]["tracks"][0]["clips"][0]["source"]["end"] =
        serde_json::json!({"exact": "8"});
    let p = read(&v.to_string()).unwrap();
    assert_eq!(p.the_clip().source.end, spherecut_core::Time::from_secs(8));
    v["project"]["sequences"][0]["tracks"][0]["clips"][0]["source"]["end"] =
        serde_json::json!({"seconds": 8.0});
    let e = read(&v.to_string()).unwrap_err();
    assert!(e.to_string().contains("needs \"exact\""), "{e}");
    // Anything beside them would be dropped unread, so it is refused: a
    // note, or a misspelt field next to an edited `seconds`.
    for extra in [
        serde_json::json!({"exact": "10", "seconds": 10.0, "note": 1}),
        serde_json::json!({"exact": "10", "seconds": 8.0, "frames": 240}),
        serde_json::json!({"exact": "10", "frame": 300}),
    ] {
        v["project"]["sequences"][0]["tracks"][0]["clips"][0]["source"]["end"] = extra.clone();
        let e = read(&v.to_string()).unwrap_err();
        assert_eq!(e.code(), "malformed", "{extra}");
        assert!(
            e.to_string().contains("\"exact\" and \"seconds\" only"),
            "{e}"
        );
    }
    // `seconds` is checked to 1 µs, an hour in as at the start.
    v["project"]["sequences"][0]["tracks"][0]["clips"][0]["source"]["end"] =
        serde_json::json!({"exact": "3600", "seconds": 3600.003});
    let e = read(&v.to_string()).unwrap_err();
    assert!(e.to_string().contains("edit it"), "{e}");
    v["project"]["sequences"][0]["tracks"][0]["clips"][0]["source"]["end"] =
        serde_json::json!({"exact": "10", "seconds": 10.0000005});
    assert!(read(&v.to_string()).is_ok());
    // An orientation's `ypr_deg` edited alone is refused; given alone, it
    // is read.
    let key = &mut v["project"]["sequences"][0]["tracks"][0]["clips"][0]["view"]["orientation"][0]
        ["value"]["view"];
    key["ypr_deg"] = serde_json::json!([45.0, 0.0, 0.0]);
    v["project"]["sequences"][0]["tracks"][0]["clips"][0]["source"]["end"] =
        serde_json::json!({"exact": "10"});
    let e = read(&v.to_string()).unwrap_err();
    assert!(e.to_string().contains("disagree"), "{e}");
    let key = &mut v["project"]["sequences"][0]["tracks"][0]["clips"][0]["view"]["orientation"][0]
        ["value"]["view"];
    key.as_object_mut().unwrap().remove("quat");
    let p = read(&v.to_string()).unwrap();
    let Orient::View(o) = p.the_clip().view.orientation.keys[0].value else {
        unreachable!()
    };
    assert!((o.ypr().yaw.to_degrees() - 45.0).abs() < 1e-9);
}

#[test]
fn media_paths() {
    let p = project_at("/v/clips/a.mp4");
    let text = file::to_json(&p, Path::new("/v/projects/2026")).unwrap();
    assert!(text.contains("\"path\": \"../../clips/a.mp4\""), "{text}");
    // Saved from another folder, the paths are rewritten for it.
    let back = file::from_json(&text, Path::new("/v/projects/2026")).unwrap();
    assert_eq!(back.media()[0].path, Path::new("/v/clips/a.mp4"));
    let text = file::to_json(&back, Path::new("/home/pat")).unwrap();
    assert!(text.contains("\"path\": \"../../v/clips/a.mp4\""), "{text}");
    // An absolute path in a file (written by hand or by an agent) is read
    // as it is.
    let abs = text.replace("../../v/clips/a.mp4", "/srv/a.mp4");
    let back = file::from_json(&abs, Path::new("/home/pat")).unwrap();
    assert_eq!(back.media()[0].path, Path::new("/srv/a.mp4"));
    // A path that isn't UTF-8 can't be written.
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let bad = std::ffi::OsStr::from_bytes(b"/v/\xff.mp4");
        let p = project_at("/v/x.mp4");
        let mut m = p.media()[0].clone();
        m.path = PathBuf::from(bad);
        m.id = MediaId::NEW;
        let mut q = p.clone();
        q.apply(&[Edit::AddMedia { media: m }]).unwrap();
        let e = file::to_json(&q, Path::new("/v")).unwrap_err();
        assert!(matches!(e, FileError::PathNotUtf8 { .. }), "{e}");
    }
    // A path with `..` in it is made lexical when a project starts from
    // it, as a load would make it, and refused in an edit.
    let p = project_at("/v/work/../clips/./a.mp4");
    assert_eq!(p.media()[0].path, Path::new("/v/clips/a.mp4"));
    let mut m = p.media()[0].clone();
    m.path = PathBuf::from("/v/work/../b.mp4");
    m.id = MediaId::NEW;
    let mut q = p.clone();
    let e = q.apply(&[Edit::AddMedia { media: m }]).unwrap_err();
    assert!(e.problem.to_string().contains("/v/b.mp4"), "{e:?}");
    assert_eq!(q, p);
}

#[cfg(unix)]
#[test]
fn a_project_saved_through_a_link_keeps_its_paths_from_the_files_folder() {
    let dir = TempDir::new("link");
    // Where the system's temp folder is reached through a link, its real
    // path, which load gives the media back in.
    let root = std::fs::canonicalize(&dir.0).unwrap();
    let (home, nas) = (root.join("home"), root.join("nas/proj"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&nas).unwrap();
    let link = home.join("p.spherecut");
    std::os::unix::fs::symlink(nas.join("p.spherecut"), &link).unwrap();
    let media = home.join("clips/a.mp4");
    let p = project_at(media.to_str().unwrap());
    file::save(&p, &link).unwrap();
    let text = std::fs::read_to_string(nas.join("p.spherecut")).unwrap();
    // From nas/proj to home/clips, not from home.
    assert!(
        text.contains("\"path\": \"../../home/clips/a.mp4\""),
        "{text}"
    );
    for path in [&link, &nas.join("p.spherecut")] {
        let back = file::load(path).unwrap();
        assert_eq!(back.media()[0].path, media, "{}", path.display());
    }
}

#[test]
fn a_file_with_a_revision_past_the_ids_is_refused() {
    let mut v: serde_json::Value = serde_json::from_str(&sample()).unwrap();
    v["project"]["revision"] = serde_json::json!(u64::MAX);
    let e = read(&v.to_string()).unwrap_err();
    assert!(e.to_string().contains("revision"), "{e}");
}

#[test]
fn moved_and_changed_media() {
    let dir = TempDir::new("media");
    let clip_path = dir.0.join("clip.mp4");
    std::fs::write(&clip_path, vec![7u8; 3000]).unwrap();
    let mut m = common::media(clip_path.to_str().unwrap(), 10);
    m.fingerprint = Fingerprint {
        bytes: 3000,
        head: file::head_hash(&clip_path).unwrap(),
    };
    let p = Project::untitled(
        m,
        InitialView {
            orientation: Orientation::IDENTITY,
            fov_deg: 90.0,
            projection: Projection::Rectilinear,
        },
    )
    .unwrap();
    let project_path = dir.0.join("p.spherecut");
    file::save(&p, &project_path).unwrap();
    assert_eq!(file::media_status(&p), [MediaStatus::Present]);
    // Changed contents, same size.
    let mut bytes = vec![7u8; 3000];
    bytes[10] = 8;
    std::fs::write(&clip_path, &bytes).unwrap();
    let loaded = file::load(&project_path).unwrap();
    assert!(
        matches!(&file::media_status(&loaded)[0], MediaStatus::Changed(w) if w.contains("first MiB"))
    );
    std::fs::write(&clip_path, vec![7u8; 10]).unwrap();
    assert!(
        matches!(&file::media_status(&loaded)[0], MediaStatus::Changed(w) if w.contains("size"))
    );
    // Gone: the project still opens, with the clip offline.
    std::fs::remove_file(&clip_path).unwrap();
    let loaded = file::load(&project_path).unwrap();
    assert_eq!(file::media_status(&loaded), [MediaStatus::Missing]);
}

#[test]
fn too_large_and_missing_files() {
    let dir = TempDir::new("large");
    let big = dir.0.join("big.spherecut");
    let f = std::fs::File::create(&big).unwrap();
    f.set_len(file::MAX_FILE_BYTES + 1).unwrap();
    assert_eq!(file::load(&big).unwrap_err().code(), "too_large");
    assert_eq!(
        file::load(&dir.0.join("none.spherecut"))
            .unwrap_err()
            .code(),
        "not_found"
    );
}

/// A JSON value from the shapes a project file holds, for the mutations.
fn junk() -> impl Strategy<Value = serde_json::Value> {
    use serde_json::{Value, json};
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| json!(n)),
        any::<u64>().prop_map(|n| json!(n)),
        prop::num::f64::ANY.prop_map(|x| json!(x)),
        "[a-z_/0-9.:-]{0,12}".prop_map(Value::String),
        Just(json!("1/0")),
        Just(json!("-1/3")),
        Just(json!({"exact": "9223372036854775807/1"})),
        Just(json!({"quat": [0, 0, 0, 0]})),
        Just(json!({"ypr_deg": [1e308, 0, 0]})),
        Just(json!({"from": "fisheye", "to": "fisheye", "morph": 0.5})),
        // The words schema 2's migration reads (F021).
        Just(json!("negated")),
        Just(json!("camera_centre")),
    ];
    leaf.prop_recursive(2, 8, 3, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..3).prop_map(Value::Array),
            prop::collection::btree_map("[a-z_]{1,8}", inner, 0..3)
                .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

/// Every place in `v`, as JSON pointers.
fn pointers(v: &serde_json::Value, at: String, out: &mut Vec<String>) {
    match v {
        serde_json::Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                pointers(x, format!("{at}/{i}"), out);
            }
        }
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                pointers(x, format!("{at}/{k}"), out);
            }
        }
        _ => {}
    }
    out.push(at);
}

proptest! {
    /// Files written by agents and by hand: whatever is changed, deleted
    /// or cut short in any fixture, the schema 1 file, the schema 2, 3
    /// or 4 one with its dual-fisheye source, or the schema 6 one with
    /// its tracks, links and sequence markers and range (M5.9), loading
    /// gives a project that passes `validate` or a typed error, never a
    /// panic.
    #[test]
    fn mangled_files_load_or_are_refused(
        changes in prop::collection::vec((any::<prop::sample::Index>(), junk(), 0u8..4), 1..4),
        cut in any::<prop::sample::Index>(),
        cut_it in prop::bool::weighted(0.1),
        fixture in 0usize..5,
    ) {
        let fixture = [
            "schema1.spherecut",
            "schema2.spherecut",
            "schema3.spherecut",
            "schema4.spherecut",
            "schema6.spherecut",
        ][fixture];
        let text = std::fs::read_to_string(data_dir().join(fixture)).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        for (at, value, how) in changes {
            let mut all = Vec::new();
            pointers(&v, String::new(), &mut all);
            let p = at.get(&all).clone();
            match how {
                // Replace a value.
                0 | 1 => {
                    if let Some(slot) = v.pointer_mut(&p) {
                        *slot = value;
                    }
                }
                // Delete a field or an element.
                2 => {
                    if let Some((parent, last)) = p.rsplit_once('/') {
                        match v.pointer_mut(parent) {
                            Some(serde_json::Value::Object(m)) => {
                                m.remove(last);
                            }
                            Some(serde_json::Value::Array(a)) => {
                                if let Ok(i) = last.parse::<usize>() {
                                    a.remove(i);
                                }
                            }
                            _ => {}
                        }
                    }
                }
                // Duplicate an element of an array.
                _ => {
                    if let Some((parent, last)) = p.rsplit_once('/')
                        && let Some(serde_json::Value::Array(a)) = v.pointer_mut(parent)
                        && let Ok(i) = last.parse::<usize>()
                    {
                        let x = a[i].clone();
                        a.insert(i, x);
                    }
                }
            }
        }
        let mut mangled = serde_json::to_string_pretty(&v).unwrap();
        if cut_it {
            let mut n = cut.index(mangled.len());
            while !mangled.is_char_boundary(n) {
                n -= 1;
            }
            mangled.truncate(n);
        }
        if let Ok(p) = file::from_json(&mangled, &data_dir()) {
            prop_assert!(p.validate().is_ok());
            prop_assert!(file::to_json(&p, &data_dir()).is_ok());
        }
    }
}

/// The fixture `name`'s text and value.
fn fixture(name: &str) -> (String, serde_json::Value) {
    let on_disk = std::fs::read_to_string(data_dir().join(name)).unwrap();
    let value = serde_json::from_str(&on_disk).unwrap();
    (on_disk, value)
}

/// `v` marked schema `schema`.
fn marked(v: &serde_json::Value, schema: u64) -> serde_json::Value {
    let mut v = v.clone();
    v["schema"] = schema.into();
    v
}

/// `v` as text, the form `file::from_json` reads.
fn text_of(v: &serde_json::Value) -> String {
    serde_json::to_string_pretty(v).unwrap()
}

/// The default block as a schema 4 file writes it.
fn off_block() -> serde_json::Value {
    serde_json::to_value(Stabilize::default()).unwrap()
}

/// Schema 3's migration (M4.7, design 3.3): `schema3.spherecut`, frozen,
/// loads with every media at `Stabilize::default()`, Off, as the project
/// it was saved from ([`with_camera`]), and saves with an Off block for
/// each media (as the newest schema): what a save of that project writes. The schema
/// 1 and schema 2 files load at Off too (design 0: 1 to 3 migrated to
/// Off).
///
/// Controls: the same text marked with a schema no arm of the load's
/// match reads (0) is refused as no schema, a proxy for schema 3 with its
/// arm removed (the `3` taken out of `file.rs`'s `1 | 2 | 3 | SCHEMA`
/// arm, run once by hand, fails this test at the fixture's load, so the
/// arm is what reads it); and marked schema 4, whose media must have the
/// block, it is refused as cut short, so the Off it loads as is the
/// migration's reading of schema 3, not a default any schema would fall
/// back to.
#[test]
fn a_schema_3_file_migrates_to_schema_4() {
    let _t = timed("a_schema_3_file_migrates_to_schema_4");
    let (three, value) = fixture("schema3.spherecut");
    assert!(three.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 3,\n"));
    assert!(!three.contains("stabilize"), "schema 3 never wrote it");
    let loaded = file::from_json(&three, &data_dir()).unwrap();
    assert_eq!(loaded, with_camera());
    assert_eq!(loaded.media().len(), 2);
    for m in loaded.media() {
        assert_eq!(m.stabilize, Stabilize::default(), "media {}", m.id);
        assert_eq!(m.stabilize.mode, StabilizeMode::Off);
    }
    let saved = file::to_json(&loaded, &data_dir()).unwrap();
    assert!(saved.starts_with("{\n  \"format\": \"spherecut.project\",\n  \"schema\": 6,\n"));
    assert_eq!(saved.matches("\"stabilize\": {").count(), 2, "{saved}");
    assert_eq!(saved.matches("\"mode\": \"off\"").count(), 2, "{saved}");
    let saved_value: serde_json::Value = serde_json::from_str(&saved).unwrap();
    for i in 0..2 {
        assert_eq!(saved_value["project"]["media"][i]["stabilize"], off_block());
    }
    assert_eq!(
        without_saved_by(&saved),
        without_saved_by(&file::to_json(&with_camera(), &data_dir()).unwrap())
    );
    // The save loads as the same project.
    assert_eq!(file::from_json(&saved, &data_dir()).unwrap(), loaded);

    // Schema 1 and 2 media are Off too.
    for older in ["schema1.spherecut", "schema2.spherecut"] {
        let (text, _) = fixture(older);
        let p = file::from_json(&text, &data_dir()).unwrap();
        for m in p.media() {
            assert_eq!(m.stabilize, Stabilize::default(), "{older}: media {}", m.id);
        }
    }

    // Controls.
    let no_arm = must_fail(
        "schema3.spherecut marked with a schema no arm reads, loaded",
        file::from_json(&text_of(&marked(&value, 0)), &data_dir()),
    );
    assert!(
        matches!(&no_arm, FileError::NotProject(w) if w.contains("not a schema number")),
        "{no_arm}"
    );
    let as_four = must_fail(
        "schema3.spherecut marked schema 4, loaded",
        file::from_json(&text_of(&marked(&value, 4)), &data_dir()),
    );
    assert!(
        as_four.to_string().contains("has no \"stabilize\""),
        "{as_four}"
    );
}

/// The blocks [`a_schema_4_project_round_trips_its_stabilize`] puts on
/// the camera media: each mode, with fields at their edges, numbers with
/// no short decimal form and the smallest subnormal.
fn awkward_blocks() -> Vec<Stabilize> {
    let third = 1.0 / 3.0;
    vec![
        Stabilize {
            mode: StabilizeMode::Lock,
            smoothing_s: 10.0,
            heading_offset_deg: -180.0,
            max_correction_deg: Some(180.0),
            reference_s: 10.0,
            sync_offset_ms: -3_600_000.0,
        },
        Stabilize {
            mode: StabilizeMode::Follow,
            smoothing_s: third,
            heading_offset_deg: 180.0,
            max_correction_deg: Some(0.0),
            reference_s: f64::from_bits(1),
            sync_offset_ms: 3_600_000.0,
        },
        Stabilize {
            mode: StabilizeMode::Free,
            smoothing_s: 0.0,
            heading_offset_deg: -third * 1e-7,
            max_correction_deg: None,
            reference_s: 9.999_999_999_999_998,
            sync_offset_ms: 32_750.000_000_000_004,
        },
        Stabilize {
            mode: StabilizeMode::Off,
            smoothing_s: 0.1 + 0.2,
            heading_offset_deg: 179.999_999_999_999_97,
            max_correction_deg: Some(f64::MIN_POSITIVE),
            reference_s: 0.0,
            sync_offset_ms: -0.0,
        },
    ]
}

/// `s` with each number rounded through f32: what the round trip's
/// control damages a block to.
fn through_f32(s: &Stabilize) -> Stabilize {
    let r = |x: f64| f64::from(x as f32);
    Stabilize {
        mode: s.mode,
        smoothing_s: r(s.smoothing_s),
        heading_offset_deg: r(s.heading_offset_deg),
        max_correction_deg: s.max_correction_deg.map(r),
        reference_s: r(s.reference_s),
        sync_offset_ms: r(s.sync_offset_ms),
    }
}

/// The block's numbers, bit for bit (`-0.0` apart from `0.0`).
fn bits(s: &Stabilize) -> [u64; 6] {
    [
        s.smoothing_s.to_bits(),
        s.heading_offset_deg.to_bits(),
        s.max_correction_deg.map_or(u64::MAX, f64::to_bits),
        s.reference_s.to_bits(),
        s.sync_offset_ms.to_bits(),
        s.mode as u64,
    ]
}

/// A schema 4 project whose media hold each mode and non-default fields
/// saves and loads to the same project, each number bit for bit: the
/// camera media in each mode, with fields at their edges and numbers
/// with no short decimal form, and the equirect media at Off with its
/// other fields off their defaults. Saved through `file::save` and read
/// through `file::load` too, once.
///
/// Control: the saved text with its blocks' numbers rounded through f32,
/// as a serializer that lost digits would write them, loads to blocks
/// the comparison refuses (each of the three with a number f32 can't
/// hold), so it would see a number rounded on its way through the text.
#[test]
fn a_schema_4_project_round_trips_its_stabilize() {
    let _t = timed("a_schema_4_project_round_trips_its_stabilize");
    let base = with_camera();
    let [flat, camera] = [base.media()[0].id, base.media()[1].id];
    let flat_block = Stabilize {
        mode: StabilizeMode::Off,
        smoothing_s: 7.25,
        heading_offset_deg: -90.5,
        max_correction_deg: Some(12.0),
        reference_s: 3.0,
        sync_offset_ms: 1e-300,
    };
    let mut damaged_blocks = 0;
    for block in awkward_blocks() {
        let mut p = base.clone();
        p.apply(&[
            Edit::SetStabilize {
                media: camera,
                stabilize: block.clone(),
            },
            Edit::SetStabilize {
                media: flat,
                stabilize: flat_block.clone(),
            },
        ])
        .unwrap_or_else(|e| panic!("{block:?}: {e}"));
        let text = file::to_json(&p, &data_dir()).unwrap();
        assert!(text.contains("\"schema\": 6,"));
        let back = file::from_json(&text, &data_dir()).unwrap();
        assert_eq!(back, p, "{block:?}");
        let got = &back.media_by_id(camera).unwrap().stabilize;
        assert_eq!(bits(got), bits(&block), "{block:?}");
        assert_eq!(
            bits(&back.media_by_id(flat).unwrap().stabilize),
            bits(&flat_block)
        );
        // Saved again, the same text.
        let again = file::to_json(&back, &data_dir()).unwrap();
        assert_eq!(without_saved_by(&again), without_saved_by(&text));

        // Control: the same text with each block's numbers rounded
        // through f32, as a serializer that lost digits would write them,
        // loads to a block the comparison tells apart. Only the blocks
        // with a number f32 can't hold are damaged by it (all but the
        // first, whose numbers are its edges).
        let mut damaged: serde_json::Value = serde_json::from_str(&text).unwrap();
        for m in damaged["project"]["media"].as_array_mut().unwrap() {
            for v in m["stabilize"].as_object_mut().unwrap().values_mut() {
                if let Some(x) = v.as_f64() {
                    *v = serde_json::json!(f64::from(x as f32));
                }
            }
        }
        let rounded = file::from_json(&text_of(&damaged), &data_dir())
            .unwrap_or_else(|e| panic!("{block:?} rounded: {e}"));
        let rounded = &rounded.media_by_id(camera).unwrap().stabilize;
        assert_eq!(bits(rounded), bits(&through_f32(&block)), "{block:?}");
        if bits(&through_f32(&block)) != bits(&block) {
            must_fail(
                "a block rounded through f32 on its way through the text, loaded the same",
                bits(rounded) == bits(&block),
            );
            damaged_blocks += 1;
        }
    }
    assert_eq!(damaged_blocks, 3, "the control damaged all but the first");

    // Once through the disk.
    let dir = TempDir::new("stabilize-round-trip");
    let mut p = base.clone();
    p.apply(&[Edit::SetStabilize {
        media: camera,
        stabilize: awkward_blocks()[1].clone(),
    }])
    .unwrap();
    let path = dir.0.join("round.spherecut");
    file::save(&p, &path).unwrap();
    let loaded = file::load(&path).unwrap();
    assert_eq!(
        bits(&loaded.media_by_id(camera).unwrap().stabilize),
        bits(&awkward_blocks()[1])
    );
    assert_eq!(loaded, p);
}

/// Whether loading `v` is refused as invalid, naming `path`, `key` and
/// each of `words`.
fn refused_saying(
    v: &serde_json::Value,
    path: &str,
    key: &str,
    words: &[&str],
) -> Result<(), String> {
    refused_naming(v, path, key)?;
    let FileError::Invalid(p) = file::from_json(&text_of(v), &data_dir()).unwrap_err() else {
        unreachable!("refused_naming saw it invalid")
    };
    match words.iter().find(|w| !p.message.contains(**w)) {
        Some(w) => Err(format!("the refusal doesn't say {w}: {}", p.message)),
        None => Ok(()),
    }
}

/// A media of a file marked schema 3 (or 2, or 1) that holds a
/// `stabilize` is refused as edited or mislabelled, naming its path and
/// the key (N3's rule, design 3.3), rather than read by schema 4's rules
/// from a file that says it is older: whichever media holds it, and
/// whether the block is Off, Lock or null (the key there is what a
/// schema 3 file never wrote, whatever it holds).
///
/// Controls: the fixture as it is loads (the whole file isn't refused
/// for the key), and the same file with the blocks, marked schema 4,
/// loads, its camera at Lock.
#[test]
fn a_schema_3_media_with_stabilize_is_refused() {
    let _t = timed("a_schema_3_media_with_stabilize_is_refused");
    let (_, three) = fixture("schema3.spherecut");
    let (_, two) = fixture("schema2.spherecut");
    let one = as_schema_1(&three);
    let (_, four) = fixture("schema4.spherecut");
    let lock = four["project"]["media"][1]["stabilize"].clone();
    assert_eq!(lock["mode"], "lock");
    for (schema, of) in [(3, &three), (2, &two), (1, &one)] {
        for (i, path) in FIXTURE_PATHS {
            for block in [off_block(), lock.clone(), serde_json::Value::Null] {
                let mut v = of.clone();
                v["project"]["media"][i]["stabilize"] = block.clone();
                let refused = refused_saying(
                    &v,
                    path,
                    "stabilize",
                    &[
                        &format!("a schema {schema} file never wrote"),
                        "mark it schema 6",
                    ],
                );
                assert!(
                    refused.is_ok(),
                    "schema {schema}, media {i}, {block}: {refused:?}"
                );
            }
        }
    }

    // Controls.
    for (_, path) in FIXTURE_PATHS {
        must_fail(
            "schema3.spherecut as it is refused for a stabilize",
            refused_naming(&three, path, "stabilize"),
        );
    }
    let mut with_blocks = marked(&three, 4);
    with_blocks["project"]["media"][0]["stabilize"] = off_block();
    with_blocks["project"]["media"][1]["stabilize"] = lock;
    for (_, path) in FIXTURE_PATHS {
        must_fail(
            "the blocks in a file marked schema 4 refused",
            refused_naming(&with_blocks, path, "stabilize"),
        );
    }
    let loaded = file::from_json(&text_of(&with_blocks), &data_dir()).unwrap();
    assert_eq!(loaded.media()[1].stabilize.mode, StabilizeMode::Lock);
}

/// A media of a schema 4 file without `stabilize`, or with it null, is
/// refused as cut short, naming its path and the key, so that a damaged
/// file never reads as Off by default (N1's rule for `source` and
/// `caps`, design 3.3), and a save after never drops a Lock it lost.
///
/// The refusal's block to give it for Off is `Stabilize::default()`, so
/// pasted in it reads as the default.
///
/// Controls: the whole fixture loads; a default with its smoothing
/// changed isn't the hint's block; and the camera media's block taken
/// out of a file marked schema 3, where its absence is Off, loads at Off,
/// so the refusal is what stands between a damaged schema 4 file and a
/// Lock silently lost.
#[test]
fn a_schema_4_media_without_stabilize_is_refused() {
    let _t = timed("a_schema_4_media_without_stabilize_is_refused");
    let (on_disk, four) = fixture("schema4.spherecut");
    for (i, path) in FIXTURE_PATHS {
        for null in [false, true] {
            let mut v = four.clone();
            let m = v["project"]["media"][i].as_object_mut().unwrap();
            if null {
                m.insert("stabilize".into(), serde_json::Value::Null);
            } else {
                m.remove("stabilize").unwrap();
            }
            let refused = refused_saying(
                &v,
                path,
                "stabilize",
                &[
                    "has no \"stabilize\"",
                    "a schema 4 file writes it for every media",
                    "cut short or edited",
                    "\"mode\": \"off\"",
                ],
            );
            assert!(refused.is_ok(), "media {i}, null {null}: {refused:?}");
        }
    }

    // The hint's block, parsed, is the default.
    let mut v = four.clone();
    v["project"]["media"][1]
        .as_object_mut()
        .unwrap()
        .remove("stabilize");
    let FileError::Invalid(p) = file::from_json(&text_of(&v), &data_dir()).unwrap_err() else {
        panic!("a media without its block not refused as invalid")
    };
    let (_, hint) = p
        .message
        .split_once("give it its stabilize (")
        .unwrap_or_else(|| panic!("no hint: {}", p.message));
    let hint = hint
        .strip_suffix(" for off)")
        .unwrap_or_else(|| panic!("the hint doesn't end for off: {}", p.message));
    let hinted: Stabilize = serde_json::from_str(hint).unwrap_or_else(|e| panic!("{hint}: {e}"));
    assert_eq!(hinted, Stabilize::default(), "{hint}");

    // Controls.
    let mut changed = Stabilize::default();
    changed.smoothing_s += 0.5;
    must_fail(
        "a default with its smoothing changed taken for the hint's block",
        hinted == changed,
    );
    for (_, path) in FIXTURE_PATHS {
        must_fail(
            "schema4.spherecut refused for its stabilize",
            refused_naming(&four, path, "stabilize"),
        );
    }
    let fixture_project = file::from_json(&on_disk, &data_dir()).unwrap();
    assert_eq!(
        fixture_project.media()[1].stabilize.mode,
        StabilizeMode::Lock
    );
    let mut three = marked(&four, 3);
    for i in 0..2 {
        three["project"]["media"][i]
            .as_object_mut()
            .unwrap()
            .remove("stabilize")
            .unwrap();
    }
    let lost = file::from_json(&text_of(&three), &data_dir()).unwrap();
    must_fail(
        "the camera's Lock, its block taken out of a file marked schema 3, kept",
        lost.media()[1].stabilize.mode == StabilizeMode::Lock,
    );
    assert_eq!(lost.media()[1].stabilize, Stabilize::default());
}

/// `p` with media 0's nadir a patch at `path`, of a 99-byte file, and its
/// zenith a fill.
fn with_patch(p: &Project, path: &Path) -> Project {
    let mut q = p.clone();
    let caps = Caps {
        nadir: Some(Box::new(Cap {
            mode: CapMode::Patch {
                path: path.to_owned(),
                fingerprint: Fingerprint {
                    bytes: 99,
                    head: "fedcba9876543210".into(),
                },
            },
            cap_deg: 20.0,
            edge_deg: 2.0,
            rotation_deg: 30.0,
        })),
        zenith: Some(Box::new(Cap {
            mode: CapMode::Fill { ring_deg: 2.0 },
            cap_deg: 10.0,
            edge_deg: 1.0,
            rotation_deg: 0.0,
        })),
    };
    let media = q.media()[0].id;
    q.apply(&[Edit::SetCaps { media, caps }]).unwrap();
    q
}

/// The nadir patch's path a project holds.
fn patch_path(p: &Project) -> PathBuf {
    match &p.media()[0].caps.nadir.as_deref().unwrap().mode {
        CapMode::Patch { path, .. } => path.clone(),
        other => panic!("not a patch: {other:?}"),
    }
}

/// The nadir patch's path as a project file's text stores it.
fn stored_patch(text: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(text).unwrap();
    v["project"]["media"][0]["caps"]["nadir"]["mode"]["path"]
        .as_str()
        .unwrap()
        .to_owned()
}

/// A cap patch's path takes the media path's rule (amendment 9's hand-on,
/// M3.20): saved relative to the file's folder, read back against it, an
/// absolute path in the file read as it is, so a project moved with its
/// logo keeps it.
///
/// Control: the text a verbatim writer gives (the absolute path left in
/// place) fails the assertion, and read from the moved folder doesn't
/// find the moved logo.
#[test]
fn a_patch_path_is_saved_relative_and_read_back() {
    let p = with_patch(
        &project_at("/v/clips/a.mp4"),
        Path::new("/v/logos/logo.png"),
    );
    let text = file::to_json(&p, Path::new("/v/projects/2026")).unwrap();
    let relative_text = |text: &str| -> Result<(), String> {
        let got = stored_patch(text);
        if got == "../../logos/logo.png" {
            Ok(())
        } else {
            Err(format!("stored {got}"))
        }
    };
    relative_text(&text).unwrap();
    let back = file::from_json(&text, Path::new("/v/projects/2026")).unwrap();
    assert_eq!(patch_path(&back), Path::new("/v/logos/logo.png"));
    assert_eq!(back, p);
    // Saved from another folder, the path is rewritten for it.
    let home = file::to_json(&back, Path::new("/home/pat")).unwrap();
    assert_eq!(stored_patch(&home), "../../v/logos/logo.png");
    // An absolute path in a file is read as it is.
    let abs = home.replace("../../v/logos/logo.png", "/srv/logo.png");
    let back = file::from_json(&abs, Path::new("/home/pat")).unwrap();
    assert_eq!(patch_path(&back), Path::new("/srv/logo.png"));
    // The text moved with its logo resolves the logo where it went.
    let moved = |text: &str| -> Result<(), String> {
        let got = patch_path(&file::from_json(text, Path::new("/w/projects/2026")).unwrap());
        if got == Path::new("/w/logos/logo.png") {
            Ok(())
        } else {
            Err(format!("read as {}", got.display()))
        }
    };
    moved(&text).unwrap();

    // Control: the text a writer that leaves the path verbatim gives.
    let verbatim = text.replace("\"../../logos/logo.png\"", "\"/v/logos/logo.png\"");
    assert_ne!(verbatim, text);
    must_fail("the patch path saved verbatim", relative_text(&verbatim));
    must_fail(
        "the verbatim text read from the moved folder",
        moved(&verbatim),
    );
}

/// A patch named through a linked ancestor is stored from the folder it
/// is really in, as a media is (R8): `file::save` names it near the real
/// folder, so it doesn't climb to the root and back.
///
/// Control: `to_json`'s lexical naming of the same project climbs.
#[cfg(unix)]
#[test]
fn a_patch_named_through_a_linked_ancestor_is_stored_from_the_real_folder() {
    use std::os::unix::fs::symlink;
    let dir = TempDir::new("patch-linked-ancestor");
    let base = std::fs::canonicalize(&dir.0).unwrap();
    std::fs::create_dir_all(base.join("real/trip")).unwrap();
    symlink("real", base.join("alias")).unwrap();
    std::fs::write(base.join("real/trip/clip.mp4"), b"a clip").unwrap();
    std::fs::write(base.join("real/trip/logo.png"), b"a logo").unwrap();
    let p = with_patch(
        &project_at(base.join("alias/trip/clip.mp4").to_str().unwrap()),
        &base.join("alias/trip/logo.png"),
    );
    let given = base.join("alias/trip/p.spherecut");
    let real = base.join("real/trip/p.spherecut");
    let near = |text: &str| -> Result<(), String> {
        let got = stored_patch(text);
        if got == "logo.png" {
            Ok(())
        } else {
            Err(format!("stored {got}"))
        }
    };
    file::save(&p, &given).unwrap();
    near(&std::fs::read_to_string(&real).unwrap()).unwrap();
    let back = file::load(&given).unwrap();
    assert_eq!(patch_path(&back), base.join("real/trip/logo.png"));
    // Control: the lexical naming, from the real folder, climbs.
    let lexical = file::to_json(&p, real.parent().unwrap()).unwrap();
    must_fail(
        "the lexical patch path stored from the real folder",
        near(&lexical),
    );
    assert!(stored_patch(&lexical).starts_with(".."), "{lexical}");
}

/// A patch path that isn't UTF-8 is refused before anything is written,
/// in words that name the media and the pole and quote no path.
///
/// Control: the same project with a UTF-8 path saves.
#[test]
fn a_patch_path_that_isnt_utf8_is_refused_before_anything_is_written() {
    let dir = TempDir::new("patch-not-utf8");
    let at = dir.0.join("p.spherecut");
    let saves = |path: &Path| -> Result<(), String> {
        let p = with_patch(&project_at("/v/clips/a.mp4"), path);
        match file::save(&p, &at) {
            Ok(()) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    };
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let bad = Path::new(std::ffi::OsStr::from_bytes(b"/v/\xfflogo.png"));
        let p = with_patch(&project_at("/v/clips/a.mp4"), bad);
        let e = file::save(&p, &at).unwrap_err();
        assert!(
            matches!(
                e,
                FileError::PatchPathNotUtf8 {
                    id: 1,
                    pole: "nadir"
                }
            ),
            "{e:?}"
        );
        assert_eq!(e.code(), "malformed");
        assert_eq!(
            e.to_string(),
            "media 1's nadir patch path isn't UTF-8, which a project file can't hold"
        );
        assert!(!at.exists(), "nothing written");
        assert!(
            std::fs::read_dir(&dir.0).unwrap().next().is_none(),
            "no temporary file"
        );
        let e = file::to_json(&p, Path::new("/v")).unwrap_err();
        assert!(matches!(e, FileError::PatchPathNotUtf8 { .. }), "{e:?}");
        must_fail("a patch path that isn't UTF-8 saved", saves(bad));
    }
    // Control: the UTF-8 path saves.
    saves(Path::new("/v/logo.png")).unwrap();
    assert!(at.exists());
}
