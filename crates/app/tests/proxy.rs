//! The LRV proxy's window tests on lavapipe (M3 plan 15, 4.2's rung 6):
//! an export with proxies on reads the master; the viewer's proxy is the
//! master downscaled; the toggle reopens at the same time and edits
//! nothing; the proxy's steps, marks and media are the master's; an LRV
//! opened alone is shown flat and offers its master; a master whose
//! lenses don't lock stays its lenses; an LRV that can't be decoded
//! gives way to its master; and the lookup finds an LRV
//! missing, paired by name only, unfit or verified, the one test here
//! that writes its synth files in this binary rather than in the
//! library's tests.
//!
//! `an_export_with_proxies_on_decodes_the_master` comes first, so that it
//! can join the heavy set by its name if Pat agrees: xtask/src/heavy.rs's
//! `at_top` takes a `#[test]` fn at the top level of its file with no
//! ignore.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use egui::epaint::ViewportInPixels;
use egui::{Key, Modifiers, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use image::RgbaImage;
use spherecut_app::fine_tune::{CANCEL, ESTIMATE_DISTANCE, estimate_decoded, estimate_rig};
use spherecut_app::notices::{
    LENSES_PROXY, Notice, NoticeAction, NoticeKind, OPEN_MASTER, PLAY_LRV,
};
use spherecut_app::proxy::{self, Found};
use spherecut_app::settings::{Proxies, Settings};
use spherecut_app::stitch::PANE;
use spherecut_app::transport::frame_number;
use spherecut_app::viewer::{DrawKey, ViewerResources};
use spherecut_app::{AppState, SpherecutApp};
use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
use spherecut_core::project::{
    AnyValue, Aspect, AudioChoice, Cap, CapMode, Caps, Codec, DualFisheye, Edit, EncoderChoice,
    ExportSettings, Orient, Output, Project, Quality,
};
use spherecut_core::video::VideoPlanes;
use spherecut_core::{FrameRate, StopToken, Time};
use spherecut_export::source::Refusal;
use spherecut_media::backend::{
    FallbackReason, FfmpegBackend, HwKind, MediaBackend, NextFrame, SeekMode, VideoFrame,
    VideoRequest,
};
use spherecut_media::camera::verify_companion;
use spherecut_media::doctor::Severity;
use spherecut_media::lrv::{LrvFrames, lrv_frame_at};
use spherecut_media::probe::{ProbeReport, StreamKind, probe};
use spherecut_playback::{DecoderPreference, LockStatus, PlayState, PlayerEvent};
use spherecut_render::caps::CapsSpec;
use spherecut_render::compare::{Plane, psnr_plane, ssim_plane};
use spherecut_render::upload::Columns;
use spherecut_render::{
    Image, LensFrame, Pixels, PlaneSource, SourceFrames, StillOptions, StillRenderer, ViewParams,
};
use spherecut_sphere::rig::Rig;
use spherecut_synth::code::{CornerCode, Luma, read_corner_code};
use spherecut_testkit::control::must_fail;

/// The binary's budget, in seconds: its share of M3 plan 19.6's "LRV
/// ≤ 5 s" row is 2.5 s, which its windows can't meet on lavapipe. Set
/// from three runs of the binary alone, its eight tests side by side, on
/// the cloud machine (4 cores, lavapipe) in M3.14's fix round, a process
/// sampler showing nothing else running: 24.93, 25.11 and 25.69 s (real
/// 25.44, 25.59 and 26.15 s), the largest plus 20 %, rounded up. Three
/// runs the same hour before the sampler took 26.24 to 27.33 s, inside
/// it. The binary's time is its export test's, the slowest; W3 presses
/// Estimate distance and the lookup writes its unfit fixture. It is
/// printed against, never enforced.
const BUDGET_S: f64 = 31.0;

/// When the binary's first test began.
static BEGAN: OnceLock<Instant> = OnceLock::new();

/// A test's clock, which prints as the test ends how long it took and
/// how long the binary has run, against its budget. The tests run side
/// by side, so none of them can time the rest: the last line printed is
/// the binary's time.
struct Timed {
    name: &'static str,
    began: Instant,
}

fn timed(name: &'static str) -> Timed {
    BEGAN.get_or_init(Instant::now);
    Timed {
        name,
        began: Instant::now(),
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        let binary = BEGAN.get_or_init(Instant::now).elapsed().as_secs_f64();
        eprintln!(
            "{}: {:.3} s; the binary {binary:.3} s so far, of its {BUDGET_S} s budget",
            self.name,
            self.began.elapsed().as_secs_f64()
        );
    }
}

type H = Harness<'static, SpherecutApp>;

/// The longest a file takes to open as what it is.
const WAIT: Duration = Duration::from_secs(20);

/// Rung 6's floor (M3 plan 4.2's rung 6): the window's picture under the
/// proxy against the still renderer's of the master's own lenses at the
/// same view and size, the luma's PSNR in dB and SSIM, held both.
/// Rung 5 holds 1 LSB and has no floor to take, so this one is set from
/// three runs alone on lavapipe at the viewport's 693 × 286, each
/// measuring 37.926 dB and 0.97411: it sits 2.93 dB and 0.0031 under
/// them, as rung 4's sits 3.03 dB and 0.00306 under its 48.03 dB and
/// 0.99676. The lenses swapped measure 11.73 dB and 0.665.
const RUNG6_FLOOR: (f64, f64) = (35.0, 0.971);

/// The flat cell rung 4's window test exports: 1080 × 1080.
const FLAT_1080: Output = Output::Flat {
    aspect: Aspect::Square,
    short_side: 1080,
};

/// W4 (M3 plan 15, D69): with proxies on, the window's export decodes the
/// master. `insv_lrv()`'s master opened until its LRV plays, its sequence
/// set to rung 4's flat cell in libx264, and exported from the window
/// (`export_span`, the clip's trim) beside the proxy: the proxy plays
/// before the export and after it, the project's media is the master,
/// and the file is within `RUNG4_FLAT_X264` of the library's export of
/// the window's own project, every frame's luma PSNR and SSIM, the worst
/// held ([`common::matches_library`]).
///
/// Control: `insv_at_lrv_side()`, a master with no LRV whose lenses are
/// 192² pictures of the same scene under the same records, opened in
/// this window after the checks, given the same cell and exported by the
/// library: against the master's library export it must miss the floor,
/// so that the floor tells the master's pictures from pictures at the
/// LRV's side. The design opens it in a window of its own; one window a
/// test function puts it in this one.
#[test]
fn an_export_with_proxies_on_decodes_the_master() {
    let _t = timed("an_export_with_proxies_on_decodes_the_master");
    let files = common::insv_lrv();
    let master = files.master.as_path();
    let at_side = common::insv_at_lrv_side();
    let out = common::tmp().join("proxy-export");
    std::fs::create_dir_all(&out).unwrap();
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, master);
    common::until_proxied(&mut h);
    set_cell(&mut h, FLAT_1080, Codec::H264);
    assert!(
        h.state().state.proxy_open(),
        "the proxy plays before the export"
    );

    let got = out.join("window.mp4");
    let began = Instant::now();
    let project = window_export(&mut h, &got);
    let took = began.elapsed().as_secs_f64();
    let s = &h.state().state;
    assert!(s.proxy_open(), "the proxy plays after the export");
    let media = s.reframe.doc.as_ref().unwrap().media().unwrap();
    assert_eq!(media.path, master, "the project's media is the master");
    let library = out.join("library.mp4");
    let began = Instant::now();
    common::library_export(&project, &library);
    eprintln!(
        "the window's export {took:.3} s, the library's {:.3} s",
        began.elapsed().as_secs_f64()
    );
    let worst = elsewhere(|| {
        common::matches_library(
            "the window's export under the proxy",
            &got,
            &library,
            common::RUNG4_FLAT_X264,
        )
    })
    .unwrap();
    eprintln!("the window's export under the proxy: the worst frame {worst:?}");

    // Control: a master at the LRV's side.
    open_another(&mut h, at_side);
    common::until_project(&mut h);
    set_cell(&mut h, FLAT_1080, Codec::H264);
    let project = h
        .state()
        .state
        .reframe
        .doc
        .as_ref()
        .unwrap()
        .project
        .clone();
    let small = out.join("at-lrv-side.mp4");
    let report = common::library_export(&project, &small);
    assert_eq!(report.frames, 30, "the control's export ran to its end");
    let why = must_fail(
        "a master at the LRV's side matches the master's export",
        elsewhere(|| {
            common::matches_library(
                "a master at the LRV's side",
                &small,
                &library,
                common::RUNG4_FLAT_X264,
            )
        }),
    );
    eprintln!("a master at the LRV's side: {why}");
    finish(h);
}

