//! synth's lens truth against sphere's lens maths (M3 plan 4.1 rule 2,
//! 4.2's rung 0 and 6.3's Against synth): the two share no code, and
//! these tests convert between their types only at the boundary, field
//! by field, which `spherecut-boundary` holds (`calibration`, `geometry`,
//! `euler_conv`, `v6_reading`, `lens_model`), with Pat's numbers as the
//! calibration strings hold them (`pats`, parsed from `testkit::pats`:
//! block 1's cx on the whole canvas). The project review's F137 moved
//! them there from this file, so that render's stitching tests and rung 3
//! share the one copy this file holds `Rig::build` to.
//!
//! Budget (M3 plan 4.1 rule 5, 19.6): these two share the 30 s that
//! sphere's properties and rung 0 take at `PROPTEST_CASES=100000` with
//! sphere's `rig.rs` and `unified.rs`, and each prints its time.
//! `PROPTEST_CASES` sets how many random cameras the Against-synth test
//! draws beside its sweep of the small enums (256 by default); rung 0's
//! 10k points a model don't change with it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;
use std::f64::consts::PI;
use std::time::Instant;

use glam::{DQuat, DVec2, DVec3};
use spherecut_boundary::{calibration, euler_conv, geometry, lens_model, pats, v6_reading};
use spherecut_sphere::fisheye::{self, Canonical, KbLens, LensModel, Unified, V6Reading};
use spherecut_sphere::rig::{EulerConv, Geometry, Rig, TranslationConv, Tune};
use spherecut_synth::lens::{
    self as truth, CalibTruth, KbBase, Planted, RigTruth, TruthBinding, TruthCanvas, TruthEuler,
    TruthModel, TruthTurn, TruthTz, TruthV6,
};
use spherecut_testkit::control::{Comparison, at_least, at_most, must_fail};

/// A test's clock, which prints its time as the test ends.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        eprintln!(
            "{}: {:.3} s, of the 30 s that sphere's properties and rung 0 share at 100,000 cases",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

fn cases() -> u32 {
    std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(256)
}

/// A seeded xorshift generator, so that every run draws the same cameras
/// and points.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }

    fn index(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.index(items.len())]
    }
}

/// A degree, in radians.
const DEG: f64 = PI / 180.0;

/// How far apart the two rotations may be, in radians (6.3).
const SAME_TURN: f64 = 1e-12;
/// How far apart the two models may put a direction, in pixels (6.3).
const SAME_PIXEL: f64 = 1e-9;
/// How far apart the two centres may be, in metres (6.3).
const SAME_CENTRE: f64 = 1e-12;

/// Rung 0's tolerances (4.2): sphere's forward of synth's inverse lands
/// this close to the pixel, and sphere's inverse this close to synth's.
const RUNG0_PX: f64 = 1e-6;
const RUNG0_RAD: f64 = 1e-7;
/// Rung 0's points a truth model.
const RUNG0_POINTS: usize = 10_000;

// The measures, the test's own.

/// The angle of the rotation `q`, in radians: 0 for the identity.
fn turn_angle(q: DQuat) -> f64 {
    2.0 * q.xyz().length().atan2(q.w.abs())
}

/// The angle between two directions, in radians.
fn apart(a: DVec3, b: DVec3) -> f64 {
    a.cross(b).length().atan2(a.dot(b))
}

/// A lens-frame direction θ off the axis at azimuth φ, in degrees.
fn at(theta_deg: f64, phi_deg: f64) -> DVec3 {
    let (st, ct) = (theta_deg * DEG).sin_cos();
    let (sp, cp) = (phi_deg * DEG).sin_cos();
    DVec3::new(st * cp, st * sp, ct)
}

/// The directions the models are compared on: the axis, and every 15°
/// out to 105°, past the rig's θ_max of 100°, at 8 azimuths.
fn directions() -> Vec<DVec3> {
    let mut dirs = vec![DVec3::Z];
    for theta in [15.0, 30.0, 45.0, 60.0, 75.0, 90.0, 100.0, 105.0] {
        for k in 0..8 {
            dirs.push(at(theta, 22.5 + 45.0 * f64::from(k)));
        }
    }
    dirs
}

/// How far `Rig::build` lands from `compose`: the largest gap between
/// the rotations (lens_from_rig against to_rig's inverse), in radians,
/// the centres, in metres, and the models, in pixels; and whether every
/// pair of lenses has the same side.
#[derive(Debug, Clone, Copy, Default)]
struct Gaps {
    turn: f64,
    centre: f64,
    model: f64,
    sides_agree: bool,
}

