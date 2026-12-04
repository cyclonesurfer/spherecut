//! The LRV against its master (M3 plan 15, 19.4's row, VERIFY-13).
//!
//! `lrv_matches_master` is a Tier 2c row on Pat's seven X5 pairs, gated
//! at [`GATE`], run only where testkit's `tier2::require_samples_cpu`
//! lets it and reading the samples through `SPHERECUT_SAMPLES`. Each pair is a master and its LRV,
//! opened as the proxy plays them: the master's source by
//! `camera_source`, its rig at the master's sides and the LRV's at
//! [832, 832], and each member's half of the packed LRV by
//! `spherecut_media::lrv::columns_for`. At 20 instants a pair
//! ([`twenty_instants`]), each LRV frame is matched to its master frame
//! through `lrv::master_frame_of` and held to `lrv::lrv_frame_at` at the
//! master frame's time, the time map on the LRV's nominal grid (its
//! frames taken to sit at j / rate from 0, as the X5's do), never by
//! index (at 59.94 and 119.88 the LRV holds a half and a quarter of the
//! master's frames). Both are decoded in software, each frame read by an
//! exact seek (media's seek decoding forward from where it is when the
//! frame lies in the group of pictures it is decoding, and seeking
//! otherwise; the frames each pair's seeks decoded are printed): the
//! master's to the middle of its frame, the LRV's to the master frame's
//! pts, which shows the LRV frame with the greatest pts at or before it,
//! as the window's player shows it, and must be the matched one. The LRV
//! is cut into its halves by render's `Columns`, each pair stitched on lavapipe at unit gains to an equirect
//! of 1664 × 832, the LRV's own size, so that the master's mips do the
//! downscale, and compared by `compare::ssim_weighted` under
//! `equirect_coslat`. Per pair it records the 20 SSIMs, their median and
//! σ (their standard deviation), and the would-be gate: the lowest median
//! less 3 × the largest σ, the rule [`GATE`] was set by. Its two
//! controls, on clip 9 (`handheld_flips`, handheld with fast turns), are
//! the halves swapped (each member given the other's columns) and a
//! one-frame offset (each LRV frame against the master frame of the next
//! LRV frame), and each must fall below the gate in force, [`GATE`] when
//! it is set, else the would-be gate ([`controls_gate`]), or the test
//! fails. P-TRK's LRV offset is swept on every pair: the median at the
//! master one master frame before and after, the best offset and its
//! margin printed and never asserted, which settles from the pixels what
//! `crates/media/tests/tier2_tracks.rs` can't from the tables, whether
//! the two movies began together. The row is gated: [`GATE`] is 0.7836,
//! unit (d)'s record's rule (0.856764 less 3 × 0.024405, 0.7835504)
//! rounded up, set by M3.14's review-fix round, and each pair's median
//! must be at least it. It catches no one-frame slip on 007 or 008, whose
//! medians one master frame off (0.8518 to 0.8974) sit above it; on the
//! other five pairs theirs (0.5393 to 0.7458) sit under it, so it would
//! catch one there. Clip 9's one-frame-late control, which a gated run
//! must measure, is the slip made on purpose, and on 007 and 008 no pixel
//! check would fail one (the sweep is printed, never asserted). The test
//! fails where a pair's median is below [`GATE`], a control isn't below
//! the gate in force, a pair measured fewer than 20 frames, a matched
//! master frame was missing, or a file wouldn't open. Where a take isn't
//! there, its pair is a "not measured" line; where clip 9's isn't, so are
//! its controls, and the gated row fails ([`judge_controls`]), so that a
//! run with no take measured never passes.
//!
//! M3.14's unit (d) runs it here alone, one test at a time, with the
//! samples at `/home/user/spherecut-samples/insta360-x5`:
//! `SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5 cargo test
//! -p spherecut-render --test tier2_lrv -- --ignored --exact
//! lrv_matches_master --nocapture`; elsewhere it runs in M3.17's full
//! hw-test with the rest. Its ignore reason is the CLI's Tier 2c fit
//! test's words, so that xtask's lists find it.
//!
//! Its three Tier 1 halves run in every `cargo test`:
//! `the_lrv_gate_is_the_lowest_median_less_three_sigma` (the gate's rule,
//! strict, "unmeasured" under 20 frames or on a NaN, the controls judged
//! at the gate in force, and [`GATE`] the record's rule rounded up), the
//! instants' rule and their match at the master frame's time in
//! `twenty_instants_a_pair_meet_their_master_frames_by_pts`, and
//! `the_lrv_comparison_runs_on_a_synthetic_pair`, which reaches on
//! synth's twin of a master and its LRV the decode, the cut by `Columns`,
//! the stitch and the SSIM that the row runs, through the same
//! functions, each instant at least [`TWIN_FLOOR`].

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use spherecut_core::project::DualFisheye;
use spherecut_core::video::VideoPlanes;
use spherecut_core::{FrameRate, Rational, Rounding, StopToken, Time};
use spherecut_media::backend::{
    Exactness, FfmpegBackend, MediaBackend, SeekMode, SeekOutcome, VideoDecode, VideoFrame,
    VideoRequest,
};
use spherecut_media::lrv;
use spherecut_media::probe::{self, ProbeReport, StreamKind};
use spherecut_media::project::camera_source;
use spherecut_render::compare::{View, Weights, equirect_coslat, ssim_weighted};
use spherecut_render::upload::Columns;
use spherecut_render::{
    AdapterChoice, Gpu, LensFrame, PlaneSource, SourceFrames, StillOptions, StillRenderer,
    ViewParams,
};
use spherecut_sphere::DQuat;
use spherecut_sphere::rig::Rig as SphereRig;
use spherecut_synth::insv::{InsvSpec, LrvSpec, Quality, write_insv};
use spherecut_testkit::control::must_fail;
use spherecut_testkit::{bench, memory, samples, tier2};

/// The binary's budget, in seconds, for its Tier 1 half, which is all a
/// plain `cargo test` runs of it: the largest of three runs of the
/// binary alone through `cargo test` after a `--no-run` build (real
/// 1.399, 1.362 and 1.380 s on the cloud workspace, the machine free;
/// the twin's comparison 1.150 to 1.160 s of it, the other two tests
/// under 1 ms) plus 20 %, rounded up. The twin's comparison alone is
/// over its 0.8 s share of M3 plan 19.6's "LRV ≤ 5 s", about half of it
/// the twin's writing, which it prints. It is printed against, never
/// enforced. The Tier 2c row takes no clock: it counts in no row of 19.6
/// and prints its phases' times instead.
const BUDGET_S: f64 = 1.7;

/// The gate on each pair's median SSIM (M3 plan 15: the lowest median
/// less 3 × the largest σ), set by the reviewed change that followed
/// unit (d)'s record (design question 15, M3.14's review-fix round):
/// 0.856764 (008) − 3 × 0.024405 (010) = 0.7835504 on the record
/// ([`RECORD_MEDIANS`]), rounded up to four places, so that it is never
/// looser than the rule ([`never_looser`]); each recorded control is
/// below it. A pair whose median isn't at least it fails the test
/// ([`at_least`]), and the controls are judged at it ([`controls_gate`]).
const GATE: Option<f64> = Some(0.7836);

