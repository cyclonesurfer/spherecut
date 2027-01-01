//! Stitch profiles (M3 plan 17; DECISIONS D73): a camera's tune, and its
//! geometry when that is fitted or the user's, kept for every take of that
//! camera.
//!
//! A stitch profile is the file
//! `<config home>/spherecut/stitch/<make>-<model>-<serial>/<name>.json`:
//! one folder for each camera, named one to one from core's [`Camera`]
//! ([`folder_name`]), under the store's [`root`]. The file holds `format`,
//! `schema`, `name`, `camera`, `calibration_hash`, `geometry`, `tune` and
//! `saved`, every key present and none unknown, `geometry` null when there
//! is none, as a project file writes every source key (M3 plan amendment
//! 9; D68).
//!
//! Four rules hold here:
//!
//! * Every call that reads or writes the folder calls
//!   [`spherecut_core::may_block`] first, even where it would answer
//!   without reading (M3 plan 5.1; D62), so that none runs on the UI
//!   thread unseen: the app runs them only on its jobs (13.5).
//! * A save is D16's atomic write through core's [`TempFile`] (`create`,
//!   `file_mut` and `persist_replace`), so the file is the old one or the
//!   whole new one. Unlike an output D16 writes, which goes through a
//!   link, a stitch profile or mark that is a symbolic link is replaced
//!   by the new file: the link's target is left as it was, so a save
//!   writes nothing outside the camera's folder. A dangling link is
//!   replaced the same way, its target never made, and a link to what
//!   isn't a regular file (`/dev/null`, a pipe, a folder) refuses the
//!   save, as core's `TempFile` refuses such a place. A read follows a
//!   link wherever its target is.
//! * A corrupt file is listed with its error and never applied (17).
//! * A camera's folder is named one to one from its make, model and
//!   serial, one name below the root, so another camera's stitch profiles
//!   are never offered. It is inside the root by name only: the store is
//!   the user's own config, not a boundary, and a camera's folder that is
//!   itself a symbolic link is followed wherever it points.
//!
//! These are not the Insta360 lens profiles that the metadata's field 145
//! lists ([`LensProfiles`](crate::insta360::LensProfiles)): a stitch
//! profile is Spherecut's own file.
//!
//! A camera's folder is its make, model and serial joined with `-`, each
//! part escaped one to one: a `%` and two uppercase hex digits stand for
//! each `%`, `-`, `/`, NUL and other control byte (below 0x20, and 0x7f),
//! and for a `.` that begins the part, and every other byte is kept, so
//! that `Insta360-Insta360 X5-<serial>` is the X5's, a part `.` is `%2E`
//! and `..` is `%2E.`. A camera with a part missing or empty, or whose
//! name would pass 255 bytes, has no folder ([`ProfileError::NoFolder`]).
//!
//! The camera's default stitch profile is the file [`DEFAULT_FILE`] in its
//! folder, holding the stitch profile's name and one newline. A new
//! project asks [`default_of`], which gives none when the camera has no
//! folder or no mark, the stitch profile the mark names when it loads,
//! and that file's error otherwise: `Io` with `NotFound` when it is gone,
//! and its own error when it is corrupt or another camera's. The mark's
//! own errors are `BadName` when it holds no name or is over 101 bytes,
//! `NotAFile` when it isn't a regular file, and `Io` when it can't be
//! read.
//!
//! The one failure that leaves the new file in place while a save reports
//! an error is the folder's flush after the rename (core's
//! `PublishError::NotFlushed`), which is named here and not tested.
//! Section 17's full-disk fake fails the writer, before `persist_replace`;
//! the file's own flush or the rename failing inside `persist_replace`,
//! which no writer reaches, leaves no file, through `TempFile`'s drop, as
//! the faked write does.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use spherecut_core::brand::APP_SLUG;
use spherecut_core::fs::{TempFile, is_temp_name, open_regular};
use spherecut_core::may_block;
use spherecut_core::project::{Camera, DualFisheye, Edit, MediaId, ProfileRef, Source};
use spherecut_sphere::rig::{Geometry, Status, Tune};
use thiserror::Error;

/// The `format` every stitch profile names:
/// [`spherecut_core::brand::APP_SLUG`] followed by `.stitch-profile`.
pub const FORMAT: &str = "spherecut.stitch-profile";

/// The stitch profile schema this build writes, and the newest it reads.
pub const SCHEMA: u64 = 1;

