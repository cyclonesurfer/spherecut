//! The project model (M2 plan sections 3 to 5, DECISIONS D47 and D48).
//!
//! A [`Project`] holds media, one sequence of video and audio tracks whose
//! clips never overlap on a track (D120, [`limits`]), and look-at targets. It changes only through
//! [`Project::apply`], which takes a list of [`Edit`]s and applies all of
//! them or none, so the GUI, the CLI and A2's agents change it the same
//! way; [`History`] keeps the undo steps, and [`file`](mod@file) saves and loads it.
//!
//! Every clip, key, marker, target, media entry, sequence and track has an
//! id from the project's one counter, never reused, so an id names one
//! thing for the project's life and edits name ids, not positions. An id
//! of 0 in an edit means "give this a new id" ([`Project::apply`]).
//!
//! Times are exact ([`Time`]). A clip's keys and markers are in its
//! source's own time (0 at the source's first frame), so a trim never
//! moves them off the moment they were set on.

pub mod anim;
pub mod autosave;
pub mod edit;
pub mod file;
pub mod folder;
pub mod history;
pub mod plan;
pub mod relink;
pub mod source;
pub mod timeline;
mod validate;

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use spherecut_sphere::perspective::{LensShape, Projection};

use crate::time::{FrameRate, Time};

pub use anim::{
    Aim, AimDir, Ease, Key, KeyTrack, MAX_AIM_PITCH_DEG, Orient, OrientMode, Orientation,
    OrientationError, Side, Target, View, ViewAnim, follow_spin,
};
pub use edit::{AnyKey, AnyKeys, AnyValue, Applied, Edit, EditError, PathPoint};
pub use folder::{
    By, FolderError, Holder, Identity, Kept, Loaded, ProjectFolder, ProjectLock, Saved,
};
pub use history::{Gesture, History, Origin, Step};
pub use source::{
    Analysed, AnalysisInput, CalibSnapshot, Camera, Cap, CapMode, Caps, DualFisheye, EacLayout,
    EacPair, Gains, ProfileRef, RawStrings, Sampling, Source, Stabilize, StabilizeMode,
    gains_basis,
};
pub use validate::{Code, Problem, bounds};

/// The limits [`Project::validate`] holds a project to.
pub mod limits {
    /// Keys per track, and per target's path.
    pub const MAX_KEYS: usize = 10_000;
    /// Markers per clip, and per sequence.
    pub const MAX_MARKERS: usize = 1_000;
    /// Look-at targets per project.
    pub const MAX_TARGETS: usize = 100;
    /// Characters in a name.
    pub const MAX_NAME_CHARS: usize = 200;
    /// Extra whole turns on one segment of an orientation track.
    pub const MAX_SPIN: i8 = 8;
    /// The fastest sequence rate, frames per second.
    pub const MAX_RATE: i64 = 240;
    /// The largest id: JSON readers hold integers exactly up to 2^53.
    pub const MAX_ID: u64 = 1 << 53;
    /// A flat output's short side, in pixels (M2 plan section 8.1).
    pub const FLAT_SHORT_SIDES: [u32; 3] = [1080, 1440, 2160];
    /// An equirect output's width, in pixels; its height is half.
    pub const EQUIRECT_WIDTHS: [u32; 3] = [3840, 5760, 7680];
    /// Sequences per project: one until M5.12's nested sequences, whose
    /// edits add more (m5-plan amendment 1).
    pub const SEQUENCES: usize = 1;
    /// Tracks of one kind (video or audio) in a sequence (D120).
    pub const TRACKS: usize = 16;
    /// Clips in a sequence, over all its tracks (D120).
    pub const CLIPS: usize = 10_000;
}

