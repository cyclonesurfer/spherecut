//! Stabilization maths for M4 (`docs/design/m4-plan.md`, DECISIONS D100
//! to D107): the camera's orientation from its own gyroscope and
//! accelerometer, in `f64`, with glam, and nothing else: no I/O, no
//! FFmpeg, no GPU (D100). The camera crate reads the samples
//! (`camera::insta360::imu`) and holds each camera model's mounting and
//! time offset as data (D107); this crate doesn't depend on it, nor it on
//! this one, and whoever uses both joins them.
//!
//! # Frames (m4-plan section 4, D101)
//!
//! All rotations are unit quaternions ([`glam::DQuat`]), never Euler
//! angles inside the maths. `R_ab` turns a direction in frame `b` into
//! frame `a`.
//!
//! | Frame | Axes | Where it comes from |
//! |---|---|---|
//! | body `b` | the IMU's own axes | the camera's IMU record |
//! | rig `r` | D33: +X right, +Y up, −Z forward, lens 0 forward | M3's rig (sphere's `rig`) |
//! | world `w` | +Y up (gravity is −Y), heading 0 the rig's at the clip's reference time | M4 |
//! | display `d` | what the viewer and the export look around in | M4 |
//!
//! * `M = R_rb`, rig from body ([`Mount`]), a constant per camera model.
//! * The camera's orientation `C(t) = R_wr(t)`, world from rig, and the
//!   IMU's `R_wb(t) = C(t) · M`, which [`integrate()`] gives from the
//!   body rates, right-handed: `dR_wb/dt = R_wb [ω]×`.
//! * The mode's target `T(t) = R_wd(t)`, and the stabilisation rotation
//!   `S(t) = T(t)⁻¹ · C(t)`, display from rig; the renderer samples the
//!   source at `S⁻¹ · d_display` before the view, so Off (`S = I`) is M3's
//!   picture exactly.
//!
//! The accelerometer reads specific force in g: `a_b = R_wbᵀ (lin_acc +
//! Y)`, so at rest it reads +1 g along the body's up.
//!
//! # Modules
//!
//! * [`clip`]: the one entry point, a clip's motion analysed once from
//!   its samples and mount ([`ClipMotion`]), and its stabilisation over
//!   the whole source looked up at any time ([`StabilizedTrack`]).
//! * [`imu`]: samples, checked once ([`ImuSeries`]): bad and backward
//!   stamps dropped, gaps flagged, runs split (m4-plan section 5).
//! * [`mount`]: rig from body.
//! * [`integrate`](mod@integrate): the gyro's integration (m4-plan section 5).
//! * [`bias`]: the gyro's bias from still spans (m4-plan 6.3).
//! * [`fuse`](mod@fuse): gravity fusion, forward and backward, tilt only,
//!   trusted adaptively, and the bias refitted without a still span
//!   (m4-plan 6.1 to 6.3).
//! * [`heading`](mod@heading): the camera's heading from its rates,
//!   pulled to where it faces (faster for a large gap), unwrapped, so it
//!   holds through flips (m4-plan 7.2).
//! * [`stabilize`](mod@stabilize): the modes Off, Lock, Follow heading and
//!   Free, their smoothing, and the stabilisation rotation `S` per frame
//!   (m4-plan 7.1 and 7.3), or over the whole source and looked up at any
//!   time ([`StabilizedTrack`]).
//! * [`synth`]: a synthetic IMU over known trajectories, for tests here
//!   and downstream (m4-plan 6.4).
//! * [`visual`]: the picture's own rotation between two frames, by direct
//!   photometric alignment of low-resolution equirects (m4-plan 8.2).
//! * [`sync`](mod@sync): the IMU-to-video offset (and, for an unknown
//!   camera, the mount) from those rotations, or a typed refusal
//!   (m4-plan 8.2).

#![forbid(unsafe_code)]

pub mod bias;
pub mod clip;
pub mod fuse;
pub mod heading;
pub mod imu;
pub mod integrate;
pub mod mount;
pub mod stabilize;
pub mod sync;
pub mod synth;
pub mod visual;

pub use bias::{BiasEstimate, BiasSource, estimate_bias};
pub use clip::{ClipError, ClipMotion};
pub use fuse::{Fused, FusionParams, FusionReport, ParamError, Refit, fuse};
pub use heading::{Heading, heading};
pub use imu::{Gap, ImuError, ImuReport, ImuSample, ImuSeries};
pub use integrate::{Track, integrate, integrate_from};
pub use mount::{Mount, MountError};
pub use stabilize::{
    CameraTrack, Mode, Settings, SettingsError, StabilizedTrack, TrackError, stabilize,
};
pub use sync::{MountFit, SyncEstimate, SyncParams, SyncRefusal, VisualPair, estimate_mount, sync};
pub use visual::{Equirect, VisualError, VisualRotation, rotation_between, rotation_between_from};