/// The largest stitch profile read, 1 MiB, far above a profile's few
/// kilobytes; checked before anything is allocated for it.
pub const MAX_BYTES: u64 = 1 << 20;

/// The longest stitch profile name, in bytes of UTF-8.
pub const MAX_NAME_BYTES: usize = 100;

/// The file in a camera's folder that names its default stitch profile
/// ("Use for this camera", M3 plan 17). It has no `.json`, and [`list`]
/// never offers it.
pub const DEFAULT_FILE: &str = "default";

/// A stitch profile as its file holds it, less `format` and `schema`,
/// which [`to_bytes`] writes and [`parse`] checks.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// The stitch profile's name, which is its file's stem.
    pub name: String,
    /// Core's camera of the take it was saved from, whose make, model and
    /// serial name its folder; the firmware is kept and never compared.
    pub camera: Camera,
    /// The media's calibration hash when it was saved
    /// ([`CalibSnapshot::hash`](spherecut_core::project::CalibSnapshot::hash)),
    /// 16 lowercase hex digits, so that a warning can quote it raw.
    pub calibration_hash: String,
    /// The source's geometry, with its status and evidence, when its
    /// status is [`Fitted`](spherecut_sphere::rig::Status::Fitted) or
    /// [`User`](spherecut_sphere::rig::Status::User) (M3 plan 17, 8.7);
    /// else none.
    pub geometry: Option<Geometry>,
    /// The tune, and never the gains or a clip's exposure track (M3 plan
    /// 11.1, 11.3).
    pub tune: Tune,
    /// When it was saved, in whole Unix seconds the caller gives.
    pub saved: u64,
}

/// A stitch profile read from its file, with the reference an applied
/// edit carries.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// The stitch profile.
    pub profile: Profile,
    /// [`ProfileRef::of`] its name and the file's exact bytes.
    pub reference: ProfileRef,
}

/// One file of a camera's folder, as [`list`] finds it.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    /// The file's stem.
    pub name: String,
    /// The file's path.
    pub path: PathBuf,
    /// The stitch profile, or why it can't be applied (M3 plan 17: a
    /// corrupt one is listed with its error, never applied).
    pub read: Result<Loaded, ProfileError>,
}

/// Where [`save`] wrote a stitch profile.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    /// The file's path.
    pub path: PathBuf,
    /// The reference to the bytes it wrote.
    pub reference: ProfileRef,
}

/// What applying a stitch profile to a media records, as one undo step,
/// and the warning it carries.
#[derive(Debug, Clone, PartialEq)]
pub struct Applying {
    /// The edits, one of them: a `set_stitch` or a `set_source` ([`edits`]).
    pub edits: Vec<Edit>,
    /// Set when the stitch profile was saved for another calibration.
    pub other_calibration: Option<OtherCalibration>,
}

/// A stitch profile saved for another calibration hash than the media's,
/// a factory recalibration, which applies with a warning naming both (M3
/// plan 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherCalibration {
    /// The stitch profile's calibration hash.
    pub profile: String,
    /// The media's calibration hash.
    pub media: String,
}

/// Which of a camera's parts differs between a stitch profile and a media.
/// Not the crate's [`Part`](crate::Part), the part of a file an error is
/// in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPart {
    /// The vendor.
    Make,
    /// The model.
    Model,
    /// The serial number.
    Serial,
}

impl fmt::Display for CameraPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            CameraPart::Make => "make",
            CameraPart::Model => "model",
            CameraPart::Serial => "serial",
        })
    }
}

/// The file as [`to_bytes`] writes it: `format` and `schema` first, then
/// the stitch profile's keys in the order 17 lists them.
#[derive(Serialize)]
struct WireOut<'a> {
    format: &'static str,
    schema: u64,
    name: &'a str,
    camera: &'a Camera,
    calibration_hash: &'a str,
    geometry: &'a Option<Geometry>,
    tune: &'a Tune,
    saved: u64,
}

/// The file as [`parse`] reads it: every key required and none unknown,
/// `geometry` read through `Option::deserialize` as a source's optional
/// fields are, so that a missing key is damage and null is none (M3 plan
/// amendment 9; D68).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireIn {
    #[expect(dead_code, reason = "checked on the value before the strict parse")]
    format: String,
    #[expect(dead_code, reason = "checked on the value before the strict parse")]
    schema: u64,
    name: String,
    camera: Camera,
    calibration_hash: String,
    #[serde(deserialize_with = "Option::deserialize")]
    geometry: Option<Geometry>,
    tune: Tune,
    saved: u64,
}

