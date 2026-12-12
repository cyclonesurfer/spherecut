//! The stabilisation's round trip through the renderer (M4.8, m4-plan
//! 7.4's rung 2, design 4.5): a turning rig's pictures, turned back by
//! their `S`, hold still. Tier 1 on lavapipe.
//!
//! The scene is rung 2's smooth one (amendment 1 item 40): a sinusoidal
//! checker of 72° period with three Gaussian great-circle bands, so the
//! resampler's own loss stays far above the bound. Each frame of a
//! trajectory is the scene as the rig at `C(t)` records it, drawn on the
//! CPU; `S(t)` is Lock's, from `ClipMotion::analyse` of the trajectory's
//! noiseless IMU through the X5's mount. The picture is compared with
//! frame 0 by PSNR over the rows within 60° of the equator, where an
//! equirect's texels are not squeezed toward the poles.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::f64::consts::FRAC_PI_2;
use std::time::Instant;

use glam::{DQuat, DVec2, DVec3};
use spherecut_boundary::sphere_rig;
use spherecut_core::video::{ChromaSiting, Matrix, Range, VideoPlanes};
use spherecut_motion::synth::{self, ImuConfig, Trajectory};
use spherecut_motion::{ClipMotion, Mode, Mount, Settings};
use spherecut_render::{
    Depth, Gpu, Image, LensFrame as StillLens, PlaneSource, SourceFrames, StillOptions,
    StillRenderer, ViewParams,
};
use spherecut_sphere::equirect;
use spherecut_sphere::rig::Rig;
use spherecut_synth::RgbImage;
use spherecut_synth::lens::{Coding, compose, lens_planes, seen, x5_like, x5_like_planted};
use spherecut_synth::rung::{FRONT_TRACK, LensFrame, far};
use spherecut_testkit::bench;
use spherecut_testkit::control::{at_least, must_fail};

use common::{Frame, Kind, color, gpu, hardware_gpu};

/// The binary's share of the slice's Tier 1 time, in seconds (units.md
/// 8B: 2.0 s).
const BUDGET_S: f64 = 2.0;

/// The output's and the equirect source's size (m4-plan 7.4).
const W: u32 = 256;
const H: u32 = 128;

/// Each lens's side in the rig case.
const LENS_SIDE: u32 = 192;

/// Rung 2's bound, dB: about a 1.5° view error on this scene.
const BOUND_DB: f64 = 40.0;

/// How long each trajectory runs, seconds: two front flips (2 to 3 s and
/// 7 to 8 s), half a walk's heading cycle.
const DURATION_S: f64 = 10.0;

/// The source's frame rate; Lock is made over every frame.
const FPS: f64 = 30.0;

/// The frames compared: every `STEP`-th of the first [`COMPARED_S`], 13
/// frames (0 to 4.8 s), two of them inside the first flip (2.4 and
/// 2.8 s) and the walk's sway through most of a cycle. Each is drawn six
/// times on the equirect and four on the pair, 4 to 6 ms a draw on
/// lavapipe, so the frames are what the budget buys: 16 frames (`STEP`
/// 10) took 1.85 to 2.15 s, over the 2.0 s share.
const STEP: usize = 12;
const COMPARED_S: f64 = 5.0;

/// The procedural scene by world direction: motion's rung 2 scene
/// (`motion/src/stabilize.rs`), a smooth checker (`sin 5x sin 5y sin
/// 5z`, 72° a period) with three Gaussian great-circle bands 8.6° wide,
/// smooth everywhere, poles included. Values are codes in `[0.05,
/// 0.95]`.
fn scene(d: DVec3) -> [f64; 3] {
    let checker = (5.0 * d.x).sin() * (5.0 * d.y).sin() * (5.0 * d.z).sin();
    let band = |x: f64| (-x * x / (2.0 * 0.15 * 0.15)).exp();
    [
        0.5 + 0.25 * checker + 0.2 * band(d.x),
        0.5 - 0.25 * checker + 0.2 * band(d.z),
        0.5 + 0.1 * (3.0 * d.y + d.x).sin() + 0.2 * band(d.y),
    ]
}

/// The direction at the centre of equirect pixel `(i, j)`.
fn pixel_dir(i: u32, j: u32) -> DVec3 {
    equirect::to_dir(DVec2::new(
        (f64::from(i) + 0.5) / f64::from(W),
        (f64::from(j) + 0.5) / f64::from(H),
    ))
}

