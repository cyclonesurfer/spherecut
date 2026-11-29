//! Tier 2c: the fit on Pat's X5 clips (M3 plan 8.6, 8.8, 4.3's P-TRK and
//! 3.2's U13). They need `SPHERECUT_SAMPLES` and the CPU only, and run
//! one at a time:
//!
//! ```text
//! SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5 \
//!   cargo test -p spherecut-cli --test tier2_fit -- --ignored <name>
//! ```
//!
//! Each prints what 19.4 records of it before it asserts anything, and
//! `rig_fit_clip8_10_provisional` leaves its reports in the target
//! directory's `tmp/tier2_fit`, where a note reads them.
//!
//! `the_provisional_checks_read_made_reports` is the Tier 1 half of
//! `rig_fit_clip8_10_provisional`: the checks that test holds a report,
//! an entry and the table's row to, on reports and entries made by
//! hand, each with its control; and `the_offset_gate_needs_two_windows`
//! holds `samples_lens_offset_is_zero`'s rule to sweeps made by hand.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::{FRAC_PI_2, PI};
use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::Parser as _;
use glam::{DQuat, DVec2, DVec3};
use serde_json::Value;
use spherecut_agent::still;
use spherecut_camera::insta360::known::Known;
use spherecut_camera::insta360::limits::MAX_METADATA;
use spherecut_camera::insta360::{Window, parse_metadata, read_record, read_trailer, thumbnail};
use spherecut_cli::fit::{self, Args, FitCliError, LensOffset, OffsetPlan, RunOutput, Written};
use spherecut_core::FrameRate;
use spherecut_core::video::{SampleBytes, VideoPlanes};
use spherecut_media::Source;
use spherecut_render::ViewParams;
use spherecut_render::reference::{ImageF64, LensPair, RigOptions, render_rig_of};
use spherecut_render::seam::StripSpec;
use spherecut_render::seam::fit::fine::SIGMA_FLOOR_PX;
use spherecut_render::seam::fit::judge::GROSS_NCC;
use spherecut_render::seam::fit::offset::Sweep;
use spherecut_render::seam::fit::outside::Registration;
use spherecut_render::seam::fit::{
    self as engine, Depths, Entry, Fine, FitError, FitInput, FitReport, FramePair, Gross, Kind,
    Question, QuestionId, VERSION, gross, outside,
};
use spherecut_render::seam::predict::SceneDepth;
use spherecut_sphere::fisheye::V6Reading;
use spherecut_sphere::rig::{
    Binding, Calibration, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, LensCalib,
    QuarterTurn, Rig, Status, TranslationConv, TurnAxis,
};
use spherecut_synth::Pattern;
use spherecut_synth::insv::{InsvSpec, Records, write_insv};
use spherecut_synth::lens::{
    Motion, Planted, TruthBinding, Turn as Pan, compose, x5_like, x5_like_planted,
};
use spherecut_testkit::control::{Comparison, at_least, at_most, must_fail};
use spherecut_testkit::{samples, tier2};

/// The folder the reports are left in.
fn out_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tier2_fit");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A run of `line`: what it printed, shown, and what it wrote or why it
/// didn't.
fn ran(line: &[&str]) -> Result<Written, FitCliError> {
    let began = Instant::now();
    let args = Args::try_parse_from(std::iter::once("rig-fit").chain(line.iter().copied()));
    let mut out = Vec::new();
    let ran = fit::run(&args.unwrap(), &mut out);
    println!("rig-fit {}", line.join(" "));
    println!("{}", String::from_utf8_lossy(&out));
    println!("the run took {:.1} s", began.elapsed().as_secs_f64());
    match ran? {
        RunOutput::Fit { report, entry } => Ok(Written {
            report: *report,
            entry: *entry,
        }),
        RunOutput::Turns(turns) => panic!("{line:?} fitted nothing: {turns:?}"),
    }
}

/// Whether `path` holds `written`, as JSON.
fn holds(path: &Path, written: &Written) -> Result<(), String> {
    let value: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    if value == serde_json::to_value(written).unwrap() {
        Ok(())
    } else {
        Err(format!("{} holds another run's report", path.display()))
    }
}

/// Up to `most` of `frames`, spread evenly over them.
fn spread(frames: &[u32], most: usize) -> Vec<u32> {
    if frames.len() <= most || most < 2 {
        return frames.iter().copied().take(most.max(1)).collect();
    }
    (0..most)
        .map(|i| frames[i * (frames.len() - 1) / (most - 1)])
        .collect()
}

/// `frames` as `--frames` takes a list.
fn listed(frames: &[u32]) -> String {
    let list: Vec<String> = frames.iter().map(u32::to_string).collect();
    list.join(",")
}

/// The questions the decisiveness rule judges (8.4): the others have a
/// rule of their own, which reads no residual and has no σ.
const JUDGED: [QuestionId; 5] = [
    QuestionId::Q2b,
    QuestionId::Q5,
    QuestionId::Q6,
    QuestionId::V3V6,
    QuestionId::Tz,
];

/// 8.6's gross rule on a report: stage G's best band NCC is 0.6 or more.
fn gross_rule(best_ncc: f64) -> spherecut_testkit::control::Comparison<f64> {
    at_least(best_ncc, GROSS_NCC)
}

/// Whether a report's clip passes the gross rule; a report with no
/// stage G doesn't.
fn passes_gross(report: &FitReport) -> bool {
    let best = report.gross.as_ref().map_or(f64::NAN, |g| g.best_ncc);
    gross_rule(best).passes() == Some(true)
}

/// Whether `report` holds what 19.4 records of a wall's or a turning
/// clip's fit: its questions in [`QuestionId::ALL`]'s order, each once,
/// the gross rule, the binding and the Euler class among them; each one
/// the decisiveness rule judges with a σ of the floor at least (0.05 px
/// at 3840²), settled only where conditions 1 to 3 all hold, and open
/// otherwise; the gross rule's answer the one its NCC gives; and the
/// directions stage F leaves undetermined, both tilts among them where
/// q is free in each sector (8.4), each a unit vector.
fn stated(report: &FitReport) -> Result<(), String> {
    let place = |q: &Question| QuestionId::ALL.iter().position(|id| *id == q.id);
    let places: Vec<Option<usize>> = report.questions.iter().map(place).collect();
    if !places.windows(2).all(|pair| pair[0] < pair[1]) {
        let ids: Vec<QuestionId> = report.questions.iter().map(|q| q.id).collect();
        return Err(format!(
            "the questions aren't in the fit's order, each once: {ids:?}"
        ));
    }
    for asked in [QuestionId::Gross, QuestionId::Q2b, QuestionId::Q6] {
        if report.question(asked).is_none() {
            return Err(format!("the report doesn't speak to {asked:?}"));
        }
    }
    for q in &report.questions {
        if q.id == QuestionId::Gross && q.settled != passes_gross(report) {
            return Err(format!(
                "the gross rule is {} beside a best NCC of {:?}",
                if q.settled { "settled" } else { "open" },
                report.gross.as_ref().map(|g| g.best_ncc)
            ));
        }
        if !JUDGED.contains(&q.id) {
            continue;
        }
        // A NaN is no σ, and fails the comparison as a small one does.
        if !q.sigma_px.is_finite() || q.sigma_px < SIGMA_FLOOR_PX {
            return Err(format!(
                "{:?}: σ is {} px, under the floor of {SIGMA_FLOOR_PX} px",
                q.id, q.sigma_px
            ));
        }
        if q.settled && q.conditions != [true; 3] {
            return Err(format!(
                "{:?} is settled with conditions {:?}",
                q.id, q.conditions
            ));
        }
        if q.wins > q.sets {
            return Err(format!("{:?} wins {} of {} sets", q.id, q.wins, q.sets));
        }
    }
    let Some(fine) = &report.fine else {
        return Err("the report has no stage F, and so no undetermined directions".into());
    };
    let unit = |d: &[f64; 3]| (DVec3::from(*d).length() - 1.0).abs() <= 1e-6;
    if !fine.undetermined.iter().all(unit) {
        return Err(format!(
            "an undetermined direction isn't a unit vector: {:?}",
            fine.undetermined
        ));
    }
    let per_sector = matches!(report.kind, Kind::Wall | Kind::Turn);
    if per_sector && fine.undetermined.len() < 2 {
        return Err(format!(
            "q is free in each sector, which leaves both tilts undetermined, and the report \
             names {:?}",
            fine.undetermined
        ));
    }
    Ok(())
}

/// How far a fitted rotation of the table's row may lie from the
/// entry's, in degrees: stage J's floor, within which two rotations are
/// one class and render the same (8.4).
const ROW_ROTATION_DEG: f64 = 0.05;
/// How far a fitted translation may, in metres: a tenth of a
/// millimetre, 0.004° of parallax at clip 8's wall.
const ROW_TRANSLATION_M: f64 = 1e-4;
/// How far a fitted canvas scale may: 0.05 %, a fifth of what Q4 tells
/// two readings apart by (8.6).
const ROW_SCALE: f64 = 5e-4;

/// Whether `row`'s geometry is `entry`'s in every convention, in its
/// status and in its evidence: the same values, with a fitted rotation,
/// translation or scale within what the fit calls one answer
/// ([`ROW_ROTATION_DEG`], [`ROW_TRANSLATION_M`], [`ROW_SCALE`]), since a
/// fit that starts from the row it wrote steps to it again, not onto its
/// last digit. The evidence is the same words: `--known-row` prints the
/// row with the evidence citing the run's note (`--note`), and the table
/// takes that row as printed (the M3.6 review's R17).
fn same_conventions(row: &Geometry, entry: &Geometry) -> Result<(), String> {
    let canvas = match (row.canvas, entry.canvas) {
        (CanvasMap::Fitted { scale: a }, CanvasMap::Fitted { scale: b }) => {
            (a - b).abs() <= ROW_SCALE
        }
        (a, b) => a == b,
    };
    let extrinsics = match (row.extrinsics, entry.extrinsics) {
        (
            Extrinsics::Fitted {
                relative: a,
                translation_m: at,
            },
            Extrinsics::Fitted {
                relative: b,
                translation_m: bt,
            },
        ) => {
            a.angle_between(b).to_degrees() <= ROW_ROTATION_DEG
                && (at - bt).length() <= ROW_TRANSLATION_M
        }
        (a, b) => a == b,
    };
    let differs: Vec<&str> = [
        ("binding", row.binding == entry.binding),
        ("canvas", canvas),
        ("extrinsics", extrinsics),
        ("turn", row.turn == entry.turn),
        ("tz", row.tz == entry.tz),
        ("upright", row.upright == entry.upright),
        ("generation", row.generation == entry.generation),
        ("v6", row.v6 == entry.v6),
        ("status", row.status == entry.status),
        ("evidence", row.evidence == entry.evidence),
    ]
    .into_iter()
    .filter(|(_, same)| !same)
    .map(|(name, _)| name)
    .collect();
    if differs.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "they differ in {}: the row {row:?}, the entry {entry:?}",
            differs.join(", ")
        ))
    }
}