/// Why a stitch profile can't be read, saved or applied, in words that
/// quote nothing read from a file: no name, camera string or value (M3
/// plan amendment 7's F051). A calibration hash is quoted only through
/// [`OtherCalibration`], a warning. It holds no `io::Error`, so that it is
/// `Clone` and `Eq` and a [`Listed`] compares whole.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ProfileError {
    /// The file or its folder couldn't be read or written: what the call
    /// was doing, in fixed words of its own, and the error's kind.
    #[error("{doing}: {kind}")]
    Io {
        /// What the call was doing.
        doing: &'static str,
        /// The error's kind.
        kind: io::ErrorKind,
    },
    /// Not a regular file.
    #[error("not a regular file (a folder, a pipe or a device, say), so not a stitch profile")]
    NotAFile,
    /// Larger than [`MAX_BYTES`].
    #[error("larger than {MAX_BYTES} bytes, so not a stitch profile")]
    TooLarge,
    /// Not JSON, or a key missing, unknown or of the wrong kind, where
    /// to quote serde_json's own message could quote the file's key.
    #[error(
        "not a stitch profile this Spherecut reads: its JSON fails at line {line}, column {column}"
    )]
    Damaged {
        /// The line, from 1.
        line: usize,
        /// The column, from 1.
        column: usize,
    },
    /// The file isn't a JSON object whose `format` is [`FORMAT`] and
    /// whose `schema` is a whole number from 1.
    #[error("not a stitch profile: its format isn't {FORMAT}, or its schema isn't a schema number")]
    NotAProfile,
    /// Saved by a newer Spherecut, whose schema this build doesn't read:
    /// never called damaged.
    #[error(
        "saved by a newer Spherecut (stitch profile schema {schema}); this one reads schemas up to {SCHEMA}"
    )]
    Newer {
        /// The file's schema.
        schema: u64,
    },
    /// The name inside isn't the file's stem.
    #[error("the stitch profile's name isn't its file's name")]
    NameDiffers,
    /// The calibration hash isn't 16 lowercase hex digits.
    #[error("the stitch profile's calibration hash isn't 16 lowercase hex digits")]
    BadHash,
    /// A geometry whose status is neither fitted nor the user's.
    #[error("the stitch profile holds a geometry that is neither fitted nor the user's")]
    GeometryNotOwn,
    /// The name breaks [`check_name`]'s rule, which this gives in fixed
    /// words of its own ("is empty", "is longer than 100 bytes", and so
    /// on).
    #[error("the stitch profile's name {0}")]
    BadName(&'static str),
    /// The camera has no folder ([`folder_name`]).
    #[error(
        "the camera has no stitch profile folder: its make, model or serial is missing, or the folder's name would be longer than 255 bytes"
    )]
    NoFolder,
    /// The stitch profile is another camera's: its make, model or serial
    /// differs.
    #[error("the stitch profile is another camera's: its {part} differs")]
    OtherCamera {
        /// Which part differs.
        part: CameraPart,
    },
}

/// The store's root under a config home: `config_home/spherecut/stitch`
/// (M3 plan 17), built from [`spherecut_core::brand::APP_SLUG`]. Pure: the
/// window passes the config home `spherecut_core::dirs` gives, and tests a
/// folder of their own; agents and the CLI never call it, since they apply
/// a stitch profile by its path beneath a read root (D45) through
/// [`read`]. Nothing here reads the environment.
pub fn root(config_home: &Path) -> PathBuf {
    config_home.join(APP_SLUG).join("stitch")
}

/// The camera's folder's name, `<make>-<model>-<serial>` (M3 plan 17),
/// each part escaped one to one (a `%` and two hex digits for `%`, `-`,
/// `/`, NUL, the other control bytes and a leading `.`); none when a part
/// is missing or empty or the name would be longer than 255 bytes. The
/// X5's is `Insta360-Insta360 X5-<serial>`. Pure.
pub fn folder_name(camera: &Camera) -> Option<String> {
    let mut name = String::new();
    for (i, part) in [&camera.make, &camera.model, &camera.serial]
        .into_iter()
        .enumerate()
    {
        let part = part.as_deref().filter(|p| !p.is_empty())?;
        if i > 0 {
            name.push('-');
        }
        for (at, c) in part.char_indices() {
            if matches!(c, '%' | '-' | '/') || c.is_ascii_control() || (at == 0 && c == '.') {
                // Each of these is one byte, below 0x80.
                name.push_str(&format!("%{:02X}", u32::from(c)));
            } else {
                name.push(c);
            }
        }
    }
    (name.len() <= MAX_FOLDER_BYTES).then_some(name)
}

