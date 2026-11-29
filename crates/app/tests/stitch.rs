//! The window with a camera's pair (M3 plan 13.2 and 13.5): the open
//! flow's answers and their notices, a camera the table doesn't stitch,
//! "Treat as equirect" and "Stitch it", the stitched viewer held to the
//! still renderer (rung 5 of section 4.2, on 11.5's fixture), the
//! overview, Raw lenses, and the lock's notices. One window a test, on
//! lavapipe; rung 5 on the hardware adapter is Tier 2.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::notices::NoticeKind;
use spherecut_app::source::STITCH_IT;
use spherecut_app::{AppState, SpherecutApp};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{DualFisheye, Source};
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioDecode, AudioRequest, FfmpegBackend, MediaBackend, VideoDecode, VideoRequest,
};
use spherecut_media::probe::{ProbeError, ProbeReport, probe};
use spherecut_media::project::camera_source;
use spherecut_playback::{LockStatus, PlayState};
use spherecut_synth::insv::InsvFault;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: with tests/stitch_pane.rs's, M3.10's
/// share of M3 plan 19.6's "app kittests ≤ 10 s" row, on paper and
/// unmeasured. It is printed against, never enforced.
const BUDGET_S: f64 = 5.5;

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

type H = Harness<'static, SpherecutApp>;

/// The longest a file takes to open as what it is.
const WAIT: Duration = Duration::from_secs(20);

/// What a test knows of a camera's file, read on its own thread before
/// that thread is marked as the UI's: its report, `camera_source`'s
/// answer with the file's name taken off its words, and its lenses'
/// sides, by track, from each lens's own decoder.
struct Read {
    report: ProbeReport,
    source: Result<Option<DualFisheye>, String>,
    sides: Option<[u32; 2]>,
}

fn read(path: &Path) -> Read {
    let report = probe(path).unwrap();
    let named = format!("{}: ", path.display());
    let source = camera_source(spherecut_media::Source::path(path), &report)
        .map_err(|why| why.strip_prefix(&named).unwrap().to_owned());
    let side = |t: usize| {
        let request = VideoRequest {
            stream: Some(t),
            ..VideoRequest::default()
        };
        let d = FfmpegBackend::new().open_video(path, &request).unwrap();
        d.info().size.0
    };
    let sides = report
        .camera_file
        .lenses
        .as_ref()
        .map(|l| l.tracks.map(side));
    Read {
        report,
        source,
        sides,
    }
}

/// A window on FfmpegBackend with `path` opened through the app's parts,
/// as the command line opens it, on a thread now marked as the UI's.
fn window(gpu: &spherecut_render::Gpu, path: &Path) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![path.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    (rs, h)
}

/// The harness dropped on the marked thread, as eframe drops the app,
/// and the mark taken off.
fn finish(h: H) {
    drop(h);
    unmark_ui_thread();
}

/// Every notice's text, up or dismissed.
fn texts(s: &AppState) -> Vec<String> {
    s.notices.all().iter().map(|n| n.copy_text()).collect()
}

/// The text of the notice of `kind`, if one is up.
fn notice(s: &AppState, kind: &NoticeKind) -> Option<String> {
    s.notices.get(kind).map(|n| n.copy_text())
}

/// How many notices of `kind` there are.
fn count(s: &AppState, kind: &NoticeKind) -> usize {
    s.notices.all().iter().filter(|n| n.kind == *kind).count()
}

/// Step until `path`'s two lenses are open and nothing is being made,
/// with the notice of `kind` up.
fn until_lenses_with(h: &mut H, path: &Path, kind: NoticeKind) {
    common::step_until(h, WAIT, &format!("both lenses with {kind:?}"), |a| {
        let s = &a.state;
        s.snapshot.path.as_deref() == Some(path)
            && s.snapshot.streams.len() == 2
            && !s.reframe.pending()
            && s.notices.get(&kind).is_some()
    });
}

/// a538778's two promises, kept as text: the Lenses notice's impact and
/// `stream_notices`' line for a source in another projection.
const PROMISES: [&str; 2] = [
    "stitching arrives in M3",
    "it is {p:?}, shown flat in the raw view; stitching arrives in M3",
];

// The checks, each a check a control can hand to `must_fail`.

