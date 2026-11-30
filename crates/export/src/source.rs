//! Why a renderer won't render a project's media, in words that the
//! window, `spherecut render` and `frame`, and the agents' tools share
//! (M3 plan section 12): each calls [`refusal`], and none writes the
//! words again. A camera's pair renders stitched from M3.11, so what is
//! left to refuse is a pair the project doesn't hold as a pair: an
//! equirect source on a file of two or more lenses, which renders lens 0
//! alone "until then" (amendment 9) and which a schema 1 project, a file
//! with no calibration and Treat as equirect all make (amendment 12's
//! Handed on); a dual-fisheye source of a camera whose files the table of
//! cameras doesn't stitch (amendment 9's `stitchable: false` rows,
//! amendment 11), in the table's words; and a GoPro EAC pair, which
//! nothing stitches before M3.18.

use std::path::Path;

use spherecut_core::project::Media;
use spherecut_media::probe::ProbeReport;

/// Why a project's media isn't rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// An equirect source on a file of `lenses` lenses, two or more: a
    /// camera's pair held as one picture (a schema 1 project, a file with
    /// no calibration, Treat as equirect).
    EquirectOfPair { lenses: usize },
    /// A dual-fisheye source whose camera the table of cameras won't
    /// stitch, in the table's words (`Known::refusal`, as the probe
    /// report's `camera_file.table_refusal` holds them).
    CameraRefused { why: String },
    /// A GoPro EAC pair, which nothing stitches before M3.18.
    EacPair,
}

/// The refusal of `media`, whose file `report` probed, or `None` when its
/// source renders.
#[expect(unused_variables, reason = "M3.11 unit (a) writes the body")]
pub fn refusal(media: &Media, report: &ProbeReport) -> Option<Refusal> {
    todo!("M3.11 unit (a)")
}

#[expect(unused_variables, reason = "M3.11 unit (a) writes the body")]
impl Refusal {
    /// The refusal in words, naming the file at `path`.
    pub fn message(&self, path: &Path) -> String {
        todo!("M3.11 unit (a)")
    }

    /// The surface's code: `not_equirect` for an equirect source of a
    /// pair and for a camera the table refuses, and `not_yet` for an EAC
    /// pair, codes every surface already gives.
    pub fn code(&self) -> &'static str {
        todo!("M3.11 unit (a)")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "M3.11 unit (a)"]
    fn an_equirect_source_of_a_cameras_pair_is_refused_by_name() {
        todo!()
    }

    #[test]
    #[ignore = "M3.11 unit (a)"]
    fn a_refused_cameras_media_is_refused_in_the_tables_words() {
        todo!()
    }

    #[test]
    #[ignore = "M3.11 unit (a)"]
    fn an_eac_pair_is_refused_until_m3_18() {
        todo!()
    }
}
