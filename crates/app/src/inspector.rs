//! The Inspector (M2 plan section 10.1): the view at the playhead in
//! numbers, editable on a key; the selected keys' time, ease and spin,
//! and what an orientation key aims at; the trim; the sequence's output,
//! a 360 output's front, and the rate; the look-at targets; and the
//! nadir and zenith caps (`crate::cap_controls`).
//!
//! A number being changed shows in the viewer as it changes, through the
//! project's preview (amendment 2 item 39), and becomes one undo step
//! when its field lets go: the drag ends, or the typing does.

use spherecut_core::project::{
    AnyValue, Edit, KeyId, Orient, Orientation, Output, Target, TargetId,
};
use spherecut_core::{FrameRate, Rounding, Time};
use spherecut_export::Preset;
use spherecut_media::backend::SeekMode;
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::perspective::{LensShape, MIN_HFOV_DEG, Morph, Projection};

use crate::app::AppState;
use crate::cap_controls;
use crate::doc::{self, Doc, Lane, MAX_FOV_DEG};
use crate::keymap::Action as KeyAction;
use crate::reframe::Look;
use crate::timeline::EASES;
use crate::transport::format_time;

/// The rates the sequence can be set to, besides its video's own.
pub const RATES: [FrameRate; 8] = [
    FrameRate::FPS_23_976,
    FrameRate::FPS_24,
    FrameRate::FPS_25,
    FrameRate::FPS_29_97,
    FrameRate::FPS_30,
    FrameRate::FPS_50,
    FrameRate::FPS_59_94,
    FrameRate::FPS_60,
];

const ANGLES: [&str; 3] = ["Yaw", "Pitch", "Roll"];

/// A number field of the Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// One of an orientation key's yaw, pitch and roll (0, 1, 2).
    Angle(KeyId, usize),
    /// An aim key's roll.
    AimRoll(KeyId),
    Fov(KeyId),
    Morph(KeyId),
    /// A key's frame.
    Frame(KeyId),
    Spin(KeyId),
    /// One of a 360 output's front's yaw, pitch and roll.
    Front(usize),
    /// One of a pole's cap's numbers (`crate::cap_controls`).
    Cap(spherecut_render::caps::Pole, crate::cap_controls::CapNumber),
    /// One of the Stitch pane's numbers (M3 plan 13.3), on a form of the
    /// pane's own.
    Stitch(crate::stitch::StitchField),
}

/// A number being changed, and its value so far.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Editing {
    pub field: Field,
    pub value: f64,
}

/// The Inspector's own state.
#[derive(Debug, Default)]
pub struct Inspector {
    pub editing: Option<Editing>,
    /// A target's name being changed.
    rename: Option<(TargetId, String)>,
    /// What a projection key that isn't a morph morphs to, once its
    /// morph is set above 0.
    morph_to: Option<Projection>,
}

