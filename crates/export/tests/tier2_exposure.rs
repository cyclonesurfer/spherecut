//! The exposure match on Pat's X5 samples (M3 plan 16, 19.4 and 4.3's
//! P-GAIN): two Tier 2c tests, CPU tests gated first on
//! `testkit::tier2::require_samples_cpu` (`crates/testkit/src/lib.rs`),
//! which read the samples through `SPHERECUT_SAMPLES`:
//! `exposure_step_after_match`, the step across the seam before and
//! after the match, recorded on clip 9 and on take 17 if it comes, each
//! p95 with its σ over disjoint 1 s windows (16; 19.4's row), and, for
//! the window's preference for a verified LRV, the step after the LRV's
//! track beside the master's on clips 9 and 10 (M3.15's fix round, E4);
//! and `p_gain_on_pats_takes`, P-GAIN's numbers on each take and the
//! exposure default they set (4.3). Their ignore reason is the Tier 2c
//! words of `crates/cli/tests/tier2_fit.rs`, so that `cargo xtask
//! hw-test`'s list finds them. Each checks its controls on a planted
//! twin (synth's `project::gained_spec`) before any footage, and fails
//! only where a control passed, an analysis didn't run, clip 9 or 10
//! measured fewer than two windows, or Rule B's skip missed its bound on
//! 006 or 007, never on a ratio, a move or a step: a take's step, the
//! floor the rule would set from it and the LRV's step are recorded,
//! not gated.
//!
//! They are run one at a time and alone, after the slice's merges:
//! `cargo test -p spherecut-export --test tier2_exposure -- --ignored
//! --exact <name> --nocapture` with `SPHERECUT_SAMPLES` set; and on odin
//! through `cargo xtask hw-test --no-tier1 --only <name>`. Their Tier 1
//! halves, `the_step_gate_needs_two_windows`,
//! `the_lrv_track_is_kept_within_a_quarter_lsb_under_gains_off` and
//! `p_gains_numbers_are_read_by_block_and_by_track`, the rules the Tier
//! 2c tests read their numbers by, on made-up numbers, run in every
//! `cargo test`, against the binary's clock.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use spherecut_core::project::{Analysed, DualFisheye, Fingerprint, Gains, Media};
use spherecut_core::time::{FrameRate, Time};
use spherecut_core::video::VideoPlanes;
use spherecut_export::Decoder;
use spherecut_export::analysis::{
    self, AnalysisError, AnalysisFault, Frames, Outcome, Point, Progress, Request, StripsOn,
};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
use spherecut_media::probe::probe;
use spherecut_media::project::{camera_source, project_media};
use spherecut_render::seam::{self, StripSpec, gain};
use spherecut_sphere::rig::{Binding, Rig};
use spherecut_synth::insv::{LrvSpec, Quality, write_insv};
use spherecut_synth::project::gained_spec;
use spherecut_testkit::control::{above, at_most, below, must_fail};
use spherecut_testkit::{bench, memory, samples, tier2};

/// The binary's budget, in seconds, for its Tier 1 half, which is all a
/// plain `cargo test` runs of it: the largest of three runs of the
/// binary alone through `cargo test` after a `--no-run` build (real
/// 0.229, 0.176 and 0.203 s on the cloud workspace, the machine free;
/// the binary itself 0.023 to 0.024 s, each test under 1 ms) plus 20 %,
/// rounded up. Its share of M3 plan 19.6's exposure row ("exposure and
/// profiles ≤ 3 s each") is 0.2 s, which the binary's start through
/// cargo passes and its tests don't. It is printed against, never
/// enforced. The Tier 2c tests take no clock: they count in no row of
/// 19.6 and print each phase's time instead.
const BUDGET_S: f64 = 0.3;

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

// The rules, Tier 1.

/// ln 1.01, the ratio's bound in 4.3's P-GAIN rule (M3 plan 3307-3310):
/// "Matching is off by default if the ratio stays under 1 % and moves
/// under 0.5 % on every take, take 17 included; Auto otherwise". A
/// take's ratio, by channel, is under 1 % when its |L| is under this.
const RATIO_OFF: f64 = 0.009950330853168092;

/// ln 1.005, the same rule's bound on how far a take's track moves: a
/// take's track, by channel, moves under 0.5 % when its standard
/// deviation over the take is under this.
const MOVES_OFF: f64 = 0.004987541511038968;

/// A take's step across the seam over its disjoint 1 s windows (M3 plan
/// 16 and 19.4), in P-TRK's form (4.3): `p95` the mean of the windows'
/// p95s, `sd` their sample standard deviation and `se` sd / √`windows`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spread {
    windows: usize,
    p95: f64,
    se: f64,
    sd: f64,
}

impl Spread {
    /// The σ a gate is set from: the window spread, the sample standard
    /// deviation of the windows' p95s, which M3 plan 16's "each p95 with
    /// its σ over disjoint 1 s windows" and 4.1 rule 3's floors read. It
    /// is written as the larger of `se` and `sd`, and since `se` is
    /// sd / √windows it is always `sd` (`docs/research/m3/exposure.md`
    /// gives the floor `se` would set on clip 9). Whether take 17's rule
    /// takes `sd` or `se` is Pat's (M3.15's slice note), and until it is
    /// answered this stays as it is.
    fn sigma(&self) -> f64 {
        self.se.max(self.sd)
    }
}

/// The spread of `window_p95s`, one p95 a window, or none under two
/// windows: one window has no σ, and a gate set from it would be read as
/// measured when it isn't.
fn spread(window_p95s: &[f64]) -> Option<Spread> {
    let n = window_p95s.len();
    if n < 2 {
        return None;
    }
    let count = n as f64;
    let p95 = window_p95s.iter().sum::<f64>() / count;
    let sd = (window_p95s.iter().map(|x| (x - p95).powi(2)).sum::<f64>() / (count - 1.0)).sqrt();
    Some(Spread {
        windows: n,
        p95,
        se: sd / count.sqrt(),
        sd,
    })
}

/// The gate a take's spread sets on its step after the match (M3 plan 16
/// at 4828-4829 and 19.4 at 4959).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Gate {
    /// "< 2 LSB at p95": p95 + 3σ is 2 LSB or less.
    UnderTwo,
    /// A floor at p95 + 3σ, in LSB, where that passes 2.
    Floor(f64),
}

/// The gate `s` sets: [`Gate::UnderTwo`] when p95 + 3σ is at most 2 LSB,
/// else a [`Gate::Floor`] at p95 + 3σ.
fn gate(s: &Spread) -> Gate {
    let top = s.p95 + 3.0 * s.sigma();
    if top <= 2.0 {
        Gate::UnderTwo
    } else {
        Gate::Floor(top)
    }
}

impl Gate {
    /// Whether a take whose step's p95 is `p95` keeps the gate: under 2
    /// LSB, or at most the floor.
    fn passes(&self, p95: f64) -> bool {
        match *self {
            Gate::UnderTwo => p95 < 2.0,
            Gate::Floor(floor) => p95 <= floor,
        }
    }
}

/// How far the step after the LRV's track may lie above the master
/// track's, in LSB at p95, for the window to keep reading a verified LRV
/// (M3.15's fix round, E4).
const LRV_ABOVE: f64 = 0.25;

/// Whether a take keeps the window's preference for its verified LRV
/// (M3.15's fix round, E4): the step's p95 after the match with the
/// LRV's track (`lrv`, LSB) no more than [`LRV_ABOVE`] above the master
/// track's (`master`), and under the step's p95 with gains off (`off`);
/// or why not. Each p95 is the mean of the take's window p95s, as
/// [`Spread`]'s. It is recorded, never gated.
fn lrv_kept(lrv: f64, master: f64, off: f64) -> Result<(), String> {
    let above = lrv - master;
    if above > LRV_ABOVE {
        Err(format!(
            "the LRV's track leaves p95 {lrv:.3} LSB, {above:+.3} on the master's {master:.3}, past \
             {LRV_ABOVE}"
        ))
    } else if lrv >= off {
        Err(format!(
            "the LRV's track leaves p95 {lrv:.3} LSB, not under gains off's {off:.3}"
        ))
    } else {
        Ok(())
    }
}

