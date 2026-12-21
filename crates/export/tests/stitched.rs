//! Rung 4 of the M3 plan's 4.2: the export of a camera's pair, stitched,
//! on 11.5's fixture and on its moving twin (synth's
//! `project::moving_spec`), flat on a side seam and 360, against the
//! reference rig built from synth's truth through
//! `spherecut_boundary::sphere_rig`, never read from the project (4.1
//! rule 2), rendered by `StillRenderer::render_yuv` of the pair
//! (`common::pair_references`). Section 12's four controls must each
//! miss: lens 1 a frame late, both a frame late, the tune dropped, and
//! gains off on the Auto project; the frame-late controls run on the
//! moving twin, where a late frame differs, since the still fixture's
//! frames are all alike. A fifth, the gains read at the output frame's
//! clip time in place of the held pair's (the M3.11 review's R11), runs
//! on the Auto project trimmed to start a frame and a half in, with an
//! Auto track that zigzags from frame to frame. The parity of section
//! 16, `rung4_auto_twin_matches_its_zero_phase_track`, holds an export of
//! a zero-phase Auto track to that track's reference, the one rung 5
//! holds the viewer to, and must miss a causal filter's. The twin's
//! pictures move because its rig turns, about 1° a frame, so that both
//! lenses move while its planted geometry and every project's framing
//! stay the fixture's (synth's `tests/project.rs` holds both).
//!
//! The outputs are the smallest presets: flat 1:1 at 1080 (1080 ×
//! 1080), turned 90° of yaw onto a side seam through the clip's
//! orientation key, and 360 at 3840 × 1920, every one of each file's 8
//! frames (7 where the trim takes a frame and a half), at High quality
//! through the software encoders.
//!
//! The suite prints each test's time against its budget (4.1 rule 5),
//! its share of 19.6's "export parity and controls ≤ 15 s (M3.11)", and
//! each export's time, worst frame, floor and margin.
//!
//! It is in xtask's heavy set (`xtask/src/heavy.rs`, Pat's choice of
//! 2026-12-01, DECISIONS D60): `cargo xtask check` leaves the binary out,
//! and `cargo xtask check --merge`, the check before every push to main,
//! and `cargo xtask heavy` run it whole. Plain `cargo test` runs it as
//! any other.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use common::{
    RUNG4_360_X264, RUNG4_360_X265, RUNG4_AUTO_FLAT_X264, RUNG4_AUTO_HELD_FLAT_X264,
    RUNG4_FLAT_X264, RUNG4_FLAT_X265, RUNG4_TWIN_360_X265, RUNG4_TWIN_FLAT_X264, Scratch,
    caps_spec, frames, glyph_caps, gpu, lens_frames, measure, orient, pair_references,
    pair_references_capped, run, worst,
};
use spherecut_core::project::{
    AnalysisInput, AnyKeys, Aspect, AudioChoice, Caps, Codec, Ease, Edit, EncoderChoice,
    ExportSettings, Gains, Key, KeyId, Orientation, Output, Project, Quality, Sampling,
};
use spherecut_core::time::{Rational, Time};
use spherecut_export::{Decoder, ExportFault, ExportJob, FramePlan};
use spherecut_media::backend::VideoFrame;
use spherecut_render::YuvLayout;
use spherecut_render::output::frame_views_at;
use spherecut_render::reference::sphere_dir;
use spherecut_render::seam::gain;
use spherecut_sphere::rig::Rig;
use spherecut_synth::project::{StitchFixture, moving_spec, stitch_fixture, stitch_fixture_of};
use spherecut_testkit::control::must_fail;

/// The suite's budget in seconds: rung 4 with every control, unit (c)'s
/// share of M3 plan 19.6's "export parity and controls ≤ 15 s (M3.11)"
/// row, on paper. As measured the suite runs far past it: 110.7 to
/// 114.8 s printed and 111.2 to 115.2 s real in three runs on
/// 2026-12-01 with the twin's 360 cell in Tier 1 ((user + sys) / 4 =
/// 84.7 to 90.2 s), and 107.9 s printed (108.9 s real) at the floors
/// blessed from them, where it took 74.9 to 79.6 s real before that
/// cell joined it (the M3.11 review's runs); the 360 exports at 3840 ×
/// 1920 on lavapipe are most of it. That overrun is why the suite is in
/// the heavy set (the module doc). It is printed against, never met by
/// cutting a check, a control or a fixture: each control is an export
/// of its own. M3.20's capped pair cell joined it at 58.6 to 63.9 s
/// printed alone in three runs (one export of 5.4 to 6.0 s and three
/// sets of eight pair references at 3840 × 1920, its two controls'
/// references among them); being in the heavy set, it takes nothing
/// from 19.6's caps row, and all of it is overrun here.
const BUDGET_S: f64 = 5.5;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A Tier 1 test's clock, which prints as the test ends how long it took
/// and how long the suite has run, against the suite's budget.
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
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

