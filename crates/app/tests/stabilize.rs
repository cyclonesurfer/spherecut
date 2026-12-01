//! The Stabilize pane and the viewer's stabilisation (M4.9, integration
//! design 5.1 to 5.3 and 6.3): one window a test, on lavapipe. The
//! layout's test needs no window.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::Role;
use egui::accesskit::Toggled;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use egui_tiles::{Container, Tile, Tiles, Tree};
use glam::{DQuat, DVec3};
use spherecut_app::app::with_every_pane;
use spherecut_app::doc::Doc;
use spherecut_app::jobs::Job;
use spherecut_app::notices::NoticeKind;
use spherecut_app::stabilize::{
    CANCEL_SYNC, LOCK_HERE, PANE, SMOOTHING, SMOOTHING_STEP, SYNC, SYNC_STEP, SyncEnd, Syncing,
    s_at,
};
use spherecut_app::{AppState, Pane, SpherecutApp};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{Edit, MediaId, Stabilize, StabilizeMode};
use spherecut_core::{Rational, Time};
use spherecut_media::backend::{FfmpegBackend, SeekMode};
use spherecut_synth::insv::{InsvSpec, Records, write_insv};
use spherecut_synth::lens::{Motion, Turn, x5_like};
use spherecut_testkit::control::must_fail;

/// eframe's storage in memory: what `run` saves the tiles to and reads
/// them back from, by the same `set_value` and `get_value`.
#[derive(Default)]
struct Memory(HashMap<String, String>);

impl eframe::Storage for Memory {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }

    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.to_owned(), value);
    }

    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }

    fn flush(&mut self) {}
}

/// M3's layout, before the Stabilize pane: the viewer, and beside it the
/// tabs of Info, Inspector, Doctor and Files over those of Curves, Sphere
/// and Stitch.
fn m3_layout() -> Tree<Pane> {
    let mut tiles = Tiles::default();
    let viewer = tiles.insert_pane(Pane::Viewer);
    let mut tabs = |panes: &[Pane]| {
        let panes = panes.iter().map(|p| tiles.insert_pane(*p)).collect();
        tiles.insert_tab_tile(panes)
    };
    let upper = tabs(&[Pane::Info, Pane::Inspector, Pane::Doctor, Pane::Files]);
    let lower = tabs(&[Pane::Curves, Pane::Sphere, Pane::Stitch]);
    let side = tiles.insert_vertical_tile(vec![upper, lower]);
    let root = tiles.insert_horizontal_tile(vec![viewer, side]);
    Tree::new(egui::Id::unique("m3 layout"), root, tiles)
}

/// The check: the tree holds the Stabilize pane once, in the tabs that
/// hold Curves, after Stitch, and every other pane once.
fn holds_the_pane_in_the_lower_row(tree: &Tree<Pane>) -> Result<(), String> {
    let count = |pane: Pane| {
        tree.tiles
            .iter()
            .filter(|(_, t)| matches!(t, Tile::Pane(p) if *p == pane))
            .count()
    };
    let place = |pane: Pane| {
        let tile = tree.tiles.find_pane(&pane)?;
        let parent = tree.tiles.parent_of(tile)?;
        match tree.tiles.get(parent) {
            Some(Tile::Container(Container::Tabs(t))) => {
                Some((parent, t.children.iter().position(|c| *c == tile)?))
            }
            _ => None,
        }
    };
    let every = std::iter::once(Pane::Viewer).chain(Pane::SIDE);
    let counts: Vec<_> = every.map(|p| (p, count(p))).collect();
    if counts.iter().any(|(_, n)| *n != 1) {
        return Err(format!("not every pane once: {counts:?}"));
    }
    match (
        place(Pane::Stabilize),
        place(Pane::Curves),
        place(Pane::Stitch),
    ) {
        (Some(s), Some(c), Some(st)) if s.0 == c.0 && s.1 > st.1 => Ok(()),
        (s, c, st) => Err(format!(
            "Stabilize at {s:?}; Curves at {c:?}, Stitch at {st:?}"
        )),
    }
}

