//! The window with a camera's pair (M3 plan 13.2 and 13.5): the open
//! flow's answers and their notices, a camera the table doesn't stitch,
//! "Treat as equirect" and "Stitch it", the stitched viewer held to the
//! still renderer (rung 5 of section 4.2, on 11.5's fixture), the
//! overview, Raw lenses, and the lock's notices. One window a test, on
//! lavapipe; rung 5 on the hardware adapter is Tier 2.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::epaint::ViewportInPixels;
use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_tiles::Tile;
use glam::{DQuat, DVec2, DVec3};
use image::RgbaImage;
use spherecut_app::doc::Doc;
use spherecut_app::inspector::{Editing, Field};
use spherecut_app::notices::{Notice, NoticeKind, Notices, USE_IT};
use spherecut_app::source::{self, STITCH_IT, SWAP_LENSES, TREAT_AS_EQUIRECT, table_geometry_edit};
use spherecut_app::stitch::{SeamView, StitchField};
use spherecut_app::viewer::{self, DrawKey, RawShown, ViewerResources};
use spherecut_app::{AppState, Pane, SpherecutApp, overview};
use spherecut_boundary::sphere_rig;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{
    AnyValue, Aspect, AudioChoice, Codec, DualFisheye, EacLayout, EacPair, Edit, EncoderChoice,
    ExportSettings, Gains, INITIAL_VIEW, Media, Orient, Orientation, Output, Project, Quality,
    Source, file,
};
use spherecut_core::video::VideoPlanes;
use spherecut_core::{Rational, StopToken, Time};
use spherecut_export::ExportError;
use spherecut_export::source::{Refusal, refusal};
use spherecut_export::warning::{self, Warning};
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioDecode, AudioRequest, FfmpegBackend, MediaBackend, NextFrame, SeekMode, SeekOutcome,
    VideoDecode, VideoFrame, VideoRequest, VideoStreamInfo,
};
use spherecut_media::doctor::{self, Severity};
use spherecut_media::probe::{ProbeError, ProbeReport, probe};
use spherecut_media::project::{
    Superseded, camera_source, project_media, superseded_by_table, table_geometry,
};
use spherecut_playback::perf::Stage;
use spherecut_playback::{LockSpec, LockStatus, PlayState, PlayerEvent};
use spherecut_render::readback::Texels;
use spherecut_render::reference::sphere_dir;
use spherecut_render::still::srgb_oetf;
use spherecut_render::{
    AdapterChoice, DebugMode, Depth, Filter, Image, LensFrame, Pixels, PlaneSource, RenderError,
    SlotGeom, SourceFrames, StillOptions, StillRenderer, ViewParams, compare, render_still,
};
use spherecut_sphere::rig::{Binding, Geometry, Rig, Status, Tune};
use spherecut_synth::fake::{GatedBackend, Hold, StreamHold};
use spherecut_synth::insv::{InsvFault, InsvSpec, Records, write_insv};
use spherecut_synth::lens::{Planted, x5_like};
use spherecut_synth::project::{StitchFixture, stitch_fixture};
use spherecut_synth::rung;
use spherecut_testkit::control::must_fail;
use spherecut_testkit::tier2;

/// The binary's budget, in seconds: with tests/stitch_pane.rs's, M3.10's
/// share of M3 plan 19.6's "app kittests ≤ 10 s" row, on paper; as
/// measured the binary runs past it (PROGRESS.md's Known issues). It is
/// printed against, never enforced.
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
    window_on(gpu, path, Arc::new(FfmpegBackend::new()))
}

/// [`window`] with its player on `backend`: the window's export decodes
/// with a backend of its own (`FfmpegBackend::on_node`), whatever the
/// player's is.
fn window_on(
    gpu: &spherecut_render::Gpu,
    path: &Path,
    backend: Arc<dyn MediaBackend>,
) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, backend);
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
/// beside it. A project whose media is a camera's EAC pair (the review's
/// R26), opened as its lenses, has a Lenses notice that says so, not the
/// equirect source's words. No notice promises a later version.
/// Controls: the first file's project check on the second file; the
/// second's no-project check and the third's words check on the first;
/// the EAC pair's words check on an equirect project of the same file;
/// the promise check on a538778's two strings.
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
    let eac = Media {
        source: Source::EacPair(Box::new(EacPair {
            camera: want.camera.clone(),
            tracks: want.tracks,
            layout: EacLayout {
                overlap: 64,
                pre: 1152,
                post: 1024,
                size: [4096, 1344],
            },
        })),
        ..plain_media(small, want.tracks[0])
    };
    let (eac_project, _) = saved("eac-pair", eac);
    let (equirect_project, _) = saved("eac-pair-equirect", plain_media(small, want.tracks[0]));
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
    drawn_once(&h, &NoticeKind::NoCalibration).unwrap();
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
    drawn_once(&h, &NoticeKind::NoCalibration).unwrap();
    carries(s, &NoticeKind::NoCalibration, &words).unwrap();
    carries(s, &NoticeKind::Lenses, "2 lenses side by side").unwrap();
    no_promise(&texts(s)).unwrap();

    // A project of the file whose media is a camera's EAC pair, and the
    // control, an equirect project of it.
    let eac_words = |s: &AppState| {
        carries(s, &NoticeKind::Lenses, "two EAC tracks")?;
        match notice(s, &NoticeKind::Lenses) {
            Some(t) if t.contains("one picture") => Err(format!("{t:?} calls it one picture")),
            _ => Ok(()),
        }
    };
    for (project, check) in [(&eac_project, true), (&equirect_project, false)] {
        open_next(&mut h, project);
        until_lenses_with(&mut h, small, NoticeKind::Lenses);
        let s = &h.state().state;
        assert!(!s.stitched());
        assert_eq!(s.reframe.doc.as_ref().unwrap().path.as_ref(), Some(project));
        no_promise(&texts(s)).unwrap();
        if check {
            eac_words(s).unwrap();
        } else {
            must_fail("an equirect project's Lenses notice", eac_words(s));
        }
    }
    finish(h);
}

/// Whether `h` shows a camera the table doesn't stitch as what it is:
/// the Unstitchable notice drawn once, in the table's `words`, the Lenses
/// notice, no project, and nothing offered to stitch it.
fn shown_unstitchable(h: &H, words: &str) -> Result<(), String> {
    let s = &h.state().state;
    if s.stitched() {
        return Err("stitched".into());
    }
    no_project(s)?;
    drawn_once(h, &NoticeKind::Unstitchable)?;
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

/// Whether `h` shows an agent's project of a camera the table doesn't
/// stitch as what it is: the project at `project` kept, its media's
/// source the agent's dual fisheye `want`, shown as its lenses and not
/// stitched, the Unstitchable notice drawn once, in the table's `words`,
/// the Lenses notice `lenses` (the bare file's, whose reason is the
/// table's), and nothing offered to stitch it.
fn kept_unstitchable(
    h: &H,
    project: &Path,
    want: &DualFisheye,
    words: &str,
    lenses: &str,
) -> Result<(), String> {
    let s = &h.state().state;
    let doc = s.reframe.doc.as_ref().ok_or("no project")?;
    if doc.path.as_deref() != Some(project) {
        return Err(format!("the project open is {:?}", doc.path));
    }
    if doc.media().map(|m| &m.source) != Some(&Source::DualFisheye(Box::new(want.clone()))) {
        return Err("the media's source isn't the agent's dual fisheye".into());
    }
    if s.stitched() {
        return Err("stitched".into());
    }
    if !s.raw_view() {
        return Err("not shown as its lenses".into());
    }
    drawn_once(h, &NoticeKind::Unstitchable)?;
    carries(s, &NoticeKind::Unstitchable, words)?;
    match notice(s, &NoticeKind::Lenses) {
        Some(t) if t == lenses => {}
        Some(t) => return Err(format!("the Lenses notice is {t:?}, not {lenses:?}")),
        None => return Err("no Lenses notice".into()),
    }
    if s.notices.get(&NoticeKind::StitchIt).is_some() {
        return Err("a StitchIt notice".into());
    }
    if h.query_by_label(STITCH_IT).is_some() {
        return Err(format!("a button labelled {STITCH_IT:?}"));
    }
    Ok(())
}

/// Step until the project file `project` is open on its media at `path`
/// in an open newer than `epoch`, both lenses open and nothing being
/// made, with the notice of `kind` up: the last file's notices went
/// with it, so this one is the project's own.
fn until_project_with(h: &mut H, project: &Path, path: &Path, epoch: u64, kind: NoticeKind) {
    common::step_until(h, WAIT, &format!("the project with {kind:?}"), |a| {
        let s = &a.state;
        s.snapshot.epoch > epoch
            && s.snapshot.path.as_deref() == Some(path)
            && s.snapshot.streams.len() == 2
            && !s.reframe.pending()
            && s.reframe.doc.as_ref().and_then(|d| d.path.as_deref()) == Some(project)
            && s.notices.get(&kind).is_some()
    });
}

/// A camera the built-in table doesn't stitch (M3 plan 5.3) opens as its
/// two lenses, with no project, saying so in the table's own words, as
/// its report has them, beside the Lenses notice, and offers nothing to
/// stitch it. An agent's project of it, whose media `project create`
/// makes a dual fisheye (`camera_source` reads no refusal: amendment 11),
/// is kept and shown the same way, as its lenses with the table's words
/// and the same Lenses notice. Controls: an agent's project of
/// `insv_small()`, opened after in the same window, is stitched, and
/// both checks of it fail.
#[test]
fn an_unstitchable_cameras_file_shows_its_lenses_with_the_tables_words() {
    let _t = timed("an_unstitchable_cameras_file_shows_its_lenses_with_the_tables_words");
    let unstitchable = common::insv_unstitchable();
    let small = common::insv_small();
    let refused = read(&unstitchable);
    let words = refused
        .report
        .camera_file
        .table_refusal
        .clone()
        .expect("the table refuses it");
    let theirs = refused.source.unwrap().expect("camera_source's source");
    let ours = read(small).source.unwrap().expect("camera_source's source");
    let (agents, _) = saved(
        "stitch-unstitchable-agents",
        camera_media(&unstitchable, &theirs),
    );
    let (small_agents, _) = saved("stitch-unstitchable-small", camera_media(small, &ours));
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, &unstitchable);
    until_lenses_with(&mut h, &unstitchable, NoticeKind::Unstitchable);
    h.step();
    shown_unstitchable(&h, &words).unwrap();
    let lenses = notice(&h.state().state, &NoticeKind::Lenses).unwrap();

    // An agent's project of it: kept, and shown as its lenses.
    let epoch = h.state().state.snapshot.epoch;
    open_next(&mut h, &agents);
    until_project_with(
        &mut h,
        &agents,
        &unstitchable,
        epoch,
        NoticeKind::Unstitchable,
    );
    h.step();
    eprintln!("the agent's project: {:#?}", texts(&h.state().state));
    kept_unstitchable(&h, &agents, &theirs, &words, &lenses).unwrap();

    // Controls.
    open_next(&mut h, &small_agents);
    common::until_stitched(&mut h);
    must_fail(
        "a stitched camera's project is shown as one the table refuses",
        shown_unstitchable(&h, &words),
    );
    let why = must_fail(
        "a stitched camera's project is kept as one the table refuses",
        kept_unstitchable(&h, &small_agents, &ours, &words, &lenses),
    );
    eprintln!("a stitched camera's project, kept as one the table refuses: {why}");
    finish(h);
}

// The one-click edits and the source's notices (M3 plan 13.5, 11.4,
// 18.2): what a test writes off the window's thread, and the checks.

/// `f` run off the window's thread, as another program would: a save or
/// a load waits through `may_block`, which panics on the marked thread.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// The info of `path`'s stream `stream`, from that stream's own decoder.
fn stream_info(path: &Path, stream: u32) -> VideoStreamInfo {
    let request = VideoRequest {
        stream: Some(stream as usize),
        ..VideoRequest::default()
    };
    FfmpegBackend::new()
        .open_video(path, &request)
        .unwrap()
        .info()
        .clone()
}

/// `project_media`'s media of `path`'s stream `stream`: its source is
/// `Source::Equirect {}`, as a project made before M3 holds it.
fn plain_media(path: &Path, stream: u32) -> Media {
    project_media(
        spherecut_media::Source::path(path),
        path,
        &stream_info(path, stream),
    )
    .unwrap()
}

/// [`plain_media`] of `path`'s first lens with `source` for its source,
/// as an agent's `project create` makes it.
fn camera_media(path: &Path, source: &DualFisheye) -> Media {
    Media {
        source: Source::DualFisheye(Box::new(source.clone())),
        ..plain_media(path, source.tracks[0])
    }
}

/// An untitled project of `media` saved as `folder`'s project file, off
/// the window's thread, and the project as it loads again.
fn saved(folder: &str, media: Media) -> (PathBuf, Project) {
    let dir = common::tmp().join(folder);
    let path = dir.join("trip.spherecut");
    let project = elsewhere(|| {
        std::fs::create_dir_all(&dir).unwrap();
        let project = Project::untitled(media, INITIAL_VIEW).unwrap();
        file::save(&project, &path).unwrap();
        file::load(&path).unwrap()
    });
    (path, project)
}

/// `path`'s bytes, read off the window's thread.
#[expect(
    clippy::disallowed_methods,
    reason = "the test reads its own project file, off the window's thread"
)]
fn bytes(path: &Path) -> Vec<u8> {
    elsewhere(|| std::fs::read(path).unwrap())
}

/// `path` opened in the window, and "Save changes?" answered "don't"
/// when the project open has changes.
fn open_next(h: &mut H, path: &Path) {
    let s = &mut h.state_mut().state;
    s.open(path.to_path_buf());
    if s.reframe.confirm.is_some() {
        s.answer_confirm(false);
    }
}

/// Step until the project file's media, at `path`, has its lenses open
/// and the offer to stitch it is up.
fn until_offered(h: &mut H, path: &Path) {
    common::step_until(h, WAIT, "the offer to stitch it", |a| {
        let s = &a.state;
        s.snapshot.path.as_deref() == Some(path)
            && s.snapshot.streams.len() == 2
            && !s.reframe.pending()
            && s.reframe.doc.as_ref().is_some_and(|d| d.path.is_some())
            && s.notices.get(&NoticeKind::StitchIt).is_some()
    });
}

/// The open project's media.
fn media(s: &AppState) -> &Media {
    s.reframe.doc.as_ref().unwrap().media().unwrap()
}

/// The open project's history's steps done.
fn done(s: &AppState) -> usize {
    s.reframe.doc.as_ref().unwrap().history.cursor()
}

/// Whether the history has one step more than `before`'s, labelled
/// `label`.
fn one_step(s: &AppState, before: usize, label: &str) -> Result<(), String> {
    let doc = s.reframe.doc.as_ref().ok_or("no project")?;
    let now = doc.history.cursor();
    if now != before + 1 {
        return Err(format!("{} steps after {before}", now));
    }
    match doc.undo_label() {
        Some(l) if l == label => Ok(()),
        other => Err(format!("the last step is {other:?}, not {label:?}")),
    }
}

/// Whether `s`'s notice of `kind` is up and shown, not dismissed. A kind
/// has at most one notice up (`Notices::push` replaces one of its kind),
/// so "once" is [`drawn_once`]'s, on the window.
fn shown(s: &AppState, kind: &NoticeKind) -> Result<(), String> {
    if s.notices.get(kind).is_none() {
        return Err(format!("no {kind:?} notice is up"));
    }
    if !s.notices.shown().iter().any(|n| n.kind == *kind) {
        return Err(format!("the {kind:?} notice isn't shown"));
    }
    Ok(())
}

/// Whether `h`'s last frame draws the banner of its notice of `kind`
/// once: the notice's title (`Notice::what`) is the label of one widget,
/// so the banner isn't drawn twice and no other notice has its title.
fn drawn_once(h: &H, kind: &NoticeKind) -> Result<(), String> {
    let s = &h.state().state;
    let n = s
        .notices
        .get(kind)
        .ok_or_else(|| format!("no {kind:?} notice is up"))?;
    match h.query_all_by_label(&n.what).count() {
        1 => Ok(()),
        k => Err(format!("{k} widgets titled {:?}", n.what)),
    }
}

/// Whether no notice of `kind` is shown, up or not.
fn not_shown(s: &AppState, kind: &NoticeKind) -> Result<(), String> {
    match s.notices.shown().iter().find(|n| n.kind == *kind) {
        Some(n) => Err(format!("shown: {:?}", n.copy_text())),
        None => Ok(()),
    }
}

/// Whether the GeometryProvisional notice is up and shown, of Severity
/// Info, with the stored `evidence`.
fn provisional(s: &AppState, evidence: &str) -> Result<(), String> {
    shown(s, &NoticeKind::GeometryProvisional)?;
    let n = s.notices.get(&NoticeKind::GeometryProvisional).unwrap();
    if n.severity != Severity::Info {
        return Err(format!("of {:?}", n.severity));
    }
    carries(s, &NoticeKind::GeometryProvisional, evidence)
}

/// The buttons labelled `label`.
fn buttons(h: &H, label: &str) -> usize {
    h.query_all_by_role_and_label(Role::Button, label).count()
}

/// Whether the StitchIt notice is drawn once with its button, by its
/// label, while the shown notices without an action have none: the
/// action buttons are as many as the shown notices with an action, and
/// fewer than the shown notices.
fn offered(h: &H) -> Result<(), String> {
    let s = &h.state().state;
    shown(s, &NoticeKind::StitchIt)?;
    drawn_once(h, &NoticeKind::StitchIt)?;
    let up = s.notices.shown();
    let with = up.iter().filter(|n| n.action.is_some()).count();
    let actions = buttons(h, STITCH_IT) + buttons(h, USE_IT);
    if buttons(h, STITCH_IT) != 1 {
        return Err(format!(
            "{} buttons labelled {STITCH_IT:?}",
            buttons(h, STITCH_IT)
        ));
    }
    if actions != with || with >= up.len() {
        return Err(format!(
            "{actions} action buttons for {with} notices with an action of {}",
            up.len()
        ));
    }
    Ok(())
}

/// Whether the project's media is `want`'s camera source, stitched, the
/// history one step more than `before`'s, labelled `STITCH_IT`, with no
/// StitchIt notice.
fn stitched_once(s: &AppState, want: &DualFisheye, before: usize) -> Result<(), String> {
    if media(s).source != Source::DualFisheye(Box::new(want.clone())) {
        return Err("the media's source isn't camera_source's".into());
    }
    if !s.stitched() {
        return Err("not stitched".into());
    }
    one_step(s, before, STITCH_IT)?;
    match s.notices.get(&NoticeKind::StitchIt) {
        Some(_) => Err("a StitchIt notice".into()),
        None => Ok(()),
    }
}

/// Whether the open project is `saved`, as it loaded, with `before`
/// steps done and the offer to stitch it still up.
fn nothing_changed(s: &AppState, saved: &Project, before: usize) -> Result<(), String> {
    let doc = s.reframe.doc.as_ref().ok_or("no project")?;
    if doc.project != *saved {
        return Err("the project changed".into());
    }
    if doc.history.cursor() != before {
        return Err(format!("{} steps done, not {before}", doc.history.cursor()));
    }
    shown(s, &NoticeKind::StitchIt)
}

/// Step until `done` holds of the app's state.
fn until(h: &mut H, what: &str, done: impl Fn(&AppState) -> bool) {
    common::step_until(h, WAIT, what, |a| done(&a.state));
}

/// Ctrl+Z, as a user undoes.
fn undo(h: &mut H) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.step();
}

/// Edit ▸ opened, and its "Treat as equirect" item.
fn treat_item(h: &mut H) -> egui_kittest::Node<'_> {
    h.get_by_label("Edit").click();
    h.step();
    h.step();
    h.get_by_label(TREAT_AS_EQUIRECT)
}

/// Whether "Treat as equirect" is enabled, Edit ▸ opened to see it and
/// left open.
fn treat_enabled(h: &mut H) -> Result<(), String> {
    if treat_item(h).accesskit_node().is_disabled() {
        Err("Treat as equirect is disabled".into())
    } else {
        Ok(())
    }
}

/// An export of the open project to `out`, started as the smoke run
/// starts its own, with the last export's answers cleared, stepped
/// until its start has answered.
fn start_export(h: &mut H, out: &Path) {
    let s = &mut h.state_mut().state;
    s.export.last = None;
    s.export.device_used = None;
    s.export_span(out.to_path_buf(), None, true);
    assert!(s.export.running());
    until(h, "the export's start", |s| s.export.device_used.is_some());
}

/// The export's refusal of `media` (`spherecut_export::source`), in its
/// words of the media's path, on the test's own probe of its file, read
/// off the window's thread.
fn refusal_of(media: &Media) -> Option<String> {
    let report = elsewhere(|| probe(&media.path).unwrap());
    refusal(media, &report).map(|r| r.message(&media.path))
}

/// Whether the export to `out` was refused in exactly `words`, with
/// nothing written.
fn refused(s: &AppState, out: &Path, words: &str) -> Result<(), String> {
    if s.export.running() {
        return Err("the export runs".into());
    }
    match &s.export.last {
        Some(Err(ExportError::Invalid(why))) if why == words => {}
        other => return Err(format!("not refused in the words given: {other:?}")),
    }
    if out.exists() {
        return Err(format!("{} was written", out.display()));
    }
    Ok(())
}

/// What the export window shows of the open project, opened and closed
/// again: whether its Start is on, and the refusal's words it shows (each
/// refusal names the media's file first, "{path} is ...").
fn export_window(h: &mut H) -> (bool, Vec<String>) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    h.step();
    assert!(h.state().state.export.open);
    let named = format!("{} is ", media(&h.state().state).path.display());
    let on = !h.get_by_label("Start").accesskit_node().is_disabled();
    let words = h
        .query_all_by_label_contains(&named)
        // A label's words are its node's value (AccessKit's
        // `Role::Label`), as kittest reads them.
        .filter_map(|n| n.accesskit_node().value())
        .collect();
    h.get_by_label("Close").click();
    h.step();
    (on, words)
}

/// Whether the export window, opened and closed again, has its Start on
/// and shows no refusal's words.
fn startable(h: &mut H) -> Result<(), String> {
    match export_window(h) {
        (true, said) if said.is_empty() => Ok(()),
        (on, said) => Err(format!("Start on {on}, the words {said:?}")),
    }
}

/// Whether the export window shows `words`, the refusal's, with Start
/// off, and its Start starts none.
fn start_waits(h: &mut H, words: &str) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    h.step();
    assert!(h.state().state.export.open);
    h.get_by_label(words);
    let start = h.get_by_label("Start");
    assert!(start.accesskit_node().is_disabled(), "Start is on");
    start.click();
    h.step();
    assert!(!h.state().state.export.running(), "a lens exported as 360");
    h.get_by_label("Close").click();
    h.step();
}