/// The placeholder the X5's row held before the fit (plan 3.2's
/// Meanwhile column, 5.3), for a file of `generation`, written out here
/// and not read from the table: what 8.6 keeps where the gross rule
/// fails.
fn placeholder(generation: Generation) -> Geometry {
    Geometry {
        binding: Binding::Reversed,
        canvas: CanvasMap::C,
        extrinsics: Extrinsics::Stored(EulerConv::PLACEHOLDER),
        turn: TurnAxis::Y,
        tz: TranslationConv::AsStored,
        upright: QuarterTurn::Zero,
        generation,
        v6: V6Reading::RADIAL_ONLY,
        status: Status::Provisional,
        evidence: "placeholder until the fit".into(),
    }
}

/// Whether the table's `row` for the camera is what clips 8 and 10
/// leave it (8.6, "M3.6 always writes an entry"): the verdict's
/// `entry`, geometry and `stitchable` both, or, where the gross rule
/// failed on both clips (`gross` says which passed), the placeholder
/// with `stitchable` false.
fn row_follows(row: &Known, entry: &Entry, gross: [bool; 2]) -> Result<(), String> {
    if gross == [false, false] {
        same_conventions(&row.geometry, &placeholder(row.geometry.generation)).map_err(|e| {
            format!("the gross rule failed on both clips, and the row isn't the placeholder: {e}")
        })?;
        return match row.stitchable {
            false => Ok(()),
            true => Err("the gross rule failed on both clips, and the row is stitchable".into()),
        };
    }
    same_conventions(&row.geometry, &entry.geometry)
        .map_err(|e| format!("the row isn't the verdict's entry: {e}"))?;
    if row.stitchable != entry.stitchable {
        return Err(format!(
            "the row's stitchable is {} and the entry's {}",
            row.stitchable, entry.stitchable
        ));
    }
    Ok(())
}

/// Stage G's candidates for `input`'s file, each as stage G scores it
/// (`render::seam::fit`'s own steps, through its test hooks): the whole
/// space, every candidate read under V6 radial only where the
/// calibration holds V6 and under V3 otherwise, and where each one's
/// lenses show the band. The geometries are the candidates as the fit
/// names them, in the plan's order.
fn stage_g(input: &FitInput) -> (Vec<Geometry>, gross::Plan) {
    let scored_as = |geo: &Geometry| {
        if input.calibration.v6.is_some() {
            Geometry {
                generation: Generation::V6,
                v6: V6Reading::RADIAL_ONLY,
                ..geo.clone()
            }
        } else {
            Geometry {
                generation: Generation::V3,
                ..geo.clone()
            }
        }
    };
    let (geos, rigs): (Vec<Geometry>, Vec<Rig>) =
        engine::candidates(&input.calibration, &input.base)
            .into_iter()
            .filter_map(|geo| {
                let rig = Rig::build(
                    &input.calibration,
                    &scored_as(&geo),
                    &input.tune,
                    input.front_track,
                    input.sides,
                )
                .ok()?;
                Some((geo, rig))
            })
            .unzip();
    (geos, gross::Plan::new(rigs))
}

/// Stage G's best candidate on `frames`, each a picture for track 0
/// and one for track 1, and its band NCC: every candidate's score, its
/// mean over the frames, and the best of them, as the fit ranks its
/// candidates (a score that is NaN ranks last).
fn stage_g_best(plan: &gross::Plan, frames: &[[&FramePair; 2]]) -> (usize, f64) {
    let mut means = vec![0.0; plan.rigs.len()];
    for [track_0, track_1] in frames {
        let lenses = [track_0.lenses[0].as_ref(), track_1.lenses[1].as_ref()];
        let lumas = gross::Lumas::of(&LensPair::new(lenses).unwrap());
        for (mean, score) in means.iter_mut().zip(plan.scores(&lumas)) {
            *mean += score / frames.len() as f64;
        }
    }
    let ranked = |c: usize| match means[c].is_nan() {
        true => f64::NEG_INFINITY,
        false => means[c],
    };
    let best = (0..means.len())
        .max_by(|a, b| ranked(*a).total_cmp(&ranked(*b)))
        .expect("stage G has a candidate");
    (best, means[best])
}

/// A clip's frames at rest, as `--turns` reads them, on a scan of every
/// [`SCAN_STEP`]th frame: each scanned frame's turn printed, and the
/// frames at rest with how many were scanned.
fn frames_at_rest(name: &str, clip: &Path) -> (Vec<u32>, Vec<u32>) {
    let began = Instant::now();
    let count = fit::frame_count(clip)
        .unwrap()
        .expect("an MP4's index lists its frames");
    let scanned: Vec<u32> = (0..count.saturating_sub(1)).step_by(SCAN_STEP).collect();
    let turns = fit::turns(clip, &scanned, &fit::TURN_SPEC).unwrap();
    for (n, turn) in &turns {
        let rest = if turn.at_rest() { "at rest" } else { "turning" };
        println!(
            "{name} frame {n}: {:.4}° ± {:.4}°, {rest}",
            turn.deg, turn.se_deg
        );
    }
    let at_rest: Vec<u32> = turns
        .iter()
        .filter(|(_, turn)| turn.at_rest())
        .map(|(n, _)| *n)
        .collect();
    println!(
        "{name}: {} of {} scanned frames at rest, of {count} frames; the scan took {:.1} s",
        at_rest.len(),
        turns.len(),
        began.elapsed().as_secs_f64()
    );
    (at_rest, scanned)
}

/// Every how many frames a turning clip is scanned for its frames at
/// rest, and how many of those its fit is given at most, spread over
/// the clip.
const SCAN_STEP: usize = 15;
const FRAMES: usize = 10;

/// Clip 8's stated depths, as `--wall` and `--clutter` take them: the
/// wall about 1.5 m off and something at 3 to 5 m (`docs/SAMPLES.md`'s
/// clip 8; samples-roles.toml holds them in a comment alone, so they
/// are written here).
const CLIP8_WALL_M: &str = "1.5";
const CLIP8_CLUTTER_M: &str = "3:5";

/// The note that records clip 8's run, from the repository's root,
/// which its entry's evidence and so the table's row cite (`--note`).
const CLIP8_NOTE: &str = "docs/research/m3/fit-clip8.md";

/// Clip 8's flags past its file and `--kind wall`: the frames, the
/// stated depths, clip 10's report `second` as its second scene, its
/// own report `json`, its note, and `--known-row`.
fn clip8_flags<'a>(second: &'a str, json: &'a str) -> [&'a str; 13] {
    [
        "--frames",
        "0:300:30",
        "--wall",
        CLIP8_WALL_M,
        "--clutter",
        CLIP8_CLUTTER_M,
        "--second",
        second,
        "--json",
        json,
        "--note",
        CLIP8_NOTE,
        "--known-row",
    ]
}

/// `--tripod-height` for the take that plays `role`, fitted as `kind`,
/// where samples-roles.toml gives its height; clips 8 to 10 have none.
fn tripod_height(role: &str, kind: Kind) -> Vec<String> {
    height_flag(kind, samples::entry(role).tripod_height_m)
}

/// `--tripod-height height_m` on a fit of `kind`: given on `--kind open`
/// alone, the one kind whose ground model reads it, since rig-fit
/// refuses it on any other.
fn height_flag(kind: Kind, height_m: Option<f64>) -> Vec<String> {
    match (kind, height_m) {
        (Kind::Open, Some(height)) => vec!["--tripod-height".into(), height.to_string()],
        _ => Vec::new(),
    }
}

/// `--kind`'s word for `kind`.
fn kind_word(kind: Kind) -> &'static str {
    match kind {
        Kind::Open => "open",
        Kind::Wall => "wall",
        Kind::Turn => "turn",
        Kind::Cover => "cover",
    }
}

/// Whether rig-fit takes `line` after a file that isn't there: refused
/// as usage it is not, whatever the missing file then gives.
fn taken(line: &[String]) -> Result<(), String> {
    let whole = std::iter::once("rig-fit")
        .chain(std::iter::once("/nonexistent/clip.insv"))
        .chain(line.iter().map(String::as_str));
    let args = Args::try_parse_from(whole).map_err(|e| format!("{line:?}: {e}"))?;
    match fit::run(&args, &mut Vec::new()) {
        Err(FitCliError::Usage(why)) => Err(format!("{line:?} is refused as usage: {why}")),
        _ => Ok(()),
    }
}

