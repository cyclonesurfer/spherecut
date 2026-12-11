//! The Stitch pane's Profile line (M3 plan 13.3, 17): Save profile as…,
//! Apply… (13.3's "Apply ▾") and Use for this camera, each stitch profile
//! job off the UI thread, and a new project of the same camera opening
//! with its default, with a notice and an undo. One window, on lavapipe.
//!
//! Budget (4.1 rule 5, 19.6): unit (b)'s 1.3 s share of 19.6's "exposure
//! and profiles ≤ 3 s each", for crates/app/src/profile.rs's unit tests,
//! this binary's window and tests/never_blocks_profile.rs's, is past with
//! this window alone: three runs of the binary alone printed 2.95, 2.84
//! and 2.95 s (real 3.23 to 3.37 s; user 5.96 to 6.28 s, sys 0.59 to 0.65
//! s, on lavapipe, no other build running), since a window costs about
//! 1.3 s here, its start building the rig's pipelines, and this one opens
//! the camera's file three times: the second clip's open printed 0.20 to
//! 0.23 s. The M3.16 review's steps (P19's undo and redo of recal's step,
//! P7's refused name and Replace over a damaged file, P6's edit and undo
//! over the default's step) took it from the 2.05 to 2.20 s it printed
//! before them. The overrun is reported, never met by cutting a check, a
//! control, a fixture or a window.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use spherecut_app::doc::Doc;
use spherecut_app::notices::{NoticeAction, NoticeKind};
use spherecut_app::profile::{
    APPLY_MENU, NO_CURRENT, NO_ROOT, PROFILE_NAME, ProfileHold, READING, REPLACE, SAVE_AS,
    SAVE_BUTTON, SAVE_WINDOW, TAKEN, UNDO, USE_FOR_CAMERA, apply_label,
};
use spherecut_app::stitch::{DISTANCE_STEP, StitchField};
use spherecut_app::{AppState, SpherecutApp};
use spherecut_camera::profile as store;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::DualFisheye;
use spherecut_media::Source;
use spherecut_media::backend::FfmpegBackend;
use spherecut_media::doctor::Severity;
use spherecut_synth::project::fixture_tune;
use spherecut_testkit::control::must_fail;

/// The binary's share, in seconds, of M3 plan 19.6's profiles row: printed
/// against, never enforced.
const BUDGET_S: f64 = 1.3;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its share. The tests run side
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
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s share of profiles' 3 s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

type H = Harness<'static, SpherecutApp>;

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(20);

/// A factory recalibration's hash: 16 lowercase hex digits, not the small
/// file's own.
const RECALIBRATED: &str = "0123456789abcdef";

/// Step until `done` holds of the window, its widgets among it, or fail
/// after [`WAIT`] saying `what`.
fn until(h: &mut H, what: &str, mut done: impl FnMut(&H) -> bool) {
    let start = Instant::now();
    loop {
        h.step();
        if done(h) {
            return;
        }
        assert!(start.elapsed() < WAIT, "{what}: not within {WAIT:?}");
        common::pace(Duration::from_millis(5));
    }
}

/// Step until `check` passes of the window, as [`until`] does, or fail
/// after [`WAIT`] saying `what` and what `check` last found.
fn until_ok(h: &mut H, what: &str, check: impl Fn(&H) -> Result<(), String>) {
    let start = Instant::now();
    loop {
        h.step();
        let last = match check(h) {
            Ok(()) => return,
            Err(e) => e,
        };
        assert!(
            start.elapsed() < WAIT,
            "{what}: not within {WAIT:?}: {last}"
        );
        common::pace(Duration::from_millis(5));
    }
}

fn state(h: &H) -> &AppState {
    &h.state().state
}

fn doc(h: &H) -> &Doc {
    state(h).reframe.doc.as_ref().expect("a project")
}

/// The open project's camera source, as it is stored.
fn camera(h: &H) -> DualFisheye {
    doc(h).camera().expect("a camera's source").clone()
}