/// Whether `s` holds an untitled project whose media's source is `want`,
/// its video stream the first lens track.
fn a_project(s: &AppState, want: &DualFisheye) -> Result<(), String> {
    let doc = s.reframe.doc.as_ref().ok_or("no project")?;
    if doc.path.is_some() {
        return Err("the project has a file".into());
    }
    let media = doc.media().ok_or("no media")?;
    if media.source != Source::DualFisheye(Box::new(want.clone())) {
        return Err("the media's source isn't camera_source's".into());
    }
    if media.video.stream != want.tracks[0] {
        return Err(format!(
            "its video is stream {}, not the first lens's",
            media.video.stream
        ));
    }
    Ok(())
}

/// Whether `s` holds no project and makes none.
fn no_project(s: &AppState) -> Result<(), String> {
    match (&s.reframe.doc, s.reframe.pending()) {
        (None, false) => Ok(()),
        (Some(_), _) => Err("a project".into()),
        (None, true) => Err("a project being made".into()),
    }
}

/// Whether `s`'s notice of `kind` carries `words`.
fn carries(s: &AppState, kind: &NoticeKind, words: &str) -> Result<(), String> {
    match notice(s, kind) {
        Some(t) if t.contains(words) => Ok(()),
        Some(t) => Err(format!("{t:?} doesn't carry {words:?}")),
        None => Err(format!("no {kind:?} notice")),
    }
}

/// Whether no text of `texts` promises a later version's stitching.
fn no_promise(texts: &[impl AsRef<str>]) -> Result<(), String> {
    match texts.iter().find(|t| t.as_ref().contains("arrives in M3")) {
        Some(t) => Err(format!("{:?} promises M3", t.as_ref())),
        None => Ok(()),
    }
}

/// A camera's file opens as what it is (M3 plan 13.1, 13.2, 13.5 and
/// 11.5): `insv_small()` stitched, an untitled project made of its pair
/// whose media holds `camera_source`'s source, a rig built at its lenses'
/// sides, its lock formed, and no Lenses notice; a file with no
/// calibration and a file whose calibration `camera_source` refuses, each
/// as its two lenses with no project and none being made, the
/// NoCalibration notice (the refusal's in its words) and the Lenses notice
/// beside it. No notice promises a later version. Controls: the first
/// file's project check on the second file; the second's no-project check
/// and the third's words check on the first; the promise check on
/// a538778's two strings.
#[test]
fn a_camera_file_opens_stitched_or_as_its_lenses_and_says_why() {
    let _t = timed("a_camera_file_opens_stitched_or_as_its_lenses_and_says_why");
    let small = common::insv_small();
    let uncalibrated = common::insv_fault(InsvFault::NoCalibration);
    let refused = common::insv_refused();
    let first = read(small);
    let want = first.source.clone().unwrap().expect("a source");
    let sides = first.sides.unwrap();
    let words = read(&refused).source.unwrap_err();
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, small);

    // Stitched.
    common::until_stitched(&mut h);
    let s = &h.state().state;
    a_project(s, &want).unwrap();
    let doc = s.reframe.doc.as_ref().unwrap();
    let (rig, _) = doc.rig.expect("a rig");
    assert_eq!(rig, want.rig(sides).unwrap());
    assert_eq!(
        s.snapshot.lock.as_ref().map(|l| l.status),
        Some(LockStatus::Locked)
    );
    assert!(s.stitched());
    assert_eq!(notice(s, &NoticeKind::Lenses), None);
    no_promise(&texts(s)).unwrap();
    must_fail("a stitched file's state holds no project", no_project(s));
    must_fail(
        "a stitched file's state carries the refusal's words",
        carries(s, &NoticeKind::NoCalibration, &words),
    );
    must_fail("a538778's words promise nothing", no_promise(&PROMISES));

    // No calibration.
    h.state_mut().state.open(uncalibrated.clone());
    until_lenses_with(&mut h, &uncalibrated, NoticeKind::NoCalibration);
    let s = &h.state().state;
    no_project(s).unwrap();
    assert!(!s.stitched());
    assert_eq!(count(s, &NoticeKind::NoCalibration), 1);
    carries(s, &NoticeKind::Lenses, "2 lenses side by side").unwrap();
    no_promise(&texts(s)).unwrap();
    must_fail(
        "a file with no calibration's state holds the project",
        a_project(s, &want),
    );

    // A calibration camera_source refuses at the default tune.
    h.state_mut().state.open(refused.clone());
    until_lenses_with(&mut h, &refused, NoticeKind::NoCalibration);
    let s = &h.state().state;
    no_project(s).unwrap();
    assert!(!s.stitched());
    assert_eq!(count(s, &NoticeKind::NoCalibration), 1);
    carries(s, &NoticeKind::NoCalibration, &words).unwrap();
    carries(s, &NoticeKind::Lenses, "2 lenses side by side").unwrap();
    no_promise(&texts(s)).unwrap();
    finish(h);
}