/// Whether the export to `out` finished and was checked: its report's
/// checks passed, unit (a)'s colour check among them, its file there, and
/// the done notice lists its checks and its warnings.
fn exported(s: &AppState, out: &Path) -> Result<(), String> {
    if s.export.running() {
        return Err("the export runs".into());
    }
    let r = match &s.export.last {
        Some(Ok(r)) => r,
        other => return Err(format!("not finished: {other:?}")),
    };
    let names: Vec<&str> = r.checks.iter().map(|c| c.name).collect();
    if !["probe", "frames", "color"]
        .iter()
        .all(|n| names.contains(n))
    {
        return Err(format!("checked {names:?}"));
    }
    if r.output != out || !out.exists() {
        return Err(format!("{} isn't there", out.display()));
    }
    let said = notice(s, &NoticeKind::Export).ok_or("no export notice")?;
    let checked = format!("Checked: {}", names.join(", "));
    if !said.contains(&checked) || !r.warnings.iter().all(|w| said.contains(&w.message)) {
        return Err(format!("the done notice is {said:?}"));
    }
    Ok(())
}

/// Whether the project's media is `want`'s source again, stitched, with
/// no StitchIt notice.
fn undone(s: &AppState, want: &DualFisheye) -> Result<(), String> {
    if media(s).source != Source::DualFisheye(Box::new(want.clone())) {
        return Err(format!("the source is {:?}", media(s).source));
    }
    if !s.stitched() {
        return Err("not stitched".into());
    }
    match s.notices.get(&NoticeKind::StitchIt) {
        Some(_) => Err("a StitchIt notice".into()),
        None => Ok(()),
    }
}

/// Whether the Stitch pane's number and the doc's tune preview are let
/// go.
fn let_go(s: &AppState) -> Result<(), String> {
    if s.reframe.stitch.editing.is_some() {
        return Err("the Stitch pane's number is kept".into());
    }
    if s.reframe
        .doc
        .as_ref()
        .is_some_and(|d| d.tune_preview.is_some())
    {
        return Err("the tune preview is kept".into());
    }
    Ok(())
}

/// "Treat as equirect" (M3 plan 18.2; amendment 9): `insv_small()`
/// opened alone and stitched, its stored geometry the row's provisional
/// one, so one GeometryProvisional notice of Severity Info with the
/// stored evidence, which an edit doesn't raise again once dismissed;
/// the export window's Start is on, with no refusal's words (the
/// stitched pair's export is
/// `a_stitched_pairs_export_starts_and_is_checked`'s). Then Edit ▸ Treat
/// as equirect, through the menu: the source is equirect, the pair isn't
/// stitched, "Stitch it" is on offer, the history has one step more
/// under its label, and the export stays refused: the export window
/// shows `Refusal::EquirectOfPair`'s words of the file, through
/// `spherecut_export::source` on the test's own probe, with Start off,
/// and an export started as the smoke run starts its own is refused in
/// those words with nothing written; one undo gives the very source
/// back, stitched, with no offer, and the dismissed notice stays
/// dismissed. A change of the Stitch pane under way is let go by
/// `end_look`. Then a project of that source under `Status::User`, and
/// the grid clip. Controls: the let-go check on the fields as planted;
/// the provisional check on the user's project; the item's "enabled"
/// check and the export's refusal check on the grid, whose export runs
/// until it is cancelled; the undo's check before the undo; the
/// not-shown check on a "Treat as equirect" and its undo made before the
/// notice was dismissed.
#[test]
fn treat_as_equirect_is_one_undo_step_and_the_export_stays_refused() {
    let _t = timed("treat_as_equirect_is_one_undo_step_and_the_export_stays_refused");
    let small = common::insv_small();
    let want = read(small).source.unwrap().expect("a source");
    assert_eq!(
        want.geometry.status,
        Status::Provisional,
        "the row's status"
    );
    let evidence = want.geometry.evidence.clone();
    let users = DualFisheye {
        geometry: Geometry {
            status: Status::User,
            ..want.geometry.clone()
        },
        ..want.clone()
    };
    let (user, _) = saved("treat-user", camera_media(small, &users));
    let grid = common::grid_clip();
    let out = common::tmp().join("treat-export");
    elsewhere(|| std::fs::create_dir_all(&out).unwrap());
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, small);
    common::until_stitched(&mut h);
    provisional(&h.state().state, &evidence).unwrap();
    drawn_once(&h, &NoticeKind::GeometryProvisional).unwrap();

    // The dismissal's control: a "Treat as equirect" and its undo made
    // before the notice is dismissed leave it up.
    h.state_mut().state.treat_as_equirect();
    until(&mut h, "the offer", |s| {
        s.notices.get(&NoticeKind::StitchIt).is_some()
    });
    undo(&mut h);
    common::until_stitched(&mut h);
    must_fail(
        "a notice never dismissed isn't shown",
        not_shown(&h.state().state, &NoticeKind::GeometryProvisional),
    );

    // Dismissed, and an edit doesn't raise it again.
    h.state_mut()
        .state
        .notices
        .dismiss(&NoticeKind::GeometryProvisional);
    h.key_press(Key::M);
    h.step();
    h.step();
    assert_eq!(
        h.state()
            .state
            .reframe
            .doc
            .as_ref()
            .unwrap()
            .undo_label()
            .as_deref(),
        Some("Add marker")
    );
    not_shown(&h.state().state, &NoticeKind::GeometryProvisional).unwrap();

    // The stitched pair's export window: Start is on, with no refusal.
    startable(&mut h).unwrap();

    // Edit ▸ Treat as equirect.
    let before = done(&h.state().state);
    treat_enabled(&mut h).unwrap();
    h.get_by_label(TREAT_AS_EQUIRECT).click();
    h.step();
    until(&mut h, "the offer", |s| {
        s.notices.get(&NoticeKind::StitchIt).is_some()
    });
    let s = &h.state().state;
    assert_eq!(media(s).source, Source::Equirect {});
    assert!(!s.stitched());
    shown(s, &NoticeKind::StitchIt).unwrap();
    one_step(s, before, TREAT_AS_EQUIRECT).unwrap();
    let words = refusal_of(media(s)).expect("the treated pair's refusal");
    assert_eq!(words, Refusal::EquirectOfPair { lenses: 2 }.message(small));
    start_waits(&mut h, &words);
    let flat = out.join("treated.mp4");
    start_export(&mut h, &flat);
    refused(&h.state().state, &flat, &words).unwrap();

    // One undo.
    must_fail(
        "the treated project is the stitched one",
        undone(&h.state().state, &want),
    );
    undo(&mut h);
    common::until_stitched(&mut h);
    h.step();
    let s = &h.state().state;
    undone(s, &want).unwrap();
    not_shown(s, &NoticeKind::GeometryProvisional).unwrap();

    // A change of the Stitch pane under way, let go by end_look.
    let s = &mut h.state_mut().state;
    s.reframe.stitch.editing = Some(Editing {
        field: Field::Stitch(StitchField::Yaw(0)),
        value: 1.5,
    });
    let tune = Tune {
        feather_deg: want.tune.feather_deg + 1.0,
        ..want.tune
    };
    s.reframe.doc.as_mut().unwrap().tune_preview = Some(tune);
    must_fail("a change as planted is let go", let_go(s));
    s.end_look();
    let_go(s).unwrap();

    // A user's geometry.
    open_next(&mut h, &user);
    common::until_stitched(&mut h);
    h.step();
    let s = &h.state().state;
    assert_eq!(s.reframe.doc.as_ref().unwrap().camera(), Some(&users));
    assert_eq!(count(s, &NoticeKind::GeometrySuperseded), 0);
    must_fail(
        "a user's geometry is provisional",
        provisional(s, &evidence),
    );

    // The grid clip, an equirect.
    open_next(&mut h, grid);
    common::until_project(&mut h);
    must_fail(
        "an equirect project's Treat as equirect is enabled",
        treat_enabled(&mut h),
    );
    h.key_press(Key::Escape);
    h.step();
    let view = out.join("grid.mp4");
    start_export(&mut h, &view);
    must_fail(
        "an equirect project's export is refused",
        refused(&h.state().state, &view, &words),
    );
    h.state_mut().state.export.cancel();
    until(&mut h, "the export to end", |s| !s.export.running());
    finish(h);
}

/// "Stitch it" (M3 plan 13.5), on three projects the test writes off the
/// window's thread. One whose media is `Source::Equirect {}` over
/// `insv_small()` opens as its lenses in its project, with the offer, a
/// notice with a button by its label, where a notice without an action
/// has none; the button, clicked, gives the media `camera_source`'s
/// source, stitched, in one step under its label, and takes the offer
/// down; one undo gives the project back as it was, with the offer. The
/// same over `insv_refused()`: the click adds no step, leaves the project
/// as saved, and raises the NoCalibration notice in `camera_source`'s
/// words, the offer still up. One over `insv_small()` whose video stream
/// is the second lens: the click ends in "Stitch it: not done" in
/// `validate`'s words, with no step, the offer still up. Controls: the
/// first project's check before the click; "one step" on the same change
/// recorded as two edits; each refusal's "nothing changed" check on the
/// first project, where the click changes it.
#[test]
fn stitch_it_is_one_undo_step_and_a_refusal_changes_nothing() {
    let _t = timed("stitch_it_is_one_undo_step_and_a_refusal_changes_nothing");
    let small = common::insv_small();
    let refusing = common::insv_refused();
    let want = read(small).source.unwrap().expect("a source");
    let words = read(&refusing).source.unwrap_err();
    let (first, first_saved) = saved("stitch-it-small", plain_media(small, want.tracks[0]));
    let (second, second_saved) = saved("stitch-it-refused", plain_media(&refusing, want.tracks[0]));
    let (third, third_saved) = saved("stitch-it-second-lens", plain_media(small, want.tracks[1]));
    let id = third_saved.the_clip().media;
    let problem = third_saved
        .clone()
        .apply(&source::stitch_it(id, want.clone()))
        .unwrap_err()
        .problem
        .to_string();
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, &first);

    // An equirect media over a camera's file.
    until_offered(&mut h, small);
    h.step();
    offered(&h).unwrap();
    carries(
        &h.state().state,
        &NoticeKind::Lenses,
        "2 lenses side by side",
    )
    .unwrap();
    let before = done(&h.state().state);
    must_fail(
        "the project is stitched before the click",
        stitched_once(&h.state().state, &want, before),
    );
    h.get_by_role_and_label(Role::Button, STITCH_IT).click();
    until(&mut h, "stitched", |s| {
        s.stitched() && s.notices.get(&NoticeKind::StitchIt).is_none()
    });
    let s = &h.state().state;
    stitched_once(s, &want, before).unwrap();
    must_fail(
        "the click changed nothing",
        nothing_changed(s, &first_saved, before),
    );
    undo(&mut h);
    until(&mut h, "the offer again", |s| {
        s.notices.get(&NoticeKind::StitchIt).is_some()
    });
    let s = &h.state().state;
    assert_eq!(
        s.reframe.doc.as_ref().unwrap().project.media(),
        first_saved.media()
    );
    assert_eq!(
        s.reframe.doc.as_ref().unwrap().project.sequences(),
        first_saved.sequences()
    );
    assert_eq!(done(s), before);
    assert!(!s.stitched());
    shown(s, &NoticeKind::StitchIt).unwrap();

    // Control: the same change as two edits is two steps.
    let swapped = DualFisheye {
        geometry: Geometry {
            binding: match want.geometry.binding {
                Binding::Direct => Binding::Reversed,
                Binding::Reversed => Binding::Direct,
            },
            ..want.geometry.clone()
        },
        ..want.clone()
    };
    let media_id = media(&h.state().state).id;
    let s = &mut h.state_mut().state;
    assert!(s.edit(STITCH_IT, &source::stitch_it(media_id, swapped)));
    assert!(s.edit(STITCH_IT, &source::stitch_it(media_id, want.clone())));
    common::until_stitched(&mut h);
    h.step();
    must_fail(
        "two edits are one step",
        stitched_once(&h.state().state, &want, before),
    );

    // A calibration camera_source refuses.
    open_next(&mut h, &second);
    until_offered(&mut h, &refusing);
    h.step();
    let before = done(&h.state().state);
    h.get_by_role_and_label(Role::Button, STITCH_IT).click();
    until(&mut h, "the refusal", |s| {
        s.notices.get(&NoticeKind::NoCalibration).is_some()
    });
    h.step();
    let s = &h.state().state;
    nothing_changed(s, &second_saved, before).unwrap();
    carries(s, &NoticeKind::NoCalibration, &words).unwrap();
    assert!(!s.stitched());

    // A media whose video is the second lens, which validate refuses.
    open_next(&mut h, &third);
    until_offered(&mut h, small);
    h.step();
    let before = done(&h.state().state);
    h.get_by_role_and_label(Role::Button, STITCH_IT).click();
    until(&mut h, "the refusal", |s| {
        s.notices.get(&NoticeKind::Edit).is_some()
    });
    h.step();
    let s = &h.state().state;
    nothing_changed(s, &third_saved, before).unwrap();
    carries(s, &NoticeKind::Edit, &format!("{STITCH_IT}: not done")).unwrap();
    carries(s, &NoticeKind::Edit, &problem).unwrap();
    finish(h);
}

/// Whether `s` offers the table's geometry, as `table` says it
/// supersedes the stored one (M3 plan 11.4): one GeometrySuperseded
/// notice with the table's evidence, in 11.4's sentence for a settled
/// entry and for any other neither "measured" nor "newer", and no
/// GeometryProvisional notice.
fn offers_the_tables(s: &AppState, table: &Superseded) -> Result<(), String> {
    shown(s, &NoticeKind::GeometrySuperseded)?;
    let text = notice(s, &NoticeKind::GeometrySuperseded).unwrap();
    if !text.contains(&table.evidence) {
        return Err(format!("{text:?} doesn't carry the table's evidence"));
    }
    let lower = text.to_lowercase();
    match table.status {
        Status::Settled if !lower.contains("it has since been measured") => {
            return Err(format!("{text:?} isn't 11.4's sentence"));
        }
        Status::Settled => {}
        _ if lower.contains("measured") || lower.contains("newer") => {
            return Err(format!("{text:?} calls a guess measured or newer"));
        }
        _ => {}
    }
    if s.notices.get(&NoticeKind::GeometryProvisional).is_some() {
        return Err("a GeometryProvisional notice".into());
    }
    Ok(())
}

/// Whether `rig` is `want`.
fn rig_is(rig: &Rig, want: &Rig) -> Result<(), String> {
    if rig == want {
        Ok(())
    } else {
        Err("another rig".into())
    }
}

/// A superseded geometry (M3 plan 11.4): a project stored with
/// `camera_source`'s source, its geometry's evidence the test's own, its
/// status provisional, as the row's is, and its binding the other one
/// than the table's, opens with the project file's bytes as saved and
/// its rig built from what it stores; one GeometrySuperseded notice
/// offers the table's geometry, worded by the table's entry's status as
/// `superseded_by_table` reads it, with no GeometryProvisional notice;
/// its button, clicked by its label, takes the table's geometry in one
/// step under `table_geometry_edit`'s label, after which nothing
/// supersedes it, and one undo gives the stored source back. Controls:
/// the rig's check against the rig of the table's geometry; the offer's
/// check on a project made at the table's own evidence.
#[test]
fn a_superseded_geometry_is_offered_and_only_an_edit_takes_it() {
    let _t = timed("a_superseded_geometry_is_offered_and_only_an_edit_takes_it");
    let small = common::insv_small();
    let first = read(small);
    let want = first.source.unwrap().expect("a source");
    let sides = first.sides.unwrap();
    let table = table_geometry(&want);
    let stored = DualFisheye {
        geometry: Geometry {
            status: Status::Provisional,
            evidence: "a guess of the test's own, stored before this build's table".into(),
            binding: match table.binding {
                Binding::Direct => Binding::Reversed,
                Binding::Reversed => Binding::Direct,
            },
            ..want.geometry.clone()
        },
        ..want.clone()
    };
    let superseding = superseded_by_table(&stored).expect("the table supersedes it");
    let (path, saved_project) = saved("superseded", camera_media(small, &stored));
    let (at_the_tables, _) = saved("superseded-not", camera_media(small, &want));
    let id = saved_project.the_clip().media;
    let (label, _) = table_geometry_edit(id, &stored).expect("the table's edit");
    let written = bytes(&path);
    let theirs = DualFisheye {
        geometry: table.clone(),
        ..stored.clone()
    };
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, &path);
    common::until_stitched(&mut h);
    h.step();

    // Opened as stored.
    assert_eq!(bytes(&path), written, "the project file was written");
    let s = &h.state().state;
    let doc = s.reframe.doc.as_ref().unwrap();
    assert_eq!(doc.camera(), Some(&stored));
    let (rig, _) = doc.rig.as_ref().expect("a rig");
    rig_is(rig, &stored.rig(sides).unwrap()).unwrap();
    must_fail(
        "the rig is the table's geometry's",
        rig_is(rig, &theirs.rig(sides).unwrap()),
    );
    offers_the_tables(s, &superseding).unwrap();
    let before = done(s);

    // Taken by the button.
    h.get_by_role_and_label(Role::Button, USE_IT).click();
    until(&mut h, "the table's geometry", |s| {
        s.reframe
            .doc
            .as_ref()
            .and_then(Doc::camera)
            .is_some_and(|d| superseded_by_table(d).is_none())
    });
    h.step();
    let s = &h.state().state;
    let taken = s.reframe.doc.as_ref().unwrap().camera().unwrap();
    assert_eq!(taken.geometry, table);
    one_step(s, before, label).unwrap();
    assert_eq!(count(s, &NoticeKind::GeometrySuperseded), 0);
    undo(&mut h);
    until(&mut h, "the stored source", |s| {
        s.reframe.doc.as_ref().and_then(Doc::camera) == Some(&stored)
    });

    // Control: a project at the table's own evidence.
    open_next(&mut h, &at_the_tables);
    common::until_stitched(&mut h);
    h.step();
    must_fail(
        "a project at the table's evidence is offered the table's",
        offers_the_tables(&h.state().state, &superseding),
    );
    finish(h);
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

/// A file whose streams all failed to open never plays (the project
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

/// FFmpeg's backend, whose `open_video` refuses the stream `refuse`
/// names and holds the one `hold` names behind `held`'s gate, each by
/// its index in the file, neither while it is `usize::MAX`: a camera's
/// file with one lens that can't be opened, or one still opening. Its
/// probe and the rest pass straight through.
#[derive(Debug)]
struct OneLens {
    inner: FfmpegBackend,
    refuse: Arc<AtomicUsize>,
    hold: Arc<AtomicUsize>,
    held: GatedBackend<FfmpegBackend>,
}

