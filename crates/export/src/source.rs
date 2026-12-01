//! Why a renderer won't render a project's media, in words that the
//! window, `spherecut render` and `frame`, and the agents' tools share
//! (M3 plan section 12): each calls [`refusal`] on the file's probe, and
//! for a camera's pair [`pair_refusal`] once both lenses' decoders have
//! opened, and none writes the words again. A camera's pair renders
//! stitched from M3.11, so what is left to refuse is a pair the project
//! doesn't hold as a pair: an equirect source on a file of two or more
//! lenses, which would render lens 0 alone "until then" (amendment 9),
//! said by what the file is (a camera's pair that stitches, which a
//! schema 1 project and Treat as equirect make; a camera the table
//! refuses; a camera's pair with no calibration a stitch reads; a GoPro
//! EAC pair; or streams of one size that are no camera's pair, the M3.11
//! review's R4), so that no remedy is offered that another surface
//! refuses; a dual-fisheye source of a camera whose files the table of
//! cameras doesn't stitch (amendment 9's `stitchable: false` rows,
//! amendment 11), in the table's words; a camera's pair whose lenses the
//! frame lock refuses, which the window shows as its lenses (M3 plan
//! section 9); and a GoPro EAC pair, which nothing stitches before
//! M3.18.

use std::path::Path;

use spherecut_core::project::{DualFisheye, Media, Source};
use spherecut_core::time::{Rational, Time};
use spherecut_media::backend::{MediaBackend, VideoStreamInfo};
use spherecut_media::detect::Layout;
use spherecut_media::mp4::TrackTiming;
use spherecut_media::probe::{ProbeReport, StreamKind};

/// What a camera's pair with no calibration a stitch reads is, after
/// "{file} is ": in the agents' `project create` words for it
/// (`no_calibration`), which `look` and frame's `not_equirect` show, and
/// which [`Refusal::UncalibratedPair`] begins with.
pub const INSTA360_NO_CALIBRATION: &str =
    "an Insta360 camera's pair of lenses (dual fisheye) with no calibration: shown as its lenses";

/// Why a project's media isn't rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// An equirect source on a camera's file of `lenses` lenses, two or
    /// more, that stitches (`CameraFile::stitch_it`, the window's rule for
    /// its Stitch it offer): a camera's pair held as one picture (a
    /// schema 1 project, Treat as equirect), which Stitch it or the
    /// camera form of `set_source` makes a stitched pair.
    EquirectOfPair { lenses: usize },
    /// An equirect source on a camera's file of `lenses` lenses whose
    /// trailer holds no calibration a stitch reads: shown as its lenses,
    /// its first alone would be rendered, and nothing renders it stitched
    /// (no Stitch it, and `set_source`'s camera form refuses it).
    UncalibratedPair { lenses: usize },
    /// An equirect source on a file of `streams` video streams of one
    /// size that is no camera's pair Spherecut reads: shown side by side
    /// as lenses, not one picture, and its first alone would be rendered.
    SameSizeStreams { streams: usize },
    /// A dual-fisheye source whose camera the table of cameras won't
    /// stitch, in the table's words (`Known::refusal`, as the probe
    /// report's `camera_file.table_refusal` holds them).
    CameraRefused { why: String },
    /// A camera's pair whose two lenses the frame lock refuses, by the
    /// first [`lock_field`] in which they differ ([`pair_refusal`]): the
    /// window shows them unlocked, as its lenses, so no render of the
    /// project stitches them (`frame` of the file itself still stitches
    /// it by its own rule, M3.7's).
    LensesDontLock { field: &'static str },
    /// A GoPro EAC pair, which nothing stitches before M3.18: an
    /// `EacPair` source, or an equirect source on a file probe takes for
    /// one (`Layout::GoProEac`).
    EacPair,
}