pub(crate) enum Action {
    Edit(&'static str, Vec<Edit>),
    Editing(Option<Editing>),
    Preview(Option<spherecut_core::project::ViewAnim>),
    Front(Option<Orientation>),
    /// A tune being changed in the Stitch pane, for the doc's
    /// `tune_preview`, as `Preview` is a view's.
    Tune(Option<spherecut_sphere::rig::Tune>),
    /// The media's caps with a number being changed, for the doc's
    /// `caps_preview`.
    Caps(Option<spherecut_core::project::Caps>),
    Rename(Option<(TargetId, String)>),
    MorphTo(Projection),
    Seek(Time),
}

/// A field's value as an undo step: its label and edits.
pub(crate) type Commit = dyn Fn(&Doc, f64) -> (&'static str, Vec<Edit>);

/// What the fields draw and do, gathered while the project is borrowed.
pub(crate) struct Form<'a> {
    pub(crate) doc: &'a Doc,
    pub(crate) editing: Option<Editing>,
    /// The field being changed was drawn this frame.
    pub(crate) drawn: bool,
    pub(crate) actions: Vec<Action>,
}

impl Form<'_> {
    /// A number field labelled `label`, showing `value` (or the change
    /// under way), enabled or not. A change shows at once through
    /// `preview` and is kept by `commit` when the field lets go.
    #[expect(
        clippy::too_many_arguments,
        reason = "one field, its range and what it does"
    )]
    pub(crate) fn number(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        field: Field,
        value: f64,
        enabled: bool,
        range: std::ops::RangeInclusive<f64>,
        suffix: &str,
        commit: &Commit,
        preview: &dyn Fn(&Doc, f64) -> Option<Action>,
    ) {
        let l = ui.label(label);
        let mut v = self.shown(field, value);
        let decimals = if matches!(field, Field::Frame(_) | Field::Spin(_)) {
            0
        } else {
            3
        };
        let speed = match field {
            Field::Morph(_) => 0.005,
            Field::Frame(_) | Field::Spin(_) => 0.1,
            Field::Stitch(f) => stitch_speed(f),
            Field::Cap(_, n) => n.speed(),
            _ => 0.25,
        };
        let formatter = ui.style().number_formatter.clone();
        let r = ui
            .add_enabled(
                enabled,
                egui::DragValue::new(&mut v)
                    .range(range)
                    .speed(speed)
                    .suffix(suffix)
                    .max_decimals(decimals)
                    .custom_formatter(move |v, decimals| {
                        unsigned_zero(formatter.format(v, decimals))
                    }),
            )
            .labelled_by(l.id);
        ui.end_row();
        self.settle(
            field,
            v,
            r.changed(),
            r.dragged() || r.has_focus(),
            commit,
            preview,
        );
    }

    /// What a field shows: the change under way, if it is this field's,
    /// or `value`.
    pub(crate) fn shown(&self, field: Field, value: f64) -> f64 {
        self.editing
            .filter(|e| e.field == field)
            .map_or(value, |e| e.value)
    }

    /// What a field does once its widgets are drawn, [`Form::number`]'s
    /// or a field's that draws other widgets than one `DragValue` (the
    /// Stitch pane's distance, a slider and its metres): `v` is the value
    /// its widgets now hold, `changed` whether they changed it and
    /// `active` whether one is dragged or has the focus. A change becomes
    /// the field's change under way and shows through `preview` (a Stitch
    /// pane field's only while it is active); a change under way whose
    /// widgets are no longer active is kept by `commit`.
    pub(crate) fn settle(
        &mut self,
        field: Field,
        v: f64,
        changed: bool,
        active: bool,
        commit: &Commit,
        preview: &dyn Fn(&Doc, f64) -> Option<Action>,
    ) {
        let ours = self.editing.filter(|e| e.field == field);
        if ours.is_some() {
            self.drawn = true;
        }
        if changed {
            self.actions
                .push(Action::Editing(Some(Editing { field, value: v })));
            self.drawn = true;
            // A Stitch pane number previews its tune only while it is held
            // (dragged, or holding the focus): a value set in one go, as
            // AccessKit sets one, is recorded on the next pass with no rig
            // built for it between. The Inspector's own fields preview at
            // every change, as before.
            let previews = active || !matches!(field, Field::Stitch(_));
            if previews && let Some(a) = preview(self.doc, v) {
                self.actions.push(a);
            }
        } else if let Some(e) = ours
            && !active
        {
            self.commit(e, commit);
        }
    }

    pub(crate) fn commit(&mut self, e: Editing, commit: &Commit) {
        let (label, edits) = commit(self.doc, e.value);
        self.actions.push(Action::Editing(None));
        self.actions.push(Action::Preview(None));
        self.actions.push(Action::Front(None));
        self.actions.push(Action::Caps(None));
        self.actions.push(Action::Edit(label, edits));
    }
}

/// How far a Stitch pane number moves for a point dragged, in its own
/// unit: a hundredth of a degree for a lens's angles, a tenth of a canvas
/// pixel for its centre, a hundredth of a percent for its radius, a
/// tenth of a degree for its field of view and the seam's width, and a
/// hundredth of a metre for the distance; finer than the Inspector's
/// quarter, since a lens is tuned by fractions of a degree.
pub(crate) fn stitch_speed(f: crate::stitch::StitchField) -> f64 {
    use crate::stitch::StitchField as S;
    match f {
        S::Yaw(_) | S::Pitch(_) | S::Roll(_) => 0.01,
        S::CentreX(_) | S::CentreY(_) => 0.1,
        S::Radius(_) => 0.01,
        S::Fov(_) | S::SeamWidth => 0.1,
        S::Distance => 0.01,
    }
}

/// `text`, a number as egui's formatter writes it, without the sign of a
/// negative zero: "-0.00" as "0.00", "-0" as "0". A value that rounds to
/// zero reads as zero from whichever side the arithmetic left it: lens
/// B's pitch after an Alt drag up the seam, −1.8e-16°, read "-0.00°" in
/// the Stitch pane (M3.13's fix round, the pane rendered). Any other text
/// as it is.
pub(crate) fn unsigned_zero(text: String) -> String {
    match text.strip_prefix('-') {
        Some(rest) if !rest.is_empty() && rest.chars().all(|c| matches!(c, '0' | '.')) => {
            rest.to_owned()
        }
        _ => text,
    }
}

/// The Inspector pane.
pub fn inspector_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let t = s.frame_time();
    let centre = s.view.q;
    let look = s.reframe.look;
    let flat = s.reframe.flat_output().is_some();
    let ins = &s.reframe.inspector;
    let (editing, rename, morph_to) = (ins.editing, ins.rename.clone(), ins.morph_to);
    let (mut actions, mut asks) = (Vec::new(), Vec::new());
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let Some(doc) = s.reframe.doc.as_ref() else {
                ui.weak("No project: open a video or a project from the Files pane");
                return;
            };
            let mut form = Form {
                doc,
                editing,
                drawn: false,
                actions: Vec::new(),
            };
            ui.strong(format!("View at {}", format_time(t)));
            if flat {
                let key_view = s.settings.shortcuts.text(KeyAction::KeyView);
                view_section(ui, &mut form, t, look, morph_to, &key_view);
            } else {
                ui.weak("A 360 output: the whole sphere is exported, turned to its front (below)");
            }
            ui.separator();
            keys_section(ui, &mut form);
            ui.separator();
            trim_section(ui, doc);
            ui.separator();
            sequence_section(ui, &mut form);
            ui.separator();
            targets_section(ui, &mut form, t, centre, rename);
            ui.separator();
            cap_controls::section(ui, &mut form, &s.reframe.cap_entries, &mut asks);
            // A field that went away mid-change (the playhead left its
            // key, the selection changed) is let go, its key unchanged.
            if form.editing.is_some() && !form.drawn {
                form.actions.push(Action::Editing(None));
                form.actions.push(Action::Preview(None));
                form.actions.push(Action::Front(None));
                form.actions.push(Action::Caps(None));
            }
            actions = form.actions;
        });
    apply(s, actions);
    cap_controls::apply(s, asks);
}