// The files.

/// The name of a run's folder, before the id of its process.
const RUN: &str = "export-stitched-";

/// A folder of this test binary's for its two files, kept for the run.
/// The folders of runs that have ended go first, so that they don't
/// pile up.
fn files_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        if let Ok(entries) = std::fs::read_dir(root) {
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
        let d = root.join(format!("{RUN}{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

/// One of rung 4's two files: 11.5's fixture of it, every frame of each
/// lens decoded in software, and the reference rig.
struct File {
    f: StitchFixture,
    lenses: [Vec<Arc<VideoFrame>>; 2],
    /// sphere's rig of synth's truth under the fixture's tune, never the
    /// project's (4.1 rule 2).
    rig: Rig,
}

impl File {
    /// `make`'s fixture, written into `dir` under `files_dir()`, printing
    /// how long it took.
    fn of(what: &str, make: impl FnOnce(&Path) -> StitchFixture, dir: &str) -> File {
        let began = Instant::now();
        let f = make(&files_dir().join(dir));
        let lenses = lens_frames(&f.files.master);
        let truth = spherecut_synth::rung::camera();
        let rig = spherecut_boundary::sphere_rig(
            &truth.cal,
            &f.spec.calib,
            &f.tune,
            f.front_track,
            f.sides,
        )
        .unwrap();
        eprintln!(
            "wrote {what} ({} bytes) and decoded its lenses in {:.3} s",
            std::fs::metadata(&f.files.master).unwrap().len(),
            began.elapsed().as_secs_f64()
        );
        File { f, lenses, rig }
    }
}

/// 11.5's fixture: rung 3's still file, written once a binary.
fn fixture() -> &'static File {
    static FILE: OnceLock<File> = OnceLock::new();
    FILE.get_or_init(|| {
        File::of(
            "11.5's fixture",
            |dir| stitch_fixture(dir).unwrap(),
            "fixture",
        )
    })
}

/// Its moving twin, written once a binary.
fn twin() -> &'static File {
    static FILE: OnceLock<File> = OnceLock::new();
    FILE.get_or_init(|| {
        File::of(
            "the moving twin",
            |dir| stitch_fixture_of(moving_spec(), dir).unwrap(),
            "twin",
        )
    })
}

// The cells.

/// Flat 1:1 at 1080, the smallest flat preset.
const FLAT: Output = Output::Flat {
    aspect: Aspect::Square,
    short_side: 1080,
};

/// 360 at 3840 × 1920, the smallest 360 preset, centred where the
/// fixture's projects look.
const SPHERE: Output = Output::Equirect {
    width: 3840,
    orientation: Orientation::IDENTITY,
};

/// The yaw a flat cell looks along: onto the side seam at +X, where the
/// lens looking along −Z meets the one looking along +Z.
const SEAM_YAW: f64 = 90.0;

/// `project` exporting `output` in `codec` at High quality through the
/// software encoder, without audio; a flat one turned onto the side seam
/// through its clip's one orientation key.
fn cell_project(project: &Project, output: Output, codec: Codec) -> Project {
    let mut p = project.clone();
    let (sequence, clip) = (p.the_sequence().id, p.the_clip().id);
    let mut edits = vec![
        Edit::SetOutput { sequence, output },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec,
                quality: Quality::High,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
    ];
    if matches!(output, Output::Flat { .. }) {
        edits.push(Edit::SetKeys {
            clip,
            keys: AnyKeys::Orientation(vec![Key {
                id: KeyId::NEW,
                at: Time::ZERO,
                value: orient(SEAM_YAW, 0.0),
                ease: Ease::LINEAR,
                spin: 0,
            }]),
        });
    }
    p.apply(&edits).unwrap();
    p
}

/// The checks a flat export's report names, in order (check.rs's
/// `Checked`), the colour check among them.
const FLAT_CHECKS: [&str; 12] = [
    "probe",
    "layout",
    "codec",
    "size",
    "frames",
    "duration",
    "rate",
    "color",
    "spherical",
    "audio",
    "ffmpeg_sphere",
    "ffmpeg_log",
];

/// A 360 export's.
const SPHERE_CHECKS: [&str; 14] = [
    "probe",
    "layout",
    "codec",
    "size",
    "frames",
    "duration",
    "rate",
    "color",
    "st3d",
    "sv3d",
    "v1",
    "audio",
    "ffmpeg_sphere",
    "ffmpeg_log",
];

/// One of rung 4's cells: a file's project exported at one output in one
/// codec, measured against the pair reference of the file's own numbers,
/// and held to its floor.
struct Cell<'a> {
    name: &'static str,
    file: &'a File,
    project: Project,
    gains: &'a Gains,
    floor: (f64, f64),
    /// The frames its export makes: each file's 8, unless its project's
    /// trim takes some.
    frames: u64,
    /// The reference, rendered at the first export, in its planes.
    want: Option<Vec<Vec<f64>>>,
}

