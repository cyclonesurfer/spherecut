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
//! The plan is core's (`spherecut_core::project::plan`, since M5.4, so
//! that playback reads the same one), named here as it was.

use spherecut_core::TimeError;
use spherecut_core::project::Range;
use spherecut_core::time::{FrameRate, Time};
use spherecut_media::backend::VideoStreamInfo;

pub use spherecut_core::project::plan::{
    PlanError, Segment, SequencePlan, Shot, TooShort, frame_count, heard, shown_media,
};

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

#[cfg(test)]
mod tests {
    use spherecut_core::project::{Clip, Sequence};
    use spherecut_core::time::Rational;

    use super::*;

    fn secs(num: i64, den: i64) -> Time {
        Time::seconds(Rational::new(num, den).unwrap())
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
}
