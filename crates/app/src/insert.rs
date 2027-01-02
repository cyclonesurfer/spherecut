//! Insert and overwrite from the source (m5-plan 6.2, M5.6): `,` inserts
//! and `.` overwrites the source view's In to Out (its whole media where
//! one is unset) at the timeline's playhead, and a cut dragged from a bin
//! row or from the source view's bar does the same where it is let go
//! over the tracks: an overwrite, or an insert with Ctrl held.
//!
//! **Targets.** Each track's header has a target switch: the video track
//! targeted takes the clip, and the audio track targeted its linked sound
//! when the media has sound. At most one track of each kind is targeted;
//! until one is switched, the first of its kind is. A drop on a video
//! track's row puts the clip on that track instead.
//!
//! **One step.** Each cut is core's `insert` or `overwrite` of a new clip
//! whose view is the one a new project's clip gets
//! ([`InitialView::anim`](spherecut_core::project::InitialView::anim) at
//! its source's start), applied as one undo step named "Insert" or
//! "Overwrite". A project of one clip that becomes two switches to the
//! sequence path, as any edit does (`crate::sequence`).
//!
//! **A drag.** While a cut is held over the tracks, the pane draws the
//! project core's plan of it makes, as M5.5's gestures draw theirs; its
//! head and tail snap to cuts, the playhead and In and Out as a moved
//! clip's do, with Snap on.

use egui::{Pos2, Rect};
use spherecut_core::Time;
use spherecut_core::project::timeline::{self as ops, Cut, Planned};
use spherecut_core::project::{
    Clip, ClipAudio, ClipId, INITIAL_VIEW, MediaId, Problem, Project, Range, TrackId, TrackKind,
};
use spherecut_media::doctor::Severity;

use crate::app::AppState;
use crate::notices::{Notice, NoticeKind};
use crate::timeline_pane::{View, on_grid, row_at, time_of_secs};

/// The step an insert makes, as the Edit menu names it.
pub const INSERT: &str = "Insert";
/// The step an overwrite makes.
pub const OVERWRITE: &str = "Overwrite";

/// Which track of a kind is targeted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Target {
    /// The first track of the kind, until one is switched.
    #[default]
    First,
    Track(TrackId),
    /// None of the kind.
    Off,
}

/// The track of `kind` that `target` names in `project`: the first of
/// its kind for [`Target::First`], and for a track gone or of another
/// kind.
pub fn resolve(project: &Project, kind: TrackKind, target: Target) -> Option<TrackId> {
    let first = || {
        project
            .the_sequence()
            .tracks
            .iter()
            .find(|t| t.kind == kind)
            .map(|t| t.id)
    };
    match target {
        Target::First => first(),
        Target::Track(id) => match project.track(id) {
            Some((_, t)) if t.kind == kind => Some(id),
            _ => first(),
        },
        Target::Off => None,
    }
}

fn slot(kind: TrackKind) -> usize {
    match kind {
        TrackKind::Video => 0,
        TrackKind::Audio => 1,
    }
}

/// The track of `kind` targeted now.
pub fn targeted(s: &AppState, kind: TrackKind) -> Option<TrackId> {
    let doc = s.reframe.doc.as_ref()?;
    resolve(&doc.project, kind, s.timeline.targets[slot(kind)])
}

/// `track`'s target switch flipped: targeted, or no track of its kind
/// when it was.
pub fn toggle_target(s: &mut AppState, track: TrackId, kind: TrackKind) {
    let on = targeted(s, kind) == Some(track);
    s.timeline.targets[slot(kind)] = if on {
        Target::Off
    } else {
        Target::Track(track)
    };
}

/// A media's cut, carried by a drag from the bin or the source view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutDrag {
    pub media: MediaId,
    pub range: Range,
}

/// What a cut asks of core: an insert or an overwrite of `range` of
/// `media` at `at` on `track`, its linked sound on `audio`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Put {
    pub insert: bool,
    pub media: MediaId,
    pub range: Range,
    pub at: Time,
    pub track: TrackId,
    pub audio: Option<TrackId>,
}

impl Put {
    /// The step's name.
    pub fn label(&self) -> &'static str {
        if self.insert { INSERT } else { OVERWRITE }
    }
}

/// The clip a cut of `range` of `media` lays down: its id, place and
/// link left for core, and the view a new project's clip gets.
pub fn new_clip(media: MediaId, range: Range) -> Clip {
    Clip {
        id: ClipId::NEW,
        media,
        source: range,
        at: Time::ZERO,
        markers: Vec::new(),
        view: INITIAL_VIEW.anim(range.start),
        link: None,
        audio: ClipAudio::ON,
    }
}