impl<'a> Cell<'a> {
    fn new(
        name: &'static str,
        file: &'a File,
        auto: bool,
        output: Output,
        codec: Codec,
        floor: (f64, f64),
    ) -> Cell<'a> {
        let (project, gains) = if auto {
            (&file.f.auto, &file.f.auto_gains)
        } else {
            (&file.f.fixed, &file.f.fixed_gains)
        };
        Cell {
            name,
            file,
            project: cell_project(project, output, codec),
            gains,
            floor,
            frames: 8,
            want: None,
        }
    }

    /// The cell exported into `scratch` with `fault` in its job, decoded
    /// in software, its report and file checked: its frames at the size
    /// its output asks, in its codec's software encoder, the checks named for
    /// its output. Its decoded frames, their planes' layout, the export's
    /// time and whether its output is 360.
    fn exported(
        &self,
        scratch: &Scratch,
        what: &str,
        fault: ExportFault,
    ) -> (Vec<Arc<VideoFrame>>, YuvLayout, f64, bool) {
        let sequence = self.project.the_sequence();
        let (size, sphere) = (
            sequence.output.size(),
            matches!(sequence.output, Output::Equirect { .. }),
        );
        let encoder = match sequence.export.codec {
            Codec::H264 => "libx264",
            Codec::Hevc => "libx265",
            Codec::Av1 => "libsvtav1",
        };
        let out = scratch.0.join(format!("{}-{what}.mp4", self.name));
        let mut job = ExportJob::new(self.project.clone(), &out, gpu().clone());
        job.decoder = Decoder::Software;
        job.fault = fault;
        let began = Instant::now();
        let r = run(job).unwrap();
        let took = began.elapsed().as_secs_f64();
        assert_eq!(
            (r.frames, r.size, r.encoder),
            (self.frames, size, encoder),
            "{} {what}",
            self.name
        );
        let names: Vec<&str> = r.checks.iter().map(|c| c.name).collect();
        let want_names: &[&str] = if sphere { &SPHERE_CHECKS } else { &FLAT_CHECKS };
        assert_eq!(names, want_names, "{} {what}", self.name);
        let got = frames(&out);
        assert_eq!(
            got.len() as u64,
            self.frames,
            "{} {what}: frames decoded",
            self.name
        );
        std::fs::remove_file(&out).ok();
        let yuv = if r.ten_bit {
            YuvLayout::I010
        } else {
            YuvLayout::I420
        };
        (got, yuv, took, sphere)
    }

    /// The pair reference of the cell's frames with `gains`, in `yuv`.
    fn reference(&self, gains: &Gains, yuv: YuvLayout) -> Vec<Vec<f64>> {
        let all: Vec<u64> = (0..self.frames).collect();
        pair_references(
            gpu(),
            &self.project,
            &self.file.lenses,
            &self.file.rig,
            gains,
            yuv,
            &all,
        )
    }

    /// The cell exported into `scratch` with `fault` in its job, as
    /// [`Cell::exported`] checks it. Its worst frame's luma PSNR and SSIM
    /// against the reference, rendered at the first export from the
    /// cell's gains and kept, printed with the export's time.
    fn export(&mut self, scratch: &Scratch, what: &str, fault: ExportFault) -> (f64, f64) {
        let (got, yuv, took, sphere) = self.exported(scratch, what, fault);
        if self.want.is_none() {
            self.want = Some(self.reference(self.gains, yuv));
        }
        let w = worst_of(&got, self.want.as_deref().unwrap_or_default());
        eprintln!(
            "{} {what}: exported in {took:.3} s ({}), worst luma PSNR {:.2} dB, SSIM {:.5}; floor \
             {} dB, {}",
            self.name,
            if sphere { "360" } else { "flat" },
            w.0,
            w.1,
            self.floor.0,
            self.floor.1
        );
        w
    }

    /// The cell exported once into `scratch` with no fault, as
    /// [`Cell::exported`] checks it, and its worst frame measured against
    /// two references: that of the cell's own gains, rendered and kept as
    /// [`Cell::export`] keeps it, then that of `other`, rendered for this
    /// export alone. Each printed with the export's time.
    fn export_against(&mut self, scratch: &Scratch, what: &str, other: &Gains) -> [(f64, f64); 2] {
        let (got, yuv, took, sphere) = self.exported(scratch, what, ExportFault::default());
        if self.want.is_none() {
            self.want = Some(self.reference(self.gains, yuv));
        }
        let own = worst_of(&got, self.want.as_deref().unwrap_or_default());
        let theirs = worst_of(&got, &self.reference(other, yuv));
        for (against, w) in [("its own gains", own), ("the other gains", theirs)] {
            eprintln!(
                "{} {what}: exported in {took:.3} s ({}), against {against}: worst luma PSNR \
                 {:.2} dB, SSIM {:.5}; floor {} dB, {}",
                self.name,
                if sphere { "360" } else { "flat" },
                w.0,
                w.1,
                self.floor.0,
                self.floor.1
            );
        }
        [own, theirs]
    }

    /// The cell's passing export, held to its floor.
    fn passes(&mut self, scratch: &Scratch) {
        let w = self.export(scratch, "passing", ExportFault::default());
        within(w, self.floor).unwrap();
        eprintln!(
            "{}: {:.2} dB and {:.5} above its floor",
            self.name,
            w.0 - self.floor.0,
            w.1 - self.floor.1
        );
    }

    /// The cell exported with `fault`, a control, which must miss the
    /// floor its passing export keeps: under it in PSNR, SSIM or both.
    fn misses(&mut self, scratch: &Scratch, what: &str, fault: ExportFault) {
        let w = self.export(scratch, what, fault);
        let why = must_fail(
            &format!("{} {what} keeps its floor", self.name),
            within(w, self.floor),
        );
        eprintln!(
            "{} {what}: missed ({why}): {:.2} dB and {:.5} under its floor",
            self.name,
            self.floor.0 - w.0,
            self.floor.1 - w.1
        );
    }
}

