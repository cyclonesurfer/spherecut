//! The notice banners (M1 plan section 7.8): a stack under the menu bar,
//! one per kind, each dismissible, with the commands that fix it and a
//! button that copies them.

use spherecut_media::doctor::{Issue, Severity};

/// What a notice is about. A second notice of a kind replaces the first,
/// and stays dismissed if the first was.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NoticeKind {
    /// Hardware decoding went on in software, for a stream.
    Fallback(usize),
    NoAudio,
    NoAudioDevice,
    AudioFailed,
    CpuAdapter,
    NotEquirect,
    /// A camera's raw file, its lenses side by side.
    Lenses,
    Stereo,
    Hdr,
    Pose,
    ColorAssumed,
    CacheTooSmall,
    OpenFailed(usize),
    DecodeFailed(usize),
    GpuFailed,
    SlotDropped,
    UploadFailed,
    /// One of the doctor's issues, by what it says.
    Doctor(String),
    /// The project can't be made, opened or saved.
    Project,
    /// The project's undo history was left behind or couldn't be kept.
    History,
    /// The project's video isn't where it was.
    MediaOffline,
    /// The project's video isn't the file it was.
    MediaChanged,
    /// An edit was refused.
    Edit,
    /// An export ended, failed or was cancelled.
    Export,
    /// A frame-locked pair's lock refused (the player's `LockRefused`).
    LockRefused,
    /// A lens of a locked pair that ends short (the player's
    /// `LensShort`).
    LensShort,
    /// A camera's file with no calibration a stitch reads.
    NoCalibration,
    /// A camera the built-in table doesn't stitch (M3 plan 5.3).
    Unstitchable,
    /// A media's lens geometry is provisional (M3 plan 13.5).
    GeometryProvisional,
    /// The built-in table has since replaced a media's provisional
    /// geometry (M3 plan 11.4).
    GeometrySuperseded,
    /// The "Stitch it" offer, for a camera's media made before M3 as
    /// equirect (M3 plan 13.5).
    StitchIt,
    /// A rig the builder or the packer refused.
    Rig,
}

/// Why the Lenses notice's lenses aren't stitched: a file whose report
/// names no camera's lenses.
pub const LENSES_NO_CAMERA: &str = "the file names no camera whose lenses Spherecut stitches";
/// A project whose media is a picture of its own, not a camera's source.
pub const LENSES_EQUIRECT: &str = "the project treats the file as one picture, not a camera's";
/// A project whose camera source names other streams than these.
pub const LENSES_OTHER_TRACKS: &str = "they aren't the streams the project's camera source names";
/// A camera's file with no calibration a stitch reads, or one refused.
pub const LENSES_NO_CALIBRATION: &str =
    "without a calibration a stitch takes, they aren't stitched";
/// A camera the built-in table doesn't stitch.
pub const LENSES_UNSTITCHABLE: &str = "the table of cameras doesn't stitch this camera's files";
/// A rig the builder refused.
pub const LENSES_RIG: &str = "the rig they would be stitched through can't be built";

/// What a notice's button asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeAction {
    /// "Stitch it": the media made a camera's stitched pair.
    StitchIt,
    /// The built-in table's geometry taken (M3 plan 11.4).
    UseTableGeometry,
}

/// One banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub severity: Severity,
    pub what: String,
    pub impact: String,
    /// Commands or a sentence, one a line; empty when nothing fixes it.
    pub fix: String,
    pub dismissed: bool,
    /// What the notice's button asks for, if it has one.
    pub action: Option<NoticeAction>,
}

impl Notice {
    pub fn new(kind: NoticeKind, severity: Severity, what: impl Into<String>) -> Notice {
        Notice {
            kind,
            severity,
            what: what.into(),
            impact: String::new(),
            fix: String::new(),
            dismissed: false,
            action: None,
        }
    }

