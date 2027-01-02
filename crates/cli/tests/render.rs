//! `spherecut render` end to end (M2 plan section 9, DECISIONS D51 and
//! D27): its lines under `--json` (`start`, `progress` at most once a
//! second, and the result or the error last), the exit statuses 0 to 4,
//! and every failure leaving nothing at `-o` and no temporary file: a
//! file in the way, a project that doesn't load or whose clip is
//! offline, a range with no frames, VA-API without a device, Ctrl+C, and
//! a disk that stops taking the file part way.
//!
//! **`frame --project`** (amendment 2 item 5) renders the sequence's
//! frame as the export does, so the parity sample runs through the CLI:
//! its PNG's luma against the exported file's decoded frame, and the
//! frame before it as the control.
//!
//! **The full disk** is a tmpfs of the test's own, in a user and mount
//! namespace, filled by another writer once the render has started (past
//! its free-space check), where the box lets a user mount one; the
//! export's own tests fill a fake disk everywhere.
//!
//! Every run renders on lavapipe (`--adapter cpu`) and decodes in
//! software (`--decoder software`), with libx264.

// Test helpers outside #[test] functions; panicking is the point here.
#![allow(clippy::unwrap_used)]

use std::ffi::{OsStr, OsString};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use spherecut_boundary::sphere_rig;
use spherecut_camera::insta360::known;
use spherecut_cli::contract::{
    self, FallbackInfo, Finishing, RenderAudio, RenderCheck, RenderDecode, RenderEvent,
    RenderProgress, RenderResult, RenderStages, RenderStart, Size, TimeRange,
};
use spherecut_core::FrameRate;
use spherecut_core::StopToken;
use spherecut_core::project::file::{self, head_hash};
use spherecut_core::project::{
    AnyKeys, AnyValue, Aspect, AudioChoice, Camera, Caps, Clip, ClipAudio, ClipId, Codec,
    EacLayout, EacPair, Ease, Edit, EncoderChoice, ExportSettings, Fingerprint, InOut, InitialView,
    Key, KeyId, Media, MediaId, MediaVideo, Orient, Orientation, Origin, Output, Project, Quality,
    Range, Source, Stabilize, StabilizeMode,
};
use spherecut_core::time::{Rational, Time};
use spherecut_core::video::VideoPlanes;
use spherecut_export::source::{Refusal, refusal};
use spherecut_media::backend::{
    FfmpegBackend, MediaBackend, NextFrame, SeekMode, SeekOutcome, VideoRequest,
};
use spherecut_media::camera::status_word;
use spherecut_media::hw::DEFAULT_RENDER_NODE;
use spherecut_media::probe::probe;
use spherecut_media::project::{camera_source, project_media};
use spherecut_render::compare::{Plane, psnr_plane, ssim_plane};
use spherecut_render::output::frame_views_at;
use spherecut_render::{
    AdapterChoice, Depth, Filter, Gpu, Image, LensFrame, Pixels, PlaneSource, SourceFrames,
    StillOptions, StillRenderer,
};
use spherecut_sphere::orient::Ypr;
use spherecut_sphere::perspective::Projection;
use spherecut_sphere::rig::{Status, Tune};
use spherecut_synth::Pattern;
use spherecut_synth::insv::{Field, InsvSpec, Records, write_insv};
use spherecut_synth::lens::{Motion, Turn, x5_like, x5_like_planted};
use spherecut_synth::media::{self as synth, Spec};
use spherecut_synth::project::{fixture_tune, stitch_fixture};
use spherecut_synth::rung;
use spherecut_testkit::control::must_fail;

#[allow(dead_code)]
mod insv;

// ---------------------------------------------------------------------
// Projects and runs

/// A test's own directory, removed with what it holds when dropped, so
/// also when the test fails.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("render-{}-{name}", std::process::id()));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        TempDir(d)
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// `frames` of the grid at 30 fps, 1024×512 equirect, written to `dir`.
fn clip(dir: &Path, name: &str, pattern: Pattern, frames: u32) -> PathBuf {
    synth::write(
        &Spec {
            name: name.into(),
            pattern,
            width: 1024,
            height: 512,
            frames,
            spherical: true,
            ..Spec::default()
        },
        dir,
    )
    .unwrap()
}

/// A project of `clip`, saved as `dir/p.spherecut`: the whole clip to a
/// 1920×1080 frame, the camera ahead, H.264 in software at the medium
/// preset, no audio.
fn project(dir: &Path, clip: &Path) -> PathBuf {
    let path = dir.join("p.spherecut");
    saved(media(clip), &path);
    path
}

/// `clip`'s media entry, its stream the first video stream and its
/// source equirect.
fn media(clip: &Path) -> Media {
    let dec = FfmpegBackend::new()
        .open_video(clip, &VideoRequest::default())
        .unwrap();
    let info = dec.info();
    Media {
        id: MediaId::NEW,
        path: clip.to_path_buf(),
        fingerprint: Fingerprint {
            bytes: std::fs::metadata(clip).unwrap().len(),
            head: head_hash(clip).unwrap(),
        },
        video: MediaVideo {
            stream: info.index as u32,
            width: info.size.0,
            height: info.size.1,
            rate: info.frame_rate().unwrap(),
            duration: info.duration.unwrap(),
        },
        source: Source::default(),
        caps: Caps::default(),
        stabilize: Stabilize::default(),
    }
}

/// An untitled project of `media` saved at `path`, with [`project`]'s
/// output and export.
fn saved(media: Media, path: &Path) {
    let view = InitialView {
        orientation: Orientation::IDENTITY,
        fov_deg: 90.0,
        projection: Projection::Rectilinear,
    };
    let mut p = Project::untitled(media, view).unwrap();
    let sequence = p.the_sequence().id;
    p.apply(&[
        Edit::SetOutput {
            sequence,
            output: Output::Flat {
                aspect: Aspect::Wide,
                short_side: 1080,
            },
        },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec: Codec::H264,
                quality: Quality::Medium,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
    ])
    .unwrap();
    file::save(&p, path).unwrap();
}

/// The command line of `spherecut render PROJECT -o OUT ARGS`, on
/// lavapipe and decoding in software unless `args` say otherwise.
fn render_args(project: &Path, out: &Path, args: &[&str]) -> Vec<OsString> {
    let mut all: Vec<OsString> = vec!["render".into(), project.into(), "-o".into(), out.into()];
    if !args.contains(&"--adapter") {
        all.extend(["--adapter".into(), "cpu".into()]);
    }
    if !args.contains(&"--decoder") {
        all.extend(["--decoder".into(), "software".into()]);
    }
    all.extend(args.iter().map(OsString::from));
    all
}

fn spherecut() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_spherecut"));
    cmd.env_remove("SPHERECUT_LOG")
        .env_remove("SPHERECUT_ADAPTER")
        .env_remove("SPHERECUT_DEBUG_PANIC")
        .env_remove(spherecut_export::source::switch::SKIP_LOCK_ENV);
    cmd
}

/// What a `render --json` run gave.
#[derive(Debug)]
struct Ran {
    status: Option<i32>,
    lines: Vec<Value>,
    stderr: String,
}

impl Ran {
    /// The run's document: its last line.
    fn last(&self) -> &Value {
        self.lines
            .last()
            .unwrap_or_else(|| panic!("{:?} and no lines: {}", self.status, self.stderr))
    }

    fn ok(&self) -> &Value {
        assert_eq!(self.status, Some(0), "{:?} / {}", self.lines, self.stderr);
        assert_eq!(self.last()["ok"], true);
        &self.last()["result"]
    }

    fn code(&self) -> &str {
        self.last()["error"]["code"].as_str().unwrap_or("")
    }

    /// A failure's one line, of exit status `status` and code `code`.
    fn failed(&self, status: i32, code: &str) -> &Value {
        assert_eq!(
            (self.status, self.code()),
            (Some(status), code),
            "{:?} / {}",
            self.lines,
            self.stderr
        );
        let v = self.last();
        assert_eq!(v["schema"], contract::RENDER);
        assert_eq!(v["ok"], false);
        assert!(v.get("result").is_none(), "{v}");
        &v["error"]
    }
}

/// Every line on stdout, each a whole JSON envelope.
fn lines(stdout: &[u8]) -> Vec<Value> {
    let text = std::str::from_utf8(stdout).unwrap();
    assert!(text.is_empty() || text.ends_with('\n'), "{text:?}");
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect()
}

