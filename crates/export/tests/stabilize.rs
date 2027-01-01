//! The export turned by the media's stabilisation (M4.8, design 4.2 and
//! 6.2): `S` at each held frame's clip time, never the output's, the
//! held pair's under a late lens, and an Off project's bytes as M3's.
//!
//! Every test here but `sha256_is_fips_180_4s` is in xtask's heavy set
//! (m4-plan amendment 3 item 71), so `cargo xtask check --merge` runs
//! them before merges and the everyday check skips them by name.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use common::{frames, gpu, luma, run};
use spherecut_core::project::{
    Aspect, AudioChoice, Codec, Edit, EncoderChoice, ExportSettings, Orientation, Output, Project,
    Quality, Stabilize, StabilizeMode, file,
};
use spherecut_core::time::FrameRate;
use spherecut_export::warning::codes;
use spherecut_export::{Decoder, ExportFault, ExportJob, Report, StabLog, StabSeen};
use spherecut_media::motion;
use spherecut_render::compare::{Plane, psnr_plane};
use spherecut_sphere::DQuat;
use spherecut_sphere::orient::Ypr;
use spherecut_synth::Pattern;
use spherecut_synth::insv::{InsvSpec, Records};
use spherecut_synth::lens::{compose, x5_like, x5_like_planted};
use spherecut_synth::project::{StitchFixture, moving_spec, stitch_fixture, stitch_fixture_of};
use spherecut_testkit::control::{at_least, must_fail};

/// The name of a run's folder, before the id of its process.
const RUN: &str = "export-stabilize-";

/// A folder of this binary's for its files, kept for the run; the
/// folders of runs that have ended go first.
fn files_dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR"));
        if let Ok(entries) = std::fs::read_dir(root) {
            for e in entries.flatten() {
                let name = e.file_name();
                let pid = name
                    .to_str()
                    .and_then(|n| n.strip_prefix(RUN))
                    .and_then(|p| p.parse::<u32>().ok());
                if let Some(pid) = pid
                    && !Path::new(&format!("/proc/{pid}")).exists()
                {
                    std::fs::remove_dir_all(e.path()).ok();
                }
            }
        }
        let d = root.join(format!("{RUN}{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}

/// 11.5's still fixture (M3.11's export fixture), written once a binary.
fn still() -> &'static StitchFixture {
    static F: OnceLock<StitchFixture> = OnceLock::new();
    F.get_or_init(|| stitch_fixture(&files_dir().join("still")).unwrap())
}

/// M3.11's `moving_spec` (the rig turns about the scene's up at 30° a
/// second, about 1° a frame, and its IMU follows, 8A) seeing `pattern`,
/// a scene that holds still, as `name`, [`smaller`] to `frames`.
/// `moving_spec`'s own Grid can't be held still by any `S`: its marker
/// and frame counter move from frame to frame (synth's `lens::moves`),
/// 22 to 27 dB against frame 0 at Lock.
fn twin_of(pattern: Pattern, name: &str, dir: &str, frames: u32) -> StitchFixture {
    let spec = InsvSpec {
        name: name.into(),
        pattern,
        ..moving_spec()
    };
    stitch_fixture_of(smaller(spec, frames), &files_dir().join(dir)).unwrap()
}

/// Each lens's side in this suite's camera files: half rung 3's 768,
/// which quarters the time synth takes to draw them (the suite's Tier 1
/// share, design 7).
const SIDE: u32 = 384;

/// `spec` (a rung 3 spec, [`InsvSpec::rung3`]'s calibration) drawn at
/// [`SIDE`] for `frames` frames, its rig's motion kept and its records
/// those of `frames`.
fn smaller(spec: InsvSpec, frames: u32) -> InsvSpec {
    let mut rig = compose(&x5_like(), &x5_like_planted(), 0, [SIDE; 2]);
    rig.motion = spec.rig.motion.clone();
    InsvSpec {
        rig,
        frames,
        records: Records::x5_like(
            std::slice::from_ref(&x5_like()),
            &x5_like_planted(),
            frames,
            spec.rate,
        ),
        ..spec
    }
}

/// The twin seeing SeamLines (its great circles and ramp are smooth where
/// the flat view looks): the flat cells' and the times' file.
fn twin() -> &'static StitchFixture {
    static F: OnceLock<StitchFixture> = OnceLock::new();
    F.get_or_init(|| {
        twin_of(
            Pattern::SeamLines,
            "VID_20250101_120000_00_042.insv",
            "twin",
            8,
        )
    })
}