/// `root` joined with [`folder_name`]'s answer: a child of `root` by
/// name, never outside it lexically, though a folder there that is a
/// symbolic link is followed wherever it points (the module's rules). The
/// name is the camera's alone, so another camera's stitch profiles are
/// never offered (M3 plan 17). Pure.
pub fn folder(root: &Path, camera: &Camera) -> Option<PathBuf> {
    Some(root.join(folder_name(camera)?))
}

/// Whether `name` may name a stitch profile (M3 plan 17's `<name>.json`):
/// 1 to [`MAX_NAME_BYTES`] bytes of UTF-8 with no `/`, NUL or control
/// character and no leading `.`; [`ProfileError::BadName`] with the reason
/// otherwise. Pure.
pub fn check_name(name: &str) -> Result<(), ProfileError> {
    let why = if name.is_empty() {
        "is empty"
    } else if name.len() > MAX_NAME_BYTES {
        "is longer than 100 bytes"
    } else if name.contains('/') {
        "holds a /"
    } else if name.chars().any(char::is_control) {
        "holds a control character"
    } else if name.starts_with('.') {
        "begins with a dot"
    } else {
        return Ok(());
    };
    Err(ProfileError::BadName(why))
}

/// The stitch profile named `name` of a media's `source`: its camera, its
/// calibration's hash and its tune, and its geometry only when that is
/// fitted or the user's (M3 plan 17, 8.7); [`check_name`]'s error for a
/// bad name. Pure.
pub fn of_source(name: &str, source: &DualFisheye, saved: u64) -> Result<Profile, ProfileError> {
    check_name(name)?;
    if !is_hash(&source.calibration.hash) {
        return Err(ProfileError::BadHash);
    }
    Ok(Profile {
        name: name.to_owned(),
        camera: source.camera.clone(),
        calibration_hash: source.calibration.hash.clone(),
        geometry: own(&source.geometry).then(|| source.geometry.clone()),
        tune: source.tune,
        saved,
    })
}

/// The file's bytes (M3 plan 17): `format` and `schema` first, then the
/// stitch profile, as pretty JSON ending in a newline, as the project file
/// is written. Pure.
pub fn to_bytes(profile: &Profile) -> Vec<u8> {
    let wire = WireOut {
        format: FORMAT,
        schema: SCHEMA,
        name: &profile.name,
        camera: &profile.camera,
        calibration_hash: &profile.calibration_hash,
        geometry: &profile.geometry,
        tune: &profile.tune,
        saved: profile.saved,
    };
    // Every field's Serialize is derived over strings, numbers, enums and
    // fixed arrays, with no map whose key could fail, so this doesn't
    // fail; were it to, the bytes would be empty, which parse, and so
    // save, refuses. A number that isn't finite is written as null, which
    // parse refuses too.
    match serde_json::to_vec_pretty(&wire) {
        Ok(mut bytes) => {
            bytes.push(b'\n');
            bytes
        }
        Err(_) => Vec::new(),
    }
}

