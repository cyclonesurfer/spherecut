//! The open flow's camera half and the window's `set_source` edits,
//! with no window (M3 plan 11.4, 11.5, 13.2, 13.5 and 18.2): what the
//! making job answers for each kind of camera file, the media it makes,
//! each edit undone to the very source, the table's geometry edit, and
//! when the project's rig is rebuilt.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use common::{grid_clip, insv_fault, insv_refused, insv_small, insv_unstitchable, tmp};
use spherecut_app::doc::Doc;
use spherecut_app::notices::{Notice, NoticeKind};
use spherecut_app::source::{
    self, CameraSource, GEOMETRY_OTHER, Made, STITCH_IT, SWAP_LENSES, TREAT_AS_EQUIRECT, make,
};
use spherecut_core::Time;
use spherecut_core::project::{
    Analysed, AnalysisInput, DualFisheye, Edit, Gains, INITIAL_VIEW, Media, MediaId, Project,
    Sampling, Source, file, gains_basis,
};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, VideoRequest, VideoStreamInfo};
use spherecut_media::probe::{ProbeReport, probe};
use spherecut_media::project::{camera_source, project_media, superseded_by_table, table_geometry};
use spherecut_sphere::rig::{Binding, Geometry, Rig, RigError, Status, TranslationConv, Tune};
use spherecut_synth::insv::InsvFault;
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds, beside M3 plan 19.6's "app kittests
/// ≤ 10 s" row rather than in it, since this binary opens no window. It
/// is printed against, never enforced.
const BUDGET_S: f64 = 2.0;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget. The tests run side
/// by side, so none of them can time the rest: the last line printed is
/// the binary's time.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    BEGAN.get_or_init(Instant::now);
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        let binary = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

// Reading the files, on the test's own thread, never marked the UI's.

/// `path`'s probe report.
fn report(path: &Path) -> ProbeReport {
    probe(path).unwrap()
}

/// The info of `path`'s stream `stream`, or of its best video stream,
/// from that stream's own decoder.
fn info(path: &Path, stream: Option<usize>) -> VideoStreamInfo {
    let request = VideoRequest {
        stream,
        ..VideoRequest::default()
    };
    FfmpegBackend::new()
        .open_video(path, &request)
        .unwrap()
        .info()
        .clone()
}

/// The info of the stream the making job makes `path`'s media of: its
/// camera's first lens track, or its best video stream.
fn first(path: &Path, report: &ProbeReport) -> VideoStreamInfo {
    info(
        path,
        report.camera_file.lenses.as_ref().map(|l| l.tracks[0]),
    )
}

/// `project_media`'s media of `path`, whose stream opened as `info`.
fn plain_media(path: &Path, info: &VideoStreamInfo) -> Media {
    project_media(spherecut_media::Source::path(path), path, info).unwrap()
}

/// `make` of `path` under its own report, with that report.
fn make_of(path: &Path) -> (Made, ProbeReport) {
    let r = report(path);
    let m = make(path, &first(path, &r), Some(&r)).unwrap();
    (m, r)
}

/// `camera_source`'s own answer for `path`, its words with the file's
/// name and its colon, which begin them, taken off.
fn camera_source_of(path: &Path, report: &ProbeReport) -> Result<Option<DualFisheye>, String> {
    let named = format!("{}: ", path.display());
    camera_source(spherecut_media::Source::path(path), report).map_err(|why| {
        why.strip_prefix(&named)
            .unwrap_or_else(|| panic!("{why:?} begins with the file's name"))
            .to_owned()
    })
}

/// The dual fisheye `camera_source` makes of [`insv_small`], and the
/// file's report.
fn small_source() -> (DualFisheye, ProbeReport) {
    let r = report(insv_small());
    let d = camera_source_of(insv_small(), &r)
        .unwrap()
        .expect("a source");
    (d, r)
}

/// An untitled project's doc of `media` alone, and the media's id there.
fn doc_of(media: Media) -> (Doc, MediaId) {
    let doc = Doc::untitled(media, INITIAL_VIEW).unwrap();
    let id = doc.clip().media;
    (doc, id)
}

/// `media` with `source` for its own.
fn with_source(media: &Media, source: Source) -> Media {
    Media {
        source,
        ..media.clone()
    }
}

/// The source of the doc's one clip's media.
fn source_of(doc: &Doc) -> Source {
    doc.media().unwrap().source.clone()
}

/// The doc's one clip's camera source.
fn fisheye(doc: &Doc) -> DualFisheye {
    doc.camera().expect("a dual fisheye").clone()
}

/// The source of `edits`' one `set_source`, which a builder gives
/// alone.
fn set_to(edits: &[Edit]) -> &Source {
    match edits {
        [Edit::SetSource { source, .. }] => source,
        other => panic!("{} edits where one set_source was due", other.len()),
    }
}

