//! The exposure match's analysis stands aside once play starts while it
//! decodes, with no window (M3 plan 16 and 13.5; D56, D72):
//! `analysis_stands_aside_once_play_starts_mid_decode`, on the driver
//! the window's job and the agent's call (`export::analysis`), holding
//! each stand-aside a window can't reach: at the master's probe, between
//! the two lenses' opens, inside a target's frames and past half the
//! targets, under Rule A and Rule B. A job pressed while the viewer
//! already plays reaches only its first stand-aside (M3 plan amendment
//! 14's hand-on), so play starts here while the worker already decodes.
//!
//! A timing test, alone in its binary, so that no other test shares its
//! passes' time against the pace's `AT_MOST` (100 ms,
//! `crates/export/src/pace.rs`), as `crates/app/tests/estimate_pace.rs`
//! keeps its own; a failure counts only after it fails again run alone,
//! as `estimate_stands_aside_once_play_starts_mid_decode`'s
//! (`crates/app/tests/fine_tune.rs`) does.
//!
//! Two twins of synth's `project::gained_spec`, each written once a
//! binary into a folder of its own under the binary's run folder, its
//! bytes printed: 2 × 384² of 300 frames at 29.97 (10 s under Rule A at
//! n 7, 43 targets from 0 to 294) and 2 × 384² of 240 frames at 59.94 (4
//! s under Rule B at n 15, 16 targets from 0 to 225). Each run's strips
//! are the CPU's, its decoder `Auto` with doctor's checks run once a
//! binary, as the window's job is handed them, and its pace, cancel flag
//! and counts its own.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use spherecut_core::project::file::head_hash;
use spherecut_core::project::{DualFisheye, Fingerprint};
use spherecut_core::time::FrameRate;
use spherecut_export::Decoder;
use spherecut_export::Pace;
use spherecut_export::analysis::{
    self, AnalysisError, AnalysisFault, Frames, Outcome, Point, Progress, Request, StripsOn,
};
use spherecut_export::pace::AT_MOST;
use spherecut_media::doctor::{self, Check};
use spherecut_media::hw;
use spherecut_media::probe::probe;
use spherecut_media::project::camera_source;
use spherecut_synth::insv::write_insv;
use spherecut_synth::project::gained_spec;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: the largest of its runs alone at
/// this commit plus 20 %. Three runs took real 25.10, 25.25 and 25.30 s
/// (user 47.8 to 48.6 s, sys 1.8 to 2.1 s) and three more, each run's
/// wall time printed, 25.78, 25.92 and 27.22 s, the machine otherwise
/// quiet. Of a run: the twins' writes 4.0 to 4.4 s, the unpaced run 3.2
/// to 3.6 s, the fourth leg, which goes on to its answer, 3.5 s, the
/// third leg's control at `LAG_GAP` 3.5 s, and the fourth's and fifth's
/// legs and controls, which decode half the twin before play, 2 s each.
/// M3 plan 19.6's exposure row gives the unit 1.0 s in all; the overrun
/// is in the unit's report. It is printed against, never enforced.
const BUDGET_S: f64 = 32.7;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget. The binary holds one
/// test, so the last line printed is the binary's time.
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

/// The gap between the test's passes that say the viewer plays, well
/// under `AT_MOST`.
const PLAYING_GAP: Duration = Duration::from_millis(10);

/// The control's gap between such passes, past `AT_MOST`:
/// tests/estimate_pace.rs's `LAG_GAP`.
const LAG_GAP: Duration = Duration::from_millis(150);

/// The gap between the passes that say the viewer is paused.
const PAUSED_GAP: Duration = Duration::from_millis(2);

/// The playing passes the worker is watched over, after the two that
/// hold it.
const HELD_PASSES: usize = 20;

/// The longest a run may take to reach where play starts, or to end once
/// told to.
const WAIT: Duration = Duration::from_secs(60);

/// The planted gain, block 1's over block 0's, by channel (as
/// tests/analysis.rs's).
const G: [f64; 3] = [
    1.05 * std::f64::consts::SQRT_2,
    std::f64::consts::SQRT_2,
    std::f64::consts::SQRT_2,
];

/// The name of a run's folder, before the id of its process.
const RUN: &str = "export-analysis-pace-";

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