    pub fn impact(mut self, impact: impl Into<String>) -> Notice {
        self.impact = impact.into();
        self
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Notice {
        self.fix = fix.into();
        self
    }

    /// The same notice with a button that asks for `a`.
    pub fn action(mut self, a: NoticeAction) -> Notice {
        self.action = Some(a);
        self
    }

    /// The same notice as another kind: an issue of the app's own.
    pub fn with_kind(mut self, kind: NoticeKind) -> Notice {
        self.kind = kind;
        self
    }

    /// A GPU slot dropped for want of memory, `live` left for `streams`
    /// streams: with none spare, no frame lands after a seek or a step
    /// (D34), so it is the GPU failing.
    pub fn slot_dropped(message: &str, live: usize, streams: usize) -> Notice {
        if live <= streams {
            return Notice::new(
                NoticeKind::GpuFailed,
                Severity::Error,
                "The GPU is out of memory",
            )
            .impact(format!(
                "{message}; {live} GPU slots are left for {streams} streams, too few to seek \
                 or step: close programs using the GPU and restart Spherecut"
            ));
        }
        Notice::new(
            NoticeKind::SlotDropped,
            Severity::Warning,
            "The GPU is short of memory",
        )
        .impact(format!("{message}; playback goes on with {live} GPU slots"))
    }

    /// A camera's file shown as its lenses for want of a calibration a
    /// stitch reads (`why` `None`), or one `media::project::camera_source`
    /// refused, `why` in its words (M3 plan 13.5's "no calibration"): what
    /// an agent's `project create` says of such a file, with the words
    /// after it, which are `validate`'s field names and numbers, never the
    /// file's text.
    pub fn no_calibration(why: Option<&str>) -> Notice {
        let n = Notice::new(
            NoticeKind::NoCalibration,
            Severity::Warning,
            "No calibration: shown as its lenses",
        );
        match why {
            Some(why) => n.impact(why),
            None => n,
        }
    }

    /// A camera the built-in table doesn't stitch (M3 plan 5.3), shown as
    /// its lenses, in the table's own `words`, whole, with none of its
    /// own about the camera.
    pub fn unstitchable(words: &str) -> Notice {
        Notice::new(NoticeKind::Unstitchable, Severity::Warning, words)
            .impact("shown as its lenses")
    }

    /// A camera's raw file shown as its `count` lenses side by side, flat,
    /// and `why`, in a few words: one of the `LENSES_` words below.
    pub fn lenses(count: usize, why: &str) -> Notice {
        Notice::new(
            NoticeKind::Lenses,
            Severity::Info,
            format!("A camera's raw file: its {count} lenses side by side"),
        )
        .impact(why)
    }

    /// 13.5's "geometry provisional", once a media, with the geometry's
    /// `evidence` as the source holds it.
    #[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
    pub fn geometry_provisional(evidence: &str) -> Notice {
        todo!("M3.10 unit (a)")
    }

    /// 11.4's notice: the built-in table has since replaced the stored
    /// provisional geometry, as `s` says, with a button that takes it
    /// ([`NoticeAction::UseTableGeometry`]). A settled entry has since
    /// been measured; a provisional one is a different guess, never a
    /// newer or a measured one (M3 plan amendment 9).
    #[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
    pub fn superseded(s: &spherecut_media::project::Superseded) -> Notice {
        todo!("M3.10 unit (a)")
    }

    /// "Stitch it", with its button ([`NoticeAction::StitchIt`]), for a
    /// camera's media made before M3 as equirect (M3 plan 13.5).
    pub fn stitch_it() -> Notice {
        todo!("M3.10 unit (a)")
    }

    /// A rig the builder (`Rig::build`) or the packer (`render::rig::pack`,
    /// M3 plan amendment 10) refused, `why` in its words: the pair is
    /// shown as its lenses, in 13.2's raw view.
    pub fn rig(why: &str) -> Notice {
        Notice::new(
            NoticeKind::Rig,
            Severity::Warning,
            "The camera's lenses can't be stitched",
        )
        .impact(format!("{why}: shown as its lenses"))
    }

    /// A pair's lock refused, by the player's `LockRefused` `field`
    /// (`playback::lock::field`'s names, the slot floor's "slots" and a
    /// failed member's "open" among them), each in words of its own: its
    /// streams show unlocked, as raw lenses (M3 plan amendment 6).
    #[expect(unused_variables, reason = "M3.10 unit (b) writes the body")]
    pub fn lock_refused(field: &str) -> Notice {
        todo!("M3.10 unit (b)")
    }

    /// A locked pair's `lens` has `frames` fewer frames than the other,
    /// so the pair ends at its last: said once, and only when both
    /// lenses' frame counts are known (M3 plan amendment 6).
    #[expect(unused_variables, reason = "M3.10 unit (b) writes the body")]
    pub fn lens_short(lens: &str, frames: u64) -> Notice {
        todo!("M3.10 unit (b)")
    }

    /// A doctor's issue as a banner.
    pub fn from_issue(issue: &Issue) -> Notice {
        Notice::new(
            NoticeKind::Doctor(issue.what.clone()),
            issue.severity,
            issue.what.clone(),
        )
        .impact(issue.impact.clone())
        .fix(issue.fix.clone())
    }

    /// The text the copy button copies: what, impact and the fix.
    pub fn copy_text(&self) -> String {
        let mut s = self.what.clone();
        if !self.impact.is_empty() {
            s.push_str("\nimpact: ");
            s.push_str(&self.impact);
        }
        if !self.fix.is_empty() {
            s.push_str("\nfix:\n");
            for line in self.fix.lines() {
                s.push_str("  ");
                s.push_str(line.trim());
                s.push('\n');
            }
        }
        s
    }
}

/// The stack.
#[derive(Debug, Clone, Default)]
pub struct Notices {
    items: Vec<Notice>,
}

impl Notices {
    /// Show `notice`, in place of any of its kind.
    pub fn push(&mut self, mut notice: Notice) {
        if let Some(old) = self.items.iter_mut().find(|n| n.kind == notice.kind) {
            notice.dismissed = old.dismissed;
            *old = notice;
        } else {
            self.items.push(notice);
        }
    }

