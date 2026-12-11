//! A camera file's project media (M3 plan 11.4 and 11.5): media's
//! `camera_source` of synth's two-lens files, the superseded-geometry
//! check against the built-in table, and the export and viewer fixture,
//! a `set_source` and a `set_stitch` on the rung-3 file.
//!
//! Each file is written once a binary, into a folder of this binary's
//! kept for the run, which a later run removes once this one has ended
//! (as agent's `rung3.rs` does), and each write prints its time. The
//! fixture's rung-3 file is the one the first three tests read too, so
//! the suite codes one file: the others are it cut before its trailer,
//! or with another trailer appended.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use glam::{DQuat, DVec3};
use spherecut_boundary::sphere_rig;
use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{
    Metadata, Stitching, known, parse_metadata, read_record, read_trailer, stitching,
};
use spherecut_core::StopToken;
use spherecut_core::project::{
    AnyKeys, DualFisheye, Ease, Edit, Gains, INITIAL_VIEW, Key, KeyId, Media, Orient, Orientation,
    Project, RawStrings, Source, gains_basis,
};
use spherecut_core::time::Time;
use spherecut_core::video::VideoPlanes;
use spherecut_media::backend::{FfmpegBackend, MediaBackend, NextFrame, VideoFrame, VideoRequest};
use spherecut_media::probe::{ProbeReport, probe};
use spherecut_media::project::{
    Superseded, camera_source, project_media, superseded, superseded_by_table, table_geometry,
    trailer_source,
};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::rig::{Binding, Generation, Geometry, Rig, Status, Tune};
use spherecut_synth::insv::{InsvFault, InsvSpec, Records, Value, append_trailer, write_insv};
use spherecut_synth::lens::{X5_LIKE_SIDE, x5_like};
use spherecut_synth::project::{
    PLANTED_EVIDENCE, PLANTED_GEOMETRY, STITCH, StitchFixture, fixture_tune, moving_spec,
    near_spec, planted_geometry, stitch_fixture, stitch_fixture_of, truth_tune, x5_row_spec,
};
use spherecut_synth::rung;
use spherecut_testkit::control::{at_least, at_most, must_fail};

/// The evidence of the X5's row in the table of cameras, as M3.6's fit
/// left it.
const X5_EVIDENCE: &str = "On stand-in clips, a wall and a turn: the lenses stitch; the lens \
                           order is indistinguishable at the seam; the V6 reading, the lens \
                           angles, V3 or V6, the translation and up and down are open. \
                           Provisional until takes 14 and 15. docs/research/m3/fit-clip8.md";

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the suite has run. The tests run side by side, so none of
/// them can time the rest: the last line printed is the suite's time.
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
            "{}: {:.3} s; the suite {suite:.3} s so far",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

// The files.

/// The name of a run's folder, before the id of its process.
const RUN: &str = "synth-project-";

/// A folder of this test binary's, kept for the run. The folders of
/// runs that have ended go first, so that they don't pile up.
fn tmp() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        sweep(root);
        let d = root.join(format!("{RUN}{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

/// Removes each folder in `root` named [`RUN`] and the id of a process
/// that is no longer running: a run that has ended, whose files no test
/// will read again.
fn sweep(root: &Path) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let pid = name
            .to_str()
            .and_then(|n| n.strip_prefix(RUN))
            .and_then(|p| p.parse::<u32>().ok());
        if let Some(pid) = pid
            && !Path::new(&format!("/proc/{pid}")).exists()
        {
            std::fs::remove_dir_all(e.path()).ok();
        }
    }
}

/// `make`'s result, printing how long it took to write `what`.
fn written<T>(what: &str, make: impl FnOnce() -> T) -> T {
    let began = Instant::now();
    let out = make();
    eprintln!("wrote {what} in {:.3} s", began.elapsed().as_secs_f64());
    out
}

/// 11.5's fixture, of rung 3's file: 8 lossless frames of 2 × 768².
fn fixture() -> &'static StitchFixture {
    static FIXTURE: OnceLock<StitchFixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        written("the fixture (rung 3's file)", || {
            stitch_fixture(&tmp().join("fixture")).unwrap()
        })
    })
}

/// The fixture's file.
fn rung3_file() -> &'static Path {
    &fixture().files.master
}

/// The fixture's file cut before its trailer: its two lens tracks and
/// its audio, a plain MP4.
fn plain_file() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let f = fixture();
        written("plain", || {
            // The `inst` box starts 8 bytes, its header, before the
            // trailer's payload.
            let mp4 = f.files.layout.payload_start - 8;
            let bytes = std::fs::read(&f.files.master).unwrap();
            let dir = tmp().join("plain");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("plain.mp4");
            std::fs::write(&path, &bytes[..mp4 as usize]).unwrap();
            path
        })
    })
}

/// [`plain_file`] with `records` and `fault` appended as its trailer, in
/// `folder`, under the fixture's file's name: rung 3's file but for its
/// trailer, written with no coding.
fn retrailered(folder: &str, records: &Records, fault: Option<InsvFault>) -> PathBuf {
    let bare = plain_file();
    written(folder, || {
        let dir = tmp().join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(&fixture().spec.name);
        append_trailer(bare, &path, records, fault).unwrap();
        path
    })
}

/// Rung 3's file with no calibration (`InsvFault::NoCalibration`).
fn uncalibrated_file() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        retrailered(
            "no-calibration",
            &fixture().spec.records,
            Some(InsvFault::NoCalibration),
        )
    })
}

/// `s` with the digit after its last decimal point one more, or 8 for a
/// 9: a number of the string changed in its fraction, so the string
/// still parses.
fn a_digit_off(s: &str) -> String {
    let mut b = s.as_bytes().to_vec();
    let at = s.rfind('.').unwrap() + 1;
    assert!(b[at].is_ascii_digit(), "{s}");
    b[at] = if b[at] == b'9' { b'8' } else { b[at] + 1 };
    String::from_utf8(b).unwrap()
}

/// Rung 3's file with its V3 string, the one it holds and the camera
/// uses, a digit off: the working string (field 54) and its original
/// (56) alike.
fn digit_off_file() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let mut records = fixture().spec.records.clone();
        let mut changed = 0;
        for f in &mut records.metadata {
            if let (54 | 56, Value::Bytes(b)) = (f.number, &mut f.value) {
                *b = a_digit_off(std::str::from_utf8(b).unwrap()).into_bytes();
                changed += 1;
            }
        }
        assert_eq!(changed, 2);
        retrailered("digit-off", &records, None)
    })
}

