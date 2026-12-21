//! The window never waits on a slow cap patch (M3 plan 18.3's "loaded as
//! a job", under 13.5's rule that file reads in app code run only in
//! jobs, so that `may_block` guards them): the whole app over a media
//! whose patch's read is held, the harness thread marked so that any wait
//! through `may_block` panics, and each step within 250 ms, as in
//! tests/never_blocks.rs.
//!
//! In a test binary of its own, apart from tests/never_blocks.rs's tests
//! as the other tests/never_blocks_*.rs are, for the cause M3 plan
//! amendment 14 gives (a fourth window test in that binary pushed M3.10's
//! undo step past its 250 ms bound in 8 of 13 quiet runs), at the cost of
//! a binary's start.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use spherecut_app::SpherecutApp;
use spherecut_app::caps::CapsHold;
use spherecut_app::notices::NoticeKind;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{Cap, CapMode, Caps, Edit, Fingerprint, INITIAL_VIEW, Project, file};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest};
use spherecut_media::project::project_media;
use spherecut_render::caps::patch_png;
use spherecut_synth::glyph_rgba;
use spherecut_testkit::control::must_fail;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(20);

/// The binary's budget, in seconds: the largest of three runs of the
/// binary alone (real 4.22, 4.21 and 4.82 s; user 6.0 to 6.2 s, on
/// lavapipe, 4 cores, another unit's tests running beside it), plus 20 %,
/// rounded up, as tests/never_blocks_profile.rs's is set. It opens two
/// windows, the control's and the test's. It is printed against, never
/// enforced.
const BUDGET_S: f64 = 5.8;

/// The test's clock, which prints as it ends how long it took, against
/// [`BUDGET_S`]: the binary's one test, its time is the binary's.
struct Timed(Instant);

impl Drop for Timed {
    fn drop(&mut self) {
        eprintln!(
            "the binary: {:.3} s, of its {BUDGET_S} s budget",
            self.0.elapsed().as_secs_f64()
        );
    }
}

/// Each step timed against [`STEP`], the slowest kept.
struct Clock {
    slowest: Duration,
    steps: usize,
}

impl Clock {
    fn step(&mut self, h: &mut Harness<'_, SpherecutApp>, what: &str) {
        self.steps += 1;
        let stepped = common::timed_step(h);
        let took = stepped.took();
        self.slowest = self.slowest.max(took);
        assert!(took < STEP, "{what}: step {} took {stepped}", self.steps);
        common::pace(FRAME);
    }

    /// Steps until `done` holds of the window, or fail after [`WAIT`]
    /// saying `what`.
    fn until(
        &mut self,
        h: &mut Harness<'_, SpherecutApp>,
        what: &str,
        mut done: impl FnMut(&Harness<'_, SpherecutApp>) -> bool,
    ) {
        let began = Instant::now();
        while !done(h) {
            self.step(h, what);
            assert!(began.elapsed() < WAIT, "{what}: not within {WAIT:?}");
        }
    }

    /// The slowest step since the last print, and how many steps ran,
    /// printed for `phase`; both start again for the next phase.
    fn print(&mut self, phase: &str) {
        eprintln!(
            "{phase}: the slowest of {} steps took {:?}",
            self.steps, self.slowest
        );
        self.slowest = Duration::ZERO;
        self.steps = 0;
    }
}

/// A project of the grid clip whose media has a nadir patch, a 64-texel
/// glyph PNG beside it, written with core's file module before the
/// thread is marked.
fn capped_project() -> PathBuf {
    let grid = common::grid_clip();
    let dir = common::tmp().join("slow-caps");
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("nadir.png");
    let bytes = patch_png(64, 64, &glyph_rgba(64)).unwrap();
    std::fs::write(&png, &bytes).unwrap();
    let fingerprint = Fingerprint {
        bytes: bytes.len() as u64,
        head: file::head_hash(&png).unwrap(),
    };
    let request = VideoRequest {
        stream: Some(0),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(grid, &request)
        .unwrap()
        .info()
        .clone();
    let mut media = project_media(spherecut_media::Source::path(grid), grid, &info).unwrap();
    media.caps = Caps {
        nadir: Some(Box::new(Cap {
            mode: CapMode::Patch {
                path: png,
                fingerprint,
            },
            cap_deg: 20.0,
            edge_deg: 2.0,
            rotation_deg: 0.0,
        })),
        zenith: None,
    };
    let project = Project::untitled(media, INITIAL_VIEW).unwrap();
    let path = dir.join("trip.spherecut");
    file::save(&project, &path).unwrap();
    path
}

/// A window with `project` open, on the marked thread.
fn window(
    gpu: &spherecut_render::Gpu,
    rs: &egui_wgpu::RenderState,
    project: &Path,
    before: impl FnOnce(&mut SpherecutApp),
) -> Harness<'static, SpherecutApp> {
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![project.to_path_buf()];
    let mut app = SpherecutApp::new(parts);
    before(&mut app);
    common::harness(app, rs, [960.0, 600.0], 1.0)
}

/// The caps revision of the viewer's last key.
fn caps_rev(rs: &egui_wgpu::RenderState) -> u64 {
    common::last_drawn(rs).map_or(0, |k| k.caps_rev)
}

/// The app never waits on a slow cap patch (M3 plan 13.5 and 18.3): a
/// project of the grid clip with a nadir patch opened, every caps job
/// held at a hold of the test's while it is shut. Shut: steps until a
/// job waits, then 30 steps, the picture drawn with no caps (the key's
/// `caps_rev` 0), no CapPatch notice and `caps::pending` true. Released:
/// the cap lands. Every step within [`STEP`], none panicking through
/// `may_block`.
///
/// Control, first, in a window of its own: with
/// `Controls::caps_on_the_ui_thread` set and the caps then changed, the
/// new caps job's read runs in a step on the marked thread, which panics
/// through `may_block`'s "opening a file".
#[test]
fn the_app_never_waits_on_a_slow_cap_patch() {
    let _t = Timed(Instant::now());
    let project = capped_project();
    let hold = Arc::new(CapsHold::new());
    assert!(!hold.is_open(), "the hold starts shut");
    let gpu = common::gpu();
    // A render state a window: the control's, then the test's.
    let control_rs = common::render_state(&gpu);
    let rs = common::render_state(&gpu);

    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());

