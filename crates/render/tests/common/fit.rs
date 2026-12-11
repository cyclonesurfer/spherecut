//! Shared by the fit's tests (M3 plan 8.5): the planted geometries and
//! truths, their candidates and their files, for `tests/fit_recovery.rs`
//! and `tests/fit_matrix.rs`.
//!
//! A truth is synth's: a seeded [`Planted`] composed with `x5_like_v6`
//! by `compose`, rendered by `synth::lens` and written by `write_insv`
//! with camera-like noise at CRF 23, an IDR every 2 frames. What the fit
//! is given is sphere's, through `common/rig.rs`'s boundary: the stored
//! calibration and a base geometry. The two share no code (4.1 rule 2).
//! `fit::candidates` is asked for a truth's neighbours and for random
//! candidates, never for a truth.
//!
//! The review's F026 is here too: a camera that is its own mirror image
//! ([`self_mirror`]), its clip with no file and each picture flipped
//! ([`Clip::uncoded`]), and the tests' handedness check
//! ([`handedness`]).

use std::path::Path;
use std::sync::{Arc, Mutex};

use glam::{DQuat, DVec3};
use spherecut_core::video::{ColorInfo, PixelLayout, PlaneData, VideoPlanes};
use spherecut_core::{FrameRate, StopToken};
use spherecut_media::backend::{FfmpegBackend, MediaBackend, NextFrame, VideoRequest};
use spherecut_media::mp4;
use spherecut_render::ViewParams;
use spherecut_render::compare::equirect_coslat;
use spherecut_render::reference::{LensPair, RigOptions, render_rig_of};
use spherecut_render::seam::fit::gross::{Lumas, Plan};
use spherecut_render::seam::fit::{
    self, Candidates, FitError, FitInput, FitOptions, Footage, Horizon, Kind, Level, Measured,
    Turn, Upright, UprightRow, UprightTurn,
};
use spherecut_render::seam::{Signature, StripSpec, bin_shifts, signature, strips_of};
use spherecut_sphere::rig::{Binding, Calibration, Geometry, QuarterTurn, Rig, RigError};
use spherecut_synth::insv::{InsvSpec, Quality, Records, write_insv};
use spherecut_synth::lens::{
    CalibTruth, Coding, PairOrder, Planted, Prism, PrismAt, PrismOrder,
    QuarterTurn as TruthQuarter, RenderCache, RigTruth, Tangential, TruthBinding, TruthCanvas,
    TruthEuler, TruthTurn, TruthTz, TruthV6, compose, lens_planes, x5_like_planted, x5_like_v6,
};
use spherecut_synth::rung::{FRONT_TRACK, SIDES, far};
use spherecut_synth::{Pattern, RgbImage, render_view_ideal};

use super::attribution::TERM_DEG;
use super::rig::{calibration, geometry, lens_frame};

/// The two of the 21 V6 readings under which `x5_like_v6`'s frame
/// doesn't cut the image circle on every side (synth's `V6_UNCUT`): the
/// pair read as (d6, d5), without and with its extension, and the prism
/// at d9 by axis. A truth read through either shows a sliver of black at
/// the bottom of the track that shows block 0 (track 0 bound directly,
/// track 1 reversed), so no seeded truth takes them.
pub const UNCUT: [TruthV6; 2] = [uncut(false), uncut(true)];

const fn uncut(extension: bool) -> TruthV6 {
    TruthV6 {
        tangential: Some(Tangential {
            pair: PairOrder::D6D5,
            extension,
        }),
        prism: Some(Prism {
            at: PrismAt::D9,
            order: PrismOrder::ByAxis,
        }),
    }
}

/// The 19 readings a seeded truth may take.
pub fn readings() -> Vec<TruthV6> {
    TruthV6::all().filter(|v6| !UNCUT.contains(v6)).collect()
}

/// xorshift64*, for the seeded draws.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    /// One of 0 to `n` − 1.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() >> 33) as usize % n
    }
}

