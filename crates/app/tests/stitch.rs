//! The window with a camera's pair (M3 plan 13.2 and 13.5): the open
//! flow's answers and their notices, a camera the table doesn't stitch,
//! "Treat as equirect" and "Stitch it", the stitched viewer held to the
//! still renderer (rung 5 of section 4.2, on 11.5's fixture), the
//! overview, Raw lenses, and the lock's notices. One window a test, on
//! lavapipe; rung 5 on the hardware adapter is Tier 2.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::doc::Doc;
use spherecut_app::inspector::{Editing, Field};
use spherecut_app::notices::{NoticeKind, USE_IT};
use spherecut_app::source::{self, STITCH_IT, TREAT_AS_EQUIRECT, table_geometry_edit};
use spherecut_app::stitch::StitchField;
use spherecut_app::{AppState, SpherecutApp};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{DualFisheye, INITIAL_VIEW, Media, Project, Source, file};
use spherecut_export::ExportError;
use spherecut_media::MediaError;
use spherecut_media::backend::{
    AudioDecode, AudioRequest, FfmpegBackend, MediaBackend, VideoDecode, VideoRequest,
    VideoStreamInfo,
};
use spherecut_media::doctor::Severity;
use spherecut_media::probe::{ProbeError, ProbeReport, probe};
use spherecut_media::project::{
    Superseded, camera_source, project_media, superseded_by_table, table_geometry,
};
use spherecut_playback::{LockStatus, PlayState};
use spherecut_sphere::rig::{Binding, Geometry, Rig, Status, Tune};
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

/// Whether `s`'s notice of `kind` is up and shown, and only one is.
fn shown(s: &AppState, kind: &NoticeKind) -> Result<(), String> {
    if count(s, kind) != 1 {
        return Err(format!("{} {kind:?} notices", count(s, kind)));
    }
    if !s.notices.shown().iter().any(|n| n.kind == *kind) {
        return Err(format!("the {kind:?} notice isn't shown"));
    }
    Ok(())
}

/// Whether no notice of `kind` is shown, up or not.
fn not_shown(s: &AppState, kind: &NoticeKind) -> Result<(), String> {
    match s.notices.shown().iter().find(|n| n.kind == *kind) {
        Some(n) => Err(format!("shown: {:?}", n.copy_text())),
        None => Ok(()),
    }
}

/// Whether the GeometryProvisional notice is shown, once, of Severity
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

/// Whether the StitchIt notice has its button, by its label, while the
/// shown notices without an action have none: the action buttons are
/// as many as the shown notices with an action, and fewer than the
/// shown notices.
fn offered(h: &H) -> Result<(), String> {
    let s = &h.state().state;
    shown(s, &NoticeKind::StitchIt)?;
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

/// Whether the export to `out` was refused, naming the file's lenses,
/// with nothing written.
fn refused(s: &AppState, out: &Path) -> Result<(), String> {
    if s.export.running() {
        return Err("the export runs".into());
    }
    match &s.export.last {
        Some(Err(ExportError::Invalid(why)))
            if why.contains("is a camera's raw file, its 2 lenses side by side") => {}
        other => return Err(format!("not refused naming the lenses: {other:?}")),
    }
    if out.exists() {
        return Err(format!("{} was written", out.display()));
    }
    Ok(())
}

/// Whether the export window says the stitched export waits, and its
/// Start starts none.
fn start_waits(h: &mut H) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    h.step();
    assert!(h.state().state.export.open);
    h.get_by_label("Stitched export arrives with M3.11");
    h.get_by_label("Start").click();
    h.step();
    assert!(!h.state().state.export.running(), "a lens exported as 360");
    h.get_by_label("Close").click();
    h.step();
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
/// the export window's Start starts none and an export started as the
/// smoke run starts its own is refused, naming the lenses, with nothing
/// written. Then Edit ▸ Treat as equirect, through the menu: the source
/// is equirect, the pair isn't stitched, "Stitch it" is on offer, the
/// history has one step more under its label, and the export is refused
/// as before; one undo gives the very source back, stitched, with no
/// offer, and the dismissed notice stays dismissed. A change of the
/// Stitch pane under way is let go by `end_look`. Then a project of that
/// source under `Status::User`, and the grid clip. Controls: the let-go
/// check on the fields as planted; the provisional check on the user's
/// project; the item's "enabled" check and the export's refusal check on
/// the grid, whose export runs until it is cancelled; the undo's check
/// before the undo; the not-shown check on a "Treat as equirect" and its
/// undo made before the notice was dismissed.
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

    // The export of the stitched pair waits for M3.11.
    start_waits(&mut h);
    let lens = out.join("stitched.mp4");
    start_export(&mut h, &lens);
    refused(&h.state().state, &lens).unwrap();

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
    start_waits(&mut h);
    let flat = out.join("treated.mp4");
    start_export(&mut h, &flat);
    refused(&h.state().state, &flat).unwrap();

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
        refused(&h.state().state, &view),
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