/// The view's rows. `key_view` is the key view's chord, as the
/// shortcut map has it (none if it has none).
fn view_section(
    ui: &mut egui::Ui,
    form: &mut Form<'_>,
    t: Time,
    look: Look,
    morph_to: Option<Projection>,
    key_view: &str,
) {
    let doc = form.doc;
    // What keys the view, if a chord does.
    let then = |what: &str| {
        if key_view.is_empty() {
            String::new()
        } else {
            format!(": {key_view} {what}")
        }
    };
    if look == Look::Around {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            format!(
                "The viewer shows a look-around, not these keys{}",
                then("keys it")
            ),
        );
    }
    let view = doc.view_at(t);
    egui::Grid::new("inspector-view")
        .num_columns(2)
        .show(ui, |ui| {
            // Orientation: the key's own yaw, pitch and roll (section 6.4),
            // or the view's between keys.
            let key = doc.editable(Lane::Orientation, t);
            match key.and_then(|k| doc.orientation_key(k.id)) {
                Some(k) if matches!(k.value, Orient::Aim { .. }) => {
                    let Orient::Aim { target, roll_deg } = k.value else {
                        return;
                    };
                    let id = k.id;
                    ui.label("Aims at");
                    ui.label(
                        doc.project
                            .target(target)
                            .map_or("a target that isn't there", |t| t.name.as_str()),
                    );
                    ui.end_row();
                    form.number(
                        ui,
                        "Roll",
                        Field::AimRoll(id),
                        roll_deg,
                        true,
                        -180.0..=180.0,
                        "°",
                        &move |d, v| ("Set roll", aim_roll(d, id, target, v)),
                        &move |d, v| {
                            let value = AnyValue::Orientation(Orient::Aim {
                                target,
                                roll_deg: v,
                            });
                            Some(Action::Preview(Some(d.with_value(id, &value, &[]))))
                        },
                    );
                }
                Some(k) => {
                    let Orient::View(o) = k.value else {
                        return;
                    };
                    let id = k.id;
                    let y = o.ypr();
                    for (i, (name, a)) in
                        ANGLES.into_iter().zip([y.yaw, y.pitch, y.roll]).enumerate()
                    {
                        let range = if i == 1 { -90.0..=90.0 } else { -180.0..=180.0 };
                        form.number(
                            ui,
                            name,
                            Field::Angle(id, i),
                            a.to_degrees(),
                            true,
                            range,
                            "°",
                            &move |d, v| (angle_label(i), angle_edit(d, id, i, v)),
                            &move |d, v| {
                                let o = d.orientation_key(id).and_then(|k| match k.value {
                                    Orient::View(o) => doc::with_angle(o, i, v),
                                    Orient::Aim { .. } => None,
                                })?;
                                let value = AnyValue::Orientation(Orient::View(o));
                                Some(Action::Preview(Some(d.with_value(id, &value, &[]))))
                            },
                        );
                    }
                }
                None => {
                    let y = Ypr::from_quat(view.orientation);
                    for (name, a) in ANGLES.into_iter().zip([y.yaw, y.pitch, y.roll]) {
                        ui.label(name);
                        ui.label(format!("{:.3}°", a.to_degrees()));
                        ui.end_row();
                    }
                }
            }
            match doc.editable(Lane::Fov, t).and_then(|k| doc.fov_key(k.id)) {
                Some(k) => {
                    let id = k.id;
                    form.number(
                        ui,
                        "FOV",
                        Field::Fov(id),
                        k.value,
                        true,
                        MIN_HFOV_DEG..=MAX_FOV_DEG,
                        "°",
                        &move |d, v| ("Set FOV", fov_edit(d, id, v)),
                        &move |d, v| {
                            let value = AnyValue::Fov(v.clamp(MIN_HFOV_DEG, MAX_FOV_DEG));
                            Some(Action::Preview(Some(d.with_value(id, &value, &[]))))
                        },
                    );
                }
                None => {
                    ui.label("FOV");
                    ui.label(format!("{:.3}°", view.lens.hfov.to_degrees()));
                    ui.end_row();
                }
            }
            projection_rows(ui, form, t, &view, morph_to);
        });
    if !Lane::ALL.iter().all(|&l| doc.editable(l, t).is_some()) {
        ui.weak(format!("Not on a key{}", then("keys the view here")));
    }
}