/// A twin written to disk, its source made as synth's
/// `stitch_fixture_with` makes one (`camera_source` on the master's
/// probe) and its fingerprint the master's length and head hash.
struct Twin {
    master: PathBuf,
    source: DualFisheye,
    fingerprint: Fingerprint,
}

impl Twin {
    fn write(side: u32, frames: u32, rate: FrameRate, dir: &str) -> Twin {
        let began = Instant::now();
        let dir = files_dir().join(dir);
        std::fs::remove_dir_all(&dir).ok();
        let files = write_insv(&gained_spec(side, frames, rate, G), &dir).unwrap();
        let master = files.master;
        let report = probe(&master).unwrap();
        let source = camera_source(spherecut_media::Source::path(&master), &report)
            .unwrap()
            .expect("a calibration a stitch reads");
        let fingerprint = Fingerprint {
            bytes: std::fs::metadata(&master).unwrap().len(),
            head: head_hash(&master).unwrap(),
        };
        eprintln!(
            "gained_spec({side}, {frames}, {rate:?}): the master {} bytes, written in {:.3} s",
            fingerprint.bytes,
            began.elapsed().as_secs_f64()
        );
        Twin {
            master,
            source,
            fingerprint,
        }
    }
}

/// The 2 × 384² twin of 300 frames at 29.97: Rule A, 43 targets.
fn twin_a() -> &'static Twin {
    static T: OnceLock<Twin> = OnceLock::new();
    T.get_or_init(|| Twin::write(384, 300, FrameRate::FPS_29_97, "a"))
}

/// The 2 × 384² twin of 240 frames at 59.94: Rule B, 16 targets.
fn twin_b() -> &'static Twin {
    static T: OnceLock<Twin> = OnceLock::new();
    T.get_or_init(|| Twin::write(384, 240, FrameRate::FPS_59_94, "b"))
}

/// Doctor's decode checks of this machine, run once a binary, as the
/// window hands its jobs theirs, so that no run checks the machine
/// between where play starts and its opens.
fn checks() -> Arc<[Check]> {
    static C: OnceLock<Arc<[Check]>> = OnceLock::new();
    C.get_or_init(|| doctor::decode_checks(&hw::render_node(None, None).path).into())
        .clone()
}

/// A request to analyse `twin`'s master, with the test's defaults: the
/// 4 Hz instants, the master, strips on the CPU and `Decoder::Auto`.
fn request<'a>(
    twin: &'a Twin,
    pace: Option<&'a Pace>,
    at: Option<&'a (dyn Fn(Point) + Sync)>,
    fault: AnalysisFault,
) -> Request<'a> {
    Request {
        path: &twin.master,
        fingerprint: twin.fingerprint.clone(),
        source: &twin.source,
        frames: Frames::FourHz,
        prefer_lrv: false,
        strips_on: StripsOn::Cpu,
        decoder: Decoder::Auto,
        decode_checks: Some(checks()),
        pace,
        cancel: Arc::new(AtomicBool::new(false)),
        progress: Arc::new(Progress::default()),
        at,
        fault,
    }
}

/// [`twin_a`]'s unpaced run (no pace, no hook), made once a binary
/// before any leg: its answer and the frames it decoded.
fn unpaced() -> &'static (Outcome, u64) {
    static U: OnceLock<(Outcome, u64)> = OnceLock::new();
    U.get_or_init(|| {
        let r = request(twin_a(), None, None, AnalysisFault::default());
        let progress = Arc::clone(&r.progress);
        let began = Instant::now();
        let out = analysis::analyse(r).unwrap();
        let decoded = progress.frames_decoded.load(Ordering::Relaxed);
        eprintln!(
            "the unpaced run: {:.3} s, {decoded} frames decoded, {:?}",
            began.elapsed().as_secs_f64(),
            out
        );
        (out, decoded)
    })
}

/// Where play starts.
#[derive(Debug, Clone, Copy)]
enum Play {
    /// At this point, the worker held there by the hook until the test's
    /// first playing pass.
    At(Point),
    /// Once the frames decoded pass this many.
    Frames(u64),
    /// Once the samples measured pass this many.
    Samples(u64),
}

