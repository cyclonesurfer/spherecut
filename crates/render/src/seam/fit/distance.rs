//! Estimate distance's fit (M3 plan 13.4): the q of each 15° sector over
//! a few frames of one time's neighbourhood, the rig held whole (geometry
//! and tune, both lenses' rotations and centres), and their median. Each
//! frame pairs both lenses at one time, so a moving camera measures depth
//! as a still one does, and no frame is asked to be at rest.

use spherecut_sphere::rig::Rig;

use super::fine::{Data, Fit, Meter, Model, Point, Scene};
use super::{FitOptions, FramePair, Kind, SECTORS, judge, measured};
use crate::RenderError;
use crate::reference::LensPair;
use crate::seam::{StripSpec, strips_of, tier_for};

/// The fewest sectors whose median a distance is taken from: with fewer,
/// [`sector_q`] refuses ([`DistanceError::TooFewSectors`]). The 1.5 m
/// fixture (synth's `near_spec(1.5)`, a textured sphere all round, at
/// 768² and Tier 1) measures all 24, and this is 24 less a margin of 16,
/// two thirds of the ring, for what footage leaves unmeasured (the
/// tripod about the nadir, sky, a flat wall): the design's 8, a third of
/// the ring, above the 6 that a quarter turn measures, which
/// `tests/fine_tune.rs` refuses.
pub const MIN_SECTORS: usize = 8;

/// What the fit reads.
#[derive(Debug)]
pub struct DistanceInput {
    /// The rig the strips are unwrapped under: the project's, as built.
    pub rig: Rig,
    /// The frames, by track, with [`FramePair::next`] unread.
    pub frames: Vec<FramePair>,
}

/// The distance the seam shows at one time.
#[derive(Debug, Clone, PartialEq)]
pub struct Distance {
    /// The sectors' median q in m⁻¹ (`judge::median_q`), not clamped: the
    /// caller clamps it to the tune's bounds (`validate`'s 0 to 3.34).
    pub q_per_m: f64,
    /// Each sector's q in m⁻¹, from φ = 0, NaN where no bin measured it.
    pub sectors: [f64; SECTORS],
    /// How many sectors measured one.
    pub measured: usize,
    /// How many frames were read.
    pub frames: usize,
    /// The strips' spec ([`crate::seam::tier_for`]'s tier).
    pub spec: StripSpec,
}

/// Why [`sector_q`] gave no distance.
#[derive(Debug, thiserror::Error)]
pub enum DistanceError {
    /// No frames were given.
    #[error("no frames to measure")]
    NoFrames,
    /// Fewer than [`MIN_SECTORS`] sectors measured a q.
    #[error(
        "only {measured} of the seam's {SECTORS} sectors measured a distance, and {need} are \
         needed"
    )]
    TooFewSectors { measured: usize, need: usize },
    /// `stopped` said to stop before a frame.
    #[error("stopped")]
    Stopped,
    /// The reference refused the frames' planes.
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// The per-sector q over `input`'s frames, on strips of the spec of
/// [`crate::seam::tier_for`]'s tier for `input.rig`, the rig held whole
/// and each sector's q free in the fit's bounds, asking `stopped` before
/// each frame; and their median over the sectors that measured one.
///
/// It is stage F's sector profile with nothing else free: each frame's
/// pair is made ready, unwrapped under `input.rig` on the CPU reference
/// ([`strips_of`]) and its bins measured, one frame's pair at a time;
/// no bin is left out by where it lies, as no down is known here for
/// stage F's leave-out about the nadir, while the NCC gate still leaves
/// out what matched nothing; and each sector's q is the one
/// that leaves its bins least under the Huber weights, clamped to
/// [`super::fine::Q_BOUNDS`], against the field `input.rig` itself shows
/// of a far scene and the slope of a near one, as stage F's are. The
/// options are [`FitOptions::new`]'s for [`Kind::Wall`], whose q is free
/// in each sector (its NCC gate, mismatch floor and dark floor as they
/// are), at this spec.
pub fn sector_q(
    input: &DistanceInput,
    stopped: &dyn Fn() -> bool,
) -> Result<Distance, DistanceError> {
    if input.frames.is_empty() {
        return Err(DistanceError::NoFrames);
    }
    let spec = tier_for(&input.rig).spec();
    let opts = FitOptions {
        spec,
        ..FitOptions::new(Kind::Wall)
    };
    let mut frames = Vec::with_capacity(input.frames.len());
    for frame in &input.frames {
        if stopped() {
            return Err(DistanceError::Stopped);
        }
        let strips = {
            let pair = LensPair::new([frame.lenses[0].as_ref(), frame.lenses[1].as_ref()])?;
            strips_of(&pair, &input.rig, &spec)?
        };
        frames.push(measured(&strips, &spec, &opts.method));
    }
    // One set, and every bin kept.
    let sets = vec![0; frames.len()];
    let keep = vec![true; frames.first().map_or(0, Vec::len)];
    let data = Data::new(&frames, &sets, 1, &keep, &opts);
    let model = Model {
        under: &input.rig,
        truth: &input.rig,
        spec: &spec,
        scene: Scene::Sectors,
        // Slot pixels a canvas pixel reach the field only through
        // `moved`, which scales the centre's CX and CY by them; at a
        // point of zeros with nothing free nothing moves, so no value of
        // it can reach the field.
        slot_per_canvas: 1.0,
    };
    let meter = Meter::default();
    let at: Point = [0.0; 7];
    // Nothing free: the far field and the depth's slope are two
    // predicts, and the solve takes no step and predicts nothing more.
    let solved = Fit::new(model, &data, &opts, &[], &at, &meter).solve_linear(&at, &meter);
    let measured = solved.q.iter().filter(|q| q.is_finite()).count();
    if measured < MIN_SECTORS {
        return Err(DistanceError::TooFewSectors {
            measured,
            need: MIN_SECTORS,
        });
    }
    Ok(Distance {
        q_per_m: judge::median_q(&solved.q),
        sectors: solved.q,
        measured,
        frames: input.frames.len(),
        spec,
    })
}
