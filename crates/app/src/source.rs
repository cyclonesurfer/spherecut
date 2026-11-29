//! The open flow's camera half (M3 plan 13.2, 13.5, 11.4, 11.5 and
//! 18.2): what the making job finds of a file, a camera's two lenses or
//! not, and the `set_source` edits the window makes of a camera's media
//! ("Stitch it", "Treat as equirect", Swap lenses and the table's
//! geometry), each one undo step through [`crate::doc::Doc::record`].
//!
//! What the window knows of a camera's file comes through media's probe
//! report and `media::project`: the app has no camera crate of its own.

use std::path::Path;

use spherecut_core::project::{DualFisheye, Edit, Media, MediaId};
use spherecut_media::backend::VideoStreamInfo;
use spherecut_media::probe::ProbeReport;
use spherecut_sphere::rig::Geometry;

/// What the making job found of a file's camera (M3 plan 11.5 and 5.3).
#[derive(Debug, Clone, PartialEq)]
pub enum CameraSource {
    /// The probe's report names no camera's lenses.
    NotACamera,
    /// `media::project::camera_source`'s source, checked: the pair is
    /// stitched through it.
    Stitched(Box<DualFisheye>),
    /// A camera's lenses with no calibration a stitch reads
    /// (`camera_source`'s `None`): shown as its lenses.
    NoCalibration,
    /// `camera_source`'s error, in its words: a trailer that can't be
    /// read again, a calibration that can't be one, or a source
    /// `validate` refuses at the default tune, in `validate`'s words.
    /// Shown as its lenses.
    Refused(String),
    /// The built-in table doesn't stitch the camera's files (5.3), in the
    /// table's own words, as the report's `camera_file.table_refusal`
    /// gives them. Shown as its lenses.
    Unstitchable(String),
}

/// What the making job makes of a file: its media entry, and what it
/// found of the file's camera.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    pub media: Media,
    pub camera: CameraSource,
}

/// The making job's work (M3 plan 11.5; amendment 9's "who builds a
/// source"): `media::project::project_media` of the file at `path`, whose
/// first stream opened as `info`, and then, for a `report` whose camera
/// file names lenses, the camera half, [`camera_of`]. The media's source
/// is the camera's dual fisheye when that is [`CameraSource::Stitched`],
/// and equirect when it is [`CameraSource::NotACamera`],
/// [`CameraSource::NoCalibration`] or [`CameraSource::Refused`], as
/// amendment 9 keeps a camera file whose source `validate` refuses. What
/// it is for [`CameraSource::Unstitchable`], a camera the built-in table
/// doesn't stitch, isn't settled: amendment 9's Open list leaves the
/// table's `stitchable: false` rows to M3.10 and M3.11, and amendment 11
/// notes that agents' `project create` makes such a file a dual-fisheye
/// source with no warning. It reads the file, its first MiB and its
/// trailer, so it runs on a [`Job`](crate::jobs::Job), never on the UI
/// thread, where the trailer's read panics through `may_block` in a debug
/// build. An error, in words, when `project_media` makes no media.
#[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
pub fn make(
    path: &Path,
    info: &VideoStreamInfo,
    report: Option<&ProbeReport>,
) -> Result<Made, String> {
    todo!("M3.10 unit (a)")
}

/// The camera half of [`make`] alone, for "Stitch it"'s job on a camera's
/// media made before M3 as equirect (13.5): `media::project::camera_source`
/// of the file at `path`, which `report` probed, as a [`CameraSource`], or
/// [`CameraSource::Unstitchable`] when the report's `table_refusal` holds
/// the table's words. It reads the file's trailer, so it runs on a job,
/// never on the UI thread.
#[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
pub fn camera_of(path: &Path, report: &ProbeReport) -> CameraSource {
    todo!("M3.10 unit (a)")
}

/// The undo step that gives a camera's media made before M3 as equirect
/// its camera's source (13.5).
pub const STITCH_IT: &str = "Stitch it";
/// The undo step that makes a media's source equirect (18.2).
pub const TREAT_AS_EQUIRECT: &str = "Treat as equirect";
/// The undo step of the Stitch pane's Swap lenses (13.3).
pub const SWAP_LENSES: &str = "Swap lenses";
/// The undo step that takes the built-in table's geometry when the
/// table's entry is settled (11.4's label).
pub const GEOMETRY_MEASURED: &str = "Lens geometry measured";
/// The undo step that takes the built-in table's geometry when the
/// table's entry is itself provisional: a different guess, which it may
/// call neither measured nor newer (amendment 9's "superseded").
pub const GEOMETRY_OTHER: &str = "Lens geometry replaced";

/// "Stitch it" (M3 plan 13.5): one `set_source` making media `media`'s
/// source the camera's dual fisheye `source`.
#[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
pub fn stitch_it(media: MediaId, source: DualFisheye) -> Vec<Edit> {
    todo!("M3.10 unit (a)")
}

/// "Treat as equirect": one `set_source` making media `media`'s source
/// `Source::Equirect {}` (18.2).
#[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
pub fn treat_as_equirect(media: MediaId) -> Vec<Edit> {
    todo!("M3.10 unit (a)")
}

/// The edit that takes the built-in table's geometry for `source`'s
/// camera (11.4): `None` unless `media::project::superseded_by_table`
/// finds the stored geometry superseded; else the step's label,
/// [`GEOMETRY_MEASURED`] for a settled entry and [`GEOMETRY_OTHER`] for a
/// provisional one, and one `set_source` of media `media`'s `source` with
/// `media::project::table_geometry`'s geometry in place of its own.
#[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
pub fn table_geometry_edit(
    media: MediaId,
    source: &DualFisheye,
) -> Option<(&'static str, Vec<Edit>)> {
    todo!("M3.10 unit (a)")
}

/// One `set_source` of media `media`'s `source` with `geometry` in place
/// of its own, its status `Status::User` and its evidence naming `what`
/// over the old evidence, as frame's `--geometry` words its own
/// (`GeometryEdits::apply` in the CLI): the Stitch pane's Geometry line's
/// edit (M3 plan 13.3).
#[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
pub fn user_geometry(
    media: MediaId,
    source: &DualFisheye,
    geometry: Geometry,
    what: &str,
) -> Vec<Edit> {
    todo!("M3.10 unit (a)")
}

/// Swap lenses (13.3): [`user_geometry`] with the binding flipped.
#[expect(unused_variables, reason = "M3.10 unit (a) writes the body")]
pub fn swap_lenses(media: MediaId, source: &DualFisheye) -> Vec<Edit> {
    todo!("M3.10 unit (a)")
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "M3.10 unit (a)"]
    fn the_label_says_measured_only_of_a_settled_entry() {
        todo!()
    }
}
