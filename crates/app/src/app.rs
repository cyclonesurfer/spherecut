//! The app (M1 plan section 7.1): the tiles, the viewer and its
//! transport, the panes, the notices and the startup doctor check. All of
//! it is [`SpherecutApp::ui`], which takes an `egui::Ui` and no eframe
//! type, so that kittest drives the same code eframe does.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use egui_tiles::{Container, Tile, TileId, Tiles, Tree};
use spherecut_core::Time;
use spherecut_core::clock::Clock;
use spherecut_core::project::{Orientation, Source};
use spherecut_media::backend::{MediaBackend, SeekMode, VideoStreamInfo};
use spherecut_media::doctor::{DoctorReport, Issue, Severity};
use spherecut_playback::{
    AudioOutputFactory, HwPromise, HwSupport, LockSpec, LockStatus, PlayState, Player,
    PlayerConfig, PlayerEvent, PlayerParts, PlayerSnapshot, Presented, Repaint,
};
use spherecut_render::{DebugMode, Filter, Framing, Gpu, SlotGeom, ViewParams};
use spherecut_sphere::grab::{GrabFit, GrabStart};

use crate::doc::Doc;
use crate::fine_tune::SeamDragKind;
use crate::jobs::{Job, Poll};
use crate::keymap::{Action, Live};
use crate::notices::{
    LENSES_EAC_PAIR, LENSES_EQUIRECT, LENSES_NO_CAMERA, LENSES_OTHER_TRACKS, Notice, NoticeKind,
    Notices,
};
use crate::overlay::OverlayState;
use crate::panes::{FilesPane, InfoPane};
use crate::reframe::{Look, Reframe};
use crate::settings::{self, Settings};
use crate::smoke::SmokeDriver;
use crate::source::TREAT_AS_EQUIRECT;
use crate::transport::{self, Scrub};
use crate::view::{Preset, ViewState, ZOOM_PER_POINT, ZOOM_STEP};
use crate::viewer::{self, DrawKey, RawDraw, RawKey, ViewerCallback, ViewerSource};

/// A menu item's keys, shown at its right when it has any: an item with
/// none keeps the label it had before the shortcut map (M5.7), since an
/// empty shortcut text still joins egui's label of the button.
trait KeysText {
    fn keys_text(self, keys: String) -> Self;
}

impl KeysText for egui::Button<'_> {
    fn keys_text(self, keys: String) -> Self {
        if keys.is_empty() {
            self
        } else {
            self.shortcut_text(keys)
        }
    }
}

/// The panes the tiles hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    Viewer,
    Info,
    Doctor,
    Files,
    /// M2's (plan section 10.1).
    Inspector,
    Curves,
    Sphere,
    /// M3's (M3 plan section 13.3).
    Stitch,
    /// M4's (M4 design 5.2).
    Stabilize,
    /// M5's (m5-plan 6.1): under the viewer, shown while the window plays
    /// a sequence (`crate::timeline_pane::shown`).
    Timeline,
    /// M5's media bin (m5-plan 6.2, `crate::media_bin`): a side pane of
    /// the lower row, after [`Pane::SIDE`]'s, so that it sits under the
    /// Files pane it takes files from.
    Bin,
}

impl Pane {
    /// The side panes, in their tabs' order: [`Pane::UPPER`] of them in
    /// the upper tabs, the rest under them. The upper row is M2's, laid
    /// out to fit the side of a 960-point window; the lower row's four,
    /// Curves, Sphere, Stitch and Stabilize, are unmeasured there.
    pub const SIDE: [Pane; 8] = [
        Pane::Info,
        Pane::Inspector,
        Pane::Doctor,
        Pane::Files,
        Pane::Curves,
        Pane::Sphere,
        Pane::Stitch,
        Pane::Stabilize,
    ];
    pub const UPPER: usize = 4;
    /// The side panes added after [`Pane::SIDE`]'s, each at the end of
    /// the lower row: M5's bin (M5.6).
    pub const LATER: [Pane; 1] = [Pane::Bin];

    /// The lower row's panes, in their tabs' order: [`Pane::SIDE`]'s from
    /// [`Pane::UPPER`] on, then [`Pane::LATER`]'s.
    pub fn lower() -> Vec<Pane> {
        Pane::SIDE[Pane::UPPER..]
            .iter()
            .chain(&Pane::LATER)
            .copied()
            .collect()
    }

    pub fn title(self) -> &'static str {
        match self {
            Pane::Viewer => "Viewer",
            Pane::Info => "Info",
            Pane::Doctor => "Doctor",
            Pane::Files => "Files",
            Pane::Inspector => "Inspector",
            Pane::Curves => "Curves",
            Pane::Sphere => "Sphere",
            Pane::Stitch => "Stitch",
            Pane::Stabilize => "Stabilize",
            Pane::Timeline => "Timeline",
            Pane::Bin => "Bin",
        }
    }
}

/// Whether a drag that stopped this frame was let go with Escape, which
/// egui ends a drag on: it restores the start rather than keeping the
/// move (M2 plan section 4.3).
pub(crate) fn escaped(ui: &egui::Ui) -> bool {
    ui.input(|i| i.key_pressed(egui::Key::Escape))
}

/// Whether `a` and `b` name the same streams, in any order: the probe's
/// lenses in the file's order and a camera source's tracks, which name
/// the same two whichever comes first (M3 plan 11.1; `validate` asks only
/// that they differ and that the first is the media's video).
pub(crate) fn same_streams(a: &[usize], b: &[usize]) -> bool {
    let sorted = |s: &[usize]| {
        let mut v = s.to_vec();
        v.sort_unstable();
        v
    };
    sorted(a) == sorted(b)
}

/// One equirect frame for the viewer or the overview: with its media's
/// caps, `caps` and their revision as `crate::caps::of_media` gave them,
/// drawn by `fs_project_caps` and keyed by that revision; or with none,
/// `fs_project`'s frame as before M3.20.
fn one_capped(
    f: &spherecut_playback::ShownFrame,
    (caps, caps_rev): (Option<Arc<spherecut_render::caps::MediaCaps>>, u64),
    key: DrawKey,
) -> (ViewerSource, DrawKey) {
    match caps {
        Some(caps) => (
            ViewerSource::OneCaps {
                frame: f.gpu.clone(),
                caps,
            },
            DrawKey { caps_rev, ..key },
        ),
        None => (ViewerSource::One(f.gpu.clone()), key),
    }
}

/// The layout of section 7.2 with M2's, M3's and M4's tabs: the viewer,
/// and beside it the Info, Inspector, Curves, Sphere, Stitch, Stabilize,
/// Doctor and Files tabs, split 3 : 1; and M5's timeline under the
/// viewer, 2 : 1 (`viewer_column`), hidden until a project has more
/// than one clip, and M5's bin at the end of the lower tabs.
pub fn default_tree() -> Tree<Pane> {
    let mut tiles = Tiles::default();
    let viewer = tiles.insert_pane(Pane::Viewer);
    let timeline = tiles.insert_pane(Pane::Timeline);
    let viewer = viewer_column(&mut tiles, viewer, timeline);
    let upper = &Pane::SIDE[..Pane::UPPER];
    let lower = Pane::lower();
    let mut tabs = |panes: &[Pane]| {
        let panes = panes.iter().map(|p| tiles.insert_pane(*p)).collect();
        tiles.insert_tab_tile(panes)
    };
    let (upper, lower) = (tabs(upper), tabs(&lower));
    let side = tiles.insert_vertical_tile(vec![upper, lower]);
    let root = tiles.insert_horizontal_tile(vec![viewer, side]);
    if let Some(Tile::Container(Container::Linear(l))) = tiles.get_mut(root) {
        l.shares.set_share(viewer, 3.0);
        l.shares.set_share(side, 1.0);
    }
    Tree::new(egui::Id::unique("spherecut-tiles"), root, tiles)
}

/// The viewer over the timeline, 2 : 1: the column the viewer's tile
/// takes in the layout (m5-plan 6.1).
fn viewer_column(tiles: &mut Tiles<Pane>, viewer: TileId, timeline: TileId) -> TileId {
    let column = tiles.insert_vertical_tile(vec![viewer, timeline]);
    if let Some(Tile::Container(Container::Linear(l))) = tiles.get_mut(column) {
        l.shares.set_share(viewer, 2.0);
        l.shares.set_share(timeline, 1.0);
    }
    column
}

/// A saved layout without the timeline gets it under the viewer: the
/// viewer's tile is replaced where it is by a column of the two
/// ([`viewer_column`]), taking its share or tab. A viewer already in a
/// column gets the timeline after it in that column, at half the
/// viewer's share, the viewer's share kept: egui_tiles would fold a
/// column of the two into it, and the viewer of a project with one clip,
/// whose timeline is hidden, would lose a third of its height to the
/// panes beside it (review finding 9). A viewer in a grid, or none,
/// leaves the timeline to join Info's tabs as a side pane does.
fn with_timeline(tree: &mut Tree<Pane>) -> bool {
    if tree.tiles.find_pane(&Pane::Timeline).is_some() {
        return true;
    }
    let Some(viewer) = tree.tiles.find_pane(&Pane::Viewer) else {
        return false;
    };
    let parent = tree.tiles.parent_of(viewer);
    let fits = match parent.and_then(|p| tree.tiles.get(p)) {
        None => tree.root == Some(viewer),
        Some(Tile::Container(Container::Linear(_) | Container::Tabs(_))) => true,
        Some(_) => false,
    };
    if !fits {
        return false;
    }
    let timeline = tree.tiles.insert_pane(Pane::Timeline);
    if let Some(Tile::Container(Container::Linear(l))) = parent.and_then(|p| tree.tiles.get_mut(p))
        && l.dir == egui_tiles::LinearDir::Vertical
    {
        let share = l.shares[viewer];
        let at = l
            .children
            .iter()
            .position(|c| *c == viewer)
            .map_or(0, |i| i + 1);
        l.children.insert(at, timeline);
        l.shares.set_share(timeline, share / 2.0);
        return true;
    }
    let column = viewer_column(&mut tree.tiles, viewer, timeline);
    match parent.and_then(|p| tree.tiles.get_mut(p)) {
        Some(Tile::Container(Container::Linear(l))) => {
            let share = l.shares[viewer];
            if let Some(c) = l.children.iter_mut().find(|c| **c == viewer) {
                *c = column;
            }
            l.shares.set_share(column, share);
        }
        Some(Tile::Container(Container::Tabs(t))) => {
            if let Some(c) = t.children.iter_mut().find(|c| **c == viewer) {
                *c = column;
            }
            if t.active == Some(viewer) {
                t.active = Some(column);
            }
        }
        _ => tree.root = Some(column),
    }
    true
}

/// The title of `tile`'s tab: its pane's, or for a container (the
/// viewer's column, put in tabs) that of the first pane in it, not
/// egui_tiles' "Vertical" (review finding 9).
fn tile_title(tiles: &Tiles<Pane>, tile: TileId) -> &'static str {
    let mut at = tile;
    // Each step goes down a level; the bound only guards a malformed tree.
    for _ in 0..tiles.len() + 1 {
        match tiles.get(at) {
            Some(Tile::Pane(p)) => return p.title(),
            Some(Tile::Container(c)) => match c.children().next() {
                Some(child) => at = *child,
                None => break,
            },
            None => break,
        }
    }
    ""
}

/// A saved layout with every pane: one from before a pane was added gets
/// it as a tab. A pane of the lower row (at [`Pane::UPPER`] or later in
/// [`Pane::SIDE`], and [`Pane::LATER`]'s) joins the tabs that hold the
/// first other pane of that row, in [`Pane::lower`]'s order, that the
/// layout holds in tabs: Curves' tabs, else Sphere's, for the Stitch
/// pane. Any other pane, and a lower-row pane where no tabs hold another
/// of its row, joins the tabs that hold Info, else the first tabs, else
/// the root. The timeline goes under the viewer (`with_timeline`), or,
/// where it can't, as any other pane.
pub fn with_every_pane(mut tree: Tree<Pane>) -> Tree<Pane> {
    for pane in std::iter::once(Pane::Viewer)
        .chain(Pane::SIDE)
        .chain(Pane::LATER)
    {
        add_pane(&mut tree, pane);
    }
    if !with_timeline(&mut tree) {
        add_pane(&mut tree, Pane::Timeline);
    }
    tree
}

/// `pane` added to `tree` as [`with_every_pane`] adds a side pane, unless
/// it holds it already.
fn add_pane(tree: &mut Tree<Pane>, pane: Pane) {
    let lower = Pane::lower();
    if tree.tiles.find_pane(&pane).is_some() {
        return;
    }
    let id = tree.tiles.insert_pane(pane);
    let tabs_of = |p: &Pane| {
        tree.tiles
            .find_pane(p)
            .and_then(|tile| tree.tiles.parent_of(tile))
            .filter(|p| {
                matches!(
                    tree.tiles.get(*p),
                    Some(Tile::Container(Container::Tabs(_)))
                )
            })
    };
    let row = lower
        .contains(&pane)
        .then(|| lower.iter().filter(|p| **p != pane).find_map(tabs_of))
        .flatten();
    let tabs = row.or_else(|| tabs_of(&Pane::Info)).or_else(|| {
        tree.tiles
            .iter()
            .find_map(|(id, t)| matches!(t, Tile::Container(Container::Tabs(_))).then_some(*id))
    });
    match tabs.or(tree.root) {
        Some(parent) => {
            if let Some(Tile::Container(c)) = tree.tiles.get_mut(parent) {
                c.add_child(id);
            }
        }
        None => tree.root = Some(id),
    }
}

/// How the startup doctor check runs.
#[derive(Debug)]
pub enum DoctorRun {
    /// `media::doctor::run` on this render node, on a worker.
    Node(PathBuf),
    /// A report made already (tests).
    Report(Box<DoctorReport>),
    /// A report that never comes (tests of the pending state).
    Never,
}

/// What an app is made of. eframe's creation callback makes these from
/// its device (`crate::run`); the kittest suite makes them from lavapipe
/// and a test backend.
pub struct AppParts {
    pub gpu: Gpu,
    pub backend: Arc<dyn MediaBackend>,
    pub clock: Arc<dyn Clock>,
    pub audio: Option<Arc<dyn AudioOutputFactory>>,
    pub repaint: Option<Repaint>,
    pub config: PlayerConfig,
    pub doctor: DoctorRun,
    /// Lists the Files pane's directories; false lists none (tests that
    /// don't want the file system).
    pub list_dirs: bool,
    pub settings: Settings,
    /// What set the cache's budget over the settings (`--cache-mb`, the
    /// environment), if anything did.
    pub cache_override: Option<String>,
    pub tree: Option<Tree<Pane>>,
    /// Files to open, from the command line: the first opens.
    pub open: Vec<PathBuf>,
}

impl std::fmt::Debug for AppParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppParts")
            .field("backend", &self.backend.name())
            .field("config", &self.config)
            .field("doctor", &self.doctor)
            .field("settings", &self.settings)
            .field("cache_override", &self.cache_override)
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

/// The startup doctor check.
#[derive(Debug)]
pub enum DoctorState {
    Pending(Job<DoctorReport>),
    Done(Arc<DoctorReport>),
    /// The worker ended without a report.
    Lost,
}

