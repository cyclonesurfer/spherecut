//! A sequence's plan cut into runs (D123): the stretches one player
//! plays straight through, with no seek. A run is a maximal stretch of
//! the plan's segments that show one media at one offset, `start − at`,
//! so that the media's frames follow on from one clip to the next: a
//! razor's cut, where two clips of one file meet with nothing cut out
//! between them, is inside a run, and every other cut (to another file,
//! a slip of the same file, a gap) ends one. A gap is a run of its own.

use std::ops::Range;

use spherecut_core::project::MediaId;
use spherecut_core::project::plan::{SequencePlan, Shot};
use spherecut_core::{Time, TimeError};

/// What a run shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunShot {
    Gap,
    /// `media` at sequence time `t` plus `offset`.
    Clip {
        media: MediaId,
        offset: Time,
    },
}

/// A run of the plan's frames `first` to `end − 1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run {
    pub first: u64,
    pub end: u64,
    pub shot: RunShot,
    /// The plan's segments it holds.
    pub segments: Range<usize>,
}

impl RunShot {
    fn of(shot: &Shot) -> Result<RunShot, TimeError> {
        Ok(match *shot {
            Shot::Gap => RunShot::Gap,
            Shot::Clip {
                media, at, start, ..
            } => RunShot::Clip {
                media,
                offset: start.checked_sub(at)?,
            },
        })
    }
}

/// The runs of `plan`, in order, every frame in one.
pub(crate) fn runs(plan: &SequencePlan) -> Result<Vec<Run>, TimeError> {
    let mut out: Vec<Run> = Vec::new();
    for (i, s) in plan.segments().iter().enumerate() {
        let shot = RunShot::of(&s.shot)?;
        match out.last_mut() {
            Some(r) if r.shot == shot && shot != RunShot::Gap && r.end == s.first => {
                r.end = s.end();
                r.segments.end = i + 1;
            }
            _ => out.push(Run {
                first: s.first,
                end: s.end(),
                shot,
                segments: i..i + 1,
            }),
        }
    }
    Ok(out)
}

/// The run that holds frame `n`: the last when `n` is past them all, 0
/// for no runs.
pub(crate) fn run_of(runs: &[Run], n: u64) -> usize {
    runs.partition_point(|r| r.end <= n)
        .min(runs.len().saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use spherecut_core::project::{
        Caps, Clip, ClipId, Fingerprint, INITIAL_VIEW, Media, MediaVideo, Project, Range as Span,
        Source, Stabilize, Track, TrackId, TrackKind,
    };
    use spherecut_core::{FrameRate, Rational};

    use super::*;

    fn secs(n: i64) -> Time {
        Time::from_secs(n)
    }

    fn sequence(clips: &[(u64, u64, i64, i64, i64)]) -> spherecut_core::project::Sequence {
        let media = Media {
            id: MediaId::NEW,
            path: "/clips/a.mp4".into(),
            fingerprint: Fingerprint {
                bytes: 1,
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 64,
                height: 32,
                rate: FrameRate::FPS_30,
                duration: secs(100),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        };
        let project = Project::untitled(media, INITIAL_VIEW).unwrap();
        let mut seq = project.sequences()[0].clone();
        let template = seq.tracks[0].clips[0].clone();
        seq.tracks = vec![Track {
            id: TrackId(50),
            kind: TrackKind::Video,
            clips: clips
                .iter()
                .map(|&(id, media, at, start, end)| Clip {
                    id: ClipId(id),
                    media: MediaId(media),
                    at: secs(at),
                    source: Span {
                        start: secs(start),
                        end: secs(end),
                    },
                    ..template.clone()
                })
                .collect(),
            name: String::new(),
            muted: false,
            locked: false,
        }];
        seq
    }

    #[test]
    fn a_razor_is_inside_a_run_and_every_other_cut_ends_one() {
        // Clip 1 and its razor's other half 2; 3 the same file slipped;
        // a gap; 4 another file; 5 the first file where 2 left off, but
        // after another clip.
        let seq = sequence(&[
            (1, 1, 0, 10, 12),
            (2, 1, 2, 12, 13),
            (3, 1, 3, 20, 21),
            (4, 2, 5, 0, 1),
            (5, 1, 6, 16, 17),
        ]);
        let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
        let cut = runs(&plan).unwrap();
        let shots: Vec<(u64, u64, RunShot)> =
            cut.iter().map(|r| (r.first, r.end, r.shot)).collect();
        let clip = |media, offset| RunShot::Clip {
            media: MediaId(media),
            offset: secs(offset),
        };
        assert_eq!(
            shots,
            [
                (0, 90, clip(1, 10)),
                (90, 120, clip(1, 17)),
                (120, 150, RunShot::Gap),
                (150, 180, clip(2, -5)),
                (180, 210, clip(1, 10)),
            ]
        );
        assert_eq!(cut[0].segments, 0..2);
        assert_eq!(run_of(&cut, 0), 0);
        assert_eq!(run_of(&cut, 89), 0);
        assert_eq!(run_of(&cut, 90), 1);
        assert_eq!(run_of(&cut, 209), 4);
        assert_eq!(run_of(&cut, 10_000), 4);
        // A razor at a time off the frames is still one run.
        let third = Time(Rational::new(1, 3).unwrap());
        let mut seq = sequence(&[(1, 1, 0, 10, 12), (2, 1, 2, 12, 13)]);
        let plus = |s: i64| secs(s).checked_add(third).unwrap();
        seq.tracks[0].clips[0].source.end = plus(11);
        seq.tracks[0].clips[1].at = plus(1);
        seq.tracks[0].clips[1].source.start = plus(11);
        let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
        assert_eq!(runs(&plan).unwrap().len(), 1);
    }
}