fn projection_rows(
    ui: &mut egui::Ui,
    form: &mut Form<'_>,
    t: Time,
    view: &spherecut_core::project::View,
    morph_to: Option<Projection>,
) {
    let doc = form.doc;
    let key = doc
        .editable(Lane::Projection, t)
        .and_then(|k| doc.projection_key(k.id));
    let shape = key.map_or(view.lens.shape(), |k| k.value);
    let (from, to, morph) = match shape {
        LensShape::Pure(p) => (p, morph_to.filter(|&m| m != p).unwrap_or(next(p)), 0.0),
        LensShape::Morph(m) => (m.from, m.to, m.morph),
    };
    let enabled = key.is_some();
    let id = key.map(|k| k.id);
    let set = |from: Projection, to: Projection, morph: f64| {
        if morph <= 0.0 {
            LensShape::Pure(from)
        } else {
            LensShape::Morph(Morph { from, to, morph })
        }
    };
    let l = ui.label("Projection");
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt("inspector-projection")
            .selected_text(crate::view::projection_label(from))
            .show_ui(ui, |ui| {
                for p in PROJECTIONS {
                    if ui
                        .selectable_label(p == from, crate::view::projection_label(p))
                        .clicked()
                        && let Some(id) = id
                    {
                        let to = if to == p { next(p) } else { to };
                        let value = AnyValue::Projection(set(p, to, morph));
                        form.actions.push(Action::Edit(
                            "Set projection",
                            doc.set_value(id, value, &[]),
                        ));
                    }
                }
            })
            .response
            .labelled_by(l.id);
    });
    ui.end_row();
    let l = ui.label("Morph to");
    ui.add_enabled_ui(enabled, |ui| {
        egui::ComboBox::from_id_salt("inspector-morph-to")
            .selected_text(crate::view::projection_label(to))
            .show_ui(ui, |ui| {
                for p in PROJECTIONS.into_iter().filter(|&p| p != from) {
                    if ui
                        .selectable_label(p == to, crate::view::projection_label(p))
                        .clicked()
                    {
                        form.actions.push(Action::MorphTo(p));
                        if morph > 0.0
                            && let Some(id) = id
                        {
                            let value = AnyValue::Projection(set(from, p, morph));
                            form.actions.push(Action::Edit(
                                "Set projection",
                                doc.set_value(id, value, &[]),
                            ));
                        }
                    }
                }
            })
            .response
            .labelled_by(l.id);
    });
    ui.end_row();
    let id = id.unwrap_or(KeyId::NEW);
    form.number(
        ui,
        "Morph",
        Field::Morph(id),
        morph,
        enabled,
        0.0..=1.0,
        "",
        &move |d, v| {
            let value = AnyValue::Projection(set(from, to, v.clamp(0.0, 1.0)));
            let same = d
                .projection_key(id)
                .is_some_and(|k| AnyValue::Projection(k.value) == value);
            let edits = if same {
                Vec::new()
            } else {
                d.set_value(id, value, &[])
            };
            ("Set morph", edits)
        },
        &move |d, v| {
            let value = AnyValue::Projection(set(from, to, v.clamp(0.0, 1.0)));
            Some(Action::Preview(Some(d.with_value(id, &value, &[]))))
        },
    );
}

const PROJECTIONS: [Projection; 3] = [
    Projection::Rectilinear,
    Projection::Fisheye,
    Projection::Stereographic,
];

fn next(p: Projection) -> Projection {
    match p {
        Projection::Rectilinear => Projection::Fisheye,
        Projection::Fisheye => Projection::Stereographic,
        Projection::Stereographic => Projection::Rectilinear,
    }
}

fn angle_label(i: usize) -> &'static str {
    ["Set yaw", "Set pitch", "Set roll"][i.min(2)]
}

fn angle_edit(d: &Doc, id: KeyId, i: usize, v: f64) -> Vec<Edit> {
    let Some(k) = d.orientation_key(id) else {
        return Vec::new();
    };
    let Orient::View(o) = k.value else {
        return Vec::new();
    };
    let Some(n) = doc::with_angle(o, i, v) else {
        return Vec::new();
    };
    if n == o {
        return Vec::new();
    }
    d.set_value(id, AnyValue::Orientation(Orient::View(n)), &[])
}

fn aim_roll(d: &Doc, id: KeyId, target: TargetId, v: f64) -> Vec<Edit> {
    let value = Orient::Aim {
        target,
        roll_deg: v,
    };
    match d.orientation_key(id) {
        Some(k) if k.value != value => d.set_value(id, AnyValue::Orientation(value), &[]),
        _ => Vec::new(),
    }
}

fn fov_edit(d: &Doc, id: KeyId, v: f64) -> Vec<Edit> {
    let v = v.clamp(MIN_HFOV_DEG, MAX_FOV_DEG);
    match d.fov_key(id) {
        Some(k) if k.value != v => d.set_value(id, AnyValue::Fov(v), &[]),
        _ => Vec::new(),
    }
}