/// Unit (d)'s record of the row on Pat's seven pairs, the run at
/// `cda25c1` (docs/research/m3/lrv.md, which gives each to six places):
/// each pair's median SSIM, by role; the largest σ, 010's
/// (`slow_turns`); and the controls' medians on clip 9. [`GATE`] is the
/// gate's rule on it, the lowest median less 3 × the largest σ, rounded
/// up to four places ([`never_looser`]).
const RECORD_MEDIANS: [(&str, f64); 7] = [
    ("clip1_8k30", 0.881_751_598_446_041_8),
    ("clip2_8k25", 0.879_532_680_926_101),
    ("clip3_5k7_60", 0.910_246_798_841_856_1),
    ("clip4_4k120", 0.910_979_154_876_958_8),
    ("tripod_seam", RECORD_LOWEST_MEDIAN),
    ("handheld_flips", 0.870_333_220_301_961_7),
    ("slow_turns", 0.885_721_529_568_443_5),
];
/// The record's lowest median, 008's (`tripod_seam`).
const RECORD_LOWEST_MEDIAN: f64 = 0.856_764_494_643_981;
/// The record's largest σ, 010's (`slow_turns`).
const RECORD_LARGEST_SIGMA: f64 = 0.024_404_697_231_428_09;
/// The record's controls on clip 9, each its median SSIM.
const RECORD_CONTROLS: [(&str, f64); 2] = [
    ("halves swapped", 0.336_480_595_188_43),
    ("one frame late", 0.539_269_231_743_142),
];

/// Whether `set`, a gate set from the gate's `rule` (its number on a
/// record), is that number rounded up to four places: at least it, so
/// never looser, and less than 0.0001 above it.
fn never_looser(set: f64, rule: f64) -> Result<(), String> {
    if set >= rule && set - rule < 1e-4 {
        Ok(())
    } else {
        Err(format!(
            "a gate of {set} isn't the rule's {rule} rounded up to four places"
        ))
    }
}

/// The instants a pair is compared at (M3 plan 15), and the frames a
/// pair must measure for the would-be gate to be a number.
const INSTANTS: usize = 20;

/// The seven roles of samples-roles.toml with an LRV, in its order.
const LRV_ROLES: [&str; 7] = [
    "clip1_8k30",
    "clip2_8k25",
    "clip3_5k7_60",
    "clip4_4k120",
    "tripod_seam",
    "handheld_flips",
    "slow_turns",
];

/// Each LRV's GOP in frames, in [`LRV_ROLES`]' order, read from
/// ffprobe's packet flags and pts on 2026-12-04: a keyframe every 30
/// frames, but every 25 in clip 2's 25 fps LRV.
const LRV_GOPS: [u64; 7] = [30, 25, 30, 30, 30, 30, 30];

/// The take the controls run on: clip 9, handheld with fast turns, where
/// a frame's motion shows.
const CONTROL_ROLE: &str = "handheld_flips";

/// The equirect both sides of an instant are stitched to: the LRV's own
/// 1664 × 832, so that the master's mips do the downscale.
const EQUIRECT: (u32, u32) = (1664, 832);

/// Both sides at unit gains.
const UNIT_GAINS: [[f64; 3]; 2] = [[1.0; 3]; 2];

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A Tier 1 test's clock, which prints as the test ends how long it took
/// and how long the binary has run, against its budget.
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
        let binary = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// A pair's per-frame SSIMs summed up (M3 plan 15).
#[derive(Debug, Clone, PartialEq)]
struct PairStats {
    role: String,
    median: f64,
    sigma: f64,
    frames: usize,
}

/// `ssims`' median (the mean of the middle two of an even count, NaN of
/// none) and σ, their sample standard deviation (over n − 1; 0 under two
/// frames), and how many there are.
fn pair_stats(role: &str, ssims: &[f64]) -> PairStats {
    let n = ssims.len();
    let mut sorted = ssims.to_vec();
    sorted.sort_by(f64::total_cmp);
    let median = match n {
        0 => f64::NAN,
        _ if n % 2 == 1 => sorted[n / 2],
        _ => (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0,
    };
    let sigma = if n < 2 {
        0.0
    } else {
        let mean = ssims.iter().sum::<f64>() / n as f64;
        let squares: f64 = ssims.iter().map(|s| (s - mean).powi(2)).sum();
        (squares / (n - 1) as f64).sqrt()
    };
    PairStats {
        role: role.to_owned(),
        median,
        sigma,
        frames: n,
    }
}

/// The gate the pairs would set (M3 plan 15): the lowest median less 3 ×
/// the largest σ. "Unmeasured", an error naming the pair, where a pair
/// holds fewer than `least` frames ([`INSTANTS`] for the row) or a median
/// or σ that isn't a number (which the folds below would drop), and where
/// there is no pair: never a number.
fn would_be_gate(pairs: &[PairStats], least: usize) -> Result<f64, String> {
    if pairs.is_empty() {
        return Err("unmeasured: no pair was measured".into());
    }
    if let Some(p) = pairs.iter().find(|p| p.frames < least) {
        return Err(format!(
            "unmeasured: {} measured {} frames, fewer than its {least}",
            p.role, p.frames
        ));
    }
    if let Some(p) = pairs.iter().find(|p| p.median.is_nan() || p.sigma.is_nan()) {
        return Err(format!(
            "unmeasured: {}'s median {} or σ {} isn't a number",
            p.role, p.median, p.sigma
        ));
    }
    let lowest = pairs.iter().map(|p| p.median).fold(f64::INFINITY, f64::min);
    let largest = pairs.iter().map(|p| p.sigma).fold(0.0, f64::max);
    Ok(lowest - 3.0 * largest)
}

/// Whether a median holds against a gate: strictly, a median exactly at
/// the gate is not below it. A NaN median holds, so that a control that
/// measured nothing never passes as below.
fn holds(median: f64, gate: f64) -> Result<(), String> {
    if median < gate {
        Err(format!(
            "a median SSIM of {median:.6} is below the gate {gate:.6}"
        ))
    } else {
        Ok(())
    }
}

/// Whether an SSIM is at least `floor`: strictly as [`holds`] at the
/// floor itself, but a NaN, which measured nothing, is not, so that a
/// pair or an instant that measured nothing never passes as above.
fn at_least(ssim: f64, floor: f64) -> Result<(), String> {
    if ssim >= floor {
        Ok(())
    } else {
        Err(format!("an SSIM of {ssim:.6} is not at least {floor:.6}"))
    }
}

/// The gate the controls are judged at: the gate in force, [`GATE`] when
/// it is set (`set`), else the gate this run would set (`would_be`).
fn controls_gate(set: Option<f64>, would_be: Option<f64>) -> Option<f64> {
    set.or(would_be)
}

/// The controls' verdict at `gate`, the gate in force ([`controls_gate`];
/// 4.1 rule 1): each control's median must fall below it, through
/// `must_fail`, which panics where one holds, each control's line
/// returned; none measured (the controls' take, [`CONTROL_ROLE`], not
/// there) is an error, which a gated row fails on and an ungated one
/// notes as not measured, so that no run passes with its controls
/// unjudged unseen.
fn judge_controls(gate: f64, controls: &[PairStats]) -> Result<Vec<String>, String> {
    if controls.is_empty() {
        return Err(format!(
            "no control measured: {CONTROL_ROLE}'s take, the controls', wasn't"
        ));
    }
    Ok(controls
        .iter()
        .map(|c| format!("{}: {}", c.role, must_fail(&c.role, holds(c.median, gate))))
        .collect())
}

/// P-TRK's offset swept on a pair (M3 plan 4.3): the median at each of
/// [`OFFSETS`], `None` where no instant had a master frame there; the
/// offset of the highest; and its margin over the next highest (NaN with
/// one offset measured).
#[derive(Debug, Clone, PartialEq)]
struct Sweep {
    medians: [Option<f64>; 3],
    best: i64,
    margin: f64,
}

/// The offsets swept, in master frames: the master moved one master frame
/// earlier and later against the same LRV frame. Where the LRV has a
/// frame a master frame (004, 005, 008 to 010) that is each LRV frame
/// against the master frame before and after its own; at 59.94 and
/// 119.88 a master frame is a half and a quarter of the LRV's.
const OFFSETS: [i64; 3] = [-1, 0, 1];

/// The sweep over one pair's SSIMs at each of [`OFFSETS`]; an error when
/// no offset measured a frame.
fn offset_sweep(ssims: &[Vec<f64>; 3]) -> Result<Sweep, String> {
    let medians = ssims
        .each_ref()
        .map(|s| (!s.is_empty()).then(|| pair_stats("", s).median));
    let mut measured: Vec<(i64, f64)> = OFFSETS
        .iter()
        .zip(medians)
        .filter_map(|(&d, m)| Some((d, m?)))
        .collect();
    measured.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (best, top) = *measured
        .first()
        .ok_or("no offset of the sweep measured a frame")?;
    let margin = measured.get(1).map_or(f64::NAN, |next| top - next.1);
    Ok(Sweep {
        medians,
        best,
        margin,
    })
}

/// A master's and its LRV's rates and frame counts: what the instants
/// and their match are read from.
#[derive(Debug, Clone, Copy)]
struct Take {
    lrv_rate: FrameRate,
    lrv_count: u64,
    master_rate: FrameRate,
    master_count: u64,
}

/// An instant: an LRV frame and the master frame matched to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Matched {
    lrv: u64,
    master: u64,
}

