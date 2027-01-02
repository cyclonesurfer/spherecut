//! File ▸ Open Recent (m5-plan 6.4, M5.6): the last [`CAP`] projects and
//! media the window opened, newest first, kept in the settings.
//!
//! Whether each is still there is read on a job while the menu shows,
//! never on the UI thread: a folder on a network mount can take its time
//! to answer. One that isn't there is shown dimmed and stays in the list;
//! a click on it opens nothing and a notice says why. "Forget missing
//! files" takes those out, when asked. A click before the first reading
//! answers (a few milliseconds on a local disk) opens the file as the
//! Files pane does, and that open says what it finds.
//!
//! The list takes each file the window opens (a project or a media from
//! the Files pane, the command line or this menu, a project dropped on
//! the window) as the open starts, and each project once it is saved.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use spherecut_media::doctor::Severity;

use crate::app::AppState;
use crate::jobs::{Job, Poll, Threads};
use crate::notices::{Notice, NoticeKind};

/// How many files the list keeps.
pub const CAP: usize = 10;

/// How long a reading of the list stands before the menu asks again.
const FRESH: Duration = Duration::from_secs(2);

/// The File menu's submenu.
pub const OPEN_RECENT: &str = "Open Recent";

/// What the menu adds after the name of a file that isn't there.
pub const MISSING: &str = " (not there)";

/// The menu item that takes the files that aren't there out of the list.
pub const FORGET_MISSING: &str = "Forget missing files";

/// `path` first in `recent`, once, the list cut to [`CAP`]. A path that
/// isn't UTF-8 isn't kept: the settings are stored as JSON, which would
/// refuse it and store no setting at all (the M5.6 review's seventh
/// finding).
pub fn remember(recent: &mut Vec<PathBuf>, path: &Path) {
    if path.to_str().is_none() {
        return;
    }
    recent.retain(|p| p != path);
    recent.insert(0, path.to_path_buf());
    recent.truncate(CAP);
}

/// What the last reading found, and the reading under way.
#[derive(Debug, Default)]
pub struct Recent {
    /// Whether each file was there, by path.
    there: HashMap<PathBuf, bool>,
    /// When the last reading was asked.
    asked: Option<Instant>,
    job: Option<Job<Vec<(PathBuf, bool)>>>,
    threads: Threads,
}

impl Recent {
    /// Whether `path` was there at the last reading; `None` before one.
    pub fn there(&self, path: &Path) -> Option<bool> {
        self.there.get(path).copied()
    }

    /// Whether a reading runs: the window repaints meanwhile.
    pub fn pending(&self) -> bool {
        self.job.is_some()
    }

    /// The job's thread, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        if let Some(job) = self.job.take() {
            self.threads.keep(job);
        }
        self.threads.take()
    }

    /// A reading of `paths` asked, unless one runs or the last is fresh.
    fn ask(&mut self, paths: &[PathBuf], now: Instant) {
        let fresh = self.asked.is_some_and(|t| {
            now.duration_since(t) < FRESH && paths.iter().all(|p| self.there.contains_key(p))
        });
        if self.job.is_some() || fresh {
            return;
        }
        self.asked = Some(now);
        let paths = paths.to_vec();
        self.job = Some(Job::spawn("recent files", move || {
            spherecut_core::may_block("checking the recent files");
            paths
                .into_iter()
                .map(|p| {
                    let there = std::fs::metadata(&p).is_ok_and(|m| m.is_file());
                    (p, there)
                })
                .collect()
        }));
    }

    /// The reading taken in once it has answered. Never waits.
    pub(crate) fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        match job.poll() {
            Poll::Pending => {}
            Poll::Done(found) => {
                self.there.extend(found);
                self.job = None;
            }
            Poll::Lost => self.job = None,
        }
    }
}

/// The file's name, as the menu shows it; its whole path is the item's
/// hover text.
fn name_of(path: &Path) -> String {
    crate::proxy::file_name(path)
}