/// Everything but the tiles, which `Behavior` borrows while the tree
/// draws.
#[derive(Debug)]
pub struct AppState {
    pub gpu: Gpu,
    pub player: Option<Player>,
    pub view: ViewState,
    pub drag: Option<GrabStart>,
    /// The view and what the viewer showed when the drag began, which
    /// Escape goes back to.
    pub drag_from: Option<(glam::DQuat, Look)>,
    /// The last level drag's fit, for the overlay and tests.
    pub last_fit: Option<GrabFit>,
    pub scrub: Scrub,
    /// The cached spans the scrub bar last shaded.
    pub scrub_spans: Vec<(Time, Time)>,
    pub doctor: DoctorState,
    /// The app's own issues (section 7.6), shown in the Doctor pane.
    pub app_issues: Vec<Issue>,
    pub notices: Notices,
    pub files: FilesPane,
    pub info: InfoPane,
    pub settings: Settings,
    /// The Settings window is open.
    pub settings_open: bool,
    /// The Settings window's page, and the Shortcuts page's state (M5.7).
    pub settings_page: settings::Page,
    pub shortcuts_page: settings::ShortcutsPage,
    pub cache_override: Option<String>,
    pub snapshot: PlayerSnapshot,
    /// Each stream's info, once it opened.
    pub streams: Vec<Option<VideoStreamInfo>>,
    /// The viewer's rect at the last draw, in points: what input maps
    /// through.
    pub viewer_rect: Option<egui::Rect>,
    /// What the last UI frame gave the viewer to draw.
    pub shown: Option<DrawKey>,
    /// The frames [`SpherecutApp::logic`] picked, for the viewer to draw.
    pub presented: Option<Presented>,
    /// `logic` ran for the coming `ui`, as eframe runs it before each.
    pub logic_ran: bool,
    pub overlay: OverlayState,
    /// The open project (M2 plan section 10).
    pub reframe: Reframe,
    /// The sphere overview's picture this pass, with the key it draws by:
    /// the first stream's frame on screen, or a stitched pair's two
    /// lenses with the rig packed for them, which the viewer's projection
    /// takes too (M3 plan 13.2). Held, as the viewer's frames are, until
    /// egui has submitted the pass.
    pub overview_frame: Option<(ViewerSource, DrawKey)>,
    /// The export window and the export running (section 10.6).
    pub export: crate::export::ExportUi,
    /// Estimate distance's own pace (M3 plan 13.4, 16), passed each pass
    /// beside the export's with the viewer's wish to play, so that the
    /// estimate stands aside while the viewer plays and the export's
    /// counts and tests stay the export's.
    pub estimate_pace: Arc<spherecut_export::Pace>,
    /// The Exposure line's analysis's own pace (M3 plan 13.5, 16), passed
    /// each pass beside Estimate distance's with the viewer's wish to
    /// play, so that the analysis stands aside while the viewer plays
    /// and the export's and the estimate's counts and tests stay theirs.
    pub exposure_pace: Arc<spherecut_export::Pace>,
    /// View ▸ Raw lenses (M3 plan 13.2): the open pair shown as its
    /// lenses. A view setting for the session, from file to file, never
    /// saved.
    pub raw_lenses: bool,
    /// Where the window keeps stitch profiles (M3 plan 17), which `run`
    /// sets through [`crate::run::configure`], as the smoke tests' app
    /// has it too: none under `--smoke`, and none in other tests unless a
    /// test sets it. The making job reads it
    /// as it is when it is spawned, and each profile job as it is when
    /// it is asked for. Nothing of it goes to or comes from eframe's
    /// storage.
    pub profile_root: Option<PathBuf>,
    /// Whether a new camera project starts its exposure analysis as it
    /// opens (M3 plan 16's default; `crate::exposure::opened`), which
    /// `run` sets through [`crate::run::configure`] outside `--smoke`, so
    /// that a smoke run starts none. Unset by default: no test sets it
    /// unless it means to.
    pub exposure_on_open: bool,
    /// The lock's events (LockRefused, LensShort) waiting for a fresh
    /// snapshot to judge them, each with the open the window held when it
    /// came (the snapshot's epoch): one that came with the copy from
    /// before waits for the first pass that reads the status itself, and
    /// one held across another open is dropped
    /// (`AppState::judge_lock_events`).
    lock_events: Vec<(u64, PlayerEvent)>,
    /// The action a key ran last through the shortcut map, for the tests
    /// that walk the map.
    pub last_action: Option<Action>,
    /// The shuttle's state between passes (J, K and L held together).
    pub jkl: crate::shuttle::Jkl,
    /// The Info pane's report of the open file, with its path: set when
    /// the probe of the file the player holds ends, and dropped with the
    /// file's streams when another file opens or the file closes.
    pub probed: Option<(PathBuf, Arc<spherecut_media::probe::ProbeReport>)>,
    /// The file and the tracks, in its source's order, that
    /// [`AppState::open_pair`] opened as a locked pair: the probe's
    /// reopen of those very lenses is skipped. Set after its
    /// `forget_file`, cleared by the next, so it never outlives its open.
    paired: Option<(PathBuf, [usize; 2])>,
    /// The viewer's stabilisation of the open media (M4 design 5.1).
    pub stab: crate::stabilize::StabState,
    /// The file and the tracks, in the order opened, of the window's last
    /// frame-locked open of a camera's two lenses
    /// ([`AppState::open_camera_pair`]): the pair the proxy plays in the
    /// place of (M3 plan 15). Cleared by `forget_file`, so it never
    /// outlives its file.
    pub(crate) camera_pair: Option<(PathBuf, [usize; 2])>,
    /// What the Info pane's probe job found of the open file's LRV, with
    /// the file's path (`crate::proxy::look`): set beside
    /// [`AppState::probed`], and dropped with it when another file opens
    /// or the file closes.
    pub proxy_found: Option<(PathBuf, crate::proxy::Found)>,
    /// The LRV playing in its master's place, or the one that failed to
    /// open for it (M3 plan 15, `crate::proxy`): dropped with the master's
    /// file, so it never outlives it.
    pub proxy: Option<crate::proxy::Open>,
    /// The sequence playing, for a project that isn't one clip at 0 (M5.5,
    /// `crate::sequence`): made the first time one opens, kept after.
    pub seq: Option<crate::sequence::SeqPlay>,
    /// The timeline pane's own state (M5.5).
    pub timeline: crate::timeline_pane::TimelinePane,
    /// The timeline's thumbnails and waveforms, by file (M5.5), whose
    /// cache folder `run` sets through [`crate::run::configure`]; the
    /// bin's thumbnails too (M5.6).
    pub peeks: crate::peeks::Peeks,
    /// The media bin's own state (M5.6).
    pub bin: crate::media_bin::BinPane,
    /// The source view's own state and player (M5.6).
    pub source: crate::source_view::SourceView,
    /// Whether File ▸ Open Recent's files are there (M5.6); the list
    /// itself is in the settings.
    pub recent: crate::recent::Recent,
    /// What the sequence player is made of: none once it failed to start,
    /// or with no player.
    pub(crate) seq_parts: Option<crate::sequence::SeqParts>,
    /// The one clip's place in the sequence and start in its source,
    /// `(at, start)`, as the last pass on the one player saw it: where an
    /// edit that makes a sequence of it puts the playhead.
    pub(crate) seq_map: Option<(Time, Time)>,
    /// The autosave of the open project's unsaved changes (M5.8, D129).
    pub autosave: crate::autosave::Autosaver,
    /// Recovery of the copies autosave left (D129).
    pub recover: crate::recover::Recover,
    /// Relinking a media to its file where it is now (D129).
    pub relink: crate::relink::Relinker,
    /// The tests' switches.
    #[doc(hidden)]
    pub controls: Controls,
}

/// The tests' switches, in the manner of the player's `old_idle_rule`:
/// the app never sets them.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct Controls {
    /// The rig is built with `Tune::default()` in place of the source's
    /// tune (`Doc::sync_rig`'s `default_tune`): rung 5's control, which
    /// holds the viewer to the still renderer on 11.5's fixture with the
    /// tune dropped and must fail (M3 plan 22.1's M3.10 row).
    pub default_tune: bool,
    /// A stitched pass packs a pair whose lenses' frames are of two clip
    /// times, as though `AppState::pass_picture` had no guard against
    /// them (D67): the control of the test that holds the guard, which
    /// hands the pass such a pair under a snapshot still locked.
    pub pair_of_two_times: bool,
    /// The Stitch pane draws a fitted canvas map or fitted extrinsics as
    /// a row of Advanced's grid, as before the M3.10 review's R7, where
    /// the grid lays its words out on one line past the pane's edge: the
    /// control of the test that holds them inside the pane.
    pub fitted_in_grid: bool,
    /// The viewer's lead is counted in Ready slots of any stream even for
    /// a locked pair, as before M3.11: the control of
    /// `the_export_yields_while_a_locked_pairs_lens_lags`, under which the
    /// fast lens alone makes a lead and the export doesn't yield (M3 plan
    /// section 12). `AppState::viewer_lead` reads it.
    pub per_slot_lead: bool,
    /// The faults the window's exports carry, which `export_job` copies
    /// into each job: F046's kittest plants `old_order` and `hold_drop`
    /// through it, and the app never sets it.
    pub export_fault: spherecut_export::ExportFault,
    /// Measure seam draws and reads its strips back on the UI thread, its
    /// job done before it is polled, where `core::blocking`'s `may_block`
    /// panics on the marked thread: the control of
    /// `the_app_never_waits_while_the_seam_is_measured_or_estimated` (M3
    /// plan 13.5). The app never sets it.
    pub measure_on_the_ui_thread: bool,
    /// A caps job's work, its patch PNGs' read and the media's caps'
    /// making, runs on the UI thread, done before it is polled, where
    /// `core::blocking`'s `may_block` panics on the marked thread: the
    /// control of `the_app_never_waits_on_a_slow_cap_patch` (M3 plan 13.5,
    /// 18.3). The app never sets it.
    pub caps_on_the_ui_thread: bool,
    /// Estimate distance's fit runs with these of the fit's own test
    /// switches: `one_pass_from_far` is the fit as it was before M3.13's
    /// fix round, the control of stitch_pane.rs's
    /// `estimate_distance_pressed_again_from_its_own_answer`, under which
    /// the second press, from above about 1.72 m⁻¹, measures none of the
    /// seam's sectors. The app never sets it.
    pub estimate_fit: spherecut_render::seam::fit::distance::DistanceTest,
    /// A seam drag's press keeps no change of the view under way and
    /// the change's commit isn't held while the drag is up, as before
    /// M3.13's fix round (the review's T3): the control of stitch_pane.rs's
    /// `an_alt_drag_keeps_a_zoom_under_way_and_holds_the_view`, under which
    /// a zoom just before the press commits mid-drag and the drag is let
    /// go unkept. The app never sets it.
    pub seam_drag_unsettled: bool,
    /// A seam drag's press leaves a projection switch under way running,
    /// where it stops it otherwise, and keeps the rest of its rule (the
    /// change under way kept at the press, its commit held): the control
    /// of the switch case of stitch_pane.rs's
    /// `an_alt_drag_keeps_a_zoom_under_way_and_holds_the_view` (M3.13's
    /// fix round, the drag group's review), under which the view goes on
    /// changing through the drag and a second "Reframe" follows the
    /// drag's step. The app never sets it.
    pub seam_drag_switching: bool,
    /// The tests' slow profile directory (M3 plan 13.5's "a slow profile
    /// directory (M3.16)"): every job that touches `camera::profile`, the
    /// making job's read of the camera's default among them, waits at it
    /// first, on its own thread, while it is shut; a job clones the `Arc`
    /// when it is spawned. A test releases it before its window is let
    /// go. The app never sets it.
    pub profile_hold: Option<Arc<crate::profile::ProfileHold>>,
    /// The tests' slow exposure analysis (M3 plan 13.5's M3.15 case): the
    /// Exposure line's analysis and Match now's worker each wait at it
    /// first, on their own threads, while it is shut; a job clones the
    /// `Arc` when it is spawned. A test releases it before its window is
    /// let go. The app never sets it.
    pub exposure_hold: Option<Arc<crate::exposure::Hold>>,
    /// The tests' slow cap patch (M3 plan 13.5, 18.3): every caps job
    /// waits at it first, on its own thread, while it is shut; a job
    /// clones the `Arc` when it is spawned. A test releases it before its
    /// window is let go. The app never sets it.
    pub caps_hold: Option<Arc<crate::caps::CapsHold>>,
    /// A media's cap patch that failed is looked at again this often in
    /// `caps::RETRY`'s place, so that a test sees a PNG put back taken
    /// up within its legs, and an hour's is the control under which it
    /// isn't. The app never sets it.
    pub caps_retry: Option<Duration>,
    /// The Exposure line's quiet count runs this long in
    /// `exposure::QUIET`'s place: `Some(Duration::ZERO)` starts an armed
    /// rerun in the first quiet pass, the control of the stale track's
    /// tests, and a long one keeps an edit's armed rerun out of a test's
    /// legs. The app never sets it.
    pub exposure_quiet: Option<Duration>,
    /// The quiet rerun is armed by an undo or a redo that leaves the
    /// track stale, as by an edit's step: the control of the tests that
    /// hold it armed by an edit alone. The app never sets it.
    pub rerun_on_undo: bool,
    /// A saved project opened leaves the quiet rerun's count as
    /// `Reframe::let_go` left it, as before M3.15's fix round (the
    /// review's E3), so that the first pass arms the rerun when the
    /// history comes back with a step on top that left the track stale:
    /// the control of the tests that open a saved project and see no
    /// rerun. The app never sets it.
    pub rerun_on_load: bool,
    /// The Exposure line is laid out on one row, `ui.horizontal` in
    /// `horizontal_wrapped`'s place, where its words run past a narrow
    /// pane's edge: the control of stitch_pane.rs's
    /// `the_pane_fits_a_960_by_600_window`. The app never sets it.
    pub exposure_unwrapped: bool,
    /// Match now draws and reads its strips back on the UI thread, its
    /// job done before it is polled, where `core::blocking`'s
    /// `may_block` panics on the marked thread: the last control of
    /// `the_app_never_waits_on_a_slow_exposure_analysis`. The app never
    /// sets it.
    pub match_on_the_ui_thread: bool,
    /// The Exposure line's analysis is handed no pace, so that it never
    /// stands aside: control 3b of `analysis_stands_aside_while_playing`.
    /// The app never sets it.
    pub exposure_unpaced: bool,
    /// The proxy's group opens with its members' columns swapped, each
    /// member showing the other lens's half: control (b) of tests/proxy.rs's
    /// `rung6_the_viewers_proxy_is_the_master_downscaled`. The app never
    /// sets it.
    pub proxy_halves_swapped: bool,
    /// Under a proxy, step, the clock, the frame's time and end and the
    /// duration read the LRV's stream and the player's own step, as the
    /// window read them before M3.14: control (a) of
    /// `the_proxys_steps_marks_and_media_are_the_masters`. The app never
    /// sets it.
    pub proxy_times_by_lrv: bool,
    /// The switch to the proxy skips its waits for the master's lenses
    /// to lock and for the making to read their infos, switching as soon
    /// as the lookup answers, but never on a refused lock: control (b)
    /// of `the_proxys_steps_marks_and_media_are_the_masters`. The app
    /// never sets it.
    pub make_from_the_proxy: bool,
}

/// The app.
#[derive(Debug)]
pub struct SpherecutApp {
    pub tree: Tree<Pane>,
    pub state: AppState,
    /// `--smoke`: the run that drives the app, then closes it.
    pub smoke: Option<SmokeDriver>,
}

