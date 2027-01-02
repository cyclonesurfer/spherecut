//! The editing operations of a timeline (m5-plan 3.4, DECISIONS D121).
//!
//! Each operation is a function from a project and its arguments to the
//! list of [`Edit`]s that [`Project::apply`] applies as one undo step, so
//! the window and agents make the same lists. They use only `AddClip`,
//! `RemoveClip`, `SetClip` and `SetLink`, whose inverses undo them
//! exactly.
//!
//! An operation builds its list on a copy of the project, applying and
//! validating each edit as it goes, so every list it returns
//! applies, edit by edit, to the project it was planned on, and an edit
//! that needs a clip the list adds (linking two halves of a razor cut)
//! names the id `apply` will give it: ids are handed out in order from
//! the project's counter, so applying the list to that project gives the
//! same ids the copy did. Plan on the project the list will be applied
//! to, and apply it before anything else changes that project.
//!
//! Shared rules: a locked track is never changed (asking to change one
//! of its clips is refused, `in_use`); a linked partner follows its clip
//! unless the call says `linked: false`; an edge pushed past its media's
//! ends, a neighbour, the sequence's start or a clip's one frame minimum
//! is clamped, and [`Planned::clamped`] says by how much; snapping is the
//! caller's (it chooses the times), never the model's.

use super::edit::{Edit, Ids};
use super::validate::{Code, Problem};
use super::{
    Clip, ClipAudio, ClipId, MarkerId, Project, Range, SequenceId, Track, TrackId, TrackKind,
};
use crate::time::{FrameRate, Rounding, Time};

/// An operation's edits, and how much of what was asked didn't fit.
#[derive(Debug, Clone, PartialEq)]
pub struct Planned {
    /// Apply them as one list (one undo step). May be empty when the
    /// clamp left nothing to do; `Project::apply` refuses an empty list,
    /// so check first.
    pub edits: Vec<Edit>,
    /// The part of the asked move or trim left out, with the ask's sign;
    /// zero when all of it fitted.
    pub clamped: Time,
}

/// A clip's edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// Its start: the in point, and where it starts in the sequence.
    Head,
    /// Its end: the out point.
    Tail,
}

/// What [`overwrite`] and [`insert`] lay down: a clip (its id, `at` and
/// `link` are set by the operation) and, if given, an audio track for its
/// linked sound, cut from the same media over the same range.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    pub clip: Clip,
    pub audio: Option<TrackId>,
}

fn fail<T>(code: Code, message: impl Into<String>) -> Result<T, Problem> {
    Err(Problem::new(code, message))
}

fn add(a: Time, b: Time) -> Result<Time, Problem> {
    a.checked_add(b)
        .map_err(|e| Problem::new(Code::OutOfRange, format!("a time out of range: {e}")))
}

fn sub(a: Time, b: Time) -> Result<Time, Problem> {
    a.checked_sub(b)
        .map_err(|e| Problem::new(Code::OutOfRange, format!("a time out of range: {e}")))
}

fn neg(a: Time) -> Time {
    Time::ZERO.checked_sub(a).unwrap_or(Time::ZERO)
}

fn abs(a: Time) -> Time {
    if a < Time::ZERO { neg(a) } else { a }
}

/// `d` held to `limit` in size (`limit` >= 0), and what was left out.
fn clamp(d: Time, limit: Time) -> (Time, Time) {
    let limit = limit.max(Time::ZERO);
    if abs(d) <= limit {
        return (d, Time::ZERO);
    }
    let kept = if d < Time::ZERO { neg(limit) } else { limit };
    (kept, sub(d, kept).unwrap_or(Time::ZERO))
}

/// A copy of `c` as a new clip: every id 0, no link.
fn fresh(c: &Clip) -> Clip {
    let mut c = c.clone();
    c.id = ClipId::NEW;
    c.link = None;
    for m in &mut c.markers {
        m.id = MarkerId::NEW;
    }
    for k in &mut c.view.orientation.keys {
        k.id = super::KeyId::NEW;
    }
    for k in &mut c.view.fov.keys {
        k.id = super::KeyId::NEW;
    }
    for k in &mut c.view.projection.keys {
        k.id = super::KeyId::NEW;
    }
    c
}