fn keys_section(ui: &mut egui::Ui, form: &mut Form<'_>) {
    let doc = form.doc;
    let selected: Vec<_> = doc
        .keys()
        .into_iter()
        .filter(|k| doc.selection.contains(&k.id))
        .collect();
    match selected.as_slice() {
        [] => {
            ui.strong("Selected keys");
            ui.weak("None: click a key in the strip or the curves");
        }
        [k] => {
            let k = *k;
            ui.strong(format!("{} key at {}", k.lane.label(), format_time(k.at)));
            let rate = doc.rate();
            let frame = rate.time_to_frame(k.at, Rounding::Nearest).unwrap_or(0);
            let last = rate
                .time_to_frame(doc.duration(), Rounding::Floor)
                .unwrap_or(0)
                .max(0);
            let id = k.id;
            egui::Grid::new("inspector-key")
                .num_columns(2)
                .show(ui, |ui| {
                    form.number(
                        ui,
                        "Frame",
                        Field::Frame(id),
                        frame as f64,
                        true,
                        0.0..=last as f64,
                        "",
                        &move |d, v| {
                            let at = d
                                .rate()
                                .frame_to_time(v.round() as i64)
                                .unwrap_or(Time::ZERO);
                            ("Move key", d.set_time(id, at))
                        },
                        &|_, _| None,
                    );
                    let l = ui.label("Ease");
                    egui::ComboBox::from_id_salt("inspector-ease")
                        .selected_text(ease_name(k.ease))
                        .show_ui(ui, |ui| {
                            for (name, ease) in EASES {
                                if ui.selectable_label(k.ease == ease, name).clicked() {
                                    let keys = std::collections::BTreeSet::from([id]);
                                    form.actions
                                        .push(Action::Edit("Set ease", doc.set_ease(&keys, ease)));
                                }
                            }
                        })
                        .response
                        .labelled_by(l.id);
                    ui.end_row();
                    if let Some(o) = doc.orientation_key(id) {
                        form.number(
                            ui,
                            "Spin",
                            Field::Spin(id),
                            f64::from(o.spin),
                            true,
                            -8.0..=8.0,
                            " turns",
                            &move |d, v| ("Set spin", d.set_spin(id, v.round() as i8)),
                            &|_, _| None,
                        );
                        aim_row(ui, form, id, o.value);
                    }
                });
        }
        many => {
            ui.strong(format!("{} keys selected", many.len()));
            ui.horizontal(|ui| {
                ui.label("Ease");
                for (name, ease) in EASES {
                    if ui.small_button(name).clicked() {
                        form.actions
                            .push(Action::Edit("Set ease", doc.set_ease(&doc.selection, ease)));
                    }
                }
            });
        }
    }
}

fn ease_name(e: spherecut_core::project::Ease) -> &'static str {
    EASES
        .iter()
        .find(|(_, x)| *x == e)
        .map_or("Custom", |(n, _)| *n)
}

/// What an orientation key looks at: a direction, or a target.
fn aim_row(ui: &mut egui::Ui, form: &mut Form<'_>, id: KeyId, value: Orient) {
    let doc = form.doc;
    let now = match value {
        Orient::Aim { target, .. } => Some(target),
        Orient::View(_) => None,
    };
    let name = |t: Option<TargetId>| match t {
        None => "A direction".to_owned(),
        Some(t) => doc
            .project
            .target(t)
            .map_or_else(|| "A missing target".to_owned(), |t| t.name.clone()),
    };
    let l = ui.label("Looks at");
    egui::ComboBox::from_id_salt("inspector-aim")
        .selected_text(name(now))
        .show_ui(ui, |ui| {
            let choices = std::iter::once(None).chain(
                doc.project
                    .targets()
                    .iter()
                    .filter(|t| t.media == doc.clip().media)
                    .map(|t| Some(t.id)),
            );
            for c in choices {
                if ui.selectable_label(c == now, name(c)).clicked() {
                    form.actions
                        .push(Action::Edit("Aim the key", doc.aim(id, c)));
                }
            }
        })
        .response
        .labelled_by(l.id);
    ui.end_row();
}

fn trim_section(ui: &mut egui::Ui, doc: &Doc) {
    ui.strong("Trim");
    let r = doc.clip().source;
    let rate = doc.rate();
    let frames = |t: Time| rate.time_to_frame(t, Rounding::Nearest).unwrap_or(0);
    egui::Grid::new("inspector-trim")
        .num_columns(2)
        .show(ui, |ui| {
            for (name, at) in [("In", r.start), ("Out", r.end)] {
                ui.label(name);
                ui.label(format!("{} (frame {})", format_time(at), frames(at)));
                ui.end_row();
            }
            let length = r.end.checked_sub(r.start).unwrap_or(Time::ZERO);
            ui.label("Duration");
            ui.label(format!(
                "{} ({} frames)",
                format_time(length),
                frames(r.end) - frames(r.start)
            ));
            ui.end_row();
        });
}

