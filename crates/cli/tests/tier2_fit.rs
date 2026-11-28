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
//! `rig_fit_clip8_10_provisional` leaves its two reports in the target
//! directory's `tmp/tier2_fit`, where a note reads them. The image
//! circle's test is a stub until M3.6's unit (d) builds it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::Parser as _;
use serde_json::Value;
use spherecut_cli::fit::{self, Args, LensOffset, OffsetPlan, RunOutput, Written};
use spherecut_render::reference::LensPair;
use spherecut_render::seam::fit::{Depths, Kind, VERSION, outside};
use spherecut_sphere::rig::{Geometry, QuarterTurn, Rig};
use spherecut_testkit::control::must_fail;
use spherecut_testkit::{samples, tier2};

/// The folder the reports are left in.
fn out_dir() -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tier2_fit");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A fit's run of `line`: what it printed, shown, and what it wrote.
fn fitted(line: &[&str]) -> Written {
    let began = Instant::now();
    let args = Args::try_parse_from(std::iter::once("rig-fit").chain(line.iter().copied()));
    let mut out = Vec::new();
    let ran = fit::run(&args.unwrap(), &mut out);
    println!("rig-fit {}", line.join(" "));
    println!("{}", String::from_utf8_lossy(&out));
    println!("the run took {:.1} s", began.elapsed().as_secs_f64());
    match ran {
        Ok(RunOutput::Fit { report, entry }) => Written {
            report: *report,
            entry: *entry,
        },
        other => panic!("{line:?} gave {other:?}"),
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

/// Clips 8 and 10 give the provisional entry (8.6, 8.9): `rig-fit` on
/// clip 10's frames at rest, which a scan of every 15th frame finds as
/// `--turns` does; then on clip 8 with its stated depths, the wall at
/// 1.5 m and the rest at 3 to 5 m, and clip 10's report as the second
/// scene. Each run prints its ranking, classes, σ, the directions stage
/// F leaves undetermined, the questions and the rules that fired, and
/// clip 8's prints the table's row.
///
/// What it holds is that the two runs end with an entry and that what
/// they wrote is what they found; the numbers are the note's to read.
///
/// Control: clip 8's file read as clip 10's report.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn rig_fit_clip8_10_provisional() {
    tier2::require_samples_cpu();
    const SCAN_STEP: usize = 15;
    const FRAMES: usize = 10;
    let began = Instant::now();
    let (clip8, clip10) = (samples::role("tripod_seam"), samples::role("slow_turns"));
    let (clip8, clip10) = (clip8.to_str().unwrap(), clip10.to_str().unwrap());
    let out = out_dir();

    // Clip 10's frames at rest, a pair of frames held at a time.
    let count = fit::frame_count(Path::new(clip10))
        .unwrap()
        .expect("an MP4's index lists its frames");
    let scanned: Vec<u32> = (0..count.saturating_sub(1)).step_by(SCAN_STEP).collect();
    let turns = fit::turns(Path::new(clip10), &scanned, &fit::TURN_SPEC).unwrap();
    for (n, turn) in &turns {
        let rest = if turn.at_rest() { "at rest" } else { "turning" };
        println!(
            "clip 10 frame {n}: {:.4}° ± {:.4}°, {rest}",
            turn.deg, turn.se_deg
        );
    }
    let at_rest: Vec<u32> = turns
        .iter()
        .filter(|(_, turn)| turn.at_rest())
        .map(|(n, _)| *n)
        .collect();
    println!(
        "clip 10: {} of {} scanned frames at rest, of {count} frames; the scan took {:.1} s",
        at_rest.len(),
        turns.len(),
        began.elapsed().as_secs_f64()
    );
    let chosen = spread(&at_rest, FRAMES);
    assert!(!chosen.is_empty(), "no frame of clip 10 is at rest");
    let list: Vec<String> = chosen.iter().map(u32::to_string).collect();
    let list = list.join(",");

    let json10 = out.join("fit-clip10.json");
    let json10 = json10.to_str().unwrap();
    let second = fitted(&[
        clip10, "--frames", &list, "--kind", "turn", "--json", json10,
    ]);
    let json8 = out.join("fit-clip8.json");
    let json8 = json8.to_str().unwrap();
    let first = fitted(&[
        clip8,
        "--frames",
        "0:300:30",
        "--kind",
        "wall",
        "--wall",
        "1.5",
        "--clutter",
        "3:5",
        "--second",
        json10,
        "--json",
        json8,
        "--known-row",
    ]);
    println!(
        "the two runs and the scan took {:.1} s; the reports are {json8} and {json10}",
        began.elapsed().as_secs_f64()
    );

    assert_eq!(
        (second.report.kind, first.report.kind),
        (Kind::Turn, Kind::Wall)
    );
    assert_eq!(second.report.frames.len(), chosen.len());
    assert_eq!(first.report.frames.len(), 10);
    assert_eq!(
        first.report.depths,
        Some(Depths {
            wall_m: 1.5,
            clutter_m: Some([3.0, 5.0]),
        })
    );
    assert_eq!(
        (first.entry.version, second.entry.version),
        (VERSION, VERSION)
    );
    holds(Path::new(json10), &second).unwrap();
    holds(Path::new(json8), &first).unwrap();
    must_fail(
        "clip 8's file, holding clip 10's report",
        holds(Path::new(json8), &second),
    );
}

/// One clip's sweep and regression, printed: each k's margin with its
/// σ, the same rows read a frame late, the slope with its standard
/// error, and what the check cost.
fn print_offset(role: &str, found: &LensOffset, took_s: f64) {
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
        println!("{role}: frames {window:?}: the seam's rms at k = -2 to 3: {row:.6?}");
    }
    for (name, sweep) in [
        ("the sweep", &found.sweep),
        ("read a frame late", &found.late),
    ] {
        for (i, k) in (-2..=2).enumerate() {
            let sigmas = sweep.margin[i] / sweep.se[i];
            println!(
                "{role}: {name}: k = {k:+}: margin {:.6} ± {:.6} ({sigmas:.1} σ)",
                sweep.margin[i], sweep.se[i]
            );
        }
        println!(
            "{role}: {name}: {} windows, k = 0 wins by 5 σ: {}",
            sweep.windows,
            sweep.zero_wins()
        );
    }
    println!(
        "{role}: the regression over {} frames: lens 1 late by {:.4} ± {:.4} of a frame",
        found.frames.len(),
        found.slope.frames,
        found.slope.se_frames
    );
}

