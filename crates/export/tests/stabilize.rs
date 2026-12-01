//! The export turned by the media's stabilisation (M4.8, design 4.2 and
//! 6.2): `S` at each held frame's clip time, never the output's, the
//! held pair's under a late lens, and an Off project's bytes as M3's.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use common::{gpu, run};
use spherecut_core::project::{
    Aspect, AudioChoice, Codec, Edit, EncoderChoice, ExportSettings, Output, Project, Quality, file,
};
use spherecut_export::{Decoder, ExportFault, ExportJob, Report};
use spherecut_synth::project::{StitchFixture, stitch_fixture};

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
    for block in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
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
/// `stabilize`, then loaded, which migrates it.
fn through_schema_3(project: &Project, dir: &Path) -> Project {
    let text = file::to_json(project, dir).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["schema"], 4, "the file is schema 4's");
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
/// nothing reads `stab`), on lavapipe through this FFmpeg's libx264.
const OFF_SHA256: &str = "6826b7f6d0c467030cf51f0979e39c8ba1549784273a454a06daf09dd9326f8d";

/// M3.11's export fixture project, loaded from a schema 3 file and saved
/// as schema 4 at Off: both exports' bytes equal the SHA-256 pinned at
/// 8C's base; control: `S` forced to a 1e-4 rad yaw differs.
#[test]
fn an_off_project_exports_the_same_bytes_as_m3() {
    let began = Instant::now();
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
    assert_eq!(a, OFF_SHA256);
    eprintln!(
        "an_off_project_exports_the_same_bytes_as_m3: {:.3} s",
        began.elapsed().as_secs_f64()
    );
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

/// M3.11's `moving_spec` at Lock: each output frame against frame 0 at
/// ≥ 40 dB on the rig's band; control: Off fails.
#[test]
#[ignore = "M4 unit 8C"]
fn a_locked_export_of_the_moving_twin_holds_still() {
    todo!()
}

/// A 60 fps export of the 29.97 fixture: repeated source frames get
/// identical `S`, bit for bit; control: `S` at `plan.source_time` differs.
#[test]
#[ignore = "M4 unit 8C"]
fn s_follows_the_shown_frame_not_the_output_time() {
    todo!()
}

/// The moving twin at Lock with the equirect output at O = 90° yaw: each
/// frame against frame 0 at the same O; control: `q · S⁻¹`.
#[test]
#[ignore = "M4 unit 8C"]
fn a_locked_export_under_an_orientation_holds_still() {
    todo!()
}

/// Under the fault `late[0] = 1`, `S` is `S(pair[0].time)` bit for bit;
/// control: `S(shown[0].time)` differs.
#[test]
#[ignore = "M4 unit 8C"]
fn a_late_frame_takes_the_held_pairs_s() {
    todo!()
}

/// Lock on a media whose file has no IMU exports as at Off with a
/// `not_stabilized` warning saying why.
#[test]
#[ignore = "M4 unit 8C"]
fn an_export_without_imu_warns_not_stabilized() {
    todo!()
}