/// A layout saved before the Stabilize pane opens, through eframe's own
/// storage as `run` saves and reads it (`Pane` is serde'd by name), and
/// gains the pane in the lower row, after Stitch in Curves' tabs; the
/// pane is in [`Pane::SIDE`] once, after Stitch, with its title. Control:
/// the saved layout as read, without `with_every_pane`, lacks it.
#[test]
fn an_old_layout_gains_the_pane() {
    assert_eq!(Pane::SIDE.last(), Some(&Pane::Stabilize));
    assert_eq!(Pane::Stabilize.title(), "Stabilize");

    let mut storage = Memory::default();
    eframe::set_value(&mut storage, "tiles", &m3_layout());
    let saved = storage
        .0
        .get("tiles")
        .expect("the layout was saved")
        .clone();
    assert!(!saved.contains("Stabilize"), "{saved}");
    let read = || eframe::get_value::<Tree<Pane>>(&storage, "tiles").expect("an M3 layout opens");
    holds_the_pane_in_the_lower_row(&with_every_pane(read())).unwrap();

    // Control.
    let why = must_fail(
        "the M3 layout as read, without with_every_pane",
        holds_the_pane_in_the_lower_row(&read()),
    );
    assert!(why.starts_with("not every pane once"), "{why}");
}

type H = Harness<'static, SpherecutApp>;

/// The longest a condition is waited on.
const WAIT: Duration = Duration::from_secs(30);

/// A window at 960 × 1000 points (the side's lower tabs then hold the
/// whole pane) on FfmpegBackend with `open` opened as
/// the command line opens it, on a thread now marked as the UI's.
fn window(gpu: &spherecut_render::Gpu, open: &Path) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let mut parts = common::parts(gpu, Arc::new(FfmpegBackend::new()));
    parts.open = vec![open.to_path_buf()];
    mark_ui_thread_with(OnBlock::Panic);
    let h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 1000.0], 1.0);
    (rs, h)
}

/// The harness dropped on the marked thread, and the mark taken off.
fn finish(h: H) {
    drop(h);
    unmark_ui_thread();
}

/// Step until `done` holds, or fail after [`WAIT`] saying `what`.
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

/// Step for `d`, checking `each` after every step.
fn steps_for(h: &mut H, d: Duration, mut each: impl FnMut(&H)) {
    let start = Instant::now();
    while start.elapsed() < d {
        h.step();
        each(h);
        common::pace(Duration::from_millis(5));
    }
}

fn state(h: &H) -> &AppState {
    &h.state().state
}

fn doc(h: &H) -> &Doc {
    state(h).reframe.doc.as_ref().expect("a project")
}

fn media(h: &H) -> MediaId {
    doc(h).media().unwrap().id
}

/// The open media's block, as stored.
fn block(h: &H) -> Stabilize {
    doc(h).media().unwrap().stabilize.clone()
}

/// The history's steps done.
fn done(h: &H) -> usize {
    state(h)
        .reframe
        .doc
        .as_ref()
        .map_or(0, |d| d.history.cursor())
}

/// Whether the history has one step more than `before`, labelled
/// `label`.
fn one_step(h: &H, before: usize, label: &str) -> Result<(), String> {
    let doc = doc(h);
    let now = doc.history.cursor();
    if now != before + 1 {
        return Err(format!("{now} steps after {before}"));
    }
    match doc.undo_label() {
        Some(l) if l == label => Ok(()),
        other => Err(format!("the last step is {other:?}, not {label:?}")),
    }
}

/// The open media's block set to `st` as the test's own step.
fn store(h: &mut H, label: &str, st: Stabilize) {
    let before = done(h);
    let id = media(h);
    let edits = [Edit::SetStabilize {
        media: id,
        stabilize: st,
    }];
    assert!(h.state_mut().state.edit(label, &edits));
    until(h, "the test's block stored", |h| done(h) == before + 1);
}