/// The dual fisheye of `edits`' one `set_source`.
fn set_fisheye(edits: &[Edit]) -> &DualFisheye {
    match set_to(edits) {
        Source::DualFisheye(d) => d,
        _ => panic!("a set_source of another kind of source"),
    }
}

/// A camera answer in a word, and a refusal's words, for a failure's
/// message (a stitched one's source is too long to print).
fn kind(c: &CameraSource) -> String {
    match c {
        CameraSource::NotACamera => "NotACamera".into(),
        CameraSource::Stitched(_) => "Stitched".into(),
        CameraSource::NoCalibration => "NoCalibration".into(),
        CameraSource::Refused(w) => format!("Refused({w:?})"),
        CameraSource::Unstitchable(w) => format!("Unstitchable({w:?})"),
    }
}

// The checks, each a check a control can hand to `must_fail`.

/// Whether `made` is `camera` with `media` as its media.
fn holds(made: &Made, camera: &CameraSource, media: &Media) -> Result<(), String> {
    if made.camera != *camera {
        return Err(format!(
            "{} where {} was due",
            kind(&made.camera),
            kind(camera)
        ));
    }
    if made.media != *media {
        return Err(format!(
            "the media of {} isn't the one due (its source the same: {})",
            made.media.path.display(),
            made.media.source == media.source
        ));
    }
    Ok(())
}

/// Whether `record` makes one undo step labelled `label` whose undo
/// gives back the very source and whose redo the edited one.
fn one_step(doc: &mut Doc, label: &str, record: impl FnOnce(&mut Doc)) -> Result<(), String> {
    let before = source_of(doc);
    let steps = doc.history.cursor();
    record(doc);
    let after = source_of(doc);
    let made = doc.history.cursor() - steps;
    if made != 1 {
        return Err(format!("{made} steps made"));
    }
    let said = doc.undo_label();
    if said.as_deref() != Some(label) {
        return Err(format!("the step is {said:?}, not {label:?}"));
    }
    doc.undo().unwrap();
    if source_of(doc) != before {
        return Err("undo gave back another source".into());
    }
    doc.redo().unwrap();
    if source_of(doc) != after {
        return Err("redo gave another source than the edit's".into());
    }
    Ok(())
}

/// Whether `after` is `before` with one field of its geometry changed,
/// which `restore` sets back to `before`'s, its status the user's, and
/// an evidence that names `what` over the evidence `before` held; every
/// other field of the source and of its geometry equal.
fn changed_only(
    before: &DualFisheye,
    after: &DualFisheye,
    restore: impl Fn(&mut Geometry),
    what: &str,
) -> Result<(), String> {
    let mut back = after.clone();
    restore(&mut back.geometry);
    back.geometry.status = before.geometry.status;
    back.geometry.evidence.clone_from(&before.geometry.evidence);
    if back != *before {
        return Err("another field of the source or its geometry changed".into());
    }
    let mut unchanged = after.geometry.clone();
    unchanged.status = before.geometry.status;
    unchanged.evidence.clone_from(&before.geometry.evidence);
    if unchanged == before.geometry {
        return Err("the field didn't change".into());
    }
    if after.geometry.status != Status::User {
        return Err(format!("the status is {:?}", after.geometry.status));
    }
    let e = &after.geometry.evidence;
    if !e.contains(what) || !e.contains(&before.geometry.evidence) {
        return Err(format!(
            "the evidence {e:?} doesn't name {what:?} over the old"
        ));
    }
    Ok(())
}

/// Whether `after` is `before` with its lenses swapped: [`changed_only`]
/// of the binding, flipped, and of the gains' blocks with it.
fn swapped(before: &DualFisheye, after: &DualFisheye) -> Result<(), String> {
    if after.geometry.binding == before.geometry.binding {
        return Err(format!("the binding is still {:?}", after.geometry.binding));
    }
    // The gains by the lenses' pictures: each block's are the other's.
    let gains_back = DualFisheye {
        gains: after.gains.swapped(),
        ..after.clone()
    };
    changed_only(
        before,
        &gains_back,
        |g| g.binding = before.geometry.binding,
        SWAP_LENSES,
    )
}

/// Whether `evidence` names `base` and is no longer than `first`.
fn no_longer(evidence: &str, first: &str, base: &str) -> Result<(), String> {
    if !evidence.contains(base) {
        return Err(format!("{evidence:?} doesn't name {base:?}"));
    }
    if evidence.len() > first.len() {
        return Err(format!(
            "{} bytes, against the first swap's {}",
            evidence.len(),
            first.len()
        ));
    }
    Ok(())
}