/// The gaps between `rig` and `truth` over both lenses, block b's lens
/// paired with the truth's lens `track(b)`, the models compared on
/// `dirs`. A direction only one model images is an infinite gap.
fn gaps(rig: &Rig, truth: &RigTruth, dirs: &[DVec3], track: impl Fn(usize) -> usize) -> Gaps {
    let mut g = Gaps {
        sides_agree: true,
        ..Gaps::default()
    };
    for (b, lens) in rig.lenses.iter().enumerate() {
        let t = &truth.lenses[track(b)];
        g.turn = g.turn.max(turn_angle(lens.lens_from_rig * t.to_rig));
        g.centre = g.centre.max((lens.centre_m - t.centre_m).length());
        g.sides_agree &= lens.side == t.side;
        for &d in dirs {
            let gap = match (lens.model.project(d), t.model.forward(d)) {
                (Some(a), Some(b)) => (a - b).length(),
                (None, None) => 0.0,
                _ => f64::INFINITY,
            };
            g.model = g.model.max(gap);
        }
    }
    g
}

impl Gaps {
    fn max(self, other: Gaps) -> Gaps {
        Gaps {
            turn: self.turn.max(other.turn),
            centre: self.centre.max(other.centre),
            model: self.model.max(other.model),
            sides_agree: self.sides_agree && other.sides_agree,
        }
    }
}

/// Builds both cameras and measures them: synth's `compose` of `cal`
/// under `planted`, and sphere's `Rig::build` of the same numbers under
/// `geo` at the default tune, paired by each block's track.
fn compare(
    cal: &CalibTruth,
    planted: &Planted,
    geo: &Geometry,
    front_track: u8,
    sides: [u32; 2],
    dirs: &[DVec3],
) -> Gaps {
    let truth = truth::compose(cal, planted, front_track, sides);
    let rig = Rig::build(&calibration(cal), geo, &Tune::default(), front_track, sides)
        .unwrap_or_else(|e| panic!("{planted:?} at front track {front_track}: {e}"));
    gaps(&rig, &truth, dirs, |b| rig.lenses[b].track)
}

/// Every value of the small enums (6.3), with the X5's placeholder Euler
/// convention for the caller to replace: the binding, canvas maps A, B
/// and C, the turn axis, the translation's reading, the upright turn,
/// the generation with V6's 21 readings (V3 reads none), and the front
/// track. 2 · 3 · 2 · 2 · 4 · 22 · 2 = 4224 values.
fn smalls() -> Vec<(Planted, truth::Generation, u8)> {
    let readings: Vec<(truth::Generation, TruthV6)> =
        std::iter::once((truth::Generation::V3, TruthV6::RADIAL_ONLY))
            .chain(TruthV6::all().map(|v6| (truth::Generation::V6, v6)))
            .collect();
    let mut all = Vec::new();
    for binding in TruthBinding::all() {
        for canvas in TruthCanvas::all() {
            for turn in TruthTurn::all() {
                for tz in TruthTz::all() {
                    for upright in truth::QuarterTurn::all() {
                        for &(generation, v6) in &readings {
                            for front in [0, 1] {
                                let planted = Planted {
                                    binding,
                                    canvas,
                                    euler: TruthEuler::PLACEHOLDER,
                                    turn,
                                    upright,
                                    tz,
                                    v6,
                                };
                                all.push((planted, generation, front));
                            }
                        }
                    }
                }
            }
        }
    }
    all
}

/// The tracks' sides the sweep builds at: an X5 master's 768² proxy on
/// track 0 and an LRV half's 832 on track 1, so that a side read by
/// block rather than by track shows.
const SIDES: [u32; 2] = [768, 832];

