//! `rig-fit`'s library half (`spherecut_cli::fit`; M3 plan 8.9): its
//! arguments, the frames it decodes, the candidates it builds through
//! `spherecut-camera`, and what it writes. The tests run it in process,
//! through `fit::run`; the binary itself is behind the `fit` feature.
//!
//! Budget (M3 plan 4.1 rule 5): 3 s for the suite, which each test
//! prints its time against. 19.6 has no row for it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::OnceLock;
use std::time::Instant;

/// The suite's budget, in seconds.
const BUDGET_S: f64 = 3.0;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the suite has run, against the suite's budget. The tests run
/// side by side, so the last line printed is the suite's time.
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

/// The arguments parse as 8.9 gives them, `--frames` as a range or a
/// list, `--wall` and `--clutter` as a clip's stated depths, and what
/// doesn't make a run is refused, `--clutter` without `--wall` among
/// it.
#[test]
#[ignore = "M3.6 unit (c)"]
fn rig_fit_parses_its_arguments() {
    let _time = timed("rig_fit_parses_its_arguments");
    todo!()
}

/// `fit::decode` gives the frames named, both tracks of each and the
/// next frame of the track asked for, and `fit::turns` reads each
/// frame's turn holding one pair at a time.
#[test]
#[ignore = "M3.6 unit (c)"]
fn rig_fit_decodes_the_frames_it_names() {
    let _time = timed("rig_fit_decodes_the_frames_it_names");
    todo!()
}

/// `fit::input` takes the calibration and the table's entry from the
/// file through `spherecut-camera`, and the candidates from the whole
/// space or from `--given`.
#[test]
#[ignore = "M3.6 unit (c)"]
fn rig_fit_builds_candidates_through_camera() {
    let _time = timed("rig_fit_builds_candidates_through_camera");
    todo!()
}

/// A run writes its report as JSON that reads back, prints what 8.9
/// lists, and `--known-row` prints the table's row with the entry's
/// geometry.
#[test]
#[ignore = "M3.6 unit (c)"]
fn rig_fit_writes_its_report_and_the_known_row() {
    let _time = timed("rig_fit_writes_its_report_and_the_known_row");
    todo!()
}