impl MediaBackend for OneLens {
    fn name(&self) -> &'static str {
        "one lens"
    }

    fn probe(&self, path: &Path) -> Result<ProbeReport, ProbeError> {
        self.inner.probe(path)
    }

    fn open_video(
        &self,
        path: &Path,
        req: &VideoRequest,
    ) -> Result<Box<dyn VideoDecode>, MediaError> {
        if req.stream == Some(self.refuse.load(Ordering::Acquire)) {
            return Err(MediaError::Open {
                path: path.to_path_buf(),
                reason: "the test's backend refuses this lens".into(),
            });
        }
        if req.stream == Some(self.hold.load(Ordering::Acquire)) {
            return self.held.open_video(path, req);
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

/// Whether `s` has ended a camera's making with no project: nothing
/// being made, no project, the lock's refusal and the lens's failed open
/// said, and the other lens's frame shown in the raw view, which is all
/// a smoke run waits for before it plays.
fn ended_with_none(s: &AppState) -> Result<(), String> {
    if s.reframe.pending() {
        return Err("still making".into());
    }
    if s.reframe.doc.is_some() {
        return Err("a project".into());
    }
    if s.notices.get(&NoticeKind::LockRefused).is_none() {
        return Err("no lock notice".into());
    }
    if !s
        .notices
        .all()
        .iter()
        .any(|n| matches!(n.kind, NoticeKind::OpenFailed(_)))
    {
        return Err("no failed open's notice".into());
    }
    if s.shown.is_none() || !s.raw_view() {
        return Err("no frame shown in the raw view".into());
    }
    Ok(())
}

/// Whether `s` is still making a camera's project and has made none:
/// what the window does while its first lens is still opening, whatever
/// the lock has said of the other.
fn still_making(s: &AppState) -> Result<(), String> {
    if !s.reframe.pending() {
        return Err("not making".into());
    }
    if s.reframe.doc.is_some() {
        return Err("a project".into());
    }
    Ok(())
}

/// A camera's file whose first lens can't be opened ends its making (the
/// review's R5): `insv_small()` with its first lens track refused by the
/// backend opens as its lenses, the lock refused on "open" and the other
/// lens playing alone, and within five passes of the refusal nothing is
/// being made, so the window no longer asks for a pass every 50 ms and a
/// smoke run's wait ends, with no project, since its media would be that
/// lens's, and the refusal's and the failed open's notices up. Controls,
/// in the same window: the second lens refused, where the first lens's
/// project is made (plan 13.5's "the project kept"), so the check fails
/// on the project; and the first lens's open held at a gate, where the
/// making rightly waits, so the check fails on the making.
///
/// The lock's refusal alone never ends the making: with the second lens
/// refused while the first lens's open is still held at the gate, the
/// refusal comes before the first lens has opened, five passes later the
/// window is still making, and once the gate lets the first lens open
/// its project is made. A making ended on the refused lock fails there
/// on "not making". Its control is the first lens refused, the check's
/// own case, where the window has stopped making.
#[test]
fn a_camera_whose_first_lens_cant_be_opened_ends_its_making() {
    let _t = timed("a_camera_whose_first_lens_cant_be_opened_ends_its_making");
    let small = common::insv_small();
    let tracks = read(small).report.camera_file.lenses.unwrap().tracks;
    let refuse = Arc::new(AtomicUsize::new(tracks[0]));
    let hold = Arc::new(AtomicUsize::new(usize::MAX));
    let held = GatedBackend::new(FfmpegBackend::new());
    let gate = held.gate.clone();
    let backend = OneLens {
        inner: FfmpegBackend::new(),
        refuse: refuse.clone(),
        hold: hold.clone(),
        held,
    };
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(backend));
    parts.open = vec![small.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let mut h: H = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    let open = spherecut_playback::lock::field::OPEN;
    let refused_on_open = |h: &mut H| {
        until(h, "the lock refused on open", |s| {
            refused_on(s) == Some(open)
        });
        for _ in 0..5 {
            if ended_with_none(&h.state().state).is_ok() {
                break;
            }
            h.step();
            common::pace(Duration::from_millis(5));
        }
    };
    refused_on_open(&mut h);
    ended_with_none(&h.state().state).unwrap();
    // The control of the late first lens's check, below.
    let why = must_fail("the first lens refused", still_making(&h.state().state));
    assert!(why.starts_with("not making"), "{why}");

    // Control: the second lens refused, the first's project made.
    refuse.store(tracks[1], Ordering::Release);
    open_next(&mut h, small);
    refused_on_open(&mut h);
    until(&mut h, "the first lens's project", |s| !s.reframe.pending());
    let why = must_fail("the second lens refused", ended_with_none(&h.state().state));
    assert!(why.starts_with("a project"), "{why}");

    // Control: the first lens's open held, the making waiting for it.
    refuse.store(usize::MAX, Ordering::Release);
    hold.store(tracks[0], Ordering::Release);
    open_next(&mut h, small);
    until(&mut h, "the second lens open, the first held", |s| {
        let asked = |t: usize| s.snapshot.streams.iter().find(|st| st.asked == Some(t));
        asked(tracks[0]).is_some_and(|st| !st.opened && st.error.is_none())
            && asked(tracks[1]).is_some_and(|st| st.opened)
    });
    steps(&mut h, 5);
    let why = must_fail(
        "the first lens's open held",
        ended_with_none(&h.state().state),
    );
    assert!(why.starts_with("still making"), "{why}");

    // The second lens refused while the first's open is still held: the
    // lock is refused on "open" before the first lens has opened, and the
    // making waits for that lens, then makes its project.
    refuse.store(tracks[1], Ordering::Release);
    open_next(&mut h, small);
    until(&mut h, "the lock refused, the first lens held", |s| {
        let asked = |t: usize| s.snapshot.streams.iter().find(|st| st.asked == Some(t));
        refused_on(s) == Some(open)
            && asked(tracks[0]).is_some_and(|st| !st.opened && st.error.is_none())
            && asked(tracks[1]).is_some_and(|st| st.error.is_some())
    });
    steps(&mut h, 5);
    if let Err(why) = still_making(&h.state().state) {
        panic!("the lock refused before the first lens opened: {why}");
    }
    gate.release();
    until(&mut h, "the first lens open late", |s| !s.reframe.pending());
    let why = must_fail(
        "the first lens opened late",
        ended_with_none(&h.state().state),
    );
    assert!(why.starts_with("a project"), "{why}");
    finish(h);
}

// Unit (b)'s: the stitched viewer and overview, Raw lenses, and the
// lock's notices (M3 plan 13.2, section 9, amendment 6).

/// The viewer's rect in the rendered image, as `prepare` rounds it
/// (tests/viewer.rs's helper).
fn viewport(h: &H, w: u32, ht: u32) -> ViewportInPixels {
    let rect = h
        .state()
        .state
        .viewer_rect
        .expect("the viewer was laid out");
    ViewportInPixels::from_points(&rect, h.ctx.pixels_per_point(), [w, ht])
}

/// What each raw view column shows (tests/raw.rs's helper).
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
fn raw_last(rs: &egui_wgpu::RenderState) -> Vec<Option<RawShown>> {
    let r = rs.renderer.read();
    r.callback_resources
        .get::<ViewerResources>()
        .map_or_else(Vec::new, ViewerResources::raw_last)
}

/// Whether both raw view columns hold a picture.
fn two_columns(rs: &egui_wgpu::RenderState) -> bool {
    let last = raw_last(rs);
    last.len() == 2 && last.iter().all(Option::is_some)
}

/// What the overview's thumbnail holds, once painted, and its size.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
fn overview_last(rs: &egui_wgpu::RenderState) -> Option<(DrawKey, (u32, u32))> {
    let r = rs.renderer.read();
    r.callback_resources
        .get::<ViewerResources>()
        .and_then(ViewerResources::overview_last)
}

/// The overview's target as drawn, read back off the window's thread
/// (the read waits for the GPU).
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
fn read_overview(rs: &egui_wgpu::RenderState) -> Option<Texels> {
    elsewhere(|| {
        let r = rs.renderer.read();
        r.callback_resources
            .get::<ViewerResources>()
            .and_then(ViewerResources::read_overview)
            .map(Result::unwrap)
    })
}

/// `n` steps.
fn steps(h: &mut H, n: usize) {
    for _ in 0..n {
        h.step();
        common::pace(Duration::from_millis(2));
    }
}

/// `path`'s two lenses' frames, by track, at `pts`, by track: each
/// decoded by the test's own decoder from the file, read on to the frame
/// of that pts, off the window's thread.
fn lenses_at(path: &Path, source: &DualFisheye, pts: [i64; 2]) -> [Arc<VideoFrame>; 2] {
    let tracks = source.tracks;
    elsewhere(|| {
        [0, 1].map(|k| {
            let request = VideoRequest {
                stream: Some(tracks[k] as usize),
                ..VideoRequest::default()
            };
            let mut d = FfmpegBackend::new().open_video(path, &request).unwrap();
            let stop = StopToken::never();
            loop {
                match d.next_frame(&stop).unwrap() {
                    NextFrame::Frame(f) if f.pts == pts[k] => return f,
                    NextFrame::Frame(_) => {}
                    _ => panic!("track {k} ended before pts {}", pts[k]),
                }
            }
        })
    })
}

/// The still renderer's picture of the pair `lenses`, by track, stitched
/// by `rig` under `gains`, through `view` at `size`, off the window's
/// thread.
fn stitched(
    gpu: &spherecut_render::Gpu,
    lenses: [&VideoFrame; 2],
    rig: &Rig,
    gains: [[f64; 3]; 2],
    view: &ViewParams,
    size: (u32, u32),
    opts: StillOptions,
) -> Image {
    elsewhere(|| {
        let frames = SourceFrames::Pair {
            lenses: lenses.map(|frame| LensFrame {
                frame,
                from: PlaneSource::Bytes,
            }),
            rig,
            gains,
        };
        StillRenderer::new(gpu)
            .render_blurred(gpu, frames, std::slice::from_ref(view), size, &opts)
            .unwrap()
    })
}

/// `frame`'s flat picture at `size`, as the raw view draws it, off the
/// window's thread.
fn flat(
    gpu: &spherecut_render::Gpu,
    frame: &VideoFrame,
    size: (u32, u32),
    filter: Filter,
) -> Image {
    elsewhere(|| {
        render_still(
            gpu,
            frame,
            &ViewParams::equirect(DQuat::IDENTITY),
            size,
            StillOptions {
                filter,
                flat: true,
                ..StillOptions::default()
            },
        )
        .unwrap()
    })
}

/// `image`'s pixel at `(x, y)`, RGB.
fn px(image: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = image.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}

/// An 8-bit still's pixel at `(x, y)`.
fn still_px(still: &Image, x: u32, y: u32) -> [u8; 3] {
    let Pixels::Rgb8(v) = &still.pixels else {
        panic!("an 8-bit still")
    };
    let j = ((y * still.width + x) * 3) as usize;
    [v[j], v[j + 1], v[j + 2]]
}

/// Whether two pixels are within 1 LSB in every channel.
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    (0..3).all(|c| a[c].abs_diff(b[c]) <= 1)
}

/// Whether the window's `image` at `vp` is within 1 LSB of `want`, an
/// 8-bit still of the viewport's size, in every channel of every pixel.
fn within_1_lsb(image: &RgbaImage, vp: &ViewportInPixels, want: &Image) -> Result<(), String> {
    let (w, ht) = (want.width, want.height);
    if (w, ht) != (vp.width_px as u32, vp.height_px as u32) {
        return Err(format!(
            "a {w}x{ht} still for a {}x{} viewer",
            vp.width_px, vp.height_px
        ));
    }
    let (x0, y0) = (vp.left_px as u32, vp.top_px as u32);
    let mut off = 0usize;
    let mut first = None;
    for y in 0..ht {
        for x in 0..w {
            let (got, want) = (px(image, x0 + x, y0 + y), still_px(want, x, y));
            if !near(got, want) {
                off += 1;
                first.get_or_insert((x, y, got, want));
            }
        }
    }
    match first {
        None => Ok(()),
        Some(f) => Err(format!(
            "{off} of {w}x{ht} pixels more than 1 LSB off, the first {f:?}"
        )),
    }
}

/// `key`'s frames' pts, by track.
fn pts_of(key: &DrawKey) -> [i64; 2] {
    key.frames.map(|f| f.pts)
}

/// Whether `key` is a pair's, two slots of one clip time.
fn one_clip_time(key: &DrawKey) -> Result<(), String> {
    if key.slots[0] == key.slots[1] {
        return Err(format!("one slot, {}, twice", key.slots[0]));
    }
    if key.frames[0].time != key.frames[1].time {
        return Err(format!(
            "two clip times, {:?} and {:?}",
            key.frames[0].time, key.frames[1].time
        ));
    }
    Ok(())
}

/// Whether `key` is drawn in `mode`.
fn drawn_in(key: &DrawKey, mode: DebugMode) -> Result<(), String> {
    if key.debug == mode {
        Ok(())
    } else {
        Err(format!("drawn in {:?}, not {mode:?}", key.debug))
    }
}

/// Whether, from `before` to `after` (projected, encoded only), nothing
/// was projected and `n` or more draws only encoded.
fn only_encoded(before: (u64, u64), after: (u64, u64), n: u64) -> Result<(), String> {
    if after.0 != before.0 {
        return Err(format!("{} projections", after.0 - before.0));
    }
    if after.1 < before.1 + n {
        return Err(format!("{} draws encoded only", after.1 - before.1));
    }
    Ok(())
}

/// Whether exactly one projection came from `before` to `after`.
fn one_projection(before: u64, after: u64) -> Result<(), String> {
    if after == before + 1 {
        Ok(())
    } else {
        Err(format!("{} projections", after.saturating_sub(before)))
    }
}

/// Whether `after`'s rig is newer than `before`'s.
fn newer_rig(before: &DrawKey, after: &DrawKey) -> Result<(), String> {
    if after.rig_rev > before.rig_rev {
        Ok(())
    } else {
        Err(format!("rig {} after {}", after.rig_rev, before.rig_rev))
    }
}

/// One `Edit::SetStitch` of the open project's media, through
/// `AppState::edit`.
fn set_stitch(h: &mut H, tune: Option<Tune>, gains: Option<Gains>) {
    let s = &mut h.state_mut().state;
    let media = s.reframe.doc.as_ref().unwrap().media().unwrap().id;
    assert!(s.edit(
        "Stitch",
        &[Edit::SetStitch {
            media,
            tune,
            gains,
            profile: None,
        }]
    ));
}

/// The window's pixels inside the viewer that aren't black.
fn lit(image: &RgbaImage, vp: &ViewportInPixels) -> usize {
    let (x0, y0) = (vp.left_px as u32, vp.top_px as u32);
    let mut n = 0;
    for y in 0..vp.height_px as u32 {
        for x in 0..vp.width_px as u32 {
            if px(image, x0 + x, y0 + y) != [0, 0, 0] {
                n += 1;
            }
        }
    }
    n
}

/// Whether `notices` hold no Lenses notice.
fn no_lenses_notice(notices: &Notices) -> Result<(), String> {
    match notices.get(&NoticeKind::Lenses) {
        None => Ok(()),
        Some(n) => Err(format!("a Lenses notice: {:?}", n.copy_text())),
    }
}

/// A copy of `s`'s notices with a Lenses notice of the test's own.
fn with_a_lenses_notice(s: &AppState) -> Notices {
    let mut copy = s.notices.clone();
    copy.push(Notice::new(
        NoticeKind::Lenses,
        Severity::Info,
        "The test's own Lenses notice",
    ));
    copy
}

/// The viewer's pair held to the still renderer (M3 plan 13.2; rung 5's
/// pass, amendment 10). `insv_small()` stitched and paused: the painted
/// key has two slots of one clip time, no debug mode and the doc's rig's
/// revision, and the window's viewer is within 1 LSB, every channel of
/// every pixel, of `StillRenderer::render_blurred` of the pair under the
/// key's view at the viewport's size.
///
/// The reference is the test's own: the two frames decoded from the
/// file by its own decoder at the key's pts, by track; the rig
/// `DualFisheye::rig` of `camera_source`'s answer on its own probe at
/// the lenses' sides; that source's gains at the frame's time. So it
/// holds the pass, the packing and the encode for the lens the default
/// view sees, block 1 on track 0's slot under that block's gain. No
/// pixel of this view blends (`Rig::weights` ahead is [0, 1], and the
/// test says so: rung 5's check that some pixel blends fails here), so the
/// other lens's slot and gain are held by
/// `the_viewer_matches_the_still_renderer_on_the_stitch_fixture` and
/// `the_viewer_follows_the_auto_gains_frame_by_frame`, which turn the
/// view onto the seam, and by the overview test's equirect. It doesn't
/// hold the rig's making: `DualFisheye::rig` is what `Doc::sync_rig`
/// calls. It is not the truth's picture: the bare file opens under the
/// table's row, whose binding and Euler convention aren't the ones synth
/// planted, and rung 5 on 11.5's fixture (unit (d)'s) holds that.
///
/// Then, in the same window: further passes only encode (control: a
/// set_stitch, which projects); a notice panel's arrival costs the
/// projections the note counts; the seam view's Weights and Difference
/// paint keys of modes 6 and 7, one projection each, and back at Off the
/// picture is the first again (control: the field left at Off, given to
/// the mode's check); last, a rig the packer refuses, planted in
/// `Doc::rig` under a higher revision, shows the lenses with the Rig
/// notice drawn once in the packer's words and the Lenses notice drawn
/// once saying the rig can't be built, the viewer not blank (control:
/// the doc's own rig planted the same way, stitched with neither
/// notice). Control of the first check: the reference with its lenses
/// swapped.
#[test]
fn the_viewers_pair_is_the_still_renderers_within_1_lsb() {
    let _t = timed("the_viewers_pair_is_the_still_renderers_within_1_lsb");
    let small = common::insv_small();
    let first = read(small);
    let source = first.source.clone().unwrap().expect("a source");
    let rig = source.rig(first.sides.unwrap()).unwrap();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, small);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);

    let s = &h.state().state;
    assert!(!s.raw_view());
    let key = common::last_drawn(&rs).expect("a painted key");
    one_clip_time(&key).unwrap();
    drawn_in(&key, DebugMode::Off).unwrap();
    assert_eq!(key.rig_rev, s.reframe.doc.as_ref().unwrap().rig_rev());
    let frames = lenses_at(small, &source, pts_of(&key));
    let gains = source.gains.at(key.frames[0].time);
    let image = h.render().unwrap();
    let vp = viewport(&h, image.width(), image.height());
    let size = (vp.width_px as u32, vp.height_px as u32);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    let want = stitched(
        &gpu,
        [&frames[0], &frames[1]],
        &rig,
        gains,
        &key.view,
        size,
        opts,
    );
    within_1_lsb(&image, &vp, &want).unwrap();
    let swapped = stitched(
        &gpu,
        [&frames[1], &frames[0]],
        &rig,
        gains,
        &key.view,
        size,
        opts,
    );
    must_fail(
        "the reference with its lenses swapped",
        within_1_lsb(&image, &vp, &swapped),
    );
    // The limit of the check: no pixel of the default view blends, so it
    // sees one lens (R12).
    must_fail(
        "the default view blends",
        some_blend(blended(&rig, &key.view, size)),
    );

    // Further passes only encode; a set_stitch projects.
    let before = common::draws(&rs);
    steps(&mut h, 10);
    only_encoded(before, common::draws(&rs), 10).unwrap();
    let before = common::draws(&rs);
    let feather = Tune {
        feather_deg: 3.0,
        ..source.tune
    };
    set_stitch(&mut h, Some(feather), None);
    steps(&mut h, 10);
    must_fail(
        "the draws across a set_stitch",
        only_encoded(before, common::draws(&rs), 10),
    );
    undo(&mut h);
    common::until_shown(&mut h, &rs);

    // A notice panel's arrival: the projections from the push until the
    // passes only encode again.
    let before = common::draws(&rs).0;
    h.state_mut().state.notices.push(Notice::new(
        NoticeKind::NoAudio,
        Severity::Info,
        "The test's own notice",
    ));
    common::until_shown(&mut h, &rs);
    let cost = common::draws(&rs).0 - before;
    eprintln!("a notice panel's arrival: {cost} projections of the pair");
    assert_eq!(cost, NOTICE_PANEL_PROJECTIONS);
    h.state_mut()
        .state
        .notices
        .retain(|k| *k != NoticeKind::NoAudio);
    common::until_shown(&mut h, &rs);

    // The seam view's modes.
    let off = common::last_drawn(&rs).unwrap();
    must_fail("the field left at Off", drawn_in(&off, DebugMode::Weights));
    let off_image = h.render().unwrap();
    for (view, mode) in [
        (SeamView::Weights, DebugMode::Weights),
        (SeamView::Difference, DebugMode::SeamDiff),
    ] {
        let before = common::draws(&rs).0;
        h.state_mut().state.reframe.stitch.seam = view;
        common::until_shown(&mut h, &rs);
        let key = common::last_drawn(&rs).unwrap();
        drawn_in(&key, mode).unwrap();
        one_projection(before, common::draws(&rs).0).unwrap();
        let image = h.render().unwrap();
        let vp = viewport(&h, image.width(), image.height());
        must_fail(
            "mode 6 or 7's picture as Off's",
            within_1_lsb(&image, &vp, &want),
        );
        assert_ne!(image, off_image, "{mode:?}");
    }
    h.state_mut().state.reframe.stitch.seam = SeamView::Off;
    common::until_shown(&mut h, &rs);
    drawn_in(&common::last_drawn(&rs).unwrap(), DebugMode::Off).unwrap();
    let image = h.render().unwrap();
    within_1_lsb(&image, &viewport(&h, image.width(), image.height()), &want).unwrap();
    // The stitch pass's times so far, as the overlay reads them: every
    // projection of this window until now was the pair's.
    let perf = h.state().state.player.as_ref().unwrap().perf();
    let (cpu, on_gpu) = (
        perf.summary(Stage::RenderCpu),
        perf.summary(Stage::RenderGpu),
    );
    eprintln!(
        "the stitched projection at {size:?}: render_cpu p50 {:?} p95 {:?} ms of {}, \
         render_gpu p50 {:?} p95 {:?} ms of {}",
        cpu.p50, cpu.p95, cpu.recorded, on_gpu.p50, on_gpu.p95, on_gpu.recorded
    );

    // A rig the packer refuses: both blocks reading one track.
    let (own, rev) = h.state().state.reframe.doc.as_ref().unwrap().rig.unwrap();
    let mut bad = own;
    bad.lenses[1].track = bad.lenses[0].track;
    let slot = SlotGeom { luma: (384, 384) };
    let words = spherecut_render::rig::pack(&bad, [slot; 2], gains)
        .unwrap_err()
        .to_string();
    h.state_mut().state.reframe.doc.as_mut().unwrap().rig = Some((bad, rev + 100));
    common::step_until(&mut h, WAIT, "the lenses shown", |a| {
        a.state.raw_view() && two_columns(&rs)
    });
    steps(&mut h, 3);
    let s = &h.state().state;
    assert!(s.raw_view());
    drawn_once(&h, &NoticeKind::Rig).unwrap();
    carries(s, &NoticeKind::Rig, &words).unwrap();
    // The Lenses notice says why the lenses show, as the builder's
    // refusal's does (R6).
    drawn_once(&h, &NoticeKind::Lenses).unwrap();
    carries(s, &NoticeKind::Lenses, "can't be built").unwrap();
    let image = h.render().unwrap();
    let vp = viewport(&h, image.width(), image.height());
    assert!(lit(&image, &vp) > 0, "a blank viewer");

    // Control: the doc's own rig, planted the same way.
    h.state_mut().state.reframe.doc.as_mut().unwrap().rig = Some((own, rev + 200));
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    let s = &h.state().state;
    assert_eq!(count(s, &NoticeKind::Rig), 0);
    must_fail(
        "the doc's own rig",
        carries(s, &NoticeKind::Lenses, "can't be built"),
    );
    assert!(s.stitched() && !s.raw_view());
    finish(h);
}

/// Whether `s`'s open is a locked pair of `tracks`, by place, shown
/// stitched, with no Lenses notice.
fn stitched_in(s: &AppState, tracks: [u32; 2]) -> Result<(), String> {
    let asked: Vec<Option<usize>> = s.snapshot.streams.iter().map(|st| st.asked).collect();
    let want = tracks.map(|t| Some(t as usize));
    if asked[..] != want[..] {
        return Err(format!("the lenses open as {asked:?}, not {want:?}"));
    }
    if !s.stitched() {
        return Err("not stitched".into());
    }
    no_lenses_notice(&s.notices)
}

/// Whether `s` shows its pair as its lenses, not stitched.
fn not_stitched(s: &AppState, rs: &egui_wgpu::RenderState) -> Result<(), String> {
    if s.stitched() {
        return Err("stitched".into());
    }
    as_lenses(s, rs)
}

/// A camera source that names its lenses in the other order (the
/// review's R2): `insv_small()`'s source with its tracks [1, 0] and the
/// media's video stream 1, which `validate` takes (the tracks differ and
/// the first is the video's), saved as a project and opened. The pair
/// opens in the source's order and stays so once the probe answers, is
/// stitched with no Lenses notice, and the window's viewer is within 1
/// LSB of the still renderer of the pair by the source's tracks through
/// the source's rig, so that each calibration block samples the lens its
/// track names. Then the same lenses opened by the player in the file's
/// order, as no open of the window's opens them, show as lenses, not
/// stitched: `AppState::stitched` holds the open's order to the
/// source's. Controls: the order check given the file's order; the
/// picture's check given the pair in the file's order through the same
/// rig (each block on the other lens); the lenses' check on the pair
/// stitched in the source's order.
#[test]
fn a_pair_named_in_the_other_order_is_stitched_in_that_order() {
    let _t = timed("a_pair_named_in_the_other_order_is_stitched_in_that_order");
    let small = common::insv_small();
    let first = read(small);
    let own = first.source.clone().unwrap().expect("a source");
    let sides = first.sides.unwrap();
    let other = DualFisheye {
        tracks: [own.tracks[1], own.tracks[0]],
        ..own.clone()
    };
    let rig = other.rig([sides[1], sides[0]]).unwrap();
    let (project, loaded) = saved("other-order", camera_media(small, &other));
    loaded.validate().unwrap();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, &project);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    steps(&mut h, 2);

    let s = &h.state().state;
    stitched_in(s, other.tracks).unwrap();
    must_fail(
        "the pair open in the source's order, judged by the file's",
        stitched_in(s, own.tracks),
    );
    let key = common::last_drawn(&rs).expect("a painted key");
    one_clip_time(&key).unwrap();
    let gains = other.gains.at(key.frames[0].time);
    let frames = lenses_at(small, &other, pts_of(&key));
    let image = h.render().unwrap();
    let vp = viewport(&h, image.width(), image.height());
    let size = (vp.width_px as u32, vp.height_px as u32);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    let want = stitched(
        &gpu,
        [&frames[0], &frames[1]],
        &rig,
        gains,
        &key.view,
        size,
        opts,
    );
    within_1_lsb(&image, &vp, &want).unwrap();
    let in_file_order = lenses_at(small, &own, pts_of(&key));
    let crossed = stitched(
        &gpu,
        [&in_file_order[0], &in_file_order[1]],
        &rig,
        gains,
        &key.view,
        size,
        opts,
    );
    let why = must_fail(
        "the pair in the file's order through the source's rig",
        within_1_lsb(&image, &vp, &crossed),
    );
    eprintln!("the pair in the file's order through the source's rig: {why}");
    let stitched_state = not_stitched(&h.state().state, &rs);

    // The same lenses opened by the player in the file's order.
    let path = media(&h.state().state).path.clone();
    h.state().state.player.as_ref().unwrap().open_locked(
        path,
        own.tracks.map(|t| t as usize),
        LockSpec::default(),
    );
    common::step_until(&mut h, WAIT, "the file's order open and drawn", |a| {
        let s = &a.state;
        let asked: Vec<Option<usize>> = s.snapshot.streams.iter().map(|st| st.asked).collect();
        asked[..] == own.tracks.map(|t| Some(t as usize))[..]
            && s.snapshot.lock.as_ref().map(|l| l.status) == Some(LockStatus::Locked)
            && two_columns(&rs)
    });
    not_stitched(&h.state().state, &rs).unwrap();
    must_fail("the pair stitched in the source's order", stitched_state);
    finish(h);
}