impl SpherecutApp {
    /// The app, its player started and its doctor check running.
    pub fn new(parts: AppParts) -> SpherecutApp {
        let AppParts {
            gpu,
            backend,
            clock,
            audio,
            repaint,
            config,
            doctor,
            list_dirs,
            settings,
            cache_override,
            tree,
            open,
        } = parts;
        let mut notices = Notices::default();
        let mut app_issues = Vec::new();
        if gpu.caps.is_cpu {
            let issue = Issue {
                severity: Severity::Warning,
                what: format!(
                    "Rendering on a CPU adapter ({})",
                    spherecut_render::gpu::describe(&gpu.caps.info)
                ),
                impact: "playback will be slow".into(),
                fix: "Install your GPU's Vulkan driver: sudo dnf install mesa-vulkan-drivers   \
                      (Fedora; Debian and Ubuntu: sudo apt install mesa-vulkan-drivers)"
                    .into(),
            };
            notices.push(Notice::from_issue(&issue).with_kind(NoticeKind::CpuAdapter));
            app_issues.push(issue);
        }
        if !gpu.caps.anisotropy {
            app_issues.push(Issue {
                severity: Severity::Info,
                what: "This GPU has no anisotropic filtering".into(),
                impact: "wide views are a little softer".into(),
                fix: "Nothing to do: the isotropic filter is used".into(),
            });
        }
        let mut seq_parts = crate::sequence::SeqParts {
            backend: backend.clone(),
            clock: clock.clone(),
            audio: audio.is_some(),
            audio_out: audio.clone(),
            repaint: repaint.clone(),
            hw: None,
            hw_later: None,
            render_node: None,
        };
        let mut parts = PlayerParts::new(backend, gpu.clone(), clock);
        parts.audio = audio;
        parts.repaint = repaint;
        // The player's opens decide by the startup check's decode checks
        // rather than run their own (two runs of them, at once, on the
        // same devices).
        let mut keeper = None;
        match &doctor {
            DoctorRun::Node(node) => {
                let (k, later) = HwPromise::new();
                keeper = Some(k);
                parts.hw_later = Some(later);
                parts.render_node = Some(node.clone());
            }
            DoctorRun::Report(r) => parts.hw = Some(HwSupport::from_report(r)),
            DoctorRun::Never => {}
        }
        seq_parts.hw = parts.hw.clone();
        seq_parts.hw_later = parts.hw_later.clone();
        seq_parts.render_node = parts.render_node.clone();
        let player = match Player::new(parts, config) {
            Ok(p) => Some(p),
            Err(e) => {
                tracing::error!(error = %e, "the player can't start");
                notices.push(
                    Notice::new(
                        NoticeKind::GpuFailed,
                        Severity::Error,
                        "Playback can't start",
                    )
                    .impact(e.message.clone()),
                );
                None
            }
        };
        let doctor = match doctor {
            DoctorRun::Node(node) => DoctorState::Pending(Job::spawn("doctor", move || {
                let report = spherecut_media::doctor::run(&node);
                if let Some(k) = keeper {
                    k.keep(HwSupport::from_report(&report));
                }
                report
            })),
            // As though the check had just ended: the first tick makes its
            // banners.
            DoctorRun::Report(r) => DoctorState::Pending(Job::done(*r)),
            DoctorRun::Never => {
                let (tx, rx) = std::sync::mpsc::channel::<DoctorReport>();
                // The sender is leaked on purpose: the job stays pending.
                std::mem::forget(tx);
                DoctorState::Pending(Job::from_receiver(rx))
            }
        };
        let mut view = ViewState::default();
        view.filter = settings::filter(&settings, gpu.caps.anisotropy);
        let files = FilesPane::new(settings.last_dir.clone(), list_dirs);
        let mut state = AppState {
            gpu,
            player,
            view,
            drag: None,
            drag_from: None,
            last_fit: None,
            scrub: Scrub::default(),
            scrub_spans: Vec::new(),
            doctor,
            app_issues,
            notices,
            files,
            info: InfoPane::default(),
            settings,
            settings_open: false,
            settings_page: settings::Page::General,
            shortcuts_page: settings::ShortcutsPage::default(),
            cache_override,
            snapshot: PlayerSnapshot::default(),
            streams: Vec::new(),
            viewer_rect: None,
            shown: None,
            presented: None,
            logic_ran: false,
            overlay: OverlayState::default(),
            reframe: Reframe::default(),
            overview_frame: None,
            export: crate::export::ExportUi::default(),
            estimate_pace: Arc::default(),
            exposure_pace: Arc::default(),
            raw_lenses: false,
            profile_root: None,
            exposure_on_open: false,
            lock_events: Vec::new(),
            last_action: None,
            jkl: crate::shuttle::Jkl::default(),
            probed: None,
            paired: None,
            stab: crate::stabilize::StabState::default(),
            camera_pair: None,
            proxy_found: None,
            proxy: None,
            seq: None,
            timeline: crate::timeline_pane::TimelinePane::default(),
            peeks: crate::peeks::Peeks::new(seq_parts.backend.clone()),
            bin: crate::media_bin::BinPane::new(seq_parts.backend.clone()),
            source: crate::source_view::SourceView::default(),
            recent: crate::recent::Recent::default(),
            seq_parts: None,
            seq_map: None,
            autosave: crate::autosave::Autosaver::default(),
            recover: crate::recover::Recover::default(),
            relink: crate::relink::Relinker::default(),
            controls: Controls::default(),
        };
        if state.player.is_some() {
            state.seq_parts = Some(seq_parts);
        }
        if let Some(path) = open.into_iter().next() {
            state.open(path);
        }
        SpherecutApp {
            tree: tree.map_or_else(default_tree, with_every_pane),
            state,
            smoke: None,
        }
    }

    /// What runs every pass, the window shown or not: the player's events
    /// and the doctor's result taken, the jobs polled, and the frames to
    /// show picked. eframe calls only this while the window is minimized
    /// or occluded: the presenter moves the cache's playhead and ends the
    /// clip, so playback goes on hidden. It asks for the next pass while
    /// anything moves. Never waits, but for the smoke run's control
    /// (`--smoke-control-ui-waits`, D40).
    pub fn logic(&mut self, ctx: &egui::Context) {
        let s = &mut self.state;
        // The last pass has presented, painted or not (D41).
        s.gpu.submit_gate().open();
        s.tick();
        crate::autosave::tick(s, ctx);
        crate::recover::tick(s);
        crate::relink::tick(s);
        // The smoke run's control: a UI that waits for each decoded frame
        // while the clip plays, as the UI must not (D40). The gate is
        // open, so uploads go on meanwhile.
        if self
            .smoke
            .as_ref()
            .is_some_and(|d| d.args().control_ui_waits)
            && s.snapshot.state == PlayState::Playing
            && let Some(p) = &s.player
        {
            crate::smoke::wait_for_a_decoded_frame(p);
        }
        s.presented = s.player.as_ref().and_then(|p| {
            // As eframe decides whether to paint: frames passed over
            // while nothing is painted aren't dropped.
            p.set_painted(ctx.input(|i| i.viewport().visible()).unwrap_or(true));
            p.present(Instant::now())
        });
        crate::sequence::present(s, Instant::now());
        let painted = ctx.input(|i| i.viewport().visible()).unwrap_or(true);
        crate::source_view::present(s, Instant::now(), painted);
        let plays = s.viewer_plays();
        s.export.pace.pass(s.export_held(), s.viewer_lead(), plays);
        // Estimate distance's own: it stands aside while the viewer plays,
        // and is never held to a frame a pass.
        s.estimate_pace.pass(false, false, plays);
        // The Exposure line's analysis's own, likewise.
        s.exposure_pace.pass(false, false, plays);
        s.request_repaint(ctx);
        s.logic_ran = true;
        if let Some(smoke) = &mut self.smoke {
            smoke.logic(s);
        }
    }

    /// The whole UI, for one frame: the menu bar, the notices and the
    /// tiles. eframe runs [`logic`](Self::logic) before it; when nothing
    /// did (kittest), it runs `logic` itself.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if !self.state.logic_ran {
            self.logic(ui.ctx());
        }
        self.state.logic_ran = false;
        let now = Instant::now();
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) && !self.state.close_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        egui::Panel::top("menu").show(ui, |ui| self.state.menu_ui(ui));
        let mut asked = None;
        if !self.state.notices.shown().is_empty() {
            egui::Panel::top("notices").show(ui, |ui| {
                asked = self.state.notices.ui(ui);
            });
        }
        // A notice's button, acted on once the banners are drawn: the
        // edit the Edit menu or a pane would make.
        if let Some(a) = asked {
            self.state.notice_action(a);
        }
        self.state.keys(ui);
        self.state.shuttle_tick(ui);
        // A text field's focus holds the keys, not a scrub's settle.
        self.state.scrub.settle(self.state.player.as_ref(), now);
        if std::mem::take(&mut self.state.files.focus) {
            self.tree
                .make_active(|_, tile| matches!(tile, Tile::Pane(Pane::Files)));
        }
        // The lock's events that waited for a fresh snapshot, the pass's
        // picture, packed once for the viewer and the overview, and a short
        // lens's notice worded for the rig there is now. A notice raised
        // here comes after the banners were drawn, so one more pass shows
        // it, the window idle or not.
        let filter = self.state.view.filter;
        let judged = self.state.judge_lock_events();
        self.state.overview_frame = self.state.pass_picture(&ctx, filter);
        if judged | self.state.reword_lens_short() {
            ctx.request_repaint();
        }
        // The timeline under the viewer while a sequence plays (m5-plan
        // 6.1), its space the viewer's otherwise.
        if let Some(t) = self.tree.tiles.find_pane(&Pane::Timeline) {
            let shown = crate::timeline_pane::shown(&self.state);
            if self.tree.tiles.is_visible(t) != shown {
                self.tree.tiles.set_visible(t, shown);
            }
        }
        // The pane's rect is this pass's once it draws; behind another tab
        // it has none, so that `+` and `-` go to the viewer (review
        // finding 10).
        self.state.timeline.rect = None;
        // The bin's facts and thumbnails are asked for while it draws.
        self.state.bin.drawn = false;
        // Files dropped on the window: a project opens, videos go into
        // the bin (M5.6).
        crate::media_bin::dropped(&mut self.state, &ctx);
        egui::CentralPanel::default().show(ui, |ui| {
            let mut behavior = Behavior {
                state: &mut self.state,
                now,
            };
            self.tree.ui(&mut behavior, ui);
        });
        // The Stitch pane's change under way, its tab behind another.
        crate::stitch::let_go_unless_drawn(&mut self.state);
        settings::window(&mut self.state, ui.ctx());
        crate::reframe::windows(&mut self.state, ui.ctx());
        crate::export::window(&mut self.state, ui.ctx());
        self.state.let_go_of_lost_drags(&ctx);
        if std::mem::take(&mut self.state.reframe.quit) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.state.request_repaint(ui.ctx());
        if let Some(smoke) = &mut self.smoke {
            smoke.ui(&mut self.state, ui.ctx());
        }
        // Dropped with the pass's callbacks, which hold it until egui
        // has submitted them.
        self.state.overview_frame = None;
    }

    /// The player's threads are told to stop; [`crate::run`](fn@crate::run) joins them
    /// after the event loop, never here.
    pub fn begin_shutdown(&self) {
        if let Some(p) = &self.state.player {
            p.begin_shutdown();
        }
        if let Some(q) = &self.state.seq {
            q.player.begin_shutdown();
        }
        self.state.source.begin_shutdown();
        self.state.peeks.begin_shutdown();
    }

    /// The threads of the jobs still running (the doctor's checks, a
    /// listing, a probe), given up, for [`crate::run`](fn@crate::run) to join after the
    /// event loop.
    pub fn take_threads(&mut self) -> Vec<JoinHandle<()>> {
        let s = &mut self.state;
        // A clean exit: the window's own copy of the open project goes
        // (D129), after any write sent before it; but not the copy of
        // changes the user wasn't asked about, by an exit that skipped
        // "Save changes?" (the M5.8 review's twelfth finding).
        if s.reframe.may_close || !s.reframe.doc.as_ref().is_some_and(crate::doc::Doc::dirty) {
            crate::autosave::let_go(s);
        }
        let mut threads = s.autosave.take_threads();
        threads.extend(s.recover.take_threads());
        threads.extend(s.relink.take_threads());
        threads.extend(s.files.take_threads());
        threads.extend(s.info.take_threads());
        threads.extend(s.reframe.take_threads());
        threads.extend(s.export.take_threads());
        threads.extend(s.stab.take_threads());
        threads.extend(s.peeks.take_threads());
        threads.extend(s.bin.take_threads());
        threads.extend(s.recent.take_threads());
        threads.extend(s.source.take_threads());
        if matches!(s.doctor, DoctorState::Pending(_))
            && let DoctorState::Pending(job) = std::mem::replace(&mut s.doctor, DoctorState::Lost)
        {
            threads.extend(job.into_thread());
        }
        threads.extend(self.smoke.as_mut().and_then(SmokeDriver::take_thread));
        threads
    }
}

impl AppState {
    /// A drag whose widget went from under it (its key deleted or undone
    /// mid-drag) gets no release: once egui drags nothing it is let go,
    /// unkept, so it moves nothing later and no longer holds the export
    /// to the UI's pace. A seam drag is let go the same way
    /// ([`crate::fine_tune::seam_drag_cancel`]), unless the smoke driver
    /// holds it ([`crate::fine_tune::hold_seam_drag_for_driver`]): no
    /// pointer drags that one, so it is passed over.
    pub(crate) fn let_go_of_lost_drags(&mut self, ctx: &egui::Context) {
        if ctx.dragged_id().is_some() {
            return;
        }
        let r = &mut self.reframe;
        let lost = r.strip.dragging() || r.curves.dragging() || r.front_drag.is_some();
        r.strip.cancel();
        r.curves.cancel();
        r.front_drag = None;
        self.timeline.cancel();
        if lost && let Some(doc) = &mut r.doc {
            doc.end_preview();
        }
        if r.stitch.seam_drag.as_ref().is_some_and(|d| !d.driver()) {
            crate::fine_tune::seam_drag_cancel(self);
        }
        self.drag = None;
        self.drag_from = None;
    }

    /// Open these streams of the video at `path` in the player (`None`
    /// for the best), and forget the last file's notices.
    pub(crate) fn open_media(&mut self, path: PathBuf, streams: Vec<Option<usize>>) {
        if self.player.is_none() {
            return;
        }
        self.forget_file();
        self.info.open(&path);
        // The source view's look stays while it shows (M5.6).
        if !crate::source_view::showing(self) {
            self.view.reset();
        }
        if let Some(player) = &self.player {
            player.open_streams(path, streams);
        }
        self.reframe.span_reset();
    }

    /// A media's camera pair at `path` opened at once as a frame-locked
    /// pair (M3 plan 13.1, D67), its `tracks` in its source's order, never
    /// with an offset; the last file's notices forgotten, as
    /// [`AppState::open_media`] forgets them. The probe still answers a
    /// little later, and the reopen of its lenses is skipped while they
    /// are these tracks, in either order ([`AppState::paired`]).
    pub(crate) fn open_pair(&mut self, path: PathBuf, tracks: [usize; 2]) {
        if self.player.is_none() {
            return;
        }
        self.forget_file();
        self.paired = Some((path.clone(), tracks));
        self.info.open(&path);
        if !crate::source_view::showing(self) {
            self.view.reset();
        }
        self.open_camera_pair(path, tracks);
        self.reframe.span_reset();
    }

    /// A camera's two lenses at `path` opened in the player as a
    /// frame-locked pair, `tracks` in the order asked, with no offset and
    /// no columns, and [`AppState::camera_pair`] set to them: the open of
    /// [`AppState::open_pair`], and the proxy's way back to its master
    /// (M3 plan 15). `open_lenses` sets the pair itself, its two opens
    /// inside its borrow of the player.
    pub(crate) fn open_camera_pair(&mut self, path: PathBuf, tracks: [usize; 2]) {
        self.camera_pair = Some((path.clone(), tracks));
        if let Some(player) = &self.player {
            player.open_locked(path, tracks, LockSpec::default());
        }
    }

    /// The last file's notices, streams, report and pair forgotten. The
    /// machine's notices stay, dismissed or not: the doctor's, the
    /// adapter's, a failed GPU, a missing audio device, a slot the GPU
    /// dropped; and the project's, its media's changed one too (a
    /// sequence's is put up before its player lets the one file go), and
    /// autosave's and recovery's (D129).
    /// Every notice of a camera's file goes
    /// with it, and the source's notices the user dismissed for it
    /// (`Reframe::forget_dismissed`) are shown again for the next.
    pub(crate) fn forget_file(&mut self) {
        // The last file's events, sent since this frame's tick, go with
        // its notices rather than onto the next file's. Once the player
        // has the new file, it sends none of the last one's (but for one
        // already past its check: D36).
        if let Some(player) = &self.player {
            for e in player.events() {
                self.event(e);
            }
        }
        self.notices.retain(|k| {
            matches!(
                k,
                NoticeKind::CpuAdapter
                    | NoticeKind::Doctor(_)
                    | NoticeKind::GpuFailed
                    | NoticeKind::NoAudioDevice
                    | NoticeKind::SlotDropped
                    | NoticeKind::Project
                    | NoticeKind::History
                    | NoticeKind::MediaOffline
                    | NoticeKind::MediaChanged
                    | NoticeKind::CapPatch
                    | NoticeKind::Export
                    | NoticeKind::Autosave
                    | NoticeKind::AutosaveLeft
                    | NoticeKind::Recover
                    // A relink's warning outlives the file opened again
                    // (the M5.8 review's fourth finding).
                    | NoticeKind::Relink
            )
        });
        self.streams.clear();
        self.probed = None;
        self.paired = None;
        self.camera_pair = None;
        self.proxy_found = None;
        self.proxy = None;
        self.reframe.forget_dismissed();
    }

