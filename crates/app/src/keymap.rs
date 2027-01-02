//! The shortcut map (m5-plan 6.3, D124): every window action as an
//! [`Action`], and the [`Keymap`] from chords to actions that the window's
//! keys, its menus' shortcut texts, the Help menu and the tooltips all
//! read.
//!
//! **Actions.** [`Action::ALL`] lists what Pat can do in the window:
//! what the keys do, what the menus hold, and what is done with the
//! pointer in a pane (a drag, a button, a switch). Each has its words
//! ([`Info::describe`]), its place in the Shortcuts page's sections, the
//! scope its keys work in, its default chords, and what an agent does
//! instead ([`Info::agent`]), from which `docs/agents.md`'s list of the
//! window's actions is generated ([`agents_table`]). An action with no
//! default chord is listed in [`MENU_ONLY`], with where it is reached:
//! a menu's item, which a chord added on the Shortcuts page runs too, or
//! a pane's button or a drag, which no key runs.
//!
//! **Scopes.** A chord works in its action's [`Scope`]: the whole window,
//! the project's view (not the source view), the source view, the
//! timeline while it shows, or the bin under the pointer. The source view
//! is a mode of its own: a chord bound there wins over the same chord
//! bound for the whole window while it shows, so `,` and `.` insert and
//! overwrite in the source view and step a frame elsewhere, as they have
//! since M5.6. Any other two bindings of one chord conflict, whatever
//! their scopes (the timeline's keys against the window's, say, since
//! the timeline shows through most of an edit); the map never holds a
//! conflict, and [`Keymap::add`] refuses one in words.
//!
//! **Matching.** A chord is a key with Ctrl, Shift and Alt each held or
//! not, matched exactly, so Shift+R and R are two chords; a key that
//! needs Shift on some layouts (`+`, a bracket) also matches its chord
//! with Shift held when that chord with Shift is bound to nothing. A key
//! held down repeats only the actions that say so (a step, a zoom, an
//! undo), never a shuttle or a toggle.
//!
//! **Stored.** [`Settings`](crate::Settings) keeps the map as the actions
//! whose chords differ from their defaults, by their names; a stored copy
//! without it loads the defaults, and a name or chord this version
//! doesn't know, or a stored chord that would conflict, is left out
//! rather than dropping every setting.

use std::collections::BTreeMap;
use std::fmt;

use egui::Key;

/// Where an action is listed on the Shortcuts page and in Help.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    Transport,
    Edit,
    View,
    Timeline,
    Bin,
    Source,
    File,
    Camera,
    Panes,
    Window,
}

impl Section {
    pub const ALL: [Section; 10] = [
        Section::Transport,
        Section::Edit,
        Section::View,
        Section::Timeline,
        Section::Bin,
        Section::Source,
        Section::File,
        Section::Camera,
        Section::Panes,
        Section::Window,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::Transport => "Transport",
            Section::Edit => "Edit",
            Section::View => "View",
            Section::Timeline => "Timeline",
            Section::Bin => "Bin",
            Section::Source => "Source view",
            Section::File => "File",
            Section::Camera => "Camera and stitch",
            Section::Panes => "Panes",
            Section::Window => "Window",
        }
    }
}

/// Where an action's chords work (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    /// Everywhere, while no text field has the keys.
    Window,
    /// The project's view: not while the viewer shows a source.
    Project,
    /// While the viewer shows a source (M5.6).
    Source,
    /// While the timeline pane shows.
    Timeline,
    /// With the pointer over the bin; the bin takes these keys itself.
    Bin,
}

impl Scope {
    pub fn label(self) -> &'static str {
        match self {
            Scope::Window => "the window",
            Scope::Project => "the project's view",
            Scope::Source => "the source view",
            Scope::Timeline => "the timeline",
            Scope::Bin => "the bin",
        }
    }

    /// Whether a chord bound in both scopes conflicts: always but where
    /// one is the source view's and the other the window's or the
    /// project's. The source view is a mode of its own, whose keys stand
    /// over the window's while it shows, and the project's view is never
    /// live with it.
    pub fn conflicts_with(self, other: Scope) -> bool {
        !matches!(
            (self, other),
            (Scope::Source, Scope::Window | Scope::Project)
                | (Scope::Window | Scope::Project, Scope::Source)
        )
    }
}

/// Which narrower scopes are live now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Live {
    /// The viewer shows a source.
    pub source: bool,
    /// The timeline pane shows.
    pub timeline: bool,
    /// The pointer is over the bin.
    pub bin: bool,
    /// A widget has the keyboard focus (a slider, a drag value, a
    /// button reached by Tab): Up and Down are its, or egui's to move
    /// the focus with, whatever they are bound to.
    pub focus: bool,
}

impl Live {
    pub fn holds(self, scope: Scope) -> bool {
        match scope {
            Scope::Window => true,
            Scope::Project => !self.source,
            Scope::Source => self.source,
            Scope::Timeline => self.timeline,
            Scope::Bin => self.bin,
        }
    }

    /// Live scopes in which `scope` is: every scope it needs, the rest
    /// off.
    pub fn for_scope(scope: Scope) -> Live {
        Live {
            source: scope == Scope::Source,
            timeline: scope == Scope::Timeline,
            bin: scope == Scope::Bin,
            focus: false,
        }
    }
}

/// A key with Ctrl, Shift and Alt held or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Chord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: Key,
}

impl Chord {
    pub const fn key(key: Key) -> Chord {
        Chord {
            ctrl: false,
            shift: false,
            alt: false,
            key,
        }
    }

    /// The chord of a key pressed with `m` held: Ctrl is Ctrl or the
    /// platform's command key.
    pub fn of(key: Key, m: egui::Modifiers) -> Chord {
        Chord {
            ctrl: m.ctrl || m.command || m.mac_cmd,
            shift: m.shift,
            alt: m.alt,
            key,
        }
    }

    /// The modifiers to press it with, as kittest and egui take them.
    pub fn modifiers(self) -> egui::Modifiers {
        let mut m = egui::Modifiers::NONE;
        if self.ctrl {
            m |= egui::Modifiers::COMMAND;
        }
        if self.shift {
            m |= egui::Modifiers::SHIFT;
        }
        if self.alt {
            m |= egui::Modifiers::ALT;
        }
        m
    }

    /// A chord written as [`Display`](fmt::Display) writes it: `Ctrl+`,
    /// `Shift+` and `Alt+` before a key's name (`Space`, `Right`, `K`,
    /// `F3`, `,`, `\`).
    pub fn parse(text: &str) -> Option<Chord> {
        let mut chord = Chord::key(Key::Space);
        let mut rest = text.trim();
        loop {
            if let Some(r) = rest.strip_prefix("Ctrl+") {
                chord.ctrl = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix("Shift+") {
                chord.shift = true;
                rest = r;
            } else if let Some(r) = rest.strip_prefix("Alt+") {
                chord.alt = true;
                rest = r;
            } else {
                break;
            }
        }
        chord.key = key_of(rest)?;
        Some(chord)
    }

    /// Whether the key is one a layout may need Shift for.
    fn shifted_symbol(self) -> bool {
        matches!(
            self.key,
            Key::Plus
                | Key::Minus
                | Key::Equals
                | Key::Colon
                | Key::Semicolon
                | Key::Comma
                | Key::Period
                | Key::Slash
                | Key::Backslash
                | Key::Pipe
                | Key::Questionmark
                | Key::Exclamationmark
                | Key::OpenBracket
                | Key::CloseBracket
                | Key::OpenCurlyBracket
                | Key::CloseCurlyBracket
                | Key::Backtick
                | Key::Quote
        )
    }
}

/// Keys written by the names people know them by; the rest by egui's.
const NAMES: [(Key, &str); 16] = [
    (Key::ArrowLeft, "Left"),
    (Key::ArrowRight, "Right"),
    (Key::ArrowUp, "Up"),
    (Key::ArrowDown, "Down"),
    (Key::Plus, "+"),
    (Key::Minus, "-"),
    (Key::Equals, "="),
    (Key::Comma, ","),
    (Key::Period, "."),
    (Key::Backslash, "\\"),
    (Key::Slash, "/"),
    (Key::OpenBracket, "["),
    (Key::CloseBracket, "]"),
    (Key::Semicolon, ";"),
    (Key::Quote, "'"),
    (Key::Backtick, "`"),
];

fn key_name(key: Key) -> &'static str {
    NAMES
        .iter()
        .find(|(k, _)| *k == key)
        .map_or_else(|| key.name(), |(_, n)| n)
}

fn key_of(name: &str) -> Option<Key> {
    NAMES
        .iter()
        .find(|(_, n)| *n == name)
        .map(|(k, _)| *k)
        .or_else(|| Key::from_name(name))
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        f.write_str(key_name(self.key))
    }
}

/// How an action is reached besides any chord it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// By its keys (and the buttons and menu items that show them).
    Keys,
    /// A menu's item, the menu's title and the item's words: a chord
    /// added on the Shortcuts page runs it too.
    Menu(&'static str, &'static str),
    /// A pane's button, a drag or a click, which its words say: no key
    /// runs it.
    Pointer,
}

