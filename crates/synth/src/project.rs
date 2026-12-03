//! The export and viewer fixture (M3 plan 11.5, rungs 4 and 5 of 4.2):
//! rung 3's file made a project as the app makes one of a camera file,
//! then stitched by hand, with an Auto twin.
//!
//! The project is `media::project::project_media` of the file with
//! `camera_source`'s source, through `Project::untitled`; then a
//! `set_source` that takes the geometry rung 3 planted
//! ([`planted_geometry`]: `x5_like_planted`'s conventions, block b on
//! track b and the composition the file was drawn under, where the X5's
//! row has block b on track 1 − b and the composition M3.6's fit left
//! it), as a user who has fitted it would; then one `set_stitch` with a tune
//! that differs from the default wherever a render can show it: q =
//! 1/1.5 m⁻¹, lens B yawed 0.3° and a 3° feather, with Fixed gains of 0.9
//! on lens B, or in the twin a hand-written Auto track. The numbers are
//! handed out beside the projects, so that a test builds its reference
//! rig from them through `Rig::build`, never from the project: a reader
//! shared by the export and the reference can't hide a tune it drops.

use std::path::Path;

use glam::{DQuat, DVec3};
use spherecut_core::FrameRate;
use spherecut_core::project::{
    Analysed, AnalysisInput, DualFisheye, Edit, Gains, History, INITIAL_VIEW, Origin, Project,
    Sampling, Source, gains_basis,
};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
use spherecut_media::probe::probe;
use spherecut_media::project::{camera_source, project_media};
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn, Status,
    TranslationConv, Tune, TurnAxis,
};

use crate::Pattern;
use crate::insv::{InsvFiles, InsvSpec, Records, write_insv};
use crate::lens::{
    Angle, Axis, Motion, Planted, RigTruth, Sign, TruthBinding, TruthEuler, Turn, X5_LIKE_SIDE,
    compose, x5_like, x5_like_planted,
};
use crate::media::SynthError;

/// The label of the fixture's `set_source`.
pub const PLANTED_GEOMETRY: &str = "Planted geometry";
/// The evidence of the geometry it sets.
pub const PLANTED_EVIDENCE: &str = "the conventions synth planted in the file";

/// The geometry [`InsvSpec::rung3`]'s file was drawn under, as sphere's
/// values, reading the blocks of `generation`:
/// [`crate::lens::x5_like_planted`]'s conventions written out value by
/// value, with the status `User` and [`PLANTED_EVIDENCE`]. It takes
/// nothing from the table of cameras, whose X5 row is M3.6's fit of
/// Pat's X5 and not what a synthetic file is drawn under. The boundary
/// crate's `geometry` is the conversion's one copy, which this crate
/// can't call (the boundary depends on it): synth's `tests/project.rs`
/// holds this to it.
pub fn planted_geometry(generation: Generation) -> Geometry {
    Geometry {
        binding: Binding::Direct,
        canvas: CanvasMap::C,
        extrinsics: Extrinsics::Stored(EulerConv::PLACEHOLDER),
        turn: TurnAxis::Y,
        tz: TranslationConv::AsStored,
        upright: QuarterTurn::Zero,
        generation,
        v6: V6Reading::RADIAL_ONLY,
        status: Status::User,
        evidence: PLANTED_EVIDENCE.to_owned(),
    }
}
/// The label of its `set_stitch`.
pub const STITCH: &str = "Stitch";