/// Whether a planted Euler convention puts block 0's lens within 5° of
/// −Z before the upright turn, as stage G's filter asks of a candidate:
/// by synth's own `compose`, bound directly at front track 0.
fn faces_front(cal: &CalibTruth, euler: TruthEuler, turn: TruthTurn) -> bool {
    let direct = Planted {
        binding: TruthBinding::Direct,
        euler,
        turn,
        upright: TruthQuarter::Zero,
        ..x5_like_planted()
    };
    let rig = compose(cal, &direct, 0, SIDES);
    let axis = rig.lenses[0].to_rig * DVec3::Z;
    axis.angle_between(DVec3::NEG_Z).to_degrees() <= 5.0
}

/// A seeded planted geometry of `x5_like_v6`: a binding, a turn axis,
/// an Euler convention that faces the front lens forward, and one of the
/// 19 V6 readings that cut the circle, under canvas map C, the
/// translation as stored and no upright turn.
pub fn planted(seed: u64) -> Planted {
    let cal = x5_like_v6();
    let mut rng = Rng::new(seed);
    let binding = [TruthBinding::Direct, TruthBinding::Reversed][rng.below(2)];
    let turn = [TruthTurn::Y, TruthTurn::X][rng.below(2)];
    let eulers: Vec<TruthEuler> = TruthEuler::all()
        .filter(|euler| faces_front(&cal, *euler, turn))
        .collect();
    let readings = readings();
    Planted {
        binding,
        canvas: TruthCanvas::C,
        euler: eulers[rng.below(eulers.len())],
        turn,
        upright: TruthQuarter::Zero,
        tz: TruthTz::AsStored,
        v6: readings[rng.below(readings.len())],
    }
}

/// A camera whose truth is planted, and the scene it sees.
#[derive(Debug, Clone)]
pub struct Truth {
    /// The calibration the camera stores, which the truth was composed
    /// from.
    pub cal: CalibTruth,
    pub planted: Planted,
    /// What its tracks show.
    pub rig: RigTruth,
    pub pattern: Pattern,
}

impl Truth {
    /// `x5_like_v6` under `planted`, seeing `SeamLines` infinitely far.
    pub fn of(planted: Planted) -> Truth {
        Truth::with(x5_like_v6(), planted)
    }

    /// The camera that stores `cal`, under `planted`, seeing `SeamLines`
    /// infinitely far.
    pub fn with(cal: CalibTruth, planted: Planted) -> Truth {
        Truth {
            rig: compose(&cal, &planted, FRONT_TRACK, SIDES),
            cal,
            planted,
            pattern: Pattern::SeamLines,
        }
    }

    /// Take 14's scene: infinitely far, over a ground 1.5 m below.
    pub fn open(mut self) -> Truth {
        self.rig.scene_radius_m = None;
        self.rig.ground_m = Some(TRIPOD_M);
        self
    }

    /// Clip 8's scene: everything 1.5 m off.
    pub fn near(mut self) -> Truth {
        self.rig.scene_radius_m = Some(WALL_M);
        self.rig.ground_m = None;
        self
    }

    /// The second heading (take 14's): the scene turned about +Y, by a
    /// turn of the rig that ended before frame 0, so that every frame is
    /// at rest and the ground stays below. The turn is a half one:
    /// `SeamLines` has its checker within 15° of the scene's own z = 0
    /// circle, which a quarter turn about +Y takes off the rig's seam
    /// but for two crossings (14 informed bins of 72, measured), and a
    /// half turn keeps on it, with each lens seeing what the other saw.
    pub fn turned(mut self) -> Truth {
        self.rig.motion.turns = vec![spherecut_synth::lens::Turn {
            start_s: -2.0,
            end_s: -1.0,
            axis: DVec3::Y,
            deg_per_s: 180.0,
        }];
        self
    }

    /// The planted geometry as sphere holds it.
    pub fn geometry(&self) -> Geometry {
        geometry(&self.planted, self.cal.generation())
    }

    /// The stored calibration as sphere holds it.
    pub fn calibration(&self) -> Calibration {
        calibration(&self.cal)
    }
}

/// The tripod's height on the open scene, in metres.
pub const TRIPOD_M: f64 = 1.5;

/// The near scene's distance, in metres.
pub const WALL_M: f64 = 1.5;