    /// The player's events into notices, the doctor's result into
    /// banners, and the jobs polled. Never waits.
    fn tick(&mut self) {
        if let DoctorState::Pending(job) = &self.doctor {
            match job.poll() {
                Poll::Pending => {}
                Poll::Done(report) => {
                    for issue in &report.issues {
                        if issue.severity != Severity::Info {
                            self.notices.push(Notice::from_issue(issue));
                        }
                    }
                    self.doctor = DoctorState::Done(Arc::new(report));
                }
                Poll::Lost => {
                    tracing::error!("the doctor's checks ended without a report");
                    self.doctor = DoctorState::Lost;
                }
            }
        }
        self.files.poll();
        self.info.poll();
        self.export_tick();
        crate::fine_tune::poll_measure(self);
        crate::fine_tune::poll_estimate(self);
        crate::exposure::poll(self);
        let Some(player) = &self.player else {
            return;
        };
        let events = player.events();
        self.snapshot = player.snapshot();
        self.overlay.tick(Instant::now(), &self.snapshot.perf);
        for e in events {
            self.event(e);
        }
        self.reframe_tick();
        crate::sequence::tick(self);
        // The timeline's selection kept to the clips there, whether or not
        // its tile is drawn, and its pictures and peaks asked for and taken
        // in (review findings 10 and 6).
        crate::timeline_pane::prune(self);
        crate::media_bin::tick(self);
        crate::source_view::tick(self);
        self.recent.poll();
        if (crate::timeline_pane::shown(self) || self.bin.drawn)
            && let Some(doc) = &self.reframe.doc
        {
            let asked = (self.reframe.generation(), doc.project.revision());
            self.peeks.poll(&doc.project, asked);
        }
        crate::stabilize::stab_tick(self);
        if let Some((path, lenses, report, found)) = self.info.take_lenses()
            && self.snapshot.path.as_ref() == Some(&path)
        {
            self.probed = Some((path.clone(), report.clone()));
            crate::proxy::found_notice(self, &found);
            self.proxy_found = Some((path.clone(), found));
            // Opened already, by `open_pair`, as these very lenses, in the
            // order its source names them, which may be either.
            let paired = self
                .paired
                .as_ref()
                .is_some_and(|(p, tracks)| *p == path && same_streams(&lenses, tracks));
            if lenses.len() >= 2 && !paired {
                self.open_lenses(path, lenses, &report);
            }
            self.source_notices();
        }
        crate::proxy::tick(self);
    }

    /// The open file again, with each of its lenses' streams: a camera's
    /// raw file, which the probe found after the file opened on its best
    /// stream alone. Two lenses open as a frame-locked pair (M3 plan
    /// section 9), which shows them only at one frame time, or as raw
    /// lenses if their tracks don't agree; any other count opens each
    /// lens's stream unlocked. It goes on where it was, playing or not,
    /// and its notices stay. A project file whose video it is stays open, the
    /// lenses in its raw view (m3-plan 13.1); an untitled project made of
    /// the file's one stream is let go, and when `report`, the probe's,
    /// names a camera's lenses a project is made again of the pair
    /// (`Reframe::make_again`), which the making job stitches or answers
    /// with why not. The Lenses notice goes up at once only where the
    /// lenses are what the window will go on showing: a file whose report
    /// names no camera's lenses, and a project's file whose media isn't
    /// these lenses' camera source; a camera's pair on its way to being
    /// stitched gets it, with the notice that says why, only if it isn't.
    /// A project's camera source that names these lenses opens them in
    /// its own order, whichever it names first, as `open_pair` does: the
    /// rig's blocks read its tracks by their place in it.
    fn open_lenses(
        &mut self,
        path: PathBuf,
        lenses: Vec<usize>,
        report: &spherecut_media::probe::ProbeReport,
    ) {
        let (at, play) = (self.snapshot.clock, self.snapshot.want_play);
        tracing::info!(?lenses, "opening the lenses of {}", path.display());
        let ours = self
            .reframe
            .doc
            .as_ref()
            .is_some_and(|d| d.path.is_some() && d.media().is_some_and(|m| m.path == path));
        let camera = report.camera_file.lenses.is_some();
        let mut order = None;
        let why = if ours {
            // As a seek would: a change of the view under way is kept.
            self.end_look();
            let doc = self.reframe.doc.as_ref();
            match doc.and_then(Doc::media).map(|m| &m.source) {
                Some(Source::DualFisheye(d)) => {
                    let tracks = d.tracks.map(|t| t as usize);
                    if same_streams(&lenses, &tracks) {
                        order = Some(tracks);
                        None
                    } else {
                        Some(LENSES_OTHER_TRACKS)
                    }
                }
                Some(Source::EacPair(_)) => Some(LENSES_EAC_PAIR),
                Some(Source::Equirect {}) | None => Some(LENSES_EQUIRECT),
            }
        } else {
            // The one stream's project has no view of the pair to key.
            self.reframe.let_go();
            if camera {
                self.reframe.make_again(path.clone());
                None
            } else {
                Some(LENSES_NO_CAMERA)
            }
        };
        // The pair the two locked opens below ask for, as
        // `open_camera_pair` sets it: the proxy plays in its place.
        if let Some(pair) = order.or_else(|| <[usize; 2]>::try_from(&lenses[..]).ok()) {
            self.camera_pair = Some((path.clone(), pair));
        }
        let Some(player) = &self.player else {
            return;
        };
        if let Some(why) = why {
            self.notices.push(Notice::lenses(lenses.len(), why));
        }
        self.streams.clear();
        match (order, &lenses[..]) {
            (Some(pair), _) => player.open_locked(path, pair, LockSpec::default()),
            (None, &[l0, l1]) => player.open_locked(path, [l0, l1], LockSpec::default()),
            (None, _) => player.open_streams(path, lenses.into_iter().map(Some).collect()),
        }
        self.reframe.span_reset();
        if at > Time::ZERO {
            player.seek(at, SeekMode::Exact);
        }
        if play {
            player.play();
        }
    }

    /// The viewer's columns: one a video stream.
    pub fn columns(&self) -> usize {
        self.snapshot.streams.len().max(self.streams.len()).max(1)
    }

    /// Whether the open file's pair is shown stitched, through the
    /// project's rig, and not as its lenses (M3 plan 13.2): a locked pair
    /// with a calibration the built-in table stitches and a rig built,
    /// with View ▸ Raw lenses off. The raw view stays for a refused lock,
    /// a file without a calibration, a camera the table doesn't stitch
    /// (5.3) and Raw lenses. The pair is open in the source's order: each
    /// stream, by its place in the open, is the track the rig's blocks
    /// read at that place (`Rig::build`'s tracks are places in the
    /// source's `tracks`), so lenses open in another order, as no open of
    /// the window's opens a camera source's, are shown as lenses rather
    /// than each through the other's calibration.
    pub fn stitched(&self) -> bool {
        // A sequence's pairs are stitched by `crate::sequence::picture`.
        if self.sequence_mode() {
            return false;
        }
        let Some(doc) = &self.reframe.doc else {
            return false;
        };
        let (Some(media), Some(camera), Some(_)) = (doc.media(), doc.camera(), &doc.rig) else {
            return false;
        };
        let in_order = self
            .snapshot
            .streams
            .iter()
            .map(|s| s.asked)
            .eq(camera.tracks.iter().map(|t| Some(*t as usize)));
        // Under a proxy both members ask for the LRV's one stream, each
        // showing its track's half: the tracks it was opened for.
        let in_order = match &self.proxy {
            Some(p) if self.proxy_open() => p
                .tracks
                .iter()
                .copied()
                .eq(camera.tracks.iter().map(|t| *t as usize)),
            _ => in_order,
        };
        if !in_order {
            return false;
        }
        // The probe has answered for this file, the one the player holds,
        // and the table stitches its camera.
        let probed = self.probed.as_ref().is_some_and(|(path, report)| {
            *path == media.path
                && self.player_file() == Some(path.as_path())
                && report.camera_file.table_refusal.is_none()
        });
        let locked = self
            .snapshot
            .lock
            .as_ref()
            .is_some_and(|l| l.status == spherecut_playback::LockStatus::Locked);
        probed && locked && !self.raw_lenses
    }

    /// Whether the viewer shows the raw view (section 7.8): each stream's
    /// picture flat, for a source that isn't equirect or a camera's
    /// lenses that aren't shown stitched (M3 plan 13.2): a refused or a
    /// pending lock, a file without a calibration, a camera the table
    /// doesn't stitch, a rig the packer refused (the pass that packs lets
    /// the doc's rig go), lenses open in another order than the source's
    /// and View ▸ Raw lenses. A pair shown stitched
    /// ([`AppState::stitched`]) is no raw view.
    pub fn raw_view(&self) -> bool {
        // The source view draws its media as a new clip of it shows.
        if self.stitched() || self.sequence_mode() || crate::source_view::showing(self) {
            return false;
        }
        // An Insta360 LRV opened alone, with no project: flat, both
        // halves of its one picture side by side (M3 plan 15, D80).
        if self.reframe.doc.is_none() && self.player_file().is_some_and(crate::proxy::lrv_by_name) {
            return true;
        }
        // One picture is the project's to read, whatever its tag says
        // (Edit ▸ Treat as equirect, M3 plan 18.2).
        self.columns() > 1 || (self.tagged_otherwise() && !self.treated_as_equirect())
    }

    /// This pass's picture, with the key it is drawn by, for the overview
    /// and, through its own view, for the viewer (M3 plan 13.2): the
    /// first stream's frame on screen, or for a pair shown stitched its
    /// two lenses, by track, where the pass holds both at one clip time,
    /// with the doc's rig packed for those very frames' slots under the
    /// source's gains at that time. Packed once a pass, so the viewer and
    /// the overview draw one uniform and a refusal has one home. A
    /// stitched pass without both lenses at one time (a lock that unlocked
    /// since the snapshot, a lens without a frame) has no picture: the
    /// viewer shows its placeholder, never one lens or two times as one
    /// picture (D67). The packer's refusal raises one Rig notice in its
    /// words and the Lenses notice, as the builder's does, and lets the
    /// doc's rig go, so the file shows as its lenses until the rig is
    /// replaced: `Doc::sync_rig` builds again only when the source, the
    /// tune used or the lenses' sides change. The notices come after the
    /// banners were drawn, so it asks `ctx` for one more pass, which shows
    /// them. Under a proxy the pair it passes is the LRV's two halves,
    /// each member's columns, in the source's order (M3 plan 15).
    fn pass_picture(
        &mut self,
        ctx: &egui::Context,
        filter: Filter,
    ) -> Option<(ViewerSource, DrawKey)> {
        let view = viewer::overview_view();
        if crate::source_view::showing(self) {
            return crate::source_view::picture(self, view, filter, DebugMode::Off);
        }
        if self.sequence_mode() {
            return crate::sequence::picture(self, view, filter, DebugMode::Off);
        }
        let stitched = self.stitched();
        let frames = &self.presented.as_ref()?.frames;
        if !stitched {
            let f = frames.first()?;
            // An equirect media's caps, read from the doc without `?`: a
            // file is shown before its untitled project is made.
            let media = crate::caps::equirect_media(self);
            return Some(one_capped(
                f,
                crate::caps::of_media(self, media),
                DrawKey::one(f.slot, f.frame, view, filter),
            ));
        }
        let media = self.reframe.doc.as_ref().and_then(Doc::media).map(|m| m.id);
        let (caps, caps_rev) = crate::caps::of_media(self, media);
        let lens = |k: usize| frames.iter().find(|f| f.stream == k);
        let (a, b) = (lens(0)?, lens(1)?);
        if a.frame.time != b.frame.time && !self.controls.pair_of_two_times {
            return None;
        }
        // The overview stabilised too, at the pair's one time (M4 5.1).
        let view = self.stab.turned_at(view, a.frame.time);
        let doc = self.reframe.doc.as_mut()?;
        let gains = doc.camera()?.gains.at(a.frame.time);
        let (rig, rig_rev) = doc.rig.as_ref()?;
        let slots = [SlotGeom::of(&a.gpu), SlotGeom::of(&b.gpu)];
        match spherecut_render::rig::pack(rig, slots, gains) {
            Ok(uniform) => Some((
                ViewerSource::Pair {
                    lenses: [a.gpu.clone(), b.gpu.clone()],
                    rig: Box::new(uniform),
                    caps,
                },
                DrawKey {
                    slots: [a.slot, b.slot],
                    frames: [a.frame, b.frame],
                    view,
                    filter,
                    debug: DebugMode::Off,
                    rig_rev: *rig_rev,
                    caps_rev,
                    source: 0,
                },
            )),
            Err(e) => {
                tracing::warn!(error = %e, "the rig can't be packed: the pair shows as its lenses");
                // As the builder's refusal does (`rig_tick`): the Rig
                // notice in the packer's words, and the Lenses notice
                // saying why the lenses show. Both go when a rig is next
                // built, or with the file.
                self.notices.push(Notice::rig(&e.to_string()));
                self.notices
                    .push(Notice::lenses(2, crate::notices::LENSES_RIG));
                doc.rig = None;
                ctx.request_repaint();
                None
            }
        }
    }

    /// The open pair's short lens and how many frames short it is, from
    /// the snapshot's two streams' frame counts, the ones the player's
    /// lock compared: `None` without two counts or when they agree. A
    /// worker sets its stream's info before it says `Opened`, and the
    /// lenses' workers say theirs in either order, so the snapshot holds
    /// both counts once a LensShort was sent, where the window's own
    /// streams can still lack the other lens's.
    fn short_lens(&self) -> Option<(usize, u64)> {
        let count = |k: usize| self.snapshot.streams.get(k)?.info.as_ref()?.frame_count;
        let (a, b) = (count(0)?, count(1)?);
        match a.cmp(&b) {
            std::cmp::Ordering::Greater => Some((1, a - b)),
            std::cmp::Ordering::Less => Some((0, b - a)),
            std::cmp::Ordering::Equal => None,
        }
    }

    /// A pair's lens by its stream, as the window names lenses: its
    /// calibration block's letter with its track ("Lens B, track 0"), the
    /// block the doc's rig gives that track, or its track alone while
    /// there is no rig.
    fn lens_name(&self, stream: usize) -> String {
        let rig = self.reframe.doc.as_ref().and_then(|d| d.rig.as_ref());
        let block = rig.and_then(|(r, _)| r.lenses.iter().position(|l| l.track == stream));
        spherecut_export::warning::lens_label(block, stream)
    }

    /// A short lens's notice, while it is up, worded again when the lens's
    /// name changed: once the doc's rig arrives, with its block's letter,
    /// and once more if a later rig gives its track to the other block
    /// (Swap lenses). From the snapshot's frame counts; `push` keeps a
    /// dismissal. Run every pass; whether it worded the notice again.
    fn reword_lens_short(&mut self) -> bool {
        let Some(n) = self.notices.get(&NoticeKind::LensShort) else {
            return false;
        };
        let Some((stream, frames)) = self.short_lens() else {
            return false;
        };
        let words = Notice::lens_short(&self.lens_name(stream), frames);
        if n.what == words.what {
            return false;
        }
        self.notices.push(words);
        true
    }

    /// The lock's events waiting in `lock_events`, judged by this pass's
    /// snapshot if it read the player's status itself (D36: an event
    /// carries no open's identity): a LockRefused is the open file's
    /// while the snapshot shows its open refused on that field, and a
    /// LensShort while the snapshot shows the pair locked and its frame
    /// counts give that stream that many fewer. A worker settles the lock under the status's lock
    /// before it sends, and the tick takes the snapshot after the events,
    /// so a fresh snapshot of the open an event came under holds that
    /// open's answer; a last file's event, sent after the next open,
    /// finds the next file's lock, or none, and is dropped, as is one
    /// held across an open. Two pairs opened one after the other that
    /// refuse on one field can't be told apart. A copy from before keeps
    /// them waiting. Whether a notice went up.
    fn judge_lock_events(&mut self) -> bool {
        if !self.snapshot.fresh || self.lock_events.is_empty() {
            return false;
        }
        let mut said = false;
        for (epoch, e) in std::mem::take(&mut self.lock_events) {
            if epoch != self.snapshot.epoch {
                continue;
            }
            let ours = match e {
                PlayerEvent::LockRefused { field } => self
                    .snapshot
                    .lock
                    .as_ref()
                    .is_some_and(|l| l.status == LockStatus::Refused { field })
                    .then(|| Notice::lock_refused(field)),
                PlayerEvent::LensShort { stream, frames } => {
                    // Only of a pair still locked: one refused since plays
                    // its lenses apart, and doesn't end at the short one.
                    let locked = self
                        .snapshot
                        .lock
                        .as_ref()
                        .is_some_and(|l| l.status == LockStatus::Locked);
                    let short = locked && self.short_lens() == Some((stream, frames));
                    short.then(|| Notice::lens_short(&self.lens_name(stream), frames))
                }
                _ => None,
            };
            if let Some(n) = ours {
                self.notices.push(n);
                said = true;
            }
        }
        said
    }