/// W1, rung 6 (M3 plan 4.2's rung 6; plan 15, D71): the viewer's proxy is
/// the master downscaled. `insv_lrv()`'s master until its LRV plays,
/// paused at master frame 7 and shown: the group locked, the key's two
/// frames one pts and one clip time, two slots, so that the picture came
/// through the slot ring and the pair's pick. Step 1: the window's
/// viewport is the still renderer's within 1 LSB, on the test's own
/// decode of LRV frame 7 cut by unit (a)'s `Columns` (track 0 at x0 192,
/// track 1 at 0, each 192 wide) through the doc's source's rig at 192,
/// at the key's view, filter and size, as rung 5 renders its reference.
/// Step 2, the rung: the same readback against the still renderer's
/// picture of the master's own lenses at frame 7 through the rig at 384,
/// at the same view and size, the renderer's mips doing the downscale,
/// held at [`RUNG6_FLOOR`] (rung 5 holds 1 LSB and has no blessed
/// floor, so the floor is set here from three runs). Step 3: each
/// member's columns, as the app opened them (`proxy::Open::columns`),
/// read their own lens's corner code at frame 7: the columns the app
/// asked for, since the viewer has no read-back of its slots. Step 4
/// (M3.20, D76): one edit turns the first orientation key straight down
/// and records a nadir fill on the master's media; with the proxy still
/// open, the readback is the step 1 reference rendered at the new view
/// with the same caps set, within 1 LSB, so the proxy draws the master's
/// caps; then undone, the picture at frame 7 is step 1's again. Its
/// control: the same readback against the uncapped reference must fail.
///
/// Controls: (a) the reference with its halves swapped, and the master's
/// with its lenses swapped, must miss step 1 and step 2; (b)
/// `Controls::proxy_halves_swapped` set and the proxy opened again (the
/// proxies turned off and on): the window's picture must miss step 1 and
/// step 2, and step 3 reads lens 1 for member 0.
///
/// It prints the steps the master's making takes from its open, which
/// W5 waits as [`MAKING_STEPS`].
#[test]
fn rung6_the_viewers_proxy_is_the_master_downscaled() {
    let _t = timed("rung6_the_viewers_proxy_is_the_master_downscaled");
    let files = common::insv_lrv();
    let (master, lrv) = (files.master.as_path(), files.lrv.as_deref().unwrap());
    let at = FrameRate::FPS_29_97.frame_to_time(7).unwrap();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, master);
    let making = made(&mut h);
    eprintln!("the master's making took {making} steps from its open");
    common::until_proxied(&mut h);
    let (key, image, vp) = shown_at(&mut h, &rs, at);
    let s = &h.state().state;
    let source = s.reframe.doc.as_ref().unwrap().camera().unwrap().clone();
    let open = s.proxy.clone().unwrap();
    assert_eq!(key.frames[0].pts, key.frames[1].pts, "one stream's frame");
    assert_eq!(key.frames[0].time, at);
    let size = (vp.width_px as u32, vp.height_px as u32);
    let opts = StillOptions {
        filter: key.filter,
        ..StillOptions::default()
    };
    let gains = source.gains.at(at);

    // Step 1: the LRV's halves through the rig at 192.
    let frame = frame_at(lrv, open.lrv.stream, at);
    let cut = |x0: u32| Columns::new(&*frame, x0, 192).unwrap();
    let (track0, track1) = (cut(192), cut(0));
    let rig192 = source.rig([192, 192]).unwrap();
    let want = stitched(
        &gpu,
        [&track0, &track1],
        &rig192,
        gains,
        &key.view,
        size,
        opts,
        None,
    );
    within_1_lsb(&image, &vp, &want).unwrap();

    // Step 2, the rung: the master's own lenses through the rig at 384.
    let lenses = lenses_at(master, &source, at);
    let rig384 = source.rig([384, 384]).unwrap();
    let full = stitched(
        &gpu,
        [&*lenses[0], &*lenses[1]],
        &rig384,
        gains,
        &key.view,
        size,
        opts,
        None,
    );
    let rung6 = at_floor(&image, &vp, &full, RUNG6_FLOOR).unwrap();
    eprintln!(
        "rung 6 at {size:?}: PSNR {:.3} dB, SSIM {:.5}",
        rung6.0, rung6.1
    );

    // Step 3: each member's columns read its own lens.
    assert_eq!(
        codes(&frame, open.columns),
        [Ok(CornerCode::of(0, 7)), Ok(CornerCode::of(1, 7))]
    );

    // Control (a): the references with their halves swapped.
    let swapped = stitched(
        &gpu,
        [&track1, &track0],
        &rig192,
        gains,
        &key.view,
        size,
        opts,
        None,
    );
    let why = must_fail(
        "the LRV's reference with its halves swapped",
        within_1_lsb(&image, &vp, &swapped),
    );
    eprintln!("the halves swapped: {why}");
    let full_swapped = stitched(
        &gpu,
        [&*lenses[1], &*lenses[0]],
        &rig384,
        gains,
        &key.view,
        size,
        opts,
        None,
    );
    let why = must_fail(
        "the master's reference with its lenses swapped",
        at_floor(&image, &vp, &full_swapped, RUNG6_FLOOR),
    );
    eprintln!("the lenses swapped: {why}");

    // Step 4 (M3.20): the proxy draws the master's caps. One edit turns
    // the first orientation key straight down and records a nadir fill
    // on the master's media; with the proxy still open, the cap is the
    // still renderer's over the LRV's halves at 192 with the same caps.
    let fill = Caps {
        nadir: Some(Box::new(Cap {
            mode: CapMode::Fill { ring_deg: 2.0 },
            cap_deg: 20.0,
            edge_deg: 2.0,
            rotation_deg: 0.0,
        })),
        zenith: None,
    };
    let edits = {
        let doc = h.state().state.reframe.doc.as_ref().unwrap();
        let first = doc.clip().view.orientation.keys.first().expect("a key");
        let Orient::View(o) = first.value else {
            panic!("the first key is an aim");
        };
        let down = spherecut_app::doc::with_angle(o, 1, -90.0).unwrap();
        [
            Edit::SetKey {
                key: first.id,
                at: None,
                value: Some(AnyValue::Orientation(Orient::View(down))),
                ease: None,
                spin: None,
            },
            Edit::SetCaps {
                media: doc.media().unwrap().id,
                caps: fill.clone(),
            },
        ]
    };
    assert!(h.state_mut().state.edit("Caps", &edits));
    common::step_until(&mut h, WAIT, "the master's caps drawn", |a| {
        !spherecut_app::caps::pending(&a.state)
            && common::last_drawn(&rs).is_some_and(|k| k.caps_rev > 0)
    });
    let (capped_key, image, vp) = shown_at(&mut h, &rs, at);
    assert!(h.state().state.proxy.is_some(), "the proxy still open");
    assert!(capped_key.caps_rev > 0);
    let spec = CapsSpec::new(&fill, [None, None]).unwrap();
    let size = (vp.width_px as u32, vp.height_px as u32);
    let capped = stitched(
        &gpu,
        [&track0, &track1],
        &rig192,
        gains,
        &capped_key.view,
        size,
        opts,
        Some(&spec),
    );
    within_1_lsb(&image, &vp, &capped).unwrap();
    let uncapped = stitched(
        &gpu,
        [&track0, &track1],
        &rig192,
        gains,
        &capped_key.view,
        size,
        opts,
        None,
    );
    let why = must_fail(
        "the proxy's capped picture against the uncapped reference",
        within_1_lsb(&image, &vp, &uncapped),
    );
    eprintln!("step 4 uncapped: {why}");
    // Undone, the picture is step 1's again, for control (b).
    h.state_mut().state.undo();
    let (undone_key, image, vp) = shown_at(&mut h, &rs, at);
    assert_eq!(undone_key.caps_rev, 0);
    within_1_lsb(&image, &vp, &want).unwrap();

    // Control (b): the app's columns swapped, the proxy opened again.
    h.state_mut().state.controls.proxy_halves_swapped = true;
    set_proxies(&mut h, Proxies::Off);
    until_master(&mut h, master);
    set_proxies(&mut h, Proxies::WhenPresent);
    common::until_proxied(&mut h);
    let (_, image, vp) = shown_at(&mut h, &rs, at);
    let columns = h.state().state.proxy.as_ref().unwrap().columns;
    assert_eq!(columns, [open.columns[1], open.columns[0]]);
    let why = must_fail(
        "the window's picture with its columns swapped, against step 1",
        within_1_lsb(&image, &vp, &want),
    );
    eprintln!("the app's columns swapped, step 1: {why}");
    let why = must_fail(
        "the window's picture with its columns swapped, against the rung",
        at_floor(&image, &vp, &full, RUNG6_FLOOR),
    );
    eprintln!("the app's columns swapped, step 2: {why}");
    assert_eq!(codes(&frame, columns)[0], Ok(CornerCode::of(1, 7)));
    finish(h);
}

/// W2 (M3 plan 15, D68, D71): the proxy toggle reopens at the same time
/// and edits nothing. Part 1: `insv_lrv()`'s master playing its LRV from
/// master frame 12; View ▸ "Proxies (LRV)" turned off reopens the master
/// at the clock the switch read, within one master frame, playing, with
/// the project, its history's cursor, its dirty flag and the drawn view
/// as they were, the rig at the master's 384 and no proxy; the Settings
/// window's "Play the LRV when present" turned on does the same back to
/// the LRV, the rig at 192. Part 2: with proxies off, a decoder's
/// fallback offers the LRV, and its button plays it. Part 3: on
/// `insv_small()`, which has no LRV beside it, the toggle turned on says
/// so; with that notice taken down, another setting's change in the
/// Settings window says nothing, and the proxies row's does. Part 4: an
/// LRV paired by name only (`name_only_lrv()`) is said as such, and the
/// master plays.
///
/// Controls: part 1, an ordinary open of the master at the same moment
/// fails the same check; part 2, the fallback on `insv_small()` gives
/// the words it always gave, with no button; part 3, `insv_lrv()`
/// toggled the same way says nothing, and the check that nothing was
/// said, run after the proxies row's toggle, fails; part 4, the verified
/// LRV says nothing and plays, as the test's first open shows.
#[test]
fn the_proxy_toggle_reopens_at_the_same_time_and_edits_nothing() {
    let _t = timed("the_proxy_toggle_reopens_at_the_same_time_and_edits_nothing");
    let files = common::insv_lrv();
    let (master, lrv) = (files.master.as_path(), files.lrv.as_deref().unwrap());
    let lrv_name = "LRV_20250101_120000_01_002.lrv";
    let name_only = &common::name_only_lrv().master;
    let small = common::insv_small();
    let at12 = FrameRate::FPS_29_97.frame_to_time(12).unwrap();
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, master);
    common::until_proxied(&mut h);
    // Part 4's control: the verified LRV says nothing, and plays.
    none_missing(&h.state().state).unwrap();

    // Part 1: View ▸ Proxies (LRV) off, playing from frame 12.
    view_menu(&mut h);
    playing_from(&mut h, at12);
    let kept = keep(&h.state().state);
    seeked_again(&mut h, at12);
    h.get_by_label(PROXIES).click();
    let at = switched(&mut h, false);
    reopened(&mut h, &Kept { at, ..kept }, master, [384, 384], false).unwrap();
    // The Settings window's row on.
    open_settings(&mut h);
    playing_from(&mut h, at12);
    let kept = keep(&h.state().state);
    seeked_again(&mut h, at12);
    h.get_by_label(PLAY_ROW).click();
    let at = switched(&mut h, true);
    // The window's change applied every setting to the player, the
    // decoder too: the harness's say software (`common::settings`), so
    // no machine's hardware decoder raises notices that move the viewer.
    let decoder = h.state().state.player.as_ref().map(|p| p.config().decoder);
    assert_eq!(decoder, Some(DecoderPreference::Software));
    reopened(&mut h, &Kept { at, ..kept.clone() }, lrv, [192, 192], true).unwrap();
    close_settings(&mut h);
    // Control: an ordinary open of the master at the same moment.
    playing_from(&mut h, at12);
    let kept = keep(&h.state().state);
    let at = {
        let s = &mut h.state_mut().state;
        let at = s.clock_info().0;
        s.open(master.to_path_buf());
        if s.reframe.confirm.is_some() {
            s.answer_confirm(false);
        }
        at
    };
    let why = must_fail(
        "an ordinary open of the master keeps the clock and the edits",
        reopened(&mut h, &Kept { at, ..kept }, lrv, [192, 192], true),
    );
    eprintln!("an ordinary open: {why}");
    common::until_proxied(&mut h);

    // Part 2: with proxies off, a fallback offers the LRV.
    toggle(&mut h, false);
    until_master(&mut h, master);
    let fallback = fell_back(&mut h);
    let reason = FallbackReason::DeviceUnavailable("the test's device".into());
    let offer = proxy::fallback_notice(
        0,
        &HwKind::VaApi.to_string(),
        &reason.to_string(),
        Some(lrv_name),
    );
    assert_eq!(said(&fallback), said(&offer));
    assert_eq!(fallback.action, Some(NoticeAction::PlayProxy));
    h.get_by_role_and_label(Role::Button, PLAY_LRV).click();
    common::until_proxied(&mut h);
    assert_eq!(h.state().state.settings.proxies, Proxies::WhenPresent);
    // Part 3's control: the verified LRV toggled off and on says nothing.
    retain_missing(&mut h);
    toggle(&mut h, false);
    until_master(&mut h, master);
    toggle(&mut h, true);
    common::until_proxied(&mut h);
    none_missing(&h.state().state).unwrap();

    // Part 3: a master with no LRV beside it.
    open_another(&mut h, small);
    common::until_stitched(&mut h);
    until(&mut h, "the lookup's answer", |s| {
        s.proxy_found.as_ref().is_some_and(|(p, _)| p == small)
    });
    toggle(&mut h, false);
    // Part 2's control: no LRV to offer.
    let fallback = fell_back(&mut h);
    let todays = proxy::fallback_notice(0, &HwKind::VaApi.to_string(), &reason.to_string(), None);
    assert_eq!(said(&fallback), said(&todays));
    assert_eq!(fallback.action, None);
    toggle(&mut h, true);
    h.step();
    let missing = Found::Missing {
        name: lrv_name.into(),
    };
    let want = proxy::missing_notice(&missing, true).unwrap();
    assert!(want.impact.contains("isn't beside it"));
    assert_eq!(missing_said(&h.state().state), Some(said(&want)));
    // Another setting's change says nothing.
    retain_missing(&mut h);
    open_settings(&mut h);
    h.get_by_label("Shown (F3)").click();
    h.step();
    h.step();
    none_missing(&h.state().state).unwrap();
    // The proxies row's change says it again.
    retain_missing(&mut h);
    h.get_by_label(PLAY_ROW).click();
    h.step();
    h.get_by_label(PLAY_ROW).click();
    h.step();
    h.step();
    let why = must_fail(
        "nothing said after the proxies row's change",
        none_missing(&h.state().state),
    );
    eprintln!("the proxies row: {why}");
    assert_eq!(missing_said(&h.state().state), Some(said(&want)));
    close_settings(&mut h);

    // Part 4: an LRV paired by name only.
    open_another(&mut h, name_only);
    common::until_stitched(&mut h);
    until(&mut h, "the lookup's answer", |s| {
        s.proxy_found.as_ref().is_some_and(|(p, _)| p == name_only)
    });
    h.step();
    let s = &h.state().state;
    let Some((_, Found::NameOnly { name, why })) = &s.proxy_found else {
        panic!("the lookup found {:?}", s.proxy_found);
    };
    eprintln!("paired by name only: {why}");
    let notice = s.notices.get(&NoticeKind::ProxyMissing).unwrap();
    assert_eq!(notice.severity, Severity::Warning);
    assert!(
        notice.impact.contains("isn't verified as its copy"),
        "{}",
        notice.impact
    );
    assert_eq!(name, lrv_name);
    assert!(!s.proxy_open() && s.stitched());
    finish(h);
}

