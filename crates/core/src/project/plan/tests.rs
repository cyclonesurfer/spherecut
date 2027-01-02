//! The plan's tests (moved from `spherecut-export` with the plan in
//! M5.4): the frame count, a pair that ends before its clip's first
//! frame, the media shown, a range held to the sequence, the clips heard,
//! the frame under a time, and the segments against a frame-by-frame walk
//! of the tracks. The export keeps those that hold the plan to its
//! `FramePlan` and `ended_at`.

use proptest::prelude::*;

use super::*;
use crate::project::{
    Caps, ClipAudio, Fingerprint, INITIAL_VIEW, Media, MediaVideo, Project, Source, Stabilize,
    Track, TrackId,
};
use crate::time::Rational;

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

/// A project of one 100 s clip at `rate`: its sequence and clip are the
/// templates the sequences below are made of.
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

/// `p`'s sequence with these tracks, each a kind, muted or not, and its
/// clips, sorted.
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

/// What each frame of `plan` shows, frame by frame from `sequence`'s own
/// `video_at`, beside what the plan says: (clip, source time).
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

/// A clip whose pair ends at or before the first frame it shows is the
/// one [`SequencePlan::pair_too_short`] names, with its first frame's
/// source time: here media 1's clip at 0 from source 1 s, covered by clip
/// 3 above until 3 s, first shows source 4 s, past a pair that ends at
/// 3.5 s. Controls: the pair ending at 4.5 s, past that frame, and clip 3
/// taken away (clip 1 then first shows source 1 s), name none.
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

/// The media a sequence shows are those of the clips its frames show, in
/// order: not a clip covered whole by one above, not an audio track's,
/// not a muted track's. Control: with the top track taken away, the
/// covered clip's media is shown.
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

/// The clips heard are every clip on an unmuted track, video or audio,
/// a covered video clip among them, but a video clip whose own sound is
/// off (M5.9, review finding 1): the flag decides, not the link, so
/// unlinking the pair or removing the sound changes nothing heard, and
/// a linked clip whose sound is on is heard beside its partner. Control:
/// the rule before the review, by the link, hears the unlinked picture
/// again, its sound doubled.
#[test]
fn the_clips_heard_leave_out_muted_tracks_and_pictures_whose_sound_is_off() {
    let p = template(FrameRate::FPS_30);
    let s = |x: i64| Time::from_secs(x);
    let covered = clip_of(&p, 1, 1, s(1), Time::ZERO, s(1));
    let top = clip_of(&p, 2, 2, Time::ZERO, Time::ZERO, s(3));
    let linked = Clip {
        link: Some(ClipId(5)),
        audio: ClipAudio::OFF,
        ..clip_of(&p, 3, 3, s(3), Time::ZERO, s(1))
    };
    let muted = clip_of(&p, 4, 4, s(4), Time::ZERO, s(1));
    let sound = Clip {
        link: Some(ClipId(3)),
        ..clip_of(&p, 5, 3, s(3), Time::ZERO, s(1))
    };
    let tracks = |linked: Clip, sound: Option<Clip>| {
        vec![
            (TrackKind::Video, false, vec![covered.clone(), linked]),
            (TrackKind::Video, true, vec![muted.clone()]),
            (TrackKind::Video, false, vec![top.clone()]),
            (TrackKind::Audio, false, sound.into_iter().collect()),
        ]
    };
    let ids = |seq: &Sequence| heard(seq).map(|c| c.id.0).collect::<Vec<u64>>();
    let seq = sequence_of(&p, tracks(linked.clone(), Some(sound.clone())));
    assert_eq!(ids(&seq), vec![1, 2, 5]);

    // Unlinked: the same clips heard.
    let unlinked_picture = Clip {
        link: None,
        ..linked.clone()
    };
    let unlinked = sequence_of(
        &p,
        tracks(
            unlinked_picture.clone(),
            Some(Clip {
                link: None,
                ..sound.clone()
            }),
        ),
    );
    assert_eq!(ids(&unlinked), vec![1, 2, 5]);
    // The sound alone deleted: the picture stays silent.
    let deleted = sequence_of(&p, tracks(unlinked_picture, None));
    assert_eq!(ids(&deleted), vec![1, 2]);
    // A linked picture whose own sound is on is heard with its partner.
    let both = sequence_of(
        &p,
        tracks(
            Clip {
                audio: ClipAudio::ON,
                ..linked
            },
            Some(sound),
        ),
    );
    assert_eq!(ids(&both), vec![1, 3, 2, 5]);

    let by_link = |seq: &Sequence| -> Vec<u64> {
        seq.tracks
            .iter()
            .filter(|t| !t.muted)
            .flat_map(|t| {
                t.clips
                    .iter()
                    .filter(move |c| t.kind == TrackKind::Audio || c.link.is_none())
            })
            .map(|c| c.id.0)
            .collect()
    };
    spherecut_testkit::control::must_fail(
        "the rule by the link, unlinked",
        by_link(&unlinked) == vec![1, 2, 5],
    );
}

/// A range past the sequence's end is brought back to it, and one with
/// no frame is refused.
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
        Err(PlanError::NoFrames { .. })
    ));
}

/// The frame under a time is the one whose span holds it, held to the
/// frames there are.
#[test]
fn the_frame_at_a_time_is_the_one_whose_span_holds_it() {
    let rate = FrameRate::FPS_29_97;
    let p = template(rate);
    let c = clip_of(&p, 1, 1, Time::ZERO, Time::ZERO, Time::from_secs(1));
    let seq = sequence_of(&p, vec![(TrackKind::Video, false, vec![c])]);
    let plan = SequencePlan::new(&seq, None, &|_| None).unwrap();
    assert_eq!(plan.count(), 30);
    let f = |n: i64| rate.frame_to_time(n).unwrap();
    assert_eq!(plan.frame_at(f(7)), 7);
    assert_eq!(
        plan.frame_at(f(8).checked_sub(secs(1, 1_000_000)).unwrap()),
        7
    );
    assert_eq!(plan.frame_at(secs(-1, 2)), 0);
    assert_eq!(plan.frame_at(Time::from_secs(5)), 29);
}

/// Tracks, each muted or not with its clips' (gap before, length, trim
/// start) in 120ths of a second.
type Tracks = Vec<(bool, Vec<(i64, i64, i64)>)>;

/// A random sequence: up to three video tracks (some muted) and an audio
/// track, each clip at a time in 120ths of a second so that edges fall
/// between frames at every rate, lengths likewise.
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
    /// `Sequence::video_at` shows at its time, source time and all: the
    /// segments against a frame-by-frame evaluation.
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
        rate in prop::sample::select(RATES.to_vec()),
    ) {
        let len = secs(num, den);
        let n = frame_count(len, rate).unwrap();
        prop_assert!(n >= 1);
        let start = |k: u64| rate.frame_to_time(k as i64).unwrap();
        prop_assert!(start(n - 1) < len);
        prop_assert!(start(n) >= len);
    }
}