/// `doc`'s project, validated, saved as `name` in the test's directory
/// and loaded again, with the saved file's text.
fn saved_and_loaded(doc: &Doc, name: &str) -> (Project, String) {
    doc.project.validate().unwrap();
    let path = tmp().join(format!("{name}.spherecut"));
    file::save(&doc.project, &path).unwrap();
    #[expect(
        clippy::disallowed_methods,
        reason = "the test's own thread reads the file it saved; no UI thread here"
    )]
    let text = std::fs::read_to_string(&path).unwrap();
    (file::load(&path).unwrap(), text)
}

/// Whether `back`, loaded from the file whose text is `text`, is the
/// project `saved` as it was saved, in the current schema: the edit's
/// source, its status and its evidence among it.
fn same_project(saved: &Project, back: &Project, text: &str) -> Result<(), String> {
    if !text.contains(&format!("\"schema\": {},", file::SCHEMA)) {
        return Err(format!("the file isn't of schema {}", file::SCHEMA));
    }
    if back != saved {
        let source = |p: &Project| p.media_by_id(p.the_clip().media).map(|m| m.source.clone());
        return Err(format!(
            "loaded {:?}, where {:?} was saved",
            source(back),
            source(saved)
        ));
    }
    Ok(())
}

/// Whether `doc`'s project saves and loads back as it is (the review's
/// R28), under `name`.
fn round_trips(doc: &Doc, name: &str) -> Result<(), String> {
    let (back, text) = saved_and_loaded(doc, name);
    same_project(&doc.project, &back, &text)
}

/// Whether the rig's revision is as it was.
fn unchanged(before: u64, after: u64) -> Result<(), String> {
    if before == after {
        Ok(())
    } else {
        Err(format!("{before} became {after}"))
    }
}

/// Whether `doc`'s next `sync_rig`, at `sides` and `default_tune`,
/// raises the rig's revision by one, saying `what` when it doesn't.
fn rebuilt(doc: &mut Doc, sides: [u32; 2], default_tune: bool, what: &str) {
    let before = doc.rig_rev();
    doc.sync_rig(Some(sides), default_tune).unwrap();
    let after = doc.rig_rev();
    assert_eq!(
        after,
        before + 1,
        "{what}: the revision {before} became {after}"
    );
}

/// Whether `doc`'s `sync_rig` at `sides` is refused for track 0's side
/// with no rig left, giving the refusal's words.
fn refused(doc: &mut Doc, sides: [u32; 2]) -> Result<String, String> {
    match doc.sync_rig(Some(sides), false) {
        Err(e @ RigError::Side { track: 0 }) if doc.rig.is_none() => Ok(e.to_string()),
        Err(e @ RigError::Side { track: 0 }) => Err(format!("{e}, with a rig left")),
        Err(e) => Err(format!("refused otherwise: {e}")),
        Ok(()) => Err(format!("built, at revision {}", doc.rig_rev())),
    }
}

/// `edit`'s one `set_stitch` of media `id`'s tune.
fn set_tune(id: MediaId, tune: Tune) -> Vec<Edit> {
    vec![Edit::SetStitch {
        media: id,
        tune: Some(tune),
        gains: None,
        profile: None,
    }]
}

/// A marker at the clip's start, one undo step off the source.
fn add_marker(doc: &mut Doc) {
    let edits = doc.add_marker(Time::ZERO);
    doc.record("Add marker", &edits).unwrap();
}

/// The rig of `d` built with `tune` in place of its own.
fn rig_with(d: &DualFisheye, tune: Tune, sides: [u32; 2]) -> Rig {
    DualFisheye { tune, ..d.clone() }.rig(sides).unwrap()
}

// The tests.