    /// A player's event into the window's notices and streams: what
    /// [`SpherecutApp::logic`]'s tick does with each, and what a test
    /// hands over as a player would send it.
    #[doc(hidden)]
    pub fn event(&mut self, e: PlayerEvent) {
        use NoticeKind as K;
        match e {
            PlayerEvent::Opened { stream, info } => {
                if self.streams.len() <= stream {
                    self.streams.resize(stream + 1, None);
                }
                for n in crate::panes::stream_notices(&info) {
                    self.notices.push(n);
                }
                self.streams[stream] = Some(*info);
            }
            PlayerEvent::OpenFailed { stream, error } => self.notices.push(
                Notice::new(
                    K::OpenFailed(stream),
                    Severity::Error,
                    "This file can't be opened",
                )
                .impact(error.message),
            ),
            PlayerEvent::FellBack {
                stream,
                from,
                reason,
            } => {
                let offer = crate::proxy::offer(self);
                self.notices.push(crate::proxy::fallback_notice(
                    stream,
                    &from.to_string(),
                    &reason.to_string(),
                    offer.as_deref(),
                ));
            }
            PlayerEvent::DecodeFailed { stream, error } => self.notices.push(
                Notice::new(K::DecodeFailed(stream), Severity::Error, "Decoding stopped")
                    .impact(error.message),
            ),
            PlayerEvent::AudioFailed { error } => self.notices.push(
                Notice::new(
                    K::AudioFailed,
                    Severity::Warning,
                    "The audio can't be played",
                )
                .impact(format!(
                    "{}; the video plays on its own clock",
                    error.message
                )),
            ),
            PlayerEvent::AudioOpened { output } => {
                let null = output
                    .as_ref()
                    .is_none_or(|o| o.kind == spherecut_audio::OutputKind::Null);
                if null {
                    let issue = Issue {
                        severity: Severity::Info,
                        what: "No audio output device: playing silently".into(),
                        impact: "the video plays on the audio's clock, unheard".into(),
                        fix: "Check that PipeWire or PulseAudio runs: systemctl --user status pipewire"
                            .into(),
                    };
                    self.notices
                        .push(Notice::from_issue(&issue).with_kind(K::NoAudioDevice));
                    if !self.app_issues.iter().any(|i| i.what == issue.what) {
                        self.app_issues.push(issue);
                    }
                }
            }
            PlayerEvent::NoAudio => self.notices.push(Notice::new(
                K::NoAudio,
                Severity::Info,
                "This file has no audio",
            )),
            PlayerEvent::SlotDropped { error, live, .. } => self.notices.push(
                Notice::slot_dropped(&error.message, live, self.streams.len().max(1)),
            ),
            PlayerEvent::UploadFailed { error, .. } => self.notices.push(
                Notice::new(K::UploadFailed, Severity::Warning, "A frame can't be shown")
                    .impact(error.message),
            ),
            PlayerEvent::GpuFailed { error } => self.notices.push(
                Notice::new(K::GpuFailed, Severity::Error, "The GPU device failed")
                    .impact(format!("{}; restart Spherecut", error.message)),
            ),
            PlayerEvent::CacheTooSmall {
                budget,
                frame_bytes,
            } => self.notices.push(
                Notice::new(
                    K::CacheTooSmall,
                    Severity::Warning,
                    "The frame cache is too small for this file",
                )
                .impact(format!(
                    "{} MiB holds {} of its frames; stepping back may decode",
                    budget >> 20,
                    budget.checked_div(frame_bytes).unwrap_or(0)
                ))
                .fix("Set a larger cache: SPHERECUT_FRAME_CACHE_MIB=4096 spherecut"),
            ),
            // An event carries no open's identity, and a worker past its
            // check can send the last file's after the next open (D36):
            // the lock's are judged by a fresh snapshot of the open they
            // came under, this one's or a later pass's.
            e @ (PlayerEvent::LockRefused { .. } | PlayerEvent::LensShort { .. }) => {
                self.lock_events.push((self.snapshot.epoch, e));
                self.judge_lock_events();
            }
            PlayerEvent::AudioLate
            | PlayerEvent::Decoder { .. }
            | PlayerEvent::StreamEnded { .. }
            | PlayerEvent::Ended => {}
        }
    }

    /// Whether the viewer plays or was asked to: the project, or the
    /// source view (M5.6). The export and the stitch jobs stand aside
    /// meanwhile.
    pub fn viewer_plays(&self) -> bool {
        self.snapshot.want_play || self.source.plays()
    }

    /// Whether the window asks for a pass every frame: while the
    /// project or the source view plays or seeks (the M5.6 review's
    /// first finding), a morph runs or a scrub is held.
    pub fn every_pass(&self) -> bool {
        let s = &self.snapshot;
        matches!(
            s.state,
            PlayState::Opening | PlayState::Seeking | PlayState::Playing
        ) || s.want_play
            || self.view.animating()
            || self.scrub.pending()
            || self.source.busy()
    }