/// Against synth (6.3): at the default tune, `Rig::build` agrees with
/// `synth::lens::compose` on every value of the small enums and on
/// sampled `EulerConv`s: lens_from_rig is the inverse of to_rig within
/// 1e-12, the models within 1e-9 px and the centres within 1e-12 m.
///
/// The sweep takes all 4224 small values on Pat's V3 or V6 numbers, the
/// k-th with the Euler convention 389 k mod 1152 of synth's list, so that
/// every one of the 1152 comes up three or four times; then
/// `PROPTEST_CASES` seeded draws take random stored angles, translations,
/// focals and centres, a random map among them `Fitted` at a random
/// scale, random sides and a random convention. Each block's lens is
/// paired with the truth's for its track. Controls: the wrong V6 reading,
/// lenses paired by block under `Reversed`, the translation's reading
/// crossed, and the negated t, which neither reading is.
#[test]
fn rig_build_agrees_with_synth_compose() {
    let _t = timed("rig_build_agrees_with_synth_compose");
    let eulers: Vec<TruthEuler> = TruthEuler::all().collect();
    let convs: HashSet<EulerConv> = eulers.iter().map(euler_conv).collect();
    assert_eq!(
        convs.len(),
        1152,
        "the boundary keeps the Euler space whole"
    );
    let readings: HashSet<V6Reading> = TruthV6::all().map(v6_reading).collect();
    assert_eq!(
        readings.len(),
        21,
        "the boundary keeps the V6 readings whole"
    );
    let dirs = directions();
    let cals = [pats(truth::Generation::V3), pats(truth::Generation::V6)];
    let cal_of = |generation| match generation {
        truth::Generation::V3 => &cals[0],
        truth::Generation::V6 => &cals[1],
    };

    let smalls = smalls();
    assert_eq!(smalls.len(), 4224);
    let mut swept = Gaps {
        sides_agree: true,
        ..Gaps::default()
    };
    for (k, &(planted, generation, front)) in smalls.iter().enumerate() {
        let planted = Planted {
            euler: eulers[k * 389 % 1152],
            ..planted
        };
        let g = compare(
            cal_of(generation),
            &planted,
            &geometry(&planted, generation),
            front,
            SIDES,
            &dirs,
        );
        assert!(
            g.turn <= SAME_TURN && g.centre <= SAME_CENTRE && g.model <= SAME_PIXEL,
            "{planted:?}, {generation:?}, front track {front}: {g:?}"
        );
        assert!(g.sides_agree, "{planted:?}: the sides differ");
        swept = swept.max(g);
    }

    let mut rng = Rng(0x5eed_a6a1_4572_c0de);
    let maps = [TruthCanvas::A, TruthCanvas::B, TruthCanvas::C];
    let mut drawn = Gaps {
        sides_agree: true,
        ..Gaps::default()
    };
    for case in 0..cases() {
        let generation = rng.pick(&[truth::Generation::V3, truth::Generation::V6]);
        let mut cal = pats(generation);
        for block in &mut cal.blocks {
            block.ypr_deg = [0; 3].map(|_| rng.range(-180.0, 180.0));
            block.fx *= rng.range(0.98, 1.02);
            block.fy *= rng.range(0.98, 1.02);
            block.cx += rng.range(-40.0, 40.0);
            block.cy += rng.range(-40.0, 40.0);
        }
        cal.blocks[1].t_m = [0; 3].map(|_| rng.range(-0.05, 0.05));
        let canvas = if rng.index(4) == 0 {
            TruthCanvas::Fitted {
                scale: rng.range(0.9, 1.1),
            }
        } else {
            rng.pick(&maps)
        };
        let planted = Planted {
            binding: rng.pick(&[TruthBinding::Direct, TruthBinding::Reversed]),
            canvas,
            euler: eulers[rng.index(eulers.len())],
            turn: rng.pick(&[TruthTurn::Y, TruthTurn::X]),
            upright: rng.pick(&[
                truth::QuarterTurn::Zero,
                truth::QuarterTurn::Plus90,
                truth::QuarterTurn::Minus90,
                truth::QuarterTurn::Half,
            ]),
            tz: rng.pick(&[TruthTz::AsStored, TruthTz::CameraCentre]),
            v6: TruthV6::all().nth(rng.index(21)).unwrap(),
        };
        let front = rng.pick(&[0, 1]);
        let sides = [0; 2].map(|_| 256 + rng.index(3841) as u32);
        let g = compare(
            &cal,
            &planted,
            &geometry(&planted, generation),
            front,
            sides,
            &dirs,
        );
        assert!(
            g.turn <= SAME_TURN && g.centre <= SAME_CENTRE && g.model <= SAME_PIXEL,
            "case {case}: {planted:?}, {generation:?}, front track {front}, sides {sides:?}, \
             {cal:?}: {g:?}"
        );
        assert!(g.sides_agree, "case {case}: the sides differ");
        drawn = drawn.max(g);
    }
    eprintln!(
        "against synth: the sweep's 4224 agree within {:.2e} rad, {:.2e} m and {:.2e} px; \
         {} draws within {:.2e} rad, {:.2e} m and {:.2e} px",
        swept.turn,
        swept.centre,
        swept.model,
        cases(),
        drawn.turn,
        drawn.centre,
        drawn.model
    );

    // The controls, on Pat's V6 at the placeholder.
    let planted = Planted {
        binding: TruthBinding::Direct,
        canvas: TruthCanvas::A,
        euler: TruthEuler::PLACEHOLDER,
        turn: TruthTurn::Y,
        upright: truth::QuarterTurn::Zero,
        tz: TruthTz::AsStored,
        v6: TruthV6::EVERY_TERM,
    };
    let v6 = truth::Generation::V6;
    let wrong_reading = compare(
        &cals[1],
        &planted,
        &Geometry {
            v6: V6Reading::RADIAL_ONLY,
            ..geometry(&planted, v6)
        },
        0,
        SIDES,
        &dirs,
    );
    let off = must_fail(
        "the wrong V6 reading",
        at_most(wrong_reading.model, SAME_PIXEL),
    );
    eprintln!("the wrong V6 reading: the models {off:.3} px apart");

    let reversed = Planted {
        binding: TruthBinding::Reversed,
        ..planted
    };
    let rig = Rig::build(
        &calibration(&cals[1]),
        &geometry(&reversed, v6),
        &Tune::default(),
        0,
        SIDES,
    )
    .unwrap();
    let by_block = gaps(
        &rig,
        &truth::compose(&cals[1], &reversed, 0, SIDES),
        &dirs,
        |b| b,
    );
    let off = must_fail(
        "lenses paired by block under Reversed",
        at_most(by_block.turn, SAME_TURN),
    );
    eprintln!("paired by block: the rotations {:.1}° apart", off / DEG);

    let crossed = compare(
        &cals[1],
        &planted,
        &Geometry {
            tz: TranslationConv::CameraCentre,
            ..geometry(&planted, v6)
        },
        0,
        SIDES,
        &dirs,
    );
    let off = must_fail(
        "the translation's reading crossed",
        at_most(crossed.centre, SAME_CENTRE),
    );
    eprintln!(
        "the translation's reading crossed: the centres {:.4} mm apart",
        off * 1e3
    );

    // The negated t, which F021 keeps as a control alone: synth's
    // (`RigTruth::negated_t`) is sphere's rig with both centres negated,
    // and neither reading's rig.
    let negated = truth::compose(&cals[1], &planted, 0, SIDES).negated_t();
    for tz in TranslationConv::all() {
        let geo = Geometry {
            tz,
            ..geometry(&planted, v6)
        };
        let rig = Rig::build(&calibration(&cals[1]), &geo, &Tune::default(), 0, SIDES).unwrap();
        let off = must_fail(
            &format!("the negated t taken for {tz:?}"),
            at_most(
                gaps(&rig, &negated, &dirs, |b| rig.lenses[b].track).centre,
                SAME_CENTRE,
            ),
        );
        eprintln!(
            "the negated t against {tz:?}: the centres {:.2} mm apart",
            off * 1e3
        );
    }
    let mut rig = Rig::build(
        &calibration(&cals[1]),
        &geometry(&planted, v6),
        &Tune::default(),
        0,
        SIDES,
    )
    .unwrap();
    for lens in &mut rig.lenses {
        lens.centre_m = -lens.centre_m;
    }
    let g = gaps(&rig, &negated, &dirs, |b| rig.lenses[b].track);
    assert!(
        g.turn <= SAME_TURN && g.centre <= SAME_CENTRE && g.model <= SAME_PIXEL,
        "{g:?}"
    );
}

