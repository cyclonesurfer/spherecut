//! The Inspector's Caps section (M3 plan 18.3, D76's note of 2027-01-01):
//! for the nadir and the zenith, no cap, a fill or a PNG, its size and
//! soft edge, a fill's ring and a PNG's turn. A number shows in the
//! viewer as it changes, through the doc's `caps_preview`, and is one undo
//! step when its field lets go, as every Inspector number; a choice is one
//! step at once. A PNG is given by its whole path and read on a job, which
//! takes its fingerprint and decodes it as the loader does, so a file that
//! can't be drawn is refused here in the loader's words and never stored.

use std::path::{Path, PathBuf};

use spherecut_core::project::{Cap, CapMode, Caps, Edit, Fingerprint, MediaId, bounds, file};
use spherecut_render::caps::{Pole, fingerprint_patch};

use crate::app::AppState;
use crate::doc::Doc;
use crate::inspector::{Action, Field, Form};
use crate::jobs::{Job, Poll, Threads};

/// The section's heading, and what it says under the pointer.
pub const SECTION: &str = "Caps";
pub const SECTION_HINT: &str = "A disc over the point straight down or straight up that hides the \
                                tripod or mount: a fill from the picture around it, or a PNG";

/// The button that takes the path typed.
pub const USE_PNG: &str = "Use this PNG";

/// What a path that isn't whole is told.
pub const WHOLE_PATH: &str = "give the PNG's whole path, from /";

/// What a PNG's job that ended with no answer is told.
const LOOK_STOPPED: &str = "the PNG's reading stopped";

/// A new cap: 20° with a 2° edge, and a fill's ring 2° past it, the
/// numbers `set_caps`'s example gives agents.
pub const NEW: (f64, f64) = (20.0, 2.0);
pub const NEW_RING_DEG: f64 = 2.0;

/// How far out a fill's ring goes in the window, in degrees; a stored ring
/// past it still shows as it is.
const RING_DEG: (f64, f64) = (0.0, 30.0);

/// What a pole's cap is, as its menu has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    None,
    Fill,
    Png,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::None, Kind::Fill, Kind::Png];

    pub fn label(self) -> &'static str {
        match self {
            Kind::None => "No cap",
            Kind::Fill => "Fill",
            Kind::Png => "PNG",
        }
    }

    /// What `cap` is.
    pub fn of(cap: Option<&Cap>) -> Kind {
        match cap.map(|c| &c.mode) {
            None => Kind::None,
            Some(CapMode::Fill { .. }) => Kind::Fill,
            Some(CapMode::Patch { .. }) => Kind::Png,
        }
    }
}

/// One of a cap's numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapNumber {
    /// Its radius from the pole.
    Size,
    /// Its soft edge's width.
    Edge,
    /// How far past it a fill samples.
    Ring,
    /// How far a PNG is turned, clockwise as seen.
    Turn,
}

impl CapNumber {
    /// How far the number moves for a point dragged, in degrees.
    pub(crate) fn speed(self) -> f64 {
        match self {
            CapNumber::Edge | CapNumber::Ring => 0.05,
            CapNumber::Size => 0.1,
            CapNumber::Turn => 0.25,
        }
    }

    fn range(self) -> (f64, f64) {
        match self {
            CapNumber::Size => bounds::CAP_DEG,
            CapNumber::Edge => bounds::EDGE_DEG,
            CapNumber::Ring => RING_DEG,
            CapNumber::Turn => (-180.0, 180.0),
        }
    }

    /// The number in `cap`: none for a PNG's ring.
    pub fn of(self, cap: &Cap) -> Option<f64> {
        match (self, &cap.mode) {
            (CapNumber::Size, _) => Some(cap.cap_deg),
            (CapNumber::Edge, _) => Some(cap.edge_deg),
            (CapNumber::Turn, _) => Some(cap.rotation_deg),
            (CapNumber::Ring, CapMode::Fill { ring_deg }) => Some(*ring_deg),
            (CapNumber::Ring, CapMode::Patch { .. }) => None,
        }
    }

