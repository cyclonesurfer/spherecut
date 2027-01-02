//! The timeline pane (m5-plan 6.1, D125): the project's sequence under
//! the viewer, drawn as D53's prototype (`crate::proto`) drew its fake
//! one, over core's `Time` and the sequence's tracks and clips.
//!
//! From the top: a row of the tools and the snapping and linked
//! selection switches; the ruler, with the sequence's In and Out; and a
//! row for each track, video above audio (the topmost video track, the
//! last, first), each with its name, which a double click renames, its
//! target switch (where `,`, `.` and a cut dropped from the bin go,
//! `crate::insert`, M5.6), its mute and lock switches, each an edit, and
//! its remove button (an empty track only); `+V` and `+A` in the corner
//! above the names add a track (M5.9). A clip is a rounded rect with its
//! media's file name, brighter while selected, with a mark on a clip
//! linked to another and, where the two are out of sync, the offset
//! (`+3f`) on each. Every tool takes an audio clip as it takes a video
//! one; a linked pair moves and trims together unless linked selection
//! is off, or Alt turns it the other way for a drag. The playhead
//! crosses the ruler and the tracks; a click or a drag on the ruler
//! scrubs. Ctrl and the wheel, and `+` and `-` with the pointer over
//! the pane, zoom about the pointer; the wheel and Shift and the wheel
//! pan; `\` fits the whole sequence.
//!
//! The pane shows while the window plays a sequence, and for one clip
//! when View ▸ Timeline asks for it (the reframer's layout, M2's, has no
//! timeline until a project has more than one clip).
//!
//! Times on screen are seconds as `f64` (the prototype's [`View`]); a
//! time the pane gives to an edit or a seek is the sequence's frame
//! under the pointer, exact, so that the window cuts on the frame grid
//! (D120).

use std::collections::BTreeSet;

use egui::{Color32, FontId, Pos2, Rect, Stroke, pos2, vec2};
use spherecut_core::project::timeline::{self as ops, Edge, Planned};
use spherecut_core::project::{
    Clip, ClipAudio, ClipId, Edit, InOut, Marker, MarkerId, Project, Sequence, TrackId, TrackKind,
};
use spherecut_core::{FrameRate, Rational, Rounding, Time};
use spherecut_media::backend::SeekMode;
use spherecut_media::doctor::Severity;

use crate::app::{AppState, escaped};
use crate::keymap::Action;
use crate::notices::{Notice, NoticeKind};
use crate::proto::tick_step;

/// A track's row, in points.
pub const TRACK_PT: f32 = 40.0;
/// The ruler's height.
pub const RULER_PT: f32 = 22.0;
/// The tracks' names and switches, left of them.
pub const HEADER_PT: f32 = 156.0;
/// The fewest seconds on screen, zoomed in all the way.
pub const MIN_SPAN_S: f64 = 0.5;
/// How much a `+` or `-`, or a wheel's notch with Ctrl, zooms.
pub const ZOOM_STEP: f64 = 1.25;
/// A clip this wide or more has its name written in it.
const NAME_FROM_PT: f32 = 36.0;
/// How near a clip's edge a press takes the edge, in points.
pub const EDGE_PT: f32 = 6.0;
/// How near, in points, a dragged edge or the razor snaps to a target.
pub const SNAP_PT: f32 = 8.0;
/// How near a press on the ruler is to a sequence marker to take it, in
/// points either side (M5.9).
pub const MARKER_HIT_PT: f32 = 6.0;
/// A sequence marker's flag's height on the ruler, in points.
const MARKER_PT: f32 = 9.0;
const GAP_PT: f32 = 2.0;

/// What part of the sequence is on screen (the prototype's [`crate::proto::View`],
/// with a shorter least span).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The time at the tracks' left edge, in seconds.
    pub left_s: f64,
    pub pt_per_s: f64,
}

impl View {
    /// The whole sequence, `end` seconds long, in `width` points.
    pub fn fit(end: f64, width: f32) -> View {
        View {
            left_s: 0.0,
            pt_per_s: f64::from(width.max(1.0)) / Self::room(end),
        }
    }

    /// `end` with room after it to move or trim the last clip into.
    fn room(end: f64) -> f64 {
        end * 1.05 + 1.0
    }

    /// Between the whole sequence and [`MIN_SPAN_S`] on screen, and no
    /// further left than 0 or right than the end.
    pub fn clamp(&mut self, end: f64, width: f32) {
        let w = f64::from(width.max(1.0));
        let room = Self::room(end);
        self.pt_per_s = self.pt_per_s.clamp(w / room, w / MIN_SPAN_S);
        self.left_s = self.left_s.clamp(0.0, (room - w / self.pt_per_s).max(0.0));
    }

    /// Zoom by `factor` about `x` points from the tracks' left, which
    /// keeps the time under it unless the clamp moves it.
    pub fn zoom_about(&mut self, factor: f64, x: f32, end: f64, width: f32) {
        let t = self.secs_at(x);
        self.pt_per_s *= factor;
        self.clamp(end, width);
        self.left_s = t - f64::from(x) / self.pt_per_s;
        self.clamp(end, width);
    }

    /// Moved `dx` points later.
    pub fn pan(&mut self, dx: f32, end: f64, width: f32) {
        self.left_s += f64::from(dx) / self.pt_per_s;
        self.clamp(end, width);
    }

    /// Points from the tracks' left.
    pub fn x_of(&self, t: Time) -> f32 {
        ((t.to_secs_f64() - self.left_s) * self.pt_per_s) as f32
    }

    /// Seconds at `x` points from the tracks' left.
    pub fn secs_at(&self, x: f32) -> f64 {
        self.left_s + f64::from(x) / self.pt_per_s
    }
}

/// `secs` as an exact time, to the microsecond, never before 0.
pub fn time_of_secs(secs: f64) -> Time {
    let us = (secs.max(0.0) * 1_000_000.0).round() as i64;
    Time::seconds(Rational::new(us, 1_000_000).unwrap_or(Rational::ZERO))
}

/// `t` on the nearest of `sequence`'s frames.
pub fn on_grid(sequence: &Sequence, t: Time) -> Time {
    on_rate(sequence.rate, t)
}

/// `t` on the nearest frame at `rate`.
fn on_rate(rate: FrameRate, t: Time) -> Time {
    rate.time_to_frame(t, Rounding::Nearest)
        .and_then(|n| rate.frame_to_time(n))
        .unwrap_or(t)
        .max(Time::ZERO)
}

/// The tracks top to bottom: video, the last (topmost) first, then
/// audio in order.
pub fn rows(sequence: &Sequence) -> Vec<TrackId> {
    let video = sequence
        .tracks
        .iter()
        .rev()
        .filter(|t| t.kind == TrackKind::Video);
    let audio = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Audio);
    video.chain(audio).map(|t| t.id).collect()
}

/// The timeline's tools (m5-plan 6.1), each with its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    /// V: a click selects, a drag moves the clips or trims an edge.
    #[default]
    Select,
    /// B: a click cuts the clip under the pointer there.
    Razor,
    /// R: a drag of an edge trims it and moves what follows.
    Ripple,
    /// N: a drag of a cut moves it, one clip's out and the next's in.
    Roll,
    /// Y: a drag moves the source under a clip that stays put.
    Slip,
    /// U: a drag moves a clip between its neighbours, trimming them.
    Slide,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::Select,
        Tool::Razor,
        Tool::Ripple,
        Tool::Roll,
        Tool::Slip,
        Tool::Slide,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Razor => "Razor",
            Tool::Ripple => "Ripple",
            Tool::Roll => "Roll",
            Tool::Slip => "Slip",
            Tool::Slide => "Slide",
        }
    }

    /// The shortcut map's action that picks it (M5.7).
    pub fn action(self) -> Action {
        match self {
            Tool::Select => Action::ToolSelect,
            Tool::Razor => Action::ToolRazor,
            Tool::Ripple => Action::ToolRipple,
            Tool::Roll => Action::ToolRoll,
            Tool::Slip => Action::ToolSlip,
            Tool::Slide => Action::ToolSlide,
        }
    }
}

/// What a drag of the lanes does: core's operation and its clips.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// `move_clips` of the clips, to the track under the pointer when it
    /// is another of the same kind than `track`, the grabbed clip's.
    Move {
        clips: Vec<ClipId>,
        track: TrackId,
    },
    /// `trim` of one edge, rippling or not.
    Trim {
        clip: ClipId,
        edge: Edge,
        ripple: bool,
    },
    /// `roll` of the cut at `clip`'s end.
    Roll {
        clip: ClipId,
    },
    Slip {
        clip: ClipId,
    },
    Slide {
        clip: ClipId,
    },
}

impl Kind {
    /// The step's label in Edit's history.
    pub fn label(&self) -> &'static str {
        match self {
            Kind::Move { .. } => "Move clips",
            Kind::Trim { ripple: false, .. } => "Trim",
            Kind::Trim { ripple: true, .. } => "Ripple trim",
            Kind::Roll { .. } => "Roll",
            Kind::Slip { .. } => "Slip",
            Kind::Slide { .. } => "Slide",
        }
    }
}

/// What a gesture asks of core: its kind, by how much (the sequence's
/// frames, signed), with linked partners or not, and for a move the
/// track it goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub kind: Kind,
    pub by: Time,
    pub linked: bool,
    pub to: Option<TrackId>,
}

/// Core's plan of `ask` on `project`: the operation the gesture makes.
pub fn plan(project: &Project, ask: &Ask) -> Result<Planned, spherecut_core::project::Problem> {
    let Ask {
        kind,
        by,
        linked,
        to,
    } = ask;
    match kind {
        Kind::Move { clips, .. } => ops::move_clips(project, clips, *by, *to, *linked),
        Kind::Trim { clip, edge, ripple } => {
            ops::trim(project, *clip, *edge, *by, *ripple, *linked)
        }
        Kind::Roll { clip } => ops::roll(project, *clip, *by, *linked),
        Kind::Slip { clip } => ops::slip(project, *clip, *by, *linked),
        Kind::Slide { clip } => ops::slide(project, *clip, *by, *linked),
    }
}

/// A drag of the lanes under way: planned on the project as it was at
/// the press, each move, and drawn in its place until it is let go (one
/// undo step) or Escape leaves it.
#[derive(Debug)]
pub struct Gesture {
    pub kind: Kind,
    /// The project at the press.
    base: Project,
    /// The sequence's frame under the press.
    from: Time,
    /// The edges that move with the pointer, where they were at the
    /// press, each with whether it moves against the pointer (a ripple
    /// trim of a head holds the head and moves the tail the other way):
    /// what snaps.
    moving: Vec<(Time, bool)>,
    /// The clips whose edges are no snap target: those the gesture moves.
    except: Vec<ClipId>,
    /// The last ask and its plan, with the project it makes.
    pub ask: Option<Ask>,
    pub planned: Option<Result<(Planned, Project), String>>,
    /// Where a snap took the pointer's time, for its line.
    pub snapped: Option<Time>,
}

impl Gesture {
    /// The step's label: the kind's, but for a roll that leaves the cut
    /// apart from its linked clips' cut, a J cut or an L cut (M5.9,
    /// [`split_label`]).
    pub fn label(&self) -> &'static str {
        match (&self.kind, &self.planned) {
            (Kind::Roll { clip }, Some(Ok((_, after)))) => {
                split_label(after, *clip).unwrap_or(self.kind.label())
            }
            _ => self.kind.label(),
        }
    }
}

