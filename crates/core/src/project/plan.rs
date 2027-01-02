//! What each frame of a sequence shows (m5-plan 4 and 5, D122, D123):
//! frame `n` of a plan is at sequence time `start + n / rate` and shows
//! what [`Sequence::video_at`] shows there, a clip's source or a gap,
//! the frames grouped in [`Segment`]s, each a run of frames that show
//! the same clip (or a gap). The export renders a plan's frames and the
//! player plays them, so both show one clip for one frame by one rule
//! (built in M5.2 in `spherecut-export`, moved here in M5.4 so that
//! playback, which doesn't depend on the export, reads the same plan).
//!
//! [`heard`] is the other half of the rule: the clips whose sound a
//! sequence plays, which the export's mix and playback's both sum.

use crate::project::{Clip, ClipId, MediaId, Range, Sequence, TrackKind};
use crate::time::{FrameRate, Rounding, Time, TimeError};

/// Why a sequence has no plan.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    /// A time of its frames doesn't fit a [`Time`].
    #[error("the sequence's frames: {0}")]
    Time(TimeError),
    /// The range asked for holds no frame.
    #[error(
        "the sequence from {:.3} s to {:.3} s has no frames",
        start.to_secs_f64(),
        end.to_secs_f64()
    )]
    NoFrames { start: Time, end: Time },
}

impl From<TimeError> for PlanError {
    fn from(e: TimeError) -> Self {
        PlanError::Time(e)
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

/// What a frame of a sequence shows.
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

/// A run of consecutive frames that show the same clip, or a gap: frames
/// `first` to `first + count − 1`.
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

/// The clips whose sound `sequence` plays (m5-plan amendment 2): every
/// clip on an unmuted track, video or audio, but a video clip whose own
/// sound is off ([`ClipAudio`](super::ClipAudio), M5.9: off once its
/// sound is laid on an audio track), whatever its link; a video clip
/// under another still sounds. Track by track, each track's in time
/// order.
pub fn heard(sequence: &Sequence) -> impl Iterator<Item = &Clip> {
    sequence.tracks.iter().filter(|t| !t.muted).flat_map(|t| {
        t.clips
            .iter()
            .filter(move |c| t.kind == TrackKind::Audio || c.audio.is_on())
    })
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

/// The frames of a sequence (m5-plan 4, D122): frame `n` is at sequence
/// time `start + n / rate`, and there is one for every `n` with `start +
/// n / rate < end`, counted exactly, each showing the topmost unmuted
/// video clip under its time ([`Sequence::video_at`]), or a gap. The
/// frames are grouped in [`Segment`]s, maximal runs that show the same
/// clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SequencePlan {
    /// The plan's start in the sequence: frame 0's time.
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
    /// brought back: with one clip at 0 this is the export's `ended_at`
    /// rule. [`PlanError::NoFrames`] for a range with no frame in it.
    pub fn new(
        sequence: &Sequence,
        range: Option<Range>,
        ended: &dyn Fn(&Clip) -> Option<Time>,
    ) -> Result<SequencePlan, PlanError> {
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
                    TrackKind::Video => clip_end(c)?,
                    TrackKind::Audio => c.end(),
                };
                last = last.max(end);
            }
        }
        let (start, end) = match range {
            Some(r) => (r.start, r.end.min(last)),
            None => (Time::ZERO, last),
        };
        let length = end.checked_sub(start)?;
        let count = frame_count(length, rate)?;
        if count == 0 {
            return Err(PlanError::NoFrames { start, end });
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
        plan.duration = plan.export_time(count)?;
        plan.sequence_time(count)?;

        // The times where what shows can change: every unmuted video
        // clip's start and (brought back) end inside the plan.
        let video: Vec<_> = sequence
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video && !t.muted)
            .collect();
        let mut edges = vec![start, end];
        for t in &video {
            for c in &t.clips {
                for e in [c.at, clip_end(c)?] {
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
            let (first, after) = (frame_at(from)?, frame_at(to)?);
            if after <= first {
                continue;
            }
            let shot = shown(from)?;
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

    /// The frames of one clip of media 0, trimmed to `trim`, at 0 in a
    /// sequence at `rate`: the export's pipeline tests' plan, which read
    /// a source with no project. [`PlanError::NoFrames`] for a trim with
    /// no frame in it.
    #[doc(hidden)]
    pub fn of_trim(trim: Range, rate: FrameRate) -> Result<SequencePlan, PlanError> {
        let length = trim.end.checked_sub(trim.start)?;
        let count = frame_count(length, rate)?;
        if count == 0 {
            return Err(PlanError::NoFrames {
                start: trim.start,
                end: trim.end,
            });
        }
        let mut plan = SequencePlan {
            start: Time::ZERO,
            end: length,
            rate,
            count,
            duration: Time::ZERO,
            segments: vec![Segment {
                first: 0,
                count,
                shot: Shot::Clip {
                    clip: ClipId(0),
                    media: MediaId(0),
                    at: Time::ZERO,
                    start: trim.start,
                },
            }],
        };
        plan.duration = plan.export_time(count)?;
        trim.start.checked_add(plan.duration)?;
        Ok(plan)
    }

    pub fn count(&self) -> u64 {
        self.count
    }

    pub fn rate(&self) -> FrameRate {
        self.rate
    }

    /// How long the plan's frames last: `count / rate`.
    pub fn duration(&self) -> Time {
        self.duration
    }

    /// The plan's span in the sequence: from frame 0's time to where
    /// the range or the sequence ends (the audio's span too).
    pub fn span(&self) -> Range {
        Range {
            start: self.start,
            end: self.end,
        }
    }

    /// Frame `n`'s time from the plan's start, `n / rate`: it fits for
    /// every `n` up to [`count`](Self::count).
    pub fn export_time(&self, n: u64) -> Result<Time, TimeError> {
        let n = i64::try_from(n).map_err(|_| TimeError::Overflow)?;
        self.rate.frame_to_time(n)
    }

    /// Frame `n`'s time in the sequence, `start + n / rate`: it fits for
    /// every `n` up to [`count`](Self::count).
    pub fn sequence_time(&self, n: u64) -> Result<Time, TimeError> {
        self.start.checked_add(self.export_time(n)?)
    }

    /// The frame whose span holds sequence time `t`, `⌊(t − start) ·
    /// rate⌋` held to the frames there are: 0 before the start, the last
    /// at or past the end.
    pub fn frame_at(&self, t: Time) -> u64 {
        let from_start = t.checked_sub(self.start).unwrap_or(Time::ZERO);
        let n = self
            .rate
            .time_to_frame(from_start, Rounding::Floor)
            .unwrap_or(0);
        u64::try_from(n).unwrap_or(0).min(self.count - 1)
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
}

#[cfg(test)]
mod tests;
