//! `check` (a1-plan sections 6.4 and 11.2) on clips synth writes, with
//! boxes injected where a clip needs metadata that doesn't fit it: a 2:1
//! picture tagged top-bottom, SA3D on stereo audio, a cubemap, cropping
//! bounds, a Matroska remux, flat pictures for the flat targets, a cut
//! file, an `.insv` without its trailer, and the worst of these under
//! `CHECK_BYTES`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use spherecut_agent::error::codes;
use spherecut_agent::limits::CHECK_BYTES;
use spherecut_agent::rpc::{CallCx, Tools};
use spherecut_agent::still;
use spherecut_agent::tools::Spherecut;
use spherecut_agent::{Roots, ToolError};
use spherecut_camera::insta360::known;
use spherecut_core::cancel::StopSource;
use spherecut_core::project::{DualFisheye, Edit, Source, file};
use spherecut_media::inject::{self, EntryEdit, TrackKind};
use spherecut_media::spherical::{Projection, StereoMode, write};
use spherecut_sphere::rig::{Geometry, Status};
use spherecut_synth::insv::{Field, InsvFault, InsvSpec, write_insv};
use spherecut_synth::media::{self, Audio, Codec, Spec};
use spherecut_testkit::control::must_fail;

/// The test's own directory, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("check-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn tools(&self) -> Spherecut {
        Spherecut::new(Roots::new(std::slice::from_ref(&self.0), None).unwrap())
    }

    /// A clip of `spec`, short and small unless it says otherwise.
    fn clip(&self, spec: Spec) -> PathBuf {
        media::write(&spec, &self.0).unwrap()
    }

    /// `src` with `video` and `audio` boxes added to its first such
    /// track's sample entry, as `name`.
    fn inject(&self, src: &Path, name: &str, video: Vec<u8>, audio: Vec<u8>) -> PathBuf {
        let out = self.0.join(name);
        let mut edits = Vec::new();
        if !video.is_empty() {
            edits.push(EntryEdit {
                track: TrackKind::Video,
                boxes: video,
            });
        }
        if !audio.is_empty() {
            edits.push(EntryEdit {
                track: TrackKind::Audio,
                boxes: audio,
            });
        }
        inject::inject(src, &out, &edits).unwrap();
        out
    }
}

fn spec(name: &str, width: u32, height: u32) -> Spec {
    Spec {
        name: name.into(),
        width,
        height,
        frames: 10,
        ..Spec::default()
    }
}

fn call(tools: &Spherecut, args: Value) -> Result<Value, ToolError> {
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    tools.call("check", args, &cx).map(|o| o.result)
}

fn check(tools: &Spherecut, file: &Path, target: Option<&str>) -> Value {
    let mut args = json!({"file": file});
    if let Some(t) = target {
        args["target"] = json!(t);
    }
    let r = call(tools, args).unwrap();
    assert!(r.to_string().len() <= CHECK_BYTES, "{r}");
    // `pass` is every rule's `ok`, and a failed rule has its fix.
    let rules = r["rules"].as_array().unwrap();
    assert_eq!(r["pass"], rules.iter().all(|x| x["ok"] == true), "{r}");
    for x in rules {
        assert_eq!(x["ok"] == false, x.get("fix").is_some(), "{x}");
        assert!(
            !x["message"].as_str().unwrap().contains(".mp4"),
            "no file names: {x}"
        );
    }
    r
}

fn rule<'a>(r: &'a Value, id: &str) -> &'a Value {
    r["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == id)
        .unwrap_or_else(|| panic!("no rule {id}: {r}"))
}