/// Builds an operation's list on a copy of the project, each edit applied
/// and the copy validated before the next (the module's note).
struct Builder {
    work: Project,
    edits: Vec<Edit>,
}

impl Builder {
    fn new(p: &Project) -> Builder {
        Builder {
            work: p.clone(),
            edits: Vec::new(),
        }
    }

    /// Apply `e` to the copy and keep it; returns it as applied, new ids
    /// filled in.
    fn push(&mut self, e: Edit) -> Result<Edit, Problem> {
        let mut applied = e.clone();
        self.work.apply_one(&mut applied, Ids::Fresh)?;
        self.work.validate()?;
        self.edits.push(e);
        Ok(applied)
    }

    fn done(self, clamped: Time) -> Planned {
        Planned {
            edits: self.edits,
            clamped,
        }
    }

    fn clip(&self, id: ClipId) -> Result<Clip, Problem> {
        match self.work.clip(id) {
            Some(c) => Ok(c.clone()),
            None => fail(Code::NotFound, format!("there is no clip {id}")),
        }
    }

    fn track(&self, id: TrackId) -> Result<Track, Problem> {
        match self.work.track(id) {
            Some((_, t)) => Ok(t.clone()),
            None => fail(Code::NotFound, format!("there is no track {id}")),
        }
    }

    /// The track holding `clip`, refused when locked.
    fn open_track_of(&self, clip: ClipId) -> Result<(SequenceId, Track), Problem> {
        let Some((s, t)) = self.work.track_of(clip) else {
            return fail(Code::NotFound, format!("there is no clip {clip}"));
        };
        if t.locked {
            return fail(
                Code::InUse,
                format!("clip {clip} is on track {}, which is locked", t.id),
            );
        }
        Ok((s.id, t.clone()))
    }

    fn frame(&self, sequence: SequenceId) -> Time {
        let rate = self
            .work
            .sequences()
            .iter()
            .find(|s| s.id == sequence)
            .map(|s| s.rate.as_rational());
        rate.and_then(|r| r.recip().ok())
            .map(Time::seconds)
            .unwrap_or(Time::ZERO)
    }

    fn media_len(&self, c: &Clip) -> Time {
        self.work
            .media_by_id(c.media)
            .map_or(Time::ZERO, |m| m.video.duration)
    }

    /// The linked partner of `c`, if it is on an unlocked track.
    fn partner(&self, c: &Clip) -> Option<Clip> {
        let p = c.link?;
        let (_, t) = self.work.track_of(p)?;
        if t.locked {
            return None;
        }
        self.work.clip(p).cloned()
    }

    fn set(&mut self, clip: ClipId, at: Option<Time>, range: Option<Range>) -> Result<(), Problem> {
        self.push(Edit::SetClip {
            clip,
            at,
            start: range.map(|r| r.start),
            end: range.map(|r| r.end),
            track: None,
            audio: None,
        })?;
        Ok(())
    }

    /// Move every clip of `sequence`'s unlocked tracks starting at or after
    /// `from`, but those in `skip`, by `d`: right to left for a move right,
    /// left to right for a move left, so each lands where nothing is.
    fn shift(
        &mut self,
        sequence: SequenceId,
        from: Time,
        d: Time,
        skip: &[ClipId],
    ) -> Result<(), Problem> {
        if d == Time::ZERO {
            return Ok(());
        }
        let Some(s) = self.work.sequences().iter().find(|s| s.id == sequence) else {
            return fail(Code::NotFound, format!("there is no sequence {sequence}"));
        };
        let mut moving: Vec<(Time, ClipId)> = s
            .tracks
            .iter()
            .filter(|t| !t.locked)
            .flat_map(|t| &t.clips)
            .filter(|c| c.at >= from && !skip.contains(&c.id))
            .map(|c| (c.at, c.id))
            .collect();
        moving.sort();
        if d > Time::ZERO {
            moving.reverse();
        }
        for (at, id) in moving {
            self.set(id, Some(add(at, d)?), None)?;
        }
        Ok(())
    }