fn run(project: &Path, out: &Path, args: &[&str]) -> Ran {
    let out = spherecut()
        .args(render_args(project, out, args))
        .output()
        .unwrap();
    Ran {
        status: out.status.code(),
        lines: lines(&out.stdout),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

/// The temporary files in `dir`: there must never be any after a run.
fn temp_files(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| spherecut_core::fs::is_temp_name(n))
        .collect()
}

/// The event each line names.
fn events(lines: &[Value]) -> Vec<&str> {
    lines
        .iter()
        .map(|l| l["result"]["event"].as_str().unwrap_or("error"))
        .collect()
}

// ---------------------------------------------------------------------
// The lines

#[test]
fn a_render_is_a_start_line_progress_lines_and_its_result() {
    let dir = TempDir::new("lines");
    let src = clip(&dir, "grid", Pattern::Grid, 30);
    let p = project(&dir, &src);
    let out = dir.join("out.mp4");
    let ran = run(&p, &out, &["--json", "--draft", "--range", "..12f"]);
    let result = ran.ok().clone();

    for l in &ran.lines {
        assert_eq!(l["schema"], contract::RENDER, "{l}");
        assert_eq!(l["ok"], true, "{l}");
        assert_eq!(l["warnings"], json!([]), "{l}");
    }
    let events = events(&ran.lines);
    assert_eq!(events.first(), Some(&"start"), "{events:?}");
    assert_eq!(events.last(), Some(&"result"), "{events:?}");
    assert!(
        events[1..events.len() - 1].iter().all(|e| *e == "progress"),
        "{events:?}"
    );

    // What it will do: half of 1920×1080 each side, rounded up to a
    // multiple of 8, and 12 frames of the sequence's 30 fps.
    let start = &ran.lines[0]["result"];
    assert_eq!(start["output"], out.to_str().unwrap());
    assert_eq!(start["project"], p.to_str().unwrap());
    assert_eq!(start["preset"], "flat-16x9-1080");
    assert_eq!(start["size"], json!({"width": 960, "height": 544}));
    assert_eq!(start["draft"], true);
    assert_eq!(start["frames"], 12);
    assert_eq!(
        (&start["codec"], &start["quality"], &start["encoder"]),
        (&json!("h264"), &json!("medium"), &json!("libx264"))
    );
    assert_eq!(
        (&start["audio"], &start["motion_blur"]),
        (&json!("none"), &json!(false))
    );
    assert!(start.get("fallback").is_none(), "{start}");
    assert_eq!(
        start["duration"],
        serde_json::to_value(FrameRate::FPS_30.frame_to_time(12).unwrap()).unwrap()
    );
    assert_eq!(
        start["range"]["start"],
        serde_json::to_value(Time::ZERO).unwrap()
    );
    assert_eq!(start["range"]["end"], start["duration"]);

    let mut done = 0;
    for l in &ran.lines[1..ran.lines.len() - 1] {
        let p = &l["result"];
        let now = p["frames_done"].as_u64().unwrap();
        assert!(now >= done && now <= 12, "{l}");
        assert_eq!(p["frames_total"], 12);
        done = now;
    }

    // What it did.
    assert_eq!(result["output"], out.to_str().unwrap());
    assert_eq!(result["frames"], 12);
    assert_eq!(result["size"], json!({"width": 960, "height": 544}));
    assert_eq!(
        (&result["draft"], &result["ten_bit"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(result["encoder"], "libx264");
    assert_eq!(result["decode"], json!({"path": "software"}));
    assert_eq!(result["audio"], Value::Null);
    assert_eq!(result["blur_capped"], 0);
    for stage in ["decode", "render", "readback", "encode", "finish"] {
        let busy = result["stages"][stage].as_f64().unwrap();
        assert!(busy > 0.0, "{stage}: {}", result["stages"]);
    }
    assert_eq!(result["bytes"], std::fs::metadata(&out).unwrap().len());
    let checks: Vec<&str> = result["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        checks,
        [
            "probe",
            "layout",
            "codec",
            "size",
            "frames",
            "duration",
            "rate",
            "color",
            "spherical",
            "audio",
            "ffmpeg_sphere",
            "ffmpeg_log"
        ]
    );

    // And the file is what it says.
    let dec = FfmpegBackend::new()
        .open_video(&out, &VideoRequest::default())
        .unwrap();
    assert_eq!(dec.info().size, (960, 544));
    assert_eq!(temp_files(&dir), Vec::<String>::new());

    // Without --json: a line on stderr says what is rendering, and one on
    // stdout what was written.
    let text_out = dir.join("text.mp4");
    let o = spherecut()
        .args(render_args(&p, &text_out, &["--draft", "--range", "..3f"]))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&o.stdout);
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains("rendering 3 frames at 960×544 in libx264 to "),
        "{stderr}"
    );
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    assert!(stdout.starts_with("wrote "), "{stdout}");
    assert!(text_out.exists());
}

/// `docs/cli-json.md` lists every field each line can have, the ones a
/// run leaves out included.
#[test]
fn the_document_lists_every_field_of_every_line() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli-json.md");
    let docs = std::fs::read_to_string(docs).unwrap();
    let section = docs
        .split("## `spherecut render")
        .nth(1)
        .and_then(|s| s.split("\n## ").next())
        .expect("docs/cli-json.md has a section for render");
    let tables: Vec<&str> = ["`start`:", "`progress`:", "`result`:"]
        .iter()
        .map(|t| {
            section
                .split(t)
                .nth(1)
                .and_then(|s| s.split("\n\n").nth(1))
                .unwrap_or_else(|| panic!("no table after {t}"))
        })
        .collect();

    let fallback = || {
        Some(FallbackInfo {
            from: "hevc_vaapi",
            code: "hw_failed",
            reason: "why".into(),
        })
    };
    let size = Size {
        width: 1,
        height: 1,
    };
    let rate = FrameRate::FPS_30;
    let lines = [
        RenderEvent::Start(RenderStart {
            output: "o".into(),
            project: "p".into(),
            preset: "flat-16x9-1080".into(),
            size,
            draft: false,
            rate,
            range: TimeRange {
                start: Time::ZERO,
                end: Time::ZERO,
            },
            frames: 0,
            duration: Time::ZERO,
            codec: "h264",
            quality: "high",
            encoder: "libx264",
            fallback: fallback(),
            audio: "none",
            motion_blur: false,
        }),
        RenderEvent::Progress(RenderProgress {
            frames_done: 0,
            frames_total: 0,
            fps: 0.0,
            elapsed: 0.0,
            eta: None,
            encoder: "libx264",
            fallback: fallback(),
            decode_fallback: fallback(),
            finishing: Some(Finishing {
                bytes_done: 0,
                bytes_total: 0,
            }),
        }),
        RenderEvent::Result(RenderResult {
            output: "o".into(),
            frames: 0,
            duration: Time::ZERO,
            size,
            draft: false,
            rate,
            codec: "h264",
            encoder: "libx264",
            fallback: fallback(),
            decode: RenderDecode {
                path: "software",
                fallback: fallback(),
            },
            ten_bit: false,
            audio: Some(RenderAudio {
                stream: 1,
                encoder: "aac",
                codec: "aac".into(),
                rate: 48_000,
                channels: 2,
                ambix: false,
                samples: 0,
            }),
            bytes: 0,
            blur_capped: 0,
            // Some, so the table's `stabilize` row is checked both ways;
            // at Off the key is left out (`skip_serializing_if`).
            stabilize: Some(Box::new(spherecut_media::motion::StabilizeInfo {
                mode: StabilizeMode::Lock,
                smoothing_s: 1.0,
                heading_offset_deg: 0.0,
                max_correction_deg: None,
                reference_s: 0.0,
                sync_offset_ms: 0.0,
                imu_time_s: None,
                frames_outside: 0,
                model: "X5",
                clock: spherecut_media::motion::ClockKind::Exposure,
            })),
            checks: vec![RenderCheck {
                name: "probe",
                found: "mp4".into(),
            }],
            stages: RenderStages {
                decode: 0.0,
                render: 0.0,
                readback: 0.0,
                encode: 0.0,
                finish: 0.0,
            },
            elapsed: 0.0,
        }),
    ];
    for (line, table) in lines.iter().zip(&tables) {
        let v = serde_json::to_value(line).unwrap();
        for key in v.as_object().unwrap().keys() {
            assert!(
                table.contains(&format!("| `{key}` |")),
                "docs/cli-json.md's table for {} has no row for {key}",
                v["event"]
            );
        }
        // And each row is a field.
        let rows = table
            .lines()
            .filter_map(|l| l.strip_prefix("| `"))
            .filter_map(|l| l.split('`').next());
        for row in rows {
            assert!(
                v.get(row).is_some(),
                "docs/cli-json.md lists {row} for {}, which has no such field",
                v["event"]
            );
        }
    }
}

// ---------------------------------------------------------------------
// Failures

#[test]
fn a_file_in_the_way_is_kept_unless_overwrite_is_given() {
    let dir = TempDir::new("overwrite");
    let src = clip(&dir, "grid", Pattern::Grid, 30);
    let p = project(&dir, &src);
    let out = dir.join("taken.mp4");
    std::fs::write(&out, b"mine").unwrap();
    let ran = run(&p, &out, &["--json", "--draft", "--range", "..3f"]);
    let e = ran.failed(1, "output_exists");
    assert_eq!(e["path"], out.to_str().unwrap());
    // Refused before any work: the only line.
    assert_eq!(ran.lines.len(), 1, "{:?}", ran.lines);
    assert_eq!(std::fs::read(&out).unwrap(), b"mine");

    let ran = run(
        &p,
        &out,
        &["--json", "--draft", "--range", "..3f", "--overwrite"],
    );
    assert_eq!(ran.ok()["frames"], 3);
    assert_eq!(&std::fs::read(&out).unwrap()[4..8], b"ftyp");
    assert_eq!(temp_files(&dir), Vec::<String>::new());
}

#[test]
fn a_project_that_does_not_load_or_whose_clip_is_offline_says_why() {
    let dir = TempDir::new("project");
    let out = dir.join("out.mp4");
    let missing = dir.join("none.spherecut");
    run(&missing, &out, &["--json"]).failed(1, "not_found");
    let garbage = dir.join("garbage.spherecut");
    std::fs::write(&garbage, b"\x00\x01 not a project").unwrap();
    run(&garbage, &out, &["--json"]).failed(1, "not_project");

    // The clip's file gone: offline, and the error names it.
    let src = clip(&dir, "gone", Pattern::Grid, 30);
    let p = project(&dir, &src);
    std::fs::remove_file(&src).unwrap();
    let ran = run(&p, &out, &["--json"]);
    let e = ran.failed(1, "media_offline");
    assert_eq!(e["path"], src.to_str().unwrap());

    // Another file in its place: exported anyway, with a warning.
    let other = clip(&dir, "other", Pattern::Seam, 30);
    std::fs::rename(&other, &src).unwrap();
    let ran = run(&p, &out, &["--json", "--draft", "--range", "..3f"]);
    ran.ok();
    let codes: Vec<&Value> = ran.last()["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| &w["code"])
        .collect();
    assert_eq!(codes, [&json!("media_changed")]);
    assert!(out.exists());
    assert_eq!(temp_files(&dir), Vec::<String>::new());
}

#[test]
fn a_range_without_frames_is_out_of_range_and_one_without_dots_is_usage() {
    let dir = TempDir::new("range");
    let src = clip(&dir, "grid", Pattern::Grid, 30);
    let p = project(&dir, &src);
    let out = dir.join("out.mp4");
    for range in ["0.5..2", "20f..10f", "30f..", "..31f"] {
        let ran = run(&p, &out, &["--json", "--range", range]);
        let e = ran.failed(1, "out_of_range");
        assert!(
            e["message"].as_str().unwrap().contains("--range"),
            "{range}: {e}"
        );
    }
    let ran = run(&p, &out, &["--json", "--range", "5"]);
    ran.failed(2, "usage");
    assert!(!out.exists());
}

/// Without `--range` a render takes the project's saved range (M5.9,
/// D130; the M5.9 review's second finding), as agents' `render` and the
/// window's Export do: a project of one clip takes its trim, whatever is
/// saved, with `saved_range_unused`; cut in two, it takes the saved In
/// to Out and says so in its words (the review's N2); `--range ..`
/// renders all of it; and a saved In past the end marks nothing, so the
/// render takes all of it, with `saved_range_unused`. Control: the one
/// clip's render isn't the saved pair's two frames.
#[test]
fn a_render_without_a_range_takes_the_saved_in_and_out() {
    let dir = TempDir::new("saved-range");
    let src = clip(&dir, "grid", Pattern::Grid, 6);
    let p = project(&dir, &src);
    let f = |n: i64| FrameRate::FPS_30.frame_to_time(n).unwrap();
    let change = |edits: &dyn Fn(&Project) -> Vec<Edit>| {
        let mut project = file::load(&p).unwrap();
        let edits = edits(&project);
        project.apply(&edits).unwrap();
        file::save(&project, &p).unwrap();
    };
    let mark = |range: InOut| {
        change(&|project: &Project| {
            vec![Edit::SetRange {
                sequence: project.the_sequence().id,
                range,
            }]
        });
    };
    let start_of = |ran: &Ran| ran.lines[0]["result"].clone();
    let time = |t: Time| serde_json::to_value(t).unwrap();
    let unused = |ran: &Ran| {
        ran.last()["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["code"] == "saved_range_unused")
    };
    let all = json!({"start": time(f(0)), "end": time(f(6))});

    // One clip: its trim.
    mark(InOut {
        start: Some(f(2)),
        end: Some(f(4)),
    });
    let one = dir.join("one.mp4");
    let ran = run(&p, &one, &["--json", "--draft"]);
    let frames = ran.ok()["frames"].clone();
    assert_eq!(frames, 6);
    must_fail("the one clip's render of the saved pair", frames == 2);
    assert_eq!(start_of(&ran)["range"], all);
    assert!(unused(&ran), "{:?}", ran.last());

    // Cut in two: the saved pair, said in words.
    change(&|project: &Project| {
        let v1 = project.the_sequence().tracks[0].id;
        spherecut_core::project::timeline::razor(project, f(3), &[v1])
            .unwrap()
            .edits
    });
    let out = dir.join("out.mp4");
    let human = spherecut()
        .args(render_args(&p, &out, &["--draft"]))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&human.stderr);
    assert_eq!(human.status.code(), Some(0), "{stderr}");
    assert!(
        stderr.contains("rendering 2 frames")
            && stderr.contains("the sequence's saved In to Out, 0.067 s to 0.133 s"),
        "{stderr}"
    );

    let whole = dir.join("all.mp4");
    let ran = run(&p, &whole, &["--json", "--draft", "--range", ".."]);
    assert_eq!(ran.ok()["frames"], 6);
    assert!(!unused(&ran));

    // An In alone past the end marks nothing: all of it, and why.
    mark(InOut {
        start: Some(f(20)),
        end: None,
    });
    let late = dir.join("late.mp4");
    let ran = run(&p, &late, &["--json", "--draft"]);
    assert_eq!(ran.ok()["frames"], 6);
    assert_eq!(start_of(&ran)["range"], all);
    assert!(unused(&ran), "{:?}", ran.last());
}

#[test]
fn va_api_alone_without_a_device_exits_3() {
    if Path::new(DEFAULT_RENDER_NODE).exists() {
        spherecut_testkit::not_run_here(format!(
            "all of it: {DEFAULT_RENDER_NODE} is there, and Tier 2 exports through it"
        ));
        return;
    }
    let dir = TempDir::new("vaapi");
    let src = clip(&dir, "grid", Pattern::Grid, 30);
    let p = project(&dir, &src);
    let out = dir.join("out.mp4");
    let ran = run(&p, &out, &["--json", "--encoder", "vaapi"]);
    let e = ran.failed(3, "no_encoder");
    assert!(
        e["message"].as_str().unwrap().contains("no render node"),
        "{e}"
    );
    // And auto goes on in software, saying why in the lines' fields.
    let ran = run(
        &p,
        &out,
        &["--json", "--encoder", "auto", "--draft", "--range", "..3f"],
    );
    let result = ran.ok();
    assert_eq!(result["encoder"], "libx264");
    let f = &ran.lines[0]["result"]["fallback"];
    assert_eq!(
        (&f["from"], &f["code"]),
        (&json!("h264_vaapi"), &json!("hw_unavailable"))
    );
    assert_eq!(&result["fallback"], f);
    assert_eq!(ran.last()["warnings"], json!([]));
}

#[test]
fn usage_errors_and_panics_are_render_envelopes() {
    let dir = TempDir::new("usage");
    // No -o.
    let o = spherecut()
        .args(["render", "p.spherecut", "--json"])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let usage = lines(&o.stdout);
    assert_eq!(usage.len(), 1, "{usage:?}");
    assert_eq!(usage[0]["schema"], contract::RENDER);
    assert_eq!(usage[0]["error"]["code"], "usage");

    if !cfg!(debug_assertions) {
        return;
    }
    let src = clip(&dir, "grid", Pattern::Grid, 30);
    let p = project(&dir, &src);
    let out = dir.join("out.mp4");
    for how in ["main", "thread"] {
        let o = spherecut()
            .args(render_args(&p, &out, &["--json", "--draft"]))
            .env("SPHERECUT_DEBUG_PANIC", how)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(1), "{how}");
        let lines = lines(&o.stdout);
        let v = lines.last().unwrap();
        assert_eq!(v["schema"], contract::RENDER, "{v}");
        assert_eq!(v["error"]["code"], "internal", "{v}");
        assert!(!out.exists());
    }
}

// ---------------------------------------------------------------------
// Ctrl+C and a full disk

#[test]
fn ctrl_c_cancels_the_render_and_leaves_nothing() {
    let dir = TempDir::new("sigint");
    let src = clip(&dir, "long", Pattern::Grid, 300);
    let p = project(&dir, &src);
    let out = dir.join("out.mp4");
    let mut child = spherecut()
        .args(render_args(&p, &out, &["--json"]))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    // Once a progress line says it is under way, and far from done.
    let mut seen = Vec::new();
    loop {
        let mut l = String::new();
        assert!(stdout.read_line(&mut l).unwrap() > 0, "ended: {seen:?}");
        let v: Value = serde_json::from_str(&l).unwrap();
        let event = v["result"]["event"].as_str().unwrap_or("").to_string();
        seen.push(v);
        if event == "progress" {
            break;
        }
        assert_eq!(event, "start", "{seen:?}");
    }
    let done = seen.last().unwrap()["result"]["frames_done"]
        .as_u64()
        .unwrap();
    assert!(done < 250, "{done} of 300 frames done in the first second");
    let kill = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let sent = Instant::now();
    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let o = child.wait_with_output().unwrap();
    let after = sent.elapsed();
    let stderr = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(4), "{rest} / {stderr}");
    let rest = lines(rest.as_bytes());
    let v = rest.last().unwrap();
    assert_eq!(v["schema"], contract::RENDER);
    assert_eq!(v["error"]["code"], "cancelled", "{v}");
    assert_eq!(v["error"]["message"], "interrupted: no file written");
    assert!(
        events(&rest[..rest.len() - 1])
            .iter()
            .all(|e| *e == "progress"),
        "{rest:?}"
    );
    // Within the plan's 2 s.
    assert!(
        after < Duration::from_secs(2),
        "stopped {after:?} after SIGINT"
    );
    assert!(!out.exists());
    assert_eq!(temp_files(&dir), Vec::<String>::new());
}