fn ids(r: &Value) -> Vec<&str> {
    r["rules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["id"].as_str().unwrap())
        .collect()
}

#[test]
fn a_tagged_ambix_clip_passes_youtube_360_and_archive() {
    let d = TempDir::new("ambix");
    let file = d.clip(Spec {
        audio: Audio::AmbiX {
            azimuth: 90,
            elevation: 0,
        },
        spherical: true,
        ..spec("t-ambix", 256, 128)
    });
    let tools = d.tools();
    let r = check(&tools, &file, Some("youtube_360"));
    assert_eq!(r["pass"], true, "{r}");
    assert_eq!(r["target"], "youtube_360");
    assert_eq!(
        ids(&r),
        [
            "readable",
            "projection_fits_picture",
            "spatial_audio_fits",
            "spherical_metadata",
            "equirect",
            "container",
            "video_codec",
            "progressive",
            "spatial_audio_youtube",
            "one_audio_track"
        ]
    );
    assert_eq!(
        rule(&r, "spatial_audio_fits")["message"],
        "1st order ambiX in 4 channels"
    );
    assert_eq!(
        r["advice"],
        json!([]),
        "H.264, 4:2:0, AAC-LC, 48 kHz, 30 fps"
    );
    assert_eq!(r["warnings"], json!([]));

    let r = check(&tools, &file, Some("archive"));
    assert_eq!(r["pass"], true, "{r}");
    let r = check(&tools, &file, None);
    assert_eq!(r["target"], Value::Null);
    assert_eq!(
        ids(&r),
        ["readable", "projection_fits_picture", "spatial_audio_fits"]
    );
}

#[test]
fn a_2_1_picture_tagged_top_bottom_fails_and_mono_fits() {
    let d = TempDir::new("tb");
    let flat = d.clip(spec("t-flat", 256, 128));
    let tb = d.inject(
        &flat,
        "t-tb.mp4",
        [
            write::st3d(StereoMode::TopBottom),
            write::sv3d_equirect("t"),
        ]
        .concat(),
        Vec::new(),
    );
    let r = check(&d.tools(), &tb, None);
    let fits = rule(&r, "projection_fits_picture");
    assert_eq!(fits["ok"], false, "{r}");
    assert_eq!(
        fits["message"],
        "the picture is 256x128 (2:1), but top-bottom stereo equirect is 2:1 per eye"
    );
    assert!(fits["fix"].as_str().unwrap().contains("mono"), "{fits}");
    // Tagged left-right, a 4:1 picture fits.
    let wide = d.clip(spec("t-wide", 512, 128));
    let lr = d.inject(
        &wide,
        "t-lr.mp4",
        [
            write::st3d(StereoMode::LeftRight),
            write::sv3d_equirect("t"),
        ]
        .concat(),
        Vec::new(),
    );
    let r = check(&d.tools(), &lr, Some("youtube_360"));
    assert_eq!(rule(&r, "projection_fits_picture")["ok"], true, "{r}");
}

#[test]
fn sa3d_on_stereo_audio_fails_its_channel_count() {
    let d = TempDir::new("sa3d");
    let stereo = d.clip(Spec {
        audio: Audio::Stereo,
        spherical: true,
        ..spec("t-stereo", 256, 128)
    });
    let bad = d.inject(
        &stereo,
        "t-sa3d.mp4",
        Vec::new(),
        write::sa3d_first_order_ambix(),
    );
    let r = check(&d.tools(), &bad, Some("youtube_360"));
    let fits = rule(&r, "spatial_audio_fits");
    assert_eq!(fits["ok"], false, "{r}");
    assert_eq!(
        fits["message"],
        "SA3D says 1st order ambiX, 4 channels, but the track has 2"
    );
    assert_eq!(rule(&r, "spatial_audio_youtube")["ok"], false);
    assert_eq!(r["pass"], false);

    // Head-locked stereo wants six channels, so four fail.
    let four = d.clip(Spec {
        audio: Audio::AmbiX {
            azimuth: 0,
            elevation: 0,
        },
        ..spec("t-four", 256, 128)
    });
    let head = d.inject(&four, "t-head.mp4", Vec::new(), write::sa3d_ambix(1, true));
    let r = check(&d.tools(), &head, None);
    assert_eq!(
        rule(&r, "spatial_audio_fits")["message"],
        "SA3D says 1st order ambiX with head-locked stereo, 6 channels, but the track has 4"
    );
}

#[test]
fn an_untagged_2_1_clip_gets_the_metadata_fix() {
    let d = TempDir::new("untagged");
    let file = d.clip(spec("t-untagged", 256, 128));
    let tools = d.tools();
    let r = check(&tools, &file, Some("youtube_360"));
    let sph = rule(&r, "spherical_metadata");
    assert_eq!(sph["ok"], false);
    assert!(sph["fix"].as_str().unwrap().contains("sv3d"), "{sph}");
    // Not equirect without metadata: the rule isn't there.
    assert!(!ids(&r).contains(&"equirect"));
    let r = check(&tools, &file, Some("archive"));
    assert_eq!(r["pass"], true);
    assert_eq!(r["advice"][0]["id"], "spherical_metadata", "{r}");
}

#[test]
fn a_cubemap_has_its_shape_checked_and_fails_youtube() {
    let d = TempDir::new("cubemap");
    let cube = Projection::Cubemap {
        layout: 0,
        padding: 0,
    };
    let tools = d.tools();
    let three_two = d.clip(spec("t-32", 384, 256));
    let file = d.inject(
        &three_two,
        "t-cube.mp4",
        write::sv3d("t", &cube).unwrap(),
        Vec::new(),
    );
    let r = check(&tools, &file, Some("youtube_360"));
    assert_eq!(rule(&r, "projection_fits_picture")["ok"], true, "{r}");
    let eq = rule(&r, "equirect");
    assert_eq!(eq["ok"], false);
    assert!(eq["message"].as_str().unwrap().contains("cubemap"));
    let two_one = d.clip(spec("t-21", 256, 128));
    let file = d.inject(
        &two_one,
        "t-cube21.mp4",
        write::sv3d("t", &cube).unwrap(),
        Vec::new(),
    );
    let r = check(&tools, &file, None);
    assert_eq!(rule(&r, "projection_fits_picture")["ok"], false, "{r}");
}

#[test]
fn bounds_change_the_shape_an_equirect_must_have() {
    let d = TempDir::new("bounds");
    // Half the sphere's height cropped away: 4:1.
    let half = Projection::Equirect {
        top: 1 << 30,
        bottom: 1 << 30,
        left: 0,
        right: 0,
    };
    let tools = d.tools();
    for (w, h, ok) in [(512, 128, true), (256, 128, false)] {
        let src = d.clip(spec(&format!("t-{w}"), w, h));
        let file = d.inject(
            &src,
            &format!("t-b{w}.mp4"),
            write::sv3d("t", &half).unwrap(),
            Vec::new(),
        );
        let r = check(&tools, &file, None);
        assert_eq!(
            rule(&r, "projection_fits_picture")["ok"],
            ok,
            "{w}x{h}: {r}"
        );
    }
}

#[test]
fn matroska_fails_youtube_s_container_rule_but_keeps_its_projection() {
    let d = TempDir::new("mkv");
    let mp4 = d.clip(Spec {
        spherical: true,
        ..spec("t-mkv", 256, 128)
    });
    let mkv = media::remux_to_mkv(&mp4, &d.0).unwrap();
    let r = check(&d.tools(), &mkv, Some("youtube_360"));
    assert_eq!(rule(&r, "spherical_metadata")["ok"], true, "{r}");
    assert_eq!(rule(&r, "projection_fits_picture")["ok"], true);
    let c = rule(&r, "container");
    assert_eq!(c["ok"], false);
    assert!(c["fix"].as_str().unwrap().contains("MP4"), "{c}");
    assert_eq!(
        rule(&r, "readable")["message"],
        "nothing is cut short (in Matroska, only its length is checked)"
    );
}

#[test]
fn flat_targets_check_the_shape_and_the_metadata() {
    let d = TempDir::new("flat");
    let tools = d.tools();
    let wide = d.clip(spec("t-169", 320, 180));
    let r = check(&tools, &wide, Some("flat_16_9"));
    assert_eq!(r["pass"], true, "{r}");
    assert_eq!(
        ids(&r),
        ["readable", "not_spherical", "aspect", "square_pixels"]
    );
    let r = check(&tools, &wide, Some("vertical"));
    assert_eq!(rule(&r, "aspect")["ok"], false);
    assert_eq!(
        rule(&r, "aspect")["message"],
        "it is shown at 16:9, not 9:16"
    );
    let tall = d.clip(spec("t-916", 180, 320));
    assert_eq!(check(&tools, &tall, Some("vertical"))["pass"], true);
    let sphere = d.clip(Spec {
        spherical: true,
        ..spec("t-sph", 256, 128)
    });
    let r = check(&tools, &sphere, Some("flat_16_9"));
    assert_eq!(rule(&r, "not_spherical")["ok"], false, "{r}");
    assert_eq!(rule(&r, "aspect")["ok"], false);
}

#[test]
fn a_cut_file_fails_readable_rather_than_the_call() {
    let d = TempDir::new("cut");
    // The bad files break its audio and its projection too.
    let good = d.clip(Spec {
        audio: Audio::Stereo,
        spherical: true,
        ..spec("t-good", 256, 128)
    });
    let tools = d.tools();
    let bad = media::write_bad_files(&good, &d.0).unwrap();
    let mut failed = 0;
    for file in &bad {
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        match call(&tools, json!({"file": file, "target": "archive"})) {
            Ok(r) => {
                assert!(r.to_string().len() <= CHECK_BYTES, "{name}: {r}");
                if name.contains("trunc") {
                    assert_eq!(r["pass"], false, "{name}: {r}");
                    let read = rule(&r, "readable");
                    assert_eq!(read["ok"], false, "{name}: {r}");
                    assert!(
                        read["message"].as_str().unwrap().contains("cut short"),
                        "{name}: {read}"
                    );
                    failed += 1;
                }
            }
            // A file that isn't media at all is the call's error.
            Err(e) => assert_eq!(e.code, codes::UNSUPPORTED_CONTAINER, "{name}: {e:?}"),
        }
    }
    assert!(failed >= 3, "the truncated files: {failed}");
}

#[test]
fn an_insv_without_its_trailer_fails_archive() {
    let d = TempDir::new("insv");
    let clip = d.clip(spec("t-insv", 256, 128));
    let insv = d.0.join("VID_20261030_000000_00_001.insv");
    std::fs::copy(&clip, &insv).unwrap();
    let r = check(&d.tools(), &insv, Some("archive"));
    let cam = rule(&r, "camera_metadata");
    assert_eq!(cam["ok"], false, "{r}");
    assert!(cam["message"].as_str().unwrap().contains("trailer"));
    assert_eq!(r["pass"], false);
}

/// What `check` (YouTube 360's `spherical_metadata` rule, its message
/// and fix) and `still::equirect_doubt` say of the camera's file at
/// `file`: the doubt's words are those `frame --stream N` refuses a
/// calibrated file with (`still::INSTA360_PAIR`'s doc says which callers
/// give them).
fn said_of(tools: &Spherecut, file: &Path) -> String {
    let r = check(tools, file, Some("youtube_360"));
    let rule = rule(&r, "spherical_metadata");
    assert_eq!(rule["ok"], false, "{r}");
    let stop = still::Stop::of(&StopSource::new());
    let src = spherecut_media::Source::path(file);
    let report = still::probe_report(src, &stop).unwrap();
    let opts = still::Options {
        equirect: true,
        ..still::Options::default()
    };
    let probed = still::probed(report, &opts, &stop, &mut Vec::new()).unwrap();
    let doubt = still::equirect_doubt(&probed).expect("a doubt");
    format!("{} | {} | {doubt}", rule["message"], rule["fix"])
}

/// Whether `said` points to frame and look, which stitch the file, and to
/// a project of it.
fn points_to_frame_and_look(said: &str) -> Result<(), String> {
    for words in ["frame and look stitch it", "project create"] {
        if !said.contains(words) {
            return Err(format!("no {words:?} in {said:?}"));
        }
    }
    Ok(())
}

/// Whether `said` says the file has no calibration and is shown as its
/// lenses.
fn says_no_calibration(said: &str) -> Result<(), String> {
    match said.matches("no calibration: shown as its lenses").count() {
        2 => Ok(()),
        n => Err(format!("{n} of 2 say \"no calibration\" in {said:?}")),
    }
}

/// Whether `said` holds none of M1's words for a camera's file, which
/// called it unstitched and sent it elsewhere to be stitched.
fn no_m1_words(said: &str) -> Result<(), String> {
    for words in [
        "stitch it to equirect first",
        "stitching arrives in M3",
        "unstitched",
    ] {
        if said.contains(words) {
            return Err(format!("{words:?} in {said:?}"));
        }
    }
    Ok(())
}

/// `check` on an `.insv` points the agent to `frame` and `look`, which
/// stitch it: the `spherical_metadata` rule and `equirect_doubt` name
/// both, and `project create`, for `InsvSpec::small()`'s file, whose
/// calibration reads, and say "no calibration: shown as its lenses" for
/// one with none (`InsvFault::NoCalibration`). Neither says M1's words,
/// "stitch it to equirect first" or "stitching arrives in M3". The
/// controls: the uncalibrated file isn't pointed to the stitch, the
/// calibrated one doesn't say "no calibration", and M1's words fail
/// their check.
#[test]
fn an_insv_is_pointed_to_frame_and_look() {
    let began = Instant::now();
    let d = TempDir::new("insv-pair");
    let [small, uncalibrated] = std::thread::scope(|s| {
        [None, Some(InsvFault::NoCalibration)]
            .map(|fault| {
                let dir = d.0.join(format!("{fault:?}"));
                s.spawn(move || {
                    let spec = InsvSpec {
                        frames: 2,
                        fault,
                        ..InsvSpec::small()
                    };
                    write_insv(&spec, &dir).unwrap().master
                })
            })
            .map(|h| h.join().unwrap())
    });
    let tools = d.tools();
    let [small, uncalibrated] = [&small, &uncalibrated].map(|f| said_of(&tools, f));
    points_to_frame_and_look(&small).unwrap();
    says_no_calibration(&uncalibrated).unwrap();
    for said in [&small, &uncalibrated] {
        no_m1_words(said).unwrap();
    }
    must_fail(
        "the uncalibrated file, pointed to the stitch",
        points_to_frame_and_look(&uncalibrated),
    );
    must_fail(
        "the calibrated file, without calibration",
        says_no_calibration(&small),
    );
    must_fail(
        "M1's words",
        no_m1_words(
            "it is the camera's own unstitched recording, with no spherical metadata | stitch \
             it to equirect first (the camera maker's app does, and tags it)",
        ),
    );
    eprintln!(
        "an_insv_is_pointed_to_frame_and_look: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// The most rules a synthetic file fails at once stay under
/// `CHECK_BYTES` (a1-plan section 6.4): HEVC 4:2:2 tagged top-bottom on
/// a 2:1 picture at 15 fps, head-locked SA3D on 44.1 kHz stereo.
#[test]
fn the_worst_file_fits() {
    let d = TempDir::new("worst");
    let src = d.clip(Spec {
        codec: Codec::Hevc,
        chroma: spherecut_synth::yuv::Chroma::Yuv422,
        rate: spherecut_core::FrameRate::new(spherecut_core::Rational::from_integer(15)).unwrap(),
        audio: Audio::Stereo,
        sample_rate: 44_100,
        ..spec("t-worst", 256, 128)
    });
    let file = d.inject(
        &src,
        "t-worst-tagged.mp4",
        [
            write::st3d(StereoMode::TopBottom),
            write::sv3d_equirect("t"),
        ]
        .concat(),
        write::sa3d_ambix(1, true),
    );
    let r = check(&d.tools(), &file, Some("youtube_360"));
    assert_eq!(r["pass"], false);
    let failed = r["rules"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["ok"] == false)
        .count();
    assert!(failed >= 3, "{r}");
    assert!(r["advice"].as_array().unwrap().len() >= 3, "{r}");
    let bytes = r.to_string().len();
    assert!(bytes <= CHECK_BYTES, "{bytes}: {r}");
}

#[test]
fn errors_name_their_argument() {
    let d = TempDir::new("errors");
    let tools = d.tools();
    let e = call(&tools, json!({"file": d.0.join("none.mp4")})).unwrap_err();
    assert_eq!(e.code, codes::NOT_FOUND);
    assert_eq!(e.argument.as_deref(), Some("file"));
    let e = call(&tools, json!({"file": "a.mp4", "target": "tiktok"})).unwrap_err();
    assert_eq!(e.code, codes::BAD_ARGUMENT);
    assert_eq!(e.argument.as_deref(), Some("target"));
}

/// Whether `said` gives the table's refusal `why` with words of its
/// own: it quotes the refusal, says the file is shown as its lenses, and
/// says neither that frame and look stitch it nor that it has no
/// calibration.
fn says_refused(said: &str, why: &str) -> Result<(), String> {
    if !said.contains(why) {
        return Err(format!("no {why:?} in {said:?}"));
    }
    if !said.contains("shown as its lenses") {
        return Err(format!("not shown as its lenses in {said:?}"));
    }
    for words in ["stitch it", "project create makes", "no calibration"] {
        if said.contains(words) {
            return Err(format!("{words:?} in {said:?}"));
        }
    }
    Ok(())
}

/// A file of a camera the table refuses to stitch isn't called
/// stitchable by check, nor pointed to frame and look for a stitch (M3
/// plan amendment 10's Handed on).
///
/// `InsvSpec::small()`'s file under the field 2 of the table's refused
/// row (`known::REFUSED_FIELD_2`), whose calibration reads. Its pair
/// doesn't read as one a stitch takes (`still::pair_reads`); check's
/// `spherical_metadata` rule and `still::equirect_doubt` each give the
/// table's refusal (`Known::refusal`) and say that it is shown as its
/// lenses, and neither says that frame and look stitch it nor "no
/// calibration", which it has. `project create` of it, first, says
/// neither either. What create makes of it is media's `camera_source`'s
/// two-lens source, which M3.10 and M3.11 decide on, so it is printed
/// and held to nothing, as is what check says of that project.
///
/// Controls: the same file under the X5's own field 2, which is pointed
/// to frame and look; each of the refused file's three answers held to
/// the stitchable file's check; and the create of a file with no
/// calibration (`InsvFault::NoCalibration`), which says so.
#[test]
fn a_refused_camera_isnt_called_stitchable() {
    let began = Instant::now();
    let d = TempDir::new("refused");
    let [refused, small, uncalibrated] = std::thread::scope(|s| {
        [
            ("refused", Some(known::REFUSED_FIELD_2), None),
            ("small", None, None),
            ("uncalibrated", None, Some(InsvFault::NoCalibration)),
        ]
        .map(|(name, model, fault)| {
            let dir = d.0.join(name);
            s.spawn(move || {
                let mut spec = InsvSpec {
                    frames: 2,
                    fault,
                    ..InsvSpec::small()
                };
                if let Some(model) = model {
                    let named = spec.records.metadata.iter_mut().find(|f| f.number == 2);
                    *named.unwrap() = Field::string(2, model);
                }
                write_insv(&spec, &dir).unwrap().master
            })
        })
        .map(|h| h.join().unwrap())
    });
    let why = known::lookup(known::REFUSED_FIELD_2, "")
        .refusal()
        .expect("the row refuses");
    must_fail(
        "the X5's row, refusing",
        known::lookup("Insta360 X5", "").refusal().ok_or(()),
    );
    let reads = |file: &Path| {
        let stop = still::Stop::of(&StopSource::new());
        let report = still::probe_report(spherecut_media::Source::path(file), &stop).unwrap();
        assert!(report.camera_file.lenses.is_some() && report.camera_file.geometry.is_some());
        match still::pair_reads(&report) {
            true => Ok(()),
            false => Err("the pair doesn't read as one a stitch takes"),
        }
    };
    reads(&small).unwrap();
    must_fail(
        "a refused camera's pair, read as stitchable",
        reads(&refused),
    );

    // project create, first: nothing it returns calls the file stitched
    // by frame and look, or says it has no calibration.
    let tools = Spherecut::new(Roots::new(std::slice::from_ref(&d.0), Some(&d.0)).unwrap());
    let create = |name: &str, media: &Path| {
        let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
        let args = json!({"file": d.0.join(name), "create": {"media": media}});
        tools.call("project", args, &cx).unwrap().result
    };
    let quiet = |r: &Value| -> Result<(), String> {
        let said = r.to_string();
        for words in ["frame and look stitch it", "no calibration"] {
            if said.contains(words) {
                return Err(format!("{words:?} in {said}"));
            }
        }
        Ok(())
    };
    let made = create("refused.spherecut", &refused);
    quiet(&made).unwrap();
    must_fail(
        "a file with no calibration, made quietly",
        quiet(&create("uncalibrated.spherecut", &uncalibrated)),
    );
    let r = create("small.spherecut", &small);
    assert_eq!(r["media"][0]["source"]["kind"], "dual_fisheye", "{r}");
    // What check says of the refused file's project: refused
    // `not_equirect` in the table's words, the media named by id, which
    // tests/project.rs's a_refused_cameras_project_is_refused_in_the_tables_words
    // holds; printed beside what create made.
    let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
    let project = json!({"project": d.0.join("refused.spherecut")});
    let of_project = match tools.call("check", project, &cx) {
        Ok(o) => o.result.to_string(),
        Err(e) => format!("{}: {} ({:?})", e.code, e.message, e.next),
    };

    // check, and the doubt of a caller that takes the file as one stream.
    let said = said_of(&tools, &refused);
    assert_eq!(said.matches(&why).count(), 2, "{said}");
    says_refused(&said, &why).unwrap();
    no_m1_words(&said).unwrap();
    must_fail(
        "a refused camera's file, pointed to frame and look",
        points_to_frame_and_look(&said),
    );
    let stitchable = said_of(&tools, &small);
    points_to_frame_and_look(&stitchable).unwrap();
    must_fail(
        "the X5's own file, refused",
        says_refused(&stitchable, &why),
    );
    eprintln!(
        "a_refused_camera_isnt_called_stitchable: {:.3} s; check and the doubt say {said:?}; \
         project create made {} with the warnings {}; check of that project: {of_project}",
        began.elapsed().as_secs_f64(),
        made["media"][0]["source"],
        made["warnings"],
    );
}

/// check of a dual-fisheye project stitched by a provisional geometry
/// advises `provisional_geometry` (M3 plan 11.4, amendment 9): `project
/// create` of `InsvSpec::small()`'s file (two frames), whose source the
/// X5's row gives a provisional geometry, read from the project's source
/// and never assumed. The advice is `geometry_advice`'s words for that
/// source, the media named by id (F051). Control: the same project with
/// its stored geometry's status `User`, the source rewritten through
/// core's project file and saved, whose check gives no such advice.
#[test]
fn check_of_a_provisional_pair_project_advises_provisional_geometry() {
    let began = Instant::now();
    let d = TempDir::new("provisional");
    let spec = InsvSpec {
        frames: 2,
        ..InsvSpec::small()
    };
    let file = write_insv(&spec, &d.0.join("small")).unwrap().master;
    let tools = Spherecut::new(Roots::new(std::slice::from_ref(&d.0), Some(&d.0)).unwrap());
    let call = |tool: &str, args: Value| {
        let cx = CallCx::standalone(Instant::now() + Duration::from_secs(50));
        tools
            .call(tool, args.clone(), &cx)
            .unwrap_or_else(|e| panic!("{tool} {args}: {e:?}"))
            .result
    };
    let path = d.0.join("small.spherecut");
    call("project", json!({"file": path, "create": {"media": file}}));
    let project = file::load(&path).unwrap();
    let media = project.media()[0].clone();
    let Source::DualFisheye(source) = &media.source else {
        panic!("{:?}", media.source);
    };
    assert_eq!(
        source.geometry.status,
        Status::Provisional,
        "the X5 row's status, as project create stored it"
    );
    let mut words =
        "the project's media 1 is stitched by a provisional lens geometry, which its seam may show"
            .to_owned();
    let superseded = spherecut_media::project::superseded_by_table(source);
    if let Some(s) = &superseded {
        let now = match s.status {
            Status::Settled => "a settled one",
            _ => "a different guess",
        };
        words.push_str(&format!(
            "; Spherecut's table of cameras now has {now} ({}), which the project takes only by \
             an edit",
            s.evidence
        ));
    }
    // The advice `provisional_geometry` in those words, once.
    let advises = |checked: &Value| -> Result<(), String> {
        let found: Vec<&Value> = checked["advice"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["id"] == "provisional_geometry")
            .collect();
        match found.as_slice() {
            [a] if a["message"] == words.as_str() => Ok(()),
            other => Err(format!("{other:?} in {checked}")),
        }
    };
    let checked = call("check", json!({"project": path}));
    advises(&checked).unwrap();

    // The same source, the user's.
    let mut users = project.clone();
    let mine = DualFisheye {
        geometry: Geometry {
            status: Status::User,
            ..source.geometry.clone()
        },
        ..(**source).clone()
    };
    users
        .apply(&[Edit::SetSource {
            media: media.id,
            source: Source::DualFisheye(Box::new(mine)),
        }])
        .unwrap();
    let user = d.0.join("user.spherecut");
    file::save(&users, &user).unwrap();
    let theirs = call("check", json!({"project": user}));
    must_fail("the user's geometry", advises(&theirs));
    eprintln!(
        "check_of_a_provisional_pair_project_advises_provisional_geometry: {:.3} s; superseded: \
         {}; the advice {}",
        began.elapsed().as_secs_f64(),
        superseded.is_some(),
        checked["advice"]
    );
}
