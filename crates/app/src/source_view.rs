//! The source view (m5-plan 6.2, M5.6): a media of the bin shown in the
//! viewer by itself, with its own playhead and its own In and Out, to
//! mark the range that `,` and `.` put on the timeline.
//!
//! **Its player.** The source plays on a [`Player`] of its own, made the
//! first time a source opens from the parts the sequence player is made
//! of, and opened the way the window opens that file alone: a camera's
//! pair locked in its source's order, any other media's video stream. So
//! the project keeps its own playback meanwhile, paused where it was: the
//! one player keeps its file, its camera panes, its proxy and its lock,
//! or the sequence player its sequence, and the switch back shows the
//! project at its playhead at once. Closing the source closes its file;
//! the player stays for the next.
//!
//! **Its picture.** A frame is drawn as a new clip of that media would
//! show it: an equirect media's with its caps, a camera's locked pair
//! stitched through the rig its source builds for the sides the pair
//! opened with, at its gains at the frame's time, and through the view a
//! new clip gets ([`INITIAL_VIEW`]), which a drag turns as a look-around:
//! nothing the source shows is keyed. An EAC pair, and a pair whose rig
//! can't be built, draw nothing, and the viewer says why.
//!
//! **Kept per file.** Each file's playhead and its In and Out are kept
//! while the window is open, whatever project it is opened in, so that
//! opening it again finds them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use spherecut_core::clock::SystemClock;
use spherecut_core::project::{DualFisheye, INITIAL_VIEW, Media, MediaId, Range, Source};
use spherecut_core::{Rational, Time};
use spherecut_media::backend::{SeekMode, VideoStreamInfo};
use spherecut_playback::{
    LockSpec, PlaySpan, PlayState, Player, PlayerEvent, PlayerParts, PlayerSnapshot, Presented,
};
use spherecut_render::{DebugMode, Filter, SlotGeom, ViewParams};
use spherecut_sphere::rig::Rig;

use crate::app::AppState;
use crate::jobs::{Job, Threads};
use crate::keymap::Action;
use crate::transport::{Scrub, format_time};
use crate::view::ViewState;
use crate::viewer::{DrawKey, ViewerSource};

/// The [`DrawKey::source`] of the source view's frames: never the one
/// player's (0) nor a sequence player's (1 and 2), so that no frame of
/// one is taken for another's of the same slot and time.
pub const SOURCE_KEY: u64 = 100;

/// A file's playhead and marks, kept while the window is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    /// The frame on screen when it was last shown.
    pub at: Time,
    /// In and Out, in the media's time: In the first frame's start, Out
    /// the last frame's end.
    pub marks: [Option<Time>; 2],
}

impl Default for Kept {
    fn default() -> Self {
        Kept {
            at: Time::ZERO,
            marks: [None; 2],
        }
    }
}

/// The rig a camera's source builds for the sides its pair opened with.
#[derive(Debug)]
struct SourceRig {
    source: DualFisheye,
    sides: [u32; 2],
    rig: Result<Rig, String>,
    rev: u64,
}

/// The media shown.
#[derive(Debug)]
pub struct Showing {
    /// The media, as the project held it when it opened.
    pub media: Media,
    /// The project generation it was opened in.
    generation: u64,
    /// The source player's state, read each pass.
    pub snapshot: PlayerSnapshot,
    /// What the player picked to draw this pass.
    presented: Option<Presented>,
    /// Each stream's info as it opened, by its place in the open.
    infos: Vec<Option<VideoStreamInfo>>,
    rig: Option<SourceRig>,
    /// Why the file shows nothing: it can't be opened or decoded.
    failed: Option<String>,
}