/// Clips 9 and 10's lenses run no frame apart (4.3's P-TRK, on pixels):
/// over up to six one-second windows of each clip in which lens 0 turns
/// by more than 0.1° a frame, the seam's rms with lens 1 shifted by k
/// frames is lowest at k = 0, by 5 σ of the margin's standard error
/// over the windows, for every k from −2 to 2.
///
/// A whole-frame sweep can't see a part of a frame, so the regression
/// of the seam's rigid terms on lens 0's turn is printed beside it: its
/// slope is the offset in frames, recorded with its standard error and
/// held to nothing (4.3).
///
/// Control: the same rows with lens 1 read a frame late, where k = −1
/// is the true offset and k = 0 must not win.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_lens_offset_is_zero() {
    tier2::require_samples_cpu();
    let mut found = Vec::new();
    for role in ["handheld_flips", "slow_turns"] {
        let began = Instant::now();
        let offset = fit::lens_offset(&samples::role(role), &OffsetPlan::at_30()).unwrap();
        print_offset(role, &offset, began.elapsed().as_secs_f64());
        found.push((role, offset));
    }
    for (role, offset) in &found {
        assert!(offset.sweep.zero_wins(), "{role}: {:?}", offset.sweep);
        must_fail(
            "lens 1 read a frame late, with k = 0 the winner",
            if offset.late.zero_wins() {
                Ok(())
            } else {
                Err("k = 0 doesn't win")
            },
        );
        assert!(offset.late.margin[1] < 0.0, "{role}: {:?}", offset.late);
    }
}

/// The table's geometry for `clip`, its frame 0 made ready, and what
/// builds a rig of the two on a geometry.
fn frame_0(clip: &Path) -> (Geometry, LensPair, impl Fn(&Geometry) -> Rig) {
    let frames = fit::decode(clip, &[0], None).unwrap();
    let pair = {
        let lenses = &frames[0].lenses;
        LensPair::new([lenses[0].as_ref(), lenses[1].as_ref()]).unwrap()
    };
    let input = fit::input(clip, frames, None).unwrap();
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
    (base, pair, rig)
}

/// The camera's own thumbnail (record 2) registers within a degree of
/// frame 0's stitch on clip 8 (8.8): the stitch is the table's geometry
/// for the file, under the quarter turn 8.6's up-and-down rule picks
/// where it picks one, which must then be the table's own. The
/// thumbnail says which way the camera calls up and forward; nothing is
/// fitted to it.
///
/// Clip 8 is the clip that can be held to it. The thumbnail isn't frame
/// 0's picture: under the placeholder geometry clip 8's matches frames
/// 400 and 800 at an NCC of 0.956 and frame 0 at 0.805, and clip 10's
/// lies 62° from its frame 0 where clip 8's lies 14.6° from every
/// frame. So only a camera that stands still through its clip shows at
/// frame 0 what its thumbnail shows. Clip 8 is indoors, with no horizon
/// for the rule to pick by (a tilt of 62° to 88° under every turn), so
/// the stitch is under the table's own turn.
///
/// Control: under another quarter turn the thumbnail lies a quarter
/// turn or more away, and doesn't agree.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_thumbnail_orientation() {
    tier2::require_samples_cpu();
    let began = Instant::now();
    let clip = samples::role("tripod_seam");
    let (base, pair, rig_of) = frame_0(&clip);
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
    let registration = fit::registration(&clip, &turned(chosen)).unwrap();
    println!("the thumbnail against our stitch of frame 0 under {chosen:?}: {registration:?}");
    let all: Vec<QuarterTurn> = QuarterTurn::all().collect();
    let at = all.iter().position(|turn| *turn == chosen).unwrap();
    let next = all[(at + 1) % all.len()];
    let off = fit::registration(&clip, &turned(next)).unwrap();
    println!(
        "under {next:?}: {off:?}; {:.1} s",
        began.elapsed().as_secs_f64()
    );

    assert_eq!(chosen, base.upright, "the rule's turn and the table's");
    let registration = registration.expect("the clip has a thumbnail");
    assert!(registration.agrees(), "{registration:?}");
    let off = off.expect("the clip has a thumbnail");
    must_fail(
        "the thumbnail under another quarter turn, agreeing",
        if off.agrees() {
            Ok(())
        } else {
            Err("it lies away")
        },
    );
    assert!(off.angle_deg > 45.0, "{off:?}");
}

/// The image circle's centre, fitted to the black corner arcs of frame
/// 0 of each lens, against the principal points of the canvas maps
/// (U13; unit (d)).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_image_circle_centre() {
    tier2::require_samples_cpu();
    todo!()
}