    /// Cut `c` in two at sequence time `at`, strictly inside it: `c` keeps
    /// the part before, a new clip (its keys, markers and view copied) the
    /// part after. Returns the new clip's id.
    fn split(&mut self, c: &Clip, at: Time) -> Result<ClipId, Problem> {
        let cut = c.source_time(at);
        let track =
            self.work.track_of(c.id).map(|(_, t)| t.id).ok_or_else(|| {
                Problem::new(Code::NotFound, format!("there is no clip {}", c.id))
            })?;
        self.set(
            c.id,
            None,
            Some(Range {
                start: c.source.start,
                end: cut,
            }),
        )?;
        let mut rest = fresh(c);
        rest.at = at;
        rest.source.start = cut;
        let applied = self.push(Edit::AddClip { track, clip: rest })?;
        match applied {
            Edit::AddClip { clip, .. } => Ok(clip.id),
            _ => unreachable!("add_clip applies as add_clip"),
        }
    }

    /// Split every clip strictly holding `at` on `tracks`, and link the
    /// second halves of linked clips that were both split.
    fn split_all(&mut self, tracks: &[TrackId], at: Time) -> Result<(), Problem> {
        let mut cut: Vec<Clip> = Vec::new();
        for &t in tracks {
            let track = self.track(t)?;
            if track.locked {
                continue;
            }
            if let Some(c) = track.clip_at(at)
                && c.at < at
            {
                cut.push(c.clone());
            }
        }
        let mut halves: Vec<(ClipId, ClipId)> = Vec::new();
        for c in &cut {
            let new = self.split(c, at)?;
            halves.push((c.id, new));
        }
        for &(old, new) in &halves {
            let Some(partner) = cut.iter().find(|c| c.id == old).and_then(|c| c.link) else {
                continue;
            };
            let Some(&(_, partner_new)) = halves.iter().find(|(o, _)| *o == partner) else {
                continue;
            };
            // Each pair once: from its lower old id.
            if old < partner {
                self.push(Edit::SetLink {
                    clip: new,
                    link: Some(partner_new),
                })?;
            }
        }
        Ok(())
    }

    /// Make room for `[a, b)` on `track`: clips wholly inside go, those
    /// across an end are trimmed to it, one across both is split. Clips in
    /// `skip` are left alone.
    fn clear(&mut self, track: TrackId, a: Time, b: Time, skip: &[ClipId]) -> Result<(), Problem> {
        let t = self.track(track)?;
        if t.locked {
            return fail(Code::InUse, format!("track {track} is locked"));
        }
        let hit: Vec<Clip> = t
            .clips
            .iter()
            .filter(|c| c.at < b && c.end() > a && !skip.contains(&c.id))
            .cloned()
            .collect();
        for c in hit {
            let (inside_start, inside_end) = (c.at >= a, c.end() <= b);
            match (inside_start, inside_end) {
                (true, true) => {
                    self.push(Edit::RemoveClip { clip: c.id })?;
                }
                (false, false) => {
                    let rest = self.split(&c, b)?;
                    let _ = rest;
                    let c = self.clip(c.id)?;
                    self.set(
                        c.id,
                        None,
                        Some(Range {
                            start: c.source.start,
                            end: c.source_time(a),
                        }),
                    )?;
                }
                (false, true) => {
                    self.set(
                        c.id,
                        None,
                        Some(Range {
                            start: c.source.start,
                            end: c.source_time(a),
                        }),
                    )?;
                }
                (true, false) => {
                    self.set(
                        c.id,
                        Some(b),
                        Some(Range {
                            start: c.source_time(b),
                            end: c.source.end,
                        }),
                    )?;
                }
            }
        }
        Ok(())
    }

    /// Add `cut` at `at` on `track`, with its linked sound; returns the
    /// new video clip's id. A cut with its sound on an audio track has
    /// the picture's own sound off, so it is heard once, from the audio
    /// clip, whatever is later done to the link (M5.9, D130).
    fn lay(&mut self, track: TrackId, at: Time, cut: &Cut) -> Result<ClipId, Problem> {
        let mut clip = fresh(&cut.clip);
        clip.at = at;
        if cut.audio.is_some() {
            clip.audio = ClipAudio::OFF;
        }
        let applied = self.push(Edit::AddClip {
            track,
            clip: clip.clone(),
        })?;
        let Edit::AddClip { clip: added, .. } = applied else {
            unreachable!("add_clip applies as add_clip");
        };
        if let Some(audio) = cut.audio {
            let mut sound = fresh(&cut.clip);
            sound.at = at;
            sound.link = Some(added.id);
            sound.audio = ClipAudio::ON;
            self.push(Edit::AddClip {
                track: audio,
                clip: sound,
            })?;
        }
        Ok(added.id)
    }

