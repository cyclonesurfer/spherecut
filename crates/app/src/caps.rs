//! The caps in the window (M3 plan 18.3, D76): a media's patch PNGs loaded
//! as a job, never on the UI thread, and its `MediaCaps` made there too;
//! the caps followed through every edit, undo and redo, a change of
//! numbers alone updating the shown media's `MediaCaps` on the UI thread
//! with no file read; one `MediaCaps` for the shown media; and the notice
//! that names each pole whose patch can't be drawn, that pole drawn
//! uncapped. The caps come from the Inspector's Caps section
//! ([`crate::cap_controls`], whose held number stands in for the stored
//! one), agents' `set_caps` and the project file.
//!
//! The viewer, the overview and the LRV proxy draw the shown media's caps
//! through [`crate::viewer::ViewerSource`], in the projection's debug
//! mode 0 alone: Raw lenses shows the lenses as coded, and the Stitch
//! pane's Weights and Seam difference views show none (render's cap step
//! runs in `DebugMode::Off` only). Under a proxy the media is the
//! master's, so its caps are drawn over the LRV's halves with no proxy
//! code. The window's export reads its patches on the export's own
//! thread.
//!
//! A change of a pole's kind, path or fingerprint reads the PNG again on
//! a job; nothing is cached across an undo (a decoded 2048² layer with
//! its mips is about 45 MB). Until a job answers, the window draws the
//! caps it drew last if they are the same media's, and none otherwise: it
//! never draws a half-made cap.
//!
//! A patch that failed is looked at again every [`RETRY`] while the caps
//! stay as they are, on a job as any read is, so that the notice's fix,
//! the PNG put back, takes it down with no edit (the D76 review's second
//! finding). A look that finds the same failures changes nothing drawn.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use spherecut_core::project::{Cap, CapMode, Caps, MediaId, Source};
use spherecut_media::doctor::Severity;
use spherecut_render::Gpu;
use spherecut_render::caps::{CapsSpec, MediaCaps, Pole, load_patch};

use crate::app::AppState;
use crate::jobs::{Job, Poll};
use crate::notices::{Notice, NoticeKind};

/// What the notice's impact says when the job itself ended with no
/// answer.
pub const LOAD_STOPPED: &str = "the cap's load stopped";

/// How often a media's cap patch that failed is looked at again, on a job,
/// while its caps stay as they are.
pub const RETRY: Duration = Duration::from_secs(3);

/// How often a held job looks at [`CapsHold`] again.
const HOLD_LOOK: Duration = Duration::from_millis(2);

/// The tests' slow cap patch (M3 plan 13.5's rule, for the caps' PNG
/// job), set through `Controls::caps_hold`: every caps job waits at it
/// first, on its own thread, while it is shut. `ProfileHold`'s shape: two
/// atomics and no lock, since the app's clippy.toml bans the lock and the
/// condition variable's waits.
#[derive(Debug, Default)]
pub struct CapsHold {
    /// Jobs may go on.
    open: AtomicBool,
    /// How many jobs wait now.
    waiting: AtomicUsize,
}

impl CapsHold {
    /// A hold, shut.
    pub fn new() -> CapsHold {
        CapsHold::default()
    }

    /// Shut: a job that comes to it from now waits.
    pub fn close(&self) {
        self.open.store(false, Ordering::SeqCst);
    }

    /// Open: every job waiting goes on.
    pub fn release(&self) {
        self.open.store(true, Ordering::SeqCst);
    }