/// The source view's state.
#[derive(Debug, Default)]
pub struct SourceView {
    player: Option<Player>,
    /// The media shown, while the viewer shows a source.
    pub showing: Option<Showing>,
    /// The last media shown, and the project generation it was of: the
    /// viewer's switch offers it again.
    pub last: Option<(u64, MediaId)>,
    /// The view the project showed when the source opened, given back
    /// when it closes.
    project_view: Option<ViewState>,
    kept: HashMap<PathBuf, Kept>,
    rigs_built: u64,
    /// A drag of the source's scrub bar.
    pub scrub: Scrub,
    /// Ctrl+L in the source view: it loops over its own In to Out (M5.7).
    pub looping: bool,
    /// The span last given to the player.
    span: Option<PlaySpan>,
    /// The joins of the players closed, each on a job of its own.
    threads: Threads,
}

/// How long a closed source player's join waits for its threads, off
/// the UI thread, as the window's exit waits for its players'.
const JOIN_BUDGET: Duration = Duration::from_secs(2);

impl SourceView {
    /// Whether the source plays, is on its way to a frame or has its
    /// scrub held: the window repaints every pass meanwhile, as it does
    /// while the project plays (the M5.6 review's first finding).
    pub fn busy(&self) -> bool {
        self.scrub.pending()
            || self.showing.as_ref().is_some_and(|o| {
                o.snapshot.want_play
                    || matches!(
                        o.snapshot.state,
                        PlayState::Opening | PlayState::Seeking | PlayState::Playing
                    )
            })
    }

    /// Whether the source plays or was asked to: the export and the
    /// stitch jobs stand aside meanwhile, as they do while the project
    /// plays.
    pub fn plays(&self) -> bool {
        self.showing.as_ref().is_some_and(|o| o.snapshot.want_play)
    }

    /// Whether the source player is there: made at the first open,
    /// dropped at each close.
    pub fn has_player(&self) -> bool {
        self.player.is_some()
    }

    /// The source player while the viewer shows a source.
    pub(crate) fn player(&self) -> Option<&Player> {
        self.player.as_ref().filter(|_| self.showing.is_some())
    }

    /// `path`'s playhead and marks, as kept.
    pub fn kept(&self, path: &std::path::Path) -> Option<Kept> {
        self.kept.get(path).copied()
    }

    /// The player's threads told to stop, for the join after the event
    /// loop.
    pub fn begin_shutdown(&self) {
        if let Some(p) = &self.player {
            p.begin_shutdown();
        }
    }

    /// The joins of the players closed, for the join at exit.
    pub fn take_threads(&mut self) -> Vec<std::thread::JoinHandle<()>> {
        self.threads.take()
    }

    /// The player, for the join after the event loop.
    pub fn take_player(&mut self) -> Option<Player> {
        self.showing = None;
        self.player.take()
    }

    /// The source player's config set, as the window's settings give it.
    pub fn set_config(&self, config: spherecut_playback::PlayerConfig) {
        if let Some(p) = &self.player {
            p.set_config(config);
        }
    }
}

/// Whether the viewer shows a source.
pub fn showing(s: &AppState) -> bool {
    s.source.showing.is_some()
}

/// The media the viewer shows, in source mode.
pub fn media(s: &AppState) -> Option<&Media> {
    s.source.showing.as_ref().map(|o| &o.media)
}

/// The frame on screen's time in the source: the clock's while it plays.
pub fn at(s: &AppState) -> Option<Time> {
    let o = s.source.showing.as_ref()?;
    let shown = o.snapshot.shown.first().copied().flatten().map(|f| f.time);
    Some(match shown {
        Some(t) if !o.snapshot.playing => t,
        _ => o.snapshot.clock,
    })
}

/// The media shown's In and Out.
pub fn marks(s: &AppState) -> [Option<Time>; 2] {
    media(s)
        .and_then(|m| s.source.kept(&m.path))
        .map_or([None; 2], |k| k.marks)
}