    // Control: the job's work on the UI thread. The window opens with its
    // first job held at a hold of its own (the harness steps as it is
    // built); the caps then changed, a new job's read runs in the step.
    let first = Arc::new(CapsHold::new());
    let mut h = window(&gpu, &control_rs, &project, |app| {
        app.state.controls.caps_hold = Some(first.clone());
    });
    let began = Instant::now();
    while first.waiting() == 0 {
        assert!(began.elapsed() < WAIT, "the control's first job held");
        h.step();
        common::pace(FRAME);
    }
    let turned = {
        let s = &h.state().state;
        let media = s.reframe.doc.as_ref().unwrap().media().unwrap();
        let mut caps = media.caps.clone();
        caps.nadir.as_mut().unwrap().rotation_deg = 45.0;
        Edit::SetCaps {
            media: media.id,
            caps,
        }
    };
    h.state_mut().state.controls.caps_on_the_ui_thread = true;
    assert!(h.state_mut().state.edit("Caps", &[turned]));
    let stepped = std::panic::catch_unwind(AssertUnwindSafe(|| h.step()));
    let words = match &stepped {
        Err(e) => e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default(),
        Ok(()) => String::new(),
    };
    must_fail(
        "the cap's PNG read on the UI thread: it returned",
        stepped.is_ok(),
    );
    assert!(words.contains("opening a file"), "{words}");
    first.release();
    drop(h);

    let mut h = window(&gpu, &rs, &project, |app| {
        app.state.controls.caps_hold = Some(hold.clone());
    });
    let mut clock = Clock {
        slowest: Duration::ZERO,
        steps: 0,
    };
    clock.until(&mut h, "the caps job held", |_| hold.waiting() >= 1);
    clock.until(&mut h, "the picture shown", |h| {
        h.state().state.shown.is_some()
    });
    for _ in 0..30 {
        clock.step(&mut h, "held");
        let s = &h.state().state;
        assert!(s.shown.is_some(), "the picture drawn");
        assert_eq!(caps_rev(&rs), 0, "no cap while held");
        assert!(s.notices.get(&NoticeKind::CapPatch).is_none());
        assert!(spherecut_app::caps::pending(s), "the caps job runs");
    }
    clock.print("held");

    hold.release();
    clock.until(&mut h, "the cap drawn", |h| {
        !spherecut_app::caps::pending(&h.state().state) && caps_rev(&rs) > 0
    });
    for _ in 0..10 {
        clock.step(&mut h, "drawn");
    }
    assert!(h.state().state.notices.get(&NoticeKind::CapPatch).is_none());
    clock.print("released");

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}