/// The [`INSTANTS`] LRV frames a pair is compared at, of an LRV of `count`
/// frames with a keyframe every `gop` (design question 14), keyframes and
/// mid-GOP frames both, ascending. A take of ten whole GOPs or more (008
/// to 010) gives ten of its whole GOPs spread from the first to the last,
/// GOP k × (whole − 1) / 9 for k 0 to 9, each its keyframe and its middle
/// frame, frame 15 of a 30-frame GOP. A shorter one (004 to 007) gives
/// each GOP its share of the twenty by its length, its keyframe at least,
/// the shares short of twenty going by the largest remainder, the earlier
/// GOP first on a tie, each GOP's picks spread over it from its keyframe:
/// the shorter last GOPs (006's 5 frames, 005's 16) get fewer. An error
/// for fewer than twenty frames or a GOP of none.
fn twenty_instants(count: u64, gop: u64) -> Result<Vec<u64>, String> {
    let n = INSTANTS as u64;
    if gop == 0 {
        return Err("a GOP of no frames".into());
    }
    if count < n {
        return Err(format!(
            "{count} frames, fewer than its {INSTANTS} instants"
        ));
    }
    let whole = count / gop;
    let mut picks = Vec::with_capacity(INSTANTS);
    if whole >= n / 2 {
        // Ten of the whole GOPs, the first and the last among them.
        for k in 0..n / 2 {
            let g = k * (whole - 1) / (n / 2 - 1);
            picks.extend([g * gop, g * gop + gop / 2]);
        }
    } else {
        let gops = count.div_ceil(gop);
        let lengths: Vec<u64> = (0..gops).map(|g| gop.min(count - g * gop)).collect();
        // Each GOP's share of the twenty by its length, its keyframe at
        // least, and the rest by the largest remainder, the earlier GOP
        // first on a tie.
        let mut shares: Vec<u64> = lengths.iter().map(|&l| (n * l / count).max(1)).collect();
        let mut order: Vec<usize> = (0..lengths.len()).collect();
        order.sort_by_key(|&g| (std::cmp::Reverse(n * lengths[g] % count), g));
        let mut next = order.iter().cycle();
        while shares.iter().sum::<u64>() < n {
            let g = *next.next().ok_or("no GOP")?;
            if shares[g] < lengths[g] {
                shares[g] += 1;
            }
        }
        for (g, (&length, &share)) in lengths.iter().zip(&shares).enumerate() {
            // Spread over the GOP, its keyframe first.
            picks.extend((0..share).map(|m| g as u64 * gop + m * length / share));
        }
    }
    picks.sort_unstable();
    picks.dedup();
    if picks.len() != INSTANTS || picks.iter().any(|&j| j >= count) {
        return Err(format!(
            "the rule picked {} distinct frames of {count}, not {INSTANTS} inside the take: \
             {picks:?}",
            picks.len()
        ));
    }
    Ok(picks)
}

/// A take's instants: [`twenty_instants`] of its LRV, each matched to the
/// master frame `lrv::master_frame_of` gives under `lrv::lrv_frames`'
/// rule, and checked on the time map ([`check_matched`]). An error where
/// the rates break the frame-count rule or the LRV's count isn't the
/// rule's.
fn instants(take: &Take, gop: u64) -> Result<Vec<Matched>, String> {
    let frames = lrv::lrv_frames(take.master_rate, take.master_count, take.lrv_rate)
        .ok_or("the master's rate isn't the LRV's times 1, 2 or 4")?;
    if frames.count != take.lrv_count {
        return Err(format!(
            "the LRV holds {} frames, where the frame-count rule gives {}",
            take.lrv_count, frames.count
        ));
    }
    let matched: Vec<Matched> = twenty_instants(take.lrv_count, gop)?
        .into_iter()
        .map(|j| Matched {
            lrv: j,
            master: lrv::master_frame_of(j, frames),
        })
        .collect();
    check_matched(take, &matched)?;
    Ok(matched)
}

/// That each instant's master frame is inside the master and that, at
/// that frame's time, the time map (`lrv::lrv_frame_at` at offset 0, on
/// the LRV's nominal grid: its frames taken to sit at j / rate from 0, as
/// the X5's do) shows the instant's LRV frame: the match by time that a
/// match by index breaks at 59.94 and 119.88. The LRV's own pts are read
/// in [`LrvPair::lrv_frame`].
fn check_matched(take: &Take, matched: &[Matched]) -> Result<(), String> {
    for m in matched {
        if m.master >= take.master_count {
            return Err(format!(
                "LRV frame {}'s master frame {} is past the master's {}",
                m.lrv, m.master, take.master_count
            ));
        }
        let index = i64::try_from(m.master).map_err(|e| e.to_string())?;
        let t = take
            .master_rate
            .frame_to_time(index)
            .map_err(|e| e.to_string())?;
        let shown = lrv::lrv_frame_at(t, take.lrv_rate, take.lrv_count, Time::ZERO);
        if shown != Some(m.lrv) {
            return Err(format!(
                "master frame {} at {:.6} s shows LRV frame {shown:?}, not {}",
                m.master,
                t.to_secs_f64(),
                m.lrv
            ));
        }
    }
    Ok(())
}

/// A master and its LRV opened as the proxy plays them, decoding in
/// software: the master's source by `camera_source`, its rig at its
/// tracks' sides, the LRV's rig at [side, side] (side the LRV's height),
/// and each member's columns of the packed picture by `columns_for` on
/// the master's lens streams.
struct LrvPair {
    role: String,
    master_rig: SphereRig,
    lrv_rig: SphereRig,
    columns: [(u32, u32); 2],
    take: Take,
    /// The master's two tracks, by track.
    lenses: [Box<dyn VideoDecode>; 2],
    /// The LRV's one stream.
    packed: Box<dyn VideoDecode>,
    /// Frames the seeks decoded, of all three streams.
    decoded: u64,
}

