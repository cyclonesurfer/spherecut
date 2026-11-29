//! The open flow's camera half and the window's `set_source` edits,
//! with no window (M3 plan 11.4, 11.5, 13.2, 13.5 and 18.2): what the
//! making job answers for each kind of camera file, the media it makes,
//! each edit undone to the very source, the table's geometry edit, and
//! when the project's rig is rebuilt.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::sync::OnceLock;
use std::time::Instant;

/// The binary's budget, in seconds, beside M3 plan 19.6's "app kittests
/// ≤ 10 s" row rather than in it, since this binary opens no window:
/// unmeasured. It is printed against, never enforced.
const BUDGET_S: f64 = 2.0;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget. The tests run side
/// by side, so none of them can time the rest: the last line printed is
/// the binary's time.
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

#[test]
#[ignore = "M3.10 unit (a)"]
fn make_answers_each_camera_file_as_what_it_is() {
    let _t = timed("make_answers_each_camera_file_as_what_it_is");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn the_made_media_holds_the_cameras_schema_3_source() {
    let _t = timed("the_made_media_holds_the_cameras_schema_3_source");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn each_source_builder_is_one_edit_that_undoes_to_the_very_source() {
    let _t = timed("each_source_builder_is_one_edit_that_undoes_to_the_very_source");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn the_tables_geometry_edit_exists_only_when_the_table_supersedes() {
    let _t = timed("the_tables_geometry_edit_exists_only_when_the_table_supersedes");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn the_rig_is_rebuilt_when_its_source_changes_and_only_then() {
    let _t = timed("the_rig_is_rebuilt_when_its_source_changes_and_only_then");
    todo!()
}