macro_rules! ids {
    ($($(#[$m:meta])* $name:ident),* $(,)?) => {$(
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub u64);

        impl $name {
            /// In an edit, "give this a new id".
            pub const NEW: $name = $name(0);

            pub fn is_new(self) -> bool {
                self.0 == 0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    )*};
}

ids!(
    /// A media entry's id.
    MediaId,
    /// A sequence's id.
    SequenceId,
    /// A track's id.
    TrackId,
    /// A clip's id.
    ClipId,
    /// A key's id, on a clip's view track or a target's path.
    KeyId,
    /// A marker's id.
    MarkerId,
    /// A look-at target's id.
    TargetId,
);

/// A project. Its parts are read through the accessors and changed only
/// by [`Project::apply`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    /// Raised by every applied list of edits, undo and redo included, and
    /// never lowered; A2's `if_revision` compares it.
    revision: u64,
    /// The next id to hand out. Ids are never reused, so undo never
    /// lowers it.
    next_id: u64,
    /// Sorted by id.
    media: Vec<Media>,
    /// One until nested sequences (M5.12).
    sequences: Vec<Sequence>,
    /// Look-at targets, project-wide, sorted by id.
    targets: Vec<Target>,
}

/// A media file the project uses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Media {
    #[serde(default)]
    pub id: MediaId,
    /// Absolute in memory; relative to the project file's folder when
    /// saved (M2 plan section 5.2).
    pub path: PathBuf,
    /// What the file was when it was added, to say when it has changed.
    pub fingerprint: Fingerprint,
    /// The stream a clip's timing follows: for a camera's file, the
    /// first lens track.
    pub video: MediaVideo,
    /// What the pixels are (M3 plan 11.1). A schema 1 media has none,
    /// which reads as equirect; schema 2 and later always write it.
    #[serde(default)]
    pub source: Source,
    /// The caps over the poles (M3.20). A schema 1 media has none, which
    /// reads as no caps; schema 2 and later always write them, and a
    /// media of theirs without them is refused, as one without `source`
    /// is.
    #[serde(default)]
    pub caps: Caps,
    /// The stabilisation (M4.7, D110). A schema 1 to 3 media has none,
    /// which reads as Off ([`Stabilize::default`]); schema 4 and later
    /// always write it, and a media of theirs without it is refused, as
    /// one without `source` or `caps` is.
    #[serde(default)]
    pub stabilize: Stabilize,
}

/// What identifies a media file's contents cheaply (M2 plan section 5.3):
/// its size and a hash of its first MiB, beside the video's own numbers
/// in [`MediaVideo`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fingerprint {
    /// The file's size in bytes.
    pub bytes: u64,
    /// FNV-1a 64 of the first [`file::HEAD_BYTES`] (or the whole file
    /// when shorter), as 16 hex digits.
    pub head: String,
}

/// The video stream a clip shows, as probed when the media was added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaVideo {
    /// The stream's index in the file.
    pub stream: u32,
    pub width: u32,
    pub height: u32,
    /// The stream's frame rate (its average for a variable-rate stream).
    pub rate: FrameRate,
    /// From the first frame's start to the last frame's end, in clip time
    /// (0 at the first presented frame).
    pub duration: Time,
}

/// A sequence: what is exported.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sequence {
    #[serde(default)]
    pub id: SequenceId,
    pub name: String,
    /// The export's frame rate: the clip's by default.
    pub rate: FrameRate,
    pub output: Output,
    /// The export choices last made for this sequence.
    pub export: ExportSettings,
    /// Video and audio tracks in any order; a frame shows the topmost
    /// video clip under it, the last video track's first (D120).
    pub tracks: Vec<Track>,
    /// The sequence's own markers, in its time, sorted by time, then id.
    /// One may lie past the sequence's end, which edits move. Schema 6
    /// (D130).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
    /// The saved In and Out, in the sequence's time: what the window's
    /// loop, its Export window and a render without a range take.
    /// Schema 6 (D130).
    #[serde(default, skip_serializing_if = "InOut::is_empty")]
    pub range: InOut,
}

/// A sequence's saved In and Out, either or both left out: In alone
/// marks from it to the sequence's end, Out alone from its start (D130).
/// When both are set In is before Out. Either may lie past the
/// sequence's end, which edits move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InOut {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Time>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Time>,
}

impl InOut {
    /// Neither In nor Out.
    pub const NONE: InOut = InOut {
        start: None,
        end: None,
    };