/// The stitch profile in `bytes` (M3 plan 17):
/// [`ProfileError::TooLarge`] past [`MAX_BYTES`],
/// [`Damaged`](ProfileError::Damaged),
/// [`NotAProfile`](ProfileError::NotAProfile),
/// [`Newer`](ProfileError::Newer) (a newer schema is never called
/// damaged), [`NameDiffers`](ProfileError::NameDiffers) when `stem` is
/// given and the name isn't it, [`BadHash`](ProfileError::BadHash),
/// [`GeometryNotOwn`](ProfileError::GeometryNotOwn) or
/// [`BadName`](ProfileError::BadName). Pure, with no file.
pub fn parse(bytes: &[u8], stem: Option<&str>) -> Result<Profile, ProfileError> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ProfileError::TooLarge);
    }
    // serde_json's own words would quote the file's keys and values: an
    // error gives its line and column alone.
    let damaged = |e: serde_json::Error| ProfileError::Damaged {
        line: e.line(),
        column: e.column(),
    };
    let value: Value = serde_json::from_slice(bytes).map_err(damaged)?;
    let Value::Object(top) = &value else {
        return Err(ProfileError::NotAProfile);
    };
    if !matches!(top.get("format"), Some(Value::String(f)) if f == FORMAT) {
        return Err(ProfileError::NotAProfile);
    }
    match top.get("schema").and_then(Value::as_u64) {
        // A newer file is never called damaged.
        Some(schema) if schema > SCHEMA => return Err(ProfileError::Newer { schema }),
        Some(SCHEMA) => {}
        // 0, a fraction, a sign, another kind or no schema at all.
        _ => return Err(ProfileError::NotAProfile),
    }
    // Parsed again from the bytes, so that an error has its line and
    // column.
    let wire: WireIn = serde_json::from_slice(bytes).map_err(damaged)?;
    if stem.is_some_and(|stem| stem != wire.name) {
        return Err(ProfileError::NameDiffers);
    }
    check_name(&wire.name)?;
    if !is_hash(&wire.calibration_hash) {
        return Err(ProfileError::BadHash);
    }
    if wire.geometry.as_ref().is_some_and(|g| !own(g)) {
        return Err(ProfileError::GeometryNotOwn);
    }
    Ok(Profile {
        name: wire.name,
        camera: wire.camera,
        calibration_hash: wire.calibration_hash,
        geometry: wire.geometry,
        tune: wire.tune,
        saved: wire.saved,
    })
}

/// The stitch profile `r` reads (M3 plan 17): it calls
/// [`spherecut_core::may_block`] first (5.1; D62), reads at most
/// [`MAX_BYTES`] and one byte more before anything else
/// ([`ProfileError::TooLarge`] past it, so a file that grows after its
/// size is checked, or a reader that never ends, is never read whole),
/// parses with `stem`, and gives the reference [`ProfileRef::of`] its
/// name and the exact bytes read. Agents read a descriptor opened beneath
/// a read root through it (14's `apply_profile`; D45).
pub fn read(r: impl Read, stem: Option<&str>) -> Result<Loaded, ProfileError> {
    may_block("reading a stitch profile");
    let mut bytes = Vec::new();
    r.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| ProfileError::Io {
            doing: "reading the stitch profile",
            kind: e.kind(),
        })?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(ProfileError::TooLarge);
    }
    let profile = parse(&bytes, stem)?;
    let reference = ProfileRef::of(&profile.name, &bytes);
    Ok(Loaded { profile, reference })
}

/// The stitch profile at `path` (M3 plan 17): it calls
/// [`spherecut_core::may_block`] first (5.1; D62), opens through
/// [`spherecut_core::fs::open_regular`] with [`MAX_BYTES`] (its
/// `InvalidInput` becoming [`NotAFile`](ProfileError::NotAFile) and its
/// `FileTooLarge` [`TooLarge`](ProfileError::TooLarge)), then [`read`]s
/// with the path's stem. A stem that [`check_name`] refuses, or that isn't
/// UTF-8, is [`BadName`](ProfileError::BadName) before anything is
/// opened.
pub fn load(path: &Path) -> Result<Loaded, ProfileError> {
    may_block("loading a stitch profile");
    let stem = stem(path)?;
    check_name(stem)?;
    let file = open_regular(path, MAX_BYTES).map_err(|e| match e.kind() {
        io::ErrorKind::InvalidInput => ProfileError::NotAFile,
        io::ErrorKind::FileTooLarge => ProfileError::TooLarge,
        kind => ProfileError::Io {
            doing: "opening the stitch profile",
            kind,
        },
    })?;
    read(file, Some(stem))
}

