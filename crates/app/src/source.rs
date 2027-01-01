//! The open flow's camera half (M3 plan 13.2, 13.5, 11.4, 11.5 and
//! 18.2): what the making job finds of a file, a camera's two lenses or
//! not, and the `set_source` edits the window makes of a camera's media
//! ("Stitch it", "Treat as equirect", Swap lenses and the table's
//! geometry), each one undo step through [`crate::doc::Doc::record`].
//!
//! The window reads a camera's file through media's probe report and
//! `media::project`, and its stitch profiles through `camera::profile`:
//! list, save and mark on the profile jobs, and a new project's camera's
//! default on the making job ([`crate::profile`]).

use std::path::Path;

use spherecut_core::project::{DualFisheye, Edit, Media, MediaId, Source};
use spherecut_media::backend::VideoStreamInfo;
use spherecut_media::probe::ProbeReport;
use spherecut_media::project::{
    Superseded, camera_source, project_media, superseded_by_table, table_geometry,
};
use spherecut_sphere::rig::{Binding, Geometry, Status};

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
/// first stream opened as `info`, and then, with a `report`, the camera
/// half, [`camera_of`]; with none, the media is `project_media`'s alone
/// and the file [`CameraSource::NotACamera`]. The media's source is the
/// camera's dual fisheye when that is [`CameraSource::Stitched`], as an
/// agent's `project create` makes it, and `project_media`'s equirect for
/// every other answer: [`CameraSource::NotACamera`],
/// [`CameraSource::NoCalibration`] and [`CameraSource::Refused`], as
/// amendment 9 keeps a camera file whose source `validate` refuses, and
/// [`CameraSource::Unstitchable`] too, a camera the built-in table
/// doesn't stitch (5.3), whose dual fisheye the window never makes,
/// where agents' `project create` does (amendment 11). The window makes
/// no project of a camera's file but a stitched one (D54), so the
/// equirect media answered for a camera's file goes into none. It
/// reads the file, its size, its first MiB and its trailer, so it runs on
/// a [`Job`](crate::jobs::Job), never on the UI thread, where the
/// trailer's read panics through `may_block` in a debug build. An error,
/// in words, when `project_media` makes no media, or when `info` isn't
/// the stream of a stitched camera's first lens track, the caller's
/// mistake, which would make a media `validate` refuses.
pub fn make(
    path: &Path,
    info: &VideoStreamInfo,
    report: Option<&ProbeReport>,
) -> Result<Made, String> {
    let mut media = project_media(spherecut_media::Source::path(path), path, info)?;
    let camera = report.map_or(CameraSource::NotACamera, |r| camera_of(path, r));
    if let CameraSource::Stitched(d) = &camera {
        if d.tracks[0] != media.video.stream {
            return Err(format!(
                "stream {} was opened, where the camera's first lens is stream {}",
                media.video.stream, d.tracks[0]
            ));
        }
        media.source = Source::DualFisheye(d.clone());
    }
    Ok(Made { media, camera })
}

/// The camera half of [`make`] alone, for "Stitch it"'s job on a camera's
/// media made before M3 as equirect (13.5): `media::project::camera_source`
/// of the file at `path`, which `report` probed, as a [`CameraSource`], or
/// [`CameraSource::Unstitchable`] when the report's `table_refusal` holds
/// the table's words. [`CameraSource::NotACamera`] when the report names
/// no camera's lenses, and the table's refusal, read nothing: only the
/// other answers read the file. A refusal's words are `camera_source`'s
/// with the file's name and its colon, which begin them, taken off, as
/// the agents' wrapper takes them off, so that they say what is wrong and
/// name no path. It reads the file's trailer, through `trailer_source`'s
/// `may_block`, so it runs on a job, never on the UI thread: nothing in
/// `ui()` or `logic()` calls it.
pub fn camera_of(path: &Path, report: &ProbeReport) -> CameraSource {
    if report.camera_file.lenses.is_none() {
        return CameraSource::NotACamera;
    }
    if let Some(words) = &report.camera_file.table_refusal {
        return CameraSource::Unstitchable(words.clone());
    }
    match camera_source(spherecut_media::Source::path(path), report) {
        Ok(Some(d)) => CameraSource::Stitched(Box::new(d)),
        Ok(None) => CameraSource::NoCalibration,
        Err(why) => {
            let named = format!("{}: ", path.display());
            CameraSource::Refused(why.strip_prefix(&named).map_or(why.clone(), str::to_owned))
        }
    }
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
pub const GEOMETRY_OTHER: &str = "Lens geometry replaced by the table's";

/// "Stitch it" (M3 plan 13.5): one `set_source` making media `media`'s
/// source the camera's dual fisheye `source`.
pub fn stitch_it(media: MediaId, source: DualFisheye) -> Vec<Edit> {
    set_source(media, Source::DualFisheye(Box::new(source)))
}

/// "Treat as equirect": one `set_source` making media `media`'s source
/// `Source::Equirect {}` (18.2).
pub fn treat_as_equirect(media: MediaId) -> Vec<Edit> {
    set_source(media, Source::Equirect {})
}

/// The one `set_source` each builder here is, so that each is one undo
/// step.
fn set_source(media: MediaId, source: Source) -> Vec<Edit> {
    vec![Edit::SetSource { media, source }]
}

/// The edit that takes the built-in table's geometry for `source`'s
/// camera (11.4): `None` unless `media::project::superseded_by_table`
/// finds the stored geometry superseded; else the step's label,
/// [`GEOMETRY_MEASURED`] for a settled entry and [`GEOMETRY_OTHER`] for a
/// provisional one (`table_geometry_label`), and one `set_source` of
/// media `media`'s `source` with `media::project::table_geometry`'s
/// geometry in place of its own and every other field kept, the gains by
/// the lenses' pictures (`DualFisheye::with_geometry`).
pub fn table_geometry_edit(
    media: MediaId,
    source: &DualFisheye,
) -> Option<(&'static str, Vec<Edit>)> {
    let superseded = superseded_by_table(source)?;
    let taken = source.with_geometry(table_geometry(source));
    Some((
        table_geometry_label(&superseded),
        set_source(media, Source::DualFisheye(Box::new(taken))),
    ))
}

/// The label of [`table_geometry_edit`]'s step for the table's entry `s`
/// says: [`GEOMETRY_MEASURED`] for a settled entry and [`GEOMETRY_OTHER`]
/// for any other, a provisional one being a different guess (M3 plan
/// 11.4's label; amendment 9).
pub(crate) fn table_geometry_label(s: &Superseded) -> &'static str {
    match s.status {
        Status::Settled => GEOMETRY_MEASURED,
        Status::Provisional | Status::Fitted | Status::User => GEOMETRY_OTHER,
    }
}