/// The frames a clip is fitted on, and one more for the last one's
/// turn.
pub const FRAMES: u32 = 10;

/// The base a fit starts from: the placeholder's conventions as
/// `x5_like_planted` holds them, read as V6.
pub fn base() -> Geometry {
    geometry(&x5_like_planted(), x5_like_v6().generation())
}

/// A frame, decoded from a file or made of synth's planes with none,
/// shared between the fits that read it.
#[derive(Debug, Clone)]
pub struct Shared(pub Arc<dyn VideoPlanes>);

impl VideoPlanes for Shared {
    fn layout(&self) -> &PixelLayout {
        self.0.layout()
    }

    fn size(&self) -> (u32, u32) {
        self.0.size()
    }

    fn plane(&self, index: usize) -> Option<PlaneData<'_>> {
        self.0.plane(index)
    }

    fn color(&self) -> &ColorInfo {
        self.0.color()
    }
}

/// A frame's bins under one rig, as [`Footage::rest`] gives them.
type Rested = (Option<Turn>, Vec<Measured>);

/// A truth's clip: each track's frames, decoded from its coded file
/// ([`Clip::write`]) or as synth renders them ([`Clip::uncoded`]).
pub struct Clip {
    pub tracks: [Vec<Shared>; 2],
    /// Seconds to render and code the file, and to decode it.
    pub write_s: f64,
    pub decode_s: f64,
    /// The nadir in the frame of the lens of track 0, from the truth.
    down: DVec3,
    /// What the fits of this clip have unwrapped, by frame and rig: a
    /// second fit of the same candidates reads it instead of unwrapping
    /// again. Every fit here reads Tier 1's strips by the plan's method.
    rested: Mutex<Vec<(usize, Rig, Rested)>>,
    measured: Mutex<Vec<(usize, Rig, Vec<Measured>)>>,
}

/// Every frame of one video track of `path`, decoded in software.
fn decode(path: &Path, stream: usize) -> Vec<Shared> {
    let never = StopToken::never();
    let req = VideoRequest {
        stream: Some(stream),
        ..VideoRequest::default()
    };
    let mut dec = FfmpegBackend::default().open_video(path, &req).unwrap();
    let mut out = Vec::new();
    loop {
        match dec.next_frame(&never).unwrap() {
            NextFrame::Frame(frame) => out.push(Shared(frame)),
            NextFrame::End => return out,
            NextFrame::Stopped => panic!("stopped"),
        }
    }
}

impl Clip {
    /// `truth`'s clip as take `take` in `dir`: [`FRAMES`] + 1 frames of
    /// the rig at rest at 29.97, rendered at ss 2 with noise seeded by
    /// `noise`, coded at CRF 23 with an IDR every 2 frames, and both
    /// tracks decoded in software through media. The tracks' `stss` is
    /// checked: the 10 frames fitted span 5 GOPs, a keyframe and a P
    /// frame in each.
    pub fn write(truth: &Truth, dir: &Path, take: u32, noise: u64) -> Clip {
        let began = std::time::Instant::now();
        let (frames, rate) = (FRAMES + 1, FrameRate::FPS_29_97);
        let spec = InsvSpec {
            name: format!("VID_20250101_120000_00_{take:03}.insv"),
            rig: truth.rig.clone(),
            pattern: truth.pattern,
            frames,
            rate,
            quality: Quality::CameraLike { crf: 23 },
            calib: truth.planted,
            records: Records::x5_like(&[truth.cal], &truth.planted, frames, rate),
            fault: None,
            lrv: None,
            keyint: Some(2),
            ss: 2,
            noise: Some(noise),
            audio: spherecut_synth::insv::InsvAudio::Stereo,
        };
        let files = write_insv(&spec, dir).unwrap();
        let write_s = began.elapsed().as_secs_f64();
        for track in 0..2 {
            let timing = mp4::track_timing(&files.master, track).unwrap();
            let sync = timing.stss.expect("an stss");
            let fitted: Vec<u32> = sync.iter().copied().filter(|s| *s <= FRAMES).collect();
            assert_eq!(fitted, [1, 3, 5, 7, 9], "track {track}'s keyframes");
        }
        let began = std::time::Instant::now();
        let tracks = [0, 1].map(|track| decode(&files.master, track));
        for track in &tracks {
            assert_eq!(track.len(), frames as usize);
        }
        Clip {
            tracks,
            write_s,
            decode_s: began.elapsed().as_secs_f64(),
            down: truth.rig.lenses[0].to_rig.inverse() * DVec3::NEG_Y,
            rested: Mutex::new(Vec::new()),
            measured: Mutex::new(Vec::new()),
        }
    }

