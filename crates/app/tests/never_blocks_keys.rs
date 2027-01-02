//! J, K and L and the scrub never hold the UI thread (M5.7, D124): a
//! file with sound, on the null output, opened in a window over FFmpeg's
//! backend with the harness thread marked so that any wait through
//! `may_block` panics. Shuttled forward and back at several rates,
//! stepped with K held, crept at ¼, dragged along the scrub bar and
//! stepped, each step within tests/never_blocks.rs's bound, the drag's
//! and the steps' grains of sound played through the output.
//!
//! In a test binary of its own, as the other never_blocks tests are, so
//! that no other test's work shares its steps' time.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use spherecut_app::SpherecutApp;
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::{FrameRate, Rational};
use spherecut_media::backend::{FfmpegBackend, MediaBackend};
use spherecut_playback::{AudioDevice, DeviceAudio};
use spherecut_synth::media::{self, Audio, Codec, Gop, Spec};

type H = Harness<'static, SpherecutApp>;

/// The most a step may take: tests/never_blocks.rs's bound.
const STEP: Duration = Duration::from_millis(250);

/// A 60 Hz display's frame, between steps.
const FRAME: Duration = Duration::from_micros(16_667);

/// 45 frames at 30 fps with a mono tone, a keyframe every 10, written
/// off the marked thread.
fn toned() -> PathBuf {
    std::thread::scope(|s| {
        s.spawn(|| {
            media::write(
                &Spec {
                    name: "nb-keys-tone".into(),
                    width: 384,
                    height: 192,
                    rate: FrameRate::FPS_30,
                    frames: 45,
                    codec: Codec::H264Lossless,
                    spherical: true,
                    audio: Audio::Mono,
                    gop: Some(Gop {
                        keyint: 10,
                        bframes: 0,
                        open: false,
                        radl: 0,
                    }),
                    ..Spec::default()
                },
                common::tmp(),
            )
            .unwrap()
        })
        .join()
        .unwrap()
    })
}

/// common::harness's, at 640 by 480 and a step of a fifteenth of a
/// second of the window's time, so that K and L held reach ¼ in four
/// steps.
fn harness(app: SpherecutApp, rs: &egui_wgpu::RenderState) -> H {
    Harness::builder()
        .with_size([640.0, 480.0])
        .with_pixels_per_point(1.0)
        .with_render_every_step(true)
        .with_step_dt(1.0 / 15.0)
        .renderer(egui_kittest::wgpu::WgpuTestRenderer::from_render_state(
            rs.clone(),
        ))
        .build_ui_state(|ui, app: &mut SpherecutApp| app.ui(ui), app)
}

/// One step, within [`STEP`], paced as a display would.
fn step(h: &mut H, what: &str) {
    let stepped = common::timed_step(h);
    assert!(stepped.took() < STEP, "{what}: a step took {stepped}");
    common::pace(FRAME);
}

/// Steps within [`STEP`] until `done`, at most 20 s.
fn until(h: &mut H, what: &str, done: impl Fn(&H) -> bool) {
    let began = Instant::now();
    while !done(h) {
        step(h, what);
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "{what}: not within 20 s"
        );
    }
}

fn r(n: i64, d: i64) -> Rational {
    Rational::new(n, d).unwrap()
}

/// The rate and whether it plays, as the viewer's player says now.
fn transport(h: &H) -> (Rational, bool) {
    (h.state().state.play_rate(), h.state().state.play_wanted())
}

/// Scrub grains the output has played whole.
fn grains(h: &H) -> u64 {
    h.state()
        .state
        .player
        .as_ref()
        .and_then(|p| p.audio_stats())
        .map_or(0, |s| s.grains)
}

#[test]
fn jkl_and_the_scrub_never_hold_the_ui_thread() {
    let path = toned();
    let gpu = common::gpu();
    let rs = common::render_state(&gpu);
    let backend: Arc<dyn MediaBackend> = Arc::new(FfmpegBackend::new());
    let mut parts = common::parts(&gpu, backend.clone());
    parts.audio = Some(Arc::new(DeviceAudio::new(
        backend,
        AudioDevice::Null {
            rate: 48_000,
            channels: 2,
        },
    )));
    parts.open = vec![path];

    mark_ui_thread_with(OnBlock::Panic);
    let mut h = harness(SpherecutApp::new(parts), &rs);
    until(&mut h, "the first frame and the sound", |h| {
        let s = &h.state().state;
        s.snapshot.has_audio && s.snapshot.shown.first().copied().flatten().is_some()
    });

    // Forward at 1, 2 and 4; back at 1 and 2; K.
    for (key, want) in [
        (egui::Key::L, r(1, 1)),
        (egui::Key::L, r(2, 1)),
        (egui::Key::L, r(4, 1)),
        (egui::Key::J, r(-1, 1)),
        (egui::Key::J, r(-2, 1)),
    ] {
        h.key_press(key);
        step(&mut h, "shuttling");
        assert_eq!(transport(&h), (want, true));
    }
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::L);
    step(&mut h, "½");
    assert_eq!(transport(&h), (r(1, 2), true));
    h.key_press(egui::Key::K);
    step(&mut h, "K");
    assert_eq!(transport(&h), (Rational::ONE, false));

    // K held: a step either way, then ¼ while K and L are held.
    h.key_down(egui::Key::K);
    step(&mut h, "K down");
    h.key_press(egui::Key::L);
    step(&mut h, "K+L");
    h.key_press(egui::Key::J);
    step(&mut h, "K+J");
    h.key_down(egui::Key::L);
    until(&mut h, "¼", |h| transport(h) == (r(1, 4), true));
    h.key_up(egui::Key::L);
    step(&mut h, "L up");
    h.key_up(egui::Key::K);
    step(&mut h, "K up");
    assert_eq!(transport(&h), (Rational::ONE, false));

    // A drag along the scrub bar, paused: keyframe seeks with grains.
    let before = grains(&h);
    let bar = h.get_by_label("Scrub bar").rect();
    let x = |f: f32| egui::pos2(bar.left() + f * bar.width(), bar.center().y);
    h.drag_at(x(0.2));
    step(&mut h, "grab");
    for k in 1..=8 {
        h.hover_at(x(0.2 + k as f32 * 0.05));
        step(&mut h, "dragging");
    }
    h.drop_at(x(0.6));
    step(&mut h, "let go");
    until(&mut h, "a drag's grain", |h| grains(h) > before);
    // Steps: a grain each.
    let before = grains(&h);
    h.key_press(egui::Key::ArrowRight);
    step(&mut h, "a step");
    until(&mut h, "a step's grain", |h| grains(h) > before);

    // eframe drops the app on the UI thread, still marked.
    drop(h);
    unmark_ui_thread();
}
