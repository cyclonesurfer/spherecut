//! The settings (M1 plan sections 7.1 and 8.2): what the app keeps
//! between runs in eframe's storage, and the Settings window that changes
//! them. The player takes a change at once: the cache's budget and the
//! slot count as the upload thread gets to them, the A/V offset from the
//! next frame, and the decoder for the files opened after.
//!
//! `--cache-mb` and `SPHERECUT_FRAME_CACHE_MIB` win over the cache
//! setting; while one of them is in force the window says so and leaves
//! the cache alone.

use std::path::PathBuf;

use spherecut_media::backend::HwKind;
use spherecut_playback::budget::MIB;
use spherecut_playback::slots::{MAX_SLOTS, MIN_SLOTS};
use spherecut_playback::{CacheBudget, DecoderPreference, PlayerConfig};
use spherecut_render::Filter;

use crate::app::AppState;
use crate::keymap::{Action, Chord, Keymap, Section};

/// The A/V offset the window allows, either way, in milliseconds.
pub const AV_OFFSET_MAX: i32 = 500;

/// The cache sizes the window allows, in MiB.
pub const CACHE_MIB: std::ops::RangeInclusive<u64> = 256..=65_536;

/// The decoder setting: [`DecoderPreference`], as it is stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecoderSetting {
    /// From doctor's checks, falling back to software.
    #[default]
    Auto,
    Software,
    VaApi,
    Vulkan,
}

impl DecoderSetting {
    pub const ALL: [DecoderSetting; 4] = [
        DecoderSetting::Auto,
        DecoderSetting::Software,
        DecoderSetting::VaApi,
        DecoderSetting::Vulkan,
    ];

    pub fn label(self) -> &'static str {
        match self {
            DecoderSetting::Auto => "Automatic",
            DecoderSetting::Software => "Software",
            DecoderSetting::VaApi => "VA-API only",
            DecoderSetting::Vulkan => "Vulkan Video only",
        }
    }

    pub fn preference(self) -> DecoderPreference {
        match self {
            DecoderSetting::Auto => DecoderPreference::Auto,
            DecoderSetting::Software => DecoderPreference::Software,
            DecoderSetting::VaApi => DecoderPreference::Only(HwKind::VaApi),
            DecoderSetting::Vulkan => DecoderPreference::Only(HwKind::Vulkan),
        }
    }
}

/// The proxies setting (M3 plan 15): whether an Insta360 master plays its
/// LRV in its place. [`Proxies::WhenPresent`] is the default, Pat's
/// answer to the plan's question 3 (2026-12-04). The setting is the
/// viewer's, kept with the other settings, and never the project's (D68):
/// a project made with proxies on is the master's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proxies {
    /// The master always plays.
    Off,
    /// A master's LRV plays in its place when one is beside it and
    /// verified as its copy.
    #[default]
    WhenPresent,
}

/// What the app keeps between runs (eframe persistence). A field a
/// stored copy lacks takes its default, and one out of range is brought
/// into it ([`Settings::sanitized`]).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The Files pane's directory.
    pub last_dir: Option<PathBuf>,
    /// The anisotropic filter, else the isotropic one.
    pub anisotropic: bool,
    /// The overlay (F3).
    pub overlay: bool,
    /// The frame cache's budget in MiB, or `None` for the automatic one.
    pub cache_mib: Option<u64>,
    pub decoder: DecoderSetting,
    /// GPU slots, [`MIN_SLOTS`] to [`MAX_SLOTS`].
    pub gpu_slots: u8,
    /// Video this much ahead of the audio, behind it when negative
    /// ([`PlayerConfig::av_offset_ms`]).
    pub av_offset_ms: i32,
    /// Plays an Insta360 master's LRV in its place when one is beside it
    /// and verified (M3 plan 15).
    pub proxies: Proxies,
    /// File ▸ Open Recent's projects and media, newest first, at most
    /// [`crate::recent::CAP`] (M5.6).
    pub recent: Vec<PathBuf>,
    /// The shortcut map (M5.7, D124), stored as the actions whose chords
    /// differ from their defaults ([`Keymap`]).
    pub shortcuts: Keymap,
}

