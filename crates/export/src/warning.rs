//! What an export did that the project didn't say: each with a stable
//! code, which `spherecut render --json` gives as a warning's `code`
//! (D51), and a message for people. A hardware path the export didn't
//! take is in the report's own fields instead (`Report::fallback`,
//! `Report::decode`), as frame's decode is (D3).

use std::fmt;

/// One thing the export did that wasn't asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    /// One of [`codes`].
    pub code: &'static str,
    pub message: String,
}

impl Warning {
    pub fn new(code: &'static str, message: impl Into<String>) -> Warning {
        Warning {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// The words for a camera's pair one of whose lenses, `lens`, has
/// `frames` fewer frames than the other, both counts being known, so that
/// the pair ends at the shorter lens's last frame: "{lens} has {frames}
/// fewer frame{s} than the other lens", with no "s" for one frame (M3
/// plan amendment 12, over section 9's "lens B has N fewer frames").
/// They are the viewer's: the window's `Notice::lens_short` calls this,
/// so that the export's [`codes::LENS_SHORT`] warning and the viewer's
/// banner are one set of words. `lens` is [`lens_label`]'s.
pub fn lens_short_words(lens: &str, frames: u64) -> String {
    let s = if frames == 1 { "" } else { "s" };
    format!("{lens} has {frames} fewer frame{s} than the other lens")
}

/// A camera's pair's lens as the window names it: its calibration
/// block's letter with its track, "Lens A, track 1" for `block`
/// `Some(0)` on track 1 and "Lens B, track 0" for `Some(1)` on track 0,
/// or "Track 1", its track alone, with no block. `track` is the lens's
/// place in the source's tracks (`DualFisheye::tracks`), which for a
/// locked pair is the window's player stream, not the file's stream
/// index (they differ under a source whose tracks are [1, 0]), and the
/// block is the one the source's rig gives that place (M3 plan amendment
/// 12). The window's
/// `lens_name` calls this, so that the export's warning and the viewer's
/// banner name a lens alike.
pub fn lens_label(block: Option<usize>, track: usize) -> String {
    match block {
        Some(b) => {
            let letter = if b == 0 { 'A' } else { 'B' };
            format!("Lens {letter}, track {track}")
        }
        None => format!("Track {track}"),
    }
}

/// The warnings' codes. Within a schema version a code keeps its name
/// and meaning; `docs/cli-json.md` lists them all.
pub mod codes {
    /// A stereo source: its left eye is exported (frame's code too).
    pub const STEREO_LEFT_EYE: &str = "stereo_left_eye";
    /// A stereo layout the export doesn't know: the whole picture is
    /// exported, as mono (frame's code too).
    pub const STEREO_UNKNOWN: &str = "stereo_unknown";
    /// The source covers part of the sphere: the rest is black (frame's
    /// code too).
    pub const CROP_APPLIED: &str = "crop_applied";
    /// The source's Spherical Video V2 pose is not applied (frame's code
    /// too).
    pub const POSE_NOT_APPLIED: &str = "pose_not_applied";
    /// H.264 wider than 4096 pixels, which needs level 6.
    pub const H264_LEVEL_6: &str = "h264_level_6";
    /// The clip has no audio to export.
    pub const NO_AUDIO: &str = "no_audio";
    /// Copy was asked, and the audio is encoded again as AAC: its codec
    /// or timing can't be copied, or ambiX goes into a flat export.
    pub const AUDIO_ENCODED: &str = "audio_encoded";
    /// A 360 export turned from the source: the ambiX sound field isn't
    /// turned with it.
    pub const AMBIX_NOT_TURNED: &str = "ambix_not_turned";
    /// The clip's audio ends before the export does.
    pub const AUDIO_ENDS_EARLY: &str = "audio_ends_early";
    /// The output's folder couldn't say how much room it has.
    pub const FREE_SPACE_UNKNOWN: &str = "free_space_unknown";
    /// A camera's pair one of whose lenses has fewer frames than the
    /// other, both counts being known: the export ends at the shorter
    /// lens's last frame (M3 plan amendment 6), and the message is the
    /// viewer's words for it ([`lens_short_words`](super::lens_short_words)).
    pub const LENS_SHORT: &str = "lens_short";
    /// The clip's media asks for stabilisation (its `stabilize` mode isn't
    /// Off) and the export can't apply it, so it is exported as at Off:
    /// the file has no IMU, its camera's IMU was never measured, the IMU
    /// couldn't be read, or the frames fall outside the IMU's span (Sync
    /// it). The message says which (M4.8, design 4.6; frame's and agents'
    /// code too).
    pub const NOT_STABILIZED: &str = "not_stabilized";
    /// Copy was asked for a sequence that isn't one clip at its start:
    /// its clips' audio is mixed and encoded as AAC, since a copy can't
    /// join clips (m5-plan 4, D122).
    pub const AUDIO_MIXED: &str = "audio_mixed";
    /// A 360 export of a sequence some of whose heard clips have
    /// first-order ambiX and some don't: the mix is stereo, and the
    /// message names a clip without it (m5-plan 4, D122).
    pub const STEREO_MIX: &str = "stereo_mix";

    pub const ALL: &[&str] = &[
        STEREO_LEFT_EYE,
        STEREO_UNKNOWN,
        CROP_APPLIED,
        POSE_NOT_APPLIED,
        H264_LEVEL_6,
        NO_AUDIO,
        AUDIO_ENCODED,
        AMBIX_NOT_TURNED,
        AUDIO_ENDS_EARLY,
        FREE_SPACE_UNKNOWN,
        LENS_SHORT,
        NOT_STABILIZED,
        AUDIO_MIXED,
        STEREO_MIX,
    ];
}

#[cfg(test)]
mod tests {
    use spherecut_testkit::control::must_fail;

    use super::{lens_label, lens_short_words};

    /// The words for a short lens are the window's notice's, for one
    /// frame and for more, of a lens with a block and of one without: one
    /// set of words, whichever surface says them (M3 plan amendment 12).
    ///
    /// Control: section 9's words, "lens B has N fewer frames", which the
    /// viewer no longer says, given to the same check, must fail.
    #[test]
    fn the_lens_short_words_are_the_viewers() {
        let viewers = |words: &dyn Fn(Option<usize>, usize, u64) -> String| {
            words(Some(0), 1, 1) == "Lens A, track 1 has 1 fewer frame than the other lens"
                && words(Some(1), 0, 2) == "Lens B, track 0 has 2 fewer frames than the other lens"
                && words(None, 0, 2) == "Track 0 has 2 fewer frames than the other lens"
                && words(None, 1, 1) == "Track 1 has 1 fewer frame than the other lens"
        };
        assert!(viewers(&|block, track, frames| lens_short_words(
            &lens_label(block, track),
            frames
        )));
        assert_eq!(lens_label(Some(1), 1), "Lens B, track 1");
        must_fail(
            "section 9's words",
            viewers(&|block, _, frames| {
                let lens = ["A", "B"][block.unwrap_or(0)];
                format!("lens {lens} has {frames} fewer frames")
            }),
        );
    }
}