/// `make` and `camera_of` answer each kind of camera file as what it is
/// (M3 plan 11.5 and 5.3): `insv_small()` stitched, its media's source
/// that dual fisheye; the file with no calibration as that; the file
/// `camera_source` refuses at the default tune in its words, less the
/// file's name; the file the table refuses in the table's own words,
/// from its report, as for any report whose `table_refusal` holds words,
/// before any read; and a file of no camera's, or any file with no
/// report, as `project_media`'s media alone. Controls: each answer's
/// check given the next file's answer, round the five.
#[test]
fn make_answers_each_camera_file_as_what_it_is() {
    let _t = timed("make_answers_each_camera_file_as_what_it_is");
    // The grid clip is coded beside the camera's file.
    let grid = std::thread::spawn(grid_clip);
    let small = insv_small();
    let (want, small_report) = small_source();
    let small_info = first(small, &small_report);
    let stitched = make(small, &small_info, Some(&small_report)).unwrap();

    let uncalibrated = insv_fault(InsvFault::NoCalibration);
    let (no_calibration, _) = make_of(&uncalibrated);

    let refused = insv_refused();
    let refused_report = report(&refused);
    let words = camera_source_of(&refused, &refused_report).unwrap_err();
    assert!(
        !words.contains(&*refused.to_string_lossy()),
        "no path in {words:?}"
    );
    let (refused_made, _) = make_of(&refused);

    let unstitchable = insv_unstitchable();
    let (unstitched, unstitchable_report) = make_of(&unstitchable);
    let table_words = unstitchable_report
        .camera_file
        .table_refusal
        .clone()
        .expect("the table refuses it");
    assert!(
        unstitchable_report.camera_file.lenses.is_some(),
        "its report has its lenses"
    );

    #[expect(
        clippy::disallowed_methods,
        reason = "the test's own thread waits on the clip's writer; no UI thread here"
    )]
    let grid = grid.join().unwrap();
    let grid_report = report(grid);
    let grid_info = info(grid, None);
    let grid_made = make(grid, &grid_info, Some(&grid_report)).unwrap();

    let media_of = |path: &Path| plain_media(path, &first(path, &report(path)));
    let cases: [(&str, &Made, CameraSource, Media); 5] = [
        (
            "insv_small()",
            &stitched,
            CameraSource::Stitched(Box::new(want.clone())),
            with_source(
                &plain_media(small, &small_info),
                Source::DualFisheye(Box::new(want.clone())),
            ),
        ),
        (
            "insv_fault(NoCalibration)",
            &no_calibration,
            CameraSource::NoCalibration,
            media_of(&uncalibrated),
        ),
        (
            "insv_refused()",
            &refused_made,
            CameraSource::Refused(words.clone()),
            media_of(&refused),
        ),
        (
            "insv_unstitchable()",
            &unstitched,
            CameraSource::Unstitchable(table_words.clone()),
            media_of(&unstitchable),
        ),
        (
            "grid_clip()",
            &grid_made,
            CameraSource::NotACamera,
            plain_media(grid, &grid_info),
        ),
    ];
    for (name, made, camera, media) in &cases {
        holds(made, camera, media).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    for (name, made, ..) in &cases[1..] {
        assert_eq!(made.media.source, Source::Equirect {}, "{name}");
    }

    // The table's words wherever the report holds them, before any read:
    // `camera_of` of a path that doesn't exist reads no file, where
    // `make`'s `project_media` reads its size and first MiB first.
    let own = "a refusal of the test's own";
    let mut refusing = small_report.clone();
    refusing.camera_file.table_refusal = Some(own.into());
    let by_table = CameraSource::Unstitchable(own.into());
    let refused_small = make(small, &small_info, Some(&refusing)).unwrap();
    holds(&refused_small, &by_table, &plain_media(small, &small_info)).unwrap();
    let nowhere = tmp().join("no-such-camera-file.insv");
    assert!(!nowhere.exists());
    assert_eq!(source::camera_of(&nowhere, &refusing), by_table);
    assert_eq!(
        source::camera_of(&nowhere, &grid_report),
        CameraSource::NotACamera,
        "no lenses, no read"
    );
    assert!(make(&nowhere, &small_info, Some(&refusing)).is_err());

    // With no report, no camera.
    for (path, info) in [(grid, &grid_info), (small, &small_info)] {
        let m = make(path, info, None).unwrap();
        holds(&m, &CameraSource::NotACamera, &plain_media(path, info))
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    }

    // Controls.
    for (at, (name, _, camera, media)) in cases.iter().enumerate() {
        let (next, next_made, ..) = &cases[(at + 1) % cases.len()];
        must_fail(
            &format!("{name}'s check given {next}'s answer"),
            holds(next_made, camera, media),
        );
    }
}