impl Default for Settings {
    fn default() -> Self {
        let config = PlayerConfig::default();
        Settings {
            last_dir: None,
            anisotropic: true,
            overlay: false,
            cache_mib: None,
            decoder: DecoderSetting::Auto,
            gpu_slots: config.gpu_slots,
            av_offset_ms: config.av_offset_ms,
            proxies: Proxies::WhenPresent,
            recent: Vec::new(),
            shortcuts: Keymap::default(),
        }
    }
}

impl Settings {
    /// The cache's budget these settings ask for.
    pub fn cache(&self) -> CacheBudget {
        self.cache_mib
            .map_or(CacheBudget::Auto, |mib| CacheBudget::Bytes(mib * MIB))
    }

    /// `config` with these settings: the decoder, the slots, the A/V
    /// offset, and the cache unless a flag or the environment chose it
    /// (`keep_cache`).
    pub fn apply(&self, config: &mut PlayerConfig, keep_cache: bool) {
        if !keep_cache {
            config.cache = self.cache();
        }
        config.decoder = self.decoder.preference();
        config.gpu_slots = self.gpu_slots;
        config.av_offset_ms = self.av_offset_ms;
    }

    /// Each value brought into the range the window allows, as a stored
    /// copy, edited by hand or from another version, may not be; the
    /// recent files each listed once, at most [`crate::recent::CAP`].
    pub fn sanitized(mut self) -> Settings {
        self.cache_mib = self
            .cache_mib
            .map(|m| m.clamp(*CACHE_MIB.start(), *CACHE_MIB.end()));
        self.gpu_slots = self.gpu_slots.clamp(MIN_SLOTS, MAX_SLOTS);
        self.av_offset_ms = self.av_offset_ms.clamp(-AV_OFFSET_MAX, AV_OFFSET_MAX);
        let mut recent = Vec::new();
        for path in std::mem::take(&mut self.recent).into_iter().rev() {
            crate::recent::remember(&mut recent, &path);
        }
        self.recent = recent;
        self
    }
}

/// The Settings window's pages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    /// The shortcut map (M5.7, D124).
    Shortcuts,
}

/// The Shortcuts page's state: the action whose next chord is being
/// taken, and the last refusal's words.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShortcutsPage {
    /// The action the next key pressed is bound to; the window's keys
    /// run nothing meanwhile.
    pub taking: Option<Action>,
    /// Why the last chord wasn't bound.
    pub refused: Option<String>,
}

/// The Settings window, while it is open: the general page, or the
/// Shortcuts page.
pub fn window(s: &mut AppState, ctx: &egui::Context) {
    let mut open = s.settings_open;
    let mut changed = false;
    egui::Window::new("Settings")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut s.settings_page, Page::General, "General");
                ui.selectable_value(&mut s.settings_page, Page::Shortcuts, "Shortcuts");
            });
            ui.separator();
            match s.settings_page {
                Page::General => {
                    egui::Grid::new("settings")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| changed |= rows(s, ui));
                    ui.separator();
                    if ui.button("Restore defaults").clicked() {
                        restore_defaults(s);
                        changed = true;
                    }
                }
                Page::Shortcuts => shortcuts_ui(s, ui),
            }
        });
    s.settings_open = open;
    if !open || s.settings_page != Page::Shortcuts {
        s.shortcuts_page.taking = None;
    }
    if changed {
        s.apply_settings();
    }
}