/// Every `<name>.json` in `camera`'s folder under `root`, in the byte
/// order of the names (not of the file names, where ".json" would put
/// "Indoor" after "Indoor 2"), each loaded: a corrupt one is listed with
/// its error, and one whose camera differs in make, model or serial with
/// [`OtherCamera`](ProfileError::OtherCamera). [`DEFAULT_FILE`], every
/// name that begins with a dot (no stitch profile's, since [`check_name`]
/// refuses one: an editor's lock link, say, or core's temporary files,
/// which [`spherecut_core::fs::is_temp_name`] names) and every name that
/// isn't UTF-8 are left out; [`load`] refuses a dot-file by its name. A
/// file that is a symbolic link is read through it, wherever its target
/// is. It calls [`spherecut_core::may_block`] first
/// (5.1; D62); it is empty when the folder doesn't exist,
/// [`NoFolder`](ProfileError::NoFolder) when the camera has none and
/// [`Io`](ProfileError::Io) when the folder can't be read. Another
/// serial's stitch profiles are never offered, since only the camera's
/// own folder is read (M3 plan 17).
pub fn list(root: &Path, camera: &Camera) -> Result<Vec<Listed>, ProfileError> {
    may_block("listing stitch profiles");
    let folder = folder(root, camera).ok_or(ProfileError::NoFolder)?;
    let unread = |e: io::Error| ProfileError::Io {
        doing: "reading the camera's stitch profile folder",
        kind: e.kind(),
    };
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(unread(e)),
    };
    let mut found = Vec::new();
    for entry in entries {
        // A name that isn't UTF-8 is no stitch profile's, and is skipped.
        let Ok(name) = entry.map_err(unread)?.file_name().into_string() else {
            continue;
        };
        // A dot-file is no stitch profile's, since check_name refuses a
        // leading dot: an editor's lock link, say, or core's temporary
        // file, which is_temp_name names too.
        if name == DEFAULT_FILE
            || name.starts_with('.')
            || is_temp_name(&name)
            || !name.ends_with(".json")
        {
            continue;
        }
        found.push(folder.join(name));
    }
    // By the stem, the stitch profile's name, not the file name:
    // "Indoor.json" sorts after "Indoor 2.json". An OsStr's order is its
    // bytes'.
    found.sort_by(|a, b| a.file_stem().cmp(&b.file_stem()));
    Ok(found
        .into_iter()
        .map(|path| {
            let read = load(&path).and_then(|loaded| {
                same_camera(&loaded.profile.camera, camera)?;
                Ok(loaded)
            });
            Listed {
                // The name is UTF-8 and ends ".json", so it has a stem.
                name: stem(&path).unwrap_or_default().to_owned(),
                path,
                read,
            }
        })
        .collect())
}

/// Write `profile` to `<name>.json` in its camera's folder under `root`,
/// replacing a file of that name (M3 plan 17): it calls
/// [`spherecut_core::may_block`] first (5.1; D62), refuses with
/// [`parse`]'s error what wouldn't read back (a bad name or hash, a
/// geometry neither fitted nor the user's, a number that isn't finite)
/// before anything is made, makes the folder when it is missing, with the
/// default mode, and writes [`to_bytes`]'s bytes through D16's
/// [`TempFile`], replacing a symbolic link of that name rather than
/// writing through it (the module's rules).
/// [`NoFolder`](ProfileError::NoFolder) when the camera has none.
pub fn save(root: &Path, profile: &Profile) -> Result<Saved, ProfileError> {
    save_with(root, profile, |file, bytes| file.write_all(bytes))
}

/// [`save`] with `write` in place of the plain write of the bytes into the
/// temporary file: the full-disk fake's seam (section 17's sixth test),
/// since core's `persist_replace_with` is its own. [`save`] is this with a
/// writer that writes every byte.
#[doc(hidden)]
pub fn save_with(
    root: &Path,
    profile: &Profile,
    write: impl FnOnce(&mut File, &[u8]) -> io::Result<()>,
) -> Result<Saved, ProfileError> {
    may_block("saving a stitch profile");
    let bytes = to_bytes(profile);
    // What wouldn't read back is refused before anything is made: a bad
    // name or hash, a geometry neither fitted nor the user's, a number
    // that isn't finite.
    parse(&bytes, Some(&profile.name))?;
    let path = made_folder(root, &profile.camera)?.join(format!("{}.json", profile.name));
    write_through_temp(&path, &bytes, write, &PROFILE_STEPS)?;
    Ok(Saved {
        path,
        reference: ProfileRef::of(&profile.name, &bytes),
    })
}

/// Mark `name` as `camera`'s default stitch profile ("Use for this
/// camera", M3 plan 17): it calls [`spherecut_core::may_block`] first
/// (5.1; D62), then [`check_name`], and writes `name` and one newline to
/// [`DEFAULT_FILE`] in the camera's folder through D16's [`TempFile`],
/// making the folder and replacing a link there as [`save`] does, whether
/// or not the stitch profile is there ([`default_of`] reports a mark whose
/// stitch profile is gone).
/// [`NoFolder`](ProfileError::NoFolder) when the camera has none.
pub fn mark_default(root: &Path, camera: &Camera, name: &str) -> Result<(), ProfileError> {
    may_block("marking a camera's default stitch profile");
    check_name(name)?;
    let path = made_folder(root, camera)?.join(DEFAULT_FILE);
    let mark = format!("{name}\n");
    write_through_temp(
        &path,
        mark.as_bytes(),
        |file, bytes| file.write_all(bytes),
        &MARK_STEPS,
    )
}