    /// `cut`'s tracks checked: the video track exists, is unlocked and of
    /// video; the audio track, if given, of audio in the same sequence.
    fn check_cut(&self, track: TrackId, cut: &Cut) -> Result<SequenceId, Problem> {
        let Some((s, t)) = self.work.track(track) else {
            return fail(Code::NotFound, format!("there is no track {track}"));
        };
        if t.kind != TrackKind::Video {
            return fail(
                Code::Invalid,
                format!("track {track} is an audio track: lay the picture on a video track"),
            );
        }
        if t.locked {
            return fail(Code::InUse, format!("track {track} is locked"));
        }
        if let Some(a) = cut.audio {
            match self.work.track(a) {
                Some((sa, ta)) if sa.id == s.id && ta.kind == TrackKind::Audio => {
                    if ta.locked {
                        return fail(Code::InUse, format!("track {a} is locked"));
                    }
                }
                Some(_) => {
                    return fail(
                        Code::Invalid,
                        format!("track {a} isn't an audio track of track {track}'s sequence"),
                    );
                }
                None => return fail(Code::NotFound, format!("there is no track {a}")),
            }
        }
        if cut.clip.duration() <= Time::ZERO {
            return fail(Code::Invalid, "the cut has no length");
        }
        Ok(s.id)
    }
}

/// Lay `cut` over whatever is at `at` on `track` (and its audio track):
/// clips under it are trimmed, split or removed; nothing moves.
pub fn overwrite(p: &Project, track: TrackId, at: Time, cut: &Cut) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    b.check_cut(track, cut)?;
    if at < Time::ZERO {
        return fail(
            Code::OutOfRange,
            "a cut starts at the sequence's start or later",
        );
    }
    let end = add(at, cut.clip.duration())?;
    b.clear(track, at, end, &[])?;
    if let Some(a) = cut.audio {
        b.clear(a, at, end, &[])?;
    }
    b.lay(track, at, cut)?;
    Ok(b.done(Time::ZERO))
}

/// Insert `cut` at `at` on `track`: every unlocked track of the sequence is
/// split at `at` and all from `at` on moves right by the cut's length.
pub fn insert(p: &Project, track: TrackId, at: Time, cut: &Cut) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    let sequence = b.check_cut(track, cut)?;
    if at < Time::ZERO {
        return fail(
            Code::OutOfRange,
            "a cut starts at the sequence's start or later",
        );
    }
    let len = cut.clip.duration();
    let tracks: Vec<TrackId> = tracks_of(&b.work, sequence);
    b.split_all(&tracks, at)?;
    b.shift(sequence, at, len, &[])?;
    b.lay(track, at, cut)?;
    Ok(b.done(Time::ZERO))
}

/// `range` of a file whose video ends at `media_end`, its length made a
/// whole number of frames at the sequence's `rate`, for [`insert`] and
/// [`overwrite`]: a cut laid at a frame of the sequence then ends on one,
/// and an insert moves what follows by whole frames (m5-plan amendment
/// 1: the window and agents cut on the sequence's grid; the M5.6
/// review's second finding). The nearest whole number of frames, at
/// least one, or one fewer where that would pass `media_end`; `None`
/// where not even one frame of the sequence fits before `media_end`. The
/// start stays. A range that already passes `media_end` is left to
/// [`Project::apply`]'s refusal.
pub fn on_sequence_grid(range: Range, media_end: Time, rate: FrameRate) -> Option<Range> {
    let length = range.end.checked_sub(range.start).ok()?;
    let mut n = rate.time_to_frame(length, Rounding::Nearest).ok()?.max(1);
    let end_of = |n: i64| {
        rate.frame_to_time(n)
            .ok()
            .and_then(|d| range.start.checked_add(d).ok())
    };
    let mut end = end_of(n)?;
    if end > media_end && range.end <= media_end {
        n -= 1;
        if n < 1 {
            return None;
        }
        end = end_of(n)?;
    }
    Some(Range {
        start: range.start,
        end,
    })
}