/// Rung 3's file with field 27's offset, which a stitch doesn't read
/// (U13), at (32, 16) in place of the (0, 0) synth writes.
fn offset_file() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let mut records = fixture().spec.records.clone();
        let window = records
            .metadata
            .iter_mut()
            .find(|f| f.number == 27)
            .unwrap();
        let Value::Message(items) = &mut window.value else {
            panic!("{window:?}");
        };
        let mut changed = 0;
        for item in items {
            let to = match item.number {
                5 => 32,
                6 => 16,
                _ => continue,
            };
            item.value = Value::Varint(to);
            changed += 1;
        }
        assert_eq!(changed, 2);
        retrailered("offset", &records, None)
    })
}

// Reading them.

/// `path`'s source, as `camera_source` gives it after probe.
fn source_of(path: &Path) -> SourceOf {
    let report = probe(path).unwrap();
    (
        camera_source(spherecut_media::Source::path(path), &report),
        report,
    )
}

/// `path`'s trailer's metadata, read through the camera crate alone.
fn metadata(path: &Path) -> Metadata {
    let mut f = File::open(path).unwrap();
    let len = f.metadata().unwrap().len();
    let trailer = read_trailer(&mut f, len).unwrap().unwrap();
    let bytes = read_record(&mut f, &trailer, 1, MAX_METADATA)
        .unwrap()
        .unwrap();
    parse_metadata(&bytes).unwrap()
}

/// What `path`'s trailer gives a stitch, through the camera crate alone.
fn stitching_of(path: &Path) -> Stitching {
    stitching(&metadata(path)).unwrap().unwrap()
}

