//! The window never waits on a slow cap patch (M3 plan 18.3's "loaded as
//! a job", under 13.5's rule that file reads in app code run only in
//! jobs, so that `may_block` guards them): the whole app over a media
//! whose patch's read is held, the harness thread marked so that any wait
//! through `may_block` panics, and each step within 250 ms, as in
//! tests/never_blocks.rs. Then, once the cap has landed, the window's
//! export of the capped project, every step within the same bound, its
//! patch read on the export's own thread.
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
use spherecut_core::project::{
    AnyValue, Aspect, AudioChoice, Cap, CapMode, Caps, Codec, Edit, EncoderChoice, ExportSettings,
    Fingerprint, INITIAL_VIEW, Orient, Output, Project, Quality, file,
};
use spherecut_core::video::VideoPlanes;
use spherecut_core::{FrameRate, StopToken, Time};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, NextFrame, VideoRequest};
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
/// binary alone (real 5.70, 5.61 and 5.83 s; user 9.9 to 10.4 s, on
/// lavapipe, 4 cores, at the end of M3.20, with the export phase),
/// plus 20 %, rounded up, as tests/never_blocks_profile.rs's is set. It
/// opens two windows, the control's and the test's, and exports twice
/// from the test's. It is printed against, never enforced. (Before the
/// export phase: real 4.22, 4.21 and 4.82 s, 5.8 s.)
const BUDGET_S: f64 = 7.0;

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

/// The open project's sequence set to a 1080 × 1080 flat output, in
/// libx264 at High through the software encoder with no audio, and its
/// view's first key turned straight down, so that the nadir's cap is the
/// middle of every frame: three undo steps (tests/exposure.rs's
/// `set_cell`, copied, with a square output and a look).
fn set_down(h: &mut Harness<'_, SpherecutApp>) {
    common::set_output(
        h,
        Output::Flat {
            aspect: Aspect::Square,
            short_side: 1080,
        },
    );
    let s = &mut h.state_mut().state;
    let doc = s.reframe.doc.as_ref().unwrap();
    let sequence = doc.project.the_sequence().id;
    let first = doc.clip().view.orientation.keys.first().expect("a key");
    let Orient::View(o) = first.value else {
        panic!("the first key is an aim");
    };
    let key = first.id;
    let down = spherecut_app::doc::with_angle(o, 1, -90.0).unwrap();
    let export = ExportSettings {
        codec: Codec::H264,
        quality: Quality::High,
        encoder: EncoderChoice::Software,
        audio: AudioChoice::None,
        motion_blur: false,
    };
    assert!(s.edit("Export", &[Edit::SetExport { sequence, export }]));
    assert!(s.edit(
        "Down",
        &[Edit::SetKey {
            key,
            at: None,
            value: Some(AnyValue::Orientation(Orient::View(down))),
            ease: None,
            spin: None,
        }]
    ));
    h.step();
}

/// Export the open clip's first 3 frames to `name` in the test's folder
/// through `export_span`, each step through `clock` within [`STEP`],
/// until the export has ended with its report, within 20 s: its path
/// (tests/never_blocks.rs's `export_to_its_end`, copied, with no fault).
fn export_to_its_end(h: &mut Harness<'_, SpherecutApp>, clock: &mut Clock, name: &str) -> PathBuf {
    let out = common::tmp().join(name);
    let span = (Time::ZERO, FrameRate::FPS_30.frame_to_time(3).unwrap());
    let s = &mut h.state_mut().state;
    s.export.last = None;
    s.export_span(out.clone(), Some(span), true);
    assert!(s.export.running(), "the export didn't start");
    let began = Instant::now();
    loop {
        clock.step(h, name);
        let e = &h.state().state.export;
        if !e.running() {
            assert!(
                matches!(e.last, Some(Ok(_))),
                "{name}: the export ended with {:?}",
                e.last
            );
            return out;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{name}: the export hadn't ended within 20 s"
        );
    }
}

/// Each frame's luma rows of the 8-bit file at `path`, decoded in
/// software off the marked thread: (width, height, samples) a frame.
fn file_luma(path: &Path) -> Vec<(usize, usize, Vec<u8>)> {
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut d = FfmpegBackend::new()
                .open_video(path, &VideoRequest::default())
                .unwrap();
            let stop = StopToken::never();
            let mut out = Vec::new();
            while let NextFrame::Frame(f) = d.next_frame(&stop).unwrap() {
                let p = f.plane(0).unwrap();
                let (w, ht) = (p.width as usize, p.height as usize);
                let mut rows = Vec::with_capacity(w * ht);
                for y in 0..ht {
                    rows.extend_from_slice(&p.bytes[y * p.stride..][..w]);
                }
                out.push((w, ht, rows));
            }
            out
        })
        .join()
        .unwrap()
    })
}