/// Whether this box lets a user mount a tmpfs of their own, in a user
/// and mount namespace (`unshare`), as Fedora and Arch do.
fn own_tmpfs(at: &Path) -> bool {
    Command::new("unshare")
        .args(["--user", "--map-root-user", "--mount", "sh", "-c"])
        .arg(r#"mount -t tmpfs -o size=1m tmpfs "$0""#)
        .arg(at)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn a_disk_that_fills_during_the_render_fails_it_and_leaves_nothing() {
    let dir = TempDir::new("full");
    let disk = dir.join("disk");
    std::fs::create_dir(&disk).unwrap();
    if !own_tmpfs(&disk) {
        spherecut_testkit::not_run_here(
            "all of it: no user may mount a tmpfs of their own; the export's tests fill a fake \
             disk instead",
        );
        return;
    }
    let src = clip(&dir, "long", Pattern::Grid, 300);
    let p = project(&dir, &src);
    let out = disk.join("out.mp4");
    // The tmpfs is the shell's, which lists what is left on it beside it
    // before it goes.
    let script = r#"mount -t tmpfs -o size=128m tmpfs "$0" || exit 90
"$@"
status=$?
ls -A "$0" > "$0.left"
exit $status"#;
    let mut child = Command::new("unshare")
        .args(["--user", "--map-root-user", "--mount", "sh", "-c", script])
        .arg(&disk)
        .arg(env!("CARGO_BIN_EXE_spherecut"))
        .args(render_args(&p, &out, &["--json"]))
        .env_remove("SPHERECUT_LOG")
        .env_remove("SPHERECUT_ADAPTER")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut seen = Vec::new();
    while !seen
        .last()
        .is_some_and(|l: &String| l.contains(r#""event":"progress""#))
    {
        let mut l = String::new();
        assert!(stdout.read_line(&mut l).unwrap() > 0, "ended: {seen:?}");
        assert!(!l.contains(r#""event":"result""#), "it finished: {seen:?}");
        seen.push(l);
    }

    // Part way, with frames in the file and past the free-space check,
    // something else fills the disk: through the shell's root, which
    // sees its tmpfs.
    let filler = PathBuf::from(format!("/proc/{}/root", child.id()))
        .join(disk.strip_prefix("/").unwrap())
        .join("filler");
    let mut f = std::fs::File::create(&filler).unwrap();
    let mib = vec![0u8; 1 << 20];
    let full = loop {
        if let Err(e) = f.write_all(&mib) {
            break e;
        }
    };
    assert_eq!(full.kind(), std::io::ErrorKind::StorageFull, "{full}");
    drop(f);

    let mut rest = String::new();
    stdout.read_to_string(&mut rest).unwrap();
    let o = child.wait_with_output().unwrap();
    let ran = Ran {
        status: o.status.code(),
        lines: lines(rest.as_bytes()),
        stderr: String::from_utf8_lossy(&o.stderr).into_owned(),
    };
    let e = ran.failed(1, "io_error");
    let message = e["message"].as_str().unwrap();
    eprintln!("the full disk, after {} lines: {message}", seen.len());
    assert!(message.contains("No space left on device"), "{message}");
    assert_eq!(e["path"], out.to_str().unwrap());
    let left = std::fs::read_to_string(dir.join("disk.left")).unwrap();
    assert_eq!(left.lines().collect::<Vec<_>>(), ["filler"]);
}

// ---------------------------------------------------------------------
// frame --project

/// `project`'s sequence panning right at 100° a second from yaw 0, 10°
/// down, at the high preset: each frame's view is 3.3° on from the
/// last, so neighbours differ.
fn panning(project: &Path) {
    let mut p = file::load(project).unwrap();
    let (sequence, clip) = (p.the_sequence().id, p.the_clip().id);
    let export = p.the_sequence().export;
    let key = |ms: i64| Key {
        id: KeyId::NEW,
        at: Time::seconds(Rational::new(ms, 1000).unwrap()),
        value: Orient::View(
            Orientation::from_ypr(Ypr::from_degrees(ms as f64 / 10.0, -10.0, 0.0)).unwrap(),
        ),
        ease: Ease::LINEAR,
        spin: 0,
    };
    p.apply(&[
        Edit::SetKeys {
            clip,
            keys: AnyKeys::Orientation(vec![key(0), key(400)]),
        },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                quality: Quality::High,
                ..export
            },
        },
    ])
    .unwrap();
    file::save(&p, project).unwrap();
}

/// What a `frame --json` run gave: its status and its one document.
fn frame(args: &[&OsStr]) -> (Option<i32>, Value) {
    let mut all: Vec<&OsStr> = vec!["frame".as_ref()];
    all.extend_from_slice(args);
    for (flag, value) in [("--adapter", "cpu"), ("--decoder", "software")] {
        if !args.contains(&flag.as_ref()) {
            all.extend([OsStr::new(flag), OsStr::new(value)]);
        }
    }
    all.push("--json".as_ref());
    let out = spherecut().args(&all).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let doc = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("{e}: {stdout:?} / {}", String::from_utf8_lossy(&out.stderr)));
    (out.status.code(), doc)
}

/// `frame --project P -o OUT ARGS`, which must write OUT: its result.
fn still_of(project: &Path, out: &Path, args: &[&str]) -> Value {
    let mut all: Vec<&OsStr> = vec![
        "--project".as_ref(),
        project.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
    ];
    all.extend(args.iter().map(OsStr::new));
    let (status, doc) = frame(&all);
    assert_eq!(status, Some(0), "{doc}");
    assert_eq!(doc["schema"], contract::FRAME);
    doc["result"].clone()
}

/// The luma of an 8-bit PNG as the export's YUV pass makes it from the
/// same display values (BT.709, limited range), in unit scale.
fn png_luma(path: &Path) -> (usize, usize, Vec<f64>) {
    let image = Image::from_png(&std::fs::read(path).unwrap()).unwrap();
    let Pixels::Rgb8(rgb) = &image.pixels else {
        panic!("an 8-bit PNG");
    };
    let luma = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| {
            let [r, g, b] = [c[0], c[1], c[2]].map(|v| f64::from(v) / 255.0);
            (16.0 + 219.0 * (0.2126 * r + 0.7152 * g + 0.0722 * b)) / 255.0
        })
        .collect();
    (image.width as usize, image.height as usize, luma)
}

/// The luma of every frame of the 8-bit `video`, in unit scale.
fn video_luma(video: &Path) -> Vec<(usize, usize, Vec<f64>)> {
    let mut dec = FfmpegBackend::new()
        .open_video(video, &VideoRequest::default())
        .unwrap();
    let stop = StopToken::never();
    let SeekOutcome::Frame { frame, .. } = dec.seek(Time::ZERO, SeekMode::Exact, &stop).unwrap()
    else {
        panic!("the seek stopped");
    };
    let mut frames = vec![frame];
    while let NextFrame::Frame(f) = dec.next_frame(&stop).unwrap() {
        frames.push(f);
    }
    frames
        .iter()
        .map(|f| {
            let p = f.plane(0).unwrap();
            let (w, h) = (p.width as usize, p.height as usize);
            let luma = (0..h)
                .flat_map(|y| p.bytes[y * p.stride..][..w].iter())
                .map(|&v| f64::from(v) / 255.0)
                .collect();
            (w, h, luma)
        })
        .collect()
}

/// PSNR and SSIM of `a` against `b`.
fn measure(a: &(usize, usize, Vec<f64>), b: &(usize, usize, Vec<f64>)) -> (f64, f64) {
    assert_eq!((a.0, a.1), (b.0, b.1));
    let (a, b) = (plane(a), plane(b));
    (psnr_plane(a, b).unwrap(), ssim_plane(a, b).unwrap())
}

fn plane(p: &(usize, usize, Vec<f64>)) -> Plane<'_> {
    Plane {
        width: p.0,
        height: p.1,
        data: &p.2,
    }
}

#[test]
fn frame_project_is_the_exports_frame_before_its_encode() {
    let dir = TempDir::new("still");
    let src = clip(&dir, "grid", Pattern::Grid, 12);
    let p = project(&dir, &src);
    panning(&p);
    let out = dir.join("out.mp4");
    run(&p, &out, &["--json"]).ok();
    let exported = video_luma(&out);
    assert_eq!(exported.len(), 12);

    let f7 = dir.join("f7.png");
    let r = still_of(&p, &f7, &["--frame", "7"]);
    assert_eq!(r["size"], json!({"width": 1920, "height": 1080}));
    let shown = serde_json::to_value(FrameRate::FPS_30.frame_to_time(7).unwrap()).unwrap();
    assert_eq!(
        r["sequence"],
        json!({
            "project": p.to_str().unwrap(),
            "frame": {"exact": shown["exact"], "seconds": shown["seconds"], "frame": 7},
            "output": "flat",
            "views": 1,
            "capped": false,
        })
    );
    assert_eq!(r["requested"]["frame"], 7);
    // The source frame at 7/30 s, the clip being untrimmed at 30 fps.
    assert_eq!(r["frame"]["time"]["frame"], 7);
    // The keyed view at 7/30 s: 23.33° right, its FOV the frame's.
    let view = &r["view"];
    assert!(
        (view["yaw"].as_f64().unwrap() - 70.0 / 3.0).abs() < 1e-5,
        "{view}"
    );
    assert!(
        (view["pitch"].as_f64().unwrap() + 10.0).abs() < 1e-5,
        "{view}"
    );
    assert_eq!(
        (&view["fov"], &view["projection"], &view["morph_to"]),
        (&json!(90.0), &json!("rectilinear"), &json!(null))
    );
    assert!(
        ["iso", "aniso"].contains(&r["filter"].as_str().unwrap()),
        "{r}"
    );

    // The parity sample: the still is the exported frame before its
    // encode, and the frame before isn't.
    let (psnr, ssim) = measure(&png_luma(&f7), &exported[7]);
    let f6 = dir.join("f6.png");
    still_of(&p, &f6, &["--frame", "6"]);
    let (control, _) = measure(&png_luma(&f6), &exported[7]);
    eprintln!("frame 7: {psnr:.2} dB, SSIM {ssim:.5}; frame 6 against it: {control:.2} dB");
    // Lavapipe and libx264 at the high preset measured 51.6 dB and
    // 0.9974; the frame before, 18.4 dB.
    assert!(
        psnr >= 48.5 && ssim >= 0.994,
        "{psnr:.2} dB, SSIM {ssim:.5}"
    );
    assert!(control < psnr - 12.0, "{control:.2} dB against {psnr:.2}");

    // --time is sequence time, and shows the frame on screen then.
    let t = dir.join("t.png");
    let r = still_of(&p, &t, &["--time", "0.25"]);
    assert_eq!(r["sequence"]["frame"]["frame"], 7);
    assert_eq!(r["requested"], json!({"exact": "1/4", "seconds": 0.25}));
    assert_eq!(std::fs::read(&t).unwrap(), std::fs::read(&f7).unwrap());

    // The line for people says which frame of what.
    let text = dir.join("text.png");
    let o = spherecut()
        .args([
            "frame",
            "--adapter",
            "cpu",
            "--decoder",
            "software",
            "--frame",
            "7",
        ])
        .arg("--project")
        .arg(&p)
        .arg("-o")
        .arg(&text)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let line = String::from_utf8(o.stdout).unwrap();
    let want = format!(
        "wrote {}: 1920×1080 rectilinear 90° at 0.233 s of {} (its frame 7; the source's at \
         0.233 s, frame 7, pts ",
        text.display(),
        p.display()
    );
    assert!(line.starts_with(&want), "{line}");

    // With motion blur, the frame's views over the shutter.
    let mut project = file::load(&p).unwrap();
    let sequence = project.the_sequence();
    let export = ExportSettings {
        motion_blur: true,
        ..sequence.export
    };
    let id = sequence.id;
    project
        .apply(&[Edit::SetExport {
            sequence: id,
            export,
        }])
        .unwrap();
    file::save(&project, &p).unwrap();
    let blurred = dir.join("blurred.png");
    let r = still_of(&p, &blurred, &["--frame", "7"]);
    let views = r["sequence"]["views"].as_u64().unwrap();
    assert!(views > 1, "{r}");
    assert_ne!(
        std::fs::read(&blurred).unwrap(),
        std::fs::read(&f7).unwrap()
    );
}

/// `look` on a project (a2-plan 9.4) shows the picture `frame --project`
/// makes of the same frame at the same size, pixel for pixel: a tile of
/// the output's size, at the render's frame 7, keyed view and all. The
/// trim starts at the clip's frame 2, so that is the clip's frame 9.
#[test]
fn look_on_a_project_is_frame_projects_picture() {
    let dir = TempDir::new("look-project");
    let src = clip(&dir, "grid", Pattern::Grid, 12);
    let p = project(&dir, &src);
    panning(&p);
    let mut trimmed = file::load(&p).unwrap();
    let clip_id = trimmed.the_clip().id;
    trimmed
        .apply(&[Edit::SetTrim {
            clip: clip_id,
            start: Some(Time::seconds(Rational::new(2, 30).unwrap())),
            end: None,
        }])
        .unwrap();
    file::save(&trimmed, &p).unwrap();
    let still = dir.join("f7.png");
    still_of(&p, &still, &["--frame", "7", "--decoder", "auto"]);
    let args = json!({"project": p, "times": ["7f"], "size": 1920, "format": "png",
                      "output": dir.join("look.png")});
    let out = Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .args([
            "call",
            "look",
            &args.to_string(),
            "--allow-write",
            "--write-root",
        ])
        .arg(&*dir)
        .env("SPHERECUT_ADAPTER", "cpu")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        out.status.code(),
        Some(0),
        "{stdout} / {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let doc: Value = serde_json::from_str(&stdout).unwrap();
    let tile = &doc["result"]["tiles"][0];
    assert_eq!(tile["time"]["frame"], 7, "{doc}");
    assert_eq!(tile["source"]["frame"], 9, "{doc}");
    let rect: Vec<u32> = tile["rect"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap() as u32)
        .collect();
    assert_eq!(rect[2..], [1920, 1080], "{doc}");
    let want = Image::from_png(&std::fs::read(&still).unwrap()).unwrap();
    let sheet = Image::from_png(&std::fs::read(dir.join("look.png")).unwrap()).unwrap();
    let (Pixels::Rgb8(want), Pixels::Rgb8(sheet_px)) = (&want.pixels, &sheet.pixels) else {
        panic!("8-bit PNGs");
    };
    let width = sheet.width as usize;
    let got: Vec<u8> = (0..1080)
        .flat_map(|y| {
            let start = ((rect[1] as usize + y) * width + rect[0] as usize) * 3;
            sheet_px[start..start + 1920 * 3].iter().copied()
        })
        .collect();
    let differ = got.iter().zip(want).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 0, "{differ} samples differ of {}", want.len());
}