/// Clips 8 to 10 give the provisional entry (8.6, 8.9, 19.4): `rig-fit`
/// on clip 10 (turn) and on clip 9 (turn), each on up to ten of its
/// frames at rest, which a scan of every 15th frame finds as `--turns`
/// does; then on clip 8 (wall) with its stated depths, 1.5 m and 3 to
/// 5 m, clip 10's report as its second scene, its note
/// ([`CLIP8_NOTE`]) and `--known-row`. Each
/// run prints its ranking, classes, σ, the directions stage F leaves
/// undetermined, the questions and the rules that fired, and clip 8's
/// prints the table's row.
///
/// What it holds:
/// - Clip 10 has the frames at rest its fit needs, one for each of the
///   five sets, before anything is fitted, and each report's own rows
///   say as much of the frames it was fitted on. Clip 9 is handheld: it
///   is fitted where it has them too, and where it hasn't, its run must
///   be refused in the fit's own words (`TooFewAtRest`), which is then
///   what its note records.
/// - Each report holds every question settled or open, each judged
///   question's σ at the floor or above, and the directions stage F
///   leaves undetermined ([`stated`]).
/// - Camera's row for the X5 is the verdict's entry of clip 8 with clip
///   10, its evidence word for word, or the placeholder with
///   `stitchable` false where the gross rule failed on both
///   ([`row_follows`]). Its conventions are what the first run, from the
///   placeholder, printed on 2026-11-28, and its evidence what this run,
///   from the row, printed on 2026-11-29, citing the note
///   (`docs/research/m3/fit-clip8.md`); the fit starts from the row, so
///   a run that prints another fails here until a person pastes that
///   one into the table.
/// - Each `--json` file holds what its run returned.
///
/// Controls: the placeholder row, not stitchable, against a passing
/// gross rule; track 0 of a frame of clip 8 beside track 1 of a frame
/// of clip 10, which stage G must not score at 0.6 or more, where the
/// same scoring gives clip 8's own frames the report's own NCC; a
/// report with a σ under the floor; and clip 8's file read as clip
/// 10's report. What a frame of each clip scores beside itself is
/// printed with the control, and held to nothing there: the gross rule
/// is the fit's to apply, on its own frames.
///
/// Cost, in the dev profile on four cores shared with other builds
/// (2026-11-28): the two scans are 65 and 127 turns at 2.6 to 3.6 s
/// each with its seek, 186 to 231 s for clip 10 and 371 s for clip 9;
/// stage G's two plans over the 2304 candidates, two frames decoded
/// and three scorings, 14 s; a fit's frames decode at 4.4 s each with
/// their next and its strips unwrap at 1.5 s a pair. Run whole on
/// 2026-11-28 (debug, CPU): 729 s, peak 2431 MiB; see `docs/perf.md`.
/// Run whole again on 2026-11-29, its lines with `--kind` first and
/// the same flags: 697 s by the test's clock (the scans 148.9 s and
/// 273.4 s, the runs 128.6, 15.0 and 114.4 s), peak 2710 MiB. At
/// `0510bea`, after the fix round, alone on the box: 724.2 s (the scans
/// 141.9 s and 276.1 s, the runs 145.9, 16.3 and 128.1 s), peak 2540 MiB.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn rig_fit_clip8_10_provisional() {
    tier2::require_samples_cpu();
    let began = Instant::now();
    let roles = ["tripod_seam", "handheld_flips", "slow_turns"];
    let [clip8, clip9, clip10] = roles.map(samples::role);
    let line_of = |clip: &Path, role: &str, kind: Kind, flags: &[&str]| -> Vec<String> {
        let mut line = vec![clip.to_str().unwrap().to_owned()];
        line.extend(["--kind", kind_word(kind)].map(str::to_owned));
        line.extend(flags.iter().map(|flag| (*flag).to_owned()));
        line.extend(tripod_height(role, kind));
        line
    };
    let run_of = |line: &[String]| {
        let line: Vec<&str> = line.iter().map(String::as_str).collect();
        ran(&line)
    };
    let out = out_dir();
    let json = |name: &str| out.join(name).to_str().unwrap().to_owned();
    let needed = engine::FitOptions::new(Kind::Turn).sets;

    // Clip 10's frames at rest, a pair of frames held at a time.
    let (rest10, _) = frames_at_rest("clip 10", &clip10);
    assert!(
        rest10.len() >= needed,
        "clip 10 has {} frames at rest on the scan, and its fit needs {needed}, one a set",
        rest10.len()
    );

    // The gross rule's control, before any fit: stage G on a frame of
    // each clip beside itself, and on clip 8's track 0 beside clip 10's
    // track 1. What each clip's own frame scores is printed, and held
    // to nothing here: the rule is the fit's to apply, on its frames.
    let plan_began = Instant::now();
    let (geos8, plan) = stage_g(&fit::input(&clip8, Vec::new(), None).unwrap());
    let (_, plan10) = stage_g(&fit::input(&clip10, Vec::new(), None).unwrap());
    let of8 = fit::decode(&clip8, &[0], None).unwrap();
    let of10 = fit::decode(&clip10, &rest10[..1], None).unwrap();
    let (best8, own8) = stage_g_best(&plan, &[[&of8[0], &of8[0]]]);
    let (_, own10) = stage_g_best(&plan10, &[[&of10[0], &of10[0]]]);
    let (_, mixed) = stage_g_best(&plan, &[[&of8[0], &of10[0]]]);
    println!(
        "stage G over {} candidates, on one frame: clip 8's frame 0 scores {own8:.4} at its \
         best, clip 10's frame {} scores {own10:.4}, and clip 8's track 0 beside clip 10's track \
         1 scores {mixed:.4}; the gross rule passes at {GROSS_NCC}; {:.1} s",
        plan.rigs.len(),
        rest10[0],
        plan_began.elapsed().as_secs_f64()
    );
    println!("clip 8's frame 0 is best under {:?}", geos8[best8]);
    drop((of8, of10, plan10));
    must_fail(
        "track 0 of clip 8 beside track 1 of clip 10, passing the gross rule",
        gross_rule(mixed),
    );

    let (rest9, scanned9) = frames_at_rest("clip 9", &clip9);

    // The fits.
    let json10 = json("fit-clip10.json");
    let second = fitted_line(&run_of(&line_of(
        &clip10,
        "slow_turns",
        Kind::Turn,
        &[
            "--frames",
            &listed(&spread(&rest10, FRAMES)),
            "--json",
            &json10,
        ],
    )));
    let json9 = json("fit-clip9.json");
    // Clip 9's frames at rest, or where the scan found none, frames of
    // the scan, so that the run has frames to refuse.
    let given9 = match rest9.is_empty() {
        true => spread(&scanned9, FRAMES),
        false => spread(&rest9, FRAMES),
    };
    let third = run_of(&line_of(
        &clip9,
        "handheld_flips",
        Kind::Turn,
        &["--frames", &listed(&given9), "--json", &json9],
    ));
    let json8 = json("fit-clip8.json");
    let first = fitted_line(&run_of(&line_of(
        &clip8,
        "tripod_seam",
        Kind::Wall,
        &clip8_flags(&json10, &json8),
    )));
    println!(
        "the scans and the runs took {:.1} s; the reports are in {}",
        began.elapsed().as_secs_f64(),
        out.display()
    );

    // Clip 9: a report where it has the frames at rest, the fit's own
    // refusal where it hasn't.
    let third = match third {
        Ok(written) => {
            assert!(rest9.len() >= needed, "clip 9 was fitted on {rest9:?}");
            Some(written)
        }
        Err(FitCliError::Fit(FitError::TooFewAtRest {
            found,
            needed: sets,
        })) => {
            println!(
                "clip 9: no fit: {found} of its frames given are at rest, and the fit needs \
                 {sets}; the scan found {} at rest",
                rest9.len()
            );
            assert!(rest9.len() < needed && found < sets, "{rest9:?}");
            assert_eq!(sets, needed);
            None
        }
        Err(other) => panic!("clip 9: {other}"),
    };

    // Each report says what 19.4 records.
    assert_eq!(
        (first.report.kind, second.report.kind),
        (Kind::Wall, Kind::Turn)
    );
    assert_eq!(first.report.frames.len(), 10);
    assert_eq!(
        first.report.depths,
        Some(Depths {
            wall_m: 1.5,
            clutter_m: Some([3.0, 5.0]),
        })
    );
    let mut reports = vec![("clip 8", &first), ("clip 10", &second)];
    if let Some(third) = &third {
        assert_eq!(third.report.kind, Kind::Turn);
        reports.push(("clip 9", third));
    }
    for (name, written) in &reports {
        // Fitted on frames at rest, one a set at least.
        let rows = &written.report.frames;
        let at_rest = rows.iter().filter(|row| row.at_rest).count();
        let sets = engine::FitOptions::new(written.report.kind).sets;
        assert!(
            at_rest >= sets,
            "{name}: {at_rest} of its {} frames are at rest, and the fit deals them into {sets} \
             sets",
            rows.len()
        );
        stated(&written.report).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(written.entry.version, VERSION, "{name}");
    }
    must_fail(
        "clip 8's report with a σ under the floor",
        stated(&with_sigma(&first.report, SIGMA_FLOOR_PX / 2.0)),
    );

    // Stage G scored here as the fit scores it: clip 8's own frames
    // come to the report's own NCC, so the mixed pair's score above is
    // the gross rule's.
    let scored_on = &first.report.gross.as_ref().unwrap().frames;
    let own_frames = fit::decode(&clip8, scored_on, None).unwrap();
    let pairs: Vec<[&FramePair; 2]> = own_frames.iter().map(|frame| [frame, frame]).collect();
    let (_, rescored) = stage_g_best(&plan, &pairs);
    let reported = first.report.gross.as_ref().unwrap().best_ncc;
    println!(
        "stage G on clip 8's frames {scored_on:?}: {rescored:.6} here, {reported:.6} in the report"
    );
    assert!(
        (rescored - reported).abs() <= 1e-9,
        "{rescored} against {reported}"
    );
    drop(own_frames);

    // The table's row is the entry, or the placeholder, not stitchable,
    // where the gross rule failed on both clips.
    let gross = [passes_gross(&first.report), passes_gross(&second.report)];
    let row = still::pair_stitching(Source::path(&clip8)).unwrap().known;
    println!(
        "the gross rule on clips 8 and 10: {gross:?}; the table's row: stitchable {}, {:?}",
        row.stitchable, row.geometry
    );
    let not_stitchable = Known {
        geometry: placeholder(row.geometry.generation),
        stitchable: false,
        ..row.clone()
    };
    let passing = Entry {
        stitchable: true,
        ..first.entry.clone()
    };
    must_fail(
        "the placeholder row, not stitchable, against a passing gross rule",
        row_follows(&not_stitchable, &passing, [true, true]),
    );
    row_follows(&row, &first.entry, gross).unwrap();

    // What each run wrote is what it found.
    holds(Path::new(&json10), &second).unwrap();
    holds(Path::new(&json8), &first).unwrap();
    if let Some(third) = &third {
        holds(Path::new(&json9), third).unwrap();
    }
    must_fail(
        "clip 8's file, holding clip 10's report",
        holds(Path::new(&json8), &second),
    );
}

