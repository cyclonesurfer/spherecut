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
/// They are the viewer's: M3.11 unit (a) makes the window's
/// `Notice::lens_short` call this, so that the export's
/// [`codes::LENS_SHORT`] warning and the viewer's banner are one set of
/// words. `lens` is [`lens_label`]'s.
#[expect(unused_variables, reason = "M3.11 unit (a) writes the body")]
pub fn lens_short_words(lens: &str, frames: u64) -> String {
    todo!("M3.11 unit (a)")
}

/// A camera's pair's lens as the window names it: its calibration
/// block's letter with its track, "Lens A, track 1" for `block`
/// `Some(0)` on track 1 and "Lens B, track 0" for `Some(1)` on track 0,
/// or "Track 1", its track alone, with no block. `track` is the video
/// stream the lens's frames come from, and the block is the one the
/// source's rig gives that track (M3 plan amendment 12). M3.11 unit (a)
/// makes the window's `lens_name` call this, so that the export's
/// warning and the viewer's banner name a lens alike.
#[expect(unused_variables, reason = "M3.11 unit (a) writes the body")]
pub fn lens_label(block: Option<usize>, track: usize) -> String {
    todo!("M3.11 unit (a)")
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
    ];
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "M3.11 unit (a)"]
    fn the_lens_short_words_are_the_viewers() {
        todo!()
    }
}