/// Whether the cut at `clip`'s end in `project` is a split edit, and
/// which (M5.9): an L cut where the outgoing sound plays on over the
/// incoming picture (the sound's cut later than the picture's), a J cut
/// where the incoming sound starts under the outgoing picture (earlier);
/// `None` where `clip` has no linked clip or the two cuts are together.
pub fn split_label(project: &Project, clip: ClipId) -> Option<&'static str> {
    let c = project.clip(clip)?;
    let partner = project.clip(c.link?)?;
    let (_, track) = project.track_of(clip)?;
    let (sound, picture) = match track.kind {
        TrackKind::Audio => (c.end(), partner.end()),
        TrackKind::Video => (partner.end(), c.end()),
    };
    match sound.cmp(&picture) {
        std::cmp::Ordering::Greater => Some("L cut"),
        std::cmp::Ordering::Less => Some("J cut"),
        std::cmp::Ordering::Equal => None,
    }
}

/// The pane's own state.
#[derive(Debug)]
pub struct TimelinePane {
    pub tool: Tool,
    /// S: edges snap to cuts, the playhead and In and Out.
    pub snapping: bool,
    /// Linked selection (M5.9): a gesture and Delete take a clip's linked
    /// partner with it; Alt turns a drag the other way.
    pub linked: bool,
    /// The drag under way.
    pub gesture: Option<Gesture>,
    /// The last gesture made, with what it asked, for the tests.
    #[doc(hidden)]
    pub last: Option<Ask>,
    /// A gesture left with Escape: its press starts no other.
    cancelled: bool,
    /// What is on screen; fitted to the sequence at the first draw.
    pub view: Option<View>,
    /// The clips selected.
    pub selection: BTreeSet<ClipId>,
    /// The sequence marker selected on the ruler (M5.9): the last
    /// selection while no clip is, which Delete removes.
    pub marker: Option<MarkerId>,
    /// A sequence marker dragged on the ruler: it, where it was, and
    /// where it is drawn now; kept as one step when let go.
    pub marker_drag: Option<(MarkerId, Time, Time)>,
    /// The sequence marker being renamed, and its name so far.
    pub marker_rename: Option<(MarkerId, String)>,
    /// View ▸ Timeline: the pane shown for one clip too.
    pub shown: bool,
    /// A drag of the ruler under way, and whether playback went on after.
    scrub: Option<bool>,
    /// The track being renamed, and its name so far.
    rename: Option<(TrackId, String)>,
    /// The tracks' area at the last draw, in points.
    pub rect: Option<Rect>,
    /// How far the rows are scrolled up under the ruler, in points: the
    /// wheel over the tracks' headers (review finding 11).
    pub scroll: f32,
    /// The project generation the selection is of.
    generation: u64,
    /// The video and the audio track targeted by `,` and `.` and a cut
    /// dropped (M5.6).
    pub targets: [crate::insert::Target; 2],
    /// A cut from the bin or the source view held over the tracks.
    pub drop: Option<crate::insert::Drop>,
    /// The last cut put, for the tests.
    #[doc(hidden)]
    pub last_put: Option<crate::insert::Put>,
    /// Where the playhead goes once the path an edit chose is settled:
    /// after the clip `,` or `.` put (the M5.6 review's nit).
    pub seek_after: Option<Time>,
}

impl Default for TimelinePane {
    fn default() -> Self {
        TimelinePane {
            tool: Tool::Select,
            snapping: true,
            linked: true,
            gesture: None,
            last: None,
            cancelled: false,
            view: None,
            selection: BTreeSet::new(),
            marker: None,
            marker_drag: None,
            marker_rename: None,
            shown: false,
            scrub: None,
            rename: None,
            rect: None,
            scroll: 0.0,
            generation: 0,
            targets: [crate::insert::Target::First; 2],
            drop: None,
            last_put: None,
            seek_after: None,
        }
    }
}

impl TimelinePane {
    /// The clip the reframer's tools act on, when one clip is selected.
    pub fn focus(&self) -> Option<ClipId> {
        match self.selection.len() {
            1 => self.selection.first().copied(),
            _ => None,
        }
    }

    /// Whether a drag of the pane is under way.
    pub fn dragging(&self) -> bool {
        self.scrub.is_some() || self.gesture.is_some()
    }

    /// A gesture let go of, unkept.
    pub fn cancel(&mut self) {
        self.gesture = None;
    }
}

/// Whether the pane shows now: while the window plays a sequence, or
/// for one clip when View ▸ Timeline asks.
pub fn shown(s: &AppState) -> bool {
    s.reframe.doc.is_some() && (s.sequence_mode() || s.timeline.shown)
}

/// The time under the playhead, in the sequence: the sequence's, or the
/// one clip's frame mapped into it.
pub fn playhead(s: &AppState) -> Time {
    if let Some(t) = s.sequence_time() {
        return t;
    }
    match &s.reframe.doc {
        Some(d) => crate::sequence::sequence_of(d.clip(), s.frame_time()),
        None => Time::ZERO,
    }
}

/// A seek to sequence time `t`: the sequence's, or the one clip's
/// source at that time.
fn seek_to(s: &mut AppState, t: Time, mode: SeekMode) {
    if s.sequence_mode() {
        s.seek_sequence(t, mode);
        return;
    }
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let at = crate::sequence::source_of(doc.project.the_clip(), t);
    s.seek(at, mode);
}

/// The selection kept to clips still there, and dropped with another
/// project.
pub(crate) fn prune(s: &mut AppState) {
    let generation = s.reframe.generation();
    let Some(doc) = &s.reframe.doc else {
        s.timeline.selection.clear();
        return;
    };
    if s.timeline.generation != generation {
        s.timeline.generation = generation;
        s.timeline.selection.clear();
        s.timeline.view = None;
        s.timeline.marker = None;
        s.timeline.marker_drag = None;
        s.timeline.marker_rename = None;
        s.timeline.targets = [crate::insert::Target::First; 2];
        s.timeline.drop = None;
        s.timeline.seek_after = None;
    }
    s.timeline
        .selection
        .retain(|c| doc.project.clip(*c).is_some());
    // A marker gone, or hidden with its project now one clip.
    if s.timeline
        .marker
        .is_some_and(|m| !shown_markers(&doc.project).iter().any(|k| k.id == m))
    {
        s.timeline.marker = None;
        s.timeline.marker_drag = None;
        s.timeline.marker_rename = None;
    }
    // After the path the last edit chose is taken (`sequence::tick` runs
    // first): a seek of the sequence player that a switch to it just
    // made, or of the one player.
    if let Some(t) = s.timeline.seek_after.take() {
        seek_to(s, t, SeekMode::Exact);
    }
}

/// The file name of `media`'s path in `project`.
pub fn media_name(project: &Project, media: spherecut_core::project::MediaId) -> String {
    project.media_by_id(media).map_or_else(String::new, |m| {
        m.path.file_name().map_or_else(
            || m.path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        )
    })
}

/// The label a clip's widget carries: its id and its media's name,
/// whether its own sound is off (a video clip's, M5.9), and its offset
/// from its linked partner where the two are out of sync.
pub fn clip_label(project: &Project, clip: &spherecut_core::project::Clip) -> String {
    let mut name = format!("Clip {} {}", clip.id, media_name(project, clip.media));
    if !clip.audio.is_on() {
        name.push_str(", its own sound off");
    }
    match sync_offset(project, clip).filter(|o| *o != Time::ZERO) {
        Some(o) => format!(
            "{name} ({} out of sync)",
            offset_words(o, project.the_sequence().rate)
        ),
        None => name,
    }
}

/// How far `clip` is out of sync with its linked partner: the sequence
/// time at which it plays a moment of their media, less the time its
/// partner plays that moment (`at` less the source's start, each), so
/// positive where it is later. Zero in sync, which a J or L cut keeps (a
/// roll moves a clip's start in the sequence and in its source
/// together); `None` for a clip with no partner.
pub fn sync_offset(project: &Project, clip: &Clip) -> Option<Time> {
    let partner = project.clip(clip.link?)?;
    let own = clip.at.checked_sub(clip.source.start).ok()?;
    let theirs = partner.at.checked_sub(partner.source.start).ok()?;
    own.checked_sub(theirs).ok()
}

/// An offset as an editor shows it: signed whole frames at `rate`
/// (`+3f`, `-12f`), or signed seconds to the millisecond where it isn't
/// a whole number of frames.
pub fn offset_words(offset: Time, rate: FrameRate) -> String {
    let sign = if offset < Time::ZERO { "-" } else { "+" };
    let size = abs(offset);
    match rate.time_to_frame(size, Rounding::Nearest) {
        Ok(n) if rate.frame_to_time(n).is_ok_and(|t| t == size) => format!("{sign}{n}f"),
        _ => format!("{sign}{:.3}s", size.to_secs_f64()),
    }
}