    /// `truth`'s clip with no file: each track's picture as synth
    /// renders it at frame 0 (ss 2, no noise, no corner code), coded to
    /// the X5's planes and made a frame by `lens_frame`, [`FRAMES`] + 1
    /// times over. The truth's rig is at rest from frame 0 on and its
    /// scene still, so one picture a lens is the clip. Track t's picture
    /// is flipped along its x, left for right, where `flipped[t]`,
    /// before it is coded, so that its chroma is sited as any picture's
    /// is.
    pub fn uncoded(truth: &Truth, flipped: [bool; 2]) -> Clip {
        let began = std::time::Instant::now();
        let tracks = [0, 1].map(|track| {
            let rendered = RenderCache::shared().render(truth.pattern, &truth.rig, track, 0, 2);
            let mut picture = RgbImage::clone(&rendered);
            if flipped[track] {
                for row in picture.pixels.chunks_mut(picture.width as usize) {
                    row.reverse();
                }
            }
            let side = truth.rig.lenses[track].side;
            let planes = lens_planes(&picture, Coding::X5);
            let frame: Arc<dyn VideoPlanes> = Arc::new(lens_frame(&planes, side));
            vec![Shared(frame); FRAMES as usize + 1]
        });
        Clip {
            tracks,
            write_s: began.elapsed().as_secs_f64(),
            decode_s: 0.0,
            down: truth.rig.lenses[0].to_rig.inverse() * DVec3::NEG_Y,
            rested: Mutex::new(Vec::new()),
            measured: Mutex::new(Vec::new()),
        }
    }

    fn pair(&self, k: usize) -> Result<LensPair, FitError> {
        Ok(LensPair::new([&self.tracks[0][k], &self.tracks[1][k]])?)
    }

    /// How many strips' bins the clip holds for the fits after the
    /// first.
    pub fn held(&self) -> usize {
        self.rested.lock().unwrap().len() + self.measured.lock().unwrap().len()
    }

    /// How far `rig` holds the camera's nadir from its own −Y, in
    /// degrees: under 5° for a rig that puts the picture upright.
    pub fn nadir_off_deg(&self, rig: &Rig) -> f64 {
        let lens = rig.lenses.iter().find(|lens| lens.track == 0).unwrap();
        let down = lens.lens_from_rig.inverse() * self.down;
        down.angle_between(DVec3::NEG_Y).to_degrees()
    }

    /// The horizon a level camera's stitch under `rig` would show, from
    /// the truth: how far the nadir lies from the rig's Y axis, whether
    /// it is below, and the rotation that puts it at −Y.
    fn level_of(&self, rig: &Rig) -> Horizon {
        let lens = rig.lenses.iter().find(|lens| lens.track == 0).unwrap();
        let down = (lens.lens_from_rig.inverse() * self.down).normalize();
        let below = down.y < 0.0;
        let pole = if below { DVec3::NEG_Y } else { DVec3::Y };
        Horizon {
            tilt_deg: down.angle_between(pole).to_degrees(),
            upper_over_lower: if below { 2.0 } else { 0.5 },
            level: DQuat::from_rotation_arc(down, DVec3::NEG_Y),
        }
    }
}

/// The clip's first [`FRAMES`] frames as a fit's footage, read as
/// `fit::fit` reads decoded frames: the strips through `strips_of`, the
/// turn from block 0's strip of the next frame of its track (the last
/// frame's next being the clip's 11th), and stage G's scores on the
/// small pictures. The up-and-down rule and the horizon are another
/// unit's, and `SeamLines` over a patterned ground shows no horizon, so
/// both are answered from the truth: the quarter turn under which the
/// scene's −Y is the rig's, and the level that puts it there.
impl Footage for Clip {
    fn frames(&self) -> usize {
        FRAMES as usize
    }