/// An output's name in the Inspector and the export window: its shape
/// and size.
pub fn output_label(p: Preset) -> String {
    let (w, h) = p.size();
    match p {
        Preset::Flat { aspect, .. } => {
            let (a, b) = aspect.ratio();
            format!("{a}:{b}, {w} × {h}")
        }
        Preset::Sphere { .. } => format!("360, {w} × {h}"),
    }
}

/// The output a preset makes, a 360 one keeping the front it had.
pub fn preset_output(p: Preset, now: &Output) -> Output {
    match p {
        Preset::Flat { aspect, short_side } => Output::Flat { aspect, short_side },
        Preset::Sphere { width } => Output::Equirect {
            width,
            orientation: match now {
                Output::Equirect { orientation, .. } => *orientation,
                Output::Flat { .. } => Orientation::IDENTITY,
            },
        },
    }
}

/// The output's presets in a menu, Flat then 360; a pick is an edit.
pub fn output_menu(ui: &mut egui::Ui, doc: &Doc, id: &str) -> Option<Vec<Edit>> {
    let now = doc.project.the_sequence().output;
    let current = Preset::of(&now);
    let mut picked = None;
    egui::ComboBox::from_id_salt(id)
        .selected_text(current.map_or_else(|| "Not a preset".to_owned(), output_label))
        .show_ui(ui, |ui| {
            ui.weak("Flat");
            for p in Preset::all() {
                if matches!(p, Preset::Sphere { .. }) {
                    continue;
                }
                if ui
                    .selectable_label(current == Some(p), output_label(p))
                    .clicked()
                {
                    picked = Some(doc.set_output(preset_output(p, &now)));
                }
            }
            ui.separator();
            ui.weak("360");
            for p in Preset::all() {
                if matches!(p, Preset::Flat { .. }) {
                    continue;
                }
                if ui
                    .selectable_label(current == Some(p), output_label(p))
                    .clicked()
                {
                    picked = Some(doc.set_output(preset_output(p, &now)));
                }
            }
        });
    picked
}

fn sequence_section(ui: &mut egui::Ui, form: &mut Form<'_>) {
    let doc = form.doc;
    ui.strong("Sequence");
    egui::Grid::new("inspector-sequence")
        .num_columns(2)
        .show(ui, |ui| {
            ui.label("Output");
            if let Some(edits) = output_menu(ui, doc, "inspector-output") {
                form.actions.push(Action::Edit("Set output", edits));
            }
            ui.end_row();
            if let Output::Equirect { orientation, .. } = doc.output() {
                let y = orientation.ypr();
                for (i, (name, a)) in ANGLES.into_iter().zip([y.yaw, y.pitch, y.roll]).enumerate() {
                    let range = if i == 1 { -90.0..=90.0 } else { -180.0..=180.0 };
                    form.number(
                        ui,
                        &format!("Front {}", name.to_lowercase()),
                        Field::Front(i),
                        a.to_degrees(),
                        true,
                        range,
                        "°",
                        &move |d, v| ("Turn the front", front_edit(d, i, v)),
                        &move |d, v| {
                            let Output::Equirect { orientation, .. } =
                                d.project.the_sequence().output
                            else {
                                return None;
                            };
                            doc::with_angle(orientation, i, v).map(|o| Action::Front(Some(o)))
                        },
                    );
                }
            }
            let rate = doc.rate();
            let own = doc.media().map(|m| m.video.rate);
            let l = ui.label("Rate");
            egui::ComboBox::from_id_salt("inspector-rate")
                .selected_text(rate_label(rate, own))
                .show_ui(ui, |ui| {
                    let mut rates: Vec<FrameRate> = own.into_iter().chain(RATES).collect();
                    rates.dedup();
                    let mut seen = Vec::new();
                    for r in rates {
                        if seen.contains(&r) {
                            continue;
                        }
                        seen.push(r);
                        if ui.selectable_label(r == rate, rate_label(r, own)).clicked() {
                            form.actions.push(Action::Edit("Set rate", doc.set_rate(r)));
                        }
                    }
                })
                .response
                .labelled_by(l.id);
            ui.end_row();
        });
}

fn front_edit(d: &Doc, i: usize, v: f64) -> Vec<Edit> {
    let Output::Equirect { orientation, .. } = d.project.the_sequence().output else {
        return Vec::new();
    };
    match doc::with_angle(orientation, i, v) {
        Some(o) if o != orientation => d.set_front(o),
        _ => Vec::new(),
    }
}

/// A rate as people write it, the video's own marked.
pub fn rate_label(r: FrameRate, own: Option<FrameRate>) -> String {
    let fps = r.as_rational().to_f64();
    let text = if (fps - fps.round()).abs() < 1e-9 {
        format!("{fps:.0} fps")
    } else {
        format!("{fps:.3} fps")
    };
    if own == Some(r) {
        format!("{text} (the video's)")
    } else {
        text
    }
}

