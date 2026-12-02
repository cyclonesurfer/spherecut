//! A project's renders over time (M3 plan 11.4): only an edit changes a
//! project's geometry, so an old project renders the same bytes when a
//! newer build's table has measured its camera.
//!
//! M3.9's types stage names the test; unit (d) writes it and the suite's
//! budget.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use glam::DQuat;
use spherecut_camera::profile::{self, Profile};
use spherecut_core::project::{DualFisheye, History, INITIAL_VIEW, Origin, Project, Source, file};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
use spherecut_media::probe::probe;
use spherecut_media::project::{
    Superseded, camera_source, project_media, superseded, superseded_by_table,
};
use spherecut_render::ViewParams;
use spherecut_render::reference::{ImageF64, LensPair, RigOptions, render_rig_of};
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn, Rig, Status,
    TranslationConv, Tune, TurnAxis,
};
use spherecut_synth::insv::{InsvSpec, Records, write_insv};
use spherecut_synth::lens::{compose, x5_like, x5_like_planted};
use spherecut_synth::rung::LensFrame;
use spherecut_testkit::Fnv64;
use spherecut_testkit::control::must_fail;

/// Each lens's square in the camera file, in pixels.
const SIDE: u32 = 192;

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

/// A project of a camera file whose stored geometry is an older guess,
/// the placeholder the X5's row held before M3.6's fit, loads unchanged
/// and renders through its `rig()` the same bytes as through
/// `Rig::build` from the old numbers written out by hand, though this
/// build's table has moved on and a fake newer entry differs where a
/// render shows it; both supersede it, and neither changes it.
/// Controls: the renders under the newer entry's geometry and under
/// this build's row differ from the old numbers'.
#[test]
fn an_old_project_renders_the_same_bytes() {
    let _time = timed("an_old_project_renders_the_same_bytes");
    let dir = TempDir::new("old");
    // The small camera file of the app's and agent's tests made smaller:
    // x5_like's V3 under x5_like_planted, one frame of 2 × SIDE².
    let mut spec = InsvSpec::small();
    spec.frames = 1;
    spec.rig = compose(&x5_like(), &x5_like_planted(), 0, [SIDE; 2]);
    spec.records = Records::x5_like(
        std::slice::from_ref(&x5_like()),
        &x5_like_planted(),
        spec.frames,
        spec.rate,
    );
    let began = Instant::now();
    let master = write_insv(&spec, &dir).unwrap().master;
    eprintln!("wrote cam.insv in {:.3} s", began.elapsed().as_secs_f64());

    // The old numbers, written out by hand: the X5's row as it stood
    // before M3.6's fit, the placeholder, provisional, under the evidence
    // it then had.
    let by_hand = Geometry {
        binding: Binding::Reversed,
        canvas: CanvasMap::C,
        extrinsics: Extrinsics::Stored(EulerConv::PLACEHOLDER),
        turn: TurnAxis::Y,
        tz: TranslationConv::AsStored,
        upright: QuarterTurn::Zero,
        generation: Generation::V3,
        v6: V6Reading::RADIAL_ONLY,
        status: Status::Provisional,
        evidence: "placeholder until the fit".into(),
    };

    // Its project as `project create` made it then: camera_source's
    // source of the file, with the geometry that build's table gave in
    // the place of this build's, which the fit has moved off it.
    let report = probe(&master).unwrap();
    let request = VideoRequest {
        stream: report.camera_file.lenses.as_ref().map(|l| l.tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(&master, &request)
        .unwrap()
        .info()
        .clone();
    let src = spherecut_media::Source::path(&master);
    let mut media = project_media(src, &master, &info).unwrap();
    let todays = camera_source(src, &report).unwrap().unwrap();
    assert_eq!(todays.geometry.generation, by_hand.generation);
    assert_ne!(todays.geometry.extrinsics, by_hand.extrinsics);
    let old = DualFisheye {
        geometry: by_hand.clone(),
        ..todays.clone()
    };
    media.source = Source::DualFisheye(Box::new(old.clone()));
    let made = Project::untitled(media, INITIAL_VIEW).unwrap();
    let path = dir.join("old.spherecut");
    file::save(&made, &path).unwrap();

    // A newer build's table measured the camera: settled, and the other
    // binding. Loading the project changes nothing; it only says so.
    let newer = Geometry {
        binding: Binding::Direct,
        status: Status::Settled,
        evidence: "settled on clips 8 to 10".into(),
        ..old.geometry.clone()
    };
    let loaded = file::load(&path).unwrap();
    assert!(loaded.same_content(&made));
    let Source::DualFisheye(stored) = &loaded.media()[0].source else {
        panic!("{:?}", loaded.media()[0].source)
    };
    assert_eq!(**stored, old);
    assert_eq!(
        superseded(&stored.geometry, &newer),
        Some(Superseded {
            status: Status::Settled,
            evidence: newer.evidence.clone(),
        })
    );
    // This build's table, whose X5 row is the fit's, supersedes it too,
    // under its own evidence.
    assert_eq!(
        superseded_by_table(stored),
        Some(Superseded {
            status: Status::Provisional,
            evidence: todays.geometry.evidence.clone(),
        })
    );

    // The old numbers and x5_like's calibration through the boundary:
    // never the project's reader.
    let sides = [SIDE; 2];
    let calibration = spherecut_boundary::calibration(&x5_like());
    let reference = Rig::build(&calibration, &by_hand, &Tune::default(), 0, sides).unwrap();

    // One pair of lens pictures, the file's (it is lossless), stitched
    // into a 160 × 80 equirect, wide enough that no seam pixel falls
    // between the lenses.
    let frames = [0, 1].map(|t| LensFrame::new(spec.planes(t, 0).unwrap(), sides[t]));
    let pair = LensPair::new([&frames[0], &frames[1]]).unwrap();
    let view = ViewParams::equirect(DQuat::IDENTITY);
    let render = |rig: &Rig| {
        let image = render_rig_of(
            &pair,
            rig,
            [[1.0; 3]; 2],
            &view,
            (160, 80),
            &RigOptions::default(),
        );
        hash(&image.unwrap())
    };
    let project = render(&stored.rig(sides).unwrap());
    let written = render(&reference);
    eprintln!("the project's render {project:016x}, the old numbers' {written:016x}");
    assert_eq!(project, written);

    // Control: the newer table's geometry renders otherwise.
    let taken = DualFisheye {
        geometry: newer,
        ..(**stored).clone()
    };
    let other = render(&taken.rig(sides).unwrap());
    eprintln!("under the newer table's geometry {other:016x}");
    must_fail("the newer table's geometry", other == written);
    // And so does this build's row, which the project never took.
    let row = render(&todays.rig(sides).unwrap());
    eprintln!("under this build's row {row:016x}");
    must_fail("this build's row", row == written);
}

/// Section 17's test 4 (M3 plan 17): a project that applied a stitch
/// profile keeps its tune and only a reference to the file, so once the
/// stitch profile's file and folder are deleted, the project loaded from
/// its file renders the same bytes and still holds the reference.
/// Control: the same equality check run on the project with the stitch
/// profile saved again after an edit of its tune, applied, fails.
#[test]
fn a_project_whose_profile_was_deleted_renders_the_same() {
    let _time = timed("a_project_whose_profile_was_deleted_renders_the_same");
    let dir = TempDir::new("deleted");
    // The old test's one-frame camera file, written again in its manner.
    let mut spec = InsvSpec::small();
    spec.frames = 1;
    spec.rig = compose(&x5_like(), &x5_like_planted(), 0, [SIDE; 2]);
    spec.records = Records::x5_like(
        std::slice::from_ref(&x5_like()),
        &x5_like_planted(),
        spec.frames,
        spec.rate,
    );
    let began = Instant::now();
    let master = write_insv(&spec, &dir).unwrap().master;
    eprintln!("wrote cam.insv in {:.3} s", began.elapsed().as_secs_f64());

    // Its project as `project create` makes it: camera_source's source.
    let report = probe(&master).unwrap();
    let request = VideoRequest {
        stream: report.camera_file.lenses.as_ref().map(|l| l.tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(&master, &request)
        .unwrap()
        .info()
        .clone();
    let src = spherecut_media::Source::path(&master);
    let mut media = project_media(src, &master, &info).unwrap();
    let source = camera_source(src, &report).unwrap().unwrap();
    media.source = Source::DualFisheye(Box::new(source.clone()));
    let mut project = Project::untitled(media, INITIAL_VIEW).unwrap();
    let id = project.media()[0].id;

    // A stitch profile of its source with a tune of its own, which
    // validate takes for this camera: a feather of 3° where the default
    // is 5°, and q of 1 m⁻¹ where it is 0.5. Saved under a root of the
    // test's own, loaded, and applied as one step.
    assert_eq!((source.tune.feather_deg, source.tune.q_per_m), (5.0, 0.5));
    let root = profile::root(&dir.join("config"));
    let mut own = source.clone();
    own.tune.feather_deg = 3.0;
    own.tune.q_per_m = 1.0;
    let first = profile::of_source("Indoor", &own, 1).unwrap();
    let saved = profile::save(&root, &first).unwrap();
    let applied = profile::load(&saved.path).unwrap();
    let edits = profile::edits(id, &source, &applied).unwrap().edits;
    let mut history = History::new();
    history
        .record(&mut project, "Apply profile", Origin::User, &edits)
        .unwrap();
    assert_eq!(history.steps().len(), 1);
    let path = dir.join("p.spherecut");
    file::save(&project, &path).unwrap();

    // The file's lens frames, stitched into a 160 × 80 equirect through
    // the stored source of a project, as the old test renders.
    let sides = [SIDE; 2];
    let frames = [0, 1].map(|t| LensFrame::new(spec.planes(t, 0).unwrap(), sides[t]));
    let pair = LensPair::new([&frames[0], &frames[1]]).unwrap();
    let view = ViewParams::equirect(DQuat::IDENTITY);
    let render = |project: &Project| {
        let Source::DualFisheye(stored) = &project.media()[0].source else {
            panic!("{:?}", project.media()[0].source)
        };
        let image = render_rig_of(
            &pair,
            &stored.rig(sides).unwrap(),
            [[1.0; 3]; 2],
            &view,
            (160, 80),
            &RigOptions::default(),
        );
        (hash(&image.unwrap()), stored.profile.clone())
    };
    let (before, reference) = render(&file::load(&path).unwrap());
    assert_eq!(reference, Some(applied.reference.clone()));

    // The stitch profile's file and folder deleted.
    std::fs::remove_file(&saved.path).unwrap();
    std::fs::remove_dir(saved.path.parent().unwrap()).unwrap();
    let (after, still) = render(&file::load(&path).unwrap());
    eprintln!("before the deletion {before:016x}, after it {after:016x}");
    assert_eq!(after, before);
    assert_eq!(still, reference);

    // Control: the stitch profile saved again with a feather of 4°,
    // applied to the project, renders otherwise.
    let edited = Profile {
        tune: Tune {
            feather_deg: 4.0,
            ..first.tune
        },
        ..first.clone()
    };
    let again = profile::load(&profile::save(&root, &edited).unwrap().path).unwrap();
    let mut later = file::load(&path).unwrap();
    let Source::DualFisheye(now) = &later.media()[0].source else {
        panic!("{:?}", later.media()[0].source)
    };
    let edits = profile::edits(id, now, &again).unwrap().edits;
    History::new()
        .record(&mut later, "Apply profile", Origin::User, &edits)
        .unwrap();
    let (other, _) = render(&later);
    eprintln!("under the edited stitch profile {other:016x}");
    must_fail(
        "the stitch profile edited and applied again",
        other == before,
    );
}

/// An image's bytes, hashed: every value's, in order.
fn hash(image: &ImageF64) -> u64 {
    let mut h = Fnv64::new();
    h.write(&image.width.to_le_bytes())
        .write(&image.height.to_le_bytes());
    for v in &image.data {
        h.write(&v.to_le_bytes());
    }
    h.finish()
}

/// A test's own folder, removed with what it holds when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("render-project-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        TempDir(d)
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}