    fn index(&self, k: usize) -> u32 {
        k as u32
    }

    fn rest(&self, k: usize, rig: &Rig, opts: &FitOptions) -> Result<Rested, FitError> {
        let held = |held: &(usize, Rig, Rested)| held.0 == k && held.1 == *rig;
        if let Some(found) = self.rested.lock().unwrap().iter().find(|h| held(h)) {
            return Ok(found.2.clone());
        }
        let strips = strips_of(&self.pair(k)?, rig, &opts.spec)?;
        let bins = fit::measured(&strips, &opts.spec, &opts.method);
        let mut lenses: [&dyn VideoPlanes; 2] = [&self.tracks[0][k], &self.tracks[1][k]];
        let track = rig.lenses[0].track;
        lenses[track] = &self.tracks[track][k + 1];
        let after = strips_of(&LensPair::new(lenses)?, rig, &opts.spec)?;
        let turn = fit::turn(&strips.lenses[0], &after.lenses[0], &opts.spec);
        let found = (Some(turn), bins);
        self.rested.lock().unwrap().push((k, *rig, found.clone()));
        Ok(found)
    }

    fn scores(&self, k: usize, plan: &Plan) -> Result<Vec<f64>, FitError> {
        Ok(plan.scores(&Lumas::of(&self.pair(k)?)))
    }

    fn measure(
        &self,
        k: usize,
        rigs: &[Rig],
        opts: &FitOptions,
    ) -> Result<Vec<Vec<Measured>>, FitError> {
        let pair = self.pair(k)?;
        rigs.iter()
            .map(|rig| {
                let held = |held: &(usize, Rig, Vec<Measured>)| held.0 == k && held.1 == *rig;
                if let Some(found) = self.measured.lock().unwrap().iter().find(|h| held(h)) {
                    return Ok(found.2.clone());
                }
                let strips = strips_of(&pair, rig, &opts.spec)?;
                let bins = fit::measured(&strips, &opts.spec, &opts.method);
                self.measured.lock().unwrap().push((k, *rig, bins.clone()));
                Ok(bins)
            })
            .collect()
    }

    fn upright(
        &self,
        _k: usize,
        rig_of: &dyn Fn(QuarterTurn) -> Result<Rig, RigError>,
    ) -> Result<UprightRow, FitError> {
        let turns = QuarterTurn::all()
            .map(|turn| {
                Ok(UprightTurn {
                    turn,
                    horizon: self.level_of(&rig_of(turn)?),
                })
            })
            .collect::<Result<Vec<UprightTurn>, RigError>>()?;
        let passes = |turn: &&UprightTurn| {
            turn.horizon.tilt_deg <= 5.0 && turn.horizon.upper_over_lower > 1.0
        };
        let mut passing = turns.iter().filter(passes).map(|turn| turn.turn);
        let choice = match (passing.next(), passing.next()) {
            (Some(turn), None) => Some(turn),
            _ => None,
        };
        Ok(UprightRow {
            choice,
            turns,
            registration: None,
        })
    }

    fn horizon(&self, _k: usize, rig: &Rig) -> Result<Horizon, FitError> {
        Ok(self.level_of(rig))
    }
}

/// The planted V6 reading as sphere holds it.
pub fn calibration_reading(truth: &Truth) -> spherecut_sphere::fisheye::V6Reading {
    truth.geometry().v6
}

/// The stored calibration as sphere holds it.
pub fn calibration_of(stored: &CalibTruth) -> Calibration {
    calibration(stored)
}

/// Frame `k` of a clip as a pair.
pub fn pair(clip: &Clip, k: usize) -> LensPair {
    clip.pair(k).unwrap()
}

/// Frame `k` with lens 0 from `own` and lens 1 from `other`: a gross
/// control's pair.
pub fn pair_of(own: &Clip, other: &Clip, k: usize) -> LensPair {
    LensPair::new([&own.tracks[0][k], &other.tracks[1][k]]).unwrap()
}