/// How a run ends once its passes are watched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// Its cancel flag set; it answers `Cancelled`.
    Cancel,
    /// Paused passes until it answers.
    Answer,
    /// At the second playing pass its cancel flag set (`true`) or not,
    /// then two passes, which the run should end within; then the flag
    /// set in any case.
    CancelThere(bool),
}

/// One run of the analysis under the test's passes.
#[derive(Debug, Clone, Copy)]
struct Leg {
    twin: fn() -> &'static Twin,
    play: Play,
    /// The gap between the passes after play starts.
    gap: Duration,
    /// Whether those passes say the viewer plays.
    playing: bool,
    fault: AnalysisFault,
    end: End,
}

impl Leg {
    fn at(twin: fn() -> &'static Twin, point: Point) -> Leg {
        Leg {
            twin,
            play: Play::At(point),
            gap: PLAYING_GAP,
            playing: true,
            fault: AnalysisFault::default(),
            end: End::Cancel,
        }
    }

    fn from(twin: fn() -> &'static Twin, play: Play) -> Leg {
        Leg {
            play,
            ..Leg::at(twin, Point::Probed)
        }
    }
}

/// What a run saw.
#[derive(Debug)]
struct Run {
    /// The frames decoded where the hook held the worker.
    n_at: Option<u64>,
    /// The frames decoded at the second pass after play started.
    n: u64,
    /// The frames decoded at each pass watched after it.
    held: Vec<u64>,
    /// The largest gap between two passes after play started.
    largest: Duration,
    /// The samples measured and to measure at the second pass.
    samples: (u64, u64),
    /// Under [`End::CancelThere`], the pass after which the worker had
    /// ended.
    ended_after: Option<usize>,
    /// The frames decoded once it ended.
    decoded: u64,
    /// Lens 0's frames handed out, with the frames decoded at each.
    lens_0: Vec<(u64, u64)>,
    got: Result<Outcome, AnalysisError>,
    /// The run's wall time, from its start to its answer.
    took: Duration,
}

/// Sets the flag as it drops, so that a test that fails mid-run lets its
/// worker end.
struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// `leg` run on a scoped thread, the test making the UI's passes: paused
/// ones [`PAUSED_GAP`] apart until play starts, then `leg.gap` apart.
fn run(leg: Leg) -> Run {
    let twin = (leg.twin)();
    let pace = Pace::default();
    let (reached_tx, reached) = mpsc::channel::<u64>();
    let (go, go_rx) = mpsc::channel::<()>();
    let hold = Mutex::new((Some(reached_tx), go_rx));
    let lens_0 = Mutex::new(Vec::new());
    let progress = Arc::new(Progress::default());
    let decoded = {
        let p = Arc::clone(&progress);
        move || p.frames_decoded.load(Ordering::Relaxed)
    };
    let hook = |p: Point| {
        if let Point::Decoded { lens: 0, frame } = p {
            lens_0.lock().unwrap().push((frame, decoded()));
        }
        if let Play::At(at) = leg.play
            && p == at
        {
            let mut h = hold.lock().unwrap();
            if let Some(tx) = h.0.take() {
                tx.send(decoded()).ok();
                // Until the test's first playing pass, or the test's end.
                h.1.recv().ok();
            }
        }
    };
    let mut r = request(twin, Some(&pace), Some(&hook), leg.fault);
    r.progress = Arc::clone(&progress);
    let cancel = Arc::clone(&r.cancel);
    let pass = |playing: bool| pace.pass(false, false, playing);
    let samples = || {
        (
            progress.samples_done.load(Ordering::Relaxed),
            progress.samples_total.load(Ordering::Relaxed),
        )
    };
    std::thread::scope(|s| {
        let _cancel = CancelOnDrop(Arc::clone(&cancel));
        let worker = s.spawn(move || analysis::analyse(r));
        let began = Instant::now();
        let n_at = loop {
            assert!(
                !worker.is_finished(),
                "the run ended before play started, at {} frames",
                decoded()
            );
            assert!(began.elapsed() < WAIT, "play never started in {WAIT:?}");
            match leg.play {
                Play::At(_) => {
                    if let Ok(n) = reached.try_recv() {
                        break Some(n);
                    }
                }
                Play::Frames(f) if decoded() > f => break None,
                Play::Samples(x) if samples().0 > x => break None,
                Play::Frames(_) | Play::Samples(_) => {}
            }
            pass(false);
            std::thread::sleep(PAUSED_GAP);
        };
        // The first playing pass, then the hook lets the worker go.
        pass(leg.playing);
        let mut last = Instant::now();
        go.send(()).ok();
        let mut largest = Duration::ZERO;
        let mut next = |largest: &mut Duration| {
            std::thread::sleep(leg.gap);
            pass(leg.playing);
            let now = Instant::now();
            *largest = (*largest).max(now - last);
            last = now;
        };
        next(&mut largest);
        let n = decoded();
        let at_second = samples();
        let mut held = Vec::new();
        let mut ended_after = None;
        match leg.end {
            End::CancelThere(set) => {
                cancel.store(set, Ordering::Relaxed);
                for i in 1..=2 {
                    next(&mut largest);
                    held.push(decoded());
                    if worker.is_finished() {
                        ended_after = Some(i);
                        break;
                    }
                }
            }
            End::Cancel | End::Answer => {
                for _ in 0..HELD_PASSES {
                    next(&mut largest);
                    held.push(decoded());
                }
            }
        }
        let ending = Instant::now();
        if leg.end != End::Answer {
            cancel.store(true, Ordering::Relaxed);
        }
        while !worker.is_finished() {
            assert!(ending.elapsed() < WAIT, "the run didn't end in {WAIT:?}");
            pass(leg.end != End::Answer && leg.playing);
            std::thread::sleep(PAUSED_GAP);
        }
        Run {
            n_at,
            n,
            held,
            largest,
            samples: at_second,
            ended_after,
            decoded: decoded(),
            lens_0: std::mem::take(&mut *lens_0.lock().unwrap()),
            got: worker.join().unwrap(),
            took: began.elapsed(),
        }
    })
}