/// What a notice panel's arrival costs a stitched pair, in projections,
/// from the push until the passes only encode again, each a stitch pass:
/// measured, not a bound. One, the one the new size needs; PROGRESS.md's
/// note counts one more for a layout change, which the notice panel
/// doesn't take.
const NOTICE_PANEL_PROJECTIONS: u64 = 1;

/// View ▸ Raw lenses clicked in the menu, as a user clicks it, and the
/// pointer, which the window's image shows, moved off the picture to the
/// menu bar's empty end.
fn click_raw_lenses(h: &mut H) {
    h.get_by_label("View").click();
    h.step();
    h.step();
    h.get_by_label("Raw lenses").click();
    h.step();
    h.key_press(Key::Escape);
    h.hover_at(egui::pos2(700.0, 10.0));
    h.step();
}

/// Whether `s` shows the pair as its lenses, in two columns, with both
/// drawn.
fn as_lenses(s: &AppState, rs: &egui_wgpu::RenderState) -> Result<(), String> {
    if !s.raw_view() {
        return Err("not the raw view".into());
    }
    if s.columns() != 2 || !two_columns(rs) {
        return Err(format!("{} columns, {:?} drawn", s.columns(), raw_last(rs)));
    }
    Ok(())
}

/// The circles' points for each raw column, in the window's pixels: the
/// points `lens_circles` gives the lens that column shows, its track's
/// block's, scaled from its slot's pixels to the column's picture.
fn circle_points(rig: &Rig, shown: &[RawShown], slot: (u32, u32), swap: bool) -> [Vec<DVec2>; 2] {
    [0, 1].map(|column| {
        let block = (0..2)
            .find(|b| rig.lenses[*b].track == column)
            .expect("a block for each track");
        let block = if swap { 1 - block } else { block };
        let s = &shown[column];
        let scale = DVec2::new(
            f64::from(s.size.0) / f64::from(slot.0),
            f64::from(s.size.1) / f64::from(slot.1),
        );
        viewer::lens_circles(rig, block)
            .into_iter()
            .flatten()
            .map(|p| p * scale)
            .collect()
    })
}

/// Whether each raw column's picture in the window's `image` is its
/// track's flat picture, `flats[column]`, but within 2 px of
/// `points[column]` (column pixels), and differs from it at most of
/// those points.
fn circled(
    image: &RgbaImage,
    vp: &ViewportInPixels,
    shown: &[RawShown],
    flats: &[Image; 2],
    points: &[Vec<DVec2>; 2],
) -> Result<(), String> {
    for column in 0..2 {
        let s = &shown[column];
        let (w, ht) = s.size;
        let at = |x: u32, y: u32| {
            px(
                image,
                vp.left_px as u32 + s.origin[0] + x,
                vp.top_px as u32 + s.origin[1] + y,
            )
        };
        // The pixels within 2 px of a point.
        let mut near_points = vec![false; (w * ht) as usize];
        for p in &points[column] {
            for dy in -3i64..=3 {
                for dx in -3i64..=3 {
                    let (x, y) = (p.x.floor() as i64 + dx, p.y.floor() as i64 + dy);
                    if x < 0 || y < 0 || x >= i64::from(w) || y >= i64::from(ht) {
                        continue;
                    }
                    let centre = DVec2::new(x as f64 + 0.5, y as f64 + 0.5);
                    if centre.distance(*p) <= 2.0 {
                        near_points[(y as u32 * w + x as u32) as usize] = true;
                    }
                }
            }
        }
        let mut off = 0usize;
        let mut first = None;
        for y in 0..ht {
            for x in 0..w {
                if near_points[(y * w + x) as usize] {
                    continue;
                }
                let (got, want) = (at(x, y), still_px(&flats[column], x, y));
                if got != want {
                    off += 1;
                    first.get_or_insert((x, y, got, want));
                }
            }
        }
        if let Some(f) = first {
            return Err(format!(
                "column {column}: {off} pixels clear of the circles differ, the first {f:?}"
            ));
        }
        let inside: Vec<&DVec2> = points[column]
            .iter()
            .filter(|p| p.x >= 0.0 && p.y >= 0.0 && p.x < f64::from(w) && p.y < f64::from(ht))
            .collect();
        let differ = inside
            .iter()
            .filter(|p| {
                let (x, y) = (p.x as u32, p.y as u32);
                at(x, y) != still_px(&flats[column], x, y)
            })
            .count();
        if inside.is_empty() || differ * 2 <= inside.len() {
            return Err(format!(
                "column {column}: {differ} of {} points differ from the flat picture",
                inside.len()
            ));
        }
    }
    Ok(())
}

/// A tune or a gain edited redraws (M3 plan 13.2): on `insv_small()`
/// stitched and paused, one set_stitch with a tune gives exactly one
/// more projection and a newer rig in the painted key, and the passes
/// after only encode (control: no edit, over the same wait, given to both
/// checks); one with
/// gains alone, Fixed at 0.9 on the block the view looks into and 1 on
/// the other (the view's field doesn't reach the seam), shows the still
/// renderer's picture under those gains within 1 LSB, by the first
/// test's reference (control: the reference at gains of 1).
///
/// Then View ▸ Raw lenses, clicked: the lenses in two columns, the
/// project, its keys and the rig as they were, and no Lenses notice; each
/// column is its track's flat picture but within 2 px of the points
/// `viewer::lens_circles` gives its lens, and differs from it at most of
/// them; a set_stitch made under Raw lenses moves them, the picture
/// following the new rig's; clicked again, the pair is stitched.
/// Controls: the other block's points given to the circles' check; the
/// lenses' check made before the click; the "no Lenses notice" check
/// given a copy of the notices with a Lenses notice pushed.
#[test]
fn a_changed_tune_or_gain_redraws_and_raw_lenses_shows_the_circles() {
    let _t = timed("a_changed_tune_or_gain_redraws_and_raw_lenses_shows_the_circles");
    let small = common::insv_small();
    let first = read(small);
    let source = first.source.clone().unwrap().expect("a source");
    let sides = first.sides.unwrap();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, small);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);

    // A tune.
    let key0 = common::last_drawn(&rs).unwrap();
    let p0 = common::draws(&rs).0;
    let tune = Tune {
        feather_deg: 3.0,
        ..source.tune
    };
    set_stitch(&mut h, Some(tune), None);
    common::until_shown(&mut h, &rs);
    let key1 = common::last_drawn(&rs).unwrap();
    one_projection(p0, common::draws(&rs).0).unwrap();
    newer_rig(&key0, &key1).unwrap();
    let before = common::draws(&rs);
    steps(&mut h, 10);
    only_encoded(before, common::draws(&rs), 10).unwrap();
    // Control: the same wait with no edit made.
    let p1 = common::draws(&rs).0;
    common::until_shown(&mut h, &rs);
    must_fail(
        "no edit's projections",
        one_projection(p1, common::draws(&rs).0),
    );
    must_fail(
        "no edit's rig",
        newer_rig(&key1, &common::last_drawn(&rs).unwrap()),
    );

    // Gains alone: 0.9 on the block the view looks into, 1 on the other.
    let tuned = DualFisheye {
        tune,
        ..source.clone()
    };
    let rig = tuned.rig(sides).unwrap();
    let ahead = key1.view.orientation * DVec3::NEG_Z;
    let seen = usize::from(rig.weights(ahead, [0.0; 2])[0] < 0.5);
    let mut rgb = [[1.0; 3]; 2];
    rgb[seen] = [0.9; 3];
    let fixed = Gains::Fixed { rgb };
    set_stitch(&mut h, None, Some(fixed.clone()));
    common::until_shown(&mut h, &rs);
    let key = common::last_drawn(&rs).unwrap();
    one_clip_time(&key).unwrap();
    let frames = lenses_at(small, &source, pts_of(&key));
    let image = h.render().unwrap();
    let vp = viewport(&h, image.width(), image.height());
    let size = (vp.width_px as u32, vp.height_px as u32);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    let lenses = [&*frames[0], &*frames[1]];
    let want = stitched(
        &gpu,
        lenses,
        &rig,
        fixed.at(key.frames[0].time),
        &key.view,
        size,
        opts,
    );
    within_1_lsb(&image, &vp, &want).unwrap();
    let ones = stitched(&gpu, lenses, &rig, [[1.0; 3]; 2], &key.view, size, opts);
    must_fail(
        "the reference at gains of 1",
        within_1_lsb(&image, &vp, &ones),
    );

    // View ▸ Raw lenses.
    must_fail(
        "the lenses' check before the click",
        as_lenses(&h.state().state, &rs),
    );
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    let (project, rig_before) = (doc.project.clone(), doc.rig);
    click_raw_lenses(&mut h);
    common::step_until(&mut h, WAIT, "the lenses drawn", |a| {
        a.state.raw_view() && two_columns(&rs)
    });
    steps(&mut h, 3);
    let s = &h.state().state;
    as_lenses(s, &rs).unwrap();
    assert!(s.raw_lenses);
    let doc = s.reframe.doc.as_ref().unwrap();
    assert!(doc.project == project, "the project changed");
    assert_eq!(doc.rig, rig_before);
    no_lenses_notice(&s.notices).unwrap();
    must_fail(
        "the notices with a Lenses notice pushed",
        no_lenses_notice(&with_a_lenses_notice(s)),
    );

    // Each column's circles.
    let circles_shown = |h: &mut H, rig: &Rig| {
        let image = h.render().unwrap();
        let vp = viewport(h, image.width(), image.height());
        let shown: Vec<RawShown> = raw_last(&rs).into_iter().map(Option::unwrap).collect();
        let frames = lenses_at(small, &source, [0, 1].map(|c| shown[c].key.frame.pts));
        let flats = [0, 1].map(|c| flat(&gpu, &frames[c], shown[c].size, shown[c].key.filter));
        let slot = VideoPlanes::size(&*frames[0]);
        let mine = circle_points(rig, &shown, slot, false);
        let others = circle_points(rig, &shown, slot, true);
        (
            circled(&image, &vp, &shown, &flats, &mine),
            circled(&image, &vp, &shown, &flats, &others),
        )
    };
    let rig_now = h.state().state.reframe.doc.as_ref().unwrap().rig.unwrap().0;
    let (mine, others) = circles_shown(&mut h, &rig_now);
    mine.unwrap();
    must_fail("the other block's points", others);

    // A set_stitch under Raw lenses moves them.
    let mut moved = tune;
    moved.lenses[0].centre_px = [24.0, 0.0];
    set_stitch(&mut h, Some(moved), None);
    steps(&mut h, 5);
    let s = &h.state().state;
    as_lenses(s, &rs).unwrap();
    let rig_moved = s.reframe.doc.as_ref().unwrap().rig.unwrap().0;
    assert_ne!(
        viewer::lens_circles(&rig_moved, 0),
        viewer::lens_circles(&rig_now, 0)
    );
    let (mine, _) = circles_shown(&mut h, &rig_moved);
    mine.unwrap();
    let (before_move, _) = circles_shown(&mut h, &rig_now);
    must_fail("the circles from before the set_stitch", before_move);

    // Clicked again: stitched.
    click_raw_lenses(&mut h);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    let s = &h.state().state;
    assert!(!s.raw_lenses && !s.raw_view());
    finish(h);
}

/// The Sphere pane brought up in its tabs.
fn show_sphere(h: &mut H) {
    h.state_mut()
        .tree
        .make_active(|_, tile| matches!(tile, Tile::Pane(Pane::Sphere)));
    steps(h, 2);
}

/// The side column made narrow by a drag of its edge, the tiles'
/// divider between it and the viewer, `by` points to the right.
fn narrow_the_side(h: &mut H, by: f32) {
    let viewer = h.state().state.viewer_rect.expect("the viewer laid out");
    // The divider lies in the gap past the viewer's pane, which
    // `pixel_rect` keeps a pixel inside.
    let from = egui::pos2(viewer.right() + 2.0, viewer.center().y);
    h.drag_at(from);
    h.step();
    for k in 1..=8 {
        h.hover_at(from + egui::vec2(by * k as f32 / 8.0, 0.0));
        h.step();
    }
    h.drop_at(from + egui::vec2(by, 0.0));
    steps(h, 3);
}

/// How many of a Weights still's pixels, at `Depth::Linear`, neither
/// lens covers: both weights 0.
fn uncovered(still: &Image) -> usize {
    let Pixels::LinearF32(v) = &still.pixels else {
        panic!("a linear still")
    };
    v.as_chunks::<3>()
        .0
        .iter()
        .filter(|w| w[0] == 0.0 && w[2] == 0.0)
        .count()
}

/// Whether no pixel of a Weights still is uncovered.
fn all_covered(still: &Image) -> Result<(), String> {
    match uncovered(still) {
        0 => Ok(()),
        n => Err(format!(
            "{n} of {}x{} pixels uncovered",
            still.width, still.height
        )),
    }
}

/// Whether the overview's target is 160 px wide or more.
fn wide_enough(t: &Texels) -> Result<(), String> {
    if t.width >= 160 {
        Ok(())
    } else {
        Err(format!("{}x{}", t.width, t.height))
    }
}

/// Whether the overview's linear `target`, taken to 8-bit codes through
/// the sRGB OETF, is within 1 LSB of the 8-bit `want`.
fn codes_within_1_lsb(target: &Texels, want: &Image) -> Result<(), String> {
    if (target.width, target.height) != (want.width, want.height) {
        return Err(format!(
            "a {}x{} target, a {}x{} still",
            target.width, target.height, want.width, want.height
        ));
    }
    let values = target.f16_values();
    let code = |v: f32| (srgb_oetf(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
    let mut off = 0usize;
    let mut first = None;
    for y in 0..target.height {
        for x in 0..target.width {
            let i = ((y * target.width + x) * 4) as usize;
            let got = [code(values[i]), code(values[i + 1]), code(values[i + 2])];
            let want = still_px(want, x, y);
            if !near(got, want) {
                off += 1;
                first.get_or_insert((x, y, got, want));
            }
        }
    }
    match first {
        None => Ok(()),
        Some(f) => Err(format!("{off} texels more than 1 LSB off, the first {f:?}")),
    }
}

/// Whether the window's `image` differs from the thumbnail's own
/// picture, `still` at the thumbnail's pixels from `origin`, at every
/// one of `points` (the image's pixels).
fn differs_at(
    image: &RgbaImage,
    still: &Image,
    origin: [i64; 2],
    points: &[[i64; 2]],
) -> Result<(), String> {
    if points.is_empty() {
        return Err("no points".into());
    }
    for p in points {
        let (x, y) = (p[0] - origin[0], p[1] - origin[1]);
        let (got, want) = (
            px(image, p[0] as u32, p[1] as u32),
            still_px(still, x as u32, y as u32),
        );
        if near(got, want) {
            return Err(format!("{p:?} is the picture's {want:?}"));
        }
    }
    Ok(())
}

/// The stitched overview (M3 plan 13.2; amendment 5): on `insv_small()`
/// stitched, with the Sphere pane made narrower than 160 physical pixels
/// by a drag of the side column's edge, the overview's target is 160 px
/// wide or more, clipped by the pane; its values, taken to 8-bit codes
/// through the sRGB OETF, are within 1 LSB of the still renderer's
/// equirect of the pair at that size; no pixel of that size is
/// uncovered, counted on a Weights still at `Depth::Linear`; and the
/// window's thumbnail differs from that picture inside the band
/// `overview::rig_marks` gives, where it is shaded, and equals it clear
/// of the band, the axes' marks, the footprint and the path. Controls:
/// the same count at 128 px wide, which finds uncovered pixels; the grid
/// clip opened in the same pane, whose thumbnail keeps the pane's width,
/// under 160 px; points round a lens's own axis given to the band's
/// check.
#[test]
fn the_overview_draws_the_stitched_equirect_at_160_px_or_more() {
    let _t = timed("the_overview_draws_the_stitched_equirect_at_160_px_or_more");
    let small = common::insv_small();
    let grid = common::grid_clip();
    let first = read(small);
    let source = first.source.clone().unwrap().expect("a source");
    let rig = source.rig(first.sides.unwrap()).unwrap();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, small);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    show_sphere(&mut h);
    let wide = h.state().state.reframe.overview.rect.expect("drawn");
    narrow_the_side(&mut h, wide.width() - 130.0);
    common::until_shown(&mut h, &rs);
    common::step_until(&mut h, WAIT, "the overview drawn", |_| {
        overview_last(&rs).is_some()
    });
    steps(&mut h, 2);
    let ppp = h.ctx.pixels_per_point();
    let rect = h.state().state.reframe.overview.rect.unwrap();
    let tiles = &h.state().tree.tiles;
    let pane = tiles.find_pane(&Pane::Sphere).and_then(|id| tiles.rect(id));
    let pane = pane.expect("the Sphere pane laid out");
    let image = h.render().unwrap();
    assert!(
        pane.width() * ppp < 160.0,
        "the Sphere pane is {} px wide",
        pane.width() * ppp
    );

    let target = read_overview(&rs).expect("the overview drawn");
    wide_enough(&target).unwrap();
    let (key, size) = overview_last(&rs).unwrap();
    assert_eq!(size, (target.width, target.height));
    eprintln!(
        "the overview's target {}x{} in a pane {} px wide",
        size.0,
        size.1,
        pane.width() * ppp
    );
    one_clip_time(&key).unwrap();
    let frames = lenses_at(small, &source, pts_of(&key));
    let lenses = [&*frames[0], &*frames[1]];
    let gains = source.gains.at(key.frames[0].time);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    let view = ViewParams::equirect(DQuat::IDENTITY);
    let want = stitched(&gpu, lenses, &rig, gains, &view, size, opts);
    codes_within_1_lsb(&target, &want).unwrap();
    let weights = StillOptions {
        debug: DebugMode::Weights,
        depth: Depth::Linear,
        ..opts
    };
    all_covered(&stitched(&gpu, lenses, &rig, gains, &view, size, weights)).unwrap();
    let small_still = stitched(&gpu, lenses, &rig, gains, &view, (128, 64), weights);
    must_fail("a 128 px still's cover", all_covered(&small_still));
    let at_160 = stitched(&gpu, lenses, &rig, gains, &view, (160, 80), weights);
    for still in [&small_still, &at_160] {
        let n = uncovered(still);
        let all = (still.width * still.height) as f64;
        eprintln!(
            "uncovered at {}x{}: {n} pixels, {:.2} %",
            still.width,
            still.height,
            100.0 * n as f64 / all
        );
    }

    // The window's thumbnail: shaded in the band, the picture clear of
    // it. Only the pane's part of it shows.
    let origin = [
        (rect.left() * ppp).round() as i64,
        (rect.top() * ppp).round() as i64,
    ];
    let pane_right = (pane.right() * ppp).floor() as i64;
    let visible = |p: [i64; 2]| {
        p[0] >= origin[0] + 2
            && p[1] >= origin[1] + 2
            && p[0] < pane_right - 2
            && p[0] < origin[0] + i64::from(size.0) - 2
            && p[1] < origin[1] + i64::from(size.1) - 2
    };
    let on_image = |d: DVec3| {
        let p = overview::to_thumb(rect, d);
        [(p.x * ppp).floor() as i64, (p.y * ppp).floor() as i64]
    };
    let marks = overview::rig_marks(&rig);
    let band: Vec<[i64; 2]> = marks
        .band
        .iter()
        .map(|[a, z]| on_image(DQuat::from_rotation_arc(*a, *z).slerp(DQuat::IDENTITY, 0.5) * *a))
        .filter(|p| visible(*p))
        .collect();
    assert!(band.len() > 10, "{} band points show", band.len());
    differs_at(&image, &want, origin, &band).unwrap();
    // Clear of the band (12° or more from either edge), of the axes'
    // marks, of the footprint and the path.
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    let s = &h.state().state;
    let drawn: Vec<[i64; 2]> =
        overview::footprint(&ViewParams::new(s.view.q, s.view.lens), doc.output().size())
            .into_iter()
            .chain(overview::path(doc))
            .chain(marks.axes)
            .chain(std::iter::once(s.view.q * DVec3::NEG_Z))
            .map(on_image)
            .collect();
    let mut clear = Vec::new();
    for y in (origin[1] + 2..origin[1] + i64::from(size.1) - 2).step_by(3) {
        for x in (origin[0] + 2..origin[0] + i64::from(size.0) - 2).step_by(3) {
            let p = [x, y];
            if !visible(p) {
                continue;
            }
            let pos = egui::pos2((x as f32 + 0.5) / ppp, (y as f32 + 0.5) / ppp);
            let d = overview::from_thumb(rect, pos);
            let off_seam = (0..2).all(|b| {
                let theta = rig.ray(b, d).angle_between(DVec3::Z);
                (theta - rig.band_centre(b)).abs() > 12f64.to_radians()
            });
            let off_marks = drawn
                .iter()
                .all(|q| ((q[0] - x).pow(2) + (q[1] - y).pow(2)) > 12 * 12);
            if off_seam && off_marks {
                clear.push(p);
            }
        }
    }
    assert!(clear.len() > 50, "{} clear points", clear.len());
    for p in &clear {
        let (got, want) = (
            px(&image, p[0] as u32, p[1] as u32),
            still_px(&want, (p[0] - origin[0]) as u32, (p[1] - origin[1]) as u32),
        );
        assert!(
            near(got, want),
            "{p:?}: {got:?} where the picture is {want:?}"
        );
    }
    let round_axis: Vec<[i64; 2]> = (0..36)
        .map(|k| {
            let axis = marks.axes[0];
            let side = axis.any_orthonormal_vector();
            let off = DQuat::from_axis_angle(side, 30f64.to_radians()) * axis;
            DQuat::from_axis_angle(axis, f64::from(k) * 10f64.to_radians()) * off
        })
        .map(on_image)
        .filter(|p| visible(*p))
        .collect();
    must_fail(
        "points round a lens's own axis",
        differs_at(&image, &want, origin, &round_axis),
    );

    // Control: the grid clip's thumbnail in the same pane.
    open_next(&mut h, grid);
    common::until_shown(&mut h, &rs);
    common::step_until(&mut h, WAIT, "the grid's overview", |a| {
        a.state.snapshot.path.as_deref() == Some(grid)
            && overview_last(&rs).is_some_and(|(k, _)| k.rig_rev == 0)
    });
    steps(&mut h, 2);
    let grid = read_overview(&rs).expect("the grid's overview");
    must_fail("the grid clip's thumbnail", wide_enough(&grid));
    finish(h);
}

/// The field the open's lock was refused on, from the snapshot.
fn refused_on(s: &AppState) -> Option<&'static str> {
    match s.snapshot.lock.as_ref()?.status {
        LockStatus::Refused { field } => Some(field),
        _ => None,
    }
}