/// The equirect a rig at `c` (world from rig) records: each rig pixel
/// sees the world at `c · d_rig`. Coded 8-bit GBR, full range.
fn equirect_at(c: DQuat) -> Frame {
    let img = RgbImage {
        width: W,
        height: H,
        pixels: (0..H)
            .flat_map(|j| (0..W).map(move |i| scene(c * pixel_dir(i, j))))
            .collect(),
    };
    common::frame(
        &img,
        Kind::Gbrp,
        color(Range::Full, Matrix::Bt709, ChromaSiting::Left),
        0,
    )
}

/// synth's X5-like pair at [`LENS_SIDE`] (infinitely far, still), each
/// lens pixel's rig direction worked out once, and sphere's rig of it
/// stitched infinitely far.
struct Pair {
    rig: Rig,
    /// By track: each pixel's direction in the rig frame, `None` past the
    /// image circle (black).
    dirs: [Vec<Option<DVec3>>; 2],
}

impl Pair {
    fn new() -> Pair {
        let (cal, planted) = (x5_like(), x5_like_planted());
        let truth = compose(&cal, &planted, FRONT_TRACK, [LENS_SIDE; 2]);
        let dirs = std::thread::scope(|s| {
            [0, 1]
                .map(|track| {
                    let truth = &truth;
                    s.spawn(move || {
                        (0..LENS_SIDE)
                            .flat_map(|j| (0..LENS_SIDE).map(move |i| (i, j)))
                            .map(|(i, j)| {
                                let px = DVec2::new(f64::from(i) + 0.5, f64::from(j) + 0.5);
                                seen(truth, track, 0, px)
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .map(|h| h.join().unwrap())
        });
        Pair {
            rig: sphere_rig(&cal, &planted, &far(), FRONT_TRACK, [LENS_SIDE; 2]).unwrap(),
            dirs,
        }
    }

    /// Both lenses' pictures of the scene with the rig at `c`, coded as
    /// the X5 codes them.
    fn at(&self, c: DQuat) -> [LensFrame; 2] {
        std::thread::scope(|s| {
            [0, 1]
                .map(|track| {
                    s.spawn(move || {
                        let img = RgbImage {
                            width: LENS_SIDE,
                            height: LENS_SIDE,
                            pixels: self.dirs[track]
                                .iter()
                                .map(|d| d.map_or([0.0; 3], |d| scene(c * d)))
                                .collect(),
                        };
                        LensFrame::new(lens_planes(&img, Coding::X5), LENS_SIDE)
                    })
                })
                .map(|h| h.join().unwrap())
        })
    }
}

/// The source a frame is drawn from: an equirect, or the lens pair.
enum Source {
    Equirect,
    Rig(Box<Pair>),
}

/// A trajectory's compared frames: the rig's true `C` and Lock's `S` at
/// each.
struct Shots {
    name: &'static str,
    c: Vec<DQuat>,
    s: Vec<DQuat>,
}

/// Lock's `S` over `traj` at the compared frames: `ClipMotion` of the
/// noiseless IMU read through the X5's mount, stabilised over every
/// 30 fps frame with Lock's heading at 0 s.
fn shots(traj: &Trajectory) -> Shots {
    let mount = Mount::from_rig_axes(DVec3::Z, DVec3::NEG_X).unwrap();
    let samples = synth::generate(
        traj,
        &ImuConfig {
            mount,
            ..ImuConfig::ideal()
        },
    );
    let clip = ClipMotion::analyse(samples, mount).unwrap();
    let frames: Vec<f64> = (0..=(DURATION_S * FPS) as usize)
        .map(|n| n as f64 / FPS)
        .collect();
    let lock = Settings {
        mode: Mode::Lock,
        ..Settings::default()
    };
    let track = clip.stabilize(&frames, 0.0, &lock);
    assert_eq!(track.frames_outside(), 0);
    let times: Vec<f64> = frames
        .into_iter()
        .step_by(STEP)
        .take_while(|&t| t <= COMPARED_S)
        .collect();
    Shots {
        name: traj.name(),
        c: times.iter().map(|&t| traj.orientation(t)).collect(),
        s: times.iter().map(|&t| track.at(t)).collect(),
    }
}

/// PSNR, dB, peak 1, over the rows within 60° of the equator.
fn psnr(a: &Image, b: &Image) -> f64 {
    let (pa, pb) = (a.unit_rgb(), b.unit_rgb());
    let (mut sum, mut count) = (0.0, 0.0);
    for j in 0..H {
        let lat = 90.0 - (f64::from(j) + 0.5) * 180.0 / f64::from(H);
        if lat.abs() > 60.0 {
            continue;
        }
        let row = 3 * (j * W) as usize..3 * ((j + 1) * W) as usize;
        for (p, q) in pa[row.clone()].iter().zip(&pb[row]) {
            sum += (p - q).powi(2);
            count += 1.0;
        }
    }
    -10.0 * (sum / count).log10()
}

/// The worst of `frames` against `reference`.
fn worst(frames: &[Image], reference: &Image) -> f64 {
    frames
        .iter()
        .map(|f| psnr(f, reference))
        .fold(f64::INFINITY, f64::min)
}

/// Draws a source's frames: the rig at each `C` through several views,
/// the source made once a `C` and uploaded once a view, on `gpu`.
struct Drawer<'g> {
    gpu: &'g Gpu,
    /// Each case's line also noted for hw-test's report (`bench::note`),
    /// which keeps nothing a passing Tier 2 test prints.
    note: bool,
    renderer: StillRenderer,
    source: Source,
    /// Seconds spent making the sources on the CPU, and drawing.
    made_s: f64,
    drawn_s: f64,
}

impl Drawer<'_> {
    /// `line` printed, and noted where [`Drawer::note`] says.
    fn say(&self, line: &str) {
        println!("{line}");
        if self.note {
            bench::note(line);
        }
    }

    fn draw(&mut self, c: DQuat, views: &[ViewParams]) -> Vec<Image> {
        let opts = StillOptions {
            depth: Depth::Eight,
            ..StillOptions::default()
        };
        let made = Instant::now();
        let source = match &self.source {
            Source::Equirect => Made::Equirect(equirect_at(c)),
            Source::Rig(pair) => Made::Rig(Box::new(pair.at(c))),
        };
        self.made_s += made.elapsed().as_secs_f64();
        let drawn = Instant::now();
        let images = views
            .iter()
            .map(|view| {
                let views = std::slice::from_ref(view);
                match (&source, &self.source) {
                    (Made::Equirect(frame), _) => self
                        .renderer
                        .render_blurred(self.gpu, frame as &dyn VideoPlanes, views, (W, H), &opts)
                        .unwrap(),
                    (Made::Rig(lenses), Source::Rig(pair)) => {
                        let frames = SourceFrames::Pair {
                            lenses: [&lenses[0], &lenses[1]].map(|frame| StillLens {
                                frame: frame as &dyn VideoPlanes,
                                from: PlaneSource::Bytes,
                            }),
                            rig: &pair.rig,
                            gains: [[1.0; 3]; 2],
                        };
                        self.renderer
                            .render_blurred(self.gpu, frames, views, (W, H), &opts)
                            .unwrap()
                    }
                    (Made::Rig(_), Source::Equirect) => unreachable!("a pair is made of a rig"),
                }
            })
            .collect();
        self.drawn_s += drawn.elapsed().as_secs_f64();
        images
    }

    /// Every shot drawn through the views `views(c, s)` gives: by view,
    /// then by shot.
    fn all(
        &mut self,
        shots: &Shots,
        views: impl Fn(DQuat, DQuat) -> Vec<ViewParams>,
    ) -> Vec<Vec<Image>> {
        let mut out: Vec<Vec<Image>> = Vec::new();
        for (&c, &s) in shots.c.iter().zip(&shots.s) {
            for (k, image) in self.draw(c, &views(c, s)).into_iter().enumerate() {
                if out.len() <= k {
                    out.push(Vec::new());
                }
                out[k].push(image);
            }
        }
        out
    }
}

/// A source made for one `C`.
enum Made {
    Equirect(Frame),
    Rig(Box<[LensFrame; 2]>),
}

/// One case's numbers, printed for the plan.
#[derive(Debug)]
struct Measured {
    floor: f64,
    lock: f64,
}

/// Lock holds frame 0: every frame through `equirect(I).turned(S)`
/// against frame 0 at [`BOUND_DB`]. The floor is the resampler's own
/// loss: each frame turned by the exact `S = C` (display = world) against
/// the world drawn with the rig at rest. Controls, through `must_fail`:
/// `S⁻¹` for `S`, and Off (no turn). With `o`, the equirect output's
/// orientation, Lock again through `equirect(o).turned(S)` against frame
/// 0 at `o`, and its control, the order `o · S⁻¹`, against the same
/// frame 0.
fn lock_holds(
    drawer: &mut Drawer<'_>,
    shots: &Shots,
    o: Option<DQuat>,
    label: &str,
) -> Vec<Measured> {
    let at = ViewParams::equirect;
    let world = drawer
        .draw(DQuat::IDENTITY, &[at(DQuat::IDENTITY)])
        .remove(0);
    let drawn = drawer.all(shots, |c, s| {
        let mut views = vec![
            at(DQuat::IDENTITY).turned(c),
            at(DQuat::IDENTITY).turned(s),
            at(DQuat::IDENTITY).turned(s.inverse()),
            at(DQuat::IDENTITY),
        ];
        if let Some(o) = o {
            views.push(at(o).turned(s));
            views.push(ViewParams {
                orientation: o * s.inverse(),
                ..at(o)
            });
        }
        views
    });
    let floor = worst(&drawn[0], &world);
    // The floor leaves the bound room: a check whose loss alone is near
    // 40 dB would measure the resampler, not the stabiliser.
    assert_eq!(
        at_least(floor, BOUND_DB + 5.0).passes(),
        Some(true),
        "{label}: floor {floor} dB"
    );
    let shown = &drawn[1];
    let lock = worst(shown, &shown[0]);
    assert_eq!(
        at_least(lock, BOUND_DB).passes(),
        Some(true),
        "{label}: Lock's worst frame {lock} dB"
    );
    let inverse = must_fail(
        &format!("{label}: S⁻¹ for S"),
        at_least(worst(&drawn[2], &drawn[2][0]), BOUND_DB),
    );
    let off = must_fail(
        &format!("{label}: Off"),
        at_least(worst(&drawn[3], &drawn[3][0]), BOUND_DB),
    );
    drawer.say(&format!(
        "{label}: floor {floor:.1} dB, Lock {lock:.1} dB; controls S⁻¹ {inverse:.1} dB, \
         Off {off:.1} dB"
    ));
    let mut measured = vec![Measured { floor, lock }];
    if o.is_some() {
        let shown = &drawn[4];
        let lock = worst(shown, &shown[0]);
        assert_eq!(
            at_least(lock, BOUND_DB).passes(),
            Some(true),
            "{label} at O: Lock's worst frame {lock} dB"
        );
        // `o · S⁻¹` against frame 0 drawn rightly at `o`: with `o` a yaw
        // and the rig pitching and rolling, the two orders part.
        let swapped = must_fail(
            &format!("{label} at O: q · S⁻¹"),
            at_least(worst(&drawn[5], &shown[0]), BOUND_DB),
        );
        drawer.say(&format!(
            "{label} at O = 90° yaw: Lock {lock:.1} dB; control q · S⁻¹ {swapped:.1} dB"
        ));
        measured.push(Measured {
            floor: f64::INFINITY,
            lock,
        });
    }
    measured
}

/// What one adapter's run of the three cases measured, for its line.
struct Run {
    frames: usize,
    floor: f64,
    lock: f64,
    analysed_s: f64,
    made_s: f64,
    drawn_s: f64,
}

/// The three cases on `gpu`, each held to [`BOUND_DB`] with its controls
/// ([`lock_holds`]), each case's line printed with `adapter` before it:
/// the front flip and the walk through the equirect, the equirect at O =
/// 90° yaw, and both through `fs_rig`.
fn three_cases(gpu: &Gpu, adapter: &str, note: bool) -> Run {
    let began = Instant::now();
    let trajectories = [
        Trajectory::front_flip(DURATION_S),
        Trajectory::walk(DURATION_S),
    ];
    let (all, pair) = std::thread::scope(|s| {
        let pair = s.spawn(Pair::new);
        let all: Vec<Shots> = trajectories.iter().map(shots).collect();
        (all, pair.join().unwrap())
    });
    let analysed_s = began.elapsed().as_secs_f64();

    let mut drawer = Drawer {
        gpu,
        note,
        renderer: StillRenderer::new(gpu),
        source: Source::Equirect,
        made_s: 0.0,
        drawn_s: 0.0,
    };
    let yaw = DQuat::from_rotation_y(-FRAC_PI_2);
    let mut measured = Vec::new();
    for shots in &all {
        let label = format!("{adapter}: {}, equirect", shots.name);
        measured.extend(lock_holds(&mut drawer, shots, Some(yaw), &label));
    }
    drawer.source = Source::Rig(Box::new(pair));
    for shots in &all {
        let label = format!("{adapter}: {}, fs_rig", shots.name);
        measured.extend(lock_holds(&mut drawer, shots, None, &label));
    }
    Run {
        frames: all[0].c.len(),
        floor: measured
            .iter()
            .map(|m| m.floor)
            .fold(f64::INFINITY, f64::min),
        lock: measured
            .iter()
            .map(|m| m.lock)
            .fold(f64::INFINITY, f64::min),
        analysed_s,
        made_s: drawer.made_s,
        drawn_s: drawer.drawn_s,
    }
}

/// m4-plan 7.4's rung 2 on the GPU (design 4.5): motion's synth
/// trajectories, the smooth scene drawn at each frame's `C(t)` into a
/// 256×128 equirect, rendered through `ViewParams::equirect(I).turned(S)`
/// in Lock: every frame against frame 0 at ≥ 40 dB within ±60° latitude;
/// controls `S⁻¹` for `S`, and Off. The same through `fs_rig` with synth's
/// lens pair at each `C(t)`, and the equirect case at O = 90° yaw against
/// frame 0 at O, control `q · S⁻¹`.
#[test]
fn stabilized_lock_holds_frame_0_on_the_gpu() {
    let began = Instant::now();
    let run = three_cases(gpu(), "lavapipe", false);
    let took = began.elapsed().as_secs_f64();
    println!(
        "stabilized_lock_holds_frame_0_on_the_gpu: {} frames a case, worst floor {:.1} dB, \
         worst Lock {:.1} dB; analyse and the pair's rays {:.2} s, sources {:.2} s, \
         draws {:.2} s; {took:.2} s of the binary's {BUDGET_S} s",
        run.frames, run.floor, run.lock, run.analysed_s, run.made_s, run.drawn_s,
    );
}

/// Odin (M4.10's pass): `stabilized_lock_holds_frame_0_on_the_gpu`'s three
/// cases on RADV, at the same bound and with the same controls.
///
/// The GPU is `common::hardware_gpu`'s: `SPHERECUT_ADAPTER`'s, else the
/// first GPU Vulkan lists; a skip with none (or a CPU named), a failure
/// where one won't open a device. Each case prints its floor, Lock and
/// controls (`S⁻¹` and Off, and at O `q · S⁻¹`, each through `must_fail`)
/// with the adapter's name before it, then the worst of each and the
/// times, each line also noted for hw-test's report (`bench::note`).
/// The body is the lavapipe test's ([`three_cases`]); there, on llvmpipe
/// (LLVM 20.1, 2026-12-12), the flip and the walk gave Lock 53.5 and
/// 53.1 dB through the equirect against floors of 53.5 and 54.5, the
/// same at O, 47.8 dB through the rig (floor 47.8), and controls at 14.7
/// to 19.9 dB.
#[test]
#[ignore = "tier2: M4.8: needs a GPU (RADV)"]
fn stabilized_lock_holds_frame_0_on_radv() {
    let gpu = hardware_gpu();
    let info = &gpu.caps.info;
    let adapter = format!(
        "{} ({:?}, {} {})",
        info.name, info.backend, info.driver, info.driver_info
    );
    let began = Instant::now();
    let run = three_cases(&gpu, &info.name, true);
    let line = format!(
        "stabilized_lock_holds_frame_0_on_radv on {adapter}: {} frames a case, worst floor \
         {:.1} dB, worst Lock {:.1} dB against the bound {BOUND_DB} dB; analyse and the pair's \
         rays {:.2} s, sources {:.2} s, draws {:.2} s; {:.2} s in all",
        run.frames,
        run.floor,
        run.lock,
        run.analysed_s,
        run.made_s,
        run.drawn_s,
        began.elapsed().as_secs_f64(),
    );
    println!("{line}");
    bench::note(line);
}
