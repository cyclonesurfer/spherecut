//! The window's playback of a sequence (m5-plan 6.1, D125): a project
//! that isn't M2's one clip at 0 plays through `playback`'s
//! [`SequencePlayer`], each presented frame drawn through its own clip's
//! view at the clip's source time and its media's camera fit.
//!
//! **Which path.** A project that [`Project::single_clip`] takes (one
//! video clip at 0 on an unmuted track, and nothing else) stays on the
//! window's one [`Player`](spherecut_playback::Player), as before M5.5:
//! the camera panes' measures, the LRV proxy, the strip's play span and
//! loop, the lock's notices and the never-blocks tests all read that
//! player's file and snapshot. Any other project plays here, and an edit
//! that changes a project from one shape to the other switches paths at
//! the playhead, playing on if it played: the one player is closed (its
//! file let go) while the sequence plays, and the sequence's two players
//! close theirs while the one player plays ([`SequencePlayer::close_at`]).
//!
//! **What the rest of the window reads.** While the sequence plays, the
//! window's [`PlayerSnapshot`](spherecut_playback::PlayerSnapshot) keeps
//! the closed player's file fields (no path, no streams, no lock) with
//! the sequence's play state over them: `want_play`, `playing`, `state`
//! and `clock`, the sequence's time, so that every pane that stands aside
//! while the viewer plays does so here too. The doc's focused clip
//! ([`Doc::focus`]) follows the clip under the playhead, unless the
//! timeline has one clip selected, so that the strip, the Inspector, the
//! keyed view and the camera panes are that clip's.
//!
//! **Each frame's picture.** An equirect media's frame is drawn with its
//! caps, as the one player's is; a camera's locked pair is stitched
//! through its source's rig, tune and gains at the frame's time, built
//! here for each media from the sides its player's streams opened with.
//! A gap and an offline clip draw black, the offline clip named on the
//! picture. Left for later slices: stabilisation (the Stabilize pane's
//! `S`) is not applied to a sequence's frames, and a media's caps are
//! those of the focused clip's media, so a cut to another capped media
//! shows its caps once that media's caps job has answered.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use spherecut_core::Time;
use spherecut_core::clock::Clock;
use spherecut_core::project::{Clip, ClipId, DualFisheye, MediaId, Project, Source};
use spherecut_media::backend::{MediaBackend, SeekMode, VideoStreamInfo};
use spherecut_media::doctor::Severity;
use spherecut_playback::LockSpec;
use spherecut_playback::{
    AudioDevice, HwPromise, HwSupport, MediaOpen, OpenHow, PlayState, PlayerConfig, PlayerEvent,
    PlayerParts, Repaint, SequenceEvent, SequencePlayer, SequencePresented, SequenceShown,
    SequenceSnapshot,
};
use spherecut_render::{DebugMode, Filter, SlotGeom, ViewParams};
use spherecut_sphere::rig::Rig;

use crate::app::AppState;
use crate::doc::Doc;
use crate::notices::{LENSES_EAC_PAIR, Notice, NoticeKind};
use crate::viewer::{DrawKey, ViewerSource};

/// What a sequence player is made of: the one player's parts, kept when
/// the app starts, for the sequence player made the first time a
/// project needs one.
pub struct SeqParts {
    pub backend: Arc<dyn MediaBackend>,
    pub clock: Arc<dyn Clock>,
    /// The window plays sound: the sequence mixes its own on the default
    /// device.
    pub audio: bool,
    /// The window player's sound, for the source view's player (M5.6).
    pub audio_out: Option<Arc<dyn spherecut_playback::AudioOutputFactory>>,
    pub repaint: Option<Repaint>,
    pub hw: Option<HwSupport>,
    pub hw_later: Option<HwPromise>,
    pub render_node: Option<PathBuf>,
}

impl std::fmt::Debug for SeqParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SeqParts")
            .field("backend", &self.backend.name())
            .field("audio", &self.audio)
            .finish_non_exhaustive()
    }
}

/// A media's rig as this module built it, with what it was built from.
#[derive(Debug)]
struct SeqRig {
    source: DualFisheye,
    sides: [u32; 2],
    /// The rig, or none when the builder refused it.
    rig: Option<Rig>,
    rev: u64,
}