/// The range `,` and `.` put on the timeline: the source's In to Out,
/// the media's start and end where one is unset; `None` when Out isn't
/// after In.
pub fn range_of(media: &Media, marks: [Option<Time>; 2]) -> Option<Range> {
    let start = marks[0].unwrap_or(Time::ZERO).max(Time::ZERO);
    let end = marks[1]
        .unwrap_or(media.video.duration)
        .min(media.video.duration);
    (end > start).then_some(Range { start, end })
}

/// The media shown and its range to cut, in source mode.
pub fn cut(s: &AppState) -> Option<(MediaId, Range)> {
    let m = media(s)?;
    Some((m.id, range_of(m, marks(s))?))
}

/// The time of the media's last frame: one frame before its end.
fn last_frame(media: &Media) -> Time {
    media
        .video
        .duration
        .checked_sub(media.video.rate.frame_duration())
        .unwrap_or(Time::ZERO)
        .max(Time::ZERO)
}

/// The source player, made the first time from the sequence player's
/// parts, on a clock of its own, and the window player's config; `None`
/// with no parts (the window has no player).
fn player(s: &mut AppState) -> Option<&Player> {
    if s.source.player.is_none() {
        let parts = s.seq_parts.as_ref()?;
        let config = s.player.as_ref().map(Player::config).unwrap_or_default();
        let p = PlayerParts {
            backend: parts.backend.clone(),
            gpu: s.gpu.clone(),
            // A clock of its own: a player sets its clock's time, and the
            // project's players share theirs.
            clock: Arc::new(SystemClock::new()),
            audio: parts.audio_out.clone(),
            repaint: parts.repaint.clone(),
            hw: parts.hw.clone(),
            hw_later: parts.hw_later.clone(),
            render_node: parts.render_node.clone(),
        };
        match Player::new(p, config) {
            Ok(player) => s.source.player = Some(player),
            Err(e) => {
                tracing::error!(error = %e, "the source player can't start");
                s.notices.push(
                    crate::notices::Notice::new(
                        crate::notices::NoticeKind::GpuFailed,
                        spherecut_media::doctor::Severity::Error,
                        "The source view can't play",
                    )
                    .impact(e.message),
                );
                return None;
            }
        }
    }
    s.source.player.as_ref()
}

/// `media` of the open project shown in the viewer as a source: the
/// project paused where it is, the file opened on the source player at
/// its kept playhead, and the view a new clip gets. Another source shown
/// is closed first, its playhead kept. Never waits.
pub fn open(s: &mut AppState, media: MediaId) {
    let Some(m) = s
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.project.media_by_id(media))
        .cloned()
    else {
        return;
    };
    // Its facts asked for, whether or not the bin is drawn: whether it
    // has sound decides where a cut's linked sound goes (the M5.6
    // review's fourth finding).
    s.bin.ask(&m);
    let generation = s.reframe.generation();
    if s.source
        .showing
        .as_ref()
        .is_some_and(|o| o.media.id == media && o.generation == generation)
    {
        return;
    }
    keep_at(s);
    // A change of the project's view under way is kept, and the project
    // paused, before the viewer leaves it.
    s.end_look();
    pause_project(s);
    let kept = s.source.kept(&m.path).unwrap_or_default();
    let Some(p) = player(s) else {
        return;
    };
    // The last file's events go with it.
    let _ = p.events();
    match &m.source {
        Source::DualFisheye(d) => {
            p.open_locked(
                m.path.clone(),
                d.tracks.map(|t| t as usize),
                LockSpec::default(),
            );
        }
        Source::Equirect {} => p.open_streams(m.path.clone(), vec![Some(m.video.stream as usize)]),
        // Nothing draws an EAC pair: nothing is opened, and the viewer
        // says so.
        Source::EacPair(_) => p.close(),
    }
    if kept.at > Time::ZERO && !matches!(m.source, Source::EacPair(_)) {
        p.seek(kept.at.min(last_frame(&m)), SeekMode::Exact);
    }
    let snapshot = p.snapshot();
    // The open cleared the player's span: the next pass gives it again.
    s.source.span = None;
    if s.source.showing.is_none() {
        s.source.project_view = Some(s.view.clone());
    }
    let failed = matches!(m.source, Source::EacPair(_))
        .then(|| "a camera's two EAC tracks, which the window doesn't draw".to_owned());
    s.source.showing = Some(Showing {
        media: m,
        generation,
        snapshot,
        presented: None,
        infos: Vec::new(),
        rig: None,
        failed,
    });
    s.source.last = Some((generation, media));
    s.shown = None;
    // The view a new clip of the media gets.
    let targets = s.reframe.doc.as_ref().map(|d| d.project.targets());
    let v = INITIAL_VIEW
        .anim(Time::ZERO)
        .at(0.0, targets.unwrap_or_default());
    s.view.set_keyed(v.orientation, v.lens);
}