/// The block's stabiliser made and shown (or failed for it).
fn until_made(h: &mut H) {
    until(h, "the stabiliser made for the block", |h| {
        let s = state(h);
        s.stab.making.is_none()
            && s.stab
                .made_for
                .as_ref()
                .is_some_and(|w| w.stabilize == block(h))
    });
}

/// Bring a side pane's tab forward by clicking it.
fn tab(h: &mut H, title: &str) {
    h.get_by_role_and_label(Role::Button, title).click();
    until(h, &format!("the {title} tab forward"), |h| {
        h.query_by_role_and_label(Role::Button, title)
            .is_some_and(|b| b.accesskit_node().toggled() == Some(Toggled::True))
    });
}

/// The pane's control `label` of `role` scrolled to and clicked.
fn click(h: &mut H, role: Role, label: &str) {
    into_view(h, role, label);
    h.get_by_role_and_label(role, label).click();
}

/// Scroll the pane to its control `label` of `role` and step until it
/// lies still on screen, where a pointer reaches it.
fn into_view(h: &mut H, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    let (mut last, mut still) = (None, 0);
    until(h, &format!("{label} still in the pane"), |h| {
        let r = h
            .query_by_role_and_label(role, label)
            .and_then(|n| n.accesskit_node().bounding_box());
        still = if r.is_some() && last == r {
            still + 1
        } else {
            0
        };
        last = r;
        still >= 2
    });
}

/// Whether the pane holds a label containing `words`.
fn pane_says(h: &H, words: &str) -> Result<(), String> {
    let pane = h
        .query_by_label(PANE)
        .ok_or_else(|| "no Stabilize pane".to_owned())?;
    let texts: Vec<String> = pane
        .query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value().or(n.accesskit_node().label()))
        .collect();
    if texts.iter().any(|t| t.contains(words)) {
        Ok(())
    } else {
        Err(format!("the pane says {texts:?}, not {words:?}"))
    }
}

/// Whether control `label` of `role` is off.
fn off(h: &H, role: Role, label: &str) -> Result<(), String> {
    let n = h
        .query_by_role_and_label(role, label)
        .ok_or_else(|| format!("no {label}"))?;
    if n.accesskit_node().is_disabled() {
        Ok(())
    } else {
        Err(format!("{label} is on"))
    }
}

/// A frame's time on a 29.97 fps file.
fn frame(n: i64) -> Time {
    Time::seconds(Rational::new(n * 1001, 30000).unwrap())
}

/// The angle between two rotations, degrees.
fn angle(a: DQuat, b: DQuat) -> f64 {
    (a.dot(b).abs().min(1.0).acos() * 2.0).to_degrees()
}

/// `InsvSpec::small()` at 8 frames, its records those of 8, named
/// `name`, as `f` changes it, written once a binary into a folder of its
/// own.
fn small_of_8(name: &str, f: impl FnOnce(&mut InsvSpec)) -> PathBuf {
    let small = InsvSpec::small();
    let mut spec = InsvSpec {
        name: format!("{name}.insv"),
        frames: 8,
        records: Records::x5_like(
            std::slice::from_ref(&x5_like()),
            &small.calib,
            8,
            small.rate,
        ),
        ..small
    };
    f(&mut spec);
    write_insv(&spec, &common::tmp().join(name)).unwrap().master
}

/// The rig turning about the scene's up at 30° a second, its IMU
/// following (M4.8's synth).
fn turning() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        small_of_8("VID_20250101_120000_00_091", |spec| {
            spec.rig.motion = Motion {
                fps: spec.rate.as_rational().to_f64(),
                turns: vec![Turn {
                    start_s: 0.0,
                    end_s: 10.0,
                    axis: DVec3::Y,
                    deg_per_s: 30.0,
                }],
            };
        })
    })
}

/// A camera's file whose IMU record is empty.
fn no_imu() -> &'static Path {
    static FILE: OnceLock<PathBuf> = OnceLock::new();
    FILE.get_or_init(|| {
        small_of_8("VID_20250101_120000_00_092", |spec| {
            spec.records.imu.clear()
        })
    })
}