/// The sequence playing in the window.
#[derive(Debug)]
pub struct SeqPlay {
    pub player: SequencePlayer,
    /// The sequence player's state, read each pass.
    pub snapshot: SequenceSnapshot,
    /// What the last present picked, held until a newer one comes: a
    /// present that returns `None` mid-sequence leaves the last picture up.
    pub presented: Option<SequencePresented>,
    /// The doc's generation and its project's revision last given.
    given: Option<(u64, u64)>,
    /// The sequence is given: false while the window plays one file, or
    /// after a sequence the player refused.
    pub live: bool,
    opens: BTreeMap<MediaId, MediaOpen>,
    /// Each media's streams as its player opened them, by their place in
    /// the open.
    infos: HashMap<MediaId, Vec<Option<VideoStreamInfo>>>,
    rigs: HashMap<MediaId, SeqRig>,
    rig_given: u64,
    /// The EAC pairs whose clips' black was said, once each.
    told: BTreeSet<MediaId>,
    /// The media whose files can't open, as the player said.
    pub offline: BTreeSet<MediaId>,
    /// The loop last given (M5.7): In to Out while Ctrl+L loops.
    looped: Option<(Time, Time)>,
}

impl SeqPlay {
    /// The loop last given to the player, In to Out: for the tests.
    #[doc(hidden)]
    pub fn looped(&self) -> Option<(Time, Time)> {
        self.looped
    }
}

/// Whether `project` plays as a sequence: anything but M2's one clip.
pub fn wants(project: &Project) -> bool {
    project.single_clip("the window").is_err()
}

/// How the window opens `media`'s file, as it opens it alone: a camera's
/// pair locked in its source's order, any other media's video stream.
fn open_of(m: &spherecut_core::project::Media) -> MediaOpen {
    let how = match &m.source {
        Source::DualFisheye(d) => OpenHow::Locked {
            streams: d.tracks.map(|t| t as usize),
            lock: LockSpec::default(),
        },
        _ => OpenHow::Streams(vec![Some(m.video.stream as usize)]),
    };
    MediaOpen {
        path: m.path.clone(),
        how,
    }
}

fn opens_of(project: &Project) -> BTreeMap<MediaId, MediaOpen> {
    project.media().iter().map(|m| (m.id, open_of(m))).collect()
}

/// `t` moved by `+ to − from`, or `t` when that overflows.
fn shift(t: Time, from: Time, to: Time) -> Time {
    t.checked_sub(from)
        .and_then(|d| to.checked_add(d))
        .unwrap_or(t)
}

/// Sequence time `t` in `clip`'s source time, held to its source.
pub fn source_of(clip: &Clip, t: Time) -> Time {
    shift(t, clip.at, clip.source.start).clamp(clip.source.start, clip.source.end)
}

/// `clip`'s source time `t` in the sequence's time.
pub fn sequence_of(clip: &Clip, t: Time) -> Time {
    shift(t, clip.source.start, clip.at).max(Time::ZERO)
}

impl AppState {
    /// Whether the window plays a sequence now.
    pub fn sequence_mode(&self) -> bool {
        self.seq.as_ref().is_some_and(|q| q.live)
    }

    /// The sequence's playhead: the time of the frame on screen while
    /// paused, the clock's while playing. `None` with no sequence.
    pub fn sequence_time(&self) -> Option<Time> {
        let q = self.seq.as_ref().filter(|q| q.live)?;
        if q.snapshot.playing {
            return Some(q.snapshot.time);
        }
        Some(q.presented.as_ref().map_or(q.snapshot.time, |p| p.time))
    }

    /// The sequence's length: the latest clip end.
    pub fn sequence_duration(&self) -> Option<Time> {
        let doc = self.reframe.doc.as_ref()?;
        self.sequence_mode()
            .then(|| doc.project.the_sequence().end())
    }