    /// Whether neither is set.
    pub fn is_empty(&self) -> bool {
        self.start.is_none() && self.end.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    #[serde(default)]
    pub id: TrackId,
    pub kind: TrackKind,
    /// Sorted by `at`, then id; on one track their spans never overlap
    /// (D120).
    pub clips: Vec<Clip>,
    /// Shown in the timeline; empty reads as "V1", "A2" and so on
    /// ([`Sequence::track_label`]). Schema 5.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Left out of what is seen or heard, the export's too. Schema 5.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub muted: bool,
    /// No editing operation changes its clips (D121). Schema 5.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Video,
    /// Schema 5: a clip's sound, with no picture (D120).
    Audio,
}

/// A clip: a trimmed piece of a media file, and how the camera looks at
/// it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    #[serde(default)]
    pub id: ClipId,
    pub media: MediaId,
    /// The trim: the source's [start, end), in its own time.
    pub source: Range,
    /// Where the clip starts in the sequence: its span there is `[at,
    /// at + duration)` (D120).
    pub at: Time,
    /// In the source's time, sorted by time, then id.
    pub markers: Vec<Marker>,
    /// How the camera looks, in the source's time. An audio clip's is
    /// kept (a split copies it) and never drawn.
    pub view: ViewAnim,
    /// The clip on a track of the other kind cut with this one from the
    /// same media, which editing operations move with it (D120's links;
    /// J and L cuts trim one alone). Schema 5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<ClipId>,
    /// A video clip's own sound: heard unless turned off, as it is once
    /// its sound is laid on an audio track (M5.9, D130). Written only
    /// when off. Schema 6.
    #[serde(default, skip_serializing_if = "ClipAudio::is_on")]
    pub audio: ClipAudio,
}

/// Whether a video clip's own sound is heard (M5.9, D130). Insert and
/// overwrite that lay the sound on an audio track turn it off; linking,
/// unlinking and removing the sound leave it as it is, so what is heard
/// changes only when this does. An audio clip's is always on: it is its
/// sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipAudio {
    pub enabled: bool,
}

impl ClipAudio {
    /// Heard.
    pub const ON: ClipAudio = ClipAudio { enabled: true };
    /// Not heard.
    pub const OFF: ClipAudio = ClipAudio { enabled: false };

    /// Whether it is heard, the default, which the file leaves out.
    pub fn is_on(&self) -> bool {
        self.enabled
    }
}

impl Default for ClipAudio {
    fn default() -> Self {
        ClipAudio::ON
    }
}

/// A span of time, [start, end).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub start: Time,
    pub end: Time,
}

/// A named moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Marker {
    #[serde(default)]
    pub id: MarkerId,
    pub at: Time,
    #[serde(default)]
    pub name: String,
}

/// What a sequence exports.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Output {
    /// A virtual camera's picture, `short_side` pixels on its short side
    /// (1080, 1440 or 2160).
    Flat { aspect: Aspect, short_side: u32 },
    /// The whole sphere, `width` × `width / 2`, turned so that
    /// `orientation` is its centre (D33's `world = q · view`).
    Equirect {
        width: u32,
        orientation: Orientation,
    },
}

/// A flat output's shape, width to height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aspect {
    #[serde(rename = "16:9")]
    Wide,
    #[serde(rename = "9:16")]
    Portrait,
    #[serde(rename = "1:1")]
    Square,
    #[serde(rename = "4:5")]
    Tall,
}

impl Aspect {
    pub const ALL: [Aspect; 4] = [Aspect::Wide, Aspect::Portrait, Aspect::Square, Aspect::Tall];

    /// Width and height in whole numbers: 16:9 is (16, 9).
    pub fn ratio(self) -> (u32, u32) {
        match self {
            Aspect::Wide => (16, 9),
            Aspect::Portrait => (9, 16),
            Aspect::Square => (1, 1),
            Aspect::Tall => (4, 5),
        }
    }
}

impl Output {
    /// The default for a new sequence: flat 16:9 at 1080.
    pub const DEFAULT: Output = Output::Flat {
        aspect: Aspect::Wide,
        short_side: 1080,
    };

