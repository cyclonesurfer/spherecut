//! The editing operations' tests (m5-plan 3.4): each operation on a small
//! timeline, then property tests over random timelines and operations.

use proptest::prelude::*;

use super::*;
use crate::project::testutil::{media, view};
use crate::project::{Clip, Media, MediaId, Project, Sequence, Track};
use crate::time::Rational;

/// Frame `n` at 30 fps.
fn f(n: i64) -> Time {
    Time::seconds(Rational::new(n, 30).unwrap())
}

fn apply(p: &mut Project, planned: &Planned) {
    if !planned.edits.is_empty() {
        p.apply(&planned.edits).unwrap();
    }
}

/// A sequence of media 1 (30 s) on V1 with an empty V2 and A1, media 2
/// (20 s) added: ids are media 1, sequence 2, V1 3, clip 4, keys 5 to 7,
/// then media 8, V2 9 and A1 10.
fn project() -> Project {
    let mut p = Project::untitled(media("/m/a.mp4", 30), view()).unwrap();
    let s = p.the_sequence().id;
    let track = |kind| Track {
        id: TrackId::NEW,
        kind,
        clips: Vec::new(),
        name: String::new(),
        muted: false,
        locked: false,
    };
    p.apply(&[
        Edit::AddMedia {
            media: media("/m/b.mp4", 20),
        },
        Edit::AddTrack {
            sequence: s,
            track: track(TrackKind::Video),
            index: None,
        },
        Edit::AddTrack {
            sequence: s,
            track: track(TrackKind::Audio),
            index: None,
        },
    ])
    .unwrap();
    p
}

const V1: TrackId = TrackId(3);
const V2: TrackId = TrackId(9);
const A1: TrackId = TrackId(10);
const CLIP: ClipId = ClipId(4);

/// A cut of `media` from `start` to `end` (frames), looking as clip 4 does.
fn cut(_: &Project, media: MediaId, start: i64, end: i64, audio: Option<TrackId>) -> Cut {
    let mut clip = project().clip(CLIP).unwrap().clone();
    clip.media = media;
    clip.source = Range {
        start: f(start),
        end: f(end),
    };
    Cut { clip, audio }
}

fn seq(p: &Project) -> &Sequence {
    p.the_sequence()
}

fn spans(p: &Project, track: TrackId) -> Vec<(i64, i64, u64)> {
    let (_, t) = p.track(track).unwrap();
    t.clips
        .iter()
        .map(|c| {
            let fr = |t: Time| (t.to_secs_f64() * 30.0).round() as i64;
            (fr(c.at), fr(c.end()), c.media.0)
        })
        .collect()
}

/// What frame `n` shows: the media and the source frame, or none.
fn shows(p: &Project, n: i64) -> Option<(u64, i64)> {
    seq(p)
        .video_at(f(n))
        .map(|(c, t)| (c.media.0, (t.to_secs_f64() * 30.0).round() as i64))
}

#[test]
fn a_schema_4_sequence_is_single_clip_and_more_is_refused_by_name() {
    let p = project();
    assert!(p.single_clip("export").is_ok());
    let mut p2 = p.clone();
    let c = cut(&p2, MediaId(8), 0, 30, None);
    let planned = overwrite(&p2, V1, f(900), &c).unwrap();
    apply(&mut p2, &planned);
    let e = p2.single_clip("export").unwrap_err();
    assert_eq!(e.code, Code::Limit);
    assert!(e.message.contains("export"), "{}", e.message);
    // One clip on a muted track is left out of what is seen and heard,
    // so it isn't M2's shape: the surfaces that read a sequence take it.
    let mut muted = p.clone();
    muted
        .apply(&[Edit::SetTrack {
            track: V1,
            name: None,
            muted: Some(true),
            locked: None,
        }])
        .unwrap();
    let e = muted.single_clip("export").unwrap_err();
    assert_eq!(e.code, Code::Limit);
    assert!(e.message.contains("muted track 3"), "{}", e.message);
}