impl Run {
    fn print(&self, what: &str) {
        eprintln!(
            "{what}: n_at {:?}, n {}, after the passes {:?}, the largest gap {:.1} ms, \
             samples {:?} at the second pass, {} decoded at the end, {}, in {:.3} s",
            self.n_at,
            self.n,
            self.held.last(),
            self.largest.as_secs_f64() * 1e3,
            self.samples,
            self.decoded,
            match &self.got {
                Ok(_) => "answered".to_owned(),
                Err(e) => format!("{e:?}"),
            },
            self.took.as_secs_f64()
        );
    }

    /// Every pass after play started came within `AT_MOST` of the one
    /// before: a precondition.
    fn under(&self) -> Result<(), String> {
        if self.largest < AT_MOST {
            Ok(())
        } else {
            Err(format!(
                "a broken precondition: passes {:?} apart, past AT_MOST",
                self.largest
            ))
        }
    }

    /// The worker still had samples to measure at the second playing
    /// pass: a precondition.
    fn mid_decode(&self) -> Result<(), String> {
        let (done, total) = self.samples;
        if done < total {
            Ok(())
        } else {
            Err(format!(
                "a broken precondition: {done} samples of {total} done at the second pass"
            ))
        }
    }

    /// A hooked leg's check: no frame decoded from the hook to the last
    /// pass watched.
    fn held_at_the_hook(&self) -> Result<(), String> {
        let n_at = self.n_at.ok_or("no hook held the worker")?;
        if self.n == n_at && self.held.iter().all(|&d| d == self.n) {
            Ok(())
        } else {
            Err(format!(
                "frames decoded while playing: {n_at} at the hook, {} at the second pass, then {:?}",
                self.n, self.held
            ))
        }
    }

    /// A leg's check with no hook: at most `more` frames decoded past the
    /// second pass at any pass watched.
    fn held_within(&self, more: u64) -> Result<(), String> {
        match self.held.iter().find(|&&d| d > self.n + more) {
            None => Ok(()),
            Some(d) => Err(format!(
                "{d} frames decoded while playing, past {} + {more}: {:?}",
                self.n, self.held
            )),
        }
    }

    /// The run's answer is `Cancelled`.
    fn cancelled(&self) -> Result<(), String> {
        match &self.got {
            Err(AnalysisError::Cancelled) => Ok(()),
            other => Err(format!("not cancelled: {other:?}")),
        }
    }