/// The pane's mode Off to Lock is one edit, undone in one step, labelled
/// "Stabilize: Lock", and the viewer then has its stabiliser. Control:
/// setting it as two edits takes two steps.
#[test]
fn the_pane_sets_lock_in_one_undo_step() {
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, common::insv_small());
    common::until_stitched(&mut h);
    tab(&mut h, "Stabilize");
    let before = done(&h);
    click(&mut h, Role::Button, "Lock");
    until(&mut h, "Lock stored", |h| {
        block(h).mode == StabilizeMode::Lock
    });
    one_step(&h, before, "Stabilize: Lock").unwrap();
    assert_eq!(
        block(&h),
        Stabilize {
            mode: StabilizeMode::Lock,
            ..Stabilize::default()
        },
        "only the mode changed"
    );
    until_made(&mut h);
    assert!(
        state(&h).stab.shown.is_some(),
        "{:?}",
        state(&h).stab.why_not
    );
    h.state_mut().state.undo();
    until(&mut h, "the undo", |h| block(h).mode == StabilizeMode::Off);
    assert_eq!(done(&h), before);
    until_made(&mut h);
    assert!(state(&h).stab.shown.is_none(), "Off shows no stabiliser");

    // Control: the same change as two edits.
    let lock = Stabilize {
        mode: StabilizeMode::Lock,
        ..Stabilize::default()
    };
    store(&mut h, "Stabilize: Lock", lock.clone());
    store(
        &mut h,
        "Stabilize: Lock",
        Stabilize {
            reference_s: 0.1,
            ..lock
        },
    );
    must_fail(
        "Lock set as two edits",
        one_step(&h, before, "Stabilize: Lock"),
    );
    finish(h);
}

/// The Smoothing drag is one `Gesture`, previewed through
/// `Doc.stabilize_preview` while held (the job making the preview's
/// stabiliser, the history unchanged), and one undo step "Smoothing" when
/// let go. Control: each value the drag passed recorded as its own step
/// is more than one.
#[test]
fn the_smoothing_drag_is_one_gesture_and_previews() {
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, common::insv_small());
    common::until_stitched(&mut h);
    tab(&mut h, "Stabilize");
    click(&mut h, Role::Button, "Follow heading");
    until(&mut h, "Follow stored", |h| {
        block(h).mode == StabilizeMode::Follow
    });
    until_made(&mut h);
    let before = done(&h);
    into_view(&mut h, Role::Slider, SMOOTHING);
    let rail = h.get_by_role_and_label(Role::Slider, SMOOTHING).rect();
    let at = |f: f32| egui::pos2(rail.left() + rail.width() * f, rail.center().y);
    h.hover_at(at(0.2));
    h.step();
    h.drag_at(at(0.2));
    h.step();
    let mut seen = Vec::new();
    for k in 1..=4 {
        h.hover_at(at(0.2 + 0.1 * k as f32));
        h.step();
        let p = doc(&h).stabilize_preview.clone();
        assert_eq!(done(&h), before, "the history moved during the drag");
        if let Some(p) = p {
            seen.push(p.smoothing_s);
        }
    }
    let held = doc(&h)
        .stabilize_preview
        .clone()
        .expect("a preview while held");
    assert!(held.smoothing_s > 4.0, "{held:?}");
    assert_eq!(
        block(&h).smoothing_s,
        1.0,
        "the project unchanged while held"
    );
    until(&mut h, "the preview's stabiliser made while held", |h| {
        state(h)
            .stab
            .made_for
            .as_ref()
            .is_some_and(|w| w.stabilize == held)
    });
    h.drop_at(at(0.6));
    h.step();
    until(&mut h, "the drag recorded", |h| done(h) > before);
    one_step(&h, before, SMOOTHING_STEP).unwrap();
    assert!(doc(&h).stabilize_preview.is_none());
    let stored = block(&h).smoothing_s;
    assert!((stored - 6.0).abs() < 0.3, "smoothing stored {stored}");
    eprintln!("the drag previewed {seen:?}, stored {stored}");

    // Control: each value seen as a step of its own.
    let mut steps = done(&h);
    for v in &seen {
        let st = Stabilize {
            smoothing_s: *v + 0.01,
            ..block(&h)
        };
        store(&mut h, SMOOTHING_STEP, st);
        steps += 1;
    }
    assert_eq!(done(&h), steps);
    must_fail(
        "the drag's values as steps of their own",
        one_step(&h, before, SMOOTHING_STEP),
    );
    finish(h);
}