    /// Repaint while anything moves: playback, a seek, a morph, a job.
    pub(crate) fn request_repaint(&self, ctx: &egui::Context) {
        if self.every_pass() {
            ctx.request_repaint();
        } else if matches!(self.doctor, DoctorState::Pending(_))
            || self.files.pending()
            || self.info.pending()
            || self.reframe.pending()
            || self.reframe.profile_pending()
            || matches!(self.reframe.look, Look::Editing { .. })
            || crate::fine_tune::pending(self)
            || crate::exposure::pending(self)
            || crate::caps::pending(self)
            || crate::cap_controls::pending(self)
            || self.peeks.pending()
            || self.bin.pending()
            || self.recent.pending()
            || self.autosave.pending()
            || self.recover.pending()
            || self.relink.pending()
        {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else if self.export.running() {
            // The progress bar, and the end's notice.
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        // The pass that ends the Exposure line's quiet count.
        if let Some(left) = crate::exposure::quiet_left(self) {
            ctx.request_repaint_after(left);
        }
        // The pass that looks again at a cap patch that failed.
        if let Some(left) = crate::caps::retry_left(self) {
            ctx.request_repaint_after(left);
        }
        // The pass at which the open project's changes are copied.
        if let Some(due) = self.autosave.due() {
            ctx.request_repaint_after(due.saturating_duration_since(self.autosave.now()));
        }
        // The pass at which K and L held on together begin ¼ play.
        if let Some(left) = self.jkl.hold_left(ctx.input(|i| i.time)) {
            ctx.request_repaint_after(left);
        }
    }

    fn menu_ui(&mut self, ui: &mut egui::Ui) {
        egui::MenuBar::new().ui(ui, |ui| {
            let doc = self.reframe.doc.is_some();
            ui.menu_button("File", |ui| {
                let keys = self.settings.shortcuts.clone();
                if ui
                    .add(egui::Button::new("Open…").keys_text(keys.text(Action::Open)))
                    .clicked()
                {
                    self.files.focus = true;
                    ui.close();
                }
                ui.menu_button(crate::recent::OPEN_RECENT, |ui| {
                    crate::recent::menu_ui(self, ui);
                });
                if ui
                    .add(
                        egui::Button::new(crate::recover::RECOVER_ITEM)
                            .keys_text(keys.text(Action::Recover)),
                    )
                    .clicked()
                {
                    crate::recover::open_window(self);
                    ui.close();
                }
                let saving = self.reframe.saving();
                if ui
                    .add_enabled(
                        doc && !saving,
                        egui::Button::new("Save").keys_text(keys.text(Action::Save)),
                    )
                    .clicked()
                {
                    self.save();
                    ui.close();
                }
                if ui
                    .add_enabled(
                        doc && !saving,
                        egui::Button::new("Save as…").keys_text(keys.text(Action::SaveAs)),
                    )
                    .clicked()
                {
                    self.open_save_as();
                    ui.close();
                }
                // Without a project, a running export can still be
                // followed.
                let export = doc || self.export.running();
                if ui
                    .add_enabled(
                        export,
                        egui::Button::new("Export…").keys_text(keys.text(Action::Export)),
                    )
                    .clicked()
                {
                    self.open_export();
                    ui.close();
                }
                if ui
                    .add_enabled(
                        doc,
                        egui::Button::new("Close").keys_text(keys.text(Action::Close)),
                    )
                    .clicked()
                {
                    self.close_project();
                    ui.close();
                }
                ui.separator();
                if ui
                    .add(egui::Button::new("Settings…").keys_text(keys.text(Action::Settings)))
                    .clicked()
                {
                    self.settings_open = true;
                    ui.close();
                }
                if ui
                    .add(egui::Button::new("Quit").keys_text(keys.text(Action::Quit)))
                    .clicked()
                {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| self.edit_menu(ui));
            ui.menu_button("View", |ui| {
                let now = ui.input(|i| i.time);
                // The timeline for one clip too (M5.5); a sequence always
                // shows it.
                let mut timeline = self.timeline.shown || self.sequence_mode();
                let label = self.with_keys("Timeline", Action::ToggleTimeline);
                if ui
                    .add_enabled(
                        !self.sequence_mode(),
                        egui::Checkbox::new(&mut timeline, label),
                    )
                    .changed()
                {
                    self.timeline.shown = timeline;
                }
                ui.separator();
                for p in Preset::ALL {
                    if ui
                        .selectable_label(self.view.preset == p, p.label())
                        .clicked()
                    {
                        self.view.switch_to(p, now);
                    }
                }
                ui.separator();
                let mut morph = self.view.lens.morph;
                if ui
                    .add(egui::Slider::new(&mut morph, 0.0..=1.0).text("Morph"))
                    .changed()
                {
                    self.view.set_morph(morph);
                }
                egui::ComboBox::from_label("Morph to")
                    .selected_text(crate::view::projection_label(self.view.lens.to))
                    .show_ui(ui, |ui| {
                        for p in Preset::ALL {
                            let to = p.projection();
                            if ui
                                .selectable_label(self.view.lens.to == to, p.label())
                                .clicked()
                            {
                                self.view.set_morph_target(to);
                            }
                        }
                    });
                ui.separator();
                let mut aniso = self.view.filter == Filter::Anisotropic;
                let can = self.gpu.caps.anisotropy;
                let label = self.with_keys("Anisotropic filtering", Action::Anisotropic);
                if ui
                    .add_enabled(can, egui::Checkbox::new(&mut aniso, label))
                    .changed()
                {
                    self.set_anisotropic(aniso);
                }
                let label = self.with_keys("Overlay", Action::ToggleOverlay);
                ui.checkbox(&mut self.settings.overlay, label);
                // A view of the open pair's lenses, the session's own: no
                // edit, no notice, and no settings key (M3 plan 13.2).
                if self.snapshot.lock.is_some() {
                    let label = self.with_keys("Raw lenses", Action::RawLenses);
                    ui.checkbox(&mut self.raw_lenses, label);
                }
                // The proxies setting, whatever the lock (M3 plan 15): the
                // switch itself is `proxy::tick`'s.
                let mut proxies = self.settings.proxies == crate::settings::Proxies::WhenPresent;
                let label = self.with_keys("Proxies (LRV)", Action::Proxies);
                if ui.checkbox(&mut proxies, label).changed() {
                    self.toggle_proxies();
                }
                let sphere = self.sphere_output();
                let label = self.with_keys("Preview the 360 output", Action::Preview360);
                ui.add_enabled(
                    sphere,
                    egui::Checkbox::new(&mut self.reframe.equirect_preview, label),
                )
                .on_disabled_hover_text(
                    "For a 360 output: set it in the Inspector or the export window",
                );
                let label = self.with_keys("Loop in to out", Action::ToggleLoop);
                // The source view's own loop while it shows (M5.7).
                let looping = if crate::source_view::showing(self) {
                    &mut self.source.looping
                } else {
                    &mut self.reframe.looping
                };
                ui.add_enabled(
                    self.reframe.doc.is_some(),
                    egui::Checkbox::new(looping, label),
                );
            });
            ui.menu_button("Help", |ui| {
                ui.label(format!(
                    "{} {}",
                    spherecut_core::brand::APP_NAME,
                    spherecut_core::brand::VERSION
                ));
                ui.separator();
                let help = self.settings.shortcuts.help();
                egui::ScrollArea::vertical()
                    .max_height(480.0)
                    .show(ui, |ui| ui.label(help));
            });
        });
    }

    /// Edit ▸: undo and redo by their steps' labels, and the reframer's
    /// edits by their keys.
    fn edit_menu(&mut self, ui: &mut egui::Ui) {
        let doc = self.reframe.doc.is_some();
        let undo = self.reframe.doc.as_ref().and_then(|d| d.undo_label());
        let redo = self.reframe.doc.as_ref().and_then(|d| d.redo_label());
        let label = |verb: &str, step: &Option<String>| match step {
            Some(l) => format!("{verb} {l}"),
            None => verb.to_owned(),
        };
        if ui
            .add_enabled(
                undo.is_some(),
                egui::Button::new(label("Undo", &undo))
                    .keys_text(self.settings.shortcuts.text(Action::Undo)),
            )
            .clicked()
        {
            self.undo();
            ui.close();
        }
        if ui
            .add_enabled(
                redo.is_some(),
                egui::Button::new(label("Redo", &redo))
                    .keys_text(self.settings.shortcuts.text(Action::Redo)),
            )
            .clicked()
        {
            self.redo();
            ui.close();
        }
        ui.separator();
        let selected = self
            .reframe
            .doc
            .as_ref()
            .is_some_and(|d| !d.selection.is_empty());
        let keyed = self.reframe.flat_output().is_some();
        // The source view's cut onto the timeline (M5.6).
        let source = crate::source_view::showing(self);
        // The timeline's clips selected, for links and sync (M5.9).
        let clips = crate::timeline_pane::shown(self) && !self.timeline.selection.is_empty();
        type Item = (&'static str, Action, bool, fn(&mut AppState));
        let items: [Item; 12] = [
            (
                "Key the view",
                Action::KeyView,
                keyed && !source,
                AppState::key_view,
            ),
            ("Set in", Action::SetIn, doc, AppState::set_in),
            ("Set out", Action::SetOut, doc, AppState::set_out),
            (
                "Insert from the source",
                Action::InsertFromSource,
                source,
                |s| {
                    crate::insert::put_source(s, true);
                },
            ),
            (
                "Overwrite from the source",
                Action::OverwriteFromSource,
                source,
                |s| {
                    crate::insert::put_source(s, false);
                },
            ),
            (
                "Razor at the playhead",
                Action::RazorAtPlayhead,
                doc && !source,
                crate::timeline_pane::razor_at_playhead,
            ),
            (
                "Add marker",
                Action::AddMarker,
                doc && !source,
                AppState::add_marker,
            ),
            (
                "Delete keys",
                Action::Delete,
                selected,
                AppState::remove_selected,
            ),
            (
                "Link clips",
                Action::LinkClips,
                clips,
                crate::timeline_pane::link_selected,
            ),
            (
                "Unlink clips",
                Action::UnlinkClips,
                clips,
                crate::timeline_pane::unlink_selected,
            ),
            (
                "Move into sync",
                Action::MoveIntoSync,
                clips,
                crate::timeline_pane::sync_selected,
            ),
            (
                "Clip's own sound",
                Action::ClipSound,
                clips,
                crate::timeline_pane::clip_sound_selected,
            ),
        ];
        for (text, action, enabled, run) in items {
            let key = self.settings.shortcuts.text(action);
            if ui
                .add_enabled(enabled, egui::Button::new(text).keys_text(key))
                .clicked()
            {
                run(self);
                ui.close();
            }
        }
        // A camera's pair back to one picture, its lenses shown side by
        // side (M3 plan 18.2), for any media whose source isn't one; and
        // a file shown flat for its metadata alone.
        let other = self.can_treat_as_equirect();
        let key = self.settings.shortcuts.text(Action::TreatAsEquirect);
        if ui
            .add_enabled(other, egui::Button::new(TREAT_AS_EQUIRECT).keys_text(key))
            .clicked()
        {
            self.treat_as_equirect();
            ui.close();
        }
    }

    /// Whether the view holds still: while a seam drag is up (M3 plan
    /// 13.4, D70; the review's T3), since each of its moves is solved
    /// under the view its press saw and turns lens B, never the view. One
    /// rule for every input that changes the view without a click: the
    /// view keys R, +, =, −, 1, 2 and 3 do nothing (they are still taken,
    /// so nothing else reads them), nor do the wheel and a pinch over the
    /// viewer; play, a seek, a step, an edit and Escape end the drag as
    /// before. A change of the view under way at the press, a zoom still
    /// waiting on `reframe::SETTLE` or a projection switch, was kept there
    /// (`fine_tune::seam_drag_start`), and one under way isn't kept until
    /// the drag ends (`watch_view`), so the drag's step is never between
    /// a change's.
    pub(crate) fn view_held(&self) -> bool {
        self.reframe.stitch.seam_drag.is_some()
    }

    /// The window's keys, while no text field has focus and the
    /// Shortcuts page isn't taking a chord: each press the shortcut map
    /// finds an action for where it is live (the source view, the
    /// timeline shown; M5.7, D124) runs that action. Alt held through a
    /// seam drag leaves Alt+K, Alt+[ and Alt+] as they are: a key is a key
    /// press, and a drag presses none.
    fn keys(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().text_edit_focused() || self.shortcuts_page.taking.is_some() {
            return;
        }
        let live = Live {
            source: crate::source_view::showing(self),
            timeline: crate::timeline_pane::shown(self),
            bin: false,
            focus: ui.memory(|m| m.focused().is_some()),
        };
        let map = &self.settings.shortcuts;
        let actions = ui.input_mut(|i| map.take(i, live));
        for a in actions {
            self.run(a, ui);
        }
    }

    /// Run `action`, as its key or its menu item does. An action of the
    /// pointer does nothing here.
    pub(crate) fn run(&mut self, action: Action, ui: &mut egui::Ui) {
        self.last_action = Some(action);
        // The view keys do nothing while the view is held (a seam drag).
        let held = self.view_held();
        let t = ui.input(|i| i.time);
        let timeline = crate::timeline_pane::shown(self);
        let clips = timeline && !self.timeline.selection.is_empty();
        match action {
            Action::PlayPause => self.toggle_play(),
            Action::ShuttleForward => self.shuttle(crate::shuttle::Press::Forward, ui),
            Action::ShuttleBack => self.shuttle(crate::shuttle::Press::Back, ui),
            Action::Stop => self.shuttle(crate::shuttle::Press::Stop, ui),
            Action::SlowForward => self.shuttle(crate::shuttle::Press::SlowForward, ui),
            Action::SlowBack => self.shuttle(crate::shuttle::Press::SlowBack, ui),
            Action::StepForward => self.step(1),
            Action::StepBack => self.step(-1),
            Action::JumpForward => self.jump(1),
            Action::JumpBack => self.jump(-1),
            Action::GoToStart => {
                if crate::source_view::showing(self) {
                    crate::source_view::seek_end(self, false);
                } else if self.sequence_mode() {
                    self.seek_sequence(Time::ZERO, SeekMode::Exact);
                } else {
                    self.seek(Time::ZERO, SeekMode::Exact);
                }
            }
            Action::GoToEnd => self.seek_last(),
            Action::PrevKey => self.seek_key(false),
            Action::NextKey => self.seek_key(true),
            Action::PrevCut => crate::shuttle::seek_cut(self, false),
            Action::NextCut => crate::shuttle::seek_cut(self, true),
            Action::PrevMarker => crate::shuttle::seek_marker(self, false),
            Action::NextMarker => crate::shuttle::seek_marker(self, true),
            Action::ZoomIn | Action::ZoomOut => {
                // Over the timeline its zoom (M5.5), else the view's.
                let factor = if action == Action::ZoomIn {
                    ZOOM_STEP
                } else {
                    1.0 / ZOOM_STEP
                };
                let pointer = ui.input(|i| i.pointer.hover_pos());
                if crate::timeline_pane::hovered(self, pointer) {
                    let step = if action == Action::ZoomIn {
                        crate::timeline_pane::ZOOM_STEP
                    } else {
                        1.0 / crate::timeline_pane::ZOOM_STEP
                    };
                    crate::timeline_pane::zoom_keys(self, step, pointer);
                } else if !held {
                    self.view.zoom(factor, glam::DVec2::ZERO);
                }
            }
            Action::PresetRect | Action::PresetFisheye | Action::PresetTinyPlanet => {
                let preset = match action {
                    Action::PresetRect => Preset::Rectilinear,
                    Action::PresetFisheye => Preset::Fisheye,
                    _ => Preset::TinyPlanet,
                };
                if !held {
                    self.view.switch_to(preset, t);
                }
            }
            Action::ResetView => {
                if !held {
                    self.view.reset();
                }
            }
            Action::KeyView => self.key_view(),
            Action::SetIn => self.set_in(),
            Action::SetOut => self.set_out(),
            Action::ClearRange => self.clear_range(),
            Action::AddMarker => self.add_marker(),
            // Delete lifts the timeline's clips selected (M5.5); without
            // clips selected it takes the sequence marker selected
            // (M5.9), else the keys.
            Action::Delete => {
                if clips {
                    crate::timeline_pane::delete(self, false);
                } else if timeline && self.timeline.marker.is_some() {
                    crate::timeline_pane::delete_marker(self);
                } else {
                    self.remove_selected();
                }
            }
            Action::RippleDelete => {
                if clips {
                    crate::timeline_pane::delete(self, true);
                }
            }
            Action::ToolSelect => self.timeline.tool = crate::timeline_pane::Tool::Select,
            Action::ToolRazor => self.timeline.tool = crate::timeline_pane::Tool::Razor,
            Action::ToolRipple => self.timeline.tool = crate::timeline_pane::Tool::Ripple,
            Action::ToolRoll => self.timeline.tool = crate::timeline_pane::Tool::Roll,
            Action::ToolSlip => self.timeline.tool = crate::timeline_pane::Tool::Slip,
            Action::ToolSlide => self.timeline.tool = crate::timeline_pane::Tool::Slide,
            Action::ToggleSnapping => self.timeline.snapping = !self.timeline.snapping,
            Action::FitTimeline => self.timeline.view = None,
            Action::RazorAtPlayhead => crate::timeline_pane::razor_at_playhead(self),
            Action::LinkedSelection => self.timeline.linked = !self.timeline.linked,
            Action::LinkClips => crate::timeline_pane::link_selected(self),
            Action::UnlinkClips => crate::timeline_pane::unlink_selected(self),
            Action::MoveIntoSync => crate::timeline_pane::sync_selected(self),
            Action::ClipSound => crate::timeline_pane::clip_sound_selected(self),
            Action::InsertFromSource => {
                crate::insert::put_source(self, true);
            }
            Action::OverwriteFromSource => {
                crate::insert::put_source(self, false);
            }
            Action::Open => self.files.focus = true,
            Action::Save => self.save(),
            Action::SaveAs => self.open_save_as(),
            Action::Close => {
                if self.reframe.doc.is_some() {
                    self.close_project();
                }
            }
            Action::Recover => crate::recover::open_window(self),
            Action::Export => self.open_export(),
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::TreatAsEquirect => {
                if self.can_treat_as_equirect() {
                    self.treat_as_equirect();
                }
            }
            Action::Proxies => self.toggle_proxies(),
            Action::RawLenses => {
                if self.snapshot.lock.is_some() {
                    self.raw_lenses = !self.raw_lenses;
                }
            }
            Action::ToggleOverlay => self.settings.overlay = !self.settings.overlay,
            Action::Settings => self.settings_open = true,
            Action::Preview360 => {
                if self.sphere_output() {
                    self.reframe.equirect_preview = !self.reframe.equirect_preview;
                }
            }
            // In the source view, its own loop (M5.7).
            Action::ToggleLoop if crate::source_view::showing(self) => {
                self.source.looping = !self.source.looping;
            }
            Action::ToggleLoop => self.toggle_loop(),
            Action::Anisotropic => {
                if self.gpu.caps.anisotropy {
                    self.set_anisotropic(self.view.filter != Filter::Anisotropic);
                }
            }
            Action::ToggleTimeline => {
                if !self.sequence_mode() {
                    self.timeline.shown = !self.timeline.shown;
                }
            }
            Action::Quit => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
            // The bin takes its own keys where it is drawn; the rest are
            // the pointer's.
            Action::BinUnselect
            | Action::Scrub
            | Action::LookAround
            | Action::Morph
            | Action::CurveHandles
            | Action::AloneDrag
            | Action::StripHandles
            | Action::TrackSwitches
            | Action::AddTrack
            | Action::RemoveTrack
            | Action::RulerMarkers
            | Action::TimelineView
            | Action::BinAdd
            | Action::BinRemove
            | Action::BinRelink
            | Action::BinSearch
            | Action::BinCheck
            | Action::BinSelect
            | Action::OpenInSource
            | Action::ViewerSwitch
            | Action::SourceMarks
            | Action::DropOnTimeline
            | Action::TargetTracks
            | Action::OpenRecent
            | Action::ForgetMissing
            | Action::ReplaceFile
            | Action::InfoFiles
            | Action::DoctorPane
            | Action::StitchIt
            | Action::SwapLenses
            | Action::TableGeometry
            | Action::AdvancedSwitches
            | Action::LensNumbers
            | Action::SeamWidthDistance
            | Action::TreatMistagged
            | Action::SeamTurn
            | Action::SeamDistance
            | Action::MeasureSeam
            | Action::EstimateDistance
            | Action::ApplyProfile
            | Action::SaveProfile
            | Action::UseProfileForCamera
            | Action::OpenWithDefaultProfile
            | Action::ExposureMode
            | Action::ExposureAnalyse
            | Action::Caps
            | Action::OpenMaster
            | Action::SeamView
            | Action::ProfileNoticeUndo
            | Action::SphereOverview
            | Action::Layout
            | Action::Help => {}
        }
    }

    /// `words` with `action`'s chords after them, as a menu's check box
    /// shows them.
    pub(crate) fn with_keys(&self, words: &str, action: Action) -> String {
        self.settings.shortcuts.hint(words, action)
    }

    /// Whether Edit ▸ Treat as equirect applies: a camera's pair, or a
    /// file shown flat for its metadata alone.
    fn can_treat_as_equirect(&self) -> bool {
        self.mistagged()
            || self
                .reframe
                .doc
                .as_ref()
                .and_then(Doc::media)
                .is_some_and(|m| m.source != Source::Equirect {})
    }

    /// Whether the project's output is a 360 one, which the equirect
    /// preview shows.
    fn sphere_output(&self) -> bool {
        self.reframe.doc.as_ref().is_some_and(|d| {
            matches!(
                d.project.the_sequence().output,
                spherecut_core::project::Output::Equirect { .. }
            )
        })
    }

    /// The anisotropic filter on or off, and kept in the settings.
    fn set_anisotropic(&mut self, on: bool) {
        self.view.filter = if on {
            Filter::Anisotropic
        } else {
            Filter::Isotropic
        };
        self.settings.anisotropic = on;
    }

    /// The proxies setting turned over, as View ▸ Proxies (LRV) turns it:
    /// turned on, what the lookup found of the file's LRV is said.
    fn toggle_proxies(&mut self) {
        let on = self.settings.proxies != crate::settings::Proxies::WhenPresent;
        self.settings.proxies = if on {
            crate::settings::Proxies::WhenPresent
        } else {
            crate::settings::Proxies::Off
        };
        self.apply_settings();
        if on {
            crate::proxy::ask(self);
        }
    }

    /// The settings into the view and the player, after the window
    /// changed them.
    pub fn apply_settings(&mut self) {
        self.view.filter = settings::filter(&self.settings, self.gpu.caps.anisotropy);
        if let Some(p) = &self.player {
            let mut config = p.config();
            self.settings
                .apply(&mut config, self.cache_override.is_some());
            if let Some(q) = &self.seq {
                q.player.set_config(config.clone());
            }
            self.source.set_config(config.clone());
            p.set_config(config);
        }
    }

    /// Play or pause what the viewer shows: the source (M5.6), the
    /// sequence or the one player.
    pub fn toggle_play(&mut self) {
        // What the player says now, not the pass's snapshot: a J earlier
        // in the pass plays already (the M5.7 review's finding H).
        let playing = self.play_wanted();
        // Space plays at 1, whatever J, K and L left.
        if !playing {
            self.normal_rate();
        }
        if crate::source_view::showing(self) {
            crate::source_view::toggle_play(self, playing);
            return;
        }
        if self.player.is_none() {
            return;
        }
        if !playing {
            self.end_look();
        }
        if let Some(q) = self.seq.as_ref().filter(|q| q.live) {
            if playing {
                q.player.pause();
            } else {
                q.player.play();
            }
            return;
        }
        let Some(p) = &self.player else { return };
        if playing {
            p.pause();
        } else {
            p.play();
        }
    }

    /// `frames` on or back in what the viewer shows.
    pub fn step(&mut self, frames: i32) {
        self.end_look();
        if crate::source_view::showing(self) {
            crate::source_view::step(self, frames);
            return;
        }
        if let Some(q) = self.seq.as_ref().filter(|q| q.live) {
            q.player.step(frames);
            return;
        }
        // Under a proxy, a step of the master's frames, not the LRV's.
        if let Some(at) = crate::proxy::step_to(self, frames) {
            if let Some(p) = &self.player {
                p.pause();
            }
            self.seek(at, SeekMode::Exact);
            return;
        }
        if let Some(p) = &self.player {
            p.step(frames);
        }
    }

    /// Seek to `at` in the focused clip's source time: the one player's
    /// file time, or in a sequence that time of the focused clip mapped
    /// into the sequence.
    pub fn seek(&mut self, at: Time, mode: SeekMode) {
        if self.sequence_mode() {
            // The focused clip's source time, held to its trim so that a
            // click in the strip past it stays on the clip (review
            // finding 2), into the sequence's time.
            let t = self.reframe.doc.as_ref().map_or(at, |d| {
                let clip = d.clip();
                let last = clip
                    .source
                    .end
                    .checked_sub(d.rate().frame_duration())
                    .unwrap_or(clip.source.start)
                    .max(clip.source.start);
                crate::sequence::sequence_of(clip, at.clamp(clip.source.start, last))
            });
            self.seek_sequence(t, mode);
            return;
        }
        self.end_look();
        let at = crate::proxy::to_player(self, at);
        if let Some(p) = &self.player {
            p.seek(at, mode);
        }
    }

    fn jump(&mut self, secs: i64) {
        if crate::source_view::showing(self) {
            crate::source_view::jump(self, secs);
            return;
        }
        if let (Some(at), Some(d)) = (self.sequence_time(), self.sequence_duration()) {
            let to = if secs >= 0 {
                at.checked_add(Time::from_secs(secs))
            } else {
                at.checked_sub(Time::from_secs(-secs))
            };
            let to = to.unwrap_or(Time::ZERO).clamp(Time::ZERO, d);
            self.seek_sequence(to, SeekMode::Exact);
            return;
        }
        let at = self.clock_info().0;
        let to = if secs >= 0 {
            at.checked_add(Time::from_secs(secs))
        } else {
            at.checked_sub(Time::from_secs(-secs))
        };
        let to = to.unwrap_or(Time::ZERO).max(Time::ZERO);
        let to = match self.duration() {
            Some(d) => to.min(transport::last_frame_time(d, self.clock_info().1)),
            None => to,
        };
        self.seek(to, SeekMode::Exact);
    }

    fn seek_last(&mut self) {
        if crate::source_view::showing(self) {
            crate::source_view::seek_end(self, true);
            return;
        }
        if let Some(d) = self.sequence_duration() {
            // The sequence holds a time past its last frame to that frame.
            self.seek_sequence(d, SeekMode::Exact);
            return;
        }
        if let Some(d) = self.duration() {
            let at = transport::last_frame_time(d, self.clock_info().1);
            self.seek(at, SeekMode::Exact);
        }
    }

    pub fn stream0(&self) -> Option<&VideoStreamInfo> {
        self.streams.first().and_then(Option::as_ref)
    }

    /// The clip's duration: the first stream's, else its end once decoded.
    /// Under a proxy, the master's ([`AppState::clock_info`]).
    pub fn duration(&self) -> Option<Time> {
        self.clock_info()
            .1
            .and_then(|i| i.duration)
            .or_else(|| self.snapshot.streams.first().and_then(|s| s.end))
    }

    /// What the viewer says in place of a picture, while it has none.
    pub fn placeholder(&self) -> Option<&'static str> {
        if self.shown.is_some() {
            return None;
        }
        // A source that shows nothing says why on the picture (M5.6).
        if crate::source_view::showing(self) {
            return crate::source_view::unshown(self)
                .is_none()
                .then_some("Decoding…");
        }
        if self.sequence_mode() {
            // A gap and an offline clip are black, the offline clip named.
            return (!crate::sequence::black(self)).then_some("Decoding…");
        }
        Some(match self.snapshot.state {
            PlayState::Empty if self.reframe.loading() => "Opening the project…",
            PlayState::Empty if self.reframe.doc.is_some() => "The project's video is missing",
            PlayState::Empty => "Open a video or a project from the Files pane",
            PlayState::Failed => "This file can't be shown",
            _ => "Decoding…",
        })
    }

    /// The viewer pane: the picture over the transport bar.
    fn viewer_ui(&mut self, ui: &mut egui::Ui, now: Instant) {
        // Which the viewer shows, the timeline or a source, once a source
        // was shown (M5.6).
        if self.source.last.is_some() {
            egui::Panel::top("viewer-which").show(ui, |ui| {
                crate::source_view::switch_ui(self, ui);
            });
        }
        egui::Panel::bottom("transport").show(ui, |ui| {
            transport::bar_ui(self, ui, now);
        });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(egui::Color32::BLACK))
            .show(ui, |ui| self.picture_ui(ui));
    }

    /// The projected picture, and the drag and zoom on it. With a flat
    /// output it is the keyed view (or a look-around, or a change being
    /// made) through the output frame, dimmed past it (M2 plan 10.2).
    fn picture_ui(&mut self, ui: &mut egui::Ui) {
        let t = ui.input(|i| i.time);
        self.view.settle(t);
        self.watch_view(Instant::now());
        self.apply_keys();
        let mut area = ui.available_rect_before_wrap();
        // The source view shows its media whole: no output frame, no
        // front being changed (M5.6).
        let source = crate::source_view::showing(self);
        let front = self.reframe.preview_front().filter(|_| !source);
        if front.is_some() {
            // The 360 output as it exports: 2:1, as large as fits.
            let w = area.width().min(area.height() * 2.0);
            area = egui::Rect::from_center_size(area.center(), egui::vec2(w, w / 2.0));
        }
        let response = ui.allocate_rect(area, egui::Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let rect = viewer::pixel_rect(area, ppp);
        self.viewer_rect = Some(rect);
        let vp = viewer::viewport(rect, ui.ctx());
        let framing = self.framing(viewer::physical(&vp)).filter(|_| !source);
        let free = ui.input(|i| i.modifiers.ctrl);
        // The raw view's pictures are flat: nothing to look around in.
        let raw = self.raw_view();
        if raw {
            self.drag = None;
        } else if let Some(front) = front {
            self.drag = None;
            self.front_ui(ui, &response, rect, front);
        } else {
            self.look_ui(ui, &response, &vp, ppp, free, framing);
        }
        if response.double_clicked() {
            self.toggle_play();
        }

        // What to draw: the first stream's frame on screen, projected, or
        // a stitched pair's two lenses at one time, as the pass packed
        // them for the overview, through this view and the seam view's
        // mode, or in the raw view every stream's, flat.
        let presented = self.presented.take();
        let frames = presented.as_ref().map_or(&[][..], |p| &p.frames[..]);
        let mut view = ViewParams::new(self.view.q, self.view.lens);
        if let Some(f) = framing {
            view = view.framed(f);
        }
        if let Some(front) = front {
            view = ViewParams::equirect(front.quat());
        }
        let filter = self.view.filter;
        let shown = if source {
            crate::source_view::picture(self, view, filter, DebugMode::Off)
        } else if self.sequence_mode() {
            let debug = self.reframe.stitch.seam.debug();
            crate::sequence::picture(self, view, filter, debug)
        } else if self.stitched() {
            let debug = self.reframe.stitch.seam.debug();
            self.overview_frame
                .as_ref()
                .filter(|(source, _)| matches!(source, ViewerSource::Pair { .. }))
                .map(|(source, key)| (source.clone(), key.clone()))
                .map(|(source, key)| {
                    // Turned by `S` at the presented pair's time (M4 5.1).
                    let view = self.stab.turn(view, key.frames[0].time);
                    let key = DrawKey {
                        view,
                        filter,
                        debug,
                        ..key
                    };
                    (source, key)
                })
        } else {
            // The equirect's caps as the pass drew them for the overview,
            // so that the two never disagree.
            let caps = crate::caps::of_media(self, crate::caps::equirect_media(self));
            frames
                .first()
                .map(|s| one_capped(s, caps, DrawKey::one(s.slot, s.frame, view, filter)))
        };
        self.shown = shown.as_ref().map(|(_, k)| k.clone());
        let raw = if raw {
            frames
                .iter()
                .map(|s| RawDraw {
                    column: s.stream,
                    frame: s.gpu.clone(),
                    key: RawKey {
                        slot: s.slot,
                        frame: s.frame,
                        filter,
                    },
                })
                .collect()
        } else {
            Vec::new()
        };
        let flat = raw.is_empty();
        let shown = shown.filter(|_| flat);
        let perf = self.player.as_ref().map(|p| p.perf().clone());
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            rect,
            ViewerCallback {
                rect,
                shown,
                raw,
                columns: self.columns(),
                perf,
            },
        ));
        if !flat {
            self.lens_circles_ui(ui, &vp, frames);
        }
        drop(presented);
        crate::source_view::drawn(self);
        self.picture_notes(ui, &response, rect, framing.filter(|_| flat));
        // A sequence's offline clip, black, named (M5.5), and a clip no
        // surface draws, with why (review finding 13); a source that shows
        // nothing, with why (M5.6).
        let words = if source {
            crate::source_view::unshown(self)
        } else {
            crate::sequence::offline_name(self)
                .map(|name| format!("Offline: {name}"))
                .or_else(|| {
                    crate::sequence::unshowable(self)
                        .map(|(name, why)| format!("Not shown: {name}: {why}"))
                })
        };
        if let Some(words) = words {
            let line = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 24.0));
            ui.put(
                line,
                egui::Label::new(egui::RichText::new(words).color(egui::Color32::LIGHT_GRAY))
                    .wrap(),
            );
        }
    }