impl LrvPair {
    /// The pair of files, or why not: a probe or an open that fails, no
    /// camera's source, a rig that won't build, an LRV of other than one
    /// video stream, no columns, or a stream of no constant rate or no
    /// frame count.
    fn open(role: &str, master: &Path, lrv: &Path) -> Result<LrvPair, String> {
        let report = probe::probe(master).map_err(|e| format!("{role}: the master: {e}"))?;
        let source = camera_source(spherecut_media::Source::path(master), &report)
            .map_err(|e| format!("{role}: camera_source: {e}"))?
            .ok_or(format!("{role}: camera_source gives the master no source"))?;
        let width = |report: &ProbeReport, stream: usize| {
            report
                .streams
                .iter()
                .find(|s| s.index == stream)
                .and_then(|s| s.video.as_ref())
                .map(|v| (v.width, v.height))
                .ok_or(format!("{role}: stream {stream} has no picture"))
        };
        let sides = [
            width(&report, source.tracks[0] as usize)?.0,
            width(&report, source.tracks[1] as usize)?.0,
        ];
        let master_rig = rig(&source, sides).map_err(|e| format!("{role}: {e}"))?;
        let lenses = video_streams(&report);
        let file: [usize; 2] = lenses
            .get(..2)
            .and_then(|l| l.try_into().ok())
            .ok_or(format!(
                "{role}: the master has {} video streams",
                lenses.len()
            ))?;
        let packed_report = probe::probe(lrv).map_err(|e| format!("{role}: the LRV: {e}"))?;
        let [s] = video_streams(&packed_report)[..] else {
            return Err(format!("{role}: the LRV hasn't one video stream"));
        };
        let side = width(&packed_report, s)?.1;
        let lrv_rig = rig(&source, [side, side]).map_err(|e| format!("{role}: {e}"))?;
        let columns = lrv::columns_for(&source, file, side).ok_or(format!(
            "{role}: columns_for gives no columns for lens streams {file:?} at side {side}"
        ))?;
        let lenses = [
            open_software(master, source.tracks[0] as usize)?,
            open_software(master, source.tracks[1] as usize)?,
        ];
        let packed = open_software(lrv, s)?;
        let rate_and_count = |d: &dyn VideoDecode, what: &str| {
            let info = d.info();
            match (info.frame_rate(), info.frame_count) {
                (Some(rate), Some(count)) => Ok((rate, count)),
                _ => Err(format!(
                    "{role}: the {what} has no constant rate or no frame count"
                )),
            }
        };
        let (master_rate, master_count) = rate_and_count(&*lenses[0], "master")?;
        let (lrv_rate, lrv_count) = rate_and_count(&*packed, "LRV")?;
        Ok(LrvPair {
            role: role.to_owned(),
            master_rig,
            lrv_rig,
            columns,
            take: Take {
                lrv_rate,
                lrv_count,
                master_rate,
                master_count,
            },
            lenses,
            packed,
            decoded: 0,
        })
    }

    /// Both lenses' master frame `i`, each by an exact seek to the middle
    /// of the frame; an error, "missing", when a lens shows another frame
    /// there.
    fn master_frames(&mut self, i: u64) -> Result<[Arc<VideoFrame>; 2], String> {
        let rate = self.take.master_rate;
        let at = middle_of(rate, i)?;
        let mut frames = Vec::with_capacity(2);
        for lens in &mut self.lenses {
            let (frame, decoded) = shown_at(&mut **lens, at)?;
            self.decoded += decoded;
            let index = rate
                .time_to_frame(frame.time, Rounding::Floor)
                .map_err(|e| e.to_string())?;
            if u64::try_from(index) != Ok(i) {
                return Err(format!(
                    "{}: master frame {i} missing: its lens shows frame {index} there",
                    self.role
                ));
            }
            frames.push(frame);
        }
        let [a, b] = <[_; 2]>::try_from(frames).map_err(|_| "two lenses")?;
        Ok([a, b])
    }

    /// The LRV frame shown at master clip time `at`, by an exact seek
    /// there, which is the greatest pts at or before it; an error unless
    /// it is frame `j`.
    fn lrv_frame(&mut self, at: Time, j: u64) -> Result<Arc<VideoFrame>, String> {
        let (frame, decoded) = shown_at(&mut *self.packed, at)?;
        self.decoded += decoded;
        let index = self
            .take
            .lrv_rate
            .time_to_frame(frame.time, Rounding::Floor)
            .map_err(|e| e.to_string())?;
        if u64::try_from(index) != Ok(j) {
            return Err(format!(
                "{}: the LRV shows frame {index} at {:.6} s, not {j}",
                self.role,
                at.to_secs_f64()
            ));
        }
        Ok(frame)
    }
}

/// A probed file's video streams by FFmpeg's index.
fn video_streams(report: &ProbeReport) -> Vec<usize> {
    report
        .streams
        .iter()
        .filter(|s| s.kind == StreamKind::Video)
        .map(|s| s.index)
        .collect()
}

/// `source`'s rig at `sides`, by track.
fn rig(source: &DualFisheye, sides: [u32; 2]) -> Result<SphereRig, String> {
    source
        .rig(sides)
        .map_err(|e| format!("the rig won't build at {sides:?}: {e}"))
}

/// Stream `stream` of `path`, decoding in software through media's
/// backend, as the frame lock's truth decodes.
fn open_software(path: &Path, stream: usize) -> Result<Box<dyn VideoDecode>, String> {
    let req = VideoRequest {
        stream: Some(stream),
        ..VideoRequest::default()
    };
    FfmpegBackend::new()
        .open_video(path, &req)
        .map_err(|e| format!("{}: stream {stream} won't open: {e}", path.display()))
}

/// The middle of frame `i` at `rate`, in clip time.
fn middle_of(rate: FrameRate, i: u64) -> Result<Time, String> {
    let index = i64::try_from(i).map_err(|e| e.to_string())?;
    let start = rate.frame_to_time(index).map_err(|e| e.to_string())?;
    let half = rate
        .frame_duration()
        .as_rational()
        .checked_div(Rational::from_integer(2))
        .map_err(|e| e.to_string())?;
    start
        .checked_add(Time::seconds(half))
        .map_err(|e| e.to_string())
}

/// The frame `decoder` shows at clip time `at`, by an exact seek, and the
/// frames the seek decoded; an error unless the seek was exact.
fn shown_at(decoder: &mut dyn VideoDecode, at: Time) -> Result<(Arc<VideoFrame>, u64), String> {
    match decoder
        .seek(at, SeekMode::Exact, &StopToken::never())
        .map_err(|e| e.to_string())?
    {
        SeekOutcome::Frame {
            frame,
            exactness: Exactness::Exact,
            cost,
        } => Ok((frame, u64::from(cost.frames_decoded))),
        SeekOutcome::Frame { exactness, .. } => Err(format!(
            "no frame shown at {:.6} s: the seek gave {exactness:?}",
            at.to_secs_f64()
        )),
        SeekOutcome::Stopped => Err("the seek stopped".into()),
    }
}

/// What both sides of an instant are stitched by: lavapipe, a renderer
/// for each side (so that neither remakes its slots for the other's
/// sizes), and the equirect's size and `equirect_coslat` weights.
struct Stitch {
    gpu: Gpu,
    renderers: [StillRenderer; 2],
    size: (u32, u32),
    weights: Vec<f64>,
}

/// The master's renderer of a [`Stitch`].
const MASTER: usize = 0;
/// The LRV's.
const PACKED: usize = 1;

impl Stitch {
    /// The stitch to an equirect of `size`, on lavapipe.
    fn new(size: (u32, u32)) -> Result<Stitch, String> {
        let gpu =
            Gpu::headless(&AdapterChoice::Cpu).map_err(|e| format!("no lavapipe device: {e}"))?;
        let renderers = [StillRenderer::new(&gpu), StillRenderer::new(&gpu)];
        Ok(Stitch {
            gpu,
            renderers,
            size,
            weights: equirect_coslat(size.0 as usize, size.1 as usize),
        })
    }