/// The viewer's `DrawKey` orientation is `S⁻¹ q` at the presented frame's
/// clip time on a rig turning 30° a second under Lock; the overview's
/// too. Control: `S` at another time (the clip's start) differs.
#[test]
fn the_viewer_draws_through_s() {
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, turning());
    common::until_stitched(&mut h);
    store(
        &mut h,
        "Stabilize: Lock",
        Stabilize {
            mode: StabilizeMode::Lock,
            ..Stabilize::default()
        },
    );
    until_made(&mut h);
    assert!(
        state(&h).stab.shown.is_some(),
        "{:?}",
        state(&h).stab.why_not
    );
    let t = frame(6);
    h.state_mut().state.seek(t, SeekMode::Exact);
    until(&mut h, "frame 6 drawn", |h| {
        let s = state(h);
        s.shown.as_ref().is_some_and(|k| k.frames[0].time == t)
            && common::last_drawn(&rs) == s.shown
    });
    let s = state(&h);
    let key = s.shown.clone().unwrap();
    let drawn = s.stab.drawn.clone().expect("drawn through S");
    let q = s.view.q;
    assert!(
        angle(drawn.base.orientation, q) < 1e-9,
        "the base is the view"
    );
    let check = |at: f64| -> Result<(), String> {
        let want = (s_at(&s.stab, at).inverse() * q).normalize();
        let off = angle(key.view.orientation, want);
        if off < 1e-6 {
            Ok(())
        } else {
            Err(format!("the drawn view is {off}° from S⁻¹ q at {at} s"))
        }
    };
    check(t.to_secs_f64()).unwrap();
    let turn = angle(s_at(&s.stab, t.to_secs_f64()), s_at(&s.stab, 0.0));
    assert!(
        (turn - 6.0 * 30.0 * 1001.0 / 30000.0).abs() < 0.5,
        "S turned {turn}° from frame 0 to frame 6"
    );
    // The overview's view is the rig's equirect turned the same way.
    let ov = s.overview_frame.as_ref().map(|(_, k)| k.view.orientation);
    if let Some(o) = ov {
        assert!(angle(o, s_at(&s.stab, t.to_secs_f64()).inverse()) < 1e-6);
    }
    // `rig_view` is the drawn view.
    assert_eq!(s.rig_view(), Some(key.view));

    // Control: S at the clip's start.
    must_fail("S at the clip's start", check(0.0));
    finish(h);
}

/// "Lock here" sets `reference_s` to the frame on screen's clip time,
/// one edit "Lock here", in Lock only. Control: in Follow its click makes
/// no step.
#[test]
fn lock_here_sets_the_reference_to_the_playhead() {
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, common::insv_small());
    common::until_stitched(&mut h);
    tab(&mut h, "Stabilize");
    let t = frame(12);
    h.state_mut().state.seek(t, SeekMode::Exact);
    until(&mut h, "frame 12 on screen", |h| state(h).frame_time() == t);
    let at = |h: &H, before: usize| -> Result<(), String> {
        one_step(h, before, LOCK_HERE)?;
        let r = block(h).reference_s;
        if (r - t.to_secs_f64()).abs() < 1e-9 {
            Ok(())
        } else {
            Err(format!("reference_s {r}"))
        }
    };

    // Control: Follow.
    store(
        &mut h,
        "Stabilize: Follow heading",
        Stabilize {
            mode: StabilizeMode::Follow,
            ..Stabilize::default()
        },
    );
    let before = done(&h);
    off(&h, Role::Button, LOCK_HERE).unwrap();
    click(&mut h, Role::Button, LOCK_HERE);
    steps_for(&mut h, Duration::from_millis(200), |_| {});
    must_fail("Lock here in Follow", at(&h, before));

    store(
        &mut h,
        "Stabilize: Lock",
        Stabilize {
            mode: StabilizeMode::Lock,
            ..Stabilize::default()
        },
    );
    let before = done(&h);
    click(&mut h, Role::Button, LOCK_HERE);
    until(&mut h, "Lock here stored", |h| done(h) > before);
    at(&h, before).unwrap();
    finish(h);
}