/// Step until `path` is open, its lock refused, its project made, its
/// lock's notice up and both lenses drawn.
fn until_refused(h: &mut H, rs: &egui_wgpu::RenderState, path: &Path) {
    common::step_until(h, WAIT, &format!("{} refused", path.display()), |a| {
        let s = &a.state;
        s.snapshot.path.as_deref() == Some(path)
            && refused_on(s).is_some()
            && !s.reframe.pending()
            && s.reframe.doc.is_some()
            && s.notices.get(&NoticeKind::LockRefused).is_some()
            && two_columns(rs)
    });
}

/// Whether `h` shows `path`'s refused lock as it should: the lock notice
/// drawn once in `Notice::lock_refused`'s words for `field`, the lenses
/// in two columns, not stitched, the project kept, and no Lenses notice.
fn refusal_shown(
    h: &H,
    rs: &egui_wgpu::RenderState,
    path: &Path,
    field: &str,
) -> Result<(), String> {
    let s = &h.state().state;
    drawn_once(h, &NoticeKind::LockRefused)?;
    let want = Notice::lock_refused(field).copy_text();
    match notice(s, &NoticeKind::LockRefused) {
        Some(t) if t == want => {}
        other => return Err(format!("{other:?}, not {want:?}")),
    }
    as_lenses(s, rs)?;
    if s.stitched() {
        return Err("stitched".into());
    }
    match s.reframe.doc.as_ref().and_then(Doc::media) {
        Some(m) if m.path == path => {}
        _ => return Err("its project isn't kept".into()),
    }
    no_lenses_notice(&s.notices)
}

/// Whether the export window, opened and closed again, shows `words`
/// with Start off, and its Start, clicked while off, starts nothing.
fn export_refuses(h: &mut H, words: &str) -> Result<(), String> {
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    h.step();
    assert!(h.state().state.export.open);
    let shown = h.query_by_label(words).is_some();
    let start = h.get_by_label("Start");
    let off = start.accesskit_node().is_disabled();
    if off {
        start.click();
        h.step();
    }
    let ran = h.state().state.export.running();
    h.get_by_label("Close").click();
    h.step();
    match (shown, off, ran) {
        (true, true, false) => Ok(()),
        _ => Err(format!(
            "the words shown {shown}, Start off {off}, ran {ran}"
        )),
    }
}

/// Each refused lock says why and shows the lenses (M3 plan section 9;
/// amendment 6): `insv_fault`'s StartPtsDiffer, StssDiffer and
/// RateDiffer files, in turn in one window, each the LockRefused notice
/// drawn once in `Notice::lock_refused`'s words for the field the
/// snapshot says it was refused on, three different fields; the lenses
/// in two columns, not stitched, the project kept, and no Lenses notice,
/// which neither unit (a)'s code raises for a camera's pair on its way to
/// stitched nor this unit's for a refused lock. The export window shows
/// the export's refusal of the pair in its words for that field
/// (`Refusal::LensesDontLock`, the M3.11 review's R1) with Start off, and
/// Start starts nothing. Controls: `insv_small()` opened in the same
/// window, stitched with no lock notice, given to both checks (its export
/// window shows no refusal, Start on); the "no Lenses notice" check given
/// a copy of the notices with a Lenses notice of the test's own pushed.
#[test]
fn each_lock_refusal_says_why_and_shows_the_lenses() {
    let _t = timed("each_lock_refusal_says_why_and_shows_the_lenses");
    let files = [
        InsvFault::StartPtsDiffer,
        InsvFault::StssDiffer,
        InsvFault::RateDiffer,
    ]
    .map(common::insv_fault);
    let small = common::insv_small();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, &files[0]);
    let mut fields = Vec::new();
    for (i, path) in files.iter().enumerate() {
        if i > 0 {
            open_next(&mut h, path);
        }
        until_refused(&mut h, &rs, path);
        steps(&mut h, 2);
        let field = refused_on(&h.state().state).unwrap();
        eprintln!("{}: refused on {field:?}", path.display());
        refusal_shown(&h, &rs, path, field).unwrap();
        let words = Refusal::LensesDontLock { field }.message(path);
        export_refuses(&mut h, &words).unwrap();
        eprintln!("the export window: {words}");
        fields.push(field);
    }
    let mut distinct = fields.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(distinct.len(), 3, "{fields:?}");
    must_fail(
        "the notices with a Lenses notice pushed",
        no_lenses_notice(&with_a_lenses_notice(&h.state().state)),
    );

    // Control: insv_small() in the same window.
    open_next(&mut h, small);
    common::until_stitched(&mut h);
    steps(&mut h, 2);
    must_fail(
        "insv_small()'s refusal",
        refusal_shown(&h, &rs, small, fields[0]),
    );
    assert_eq!(count(&h.state().state, &NoticeKind::LockRefused), 0);
    let words = Refusal::LensesDontLock { field: fields[0] }.message(small);
    must_fail(
        "insv_small()'s export window",
        export_refuses(&mut h, &words),
    );
    startable(&mut h).unwrap();
    finish(h);
}

/// Whether `s` holds no lock notice, LockRefused or LensShort.
fn no_lock_notice(s: &AppState) -> Result<(), String> {
    for kind in [NoticeKind::LockRefused, NoticeKind::LensShort] {
        if let Some(t) = notice(s, &kind) {
            return Err(format!("{kind:?}: {t:?}"));
        }
    }
    Ok(())
}

/// The open pair's short lens and by how many frames, from its streams'
/// frame counts, as the player's `settle_lock` finds them.
fn short_of(s: &AppState) -> Option<(usize, u64)> {
    let count = |k: usize| s.streams.get(k)?.as_ref()?.frame_count;
    let (a, b) = (count(0)?, count(1)?);
    match a.cmp(&b) {
        std::cmp::Ordering::Greater => Some((1, a - b)),
        std::cmp::Ordering::Less => Some((0, b - a)),
        std::cmp::Ordering::Equal => None,
    }
}

/// Step until a pass has read the player's status itself, not the copy
/// from before (`PlayerSnapshot.fresh`): a lock event handed over then is
/// judged at once.
fn until_fresh(h: &mut H) {
    until(h, "a fresh snapshot", |s| s.snapshot.fresh);
}

/// The notices of `kind` taken down.
fn take_down(h: &mut H, kind: NoticeKind) {
    h.state_mut().state.notices.retain(|k| *k != kind);
}

/// `e` handed over on the copy from before: the snapshot as a pass that
/// found the player's status locked has it (`PlayerSnapshot.fresh`
/// false), its lock and streams as the last read left them.
fn hand_over_stale(h: &mut H, e: PlayerEvent) {
    let s = &mut h.state_mut().state;
    s.snapshot.fresh = false;
    s.event(e);
}

/// A last file's lock events don't land on the next (the Known issue of
/// D36's late events): an event carries no open's identity, so the app
/// judges a lock event by a fresh snapshot of the open it came under, at
/// once or, when it came with the copy from before, on the first pass
/// that reads the status itself: a LockRefused is taken while that
/// snapshot shows the open refused on that field, a LensShort while its
/// streams' frame counts give that stream that many fewer, and an event
/// held across another open is dropped. In one window:
/// `LensOneFrameShort`'s pair, then `StartPtsDiffer`'s, then the grid
/// clip, with no lock notice on the grid; their events handed over again
/// after the grid's open raise none, on a fresh snapshot and on the copy
/// from before, which after the grid's open holds no lock. Controls: each
/// event handed over while its own pair is open, its own notice taken
/// down first, raises it again, the refusal on the copy from before too
/// once a pass has read the status; and the gap the rule leaves, two
/// pairs opened one after the other that refuse on one field (the second
/// `StartPtsDiffer` open), where the first's event, handed over on the
/// second's, raises a notice the rule can't tell from the second's own:
/// it must fail the "no lock notice" check.
#[test]
fn a_last_files_lock_events_dont_land_on_the_next_file() {
    let _t = timed("a_last_files_lock_events_dont_land_on_the_next_file");
    let short = common::insv_fault(InsvFault::LensOneFrameShort);
    let start = common::insv_fault(InsvFault::StartPtsDiffer);
    let grid = common::grid_clip();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, &short);

    // The short lens's pair, and its event handed over again.
    common::until_stitched(&mut h);
    until(&mut h, "the short lens said", |s| {
        s.notices.get(&NoticeKind::LensShort).is_some()
    });
    let (stream, frames) = short_of(&h.state().state).expect("a short lens");
    let lens_short = PlayerEvent::LensShort { stream, frames };
    until_fresh(&mut h);
    take_down(&mut h, NoticeKind::LensShort);
    h.state_mut().state.event(lens_short.clone());
    must_fail("its own pair's LensShort", no_lock_notice(&h.state().state));

    // The refused pair, and its event handed over again, on a fresh
    // snapshot and on the copy from before.
    open_next(&mut h, &start);
    until_refused(&mut h, &rs, &start);
    let field = refused_on(&h.state().state).unwrap();
    let refused = PlayerEvent::LockRefused { field };
    until_fresh(&mut h);
    take_down(&mut h, NoticeKind::LockRefused);
    no_lock_notice(&h.state().state).unwrap();
    h.state_mut().state.event(refused.clone());
    must_fail(
        "its own pair's LockRefused",
        no_lock_notice(&h.state().state),
    );
    take_down(&mut h, NoticeKind::LockRefused);
    hand_over_stale(&mut h, refused.clone());
    until_fresh(&mut h);
    must_fail(
        "its own pair's LockRefused on the copy from before",
        no_lock_notice(&h.state().state),
    );

    // The grid clip: no lock notice, nor from either event handed over,
    // on a fresh snapshot or on the copy from before.
    open_next(&mut h, grid);
    common::until_shown(&mut h, &rs);
    no_lock_notice(&h.state().state).unwrap();
    until_fresh(&mut h);
    h.state_mut().state.event(refused.clone());
    h.state_mut().state.event(lens_short.clone());
    no_lock_notice(&h.state().state).unwrap();
    steps(&mut h, 2);
    no_lock_notice(&h.state().state).unwrap();
    hand_over_stale(&mut h, refused.clone());
    hand_over_stale(&mut h, lens_short);
    no_lock_notice(&h.state().state).unwrap();
    until_fresh(&mut h);
    no_lock_notice(&h.state().state).unwrap();

    // The gap: a second pair refused on the same field.
    open_next(&mut h, &start);
    until_refused(&mut h, &rs, &start);
    until_fresh(&mut h);
    take_down(&mut h, NoticeKind::LockRefused);
    no_lock_notice(&h.state().state).unwrap();
    h.state_mut().state.event(refused);
    must_fail(
        "the first pair's LockRefused on a second pair refused on its field",
        no_lock_notice(&h.state().state),
    );
    finish(h);
}

/// Whether `s`'s LensShort notice is up and says the short lens as
/// `name` with `frames`. Once on the window is [`drawn_once`]'s.
fn says_short(s: &AppState, name: &str, frames: u64) -> Result<(), String> {
    let t = notice(s, &NoticeKind::LensShort).ok_or("no LensShort notice is up")?;
    let fewer = format!("{frames} fewer frame");
    if t.contains(name) && t.contains(&fewer) {
        Ok(())
    } else {
        Err(format!("{t:?} doesn't name {name:?} with {fewer:?}"))
    }
}

/// A lens a frame short is said once (M3 plan section 9; amendment 6):
/// `LensOneFrameShort`'s pair locks and is stitched; once a pass has run
/// after, the LensShort notice is drawn once and names the lens by its
/// block's letter, its track and the count, the letter the block's whose
/// track is the short stream in a rig the test builds as the first test's
/// reference does; a second LensShort handed over adds no banner; Swap
/// lenses gives the short track to the other block, and the notice says
/// that block's letter until the swap is undone (the review's R31); one
/// read before the other lens's `Opened` raises it all the same (the two
/// workers' sends come in either order; the window's streams then lack
/// stream 0's info, the snapshot taken after the events doesn't); and
/// one read while the snapshot's lock isn't Locked raises none (R30). And
/// the span the player was given ends at the pair's end, the short lens's
/// last frame's end, not the clip's (P33). Controls: the once check with
/// a notice of another kind under the LensShort notice's title, a second
/// banner; the letter from before the swap, given to the notice after
/// it; the event read before `Opened` with stream 0's count gone from the
/// snapshot too, as the rule at a9cbe1a saw that race (its one view of
/// the counts, the window's streams, lacked it), which must raise none;
/// the event read before `Opened` under the Locked lock is the refused
/// lock's control; the notice's check and the span's on `insv_small()` in
/// the same window, whose span is the clip's own.
#[test]
fn a_short_lens_is_said_once() {
    let _t = timed("a_short_lens_is_said_once");
    let short = common::insv_fault(InsvFault::LensOneFrameShort);
    let small = common::insv_small();
    let first = read(&short);
    let source = first.source.clone().unwrap().expect("a source");
    let rig = source.rig(first.sides.unwrap()).unwrap();
    let infos = source.tracks.map(|t| stream_info(&short, t));
    let counts = infos
        .each_ref()
        .map(|i| i.frame_count.expect("counted frames"));
    let (stream, frames) = if counts[0] > counts[1] {
        (1, counts[0] - counts[1])
    } else {
        (0, counts[1] - counts[0])
    };
    assert!(frames > 0, "{counts:?}");
    let block = (0..2).find(|b| rig.lenses[*b].track == stream).unwrap();
    let name = format!("Lens {}, track {stream}", ["A", "B"][block]);
    let swapped = format!("Lens {}, track {stream}", ["A", "B"][1 - block]);
    let rate = infos[stream].frame_rate().expect("a constant rate");
    let pair_end = Time(
        rate.frame_duration()
            .0
            .checked_mul(Rational::new(counts[stream] as i64, 1).unwrap())
            .unwrap(),
    );
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, &short);
    common::until_stitched(&mut h);
    steps(&mut h, 2);
    let s = &h.state().state;
    says_short(s, &name, frames).unwrap();
    drawn_once(&h, &NoticeKind::LensShort).unwrap();
    let span = s.reframe.span().expect("a span");
    assert_eq!(
        span.end,
        pair_end,
        "the clip ends at {:?}",
        s.reframe.doc.as_ref().unwrap().clip().source.end
    );
    h.state_mut()
        .state
        .event(PlayerEvent::LensShort { stream, frames });
    steps(&mut h, 2);
    says_short(&h.state().state, &name, frames).unwrap();
    drawn_once(&h, &NoticeKind::LensShort).unwrap();

    // Control of the once check: a notice of another kind under the
    // LensShort notice's title, a second banner.
    let s = &h.state().state;
    let title = s.notices.get(&NoticeKind::LensShort).unwrap().what.clone();
    h.state_mut()
        .state
        .notices
        .push(Notice::new(NoticeKind::NoAudio, Severity::Info, title));
    steps(&mut h, 2);
    let why = must_fail(
        "a second banner under its title",
        drawn_once(&h, &NoticeKind::LensShort),
    );
    assert!(why.starts_with("2 widgets"), "{why}");
    take_down(&mut h, NoticeKind::NoAudio);

    // Swap lenses: the short track is the other block's, and the notice
    // says so; undone, the first letter again.
    let s = &mut h.state_mut().state;
    let edits = match &media(s).source {
        Source::DualFisheye(d) => source::swap_lenses(media(s).id, d),
        other => panic!("not a camera's source: {other:?}"),
    };
    assert!(s.edit(SWAP_LENSES, &edits));
    until(&mut h, "the short lens lettered again", |s| {
        says_short(s, &swapped, frames).is_ok()
    });
    steps(&mut h, 2);
    drawn_once(&h, &NoticeKind::LensShort).unwrap();
    must_fail(
        "the letter from before the swap",
        says_short(&h.state().state, &name, frames),
    );
    undo(&mut h);
    until(&mut h, "the first letter again", |s| {
        says_short(s, &name, frames).is_ok()
    });

    // Read before the other lens's `Opened`: the window's streams without
    // stream 0's info, the notice down, the snapshot as the tick took it.
    until_fresh(&mut h);
    take_down(&mut h, NoticeKind::LensShort);
    let s = &mut h.state_mut().state;
    let opened = s.streams[0].take();
    s.event(PlayerEvent::LensShort { stream, frames });
    let early = says_short(s, &name, frames);
    // Control: stream 0's count gone from the snapshot too.
    s.notices.retain(|k| *k != NoticeKind::LensShort);
    let counted = s.snapshot.streams[0].info.take();
    s.event(PlayerEvent::LensShort { stream, frames });
    let control = says_short(s, &name, frames);
    s.snapshot.streams[0].info = counted;
    s.streams[0] = opened;
    // Read while the snapshot's lock is refused, its counts as they are.
    s.notices.retain(|k| *k != NoticeKind::LensShort);
    let locked = s.snapshot.lock;
    assert_eq!(locked.map(|l| l.status), Some(LockStatus::Locked));
    if let Some(l) = &mut s.snapshot.lock {
        l.status = LockStatus::Refused {
            field: spherecut_playback::lock::field::OPEN,
        };
    }
    s.event(PlayerEvent::LensShort { stream, frames });
    let unlocked = says_short(s, &name, frames);
    s.snapshot.lock = locked;
    early.unwrap();
    must_fail("the counts without stream 0's", control);
    let why = must_fail("the lock refused", unlocked);
    assert!(why.starts_with("no LensShort"), "{why}");

    // Control: insv_small().
    open_next(&mut h, small);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    let s = &h.state().state;
    must_fail("insv_small()'s notice", says_short(s, &name, frames));
    let clip = s.reframe.doc.as_ref().unwrap().clip().source;
    assert_eq!(s.reframe.span().map(|sp| sp.end), Some(clip.end));
    finish(h);
}

/// Whether `key` is a pair's: two slots, or a rig's revision.
fn a_pairs(key: &DrawKey) -> bool {
    key.slots[0] != key.slots[1] || key.rig_rev != 0
}

/// Whether `s` says the slots' refusal: a LockRefused notice naming the
/// GPU's memory and the session.
fn says_slots(s: &AppState) -> Result<(), String> {
    let Some(t) = notice(s, &NoticeKind::LockRefused) else {
        return Err("no lock notice".into());
    };
    if t == Notice::lock_refused(spherecut_playback::lock::field::SLOTS).copy_text()
        && t.contains("GPU's memory")
        && t.contains("session")
    {
        Ok(())
    } else {
        Err(format!("{t:?} isn't the slots' words"))
    }
}

/// One pass given the pair on screen with lens 1's frame a frame later
/// than lens 0's, under the snapshot as the last tick left it, locked:
/// what a pass finds when the lock drops between the tick's snapshot and
/// `logic`'s present (the snapshot keeps the old lock while the status
/// is busy, where the present can already read it refused). `logic` is
/// skipped (`AppState::logic_ran`), so the pass draws the frames handed
/// to it. `control` sets `Controls::pair_of_two_times`, which takes
/// `pass_picture`'s guard out. Whether the key the pass gave the viewer
/// (`AppState::shown`) is no pair of two clip times: none, or a pair's of
/// one time.
fn a_pass_of_two_times(h: &mut H, control: bool) -> Result<(), String> {
    let s = &mut h.state_mut().state;
    s.controls.pair_of_two_times = control;
    let mut p = s
        .player
        .as_ref()
        .unwrap()
        .present(Instant::now())
        .expect("the pair on screen");
    let lens = p
        .frames
        .iter_mut()
        .find(|f| f.stream == 1)
        .expect("lens 1's frame");
    lens.frame.time = Time(
        lens.frame
            .time
            .0
            .checked_add(Rational::new(1, 30).unwrap())
            .unwrap(),
    );
    s.presented = Some(p);
    s.logic_ran = true;
    h.step();
    let s = &mut h.state_mut().state;
    s.controls.pair_of_two_times = false;
    assert!(s.stitched(), "the pass of two times isn't stitched");
    s.shown
        .as_ref()
        .filter(|k| a_pairs(k))
        .map_or(Ok(()), one_clip_time)
}

/// Whether a pass painted no pair newer than `before`, the pair's key
/// painted before it: none, or the same.
fn no_new_pair(before: &Option<DrawKey>, painted: &Option<DrawKey>) -> Result<(), String> {
    if painted.is_none() || painted == before {
        Ok(())
    } else {
        Err(format!("a new pair painted: {painted:?} after {before:?}"))
    }
}

/// A locked pair whose slots fall below the floor says so and never
/// draws a pair apart (M3 plan section 9; amendment 6's "slots"):
/// `insv_small()` stitched and paused, one pass handed the pair on
/// screen with its lenses a frame apart under the snapshot still locked
/// (`a_pass_of_two_times`) gives the viewer no pair of two clip times
/// (D67's guard in `pass_picture`); then playing, looping in to out, slot
/// allocations failed through `Player::fail_slot_allocations` until the
/// pair unlocks. At every step a painted key that is a pair's has two
/// frames of one clip time; the pass the refusal arrives in paints no
/// new pair, and after it the lenses show; the notice names the GPU's
/// memory and the session; SlotDropped's (or, with none spare,
/// GpuFailed's) notice is up beside it; and the file opened again shows
/// its lenses with the notice again at once. Controls: the pass of two
/// times with the guard taken out (`Controls::pair_of_two_times`), which
/// must give the viewer the pair apart; the run with no failure planted
/// given to the notice's check; a key of two clip times, built by the
/// test, given to the pair's check; the stitched pair's key, painted
/// after none, given to the refusal's pass's check.
#[test]
fn a_slots_refusal_says_so_and_never_draws_a_pair_apart() {
    let _t = timed("a_slots_refusal_says_so_and_never_draws_a_pair_apart");
    let small = common::insv_small();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, small);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    let pair = common::last_drawn(&rs).unwrap();
    assert!(a_pairs(&pair));
    // Paused: a pass given the pair a frame apart, the snapshot locked.
    a_pass_of_two_times(&mut h, false).unwrap();
    let why = must_fail(
        "the pass of two times with the guard taken out",
        a_pass_of_two_times(&mut h, true),
    );
    assert!(why.starts_with("two clip times"), "{why}");
    common::until_shown(&mut h, &rs);
    // Looping in to out, so that frames go on landing in slots however
    // long the run takes: the clip is a second long.
    h.state_mut().state.reframe.looping = true;
    h.state_mut().state.toggle_play();
    until(&mut h, "playing", |s| s.snapshot.playing);
    let mut pairs = 0;
    for _ in 0..10 {
        h.step();
        if let Some(key) = common::last_drawn(&rs).filter(a_pairs) {
            one_clip_time(&key).unwrap();
            pairs += 1;
        }
        common::pace(Duration::from_millis(5));
    }
    must_fail(
        "the run with no failure planted",
        says_slots(&h.state().state),
    );

    h.state()
        .state
        .player
        .as_ref()
        .unwrap()
        .fail_slot_allocations(3);
    let start = Instant::now();
    loop {
        let before = common::last_drawn(&rs).filter(a_pairs);
        h.step();
        let painted = common::last_drawn(&rs).filter(a_pairs);
        if let Some(key) = &painted {
            one_clip_time(key).unwrap();
            pairs += 1;
        }
        let s = &h.state().state;
        if s.notices.get(&NoticeKind::LockRefused).is_some() {
            no_new_pair(&before, &painted).unwrap();
            break;
        }
        assert!(start.elapsed() < WAIT, "no refusal within {WAIT:?}");
        common::pace(Duration::from_millis(5));
    }
    eprintln!("{pairs} pair draws checked, playing, before the refusal");
    must_fail(
        "the stitched pair painted on a pass with none before it",
        no_new_pair(&None, &Some(pair.clone())),
    );
    common::step_until(&mut h, WAIT, "the lenses drawn", |a| {
        assert!(
            a.state.raw_view(),
            "a pass after the refusal shows no lenses"
        );
        two_columns(&rs)
    });
    let s = &h.state().state;
    says_slots(s).unwrap();
    assert!(
        [NoticeKind::SlotDropped, NoticeKind::GpuFailed]
            .iter()
            .any(|k| s.notices.shown().iter().any(|n| n.kind == *k)),
        "no slot's notice: {:?}",
        texts(s)
    );
    assert!(!s.stitched());

    // The same file again: refused at once.
    open_next(&mut h, small);
    common::step_until(&mut h, WAIT, "the reopened lenses drawn", |a| {
        let s = &a.state;
        refused_on(s) == Some(spherecut_playback::lock::field::SLOTS)
            && s.notices.get(&NoticeKind::LockRefused).is_some()
            && !s.reframe.pending()
            && two_columns(&rs)
    });
    let s = &h.state().state;
    says_slots(s).unwrap();
    as_lenses(s, &rs).unwrap();

    // Control: a key of two clip times.
    let mut apart = pair.clone();
    apart.frames[1].time = Time(
        apart.frames[1]
            .time
            .0
            .checked_add(Rational::new(1, 30).unwrap())
            .unwrap(),
    );
    must_fail("a key of two clip times", one_clip_time(&apart));
    finish(h);
}