#[test]
fn overwrite_trims_splits_and_removes_what_it_covers() {
    let mut p = project();
    // Over the middle of clip 4 (0 to 900): split.
    let c = cut(&p, MediaId(8), 0, 60, None);
    let planned = overwrite(&p, V1, f(300), &c).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 300, 1), (300, 360, 8), (360, 900, 1)]);
    // The picture after the cut is what it was.
    assert_eq!(shows(&p, 400), Some((1, 400)));
    // Over the inserted clip and into both neighbours.
    let c = cut(&p, MediaId(8), 100, 200, None);
    let planned = overwrite(&p, V1, f(280), &c).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 280, 1), (280, 380, 8), (380, 900, 1)]);
    assert_eq!(shows(&p, 380), Some((1, 380)));
}

#[test]
fn overwrite_with_sound_links_the_two_and_undo_takes_both() {
    let mut p = project();
    let before = p.clone();
    let c = cut(&p, MediaId(8), 0, 90, Some(A1));
    let planned = overwrite(&p, V2, f(30), &c).unwrap();
    let applied = p.apply(&planned.edits).unwrap();
    let (_, v2) = p.track(V2).unwrap();
    let (_, a1) = p.track(A1).unwrap();
    assert_eq!(v2.clips[0].link, Some(a1.clips[0].id));
    assert_eq!(a1.clips[0].link, Some(v2.clips[0].id));
    p.apply_with(&applied.inverse, Ids::Restore).unwrap();
    assert!(p.same_content(&before));
}

#[test]
fn insert_splits_every_track_and_moves_what_follows() {
    let mut p = project();
    let c = cut(&p, MediaId(8), 0, 60, Some(A1));
    let planned = overwrite(&p, V2, f(600), &c).unwrap();
    apply(&mut p, &planned);
    let c = cut(&p, MediaId(8), 300, 330, None);
    let planned = insert(&p, V1, f(300), &c).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 300, 1), (300, 330, 8), (330, 930, 1)]);
    assert_eq!(spans(&p, V2), [(630, 690, 8)]);
    assert_eq!(spans(&p, A1), [(630, 690, 8)]);
    // V2's clip and its sound stay linked after moving.
    let (_, v2) = p.track(V2).unwrap();
    assert!(v2.clips[0].link.is_some());
}

#[test]
fn razor_cuts_the_partner_too_and_links_the_second_halves() {
    let mut p = project();
    let c = cut(&p, MediaId(8), 0, 120, Some(A1));
    let planned = overwrite(&p, V2, f(0), &c).unwrap();
    apply(&mut p, &planned);
    let before = p.clone();
    let planned = razor(&p, f(45), &[V2]).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V2), [(0, 45, 8), (45, 120, 8)]);
    assert_eq!(spans(&p, A1), [(0, 45, 8), (45, 120, 8)]);
    let (_, v2) = p.track(V2).unwrap();
    let (_, a1) = p.track(A1).unwrap();
    assert_eq!(v2.clips[0].link, Some(a1.clips[0].id));
    assert_eq!(v2.clips[1].link, Some(a1.clips[1].id));
    for n in 0..150 {
        assert_eq!(shows(&p, n), shows(&before, n), "frame {n}");
    }
    // The second half keeps the first's keys, as copies.
    assert_eq!(
        v2.clips[1].view.fov.keys[0].value,
        v2.clips[0].view.fov.keys[0].value
    );
    assert_ne!(
        v2.clips[1].view.fov.keys[0].id,
        v2.clips[0].view.fov.keys[0].id
    );
    // At a cut, razor does nothing.
    assert!(razor(&p, f(45), &[V2]).unwrap().edits.is_empty());
}

#[test]
fn lift_leaves_a_gap_and_ripple_delete_closes_it() {
    let mut p = project();
    let planned = razor(&p, f(300), &[V1]).unwrap();
    apply(&mut p, &planned);
    let planned = razor(&p, f(600), &[V1]).unwrap();
    apply(&mut p, &planned);
    let middle = p.track(V1).unwrap().1.clips[1].id;
    let mut lifted = p.clone();
    let planned = lift(&lifted, &[middle], true).unwrap();
    apply(&mut lifted, &planned);
    assert_eq!(spans(&lifted, V1), [(0, 300, 1), (600, 900, 1)]);
    let planned = ripple_delete(&p, &[middle], true).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 300, 1), (300, 600, 1)]);
    assert_eq!(shows(&p, 300), Some((1, 600)));
}

