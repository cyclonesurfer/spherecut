//! Estimate distance's fit (M3 plan 13.4): the q of each 15° sector over
//! a few frames of one time's neighbourhood, the rig held whole (geometry
//! and tune, both lenses' rotations and centres) but for its q, and their
//! median. Each frame pairs both lenses at one time, so a moving camera
//! measures depth as a still one does, and no frame is asked to be at
//! rest. The strips are unwrapped at the project's q and then again at
//! each answer, a few times at most, and an answer is taken only once it
//! has settled with its bins in line; a scene past what that reaches, or
//! a seam that a turn of lens B leaves out of line whatever the distance,
//! is refused ([`DistanceError::PastReach`]), never answered with another
//! q.

use spherecut_sphere::rig::Rig;

use super::fine::{Data, Fit, Meter, Model, Point, Q_BOUNDS, Scene};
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

/// The most times [`sector_q`] unwraps the strips again, at its own
/// answer, after the first unwrap at the rig's q. On the near fixtures
/// every answer it found had settled by the fourth unwrap (0.4 m from q
/// 0.5 took four: at 0.5, 1.956, 2.008 and 2.494).
pub const MAX_ROUNDS: usize = 4;

/// How near the q its strips were unwrapped at an answer lies, in m⁻¹,
/// to have settled: unwrapped again at its own answer it would read the
/// same. Every answer found on the near fixtures lay within 0.007 of
/// its unwrap's q.
pub const SETTLE: f64 = 0.02;

/// How far from the rig's q, in m⁻¹, [`sector_q`] is known to find the
/// scene's, which its refusals name. It is measured, not set, and
/// nothing reads it but their words. On the near fixtures (synth's
/// `near_spec` and `rung3`, a 1° checker, at 768² and Tier 1:
/// `tests/fine_tune.rs`' grid, scene q 0 to 3.34 against rig q 0 to 3)
/// every scene less than 1 m⁻¹ from the rig's q was found, and of the 5
/// exactly 1 m⁻¹ off 3 were found and 2 refused; with the checker's
/// squares shaded at random, so that its pattern has no period, every
/// scene within 1.84 m⁻¹ was found. What holds it is the
/// search's ±3° (about 1.6 m⁻¹ of parallax) and, on a periodic texture,
/// the alias a bin reads nearest the shift its unwrap hands it.
pub const REACH_PER_M: f64 = 1.0;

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
    /// The median q in m⁻¹ (`judge::median_q`) of every sector that
    /// measured one. Each sector is held within [`Q_BOUNDS`], so the
    /// median lies within −1 to 3, and the caller's clamp to the tune's
    /// bounds (`validate`'s 0 to 3.34) acts only below 0. At 3 the scene
    /// may be nearer still, as [`Distance::at_bound`] says.
    pub q_per_m: f64,
    /// Each sector's q in m⁻¹, from φ = 0, held within [`Q_BOUNDS`], NaN
    /// where no bin measured it.
    pub sectors: [f64; SECTORS],
    /// How many sectors measured one.
    pub measured: usize,
    /// How many frames were read.
    pub frames: usize,
    /// The strips' spec ([`crate::seam::tier_for`]'s tier).
    pub spec: StripSpec,
    /// Whether `q_per_m` is the fit's nearest, [`Q_BOUNDS`]' 3 m⁻¹
    /// (about 0.33 m): the median is 3, so more than half the measured
    /// sectors were held there, and the scene may be nearer still.
    pub at_bound: bool,
    /// The median residual the answer's bins leave, each sector's q free
    /// above [`Q_BOUNDS`], in px at 3840² (`Stats::median_px`): within
    /// `judge::FLOOR_PX` for every answer [`sector_q`] gives.
    pub residual_px: f64,
    /// The q in m⁻¹ the strips were unwrapped at, in turn: the rig's
    /// first, then each answer the next was measured about.
    pub unwrapped_at: Vec<f64>,
}