/// Whether every rect lies inside a window of `size` points.
fn inside(rects: &[egui::Rect], size: egui::Vec2) -> Result<(), String> {
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
    match rects.iter().find(|r| !window.contains_rect(**r)) {
        None => Ok(()),
        Some(r) => Err(format!("{r:?} outside {window:?}")),
    }
}

/// The lock's notices fit a 960 by 600 window (the window GNOME gives at
/// 125 %): with the "slots" refusal's, a short lens's and a dropped
/// slot's notices up, beside the machine's own (on lavapipe, the CPU
/// adapter's warning), each notice's Copy and Dismiss buttons lie inside
/// the window and the viewer keeps 200 points of height. Control: the
/// same rects judged against a 480 by 300 window.
#[test]
fn the_lock_notices_fit_a_960_by_600_window() {
    let _t = timed("the_lock_notices_fit_a_960_by_600_window");
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, common::grid_clip());
    common::until_shown(&mut h, &rs);
    let notices = &mut h.state_mut().state.notices;
    notices.push(Notice::lock_refused(spherecut_playback::lock::field::SLOTS));
    notices.push(Notice::lens_short("Lens A, track 1", 1));
    notices.push(Notice::slot_dropped(
        "the GPU is out of memory for a frame of 3840x1920",
        3,
        2,
    ));
    steps(&mut h, 3);
    let s = &h.state().state;
    let shown = s.notices.shown().len();
    for kind in [
        NoticeKind::LockRefused,
        NoticeKind::LensShort,
        NoticeKind::SlotDropped,
    ] {
        assert!(s.notices.get(&kind).is_some(), "{kind:?}: {:?}", texts(s));
    }
    eprintln!("{shown} notices up: {:?}", texts(s));
    let mut rects = Vec::new();
    for label in ["Copy", "Dismiss"] {
        let found: Vec<egui::Rect> = h.get_all_by_label(label).map(|n| n.rect()).collect();
        assert_eq!(found.len(), shown, "{label}: {found:?}");
        rects.extend(found);
    }
    inside(&rects, egui::vec2(960.0, 600.0)).unwrap();
    let viewer = h.state().state.viewer_rect.unwrap();
    eprintln!("the viewer {} points high", viewer.height());
    assert!(viewer.height() >= 200.0, "a viewer {viewer:?}");
    must_fail(
        "the rects judged against 480 by 300",
        inside(&rects, egui::vec2(480.0, 300.0)),
    );
    finish(h);
}

// Unit (d)'s: rung 5 on 11.5's fixture (M3 plan 4.2's ladder, 11.5,
// amendment 9), the Auto gains frame by frame, and rung 5's part of
// rung 7 on the hardware adapter.

/// 11.5's fixture, rung 3's file and its two projects, written once a
/// binary into a folder of its own off the window's thread, each project
/// saved beside the file; and the file's lens tracks as its own probe
/// names them.
struct Fixture {
    f: StitchFixture,
    fixed: PathBuf,
    auto: PathBuf,
    tracks: [usize; 2],
}

fn fixture() -> &'static Fixture {
    static FIXTURE: OnceLock<Fixture> = OnceLock::new();
    FIXTURE.get_or_init(|| {
        elsewhere(|| {
            let began = Instant::now();
            let dir = common::tmp().join("stitch-fixture");
            std::fs::create_dir_all(&dir).unwrap();
            let f = stitch_fixture(&dir).unwrap();
            let (fixed, auto) = (dir.join("fixed.spherecut"), dir.join("auto.spherecut"));
            file::save(&f.fixed, &fixed).unwrap();
            file::save(&f.auto, &auto).unwrap();
            let report = probe(&f.files.master).unwrap();
            let tracks = report.camera_file.lenses.expect("the file's lenses").tracks;
            eprintln!(
                "wrote the stitch fixture in {:.3} s",
                began.elapsed().as_secs_f64()
            );
            Fixture {
                f,
                fixed,
                auto,
                tracks,
            }
        })
    })
}

/// The test's own rig of the fixture under `tune` (11.5: "The test
/// builds the reference's Rig from these numbers through Rig::build,
/// never from the project"): synth's calibration and planted conventions
/// through the boundary, as synth's tests/project.rs builds its own.
fn truth_rig(f: &StitchFixture, planted: &Planted, tune: &Tune) -> Rig {
    sphere_rig(&rung::camera().cal, planted, tune, f.front_track, f.sides).unwrap()
}

/// The first orientation key's view turned `deg` in yaw, one undo step
/// through `AppState::edit`, as the Inspector's view fields edit it, and
/// waited on: the window's own path for a view.
fn turn(h: &mut H, deg: f64) {
    let (key, o) = {
        let doc = h.state().state.reframe.doc.as_ref().unwrap();
        let first = doc.clip().view.orientation.keys.first().expect("a key");
        let Orient::View(o) = first.value else {
            panic!("the first key is an aim");
        };
        (first.id, o)
    };
    let turned = spherecut_app::doc::with_angle(o, 0, o.ypr().yaw.to_degrees() + deg).unwrap();
    let edit = Edit::SetKey {
        key,
        at: None,
        value: Some(AnyValue::Orientation(Orient::View(turned))),
        ease: None,
        spin: None,
    };
    let before = done(&h.state().state);
    assert!(h.state_mut().state.edit("The test's turn", &[edit]));
    until(h, "the view turned", |s| done(s) == before + 1);
}

/// A picture of 8-bit RGB, row by row: the viewer's rect of the window,
/// or a still.
#[derive(Clone, PartialEq)]
struct Pic {
    size: (u32, u32),
    rgb: Vec<u8>,
}

impl std::fmt::Debug for Pic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "a {}x{} picture", self.size.0, self.size.1)
    }
}

impl Pic {
    fn of_still(still: &Image) -> Pic {
        let Pixels::Rgb8(v) = &still.pixels else {
            panic!("an 8-bit still")
        };
        Pic {
            size: (still.width, still.height),
            rgb: v.clone(),
        }
    }

    fn view(&self) -> compare::View<'_, u8> {
        compare::View::new(self.size.0 as usize, self.size.1 as usize, 3, &self.rgb)
    }

    /// Kept for Pat as a PNG at `name` under the binary's directory.
    fn keep(&self, name: &str) {
        let to = common::tmp().join("stills");
        std::fs::create_dir_all(&to).unwrap();
        image::RgbImage::from_raw(self.size.0, self.size.1, self.rgb.clone())
            .unwrap()
            .save(to.join(name))
            .unwrap();
        eprintln!("kept {}", to.join(name).display());
    }
}

/// The window rendered and its viewer's rect cut out, as `prepare` rounds
/// it (tests/viewer.rs's cut).
fn viewer_pic(h: &mut H) -> Pic {
    let image = h.render().unwrap();
    let vp = viewport(h, image.width(), image.height());
    let (x0, y0) = (vp.left_px as u32, vp.top_px as u32);
    let size = (vp.width_px as u32, vp.height_px as u32);
    let mut rgb = Vec::with_capacity((size.0 * size.1 * 3) as usize);
    for y in 0..size.1 {
        for x in 0..size.0 {
            rgb.extend(px(&image, x0 + x, y0 + y));
        }
    }
    Pic { size, rgb }
}

/// How a picture misses another, channel by channel in 8-bit steps.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Misses {
    /// Pixels with any channel off at all.
    differ: usize,
    /// Pixels with a channel more than 1 LSB off.
    past_1: usize,
    /// The largest miss, in LSB, and the first pixel that has it.
    largest: u8,
    at: (u32, u32),
}

fn misses(got: &Pic, want: &Pic) -> Misses {
    assert_eq!(got.size, want.size, "{got:?} against {want:?}");
    let mut m = Misses {
        differ: 0,
        past_1: 0,
        largest: 0,
        at: (0, 0),
    };
    for (i, (a, b)) in got.rgb.chunks(3).zip(want.rgb.chunks(3)).enumerate() {
        let d = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
        m.differ += usize::from(d > 0);
        m.past_1 += usize::from(d > 1);
        if d > m.largest {
            m.largest = d;
            m.at = (i as u32 % got.size.0, i as u32 / got.size.0);
        }
    }
    m
}

/// Rung 5's bar: every channel of every pixel within 1 LSB.
fn rung5_bar(m: &Misses) -> Result<(), String> {
    if m.past_1 == 0 {
        Ok(())
    } else {
        Err(format!(
            "{} pixels more than 1 LSB off, the largest {} LSB at {:?}",
            m.past_1, m.largest, m.at
        ))
    }
}

/// What rung 5 holds of the window: its last painted key, the viewer's
/// rect as drawn, and the still renderer's picture of what the key shows.
struct Rung5 {
    key: DrawKey,
    shown: Pic,
    want: Pic,
}

impl Rung5 {
    fn misses(&self) -> Misses {
        misses(&self.shown, &self.want)
    }
}

/// The still renderer's picture on `gpu` of the fixture's file at `key`:
/// the test's own from end to end (M3 plan 4.1 rule 2, 11.5). The two
/// lenses' frames at the key's pts decoded by the test in software from
/// the file, by track; `gains` at the key's clip time by `Gains::at`, by
/// calibration block; `rig`; and `render_blurred` of the pair through the
/// key's own view and filter at `size`, in `debug` at Depth::Eight,
/// "what the viewer shows". Nothing of it is read from the project, from
/// `Doc::rig` or from the app.
fn rung5_still(
    gpu: &spherecut_render::Gpu,
    fx: &Fixture,
    key: &DrawKey,
    size: (u32, u32),
    rig: &Rig,
    gains: &Gains,
    debug: DebugMode,
) -> Pic {
    let path = fx.f.files.master.as_path();
    let tracks = fx.tracks;
    let pts = pts_of(key);
    let frames = elsewhere(|| {
        [0, 1].map(|k| {
            let request = VideoRequest {
                stream: Some(tracks[k]),
                ..VideoRequest::default()
            };
            let mut d = FfmpegBackend::new().open_video(path, &request).unwrap();
            let stop = StopToken::never();
            loop {
                match d.next_frame(&stop).unwrap() {
                    NextFrame::Frame(f) if f.pts == pts[k] => return f,
                    NextFrame::Frame(_) => {}
                    _ => panic!("track {k} ended before pts {}", pts[k]),
                }
            }
        })
    });
    let opts = StillOptions {
        filter: key.filter,
        debug,
        depth: Depth::Eight,
        ..StillOptions::default()
    };
    let still = stitched(
        gpu,
        [&frames[0], &frames[1]],
        rig,
        gains.at(key.frames[0].time),
        &key.view,
        size,
        opts,
    );
    Pic::of_still(&still)
}

/// Rung 5's comparison, on `gpu`, the Gpu the window `h` is made on: the
/// window rendered, its viewer's rect cut out, and [`rung5_still`] of its
/// last painted key at the rect's size in pixels.
fn rung5(
    gpu: &spherecut_render::Gpu,
    h: &mut H,
    rs: &egui_wgpu::RenderState,
    fx: &Fixture,
    rig: &Rig,
    gains: &Gains,
    debug: DebugMode,
) -> Rung5 {
    let key = common::last_drawn(rs).expect("a painted key");
    let shown = viewer_pic(h);
    let want = rung5_still(gpu, fx, &key, shown.size, rig, gains, debug);
    Rung5 { key, shown, want }
}

/// The pixels of a picture through `view` at `size` where both lenses
/// weigh, by `Rig::weights` on `rig` at LOD 0, where the margin is least,
/// each pixel's direction through its centre.
fn blended(rig: &Rig, view: &ViewParams, size: (u32, u32)) -> usize {
    let mut n = 0;
    for y in 0..size.1 {
        for x in 0..size.0 {
            let d = sphere_dir(view, size, f64::from(x) + 0.5, f64::from(y) + 0.5);
            let w = rig.weights(d, [0.0; 2]);
            n += usize::from(w[0] > 0.0 && w[1] > 0.0);
        }
    }
    n
}

/// Rung 5's view check, on [`blended`]'s count `n`: some pixel of the
/// rect blends, so that a tune of either lens shows in it.
fn some_blend(n: usize) -> Result<(), String> {
    if n > 0 {
        Ok(())
    } else {
        Err("no pixel of the rect blends".into())
    }
}

/// D32's other-driver rule, as amended (DECISIONS.md, D32): PSNR at
/// least 48 dB, SSIM at least 0.995, at most 4 pixels with a channel
/// more than 4 LSB off and none more than 8 LSB off.
#[derive(Debug, Clone, Copy)]
struct OtherDriver {
    psnr: f64,
    ssim: f64,
    past_4: usize,
    largest_lsb: f64,
}

impl std::fmt::Display for OtherDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "PSNR {:.2} dB, SSIM {:.5}, {} pixels more than 4 LSB off, the largest {:.0} LSB",
            self.psnr, self.ssim, self.past_4, self.largest_lsb
        )
    }
}