#[test]
fn ripple_delete_is_refused_when_another_track_sits_across_the_gap() {
    let mut p = project();
    let planned = razor(&p, f(300), &[V1]).unwrap();
    apply(&mut p, &planned);
    let c = cut(&p, MediaId(8), 0, 60, None);
    let planned = overwrite(&p, V2, f(0), &c).unwrap();
    apply(&mut p, &planned);
    let c = cut(&p, MediaId(8), 0, 60, None);
    let planned = overwrite(&p, V2, f(100), &c).unwrap();
    apply(&mut p, &planned);
    let first = p.track(V1).unwrap().1.clips[0].id;
    let e = ripple_delete(&p, &[first], true).unwrap_err();
    assert_eq!(e.code, Code::Exists, "{}", e.message);
    // Locked, V2 stays where it is, and the ripple goes through.
    p.apply(&[Edit::SetTrack {
        track: V2,
        name: None,
        muted: None,
        locked: Some(true),
    }])
    .unwrap();
    let planned = ripple_delete(&p, &[first], true).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 600, 1)]);
    assert_eq!(spans(&p, V2), [(0, 60, 8), (100, 160, 8)]);
}

#[test]
fn trim_clamps_at_the_media_and_a_neighbour() {
    let mut p = project();
    let planned = razor(&p, f(300), &[V1]).unwrap();
    apply(&mut p, &planned);
    let first = p.track(V1).unwrap().1.clips[0].id;
    // The tail stops at the next clip.
    let t = trim(&p, first, Edge::Tail, f(10), false, true).unwrap();
    assert_eq!(t.clamped, f(10));
    assert!(t.edits.is_empty());
    // Shortened, then lengthened past the gap: stops at the neighbour.
    let planned = trim(&p, first, Edge::Tail, f(-50), false, true).unwrap();
    apply(&mut p, &planned);
    let t = trim(&p, first, Edge::Tail, f(80), false, true).unwrap();
    assert_eq!(t.clamped, f(30));
    apply(&mut p, &t);
    assert_eq!(spans(&p, V1), [(0, 300, 1), (300, 900, 1)]);
    // The head can't go before the media's start.
    let t = trim(&p, first, Edge::Head, f(-5), false, true).unwrap();
    assert_eq!(t.clamped, f(-5));
}

#[test]
fn ripple_trim_moves_what_follows() {
    let mut p = project();
    let planned = razor(&p, f(300), &[V1]).unwrap();
    apply(&mut p, &planned);
    let first = p.track(V1).unwrap().1.clips[0].id;
    let planned = trim(&p, first, Edge::Tail, f(-100), true, true).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 200, 1), (200, 800, 1)]);
    let planned = trim(&p, first, Edge::Head, f(50), true, true).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 150, 1), (150, 750, 1)]);
    assert_eq!(shows(&p, 0), Some((1, 50)));
}

#[test]
fn roll_slip_and_slide_keep_the_sequence_s_length() {
    let mut p = project();
    let planned = razor(&p, f(300), &[V1]).unwrap();
    apply(&mut p, &planned);
    let planned = razor(&p, f(600), &[V1]).unwrap();
    apply(&mut p, &planned);
    let [a, b, _] = [0, 1, 2].map(|i| p.track(V1).unwrap().1.clips[i].id);
    let end = seq(&p).end();
    // Roll the cut after a: it can't pass a's media end? a is 0..300 of a
    // 900-frame media, so it rolls fully.
    let planned = roll(&p, a, f(20), true).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 320, 1), (320, 600, 1), (600, 900, 1)]);
    assert_eq!(seq(&p).end(), end);
    // Slip b: its span holds, its picture moves.
    let planned = slip(&p, b, f(-100), true).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 320, 1), (320, 600, 1), (600, 900, 1)]);
    assert_eq!(shows(&p, 320), Some((1, 220)));
    // Slide b right: c shortens at its start, a lengthens at its end.
    let planned = slide(&p, b, f(30), true).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V1), [(0, 350, 1), (350, 630, 1), (630, 900, 1)]);
    assert_eq!(seq(&p).end(), end);
    assert_eq!(shows(&p, 630), Some((1, 630)));
}