    fn set(self, cap: &mut Cap, v: f64) {
        match (self, &mut cap.mode) {
            (CapNumber::Size, _) => cap.cap_deg = v,
            (CapNumber::Edge, _) => cap.edge_deg = v,
            (CapNumber::Turn, _) => cap.rotation_deg = v,
            (CapNumber::Ring, CapMode::Fill { ring_deg }) => *ring_deg = v,
            (CapNumber::Ring, CapMode::Patch { .. }) => {}
        }
    }
}

/// "Nadir" or "Zenith", a pole's menu's label.
pub fn title(pole: Pole) -> &'static str {
    match pole {
        Pole::Nadir => "Nadir",
        Pole::Zenith => "Zenith",
    }
}

/// A number's label and its undo step's.
pub fn label(pole: Pole, n: CapNumber) -> &'static str {
    match (pole, n) {
        (Pole::Nadir, CapNumber::Size) => "Nadir size",
        (Pole::Nadir, CapNumber::Edge) => "Nadir edge",
        (Pole::Nadir, CapNumber::Ring) => "Nadir ring",
        (Pole::Nadir, CapNumber::Turn) => "Nadir turn",
        (Pole::Zenith, CapNumber::Size) => "Zenith size",
        (Pole::Zenith, CapNumber::Edge) => "Zenith edge",
        (Pole::Zenith, CapNumber::Ring) => "Zenith ring",
        (Pole::Zenith, CapNumber::Turn) => "Zenith turn",
    }
}

/// The path field's label, and a PNG's step's.
pub fn png_label(pole: Pole) -> &'static str {
    match pole {
        Pole::Nadir => "Nadir PNG",
        Pole::Zenith => "Zenith PNG",
    }
}

/// A choice of the menu's undo step.
pub fn step(pole: Pole, kind: Kind) -> &'static str {
    match (pole, kind) {
        (Pole::Nadir, Kind::None) => "Remove the nadir cap",
        (Pole::Nadir, Kind::Fill) => "Nadir fill",
        (Pole::Zenith, Kind::None) => "Remove the zenith cap",
        (Pole::Zenith, Kind::Fill) => "Zenith fill",
        (pole, Kind::Png) => png_label(pole),
    }
}

/// A PNG's path being given for a pole.
#[derive(Debug, Default)]
struct Entry {
    /// The path typed; none shows the stored one.
    text: Option<String>,
    /// "PNG" was chosen for a pole that has none yet.
    wanted: bool,
    /// Why the last path can't be used.
    refused: Option<String>,
}

/// A PNG's reading under way, and what it was asked for.
#[derive(Debug)]
struct Look {
    generation: u64,
    media: MediaId,
    path: PathBuf,
    job: Job<Result<Fingerprint, String>>,
}

/// The section's own state: each pole's path being given and its job
/// under way.
#[derive(Debug, Default)]
pub struct CapEntries {
    poles: [Entry; 2],
    looks: [Option<Look>; 2],
}

fn slot(pole: Pole) -> usize {
    match pole {
        Pole::Nadir => 0,
        Pole::Zenith => 1,
    }
}

impl CapEntries {
    /// The project let go: what was typed dropped, and the job under way's
    /// thread kept for the join at exit.
    pub(crate) fn let_go(&mut self, threads: &mut Threads) {
        for look in self.looks.iter_mut().filter_map(Option::take) {
            threads.keep(look.job);
        }
        self.poles = Default::default();
    }
}

/// Whether a PNG is being read: the idle window asks for a pass while one
/// is, so that its answer is polled.
pub fn pending(s: &AppState) -> bool {
    s.reframe.cap_entries.looks.iter().any(Option::is_some)
}

/// What the section asks for besides the form's own actions.
pub(crate) enum Ask {
    /// "PNG" chosen for a pole without one, or taken back.
    Want(Pole, bool),
    Typed(Pole, String),
    Use(Pole, String),
}