/// What [`user_geometry`]'s evidence puts between the change it names
/// and the evidence it is over, which closes with `)`: the form it knows
/// its own evidence by.
const OVER: &str = " in the Stitch pane, over the geometry stored before (";

/// One `set_source` of media `media`'s `source` with `geometry` in place
/// of its own, its status `Status::User` and its evidence naming `what`
/// over the old evidence, as frame's `--geometry` words its own
/// (`GeometryEdits::apply` in the CLI): the Stitch pane's Geometry line's
/// edit (M3 plan 13.3). The evidence is `"{what} in the Stitch pane, over
/// the geometry stored before ({base})"`, where `base` is the stored
/// evidence, or, when that is one this wrote (a user's geometry whose
/// evidence has that form), the base it was over: a second edit names
/// its own `what` over the same base and never wraps the first, so that
/// an evidence never grows past one edit's. The gains stay with the
/// lenses' pictures (`DualFisheye::with_geometry`).
pub fn user_geometry(
    media: MediaId,
    source: &DualFisheye,
    geometry: Geometry,
    what: &str,
) -> Vec<Edit> {
    let stored = &source.geometry;
    let base = match stored.status {
        Status::User => stored
            .evidence
            .split_once(OVER)
            .and_then(|(_, rest)| rest.strip_suffix(')'))
            .unwrap_or(&stored.evidence),
        Status::Provisional | Status::Settled | Status::Fitted => &stored.evidence,
    };
    let edited = source.with_geometry(Geometry {
        status: Status::User,
        evidence: format!("{what}{OVER}{base})"),
        ..geometry
    });
    set_source(media, Source::DualFisheye(Box::new(edited)))
}

/// Swap lenses (13.3): [`user_geometry`] with the binding flipped, its
/// evidence naming [`SWAP_LENSES`], and the gains, stored by block, with
/// it, so that each lens's picture keeps its own.
pub fn swap_lenses(media: MediaId, source: &DualFisheye) -> Vec<Edit> {
    let binding = match source.geometry.binding {
        Binding::Direct => Binding::Reversed,
        Binding::Reversed => Binding::Direct,
    };
    let geometry = Geometry {
        binding,
        ..source.geometry.clone()
    };
    user_geometry(media, source, geometry, SWAP_LENSES)
}

#[cfg(test)]
mod tests {
    use spherecut_media::project::Superseded;
    use spherecut_sphere::rig::Status;
    use spherecut_testkit::control::must_fail;

    use super::{GEOMETRY_MEASURED, GEOMETRY_OTHER, table_geometry_label};

    /// The table's geometry edit says "measured" only of a settled entry
    /// (11.4's label; amendment 9): a provisional one is a different
    /// guess, whose label holds neither "measured" nor "newer". A unit
    /// test, since no row of the built-in table is settled. Control: the
    /// provisional entry given to the settled one's check.
    #[test]
    fn the_label_says_measured_only_of_a_settled_entry() {
        let settled = Superseded {
            status: Status::Settled,
            evidence: "measured on takes of the test's own".into(),
        };
        let provisional = Superseded {
            status: Status::Provisional,
            evidence: "a guess of the test's own".into(),
        };
        let says_measured = |s: &Superseded| match table_geometry_label(s) {
            GEOMETRY_MEASURED => Ok(()),
            other => Err(format!("{:?} is labelled {other:?}", s.status)),
        };
        says_measured(&settled).unwrap();
        assert_eq!(table_geometry_label(&provisional), GEOMETRY_OTHER);
        let words = GEOMETRY_OTHER.to_lowercase();
        assert!(
            !words.contains("measured") && !words.contains("newer"),
            "{GEOMETRY_OTHER:?}"
        );

        // Control.
        must_fail(
            "a provisional entry is labelled measured",
            says_measured(&provisional),
        );
    }
}