fn tracks_of(p: &Project, sequence: SequenceId) -> Vec<TrackId> {
    p.sequences()
        .iter()
        .find(|s| s.id == sequence)
        .map(|s| s.tracks.iter().map(|t| t.id).collect())
        .unwrap_or_default()
}

/// Cut every clip under `at` on `tracks` in two; a linked partner under
/// `at` is cut too, and the two second halves are linked.
pub fn razor(p: &Project, at: Time, tracks: &[TrackId]) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    let mut all: Vec<TrackId> = Vec::new();
    for &t in tracks {
        let track = b.track(t)?;
        if !all.contains(&t) {
            all.push(t);
        }
        if let Some(c) = track.clip_at(at)
            && let Some(partner) = b.partner(c)
            && let Some((_, pt)) = b.work.track_of(partner.id)
            && !all.contains(&pt.id)
        {
            all.push(pt.id);
        }
    }
    b.split_all(&all, at)?;
    Ok(b.done(Time::ZERO))
}

/// `clips` with their linked partners when `linked`, each refused if on a
/// locked track.
fn with_partners(b: &Builder, clips: &[ClipId], linked: bool) -> Result<Vec<Clip>, Problem> {
    let mut out: Vec<Clip> = Vec::new();
    for &id in clips {
        b.open_track_of(id)?;
        let c = b.clip(id)?;
        if linked
            && let Some(p) = b.partner(&c)
            && !out.iter().any(|o| o.id == p.id)
        {
            out.push(p);
        }
        if !out.iter().any(|o| o.id == c.id) {
            out.push(c);
        }
    }
    Ok(out)
}

/// Remove `clips` (and their linked partners when `linked`), leaving gaps.
pub fn lift(p: &Project, clips: &[ClipId], linked: bool) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    for c in with_partners(&b, clips, linked)? {
        b.push(Edit::RemoveClip { clip: c.id })?;
    }
    Ok(b.done(Time::ZERO))
}

/// Remove `clips` (and their linked partners when `linked`) and close each
/// gap: everything after it on every unlocked track moves left by its
/// length. Refused (`exists`) when a clip on another track sits across the
/// gap, where what follows it would land.
pub fn ripple_delete(p: &Project, clips: &[ClipId], linked: bool) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    let gone = with_partners(&b, clips, linked)?;
    let Some(sequence) = gone
        .first()
        .and_then(|c| b.work.track_of(c.id))
        .map(|(s, _)| s.id)
    else {
        return fail(Code::Invalid, "ripple delete needs a clip");
    };
    // The gaps, merged where they overlap, latest first.
    let mut spans: Vec<(Time, Time)> = gone.iter().map(|c| (c.at, c.end())).collect();
    spans.sort();
    let mut merged: Vec<(Time, Time)> = Vec::new();
    for (a, e) in spans {
        match merged.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((a, e)),
        }
    }
    let ids: Vec<ClipId> = gone.iter().map(|c| c.id).collect();
    for (a, e) in merged.into_iter().rev() {
        let across = b
            .work
            .sequences()
            .iter()
            .find(|s| s.id == sequence)
            .and_then(|s| {
                s.tracks
                    .iter()
                    .filter(|t| !t.locked)
                    .flat_map(|t| &t.clips)
                    .find(|c| c.at < e && c.end() > a && !ids.contains(&c.id))
            });
        if let Some(c) = across {
            return fail(
                Code::Exists,
                format!(
                    "clip {} sits in the gap ({:.3} s to {:.3} s) on another track, so the \
                     tracks can't close it together; lock its track or lift instead",
                    c.id,
                    a.to_secs_f64(),
                    e.to_secs_f64()
                ),
            );
        }
        for c in gone.iter().filter(|c| c.at >= a && c.end() <= e) {
            b.push(Edit::RemoveClip { clip: c.id })?;
        }
        b.shift(sequence, e, neg(sub(e, a)?), &[])?;
    }
    Ok(b.done(Time::ZERO))
}