/// `caps` with `pole`'s cap replaced.
fn with(caps: &Caps, pole: Pole, cap: Option<Cap>) -> Caps {
    let mut caps = caps.clone();
    let cap = cap.map(Box::new);
    match pole {
        Pole::Nadir => caps.nadir = cap,
        Pole::Zenith => caps.zenith = cap,
    }
    caps
}

/// `old`'s numbers under `mode`, or a new cap's.
fn with_mode(old: Option<&Cap>, mode: CapMode) -> Cap {
    match old {
        Some(c) => Cap { mode, ..c.clone() },
        None => Cap {
            mode,
            cap_deg: NEW.0,
            edge_deg: NEW.1,
            rotation_deg: 0.0,
        },
    }
}

/// The open media's `set_caps`, none where it changes nothing.
fn set(d: &Doc, caps: Caps) -> Vec<Edit> {
    match d.media() {
        Some(m) if m.caps != caps => vec![Edit::SetCaps { media: m.id, caps }],
        _ => Vec::new(),
    }
}

/// The open media's caps with `pole`'s number `n` at `v`; none without
/// that cap.
fn turned(d: &Doc, pole: Pole, n: CapNumber, v: f64) -> Option<Caps> {
    let caps = &d.media()?.caps;
    let mut cap = pole.of(caps)?.clone();
    n.set(&mut cap, v);
    Some(with(caps, pole, Some(cap)))
}

/// The section, and what it asks for.
pub(crate) fn section(
    ui: &mut egui::Ui,
    form: &mut Form<'_>,
    entries: &CapEntries,
    asks: &mut Vec<Ask>,
) {
    let doc = form.doc;
    let Some(media) = doc.media() else { return };
    ui.strong(SECTION).on_hover_text(SECTION_HINT);
    for pole in Pole::ALL {
        let cap = pole.of(&media.caps);
        let entry = &entries.poles[slot(pole)];
        let stored = Kind::of(cap);
        let shown = if entry.wanted { Kind::Png } else { stored };
        egui::Grid::new(("inspector-caps", pole.name()))
            .num_columns(2)
            .show(ui, |ui| {
                let l = ui.label(title(pole));
                egui::ComboBox::from_id_salt(("inspector-cap", pole.name()))
                    .selected_text(shown.label())
                    .show_ui(ui, |ui| {
                        for k in Kind::ALL {
                            if ui.selectable_label(k == shown, k.label()).clicked() && k != shown {
                                choose(form, asks, pole, cap, stored, k);
                            }
                        }
                    })
                    .response
                    .labelled_by(l.id);
                ui.end_row();
                let Some(cap) = cap else { return };
                let third = match stored {
                    Kind::Png => CapNumber::Turn,
                    _ => CapNumber::Ring,
                };
                for n in [CapNumber::Size, CapNumber::Edge, third] {
                    let Some(v) = n.of(cap) else { continue };
                    let (lo, hi) = n.range();
                    form.number(
                        ui,
                        label(pole, n),
                        Field::Cap(pole, n),
                        v,
                        true,
                        // A number an agent or the file set past the
                        // window's range is shown, never pulled into it.
                        lo.min(v)..=hi.max(v),
                        "°",
                        &move |d, v| {
                            let caps = turned(d, pole, n, v);
                            (label(pole, n), caps.map_or_else(Vec::new, |c| set(d, c)))
                        },
                        &move |d, v| turned(d, pole, n, v).map(|c| Action::Caps(Some(c))),
                    );
                }
            });
        if shown == Kind::Png {
            png_row(ui, asks, pole, cap, entry, reading(entries, pole));
        }
    }
}

/// Whether `pole`'s PNG is being read.
fn reading(entries: &CapEntries, pole: Pole) -> bool {
    entries.looks[slot(pole)].is_some()
}