/// The pane.
pub fn timeline_ui(s: &mut AppState, ui: &mut egui::Ui) {
    prune(s);
    if !shown(s) {
        s.timeline.rect = None;
        ui.label("The timeline shows a project's sequence of clips");
        return;
    }
    // The tile's rect, taken before anything is drawn: a row wider than
    // the tile would widen the Ui past it, into the pane beside.
    let pane = ui.max_rect();
    ui.set_clip_rect(ui.clip_rect().intersect(pane));
    toolbar_ui(s, ui);
    let area = Rect::from_min_max(pos2(pane.left(), ui.cursor().top()), pane.max);
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let project = doc.project.clone();
    let sequence = project.the_sequence();
    let header = Rect::from_min_max(area.min, pos2(area.left() + HEADER_PT, area.bottom()));
    let tracks = Rect::from_min_max(pos2(header.right(), area.top()), area.max);
    let ruler = Rect::from_min_max(tracks.min, pos2(tracks.right(), tracks.top() + RULER_PT));
    // What of the rows shows, under the ruler, and the rows themselves,
    // scrolled up by the wheel over the headers; the ruler stays.
    let viewport = Rect::from_min_max(pos2(tracks.left(), ruler.bottom()), tracks.max);
    let rows = rows(sequence);
    scroll_rows(s, ui, header, &rows, viewport.height());
    let lanes = scrolled(viewport, s.timeline.scroll, rows.len());
    s.timeline.rect = Some(tracks);
    let end = sequence.end().to_secs_f64();
    let width = tracks.width();
    let mut view = s.timeline.view.unwrap_or_else(|| View::fit(end, width));
    view.clamp(end, width);
    navigate(s, ui, tracks, &mut view, end);
    s.timeline.view = Some(view);

    headers_ui(s, ui, header, &project, &rows);
    ruler_ui(s, ui, ruler, view);
    let response = ui.interact(
        viewport,
        egui::Id::unique("timeline-lanes"),
        egui::Sense::click_and_drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Grid, ui.is_enabled(), "Timeline tracks")
    });
    gestures(s, ui, &response, &project, &rows, lanes, view);
    // A cut from the bin or the source view held over the tracks (M5.6).
    crate::insert::drop_ui(s, ui, &response, &rows, lanes, view);
    let preview = s
        .timeline
        .gesture
        .as_ref()
        .and_then(|g| g.planned.as_ref()?.as_ref().ok())
        .or_else(|| {
            s.timeline
                .drop
                .as_ref()
                .and_then(|d| d.planned.as_ref()?.as_ref().ok())
        })
        .map(|(_, p)| p.clone());
    let snapped = s
        .timeline
        .gesture
        .as_ref()
        .and_then(|g| g.snapped)
        .or_else(|| s.timeline.drop.as_ref().and_then(|d| d.snapped));
    let shown_project = preview.as_ref().unwrap_or(&project);
    let p = ui.painter_at(viewport);
    p.rect_filled(viewport, 0.0, Color32::from_gray(24));
    for (row, id) in rows.iter().enumerate() {
        let Some((_, track)) = shown_project.track(*id) else {
            continue;
        };
        let r = row_rect(lanes, row);
        if !r.intersects(viewport) {
            continue;
        }
        if row % 2 == 1 {
            p.rect_filled(r, 0.0, Color32::from_gray(28));
        }
        for clip in &track.clips {
            let cr = clip_rect(lanes, view, row, clip.at, clip.end());
            if !cr.intersects(viewport) {
                continue;
            }
            let label = clip_label(shown_project, clip);
            // A hover-only widget per clip, for its label: the lanes'
            // own response takes the pointer.
            let w = ui.interact(
                cr.intersect(viewport),
                egui::Id::unique(("timeline-clip", clip.id)),
                egui::Sense::hover(),
            );
            w.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
            paint_clip(
                &p,
                cr,
                track.kind,
                &media_name(shown_project, clip.media),
                s.timeline.selection.contains(&clip.id),
                clip.link.is_some(),
                track.muted,
            );
            if let Some(o) = sync_offset(shown_project, clip).filter(|o| *o != Time::ZERO) {
                paint_offset(&p, cr, &offset_words(o, sequence.rate));
            }
            if let Some(media) = shown_project.media_by_id(clip.media)
                && let Some((peek, texture)) = s.peeks.get(ui.ctx(), media)
            {
                let inside = p.with_clip_rect(cr.shrink(1.0).intersect(viewport));
                match track.kind {
                    TrackKind::Video => paint_thumbs(&inside, cr, clip, &peek, &texture),
                    TrackKind::Audio => paint_wave(&inside, cr, clip, &peek, view),
                }
            }
        }
    }
    let p = ui.painter_at(tracks);
    if let Some(t) = snapped {
        let x = lanes.left() + view.x_of(t);
        p.vline(
            x,
            tracks.top()..=tracks.bottom(),
            Stroke::new(1.0, Color32::from_rgb(250, 250, 120)),
        );
    }
    // The playhead, over everything.
    let x = tracks.left() + view.x_of(playhead(s));
    if x >= tracks.left() && x <= tracks.right() {
        p.vline(
            x,
            tracks.top()..=tracks.bottom(),
            Stroke::new(1.5, Color32::from_rgb(230, 70, 60)),
        );
    }
}

/// The tools' row: Snap and Fit for now, and where the gesture's words go.
fn toolbar_ui(s: &mut AppState, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        for tool in Tool::ALL {
            let hint = s
                .settings
                .shortcuts
                .hint(&format!("{} tool", tool.label()), tool.action());
            if ui
                .selectable_label(s.timeline.tool == tool, tool.label())
                .on_hover_text(hint)
                .clicked()
            {
                s.timeline.tool = tool;
            }
        }
        ui.separator();
        if ui
            .selectable_label(s.timeline.snapping, "Snap")
            .on_hover_text(s.settings.shortcuts.hint(
                "Snap to cuts, the playhead, In and Out",
                Action::ToggleSnapping,
            ))
            .clicked()
        {
            s.timeline.snapping = !s.timeline.snapping;
        }
        if ui
            .selectable_label(s.timeline.linked, "Linked")
            .on_hover_text(s.settings.shortcuts.hint(
                "Linked selection: a drag and Delete take a clip's linked partner too (Alt \
                 turns a drag the other way)",
                Action::LinkedSelection,
            ))
            .clicked()
        {
            s.timeline.linked = !s.timeline.linked;
        }
        if ui
            .button("Fit")
            .on_hover_text(
                s.settings
                    .shortcuts
                    .hint("The whole sequence", Action::FitTimeline),
            )
            .clicked()
        {
            s.timeline.view = None;
        }
        if let Some(doc) = &s.reframe.doc {
            let seq = doc.project.the_sequence();
            let clips: usize = seq.tracks.iter().map(|t| t.clips.len()).sum();
            ui.label(format!(
                "{} tracks, {clips} clips, {}",
                seq.tracks.len(),
                crate::transport::format_time(seq.end())
            ));
        }
        if let Some(words) = s.timeline.gesture.as_ref().and_then(gesture_words) {
            ui.label(words);
        }
        if let Some(d) = &s.timeline.drop {
            ui.label(crate::insert::drop_words(d));
        }
    });
}

/// What the gesture under way says: its step and how far, what a clamp
/// left out, or why core refused it.
fn gesture_words(g: &Gesture) -> Option<String> {
    let ask = g.ask.as_ref()?;
    let sign = if ask.by < Time::ZERO { "-" } else { "+" };
    let by = crate::transport::format_time(abs(ask.by));
    Some(match g.planned.as_ref()? {
        Ok((planned, _)) if planned.clamped != Time::ZERO => format!(
            "{} {sign}{by} (held back {})",
            g.label(),
            crate::transport::format_time(abs(planned.clamped))
        ),
        Ok(_) => format!("{} {sign}{by}", g.label()),
        Err(why) => format!("{}: {why}", g.label()),
    })
}

/// `t` without its sign.
fn abs(t: Time) -> Time {
    if t < Time::ZERO {
        Time::ZERO.checked_sub(t).unwrap_or(Time::ZERO)
    } else {
        t
    }
}

/// What a press at `pos` is on: a clip, its row's track, and the edge
/// within [`EDGE_PT`] of it, if the clip is wide enough to have one.
fn hit_at<'a>(
    project: &'a Project,
    rows: &[TrackId],
    lanes: Rect,
    view: View,
    pos: Pos2,
) -> Option<(&'a Clip, TrackId, Option<Edge>)> {
    let (_, track) = row_at(rows, lanes, pos)?;
    let t = project.track(track)?.1;
    let x = |at: Time| lanes.left() + view.x_of(at);
    let near = |c: &Clip| {
        let (x0, x1) = (x(c.at), x(c.end()));
        if x1 - x0 < 3.0 * EDGE_PT {
            None
        } else if (pos.x - x0).abs() <= EDGE_PT {
            Some(Edge::Head)
        } else if (pos.x - x1).abs() <= EDGE_PT {
            Some(Edge::Tail)
        } else {
            None
        }
    };
    // The clip under the pointer first, so that at a cut between two
    // clips the side the pointer is on takes the edge.
    let at = time_of_secs(view.secs_at(pos.x - lanes.left()));
    if let Some(c) = t.clip_at(at) {
        return Some((c, track, near(c)));
    }
    // In a gap, the edge of a clip within reach.
    t.clips
        .iter()
        .find_map(|c| near(c).map(|edge| (c, track, Some(edge))))
}

/// The clip whose end is the cut at `clip`'s `edge`, where another clip
/// of its track meets it: the clip a roll there rolls.
fn cut_at(project: &Project, track: TrackId, clip: &Clip, edge: Edge) -> Option<ClipId> {
    let t = project.track(track)?.1;
    match edge {
        Edge::Tail => t
            .clips
            .iter()
            .any(|n| n.at == clip.end())
            .then_some(clip.id),
        Edge::Head => t.clips.iter().find(|p| p.end() == clip.at).map(|p| p.id),
    }
}

/// The gesture a press at `pos` starts with the tool in hand, if any,
/// `alt` held or not; the select tool's move takes the selection when
/// the clip is in it, else selects the clip alone.
fn press(
    s: &mut AppState,
    project: &Project,
    rows: &[TrackId],
    lanes: Rect,
    view: View,
    (pos, alt): (Pos2, bool),
) -> Option<Gesture> {
    let (clip, track, edge) = hit_at(project, rows, lanes, view, pos)?;
    let kind = match (s.timeline.tool, edge) {
        (Tool::Select, Some(edge)) => Kind::Trim {
            clip: clip.id,
            edge,
            ripple: false,
        },
        (Tool::Select, None) => {
            unselect_keys(s);
            if !s.timeline.selection.contains(&clip.id) {
                s.timeline.selection.clear();
                s.timeline.selection.insert(clip.id);
            }
            Kind::Move {
                clips: s.timeline.selection.iter().copied().collect(),
                track,
            }
        }
        (Tool::Ripple, Some(edge)) => Kind::Trim {
            clip: clip.id,
            edge,
            ripple: true,
        },
        (Tool::Roll, Some(edge)) => Kind::Roll {
            clip: cut_at(project, track, clip, edge)?,
        },
        (Tool::Slip, _) => Kind::Slip { clip: clip.id },
        (Tool::Slide, _) => Kind::Slide { clip: clip.id },
        (Tool::Razor | Tool::Ripple | Tool::Roll, _) => return None,
    };
    let sequence = project.the_sequence();
    let from = on_grid(sequence, time_of_secs(view.secs_at(pos.x - lanes.left())));
    let (moving, mut except) = snap_edges(project, &kind, clip, edge);
    // A clip's linked partner moves with it, so its edges are no target,
    // unless the drag takes the clip alone (linked selection off, or Alt
    // at the press), when they are what puts the two back in line.
    let alone = s.timeline.linked == alt;
    if alone && let Kind::Move { clips, .. } = &kind {
        except.retain(|c| clips.contains(c));
    }
    Some(Gesture {
        kind,
        base: project.clone(),
        from,
        moving,
        except,
        ask: None,
        planned: None,
        snapped: None,
    })
}

/// What of a gesture of `kind`, pressed on `clip` (at its `edge`, if
/// any), snaps: the edges that move, each with whether it moves against
/// the pointer, and the clips whose edges are no target.
fn snap_edges(
    project: &Project,
    kind: &Kind,
    clip: &Clip,
    edge: Option<Edge>,
) -> (Vec<(Time, bool)>, Vec<ClipId>) {
    let partner = |id: ClipId| project.clip(id).and_then(|c| c.link);
    match kind {
        Kind::Move { clips, .. } => (
            vec![(clip.at, false), (clip.end(), false)],
            clips
                .iter()
                .flat_map(|c| [Some(*c), partner(*c)])
                .flatten()
                .collect(),
        ),
        // Core's ripple trim of a head holds the head where it is and
        // moves the tail by the opposite of the pointer's change (review
        // nit): that tail is what snaps.
        Kind::Trim {
            clip: id,
            edge,
            ripple,
        } => (
            vec![match (edge, ripple) {
                (Edge::Head, false) => (clip.at, false),
                (Edge::Head, true) => (clip.end(), true),
                (Edge::Tail, _) => (clip.end(), false),
            }],
            vec![*id],
        ),
        // The cut itself; both its clips' edges there move.
        Kind::Roll { .. } => (
            vec![match edge {
                Some(Edge::Head) => (clip.at, false),
                _ => (clip.end(), false),
            }],
            Vec::new(),
        ),
        Kind::Slide { clip: id } => (vec![(clip.at, false), (clip.end(), false)], vec![*id]),
        // A slip moves no edge.
        Kind::Slip { .. } => (Vec::new(), Vec::new()),
    }
}