/// The p95 by the nearest rank (`bench::percentile` at 95) of each
/// disjoint 1 s window's steps from the clip's start, in order: `steps`
/// holds each measured frame's clip time and worst-channel step. A
/// window that `end`, the clip's end, cuts short is left out, and so is
/// a window no step falls in; how many steps they held is printed.
fn window_p95s(steps: &[(Time, f64)], end: Time) -> Vec<f64> {
    let whole = end.to_secs_f64().floor().max(0.0) as usize;
    let mut windows: Vec<Vec<f64>> = vec![Vec::new(); whole];
    let mut cut = 0usize;
    for &(t, step) in steps {
        let w = t.to_secs_f64().floor().max(0.0) as usize;
        match windows.get_mut(w) {
            Some(window) => window.push(step),
            None => cut += 1,
        }
    }
    let empty = windows.iter().filter(|w| w.is_empty()).count();
    if cut > 0 || empty > 0 {
        eprintln!(
            "window_p95s: {whole} whole 1 s windows before the clip's end at {:.3} s; {cut} steps \
             past the last of them left out, and {empty} windows with no step",
            end.to_secs_f64()
        );
    }
    windows
        .iter()
        .filter_map(|w| bench::percentile(w, 95.0))
        .collect()
}

/// P-GAIN's numbers for a take (4.3), by channel: `ratio` the median of
/// the raw per-sample L = ln(L1 / L0), and `moves` the standard deviation
/// of the stored track over the take. By calibration block, as
/// `Gains::Auto` stores them, unless [`by_track`] read them.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PGain {
    ratio: [f64; 3],
    moves: [f64; 3],
}

/// The median of `values`, the mean of the middle two for an even count;
/// none for none.
fn median(values: &mut [f64]) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let m = values.len() / 2;
    match values.len() {
        0 => None,
        n if n % 2 == 1 => Some(values[m]),
        _ => Some((values[m - 1] + values[m]) / 2.0),
    }
}

/// P-GAIN's numbers of a take whose samples measured `raw` (each sample's
/// L by channel before the hold, NaN where a channel wasn't measured,
/// which the median leaves out) and whose stored track is `track`. A
/// channel measured at no sample has a ratio of 0, as `gain::hold` holds
/// such a channel at 0.0 throughout. `moves` is the track's standard
/// deviation about its mean over its samples, each sample weighed alike.
fn p_gain(raw: &[[f64; 3]], track: &[[f32; 3]]) -> PGain {
    let mut p = PGain {
        ratio: [0.0; 3],
        moves: [0.0; 3],
    };
    for c in 0..3 {
        let mut measured: Vec<f64> = raw.iter().map(|s| s[c]).filter(|l| l.is_finite()).collect();
        p.ratio[c] = median(&mut measured).unwrap_or(0.0);
        if !track.is_empty() {
            let n = track.len() as f64;
            let mean = track.iter().map(|s| f64::from(s[c])).sum::<f64>() / n;
            let var = track
                .iter()
                .map(|s| (f64::from(s[c]) - mean).powi(2))
                .sum::<f64>()
                / n;
            p.moves[c] = var.sqrt();
        }
    }
    p
}

/// `p`, by calibration block, read by track under `binding`: block b
/// reads track 1 − b under [`Binding::Reversed`] (the X5 row's), so a
/// ratio of block 1 over block 0 is track 0's over track 1's and its log
/// is negated; under [`Binding::Direct`] it is the same. How far the
/// track moves has no sign and is kept.
fn by_track(p: &PGain, binding: Binding) -> PGain {
    match binding {
        Binding::Direct => *p,
        Binding::Reversed => PGain {
            ratio: p.ratio.map(|l| -l),
            moves: p.moves,
        },
    }
}

/// The exposure default 4.3's rule gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Off,
    Auto,
}

/// The default over `takes`: Off only when every channel of every take
/// has |ratio| under [`RATIO_OFF`] and moves under [`MOVES_OFF`]; Auto
/// otherwise.
fn verdict(takes: &[PGain]) -> Verdict {
    let off = takes.iter().all(|p| {
        p.ratio.iter().all(|l| l.abs() < RATIO_OFF) && p.moves.iter().all(|m| *m < MOVES_OFF)
    });
    if off { Verdict::Off } else { Verdict::Auto }
}

/// Whether one take's numbers `p` give the default `want`, or what they
/// give instead and why.
fn reads(want: Verdict, p: &PGain) -> Result<(), String> {
    let got = verdict(&[*p]);
    if got == want {
        Ok(())
    } else {
        Err(format!(
            "{got:?}, not {want:?}: ratio {:+.6?}, moves {:.6?}",
            p.ratio, p.moves
        ))
    }
}

/// What sets a non-Off verdict, take by take: each channel past a
/// bound, as `take: channel ratio|moves value`.
fn past_bounds(takes: &[(&str, PGain)]) -> Vec<String> {
    let mut out = Vec::new();
    for (name, p) in takes {
        for (c, channel) in ["red", "green", "blue"].into_iter().enumerate() {
            if p.ratio[c].abs() >= RATIO_OFF {
                out.push(format!("{name}: {channel} ratio {:+.4}", p.ratio[c]));
            }
            if p.moves[c] >= MOVES_OFF {
                out.push(format!("{name}: {channel} moves {:.4}", p.moves[c]));
            }
        }
    }
    out
}

/// The gate rule on made-up windows (M3 plan 16 and 19.4, with σ the
/// window spread, [`Spread::sigma`]): a spread with p95 0.6 and σ 0.1 is
/// under 2 LSB; one with p95 1.9 and σ 0.2 sets a floor of 2.5, which
/// 2.4 keeps and 2.6 doesn't; two windows or more give a spread whose σ
/// is written as the larger of its se and sd, and is its sd. Control:
/// one window alone read as gated, which must fail.
#[test]
fn the_step_gate_needs_two_windows() {
    let _time = timed("the_step_gate_needs_two_windows");
    let made = |p95: f64, sigma: f64| Spread {
        windows: 4,
        p95,
        se: sigma / 2.0,
        sd: sigma,
    };
    assert_eq!(gate(&made(0.6, 0.1)), Gate::UnderTwo);
    assert!(Gate::UnderTwo.passes(1.99) && !Gate::UnderTwo.passes(2.0));
    let g = gate(&made(1.9, 0.2));
    let Gate::Floor(floor) = g else {
        panic!("p95 1.9 and σ 0.2 gave {g:?}");
    };
    assert!((floor - 2.5).abs() < 1e-12, "the floor is {floor}");
    assert!(g.passes(2.4), "2.4 against {g:?}");
    assert!(!g.passes(2.6), "2.6 against {g:?}");
    // se is the larger where a made-up σ says so.
    assert_eq!(
        Spread {
            windows: 2,
            p95: 1.0,
            se: 0.3,
            sd: 0.2
        }
        .sigma(),
        0.3
    );

    let p95s = [0.6, 0.9, 0.7, 1.2];
    let s = spread(&p95s).expect("four windows are a spread");
    eprintln!(
        "spread of {p95s:?}: {} windows, p95 {:.4}, se {:.4}, sd {:.4}, σ {:.4}, gate {:?}",
        s.windows,
        s.p95,
        s.se,
        s.sd,
        s.sigma(),
        gate(&s)
    );
    assert_eq!(s.windows, 4);
    assert!((s.p95 - 0.85).abs() < 1e-12, "p95 {}", s.p95);
    assert!(s.se < s.sd && s.sigma() == s.sd, "{s:?}");
    assert!(spread(&p95s[..2]).is_some());

    must_fail("one window alone read as gated", spread(&[0.6]).is_some());
    eprintln!("one window alone: unmeasured, as it must be");
}