/// A candidate's rig as stage G scores it: read as V6, radial only,
/// since 480² can't see a reading.
pub fn scored_rig(cal: &Calibration, geo: &Geometry) -> Rig {
    let scored = Geometry {
        generation: spherecut_sphere::rig::Generation::V6,
        v6: spherecut_sphere::fisheye::V6Reading::RADIAL_ONLY,
        ..geo.clone()
    };
    rig_of(cal, &scored)
}

/// A geometry's rig on `cal`, stitched infinitely far, as a fit builds
/// it.
pub fn rig_of(cal: &Calibration, geo: &Geometry) -> Rig {
    Rig::build(cal, geo, &far(), FRONT_TRACK, SIDES).unwrap()
}

/// The rotation that takes lens 0's frame to lens 1's, by block.
pub fn relative(rig: &Rig) -> DQuat {
    (rig.lenses[1].lens_from_rig * rig.lenses[0].lens_from_rig.inverse()).normalize()
}

/// How `other`'s relative rotation lies from `rig`'s, as a turn of
/// `rig`'s block 1 about the rig's axes in degrees: x and y the tilts, z
/// the roll about the lens axis.
pub fn offset_deg(rig: &Rig, other: &Rig) -> DVec3 {
    let q = relative(other) * relative(rig).inverse();
    let q = if q.w < 0.0 { -q } else { q };
    let turn = q.to_scaled_axis() * (180.0 / std::f64::consts::PI);
    -(rig.lenses[1].lens_from_rig.inverse() * turn)
}

/// A truth's hard neighbours among the space's candidates (8.5).
#[derive(Debug, Clone)]
pub struct Neighbours {
    /// The planted geometry under the other binding.
    pub swapped: Geometry,
    /// Candidates of its binding that predict its rotation: its twins.
    pub twins: Vec<Geometry>,
    /// The candidate of its binding nearest in tilt that differs in
    /// tilt alone, and by how much, in degrees.
    pub tilted: (Geometry, f64),
    /// The candidate of its binding with the least difference in roll
    /// about the lens axis, and the difference, in degrees.
    pub rolled: (Geometry, f64),
}

/// The candidates a recovery is given: the planted geometry first, then
/// its neighbours (the binding swapped, two twins, the tilt-only
/// neighbour and the relative-roll neighbour), then 24 drawn from the
/// space by a shuffle seeded with `seed`. The canvas map and the V6
/// reading are no candidates of stage G's, which can't see them: stage J
/// asks its 21 readings of the best class itself, and Q4 reads the
/// scale.
pub fn candidates(truth: &Truth, seed: u64) -> (Vec<Geometry>, Neighbours) {
    let cal = truth.calibration();
    // The planted conventions under the base's readings, as the space
    // holds them.
    let (planted, base) = (truth.geometry(), base());
    let planted = Geometry {
        generation: base.generation,
        v6: base.v6,
        ..planted
    };
    let all = fit::candidates(&cal, &planted);
    assert!(
        all.contains(&planted),
        "the planted geometry isn't in the space"
    );
    let at = rig_of(&cal, &planted);
    let (mut twins, mut tilted, mut rolled) = (Vec::new(), None, None);
    for geo in all.iter().filter(|geo| geo.binding == planted.binding) {
        if *geo == planted {
            continue;
        }
        let off = offset_deg(&at, &rig_of(&cal, geo));
        let tilt = off.truncate().length();
        if off.length() < 1e-6 {
            twins.push(geo.clone());
        } else if off.z.abs() < 0.01 && tilt > 0.05 {
            if tilted.as_ref().is_none_or(|(_, least)| tilt < *least) {
                tilted = Some((geo.clone(), tilt));
            }
        } else if off.z.abs() > 0.05
            && rolled
                .as_ref()
                .is_none_or(|(_, least)| off.z.abs() < *least)
        {
            rolled = Some((geo.clone(), off.z.abs()));
        }
    }
    let neighbours = Neighbours {
        swapped: Geometry {
            binding: match planted.binding {
                Binding::Direct => Binding::Reversed,
                Binding::Reversed => Binding::Direct,
            },
            ..planted.clone()
        },
        twins,
        tilted: tilted.expect("a tilt-only neighbour"),
        rolled: rolled.expect("a relative-roll neighbour"),
    };
    let mut given = vec![planted.clone(), neighbours.swapped.clone()];
    given.extend(neighbours.twins.iter().take(2).cloned());
    given.extend([neighbours.tilted.0.clone(), neighbours.rolled.0.clone()]);
    let mut rng = Rng::new(seed);
    let mut order: Vec<usize> = (0..all.len()).collect();
    for i in (1..order.len()).rev() {
        order.swap(i, rng.below(i + 1));
    }
    let hard = given.len();
    for geo in order.into_iter().map(|i| &all[i]) {
        if given.len() == hard + 24 {
            break;
        }
        if !given.contains(geo) {
            given.push(geo.clone());
        }
    }
    (given, neighbours)
}