fn targets_section(
    ui: &mut egui::Ui,
    form: &mut Form<'_>,
    t: Time,
    centre: glam::DQuat,
    rename: Option<(TargetId, String)>,
) {
    let doc = form.doc;
    ui.strong("Targets");
    let targets: Vec<&Target> = doc
        .project
        .targets()
        .iter()
        .filter(|tg| tg.media == doc.clip().media)
        .collect();
    if targets.is_empty() {
        ui.weak("None: a target is something an orientation key can follow");
    }
    for tg in targets {
        ui.horizontal(|ui| {
            match &rename {
                Some((id, name)) if *id == tg.id => {
                    let mut name = name.clone();
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut name)
                            .id(egui::Id::unique(("inspector-target-name", tg.id)))
                            .desired_width(120.0),
                    );
                    if !r.has_focus() && !r.lost_focus() {
                        r.request_focus();
                    }
                    if r.lost_focus() {
                        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let name = name.trim();
                        if enter && !name.is_empty() {
                            form.actions.push(Action::Edit(
                                "Rename target",
                                doc.rename_target(tg.id, name),
                            ));
                        }
                        form.actions.push(Action::Rename(None));
                    } else {
                        form.actions.push(Action::Rename(Some((tg.id, name))));
                    }
                }
                _ => {
                    let a = tg.at(t.to_secs_f64());
                    ui.label(&tg.name).on_hover_text(format!(
                        "at yaw {:.1}°, pitch {:.1}°; {} key(s)",
                        a.yaw.to_degrees(),
                        a.pitch.to_degrees(),
                        tg.path.keys.len()
                    ));
                    if ui.small_button("Rename").clicked() {
                        form.actions
                            .push(Action::Rename(Some((tg.id, tg.name.clone()))));
                    }
                }
            }
            if ui
                .small_button("Key here")
                .on_hover_text("The target where the view looks, at the playhead")
                .clicked()
            {
                form.actions.push(Action::Edit(
                    "Key the target",
                    doc.key_target(tg.id, t, doc::aim_dir(centre)),
                ));
            }
            if ui.small_button("Remove").clicked() {
                form.actions.push(Action::Edit(
                    "Remove target",
                    vec![Edit::RemoveTarget { target: tg.id }],
                ));
            }
        });
        if let Some(k) = tg.path.keys.first()
            && tg.path.keys.len() > 1
        {
            let first = k.at;
            ui.horizontal(|ui| {
                ui.weak(format!("moves: {} keys from", tg.path.keys.len()));
                if ui.small_button(format_time(first)).clicked() {
                    form.actions.push(Action::Seek(first));
                }
            });
        }
    }
    if ui.button("Add a target where the view looks").clicked() {
        form.actions.push(Action::Edit(
            "Add target",
            doc.add_target(t, doc::aim_dir(centre)),
        ));
    }
}

fn apply(s: &mut AppState, actions: Vec<Action>) {
    for a in actions {
        match a {
            Action::Edit(label, edits) => {
                s.edit(label, &edits);
            }
            Action::Editing(e) => s.reframe.inspector.editing = e,
            Action::Preview(p) => {
                if let Some(doc) = &mut s.reframe.doc {
                    doc.preview = p;
                }
            }
            Action::Front(f) => {
                if let Some(doc) = &mut s.reframe.doc {
                    doc.front_preview = f;
                }
            }
            Action::Tune(t) => {
                if let Some(doc) = &mut s.reframe.doc {
                    doc.tune_preview = t;
                }
            }
            Action::Caps(c) => {
                if let Some(doc) = &mut s.reframe.doc {
                    doc.caps_preview = c;
                }
            }
            Action::Rename(r) => s.reframe.inspector.rename = r,
            Action::MorphTo(p) => s.reframe.inspector.morph_to = Some(p),
            Action::Seek(t) => s.seek(t, SeekMode::Exact),
        }
    }
}

#[cfg(test)]
mod tests {
    use spherecut_core::project::{
        Aspect, Caps, Fingerprint, Media, MediaId, MediaVideo, Source, Stabilize,
    };
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// Whether `text` writes no negative zero: a "-" before a number that
    /// reads as zero.
    fn no_negative_zero(text: &str) -> Result<(), String> {
        if text.starts_with('-') && text.parse::<f64>() == Ok(0.0) {
            Err(format!("{text:?} is a negative zero"))
        } else {
            Ok(())
        }
    }

    /// The numbers' formatter writes a negative zero unsigned (M3.13's fix
    /// round, the pane rendered): egui's own formatter writes lens B's
    /// pitch after an Alt drag up the seam, −1.8e-16°, at 2 to 3 decimals
    /// as "-0.00", which [`unsigned_zero`] writes "0.00"; -0.0 at no
    /// decimals and at 3 likewise; −0.01, −10, 0 and 1.5 as egui writes
    /// them. Control: egui's own text given the check.
    #[test]
    fn a_negative_zero_is_written_unsigned() {
        let egui_text = |v: f64, d| egui::Style::default().number_formatter.format(v, d);
        let hair = -1.772_894_570_213_159_2e-16;
        assert_eq!(egui_text(hair, 2..=3), "-0.00");
        for (v, d, want) in [
            (hair, 2..=3, "0.00"),
            (-0.0, 0..=0, "0"),
            (-0.0004, 3..=3, "0.000"),
            (-0.01, 2..=3, "-0.01"),
            (-10.0, 2..=2, "-10.00"),
            (0.0, 2..=3, "0.00"),
            (1.5, 2..=3, "1.50"),
        ] {
            let text = unsigned_zero(egui_text(v, d.clone()));
            assert_eq!(text, want, "{v} at {d:?}");
            no_negative_zero(&text).unwrap();
        }
        let why = must_fail("egui's own text", no_negative_zero(&egui_text(hair, 2..=3)));
        eprintln!("egui's text: {why}");
    }