/// The media `make` makes of a camera's file holds the source
/// `camera_source` makes of it (11.5), in the form schema 3 introduced
/// (and schema 4 keeps): its video
/// stream is the first lens track, an untitled project of it passes
/// `validate`, and saved and loaded again it holds the same source.
/// `make` given the second lens's info is an error, the caller's
/// mistake. Control: the check of the source given the media made of a
/// file with no calibration, which is equirect.
#[test]
fn the_made_media_holds_the_cameras_schema_3_source() {
    let _t = timed("the_made_media_holds_the_cameras_schema_3_source");
    let small = insv_small();
    let (want, r) = small_source();
    let (made, _) = make_of(small);
    let due = Source::DualFisheye(Box::new(want.clone()));
    let holds_it = |media: &Media| {
        if media.source == due {
            Ok(())
        } else {
            Err(format!(
                "{}'s source isn't camera_source's",
                media.path.display()
            ))
        }
    };
    holds_it(&made.media).unwrap();
    assert_eq!(made.media.video.stream, want.tracks[0]);
    let p = Project::untitled(made.media.clone(), INITIAL_VIEW).unwrap();
    p.validate().unwrap();
    let path = tmp().join("the-made-media.spherecut");
    file::save(&p, &path).unwrap();
    let back = file::load(&path).unwrap();
    holds_it(back.media_by_id(back.the_clip().media).unwrap()).unwrap();
    let second = info(small, Some(usize::try_from(want.tracks[1]).unwrap()));
    let refused = make(small, &second, Some(&r));
    assert!(refused.is_err(), "{refused:?}");

    // Control.
    let (uncalibrated, _) = make_of(&insv_fault(InsvFault::NoCalibration));
    assert_eq!(uncalibrated.media.source, Source::Equirect {});
    must_fail(
        "the media of a file with no calibration holds the camera's source",
        holds_it(&uncalibrated.media),
    );
}

