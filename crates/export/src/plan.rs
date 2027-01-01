//! Which frames an export makes, and when each one is (M2 plan section
//! 8.2): output frame `n` is at sequence time `n / rate`, which shows the
//! source at `in + n / rate`, and there is one for every `n` with
//! `n / rate < out − in`, counted exactly.
//!
//! A sequence of clips (m5-plan 4, D122) is a [`SequencePlan`]: output
//! frame `n` is at sequence time `start + n / rate` and shows what
//! `Sequence::video_at` shows there, a clip's source or a gap, the frames
//! grouped in segments, each a run of frames that show the same clip (or
//! a gap). With one clip at 0 its frames and times are [`FramePlan`]'s.

use spherecut_core::TimeError;
use spherecut_core::project::{Clip, ClipId, MediaId, Range, Sequence, TrackKind};
use spherecut_core::time::{FrameRate, Rounding, Time};
use spherecut_media::backend::VideoStreamInfo;

use crate::error::ExportError;

/// Where a camera's pair ends, as the player ends it (M3 plan amendment
/// 6): at the earlier of its lenses' ends, each its decoder's
/// `duration`, the container's until decoding reaches the last frame;
/// never their frame counts, which serve only the `lens_short` warning.
/// `None` when no lens's end is known. With the lens that ends it, by its
/// place in `infos`.
pub fn pair_end(infos: [&VideoStreamInfo; 2]) -> Option<(usize, Time)> {
    infos
        .iter()
        .enumerate()
        .filter_map(|(place, i)| i.duration.map(|d| (place, d)))
        .min_by_key(|&(_, d)| d)
}

/// `trim` with its end brought back to a camera's pair's `end` where the
/// pair ends first, so that a render of the pair ends where the player
/// ends it: the export's frames and audio, and the stills' (agents'
/// `look` and `compare`, `frame --project`), by one rule (the M3.11
/// review's R6). `trim` as it is where the pair ends at or after it, or
/// its end isn't known. The result may hold no frame, when the pair ends
/// at or before the trim's start, which each caller refuses in its words.
pub fn ended_at(trim: Range, end: Option<Time>) -> Range {
    if switch::keeps() {
        return trim;
    }
    match end {
        Some(end) if end < trim.end => Range { end, ..trim },
        _ => trim,
    }
}

/// Whether [`switch::keep_the_trim`] is on on this thread: the export's
/// plan then keeps every clip's end too.
pub(crate) fn keeps_trims() -> bool {
    switch::keeps()
}

/// The controls' switch on [`ended_at`]: while a [`Keeping`] lives, this
/// thread's trims keep their ends, as before the M3.11 review's R6, so
/// that a test of a pair's end can show its check fails without the rule
/// (M3 plan 4.1 rule 1). Off unless a test sets it.
///
/// [`Keeping`]: switch::Keeping
#[doc(hidden)]
pub mod switch {
    use std::cell::Cell;

    thread_local! {
        static KEEPS: Cell<bool> = const { Cell::new(false) };
    }

    /// While it lives, [`super::ended_at`] keeps every trim on this
    /// thread.
    #[derive(Debug)]
    #[must_use = "the switch is off again once this drops"]
    pub struct Keeping(());

    impl Drop for Keeping {
        fn drop(&mut self) {
            KEEPS.with(|k| k.set(false));
        }
    }

    /// Keep trims' ends on this thread.
    pub fn keep_the_trim() -> Keeping {
        KEEPS.with(|k| k.set(true));
        Keeping(())
    }

    pub(super) fn keeps() -> bool {
        KEEPS.with(Cell::get)
    }
}

/// The frames of an export of `trim` at `rate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramePlan {
    /// The trim's start, in the source's time.
    start: Time,
    rate: FrameRate,
    count: u64,
    /// `count / rate`.
    duration: Time,
}