#[test]
fn move_overwrites_where_it_lands_and_changes_tracks() {
    let mut p = project();
    let c = cut(&p, MediaId(8), 0, 60, None);
    let planned = overwrite(&p, V2, f(0), &c).unwrap();
    apply(&mut p, &planned);
    let moved = p.track(V2).unwrap().1.clips[0].id;
    let planned = move_clips(&p, &[moved], f(100), Some(V1), true).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, V2), []);
    assert_eq!(spans(&p, V1), [(0, 100, 1), (100, 160, 8), (160, 900, 1)]);
    // Left past the sequence's start: clamped.
    let t = move_clips(&p, &[moved], f(-150), None, true).unwrap();
    assert_eq!(t.clamped, f(-50));
    apply(&mut p, &t);
    assert_eq!(spans(&p, V1), [(0, 60, 8), (60, 100, 1), (160, 900, 1)]);
}

#[test]
fn a_locked_track_is_never_changed() {
    let mut p = project();
    p.apply(&[Edit::SetTrack {
        track: V1,
        name: None,
        muted: None,
        locked: Some(true),
    }])
    .unwrap();
    assert_eq!(
        trim(&p, CLIP, Edge::Tail, f(-5), false, true)
            .unwrap_err()
            .code,
        Code::InUse
    );
    assert_eq!(lift(&p, &[CLIP], true).unwrap_err().code, Code::InUse);
    let c = cut(&p, MediaId(8), 0, 60, None);
    assert_eq!(overwrite(&p, V1, f(0), &c).unwrap_err().code, Code::InUse);
    assert!(razor(&p, f(10), &[V1]).unwrap().edits.is_empty());
}

#[test]
fn an_unlinked_trim_makes_a_j_cut() {
    let mut p = project();
    let c = cut(&p, MediaId(8), 30, 120, Some(A1));
    let planned = overwrite(&p, V2, f(300), &c).unwrap();
    apply(&mut p, &planned);
    let sound = p.track(A1).unwrap().1.clips[0].id;
    let planned = trim(&p, sound, Edge::Head, f(-30), false, false).unwrap();
    apply(&mut p, &planned);
    assert_eq!(spans(&p, A1), [(270, 390, 8)]);
    assert_eq!(spans(&p, V2), [(300, 390, 8)]);
    // Still linked.
    assert!(p.track(A1).unwrap().1.clips[0].link.is_some());
}

/// A roll of the sound's cut alone is a split edit (M5.9): with the
/// picture cut at frame 300 on V1 and its sound on A1, a roll of the
/// sound's cut 20 frames later leaves the picture's cut where it was
/// and plays the outgoing sound 20 frames into the incoming picture (an
/// L cut), one earlier plays the incoming sound first (a J cut), and
/// each pair stays in sync, since a roll moves a clip's start in the
/// sequence and in its source together; undo restores it. Control: the
/// same roll linked moves the picture's cut too.
#[test]
fn a_roll_of_the_sound_alone_is_an_l_or_j_cut() {
    let mut p = project();
    let c = cut(&p, MediaId(8), 30, 330, Some(A1));
    let planned = overwrite(&p, V2, f(0), &c).unwrap();
    apply(&mut p, &planned);
    let planned = razor(&p, f(150), &[V2]).unwrap();
    apply(&mut p, &planned);
    let [sound, _] = [0, 1].map(|i| p.track(A1).unwrap().1.clips[i].id);
    let in_sync = |p: &Project| {
        p.the_sequence()
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter_map(|c| {
                let partner = p.clip(c.link?)?;
                let d = |x: &Clip| x.at.checked_sub(x.source.start).unwrap();
                Some(d(c) == d(partner))
            })
            .all(|same| same)
    };
    assert!(in_sync(&p));
    let before = p.clone();
    for (by, sound_cut) in [(20, 170), (-20, 130)] {
        let mut q = before.clone();
        let planned = roll(&q, sound, f(by), false).unwrap();
        let applied = q.apply(&planned.edits).unwrap();
        assert_eq!(spans(&q, V2), [(0, 150, 8), (150, 300, 8)]);
        assert_eq!(spans(&q, A1), [(0, sound_cut, 8), (sound_cut, 300, 8)]);
        assert!(in_sync(&q), "a split edit keeps each pair in sync");
        q.apply(&applied.inverse).unwrap();
        assert!(q.same_content(&before));
        let linked = roll(&before, sound, f(by), true).unwrap();
        let mut r = before.clone();
        r.apply(&linked.edits).unwrap();
        assert_ne!(spans(&r, V2), spans(&q, V2), "control: the linked roll");
    }
}