/// 11.5's fixture: rung 3's file, its two projects, and the numbers
/// their `set_stitch` holds, apart from them.
#[derive(Debug, Clone)]
pub struct StitchFixture {
    /// Rung 3's file.
    pub files: InsvFiles,
    /// What [`write_insv`] wrote it from: [`InsvSpec::rung3`] for
    /// [`stitch_fixture`], or the spec given to [`stitch_fixture_of`] or
    /// [`stitch_fixture_with`], such as [`moving_spec`]'s.
    pub spec: InsvSpec,
    /// The project with Fixed gains.
    pub fixed: Project,
    /// Its two steps, [`PLANTED_GEOMETRY`] and [`STITCH`].
    pub fixed_history: History,
    /// The Auto twin: the same tune, with [`StitchFixture::auto_gains`].
    pub auto: Project,
    /// Its two steps, as [`StitchFixture::fixed_history`]'s.
    pub auto_history: History,
    /// The tune both `set_stitch`es set: [`fixture_tune`]'s (q = 1/1.5
    /// m⁻¹, lens B (block 1) yawed 0.3° and a 3° feather, the rest the
    /// default's), or the one given to [`stitch_fixture_with`].
    pub tune: Tune,
    /// The fixed project's gains: 0.9 on each of lens B's channels, 1 on
    /// lens A's.
    pub fixed_gains: Gains,
    /// The twin's: an Auto track a frame, at the file's rate, whose log
    /// ratio ramps from 0 on the first frame to 0.2 on the last on each
    /// channel, measured under [`StitchFixture::tune`] from the master's
    /// every frame by no estimator (0: written by hand).
    pub auto_gains: Gains,
    /// The track whose lens looks forward: 0, as rung 3 was composed.
    pub front_track: u8,
    /// Each track's side: `[768, 768]`.
    pub sides: [u32; 2],
}

/// 11.5's tune: q = 1/1.5 m⁻¹, lens B (block 1) yawed 0.3° and a 3°
/// feather, the rest [`Tune::default`]'s.
pub fn fixture_tune() -> Tune {
    let mut tune = Tune {
        feather_deg: 3.0,
        q_per_m: 1.0 / 1.5,
        ..Tune::default()
    };
    tune.lenses[1].ypr_deg = [0.3, 0.0, 0.0];
    tune
}

/// Writes rung 3's file ([`InsvSpec::rung3`]) into `dir` and makes 11.5's
/// fixture of it: probed, track 0's stream opened for its timing, the
/// media `project_media` makes with `camera_source`'s source, an
/// untitled project of it at [`INITIAL_VIEW`], and in each of the two
/// projects a `set_source` labelled [`PLANTED_GEOMETRY`] (the source
/// with [`planted_geometry`] for its geometry, read by the generation
/// the file's field 136 names, and nothing else changed) and a
/// `set_stitch` labelled [`STITCH`] (the tune, and
/// the Fixed or the Auto gains), each by the user. An error when the
/// file can't be written or read back as a camera file, or when an edit
/// is refused.
pub fn stitch_fixture(dir: &Path) -> Result<StitchFixture, SynthError> {
    stitch_fixture_of(InsvSpec::rung3(), dir)
}

/// 11.5's fixture made of `spec`, another rung-3-sized spec, as
/// [`stitch_fixture`] makes it of [`InsvSpec::rung3`]: written into
/// `dir`, made a project and stitched by the same edits, with the same
/// numbers beside it, the Auto ramp over `spec`'s frames and each
/// track's side `spec`'s. An error as `stitch_fixture`'s.
pub fn stitch_fixture_of(spec: InsvSpec, dir: &Path) -> Result<StitchFixture, SynthError> {
    stitch_fixture_with(spec, fixture_tune(), dir)
}

/// The truth's own tune for `spec`: neither lens turned, q the scene's
/// (1 / [`RigTruth::scene_radius_m`], or 0 for a far scene), and a 3°
/// feather. Under it a fixture stitches as synth drew it (M3 plan 13.4's
/// tests).
pub fn truth_tune(spec: &InsvSpec) -> Tune {
    Tune {
        feather_deg: 3.0,
        q_per_m: spec.rig.scene_radius_m.map_or(0.0, |r| 1.0 / r),
        ..Tune::default()
    }
}

