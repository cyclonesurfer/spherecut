//! Spherecut's GUI (M1 plan section 7): eframe on the device render
//! opens, the tiles, the viewer's paint callback, grab and zoom, the
//! projection switch, transport, the panes and the notices.
//!
//! The UI thread never blocks (section 8.6): `clippy.toml` here bans the
//! blocking calls, the few that run on workers or around the event loop
//! say why, and `core::blocking` panics on the marked thread in tests.

#![forbid(unsafe_code)]

pub mod app;
pub mod autosave;
pub mod cap_controls;
pub mod caps;
pub mod curves;
pub mod doc;
pub mod export;
pub mod exposure;
pub mod fine_tune;
pub mod insert;
pub mod inspector;
pub mod jobs;
pub mod keymap;
pub mod media_bin;
pub mod notices;
pub mod overlay;
pub mod overview;
pub mod panes;
pub mod peeks;
pub mod profile;
pub mod proto;
pub mod proxy;
pub mod recent;
pub mod recover;
pub mod reframe;
pub mod relink;
pub mod run;
pub mod sequence;
pub mod settings;
pub mod shuttle;
pub mod smoke;
pub mod source;
pub mod source_view;
pub mod stabilize;
pub mod stitch;
pub mod timeline;
pub mod timeline_pane;
pub mod transport;
pub mod view;
pub mod viewer;

pub use app::{AppParts, AppState, DoctorRun, Pane, SpherecutApp};
pub use run::{GuiArgs, GuiError, install, run};
pub use settings::Settings;