/// How far `c`'s `edge` may move by `d` (the limit on its size) without
/// passing its media, its neighbours (unless `ripple`), the sequence's
/// start, or a one-frame minimum.
fn trim_limit(b: &Builder, c: &Clip, edge: Edge, d: Time, ripple: bool) -> Result<Time, Problem> {
    let (_, track) = b.open_track_of(c.id)?;
    let sequence = b.work.track_of(c.id).map(|(s, _)| s.id).unwrap_or_default();
    let shorter = sub(c.duration(), b.frame(sequence))?;
    let i = track.clips.iter().position(|x| x.id == c.id).unwrap_or(0);
    let prev = i.checked_sub(1).and_then(|j| track.clips.get(j));
    let next = track.clips.get(i + 1);
    Ok(match (edge, d > Time::ZERO) {
        (Edge::Tail, true) => {
            let mut l = sub(b.media_len(c), c.source.end)?;
            if !ripple && let Some(n) = next {
                l = l.min(sub(n.at, c.end())?);
            }
            l
        }
        (Edge::Tail, false) | (Edge::Head, true) => shorter,
        (Edge::Head, false) => {
            let mut l = c.source.start;
            if !ripple {
                l = l.min(c.at);
                if let Some(pv) = prev {
                    l = l.min(sub(c.at, pv.end())?);
                }
            }
            l
        }
    })
}

/// Move `clip`'s `edge` by `d` (positive is later). With `ripple`, what
/// follows on every unlocked track moves with the clip's end; without, the
/// edge stops at a neighbour. A linked partner whose edge is at the same
/// time is trimmed with it when `linked`.
pub fn trim(
    p: &Project,
    clip: ClipId,
    edge: Edge,
    d: Time,
    ripple: bool,
    linked: bool,
) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    let c = b.clip(clip)?;
    let mut clips = vec![c.clone()];
    if linked
        && let Some(partner) = b.partner(&c)
        && match edge {
            Edge::Head => partner.at == c.at,
            Edge::Tail => partner.end() == c.end(),
        }
    {
        clips.push(partner);
    }
    let mut limit = abs(d);
    for x in &clips {
        limit = limit.min(trim_limit(&b, x, edge, d, ripple)?);
    }
    let (d, clamped) = clamp(d, limit);
    if d == Time::ZERO {
        return Ok(b.done(clamped));
    }
    let sequence = b.work.track_of(c.id).map(|(s, _)| s.id).unwrap_or_default();
    let skip: Vec<ClipId> = clips.iter().map(|x| x.id).collect();
    let old_end = c.end();
    let set_edge = |b: &mut Builder| -> Result<(), Problem> {
        for x in &clips {
            match edge {
                Edge::Tail => b.set(
                    x.id,
                    None,
                    Some(Range {
                        start: x.source.start,
                        end: add(x.source.end, d)?,
                    }),
                )?,
                Edge::Head if ripple => b.set(
                    x.id,
                    None,
                    Some(Range {
                        start: add(x.source.start, d)?,
                        end: x.source.end,
                    }),
                )?,
                Edge::Head => b.set(
                    x.id,
                    Some(add(x.at, d)?),
                    Some(Range {
                        start: add(x.source.start, d)?,
                        end: x.source.end,
                    }),
                )?,
            }
        }
        Ok(())
    };
    if !ripple {
        set_edge(&mut b)?;
        return Ok(b.done(clamped));
    }
    // How far the clip's end moves: a tail by d, a head (the start held
    // in the sequence) by -d.
    let moved = match edge {
        Edge::Tail => d,
        Edge::Head => neg(d),
    };
    if moved > Time::ZERO {
        b.shift(sequence, old_end, moved, &skip)?;
        set_edge(&mut b)?;
    } else {
        set_edge(&mut b)?;
        b.shift(sequence, old_end, moved, &skip)?;
    }
    Ok(b.done(clamped))
}

/// The clip that starts where `c` ends on its track.
fn meeting(b: &Builder, c: &Clip) -> Result<Option<Clip>, Problem> {
    let (_, track) = b.open_track_of(c.id)?;
    Ok(track.clips.iter().find(|x| x.at == c.end()).cloned())
}

