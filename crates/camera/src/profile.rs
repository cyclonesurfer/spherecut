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
//! * A save is D16's atomic write through core's
//!   [`TempFile`](spherecut_core::fs::TempFile) (`create`, `file_mut` and
//!   `persist_replace`), so the file is the old one or the whole new one.
//! * A corrupt file is listed with its error and never applied (17).
//! * A camera's folder is named one to one from its make, model and serial
//!   and never leaves the root, so another camera's stitch profiles are
//!   never offered.
//!
//! These are not the Insta360 lens profiles that the metadata's field 145
//! lists ([`LensProfiles`](crate::insta360::LensProfiles)): a stitch
//! profile is Spherecut's own file.
//!
//! The one failure D16 can't fake from a writer, the folder's flush failing
//! after the rename (core's `PublishError::NotFlushed`, the file then in
//! place), is named here and not tested.
//!
//! M3.16 unit (a) builds it: every function is a `todo!()` until then.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use spherecut_core::project::{Camera, DualFisheye, Edit, MediaId, ProfileRef};
use spherecut_sphere::rig::{Geometry, Tune};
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
    /// The file's `format` isn't [`FORMAT`].
    #[error("not a stitch profile: its format isn't {FORMAT}")]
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
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn root(config_home: &Path) -> PathBuf {
    todo!("M3.16 unit (a)")
}

/// The camera's folder's name, `<make>-<model>-<serial>` (M3 plan 17),
/// each part escaped one to one (a `%` and two hex digits for `%`, `-`,
/// `/`, NUL, the other control bytes and a leading `.`); none when a part
/// is missing or empty or the name would be longer than 255 bytes. The
/// X5's is `Insta360-Insta360 X5-<serial>`. Pure.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn folder_name(camera: &Camera) -> Option<String> {
    todo!("M3.16 unit (a)")
}

/// `root` joined with [`folder_name`]'s answer: a child of `root`, never
/// outside it, so that only the camera's own stitch profiles are ever read
/// (M3 plan 17). Pure.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn folder(root: &Path, camera: &Camera) -> Option<PathBuf> {
    todo!("M3.16 unit (a)")
}

/// Whether `name` may name a stitch profile (M3 plan 17's `<name>.json`):
/// 1 to [`MAX_NAME_BYTES`] bytes of UTF-8 with no `/`, NUL or control
/// character and no leading `.`; [`ProfileError::BadName`] with the reason
/// otherwise. Pure.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn check_name(name: &str) -> Result<(), ProfileError> {
    todo!("M3.16 unit (a)")
}

/// The stitch profile named `name` of a media's `source`: its camera, its
/// calibration's hash and its tune, and its geometry only when that is
/// fitted or the user's (M3 plan 17, 8.7); [`check_name`]'s error for a
/// bad name. Pure.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn of_source(name: &str, source: &DualFisheye, saved: u64) -> Result<Profile, ProfileError> {
    todo!("M3.16 unit (a)")
}

/// The file's bytes (M3 plan 17): `format` and `schema` first, then the
/// stitch profile, as pretty JSON ending in a newline, as the project file
/// is written. Pure.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn to_bytes(profile: &Profile) -> Vec<u8> {
    todo!("M3.16 unit (a)")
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
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn parse(bytes: &[u8], stem: Option<&str>) -> Result<Profile, ProfileError> {
    todo!("M3.16 unit (a)")
}

/// The stitch profile `r` reads (M3 plan 17): it calls
/// [`spherecut_core::may_block`] first (5.1; D62), reads at most
/// [`MAX_BYTES`] and one byte more before anything else
/// ([`ProfileError::TooLarge`] past it), parses with `stem`, and gives the
/// reference [`ProfileRef::of`] its name and the exact bytes read. Agents
/// read a descriptor opened beneath a read root through it (14's
/// `apply_profile`; D45).
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn read(r: impl Read, stem: Option<&str>) -> Result<Loaded, ProfileError> {
    todo!("M3.16 unit (a)")
}

/// The stitch profile at `path` (M3 plan 17): it calls
/// [`spherecut_core::may_block`] first (5.1; D62), opens through
/// [`spherecut_core::fs::open_regular`] with [`MAX_BYTES`] (its
/// `InvalidInput` becoming [`NotAFile`](ProfileError::NotAFile) and its
/// `FileTooLarge` [`TooLarge`](ProfileError::TooLarge)), then [`read`]s
/// with the path's stem.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn load(path: &Path) -> Result<Loaded, ProfileError> {
    todo!("M3.16 unit (a)")
}