/// The worst of `got`'s frames' luma PSNR and SSIM against `want`'s
/// planes, frame by frame.
fn worst_of(got: &[Arc<VideoFrame>], want: &[Vec<f64>]) -> (f64, f64) {
    worst(&measure(
        got.iter()
            .map(|g| g.as_ref())
            .zip(want.iter().map(Vec::as_slice)),
    ))
}

/// Whether a worst frame keeps `floor`, PSNR and SSIM both; when not,
/// which it misses.
fn within((psnr, ssim): (f64, f64), (floor_psnr, floor_ssim): (f64, f64)) -> Result<(), String> {
    match (psnr >= floor_psnr, ssim >= floor_ssim) {
        (true, true) => Ok(()),
        (false, true) => Err(format!("PSNR {psnr:.2} < {floor_psnr}")),
        (true, false) => Err(format!("SSIM {ssim:.5} < {floor_ssim}")),
        (false, false) => Err(format!(
            "PSNR {psnr:.2} < {floor_psnr} and SSIM {ssim:.5} < {floor_ssim}"
        )),
    }
}

/// Lens 1 a frame late.
fn lens_1_late() -> ExportFault {
    ExportFault {
        late: [0, 1],
        ..ExportFault::default()
    }
}

/// The tune dropped.
fn tune_dropped() -> ExportFault {
    ExportFault {
        default_tune: true,
        ..ExportFault::default()
    }
}

