//! `rig-fit` from a file to its report (M3 plan 8.9): a synthetic
//! camera's file with a planted geometry, decoded, fitted and judged in
//! one run of `spherecut_cli::fit::run`.
//!
//! Budget (M3 plan 4.1 rule 5): 45 s, from 34.6 s measured in the dev
//! profile on a 4-core cloud machine (2026-11-28), when the control was
//! the same file run without its planted geometry. With the control a
//! second file of its own (2026-11-29) the test took 26.8 s: 2.1 s and
//! 2.0 s to write the two files, 12.1 s for the run and 10.6 s for the
//! control's. The test prints its time against it. 19.6 has no row for
//! it.
//!
//! Its binary is in the heavy set, whole (`xtask/src/heavy.rs`, Pat's
//! choice of 2026-12-01): `cargo xtask check` leaves it out and says so,
//! and `cargo xtask check --merge`, run before every push to main, `cargo
//! xtask fit-matrix` and `cargo xtask heavy` run it. Plain `cargo test`
//! runs it as it runs any other test.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::Parser as _;
use spherecut_boundary as boundary;
use spherecut_cli::fit::{self, Args, RunOutput};
use spherecut_core::FrameRate;
use spherecut_render::seam::StripSpec;
use spherecut_render::seam::fit::{Entry, FitReport};
use spherecut_sphere::rig::{EulerConv, Extrinsics, Geometry, QuarterTurn};
use spherecut_synth::insv::{InsvSpec, Quality, Records, write_insv};
use spherecut_synth::lens::{
    PairOrder, Planted, Prism, PrismAt, PrismOrder, TruthBinding, TruthV6, X5_LIKE_SIDE, compose,
    x5_like_planted, x5_like_v6,
};
use spherecut_testkit::control::must_fail;

/// The run's budget, in seconds.
const BUDGET_S: f64 = 45.0;

/// A test's clock, which prints as the test ends how long it took.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        eprintln!(
            "{}: {:.3} s, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// The start of the name of each run's folder, before its process id.
const RUN: &str = "rig-fit-e2e-";