    /// Runs `f` with the doc's focus on the clip on screen, whose keys
    /// give the picture's view and take its changes and Alt+K, and puts
    /// the panes' focus (the clip selected, else the one on screen) back
    /// after: the M5.5 review's finding 1. A project of one clip runs `f`
    /// as it is. `None`, without running `f`, while a sequence shows no
    /// clip: a gap, an offline clip, or nothing yet; and while the viewer
    /// shows a source (M5.6).
    pub(crate) fn on_picture<R>(&mut self, f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
        // The source view shows no clip: its view is a look-around (M5.6).
        if crate::source_view::showing(self) {
            return None;
        }
        if !self.sequence_mode() {
            return Some(f(self));
        }
        let shown = shown_clip(self)?;
        let was = self.reframe.doc.as_mut()?.focus.replace(shown);
        let out = f(self);
        if let Some(doc) = &mut self.reframe.doc {
            doc.focus = was;
        }
        Some(out)
    }

    /// The media of the source shown (M5.6), else of the clip on screen in
    /// a sequence, else the doc's: the media whose caps the picture draws.
    pub(crate) fn picture_media(&self) -> Option<&spherecut_core::project::Media> {
        if let Some(m) = crate::source_view::media(self) {
            return Some(m);
        }
        let doc = self.reframe.doc.as_ref()?;
        if !self.sequence_mode() {
            return doc.media();
        }
        let clip = doc.project.clip(shown_clip(self)?)?;
        doc.project.media_by_id(clip.media)
    }

    /// The source time of the focused clip at the sequence's playhead:
    /// the frame on screen's media time when it is that clip's, else the
    /// playhead mapped into the clip's source and held to it. `None` with
    /// no sequence.
    pub(crate) fn sequence_frame_time(&self) -> Option<Time> {
        let q = self.seq.as_ref().filter(|q| q.live)?;
        let doc = self.reframe.doc.as_ref()?;
        let clip = doc.clip();
        if let Some(SequenceShown::Clip { clip: c, time, .. }) =
            q.presented.as_ref().map(|p| &p.shown)
            && *c == clip.id
        {
            return Some(*time);
        }
        Some(source_of(clip, self.sequence_time()?))
    }

    /// Seek the sequence to its time `t`.
    pub fn seek_sequence(&mut self, t: Time, mode: SeekMode) {
        self.end_look();
        if let Some(q) = self.seq.as_ref().filter(|q| q.live) {
            q.player.seek_at(t.max(Time::ZERO), mode, Instant::now());
        }
    }
}

/// The sequence player made from `parts` for `project`'s media, or why
/// not, with its sound on the default device when the window plays
/// sound.
fn start(
    parts: &SeqParts,
    gpu: &spherecut_render::Gpu,
    config: PlayerConfig,
    opens: BTreeMap<MediaId, MediaOpen>,
) -> Result<SequencePlayer, spherecut_playback::PlayerError> {
    let p = PlayerParts {
        backend: parts.backend.clone(),
        gpu: gpu.clone(),
        clock: parts.clock.clone(),
        audio: None,
        repaint: parts.repaint.clone(),
        hw: parts.hw.clone(),
        hw_later: parts.hw_later.clone(),
        render_node: parts.render_node.clone(),
    };
    if parts.audio {
        SequencePlayer::with_audio(p, config, opens, AudioDevice::Default)
    } else {
        SequencePlayer::new(p, config, opens)
    }
}

/// The path followed, once a pass after the project's jobs: a project
/// that plays as a sequence is given to the sequence player (made the
/// first time), the one player closed, at the playhead; one that no
/// longer does goes back to the one player at the playhead; an edit,
/// undo or redo gives the sequence again (the player plays on where the
/// run under the playhead is kept). The sequence's events and state are
/// taken, and its play state laid over the window's snapshot. Never
/// waits.
pub(crate) fn tick(s: &mut AppState) {
    let now = Instant::now();
    let want = s.reframe.doc.as_ref().is_some_and(|d| wants(&d.project));
    let live = s.sequence_mode();
    if want && !live {
        switch_in(s, now);
    } else if !want && live {
        switch_out(s, now);
    }
    if !s.sequence_mode() {
        // Where the one clip sits, for a switch the next edit makes.
        s.seq_map = s
            .reframe
            .doc
            .as_ref()
            .map(|d| (d.clip().at, d.clip().source.start));
        return;
    }
    give(s, now);
    events(s);
    let Some(q) = &mut s.seq else {
        return;
    };
    q.snapshot = q.player.snapshot();
    let busy = q
        .snapshot
        .players
        .iter()
        .any(|p| matches!(p.state, PlayState::Opening | PlayState::Seeking));
    let snap = &mut s.snapshot;
    snap.want_play = q.snapshot.want_play;
    snap.playing = q.snapshot.playing;
    snap.at_end = q.snapshot.at_end;
    snap.clock = q.snapshot.time;
    snap.rate = q.snapshot.rate;
    snap.behind = q.snapshot.behind;
    snap.state = if q.snapshot.playing {
        PlayState::Playing
    } else if busy {
        PlayState::Seeking
    } else {
        PlayState::Paused
    };
    sync_loop(s);
    sync_rigs(s);
}