/// The history's steps done.
fn done(h: &H) -> usize {
    doc(h).history.cursor()
}

/// The Profile line's control `label` pressed through AccessKit, as
/// tests/reframe2.rs presses one: the line is the last of the pane's
/// `ScrollArea`, and an AccessKit click needs no scroll.
fn press(h: &mut H, label: &str) {
    h.get_by_role_and_label(Role::Button, label)
        .click_accesskit();
}

/// Whether the open project opened with the stitch profile `name` as its
/// camera's default (M3 plan 17): its source naming it, one step,
/// labelled as its apply, the project clean, and the Info notice naming
/// it, with its Undo button.
fn opened_with(h: &H, name: &str) -> Result<(), String> {
    let doc = doc(h);
    let named = camera(h).profile.map(|p| p.name);
    if named.as_deref() != Some(name) {
        return Err(format!("the source's profile is {named:?}"));
    }
    let (steps, label) = (doc.history.cursor(), doc.undo_label());
    if steps != 1 || label != Some(apply_label(name)) {
        return Err(format!("{steps} steps, the last {label:?}"));
    }
    if doc.dirty() {
        return Err("the project is dirty".to_owned());
    }
    let words = format!("Opened with this camera's stitch profile {name}");
    match state(h).notices.get(&NoticeKind::Profile) {
        Some(n)
            if n.severity == Severity::Info
                && n.what == words
                && n.action == Some(NoticeAction::UndoProfile)
                && !n.dismissed => {}
        other => return Err(format!("the profile notice is {other:?}")),
    }
    match h.query_by_role_and_label(Role::Button, UNDO) {
        Some(_) => Ok(()),
        None => Err("no Undo button".to_owned()),
    }
}

/// Whether the Profile line's button `label` is disabled and says `why`
/// as its AccessKit description, read with no hover and no tooltip delay,
/// as tests/stitch_pane.rs reads a seam row's reason.
fn disabled_saying(h: &H, label: &str, why: &str) -> Result<(), String> {
    let button = h.get_by_role_and_label(Role::Button, label);
    let node = button.accesskit_node();
    match (node.is_disabled(), node.description()) {
        (true, Some(d)) if d == why => Ok(()),
        (off, d) => Err(format!("{label} disabled {off}, described {d:?}")),
    }
}

/// Whether the open menu lists no stitch profile named `name`.
fn not_listed(h: &H, name: &str) -> Result<(), String> {
    match h.query_by_role_and_label(Role::Button, name) {
        None => Ok(()),
        Some(_) => Err(format!("{name} is listed")),
    }
}

/// Whether the history is still at `steps` and the source `source`.
fn unchanged(h: &H, steps: usize, source: &DualFisheye) -> Result<(), String> {
    let now = done(h);
    if now != steps {
        return Err(format!("{now} steps, not {steps}"));
    }
    if camera(h) != *source {
        return Err("the source changed".to_owned());
    }
    Ok(())
}

/// Whether the source names no stitch profile.
fn cleared(h: &H) -> Result<(), String> {
    match camera(h).profile {
        None => Ok(()),
        Some(p) => Err(format!("the source still names {}", p.name)),
    }
}

/// Whether the save window asks [`TAKEN`].
fn asks_replace(h: &H) -> bool {
    h.query_by_label(TAKEN).is_some()
}

/// Whether the save window is up.
fn save_window_up(h: &H) -> bool {
    h.query_by_label(SAVE_WINDOW).is_some()
}

/// `text` typed into the save window's name field, focused first, until
/// the field's value is one `typed` takes.
fn type_into(h: &mut H, text: &str, typed: impl Fn(&str) -> bool) {
    h.get_by_role_and_label(Role::TextInput, PROFILE_NAME)
        .focus();
    until(h, "the name's field focused", |h| {
        h.get_by_role_and_label(Role::TextInput, PROFILE_NAME)
            .is_focused()
    });
    h.get_by_role_and_label(Role::TextInput, PROFILE_NAME)
        .type_text(text);
    until(h, &format!("{text:?} typed"), |h| {
        h.get_by_role_and_label(Role::TextInput, PROFILE_NAME)
            .value()
            .is_some_and(|v| typed(&v))
    });
}