/// The Shortcuts page (M5.7, D124): each keyable action by its section,
/// its chords (a click on one takes it off), "Add" to bind the next key
/// pressed, a refusal's words, and a reset to the defaults.
fn shortcuts_ui(s: &mut AppState, ui: &mut egui::Ui) {
    if let Some(action) = s.shortcuts_page.taking {
        take_chord(s, ui, action);
    }
    ui.label("A click on a key takes it off; Add binds the next key pressed (Escape to stop).");
    match &s.shortcuts_page.refused {
        Some(why) => {
            ui.colored_label(ui.visuals().warn_fg_color, why);
        }
        None => {
            ui.label("");
        }
    }
    egui::ScrollArea::vertical()
        .max_height(420.0)
        .show(ui, |ui| {
            egui::Grid::new("shortcuts")
                .num_columns(2)
                .spacing([12.0, 4.0])
                .striped(true)
                .show(ui, |ui| {
                    for section in Section::ALL {
                        let actions: Vec<Action> = Action::ALL
                            .iter()
                            .copied()
                            .filter(|a| a.info().section == section && a.info().keyable())
                            .collect();
                        if actions.is_empty() {
                            continue;
                        }
                        ui.strong(section.title());
                        ui.end_row();
                        for a in actions {
                            shortcut_row(s, ui, a);
                            ui.end_row();
                        }
                    }
                });
        });
    ui.separator();
    if ui.button("Restore default shortcuts").clicked() {
        s.settings.shortcuts.reset();
        s.shortcuts_page = ShortcutsPage::default();
    }
}

/// One action's row: its words, its chords and Add.
fn shortcut_row(s: &mut AppState, ui: &mut egui::Ui, a: Action) {
    ui.label(a.info().describe);
    ui.horizontal(|ui| {
        let chords: Vec<Chord> = s.settings.shortcuts.chords(a).to_vec();
        for c in chords {
            if ui
                .button(c.to_string())
                .on_hover_text("Take this key off")
                .clicked()
            {
                s.settings.shortcuts.remove(a, c);
                s.shortcuts_page.refused = None;
            }
        }
        let taking = s.shortcuts_page.taking == Some(a);
        let label = if taking { "Press a key…" } else { "Add" };
        if ui.selectable_label(taking, label).clicked() {
            s.shortcuts_page.taking = (!taking).then_some(a);
            s.shortcuts_page.refused = None;
        }
    });
}

/// The next key pressed, bound to `action`, or refused in words; Escape
/// alone stops taking. A modifier's own press isn't a key egui reports,
/// so a chord is taken whole.
fn take_chord(s: &mut AppState, ui: &mut egui::Ui, action: Action) {
    let pressed = ui.input_mut(|i| {
        let mut found = None;
        i.events.retain(|e| match e {
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } if found.is_none() => {
                found = Some(Chord::of(*key, *modifiers));
                false
            }
            _ => true,
        });
        found
    });
    let Some(chord) = pressed else {
        return;
    };
    s.shortcuts_page.taking = None;
    if chord == Chord::key(egui::Key::Escape) && action != Action::BinUnselect {
        return;
    }
    s.shortcuts_page.refused = s.settings.shortcuts.add(action, chord).err();
}

/// Restore defaults: every setting back to its default but the last
/// folder, the recent files and the shortcuts, which the Shortcuts page
/// restores on its own; where that turns proxies on, what the lookup found of the
/// file's LRV is said, as the Proxies row and the View menu's toggle say
/// it (`proxy::ask`; the M3.14 fix round's L15).
pub(crate) fn restore_defaults(s: &mut AppState) {
    let was = s.settings.proxies;
    s.settings = Settings {
        last_dir: s.settings.last_dir.clone(),
        recent: std::mem::take(&mut s.settings.recent),
        shortcuts: std::mem::take(&mut s.settings.shortcuts),
        ..Settings::default()
    };
    if was == Proxies::Off && s.settings.proxies == Proxies::WhenPresent {
        crate::proxy::ask(s);
    }
}