/// Core's plan of `put` on `project`.
pub fn plan(project: &Project, put: &Put) -> Result<Planned, Problem> {
    let cut = Cut {
        clip: new_clip(put.media, put.range),
        audio: put.audio,
    };
    if put.insert {
        ops::insert(project, put.track, put.at, &cut)
    } else {
        ops::overwrite(project, put.track, put.at, &cut)
    }
}

/// Whether `media`'s file has sound: from the bin's facts, else `true`
/// when the source player that has it open plays its sound; `None`
/// while neither knows. The player's word is taken only when it says
/// yes: it says no for a file with sound whose output couldn't open (no
/// device), which would lose the linked sound (the M5.6 review's fourth
/// finding).
pub fn has_sound(s: &AppState, media: MediaId) -> Option<bool> {
    let m = s.reframe.doc.as_ref()?.project.media_by_id(media)?;
    if let Some(f) = s.bin.facts(m) {
        return Some(f.audio);
    }
    let o = s.source.showing.as_ref()?;
    (o.media.path == m.path && o.snapshot.has_audio).then_some(true)
}

/// `range` of `media` with its length made whole frames of the
/// sequence, as core cuts on its grid (`timeline::on_sequence_grid`, the
/// M5.6 review's second finding); or why not, in words.
pub fn gridded(project: &Project, media: MediaId, range: Range) -> Result<Range, String> {
    let m = project
        .media_by_id(media)
        .ok_or("the media isn't in the project")?;
    ops::on_sequence_grid(range, m.video.duration, project.the_sequence().rate)
        .ok_or_else(|| "the cut is shorter than one frame of the sequence".to_owned())
}

/// The cut of `media`'s `range` as a [`Put`] at `at`, on `track` or the
/// video track targeted, its sound on the audio track targeted when the
/// file has sound; or why not, in words.
fn put_of(
    s: &AppState,
    insert: bool,
    media: MediaId,
    range: Range,
    at: Time,
    track: Option<TrackId>,
) -> Result<Put, String> {
    let track = track
        .or_else(|| targeted(s, TrackKind::Video))
        .ok_or("no video track is targeted: switch one's T on")?;
    let project = &s.reframe.doc.as_ref().ok_or("no project is open")?.project;
    let range = gridded(project, media, range)?;
    let audio = match targeted(s, TrackKind::Audio) {
        None => None,
        Some(a) => match has_sound(s, media) {
            Some(true) => Some(a),
            Some(false) => None,
            None => return Err("the file's streams are still being read: try again".into()),
        },
    };
    Ok(Put {
        insert,
        media,
        range,
        at,
        track,
        audio,
    })
}

/// `put` planned and applied as one step, or the refusal said.
fn apply(s: &mut AppState, put: &Put) -> bool {
    let Some(doc) = &s.reframe.doc else {
        return false;
    };
    match plan(&doc.project, put) {
        Ok(planned) if !planned.edits.is_empty() => {
            let done = s.edit(put.label(), &planned.edits);
            if done {
                s.timeline.last_put = Some(put.clone());
            }
            done
        }
        Ok(_) => false,
        Err(e) => {
            refused(s, put.label(), &e.message);
            false
        }
    }
}

fn refused(s: &mut AppState, label: &str, why: &str) {
    s.notices.refuse(
        Notice::new(
            NoticeKind::Edit,
            Severity::Warning,
            format!("{label}: not done"),
        )
        .impact(why.to_owned()),
    );
}

/// `,` (`insert`) or `.`: the source's cut at the timeline's playhead on
/// the targeted tracks, one step. Whether it was made.
pub fn put_source(s: &mut AppState, insert: bool) -> bool {
    let label = if insert { INSERT } else { OVERWRITE };
    let Some((media, range)) = crate::source_view::cut(s) else {
        refused(s, label, "the source's Out isn't after its In");
        return false;
    };
    let Some(doc) = &s.reframe.doc else {
        return false;
    };
    let at = on_grid(
        doc.project.the_sequence(),
        crate::timeline_pane::playhead(s),
    );
    match put_of(s, insert, media, range, at, None) {
        Ok(put) => {
            let done = apply(s, &put);
            // The playhead after the new clip, as an editor's does, so
            // that the next `,` follows it rather than going before it.
            if done {
                let length = put.range.end.checked_sub(put.range.start).ok();
                s.timeline.seek_after = length.and_then(|l| put.at.checked_add(l).ok());
            }
            done
        }
        Err(why) => {
            refused(s, label, &why);
            false
        }
    }
}