/// A run's result, which must be a report.
fn fitted_line(ran: &Result<Written, FitCliError>) -> Written {
    match ran {
        Ok(written) => written.clone(),
        Err(e) => panic!("the run gave no report: {e}"),
    }
}

/// `report` with the σ of its first question that the decisiveness
/// rule judges set to `sigma_px`.
fn with_sigma(report: &FitReport, sigma_px: f64) -> FitReport {
    let mut changed = report.clone();
    let judged = changed
        .questions
        .iter_mut()
        .find(|q| JUDGED.contains(&q.id))
        .expect("a report with a judged question");
    judged.sigma_px = sigma_px;
    changed
}

/// A wall's report made by hand: stage G passing at `best_ncc`, the
/// gross rule, the binding and the Euler class asked, and stage F with
/// both tilts undetermined.
fn made_report(best_ncc: f64) -> FitReport {
    let base = placeholder(Generation::V6);
    let mut report = FitReport::new(Kind::Wall, base);
    report.gross = Some(Gross {
        space: 4608,
        dropped: 2304,
        scored: 2304,
        frames: vec![90, 120],
        best_ncc,
        survivors: 1,
        ranking: Vec::new(),
    });
    let question = |id: QuestionId, judged: bool, settled: bool| Question {
        id,
        best: None,
        runner_up: None,
        best_px: f64::NAN,
        runner_up_px: f64::NAN,
        sigma_px: if judged { 0.07 } else { f64::NAN },
        wins: if judged { 5 } else { 0 },
        sets: 5,
        conditions: [judged && settled; 3],
        allowance_deg: 0.123,
        settled,
    };
    report.questions = vec![
        question(QuestionId::Gross, false, best_ncc >= GROSS_NCC),
        question(QuestionId::Q2b, true, true),
        question(QuestionId::Q6, true, false),
        question(QuestionId::Floor, false, false),
    ];
    report.fine = Some(Fine {
        params: Vec::new(),
        covariance: Vec::new(),
        depth: SceneDepth::Sectors(vec![0.667; 24]),
        depths_by_canvas: Vec::new(),
        sector_across_deg: vec![0.0; 24],
        median_residual_px: 0.4,
        undetermined: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
    });
    report
}

/// The Tier 1 half of `rig_fit_clip8_10_provisional`: its checks on
/// reports, entries and rows made by hand.
///
/// [`stated`] passes a report with its questions in order, a σ at the
/// floor or above on each judged one and both tilts undetermined.
/// Controls: a σ under the floor, and one that is NaN; a judged
/// question settled with a condition unmet; the questions out of 8.6's
/// order; the gross rule settled beside an NCC under 0.6; no stage F;
/// one tilt alone undetermined; a direction that is no unit vector.
///
/// [`row_follows`] passes the entry's own geometry as the row, a fitted
/// rotation within stage J's floor of it, and, where the gross rule
/// failed on both clips, the placeholder with `stitchable` false.
/// Controls: the placeholder row, not stitchable, against a passing
/// gross rule; the entry's row with another binding, with a fitted
/// rotation 0.2° off, and with its evidence reworded; a stitchable row
/// where the gross rule failed on both; and a fitted row there, not
/// stitchable, in the placeholder's place.
///
/// The runs' lines give `--tripod-height` on `--kind open` alone
/// ([`height_flag`]), so that rig-fit takes each kind's line with a
/// stated height ([`taken`]), and clip 8's line names its note, which
/// `--known-row` needs ([`clip8_flags`]). Controls: a wall's line with
/// the height, as the flag given whatever the kind would make it; and
/// clip 8's line without its note.
///
/// It prints its time against [`TIER1_BUDGET_S`].
#[test]
fn the_provisional_checks_read_made_reports() {
    let began = Instant::now();
    let report = made_report(0.83);
    stated(&report).unwrap();
    assert!(passes_gross(&report));
    must_fail(
        "a best NCC of 0.59, passing the gross rule",
        gross_rule(0.59),
    );
    assert!(!passes_gross(&FitReport::new(
        Kind::Wall,
        report.base.clone()
    )));

    let why = must_fail(
        "a σ under the floor",
        stated(&with_sigma(&report, SIGMA_FLOOR_PX / 2.0)),
    );
    assert!(
        why.contains("Q2b") && why.contains("under the floor"),
        "{why}"
    );
    must_fail("a σ that is NaN", stated(&with_sigma(&report, f64::NAN)));
    stated(&with_sigma(&report, SIGMA_FLOOR_PX)).unwrap();
    let changed = |change: &dyn Fn(&mut FitReport)| {
        let mut changed = report.clone();
        change(&mut changed);
        stated(&changed)
    };
    let why = must_fail(
        "a judged question settled with a condition unmet",
        changed(&|r| r.questions[1].conditions[1] = false),
    );
    assert!(why.contains("settled with conditions"), "{why}");
    let why = must_fail(
        "the questions out of the fit's order",
        changed(&|r| r.questions.swap(1, 2)),
    );
    assert!(why.contains("order"), "{why}");
    must_fail(
        "a question twice",
        changed(&|r| {
            let again = r.questions[2].clone();
            r.questions.insert(2, again);
        }),
    );
    must_fail(
        "a report that doesn't speak to the binding",
        changed(&|r| {
            r.questions.remove(1);
        }),
    );
    let why = must_fail(
        "the gross rule settled beside an NCC under 0.6",
        changed(&|r| r.gross.as_mut().unwrap().best_ncc = 0.4),
    );
    assert!(why.contains("gross rule"), "{why}");
    must_fail("a report with no stage F", changed(&|r| r.fine = None));
    let why = must_fail(
        "one tilt alone undetermined",
        changed(&|r| r.fine.as_mut().unwrap().undetermined.truncate(1)),
    );
    assert!(why.contains("both tilts"), "{why}");
    must_fail(
        "an undetermined direction that is no unit vector",
        changed(&|r| r.fine.as_mut().unwrap().undetermined[0] = [0.5, 0.0, 0.0]),
    );

    // The row against the entry.
    let fitted = Geometry {
        binding: Binding::Direct,
        canvas: CanvasMap::Fitted { scale: 1.0121 },
        extrinsics: Extrinsics::Fitted {
            relative: DQuat::from_rotation_y(179.6f64.to_radians()),
            translation_m: DVec3::new(0.0001, -0.0002, -0.0315),
        },
        status: Status::Fitted,
        evidence: "On stand-in clips, a wall and a turn: the lenses stitch; the lens order is \
                   direct, block 0 on track 0; the scale is the fit's own; the lens angles are \
                   the fit's own. Partly the fit's own numbers until takes 14 and 15. \
                   docs/research/m3/fit-clip8.md"
            .into(),
        ..placeholder(Generation::V6)
    };
    let entry_of = |geometry: &Geometry, stitchable: bool| Entry {
        version: VERSION,
        geometry: geometry.clone(),
        stitchable,
        ruling: String::new(),
        fired: Vec::new(),
    };
    let table = still_row();
    let row_of = |geometry: &Geometry, stitchable: bool| Known {
        geometry: geometry.clone(),
        stitchable,
        ..table.clone()
    };
    let entry = entry_of(&fitted, true);
    let both = [true, true];
    row_follows(&row_of(&fitted, true), &entry, both).unwrap();
    // A fit's last digits, under the entry's own evidence.
    let pasted = Geometry {
        extrinsics: Extrinsics::Fitted {
            relative: DQuat::from_rotation_y(179.62f64.to_radians()),
            translation_m: DVec3::new(0.00012, -0.0002, -0.0315),
        },
        canvas: CanvasMap::Fitted { scale: 1.0122 },
        ..fitted.clone()
    };
    row_follows(&row_of(&pasted, true), &entry, both).unwrap();
    row_follows(&row_of(&pasted, true), &entry, [true, false]).unwrap();
    // The row's evidence is the run's, word for word: one reworded after
    // the run printed it (the M3.6 review's R17) isn't the entry's.
    let reworded = Geometry {
        evidence: "best of 2 classes, not decisive (docs/research/m3/fit-clip8.md)".into(),
        ..pasted.clone()
    };
    let why = must_fail(
        "the entry's row with its evidence reworded",
        row_follows(&row_of(&reworded, true), &entry, both),
    );
    assert!(why.contains("differ in evidence:"), "{why}");
    let placeholder_row = row_of(&placeholder(Generation::V6), false);
    let why = must_fail(
        "the placeholder row, not stitchable, against a passing gross rule",
        row_follows(&placeholder_row, &entry, both),
    );
    assert!(why.contains("isn't the verdict's entry"), "{why}");
    // The placeholder's own conventions fitted, and passing: the row
    // must still say it is stitchable.
    let confirmed = entry_of(&placeholder(Generation::V6), true);
    let why = must_fail(
        "the placeholder row, not stitchable, against an entry that confirms it",
        row_follows(&placeholder_row, &confirmed, both),
    );
    assert!(why.contains("stitchable"), "{why}");
    let why = must_fail(
        "the entry's row with another binding",
        row_follows(
            &row_of(
                &Geometry {
                    binding: Binding::Reversed,
                    ..fitted.clone()
                },
                true,
            ),
            &entry,
            both,
        ),
    );
    assert!(why.contains("differ in binding:"), "{why}");
    let off = Geometry {
        extrinsics: Extrinsics::Fitted {
            relative: DQuat::from_rotation_y(179.8f64.to_radians()),
            translation_m: DVec3::new(0.0001, -0.0002, -0.0315),
        },
        ..fitted.clone()
    };
    let why = must_fail(
        "the entry's row with its rotation 0.2° off",
        row_follows(&row_of(&off, true), &entry, both),
    );
    assert!(why.contains("differ in extrinsics:"), "{why}");
    must_fail(
        "a stored convention as the row of a fitted entry",
        row_follows(
            &row_of(
                &Geometry {
                    extrinsics: Extrinsics::Stored(EulerConv::PLACEHOLDER),
                    ..fitted.clone()
                },
                true,
            ),
            &entry,
            both,
        ),
    );
    // The gross rule failed on both clips.
    let neither = [false, false];
    let kept = entry_of(&placeholder(Generation::V6), false);
    row_follows(&placeholder_row, &kept, neither).unwrap();
    let why = must_fail(
        "a stitchable row where the gross rule failed on both",
        row_follows(&row_of(&placeholder(Generation::V6), true), &kept, neither),
    );
    assert!(why.contains("the row is stitchable"), "{why}");
    let why = must_fail(
        "a fitted row, not stitchable, where the gross rule failed on both",
        row_follows(&row_of(&fitted, false), &entry_of(&fitted, false), neither),
    );
    assert!(why.contains("isn't the placeholder"), "{why}");

    // The runs' lines, with a stated height: rig-fit takes each kind's.
    for kind in [Kind::Open, Kind::Wall, Kind::Turn] {
        let mut line: Vec<String> = ["--frames", "0", "--kind", kind_word(kind)]
            .map(str::to_owned)
            .to_vec();
        line.extend(height_flag(kind, Some(1.2)));
        taken(&line).unwrap();
    }
    assert_eq!(height_flag(Kind::Open, Some(1.2)).len(), 2);
    must_fail(
        "a wall's line with the stated height, refused by rig-fit",
        taken(&["--frames", "0", "--kind", "wall", "--tripod-height", "1.2"].map(str::to_owned)),
    );
    // Clip 8's line, with its note, which --known-row needs.
    let clip8: Vec<String> = ["--kind", "wall"]
        .into_iter()
        .chain(clip8_flags("fit-clip10.json", "fit-clip8.json"))
        .map(str::to_owned)
        .collect();
    taken(&clip8).unwrap();
    let unnoted: Vec<String> = clip8
        .iter()
        .filter(|flag| *flag != "--note" && *flag != CLIP8_NOTE)
        .cloned()
        .collect();
    assert_eq!(unnoted.len(), clip8.len() - 2);
    must_fail(
        "clip 8's line without its note, taken by rig-fit",
        taken(&unnoted),
    );
    let took = began.elapsed().as_secs_f64();
    eprintln!("the_provisional_checks_read_made_reports: {took:.3} s (budget {TIER1_BUDGET_S} s)");
    assert!(
        took <= TIER1_BUDGET_S,
        "{took:.3} s, over the budget of {TIER1_BUDGET_S} s"
    );
}