/// The window's rows. Whether any changed.
fn rows(s: &mut AppState, ui: &mut egui::Ui) -> bool {
    let mut changed = false;
    let set = &mut s.settings;

    let label = ui.label("Frame cache").id;
    ui.vertical(|ui| {
        ui.add_enabled_ui(s.cache_override.is_none(), |ui| {
            ui.horizontal(|ui| {
                let mut auto = set.cache_mib.is_none();
                if ui.checkbox(&mut auto, "Automatic").changed() {
                    set.cache_mib = if auto {
                        None
                    } else {
                        // From the budget in force, as a start.
                        let now = s.snapshot.budget.map_or(1024, |b| b.bytes / MIB);
                        Some(now.clamp(*CACHE_MIB.start(), *CACHE_MIB.end()))
                    };
                    changed = true;
                }
                if let Some(mib) = &mut set.cache_mib {
                    changed |= ui
                        .add(
                            egui::DragValue::new(mib)
                                .range(CACHE_MIB)
                                .speed(16.0)
                                .suffix(" MiB"),
                        )
                        .on_hover_text("The decoded frames kept in memory")
                        .labelled_by(label)
                        .changed();
                }
            });
        });
        let in_force = s
            .snapshot
            .budget
            .map_or_else(|| "-".into(), |b| format!("{} MiB", b.bytes / MIB));
        let note = match &s.cache_override {
            Some(by) => format!("set by {by}: {in_force}"),
            None => format!("in force: {in_force}"),
        };
        ui.weak(note);
    });
    ui.end_row();

    let label = ui.label("Decoder").id;
    ui.vertical(|ui| {
        egui::ComboBox::from_id_salt("decoder")
            .selected_text(set.decoder.label())
            .show_ui(ui, |ui| {
                for d in DecoderSetting::ALL {
                    changed |= ui
                        .selectable_value(&mut set.decoder, d, d.label())
                        .changed();
                }
            })
            .response
            .labelled_by(label);
        ui.weak("for the files opened from now on");
    });
    ui.end_row();

    let label = ui.label("GPU slots").id;
    changed |= ui
        .add(egui::DragValue::new(&mut set.gpu_slots).range(MIN_SLOTS..=MAX_SLOTS))
        .on_hover_text("Frames on the GPU, ready to show")
        .labelled_by(label)
        .changed();
    ui.end_row();

    let label = ui.label("A/V offset").id;
    changed |= ui
        .add(
            egui::DragValue::new(&mut set.av_offset_ms)
                .range(-AV_OFFSET_MAX..=AV_OFFSET_MAX)
                .suffix(" ms"),
        )
        .on_hover_text("Video this much ahead of the audio; negative for behind")
        .labelled_by(label)
        .changed();
    ui.end_row();

    ui.label("Filtering");
    let can = s.gpu.caps.anisotropy;
    let mut aniso = set.anisotropic && can;
    if ui
        .add_enabled(can, egui::Checkbox::new(&mut aniso, "Anisotropic"))
        .changed()
    {
        set.anisotropic = aniso;
        changed = true;
    }
    ui.end_row();

    ui.label("Overlay");
    let shown = set.shortcuts.hint("Shown", Action::ToggleOverlay);
    changed |= ui.checkbox(&mut set.overlay, shown).changed();
    ui.end_row();

    ui.label("Proxies");
    let mut proxies = set.proxies == Proxies::WhenPresent;
    let asked = ui
        .checkbox(&mut proxies, "Play the LRV when present")
        .changed();
    if asked {
        set.proxies = if proxies {
            Proxies::WhenPresent
        } else {
            Proxies::Off
        };
    }
    changed |= asked;
    // Turned on, the toggle says what it found of the file's LRV.
    if asked && proxies {
        crate::proxy::ask(s);
    }
    ui.end_row();
    changed
}