/// The pixels of `project`'s first output frame that both lenses weigh
/// by `Rig::weights` on `rig` at LOD 0, each through its centre, and the
/// frame's pixels.
fn blended(project: &Project, rig: &Rig) -> (usize, usize) {
    let sequence = project.the_sequence();
    let clip = project.the_clip();
    let size = sequence.output.size();
    let plan = FramePlan::new(clip.source, sequence.rate).unwrap();
    let views = frame_views_at(
        &clip.view,
        project.targets(),
        &sequence.output,
        size,
        plan.source_time(0).unwrap().to_secs_f64(),
        plan.rate().frame_duration().to_secs_f64(),
        false,
    );
    let view = &views.views[0];
    let mut n = 0;
    for y in 0..size.1 {
        for x in 0..size.0 {
            let d = sphere_dir(view, size, f64::from(x) + 0.5, f64::from(y) + 0.5);
            let w = rig.weights(d, [0.0; 2]);
            n += usize::from(w[0] > 0.0 && w[1] > 0.0);
        }
    }
    (n, (size.0 * size.1) as usize)
}

/// Rung 4's flat cells: 11.5's fixture's Fixed project in libx264 and in
/// libx265 and the twin's in libx264, 1080 × 1080 looking 90° of yaw
/// onto the side seam at +X, each within its floor against the pair
/// reference. The share of the picture both lenses weigh is printed and
/// must not be nothing. Controls, each its passing export with one fault
/// in its job, each required to miss that export's floor: on the twin's
/// cell, lens 1 a frame late and both a frame late; on each of the three
/// cells, the tune dropped.
#[test]
fn rung4_flat_on_a_side_seam_matches_the_reference_rig() {
    let _time = timed("rung4_flat_on_a_side_seam_matches_the_reference_rig");
    let scratch = Scratch::new("rung4-flat");
    let (fx, tw) = (fixture(), twin());
    let mut x264 = Cell::new(
        "fixture-flat-x264",
        fx,
        false,
        FLAT,
        Codec::H264,
        RUNG4_FLAT_X264,
    );
    let (n, all) = blended(&x264.project, &fx.rig);
    eprintln!(
        "the flat view blends {n} of its {all} pixels ({:.2} %)",
        100.0 * n as f64 / all as f64
    );
    assert!(n > 0, "the flat view blends no pixel");
    let mut x265 = Cell::new(
        "fixture-flat-x265",
        fx,
        false,
        FLAT,
        Codec::Hevc,
        RUNG4_FLAT_X265,
    );
    let mut twin_x264 = Cell::new(
        "twin-flat-x264",
        tw,
        false,
        FLAT,
        Codec::H264,
        RUNG4_TWIN_FLAT_X264,
    );
    for cell in [&mut x264, &mut x265, &mut twin_x264] {
        cell.passes(&scratch);
    }
    twin_x264.misses(&scratch, "lens 1 late", lens_1_late());
    twin_x264.misses(
        &scratch,
        "both late",
        ExportFault {
            late: [1, 1],
            ..ExportFault::default()
        },
    );
    for cell in [&mut x264, &mut x265, &mut twin_x264] {
        cell.misses(&scratch, "tune dropped", tune_dropped());
    }
}

/// Rung 4's 360 cells on 11.5's fixture: its Fixed project in libx265
/// and in libx264, 3840 × 1920, which sees both side seams, each within
/// its floor against the pair reference. Control on each, required to
/// miss its passing export's floor: the tune dropped. The twin's 360
/// cell, which the frame-late control needs, is
/// `rung4_360_on_the_moving_twin_matches_the_reference_rig`, a test of
/// its own so that the binary runs it beside these.
#[test]
fn rung4_360_matches_the_reference_rig() {
    let _time = timed("rung4_360_matches_the_reference_rig");
    let scratch = Scratch::new("rung4-360");
    let fx = fixture();
    let mut x265 = Cell::new(
        "fixture-360-x265",
        fx,
        false,
        SPHERE,
        Codec::Hevc,
        RUNG4_360_X265,
    );
    let mut x264 = Cell::new(
        "fixture-360-x264",
        fx,
        false,
        SPHERE,
        Codec::H264,
        RUNG4_360_X264,
    );
    for cell in [&mut x265, &mut x264] {
        cell.passes(&scratch);
    }
    for cell in [&mut x265, &mut x264] {
        cell.misses(&scratch, "tune dropped", tune_dropped());
    }
}