/// `path`'s media as `project_media` makes it, of the stream of its
/// first lens track, or its best video stream.
fn media_of(path: &Path, report: &ProbeReport) -> Media {
    let request = VideoRequest {
        stream: report.camera_file.lenses.as_ref().map(|l| l.tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(path, &request)
        .unwrap()
        .info()
        .clone();
    project_media(spherecut_media::Source::path(path), path, &info).unwrap()
}

/// What `source_of` gives.
type SourceOf = (Result<Option<DualFisheye>, String>, ProbeReport);

/// `path`'s media as an agent's `project create` makes it, from what
/// `source_of` gave for it: `media_of`, with `camera_source`'s source
/// when it gives one.
fn created(path: &Path, (source, report): &SourceOf) -> Media {
    let mut media = media_of(path, report);
    if let Ok(Some(d)) = source {
        media.source = Source::DualFisheye(Box::new(d.clone()));
    }
    media
}

/// The dual-fisheye source of `p`'s one clip's media.
fn fisheye(p: &Project) -> &DualFisheye {
    match &p.media_by_id(p.the_clip().media).unwrap().source {
        Source::DualFisheye(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Whether two values are equal, saying both when they aren't: a check
/// a control can hand to `must_fail`.
fn same<T: PartialEq + std::fmt::Debug>(got: &T, want: &T) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("{got:?} against {want:?}"))
    }
}

/// Whether two rigs are equal, saying which lenses differ.
fn same_rigs(got: &Rig, want: &Rig) -> Result<(), String> {
    if got == want {
        return Ok(());
    }
    let lenses: Vec<usize> = (0..2)
        .filter(|&b| got.lenses[b] != want.lenses[b])
        .collect();
    Err(format!("lenses {lenses:?} differ, or the seam's numbers"))
}

// The tests.

/// `camera_source` of a synthetic X5 file gives its tracks, its camera as
/// the metadata names it, the table's geometry and the trailer's hash, and
/// a snapshot whose calibration is the trailer's, field for field, from
/// which `rig()` builds, with field 27's offset beside it; the media
/// `project_media` makes of the file is of its first lens track. Control:
/// a file whose V3 string, the one it holds, differs in one digit hashes
/// otherwise, read unchecked (`trailer_source`): the digit is the tenths
/// of lens 1's last distortion term, which draws its frame inside 90°,
/// so `camera_source` refuses it at the default tune with `validate`'s
/// words (the M3.9 review's R7).
#[test]
fn a_camera_file_makes_a_dual_fisheye_media() {
    let _time = timed("a_camera_file_makes_a_dual_fisheye_media");
    let control = std::thread::spawn(digit_off_file);
    let offset = std::thread::spawn(offset_file);
    let path = rung3_file();
    let (source, report) = source_of(path);
    let d = source.unwrap().unwrap();
    let lenses = report.camera_file.lenses.as_ref().unwrap();
    assert_eq!(d.tracks.map(|t| t as usize), lenses.tracks);
    assert_eq!(d.front_track, 0);
    assert_eq!(media_of(path, &report).video.stream, d.tracks[0]);
    assert_eq!(
        (&d.tune, &d.gains, &d.profile),
        (&Tune::default(), &Gains::Off {}, &None)
    );
    let meta = metadata(path);
    let camera = report.camera.as_ref().unwrap();
    assert_eq!(d.camera.make.as_deref(), Some("Insta360"));
    assert_eq!(d.camera.make, camera.vendor);
    assert_eq!(
        (&d.camera.model, &d.camera.firmware, &d.camera.serial),
        (&meta.model, &meta.firmware, &meta.serial)
    );
    assert_eq!(
        (
            d.camera.model.as_deref(),
            d.camera.firmware.as_deref(),
            d.camera.serial.as_deref()
        ),
        (
            Some("Insta360 X5"),
            Some("v1.1.22_build1"),
            Some("SYNTH00001")
        )
    );

    // The table's geometry, read by the generation field 136 names: V3,
    // the one string synth's files hold.
    let mut table = known::lookup("Insta360 X5", "v1.1.22_build1").geometry;
    table.generation = Generation::V3;
    assert_eq!(d.geometry, table);
    assert_eq!(
        (d.geometry.status, d.geometry.evidence.as_str()),
        (Status::Provisional, X5_EVIDENCE)
    );

    // The snapshot: the strings as stored, their hash as probe printed
    // it, and the calibration the trailer gives, field for field.
    let s = &d.calibration;
    let strings = &meta.calib;
    assert_eq!(
        s.raw,
        RawStrings {
            v1: strings.v1.working.clone(),
            v2: strings.v2.working.clone(),
            v3: strings.v3.working.clone(),
            v6: strings.v6.working.clone(),
        }
    );
    assert!(s.raw.v3.is_some() && s.raw.v6.is_none());
    let probed = report.camera_file.calibration.as_ref().unwrap();
    assert_eq!(s.hash, probed.hash);
    assert_eq!(s.hash, s.raw.hash());
    assert_eq!(s.canvas, probed.canvas);
    let window = probed.window.as_ref().unwrap();
    assert_eq!(s.window, window.dst);
    assert_eq!((s.window_offset, window.offset), ([0, 0], [0, 0]));
    let entry = stitching_of(path);
    assert_eq!(s.calibration(), entry.calibration);
    assert_eq!(s.canvas, [2 * entry.calibration.src, entry.calibration.src]);
    assert!(s.v3.is_some() && s.v6.is_none());
    d.rig([768; 2]).unwrap();

    // Field 27's offset, as probe prints it, kept beside a calibration it
    // doesn't move (U13).
    let (shifted, shifted_report) = source_of(offset.join().unwrap());
    let shifted = shifted.unwrap().unwrap();
    let probed = shifted_report.camera_file.calibration.as_ref().unwrap();
    assert_eq!(
        (
            shifted.calibration.window_offset,
            probed.window.as_ref().unwrap().offset
        ),
        ([32, 16], [32, 16])
    );
    assert_eq!(shifted.calibration.calibration(), s.calibration());

    // Control: a string a digit off hashes otherwise, through the same
    // reading, unchecked: checked, the source it gives is refused.
    let off = control.join().unwrap();
    let (refused, off_report) = source_of(off);
    let refused = refused.unwrap_err();
    assert!(
        refused.contains("isn't a source a project takes: source.tune.feather_deg"),
        "{refused}"
    );
    let other = trailer_source(spherecut_media::Source::path(off), &off_report)
        .unwrap()
        .unwrap();
    assert_eq!(
        other.calibration.hash,
        off_report.camera_file.calibration.as_ref().unwrap().hash
    );
    must_fail(
        "a V3 string a digit off hashes as the file's",
        same(&other.calibration.hash, &s.hash),
    );
}

/// A two-lens file without a calibration (`InsvFault::NoCalibration`) and
/// a plain MP4 (the same file without its trailer) give no source, and
/// the media made of the first as `project create` makes it (`created`)
/// stays equirect. Controls: the whole file gives a source, and its
/// media made so is its two lenses.
#[test]
fn a_file_without_calibration_stays_equirect() {
    let _time = timed("a_file_without_calibration_stays_equirect");
    let plain = std::thread::spawn(plain_file);
    // Whether `source_of` gave no source, and whether the media made as
    // `project create` makes it stays equirect.
    let gives_none = |of: &SourceOf| matches!(of.0, Ok(None));
    let equirect = |path: &Path, of: &SourceOf| created(path, of).source == Source::Equirect {};
    let uncalibrated = source_of(uncalibrated_file());
    let report = &uncalibrated.1;
    assert!(report.camera_file.lenses.is_some(), "two lens tracks");
    assert!(report.camera_file.calibration.is_none());
    assert!(gives_none(&uncalibrated), "{:?}", uncalibrated.0);
    assert!(equirect(uncalibrated_file(), &uncalibrated));

    let plain = plain.join().unwrap();
    let trailerless = source_of(plain);
    assert!(trailerless.1.camera_file.lenses.is_none(), "no trailer");
    assert!(gives_none(&trailerless), "{:?}", trailerless.0);

    // Controls.
    let whole = source_of(rung3_file());
    must_fail("the whole file gives no source", gives_none(&whole));
    must_fail(
        "the whole file's media stays equirect",
        equirect(rung3_file(), &whole),
    );
}

/// `superseded`: a provisional geometry is superseded by a settled entry,
/// or by a provisional one with other evidence; a settled, fitted or user
/// geometry never is (11.4). `superseded_by_table` reads the table's
/// entry for the camera the source names: the source `camera_source`
/// made isn't superseded, one made under another provisional entry is,
/// and the fixture's, whose binding the user set, isn't. Control: equal
/// evidence gives none.
#[test]
fn a_newer_table_entry_supersedes_a_guess() {
    let _time = timed("a_newer_table_entry_supersedes_a_guess");
    let table = known::lookup("Insta360 X5", "v1.1.22_build1").geometry;
    let with = |status, evidence: &str| Geometry {
        status,
        evidence: evidence.into(),
        ..table.clone()
    };
    let guess = with(Status::Provisional, "a guess before the table's row");
    let measured = with(Status::Settled, "measured on clips 8 to 10");
    let says = |g: &Geometry| {
        Some(Superseded {
            status: g.status,
            evidence: g.evidence.clone(),
        })
    };
    assert_eq!(superseded(&guess, &measured), says(&measured));
    assert_eq!(superseded(&table, &measured), says(&measured));
    assert_eq!(
        superseded(&table, &with(Status::Settled, &table.evidence)),
        says(&with(Status::Settled, &table.evidence))
    );
    assert_eq!(superseded(&guess, &table), says(&table));
    for status in [Status::Settled, Status::Fitted, Status::User] {
        let stored = with(status, "a guess before the table's row");
        for entry in [&table, &measured, &guess] {
            assert_eq!(superseded(&stored, entry), None, "{status:?} by {entry:?}");
        }
    }

    // Against the table, by the camera the source names.
    let d = source_of(rung3_file()).0.unwrap().unwrap();
    assert_eq!(superseded_by_table(&d), None);
    let other = DualFisheye {
        geometry: Geometry {
            evidence: "a guess before the table's row".into(),
            ..d.geometry.clone()
        },
        ..d.clone()
    };
    assert_eq!(
        superseded_by_table(&other),
        Some(Superseded {
            status: Status::Provisional,
            evidence: X5_EVIDENCE.into(),
        })
    );
    let mut elsewhere = d.clone();
    elsewhere.camera.firmware = Some("v1.0.0".into());
    let said = superseded_by_table(&elsewhere).unwrap();
    assert!(
        said.evidence.contains("not this file's"),
        "{}",
        said.evidence
    );
    assert_eq!(superseded_by_table(fisheye(&fixture().fixed)), None);

    // Control.
    must_fail(
        "a provisional entry with the same evidence supersedes",
        superseded(&table, &table.clone()).is_some(),
    );
}

/// `table_geometry` is the table's entry for the source's camera, by
/// its model and firmware, with the stored generation (11.4): for the
/// source `camera_source` makes of rung 3's file and for it stored
/// provisional on other evidence. A source given that geometry is no
/// longer superseded and passes `DualFisheye::check`. Control: the entry
/// with the table's own generation, V6, given to the equality check on
/// the file's source, whose stored generation is V3 (synth's file holds
/// V3 blocks alone).
#[test]
fn the_tables_geometry_is_what_a_set_source_taking_it_holds() {
    let _time = timed("the_tables_geometry_is_what_a_set_source_taking_it_holds");
    let of = source_of(rung3_file());
    let d = of.0.clone().unwrap().unwrap();
    let media = created(rung3_file(), &of);
    let entry_of = |s: &DualFisheye| {
        known::lookup(
            s.camera.model.as_deref().unwrap(),
            s.camera.firmware.as_deref().unwrap(),
        )
        .geometry
    };
    let guess = DualFisheye {
        geometry: Geometry {
            evidence: "a guess before the table's row".into(),
            ..d.geometry.clone()
        },
        ..d.clone()
    };
    assert!(superseded_by_table(&guess).is_some());
    for (name, s) in [("camera_source's", &d), ("the guess", &guess)] {
        let due = Geometry {
            generation: s.geometry.generation,
            ..entry_of(s)
        };
        same(&table_geometry(s), &due).unwrap_or_else(|e| panic!("{name}: {e}"));
        let taken = DualFisheye {
            geometry: table_geometry(s),
            ..s.clone()
        };
        assert_eq!(superseded_by_table(&taken), None, "{name}");
        taken
            .check(&media)
            .unwrap_or_else(|p| panic!("{name}: {}", p.message));
    }

    // Control.
    let entry = entry_of(&d);
    assert_eq!(entry.generation, Generation::V6, "the X5's row reads V6");
    assert_eq!(d.geometry.generation, Generation::V3, "the file holds V3");
    must_fail(
        "the entry with the table's generation is what a set_source takes",
        same(&table_geometry(&d), &entry),
    );
}

/// The most lens B's texel moves from rig `from` to rig `to`, in slot
/// pixels, over 720 directions on the seam: the great circle 90° from
/// lens A's axis in `from`.
fn seam_shift(from: &Rig, to: &Rig) -> f64 {
    let axis = from.lenses[0].lens_from_rig.inverse() * DVec3::Z;
    let (u, v) = axis.any_orthonormal_pair();
    (0..720)
        .map(|i| {
            let (sin, cos) = (f64::from(i) * PI / 360.0).sin_cos();
            let d = u * cos + v * sin;
            let texel = |rig: &Rig| {
                rig.texel(1, d)
                    .unwrap_or_else(|| panic!("lens B has no image of {d}"))
            };
            (texel(to) - texel(from)).length()
        })
        .fold(0.0, f64::max)
}

/// 11.5's export and viewer fixture is `project_media` of the rung-3 file
/// with `camera_source`'s source, then a `set_source` that changes only
/// the geometry, to the one rung 3 planted (`planted_geometry`: the
/// boundary's geometry of synth's planted conventions, with the status
/// User and its own evidence, and nothing of the table's row), and one
/// `set_stitch` that changes only the tune and the gains. Its rig is
/// `Rig::build` of the numbers it hands out apart from the project,
/// under synth's calibration and planted conventions through the
/// boundary, as rung 3 builds rung 1's: exactly, since synth prints the
/// calibration's numbers as stored and camera reads them back to the same
/// doubles. Lens B's texel on the seam moves 1 to 5 px from where the
/// default tune puts it. Controls: at `Tune::default()` it moves 0;
/// without the `set_source` (the X5's row, which isn't what the file
/// planted) the project's rig isn't the boundary's; and the row read
/// with the planted binding, as the fixture took it before M3.6's fit
/// moved the row, isn't the planted geometry.
#[test]
fn the_stitch_fixture_is_a_set_source_and_a_set_stitch() {
    let _time = timed("the_stitch_fixture_is_a_set_source_and_a_set_stitch");
    let f = fixture();
    assert_eq!(f.spec, InsvSpec::rung3());
    assert_eq!((f.front_track, f.sides), (0, [768, 768]));

    // The numbers, apart from the project.
    let mut tune = Tune {
        feather_deg: 3.0,
        q_per_m: 1.0 / 1.5,
        ..Tune::default()
    };
    tune.lenses[1].ypr_deg = [0.3, 0.0, 0.0];
    assert_eq!(f.tune, tune);
    assert_eq!(
        f.fixed_gains,
        Gains::Fixed {
            rgb: [[1.0; 3], [0.9; 3]]
        }
    );
    let Gains::Auto {
        rate_hz,
        log_ratio,
        basis,
        input,
        ..
    } = &f.auto_gains
    else {
        panic!("{:?}", f.auto_gains);
    };
    assert!((rate_hz - 30000.0 / 1001.0).abs() < 1e-12);
    assert_eq!(log_ratio.len(), 8);
    assert_eq!((log_ratio[0], log_ratio[7]), ([0.0; 3], [0.2; 3]));
    assert!(log_ratio.windows(2).all(|w| w[0][0] < w[1][0]));
    assert_eq!(basis, &gains_basis(&tune));

    // What project_media and camera_source make of the file, made again
    // here: the project both fixtures start from.
    let path = f.files.master.as_path();
    let report = probe(path).unwrap();
    let camera = camera_source(spherecut_media::Source::path(path), &report)
        .unwrap()
        .unwrap();
    let mut entry = media_of(path, &report);
    entry.source = Source::DualFisheye(Box::new(camera.clone()));
    let base = Project::untitled(entry, INITIAL_VIEW).unwrap();
    let id = base.the_clip().media;
    let made = base.media_by_id(id).unwrap();
    // The planted geometry: the boundary's of synth's conventions, value
    // for value, under the fixture's status and evidence.
    let truth = rung::camera();
    let boundary = Geometry {
        status: Status::User,
        evidence: PLANTED_EVIDENCE.into(),
        ..spherecut_boundary::geometry(&truth.planted, truth.cal.generation())
    };
    assert_eq!(camera.geometry.generation, boundary.generation);
    assert_eq!(planted_geometry(boundary.generation), boundary);
    // The control: the table's row read with the planted binding.
    let rebound = Geometry {
        binding: Binding::Direct,
        status: Status::User,
        evidence: PLANTED_EVIDENCE.into(),
        ..camera.geometry.clone()
    };
    must_fail(
        "the X5's row with the planted binding, as the planted geometry",
        rebound == boundary,
    );
    let planted = DualFisheye {
        geometry: boundary,
        ..camera.clone()
    };

    // Each project: that media, then the set_source, which changes only
    // the geometry, and the set_stitch, which changes only the tune and
    // the gains. Undoing both gives the first project back.
    for (p, h, gains) in [
        (&f.fixed, &f.fixed_history, &f.fixed_gains),
        (&f.auto, &f.auto_history, &f.auto_gains),
    ] {
        assert_eq!(input.fingerprint, made.fingerprint);
        let labels: Vec<&str> = h.steps().iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, [PLANTED_GEOMETRY, STITCH]);
        assert_eq!(
            h.steps()[0].edits,
            [Edit::SetSource {
                media: id,
                source: Source::DualFisheye(Box::new(planted.clone())),
            }]
        );
        assert_eq!(
            h.steps()[1].edits,
            [Edit::SetStitch {
                media: id,
                tune: Some(tune),
                gains: Some(gains.clone()),
                profile: None,
            }]
        );
        let stitched = DualFisheye {
            tune,
            gains: gains.clone(),
            ..planted.clone()
        };
        assert_eq!(
            p.media_by_id(id).unwrap(),
            &Media {
                source: Source::DualFisheye(Box::new(stitched)),
                ..made.clone()
            }
        );
        let (mut undone, mut history) = (p.clone(), h.clone());
        assert!(history.undo(&mut undone).unwrap().is_some());
        assert!(history.undo(&mut undone).unwrap().is_some());
        assert!(undone.same_content(&base));
    }

    // The rig: synth's calibration and planted conventions, those rung 3's
    // file was written from, through the boundary, under the numbers
    // handed out.
    assert_eq!((&f.spec.calib, &f.spec.rig), (&truth.planted, &truth.truth));
    assert_eq!(
        f.spec.records,
        Records::x5_like(
            std::slice::from_ref(&truth.cal),
            &truth.planted,
            f.spec.frames,
            f.spec.rate
        )
    );
    let reference =
        |tune: &Tune| sphere_rig(&truth.cal, &f.spec.calib, tune, f.front_track, f.sides).unwrap();
    let rig = reference(&f.tune);
    same_rigs(&fisheye(&f.fixed).rig(f.sides).unwrap(), &rig).unwrap();
    same_rigs(&fisheye(&f.auto).rig(f.sides).unwrap(), &rig).unwrap();

    // Lens B on the seam, against the default tune (11.5: 1 to 5 px).
    let untuned = reference(&Tune::default());
    let shift = seam_shift(&untuned, &rig);
    eprintln!("lens B moves {shift:.3} px on the seam");
    assert_eq!(at_least(shift, 1.0).passes(), Some(true), "{shift} px");
    assert_eq!(at_most(shift, 5.0).passes(), Some(true), "{shift} px");

    // Controls: the default tune against itself; and the set_stitch
    // alone, on the X5 row's binding.
    must_fail(
        "lens B moves on the seam at the default tune",
        at_least(seam_shift(&untuned, &untuned), 1.0),
    );
    let mut p = f.fixed.clone();
    let mut h = f.fixed_history.clone();
    h.undo(&mut p).unwrap();
    h.undo(&mut p).unwrap();
    p.apply(&f.fixed_history.steps()[1].edits).unwrap();
    assert_eq!(fisheye(&p).geometry.binding, Binding::Reversed);
    must_fail(
        "the set_stitch alone builds the boundary's rig",
        same_rigs(&fisheye(&p).rig(f.sides).unwrap(), &rig),
    );
}

/// Rung 4's twin of 11.5's fixture (`moving_spec`, M3 plan section 12's
/// frame-late controls): each lens's picture, by track, changes from each
/// frame to the next inside the lens's image circle, the luma PSNR of
/// every two frames in a row under 40 dB, PLAN's floor and the lowest
/// rung 4's floors can be, so that a lens shown a frame late differs
/// from the reference. The circle is the track's square's inscribed one,
/// which leaves the corner codes out. Its spec is rung 3's but for its
/// name, its scene and its rig's motion: no noise, and the rig turning
/// about the scene's +Y at 30° a second through all its frames, about 1°
/// a frame, so that both lenses move. Its two projects are the fixture's
/// two steps under the same tune, their rig the boundary's of synth's
/// numbers, as the fixture's is; the turn is in the pictures alone, so
/// the stored source, its planted geometry among it, is the still
/// fixture's (but for the Auto track's fingerprint of its own file), and
/// each project frames its clip as the fixture's does
/// ([`same_framing`]: what the export orients a frame by). Controls: the
/// still fixture's frames given to the same check, equal inside the
/// circle; the twin's `set_stitch` alone, on the X5 row's binding, given
/// to the rig's check and to the source's; and the fixture's project
/// turned by the twin's whole turn, given to the framing's.
#[test]
fn the_moving_stitch_fixture_moves_in_each_lens() {
    let _time = timed("the_moving_stitch_fixture_moves_in_each_lens");
    let twin = twin();
    let rung3 = InsvSpec::rung3();
    let mut unturned = rung3.rig.clone();
    unturned.motion = twin.spec.rig.motion.clone();
    assert_eq!(
        InsvSpec {
            name: rung3.name.clone(),
            pattern: rung3.pattern,
            rig: rung3.rig.clone(),
            ..twin.spec.clone()
        },
        rung3,
        "the twin's spec is rung 3's but for its name, scene and rig's motion"
    );
    assert_eq!(twin.spec.rig, unturned, "the turn is all the rig changes");
    assert_eq!(twin.spec.noise, None, "the twin takes no noise");
    assert_eq!(twin.spec, moving_spec());
    assert_ne!(twin.spec.name, rung3.name);
    assert_eq!((twin.front_track, twin.sides), (0, [768, 768]));
    assert_eq!(twin.tune, fixture_tune());

    // The rig turns about +Y, about 1° from each frame to the next.
    let motion = &twin.spec.rig.motion;
    assert_eq!(motion.fps, twin.spec.rate.as_rational().to_f64());
    let at = |frame: u32| motion.at(f64::from(frame) / motion.fps);
    for frame in 0..twin.spec.frames - 1 {
        let (axis, angle) = (at(frame).inverse() * at(frame + 1)).to_axis_angle();
        let deg = angle.to_degrees();
        assert!(
            (deg - 30.0 / motion.fps).abs() < 1e-9 && (axis - DVec3::Y).length() < 1e-9,
            "frame {frame} to the next turns {deg}° about {axis}"
        );
    }

    // Every two frames in a row differ inside each lens's circle.
    let steps = |f: &StitchFixture| -> [Vec<f64>; 2] {
        let lenses = lens_frames(&f.files.master);
        lenses.map(|frames| {
            frames
                .windows(2)
                .map(|w| psnr_in_circle(&w[0], &w[1]))
                .collect()
        })
    };
    let moved = steps(twin);
    for (k, psnr) in moved.iter().enumerate() {
        eprintln!("the twin's lens on track {k}: frame to frame, {psnr:.2?} dB");
    }
    moves(&moved).unwrap();
    let still = steps(fixture());
    for (k, psnr) in still.iter().enumerate() {
        eprintln!("the still fixture's lens on track {k}: frame to frame, {psnr:.2?} dB");
    }
    must_fail("the still fixture's frames move", moves(&still));

    // Its projects: the fixture's two steps, under the same numbers.
    let truth = rung::camera();
    let rig = sphere_rig(
        &truth.cal,
        &twin.spec.calib,
        &twin.tune,
        twin.front_track,
        twin.sides,
    )
    .unwrap();
    for (p, h) in [
        (&twin.fixed, &twin.fixed_history),
        (&twin.auto, &twin.auto_history),
    ] {
        let labels: Vec<&str> = h.steps().iter().map(|s| s.label.as_str()).collect();
        assert_eq!(labels, [PLANTED_GEOMETRY, STITCH]);
        assert_eq!(fisheye(p).tune, fixture_tune());
        same_rigs(&fisheye(p).rig(twin.sides).unwrap(), &rig).unwrap();
    }
    assert_eq!(fisheye(&twin.fixed).gains, twin.fixed_gains);
    assert_eq!(fisheye(&twin.auto).gains, twin.auto_gains);
    let mut p = twin.fixed.clone();
    let mut h = twin.fixed_history.clone();
    h.undo(&mut p).unwrap();
    h.undo(&mut p).unwrap();
    p.apply(&twin.fixed_history.steps()[1].edits).unwrap();
    must_fail(
        "the twin's set_stitch alone builds the boundary's rig",
        same_rigs(&fisheye(&p).rig(twin.sides).unwrap(), &rig),
    );

    // The turn is in the pictures alone: the stored source, its planted
    // geometry among it, and the framing are the still fixture's.
    let fx = fixture();
    assert_eq!(
        fisheye(&twin.fixed).geometry,
        planted_geometry(fisheye(&fx.fixed).geometry.generation)
    );
    same(fisheye(&twin.fixed), fisheye(&fx.fixed)).unwrap();
    let auto = DualFisheye {
        gains: fx.auto_gains.clone(),
        ..fisheye(&twin.auto).clone()
    };
    same(&auto, fisheye(&fx.auto)).unwrap();
    same_framing(&twin.fixed, &fx.fixed).unwrap();
    same_framing(&twin.auto, &fx.auto).unwrap();
    must_fail(
        "the twin's set_stitch alone stores the fixture's source",
        same(fisheye(&p), fisheye(&fx.fixed)),
    );
    let whole = (at(0).inverse() * at(twin.spec.frames - 1))
        .to_axis_angle()
        .1;
    let mut turned = fx.fixed.clone();
    let clip = turned.the_clip().id;
    turned
        .apply(&[Edit::SetKeys {
            clip,
            keys: AnyKeys::Orientation(vec![Key {
                id: KeyId::NEW,
                at: Time::ZERO,
                value: Orient::View(
                    Orientation::from_ypr(Ypr::from_degrees(whole.to_degrees(), 0.0, 0.0)).unwrap(),
                ),
                ease: Ease::LINEAR,
                spin: 0,
            }]),
        }])
        .unwrap();
    must_fail(
        "the fixture turned by the twin's turn frames its clip as the fixture does",
        same_framing(&turned, &fx.fixed),
    );
}

/// Whether `got` frames its clip as `want` does: everything an export
/// orients a frame by (`frame_views_at` reads the clip's view, the
/// targets and the output at each frame's time): the sequence's output
/// and rate, the clip's trim and view, and the targets; which differ
/// when not.
fn same_framing(got: &Project, want: &Project) -> Result<(), String> {
    let (gs, ws) = (got.the_sequence(), want.the_sequence());
    let (gc, wc) = (got.the_clip(), want.the_clip());
    let differ: Vec<&str> = [
        (gs.output != ws.output, "the output"),
        (gs.rate != ws.rate, "the rate"),
        (gc.source != wc.source, "the trim"),
        (gc.view != wc.view, "the clip's view"),
        (got.targets() != want.targets(), "the targets"),
    ]
    .into_iter()
    .filter_map(|(d, what)| d.then_some(what))
    .collect();
    if differ.is_empty() {
        Ok(())
    } else {
        Err(format!("{} differ", differ.join(", ")))
    }
}

/// `near_spec` is rung 3's spec with its scene at the radius given, under
/// a name of its own that tells two radii apart, and `truth_tune` its
/// truth's tune: neither lens turned, q the scene's and a 3° feather; and
/// rung 3's far scene's q is 0. No file is written. Control: rung 3's
/// spec through the radius check.
#[test]
fn the_near_fixture_holds_its_radius_and_truth_tune() {
    let _time = timed("the_near_fixture_holds_its_radius_and_truth_tune");
    let at_radius = |spec: &InsvSpec, radius_m: f64| {
        same(&spec.rig.scene_radius_m, &Some(radius_m)).map_err(|e| format!("{}: {e}", spec.name))
    };
    let near = near_spec(1.5);
    at_radius(&near, 1.5).unwrap();
    let tune = truth_tune(&near);
    assert_eq!(tune.q_per_m, 1.0 / 1.5);
    assert_eq!(tune.lenses.map(|l| l.ypr_deg), [[0.0; 3]; 2]);
    assert_eq!(tune.feather_deg, 3.0);
    assert_eq!(
        tune,
        Tune {
            feather_deg: 3.0,
            q_per_m: 1.0 / 1.5,
            ..Tune::default()
        }
    );
    assert_eq!(truth_tune(&InsvSpec::rung3()).q_per_m, 0.0);

    // Rung 3's, field for field, but for the name and the scene's radius;
    // and each radius's name its own.
    let rung3 = InsvSpec::rung3();
    let mut put_back = near.clone();
    put_back.name.clone_from(&rung3.name);
    put_back.rig.scene_radius_m = None;
    assert_eq!(put_back, rung3);
    let names = [&near.name, &near_spec(3.0).name, &rung3.name];
    assert_eq!(near.name, "VID_20250101_121500_00_1500.insv");
    assert!(
        names[0] != names[1] && names[0] != names[2] && names[1] != names[2],
        "{names:?}"
    );

    // Control: rung 3's far scene through the radius check.
    let e = must_fail("rung 3's spec at 1.5 m", at_radius(&rung3, 1.5));
    assert!(e.contains("None against Some(1.5)"), "{e}");
}

/// Whether `got` is the X5 row's geometry, `row`, in every value a rig
/// reads but the generation (the binding, the canvas map, the extrinsics,
/// the turn's axis, the translation, the upright turn and the V6
/// reading); which differ when not.
fn rows_values(got: &Geometry, row: &Geometry) -> Result<(), String> {
    let differ: Vec<&str> = [
        (got.binding != row.binding, "the binding"),
        (got.canvas != row.canvas, "the canvas map"),
        (got.extrinsics != row.extrinsics, "the extrinsics"),
        (got.turn != row.turn, "the turn's axis"),
        (got.tz != row.tz, "the translation"),
        (got.upright != row.upright, "the upright turn"),
        (got.v6 != row.v6, "the V6 reading"),
    ]
    .into_iter()
    .filter_map(|(d, what)| d.then_some(what))
    .collect();
    if differ.is_empty() {
        Ok(())
    } else {
        Err(format!("{} differ", differ.join(", ")))
    }
}

/// The angle in degrees between two rotations, and the axis, in the
/// first's own frame, that turns the first into the second.
fn turned_between(from: DQuat, to: DQuat) -> (f64, DVec3) {
    let (axis, angle) = (from.inverse() * to).to_axis_angle();
    (angle.to_degrees(), axis)
}

/// `x5_row_spec`'s truth is drawn under the table's X5 row: the
/// boundary's geometry of its planted conventions has the row's binding,
/// canvas map, extrinsics, turn, translation, upright turn and V6
/// reading; the file it writes, probed and read as `project create` reads
/// a camera file, carries that geometry at the file's own generation
/// (field 136's, V3); and at roll 0 the project's rig under
/// `Tune::default()` is the boundary's rig of the truth. Its scene is at
/// `Tune::default()`'s 2 m at either roll, and at 0.5° the lens that
/// block 1 describes, track 0's, is turned 0.5° about its own axis and
/// track 1's not at all. Controls: rung 3's planted conventions (direct,
/// the placeholder) through the geometry check, and rung 3's far scene
/// through the radius check.
#[test]
fn the_x5_row_spec_is_the_rows_geometry() {
    let _time = timed("the_x5_row_spec_is_the_rows_geometry");
    let row = known::lookup("Insta360 X5", "v1.1.22_build1").geometry;
    let spec = x5_row_spec(0.0);
    let generation = x5_like().generation();
    rows_values(&spherecut_boundary::geometry(&spec.calib, generation), &row).unwrap();
    let e = must_fail(
        "rung 3's planted conventions as the X5 row's",
        rows_values(
            &spherecut_boundary::geometry(&InsvSpec::rung3().calib, generation),
            &row,
        ),
    );
    assert_eq!(e, "the binding, the extrinsics differ");

    // The file, as project create reads it.
    let files = written("the X5 row's file", || {
        write_insv(&spec, &tmp().join("x5-row")).unwrap()
    });
    let path = files.master.as_path();
    let source = source_of(path);
    let camera = source.0.clone().unwrap().unwrap();
    rows_values(&camera.geometry, &row).unwrap();
    assert_eq!(camera.geometry.generation, Generation::V3);
    assert_eq!(camera.tune, Tune::default());
    let project = Project::untitled(created(path, &source), INITIAL_VIEW).unwrap();
    let sides = [X5_LIKE_SIDE; 2];
    let truths_rig = sphere_rig(
        &x5_like(),
        &spec.calib,
        &Tune::default(),
        camera.front_track,
        sides,
    )
    .unwrap();
    same_rigs(&fisheye(&project).rig(sides).unwrap(), &truths_rig).unwrap();

    // The scene at 2 m, and lens B's roll in the truth alone.
    let two_metres = |s: &InsvSpec| same(&s.rig.scene_radius_m, &Some(2.0));
    let rolled = x5_row_spec(0.5);
    two_metres(&spec).unwrap();
    two_metres(&rolled).unwrap();
    let (angle, axis) = turned_between(spec.rig.lenses[0].to_rig, rolled.rig.lenses[0].to_rig);
    assert!((angle - 0.5).abs() <= 1e-9, "{angle}°");
    assert!((axis - DVec3::Z).length() <= 1e-9, "{axis}");
    assert_eq!(rolled.rig.lenses[1], spec.rig.lenses[1]);
    assert_ne!(rolled.name, spec.name);
    must_fail("rung 3's far scene at 2 m", two_metres(&InsvSpec::rung3()));
}

/// The moving twin, `moving_spec`'s file made 11.5's fixture.
fn twin() -> &'static StitchFixture {
    static TWIN: OnceLock<StitchFixture> = OnceLock::new();
    TWIN.get_or_init(|| {
        written("the moving twin", || {
            stitch_fixture_of(moving_spec(), &tmp().join("twin")).unwrap()
        })
    })
}