    /// `lenses`, by track, stitched by renderer `which` on `rig` at unit
    /// gains to the equirect, each channel in unit scale.
    fn picture(
        &mut self,
        which: usize,
        lenses: [&dyn VideoPlanes; 2],
        rig: &SphereRig,
    ) -> Result<Vec<f64>, String> {
        let lenses = lenses.map(|frame| LensFrame {
            frame,
            from: PlaneSource::Bytes,
        });
        let source = SourceFrames::Pair {
            lenses,
            rig,
            gains: UNIT_GAINS,
        };
        let view = ViewParams::equirect(DQuat::IDENTITY);
        let image = self.renderers[which]
            .render_blurred(
                &self.gpu,
                source,
                std::slice::from_ref(&view),
                self.size,
                &StillOptions::default(),
            )
            .map_err(|e| format!("the stitch: {e}"))?;
        Ok(image.unit_rgb())
    }
}

/// The LRV's side of an instant: its packed frame cut into member k's
/// half at `columns[k]` by `Columns`, each half its lens, stitched on the
/// LRV's rig.
fn lrv_picture(
    stitch: &mut Stitch,
    packed: &dyn VideoPlanes,
    columns: [(u32, u32); 2],
    rig: &SphereRig,
) -> Result<Vec<f64>, String> {
    let half = |(x0, width): (u32, u32)| {
        Columns::new(packed, x0, width).map_err(|e| format!("the LRV's half: {e}"))
    };
    let halves = [half(columns[0])?, half(columns[1])?];
    stitch.picture(PACKED, [&halves[0], &halves[1]], rig)
}

/// One instant's SSIM (M3 plan 15): the master's two lens frames, by
/// track, stitched on the master's rig, against the LRV's picture
/// ([`lrv_picture`]), by `ssim_weighted` under `equirect_coslat`.
fn instant_ssim(
    stitch: &mut Stitch,
    master: [&dyn VideoPlanes; 2],
    rig: &SphereRig,
    lrv: &[f64],
) -> Result<f64, String> {
    let picture = stitch.picture(MASTER, master, rig)?;
    let (width, height) = (stitch.size.0 as usize, stitch.size.1 as usize);
    let weights = Weights {
        width,
        height,
        w: &stitch.weights,
    };
    ssim_weighted(
        View::new(width, height, 3, &picture[..]),
        View::new(width, height, 3, lrv),
        &weights,
    )
    .map_err(|e| format!("the SSIM: {e}"))
}

/// The halves swapped: each member given the other's columns.
fn swapped(columns: [(u32, u32); 2]) -> [(u32, u32); 2] {
    [columns[1], columns[0]]
}

/// What a pair measured: its stats, its offset sweep with the instants
/// each offset skipped, and on the controls' take the two controls'.
struct Measured {
    stats: PairStats,
    sweep: Sweep,
    skipped: [usize; 3],
    controls: Vec<PairStats>,
}

/// One pair's twenty instants (M3 plan 15): each LRV frame of
/// [`instants`] held to the time map at its master frame's pts and read
/// by an exact seek there, the greatest LRV pts at or before it, both
/// decoded in software, stitched by [`lrv_picture`] and compared by
/// [`instant_ssim`]; the master one master frame either side of it for
/// [`offset_sweep`]; and, with `controls`, the halves swapped and the
/// master frame of the next LRV frame. Each master frame is decoded once
/// an instant, in order, by an exact seek: the frame before the matched
/// one by a seek, the rest forward of it.
fn measure_pair(
    stitch: &mut Stitch,
    pair: &mut LrvPair,
    gop: u64,
    controls: bool,
) -> Result<Measured, String> {
    let role = pair.role.clone();
    let take = pair.take;
    let frames = lrv::lrv_frames(take.master_rate, take.master_count, take.lrv_rate)
        .ok_or("the master's rate isn't the LRV's times 1, 2 or 4")?;
    let matched = instants(&take, gop)?;
    let mut by_offset: [Vec<f64>; 3] = Default::default();
    let mut skipped = [0usize; 3];
    let (mut halves_swapped, mut one_late) = (Vec::new(), Vec::new());
    let mut late_skipped = 0;
    for m in &matched {
        let late = (controls && m.lrv + 1 < take.lrv_count)
            .then(|| lrv::master_frame_of(m.lrv + 1, frames))
            .filter(|&i| i < take.master_count);
        if controls && late.is_none() {
            late_skipped += 1;
        }
        let neighbours = [
            m.master.checked_sub(1),
            Some(m.master + 1).filter(|&i| i < take.master_count),
        ];
        let mut wanted: Vec<u64> = [neighbours[0], Some(m.master), neighbours[1], late]
            .into_iter()
            .flatten()
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        let mut decoded = Vec::with_capacity(wanted.len());
        for i in wanted {
            decoded.push((i, pair.master_frames(i)?));
        }
        let of = |i: u64| {
            decoded
                .iter()
                .find(|(k, _)| *k == i)
                .map(|(_, f)| [&*f[0] as &dyn VideoPlanes, &*f[1]])
                .ok_or(format!("{role}: master frame {i} wasn't decoded"))
        };
        // The time map on the LRV's nominal grid at the matched master
        // frame's pts; the exact seek below then reads the LRV frame with
        // the greatest pts at or before it, which must be the same frame.
        let t = decoded
            .iter()
            .find(|(k, _)| *k == m.master)
            .map(|(_, f)| f[0].time)
            .ok_or(format!("{role}: master frame {} missing", m.master))?;
        if lrv::lrv_frame_at(t, take.lrv_rate, take.lrv_count, Time::ZERO) != Some(m.lrv) {
            return Err(format!(
                "{role}: master frame {} at {:.6} s isn't matched to LRV frame {} by the time map",
                m.master,
                t.to_secs_f64(),
                m.lrv
            ));
        }
        let packed = pair.lrv_frame(t, m.lrv)?;
        let picture = lrv_picture(stitch, &*packed, pair.columns, &pair.lrv_rig)?;
        by_offset[1].push(instant_ssim(
            stitch,
            of(m.master)?,
            &pair.master_rig,
            &picture,
        )?);
        for (slot, neighbour) in [(0, neighbours[0]), (2, neighbours[1])] {
            match neighbour {
                Some(i) => {
                    by_offset[slot].push(instant_ssim(stitch, of(i)?, &pair.master_rig, &picture)?)
                }
                None => skipped[slot] += 1,
            }
        }
        if controls {
            let other = lrv_picture(stitch, &*packed, swapped(pair.columns), &pair.lrv_rig)?;
            halves_swapped.push(instant_ssim(
                stitch,
                of(m.master)?,
                &pair.master_rig,
                &other,
            )?);
            if let Some(i) = late {
                one_late.push(instant_ssim(stitch, of(i)?, &pair.master_rig, &picture)?);
            }
        }
        bench::note(format!(
            "lrv_matches_master, {role}: LRV frame {} at {:.6} s against master frame {} at \
             {:.6} s: SSIM {:.6}",
            m.lrv,
            packed.time.to_secs_f64(),
            m.master,
            t.to_secs_f64(),
            by_offset[1].last().copied().unwrap_or(f64::NAN)
        ));
    }
    let mut kept = Vec::new();
    if controls {
        if late_skipped > 0 {
            bench::note(format!(
                "lrv_matches_master, {role}: {late_skipped} instants have no next LRV frame for \
                 the one-frame offset"
            ));
        }
        kept.push(pair_stats(
            &format!("{role}, halves swapped"),
            &halves_swapped,
        ));
        kept.push(pair_stats(&format!("{role}, one frame late"), &one_late));
    }
    Ok(Measured {
        stats: pair_stats(&role, &by_offset[1]),
        sweep: offset_sweep(&by_offset)?,
        skipped,
        controls: kept,
    })
}