/// The lanes' pointer: a click selects (or, with the razor, cuts), a
/// drag is the tool's gesture, planned on the project as it was at the
/// press each move and recorded as one step when let go; Escape leaves
/// it, changing nothing.
fn gestures(
    s: &mut AppState,
    ui: &egui::Ui,
    response: &egui::Response,
    project: &Project,
    rows: &[TrackId],
    lanes: Rect,
    view: View,
) {
    // A press a gesture was left in with Escape starts none until it is
    // let go.
    if s.timeline.cancelled && !ui.input(|i| i.pointer.primary_down()) {
        s.timeline.cancelled = false;
    }
    if s.timeline.gesture.is_some() && escaped(ui) {
        s.timeline.gesture = None;
        s.timeline.cancelled = true;
    }
    if response.drag_started() && !s.timeline.cancelled {
        // A change of the view still settling is kept first, as its own
        // step, and the gesture is planned on the project after it (review
        // finding 3): planned on the one drawn, its release would find the
        // project changed and keep nothing.
        s.end_look();
        let origin = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| response.interact_pointer_pos());
        let fresh = s.reframe.doc.as_ref().map(|d| d.project.clone());
        let alt = ui.input(|i| i.modifiers.alt);
        s.timeline.gesture = origin
            .zip(fresh)
            .and_then(|(o, p)| press(s, &p, rows, lanes, view, (o, alt)));
    }
    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(mut g) = s.timeline.gesture.take()
    {
        let sequence = g.base.the_sequence();
        let at = on_grid(sequence, time_of_secs(view.secs_at(pos.x - lanes.left())));
        let mut by = at.checked_sub(g.from).unwrap_or(Time::ZERO);
        g.snapped = None;
        if s.timeline.snapping {
            let from: Vec<Time> = g.moving.iter().map(|(t, _)| *t).collect();
            let targets = targets(&g.base, &g.except, &from, playhead(s));
            if let Some((snapped, line)) = nearest(&g.moving, by, &targets, view) {
                by = snapped;
                g.snapped = Some(line);
            }
        }
        let alt = ui.input(|i| i.modifiers.alt);
        let to = match &g.kind {
            Kind::Move { track, .. } => row_at(rows, lanes, pos)
                .map(|(_, t)| t)
                .filter(|t| t != track)
                .filter(|t| {
                    let kind = |id: TrackId| g.base.track(id).map(|(_, tr)| tr.kind);
                    kind(*t) == kind(*track)
                }),
            _ => None,
        };
        let ask = Ask {
            kind: g.kind.clone(),
            by,
            linked: s.timeline.linked != alt,
            to,
        };
        if g.ask.as_ref() != Some(&ask) {
            g.planned = if ask.by == Time::ZERO && ask.to.is_none() {
                None
            } else {
                Some(
                    plan(&g.base, &ask)
                        .map_err(|e| e.message)
                        .and_then(|planned| {
                            let mut p = g.base.clone();
                            if !planned.edits.is_empty() {
                                p.apply(&planned.edits).map_err(|e| e.problem.message)?;
                            }
                            Ok((planned, p))
                        }),
                )
            };
            g.ask = Some(ask);
        }
        s.timeline.gesture = Some(g);
    }
    if response.drag_stopped() {
        let g = s.timeline.gesture.take();
        if escaped(ui) || s.timeline.cancelled {
            return;
        }
        let Some(g) = g else {
            return;
        };
        let label = g.label();
        let (Some(ask), Some(Ok((planned, _)))) = (g.ask, g.planned) else {
            return;
        };
        let same = s
            .reframe
            .doc
            .as_ref()
            .is_some_and(|d| d.project.revision() == g.base.revision());
        if !same {
            // Something else edited the project during the drag (an agent,
            // say): its plan is of a project that is no longer there.
            refused(s, label, "the project changed during the drag; drag again");
            return;
        }
        if !planned.edits.is_empty() && s.edit(label, &planned.edits) {
            s.timeline.last = Some(ask);
        }
        return;
    }
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let hit = clip_under(project, rows, lanes, view, pos);
        match s.timeline.tool {
            Tool::Razor => {
                let Some((_, track)) = row_at(rows, lanes, pos) else {
                    return;
                };
                let sequence = project.the_sequence();
                let mut at = on_grid(sequence, time_of_secs(view.secs_at(pos.x - lanes.left())));
                if s.timeline.snapping {
                    at = razor_snap(project, track, at, playhead(s), view);
                }
                razor(s, at, track);
            }
            _ => {
                let shift = ui.input(|i| i.modifiers.shift);
                select(s, hit, shift);
            }
        }
    }
}

/// The razor at sequence time `at` on `track`: core's cut of the clip
/// there and its linked partner, one step.
pub fn razor(s: &mut AppState, at: Time, track: TrackId) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    match ops::razor(&doc.project, at, &[track]) {
        Ok(planned) if !planned.edits.is_empty() => {
            s.edit("Razor", &planned.edits);
        }
        // A razor on a cut, a clip's end or a gap: said, not silent
        // (review finding 8).
        Ok(_) => s.notices.push(
            Notice::new(NoticeKind::Edit, Severity::Info, "Razor: nothing cut")
                .impact("there is no clip under the razor there, only a cut, an end or a gap"),
        ),
        Err(e) => refused(s, "Razor", &e.message),
    }
}

/// Ctrl+K (M5.7): every unlocked track cut at the frame under the
/// playhead, one step, as the razor cuts one track; words when nothing
/// is there to cut.
pub fn razor_at_playhead(s: &mut AppState) {
    if crate::source_view::showing(s) {
        return;
    }
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let sequence = doc.project.the_sequence();
    let at = playhead(s);
    let at = sequence
        .rate
        .time_to_frame(at, Rounding::Floor)
        .and_then(|n| sequence.rate.frame_to_time(n))
        .unwrap_or(at);
    let tracks: Vec<TrackId> = sequence
        .tracks
        .iter()
        .filter(|t| !t.locked)
        .map(|t| t.id)
        .collect();
    match ops::razor(&doc.project, at, &tracks) {
        Ok(planned) if !planned.edits.is_empty() => {
            s.edit("Razor", &planned.edits);
        }
        Ok(_) => s.notices.push(
            Notice::new(NoticeKind::Edit, Severity::Info, "Razor: nothing cut")
                .impact("there is no clip under the playhead, only a cut, an end or a gap"),
        ),
        Err(e) => refused(s, "Razor", &e.message),
    }
}

/// The strip's trim handle let go at source time `t`: in a sequence,
/// core's trim of the focused clip's head or tail there, not rippling,
/// with its linked partner, so that its frames stay where they were and
/// its sound keeps with it (review finding 2); for one clip, M2's
/// `set_trim`.
pub fn trim_focused(s: &mut AppState, out: bool, t: Time) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let label = if out { "Move out" } else { "Move in" };
    if !s.sequence_mode() {
        let edits = if out { doc.set_out(t) } else { doc.set_in(t) };
        s.edit(label, &edits);
        return;
    }
    let clip = doc.clip();
    let (edge, from) = if out {
        (Edge::Tail, clip.source.end)
    } else {
        (Edge::Head, clip.source.start)
    };
    let by = t.checked_sub(from).unwrap_or(Time::ZERO);
    if by == Time::ZERO {
        return;
    }
    match ops::trim(&doc.project, clip.id, edge, by, false, true) {
        Ok(planned) if !planned.edits.is_empty() => {
            s.edit(label, &planned.edits);
        }
        Ok(_) => {}
        Err(e) => refused(s, label, &e.message),
    }
}

/// Delete (`ripple` false) lifts the selection, Shift+Delete ripple
/// deletes it, with the clips' linked partners while linked selection is
/// on, one step.
pub fn delete(s: &mut AppState, ripple: bool) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let clips: Vec<ClipId> = s.timeline.selection.iter().copied().collect();
    if clips.is_empty() {
        return;
    }
    let linked = s.timeline.linked;
    let (label, planned) = if ripple {
        (
            "Ripple delete",
            ops::ripple_delete(&doc.project, &clips, linked),
        )
    } else {
        ("Lift", ops::lift(&doc.project, &clips, linked))
    };
    match planned {
        Ok(planned) if !planned.edits.is_empty() => {
            if s.edit(label, &planned.edits) {
                s.timeline.selection.clear();
            }
        }
        Ok(_) => {}
        Err(e) => refused(s, label, &e.message),
    }
}

/// Alt+L (M5.9): the two clips selected linked, a video clip and an
/// audio clip of one media, one step, each first unlinked from another
/// partner; refused in words for another selection, and in core's words
/// where core refuses the pair (another media, two of one kind).
pub fn link_selected(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let project = &doc.project;
    let picked: Vec<&Clip> = s
        .timeline
        .selection
        .iter()
        .filter_map(|c| project.clip(*c))
        .collect();
    let [a, b] = picked[..] else {
        refused(
            s,
            "Link",
            &format!(
                "select two clips to link, a video clip and an audio clip of one media \
                 ({} selected)",
                picked.len()
            ),
        );
        return;
    };
    if a.link == Some(b.id) {
        s.notices.push(
            Notice::new(NoticeKind::Edit, Severity::Info, "Link: nothing to do")
                .impact(format!("clips {} and {} are linked already", a.id, b.id)),
        );
        return;
    }
    let mut edits = Vec::new();
    if b.link.is_some() {
        edits.push(Edit::SetLink {
            clip: b.id,
            link: None,
        });
    }
    edits.push(Edit::SetLink {
        clip: a.id,
        link: Some(b.id),
    });
    s.edit("Link clips", &edits);
}

/// Alt+U (M5.9): the clips selected unlinked from their partners, one
/// step; said when none is linked.
pub fn unlink_selected(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let project = &doc.project;
    let mut edits = Vec::new();
    let mut done: BTreeSet<ClipId> = BTreeSet::new();
    for id in &s.timeline.selection {
        let Some(c) = project.clip(*id) else {
            continue;
        };
        let Some(partner) = c.link else {
            continue;
        };
        if done.insert(c.id) && done.insert(partner) {
            edits.push(Edit::SetLink {
                clip: c.id,
                link: None,
            });
        }
    }
    if edits.is_empty() {
        s.notices.push(
            Notice::new(NoticeKind::Edit, Severity::Info, "Unlink: nothing to do")
                .impact("no clip selected is linked to another"),
        );
        return;
    }
    s.edit("Unlink clips", &edits);
}