/// W3 (M3 plan 15's time map, D71): under the proxy, steps, marks and the
/// media are the master's. `insv_lrv_5994()`'s master, 13 frames at
/// 59.94 beside its LRV of 7 at 29.97, until its LRV plays, paused at 0:
/// a step lands on master frame 1, showing LRV frame 0, and another on 2,
/// showing LRV frame 1; at frame 3, I and O put in and out on master
/// frames 3 and 4, a marker goes on frame 3's time, and the transport
/// reads #3; the duration and End are the master's (13 frames, the last
/// 12); played from 0, play stops at the master's end, the last instant
/// before frame 13's time, though the LRV runs a master frame longer,
/// since the trim clamps the span (the LRV's own end would stop it on
/// its last frame, master frame 12's time); and the project's media is
/// the master's, 384² at 59.94. A pass's snapshot reads the running
/// clock before the pass's present clamps it to the span, so the most
/// the passes read is printed, not held: beside the binary's other
/// tests it ran up to 54 ms past the end.
///
/// Pressed after control (a), Estimate distance, which decodes the
/// master's own frames (`fine_tune::estimate_distance`), hands its
/// worker the doc's rig at the master's 384² sides, as the doc's source
/// builds it on the test's side, and not the viewer's at the LRV halves'
/// 192: the viewer's rig given the same check must fail.
///
/// Controls: (a) `Controls::proxy_times_by_lrv`: a step moves two master
/// frames, in and out land on the LRV's frames and the duration is the
/// LRV's; (b) `Controls::make_from_the_proxy` and the master opened again
/// in this window: once the LRV plays and twice as many further steps as
/// the first open's making took, there is no project, so the media check
/// fails: the switch came before the making read the master's info, and
/// the making waits at its path check while the player holds the LRV.
#[test]
fn the_proxys_steps_marks_and_media_are_the_masters() {
    let _t = timed("the_proxys_steps_marks_and_media_are_the_masters");
    let files = common::insv_lrv_5994();
    let master = files.master.as_path();
    let rate = FrameRate::FPS_59_94;
    let t = |n: i64| rate.frame_to_time(n).unwrap();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, master);
    // The open is the window's first pass, and the harness's build runs
    // more, so the making's steps are the context's passes.
    while h.state().state.reframe.doc.is_none() {
        h.step();
        assert!(h.ctx.cumulative_pass_nr() < 2000, "no project");
        common::pace(Duration::from_millis(5));
    }
    let making = h.ctx.cumulative_pass_nr();
    eprintln!("the master's making took {making} steps from its open");
    common::until_proxied(&mut h);
    common::until_shown(&mut h, &rs);
    let s = &h.state().state;
    assert!(!s.snapshot.want_play, "paused");
    assert_eq!(s.clock_info().0, Time::ZERO);
    let lrv = s.proxy.as_ref().unwrap().lrv.clone();
    assert_eq!(lrv.frames, LrvFrames { r: 2, count: 7 });

    // Two steps, each one master frame.
    step_by(&mut h, &rs, 1);
    lands(&h.state().state, t(1), 1, 0).unwrap();
    step_by(&mut h, &rs, 1);
    lands(&h.state().state, t(2), 2, 1).unwrap();
    // In, out and a marker at frame 3.
    seek_to(&mut h, &rs, t(3));
    h.key_press(Key::I);
    h.step();
    h.key_press(Key::O);
    h.step();
    in_out(&h.state().state, (t(3), t(4))).unwrap();
    h.key_press(Key::M);
    h.step();
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    assert_eq!(doc.clip().markers.last().map(|m| m.at), Some(t(3)));
    let _ = h.get_by_label("#3");
    // The duration and End, the master's.
    master_duration(&h.state().state, t(13)).unwrap();
    h.key_press(Key::End);
    h.step();
    until_settled(&mut h, &rs);
    let s = &h.state().state;
    assert_eq!(frame_number(s.clock_info().0, s.clock_info().1), Some(12));
    let _ = h.get_by_label("#12");
    // Played from 0 to the end of the trim, the master's.
    for _ in 0..3 {
        undo(&mut h);
    }
    in_out(&h.state().state, (Time::ZERO, t(13))).unwrap();
    seek_to(&mut h, &rs, Time::ZERO);
    h.state_mut().state.toggle_play();
    let mut last = Time::ZERO;
    let start = Instant::now();
    loop {
        h.step();
        let s = &h.state().state;
        last = last.max(s.clock_info().0).max(s.snapshot.clock);
        if !s.snapshot.want_play && last > Time::ZERO {
            break;
        }
        assert!(start.elapsed() < WAIT, "play never stopped");
        common::pace(Duration::from_millis(5));
    }
    let stopped = h.state().state.clock_info().0;
    eprintln!(
        "played to {stopped:?}, the passes reading at most {last:?}, the master's end {:?}",
        t(13)
    );
    assert!(
        stopped > t(12) && stopped < t(13),
        "play stopped at {stopped:?}, not at the master's end"
    );
    masters_media(&h.state().state, master, t(13)).unwrap();

    // Control (a): the LRV's own grid.
    h.state_mut().state.controls.proxy_times_by_lrv = true;
    seek_to(&mut h, &rs, Time::ZERO);
    step_by(&mut h, &rs, 1);
    let why = must_fail(
        "a step on the LRV's grid lands on master frame 1",
        lands(&h.state().state, t(1), 1, 0),
    );
    eprintln!("a step on the LRV's grid: {why}");
    seek_to(&mut h, &rs, t(3));
    h.key_press(Key::I);
    h.step();
    h.key_press(Key::O);
    h.step();
    let why = must_fail(
        "in and out on the LRV's grid on master frames 3 and 4",
        in_out(&h.state().state, (t(3), t(4))),
    );
    eprintln!("in and out on the LRV's grid: {why}");
    let why = must_fail(
        "the LRV's duration the master's",
        master_duration(&h.state().state, t(13)),
    );
    eprintln!("the LRV's duration: {why}");
    undo(&mut h);
    undo(&mut h);
    h.state_mut().state.controls.proxy_times_by_lrv = false;

    // Estimate distance pressed under the proxy: it decodes the master,
    // so its worker takes the doc's rig at the master's sides, which the
    // doc's source builds on the test's side, and not the viewer's, at
    // the LRV halves'.
    let doc = h.state().state.reframe.doc.as_ref().unwrap();
    let want = doc.camera().unwrap().rig([384, 384]).unwrap();
    let viewers = doc.rig.unwrap().0;
    assert_eq!(sides(&viewers), [192, 192], "the viewer's rig");
    tab(&mut h, "Stitch");
    pane_click(&mut h, ESTIMATE_DISTANCE);
    until(&mut h, "Estimate distance under way", |s| {
        estimate_rig(s).is_some()
    });
    let handed = estimate_rig(&h.state().state).unwrap();
    eprintln!(
        "Estimate distance's rig: sides {:?}, the viewer's {:?}",
        sides(&handed),
        sides(&viewers)
    );
    the_masters_rig(&handed, &want).unwrap_or_else(|e| panic!("Estimate distance's rig: {e}"));
    let why = must_fail(
        "the viewer's rig, at the LRV halves' sides, taken for the master's",
        the_masters_rig(&viewers, &want),
    );
    eprintln!("the viewer's rig handed to the estimate: {why}");
    let running = h.query_by_role_and_label(Role::Button, CANCEL).is_some();
    if running {
        pane_click(&mut h, CANCEL);
    }
    until(&mut h, "the estimate gone", |s| {
        estimate_decoded(s).is_none()
    });
    eprintln!(
        "the estimate {}",
        if running { "cancelled" } else { "had answered" }
    );

    // Control (b): the switch before the making read the master.
    h.state_mut().state.controls.make_from_the_proxy = true;
    open_another(&mut h, master);
    common::until_proxied(&mut h);
    for _ in 0..2 * making {
        h.step();
        common::pace(Duration::from_millis(5));
    }
    let why = must_fail(
        "the master's media made with the switch before the making",
        masters_media(&h.state().state, master, t(13)),
    );
    eprintln!("the switch before the making: {why}");
    finish(h);
}