/// What the map and the docs know of an action.
#[derive(Debug, Clone, Copy)]
pub struct Info {
    /// Its name in the stored settings.
    pub name: &'static str,
    pub section: Section,
    pub scope: Scope,
    /// Its default chords, as [`Chord::parse`] reads them.
    pub keys: &'static [&'static str],
    /// A key held down repeats it.
    pub repeats: bool,
    pub reach: Reach,
    /// What it does, as the Shortcuts page, Help and the docs say it.
    pub describe: &'static str,
    /// What an agent does instead, as `docs/agents.md` says it.
    pub agent: &'static str,
}

impl Info {
    /// Whether a chord can run it: every action but those of the pointer.
    pub fn keyable(&self) -> bool {
        self.reach != Reach::Pointer
    }
}

macro_rules! actions {
    ($($(#[$doc:meta])* $variant:ident),* $(,)?) => {
        /// Every window action (see the module docs).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Action {
            $($(#[$doc])* $variant),*
        }

        impl Action {
            /// Every action, in the order the docs list them.
            pub const ALL: &'static [Action] = &[$(Action::$variant),*];
        }
    };
}

actions! {
    PlayPause,
    ShuttleForward,
    ShuttleBack,
    Stop,
    SlowForward,
    SlowBack,
    StepForward,
    StepBack,
    Scrub,
    JumpForward,
    JumpBack,
    GoToStart,
    GoToEnd,
    PrevKey,
    NextKey,
    PrevCut,
    NextCut,
    PrevMarker,
    NextMarker,
    LookAround,
    ZoomIn,
    ZoomOut,
    PresetRect,
    PresetFisheye,
    PresetTinyPlanet,
    Morph,
    ResetView,
    CurveHandles,
    KeyView,
    SetIn,
    SetOut,
    ClearRange,
    AddMarker,
    RulerMarkers,
    Delete,
    ToolSelect,
    ToolRazor,
    ToolRipple,
    ToolRoll,
    ToolSlip,
    ToolSlide,
    AloneDrag,
    RippleDelete,
    StripHandles,
    RazorAtPlayhead,
    TrackSwitches,
    LinkedSelection,
    LinkClips,
    UnlinkClips,
    MoveIntoSync,
    ClipSound,
    AddTrack,
    RemoveTrack,
    FitTimeline,
    ToggleSnapping,
    TimelineView,
    BinAdd,
    BinRemove,
    BinRelink,
    BinSearch,
    BinCheck,
    BinSelect,
    BinUnselect,
    OpenInSource,
    ViewerSwitch,
    SourceMarks,
    InsertFromSource,
    OverwriteFromSource,
    DropOnTimeline,
    TargetTracks,
    OpenRecent,
    ForgetMissing,
    Recover,
    Open,
    Save,
    SaveAs,
    Close,
    ReplaceFile,
    Undo,
    Redo,
    Export,
    InfoFiles,
    DoctorPane,
    StitchIt,
    TreatAsEquirect,
    SwapLenses,
    TableGeometry,
    AdvancedSwitches,
    LensNumbers,
    SeamWidthDistance,
    TreatMistagged,
    SeamTurn,
    SeamDistance,
    MeasureSeam,
    EstimateDistance,
    ApplyProfile,
    SaveProfile,
    UseProfileForCamera,
    OpenWithDefaultProfile,
    ExposureMode,
    ExposureAnalyse,
    Caps,
    Proxies,
    OpenMaster,
    RawLenses,
    SeamView,
    ProfileNoticeUndo,
    ToggleOverlay,
    Settings,
    SphereOverview,
    Preview360,
    ToggleLoop,
    Anisotropic,
    ToggleTimeline,
    Layout,
    Help,
    Quit,
}

const LOOK_AT_TIME: &str = "`look` at the time (with `project`, the render's)";
const LOOK_THERE: &str =
    "`look` at that time; `project` with `part: \"view\"` lists the keys' times";
const LOOK_MARKER: &str = "`look` at that time; `project` with `part: \"sequence\"` lists the \
                           sequence's markers, `part: \"markers\"` a clip's";
const LOOK_CUT: &str =
    "`look` at that time; `project` with `part: \"sequence\"` lists the clips' times";
const LOOK_VIEW: &str =
    "`look` with a `view`; to keep it, `edit` with `add_key`, `set_key` or `set_view_path`";
const ZOOM_LENS: &str = "`look` with a view's `fov` and `projection` (the default view for a \
    reset); to keep it, `edit` with a key on the `fov` or `projection` track";
const CURVES: &str = "`edit` with `set_key` and its `ease`";
const KEY_VIEW: &str = "`edit` with `add_key` at the time, or `set_key` of the key there";
const MARKS: &str = "`edit` with `set_trim` for one clip, `set_range` in a sequence (the \
    saved In and Out, which `render` takes without a `range`); none in the source view, whose \
    In and Out are the window's and not saved";
const CLEAR_RANGE: &str = "`edit` with `set_range` and `range: {}`";
const MARKER: &str = "`edit` with `add_sequence_marker` in a sequence, else (and for the \
    strip's clip) `add_marker` on the clip";
const RULER_MARKERS: &str = "`edit` with `set_marker` (`at` to move, `name` to rename) or \
    `remove_marker`; `project` with `part: \"sequence\"` lists the sequence's markers";
const DELETE: &str = "`edit` with `lift` of the clips selected, else `remove_marker` of the \
    sequence marker selected, else `remove_key` of the keys selected";
const TOOLS: &str = "`edit` with the operation of the same name (`move_clips`, `trim` with or \
    without `ripple`, `razor`, `roll`, `slip`, `slide`, `lift`, `ripple_delete`), `linked` \
    false for Alt or with linked selection off: the window plans each gesture with the same core \
    operation";
const RAZOR_HEAD: &str = "`edit` with `razor` at the playhead's time, its `tracks` left out \
    (every track; a locked one is left alone)";
const TRACKS: &str = "`edit` with `set_track`";
const LINKS: &str = "`edit` with `set_link` (`link` left out to unlink); a link pairs a video \
    clip and an audio clip of one media";
const SYNC: &str = "`edit` with `move_clips` of the clip alone (`linked` false) by its \
    offset's opposite: its `at` less its `source`'s `start`, against its linked clip's \
    (`project` with `part: \"sequence\"` gives both)";
const CLIP_SOUND: &str = "`edit` with `set_clip` and `audio: {\"enabled\": false}` (or \
    `true`); `project` with `part: \"sequence\"` shows a clip whose own sound is off";
const ADD_TRACKS: &str = "`edit` with `add_track` or `remove_track` (an empty track only)";
const NONE_PROJECT: &str = "None: they change no project";
const BIN_ADD: &str = "`edit` with `add_media` (its `path`) and `remove_media`; a media a clip \
    uses isn't removed (`in_use`), as the bin refuses it";
const BIN_LOOK: &str = "None: they change no project; `probe` for the Info pane's words, `look` \
    at the media's file for its frames";
const PUT: &str = "`edit` with `insert` or `overwrite`: the `media`, the source's In to Out as \
    `source`, the playhead or the drop point as `at`, the targeted video track as `track`, and \
    the targeted audio track as `audio` when the media has sound; the window plans each with \
    the same core operation, the new clip's view a new project's as `insert`'s is without \
    `view`";
const TARGETS: &str = "None: an agent names the tracks in each `insert` or `overwrite`";
const RECENT: &str = "None: they change no project; an agent names the file";
const RELINK: &str = "`edit` with `set_media_path` (its `media` and `path`): the server probes \
    the file and checks it holds the media's video, as the window does";
const RECOVER: &str = "None: an agent's every `edit` and `undo` saves, so it leaves no unsaved \
    work to recover";
const FILES: &str = "`project` (`create` for a new one); every `edit` and `undo` saves";
const REPLACE: &str =
    "None: an agent's new file never replaces one (`output_exists`); it gives another name";
const UNDO: &str = "`undo` (with `redo`), on an agent's steps";
const EXPORT: &str = "`render`, then `job`";
const PROBE: &str = "`probe`";
const DOCTOR: &str = "`doctor`";
const CAMERA: &str = "`edit` with `set_source`: `{\"kind\": \"camera\"}` for Stitch it, \
    `{\"kind\": \"equirect\"}` for Treat as equirect, and the `dual_fisheye` source sent whole \
    with its `geometry` changed for Swap lenses (the other `binding`, and a stored exposure \
    match turned with it, since `gains` are kept by lens of the calibration: `fixed`'s two \
    `rgb` exchanged, every number of `auto`'s `log_ratio` negated), the table's geometry and \
    each of Advanced's switches (that one convention changed; for Swap lenses and Advanced's \
    switches the window also sets the geometry's `status` to `user` and an `evidence` that \
    names the change, \"… in the Stitch pane, over the geometry stored before (…)\"); \
    `set_stitch` with the whole `tune` for a lens's numbers, the seam width (twice \
    `feather_deg`) and the distance (`q_per_m`, 1 over the metres)";
const MISTAGGED: &str = "`project` with `create`, which takes such a file as an equirect with a \
    `not_equirect` warning";
const SEAM_TURN: &str =
    "`edit` with `set_stitch` and the whole `tune`, lens B's `ypr_deg` (`lenses[1]`) changed";
const SEAM_DIST: &str = "`set_stitch` with the whole `tune`, its `q_per_m` changed";
const MEASURE: &str = "`look` with `mode: \"seam\"`: its `seams` give the numbers and the hint";
const ESTIMATE: &str = "No one tool: `look` with `mode: \"seam\"`, then `set_stitch` with the \
    whole `tune` and `q_per_m` stepped, looking again while a0 (\"scale or distance\", whose \
    hint's `field` is `q_per_m`, with no `change`) falls; or the window";
const APPLY_PROFILE: &str =
    "`edit` with `apply_profile` and the stitch profile's path beneath a read root";
const SAVE_PROFILE: &str = "None: they write the camera's stitch folder, not a project";
const DEFAULT_PROFILE: &str =
    "None: `project` with `create` applies no profile; `edit` with `apply_profile` after it";
const EXPOSURE: &str =
    "`edit` with `set_stitch` and `gains` (Off, a whole Fixed, or a whole Auto track)";
const ANALYSE: &str = "`edit` with `set_stitch`'s `gains` `{\"mode\": \"auto\"}` alone in a \
    server, which starts a `job`; `job` waits for it or cancels it (Cancel); `spherecut call` \
    refuses the form; `project` with `create` keeps the gains `off`";
const CAPS: &str =
    "`edit` with `set_caps`, its `caps` whole, with the project closed in the window";
const PROXIES: &str = "None: they choose the file the viewer plays and change no project; \
    agents' tools read the master";
const MASTER: &str = "`probe` the LRV: its `companion` is the master, when it is beneath the \
    roots, and `verified` or not; then `look` at the master, or `project` with `create` of it";
const RAW: &str = "`look` at the media's file with `mode: \"raw\"`";
const SEAM_VIEW: &str =
    "`look` with `mode: \"seam\"`, whose A-B tiles are the difference; no tool shows the weights";
const PROFILE_UNDO: &str =
    "None: the step is the user's (`not_top`); `edit` with `set_stitch` changes the tune";
const NONE_FILE: &str = "None: they change no project and no file";

impl Action {
    /// What the map and the docs know of it.
    pub fn info(self) -> Info {
        use Reach::{Keys, Menu, Pointer};
        use Scope::{Bin, Project, Source, Timeline, Window};
        use Section as S;
        let info = |name, section, scope, keys, repeats, reach, describe, agent| Info {
            name,
            section,
            scope,
            keys,
            repeats,
            reach,
            describe,
            agent,
        };
        match self {
            Action::PlayPause => info(
                "play_pause",
                S::Transport,
                Window,
                &["Space"],
                false,
                Keys,
                "Play or pause",
                LOOK_AT_TIME,
            ),
            Action::ShuttleForward => info(
                "shuttle_forward",
                S::Transport,
                Window,
                &["L"],
                false,
                Keys,
                "Play forward, twice as fast at each press up to 8x; with the stop key held, a \
                 frame on, or ¼x while both are held",
                LOOK_AT_TIME,
            ),
            Action::ShuttleBack => info(
                "shuttle_back",
                S::Transport,
                Window,
                &["J"],
                false,
                Keys,
                "Play backward, twice as fast at each press up to 8x; with the stop key held, \
                 a frame back, or ¼x backward while both are held",
                LOOK_AT_TIME,
            ),
            Action::Stop => info(
                "stop",
                S::Transport,
                Window,
                &["K"],
                false,
                Keys,
                "Stop, the rate back to 1x",
                LOOK_AT_TIME,
            ),
            Action::SlowForward => info(
                "slow_forward",
                S::Transport,
                Window,
                &["Shift+L"],
                false,
                Keys,
                "Play forward at ½x",
                LOOK_AT_TIME,
            ),
            Action::SlowBack => info(
                "slow_back",
                S::Transport,
                Window,
                &["Shift+J"],
                false,
                Keys,
                "Play backward at ½x",
                LOOK_AT_TIME,
            ),
            Action::StepForward => info(
                "step_forward",
                S::Transport,
                Window,
                &["Right", "."],
                true,
                Keys,
                "A frame on",
                LOOK_AT_TIME,
            ),
            Action::StepBack => info(
                "step_back",
                S::Transport,
                Window,
                &["Left", ","],
                true,
                Keys,
                "A frame back",
                LOOK_AT_TIME,
            ),
            Action::Scrub => info(
                "scrub",
                S::Transport,
                Window,
                &[],
                false,
                Pointer,
                "Scrub: a drag of the scrub bar, the strip, the timeline's ruler or the source \
                 bar, heard as it moves",
                LOOK_AT_TIME,
            ),
            Action::JumpForward => info(
                "jump_forward",
                S::Transport,
                Window,
                &["Shift+Right"],
                true,
                Keys,
                "A second on",
                LOOK_THERE,
            ),
            Action::JumpBack => info(
                "jump_back",
                S::Transport,
                Window,
                &["Shift+Left"],
                true,
                Keys,
                "A second back",
                LOOK_THERE,
            ),
            Action::GoToStart => info(
                "go_to_start",
                S::Transport,
                Window,
                &["Home"],
                false,
                Keys,
                "The first frame",
                LOOK_THERE,
            ),
            Action::GoToEnd => info(
                "go_to_end",
                S::Transport,
                Window,
                &["End"],
                false,
                Keys,
                "The last frame",
                LOOK_THERE,
            ),
            Action::PrevKey => info(
                "previous_key",
                S::Transport,
                Project,
                &["Alt+["],
                true,
                Keys,
                "The key before",
                LOOK_THERE,
            ),
            Action::NextKey => info(
                "next_key",
                S::Transport,
                Project,
                &["Alt+]"],
                true,
                Keys,
                "The key after",
                LOOK_THERE,
            ),
            Action::PrevCut => info(
                "previous_cut",
                S::Transport,
                Window,
                &["Up"],
                true,
                Keys,
                "The cut before: a clip's edge on any track, the clip's In for one clip, the \
                 source's In or start in the source view",
                LOOK_CUT,
            ),
            Action::NextCut => info(
                "next_cut",
                S::Transport,
                Window,
                &["Down"],
                true,
                Keys,
                "The cut after: a clip's edge on any track, the clip's Out for one clip, the \
                 source's Out or end in the source view",
                LOOK_CUT,
            ),
            Action::PrevMarker => info(
                "previous_marker",
                S::Transport,
                Window,
                &["Ctrl+Shift+M"],
                true,
                Keys,
                "The marker before: the sequence's in a sequence, else the clip's, and the \
                 strip's clip's with the pointer over the strip or its last click there",
                LOOK_MARKER,
            ),
            Action::NextMarker => info(
                "next_marker",
                S::Transport,
                Window,
                &["Shift+M"],
                true,
                Keys,
                "The marker after: the sequence's in a sequence, else the clip's, and the \
                 strip's clip's with the pointer over the strip or its last click there",
                LOOK_MARKER,
            ),
            Action::LookAround => info(
                "look_around",
                S::View,
                Window,
                &[],
                false,
                Pointer,
                "A drag of the viewer: look around (level; with Ctrl, free)",
                LOOK_VIEW,
            ),
            Action::ZoomIn => info(
                "zoom_in",
                S::View,
                Window,
                &["+", "="],
                true,
                Keys,
                "Zoom in (or scroll over the viewer); over the timeline, its zoom",
                ZOOM_LENS,
            ),
            Action::ZoomOut => info(
                "zoom_out",
                S::View,
                Window,
                &["-"],
                true,
                Keys,
                "Zoom out; over the timeline, its zoom",
                ZOOM_LENS,
            ),
            Action::PresetRect => info(
                "lens_rect",
                S::View,
                Window,
                &["1"],
                false,
                Keys,
                "The Rect lens (or the transport's lens button)",
                ZOOM_LENS,
            ),
            Action::PresetFisheye => info(
                "lens_fisheye",
                S::View,
                Window,
                &["2"],
                false,
                Keys,
                "The Fisheye lens",
                ZOOM_LENS,
            ),
            Action::PresetTinyPlanet => info(
                "lens_tiny_planet",
                S::View,
                Window,
                &["3"],
                false,
                Keys,
                "The Tiny planet lens",
                ZOOM_LENS,
            ),
            Action::Morph => info(
                "morph",
                S::View,
                Window,
                &[],
                false,
                Pointer,
                "View ▸ Morph and Morph to",
                ZOOM_LENS,
            ),
            Action::ResetView => info(
                "reset_view",
                S::View,
                Window,
                &["Shift+R"],
                false,
                Keys,
                "Look forward, level (R alone was it before M5.5)",
                ZOOM_LENS,
            ),
            Action::CurveHandles => info(
                "curve_handles",
                S::View,
                Window,
                &[],
                false,
                Pointer,
                "The curve editor's handles",
                CURVES,
            ),
            Action::KeyView => info(
                "key_view",
                S::Edit,
                Project,
                &["Alt+K"],
                false,
                Keys,
                "Key the view at the frame",
                KEY_VIEW,
            ),
            Action::SetIn => info(
                "set_in",
                S::Edit,
                Window,
                &["I"],
                false,
                Keys,
                "In at the frame: the clip's for one clip, else the sequence's (saved, what \
                 the loop and Export take) or the source's",
                MARKS,
            ),
            Action::SetOut => info(
                "set_out",
                S::Edit,
                Window,
                &["O"],
                false,
                Keys,
                "Out at the frame's end",
                MARKS,
            ),
            Action::ClearRange => info(
                "clear_in_out",
                S::Edit,
                Window,
                &["Alt+X"],
                false,
                Keys,
                "Clear In and Out: the sequence's saved pair, or the source's",
                CLEAR_RANGE,
            ),
            Action::AddMarker => info(
                "add_marker",
                S::Edit,
                Project,
                &["M"],
                false,
                Keys,
                "A marker at the frame: the sequence's in a sequence, else the clip's, and the \
                 strip's clip's with the pointer over the strip or its last click there",
                MARKER,
            ),
            Action::RulerMarkers => info(
                "ruler_markers",
                S::Timeline,
                Window,
                &[],
                false,
                Pointer,
                "A sequence marker on the timeline's ruler: click selects it (Delete removes \
                 it), a drag moves it (snapping), a double click renames it",
                RULER_MARKERS,
            ),
            Action::Delete => info(
                "delete",
                S::Edit,
                Window,
                &["Delete", "Backspace"],
                false,
                Keys,
                "Delete: lift the timeline's clips selected, else the sequence marker \
                 selected, else the keys selected",
                DELETE,
            ),
            Action::ToolSelect => info(
                "tool_select",
                S::Timeline,
                Timeline,
                &["V"],
                false,
                Keys,
                "The select tool: a drag moves clips or trims an edge",
                TOOLS,
            ),
            Action::ToolRazor => info(
                "tool_razor",
                S::Timeline,
                Timeline,
                &["B"],
                false,
                Keys,
                "The razor tool: a click cuts there",
                TOOLS,
            ),
            Action::ToolRipple => info(
                "tool_ripple",
                S::Timeline,
                Timeline,
                &["R"],
                false,
                Keys,
                "The ripple tool: a drag trims an edge and moves what follows",
                TOOLS,
            ),
            Action::ToolRoll => info(
                "tool_roll",
                S::Timeline,
                Timeline,
                &["N"],
                false,
                Keys,
                "The roll tool: a drag moves a cut",
                TOOLS,
            ),
            Action::ToolSlip => info(
                "tool_slip",
                S::Timeline,
                Timeline,
                &["Y"],
                false,
                Keys,
                "The slip tool: a drag moves the source under a clip",
                TOOLS,
            ),
            Action::ToolSlide => info(
                "tool_slide",
                S::Timeline,
                Timeline,
                &["U"],
                false,
                Keys,
                "The slide tool: a drag moves a clip between its neighbours",
                TOOLS,
            ),
            Action::AloneDrag => info(
                "alone_drag",
                S::Timeline,
                Timeline,
                &[],
                false,
                Pointer,
                "Alt with a tool's drag: the clip alone, not its linked partner, or with it \
                 while linked selection is off",
                TOOLS,
            ),
            Action::RippleDelete => info(
                "ripple_delete",
                S::Timeline,
                Window,
                &["Shift+Delete", "Shift+Backspace"],
                false,
                Keys,
                "Ripple delete the clips selected",
                TOOLS,
            ),
            Action::StripHandles => info(
                "strip_handles",
                S::Timeline,
                Window,
                &[],
                false,
                Pointer,
                "In a sequence, the strip's In and Out handles: a trim of the focused clip's \
                 head or tail, linked, not rippling",
                TOOLS,
            ),
            Action::RazorAtPlayhead => info(
                "razor_at_playhead",
                S::Timeline,
                Project,
                &["Ctrl+K"],
                false,
                Keys,
                "Cut every track at the playhead",
                RAZOR_HEAD,
            ),
            Action::TrackSwitches => info(
                "track_switches",
                S::Timeline,
                Window,
                &[],
                false,
                Pointer,
                "A track's switches: its name double-clicked (rename), M (mute), L (lock)",
                TRACKS,
            ),
            Action::LinkedSelection => info(
                "linked_selection",
                S::Timeline,
                Timeline,
                &["Ctrl+Shift+L"],
                false,
                Keys,
                "Linked selection on or off: with it off, a tool's drag and Delete take the \
                 clip alone, not its linked partner (Alt turns it the other way for a drag)",
                TOOLS,
            ),
            Action::LinkClips => info(
                "link_clips",
                S::Timeline,
                Timeline,
                &["Alt+L"],
                false,
                Keys,
                "Link the two clips selected, a video clip and an audio clip of one media",
                LINKS,
            ),
            Action::UnlinkClips => info(
                "unlink_clips",
                S::Timeline,
                Timeline,
                &["Alt+U"],
                false,
                Keys,
                "Unlink the clips selected from their linked partners",
                LINKS,
            ),
            Action::MoveIntoSync => info(
                "move_into_sync",
                S::Timeline,
                Timeline,
                &["Alt+S"],
                false,
                Keys,
                "Move the clips selected into sync with their linked partners, the offset \
                 each shows (\"+3f\") taken back",
                SYNC,
            ),
            Action::ClipSound => info(
                "clip_sound",
                S::Timeline,
                Timeline,
                &[],
                false,
                Menu("Edit", "Clip's own sound"),
                "The selected video clips' own sound off, or on where all of it is off (Edit ▸ \
                 Clip's own sound); an insert or overwrite with its sound on an audio track \
                 turns it off, and a link or unlink leaves it",
                CLIP_SOUND,
            ),
            Action::AddTrack => info(
                "add_track",
                S::Timeline,
                Window,
                &[],
                false,
                Pointer,
                "The timeline's +V and +A: a video track on top, or an audio track at the \
                 bottom",
                ADD_TRACKS,
            ),
            Action::RemoveTrack => info(
                "remove_track",
                S::Timeline,
                Window,
                &[],
                false,
                Pointer,
                "A track's ×: the track removed, when it holds no clip",
                ADD_TRACKS,
            ),
            Action::FitTimeline => info(
                "fit_timeline",
                S::Timeline,
                Window,
                &["\\"],
                false,
                Keys,
                "The whole sequence in the timeline",
                NONE_PROJECT,
            ),
            Action::ToggleSnapping => info(
                "snapping",
                S::Timeline,
                Timeline,
                &["S"],
                false,
                Keys,
                "Snapping on or off",
                NONE_PROJECT,
            ),
            Action::TimelineView => info(
                "timeline_view",
                S::Timeline,
                Window,
                &[],
                false,
                Pointer,
                "The timeline's zoom (Ctrl and the wheel), pan (the wheel, Shift and the wheel), \
                 the clips selected and the tracks' scroll (the wheel over their names)",
                NONE_PROJECT,
            ),
            Action::BinAdd => info(
                "bin_add",
                S::Bin,
                Window,
                &[],
                false,
                Pointer,
                "Add to the bin: the Files pane's Add button, a drag of a Files row onto the \
                 bin, files dropped on the window",
                BIN_ADD,
            ),
            Action::BinRemove => info(
                "bin_remove",
                S::Bin,
                Window,
                &[],
                false,
                Pointer,
                "The bin's Remove from bin",
                BIN_ADD,
            ),
            Action::BinRelink => info(
                "bin_relink",
                S::Bin,
                Window,
                &[],
                false,
                Pointer,
                "The bin's Relink…, and the missing video's notice's: an offline media pointed at \
                 its file where it is now, then the others found beside it",
                RELINK,
            ),
            Action::BinSearch => info(
                "bin_search",
                S::Bin,
                Window,
                &[],
                false,
                Pointer,
                "The bin's search",
                BIN_LOOK,
            ),
            Action::BinCheck => info(
                "bin_check",
                S::Bin,
                Window,
                &[],
                false,
                Pointer,
                "The bin's Check files",
                BIN_LOOK,
            ),
            Action::BinSelect => info(
                "bin_select",
                S::Bin,
                Window,
                &[],
                false,
                Pointer,
                "A bin row clicked: the media the Info pane shows",
                BIN_LOOK,
            ),
            Action::BinUnselect => info(
                "bin_unselect",
                S::Bin,
                Bin,
                &["Escape"],
                false,
                Keys,
                "Unselect the bin's row (with the pointer over the bin, or its Unselect)",
                BIN_LOOK,
            ),
            Action::OpenInSource => info(
                "open_in_source",
                S::Bin,
                Window,
                &[],
                false,
                Pointer,
                "A bin row double-clicked: the media in the source view",
                BIN_LOOK,
            ),
            Action::ViewerSwitch => info(
                "viewer_switch",
                S::Source,
                Window,
                &[],
                false,
                Pointer,
                "The viewer's Timeline and Source switch",
                BIN_LOOK,
            ),
            Action::SourceMarks => info(
                "source_marks",
                S::Source,
                Window,
                &[],
                false,
                Pointer,
                "In the source view, its scrub bar and the transport's keys, I and O: the \
                 source's own playhead, In and Out",
                BIN_LOOK,
            ),
            Action::InsertFromSource => info(
                "insert_from_source",
                S::Source,
                Source,
                &[","],
                false,
                Keys,
                "Insert the source's In to Out at the timeline's playhead, on the targeted \
                 tracks",
                PUT,
            ),
            Action::OverwriteFromSource => info(
                "overwrite_from_source",
                S::Source,
                Source,
                &["."],
                false,
                Keys,
                "Overwrite with the source's In to Out at the timeline's playhead",
                PUT,
            ),
            Action::DropOnTimeline => info(
                "drop_on_timeline",
                S::Source,
                Window,
                &[],
                false,
                Pointer,
                "A bin row or the source bar's Drag to timeline handle dropped on the tracks: \
                 an overwrite, with Ctrl an insert",
                PUT,
            ),
            Action::TargetTracks => info(
                "target_tracks",
                S::Source,
                Window,
                &[],
                false,
                Pointer,
                "The timeline's T switches: the tracks `,`, `.` and a drop put clips on",
                TARGETS,
            ),
            Action::OpenRecent => info(
                "open_recent",
                S::File,
                Window,
                &[],
                false,
                Pointer,
                "File ▸ Open Recent",
                RECENT,
            ),
            Action::ForgetMissing => info(
                "forget_missing",
                S::File,
                Window,
                &[],
                false,
                Pointer,
                "File ▸ Open Recent ▸ Forget missing files",
                RECENT,
            ),
            Action::Recover => info(
                "recover",
                S::File,
                Window,
                &[],
                false,
                Menu("File", crate::recover::RECOVER_ITEM),
                "File ▸ Recover…: untitled projects' unsaved work a crash left, each to \
                 recover or discard",
                RECOVER,
            ),
            Action::Open => info(
                "open",
                S::File,
                Window,
                &["Ctrl+O"],
                false,
                Keys,
                "Open: the Files pane",
                FILES,
            ),
            Action::Save => info(
                "save",
                S::File,
                Window,
                &["Ctrl+S"],
                false,
                Keys,
                "Save",
                FILES,
            ),
            Action::SaveAs => info(
                "save_as",
                S::File,
                Window,
                &["Ctrl+Shift+S"],
                false,
                Keys,
                "Save as",
                FILES,
            ),
            Action::Close => info(
                "close",
                S::File,
                Window,
                &[],
                false,
                Menu("File", "Close"),
                "Close the project (File ▸ Close)",
                FILES,
            ),
            Action::ReplaceFile => info(
                "replace_file",
                S::File,
                Window,
                &[],
                false,
                Pointer,
                "Replace an existing file: Save As's and Export's \"Replace it?\"",
                REPLACE,
            ),
            Action::Undo => info(
                "undo",
                S::Edit,
                Window,
                &["Ctrl+Z"],
                true,
                Keys,
                "Undo",
                UNDO,
            ),
            Action::Redo => info(
                "redo",
                S::Edit,
                Window,
                &["Ctrl+Shift+Z", "Ctrl+Y"],
                true,
                Keys,
                "Redo",
                UNDO,
            ),
            Action::Export => info(
                "export",
                S::File,
                Window,
                &["Ctrl+E"],
                false,
                Keys,
                "Export",
                EXPORT,
            ),
            Action::InfoFiles => info(
                "info_files",
                S::Panes,
                Window,
                &[],
                false,
                Pointer,
                "The Info and Files panes",
                PROBE,
            ),
            Action::DoctorPane => info(
                "doctor_pane",
                S::Panes,
                Window,
                &[],
                false,
                Pointer,
                "The Doctor pane",
                DOCTOR,
            ),
            Action::StitchIt => info(
                "stitch_it",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "\"Stitch it\", the notice's button on a camera's pair (M3.10)",
                CAMERA,
            ),
            Action::TreatAsEquirect => info(
                "treat_as_equirect",
                S::Camera,
                Window,
                &[],
                false,
                Menu("Edit", crate::source::TREAT_AS_EQUIRECT),
                "Edit ▸ Treat as equirect",
                CAMERA,
            ),
            Action::SwapLenses => info(
                "swap_lenses",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's Swap lenses",
                CAMERA,
            ),
            Action::TableGeometry => info(
                "table_geometry",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The table's geometry: the Stitch pane's button, or the notice's \"Use it\"",
                CAMERA,
            ),
            Action::AdvancedSwitches => info(
                "advanced_switches",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's Advanced switches: the canvas map, the stored angles' Euler \
                 axes, order, signs and roll offset, the turn axis, the translation, upright, the \
                 generation and the V6 reading (its binding is Swap lenses)",
                CAMERA,
            ),
            Action::LensNumbers => info(
                "lens_numbers",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's numbers of a lens",
                CAMERA,
            ),
            Action::SeamWidthDistance => info(
                "seam_width_distance",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's seam width and distance",
                CAMERA,
            ),
            Action::TreatMistagged => info(
                "treat_mistagged",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "\"Treat as equirect\" (the Edit menu or the notice's button) on a file of one \
                 picture whose metadata names another projection (M3.19)",
                MISTAGGED,
            ),
            Action::SeamTurn => info(
                "seam_turn",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "Alt and a drag in the viewer near the seam: lens B turned (M3.13)",
                SEAM_TURN,
            ),
            Action::SeamDistance => info(
                "seam_distance",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "Shift, Alt and a vertical drag near the seam: the distance",
                SEAM_DIST,
            ),
            Action::MeasureSeam => info(
                "measure_seam",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's Measure seam",
                MEASURE,
            ),
            Action::EstimateDistance => info(
                "estimate_distance",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's Estimate distance",
                ESTIMATE,
            ),
            Action::ApplyProfile => info(
                "apply_profile",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's Profile line: Apply… (M3.16)",
                APPLY_PROFILE,
            ),
            Action::SaveProfile => info(
                "save_profile",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Profile line's Save profile as…",
                SAVE_PROFILE,
            ),
            Action::UseProfileForCamera => info(
                "use_profile_for_camera",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Profile line's Use for this camera",
                SAVE_PROFILE,
            ),
            Action::OpenWithDefaultProfile => info(
                "open_with_default_profile",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "A camera's file opened as a new project, with its camera's default stitch \
                 profile",
                DEFAULT_PROFILE,
            ),
            Action::ExposureMode => info(
                "exposure_mode",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's Exposure line: Off, Fixed, Match now, Auto (M3.15)",
                EXPOSURE,
            ),
            Action::ExposureAnalyse => info(
                "exposure_analyse",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Exposure line's Analyse, the rerun after a quiet second, and a new camera \
                 project's analysis",
                ANALYSE,
            ),
            Action::Caps => info(
                "caps",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Inspector's Caps section: no cap, a fill or a PNG for the nadir and the \
                 zenith, and its numbers (D76)",
                CAPS,
            ),
            Action::Proxies => info(
                "proxies",
                S::Camera,
                Window,
                &[],
                false,
                Menu("View", "Proxies (LRV)"),
                "View ▸ Proxies (LRV), Settings' \"Play the LRV when present\" and a notice's \
                 \"Play the LRV\" (M3.14)",
                PROXIES,
            ),
            Action::OpenMaster => info(
                "open_master",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "\"Open the master\", on an LRV opened alone (M3.14, D80)",
                MASTER,
            ),
            Action::RawLenses => info(
                "raw_lenses",
                S::Camera,
                Window,
                &[],
                false,
                Menu("View", "Raw lenses"),
                "View ▸ Raw lenses (M3.10)",
                RAW,
            ),
            Action::SeamView => info(
                "seam_view",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "The Stitch pane's seam view: Weights, Seam difference (M3.10)",
                SEAM_VIEW,
            ),
            Action::ProfileNoticeUndo => info(
                "profile_notice_undo",
                S::Camera,
                Window,
                &[],
                false,
                Pointer,
                "Undo on the notice of a camera's default stitch profile (M3.16)",
                PROFILE_UNDO,
            ),
            Action::ToggleOverlay => info(
                "overlay",
                S::Window,
                Window,
                &["F3"],
                false,
                Keys,
                "The overlay",
                NONE_FILE,
            ),
            Action::Settings => info(
                "settings",
                S::Window,
                Window,
                &[],
                false,
                Menu("File", "Settings…"),
                "Settings, with the Shortcuts page (File ▸ Settings…)",
                NONE_FILE,
            ),
            Action::SphereOverview => info(
                "sphere_overview",
                S::Window,
                Window,
                &[],
                false,
                Pointer,
                "The sphere overview (the Sphere pane)",
                NONE_FILE,
            ),
            Action::Preview360 => info(
                "preview_360",
                S::Window,
                Window,
                &[],
                false,
                Menu("View", "Preview the 360 output"),
                "The equirect preview (View ▸ Preview the 360 output)",
                NONE_FILE,
            ),
            Action::ToggleLoop => info(
                "loop",
                S::Window,
                Window,
                &["Ctrl+L"],
                false,
                Keys,
                "Loop In to Out: the clip's or the sequence's, or in the source view the source's",
                NONE_FILE,
            ),
            Action::Anisotropic => info(
                "anisotropic",
                S::Window,
                Window,
                &[],
                false,
                Menu("View", "Anisotropic filtering"),
                "View ▸ Anisotropic filtering",
                NONE_FILE,
            ),
            Action::ToggleTimeline => info(
                "timeline",
                S::Window,
                Window,
                &[],
                false,
                Menu("View", "Timeline"),
                "View ▸ Timeline, for one clip",
                NONE_FILE,
            ),
            Action::Layout => info(
                "layout",
                S::Window,
                Window,
                &[],
                false,
                Pointer,
                "The panes' layout: their tabs and dividers dragged",
                NONE_FILE,
            ),
            Action::Help => info(
                "help",
                S::Window,
                Window,
                &[],
                false,
                Pointer,
                "The Help menu, which lists the keys",
                NONE_FILE,
            ),
            Action::Quit => info(
                "quit",
                S::Window,
                Window,
                &[],
                false,
                Menu("File", "Quit"),
                "Quit (File ▸ Quit)",
                NONE_FILE,
            ),
        }
    }

    /// The action stored under `name`.
    pub fn named(name: &str) -> Option<Action> {
        Action::ALL.iter().copied().find(|a| a.info().name == name)
    }

    /// Its default chords.
    pub fn defaults(self) -> Vec<Chord> {
        self.info()
            .keys
            .iter()
            .filter_map(|k| Chord::parse(k))
            .collect()
    }
}

/// The actions with no default chord, each reached by a menu's item, a
/// pane's button or the pointer, as its words say.
pub const MENU_ONLY: &[Action] = &[
    Action::Scrub,
    Action::LookAround,
    Action::Morph,
    Action::CurveHandles,
    Action::AloneDrag,
    Action::StripHandles,
    Action::TrackSwitches,
    Action::ClipSound,
    Action::AddTrack,
    Action::RemoveTrack,
    Action::RulerMarkers,
    Action::TimelineView,
    Action::BinAdd,
    Action::BinRemove,
    Action::BinRelink,
    Action::BinSearch,
    Action::BinCheck,
    Action::BinSelect,
    Action::OpenInSource,
    Action::ViewerSwitch,
    Action::SourceMarks,
    Action::DropOnTimeline,
    Action::TargetTracks,
    Action::OpenRecent,
    Action::ForgetMissing,
    Action::Recover,
    Action::Close,
    Action::ReplaceFile,
    Action::InfoFiles,
    Action::DoctorPane,
    Action::StitchIt,
    Action::TreatAsEquirect,
    Action::SwapLenses,
    Action::TableGeometry,
    Action::AdvancedSwitches,
    Action::LensNumbers,
    Action::SeamWidthDistance,
    Action::TreatMistagged,
    Action::SeamTurn,
    Action::SeamDistance,
    Action::MeasureSeam,
    Action::EstimateDistance,
    Action::ApplyProfile,
    Action::SaveProfile,
    Action::UseProfileForCamera,
    Action::OpenWithDefaultProfile,
    Action::ExposureMode,
    Action::ExposureAnalyse,
    Action::Caps,
    Action::Proxies,
    Action::OpenMaster,
    Action::RawLenses,
    Action::SeamView,
    Action::ProfileNoticeUndo,
    Action::Settings,
    Action::SphereOverview,
    Action::Preview360,
    Action::Anisotropic,
    Action::ToggleTimeline,
    Action::Layout,
    Action::Help,
    Action::Quit,
];

/// The chords of each keyable action (see the module docs). Every
/// keyable action has an entry, empty when it has no chord.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    chords: BTreeMap<Action, Vec<Chord>>,
}

impl Default for Keymap {
    fn default() -> Self {
        let chords = Action::ALL
            .iter()
            .filter(|a| a.info().keyable())
            .map(|&a| (a, a.defaults()))
            .collect();
        Keymap { chords }
    }
}

impl Keymap {
    /// `action`'s chords, none for an action no chord runs.
    pub fn chords(&self, action: Action) -> &[Chord] {
        self.chords.get(&action).map_or(&[], Vec::as_slice)
    }

    /// `action`'s first chord as a menu writes it, or nothing.
    pub fn text(&self, action: Action) -> String {
        self.chords(action)
            .first()
            .map(ToString::to_string)
            .unwrap_or_default()
    }

    /// Every chord of `action`, as a tooltip writes them: `Right, .`.
    pub fn all_text(&self, action: Action) -> String {
        self.chords(action)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// `words` with `action`'s chords after them in brackets, as a
    /// tooltip says them, or alone when it has none.
    pub fn hint(&self, words: &str, action: Action) -> String {
        match self.all_text(action) {
            t if t.is_empty() => words.to_owned(),
            t => format!("{words} ({t})"),
        }
    }

    /// The action `chord` runs where `live` says which scopes are live:
    /// one bound in a live narrower scope before one bound for the
    /// window.
    pub fn action_for(&self, chord: Chord, live: Live) -> Option<Action> {
        let (mut window, mut narrow) = (None, None);
        for (&a, chords) in &self.chords {
            let scope = a.info().scope;
            if !chords.contains(&chord) || !live.holds(scope) {
                continue;
            }
            if scope == Scope::Window {
                window.get_or_insert(a);
            } else {
                narrow.get_or_insert(a);
            }
        }
        narrow.or(window)
    }

    /// The action already holding `chord` that binding it to `action`
    /// would conflict with, if any.
    pub fn conflict(&self, action: Action, chord: Chord) -> Option<Action> {
        let scope = action.info().scope;
        self.chords
            .iter()
            .filter(|&(&a, chords)| a != action && chords.contains(&chord))
            .map(|(&a, _)| a)
            .find(|a| a.info().scope.conflicts_with(scope))
    }

    /// Bind `chord` to `action` too; refused in words when `action` takes
    /// no chord or the chord would conflict.
    pub fn add(&mut self, action: Action, chord: Chord) -> Result<(), String> {
        let info = action.info();
        if !info.keyable() {
            return Err(format!("{} takes no key", info.describe));
        }
        if let Some(other) = self.conflict(action, chord) {
            let o = other.info();
            return Err(format!(
                "{chord} is already \"{}\" ({}, in {}): remove it there first",
                o.describe,
                o.section.title(),
                o.scope.label()
            ));
        }
        let chords = self.chords.entry(action).or_default();
        if !chords.contains(&chord) {
            chords.push(chord);
        }
        Ok(())
    }

    /// Unbind `chord` from `action`.
    pub fn remove(&mut self, action: Action, chord: Chord) {
        if let Some(chords) = self.chords.get_mut(&action) {
            chords.retain(|&c| c != chord);
        }
    }

    /// Every action back to its default chords.
    pub fn reset(&mut self) {
        *self = Keymap::default();
    }

    /// The actions whose chords differ from their defaults, by name, as
    /// the settings store them.
    fn overrides(&self) -> BTreeMap<&'static str, Vec<String>> {
        self.chords
            .iter()
            .filter(|&(&a, chords)| *chords != a.defaults())
            .map(|(&a, chords)| {
                (
                    a.info().name,
                    chords.iter().map(ToString::to_string).collect(),
                )
            })
            .collect()
    }

    /// The defaults with `stored`'s chords in place of each named
    /// action's: a name or chord this version doesn't know is left out,
    /// and so is a chord that would conflict with one taken before it
    /// (the stored ones first, in the actions' order, then the defaults).
    fn from_overrides(stored: &BTreeMap<String, Vec<String>>) -> Keymap {
        let given: BTreeMap<Action, Vec<Chord>> = stored
            .iter()
            .filter_map(|(name, chords)| {
                let a = Action::named(name).filter(|a| a.info().keyable())?;
                Some((a, chords.iter().filter_map(|c| Chord::parse(c)).collect()))
            })
            .collect();
        let mut map = Keymap {
            chords: Action::ALL
                .iter()
                .filter(|a| a.info().keyable())
                .map(|&a| (a, Vec::new()))
                .collect(),
        };
        for (&a, chords) in &given {
            for &c in chords {
                let _ = map.add(a, c);
            }
        }
        for &a in Action::ALL {
            if a.info().keyable() && !given.contains_key(&a) {
                for c in a.defaults() {
                    let _ = map.add(a, c);
                }
            }
        }
        map
    }

    /// Whether any two bindings conflict: never, for a map made by these
    /// methods.
    pub fn conflicts(&self) -> Vec<(Action, Action, Chord)> {
        let mut out = Vec::new();
        for (&a, chords) in &self.chords {
            for &c in chords {
                if let Some(b) = self.conflict(a, c).filter(|&b| a < b) {
                    out.push((a, b, c));
                }
            }
        }
        out
    }

    /// Take this pass's key presses that run an action where `live`
    /// says: each such press is consumed, and its action returned in
    /// order. A repeat of a held key runs only an action that
    /// [repeats](Info::repeats), and is consumed either way. Actions of
    /// the bin's scope are left to the bin ([`pressed`](Self::pressed)),
    /// and Up and Down to a widget with the [focus](Live::focus).
    pub fn take(&self, input: &mut egui::InputState, live: Live) -> Vec<Action> {
        let live = Live { bin: false, ..live };
        let mut out = Vec::new();
        input.events.retain(|e| {
            let egui::Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            if live.focus && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                return true;
            }
            let chord = Chord::of(*key, *modifiers);
            let found = self.action_for(chord, live).or_else(|| {
                let bare = Chord {
                    shift: false,
                    ..chord
                };
                (chord.shift && chord.shifted_symbol())
                    .then(|| self.action_for(bare, live))
                    .flatten()
            });
            match found {
                Some(a) => {
                    if !*repeat || a.info().repeats {
                        out.push(a);
                    }
                    false
                }
                None => true,
            }
        });
        out
    }

    /// Whether a chord of `action` was pressed this pass: for an action a
    /// pane takes where it is drawn. The press is left for the rest of
    /// the pass, as egui's Escape ends a drag wherever the pointer is.
    pub fn pressed(&self, input: &egui::InputState, action: Action) -> bool {
        let chords = self.chords(action);
        input.events.iter().any(|e| {
            matches!(e, egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if chords.contains(&Chord::of(*key, *modifiers)))
        })
    }

    /// Whether the key of one of `action`'s chords is held down now,
    /// whatever modifiers are held with it: the stop key held through a
    /// shuttle key's press (K with L or J), Shift or not. A chord's
    /// modifiers are the press's; a key held is the key.
    pub fn held(&self, input: &egui::InputState, action: Action) -> bool {
        self.chords(action).iter().any(|c| input.key_down(c.key))
    }

    /// The keys, for the Help menu: each section's keyed actions, a line
    /// each.
    pub fn help(&self) -> String {
        let mut out = String::new();
        for section in Section::ALL {
            let lines: Vec<String> = Action::ALL
                .iter()
                .filter(|a| a.info().section == section)
                .filter(|&&a| !self.chords(a).is_empty())
                .map(|&a| format!("  {}: {}", self.all_text(a), a.info().describe))
                .collect();
            if lines.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(section.title());
            for l in lines {
                out.push('\n');
                out.push_str(&l);
            }
        }
        out
    }
}

impl serde::Serialize for Keymap {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.overrides().serialize(s)
    }
}