/// The filter the settings ask for, as far as the GPU has it.
pub fn filter(settings: &Settings, anisotropy: bool) -> Filter {
    if settings.anisotropic && anisotropy {
        Filter::Anisotropic
    } else {
        Filter::Isotropic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_copy_missing_fields_or_out_of_range_still_loads() {
        // As slice 7 stored them, without the fields slice 8 added.
        let old: Settings =
            serde_json::from_str(r#"{"last_dir":"/v","anisotropic":false,"overlay":true}"#)
                .unwrap();
        assert_eq!(
            old,
            Settings {
                last_dir: Some("/v".into()),
                anisotropic: false,
                overlay: true,
                ..Settings::default()
            }
        );
        let wild: Settings =
            serde_json::from_str(r#"{"cache_mib":1,"gpu_slots":99,"av_offset_ms":-9999}"#).unwrap();
        let wild = wild.sanitized();
        assert_eq!(wild.cache_mib, Some(256));
        assert_eq!(wild.gpu_slots, MAX_SLOTS);
        assert_eq!(wild.av_offset_ms, -AV_OFFSET_MAX);
        // The recent files, edited by hand: each once, the first kept
        // where it was, at most ten.
        let files: Vec<String> = (0..12).map(|n| format!(r#""/v/{}.mp4""#, n % 11)).collect();
        let many: Settings =
            serde_json::from_str(&format!(r#"{{"recent":[{}]}}"#, files.join(","))).unwrap();
        let many = many.sanitized();
        assert_eq!(many.recent.len(), crate::recent::CAP);
        assert_eq!(many.recent[0], PathBuf::from("/v/0.mp4"));
        assert_eq!(many.recent[9], PathBuf::from("/v/9.mp4"));
        // And back, the same.
        let s = Settings {
            cache_mib: Some(2048),
            decoder: DecoderSetting::VaApi,
            gpu_slots: 5,
            av_offset_ms: -40,
            ..Settings::default()
        };
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert!(
            serde_json::to_string(&s)
                .unwrap()
                .contains(r#""decoder":"va_api""#)
        );
    }

    #[test]
    fn the_defaults_are_the_players() {
        let mut c = PlayerConfig {
            cache: CacheBudget::Bytes(1),
            ..PlayerConfig::default()
        };
        Settings::default().apply(&mut c, false);
        assert_eq!(
            format!("{c:?}"),
            format!("{:?}", PlayerConfig::default()),
            "the settings' defaults are the player's"
        );
        let s = Settings {
            cache_mib: Some(300),
            decoder: DecoderSetting::Software,
            gpu_slots: 6,
            av_offset_ms: 25,
            ..Settings::default()
        };
        let mut c = PlayerConfig::default();
        s.apply(&mut c, true);
        assert_eq!(c.cache, CacheBudget::Auto, "a flag's cache stays");
        assert_eq!(c.decoder, DecoderPreference::Software);
        assert_eq!((c.gpu_slots, c.av_offset_ms), (6, 25));
        s.apply(&mut c, false);
        assert_eq!(c.cache, CacheBudget::Bytes(300 * MIB));
    }

    /// The app on lavapipe with no file open, as `proxy`'s lib tests make
    /// it.
    fn app() -> crate::app::SpherecutApp {
        use std::sync::{Arc, OnceLock};

        use spherecut_media::backend::FfmpegBackend;
        use spherecut_render::{AdapterChoice, Gpu};

        use crate::app::{AppParts, DoctorRun, DoctorState, SpherecutApp};

        static GPU: OnceLock<Gpu> = OnceLock::new();
        let gpu = GPU.get_or_init(|| Gpu::headless(&AdapterChoice::Cpu).expect("lavapipe"));
        let mut app = SpherecutApp::new(AppParts {
            gpu: gpu.clone(),
            backend: Arc::new(FfmpegBackend::new()),
            clock: Arc::new(spherecut_core::SystemClock::new()),
            audio: None,
            repaint: None,
            config: PlayerConfig::default(),
            doctor: DoctorRun::Never,
            list_dirs: false,
            settings: Settings::default(),
            cache_override: None,
            tree: None,
            open: Vec::new(),
        });
        app.state.doctor = DoctorState::Lost;
        app
    }

    /// [`restore_defaults`] (the M3.14 fix round's L15), reaching
    /// `proxy::ask`: with proxies off, the player on a master and the
    /// lookup's LRV for it missing, Restore defaults turns them on, keeps
    /// the last folder and says what the lookup found, the ProxyMissing
    /// note the row's and the View menu's toggle give; with proxies on
    /// already it says nothing, as the row turned on again says nothing.
    ///
    /// Control: the reset at f5a2a5e, the settings back to the defaults
    /// alone, says nothing, and the check that the note is up fails on
    /// it.
    #[test]
    fn restore_defaults_says_what_the_lookup_found() {
        use spherecut_media::doctor::Severity;
        use spherecut_testkit::control::must_fail;

        use crate::notices::NoticeKind;
        use crate::proxy::{Found, missing_words};

        let name = "LRV_20250101_120000_01_002.lrv";
        let master = PathBuf::from("/clips/VID_20250101_120000_00_002.insv");
        let set = |app: &mut crate::app::SpherecutApp, proxies: Proxies| {
            let s = &mut app.state;
            s.settings.proxies = proxies;
            s.settings.last_dir = Some("/v".into());
            s.snapshot.path = Some(master.clone());
            s.proxy_found = Some((
                master.clone(),
                Found::Missing {
                    name: name.to_owned(),
                },
            ));
        };
        let said = |s: &AppState| match s.notices.get(&NoticeKind::ProxyMissing) {
            Some(n) if n.severity == Severity::Info && n.impact == missing_words(name) => Ok(()),
            other => Err(format!("the ProxyMissing notice is {other:?}")),
        };

        let mut head = app();
        set(&mut head, Proxies::Off);
        head.state.settings = Settings {
            last_dir: head.state.settings.last_dir.clone(),
            ..Settings::default()
        };
        let why = must_fail("the reset at f5a2a5e", said(&head.state));
        println!("the reset alone: {why}");

        let mut off = app();
        set(&mut off, Proxies::Off);
        restore_defaults(&mut off.state);
        let s = &off.state;
        assert_eq!(s.settings.proxies, Proxies::WhenPresent);
        assert_eq!(s.settings.last_dir, Some(PathBuf::from("/v")));
        said(s).unwrap();

        let mut on = app();
        set(&mut on, Proxies::WhenPresent);
        restore_defaults(&mut on.state);
        let s = &on.state;
        assert_eq!(s.notices.get(&NoticeKind::ProxyMissing), None);
    }

    /// The proxies setting (M3 plan 15, question 3), reaching [`Proxies`]'
    /// serde words and [`Settings`]' `#[serde(default)]`: each value is
    /// stored as its word and read back; a copy stored before the setting
    /// loads [`Proxies::WhenPresent`], and so does Restore defaults'
    /// expression. An unknown word drops the whole copy to its defaults,
    /// as for every setting (H9): printed, not held.
    #[test]
    fn the_proxies_setting_is_stored_and_old_copies_load() {
        use spherecut_testkit::control::must_fail;

        let stored = |proxies: Proxies| {
            serde_json::to_string(&Settings {
                proxies,
                ..Settings::default()
            })
            .unwrap()
        };
        let holds = |json: &str, word: &str| {
            let want = format!(r#""proxies":"{word}""#);
            if json.contains(&want) {
                Ok(())
            } else {
                Err(format!("{json} doesn't hold {want}"))
            }
        };
        // Control: serde's word without the rename.
        let why = must_fail(
            "the word without the rename",
            holds(&stored(Proxies::WhenPresent), "WhenPresent"),
        );
        println!("control: {why}");

        for (proxies, word) in [
            (Proxies::Off, "off"),
            (Proxies::WhenPresent, "when_present"),
        ] {
            let json = stored(proxies);
            holds(&json, word).unwrap();
            let back: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(back.proxies, proxies, "{json}");
        }
        // As a copy stored before the setting.
        let old: Settings = serde_json::from_str(r#"{"last_dir":"/v","overlay":true}"#).unwrap();
        assert_eq!(old.proxies, Proxies::WhenPresent);
        // Restore defaults' expression.
        let restored = Settings {
            last_dir: Some("/v".into()),
            ..Settings::default()
        };
        assert_eq!(restored.proxies, Proxies::WhenPresent);

        let unknown = serde_json::from_str::<Settings>(r#"{"overlay":true,"proxies":"always"}"#);
        println!(
            "an unknown word: {:?}; the copy then loads as the defaults, overlay {}",
            unknown.as_ref().err().map(ToString::to_string),
            unknown.unwrap_or_default().overlay
        );
    }
}