/// What rung 0 found on one truth model: the farthest sphere's forward
/// of synth's inverse landed from its pixel, and sphere's inverse from
/// synth's; the largest θ off the axis among the points, in radians; and
/// how many pixels were drawn to find how many points.
#[derive(Debug, Clone, Copy)]
struct Rung0 {
    px: f64,
    rad: f64,
    reach: f64,
    drawn: usize,
    points: usize,
}

impl Rung0 {
    /// The pixels drawn for each point found.
    fn per_point(&self) -> f64 {
        self.drawn as f64 / self.points as f64
    }

    /// Whether the points reach within [`RUNG0_SHORT`] of `cap`.
    fn reaches(&self, cap: f64) -> Comparison<f64> {
        at_least(self.reach, cap - RUNG0_SHORT)
    }

    /// Whether the pixels drawn for each point are what `share`, the
    /// slot's share within the cap, predicts, one over it, within
    /// [`RUNG0_DRAWN`] standard deviations of the draw itself
    /// ([`Rung0::drawn_scatter`]).
    fn drew_as_predicted(&self, share: f64) -> Comparison<f64> {
        at_most(
            (self.per_point() * share - 1.0).abs(),
            RUNG0_DRAWN * self.drawn_scatter(share),
        )
    }

    /// The standard deviation of the pixels drawn for each point, as a
    /// fraction of what `share` predicts: finding n points, each pixel
    /// one with probability p, takes n/p draws with a standard deviation
    /// of √(n (1 − p))/p, so √((1 − p)/n) of them.
    fn drawn_scatter(&self, share: f64) -> f64 {
        ((1.0 - share).max(0.0) / self.points as f64).sqrt()
    }
}