/// What each of this file's Tier 1 tests may take: 19.6 has no row for
/// them, and each runs in well under a hundredth of a second.
const TIER1_BUDGET_S: f64 = 0.5;

/// The lens offset's rule ([`decided`]) and its gate ([`no_offset`]) on
/// sweeps of rows made by hand: three windows whose margins lie within
/// their noise are not decided at 5 σ, and pass; the same windows lowest
/// at k = −1 by far more than that find the offset, and fail.
///
/// Control: the first window alone, which has no standard error and
/// measures nothing, must fail the gate as a clip whose scan finds fewer
/// than two windows must, and not pass as not decided.
#[test]
fn the_offset_gate_needs_two_windows() {
    let began = Instant::now();
    // Each window's seam rms at k = −2 to 2, its margins over k = 0
    // positive in one window and negative in another.
    let rows = [
        [1.010, 1.002, 1.000, 0.998, 1.012],
        [0.995, 1.001, 1.000, 1.003, 0.990],
        [1.004, 0.997, 1.000, 1.001, 1.006],
    ];
    let within = engine::offset::sweep(&rows);
    assert_eq!(within.windows, 3);
    assert_eq!(decided(&within), Offset::Undecided, "{within:?}");
    no_offset(&within).unwrap();
    let late = rows.map(|row| [row[0], row[1] - 0.5, row[2], row[3], row[4]]);
    let late = engine::offset::sweep(&late);
    assert!(
        matches!(decided(&late), Offset::Found { k: -1, .. }),
        "{late:?}"
    );
    assert!(no_offset(&late).is_err(), "{late:?}");
    let one = engine::offset::sweep(&rows[..1]);
    assert_eq!(one.windows, 1);
    let why = must_fail("one window, read as no offset", no_offset(&one));
    println!("one window: {why}");
    let took = began.elapsed().as_secs_f64();
    eprintln!("the_offset_gate_needs_two_windows: {took:.3} s (budget {TIER1_BUDGET_S} s)");
    assert!(
        took <= TIER1_BUDGET_S,
        "{took:.3} s, over the budget of {TIER1_BUDGET_S} s"
    );
}

/// A row of the table to change in a test: the X5's, as a bare lookup
/// gives it.
fn still_row() -> Known {
    spherecut_camera::insta360::known::lookup("Insta360 X5", "v1.1.22_build1")
}

/// What a sweep says of the lenses' offset in whole frames (4.3's P-TRK
/// on pixels), by the rule the orchestrator settled on 2026-11-29: an
/// offset is found only where a k other than 0 matches better than
/// k = 0 by [`engine::offset::SWEEP_SIGMAS`] of its margin's standard
/// error.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Offset {
    /// k = 0 wins: every other k's margin is positive by that many of
    /// its standard errors.
    Zero,
    /// Lens 1 runs `k` frames off: k matches better than k = 0 by that
    /// many of its standard errors, by the most of the k that do.
    Found { k: i64, margin: f64, se: f64 },
    /// Neither, over at least two windows: no k is told apart from 0 at
    /// 5 σ.
    Undecided,
    /// Fewer than two windows qualified, which give no standard error:
    /// the clip wasn't measured.
    Unmeasured { windows: usize },
}

/// What `sweep` decides.
fn decided(sweep: &Sweep) -> Offset {
    if sweep.windows < 2 {
        return Offset::Unmeasured {
            windows: sweep.windows,
        };
    }
    if sweep.zero_wins() {
        return Offset::Zero;
    }
    let beats = |i: usize| {
        sweep.margin[i] < 0.0 && -sweep.margin[i] >= engine::offset::SWEEP_SIGMAS * sweep.se[i]
    };
    (0..5)
        .filter(|&i| i != 2 && beats(i))
        .min_by(|a, b| sweep.margin[*a].total_cmp(&sweep.margin[*b]))
        .map_or(Offset::Undecided, |i| Offset::Found {
            k: i as i64 - 2,
            margin: sweep.margin[i],
            se: sweep.se[i],
        })
}

/// The gate's check: the sweep read at least two windows and finds no
/// offset, which names the k it finds and its margin where it does.
fn no_offset(sweep: &Sweep) -> Result<(), String> {
    match decided(sweep) {
        Offset::Found { k, margin, se } => Err(format!(
            "lens 1 runs {k:+} frames off: k = {k:+} matches better than k = 0 by {:.6} ± {se:.6} \
             ({:.1} σ)",
            -margin,
            -margin / se
        )),
        Offset::Unmeasured { windows } => Err(format!(
            "fewer than two windows qualify ({windows}), which give no standard error: the clip \
             wasn't measured"
        )),
        Offset::Zero | Offset::Undecided => Ok(()),
    }
}

/// One clip's sweep and regression, printed: which track each lens of
/// the check is (its lenses are calibration blocks), each window's
/// margins, each k's margin with its σ and what the rule decides of
/// them, the same rows a frame on, the slope with its standard error,
/// and what the check cost.
fn print_offset(role: &str, found: &LensOffset, took_s: f64) {
    let [track_of_0, track_of_1] = found.block_tracks;
    println!(
        "{role}: lens 0 is calibration block 0, which reads track {track_of_0}; lens 1 is block \
         1, track {track_of_1}"
    );
    println!(
        "{role}: {} turns scanned in {:.1} s; windows {:?}; {} pairs unwrapped in {:.1} s; {:.1} s \
         in all",
        found.turns.len(),
        found.scan_s,
        found.windows,
        found.unwrapped,
        found.strips_s,
        took_s
    );
    for (window, row) in found.windows.iter().zip(&found.rows) {
        let margins: [f64; 5] = std::array::from_fn(|i| row[i] - row[2]);
        println!(
            "{role}: frames {window:?}: the seam's rms at k = -2 to 3: {row:.6?}; the margins at \
             k = -2 to 2: {margins:.6?}"
        );
    }
    let sweep = &found.sweep;
    for (i, k) in (-2..=2).enumerate() {
        let sigmas = sweep.margin[i] / sweep.se[i];
        println!(
            "{role}: k = {k:+}: margin {:.6} ± {:.6} ({sigmas:.1} σ)",
            sweep.margin[i], sweep.se[i]
        );
    }
    let sigmas = engine::offset::SWEEP_SIGMAS;
    let said = match decided(sweep) {
        Offset::Zero => format!("k = 0 wins by {sigmas} σ"),
        Offset::Found { .. } | Offset::Unmeasured { .. } => no_offset(sweep).unwrap_err(),
        Offset::Undecided => format!("not decided at {sigmas} σ"),
    };
    println!("{role}: {} windows: {said}", sweep.windows);
    // The rows a frame on are the sweep's own, k moved by one: its
    // k = −1 is the sweep's k = +1 negated, and it tells nothing more.
    println!(
        "{role}: the same rows a frame on: margins {:.6?} ± {:.6?}",
        found.late.margin, found.late.se
    );
    println!(
        "{role}: the regression over {} frames: lens 1 (calibration block 1, track \
         {track_of_1}) late by {:.4} ± {:.4} of a frame",
        found.frames.len(),
        found.slope.frames,
        found.slope.se_frames
    );
}

/// How far the synthetic camera of [`planted_late`] turns in a frame, in
/// degrees, how many frames its file has and its lenses' side, as cli's
/// `rig_fit` writes its turning file.
const LATE_TURN_DEG: f64 = 0.3;
const LATE_FILE_FRAMES: u32 = 9;
const LATE_SIDE: u32 = 256;