    /// In the raw view of a pair whose doc has a rig, each lens's 90° and
    /// θ_max circles over its column's picture (M3 plan 13.2), from
    /// `viewer::lens_circles` in its slot's pixels to where `raw_place`
    /// puts that picture in the viewer's `vp`. The column that shows block
    /// b is its track's; a column without a frame this pass has none.
    fn lens_circles_ui(
        &self,
        ui: &egui::Ui,
        vp: &egui::epaint::ViewportInPixels,
        frames: &[spherecut_playback::ShownFrame],
    ) {
        let Some((rig, _)) = self.reframe.doc.as_ref().and_then(|d| d.rig.as_ref()) else {
            return;
        };
        let ppp = ui.ctx().pixels_per_point();
        let size = viewer::physical(vp);
        let columns = self.columns();
        let colours = [
            egui::Color32::from_rgb(255, 210, 60),
            egui::Color32::from_rgb(80, 220, 255),
        ];
        for (b, lens) in rig.lenses.iter().enumerate() {
            let Some(frame) = frames.iter().find(|f| f.stream == lens.track) else {
                continue;
            };
            let slot = frame.gpu.shape().size;
            let (origin, extent) = viewer::raw_place(size, columns, lens.track, slot);
            let scale = egui::vec2(
                extent.0 as f32 / slot.0.max(1) as f32,
                extent.1 as f32 / slot.1.max(1) as f32,
            );
            let at = egui::pos2(
                vp.left_px as f32 + origin[0] as f32,
                vp.top_px as f32 + origin[1] as f32,
            );
            let picture = egui::Rect::from_min_size(
                at / ppp,
                egui::vec2(extent.0 as f32, extent.1 as f32) / ppp,
            );
            let painter = ui.painter_at(picture);
            for (circle, colour) in viewer::lens_circles(rig, b).into_iter().zip(colours) {
                let points = circle
                    .iter()
                    .map(|p| {
                        let px = at + egui::vec2(p.x as f32 * scale.x, p.y as f32 * scale.y);
                        egui::pos2(px.x / ppp, px.y / ppp)
                    })
                    .collect();
                painter.add(egui::Shape::closed_line(
                    points,
                    egui::Stroke::new(1.0, colour),
                ));
            }
        }
    }

    /// Drag to look around, and zoom with the wheel or a pinch, the
    /// pointer mapped through the output frame when there is one.
    ///
    /// An Alt press near the seam of the stitched pair starts a seam drag
    /// in place of the look drag (M3 plan 13.4,
    /// [`crate::fine_tune::seam_drag_start`]): Alt alone turns lens B,
    /// Shift+Alt drags the distance vertically. Which it is is fixed at
    /// the press: Shift or Alt let go of mid-drag changes nothing, and
    /// Ctrl's free mode is the look drag's alone. Its moves preview the
    /// tune, Escape lets it go unkept and its release is one step; it
    /// turns no view and sets no release of one, and the wheel and a
    /// pinch zoom nothing while it is up ([`AppState::view_held`]). An Alt
    /// press away from the seam, or with the window not stitched, is the
    /// look drag.
    fn look_ui(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        vp: &egui::epaint::ViewportInPixels,
        ppp: f32,
        free: bool,
        framing: Option<Framing>,
    ) {
        let mut through = ViewParams::new(self.view.q, self.view.lens);
        if let Some(f) = framing {
            through = through.framed(f);
        }
        let point = |pos| viewer::frame_point(pos, vp, ppp, &through);
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(origin) = ui.input(|i| i.pointer.press_origin())
        {
            let (alt, shift) = ui.input(|i| (i.modifiers.alt, i.modifiers.shift));
            let kind = if shift {
                SeamDragKind::Distance
            } else {
                SeamDragKind::Turn
            };
            let seam = alt
                && self.stitched()
                && crate::fine_tune::seam_drag_start(self, kind, point(origin), origin.y);
            if !seam {
                self.view.cancel_morph();
                self.drag = Some(self.view.grab(point(origin)));
                self.drag_from = Some((self.view.q, self.reframe.look));
            }
        }
        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(pos) = response.interact_pointer_pos()
        {
            if self.reframe.stitch.seam_drag.is_some() {
                crate::fine_tune::seam_drag_to(self, point(pos), pos.y);
            } else if let Some(mut start) = self.drag {
                let fit = self.view.drag_to(&mut start, point(pos), free);
                self.drag = Some(start);
                self.last_fit = Some(fit);
            }
        }
        if response.drag_stopped() {
            if self.reframe.stitch.seam_drag.is_some() {
                if escaped(ui) {
                    crate::fine_tune::seam_drag_cancel(self);
                } else {
                    crate::fine_tune::seam_drag_release(self);
                }
            } else {
                self.drag = None;
                match self.drag_from.take() {
                    Some((q, look)) if escaped(ui) => self.cancel_look(q, look),
                    _ => self.reframe.released = true,
                }
            }
        }
        if response.hovered()
            && !self.view_held()
            && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
        {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let p = point(pos);
            if scroll != 0.0 {
                self.view
                    .zoom((ZOOM_PER_POINT * f64::from(scroll)).exp(), p);
            }
            if zoom != 1.0 {
                self.view.zoom(f64::from(zoom), p);
            }
        }
    }

    /// A drag of the equirect preview turns the 360 output's front: the
    /// picture follows the pointer, and the release is one step.
    fn front_ui(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        front: Orientation,
    ) {
        if response.drag_started_by(egui::PointerButton::Primary)
            && let Some(p) = response.interact_pointer_pos()
        {
            self.reframe.front_drag = Some((front, p));
        }
        if let Some((start, from)) = self.reframe.front_drag
            && let Some(p) = response.interact_pointer_pos()
            && response.dragged()
        {
            let d = p - from;
            let y = start.ypr();
            let yaw = y.yaw - f64::from(d.x / rect.width().max(1.0)) * std::f64::consts::TAU;
            let pitch = (y.pitch + f64::from(d.y / rect.height().max(1.0)) * std::f64::consts::PI)
                .clamp(-std::f64::consts::FRAC_PI_2, std::f64::consts::FRAC_PI_2);
            let o = Orientation::from_ypr(spherecut_sphere::orient::Ypr::new(yaw, pitch, y.roll));
            if let (Ok(o), Some(doc)) = (o, &mut self.reframe.doc) {
                doc.front_preview = Some(o);
            }
        }
        if response.drag_stopped() && self.reframe.front_drag.take().is_some() {
            let edits = self
                .reframe
                .doc
                .as_ref()
                .filter(|_| !escaped(ui))
                .and_then(|d| d.front_preview.map(|o| d.set_front(o)))
                .unwrap_or_default();
            if let Some(doc) = &mut self.reframe.doc {
                doc.front_preview = None;
            }
            self.edit("Turn the front", &edits);
        }
    }

    /// The picture's label, its placeholder, the look-around's badge, and
    /// the overlay over it.
    fn picture_notes(
        &mut self,
        ui: &mut egui::Ui,
        response: &egui::Response,
        rect: egui::Rect,
        framing: Option<Framing>,
    ) {
        let placeholder = self.placeholder();
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Image,
                true,
                placeholder.unwrap_or("The picture"),
            )
        });
        if let Some(text) = placeholder {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(16.0),
                egui::Color32::GRAY,
            );
        }
        if self.reframe.look == Look::Around && placeholder.is_none() {
            // In the frame's corner: its rect is in the viewer's pixels.
            let ppp = ui.ctx().pixels_per_point();
            let corner = framing.map_or(rect.left_top(), |f| {
                rect.left_top() + egui::vec2(f.rect[0] as f32, f.rect[1] as f32) / ppp
            });
            let text = egui::RichText::new(crate::reframe::not_keyed(&self.settings.shortcuts))
                .color(egui::Color32::WHITE)
                .background_color(egui::Color32::from_black_alpha(160));
            let at =
                egui::Rect::from_min_size(corner + egui::vec2(8.0, 8.0), egui::vec2(220.0, 20.0));
            ui.put(at, egui::Label::new(text).selectable(false));
        }
        if self.settings.overlay {
            crate::overlay::overlay_ui(self, ui, rect);
        } else {
            self.overlay.last = None;
        }
    }
}

/// The tiles' view of the app.
struct Behavior<'a> {
    state: &'a mut AppState,
    now: Instant,
}