/// Rung 4's 360 cell on the moving twin: its Fixed project in libx265,
/// its output's default codec, 3840 × 1920, within its floor against the
/// pair reference. Controls, each required to miss that floor: lens 1 a
/// frame late, and the tune dropped.
#[test]
fn rung4_360_on_the_moving_twin_matches_the_reference_rig() {
    let _time = timed("rung4_360_on_the_moving_twin_matches_the_reference_rig");
    let scratch = Scratch::new("rung4-360-twin");
    let mut twin_x265 = Cell::new(
        "twin-360-x265",
        twin(),
        false,
        SPHERE,
        Codec::Hevc,
        RUNG4_TWIN_360_X265,
    );
    twin_x265.passes(&scratch);
    twin_x265.misses(&scratch, "lens 1 late", lens_1_late());
    twin_x265.misses(&scratch, "tune dropped", tune_dropped());
}

/// Rung 4's Auto cell: 11.5's fixture's Auto project, flat in libx264 on
/// the side seam, within its floor against the pair reference with the
/// Auto track's gains at each frame (`StitchFixture::auto_gains`).
/// Control: gains off, all ones, where the ramp's last frame moves each
/// lens by exp(±0.1), which must miss.
#[test]
fn rung4_auto_twin_reads_its_gains_at_each_frame() {
    let _time = timed("rung4_auto_twin_reads_its_gains_at_each_frame");
    let scratch = Scratch::new("rung4-auto");
    let mut auto = Cell::new(
        "fixture-auto-flat-x264",
        fixture(),
        true,
        FLAT,
        Codec::H264,
        RUNG4_AUTO_FLAT_X264,
    );
    auto.passes(&scratch);
    auto.misses(
        &scratch,
        "gains off",
        ExportFault {
            gains: Some([[1.0; 3]; 2]),
            ..ExportFault::default()
        },
    );
}

/// The export reads a pair's gains at the held pair's clip time, never
/// the output frame's (the M3.11 review's R11): 11.5's fixture's Auto
/// project, flat in libx264 on the side seam, with an Auto track at the
/// file's rate whose log ratio zigzags 0, 0.4, 0, 0.4 from sample to
/// sample, trimmed to start a frame and a half into the file, so that
/// output frame n holds the file's frame n + 1 while its own clip time
/// is half a frame later (and its sequence time a frame earlier): its 7
/// frames within the cell's floor against the pair reference with those
/// gains read at each held frame's time.
///
/// Control: the gains read at the output frame's clip time
/// (`ExportFault::gains_at_output`), half a sample off the held frame's
/// and a log ratio of 0.2 from it, which must miss.
#[test]
fn rung4_auto_twin_holds_its_gains_with_its_frame() {
    let _time = timed("rung4_auto_twin_holds_its_gains_with_its_frame");
    let scratch = Scratch::new("rung4-auto-held");
    let fx = fixture();
    let Gains::Auto {
        rate_hz,
        basis,
        input,
        estimator,
        ..
    } = &fx.f.auto_gains
    else {
        panic!("the fixture's Auto gains are {:?}", fx.f.auto_gains);
    };
    let zigzag = Gains::Auto {
        rate_hz: *rate_hz,
        log_ratio: (0..fx.f.spec.frames)
            .map(|i| [if i % 2 == 1 { 0.4 } else { 0.0 }; 3])
            .collect(),
        basis: basis.clone(),
        input: input.clone(),
        estimator: *estimator,
    };
    let rate = fx.f.auto.the_sequence().rate;
    let start = Time::seconds(
        rate.frame_duration()
            .as_rational()
            .checked_mul(Rational::new(3, 2).unwrap())
            .unwrap(),
    );
    let mut project = fx.f.auto.clone();
    let (media, clip) = (project.the_clip().media, project.the_clip().id);
    project
        .apply(&[
            Edit::SetStitch {
                media,
                tune: None,
                gains: Some(zigzag.clone()),
                profile: None,
            },
            Edit::SetTrim {
                clip,
                start: Some(start),
                end: None,
            },
        ])
        .unwrap();
    let mut held = Cell {
        name: "fixture-auto-held-flat-x264",
        file: fx,
        project: cell_project(&project, FLAT, Codec::H264),
        gains: &zigzag,
        floor: RUNG4_AUTO_HELD_FLAT_X264,
        frames: 7,
        want: None,
    };
    held.passes(&scratch);
    held.misses(
        &scratch,
        "gains at the output frame's time",
        ExportFault {
            gains_at_output: true,
            ..ExportFault::default()
        },
    );
}

