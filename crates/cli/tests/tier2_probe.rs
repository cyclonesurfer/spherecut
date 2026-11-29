//! Tier 2c: `spherecut probe` on Pat's X5 samples, with `SPHERECUT_SAMPLES`
//! and the CPU only (M3 plan 4.4).
//!
//! - `samples_probe_names_the_camera` (M3 plan 5.4): every master and its
//!   LRV, by the CLI and by the agent's `probe` (all 14 files in one
//!   call), name the X5, its firmware and serial, the master's two lens
//!   tracks bound as the X5's entry in the geometry table says, the four
//!   calibrations with V6 in use (one snapshot, one hash, in all of
//!   them), the entry's geometry, the master's and the LRV's (M3.5), and
//!   each other as companions verified by record 4,
//!   the agent's companion as the CLI's; the exposure entries are record
//!   4's 16-byte items. One master's report is printed with its serial
//!   hidden. Its control pairs a master with another take's LRV.
//!
//! Run by 4.4's command, `SPHERECUT_SAMPLES=<folder> cargo test -p
//! spherecut-cli --test tier2_probe -- --ignored`; plain `cargo test`
//! lists it as ignored.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod document;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use serde_json::{Value, json};
use spherecut_testkit::control::must_fail;
use spherecut_testkit::samples::{self, Role};
use spherecut_testkit::tier2;

/// The evidence of the X5's row in the table of cameras, as M3.6's fit
/// left it.
const X5_EVIDENCE: &str = "8.6's rules, provisional on stand-in clips: gross held; Q2b \
                           indistinguishable at the seam, so Reversed is kept; Q5 best of 21, not \
                           decisive, and the reading the classes were judged under is kept; Q6 \
                           best of 8 classes, not decisive, with the base's own of its 108 \
                           members; V3 or V6 V6, the one field 136 = 4 marks in use; tz AsStored, \
                           the physical prior, before Q4 is settled; up and down open at Zero, \
                           which keeps the base's up and down. docs/research/m3/fit-clip8.md";

/// `spherecut probe --json` of `files`: its exit code and document.
fn probe(files: &[&Path]) -> (Option<i32>, Value) {
    let out = Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .args(["probe", "--json"])
        .args(files)
        .env_remove("SPHERECUT_LOG")
        .output()
        .unwrap();
    (out.status.code(), document::document(&out.stdout))
}

/// A probe report's string at `pointer`.
fn text<'a>(r: &'a Value, pointer: &str) -> &'a str {
    r.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("no string at {pointer} in {r}"))
}

/// The binding the agent's summary of the file `name` gives its lenses:
/// a master's is the X5's entry's; an LRV has no lenses.
fn binding_of(name: &str) -> Value {
    if name.starts_with("VID_") {
        json!("reversed")
    } else {
        Value::Null
    }
}