/// The rule the window's preference for a verified LRV is read by (M3.15's
/// fix round, E4), on made-up p95s beside a master's step of 9.25 LSB and
/// gains off's of 10.125: an LRV step 0.125 above the master's keeps it,
/// as do one 0.25 above to the bit, one 0.25 under and one 0.75 under (the
/// rule is one-sided: an LRV track far better than the master's is kept,
/// where a rule reading 0.25 either way would refuse it); one 0.32 above
/// doesn't, nor one within 0.25 of the master's that isn't under gains
/// off's. Controls: the LRV's step 0.26 above the master's, and
/// one 0.1 above the master's but at gains off's, each read as kept,
/// which must fail.
#[test]
fn the_lrv_track_is_kept_within_a_quarter_lsb_under_gains_off() {
    let _time = timed("the_lrv_track_is_kept_within_a_quarter_lsb_under_gains_off");
    let (master, off) = (9.25, 10.125);
    for lrv in [9.375, 9.5, 9.0, 8.5] {
        lrv_kept(lrv, master, off).unwrap_or_else(|e| panic!("{lrv} beside {master}: {e}"));
    }
    let past = lrv_kept(9.57, master, off).unwrap_err();
    assert!(past.contains("past 0.25"), "{past}");
    let not_under = lrv_kept(5.0, 4.9, 4.95).unwrap_err();
    assert!(not_under.contains("not under gains off's"), "{not_under}");

    let over = must_fail(
        "the LRV's step 0.26 LSB above the master's read as kept",
        lrv_kept(9.51, master, off),
    );
    eprintln!("control, 0.26 above: {over}");
    let at_off = must_fail(
        "the LRV's step at gains off's read as kept",
        lrv_kept(4.1, 4.0, 4.1),
    );
    eprintln!("control, at gains off's: {at_off}");
}

/// P-GAIN's numbers read by block and by track (4.3; M3 plan amendment
/// 11, 1673-1676): made-up takes with every channel under both bounds
/// give Off; one channel's ratio at 0.0100 gives Auto; amendment 11's
/// clip 8 by track, −0.0120, −0.0365 and −0.0602, gives Auto, and its
/// numbers by block, read by track under the X5 row's
/// `Binding::Reversed`, give them back. Control: clip 8's numbers by
/// block read by track without the sign (under `Binding::Direct`), which
/// must not give amendment 11's.
#[test]
fn p_gains_numbers_are_read_by_block_and_by_track() {
    let _time = timed("p_gains_numbers_are_read_by_block_and_by_track");
    let under = PGain {
        ratio: [0.0099, -0.0099, 0.0],
        moves: [0.0049, 0.0, 0.004],
    };
    assert_eq!(verdict(&[under, under]), Verdict::Off);
    let one_over = PGain {
        ratio: [0.0, 0.0100, 0.0],
        ..under
    };
    assert_eq!(verdict(&[under, one_over]), Verdict::Auto);
    assert_eq!(
        past_bounds(&[("made-up", one_over)]),
        ["made-up: green ratio +0.0100"]
    );
    let moving = PGain {
        moves: [0.0, 0.0, 0.0050],
        ..under
    };
    assert_eq!(verdict(&[moving]), Verdict::Auto);

    let clip8_by_track = [-0.0120, -0.0365, -0.0602];
    let clip8_by_block = PGain {
        ratio: clip8_by_track.map(|l: f64| -l),
        moves: [0.0; 3],
    };
    let read = by_track(&clip8_by_block, Binding::Reversed);
    eprintln!(
        "clip 8 by block {:?}, by track {:?}",
        clip8_by_block.ratio, read.ratio
    );
    assert_eq!(read.ratio, clip8_by_track);
    assert_eq!(verdict(&[read]), Verdict::Auto);
    assert_eq!(verdict(&[clip8_by_block]), Verdict::Auto);

    let unsigned = by_track(&clip8_by_block, Binding::Direct);
    must_fail(
        "clip 8 read by track without the sign",
        unsigned.ratio == clip8_by_track,
    );
    eprintln!(
        "clip 8 read without the sign: {:?}, not amendment 11's",
        unsigned.ratio
    );
}

// The takes, Tier 2c.

/// The name of a run's folder, before the id of its process.
const RUN: &str = "export-tier2-exposure-";

/// A folder of this test binary's for its twins, kept for the run. The
/// folders of runs that have ended go first, so that they don't pile up.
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

/// The planted gain, block 1's over block 0's, by channel: half a stop,
/// and 5 % more red, as `tests/analysis.rs` plants it.
const G: [f64; 3] = [
    1.05 * std::f64::consts::SQRT_2,
    std::f64::consts::SQRT_2,
    std::f64::consts::SQRT_2,
];

/// A camera file to analyse, with what a new camera project of it gets,
/// made as synth's `stitch_fixture_with` makes a twin's: the master
/// probed, its first lens track opened for its stream's info,
/// `project_media` for the media and its fingerprint, and
/// `camera_source` on the report for the source (the X5 row's tune and
/// geometry, gains Off).
struct Take {
    master: PathBuf,
    media: Media,
    source: DualFisheye,
    fingerprint: Fingerprint,
}

impl Take {
    fn of(master: &Path) -> Take {
        let report = probe(master).unwrap();
        let lenses = report.camera_file.lenses.as_ref().expect("a camera's pair");
        let request = VideoRequest {
            stream: Some(lenses.tracks[0]),
            ..VideoRequest::default()
        };
        let info = FfmpegBackend::new()
            .open_video(master, &request)
            .unwrap()
            .info()
            .clone();
        let src = spherecut_media::Source::path(master);
        let media = project_media(src, master, &info).unwrap();
        let source = camera_source(src, &report)
            .unwrap()
            .expect("a calibration a stitch reads");
        assert_eq!(source.gains, Gains::Off {});
        Take {
            master: master.to_path_buf(),
            fingerprint: media.fingerprint.clone(),
            media,
            source,
        }
    }

    /// The twin of `gain` on block 1, 2 × 384² and 60 frames at 29.97,
    /// written under the run's folder in `dir`, its bytes printed; with
    /// `lrv`, its LRV beside it, 2 × 192 by 192 and lossless, as
    /// `tests/analysis.rs` writes its `l1`.
    fn twin(gain: [f64; 3], dir: &str, lrv: bool) -> Take {
        let began = Instant::now();
        let dir = files_dir().join(dir);
        std::fs::remove_dir_all(&dir).ok();
        let mut spec = gained_spec(384, 60, FrameRate::FPS_29_97, gain);
        if lrv {
            spec.lrv = Some(LrvSpec {
                side: 192,
                quality: Quality::Lossless,
            });
        }
        let files = write_insv(&spec, &dir).unwrap();
        let t = Take::of(&files.master);
        eprintln!(
            "the twin of {gain:?}: {} bytes{}, written in {:.3} s",
            std::fs::metadata(&t.master).unwrap().len(),
            files.lrv.as_ref().map_or(String::new(), |l| format!(
                ", its LRV {} bytes",
                std::fs::metadata(l).unwrap().len()
            )),
            began.elapsed().as_secs_f64()
        );
        t
    }

    fn rate(&self) -> FrameRate {
        self.media.video.rate
    }

    /// The stream's every_n at its rate.
    fn n(&self) -> u64 {
        u64::from(gain::every_n(self.rate()))
    }

    /// A request to analyse the take's master: the 4 Hz instants, the
    /// master, strips on the CPU, `Decoder::Auto`, no pace, no hook and
    /// no fault.
    fn request(&self) -> Request<'_> {
        Request {
            path: &self.master,
            fingerprint: self.fingerprint.clone(),
            source: &self.source,
            frames: Frames::FourHz,
            prefer_lrv: false,
            strips_on: StripsOn::Cpu,
            decoder: Decoder::Auto,
            decode_checks: None,
            pace: None,
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Progress::default()),
            at: None,
            fault: AnalysisFault::default(),
        }
    }
}