#[test]
fn frame_project_takes_the_view_from_the_project_and_no_frame_past_its_end() {
    let dir = TempDir::new("still-flags");
    let src = clip(&dir, "grid", Pattern::Grid, 12);
    let p = project(&dir, &src);
    let png = dir.join("x.png");
    let with = |args: &[&str]| {
        let mut all: Vec<&OsStr> = vec!["-o".as_ref(), png.as_os_str()];
        all.extend(args.iter().map(OsStr::new));
        frame(&all)
    };
    let failed = |(status, doc): (Option<i32>, Value), want: (i32, &str)| {
        assert_eq!(
            (status, doc["error"]["code"].as_str()),
            (Some(want.0), Some(want.1)),
            "{doc}"
        );
        assert_eq!(doc["schema"], contract::FRAME, "{doc}");
        doc["error"]["message"].as_str().unwrap().to_string()
    };
    let project = p.to_str().unwrap();
    let file = src.to_str().unwrap();
    // The view is the project's, and so is the file.
    for flags in [
        &["--project", project, file][..],
        &["--project", project, "--yaw", "10"],
        &["--project", project, "--size", "64x64"],
        &["--project", project, "--filter", "aniso"],
        &["--project", project, "--reference"],
        &[],
    ] {
        failed(with(flags), (2, "usage"));
    }
    // Twelve frames: 0 to 11, and the last ends at 0.4 s.
    let m = failed(
        with(&["--project", project, "--frame", "12"]),
        (1, "out_of_range"),
    );
    assert_eq!(m, "no frame 12: the sequence's frames are 0 to 11");
    let m = failed(
        with(&["--project", project, "--time", "0.4"]),
        (1, "out_of_range"),
    );
    assert_eq!(
        m,
        "no frame at 0.4 s: the sequence runs from 0 to 0.4 s (its last frame starts at 0.367 s)"
    );
    // An offline clip, as render says.
    std::fs::remove_file(&src).unwrap();
    failed(with(&["--project", project]), (1, "media_offline"));
    assert!(!png.exists());
    assert_eq!(temp_files(&dir), Vec::<String>::new());
}

// ---------------------------------------------------------------------
// A camera's two lenses, and a project's folder (M3.9)

/// A project of the camera file `master` saved as `dir/{name}`, its media
/// as `project create` makes it: `project_media` of the first lens's
/// stream, its source `camera_source`'s, with [`project`]'s settings.
fn camera_project(dir: &Path, master: &Path, name: &str) -> PathBuf {
    let report = probe(master).unwrap();
    let request = VideoRequest {
        stream: report.camera_file.lenses.as_ref().map(|l| l.tracks[0]),
        ..VideoRequest::default()
    };
    let info = FfmpegBackend::new()
        .open_video(master, &request)
        .unwrap()
        .info()
        .clone();
    let source = spherecut_media::Source::path(master);
    let mut m = project_media(source, master, &info).unwrap();
    let d = camera_source(source, &report).unwrap().unwrap();
    m.source = Source::DualFisheye(Box::new(d));
    let path = dir.join(name);
    saved(m, &path);
    path
}

/// `frame --project P -o OUT` and what it gave.
fn frame_of(project: &Path, out: &Path) -> (Option<i32>, Value) {
    frame(&[
        "--project".as_ref(),
        project.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
    ])
}

/// A short render: half size, the first frame.
const SHORT: &[&str] = &["--json", "--draft", "--range", "..1f"];

/// The project at `p` with its media's stored evidence rewritten from
/// `from` to `to`, as a project made under an older table holds it.
fn rewrite_evidence(p: &Path, from: &str, to: &str) {
    let text = std::fs::read_to_string(p).unwrap();
    let was = format!("\"evidence\": \"{from}\"");
    assert_eq!(text.matches(&was).count(), 1, "{text}");
    std::fs::write(p, text.replace(&was, &format!("\"evidence\": \"{to}\""))).unwrap();
}