/// The size record `id` has in report `r`'s `records`.
fn record_size(r: &Value, id: u64) -> u64 {
    r["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rec| rec["id"] == id)
        .and_then(|rec| rec["size"].as_u64())
        .unwrap_or_else(|| panic!("no record {id} in {}", r["records"]))
}

#[test]
#[ignore = "tier2: Pat's X5 samples (Tier 2c: SPHERECUT_SAMPLES and the CPU only)"]
fn samples_probe_names_the_camera() {
    let started = Instant::now();
    tier2::require_samples_cpu();
    let shot: Vec<&'static Role> = samples::roles()
        .iter()
        .filter(|r| r.file.is_some())
        .collect();
    assert!(!shot.is_empty());
    // What every file must agree on: one camera, one firmware, one
    // calibration snapshot.
    let mut serial: Option<String> = None;
    let mut firmware: Option<String> = None;
    let mut hash: Option<String> = None;
    let mut pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    // Each file's companion as the CLI gives it, by the file's name.
    let mut cli_companion: Vec<(String, Value)> = Vec::new();
    for role in &shot {
        let (master, lrv) = (samples::role(role.name), samples::lrv(role.name));
        let (status, doc) = probe(&[&master, &lrv]);
        assert_eq!(status, Some(0), "{doc}");
        let files = &doc["result"]["files"];
        let (m, l) = (&files[0]["report"], &files[1]["report"]);
        for (r, other) in [(m, &lrv), (l, &master)] {
            let path = text(r, "/path");
            assert_eq!(text(r, "/camera/vendor"), "Insta360", "{path}");
            assert_eq!(text(r, "/camera/model"), "Insta360 X5", "{path}");
            let s = text(r, "/camera/serial");
            assert!(!s.is_empty(), "{path}");
            assert_eq!(serial.get_or_insert_with(|| s.to_owned()), s, "{path}");
            let f = text(r, "/camera/firmware");
            assert_eq!(firmware.get_or_insert_with(|| f.to_owned()), f, "{path}");
            assert_eq!(
                r["companion"],
                json!({"path": other.to_str().unwrap(), "verified": true, "why": null}),
                "{path}"
            );
            let name = Path::new(path).file_name().unwrap().to_str().unwrap();
            cli_companion.push((name.to_owned(), r["companion"].clone()));
            let c = &r["calibration"];
            assert_eq!(c["generations"], json!(["v1", "v2", "v3", "v6"]), "{path}");
            assert_eq!(c["in_use"], "v6", "{path}");
            let h = text(c, "/hash");
            assert_eq!(h.len(), 16, "{path}");
            assert_eq!(hash.get_or_insert_with(|| h.to_owned()), h, "{path}");
            assert_eq!(
                r["exposure_entries"].as_u64().unwrap() * 16,
                record_size(r, 4),
                "{path}"
            );
            // The metadata and the IMU; the thumbnail (2) is in the
            // trailer of some takes only, beside a `.thumbnail.bin` in
            // others.
            for id in [1, 3] {
                record_size(r, id);
            }
            assert_eq!(r["warnings"], json!([]), "{path}");
        }
        assert_eq!(m["camera"]["layout"], "insta360_dual_fisheye");
        assert_eq!(l["camera"]["layout"], "low_res_companion");
        assert_eq!(
            m["lenses"],
            json!({
                "tracks": [0, 1],
                "binding": "reversed",
                "evidence": X5_EVIDENCE,
                "screen_side": null,
            })
        );
        assert_eq!(l["lenses"], Value::Null, "the LRV's one picture");
        // The X5's entry, on the firmware it was measured on; the LRV,
        // which holds the master's strings, has it too.
        let geometry = json!({
            "status": "provisional",
            "evidence": X5_EVIDENCE,
            "notice": null,
        });
        assert_eq!(m["geometry"], geometry);
        assert_eq!(l["geometry"], geometry);
        // The master's strings are its LRV's, so the snapshot is one.
        assert_eq!(m["calibration"], l["calibration"]);
        eprintln!(
            "{} ({}): {} {}, {}; calibration {} ({} in use, canvas {}, window {}), hash {}; \
             {} exposure entries; records {}",
            master.file_name().unwrap().to_string_lossy(),
            role.name,
            text(m, "/camera/model"),
            text(m, "/camera/firmware"),
            m["lenses"],
            m["calibration"]["generations"],
            text(m, "/calibration/in_use"),
            m["calibration"]["canvas"],
            m["calibration"]["window"],
            text(m, "/calibration/hash"),
            m["exposure_entries"],
            m["records"],
        );
        if pairs.is_empty() {
            let shown = serde_json::to_string_pretty(m)
                .unwrap()
                .replace(serial.as_deref().unwrap(), "<serial>");
            eprintln!("{shown}");
        }
        pairs.push((master, lrv));
    }

    // The agent's summaries of every pair, from a read root, in one call:
    // `camera` a name, `camera_detail` the CLI's camera, the companion
    // verified as the agent opens it beneath the root (D45), with the
    // CLI's `verified` and `why`.
    let root = pairs[0].0.parent().unwrap();
    let names: Vec<&str> = cli_companion.iter().map(|(n, _)| n.as_str()).collect();
    for (master, lrv) in &pairs {
        assert!(master.parent() == Some(root) && lrv.parent() == Some(root));
    }
    let out = Command::new(env!("CARGO_BIN_EXE_spherecut"))
        .args([
            "call",
            "probe",
            &json!({ "files": names }).to_string(),
            "--read-root",
        ])
        .arg(root)
        .env_remove("SPHERECUT_LOG")
        .output()
        .unwrap();
    let doc = document::document(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "{doc}");
    assert_eq!(doc["result"].get("not_done"), None, "{doc}");
    let summary = doc["result"]["files"].as_array().unwrap();
    assert_eq!(summary.len(), names.len(), "{doc}");
    for (s, (name, cli)) in summary.iter().zip(&cli_companion) {
        assert_eq!(s["file"], name.as_str(), "{s}");
        assert_eq!(s["camera"], "Insta360 X5", "{s}");
        assert_eq!(
            s["camera_detail"],
            json!({
                "vendor": "Insta360",
                "model": "Insta360 X5",
                "firmware": firmware.as_deref().unwrap(),
                "serial": serial.as_deref().unwrap(),
            }),
            "{name}"
        );
        // The CLI's companion, named as the agent names files: by the
        // name beneath the root.
        let other = Path::new(cli["path"].as_str().unwrap())
            .file_name()
            .unwrap();
        assert_eq!(
            s["companion"],
            json!({"path": other.to_str().unwrap(), "verified": cli["verified"], "why": cli["why"]}),
            "{name}"
        );
        assert_eq!(s["companion"]["verified"], true, "{name}");
        assert_eq!(s["calibration"]["in_use"], "v6", "{name}");
        assert_eq!(s["geometry"]["evidence"], X5_EVIDENCE, "{name}");
        assert_eq!(s["lenses"]["binding"], binding_of(name), "{name}");
    }
    // A master's summary's size, which the agent's summary doc gives.
    eprintln!(
        "the agent's summary of {}: {} bytes",
        summary[0]["file"],
        summary[0].to_string().len()
    );

    // The control: a master beside another take's LRV, under its own
    // LRV's name, is paired by name only, since record 4 differs.
    if let [(master, _), (_, wrong), ..] = &pairs[..] {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("tier2-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let name = master.file_name().unwrap().to_str().unwrap();
        let m = dir.join(name);
        let l = dir.join(
            name.replace("VID_", "LRV_")
                .replace("_00_", "_01_")
                .replace(".insv", ".lrv"),
        );
        std::os::unix::fs::symlink(master, &m).unwrap();
        std::os::unix::fs::symlink(wrong, &l).unwrap();
        let (_, doc) = probe(&[&m]);
        let c = &doc["result"]["files"][0]["report"]["companion"];
        must_fail("another take's LRV, verified", c["verified"] == true);
        assert!(
            c["why"].as_str().is_some_and(|w| w.contains("record")),
            "{c}"
        );
        eprintln!("the control's companion: {c}");
        std::fs::remove_dir_all(&dir).ok();
    }
    eprintln!(
        "samples_probe_names_the_camera: {} takes in {:.1} s",
        pairs.len(),
        started.elapsed().as_secs_f64()
    );
}