impl FramePlan {
    /// The frames of `trim` (in the source's time) at `rate`. `Invalid`
    /// for a trim with no frame in it.
    pub fn new(trim: Range, rate: FrameRate) -> Result<FramePlan, ExportError> {
        let length = trim
            .end
            .checked_sub(trim.start)
            .map_err(|e| ExportError::Invalid(format!("the trim's length: {e}")))?;
        let count = frame_count(length, rate)
            .map_err(|e| ExportError::Invalid(format!("the trim's frames: {e}")))?;
        if count == 0 {
            return Err(ExportError::Invalid(format!(
                "the trim from {:.3} s to {:.3} s has no frames",
                trim.start.to_secs_f64(),
                trim.end.to_secs_f64()
            )));
        }
        let mut plan = FramePlan {
            start: trim.start,
            rate,
            count,
            duration: Time::ZERO,
        };
        // The last frame's end fits, so every frame's time does.
        let too_long = |e| ExportError::Invalid(format!("the trim's frames: {e}"));
        plan.duration = plan.sequence_time(count).map_err(too_long)?;
        plan.source_time(count).map_err(too_long)?;
        Ok(plan)
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    pub fn rate(&self) -> FrameRate {
        self.rate
    }

    /// Frame `n`'s time in the sequence, `n / rate`: it fits for every
    /// `n` up to [`count`](Self::count).
    pub fn sequence_time(&self, n: u64) -> Result<Time, TimeError> {
        let n = i64::try_from(n).map_err(|_| TimeError::Overflow)?;
        self.rate.frame_to_time(n)
    }

    /// The source time frame `n` shows, `in + n / rate`: it fits for
    /// every `n` up to [`count`](Self::count).
    pub fn source_time(&self, n: u64) -> Result<Time, TimeError> {
        self.start.checked_add(self.sequence_time(n)?)
    }

    /// How long the export lasts: `count / rate`.
    pub fn duration(&self) -> Time {
        self.duration
    }
}

/// The number of `n ≥ 0` with `n / rate < length`: `⌈length · rate⌉`,
/// none for a length that isn't positive.
pub fn frame_count(length: Time, rate: FrameRate) -> Result<u64, TimeError> {
    if !length.as_rational().is_positive() {
        return Ok(0);
    }
    let frames = length.as_rational().checked_mul(rate.as_rational())?;
    Ok(frames.round(Rounding::Ceil) as u64)
}

/// What an output frame of a sequence's export shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shot {
    /// No video clip: black, and in the audio only what the audio tracks
    /// and the clips' sound put there.
    Gap,
    /// A video clip's source: sequence time `t` shows its media at
    /// `start + (t − at)`, `Clip::source_time`'s rule.
    Clip {
        clip: ClipId,
        media: MediaId,
        /// Where the clip starts in the sequence.
        at: Time,
        /// Where its trim starts in its media.
        start: Time,
    },
}

impl Shot {
    /// The shot a frame shows from `clip`.
    fn of(clip: &Clip) -> Shot {
        Shot::Clip {
            clip: clip.id,
            media: clip.media,
            at: clip.at,
            start: clip.source.start,
        }
    }

    /// The media time sequence time `t` shows, `None` for a gap.
    pub fn source_time(&self, t: Time) -> Result<Option<Time>, TimeError> {
        match *self {
            Shot::Gap => Ok(None),
            Shot::Clip { at, start, .. } => Ok(Some(start.checked_add(t.checked_sub(at)?)?)),
        }
    }

    /// The clip shown, `None` for a gap.
    pub fn clip(&self) -> Option<ClipId> {
        match *self {
            Shot::Gap => None,
            Shot::Clip { clip, .. } => Some(clip),
        }
    }

    /// The clip's media, `None` for a gap.
    pub fn media(&self) -> Option<MediaId> {
        match *self {
            Shot::Gap => None,
            Shot::Clip { media, .. } => Some(media),
        }
    }
}

/// A run of consecutive output frames that show the same clip, or a gap:
/// frames `first` to `first + count − 1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub first: u64,
    /// At least one.
    pub count: u64,
    pub shot: Shot,
}

impl Segment {
    /// The frame after its last.
    pub fn end(&self) -> u64 {
        self.first + self.count
    }
}

/// The media `sequence`'s frames show, once each, in the order they
/// first show them, every pair's clip kept to its trim: the media whose
/// pictures an export sets up, and so refuses, but for one that shows
/// only past a camera's pair's early end, which the export sets up (or
/// refuses) when it reaches it. A file used only for its sound, or whose
/// clips are covered, is none of them. With no plan (no frame), the media
/// of every unmuted video clip.
pub fn shown_media(sequence: &Sequence) -> Vec<MediaId> {
    match SequencePlan::new(sequence, None, &|_| None) {
        Ok(plan) => plan.media(),
        Err(_) => {
            let mut media = Vec::new();
            for c in sequence
                .tracks
                .iter()
                .filter(|t| t.kind == TrackKind::Video && !t.muted)
                .flat_map(|t| &t.clips)
            {
                if !media.contains(&c.media) {
                    media.push(c.media);
                }
            }
            media
        }
    }
}

/// A clip whose camera's pair ends at or before the first frame it
/// shows ([`SequencePlan::pair_too_short`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooShort {
    pub clip: ClipId,
    pub media: MediaId,
    /// Where the pair ends, in its media's time.
    pub end: Time,
    /// The media time of the first frame the clip shows.
    pub first: Time,
}