/// The stitch profile [`DEFAULT_FILE`] names in `camera`'s folder, loaded,
/// which a new project applies (M3 plan 17): it calls
/// [`spherecut_core::may_block`] first (5.1; D62); none when the camera
/// has no folder or there is no mark; the error of the file the mark names
/// when that file is gone ([`Io`](ProfileError::Io) with
/// [`io::ErrorKind::NotFound`]), corrupt or another camera's, never none,
/// so that the window can say a missing default in a notice;
/// [`BadName`](ProfileError::BadName) when the mark, its one trailing
/// newline taken off, is no name (longer than [`MAX_NAME_BYTES`], not
/// UTF-8, or one [`check_name`] refuses) or the mark is over
/// [`MAX_NAME_BYTES`] and one bytes; [`NotAFile`](ProfileError::NotAFile)
/// when the mark isn't a regular file; and [`Io`](ProfileError::Io) when
/// it can't be opened or read.
pub fn default_of(root: &Path, camera: &Camera) -> Result<Option<Loaded>, ProfileError> {
    may_block("reading a camera's default stitch profile");
    let Some(folder) = folder(root, camera) else {
        return Ok(None);
    };
    let unread = |kind| ProfileError::Io {
        doing: "reading the default stitch profile's mark",
        kind,
    };
    let too_long = ProfileError::BadName("is longer than 100 bytes");
    // A name of MAX_NAME_BYTES and its newline.
    let bound = MAX_NAME_BYTES as u64 + 1;
    let file = match open_regular(&folder.join(DEFAULT_FILE), bound) {
        Ok(file) => file,
        Err(e) => {
            return match e.kind() {
                io::ErrorKind::NotFound => Ok(None),
                io::ErrorKind::FileTooLarge => Err(too_long),
                io::ErrorKind::InvalidInput => Err(ProfileError::NotAFile),
                kind => Err(unread(kind)),
            };
        }
    };
    // Capped as `read` is, for a mark that grows after its size is
    // checked; the test of read's cap stands for this one.
    let mut mark = Vec::new();
    file.take(bound + 1)
        .read_to_end(&mut mark)
        .map_err(|e| unread(e.kind()))?;
    if mark.len() as u64 > bound {
        return Err(too_long);
    }
    let name = mark.strip_suffix(b"\n").unwrap_or(&mark);
    let name = std::str::from_utf8(name).map_err(|_| ProfileError::BadName(NOT_UTF8))?;
    check_name(name)?;
    let loaded = load(&folder.join(format!("{name}.json")))?;
    same_camera(&loaded.profile.camera, camera)?;
    Ok(Some(loaded))
}

/// The edits that apply `loaded` to `media`, whose source is `source`
/// (M3 plan 17), as one undo step. Pure, with no
/// [`spherecut_core::may_block`].
///
/// A stitch profile with no geometry is one [`Edit::SetStitch`] with its
/// tune, `gains: None` and its reference. One with a geometry is one
/// [`Edit::SetSource`] whose source is `source` with the stitch profile's
/// geometry, tune and reference, and the media's own camera, calibration,
/// tracks, front track and gains, each lens's picture keeping its own
/// (`DualFisheye::with_geometry`): one edit, since
/// [`Project::apply`](spherecut_core::project::Project::apply) validates
/// after each, and the two-edit form can be refused at its first.
///
/// [`OtherCamera`](ProfileError::OtherCamera) when the make, model or
/// serial differs (the firmware is never compared); `other_calibration`
/// with both hashes when the stitch profile's calibration hash isn't the
/// media's. Core's validate still judges the edit when a surface records
/// it: this checks the camera alone.
pub fn edits(
    media: MediaId,
    source: &DualFisheye,
    loaded: &Loaded,
) -> Result<Applying, ProfileError> {
    let profile = &loaded.profile;
    same_camera(&profile.camera, &source.camera)?;
    let other_calibration =
        (profile.calibration_hash != source.calibration.hash).then(|| OtherCalibration {
            profile: profile.calibration_hash.clone(),
            media: source.calibration.hash.clone(),
        });
    let reference = Some(loaded.reference.clone());
    let edit = match &profile.geometry {
        None => Edit::SetStitch {
            media,
            tune: Some(profile.tune),
            gains: None,
            profile: reference,
        },
        Some(geometry) => Edit::SetSource {
            media,
            source: Source::DualFisheye(Box::new(DualFisheye {
                tune: profile.tune,
                profile: reference,
                ..source.with_geometry(geometry.clone())
            })),
        },
    };
    Ok(Applying {
        edits: vec![edit],
        other_calibration,
    })
}