    /// Whether it is open.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// How many jobs wait at it now.
    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }

    /// A job's first step: counted in, a look every 2 ms until the hold
    /// is open, counted out. It calls `spherecut_core::may_block` first,
    /// so that the UI thread never waits here.
    #[expect(
        clippy::disallowed_methods,
        reason = "a caps job's test hold, on the job's thread"
    )]
    fn wait(&self) {
        spherecut_core::may_block("a caps job's test hold");
        self.waiting.fetch_add(1, Ordering::SeqCst);
        while !self.open.load(Ordering::SeqCst) {
            std::thread::sleep(HOLD_LOOK);
        }
        self.waiting.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A caps job's answer: the media's caps on the GPU, `None` when no pole
/// is left to draw, and each pole's refusal in the loader's words, by
/// pole, the nadir first; or why the GPU's caps couldn't be made.
pub(crate) type Answer = Result<Loaded, String>;

/// What a caps job made.
#[derive(Debug)]
pub(crate) struct Loaded {
    pub(crate) gpu: Option<Arc<MediaCaps>>,
    pub(crate) failed: [Option<String>; 2],
}

/// The caps drawn for a media: the value they were made of, the GPU's
/// copy (`None` when no pole is drawn), the revision the draw key holds,
/// and each pole's refusal.
#[derive(Debug)]
pub struct Drawn {
    pub media: MediaId,
    pub of: Caps,
    pub gpu: Option<Arc<MediaCaps>>,
    pub rev: u64,
    pub failed: [Option<String>; 2],
    /// When a patch that failed is looked at again: `None` when none
    /// failed, or when the job itself made nothing (whose notice's fix is
    /// to set the caps again).
    pub retry_at: Option<Instant>,
}

/// A caps job and what it was asked for: the project's `Reframe`
/// generation, the media and its caps, as they were then. Its answer is
/// taken only while the first two are the doc's now and the caps' files
/// too ([`same_files`]): numbers changed since are written over it, so
/// that a number dragged while a PNG is read asks for no second reading.
#[derive(Debug)]
pub(crate) struct Asked {
    pub(crate) generation: u64,
    pub(crate) media: MediaId,
    pub(crate) of: Caps,
    pub(crate) job: Job<Answer>,
}

/// The shown media's caps in the window: what is drawn, the job under
/// way, and the next revision, never given twice in a window's life (0 is
/// no caps). In `Reframe`, not `Doc`, because `let_go` drops the doc
/// before the jobs are kept.
#[derive(Debug)]
pub struct CapLoads {
    pub drawn: Option<Drawn>,
    pub(crate) asked: Option<Asked>,
    next_rev: u64,
    /// How many patch PNGs the caps jobs have read, for the tests that a
    /// numbers-only change reads none.
    #[doc(hidden)]
    pub reads: Arc<AtomicU64>,
}

impl Default for CapLoads {
    fn default() -> CapLoads {
        CapLoads {
            drawn: None,
            asked: None,
            next_rev: 1,
            reads: Arc::default(),
        }
    }
}

impl CapLoads {
    /// A revision not given before.
    fn rev(&mut self) -> u64 {
        let rev = self.next_rev;
        self.next_rev += 1;
        rev
    }

    /// Whether a caps job runs.
    pub fn asked(&self) -> bool {
        self.asked.is_some()
    }

    /// The project let go: nothing drawn, and the job under way's thread
    /// kept for the join at exit. The revision goes on counting.
    pub(crate) fn let_go(&mut self, threads: &mut crate::jobs::Threads) {
        self.drawn = None;
        if let Some(asked) = self.asked.take() {
            threads.keep(asked.job);
        }
    }
}

/// Whether a caps job runs: the idle window asks for a pass every 50 ms
/// while one does, so that its answer is polled. Apart from
/// `Reframe::pending`, which a test's settle waits on.
pub fn pending(s: &AppState) -> bool {
    s.reframe.cap_loads.asked()
}

/// The shown media's caps to draw and the revision the draw key holds:
/// the drawn caps when they are `media`'s, else none and 0.
pub(crate) fn of_media(s: &AppState, media: Option<MediaId>) -> (Option<Arc<MediaCaps>>, u64) {
    match (&s.reframe.cap_loads.drawn, media) {
        (Some(d), Some(m)) if d.media == m => (d.gpu.clone(), d.rev),
        _ => (None, 0),
    }
}

/// The open project's media whose equirect frames show with caps: one
/// whose source is equirect. A camera's media draws its caps through the
/// stitched pair alone, never over a lens shown flat.
pub(crate) fn equirect_media(s: &AppState) -> Option<MediaId> {
    // In a sequence, the media of the clip on screen (review finding 1).
    let media = s.picture_media()?;
    matches!(media.source, Source::Equirect {}).then_some(media.id)
}

/// The shown media's caps followed: a job's answer taken if it is still
/// the doc's, then the doc's caps looked at. The same value changes
/// nothing; numbers alone update the drawn caps' uniform here, reading no
/// file; anything else asks a job. Called by `reframe_tick` after the rig.
/// Never waits.
pub(crate) fn tick(s: &mut AppState) {
    let generation = s.reframe.generation();
    // The caps with a number being changed in the Inspector stand in for
    // the stored ones while it is held.
    // The media on screen's: in a sequence the clip on screen's, whose
    // caps load when a cut brings it (review finding 1); the Inspector's
    // preview is of the focused clip's media.
    let now = s.reframe.doc.as_ref().and_then(|d| {
        let m = s.picture_media()?;
        let preview = d
            .caps_preview
            .as_ref()
            .filter(|_| d.media().map(|f| f.id) == Some(m.id));
        Some((m.id, preview.unwrap_or(&m.caps).clone()))
    });
    poll(s, generation, now.as_ref());
    let Some((media, caps)) = now else {
        clear(s);
        return;
    };
    if caps.nadir.is_none() && caps.zenith.is_none() {
        clear(s);
        return;
    }
    let loads = &s.reframe.cap_loads;
    let same_media = loads.drawn.as_ref().is_some_and(|d| d.media == media);
    let asked_for = loads
        .asked
        .as_ref()
        .filter(|a| a.generation == generation && a.media == media)
        .map(|a| &a.of);
    let asked_these = asked_for == Some(&caps);
    let asked_now = asked_for.is_some_and(|of| same_files(of, &caps));
    if same_media && loads.drawn.as_ref().is_some_and(|d| d.of == caps) {
        // Drawn as they are: a look again at a failed patch under way is
        // kept, and one is asked when it is due.
        if asked_now {
            return;
        }
        drop_asked(s);
        if retry_left(s) == Some(Duration::ZERO) {
            ask(s, generation, media, caps);
        }
        return;
    }
    // Numbers alone: the uniform written again, no file read, and a look
    // again under way kept.
    let mut by_numbers = true;
    let loads = &mut s.reframe.cap_loads;
    if let Some(d) = loads.drawn.as_mut()
        && d.media == media
        && same_files(&d.of, &caps)
    {
        let shown = without_failed(&caps, &d.failed);
        let updated = match &d.gpu {
            Some(gpu) => gpu.update(&s.gpu, &shown).map(|()| true),
            None => Ok(false),
        };
        match updated {
            Ok(redraw) => {
                d.of = caps;
                if redraw {
                    d.rev = loads.next_rev;
                    loads.next_rev += 1;
                }
                if !asked_now {
                    drop_asked(s);
                }
                return;
            }
            Err(e) => {
                tracing::warn!(error = %e, "the caps' numbers can't be written: made again");
                by_numbers = false;
            }
        }
    }
    // One job reads these files whatever the numbers do meanwhile; where
    // they couldn't be written, only a job for these very caps will do.
    if asked_these || (asked_now && by_numbers) {
        return;
    }
    ask(s, generation, media, caps);
}

/// The job under way's answer, taken while it is the doc's.
fn poll(s: &mut AppState, generation: u64, now: Option<&(MediaId, Caps)>) {
    let Some(asked) = s.reframe.cap_loads.asked.take() else {
        return;
    };
    let loaded = match asked.job.poll() {
        Poll::Pending => {
            s.reframe.cap_loads.asked = Some(asked);
            return;
        }
        Poll::Done(answer) => answer,
        Poll::Lost => Err(LOAD_STOPPED.to_owned()),
    };
    let ours = asked.generation == generation
        && now.is_some_and(|(media, caps)| *media == asked.media && same_files(&asked.of, caps));
    if !ours {
        // Stale: dropped, and the look below asks for the caps now.
        return;
    }
    let retry_at = Instant::now() + s.controls.caps_retry.unwrap_or(RETRY);
    if let (Ok(Loaded { failed, .. }), Some(d)) = (&loaded, s.reframe.cap_loads.drawn.as_mut())
        && d.media == asked.media
        && d.of == asked.of
        && d.failed == *failed
    {
        // A look again that found what was drawn: nothing drawn anew,
        // the notice as it is, and the next look again set.
        d.retry_at = retry_at_if(failed, retry_at);
        return;
    }
    let rev = s.reframe.cap_loads.rev();
    match loaded {
        Ok(Loaded { gpu, failed }) => {
            match notice(&asked.of, &failed) {
                Some(n) => s.notices.push(n),
                None => s.notices.retain(|k| *k != NoticeKind::CapPatch),
            }
            s.reframe.cap_loads.drawn = Some(Drawn {
                media: asked.media,
                of: asked.of,
                gpu,
                rev,
                retry_at: retry_at_if(&failed, retry_at),
                failed,
            });
        }
        Err(why) => {
            s.notices.push(stopped_notice(&why));
            let failed = Pole::ALL.map(|p| p.of(&asked.of).map(|_| why.clone()));
            s.reframe.cap_loads.drawn = Some(Drawn {
                media: asked.media,
                of: asked.of,
                gpu: None,
                rev,
                failed,
                retry_at: None,
            });
        }
    }
}

/// `at` where a pole failed, else `None`.
fn retry_at_if(failed: &[Option<String>; 2], at: Instant) -> Option<Instant> {
    failed.iter().any(Option::is_some).then_some(at)
}

/// How long until the drawn caps' failed patch is looked at again, zero
/// when it is due; `None` when none is to be, or while a job runs (whose
/// passes [`pending`] asks for). The window asks for a pass then, so that
/// the look again comes with no input.
pub(crate) fn retry_left(s: &AppState) -> Option<Duration> {
    let loads = &s.reframe.cap_loads;
    if loads.asked() {
        return None;
    }
    let at = loads.drawn.as_ref()?.retry_at?;
    Some(at.saturating_duration_since(Instant::now()))
}

/// Nothing of caps drawn, the job under way let go, and the notice down.
fn clear(s: &mut AppState) {
    s.reframe.cap_loads.drawn = None;
    drop_asked(s);
    s.notices.retain(|k| *k != NoticeKind::CapPatch);
}

/// The job under way let go, its thread kept for the join at exit.
fn drop_asked(s: &mut AppState) {
    if let Some(asked) = s.reframe.cap_loads.asked.take() {
        s.reframe.keep_thread(asked.job);
    }
}

/// A job asked for `media`'s `caps`, any under way let go.
fn ask(s: &mut AppState, generation: u64, media: MediaId, caps: Caps) {
    drop_asked(s);
    let gpu = s.gpu.clone();
    let hold = s.controls.caps_hold.clone();
    let reads = s.reframe.cap_loads.reads.clone();
    let of = caps.clone();
    let job = if s.controls.caps_on_the_ui_thread {
        Job::done(load(&gpu, &of, None, &reads))
    } else {
        Job::spawn("caps load", move || {
            load(&gpu, &of, hold.as_deref(), &reads)
        })
    };
    s.reframe.cap_loads.asked = Some(Asked {
        generation,
        media,
        of: caps,
        job,
    });
}

/// A caps job's work: the hold waited at, each patch read and checked
/// against its fingerprint, a pole that fails left out, and the media's
/// caps made on `gpu`, which stages its writes and submits nothing.
/// Never on the UI thread.
fn load(gpu: &Gpu, caps: &Caps, hold: Option<&CapsHold>, reads: &AtomicU64) -> Answer {
    if let Some(hold) = hold {
        hold.wait();
    }
    let mut patches = [None, None];
    let mut failed = [None, None];
    for (i, pole) in Pole::ALL.into_iter().enumerate() {
        if let Some(Cap {
            mode: CapMode::Patch { path, fingerprint },
            ..
        }) = pole.of(caps)
        {
            reads.fetch_add(1, Ordering::SeqCst);
            match load_patch(path, fingerprint) {
                Ok(p) => patches[i] = Some(Arc::new(p)),
                Err(e) => failed[i] = Some(e.to_string()),
            }
        }
    }
    let shown = without_failed(caps, &failed);
    if shown.nadir.is_none() && shown.zenith.is_none() {
        return Ok(Loaded { gpu: None, failed });
    }
    let spec = CapsSpec::new(&shown, patches).map_err(|e| e.to_string())?;
    let made = MediaCaps::new(gpu, &spec).map_err(|e| e.to_string())?;
    Ok(Loaded {
        gpu: Some(Arc::new(made)),
        failed,
    })
}

/// `caps` with each pole that failed left out.
fn without_failed(caps: &Caps, failed: &[Option<String>; 2]) -> Caps {
    Caps {
        nadir: caps.nadir.clone().filter(|_| failed[0].is_none()),
        zenith: caps.zenith.clone().filter(|_| failed[1].is_none()),
    }
}

/// Whether `a` and `b` have the same poles, of the same kinds, and for a
/// patch the same path and fingerprint: only their numbers may differ.
fn same_files(a: &Caps, b: &Caps) -> bool {
    Pole::ALL.into_iter().all(|pole| {
        match (pole.of(a).map(|c| &c.mode), pole.of(b).map(|c| &c.mode)) {
            (None, None) | (Some(CapMode::Fill { .. }), Some(CapMode::Fill { .. })) => true,
            (
                Some(CapMode::Patch {
                    path: pa,
                    fingerprint: fa,
                }),
                Some(CapMode::Patch {
                    path: pb,
                    fingerprint: fb,
                }),
            ) => pa == pb && fa == fb,
            _ => false,
        }
    })
}

/// The patch's path of `pole` in `caps`, if it is a patch.
fn patch_path(caps: &Caps, pole: Pole) -> Option<&Path> {
    match pole.of(caps).map(|c| &c.mode) {
        Some(CapMode::Patch { path, .. }) => Some(path),
        _ => None,
    }
}

/// The notice of the poles of `caps` whose patch failed, `failed` by
/// pole, the nadir first: its title names each, its impact gives the
/// loader's words and says the pole is drawn as the camera saw it, and
/// its fix names each patch's path. `None` when none failed.
pub fn notice(caps: &Caps, failed: &[Option<String>; 2]) -> Option<Notice> {
    let poles: Vec<(Pole, &str)> = Pole::ALL
        .into_iter()
        .zip(failed)
        .filter_map(|(p, f)| f.as_deref().map(|f| (p, f)))
        .collect();
    let path = |p: Pole| {
        patch_path(caps, p).map_or_else(|| "its path".to_owned(), |p| p.display().to_string())
    };
    let (what, impact, fix) = match poles.as_slice() {
        [] => return None,
        [(pole, why)] => (
            format!("The {} patch can't be shown", pole.name()),
            format!("{why}; the {} is drawn as the camera saw it", pole.name()),
            format!("Put the PNG back at {}, or set the cap again", path(*pole)),
        ),
        [(a, wa), (b, wb), ..] => (
            "The nadir and zenith patches can't be shown".to_owned(),
            format!(
                "the {}: {wa}; the {}: {wb}; the nadir and zenith are drawn as the camera saw them",
                a.name(),
                b.name()
            ),
            format!(
                "Put the PNGs back at {} and {}, or set the caps again",
                path(*a),
                path(*b)
            ),
        ),
    };
    Some(
        Notice::new(NoticeKind::CapPatch, Severity::Warning, what)
            .impact(impact)
            .fix(fix),
    )
}

/// The notice of a caps job that made nothing: it ended with no answer,
/// or the GPU's caps couldn't be made.
fn stopped_notice(why: &str) -> Notice {
    Notice::new(
        NoticeKind::CapPatch,
        Severity::Warning,
        "The nadir and zenith caps can't be shown",
    )
    .impact(format!(
        "{why}; the nadir and zenith are drawn as the camera saw them"
    ))
    .fix("Set the caps again")
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::sync::{Arc, OnceLock};
    use std::time::Instant;

    use crate::doc::Doc;

    use spherecut_core::project::file::{HEAD_BYTES, fnv1a64};
    use spherecut_core::project::{Edit, Fingerprint, Media, MediaVideo, Stabilize};
    use spherecut_core::{FrameRate, Time};
    use spherecut_media::backend::FfmpegBackend;
    use spherecut_playback::PlayerConfig;
    use spherecut_render::caps::patch_png;
    use spherecut_render::{AdapterChoice, Gpu};
    use spherecut_synth::glyph_rgba;
    use spherecut_testkit::control::must_fail;

    use super::*;
    use crate::app::{AppParts, DoctorRun, DoctorState, SpherecutApp};
    use crate::doc::INITIAL_VIEW;
    use crate::settings::Settings;

    /// The tests' lavapipe, made once in the binary.
    fn gpu() -> &'static Gpu {
        static GPU: OnceLock<Gpu> = OnceLock::new();
        GPU.get_or_init(|| Gpu::headless(&AdapterChoice::Cpu).expect("lavapipe"))
    }

    /// An app on lavapipe with no file, as profile.rs's tests build one,
    /// its doctor's check taken as lost, holding an untitled project of
    /// an equirect media whose caps are `caps`, recorded as an edit.
    pub(crate) fn app_with(caps: &Caps) -> SpherecutApp {
        let mut app = SpherecutApp::new(AppParts {
            gpu: gpu().clone(),
            backend: Arc::new(FfmpegBackend::new()),
            clock: Arc::new(spherecut_core::SystemClock::new()),
            audio: None,
            repaint: None,
            config: PlayerConfig::default(),
            doctor: DoctorRun::Never,
            list_dirs: false,
            settings: Settings::default(),
            cache_override: None,
            tree: None,
            open: Vec::new(),
        });
        app.state.doctor = DoctorState::Lost;
        let media = Media {
            id: MediaId::NEW,
            path: "/clips/a.mp4".into(),
            fingerprint: Fingerprint {
                bytes: 1,
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 1024,
                height: 512,
                rate: FrameRate::FPS_30,
                duration: Time::from_secs(10),
            },
            source: Source::default(),
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        };
        app.state.reframe.doc = Some(Doc::untitled(media, INITIAL_VIEW).unwrap());
        set(&mut app.state, caps);
        app
    }

    /// The shown media's id.
    pub(crate) fn media(s: &AppState) -> MediaId {
        s.reframe.doc.as_ref().and_then(Doc::media).unwrap().id
    }

    /// `caps` recorded on the media, as an edit.
    pub(crate) fn set(s: &mut AppState, caps: &Caps) {
        let media = media(s);
        assert!(s.edit(
            "Caps",
            &[Edit::SetCaps {
                media,
                caps: caps.clone(),
            }]
        ));
    }

    /// A pole's cap of `mode`, 20° with a 2° edge, turned `rotation_deg`.
    fn cap(mode: CapMode, rotation_deg: f64) -> Option<Box<Cap>> {
        Some(Box::new(Cap {
            mode,
            cap_deg: 20.0,
            edge_deg: 2.0,
            rotation_deg,
        }))
    }

    /// A nadir fill of ring `ring_deg`.
    pub(crate) fn fill(ring_deg: f64) -> Caps {
        Caps {
            nadir: cap(CapMode::Fill { ring_deg }, 0.0),
            zenith: None,
        }
    }

    /// A 64-texel glyph patch PNG written as `name` in a folder of the
    /// test binary's own, and its fingerprint.
    pub(crate) fn patch_file(name: &str) -> (PathBuf, Fingerprint) {
        let dir = std::env::temp_dir().join(format!("spherecut-app-caps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = patch_png(64, 64, &glyph_rgba(64)).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, &png).unwrap();
        let head = &png[..png.len().min(HEAD_BYTES as usize)];
        let fingerprint = Fingerprint {
            bytes: png.len() as u64,
            head: format!("{:016x}", fnv1a64(head)),
        };
        (path, fingerprint)
    }

    /// `caps` drawn on the tests' GPU, as a job makes them.
    fn made(caps: &Caps) -> Arc<MediaCaps> {
        let spec = CapsSpec::new(caps, [None, None]).unwrap();
        Arc::new(MediaCaps::new(gpu(), &spec).unwrap())
    }

    /// A job for `of`, planted as asked at the project's generation, its
    /// answer to come on the sender.
    fn plant(s: &mut AppState, of: &Caps) -> mpsc::Sender<Answer> {
        let (tx, rx) = mpsc::channel();
        s.reframe.cap_loads.asked = Some(Asked {
            generation: s.reframe.generation(),
            media: media(s),
            of: of.clone(),
            job: Job::from_receiver(rx),
        });
        tx
    }

    /// Ticks until no caps job runs, within 20 s.
    fn settle(s: &mut AppState) {
        let began = Instant::now();
        tick(s);
        while pending(s) {
            assert!(began.elapsed() < Duration::from_secs(20), "the caps job");
            std::thread::yield_now();
            tick(s);
        }
    }

    /// Whether `s` dropped a stale answer: nothing drawn, a key of no
    /// caps, and a job asked for `now`.
    fn dropped(s: &AppState, now: &Caps) -> Result<(), String> {
        let loads = &s.reframe.cap_loads;
        if let Some(d) = &loads.drawn {
            return Err(format!("drew {:?}", d.of));
        }
        let rev = of_media(s, Some(media(s))).1;
        if rev != 0 {
            return Err(format!("caps_rev {rev}"));
        }
        match &loads.asked {
            Some(a) if a.of == *now => Ok(()),
            other => Err(format!("asked {:?}", other.as_ref().map(|a| &a.of))),
        }
    }

    /// A job asked for caps A, the doc's caps edited to B, a PNG, before
    /// A's answer lands: the answer is dropped, a job is asked for B, and
    /// nothing is drawn.
    ///
    /// Control: the same with the doc left at A takes the answer, drawn
    /// with A and a revision above 0, so the check sees a taken one.
    #[test]
    fn a_stale_caps_answer_is_dropped() {
        let gone = Fingerprint {
            bytes: 1,
            head: "0000000000000000".into(),
        };
        let b = CapMode::Patch {
            path: "/nowhere/b.png".into(),
            fingerprint: gone,
        };
        let (a, b) = (
            fill(2.0),
            Caps {
                nadir: cap(b, 0.0),
                zenith: None,
            },
        );
        let run = |edit_to_b: bool| {
            let mut app = app_with(&a);
            let answer = plant(&mut app.state, &a);
            if edit_to_b {
                set(&mut app.state, &b);
            }
            answer
                .send(Ok(Loaded {
                    gpu: Some(made(&a)),
                    failed: [None, None],
                }))
                .unwrap();
            tick(&mut app.state);
            app
        };
        let stale = run(true);
        dropped(&stale.state, &b).unwrap();

        let control = run(false);
        let s = &control.state;
        must_fail("the doc left at A", dropped(s, &a));
        assert_eq!(s.reframe.cap_loads.drawn.as_ref().unwrap().of, a);
        assert!(of_media(s, Some(media(s))).1 > 0);
    }

    /// While a caps job runs, the idle window asks for a pass every 50
    /// ms, while `Reframe::pending` keeps its meaning (a load, a save or a
    /// making); its answer taken, it doesn't.
    ///
    /// Control: the same repaint check once the answer is taken must
    /// fail. Planted-fault run (by hand): the line removed from
    /// `request_repaint` fails the first check.
    #[test]
    fn a_pending_caps_job_keeps_the_idle_window_repainting() {
        let caps = fill(2.0);
        let mut app = app_with(&caps);
        let answer = plant(&mut app.state, &caps);
        assert!(pending(&app.state), "a caps job runs");
        assert!(!app.state.reframe.pending(), "pending keeps its meaning");
        // A fresh context, whose repaint delay starts at Duration::MAX,
        // calls its callback for any shorter one asked for.
        let repainted = |s: &AppState| {
            let ctx = egui::Context::default();
            let delay = Arc::new(AtomicU64::new(u64::MAX));
            let seen = delay.clone();
            ctx.set_request_repaint_callback(move |info| {
                let ms = u64::try_from(info.delay.as_millis()).unwrap_or(u64::MAX);
                seen.store(ms, Ordering::SeqCst);
            });
            s.request_repaint(&ctx);
            delay.load(Ordering::SeqCst) == 50
        };
        assert!(repainted(&app.state), "a repaint asked for after 50 ms");
        answer
            .send(Ok(Loaded {
                gpu: Some(made(&caps)),
                failed: [None, None],
            }))
            .unwrap();
        tick(&mut app.state);
        assert!(app.state.reframe.cap_loads.drawn.is_some(), "taken");
        assert!(!app.state.reframe.pending());
        must_fail("the idle window with no caps job", repainted(&app.state));
    }

    /// No job asked, by `s`'s tick: the shown caps' revision `before`
    /// risen, `reads` patch reads still.
    fn numbers_only(s: &AppState, before: u64, reads: u64) -> Result<(), String> {
        let loads = &s.reframe.cap_loads;
        if loads.asked() {
            return Err("a job asked".into());
        }
        let rev = loads.drawn.as_ref().map_or(0, |d| d.rev);
        if rev <= before {
            return Err(format!("revision {rev} after {before}"));
        }
        let now = loads.reads.load(Ordering::SeqCst);
        if now != reads {
            return Err(format!("{now} reads, not {reads}"));
        }
        Ok(())
    }

    /// A nadir patch drawn, then its `rotation_deg` changed: no job is
    /// asked, the drawn revision rises, and the PNG isn't read again; the
    /// drawn caps are the new ones, and their GPU copy the same.
    ///
    /// Control: a changed fingerprint asks a job, which reads the file
    /// again (and refuses it, its size not the fingerprint's).
    #[test]
    fn a_numbers_only_change_reads_no_file() {
        let (path, fingerprint) = patch_file("l3.png");
        let patch = |rotation_deg: f64, fingerprint: &Fingerprint| Caps {
            nadir: cap(
                CapMode::Patch {
                    path: path.clone(),
                    fingerprint: fingerprint.clone(),
                },
                rotation_deg,
            ),
            zenith: None,
        };
        let mut app = app_with(&patch(0.0, &fingerprint));
        let s = &mut app.state;
        settle(s);
        let d = s.reframe.cap_loads.drawn.as_ref().expect("drawn");
        assert_eq!(d.failed, [None, None]);
        let (gpu, rev) = (d.gpu.clone().expect("made"), d.rev);
        assert_eq!(s.reframe.cap_loads.reads.load(Ordering::SeqCst), 1);

        let turned = patch(90.0, &fingerprint);
        set(s, &turned);
        tick(s);
        numbers_only(s, rev, 1).unwrap();
        let d = s.reframe.cap_loads.drawn.as_ref().unwrap();
        assert_eq!(d.of, turned);
        assert!(Arc::ptr_eq(d.gpu.as_ref().unwrap(), &gpu), "the same caps");
        let rev = d.rev;

        let other = Fingerprint {
            bytes: fingerprint.bytes + 1,
            ..fingerprint.clone()
        };
        set(s, &patch(90.0, &other));
        tick(s);
        must_fail("a changed fingerprint", numbers_only(s, rev, 1));
        settle(s);
        assert_eq!(s.reframe.cap_loads.reads.load(Ordering::SeqCst), 2);
        assert!(s.notices.get(&NoticeKind::CapPatch).is_some());
    }

    /// A cap's number dragged while its PNG is read (the Caps control's
    /// review, 2027-01-01): the job asked for first goes on, whatever the
    /// numbers held, and its answer is drawn with the last of them, the
    /// file read once.
    ///
    /// Control: a held fingerprint changed asks another job.
    #[test]
    fn a_number_dragged_while_a_png_is_read_asks_for_one_reading() {
        let (path, fingerprint) = patch_file("drag.png");
        let patch = |cap_deg: f64, bytes: u64| {
            let mut nadir = cap(
                CapMode::Patch {
                    path: path.clone(),
                    fingerprint: Fingerprint {
                        bytes,
                        ..fingerprint.clone()
                    },
                },
                0.0,
            );
            nadir.as_mut().unwrap().cap_deg = cap_deg;
            Caps {
                nadir,
                zenith: None,
            }
        };
        let hold_at = |s: &mut AppState, caps: Caps| {
            s.reframe.doc.as_mut().unwrap().caps_preview = Some(caps);
            tick(s);
        };
        let first_goes_on = |s: &AppState, first: &Caps| match &s.reframe.cap_loads.asked {
            Some(a) if a.of == *first => Ok(()),
            other => Err(format!("asked {:?}", other.as_ref().map(|a| &a.of))),
        };
        let first = patch(20.0, fingerprint.bytes);
        let mut app = app_with(&first);
        let s = &mut app.state;
        let hold = Arc::new(CapsHold::new());
        s.controls.caps_hold = Some(hold.clone());
        tick(s);
        for deg in 21..=40 {
            hold_at(s, patch(f64::from(deg), fingerprint.bytes));
            first_goes_on(s, &first).unwrap();
        }
        hold.release();
        settle(s);
        let loads = &s.reframe.cap_loads;
        let d = loads.drawn.as_ref().expect("drawn");
        assert_eq!(
            (&d.of, &d.failed),
            (&patch(40.0, fingerprint.bytes), &[None, None])
        );
        assert_eq!(loads.reads.load(Ordering::SeqCst), 1);

        let mut app = app_with(&first);
        let s = &mut app.state;
        s.controls.caps_hold = Some(hold.clone());
        hold.close();
        tick(s);
        hold_at(s, patch(21.0, fingerprint.bytes + 1));
        must_fail("another file", first_goes_on(s, &first));
        hold.release();
        settle(s);
    }

    /// The notice's words for a failing nadir, a failing zenith and
    /// both: the title names each, the impact gives the loader's words
    /// and the pole drawn as the camera saw it, the fix each path.
    ///
    /// Control: a good answer taken for the same caps takes the notice
    /// down.
    #[test]
    fn the_cap_notice_names_each_failing_pole() {
        let (n, z) = (
            PathBuf::from("/caps/nadir.png"),
            PathBuf::from("/caps/zenith.png"),
        );
        let fingerprint = Fingerprint {
            bytes: 9,
            head: "0000000000000000".into(),
        };
        let patch = |path: &PathBuf| {
            cap(
                CapMode::Patch {
                    path: path.clone(),
                    fingerprint: fingerprint.clone(),
                },
                0.0,
            )
        };
        let caps = Caps {
            nadir: patch(&n),
            zenith: patch(&z),
        };
        let gone = "it can't be read: gone".to_owned();
        let broken = "it isn't a whole PNG".to_owned();
        let words = |failed: [Option<String>; 2]| {
            let n = notice(&caps, &failed).expect("a notice");
            assert_eq!(n.kind, NoticeKind::CapPatch);
            assert_eq!(n.severity, Severity::Warning);
            (n.what, n.impact, n.fix)
        };
        assert_eq!(
            words([Some(gone.clone()), None]),
            (
                "The nadir patch can't be shown".to_owned(),
                "it can't be read: gone; the nadir is drawn as the camera saw it".to_owned(),
                "Put the PNG back at /caps/nadir.png, or set the cap again".to_owned(),
            )
        );
        assert_eq!(
            words([None, Some(broken.clone())]),
            (
                "The zenith patch can't be shown".to_owned(),
                "it isn't a whole PNG; the zenith is drawn as the camera saw it".to_owned(),
                "Put the PNG back at /caps/zenith.png, or set the cap again".to_owned(),
            )
        );
        let (what, impact, fix) = words([Some(gone.clone()), Some(broken.clone())]);
        assert_eq!(what, "The nadir and zenith patches can't be shown");
        assert!(
            impact.contains(&gone) && impact.contains(&broken),
            "{impact}"
        );
        assert!(
            fix.contains("/caps/nadir.png") && fix.contains("/caps/zenith.png"),
            "{fix}"
        );
        assert!(notice(&caps, &[None, None]).is_none());

        // Through tick: a failure's answer puts it up, a good one takes
        // it down.
        let up = |s: &AppState| s.notices.get(&NoticeKind::CapPatch).is_some();
        let fills = Caps {
            nadir: cap(CapMode::Fill { ring_deg: 2.0 }, 0.0),
            zenith: cap(CapMode::Fill { ring_deg: 2.0 }, 0.0),
        };
        let mut app = app_with(&fills);
        let s = &mut app.state;
        plant(s, &fills)
            .send(Ok(Loaded {
                gpu: None,
                failed: [Some(gone), None],
            }))
            .unwrap();
        tick(s);
        assert!(up(s), "a failure's notice");
        // The same caps again, a good answer: the notice goes.
        s.reframe.cap_loads.drawn = None;
        plant(s, &fills)
            .send(Ok(Loaded {
                gpu: Some(made(&fills)),
                failed: [None, None],
            }))
            .unwrap();
        tick(s);
        must_fail("the notice after a good answer", up(s));
    }

    /// The D76 review's second finding: the notice's fix is true. A
    /// nadir patch that isn't there puts the notice up; the PNG put back
    /// with no edit, the window looks again on its own (every
    /// [`RETRY`], here 10 ms through `Controls::caps_retry`) and takes
    /// the notice down, the cap drawn. While it is still gone, a look
    /// again keeps the notice and draws nothing new. The test's thread is
    /// marked as the UI thread through the looks again, so that a read
    /// on it panics: they read on their jobs.
    ///
    /// Controls: with the looks again put off for an hour, the PNG put
    /// back leaves the notice up; and with the caps' work on the UI
    /// thread (`Controls::caps_on_the_ui_thread`), a look again panics
    /// on the marked thread.
    #[test]
    fn a_patch_put_back_takes_the_notice_down_with_no_edit() {
        use spherecut_core::blocking::{OnBlock, mark_ui_thread_with, unmark_ui_thread};
        let run = |retry: Duration, on_the_ui_thread: bool| -> Result<(), String> {
            let (path, fingerprint) = patch_file(&format!("back-{}.png", retry.as_millis()));
            let png = patch_png(64, 64, &glyph_rgba(64)).unwrap();
            std::fs::remove_file(&path).unwrap();
            let caps = Caps {
                nadir: cap(
                    CapMode::Patch {
                        path: path.clone(),
                        fingerprint,
                    },
                    0.0,
                ),
                zenith: None,
            };
            let mut app = app_with(&caps);
            let s = &mut app.state;
            s.controls.caps_retry = Some(retry);
            settle(s);
            let up = |s: &AppState| s.notices.get(&NoticeKind::CapPatch).is_some();
            assert!(up(s), "the notice of a patch that isn't there");
            s.controls.caps_on_the_ui_thread = on_the_ui_thread;
            mark_ui_thread_with(OnBlock::Panic);
            // Still gone: looked at again, the notice stays and the
            // drawn revision holds.
            let rev = s.reframe.cap_loads.drawn.as_ref().unwrap().rev;
            let reads = s.reframe.cap_loads.reads.load(Ordering::SeqCst);
            let began = Instant::now();
            while began.elapsed() < Duration::from_millis(100) {
                tick(s);
                std::thread::yield_now();
            }
            settle(s);
            if retry < Duration::from_secs(1) {
                assert!(s.reframe.cap_loads.reads.load(Ordering::SeqCst) > reads);
            }
            assert!(up(s), "the notice while the PNG is gone");
            assert_eq!(s.reframe.cap_loads.drawn.as_ref().unwrap().rev, rev);
            // Put back, with no edit.
            std::fs::write(&path, &png).unwrap();
            let began = Instant::now();
            while up(s) && began.elapsed() < Duration::from_secs(2) {
                tick(s);
                std::thread::yield_now();
            }
            unmark_ui_thread();
            std::fs::remove_file(&path).ok();
            if up(s) {
                return Err("the notice is up after the PNG was put back".into());
            }
            let d = s.reframe.cap_loads.drawn.as_ref().unwrap();
            assert_eq!(d.failed, [None, None]);
            assert!(d.gpu.is_some() && d.rev > rev, "the cap drawn");
            Ok(())
        };
        run(Duration::from_millis(10), false).unwrap();
        must_fail(
            "looks again put off for an hour",
            run(Duration::from_secs(3600), false),
        );
        let on_the_ui_thread = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(Duration::from_millis(10), true)
        }));
        unmark_ui_thread();
        must_fail("a look again on the UI thread", on_the_ui_thread.map(drop));
    }
}
