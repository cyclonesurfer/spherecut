//! The CLI's JSON contract (DECISIONS D27, `docs/cli-json.md`) for probe,
//! doctor and frame: with `--json`, exactly one compact document on stdout
//! per run, on success and on every kind of failure; the same shape for
//! one file or many; the exit statuses, frame's 3 and 4 included; codes
//! that don't change; times that read back exactly; and SIGINT, which
//! cancels frame and ends probe and doctor at once. Beside the contract,
//! the help: `call --help` names every tool `call` runs, and the README
//! shows how to run every command `--help` lists.

// Test helpers outside #[test] functions; panicking is the point here.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::Instant;

use serde_json::Value;
use spherecut_cli::contract::{self, Exit};
use spherecut_core::{FrameRate, FrameTime, Rational, Time};
use spherecut_media::doctor::{self, DoctorReport, Issue, Severity};
use spherecut_media::encode::{ColorTags, Mp4Writer, PixelLayout, VideoSettings};
use spherecut_media::ff;
use spherecut_synth::insv::{Field, InsvFault, InsvSpec, TrailerLayout, print, write_insv};
use spherecut_synth::media::{self, Audio, Codec, Spec};
use spherecut_synth::{Pattern, render_equirect, yuv};
use spherecut_testkit::Fnv64;
use spherecut_testkit::control::must_fail;

// Only `strace` is used here; confinement.rs uses the rest.
#[allow(dead_code)]
mod common;
mod document;
mod insv;

use document::document;

/// The evidence of the X5's row in the table of cameras, as M3.6's fit
/// left it.
const X5_EVIDENCE: &str = "On stand-in clips, a wall and a turn: the lenses stitch; the lens \
                           order is indistinguishable at the seam; the V6 reading, the lens \
                           angles, V3 or V6, the translation and up and down are open. \
                           Provisional until takes 14 and 15. docs/research/m3/fit-clip8.md";

/// Every code the JSON can carry, as `docs/cli-json.md` lists them.
/// Renaming one is a new schema version (D27), so a rename must fail here.
const CODES: &[&str] = &[
    "adapter_not_found",
    "ambix_not_turned",
    "anisotropy_unavailable",
    "audio_encoded",
    "audio_ends_early",
    "audio_mixed",
    "bad_trailer",
    "cancelled",
    "cannot_decode",
    "cannot_export",
    "check_failed",
    "crop_applied",
    "damaged",
    "decode_failed",
    "doctor_errors",
    "encode_failed",
    "files_failed",
    "free_space_unknown",
    "geometry_assumed",
    "gpu_failed",
    "h264_level_6",
    "hw_failed",
    "hw_unavailable",
    "hw_unsupported",
    "import_failed",
    "internal",
    "invalid_input",
    "invalid_project",
    "io_error",
    "lens_short",
    "lenses_apart",
    "malformed_project",
    "media_changed",
    "media_offline",
    "metadata_failed",
    "mux_failed",
    "nested_open_refused",
    "newer_schema",
    "no_audio",
    "no_decoder",
    "no_display",
    "no_encoder",
    "no_gpu",
    "no_imu",
    "no_space",
    "no_stream",
    "no_video_or_audio",
    "not_a_file",
    "not_equirect",
    "not_found",
    "not_implemented",
    "not_media",
    "not_project",
    "not_stabilized",
    "not_yet",
    "open_failed",
    "out_of_gpu_memory",
    "out_of_range",
    "output_exists",
    "pose_not_applied",
    "provisional_geometry",
    "render_failed",
    "saved_range_unused",
    "stereo_left_eye",
    "stereo_mix",
    "stereo_unknown",
    "timed_out",
    "too_large",
    "track_without_stream",
    "truncated",
    "unexpected_first_box",
    "unsupported_container",
    "unsupported_pixel_format",
    "usage",
];

/// The codes `frame` and `render` exit 3 with: a device or a codec the
/// run needs and this machine doesn't have (D27).
const MISSING: &[&str] = &[
    "adapter_not_found",
    "hw_failed",
    "hw_unavailable",
    "hw_unsupported",
    "import_failed",
    "no_decoder",
    "no_display",
    "no_encoder",
    "no_gpu",
];