/// The source closed and the viewer back on the project, at its
/// playhead, with the view it had (a new project's own, when another
/// took the old one's place meanwhile: the M5.6 review's sixth
/// finding); the source's playhead kept. The player goes with it, its
/// slots, frames and threads (the review's ninth finding): told to stop
/// here, which never waits, and joined on a job.
pub fn close(s: &mut AppState) {
    let Some(o) = &s.source.showing else {
        return;
    };
    let same_project = o.generation == s.reframe.generation();
    keep_at(s);
    s.source.scrub = Scrub::default();
    if let Some(p) = s.source.player.take() {
        p.begin_shutdown();
        #[expect(
            clippy::disallowed_methods,
            reason = "the join runs on the job's own thread, never the UI thread"
        )]
        let job = Job::spawn("source player's join", move || {
            let _ = p.join(JOIN_BUDGET);
        });
        s.source.threads.keep(job);
    }
    s.source.showing = None;
    // A player's open clears its span: given again with the next.
    s.source.span = None;
    s.shown = None;
    let filter = s.view.filter;
    match s.source.project_view.take() {
        Some(v) if same_project => s.view = v,
        _ => s.view.reset(),
    }
    s.view.filter = filter;
    // The project's keys give the view again from the next pass.
    s.end_look();
}

/// The project's playback paused: the sequence's, or the one player's.
fn pause_project(s: &AppState) {
    if !s.snapshot.want_play {
        return;
    }
    if let Some(q) = s.seq.as_ref().filter(|q| q.live) {
        q.player.pause();
    } else if let Some(p) = &s.player {
        p.pause();
    }
}

/// The frame on screen kept as its file's playhead.
fn keep_at(s: &mut AppState) {
    let (Some(o), Some(t)) = (&s.source.showing, at(s)) else {
        return;
    };
    let path = o.media.path.clone();
    s.source.kept.entry(path).or_default().at = t;
}