    /// Take down the notices of kinds `drop` says, such as a file's when
    /// another opens.
    pub fn retain(&mut self, keep: impl Fn(&NoticeKind) -> bool) {
        self.items.retain(|n| keep(&n.kind));
    }

    pub fn dismiss(&mut self, kind: &NoticeKind) {
        if let Some(n) = self.items.iter_mut().find(|n| n.kind == *kind) {
            n.dismissed = true;
        }
    }

    /// The banners up, worst first, then oldest.
    pub fn shown(&self) -> Vec<&Notice> {
        let mut v: Vec<&Notice> = self.items.iter().filter(|n| !n.dismissed).collect();
        v.sort_by_key(|n| n.severity);
        v
    }

    pub fn all(&self) -> &[Notice] {
        &self.items
    }

    pub fn get(&self, kind: &NoticeKind) -> Option<&Notice> {
        self.items.iter().find(|n| n.kind == *kind)
    }

    /// Draw the banners up. A copy puts the notice's text on the
    /// clipboard (eframe's `clipboard` feature). It gives back what the
    /// button of a notice's action asks for, once clicked: always `None`,
    /// since no such button is drawn.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<NoticeAction> {
        let mut dismiss = Vec::new();
        for n in self.shown() {
            let (fill, label) = match n.severity {
                Severity::Error => (ui.visuals().error_fg_color, "Error"),
                Severity::Warning => (ui.visuals().warn_fg_color, "Warning"),
                Severity::Info => (ui.visuals().weak_text_color(), "Note"),
            };
            egui::Frame::group(ui.style())
                .stroke(egui::Stroke::new(1.0, fill))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(fill, label);
                        ui.label(egui::RichText::new(&n.what).strong());
                        if !n.impact.is_empty() {
                            ui.label(&n.impact);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .small_button("Dismiss")
                                .on_hover_text("Dismiss")
                                .clicked()
                            {
                                dismiss.push(n.kind.clone());
                            }
                            if ui
                                .small_button("Copy")
                                .on_hover_text("Copy what this says and the fix")
                                .clicked()
                            {
                                ui.ctx().copy_text(n.copy_text());
                            }
                        });
                    });
                    if !n.fix.is_empty() {
                        for line in n.fix.lines() {
                            ui.monospace(line.trim());
                        }
                    }
                });
        }
        for k in dismiss {
            self.dismiss(&k);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kind_shows_once_stays_dismissed_and_sorts_by_severity() {
        let mut n = Notices::default();
        n.push(Notice::new(NoticeKind::NoAudio, Severity::Info, "no audio"));
        n.push(Notice::new(
            NoticeKind::CpuAdapter,
            Severity::Warning,
            "cpu",
        ));
        n.push(Notice::new(
            NoticeKind::NoAudio,
            Severity::Info,
            "no audio again",
        ));
        assert_eq!(n.all().len(), 2);
        assert_eq!(n.shown()[0].kind, NoticeKind::CpuAdapter);
        assert_eq!(n.get(&NoticeKind::NoAudio).unwrap().what, "no audio again");
        n.dismiss(&NoticeKind::NoAudio);
        n.push(Notice::new(
            NoticeKind::NoAudio,
            Severity::Info,
            "and again",
        ));
        assert_eq!(n.shown().len(), 1);
        n.retain(|k| *k != NoticeKind::NoAudio);
        assert!(n.get(&NoticeKind::NoAudio).is_none());
    }

    #[test]
    fn copy_text_has_the_fix_one_command_a_line() {
        let n = Notice::new(NoticeKind::CpuAdapter, Severity::Warning, "what")
            .impact("slow")
            .fix("sudo dnf install a\n   sudo dnf install b");
        assert_eq!(
            n.copy_text(),
            "what\nimpact: slow\nfix:\n  sudo dnf install a\n  sudo dnf install b\n"
        );
    }

    #[test]
    #[ignore = "M3.10 unit (a)"]
    fn a_superseded_notice_never_calls_a_guess_measured() {
        todo!()
    }

    #[test]
    #[ignore = "M3.10 unit (b)"]
    fn each_lock_field_has_words_of_its_own() {
        todo!()
    }

    #[test]
    fn a_dropped_slot_is_the_gpu_failing_once_none_is_spare() {
        let n = Notice::slot_dropped("out of memory", 3, 2);
        assert_eq!(
            (n.kind, n.severity, n.impact.as_str()),
            (
                NoticeKind::SlotDropped,
                Severity::Warning,
                "out of memory; playback goes on with 3 GPU slots"
            )
        );
        let n = Notice::slot_dropped("out of memory", 2, 2);
        assert_eq!(
            (n.kind, n.severity),
            (NoticeKind::GpuFailed, Severity::Error)
        );
        assert!(
            n.impact
                .contains("2 GPU slots are left for 2 streams, too few to seek or step"),
            "{}",
            n.impact
        );
    }
}