/// W1's master's making, in the steps it printed from its open in three
/// runs alone, the window's first pass among them: W5 steps as many past
/// a lone LRV's first picture, by when a master's project is made.
const MAKING_STEPS: u64 = 6;

/// W5 (M3 plan 15, D80; app map 2.11): an LRV opened alone is shown flat
/// and offers its master. `insv_lrv()`'s LRV opened by itself, beside its
/// master: once a picture shows and [`MAKING_STEPS`] further steps, no
/// project is made, the view is raw (its two halves side by side, flat),
/// and the Lenses notice, headed as an LRV ([`LRV_HEAD`], not the raw
/// file's head), says [`LENSES_PROXY`] with the button [`OPEN_MASTER`];
/// the button opens the master, whose project is made and whose LRV then
/// plays in its place.
///
/// Controls: (a) the master opened directly in this window has a project
/// by the same wait, so the no-project check fails; (b) `lone_lrv()`, an
/// LRV with no master beside it, gives the notice with
/// [`proxy::LONE_NO_MASTER`], under the same head, and no button, so the
/// offer's check fails.
#[test]
fn an_lrv_opened_alone_is_flat_and_offers_its_master() {
    let _t = timed("an_lrv_opened_alone_is_flat_and_offers_its_master");
    let files = common::insv_lrv();
    let (master, lrv) = (files.master.as_path(), files.lrv.as_deref().unwrap());
    let lone = common::lone_lrv();
    let gpu = common::gpu();
    let (rs, mut h) = window(&gpu, lrv);
    until_alone(&mut h, &rs, lrv);
    no_project(&h.state().state).unwrap();
    assert!(h.state().state.raw_view(), "the LRV shown flat");
    offers_master(&h).unwrap();
    // The button opens the master, and its LRV plays in its place.
    h.get_by_label(OPEN_MASTER).click();
    h.step();
    until(&mut h, "the master's open", |s| {
        s.snapshot.path.as_deref() == Some(master)
    });
    common::until_project(&mut h);
    common::until_proxied(&mut h);
    assert_eq!(h.state().state.player_file(), Some(master));

    // Control (a): the master opened directly makes its project.
    open_another(&mut h, master);
    until_alone(&mut h, &rs, master);
    let why = must_fail(
        "the master opened directly makes no project",
        no_project(&h.state().state),
    );
    eprintln!("the master opened directly: {why}");

    // Control (b): an LRV with no master beside it.
    open_another(&mut h, lone);
    until_alone(&mut h, &rs, lone);
    no_project(&h.state().state).unwrap();
    let n = h.state().state.notices.get(&NoticeKind::Lenses).cloned();
    let n = n.expect("the lone LRV's Lenses notice");
    assert_eq!(n.what, LRV_HEAD);
    assert_eq!(
        n.impact,
        format!("{LENSES_PROXY}; {}", proxy::LONE_NO_MASTER)
    );
    let why = must_fail("an LRV with no master offers it", offers_master(&h));
    eprintln!("an LRV with no master: {why}");
    finish(h);
}

/// A master whose lenses don't lock isn't switched to its LRV (M3 plan
/// 13.2 and 13.5; plan 15, D71): `insv_lrv_stss()`'s master, its lens
/// 1's keyframes on other frames than lens 0's, beside an LRV verified
/// as its copy and fit, opened with proxies on until the lookup has
/// verified its LRV, its lock has answered and its project is made, and
/// [`MAKING_STEPS`] further steps: no proxy is in force, the player
/// holds the master with its lock refused on "stss", the LockRefused
/// notice is up, the view is raw (its lenses, not stitched), and the
/// export window shows the export's refusal of the pair in its words for
/// "stss" with Start off. With proxies then off, a decoder's fallback
/// offers no LRV, and lens 1's notice offering it, as one raised while
/// the lock was pending says it, is said again with no offer and no
/// button a step later: no "Play the LRV" is left up that a press would
/// leave playing nothing (the fix round's review of L1's fix).
///
/// Controls: `insv_lrv()`'s master, whose lenses lock, opened in the same
/// window with proxies off: its fallback offers the LRV and lens 1's
/// offer stands a step later, so the check that neither offers fails;
/// then, proxies on, it plays its LRV, and the check that it is shown as
/// its lenses and the export window's refusal both fail.
#[test]
fn a_master_whose_lenses_dont_lock_stays_its_lenses() {
    let _t = timed("a_master_whose_lenses_dont_lock_stays_its_lenses");
    let refused = common::insv_lrv_stss();
    let master = refused.master.as_path();
    let lrv = refused.lrv.as_deref().unwrap();
    let files = common::insv_lrv();
    let gpu = common::gpu();
    let (_rs, mut h) = window(&gpu, master);
    let what = "its LRV verified, its lock answered and its project made";
    until(&mut h, what, |s| {
        let verified = matches!(
            &s.proxy_found,
            Some((p, Found::Verified(l))) if p == master && l.path == lrv
        );
        let answered = s
            .snapshot
            .lock
            .is_some_and(|l| l.status != LockStatus::Pending);
        verified && answered && s.reframe.doc.is_some()
    });
    for _ in 0..MAKING_STEPS {
        h.step();
        common::pace(Duration::from_millis(5));
    }
    as_its_lenses(&h.state().state, master, "stss").unwrap();
    let words = Refusal::LensesDontLock { field: "stss" }.message(master);
    export_refuses(&mut h, &words).unwrap();
    eprintln!("the export window: {words}");
    // With proxies off, no fallback offers the LRV, which a press would
    // leave playing nothing: neither one raised now, nor one raised
    // while the lock was pending, which a step takes back.
    let name = file_name(lrv);
    toggle(&mut h, false);
    let now = fell_back(&mut h);
    says_offer(&now, None).unwrap();
    let pending = fell_back_while_pending(&mut h, &name);
    says_offer(&pending, None).unwrap();
    let why = must_fail(
        "a refused lock's fallbacks offer the LRV",
        says_offer(&now, Some(&name)).or_else(|_| says_offer(&pending, Some(&name))),
    );
    eprintln!("a refused lock's fallbacks: {why}");

    // Control: a master whose lenses lock, opened with proxies off,
    // offers its LRV on a fallback and keeps an offer raised while its
    // lock was pending; turned on, it plays its LRV.
    let name = file_name(files.lrv.as_deref().unwrap());
    open_another(&mut h, &files.master);
    until_master(&mut h, &files.master);
    until(
        &mut h,
        "insv_lrv()'s LRV verified",
        |s| matches!(&s.proxy_found, Some((p, Found::Verified(_))) if *p == files.master),
    );
    let now = fell_back(&mut h);
    says_offer(&now, Some(&name)).unwrap();
    let pending = fell_back_while_pending(&mut h, &name);
    says_offer(&pending, Some(&name)).unwrap();
    let why = must_fail(
        "a lock's fallbacks offer no LRV",
        says_offer(&now, None).or_else(|_| says_offer(&pending, None)),
    );
    eprintln!("a lock's fallbacks: {why}");
    toggle(&mut h, true);
    common::until_proxied(&mut h);
    let why = must_fail(
        "insv_lrv()'s master shown as its lenses",
        as_its_lenses(&h.state().state, &files.master, "stss"),
    );
    eprintln!("a master whose lenses lock: {why}");
    let why = must_fail(
        "a master whose lenses lock: the export window's refusal",
        export_refuses(
            &mut h,
            &Refusal::LensesDontLock { field: "stss" }.message(&files.master),
        ),
    );
    eprintln!("a master whose lenses lock, the export window: {why}");
    finish(h);
}

/// An LRV the player can't decode gives way to its master (the M3.14 fix
/// round's L2 and L3; M3 plan 15, D71), the first window test to reach
/// `proxy::failed`: `insv_lrv_broken()`'s master, its LRV verified and fit
/// by the lookup (`proxy::look`, printed) though its `mdat` can't be
/// decoded, opened with proxies off, its fallback offering the LRV, and
/// paused at master frame 10; proxies then on, the switch opens the LRV,
/// its members fail before their first frame and its group refuses with
/// "open", and in that tick the window plays the master again: the
/// ProxyMissing notice says why in the player's words, the error a member
/// failed with (the test's own decoder of the LRV stops with the same
/// text), and never the field's name; the player is back on the master
/// at frame 10's clip time, stitched, two opens since the master's first
/// (the LRV's and its own); for 30 steps the proxy stays failed and no
/// open is made; and with proxies off again, a fallback offers no LRV,
/// since a press would play nothing.
///
/// Controls: the notice's check given the field's name as the reason, as
/// at f5a2a5e; the master's check given the LRV's path, and the master a
/// frame later; the steps' check given the master's first open; and the
/// offer's check given the fallback offered before the switch.
#[test]
fn an_lrv_that_cant_be_decoded_gives_way_to_the_master() {
    let _t = timed("an_lrv_that_cant_be_decoded_gives_way_to_the_master");
    let broken = common::insv_lrv_broken();
    let (master, lrv) = (broken.master.as_path(), broken.lrv.as_deref().unwrap());
    let name = file_name(lrv);
    let found = elsewhere(|| {
        let mut report = probe(master).unwrap();
        proxy::look(&mut report, master)
    });
    eprintln!("the lookup of the broken LRV: {found:?}");
    assert!(
        matches!(&found, Found::Verified(l) if l.path == lrv),
        "{found:?}"
    );
    let gpu = common::gpu();
    let off = Settings {
        proxies: Proxies::Off,
        ..common::settings()
    };
    let (_rs, mut h) = window_with(&gpu, master, off);
    until_master(&mut h, master);
    until(
        &mut h,
        "the broken LRV verified",
        |s| matches!(&s.proxy_found, Some((p, Found::Verified(_))) if p == master),
    );
    assert!(
        h.state().state.proxy.is_none(),
        "a switch before proxies on"
    );
    let before = fell_back(&mut h);
    says_offer(&before, Some(&name)).unwrap();
    let at = FrameRate::FPS_29_97.frame_to_time(10).unwrap();
    h.state_mut().state.seek(at, SeekMode::Exact);
    until(&mut h, "frame 10 shown", |s| {
        s.snapshot.state == PlayState::Paused && s.clock_info().0 == at
    });

    // Proxies on: the switch, the LRV's open, its failure and the master
    // opened again, two opens.
    let first = h.state().state.snapshot.epoch;
    toggle(&mut h, true);
    until(&mut h, "the LRV's failure", |s| {
        s.proxy.as_ref().is_some_and(|p| p.failed)
    });
    let error = decode_error(lrv, 0);
    eprintln!("the decoder's error: {error}");
    let said = missing_said(&h.state().state)
        .expect("the failed LRV's notice")
        .3;
    eprintln!("the notice: {said}");
    says_failed(&said, &name, &error).unwrap();
    let why = must_fail(
        "the field's name as the reason",
        says_failed(
            &format!("{name} couldn't be opened: open; the master plays"),
            &name,
            &error,
        ),
    );
    eprintln!("the field's name: {why}");

    // The master again, at frame 10's clip time.
    until_master(&mut h, master);
    until(&mut h, "the master's seek landed", |s| {
        s.snapshot.state == PlayState::Paused
    });
    let s = &h.state().state;
    let (path, clock, epoch) = (s.snapshot.path.clone(), s.clock_info().0, s.snapshot.epoch);
    on_master_at(path.as_deref(), clock, master, at).unwrap();
    let why = must_fail("the LRV's path", on_master_at(Some(lrv), clock, master, at));
    eprintln!("the LRV's path: {why}");
    let later = at.checked_add(one_frame()).unwrap();
    let why = must_fail(
        "a frame later",
        on_master_at(path.as_deref(), later, master, at),
    );
    eprintln!("a frame later: {why}");
    assert_eq!(epoch, first + 2, "the LRV's open and the master's since");
    let why = must_fail(
        "the steps checked against the master's first open",
        stays_failed(&mut h, first, 1),
    );
    eprintln!("the master's first open: {why}");
    stays_failed(&mut h, epoch, 30).unwrap();

    // Proxies off again: no offer, since a press would play nothing.
    toggle(&mut h, false);
    let after = fell_back(&mut h);
    says_offer(&after, None).unwrap();
    let why = must_fail(
        "the fallback before the switch offers no LRV",
        says_offer(&before, None),
    );
    eprintln!("the fallback before the switch: {why}");
    finish(h);
}