/// The loop the sequence player keeps to (M5.7): while Ctrl+L loops, the
/// sequence's saved In to Out (M5.9), or its start and end where either
/// isn't set or they mark none of it (an In past the end).
fn sync_loop(s: &mut AppState) {
    let end = s.sequence_duration();
    let [mark_in, mark_out] = crate::timeline_pane::marks(s);
    let want = end.filter(|_| s.reframe.looping).map(|end| {
        let span = (
            mark_in.unwrap_or(Time::ZERO),
            mark_out.unwrap_or(end).min(end),
        );
        if span.0 < span.1 {
            span
        } else {
            (Time::ZERO, end)
        }
    });
    let Some(q) = &mut s.seq else {
        return;
    };
    if q.looped != want {
        q.player.set_loop(want);
        q.looped = want;
    }
}

/// The window's one player closed and the sequence given, at the one
/// clip's playhead mapped into the sequence (the sequence's start for a
/// project just opened), playing on if it played.
fn switch_in(s: &mut AppState, now: Instant) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let project = doc.project.clone();
    let generation = s.reframe.generation();
    // The playhead of the file the one player showed, in the sequence.
    let had = s.player_file().is_some();
    let play = had && s.snapshot.want_play;
    let at = match (had, s.seq_map) {
        (true, Some((at, start))) => shift(s.frame_time(), start, at).max(Time::ZERO),
        _ => Time::ZERO,
    };
    if s.seq.is_none() {
        let Some(parts) = &s.seq_parts else {
            return;
        };
        let config = s
            .player
            .as_ref()
            .map(spherecut_playback::Player::config)
            .unwrap_or_default();
        match start(parts, &s.gpu, config, opens_of(&project)) {
            Ok(player) => {
                let snapshot = player.snapshot();
                s.seq = Some(SeqPlay {
                    player,
                    snapshot,
                    presented: None,
                    given: None,
                    live: false,
                    opens: BTreeMap::new(),
                    infos: HashMap::new(),
                    rigs: HashMap::new(),
                    rig_given: 0,
                    told: BTreeSet::new(),
                    offline: BTreeSet::new(),
                    looped: None,
                });
            }
            Err(e) => {
                tracing::error!(error = %e, "the sequence player can't start");
                s.notices.push(
                    Notice::new(
                        NoticeKind::GpuFailed,
                        Severity::Error,
                        "The sequence can't be played",
                    )
                    .impact(e.message),
                );
                s.seq_parts = None;
                return;
            }
        }
    }
    // The one player lets its file go, with the file's notices.
    if let Some(p) = &s.player {
        p.close();
    }
    s.forget_file();
    s.info.close();
    s.reframe.span_reset();
    let Some(q) = &mut s.seq else {
        return;
    };
    q.live = true;
    q.given = None;
    q.presented = None;
    q.offline.clear();
    let opens = opens_of(&project);
    q.player.set_opens(opens.clone(), now);
    q.opens = opens;
    match q.player.set_sequence(project.the_sequence(), now) {
        Ok(()) => {
            q.given = Some((generation, project.revision()));
            q.player.seek_at(at, SeekMode::Exact, now);
            if play {
                q.player.play_at(now);
            }
        }
        Err(e) => refused(&mut s.notices, &e),
    }
}