/// Why [`sector_q`] gave no distance.
#[derive(Debug, thiserror::Error)]
pub enum DistanceError {
    /// No frames were given.
    #[error("no frames to measure")]
    NoFrames,
    /// Fewer than [`MIN_SECTORS`] sectors measured a q at one of the
    /// unwraps: the others' bins matched nothing within the search or
    /// were too plain to read, which the bins can't tell apart (a scene
    /// past the reach on a texture without a period leaves every bin
    /// unmatched, and so does sky).
    #[error(
        "only {measured} of the seam's {SECTORS} sectors measured a distance, and {need} are \
         needed: the others' bins matched nothing within this estimate's reach of the q \
         {from:.3}/m set now (about ±{REACH_PER_M:.0}/m), or had too little texture"
    )]
    TooFewSectors {
        measured: usize,
        need: usize,
        /// The rig's q, in m⁻¹.
        from: f64,
    },
    /// No answer settled with its bins in line within [`MAX_ROUNDS`]
    /// unwraps from the rig's q. Two causes look alike to the bins, and
    /// the words name both and what to do about each: the scene lies
    /// past what this estimate measures from the distance set now, or
    /// the seam has a turn of lens B that no distance explains, which
    /// leaves the answer's bins out of line along the seam whatever its
    /// q (on the 1.5 m fixture from q 0.2, lens B rolled 0.06° or more,
    /// or yawed or pitched 1°).
    #[error(
        "no one distance lines the seam up within this estimate's reach of the q {from:.3}/m \
         set now (about ±{REACH_PER_M:.0}/m): if Measure seam names a turn of lens B, Alt-drag \
         lens B to take it out; if not, set the distance by hand, with Shift+Alt-drag or the \
         Distance field, until the seam nearly lines up; then press again"
    )]
    PastReach {
        /// The rig's q, in m⁻¹.
        from: f64,
        /// The q in m⁻¹ the strips were unwrapped at, in turn.
        unwrapped_at: Vec<f64>,
    },
    /// `stopped` said to stop before a frame.
    #[error("stopped")]
    Stopped,
    /// The reference refused the frames' planes.
    #[error(transparent)]
    Render(#[from] RenderError),
}

/// Switches for the fit's own tests. All off by default; nothing but a
/// test sets one.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DistanceTest {
    /// One unwrap at the rig's q, each sector's q against the far field
    /// that rig shows and the depth's slope at `Scene::Sectors`' step,
    /// and its median taken whatever it is: the fit as it was before its
    /// rounds (2b9c23b), which the rule's controls run.
    pub one_pass_from_far: bool,
    /// One unwrap at the rig's q, its sectors about it, and its median
    /// taken whatever it is.
    pub one_pass: bool,
    /// The rounds, with an answer taken once it settles, whatever
    /// residual it leaves.
    pub no_floor: bool,
}

/// The per-sector q over `input`'s frames and its median, on strips of
/// the spec of [`crate::seam::tier_for`]'s tier for `input.rig`, the rig
/// held whole but for its q, asking `stopped` before each frame.
///
/// Each unwrap is stage F's sector profile with nothing else free, about
/// the q it is unwrapped at (`fine`'s `Scene::SectorsAbout`): each
/// frame's pair is made ready, unwrapped under the rig at that q on the
/// CPU reference ([`strips_of`]) and its bins measured, one frame's pair
/// at a time; no bin is left out by where it lies, as no down is known
/// here for stage F's leave-out about the nadir, while the NCC gate
/// still leaves out what matched nothing; and each sector's q is the one
/// that leaves its bins least under the Huber weights, against the field
/// the rig shows of a scene at that q all round and the depth's slope
/// from there, held to [`Q_BOUNDS`]. The options are
/// [`FitOptions::new`]'s for [`Kind::Wall`], whose q is free in each
/// sector (its NCC gate, mismatch floor and dark floor as they are), at
/// this spec.
///
/// The first unwrap is at `input.rig.q`, and each next at the answer
/// before it, [`MAX_ROUNDS`] more at most. An answer is taken once it
/// lies within [`SETTLE`] of the q its strips were unwrapped at and its
/// bins' median residual is within `judge::FLOOR_PX` (8.6's floor,
/// 1.5 px at 3840²). Settling alone proves nothing: a bin reads the
/// alias of a periodic texture nearest the shift its unwrap hands it, so
/// a scene unwrapped far from its own q can settle on an alias, as the
/// 0.36 m fixture did from q 0.5 at 2.211 with 26 px left, where every
/// true answer on the near fixtures left 0.115 px or less.
///
/// It refuses rather than answer otherwise: [`DistanceError::PastReach`]
/// when an answer settles out of line or none settles, and
/// [`DistanceError::TooFewSectors`] when an unwrap measures fewer than
/// [`MIN_SECTORS`] sectors. What it is known to find from the rig's q is
/// [`REACH_PER_M`]; a scene further off is found or refused, and on the
/// near fixtures never answered with another q.
///
/// The rig is held whole, so the floor holds whatever else the seam
/// shows: a turn of lens B that no q explains leaves its bins out of
/// line along the seam at the right q, and the press is refused. So
/// Estimate distance needs the seam otherwise lined up within about that
/// floor: on the 1.5 m fixture from q 0.2, lens B rolled 0.05° was
/// answered (1.495 px left) and 0.06° refused (1.789 px), and yawed or
/// pitched 0.5° answered and 1° refused, each refused press settling on
/// the right q. The refusal's words name the turn beside the reach.
pub fn sector_q(
    input: &DistanceInput,
    stopped: &dyn Fn() -> bool,
) -> Result<Distance, DistanceError> {
    sector_q_with(input, stopped, DistanceTest::default())
}

