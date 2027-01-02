//! The notice banners (M1 plan section 7.8): a stack under the menu bar,
//! one per kind, each dismissible, with the commands that fix it and a
//! button that copies them, and since M3.10 (D70) for some kinds a button
//! that makes the fix as one edit (`StitchIt`'s "Stitch it",
//! `GeometrySuperseded`'s "Use it"), and since M3.16 `Profile`'s "Undo",
//! which takes a new project's default stitch profile back.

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
    /// A stitch profile applied, the camera's default a new project
    /// opened with, or a profile job's error (M3 plan 17): one notice for
    /// all, put up only through `crate::profile::push_profile_notice`.
    Profile,
    /// A master's LRV that doesn't play in its place: not verified as its
    /// copy, unfit, or failed to open, and, when the proxies were just
    /// turned on, none or not beside it (M3 plan 15, `crate::proxy`).
    ProxyMissing,
    /// A media's cap patch that can't be drawn: missing, changed, too
    /// large or not a PNG (M3 plan 18.3, `crate::caps`); that pole drawn
    /// as the camera saw it.
    CapPatch,
    /// A clip's motion that can't stabilise it (M4 design 5.1): the
    /// stabiliser's, taken down when its block is Off or stabilised.
    Motion,
    /// Sync's refusal (M4 design 5.3), which no stabiliser's job takes
    /// down.
    Sync,
    /// A copy of the open project's unsaved changes that failed (M5.8,
    /// D129), up until one succeeds.
    Autosave,
    /// A copy beside the open project's file that isn't offered: another
    /// project's, or one this build can't read (D129).
    AutosaveLeft,
    /// Untitled projects' unsaved work a crash left, or one that can't be
    /// recovered (D129).
    Recover,
    /// A media relinked to another copy of its video (D129).
    Relink,
}

/// Why the Lenses notice's lenses aren't stitched: a file whose report
/// names no camera's lenses.
pub(crate) const LENSES_NO_CAMERA: &str =
    "the file names no camera whose lenses Spherecut stitches";
/// A project whose media is a picture of its own, not a camera's source.
pub(crate) const LENSES_EQUIRECT: &str =
    "the project treats the file as one picture, not a camera's";
/// A project whose media is a camera's two EAC tracks (the GoPro MAX),
/// which the window doesn't stitch.
pub(crate) const LENSES_EAC_PAIR: &str =
    "the project's source is a camera's two EAC tracks, which the window doesn't stitch";
/// A project whose camera source names other streams than these, in
/// any order.
pub(crate) const LENSES_OTHER_TRACKS: &str =
    "they aren't the streams the project's camera source names";
/// A camera's file with no calibration a stitch reads, or one refused.
pub(crate) const LENSES_NO_CALIBRATION: &str =
    "without a calibration a stitch takes, they aren't stitched";
/// A camera the built-in table doesn't stitch.
pub(crate) const LENSES_UNSTITCHABLE: &str =
    "the table of cameras doesn't stitch this camera's files";
/// A rig the builder or the packer refused.
pub(crate) const LENSES_RIG: &str = "the rig they would be stitched through can't be built";
/// An Insta360 LRV opened alone (M3 plan 15, D80): shown flat, both
/// halves of its one picture, and no project made. Public, as the
/// window's test reads it.
pub const LENSES_PROXY: &str =
    "an LRV: a recording's low-resolution copy, its two lenses side by side";

/// The label of the button that takes the built-in table's geometry
/// (M3 plan 11.4's "Use it?").
pub const USE_IT: &str = "Use it";

/// The label of the button that plays a verified LRV in its master's
/// place, on the fallback's notice (M3 plan 9's offer).
pub const PLAY_LRV: &str = "Play the LRV";

/// The label of the button that opens an LRV's master, on the Lenses
/// notice of an LRV opened alone (M3 plan 15).
pub const OPEN_MASTER: &str = "Open the master";
/// The button of the notice for unsaved work a crash left.
pub const RECOVER_LIST: &str = "Recover…";