/// The sequence closed and the one clip's file opened in the window's
/// one player, at the sequence's playhead mapped into the clip's
/// source, playing on if it played; nothing with no project (closed).
fn switch_out(s: &mut AppState, now: Instant) {
    let t = s.sequence_time().unwrap_or(Time::ZERO);
    let play = s.snapshot.want_play;
    if let Some(q) = &mut s.seq {
        q.player.close_at(now);
        q.live = false;
        q.given = None;
        q.presented = None;
        q.rigs.clear();
        q.told.clear();
        q.infos.clear();
        q.offline.clear();
    }
    s.snapshot = s
        .player
        .as_ref()
        .map(spherecut_playback::Player::snapshot)
        .unwrap_or_default();
    s.notices.retain(|k| *k != NoticeKind::MediaOffline);
    let Some(doc) = &mut s.reframe.doc else {
        return;
    };
    doc.focus = None;
    let clip = doc.clip().clone();
    let Some(media) = doc.media().cloned() else {
        return;
    };
    match &media.source {
        Source::DualFisheye(d) => s.open_pair(media.path.clone(), d.tracks.map(|t| t as usize)),
        _ => s.open_media(media.path.clone(), vec![Some(media.video.stream as usize)]),
    }
    let at = source_of(&clip, t);
    if let Some(p) = &s.player {
        if at > Time::ZERO {
            p.seek(at, SeekMode::Exact);
        }
        if play {
            p.play();
        }
    }
}

/// The sequence given again when the doc or its project changed: the
/// opens first, for media an edit added, then the sequence; a doc opened
/// afresh starts at the sequence's start.
fn give(s: &mut AppState, now: Instant) {
    let generation = s.reframe.generation();
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let Some(q) = &mut s.seq else {
        return;
    };
    let key = (generation, doc.project.revision());
    if q.given == Some(key) {
        return;
    }
    let fresh = q.given.is_none_or(|(g, _)| g != generation);
    let opens = opens_of(&doc.project);
    if opens != q.opens {
        // A media whose open changed, its path relinked (D129), is tried
        // again, and its offline notice goes once none is left; while one
        // is, a notice that named one relinked names it instead (the M5.8
        // review's seventh finding).
        q.offline.retain(|m| q.opens.get(m) == opens.get(m));
        let named = match s
            .notices
            .get(&NoticeKind::MediaOffline)
            .and_then(|n| n.action)
        {
            Some(crate::notices::NoticeAction::Relink(m)) => Some(m),
            _ => None,
        };
        match q.offline.first() {
            None => s.notices.retain(|k| *k != NoticeKind::MediaOffline),
            Some(left) if named.is_some_and(|m| !q.offline.contains(&m)) => {
                let path = doc.project.media_by_id(*left).map(|m| m.path.as_path());
                s.notices.push(offline_notice(*left, path));
            }
            Some(_) => {}
        }
        q.player.set_opens(opens.clone(), now);
        q.opens = opens;
    }
    match q.player.set_sequence(doc.project.the_sequence(), now) {
        Ok(()) => {
            if fresh {
                q.player.seek_at(Time::ZERO, SeekMode::Exact, now);
            }
        }
        Err(e) => refused(&mut s.notices, &e),
    }
    q.given = Some(key);
}

/// A sequence the player refused, as a notice.
fn refused(notices: &mut crate::notices::Notices, e: &spherecut_playback::PlayerError) {
    notices.push(
        Notice::new(
            NoticeKind::Project,
            Severity::Error,
            "The sequence can't be played",
        )
        .impact(e.message.clone()),
    );
}

/// The sequence's events: each media's streams as they open, and a file
/// that can't open as a notice that names it.
fn events(s: &mut AppState) {
    let Some(q) = &mut s.seq else {
        return;
    };
    let mut offline = Vec::new();
    for e in q.player.events() {
        match e {
            SequenceEvent::Player {
                media: Some(media),
                event: PlayerEvent::Opened { stream, info },
                ..
            } => {
                let infos = q.infos.entry(media).or_default();
                if infos.len() <= stream {
                    infos.resize(stream + 1, None);
                }
                infos[stream] = Some(*info);
            }
            SequenceEvent::Offline { media } => {
                q.offline.insert(media);
                offline.push(media);
            }
            _ => {}
        }
    }
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    for media in offline {
        let path = doc.project.media_by_id(media).map(|m| m.path.as_path());
        s.notices.push(offline_notice(media, path));
    }
}