/// [`sector_q`] under the tests' switches.
#[doc(hidden)]
pub fn sector_q_with(
    input: &DistanceInput,
    stopped: &dyn Fn() -> bool,
    test: DistanceTest,
) -> Result<Distance, DistanceError> {
    if input.frames.is_empty() {
        return Err(DistanceError::NoFrames);
    }
    let spec = tier_for(&input.rig).spec();
    let opts = FitOptions {
        spec,
        ..FitOptions::new(Kind::Wall)
    };
    let answer = |pass: &Pass, unwrapped_at: Vec<f64>| {
        let q_per_m = judge::median_q(&pass.sectors);
        Distance {
            q_per_m,
            sectors: pass.sectors,
            measured: pass.measured,
            frames: input.frames.len(),
            spec,
            at_bound: q_per_m >= Q_BOUNDS[1],
            residual_px: pass.residual_px,
            unwrapped_at,
        }
    };
    let past = |unwrapped_at: Vec<f64>| DistanceError::PastReach {
        from: input.rig.q,
        unwrapped_at,
    };
    let too_few = |pass: &Pass| DistanceError::TooFewSectors {
        measured: pass.measured,
        need: MIN_SECTORS,
        from: input.rig.q,
    };
    if test.one_pass_from_far {
        let pass = unwrap_and_fit(input, &input.rig, Scene::Sectors, &spec, &opts, stopped)?;
        if pass.measured < MIN_SECTORS {
            return Err(too_few(&pass));
        }
        return Ok(answer(&pass, vec![input.rig.q]));
    }
    let mut at = input.rig.q;
    let mut unwrapped_at = Vec::with_capacity(MAX_ROUNDS + 1);
    for _ in 0..=MAX_ROUNDS {
        unwrapped_at.push(at);
        let rig = Rig { q: at, ..input.rig };
        let pass = unwrap_and_fit(input, &rig, Scene::SectorsAbout(at), &spec, &opts, stopped)?;
        if pass.measured < MIN_SECTORS {
            return Err(too_few(&pass));
        }
        let q = judge::median_q(&pass.sectors);
        if test.one_pass {
            return Ok(answer(&pass, unwrapped_at));
        }
        let settled = (q - at).abs() < SETTLE;
        if settled && (test.no_floor || pass.residual_px <= judge::FLOOR_PX) {
            return Ok(answer(&pass, unwrapped_at));
        }
        if settled {
            // Unwrapped again at its own answer it would read the same.
            break;
        }
        at = q;
    }
    Err(past(unwrapped_at))
}

/// One unwrap's fit.
struct Pass {
    /// Each sector's q in m⁻¹, held to [`Q_BOUNDS`], NaN where none.
    sectors: [f64; SECTORS],
    /// How many sectors measured one.
    measured: usize,
    /// The median residual its bins leave with each sector's q free
    /// above the bound, in px at 3840² (`Stats::median_px`).
    residual_px: f64,
}

/// The fit of `input`'s frames unwrapped under `rig`, in `scene`, asking
/// `stopped` before each frame.
fn unwrap_and_fit(
    input: &DistanceInput,
    rig: &Rig,
    scene: Scene,
    spec: &StripSpec,
    opts: &FitOptions,
    stopped: &dyn Fn() -> bool,
) -> Result<Pass, DistanceError> {
    let mut frames = Vec::with_capacity(input.frames.len());
    for frame in &input.frames {
        if stopped() {
            return Err(DistanceError::Stopped);
        }
        let strips = {
            let pair = LensPair::new([frame.lenses[0].as_ref(), frame.lenses[1].as_ref()])?;
            strips_of(&pair, rig, spec)?
        };
        frames.push(measured(&strips, spec, &opts.method));
    }
    // One set, and every bin kept.
    let sets = vec![0; frames.len()];
    let keep = vec![true; frames.first().map_or(0, Vec::len)];
    let data = Data::new(&frames, &sets, 1, &keep, opts);
    let model = Model {
        under: rig,
        truth: rig,
        spec,
        scene,
        // Slot pixels a canvas pixel reach the field only through
        // `moved`, which scales the centre's CX and CY by them; at a
        // point of zeros with nothing free nothing moves, so no value of
        // it can reach the field.
        slot_per_canvas: 1.0,
    };
    let meter = Meter::default();
    let at: Point = [0.0; 7];
    // Nothing free: the field and the depth's slope are two predicts,
    // and the solve takes no step and predicts nothing more.
    let solved = Fit::new(model, &data, opts, &[], &at, &meter).solve_linear(&at, &meter);
    let sectors = solved
        .q
        .map(|q| if q > Q_BOUNDS[1] { Q_BOUNDS[1] } else { q });
    Ok(Pass {
        sectors,
        measured: sectors.iter().filter(|q| q.is_finite()).count(),
        residual_px: solved.stats.median_px,
    })
}