/// The lookup (M3 plan 15, D71, D80), on the binary's own fixtures and
/// with no window: an LRV that isn't beside its master, one paired by
/// name only, two verified but unfit (one's master at 89.91, 3 × its
/// 29.97; the other's of 30 frames beside a master whose lens 1 holds
/// 29, the fewer of its lenses' as M3.15's `read_master` takes them, a
/// row that rules out lens 0's count alone, the fewer itself held by
/// media's `a_masters_frames_are_its_fewer_lenses`; each in `fit`'s
/// words), two verified (at r 1 and r 2), an LRV beside
/// its master and one alone, each with the words `missing_notice` gives
/// it toggled.
///
/// Controls: test-side looks that take an LRV paired by name only as
/// verified, and the unfit one as playing in its master's place, must
/// each fail the table.
#[test]
fn look_finds_missing_name_only_unfit_and_verified() {
    let _t = timed("look_finds_missing_name_only_unfit_and_verified");
    let files = common::insv_lrv();
    let (master, lrv) = (files.master.clone(), files.lrv.clone().unwrap());
    let fast = common::insv_lrv_5994();
    let name_only = common::name_only_lrv();
    let unfit = common::insv_lrv_unfit();
    let short = common::insv_lrv_lens_short();
    let lone = common::lone_lrv();
    let small = common::insv_small();
    let lrv_name = "LRV_20250101_120000_01_002.lrv";
    let why = {
        let report = probe(&name_only.master).unwrap();
        let other = name_only.lrv.as_deref().unwrap();
        verify_companion(
            &report,
            &name_only.master,
            spherecut_media::Source::path(other),
        )
        .why
        .expect("why the LRV isn't verified")
    };
    eprintln!("verify_companion of the name-only LRV: {why}");
    let rows = vec![
        (
            small.to_path_buf(),
            Found::Missing {
                name: lrv_name.into(),
            },
        ),
        (
            name_only.master.clone(),
            Found::NameOnly {
                name: lrv_name.into(),
                why,
            },
        ),
        (
            unfit.master.clone(),
            Found::Unfit {
                name: lrv_name.into(),
                why: "its rate, 29.97 fps, isn't the master's 89.91 fps over 1, 2 or 4".into(),
            },
        ),
        (
            short.master.clone(),
            Found::Unfit {
                name: lrv_name.into(),
                why: "it holds 30 frames, where the master's 29 at r 1 make 29".into(),
            },
        ),
        (
            master.clone(),
            Found::Verified(proxy::Lrv {
                path: lrv.clone(),
                stream: 0,
                side: 192,
                rate: FrameRate::FPS_29_97,
                frames: LrvFrames { r: 1, count: 30 },
                offset: Time::ZERO,
            }),
        ),
        (
            fast.master.clone(),
            Found::Verified(proxy::Lrv {
                path: fast.lrv.clone().unwrap(),
                stream: 0,
                side: 192,
                rate: FrameRate::FPS_29_97,
                frames: LrvFrames { r: 2, count: 7 },
                offset: Time::ZERO,
            }),
        ),
        (
            lrv.clone(),
            Found::Lone {
                master: master.clone(),
                verified: true,
            },
        ),
        (
            lone.to_path_buf(),
            Found::Lone {
                master: lone.with_file_name("VID_20250101_120000_00_002.insv"),
                verified: false,
            },
        ),
    ];
    finds(&proxy::look, &rows).unwrap();
    // The verified master's report gains its companion, verified.
    let mut report = probe(&master).unwrap();
    proxy::look(&mut report, &master);
    let companion = report.camera_file.companion.as_ref().unwrap();
    assert!(companion.verified, "{companion:?}");
    assert_eq!(companion.path, lrv);
    // Each Found's words, toggled.
    for (path, found) in &rows {
        let n = proxy::missing_notice(found, true);
        eprintln!(
            "{}: {}",
            path.file_name().unwrap().to_string_lossy(),
            n.as_ref().map_or("nothing said", |n| n.impact.as_str())
        );
    }

    // Control: a look that skips the verified check.
    let trusting = |report: &mut ProbeReport, path: &Path| match proxy::look(report, path) {
        Found::NameOnly { .. } => trusted(path),
        found => found,
    };
    let why = must_fail(
        "a look that takes an LRV paired by name only as verified",
        finds(&trusting, &rows),
    );
    eprintln!("the verified check skipped: {why}");

    // Control: a look that skips the fit.
    let unfitted = |report: &mut ProbeReport, path: &Path| match proxy::look(report, path) {
        Found::Unfit { .. } => trusted(path),
        found => found,
    };
    let why = must_fail(
        "a look that takes an unfit LRV as playing in its master's place",
        finds(&unfitted, &rows),
    );
    eprintln!("the fit skipped: {why}");
}

// The tests' own helpers.

/// `f` run off the window's thread, as another program would: a file's
/// read waits through `may_block`, which panics on the marked thread.
fn elsewhere<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| s.spawn(f).join().unwrap())
}

/// A window on FfmpegBackend with `path` opened through the app's parts,
/// as the command line opens it, on a thread now marked as the UI's.
fn window(gpu: &spherecut_render::Gpu, path: &Path) -> (egui_wgpu::RenderState, H) {
    window_with(gpu, path, common::settings())
}

/// [`window`] started with `settings`, as a stored settings file starts
/// it: proxies off from the first tick, so no switch is made before the
/// test asks for one.
fn window_with(
    gpu: &spherecut_render::Gpu,
    path: &Path,
    settings: Settings,
) -> (egui_wgpu::RenderState, H) {
    let rs = common::render_state(gpu);
    let backend: Arc<dyn MediaBackend> = Arc::new(FfmpegBackend::new());
    let mut parts = common::parts(gpu, backend);
    parts.open = vec![path.to_path_buf()];
    parts.settings = settings;
    mark_ui_thread_with(OnBlock::Panic);
    let h = common::harness(SpherecutApp::new(parts), &rs, [960.0, 600.0], 1.0);
    (rs, h)
}

/// The harness dropped on the marked thread, as eframe drops the app,
/// and the mark taken off.
fn finish(h: H) {
    drop(h);
    unmark_ui_thread();
}

/// `path` opened in the window as File ▸ Open opens it, its unsaved
/// changes let go, until the player holds it.
fn open_another(h: &mut H, path: &Path) {
    let s = &mut h.state_mut().state;
    s.open(path.to_path_buf());
    if s.reframe.confirm.is_some() {
        s.answer_confirm(false);
    }
    until(h, "the file's open", |s| {
        s.snapshot.path.as_deref() == Some(path)
    });
}

/// Step until `done` holds of the app's state, or fail.
fn until(h: &mut H, what: &str, done: impl Fn(&AppState) -> bool) {
    common::step_until(h, WAIT, what, |a| done(&a.state));
}

/// Step until `done` holds of the app's state, or say what didn't.
fn wait(h: &mut H, what: &str, done: impl Fn(&AppState) -> bool) -> Result<(), String> {
    let start = Instant::now();
    loop {
        h.step();
        if done(&h.state().state) {
            return Ok(());
        }
        if start.elapsed() >= WAIT {
            return Err(format!("{what}: not within {WAIT:?}"));
        }
        common::pace(Duration::from_millis(5));
    }
}

/// The open project's sequence set to export `output` in `codec` at
/// High quality through the software encoder, without audio, as
/// export's rung 4 cells export: two undo steps through `AppState::edit`.
fn set_cell(h: &mut H, output: Output, codec: Codec) {
    common::set_output(h, output);
    let s = &mut h.state_mut().state;
    let sequence = s.reframe.doc.as_ref().unwrap().project.the_sequence().id;
    let export = ExportSettings {
        codec,
        quality: Quality::High,
        encoder: EncoderChoice::Software,
        audio: AudioChoice::None,
        motion_blur: false,
    };
    assert!(s.edit("Export", &[Edit::SetExport { sequence, export }]));
    h.step();
}

/// An export of the open project's trim to `out` from the window
/// (`AppState::export_span`), waited on to its end and done; the project
/// it exported.
fn window_export(h: &mut H, out: &Path) -> Project {
    let s = &mut h.state_mut().state;
    let project = s.reframe.doc.as_ref().unwrap().project.clone();
    s.export.last = None;
    s.export.device_used = None;
    s.export_span(out.to_path_buf(), None, true);
    assert!(s.export.running());
    until(h, "the export's end", |s| !s.export.running());
    let s = &h.state().state;
    match &s.export.last {
        Some(Ok(r)) => assert_eq!(r.output, out),
        other => panic!("the export didn't finish: {other:?}"),
    }
    assert!(out.exists());
    project
}