/// The lens offset of a synthetic pair whose lens 1 runs a frame late,
/// and the seconds it took with its file: `InsvSpec::small()`'s camera
/// at 256², seeing `Grid` infinitely far and turning 0.3° a frame about
/// its lenses' axis for 9 frames, composed as synth's `x5_like_planted`
/// bound reversed, as the X5's row binds its blocks, with calibration
/// block 1's lens (track 0) exposing a frame late in synth's sense
/// (`RigTruth::late_frames`: it sees the rig as it is a frame later).
/// Its frame n − 1 then shows what lens 0's frame n does, and the offset
/// is k = −1, which the sweep's own words (`offset`'s module) call lens
/// 1 a frame early: the two crates say late of opposite things.
///
/// The sweep reads two windows of two frames, each frame measured, on
/// strips at 2 px/°, unwrapped infinitely far under the geometry the
/// file was drawn under, which it trusts.
fn planted_late() -> (LensOffset, f64) {
    let began = Instant::now();
    let dir = out_dir().join("late-lens");
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    let small = InsvSpec::small();
    let planted = Planted {
        binding: TruthBinding::Reversed,
        ..x5_like_planted()
    };
    let geometry = spherecut_boundary::geometry(&planted, x5_like().generation());
    let mut rig = compose(&x5_like(), &planted, 0, [LATE_SIDE; 2]);
    let still = Motion::still();
    rig.motion = Motion {
        fps: still.fps,
        turns: vec![Pan {
            start_s: 0.0,
            end_s: 10.0,
            axis: DVec3::Z,
            deg_per_s: LATE_TURN_DEG * still.fps,
        }],
    };
    let block_1 = match geometry.binding {
        Binding::Direct => 1,
        Binding::Reversed => 0,
    };
    rig.late_frames[block_1] = 1.0;
    let spec = InsvSpec {
        name: "VID_20250101_120000_00_003.insv".into(),
        rig,
        pattern: Pattern::Grid,
        frames: LATE_FILE_FRAMES,
        records: Records::x5_like(
            &[x5_like()],
            &planted,
            LATE_FILE_FRAMES,
            FrameRate::FPS_29_97,
        ),
        calib: planted,
        ..small
    };
    let file = write_insv(&spec, &dir).unwrap().master;
    let plan = OffsetPlan {
        window: 2,
        stride: 1,
        most: 6,
        spec: StripSpec {
            px_per_deg: 2.0,
            ..StripSpec::TIER1
        },
        scan: None,
        q_per_m: 0.0,
        geometry: Some(geometry),
    };
    let found = fit::lens_offset(&file, &plan).unwrap();
    assert_eq!(found.block_tracks[1], block_1, "block 1's track");
    (found, began.elapsed().as_secs_f64())
}

/// Clips 9 and 10's lenses run no frame apart (4.3's P-TRK, on pixels),
/// as far as the clips tell: over up to six one-second windows of each
/// clip in which lens 0 turns by more than 0.1° a frame, the seam's rms
/// with lens 1 shifted by k frames, for every k from −2 to 2, and the
/// margin of each k over k = 0 with its standard error over the
/// windows ([`decided`]).
///
/// The gate fails where a k other than 0 beats k = 0 by 5 σ, an offset
/// found, which it then names with its margin, and where fewer than two
/// windows qualify, which measure nothing. Where k = 0 wins by 5 σ at
/// every other k there is no offset; where no k is told apart from 0 at
/// 5 σ over two windows or more, which is what the plan's rule (k = 0
/// lowest by 5 σ) leaves open, the run prints "not decided at 5 σ" with
/// each window's margins and passes, as `samples_image_circle_centre`
/// records a lens it can't tell (the orchestrator's settlement of
/// 2026-11-29). P-TRK's pixel half then stays open, as the slice's note
/// says.
///
/// A whole-frame sweep can't see a part of a frame, so the regression
/// of the seam's rigid terms on lens 0's turn is printed beside it: its
/// slope is the offset in frames, recorded with its standard error and
/// held to nothing (4.3).
///
/// Lens 0 and lens 1 are the calibration's blocks 0 and 1 here, not the
/// file's tracks: under the X5's reversed binding lens 1 is track 0. The
/// run prints which track each is, and names lens 1's beside the slope.
///
/// Controls, run first, before anything is read of the footage: a
/// synthetic pair with lens 1 planted a frame late ([`planted_late`]),
/// on which the rule must find the offset, at k = −1; and that pair's
/// first window alone, which must fail the gate as unmeasured. The same
/// rows of a clip read a frame on (`LensOffset::late`) are the sweep's
/// own with k moved by one, and are printed, not held: they are no
/// control.
///
/// Cost, in the dev profile at 3840², by the rates of a run on clip 9's
/// first 180 frames (four windows: 3 min 1 s, peak 1.46 GiB). The scan
/// decodes lens 0's track whole and measures every third frame, 0.88 s
/// a turn. A window decodes and unwraps its 35 pairs of frames once,
/// 0.91 s a pair and 32 s a window: its 30 frames with the 2 before and
/// the 3 after that the shifts reach. Every k reads those strips again
/// and decodes nothing, so a k more costs one more pair a window, 0.9 s.
/// Clip 9's 1904 frames are 635 turns and four windows that qualify,
/// clip 10's 968 are 323 turns and six windows. Run whole on 2026-11-28
/// (the dev profile, the CPU): 941.5 s by the test's clock, peak 1463
/// MiB (`docs/research/m3/fit-clip9.md`); and on 2026-11-29 under this
/// rule: 844 s (the control 1.1 s, clip 9 496 s, clip 10 347 s), peak
/// 1510 MiB, and with its two windows asked: 773 s (clip 9 452 s, clip
/// 10 320 s), peak 1507 MiB; at `0510bea`, after the fix round, alone
/// on the box: 852.0 s (the control 1.3 s, clip 9 497.1 s, clip 10
/// 353.6 s), peak 1511 MiB. Neither clip is decided at 5 σ: clip 9's
/// margins at the four k ≠ 0, over its four windows, lie 1.9 to 2.8 σ
/// above 0, clip 10's over its six −1.5 to 1.8 σ about it, and the
/// planted late lens is found at k = −1 by 48 σ.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_lens_offset_is_zero() {
    tier2::require_samples_cpu();
    // The control first: the rule finds a lens planted a frame late.
    let (late, took_s) = planted_late();
    print_offset("a synthetic pair, lens 1 a frame late", &late, took_s);
    let why = must_fail(
        "lens 1 planted a frame late, read as no offset",
        no_offset(&late.sweep),
    );
    assert!(
        matches!(decided(&late.sweep), Offset::Found { k: -1, .. }),
        "the planted offset is k = -1: {why}"
    );
    let first: Vec<[f64; 5]> = late.rows[..1]
        .iter()
        .map(|row| std::array::from_fn(|i| row[i]))
        .collect();
    let why = must_fail(
        "the planted pair's first window alone, read as no offset",
        no_offset(&engine::offset::sweep(&first)),
    );
    println!("the planted pair's first window alone: {why}");

    let mut found = Vec::new();
    for role in ["handheld_flips", "slow_turns"] {
        let began = Instant::now();
        let offset = fit::lens_offset(&samples::role(role), &OffsetPlan::at_30()).unwrap();
        print_offset(role, &offset, began.elapsed().as_secs_f64());
        found.push((role, offset));
    }
    let decisions: Vec<(&str, Offset)> = found
        .iter()
        .map(|(role, offset)| (*role, decided(&offset.sweep)))
        .collect();
    println!("what the sweep decides on each clip: {decisions:?}");
    for (role, offset) in &found {
        no_offset(&offset.sweep).unwrap_or_else(|e| panic!("{role}: {e}"));
    }
}

/// The table's geometry for `clip`, its frame 0 decoded and made
/// ready, and what builds a rig of the file on a geometry.
fn frame_0(clip: &Path) -> (Geometry, FramePair, LensPair, impl Fn(&Geometry) -> Rig) {
    let frame = fit::decode(clip, &[0], None).unwrap().remove(0);
    let pair = LensPair::new([frame.lenses[0].as_ref(), frame.lenses[1].as_ref()]).unwrap();
    let input = fit::input(clip, Vec::new(), None).unwrap();
    let base = input.base.clone();
    let rig = move |geometry: &Geometry| {
        Rig::build(
            &input.calibration,
            geometry,
            &input.tune,
            input.front_track,
            input.sides,
        )
        .unwrap()
    };
    (base, frame, pair, rig)
}

/// A registration's rotation split about our stitch's vertical, +Y: its
/// twist about +Y, in degrees, and the tilt left, a rotation about a
/// horizontal axis, so that the rotation is the tilt after the twist.
/// Both are NaN where the registration is.
fn about_the_vertical(registration: &Registration) -> (f64, DQuat) {
    let q = DQuat::from_scaled_axis(DVec3::from(registration.rotation_deg) * (PI / 180.0));
    // The short way round, so that the twist is at most 180° either way.
    let q = if q.w < 0.0 { -q } else { q };
    let twist = 2.0 * q.y.atan2(q.w);
    (
        twist.to_degrees(),
        q * DQuat::from_rotation_y(twist).inverse(),
    )
}

/// The thumbnail's check (8.8), as the orchestrator settled it on
/// 2026-11-29: record 2 is levelled by gravity and our stitch isn't, so
/// the rotation that carries ours onto it is a tilt about a horizontal
/// axis, whatever the tilt: its twist about the vertical, which a
/// stitch a quarter turn off about it would carry, is within
/// [`outside::AGREES_DEG`]. The tilt itself isn't judged.
fn level_only(registration: &Registration) -> Comparison<f64> {
    at_most(
        about_the_vertical(registration).0.abs(),
        outside::AGREES_DEG,
    )
}

/// A registration and its parts, for the run's print.
fn split_line(registration: &Registration) -> String {
    let (twist, tilt) = about_the_vertical(registration);
    let (axis, angle) = tilt.to_axis_angle();
    format!(
        "{registration:?}: {twist:+.3}° about the vertical, and a tilt of {:.3}° about ({:.3}, \
         {:.3}, {:.3})",
        angle.to_degrees(),
        axis.x,
        axis.y,
        axis.z
    )
}