/// The LRV against its master on Pat's seven pairs (M3 plan 15; the
/// module doc says what it records and when it fails).
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn lrv_matches_master() {
    let dir = tier2::require_samples_cpu();
    let began = Instant::now();
    let name = "lrv_matches_master";
    let mut stitch = Stitch::new(EQUIRECT).unwrap_or_else(|e| panic!("{e}"));
    bench::note(format!(
        "{name}: each pair stitched in software decode on lavapipe to a {}x{} equirect at unit \
         gains, SSIM by ssim_weighted under equirect_coslat",
        EQUIRECT.0, EQUIRECT.1
    ));
    let mut failed: Vec<String> = Vec::new();
    let mut pairs: Vec<PairStats> = Vec::new();
    let mut controls: Vec<PairStats> = Vec::new();
    // The controls' take first.
    let mut order: Vec<usize> = (0..LRV_ROLES.len()).collect();
    order.sort_by_key(|&k| LRV_ROLES[k] != CONTROL_ROLE);
    for k in order {
        let role = LRV_ROLES[k];
        let entry = samples::entry(role);
        let files =
            samples::master_in(&dir, entry).and_then(|m| Ok((m, samples::lrv_in(&dir, entry)?)));
        let (master, lrv) = match files {
            Ok(f) => f,
            Err(e) => {
                bench::not_measured(&format!("{name}, {role}"), e);
                continue;
            }
        };
        let pair_began = Instant::now();
        let mut pair = match LrvPair::open(role, &master, &lrv) {
            Ok(p) => p,
            Err(e) => {
                failed.push(e);
                continue;
            }
        };
        bench::note(format!(
            "{name}, {role}: LRV {} frames at {:.3} fps, master {} at {:.3} fps, the LRV's \
             columns {:?}",
            pair.take.lrv_count,
            pair.take.lrv_rate.to_f64(),
            pair.take.master_count,
            pair.take.master_rate.to_f64(),
            pair.columns
        ));
        let measured = measure_pair(&mut stitch, &mut pair, LRV_GOPS[k], role == CONTROL_ROLE);
        let m = match measured {
            Ok(m) => m,
            Err(e) => {
                failed.push(format!("{role}: {e}"));
                continue;
            }
        };
        let s = &m.stats;
        if s.frames < INSTANTS {
            failed.push(format!("{role} measured {} frames of {INSTANTS}", s.frames));
        }
        bench::record(&format!("{name}, {role}: median SSIM"), s.median, "SSIM");
        bench::record(&format!("{name}, {role}: σ"), s.sigma, "SSIM");
        for (slot, d) in OFFSETS.iter().enumerate() {
            match m.sweep.medians[slot] {
                Some(median) => bench::record(
                    &format!("{name}, {role}: median SSIM at offset {d:+}"),
                    median,
                    "SSIM",
                ),
                None => bench::not_measured(
                    &format!("{name}, {role}: offset {d:+}"),
                    "no instant has a master frame there",
                ),
            }
        }
        bench::note(format!(
            "{name}, {role}: best offset {:+} master frames, by {:.6} over the next; instants \
             skipped at −1, 0, +1: {:?}; {} frames decoded by the seeks; {:.1} s",
            m.sweep.best,
            m.sweep.margin,
            m.skipped,
            pair.decoded,
            pair_began.elapsed().as_secs_f64()
        ));
        for c in &m.controls {
            bench::record(
                &format!("{name}, {}: median SSIM", c.role),
                c.median,
                "SSIM",
            );
        }
        controls.extend(m.controls);
        pairs.push(m.stats);
    }
    let gate = match would_be_gate(&pairs, INSTANTS) {
        Ok(gate) => {
            bench::record(&format!("{name}: would-be gate"), gate, "SSIM");
            Some(gate)
        }
        Err(e) => {
            bench::not_measured(&format!("{name}: would-be gate"), &e);
            None
        }
    };
    if let Some(kib) = memory::peak_rss_kib() {
        bench::record(&format!("{name}: VmHWM"), kib as f64, "KiB");
    }
    bench::note(format!(
        "{name}: {:.1} s in all",
        began.elapsed().as_secs_f64()
    ));
    if let Some(set) = GATE {
        if let Some(gate) = gate {
            bench::note(format!(
                "{name}: GATE {set} less this run's would-be gate {gate:.6}: {:+.6}",
                set - gate
            ));
        }
        for p in &pairs {
            if let Err(e) = at_least(p.median, set) {
                failed.push(format!("{}: {e}", p.role));
            }
        }
    }
    assert!(failed.is_empty(), "{name}: {}", failed.join("; "));
    // Each control falls below the gate in force (4.1 rule 1): GATE when
    // set, else the gate this run would set. None measured fails a gated
    // row, so a gated run with no take there fails, and is noted in an
    // ungated one.
    match controls_gate(GATE, gate).map(|gate| judge_controls(gate, &controls)) {
        Some(Ok(lines)) => {
            for line in lines {
                eprintln!("{name}, control {line}");
            }
        }
        Some(Err(e)) if GATE.is_some() => panic!("{name}: {e}"),
        Some(Err(e)) => bench::not_measured(&format!("{name}: controls"), e),
        None => bench::not_measured(&format!("{name}: controls"), "no gate to judge them by"),
    }
}

/// Seven pairs of made-up per-frame SSIMs, pair k at `BASES[k]` plus
/// `SCALES[k]` times each of ±0.02, ±0.01 and 0, four times each in an
/// order that isn't sorted: each median is its base, and each σ its
/// scale times √(0.004 / 19), the sample standard deviation of the
/// twenty offsets.
const BASES: [f64; 7] = [0.95, 0.93, 0.96, 0.91, 0.94, 0.92, 0.97];
const SCALES: [f64; 7] = [1.0, 2.0, 1.0, 1.0, 3.0, 1.0, 1.0];

fn made_up(k: usize, frames: usize) -> Vec<f64> {
    let offsets = [0.02, -0.01, 0.0, -0.02, 0.01];
    (0..frames)
        .map(|n| BASES[k] + SCALES[k] * offsets[n % offsets.len()])
        .collect()
}