/// What a fit of a clip reads beside its footage: `stored` as the
/// camera's calibration, [`base`], and the tune stitched infinitely
/// far. The frames are the clip's, as [`Footage`].
pub fn input(stored: &CalibTruth, candidates: Candidates) -> FitInput {
    FitInput {
        calibration: calibration(stored),
        base: base(),
        tune: far(),
        front_track: FRONT_TRACK,
        sides: SIDES,
        candidates,
        frames: Vec::new(),
    }
}

/// The options of a fit of a synthetic clip of `kind`: Tier 1's strips,
/// the level from the horizon and the quarter turn from the up-and-down
/// rule, both of which a [`Clip`] answers from its truth, two frames for
/// stage G, and the tripod's height on the open scene.
pub fn options(kind: Kind) -> FitOptions {
    FitOptions {
        spec: StripSpec::TIER1,
        level: Level::Horizon,
        upright: Upright::Rule,
        gross_frames: 2,
        tripod_height_m: (kind == Kind::Open).then_some(TRIPOD_M),
        ..FitOptions::new(kind)
    }
}

/// The review's F026: a camera that is its own mirror image, seeing
/// `SeamLines` infinitely far. It is `x5_like_v6` with both blocks'
/// stored angles (0, 0, 90), each centre on its square's centre and tx
/// and ty 0, planted under the placeholder's conventions and read radial
/// only, so that each lens's model is even in its x and the placeholder
/// puts lens 0's +x along the rig's +X and lens 1's along −X
/// ([`mirror_axis`]). Flipping both lenses' pictures along x is then one
/// reflection of the scene in X, which leaves the rig, the ground below
/// it and the seam where they were: the seam reads such a pair as it
/// reads any scene, and only the picture is the wrong way round.
pub fn self_mirror() -> Truth {
    let mut cal = x5_like_v6();
    let square = f64::from(cal.canvas[1]);
    for (b, block) in cal.blocks.iter_mut().enumerate() {
        block.ypr_deg = [0.0, 0.0, 90.0];
        (block.cx, block.cy) = ((b as f64 + 0.5) * square, 0.5 * square);
        (block.t_m[0], block.t_m[1]) = (0.0, 0.0);
    }
    Truth::with(cal, x5_like_planted())
}

/// The direction a flip of both of `truth`'s pictures along x reflects
/// the scene in: lens 0's +x in the rig's frame. An error where lens 1's
/// x doesn't lie against it, or either lens's y or axis has a part along
/// it, since the two flips are then no one reflection.
pub fn mirror_axis(truth: &Truth) -> Result<DVec3, String> {
    let [one, other] = [0, 1].map(|lens| truth.rig.lenses[lens].to_rig);
    let across = one * DVec3::X;
    let stray = [
        (other * DVec3::X + across).length(),
        (one * DVec3::Y).dot(across).abs(),
        (one * DVec3::Z).dot(across).abs(),
        (other * DVec3::Y).dot(across).abs(),
        (other * DVec3::Z).dot(across).abs(),
    ];
    let worst = stray.into_iter().fold(0.0, f64::max);
    if worst <= 1e-9 {
        Ok(across)
    } else {
        Err(format!(
            "the lenses' x axes aren't one line of the rig: off by {worst:e}"
        ))
    }
}