/// `got` against `want` by [`OtherDriver`]'s rule, through
/// spherecut_render::compare's psnr, ssim and diff_stats: its numbers,
/// with the rule's verdict.
fn by_the_other_driver_rule(got: &Pic, want: &Pic) -> (OtherDriver, Result<(), String>) {
    let psnr = compare::psnr(got.view(), want.view()).unwrap();
    let ssim = compare::ssim(got.view(), want.view()).unwrap();
    // Half an LSB past 4: a channel exactly 4 LSB off is (v + 4) / 255
    // − v / 255 in f64, a rounding above 4.0 / 255.0 for some v, which
    // a threshold of 4.0 / 255.0 counted as past 4 (the export's copy's
    // fault, mended in M3.11's fix round).
    let past = compare::diff_stats(got.view(), want.view(), 4.5 / 255.0).unwrap();
    let d = OtherDriver {
        psnr,
        ssim,
        past_4: past.count_over,
        largest_lsb: past.max * 255.0,
    };
    let fails: Vec<String> = [
        (psnr < 48.0).then(|| format!("PSNR {psnr:.2} dB under 48")),
        (ssim < 0.995).then(|| format!("SSIM {ssim:.5} under 0.995")),
        (d.past_4 > 4).then(|| format!("{} pixels more than 4 LSB off", d.past_4)),
        (d.largest_lsb > 8.0 + 1e-9)
            .then(|| format!("{:.0} LSB off at {:?}", d.largest_lsb, past.worst)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let verdict = if fails.is_empty() {
        Ok(())
    } else {
        Err(fails.join("; "))
    };
    (d, verdict)
}

/// A grey 64 × 48 picture whose pixels run through the 8-bit values
/// 64 to 191 ([`the_other_driver_rule_counts_whole_steps`]'s), so that
/// any of them may be moved up by 9 LSB.
fn ramp() -> Pic {
    let size = (64, 48);
    let rgb = (0..size.1)
        .flat_map(|y| (0..size.0).map(move |x| 64 + ((x + 3 * y) % 128) as u8))
        .flat_map(|v| [v; 3])
        .collect();
    Pic { size, rgb }
}

/// `pic` with the channels of pixels `which` moved up by `lsb`.
fn moved_up(pic: &Pic, which: std::ops::Range<usize>, lsb: u8) -> Pic {
    let mut rgb = pic.rgb.clone();
    for c in &mut rgb[which.start * 3..which.end * 3] {
        *c += lsb;
    }
    Pic {
        size: pic.size,
        rgb,
    }
}

/// `pic` with every channel moved 1 LSB by turns, up where the pixel's
/// index in row order is even and down where it is odd: PSNR 48.13 dB,
/// no pixel past 1 LSB, and on [`ramp`] an SSIM of about 0.9924.
fn one_lsb_by_turns(pic: &Pic) -> Pic {
    let mut rgb = pic.rgb.clone();
    for (i, px) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
        for c in px {
            *c = if i % 2 == 0 { *c + 1 } else { *c - 1 };
        }
    }
    Pic {
        size: pic.size,
        rgb,
    }
}

/// [`by_the_other_driver_rule`]'s count: no pixel more than 4 LSB off.
fn none_past_4(d: &OtherDriver) -> Result<(), String> {
    if d.past_4 == 0 {
        Ok(())
    } else {
        Err(format!("{} pixels more than 4 LSB off", d.past_4))
    }
}

/// Rung 5's judge, [`by_the_other_driver_rule`], counts a channel as
/// more than 4 LSB off only when it is 5 or more off, as D32's words
/// say and as render's goldens and the CLI's frame tests count it, in
/// whole 8-bit steps; M3.11's Tier 2 group found the export's copy of
/// it counting some channels exactly 4 LSB off, through f64's rounding
/// of `(v + 4) / 255 − v / 255` past `4.0 / 255.0`. On [`ramp`]: the
/// picture against itself keeps the rule, and so does a copy at the
/// rule's bounds (4 pixels past 4 LSB, the largest 8). Every channel 4
/// LSB up counts no pixel past 4 LSB, and fails the rule on PSNR alone
/// (36.09 dB); control: every channel 5 LSB up counts them all. Each
/// other arm fails alone too, its words naming it and no other: five
/// pixels 5 LSB up (the count), one pixel 9 LSB up (the largest), and
/// every pixel 1 LSB off by turns up and down (SSIM 0.99240, under 0.995
/// at a PSNR of 48.13 dB), as the export's copy's test has it. It needs
/// no window.
#[test]
fn the_other_driver_rule_counts_whole_steps() {
    let _t = timed("the_other_driver_rule_counts_whole_steps");
    let want = ramp();
    let pixels = (want.size.0 * want.size.1) as usize;
    let rule = |got: &Pic| by_the_other_driver_rule(got, &want);
    let (d, verdict) = rule(&want);
    verdict.unwrap();
    eprintln!("the ramp against itself: {d}");
    let edge = moved_up(&moved_up(&want, 0..3, 5), 3..4, 8);
    let (d, verdict) = rule(&edge);
    verdict.unwrap_or_else(|why| panic!("at the rule's bounds: {d}: {why}"));
    assert_eq!((d.past_4, d.largest_lsb.round()), (4, 8.0), "{d}");
    eprintln!("at the rule's bounds: {d}");

    // Every channel 4 LSB up: no pixel is past 4 LSB.
    let (d, verdict) = rule(&moved_up(&want, 0..pixels, 4));
    eprintln!("every channel 4 LSB up: {d}");
    let mut failed = Vec::new();
    if let Err(why) = none_past_4(&d) {
        failed.push(format!("every channel 4 LSB up: {why}"));
    }
    match verdict {
        Err(why) if why.starts_with("PSNR") && !why.contains(';') => {}
        other => failed.push(format!(
            "every channel 4 LSB up fails on PSNR alone: {other:?}"
        )),
    }
    let (five, _) = rule(&moved_up(&want, 0..pixels, 5));
    eprintln!("every channel 5 LSB up: {five}");
    must_fail(
        "every channel 5 LSB up: no pixel past 4",
        none_past_4(&five),
    );
    assert_eq!(five.past_4, pixels, "{five}");

    // Each other arm alone.
    let arm = |what: &str, got: &Pic, words: &str| {
        let (d, verdict) = rule(got);
        let why = must_fail(what, verdict);
        if !why.contains(words) || why.contains(';') {
            return Err(format!(
                "{what} fails on another arm too, or another alone: {d}: {why}"
            ));
        }
        eprintln!("{what}: {d}: fails ({why})");
        Ok(())
    };
    for (what, got, words) in [
        (
            "five pixels 5 LSB up keep the rule",
            moved_up(&want, 0..5, 5),
            "pixels more than 4 LSB off",
        ),
        (
            "a pixel 9 LSB up keeps the rule",
            moved_up(&want, 0..1, 9),
            "LSB off at",
        ),
        (
            "every pixel 1 LSB off by turns keeps the rule",
            one_lsb_by_turns(&want),
            "SSIM",
        ),
    ] {
        if let Err(why) = arm(what, &got, words) {
            failed.push(why);
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// Step until a key with a rig newer than `rev` is painted and the
/// picture has settled.
fn until_newer_rig(h: &mut H, rs: &egui_wgpu::RenderState, rev: u64) {
    common::step_until(h, WAIT, "a key of a newer rig painted", |_| {
        common::last_drawn(rs).is_some_and(|k| k.rig_rev > rev)
    });
    common::until_shown(h, rs);
}

/// Rung 5 (M3 plan 4.2's ladder; 11.5; amendment 9; 13.5): the viewer
/// matches the still renderer on 11.5's fixture. One window on the
/// fixture's fixed project, saved beside its file and opened (never the
/// bare file, which opens under the table's row), stitched and paused on
/// the frame it opens on, the first (pts 0, clip time 0), with the first
/// key's view turned 90° in yaw so that it looks onto the seam: with the
/// front lens at the centre of the default view the seam lies 90° to
/// either side, and a view of one lens alone would pass with any tune of
/// the other. Every channel of every pixel of the viewer's rect is
/// within 1 LSB of the test's own reference ([`rung5_still`]: its own
/// decode, `f.fixed_gains` by `Gains::at`, the rig of synth's truth
/// through `sphere_rig` under `f.tune`), and the rect has pixels where
/// both lenses weigh. The window's picture passes D32's other-driver
/// rule against the reference too (item 10's Tier 1 control).
///
/// The view's control: the view painted before the turn, which looks
/// into the front lens, has no pixel where both weigh.
///
/// Control, the plan's ("its Tune::default() control"): the same window
/// with `controls.default_tune` set, which has `Doc::sync_rig` build the
/// rig with `Tune::default()` and drops nothing else, painted under a
/// newer rig, misses by more than 1 LSB, and fails the other-driver rule;
/// the switch set back, the first picture returns byte for byte.
#[test]
fn the_viewer_matches_the_still_renderer_on_the_stitch_fixture() {
    let _t = timed("the_viewer_matches_the_still_renderer_on_the_stitch_fixture");
    let fx = fixture();
    let f = &fx.f;
    let rig = truth_rig(f, &f.spec.calib, &f.tune);
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, &fx.fixed);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    let unturned = common::last_drawn(&rs).expect("a painted key").view;
    turn(&mut h, 90.0);
    common::until_shown(&mut h, &rs);
    let s = &h.state().state;
    assert_eq!(s.snapshot.state, PlayState::Paused);
    let r = rung5(&gpu, &mut h, &rs, fx, &rig, &f.fixed_gains, DebugMode::Off);
    one_clip_time(&r.key).unwrap();
    drawn_in(&r.key, DebugMode::Off).unwrap();
    assert_eq!(r.key.frames[0].time, Time::ZERO, "the first frame");
    let both = blended(&rig, &r.key.view, r.shown.size);
    let m = r.misses();
    eprintln!(
        "rung 5 at {:?}, the view turned 90° in yaw: {both} pixels blend; {} differ at all, \
         {} past 1 LSB, the largest {} LSB at {:?}",
        r.shown.size, m.differ, m.past_1, m.largest, m.at
    );
    some_blend(both).unwrap();
    let before = blended(&rig, &unturned, r.shown.size);
    eprintln!("the view before the turn: {before} pixels blend");
    must_fail(
        "the view before the turn, into the front lens",
        some_blend(before),
    );
    rung5_bar(&m).unwrap();
    let (d, verdict) = by_the_other_driver_rule(&r.shown, &r.want);
    eprintln!("the tuned picture by the other-driver rule: {d}");
    verdict.unwrap();
    r.shown.keep("rung5.png");

    // The control: the rig built with Tune::default().
    let rev = r.key.rig_rev;
    h.state_mut().state.controls.default_tune = true;
    until_newer_rig(&mut h, &rs, rev);
    let c = rung5(&gpu, &mut h, &rs, fx, &rig, &f.fixed_gains, DebugMode::Off);
    assert_eq!((c.key.view, c.key.frames), (r.key.view, r.key.frames));
    let cm = c.misses();
    eprintln!(
        "the Tune::default() control: {} differ at all, {} past 1 LSB, the largest {} LSB at {:?}",
        cm.differ, cm.past_1, cm.largest, cm.at
    );
    must_fail(
        "the viewer's rig built with Tune::default()",
        rung5_bar(&cm),
    );
    let (d, verdict) = by_the_other_driver_rule(&c.shown, &r.want);
    eprintln!("the Tune::default() picture by the other-driver rule: {d}");
    must_fail(
        "the Tune::default() picture by the other-driver rule",
        verdict,
    );
    c.shown.keep("rung5-default-tune.png");

    // The switch set back: the first picture again.
    h.state_mut().state.controls.default_tune = false;
    until_newer_rig(&mut h, &rs, c.key.rig_rev);
    assert_eq!(viewer_pic(&mut h), r.shown, "the first picture back");
    finish(h);
}

/// The viewer follows the Auto gains frame by frame (11.5's twin: a
/// point a frame, the log ratio ramping from 0 on the first frame to 0.2
/// on the last): one window on the fixture's Auto project, saved and
/// opened as rung 5's is, its view turned 90° onto the seam, paused on
/// the first frame and then on the last, landed on by a seek to its time
/// (frame 7 at the file's rate): each time the viewer's rect is within
/// 1 LSB of rung 5's reference with `f.auto_gains` taken at that frame's
/// time, and the two pictures differ; each frame's rect has pixels where
/// both lenses weigh, so that the two lenses' gains both show in it.
/// Controls: the first frame's gains given to the last frame's reference
/// must miss, since a viewer that packed the gains once at the open
/// would pass without it; and the view painted before the turn, into
/// the front lens, has no pixel where both weigh.
#[test]
fn the_viewer_follows_the_auto_gains_frame_by_frame() {
    let _t = timed("the_viewer_follows_the_auto_gains_frame_by_frame");
    let fx = fixture();
    let f = &fx.f;
    let rig = truth_rig(f, &f.spec.calib, &f.tune);
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, &fx.auto);
    common::until_stitched(&mut h);
    common::until_shown(&mut h, &rs);
    let unturned = common::last_drawn(&rs).expect("a painted key").view;
    turn(&mut h, 90.0);
    common::until_shown(&mut h, &rs);
    let first = rung5(&gpu, &mut h, &rs, fx, &rig, &f.auto_gains, DebugMode::Off);
    assert_eq!(first.key.frames[0].time, Time::ZERO);
    let both = blended(&rig, &first.key.view, first.shown.size);
    let m = first.misses();
    eprintln!(
        "the first frame: {both} pixels blend; {} past 1 LSB, the largest {} LSB",
        m.past_1, m.largest
    );
    some_blend(both).unwrap();
    let before = blended(&rig, &unturned, first.shown.size);
    eprintln!("the view before the turn: {before} pixels blend");
    must_fail(
        "the view before the turn, into the front lens",
        some_blend(before),
    );
    rung5_bar(&m).unwrap();

    let last_frame = u64::from(f.spec.frames) - 1;
    let at = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .rate()
        .frame_to_time(last_frame as i64)
        .unwrap();
    h.state_mut().state.seek(at, SeekMode::Exact);
    common::step_until(&mut h, WAIT, "the last frame painted", |_| {
        common::last_drawn(&rs).is_some_and(|k| k.frames[0].time == at)
    });
    common::until_shown(&mut h, &rs);
    let last = rung5(&gpu, &mut h, &rs, fx, &rig, &f.auto_gains, DebugMode::Off);
    one_clip_time(&last.key).unwrap();
    let both = blended(&rig, &last.key.view, last.shown.size);
    let m = last.misses();
    eprintln!(
        "the last frame, at {at:?}: gains {:?} against the first's {:?}; {both} pixels \
         blend; {} past 1 LSB, the largest {} LSB",
        f.auto_gains.at(at),
        f.auto_gains.at(Time::ZERO),
        m.past_1,
        m.largest
    );
    some_blend(both).unwrap();
    rung5_bar(&m).unwrap();
    assert_ne!(last.shown, first.shown, "the two frames' pictures");
    // The control: the first frame's gains on the last frame.
    let held = Gains::Fixed {
        rgb: f.auto_gains.at(Time::ZERO),
    };
    let stale = rung5_still(
        &gpu,
        fx,
        &last.key,
        last.shown.size,
        &rig,
        &held,
        DebugMode::Off,
    );
    let cm = misses(&last.shown, &stale);
    eprintln!(
        "the first frame's gains on the last frame: {} past 1 LSB, the largest {} LSB at {:?}",
        cm.past_1, cm.largest, cm.at
    );
    must_fail("the first frame's gains on the last frame", rung5_bar(&cm));
    finish(h);
}

/// A miss of the other-driver rule kept to look at: `got` (the
/// hardware adapter's) and `want` (lavapipe's) as PNGs beside the
/// binary's other stills ([`Pic::keep`]), with the first pixels more
/// than 4 LSB apart and how many such pixels each tenth of the rows
/// holds.
fn keep_apart(name: &str, got: &Pic, want: &Pic) {
    got.keep(&format!("{name}-hw.png"));
    want.keep(&format!("{name}-lavapipe.png"));
    let (g, w) = (got.view(), want.view());
    let past = compare::diff_stats(g, w, 4.5 / 255.0).unwrap();
    let mut bands = [0usize; 10];
    for y in 0..g.height {
        for x in 0..g.width {
            let (p, q) = (g.rgb(x, y), w.rgb(x, y));
            if (0..3).any(|c| compare::sample_diff(p[c], q[c]) > 4.5 / 255.0) {
                bands[y * 10 / g.height] += 1;
            }
        }
    }
    eprintln!(
        "{name}: {} pixels past 4 LSB of {}x{}, the first {:?}; by tenths of the rows {bands:?}",
        past.count_over, g.width, g.height, past.over
    );
}

/// The GPU the test renders on: `SPHERECUT_ADAPTER`'s, else the best
/// there is (export's tests/tier2_export.rs's hardware_gpu): a skip with
/// its reason on a CPU adapter or none, a panic when a device that is
/// there won't open. common::gpu() is always lavapipe.
fn hardware_gpu() -> spherecut_render::Gpu {
    let choice = AdapterChoice::from_env().unwrap_or(AdapterChoice::Auto);
    match spherecut_render::Gpu::headless(&choice) {
        Ok(gpu) if gpu.caps.is_cpu => {
            tier2::skip(format!("{choice} is a CPU adapter, {}", gpu.caps.info.name))
        }
        Ok(gpu) => gpu,
        Err(e @ (RenderError::NoAdapter { .. } | RenderError::AdapterNotFound { .. })) => {
            tier2::skip(format!("no GPU ({choice}): {e}"))
        }
        Err(e) => panic!("{choice} won't open a device: {e}"),
    }
}

/// Rung 7's rung 5 (M3 plan 4.2's ladder: "rungs 2, 4 and 5 on RADV,
/// VA-API and zero copy", held by D32's other-driver rule), Tier 2h. Rung
/// 5's window on the hardware adapter ([`hardware_gpu`]), the decode
/// still in software, compared by rung 5's own function: the window's
/// picture against the still renderer's on the same adapter within 1
/// LSB, and against the still renderer's picture of the same frame and
/// view drawn on lavapipe by D32's other-driver rule
/// ([`by_the_other_driver_rule`]), both sets of numbers printed. Control:
/// `controls.default_tune`'s picture fails both. VA-API and zero copy
/// are held for the slots by zero_copy_pair_matches_copy and for the app
/// by gui_smoke's stitched run.
#[test]
#[ignore = "tier2: rung 5 on the hardware adapter"]
fn rung5_on_the_hardware_adapter() {
    tier2::require_hw_run();
    let gpu = hardware_gpu();
    eprintln!("on {}", gpu.caps.info.name);
    let fx = fixture();
    let f = &fx.f;
    let rig = truth_rig(f, &f.spec.calib, &f.tune);
    let lavapipe = common::gpu();
    let (rs, mut h) = window(&gpu, &fx.fixed);
    common::until_stitched(&mut h);
    turn(&mut h, 90.0);
    common::until_shown(&mut h, &rs);
    let held = |h: &mut H, what: &str| {
        let r = rung5(&gpu, h, &rs, fx, &rig, &f.fixed_gains, DebugMode::Off);
        let on_lavapipe = rung5_still(
            &lavapipe,
            fx,
            &r.key,
            r.shown.size,
            &rig,
            &f.fixed_gains,
            DebugMode::Off,
        );
        let m = r.misses();
        let (d, verdict) = by_the_other_driver_rule(&r.shown, &on_lavapipe);
        eprintln!(
            "{what}: against this adapter's still {} past 1 LSB, the largest {} LSB at {:?}; \
             against lavapipe's {d}",
            m.past_1, m.largest, m.at
        );
        if verdict.is_err() && what == "the fixture's tune" {
            keep_apart("rung5", &r.shown, &on_lavapipe);
        }
        (r.key.rig_rev, rung5_bar(&m), verdict)
    };
    let (rev, bar, rule) = held(&mut h, "the fixture's tune");
    bar.unwrap();
    rule.unwrap();
    h.state_mut().state.controls.default_tune = true;
    until_newer_rig(&mut h, &rs, rev);
    let (_, bar, rule) = held(&mut h, "Tune::default()");
    must_fail("Tune::default() against this adapter's still", bar);
    must_fail(
        "Tune::default() against lavapipe's by the other-driver rule",
        rule,
    );
    finish(h);
}

// The window's export of a camera's pair (M3 plan 12, 13.2, 14).

/// A stitched pair's export: `insv_small()` opened alone and stitched,
/// the export window's Start is on with no refusal's words, and still on
/// with View ▸ Raw lenses on, since the export follows the project's
/// source, never the view (a label's words read as kittest reads them,
/// its node's value). An export of the clip's trim (the file's 30
/// frames), started under Raw lenses as the smoke run starts its own,
/// finishes: its report's checks passed, unit (a)'s colour check among
/// them, its file is there, and the done notice lists its checks and its
/// warnings. The
/// doctor never answers in a test (`DoctorRun::Never`), so the export
/// runs doctor's decode checks itself; their time on this box is
/// printed. Control, in the same window: Edit ▸ Treat as equirect, whose
/// export is refused in `Refusal::EquirectOfPair`'s words (through
/// `spherecut_export::source`, on the test's own probe) with nothing
/// written, and Start off with those words, given the "finishes and is
/// checked" check and the "Start on with no refusal" check.
#[test]
fn a_stitched_pairs_export_starts_and_is_checked() {
    let _t = timed("a_stitched_pairs_export_starts_and_is_checked");
    let small = common::insv_small();
    let out = common::tmp().join("stitched-export");
    elsewhere(|| std::fs::create_dir_all(&out).unwrap());
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, small);
    common::until_stitched(&mut h);
    startable(&mut h).unwrap();

    // View ▸ Raw lenses: the export follows the source.
    click_raw_lenses(&mut h);
    until(&mut h, "the raw view", AppState::raw_view);
    startable(&mut h).unwrap();
    let stitched = out.join("stitched.mp4");
    let began = Instant::now();
    start_export(&mut h, &stitched);
    until(&mut h, "the export to end", |s| !s.export.running());
    let took = began.elapsed().as_secs_f64();
    exported(&h.state().state, &stitched).unwrap();
    let (frames, decode) = match &h.state().state.export.last {
        Some(Ok(r)) => (r.frames, r.decode.clone()),
        other => panic!("not finished: {other:?}"),
    };
    // The export's own run of doctor's decode checks, while the doctor is
    // pending, timed here as the export runs it.
    let checks = elsewhere(|| {
        let since = Instant::now();
        doctor::decode_checks(Path::new(spherecut_media::hw::DEFAULT_RENDER_NODE));
        since.elapsed().as_secs_f64()
    });
    eprintln!(
        "the stitched pair's export of {frames} frames: {took:.3} s from Start to its end, decoded \
         {decode:?}; doctor's decode checks, which it ran itself, take {checks:.3} s here"
    );

    // Control: Treat as equirect.
    h.state_mut().state.treat_as_equirect();
    until(&mut h, "the offer", |s| {
        s.notices.get(&NoticeKind::StitchIt).is_some()
    });
    let words = refusal_of(media(&h.state().state)).expect("the treated pair's refusal");
    assert_eq!(words, Refusal::EquirectOfPair { lenses: 2 }.message(small));
    let why = must_fail(
        "the treated pair's export window has Start on with no refusal",
        startable(&mut h),
    );
    eprintln!("the treated pair's export window: {why}");
    start_waits(&mut h, &words);
    let treated = out.join("treated.mp4");
    start_export(&mut h, &treated);
    refused(&h.state().state, &treated, &words).unwrap();
    must_fail(
        "the treated pair's export finishes and is checked",
        exported(&h.state().state, &treated),
    );
    finish(h);
}

/// A camera the table refuses (Q2): an agent's project of
/// `insv_unstitchable()`, whose media is `camera_source`'s dual fisheye
/// as `project create` makes it, opened and shown as its lenses with the
/// Unstitchable notice. The export window shows the refusal's words with
/// Start off, and an export started as the smoke run starts its own is
/// refused in them, with nothing written: the words are
/// `spherecut_export::source::refusal`'s `Refusal::message` of the
/// media's path on the test's own probe of the file, and hold the words
/// the report holds (`camera_file.table_refusal`), read, never typed.
/// Control: an agent's project of `insv_small()` opened next in the same
/// window, whose export starts (and is cancelled), given the refusal's
/// check.
#[test]
fn a_refused_cameras_projects_export_is_refused_in_the_tables_words() {
    let _t = timed("a_refused_cameras_projects_export_is_refused_in_the_tables_words");
    let unstitchable = common::insv_unstitchable();
    let small = common::insv_small();
    let theirs = read(&unstitchable);
    let why = theirs
        .report
        .camera_file
        .table_refusal
        .clone()
        .expect("the table refuses it");
    let source = theirs.source.unwrap().expect("camera_source's source");
    let ours = read(small).source.unwrap().expect("camera_source's source");
    let m = camera_media(&unstitchable, &source);
    let words = refusal(&m, &theirs.report)
        .expect("a refusal")
        .message(&m.path);
    assert!(words.contains(&why), "{words}");
    let (agents, _) = saved("export-unstitchable-agents", m);
    let (small_agents, _) = saved("export-unstitchable-small", camera_media(small, &ours));
    let out = common::tmp().join("export-unstitchable");
    elsewhere(|| std::fs::create_dir_all(&out).unwrap());
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, &agents);
    until_project_with(&mut h, &agents, &unstitchable, 0, NoticeKind::Unstitchable);
    h.step();
    let s = &h.state().state;
    assert!(!s.stitched() && s.raw_view());
    start_waits(&mut h, &words);
    let refused_out = out.join("refused.mp4");
    start_export(&mut h, &refused_out);
    refused(&h.state().state, &refused_out, &words).unwrap();
    eprintln!("{words}");

    // Control: an X5's project, in the same window.
    open_next(&mut h, &small_agents);
    common::until_stitched(&mut h);
    let started = out.join("small.mp4");
    start_export(&mut h, &started);
    must_fail(
        "an X5's project's export is refused",
        refused(&h.state().state, &started, &words),
    );
    h.state_mut().state.export.cancel();
    until(&mut h, "the export to end", |s| !s.export.running());
    finish(h);
}

// The window's export of a camera's pair, end to end (M3 plan 12 and
// 22.1's M3.11 row: unit (d)'s tests).

/// Unit (d)'s share of M3 plan 19.6's "export parity and controls ≤ 15 s
/// (M3.11)" row for its three window tests and the smoke run's stitched
/// export together, in seconds: printed against, never enforced. Of the
/// three, rung 4's ([`rung4_from_the_window_matches_the_library_export`])
/// is in xtask's heavy set since the M3.11 fix round, so `cargo xtask
/// check` runs the other two.
const M311_WINDOW_SHARE_S: f64 = 2.0;

/// An M3.11 window test's second clock, beside [`Timed`]'s: it prints
/// as the test ends its time against M3.11's row and unit (d)'s share of
/// it, so that the kittests row (which [`BUDGET_S`] is a share of) reads
/// with or without M3.11's tests.
struct M311Row {
    name: &'static str,
    began: Instant,
}

fn m311_row(name: &'static str) -> M311Row {
    M311Row {
        name,
        began: Instant::now(),
    }
}

impl Drop for M311Row {
    fn drop(&mut self) {
        eprintln!(
            "{}: {:.3} s against M3 plan 19.6's \"export parity and controls ≤ 15 s (M3.11)\", \
             of unit (d)'s {M311_WINDOW_SHARE_S} s for its window tests and the smoke test",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// The gap the lag test leaves between window passes: more than
/// `pace::AT_MOST` (100 ms), as a UI that stops passing leaves, so that
/// each of the export's stages leaves `stand_aside` and reads the lead
/// of the pass before (D56's M2.10e note).
const LAG_GAP: Duration = Duration::from_millis(150);

/// The lag test's passes at most for each export: 3 s of gaps.
const LAG_PASSES: usize = 20;

/// The frames of each lens of [`insv_lag`]'s file: 20 s at 29.97 fps.
/// The viewer must play through both of the lag test's exports, which
/// is the lagged run's passes and the control's [`LAG_PASSES`], each a
/// [`LAG_GAP`] and a step, and the cancels between: about 4.2 s with
/// the machine free and 7.3 s in the whole binary, so 3 s of play ends
/// inside the control's passes (its viewer played through 14 of them),
/// and 20 s leaves room for a machine more than twice as busy.
const LAG_FRAMES: u32 = 600;

/// [`common::insv_small`]'s spec at [`LAG_FRAMES`] frames, its records
/// of the same length, as `common::insv_long` is made: the lag test's
/// file, written once a binary into a folder of its own.
fn insv_lag() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        let began = Instant::now();
        let small = InsvSpec::small();
        let records = Records::x5_like(
            std::slice::from_ref(&x5_like()),
            &small.calib,
            LAG_FRAMES,
            small.rate,
        );
        let spec = InsvSpec {
            frames: LAG_FRAMES,
            records,
            ..small
        };
        let master = write_insv(&spec, &common::tmp().join("insv-lag"))
            .unwrap()
            .master;
        eprintln!(
            "wrote the lag test's file, {LAG_FRAMES} frames a lens, in {:.3} s",
            began.elapsed().as_secs_f64()
        );
        master
    })
}

/// The Ready slots of the open's epoch each lens of the locked pair holds
/// after the frame it shows, by player stream (member 0, member 1), read
/// through the player's slot views, which never wait; `None` until both
/// show a frame.
fn ahead(s: &AppState) -> Option<[usize; 2]> {
    let views = s.player.as_ref()?.slots().views();
    let epoch = s.snapshot.epoch;
    let mut counts = [0; 2];
    for (k, n) in counts.iter_mut().enumerate() {
        let shown = (*s.snapshot.shown.get(k)?)?.time;
        *n = views
            .iter()
            .filter(|v| {
                v.state == spherecut_playback::SlotState::Ready
                    && v.frame.epoch == epoch
                    && v.frame.stream == k
                    && v.frame.time > shown
            })
            .count();
    }
    Some(counts)
}

/// The export's pace counts: frames that yielded to the viewer's lead,
/// and frames that stood aside while the viewer played.
fn pace_counts(s: &AppState) -> (u64, u64) {
    (s.export.pace.yields().0, s.export.pace.aside().0)
}

/// Whether an export yielded to the viewer while lens 1 was held: its
/// yields and its frames stood aside both rose over the run (`yields` and
/// `aside` are the rises), so that a stalled export, which neither
/// yields nor stands aside, can't pass for one that yielded; and lens 1
/// had no Ready slot after the frame it shows (`lens_1_ahead`), so the
/// lag held throughout.
fn yielded_while_held(yields: u64, aside: u64, lens_1_ahead: usize) -> Result<(), String> {
    let mut why = Vec::new();
    if yields == 0 {
        why.push("no yield to the viewer".to_owned());
    }
    if aside == 0 {
        why.push("no frame stood aside".to_owned());
    }
    if lens_1_ahead != 0 {
        why.push(format!("lens 1 has {lens_1_ahead} slots ahead"));
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("; "))
    }
}

/// What one of the lag test's exports did: the passes its start took and
/// the passes in all, the passes after which the viewer still played,
/// the rises of its yields and its frames stood aside, the slots each
/// lens held ahead at its last pass, its progress, and its progress at
/// the last pass after which the viewer still played.
#[derive(Debug, Default)]
struct LagRun {
    start_passes: Option<usize>,
    passes: usize,
    played: usize,
    yields: u64,
    aside: u64,
    ahead: [usize; 2],
    frames_done: Option<u64>,
    frames_played: u64,
}

/// Whether the viewer played through every pass of `run`: playing and
/// not at its end after each step, so that each pass told the export's
/// pace that the viewer played and held the export to its lead. A viewer
/// that reached its end stops playing, and from then on every lead rule
/// gives the export its lead ("always while it doesn't play"), so a
/// pass after it says nothing of the lead.
fn played_throughout(run: &LagRun) -> Result<(), String> {
    if run.played == run.passes {
        Ok(())
    } else {
        Err(format!(
            "the viewer played through {} of the {} passes",
            run.played, run.passes
        ))
    }
}