/// The camera's thumbnail (record 2) as `rig-fit` registers it: its
/// luma, each code over 255 in all three channels.
fn thumbnail_of(clip: &Path) -> ImageF64 {
    let mut file = std::fs::File::open(clip).unwrap();
    let len = file.metadata().unwrap().len();
    let trailer = read_trailer(&mut file, len).unwrap().expect("a trailer");
    let bytes = read_record(&mut file, &trailer, 2, 16 << 20)
        .unwrap()
        .expect("record 2");
    let picture = thumbnail(&bytes).unwrap();
    ImageF64 {
        width: picture.width,
        height: picture.height,
        data: picture
            .y
            .iter()
            .flat_map(|y| [f64::from(*y) / 255.0; 3])
            .collect(),
    }
}

/// The size `rig-fit` stitches frame 0 at to register the thumbnail.
const REGISTER_SIZE: (u32, u32) = (1280, 640);

/// The camera's own thumbnail (record 2) against frame 0's stitch on
/// clip 8 (8.8): the stitch is the table's geometry for the file, under
/// the quarter turn 8.6's up-and-down rule picks where it picks one,
/// which must then be the table's own. The thumbnail says which way the
/// camera calls forward; nothing is fitted to it.
///
/// Record 2 is levelled by gravity and our stitch isn't (the
/// accelerometer reads 14.1° of tip on clip 8), so the rotation between
/// them is held to a tilt about a horizontal axis within a degree: its
/// twist about the vertical under 1° ([`level_only`]), which a stitch a
/// quarter turn off about the vertical, or with its lenses swapped,
/// fails. The tilt is printed and not judged, so the check doesn't read
/// up and down: a quarter turn of the upright is one about the front
/// lens's axis, which is horizontal, and the check reads it as a tilt.
/// That is held by the rule's turn being the table's alone, and the
/// registration under the next quarter turn is printed beside it.
///
/// The stitch is `rig-fit`'s own registration (`fit::registration`);
/// the test draws it again from its own decode of frame 0, which must
/// register the same, turned a quarter turn about the vertical, and
/// with the lenses swapped.
///
/// Clip 8 is the clip that can be held to it. The thumbnail isn't frame
/// 0's picture: under the placeholder geometry clip 8's matches frames
/// 400 and 800 at an NCC of 0.956 and frame 0 at 0.805, and clip 10's
/// lies 62° from its frame 0 where clip 8's lies 14.6° from every
/// frame. So only a camera that stands still through its clip shows at
/// frame 0 what its thumbnail shows. Clip 8 stands under a porch roof,
/// with no horizon for the rule to pick by (a tilt of 61° to 89° under
/// every turn at 0510bea), so the stitch is under the table's own turn.
///
/// Controls: our stitch turned a quarter turn about the vertical; and
/// our stitch with the lenses swapped, each track's picture where the
/// other's goes. The calibration's blocks bound the other way round,
/// which moves each picture's lens model and not the picture, are
/// printed and held to nothing.
///
/// Found on 2026-11-29: −0.880° about the vertical and a tilt of 14.48°
/// about (−0.899, 0, −0.437), at an NCC of 0.807; the quarter turn about
/// the vertical +89.12°, and the lenses swapped +179.22°. The blocks
/// bound the other way read −0.779° and a tilt of 15.65°, so the
/// thumbnail doesn't tell the binding. Under the next upright, Plus90,
/// it reads +11.65° and a tilt of 84.23°: a twist the camera's own tip
/// makes of a turn about the front lens's axis, which a level camera
/// would show as a tilt alone. 10.2 to 10.5 s, peak 1705 to 1706 MiB.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_thumbnail_orientation() {
    tier2::require_samples_cpu();
    let began = Instant::now();
    let clip = samples::role("tripod_seam");
    let (base, frame, pair, rig_of) = frame_0(&clip);
    let turned = |upright: QuarterTurn| Geometry {
        upright,
        ..base.clone()
    };
    let rule = outside::upright(&pair, |turn| Ok(rig_of(&turned(turn)))).unwrap();
    for turn in &rule.turns {
        println!("{:?}: {:?}", turn.turn, turn.horizon);
    }
    println!(
        "the rule chose {:?}; the table has {:?}",
        rule.choice, base.upright
    );
    let chosen = rule.choice.unwrap_or(base.upright);
    let registration = fit::registration(&clip, &turned(chosen))
        .unwrap()
        .expect("the clip has a thumbnail");
    println!(
        "the thumbnail against our stitch of frame 0 under {chosen:?}: {}",
        split_line(&registration)
    );
    // The same stitch drawn here, turned a quarter turn about the
    // vertical, and with each track's picture where the other's goes.
    let theirs = thumbnail_of(&clip);
    let ours = |pair: &LensPair, view: DQuat| {
        let stitched = render_rig_of(
            pair,
            &rig_of(&turned(chosen)),
            [[1.0; 3]; 2],
            &ViewParams::equirect(view),
            REGISTER_SIZE,
            &RigOptions::default(),
        )
        .unwrap();
        outside::register(&stitched, &theirs)
    };
    let here = ours(&pair, DQuat::IDENTITY);
    let yawed = ours(&pair, DQuat::from_rotation_y(FRAC_PI_2));
    drop(pair);
    let swapped = {
        let lenses = &frame.lenses;
        let pair = LensPair::new([lenses[1].as_ref(), lenses[0].as_ref()]).unwrap();
        ours(&pair, DQuat::IDENTITY)
    };
    drop(frame);
    println!(
        "drawn here: {}; turned a quarter turn about the vertical: {}; with the lenses swapped: \
         {}",
        split_line(&here),
        split_line(&yawed),
        split_line(&swapped)
    );
    // The calibration's blocks the other way round, which moves a
    // picture's lens model and not the picture: printed, and held to
    // nothing.
    let rebound = Geometry {
        binding: other_binding(base.binding),
        ..turned(chosen)
    };
    let rebound = fit::registration(&clip, &rebound)
        .unwrap()
        .expect("the clip has a thumbnail");
    println!(
        "with the blocks bound the other way: {}",
        split_line(&rebound)
    );
    let all: Vec<QuarterTurn> = QuarterTurn::all().collect();
    let at = all.iter().position(|turn| *turn == chosen).unwrap();
    let next = all[(at + 1) % all.len()];
    let off = fit::registration(&clip, &turned(next)).unwrap();
    println!(
        "under the upright {next:?}: {}; {:.1} s",
        off.as_ref()
            .map_or_else(|| "no thumbnail".to_owned(), split_line),
        began.elapsed().as_secs_f64()
    );

    assert_eq!(chosen, base.upright, "the rule's turn and the table's");
    assert_eq!(here, registration, "the stitch drawn here and rig-fit's");
    let level = level_only(&registration);
    assert!(level.passes() == Some(true), "{level}: {registration:?}");
    must_fail(
        "our stitch turned a quarter turn about the vertical, a tilt alone",
        level_only(&yawed),
    );
    must_fail(
        "our stitch with the lenses swapped, a tilt alone",
        level_only(&swapped),
    );
}

/// A decoded picture's luma plane as a picture: each 8-bit code over
/// 255, in all three channels, as `outside::circle` reads one.
fn luma_frame(picture: &dyn VideoPlanes) -> ImageF64 {
    let (plane, desc) = (
        picture.plane(0).expect("a frame decoded to memory"),
        picture.layout().planes[0],
    );
    assert_eq!(desc.bytes, SampleBytes::One, "the X5's video is 8-bit");
    let row_bytes = desc.row_bytes(plane.width);
    let mut data = Vec::with_capacity(3 * (plane.width * plane.height) as usize);
    for y in 0..plane.height {
        let row = plane.row(y, row_bytes).unwrap();
        data.extend(
            row.iter()
                .step_by(usize::from(desc.components))
                .flat_map(|code| [f64::from(*code) / 255.0; 3]),
        );
    }
    ImageF64 {
        width: plane.width,
        height: plane.height,
        data,
    }
}

/// Field 27's window of `clip` (record 1's metadata), whose offset
/// reading D reads.
fn window(clip: &Path) -> Window {
    let mut file = std::fs::File::open(clip).unwrap();
    let len = file.metadata().unwrap().len();
    let trailer = read_trailer(&mut file, len).unwrap().expect("a trailer");
    let bytes = read_record(&mut file, &trailer, 1, MAX_METADATA)
        .unwrap()
        .expect("record 1");
    parse_metadata(&bytes).unwrap().window.expect("field 27")
}

/// Where each reading of 4.4 puts a block's stored centre on a track
/// `side` pixels square: A, B and C through sphere's canvas maps, and D,
/// field 27 read literally, (c_local − offset) · side / dst
/// (`docs/formats/insta360.md` 4.4).
fn principal_points(
    cal: &Calibration,
    offset: [u32; 2],
    block: &LensCalib,
    side: u32,
) -> ([DVec2; 3], DVec2) {
    let local = DVec2::new(block.cx, block.cy);
    let three = [CanvasMap::A, CanvasMap::B, CanvasMap::C]
        .map(|map| map.to_slot(local, cal.src, cal.dst, side));
    let offset = DVec2::new(f64::from(offset[0]), f64::from(offset[1]));
    let d = (local - offset) * (f64::from(side) / f64::from(cal.dst));
    (three, d)
}

/// How far `centre` lies from `point` along the line from `point` to
/// `other`, in pixels: 0 at `point`, and the points' distance at
/// `other`. Readings that differ move a centre along that line alone,
/// and a lens that sits off the middle of its barrel moves its circle
/// any way.
fn along(centre: DVec2, point: DVec2, other: DVec2) -> f64 {
    (centre - point).dot((other - point).normalize())
}

/// U13's rule: a fitted centre is held to a reading's `point`, against
/// the `other` reading's, where it lies within half the two points'
/// distance of `point` along their line, with 3 of its standard errors
/// to spare.
fn held(centre: DVec2, se: f64, point: DVec2, other: DVec2) -> Comparison<f64> {
    at_most(
        along(centre, point, other).abs(),
        (other - point).length() / 2.0 - 3.0 * se,
    )
}

/// What U13's rule makes of one lens's centre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reads {
    /// Held to the point A, B and C share.
    Three,
    /// Held to D's.
    D,
    /// To neither: nearer the midline than 3 standard errors, or beyond
    /// either point by more than half their distance.
    Neither,
    /// Not told: its standard error can't tell the two points apart
    /// ([`tells_apart`]), so the rule isn't read.
    Untold,
}