/// The frames of the export of a sequence (m5-plan 4, D122): output
/// frame `n` is at sequence time `start + n / rate`, and there is one for
/// every `n` with `start + n / rate < end`, counted exactly, each showing
/// the topmost unmuted video clip under its time ([`Sequence::video_at`]),
/// or a gap. The frames are grouped in [`Segment`]s, maximal runs that
/// show the same clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequencePlan {
    /// The export's start in the sequence: frame 0's time.
    start: Time,
    /// Where it ends in the sequence.
    end: Time,
    rate: FrameRate,
    count: u64,
    /// `count / rate`.
    duration: Time,
    /// In order, together every frame once.
    segments: Vec<Segment>,
}

impl SequencePlan {
    /// The frames of `sequence` at its rate over `range`, in sequence
    /// time (the whole sequence, from 0 to [`Sequence::end`], when
    /// `None`; a range past the end is brought back to it). A video clip
    /// whose media's picture ends before its trim does, as a camera's
    /// pair whose shorter lens ends first (`ended`, that end in the
    /// clip's media time, `None` where it doesn't), shows until there,
    /// and the sequence's end is then the latest clip end with those
    /// brought back: with one clip at 0 this is [`ended_at`]'s rule.
    /// `Invalid` for a range with no frame in it.
    pub fn new(
        sequence: &Sequence,
        range: Option<Range>,
        ended: &dyn Fn(&Clip) -> Option<Time>,
    ) -> Result<SequencePlan, ExportError> {
        let too_long = |e: TimeError| ExportError::Invalid(format!("the sequence's frames: {e}"));
        let rate = sequence.rate;
        // Where each clip's picture ends in the sequence.
        let clip_end = |c: &Clip| -> Result<Time, TimeError> {
            let end = c.end();
            match ended(c) {
                Some(e) if e < c.source.end => {
                    let at = c.at.checked_add(e.checked_sub(c.source.start)?)?;
                    Ok(at.min(end))
                }
                _ => Ok(end),
            }
        };
        let mut last = Time::ZERO;
        for t in &sequence.tracks {
            for c in &t.clips {
                let end = match t.kind {
                    TrackKind::Video => clip_end(c).map_err(too_long)?,
                    TrackKind::Audio => c.end(),
                };
                last = last.max(end);
            }
        }
        let (start, end) = match range {
            Some(r) => (r.start, r.end.min(last)),
            None => (Time::ZERO, last),
        };
        let length = end.checked_sub(start).map_err(too_long)?;
        let count = frame_count(length, rate).map_err(too_long)?;
        if count == 0 {
            return Err(ExportError::Invalid(format!(
                "the sequence from {:.3} s to {:.3} s has no frames",
                start.to_secs_f64(),
                end.to_secs_f64()
            )));
        }
        let mut plan = SequencePlan {
            start,
            end,
            rate,
            count,
            duration: Time::ZERO,
            segments: Vec::new(),
        };
        // The last frame's end fits, so every frame's time does.
        plan.duration = plan.export_time(count).map_err(too_long)?;
        plan.sequence_time(count).map_err(too_long)?;

        // The times where what shows can change: every unmuted video
        // clip's start and (brought back) end inside the export.
        let video: Vec<_> = sequence
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video && !t.muted)
            .collect();
        let mut edges = vec![start, end];
        for t in &video {
            for c in &t.clips {
                for e in [c.at, clip_end(c).map_err(too_long)?] {
                    if e > start && e < end {
                        edges.push(e);
                    }
                }
            }
        }
        edges.sort();
        edges.dedup();
        // The topmost clip whose (brought back) span holds `t`.
        let shown = |t: Time| -> Result<Shot, TimeError> {
            for track in video.iter().rev() {
                if let Some(c) = track.clip_at(t)
                    && t < clip_end(c)?
                {
                    return Ok(Shot::of(c));
                }
            }
            Ok(Shot::Gap)
        };
        // The first frame at or after sequence time `t`.
        let frame_at = |t: Time| -> Result<u64, TimeError> {
            Ok(frame_count(t.checked_sub(start)?, rate)?.min(count))
        };
        for pair in edges.windows(2) {
            let [from, to] = [pair[0], pair[1]];
            let (first, after) = (
                frame_at(from).map_err(too_long)?,
                frame_at(to).map_err(too_long)?,
            );
            if after <= first {
                continue;
            }
            let shot = shown(from).map_err(too_long)?;
            match plan.segments.last_mut() {
                Some(s) if s.shot == shot && s.end() == first => s.count += after - first,
                _ => plan.segments.push(Segment {
                    first,
                    count: after - first,
                    shot,
                }),
            }
        }
        Ok(plan)
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    pub fn rate(&self) -> FrameRate {
        self.rate
    }