fn tmp(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("contract-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn spherecut(args: &[&OsStr]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .args(args)
        .env_remove("SPHERECUT_LOG")
        .output()
        .unwrap()
}

/// `spherecut probe --json` on `files`: its exit status and its document.
fn probe_json(files: &[&Path]) -> (Option<i32>, Value) {
    let mut args = vec![OsStr::new("probe"), OsStr::new("--json")];
    args.extend(files.iter().map(|f| f.as_os_str()));
    let out = spherecut(&args);
    (out.status.code(), document(&out.stdout))
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// A small spherical H.264 clip with stereo audio at `rate`, and the
/// broken files made from it.
fn clip(dir: &Path, rate: FrameRate) -> (PathBuf, Vec<PathBuf>) {
    let spec = Spec {
        name: "good".into(),
        pattern: Pattern::Grid,
        width: 256,
        height: 128,
        rate,
        frames: 7,
        codec: Codec::H264,
        bits: 8,
        audio: Audio::Stereo,
        spherical: true,
        ..Spec::default()
    };
    let good = media::write(&spec, dir).unwrap();
    let bad = media::write_bad_files(&good, dir).unwrap();
    (good, bad)
}

/// A short H.264 clip whose stream says nothing of its colour: no range,
/// matrix, primaries or transfer.
fn untagged_clip(dir: &Path) -> PathBuf {
    let settings = VideoSettings {
        encoder: "libx264".into(),
        width: 256,
        height: 128,
        rate: FrameRate::FPS_25,
        layout: PixelLayout::Yuv420p,
        options: [("preset", "veryfast"), ("threads", "1")]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .to_vec(),
        color: ColorTags::NONE,
        edit_start: 0,
        time_base: None,
        crop_left: 0,
        device: None,
    };
    let mut w = Mp4Writer::create(&dir.join("untagged.mp4"), &settings, None).unwrap();
    for i in 0..3 {
        let img = render_equirect(Pattern::Grid, settings.width, settings.height, i, 1);
        w.push_video(&yuv::to_yuv420(&img, 8)).unwrap();
    }
    w.finish().unwrap()
}

/// `src` remuxed into `dst` as a fragmented MP4, as live recorders write
/// one: an empty `moov`, then a `moof` and an `mdat` for each frame.
// Reads a file this test wrote and writes another with ffmpeg-next alone,
// apart from Spherecut's confined open (D24), as synth's decode_errors
// test does.
#[allow(clippy::disallowed_methods)]
fn fragmented(src: &Path, dst: &Path) {
    let mut ictx = ff::format::input(src).unwrap();
    let mut octx = ff::format::output_as(dst, "mp4").unwrap();
    for st in ictx.streams() {
        let mut out = octx
            .add_stream(ff::encoder::find(ff::codec::Id::None))
            .unwrap();
        out.set_parameters(st.parameters());
        out.set_time_base(st.time_base());
    }
    let mut opts = ff::Dictionary::new();
    opts.set("movflags", "empty_moov+frag_every_frame");
    octx.write_header_with(opts).unwrap();
    for (st, mut pkt) in ictx.packets() {
        pkt.rescale_ts(st.time_base(), octx.stream(st.index()).unwrap().time_base());
        pkt.set_position(-1);
        pkt.write_interleaved(&mut octx).unwrap();
    }
    octx.write_trailer().unwrap();
}

/// A Matroska element with an 8-byte size.
fn el(id: &[u8], payload: &[u8]) -> Vec<u8> {
    let size = (payload.len() as u64 | 1 << 56).to_be_bytes();
    [id, &size, payload].concat()
}

/// A Matroska file whose only track is a line of subtitles.
fn subtitles_only() -> Vec<u8> {
    let header = el(
        b"\x1a\x45\xdf\xa3",
        &[el(b"\x42\x82", b"matroska"), el(b"\x42\x87", &[4])].concat(),
    );
    let info = el(
        b"\x15\x49\xa9\x66",
        &el(b"\x2a\xd7\xb1", &[0x0f, 0x42, 0x40]),
    );
    let track = [
        el(b"\xd7", &[1]),
        el(b"\x73\xc5", &[1]),
        // Track type 0x11: subtitles.
        el(b"\x83", &[0x11]),
        el(b"\x86", b"S_TEXT/UTF8"),
    ]
    .concat();
    let tracks = el(b"\x16\x54\xae\x6b", &el(b"\xae", &track));
    let block = [&b"\x81\x00\x00\x80"[..], b"not a video"].concat();
    let cluster = el(
        b"\x1f\x43\xb6\x75",
        &[el(b"\xe7", &[0]), el(b"\xa3", &block)].concat(),
    );
    let segment = [info, tracks, cluster].concat();
    [header, el(b"\x18\x53\x80\x67", &segment)].concat()
}

/// Whether JSON object `v` has exactly the keys `want`, in any order.
fn has_keys(v: &Value, want: &[&str]) -> bool {
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    let mut want = want.to_vec();
    keys.sort_unstable();
    want.sort_unstable();
    keys == want
}

#[test]
fn every_code_is_listed_and_stable() {
    assert_eq!(contract::all_codes(), CODES);
    for c in CODES {
        assert!(
            c.starts_with(|ch: char| ch.is_ascii_lowercase())
                && c.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "{c} is not snake_case"
        );
    }
    // `frame`'s and `render`'s status for each code: 2 for usage, 3 for
    // what is missing, 4 for a cancel, 1 for everything else.
    for c in CODES {
        let want = match *c {
            "usage" => Exit::Usage,
            "cancelled" => Exit::Cancelled,
            c if MISSING.contains(&c) => Exit::Missing,
            _ => Exit::Failed,
        };
        assert_eq!(contract::frame_exit(c), want, "{c}");
    }
    // The statuses are part of the contract too; 3 and 4 are `frame`'s
    // and `render`'s (and the GUI's, later).
    let statuses = [
        (Exit::Ok, 0),
        (Exit::Failed, 1),
        (Exit::Usage, 2),
        (Exit::Missing, 3),
        (Exit::Cancelled, 4),
    ];
    for (exit, status) in statuses {
        assert_eq!(exit as u8, status, "{exit:?}");
    }
}

/// `docs/cli-json.md` is the contract people read, so it must document
/// every code, schema and exit status the binary can give.
#[test]
fn the_document_describes_every_code_schema_and_status() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli-json.md");
    let docs = std::fs::read_to_string(&docs).unwrap();
    for c in CODES {
        assert!(
            docs.contains(&format!("| `{c}` |")),
            "docs/cli-json.md has no table row for the code {c}"
        );
    }
    for schema in [
        contract::PROBE,
        contract::DOCTOR,
        contract::FRAME,
        contract::RENDER,
        contract::CALL,
        contract::CLI,
    ] {
        assert!(
            docs.contains(&format!("`{schema}`")),
            "docs/cli-json.md doesn't name the schema {schema}"
        );
    }
    for status in 0..=4 {
        assert!(
            docs.contains(&format!("| {status} |")),
            "docs/cli-json.md has no row for exit status {status}"
        );
    }
}

#[test]
fn one_file_or_many_is_one_document_of_the_same_shape() {
    let dir = tmp("shape");
    let (good, _) = clip(&dir, FrameRate::FPS_25);
    let copy = dir.join("copy.mp4");
    std::fs::copy(&good, &copy).unwrap();

    let (status, one) = probe_json(&[&good]);
    assert_eq!(status, Some(0), "{one}");
    let (status, two) = probe_json(&[&good, &copy]);
    assert_eq!(status, Some(0), "{two}");
    for v in [&one, &two] {
        assert!(has_keys(v, &["schema", "ok", "result", "warnings"]), "{v}");
        assert_eq!(v["schema"], "spherecut.probe/1");
        assert_eq!(v["ok"], true);
        assert_eq!(v["warnings"], serde_json::json!([]));
        assert!(has_keys(&v["result"], &["files"]));
        for f in v["result"]["files"].as_array().unwrap() {
            assert!(has_keys(f, &["path", "ok", "report"]), "{f}");
            assert_eq!(f["ok"], true);
            assert_eq!(f["report"]["path"], f["path"]);
        }
    }
    let files = &two["result"]["files"];
    assert_eq!(files.as_array().unwrap().len(), 2);
    assert_eq!(files[0]["path"], good.to_str().unwrap());
    assert_eq!(files[1]["path"], copy.to_str().unwrap());
    // The one file's entry is the first of the two.
    assert_eq!(one["result"]["files"][0], files[0]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn every_kind_of_failure_is_one_document_with_its_code() {
    let dir = tmp("failures");
    let (good, _) = clip(&dir, FrameRate::FPS_25);
    let write = |name: &str, data: &[u8]| {
        let p = dir.join(name);
        std::fs::write(&p, data).unwrap();
        p
    };
    let mkv = subtitles_only();
    let subtitles = write("subtitles.mkv", &mkv);
    // Matroska files FFmpeg can't open: cut short in the EBML header, and
    // in the Segment before its tracks.
    let segment = mkv
        .windows(4)
        .position(|w| w == b"\x18\x53\x80\x67")
        .unwrap();
    let mkv_header = write("mkv-cut-header.mkv", &mkv[..segment - 10]);
    let mkv_segment = write("mkv-cut-segment.mkv", &mkv[..segment + 20]);
    // As long as its Segment says, which probe checks, but the elements
    // inside run past it, which FFmpeg finds.
    let mut inside = mkv[..segment + 20].to_vec();
    inside[segment + 4..segment + 12].copy_from_slice(&(8u64 | 1 << 56).to_be_bytes());
    let mkv_inside = write("mkv-damaged-inside.mkv", &inside);
    // FFmpeg reads this as LRC lyrics, which Spherecut doesn't open.
    let lyrics = write("lyrics.txt", b"[00:01.00]not a video\n");
    // (file, its code, whether it still has a report)
    let cases: Vec<(PathBuf, &str, bool)> = vec![
        (dir.join("missing.mp4"), "not_found", false),
        // A path through a regular file: ENOTDIR.
        (good.join("x.mp4"), "io_error", false),
        (dir.clone(), "not_a_file", false),
        (dir.join("bad-empty.mp4"), "not_media", false),
        (dir.join("bad-text.mp4"), "not_media", false),
        (lyrics, "unsupported_container", false),
        (dir.join("bad-trunc-half.mp4"), "truncated", false),
        (dir.join("bad-trunc-end.mp4"), "truncated", true),
        (dir.join("bad-corrupt-moov.mp4"), "damaged", true),
        (dir.join("bad-timescale.mp4"), "damaged", true),
        (mkv_header, "truncated", false),
        (mkv_segment, "truncated", false),
        (mkv_inside, "open_failed", false),
        (subtitles, "no_video_or_audio", true),
    ];
    for (path, code, has_report) in &cases {
        let (status, v) = probe_json(&[path]);
        assert_eq!(status, Some(1), "{}: {v}", path.display());
        assert!(has_keys(
            &v,
            &["schema", "ok", "result", "error", "warnings"]
        ));
        assert_eq!(v["schema"], "spherecut.probe/1");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], "files_failed");
        let msg = v["error"]["message"].as_str().unwrap();
        assert!(msg.starts_with("1 of 1 file failed: "), "{msg}");
        let file = &v["result"]["files"][0];
        assert_eq!(file["ok"], false);
        assert_eq!(file["path"], path.to_str().unwrap());
        assert_eq!(file["error"]["code"], *code, "{}: {v}", path.display());
        assert_eq!(file["error"]["path"], file["path"]);
        assert!(CODES.contains(code));
        assert_eq!(file.get("report").is_some(), *has_report, "{v}");
        let message = file["error"]["message"].as_str().unwrap();
        assert!(msg.ends_with(message), "{msg} / {message}");
        if *has_report {
            // FFmpeg's log is the report's, not repeated in the error.
            assert!(file["error"].get("ffmpeg_log").is_none(), "{v}");
        }
    }
    // A Matroska file cut short says so, as an MP4 file does.
    let (_, v) = probe_json(&[&dir.join("mkv-cut-header.mkv")]);
    let message = v["result"]["files"][0]["error"]["message"]
        .as_str()
        .unwrap();
    assert!(
        message.ends_with(&format!(
            "the file ends after {} bytes, before its Matroska Segment starts: it was cut short",
            segment - 10
        )),
        "{message}"
    );
    let (_, v) = probe_json(&[&dir.join("mkv-cut-segment.mkv")]);
    let message = v["result"]["files"][0]["error"]["message"]
        .as_str()
        .unwrap();
    assert!(
        message.ends_with(&format!(
            "the file holds 8 of the {} bytes its Matroska Segment says it has: it was cut short",
            mkv.len() - segment - 12
        )),
        "{message}"
    );
    // FFmpeg's word on a file it could not open is in its error.
    let (_, v) = probe_json(&[&dir.join("bad-trunc-half.mp4")]);
    let log = v["result"]["files"][0]["error"]["ffmpeg_log"].clone();
    assert!(
        log.as_array()
            .unwrap()
            .iter()
            .any(|l| l.as_str().unwrap().ends_with("moov atom not found")),
        "{v}"
    );

    // All of them in one run, with a good file first: the same entries, in
    // order, and one error for the run.
    let mut all: Vec<&Path> = vec![&good];
    all.extend(cases.iter().map(|(p, ..)| p.as_path()));
    let (status, v) = probe_json(&all);
    assert_eq!(status, Some(1));
    let files = v["result"]["files"].as_array().unwrap();
    assert_eq!(files.len(), cases.len() + 1);
    assert_eq!(files[0]["ok"], true);
    for (f, (_, code, _)) in files[1..].iter().zip(&cases) {
        assert_eq!(f["error"]["code"], *code, "{f}");
    }
    let msg = v["error"]["message"].as_str().unwrap();
    let want = format!(
        "{n} of {} files failed: {}",
        cases.len() + 1,
        files[1]["error"]["message"].as_str().unwrap(),
        n = cases.len()
    );
    assert!(msg.starts_with(&want), "{msg}");
    assert!(
        msg.ends_with(&format!(" (and {} more)", cases.len() - 1)),
        "{msg}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_unreadable_file_is_an_io_error_not_damage() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tmp("unreadable");
    let (good, _) = clip(&dir, FrameRate::FPS_25);
    let mode = |p: &Path, mode: u32| {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    // Anyone may reach the directory and read `good`, whatever the umask,
    // so that only its own mode keeps the run from reading the file.
    mode(&dir, 0o755);
    mode(&good, 0o644);
    let file = dir.join("noread.mp4");
    std::fs::copy(&good, &file).unwrap();
    mode(&file, 0o000);
    let bin = env!("CARGO_BIN_EXE_spherecut");
    let as_nobody = std::fs::File::open(&file).is_ok();
    let mut cmd = if !as_nobody {
        Command::new(bin)
    } else {
        // Root reads any file, so the run drops to nobody, when setpriv
        // can run the binary so.
        let nobody = ["--reuid=65534", "--regid=65534", "--clear-groups", bin];
        let runs = Command::new("setpriv")
            .args(nobody)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success());
        if !runs {
            eprintln!(
                "not run through the binary: this user reads any file, and setpriv \
                 can't run it as nobody; probe's unit test covers the code"
            );
            std::fs::remove_dir_all(&dir).ok();
            return;
        }
        let mut cmd = Command::new("setpriv");
        cmd.args(nobody);
        cmd
    };
    let out = cmd
        .args(["probe", "--json"])
        .args([&good, &file])
        .env_remove("SPHERECUT_LOG")
        .output()
        .unwrap();
    let v = document(&out.stdout);
    // The readable copy beside it is read, so the run reaches the
    // directory and the error below comes from reading the file: a
    // directory it can't search gives the same io_error before probe
    // reads a byte.
    let reached = &v["result"]["files"][0];
    if as_nobody && reached["ok"] != true {
        assert_eq!(reached["error"]["code"], "io_error", "{v}");
        eprintln!(
            "not run through the binary: nobody can't reach {}; probe's unit \
             test covers the code",
            dir.display()
        );
        std::fs::remove_dir_all(&dir).ok();
        return;
    }
    assert_eq!(reached["ok"], true, "{v}");
    assert_eq!(out.status.code(), Some(1), "{v}");
    let f = &v["result"]["files"][1];
    // The fix is chmod, not another copy.
    assert_eq!(f["error"]["code"], "io_error", "{v}");
    let message = f["error"]["message"].as_str().unwrap();
    assert!(message.contains("Permission denied"), "{message}");
    assert!(!message.contains("MP4 structure"), "{message}");
    assert!(f.get("report").is_none(), "{v}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn long_box_lists_are_cut_and_stereo_modes_are_names() {
    let dir = tmp("shapes-mp4");
    let (good, _) = clip(&dir, FrameRate::FPS_25);
    let mut f = std::fs::read(&good).unwrap();
    // A hundred empty boxes after the rest, as a fragmented recording has
    // a `moof` and an `mdat` per fragment.
    for _ in 0..100 {
        f.extend_from_slice(b"\0\0\0\x08free");
    }
    // A stereo mode the specification doesn't define.
    let at = f.windows(4).position(|w| w == b"st3d").unwrap() + 8;
    assert_eq!(f[at], 0);
    f[at] = 7;
    let odd = dir.join("odd.mp4");
    std::fs::write(&odd, &f).unwrap();

    let (status, v) = probe_json(&[&good, &odd]);
    assert_eq!(status, Some(0), "{v}");
    let report = |i: usize| &v["result"]["files"][i]["report"];
    let (mp4, odd_mp4) = (&report(0)["mp4"], &report(1)["mp4"]);
    assert_eq!(mp4["top_level"].as_array().unwrap().len(), 4, "{mp4}");
    assert_eq!(mp4["top_level_omitted"], 0);
    let listed = odd_mp4["top_level"].as_array().unwrap();
    assert_eq!(listed.len(), 64);
    assert_eq!(listed[..4], mp4["top_level"].as_array().unwrap()[..]);
    assert_eq!(odd_mp4["top_level_omitted"], 104 - 64);
    // Text lists every box, as before.
    let out = spherecut(&[OsStr::new("probe"), odd.as_os_str()]);
    assert_eq!(text(&out.stdout).matches(" free").count(), 101);

    let v2 = |i: usize| &report(i)["streams"][0]["spherical"]["v2"];
    assert_eq!(v2(0)["stereo"], "mono");
    assert_eq!(v2(0)["stereo_value"], 0);
    assert_eq!(v2(1)["stereo"], "unknown");
    assert_eq!(v2(1)["stereo_value"], 7);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_full_check_of_a_fragmented_file_leaves_out_its_fragments() {
    let dir = tmp("fragmented");
    let (good, _) = clip(&dir, FrameRate::FPS_25);
    let frag = dir.join("fragmented.mp4");
    fragmented(&good, &frag);
    let mut f = std::fs::read(&frag).unwrap();
    // The later half of the fragments' samples, moved far past the end of
    // the file, which loses frames: each `trun`'s data offset (flag 0x1,
    // after the version, flags and sample count).
    let truns: Vec<usize> = (0..f.len() - 4)
        .filter(|&i| &f[i..i + 4] == b"trun")
        .collect();
    assert!(truns.len() > 4, "{} truns", truns.len());
    for &trun in &truns[truns.len() / 2..] {
        assert_eq!(f[trun + 7] & 1, 1, "no data offset");
        f[trun + 12..trun + 16].copy_from_slice(&0x7000_0000u32.to_be_bytes());
    }
    let moved = dir.join("moved.mp4");
    std::fs::write(&moved, &f).unwrap();

    let (status, v) = probe_json(&[&frag, &moved]);
    assert_eq!(status, Some(0), "{v}");
    for file in v["result"]["files"].as_array().unwrap() {
        let report = &file["report"];
        // "full" is every top-level box and `moov`'s sample tables, which
        // a fragmented file leaves empty; its fragments' `trun`s are not
        // checked, as docs/cli-json.md says. Checking them would add
        // damage, which the contract allows within its version.
        assert_eq!(report["structure"], serde_json::json!({"check": "full"}));
        assert_eq!(report["damage"], serde_json::json!([]), "{file}");
        let boxes = &report["mp4"]["top_level"];
        let moofs = boxes.as_array().unwrap().iter().filter(|b| b[0] == "moof");
        assert!(moofs.count() > 1, "{boxes}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn colour_and_field_order_are_ffmpegs_names_not_null() {
    let dir = tmp("colour");
    let (tagged, _) = clip(&dir, FrameRate::FPS_25);
    let untagged = untagged_clip(&dir);
    // Its codec setup is damaged, so FFmpeg knows no chroma location or
    // field order.
    let no_setup = dir.join("bad-codec-config.mp4");
    let (_, v) = probe_json(&[&tagged, &untagged, &no_setup]);
    let video = |i: usize| &v["result"]["files"][i]["report"]["streams"][0]["video"];
    let color = |i: usize| {
        let c = &video(i)["color"];
        [
            "range",
            "matrix",
            "primaries",
            "transfer",
            "chroma_location",
        ]
        .map(|k| c[k].as_str().unwrap_or_else(|| panic!("{k}: {v}")))
    };
    assert_eq!(color(0), ["tv", "bt709", "bt709", "bt709", "center"]);
    assert_eq!(video(0)["field_order"], "progressive");
    // What the file doesn't say is FFmpeg's `unknown`, as ffprobe prints
    // it, not null.
    assert_eq!(color(1)[..4], ["unknown"; 4], "{v}");
    assert_eq!(color(2)[4], "unspecified", "{v}");
    assert_eq!(video(2)["field_order"], "unknown", "{v}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn problems_carry_codes() {
    let dir = tmp("problems");
    let (good, _) = clip(&dir, FrameRate::FPS_25);
    let mut f = std::fs::read(&good).unwrap();
    // A first box FFmpeg reads past: a warning, not damage.
    f[4..8].copy_from_slice(b"ftyq");
    // A sample entry of a codec FFmpeg doesn't know.
    let at = f.windows(4).position(|w| w == b"stsd").unwrap() + 16;
    assert_eq!(&f[at..at + 4], b"avc1");
    f[at..at + 4].copy_from_slice(b"zzzz");
    let odd = dir.join("odd.mp4");
    std::fs::write(&odd, &f).unwrap();
    let large = media::write_mjpeg_declaring(&dir, "large.mp4", 16400, 8200).unwrap();

    let (status, v) = probe_json(&[&odd, &large]);
    assert_eq!(status, Some(0), "{v}");
    let codes = |i: usize| -> Vec<String> {
        v["result"]["files"][i]["report"]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| {
                assert!(has_keys(w, &["code", "message"]));
                w["code"].as_str().unwrap().to_string()
            })
            .collect()
    };
    assert_eq!(codes(0), ["unexpected_first_box", "cannot_decode"], "{v}");
    assert_eq!(codes(1), ["too_large"], "{v}");
    for c in codes(0).iter().chain(&codes(1)) {
        assert!(CODES.contains(&c.as_str()), "{c}");
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// The smoke run's hidden flags (`docs/cli-json.md`): `--smoke` needs
/// its output, the others need `--smoke`, and with no display the run
/// exits 3 as the GUI does, before any window.
#[test]
fn the_smoke_flags_need_their_output_and_a_display() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_spherecut"))
            .args(args)
            .env_remove("SPHERECUT_LOG")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("WAYLAND_SOCKET")
            .env_remove("DISPLAY")
            .output()
            .unwrap()
    };
    for args in [
        &["--smoke", "clip.mp4"][..],
        &["--smoke-out", "s.json"],
        &[
            "--smoke",
            "clip.mp4",
            "--smoke-out",
            "s.json",
            "--smoke-seconds",
            "0",
        ],
        &["--smoke", "clip.mp4", "--smoke-out", "s.json", "other.mp4"],
    ] {
        let out = run(args);
        assert_eq!(
            out.status.code(),
            Some(2),
            "{args:?}: {}",
            text(&out.stderr)
        );
    }
    let dir = tmp("smoke");
    let json = dir.join("s.json");
    let out = run(&[
        "--smoke",
        "clip.mp4",
        "--smoke-out",
        json.to_str().unwrap(),
        "--smoke-seconds",
        "2.5",
    ]);
    assert_eq!(out.status.code(), Some(3), "{}", text(&out.stderr));
    assert!(
        text(&out.stderr).contains("no display"),
        "{}",
        text(&out.stderr)
    );
    assert!(!json.exists());
    // The decode-behind run's flags (D40) need --smoke too, and so do
    // a camera's file's (M3.10): a usage error that names `--smoke` among
    // the arguments not given. Its control, each flag with `--smoke` and
    // without its output, which is a usage error too but names only the
    // output (the M3.10 review's R42).
    let not_given = |out: &Output| -> Vec<String> {
        let err = text(&out.stderr);
        err.split_once("not provided:")
            .map(|(_, rest)| {
                rest.lines()
                    .skip(1)
                    .take_while(|l| l.starts_with("  "))
                    .map(|l| l.trim().to_string())
                    .collect()
            })
            .unwrap_or_default()
    };
    let needs_smoke = |out: &Output| {
        if out.status.code() == Some(2) && not_given(out).iter().any(|a| a == "--smoke <CLIP>") {
            Ok(())
        } else {
            Err(format!(
                "exit {:?}, not given {:?}",
                out.status.code(),
                not_given(out)
            ))
        }
    };
    for args in [
        &["--smoke-decoder", "vaapi"][..],
        &["--smoke-decode-floor-ms", "50"],
        &["--smoke-control-ui-waits"],
        &["--smoke-raw-lenses"],
        &["--smoke-yaw", "90"],
        &["--smoke-seam-drag", "0.2"],
        &["--smoke-exposure"],
    ] {
        let out = run(args);
        needs_smoke(&out).unwrap_or_else(|e| panic!("{args:?}: {e}: {}", text(&out.stderr)));
        let with_smoke = [&["--smoke", "clip.mp4"][..], args].concat();
        let why = must_fail(
            &format!("{args:?} with --smoke and no output"),
            needs_smoke(&run(&with_smoke)),
        );
        assert_eq!(why, "exit Some(2), not given [\"--smoke-out <JSON>\"]");
    }
    // With it they parse, and the run ends where every smoke run does
    // without a display.
    let with = |extra: &[&str]| {
        let mut args = vec!["--smoke", "clip.mp4", "--smoke-out", json.to_str().unwrap()];
        args.extend_from_slice(extra);
        run(&args)
    };
    let parses =
        |out: &Output| out.status.code() == Some(3) && text(&out.stderr).contains("no display");
    for extra in [
        &[
            "--smoke-decoder",
            "vaapi",
            "--smoke-decode-floor-ms",
            "50",
            "--smoke-control-ui-waits",
        ][..],
        &["--smoke-decoder", "auto"],
        &["--smoke-decoder", "software"],
        &["--smoke-decoder", "vulkan"],
        &["--smoke-decode-floor-ms", "1"],
        &["--smoke-decode-floor-ms", "500"],
        &["--smoke-raw-lenses"],
        &["--smoke-yaw", "90"],
        // A negative yaw is a number, not a flag.
        &["--smoke-yaw", "-90"],
        &["--smoke-yaw", "-90", "--smoke-raw-lenses"],
        // The seam drag's degrees (M3.13), either way, and beside the
        // yaw that turns the view onto the seam.
        &["--smoke-seam-drag", "0.2"],
        &["--smoke-seam-drag", "-0.2"],
        &["--smoke-seam-drag", "0.2", "--smoke-yaw", "90"],
        &["--smoke-exposure", "--smoke-yaw", "90"],
    ] {
        let out = with(extra);
        assert!(parses(&out), "{extra:?}: {}", text(&out.stderr));
    }
    // The parser's controls: a floor out of its range, or a decoder it
    // doesn't know, is a usage error.
    for (name, extra) in [
        ("a decode floor of 0 ms", ["--smoke-decode-floor-ms", "0"]),
        (
            "a decode floor of 501 ms",
            ["--smoke-decode-floor-ms", "501"],
        ),
        ("a decoder named nonesuch", ["--smoke-decoder", "nonesuch"]),
        ("a yaw that isn't a number", ["--smoke-yaw", "left"]),
        ("a yaw that isn't finite", ["--smoke-yaw", "inf"]),
        (
            "a seam drag that isn't a number",
            ["--smoke-seam-drag", "up"],
        ),
        (
            "a seam drag that isn't finite",
            ["--smoke-seam-drag", "inf"],
        ),
    ] {
        let out = with(&extra);
        must_fail(name, parses(&out));
        assert_eq!(out.status.code(), Some(2), "{name}: {}", text(&out.stderr));
    }
    assert!(!json.exists());
    // Hidden from the help: no `--smoke` at all, which holds for every
    // smoke flag. Its control, the help with one of them listed.
    let hidden = |help: &str| help.contains("--adapter") && !help.contains("--smoke");
    let help = text(&run(&["--help"]).stdout);
    assert!(hidden(&help), "{help}");
    must_fail(
        "the help listing --smoke-yaw",
        hidden(&format!("{help}\n      --smoke-yaw <DEG>\n")),
    );
}

#[test]
fn usage_errors_under_json_are_a_document_and_exit_2() {
    // (arguments, the schema of the document)
    let cases: &[(&[&str], &str)] = &[
        (&["probe", "--json"], "spherecut.probe/1"),
        (
            &["probe", "--json", "--frobnicate", "x.mp4"],
            "spherecut.probe/1",
        ),
        (&["doctor", "--json", "--render-node"], "spherecut.doctor/1"),
        (&["doctor", "--json", "extra"], "spherecut.doctor/1"),
        (&["--json"], "spherecut/1"),
        (&["frobnicate", "--json"], "spherecut/1"),
    ];
    for (args, schema) in cases {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let out = spherecut(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let v = document(&out.stdout);
        assert!(has_keys(&v, &["schema", "ok", "error", "warnings"]), "{v}");
        assert_eq!(v["schema"], *schema, "{args:?}");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], "usage");
        let message = v["error"]["message"].as_str().unwrap();
        // clap's words, which end by pointing to --help.
        assert!(message.ends_with("try '--help'."), "{message}");
        assert!(!message.starts_with("error:"), "{message}");
        // And clap's own words for people, on stderr.
        assert!(text(&out.stderr).starts_with("error: "), "{args:?}");
    }

    // Without --json, it is clap's text alone.
    let out = spherecut(&[OsStr::new("probe")]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    assert!(
        text(&out.stderr).contains("the following required arguments were not provided"),
        "{}",
        text(&out.stderr)
    );
    // Help is text, with --json too, and is no failure.
    let out = spherecut(&["probe", "--json", "--help"].map(OsStr::new));
    assert_eq!(out.status.code(), Some(0));
    assert!(text(&out.stdout).contains("Usage: spherecut probe"));
    // After `--`, `--json` is a file name, and it isn't there.
    let out = spherecut(&["probe", "--", "--json"].map(OsStr::new));
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    assert!(text(&out.stderr).contains("--json: No such file"));
}

#[test]
fn stdout_carries_only_the_document_whatever_the_log_says() {
    let dir = tmp("log");
    let (good, _) = clip(&dir, FrameRate::FPS_25);
    let out = Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .args(["probe", "--json"])
        .arg(&good)
        .env("SPHERECUT_LOG", "trace")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(document(&out.stdout)["ok"], true);
    // The log went to stderr.
    assert!(
        text(&out.stderr).contains(" ffmpeg: "),
        "{}",
        text(&out.stderr)
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_panic_is_one_internal_document_and_exit_1() {
    // Debug builds panic on SPHERECUT_DEBUG_PANIC, on the main thread or
    // on another; release builds have no such switch.
    let dir = tmp("panic");
    let (good, _) = clip(&dir, FrameRate::FPS_25);
    let run = |how: &str, args: &[&OsStr]| {
        Command::new(env!("CARGO_BIN_EXE_spherecut"))
            .args(args)
            .env_remove("SPHERECUT_LOG")
            .env("SPHERECUT_DEBUG_PANIC", how)
            .output()
            .unwrap()
    };
    let probe = [OsStr::new("probe"), OsStr::new("--json"), good.as_os_str()];
    // As probe starts to run, on its thread or another, and while a
    // command line that doesn't parse (no file) is reported, which is
    // before any command runs.
    let cases: [(&str, &[&OsStr]); 3] =
        [("main", &probe), ("thread", &probe), ("usage", &probe[..2])];
    for (how, args) in cases {
        let out = run(how, args);
        let v = document(&out.stdout);
        if !cfg!(debug_assertions) {
            let usage = how == "usage";
            assert_eq!(out.status.code(), Some(if usage { 2 } else { 0 }), "{v}");
            assert_eq!(v["ok"], !usage);
            continue;
        }
        assert_eq!(out.status.code(), Some(1), "{how}: {v}");
        assert!(
            has_keys(&v, &["schema", "ok", "error", "warnings"]),
            "{how}: {v}"
        );
        assert_eq!(v["schema"], "spherecut.probe/1");
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], "internal");
        let message = v["error"]["message"].as_str().unwrap();
        assert!(message.starts_with("spherecut panicked at "), "{message}");
        assert!(
            message.contains(&format!("SPHERECUT_DEBUG_PANIC={how}")),
            "{message}"
        );
        // Rust's own report, for people.
        let stderr = text(&out.stderr);
        assert!(stderr.contains("panicked at"), "{stderr}");
    }
    // Without --json, a panic is Rust's.
    if cfg!(debug_assertions) {
        let out = run("main", &[probe[0], probe[2]]);
        assert_eq!(out.status.code(), Some(101));
        assert!(out.stdout.is_empty(), "{}", text(&out.stdout));
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_closed_stdout_keeps_the_exit_status() {
    let dir = tmp("closed");
    let (good, bad) = clip(&dir, FrameRate::FPS_25);
    for (files, status) in [(vec![&good], 0), (vec![&good, &bad[0]], 1)] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_spherecut"))
            .args(["probe", "--json"])
            .args(&files)
            .env_remove("SPHERECUT_LOG")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // Closed before probe has finished, so its one write fails.
        drop(child.stdout.take());
        let out = child.wait_with_output().unwrap();
        let stderr = text(&out.stderr);
        assert_eq!(out.status.code(), Some(status), "{stderr}");
        assert!(!stderr.contains("panicked"), "{stderr}");
        assert!(!stderr.contains("stdout"), "{stderr}");
    }
    // A stdout that can't be written is a failure, said on stderr.
    let out = Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .args(["probe", "--json"])
        .arg(&good)
        .env_remove("SPHERECUT_LOG")
        .stdout(std::fs::File::create("/dev/full").unwrap())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("error: cannot write to stdout"),
        "{}",
        text(&out.stderr)
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn times_and_rationals_read_back_exactly() {
    let dir = tmp("times");
    let (good, _) = clip(&dir, FrameRate::FPS_29_97);
    let (status, v) = probe_json(&[&good]);
    assert_eq!(status, Some(0), "{v}");
    let json = &v["result"]["files"][0]["report"];
    let report = spherecut_media::probe::probe(&good).unwrap();

    let exact = |v: &Value| -> Rational { v.as_str().unwrap().parse().unwrap() };
    // A time is {exact, seconds}; exact reads back to the very value, and
    // seconds is that value as a float.
    let time = |v: &Value| -> Time {
        assert!(has_keys(v, &["exact", "seconds"]), "{v}");
        let t = Time(exact(&v["exact"]));
        assert_eq!(v["seconds"].as_f64().unwrap(), t.to_secs_f64());
        t
    };
    assert_eq!(
        Some(time(&json["container"]["duration"])),
        report.container.duration
    );
    assert_eq!(
        Some(time(&json["container"]["start_time"])),
        report.container.start_time
    );
    let video = &json["streams"][0];
    assert_eq!(video["kind"], "video");
    assert_eq!(Some(time(&video["duration"])), report.streams[0].duration);
    // Rationals are "n/d", or "n" for an integer.
    assert_eq!(video["avg_frame_rate"], "30000/1001");
    assert_eq!(
        Some(exact(&video["avg_frame_rate"])),
        report.streams[0].avg_frame_rate
    );
    assert_eq!(exact(&video["time_base"]), report.streams[0].time_base);
    // Seven frames at 29.97: 7007/30000 s, not 0.2335666... rounded.
    assert_eq!(
        report.streams[0].duration,
        Some(FrameRate::FPS_29_97.frame_to_time(7).unwrap())
    );

    // The shapes themselves, through serde_json, which `--json` uses.
    let t = Time(Rational::new(1001, 30_000).unwrap());
    let s = serde_json::to_string(&t).unwrap();
    assert_eq!(s, r#"{"exact":"1001/30000","seconds":0.03336666666666667}"#);
    assert_eq!(serde_json::from_str::<Time>(&s).unwrap(), t);
    let f = FrameTime::at(FrameRate::FPS_29_97, 3).unwrap();
    let s = serde_json::to_string(&f).unwrap();
    assert_eq!(s, r#"{"exact":"1001/10000","seconds":0.1001,"frame":3}"#);
    assert_eq!(serde_json::from_str::<FrameTime>(&s).unwrap(), f);
    // Without a known index (a variable-rate stream), `frame` is left out.
    let vfr = FrameTime {
        time: f.time,
        frame: None,
    };
    let s = serde_json::to_string(&vfr).unwrap();
    assert_eq!(s, r#"{"exact":"1001/10000","seconds":0.1001}"#);
    assert_eq!(serde_json::from_str::<FrameTime>(&s).unwrap(), vfr);
    // A null index, as many JSON writers send for one they don't know, is
    // no index; one that isn't a whole number of 0 or more is refused.
    let read = |frame: &str| {
        serde_json::from_str::<FrameTime>(&format!(r#"{{"exact":"1001/10000","frame":{frame}}}"#))
    };
    assert_eq!(read("null").unwrap(), vfr);
    assert_eq!(read("3").unwrap(), f);
    for bad in ["-1", "3.5", r#""3""#] {
        assert!(read(bad).is_err(), "{bad}");
    }
    assert_eq!(
        serde_json::to_string(&FrameRate::FPS_25).unwrap(),
        r#""25""#
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A doctor report with `issues` and nothing else.
fn doctor_report(issues: Vec<Issue>) -> DoctorReport {
    DoctorReport {
        distro: doctor::Distro::Other,
        ffmpeg_version: "6.1.1".into(),
        libraries: BTreeMap::new(),
        hw_device_types: Vec::new(),
        decoders: Vec::new(),
        encoders: Vec::new(),
        gpu: doctor::Gpu {
            render_node: "/dev/dri/renderD128".into(),
            vendor: doctor::Vendor::Unknown,
            vendor_id: None,
        },
        devices: Vec::new(),
        vulkan_devices: Vec::new(),
        zero_copy: false,
        zero_copy_mode: spherecut_media::backend::ZeroCopy::Off,
        decode_checks: Vec::new(),
        encode_checks: Vec::new(),
        export_encoders: Vec::new(),
        issues,
    }
}

fn issue(severity: Severity, what: &str) -> Issue {
    Issue {
        severity,
        what: what.into(),
        impact: "i".into(),
        fix: "f".into(),
    }
}

#[test]
fn doctors_errors_fail_the_run_and_its_warnings_do_not() {
    // This FFmpeg has every decoder doctor requires, so its errors are
    // shown on reports made for the purpose, through what the binary
    // runs.
    let warned = doctor_report(vec![
        issue(Severity::Warning, "no GPU"),
        issue(Severity::Info, "a note"),
    ]);
    let (env, exit) = contract::doctor(&warned);
    assert_eq!(exit, Exit::Ok);
    let v: Value = serde_json::from_str(&env.to_line().unwrap()).unwrap();
    assert!(has_keys(&v, &["schema", "ok", "result", "warnings"]));
    assert_eq!(v["ok"], true);

    let failed = doctor_report(vec![
        issue(Severity::Warning, "no GPU"),
        issue(Severity::Error, "FFmpeg has no HEVC decoder"),
        issue(Severity::Error, "FFmpeg has no AAC decoder"),
    ]);
    let (env, exit) = contract::doctor(&failed);
    assert_eq!(exit, Exit::Failed);
    let line = env.to_line().unwrap();
    assert_eq!(line.matches('\n').count(), 1);
    let v: Value = serde_json::from_str(&line).unwrap();
    assert!(has_keys(
        &v,
        &["schema", "ok", "result", "error", "warnings"]
    ));
    assert_eq!(v["schema"], "spherecut.doctor/1");
    assert_eq!(v["ok"], false);
    assert_eq!(v["error"]["code"], "doctor_errors");
    assert_eq!(
        v["error"]["message"],
        "doctor found 2 errors: FFmpeg has no HEVC decoder; FFmpeg has no AAC decoder"
    );
    // The report comes with the error.
    assert_eq!(v["result"]["issues"][1]["severity"], "error");

    // The binary, on whatever this machine has: it exits 1 exactly when a
    // problem is an error, in JSON and in text.
    // A node that isn't there, in no directory of its own to clean up.
    let node = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "contract-{}-no-such-renderD128",
        std::process::id()
    ));
    let args = [
        OsStr::new("doctor"),
        OsStr::new("--render-node"),
        node.as_os_str(),
    ];
    let json = spherecut(&[&args[..], &[OsStr::new("--json")]].concat());
    let v = document(&json.stdout);
    let errors = v["result"]["issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|i| i["severity"] == "error");
    assert_eq!(json.status.code(), Some(if errors { 1 } else { 0 }), "{v}");
    assert_eq!(v["ok"], !errors);
    assert_eq!(v.get("error").is_some(), errors);
    let text_run = spherecut(&args);
    assert_eq!(text_run.status.code(), json.status.code());
}

// ---------------------------------------------------------------------
// frame

/// A small spherical clip, for `frame`.
fn sphere_clip(dir: &Path) -> PathBuf {
    let spec = Spec {
        name: "sphere".into(),
        pattern: Pattern::Grid,
        width: 256,
        height: 128,
        rate: FrameRate::FPS_25,
        frames: 3,
        codec: Codec::H264,
        spherical: true,
        ..Spec::default()
    };
    media::write(&spec, dir).unwrap()
}

/// `spherecut frame CLIP -o OUT --json ARGS` with `env` added and nothing
/// else from the environment steering it: its status, document and
/// stderr.
fn frame_json(
    clip: &Path,
    out: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> (Option<i32>, Value, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_spherecut"));
    cmd.arg("frame")
        .arg(clip)
        .arg("-o")
        .arg(out)
        .arg("--json")
        .args(args)
        .env_remove("SPHERECUT_LOG")
        .env_remove("SPHERECUT_ADAPTER");
    for (k, v) in env {
        cmd.env(k, v);
    }
    let o = cmd.output().unwrap();
    (o.status.code(), document(&o.stdout), text(&o.stderr))
}

#[test]
fn frame_documents_have_the_envelope_too() {
    let dir = tmp("frame-envelope");
    let clip = sphere_clip(&dir);
    let out = dir.join("out.png");

    let (status, v, stderr) = frame_json(
        &clip,
        &out,
        &[
            "--adapter",
            "cpu",
            "--decoder",
            "software",
            "--size",
            "64x32",
        ],
        &[],
    );
    assert_eq!(status, Some(0), "{v} {stderr}");
    assert!(has_keys(&v, &["schema", "ok", "result", "warnings"]), "{v}");
    assert_eq!(v["schema"], "spherecut.frame/1");
    assert_eq!(v["ok"], true);
    assert_eq!(v["warnings"], serde_json::json!([]));
    let r = &v["result"];
    let fields = [
        "output",
        "frame",
        "requested",
        "exactness",
        "size",
        "depth",
        "view",
        "filter",
        "renderer",
        "decode",
        "gpu",
        "color",
        "source",
        "sequence",
        "stitch",
    ];
    assert!(has_keys(r, &fields), "{r}");
    assert_eq!(r["output"], out.to_str().unwrap());
    // Only `--project` renders a sequence's frame, and only a camera's
    // pair of lenses a stitch.
    assert_eq!(r["sequence"], Value::Null);
    assert_eq!(r["stitch"], Value::Null);
    assert!(has_keys(&r["frame"], &["pts", "time"]), "{r}");
    assert!(
        has_keys(&r["frame"]["time"], &["exact", "seconds", "frame"]),
        "{r}"
    );
    assert!(has_keys(&r["requested"], &["exact", "seconds"]), "{r}");
    assert_eq!(r["exactness"], "exact");
    assert_eq!(r["size"], serde_json::json!({"width": 64, "height": 32}));
    assert_eq!(r["depth"], 8);
    assert!(
        has_keys(
            &r["view"],
            &[
                "yaw",
                "pitch",
                "roll",
                "fov",
                "projection",
                "morph_to",
                "morph"
            ]
        ),
        "{r}"
    );
    assert_eq!(r["view"]["projection"], "rectilinear");
    assert_eq!(r["view"]["morph_to"], Value::Null);
    assert_eq!(r["filter"], "iso");
    assert_eq!(r["renderer"], "gpu");
    // Software as asked: in system memory, and no fallback to report.
    assert_eq!(
        r["decode"],
        serde_json::json!({"path": "software", "transfer": "system"})
    );
    assert!(
        has_keys(&r["gpu"], &["name", "driver", "driver_info", "device_type"]),
        "{r}"
    );
    assert_eq!(r["gpu"]["device_type"], "cpu");
    assert!(
        has_keys(
            &r["color"],
            &[
                "codes",
                "range",
                "matrix",
                "transfer",
                "primaries",
                "siting",
                "assumed"
            ]
        ),
        "{r}"
    );
    assert!(
        has_keys(&r["source"], &["stream", "codec", "size", "pix_fmt"]),
        "{r}"
    );
    assert_eq!(r["source"]["codec"], "h264");

    // `auto` with no render node goes on in software and says why; the
    // CPU reference renders with no adapter.
    let (status, v, _) = frame_json(
        &clip,
        &out,
        &[
            "--reference",
            "--size",
            "64x32",
            "--overwrite",
            "--render-node",
            "/nonexistent",
        ],
        &[],
    );
    assert_eq!(status, Some(0), "{v}");
    let r = &v["result"];
    assert_eq!(r["renderer"], "reference");
    assert_eq!(r["gpu"], Value::Null);
    assert_eq!(
        r["decode"],
        serde_json::json!({
            "path": "software",
            "transfer": "system",
            "fallback": {
                "from": "vaapi",
                "code": "hw_unavailable",
                "reason": "no VA-API device: no render node at /nonexistent",
            },
        })
    );

    // A failure: no result, and an error naming the file; a usage error
    // names none.
    // (The output is checked first: it mustn't be there.)
    std::fs::remove_file(&out).unwrap();
    let (status, v, _) = frame_json(&dir.join("missing.mp4"), &out, &["--adapter", "cpu"], &[]);
    assert_eq!(status, Some(1), "{v}");
    assert!(has_keys(&v, &["schema", "ok", "error", "warnings"]), "{v}");
    assert_eq!(v["ok"], false);
    assert!(has_keys(&v["error"], &["code", "message", "path"]), "{v}");
    assert_eq!(v["error"]["code"], "not_found");
    let (status, v, _) = frame_json(&clip, &out, &["--size", "1x1"], &[]);
    assert_eq!(status, Some(2), "{v}");
    assert!(has_keys(&v["error"], &["code", "message"]), "{v}");
    std::fs::remove_dir_all(&dir).ok();
}

/// frame's exit statuses 0 to 3 (4 is SIGINT's, below), each with its
/// document: no adapter at all, by running the child with
/// `VK_DRIVER_FILES` pointing at no ICD, and no VA-API device. The
/// usage errors M3.5 adds are held to the exit table's status 2 too:
/// `--fov` and `--morph-to` under `--projection equirect`, `--morph-to
/// equirect`, and a pair's flag on a file that isn't a pair. A camera's
/// pair decodes as a one-stream file does (M3.7): a hardware decoder
/// that isn't there is exit 3, `hw_unavailable`, stitched on the GPU or
/// under `--reference`.
#[test]
fn frame_exits_0_to_3_with_one_document_each() {
    let dir = tmp("frame-exits");
    let clip = sphere_clip(&dir);
    let out = dir.join("out.png");
    let no_icd = dir.join("no-such-icd.json");
    let no_icd = no_icd.to_str().unwrap();
    // (arguments, environment, status, code)
    type Row<'a> = (&'a [&'a str], &'a [(&'a str, &'a str)], i32, &'a str);
    let rows: &[Row] = &[
        (&["--adapter", "cpu", "--size", "64x32"], &[], 0, ""),
        (
            &["--adapter", "cpu", "--frame", "3"],
            &[],
            1,
            "out_of_range",
        ),
        (&["--size", "1x1"], &[], 2, "usage"),
        // M3.5's: the whole sphere takes no --fov and morphs to nothing,
        // nothing morphs to it, and a pair's flag needs a pair, which
        // the equirect clip isn't.
        (
            &["--projection", "equirect", "--fov", "90"],
            &[],
            2,
            "usage",
        ),
        (
            &[
                "--projection",
                "equirect",
                "--morph-to",
                "fisheye",
                "--morph",
                "1",
            ],
            &[],
            2,
            "usage",
        ),
        (&["--morph-to", "equirect", "--morph", "1"], &[], 2, "usage"),
        (&["--adapter", "cpu", "--lens", "0"], &[], 2, "usage"),
        (
            &["--size", "64x32"],
            &[("VK_DRIVER_FILES", no_icd), ("VK_ICD_FILENAMES", no_icd)],
            3,
            "no_gpu",
        ),
        (
            &[
                "--adapter",
                "cpu",
                "--decoder",
                "vaapi",
                "--render-node",
                "/nonexistent",
            ],
            &[],
            3,
            "hw_unavailable",
        ),
    ];
    for (args, env, status, code) in rows {
        std::fs::remove_file(&out).ok();
        let (got, v, stderr) = frame_json(&clip, &out, args, env);
        assert_eq!(got, Some(*status), "{args:?}: {v} {stderr}");
        assert_eq!(v["schema"], "spherecut.frame/1");
        assert_eq!(v["ok"], *status == 0, "{v}");
        assert_eq!(out.exists(), *status == 0, "{args:?}");
        if *status != 0 {
            assert_eq!(v["error"]["code"], *code, "{args:?}: {v}");
        }
    }
    let (_, v, _) = frame_json(
        &clip,
        &out,
        &[],
        &[("VK_DRIVER_FILES", no_icd), ("VK_ICD_FILENAMES", no_icd)],
    );
    let m = v["error"]["message"].as_str().unwrap();
    assert!(m.contains("spherecut doctor"), "{m}");
    // A camera's pair decodes as a one-stream file does: VA-API on a
    // render node that isn't there is exit 3, hw_unavailable, as the
    // clip's row above, on the GPU and under --reference. The control:
    // --decoder software renders.
    let pair = insv::master(&dir, insv::MASTER, None).path;
    let missing = ["--decoder", "vaapi", "--render-node", "/nonexistent"];
    let software = ["--decoder", "software"];
    for (renderer, decoder, status, code) in [
        ("--adapter", &missing[..], 3, "hw_unavailable"),
        ("--reference", &missing[..], 3, "hw_unavailable"),
        ("--reference", &software[..], 0, ""),
    ] {
        std::fs::remove_file(&out).ok();
        let mut args = match renderer {
            "--adapter" => vec!["--adapter", "cpu"],
            _ => vec!["--reference"],
        };
        args.extend(["--size", "64x32"]);
        args.extend_from_slice(decoder);
        let (got, v, stderr) = frame_json(&pair, &out, &args, &[]);
        assert_eq!(got, Some(status), "{args:?}: {v} {stderr}");
        assert_eq!(out.exists(), status == 0, "{args:?}");
        if status != 0 {
            assert_eq!(v["error"]["code"], code, "{args:?}: {v}");
            assert_eq!(contract::frame_exit(code) as i32, status, "{args:?}");
        }
    }
    std::fs::remove_dir_all(&dir).ok();
}

/// `long-gop` (M1 plan section 14): 1920x960 lossless HEVC in one GOP of
/// `frames` frames, so that a seek to the last decodes every one. The
/// grid moves 2 pixels a frame, so that no two frames are alike.
fn long_gop(dir: &Path, frames: u32) -> PathBuf {
    let (w, h) = (1920usize, 960usize);
    let img = render_equirect(Pattern::Grid, w as u32, h as u32, 0, 1);
    let yuv::YuvPlanes::U8(base) = yuv::to_yuv420(&img, 8) else {
        unreachable!()
    };
    let params = format!(
        "lossless=1:keyint={frames}:min-keyint={frames}:scenecut=0:bframes=0:log-level=error"
    );
    let settings = VideoSettings {
        encoder: "libx265".into(),
        width: w as u32,
        height: h as u32,
        rate: FrameRate::FPS_30,
        layout: PixelLayout::Yuv420p,
        options: vec![
            ("preset".into(), "ultrafast".into()),
            ("x265-params".into(), params),
        ],
        color: ColorTags::BT709_LIMITED,
        edit_start: 0,
        time_base: None,
        crop_left: 0,
        device: None,
    };
    let path = dir.join(format!("long-gop-{frames}.mp4"));
    let mut wr = Mp4Writer::create(&path, &settings, None).unwrap();
    // Rolled left by `by` columns.
    let roll = |p: &[u8], pw: usize, by: usize| -> Vec<u8> {
        let mut p = p.to_vec();
        for row in p.chunks_mut(pw) {
            row.rotate_left(by % pw);
        }
        p
    };
    for i in 0..frames as usize {
        let planes = [
            roll(&base[0], w, 2 * i),
            roll(&base[1], w / 2, i),
            roll(&base[2], w / 2, i),
        ];
        wr.push_video(&yuv::YuvPlanes::U8(planes)).unwrap();
    }
    wr.finish().unwrap()
}

/// `frame` on `clip`'s last frame with the log on stderr, running: the
/// child, when it logged that it is seeking, and its stderr once it ends.
fn seek_to_last(
    clip: &Path,
    out: &Path,
    frames: u32,
) -> (
    std::process::Child,
    std::sync::mpsc::Receiver<Instant>,
    std::thread::JoinHandle<String>,
) {
    use std::io::BufRead;
    let mut child = Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .arg("frame")
        .arg(clip)
        .arg("-o")
        .arg(out)
        .args([
            "--json",
            "--equirect",
            "--adapter",
            "cpu",
            "--size",
            "64x32",
        ])
        .args(["--frame", &(frames - 1).to_string()])
        .env("SPHERECUT_LOG", "info")
        .env_remove("SPHERECUT_ADAPTER")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut all = String::new();
        for line in std::io::BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if line.contains("seeking to") {
                let _ = tx.send(Instant::now());
            }
            all.push_str(&line);
            all.push('\n');
        }
        all
    });
    (child, rx, reader)
}

/// Ctrl+C 300 ms into a seek on `long-gop` (M1 plan section 14): exit 4,
/// one `cancelled` document, no output and no temporary file, well
/// before the seek would have ended. The clip is written longer where
/// the whole seek takes under twice the 300 ms, so that the signal always
/// comes in the middle of it.
#[test]
fn sigint_during_a_seek_cancels_with_exit_4() {
    use std::time::Duration;
    let dir = tmp("sigint");
    let whole = dir.join("whole.png");
    let mut frames = 600;
    let (clip, full) = loop {
        let clip = long_gop(&dir, frames);
        let (child, seeking, log) = seek_to_last(&clip, &whole, frames);
        let at = seeking.recv_timeout(Duration::from_secs(60));
        let o = child.wait_with_output().unwrap();
        let full = at.map(|at| at.elapsed());
        let log = log.join().unwrap();
        assert_eq!(o.status.code(), Some(0), "{log}");
        let full = full.unwrap_or_else(|e| panic!("no seek logged ({e}): {log}"));
        // Out of the way of the next, longer clip's run.
        std::fs::remove_file(&whole).unwrap();
        if full >= Duration::from_millis(600) || frames >= 4800 {
            break (clip, full);
        }
        std::fs::remove_file(&clip).ok();
        frames *= 2;
    };
    assert!(
        full >= Duration::from_millis(600),
        "the whole seek took {full:?}"
    );

    let out = dir.join("out.png");
    let (child, seeking, log) = seek_to_last(&clip, &out, frames);
    let Ok(at) = seeking.recv_timeout(Duration::from_secs(60)) else {
        let o = child.wait_with_output().unwrap();
        panic!(
            "no seek logged ({:?}): {}",
            o.status.code(),
            log.join().unwrap()
        );
    };
    std::thread::sleep(Duration::from_millis(300).saturating_sub(at.elapsed()));
    let kill = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let sent = Instant::now();
    let o = child.wait_with_output().unwrap();
    let after = sent.elapsed();
    eprintln!("{frames} frames: the whole seek took {full:?}; stopped {after:?} after SIGINT");
    let log = log.join().unwrap();
    assert_eq!(o.status.code(), Some(4), "{log}");
    let v = document(&o.stdout);
    assert!(has_keys(&v, &["schema", "ok", "error", "warnings"]), "{v}");
    assert_eq!(v["schema"], "spherecut.frame/1");
    assert_eq!(v["error"]["code"], "cancelled", "{v}");
    assert_eq!(v["error"]["message"], "interrupted: no frame written");
    assert!(log.contains("interrupted: stopping"), "{log}");
    assert!(!out.exists());
    let temps: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| spherecut_core::fs::is_temp_name(&e.file_name().to_string_lossy()))
        .collect();
    assert!(temps.is_empty(), "{temps:?}");
    // It stopped well before the seek's end, which was 300 ms on.
    assert!(
        after + Duration::from_millis(300) < full,
        "stopped {after:?} after the signal; the whole seek takes {full:?}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A SIGINT that frame starts with ignored stays ignored, as a shell
/// starts a background job (`spherecut frame … &`) or a program that
/// protects its child: no handler replaces it (D27), and the run goes on
/// through a Ctrl+C meant for the foreground and writes its frame.
#[test]
fn an_ignored_sigint_stays_ignored() {
    use std::io::BufRead;
    use std::time::Duration;
    let dir = tmp("sigint-ignored");
    let clip = sphere_clip(&dir);
    let out = dir.join("out.png");
    // A render that lavapipe takes a second or more over, so that the run
    // is still going once it has logged its seek.
    let mut child = Command::new("sh")
        .args(["-c", "trap '' INT; exec \"$0\" \"$@\""])
        .arg(env!("CARGO_BIN_EXE_spherecut"))
        .arg("frame")
        .arg(&clip)
        .arg("-o")
        .arg(&out)
        .args(["--json", "--adapter", "cpu", "--size", "8192x4096"])
        .env("SPHERECUT_LOG", "info")
        .env_remove("SPHERECUT_ADAPTER")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let log = std::thread::spawn(move || {
        let mut all = String::new();
        for line in std::io::BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if line.contains("seeking to") {
                let _ = tx.send(());
            }
            all.push_str(&line);
            all.push('\n');
        }
        all
    });
    if rx.recv_timeout(Duration::from_secs(60)).is_err() {
        let o = child.wait_with_output().unwrap();
        panic!(
            "no seek logged ({:?}): {}",
            o.status.code(),
            log.join().unwrap()
        );
    }
    // SIGINT is signal 2: bit 1 of the masks.
    let status = std::fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap();
    let mask = |key: &str| {
        let line = status.lines().find(|l| l.starts_with(key)).unwrap();
        u64::from_str_radix(line[key.len()..].trim(), 16).unwrap()
    };
    let state = status.lines().find(|l| l.starts_with("State:")).unwrap();
    assert!(
        !state.contains('Z'),
        "the run ended too soon to look at: {state}"
    );
    assert_eq!(mask("SigIgn:") & 2, 2, "{status}");
    assert_eq!(mask("SigCgt:") & 2, 0, "{status}");
    let kill = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let o = child.wait_with_output().unwrap();
    let log = log.join().unwrap();
    assert_eq!(o.status.code(), Some(0), "{log}");
    let v = document(&o.stdout);
    assert_eq!(v["ok"], true, "{v}");
    assert!(out.exists());
    assert!(!log.contains("interrupted"), "{log}");
    std::fs::remove_dir_all(&dir).ok();
}

/// The `rt_sigaction` calls for SIGINT that `args` makes, under strace.
fn sigint_actions(dir: &Path, name: &str, args: &[&OsStr]) -> Vec<String> {
    let log = dir.join(format!("{name}.strace"));
    let out = common::strace(&log, "rt_sigaction")
        .arg(env!("CARGO_BIN_EXE_spherecut"))
        .args(args)
        .env_remove("SPHERECUT_ADAPTER")
        .output()
        .unwrap();
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "{name}: {}",
        text(&out.stderr)
    );
    std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .filter(|l| l.contains("rt_sigaction(SIGINT,"))
        .map(str::to_string)
        .collect()
}

/// probe and doctor keep SIGINT's default action, which ends them at once
/// (and they exit only 0, 1 or 2 otherwise); frame alone installs its
/// handler, once, with `SA_RESETHAND` so that a second Ctrl+C ends it
/// (D27, D28), after asking for the action it started with.
#[test]
fn only_frame_handles_sigint() {
    use std::os::unix::process::ExitStatusExt;
    let dir = tmp("sigint-default");
    let clip = sphere_clip(&dir);
    let out = dir.join("out.png");
    let probe = sigint_actions(&dir, "probe", &["probe".as_ref(), clip.as_os_str()]);
    assert_eq!(probe, Vec::<String>::new());
    let doctor = sigint_actions(&dir, "doctor", &["doctor".as_ref()]);
    assert_eq!(doctor, Vec::<String>::new());
    let frame = sigint_actions(
        &dir,
        "frame",
        &[
            "frame".as_ref(),
            clip.as_os_str(),
            "--adapter".as_ref(),
            "cpu".as_ref(),
            "-o".as_ref(),
            out.as_os_str(),
        ],
    );
    // It asks first, to leave an ignored SIGINT alone
    // (`an_ignored_sigint_stays_ignored`), then sets its handler.
    assert_eq!(frame.len(), 2, "{frame:#?}");
    assert!(
        frame[0].contains("rt_sigaction(SIGINT, NULL, "),
        "{frame:#?}"
    );
    assert!(frame[1].contains("SA_RESETHAND"), "{frame:#?}");
    assert!(frame[1].contains("SA_RESTART"), "{frame:#?}");
    assert!(!frame[1].contains("SIG_DFL") && !frame[1].contains("SIG_IGN"));

    // A probe blocked writing its document to a pipe no one reads ends at
    // the first SIGINT, killed by it.
    // Twice what fills a pipe (64 KiB).
    let probe_json_len = |n: usize| {
        let mut args = vec![OsStr::new("probe"), OsStr::new("--json")];
        args.extend(std::iter::repeat_n(clip.as_os_str(), n));
        spherecut(&args).stdout.len()
    };
    let per_file = probe_json_len(2) - probe_json_len(1);
    let copies = 2 * 65_536 / per_file;
    let mut child = Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .args(["probe", "--json"])
        .args(std::iter::repeat_n(&clip, copies))
        .env_remove("SPHERECUT_LOG")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let wchan = format!("/proc/{}/wchan", child.id());
    let started = Instant::now();
    while !std::fs::read_to_string(&wchan).is_ok_and(|w| w.contains("pipe_write")) {
        assert!(child.try_wait().unwrap().is_none(), "probe ended unblocked");
        assert!(
            started.elapsed().as_secs() < 30,
            "probe never blocked on its stdout"
        );
        std::thread::yield_now();
    }
    let kill = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let status = child.wait().unwrap();
    assert_eq!(status.signal(), Some(2), "{status:?}");
    std::fs::remove_dir_all(&dir).ok();
}

/// Probe on a synthetic `.insv` (synth's trailer, M3 plan 5.4): the CLI's
/// `camera` object gains `serial` and keeps `vendor`, `model`,
/// `firmware`, `layout` and `evidence`; the agent's summary keeps
/// `camera` a name and gains `camera_detail`; both gain `lenses` (with
/// its `binding`), `calibration` (with the snapshot's hash),
/// `geometry`, `companion`, `exposure_entries`, `imu` (M4.9) and
/// `records`, as
/// `docs/cli-json.md` gives them. Each pairs a master by name only with
/// an LRV whose exposure record (4) has lost its last item.
#[test]
fn probe_pins_the_camera_shapes() {
    let started = Instant::now();
    let dir = tmp("camera-shapes");
    let master = insv::master(&dir, insv::MASTER, None);
    let lrv = insv::lrv(&dir, insv::LRV, insv::FRAMES);
    let (plain, _) = clip(&dir, FrameRate::FPS_25);

    // The CLI's report.
    let (status, doc) = probe_json(&[&master.path, &lrv, &plain]);
    assert_eq!(status, Some(0), "{doc}");
    let files = &doc["result"]["files"];
    let (m, l, p) = (
        &files[0]["report"],
        &files[1]["report"],
        &files[2]["report"],
    );
    let cli_report = m;
    // Every field a report had is still there, and the camera's five are
    // added: null for a file that isn't a camera's.
    let old = [
        "path",
        "file_size",
        "container",
        "streams",
        "mp4",
        "camera",
        "structure",
        "damage",
        "warnings",
        "ffmpeg_log",
    ];
    let new = [
        "lenses",
        "calibration",
        "geometry",
        "companion",
        "exposure_entries",
        "imu",
        "records",
    ];
    let all: Vec<&str> = old.iter().chain(&new).copied().collect();
    for r in [m, l, p] {
        assert!(has_keys(r, &all), "{r}");
    }
    for k in new {
        assert_eq!(p[k], Value::Null, "{k}: {p}");
    }
    // The plain clip is tagged equirect, so it has a camera object, but
    // no trailer to give a serial.
    assert_eq!(p["camera"]["serial"], Value::Null, "{p}");
    must_fail("a report with only its old keys", has_keys(m, &old));

    // `camera` keeps its five and gains `serial`, from the trailer.
    let camera = &m["camera"];
    assert!(
        has_keys(
            camera,
            &[
                "vendor", "model", "firmware", "serial", "layout", "evidence"
            ]
        ),
        "{camera}"
    );
    assert_eq!(camera["vendor"], "Insta360");
    assert_eq!(camera["model"], "Insta360 X5");
    assert_eq!(camera["firmware"], "v1.1.22_build1");
    assert_eq!(camera["serial"], "SYNTH00001");
    assert_eq!(camera["layout"], "insta360_dual_fisheye");
    assert_eq!(l["camera"]["layout"], "low_res_companion");

    // The lenses: the master's two tracks, bound as the X5's entry in
    // the geometry table says; none in the LRV's one picture. The
    // geometry is the entry's, the master's and the LRV's, which holds
    // the master's strings.
    let lenses = serde_json::json!({
        "tracks": [0, 1],
        "binding": "reversed",
        "evidence": X5_EVIDENCE,
        "screen_side": null,
    });
    let geometry = serde_json::json!({
        "status": "provisional",
        "evidence": X5_EVIDENCE,
        "notice": null,
    });
    assert_eq!(m["lenses"], lenses);
    must_fail("the LRV's lenses", l["lenses"] == lenses);
    assert_eq!(l["lenses"], Value::Null, "{l}");
    assert_eq!(m["geometry"], geometry);
    assert_eq!(
        l["geometry"], geometry,
        "the LRV holds the master's strings"
    );

    // The calibration, with the snapshot's hash (M3 plan 11.1): FNV-1a 64
    // over the working strings in generation order, each ended by a NUL,
    // by testkit's hasher, which shares no code with core's.
    let [v3, v6] = insv::pats_calibrations().map(|c| print(&c, &insv::planted()));
    let hash = |parts: &[&str]| {
        let mut h = Fnv64::new();
        for part in parts {
            h.write(part.as_bytes()).write(&[0]);
        }
        format!("{:016x}", h.finish())
    };
    let want = serde_json::json!({
        "generations": ["v3", "v6"],
        "in_use": "v6",
        "canvas": [10752, 5376],
        "window": {"src": [5376, 5376], "dst": [5312, 5312], "offset": [0, 0]},
        "hash": hash(&["", "", &v3, &v6]),
    });
    assert_eq!(m["calibration"], want);
    assert_eq!(l["calibration"], want, "the LRV holds the same strings");
    must_fail(
        "the hash without the absent generations' NULs",
        m["calibration"]["hash"] == hash(&[&v3, &v6]).as_str(),
    );

    // The companion, each way, by record 4's bytes.
    let companion = |path: &Path| serde_json::json!({"path": path.to_str().unwrap(), "verified": true, "why": null});
    assert_eq!(m["companion"], companion(&lrv));
    assert_eq!(l["companion"], companion(&master.path));
    assert_eq!(m["exposure_entries"], insv::records().exposure.len());
    let records: Vec<Value> = master
        .layout
        .slots
        .iter()
        .map(|s| serde_json::json!({"id": s.id, "size": s.size}))
        .collect();
    assert_eq!(m["records"], Value::Array(records));
    assert!(m["warnings"].as_array().unwrap().is_empty(), "{m}");

    // The controls: an LRV whose exposure record has lost its last item
    // is paired by name only, a master without calibration strings has
    // none, and one whose strings don't parse has none and a
    // `bad_trailer` warning for each.
    let other = tmp("camera-shapes-other");
    let short = insv::master(&other, insv::MASTER, None);
    let mut cut = insv::lrv_records(insv::FRAMES);
    cut.exposure.pop();
    insv::lrv_with(&other, insv::LRV, insv::FRAMES, &cut);
    let none = insv::master(
        &other,
        "VID_20261022_101500_00_002.insv",
        Some(InsvFault::NoCalibration),
    );
    let bad = insv::master(
        &other,
        "VID_20261022_101500_00_003.insv",
        Some(InsvFault::WrongTokenCount),
    );
    let (_, doc) = probe_json(&[&short.path, &none.path, &bad.path]);
    let files = &doc["result"]["files"];
    let c = &files[0]["report"]["companion"];
    must_fail(
        "an LRV with an exposure item fewer, verified",
        c["verified"] == true,
    );
    // The master's 13 items of 16 bytes at 25 fps, its 6 frames' with 5
    // before the first's and 2 past the last's, and the LRV's 12.
    assert_eq!(
        c["why"],
        "their exposure records (4) differ in size: 208 bytes in the master, 192 in the LRV"
    );
    must_fail(
        "a master with no calibration strings, calibrated",
        files[1]["report"]["calibration"] != Value::Null,
    );
    // Neither has a geometry, nor lenses bound; the bad strings keep
    // their warnings, and gain none for the stitch they don't make.
    let unbound = serde_json::json!({
        "tracks": [0, 1],
        "binding": null,
        "evidence": null,
        "screen_side": null,
    });
    for r in [&files[1]["report"], &files[2]["report"]] {
        assert_eq!(r["lenses"], unbound, "{r}");
        assert_eq!(r["geometry"], Value::Null, "{r}");
    }
    let r = &files[2]["report"];
    assert_eq!(r["calibration"], Value::Null, "{r}");
    let codes: Vec<&str> = r["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["bad_trailer"; 3], "{r}");
    assert_eq!(
        files[1]["report"]["companion"],
        Value::Null,
        "no LRV of 002"
    );

    // The agent's summary: `camera` stays a name, `camera_detail` and the
    // camera's five are added for a camera's file, and a plain file's
    // summary is as it was.
    std::fs::copy(&plain, dir.join("plain.mp4")).unwrap();
    // The agent's `probe` of `files` beneath the one root `root`.
    let call_probe = |root: &Path, files: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_spherecut"))
            .args([
                "call",
                "probe",
                &serde_json::json!({ "files": files }).to_string(),
                "--read-root",
            ])
            .arg(root)
            .env_remove("SPHERECUT_LOG")
            .output()
            .unwrap();
        let doc = document(&out.stdout);
        assert_eq!(out.status.code(), Some(0), "{doc}");
        doc
    };
    let doc = call_probe(&dir, &[insv::MASTER, insv::LRV, "plain.mp4"]);
    let files = &doc["result"]["files"];
    let summary_old = [
        "file",
        "ok",
        "duration",
        "size",
        "fps",
        "codec",
        "bit_depth",
        "projection",
        "metadata",
        "camera",
        "audio",
        "problems",
    ];
    let mut summary_new: Vec<&str> = summary_old.to_vec();
    summary_new.extend(["video_streams", "camera_detail"]);
    summary_new.extend(new);
    let (m, l, p) = (&files[0], &files[1], &files[2]);
    assert!(has_keys(m, &summary_new), "{m}");
    assert!(has_keys(p, &summary_old), "{p}");
    must_fail(
        "the master's summary with only the old keys",
        has_keys(m, &summary_old),
    );
    assert_eq!(m["camera"], "Insta360 X5");
    assert_eq!(
        m["camera_detail"],
        serde_json::json!({"vendor": "Insta360", "model": "Insta360 X5", "firmware": "v1.1.22_build1"})
    );
    // No serial, which PLAN's A1 leaves out unless it is asked for.
    // Control: the CLI's own report of the file names it.
    let no_serial = |v: &Value| !v.to_string().contains("SYNTH00001");
    assert!(no_serial(m), "{m}");
    must_fail("the CLI's report names no serial", no_serial(cli_report));
    assert_eq!(m["lenses"], lenses);
    assert_eq!(m["calibration"], want);
    assert_eq!(m["geometry"], geometry);
    assert_eq!(l["geometry"], geometry);
    assert_eq!(
        m["companion"],
        serde_json::json!({"path": insv::LRV, "verified": true, "why": null})
    );
    assert_eq!(l["companion"]["path"], insv::MASTER);
    assert_eq!(m["exposure_entries"], insv::records().exposure.len());
    assert_eq!(m["records"], files_records(&master.layout));
    assert!(l.get("lenses").is_none(), "{l}");
    // The agent's control: the master whose LRV has an exposure item
    // fewer, and that LRV, both opened beneath the root, are paired by
    // name only, each naming the other, so the agent compares the two
    // files and not a file with itself.
    let doc = call_probe(&other, &[insv::MASTER, insv::LRV]);
    let files = &doc["result"]["files"];
    let why = "their exposure records (4) differ in size: 208 bytes in the master, 192 in the LRV";
    for (f, path) in [(&files[0], insv::LRV), (&files[1], insv::MASTER)] {
        let c = &f["companion"];
        must_fail(
            "the agent's pair with an exposure item fewer, verified",
            c["verified"] == true,
        );
        assert_eq!(
            *c,
            serde_json::json!({"path": path, "verified": false, "why": why}),
            "{f}"
        );
    }
    eprintln!(
        "probe_pins_the_camera_shapes: {:.1} s",
        started.elapsed().as_secs_f64()
    );
    std::fs::remove_dir_all(&dir).ok();
    std::fs::remove_dir_all(&other).ok();
}

/// Probe's text escapes the control characters a file's strings hold, as
/// it escapes a fourcc's: a serial with a terminal's colour sequence and
/// a bell in it prints as text, while the JSON keeps it as it is.
#[test]
fn probe_text_escapes_the_trailer_s_strings() {
    let started = Instant::now();
    let dir = tmp("escaped-serial");
    let serial = "SYNTH\x1b[31m00001\x07";
    let mut records = insv::records();
    let field = records.metadata.iter_mut().find(|f| f.number == 1).unwrap();
    *field = Field::string(1, serial);
    let master = insv::master_with(&dir, insv::MASTER, &records, None);

    let (status, doc) = probe_json(&[&master.path]);
    assert_eq!(status, Some(0), "{doc}");
    assert_eq!(
        doc["result"]["files"][0]["report"]["camera"]["serial"],
        serial
    );
    let out = spherecut(&[OsStr::new("probe"), master.path.as_os_str()]);
    assert_eq!(out.status.code(), Some(0));
    let t = text(&out.stdout);
    // No control character but the lines' own ends.
    let clean = |s: &str| !s.chars().any(|c| c.is_control() && c != '\n');
    assert!(clean(&t), "{t:?}");
    assert!(
        t.contains(", serial SYNTH\\x1b[31m00001\\x07  layout: Insta360DualFisheye\n"),
        "{t}"
    );
    // The control: the serial planted holds what the check finds.
    must_fail("the planted serial, clean", clean(serial));
    eprintln!(
        "probe_text_escapes_the_trailer_s_strings: {:.1} s",
        started.elapsed().as_secs_f64()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// An X5 file whose trailer's magic is damaged (`InsvFault::BadMagic`)
/// ends in an `inst` box with no trailer after it: probe warns of it as
/// `bad_trailer`, at the first byte that differs (M3 plan 5.5, 22.1).
#[test]
fn probe_warns_of_an_inst_box_without_the_magic() {
    let started = Instant::now();
    let dir = tmp("bad-magic");
    let bad = insv::master(&dir, insv::MASTER, Some(InsvFault::BadMagic));
    let good = insv::master(&dir, "VID_20261022_101500_00_002.insv", None);
    let (status, doc) = probe_json(&[&bad.path, &good.path]);
    assert_eq!(status, Some(0), "a warning doesn't fail the file: {doc}");
    let files = &doc["result"]["files"];
    let bad_trailer = |r: &Value| -> Vec<String> {
        r["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|w| w["code"] == "bad_trailer")
            .map(|w| w["message"].as_str().unwrap().to_owned())
            .collect()
    };
    let r = &files[0]["report"];
    // The magic's last byte is the one changed.
    let last = r["file_size"].as_u64().unwrap() - 1;
    assert_eq!(
        bad_trailer(r),
        [format!(
            "the file ends in an `inst` box, where Insta360 cameras put their trailer, but not \
             in the trailer's magic: byte {last} differs, so the trailer can't be read"
        )],
        "{r}"
    );
    assert_eq!(r["records"], Value::Null, "{r}");
    // The control: the same file with its magic whole has no such warning.
    must_fail(
        "a master with its magic whole, warned of",
        !bad_trailer(&files[1]["report"]).is_empty(),
    );
    eprintln!(
        "probe_warns_of_an_inst_box_without_the_magic: {:.1} s",
        started.elapsed().as_secs_f64()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// The `records` a trailer laid out as `layout` gives: each slot's id and
/// size.
fn files_records(layout: &TrailerLayout) -> Value {
    layout
        .slots
        .iter()
        .map(|s| serde_json::json!({"id": s.id, "size": s.size}))
        .collect()
}

/// Whether `help`, `spherecut call --help`'s text, names every tool that
/// `call` runs, and says that the ones it refuses run under `spherecut
/// mcp`.
fn call_help_names(help: &str) -> Result<(), String> {
    let words: Vec<&str> = help
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .collect();
    let refused = spherecut_agent::CALL_REFUSES;
    let mut missing: Vec<String> = spherecut_agent::tools::TOOLS
        .iter()
        .map(|t| t.name)
        .filter(|n| !refused.contains(n) && !words.contains(n))
        .map(str::to_owned)
        .collect();
    // The refused ones, in a sentence that says where they run.
    let flat = help.split_whitespace().collect::<Vec<_>>().join(" ");
    for n in refused {
        let said = flat.split(". ").any(|sentence| {
            sentence.contains("mcp")
                && sentence
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .any(|w| w == *n)
        });
        if !said {
            missing.push(format!("{n} (with mcp)"));
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("call's help doesn't name {missing:?}"))
    }
}

#[test]
fn call_help_names_every_tool_call_runs() {
    let out = spherecut(&["call".as_ref(), "--help".as_ref()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    call_help_names(&text(&out.stdout)).unwrap();

    // The tool's help as it was at 073715b.
    let failed = must_fail(
        "call's help at 073715b",
        call_help_names("  <TOOL>  The tool: probe, look, analyze, check or doctor."),
    );
    for n in ["project", "compare", "render", "job"] {
        assert!(failed.contains(n), "{failed}");
    }
}

/// The commands `spherecut --help` lists, but `help`.
fn commands(help: &str) -> Vec<String> {
    help.lines()
        .skip_while(|l| l.trim() != "Commands:")
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|c| *c != "help")
        .map(str::to_owned)
        .collect()
}

/// Whether `readme` has, in a `sh` block, a line that runs each of
/// `commands`: one starting `spherecut <command>` or
/// `./target/release/spherecut <command>`.
fn readme_runs(readme: &str, commands: &[String]) -> Result<(), String> {
    let mut lines = Vec::new();
    let mut in_sh = false;
    for line in readme.lines() {
        if line.starts_with("```") {
            in_sh = !in_sh && line.trim() == "```sh";
        } else if in_sh {
            lines.push(line.trim_start_matches("./target/release/"));
        }
    }
    let missing: Vec<&String> = commands
        .iter()
        .filter(|c| {
            let run = format!("spherecut {c}");
            !lines.iter().any(|l| {
                l.strip_prefix(&run)
                    .is_some_and(|r| r.is_empty() || r.starts_with(' '))
            })
        })
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!("the README never shows how to run {missing:?}"))
    }
}

#[test]
fn the_readme_shows_how_to_run_every_command() {
    let out = spherecut(&["--help".as_ref()]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    let listed = commands(&text(&out.stdout));
    for c in [
        "probe", "doctor", "frame", "render", "mcp", "call", "agents",
    ] {
        assert!(
            listed.iter().any(|l| l == c),
            "--help lists no {c}: {listed:?}"
        );
    }
    let readme =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md"))
            .unwrap();
    readme_runs(&readme, &listed).unwrap();

    let without: String = readme
        .lines()
        .filter(|l| !l.starts_with("spherecut render "))
        .map(|l| format!("{l}\n"))
        .collect();
    let failed = must_fail(
        "the README without its `spherecut render` lines",
        readme_runs(&without, &listed),
    );
    assert!(failed.contains("render"), "{failed}");
    let mut more = listed.clone();
    more.push("nosuch".to_owned());
    let failed = must_fail(
        "a command the README doesn't run",
        readme_runs(&readme, &more),
    );
    assert!(failed.contains("nosuch"), "{failed}");
}

/// `spherecut probe` of a synthetic `.insv` reports `lenses.binding` and
/// the `geometry` block (`status`, `evidence`, `notice`) of the file's
/// `Known` entry (M3 plan 5.3, 5.4), as `docs/cli-json.md` documents
/// them: the X5's row on the firmware it was measured on; the row,
/// provisional and saying why, on other firmware and for a model with
/// no row of its own, which alone has the notice "geometry assumed from
/// the X5"; and neither for a master whose calibration parses but can't
/// be stitched, which a `bad_trailer` warning says. The text says the
/// same. Each master is the first's tracks with another trailer.
///
/// The control: those tracks without a trailer, a plain MP4, have
/// neither block, so the pinned check fails on them, in JSON and in text.
#[test]
fn probe_reports_binding_and_geometry() {
    let started = Instant::now();
    let dir = tmp("binding-geometry");
    let master = insv::master(&dir, insv::MASTER, None);
    // The master's tracks with its metadata's field `n` set to `value`.
    let with = |name: &str, n: u32, value: Field| {
        let mut records = insv::records();
        let field = records.metadata.iter_mut().find(|f| f.number == n).unwrap();
        *field = value;
        insv::retrailed(&dir, insv::MASTER, name, &records, None).path
    };
    let firmware = with(
        "VID_20261022_101500_00_002.insv",
        3,
        Field::string(3, "v9.9.9"),
    );
    let model = with(
        "VID_20261022_101500_00_003.insv",
        2,
        Field::string(2, "Insta360 X9"),
    );
    // Field 27's src, dst and offset, the dst 5312 wide and 5000 high.
    let window = [5376, 5376, 5312, 5000, 0, 0]
        .into_iter()
        .zip(1..)
        .map(|(v, n)| Field::varint(n, v))
        .collect();
    let oblong = with(
        "VID_20261022_101500_00_004.insv",
        27,
        Field::message(27, window),
    );
    let plain = insv::tracks(&dir, insv::MASTER);

    let (status, doc) = probe_json(&[&master.path, &firmware, &model, &oblong, &plain]);
    assert_eq!(status, Some(0), "{doc}");
    let files = &doc["result"]["files"];
    let report = |k: usize| &files[k]["report"];
    let lenses = |evidence: &str| {
        serde_json::json!({
            "tracks": [0, 1],
            "binding": "reversed",
            "evidence": evidence,
            "screen_side": null,
        })
    };
    let geometry = |evidence: &str, notice: Option<&str>| serde_json::json!({"status": "provisional", "evidence": evidence, "notice": notice});
    // The pinned check: a report's lenses and geometry are the entry's,
    // with its evidence and notice.
    let pinned = |r: &Value, evidence: &str, notice: Option<&str>| {
        r["lenses"] == lenses(evidence) && r["geometry"] == geometry(evidence, notice)
    };
    let row = X5_EVIDENCE;
    let other_firmware =
        format!("{X5_EVIDENCE}; measured on firmware v1.1.22_build1, not this file's");
    let no_row = format!("{X5_EVIDENCE}; the X5's row, as no row is for this file's model");
    let assumed = Some("geometry assumed from the X5");
    for (k, evidence, notice) in [
        (0, row, None),
        (1, other_firmware.as_str(), None),
        (2, no_row.as_str(), assumed),
    ] {
        let r = report(k);
        assert!(pinned(r, evidence, notice), "{evidence}: {r}");
        assert_eq!(r["warnings"], serde_json::json!([]), "{r}");
    }
    // The notice is the model's with no row, not the firmware's.
    must_fail(
        "the X5's report, with the notice",
        pinned(report(0), row, assumed),
    );
    assert_eq!(report(1)["camera"]["firmware"], "v9.9.9");
    assert_eq!(report(2)["camera"]["model"], "Insta360 X9");

    // The oblong window: the calibration is reported as it is, but no
    // stitch reads it, so the lenses aren't bound and there is no
    // geometry, and a warning says why.
    let r = report(3);
    assert_eq!(
        r["calibration"]["window"]["dst"],
        serde_json::json!([5312, 5000]),
        "{r}"
    );
    assert_eq!(
        r["lenses"],
        serde_json::json!({"tracks": [0, 1], "binding": null, "evidence": null, "screen_side": null}),
        "{r}"
    );
    assert_eq!(r["geometry"], Value::Null, "{r}");
    assert_eq!(
        r["warnings"],
        serde_json::json!([{
            "code": "bad_trailer",
            "message": "the Insta360 trailer's calibration can't be stitched: the metadata's \
                        field 27 can't be a calibration: its window isn't square",
        }]),
        "{r}"
    );

    // The control: the tracks alone.
    let p = report(4);
    assert_eq!(p["lenses"], Value::Null, "{p}");
    assert_eq!(p["geometry"], Value::Null, "{p}");
    must_fail(
        "the pinned lenses and geometry, of the master's tracks without its trailer",
        pinned(p, row, None),
    );

    // The text: the binding beside the tracks, and the geometry.
    let probe_text = |path: &Path| {
        let out = spherecut(&[OsStr::new("probe"), path.as_os_str()]);
        assert_eq!(out.status.code(), Some(0));
        text(&out.stdout)
    };
    let wants = [
        format!("\n  lenses     streams #0 and #1, binding reversed ({X5_EVIDENCE})\n"),
        format!("\n  geometry   provisional: {X5_EVIDENCE}\n"),
    ];
    let t = probe_text(&master.path);
    for want in &wants {
        assert!(t.contains(want), "no {want:?} in:\n{t}");
    }
    assert!(!t.contains("isn't read yet"), "{t}");
    assert!(!t.contains("geometry assumed"), "{t}");
    let t = probe_text(&model);
    let want = format!("\n  geometry   provisional: {no_row} (geometry assumed from the X5)\n");
    assert!(t.contains(&want), "no {want:?} in:\n{t}");
    let t = probe_text(&oblong);
    assert!(
        t.contains("\n  lenses     streams #0 and #1, not bound: no calibration a stitch reads\n"),
        "{t}"
    );
    assert!(!t.contains("\n  geometry "), "{t}");
    let t = probe_text(&plain);
    assert!(
        !t.contains("\n  lenses ") && !t.contains("\n  geometry "),
        "{t}"
    );
    must_fail(
        "the pinned lines in the text of the tracks alone",
        wants.iter().all(|want| t.contains(want)),
    );
    eprintln!(
        "probe_reports_binding_and_geometry: {:.1} s",
        started.elapsed().as_secs_f64()
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// Whether `s` has the shape of frame's `stitch` object: `geometry`
/// (`status` and `evidence`), `calibration` (probe's 16 hex digits),
/// `distance_m` (a number, or null for infinitely far) and `lenses`, two
/// of `track`, `stream` and `pts`.
fn stitch_shape(s: &Value) -> Result<(), String> {
    let shaped = s.is_object()
        && has_keys(s, &["geometry", "calibration", "distance_m", "lenses"])
        && s["geometry"].is_object()
        && has_keys(&s["geometry"], &["status", "evidence", "notice"])
        && s["geometry"]["status"].is_string()
        && s["geometry"]["evidence"].is_string()
        && (s["geometry"]["notice"].is_string() || s["geometry"]["notice"].is_null())
        && s["calibration"]
            .as_str()
            .is_some_and(|h| h.len() == 16 && h.chars().all(|c| c.is_ascii_hexdigit()))
        && (s["distance_m"].is_number() || s["distance_m"].is_null())
        && s["lenses"].as_array().is_some_and(|l| {
            l.len() == 2
                && l.iter().all(|l| {
                    l.is_object()
                        && has_keys(l, &["track", "stream", "pts"])
                        && l["track"].is_u64()
                        && l["stream"].is_u64()
                        && l["pts"].is_i64()
                })
        });
    if shaped {
        Ok(())
    } else {
        Err(format!("not the stitch object's shape: {s}"))
    }
}

/// `spherecut frame <insv>`'s JSON result carries the stitch it used (M3
/// plan 14's frame row), as `docs/cli-json.md` documents it: on
/// `InsvSpec::small()` under `--reference`, the result keeps every field
/// it had and gains `stitch`, with the table's geometry, the
/// calibration's hash as probe prints it, the default distance of 2 m,
/// and each lens's track, stream and pts, both at the frame's pts. The
/// control: an equirect file's `stitch`, null, isn't that shape.
#[test]
fn frame_pins_the_stitch_object() {
    let started = Instant::now();
    let dir = tmp("stitch-object");
    let master = write_insv(&InsvSpec::small(), &dir.join("small"))
        .unwrap()
        .master;
    let clip = sphere_clip(&dir);
    let args = |extra: &[&'static str]| {
        let mut a = vec!["--reference", "--size", "64x32"];
        a.extend_from_slice(extra);
        a
    };
    let (status, v, stderr) = frame_json(
        &master,
        &dir.join("insv.png"),
        &args(&["--projection", "equirect", "--frame", "5"]),
        &[],
    );
    assert_eq!(status, Some(0), "{v} {stderr}");
    let r = &v["result"];
    let fields = [
        "output",
        "frame",
        "requested",
        "exactness",
        "size",
        "depth",
        "view",
        "filter",
        "renderer",
        "decode",
        "gpu",
        "color",
        "source",
        "sequence",
        "stitch",
    ];
    assert!(has_keys(r, &fields), "{r}");
    let stitch = &r["stitch"];
    stitch_shape(stitch).unwrap();
    assert_eq!(
        stitch["geometry"],
        serde_json::json!({
            "status": "provisional",
            "evidence": X5_EVIDENCE,
            "notice": null,
        })
    );
    let (_, probed) = probe_json(&[&master]);
    let report = &probed["result"]["files"][0]["report"];
    assert_eq!(stitch["calibration"], report["calibration"]["hash"]);
    assert_eq!(stitch["distance_m"], 2.0);
    let tracks = &report["lenses"]["tracks"];
    for (t, lens) in stitch["lenses"].as_array().unwrap().iter().enumerate() {
        assert_eq!(lens["track"], t, "{stitch}");
        assert_eq!(lens["stream"], tracks[t], "{stitch}");
        assert_eq!(lens["pts"], r["frame"]["pts"], "{stitch}");
    }
    // The frame and the source are track 0's.
    assert_eq!(r["source"]["stream"], tracks[0], "{r}");

    // The control: an equirect file has no stitch.
    let (status, v, stderr) = frame_json(&clip, &dir.join("plain.png"), &args(&[]), &[]);
    assert_eq!(status, Some(0), "{v} {stderr}");
    assert_eq!(v["result"]["stitch"], Value::Null);
    must_fail(
        "an equirect file's stitch",
        stitch_shape(&v["result"]["stitch"]),
    );
    eprintln!(
        "frame_pins_the_stitch_object: {:.1} s",
        started.elapsed().as_secs_f64()
    );
    std::fs::remove_dir_all(&dir).ok();
}