/// An offline clip's notice, for `media` at `path`, with Relink….
fn offline_notice(media: MediaId, path: Option<&std::path::Path>) -> Notice {
    let path = path.map(|p| p.display().to_string()).unwrap_or_default();
    Notice::new(
        NoticeKind::MediaOffline,
        Severity::Error,
        "A clip's video can't be opened",
    )
    .impact(format!("{path} can't be opened; its clips show black"))
    .fix(format!(
        "Relink… to point it at the file where it is now, or put the video back at {path} and \
         open the project again"
    ))
    .action(crate::notices::NoticeAction::Relink(media))
}

/// Each camera media's rig built again when its source or its sides
/// changed; a refusal leaves none (its clips draw black) and says so once.
fn sync_rigs(s: &mut AppState) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let Some(q) = &mut s.seq else {
        return;
    };
    for m in doc.project.media() {
        // An EAC pair's clips draw black, said once (review finding 13).
        if let Source::EacPair(_) = &m.source
            && q.told.insert(m.id)
        {
            s.notices.push(
                Notice::new(
                    NoticeKind::Lenses,
                    Severity::Warning,
                    "A clip's video can't be drawn",
                )
                .impact(format!(
                    "{}: {LENSES_EAC_PAIR}; its clips show black",
                    crate::proxy::file_name(&m.path)
                )),
            );
        }
        let Source::DualFisheye(d) = &m.source else {
            continue;
        };
        let Some(infos) = q.infos.get(&m.id) else {
            continue;
        };
        // The pair opens in the source's order: stream k is track k.
        let side = |k: usize| infos.get(k)?.as_ref().map(|i| i.size.0);
        let (Some(a), Some(b)) = (side(0), side(1)) else {
            continue;
        };
        let sides = [a, b];
        let same = q
            .rigs
            .get(&m.id)
            .is_some_and(|r| r.source == **d && r.sides == sides);
        if same {
            continue;
        }
        let rig = match d.rig(sides) {
            Ok(rig) => Some(rig),
            Err(e) => {
                s.notices.push(
                    Notice::new(
                        NoticeKind::Rig,
                        Severity::Warning,
                        "A clip's camera lenses can't be stitched",
                    )
                    .impact(format!(
                        "{}: {e}; its clips show black",
                        crate::proxy::file_name(&m.path)
                    )),
                );
                None
            }
        };
        q.rig_given += 1;
        q.rigs.insert(
            m.id,
            SeqRig {
                source: (**d).clone(),
                sides,
                rig,
                rev: q.rig_given,
            },
        );
    }
}

/// What the sequence shows now, picked once a pass: held when the
/// player has nothing newer, and the doc's focus moved to the clip on
/// screen unless the timeline has one clip selected. Never waits.
pub(crate) fn present(s: &mut AppState, now: Instant) {
    let Some(q) = s.seq.as_mut().filter(|q| q.live) else {
        return;
    };
    if let Some(p) = q.player.present(now) {
        q.presented = Some(p);
    }
    let on_screen = match q.presented.as_ref().map(|p| &p.shown) {
        Some(SequenceShown::Clip { clip, .. } | SequenceShown::Offline { clip, .. }) => Some(*clip),
        _ => None,
    };
    // The panes' focus: the clip selected, else the one on screen. It
    // moves without ending anything (review finding 14): the picture's
    // view and its edits follow the clip on screen (`on_picture`), and
    // while a pane has a number, a curve, a drag or a seam drag under way
    // the focus waits, so that a cut while playing lets go of nothing.
    let focus = s.timeline.focus().or(on_screen);
    if let Some(focus) = focus
        && !panes_busy(s)
        && let Some(doc) = &mut s.reframe.doc
        && doc.focus != Some(focus)
    {
        doc.focus = Some(focus);
    }
}

/// Whether a pane that shows the focused clip has something under way:
/// a number being changed in the Inspector or the Stitch pane, a drag
/// of the curves or of the strip, or a seam drag.
pub(crate) fn panes_busy(s: &AppState) -> bool {
    let r = &s.reframe;
    r.inspector.editing.is_some()
        || r.stitch.editing.is_some()
        || r.curves.dragging()
        || r.strip.dragging()
        || s.view_held()
}