/// The cut a bin row's drag carries: the media's kept In to Out in the
/// source view, else its whole.
pub fn drag_of(s: &AppState, media: MediaId) -> Option<CutDrag> {
    let m = s.reframe.doc.as_ref()?.project.media_by_id(media)?;
    let marks = s.source.kept(&m.path).map_or([None; 2], |k| k.marks);
    Some(CutDrag {
        media,
        range: crate::source_view::range_of(m, marks)?,
    })
}

/// A cut held over the tracks: what it would make, drawn until let go.
#[derive(Debug)]
pub struct Drop {
    pub put: Result<Put, String>,
    pub planned: Option<Result<(Planned, Project), String>>,
    /// Where a snap took the head or tail, for its line.
    pub snapped: Option<Time>,
    /// The project it was planned on.
    revision: u64,
}

/// A cut dragged over the lanes (`response`, the tracks' rows in
/// `lanes` drawn through `view`): planned each pass at the pointer, its
/// head and tail snapped, and let go as one step.
pub(crate) fn drop_ui(
    s: &mut AppState,
    ui: &egui::Ui,
    response: &egui::Response,
    rows: &[TrackId],
    lanes: Rect,
    view: View,
) {
    let released = response.dnd_release_payload::<CutDrag>();
    let held = released
        .clone()
        .or_else(|| response.dnd_hover_payload::<CutDrag>());
    let Some(cut) = held else {
        s.timeline.drop = None;
        return;
    };
    let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else {
        return;
    };
    let insert = ui.input(|i| i.modifiers.command);
    let mut d = drop_at(s, &cut, pos, insert, rows, lanes, view);
    // The project as it was when the cut first came over the tracks: a
    // change since (an agent's, an undo) drops the cut at its release
    // (the M5.6 review's fifth finding).
    if let Some(held) = &s.timeline.drop {
        d.revision = held.revision;
    }
    if released.is_some() {
        s.timeline.drop = None;
        let Some(doc) = &s.reframe.doc else {
            return;
        };
        match d.put {
            Ok(put) if doc.project.revision() == d.revision => {
                apply(s, &put);
            }
            Ok(put) => refused(
                s,
                put.label(),
                "the project changed during the drag; drag again",
            ),
            Err(why) => refused(s, if insert { INSERT } else { OVERWRITE }, &why),
        }
        return;
    }
    s.timeline.drop = Some(d);
}

/// What `cut` held at `pos` makes: at the sequence's frame under the
/// pointer, its head or tail snapped to a target within reach, on the
/// video track under it (else the one targeted), planned.
fn drop_at(
    s: &AppState,
    cut: &CutDrag,
    pos: Pos2,
    insert: bool,
    rows: &[TrackId],
    lanes: Rect,
    view: View,
) -> Drop {
    let Some(doc) = &s.reframe.doc else {
        return Drop {
            put: Err("no project".into()),
            planned: None,
            snapped: None,
            revision: 0,
        };
    };
    let project = &doc.project;
    let sequence = project.the_sequence();
    let mut at = on_grid(sequence, time_of_secs(view.secs_at(pos.x - lanes.left())));
    let mut snapped = None;
    if s.timeline.snapping {
        let range = gridded(project, cut.media, cut.range).unwrap_or(cut.range);
        let length = range.end.checked_sub(range.start).unwrap_or(Time::ZERO);
        let tail = at.checked_add(length).unwrap_or(at);
        let targets =
            crate::timeline_pane::snap_targets(project, crate::timeline_pane::playhead(s));
        if let Some((by, line)) =
            crate::timeline_pane::nearest(&[(at, false), (tail, false)], Time::ZERO, &targets, view)
        {
            at = at.checked_add(by).unwrap_or(at);
            snapped = Some(line);
        }
    }
    let at = at.max(Time::ZERO);
    let track = row_at(rows, lanes, pos).map(|(_, t)| t).filter(|t| {
        project
            .track(*t)
            .is_some_and(|(_, tr)| tr.kind == TrackKind::Video)
    });
    let put = put_of(s, insert, cut.media, cut.range, at, track);
    let planned = put.as_ref().ok().map(|put| {
        plan(project, put)
            .map_err(|e| e.message)
            .and_then(|planned| {
                let mut p = project.clone();
                if !planned.edits.is_empty() {
                    p.apply(&planned.edits).map_err(|e| e.problem.message)?;
                }
                Ok((planned, p))
            })
    });
    Drop {
        put,
        planned,
        snapped,
        revision: project.revision(),
    }
}