/// The menu's choice `k` of `pole`, whose cap is `cap`.
fn choose(
    form: &mut Form<'_>,
    asks: &mut Vec<Ask>,
    pole: Pole,
    cap: Option<&Cap>,
    stored: Kind,
    k: Kind,
) {
    asks.push(Ask::Want(pole, k == Kind::Png && stored != Kind::Png));
    let Some(media) = form.doc.media() else {
        return;
    };
    let caps = match k {
        // Stored once the PNG is read.
        Kind::Png => return,
        k if k == stored => return,
        Kind::None => with(&media.caps, pole, None),
        Kind::Fill => with(
            &media.caps,
            pole,
            Some(with_mode(
                cap,
                CapMode::Fill {
                    ring_deg: NEW_RING_DEG,
                },
            )),
        ),
    };
    form.actions
        .push(Action::Edit(step(pole, k), set(form.doc, caps)));
}

/// The PNG's path, the button that takes it, and why the last one wasn't.
fn png_row(
    ui: &mut egui::Ui,
    asks: &mut Vec<Ask>,
    pole: Pole,
    cap: Option<&Cap>,
    entry: &Entry,
    reading: bool,
) {
    let stored = match cap.map(|c| &c.mode) {
        Some(CapMode::Patch { path, .. }) => path.display().to_string(),
        _ => String::new(),
    };
    let mut text = entry.text.clone().unwrap_or(stored);
    let l = ui.label(png_label(pole));
    let r = ui
        .add(
            egui::TextEdit::singleline(&mut text)
                .hint_text("/home/you/logo.png")
                .desired_width(f32::INFINITY),
        )
        .labelled_by(l.id);
    if r.changed() {
        asks.push(Ask::Typed(pole, text.clone()));
    }
    let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    // The stored path too: a PNG changed since is taken again as it now is.
    let can = !reading && !text.trim().is_empty();
    ui.horizontal(|ui| {
        let pressed = ui.add_enabled(can, egui::Button::new(USE_PNG)).clicked();
        if can && (pressed || entered) {
            asks.push(Ask::Use(pole, text.trim().to_owned()));
        }
        if reading {
            ui.spinner();
        }
    });
    if let Some(why) = &entry.refused {
        ui.colored_label(ui.visuals().warn_fg_color, why);
    }
}

/// What the section asked for, done.
pub(crate) fn apply(s: &mut AppState, asks: Vec<Ask>) {
    for ask in asks {
        match ask {
            Ask::Want(pole, wanted) => {
                s.reframe.cap_entries.poles[slot(pole)] = Entry {
                    wanted,
                    ..Entry::default()
                };
                drop_look(s, pole);
            }
            Ask::Typed(pole, text) => {
                let e = &mut s.reframe.cap_entries.poles[slot(pole)];
                e.text = Some(text);
                e.refused = None;
                // What is typed now isn't what is being read.
                drop_look(s, pole);
            }
            Ask::Use(pole, text) => use_png(s, pole, Path::new(&text)),
        }
    }
}

/// `pole`'s reading under way given up, its thread kept for the exit.
fn drop_look(s: &mut AppState, pole: Pole) {
    if let Some(look) = s.reframe.cap_entries.looks[slot(pole)].take() {
        s.reframe.keep_thread(look.job);
    }
}

/// Every reading given up, by an undo or a redo: what was asked for before
/// it isn't added after it, which would drop the steps to redo. The paths
/// stay typed, to be used again.
pub(crate) fn drop_looks(s: &mut AppState) {
    for pole in Pole::ALL {
        drop_look(s, pole);
    }
}

/// The PNG at `path` read on a job, to be `pole`'s: a path that isn't
/// whole is refused at once.
fn use_png(s: &mut AppState, pole: Pole, path: &Path) {
    let generation = s.reframe.generation();
    let Some(media) = s.reframe.doc.as_ref().and_then(Doc::media).map(|m| m.id) else {
        return;
    };
    let entry = &mut s.reframe.cap_entries.poles[slot(pole)];
    entry.refused = None;
    if !path.is_absolute() {
        entry.refused = Some(WHOLE_PATH.to_owned());
        return;
    }
    let path = file::lexical(path);
    let at = path.clone();
    let job = Job::spawn("cap PNG", move || {
        fingerprint_patch(&at).map_err(|e| e.to_string())
    });
    let look = Look {
        generation,
        media,
        path,
        job,
    };
    if let Some(old) = s.reframe.cap_entries.looks[slot(pole)].replace(look) {
        s.reframe.keep_thread(old.job);
    }
}