/// Each `set_source` builder is one edit and one undo step under its
/// constant's label, whose undo gives back the very source (11.5, 13.3,
/// 13.5 and 18.2): "Stitch it" of the media made equirect, "Treat as
/// equirect", Swap lenses, a geometry the user changed in one field, and
/// the table's geometry taken. A swap changes the binding, the status and
/// the evidence and nothing else, and ten swaps in a row leave an
/// evidence no longer than one swap's, over the evidence the source held.
/// After each edit, and after the ten swaps, the project validates, saves
/// in the current schema (4) and loads back equal, so the user's status and the
/// wrapped evidence survive a save (the review's R28). Controls: a swap
/// recorded as two edits, given to the one-step check; a source with its
/// status changed and not its binding, given to the swap's; an evidence
/// wrapped ten times as frame's form would wrap it, given to the length
/// check; the swap's project saved with its evidence changed in the
/// file's text and loaded, given to the round trip's check.
#[test]
fn each_source_builder_is_one_edit_that_undoes_to_the_very_source() {
    let _t = timed("each_source_builder_is_one_edit_that_undoes_to_the_very_source");
    let (want, _) = small_source();
    let (made, _) = make_of(insv_small());
    let camera = || made.media.clone();

    // "Stitch it", of the same media made equirect.
    let (mut doc, id) = doc_of(with_source(&made.media, Source::Equirect {}));
    let edits = source::stitch_it(id, want.clone());
    assert_eq!(set_fisheye(&edits), &want);
    one_step(&mut doc, STITCH_IT, |d| {
        d.record(STITCH_IT, &edits).unwrap()
    })
    .unwrap();
    assert_eq!(source_of(&doc), Source::DualFisheye(Box::new(want.clone())));
    round_trips(&doc, "builder-stitch-it").unwrap();

    // "Treat as equirect".
    let (mut doc, id) = doc_of(camera());
    let edits = source::treat_as_equirect(id);
    assert_eq!(set_to(&edits), &Source::Equirect {});
    one_step(&mut doc, TREAT_AS_EQUIRECT, |d| {
        d.record(TREAT_AS_EQUIRECT, &edits).unwrap();
    })
    .unwrap();
    assert_eq!(source_of(&doc), Source::Equirect {});
    round_trips(&doc, "builder-treat-as-equirect").unwrap();

    // Swap lenses.
    let (mut doc, id) = doc_of(camera());
    let before = fisheye(&doc);
    let edits = source::swap_lenses(id, &before);
    let first_swap = set_fisheye(&edits).geometry.evidence.clone();
    one_step(&mut doc, SWAP_LENSES, |d| {
        d.record(SWAP_LENSES, &edits).unwrap()
    })
    .unwrap();
    swapped(&before, &fisheye(&doc)).unwrap();
    round_trips(&doc, "builder-swap-lenses").unwrap();
    let swap_doc = doc;

    // Swap lenses over a matched exposure, and the table's geometry over
    // one of the other binding: each keeps each picture's gains, which are
    // stored by block. Control: the gains kept by block.
    let matched = DualFisheye {
        gains: Gains::Auto {
            rate_hz: 4.0,
            log_ratio: vec![[0.1, 0.1, 0.1]; 3],
            basis: gains_basis(&before.tune),
            input: AnalysisInput {
                file: Analysed::Master,
                fingerprint: made.media.fingerprint.clone(),
                frames: Sampling::Every { n: 6 },
            },
            estimator: 1,
        },
        ..before.clone()
    };
    let swap = source::swap_lenses(id, &matched);
    let after = set_fisheye(&swap);
    swapped(&matched, after).unwrap();
    let by_block = DualFisheye {
        gains: matched.gains.clone(),
        ..after.clone()
    };
    must_fail(
        "a swap that leaves the gains by block",
        swapped(&matched, &by_block),
    );
    // The table's is offered over a provisional geometry, not the user's.
    let provisional = DualFisheye {
        geometry: Geometry {
            binding: after.geometry.binding,
            evidence: "a guess of the test's own".into(),
            ..matched.geometry.clone()
        },
        ..after.clone()
    };
    let (_, back) = source::table_geometry_edit(id, &provisional).expect("the table's binding");
    assert_eq!(set_fisheye(&back).geometry, matched.geometry);
    assert_eq!(set_fisheye(&back).gains, matched.gains);

    // A geometry the user changed in one convention.
    let (mut doc, id) = doc_of(camera());
    let tz = TranslationConv::all()
        .find(|t| *t != before.geometry.tz)
        .unwrap();
    let what = "Lens 1's centre read as a camera's";
    let geometry = Geometry {
        tz,
        ..before.geometry.clone()
    };
    let edits = source::user_geometry(id, &before, geometry, what);
    one_step(&mut doc, what, |d| d.record(what, &edits).unwrap()).unwrap();
    changed_only(&before, &fisheye(&doc), |g| g.tz = before.geometry.tz, what).unwrap();
    round_trips(&doc, "builder-user-geometry").unwrap();

    // The table's geometry, over a source stored provisional on other
    // evidence.
    let guess = DualFisheye {
        geometry: Geometry {
            evidence: "a guess of the test's own".into(),
            ..want.geometry.clone()
        },
        ..want.clone()
    };
    let (mut doc, id) = doc_of(with_source(
        &made.media,
        Source::DualFisheye(Box::new(guess.clone())),
    ));
    let (label, edits) = source::table_geometry_edit(id, &guess).expect("superseded");
    assert_eq!(label, GEOMETRY_OTHER);
    set_fisheye(&edits);
    one_step(&mut doc, GEOMETRY_OTHER, |d| {
        d.record(label, &edits).unwrap()
    })
    .unwrap();
    round_trips(&doc, "builder-table-geometry").unwrap();

    // Ten swaps in a row, and ten undos.
    let (mut doc, id) = doc_of(camera());
    for _ in 0..10 {
        let edits = source::swap_lenses(id, &fisheye(&doc));
        doc.record(SWAP_LENSES, &edits).unwrap();
    }
    let tenth = fisheye(&doc);
    assert_eq!(tenth.geometry.binding, before.geometry.binding);
    assert_eq!(tenth.geometry.status, Status::User);
    no_longer(
        &tenth.geometry.evidence,
        &first_swap,
        &before.geometry.evidence,
    )
    .unwrap();
    round_trips(&doc, "builder-ten-swaps").unwrap();
    for _ in 0..10 {
        doc.undo().unwrap();
    }
    assert_eq!(
        source_of(&doc),
        Source::DualFisheye(Box::new(before.clone()))
    );

    // Controls.
    let (mut doc, id) = doc_of(camera());
    let flipped = Binding::all()
        .find(|b| *b != before.geometry.binding)
        .unwrap();
    let half = DualFisheye {
        geometry: Geometry {
            binding: flipped,
            ..before.geometry.clone()
        },
        ..before.clone()
    };
    must_fail(
        "a swap recorded as two edits is one step",
        one_step(&mut doc, SWAP_LENSES, |d| {
            let to_half = [Edit::SetSource {
                media: id,
                source: Source::DualFisheye(Box::new(half.clone())),
            }];
            d.record(SWAP_LENSES, &to_half).unwrap();
            d.record(SWAP_LENSES, &source::swap_lenses(id, &before))
                .unwrap();
        }),
    );
    let status_only = DualFisheye {
        geometry: Geometry {
            status: Status::User,
            evidence: format!("{SWAP_LENSES} over ({})", before.geometry.evidence),
            ..before.geometry.clone()
        },
        ..before.clone()
    };
    must_fail(
        "a source with its status changed and not its binding is swapped",
        swapped(&before, &status_only),
    );
    let mut wrapped = before.geometry.evidence.clone();
    for _ in 0..10 {
        wrapped = format!("{SWAP_LENSES} over the table's entry ({wrapped})");
    }
    must_fail(
        "an evidence wrapped ten times is no longer than one swap's",
        no_longer(&wrapped, &first_swap, &before.geometry.evidence),
    );
    // The round trip's control: the swap's project saved, its evidence
    // changed in the file's text, and loaded.
    let (_, text) = saved_and_loaded(&swap_doc, "builder-swap-lenses-changed");
    let evidence = fisheye(&swap_doc).geometry.evidence;
    let quoted = |s: &str| serde_json::to_string(s).unwrap();
    let theirs = format!("{evidence} and the test's own words");
    assert_eq!(text.matches(&quoted(&evidence)).count(), 1, "{text}");
    let changed = text.replace(&quoted(&evidence), &quoted(&theirs));
    let path = tmp().join("builder-swap-lenses-changed.spherecut");
    std::fs::write(&path, &changed).unwrap();
    let back = file::load(&path).unwrap();
    let why = must_fail(
        "a loaded project with its evidence changed is the saved one",
        same_project(&swap_doc.project, &back, &changed),
    );
    assert!(why.starts_with("loaded"), "{why}");
}