/// Once a pass: the source closed when its project went or no longer
/// holds its media, its player's events and state taken, a camera's rig
/// built for the sides its pair opened with, and the scrub settled.
/// Never waits.
pub(crate) fn tick(s: &mut AppState) {
    let generation = s.reframe.generation();
    if s.source.last.is_some_and(|(g, _)| g != generation) {
        s.source.last = None;
    }
    let Some(o) = &s.source.showing else {
        return;
    };
    let there = o.generation == generation
        && s.reframe
            .doc
            .as_ref()
            .and_then(|d| d.project.media_by_id(o.media.id))
            .is_some_and(|m| m.path == o.media.path);
    if !there {
        close(s);
        s.source.last = None;
        return;
    }
    let Some(p) = &s.source.player else {
        return;
    };
    s.source.scrub.settle(Some(p), Instant::now());
    // The loop over the source's In to Out, or its start and end where
    // either isn't set; none while it doesn't loop.
    let marks = marks(s);
    let want = s.source.looping.then(|| {
        let end = o.media.video.duration;
        PlaySpan {
            start: marks[0].unwrap_or(Time::ZERO),
            end: marks[1].unwrap_or(end).min(end),
            looping: true,
        }
    });
    if want != s.source.span {
        p.set_span(want);
        s.source.span = want;
    }
    let events = p.events();
    let snapshot = p.snapshot();
    let built = &mut s.source.rigs_built;
    let Some(o) = &mut s.source.showing else {
        return;
    };
    for e in events {
        match e {
            PlayerEvent::Opened { stream, info } => {
                if o.infos.len() <= stream {
                    o.infos.resize(stream + 1, None);
                }
                o.infos[stream] = Some(*info);
            }
            PlayerEvent::OpenFailed { error, .. } | PlayerEvent::DecodeFailed { error, .. } => {
                o.failed = Some(error.message);
            }
            _ => {}
        }
    }
    o.snapshot = snapshot;
    if let Source::DualFisheye(d) = &o.media.source {
        let side = |k: usize| o.infos.get(k)?.as_ref().map(|i| i.size.0);
        if let (Some(a), Some(b)) = (side(0), side(1)) {
            let sides = [a, b];
            if !o
                .rig
                .as_ref()
                .is_some_and(|r| r.source == **d && r.sides == sides)
            {
                *built += 1;
                o.rig = Some(SourceRig {
                    source: (**d).clone(),
                    sides,
                    rig: d.rig(sides).map_err(|e| e.to_string()),
                    rev: *built,
                });
            }
        }
    }
    let kept = at(s);
    if let (Some(o), Some(t)) = (&s.source.showing, kept) {
        s.source.kept.entry(o.media.path.clone()).or_default().at = t;
    }
}

/// What the source player picked to draw, once a pass. Never waits.
pub(crate) fn present(s: &mut AppState, now: Instant, painted: bool) {
    let (Some(p), Some(o)) = (&s.source.player, &mut s.source.showing) else {
        return;
    };
    p.set_painted(painted);
    o.presented = p.present(now);
}

/// The frames drawn let go, as the viewer lets the one player's go once
/// it drew them: held, their slots would keep the player from its next
/// frames.
pub(crate) fn drawn(s: &mut AppState) {
    if let Some(o) = &mut s.source.showing {
        o.presented = None;
    }
}

/// Why the source shows nothing, for the picture: the file can't be
/// opened or decoded, an EAC pair, or a rig that can't be built.
pub fn unshown(s: &AppState) -> Option<String> {
    let o = s.source.showing.as_ref()?;
    let why = o
        .failed
        .clone()
        .or_else(|| o.rig.as_ref().and_then(|r| r.rig.as_ref().err().cloned()))?;
    Some(format!(
        "Not shown: {}: {why}",
        crate::proxy::file_name(&o.media.path)
    ))
}

/// The source's picture through `view`: its frame on screen with its
/// media's caps, or a camera's pair stitched through its rig at the
/// frame's gains. `None` before the first frame, for a pair without both
/// lenses at one time or without a rig, and for what [`unshown`] names.
pub(crate) fn picture(
    s: &AppState,
    view: ViewParams,
    filter: Filter,
    debug: DebugMode,
) -> Option<(ViewerSource, DrawKey)> {
    let o = s.source.showing.as_ref()?;
    let frames = &o.presented.as_ref()?.frames;
    let (caps, caps_rev) = crate::caps::of_media(s, Some(o.media.id));
    match &o.media.source {
        Source::DualFisheye(d) => {
            let lens = |k: usize| frames.iter().find(|f| f.stream == k);
            let (a, b) = (lens(0)?, lens(1)?);
            if a.frame.time != b.frame.time {
                return None;
            }
            let r = o.rig.as_ref()?;
            let rig = r.rig.as_ref().ok()?;
            let slots = [SlotGeom::of(&a.gpu), SlotGeom::of(&b.gpu)];
            let uniform = spherecut_render::rig::pack(rig, slots, d.gains.at(a.frame.time)).ok()?;
            Some((
                ViewerSource::Pair {
                    lenses: [a.gpu.clone(), b.gpu.clone()],
                    rig: Box::new(uniform),
                    caps,
                },
                DrawKey {
                    slots: [a.slot, b.slot],
                    frames: [a.frame, b.frame],
                    view,
                    filter,
                    debug,
                    rig_rev: r.rev,
                    caps_rev,
                    source: SOURCE_KEY,
                },
            ))
        }
        Source::Equirect {} => {
            let f = frames.first()?;
            let key = DrawKey {
                source: SOURCE_KEY,
                ..DrawKey::one(f.slot, f.frame, view, filter)
            };
            Some(match caps {
                Some(caps) => (
                    ViewerSource::OneCaps {
                        frame: f.gpu.clone(),
                        caps,
                    },
                    DrawKey { caps_rev, ..key },
                ),
                None => (ViewerSource::One(f.gpu.clone()), key),
            })
        }
        Source::EacPair(_) => None,
    }
}