/// Whether an export read the viewer's lead while the viewer played: it
/// played through every pass ([`played_throughout`]), and frames reached
/// the encoder by the last of them, each through every stage's yield to
/// the viewer while the export was held. With no yield counted, each
/// found the lead; an export whose frames came only once the viewer had
/// stopped, or that ran no frame, can't pass for one that did.
fn ran_on_the_lead(run: &LagRun) -> Result<(), String> {
    let mut why: Vec<String> = played_throughout(run).err().into_iter().collect();
    if run.frames_played == 0 {
        why.push("no frame reached the encoder while the viewer played".to_owned());
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("; "))
    }
}

/// An export of the open project to `out`, started from the window as
/// [`start_export`] starts one but without its wait, then stepped with
/// [`LAG_GAP`] between passes: until both its yields and its frames
/// stood aside have risen over their counts before it started when
/// `until_yielded`, or for all [`LAG_PASSES`] passes; its start's passes
/// counted among them. The export is cancelled and its end stepped to
/// after.
fn lag_run(h: &mut H, out: &Path, until_yielded: bool) -> LagRun {
    let before = pace_counts(&h.state().state);
    let s = &mut h.state_mut().state;
    s.export.last = None;
    s.export.device_used = None;
    s.export_span(out.to_path_buf(), None, true);
    assert!(s.export.running());
    let mut run = LagRun::default();
    while run.passes < LAG_PASSES {
        common::pace(LAG_GAP);
        h.step();
        run.passes += 1;
        let s = &h.state().state;
        if run.start_passes.is_none() && s.export.device_used.is_some() {
            run.start_passes = Some(run.passes);
        }
        let now = pace_counts(s);
        (run.yields, run.aside) = (now.0 - before.0, now.1 - before.1);
        run.ahead = ahead(s).expect("both lenses show a frame");
        run.frames_done = s.export.progress().map(|p| p.frames_done);
        if s.snapshot.want_play && !s.snapshot.at_end {
            run.played += 1;
            run.frames_played = run.frames_done.unwrap_or(0);
        }
        if until_yielded && run.yields > 0 && run.aside > 0 {
            break;
        }
    }
    h.state_mut().state.export.cancel();
    until(h, "the export to end", |s| !s.export.running());
    run
}

/// The export yields while a locked pair's lens lags (M3 plan section
/// 12: "the export's yield and the stand-aside fire while lens 1 lags";
/// 22.1's M3.11 row, "with its per-slot control"). One window on
/// [`insv_lag`], the small file's spec at 20 s, whose player decodes
/// through synth's `StreamHold` over FfmpegBackend, holding the stream
/// of the lens at place 1 (its track, read from the file's probe) after
/// one frame: the window's export decodes the same file freely, with its
/// own backend. The pair opens stitched and locked, plays from the
/// window's Space, and once lens 0 holds two Ready slots after the frame
/// it shows while lens 1 holds none, an export of the project starts
/// from the window. Every export stage stands aside while the viewer
/// plays until the UI hasn't passed for `pace::AT_MOST` (D56's M2.10e
/// note), and only then reads the lead, so the test leaves [`LAG_GAP`]
/// between passes, as a UI that stops passing does, at most
/// [`LAG_PASSES`] of them: the export's yields and its frames stood aside
/// both rise, with lens 1 still holding no slot ahead
/// ([`yielded_while_held`]), since the viewer's lead is counted in pairs
/// and lens 1's lag leaves none. The viewer plays through every pass of
/// both exports ([`played_throughout`]): once it stops, every lead rule
/// gives the export its lead, and a pass says nothing of the lag.
///
/// Control, the plan's ("its control applies today's per-slot count to
/// the same slots and must fail, since it finds a lead"):
/// `controls.per_slot_lead` on, the same schedule for all 20 passes,
/// whose yields' rise given to the same check must fail, while its frames
/// stood aside rise above 0 and frames reach its encoder while the
/// viewer plays through all 20 ([`ran_on_the_lead`]), so that its 0 is
/// the lead each stage found in lens 0's Ready slots while the viewer
/// played, not an export that never ran or ran only once the viewer had
/// stopped. The control runs second, after one pass under the per-slot
/// count, its counts taken from before it started; the hold is released
/// only after both. Each of the two
/// checks of play is held by a control of its own on made-up runs: a
/// run whose viewer stopped after 13 of its passes, whose frames came
/// after, and one that played throughout and ran no frame.
#[test]
fn the_export_yields_while_a_locked_pairs_lens_lags() {
    let _t = timed("the_export_yields_while_a_locked_pairs_lens_lags");
    let _row = m311_row("the_export_yields_while_a_locked_pairs_lens_lags");
    // The viewer plays through both exports' passes only on a file that
    // outlasts them: see LAG_FRAMES.
    let long = insv_lag();
    let tracks = elsewhere(|| probe(long).unwrap())
        .camera_file
        .lenses
        .expect("the file's lenses")
        .tracks;
    let out = common::tmp().join("lag-export");
    elsewhere(|| std::fs::create_dir_all(&out).unwrap());
    let hold = Hold::after(1);
    let backend = StreamHold {
        inner: FfmpegBackend::new(),
        stream: tracks[1],
        hold: hold.clone(),
    };
    let gpu = common::gpu();
    let (_rs, mut h) = window_on(&gpu, long, Arc::new(backend));
    common::until_stitched(&mut h);
    h.key_press(Key::Space);
    let began = Instant::now();
    let mut last = None;
    loop {
        h.step();
        let s = &h.state().state;
        last = ahead(s).or(last);
        if s.snapshot.want_play && last.is_some_and(|[a, b]| a >= 2 && b == 0) {
            break;
        }
        assert!(
            began.elapsed() < WAIT,
            "no lag within {WAIT:?}: the lenses' slots ahead {last:?}, playing {}",
            s.snapshot.want_play
        );
        common::pace(Duration::from_millis(5));
    }
    eprintln!(
        "the lag: lens 0 holds {} Ready slots ahead, lens 1 {}, after {:.3} s of play",
        last.unwrap()[0],
        last.unwrap()[1],
        began.elapsed().as_secs_f64()
    );

    let slept = Instant::now();
    let lagged = lag_run(&mut h, &out.join("lagged.mp4"), true);
    eprintln!("the export while lens 1 lags: {lagged:?}");
    let control = {
        h.state_mut().state.controls.per_slot_lead = true;
        // One pass under the per-slot count before the control's export
        // starts: the pace holds the last pass's lead, which until then
        // is the pair count's of the lagged run's end, and an export
        // that started on it could yield to it before its first pass.
        h.step();
        let r = lag_run(&mut h, &out.join("per-slot.mp4"), false);
        h.state_mut().state.controls.per_slot_lead = false;
        r
    };
    eprintln!("the per-slot control: {control:?}");
    let passes = lagged.passes + control.passes;
    eprintln!(
        "{passes} passes, {:.3} s of gaps of the {:.3} s the two exports took",
        (LAG_GAP * passes as u32).as_secs_f64(),
        slept.elapsed().as_secs_f64()
    );
    // Both runs' counts stand for a playing viewer's lead only if it
    // played through every pass of each.
    played_throughout(&lagged).unwrap_or_else(|e| panic!("the lagged run: {e}: {lagged:?}"));
    yielded_while_held(lagged.yields, lagged.aside, lagged.ahead[1]).unwrap();
    assert_eq!(control.ahead[1], 0, "lens 1 held under the control");
    let why = must_fail(
        "the per-slot lead's export yielded",
        yielded_while_held(control.yields, control.aside, control.ahead[1]),
    );
    assert_eq!(why, "no yield to the viewer", "{control:?}");
    assert!(
        control.aside > 0,
        "the control's export never stood aside: {control:?}"
    );
    ran_on_the_lead(&control).unwrap_or_else(|e| panic!("the per-slot control: {e}: {control:?}"));
    hold.release();
    finish(h);

    // The two checks above on runs whose viewer stopped: one that stopped
    // playing after 13 of its 20 passes, and the control's export whose
    // frames all came after that, stood aside once at its start, as the 1
    // s file's did on a busy machine; and one that played throughout and
    // ran no frame.
    let stopped = LagRun {
        start_passes: Some(1),
        passes: LAG_PASSES,
        played: 13,
        aside: 1,
        ahead: [2, 0],
        frames_done: Some(17),
        ..LagRun::default()
    };
    let why = must_fail(
        "a run whose viewer stopped played throughout",
        played_throughout(&stopped),
    );
    eprintln!("a run whose viewer stopped: {why}");
    let why = must_fail(
        "a control whose frames came after the viewer stopped read the lead",
        ran_on_the_lead(&stopped),
    );
    eprintln!("a control whose frames came after the viewer stopped: {why}");
    let idle = LagRun {
        played: LAG_PASSES,
        frames_done: Some(0),
        ..stopped
    };
    let why = must_fail(
        "a control that ran no frame read the lead",
        ran_on_the_lead(&idle),
    );
    eprintln!("a control that ran no frame: {why}");
}

/// The frames of the file at `path` and its last frame's time, decoded
/// from its start by FfmpegBackend's own decoder, off the window's
/// thread.
fn file_frames(path: &Path) -> (u64, Time) {
    elsewhere(|| {
        let mut d = FfmpegBackend::new()
            .open_video(path, &VideoRequest::default())
            .unwrap();
        let stop = StopToken::never();
        let SeekOutcome::Frame { frame, .. } = d.seek(Time::ZERO, SeekMode::Exact, &stop).unwrap()
        else {
            panic!("the seek stopped");
        };
        let (mut n, mut last) = (1, frame.time);
        while let NextFrame::Frame(f) = d.next_frame(&stop).unwrap() {
            n += 1;
            last = f.time;
        }
        (n, last)
    })
}

/// Whether a file of `frames` frames whose last frame is at `last` ends
/// on the player's last pair: the pair at `pair` of a clip starting at
/// `start`, `frame` a frame's duration. It has as many frames as the
/// player has pairs from the clip's start to that one, and its last
/// frame is at that pair's time, the file's times starting at 0.
fn ends_on_the_last_pair(
    frames: u64,
    last: Time,
    pair: Time,
    start: Time,
    frame: Time,
) -> Result<(), String> {
    let since = pair.checked_sub(start).map_err(|e| e.to_string())?;
    let pairs = since
        .0
        .checked_div(frame.0)
        .map_err(|e| e.to_string())?
        .to_f64()
        .round() as u64
        + 1;
    let mut why = Vec::new();
    if frames != pairs {
        why.push(format!("{frames} frames, the player's pairs {pairs}"));
    }
    if last != since {
        why.push(format!(
            "its last frame at {:.6} s, the player's last pair at {:.6} s",
            last.to_secs_f64(),
            since.to_secs_f64()
        ));
    }
    if why.is_empty() {
        Ok(())
    } else {
        Err(why.join("; "))
    }
}

/// Whether `warnings` hold exactly one warning of code `lens_short`
/// (`spherecut_export::warning::codes::LENS_SHORT`) and its message is
/// `what`, the window's LensShort notice's words, byte for byte.
fn says_the_notices_words(warnings: &[Warning], what: &str) -> Result<(), String> {
    let short: Vec<&Warning> = warnings
        .iter()
        .filter(|w| w.code == warning::codes::LENS_SHORT)
        .collect();
    match short[..] {
        [w] if w.message == what => Ok(()),
        [w] => Err(format!("it says {:?}, the notice {what:?}", w.message)),
        _ => Err(format!(
            "{} lens_short warnings in {warnings:?}",
            short.len()
        )),
    }
}

/// A short lens's pair exports to the player's end in the viewer's words
/// (M3 plan 22.1's M3.11 row: "an export of an InsvFault::LensOneFrameShort
/// file ends at the shorter lens with the viewer's warning on the frame
/// the player ends on"; amendment 6's end; amendment 12's words). One
/// window on `LensOneFrameShort`'s pair: it opens stitched with its
/// LensShort notice up, read as `a_short_lens_is_said_once` reads it (the
/// short stream and its count from each lens's own decoder, its block in
/// a rig of the file's own source). It plays from the window's Space to
/// its end, which pauses it (`at_end`, no longer wanting play), on the
/// last pair it shows, at the span's end the player was given less a
/// frame. Then the whole clip exported from the window, with nothing
/// standing aside, since the viewer no longer plays: its file, decoded
/// here, has as many frames as the player has pairs to that last one and
/// its last frame at that pair's time ([`ends_on_the_last_pair`]), the
/// report says as many, and the report's one `lens_short` warning says
/// the notice's words byte for byte ([`says_the_notices_words`]). No check
/// here relies on a landing after a failed seek: this file's short lens
/// ends where its container says.
///
/// Controls: an export of the clip trimmed one frame shorter, given to
/// the frame check, must fail; section 9's words ("lens B has N fewer
/// frames", N the file's count) in place of the warning's message, given
/// to the words check, must fail.
#[test]
fn a_lens_short_pairs_export_ends_on_the_players_last_pair_in_its_words() {
    let _t = timed("a_lens_short_pairs_export_ends_on_the_players_last_pair_in_its_words");
    let _row = m311_row("a_lens_short_pairs_export_ends_on_the_players_last_pair_in_its_words");
    let short = common::insv_fault(InsvFault::LensOneFrameShort);
    let first = read(&short);
    let source = first.source.clone().unwrap().expect("a source");
    let rig = source.rig(first.sides.unwrap()).unwrap();
    let infos = source.tracks.map(|t| stream_info(&short, t));
    let counts = infos
        .each_ref()
        .map(|i| i.frame_count.expect("counted frames"));
    let (stream, fewer) = if counts[0] > counts[1] {
        (1, counts[0] - counts[1])
    } else {
        (0, counts[1] - counts[0])
    };
    assert!(fewer > 0, "{counts:?}");
    let block = (0..2).find(|b| rig.lenses[*b].track == stream).unwrap();
    let name = format!("Lens {}, track {stream}", ["A", "B"][block]);
    let out = common::tmp().join("lens-short-export");
    elsewhere(|| std::fs::create_dir_all(&out).unwrap());
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, &short);
    common::until_stitched(&mut h);
    until(&mut h, "the short lens said", |s| {
        says_short(s, &name, fewer).is_ok()
    });
    let what = h
        .state()
        .state
        .notices
        .get(&NoticeKind::LensShort)
        .unwrap()
        .what
        .clone();

    // Played to its end.
    h.key_press(Key::Space);
    until(&mut h, "the play to start", |s| s.snapshot.want_play);
    until(&mut h, "the pair's end", |s| {
        s.snapshot.at_end && !s.snapshot.want_play
    });
    common::until_shown(&mut h, &rs);
    let s = &h.state().state;
    let span = s.reframe.span().expect("a span");
    let doc = s.reframe.doc.as_ref().unwrap();
    let (trim, frame) = (doc.clip().source, doc.rate().frame_duration());
    let shown = s.snapshot.shown.clone();
    let pair = shown[0].expect("a pair shown").time;
    assert_eq!(shown[1].map(|f| f.time), Some(pair), "{shown:?}");
    eprintln!(
        "the player ended on the pair at {:.6} s; its span ends at {:.6} s, the clip's trim at \
         {:.6} s",
        pair.to_secs_f64(),
        span.end.to_secs_f64(),
        trim.end.to_secs_f64()
    );
    assert_eq!(pair.checked_add(frame).unwrap(), span.end);

    // The whole clip exported from the window.
    let whole = out.join("whole.mp4");
    start_export(&mut h, &whole);
    until(&mut h, "the export to end", |s| !s.export.running());
    let report = match &h.state().state.export.last {
        Some(Ok(r)) => r.clone(),
        other => panic!("the export didn't finish: {other:?}"),
    };
    let (frames, last) = file_frames(&whole);
    eprintln!(
        "the export: {frames} frames in the file, its last at {:.6} s; the report's {} frames, its \
         warnings {:?}; the notice's words {what:?}",
        last.to_secs_f64(),
        report.frames,
        report.warnings
    );
    ends_on_the_last_pair(frames, last, pair, trim.start, frame).unwrap();
    assert_eq!(report.frames, frames, "the report's frames");
    says_the_notices_words(&report.warnings, &what).unwrap();

    // Controls: a trim a frame shorter; section 9's words.
    let shorter = out.join("shorter.mp4");
    h.state_mut().state.export.device_used = None;
    h.state_mut().state.export_span(
        shorter.clone(),
        Some((trim.start, span.end.checked_sub(frame).unwrap())),
        true,
    );
    until(&mut h, "the shorter export to end", |s| !s.export.running());
    assert!(
        matches!(h.state().state.export.last, Some(Ok(_))),
        "{:?}",
        h.state().state.export.last
    );
    let (n, at) = file_frames(&shorter);
    let why = must_fail(
        "a trim a frame shorter ends on the last pair",
        ends_on_the_last_pair(n, at, pair, trim.start, frame),
    );
    eprintln!("the shorter export: {why}");
    let section_9 = [Warning::new(
        warning::codes::LENS_SHORT,
        format!("lens B has {fewer} fewer frames"),
    )];
    let why = must_fail(
        "section 9's words are the notice's",
        says_the_notices_words(&section_9, &what),
    );
    eprintln!("section 9's words: {why}");
    finish(h);
}

/// The open project's sequence set to export `output` in `codec` at
/// High quality through the software encoder, without audio, as
/// export's rung 4 cells export: two undo steps through `AppState::edit`.
fn set_cell(h: &mut H, output: Output, codec: Codec) {
    common::set_output(h, output);
    let s = &mut h.state_mut().state;
    let sequence = s.reframe.doc.as_ref().unwrap().project.the_sequence().id;
    let export = ExportSettings {
        codec,
        quality: Quality::High,
        encoder: EncoderChoice::Software,
        audio: AudioChoice::None,
        motion_blur: false,
    };
    assert!(s.edit("Export", &[Edit::SetExport { sequence, export }]));
    h.step();
}

/// An export of the open project to `out` from the window, waited on and
/// checked as [`exported`] checks one; the project it exported.
fn window_export(h: &mut H, out: &Path) -> Project {
    let project = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .clone();
    start_export(h, out);
    until(h, "the export to end", |s| !s.export.running());
    exported(&h.state().state, out).unwrap();
    project
}

/// Rung 4 from the window (M3 plan 4.2's rung 4, end to end; 22.1's
/// M3.11 row): 11.5's fixture's Fixed project, saved beside its file,
/// opened in a window and turned 90° in yaw onto the side seam through
/// its first key ([`turn`]), its sequence set to 1080 × 1080 flat in
/// libx264 and exported from the window: its file within rung 4's floor
/// for that cell (`RUNG4_FLAT_X264`) of the library's export of the
/// window's own project (`ExportJob::new`, `Export::start` and `wait`,
/// off the window's thread), every frame's luma PSNR and SSIM, the worst
/// held ([`common::matches_library`]). Then 360 at 3840 × 1920 in
/// libx265, held to `RUNG4_360_X265` the same way. Export's
/// tests/stitched.rs holds the library's export to the reference rig, so
/// that this rung reaches the reference through it.
///
/// Controls: the window's flat export and its 360 export with the
/// media's tune set to `Tune::default()` (`Edit::SetStitch`, as the
/// Stitch pane sets it), each given to the same check against the
/// library's export of the tuned project, must miss. Rung 4's other
/// controls (the stitched export of a fault's, the old order's, and one
/// lens's) are export's tests/stitched.rs's, on the library's export,
/// and aren't repeated.
///
/// In xtask's heavy set by its name (`xtask/src/heavy.rs`, Pat's choice
/// of 2026-12-01, DECISIONS D60): `cargo xtask check` skips it, and
/// `cargo xtask check --merge`, before every push to main, and `cargo
/// xtask heavy` run it.
#[test]
fn rung4_from_the_window_matches_the_library_export() {
    let _t = timed("rung4_from_the_window_matches_the_library_export");
    let _row = m311_row("rung4_from_the_window_matches_the_library_export");
    let fx = fixture();
    let out = common::tmp().join("rung4-window");
    // A copy of the Fixed project, in a folder of its own: the file's lock
    // would refuse another window of this binary that has `fx.fixed` open.
    let fixed = out.join("fixed.spherecut");
    elsewhere(|| {
        std::fs::create_dir_all(&out).unwrap();
        file::save(&fx.f.fixed, &fixed).unwrap();
    });
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, &fixed);
    common::until_stitched(&mut h);
    turn(&mut h, 90.0);

    // Flat, onto the side seam, in libx264.
    set_cell(&mut h, FLAT_1080, Codec::H264);
    let flat = out.join("flat.mp4");
    let began = Instant::now();
    let project = window_export(&mut h, &flat);
    let took = began.elapsed().as_secs_f64();
    let library = out.join("flat-library.mp4");
    let began = Instant::now();
    common::library_export(&project, &library);
    eprintln!(
        "the flat cell: the window's export {took:.3} s, the library's {:.3} s",
        began.elapsed().as_secs_f64()
    );
    let worst = elsewhere(|| {
        common::matches_library(
            "the window's flat export",
            &flat,
            &library,
            common::RUNG4_FLAT_X264,
        )
    })
    .unwrap();
    eprintln!("the window's flat export: the worst frame {worst:?}");

    // 360, in libx265.
    set_cell(&mut h, SPHERE_3840, Codec::Hevc);
    let sphere = out.join("360.mp4");
    let project = window_export(&mut h, &sphere);
    let sphere_library = out.join("360-library.mp4");
    common::library_export(&project, &sphere_library);
    let worst = elsewhere(|| {
        common::matches_library(
            "the window's 360 export",
            &sphere,
            &sphere_library,
            common::RUNG4_360_X265,
        )
    })
    .unwrap();
    eprintln!("the window's 360 export: the worst frame {worst:?}");

    // Control: the flat cell under Tune::default().
    set_cell(&mut h, FLAT_1080, Codec::H264);
    set_stitch(&mut h, Some(Tune::default()), None);
    let untuned = out.join("flat-default-tune.mp4");
    window_export(&mut h, &untuned);
    let why = must_fail(
        "the window's flat export under Tune::default() matches the library's",
        elsewhere(|| {
            common::matches_library(
                "the window's flat export under Tune::default()",
                &untuned,
                &library,
                common::RUNG4_FLAT_X264,
            )
        }),
    );
    eprintln!("the flat Tune::default() control: {why}");

    // Control: the 360 cell under Tune::default().
    set_cell(&mut h, SPHERE_3840, Codec::Hevc);
    let untuned = out.join("360-default-tune.mp4");
    window_export(&mut h, &untuned);
    let why = must_fail(
        "the window's 360 export under Tune::default() matches the library's",
        elsewhere(|| {
            common::matches_library(
                "the window's 360 export under Tune::default()",
                &untuned,
                &sphere_library,
                common::RUNG4_360_X265,
            )
        }),
    );
    eprintln!("the 360 Tune::default() control: {why}");
    finish(h);
}

/// Rung 4's flat cell: 1:1 at 1080, the smallest flat preset.
const FLAT_1080: Output = Output::Flat {
    aspect: Aspect::Square,
    short_side: 1080,
};

/// Rung 4's 360 cell: 3840 × 1920, the smallest 360 preset, centred
/// where the project looks.
const SPHERE_3840: Output = Output::Equirect {
    width: 3840,
    orientation: Orientation::IDENTITY,
};