/// The refusal of `media`, whose file `report` probed, or `None` when its
/// source renders. An equirect source is refused where the file holds
/// two or more video streams, cover art left out, all of the first one's
/// size: the window's rule for a camera's raw file's lenses
/// (`panes::lenses`), written again here over the report, since the
/// export can't depend on the app. It is refused by what the file is, in
/// this order: a camera's pair that stitches ([`Refusal::EquirectOfPair`],
/// whose words offer Stitch it); a camera's pair the table refuses, in
/// the table's words ([`Refusal::CameraRefused`]); a camera's pair with
/// no calibration a stitch reads ([`Refusal::UncalibratedPair`]); a
/// GoPro EAC pair ([`Refusal::EacPair`]); else streams of one size
/// ([`Refusal::SameSizeStreams`]). A camera's pair whose source renders
/// is still refused when its lenses don't lock, which only its decoders
/// tell ([`pair_refusal`]).
pub fn refusal(media: &Media, report: &ProbeReport) -> Option<Refusal> {
    match &media.source {
        Source::Equirect {} => {
            let lenses = lenses(report);
            if lenses < 2 {
                return None;
            }
            let file = &report.camera_file;
            let eac = report
                .camera
                .as_ref()
                .is_some_and(|c| c.layout == Layout::GoProEac);
            Some(match (&file.lenses, &file.table_refusal) {
                _ if file.stitch_it() => Refusal::EquirectOfPair { lenses },
                (Some(_), Some(why)) => Refusal::CameraRefused { why: why.clone() },
                (Some(_), None) => Refusal::UncalibratedPair { lenses },
                (None, _) if eac => Refusal::EacPair,
                (None, _) => Refusal::SameSizeStreams { streams: lenses },
            })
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

/// The refusal of a camera's pair whose `source` names its lenses in the
/// file at `path`, once each lens's decoder has opened as `infos` (by
/// place), before any frame is sought or rendered: [`Refusal::LensesDontLock`]
/// where the frame lock would refuse the two, by the first field in which
/// they differ, else `None`. The tracks' timing tables are read through
/// `backend` ([`MediaBackend::track_timing`], whatever decodes them), and
/// a lens's rate and size come from its decoder's info, never from a
/// probe report, as the lock reads them. The window's own answer is its
/// player's lock status, read from its snapshot, which never waits.
pub fn pair_refusal(
    backend: &dyn MediaBackend,
    path: &Path,
    source: &DualFisheye,
    infos: [&VideoStreamInfo; 2],
) -> Option<Refusal> {
    if switch::skips(switch::ALL) {
        return None;
    }
    let timing = source
        .tracks
        .map(|t| backend.track_timing(path, t as usize).ok().flatten());
    lock_differs(&timing, infos).map(|field| Refusal::LensesDontLock { field })
}

/// The names [`Refusal::LensesDontLock`] gives for the lock's fields,
/// which are playback's (`spherecut_playback::lock::field`), in the order
/// [`pair_refusal`] compares them: the export can't depend on playback.
pub mod lock_field {
    /// A track has no timing tables to compare, or they didn't read.
    pub const TIMING: &str = "timing";
    /// The tracks' time bases differ.
    pub const TIME_BASE: &str = "time_base";
    /// The lenses' first frames aren't at the same time.
    pub const START: &str = "start";
    /// A lens's frame rate isn't constant, or the two differ.
    pub const RATE: &str = "rate";
    /// The lenses' pictures differ in size.
    pub const SIZE: &str = "size";
    /// The samples' decode times differ over the common prefix.
    pub const STTS: &str = "stts";
    /// The sync samples differ over the common prefix.
    pub const STSS: &str = "stss";

    /// Every field, in the order they are compared.
    pub const ALL: [&str; 7] = [TIMING, TIME_BASE, START, RATE, SIZE, STTS, STSS];
}

/// The first field in which a camera's two lenses differ as the frame
/// lock compares them, or `None` where it would lock them (M3 plan
/// section 9): written again from playback's `LockGroup::differs` at
/// `LockSpec`'s default offset, 0, the only one the window opens a pair
/// with. `timing` is each track's tables (`None` for a track with none,
/// or whose tables didn't read), `info` each lens's decoder's. The clip
/// times the export's zip compares each start at their own lens's first
/// frame, so it can't see a start that differs: this can.
fn lock_differs(
    timing: &[Option<TrackTiming>; 2],
    info: [&VideoStreamInfo; 2],
) -> Option<&'static str> {
    let compares = |field| !switch::skips(field);
    let [Some(t0), Some(t1)] = timing else {
        return compares(lock_field::TIMING).then_some(lock_field::TIMING);
    };
    if compares(lock_field::TIME_BASE) && t0.timescale != t1.timescale {
        return Some(lock_field::TIME_BASE);
    }
    let start = |t: &TrackTiming| {
        Rational::new(1, i64::from(t.timescale)).and_then(|tb| Time::from_pts(t.first_pts, tb))
    };
    let apart = start(t1).and_then(|s1| s1.checked_sub(start(t0)?));
    if compares(lock_field::START) && !apart.is_ok_and(|d| d == Time::ZERO) {
        return Some(lock_field::START);
    }
    if compares(lock_field::RATE) {
        match (info[0].frame_rate(), info[1].frame_rate()) {
            (Some(r0), Some(r1)) if r0 == r1 => {}
            _ => return Some(lock_field::RATE),
        }
    }
    if compares(lock_field::SIZE) && info[0].size != info[1].size {
        return Some(lock_field::SIZE);
    }
    if compares(lock_field::STTS) && t0.stts_mismatch(t1).is_some() {
        return Some(lock_field::STTS);
    }
    if compares(lock_field::STSS) && t0.stss_mismatch(t1).is_some() {
        return Some(lock_field::STSS);
    }
    None
}

/// The controls' switch on [`pair_refusal`]'s comparison: a test that
/// shows a refusal is the lock's turns the comparison off, whole or one
/// field's arm, and the same check must then fail (M3 plan 4.1 rule 1).
/// Off unless a test sets it: on this thread while a [`Skipping`] lives,
/// or, in a debug build only, the whole comparison in a process run with
/// [`SKIP_LOCK_ENV`] set, for a test that runs the `spherecut` binary.
/// Release builds read no variable.
///
/// [`SKIP_LOCK_ENV`]: switch::SKIP_LOCK_ENV
/// [`Skipping`]: switch::Skipping
#[doc(hidden)]
pub mod switch {
    use std::cell::Cell;

    /// The variable that turns the whole comparison off in a debug
    /// build's process.
    pub const SKIP_LOCK_ENV: &str = "SPHERECUT_DEBUG_SKIP_LOCK";

    /// What [`skip`] takes for the whole comparison, beside one of
    /// [`super::lock_field`]'s names for one arm.
    pub const ALL: &str = "all";

    thread_local! {
        static SKIPS: Cell<Option<&'static str>> = const { Cell::new(None) };
    }

    /// While it lives, this thread's comparison skips what [`skip`] named.
    #[derive(Debug)]
    #[must_use = "the switch is off again once this drops"]
    pub struct Skipping(());

    impl Drop for Skipping {
        fn drop(&mut self) {
            SKIPS.with(|s| s.set(None));
        }
    }

    /// Skip `what` on this thread: [`ALL`], or one field's arm.
    pub fn skip(what: &'static str) -> Skipping {
        SKIPS.with(|s| s.set(Some(what)));
        Skipping(())
    }

    /// Whether `what` is skipped: the whole comparison skips every arm.
    pub(super) fn skips(what: &str) -> bool {
        let on = SKIPS.with(Cell::get);
        on == Some(ALL) || on == Some(what) || (what == ALL && env_skips())
    }

    #[cfg(debug_assertions)]
    fn env_skips() -> bool {
        std::env::var_os(SKIP_LOCK_ENV).is_some()
    }

    #[cfg(not(debug_assertions))]
    fn env_skips() -> bool {
        false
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
            Refusal::UncalibratedPair { .. } => format!(
                "{file} is {INSTA360_NO_CALIBRATION}; only its first lens would be rendered, \
                 and nothing renders it stitched"
            ),
            Refusal::SameSizeStreams { streams } => format!(
                "{file} holds {streams} video streams of one size, shown side by side as \
                 lenses, not one picture; only the first would be rendered"
            ),
            Refusal::CameraRefused { why } => format!(
                "{file} is an Insta360 camera's pair of lenses (dual fisheye) that isn't \
                 stitched ({why}): shown as its lenses"
            ),
            Refusal::LensesDontLock { field } => format!(
                "{file}'s lenses don't lock ({field}): the window shows them as its lenses, \
                 and the export won't stitch them"
            ),
            Refusal::EacPair => format!(
                "{file} is a GoPro EAC pair: stitched rendering of a GoPro EAC pair arrives \
                 in M3.18"
            ),
        }
    }

    /// The surface's code: `not_equirect` for an equirect source of a
    /// pair or of streams of one size, for a camera the table refuses and
    /// for lenses that don't lock, and `not_yet` for an EAC pair, codes
    /// every surface already gives. The export's own refusal of any of
    /// them is `cannot_export`.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::EquirectOfPair { .. }
            | Refusal::UncalibratedPair { .. }
            | Refusal::SameSizeStreams { .. }
            | Refusal::CameraRefused { .. }
            | Refusal::LensesDontLock { .. } => "not_equirect",
            Refusal::EacPair => "not_yet",
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use spherecut_core::FrameRate;
    use spherecut_core::project::{Camera, EacLayout, EacPair, Media, Source};
    use spherecut_media::backend::{
        DecodeMode, FfmpegBackend, MediaBackend, Timing, VideoRequest, VideoStreamInfo,
    };
    use spherecut_media::mp4::TrackTiming;
    use spherecut_media::probe::ProbeReport;
    use spherecut_playback::LockSpec;
    use spherecut_testkit::control::must_fail;

    use super::{Refusal, lock_differs, lock_field, refusal, switch};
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

    /// An equirect source of two lens-sized streams is refused by what
    /// its file is (the M3.11 review's R4), on the small camera file's
    /// report as probed and changed: as probed, a camera's pair that
    /// stitches (`EquirectOfPair`, offering Stitch it and `set_source`);
    /// with no geometry, a pair whose calibration no stitch reads
    /// (`UncalibratedPair`, in `INSTA360_NO_CALIBRATION`'s words); with
    /// the table's refusal, a camera the table refuses (`CameraRefused`,
    /// in its words); with no lenses and probe's GoPro EAC layout, an EAC
    /// pair (`EacPair`, `not_yet`); and with no lenses and no camera,
    /// streams of one size (`SameSizeStreams`). Only the first offers a
    /// stitch. Controls, through `must_fail` on each later row: the
    /// answer before R4, `EquirectOfPair` and its remedy, given to the
    /// row's check and to its check that no stitch is offered.
    #[test]
    fn an_equirect_source_is_refused_by_what_its_file_is() {
        use spherecut_media::detect::{CameraGuess, Layout};

        let small = fixtures::small();
        let media = with(Source::Equirect {});
        let probed: ProbeReport = small.report().clone();
        let changed = |f: &dyn Fn(&mut ProbeReport)| {
            let mut r = probed.clone();
            f(&mut r);
            r
        };
        let own = "a refusal of the test's own";
        let no_lenses = |r: &mut ProbeReport| r.camera_file.lenses = None;
        let rows: [(ProbeReport, Refusal, Vec<&str>, &str); 5] = [
            (
                probed.clone(),
                Refusal::EquirectOfPair { lenses: 2 },
                vec!["Stitch it", "set_source"],
                "not_equirect",
            ),
            (
                changed(&|r| r.camera_file.geometry = None),
                Refusal::UncalibratedPair { lenses: 2 },
                vec![
                    super::INSTA360_NO_CALIBRATION,
                    "nothing renders it stitched",
                ],
                "not_equirect",
            ),
            (
                changed(&|r| r.camera_file.table_refusal = Some(own.into())),
                Refusal::CameraRefused { why: own.into() },
                vec![own],
                "not_equirect",
            ),
            (
                changed(&|r| {
                    no_lenses(r);
                    r.camera = Some(CameraGuess {
                        layout: Layout::GoProEac,
                        ..r.camera.clone().expect("synth's camera")
                    });
                }),
                Refusal::EacPair,
                vec!["GoPro EAC pair", "M3.18"],
                "not_yet",
            ),
            (
                changed(&|r| {
                    no_lenses(r);
                    r.camera = None;
                }),
                Refusal::SameSizeStreams { streams: 2 },
                vec!["2 video streams of one size", "only the first"],
                "not_equirect",
            ),
        ];
        let offers = |r: &Refusal| {
            let m = r.message(Path::new("/clips/VID_1.insv"));
            m.contains("Stitch it") || m.contains("set_source")
        };
        let before = Refusal::EquirectOfPair { lenses: 2 };
        for (i, (report, want, words, code)) in rows.iter().enumerate() {
            let got = refusal(&media, report);
            assert!(refused(got.clone(), want, words, code), "row {i}: {got:?}");
            assert_eq!(offers(want), i == 0, "row {i}");
            if i > 0 {
                must_fail(
                    &format!("row {i} answered as before R4"),
                    refused(Some(before.clone()), want, words, code),
                );
            }
        }
        must_fail(
            "the words before R4, as offering no stitch",
            !offers(&before),
        );
        // Each row's file is the window's to offer Stitch it exactly
        // where the export's words do.
        for (report, want, ..) in &rows {
            assert_eq!(report.camera_file.stitch_it(), offers(want));
        }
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

    /// The small camera file's two lenses as the lock reads them, by
    /// place: each track's timing tables, and each lens's decoder's info,
    /// opened in software.
    fn small_lenses() -> ([Option<TrackTiming>; 2], [VideoStreamInfo; 2]) {
        let small = fixtures::small();
        let Source::DualFisheye(d) = small.media().source else {
            panic!("the small file's source is a pair");
        };
        let backend = FfmpegBackend::new();
        let timing = d
            .tracks
            .map(|t| backend.track_timing(small.path(), t as usize).unwrap());
        let infos = d.tracks.map(|t| {
            let request = VideoRequest {
                stream: Some(t as usize),
                decode: DecodeMode::Software,
                ..VideoRequest::default()
            };
            backend
                .open_video(small.path(), &request)
                .unwrap()
                .info()
                .clone()
        });
        (timing, infos)
    }

    /// A field planted in a pair: the lenses made to differ in it alone.
    type Plant = fn(&mut [Option<TrackTiming>; 2], &mut [VideoStreamInfo; 2]);

    /// Lens 1's tables, which a plant changes.
    fn track_1(timing: &mut [Option<TrackTiming>; 2]) -> &mut TrackTiming {
        timing[1].as_mut().expect("lens 1's tables")
    }

    /// Each of the lock's seven fields planted alone, as playback's own
    /// test plants them through its tables (`each_planted_fault_is_refused_by_name`),
    /// in the order the lock compares them: lens 0 without tables; lens
    /// 1's ticks twice as fine, its times the same; lens 1 starting a
    /// frame later; lens 1 at 25 fps; lens 1 half the size; lens 1 holding
    /// a frame twice as long; lens 1's keyframes other than lens 0's.
    fn plants() -> [(&'static str, Plant); 7] {
        [
            (lock_field::TIMING, |t, _| t[0] = None),
            (lock_field::TIME_BASE, |t, _| {
                let t1 = track_1(t);
                t1.timescale *= 2;
                t1.first_pts *= 2;
                for run in &mut t1.stts {
                    run.1 *= 2;
                }
            }),
            (lock_field::START, |t, _| {
                let t1 = track_1(t);
                t1.first_pts += i64::from(t1.stts[0].1);
            }),
            (lock_field::RATE, |_, i| {
                i[1].timing = Timing::Constant(FrameRate::FPS_25);
            }),
            (lock_field::SIZE, |_, i| {
                i[1].size = (i[1].size.0 / 2, i[1].size.1 / 2);
            }),
            (lock_field::STTS, |t, _| {
                let t1 = track_1(t);
                let d = t1.stts[0].1;
                let n: u32 = t1.stts.iter().map(|r| r.0).sum();
                t1.stts = vec![(10, d), (1, 2 * d), (n - 11, d)];
            }),
            (lock_field::STSS, |t, _| {
                let t1 = track_1(t);
                t1.stss = Some(match &t1.stss {
                    Some(s) if s.len() > 1 => vec![s[0]],
                    _ => vec![1, 2],
                });
            }),
        ]
    }

    /// The pair `base` with `planted` applied: the source's answer, and
    /// the lock's own (`spherecut_playback::lock::differs` at the default
    /// spec), the oracle.
    fn both_answers(
        base: &([Option<TrackTiming>; 2], [VideoStreamInfo; 2]),
        planted: &[Plant],
    ) -> (Option<&'static str>, Option<&'static str>) {
        let (mut timing, mut infos) = base.clone();
        for plant in planted {
            plant(&mut timing, &mut infos);
        }
        let info = [&infos[0], &infos[1]];
        let ours = lock_differs(&timing, info);
        let oracle = spherecut_playback::lock::differs(LockSpec::default(), timing, info).err();
        (ours, oracle)
    }

    /// The table: the agreeing pair, each field alone, each two adjacent
    /// fields, and a count that differs alone, each answered by the source
    /// as by the oracle and as `want`; the seven named alone, in order.
    fn table(base: &([Option<TrackTiming>; 2], [VideoStreamInfo; 2])) -> Result<Vec<&str>, String> {
        let plants = plants();
        let check = |what: &str, planted: &[Plant], want: Option<&str>| {
            let (ours, oracle) = both_answers(base, planted);
            if ours == oracle && ours == want {
                Ok(ours)
            } else {
                Err(format!(
                    "{what}: the source says {ours:?}, the lock {oracle:?}, not {want:?}"
                ))
            }
        };
        check("the agreeing pair", &[], None)?;
        let mut named = Vec::new();
        for (field, plant) in plants {
            named.extend(check(&format!("{field} alone"), &[plant], Some(field))?);
        }
        for pair in plants.windows(2) {
            let [(first, a), (second, b)] = [pair[0], pair[1]];
            check(&format!("{first} and {second}"), &[a, b], Some(first))?;
        }
        let count: Plant = |t, i| {
            let t1 = track_1(t);
            t1.count -= 1;
            if let Some(last) = t1.stts.last_mut() {
                last.0 -= 1;
            }
            i[1].frame_count = i[1].frame_count.map(|n| n - 1);
        };
        check("a count that differs alone", &[count], None)?;
        Ok(named)
    }

    /// The lock's refusal as the source compares it agrees with the lock's
    /// own, `LockGroup::differs` through `spherecut_playback::lock::differs`,
    /// the oracle, on every field and their order (M3.11's fix round, R13):
    /// the small camera file's lenses, which agree, give none; each of the
    /// seven fields planted alone gives that field, and the seven named are
    /// `lock_field::ALL` in order, which are playback's fields less the two
    /// that aren't comparisons (`open` and `slots`); each two adjacent
    /// fields planted together give the earlier; and a frame count that
    /// differs alone gives none, since a short lens ends the pair.
    ///
    /// Control: the same table with the size arm skipped
    /// (`switch::skip`), which a dropped arm would be, disagrees with the
    /// oracle.
    #[test]
    fn the_lock_refusal_agrees_with_the_locks_own_on_every_field_and_order() {
        use spherecut_playback::lock::field;

        let base = small_lenses();
        let named = table(&base).unwrap();
        assert_eq!(named, lock_field::ALL);
        let comparisons: Vec<&str> = field::ALL
            .into_iter()
            .filter(|f| ![field::OPEN, field::SLOTS].contains(f))
            .collect();
        assert_eq!(comparisons, lock_field::ALL);

        let skipping = switch::skip(lock_field::SIZE);
        let skipped = table(&base);
        drop(skipping);
        eprintln!("the size arm skipped: {skipped:?}");
        must_fail("the table with the size arm skipped", skipped);
        // The switch is off again once dropped.
        table(&base).unwrap();
    }
}