/// [`SAVE_AS`] pressed and `name` typed into the window's field.
fn type_name(h: &mut H, name: &str) {
    press(h, SAVE_AS);
    until(h, "the save window", |h| {
        save_window_up(h)
            && h.query_by_role_and_label(Role::TextInput, PROFILE_NAME)
                .is_some()
    });
    type_into(h, name, |v| v == name);
}

/// [`SAVE_AS`] pressed, `name` typed into the window's field and
/// [`SAVE_BUTTON`] pressed.
fn save_as(h: &mut H, name: &str) {
    type_name(h, name);
    press(h, SAVE_BUTTON);
}

/// The names in the camera's folder `folder`, sorted.
#[expect(clippy::disallowed_methods, reason = "a test lists a folder")]
fn names_in(folder: &Path) -> Vec<std::ffi::OsString> {
    let mut names: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    names.sort();
    names
}

/// The bytes of the file at `path`, read as they are: `camera::profile`'s
/// own reads call `may_block`, which panics on the marked thread.
#[expect(clippy::disallowed_methods, reason = "a test reads a file")]
fn bytes_of(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap()
}

/// Whether the open project's source is `source`, whole; if not, the
/// fields that differ, by their names in the project file.
fn whole(h: &H, source: &DualFisheye) -> Result<(), String> {
    let now = camera(h);
    if now == *source {
        return Ok(());
    }
    let fields = |d: &DualFisheye| match serde_json::to_value(d) {
        Ok(serde_json::Value::Object(m)) => m,
        other => panic!("a source as JSON: {other:?}"),
    };
    let (now, was) = (fields(&now), fields(source));
    let differ: Vec<&String> = now.keys().filter(|k| now.get(*k) != was.get(*k)).collect();
    Err(format!("the source differs in {differ:?}"))
}

/// Whether the Profile notice is up with no [`UNDO`] button: the
/// default's notice once its step is no longer the one on top.
fn up_with_no_undo(h: &H) -> Result<(), String> {
    let up = state(h)
        .notices
        .get(&NoticeKind::Profile)
        .is_some_and(|n| !n.dismissed);
    let undo = h.query_by_role_and_label(Role::Button, UNDO).is_some();
    match (up, undo) {
        (true, false) => Ok(()),
        _ => Err(format!("the notice up {up}, Undo shown {undo}")),
    }
}