/// The mean absolute luma difference of two frames over the pixels
/// whose distance from the frame's middle, in pixels, is in `within`.
fn mean_diff(
    a: &(usize, usize, Vec<u8>),
    b: &(usize, usize, Vec<u8>),
    within: std::ops::Range<f64>,
) -> f64 {
    let (w, ht) = (a.0, a.1);
    let (mut sum, mut n) = (0u64, 0u64);
    for y in 0..ht {
        for x in 0..w {
            let r = (x as f64 + 0.5 - w as f64 / 2.0).hypot(y as f64 + 0.5 - ht as f64 / 2.0);
            if within.contains(&r) {
                let i = y * w + x;
                sum += u64::from(a.2[i].abs_diff(b.2[i]));
                n += 1;
            }
        }
    }
    sum as f64 / n as f64
}

/// The app never waits on a slow cap patch (M3 plan 13.5 and 18.3): a
/// project of the grid clip with a nadir patch opened, every caps job
/// held at a hold of the test's while it is shut. Shut: steps until a
/// job waits, then 30 steps, the picture drawn with no caps (the key's
/// `caps_rev` 0), no CapPatch notice and `caps::pending` true. Released:
/// the cap lands. Every step within [`STEP`], none panicking through
/// `may_block`.
///
/// Then the window's export (M3.20, D76): once the cap has landed, the
/// sequence set to a 3840 × 1920 equirect, the capped project's first 3
/// frames exported through `export_span` on the still-marked thread,
/// every step within [`STEP`] and none panicking through `may_block`
/// until the export ends with its report, the patch read on the export's
/// own thread by `pipeline::run`; then the caps taken off by an edit and
/// the same exported again. Decoded off the marked thread, each frame's
/// bottom 20° of rows (the nadir's cap) differ between the two files and
/// its rows clear of both poles don't.
///
/// Controls, first, in a window of its own: with
/// `Controls::caps_on_the_ui_thread` set and the caps then changed, the
/// new caps job's read runs in a step on the marked thread, which panics
/// through `may_block`'s "opening a file"; and on the marked thread a
/// `load_patch` of the patch the export reads panics so too, so the mark
/// is live for that read.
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

    let nadir = {
        let p = file::load(&project).unwrap();
        let caps = p.media()[0].caps.clone();
        let Some(CapMode::Patch { path, fingerprint }) = caps.nadir.map(|c| c.mode) else {
            panic!("no nadir patch")
        };
        (path, fingerprint)
    };

    mark_ui_thread_with(OnBlock::Panic);
    assert!(std::panic::catch_unwind(|| spherecut_core::may_block("a test's wait")).is_err());
    // Control: the patch's read on the marked thread panics.
    let read = std::panic::catch_unwind(|| spherecut_render::caps::load_patch(&nadir.0, &nadir.1));
    let words = match &read {
        Err(e) => e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default(),
        Ok(_) => String::new(),
    };
    must_fail(
        "the patch read on the marked thread: it returned",
        read.is_ok(),
    );
    assert!(words.contains("opening a file"), "{words}");

    // Control: the job's work on the UI thread. The window opens with its
    // first job held at a hold of its own (the harness steps as it is
    // built); the caps then changed, the zenith given the PNG too (a
    // change of numbers would leave the first job to it), a new job's
    // read runs in the step.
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
        caps.zenith = caps.nadir.clone();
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

    // The window's export of the capped project, then of it uncapped.
    let exporting = Instant::now();
    set_down(&mut h);
    let capped = export_to_its_end(&mut h, &mut clock, "slow-caps-capped.mp4");
    clock.print("the capped export");
    let off = {
        let s = &h.state().state;
        Edit::SetCaps {
            media: s.reframe.doc.as_ref().unwrap().media().unwrap().id,
            caps: Caps::default(),
        }
    };
    assert!(h.state_mut().state.edit("Caps", &[off]));
    clock.step(&mut h, "the caps off");
    let plain = export_to_its_end(&mut h, &mut clock, "slow-caps-plain.mp4");
    clock.print("the uncapped export");
    eprintln!(
        "two 3-frame exports at 1080x1080: {:.3} s",
        exporting.elapsed().as_secs_f64()
    );
    let (capped, plain) = (file_luma(&capped), file_luma(&plain));
    assert_eq!(capped.len(), 3, "the capped file's frames");
    assert_eq!(plain.len(), 3, "the uncapped file's frames");
    // The cap's 20° lies within about 165 pixels of the middle at the
    // output's 100° across; the glyph within about 100.
    for (n, (a, b)) in capped.iter().zip(&plain).enumerate() {
        assert_eq!((a.0, a.1), (1080, 1080), "frame {n}'s size");
        let (at_nadir, outside) = (mean_diff(a, b, 0.0..100.0), mean_diff(a, b, 300.0..1e9));
        eprintln!(
            "frame {n}: mean luma difference {at_nadir:.2} within 100 px of the nadir, \
             {outside:.3} from 300 px out"
        );
        assert!(
            at_nadir > 2.0,
            "frame {n}: the nadir uncapped in the window's export"
        );
        assert!(
            outside < 0.5,
            "frame {n}: the export differs away from the cap"
        );
    }

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}