/// What the cut held over the tracks says, for the pane's tools row.
pub fn drop_words(d: &Drop) -> String {
    match (&d.put, &d.planned) {
        (Ok(put), Some(Ok(_))) => format!(
            "{} at {}{}",
            put.label(),
            crate::transport::format_time(put.at),
            if put.insert { "" } else { " (Ctrl: insert)" }
        ),
        (Ok(put), Some(Err(why))) => format!("{}: {why}", put.label()),
        (Err(why), _) => why.clone(),
        (Ok(put), None) => put.label().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use spherecut_core::FrameRate;
    use spherecut_core::project::{
        Caps, Edit, Fingerprint, Media, MediaVideo, Source, Stabilize, Track,
    };

    use super::*;

    fn at(n: i64) -> Time {
        FrameRate::FPS_30.frame_to_time(n).unwrap()
    }

    fn media(name: &str) -> Media {
        Media {
            id: MediaId::NEW,
            path: format!("/tmp/{name}.mp4").into(),
            fingerprint: Fingerprint {
                bytes: 1,
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 384,
                height: 192,
                rate: FrameRate::FPS_30,
                duration: at(30),
            },
            source: Source::Equirect {},
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        }
    }

    /// A project of one clip on V1, with V2 over it and A1.
    fn project() -> Project {
        let mut p = Project::untitled(media("a"), INITIAL_VIEW).unwrap();
        let sequence = p.the_sequence().id;
        let track = |kind| Track {
            id: TrackId::NEW,
            kind,
            clips: Vec::new(),
            name: String::new(),
            muted: false,
            locked: false,
        };
        p.apply(&[
            Edit::AddTrack {
                sequence,
                track: track(TrackKind::Video),
                index: None,
            },
            Edit::AddTrack {
                sequence,
                track: track(TrackKind::Audio),
                index: None,
            },
        ])
        .unwrap();
        p
    }

    /// The first track of a kind is targeted until one is switched; a
    /// track gone or of the other kind reads as the first; Off is none.
    #[test]
    fn a_target_names_its_track_or_the_first_of_its_kind() {
        let p = project();
        let tracks: Vec<(TrackId, TrackKind)> = p
            .the_sequence()
            .tracks
            .iter()
            .map(|t| (t.id, t.kind))
            .collect();
        let of = |kind| {
            tracks
                .iter()
                .filter(|(_, k)| *k == kind)
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
        };
        let (video, audio) = (of(TrackKind::Video), of(TrackKind::Audio));
        assert_eq!(video.len(), 2);
        let v = |t| resolve(&p, TrackKind::Video, t);
        assert_eq!(v(Target::First), Some(video[0]));
        assert_eq!(v(Target::Track(video[1])), Some(video[1]));
        assert_eq!(v(Target::Track(audio[0])), Some(video[0]));
        assert_eq!(v(Target::Track(TrackId(999))), Some(video[0]));
        assert_eq!(v(Target::Off), None);
        assert_eq!(resolve(&p, TrackKind::Audio, Target::First), Some(audio[0]));
    }

    /// A put is core's insert or overwrite of a new clip with a new
    /// project's view at its source's start, its sound linked on the
    /// audio track given.
    #[test]
    fn a_put_is_cores_insert_or_overwrite_of_a_new_clip() {
        let mut p = project();
        p.apply(&[Edit::AddMedia { media: media("b") }]).unwrap();
        let b = p.media()[1].id;
        let v1 = p.the_sequence().tracks[0].id;
        let a1 = p
            .the_sequence()
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Audio)
            .unwrap()
            .id;
        let range = Range {
            start: at(3),
            end: at(9),
        };
        for insert in [true, false] {
            let put = Put {
                insert,
                media: b,
                range,
                at: at(12),
                track: v1,
                audio: Some(a1),
            };
            let cut = Cut {
                clip: Clip {
                    id: ClipId::NEW,
                    media: b,
                    source: range,
                    at: Time::ZERO,
                    markers: Vec::new(),
                    view: INITIAL_VIEW.anim(at(3)),
                    link: None,
                    audio: ClipAudio::ON,
                },
                audio: Some(a1),
            };
            let want = if insert {
                ops::insert(&p, v1, at(12), &cut)
            } else {
                ops::overwrite(&p, v1, at(12), &cut)
            };
            assert_eq!(plan(&p, &put), want);
            assert_eq!(put.label(), if insert { INSERT } else { OVERWRITE });
        }
    }
}