/// Whether the source plays, or will once its seek lands.
pub fn wants_play(s: &AppState) -> bool {
    s.source.plays()
}

/// Play or pause the source: pause it if `playing` (what its player
/// says now), else play it.
pub fn toggle_play(s: &mut AppState, playing: bool) {
    let (Some(p), Some(_)) = (&s.source.player, &s.source.showing) else {
        return;
    };
    if playing {
        p.pause();
    } else {
        p.play();
    }
}

/// The source `frames` on or back.
pub fn step(s: &mut AppState, frames: i32) {
    if let (Some(p), Some(_)) = (&s.source.player, &s.source.showing) {
        p.step(frames);
    }
}

/// The source at its time `t`, held to its frames.
pub fn seek(s: &mut AppState, t: Time, mode: SeekMode) {
    let (Some(p), Some(o)) = (&s.source.player, &s.source.showing) else {
        return;
    };
    p.seek(t.clamp(Time::ZERO, last_frame(&o.media)), mode);
}

/// The source `secs` seconds on or back.
pub fn jump(s: &mut AppState, secs: i64) {
    let Some(t) = at(s) else {
        return;
    };
    let to = if secs >= 0 {
        t.checked_add(Time::from_secs(secs))
    } else {
        t.checked_sub(Time::from_secs(-secs))
    };
    seek(s, to.unwrap_or(Time::ZERO), SeekMode::Exact);
}

/// The source's first frame (`false`) or its last (`true`).
pub fn seek_end(s: &mut AppState, last: bool) {
    let to = match (last, media(s)) {
        (true, Some(m)) => last_frame(m),
        _ => Time::ZERO,
    };
    seek(s, to, SeekMode::Exact);
}

/// `I` (`false`) or `O` (`true`) in the source: In at the frame on
/// screen, Out at its end, so it is the last in; a mark that would put
/// Out at or before In clears the other.
pub fn set_mark(s: &mut AppState, out: bool) {
    let (Some(m), Some(t)) = (media(s), at(s)) else {
        return;
    };
    let rate = m.video.rate;
    let duration = m.video.duration;
    let path = m.path.clone();
    let kept = s.source.kept.entry(path).or_default();
    if out {
        let end = t
            .checked_add(rate.frame_duration())
            .unwrap_or(t)
            .min(duration);
        kept.marks[1] = Some(end);
        if kept.marks[0].is_some_and(|i| i >= end) {
            kept.marks[0] = None;
        }
    } else {
        kept.marks[0] = Some(t);
        if kept.marks[1].is_some_and(|o| o <= t) {
            kept.marks[1] = None;
        }
    }
}

/// The source's In and Out cleared.
pub fn clear_marks(s: &mut AppState) {
    if let Some(m) = media(s) {
        let path = m.path.clone();
        s.source.kept.entry(path).or_default().marks = [None; 2];
    }
}