/// Edit ▸ Clip's own sound (the M5.9 review's first finding): the
/// selected video clips' own sound off, or on where every one's is off
/// already, one step ("Clip sound off", "Clip sound on"); said when no
/// video clip is selected. Audio clips are their sound and are left
/// alone.
pub fn clip_sound_selected(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let project = &doc.project;
    let picked: Vec<&Clip> = s
        .timeline
        .selection
        .iter()
        .filter(|c| {
            project
                .track_of(**c)
                .is_some_and(|(_, t)| t.kind == TrackKind::Video)
        })
        .filter_map(|c| project.clip(*c))
        .collect();
    if picked.is_empty() {
        s.notices.push(
            Notice::new(
                NoticeKind::Edit,
                Severity::Info,
                "Clip's own sound: nothing to do",
            )
            .impact("no video clip is selected; an audio clip is its sound"),
        );
        return;
    }
    let on = picked.iter().all(|c| !c.audio.is_on());
    let want = if on { ClipAudio::ON } else { ClipAudio::OFF };
    let edits: Vec<Edit> = picked
        .iter()
        .filter(|c| c.audio != want)
        .map(|c| Edit::SetClip {
            clip: c.id,
            at: None,
            start: None,
            end: None,
            track: None,
            audio: Some(want),
        })
        .collect();
    s.edit(
        if on {
            "Clip sound on"
        } else {
            "Clip sound off"
        },
        &edits,
    );
}

/// Alt+S (M5.9): each clip selected that is out of sync with its linked
/// partner moved back by its offset, alone, with core's `move_clips`
/// (what is where it lands is overwritten, as a move's is), one step;
/// where both clips of a pair are selected the sound moves to the
/// picture. Refused in words where a move would start a clip before the
/// sequence's start, which core's clamp would leave out of sync.
pub fn sync_selected(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let project = doc.project.clone();
    let selection = &s.timeline.selection;
    let mut moves: Vec<(ClipId, Time)> = Vec::new();
    for id in selection {
        let Some(c) = project.clip(*id) else {
            continue;
        };
        let Some(offset) = sync_offset(&project, c).filter(|o| *o != Time::ZERO) else {
            continue;
        };
        let video = project
            .track_of(c.id)
            .is_some_and(|(_, t)| t.kind == TrackKind::Video);
        if video && c.link.is_some_and(|p| selection.contains(&p)) {
            continue;
        }
        moves.push((c.id, offset));
    }
    if moves.is_empty() {
        s.notices.push(
            Notice::new(
                NoticeKind::Edit,
                Severity::Info,
                "Move into sync: nothing to do",
            )
            .impact("the clips selected are in sync with their linked clips"),
        );
        return;
    }
    let mut work = project;
    let mut edits = Vec::new();
    for (clip, offset) in moves {
        let back = Time::ZERO.checked_sub(offset).unwrap_or(Time::ZERO);
        let planned = match ops::move_clips(&work, &[clip], back, None, false) {
            Ok(p) => p,
            Err(e) => return refused(s, "Move into sync", &e.message),
        };
        if planned.clamped != Time::ZERO {
            return refused(
                s,
                "Move into sync",
                &format!(
                    "clip {clip} would start before the sequence's start; slip it into sync \
                     instead (the slip tool, with Alt)"
                ),
            );
        }
        if let Err(e) = work.apply(&planned.edits) {
            return refused(s, "Move into sync", &e.problem.message);
        }
        edits.extend(planned.edits);
    }
    s.edit("Move into sync", &edits);
}

/// `+V` or `+A` (M5.9): an empty track of `kind` added after the others,
/// so a video track on top and an audio track at the bottom, one step;
/// core refuses a 17th of a kind in words.
pub fn add_track(s: &mut AppState, kind: TrackKind) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let sequence = doc.project.the_sequence().id;
    let label = match kind {
        TrackKind::Video => "Add video track",
        TrackKind::Audio => "Add audio track",
    };
    s.edit(
        label,
        &[Edit::AddTrack {
            sequence,
            track: spherecut_core::project::Track {
                id: TrackId::NEW,
                kind,
                clips: Vec::new(),
                name: String::new(),
                muted: false,
                locked: false,
            },
            index: None,
        }],
    );
}

/// A track's `×` (M5.9): the track removed, one step, when it holds no
/// clip; one that holds clips is refused in words naming it, and core
/// refuses the last video track.
pub fn remove_track(s: &mut AppState, track: TrackId) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let sequence = doc.project.the_sequence();
    let Some(t) = sequence.tracks.iter().find(|t| t.id == track) else {
        return;
    };
    let label = sequence.track_label(t);
    if !t.clips.is_empty() {
        let n = t.clips.len();
        return refused(
            s,
            "Remove track",
            &format!(
                "{label} holds {n} clip{}: only an empty track is removed; lift or move its \
                 clips first",
                if n == 1 { "" } else { "s" }
            ),
        );
    }
    s.edit("Remove track", &[Edit::RemoveTrack { track }]);
}

/// An operation core refused, as the Edit notice says a refused edit.
fn refused(s: &mut AppState, label: &str, why: &str) {
    s.notices.push(
        Notice::new(
            NoticeKind::Edit,
            Severity::Warning,
            format!("{label}: not done"),
        )
        .impact(crate::stitch::drawable(why)),
    );
}

/// Zoom and pan over the tracks: Ctrl and the wheel (or a pinch) zoom
/// about the pointer, the wheel and Shift and the wheel pan. egui gives
/// Ctrl and the wheel as a zoom, and Shift and the wheel as a sideways
/// scroll.
fn navigate(s: &AppState, ui: &egui::Ui, tracks: Rect, view: &mut View, end: f64) {
    let Some(pos) = ui.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    if !tracks.contains(pos) || s.timeline.rename.is_some() {
        return;
    }
    let x = pos.x - tracks.left();
    let (zoom, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
    if zoom != 1.0 {
        view.zoom_about(f64::from(zoom), x, end, tracks.width());
    }
    let pan = scroll.x + scroll.y;
    if pan != 0.0 {
        view.pan(-pan, end, tracks.width());
    }
}

/// Zoom the pane by `factor` about the pointer (or its middle): `+` and
/// `-`.
pub fn zoom_keys(s: &mut AppState, factor: f64, pointer: Option<Pos2>) {
    let (Some(rect), Some(doc)) = (s.timeline.rect, &s.reframe.doc) else {
        return;
    };
    let end = doc.project.the_sequence().end().to_secs_f64();
    let mut view = s
        .timeline
        .view
        .unwrap_or_else(|| View::fit(end, rect.width()));
    let x = pointer.map_or(rect.width() / 2.0, |p| p.x - rect.left());
    view.zoom_about(factor, x, end, rect.width());
    s.timeline.view = Some(view);
}

/// Whether the pointer is over the pane's tracks.
pub fn hovered(s: &AppState, pointer: Option<Pos2>) -> bool {
    shown(s) && matches!((s.timeline.rect, pointer), (Some(r), Some(p)) if r.contains(p))
}

/// The wheel over the headers scrolls the rows, kept within them.
fn scroll_rows(s: &mut AppState, ui: &egui::Ui, header: Rect, rows: &[TrackId], height: f32) {
    let over = ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|p| header.contains(p));
    let mut scroll = s.timeline.scroll;
    if over && s.timeline.rename.is_none() {
        scroll -= ui.input(|i| i.smooth_scroll_delta.y);
    }
    s.timeline.scroll = clamp_scroll(scroll, rows.len(), height);
}

/// `scroll` within the rows: from none to the last row's bottom at the
/// viewport's, or none when they fit.
pub fn clamp_scroll(scroll: f32, rows: usize, height: f32) -> f32 {
    let most = (rows as f32 * TRACK_PT - height).max(0.0);
    scroll.clamp(0.0, most)
}

/// The rows' rect: the `viewport`'s top moved up by `scroll`, down to the
/// last row's bottom or the viewport's, whichever is lower.
pub fn scrolled(viewport: Rect, scroll: f32, rows: usize) -> Rect {
    let top = viewport.top() - scroll;
    let bottom = (top + rows as f32 * TRACK_PT).max(viewport.bottom());
    Rect::from_min_max(pos2(viewport.left(), top), pos2(viewport.right(), bottom))
}

fn row_rect(lanes: Rect, row: usize) -> Rect {
    let top = lanes.top() + row as f32 * TRACK_PT;
    Rect::from_min_max(pos2(lanes.left(), top), pos2(lanes.right(), top + TRACK_PT))
}

fn clip_rect(lanes: Rect, view: View, row: usize, at: Time, end: Time) -> Rect {
    let r = row_rect(lanes, row);
    let x0 = lanes.left() + view.x_of(at);
    let x1 = lanes.left() + view.x_of(end);
    Rect::from_x_y_ranges(
        x0..=x1.max(x0 + 1.0),
        r.top() + GAP_PT..=r.bottom() - GAP_PT,
    )
}

/// The row under `pos`, if any.
pub fn row_at(rows: &[TrackId], lanes: Rect, pos: Pos2) -> Option<(usize, TrackId)> {
    if !lanes.contains(pos) {
        return None;
    }
    let row = ((pos.y - lanes.top()) / TRACK_PT).floor() as usize;
    rows.get(row).map(|t| (row, *t))
}

/// The clip under `pos`, if any.
fn clip_under(
    project: &Project,
    rows: &[TrackId],
    lanes: Rect,
    view: View,
    pos: Pos2,
) -> Option<ClipId> {
    let (_, track) = row_at(rows, lanes, pos)?;
    let t = time_of_secs(view.secs_at(pos.x - lanes.left()));
    project.track(track)?.1.clip_at(t).map(|c| c.id)
}

/// A click of the select tool: `hit` alone selected, or with Shift added
/// to the selection or taken from it; a click on no clip clears it. A
/// clip selected takes Delete from the strip's keys: the selection made
/// last wins (review finding 7).
fn select(s: &mut AppState, hit: Option<ClipId>, shift: bool) {
    if hit.is_some() {
        unselect_keys(s);
    }
    if hit.is_some() || !shift {
        s.timeline.marker = None;
    }
    let sel = &mut s.timeline.selection;
    match (hit, shift) {
        (Some(c), true) => {
            if !sel.remove(&c) {
                sel.insert(c);
            }
        }
        (Some(c), false) => {
            sel.clear();
            sel.insert(c);
        }
        (None, false) => sel.clear(),
        (None, true) => {}
    }
}

/// The strip's keys unselected, as a clip is selected.
fn unselect_keys(s: &mut AppState) {
    if let Some(doc) = &mut s.reframe.doc {
        doc.selection.clear();
    }
}