/// Move the cut between `clip` and the clip that starts where it ends by
/// `d`: one's out and the other's in together. The linked partners' cut is
/// rolled with it when it is at the same time and `linked`.
pub fn roll(p: &Project, clip: ClipId, d: Time, linked: bool) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    let a = b.clip(clip)?;
    let Some(n) = meeting(&b, &a)? else {
        return fail(
            Code::NotFound,
            format!("no clip starts where clip {clip} ends, so there is no cut to roll"),
        );
    };
    b.open_track_of(n.id)?;
    let mut pairs = vec![(a.clone(), n)];
    if linked
        && let Some(pa) = b.partner(&a)
        && let Some(pn) = meeting(&b, &pa).ok().flatten()
        && pa.end() == a.end()
        && b.partner(&pn).is_some()
    {
        pairs.push((pa, pn));
    }
    let sequence = b.work.track_of(a.id).map(|(s, _)| s.id).unwrap_or_default();
    let frame = b.frame(sequence);
    let mut limit = abs(d);
    for (x, y) in &pairs {
        let l = if d > Time::ZERO {
            sub(b.media_len(x), x.source.end)?.min(sub(y.duration(), frame)?)
        } else {
            sub(x.duration(), frame)?.min(y.source.start)
        };
        limit = limit.min(l);
    }
    let (d, clamped) = clamp(d, limit);
    if d == Time::ZERO {
        return Ok(b.done(clamped));
    }
    for (x, y) in &pairs {
        let out = Range {
            start: x.source.start,
            end: add(x.source.end, d)?,
        };
        let inn = Range {
            start: add(y.source.start, d)?,
            end: y.source.end,
        };
        if d > Time::ZERO {
            b.set(y.id, Some(add(y.at, d)?), Some(inn))?;
            b.set(x.id, None, Some(out))?;
        } else {
            b.set(x.id, None, Some(out))?;
            b.set(y.id, Some(add(y.at, d)?), Some(inn))?;
        }
    }
    Ok(b.done(clamped))
}

/// Move the source under `clip` by `d`, the clip held in place; its
/// linked partner is slipped with it when `linked`.
pub fn slip(p: &Project, clip: ClipId, d: Time, linked: bool) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    let clips = with_partners(&b, &[clip], linked)?;
    let mut limit = abs(d);
    for c in &clips {
        let l = if d > Time::ZERO {
            sub(b.media_len(c), c.source.end)?
        } else {
            c.source.start
        };
        limit = limit.min(l);
    }
    let (d, clamped) = clamp(d, limit);
    if d == Time::ZERO {
        return Ok(b.done(clamped));
    }
    for c in &clips {
        b.set(
            c.id,
            None,
            Some(Range {
                start: add(c.source.start, d)?,
                end: add(c.source.end, d)?,
            }),
        )?;
    }
    Ok(b.done(clamped))
}

/// Move `clip` by `d` between its neighbours: a neighbour it touches is
/// trimmed to keep touching it (the one before lengthened or shortened at
/// its end, the one after at its start); with a gap, the clip moves into
/// it, but never past the sequence's end, so a slide keeps the sequence's
/// length. Its linked partner slides with it when `linked`.
pub fn slide(p: &Project, clip: ClipId, d: Time, linked: bool) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    let clips = with_partners(&b, &[clip], linked)?;
    let mut plans: Vec<(Clip, Option<Clip>, Option<Clip>)> = Vec::new();
    let mut limit = abs(d);
    for c in &clips {
        let (sequence, track) = b.open_track_of(c.id)?;
        let frame = b.frame(sequence);
        let i = track.clips.iter().position(|x| x.id == c.id).unwrap_or(0);
        let prev = i.checked_sub(1).and_then(|j| track.clips.get(j)).cloned();
        let next = track.clips.get(i + 1).cloned();
        let before = prev.clone().filter(|x| x.end() == c.at);
        let after = next.clone().filter(|x| x.at == c.end());
        let l = if d > Time::ZERO {
            let mut l = match (&after, &next) {
                (Some(a), _) => sub(a.duration(), frame)?,
                (None, Some(n)) => sub(n.at, c.end())?,
                // Into the empty time after the last clip, but not past
                // the sequence's end: a slide keeps the length.
                (None, None) => {
                    let end = b
                        .work
                        .sequences()
                        .iter()
                        .find(|s| s.id == sequence)
                        .map_or(Time::ZERO, super::Sequence::end);
                    sub(end, c.end())?
                }
            };
            if let Some(bf) = &before {
                l = l.min(sub(b.media_len(bf), bf.source.end)?);
            }
            l
        } else {
            let mut l = match (&before, &prev) {
                (Some(bf), _) => sub(bf.duration(), frame)?,
                (None, Some(pv)) => sub(c.at, pv.end())?,
                (None, None) => c.at,
            };
            if let Some(a) = &after {
                l = l.min(a.source.start);
            }
            l
        };
        limit = limit.min(l);
        plans.push((c.clone(), before, after));
    }
    let (d, clamped) = clamp(d, limit);
    if d == Time::ZERO {
        return Ok(b.done(clamped));
    }
    for (c, before, after) in &plans {
        let grow_before = |b: &mut Builder| -> Result<(), Problem> {
            if let Some(bf) = before {
                b.set(
                    bf.id,
                    None,
                    Some(Range {
                        start: bf.source.start,
                        end: add(bf.source.end, d)?,
                    }),
                )?;
            }
            Ok(())
        };
        let move_after = |b: &mut Builder| -> Result<(), Problem> {
            if let Some(a) = after {
                b.set(
                    a.id,
                    Some(add(a.at, d)?),
                    Some(Range {
                        start: add(a.source.start, d)?,
                        end: a.source.end,
                    }),
                )?;
            }
            Ok(())
        };
        if d > Time::ZERO {
            move_after(&mut b)?;
            b.set(c.id, Some(add(c.at, d)?), None)?;
            grow_before(&mut b)?;
        } else {
            grow_before(&mut b)?;
            b.set(c.id, Some(add(c.at, d)?), None)?;
            move_after(&mut b)?;
        }
    }
    Ok(b.done(clamped))
}