    /// How long the export lasts: `count / rate`.
    pub fn duration(&self) -> Time {
        self.duration
    }

    /// The export's span in the sequence: from frame 0's time to where
    /// the range or the sequence ends (the audio's span too).
    pub fn span(&self) -> Range {
        Range {
            start: self.start,
            end: self.end,
        }
    }

    /// Frame `n`'s time in the export, `n / rate`: it fits for every `n`
    /// up to [`count`](Self::count).
    pub fn export_time(&self, n: u64) -> Result<Time, TimeError> {
        let n = i64::try_from(n).map_err(|_| TimeError::Overflow)?;
        self.rate.frame_to_time(n)
    }

    /// Frame `n`'s time in the sequence, `start + n / rate`: it fits for
    /// every `n` up to [`count`](Self::count).
    pub fn sequence_time(&self, n: u64) -> Result<Time, TimeError> {
        self.start.checked_add(self.export_time(n)?)
    }

    /// The segments, in order, every frame in one.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// The segment frame `n` is in, by its place in
    /// [`segments`](Self::segments); `None` past the last frame.
    pub fn segment_of(&self, n: u64) -> Option<usize> {
        let i = self.segments.partition_point(|s| s.first <= n);
        let i = i.checked_sub(1)?;
        (n < self.segments[i].end()).then_some(i)
    }

    /// What frame `n` shows: `None` past the last frame.
    pub fn shot(&self, n: u64) -> Option<Shot> {
        self.segment_of(n).map(|i| self.segments[i].shot)
    }

    /// The media time frame `n` shows, `None` for a gap or past the last
    /// frame.
    pub fn source_time(&self, n: u64) -> Result<Option<Time>, TimeError> {
        match self.shot(n) {
            None => Ok(None),
            Some(shot) => shot.source_time(self.sequence_time(n)?),
        }
    }

    /// The first clip here whose camera's pair ends at or before the
    /// first frame the clip shows (the M3.11 review's R27), `end` giving
    /// a media's pair's end, `None` where it isn't a pair or its end isn't
    /// known. Such a clip has no frames of its own to show, and the
    /// export refuses it rather than show what lies under it; so do
    /// agents' `look` and `compare`, by this one rule.
    pub fn pair_too_short(&self, end: &dyn Fn(MediaId) -> Option<Time>) -> Option<TooShort> {
        let mut seen: Vec<ClipId> = Vec::new();
        for seg in &self.segments {
            let Shot::Clip { clip, media, .. } = seg.shot else {
                continue;
            };
            // Each clip at the first frame it shows: a later segment of
            // it, past a clip above, may start past the pair's end.
            if seen.contains(&clip) {
                continue;
            }
            seen.push(clip);
            let (Some(at), Ok(Some(first))) = (end(media), self.source_time(seg.first)) else {
                continue;
            };
            if at <= first {
                return Some(TooShort {
                    clip,
                    media,
                    end: at,
                    first,
                });
            }
        }
        None
    }

    /// Each media a frame shows, once, in the order the frames first
    /// show it.
    pub fn media(&self) -> Vec<MediaId> {
        let mut seen = Vec::new();
        for s in &self.segments {
            if let Some(m) = s.shot.media()
                && !seen.contains(&m)
            {
                seen.push(m);
            }
        }
        seen
    }