/// How far short of its cap rung 0's farthest point may fall. The points
/// are random pixels, and where the radius barely grows with θ, as near
/// an orthographic base's end or a fold, the last ring of pixels inside
/// the cap spans a fraction of a degree: at most 0.20° here, on an
/// orthographic KB lens, and more on other seeds.
const RUNG0_SHORT: f64 = DEG;
/// How far the pixels drawn for each point may be from what the slot's
/// share within the cap predicts, in standard deviations of the draw
/// itself ([`Rung0::drawn_scatter`]): for 10k points, 0.41% at the
/// X5-like lenses' share of 0.83 and 0.90% on the lens at ξ = 0, which
/// finds a point in one pixel of five, so that the bound is 1.6% to 1.7%
/// on those and 3.6% on that one. It was 5% on every model until synth's
/// own `no_model_refuses_a_pixel_inside_its_circle` counted the pixels
/// inside each circle that the inverse refuses, none (the project
/// review's F139): what is left here is the draws' own scatter, of which
/// the 21 models measure up to 2.8 (2.5%, at ξ = 0) and up to 2.1 on the
/// others (0.9%). A ring of θ two degrees wide, 2.6% of an X5-like
/// lens's points, passed at 5% and fails here (the test's control).
const RUNG0_DRAWN: f64 = 4.0;

/// Rung 0 on one model (4.2): `n` seeded pixels of its slot, of side
/// `side`, at which synth's inverse, `invert`, finds a direction no
/// further than `cap` off the axis. A pixel it finds none for is drawn
/// again, so [`Rung0::drew_as_predicted`] holds it to the slot's share
/// within the cap. For each point, sphere's forward of synth's direction
/// against the pixel, and sphere's inverse of the pixel against synth's
/// direction; either with no answer is an infinite gap.
fn rung0(
    invert: &dyn Fn(DVec2) -> Option<DVec3>,
    sphere: &LensModel,
    side: u32,
    cap: f64,
    n: usize,
    seed: u64,
) -> Rung0 {
    let mut rng = Rng(seed);
    let limit = sphere.limit_theta();
    let s = f64::from(side);
    let mut found = Rung0 {
        px: 0.0,
        rad: 0.0,
        reach: 0.0,
        drawn: 0,
        points: 0,
    };
    while found.points < n {
        found.drawn += 1;
        let px = DVec2::new(rng.range(0.0, s), rng.range(0.0, s));
        let Some(d) = invert(px) else {
            continue;
        };
        let theta = off_axis(d);
        if theta > cap {
            continue;
        }
        found.points += 1;
        found.reach = found.reach.max(theta);
        let forward = sphere
            .project(d)
            .map_or(f64::INFINITY, |p| (p - px).length());
        let inverse = sphere
            .unproject_within(px, limit)
            .map_or(f64::INFINITY, |e| apart(d, e));
        found.px = found.px.max(forward);
        found.rad = found.rad.max(inverse);
    }
    found
}

/// The angle of a lens-frame direction off the axis +z, in radians.
fn off_axis(d: DVec3) -> f64 {
    DVec2::new(d.x, d.y).length().atan2(d.z)
}

/// The θ where rung 0 stops for sphere's `model`: the truth's image
/// circle (106°), or a degree inside the model's `limit_theta`, where
/// the radius stops rising, whichever comes first.
fn cap(model: &LensModel) -> f64 {
    (truth::IMAGE_CIRCLE_DEG * DEG).min(model.limit_theta() - DEG)
}