/// The gate's rule on made-up SSIMs (gates.md 4.5): each pair's median
/// and σ, the lowest median less 3 × the largest σ, strict at the gate,
/// "unmeasured" for a pair of fewer than 20 frames; the controls judged
/// at the gate ([`judge_controls`]: two below it each a line, none
/// measured an error naming the controls' take); with the offset sweep's
/// best and margin. Control: σ taken as the median's standard error gives
/// another gate.
#[test]
fn the_lrv_gate_is_the_lowest_median_less_three_sigma() {
    let _t = timed("the_lrv_gate_is_the_lowest_median_less_three_sigma");
    let pairs: Vec<PairStats> = (0..7)
        .map(|k| pair_stats(LRV_ROLES[k], &made_up(k, INSTANTS)))
        .collect();
    let unit_sigma = (0.004f64 / 19.0).sqrt();
    for (k, p) in pairs.iter().enumerate() {
        assert_eq!(p.role, LRV_ROLES[k]);
        assert_eq!(p.frames, INSTANTS);
        assert!((p.median - BASES[k]).abs() < 1e-12, "{p:?}");
        assert!((p.sigma - SCALES[k] * unit_sigma).abs() < 1e-12, "{p:?}");
    }
    // The lowest median is clip 4's 0.91, the largest σ tripod_seam's,
    // three units of it.
    let want = 0.91 - 3.0 * 3.0 * unit_sigma;
    let gate = would_be_gate(&pairs, INSTANTS).unwrap();
    let the_gate_is = |gate: f64| {
        if (gate - want).abs() < 1e-12 {
            Ok(())
        } else {
            Err(format!("a gate of {gate}, not {want}"))
        }
    };
    the_gate_is(gate).unwrap();
    eprintln!("the made-up pairs' would-be gate: {gate:.6}");
    // Strict: a median at the gate is not below it, and one a hair under
    // it is.
    holds(gate, gate).unwrap();
    holds(gate + 1e-9, gate).unwrap();
    let e = holds(gate - 1e-9, gate).unwrap_err();
    assert!(e.contains("below"), "{e}");
    // A pair of fewer than INSTANTS frames leaves the gate unmeasured,
    // naming the pair, never a number.
    let mut short = pairs.clone();
    short[5] = pair_stats(LRV_ROLES[5], &made_up(5, INSTANTS - 1));
    let e = would_be_gate(&short, INSTANTS).unwrap_err();
    assert!(e.contains(LRV_ROLES[5]) && e.contains("unmeasured"), "{e}");
    assert!(would_be_gate(&[], INSTANTS).is_err());
    // Control: σ taken as the median's standard error (σ / √n), a fault
    // that would tighten the gate, gives another gate.
    let as_error: Vec<PairStats> = pairs
        .iter()
        .map(|p| PairStats {
            sigma: p.sigma / (p.frames as f64).sqrt(),
            ..p.clone()
        })
        .collect();
    let wrong = would_be_gate(&as_error, INSTANTS).unwrap();
    let e = must_fail("σ as the median's standard error", the_gate_is(wrong));
    eprintln!("control: {e}");
    // The controls judged at the gate: two below it are each a line; none
    // measured is an error naming the controls' take, never a pass.
    let below: Vec<PairStats> = ["halves swapped", "one frame late"]
        .iter()
        .map(|what| PairStats {
            role: format!("{CONTROL_ROLE}, {what}"),
            median: gate - 0.1,
            ..pairs[0].clone()
        })
        .collect();
    let lines = judge_controls(gate, &below).unwrap();
    assert_eq!(lines.len(), 2, "{lines:?}");
    let e = must_fail("no control measured", judge_controls(gate, &[]));
    assert!(e.contains(CONTROL_ROLE), "{e}");
    eprintln!("no control: {e}");
    // The gate the controls are judged at is the gate in force: GATE when
    // set, though this run's would-be gate is above it, and the would-be
    // gate only while GATE isn't set. A control between the two holds
    // against the gate in force, which must fail it; at the would-be gate,
    // the control of this check, it passes.
    let (set, would_be) = (0.78, 0.85);
    let between = |median| PairStats {
        role: format!("{CONTROL_ROLE}, between the gates"),
        median,
        ..pairs[0].clone()
    };
    let at = controls_gate(Some(set), Some(would_be));
    eprintln!("the gate in force with GATE at {set} and a would-be {would_be}: {at:?}");
    assert_eq!(at, Some(set));
    eprintln!(
        "a control at 0.80 judged at {set}, which judge_controls refuses through must_fail; \
         its panic, caught here, is the next line:"
    );
    let e = must_fail(
        "a control at 0.80, at the gate in force",
        std::panic::catch_unwind(|| judge_controls(set, &[between(0.80)]))
            .map_err(|p| p.downcast_ref::<String>().cloned().unwrap_or_default()),
    );
    eprintln!("a control at 0.80 judged at {set}: {e}");
    judge_controls(would_be, &[between(0.80)]).unwrap();
    assert_eq!(controls_gate(None, Some(would_be)), Some(would_be));
    assert_eq!(controls_gate(Some(set), None), Some(set));
    assert_eq!(controls_gate(None, None), None);
    // A pair or an instant that measured nothing (a NaN) is never at
    // least a gate or a floor, where `holds` lets it through.
    at_least(gate, gate).unwrap();
    at_least(gate + 1e-9, gate).unwrap();
    must_fail("a hair under the gate", at_least(gate - 1e-9, gate));
    let e = must_fail("a NaN against the gate", at_least(f64::NAN, gate));
    eprintln!("NaN: {e}");
    holds(f64::NAN, gate).unwrap();
    // A pair whose median or σ isn't a number leaves the would-be gate
    // unmeasured, never a number that its fold dropped the NaN from.
    let mut nan = pairs.clone();
    nan[2].median = f64::NAN;
    let e = would_be_gate(&nan, INSTANTS).unwrap_err();
    assert!(e.contains(LRV_ROLES[2]) && e.contains("unmeasured"), "{e}");
    let mut nan = pairs.clone();
    nan[4].sigma = f64::NAN;
    let e = would_be_gate(&nan, INSTANTS).unwrap_err();
    assert!(e.contains(LRV_ROLES[4]) && e.contains("unmeasured"), "{e}");
    // GATE, set by the reviewed change from unit (d)'s record: the
    // record's rule rounded up to four places, never down, every recorded
    // median at least it and both recorded controls below it.
    let lowest = RECORD_MEDIANS
        .iter()
        .map(|m| m.1)
        .fold(f64::INFINITY, f64::min);
    assert_eq!(lowest, RECORD_LOWEST_MEDIAN);
    let rule = RECORD_LOWEST_MEDIAN - 3.0 * RECORD_LARGEST_SIGMA;
    eprintln!("the record's rule: {rule}; GATE: {GATE:?}");
    let set = GATE.expect("GATE is set from unit (d)'s record");
    never_looser(set, rule).unwrap();
    let e = must_fail("0.7835, the rule rounded down", never_looser(0.7835, rule));
    eprintln!("rounded down: {e}");
    must_fail(
        "0.7837, past the rule's rounding",
        never_looser(0.7837, rule),
    );
    for (role, median) in RECORD_MEDIANS {
        at_least(median, set).unwrap_or_else(|e| panic!("{role}: {e}"));
    }
    let recorded: Vec<PairStats> = RECORD_CONTROLS
        .iter()
        .map(|&(what, median)| PairStats {
            role: format!("{CONTROL_ROLE}, {what}"),
            median,
            ..pairs[0].clone()
        })
        .collect();
    for line in judge_controls(set, &recorded).unwrap() {
        eprintln!("the record's control at GATE: {line}");
    }
    // The offset sweep on made-up medians: the best offset and its margin
    // over the next best.
    let sweep = offset_sweep(&[made_up(1, 5), made_up(6, 5), made_up(3, 5)]).unwrap();
    assert_eq!(sweep.best, 0);
    assert!((sweep.margin - (0.97 - 0.93)).abs() < 1e-12, "{sweep:?}");
    assert!(offset_sweep(&[vec![], made_up(6, 5), vec![]]).is_ok());
    assert!(offset_sweep(&[vec![], vec![], vec![]]).is_err());
}

/// The seven pairs' LRV rate, LRV count, master rate and master count
/// (gates.md 4.2), in LRV_ROLES' order.
fn takes() -> [Take; 7] {
    let fps_119_88 = FrameRate::new(Rational::new(120000, 1001).unwrap()).unwrap();
    let take = |lrv_rate, lrv_count, master_rate, master_count| Take {
        lrv_rate,
        lrv_count,
        master_rate,
        master_count,
    };
    [
        take(FrameRate::FPS_29_97, 114, FrameRate::FPS_29_97, 114),
        take(FrameRate::FPS_25, 116, FrameRate::FPS_25, 116),
        take(FrameRate::FPS_29_97, 95, FrameRate::FPS_59_94, 190),
        take(FrameRate::FPS_29_97, 147, fps_119_88, 586),
        take(FrameRate::FPS_29_97, 966, FrameRate::FPS_29_97, 966),
        take(FrameRate::FPS_29_97, 1904, FrameRate::FPS_29_97, 1904),
        take(FrameRate::FPS_29_97, 968, FrameRate::FPS_29_97, 968),
    ]
}