/// The samples of the parity cell's track: about 9.3 s at the 4 Hz
/// rate of 29.97 fps (every 7th frame, 4.28 Hz), so that both passes of
/// the zero-phase filter run far past the step at sample 1, and the
/// backward pass brings its settled value back to sample 0.
const ZERO_PHASE_SAMPLES: usize = 40;

/// What a viewer with a causal filter would show of `raw` (M3 plan 16's
/// control): the forward half of `gain::smooth`'s rule alone, a one-pole
/// with τ = `gain::TAU_S` at `rate_hz`, from sample 0 (which it keeps),
/// y[n] = y[n−1] + k (x[n] − y[n−1]) with k = 1 − exp(−1 / (`rate_hz` ·
/// τ)), each value through `gain::to_f32`.
fn causal(raw: &[[f64; 3]], rate_hz: f64) -> Vec<[f32; 3]> {
    let k = 1.0 - (-1.0 / (rate_hz * gain::TAU_S)).exp();
    let mut y = raw.first().copied().unwrap_or_default();
    raw.iter()
        .map(|x| {
            for (y, x) in y.iter_mut().zip(x) {
                *y += k * (x - *y);
            }
            y.map(gain::to_f32)
        })
        .collect()
}

/// Parity of an Auto export with the preview (M3 plan 16: "an export
/// with Auto equals the preview (control: a viewer with a causal filter
/// fails it)"): 11.5's fixture's Auto project, flat in libx264 on the
/// side seam, with a stored Auto track that `gain::smooth` makes at the
/// 4 Hz rate of every 7th frame from raw ratios that step at the track's
/// start, 0 at sample 0 and 0.4 from sample 1 for `ZERO_PHASE_SAMPLES`,
/// so that the file's 8 frames lie between samples 0 and 1, where the
/// zero phase has already moved toward 0.4. Exported once, its 8 frames
/// within `RUNG4_AUTO_FLAT_X264` against the pair reference of that
/// stored track, the reference rung 5 holds the window's viewer to.
/// Each frame's log ratio under both filters is printed.
///
/// Control: the same export against the reference of the test's own
/// causal pass over the same ratios (`causal`), which stays near 0 over
/// those frames and stands for a viewer with a causal filter, must miss.
#[test]
fn rung4_auto_twin_matches_its_zero_phase_track() {
    let _time = timed("rung4_auto_twin_matches_its_zero_phase_track");
    let scratch = Scratch::new("rung4-auto-zero-phase");
    let fx = fixture();
    let Gains::Auto { basis, input, .. } = &fx.f.auto_gains else {
        panic!("the fixture's Auto gains are {:?}", fx.f.auto_gains);
    };
    let rate = fx.f.auto.the_sequence().rate;
    let n = gain::every_n(rate);
    assert_eq!(
        n, 7,
        "the fixture's rate, {rate:?}, samples every {n}th frame"
    );
    let rate_hz = gain::sample_rate_hz(rate, n);
    let raw: Vec<[f64; 3]> = (0..ZERO_PHASE_SAMPLES)
        .map(|i| [if i == 0 { 0.0 } else { 0.4 }; 3])
        .collect();
    let track = |log_ratio: Vec<[f32; 3]>| Gains::Auto {
        rate_hz,
        log_ratio,
        basis: basis.clone(),
        input: AnalysisInput {
            frames: Sampling::Every { n },
            ..input.clone()
        },
        estimator: gain::ESTIMATOR,
    };
    let zero_phase = track(
        gain::smooth(&raw, rate_hz, &[0])
            .into_iter()
            .map(|l| l.map(gain::to_f32))
            .collect(),
    );
    let causal_gains = track(causal(&raw, rate_hz));
    eprintln!(
        "{ZERO_PHASE_SAMPLES} samples at {rate_hz:.4} Hz ({:.2} s)",
        ZERO_PHASE_SAMPLES as f64 / rate_hz
    );
    let l = |g: &Gains, t: Time| 2.0 * g.at(t)[0][1].ln();
    for (k, frame) in fx.lenses[0].iter().take(8).enumerate() {
        eprintln!(
            "frame {k} at {:.4} s: log ratio {:.4} zero phase, {:.4} causal",
            frame.time.to_secs_f64(),
            l(&zero_phase, frame.time),
            l(&causal_gains, frame.time)
        );
    }
    let mut project = fx.f.auto.clone();
    let media = project.the_clip().media;
    project
        .apply(&[Edit::SetStitch {
            media,
            tune: None,
            gains: Some(zero_phase.clone()),
            profile: None,
        }])
        .unwrap();
    let mut cell = Cell {
        name: "fixture-auto-zero-phase-flat-x264",
        file: fx,
        project: cell_project(&project, FLAT, Codec::H264),
        gains: &zero_phase,
        floor: RUNG4_AUTO_FLAT_X264,
        frames: 8,
        want: None,
    };
    let [own, theirs] = cell.export_against(&scratch, "passing", &causal_gains);
    let why = must_fail(
        "the export keeps its floor against a causal filter's track",
        within(theirs, cell.floor),
    );
    eprintln!(
        "{} against the causal track: missed ({why}): {:.2} dB and {:.5} under its floor",
        cell.name,
        cell.floor.0 - theirs.0,
        cell.floor.1 - theirs.1
    );
    within(own, cell.floor).unwrap();
    eprintln!(
        "{} against its own track: {:.2} dB and {:.5} above its floor",
        cell.name,
        own.0 - cell.floor.0,
        own.1 - cell.floor.1
    );
}