/// [`held`] of `centre` to C's point and to D's.
fn reads(centre: DVec2, se: f64, three: DVec2, d: DVec2) -> Reads {
    if held(centre, se, three, d).passes() == Some(true) {
        Reads::Three
    } else if held(centre, se, d, three).passes() == Some(true) {
        Reads::D
    } else {
        Reads::Neither
    }
}

/// Whether a circle's standard error can tell two readings' points
/// apart, `apart_px` from each other on the axis they are nearest on:
/// 3 of it each side.
fn tells_apart(se: f64, apart_px: f64) -> Comparison<f64> {
    at_most(6.0 * se, apart_px)
}

/// The image circle's centre on both lenses, against where readings A
/// to D put the stored principal points (plan 3.2's U13; 4.4 of the
/// format notes): frame 0 of clip 8 and of clip 10, both tracks,
/// decoded in software; each track's circle fitted to the black arcs in
/// its corners (`outside::circle`); and beside each centre the points
/// of the block bound to its track under A, B, C and D, for V3 and for
/// V6, under the table's binding and under the other. It prints the
/// table before it asserts.
///
/// The rule, written before the test first ran on the clips: a centre
/// is held to a reading's point, against the other reading's, where it
/// lies within half the two points' distance of it along their line
/// with 3 standard errors to spare ([`held`]). A, B and C agree within
/// 0.25 px, so the rule tells D from the three and not the three apart.
/// Each lens reads as the three, as D or as neither ([`reads`]), under
/// the table's binding and the generation field 136 names, where its
/// standard error can tell the points apart on each axis, 6 of it
/// within the 23.1 px they lie apart on the nearer one ([`tells_apart`]);
/// a lens whose can't isn't told. Reading D follows (the review's F041)
/// only where both lenses read as D, and U13 stays open unless some
/// clip has both lenses told.
///
/// The floor on the standard error is the one written before the first
/// run. After that run it was changed once, to the points' distance
/// along their line, 32.7 px, which clip 10's track 1 met at 6 × 4.02
/// px where it misses 23.1 px; the review of 2026-11-29 had it put back,
/// since a floor isn't loosened after a run. So clip 10's track 1 isn't
/// told, and clip 8 carries U13.
///
/// What it holds: each track shows arcs in three corners at least; A,
/// B and C agree within 0.25 px, and D lies 23.0 to 23.5 px from them
/// on each axis; some clip has both lenses told; no clip has both
/// lenses reading as D; and what each lens reads as is what
/// `docs/formats/insta360.md` 4.4 records ([`CLIP_READS`]), so that the
/// note and the footage can't part unseen.
///
/// Controls: each lens that reads as a reading, held to that reading's
/// point moved 23 px along both axes; and the largest standard error
/// measured on the clips' lenses, under the table's binding and
/// generation, telling the readings apart (clip 10's track 1, at 4.02
/// px, where 6 of it is 24.1 px).
///
/// Found on 2026-11-28, under the reversed binding and V6: track 0's
/// centre lies 10.3 to 11.5 px from the three's point and 42.5 to 43.7
/// px from D's, and track 1's 18.7 to 20.7 px and 33.2 to 36.3 px, with
/// standard errors of 0.3 to 1.1 px and 3.1 to 4.0 px; along the
/// readings' line they sit −10.8 to −9.6 px and +3.0 to +5.0 px from
/// the three's point. Both lenses read as the three on clip 8, track 1
/// with 2.2 px to spare, and track 0 on clip 10; clip 10's track 1, at
/// 4.02 px, isn't told (by the rule alone it would read as the three
/// with 1.4 px to spare). The circle isn't centred on the stored point
/// under any reading: track 1's lies 18 to 21 px across the line, which
/// no reading moves it along.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_image_circle_centre() {
    tier2::require_samples_cpu();
    let began = Instant::now();
    let mut found = Vec::new();
    // Each lens's standard error and the points' distance on the nearer
    // axis, under the table's binding and the file's generation.
    let mut measured: Vec<(&str, usize, f64, f64)> = Vec::new();
    for (name, role) in [("clip 8", "tripod_seam"), ("clip 10", "slow_turns")] {
        let clip = samples::role(role);
        let frames = fit::decode(&clip, &[0], None).unwrap();
        let input = fit::input(&clip, Vec::new(), None).unwrap();
        let offset = window(&clip).offset;
        let cal = input.calibration;
        println!(
            "{name}: frame 0; the canvas {} and field 27's window {} at {offset:?}; the table \
             binds {:?} and field 136 names {:?}",
            cal.src, cal.dst, input.base.binding, input.base.generation
        );
        let mut clip_reads = [Reads::Neither; 2];
        for (track, lens_reads) in clip_reads.iter_mut().enumerate() {
            let picture = luma_frame(frames[0].lenses[track].as_ref());
            let side = picture.width;
            let circle = outside::circle(&picture);
            drop(picture);
            let centre = DVec2::from_array(circle.centre_px);
            println!(
                "{name} track {track}: centre ({:.2}, {:.2}) ± {:.2} px, ({:+.2}, {:+.2}) from \
                 the frame's middle; radius {:.2} px; rms {:.2} px; points kept by corner {:?}",
                centre.x,
                centre.y,
                circle.se_px,
                centre.x - f64::from(side) / 2.0,
                centre.y - f64::from(side) / 2.0,
                circle.radius_px,
                circle.rms_px,
                circle.points
            );
            assert!(
                circle.points.iter().filter(|n| **n >= 8).count() >= 3,
                "{name} track {track} shows too few arcs: {circle:?}"
            );
            for (generation, blocks) in [(Generation::V3, cal.v3), (Generation::V6, cal.v6)] {
                let Some(blocks) = blocks else { continue };
                for binding in [input.base.binding, other_binding(input.base.binding)] {
                    let block = match binding {
                        Binding::Direct => track,
                        Binding::Reversed => 1 - track,
                    };
                    let (three, d) = principal_points(&cal, offset, &blocks[block], side);
                    let [a, b, c] = three;
                    let off = |point: DVec2| (centre - point).length();
                    let read = reads(centre, circle.se_px, c, d);
                    println!(
                        "{name} track {track}, {generation:?}, {binding:?} (block {block}): A \
                         ({:.2}, {:.2}) {:.2} px off; B ({:.2}, {:.2}) {:.2}; C ({:.2}, {:.2}) \
                         {:.2}; D ({:.2}, {:.2}) {:.2}; along the line from C to D ({:.2} px \
                         long) {:+.2} px, and {:+.2} px across it: {read:?}",
                        a.x,
                        a.y,
                        off(a),
                        b.x,
                        b.y,
                        off(b),
                        c.x,
                        c.y,
                        off(c),
                        d.x,
                        d.y,
                        off(d),
                        (d - c).length(),
                        along(centre, c, d),
                        (centre - c).perp_dot((d - c).normalize()),
                    );
                    // The readings as 4.4 has them: the three together,
                    // and D 23 px off on each axis.
                    assert!((a - c).length() <= 0.25 && (b - c).length() <= 0.25);
                    let shift = d - c;
                    assert!(
                        (23.0..=23.5).contains(&shift.x) && (23.0..=23.5).contains(&shift.y),
                        "{shift:?}"
                    );
                    if binding != input.base.binding || generation != input.base.generation {
                        continue;
                    }
                    // The table's binding and the file's generation: the
                    // lens's reading where its standard error tells the
                    // points apart, and its control.
                    let apart = shift.min_element();
                    measured.push((name, track, circle.se_px, apart));
                    if tells_apart(circle.se_px, apart).passes() != Some(true) {
                        println!(
                            "{name} track {track}: a standard error of {:.2} px (6 of it \
                             {:.2} px) can't tell points {apart:.2} px apart on an axis: not \
                             told, where the rule alone reads {read:?}",
                            circle.se_px,
                            6.0 * circle.se_px
                        );
                        *lens_reads = Reads::Untold;
                        continue;
                    }
                    *lens_reads = read;
                    let chosen = match read {
                        Reads::Three => Some((c, d)),
                        Reads::D => Some((d, c)),
                        Reads::Neither | Reads::Untold => None,
                    };
                    if let Some((point, other)) = chosen {
                        let moved = DVec2::splat(23.0);
                        must_fail(
                            "the reading the lens reads as, held to a point 23 px off",
                            held(centre, circle.se_px, point + moved, other + moved),
                        );
                    }
                }
            }
        }
        found.push((name, clip_reads));
    }
    println!(
        "what each lens reads as, track 0 then track 1: {found:?}; {:.1} s",
        began.elapsed().as_secs_f64()
    );
    let (worst_name, worst_track, worst_se, worst_apart) = measured
        .iter()
        .copied()
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .expect("a lens measured under the table's reading");
    must_fail(
        &format!(
            "{worst_name} track {worst_track}'s standard error of {worst_se:.2} px, the largest \
             measured, telling points {worst_apart:.2} px apart"
        ),
        tells_apart(worst_se, worst_apart),
    );
    assert!(
        found
            .iter()
            .any(|(_, clip_reads)| !clip_reads.contains(&Reads::Untold)),
        "no clip has both lenses told, and U13 stays open: {found:?}"
    );
    for (name, clip_reads) in &found {
        assert_ne!(
            *clip_reads,
            [Reads::D; 2],
            "{name}: both lenses read as D, and map D follows (F041)"
        );
    }
    let recorded: Vec<(&str, [Reads; 2])> = CLIP_READS.to_vec();
    assert_eq!(
        found, recorded,
        "4.4 of the format notes records another reading"
    );
}

/// What `samples_image_circle_centre` found each lens to read as, track
/// 0 then track 1, as `docs/formats/insta360.md` 4.4 records it.
const CLIP_READS: [(&str, [Reads; 2]); 2] = [
    ("clip 8", [Reads::Three; 2]),
    ("clip 10", [Reads::Three, Reads::Untold]),
];

/// The binding that isn't `binding`.
fn other_binding(binding: Binding) -> Binding {
    match binding {
        Binding::Direct => Binding::Reversed,
        Binding::Reversed => Binding::Direct,
    }
}