/// Whether another change is under way, a number held or a drag, which
/// holds an answer: its step would end that change's preview, or the drag.
fn changing(s: &AppState) -> bool {
    s.dragging() || s.reframe.inspector.editing.is_some() || s.reframe.stitch.editing.is_some()
}

/// Each pole's reading polled: read, the PNG is the pole's cap in one
/// step, with the numbers the pole's cap had; refused, the words stay
/// under its path. An answer for another project or media is dropped, and
/// one that comes during another change waits for its end ([`changing`]).
/// Called by `reframe_tick`, before the caps are followed. Never waits.
pub(crate) fn tick(s: &mut AppState) {
    if changing(s) {
        return;
    }
    for pole in Pole::ALL {
        take_look(s, pole);
    }
}

/// `pole`'s reading, if it has ended.
fn take_look(s: &mut AppState, pole: Pole) {
    let Some(look) = s.reframe.cap_entries.looks[slot(pole)].take() else {
        return;
    };
    let read = match look.job.poll() {
        Poll::Pending => {
            s.reframe.cap_entries.looks[slot(pole)] = Some(look);
            return;
        }
        Poll::Done(read) => read,
        Poll::Lost => Err(LOOK_STOPPED.to_owned()),
    };
    let Look {
        generation,
        media,
        path,
        job,
    } = look;
    s.reframe.keep_thread(job);
    let Some(doc) = s.reframe.doc.as_ref() else {
        return;
    };
    let Some(now) = doc.media().filter(|m| m.id == media) else {
        return;
    };
    if s.reframe.generation() != generation {
        return;
    }
    match read {
        Ok(fingerprint) => {
            let mode = CapMode::Patch { path, fingerprint };
            let caps = with(&now.caps, pole, Some(with_mode(pole.of(&now.caps), mode)));
            let edits = set(doc, caps);
            s.reframe.cap_entries.poles[slot(pole)] = Entry::default();
            s.edit(png_label(pole), &edits);
        }
        Err(why) => {
            s.reframe.cap_entries.poles[slot(pole)].refused = Some(format!("Not used: {why}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use spherecut_core::project::Fingerprint;
    use spherecut_testkit::control::must_fail;

    use super::*;
    use crate::caps::tests::{app_with, fill, media, patch_file, set};
    use crate::inspector::Editing;

    fn stored(s: &AppState) -> Caps {
        s.reframe
            .doc
            .as_ref()
            .and_then(Doc::media)
            .unwrap()
            .caps
            .clone()
    }

    fn redo(s: &AppState) -> Option<String> {
        s.reframe.doc.as_ref().unwrap().redo_label()
    }

    fn fingerprint() -> Fingerprint {
        Fingerprint {
            bytes: 7,
            head: "0000000000000007".into(),
        }
    }

    /// A reading of `/b/<pole>.png` for `pole` planted under way, its
    /// answer to come on the sender.
    fn plant(s: &mut AppState, pole: Pole) -> mpsc::Sender<Result<Fingerprint, String>> {
        let (tx, rx) = mpsc::channel();
        let look = Look {
            generation: s.reframe.generation(),
            media: media(s),
            path: format!("/b/{}.png", pole.name()).into(),
            job: Job::from_receiver(rx),
        };
        s.reframe.cap_entries.looks[slot(pole)] = Some(look);
        tx
    }

    /// Whether `pole`'s cap is the PNG that [`plant`] reads.
    fn has_png(s: &AppState, pole: Pole) -> Result<(), String> {
        let caps = stored(s);
        match pole.of(&caps).map(|c| &c.mode) {
            Some(CapMode::Patch { path, .. })
                if path.as_path() == Path::new(&format!("/b/{}.png", pole.name())) =>
            {
                Ok(())
            }
            other => Err(format!("{}: {other:?}", pole.name())),
        }
    }

    /// Another path typed while a PNG is read: its answer stores nothing
    /// and the words typed stay. Control: what is typed for the zenith
    /// leaves the nadir's reading, which is stored.
    #[test]
    fn a_path_typed_while_a_png_is_read_gives_the_reading_up() {
        let run = |typed_for: Pole| {
            let mut app = app_with(&fill(2.0));
            let s = &mut app.state;
            let answer = plant(s, Pole::Nadir);
            apply(s, vec![Ask::Typed(typed_for, "/b/other".into())]);
            let _ = answer.send(Ok(fingerprint()));
            tick(s);
            let text = s.reframe.cap_entries.poles[slot(typed_for)].text.clone();
            assert_eq!(text.as_deref(), Some("/b/other"));
            has_png(s, Pole::Nadir)
        };
        must_fail("the nadir's own path typed over", run(Pole::Nadir));
        run(Pole::Zenith).unwrap();
    }

    /// Both poles' PNGs read at once are both stored, a step each.
    #[test]
    fn both_poles_pngs_are_read_at_once() {
        let (path, fingerprint) = patch_file("both.png");
        let mut app = app_with(&fill(2.0));
        let s = &mut app.state;
        let text = path.display().to_string();
        let uses = Pole::ALL.map(|pole| Ask::Use(pole, text.clone()));
        apply(s, uses.into());
        let began = Instant::now();
        while pending(s) {
            assert!(began.elapsed() < Duration::from_secs(20), "the readings");
            std::thread::yield_now();
            tick(s);
        }
        let caps = stored(s);
        for pole in Pole::ALL {
            let want = CapMode::Patch {
                path: path.clone(),
                fingerprint: fingerprint.clone(),
            };
            assert_eq!(pole.of(&caps).map(|c| &c.mode), Some(&want), "{pole:?}");
        }
        // A step each, in the order the two ended in.
        let mut steps = Pole::ALL.map(|_| {
            let label = s.reframe.doc.as_ref().unwrap().undo_label();
            s.undo();
            label.unwrap_or_default()
        });
        steps.sort();
        assert_eq!(steps, Pole::ALL.map(png_label));
        assert_eq!(stored(s), fill(2.0));
    }

    /// An undo while a PNG is read gives the reading up, so the step it
    /// undid can be redone. Control: with no undo the PNG is stored.
    #[test]
    fn an_undo_while_a_png_is_read_keeps_the_redo() {
        let run = |undo: bool| {
            let mut app = app_with(&fill(2.0));
            let s = &mut app.state;
            set(s, &fill(3.0));
            let answer = plant(s, Pole::Nadir);
            if undo {
                s.undo();
                assert!(redo(s).is_some());
            }
            let _ = answer.send(Ok(fingerprint()));
            tick(s);
            assert_eq!(redo(s).is_some(), undo);
            has_png(s, Pole::Nadir)
        };
        must_fail("the reading given up", run(true));
        run(false).unwrap();
    }

    /// A PNG read while a number is held waits for the hand to let go:
    /// its step would end the number's preview.
    #[test]
    fn a_png_read_while_a_number_is_held_waits() {
        let mut app = app_with(&fill(2.0));
        let s = &mut app.state;
        let answer = plant(s, Pole::Nadir);
        answer.send(Ok(fingerprint())).unwrap();
        s.reframe.inspector.editing = Some(Editing {
            field: Field::Cap(Pole::Nadir, CapNumber::Size),
            value: 30.0,
        });
        tick(s);
        must_fail("the PNG while a number is held", has_png(s, Pole::Nadir));
        assert!(pending(s));
        s.reframe.inspector.editing = None;
        tick(s);
        has_png(s, Pole::Nadir).unwrap();
        assert!(!pending(s));
    }
}