    /// The frames of one clip of media 0, trimmed to `trim`, at 0 in a
    /// sequence at `rate`: the pipeline's tests' plan, which read a
    /// source with no project.
    #[cfg(test)]
    pub(crate) fn of_trim(trim: Range, rate: FrameRate) -> Result<SequencePlan, ExportError> {
        let frames = FramePlan::new(trim, rate)?;
        let length = trim
            .end
            .checked_sub(trim.start)
            .map_err(|e| ExportError::Invalid(e.to_string()))?;
        Ok(SequencePlan {
            start: Time::ZERO,
            end: length,
            rate,
            count: frames.count(),
            duration: frames.duration(),
            segments: vec![Segment {
                first: 0,
                count: frames.count(),
                shot: Shot::Clip {
                    clip: ClipId(0),
                    media: MediaId(0),
                    at: Time::ZERO,
                    start: trim.start,
                },
            }],
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use spherecut_core::time::Rational;

    use super::*;

    fn secs(num: i64, den: i64) -> Time {
        Time::seconds(Rational::new(num, den).unwrap())
    }

    #[test]
    fn frames_are_those_that_start_before_the_end() {
        let count = |len, rate| frame_count(len, rate).unwrap();
        // Two seconds: whole frames at 30, and at 29.97 the 60th starts at
        // 1.9686 s, before the end.
        assert_eq!(count(Time::from_secs(2), FrameRate::FPS_30), 60);
        assert_eq!(count(Time::from_secs(2), FrameRate::FPS_29_97), 60);
        // Exactly one frame of 29.97, and a tick more.
        assert_eq!(count(secs(1001, 30000), FrameRate::FPS_29_97), 1);
        assert_eq!(count(secs(1002, 30000), FrameRate::FPS_29_97), 2);
        // Less than a frame is still the frame at the start.
        assert_eq!(count(secs(1, 1000), FrameRate::FPS_24), 1);
        assert_eq!(count(Time::ZERO, FrameRate::FPS_24), 0);
        assert_eq!(count(secs(-1, 2), FrameRate::FPS_24), 0);
    }

    #[test]
    fn a_plan_times_its_frames_from_the_trims_start() {
        let trim = Range {
            start: secs(1, 2),
            end: secs(5, 2),
        };
        let p = FramePlan::new(trim, FrameRate::FPS_29_97).unwrap();
        assert_eq!(p.count(), 60);
        assert_eq!(p.sequence_time(0).unwrap(), Time::ZERO);
        assert_eq!(p.source_time(0).unwrap(), secs(1, 2));
        assert_eq!(
            p.source_time(3).unwrap(),
            secs(1, 2).checked_add(secs(3003, 30000)).unwrap()
        );
        assert_eq!(p.duration(), secs(60 * 1001, 30000));
        let empty = Range {
            start: secs(1, 2),
            end: secs(1, 2),
        };
        assert!(matches!(
            FramePlan::new(empty, FrameRate::FPS_30),
            Err(ExportError::Invalid(_))
        ));
    }

    use spherecut_core::project::{
        Caps, ClipId, Fingerprint, INITIAL_VIEW, Media, MediaId, MediaVideo, Project, Source,
        Stabilize, Track, TrackId, TrackKind,
    };

    /// A project of one 100 s clip at `rate`: its sequence and clip are
    /// the templates the sequences below are made of.
    fn template(rate: FrameRate) -> Project {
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
                rate,
                duration: Time::from_secs(100),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        };
        Project::untitled(media, INITIAL_VIEW).unwrap()
    }

    /// A clip `id` of media `media` showing its source from `start` for
    /// `length`, at `at` in the sequence.
    fn clip_of(p: &Project, id: u64, media: u64, at: Time, start: Time, length: Time) -> Clip {
        Clip {
            id: ClipId(id),
            media: MediaId(media),
            at,
            source: Range {
                start,
                end: start.checked_add(length).unwrap(),
            },
            ..p.the_clip().clone()
        }
    }

    /// `p`'s sequence with these tracks, each a kind, muted or not, and
    /// its clips, sorted.
    fn sequence_of(p: &Project, tracks: Vec<(TrackKind, bool, Vec<Clip>)>) -> Sequence {
        let tracks = tracks
            .into_iter()
            .enumerate()
            .map(|(i, (kind, muted, mut clips))| {
                clips.sort_by_key(|c| (c.at, c.id));
                Track {
                    id: TrackId(1000 + i as u64),
                    kind,
                    name: String::new(),
                    muted,
                    locked: false,
                    clips,
                }
            })
            .collect();
        Sequence {
            tracks,
            ..p.the_sequence().clone()
        }
    }

    /// What each frame of `plan` shows, frame by frame from `sequence`'s
    /// own `video_at`, beside what the plan says: (clip, source time).
    fn naive(sequence: &Sequence, plan: &SequencePlan) -> Vec<Option<(ClipId, Time)>> {
        (0..plan.count())
            .map(|n| {
                let t = plan.sequence_time(n).unwrap();
                sequence.video_at(t).map(|(c, s)| (c.id, s))
            })
            .collect()
    }

    fn planned(plan: &SequencePlan) -> Vec<Option<(ClipId, Time)>> {
        (0..plan.count())
            .map(|n| {
                let shot = plan.shot(n).unwrap();
                let s = plan.source_time(n).unwrap();
                shot.clip().zip(s)
            })
            .collect()
    }

    /// With one clip at 0 the plan's frames and their times are
    /// `FramePlan`'s over the trim (narrowed by a range as `render
    /// --range` narrows it), at every rate, so that an export of M2's
    /// shape makes the frames it made. Control: a plan whose frames start
    /// a frame late, given to the same check, fails.
    #[test]
    fn one_clip_at_0_is_the_frame_plan() {
        let same = |seq: &SequencePlan, frames: &FramePlan| {
            seq.count() == frames.count()
                && seq.duration() == frames.duration()
                && seq.rate() == frames.rate()
                && seq.segments().len() == 1
                && (0..=frames.count()).all(|n| {
                    seq.export_time(n).unwrap() == frames.sequence_time(n).unwrap()
                        && (n == frames.count()
                            || seq.source_time(n).unwrap() == Some(frames.source_time(n).unwrap()))
                })
        };
        for rate in [
            FrameRate::FPS_23_976,
            FrameRate::FPS_25,
            FrameRate::FPS_29_97,
            FrameRate::FPS_60,
        ] {
            let p = template(rate);
            for (start, length) in [
                (Time::ZERO, Time::from_secs(2)),
                (secs(1, 3), secs(7, 5)),
                (secs(1001, 30000), secs(1001, 30000)),
                (secs(5, 2), secs(1, 1000)),
            ] {
                let c = clip_of(&p, 1, 1, Time::ZERO, start, length);
                let trim = c.source;
                let s = sequence_of(&p, vec![(TrackKind::Video, false, vec![c])]);
                let seq = SequencePlan::new(&s, None, &|_| None).unwrap();
                let frames = FramePlan::new(trim, rate).unwrap();
                assert!(same(&seq, &frames), "{rate:?} {trim:?}");
                // A range narrows it as a trim within the trim does.
                let (a, b) = (secs(1, 7), length);
                if a < b {
                    let r = Range { start: a, end: b };
                    let seq = SequencePlan::new(&s, Some(r), &|_| None).unwrap();
                    let narrowed = Range {
                        start: trim.start.checked_add(a).unwrap(),
                        end: trim.end,
                    };
                    let frames = FramePlan::new(narrowed, rate).unwrap();
                    assert!(same(&seq, &frames), "{rate:?} {trim:?} from {a:?}");
                }
                // The control: the frames a frame late.
                let late = Range {
                    start: trim.start.checked_add(rate.frame_duration()).unwrap(),
                    end: trim.end.checked_add(rate.frame_duration()).unwrap(),
                };
                let frames = FramePlan::new(late, rate).unwrap();
                spherecut_testkit::control::must_fail(
                    "the frame plan a frame late",
                    same(&seq, &frames),
                );
            }
        }
    }

    /// A clip whose picture ends early (a camera's pair's shorter lens)
    /// shows until there: the rest of its span shows the clip beneath it,
    /// or a gap, and the export ends at the latest end left. With one
    /// clip it is `ended_at`'s trim.
    #[test]
    fn a_clip_whose_picture_ends_early_shows_until_there() {
        let rate = FrameRate::FPS_30;
        let p = template(rate);
        let s = |x: i64| Time::from_secs(x);
        let lone = clip_of(&p, 1, 1, Time::ZERO, s(1), s(4));
        let seq = sequence_of(&p, vec![(TrackKind::Video, false, vec![lone.clone()])]);
        let ends = |c: &Clip| (c.media == MediaId(1)).then(|| s(3));
        let plan = SequencePlan::new(&seq, None, &ends).unwrap();
        let trim = ended_at(lone.source, Some(s(3)));
        assert_eq!(plan.count(), FramePlan::new(trim, rate).unwrap().count());
        assert_eq!(plan.count(), 60);

        // Over a clip of media 2 below it, and before a gap and a clip.
        let below = clip_of(&p, 2, 2, Time::ZERO, Time::ZERO, s(3));
        let after = clip_of(&p, 3, 2, s(5), Time::ZERO, s(1));
        let seq = sequence_of(
            &p,
            vec![
                (TrackKind::Video, false, vec![below, after]),
                (TrackKind::Video, false, vec![lone]),
            ],
        );
        let plan = SequencePlan::new(&seq, None, &ends).unwrap();
        let shots: Vec<(u64, u64, Option<ClipId>)> = plan
            .segments()
            .iter()
            .map(|g| (g.first, g.count, g.shot.clip()))
            .collect();
        assert_eq!(
            shots,
            vec![
                (0, 60, Some(ClipId(1))),
                (60, 30, Some(ClipId(2))),
                (90, 60, None),
                (150, 30, Some(ClipId(3))),
            ]
        );
    }

    /// A clip whose pair ends at or before the first frame it shows is
    /// the one [`SequencePlan::pair_too_short`] names, with its first
    /// frame's source time: here media 1's clip at 0 from source 1 s,
    /// covered by clip 3 above until 3 s, first shows source 4 s, past a
    /// pair that ends at 3.5 s. Controls: the pair ending at 4.5 s, past
    /// that frame, and clip 3 taken away (clip 1 then first shows source
    /// 1 s), name none.
    #[test]
    fn a_pair_that_ends_before_its_clips_first_frame_is_named() {
        let rate = FrameRate::FPS_30;
        let p = template(rate);
        let s = |x: i64| Time::from_secs(x);
        let pair = clip_of(&p, 1, 1, Time::ZERO, s(1), s(5));
        let above = clip_of(&p, 3, 2, Time::ZERO, Time::ZERO, s(3));
        let seq = sequence_of(
            &p,
            vec![
                (TrackKind::Video, false, vec![pair.clone()]),
                (TrackKind::Video, false, vec![above]),
            ],
        );
        let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
        let ends_at = |at: Time| move |m: MediaId| (m == MediaId(1)).then_some(at);
        let short = plan.pair_too_short(&ends_at(secs(7, 2)));
        assert_eq!(
            short,
            Some(TooShort {
                clip: ClipId(1),
                media: MediaId(1),
                end: secs(7, 2),
                first: s(4),
            })
        );
        spherecut_testkit::control::must_fail(
            "a pair that ends past the clip's first frame, named",
            plan.pair_too_short(&ends_at(secs(9, 2))).is_some(),
        );
        let alone = sequence_of(&p, vec![(TrackKind::Video, false, vec![pair])]);
        let plan = SequencePlan::new(&alone, None, &|_| None).unwrap();
        assert_eq!(plan.pair_too_short(&ends_at(secs(7, 2))), None);
    }

    /// The media a sequence shows are those of the clips its frames
    /// show, in order: not a clip covered whole by one above, not an
    /// audio track's, not a muted track's. Control: with the top track
    /// taken away, the covered clip's media is shown.
    #[test]
    fn the_media_shown_are_those_the_frames_show() {
        let p = template(FrameRate::FPS_30);
        let s = |x: i64| Time::from_secs(x);
        let covered = clip_of(&p, 1, 1, s(1), Time::ZERO, s(1));
        let top = clip_of(&p, 2, 2, Time::ZERO, Time::ZERO, s(3));
        let heard = clip_of(&p, 3, 3, Time::ZERO, Time::ZERO, s(3));
        let muted = clip_of(&p, 4, 4, s(3), Time::ZERO, s(1));
        let later = clip_of(&p, 5, 5, s(4), Time::ZERO, s(1));
        let seq = sequence_of(
            &p,
            vec![
                (
                    TrackKind::Video,
                    false,
                    vec![covered.clone(), later.clone()],
                ),
                (TrackKind::Video, true, vec![muted]),
                (TrackKind::Video, false, vec![top]),
                (TrackKind::Audio, false, vec![heard]),
            ],
        );
        assert_eq!(shown_media(&seq), vec![MediaId(2), MediaId(5)]);
        let uncovered = sequence_of(&p, vec![(TrackKind::Video, false, vec![covered, later])]);
        spherecut_testkit::control::must_fail(
            "the covered clip's media left out once uncovered",
            !shown_media(&uncovered).contains(&MediaId(1)),
        );
    }

    /// A range past the sequence's end is brought back to it, and one
    /// with no frame is refused.
    #[test]
    fn a_range_is_held_to_the_sequence() {
        let rate = FrameRate::FPS_30;
        let p = template(rate);
        let s = |x: i64| Time::from_secs(x);
        let c = clip_of(&p, 1, 1, s(1), Time::ZERO, s(2));
        let seq = sequence_of(&p, vec![(TrackKind::Video, false, vec![c])]);
        let whole = SequencePlan::new(&seq, None, &|_| None).unwrap();
        assert_eq!(whole.count(), 90);
        assert_eq!(whole.segments()[0].shot, Shot::Gap);
        assert_eq!(whole.media(), vec![MediaId(1)]);
        let past = Range {
            start: s(2),
            end: s(9),
        };
        let plan = SequencePlan::new(&seq, Some(past), &|_| None).unwrap();
        assert_eq!(plan.count(), 30);
        assert_eq!(
            plan.span(),
            Range {
                start: s(2),
                end: s(3)
            }
        );
        assert_eq!(plan.source_time(0).unwrap(), Some(s(1)));
        let none = Range {
            start: s(3),
            end: s(4),
        };
        assert!(matches!(
            SequencePlan::new(&seq, Some(none), &|_| None),
            Err(ExportError::Invalid(_))
        ));
    }

    /// Tracks, each muted or not with its clips' (gap before, length,
    /// trim start) in 120ths of a second.
    type Tracks = Vec<(bool, Vec<(i64, i64, i64)>)>;

    /// A random sequence: up to three video tracks (some muted) and an
    /// audio track, each clip at a time in 120ths of a second so that
    /// edges fall between frames at every rate, lengths likewise.
    fn arb_sequence() -> impl Strategy<Value = (Tracks, i64, usize)> {
        let track = (
            prop::bool::weighted(0.2),
            prop::collection::vec((0i64..40, 1i64..400, 0i64..200), 0..6),
        );
        (prop::collection::vec(track, 1..4), 0i64..2000, 0usize..8)
    }

    const RATES: [FrameRate; 8] = [
        FrameRate::FPS_23_976,
        FrameRate::FPS_24,
        FrameRate::FPS_25,
        FrameRate::FPS_29_97,
        FrameRate::FPS_30,
        FrameRate::FPS_50,
        FrameRate::FPS_59_94,
        FrameRate::FPS_60,
    ];

    proptest! {
        /// The plan's segments hold the frames in order, each segment a
        /// maximal run of one shot, and every frame shows what
        /// `Sequence::video_at` shows at its time, source time and all:
        /// the segments against a frame-by-frame evaluation.
        #[test]
        fn the_segments_are_video_at_frame_by_frame(
            (tracks, range_from, rate) in arb_sequence(),
        ) {
            let rate = RATES[rate];
            let p = template(rate);
            let tick = |k: i64| secs(k, 120);
            let mut id = 0;
            let mut tracks: Vec<(TrackKind, bool, Vec<Clip>)> = tracks
                .into_iter()
                .map(|(muted, clips)| {
                    // Gaps then lengths, so the clips never overlap.
                    let mut at = 0;
                    let clips = clips
                        .into_iter()
                        .map(|(gap, len, start)| {
                            id += 1;
                            at += gap;
                            let c = clip_of(&p, id, id % 3 + 1, tick(at), tick(start), tick(len));
                            at += len;
                            c
                        })
                        .collect();
                    (TrackKind::Video, muted, clips)
                })
                .collect();
            tracks.push((
                TrackKind::Audio,
                false,
                vec![clip_of(&p, 999, 1, tick(10), Time::ZERO, tick(300))],
            ));
            let seq = sequence_of(&p, tracks);
            if seq.end() == Time::ZERO {
                return Ok(());
            }
            let range = (range_from > 0).then(|| Range {
                start: secs(range_from, 1000),
                end: seq.end(),
            });
            let plan = match SequencePlan::new(&seq, range, &|_| None) {
                Ok(p) => p,
                Err(_) => {
                    // Only a range that starts at or past the end.
                    prop_assert!(range.is_some_and(|r| r.start >= r.end));
                    return Ok(());
                }
            };
            let a = range.map_or(Time::ZERO, |r| r.start);
            prop_assert_eq!(plan.count(), frame_count(seq.end().checked_sub(a).unwrap(), rate).unwrap());
            // In order, back to back, each at least a frame, no two
            // neighbours the same shot.
            let mut next = 0;
            for (i, s) in plan.segments().iter().enumerate() {
                prop_assert_eq!(s.first, next);
                prop_assert!(s.count >= 1);
                if i > 0 {
                    prop_assert_ne!(plan.segments()[i - 1].shot, s.shot);
                }
                next = s.end();
            }
            prop_assert_eq!(next, plan.count());
            prop_assert_eq!(planned(&plan), naive(&seq, &plan));
        }

        /// Every counted frame starts before the end, and the next one
        /// doesn't.
        #[test]
        fn the_count_is_exact(
            num in 1i64..10_000_000,
            den in 1i64..100_000,
            rate in prop::sample::select(vec![
                FrameRate::FPS_23_976, FrameRate::FPS_24, FrameRate::FPS_25,
                FrameRate::FPS_29_97, FrameRate::FPS_30, FrameRate::FPS_50,
                FrameRate::FPS_59_94, FrameRate::FPS_60,
            ]),
        ) {
            let len = secs(num, den);
            let n = frame_count(len, rate).unwrap();
            prop_assert!(n >= 1);
            let start = |k: u64| rate.frame_to_time(k as i64).unwrap();
            prop_assert!(start(n - 1) < len);
            prop_assert!(start(n) >= len);
        }
    }
}