#[test]
fn links_that_do_not_pair_are_refused() {
    let mut p = project();
    let c = cut(&p, MediaId(8), 0, 60, None);
    let planned = overwrite(&p, V2, f(0), &c).unwrap();
    apply(&mut p, &planned);
    let other = p.track(V2).unwrap().1.clips[0].id;
    // Two video clips: refused by validation.
    let e = p
        .apply(&[Edit::SetLink {
            clip: CLIP,
            link: Some(other),
        }])
        .unwrap_err();
    assert_eq!(e.code(), Code::Invalid);
    assert_eq!(
        p.apply(&[Edit::SetLink {
            clip: CLIP,
            link: Some(CLIP)
        }])
        .unwrap_err()
        .code(),
        Code::Invalid
    );
}

#[test]
fn tracks_are_added_removed_and_named_with_undo() {
    let mut p = project();
    let before = p.clone();
    let applied = p
        .apply(&[Edit::SetTrack {
            track: A1,
            name: Some("Music".into()),
            muted: Some(true),
            locked: None,
        }])
        .unwrap();
    let (s, t) = p.track(A1).unwrap();
    assert_eq!(s.track_label(t), "Music");
    assert!(t.muted);
    p.apply_with(&applied.inverse, Ids::Restore).unwrap();
    assert!(p.same_content(&before));
    let (s, t) = p.track(V2).unwrap();
    assert_eq!(s.track_label(t), "V2");
    let applied = p.apply(&[Edit::RemoveTrack { track: V2 }]).unwrap();
    p.apply_with(&applied.inverse, Ids::Restore).unwrap();
    assert!(p.same_content(&before));
    assert_eq!(
        p.apply(&[Edit::RemoveTrack { track: V1 }])
            .unwrap_err()
            .code(),
        Code::InUse
    );
}

#[test]
fn the_top_video_track_shows_and_a_muted_one_does_not() {
    let mut p = project();
    let c = cut(&p, MediaId(8), 0, 60, None);
    let planned = overwrite(&p, V2, f(100), &c).unwrap();
    apply(&mut p, &planned);
    assert_eq!(shows(&p, 120), Some((8, 20)));
    assert_eq!(shows(&p, 99), Some((1, 99)));
    p.apply(&[Edit::SetTrack {
        track: V2,
        name: None,
        muted: Some(true),
        locked: None,
    }])
    .unwrap();
    assert_eq!(shows(&p, 120), Some((1, 120)));
}

// Property tests (m5-plan 3.4): random timelines, random operations.