/// Every frame of each lens of `path`, by track, decoded as
/// `stitch_fixture` opens a track: the lenses' streams as probe finds
/// them.
fn lens_frames(path: &Path) -> [Vec<Arc<VideoFrame>>; 2] {
    let report = probe(path).unwrap();
    let tracks = report.camera_file.lenses.as_ref().unwrap().tracks;
    tracks.map(|stream| {
        let request = VideoRequest {
            stream: Some(stream),
            ..VideoRequest::default()
        };
        let mut dec = FfmpegBackend::new().open_video(path, &request).unwrap();
        let never = StopToken::never();
        let mut frames = Vec::new();
        while let NextFrame::Frame(f) = dec.next_frame(&never).unwrap() {
            frames.push(f);
        }
        frames
    })
}

/// The luma PSNR of `b` against `a`, two pictures of one square track,
/// over the samples inside the square's inscribed circle: infinite where
/// they are equal there.
fn psnr_in_circle(a: &VideoFrame, b: &VideoFrame) -> f64 {
    let (pa, pb) = (a.plane(0).unwrap(), b.plane(0).unwrap());
    assert_eq!((pa.width, pa.height), (pb.width, pb.height));
    assert_eq!(a.layout().bit_depth, 8);
    let side = f64::from(pa.width);
    let r = side / 2.0;
    let (mut sum, mut n) = (0.0, 0u64);
    for y in 0..pa.height as usize {
        for x in 0..pa.width as usize {
            let (dx, dy) = (x as f64 + 0.5 - r, y as f64 + 0.5 - r);
            if dx * dx + dy * dy > r * r {
                continue;
            }
            let d = f64::from(pa.bytes[y * pa.stride + x]) - f64::from(pb.bytes[y * pb.stride + x]);
            sum += d * d;
            n += 1;
        }
    }
    let mse = sum / n as f64;
    10.0 * (255.0 * 255.0 / mse).log10()
}