/// Rung 3's file ([`InsvSpec::rung3`]) with its scene at `radius_m`
/// ([`RigTruth::scene_radius_m`]) in place of far, under a name no other
/// spec uses: the 1.5 m scene that Estimate distance's tests measure (M3
/// plan 13.4). The name carries the radius in millimetres as its number,
/// `VID_20250101_121500_00_1500.insv` at 1.5 m, so that files of two
/// radii sit side by side in one folder.
pub fn near_spec(radius_m: f64) -> InsvSpec {
    let rung3 = InsvSpec::rung3();
    InsvSpec {
        name: format!(
            "VID_20250101_121500_00_{:04}.insv",
            (radius_m * 1000.0).round() as u64
        ),
        rig: RigTruth {
            scene_radius_m: Some(radius_m),
            ..rung3.rig
        },
        ..rung3
    }
}

/// [`stitch_fixture_of`] under `tune` in place of [`fixture_tune`]'s
/// (q = 1/1.5 m⁻¹, lens B yawed 0.3° and a 3° feather): the same file,
/// edits and numbers beside them, the fixture's
/// [`StitchFixture::tune`] being `tune`. A planted roll of lens B is a
/// tune given here. An error as `stitch_fixture_of`'s.
///
/// `spec` is drawn under [`planted_geometry`]'s conventions (the direct
/// binding and the placeholder Euler convention), as rung 3's and
/// [`near_spec`]'s are: the `set_source` labelled [`PLANTED_GEOMETRY`]
/// writes that geometry whatever `spec` was drawn under. A file of
/// [`x5_row_spec`], drawn under the X5 row's, is no spec for it: `project
/// create` takes that file as it is, under the row.
pub fn stitch_fixture_with(
    spec: InsvSpec,
    tune: Tune,
    dir: &Path,
) -> Result<StitchFixture, SynthError> {
    let files = write_insv(&spec, dir)?;
    let master = files.master.as_path();
    let read = |why: String| SynthError::Read {
        path: master.to_path_buf(),
        why,
    };
    let report = probe(master).map_err(|e| read(e.to_string()))?;
    let lenses = report
        .camera_file
        .lenses
        .as_ref()
        .ok_or_else(|| read("probe finds no lens tracks".into()))?;
    let request = VideoRequest {
        stream: Some(lenses.tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(master, &request)
        .map_err(|e| read(e.to_string()))?
        .info()
        .clone();
    let src = spherecut_media::Source::path(master);
    let mut media = project_media(src, master, &info).map_err(read)?;
    let camera = camera_source(src, &report)
        .map_err(read)?
        .ok_or_else(|| read("camera_source finds no calibration a stitch reads".into()))?;
    let fingerprint = media.fingerprint.clone();
    media.source = Source::DualFisheye(Box::new(camera.clone()));
    let base = Project::untitled(media, INITIAL_VIEW).map_err(|e| read(e.to_string()))?;
    let id = base.the_clip().media;

    // The geometry alone, whole: what the file was drawn under, read by
    // the generation its field 136 names.
    let planted = DualFisheye {
        geometry: planted_geometry(camera.geometry.generation),
        ..camera
    };
    let fixed_gains = Gains::Fixed {
        rgb: [[1.0; 3], [0.9; 3]],
    };
    let last = spec.frames.saturating_sub(1).max(1) as f32;
    let auto_gains = Gains::Auto {
        rate_hz: spec.rate.as_rational().to_f64(),
        log_ratio: (0..spec.frames)
            .map(|i| [0.2 * i as f32 / last; 3])
            .collect(),
        basis: gains_basis(&tune),
        input: AnalysisInput {
            file: Analysed::Master,
            fingerprint,
            frames: Sampling::Every { n: 1 },
        },
        estimator: 0,
    };
    let made = |gains: &Gains| -> Result<(Project, History), SynthError> {
        let mut p = base.clone();
        let mut h = History::new();
        let refused = |e: spherecut_core::project::EditError| read(e.to_string());
        h.record(
            &mut p,
            PLANTED_GEOMETRY,
            Origin::User,
            &[Edit::SetSource {
                media: id,
                source: Source::DualFisheye(Box::new(planted.clone())),
            }],
        )
        .map_err(refused)?;
        h.record(
            &mut p,
            STITCH,
            Origin::User,
            &[Edit::SetStitch {
                media: id,
                tune: Some(tune),
                gains: Some(gains.clone()),
                profile: None,
            }],
        )
        .map_err(refused)?;
        Ok((p, h))
    };
    let (fixed, fixed_history) = made(&fixed_gains)?;
    let (auto, auto_history) = made(&auto_gains)?;
    Ok(StitchFixture {
        files,
        fixed,
        fixed_history,
        auto,
        auto_history,
        tune,
        fixed_gains,
        auto_gains,
        front_track: 0,
        sides: [spec.rig.lenses[0].side, spec.rig.lenses[1].side],
        spec,
    })
}

/// Rung 3's file drawn under the table's X5 row in place of
/// [`x5_like_planted`]: [`x5_like`] under a [`Planted`] of the row's
/// values written out one for one (binding reversed, map C, the row's
/// Euler convention as a `TruthEuler`, turn about Y, no upright turn, tz
/// as stored, V6 read radial only), composed at front track 0 and 2 ×
/// 768², [`Pattern::SeamLines`] on a sphere of 1 / [`Tune::default`]'s
/// `q_per_m` (2 m: the q `project create` writes and `look` on a file
/// stitches at, so both stitch the file as drawn; far, as rung 3's scene
/// is, it would read about −0.92° of a0), 8 frames at 29.97, lossless,
/// [`Records::x5_like`] of the same calibration, a name no other spec
/// uses; and the lens that calibration block 1 describes (track 0 under
/// the reversed binding) turned by `roll_deg` about its own optical axis
/// in the truth alone. So `project create` on the file, which takes the
/// row (`media::project::trailer_source`), stitches it as synth drew it
/// at `roll_deg` 0, and shows a roll of lens B at the seam otherwise
/// (`look seam`'s test, M3 plan 14). It names no camera type: synth
/// can't depend on the table, and its test holds the values to the row,
/// so that a change of the row (M3.12) fails that test and says what to
/// write here.
///
/// The roll turns the lens's `to_rig` by +`roll_deg` about the lens
/// frame's +Z, its axis, first: what the lens showed at a direction u of
/// its frame it shows turned so. The name carries the roll as its
/// number, in hundredths of a degree plus 5000
/// (`VID_20250101_123000_00_5050.insv` at 0.5°), so that files of two
/// rolls sit side by side in one folder.
pub fn x5_row_spec(roll_deg: f64) -> InsvSpec {
    let cal = x5_like();
    let planted = Planted {
        binding: TruthBinding::Reversed,
        euler: TruthEuler {
            axes: [Axis::Z, Axis::Y, Axis::X],
            order: [Angle::Yaw, Angle::Pitch, Angle::Roll],
            signs: [Sign::Plus, Sign::Plus, Sign::Minus],
            roll_offset: crate::lens::QuarterTurn::Minus90,
        },
        ..x5_like_planted()
    };
    let rung3 = InsvSpec::rung3();
    let mut rig = compose(&cal, &planted, 0, [X5_LIKE_SIDE; 2]);
    // Block 1 reads track 1 − 1 = 0 under the reversed binding, and
    // compose leaves the lenses by track.
    let lens_b = &mut rig.lenses[0];
    lens_b.to_rig *= DQuat::from_rotation_z(roll_deg.to_radians());
    rig.scene_radius_m = Some(1.0 / Tune::default().q_per_m);
    InsvSpec {
        name: format!(
            "VID_20250101_123000_00_{:04}.insv",
            (5000.0 + roll_deg * 100.0).round() as u64
        ),
        rig,
        records: Records::x5_like(
            std::slice::from_ref(&cal),
            &planted,
            rung3.frames,
            rung3.rate,
        ),
        calib: planted,
        ..rung3
    }
}

/// The exposure match's twin (M3 plan 16): [`x5_row_spec`]`(0.0)`'s
/// camera, binding and pattern composed at `[side; 2]`, as
/// `x5_like_spec` composes at its side; `frames` frames at `rate`;
/// [`Records::x5_like`] of the same calibration at that count and rate,
/// an exposure item a frame; block 1's lens, track 0's under the
/// reversed binding, given the linear gain `gain` by channel through its
/// [`crate::lens::LensTruth::gain`], track 1's left at ones; no LRV; and
/// a name of its own, `VID_20250101_120000_00_015.insv`, which a test
/// writing two such files into one folder changes through
/// [`InsvSpec::name`]. The scene is the row spec's, `SeamLines` on a
/// sphere of 1 / [`Tune::default`]'s `q_per_m`, so that a project made
/// of the file as `project create` makes one stitches it as drawn.
///
/// A test plants the rest before [`write_insv`], changing this value
/// (`let mut spec = gained_spec(..)` and then the field, or `InsvSpec {
/// keyint: .., ..gained_spec(..) }`), never writing a spec of its own:
/// record 4's steps by editing `records.exposure[i].seconds`
/// ([`Records::exposure`], item i0 + n being frame n's, i0 the X5's
/// margin before the first frame), an LRV by setting `lrv:
/// Some(LrvSpec { side, quality })` ([`crate::insv::LrvSpec`], its rate
/// and length following the master's by the X5's rule), a keyframe
/// interval by [`InsvSpec::keyint`], and lens 1's late start by `fault:
/// Some(InsvFault::StartPtsDiffer)`
/// ([`crate::insv::InsvFault::StartPtsDiffer`]).
pub fn gained_spec(side: u32, frames: u32, rate: FrameRate, gain: [f64; 3]) -> InsvSpec {
    let row = x5_row_spec(0.0);
    let cal = x5_like();
    let mut rig = compose(&cal, &row.calib, 0, [side; 2]);
    rig.scene_radius_m = row.rig.scene_radius_m;
    // Block 1 reads track 1 − 1 = 0 under the row's reversed binding, and
    // compose leaves the lenses by track, each at unit gain.
    rig.lenses[0].gain = gain;
    InsvSpec {
        name: "VID_20250101_120000_00_015.insv".to_owned(),
        rig,
        frames,
        rate,
        records: Records::x5_like(std::slice::from_ref(&cal), &row.calib, frames, rate),
        lrv: None,
        ..row
    }
}

/// Rung 3's spec ([`InsvSpec::rung3`]) whose lens pictures move from
/// frame to frame in each lens, so that an export that shows a lens a
/// frame late differs from the reference (the frame-late controls of
/// rung 4, M3 plan section 12), where the still fixture's frames are all
/// alike.
///
/// The rig turns (its [`crate::lens::RigTruth::motion`]): about the
/// scene's +Y at 30° a second from its first frame to past its last,
/// 1.001° a frame at 29.97, so that the scene, and with it
/// each lens's whole picture, moves from each frame to the next in both
/// lenses. The scene is [`Pattern::Grid`], whose lines give the turn
/// something to move in every part of each lens's circle; it takes no
/// noise. The turn is in the pictures alone: the records (calibration,
/// rate, 8 frames, the planted conventions) are rung 3's, the rig's
/// lenses and their conventions are rung 3's at every instant, and
/// nothing of the file's trailer reads the motion, so the planted
/// geometry, the tune and every project's framing are the still
/// fixture's. The master is `VID_20250101_120000_00_006.insv`, a name no
/// other file of the workspace takes, so that it is written beside rung
/// 3's.
pub fn moving_spec() -> InsvSpec {
    let mut spec = InsvSpec {
        name: "VID_20250101_120000_00_006.insv".into(),
        pattern: Pattern::Grid,
        ..InsvSpec::rung3()
    };
    spec.rig.motion = Motion {
        fps: spec.rate.as_rational().to_f64(),
        turns: vec![Turn {
            start_s: 0.0,
            end_s: 10.0,
            axis: DVec3::Y,
            deg_per_s: 30.0,
        }],
    };
    spec
}