/// The twin seeing Seam, smooth across the whole sphere: the 360 cell's,
/// whose band crosses both side seams, where SeamLines' 1° checker
/// changes as the seam moves through it (31.5 dB at Lock); 5 frames,
/// the 4 against frame 0 enough to tell `S⁻¹ · q` from `q · S⁻¹`.
fn twin_360() -> &'static StitchFixture {
    static F: OnceLock<StitchFixture> = OnceLock::new();
    F.get_or_init(|| {
        twin_of(
            Pattern::Seam,
            "VID_20250101_120000_00_043.insv",
            "twin-360",
            5,
        )
    })
}

/// Rung 3's still file with no IMU: its record 3 left out.
fn no_imu() -> &'static StitchFixture {
    static F: OnceLock<StitchFixture> = OnceLock::new();
    F.get_or_init(|| {
        let mut spec = smaller(
            InsvSpec {
                name: "VID_20250101_120000_00_041.insv".into(),
                ..InsvSpec::rung3()
            },
            2,
        );
        spec.records.imu.clear();
        stitch_fixture_of(spec, &files_dir().join("no-imu")).unwrap()
    })
}

/// `project` with its clip's media at `mode`, the block's other fields
/// the default's (Lock's reference at the first frame).
fn at(project: &Project, mode: StabilizeMode) -> Project {
    let mut p = project.clone();
    let media = p.the_clip().media;
    p.apply(&[Edit::SetStabilize {
        media,
        stabilize: Stabilize {
            mode,
            ..Stabilize::default()
        },
    }])
    .unwrap();
    p
}

/// Flat 1:1 at 1080, the smallest flat preset, exported as a draft.
const FLAT: Output = Output::Flat {
    aspect: Aspect::Square,
    short_side: 1080,
};

/// `project` exporting `output` in H.264 at High quality through the
/// software encoder, without audio or blur.
fn cell(project: &Project, output: Output) -> Project {
    let mut p = project.clone();
    let sequence = p.the_sequence().id;
    p.apply(&[
        Edit::SetOutput { sequence, output },
        Edit::SetExport {
            sequence,
            export: ExportSettings {
                codec: Codec::H264,
                quality: Quality::High,
                encoder: EncoderChoice::Software,
                audio: AudioChoice::None,
                motion_blur: false,
            },
        },
    ])
    .unwrap();
    p
}

/// The suite's share of M4.8's Tier 1 budget (design 7: the export e2e
/// 5 s), printed against by each test.
const BUDGET_S: f64 = 5.0;

