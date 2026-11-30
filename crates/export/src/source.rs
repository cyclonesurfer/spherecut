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

use spherecut_core::project::{Media, Source};
use spherecut_media::probe::{ProbeReport, StreamKind};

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
/// source renders. An equirect source is a pair's where the file holds
/// two or more video streams, cover art left out, all of the first one's
/// size: the window's rule for a camera's raw file's lenses
/// (`panes::lenses`), written again here over the report, since the
/// export can't depend on the app.
pub fn refusal(media: &Media, report: &ProbeReport) -> Option<Refusal> {
    match &media.source {
        Source::Equirect {} => {
            let lenses = lenses(report);
            (lenses >= 2).then_some(Refusal::EquirectOfPair { lenses })
        }
        Source::DualFisheye(_) => report
            .camera_file
            .table_refusal
            .as_ref()
            .map(|why| Refusal::CameraRefused { why: why.clone() }),
        Source::EacPair(_) => Some(Refusal::EacPair),
    }
}

/// How many lenses `report`'s file holds as a camera's raw file holds
/// them: its video streams, cover art left out, when there are two or
/// more and all are the first one's size; else 0.
fn lenses(report: &ProbeReport) -> usize {
    let sizes: Vec<(u32, u32)> = report
        .streams
        .iter()
        .filter(|s| {
            s.kind == StreamKind::Video && !s.disposition.iter().any(|d| d == "attached_pic")
        })
        .filter_map(|s| s.video.as_ref().map(|v| (v.width, v.height)))
        .collect();
    match sizes.first() {
        Some(first) if sizes.len() >= 2 && sizes.iter().all(|s| s == first) => sizes.len(),
        _ => 0,
    }
}

impl Refusal {
    /// The refusal in words, naming the file at `path`.
    pub fn message(&self, path: &Path) -> String {
        let file = path.display();
        match self {
            Refusal::EquirectOfPair { lenses } => format!(
                "{file} is a camera's pair of lenses held as one picture: its source is \
                 equirect, and the file holds {lenses} lenses, so only the first would be \
                 rendered; Stitch it in the window, or set_source to the camera's \
                 dual-fisheye source, makes it a stitched pair"
            ),
            Refusal::CameraRefused { why } => format!(
                "{file} is an Insta360 camera's pair of lenses (dual fisheye) that isn't \
                 stitched ({why}): shown as its lenses"
            ),
            Refusal::EacPair => format!(
                "{file} is a GoPro EAC pair: stitched rendering of a GoPro EAC pair arrives \
                 in M3.18"
            ),
        }
    }

    /// The surface's code: `not_equirect` for an equirect source of a
    /// pair and for a camera the table refuses, and `not_yet` for an EAC
    /// pair, codes every surface already gives.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::EquirectOfPair { .. } | Refusal::CameraRefused { .. } => "not_equirect",
            Refusal::EacPair => "not_yet",
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use spherecut_core::project::{Camera, EacLayout, EacPair, Media, Source};
    use spherecut_media::probe::ProbeReport;
    use spherecut_testkit::control::must_fail;

    use super::{Refusal, refusal};
    use crate::pipeline::fixtures;

    /// The small camera file's media with `source`.
    fn with(source: Source) -> Media {
        Media {
            source,
            ..fixtures::small().media()
        }
    }

    /// Whether `got` is `want`, whose message names the file and each of
    /// `words`, under `code`.
    fn refused(got: Option<Refusal>, want: &Refusal, words: &[&str], code: &str) -> bool {
        let path = Path::new("/clips/VID_1.insv");
        got.is_some_and(|r| {
            let message = r.message(path);
            r == *want
                && message.starts_with("/clips/VID_1.insv")
                && words.iter().all(|w| message.contains(w))
                && r.code() == code
        })
    }

    /// An equirect source on a camera's file of two lenses, a pair held as
    /// one picture, is refused by name, with the two ways to a stitched
    /// source and `not_equirect`'s code: what an export, render and the
    /// agents' tools say of it, where before M3.11 they rendered lens 0
    /// alone.
    ///
    /// Control: the answer before M3.11, none (the export rendered lens 0
    /// as an equirect), given to the same check, must fail.
    #[test]
    fn an_equirect_source_of_a_cameras_pair_is_refused_by_name() {
        let small = fixtures::small();
        let media = with(Source::Equirect {});
        let want = Refusal::EquirectOfPair { lenses: 2 };
        let words = ["Stitch it", "set_source"];
        assert!(refused(
            refusal(&media, small.report()),
            &want,
            &words,
            "not_equirect"
        ));
        must_fail(
            "the answer before M3.11",
            refused(None, &want, &words, "not_equirect"),
        );
    }

    /// A camera's pair whose camera the table won't stitch is refused in
    /// the table's words, as the probe report holds them, and never in
    /// words typed here: a test's own refusal stands in for the table's.
    ///
    /// Control: a refusal that doesn't read `table_refusal` lets it
    /// through.
    #[test]
    fn a_refused_cameras_media_is_refused_in_the_tables_words() {
        let small = fixtures::small();
        let media = small.media();
        assert!(matches!(media.source, Source::DualFisheye(_)));
        let own = "a refusal of the test's own";
        let mut report: ProbeReport = small.report().clone();
        report.camera_file.table_refusal = Some(own.into());
        let want = Refusal::CameraRefused { why: own.into() };
        assert!(refused(
            refusal(&media, &report),
            &want,
            &[own],
            "not_equirect"
        ));
        // The table stitches synth's camera: nothing to refuse.
        assert_eq!(refusal(&media, small.report()), None);
        let skips = |m: &Media, _: &ProbeReport| match m.source {
            Source::EacPair(_) => Some(Refusal::EacPair),
            _ => None,
        };
        must_fail(
            "a refusal that skips table_refusal",
            refused(skips(&media, &report), &want, &[own], "not_equirect"),
        );
    }

    /// A GoPro EAC pair is refused with `not_yet` until M3.18 stitches
    /// it.
    ///
    /// Control: a refusal that lets an EAC pair through.
    #[test]
    fn an_eac_pair_is_refused_until_m3_18() {
        let small = fixtures::small();
        let media = with(Source::EacPair(Box::new(EacPair {
            camera: Camera::default(),
            tracks: [0, 1],
            layout: EacLayout {
                overlap: 64,
                pre: 1152,
                post: 1024,
                size: [4096, 1344],
            },
        })));
        let words = ["GoPro EAC pair", "M3.18"];
        assert!(refused(
            refusal(&media, small.report()),
            &Refusal::EacPair,
            &words,
            "not_yet"
        ));
        must_fail(
            "a refusal that lets an EAC pair through",
            refused(None, &Refusal::EacPair, &words, "not_yet"),
        );
    }
}