/// The viewer's switch, over the picture once a source was shown in
/// this project: which it shows, the timeline or the source, and the
/// other a click away.
pub fn switch_ui(s: &mut AppState, ui: &mut egui::Ui) {
    let Some((_, last)) = s.source.last else {
        return;
    };
    let name = s
        .reframe
        .doc
        .as_ref()
        .and_then(|d| d.project.media_by_id(last))
        .map(|m| crate::proxy::file_name(&m.path));
    let Some(name) = name else {
        return;
    };
    let source = showing(s);
    ui.horizontal(|ui| {
        ui.label("Viewer:");
        if ui
            .selectable_label(!source, TIMELINE)
            .on_hover_text("Show the project at the timeline's playhead")
            .clicked()
            && source
        {
            close(s);
        }
        if ui
            .selectable_label(source, format!("{SOURCE}{name}"))
            .on_hover_text("Show this media by itself, with its own playhead, In and Out")
            .clicked()
            && !source
        {
            open(s, last);
        }
    });
}

/// The source bar's drag handle's words.
pub const DRAG: &str = "Drag to timeline";

/// The switch's words for the project.
pub const TIMELINE: &str = "Timeline";
/// The switch's words for the source, before its file's name.
pub const SOURCE: &str = "Source: ";

/// The transport bar in source mode: the source's buttons and time, its
/// In and Out, and its scrub bar with the range marked.
pub fn bar_ui(s: &mut AppState, ui: &mut egui::Ui, now: Instant) {
    let Some(m) = media(s).cloned() else {
        return;
    };
    let t = at(s).unwrap_or(Time::ZERO);
    let playing = s
        .source
        .showing
        .as_ref()
        .is_some_and(|o| o.snapshot.want_play);
    let (rate, behind) = s
        .source
        .showing
        .as_ref()
        .map_or((Rational::ONE, false), |o| {
            (o.snapshot.rate, o.snapshot.behind)
        });
    let [mark_in, mark_out] = marks(s);
    ui.horizontal(|ui| {
        let label = if playing { "Pause" } else { "Play" };
        if ui
            .button(label)
            .on_hover_text(
                s.settings
                    .shortcuts
                    .hint("Play or pause the source", Action::PlayPause),
            )
            .clicked()
        {
            s.toggle_play();
        }
        if ui
            .button("Prev")
            .on_hover_text(
                s.settings
                    .shortcuts
                    .hint("Previous frame", Action::StepBack),
            )
            .clicked()
        {
            step(s, -1);
        }
        if ui
            .button("Next")
            .on_hover_text(s.settings.shortcuts.hint("Next frame", Action::StepForward))
            .clicked()
        {
            step(s, 1);
        }
        // The cut, carried to the timeline by a drag (`crate::insert`).
        if let Some(range) = range_of(&m, [mark_in, mark_out]) {
            let handle = ui
                .add(egui::Button::new(DRAG).sense(egui::Sense::drag()))
                .on_hover_text(
                    "Drag In to Out onto the timeline: an overwrite, or an insert with Ctrl",
                );
            handle.dnd_set_drag_payload(crate::insert::CutDrag { media: m.id, range });
        }
        ui.monospace(format!(
            "{} / {}",
            format_time(t),
            format_time(m.video.duration)
        ));
        if let Ok(n) = m
            .video
            .rate
            .time_to_frame(t, spherecut_core::Rounding::Floor)
        {
            ui.monospace(format!("#{n}"));
        }
        crate::shuttle::rate_ui(ui, rate, behind);
        if s.source.looping {
            ui.monospace("Loop");
        }
        ui.separator();
        let mark = |t: Option<Time>| t.map_or_else(|| "--:--:--.---".to_owned(), format_time);
        ui.monospace(format!("In {}  Out {}", mark(mark_in), mark(mark_out)));
        if (mark_in.is_some() || mark_out.is_some())
            && ui
                .small_button("Clear")
                .on_hover_text("Clear the source's In and Out")
                .clicked()
        {
            clear_marks(s);
        }
    });
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y * 0.6);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    scrub_row(s, ui, rect, &m, t, [mark_in, mark_out], playing, now);
}