/// The viewer's rect in the rendered image, as `prepare` rounds it
/// (tests/viewer.rs's helper).
fn viewport(h: &H, w: u32, ht: u32) -> ViewportInPixels {
    let rect = h
        .state()
        .state
        .viewer_rect
        .expect("the viewer was laid out");
    ViewportInPixels::from_points(&rect, h.ctx.pixels_per_point(), [w, ht])
}

/// `image`'s pixel at `(x, y)`, RGB.
fn px(image: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = image.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}

/// An 8-bit still's pixel at `(x, y)`.
fn still_px(still: &Image, x: u32, y: u32) -> [u8; 3] {
    let Pixels::Rgb8(v) = &still.pixels else {
        panic!("an 8-bit still")
    };
    let j = ((y * still.width + x) * 3) as usize;
    [v[j], v[j + 1], v[j + 2]]
}

/// Whether two pixels are within 1 LSB in every channel.
fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    (0..3).all(|c| a[c].abs_diff(b[c]) <= 1)
}

/// Whether the window's `image` at `vp` is within 1 LSB of `want`, an
/// 8-bit still of the viewport's size, in every channel of every pixel.
fn within_1_lsb(image: &RgbaImage, vp: &ViewportInPixels, want: &Image) -> Result<(), String> {
    let (w, ht) = (want.width, want.height);
    if (w, ht) != (vp.width_px as u32, vp.height_px as u32) {
        return Err(format!(
            "a {w}x{ht} still for a {}x{} viewer",
            vp.width_px, vp.height_px
        ));
    }
    let (x0, y0) = (vp.left_px as u32, vp.top_px as u32);
    let mut off = 0usize;
    let mut first = None;
    for y in 0..ht {
        for x in 0..w {
            let (got, want) = (px(image, x0 + x, y0 + y), still_px(want, x, y));
            if !near(got, want) {
                off += 1;
                first.get_or_insert((x, y, got, want));
            }
        }
    }
    match first {
        None => Ok(()),
        Some(f) => Err(format!(
            "{off} of {w}x{ht} pixels more than 1 LSB off, the first {f:?}"
        )),
    }
}

/// The window's `image` at `vp` against `want`, an 8-bit still of the
/// viewport's size: their BT.709 luma's PSNR and SSIM (render's
/// `compare`), each held to `floor`, PSNR then SSIM. The two numbers, or
/// what misses.
fn at_floor(
    image: &RgbaImage,
    vp: &ViewportInPixels,
    want: &Image,
    floor: (f64, f64),
) -> Result<(f64, f64), String> {
    let (w, ht) = (want.width, want.height);
    if (w, ht) != (vp.width_px as u32, vp.height_px as u32) {
        return Err(format!(
            "a {w}x{ht} still for a {}x{} viewer",
            vp.width_px, vp.height_px
        ));
    }
    let (x0, y0) = (vp.left_px as u32, vp.top_px as u32);
    let luma = |[r, g, b]: [u8; 3]| {
        (0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)) / 255.0
    };
    let mut got = Vec::with_capacity((w * ht) as usize);
    let mut still = Vec::with_capacity((w * ht) as usize);
    for y in 0..ht {
        for x in 0..w {
            got.push(luma(px(image, x0 + x, y0 + y)));
            still.push(luma(still_px(want, x, y)));
        }
    }
    let plane = |data| Plane {
        width: w as usize,
        height: ht as usize,
        data,
    };
    let (a, b) = (plane(&got), plane(&still));
    let psnr = psnr_plane(a, b).map_err(|e| e.0)?;
    let ssim = ssim_plane(a, b).map_err(|e| e.0)?;
    if psnr < floor.0 || ssim < floor.1 {
        return Err(format!(
            "PSNR {psnr:.3} dB and SSIM {ssim:.5}, under the floor {floor:?}"
        ));
    }
    Ok((psnr, ssim))
}

/// Whether `key` is a pair's, two slots of one clip time.
fn one_clip_time(key: &DrawKey) -> Result<(), String> {
    if key.slots[0] == key.slots[1] {
        return Err(format!("one slot, {}, twice", key.slots[0]));
    }
    if key.frames[0].time != key.frames[1].time {
        return Err(format!(
            "two clip times, {:?} and {:?}",
            key.frames[0].time, key.frames[1].time
        ));
    }
    Ok(())
}

/// The window paused at `at`, the group locked, its frame there shown and
/// settled, and the pair's key drawn: the key, the window read back, and
/// the viewer's rect in it.
fn shown_at(
    h: &mut H,
    rs: &egui_wgpu::RenderState,
    at: Time,
) -> (DrawKey, RgbaImage, ViewportInPixels) {
    seek_to(h, rs, at);
    let s = &h.state().state;
    assert_eq!(
        s.snapshot.lock.map(|l| l.status),
        Some(LockStatus::Locked),
        "the group locked"
    );
    let key = common::last_drawn(rs).expect("a painted key");
    one_clip_time(&key).unwrap();
    let image = h.render().unwrap();
    let vp = viewport(h, image.width(), image.height());
    (key, image, vp)
}

/// `path`'s stream `stream`, decoded by the test's own decoder from the
/// file and read on to the frame whose time is `at`, off the window's
/// thread.
fn frame_at(path: &Path, stream: usize, at: Time) -> Arc<VideoFrame> {
    elsewhere(|| {
        let request = VideoRequest {
            stream: Some(stream),
            ..VideoRequest::default()
        };
        let mut d = FfmpegBackend::new().open_video(path, &request).unwrap();
        let stop = StopToken::never();
        loop {
            match d.next_frame(&stop).unwrap() {
                NextFrame::Frame(f) if f.time == at => return f,
                NextFrame::Frame(_) => {}
                _ => panic!("stream {stream} ended before {at:?}"),
            }
        }
    })
}

/// `path`'s two lenses' frames whose time is `at`, by track, each decoded
/// by its own decoder ([`frame_at`]).
fn lenses_at(path: &Path, source: &DualFisheye, at: Time) -> [Arc<VideoFrame>; 2] {
    source.tracks.map(|t| frame_at(path, t as usize, at))
}

/// The still renderer's picture of the pair `lenses`, by track, stitched
/// by `rig` under `gains`, through `view` at `size`, with `caps` set
/// first (M3.20; `None` draws none), off the window's thread.
#[allow(clippy::too_many_arguments)]
fn stitched(
    gpu: &spherecut_render::Gpu,
    lenses: [&dyn VideoPlanes; 2],
    rig: &Rig,
    gains: [[f64; 3]; 2],
    view: &ViewParams,
    size: (u32, u32),
    opts: StillOptions,
    caps: Option<&CapsSpec>,
) -> Image {
    elsewhere(|| {
        let frames = SourceFrames::Pair {
            lenses: lenses.map(|frame| LensFrame {
                frame,
                from: PlaneSource::Bytes,
            }),
            rig,
            gains,
        };
        let mut r = StillRenderer::new(gpu);
        r.set_caps(gpu, caps).unwrap();
        r.render_blurred(gpu, frames, std::slice::from_ref(view), size, &opts)
            .unwrap()
    })
}

/// The corner code each of `columns`, `(first column, width)` by member,
/// of the LRV's `frame` reads.
fn codes(frame: &VideoFrame, columns: [(u32, u32); 2]) -> [Result<CornerCode, String>; 2] {
    columns.map(|(x0, width)| {
        let cut = Columns::new(frame, x0, width).map_err(|e| e.to_string())?;
        let luma = Luma::of_picture(&cut).map_err(|e| format!("{e:?}"))?;
        read_corner_code(&luma).map_err(|e| format!("{e:?}"))
    })
}

/// The proxies setting set to `to` as the window holds it, the switch
/// left to the app's tick.
fn set_proxies(h: &mut H, to: Proxies) {
    let s = &mut h.state_mut().state;
    s.settings.proxies = to;
    s.apply_settings();
}

/// Step until the player holds `master` itself, its pair stitched and a
/// frame of it shown.
fn until_master(h: &mut H, master: &Path) {
    until(h, "the master stitched", |s| {
        s.snapshot.path.as_deref() == Some(master)
            && !s.proxy_open()
            && s.stitched()
            && !s.snapshot.shown.is_empty()
            && s.snapshot.shown.iter().all(Option::is_some)
    });
}

/// The View menu's proxies item.
const PROXIES: &str = "Proxies (LRV)";

/// The Settings window's proxies row.
const PLAY_ROW: &str = "Play the LRV when present";

/// View ▸ opened, unless its proxies item shows already.
fn view_menu(h: &mut H) {
    if h.query_by_label(PROXIES).is_none() {
        h.get_by_label("View").click();
        h.step();
        h.step();
    }
}

/// View ▸ "Proxies (LRV)" clicked to `on`, the switch left to the next
/// tick.
fn toggle(h: &mut H, on: bool) {
    let is = h.state().state.settings.proxies == Proxies::WhenPresent;
    assert_ne!(
        is,
        on,
        "the proxies already {}",
        if on { "on" } else { "off" }
    );
    view_menu(h);
    h.get_by_label(PROXIES).click();
    h.step();
}

/// File ▸ Settings… opened.
fn open_settings(h: &mut H) {
    if h.state().state.settings_open {
        return;
    }
    h.get_by_label("File").click();
    h.step();
    h.step();
    h.get_by_label("Settings…").click();
    h.step();
    h.step();
    assert!(h.state().state.settings_open);
}

/// The Settings window closed.
fn close_settings(h: &mut H) {
    h.state_mut().state.settings_open = false;
    h.step();
}

/// The player seeked to `at` and playing, until its clock runs: paused
/// first, and a pass for the snapshot to say so, since `toggle_play`
/// reads the pass's snapshot.
fn playing_from(h: &mut H, at: Time) {
    let s = &mut h.state_mut().state;
    if s.snapshot.want_play {
        s.toggle_play();
    }
    h.step();
    let s = &mut h.state_mut().state;
    s.seek(at, SeekMode::Exact);
    s.toggle_play();
    until(h, "the clock running", |s| {
        s.snapshot.playing && s.clock_info().0 >= at
    });
}

/// The player, playing, seeked to `at` again, so that the switch a click
/// makes in the next passes reads a clock near `at` however long the
/// passes since `playing_from` took: the clip is a second long, and a
/// pass beside the binary's other tests takes a quarter of one.
fn seeked_again(h: &mut H, at: Time) {
    assert!(h.state().state.snapshot.want_play, "playing");
    h.state_mut().state.seek(at, SeekMode::Exact);
}

/// What a reopen keeps: the clock, in master clip time, the project, its
/// history's cursor, whether it is dirty, and the view drawn; with the
/// viewer's rectangle and the notices shown, for a mismatch's message
/// (the view's output frame is drawn in the viewer's pixels).
#[derive(Clone)]
struct Kept {
    at: Time,
    project: Project,
    cursor: usize,
    dirty: bool,
    view: ViewParams,
    layout: String,
}