/// A project whose stored geometry the table has since superseded gets a
/// `warnings` entry from `render` (M3 plan 11.4), which renders it
/// stitched; `frame --project`'s too. The
/// table's provisional entry is "a different guess", never a newer one:
/// the table keeps no order, and a project made under a later table reads
/// so in an older build too (the M3.9 review's N4). Controls: the project
/// as made has none, and its warning held to the project's evidence as
/// the table's.
#[test]
fn render_warns_of_a_superseded_geometry() {
    let began = Instant::now();
    let dir = TempDir::new("superseded");
    let master = insv::master(&dir, insv::MASTER, None).path;
    let p = camera_project(&dir, &master, "cam.spherecut");
    // Each run writes an output of its own.
    let runs = std::cell::Cell::new(0);
    let outputs = || {
        runs.set(runs.get() + 1);
        let n = runs.get();
        (
            dir.join(format!("out{n}.mp4")),
            dir.join(format!("still{n}.png")),
        )
    };
    // Render's and frame's provisional_geometry warning, the same in
    // both, or the warnings they gave; both render.
    let warned = |p: &Path| -> Result<String, String> {
        let (out, png) = outputs();
        let ran = run(p, &out, SHORT);
        ran.ok();
        let (status, still) = frame_of(p, &png);
        assert_eq!(status, Some(0), "{still}");
        assert!(out.exists() && png.exists());
        let theirs = |doc: &Value| -> Vec<Value> {
            doc["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|w| w["code"] == "provisional_geometry")
                .cloned()
                .collect()
        };
        match (&theirs(ran.last())[..], &theirs(&still)[..]) {
            ([w], [v]) if w == v => Ok(w["message"].as_str().unwrap().to_string()),
            _ => Err(format!(
                "{} / {}",
                ran.last()["warnings"],
                still["warnings"]
            )),
        }
    };
    must_fail("the project as made", warned(&p));

    // The evidence of the X5's row, as M3.6's fit left it.
    let table = "On stand-in clips, a wall and a turn: the lenses stitch; the lens order is \
                 indistinguishable at the seam; the V6 reading, the lens angles, V3 or V6, the \
                 translation and up and down are open. Provisional until takes 14 and 15. \
                 docs/research/m3/fit-clip8.md";
    rewrite_evidence(&p, table, "an older guess");
    let m = warned(&p).unwrap();
    // The warning names the file and the table's evidence `theirs` as a
    // different guess, never a newer one, and not the project's `ours`.
    let names = |theirs: &str, ours: &str| {
        m.contains(master.to_str().unwrap())
            && m.contains("provisional")
            && m.contains(&format!("a different guess ({theirs})"))
            && !m.contains("newer")
            && !m.contains(ours)
    };
    assert!(names(table, "an older guess"), "{m}");
    assert_eq!(temp_files(&dir), Vec::<String>::new());
    eprintln!("{m}\nin {:.3} s", began.elapsed().as_secs_f64());
    must_fail(
        "the project's evidence held as the table's",
        names("an older guess", table),
    );
}

/// F031's CLI half: a project saved in a real folder with its media
/// recorded as `../clip.mp4`, opened through a link to that folder, finds
/// and exports its media. Control: a project whose media sits where the
/// lexical rule would look, beside the link's parent, is `media_offline`.
#[test]
fn a_project_in_a_linked_folder_renders_its_media() {
    let began = Instant::now();
    let tmp = TempDir::new("linked");
    // Where the target folder is reached through a link, its real path,
    // so that `other/link` is the only link on the way and the paths
    // asserted below are the ones the kernel finds on any host.
    let dir = std::fs::canonicalize(&*tmp).unwrap();
    let real = dir.join("real");
    let other = dir.join("other");
    std::fs::create_dir_all(real.join("proj")).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let src = clip(&real, "clip", Pattern::Grid, 2);
    saved(media(&src), &real.join("proj/p.spherecut"));
    let text = std::fs::read_to_string(real.join("proj/p.spherecut")).unwrap();
    assert!(text.contains("\"../clip.mp4\""), "{text}");
    std::os::unix::fs::symlink(real.join("proj"), other.join("link")).unwrap();
    let p = other.join("link/p.spherecut");
    let out = dir.join("out.mp4");
    let renders = || -> Result<(), Value> {
        let ran = run(&p, &out, SHORT);
        match ran.status {
            Some(0) => Ok(()),
            _ => Err(ran.last()["error"].clone()),
        }
    };
    renders().unwrap();
    assert!(out.exists());
    std::fs::remove_file(&out).unwrap();

    std::fs::rename(&src, other.join("clip.mp4")).unwrap();
    let e = must_fail("the media beside the link's parent", renders());
    assert_eq!(e["code"], "media_offline", "{e}");
    assert_eq!(e["path"], src.to_str().unwrap(), "{e}");
    assert!(!out.exists());
    eprintln!("in {:.3} s", began.elapsed().as_secs_f64());
}

// ---------------------------------------------------------------------
// A project's pair (M3 plan 12 and 14)

/// An EAC pair's project of the clip `src`, which render would otherwise
/// export as an equirect, saved as `dir/eac.spherecut`. The layout is
/// the MAX's (docs/formats/gopro.md).
fn eac_project(dir: &Path, src: &Path) -> PathBuf {
    let eac = dir.join("eac.spherecut");
    let mut m = media(src);
    m.source = Source::EacPair(Box::new(EacPair {
        camera: Camera::default(),
        tracks: [0, 1],
        layout: EacLayout {
            overlap: 32,
            pre: 1408,
            post: 1376,
            size: [4096, 1344],
        },
    }));
    saved(m, &eac);
    eac
}

/// What `render` and `frame --project` said of one project: render's
/// run, and frame's status and document.
type Both = (Ran, (Option<i32>, Value));

/// `render` (a short one, to `out`) and `frame --project` (to `png`) of
/// the project at `p`.
fn both(p: &Path, out: &Path, png: &Path) -> Both {
    (run(p, out, SHORT), frame_of(p, png))
}

/// Whether both refused the project with `code` in exactly `words`, its
/// path field `media`, exit 1, render with its one line.
fn both_refused(
    (ran, (status, still)): &Both,
    code: &str,
    words: &str,
    media: &Path,
) -> Result<(), String> {
    let e = &ran.last()["error"];
    let render = ran.status == Some(1)
        && ran.code() == code
        && ran.lines.len() == 1
        && ran.last()["schema"] == contract::RENDER
        && e["message"] == words
        && e["path"] == media.to_str().unwrap();
    let f = &still["error"];
    let frame = *status == Some(1)
        && f["code"] == code
        && still["schema"] == contract::FRAME
        && f["message"] == words
        && f["path"] == media.to_str().unwrap();
    match (render, frame) {
        (true, true) => Ok(()),
        _ => Err(format!(
            "render: {:?} {:?}; frame: {status:?} {still}",
            ran.status, ran.lines
        )),
    }
}

/// The clip's media of the project at `p`, as it loads.
fn clip_media(p: &Path) -> Media {
    let project = file::load(p).unwrap();
    project
        .media_by_id(project.the_clip().media)
        .unwrap()
        .clone()
}

/// `spherecut render` and `frame --project` of a dual-fisheye project
/// render it stitched (M3 plan 12, 14): the camera's project renders,
/// exit 0, a file whose checks pass, and frame writes a stitched PNG
/// with its `stitch`. An EAC pair's project is still refused `not_yet`
/// until M3.18 (Q1) in the export's words (`Refusal::EacPair`), naming
/// the media by path, with no flag of frame's in its words, writing
/// nothing. Controls: the EAC refusal's check given the camera project's
/// two answers; frame's refusal held to another file's path; M3.9's
/// fisheye words held to no flag; and the equirect project, which
/// renders.
#[test]
fn a_dual_fisheye_project_renders_stitched_in_render_and_frame() {
    let began = Instant::now();
    let dir = TempDir::new("stitched");
    let master = insv::master(&dir, insv::MASTER, None).path;
    let cam = camera_project(&dir, &master, "cam.spherecut");
    let src = clip(&dir, "grid", Pattern::Grid, 2);
    let eac = eac_project(&dir, &src);
    let (out, png) = (dir.join("out.mp4"), dir.join("still.png"));

    // The EAC pair's refusal, in the export's words.
    let words = Refusal::EacPair.message(&src);
    assert!(words.contains("M3.18"), "{words}");
    let no_flag = |said: &str| -> Result<(), String> {
        match ["--reference", "--equirect"]
            .iter()
            .find(|f| said.contains(*f))
        {
            None => Ok(()),
            Some(f) => Err(format!("{f} in {said:?}")),
        }
    };
    let refused = both(&eac, &out, &png);
    both_refused(&refused, "not_yet", &words, &src).unwrap();
    no_flag(&words).unwrap();
    assert!(!out.exists() && !png.exists());
    assert_eq!(temp_files(&dir), Vec::<String>::new());
    must_fail(
        "frame's refusal held to another file's path",
        both_refused(&refused, "not_yet", &words, &master),
    );
    // M3.9's advice for a fisheye pair, which `--reference` stitched.
    must_fail(
        "M3.9's fisheye advice held to no flag",
        no_flag("frame the file itself with --reference to see it stitched"),
    );

    // The camera's project renders, stitched.
    let rendered = both(&cam, &out, &png);
    must_fail(
        "the EAC refusal's check of the camera's project",
        both_refused(&rendered, "not_yet", &words, &master),
    );
    let (ran, (status, still)) = &rendered;
    let result = ran.ok();
    assert!(
        result["checks"].as_array().is_some_and(|c| !c.is_empty()),
        "{result}"
    );
    assert!(out.exists());
    assert_eq!(*status, Some(0), "{still}");
    let stitch = &still["result"]["stitch"];
    assert!(stitch.is_object(), "{still}");
    assert_eq!(
        stitch["lenses"].as_array().map(Vec::len),
        Some(2),
        "{stitch}"
    );
    assert!(png.exists());
    eprintln!(
        "a_dual_fisheye_project_renders_stitched_in_render_and_frame: {:.3} s; frame's stitch \
         {stitch}",
        began.elapsed().as_secs_f64()
    );

    // The equirect project renders and frames.
    std::fs::remove_file(&out).unwrap();
    std::fs::remove_file(&png).unwrap();
    let flat = project(&dir, &src);
    must_fail(
        "the equirect project",
        both_refused(&both(&flat, &out, &png), "not_yet", &words, &src),
    );
    assert!(out.exists() && png.exists());
    eprintln!("with the controls, {:.3} s", began.elapsed().as_secs_f64());
}

/// `frame --project` of 11.5's fixture's Fixed project, its first key
/// turned 90° in yaw onto a side seam (the initial view sees one lens),
/// stitches with the project's numbers (M3 plan 12): its `stitch` holds
/// the project's geometry (status and evidence read from the fixture's
/// source), the source's calibration hash, distance 1.5 m (1/q of
/// `fixture_tune()`), and the lenses in the source's tracks order; and,
/// since `stitch` can't show lens B's 0.3° or the 3° feather, its PNG is
/// within 1 LSB on every channel of the still renderer's picture of the
/// reference rig (`sphere_rig` of synth's truth under `fixture_tune()`
/// and the fixture's front track and sides) with the Fixed gains, at
/// frame's view and size. The fixture's front track is 0 and its tracks
/// the trailer's, which a renderer that ignores them gives too, so the
/// front track and the tracks as places are held by the project with
/// its source's tracks [1, 0] and its media's video stream 1 (the M3.11
/// review's R12), at front track 1 and at front track 0: its `stitch`
/// names streams 1 then 0, and its PNG is within 1 LSB of the reference
/// rig at that front track with lens k decoded from `tracks[k]`.
/// Controls: frame of the fixture's master file itself at the project's
/// frame's view, size, filter and time, read from its result, which
/// stitches by the trailer's tracks, front track 0, the table's geometry
/// and the default tune, given both checks; and for each [1, 0] project,
/// the reference at the other front track, and with the lenses in the
/// trailer's order (at front track 0, the trailer's source's picture).
#[test]
fn frame_of_a_pair_project_stitches_with_the_projects_numbers() {
    let began = Instant::now();
    let dir = TempDir::new("numbers");
    let f = stitch_fixture(&dir.join("fixture")).unwrap();
    let mut fixed = f.fixed.clone();
    let mut history = f.fixed_history.clone();
    let first = fixed
        .the_clip()
        .view
        .orientation
        .keys
        .first()
        .expect("a key")
        .clone();
    let Orient::View(o) = first.value else {
        panic!("the first key is an aim");
    };
    let y = o.ypr();
    let turned = Orientation::from_ypr(Ypr::new(
        y.yaw + std::f64::consts::FRAC_PI_2,
        y.pitch,
        y.roll,
    ))
    .unwrap();
    history
        .record(
            &mut fixed,
            "The test's turn",
            Origin::User,
            &[Edit::SetKey {
                key: first.id,
                at: None,
                value: Some(AnyValue::Orientation(Orient::View(turned))),
                ease: None,
                spin: None,
            }],
        )
        .unwrap();
    let p = dir.join("fixed.spherecut");
    file::save(&fixed, &p).unwrap();
    let wrote = began.elapsed().as_secs_f64();
    let Source::DualFisheye(source) = &clip_media(&p).source else {
        panic!("not the fixture's pair");
    };

    let png = dir.join("project.png");
    let (status, doc) = frame(&[
        "--project".as_ref(),
        p.as_os_str(),
        "-o".as_ref(),
        png.as_os_str(),
    ]);
    assert_eq!(status, Some(0), "{doc}");
    let result = &doc["result"];
    eprintln!("frame --project's stitch: {}", result["stitch"]);

    // The project's numbers in `stitch`.
    let numbers = |result: &Value| -> Result<(), String> {
        let stitch = &result["stitch"];
        let lenses: Vec<Value> = (0..2)
            .map(|t| {
                json!({
                    "track": t,
                    "stream": source.tracks[t],
                    "pts": stitch["lenses"][t]["pts"],
                })
            })
            .collect();
        let distance = 1.0 / fixture_tune().q_per_m;
        let ours = stitch["geometry"]["status"] == status_word(source.geometry.status)
            && stitch["geometry"]["evidence"] == source.geometry.evidence.as_str()
            && stitch["calibration"] == source.calibration.hash.as_str()
            && stitch["distance_m"]
                .as_f64()
                .is_some_and(|d| (d - distance).abs() < 1e-9)
            && stitch["lenses"] == json!(lenses);
        match ours {
            true => Ok(()),
            false => Err(format!("{stitch}")),
        }
    };
    numbers(result).unwrap();
    assert_eq!(source.geometry.status, Status::User);
    assert!((1.0 / fixture_tune().q_per_m - 1.5).abs() < 1e-9);

    // The test's own picture of the frame: the reference rig, the Fixed
    // gains, both lenses' first frames decoded in software, at the
    // frame's view and size, with the filter frame names.
    let size = (
        result["size"]["width"].as_u64().unwrap() as u32,
        result["size"]["height"].as_u64().unwrap() as u32,
    );
    let filter = match result["filter"].as_str() {
        Some("aniso") => Filter::Anisotropic,
        Some("iso") => Filter::Isotropic,
        other => panic!("filter {other:?}"),
    };
    let master = f.files.master.as_path();
    let tracks = probe(master)
        .unwrap()
        .camera_file
        .lenses
        .expect("the file's lenses")
        .tracks;
    let clip = fixed.the_clip();
    let frames = tracks.map(|t| {
        let request = VideoRequest {
            stream: Some(t),
            ..VideoRequest::default()
        };
        let mut d = FfmpegBackend::new().open_video(master, &request).unwrap();
        match d.next_frame(&StopToken::never()).unwrap() {
            NextFrame::Frame(frame) => {
                assert_eq!(frame.time, clip.source.start, "track {t}'s first frame");
                frame
            }
            _ => panic!("track {t} has no frame"),
        }
    });
    let sequence = fixed.the_sequence();
    let views = frame_views_at(
        &clip.view,
        fixed.targets(),
        &sequence.output,
        size,
        clip.source.start.to_secs_f64(),
        sequence.rate.frame_duration().to_secs_f64(),
        sequence.export.motion_blur,
    );
    let gpu = Gpu::headless(&AdapterChoice::Cpu).unwrap();
    let camera = rung::camera();
    // The reference rig at `front_track`, lens k decoded from the
    // trailer's track `order[k]`.
    let picture = |tune: &Tune, front_track: u8, order: [usize; 2]| -> Vec<u8> {
        let rig = sphere_rig(&camera.cal, &f.spec.calib, tune, front_track, f.sides).unwrap();
        let source = SourceFrames::Pair {
            lenses: order.map(|k| LensFrame {
                frame: frames[k].as_ref(),
                from: PlaneSource::Bytes,
            }),
            rig: &rig,
            gains: f.fixed_gains.at(frames[0].time),
        };
        let opts = StillOptions {
            filter,
            depth: Depth::Eight,
            ..StillOptions::default()
        };
        let image = StillRenderer::new(&gpu)
            .render_blurred(&gpu, source, &views.views, views.size, &opts)
            .unwrap();
        match image.pixels {
            Pixels::Rgb8(p) => p,
            other => panic!("not 8-bit: {other:?}"),
        }
    };
    let want = picture(&fixture_tune(), f.front_track, [0, 1]);
    let within_of = |png: &Path, want: &[u8]| -> Result<u8, String> {
        let image = Image::from_png(&std::fs::read(png).unwrap()).unwrap();
        let Pixels::Rgb8(shown) = &image.pixels else {
            return Err("not an 8-bit PNG".into());
        };
        if shown.len() != want.len() {
            return Err(format!("{} bytes beside {}", shown.len(), want.len()));
        }
        match shown
            .iter()
            .zip(want)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0)
        {
            d if d <= 1 => Ok(d),
            d => Err(format!("{d} LSB apart")),
        }
    };
    let within = |png: &Path| within_of(png, &want);
    let largest = within(&png).unwrap();
    eprintln!("frame --project's PNG and the reference: at most {largest} LSB apart");

    // Control: the master file itself at the project's frame's view,
    // size, filter and time, as its result gives them.
    let view = &result["view"];
    let number = |v: &Value| v.as_f64().unwrap().to_string();
    let file_png = dir.join("file.png");
    let args: Vec<OsString> = vec![
        master.into(),
        "-o".into(),
        file_png.clone().into(),
        "--yaw".into(),
        number(&view["yaw"]).into(),
        "--pitch".into(),
        number(&view["pitch"]).into(),
        "--roll".into(),
        number(&view["roll"]).into(),
        "--fov".into(),
        number(&view["fov"]).into(),
        "--projection".into(),
        view["projection"].as_str().unwrap().into(),
        "--size".into(),
        format!("{}x{}", size.0, size.1).into(),
        "--filter".into(),
        result["filter"].as_str().unwrap().into(),
        "--time".into(),
        result["frame"]["time"]["exact"].as_str().unwrap().into(),
    ];
    let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
    let (status, theirs) = frame(&args);
    assert_eq!(status, Some(0), "{theirs}");
    eprintln!("frame of the file's stitch: {}", theirs["result"]["stitch"]);
    must_fail("the file's own numbers", numbers(&theirs["result"]));
    must_fail("the file's own picture", within(&file_png));

    // The front track and the tracks as places: the project with its
    // source's tracks [1, 0] and its media's video stream 1, as a file
    // holds it, at front track 1 and at front track 0.
    assert_eq!(
        (f.front_track, source.tracks.map(|t| t as usize)),
        (0, tracks)
    );
    let tracks = source.tracks;
    let text = std::fs::read_to_string(&p).unwrap();
    for front in [1u8, 0] {
        let mut doc: Value = serde_json::from_str(&text).unwrap();
        let m = &mut doc["project"]["media"][0];
        m["video"]["stream"] = json!(tracks[1]);
        m["source"]["tracks"] = json!([tracks[1], tracks[0]]);
        m["source"]["front_track"] = json!(front);
        let swapped = dir.join(format!("front-{front}.spherecut"));
        std::fs::write(&swapped, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
        let Source::DualFisheye(other) = &clip_media(&swapped).source else {
            panic!("not the fixture's pair");
        };
        assert_eq!(
            (other.tracks, other.front_track),
            ([tracks[1], tracks[0]], front)
        );
        let swapped_png = dir.join(format!("front-{front}.png"));
        let (status, doc) = frame(&[
            "--project".as_ref(),
            swapped.as_os_str(),
            "-o".as_ref(),
            swapped_png.as_os_str(),
        ]);
        assert_eq!(status, Some(0), "{doc}");
        let streams: Vec<&Value> = (0..2)
            .map(|k| &doc["result"]["stitch"]["lenses"][k]["stream"])
            .collect();
        assert_eq!(streams, [&json!(tracks[1]), &json!(tracks[0])], "{doc}");
        let ours = picture(&fixture_tune(), front, [1, 0]);
        let largest = within_of(&swapped_png, &ours).unwrap();
        let other_front = must_fail(
            "the reference at the other front track",
            within_of(&swapped_png, &picture(&fixture_tune(), 1 - front, [1, 0])),
        );
        let trailer_order = must_fail(
            "the reference with the lenses in the trailer's order",
            within_of(&swapped_png, &picture(&fixture_tune(), front, [0, 1])),
        );
        eprintln!(
            "tracks [1, 0] at front track {front}: at most {largest} LSB from the reference; \
             the other front track {other_front}, the trailer's order {trailer_order}"
        );
    }
    eprintln!(
        "frame_of_a_pair_project_stitches_with_the_projects_numbers: {:.3} s, the fixture \
         written in {wrote:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// An equirect source of a camera's pair is refused by name (Q2): a
/// project whose media is `Source::Equirect {}` over the camera's file,
/// as a schema 1 file or a file with no calibration holds it. render and
/// frame --project exit 1 with `not_equirect`, in
/// `spherecut_export::source::refusal`'s words on the test's own probe of
/// the file (`Refusal::EquirectOfPair`), the path field the media, writing
/// nothing. Control: an equirect project of a one-picture clip, which
/// renders and frames, given the same check.
#[test]
fn an_equirect_project_of_a_cameras_pair_is_refused_by_name_in_render_and_frame() {
    let began = Instant::now();
    let dir = TempDir::new("equirect-of-pair");
    let master = insv::master(&dir, insv::MASTER, None).path;
    let p = dir.join("cam.spherecut");
    saved(media(&master), &p);
    let m = clip_media(&p);
    assert_eq!(m.source, Source::Equirect {});
    let r = refusal(&m, &probe(&master).unwrap()).expect("a refusal");
    assert!(matches!(r, Refusal::EquirectOfPair { lenses: 2 }), "{r:?}");
    let words = r.message(&master);
    let (out, png) = (dir.join("out.mp4"), dir.join("still.png"));
    both_refused(&both(&p, &out, &png), "not_equirect", &words, &master).unwrap();
    assert!(!out.exists() && !png.exists());
    assert_eq!(temp_files(&dir), Vec::<String>::new());
    eprintln!("{words}");

    let src = clip(&dir, "grid", Pattern::Grid, 2);
    let flat = project(&dir, &src);
    must_fail(
        "a one-picture clip's project",
        both_refused(&both(&flat, &out, &png), "not_equirect", &words, &master),
    );
    assert!(out.exists() && png.exists());
    eprintln!(
        "an_equirect_project_of_a_cameras_pair_is_refused_by_name_in_render_and_frame: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// A camera the table refuses is refused by name in the table's words
/// (Q2): the camera's file with field 2 of the table's refusing row,
/// made a dual-fisheye project as `camera_project` makes one. render and
/// frame --project exit 1 with `not_equirect`, each message
/// `spherecut_export::source::refusal`'s `Refusal::message` of the media's
/// path on the test's own probe of the file, holding the words the
/// probe's report holds (`camera_file.table_refusal`), read and never
/// typed; nothing is written. Control: the same check on the X5's own
/// file's project, which renders.
#[test]
fn a_refused_cameras_project_is_refused_in_the_tables_words_in_render_and_frame() {
    let began = Instant::now();
    let dir = TempDir::new("refused-camera");
    let mut records = insv::records();
    let named = records.metadata.iter_mut().find(|f| f.number == 2).unwrap();
    *named = Field::string(2, known::REFUSED_FIELD_2);
    let refused_dir = dir.join("refused");
    std::fs::create_dir_all(&refused_dir).unwrap();
    let refused_file = insv::master_with(&refused_dir, insv::MASTER, &records, None).path;
    let p = camera_project(&dir, &refused_file, "refused.spherecut");
    let report = probe(&refused_file).unwrap();
    let why = report
        .camera_file
        .table_refusal
        .clone()
        .expect("the table refuses the camera");
    let m = clip_media(&p);
    assert!(matches!(m.source, Source::DualFisheye(_)), "{:?}", m.source);
    let words = refusal(&m, &report)
        .expect("a refusal")
        .message(&refused_file);
    assert!(words.contains(&why), "{words}");
    let (out, png) = (dir.join("out.mp4"), dir.join("still.png"));
    both_refused(&both(&p, &out, &png), "not_equirect", &words, &refused_file).unwrap();
    assert!(!out.exists() && !png.exists());
    assert_eq!(temp_files(&dir), Vec::<String>::new());
    eprintln!("{words}");

    let master = insv::master(&dir, insv::MASTER, None).path;
    let x5 = camera_project(&dir, &master, "x5.spherecut");
    must_fail(
        "the X5's own file's project",
        both_refused(
            &both(&x5, &out, &png),
            "not_equirect",
            &words,
            &refused_file,
        ),
    );
    assert!(out.exists() && png.exists());
    eprintln!(
        "a_refused_cameras_project_is_refused_in_the_tables_words_in_render_and_frame: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// A camera's pair the frame lock refuses is refused by the lock's field
/// before anything renders (M3.11 fix R1; Q5): the camera's file with
/// lens 1's start, keyframes or rate planted apart (synth's
/// `StartPtsDiffer`, `StssDiffer`, `RateDiffer`), made a dual-fisheye
/// project as `camera_project` makes one. render and frame --project
/// each exit 1 with `not_equirect` in
/// `Refusal::LensesDontLock { field }`'s words of the media's path, the
/// field the lock's own (start, stss, rate): no frame is stitched, no
/// job starts (render's one line), nothing is written. Controls, through
/// `must_fail`: frame --project of the stss project with the comparison
/// skipped (`SPHERECUT_DEBUG_SKIP_LOCK`, a debug build's switch), which
/// stitches and writes its PNG; and the X5's own file's project, which
/// renders and frames.
#[test]
fn a_pair_the_lock_refuses_is_refused_by_its_field_in_render_and_frame() {
    use spherecut_export::source::{lock_field, switch};
    use spherecut_synth::insv::InsvFault;
    let began = Instant::now();
    let dir = TempDir::new("lock-refused");
    let (out, png) = (dir.join("out.mp4"), dir.join("still.png"));
    let faults = [
        (InsvFault::StartPtsDiffer, lock_field::START),
        (InsvFault::StssDiffer, lock_field::STSS),
        (InsvFault::RateDiffer, lock_field::RATE),
    ];
    let mut stss = None;
    for (fault, field) in faults {
        let into = dir.join(format!("{fault:?}"));
        std::fs::create_dir_all(&into).unwrap();
        let file = insv::master(&into, insv::MASTER, Some(fault)).path;
        let p = camera_project(&into, &file, "p.spherecut");
        let m = clip_media(&p);
        assert!(matches!(m.source, Source::DualFisheye(_)), "{:?}", m.source);
        assert_eq!(refusal(&m, &probe(&file).unwrap()), None, "{fault:?}");
        let words = Refusal::LensesDontLock { field }.message(&file);
        let said = both(&p, &out, &png);
        both_refused(&said, "not_equirect", &words, &file)
            .unwrap_or_else(|e| panic!("{fault:?}: {e}"));
        assert!(!out.exists() && !png.exists(), "{fault:?}");
        assert_eq!(temp_files(&dir), Vec::<String>::new());
        assert_eq!(temp_files(&into), Vec::<String>::new());
        eprintln!("{fault:?}: {words}");
        if fault == InsvFault::StssDiffer {
            stss = Some((p, words, file));
        }
    }

    // The switch: the comparison skipped, frame --project stitches the
    // stss pair and writes its PNG.
    let (p, words, file) = stss.unwrap();
    let skipped = spherecut()
        .env(switch::SKIP_LOCK_ENV, "1")
        .args(["frame", "--project"])
        .arg(&p)
        .arg("-o")
        .arg(&png)
        .args(["--adapter", "cpu", "--decoder", "software", "--json"])
        .output()
        .unwrap();
    let still: Value = serde_json::from_slice(&skipped.stdout)
        .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&skipped.stderr)));
    let unrefused = || -> Result<(), String> {
        let f = &still["error"];
        if skipped.status.code() == Some(1)
            && f["code"] == "not_equirect"
            && f["message"] == words.as_str()
            && f["path"] == file.to_str().unwrap()
        {
            Ok(())
        } else {
            Err(format!("{:?} {still}", skipped.status.code()))
        }
    };
    must_fail("frame --project with the lock skipped", unrefused());
    assert_eq!(skipped.status.code(), Some(0), "{still}");
    assert!(png.exists());
    std::fs::remove_file(&png).unwrap();

    // The X5's own file's project renders and frames.
    let master = insv::master(&dir, insv::MASTER, None).path;
    let x5 = camera_project(&dir, &master, "x5.spherecut");
    must_fail(
        "the X5's own file's project",
        both_refused(&both(&x5, &out, &png), "not_equirect", &words, &file),
    );
    assert!(out.exists() && png.exists());
    eprintln!(
        "a_pair_the_lock_refuses_is_refused_by_its_field_in_render_and_frame: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

/// A camera's pair whose lens 1 is a frame short ends where that lens
/// does in frame --project, as render ends it (the M3.11 review's R6;
/// amendment 6): the camera's file of 6 frames at 25 with
/// `LensOneFrameShort` (lens 1 has 5), made a project as
/// `camera_project` makes one. render's report counts 5 frames, with
/// `lens_short`; frame --project's `--frame 5` and `--time 0.2`, the
/// pair's end, each exit 1 `out_of_range` in the words a sequence of
/// frames 0 to 4 gives them, never a seek's failure of lens 1, and write
/// nothing; `--frame 4`, the pair's last, renders. Control, through
/// `must_fail`: the same check of `--frame 4`, which renders.
#[test]
fn a_short_lenss_pair_ends_where_render_ends_it_in_frame() {
    use spherecut_synth::insv::InsvFault;
    let began = Instant::now();
    let dir = TempDir::new("short-lens");
    let file = insv::master(&dir, insv::MASTER, Some(InsvFault::LensOneFrameShort)).path;
    let p = camera_project(&dir, &file, "p.spherecut");
    assert!(matches!(clip_media(&p).source, Source::DualFisheye(_)));
    let (out, png) = (dir.join("out.mp4"), dir.join("still.png"));

    let ran = run(&p, &out, &["--json", "--draft"]);
    let report = ran.ok();
    assert_eq!(report["frames"], 4 + 1, "{report}");
    let warned = &ran.last()["warnings"];
    assert!(
        warned
            .as_array()
            .is_some_and(|w| w.iter().any(|w| w["code"] == "lens_short")),
        "{warned}"
    );

    let at = |args: &[&str]| {
        let mut all: Vec<&OsStr> = vec![
            "--project".as_ref(),
            p.as_os_str(),
            "-o".as_ref(),
            png.as_os_str(),
        ];
        all.extend(args.iter().map(OsStr::new));
        frame(&all)
    };
    let past = |(status, still): (Option<i32>, Value), words: &str| -> Result<(), String> {
        let f = &still["error"];
        if status == Some(1) && f["code"] == "out_of_range" && f["message"] == words {
            Ok(())
        } else {
            Err(format!("{status:?} {still}"))
        }
    };
    let five = "no frame 5: the sequence's frames are 0 to 4";
    past(at(&["--frame", "5"]), five).unwrap();
    past(
        at(&["--time", "0.2"]),
        "no frame at 0.2 s: the sequence runs from 0 to 0.2 s (its last frame starts at 0.16 s)",
    )
    .unwrap();
    assert!(!png.exists());
    assert_eq!(temp_files(&dir), Vec::<String>::new());

    let four = at(&["--frame", "4"]);
    must_fail("frame 4, the pair's last", past(four.clone(), five));
    eprintln!(
        "control, frame 4: exit {:?}, frame {}",
        four.0, four.1["result"]["frame"]["time"]["frame"]
    );
    assert_eq!(four.0, Some(0), "{}", four.1);
    assert!(png.exists());
    eprintln!(
        "a_short_lenss_pair_ends_where_render_ends_it_in_frame: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}

// ---------------------------------------------------------------------
// Rung 4 end to end (M3 plan 4.2's rung 4; 22.1's M3.11 row)

/// export's `RUNG4_FLAT_X264` (crates/export/tests/common/mod.rs): rung
/// 4's floor for 11.5's fixture's Fixed project flat, 1080 × 1080 on a
/// side seam, in libx264, luma PSNR then SSIM of the worst frame.
const RUNG4_FLAT_X264: (f64, f64) = (45.0, 0.9937);

/// export's `RUNG4_360_X265`: the Fixed project 360, 3840 × 1920, in
/// libx265.
const RUNG4_360_X265: (f64, f64) = (46.5, 0.994);

/// Unit (d)'s share of M3 plan 19.6's "export parity and controls ≤ 15
/// s (M3.11)" row for the CLI's and agents' rung 4 end-to-end tests
/// together, in seconds: printed against, never enforced. Both tests
/// are in xtask's heavy set since the M3.11 fix round, so the share is
/// spent in `cargo xtask check --merge`, not in every check.
const RUNG4_SHARE_S: f64 = 1.0;

/// 11.5's fixture's Fixed project (`f.fixed`, the fixture written to
/// `fixture`) exporting `output` in `codec` at High quality through the
/// software encoder without audio, as export's rung 4 cells export it: a
/// flat one with its first key turned 90° in yaw onto the side seam (the
/// fixture's view sees one lens), and with the media's tune set to `tune`
/// (`Edit::SetStitch`) when one is given. Saved at `dir/name`; the
/// project as saved and loaded again.
fn rung4_project(
    fixture: &spherecut_synth::project::StitchFixture,
    dir: &Path,
    name: &str,
    output: Output,
    codec: Codec,
    tune: Option<Tune>,
) -> (PathBuf, Project) {
    let mut p = fixture.fixed.clone();
    let (sequence, media) = (p.the_sequence().id, p.the_clip().media);
    let mut edits = vec![
        Edit::SetOutput { sequence, output },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec,
                quality: Quality::High,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
    ];
    if matches!(output, Output::Flat { .. }) {
        let first = p.the_clip().view.orientation.keys.first().unwrap().clone();
        let Orient::View(o) = first.value else {
            panic!("the first key is an aim");
        };
        let y = o.ypr();
        let turned = Orientation::from_ypr(Ypr::new(
            y.yaw + std::f64::consts::FRAC_PI_2,
            y.pitch,
            y.roll,
        ))
        .unwrap();
        edits.push(Edit::SetKey {
            key: first.id,
            at: None,
            value: Some(AnyValue::Orientation(Orient::View(turned))),
            ease: None,
            spin: None,
        });
    }
    if let Some(tune) = tune {
        edits.push(Edit::SetStitch {
            media,
            tune: Some(tune),
            gains: None,
            profile: None,
        });
    }
    p.apply(&edits).unwrap();
    let path = dir.join(name);
    file::save(&p, &path).unwrap();
    let loaded = file::load(&path).unwrap();
    (path, loaded)
}

/// The library's export of `project` to `out`: `ExportJob::new` of it on
/// lavapipe, decoded in software, run through `Export::start` and `wait`.
fn library_export(project: &Project, out: &Path) -> spherecut_export::Report {
    let gpu = Gpu::headless(&AdapterChoice::Cpu).unwrap();
    let mut job = spherecut_export::ExportJob::new(project.clone(), out, gpu);
    job.decoder = spherecut_export::Decoder::Software;
    let mut e = spherecut_export::Export::start(job).unwrap();
    let Some(ended) = e.wait(Duration::from_secs(600)) else {
        panic!("the library's export didn't end in 600 s");
    };
    ended.unwrap()
}

/// One decoded frame's luma plane: its size, its bits a sample, and its
/// samples' bytes row after row with no padding, two a sample (little
/// endian) past 8 bits.
struct Luma {
    width: usize,
    height: usize,
    bits: u8,
    bytes: Vec<u8>,
}

impl Luma {
    /// The samples in unit scale.
    fn unit(&self) -> Vec<f64> {
        let max = f64::from((1u32 << self.bits) - 1);
        match self.bits {
            8 => self.bytes.iter().map(|&v| f64::from(v) / max).collect(),
            _ => self
                .bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|v| f64::from(u16::from_le_bytes([v[0], v[1]])) / max)
                .collect(),
        }
    }
}

/// Every frame's luma of the 8-bit or 10-bit file at `path`, from its
/// start, decoded by FfmpegBackend's own decoder in software.
fn file_luma(path: &Path) -> Vec<Luma> {
    let mut d = FfmpegBackend::new()
        .open_video(path, &VideoRequest::default())
        .unwrap();
    let stop = StopToken::never();
    let SeekOutcome::Frame { frame, .. } = d.seek(Time::ZERO, SeekMode::Exact, &stop).unwrap()
    else {
        panic!("the seek stopped");
    };
    let mut frames = vec![frame];
    while let NextFrame::Frame(f) = d.next_frame(&stop).unwrap() {
        frames.push(f);
    }
    frames
        .iter()
        .map(|f| {
            let p = f.plane(0).unwrap();
            let (width, height) = (p.width as usize, p.height as usize);
            let bits = f.layout().bit_depth;
            let row = width * if bits > 8 { 2 } else { 1 };
            let mut bytes = Vec::with_capacity(row * height);
            for y in 0..height {
                bytes.extend_from_slice(&p.bytes[y * p.stride..][..row]);
            }
            Luma {
                width,
                height,
                bits,
                bytes,
            }
        })
        .collect()
}

/// Whether the file at `got`, a surface's export, is the library's
/// export at `want` within `floor` (rung 4's for the cell, PSNR then
/// SSIM), as export's rung 4 measures a cell: each frame's luma PSNR and
/// SSIM, every frame's printed under `what`, and the worst frame's held
/// to the floor, both. A frame whose luma is the library's byte for byte
/// is at an infinite PSNR and an SSIM of 1, which it is said to be
/// without measuring. The two files must have as many frames, of one
/// size and depth. Decoded, and each frame measured, on threads of their
/// own. The worst frame's numbers, or what it misses.
fn matches_library(
    what: &str,
    got: &Path,
    want: &Path,
    floor: (f64, f64),
) -> Result<(f64, f64), String> {
    let began = std::time::Instant::now();
    let (got, want) = std::thread::scope(|s| {
        let a = s.spawn(|| file_luma(got));
        let b = s.spawn(|| file_luma(want));
        (a.join().unwrap(), b.join().unwrap())
    });
    if got.len() != want.len() {
        return Err(format!(
            "{} frames against the library's {}",
            got.len(),
            want.len()
        ));
    }
    for (n, (a, b)) in got.iter().zip(&want).enumerate() {
        if (a.width, a.height, a.bits) != (b.width, b.height, b.bits) {
            return Err(format!(
                "frame {n} is {}x{} at {} bits, the library's {}x{} at {}",
                a.width, a.height, a.bits, b.width, b.height, b.bits
            ));
        }
    }
    // Each frame that differs is measured on a thread of its own, as many
    // at once as the machine has cores.
    let at_once = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut measured = Vec::with_capacity(got.len());
    for (a, b) in got.chunks(at_once).zip(want.chunks(at_once)) {
        measured.extend(std::thread::scope(|s| {
            let each: Vec<_> = a
                .iter()
                .zip(b)
                .map(|(a, b)| s.spawn(move || (a.bytes != b.bytes).then(|| luma_psnr_ssim(a, b))))
                .collect();
            each.into_iter()
                .map(|t| t.join().unwrap())
                .collect::<Vec<_>>()
        }));
    }
    let mut worst = (f64::INFINITY, 1.0f64);
    for (n, m) in measured.into_iter().enumerate() {
        let Some(m) = m else {
            eprintln!("{what}: frame {n}: its luma the library's byte for byte");
            continue;
        };
        eprintln!(
            "{what}: frame {n}: luma PSNR {:.2} dB, SSIM {:.5} against the library's",
            m.0, m.1
        );
        worst = (worst.0.min(m.0), worst.1.min(m.1));
    }
    eprintln!(
        "{what}: {} frames, the worst {:.2} dB, {:.5}; the floor {} dB, {}; decoded and measured \
         in {:.3} s",
        got.len(),
        worst.0,
        worst.1,
        floor.0,
        floor.1,
        began.elapsed().as_secs_f64()
    );
    match (worst.0 >= floor.0, worst.1 >= floor.1) {
        (true, true) => Ok(worst),
        (false, true) => Err(format!("PSNR {:.2} < {}", worst.0, floor.0)),
        (true, false) => Err(format!("SSIM {:.5} < {}", worst.1, floor.1)),
        (false, false) => Err(format!(
            "PSNR {:.2} < {} and SSIM {:.5} < {}",
            worst.0, floor.0, worst.1, floor.1
        )),
    }
}

/// Two frames' luma PSNR and SSIM, of one size and depth, in unit scale.
fn luma_psnr_ssim(a: &Luma, b: &Luma) -> (f64, f64) {
    let (la, lb) = (a.unit(), b.unit());
    let plane = |data| Plane {
        width: a.width,
        height: a.height,
        data,
    };
    let (pa, pb) = (plane(&la[..]), plane(&lb[..]));
    (psnr_plane(pa, pb).unwrap(), ssim_plane(pa, pb).unwrap())
}

/// Rung 4 from `spherecut render` (M3 plan 4.2's rung 4, end to end):
/// 11.5's fixture's Fixed project, saved as [`rung4_project`] makes it,
/// rendered with `spherecut render --json` on lavapipe decoding in
/// software, flat 1080 × 1080 on the side seam in libx264, then 360 at
/// 3840 × 1920 in libx265: each render's file is within its cell's rung 4
/// floor (`RUNG4_FLAT_X264`, `RUNG4_360_X265`) of the library's export of
/// the same project, loaded from the file the render read
/// ([`matches_library`]). Export's tests/stitched.rs holds the library's
/// export to the reference rig.
///
/// Controls: the flat render and the 360 render of the project with the
/// media's tune set to `Tune::default()` in the saved project
/// (`Edit::SetStitch`), each given to the same check against the
/// library's export of the tuned project, must miss. Rung 4's other
/// controls are export's tests/stitched.rs's, on the library's export,
/// and aren't repeated.
///
/// In xtask's heavy set by its name (`xtask/src/heavy.rs`, Pat's choice
/// of 2026-12-01, DECISIONS D60): `cargo xtask check` skips it, and
/// `cargo xtask check --merge`, before every push to main, and `cargo
/// xtask heavy` run it.
#[test]
fn rung4_from_spherecut_render_matches_the_library_export() {
    let began = Instant::now();
    let dir = TempDir::new("rung4");
    let f = stitch_fixture(&dir.join("fixture")).unwrap();
    let flat = Output::Flat {
        aspect: Aspect::Square,
        short_side: 1080,
    };
    let sphere = Output::Equirect {
        width: 3840,
        orientation: Orientation::IDENTITY,
    };
    let cells = [
        ("flat", flat, Codec::H264, RUNG4_FLAT_X264),
        ("360", sphere, Codec::Hevc, RUNG4_360_X265),
    ];
    let mut libraries = Vec::new();
    for (name, output, codec, floor) in cells {
        let (p, project) =
            rung4_project(&f, &dir, &format!("{name}.spherecut"), output, codec, None);
        let out = dir.join(format!("{name}.mp4"));
        let since = Instant::now();
        let ran = run(&p, &out, &["--json"]);
        let result = ran.ok();
        let rendered = since.elapsed().as_secs_f64();
        let library = dir.join(format!("{name}-library.mp4"));
        let since = Instant::now();
        library_export(&project, &library);
        eprintln!(
            "the {name} cell: spherecut render {rendered:.3} s, {} frames; the library's export \
             {:.3} s",
            result["frames"],
            since.elapsed().as_secs_f64()
        );
        let worst = matches_library(
            &format!("spherecut render's {name} file"),
            &out,
            &library,
            floor,
        )
        .unwrap();
        eprintln!("spherecut render's {name} file: the worst frame {worst:?}");
        libraries.push(library);
    }

    // Controls: each cell under Tune::default().
    for ((name, output, codec, floor), library) in cells.into_iter().zip(&libraries) {
        let (p, _) = rung4_project(
            &f,
            &dir,
            &format!("{name}-default-tune.spherecut"),
            output,
            codec,
            Some(Tune::default()),
        );
        let out = dir.join(format!("{name}-default-tune.mp4"));
        run(&p, &out, &["--json"]).ok();
        let why = must_fail(
            &format!("spherecut render's {name} file under Tune::default() matches the library's"),
            matches_library(
                &format!("spherecut render's {name} file under Tune::default()"),
                &out,
                library,
                floor,
            ),
        );
        eprintln!("the {name} Tune::default() control: {why}");
    }
    eprintln!(
        "rung4_from_spherecut_render_matches_the_library_export: {:.3} s against M3 plan 19.6's \
         \"export parity and controls ≤ 15 s (M3.11)\", of unit (d)'s {RUNG4_SHARE_S} s for the \
         CLI's and agents' rung 4 tests together",
        began.elapsed().as_secs_f64()
    );
}

/// synth's small camera file (2 × 384² at 29.97, SeamLines) cut to the
/// 8 frames the tests read (frames 0 and 6), its records those of 8: a
/// quarter of `InsvSpec::small()`'s 30 frames to draw (the Tier 1 share,
/// design 7).
fn small_of_8(name: &str) -> InsvSpec {
    let spec = InsvSpec {
        name: name.into(),
        ..InsvSpec::small()
    };
    InsvSpec {
        frames: 8,
        records: Records::x5_like(
            std::slice::from_ref(&x5_like()),
            &x5_like_planted(),
            8,
            spec.rate,
        ),
        ..spec
    }
}

/// [`small_of_8`] with its rig turning about the scene's up at 30° a
/// second, as M3.11's `moving_spec` turns, and its IMU following (8A).
fn turning_master(dir: &Path, name: &str) -> PathBuf {
    let mut spec = small_of_8(name);
    spec.rig.motion = Motion {
        fps: spec.rate.as_rational().to_f64(),
        turns: vec![Turn {
            start_s: 0.0,
            end_s: 10.0,
            axis: glam::DVec3::Y,
            deg_per_s: 30.0,
        }],
    };
    write_insv(&spec, dir).unwrap().master
}

/// The camera project at `p` with its media at `mode` and High quality,
/// saved as `to`.
fn stabilized(p: &Path, mode: StabilizeMode, to: &Path) {
    let mut project = file::load(p).unwrap();
    let media = project.the_clip().media;
    let sequence = project.the_sequence();
    let export = ExportSettings {
        quality: Quality::High,
        ..sequence.export
    };
    let id = sequence.id;
    project
        .apply(&[
            Edit::SetStabilize {
                media,
                stabilize: Stabilize {
                    mode,
                    ..Stabilize::default()
                },
            },
            Edit::SetExport {
                sequence: id,
                export,
            },
        ])
        .unwrap();
    file::save(&project, to).unwrap();
}

/// A locked project: `frame --project`'s PNG equals the export's frame
/// (frame 6 of `render`'s first 8, the rig turned 6°), and both say what
/// they applied; control: `frame --project` of the same project at Off
/// doesn't.
#[test]
fn frame_project_and_render_agree_under_lock() {
    let began = Instant::now();
    let dir = TempDir::new("lock");
    let master = turning_master(&dir, "VID_20250101_120000_00_048.insv");
    let cam = camera_project(&dir, &master, "cam.spherecut");
    let (lock, off) = (dir.join("lock.spherecut"), dir.join("off.spherecut"));
    stabilized(&cam, StabilizeMode::Lock, &lock);
    stabilized(&cam, StabilizeMode::Off, &off);
    let out = dir.join("lock.mp4");
    let ran = run(&lock, &out, &["--json", "--range", "..8f"]);
    let result = ran.ok();
    eprintln!("render's \"stabilize\": {}", result["stabilize"]);
    assert_eq!(
        result["stabilize"],
        json!({
            "mode": "lock", "smoothing_s": 1.0, "heading_offset_deg": 0.0,
            "max_correction_deg": null, "reference_s": 0.0, "sync_offset_ms": 0.0,
            "imu_time_s": null, "frames_outside": 0, "model": "X5", "clock": "exposure",
        })
    );
    let exported = video_luma(&out);
    assert_eq!(exported.len(), 8);
    let f6 = dir.join("f6.png");
    let r = still_of(&lock, &f6, &["--frame", "6"]);
    eprintln!("frame --project's \"stabilize\": {}", r["stabilize"]);
    assert_eq!(r["stabilize"]["mode"], "lock", "{r}");
    let yaw = r["stabilize"]["s_deg"]["yaw"].as_f64().unwrap();
    assert!(
        (yaw.abs() - 30.0 * 6.0 * 1001.0 / 30000.0).abs() < 0.05,
        "{}",
        r["stabilize"]
    );
    let (psnr, ssim) = measure(&png_luma(&f6), &exported[6]);
    let off6 = dir.join("off6.png");
    let r = still_of(&off, &off6, &["--frame", "6"]);
    assert!(r.get("stabilize").is_none(), "{r}");
    let (control, _) = measure(&png_luma(&off6), &exported[6]);
    eprintln!(
        "frame 6 under Lock: {psnr:.2} dB, SSIM {ssim:.5}; at Off against it: {control:.2} dB; \
         {:.3} s",
        began.elapsed().as_secs_f64()
    );
    assert!(
        psnr >= 48.5 && ssim >= 0.994,
        "{psnr:.2} dB, SSIM {ssim:.5}"
    );
    must_fail(
        "frame --project at Off is the locked export's frame",
        psnr - control < 12.0,
    );
    eprintln!("at Off: fails, {control:.2} dB");
}

// ---------------------------------------------------------------------
// A sequence of clips (M5.2)

/// A sequence saved at `dir/name`, at 30 fps, flat 1080 × 1080 at the
/// high preset: `a`'s frames 0 to 4 at 0, `b`'s 10 to 14 at frame 5,
/// a gap of 3 frames, then `a`'s 20 to 23 at frame 13; 17 frames. Each
/// clip pans right at 100° a second, 10° down, from its own yaw (0°, 40°
/// and 80°), so that each frame differs from the one before. With
/// `late`, `b`'s clip starts a frame later in its file (11 to 15).
fn sequence_project(dir: &Path, a: &Path, b: &Path, name: &str, late: bool) -> PathBuf {
    let r = FrameRate::FPS_30;
    let at = |n: i64| r.frame_to_time(n).unwrap();
    let path = dir.join(name);
    saved(media(a), &path);
    let mut p = file::load(&path).unwrap();
    let (sequence, track, first) = (
        p.the_sequence().id,
        p.the_sequence().tracks[0].id,
        p.the_clip().clone(),
    );
    let export = p.the_sequence().export;
    p.apply(&[
        Edit::AddMedia { media: media(b) },
        Edit::SetOutput {
            sequence,
            output: Output::Flat {
                aspect: Aspect::Square,
                short_side: 1080,
            },
        },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                quality: Quality::High,
                ..export
            },
        },
    ])
    .unwrap();
    let b_media = p.media().iter().find(|m| m.path == b).unwrap().id;
    // The first clip's view, its keys new to the project.
    let mut view = first.view.clone();
    for k in &mut view.orientation.keys {
        k.id = KeyId::NEW;
    }
    for k in &mut view.fov.keys {
        k.id = KeyId::NEW;
    }
    for k in &mut view.projection.keys {
        k.id = KeyId::NEW;
    }
    let clip = |media, from: i64, frames: i64, start: i64| Clip {
        id: ClipId::NEW,
        media,
        source: Range {
            start: at(from),
            end: at(from + frames),
        },
        at: at(start),
        markers: Vec::new(),
        view: view.clone(),
        link: None,
        audio: ClipAudio::ON,
    };
    let b_from = if late { 11 } else { 10 };
    p.apply(&[
        Edit::SetClip {
            clip: first.id,
            track: None,
            at: None,
            start: None,
            end: Some(at(5)),
            audio: None,
        },
        Edit::AddClip {
            track,
            clip: clip(b_media, b_from, 5, 5),
        },
        Edit::AddClip {
            track,
            clip: clip(first.media, 20, 4, 13),
        },
    ])
    .unwrap();
    let clips: Vec<ClipId> = p.the_sequence().tracks[0]
        .clips
        .iter()
        .map(|c| c.id)
        .collect();
    let key = |ms: i64, yaw0: f64| Key {
        id: KeyId::NEW,
        at: Time::seconds(Rational::new(ms, 1000).unwrap()),
        value: Orient::View(
            Orientation::from_ypr(Ypr::from_degrees(yaw0 + ms as f64 / 10.0, -10.0, 0.0)).unwrap(),
        ),
        ease: Ease::LINEAR,
        spin: 0,
    };
    let keys: Vec<Edit> = clips
        .iter()
        .zip([0.0, 40.0, 80.0])
        .map(|(&clip, yaw0)| Edit::SetKeys {
            clip,
            keys: AnyKeys::Orientation(vec![key(0, yaw0), key(400, yaw0)]),
        })
        .collect();
    p.apply(&keys).unwrap();
    file::save(&p, &path).unwrap();
    path
}

/// Whether every luma sample is black's code, 16 in 8 bits, within 2.
fn all_black(luma: &(usize, usize, Vec<f64>)) -> bool {
    luma.2.iter().all(|v| (v * 255.0 - 16.0).abs() <= 2.0)
}

/// A sequence of three clips of two files and a gap through `spherecut
/// render`: 17 frames, the sequence's, each frame `frame --project`'s
/// still of the same frame within the parity sample's floors (48.5 dB,
/// 0.994, as [`frame_project_is_the_exports_frame_before_its_encode`]),
/// the gap's frames black in both with `frame --project`'s frame, view,
/// decode, color and source null; and the render's file the library's
/// export of the same project, its luma byte for byte
/// ([`matches_library`]).
///
/// Controls: the render of the project with the second clip a frame late
/// in its file, each of its frames against the stills of the project as
/// made, misses the floors; a clip's still given to the gap's check
/// isn't black.
///
/// In xtask's heavy set by its name (`xtask/src/heavy.rs`): 17 stills,
/// two renders and the library's export, 22 s here.
#[test]
fn a_sequences_render_is_frame_projects_stills_and_the_librarys_file() {
    let began = Instant::now();
    let dir = TempDir::new("sequence");
    let a = clip(&dir, "a", Pattern::Grid, 30);
    let b = synth::write(
        &Spec {
            name: "b".into(),
            pattern: Pattern::Grid,
            width: 768,
            height: 384,
            frames: 30,
            spherical: true,
            ..Spec::default()
        },
        &dir,
    )
    .unwrap();
    let p = sequence_project(&dir, &a, &b, "seq.spherecut", false);
    let out = dir.join("seq.mp4");
    let result = run(&p, &out, &["--json"]).ok().clone();
    assert_eq!(result["frames"], 17, "{result}");
    let exported = video_luma(&out);
    assert_eq!(exported.len(), 17);

    let gap = 10..13;
    let mut stills = Vec::new();
    for (n, exported) in exported.iter().enumerate() {
        let png = dir.join(format!("f{n}.png"));
        let r = still_of(&p, &png, &["--frame", &n.to_string()]);
        assert_eq!(r["sequence"]["frame"]["frame"], n, "{r}");
        assert_eq!(r["size"], json!({"width": 1080, "height": 1080}), "{r}");
        let still = png_luma(&png);
        if gap.contains(&n) {
            for field in ["frame", "view", "decode", "color", "source"] {
                assert_eq!(r[field], Value::Null, "frame {n}'s {field}: {r}");
            }
            assert_eq!(
                (&r["filter"], &r["renderer"]),
                (&json!("none"), &json!("none"))
            );
            assert!(all_black(&still), "frame {n}'s still isn't black");
            assert!(all_black(exported), "the render's frame {n} isn't black");
        } else {
            let (psnr, ssim) = measure(&still, exported);
            eprintln!("frame {n}: {psnr:.2} dB, SSIM {ssim:.5}");
            assert!(
                psnr >= 48.5 && ssim >= 0.994,
                "frame {n}: {psnr:.2} dB, SSIM {ssim:.5}"
            );
        }
        stills.push(still);
    }
    must_fail("a clip's still as the gap's", all_black(&stills[9]));

    // The library's export of the project the render read.
    let library = dir.join("seq-library.mp4");
    library_export(&file::load(&p).unwrap(), &library);
    matches_library(
        "spherecut render's sequence",
        &out,
        &library,
        (f64::INFINITY, 1.0),
    )
    .unwrap();

    // Control: the second clip a frame late in its file.
    let late = sequence_project(&dir, &a, &b, "late.spherecut", true);
    let late_out = dir.join("late.mp4");
    run(&late, &late_out, &["--json"]).ok();
    let late_frames = video_luma(&late_out);
    let worst = (5..10)
        .map(|n| measure(&stills[n], &late_frames[n]))
        .fold((f64::INFINITY, 1.0f64), |w, m| (w.0.min(m.0), w.1.min(m.1)));
    eprintln!("control, the second clip a frame late: worst {worst:?}");
    must_fail(
        "the second clip a frame late",
        worst.0 >= 48.5 && worst.1 >= 0.994,
    );
    eprintln!(
        "a_sequences_render_is_frame_projects_stills_and_the_librarys_file: {:.3} s",
        began.elapsed().as_secs_f64()
    );
}