/// The offline clip on screen's media file's name, for the picture.
pub(crate) fn offline_name(s: &AppState) -> Option<String> {
    let q = s.seq.as_ref().filter(|q| q.live)?;
    let SequenceShown::Offline { media, .. } = q.presented.as_ref()?.shown else {
        return None;
    };
    let doc = s.reframe.doc.as_ref()?;
    let m = doc.project.media_by_id(media)?;
    Some(m.path.file_name().map_or_else(
        || m.path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    ))
}

/// Whether the sequence shows black now: a gap, an offline clip, or a
/// clip no surface draws ([`unshowable`]).
pub fn black(s: &AppState) -> bool {
    let gap = s.seq.as_ref().filter(|q| q.live).is_some_and(|q| {
        matches!(
            q.presented.as_ref().map(|p| &p.shown),
            Some(SequenceShown::Gap | SequenceShown::Offline { .. })
        )
    });
    gap || unshowable(s).is_some()
}

/// The clip on screen's media file's name and why the window draws it
/// black, when no surface draws it: an EAC pair, or a camera's pair whose
/// rig was refused (review finding 13). A pair whose sides aren't known
/// yet is still opening, and isn't.
pub fn unshowable(s: &AppState) -> Option<(String, &'static str)> {
    let q = s.seq.as_ref().filter(|q| q.live)?;
    let SequenceShown::Clip { media, .. } = &q.presented.as_ref()?.shown else {
        return None;
    };
    let m = s.reframe.doc.as_ref()?.project.media_by_id(*media)?;
    let why = match &m.source {
        Source::EacPair(_) => "a camera's two EAC tracks, which the window doesn't draw",
        Source::DualFisheye(_) if q.rigs.get(media).is_some_and(|r| r.rig.is_none()) => {
            "the rig its lenses would be stitched through can't be built"
        }
        _ => return None,
    };
    Some((crate::proxy::file_name(&m.path), why))
}

/// The sequence's picture through `view`: the frame on screen with its
/// media's caps, or a camera's pair stitched through its media's rig at
/// the frame's gains, keyed by the player it came from, so that two
/// players' frames of one slot and time are never taken for each other.
/// `None` in a gap, an offline clip, a pair without both lenses at one
/// time or without a rig, and before the first frame.
pub(crate) fn picture(
    s: &AppState,
    view: ViewParams,
    filter: Filter,
    debug: DebugMode,
) -> Option<(ViewerSource, DrawKey)> {
    let q = s.seq.as_ref().filter(|q| q.live)?;
    let SequenceShown::Clip {
        side,
        media,
        presented,
        ..
    } = &q.presented.as_ref()?.shown
    else {
        return None;
    };
    let source = 1 + *side as u64;
    let doc = s.reframe.doc.as_ref()?;
    let m = doc.project.media_by_id(*media)?;
    let (caps, caps_rev) = crate::caps::of_media(s, Some(*media));
    match &m.source {
        Source::DualFisheye(d) => {
            let lens = |k: usize| presented.frames.iter().find(|f| f.stream == k);
            let (a, b) = (lens(0)?, lens(1)?);
            if a.frame.time != b.frame.time {
                return None;
            }
            let r = q.rigs.get(media)?;
            let rig = r.rig.as_ref()?;
            let gains = d.gains.at(a.frame.time);
            let slots = [SlotGeom::of(&a.gpu), SlotGeom::of(&b.gpu)];
            let uniform = spherecut_render::rig::pack(rig, slots, gains).ok()?;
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
                    source,
                },
            ))
        }
        Source::Equirect {} => {
            let f = presented.frames.first()?;
            let key = DrawKey {
                source,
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
        // An EAC pair isn't drawn by any surface yet.
        Source::EacPair(_) => None,
    }
}

/// The doc's clip under the sequence's playhead, for a test.
#[doc(hidden)]
pub fn shown_clip(s: &AppState) -> Option<ClipId> {
    let q = s.seq.as_ref().filter(|q| q.live)?;
    match q.presented.as_ref()?.shown {
        SequenceShown::Clip { clip, .. } => Some(clip),
        _ => None,
    }
}

/// The doc's focused clip, for a test.
#[doc(hidden)]
pub fn focus(doc: &Doc) -> ClipId {
    doc.clip().id
}