/// What a notice's button asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeAction {
    /// "Stitch it": the media made a camera's stitched pair.
    StitchIt,
    /// "Treat as equirect": a project made of a file its metadata tags
    /// with another projection, as one equirect picture (M3 plan 18.2).
    TreatAsEquirect,
    /// The built-in table's geometry taken (M3 plan 11.4).
    UseTableGeometry,
    /// A new project's default stitch profile undone while its step is on
    /// top (M3 plan 17).
    UndoProfile,
    /// The proxies setting turned on, so that a verified LRV plays in its
    /// master's place (M3 plan 9's offer, plan 15).
    PlayProxy,
    /// An LRV opened alone: its master opened in its place (M3 plan 15).
    OpenMaster,
    /// The Recover window opened, listing the untitled projects' unsaved
    /// work a crash left (D129).
    Recover,
    /// The Relink window opened for the media whose file is missing
    /// (D129).
    Relink(spherecut_core::project::MediaId),
    /// The copy beside the open project that wasn't its own, kept aside,
    /// opened as an untitled project (D129).
    OpenKept,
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
    pub(crate) fn lenses(count: usize, why: &str) -> Notice {
        Notice::new(
            NoticeKind::Lenses,
            Severity::Info,
            format!("A camera's raw file: its {count} lenses side by side"),
        )
        .impact(why)
    }

    /// A camera's LRV opened alone, shown flat as its two lenses side by
    /// side (M3 plan 15, D80), and `why`: [`Notice::lenses`]' kind and
    /// severity, headed as an LRV, not as the camera's raw file (the M3.14
    /// fix round's L16).
    pub(crate) fn lrv_lenses(why: &str) -> Notice {
        Notice::new(
            NoticeKind::Lenses,
            Severity::Info,
            "A camera's LRV: its two lenses side by side",
        )
        .impact(why)
    }

    /// 13.5's "geometry provisional", once a media, with the geometry's
    /// `evidence` as the source holds it: a note, since the pair stitches
    /// through it all the same.
    pub fn geometry_provisional(evidence: &str) -> Notice {
        Notice::new(
            NoticeKind::GeometryProvisional,
            Severity::Info,
            "The lens geometry is provisional",
        )
        .impact(evidence)
    }

    /// 11.4's notice: the built-in table has since replaced the stored
    /// provisional geometry, as `s` says, with a button that takes it
    /// ([`NoticeAction::UseTableGeometry`]). A settled entry has since
    /// been measured; a provisional one is a different guess, never a
    /// newer or a measured one (M3 plan amendment 9).
    ///
    /// A settled entry's is 11.4's sentence, with the table's evidence in
    /// its brackets; a provisional one's says the table holds a different
    /// guess, with its evidence, in words that call it neither measured
    /// nor newer, since the table keeps no order of its guesses.
    pub fn superseded(s: &spherecut_media::project::Superseded) -> Notice {
        use spherecut_sphere::rig::Status;
        let what = match s.status {
            Status::Settled => format!(
                "This clip's lens geometry was a guess when it was added; it has since been \
                 measured ({}). Use it?",
                s.evidence
            ),
            Status::Provisional | Status::Fitted | Status::User => format!(
                "This clip's lens geometry was a guess when it was added; the built-in table of \
                 cameras holds a different guess ({}). Use it?",
                s.evidence
            ),
        };
        Notice::new(NoticeKind::GeometrySuperseded, Severity::Info, what)
            .action(NoticeAction::UseTableGeometry)
    }

    /// "Stitch it", with its button ([`NoticeAction::StitchIt`]), for a
    /// camera's media made before M3 as equirect (M3 plan 13.5), or one
    /// the user treated as equirect.
    pub fn stitch_it() -> Notice {
        Notice::new(
            NoticeKind::StitchIt,
            Severity::Info,
            "The camera's lenses can be stitched",
        )
        .impact(
            "the project treats its file as one picture; Stitch it gives the media the camera's \
             source, one undo step",
        )
        .action(NoticeAction::StitchIt)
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
    /// failed member's "open" among them), each in words of its own
    /// (`lock_words`): its streams show unlocked, as raw lenses (M3
    /// plan amendment 6). A warning, never an error: the file plays.
    pub fn lock_refused(field: &str) -> Notice {
        Notice::new(
            NoticeKind::LockRefused,
            Severity::Warning,
            "The lenses can't be played as pairs",
        )
        .impact(format!("{}; shown as its lenses", lock_words(field)))
    }

    /// A locked pair's `lens` has `frames` fewer frames than the other,
    /// so the pair ends at its last: said once, and only when both
    /// lenses' frame counts are known (M3 plan amendment 6). `lens` is
    /// "Track 1" while the window has no rig to name its calibration
    /// block, and once it has, the block's letter with the track: "Lens
    /// A, track 1" under the X5 row's Reversed binding, which gives block
    /// 0 track 1, and "Lens B, track 1" after Swap lenses. A note: the
    /// pair plays.
    pub fn lens_short(lens: &str, frames: u64) -> Notice {
        Notice::new(
            NoticeKind::LensShort,
            Severity::Info,
            spherecut_export::warning::lens_short_words(lens, frames),
        )
        .impact("the pair ends at its last frame")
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

/// Why a pair's lock refused on `field`, the player's `LockRefused`
/// name (`playback::lock::field`'s, the slot floor's "slots" and a failed
/// member's "open" among them), in words of its own for each, without
/// what the window does about it: what [`Notice::lock_refused`] says, and
/// what `crate::proxy::failed_notice` says of an LRV whose group refused.
/// "slots" gives the advice the GPU's memory notice gives
/// ([`Notice::slot_dropped`]), in the same words, since the player keeps
/// its dead slots for the session. A name the player doesn't give gets
/// general words.
pub(crate) fn lock_words(field: &str) -> &'static str {
    use spherecut_playback::lock::field as f;
    match field {
        f::TIMING => {
            "a lens's track has no timing tables to compare, as in any file but an MP4 or a MOV \
             and in a fragmented MP4, or its tables couldn't be read"
        }
        f::TIME_BASE => "the lenses' tracks count time in different units",
        f::START => "the lenses' first frames aren't at the same time",
        f::RATE => "the lenses' frame rates differ, or one of them varies",
        f::SIZE => "the lenses' pictures differ in size",
        f::STTS => "the lenses' frames are timed differently",
        f::STSS => "the lenses' keyframes fall on different frames",
        f::OPEN => "a lens couldn't be opened, or failed before its first frame",
        f::SLOTS => {
            "the GPU's memory ran short of the frames a pair needs, and every later pair this \
             session opens the same way: close programs using the GPU and restart Spherecut"
        }
        _ => "the player found the two lenses unlike each other",
    }
}

/// How many refusals one notice lists, the newest first
/// ([`Notices::refuse`]).
pub const REFUSALS: usize = 4;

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

    /// Show `notice`, a refusal of something asked, never dismissed
    /// whatever became of the last of its kind: in place of the one of its
    /// kind up, whose words stay under its own ("Also: …" for one that
    /// refused something else, the last [`REFUSALS`] in all), so that
    /// refusals that come together (files dropped together, say) are all
    /// read (the M5.6 review's tenth finding). A dismissed one's words
    /// go with it.
    pub fn refuse(&mut self, mut notice: Notice) {
        let Some(old) = self.items.iter_mut().find(|n| n.kind == notice.kind) else {
            self.items.push(notice);
            return;
        };
        if !old.dismissed {
            let mut lines = old.impact.lines();
            let first = lines.next().unwrap_or_default();
            let mut earlier = Vec::new();
            if old.what != notice.what {
                earlier.push(if first.is_empty() {
                    format!("Also: {}", old.what)
                } else {
                    format!("Also: {} ({first})", old.what)
                });
            }
            earlier.extend(lines.map(str::to_owned));
            earlier.truncate(REFUSALS - 1);
            for line in earlier {
                notice.impact.push('\n');
                notice.impact.push_str(&line);
            }
        }
        *old = notice;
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

    /// The button of the notice of `kind`, if one is up, set to ask for
    /// `action`, or taken away with none; the rest of the notice, its
    /// dismissal among it, kept as it is.
    pub fn set_action(&mut self, kind: &NoticeKind, action: Option<NoticeAction>) {
        if let Some(n) = self.items.iter_mut().find(|n| n.kind == *kind) {
            n.action = action;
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
    /// clipboard (eframe's `clipboard` feature). A notice with an action
    /// has one more button, beside Dismiss and Copy, labelled
    /// [`crate::source::STITCH_IT`], [`USE_IT`] or [`crate::profile::UNDO`];
    /// what the one clicked asks for is given back, for the caller to act
    /// on once the banners are drawn. A notice without one draws as it
    /// always has. The buttons sit at the banner's right and its words
    /// wrap in the width left of them, never under one (L17).
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<NoticeAction> {
        let mut dismiss = Vec::new();
        let mut asked = None;
        for n in self.shown() {
            let (fill, label) = match n.severity {
                Severity::Error => (ui.visuals().error_fg_color, "Error"),
                Severity::Warning => (ui.visuals().warn_fg_color, "Warning"),
                Severity::Info => (ui.visuals().weak_text_color(), "Note"),
            };
            // Four points above and below the words, not the group's six:
            // the row a banner's words can take now that they wrap beside
            // its buttons is paid for in the banners' margins, so that the
            // lock's notices still leave the viewer its 200 points at 960
            // by 600 (tests/stitch.rs).
            egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::symmetric(6, 4))
                .stroke(egui::Stroke::new(1.0, fill))
                .show(ui, |ui| {
                    // The buttons first, right to left from the banner's
                    // right edge, then the words wrapped in the width left
                    // beside them, so that no words run under a button
                    // (L17: laid out the other way round, the fallback's
                    // LRV offer ran under all three at 960 points).
                    ui.horizontal(|ui| {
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
                            if let Some(a) = n.action {
                                let label = match a {
                                    NoticeAction::StitchIt => crate::source::STITCH_IT,
                                    NoticeAction::TreatAsEquirect => {
                                        crate::source::TREAT_AS_EQUIRECT
                                    }
                                    NoticeAction::UseTableGeometry => USE_IT,
                                    NoticeAction::UndoProfile => crate::profile::UNDO,
                                    NoticeAction::PlayProxy => PLAY_LRV,
                                    NoticeAction::OpenMaster => OPEN_MASTER,
                                    NoticeAction::Recover => RECOVER_LIST,
                                    NoticeAction::Relink(_) => crate::relink::RELINK_ITEM,
                                    NoticeAction::OpenKept => crate::recover::OPEN_KEPT,
                                };
                                if ui.small_button(label).clicked() {
                                    asked = Some(a);
                                }
                            }
                            let words = egui::Layout::left_to_right(egui::Align::Center)
                                .with_main_wrap(true);
                            ui.with_layout(words, |ui| {
                                ui.colored_label(fill, label);
                                ui.label(egui::RichText::new(&n.what).strong());
                                if !n.impact.is_empty() {
                                    ui.label(&n.impact);
                                }
                            });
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
        asked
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

    /// Refusals that come together are all listed, the newest first and
    /// the last [`REFUSALS`] at most, one that says the same again
    /// replaces its own, and a refusal after a dismissed one is shown (the
    /// M5.6 review's tenth finding). Control: `push` shows only the last
    /// file, and a later refusal dismissed.
    #[test]
    fn refusals_together_are_all_listed_and_a_new_one_is_shown() {
        use spherecut_testkit::control::must_fail;

        let refusal = |name: &str| {
            Notice::new(
                NoticeKind::Edit,
                Severity::Warning,
                format!("Not added to the bin: {name}"),
            )
            .impact(format!("{name} can't be read"))
        };
        let names_all = |n: &Notices, names: &[&str]| -> Result<(), String> {
            let up = n.get(&NoticeKind::Edit).ok_or("no notice")?;
            let text = format!("{}\n{}", up.what, up.impact);
            match names.iter().find(|name| !text.contains(*name)) {
                Some(name) => Err(format!("{name} isn't in {text:?}")),
                None => Ok(()),
            }
        };
        let mut n = Notices::default();
        for name in ["a.mp4", "b.mp4", "c.mp4"] {
            n.refuse(refusal(name));
        }
        names_all(&n, &["a.mp4", "b.mp4", "c.mp4"]).unwrap();
        let up = n.get(&NoticeKind::Edit).unwrap();
        assert_eq!(up.what, "Not added to the bin: c.mp4");
        assert_eq!(up.impact.lines().count(), 3, "{:?}", up.impact);
        let mut pushed = Notices::default();
        for name in ["a.mp4", "b.mp4", "c.mp4"] {
            pushed.push(refusal(name));
        }
        must_fail("push's notice", names_all(&pushed, &["a.mp4", "b.mp4"]));
        // At most REFUSALS.
        for name in ["d.mp4", "e.mp4", "f.mp4"] {
            n.refuse(refusal(name));
        }
        let up = n.get(&NoticeKind::Edit).unwrap();
        assert_eq!(up.impact.lines().count(), REFUSALS);
        assert!(!up.impact.contains("b.mp4"), "{:?}", up.impact);
        // The same refusal again replaces its own.
        n.refuse(refusal("f.mp4"));
        assert_eq!(
            n.get(&NoticeKind::Edit).unwrap().impact.lines().count(),
            REFUSALS
        );
        // Dismissed, then refused again: shown, alone.
        n.dismiss(&NoticeKind::Edit);
        n.refuse(refusal("g.mp4"));
        assert_eq!(n.shown().len(), 1);
        assert_eq!(
            n.get(&NoticeKind::Edit).unwrap().impact,
            "g.mp4 can't be read"
        );
        pushed.dismiss(&NoticeKind::Edit);
        pushed.push(refusal("g.mp4"));
        must_fail(
            "push's refusal after a dismissal",
            if pushed.shown().is_empty() {
                Err("dismissed")
            } else {
                Ok(())
            },
        );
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

    /// Whether `text` says nothing of a measurement or of a newer guess,
    /// and carries `evidence`: amendment 9's words for a provisional
    /// entry.
    fn a_different_guess(text: &str, evidence: &str) -> Result<(), String> {
        let lower = text.to_lowercase();
        if let Some(w) = ["measured", "newer"]
            .into_iter()
            .find(|w| lower.contains(w))
        {
            return Err(format!("{text:?} says {w:?}"));
        }
        if !text.contains(evidence) {
            return Err(format!("{text:?} doesn't carry {evidence:?}"));
        }
        Ok(())
    }

    /// 11.4's notice says "measured" only of a settled entry (amendment
    /// 9): of a provisional one it says the table holds a different
    /// guess, with the table's evidence, and neither "measured" nor
    /// "newer"; both are of their own kind, with the button that takes
    /// the table's geometry. Each other constructor of the camera's
    /// notices gives its own kind, and only "Stitch it" carries a
    /// button. Control: the settled notice's text given to the
    /// provisional check.
    #[test]
    fn a_superseded_notice_never_calls_a_guess_measured() {
        use spherecut_media::project::Superseded;
        use spherecut_sphere::rig::Status;
        use spherecut_testkit::control::must_fail;

        let settled = Superseded {
            status: Status::Settled,
            evidence: "taken on calibrated takes of the test's own".into(),
        };
        let provisional = Superseded {
            status: Status::Provisional,
            evidence: "a guess of the test's own".into(),
        };
        let s = Notice::superseded(&settled);
        assert_eq!(
            s.what,
            "This clip's lens geometry was a guess when it was added; it has since been measured \
             (taken on calibrated takes of the test's own). Use it?"
        );
        let p = Notice::superseded(&provisional);
        a_different_guess(&p.copy_text(), &provisional.evidence).unwrap();
        for n in [&s, &p] {
            assert_eq!(
                (&n.kind, n.action),
                (
                    &NoticeKind::GeometrySuperseded,
                    Some(NoticeAction::UseTableGeometry)
                ),
                "{n:?}"
            );
        }

        let provisional_geometry = Notice::geometry_provisional("the stored evidence");
        assert_eq!(provisional_geometry.severity, Severity::Info);
        assert!(
            provisional_geometry
                .copy_text()
                .contains("the stored evidence"),
            "{provisional_geometry:?}"
        );
        let others = [
            Notice::stitch_it(),
            provisional_geometry,
            Notice::no_calibration(None),
            Notice::no_calibration(Some("a field of the test's own")),
            Notice::unstitchable("the table's words"),
            Notice::rig("a refusal of the test's own"),
            Notice::lenses(2, LENSES_RIG),
        ];
        let kinds: Vec<NoticeKind> = others.iter().map(|n| n.kind.clone()).collect();
        assert_eq!(
            kinds,
            [
                NoticeKind::StitchIt,
                NoticeKind::GeometryProvisional,
                NoticeKind::NoCalibration,
                NoticeKind::NoCalibration,
                NoticeKind::Unstitchable,
                NoticeKind::Rig,
                NoticeKind::Lenses,
            ]
        );
        let actions: Vec<Option<NoticeAction>> = others.iter().map(|n| n.action).collect();
        assert_eq!(
            actions,
            [
                Some(NoticeAction::StitchIt),
                None,
                None,
                None,
                None,
                None,
                None
            ]
        );

        // Control.
        must_fail(
            "the settled notice's words are a different guess's",
            a_different_guess(&s.copy_text(), &settled.evidence),
        );
    }

    /// Whether each of `table`'s names has words, its notice's whole
    /// text, that no other name of the table has.
    fn words_of_their_own(table: &[(&str, String)]) -> Result<(), String> {
        for (i, (name, text)) in table.iter().enumerate() {
            if let Some((other, _)) = table[i + 1..].iter().find(|(_, t)| t == text) {
                return Err(format!("{name:?} and {other:?} are both {text:?}"));
            }
        }
        Ok(())
    }

    /// Whether `text`, a "timing" refusal's words, names each case the
    /// player refuses on that field (its worker's `timing`): a file that
    /// isn't an MP4 or a MOV, a fragmented MP4, and tables that couldn't
    /// be read.
    fn names_every_timing_case(text: &str) -> Result<(), String> {
        let missing: Vec<&str> = ["MP4", "MOV", "fragmented", "couldn't be read"]
            .into_iter()
            .filter(|words| !text.contains(words))
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(format!("{text:?} doesn't say {missing:?}"))
        }
    }

    /// A refused lock's notice (M3 plan section 9 and amendment 6) has
    /// words of its own for each of `playback::lock::field`'s nine names,
    /// its whole text unlike any other's, each saying that the file shows
    /// as its lenses, none of them an error; "slots" names the GPU's
    /// memory and the session; "timing" names each case the player refuses
    /// on it, a fragmented MP4 and tables that couldn't be read among them
    /// (the M3.10 review's R32); a tenth name gets the general words,
    /// unlike the nine, and no panic. Controls: the same check on a table
    /// in which one name is given another's words, and the timing check
    /// on the words before R32, which name the container alone.
    #[test]
    fn each_lock_field_has_words_of_its_own() {
        use spherecut_playback::lock::field;
        use spherecut_testkit::control::must_fail;

        let tenth = "a name the player doesn't give";
        let mut table: Vec<(&str, String)> = field::ALL
            .iter()
            .chain([&tenth])
            .map(|f| (*f, Notice::lock_refused(f).copy_text()))
            .collect();
        words_of_their_own(&table).unwrap();
        for f in field::ALL.iter().chain([&tenth]) {
            let n = Notice::lock_refused(f);
            assert_eq!(n.kind, NoticeKind::LockRefused, "{f}");
            assert_ne!(n.severity, Severity::Error, "{f}");
            assert!(n.copy_text().contains("shown as its lenses"), "{f}: {n:?}");
        }
        let slots = Notice::lock_refused(field::SLOTS).copy_text();
        for words in ["GPU's memory", "session"] {
            assert!(slots.contains(words), "{slots:?} doesn't say {words:?}");
        }
        names_every_timing_case(&Notice::lock_refused(field::TIMING).copy_text()).unwrap();
        assert_eq!(
            Notice::lock_refused("another name of no field's"),
            Notice::lock_refused(tenth),
            "the general words name no field"
        );

        // Controls.
        table[2].1 = table[5].1.clone();
        must_fail(
            "a table with one name given another's words",
            words_of_their_own(&table),
        );
        must_fail(
            "the timing words that name the container alone",
            names_every_timing_case(
                "a lens's track has no timing tables to compare, as in any file but an MP4 or a MOV",
            ),
        );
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

    /// The window tests/proxy.rs draws, 960 x 600 points, which Pat's
    /// still 5-fallback-offer.png is of.
    const WINDOW: egui::Vec2 = egui::vec2(960.0, 600.0);

    /// The two banners of Pat's still 5 whose words ran under their
    /// buttons (L17), as the window raised them, each with its buttons'
    /// labels: the fallback with its LRV offer, and the CPU adapter's.
    fn still_5() -> [(Notice, Vec<&'static str>); 2] {
        let offer = crate::proxy::fallback_notice(
            0,
            "VA-API",
            "the test's device",
            Some("LRV_20261022_165829_01_008.lrv"),
        );
        let cpu = Notice::new(
            NoticeKind::CpuAdapter,
            Severity::Warning,
            "Rendering on a CPU adapter (llvmpipe (LLVM 20.1.2, 256 bits) (CPU, llvmpipe \
             Mesa 25.2.8-0ubuntu0.24.04.5 (LLVM 20.1.2)))",
        )
        .impact("playback will be slow")
        .fix(
            "Install your GPU's Vulkan driver: sudo dnf install mesa-vulkan-drivers   \
             (Fedora; Debian and Ubuntu: sudo apt install mesa-vulkan-drivers)",
        );
        [
            (offer, vec!["Dismiss", "Copy", PLAY_LRV]),
            (cpu, vec!["Dismiss", "Copy"]),
        ]
    }

    /// Whether the words of the one banner `draw` puts up for `n` (its
    /// what and its impact), in a top panel of a [`WINDOW`] as
    /// `SpherecutApp::ui` puts the banners, lie inside the window and
    /// clear of each of `buttons`, which lie inside it too.
    fn words_clear_of_buttons(
        n: &Notice,
        buttons: &[&str],
        mut draw: impl FnMut(&mut Notices, &mut egui::Ui),
    ) -> Result<(), String> {
        use egui_kittest::kittest::Queryable;
        let mut notices = Notices::default();
        notices.push(n.clone());
        let mut h = egui_kittest::Harness::builder()
            .with_size(WINDOW)
            .build_ui(|ui| {
                egui::Panel::top("notices").show(ui, |ui| draw(&mut notices, ui));
            });
        h.run();
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, WINDOW);
        for (part, words) in [("what", &n.what), ("impact", &n.impact)] {
            let w = h.get_by_label(words).rect();
            if !window.contains_rect(w) {
                return Err(format!("the {part} at {w:?}, out of the window"));
            }
            for label in buttons {
                let b = h.get_by_role_and_label(egui::Role::Button, label).rect();
                if !window.contains_rect(b) {
                    return Err(format!("{label} at {b:?}, out of the window"));
                }
                if w.intersects(b) {
                    return Err(format!("the {part} at {w:?} under {label} at {b:?}"));
                }
            }
        }
        Ok(())
    }

    /// HEAD's banners before L17, the control: the words first in a
    /// wrapping row, then the buttons right to left in what the row had
    /// left, over the words when it had too little.
    fn head_banners(notices: &mut Notices, ui: &mut egui::Ui) {
        for n in notices.shown() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(ui.visuals().warn_fg_color, "Warning");
                    ui.label(egui::RichText::new(&n.what).strong());
                    ui.label(&n.impact);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let _ = ui.small_button("Dismiss");
                        let _ = ui.small_button("Copy");
                        if n.action.is_some() {
                            let _ = ui.small_button(PLAY_LRV);
                        }
                    });
                });
            });
        }
    }

    /// A banner's words never run under its buttons at the window's 960
    /// points (L17): the fallback's LRV offer and the CPU adapter's
    /// impact, which Pat's still 5 shows cut off under "Play the LRV",
    /// Copy and Dismiss, are drawn clear of them. Control: HEAD's layout
    /// puts each under one.
    #[test]
    fn a_banners_words_are_clear_of_its_buttons() {
        use spherecut_testkit::control::must_fail;
        for (n, buttons) in still_5() {
            words_clear_of_buttons(&n, &buttons, |notices, ui| {
                notices.ui(ui);
            })
            .unwrap();
            let why = must_fail(
                "HEAD's layout",
                words_clear_of_buttons(&n, &buttons, head_banners),
            );
            eprintln!("{:?} at HEAD: {why}", n.kind);
        }
    }
}