/// A folder of this test binary's, kept for the run. The folders of
/// runs that have ended go first, so that they don't pile up.
fn tmp() -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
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
    let d = root.join(format!("{RUN}{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The two of the 21 V6 readings under which `x5_like_v6`'s frame
/// doesn't cut the image circle on every side (synth's `V6_UNCUT`),
/// which no planted truth takes.
fn uncut(v6: &TruthV6) -> bool {
    let pair = v6.tangential.is_some_and(|t| t.pair == PairOrder::D6D5);
    let prism = v6.prism
        == Some(Prism {
            at: PrismAt::D9,
            order: PrismOrder::ByAxis,
        });
    pair && prism
}

/// xorshift64*, for the seeded draw.
fn draw(seed: u64, n: usize) -> usize {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % n
}

/// The seed of the planted geometry's reading.
const SEED: u64 = 36;

/// How many frames the run fits, and the side of each lens's picture:
/// rung 1's, at which `SeamLines`' 1° checker is 3.8 px wide. At
/// `InsvSpec::small()`'s 384² it is 1.9 px, and a fit of such a file
/// reads one sector of 24 and a residual of 0.000 px from every
/// candidate (measured).
const FRAMES: u32 = 10;
const SIDE: u32 = X5_LIKE_SIDE;

/// The strips the run reads: Tier 1's, the lenses' own scale at
/// [`SIDE`]. `rig-fit`'s own are Tier 2's, for footage five times that
/// size.
const SPEC: StripSpec = StripSpec::TIER1;

/// The geometry planted in the file: the X5-like camera's, bound the
/// other way from the table's row, under a seeded reading of V6's d5 to
/// d12 that reads a tangential pair, which the row's doesn't.
fn planted() -> Planted {
    let readings: Vec<TruthV6> = TruthV6::all()
        .filter(|v6| !uncut(v6) && v6.tangential.is_some())
        .collect();
    Planted {
        binding: TruthBinding::Direct,
        v6: readings[draw(SEED, readings.len())],
        ..x5_like_planted()
    }
}

/// What a run of `rig-fit` gave, and the report it wrote.
struct Ran {
    report: FitReport,
    entry: Entry,
    printed: String,
    seconds: f64,
    json: PathBuf,
}

/// The docs path the first run names with `--note`, which its entry's
/// evidence and the row it prints cite. No such note is written: the
/// run cites the path as given, and the table's own row cites another.
const NOTE: &str = "docs/research/m3/fit-planted.md";

/// `rig-fit <insv> --frames 0:10:1 --kind wall --wall 1.5 --given
/// <candidates> --json <report>`, in process, with `--note <note>
/// --known-row` where a note is given.
fn run(insv: &Path, dir: &Path, name: &str, given: &[Geometry], note: Option<&str>) -> Ran {
    let candidates = dir.join(format!("{name}-given.json"));
    std::fs::write(&candidates, serde_json::to_vec(given).unwrap()).unwrap();
    let json = dir.join(format!("{name}.json"));
    let frames = format!("0:{FRAMES}:1");
    let mut line: Vec<&std::ffi::OsStr> = [
        "rig-fit".as_ref(),
        insv.as_os_str(),
        "--frames".as_ref(),
        frames.as_ref(),
        "--kind".as_ref(),
        "wall".as_ref(),
        "--wall".as_ref(),
        "1.5".as_ref(),
        "--given".as_ref(),
        candidates.as_os_str(),
        "--json".as_ref(),
        json.as_os_str(),
    ]
    .to_vec();
    if let Some(note) = note {
        let asked: [&std::ffi::OsStr; 3] =
            ["--note".as_ref(), note.as_ref(), "--known-row".as_ref()];
        line.extend(asked);
    }
    let args = Args::try_parse_from(line).unwrap();
    let mut out = Vec::new();
    let began = Instant::now();
    let ran = fit::run_on(&args, &mut out, &SPEC).unwrap();
    let seconds = began.elapsed().as_secs_f64();
    let RunOutput::Fit { report, entry } = ran else {
        panic!("a fit's output");
    };
    // What the run wrote is what it handed back.
    let written = fit::read_json(&json).unwrap();
    assert_eq!(written.entry, *entry);
    Ran {
        report: *report,
        entry: *entry,
        printed: String::from_utf8(out).unwrap(),
        seconds,
        json,
    }
}

/// Whether a run's entry cites `note`, the docs path `--note` gave, and
/// not the report it wrote, and the row it printed holds that evidence
/// word for word: the row `--known-row` prints is the one the table
/// takes, with no path of the machine it was run on in it (the M3.6
/// review's R17).
fn cites(ran: &Ran, note: &str) -> Result<(), String> {
    let evidence = &ran.entry.geometry.evidence;
    let report = ran.json.to_str().unwrap();
    if !evidence.ends_with(note) || evidence.contains(report) {
        return Err(format!("the entry's evidence is {evidence:?}"));
    }
    let line = format!("    evidence: {evidence:?},");
    match ran.printed.lines().any(|l| l == line) {
        true => Ok(()),
        false => Err(format!("no row with {line:?} in:\n{}", ran.printed)),
    }
}

/// Whether a run's first class holds `planted`'s binding, extrinsics
/// and turn axis, and its entry takes `planted`'s binding and reading.
fn names(ran: &Ran, planted: &Geometry) -> Result<(), String> {
    let of = |geo: &Geometry| (geo.binding, geo.extrinsics, geo.turn);
    let first = ran.report.classes.first().ok_or("no class")?;
    if !first.members.iter().any(|m| of(m) == of(planted)) {
        return Err(format!("the first class is {:?}", first.members));
    }
    let entry = &ran.entry.geometry;
    if (entry.binding, entry.v6) != (planted.binding, planted.v6) {
        return Err(format!("the entry is {entry:?}"));
    }
    Ok(())
}

/// The file `rig_fit_reports_a_planted_insv` fits, of the X5-like
/// camera under `planted`, written as `name` in `dir` with the noise of
/// `seed`.
fn planted_file(dir: &Path, name: &str, planted: Planted, seed: u64) -> PathBuf {
    let cal = x5_like_v6();
    let (frames, rate) = (FRAMES + 1, FrameRate::FPS_29_97);
    let mut rig = compose(&cal, &planted, 0, [SIDE; 2]);
    rig.scene_radius_m = Some(1.5);
    let spec = InsvSpec {
        name: name.into(),
        rig,
        frames,
        quality: Quality::CameraLike { crf: 23 },
        records: Records::x5_like(&[cal], &planted, frames, rate),
        calib: planted,
        keyint: Some(2),
        noise: Some(seed),
        ..InsvSpec::small()
    };
    std::fs::create_dir_all(dir).unwrap();
    write_insv(&spec, dir).unwrap().master
}

/// The noise seed of the control's file: [`SEED`] and its lenses' and
/// LRV's seeds (the seed, + 2 and + 4) apart from the first file's, which
/// a seed one off would share where synth's noise sets the low bit.
const CONTROL_SEED: u64 = SEED + 8;

/// A file of a planted geometry, given to `rig-fit` with the planted
/// one among its candidates, comes back with that geometry's class
/// first and an entry that names it.
///
/// The file is `InsvSpec::small()`'s at rung 1's size, 2 × 768², of
/// the X5-like camera as a V6 calibration under [`planted`], 1.5 m from
/// everything: 11 frames at rest with camera-like noise at CRF 23, an
/// IDR every 2 frames. The table's row for its model is the run's base,
/// and the planted geometry differs from it in its binding, its reading
/// and so its rotation, which the binding composes. The run is
/// `rig-fit`'s own on Tier 1's strips ([`fit::run_on`]): it decodes the
/// file, fits 10 frames as a wall's, with the level from the horizon
/// rule and the quarter turn from the up-and-down rule, applies 8.6's
/// rules and writes its report. Its candidates are four, each scored:
/// the planted geometry's three neighbours, the same bound the other
/// way, the base and the planted with its roll offset a quarter turn
/// on, and the planted geometry last. The first class holds the planted
/// geometry, and the entry takes its binding and its reading, which
/// stage J ranks among all 21 whatever the candidates read. The run
/// names a note (`--note`, [`NOTE`]) and asks for the table's row
/// (`--known-row`): the entry's evidence cites the note, not the report
/// written, and the row printed holds that evidence ([`cites`]).
///
/// Control: a second file, planted as the first bound the other way
/// (the first run's own neighbour, `swapped`), given the same four
/// candidates with the first file's planted geometry first. Its run
/// must name its own planted geometry, and the check that the first
/// run passed, naming the first file's, must fail on it: the fit ranks
/// the files' pictures, not the order of its candidates. It names no
/// note, and its evidence, citing its report, fails [`cites`].
#[test]
fn rig_fit_reports_a_planted_insv() {
    let _time = timed("rig_fit_reports_a_planted_insv");
    let dir = tmp();
    let (cal, planted) = (x5_like_v6(), planted());
    let began = Instant::now();
    let insv = planted_file(&dir, "VID_20250101_120000_00_036.insv", planted, SEED);
    let write_s = began.elapsed().as_secs_f64();

    let base = fit::input(&insv, Vec::new(), None).unwrap().base;
    let truth = boundary::geometry(&planted, cal.generation());
    assert_eq!(base.generation, truth.generation);
    assert_ne!(
        base.binding, truth.binding,
        "the table's row binds as the truth"
    );
    assert_ne!(base.v6, truth.v6, "the table's row reads as the truth");
    let swapped = Geometry {
        binding: base.binding,
        ..truth.clone()
    };
    let Extrinsics::Stored(conv) = truth.extrinsics else {
        panic!("a planted convention");
    };
    assert_ne!(conv.roll_offset, QuarterTurn::Zero);
    let rolled = Geometry {
        extrinsics: Extrinsics::Stored(EulerConv {
            roll_offset: QuarterTurn::Zero,
            ..conv
        }),
        ..truth.clone()
    };
    let given = vec![swapped.clone(), base.clone(), rolled.clone(), truth.clone()];

    let with = run(&insv, &dir, "with", &given, Some(NOTE));
    eprintln!("{}", with.printed);
    scored_all(&with, given.len()).unwrap();
    names(&with, &truth).unwrap();
    cites(&with, NOTE).unwrap();

    // Control: the file planted as `swapped`, with the first file's
    // planted geometry first among the same four.
    let control_began = Instant::now();
    let reversed = Planted {
        binding: TruthBinding::Reversed,
        ..planted
    };
    assert_eq!(
        boundary::geometry(&reversed, cal.generation()),
        swapped,
        "the control's file is planted as the first's neighbour"
    );
    let other = planted_file(
        &dir.join("control"),
        "VID_20250101_120000_00_037.insv",
        reversed,
        CONTROL_SEED,
    );
    let control_write_s = control_began.elapsed().as_secs_f64();
    let given = vec![truth.clone(), swapped.clone(), base.clone(), rolled];
    let control = run(&other, &dir, "control", &given, None);
    eprintln!("{}", control.printed);
    scored_all(&control, given.len()).unwrap();
    names(&control, &swapped).unwrap();
    must_fail(
        "the file planted as the first's neighbour, named as the first file's planted geometry",
        names(&control, &truth),
    );
    must_fail(
        "the control's run, which names no note, citing the first's",
        cites(&control, NOTE),
    );
    eprintln!(
        "the file written in {write_s:.2} s, the control's in {control_write_s:.2} s; the run \
         {:.2} s (the fit {:.2} s), the control's {:.2} s (the fit {:.2} s)",
        with.seconds, with.report.cost.wall_s, control.seconds, control.report.cost.wall_s
    );
}

/// Whether a run's stage G scored each of its `given` candidates, and
/// those alone.
fn scored_all(ran: &Ran, given: usize) -> Result<(), String> {
    let gross = ran.report.gross.as_ref().ok_or("no stage G")?;
    match (gross.space, gross.dropped, gross.scored) == (given, 0, given) {
        true => Ok(()),
        false => Err(format!(
            "stage G's space {}, {} dropped and {} scored, of {given} given",
            gross.space, gross.dropped, gross.scored
        )),
    }
}