#[derive(Debug, Clone)]
enum Op {
    Overwrite {
        track: u8,
        at: i64,
        media: u8,
        start: i64,
        len: i64,
        sound: bool,
    },
    Insert {
        track: u8,
        at: i64,
        media: u8,
        start: i64,
        len: i64,
        sound: bool,
    },
    Razor {
        at: i64,
        track: u8,
    },
    Lift {
        clip: u16,
        linked: bool,
    },
    RippleDelete {
        clip: u16,
        linked: bool,
    },
    Trim {
        clip: u16,
        head: bool,
        d: i64,
        ripple: bool,
        linked: bool,
    },
    Roll {
        clip: u16,
        d: i64,
    },
    Slip {
        clip: u16,
        d: i64,
    },
    Slide {
        clip: u16,
        d: i64,
    },
    Move {
        clip: u16,
        d: i64,
        track: Option<u8>,
    },
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (
            0..2u8,
            0..1200i64,
            0..2u8,
            0..300i64,
            1..200i64,
            any::<bool>()
        )
            .prop_map(|(track, at, media, start, len, sound)| Op::Overwrite {
                track,
                at,
                media,
                start,
                len,
                sound
            }),
        (
            0..2u8,
            0..1200i64,
            0..2u8,
            0..300i64,
            1..200i64,
            any::<bool>()
        )
            .prop_map(|(track, at, media, start, len, sound)| Op::Insert {
                track,
                at,
                media,
                start,
                len,
                sound
            }),
        (0..1200i64, 0..3u8).prop_map(|(at, track)| Op::Razor { at, track }),
        (any::<u16>(), any::<bool>()).prop_map(|(clip, linked)| Op::Lift { clip, linked }),
        (any::<u16>(), any::<bool>()).prop_map(|(clip, linked)| Op::RippleDelete { clip, linked }),
        (
            any::<u16>(),
            any::<bool>(),
            -200..200i64,
            any::<bool>(),
            any::<bool>()
        )
            .prop_map(|(clip, head, d, ripple, linked)| Op::Trim {
                clip,
                head,
                d,
                ripple,
                linked
            }),
        (any::<u16>(), -200..200i64).prop_map(|(clip, d)| Op::Roll { clip, d }),
        (any::<u16>(), -200..200i64).prop_map(|(clip, d)| Op::Slip { clip, d }),
        (any::<u16>(), -200..200i64).prop_map(|(clip, d)| Op::Slide { clip, d }),
        (any::<u16>(), -300..300i64, proptest::option::of(0..2u8))
            .prop_map(|(clip, d, track)| Op::Move { clip, d, track }),
    ]
}

fn all_clips(p: &Project) -> Vec<ClipId> {
    seq(p)
        .tracks
        .iter()
        .flat_map(|t| &t.clips)
        .map(|c| c.id)
        .collect()
}

fn pick(p: &Project, i: u16) -> ClipId {
    let all = all_clips(p);
    all[i as usize % all.len()]
}

fn video(i: u8) -> TrackId {
    [V1, V2][i as usize % 2]
}

fn plan(p: &Project, op: &Op) -> Result<Planned, Problem> {
    let mk = |media: u8, start: i64, len: i64, sound: bool| {
        let m = [MediaId(1), MediaId(8)][media as usize % 2];
        let max = p.media_by_id(m).unwrap().video.duration.to_secs_f64() * 30.0;
        let start = start.min(max as i64 - 1);
        let end = (start + len).min(max as i64);
        cut(p, m, start, end, sound.then_some(A1))
    };
    match *op {
        Op::Overwrite {
            track,
            at,
            media,
            start,
            len,
            sound,
        } => overwrite(p, video(track), f(at), &mk(media, start, len, sound)),
        Op::Insert {
            track,
            at,
            media,
            start,
            len,
            sound,
        } => insert(p, video(track), f(at), &mk(media, start, len, sound)),
        Op::Razor { at, track } => razor(p, f(at), &[[V1, V2, A1][track as usize % 3]]),
        Op::Lift { clip, linked } => lift(p, &[pick(p, clip)], linked),
        Op::RippleDelete { clip, linked } => ripple_delete(p, &[pick(p, clip)], linked),
        Op::Trim {
            clip,
            head,
            d,
            ripple,
            linked,
        } => trim(
            p,
            pick(p, clip),
            if head { Edge::Head } else { Edge::Tail },
            f(d),
            ripple,
            linked,
        ),
        Op::Roll { clip, d } => roll(p, pick(p, clip), f(d), true),
        Op::Slip { clip, d } => slip(p, pick(p, clip), f(d), true),
        Op::Slide { clip, d } => slide(p, pick(p, clip), f(d), true),
        Op::Move { clip, d, track } => {
            let c = pick(p, clip);
            let to = track.map(video).filter(|_| {
                p.track_of(c)
                    .is_some_and(|(_, t)| t.kind == TrackKind::Video)
            });
            move_clips(p, &[c], f(d), to, true)
        }
    }
}