/// The instants' rule and their match on the seven pairs' rates and
/// counts (gates.md 4.2): twenty LRV frames a pair inside the take, each
/// GOP's keyframe on 004 to 007 and ten GOPs' keyframes and frames 15 on
/// 008 to 010, each master frame `master_frame_of`'s, whose time the time
/// map takes back to the LRV frame. Control: a match by index on 006.
#[test]
fn twenty_instants_a_pair_meet_their_master_frames_by_pts() {
    let _t = timed("twenty_instants_a_pair_meet_their_master_frames_by_pts");
    for (k, take) in takes().iter().enumerate() {
        let (role, gop) = (LRV_ROLES[k], LRV_GOPS[k]);
        let matched = instants(take, gop).unwrap_or_else(|e| panic!("{role}: {e}"));
        let picks: Vec<u64> = matched.iter().map(|m| m.lrv).collect();
        eprintln!("{role}: LRV frames {picks:?}");
        assert_eq!(picks.len(), INSTANTS, "{role}");
        assert!(picks.windows(2).all(|w| w[0] < w[1]), "{role}: {picks:?}");
        assert!(
            picks.iter().all(|&j| j < take.lrv_count),
            "{role}: {picks:?}"
        );
        let gops = take.lrv_count.div_ceil(gop);
        if gops < 10 {
            // Each GOP's keyframe, and mid-GOP frames spread to 20.
            for g in 0..gops {
                assert!(picks.contains(&(g * gop)), "{role}: GOP {g}'s keyframe");
            }
            assert!(picks.iter().any(|j| j % gop != 0), "{role}");
        } else {
            // Ten GOPs, each its keyframe and frame 15.
            let keys: Vec<u64> = picks.iter().filter(|j| *j % gop == 0).copied().collect();
            assert_eq!(keys.len(), 10, "{role}: {picks:?}");
            for key in keys {
                assert!(picks.contains(&(key + 15)), "{role}: {key} + 15");
            }
            assert_eq!(picks.first(), Some(&0), "{role}");
            assert!(picks.last().unwrap() + gop > take.lrv_count - gop, "{role}");
        }
        let frames = lrv::lrv_frames(take.master_rate, take.master_count, take.lrv_rate).unwrap();
        assert_eq!(frames.count, take.lrv_count, "{role}");
        for m in &matched {
            assert_eq!(m.master, lrv::master_frame_of(m.lrv, frames), "{role}");
            assert!(m.master < take.master_count, "{role}");
            let t = take.master_rate.frame_to_time(m.master as i64).unwrap();
            assert_eq!(
                lrv::lrv_frame_at(t, take.lrv_rate, take.lrv_count, Time::ZERO),
                Some(m.lrv),
                "{role}: master frame {}",
                m.master
            );
        }
        check_matched(take, &matched).unwrap();
    }
    // Control: a picker matching by index, master frame j for LRV frame j
    // on 006's 59.94 master, where the frame is 2j.
    let take = takes()[2];
    let by_index: Vec<Matched> = instants(&take, LRV_GOPS[2])
        .unwrap()
        .iter()
        .map(|m| Matched {
            lrv: m.lrv,
            master: m.lrv,
        })
        .collect();
    let e = must_fail("006 matched by index", check_matched(&take, &by_index));
    eprintln!("control: {e}");
}

/// The twin's LRV frames compared, one in each quarter of its 30.
const TWIN_INSTANTS: [u64; 4] = [0, 9, 19, 29];

/// The lossless twin's floor: every instant measured 0.998088 on
/// lavapipe, software decode (M3.14 unit c), less margin for another
/// adapter.
const TWIN_FLOOR: f64 = 0.99;

/// A folder of the test's own under the target's temporary folder,
/// removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("tier2_lrv-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The row's comparison on synth's twin of a master and its LRV
/// (2 × 384², 30 frames, its LRV 384 × 192, lossless): opened by
/// [`LrvPair::open`], read at four instants, each LRV frame by an exact
/// seek to its master frame's pts, the LRV cut by `Columns`, both
/// stitched to a 384 × 192 equirect, the LRV's own size, and compared by
/// [`instant_ssim`]. Each instant is at least
/// [`TWIN_FLOOR`] ([`at_least`], so an instant that measured nothing
/// fails). Controls: the halves swapped fall below the floor, and below
/// the twin's own would-be gate set from its SSIMs.
#[test]
fn the_lrv_comparison_runs_on_a_synthetic_pair() {
    let _t = timed("the_lrv_comparison_runs_on_a_synthetic_pair");
    let dir = TempDir::new("twin");
    let spec = InsvSpec {
        lrv: Some(LrvSpec {
            side: 192,
            quality: Quality::Lossless,
        }),
        ..InsvSpec::small()
    };
    let written = Instant::now();
    let files = write_insv(&spec, &dir.0).unwrap();
    eprintln!(
        "the twin written in {:.3} s",
        written.elapsed().as_secs_f64()
    );
    let mut pair = LrvPair::open("twin", &files.master, files.lrv.as_ref().unwrap()).unwrap();
    eprintln!("the twin's columns: {:?}", pair.columns);
    assert_eq!(pair.columns, [(192, 192), (0, 192)]);
    let mut stitch = Stitch::new((384, 192)).unwrap();
    let take = pair.take;
    let frames = lrv::lrv_frames(take.master_rate, take.master_count, take.lrv_rate).unwrap();
    let matched: Vec<Matched> = TWIN_INSTANTS
        .iter()
        .map(|&j| Matched {
            lrv: j,
            master: lrv::master_frame_of(j, frames),
        })
        .collect();
    check_matched(&pair.take, &matched).unwrap();
    let (mut right, mut wrong) = (Vec::new(), Vec::new());
    for m in &matched {
        let master = pair.master_frames(m.master).unwrap();
        let packed = pair.lrv_frame(master[0].time, m.lrv).unwrap();
        let lenses = [&*master[0] as &dyn VideoPlanes, &*master[1]];
        let picture = lrv_picture(&mut stitch, &*packed, pair.columns, &pair.lrv_rig).unwrap();
        let ssim = instant_ssim(&mut stitch, lenses, &pair.master_rig, &picture).unwrap();
        // Control: each member given the other's columns.
        let columns = swapped(pair.columns);
        let picture = lrv_picture(&mut stitch, &*packed, columns, &pair.lrv_rig).unwrap();
        let other = instant_ssim(&mut stitch, lenses, &pair.master_rig, &picture).unwrap();
        eprintln!(
            "LRV frame {} against master frame {}: SSIM {ssim:.6}, halves swapped {other:.6}",
            m.lrv, m.master
        );
        right.push(ssim);
        wrong.push(other);
    }
    for (m, s) in matched.iter().zip(&right) {
        if let Err(e) = at_least(*s, TWIN_FLOOR) {
            panic!(
                "the twin's LRV frame {} against master frame {}, below its floor: {e}",
                m.lrv, m.master
            );
        }
    }
    let twin = pair_stats("twin", &right);
    let gate = would_be_gate(std::slice::from_ref(&twin), TWIN_INSTANTS.len()).unwrap();
    eprintln!(
        "the twin: median {:.6}, σ {:.6}, its would-be gate {gate:.6}, its floor {TWIN_FLOOR}",
        twin.median, twin.sigma
    );
    let swapped = pair_stats("twin, halves swapped", &wrong);
    let e = must_fail(
        "the twin's halves swapped, against the floor",
        at_least(swapped.median, TWIN_FLOOR),
    );
    eprintln!("control: {e}");
    let e = must_fail("the twin's halves swapped", holds(swapped.median, gate));
    eprintln!("control: {e}");
    eprintln!(
        "the twin's exact seeks decoded {} frames for {} instants of three streams",
        pair.decoded,
        matched.len()
    );
}