/// One analysis, timed, with its counts and its hook's events.
struct Run {
    out: Outcome,
    secs: f64,
    /// Samples done, samples to do, frames handed out and frames decoded.
    counts: [u64; 4],
    /// The strips' share of the walk's time, estimated ([`strips_secs`]).
    strips_s: f64,
    /// From the probe's end to the last frame decoded.
    walk_s: f64,
}

/// `take` analysed with `change` made to its default request, or why
/// not.
fn analysed(take: &Take, change: impl FnOnce(&mut Request<'_>)) -> Result<Run, AnalysisError> {
    let seen: Mutex<Vec<(Instant, Point)>> = Mutex::new(Vec::new());
    let hook = |p: Point| seen.lock().unwrap().push((Instant::now(), p));
    let mut r = take.request();
    r.at = Some(&hook);
    change(&mut r);
    let progress = Arc::clone(&r.progress);
    let began = Instant::now();
    let out = analysis::analyse(r);
    let secs = began.elapsed().as_secs_f64();
    let counts = [
        progress.samples_done.load(Ordering::Relaxed),
        progress.samples_total.load(Ordering::Relaxed),
        progress.frames_out.load(Ordering::Relaxed),
        progress.frames_decoded.load(Ordering::Relaxed),
    ];
    let events = seen.into_inner().unwrap();
    let probed = events
        .iter()
        .find(|(_, p)| *p == Point::Probed)
        .map(|(t, _)| *t);
    let last = events
        .iter()
        .rev()
        .find(|(_, p)| matches!(p, Point::Decoded { .. }))
        .map(|(t, _)| *t);
    let walk_s = match (probed, last) {
        (Some(a), Some(b)) => b.duration_since(a).as_secs_f64(),
        _ => 0.0,
    };
    Ok(Run {
        out: out?,
        secs,
        counts,
        strips_s: strips_secs(&events),
        walk_s,
    })
}

/// The strips' wall time in a master's analysis, estimated from its
/// hook, which sees the decodes alone: after each pair, the gap from
/// lens 1's last frame to lens 0's next holds the pair's strips and lens
/// 0's next decode (and, under Rule B, its catch-up); the gap from that
/// run of lens 0's frames to lens 1's next holds lens 1's, which stands
/// for lens 0's and is taken off. An LRV's walk, one decoder, gives 0.
fn strips_secs(events: &[(Instant, Point)]) -> f64 {
    let decoded: Vec<(Instant, usize)> = events
        .iter()
        .filter_map(|&(t, p)| match p {
            Point::Decoded { lens, .. } => Some((t, lens)),
            _ => None,
        })
        .collect();
    let mut total = 0.0;
    let mut i = 1;
    while i < decoded.len() {
        if !(decoded[i - 1].1 == 1 && decoded[i].1 == 0) {
            i += 1;
            continue;
        }
        let after_pair = decoded[i].0.duration_since(decoded[i - 1].0).as_secs_f64();
        let mut j = i;
        while j < decoded.len() && decoded[j].1 == 0 {
            j += 1;
        }
        if let Some(&(next, _)) = decoded.get(j) {
            let other_lens = next.duration_since(decoded[j - 1].0).as_secs_f64();
            total += (after_pair - other_lens).max(0.0);
        }
        i = j;
    }
    total
}

/// L = ln(g0 / g1) of `gains` at `t`, by channel: the track's own log
/// ratio, read back through `Gains::at`.
fn l_at(gains: &Gains, t: Time) -> [f64; 3] {
    let [g0, g1] = gains.at(t);
    [0, 1, 2].map(|c| (g0[c] / g1[c]).ln())
}

/// The track `gains` holds.
fn track(gains: &Gains) -> &[[f32; 3]] {
    match gains {
        Gains::Auto { log_ratio, .. } => log_ratio,
        other => panic!("an analysis stored {other:?}"),
    }
}

/// `gains`' track negated: the match turned the wrong way.
fn negated(gains: &Gains) -> Gains {
    let mut g = gains.clone();
    if let Gains::Auto { log_ratio, .. } = &mut g {
        for s in log_ratio.iter_mut() {
            *s = s.map(|l| -l);
        }
    }
    g
}

/// An outcome's raw ratios with a channel not measured as NaN.
fn raw_of(out: &Outcome) -> Vec<[f64; 3]> {
    out.raw
        .iter()
        .map(|s| s.map(|l| l.unwrap_or(f64::NAN)))
        .collect()
}

/// The step across the seam at one frame out of sample.
#[derive(Debug, Clone)]
struct AtFrame {
    /// The frame's clip time.
    t: Time,
    /// The worst channel's |step| in LSB with gains off.
    before: f64,
    /// The same with the stored track's gains at `t`.
    after: f64,
    /// The same with each further track's gains at `t`, in the order
    /// they were given (the LRV's, where it was read).
    also: Vec<f64>,
    /// The same with the track negated.
    wrong_way: f64,
    pixels: usize,
}

/// The worst channel's |step|, NaN for none measured.
fn worst(step: [f64; 3]) -> f64 {
    step.iter().map(|s| s.abs()).fold(f64::NAN, f64::max)
}

/// The step across `take`'s seam at the frames halfway between its
/// samples, k · n + ⌊n / 2⌋ for k from 0 to the samples less 2 (whole
/// frames out of sample: none is a frame the analysis measured), through
/// `analysis::walk` on the master and CPU strips at `StripSpec::TIER2`,
/// by `gain::seam_step`: with gains off, with `gains` at each frame's
/// clip time, with each of `also` the same way, and with `gains`
/// negated. With the walk's time.
fn steps(
    take: &Take,
    n_samples: usize,
    gains: &Gains,
    also: &[&Gains],
) -> (Vec<AtFrame>, f64, &'static str) {
    let n = take.n();
    let targets: Vec<u64> = (0..n_samples.saturating_sub(1) as u64)
        .map(|k| k * n + n / 2)
        .collect();
    let wrong = negated(gains);
    let mut rig: Option<Rig> = None;
    let mut out = Vec::with_capacity(targets.len());
    let request = take.request();
    let began = Instant::now();
    let decode = analysis::walk(&request, &targets, &mut |_, [a, b]| {
        if rig.is_none() {
            let built = take.source.rig([a.size().0, b.size().0]);
            rig = Some(built.map_err(|e| AnalysisError::Refused(e.to_string()))?);
        }
        let Some(rig) = rig.as_ref() else {
            return Err(AnalysisError::Refused("no rig".into()));
        };
        let strips = seam::strips(rig, [a, b], &StripSpec::TIER2)
            .map_err(|e| AnalysisError::Strips(e.to_string()))?;
        let off = [[1.0; 3]; 2];
        let matched = gain::seam_step(&strips, off, gains.at(a.time));
        let turned = gain::seam_step(&strips, off, wrong.at(a.time));
        out.push(AtFrame {
            t: a.time,
            before: worst(matched.before),
            after: worst(matched.after),
            also: also
                .iter()
                .map(|g| worst(gain::seam_step(&strips, off, g.at(a.time)).after))
                .collect(),
            wrong_way: worst(turned.after),
            pixels: matched.pixels,
        });
        Ok(())
    })
    .unwrap();
    let secs = began.elapsed().as_secs_f64();
    assert_eq!(out.len(), targets.len(), "a midpoint's pair never came");
    (out, secs, decode.path)
}

/// The steps of `at` that measured anything, as `window_p95s` takes
/// them, by `which` of each.
fn timed_steps(at: &[AtFrame], which: impl Fn(&AtFrame) -> f64) -> Vec<(Time, f64)> {
    at.iter()
        .filter(|s| s.pixels > 0 && which(s).is_finite())
        .map(|s| (s.t, which(s)))
        .collect()
}

/// The p95 over every measured frame of `at`, by `which`.
fn p95_of(at: &[AtFrame], which: impl Fn(&AtFrame) -> f64) -> f64 {
    let v: Vec<f64> = timed_steps(at, which).into_iter().map(|(_, s)| s).collect();
    bench::percentile(&v, 95.0).unwrap_or(f64::NAN)
}

/// Which LRV analyses [`step_of`] adds to the master's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WithLrv {
    /// None: the take has no LRV.
    No,
    /// The LRV's, as the window's job asks it (`prefer_lrv`).
    Read,
    /// That, and the LRV read with its halves swapped
    /// (`AnalysisFault::lrv_halves_swapped`), the twin's control.
    AndSwapped,
}