/// Every frame's picture, 0 to `n`.
fn pictures(p: &Project, n: i64) -> Vec<Option<(u64, i64)>> {
    (0..n).map(|i| shows(p, i)).collect()
}

fn setup(ops: &[Op]) -> Project {
    let mut p = project();
    for o in ops {
        if let Ok(planned) = plan(&p, o)
            && !planned.edits.is_empty()
        {
            p.apply(&planned.edits).unwrap();
        }
    }
    p
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Every operation that plans applies (validation holds after each
    /// edit) and its inverse gives back exactly the project it changed.
    #[test]
    fn every_operation_applies_and_undoes_exactly(
        ops in proptest::collection::vec(op(), 0..12),
        last in op(),
    ) {
        let mut p = setup(&ops);
        let before = p.clone();
        if let Ok(planned) = plan(&p, &last)
            && !planned.edits.is_empty()
        {
            let applied = p.apply(&planned.edits).unwrap();
            prop_assert!(p.validate().is_ok());
            p.apply_with(&applied.inverse, Ids::Restore).unwrap();
            prop_assert!(p.same_content(&before));
        }
    }

    /// Razor never changes the picture.
    #[test]
    fn razor_never_changes_the_picture(
        ops in proptest::collection::vec(op(), 0..12),
        at in 0..1500i64,
        track in 0..3u8,
    ) {
        let mut p = setup(&ops);
        let before = pictures(&p, 1500);
        let planned = razor(&p, f(at), &[[V1, V2, A1][track as usize % 3]]).unwrap();
        apply(&mut p, &planned);
        prop_assert_eq!(pictures(&p, 1500), before);
    }

    /// Roll, slip and slide never change where the sequence ends, nor the
    /// span of a clip they don't touch.
    #[test]
    fn roll_slip_and_slide_keep_the_length(
        ops in proptest::collection::vec(op(), 0..12),
        clip in any::<u16>(),
        d in -200..200i64,
        which in 0..3u8,
    ) {
        let mut p = setup(&ops);
        let end = seq(&p).end();
        let c = pick(&p, clip);
        let planned = match which {
            0 => roll(&p, c, f(d), true),
            1 => slip(&p, c, f(d), true),
            _ => slide(&p, c, f(d), true),
        };
        if let Ok(planned) = planned {
            let before = p.clone();
            apply(&mut p, &planned);
            if which == 2 {
                // A slide touches the clip, its partner and the clips each
                // touches; every other clip keeps its span and source.
                // (Sliding the last clip left into empty time may shorten
                // the sequence.)
                let moved: Vec<ClipId> = all_clips(&before)
                    .into_iter()
                    .filter(|id| before.clip(*id) != p.clip(*id))
                    .collect();
                let mine = before.clip(c).unwrap();
                let near = |x: &Clip, y: &Clip| x.id == y.id || x.end() == y.at || y.end() == x.at;
                let partner = mine.link.and_then(|l| before.clip(l)).cloned();
                for id in moved {
                    let x = before.clip(id).unwrap();
                    prop_assert!(
                        near(x, mine) || partner.as_ref().is_some_and(|q| near(x, q)),
                        "clip {} changed", id
                    );
                }
            } else {
                prop_assert_eq!(seq(&p).end(), end);
            }
            if which == 1 {
                // A slip moves no span at all.
                for id in all_clips(&before) {
                    let (x, y) = (before.clip(id).unwrap(), p.clip(id).unwrap());
                    prop_assert_eq!((x.at, x.end()), (y.at, y.end()));
                }
            }
        }
    }

    /// An insert then a ripple delete of what it laid gives back every
    /// frame's picture.
    #[test]
    fn insert_then_ripple_delete_gives_the_picture_back(
        ops in proptest::collection::vec(op(), 0..12),
        at in 0..1200i64,
        start in 0..300i64,
        len in 1..200i64,
    ) {
        let mut p = setup(&ops);
        let before = pictures(&p, 1500);
        let c = cut(&p, MediaId(8), start, start + len, None);
        let planned = insert(&p, V2, f(at), &c).unwrap();
        let applied = p.apply(&planned.edits).unwrap();
        let laid = applied
            .edits
            .iter()
            .rev()
            .find_map(|e| match e {
                Edit::AddClip { track, clip } if *track == V2 && clip.at == f(at) => Some(clip.id),
                _ => None,
            })
            .unwrap();
        let planned = ripple_delete(&p, &[laid], true).unwrap();
        apply(&mut p, &planned);
        prop_assert_eq!(pictures(&p, 1500), before);
    }
}

#[allow(dead_code)]
fn _uses(_: Media) {}

/// A cut of a file at another rate than the sequence's, its length made
/// whole frames of the sequence: a 29.97 fps file's six frames at 30 fps
/// are six frames, so an insert at frame 4 ends at frame 10 and moves
/// the rest of V1 by six frames, every edge on the grid; a 24 fps file's
/// ten frames (12.5 of the sequence's) round to 13, which pass its end,
/// so 12; less than a frame before the end is none. Control: the raw
/// range's insert leaves edges off the grid.
#[test]
fn a_cut_at_another_rate_is_made_whole_frames_of_the_sequence() {
    let (ntsc, rate) = (FrameRate::FPS_29_97, FrameRate::FPS_30);
    let frame = |r: FrameRate, n: i64| r.frame_to_time(n).unwrap();
    let raw = Range {
        start: Time::ZERO,
        end: frame(ntsc, 6),
    };
    let grid = on_sequence_grid(raw, frame(ntsc, 18), rate).unwrap();
    assert_eq!(
        grid,
        Range {
            start: Time::ZERO,
            end: f(6)
        }
    );

    let mut p = project();
    let mut m = media("/m/ntsc.mp4", 1);
    m.video.rate = ntsc;
    m.video.duration = frame(ntsc, 18);
    p.apply(&[Edit::AddMedia { media: m }]).unwrap();
    let ntsc_id = p.media().last().unwrap().id;
    let v1 = p.the_sequence().tracks[0].id;
    let on_grid = |p: &Project| -> Result<(), String> {
        for c in p.clips() {
            for t in [c.at, add(c.at, c.duration()).unwrap()] {
                let n = rate.time_to_frame(t, Rounding::Nearest).unwrap();
                if rate.frame_to_time(n).unwrap() != t {
                    return Err(format!("clip {} has an edge at {t:?}, off the grid", c.id));
                }
            }
        }
        Ok(())
    };
    let laid = |range: Range| {
        let cut = Cut {
            clip: Clip {
                id: ClipId::NEW,
                media: ntsc_id,
                source: range,
                at: Time::ZERO,
                markers: Vec::new(),
                view: view().anim(Time::ZERO),
                link: None,
                audio: ClipAudio::ON,
            },
            audio: None,
        };
        let mut q = p.clone();
        apply(&mut q, &insert(&p, v1, f(4), &cut).unwrap());
        q
    };
    let q = laid(grid);
    on_grid(&q).unwrap();
    let new = q.clips().find(|c| c.media == ntsc_id).unwrap();
    assert_eq!(
        (new.at, add(new.at, new.duration()).unwrap()),
        (f(4), f(10))
    );
    spherecut_testkit::control::must_fail("the raw range's insert", on_grid(&laid(raw)));

    // Rounding up would pass the file's end: one frame fewer.
    let end = frame(FrameRate::FPS_24, 10);
    let whole = Range {
        start: Time::ZERO,
        end,
    };
    assert_eq!(rate.time_to_frame(end, Rounding::Nearest).unwrap(), 13);
    assert_eq!(on_sequence_grid(whole, end, rate).unwrap().end, f(12));
    // A 24 fps frame before the end holds one of the sequence's; less
    // than one doesn't.
    let last = Range {
        start: frame(FrameRate::FPS_24, 9),
        end,
    };
    assert!(on_sequence_grid(last, end, rate).is_some());
    let sliver = Range {
        start: end
            .checked_sub(f(1))
            .unwrap()
            .checked_add(Time::seconds(Rational::new(1, 1000).unwrap()))
            .unwrap(),
        end,
    };
    assert_eq!(on_sequence_grid(sliver, end, rate), None);
}