/// The source's scrub bar in `rect`: In to Out shaded, the playhead, and
/// the drag, which seeks as the window's scrub bar does.
#[expect(clippy::too_many_arguments, reason = "one row's parts, drawn once")]
fn scrub_row(
    s: &mut AppState,
    ui: &mut egui::Ui,
    rect: egui::Rect,
    m: &Media,
    t: Time,
    marks: [Option<Time>; 2],
    playing: bool,
    now: Instant,
) {
    let response = ui.interact(
        rect,
        egui::Id::unique("source-scrub-bar"),
        egui::Sense::click_and_drag(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Slider, ui.is_enabled(), "Source scrub bar")
    });
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 2.0, visuals.extreme_bg_color);
    let d = m.video.duration;
    if d <= Time::ZERO {
        return;
    }
    let secs = d.to_secs_f64();
    let x_of =
        |t: Time| rect.left() + (t.to_secs_f64() / secs).clamp(0.0, 1.0) as f32 * rect.width();
    if let Some(r) = range_of(m, marks).filter(|_| marks.iter().any(Option::is_some)) {
        let shade = egui::Rect::from_x_y_ranges(x_of(r.start)..=x_of(r.end), rect.y_range());
        painter.rect_filled(shade, 0.0, visuals.selection.bg_fill.gamma_multiply(0.6));
    }
    let x = x_of(t);
    painter.line_segment(
        [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
        egui::Stroke::new(2.0, visuals.strong_text_color()),
    );
    let last = last_frame(m);
    let time_at = |pos: egui::Pos2| {
        let f = f64::from(((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
        crate::transport::time_of_fraction(f, d).min(last)
    };
    let player = s.source.player.as_ref();
    if response.dragged()
        && let Some(pos) = response.interact_pointer_pos()
    {
        s.source.scrub.move_to(player, time_at(pos), playing, now);
    }
    if response.drag_stopped() {
        s.source.scrub.release(player, now);
    } else if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        seek(s, time_at(pos), SeekMode::Exact);
    }
}

#[cfg(test)]
mod tests {
    use spherecut_core::FrameRate;
    use spherecut_core::project::{Caps, Fingerprint, MediaVideo, Stabilize};

    use super::*;

    fn media(duration_frames: i64) -> Media {
        let rate = FrameRate::FPS_30;
        Media {
            id: MediaId(2),
            path: PathBuf::from("/tmp/take.mp4"),
            fingerprint: Fingerprint {
                bytes: 1,
                head: "0000000000000000".into(),
            },
            video: MediaVideo {
                stream: 0,
                width: 384,
                height: 192,
                rate,
                duration: rate.frame_to_time(duration_frames).unwrap(),
            },
            source: Source::Equirect {},
            caps: Caps::default(),
            stabilize: Stabilize::default(),
        }
    }

    fn at(n: i64) -> Time {
        FrameRate::FPS_30.frame_to_time(n).unwrap()
    }

    /// The range is In to Out, the media's start and end where one is
    /// unset, held to the media; none when Out isn't after In.
    #[test]
    fn the_range_is_in_to_out_or_the_whole_media() {
        let m = media(18);
        let r = |marks| range_of(&m, marks).map(|r| (r.start, r.end));
        assert_eq!(r([None, None]), Some((at(0), at(18))));
        assert_eq!(r([Some(at(3)), None]), Some((at(3), at(18))));
        assert_eq!(r([None, Some(at(9))]), Some((at(0), at(9))));
        assert_eq!(r([Some(at(3)), Some(at(9))]), Some((at(3), at(9))));
        assert_eq!(r([Some(at(3)), Some(at(40))]), Some((at(3), at(18))));
        assert_eq!(r([Some(at(9)), Some(at(9))]), None);
        assert_eq!(last_frame(&m), at(17));
    }
}