/// The signature of a pair's seam under `rig`, on Tier 1's strips.
pub fn seam_signature(pair: &LensPair, rig: &Rig) -> Result<Signature, String> {
    let spec = StripSpec::TIER1;
    let strips = strips_of(pair, rig, &spec).map_err(|e| e.to_string())?;
    Ok(signature(&bin_shifts(&strips, &spec)))
}

/// [`seam_signature`] where every term is within 4.2's bound on a seam
/// with nothing planted (`attribution::TERM_DEG`); the term that isn't,
/// otherwise.
pub fn nothing_planted(pair: &LensPair, rig: &Rig) -> Result<Signature, String> {
    let found = seam_signature(pair, rig)?;
    let terms = [
        found.a0, found.a1, found.b1, found.a2, found.b2, found.c0, found.c1, found.d1,
    ];
    // NaN, a term the bins leave undetermined, is within no bound.
    let past = |term: &f64| term.is_nan() || term.abs() > TERM_DEG;
    match terms.iter().position(past) {
        None => Ok(found),
        Some(at) => Err(format!(
            "term {at} is {:.4}°, past {TERM_DEG}° ({} informed bins)",
            terms[at], found.informed_bins
        )),
    }
}

/// How a stitched picture reads against a pattern and against the
/// pattern's mirror image: its rms difference from each over the sphere,
/// in display values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Handed {
    pub as_drawn: f64,
    pub mirrored: f64,
}

impl Handed {
    /// Whether the picture is the right way round: nearer the pattern
    /// than the pattern's mirror image.
    pub fn right_way_round(&self) -> Result<(), String> {
        if self.as_drawn < self.mirrored {
            Ok(())
        } else {
            Err(format!(
                "the picture is {:.4} rms from the pattern and {:.4} from its mirror image",
                self.as_drawn, self.mirrored
            ))
        }
    }
}

/// The tests' handedness check (8.8, F026): `pair` stitched under `rig`
/// to a 512 × 256 equirect by `render_rig_of`, read against synth's own
/// `pattern` at frame 0 and against the pattern reflected in `across`,
/// each pixel of either the mean of 2 × 2 samples of `synth::color`,
/// pixels weighed by the solid angle each covers. A rig that holds the
/// scene's axes is assumed, as a truth at rest composed at the origin
/// has.
///
/// `pattern` mustn't be its own mirror image. `Grid` isn't in X: its
/// axis discs are green to the right and yellow to the left, and its
/// ground colour runs with x. `SeamLines` isn't quite, and less
/// plainly: reflected in X each of its lines falls on another of the
/// same colour, and what tells the two apart is its luminance ramp
/// alone, 0.2 at +X to 0.65 at −X.
pub fn handedness(pair: &LensPair, rig: &Rig, pattern: Pattern, across: DVec3) -> Handed {
    const SIZE: (u32, u32) = (512, 256);
    let view = ViewParams::equirect(DQuat::IDENTITY);
    let options = RigOptions::default();
    let got = render_rig_of(pair, rig, [[1.0; 3]; 2], &view, SIZE, &options).unwrap();
    let across = across.normalize();
    let weights = equirect_coslat(SIZE.0 as usize, SIZE.1 as usize);
    let total: f64 = weights.iter().sum();
    let off = |mirrored: bool| {
        let seen = |x: f64, y: f64| {
            let d = view.dir(SIZE, x, y);
            Some(if mirrored {
                d - 2.0 * d.dot(across) * across
            } else {
                d
            })
        };
        let want = render_view_ideal(pattern, seen, SIZE, 2);
        let squares = want
            .pixels
            .iter()
            .zip(got.data.as_chunks::<3>().0)
            .zip(&weights);
        let sum: f64 = squares
            .map(|((want, got), w)| {
                let square: f64 = want.iter().zip(got).map(|(a, b)| (a - b).powi(2)).sum();
                w * square / 3.0
            })
            .sum();
        (sum / total).sqrt()
    };
    Handed {
        as_drawn: off(false),
        mirrored: off(true),
    }
}