fn paint_clip(
    p: &egui::Painter,
    r: Rect,
    kind: TrackKind,
    name: &str,
    selected: bool,
    linked: bool,
    muted: bool,
) {
    let hue = match kind {
        TrackKind::Video => 0.58,
        TrackKind::Audio => 0.33,
    };
    let value = if selected { 0.72 } else { 0.48 };
    let saturation = if muted { 0.1 } else { 0.45 };
    let fill: Color32 = egui::ecolor::Hsva::new(hue, saturation, value, 1.0).into();
    p.rect_filled(r, 3.0, fill);
    let inside = p.with_clip_rect(r.shrink(1.0).intersect(p.clip_rect()));
    if r.width() >= NAME_FROM_PT {
        inside.text(
            pos2(r.left().max(p.clip_rect().left()) + 4.0, r.top() + 2.0),
            egui::Align2::LEFT_TOP,
            name,
            FontId::proportional(11.0),
            Color32::WHITE,
        );
    }
    if linked {
        // A link's mark: two rings at the clip's lower left.
        let c = pos2(r.left() + 7.0, r.bottom() - 6.0);
        let ring = Stroke::new(1.2, Color32::from_rgb(250, 220, 120));
        inside.circle_stroke(c, 2.5, ring);
        inside.circle_stroke(c + vec2(3.5, 0.0), 2.5, ring);
    }
    let edge = if selected {
        Color32::from_rgb(250, 210, 60)
    } else {
        Color32::from_gray(12)
    };
    p.rect_stroke(r, 3.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
}

/// A clip's offset from its linked partner (`+3f`), at its top right
/// in red, where the two are out of sync.
fn paint_offset(p: &egui::Painter, r: Rect, words: &str) {
    let inside = p.with_clip_rect(r.shrink(1.0).intersect(p.clip_rect()));
    let font = FontId::proportional(11.0);
    let at = pos2(r.right().min(p.clip_rect().right()) - 3.0, r.top() + 2.0);
    let galley = p.layout_no_wrap(words.to_owned(), font, Color32::WHITE);
    let back = Rect::from_min_size(at - vec2(galley.size().x, 0.0), galley.size()).expand(1.0);
    inside.rect_filled(back, 2.0, Color32::from_rgb(190, 40, 40));
    inside.galley(back.min + vec2(1.0, 1.0), galley, Color32::WHITE);
}

/// A video clip's pictures at its two ends, under its name: its first
/// frame's at its left and its last's at its right, each the nearest of
/// its file's [`crate::peeks::Peek`], where the clip is wide enough.
fn paint_thumbs(
    p: &egui::Painter,
    r: Rect,
    clip: &Clip,
    peek: &crate::peeks::Peek,
    texture: &egui::TextureHandle,
) {
    let h = (r.height() - 15.0).max(0.0);
    let w = h * 2.0;
    if h < 8.0 || r.width() < w + 4.0 {
        return;
    }
    let rows = peek.thumbs.len().max(1) as f32;
    let draw = |secs: f64, left: f32| {
        let Some(k) = peek.nearest(secs) else {
            return;
        };
        let uv = Rect::from_min_max(
            pos2(0.0, k as f32 / rows),
            pos2(1.0, (k as f32 + 1.0) / rows),
        );
        let at = Rect::from_min_size(pos2(left, r.bottom() - h - 2.0), vec2(w, h));
        p.image(texture.id(), at, uv, Color32::WHITE);
    };
    draw(clip.source.start.to_secs_f64(), r.left() + 2.0);
    if r.width() >= 2.0 * w + 6.0 {
        let last = clip.source.end.to_secs_f64() - 1e-6;
        draw(last, r.right() - w - 2.0);
    }
}

/// An audio clip's waveform: its file's peaks over the clip's source,
/// one line a point, about the clip's middle.
fn paint_wave(p: &egui::Painter, r: Rect, clip: &Clip, peek: &crate::peeks::Peek, view: View) {
    if peek.wave.is_empty() {
        return;
    }
    let clip_rect = p.clip_rect();
    let (x0, x1) = (
        r.left().max(clip_rect.left()),
        r.right().min(clip_rect.right()),
    );
    let mid = r.center().y + 4.0;
    let reach = (r.height() / 2.0 - 7.0).max(1.0);
    let stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(220, 255, 220, 170));
    let start = clip.source.start.to_secs_f64();
    let rate = f64::from(crate::peeks::WAVE_RATE);
    let mut x = x0.floor();
    while x < x1 {
        let secs = start + f64::from(x - r.left()) / view.pt_per_s;
        let k = (secs * rate).floor();
        if k >= 0.0
            && let Some(peak) = peek.wave.get(k as usize)
        {
            let d = f32::from(*peak) / 255.0 * reach;
            if d >= 0.5 {
                p.vline(x + 0.5, mid - d..=mid + d, stroke);
            }
        }
        x += 1.0;
    }
}