/// The share of a `side`² slot that `truth` images no further than `cap`
/// off its axis, found with its forward alone: the polygon it draws at
/// `cap` every 0.5° of azimuth, clipped to the slot edge by edge
/// (Sutherland–Hodgman), its area by the shoelace.
fn share_within(truth: &TruthModel, side: u32, cap: f64) -> f64 {
    let s = f64::from(side);
    let mut poly: Vec<DVec2> = (0..720)
        .map(|k| {
            truth
                .forward(at(cap / DEG, 0.5 * f64::from(k)))
                .expect("the cap is inside the image")
        })
        .collect();
    // How far inside each edge of the slot a point is.
    let edges: [fn(DVec2, f64) -> f64; 4] =
        [|p, _| p.x, |p, s| s - p.x, |p, _| p.y, |p, s| s - p.y];
    for inside in edges {
        let mut kept = Vec::with_capacity(poly.len() + 4);
        for (i, &b) in poly.iter().enumerate() {
            let a = poly[(i + poly.len() - 1) % poly.len()];
            let (ia, ib) = (inside(a, s), inside(b, s));
            if (ia >= 0.0) != (ib >= 0.0) {
                kept.push(a + (b - a) * (ia / (ia - ib)));
            }
            if ib >= 0.0 {
                kept.push(b);
            }
        }
        poly = kept;
    }
    let twice: f64 = (0..poly.len())
        .map(|i| poly[i].perp_dot(poly[(i + 1) % poly.len()]))
        .sum();
    0.5 * twice.abs() / (s * s)
}

/// θ_d = θ (1 + k1 θ² + … + k5 θ¹⁰).
fn kb_theta_d(theta: f64, k: [f64; 5]) -> f64 {
    let t2 = theta * theta;
    theta * (1.0 + t2 * (k[0] + t2 * (k[1] + t2 * (k[2] + t2 * (k[3] + t2 * k[4])))))
}

/// The ξ rung 0 scales Pat's V6 to, beside its own 2: both of synth's
/// lifts, where z + ξ vanishes (ξ ≤ 1) and where the projection folds
/// (ξ > 1).
const SCALED_XI: [f64; 5] = [0.0, 0.5, 1.0, 1.2, 2.5];

/// Rung 0's truth models, named, with their slots' sides: the X5-like
/// rig's two V3 lenses, composed at 768² under C as 4.2's round trip
/// takes them; Pat's two V6 lenses at 768² under A, read radially and
/// through every term; Pat's V6 lens 0 scaled to each of [`SCALED_XI`]
/// by `truth::pats_v6_scaled`; and Kannala–Brandt lenses of `KB_LIKE_K`
/// on each base on the X5-like lenses' centres, the equidistant ones
/// `kb_like`'s, the others with the focal that takes the image circle (or
/// an orthographic base's 90°) as far along +x as the Mei lens's, and an
/// equisolid one a track with its focal 0.4% longer down than across and
/// every tangential and prism term non-zero, `truth::KB_TERMS_P`, `_PE`
/// and `_S`. synth's own tests take the same scaled lenses and terms.
fn rung0_models() -> Vec<(String, TruthModel, u32)> {
    let side = truth::X5_LIKE_SIDE;
    let x5 = truth::compose(
        &truth::x5_like(),
        &Planted {
            binding: TruthBinding::Direct,
            canvas: TruthCanvas::C,
            euler: TruthEuler::PLACEHOLDER,
            turn: TruthTurn::Y,
            upright: truth::QuarterTurn::Zero,
            tz: TruthTz::AsStored,
            v6: TruthV6::RADIAL_ONLY,
        },
        0,
        [side; 2],
    );
    let mut models = Vec::new();
    for (t, lens) in x5.lenses.iter().enumerate() {
        models.push((format!("X5-like V3, track {t}"), lens.model, side));
    }
    for (name, reading) in [
        ("radially", TruthV6::RADIAL_ONLY),
        ("through every term", TruthV6::EVERY_TERM),
    ] {
        let planted = Planted {
            binding: TruthBinding::Direct,
            canvas: TruthCanvas::A,
            euler: TruthEuler::PLACEHOLDER,
            turn: TruthTurn::Y,
            upright: truth::QuarterTurn::Zero,
            tz: TruthTz::AsStored,
            v6: reading,
        };
        let rig = truth::compose(&pats(truth::Generation::V6), &planted, 0, [side; 2]);
        for (t, lens) in rig.lenses.iter().enumerate() {
            models.push((format!("Pat's V6 {name}, track {t}"), lens.model, side));
        }
    }
    for xi in SCALED_XI {
        models.push((
            format!("Pat's V6 scaled to ξ = {xi}"),
            truth::pats_v6_scaled(xi),
            side,
        ));
    }
    let kb = truth::kb_like(&x5);
    let circle = truth::IMAGE_CIRCLE_DEG * DEG;
    let theta_d = kb_theta_d(circle, truth::KB_LIKE_K);
    for t in 0..2 {
        models.push((
            format!("equidistant KB, track {t}"),
            kb.lenses[t].model,
            side,
        ));
        let TruthModel::Mei { cx, cy, .. } = x5.lenses[t].model else {
            unreachable!("the X5-like lenses are V3 Mei");
        };
        let reach = x5.lenses[t]
            .model
            .forward(at(truth::IMAGE_CIRCLE_DEG, 0.0))
            .unwrap()
            .x
            - cx;
        let kb_lens = |base: KbBase, f: f64| TruthModel::Kb {
            base,
            fx: f,
            fy: f,
            cx,
            cy,
            k: truth::KB_LIKE_K,
            p: [0.0; 2],
            pe: [0.0; 2],
            s: [0.0; 4],
        };
        let equisolid = 2.0 * (theta_d / 2.0).sin();
        for (base, radius) in [
            (KbBase::Equisolid, equisolid),
            (KbBase::Stereographic, 2.0 * (theta_d / 2.0).tan()),
            (KbBase::Orthographic, 1.0),
        ] {
            models.push((
                format!("{base:?} KB, track {t}"),
                kb_lens(base, reach / radius),
                side,
            ));
        }
        let f = reach / equisolid;
        models.push((
            format!("Equisolid KB with every term, track {t}"),
            TruthModel::Kb {
                base: KbBase::Equisolid,
                fx: f,
                fy: f * 1.004,
                cx,
                cy,
                k: truth::KB_LIKE_K,
                p: truth::KB_TERMS_P,
                pe: truth::KB_TERMS_PE,
                s: truth::KB_TERMS_S,
            },
            side,
        ));
    }
    models
}