/// File ▸ Open Recent: each file, newest first, a missing one dimmed;
/// and Forget missing files.
pub fn menu_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let recent = s.settings.recent.clone();
    if recent.is_empty() {
        ui.add_enabled(false, egui::Button::new("No recent files"));
        return;
    }
    s.recent.ask(&recent, Instant::now());
    let mut chosen = None;
    for path in &recent {
        let name = name_of(path);
        let missing = s.recent.there(path) == Some(false);
        let text = if missing {
            egui::RichText::new(format!("{name}{MISSING}")).weak()
        } else {
            egui::RichText::new(name)
        };
        let shown = crate::proxy::printable(&path.display().to_string());
        let hover = if missing {
            format!("{shown} isn't there")
        } else {
            shown
        };
        if ui.button(text).on_hover_text(hover).clicked() {
            chosen = Some(path.clone());
            ui.close();
        }
    }
    ui.separator();
    let any_missing = recent.iter().any(|p| s.recent.there(p) == Some(false));
    if ui
        .add_enabled(any_missing, egui::Button::new(FORGET_MISSING))
        .on_hover_text("Take the files that aren't there out of the list")
        .clicked()
    {
        let there = &s.recent.there;
        s.settings
            .recent
            .retain(|p| there.get(p).copied() != Some(false));
        ui.close();
    }
    if let Some(path) = chosen {
        open(s, path);
    }
}

/// A recent file opened, unless the last reading found it gone: then a
/// notice says so, and it stays in the list.
pub fn open(s: &mut AppState, path: PathBuf) {
    if s.recent.there(&path) == Some(false) {
        s.notices.refuse(
            Notice::new(
                NoticeKind::Project,
                Severity::Warning,
                format!("{OPEN_RECENT}: {} not opened", name_of(&path)),
            )
            .impact(format!(
                "{} isn't there",
                crate::proxy::printable(&path.display().to_string())
            ))
            .fix(format!(
                "Put the file back, or take it out of the list with File ▸ {OPEN_RECENT} ▸ {FORGET_MISSING}"
            )),
        );
        return;
    }
    s.open(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The newest first, each once, at most [`CAP`].
    #[test]
    fn the_list_is_newest_first_once_each_and_holds_ten() {
        let mut recent = Vec::new();
        for n in 0..12 {
            remember(&mut recent, Path::new(&format!("/v/{n}.mp4")));
        }
        let names: Vec<String> = recent.iter().map(|p| p.display().to_string()).collect();
        assert_eq!(names.len(), CAP);
        assert_eq!(names.first().map(String::as_str), Some("/v/11.mp4"));
        assert_eq!(names.last().map(String::as_str), Some("/v/2.mp4"));
        // Opened again, a file comes first and is listed once.
        remember(&mut recent, Path::new("/v/5.mp4"));
        assert_eq!(recent[0], Path::new("/v/5.mp4"));
        assert_eq!(recent.iter().filter(|p| p.ends_with("5.mp4")).count(), 1);
        assert_eq!(recent.len(), CAP);
        assert_eq!(recent[1], Path::new("/v/11.mp4"));
    }

    /// A path that isn't UTF-8 isn't kept, so the settings still store
    /// (the M5.6 review's seventh finding). Control: the same path in the
    /// list by hand, which stops the settings from storing at all.
    #[test]
    fn a_path_that_isnt_utf8_is_left_out_and_the_settings_store() {
        use std::os::unix::ffi::OsStrExt;

        use spherecut_testkit::control::must_fail;

        let odd = Path::new(std::ffi::OsStr::from_bytes(b"/v/caf\xe9.mp4"));
        let mut settings = crate::settings::Settings::default();
        remember(&mut settings.recent, Path::new("/v/a.mp4"));
        remember(&mut settings.recent, odd);
        assert_eq!(settings.recent, [PathBuf::from("/v/a.mp4")]);
        serde_json::to_string(&settings).unwrap();
        settings.recent.insert(0, odd.to_path_buf());
        must_fail(
            "the settings with the path in",
            serde_json::to_string(&settings).map(|_| ()),
        );
    }

    /// A name's control and direction marks are shown escaped (the M5.6
    /// review's nit). Control: the name as it is.
    #[test]
    fn a_names_control_and_direction_marks_are_escaped() {
        let name = name_of(Path::new("/v/a\u{202e}4pm.exe\u{1b}[31m.mp4"));
        assert_eq!(name, "a\\u{202e}4pm.exe\\x1b[31m.mp4");
        let clean = |s: &str| {
            if s.chars().any(|c| c.is_control() || c == '\u{202e}') {
                Err(format!("{s:?} holds a mark"))
            } else {
                Ok(())
            }
        };
        clean(&name).unwrap();
        spherecut_testkit::control::must_fail(
            "the raw name",
            clean("a\u{202e}4pm.exe\u{1b}[31m.mp4"),
        );
    }
}