/// A camera's file with no IMU has the pane's controls off, with the
/// motion's words. Control: before the pane is shown (and at Off) nothing
/// is read, so the words aren't there.
#[test]
fn a_file_without_imu_turns_the_pane_off_with_words() {
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, no_imu());
    common::until_stitched(&mut h);
    steps_for(&mut h, Duration::from_millis(200), |_| {});
    assert!(state(&h).stab.making.is_none() && state(&h).stab.motion.is_none());
    must_fail(
        "the words before the pane is shown",
        pane_says(&h, "no IMU in the file"),
    );
    tab(&mut h, "Stabilize");
    until(&mut h, "the pane's words", |h| {
        pane_says(h, "no IMU in the file").is_ok()
    });
    for word in ["Off", "Lock", "Follow heading", "Free"] {
        off(&h, Role::Button, word).unwrap();
    }
    off(&h, Role::Button, SYNC).unwrap();
    assert!(
        state(&h).notices.get(&NoticeKind::Motion).is_none(),
        "no notice at Off"
    );
    finish(h);
}

/// An equirect media (not a camera's pair) has the pane's mode off with
/// validate's words. Control: a Lock set through an edit is refused by
/// `validate` in the same words.
#[test]
fn an_equirect_media_turns_the_pane_off_with_validates_words() {
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, common::grid_clip());
    common::until_project(&mut h);
    tab(&mut h, "Stabilize");
    let words = "M4 stabilises a camera's dual-fisheye pair only";
    until(&mut h, "the pane's words", |h| pane_says(h, words).is_ok());
    off(&h, Role::Button, "Lock").unwrap();
    let id = media(&h);
    let lock = [Edit::SetStabilize {
        media: id,
        stabilize: Stabilize {
            mode: StabilizeMode::Lock,
            ..Stabilize::default()
        },
    }];
    let taken = h.state_mut().state.edit("Stabilize: Lock", &lock);
    must_fail(
        "Lock on an equirect media",
        if taken { Ok(()) } else { Err("refused") },
    );
    let n = state(&h).notices.get(&NoticeKind::Edit).expect("a notice");
    assert!(n.impact.contains(words), "{}", n.impact);
    finish(h);
}

/// Whether Sync has decoded nothing yet.
fn stood_aside(h: &H) -> Result<(), String> {
    let n = state(h)
        .stab
        .sync
        .as_ref()
        .map_or(0, |s| s.progress.load(std::sync::atomic::Ordering::Relaxed));
    if n == 0 {
        Ok(())
    } else {
        Err(format!("{n} frames decoded while playing"))
    }
}