    fn doc() -> Doc {
        let media = Media {
            id: MediaId::NEW,
            path: "/clips/a.mp4".into(),
            fingerprint: Fingerprint {
                bytes: 1,
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 1024,
                height: 512,
                rate: FrameRate::FPS_30,
                duration: Time::from_secs(10),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        };
        Doc::untitled(media, doc::INITIAL_VIEW).unwrap()
    }

    fn yaw_pitch(d: &Doc) -> (f64, f64) {
        let y = Ypr::from_quat(d.view_at(Time::ZERO).orientation);
        (y.yaw.to_degrees(), y.pitch.to_degrees())
    }

    #[test]
    fn the_projection_button_goes_through_all_three() {
        let mut p = PROJECTIONS[0];
        for want in PROJECTIONS.iter().cycle().skip(1).take(3) {
            p = next(p);
            assert_eq!(p, *want);
        }
    }

    #[test]
    fn labels_say_the_shape_the_size_and_the_rate() {
        let wide = Preset::Flat {
            aspect: Aspect::Wide,
            short_side: 1080,
        };
        assert_eq!(output_label(wide), "16:9, 1920 × 1080");
        assert_eq!(
            output_label(Preset::Sphere { width: 3840 }),
            "360, 3840 × 1920"
        );
        assert_eq!(
            rate_label(FrameRate::FPS_30, Some(FrameRate::FPS_30)),
            "30 fps (the video's)"
        );
        assert_eq!(rate_label(FrameRate::FPS_29_97, None), "29.970 fps");
    }

    #[test]
    fn a_360_preset_keeps_the_front_it_had() {
        let front = Orientation::from_ypr(Ypr::from_degrees(30.0, 0.0, 0.0)).unwrap();
        let now = Output::Equirect {
            width: 3840,
            orientation: front,
        };
        let flat = Output::Flat {
            aspect: Aspect::Wide,
            short_side: 1080,
        };
        let sphere = Preset::Sphere { width: 7680 };
        assert_eq!(
            preset_output(sphere, &now),
            Output::Equirect {
                width: 7680,
                orientation: front
            }
        );
        assert_eq!(
            preset_output(sphere, &flat),
            Output::Equirect {
                width: 7680,
                orientation: Orientation::IDENTITY
            }
        );
    }

    #[test]
    fn a_number_edits_its_angle_or_nothing() {
        let mut d = doc();
        let id = d.lane_keys(Lane::Orientation)[0].id;
        let e = angle_edit(&d, id, 0, 30.0);
        assert_eq!(e.len(), 1, "{e:?}");
        d.record(angle_label(0), &e).unwrap();
        let (yaw, pitch) = yaw_pitch(&d);
        assert!((yaw - 30.0).abs() < 1e-9 && pitch.abs() < 1e-9);
        assert!(angle_edit(&d, id, 0, 30.0).is_empty(), "unchanged");
        // Pitch past straight up is straight up.
        let e = angle_edit(&d, id, 1, 120.0);
        d.record(angle_label(1), &e).unwrap();
        assert!((yaw_pitch(&d).1 - 90.0).abs() < 1e-6);
        // The field of view is kept to its range.
        let fov = d.lane_keys(Lane::Fov)[0].id;
        let e = fov_edit(&d, fov, 500.0);
        d.record("Set field of view", &e).unwrap();
        let hfov = d.view_at(Time::ZERO).lens.hfov.to_degrees();
        assert!((hfov - MAX_FOV_DEG).abs() < 1e-9, "{hfov}");
        assert!(fov_edit(&d, fov, 900.0).is_empty(), "already there");
        // Not a key of the lane: nothing.
        assert!(angle_edit(&d, fov, 0, 10.0).is_empty());
    }

    #[test]
    fn the_front_is_edited_only_on_a_360_output() {
        let mut d = doc();
        assert!(front_edit(&d, 0, 45.0).is_empty());
        let e = d.set_output(Output::Equirect {
            width: 3840,
            orientation: Orientation::IDENTITY,
        });
        d.record("Set the output", &e).unwrap();
        let e = front_edit(&d, 0, 45.0);
        assert_eq!(e.len(), 1, "{e:?}");
        d.record("Turn the front", &e).unwrap();
        let Output::Equirect { orientation, .. } = d.project.the_sequence().output else {
            panic!("not 360")
        };
        assert!((orientation.ypr().yaw.to_degrees() - 45.0).abs() < 1e-9);
        assert!(front_edit(&d, 0, 45.0).is_empty(), "unchanged");
    }
}