/// What a take's step measured: its windows' p95s before the match, after
/// it with the master's track and, where its LRV was read, with the
/// LRV's, and the spread after the master's.
struct StepReport {
    before: Vec<f64>,
    after: Vec<f64>,
    spread: Option<Spread>,
    /// The LRV's analysis, where it read the LRV (`Analysed::Lrv`); its
    /// step is each [`AtFrame::also`]'s first.
    lrv: Option<Run>,
    after_lrv: Option<Vec<f64>>,
    /// The LRV read with its halves swapped, under
    /// [`WithLrv::AndSwapped`]; its step is each [`AtFrame::also`]'s
    /// second.
    swapped: Option<Run>,
    /// Whether the take keeps the window's preference for its LRV
    /// ([`lrv_kept`]), where both spreads were measured.
    kept: Option<Result<(), String>>,
}

/// The mean, sample standard deviation and standard error of `before`
/// less `after`, window by window, with how many windows rose (`after`
/// above `before`) and by how much at most; none under two windows.
fn paired(before: &[f64], after: &[f64]) -> Option<(f64, f64, f64, usize, f64)> {
    let d: Vec<f64> = before.iter().zip(after).map(|(b, a)| b - a).collect();
    let n = d.len();
    if n < 2 {
        return None;
    }
    let count = n as f64;
    let mean = d.iter().sum::<f64>() / count;
    let sd = (d.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (count - 1.0)).sqrt();
    let rose = d.iter().filter(|x| **x < 0.0).count();
    let most = d.iter().map(|x| -x).fold(f64::NEG_INFINITY, f64::max);
    Some((mean, sd, sd / count.sqrt(), rose, most))
}

/// The largest |ΔL| by channel between tracks `a` and `b` at a 4 Hz
/// analysis's `samples` sample times of `take`.
fn largest_dl(take: &Take, a: &Gains, b: &Gains, samples: usize) -> [f64; 3] {
    let n = take.n();
    let mut largest = [0.0f64; 3];
    for k in 0..samples as u64 {
        let t = take
            .rate()
            .frame_to_time(i64::try_from(k * n).unwrap())
            .unwrap();
        let (x, y) = (l_at(a, t), l_at(b, t));
        for c in 0..3 {
            largest[c] = largest[c].max((x[c] - y[c]).abs());
        }
    }
    largest
}

/// The segment starts of `out`, the samples' indices with their clip
/// times, and how many restarts they make: every start but the first
/// segment's, sample 0.
fn segment_starts(take: &Take, out: &Outcome) -> String {
    format!(
        "segment starts {:?} at {:?} s ({} restarts)",
        out.starts,
        restart_times(take, &out.starts),
        out.starts.len().saturating_sub(1)
    )
}