/// Sync stands aside while the viewer plays, reads through its own
/// decoders, and ends in a worded refusal (a still rig gives no pairs to
/// fit) or one edit "Sync"; Cancel stops it at once. Control: a job that
/// doesn't stand aside decodes while playing.
#[test]
fn sync_stands_aside_while_playing_and_ends_in_one_edit() {
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, common::insv_small());
    common::until_stitched(&mut h);
    tab(&mut h, "Stabilize");
    let before = done(&h);

    // Playing loops, so that the clip's 1 s doesn't end a check.
    h.state_mut().state.reframe.looping = true;
    // Control: never aside, playing, it decodes; then Cancel.
    h.state_mut().state.stab.controls.sync_never_aside = true;
    h.state_mut().state.toggle_play();
    until(&mut h, "playing", |h| state(h).snapshot.want_play);
    click(&mut h, Role::Button, SYNC);
    until(&mut h, "Sync decoding while playing", |h| {
        let s = state(h);
        if !s.stab.syncing() {
            panic!(
                "Sync ended: {:?}",
                s.notices
                    .all()
                    .iter()
                    .map(|n| n.copy_text())
                    .collect::<Vec<_>>()
            );
        }
        stood_aside(h).is_err()
    });
    assert!(state(&h).snapshot.want_play, "playing");
    must_fail("a Sync that never stands aside", stood_aside(&h));
    click(&mut h, Role::Button, CANCEL_SYNC);
    h.step();
    assert!(!state(&h).stab.syncing(), "Cancel stops it at once");
    h.state_mut().state.toggle_play();
    until(&mut h, "paused", |h| !state(h).snapshot.want_play);

    // Standing aside while playing.
    h.state_mut().state.stab.controls.sync_never_aside = false;
    h.state_mut().state.seek(Time::ZERO, SeekMode::Exact);
    h.state_mut().state.toggle_play();
    until(&mut h, "playing", |h| state(h).snapshot.want_play);
    click(&mut h, Role::Button, SYNC);
    h.step();
    assert!(state(&h).stab.syncing());
    steps_for(&mut h, Duration::from_millis(800), |h| {
        if state(h).snapshot.want_play {
            stood_aside(h).unwrap();
        }
    });
    h.state_mut().state.toggle_play();
    let began = Instant::now();
    until(&mut h, "Sync's end", |h| !state(h).stab.syncing());
    eprintln!(
        "Sync of the 1 s clip ended {:.2} s after the viewer paused",
        began.elapsed().as_secs_f64()
    );
    let n = state(&h)
        .notices
        .get(&NoticeKind::Motion)
        .expect("Sync's refusal");
    assert_eq!(n.what, "Sync: not done");
    assert!(
        n.impact.contains("frame pairs turn between"),
        "{}",
        n.impact
    );
    assert_eq!(done(&h), before, "a refusal edits nothing");

    // An offset found is one edit "Sync".
    let id = media(&h);
    h.state_mut().state.stab.sync = Some(Syncing::of(id, Job::done(SyncEnd::Offset(12.5))));
    until(&mut h, "the offset stored", |h| done(h) > before);
    one_step(&h, before, SYNC_STEP).unwrap();
    assert_eq!(block(&h).sync_offset_ms, 12.5);
    finish(h);
}

/// M3.13's seam drag under Lock keeps its point within 0.5 px, routed
/// through `viewer::rig_view`.
#[test]
#[ignore = "M4 unit 9A: needs M3.13 merged (its seam drag)"]
fn a_seam_drag_under_lock_keeps_its_point() {
    todo!()
}

/// An LRV proxy's frame is stabilised at its master's clip time.
#[test]
#[ignore = "M4 unit 9A: needs M3.14 merged (proxies)"]
fn a_proxy_frame_is_stabilised_at_its_masters_time() {
    todo!()
}

/// `gui_smoke` stitched on clip 9 at 8K30 with Lock: ≥ 99 % presented, UI
/// p99 within refresh, 0 unpaired, every drawn frame's `S` the presented
/// frame's (`--smoke-stabilize lock`).
#[test]
#[ignore = "tier2: M4.10: needs a GPU (RADV), Vulkan Video and the X5 samples (odin)"]
fn gui_smoke_stitched_lock_8k30() {
    todo!("M4.10 (odin): write this row's body")
}

/// As [`gui_smoke_stitched_lock_8k30`] with Follow.
#[test]
#[ignore = "tier2: M4.10: needs a GPU (RADV), Vulkan Video and the X5 samples (odin)"]
fn gui_smoke_stitched_follow_8k30() {
    todo!("M4.10 (odin): write this row's body")
}