/// The table's geometry edit (11.4) exists only when the built-in table
/// supersedes the stored geometry: not for the source `camera_source`
/// made, nor for it with the user's status; for it stored provisional on
/// other evidence, whose edit takes `table_geometry`'s geometry, after
/// which the table supersedes nothing, and keeps every other field of
/// the source. Control: the source at the table's own evidence given to
/// the check that there is an edit.
#[test]
fn the_tables_geometry_edit_exists_only_when_the_table_supersedes() {
    let _t = timed("the_tables_geometry_edit_exists_only_when_the_table_supersedes");
    let (want, _) = small_source();
    let (made, _) = make_of(insv_small());
    let id = doc_of(made.media.clone()).1;
    let offered = |d: &DualFisheye| match source::table_geometry_edit(id, d) {
        Some(_) => Ok(()),
        None => Err(format!("no edit over {:?}", d.geometry.evidence)),
    };
    assert!(source::table_geometry_edit(id, &want).is_none());
    let user = DualFisheye {
        geometry: Geometry {
            status: Status::User,
            evidence: "the user's own".into(),
            ..want.geometry.clone()
        },
        ..want.clone()
    };
    assert!(source::table_geometry_edit(id, &user).is_none());
    let guess = DualFisheye {
        geometry: Geometry {
            evidence: "a guess of the test's own".into(),
            ..want.geometry.clone()
        },
        ..want.clone()
    };
    offered(&guess).unwrap();
    let (mut doc, id) = doc_of(with_source(
        &made.media,
        Source::DualFisheye(Box::new(guess.clone())),
    ));
    let (label, edits) = source::table_geometry_edit(id, &guess).unwrap();
    assert_eq!(label, GEOMETRY_OTHER);
    doc.record(label, &edits).unwrap();
    let after = fisheye(&doc);
    assert_eq!(superseded_by_table(&after), None);
    assert_eq!(after.geometry, table_geometry(&guess));
    assert_eq!(
        (
            after.tune,
            &after.gains,
            after.tracks,
            after.front_track,
            &after.calibration,
            &after.camera,
            &after.profile
        ),
        (
            guess.tune,
            &guess.gains,
            guess.tracks,
            guess.front_track,
            &guess.calibration,
            &guess.camera,
            &guess.profile
        )
    );

    // Control.
    must_fail(
        "the source at the table's own evidence has an edit",
        offered(&want),
    );
}