    /// [`End::CancelThere`]'s check: the run ended `Cancelled` within two
    /// passes of its flag, decoding nothing past the hook.
    fn cancelled_there(&self) -> Result<(), String> {
        let n_at = self.n_at.ok_or("no hook held the worker")?;
        if self.ended_after.is_none() {
            return Err(format!(
                "still running two passes on, {:?} frames decoded",
                self.held
            ));
        }
        self.cancelled()?;
        if self.decoded == n_at {
            Ok(())
        } else {
            Err(format!(
                "{} frames decoded at the end, {n_at} at the hook",
                self.decoded
            ))
        }
    }
}

/// The run's preconditions, then `check`; a hooked leg's run is
/// cancelled after.
fn holds(run: &Run, what: &str, check: Result<(), String>) {
    run.print(what);
    run.under().unwrap();
    run.mid_decode().unwrap();
    check.unwrap();
}

/// A control: `run`'s check must fail; what moved is printed.
fn moved(run: &Run, what: &str, check: Result<(), String>) {
    run.print(what);
    let why = must_fail(what, check);
    eprintln!("{what}: {why}");
}

/// The exposure match's analysis stands aside once play starts while it
/// decodes (M3 plan 16's "a stand-aside before each frame, each open and
/// each probe"; D72), its pace driven by the test with no window, in
/// eight legs, each with a pace, a cancel flag and counts of its own.
/// Each leg plays from where it says: a leg that names a [`Point`] holds
/// the worker there through its hook until the test's first playing
/// pass, so that play starts there and nowhere else; from the second
/// playing pass (`n`, the frames decoded then), over 20 more, a hooked
/// leg decodes nothing past the hook (`n_at`), a leg with no hook at
/// most one frame more under Rule A (the one in hand at a pass) and 15
/// under Rule B (one target's catch-up on one lens, D72's departure). Its
/// preconditions: every playing pass within `AT_MOST` of the one before,
/// and the worker not done at the second playing pass. Every leg but the
/// fourth is cancelled after and answers `Cancelled`. A timing test: a
/// pass held to `AT_MOST` or past it, as a loaded machine can hold one,
/// breaks the first precondition (a leg's largest playing gap, the
/// [`LAG_GAP`] control's aside, was 10.1 to 22.8 ms in eight runs, each
/// printed leg by leg), so a failure with another build beside it is run
/// again alone before it counts.
///
/// 1. At the probe ([`Point::Probed`]): the stand-aside before lens 0's
///    open. Control: none there
///    (`AnalysisFault::no_aside_before_open: Some(0)`).
/// 2. At lens 0's open ([`Point::Opened`] 0): the stand-aside before lens
///    1's open, which D56's note found held by no test for the estimate.
///    Control: none there (`Some(1)`).
/// 3. At lens 0's frame 15 on the first twin, the frame after target 2
///    and six short of target 3: the stand-aside before each frame.
///    Controls: passes [`LAG_GAP`] apart, past `AT_MOST`; and a
///    stand-aside before each target alone (`aside_per_target`), under
///    which lens 0 decodes on to 21 and lens 1 from 15 to 21.
/// 4. At lens 1's frame 155, past target 22 of 43 with lens 0 at 161:
///    the stand-aside on track 1 past half the targets; then paused, the
///    run answers as the unpaced run did. Control: `aside_per_target`.
/// 5. No hook, play from half the unpaced run's frames (T11's form), one
///    frame allowed. Control: the same passes saying paused.
/// 6. Rule B, at lens 0's frame 120, target 8 of 16: the stand-aside
///    before lens 1's catch-up. Control: `aside_per_target`, under which
///    lens 1 catches up from 105 to 120.
/// 7. Rule B, no hook, play from half the samples, 15 frames allowed, the
///    frames decoded at each target printed. Control: paused passes.
/// 8. Cancel while standing aside after lens 0's open: the run answers
///    `Cancelled` within two passes, decoding nothing more. Control: the
///    flag left unset, the run still going two passes on.
#[test]
fn analysis_stands_aside_once_play_starts_mid_decode() {
    let _t = timed("analysis_stands_aside_once_play_starts_mid_decode");
    let (answer, unpaced_decoded) = unpaced();
    let gap = |gap| Leg {
        gap,
        ..Leg::at(twin_a, Point::Decoded { lens: 0, frame: 15 })
    };
    let faulted = |leg: Leg, fault: AnalysisFault| Leg { fault, ..leg };
    let per_target = AnalysisFault {
        aside_per_target: true,
        ..AnalysisFault::default()
    };
    let no_aside = |k| AnalysisFault {
        no_aside_before_open: Some(k),
        ..AnalysisFault::default()
    };

    // 1. At the probe.
    let leg = Leg::at(twin_a, Point::Probed);
    let r = run(leg);
    holds(&r, "1, at the probe", r.held_at_the_hook());
    r.cancelled().unwrap();
    let c = run(faulted(leg, no_aside(0)));
    moved(
        &c,
        "1's control, lens 0 opened while playing",
        c.held_at_the_hook(),
    );

    // 2. At lens 0's open.
    let leg = Leg::at(twin_a, Point::Opened(0));
    let r = run(leg);
    holds(&r, "2, at lens 0's open", r.held_at_the_hook());
    r.cancelled().unwrap();
    let c = run(faulted(leg, no_aside(1)));
    moved(
        &c,
        "2's control, lens 1 opened while playing",
        c.held_at_the_hook(),
    );

    // 3. Inside a target's frames.
    let leg = gap(PLAYING_GAP);
    let r = run(leg);
    holds(&r, "3, at lens 0's frame 15", r.held_at_the_hook());
    r.cancelled().unwrap();
    let c = run(gap(LAG_GAP));
    moved(&c, "3's control, passes 150 ms apart", c.held_at_the_hook());
    let c = run(faulted(leg, per_target));
    moved(
        &c,
        "3's control, a stand-aside a target",
        c.held_at_the_hook(),
    );

    // 4. Past half the targets, on track 1, then on to the answer.
    let leg = Leg {
        end: End::Answer,
        ..Leg::at(
            twin_a,
            Point::Decoded {
                lens: 1,
                frame: 155,
            },
        )
    };
    let r = run(leg);
    holds(&r, "4, at lens 1's frame 155", r.held_at_the_hook());
    assert_eq!(r.got.as_ref().unwrap(), answer, "the paced run's answer");
    let c = run(Leg {
        end: End::Cancel,
        ..faulted(leg, per_target)
    });
    moved(
        &c,
        "4's control, a stand-aside a target",
        c.held_at_the_hook(),
    );

    // 5. No hook, under Rule A.
    let leg = Leg::from(twin_a, Play::Frames(unpaced_decoded / 2));
    let r = run(leg);
    holds(&r, "5, no hook", r.held_within(1));
    r.cancelled().unwrap();
    let c = run(Leg {
        playing: false,
        ..leg
    });
    moved(&c, "5's control, passes saying paused", c.held_within(1));

    // 6. Rule B, before lens 1's catch-up.
    let leg = Leg::at(
        twin_b,
        Point::Decoded {
            lens: 0,
            frame: 120,
        },
    );
    let r = run(leg);
    holds(&r, "6, Rule B at lens 0's frame 120", r.held_at_the_hook());
    r.cancelled().unwrap();
    let c = run(faulted(leg, per_target));
    moved(
        &c,
        "6's control, a stand-aside a target",
        c.held_at_the_hook(),
    );

    // 7. Rule B, no hook.
    let leg = Leg::from(twin_b, Play::Samples(8));
    let r = run(leg);
    eprintln!(
        "7: lens 0's targets and the frames decoded at each: {:?}",
        r.lens_0
    );
    holds(&r, "7, Rule B, no hook", r.held_within(15));
    r.cancelled().unwrap();
    let c = run(Leg {
        playing: false,
        ..leg
    });
    moved(&c, "7's control, passes saying paused", c.held_within(15));

    // 8. Cancel while standing aside.
    let leg = Leg {
        end: End::CancelThere(true),
        ..Leg::at(twin_a, Point::Opened(0))
    };
    let r = run(leg);
    holds(&r, "8, cancelled after lens 0's open", r.cancelled_there());
    let c = run(Leg {
        end: End::CancelThere(false),
        ..leg
    });
    moved(&c, "8's control, the flag left unset", c.cancelled_there());
}