/// The Profile line in one window on the small camera file (M3 plan 13.3,
/// 17; design 3.2's test; 17's tests 2 and 5 in the window), over a root
/// of the test's own holding `recal` (a factory recalibration of the
/// file's camera with synth's fixture tune), `other` (another serial's,
/// in that serial's folder) and `broken.json` (not JSON). The first
/// project opens with the made tune and no profile, and Use for this
/// camera, disabled, says why; with no root for a pass, all three
/// buttons say why instead. Apply… reads the camera's folder, shown
/// reading while its job is held at a hold of the test's: `recal`
/// enabled, `broken` disabled with the store's words, `other` not listed.
/// `broken` chosen changes nothing; `recal` chosen is one step, "Apply
/// profile recal", with its tune and reference and the other
/// calibration's warning naming both hashes and not the profile; undone,
/// the made source comes back whole, and redone, recal's applied one. A
/// hand edit of the distance clears the profile, and undo gives it back.
/// Save profile as… "mine" saves with no question; "mine" again asks
/// Replace it?, and Cancel writes nothing. With mine.json damaged, a
/// blank name is refused in check_name's words with the window up and no
/// job; "mine" in the same field asks Replace it?, and Replace writes a
/// stitch profile over the damaged file. Use for this camera marks
/// "mine"; the file opened again opens with it, one clean step and its
/// notice, whose Undo shows only while that step is on top (a distance
/// edit over it takes the button away and leaves the notice; undone back
/// to it, the button is there again) and takes the made source back
/// whole; and another clip of the camera, the file copied under its own
/// name into a folder of its own, opens with it too (the Summary's
/// "later clips from the camera open with it"). Let go, the store names
/// "mine" the default and its file's reference is the one the project
/// held.
///
/// Every Profile-line press goes through AccessKit ([`press`]).
/// Controls: the first project's "opened with" check; the "no root"
/// check with the root given back; the "not listed" check on `recal`;
/// the "unchanged" check on recal's step; the "whole" check on recal's
/// step; the "cleared" check on recal's step; the "Replace it?" check on
/// the first save of "mine"; the "no current profile" check once "mine"
/// is saved; the refusal check before Save profile is pressed; the "no
/// Undo" check with the default's step on top; and the second clip's
/// "media" check on the small file's reopened project.
#[test]
fn the_profile_line_saves_applies_and_marks_and_a_new_project_opens_with_the_default() {
    let _time =
        timed("the_profile_line_saves_applies_and_marks_and_a_new_project_opens_with_the_default");

    // Unmarked: the camera's source and the root's stitch profiles.
    let small = common::insv_small();
    let report = spherecut_media::probe::probe(small).unwrap();
    let source = spherecut_media::project::camera_source(Source::path(small), &report)
        .unwrap()
        .expect("a source");
    assert_ne!(source.calibration.hash, RECALIBRATED, "the file's own hash");
    let root = common::tmp().join("profile-line");
    if root.exists() {
        std::fs::remove_dir_all(&root).unwrap();
    }
    let mut recal = store::of_source("recal", &source, 0).unwrap();
    recal.tune = fixture_tune();
    recal.calibration_hash = RECALIBRATED.to_owned();
    assert_ne!(recal.tune, source.tune, "another tune than the made one");
    let recal_saved = store::save(&root, &recal).unwrap();
    let mut theirs = source.clone();
    theirs.camera.serial = Some("SYNTH00002".to_owned());
    store::save(&root, &store::of_source("other", &theirs, 0).unwrap()).unwrap();
    let folder = store::folder(&root, &source.camera).unwrap();
    std::fs::write(folder.join("broken.json"), b"{ not a stitch profile").unwrap();
    let damaged = store::list(&root, &source.camera)
        .unwrap()
        .into_iter()
        .find(|l| l.name == "broken")
        .expect("broken listed")
        .read
        .expect_err("broken unread")
        .to_string();
    let hold = Arc::new(ProfileHold::new());
    // A second clip of the camera: the small file copied under its own
    // name into a folder of its own, the same serial and calibration at
    // another path.
    let second_clip = {
        let dir = common::tmp().join("profile-second-clip");
        std::fs::create_dir_all(&dir).unwrap();
        let to = dir.join(small.file_name().unwrap());
        std::fs::copy(small, &to).unwrap();
        to
    };

    // The window, on a thread now marked as the UI's.
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let mut parts = common::parts(&gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![small.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let mut app = SpherecutApp::new(parts);
    app.state.profile_root = Some(root.clone());
    let mut h: H = common::harness(app, &rs, [960.0, 600.0], 1.0);

    // The first project: the made tune, no profile, no profile notice.
    common::until_stitched(&mut h);
    let made = camera(&h);
    assert_eq!(made.tune, source.tune, "the first project's tune");
    assert_eq!(made.profile, None, "the first project's profile");
    assert!(
        state(&h).notices.get(&NoticeKind::Profile).is_none(),
        "a profile notice on the first project"
    );
    must_fail(
        "the first project opened with a profile, none marked",
        opened_with(&h, "mine"),
    );

    // The Stitch tab. Nothing saved or applied: Use for this camera says
    // why it can't be pressed; with no root for a pass, all three do.
    h.get_by_role_and_label(Role::Button, "Stitch").click();
    h.step();
    h.step();
    if let Err(e) = disabled_saying(&h, USE_FOR_CAMERA, NO_CURRENT) {
        panic!("no current profile: {e}");
    }
    h.state_mut().state.profile_root = None;
    h.step();
    for label in [APPLY_MENU, SAVE_AS, USE_FOR_CAMERA] {
        if let Err(e) = disabled_saying(&h, label, NO_ROOT) {
            panic!("no root: {e}");
        }
    }
    h.state_mut().state.profile_root = Some(root.clone());
    h.step();
    must_fail(
        "Apply… with the root given back, read as none",
        disabled_saying(&h, APPLY_MENU, NO_ROOT),
    );

    // Apply…, its listing held, then let go.
    h.state_mut().state.controls.profile_hold = Some(hold.clone());
    press(&mut h, APPLY_MENU);
    until(
        &mut h,
        "Reading profiles… while the listing is held",
        |h| h.query_by_label(READING).is_some() && hold.waiting() == 1,
    );
    hold.release();
    until(&mut h, "the listing", |h| {
        h.query_by_role_and_label(Role::Button, "recal").is_some()
    });
    assert!(h.query_by_label(READING).is_none(), "reading, listed");
    let recal_node = h.get_by_role_and_label(Role::Button, "recal");
    assert!(!recal_node.accesskit_node().is_disabled(), "recal disabled");
    let broken = h.get_by_role_and_label(Role::Button, "broken");
    let node = broken.accesskit_node();
    assert!(node.is_disabled(), "broken enabled");
    assert_eq!(node.description(), Some(damaged.clone()), "broken's words");
    if let Err(e) = not_listed(&h, "other") {
        panic!("another serial's stitch profile: {e}");
    }
    must_fail("recal, which is listed", not_listed(&h, "recal"));

    // broken chosen: nothing changes.
    let before = done(&h);
    press(&mut h, "broken");
    for _ in 0..5 {
        h.step();
    }
    if let Err(e) = unchanged(&h, before, &made) {
        panic!("broken chosen: {e}");
    }

    // recal chosen: one step, its tune and reference, both hashes.
    press(&mut h, "recal");
    until(&mut h, "recal applied", |h| done(h) == before + 1);
    let label = doc(&h).undo_label();
    assert_eq!(
        label.as_deref(),
        Some("Apply profile recal"),
        "recal's step"
    );
    let applied = camera(&h);
    assert_eq!(applied.tune, recal.tune, "recal's tune");
    assert_eq!(
        applied.profile,
        Some(recal_saved.reference.clone()),
        "recal's reference"
    );
    let warning = state(&h)
        .notices
        .get(&NoticeKind::Profile)
        .expect("the other calibration's warning")
        .clone();
    let words = format!("{} {}", warning.what, warning.impact);
    assert_eq!(warning.severity, Severity::Warning, "{words}");
    assert!(
        words.contains(RECALIBRATED) && words.contains(&source.calibration.hash),
        "both hashes: {words}"
    );
    assert!(!words.contains("recal"), "the profile named: {words}");
    must_fail(
        "recal's step taken as unchanged",
        unchanged(&h, before, &made),
    );
    // Undo gives the made source back whole, and redo recal's (the M3.16
    // review's P19).
    must_fail("recal's step taken as the made source", whole(&h, &made));
    h.state_mut().state.undo();
    until(&mut h, "recal's step undone", |h| done(h) == before);
    if let Err(e) = whole(&h, &made) {
        panic!("recal's step undone: {e}");
    }
    h.state_mut().state.redo();
    until(&mut h, "recal's step redone", |h| done(h) == before + 1);
    if let Err(e) = whole(&h, &applied) {
        panic!("recal's step redone: {e}");
    }

    // A hand edit of the distance clears the profile; undo gives it back.
    must_fail("recal's step taken as cleared", cleared(&h));
    let q = 0.5;
    assert_ne!(q, recal.tune.q_per_m);
    h.get_by_role_and_label(Role::Slider, StitchField::Distance.label())
        .set_value_accesskit(q);
    until(&mut h, "the distance set", |h| done(h) == before + 2);
    assert_eq!(doc(&h).undo_label().as_deref(), Some(DISTANCE_STEP));
    if let Err(e) = cleared(&h) {
        panic!("a hand edit after an apply: {e}");
    }
    let edited = camera(&h).tune;
    assert_ne!(edited.q_per_m, recal.tune.q_per_m, "the distance");
    assert_eq!(
        spherecut_sphere::rig::Tune {
            q_per_m: recal.tune.q_per_m,
            ..edited
        },
        recal.tune,
        "recal's tune but for the distance"
    );
    h.state_mut().state.undo();
    until(&mut h, "the hand edit undone", |h| done(h) == before + 1);
    assert_eq!(
        camera(&h).profile,
        Some(recal_saved.reference.clone()),
        "recal's step back"
    );

    // Save profile as… "mine": no question on the way.
    let mine = folder.join("mine.json");
    save_as(&mut h, "mine");
    let mut asked = false;
    until(&mut h, "mine saved", |h| {
        asked |= asks_replace(h);
        !state(h).reframe.profile_pending() && !save_window_up(h)
    });
    must_fail("Replace it? on mine's first save", asked);
    assert!(mine.exists(), "mine.json in the camera's folder");
    must_fail(
        "Use for this camera with mine current, read as having none",
        disabled_saying(&h, USE_FOR_CAMERA, NO_CURRENT),
    );
    let written = std::fs::metadata(&mine).unwrap().modified().unwrap();

    // "mine" again: Replace it?, and Cancel writes nothing.
    save_as(&mut h, "mine");
    until(&mut h, "Replace it?", asks_replace);
    h.get_by_role_and_label(Role::Button, "Cancel")
        .click_accesskit();
    until(&mut h, "the save window closed", |h| !save_window_up(h));
    for _ in 0..5 {
        h.step();
    }
    assert!(!state(&h).reframe.profile_pending(), "a job after Cancel");
    let now = std::fs::metadata(&mine).unwrap().modified().unwrap();
    assert_eq!(now, written, "mine.json written again after Cancel");

    // mine.json damaged, and a name check_name refuses: the window says
    // so in check_name's words and saves nothing; then "mine" in the same
    // field, Replace it?, and Replace writes over the damaged file (the
    // M3.16 review's P7).
    let damaged = b"{ not a stitch profile";
    std::fs::write(&mine, damaged).unwrap();
    let names = names_in(&folder);
    let refused = store::check_name("").unwrap_err().to_string();
    let says_refused = |h: &H| h.query_by_label(&refused).is_some();
    type_name(&mut h, "  ");
    must_fail("the refusal before Save profile", says_refused(&h));
    press(&mut h, SAVE_BUTTON);
    until(&mut h, "the name refused", says_refused);
    assert!(save_window_up(&h), "the window gone on a refused name");
    assert!(!state(&h).reframe.profile_pending(), "a job for it");
    assert_eq!(names_in(&folder), names, "the folder after a refused name");
    type_into(&mut h, "mine", |v| v.trim() == "mine");
    press(&mut h, SAVE_BUTTON);
    until(&mut h, "Replace it? over the damaged mine", asks_replace);
    press(&mut h, REPLACE);
    until(&mut h, "mine replaced", |h| {
        !state(h).reframe.profile_pending() && !save_window_up(h)
    });
    assert_ne!(bytes_of(&mine), damaged, "mine.json after Replace");
    store::parse(&bytes_of(&mine), Some("mine")).expect("mine.json parses");

    // Use for this camera: mine, the last saved, marked.
    press(&mut h, USE_FOR_CAMERA);
    h.step();
    until(&mut h, "mine marked", |h| {
        !state(h).reframe.profile_pending()
    });

    // The file opened again: the new project opens with mine.
    let s = &mut h.state_mut().state;
    s.open(small.to_path_buf());
    if s.reframe.confirm.is_some() {
        s.answer_confirm(false);
    }
    until(&mut h, "the second project", |h| {
        state(h).reframe.doc.as_ref().is_some_and(|d| !d.dirty()) && state(h).stitched()
    });
    if let Err(e) = opened_with(&h, "mine") {
        panic!("the second project: {e}");
    }
    let second = camera(&h);
    assert_eq!(second.tune, recal.tune, "mine's tune, recal's");

    // Its Undo only while its step is on top (the M3.16 review's P6): a
    // hand edit over it takes the button away and leaves the notice;
    // undone back to it, the button is there again.
    must_fail(
        "the default's step on top, read as offering no Undo",
        up_with_no_undo(&h),
    );
    h.get_by_role_and_label(Role::Slider, StitchField::Distance.label())
        .set_value_accesskit(q);
    until(&mut h, "the distance set over the default", |h| {
        done(h) == 2
    });
    // The tick that sees the new revision is a later frame's.
    until_ok(&mut h, "the default's Undo taken away", up_with_no_undo);
    h.state_mut().state.undo();
    until(&mut h, "the default's step on top again", |h| {
        done(h) == 1 && h.query_by_role_and_label(Role::Button, UNDO).is_some()
    });

    // Its Undo: the made source again, whole, the project dirty.
    press(&mut h, UNDO);
    until(&mut h, "the default undone", |h| {
        camera(h).tune == made.tune
    });
    assert_eq!(camera(&h).profile, None, "the profile after Undo");
    if let Err(e) = whole(&h, &made) {
        panic!("the default undone: {e}");
    }
    assert!(doc(&h).dirty(), "the project after Undo");

    // Another clip of the camera opens with mine too (the Summary's
    // "later clips from the camera open with it"); its media is the
    // copy's, which the "media" check tells from the small file's.
    let media_is = |h: &H, path: &Path| -> Result<(), String> {
        let at = doc(h).media().map(|m| m.path.clone());
        match at {
            Some(p) if p == path => Ok(()),
            other => Err(format!("the media is at {other:?}, not {}", path.display())),
        }
    };
    let e = must_fail(
        "the reopened small file's project, read as the second clip's",
        media_is(&h, &second_clip),
    );
    eprintln!("  control: {e}");
    let began = Instant::now();
    let s = &mut h.state_mut().state;
    s.open(second_clip.clone());
    if s.reframe.confirm.is_some() {
        s.answer_confirm(false);
    }
    until(&mut h, "the second clip's project", |h| {
        state(h).reframe.doc.as_ref().is_some_and(|d| !d.dirty()) && state(h).stitched()
    });
    common::until_stitched(&mut h);
    eprintln!(
        "the second clip opened in {:.3} s",
        began.elapsed().as_secs_f64()
    );
    if let Err(e) = media_is(&h, &second_clip) {
        panic!("the second clip: {e}");
    }
    if let Err(e) = opened_with(&h, "mine") {
        panic!("the second clip: {e}");
    }
    assert_eq!(camera(&h).tune, recal.tune, "the second clip: mine's tune");
    assert_eq!(
        camera(&h).profile,
        second.profile,
        "the second clip: mine's reference"
    );

    // Let go; then, unmarked, the store's own answers.
    drop(h);
    unmark_ui_thread();
    let marked = store::default_of(&root, &source.camera)
        .unwrap()
        .expect("a default");
    assert_eq!(marked.profile.name, "mine", "the camera's default");
    let loaded = store::load(Path::new(&mine)).unwrap();
    assert_eq!(
        Some(loaded.reference),
        second.profile,
        "the second project's reference"
    );
}