/// What `s` holds now that a reopen keeps.
fn keep(s: &AppState) -> Kept {
    let doc = s.reframe.doc.as_ref().unwrap();
    Kept {
        at: s.clock_info().0,
        project: doc.project.clone(),
        cursor: doc.history.cursor(),
        dirty: doc.dirty(),
        view: s.shown.as_ref().unwrap().view,
        layout: layout(s),
    }
}

/// The viewer's rectangle and the notices shown, in words.
fn layout(s: &AppState) -> String {
    let notices: Vec<String> = s
        .notices
        .shown()
        .iter()
        .map(|n| format!("{:?}: {}", n.kind, n.what))
        .collect();
    format!(
        "the viewer {:?}, settings open {}, notices {notices:?}",
        s.viewer_rect, s.settings_open
    )
}

/// Step until the switch to the proxy (`proxied`) or back to the master
/// is made, and the clock the switch read: the snapshot of the tick it
/// was made in.
fn switched(h: &mut H, proxied: bool) -> Time {
    until(h, "the switch", |s| {
        s.proxy.as_ref().is_some_and(|p| !p.failed) == proxied
    });
    h.state().state.snapshot.clock
}

/// One master frame at 29.97.
fn one_frame() -> Time {
    FrameRate::FPS_29_97.frame_duration()
}

/// Whether the window reopened `file` as `kept` says: its first snapshot
/// at the clock kept, within one master frame; then shown stitched with
/// the project, its cursor, its dirty flag and the view as kept, the rig
/// at `sides`, the proxy in force as `proxied` says, and the clock
/// moving.
fn reopened(
    h: &mut H,
    kept: &Kept,
    file: &Path,
    sides: [u32; 2],
    proxied: bool,
) -> Result<(), String> {
    wait(h, "the reopen", |s| {
        s.snapshot.path.as_deref() == Some(file)
    })?;
    let first = h.state().state.clock_info().0;
    let off = if first > kept.at {
        first.checked_sub(kept.at)
    } else {
        kept.at.checked_sub(first)
    }
    .unwrap();
    eprintln!(
        "reopened {} at {:.4} s, the switch at {:.4} s",
        file.file_name().unwrap().to_string_lossy(),
        first.to_secs_f64(),
        kept.at.to_secs_f64()
    );
    if off > one_frame() {
        return Err(format!(
            "reopened at {:.4} s, {:.4} s from the switch's {:.4} s",
            first.to_secs_f64(),
            off.to_secs_f64(),
            kept.at.to_secs_f64()
        ));
    }
    wait(h, "the reopen shown stitched", |s| {
        s.stitched()
            && s.shown.is_some()
            && !s.snapshot.shown.is_empty()
            && s.snapshot.shown.iter().all(Option::is_some)
    })?;
    let s = &h.state().state;
    let doc = s.reframe.doc.as_ref().ok_or("no project")?;
    if doc.project != kept.project {
        return Err("the project changed".into());
    }
    if (doc.history.cursor(), doc.dirty()) != (kept.cursor, kept.dirty) {
        return Err(format!(
            "the cursor and dirty flag are {:?}, not {:?}",
            (doc.history.cursor(), doc.dirty()),
            (kept.cursor, kept.dirty)
        ));
    }
    let view = s.shown.as_ref().map(|k| k.view);
    if view != Some(kept.view) {
        return Err(format!(
            "the view is {view:?}, not {:?}; now {}, then {}",
            kept.view,
            layout(s),
            kept.layout
        ));
    }
    let rig = doc.rig.as_ref().map(|(r, _)| r.lenses.map(|l| l.side));
    if rig != Some(sides) {
        return Err(format!("the rig's sides are {rig:?}, not {sides:?}"));
    }
    if s.proxy_open() != proxied {
        return Err(format!("proxy_open() is {}", s.proxy_open()));
    }
    wait(h, "the clock moving", |s| s.clock_info().0 > first)
}

/// A decoder's fallback on stream 0 handed to the window, as the player
/// reports one, and the notice it raised.
fn fell_back(h: &mut H) -> Notice {
    let s = &mut h.state_mut().state;
    s.notices.retain(|k| *k != NoticeKind::Fallback(0));
    s.event(PlayerEvent::FellBack {
        stream: 0,
        from: HwKind::VaApi,
        reason: fallen_for(),
    });
    h.step();
    h.state()
        .state
        .notices
        .get(&NoticeKind::Fallback(0))
        .expect("the fallback's notice")
        .clone()
}

/// The test's fallbacks' reason.
fn fallen_for() -> FallbackReason {
    FallbackReason::DeviceUnavailable("the test's device".into())
}

/// Lens 1's fallback notice offering the LRV `name`, put up as
/// `AppState::event` raises it while the lenses' lock is pending (the
/// player sends a lens's fallback at its open, before it settles the
/// lock), and the notice one step later.
fn fell_back_while_pending(h: &mut H, name: &str) -> Notice {
    let n = proxy::fallback_notice(
        1,
        &HwKind::VaApi.to_string(),
        &fallen_for().to_string(),
        Some(name),
    );
    h.state_mut().state.notices.push(n);
    h.step();
    h.state()
        .state
        .notices
        .get(&NoticeKind::Fallback(1))
        .expect("lens 1's fallback notice")
        .clone()
}

/// Whether `n`, a fallback notice of the test's reason, says what
/// [`proxy::fallback_notice`] says with `offer`: the LRV's words and its
/// button, or neither.
fn says_offer(n: &Notice, offer: Option<&str>) -> Result<(), String> {
    let NoticeKind::Fallback(stream) = n.kind else {
        return Err(format!("a {:?} notice", n.kind));
    };
    let from = HwKind::VaApi.to_string();
    let want = proxy::fallback_notice(stream, &from, &fallen_for().to_string(), offer);
    if said(n) == said(&want) {
        Ok(())
    } else {
        Err(format!("{:?}, not {:?}", said(n), said(&want)))
    }
}

/// A path's file name.
fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

/// What a notice says: its kind, severity, words and button.
fn said(n: &Notice) -> (NoticeKind, Severity, String, String, Option<NoticeAction>) {
    (
        n.kind.clone(),
        n.severity,
        n.what.clone(),
        n.impact.clone(),
        n.action,
    )
}

/// What the ProxyMissing notice up says, if one is.
fn missing_said(
    s: &AppState,
) -> Option<(NoticeKind, Severity, String, String, Option<NoticeAction>)> {
    s.notices.get(&NoticeKind::ProxyMissing).map(said)
}

/// Whether no ProxyMissing notice is up.
fn none_missing(s: &AppState) -> Result<(), String> {
    match missing_said(s) {
        None => Ok(()),
        Some(n) => Err(format!("a ProxyMissing notice: {n:?}")),
    }
}

/// The ProxyMissing notice taken down, so that the next push shows.
fn retain_missing(h: &mut H) {
    h.state_mut()
        .state
        .notices
        .retain(|k| *k != NoticeKind::ProxyMissing);
}

/// Step until the player's seek has landed and its frame is shown and
/// settled.
fn until_settled(h: &mut H, rs: &egui_wgpu::RenderState) {
    until(h, "the seek landed", |s| {
        s.snapshot.state == PlayState::Paused
            && !s.snapshot.shown.is_empty()
            && s.snapshot.shown.iter().all(Option::is_some)
    });
    common::until_shown(h, rs);
}

/// The window paused and seeked to `at`, exactly, until shown.
fn seek_to(h: &mut H, rs: &egui_wgpu::RenderState, at: Time) {
    let s = &mut h.state_mut().state;
    if s.snapshot.want_play {
        s.toggle_play();
    }
    s.seek(at, SeekMode::Exact);
    h.step();
    until_settled(h, rs);
}

/// `AppState::step` of `frames`, as Next and Prev step, until shown.
fn step_by(h: &mut H, rs: &egui_wgpu::RenderState, frames: i32) {
    h.state_mut().state.step(frames);
    h.step();
    until_settled(h, rs);
}

/// Whether the window stands at master clip time `clock`, frame `number`
/// on the clock's grid, showing LRV frame `lrv_frame`: `lrv_frame_at` of
/// the master clip time the window reads (`clock_info`), which takes the
/// LRV's lateness off itself, and the shown frame's time both.
fn lands(s: &AppState, clock: Time, number: i64, lrv_frame: u64) -> Result<(), String> {
    let lrv = &s.proxy.as_ref().ok_or("no proxy")?.lrv;
    let (at, info) = s.clock_info();
    let shown = s.snapshot.shown.first().copied().flatten().map(|f| f.time);
    let got = (
        at,
        frame_number(at, info),
        lrv_frame_at(at, lrv.rate, lrv.frames.count, lrv.offset),
        shown,
    );
    let want = (
        clock,
        Some(number),
        Some(lrv_frame),
        lrv.rate.frame_to_time(lrv_frame as i64).ok(),
    );
    if got != want {
        return Err(format!(
            "at, frame number, LRV frame and shown time {got:?}, not {want:?}"
        ));
    }
    Ok(())
}

/// Whether the clip's trim is `span`.
fn in_out(s: &AppState, span: (Time, Time)) -> Result<(), String> {
    let trim = s.reframe.doc.as_ref().ok_or("no project")?.clip().source;
    if (trim.start, trim.end) != span {
        return Err(format!(
            "in and out at {:?}, not {span:?}",
            (trim.start, trim.end)
        ));
    }
    Ok(())
}

/// Whether the window's duration is `d`, the master's.
fn master_duration(s: &AppState, d: Time) -> Result<(), String> {
    match s.duration() {
        Some(got) if got == d => Ok(()),
        got => Err(format!("the duration is {got:?}, not {d:?}")),
    }
}

/// Whether the project's media is the master's: `master` itself, 384²
/// at 59.94, lasting `d`.
fn masters_media(s: &AppState, master: &Path, d: Time) -> Result<(), String> {
    let doc = s.reframe.doc.as_ref().ok_or("no project")?;
    let m = doc.media().ok_or("no media")?;
    let got = (
        m.path.as_path(),
        m.video.width,
        m.video.height,
        m.video.rate,
        m.video.duration,
    );
    if got != (master, 384, 384, FrameRate::FPS_59_94, d) {
        return Err(format!("the media is {got:?}"));
    }
    Ok(())
}

/// Ctrl+Z, as a user undoes.
fn undo(h: &mut H) {
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.step();
}

/// Whether `look` finds each row's file as the row says, on the test's
/// own probe of it.
fn finds(
    look: &dyn Fn(&mut ProbeReport, &Path) -> Found,
    rows: &[(std::path::PathBuf, Found)],
) -> Result<(), String> {
    for (path, want) in rows {
        let mut report = probe(path).map_err(|e| e.error.to_string())?;
        let got = look(&mut report, path);
        if got != *want {
            return Err(format!(
                "{}: {got:?}, not {want:?}",
                path.file_name().unwrap().to_string_lossy()
            ));
        }
    }
    Ok(())
}

