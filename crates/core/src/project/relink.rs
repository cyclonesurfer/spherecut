//! Relinking (m5-plan 7, D129; M5.8): a media pointed at its file where
//! it now is, as one [`Edit::SetMediaPath`].
//!
//! The file there must hold the same video: the stream a clip's timing
//! follows at the same index, the same picture size and frame rate, and
//! a duration within one frame of the media's, so that every clip's
//! trims and keys still fall where they did. Its contents may differ
//! from those the media was added with, as another copy or encode of the
//! same video does: the relink stands, with a warning in words. The
//! caller probes the file and gives what it found; nothing here reads a
//! file.

use std::path::PathBuf;

use super::edit::Edit;
use super::validate::{Code, Problem};
use super::{Fingerprint, Media, MediaVideo};
use crate::time::Time;

/// A relink made: the edit, and a warning in words where the file's
/// contents differ from those the media was added with.
#[derive(Debug, Clone, PartialEq)]
pub struct Relink {
    pub edit: Edit,
    pub warning: Option<String>,
}

/// `media` pointed at `path`, whose file was probed as `video` with
/// `fingerprint`: refused in words where that file doesn't hold the
/// media's video ([`Code::Invalid`]). `path` is taken as given; `apply`
/// refuses one that isn't absolute and lexical, as it refuses any media
/// path.
pub fn relink(
    media: &Media,
    path: PathBuf,
    video: &MediaVideo,
    fingerprint: &Fingerprint,
) -> Result<Relink, Problem> {
    let differences = differences(&media.video, video);
    if !differences.is_empty() {
        return Err(Problem::new(
            Code::Invalid,
            format!(
                "{} isn't media {}'s video: {}",
                path.display(),
                media.id,
                differences.join(", ")
            ),
        ));
    }
    let warning = (*fingerprint != media.fingerprint).then(|| {
        format!(
            "{}'s contents aren't those media {} was added with (its size or its first MiB \
             differ): another copy or encode of the same video; the relink stands",
            path.display(),
            media.id
        )
    });
    Ok(Relink {
        edit: Edit::SetMediaPath {
            media: media.id,
            path,
            fingerprint: fingerprint.clone(),
        },
        warning,
    })
}

/// How the probed `found` differs from the media's `want`, each in words;
/// none where it may stand for it.
pub fn differences(want: &MediaVideo, found: &MediaVideo) -> Vec<String> {
    let mut out = Vec::new();
    if found.stream != want.stream {
        out.push(format!(
            "its video is stream {}, not stream {}",
            found.stream, want.stream
        ));
    }
    if (found.width, found.height) != (want.width, want.height) {
        out.push(format!(
            "its picture is {}×{}, not {}×{}",
            found.width, found.height, want.width, want.height
        ));
    }
    if found.rate != want.rate {
        out.push(format!(
            "its frame rate is {} fps, not {} fps",
            found.rate, want.rate
        ));
    }
    if !within_a_frame(want, found.duration) {
        out.push(format!(
            "it is {:.3} s long, not {:.3} s, more than a frame apart",
            found.duration.to_secs_f64(),
            want.duration.to_secs_f64()
        ));
    }
    out
}

/// Whether `duration` is within one frame, at the media's rate, of the
/// media's.
fn within_a_frame(want: &MediaVideo, duration: Time) -> bool {
    let apart = if duration > want.duration {
        duration.checked_sub(want.duration)
    } else {
        want.duration.checked_sub(duration)
    };
    apart.is_ok_and(|d| d <= want.rate.frame_duration())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FrameRate;
    use crate::project::testutil::media;
    use spherecut_testkit::control::must_fail;

    #[test]
    fn a_file_of_the_same_video_relinks_and_another_is_refused() {
        let m = media("/clips/a.mp4", 10);
        let moved = PathBuf::from("/moved/a.mp4");
        let r = relink(&m, moved.clone(), &m.video, &m.fingerprint).unwrap();
        assert_eq!(
            r.edit,
            Edit::SetMediaPath {
                media: m.id,
                path: moved.clone(),
                fingerprint: m.fingerprint.clone(),
            }
        );
        assert_eq!(r.warning, None);
        // Within a frame of its duration, either way.
        let frame = m.video.rate.frame_duration();
        for d in [
            m.video.duration.checked_add(frame).unwrap(),
            m.video.duration.checked_sub(frame).unwrap(),
        ] {
            let v = MediaVideo {
                duration: d,
                ..m.video
            };
            assert!(relink(&m, moved.clone(), &v, &m.fingerprint).is_ok());
        }
        // Another copy: the relink stands, with a warning.
        let other = Fingerprint {
            bytes: m.fingerprint.bytes + 1,
            head: "ffffffffffffffff".into(),
        };
        let r = relink(&m, moved.clone(), &m.video, &other).unwrap();
        let w = r.warning.unwrap();
        assert!(w.contains("aren't those media"), "{w}");
        assert!(w.contains("the relink stands"), "{w}");
        // Each difference refused, in its own words.
        let two_frames = frame.checked_add(frame).unwrap();
        let cases = [
            (
                MediaVideo {
                    stream: 1,
                    ..m.video
                },
                "stream 1, not stream 0",
            ),
            (
                MediaVideo {
                    width: 1920,
                    height: 960,
                    ..m.video
                },
                "1920×960, not",
            ),
            (
                MediaVideo {
                    rate: FrameRate::FPS_25,
                    ..m.video
                },
                "25 fps, not 30 fps",
            ),
            (
                MediaVideo {
                    duration: m.video.duration.checked_add(two_frames).unwrap(),
                    ..m.video
                },
                "more than a frame apart",
            ),
        ];
        for (v, words) in cases {
            let e = relink(&m, moved.clone(), &v, &m.fingerprint).unwrap_err();
            assert_eq!(e.code, Code::Invalid);
            assert!(e.message.contains(words), "{}", e.message);
            assert!(e.message.contains("isn't media"), "{}", e.message);
        }
        // Control: the frame of slack is a frame, no more: a file a frame
        // and a millisecond longer than the media's is refused.
        let past = MediaVideo {
            duration: m
                .video
                .duration
                .checked_add(frame)
                .and_then(|d| d.checked_add(Time::seconds(crate::Rational::new(1, 1000).unwrap())))
                .unwrap(),
            ..m.video
        };
        must_fail(
            "a frame and a millisecond past, taken",
            relink(&m, moved, &past, &m.fingerprint),
        );
    }
}