impl egui_tiles::Behavior<Pane> for Behavior<'_> {
    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile: TileId,
        pane: &mut Pane,
    ) -> egui_tiles::UiResponse {
        match pane {
            Pane::Viewer => self.state.viewer_ui(ui, self.now),
            Pane::Info => crate::panes::info_ui(self.state, ui),
            Pane::Doctor => crate::panes::doctor_ui(self.state, ui),
            Pane::Inspector => crate::inspector::inspector_ui(self.state, ui),
            Pane::Curves => crate::curves::curves_ui(self.state, ui),
            Pane::Sphere => crate::overview::overview_ui(self.state, ui),
            Pane::Stitch => crate::stitch::stitch_ui(self.state, ui),
            Pane::Stabilize => crate::stabilize::stabilize_ui(self.state, ui),
            Pane::Timeline => crate::timeline_pane::timeline_ui(self.state, ui),
            Pane::Bin => crate::media_bin::bin_ui(self.state, ui),
            Pane::Files => {
                let can_add = self.state.reframe.doc.is_some();
                match self.state.files.ui(ui, can_add) {
                    Some(crate::panes::FilesAsk::Open(path)) => {
                        self.state.settings.last_dir = self.state.files.dir().map(PathBuf::from);
                        self.state.open(path);
                    }
                    Some(crate::panes::FilesAsk::Add(path)) => {
                        crate::media_bin::add(self.state, vec![path]);
                    }
                    None => {}
                }
            }
        }
        egui_tiles::UiResponse::None
    }

    fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
        pane.title().into()
    }

    fn tab_title_for_tile(&mut self, tiles: &Tiles<Pane>, tile_id: TileId) -> egui::WidgetText {
        tile_title(tiles, tile_id).into()
    }

    fn simplification_options(&self) -> egui_tiles::SimplificationOptions {
        egui_tiles::SimplificationOptions {
            all_panes_must_have_tabs: false,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// The tree a538778's `default_tree` built, before the Stitch pane:
    /// the viewer, and beside it the tabs of Info, Inspector, Doctor and
    /// Files over the tabs of Curves and Sphere.
    fn six_panes() -> Tree<Pane> {
        let mut tiles = Tiles::default();
        let viewer = tiles.insert_pane(Pane::Viewer);
        let mut tabs = |panes: &[Pane]| {
            let panes = panes.iter().map(|p| tiles.insert_pane(*p)).collect();
            tiles.insert_tab_tile(panes)
        };
        let upper = tabs(&[Pane::Info, Pane::Inspector, Pane::Doctor, Pane::Files]);
        let lower = tabs(&[Pane::Curves, Pane::Sphere]);
        let side = tiles.insert_vertical_tile(vec![upper, lower]);
        let root = tiles.insert_horizontal_tile(vec![viewer, side]);
        Tree::new(egui::Id::unique("six panes"), root, tiles)
    }

    /// a538778's rule, kept for the controls: a pane the saved tree lacks
    /// joins the tabs that hold Info, else the first tabs, else the root.
    fn old_with_every_pane(mut tree: Tree<Pane>) -> Tree<Pane> {
        for pane in std::iter::once(Pane::Viewer).chain(Pane::SIDE) {
            if tree.tiles.find_pane(&pane).is_some() {
                continue;
            }
            let id = tree.tiles.insert_pane(pane);
            let tabs = tree
                .tiles
                .find_pane(&Pane::Info)
                .and_then(|info| tree.tiles.parent_of(info))
                .filter(|p| {
                    matches!(
                        tree.tiles.get(*p),
                        Some(Tile::Container(Container::Tabs(_)))
                    )
                })
                .or_else(|| {
                    tree.tiles.iter().find_map(|(id, t)| {
                        matches!(t, Tile::Container(Container::Tabs(_))).then_some(*id)
                    })
                });
            match tabs.or(tree.root) {
                Some(parent) => {
                    if let Some(Tile::Container(c)) = tree.tiles.get_mut(parent) {
                        c.add_child(id);
                    }
                }
                None => tree.root = Some(id),
            }
        }
        tree
    }

    /// How many tiles show `pane`.
    fn count(tree: &Tree<Pane>, pane: Pane) -> usize {
        tree.tiles
            .iter()
            .filter(|(_, t)| matches!(t, Tile::Pane(p) if *p == pane))
            .count()
    }

    /// The container that holds `pane`'s tile, and that tile's place in
    /// it.
    fn place(tree: &Tree<Pane>, pane: Pane) -> Option<(TileId, usize)> {
        let tile = tree.tiles.find_pane(&pane)?;
        let parent = tree.tiles.parent_of(tile)?;
        let Some(Tile::Container(Container::Tabs(t))) = tree.tiles.get(parent) else {
            return Some((parent, usize::MAX));
        };
        Some((parent, t.children.iter().position(|c| *c == tile)?))
    }

    /// Check (i): on the six-pane tree, the Stitch pane is there once, in
    /// the tabs that hold Curves, after Sphere.
    fn joins_curves(with: fn(Tree<Pane>) -> Tree<Pane>) -> Result<(), String> {
        let tree = with(six_panes());
        let n = count(&tree, Pane::Stitch);
        let stitch = place(&tree, Pane::Stitch);
        let curves = place(&tree, Pane::Curves);
        let sphere = place(&tree, Pane::Sphere);
        let info = place(&tree, Pane::Info);
        match (stitch, curves, sphere) {
            (Some(st), Some(c), Some(sp)) if n == 1 && st.0 == c.0 && st.1 > sp.1 => Ok(()),
            _ => Err(format!(
                "{n} Stitch panes, at {stitch:?}; Curves at {curves:?}, Sphere at {sphere:?}, \
                 Info at {info:?}"
            )),
        }
    }

    /// Check (iv): on a tree split by hand, Curves and Sphere each alone
    /// in tabs of their own under the upper tabs, the Stitch pane joins
    /// Curves', SIDE's order deciding, and not Sphere's.
    fn joins_the_first_of_its_row(with: fn(Tree<Pane>) -> Tree<Pane>) -> Result<(), String> {
        let mut tiles = Tiles::default();
        let viewer = tiles.insert_pane(Pane::Viewer);
        let mut tabs = |panes: &[Pane]| {
            let panes = panes.iter().map(|p| tiles.insert_pane(*p)).collect();
            tiles.insert_tab_tile(panes)
        };
        let upper = tabs(&[Pane::Info, Pane::Inspector, Pane::Doctor, Pane::Files]);
        let curves = tabs(&[Pane::Curves]);
        let sphere = tabs(&[Pane::Sphere]);
        let side = tiles.insert_vertical_tile(vec![upper, curves, sphere]);
        let root = tiles.insert_horizontal_tile(vec![viewer, side]);
        let tree = with(Tree::new(egui::Id::unique("split"), root, tiles));
        let at = place(&tree, Pane::Stitch).map(|(p, _)| p);
        match (count(&tree, Pane::Stitch), at) {
            (1, Some(p)) if p == curves => Ok(()),
            (n, _) => Err(format!(
                "{n} Stitch panes, in {at:?}; Curves' tabs are {curves:?}, Sphere's {sphere:?}, \
                 the upper tabs {upper:?}"
            )),
        }
    }

    /// A layout saved before the Stitch pane gains it in the lower row,
    /// in the tabs of the first other pane of that row the layout holds,
    /// in SIDE's order: on M2's six-pane tree (i) and on one split by hand
    /// (iv). A tree that has every pane comes back as it was (ii), and one
    /// with no tabs holding a pane of the lower row gets each pane it
    /// lacks in Info's tabs (iii), as it did before. Controls: a538778's
    /// rule, every pane beside Info, fails (i) and (iv).
    #[test]
    fn an_old_layout_gains_the_stitch_pane_in_the_lower_row() {
        joins_curves(with_every_pane).unwrap();

        let before = default_tree();
        let every = std::iter::once(Pane::Viewer).chain(Pane::SIDE);
        let parents = |t: &Tree<Pane>| {
            every
                .clone()
                .map(|p| {
                    (
                        count(t, p),
                        t.tiles.find_pane(&p).and_then(|id| t.tiles.parent_of(id)),
                    )
                })
                .collect::<Vec<_>>()
        };
        let want = parents(&before);
        assert!(want.iter().all(|(n, p)| *n == 1 && p.is_some()), "{want:?}");
        let after = with_every_pane(before);
        assert_eq!(
            parents(&after),
            want,
            "(ii): a tree with every pane changed"
        );

        let mut tiles = Tiles::default();
        let viewer = tiles.insert_pane(Pane::Viewer);
        let panes = [Pane::Info, Pane::Doctor, Pane::Files].map(|p| tiles.insert_pane(p));
        let info = tiles.insert_tab_tile(panes.to_vec());
        let root = tiles.insert_horizontal_tile(vec![viewer, info]);
        let tree = with_every_pane(Tree::new(egui::Id::unique("no lower"), root, tiles));
        for pane in [Pane::Inspector, Pane::Curves, Pane::Sphere, Pane::Stitch] {
            assert_eq!(
                (count(&tree, pane), place(&tree, pane).map(|(p, _)| p)),
                (1, Some(info)),
                "(iii): {pane:?} isn't in Info's tabs once"
            );
        }

        joins_the_first_of_its_row(with_every_pane).unwrap();

        // Controls.
        let why = must_fail(
            "a538778's rule on the six-pane tree",
            joins_curves(old_with_every_pane),
        );
        assert!(why.starts_with("1 Stitch panes"), "{why}");
        must_fail(
            "a538778's rule on a tree split by hand",
            joins_the_first_of_its_row(old_with_every_pane),
        );
    }

    /// The first M5.5's rule, kept for the control: the viewer's tile
    /// always replaced by a column of the viewer and the timeline.
    fn old_with_timeline(tree: &mut Tree<Pane>) {
        let viewer = tree.tiles.find_pane(&Pane::Viewer).unwrap();
        let parent = tree.tiles.parent_of(viewer).unwrap();
        let timeline = tree.tiles.insert_pane(Pane::Timeline);
        let column = viewer_column(&mut tree.tiles, viewer, timeline);
        if let Some(Tile::Container(Container::Linear(l))) = tree.tiles.get_mut(parent) {
            let share = l.shares[viewer];
            for c in &mut l.children {
                if *c == viewer {
                    *c = column;
                }
            }
            l.shares.set_share(column, share);
        }
    }

    /// The window's simplification, as egui_tiles runs it each frame.
    fn simplified(mut tree: Tree<Pane>) -> Tree<Pane> {
        tree.simplify(&egui_tiles::SimplificationOptions {
            all_panes_must_have_tabs: false,
            ..Default::default()
        });
        tree
    }

    /// The shares of `a` and `b` in the linear container that holds both.
    fn shares(tree: &Tree<Pane>, a: TileId, b: TileId) -> Option<(f32, f32)> {
        let parent = tree.tiles.parent_of(a)?;
        let Some(Tile::Container(Container::Linear(l))) = tree.tiles.get(parent) else {
            return None;
        };
        l.children.contains(&b).then(|| (l.shares[a], l.shares[b]))
    }

    /// A viewer in a column: the timeline joins the column after it, and
    /// once simplified the viewer keeps its share against the pane under
    /// it (3 : 1), which a hidden timeline leaves it.
    fn keeps_the_viewers_share(with: fn(&mut Tree<Pane>)) -> Result<(), String> {
        let mut tiles = Tiles::default();
        let viewer = tiles.insert_pane(Pane::Viewer);
        let lower = [Pane::Curves, Pane::Sphere].map(|p| tiles.insert_pane(p));
        let curves = tiles.insert_tab_tile(lower.to_vec());
        let column = tiles.insert_vertical_tile(vec![viewer, curves]);
        if let Some(Tile::Container(Container::Linear(l))) = tiles.get_mut(column) {
            l.shares.set_share(viewer, 3.0);
            l.shares.set_share(curves, 1.0);
        }
        let info = tiles.insert_pane(Pane::Info);
        let info = tiles.insert_tab_tile(vec![info]);
        let root = tiles.insert_horizontal_tile(vec![column, info]);
        let mut tree = Tree::new(egui::Id::unique("column"), root, tiles);
        with(&mut tree);
        let tree = simplified(tree);
        let timeline = tree.tiles.find_pane(&Pane::Timeline).ok_or("no timeline")?;
        let kept = shares(&tree, viewer, curves);
        let under = shares(&tree, viewer, timeline);
        match (kept, under) {
            (Some((v, c)), Some((v2, t))) if v / c == 3.0 && v2 / t == 2.0 => Ok(()),
            _ => Err(format!(
                "viewer : curves {kept:?}, viewer : timeline {under:?}"
            )),
        }
    }

    /// A saved layout without the timeline gets it under the viewer
    /// (review finding 9): in a row, a column of the viewer over the
    /// timeline (2 : 1) takes the viewer's share; in a column, the
    /// timeline joins it after the viewer, the viewer's share against
    /// the others kept; in tabs, the column takes the viewer's tab, and
    /// its tab is titled as the viewer's, not "Vertical"; in a grid, the
    /// timeline joins Info's tabs. Controls: the first rule in a column
    /// costs the viewer a third of its share; egui_tiles' own title is
    /// "Vertical".
    #[test]
    fn a_saved_layout_gains_the_timeline_under_the_viewer() {
        let side = |tiles: &mut Tiles<Pane>| {
            let panes = [Pane::Info, Pane::Doctor].map(|p| tiles.insert_pane(p));
            tiles.insert_tab_tile(panes.to_vec())
        };

        // A row.
        let mut tiles = Tiles::default();
        let viewer = tiles.insert_pane(Pane::Viewer);
        let info = side(&mut tiles);
        let root = tiles.insert_horizontal_tile(vec![viewer, info]);
        if let Some(Tile::Container(Container::Linear(l))) = tiles.get_mut(root) {
            l.shares.set_share(viewer, 3.0);
            l.shares.set_share(info, 1.0);
        }
        let tree = simplified(with_every_pane(Tree::new(
            egui::Id::unique("row"),
            root,
            tiles,
        )));
        let timeline = tree.tiles.find_pane(&Pane::Timeline).unwrap();
        let column = tree.tiles.parent_of(viewer).unwrap();
        assert_eq!(shares(&tree, viewer, timeline), Some((2.0, 1.0)), "row");
        assert_eq!(shares(&tree, column, info), Some((3.0, 1.0)), "row");

        // A column.
        keeps_the_viewers_share(|t| assert!(with_timeline(t))).unwrap();

        // Tabs.
        let mut tiles = Tiles::default();
        let viewer = tiles.insert_pane(Pane::Viewer);
        let info = tiles.insert_pane(Pane::Info);
        let tabs = tiles.insert_tab_tile(vec![viewer, info]);
        let curves = tiles.insert_pane(Pane::Curves);
        let root = tiles.insert_horizontal_tile(vec![tabs, curves]);
        let tree = simplified(with_every_pane(Tree::new(
            egui::Id::unique("tabs"),
            root,
            tiles,
        )));
        let column = tree.tiles.parent_of(viewer).unwrap();
        let Some(Tile::Container(Container::Tabs(t))) = tree.tiles.get(tabs) else {
            panic!("the tabs went");
        };
        assert_eq!(
            (t.children.first(), t.active),
            (Some(&column), Some(column))
        );
        assert_eq!(tile_title(&tree.tiles, column), "Viewer");
        assert_eq!(tile_title(&tree.tiles, info), "Info");
        let (tabs_tree, tabs_column) = (tree, column);

        // A grid.
        let mut tiles = Tiles::default();
        let viewer = tiles.insert_pane(Pane::Viewer);
        let info = side(&mut tiles);
        let root = tiles.insert_grid_tile(vec![viewer, info]);
        let tree = with_every_pane(Tree::new(egui::Id::unique("grid"), root, tiles));
        assert_eq!(
            (
                count(&tree, Pane::Timeline),
                place(&tree, Pane::Timeline).map(|(p, _)| p)
            ),
            (1, Some(info)),
            "grid"
        );

        // Controls.
        let why = must_fail(
            "the first rule in a column",
            keeps_the_viewers_share(old_with_timeline),
        );
        assert!(why.contains("viewer : curves Some((2.0, 1.0))"), "{why}");
        let plain =
            egui_tiles::Behavior::tab_title_for_tile(&mut Plain, &tabs_tree.tiles, tabs_column);
        must_fail("egui_tiles' own title", plain.text() == "Viewer");
    }

    /// M5.5's default tree, before the bin: [`default_tree`] with
    /// [`Pane::SIDE`]'s panes alone beside the viewer.
    fn m55_tree() -> Tree<Pane> {
        let mut tiles = Tiles::default();
        let viewer = tiles.insert_pane(Pane::Viewer);
        let timeline = tiles.insert_pane(Pane::Timeline);
        let viewer = viewer_column(&mut tiles, viewer, timeline);
        let (upper, lower) = Pane::SIDE.split_at(Pane::UPPER);
        let mut tabs = |panes: &[Pane]| {
            let panes = panes.iter().map(|p| tiles.insert_pane(*p)).collect();
            tiles.insert_tab_tile(panes)
        };
        let (upper, lower) = (tabs(upper), tabs(lower));
        let side = tiles.insert_vertical_tile(vec![upper, lower]);
        let root = tiles.insert_horizontal_tile(vec![viewer, side]);
        Tree::new(egui::Id::unique("m5.5"), root, tiles)
    }

    /// The bin is in `tree` once, the last tab of the tabs that hold
    /// Curves, titled "Bin".
    fn holds_the_bin_last_in_the_lower_row(tree: &Tree<Pane>) -> Result<(), String> {
        let bin = place(tree, Pane::Bin);
        let curves = place(tree, Pane::Curves);
        let last = bin.and_then(|(p, _)| match tree.tiles.get(p) {
            Some(Tile::Container(Container::Tabs(t))) => Some(t.children.len() - 1),
            _ => None,
        });
        let title = tree
            .tiles
            .find_pane(&Pane::Bin)
            .map(|t| tile_title(&tree.tiles, t));
        match (count(tree, Pane::Bin), bin, curves) {
            (1, Some(b), Some(c)) if b.0 == c.0 && Some(b.1) == last && title == Some("Bin") => {
                Ok(())
            }
            (n, _, _) => Err(format!(
                "{n} bins, at {bin:?}, titled {title:?}; Curves at {curves:?}"
            )),
        }
    }

    /// The bin (M5.6) is the last of the lower row's tabs in the default
    /// tree, and a layout saved before it gains it there: M5.5's default
    /// tree and M2's six-pane one. Every other pane keeps its tabs and
    /// its place. Control: M5.5's tree as read, without
    /// `with_every_pane`, lacks it.
    #[test]
    fn a_saved_layout_gains_the_bin_in_the_lower_row() {
        holds_the_bin_last_in_the_lower_row(&default_tree()).unwrap();
        let before = m55_tree();
        let places = |t: &Tree<Pane>| {
            std::iter::once(Pane::Viewer)
                .chain(Pane::SIDE)
                .map(|p| place(t, p))
                .collect::<Vec<_>>()
        };
        let want = places(&before);
        let after = with_every_pane(m55_tree());
        holds_the_bin_last_in_the_lower_row(&after).unwrap();
        assert_eq!(places(&after), want, "another pane moved");
        holds_the_bin_last_in_the_lower_row(&with_every_pane(six_panes())).unwrap();
        must_fail(
            "M5.5's tree without with_every_pane",
            holds_the_bin_last_in_the_lower_row(&before),
        );
    }

    /// A behaviour with egui_tiles' own tab titles, for the control.
    struct Plain;

    impl egui_tiles::Behavior<Pane> for Plain {
        fn pane_ui(&mut self, _: &mut egui::Ui, _: TileId, _: &mut Pane) -> egui_tiles::UiResponse {
            egui_tiles::UiResponse::None
        }

        fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
            pane.title().into()
        }
    }
}