/// Move `clips` (with their linked partners when `linked`) by `d` in time,
/// and, with `to`, the clips named (all on one track) to track `to`; what
/// is where they land is overwritten. A move before the sequence's start
/// is clamped.
pub fn move_clips(
    p: &Project,
    clips: &[ClipId],
    d: Time,
    to: Option<TrackId>,
    linked: bool,
) -> Result<Planned, Problem> {
    let mut b = Builder::new(p);
    let moving = with_partners(&b, clips, linked)?;
    let from = match to {
        None => None,
        Some(to) => {
            let mut tracks = clips
                .iter()
                .filter_map(|c| b.work.track_of(*c).map(|(_, t)| t.id));
            let first = tracks.next();
            if tracks.any(|t| Some(t) != first) {
                return fail(
                    Code::Invalid,
                    "clips move to another track only from one track",
                );
            }
            let (Some((sf, tf)), Some((st, tt))) =
                (first.and_then(|f| b.work.track(f)), b.work.track(to))
            else {
                return fail(Code::NotFound, format!("there is no track {to}"));
            };
            if sf.id != st.id || tf.kind != tt.kind {
                return fail(
                    Code::Invalid,
                    format!("track {to} isn't a track of the same kind in the same sequence"),
                );
            }
            if tt.locked {
                return fail(Code::InUse, format!("track {to} is locked"));
            }
            first
        }
    };
    let earliest = moving.iter().map(|c| c.at).min().unwrap_or(Time::ZERO);
    let (d, clamped) = if d < Time::ZERO {
        clamp(d, earliest)
    } else {
        (d, Time::ZERO)
    };
    let ids: Vec<ClipId> = moving.iter().map(|c| c.id).collect();
    let dest = |b: &Builder, c: &Clip| -> TrackId {
        let here = b.work.track_of(c.id).map(|(_, t)| t.id).unwrap_or_default();
        match (from, to) {
            (Some(f), Some(t)) if here == f && clips.contains(&c.id) => t,
            _ => here,
        }
    };
    for c in &moving {
        let t = dest(&b, c);
        b.clear(t, add(c.at, d)?, add(c.end(), d)?, &ids)?;
    }
    let mut order = moving.clone();
    order.sort_by_key(|c| (c.at, c.id));
    if d > Time::ZERO {
        order.reverse();
    }
    let mut any = false;
    for c in &order {
        let t = dest(&b, c);
        let here = b.work.track_of(c.id).map(|(_, t)| t.id);
        if d == Time::ZERO && here == Some(t) {
            continue;
        }
        any = true;
        b.push(Edit::SetClip {
            clip: c.id,
            at: Some(add(c.at, d)?),
            start: None,
            end: None,
            track: (here != Some(t)).then_some(t),
            audio: None,
        })?;
    }
    let _ = any;
    Ok(b.done(clamped))
}

#[cfg(test)]
mod tests;