/// `take`'s analysis with `prefer_lrv`, as the window's job asks it, and
/// `change` made besides, kept where it read the LRV (`Analysed::Lrv`) and
/// printed as `name`'s with its largest |ΔL| from `master`'s track at its
/// sample times; or none, with why.
fn lrv_of(
    take: &Take,
    name: &str,
    master: &Outcome,
    change: impl FnOnce(&mut Request<'_>),
) -> Option<Run> {
    let run = match analysed(take, |r| {
        r.prefer_lrv = true;
        change(r);
    }) {
        Ok(run) => run,
        Err(e) => {
            eprintln!("{name}: the analysis failed: {e}");
            return None;
        }
    };
    let read = matches!(&run.out.gains, Gains::Auto { input, .. } if input.file == Analysed::Lrv);
    if !read {
        eprintln!(
            "{name}: the LRV was passed over: {}",
            run.out
                .lrv_passed_over
                .as_deref()
                .unwrap_or("(no reason given)")
        );
        return None;
    }
    let largest = largest_dl(take, &run.out.gains, &master.gains, master.raw.len());
    eprintln!(
        "{name}: analysed in {:.3} s, {} samples, frames decoded {}, decode path {}, {}, lost \
         {:?}; its track against the master's at the master's samples: largest |ΔL| \
         {largest:.4?}",
        run.secs,
        run.out.raw.len(),
        run.out.frames_decoded,
        run.out.decode.path,
        segment_starts(take, &run.out),
        run.out.lost
    );
    eprintln!(
        "{name}: its track, as stored: {}",
        serde_json::to_string(&run.out.gains).unwrap()
    );
    bench::record(&format!("{name} analysis"), run.secs, "s");
    bench::record(
        &format!("{name} largest dL"),
        largest.iter().copied().fold(0.0, f64::max),
        "ln",
    );
    Some(run)
}

/// The step across `take`'s seam before and after its own analysis's
/// match, each number printed and recorded as `name`'s, never gated: the
/// analysis, the walk at the midpoints, each window's p95 before and
/// after, the spread after, the gate the rule would set from it beside
/// the step with gains off, and the match's drop paired by window. With
/// `lrv`, the LRV's analysis too, as the window's job reads it, and its
/// step beside the master's window by window, with whether the take
/// keeps the window's preference for its LRV ([`lrv_kept`]).
fn step_of(take: &Take, name: &str, lrv: WithLrv) -> (Run, Vec<AtFrame>, StepReport) {
    let run = analysed(take, |_| {}).unwrap();
    let out = &run.out;
    let n_samples = out.raw.len();
    let n = take.n();
    let up_to = frames_up_to_last(take, out);
    eprintln!(
        "{name}: analysed in {:.3} s (walk {:.3} s, strips about {:.3} s): {n_samples} samples \
         every {n} frames at {:?}, counts {:?} (frames decoded {} of the {} up to the last \
         target, both lenses), decode path {}, {}, lost {:?}{}",
        run.secs,
        run.walk_s,
        run.strips_s,
        take.rate(),
        run.counts,
        out.frames_decoded,
        up_to,
        out.decode.path,
        segment_starts(take, out),
        out.lost,
        out.one_segment
            .as_deref()
            .map_or(String::new(), |w| format!(", one segment: {w}"))
    );
    eprintln!(
        "{name}: the master's track, as stored: {}",
        serde_json::to_string(&out.gains).unwrap()
    );
    bench::record(&format!("{name} analysis"), run.secs, "s");
    bench::record(
        &format!("{name} frames decoded"),
        out.frames_decoded as f64,
        "frames",
    );
    let lrv_run = match lrv {
        WithLrv::No => None,
        WithLrv::Read | WithLrv::AndSwapped => lrv_of(take, &format!("{name} LRV"), out, |_| {}),
    };
    let swapped = match (lrv, &lrv_run) {
        (WithLrv::AndSwapped, Some(_)) => lrv_of(
            take,
            &format!("{name} LRV with its halves swapped"),
            out,
            |r| r.fault.lrv_halves_swapped = true,
        ),
        _ => None,
    };
    let also: Vec<&Gains> = lrv_run
        .iter()
        .chain(&swapped)
        .map(|r| &r.out.gains)
        .collect();
    let (at, walk_s, path) = steps(take, n_samples, &out.gains, &also);
    eprintln!(
        "{name}: the step at {} midpoints walked in {walk_s:.3} s ({path}), {} kept pixels at the first",
        at.len(),
        at.first().map_or(0, |s| s.pixels)
    );
    bench::record(&format!("{name} step walk"), walk_s, "s");
    let end = take.media.video.duration;
    let before = window_p95s(&timed_steps(&at, |s| s.before), end);
    let after = window_p95s(&timed_steps(&at, |s| s.after), end);
    let after_lrv = lrv_run
        .as_ref()
        .map(|_| window_p95s(&timed_steps(&at, |s| s.also[0]), end));
    for (w, (b, a)) in before.iter().zip(&after).enumerate() {
        match after_lrv.as_ref().and_then(|l| l.get(w)) {
            Some(l) => eprintln!(
                "{name}: window {w}: p95 {b:.3} LSB before, {a:.3} after the master's track, \
                 {l:.3} after the LRV's ({:+.3})",
                l - a
            ),
            None => eprintln!("{name}: window {w}: p95 {b:.3} LSB before, {a:.3} after"),
        }
    }
    let off = spread(&before);
    let off_p95 = before.iter().sum::<f64>() / before.len().max(1) as f64;
    bench::record(&format!("{name} p95 before"), off_p95, "LSB");
    let measured = spread(&after);
    match &measured {
        Some(s) => {
            let g = gate(s);
            let holds_nothing = match g {
                Gate::Floor(f) if f >= off_p95 => format!(
                    ", a floor above the gains-off p95 of {off_p95:.3}: the step with the match \
                     off keeps it too, so on this take it would hold nothing"
                ),
                _ => String::new(),
            };
            eprintln!(
                "{name}: after the match with the master's track over {} windows: p95 {:.3} LSB, \
                 se {:.3}, sd {:.3}, σ (the window spread) {:.3}; with gains off, p95 {off_p95:.3}{}. \
                 Recorded, not gated (M3 plan 16, 19.4): the rule would set {g:?}{holds_nothing}",
                s.windows,
                s.p95,
                s.se,
                s.sd,
                s.sigma(),
                off.map_or(String::new(), |o| format!(" (sd {:.3})", o.sd)),
            );
            if let Some((mean, sd, se, rose, most)) = paired(&before, &after) {
                eprintln!(
                    "{name}: paired by window, the match lowers the step's p95 by a mean {mean:.3} \
                     LSB (sd {sd:.3}, se {se:.3}); {}",
                    if rose > 0 {
                        format!("{rose} of {} windows rose, by up to {most:.3}", after.len())
                    } else {
                        format!("none of {} windows rose", after.len())
                    }
                );
                bench::record(&format!("{name} paired drop"), mean, "LSB");
            }
            bench::record(&format!("{name} p95 after"), s.p95, "LSB");
            bench::record(&format!("{name} sigma after"), s.sigma(), "LSB");
            if let Gate::Floor(f) = g {
                bench::record(&format!("{name} floor the rule would set"), f, "LSB");
            }
        }
        None => eprintln!(
            "{name}: {} windows after the match, too few for a spread",
            after.len()
        ),
    }
    let spread_lrv = after_lrv.as_deref().and_then(spread);
    let mut kept = None;
    if let (Some(l), Some(m), Some(windows)) = (&spread_lrv, &measured, &after_lrv) {
        let less: Vec<f64> = windows.iter().zip(&after).map(|(l, a)| l - a).collect();
        let mean = less.iter().sum::<f64>() / less.len() as f64;
        let sd = (less.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (less.len() as f64 - 1.0))
            .sqrt();
        let (w_most, most) =
            less.iter()
                .copied()
                .enumerate()
                .fold(
                    (0, f64::NEG_INFINITY),
                    |(i, m), (j, x)| {
                        if x > m { (j, x) } else { (i, m) }
                    },
                );
        let above = less.iter().filter(|x| **x > 0.0).count();
        eprintln!(
            "{name}: after the match with the LRV's track over {} windows: p95 {:.3} LSB, se \
             {:.3}, sd {:.3}, σ {:.3}; window by window, the LRV's track less the master's: mean \
             {mean:+.3} LSB, sd {sd:.3}, most {most:+.3} (window {w_most}), {above} of {} \
             windows above the master's",
            l.windows,
            l.p95,
            l.se,
            l.sd,
            l.sigma(),
            less.len()
        );
        let verdict = lrv_kept(l.p95, m.p95, off_p95);
        eprintln!(
            "{name}: the window's preference for its verified LRV (M3.15's fix round, E4: the \
             LRV's p95 at most {LRV_ABOVE} LSB above the master's {:.3} and under gains off's \
             {off_p95:.3}): {}; recorded, not gated",
            m.p95,
            match &verdict {
                Ok(()) => format!("kept, at {:.3} ({:+.3})", l.p95, l.p95 - m.p95),
                Err(why) => format!("not kept: {why}"),
            }
        );
        bench::record(&format!("{name} LRV p95 after"), l.p95, "LSB");
        bench::record(&format!("{name} LRV sigma after"), l.sigma(), "LSB");
        bench::record(&format!("{name} LRV less master"), mean, "LSB");
        kept = Some(verdict);
    }
    (
        run,
        at,
        StepReport {
            before,
            after,
            spread: measured,
            lrv: lrv_run,
            after_lrv,
            swapped,
            kept,
        },
    )
}

/// The clip times of `starts`, the samples' indices, in seconds.
fn restart_times(take: &Take, starts: &[usize]) -> Vec<String> {
    starts
        .iter()
        .map(|&s| {
            let t = take
                .rate()
                .frame_to_time(i64::try_from(s as u64 * take.n()).unwrap())
                .unwrap();
            format!("{:.3}", t.to_secs_f64())
        })
        .collect()
}

/// Peak memory so far, printed and recorded under `name`.
fn peak(name: &str) {
    match memory::peak_rss_kib() {
        Some(kib) => {
            eprintln!(
                "{name}: VmHWM {kib} KiB ({:.2} GiB)",
                kib as f64 / 1048576.0
            );
            bench::record(&format!("{name} VmHWM"), kib as f64, "KiB");
        }
        None => eprintln!("{name}: VmHWM unread"),
    }
}

/// The step across the seam before and after the match (M3 plan 16 at
/// 4828-4829, 19.4 at 4959): on clip 9, and on take 17 when it has a
/// file, the worst channel's step at the frames halfway between samples,
/// with gains off and with the analysis's own track, each disjoint 1 s
/// window's p95, and the spread after the match, printed and recorded
/// with the gate the rule would set from it, beside the step with gains
/// off, and the match's drop paired by window; never gated on the take's
/// numbers (clip 9 is recorded; 19.4's gate is take 17's, set by a
/// reviewed change). And, for the window's preference for a verified LRV
/// (M3.15's fix round, E4), on clips 9 and 10: each take's LRV analysed
/// as the window's job reads it (`prefer_lrv`, here with its strips on
/// the CPU), the step after its track beside the master's window by
/// window, and whether the take keeps the preference by [`lrv_kept`];
/// recorded, never gated.
///
/// Controls first, on the twin of `G` on block 1 (2 × 384², 60 frames at
/// 29.97) with its LRV: its step with gains off under 2 LSB at p95, which
/// must fail; its matched step under 1 LSB at p95 (rung 1's), by the
/// master's track and by the LRV's; the gate its two windows set, under
/// 2 LSB, which its windows with the first pushed 2 LSB up must not set;
/// its track negated making the step no larger than with gains off,
/// which must fail; and the step after the LRV read with its halves
/// swapped under 1 LSB, which must fail.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn exposure_step_after_match() {
    let dir = tier2::require_samples_cpu();
    let began = Instant::now();

    let twin = Take::twin(G, "step-twin", true);
    let (_, at, report) = step_of(&twin, "exposure_step_after_match twin", WithLrv::AndSwapped);
    for s in &at {
        eprintln!(
            "twin at {:.3} s: before {:.3}, after {:.4}, after the LRV's and the LRV's swapped \
             {:.4?}, the track negated {:.3} LSB, {} pixels",
            s.t.to_secs_f64(),
            s.before,
            s.after,
            s.also,
            s.wrong_way,
            s.pixels
        );
    }
    let before = p95_of(&at, |s| s.before);
    let after = p95_of(&at, |s| s.after);
    let wrong = p95_of(&at, |s| s.wrong_way);
    let off = must_fail(
        "the twin's step with gains off under 2 LSB",
        below(before, 2.0),
    );
    eprintln!("control: the twin's step with gains off, p95 {off:.3} LSB, isn't under 2");
    assert!(
        below(after, 1.0).passes() == Some(true),
        "the twin's matched step, p95 {after:.4} LSB, isn't under rung 1's 1 LSB"
    );
    eprintln!("the twin's matched step: p95 {after:.4} LSB, under 1");
    assert_eq!(
        report.after.len(),
        2,
        "the twin's two whole windows: {:?}",
        report.after
    );
    let set = report.spread.map(|s| gate(&s));
    assert_eq!(
        set,
        Some(Gate::UnderTwo),
        "the twin's windows {:?} set {set:?}",
        report.after
    );
    let mut pushed = report.after.clone();
    pushed[0] += 2.0;
    let pushed_set = spread(&pushed).map(|s| gate(&s));
    must_fail(
        "the twin's windows, the first pushed 2 LSB up, read as under 2 LSB",
        pushed_set == Some(Gate::UnderTwo),
    );
    eprintln!(
        "the twin's windows {:.4?} set {set:?}; control: pushed to {pushed:.4?} they set \
         {pushed_set:?}",
        report.after
    );
    let turned = must_fail(
        "the twin's track negated, its step no larger than with gains off",
        at_most(wrong, before),
    );
    eprintln!("control: the track negated, p95 {turned:.3} LSB against {before:.3} with gains off");
    assert!(report.lrv.is_some(), "the twin's LRV wasn't read");
    assert!(
        report.swapped.is_some(),
        "the twin's LRV wasn't read with its halves swapped"
    );
    let lrv_after = p95_of(&at, |s| s.also[0]);
    assert!(
        below(lrv_after, 1.0).passes() == Some(true),
        "the twin's step after its LRV's track, p95 {lrv_after:.4} LSB, isn't under 1"
    );
    eprintln!("the twin's step after its LRV's track: p95 {lrv_after:.4} LSB, under 1");
    let swapped = must_fail(
        "the twin's step after its LRV read with its halves swapped under 1 LSB",
        below(p95_of(&at, |s| s.also[1]), 1.0),
    );
    eprintln!("control: the LRV read with its halves swapped leaves p95 {swapped:.3} LSB");
    peak("exposure_step_after_match twin");
    eprintln!("the twin's phase: {:.3} s", began.elapsed().as_secs_f64());

    let mut preference = Vec::new();
    for (role, label, must) in [
        ("handheld_flips", "clip 9", true),
        ("slow_turns", "clip 10", false),
    ] {
        let phase = Instant::now();
        let entry = samples::entry(role);
        let master = match samples::master_in(&dir, entry) {
            Ok(m) => m,
            Err(why) if must => panic!("{label}: {why}"),
            Err(why) => {
                bench::not_measured(&format!("exposure_step_after_match {label}"), why);
                continue;
            }
        };
        let take = Take::of(&master);
        eprintln!(
            "{label}: opened in {:.3} s, {:?} at {:?}",
            phase.elapsed().as_secs_f64(),
            take.media.video.duration,
            take.rate()
        );
        let lrv = match samples::lrv_in(&dir, entry) {
            Ok(_) => WithLrv::Read,
            Err(why) => {
                eprintln!("{label}: no LRV: {why}");
                WithLrv::No
            }
        };
        let name = format!("exposure_step_after_match {label}");
        let (_, _, report) = step_of(&take, &name, lrv);
        let windows = report.after.len();
        assert!(
            report.spread.is_some(),
            "{label} measured {windows} windows after the match, fewer than two"
        );
        let two = |v: &[f64]| v.iter().map(|x| format!("{x:.2}")).collect::<Vec<_>>();
        eprintln!(
            "{label}: {windows} windows, before {:?}",
            two(&report.before)
        );
        eprintln!("{label}: after {:?}", two(&report.after));
        if let Some(l) = &report.after_lrv {
            eprintln!("{label}: after the LRV's track {:?}", two(l));
        }
        preference.push(format!(
            "{label} {}",
            match &report.kept {
                Some(Ok(())) => "kept".to_owned(),
                Some(Err(why)) => format!("not kept ({why})"),
                None => "unmeasured".to_owned(),
            }
        ));
        eprintln!("{label}'s phase: {:.3} s", phase.elapsed().as_secs_f64());
        peak(&name);
    }
    eprintln!(
        "exposure_step_after_match: the window's preference for a verified LRV (E4), recorded: {}",
        preference.join("; ")
    );
    bench::note(format!(
        "exposure_step_after_match: the window's preference for a verified LRV: {}",
        preference.join("; ")
    ));

    match samples::master_in(&dir, samples::entry("shade_to_sun")) {
        Ok(master) => {
            let t17 = Instant::now();
            let take = Take::of(&master);
            let (_, _, report) = step_of(&take, "exposure_step_after_match take 17", WithLrv::No);
            assert!(
                report.spread.is_some(),
                "take 17 measured {} windows after the match, fewer than two",
                report.after.len()
            );
            eprintln!("take 17's phase: {:.3} s", t17.elapsed().as_secs_f64());
        }
        Err(why) => bench::not_measured("exposure_step_after_match take 17", why),
    }
    peak("exposure_step_after_match");
    eprintln!(
        "exposure_step_after_match: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// One take's P-GAIN numbers, printed and recorded under `name`: by
/// block and by track (under the source's binding), its restarts and
/// lost targets, its counts, its decode path and its times.
fn p_gain_of(take: &Take, name: &str, run: &Run) -> PGain {
    let out = &run.out;
    let p = p_gain(&raw_of(out), track(&out.gains));
    let binding = take.source.geometry.binding;
    let t = by_track(&p, binding);
    eprintln!(
        "{name}: {} samples, ratio by block {:+.4?}, by track ({binding:?}) {:+.4?}; moves \
         {:.4?}",
        out.raw.len(),
        p.ratio,
        t.ratio,
        p.moves
    );
    eprintln!(
        "{name}: {}, lost {:?}{}; frames out {} and decoded {} (counts {:?}), decode path {}; \
         {:.3} s, the walk {:.3} s, its strips about {:.3} s and its decode about {:.3} s",
        segment_starts(take, out),
        out.lost,
        out.one_segment
            .as_deref()
            .map_or(String::new(), |w| format!(", one segment: {w}")),
        run.counts[2],
        out.frames_decoded,
        run.counts,
        out.decode.path,
        run.secs,
        run.walk_s,
        run.strips_s,
        (run.walk_s - run.strips_s).max(0.0)
    );
    for (c, channel) in ["red", "green", "blue"].into_iter().enumerate() {
        bench::record(
            &format!("{name} ratio {channel} by track"),
            t.ratio[c],
            "ln",
        );
        bench::record(&format!("{name} moves {channel}"), p.moves[c], "ln");
    }
    bench::record(&format!("{name} analysis"), run.secs, "s");
    bench::record(
        &format!("{name} frames decoded"),
        out.frames_decoded as f64,
        "frames",
    );
    p
}

/// The frames, both lenses', up to a 4 Hz analysis's last target.
fn frames_up_to_last(take: &Take, out: &Outcome) -> u64 {
    2 * ((out.raw.len() as u64 - 1) * take.n() + 1)
}

/// P-GAIN on Pat's takes (4.3 at 3206 and 3307-3310; M3 plan amendment
/// 11): each take's ratio and how far its track moves, by block and by
/// track, and the exposure default the rule gives over every take
/// measured, with what sets it; on 006 and 007, Rule B's skip; where a
/// take's LRV verifies, its track beside the master's; and the keyframes'
/// track beside the 4 Hz one. Failed only where an analysis didn't run,
/// a control passed, or Rule B's skip missed its bound, which is
/// asserted once every take is measured, so that a miss on 006 still
/// leaves every take's numbers; never on a ratio or a move.
///
/// Controls: the twins of gains 1 and of `G` give Off and Auto, each
/// the other's discriminator, since a rule that gave one default for
/// every take would fail one of them; the twin of gains 1's own numbers,
/// its red ratio moved ln 1.01 further from 0, must not read Off; on
/// 006, Rule A forced (`AnalysisFault::rule_a_always`) must not decode
/// under 60 % of the frames up to the last target.
#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn p_gain_on_pats_takes() {
    let dir = tier2::require_samples_cpu();
    let began = Instant::now();

    let mut twins = Vec::new();
    for (gain, what) in [([1.0; 3], "pgain-twin-1"), (G, "pgain-twin-g")] {
        let twin = Take::twin(gain, what, false);
        let run = analysed(&twin, |_| {}).unwrap();
        twins.push(p_gain_of(
            &twin,
            &format!("p_gain_on_pats_takes {what}"),
            &run,
        ));
    }
    let verdicts: Vec<Verdict> = twins.iter().map(|p| verdict(&[*p])).collect();
    eprintln!("the twins' verdicts: {verdicts:?}");
    reads(Verdict::Off, &twins[0]).unwrap_or_else(|e| panic!("the twin of gains 1: {e}"));
    reads(Verdict::Auto, &twins[1]).unwrap_or_else(|e| panic!("the twin of G: {e}"));
    let mut pushed = twins[0];
    pushed.ratio[0] += RATIO_OFF.copysign(pushed.ratio[0]);
    let why = must_fail(
        "the twin of gains 1 read as Off with its red ratio ln 1.01 further from 0",
        reads(Verdict::Off, &pushed),
    );
    eprintln!(
        "control: the twin of gains 1, its red ratio {:+.6} moved to {:+.6}: {why}",
        twins[0].ratio[0], pushed.ratio[0]
    );
    eprintln!("the twins' phase: {:.3} s", began.elapsed().as_secs_f64());

    let roles = [
        ("clip1_8k30", "004"),
        ("clip2_8k25", "005"),
        ("clip3_5k7_60", "006"),
        ("clip4_4k120", "007"),
        ("tripod_seam", "008"),
        ("handheld_flips", "009"),
        ("slow_turns", "010"),
        ("shade_to_sun", "take 17"),
    ];
    let mut measured: Vec<(&str, PGain)> = Vec::new();
    let mut rule_b_missed: Vec<String> = Vec::new();
    for (role, label) in roles {
        let name = format!("p_gain_on_pats_takes {label}");
        let entry = samples::entry(role);
        let master = match samples::master_in(&dir, entry) {
            Ok(m) => m,
            Err(why) => {
                bench::not_measured(&name, why);
                continue;
            }
        };
        let phase = Instant::now();
        let take = Take::of(&master);
        let run = analysed(&take, |_| {}).unwrap_or_else(|e| panic!("{name}: {e}"));
        let p = p_gain_of(&take, &name, &run);
        measured.push((label, by_track(&p, take.source.geometry.binding)));
        let up_to = frames_up_to_last(&take, &run.out);
        let share = run.out.frames_decoded as f64 / up_to as f64;
        eprintln!(
            "{name}: {} of the {up_to} frames up to the last target decoded ({:.1} %)",
            run.out.frames_decoded,
            100.0 * share
        );

        // Rule B's skip, on the two takes past 30 fps.
        if matches!(label, "006" | "007") {
            let held = below(share, 0.6).passes() == Some(true);
            eprintln!(
                "{name}: Rule B decoded {:.1} % of the frames up to its last target, {}",
                100.0 * share,
                if held {
                    "under 60 %"
                } else {
                    "not under 60 %: the bound MISSED"
                }
            );
            if !held {
                rule_b_missed.push(format!(
                    "{name}: Rule B decoded {:.1} % of the frames up to its last target",
                    100.0 * share
                ));
            }
            if label == "006" {
                let a = analysed(&take, |r| {
                    r.fault = AnalysisFault {
                        rule_a_always: true,
                        ..AnalysisFault::default()
                    };
                })
                .unwrap();
                let forced = a.out.frames_decoded as f64 / frames_up_to_last(&take, &a.out) as f64;
                let got = must_fail(
                    &format!("{name}: Rule A forced decodes under 60 %"),
                    below(forced, 0.6),
                );
                eprintln!(
                    "control: {name} under Rule A decoded {} frames ({:.1} %) in {:.3} s",
                    a.out.frames_decoded,
                    100.0 * got,
                    a.secs
                );
            }
        }

        // The LRV, where it verifies.
        match samples::lrv_in(&dir, entry) {
            Ok(_) => match analysed(&take, |r| r.prefer_lrv = true) {
                Ok(lrv) => {
                    if let Gains::Auto { input, .. } = &lrv.out.gains
                        && input.file == Analysed::Lrv
                    {
                        let largest =
                            largest_dl(&take, &lrv.out.gains, &run.out.gains, run.out.raw.len());
                        let worst = largest.iter().copied().fold(0.0, f64::max);
                        eprintln!(
                            "{name}: the LRV's track ({:.3} s, {} frames decoded) against the \
                             master's at its samples: largest |ΔL| {largest:.4?}{}",
                            lrv.secs,
                            lrv.out.frames_decoded,
                            if worst > 1.005f64.ln() {
                                " — FLAGGED, past ln 1.005"
                            } else {
                                ", within ln 1.005"
                            }
                        );
                        bench::record(&format!("{name} LRV largest dL"), worst, "ln");
                    } else {
                        eprintln!(
                            "{name}: the LRV was passed over: {}",
                            lrv.out
                                .lrv_passed_over
                                .as_deref()
                                .unwrap_or("(no reason given)")
                        );
                    }
                }
                Err(e) => eprintln!("{name}: the LRV's analysis failed: {e}"),
            },
            Err(why) => eprintln!("{name}: no LRV: {why}"),
        }

        // The keyframes alone.
        match analysed(&take, |r| r.frames = Frames::Keyframes) {
            Ok(k) => {
                let Gains::Auto { rate_hz, .. } = &k.out.gains else {
                    panic!("{name}: keyframes stored {:?}", k.out.gains);
                };
                let spacing = (take.rate().to_f64() / rate_hz).round() as u64;
                let mut largest = 0.0f64;
                for j in 0..k.out.raw.len() as u64 {
                    let t = take
                        .rate()
                        .frame_to_time(i64::try_from(j * spacing).unwrap())
                        .unwrap();
                    let (a, b) = (l_at(&k.out.gains, t), l_at(&run.out.gains, t));
                    for c in 0..3 {
                        largest = largest.max((a[c] - b[c]).abs());
                    }
                }
                eprintln!(
                    "{name}: the keyframes' track, {} keyframes {spacing} frames apart, in {:.3} \
                     s ({} frames decoded): largest |ΔL| {largest:.4} from the 4 Hz track at \
                     their times, {} ln 1.005",
                    k.out.raw.len(),
                    k.secs,
                    k.out.frames_decoded,
                    if largest < 1.005f64.ln() {
                        "under"
                    } else {
                        "not under"
                    }
                );
                bench::record(&format!("{name} keyframes largest dL"), largest, "ln");
            }
            Err(e) => eprintln!("{name}: keyframes alone: {e}"),
        }
        eprintln!("{name}: its phase {:.3} s", phase.elapsed().as_secs_f64());
        peak(&name);
    }

    let takes: Vec<PGain> = measured.iter().map(|(_, p)| *p).collect();
    let v = verdict(&takes);
    eprintln!(
        "the default over the {} takes measured: {v:?}; set by {:?}",
        takes.len(),
        past_bounds(&measured)
    );
    bench::note(format!(
        "p_gain_on_pats_takes: the default over {} takes is {v:?}",
        takes.len()
    ));
    assert!(
        above(takes.len() as f64, 0.0).passes() == Some(true),
        "no take measured"
    );
    peak("p_gain_on_pats_takes");
    eprintln!(
        "p_gain_on_pats_takes: {:.3} s",
        began.elapsed().as_secs_f64()
    );
    assert!(
        rule_b_missed.is_empty(),
        "Rule B's skip missed its bound of under 60 %: {}",
        rule_b_missed.join("; ")
    );
}