/// Whether every two frames in a row of each lens differ under 40 dB,
/// PLAN's floor, inside the circle, saying which don't.
fn moves(steps: &[Vec<f64>; 2]) -> Result<(), String> {
    let still: Vec<(usize, usize, f64)> = steps
        .iter()
        .enumerate()
        .flat_map(|(k, s)| s.iter().enumerate().map(move |(i, &p)| (k, i, p)))
        .filter(|&(_, _, p)| p.is_nan() || p >= 40.0)
        .collect();
    if steps.iter().any(Vec::is_empty) {
        return Err("a lens with fewer than two frames".into());
    }
    if still.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "(track, frame, dB) at or above 40 dB from the frame before: {still:.2?}"
        ))
    }
}

/// `gained_spec`'s twin (M3 plan 16) at 2 × 384², 60 frames at 29.97
/// and a gain of 1.05·√2, √2, √2: track 0's lens, which block 1 reads
/// under the X5 row's reversed binding, carries the gain and track 1's
/// ones; record 4 holds an item a frame and the X5's 5 before and 3
/// after, field 24's frame at item 5; and its master, and the 2 × 768²
/// one of 60 frames the export's analysis tests write, are each under
/// 50 MB. Control: the gain read on track 1, block 0's lens, fails.
#[test]
fn a_gained_spec_plants_its_gain_on_block_1() {
    let _time = timed("a_gained_spec_plants_its_gain_on_block_1");
    use spherecut_core::FrameRate;
    use spherecut_synth::lens::TruthBinding;
    use spherecut_synth::project::gained_spec;
    let g = [
        1.05 * std::f64::consts::SQRT_2,
        std::f64::consts::SQRT_2,
        std::f64::consts::SQRT_2,
    ];
    let rate = FrameRate::FPS_29_97;
    let spec = gained_spec(384, 60, rate, g);
    let large = std::thread::spawn(move || {
        let spec = gained_spec(768, 60, rate, g);
        let files = write_insv(&spec, &tmp().join("gained-768")).unwrap();
        std::fs::metadata(&files.master).unwrap().len()
    });

    // The gain, read on `track`: the planted one there and ones on the
    // other.
    let planted_on = |track: usize| -> Result<(), String> {
        let [on, other] = [track, 1 - track].map(|t| spec.rig.lenses[t].gain);
        if on != g {
            return Err(format!("track {track}'s gain is {on:?}, not {g:?}"));
        }
        if other != [1.0; 3] {
            return Err(format!("track {}'s gain is {other:?}, not ones", 1 - track));
        }
        Ok(())
    };
    planted_on(0).unwrap();
    assert_eq!(
        spec.calib.binding,
        TruthBinding::Reversed,
        "block 1 reads track 0"
    );
    assert_eq!(
        (spec.frames, spec.rate, spec.rig.lenses.map(|l| l.side)),
        (60, rate, [384; 2])
    );
    assert_eq!(spec.lrv, None);
    assert_eq!(spec.name, "VID_20250101_120000_00_015.insv");

    // Record 4: an item a frame, 5 before field 24's frame and 3 after
    // the last.
    let exposure = &spec.records.exposure;
    assert_eq!(exposure.len(), 5 + 60 + 3);
    let first_frame_us = spec
        .records
        .metadata
        .iter()
        .find_map(|f| match (f.number, &f.value) {
            (24, Value::Varint(us)) => Some(*us),
            _ => None,
        })
        .expect("field 24");
    assert_eq!(exposure[5].t_us, first_frame_us);

    let files = write_insv(&spec, &tmp().join("gained")).unwrap();
    let small = std::fs::metadata(&files.master).unwrap().len();
    let large = large.join().unwrap();
    eprintln!(
        "gained_spec(384, 60, 29.97): {small} bytes; gained_spec(768, 60, 29.97): {large} bytes"
    );
    for bytes in [small, large] {
        assert!(bytes < 50_000_000, "{bytes} bytes");
    }

    // Control: the gain read on track 1, block 0's lens.
    let off = must_fail("the gain read on track 1", planted_on(1));
    eprintln!("control, the gain read on track 1: {off}");
}