/// Each track's name and its mute and lock switches, top to bottom as
/// [`rows`] has them; a double click on a name renames the track, Enter
/// keeping the name and Escape leaving it.
fn headers_ui(
    s: &mut AppState,
    ui: &mut egui::Ui,
    header: Rect,
    project: &Project,
    rows: &[TrackId],
) {
    let sequence = project.the_sequence();
    let mut edits: Vec<(&'static str, Edit)> = Vec::new();
    // The ruler's corner: a track added (M5.9).
    let corner = Rect::from_min_size(header.min, vec2(header.width(), RULER_PT));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(corner.shrink2(vec2(4.0, 1.0)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(child.clip_rect().intersect(corner));
    let add = |ui: &mut egui::Ui, text: &str, hover: &str| {
        ui.add(egui::Button::new(text).small())
            .on_hover_text(hover)
            .clicked()
    };
    let mut added = None;
    if add(&mut child, "+V", "Add a video track, on top") {
        added = Some(TrackKind::Video);
    }
    if add(&mut child, "+A", "Add an audio track, at the bottom") {
        added = Some(TrackKind::Audio);
    }
    let mut removed = None;
    // The headers scroll with their rows, under the ruler's corner.
    let shown = Rect::from_min_max(pos2(header.left(), header.top() + RULER_PT), header.max);
    for (row, id) in rows.iter().enumerate() {
        let Some(track) = sequence.tracks.iter().find(|t| t.id == *id) else {
            continue;
        };
        let top = shown.top() - s.timeline.scroll + row as f32 * TRACK_PT;
        let r = Rect::from_min_size(pos2(header.left(), top), vec2(header.width(), TRACK_PT));
        if !r.intersects(shown) {
            continue;
        }
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(r.shrink2(vec2(4.0, 6.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.set_clip_rect(child.clip_rect().intersect(shown));
        let label = sequence.track_label(track);
        match &mut s.timeline.rename {
            Some((t, name)) if *t == track.id => {
                let field = child.add(egui::TextEdit::singleline(name).desired_width(64.0));
                if field.lost_focus() {
                    let keep = child.input(|i| i.key_pressed(egui::Key::Enter));
                    let name = std::mem::take(name);
                    s.timeline.rename = None;
                    if keep && name != track.name {
                        edits.push((
                            "Rename track",
                            Edit::SetTrack {
                                track: track.id,
                                name: Some(name),
                                muted: None,
                                locked: None,
                            },
                        ));
                    }
                } else {
                    field.request_focus();
                }
            }
            _ => {
                let name = child.add(
                    egui::Label::new(egui::RichText::new(&label).monospace())
                        .sense(egui::Sense::click()),
                );
                if name.double_clicked() {
                    s.timeline.rename = Some((track.id, track.name.clone()));
                }
            }
        }
        // The target switch (M5.6): where `,`, `.` and a dropped cut go.
        let targeted = crate::insert::resolve(
            project,
            track.kind,
            s.timeline.targets[match track.kind {
                TrackKind::Video => 0,
                TrackKind::Audio => 1,
            }],
        ) == Some(track.id);
        let target = child
            .selectable_label(targeted, "T")
            .on_hover_text(match track.kind {
                TrackKind::Video => format!("Target {label}: , . and a dropped cut put clips here"),
                TrackKind::Audio => format!("Target {label}: a cut's linked sound goes here"),
            });
        if target.clicked() {
            crate::insert::toggle_target(s, track.id, track.kind);
        }
        let mute = child
            .selectable_label(track.muted, "M")
            .on_hover_text(format!("Mute {label}"));
        if mute.clicked() {
            edits.push((
                if track.muted {
                    "Unmute track"
                } else {
                    "Mute track"
                },
                Edit::SetTrack {
                    track: track.id,
                    name: None,
                    muted: Some(!track.muted),
                    locked: None,
                },
            ));
        }
        let lock = child
            .selectable_label(track.locked, "L")
            .on_hover_text(format!("Lock {label}"));
        if lock.clicked() {
            edits.push((
                if track.locked {
                    "Unlock track"
                } else {
                    "Lock track"
                },
                Edit::SetTrack {
                    track: track.id,
                    name: None,
                    muted: None,
                    locked: Some(!track.locked),
                },
            ));
        }
        let remove = child
            .add(egui::Button::new("×").small().frame(false))
            .on_hover_text(format!("Remove {label} (an empty track only)"));
        if remove.clicked() {
            removed = Some(track.id);
        }
    }
    for (label, edit) in edits {
        s.edit(label, &[edit]);
    }
    if let Some(kind) = added {
        add_track(s, kind);
    }
    if let Some(track) = removed {
        remove_track(s, track);
    }
}

/// The ruler: ticks at a fifth of the labelled step, the In and Out, and
/// the scrub: a click seeks exactly, a drag seeks to keyframes as it
/// moves and exactly once let go, playback paused meanwhile.
fn ruler_ui(s: &mut AppState, ui: &mut egui::Ui, ruler: Rect, view: View) {
    let response = ui.interact(
        ruler,
        egui::Id::unique("timeline-ruler"),
        egui::Sense::click_and_drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Slider, ui.is_enabled(), "Timeline ruler")
    });
    let p = ui.painter_at(ruler);
    p.rect_filled(ruler, 0.0, Color32::from_gray(34));
    let step = tick_step(view.pt_per_s);
    let minor = step / 5.0;
    let last = view.secs_at(ruler.width());
    let mut k = (view.left_s / minor).floor() as i64;
    while (k as f64) * minor <= last {
        let t = k as f64 * minor;
        let x = ruler.left() + ((t - view.left_s) * view.pt_per_s) as f32;
        let major = k.rem_euclid(5) == 0;
        let tall = if major { 10.0 } else { 4.0 };
        p.vline(
            x,
            ruler.bottom() - tall..=ruler.bottom(),
            Stroke::new(1.0, Color32::from_gray(150)),
        );
        if major {
            p.text(
                pos2(x + 3.0, ruler.top() + 2.0),
                egui::Align2::LEFT_TOP,
                crate::transport::format_time(time_of_secs(t)),
                FontId::monospace(10.0),
                Color32::from_gray(200),
            );
        }
        k += 1;
    }
    // The saved In and Out, and the span between them shaded.
    let [mark_in, mark_out] = marks(s);
    let mx = |t: Time| ruler.left() + view.x_of(t);
    if let (Some(a), Some(b)) = (mark_in, mark_out) {
        let span = Rect::from_x_y_ranges(mx(a)..=mx(b), ruler.y_range());
        p.rect_filled(span, 0.0, Color32::from_rgba_unmultiplied(90, 140, 220, 50));
    }
    for (t, word) in [(mark_in, "In"), (mark_out, "Out")] {
        if let Some(t) = t {
            let x = mx(t);
            p.vline(
                x,
                ruler.y_range(),
                Stroke::new(1.5, Color32::from_rgb(90, 140, 220)),
            );
            p.text(
                pos2(x + 2.0, ruler.bottom() - 2.0),
                egui::Align2::LEFT_BOTTOM,
                word,
                FontId::proportional(9.0),
                Color32::from_rgb(150, 190, 250),
            );
        }
    }
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let project = doc.project.clone();
    let sequence = project.the_sequence();
    let rate = sequence.rate;
    let time_at = |pos: Pos2| on_rate(rate, time_of_secs(view.secs_at(pos.x - ruler.left())));
    // The sequence's markers (M5.9): a flag each, the one dragged where
    // it is drawn now, the one selected lit, a name beside it.
    let drawn_at = |m: &Marker| match s.timeline.marker_drag {
        Some((id, _, to)) if id == m.id => to,
        _ => m.at,
    };
    let markers = shown_markers(&project);
    for m in markers {
        let x = mx(drawn_at(m));
        if x < ruler.left() - MARKER_HIT_PT || x > ruler.right() + MARKER_HIT_PT {
            continue;
        }
        let selected = s.timeline.marker == Some(m.id);
        let fill = if selected {
            Color32::from_rgb(255, 210, 120)
        } else {
            Color32::from_rgb(230, 150, 40)
        };
        let top = ruler.top() + 1.0;
        p.add(egui::Shape::convex_polygon(
            vec![
                pos2(x - 5.0, top),
                pos2(x + 5.0, top),
                pos2(x, top + MARKER_PT),
            ],
            fill,
            Stroke::new(1.0, if selected { Color32::WHITE } else { fill }),
        ));
        if !m.name.is_empty() {
            p.text(
                pos2(x + 6.0, top),
                egui::Align2::LEFT_TOP,
                &m.name,
                FontId::proportional(9.0),
                Color32::from_rgb(255, 220, 160),
            );
        }
        // A hover-only widget per marker, for its name in the tree.
        let r = Rect::from_center_size(
            pos2(x, ruler.center().y),
            vec2(2.0 * MARKER_HIT_PT, ruler.height()),
        )
        .intersect(ruler);
        let label = marker_label(m);
        let w = ui.interact(
            r,
            egui::Id::unique(("timeline-marker", m.id)),
            egui::Sense::hover(),
        );
        w.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
    }
    // The marker under a point of the ruler: the nearest within reach.
    let hit = |pos: Pos2| -> Option<&Marker> {
        markers
            .iter()
            .map(|m| (m, (mx(m.at) - pos.x).abs()))
            .filter(|(_, d)| *d <= MARKER_HIT_PT)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(m, _)| m)
    };
    rename_marker_ui(s, ui, ruler, view, &project);
    let pressed = ui.input(|i| i.pointer.press_origin());
    if response.drag_started() {
        if let Some(m) = pressed.and_then(&hit) {
            // The marker picked up is the last selection, as a click's
            // (the M5.9 review's sixth finding).
            s.timeline.selection.clear();
            unselect_keys(s);
            s.timeline.marker = Some(m.id);
            s.timeline.marker_drag = Some((m.id, m.at, m.at));
        } else {
            let playing = s.snapshot.want_play;
            s.end_look();
            if playing {
                s.toggle_play();
            }
            s.timeline.scrub = Some(playing);
        }
    }
    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        if let Some((id, from, _)) = s.timeline.marker_drag {
            let mut to = time_at(pos).max(Time::ZERO);
            if s.timeline.snapping {
                let mut targets = targets(&project, &[], &[], playhead(s));
                // Not onto where it was.
                if let Some(k) = targets.iter().position(|t| *t == from) {
                    targets.remove(k);
                }
                if let Some((by, _)) = nearest(&[(to, false)], Time::ZERO, &targets, view) {
                    to = to.checked_add(by).unwrap_or(to).max(Time::ZERO);
                }
            }
            s.timeline.marker_drag = Some((id, from, to));
        } else if s.timeline.scrub.is_some() {
            let t = time_at(pos);
            seek_to(s, t, SeekMode::Keyframe);
        }
    }
    if response.drag_stopped() {
        if let Some((marker, from, to)) = s.timeline.marker_drag.take() {
            if to != from {
                s.edit(
                    "Move marker",
                    &[Edit::SetMarker {
                        marker,
                        at: Some(to),
                        name: None,
                    }],
                );
            }
        } else {
            if let Some(pos) = response.interact_pointer_pos() {
                let t = time_at(pos);
                seek_to(s, t, SeekMode::Exact);
            }
            if s.timeline.scrub.take() == Some(true) {
                s.toggle_play();
            }
        }
    } else if response.double_clicked()
        && let Some(m) = response.interact_pointer_pos().and_then(&hit)
    {
        s.timeline.marker = Some(m.id);
        s.timeline.marker_rename = Some((m.id, m.name.clone()));
    } else if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        if let Some(m) = hit(pos) {
            // A click on a marker selects it: Delete takes it off.
            s.timeline.selection.clear();
            unselect_keys(s);
            s.timeline.marker = Some(m.id);
        } else {
            let t = time_at(pos);
            seek_to(s, t, SeekMode::Exact);
        }
    }
}

/// How a sequence marker is named in the window's tree: "Marker 3 at
/// 0:01.000" and its name, if any.
pub fn marker_label(m: &Marker) -> String {
    let at = crate::transport::format_time(m.at);
    if m.name.is_empty() {
        format!("Marker {} at {at}", m.id)
    } else {
        format!("Marker {} at {at}: {}", m.id, m.name)
    }
}

/// The name field of the sequence marker being renamed, over the ruler
/// at the marker: Enter keeps it as one step, Escape or a click away
/// leaves it.
fn rename_marker_ui(
    s: &mut AppState,
    ui: &mut egui::Ui,
    ruler: Rect,
    view: View,
    project: &Project,
) {
    let Some((id, _)) = &s.timeline.marker_rename else {
        return;
    };
    let Some(m) = project.the_sequence().marker(*id) else {
        s.timeline.marker_rename = None;
        return;
    };
    let x = (ruler.left() + view.x_of(m.at)).clamp(ruler.left(), ruler.right() - 120.0);
    let r = Rect::from_min_size(pos2(x, ruler.top()), vec2(120.0, ruler.height()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
    let Some((_, name)) = &mut s.timeline.marker_rename else {
        return;
    };
    let field = child.add(
        egui::TextEdit::singleline(name)
            .desired_width(116.0)
            .hint_text("Marker name"),
    );
    if field.lost_focus() {
        let keep = child.input(|i| i.key_pressed(egui::Key::Enter));
        let name = std::mem::take(name);
        s.timeline.marker_rename = None;
        if keep && name != m.name {
            s.edit("Rename marker", &[Edit::Rename { id: m.id.0, name }]);
        }
    } else {
        field.request_focus();
    }
}

/// The sequence's saved In and Out (M5.9, D130): what I and O set, and
/// what the loop and the Export window take.
pub fn marks(s: &AppState) -> [Option<Time>; 2] {
    s.reframe.doc.as_ref().map_or([None; 2], |d| {
        // One clip takes its trim: its sequence's pair is kept, not shown
        // (the M5.9 review's second finding).
        if d.project.is_one_clip() {
            return [None; 2];
        }
        let r = d.project.the_sequence().range;
        [r.start, r.end]
    })
}

/// `I` and `O` in a sequence: the sequence's saved In or Out at the
/// playhead (Out at the end of the frame under it, so that frame is the
/// last in), one step each. An In at or after the Out takes the Out
/// away, and an Out at or before the In the In, so the pair stays a span.
pub fn set_mark(s: &mut AppState, out: bool) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let sequence = doc.project.the_sequence();
    let t = on_grid(sequence, playhead(s));
    let mut range = sequence.range;
    if out {
        let t = t.checked_add(sequence.rate.frame_duration()).unwrap_or(t);
        range.end = Some(t);
        if range.start.is_some_and(|a| a >= t) {
            range.start = None;
        }
    } else {
        range.start = Some(t);
        if range.end.is_some_and(|b| b <= t) {
            range.end = None;
        }
    }
    if range == sequence.range {
        return;
    }
    let edit = Edit::SetRange {
        sequence: sequence.id,
        range,
    };
    s.edit(if out { "Set out" } else { "Set in" }, &[edit]);
}

/// Alt+X in a sequence: its saved In and Out cleared, one step.
pub fn clear_range(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let sequence = doc.project.the_sequence();
    if sequence.range.is_empty() {
        return;
    }
    let edit = Edit::SetRange {
        sequence: sequence.id,
        range: InOut::NONE,
    };
    s.edit("Clear In and Out", &[edit]);
}

/// `M` in a sequence (M5.9): a marker of the sequence's at the
/// playhead's frame, unnamed, one step; it is selected, so Delete takes
/// it back off.
pub fn add_marker(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let sequence = doc.project.the_sequence();
    let at = on_grid(sequence, playhead(s));
    let edit = Edit::AddSequenceMarker {
        sequence: sequence.id,
        marker: Marker {
            id: MarkerId::NEW,
            at,
            name: String::new(),
        },
    };
    if s.edit("Add marker", &[edit])
        && let Some(doc) = &s.reframe.doc
    {
        // The newest id is the one just given.
        let made = doc
            .project
            .the_sequence()
            .markers
            .iter()
            .map(|m| m.id)
            .max();
        s.timeline.selection.clear();
        s.timeline.marker = made;
    }
}

/// Delete with a sequence marker the last selection: it removed, one
/// step.
pub fn delete_marker(s: &mut AppState) {
    let Some(marker) = s.timeline.marker else {
        return;
    };
    if s.edit("Delete marker", &[Edit::RemoveMarker { marker }]) {
        s.timeline.marker = None;
    }
}

/// The sequence's markers' times, for the previous and next marker keys
/// and the snaps; none for one clip, whose sequence's markers are kept,
/// not shown (the M5.9 review's second finding).
pub fn marker_times(project: &Project) -> Vec<Time> {
    shown_markers(project).iter().map(|m| m.at).collect()
}

/// The sequence's markers the window shows: all of them, but none for
/// one clip.
fn shown_markers(project: &Project) -> &[Marker] {
    if project.is_one_clip() {
        return &[];
    }
    &project.the_sequence().markers
}

/// The times a snap lands on: each clip's head and tail, but those of
/// `except` and those where a `moving` edge started (the clips at a cut
/// a roll moves, a moved clip's linked partner), the `playhead` on its
/// frame, the sequence's saved In and Out, and its markers (M5.9).
fn targets(project: &Project, except: &[ClipId], moving: &[Time], playhead: Time) -> Vec<Time> {
    let sequence = project.the_sequence();
    let mut out: Vec<Time> = sequence
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .filter(|c| !except.contains(&c.id))
        .flat_map(|c| [c.at, c.end()])
        .filter(|t| !moving.contains(t))
        .collect();
    // The playhead on the frame it shows: while playing it is between
    // frames, and an edge snapped there would be off the grid (review
    // finding 8).
    out.push(on_grid(sequence, playhead));
    if !project.is_one_clip() {
        out.extend([sequence.range.start, sequence.range.end].iter().flatten());
    }
    out.extend(marker_times(project));
    out
}

/// The times a cut dropped from the bin snaps to: every clip's head and
/// tail, the playhead on its frame, the saved In and Out (M5.6), and
/// the sequence's markers (M5.9).
pub(crate) fn snap_targets(project: &Project, playhead: Time) -> Vec<Time> {
    targets(project, &[], &[], playhead)
}

/// Where the razor clicked at `at` on `track` cuts, snapped: to a target
/// within reach, but none of the track's own heads and tails, where
/// core's razor cuts nothing (review finding 8). `playhead` as
/// [`targets`] takes it.
fn razor_snap(project: &Project, track: TrackId, at: Time, playhead: Time, view: View) -> Time {
    let edges = track_edges(project, track);
    let mut targets = targets(project, &[], &[], playhead);
    targets.retain(|t| !edges.contains(t));
    match nearest(&[(at, false)], Time::ZERO, &targets, view) {
        Some((by, _)) => at.checked_add(by).unwrap_or(at),
        None => at,
    }
}

/// The times of `track`'s clips' heads and tails.
fn track_edges(project: &Project, track: TrackId) -> Vec<Time> {
    project.track(track).map_or_else(Vec::new, |(_, t)| {
        t.clips.iter().flat_map(|c| [c.at, c.end()]).collect()
    })
}

/// `by` changed so that the `moving` edge nearest a target, moved by it,
/// lands on that target, when one is within [`SNAP_PT`] on screen; with
/// the target, for its line.
pub(crate) fn nearest(
    moving: &[(Time, bool)],
    by: Time,
    targets: &[Time],
    view: View,
) -> Option<(Time, Time)> {
    let reach = f64::from(SNAP_PT) / view.pt_per_s;
    let mut best: Option<(f64, Time, Time)> = None;
    for &(m, against) in moving {
        let at = if against {
            m.checked_sub(by)
        } else {
            m.checked_add(by)
        };
        let Ok(at) = at else {
            continue;
        };
        for t in targets {
            let Ok(d) = t.checked_sub(at) else {
                continue;
            };
            let far = d.to_secs_f64().abs();
            let snapped = if against {
                by.checked_sub(d)
            } else {
                by.checked_add(d)
            };
            if far <= reach && best.is_none_or(|(b, _, _)| far < b) {
                best = Some((far, snapped.unwrap_or(by), *t));
            }
        }
    }
    best.map(|(_, by, t)| (by, t))
}

#[cfg(test)]
mod tests {
    use spherecut_core::project::{
        Caps, ClipAudio, Fingerprint, INITIAL_VIEW, Media, MediaId, MediaVideo, Range, Source,
        Stabilize, Track,
    };
    use spherecut_testkit::control::must_fail;

    use super::*;

    const R: FrameRate = FrameRate::FPS_30;

    fn at(n: i64) -> Time {
        R.frame_to_time(n).unwrap()
    }

    /// 100 points a second: a snap reaches 0.08 s, under 3 frames.
    const VIEW: View = View {
        left_s: 0.0,
        pt_per_s: 100.0,
    };

    /// V1 holds a 10 s file's clip cut at frame 180 (6 s); V2, above it,
    /// the file's frames 0 to 149 at frame 90 (3 s to 8 s).
    fn project() -> (Project, TrackId, TrackId) {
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
                rate: R,
                duration: Time::from_secs(10),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        };
        let mut p = Project::untitled(media, INITIAL_VIEW).unwrap();
        let v1 = p.the_sequence().tracks[0].id;
        let cut = ops::razor(&p, at(180), &[v1]).unwrap();
        p.apply(&cut.edits).unwrap();
        let sequence = p.the_sequence().id;
        p.apply(&[Edit::AddTrack {
            sequence,
            track: Track {
                id: TrackId::NEW,
                kind: TrackKind::Video,
                clips: Vec::new(),
                name: String::new(),
                muted: false,
                locked: false,
            },
            index: None,
        }])
        .unwrap();
        let v2 = p.the_sequence().tracks[1].id;
        let clip = Clip {
            id: ClipId::NEW,
            media: p.media()[0].id,
            source: Range {
                start: Time::ZERO,
                end: at(150),
            },
            at: at(90),
            markers: Vec::new(),
            view: INITIAL_VIEW.anim(Time::ZERO),
            link: None,
            audio: ClipAudio::ON,
        };
        p.apply(&[Edit::AddClip { track: v2, clip }]).unwrap();
        (p, v1, v2)
    }

    /// The razor before the review: every edge and the playhead as it is.
    fn old_razor_snap(p: &Project, at: Time, playhead: Time) -> Time {
        let mut targets: Vec<Time> = p
            .the_sequence()
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .flat_map(|c| [c.at, c.end()])
            .collect();
        targets.push(playhead);
        match nearest(&[(at, false)], Time::ZERO, &targets, VIEW) {
            Some((by, _)) => at.checked_add(by).unwrap(),
            None => at,
        }
    }

    /// Whether core's razor at `t` on `track` cuts anything.
    fn cuts(p: &Project, t: Time, track: TrackId) -> bool {
        !ops::razor(p, t, &[track]).unwrap().edits.is_empty()
    }

    /// Review finding 8: the razor near its own track's cut doesn't snap
    /// onto it, where core cuts nothing, but still snaps to another
    /// track's edge; the playhead it snaps to while playing is on the
    /// frame grid. Controls: the razor before the review lands on the cut
    /// and cuts nothing, and off the grid.
    #[test]
    fn the_razor_snaps_where_it_cuts_on_the_grid() {
        let (p, v1, v2) = project();
        let sequence = p.the_sequence();
        let clicked = at(181);
        let t = razor_snap(&p, v1, clicked, Time::ZERO, VIEW);
        assert_eq!(t, clicked, "the razor snapped onto its track's cut");
        assert!(cuts(&p, t, v1));
        let old = old_razor_snap(&p, clicked, Time::ZERO);
        assert_eq!(old, at(180));
        must_fail("the old razor beside its cut", cuts(&p, old, v1));

        // Another track's head is a target: V2's at frame 90.
        assert_eq!(razor_snap(&p, v1, at(92), Time::ZERO, VIEW), at(90));
        // And V1's cut is one for V2.
        assert_eq!(razor_snap(&p, v2, at(181), Time::ZERO, VIEW), at(180));

        // The playhead between frames 120 and 121, as playing leaves it.
        let playhead = time_of_secs(4.012);
        let t = razor_snap(&p, v1, at(122), playhead, VIEW);
        assert_eq!(t, at(120));
        assert_eq!(on_grid(sequence, t), t);
        let old = old_razor_snap(&p, at(122), playhead);
        must_fail("the old razor on the grid", on_grid(sequence, old) == old);
    }

    /// Review nit: a ripple trim of a head snaps the tail, the edge core
    /// moves (it holds the head and moves the tail by the opposite of the
    /// pointer's change), so that the trimmed clip ends on the target.
    /// Control: snapping the head, as before, ends it off the target.
    #[test]
    fn a_ripple_head_trim_snaps_its_tail() {
        let (p, v1, _) = project();
        let clip = p.track(v1).unwrap().1.clips[0].clone();
        let kind = Kind::Trim {
            clip: clip.id,
            edge: Edge::Head,
            ripple: true,
        };
        let (moving, except) = snap_edges(&p, &kind, &clip, Some(Edge::Head));
        assert_eq!(
            (moving.clone(), except),
            (vec![(at(180), true)], vec![clip.id])
        );
        // The pointer 31 frames on: the tail to frame 149, 2 from a
        // target at 147; another at 30 is 1 from where the head would go.
        let targets = [at(30), at(147)];
        let by = at(31);
        let end = |by: Time| {
            let planned = ops::trim(&p, clip.id, Edge::Head, by, true, true).unwrap();
            let mut q = p.clone();
            q.apply(&planned.edits).unwrap();
            q.clip(clip.id).unwrap().end()
        };
        let (snapped, line) = nearest(&moving, by, &targets, VIEW).unwrap();
        assert_eq!((snapped, line), (at(33), at(147)));
        assert_eq!(end(snapped), at(147), "the trimmed clip ends on the target");
        let (old, _) = nearest(&[(clip.at, false)], by, &targets, VIEW).unwrap();
        must_fail("the head snapped", end(old) == at(147));
    }

    /// An offset is signed whole frames at the sequence's rate, or signed
    /// seconds where it isn't a whole number of frames (M5.9); a linked
    /// clip moved alone is out of sync by the move, its partner by the
    /// opposite, and a clip with no partner has none. Control: a move of
    /// the pair together leaves both in sync.
    #[test]
    fn a_pair_moved_apart_is_out_of_sync_by_the_move() {
        assert_eq!(offset_words(at(3), R), "+3f");
        assert_eq!(
            offset_words(Time::ZERO.checked_sub(at(12)).unwrap(), R),
            "-12f"
        );
        assert_eq!(offset_words(time_of_secs(0.05), R), "+0.050s");
        assert_eq!(offset_words(Time::ZERO, R), "+0f");

        let (mut p, v1, _) = project();
        let sequence = p.the_sequence().id;
        p.apply(&[Edit::AddTrack {
            sequence,
            track: Track {
                id: TrackId::NEW,
                kind: TrackKind::Audio,
                clips: Vec::new(),
                name: String::new(),
                muted: false,
                locked: false,
            },
            index: None,
        }])
        .unwrap();
        let a1 = p.the_sequence().tracks[2].id;
        let picture = p.track(v1).unwrap().1.clips[0].clone();
        let mut sound = picture.clone();
        sound.id = ClipId::NEW;
        sound.view = INITIAL_VIEW.anim(Time::ZERO);
        sound.link = Some(picture.id);
        p.apply(&[Edit::AddClip {
            track: a1,
            clip: sound,
        }])
        .unwrap();
        let sound = p.track(a1).unwrap().1.clips[0].id;
        let offset = |p: &Project, c: ClipId| sync_offset(p, p.clip(c).unwrap());
        assert_eq!(offset(&p, sound), Some(Time::ZERO));
        let other = p.the_sequence().tracks[1].clips[0].id;
        assert_eq!(offset(&p, other), None, "no partner");

        let apart = ops::move_clips(&p, &[sound], at(3), None, false).unwrap();
        let mut q = p.clone();
        q.apply(&apart.edits).unwrap();
        assert_eq!(offset(&q, sound), Some(at(3)));
        assert_eq!(
            offset(&q, picture.id),
            Some(Time::ZERO.checked_sub(at(3)).unwrap())
        );
        assert!(clip_label(&q, q.clip(sound).unwrap()).ends_with("(+3f out of sync)"));

        let together = ops::move_clips(&p, &[sound], at(3), None, true).unwrap();
        let mut r = p.clone();
        r.apply(&together.edits).unwrap();
        must_fail(
            "a pair moved together is out of sync",
            offset(&r, sound) != Some(Time::ZERO),
        );
    }

    /// Review finding 11: the rows scroll under the ruler, kept within
    /// them, and the row under the pointer is the scrolled one.
    #[test]
    fn the_rows_scroll_within_themselves() {
        let viewport = Rect::from_min_size(pos2(0.0, 100.0), vec2(300.0, 100.0));
        let rows: Vec<TrackId> = (0..6).map(|_| TrackId::NEW).collect();
        // Six rows of 40 in 100: at most 140.
        assert_eq!(clamp_scroll(-5.0, 6, 100.0), 0.0);
        assert_eq!(clamp_scroll(500.0, 6, 100.0), 140.0);
        // Two rows fit: none.
        assert_eq!(clamp_scroll(30.0, 2, 100.0), 0.0);
        let lanes = scrolled(viewport, 120.0, rows.len());
        assert_eq!((lanes.top(), lanes.bottom()), (-20.0, 220.0));
        // The viewport's top shows row 3, its bottom row 5.
        let top = row_at(&rows, lanes, pos2(10.0, 101.0)).map(|r| r.0);
        let bottom = row_at(&rows, lanes, pos2(10.0, 199.0)).map(|r| r.0);
        assert_eq!((top, bottom), (Some(3), Some(5)));
        assert_eq!(row_rect(lanes, 3).top(), 100.0);
        // Unscrolled, as before.
        let lanes = scrolled(viewport, 0.0, rows.len());
        assert_eq!(
            row_at(&rows, lanes, pos2(10.0, 101.0)).map(|r| r.0),
            Some(0)
        );
    }
}