/// `check_name`'s words name the bound as a number.
const _: () = assert!(MAX_NAME_BYTES == 100);

/// The longest folder name, Linux's NAME_MAX.
const MAX_FOLDER_BYTES: usize = 255;

/// [`ProfileError::BadName`]'s words for a name that isn't UTF-8: a
/// file's stem or a mark.
const NOT_UTF8: &str = "isn't UTF-8";

/// The stem of `path`, which names the stitch profile there;
/// [`ProfileError::BadName`] when it has none or isn't UTF-8.
fn stem(path: &Path) -> Result<&str, ProfileError> {
    path.file_stem()
        .ok_or(ProfileError::BadName("is empty"))?
        .to_str()
        .ok_or(ProfileError::BadName(NOT_UTF8))
}

/// The camera's folder under `root`, made when it is missing, with the
/// default mode; [`ProfileError::NoFolder`] when the camera has none.
fn made_folder(root: &Path, camera: &Camera) -> Result<PathBuf, ProfileError> {
    let folder = folder(root, camera).ok_or(ProfileError::NoFolder)?;
    std::fs::create_dir_all(&folder).map_err(|e| ProfileError::Io {
        doing: "making the camera's stitch profile folder",
        kind: e.kind(),
    })?;
    Ok(folder)
}

/// What [`ProfileError::Io`] says each step of a write was doing, in
/// fixed words.
struct Steps {
    create: &'static str,
    write: &'static str,
    replace: &'static str,
}

/// A stitch profile's write.
const PROFILE_STEPS: Steps = Steps {
    create: "creating the stitch profile's temporary file",
    write: "writing the stitch profile",
    replace: "replacing the stitch profile",
};

/// A default mark's write.
const MARK_STEPS: Steps = Steps {
    create: "creating the default stitch profile mark's temporary file",
    write: "writing the default stitch profile's mark",
    replace: "replacing the default stitch profile's mark",
};

/// D16's write of `bytes` to `path` through core's [`TempFile`], `write`
/// writing them into it: the file is the old one or the whole new one,
/// and the temporary file is removed on any error, as dropping it does.
fn write_through_temp(
    path: &Path,
    bytes: &[u8],
    write: impl FnOnce(&mut File, &[u8]) -> io::Result<()>,
    steps: &Steps,
) -> Result<(), ProfileError> {
    let failed = |doing| {
        move |e: io::Error| ProfileError::Io {
            doing,
            kind: e.kind(),
        }
    };
    let mut tmp = TempFile::create(path).map_err(failed(steps.create))?;
    write(tmp.file_mut(), bytes).map_err(failed(steps.write))?;
    tmp.persist_replace().map_err(failed(steps.replace))
}

/// Whether `hash` is 16 lowercase hex digits, as a calibration's hash is
/// (core's `RawStrings::hash`), so that a warning can quote it raw.
fn is_hash(hash: &str) -> bool {
    hash.len() == 16 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether a geometry is one a stitch profile keeps: fitted or the
/// user's (M3 plan 17, 8.7).
fn own(geometry: &Geometry) -> bool {
    matches!(geometry.status, Status::Fitted | Status::User)
}

/// The camera check that [`edits`] and [`list`] make: the stitch
/// profile's make, model and serial against the media's, in that order,
/// each compared as it is, so that none against some differs; the
/// firmware is never compared, since an update keeps the unit and the
/// calibration hash shows a recalibration.
fn same_camera(profile: &Camera, media: &Camera) -> Result<(), ProfileError> {
    for (part, a, b) in [
        (CameraPart::Make, &profile.make, &media.make),
        (CameraPart::Model, &profile.model, &media.model),
        (CameraPart::Serial, &profile.serial, &media.serial),
    ] {
        if a != b {
            return Err(ProfileError::OtherCamera { part });
        }
    }
    Ok(())
}