/// The LRV beside the master at `path` taken as verified and fit, its
/// picture read by the test's own probe and its frames `proxy::fit`'s at
/// 29.97 and 30 frames on both sides, with no check of its records or of
/// its rate against its master's: the controls' look.
fn trusted(path: &Path) -> Found {
    let lrv = spherecut_camera::insta360::companions(path)
        .lrv
        .expect("a master's name implies its LRV");
    let report = probe(&lrv).unwrap();
    let video = report
        .streams
        .iter()
        .find(|s| s.kind == StreamKind::Video)
        .unwrap();
    let v = video.video.as_ref().unwrap();
    let rate = FrameRate::FPS_29_97;
    let frames = proxy::fit(rate, 30, (v.width, v.height), rate, 30).unwrap();
    Found::Verified(proxy::Lrv {
        path: lrv,
        stream: video.index,
        side: v.height,
        rate,
        frames,
        offset: Time::ZERO,
    })
}

/// Step until the window's open master has its project, counting the
/// steps from its open: the context's passes, since the open is the
/// window's first pass and the harness's build runs more.
fn made(h: &mut H) -> u64 {
    while h.state().state.reframe.doc.is_none() {
        h.step();
        assert!(h.ctx.cumulative_pass_nr() < 2000, "no project");
        common::pace(Duration::from_millis(5));
    }
    h.ctx.cumulative_pass_nr()
}

/// `file`'s probe answered, a picture of it drawn, and [`MAKING_STEPS`]
/// further steps: by then a master's project is made. The picture is
/// the raw view's, flat, while the window shows one, which
/// `common::until_shown` never sees, since it waits for a projection;
/// otherwise as `until_shown` waits for it.
fn until_alone(h: &mut H, rs: &egui_wgpu::RenderState, file: &Path) {
    until(h, "the probe's answer", |s| {
        s.probed.as_ref().is_some_and(|(p, _)| p == file)
    });
    if h.state().state.raw_view() {
        common::step_until(h, WAIT, "the raw view drawn", |_| raw_drawn(rs));
    } else {
        common::until_shown(h, rs);
    }
    for _ in 0..MAKING_STEPS {
        h.step();
        common::pace(Duration::from_millis(5));
    }
}

/// Whether no project is open.
fn no_project(s: &AppState) -> Result<(), String> {
    use spherecut_core::project::Source;
    let Some(doc) = &s.reframe.doc else {
        return Ok(());
    };
    let of = doc.media().map(|m| {
        let what = match &m.source {
            Source::DualFisheye(_) => "a camera's pair",
            Source::EacPair(_) => "a camera's EAC tracks",
            Source::Equirect {} => "one equirect picture",
        };
        format!("{} as {what}", m.path.display())
    });
    Err(format!("a project is open, of {of:?}"))
}

/// The error a decoder of `path`'s stream `stream` stops with, through the
/// test's own backend off the window's thread: what a player's member
/// that fails on it reports (`PlayerError`'s message is the error's
/// text).
fn decode_error(path: &Path, stream: usize) -> String {
    elsewhere(|| {
        let request = VideoRequest {
            stream: Some(stream),
            ..VideoRequest::default()
        };
        let mut d = match FfmpegBackend::new().open_video(path, &request) {
            Ok(d) => d,
            Err(e) => return e.to_string(),
        };
        let stop = StopToken::never();
        loop {
            match d.next_frame(&stop) {
                Ok(NextFrame::Frame(_)) => {}
                Ok(_) => panic!("{} ended with no error", path.display()),
                Err(e) => return e.to_string(),
            }
        }
    })
}

/// Whether `said`, the ProxyMissing notice's words for the LRV `name`,
/// says it couldn't be opened for `error`, the member's, in its words
/// and with no lock field's name as the reason.
fn says_failed(said: &str, name: &str, error: &str) -> Result<(), String> {
    use spherecut_playback::lock::field;
    let want = format!("{name} couldn't be opened: {error}; the master plays");
    if let Some(f) = field::ALL
        .iter()
        .find(|f| said.contains(&format!(": {f};")))
    {
        return Err(format!("{said:?} gives the field {f:?} as the reason"));
    }
    if said != want {
        return Err(format!("{said:?}, not {want:?}"));
    }
    Ok(())
}

/// Whether the player holds `path`, which is `master`, at master clip
/// time `clock`, which is `at`.
fn on_master_at(path: Option<&Path>, clock: Time, master: &Path, at: Time) -> Result<(), String> {
    if path != Some(master) {
        return Err(format!("the player holds {path:?}"));
    }
    if clock != at {
        return Err(format!("at {clock:?}, not {at:?}"));
    }
    Ok(())
}

/// Whether for `steps` steps the proxy stays failed, the player holds the
/// master, and its open is `epoch`'s, with no other made.
fn stays_failed(h: &mut H, epoch: u64, steps: u32) -> Result<(), String> {
    for step in 0..steps {
        h.step();
        let s = &h.state().state;
        let failed = s.proxy.as_ref().is_some_and(|p| p.failed);
        if !failed || s.proxy_open() || s.snapshot.epoch != epoch {
            return Err(format!(
                "step {step}: failed {failed}, proxy_open {}, epoch {} not {epoch}",
                s.proxy_open(),
                s.snapshot.epoch
            ));
        }
        common::pace(Duration::from_millis(5));
    }
    Ok(())
}

/// Whether `s` shows `master` as its lenses for a lock refused on
/// `field`: no proxy in force, the player on the master with its lock
/// refused on `field`, the LockRefused notice up, and the raw view, not
/// stitched.
fn as_its_lenses(s: &AppState, master: &Path, field: &str) -> Result<(), String> {
    if let Some(p) = &s.proxy {
        return Err(format!(
            "a proxy is in force, {} (failed {})",
            p.lrv.path.display(),
            p.failed
        ));
    }
    if s.snapshot.path.as_deref() != Some(master) {
        return Err(format!("the player holds {:?}", s.snapshot.path));
    }
    match s.snapshot.lock.map(|l| l.status) {
        Some(LockStatus::Refused { field: f }) if f == field => {}
        other => return Err(format!("the lock is {other:?}, not refused on {field}")),
    }
    if s.notices.get(&NoticeKind::LockRefused).is_none() {
        return Err("no LockRefused notice".to_owned());
    }
    if !s.raw_view() || s.stitched() {
        return Err(format!(
            "raw view {}, stitched {}",
            s.raw_view(),
            s.stitched()
        ));
    }
    Ok(())
}

/// Whether the export window, opened and closed again, shows `words`
/// with Start off, and its Start, clicked while off, starts nothing, as
/// `tests/stitch.rs` asks of a refused lock.
fn export_refuses(h: &mut H, words: &str) -> Result<(), String> {
    h.key_press_modifiers(Modifiers::COMMAND, Key::E);
    h.step();
    assert!(h.state().state.export.open);
    let shown = h.query_by_label(words).is_some();
    let start = h.get_by_label("Start");
    let off = start.accesskit_node().is_disabled();
    if off {
        start.click();
        h.step();
    }
    let ran = h.state().state.export.running();
    h.get_by_label("Close").click();
    h.step();
    match (shown, off, ran) {
        (true, true, false) => Ok(()),
        _ => Err(format!(
            "the words shown {shown}, Start off {off}, ran {ran}"
        )),
    }
}

/// The head of an LRV opened alone's Lenses notice (the M3.14 fix
/// round's L16): an LRV's, not the camera's raw file's.
const LRV_HEAD: &str = "A camera's LRV: its two lenses side by side";

/// The Lenses notice of an LRV opened alone beside its verified master:
/// headed [`LRV_HEAD`], [`LENSES_PROXY`]'s words and the button
/// [`OPEN_MASTER`], shown.
fn offers_master(h: &H) -> Result<(), String> {
    let s = &h.state().state;
    let n = s
        .notices
        .get(&NoticeKind::Lenses)
        .ok_or("no Lenses notice")?;
    if n.what != LRV_HEAD {
        return Err(format!("the Lenses notice is headed {:?}", n.what));
    }
    if n.impact != LENSES_PROXY {
        return Err(format!("the Lenses notice says {:?}", n.impact));
    }
    if n.action != Some(NoticeAction::OpenMaster) {
        return Err(format!("its button is {:?}", n.action));
    }
    if h.query_by_label(OPEN_MASTER).is_none() {
        return Err(format!("no {OPEN_MASTER:?} button shows"));
    }
    Ok(())
}

/// Each track's side, by track, as `rig` was built for them.
fn sides(rig: &Rig) -> [u32; 2] {
    let mut sides = [0; 2];
    for lens in rig.lenses {
        sides[lens.track] = lens.side;
    }
    sides
}

/// Whether `rig` is `want`, the doc's source's rig at the master's 384²
/// sides.
fn the_masters_rig(rig: &Rig, want: &Rig) -> Result<(), String> {
    if sides(rig) != [384, 384] {
        return Err(format!("its sides are {:?}, not the master's", sides(rig)));
    }
    if rig != want {
        return Err("it isn't the source's rig at the master's sides".to_owned());
    }
    Ok(())
}

/// A side pane's tab brought forward by a click, and the steps until it
/// is.
fn tab(h: &mut H, title: &str) {
    h.get_by_role_and_label(Role::Button, title).click();
    let start = Instant::now();
    loop {
        h.step();
        let forward = h
            .query_by_role_and_label(Role::Button, title)
            .is_some_and(|b| b.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True));
        if forward {
            return;
        }
        assert!(start.elapsed() < WAIT, "the {title} tab not forward");
        common::pace(Duration::from_millis(5));
    }
}

/// The Stitch pane's button `label` scrolled into the pane, as
/// `tests/fine_tune.rs` brings one in, and clicked.
fn pane_click(h: &mut H, label: &str) {
    h.get_by_role_and_label(Role::Button, label).scroll_to_me();
    let start = Instant::now();
    loop {
        h.step();
        let r = h.get_by_role_and_label(Role::Button, label).rect();
        let within = h.get_by_label(PANE).rect();
        if within.expand(0.5).contains_rect(r) {
            break;
        }
        assert!(
            start.elapsed() < WAIT,
            "{label} at {r:?}, not in {within:?}"
        );
        common::pace(Duration::from_millis(5));
    }
    h.get_by_role_and_label(Role::Button, label).click();
}

/// Whether the raw view has drawn a picture in each of its columns.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's read of the renderer lock, between frames"
)]
fn raw_drawn(rs: &egui_wgpu::RenderState) -> bool {
    let r = rs.renderer.read();
    let last = r
        .callback_resources
        .get::<ViewerResources>()
        .map_or_else(Vec::new, ViewerResources::raw_last);
    !last.is_empty() && last.iter().all(Option::is_some)
}