/// The project's rig (13.2) is built from the clip's camera source at
/// the lenses' sides, and built again, its revision one higher, exactly
/// when what it is built from changes: a `set_stitch` of the tune, its
/// undo, a tune being changed and its end, gains alone, and the
/// switch to the default tune; never for a pass with nothing changed or
/// an edit off the source. With no sides, or no camera source, there is
/// no rig, and the rig after has a revision above every one before. A
/// side of 0 is refused once, with no rig, and the Rig notice carries
/// the refusal's words. Controls: the project's own revision, which an
/// edit off the source raises, given to the check that the rig's is
/// unchanged; the lenses' own sides given to the refusal's check.
#[test]
fn the_rig_is_rebuilt_when_its_source_changes_and_only_then() {
    let _t = timed("the_rig_is_rebuilt_when_its_source_changes_and_only_then");
    let small = insv_small();
    let (want, _) = small_source();
    let (made, _) = make_of(small);
    let sides = want
        .tracks
        .map(|t| info(small, Some(usize::try_from(t).unwrap())).size.0);
    let project = Project::untitled(made.media.clone(), INITIAL_VIEW).unwrap();
    let mut doc = Doc::new(project, None);
    let id = doc.clip().media;
    assert_eq!(doc.rig_rev(), 0);
    doc.sync_rig(Some(sides), false).unwrap();
    let (rig, built) = doc.rig.expect("a rig");
    assert_eq!(rig, want.rig(sides).unwrap());
    assert!(built > 0);
    let mut given = vec![built];

    // Nothing changed, and an edit off the source.
    doc.sync_rig(Some(sides), false).unwrap();
    unchanged(built, doc.rig_rev()).unwrap();
    add_marker(&mut doc);
    doc.sync_rig(Some(sides), false).unwrap();
    unchanged(built, doc.rig_rev()).unwrap();

    // What it is built from.
    let tune = Tune {
        feather_deg: 4.0,
        q_per_m: 1.0,
        ..Tune::default()
    };
    doc.record("Stitch", &set_tune(id, tune)).unwrap();
    rebuilt(&mut doc, sides, false, "a set_stitch of the tune");
    assert_eq!(doc.rig.unwrap().0, rig_with(&want, tune, sides));
    given.push(doc.rig_rev());
    doc.undo().unwrap();
    rebuilt(&mut doc, sides, false, "its undo");
    assert_eq!(doc.rig.unwrap().0, rig);
    given.push(doc.rig_rev());
    let previewed = Tune {
        feather_deg: 3.0,
        ..Tune::default()
    };
    doc.tune_preview = Some(previewed);
    rebuilt(&mut doc, sides, false, "a tune being changed");
    assert_eq!(doc.rig.unwrap().0, rig_with(&want, previewed, sides));
    given.push(doc.rig_rev());
    add_marker(&mut doc);
    assert_eq!(doc.tune_preview, None, "a recorded edit ends it");
    rebuilt(&mut doc, sides, false, "its end by a recorded edit");
    assert_eq!(doc.rig.unwrap().0, rig);
    given.push(doc.rig_rev());
    let gains = vec![Edit::SetStitch {
        media: id,
        tune: None,
        gains: Some(Gains::Fixed {
            rgb: [[1.05, 1.0, 0.95], [1.0, 1.0, 1.0]],
        }),
        profile: None,
    }];
    doc.record("Gains", &gains).unwrap();
    rebuilt(&mut doc, sides, false, "a gains-only set_stitch");
    given.push(doc.rig_rev());
    doc.record("Stitch", &set_tune(id, tune)).unwrap();
    rebuilt(&mut doc, sides, false, "a set_stitch of the tune again");
    let stored = fisheye(&doc);
    assert_eq!(doc.rig.unwrap().0, rig_with(&stored, tune, sides));
    given.push(doc.rig_rev());
    rebuilt(&mut doc, sides, true, "the switch to the default tune");
    let default = rig_with(&stored, Tune::default(), sides);
    assert_eq!(doc.rig.unwrap().0, default);
    assert_ne!(default, rig_with(&stored, tune, sides));
    given.push(doc.rig_rev());
    rebuilt(&mut doc, sides, false, "the switch back");
    given.push(doc.rig_rev());

    // Gaps with no rig, and the rig after them.
    let above_all = |rev: u64, given: &[u64]| {
        assert!(
            given.iter().all(|g| rev > *g),
            "{rev} isn't above {given:?}"
        );
    };
    doc.sync_rig(None, false).unwrap();
    assert!(doc.rig.is_none());
    assert_eq!(doc.rig_rev(), 0);
    doc.sync_rig(Some(sides), false).unwrap();
    above_all(doc.rig_rev(), &given);
    given.push(doc.rig_rev());
    doc.record(TREAT_AS_EQUIRECT, &source::treat_as_equirect(id))
        .unwrap();
    doc.sync_rig(Some(sides), false).unwrap();
    assert!(doc.rig.is_none(), "no camera, no rig");
    doc.undo().unwrap();
    doc.sync_rig(Some(sides), false).unwrap();
    above_all(doc.rig_rev(), &given);

    // A side of 0, refused once.
    let words = refused(&mut doc, [0, sides[1]]).unwrap();
    assert_eq!(
        doc.sync_rig(Some([0, sides[1]]), false),
        Ok(()),
        "said once"
    );
    assert!(doc.rig.is_none());
    let notice = Notice::rig(&words);
    assert_eq!(notice.kind, NoticeKind::Rig);
    assert!(notice.copy_text().contains(&words), "{notice:?}");

    // Any edit, undo or redo ends a tune being changed.
    doc.tune_preview = Some(previewed);
    add_marker(&mut doc);
    assert_eq!(doc.tune_preview, None, "a recorded edit");
    doc.tune_preview = Some(previewed);
    doc.undo().unwrap();
    assert_eq!(doc.tune_preview, None, "an undo");
    doc.tune_preview = Some(previewed);
    doc.redo().unwrap();
    assert_eq!(doc.tune_preview, None, "a redo");

    // Controls.
    let before = doc.project.revision();
    add_marker(&mut doc);
    must_fail(
        "the project's revision is unchanged by an edit off the source",
        unchanged(before, doc.project.revision()),
    );
    must_fail(
        "the lenses' own sides are refused",
        refused(&mut doc, sides),
    );
}