    /// The picture's size in pixels, width then height.
    pub fn size(&self) -> (u32, u32) {
        match *self {
            Output::Flat { aspect, short_side } => {
                let (w, h) = aspect.ratio();
                let s = u64::from(short_side);
                // Exact for every listed size; validate refuses others.
                let long = |a: u32, b: u32| (s * u64::from(a) / u64::from(b)) as u32;
                if w >= h {
                    (long(w, h), short_side)
                } else {
                    (short_side, long(h, w))
                }
            }
            Output::Equirect { width, .. } => (width, width / 2),
        }
    }
}

/// The export choices kept with a sequence (M2 plan section 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportSettings {
    pub codec: Codec,
    pub quality: Quality,
    pub encoder: EncoderChoice,
    pub audio: AudioChoice,
    pub motion_blur: bool,
}

impl ExportSettings {
    /// The defaults for an output: H.264 for flat, which everything
    /// plays; HEVC for 360, which plays more widely above 4096 wide,
    /// where H.264 needs level 6.
    pub fn default_for(output: &Output) -> ExportSettings {
        ExportSettings {
            codec: match output {
                Output::Flat { .. } => Codec::H264,
                Output::Equirect { .. } => Codec::Hevc,
            },
            quality: Quality::High,
            encoder: EncoderChoice::Auto,
            audio: AudioChoice::Copy,
            motion_blur: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Codec {
    H264,
    Hevc,
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    High,
    Medium,
    Small,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EncoderChoice {
    /// The GPU's encoder where it has one for the codec, else software.
    Auto,
    Vaapi,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioChoice {
    /// The source's packets, trimmed exactly where the codec allows.
    Copy,
    /// Decoded and encoded again as AAC.
    Aac,
    None,
}

/// The view a new project starts with: what the viewer shows when the
/// clip is opened.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InitialView {
    pub orientation: Orientation,
    /// Horizontal field of view, in degrees.
    pub fov_deg: f64,
    pub projection: Projection,
}

/// The view an untitled project starts with: the viewer's own default,
/// forward and level through a 100° rectilinear lens. The GUI and A2's
/// `project` create make the same project of a clip.
pub const INITIAL_VIEW: InitialView = InitialView {
    orientation: Orientation::IDENTITY,
    fov_deg: 100.0,
    projection: Projection::Rectilinear,
};

impl InitialView {
    /// A new clip's view: this as the one key of each of its three
    /// tracks, at `at` (the clip's source start), with ids left for
    /// `apply` to give. Opening a file, an agent's `insert` and
    /// `overwrite`, and [`Project::untitled`] make a clip's view so.
    pub fn anim(self, at: Time) -> ViewAnim {
        let mut anim = ViewAnim {
            mode: OrientMode::Level,
            orientation: KeyTrack::one(KeyId::NEW, Orient::View(self.orientation), Ease::SMOOTH),
            fov: KeyTrack::one(KeyId::NEW, self.fov_deg, Ease::SMOOTH),
            projection: KeyTrack::one(KeyId::NEW, LensShape::Pure(self.projection), Ease::STOP),
        };
        for k in &mut anim.orientation.keys {
            k.at = at;
        }
        for k in &mut anim.fov.keys {
            k.at = at;
        }
        for k in &mut anim.projection.keys {
            k.at = at;
        }
        anim
    }
}

impl Project {
    /// The untitled project opening `media` makes (M2 plan section 3.2):
    /// one sequence at the clip's rate, flat 16:9 1080p, one track, one
    /// clip over the whole file, and `view` as the one key on each of the
    /// view's tracks, at the source's start. `media`'s id is given here.
    pub fn untitled(mut media: Media, view: InitialView) -> Result<Project, Problem> {
        // As a saved project loads it, so save then load gives it back.
        media.path = file::lexical(&media.path);
        let mut p = Project {
            revision: 0,
            next_id: 1,
            media: Vec::new(),
            sequences: Vec::new(),
            targets: Vec::new(),
        };
        let name = media
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Sequence".to_owned());
        // A file name may hold what a name may not.
        let name: String = name
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(limits::MAX_NAME_CHARS)
            .collect();
        let name = if name.trim().is_empty() {
            "Sequence".to_owned()
        } else {
            name
        };
        let media_id = MediaId(p.take_id());
        let sequence = SequenceId(p.take_id());
        let track = TrackId(p.take_id());
        let clip = ClipId(p.take_id());
        // The keys' ids in the tracks' order: orientation, fov, projection.
        let mut anim = view.anim(Time::ZERO);
        for k in &mut anim.orientation.keys {
            k.id = KeyId(p.take_id());
        }
        for k in &mut anim.fov.keys {
            k.id = KeyId(p.take_id());
        }
        for k in &mut anim.projection.keys {
            k.id = KeyId(p.take_id());
        }
        let rate = media.video.rate;
        let end = media.video.duration;
        p.media.push(Media {
            id: media_id,
            ..media
        });
        p.sequences.push(Sequence {
            id: sequence,
            name,
            rate,
            output: Output::DEFAULT,
            export: ExportSettings::default_for(&Output::DEFAULT),
            markers: Vec::new(),
            range: InOut::NONE,
            tracks: vec![Track {
                id: track,
                kind: TrackKind::Video,
                name: String::new(),
                muted: false,
                locked: false,
                clips: vec![Clip {
                    id: clip,
                    media: media_id,
                    source: Range {
                        start: Time::ZERO,
                        end,
                    },
                    at: Time::ZERO,
                    markers: Vec::new(),
                    view: anim,
                    link: None,
                    audio: ClipAudio::ON,
                }],
            }],
        });
        p.validate()?;
        Ok(p)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn media(&self) -> &[Media] {
        &self.media
    }

    pub fn sequences(&self) -> &[Sequence] {
        &self.sequences
    }

    pub fn targets(&self) -> &[Target] {
        &self.targets
    }

    pub fn media_by_id(&self, id: MediaId) -> Option<&Media> {
        self.media.iter().find(|m| m.id == id)
    }

    /// The same project reading each media file from `path(m)` instead:
    /// an agent's render reads the files it checked through their
    /// descriptors (a2-plan 5.3). Not an edit: no history records it,
    /// and the copy isn't saved.
    pub fn reading_media_from(mut self, mut path: impl FnMut(&Media) -> PathBuf) -> Project {
        for m in &mut self.media {
            m.path = path(m);
        }
        self
    }

    pub fn target(&self, id: TargetId) -> Option<&Target> {
        self.targets.iter().find(|t| t.id == id)
    }

    /// Every clip, in sequence and track order.
    pub fn clips(&self) -> impl Iterator<Item = &Clip> {
        self.sequences
            .iter()
            .flat_map(|s| &s.tracks)
            .flat_map(|t| &t.clips)
    }

    pub fn clip(&self, id: ClipId) -> Option<&Clip> {
        self.clips().find(|c| c.id == id)
    }

    /// The first clip of the sequence's first track that has one: the
    /// clip a surface that edits one clip shows. A surface that renders
    /// the sequence must first ask [`Project::single_clip`], which refuses
    /// a sequence of more than one clip until that surface reads the
    /// sequence (M5.2 to M5.5).
    ///
    /// # Panics
    ///
    /// If the sequence has no clip, which only a test's project can.
    pub fn the_clip(&self) -> &Clip {
        let s = &self.sequences[0];
        let i = s
            .tracks
            .iter()
            .position(|t| !t.clips.is_empty())
            .unwrap_or(0);
        &s.tracks[i].clips[0]
    }

    /// The project's one sequence (M5.12 adds more).
    pub fn the_sequence(&self) -> &Sequence {
        &self.sequences[0]
    }

    /// `Ok` with the clip when the sequence is M2's shape, one video
    /// clip at 0 on an unmuted track, its own sound on, and nothing
    /// else; otherwise
    /// `Code::Limit`, naming `surface`, for the surfaces that don't yet
    /// read a sequence of clips. A muted track's clip isn't M2's shape:
    /// it is left out of what is seen and heard, so the surfaces that
    /// read a sequence show nothing there. Nor is a clip whose own sound
    /// is off (M5.9): the surfaces that read a sequence play it silent.
    pub fn single_clip(&self, surface: &str) -> Result<&Clip, Problem> {
        let s = self.the_sequence();
        let clips: usize = s.tracks.iter().map(|t| t.clips.len()).sum();
        let first = s
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Video)
            .find_map(|t| t.clips.first().map(|c| (t, c)));
        match first {
            Some((t, c)) if clips == 1 && c.at == Time::ZERO && !t.muted && c.audio.is_on() => {
                Ok(c)
            }
            Some((t, c)) if clips == 1 && c.at == Time::ZERO && !t.muted => Err(Problem::new(
                Code::Limit,
                format!(
                    "{surface} handles one video clip at the sequence's start with its own \
                     sound, and this sequence's one clip {} has its sound turned off, which \
                     this version of {surface} can't play yet; turn it on (set_clip's audio)",
                    c.id
                ),
            )),
            Some((t, c)) if clips == 1 && c.at == Time::ZERO && t.muted => Err(Problem::new(
                Code::Limit,
                format!(
                    "{surface} handles one video clip at the sequence's start on a track that \
                     isn't muted, and this sequence's one clip is on muted track {}, which this \
                     version of {surface} can't show yet; unmute the track (set_track)",
                    t.id
                ),
            )),
            _ => Err(Problem::new(
                Code::Limit,
                format!(
                    "{surface} handles one video clip at the sequence's start, and this \
                     sequence has {clips} clips on {} tracks, which this version of {surface} \
                     can't show yet",
                    s.tracks.len()
                ),
            )),
        }
    }

    /// Whether the project is M2's one clip ([`Project::single_clip`]),
    /// which takes its trim: its sequence's own markers and saved In and
    /// Out are kept but neither shown nor used until it has more clips
    /// (the M5.9 review's second finding).
    pub fn is_one_clip(&self) -> bool {
        self.single_clip("").is_ok()
    }

    /// The part of the sequence its saved In and Out mark, as every
    /// surface takes it without a range of its own (the M5.9 review's
    /// second finding): the window's Export and loop, agents' `render`,
    /// `compare`, `look` and `check`, and `spherecut render`.
    /// [`Sequence::marked`] for any sequence but M2's one clip, and
    /// `None` for that ([`Project::is_one_clip`]), or where the pair marks
    /// nothing, an In at or past the end, which every surface takes as
    /// all of the sequence and says so ([`Project::saved_range_unused`]).
    pub fn saved_range(&self) -> Option<Range> {
        if self.is_one_clip() {
            return None;
        }
        self.the_sequence().marked()
    }

    /// Why the sequence's stored In and Out aren't taken, in words for a
    /// warning, where some are stored and [`Project::saved_range`] is
    /// `None`; `None` otherwise.
    pub fn saved_range_unused(&self) -> Option<String> {
        let s = self.the_sequence();
        if s.range.is_empty() {
            return None;
        }
        if self.is_one_clip() {
            return Some(
                "the project is one clip at the sequence's start, which takes its trim: the \
                 sequence's saved In and Out are kept for when it has more clips"
                    .to_owned(),
            );
        }
        if s.marked().is_some() {
            return None;
        }
        let secs = |t: Time| {
            let s = format!("{:.3}", t.to_secs_f64());
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        };
        Some(format!(
            "the sequence's saved In at {} s is at or past its end at {} s, so it marks \
             nothing: all of the sequence is taken",
            secs(s.range.start.unwrap_or(Time::ZERO)),
            secs(s.end())
        ))
    }

    /// The sequence and track holding clip `id`.
    pub fn track_of(&self, id: ClipId) -> Option<(&Sequence, &Track)> {
        self.sequences.iter().find_map(|s| {
            s.tracks
                .iter()
                .find(|t| t.clips.iter().any(|c| c.id == id))
                .map(|t| (s, t))
        })
    }

    /// Track `id`, with its sequence.
    pub fn track(&self, id: TrackId) -> Option<(&Sequence, &Track)> {
        self.sequences
            .iter()
            .find_map(|s| s.tracks.iter().find(|t| t.id == id).map(|t| (s, t)))
    }

    /// Whether `other` holds the same things, whatever the two revisions
    /// and id counters: what undoing every step gives back.
    pub fn same_content(&self, other: &Project) -> bool {
        self.media == other.media
            && self.sequences == other.sequences
            && self.targets == other.targets
    }

    fn take_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub(crate) fn clip_mut(&mut self, id: ClipId) -> Option<&mut Clip> {
        self.sequences
            .iter_mut()
            .flat_map(|s| &mut s.tracks)
            .flat_map(|t| &mut t.clips)
            .find(|c| c.id == id)
    }

    pub(crate) fn sequence_mut(&mut self, id: SequenceId) -> Option<&mut Sequence> {
        self.sequences.iter_mut().find(|s| s.id == id)
    }
}

impl Sequence {
    /// Where the sequence ends: the latest clip end on any track, 0 with
    /// none.
    pub fn end(&self) -> Time {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .map(Clip::end)
            .max()
            .unwrap_or(Time::ZERO)
    }

    /// The name the timeline shows for `track`: its own, or "V1", "A1"
    /// counted among the tracks of its kind, first track first.
    pub fn track_label(&self, track: &Track) -> String {
        if !track.name.is_empty() {
            return track.name.clone();
        }
        let n = self
            .tracks
            .iter()
            .filter(|t| t.kind == track.kind)
            .position(|t| t.id == track.id)
            .map_or(0, |i| i + 1);
        match track.kind {
            TrackKind::Video => format!("V{n}"),
            TrackKind::Audio => format!("A{n}"),
        }
    }

    /// The part of the sequence its saved In and Out mark, held to the
    /// sequence: from In (its start without one) to Out (its end without
    /// one, or where Out lies past it). `None` with neither set, or when
    /// they mark no time of the sequence: an In at or past its end.
    pub fn marked(&self) -> Option<Range> {
        if self.range.is_empty() {
            return None;
        }
        let end = self.end();
        let start = self.range.start.unwrap_or(Time::ZERO);
        let end = self.range.end.map_or(end, |out| out.min(end));
        (start < end).then_some(Range { start, end })
    }

    /// The sequence's marker `id`.
    pub fn marker(&self, id: MarkerId) -> Option<&Marker> {
        self.markers.iter().find(|m| m.id == id)
    }

    /// The topmost video clip whose span holds `t`, with the time in its
    /// source: what the frame at `t` shows (D120). The last video track
    /// is the top; a muted track shows nothing.
    pub fn video_at(&self, t: Time) -> Option<(&Clip, Time)> {
        self.tracks
            .iter()
            .rev()
            .filter(|tr| tr.kind == TrackKind::Video && !tr.muted)
            .find_map(|tr| tr.clip_at(t))
            .map(|c| (c, c.source_time(t)))
    }
}

impl Track {
    /// The clip whose span `[at, end)` holds `t`.
    pub fn clip_at(&self, t: Time) -> Option<&Clip> {
        // Clips are sorted and disjoint: the last that starts at or
        // before t is the only one that can hold it.
        let i = self.clips.partition_point(|c| c.at <= t);
        let c = self.clips.get(i.checked_sub(1)?)?;
        (t < c.end()).then_some(c)
    }
}

impl Clip {
    /// Where the clip ends in the sequence.
    pub fn end(&self) -> Time {
        self.at.checked_add(self.duration()).unwrap_or(self.at)
    }

    /// The source time the sequence's `t` shows (1:1 until M5.11's
    /// speed).
    pub fn source_time(&self, t: Time) -> Time {
        t.checked_sub(self.at)
            .and_then(|d| self.source.start.checked_add(d))
            .unwrap_or(self.source.start)
    }

    /// The sequence time that shows source time `s`.
    pub fn sequence_time(&self, s: Time) -> Time {
        s.checked_sub(self.source.start)
            .and_then(|d| self.at.checked_add(d))
            .unwrap_or(self.at)
    }

    /// The clip's length in the sequence.
    pub fn duration(&self) -> Time {
        // validate keeps start < end, both small enough to subtract.
        self.source
            .end
            .checked_sub(self.source.start)
            .unwrap_or(Time::ZERO)
    }

    pub fn marker(&self, id: MarkerId) -> Option<&Marker> {
        self.markers.iter().find(|m| m.id == id)
    }
}

#[cfg(test)]
pub(crate) mod testutil;

#[cfg(test)]
mod tests {
    use super::*;
    use testutil::{media, view};

    /// An untitled project's clip has the view `InitialView::anim` makes,
    /// its keys at the source's start with the ids `untitled` gave in the
    /// tracks' order; another clip's keys sit at its own source start.
    /// Control: the keys at 0 aren't a clip's from 2 s.
    #[test]
    fn a_new_clips_view_is_the_initial_views_at_its_source_start() {
        let p = Project::untitled(media("/m/a.mp4", 10), INITIAL_VIEW).unwrap();
        let mut got = p.the_clip().view.clone();
        let ids: Vec<u64> = [&got.orientation.keys[0].id, &got.fov.keys[0].id]
            .into_iter()
            .chain([&got.projection.keys[0].id])
            .map(|k| k.0)
            .collect();
        assert_eq!(ids, [5, 6, 7]);
        got.orientation.keys[0].id = KeyId::NEW;
        got.fov.keys[0].id = KeyId::NEW;
        got.projection.keys[0].id = KeyId::NEW;
        assert_eq!(got, INITIAL_VIEW.anim(Time::ZERO));
        let later = INITIAL_VIEW.anim(Time::from_secs(2));
        assert_eq!(later.fov.keys[0].at, Time::from_secs(2));
        assert_eq!(later.projection.keys[0].at, Time::from_secs(2));
        assert_ne!(later, INITIAL_VIEW.anim(Time::ZERO), "control");
    }

    #[test]
    fn output_sizes() {
        let flat = |aspect, short_side| Output::Flat { aspect, short_side }.size();
        assert_eq!(flat(Aspect::Wide, 1080), (1920, 1080));
        assert_eq!(flat(Aspect::Wide, 1440), (2560, 1440));
        assert_eq!(flat(Aspect::Wide, 2160), (3840, 2160));
        assert_eq!(flat(Aspect::Portrait, 1080), (1080, 1920));
        assert_eq!(flat(Aspect::Square, 1440), (1440, 1440));
        assert_eq!(flat(Aspect::Tall, 1080), (1080, 1350));
        assert_eq!(flat(Aspect::Tall, 2160), (2160, 2700));
        let eq = Output::Equirect {
            width: 7680,
            orientation: Orientation::IDENTITY,
        };
        assert_eq!(eq.size(), (7680, 3840));
        // Every listed size is a multiple of 4 wide and even tall, as the
        // YUV pass needs (M2 plan section 7.3).
        for aspect in Aspect::ALL {
            for s in limits::FLAT_SHORT_SIDES {
                let (w, h) = flat(aspect, s);
                assert!(w % 4 == 0 && h % 2 == 0, "{aspect:?} {s}: {w}x{h}");
            }
        }
    }

    #[test]
    fn untitled_project() {
        let p = Project::untitled(media("/clips/VID_1.mp4", 10), view()).unwrap();
        assert_eq!(p.revision(), 0);
        assert_eq!(p.next_id(), 8);
        let s = p.the_sequence();
        assert_eq!(s.name, "VID_1");
        assert_eq!(s.rate, FrameRate::FPS_30);
        assert_eq!(s.output, Output::DEFAULT);
        let c = p.the_clip();
        assert_eq!(c.media, p.media()[0].id);
        assert_eq!(c.source.start, Time::ZERO);
        assert_eq!(c.source.end, Time::from_secs(10));
        assert_eq!(c.view.orientation.keys.len(), 1);
        assert_eq!(c.view.projection.keys[0].ease, Ease::STOP);
        let mut ids: Vec<u64> = vec![p.media()[0].id.0, s.id.0, s.tracks[0].id.0, c.id.0];
        ids.extend(c.view.orientation.keys.iter().map(|k| k.id.0));
        ids.extend(c.view.fov.keys.iter().map(|k| k.id.0));
        ids.extend(c.view.projection.keys.iter().map(|k| k.id.0));
        assert_eq!(ids, (1..8).collect::<Vec<_>>());
    }

    #[test]
    fn untitled_refuses_a_view_it_cannot_hold() {
        let mut v = view();
        v.fov_deg = 2.0;
        let e = Project::untitled(media("/clips/a.mp4", 10), v).unwrap_err();
        assert_eq!(e.code, Code::OutOfRange);
        let e = Project::untitled(media("relative.mp4", 10), view()).unwrap_err();
        assert_eq!(e.code, Code::Invalid);
    }
}