/// The capped pair cell's floor (D52): its worst frame over three runs,
/// less 3 dB and 0.003. Measured at M3.20 on lavapipe, the same each
/// run: 49.37 dB, 0.99700.
const RUNG4_CAPPED_360_X264: (f64, f64) = (46.37, 0.994);

/// Parity with a patch for a camera's pair (M3.20): 11.5's fixture's
/// Fixed project at 3840 × 1920 through libx264, as
/// `rung4_360_matches_the_reference_rig`'s x264 cell, every one of its 8
/// frames, its nadir a glyph patch PNG (written at run time) turned 30°
/// and its zenith a fill, both 25°; held to the pair reference rendered
/// with the caps the test loaded itself (`pair_references_capped`), so a
/// pair export's caps, through the render stage's `Frames::Pair` arm,
/// are held by an export.
///
/// Controls, each a reference render that must miss the floor: the pair
/// reference with its caps off, and with the patch turned 10°.
#[test]
fn rung4_a_capped_pair_matches_the_reference_rig() {
    let _time = timed("rung4_a_capped_pair_matches_the_reference_rig");
    let scratch = Scratch::new("rung4-capped");
    let fx = fixture();
    let mut cell = Cell::new(
        "fixture-360-x264-capped",
        fx,
        false,
        SPHERE,
        Codec::H264,
        RUNG4_CAPPED_360_X264,
    );
    let caps = glyph_caps(&scratch.0.join("glyph.png"), 128, 25.0, 30.0);
    let media = cell.project.the_clip().media;
    cell.project
        .apply(&[Edit::SetCaps {
            media,
            caps: caps.clone(),
        }])
        .unwrap();
    let (got, yuv, took, sphere) = cell.exported(&scratch, "capped", ExportFault::default());
    assert!(sphere);
    let all: Vec<u64> = (0..cell.frames).collect();
    let reference = |caps: Option<&Caps>| {
        let spec = caps.map(caps_spec);
        pair_references_capped(
            gpu(),
            &cell.project,
            &fx.lenses,
            &fx.rig,
            cell.gains,
            yuv,
            &all,
            spec.as_ref(),
        )
    };
    let w = worst_of(&got, &reference(Some(&caps)));
    eprintln!(
        "{}: exported in {took:.3} s, worst luma PSNR {:.2} dB, SSIM {:.5}; floor {} dB, {}; \
         margin {:.2} dB, {:.5}",
        cell.name,
        w.0,
        w.1,
        cell.floor.0,
        cell.floor.1,
        w.0 - cell.floor.0,
        w.1 - cell.floor.1
    );
    within(w, cell.floor).unwrap();
    let turned = glyph_caps(&scratch.0.join("turned.png"), 128, 25.0, 40.0);
    for (what, caps) in [("caps off", None), ("the patch turned 10°", Some(&turned))] {
        let off = worst_of(&got, &reference(caps));
        let why = must_fail(
            &format!("{} against the reference with {what}", cell.name),
            within(off, cell.floor),
        );
        eprintln!("{} against {what}: missed ({why})", cell.name);
    }
}
