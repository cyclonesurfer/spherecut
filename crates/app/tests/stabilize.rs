//! The Stabilize pane and the viewer's stabilisation (M4.9, integration
//! design 5.1 to 5.3 and 6.3): one window a test. The layout's test needs
//! no window; the rest are unit 9A's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use egui_tiles::{Container, Tile, Tiles, Tree};
use spherecut_app::Pane;
use spherecut_app::app::with_every_pane;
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

/// The pane's mode Off to Lock is one edit, undone in one step, labelled
/// "Stabilize: Lock". Control: setting it as two edits takes two undos.
#[test]
#[ignore = "M4 unit 9A"]
fn the_pane_sets_lock_in_one_undo_step() {
    todo!()
}

/// The Smoothing drag is one `Gesture`, previewed through
/// `Doc.stabilize_preview` while held, the slider never waiting on the
/// job, and one undo step "Smoothing" when let go.
#[test]
#[ignore = "M4 unit 9A"]
fn the_smoothing_drag_is_one_gesture_and_previews() {
    todo!()
}

/// The viewer's `DrawKey` orientation is `S⁻¹ q` at the presented frame's
/// clip time. Control: `S` at the output's time instead differs.
#[test]
#[ignore = "M4 unit 9A"]
fn the_viewer_draws_through_s() {
    todo!()
}

/// "Lock here" sets `reference_s` to the playhead's clip time, one edit
/// "Lock here", in Lock only.
#[test]
#[ignore = "M4 unit 9A"]
fn lock_here_sets_the_reference_to_the_playhead() {
    todo!()
}

/// A media with no IMU (or not a camera's pair) has the pane's controls
/// off, with the words.
#[test]
#[ignore = "M4 unit 9A"]
fn a_file_without_imu_turns_the_pane_off_with_words() {
    todo!()
}

/// Sync stands aside while the viewer plays, reads through its own
/// decoder, and ends in one edit "Sync" or a worded refusal; Cancel stops
/// it at once. Control: a job that doesn't stand aside decodes while
/// playing.
#[test]
#[ignore = "M4 unit 9A"]
fn sync_stands_aside_while_playing_and_ends_in_one_edit() {
    todo!()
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