/// When the suite's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints its time and the suite's as it ends.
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
        let suite = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the suite {suite:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

/// `project`'s draft export to `out` with `fault`, decoded in software.
fn export(project: &Project, out: &Path, fault: ExportFault) -> Report {
    let mut job = ExportJob::new(project.clone(), out, gpu().clone());
    job.decoder = Decoder::Software;
    job.draft = true;
    job.fault = fault;
    run(job).unwrap()
}

/// SHA-256 of `bytes` (FIPS 180-4), for the pinned export.
fn sha256(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = bytes.to_vec();
    let bits = (bytes.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for block in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v = [
                t1.wrapping_add(t2),
                v[0],
                v[1],
                v[2],
                v[3].wrapping_add(t1),
                v[4],
                v[5],
                v[6],
            ];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// `project` written as schema 3 wrote it: `"schema": 3` and no media's
/// `stabilize`, then loaded, which migrates it. Today's writer labels it
/// [`file::SCHEMA`] (5 since M5.1), whose keys a one-clip project
/// doesn't write.
fn through_schema_3(project: &Project, dir: &Path) -> Project {
    let text = file::to_json(project, dir).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["schema"], file::SCHEMA, "the file is today's schema's");
    v["schema"] = 3.into();
    for m in v["project"]["media"].as_array_mut().unwrap() {
        assert!(
            m.as_object_mut().unwrap().remove("stabilize").is_some(),
            "a schema 4 media has its block"
        );
    }
    let path = dir.join("schema3.spherecut");
    std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    file::load(&path).unwrap()
}

/// `project` saved as schema 4 and loaded again.
fn through_schema_4(project: &Project, dir: &Path) -> Project {
    let path = dir.join("schema4.spherecut");
    file::save(project, &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("\"stabilize\""),
        "a schema 4 file has the block"
    );
    file::load(&path).unwrap()
}

/// The pinned SHA-256 of [`an_off_project_exports_the_same_bytes_as_m3`]'s
/// export, taken at 8C's base (m4/int dc1b2ed: M3.11 and T2, where
/// nothing reads `stab`), on lavapipe through the system FFmpeg's
/// libx264 (FFmpeg 6.1.1, libavcodec [`OFF_PINNED_LIBAVCODEC`]).
const OFF_SHA256: &str = "6826b7f6d0c467030cf51f0979e39c8ba1549784273a454a06daf09dd9326f8d";

/// The libavcodec [`OFF_SHA256`] was taken through. The encoder's
/// settings, as each FFmpeg sets libx264's, are in the bytes, so another
/// FFmpeg's export differs (FFmpeg 8.1.3's, in compat's Tier 1, is
/// 3c3ae150…); against one, the test holds the two schemas' exports to
/// each other and the control, and says that it left the pin out.
const OFF_PINNED_LIBAVCODEC: (u32, u32, u32) = (60, 31, 102);

/// M3.11's export fixture project, loaded from a schema 3 file and saved
/// as schema 4 at Off: both exports' bytes equal the SHA-256 pinned at
/// 8C's base, on the libavcodec it was pinned through; control: `S`
/// forced to a 1e-4 rad yaw differs.
#[test]
fn an_off_project_exports_the_same_bytes_as_m3() {
    let _t = timed("an_off_project_exports_the_same_bytes_as_m3");
    let dir = files_dir().join("off");
    std::fs::create_dir_all(&dir).unwrap();
    let base = cell(&still().fixed, FLAT);
    let three = through_schema_3(&base, &dir);
    let four = through_schema_4(&base, &dir);
    let bytes = |p: &Project, name: &str, fault: ExportFault| {
        let out = dir.join(name);
        std::fs::remove_file(&out).ok();
        export(p, &out, fault);
        let b = std::fs::read(&out).unwrap();
        std::fs::remove_file(&out).ok();
        sha256(&b)
    };
    let a = bytes(&three, "three.mp4", ExportFault::default());
    let b = bytes(&four, "four.mp4", ExportFault::default());
    eprintln!("schema 3's export {a}, schema 4's {b}");
    assert_eq!(a, b, "the encode isn't byte-deterministic");
    let libavcodec = spherecut_media::lib_versions()
        .into_iter()
        .find(|(name, ..)| *name == "libavcodec")
        .map(|(_, major, minor, micro)| (major, minor, micro));
    if libavcodec == Some(OFF_PINNED_LIBAVCODEC) {
        assert_eq!(a, OFF_SHA256);
    } else {
        eprintln!(
            "libavcodec {libavcodec:?}, not the pin's {OFF_PINNED_LIBAVCODEC:?}: the exports held \
             to each other and the control, not to the pin"
        );
    }
    let forced = ExportFault {
        stab_forced: Some(DQuat::from_rotation_y(1e-4)),
        ..ExportFault::default()
    };
    let c = bytes(&four, "forced.mp4", forced);
    eprintln!("schema 4's export with S forced to a 1e-4 rad yaw: {c}");
    must_fail("S forced to a 1e-4 rad yaw keeps the bytes", c == a);
}

/// The SHA-256 above is FIPS 180-4's: "abc"'s and the empty string's.
#[test]
fn sha256_is_fips_180_4s() {
    assert_eq!(
        sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

/// 360 at 3840 × 1920 (a 1920 × 960 draft), centred at `o`.
fn sphere(o: Orientation) -> Output {
    Output::Equirect {
        width: 3840,
        orientation: o,
    }
}

/// The latitude, degrees, within which an equirect's frames are held to
/// frame 0: the GPU rung's band (design 4.5), clear of the poles, where
/// an equirect's rows squeeze the most.
const BAND_DEG: f64 = 60.0;

/// Each frame's luma PSNR against frame 0's, frames 1 on, over the whole
/// frame, or for an equirect within ±[`BAND_DEG`] of its equator.
fn against_first(path: &Path, equirect: bool) -> Vec<f64> {
    let got = frames(path);
    let planes: Vec<(usize, usize, Vec<f64>)> = got.iter().map(|f| luma(f.as_ref())).collect();
    let (w, h, _) = planes[0];
    let rows = if equirect {
        let off = ((90.0 - BAND_DEG) / 180.0 * h as f64).round() as usize;
        off..h - off
    } else {
        0..h
    };
    let band = |p: &[f64]| p[rows.start * w..rows.end * w].to_vec();
    let first = band(&planes[0].2);
    planes[1..]
        .iter()
        .map(|(_, _, p)| {
            let b = band(p);
            psnr_plane(
                Plane {
                    width: w,
                    height: rows.len(),
                    data: &first,
                },
                Plane {
                    width: w,
                    height: rows.len(),
                    data: &b,
                },
            )
            .unwrap()
        })
        .collect()
}

/// The worst of [`against_first`]'s.
fn worst(psnr: &[f64]) -> f64 {
    psnr.iter().copied().fold(f64::INFINITY, f64::min)
}

/// The floor a locked export holds each frame to against frame 0 (design
/// 6.2).
const HOLD_DB: f64 = 40.0;

/// A locked export's report: the block as applied, every frame inside
/// the IMU's span, no `not_stabilized`.
fn applied(r: &Report, mode: StabilizeMode) {
    let info = r
        .stabilize
        .as_ref()
        .expect("the export says what it applied");
    assert_eq!(info.mode, mode);
    assert_eq!(info.frames_outside, 0, "{info:?}");
    assert!(
        r.warnings.iter().all(|w| w.code != codes::NOT_STABILIZED),
        "{:?}",
        r.warnings
    );
}

/// M3.11's `moving_spec` (seeing SeamLines, [`twin`]) at Lock: each
/// output frame against frame 0 at ≥ 40 dB over the flat frame; control:
/// Off fails. Prints each frame's `S` against the rig's own turn.
#[test]
fn a_locked_export_of_the_moving_twin_holds_still() {
    let _t = timed("a_locked_export_of_the_moving_twin_holds_still");
    let dir = files_dir().join("locked");
    std::fs::create_dir_all(&dir).unwrap();
    let out = |mode: StabilizeMode| {
        let p = cell(&at(&twin().fixed, mode), FLAT);
        let path = dir.join(format!("{mode:?}.mp4"));
        let log = StabLog::default();
        let fault = ExportFault {
            stab_log: Some(log.clone()),
            ..ExportFault::default()
        };
        let r = export(&p, &path, fault);
        let psnr = against_first(&path, false);
        std::fs::remove_file(&path).ok();
        eprintln!(
            "the twin at {mode:?}, flat: each frame against frame 0 {psnr:.2?} dB, worst {:.2}",
            worst(&psnr)
        );
        (r, worst(&psnr), log.seen())
    };
    let (r, lock, seen) = out(StabilizeMode::Lock);
    applied(&r, StabilizeMode::Lock);
    let turns: Vec<String> = seen
        .iter()
        .map(|s| {
            let rig = 30.0 * s.held.to_secs_f64();
            format!(
                "{:.4}° ({rig:.4}°)",
                2.0 * s.s.w.clamp(-1.0, 1.0).acos().to_degrees()
            )
        })
        .collect();
    eprintln!("Lock's S each frame (the rig's turn): {}", turns.join(", "));
    let held = at_least(lock, HOLD_DB);
    assert_eq!(held.passes(), Some(true), "{held}");
    let (r, off, seen) = out(StabilizeMode::Off);
    assert_eq!(r.stabilize, None);
    assert!(seen.is_empty(), "Off turns nothing: {seen:?}");
    let why = must_fail("the twin at Off holds still", at_least(off, HOLD_DB));
    eprintln!("the twin at Off: fails ({why})");
}

/// S's bits, for equality bit for bit.
fn bits(s: DQuat) -> [u64; 4] {
    s.to_array().map(f64::to_bits)
}

/// Every pair of output frames that hold the same source frame got the
/// same `S`, bit for bit; the frames that differ, where none does.
fn shared_by_held(seen: &[StabSeen]) -> Result<usize, String> {
    let mut repeats = 0;
    for (a, b) in seen.iter().zip(&seen[1..]) {
        if a.held == b.held {
            repeats += 1;
            if bits(a.s) != bits(b.s) {
                return Err(format!(
                    "frames {} and {} hold the source frame at {:?} but S differs: {:?} and {:?}",
                    a.n, b.n, a.held, a.s, b.s
                ));
            }
        }
    }
    Ok(repeats)
}

/// A 60 fps export of the 29.97 fixture: repeated source frames get
/// identical `S`, bit for bit; control: `S` at `plan.source_time` differs.
#[test]
fn s_follows_the_shown_frame_not_the_output_time() {
    let _t = timed("s_follows_the_shown_frame_not_the_output_time");
    let dir = files_dir().join("sixty");
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = cell(&at(&twin().fixed, StabilizeMode::Lock), FLAT);
    let sequence = p.the_sequence().id;
    p.apply(&[Edit::SetRate {
        sequence,
        rate: FrameRate::FPS_60,
    }])
    .unwrap();
    let media = p.media_by_id(p.the_clip().media).unwrap().clone();
    let stab = motion::stabilizer(&media).unwrap().unwrap();
    let run = |what: &str, fault: ExportFault| {
        let log = StabLog::default();
        let path = dir.join(format!("{what}.mp4"));
        let r = export(
            &p,
            &path,
            ExportFault {
                stab_log: Some(log.clone()),
                ..fault
            },
        );
        std::fs::remove_file(&path).ok();
        let seen = log.seen();
        assert_eq!(seen.len() as u64, r.frames, "{what}: a frame turned once");
        seen
    };
    let seen = run("held", ExportFault::default());
    let repeats = shared_by_held(&seen).unwrap();
    assert!(
        repeats * 3 >= seen.len(),
        "{repeats} of {} repeat",
        seen.len()
    );
    for s in &seen {
        assert_eq!(s.at, s.held, "frame {}", s.n);
        assert_eq!(
            bits(s.s),
            bits(stab.at_clip(s.held.to_secs_f64())),
            "frame {}: S is the held frame's",
            s.n
        );
    }
    eprintln!(
        "{} frames at 60 fps, {repeats} holding the frame before them, each with its S bit for bit",
        seen.len()
    );
    let control = run(
        "at-output",
        ExportFault {
            stab_at_output: true,
            ..ExportFault::default()
        },
    );
    let why = must_fail("S at the output frame's time", shared_by_held(&control));
    eprintln!("S at plan.source_time: fails ({why})");
}

/// The moving twin (seeing Seam, [`twin_360`]) at Lock with the equirect
/// output at O: each frame against frame 0 at the same O, within ±60° of
/// latitude; control: `q · S⁻¹`.
///
/// O is a 90° yaw and a 45° pitch, not design 6.2's 90° yaw alone: the
/// twin turns about the scene's up, so a yaw alone commutes with every
/// `S` and would not tell `S⁻¹ · q` from `q · S⁻¹`.
#[test]
fn a_locked_export_under_an_orientation_holds_still() {
    let _t = timed("a_locked_export_under_an_orientation_holds_still");
    let dir = files_dir().join("oriented");
    std::fs::create_dir_all(&dir).unwrap();
    let o = Orientation::from_ypr(Ypr::from_degrees(90.0, 45.0, 0.0)).unwrap();
    let p = cell(&at(&twin_360().fixed, StabilizeMode::Lock), sphere(o));
    let run = |what: &str, fault: ExportFault| {
        let path = dir.join(format!("{what}.mp4"));
        let r = export(&p, &path, fault);
        let psnr = against_first(&path, true);
        std::fs::remove_file(&path).ok();
        eprintln!(
            "the twin at Lock, 360 at O, {what}: each frame against frame 0 {psnr:.2?} dB, \
             worst {:.2}",
            worst(&psnr)
        );
        (r, worst(&psnr))
    };
    let (r, w) = run("S⁻¹ · q", ExportFault::default());
    applied(&r, StabilizeMode::Lock);
    let held = at_least(w, HOLD_DB);
    assert_eq!(held.passes(), Some(true), "{held}");
    let (_, w) = run(
        "q · S⁻¹",
        ExportFault {
            stab_after_view: true,
            ..ExportFault::default()
        },
    );
    let why = must_fail("q · S⁻¹ holds still", at_least(w, HOLD_DB));
    eprintln!("q · S⁻¹: fails ({why})");
}

/// Every frame's `S` is the held pair's, `S(pair[0].time)`, bit for bit,
/// and lens 0 showed another frame than the held pair's on all but the
/// first.
fn held_pairs(seen: &[StabSeen], stab: &motion::Stabilizer) -> Result<(), String> {
    for s in seen {
        let want = stab.at_clip(s.held.to_secs_f64());
        if bits(s.s) != bits(want) {
            return Err(format!(
                "frame {}: S {:?} isn't the held pair's {want:?} (read at {:?}, the pair at \
                 {:?}, lens 0 shows {:?})",
                s.n, s.s, s.at, s.held, s.shown
            ));
        }
    }
    Ok(())
}

/// Under the fault `late[0] = 1`, `S` is `S(pair[0].time)` bit for bit;
/// control: `S(shown[0].time)` differs.
#[test]
fn a_late_frame_takes_the_held_pairs_s() {
    let _t = timed("a_late_frame_takes_the_held_pairs_s");
    let dir = files_dir().join("late");
    std::fs::create_dir_all(&dir).unwrap();
    let p = cell(&at(&twin().fixed, StabilizeMode::Lock), FLAT);
    let media = p.media_by_id(p.the_clip().media).unwrap().clone();
    let stab = motion::stabilizer(&media).unwrap().unwrap();
    let run = |what: &str, at_shown: bool| {
        let log = StabLog::default();
        let path = dir.join(format!("{what}.mp4"));
        export(
            &p,
            &path,
            ExportFault {
                late: [1, 0],
                stab_at_shown: at_shown,
                stab_log: Some(log.clone()),
                ..ExportFault::default()
            },
        );
        std::fs::remove_file(&path).ok();
        log.seen()
    };
    let seen = run("held", false);
    let late = seen.iter().filter(|s| s.shown != s.held).count();
    assert_eq!(late, seen.len() - 1, "lens 0 shows a frame late: {seen:?}");
    held_pairs(&seen, &stab).unwrap();
    eprintln!(
        "lens 0 a frame late on {late} of {} frames: S the held pair's on each",
        seen.len()
    );
    let control = run("shown", true);
    let why = must_fail("S at lens 0's shown frame", held_pairs(&control, &stab));
    eprintln!("S(shown[0].time): fails ({why})");
}

/// Lock on a media whose file has no IMU exports as at Off with a
/// `not_stabilized` warning saying why.
#[test]
fn an_export_without_imu_warns_not_stabilized() {
    let _t = timed("an_export_without_imu_warns_not_stabilized");
    let dir = files_dir().join("no-imu-out");
    std::fs::create_dir_all(&dir).unwrap();
    let run = |mode: StabilizeMode| {
        let p = cell(&at(&no_imu().fixed, mode), FLAT);
        let path = dir.join(format!("{mode:?}.mp4"));
        let r = export(&p, &path, ExportFault::default());
        let sha = sha256(&std::fs::read(&path).unwrap());
        std::fs::remove_file(&path).ok();
        let media = p.the_clip().media;
        (r, sha, media)
    };
    let warned = |r: &Report| -> Result<String, String> {
        match r.warnings.iter().find(|w| w.code == codes::NOT_STABILIZED) {
            Some(w) => Ok(w.message.clone()),
            None => Err(format!("no not_stabilized in {:?}", r.warnings)),
        }
    };
    let (lock, lock_sha, id) = run(StabilizeMode::Lock);
    let words = warned(&lock).unwrap();
    assert_eq!(
        words,
        format!("media {id} is not stabilised: no IMU in the file")
    );
    assert_eq!(lock.stabilize, None);
    eprintln!("Lock on a file with no IMU: {words}");
    let (off, off_sha, _) = run(StabilizeMode::Off);
    assert_eq!(lock_sha, off_sha, "Lock with no IMU exports as at Off");
    must_fail("the Off export warns", warned(&off));
}

/// Whether an export warned that media `id`'s frames fall outside its
/// IMU's span, applied nothing and turned no frame: the warning's words,
/// or why not.
fn outside_span(
    r: &Report,
    seen: &[StabSeen],
    id: impl std::fmt::Display,
) -> Result<String, String> {
    let w = r
        .warnings
        .iter()
        .find(|w| w.code == codes::NOT_STABILIZED)
        .ok_or_else(|| format!("no not_stabilized in {:?}", r.warnings))?;
    let want = format!("media {id} is not stabilised: the frames fall outside the IMU's span (");
    if !w.message.starts_with(&want) || !w.message.ends_with("): Sync it") {
        return Err(format!("the words: {}", w.message));
    }
    if r.stabilize.is_some() || !seen.is_empty() {
        return Err(format!(
            "applied {:?}, {} frames turned",
            r.stabilize,
            seen.len()
        ));
    }
    Ok(w.message.clone())
}

/// Lock with the IMU's clock 50 minutes off the frames
/// (`sync_offset_ms` 3,000,000), so that every frame falls outside the
/// IMU's span, exports as at Off with a `not_stabilized` warning saying
/// so (design 4.6), its report applying nothing; control: at offset 0
/// the frames are inside it.
#[test]
fn an_export_outside_the_imus_span_warns_not_stabilized() {
    let _t = timed("an_export_outside_the_imus_span_warns_not_stabilized");
    let dir = files_dir().join("outside");
    std::fs::create_dir_all(&dir).unwrap();
    let run = |offset_ms: f64| {
        let mut p = twin().fixed.clone();
        let media = p.the_clip().media;
        p.apply(&[Edit::SetStabilize {
            media,
            stabilize: Stabilize {
                mode: StabilizeMode::Lock,
                sync_offset_ms: offset_ms,
                ..Stabilize::default()
            },
        }])
        .unwrap();
        let p = cell(&p, FLAT);
        let log = StabLog::default();
        let path = dir.join(format!("{offset_ms}.mp4"));
        let r = export(
            &p,
            &path,
            ExportFault {
                stab_log: Some(log.clone()),
                ..ExportFault::default()
            },
        );
        std::fs::remove_file(&path).ok();
        (r, log.seen(), media)
    };
    let (r, seen, id) = run(3.0e6);
    let words = outside_span(&r, &seen, id).unwrap();
    // The count is the shown frames, the twin's 8: record 4's 3 items
    // past its last frame are left out (media's
    // `ClipClock::shown_count`; a 4K120 take's last one lay past the IMU,
    // M4.10 on odin).
    assert_eq!(
        words,
        format!(
            "media {id} is not stabilised: the frames fall outside the IMU's span (8 of 8): Sync it"
        )
    );
    eprintln!("Lock 50 minutes off the IMU's clock: {words}");
    let (r, seen, id) = run(0.0);
    let why = must_fail("Lock at offset 0 is outside", outside_span(&r, &seen, id));
    eprintln!("at offset 0: fails ({why})");
}

/// What [`visual_pairs`](spherecut_export::visual::visual_pairs) measured
/// of a file's turn: each pair's turn and how far its axis is from up,
/// in degrees, or why it isn't the twin's 1.001° a frame about up.
fn turns_as_the_twin(pairs: &[spherecut_motion::VisualPair]) -> Result<Vec<(f64, f64)>, String> {
    let per_frame = 30.0 * 1001.0 / 30000.0;
    let got: Vec<(f64, f64)> = pairs
        .iter()
        .map(|p| {
            let deg = p.phi.length().to_degrees();
            let off_up = p.phi.normalize_or_zero().dot(glam::DVec3::Y).abs().acos();
            (deg, off_up.to_degrees())
        })
        .collect();
    match got
        .iter()
        .find(|(deg, off)| (deg - per_frame).abs() > 0.05 || *off > 2.0)
    {
        Some(bad) => Err(format!("{bad:?} of {got:?}")),
        None => Ok(got),
    }
}

/// `visual_pairs` of the moving twin at 256 × 128: every consecutive
/// pair, 7 of the 8 frames, turned 1.001° about up within 0.05° and 2°,
/// on the file's clock (the stabiliser's, at offset 0); control: the
/// still fixture's first pair turns by nothing.
#[test]
fn visual_pairs_measure_the_twins_turn() {
    use spherecut_core::StopToken;
    use spherecut_core::project::Range;
    use spherecut_export::visual::visual_pairs;

    let _t = timed("visual_pairs_measure_the_twins_turn");
    let pairs_of = |f: &StitchFixture, frames: i64| {
        let p = &f.fixed;
        let media = p.media_by_id(p.the_clip().media).unwrap().clone();
        let span = Range {
            start: spherecut_core::Time::ZERO,
            end: common::secs(frames * 1001, 30000).min(media.video.duration),
        };
        let pairs = visual_pairs(&media, span, [256, 128], &StopToken::never()).unwrap();
        (media, pairs)
    };
    let (media, pairs) = pairs_of(twin(), 8);
    assert_eq!(pairs.len(), 7, "{pairs:?}");
    let got = turns_as_the_twin(&pairs).unwrap();
    eprintln!("the twin's visual pairs (turn °, axis from up °): {got:.4?}");
    let motion = motion::cached(&media.path, &media.fingerprint, &media.video).unwrap();
    for (n, p) in pairs.iter().enumerate() {
        let want = |k: usize| motion.clock.imu_time(k as f64 * 1001.0 / 30000.0, 0.0);
        assert!(
            (p.t0 - want(n)).abs() < 1e-9 && (p.t1 - want(n + 1)).abs() < 1e-9,
            "pair {n}: {p:?}"
        );
    }
    let (_, still_pairs) = pairs_of(still(), 2);
    let why = must_fail(
        "the still fixture turns as the twin",
        turns_as_the_twin(&still_pairs),
    );
    eprintln!("the still fixture's pairs: {why}");
}