impl<'de> serde::Deserialize<'de> for Keymap {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // Whatever the shape, a stored map this version can't read loads
        // the defaults rather than failing every setting.
        let value = serde_json::Value::deserialize(d)?;
        let stored: BTreeMap<String, Vec<String>> = match value {
            serde_json::Value::Object(o) => o
                .into_iter()
                .filter_map(|(k, v)| {
                    let list = v.as_array()?;
                    Some((
                        k,
                        list.iter()
                            .filter_map(|c| c.as_str().map(str::to_owned))
                            .collect(),
                    ))
                })
                .collect(),
            _ => BTreeMap::new(),
        };
        Ok(Keymap::from_overrides(&stored))
    }
}

/// The marker lines around `docs/agents.md`'s generated list.
pub const TABLE_START: &str = "<!-- generated from spherecut_app::keymap::Action -->";
pub const TABLE_END: &str = "<!-- end of the generated list -->";

/// `docs/agents.md`'s list of the window's actions and what an agent
/// does instead: one row for each run of actions of one section with the
/// same words for agents, each action with its default chords.
pub fn agents_table() -> String {
    let map = Keymap::default();
    let cell = |a: Action| {
        let info = a.info();
        let chords: Vec<String> = map.chords(a).iter().map(|c| format!("`{c}`")).collect();
        let describe = info.describe.replace('|', "\\|");
        if chords.is_empty() {
            describe
        } else {
            format!("{describe} ({})", chords.join(", "))
        }
    };
    let mut rows: Vec<(Section, &str, Vec<String>)> = Vec::new();
    for &a in Action::ALL {
        let info = a.info();
        match rows.last_mut() {
            Some((section, agent, cells)) if *section == info.section && *agent == info.agent => {
                cells.push(cell(a));
            }
            _ => rows.push((info.section, info.agent, vec![cell(a)])),
        }
    }
    let mut out = String::from("| In the window | An agent |\n|---|---|\n");
    for (_, agent, cells) in rows {
        out.push_str(&format!("| {} | {agent} |\n", cells.join("; ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use spherecut_testkit::control::must_fail;

    use super::*;

    fn chord(text: &str) -> Chord {
        Chord::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    /// Every action has a default chord or is listed as menu-only (never
    /// both), is described and has an agent's words, and is reachable: a
    /// chord of it runs it where its scope is live, and a menu-only one
    /// names where it is, a menu's item or a pane's words. Names are
    /// unique and every default chord parses and prints back.
    #[test]
    fn every_action_has_a_default_or_is_menu_only_and_is_described_and_reachable() {
        let map = Keymap::default();
        let mut names = BTreeSet::new();
        for &a in Action::ALL {
            let info = a.info();
            assert!(
                names.insert(info.name),
                "{a:?}: the name {} twice",
                info.name
            );
            assert_eq!(Action::named(info.name), Some(a));
            assert!(
                info.describe
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_lowercase()),
                "{a:?} isn't described"
            );
            assert!(!info.agent.is_empty(), "{a:?} has no agent's words");
            let menu_only = MENU_ONLY.contains(&a);
            assert_eq!(
                info.keys.is_empty(),
                menu_only,
                "{a:?}: a default chord, or listed as menu-only, not both or neither"
            );
            for k in info.keys {
                let c = chord(k);
                assert_eq!(c.to_string(), *k, "{a:?}'s chord prints back");
                assert_eq!(
                    map.action_for(c, Live::for_scope(info.scope)),
                    Some(a),
                    "{a:?}'s {k} runs it in {}",
                    info.scope.label()
                );
            }
            match info.reach {
                Reach::Keys => assert!(!info.keys.is_empty(), "{a:?}: keys only, but none"),
                Reach::Menu(menu, item) => {
                    assert!(!menu.is_empty() && !item.is_empty());
                    assert!(menu_only, "{a:?}");
                }
                Reach::Pointer => assert!(menu_only, "{a:?}: a pointer's action with a key"),
            }
        }
        assert!(map.conflicts().is_empty(), "{:?}", map.conflicts());
        // Control: an action with neither is caught by the same rule.
        let lonely = |a: Action, menu_only: &[Action]| {
            if a.info().keys.is_empty() != menu_only.contains(&a) {
                Err(format!("{a:?} has neither"))
            } else {
                Ok(())
            }
        };
        let without: Vec<Action> = MENU_ONLY
            .iter()
            .copied()
            .filter(|&a| a != Action::Close)
            .collect();
        let why = must_fail(
            "Close left out of the menu-only list",
            lonely(Action::Close, &without),
        );
        println!("control: {why}");
    }

    /// The standard NLE defaults (m5-plan 6.3) and today's keys where
    /// they don't clash; `,` and `.` insert in the source view and step
    /// elsewhere; the tools' keys only while the timeline shows.
    #[test]
    fn the_defaults_are_an_editors_and_scoped() {
        let map = Keymap::default();
        let window = Live::default();
        let at = |c: &str, live: Live| map.action_for(chord(c), live);
        for (c, a) in [
            ("J", Action::ShuttleBack),
            ("K", Action::Stop),
            ("L", Action::ShuttleForward),
            ("Shift+L", Action::SlowForward),
            ("Shift+J", Action::SlowBack),
            ("I", Action::SetIn),
            ("O", Action::SetOut),
            ("Ctrl+K", Action::RazorAtPlayhead),
            ("Up", Action::PrevCut),
            ("Down", Action::NextCut),
            ("M", Action::AddMarker),
            ("Shift+R", Action::ResetView),
            ("Space", Action::PlayPause),
            (",", Action::StepBack),
            (".", Action::StepForward),
        ] {
            assert_eq!(at(c, window), Some(a), "{c}");
        }
        let source = Live {
            source: true,
            ..Live::default()
        };
        assert_eq!(at(",", source), Some(Action::InsertFromSource));
        assert_eq!(at(".", source), Some(Action::OverwriteFromSource));
        assert_eq!(at("M", source), None, "markers are the project's");
        let timeline = Live {
            timeline: true,
            ..Live::default()
        };
        for (c, a) in [
            ("V", Action::ToolSelect),
            ("B", Action::ToolRazor),
            ("N", Action::ToolRoll),
            ("Y", Action::ToolSlip),
            ("U", Action::ToolSlide),
            ("R", Action::ToolRipple),
            ("S", Action::ToggleSnapping),
        ] {
            assert_eq!(at(c, timeline), Some(a), "{c}");
            assert_eq!(at(c, window), None, "{c} with the timeline hidden");
        }
        assert_eq!(at("R", window), None, "R alone no longer resets the view");
        assert_eq!(at("Ctrl+S", timeline), Some(Action::Save));
    }

    /// A remap changes what a chord does; a conflict is refused in words
    /// and changes nothing; Restore defaults puts every chord back.
    #[test]
    fn a_remap_works_a_conflict_is_refused_and_defaults_restore() {
        let mut map = Keymap::default();
        let window = Live::default();
        map.remove(Action::Stop, chord("K"));
        assert_eq!(map.action_for(chord("K"), window), None);
        map.add(Action::PlayPause, chord("K")).unwrap();
        assert_eq!(map.action_for(chord("K"), window), Some(Action::PlayPause));
        assert_eq!(map.text(Action::PlayPause), "Space");
        assert_eq!(map.all_text(Action::PlayPause), "Space, K");

        let before = map.clone();
        let refused = map.add(Action::Save, chord("Ctrl+K"));
        assert_eq!(
            refused,
            Err(
                "Ctrl+K is already \"Cut every track at the playhead\" (Timeline, in the \
                 project's view): remove it there first"
                    .to_owned()
            )
        );
        assert_eq!(map, before, "a refused chord changes nothing");
        // The timeline's keys conflict with the window's, the project's
        // and the source view's.
        assert!(map.add(Action::ToolRazor, chord("M")).is_err());
        assert!(map.add(Action::ToolRazor, chord(",")).is_err());
        assert!(map.add(Action::ToolRazor, chord("Shift+R")).is_err());
        map.add(Action::ToolRazor, chord("Shift+B")).unwrap();
        // The source view's and the project's never are live at once.
        map.add(Action::InsertFromSource, chord("M")).unwrap();
        assert!(map.conflicts().is_empty());
        // A pointer's action takes no key.
        assert!(map.add(Action::LookAround, chord("F9")).is_err());

        // Control: the rule without scopes would refuse the source view's
        // `,` beside the window's step.
        let flat = |a: Scope, b: Scope| a == b || a == Scope::Window || b == Scope::Window;
        let check = || {
            if flat(Scope::Source, Scope::Window) {
                Err("`,` refused in the source view".to_owned())
            } else {
                Ok(())
            }
        };
        let why = must_fail("scopes taken flat", check());
        println!("control: {why}");

        map.reset();
        assert_eq!(map, Keymap::default());
        assert_eq!(map.action_for(chord("K"), window), Some(Action::Stop));
    }

    /// The settings keep only what differs from the defaults, by name; a
    /// copy without the map, with a name or chord this version doesn't
    /// know, or with a conflict, still loads.
    #[test]
    fn the_map_is_stored_by_its_changes_and_old_copies_load() {
        let mut map = Keymap::default();
        map.remove(Action::Stop, chord("K"));
        map.add(Action::PlayPause, chord("K")).unwrap();
        map.add(Action::Close, chord("Ctrl+W")).unwrap();
        let json = serde_json::to_string(&map).unwrap();
        assert_eq!(
            json,
            r#"{"close":["Ctrl+W"],"play_pause":["Space","K"],"stop":[]}"#
        );
        let back: Keymap = serde_json::from_str(&json).unwrap();
        assert_eq!(back, map);
        assert_eq!(
            serde_json::to_string(&Keymap::default()).unwrap(),
            "{}",
            "the defaults store nothing"
        );
        let odd: Keymap = serde_json::from_str(
            r#"{"warp_drive":["F9"],"save":["Ctrl+Nope","Ctrl+W"],"open":["Ctrl+W"],"stop":7}"#,
        )
        .unwrap();
        // Open comes before Save among the actions, and takes Ctrl+W.
        assert_eq!(odd.chords(Action::Open), &[chord("Ctrl+W")]);
        assert_eq!(
            odd.chords(Action::Save),
            &[] as &[Chord],
            "its chords were no good"
        );
        assert_eq!(odd.chords(Action::Stop), &[chord("K")], "7 is no list");
        assert!(odd.conflicts().is_empty());
        let not_a_map: Keymap = serde_json::from_str("[1, 2]").unwrap();
        assert_eq!(not_a_map, Keymap::default());
    }

    /// A press runs its action once and is consumed; a repeat runs only
    /// an action that repeats; Shift with a symbol a layout shifts finds
    /// its chord; an unbound key is left for the panes.
    #[test]
    fn presses_are_taken_once_and_repeats_only_where_they_repeat() {
        let map = Keymap::default();
        let key = |key: Key, m: egui::Modifiers, repeat: bool| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat,
            modifiers: m,
        };
        let none = egui::Modifiers::NONE;
        let ctx = egui::Context::default();
        let mut taken = Vec::new();
        let raw = egui::RawInput {
            events: vec![
                key(Key::L, none, false),
                key(Key::L, none, true),
                key(Key::ArrowRight, none, true),
                key(Key::Plus, egui::Modifiers::SHIFT, false),
                key(Key::Q, none, false),
            ],
            ..Default::default()
        };
        let mut left = 0;
        let mut out = ctx.run_ui(raw, |ui| {
            ui.input_mut(|i| {
                taken = map.take(i, Live::default());
                left = i.events.len();
            });
        });
        out.textures_delta.clear();
        assert_eq!(
            taken,
            [Action::ShuttleForward, Action::StepForward, Action::ZoomIn]
        );
        assert_eq!(left, 1, "Q is left");
    }

    /// With a widget focused, Up and Down are left to it and the rest
    /// taken as ever (the review's finding I).
    #[test]
    fn up_and_down_are_a_focused_widgets() {
        let map = Keymap::default();
        let press = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let take = |focus| {
            let ctx = egui::Context::default();
            let raw = egui::RawInput {
                events: vec![
                    press(Key::ArrowUp),
                    press(Key::ArrowDown),
                    press(Key::ArrowLeft),
                ],
                ..Default::default()
            };
            let mut got = (Vec::new(), 0);
            let mut out = ctx.run_ui(raw, |ui| {
                ui.input_mut(|i| {
                    let live = Live {
                        focus,
                        ..Live::default()
                    };
                    got = (map.take(i, live), i.events.len());
                });
            });
            out.textures_delta.clear();
            got
        };
        let (none, all) = (take(false), take(true));
        assert_eq!(
            none,
            (vec![Action::PrevCut, Action::NextCut, Action::StepBack], 0)
        );
        assert_eq!(all, (vec![Action::StepBack], 2));
    }

    /// A key held is held whatever modifiers come with it: K held with
    /// Shift down still holds the stop key, for K with Shift+L (the
    /// review's finding K); a key let go holds nothing.
    #[test]
    fn a_key_is_held_whatever_the_modifiers() {
        let map = Keymap::default();
        let held = |keys: &[Key], modifiers: egui::Modifiers| {
            let ctx = egui::Context::default();
            let raw = egui::RawInput {
                events: std::iter::once(egui::Event::ModifiersChanged(modifiers))
                    .chain(keys.iter().map(|&key| egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }))
                    .collect(),
                ..Default::default()
            };
            let mut got = (false, false);
            let mut out = ctx.run_ui(raw, |ui| {
                ui.input(|i| {
                    got = (
                        map.held(i, Action::Stop),
                        map.held(i, Action::ShuttleForward),
                    );
                });
            });
            out.textures_delta.clear();
            got
        };
        assert_eq!(held(&[Key::K, Key::L], egui::Modifiers::NONE), (true, true));
        assert_eq!(
            held(&[Key::K, Key::L], egui::Modifiers::SHIFT),
            (true, true)
        );
        assert_eq!(held(&[Key::L], egui::Modifiers::SHIFT), (false, true));
        assert_eq!(held(&[], egui::Modifiers::SHIFT), (false, false));
    }

    /// `docs/agents.md`'s list is the one the actions make;
    /// `SPHERECUT_BLESS_DOCS=1` writes it there. A test's read of the
    /// file blocks no window.
    #[test]
    #[allow(clippy::disallowed_methods)]
    fn the_agents_doc_lists_every_action() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/agents.md");
        let doc = std::fs::read_to_string(&path).unwrap();
        let (head, rest) = doc.split_once(TABLE_START).expect("the start marker");
        let (_, tail) = rest.split_once(TABLE_END).expect("the end marker");
        let want = format!("{head}{TABLE_START}\n{}{TABLE_END}{tail}", agents_table());
        let doc = if spherecut_testkit::bless::on(spherecut_testkit::bless::BLESS_DOCS) {
            std::fs::write(&path, &want).unwrap();
            want.clone()
        } else {
            doc
        };
        let listed = |doc: &str, a: Action| {
            let text = doc.split_once(TABLE_START).map_or("", |(_, r)| r);
            if text.contains(a.info().describe) {
                Ok(())
            } else {
                Err(format!("{a:?} isn't in docs/agents.md"))
            }
        };
        for &a in Action::ALL {
            listed(&doc, a).unwrap();
        }
        assert!(
            doc == want,
            "docs/agents.md's list isn't the actions': SPHERECUT_BLESS_DOCS=1 cargo test -p \
             spherecut-app --lib keymap writes it"
        );
        // Control: the list without its last action.
        let short = doc.replace(Action::Quit.info().describe, "");
        let why = must_fail("the list without Quit", listed(&short, Action::Quit));
        println!("control: {why}");
    }
}