/// Rung 0 (4.2): sphere's forward of synth's inverse is the identity on
/// 10k seeded points per truth model, within 1e-6 px and 1e-7 rad.
///
/// Every truth model synth renders comes up: V3 Mei, V6 Mei under two
/// readings and at six ξ from 0 to 2.5, and Kannala–Brandt on each of its
/// four bases, with and without tangential and prism terms. The points
/// are seeded pixels of each slot that synth's inverse finds a direction
/// for, up to the image circle or a degree inside the model's limit; and
/// beside the forward, sphere's own inverse of each pixel lands within
/// 1e-7 rad of synth's. The points reach within a degree of that cap, and
/// the pixels drawn for them are what the slot's share within the cap
/// predicts, within 4 of the draws' own standard deviations
/// (`RUNG0_DRAWN`), so synth's inverse refuses no part of the image.
/// Controls: the wrong V6 reading, which both checks see; equidistant
/// applied to Mei data; a KB lens's terms dropped at the boundary; an
/// inverse that refuses past 95°, which both the reach and the draws
/// see; and one that refuses a ring from 88° to 90°, which the draws see.
#[test]
fn rung0_sphere_forward_of_synth_inverse_is_the_identity() {
    let _t = timed("rung0_sphere_forward_of_synth_inverse_is_the_identity");
    let models = rung0_models();
    assert_eq!(models.len(), 21);
    let mut shortest = f64::INFINITY;
    for (i, (name, truth, side)) in models.iter().enumerate() {
        let sphere = lens_model(truth);
        let cap = cap(&sphere);
        let share = share_within(truth, *side, cap);
        let found = rung0(
            &|p| truth.inverse(p),
            &sphere,
            *side,
            cap,
            RUNG0_POINTS,
            0x0005_eed0 + i as u64,
        );
        eprintln!(
            "rung 0, {name}: within {:.2e} px and {:.2e} rad, out to {:.2}° of its {:.2}°, \
             {:.3} pixels drawn a point against the {:.3} its share of the slot predicts \
             ({:+.1} of the draws' standard deviations)",
            found.px,
            found.rad,
            found.reach / DEG,
            cap / DEG,
            found.per_point(),
            1.0 / share,
            (found.per_point() * share - 1.0) / found.drawn_scatter(share)
        );
        assert!(
            found.px <= RUNG0_PX && found.rad <= RUNG0_RAD,
            "{name}: {found:?}"
        );
        assert_eq!(found.reaches(cap).passes(), Some(true), "{name}: {found:?}");
        assert_eq!(
            found.drew_as_predicted(share).passes(),
            Some(true),
            "{name}: {found:?} against a share of {share}"
        );
        shortest = shortest.min(found.reach - cap);
    }
    eprintln!(
        "rung 0: {} models, the farthest point at most {:.3}° short of its cap",
        models.len(),
        -shortest / DEG
    );

    // The controls, on 1000 points each.
    let (_, truth, side) = models
        .iter()
        .find(|(name, ..)| name == "Pat's V6 through every term, track 0")
        .unwrap();
    let TruthModel::MeiV6 { d, reading, .. } = *truth else {
        unreachable!("Pat's V6 lens");
    };
    assert_eq!(reading, TruthV6::EVERY_TERM);
    let LensModel::Mei(unified) = lens_model(truth) else {
        unreachable!("a Mei lens");
    };
    let radially = LensModel::Mei(Unified {
        dist: Canonical::v6(d, V6Reading::RADIAL_ONLY),
        ..unified
    });
    let wrong = rung0(
        &|p| truth.inverse(p),
        &radially,
        *side,
        cap(&radially),
        1000,
        0x0bad,
    );
    let px = must_fail("the wrong V6 reading, forward", at_most(wrong.px, RUNG0_PX));
    let rad = must_fail(
        "the wrong V6 reading, inverse",
        at_most(wrong.rad, RUNG0_RAD),
    );
    eprintln!("the wrong V6 reading: {px:.3} px and {:.4}° off", rad / DEG);

    let (name, truth, side) = &models[0];
    let TruthModel::Mei { fx, fy, cx, cy, .. } = *truth else {
        unreachable!("{name} is Mei");
    };
    let equidistant = LensModel::Kb(KbLens {
        base: fisheye::Model::Equidistant,
        k: [0.0; 5],
        fx,
        fy,
        cx,
        cy,
        p: [0.0; 2],
        pe: [0.0; 2],
        s: [0.0; 4],
    });
    let mei_cap = cap(&lens_model(truth));
    let wrong = rung0(
        &|p| truth.inverse(p),
        &equidistant,
        *side,
        mei_cap,
        1000,
        0x0bad,
    );
    let px = must_fail(
        "equidistant applied to Mei data",
        at_most(wrong.px, RUNG0_PX),
    );
    eprintln!("equidistant applied to Mei data: {px:.1} px off");

    // An inverse that refuses past 95° reaches 11° short of the X5-like
    // lens's 106°, and draws far more pixels for each point than its
    // share predicts.
    let refusing = |p: DVec2| truth.inverse(p).filter(|&d| off_axis(d) <= 95.0 * DEG);
    let short = rung0(&refusing, &lens_model(truth), *side, mei_cap, 1000, 0x0bad);
    let reach = must_fail(
        "an inverse that refuses past 95°, its reach",
        short.reaches(mei_cap),
    );
    let off = must_fail(
        "an inverse that refuses past 95°, its draws",
        short.drew_as_predicted(share_within(truth, *side, mei_cap)),
    );
    eprintln!(
        "an inverse that refuses past 95°: out to {:.2}°, {:.0}% more pixels drawn a point",
        reach / DEG,
        off * 100.0
    );

    // An inverse that refuses a ring of θ, 88° to 90°, on 10k points:
    // under the 5% the draws were held to before F139, and past what
    // their own scatter allows.
    let ringed = |p: DVec2| {
        truth
            .inverse(p)
            .filter(|&d| !(88.0 * DEG..90.0 * DEG).contains(&off_axis(d)))
    };
    let holed = rung0(
        &ringed,
        &lens_model(truth),
        *side,
        mei_cap,
        RUNG0_POINTS,
        0x0005_eed0,
    );
    let share = share_within(truth, *side, mei_cap);
    let off = must_fail(
        "an inverse that refuses a ring two degrees wide, its draws",
        holed.drew_as_predicted(share),
    );
    assert!(off < 0.05, "{off}: the ring would have failed at 5% too");
    eprintln!(
        "an inverse that refuses 88° to 90°: {:.1}% more pixels drawn a point, {:.1} of the \
         draws' standard deviations ({:.2}%)",
        off * 100.0,
        off / holed.drawn_scatter(share),
        holed.drawn_scatter(share) * 100.0
    );

    let (name, truth, side) = models
        .iter()
        .find(|(name, ..)| name == "Equisolid KB with every term, track 0")
        .unwrap();
    let LensModel::Kb(with_terms) = lens_model(truth) else {
        unreachable!("{name} is KB");
    };
    assert!(with_terms.fy != with_terms.fx && with_terms.p != [0.0; 2]);
    let dropped = LensModel::Kb(KbLens {
        fy: with_terms.fx,
        p: [0.0; 2],
        pe: [0.0; 2],
        s: [0.0; 4],
        ..with_terms
    });
    let wrong = rung0(
        &|p| truth.inverse(p),
        &dropped,
        *side,
        cap(&dropped),
        1000,
        0x0bad,
    );
    let px = must_fail(
        "the KB lens's focals and terms dropped at the boundary",
        at_most(wrong.px, RUNG0_PX),
    );
    eprintln!("the KB lens's focals and terms dropped: {px:.2} px off");
}