/// Every `<name>.json` in `camera`'s folder under `root`, in the byte
/// order of the names, each loaded: a corrupt one is listed with its
/// error, and one whose camera differs in make, model or serial with
/// [`OtherCamera`](ProfileError::OtherCamera). [`DEFAULT_FILE`] and every
/// name [`spherecut_core::fs::is_temp_name`] matches are left out. It
/// calls [`spherecut_core::may_block`] first (5.1; D62); it is empty when
/// the folder doesn't exist, [`NoFolder`](ProfileError::NoFolder) when the
/// camera has none and [`Io`](ProfileError::Io) when the folder can't be
/// read.
/// Another serial's stitch profiles are never offered, since only the
/// camera's own folder is read (M3 plan 17).
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn list(root: &Path, camera: &Camera) -> Result<Vec<Listed>, ProfileError> {
    todo!("M3.16 unit (a)")
}

/// Write `profile` to `<name>.json` in its camera's folder under `root`,
/// replacing a file of that name (M3 plan 17): it calls
/// [`spherecut_core::may_block`] first (5.1; D62), then [`check_name`],
/// makes the folder when it is missing, and writes [`to_bytes`]'s bytes
/// through D16's [`TempFile`](spherecut_core::fs::TempFile).
/// [`NoFolder`](ProfileError::NoFolder) when the camera has none.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn save(root: &Path, profile: &Profile) -> Result<Saved, ProfileError> {
    todo!("M3.16 unit (a)")
}

/// [`save`] with `write` in place of the plain write of the bytes into the
/// temporary file: the full-disk fake's seam (section 17's sixth test),
/// since core's `persist_replace_with` is its own. [`save`] is this with a
/// writer that writes every byte.
#[doc(hidden)]
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn save_with(
    root: &Path,
    profile: &Profile,
    write: impl FnOnce(&mut File, &[u8]) -> io::Result<()>,
) -> Result<Saved, ProfileError> {
    todo!("M3.16 unit (a)")
}

/// Mark `name` as `camera`'s default stitch profile ("Use for this
/// camera", M3 plan 17): it calls [`spherecut_core::may_block`] first
/// (5.1; D62), then [`check_name`], and writes `name` to [`DEFAULT_FILE`]
/// in the camera's folder through D16's
/// [`TempFile`](spherecut_core::fs::TempFile).
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn mark_default(root: &Path, camera: &Camera, name: &str) -> Result<(), ProfileError> {
    todo!("M3.16 unit (a)")
}

/// The stitch profile [`DEFAULT_FILE`] names in `camera`'s folder, loaded,
/// which a new project applies (M3 plan 17): it calls
/// [`spherecut_core::may_block`] first (5.1; D62); none when the camera
/// has no folder or there is no mark; the error of the file the mark names
/// when that file is gone ([`Io`](ProfileError::Io) with
/// [`io::ErrorKind::NotFound`]) or corrupt, never none, so that the window
/// can say a missing default in a notice.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn default_of(root: &Path, camera: &Camera) -> Result<Option<Loaded>, ProfileError> {
    todo!("M3.16 unit (a)")
}

/// The edits that apply `loaded` to `media`, whose source is `source`
/// (M3 plan 17), as one undo step. Pure, with no
/// [`spherecut_core::may_block`].
///
/// A stitch profile with no geometry is one [`Edit::SetStitch`] with its
/// tune, `gains: None` and its reference. One with a geometry is one
/// [`Edit::SetSource`] whose source is `source` with the stitch profile's
/// geometry, tune and reference, and the media's own camera, calibration,
/// tracks, front track and gains: one edit, since
/// [`Project::apply`](spherecut_core::project::Project::apply) validates
/// after each, and the two-edit form can be refused at its first.
///
/// [`OtherCamera`](ProfileError::OtherCamera) when the make, model or
/// serial differs (the firmware is never compared); `other_calibration`
/// with both hashes when the stitch profile's calibration hash isn't the
/// media's. Core's validate still judges the edit when a surface records
/// it: this checks the camera alone.
#[expect(unused_variables, reason = "M3.16 unit (a) writes the body")]
pub fn edits(
    media: MediaId,
    source: &DualFisheye,
    loaded: &Loaded,
) -> Result<Applying, ProfileError> {
    todo!("M3.16 unit (a)")
}