/// Whether `s` shows a camera the table doesn't stitch as what it is:
/// one Unstitchable notice in the table's `words`, the Lenses notice, no
/// project, and nothing offered to stitch it.
fn shown_unstitchable(h: &H, words: &str) -> Result<(), String> {
    let s = &h.state().state;
    if s.stitched() {
        return Err("stitched".into());
    }
    no_project(s)?;
    if count(s, &NoticeKind::Unstitchable) != 1 {
        return Err("not one Unstitchable notice".into());
    }
    carries(s, &NoticeKind::Unstitchable, words)?;
    carries(s, &NoticeKind::Lenses, "2 lenses side by side")?;
    if s.notices.get(&NoticeKind::StitchIt).is_some() {
        return Err("a StitchIt notice".into());
    }
    if h.query_by_label(STITCH_IT).is_some() {
        return Err(format!("a button labelled {STITCH_IT:?}"));
    }
    Ok(())
}

/// A camera the built-in table doesn't stitch (M3 plan 5.3) opens as its
/// two lenses, with no project, saying so in the table's own words, as
/// its report has them, beside the Lenses notice, and offers nothing to
/// stitch it. Control: `insv_small()`, opened after in the same window,
/// is stitched, and the same check of it fails.
#[test]
fn an_unstitchable_cameras_file_shows_its_lenses_with_the_tables_words() {
    let _t = timed("an_unstitchable_cameras_file_shows_its_lenses_with_the_tables_words");
    let unstitchable = common::insv_unstitchable();
    let words = read(&unstitchable)
        .report
        .camera_file
        .table_refusal
        .expect("the table refuses it");
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, &unstitchable);
    until_lenses_with(&mut h, &unstitchable, NoticeKind::Unstitchable);
    h.step();
    shown_unstitchable(&h, &words).unwrap();

    // Control.
    h.state_mut().state.open(common::insv_small().to_path_buf());
    common::until_stitched(&mut h);
    must_fail(
        "a stitched camera's file is shown as one the table refuses",
        shown_unstitchable(&h, &words),
    );
    finish(h);
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn treat_as_equirect_is_one_undo_step_and_the_export_stays_refused() {
    let _t = timed("treat_as_equirect_is_one_undo_step_and_the_export_stays_refused");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn stitch_it_is_one_undo_step_and_a_refusal_changes_nothing() {
    let _t = timed("stitch_it_is_one_undo_step_and_a_refusal_changes_nothing");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (a)"]
fn a_superseded_geometry_is_offered_and_only_an_edit_takes_it() {
    let _t = timed("a_superseded_geometry_is_offered_and_only_an_edit_takes_it");
    todo!()
}

/// FFmpeg's backend, whose `open_video` refuses every stream while
/// `refuse` is set and whose probe answers: a file whose streams all
/// fail to open. Media's fault plan fails a frame "as hardware" and falls
/// back to software, which leaves no failed stream, so this is the means.
#[derive(Debug)]
struct Refusing {
    inner: FfmpegBackend,
    refuse: Arc<AtomicBool>,
}

impl MediaBackend for Refusing {
    fn name(&self) -> &'static str {
        "refusing"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        if self.refuse.load(Ordering::Acquire) {
            return Err(MediaError::Open {
                path: path.to_path_buf(),
                reason: "the test's backend refuses every stream".into(),
            });
        }
        self.inner.open_video(path, req)
    }

    fn open_audio(
        &self,
        path: &Path,
        req: &AudioRequest,
    ) -> Result<Box<dyn AudioDecode>, MediaError> {
        self.inner.open_audio(path, req)
    }

    fn track_timing(
        &self,
        path: &Path,
        stream: usize,
    ) -> Result<Option<spherecut_media::mp4::TrackTiming>, MediaError> {
        self.inner.track_timing(path, stream)
    }
}

/// Whether `s` doesn't play, nor holds the export's pace to the UI's.
fn holds_nothing_back(s: &AppState) -> Result<(), String> {
    if s.snapshot.want_play {
        return Err("it wants to play".into());
    }
    if s.export.pace.held() {
        return Err("the export's pace is held to the UI's".into());
    }
    Ok(())
}

/// A file whose streams all failed to open never plays (the M3.7
/// review's F047), so it holds nothing back: Play asked for as a user
/// asks for it, with Space, leaves the player not wanting to play and the
/// export's pace not held to the UI's, and no project is made. Control:
/// the same check on the grid clip with its streams let open, which
/// plays.
#[test]
fn a_file_whose_streams_all_failed_holds_nothing_back() {
    let _t = timed("a_file_whose_streams_all_failed_holds_nothing_back");
    let grid = common::grid_clip();
    let refuse = Arc::new(AtomicBool::new(true));
    let backend = Refusing {
        inner: FfmpegBackend::new(),
        refuse: refuse.clone(),
    };
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(backend));
    parts.open = vec![grid.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let mut h: H = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    common::step_until(&mut h, WAIT, "the file to fail", |a| {
        a.state.snapshot.state == PlayState::Failed && !a.state.info.pending()
    });
    assert_eq!(
        h.state().state.placeholder(),
        Some("This file can't be shown")
    );
    h.key_press(Key::Space);
    for _ in 0..10 {
        h.step();
        common::pace(Duration::from_millis(5));
    }
    let s = &h.state().state;
    holds_nothing_back(s).unwrap();
    no_project(s).unwrap();

    // Control.
    refuse.store(false, Ordering::Release);
    h.state_mut().state.open(grid.to_path_buf());
    common::until_shown(&mut h, &rs);
    h.key_press(Key::Space);
    common::step_until(&mut h, WAIT, "the grid to play", |a| {
        a.state.snapshot.playing
    });
    must_fail(
        "a file that plays holds nothing back",
        holds_nothing_back(&h.state().state),
    );
    finish(h);
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn the_viewers_pair_is_the_still_renderers_within_1_lsb() {
    let _t = timed("the_viewers_pair_is_the_still_renderers_within_1_lsb");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn a_changed_tune_or_gain_redraws_and_raw_lenses_shows_the_circles() {
    let _t = timed("a_changed_tune_or_gain_redraws_and_raw_lenses_shows_the_circles");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn the_overview_draws_the_stitched_equirect_at_160_px_or_more() {
    let _t = timed("the_overview_draws_the_stitched_equirect_at_160_px_or_more");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn each_lock_refusal_says_why_and_shows_the_lenses() {
    let _t = timed("each_lock_refusal_says_why_and_shows_the_lenses");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn a_last_files_lock_events_dont_land_on_the_next_file() {
    let _t = timed("a_last_files_lock_events_dont_land_on_the_next_file");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn a_short_lens_is_said_once() {
    let _t = timed("a_short_lens_is_said_once");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn a_slots_refusal_says_so_and_never_draws_a_pair_apart() {
    let _t = timed("a_slots_refusal_says_so_and_never_draws_a_pair_apart");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (b)"]
fn the_lock_notices_fit_a_960_by_600_window() {
    let _t = timed("the_lock_notices_fit_a_960_by_600_window");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (d)"]
fn the_viewer_matches_the_still_renderer_on_the_stitch_fixture() {
    let _t = timed("the_viewer_matches_the_still_renderer_on_the_stitch_fixture");
    todo!()
}

#[test]
#[ignore = "M3.10 unit (d)"]
fn the_viewer_follows_the_auto_gains_frame_by_frame() {
    let _t = timed("the_viewer_follows_the_auto_gains_frame_by_frame");
    todo!()
}

#[test]
#[ignore = "tier2: rung 5 on the hardware adapter; M3.10 unit (d)"]
fn rung5_on_the_hardware_adapter() {
    todo!()
}
