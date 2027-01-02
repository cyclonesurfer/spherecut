//! The LRV proxy in the window (M3 plan 15, D71 and D80): the lookup in
//! the Info pane's probe job, which finds the LRV beside a camera's master
//! by name and has camera's `verify_companion` check its record 4; the
//! switch to the proxy, as a lock group of two members over the LRV's one
//! stream, each showing its half by media's half rule on camera's table
//! (`media::lrv::columns_of`, on the camera the master's probe read and
//! the order the pair opened in, before the project is made and after),
//! once the master pair has opened and locked, both lenses' infos are in
//! and the making has read the first, which can be before the project
//! exists (the project is made on the master's info either way), and
//! never for a master whose lenses don't lock, which stays its lenses
//! with the lock's notice; every reading Pat steps, marks or sees on the
//! master's frame grid; the proxies setting and the View menu's toggle,
//! which reopen the player at the same time with no edit; the notices;
//! and an LRV opened alone.
//!
//! What the module holds, by M3 plan 15 and D71: what the lookup found of
//! a file's LRV ([`Found`]) and the fit's rule that an LRV must keep to
//! play in its master's place ([`fit`]); the proxy in force ([`Open`]);
//! the time map's reading of the master's frame grid
//! ([`master_frame_at`]); and the notices, each in words of its own: the
//! fallback's offer of the LRV ([`fallback_notice`]), an LRV missing, not
//! verified or unfit ([`missing_notice`]), and one that couldn't be opened
//! ([`failed_notice`]). The project and the export never see the LRV: a
//! project made with proxies on is the master's, and the export decodes
//! the master (D68, D69).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use spherecut_camera::insta360::{NameRole, companions};
use spherecut_core::{FrameRate, Rational, Rounding, Time};
use spherecut_media::Source;
use spherecut_media::backend::{SeekMode, VideoStreamInfo};
use spherecut_media::camera::{companion_path, verify_companion};
use spherecut_media::doctor::Severity;
use spherecut_media::lrv::{LrvFrames, columns_of, lrv_frames, master_frames};
use spherecut_media::mp4::track_timing;
use spherecut_media::probe::{ProbeReport, StreamKind, probe};
use spherecut_playback::{LockSnapshot, LockSpec, LockStatus, StreamStatus};
use spherecut_sphere::rig::{Rig, Tune};

use crate::app::AppState;
use crate::notices::{Notice, NoticeAction, NoticeKind, lock_words};
use crate::settings::Proxies;

/// The title of every notice of a file's LRV that doesn't play
/// ([`NoticeKind::ProxyMissing`]).
pub const NO_PROXY: &str = "No proxy for this file";

/// What the proxies toggle, turned on, says of a file whose name implies
/// no LRV.
pub const NO_LRV: &str = "this file has no LRV: only an Insta360 master's name implies one";

/// What a file's LRV is, as the lookup found it, for the master the
/// player holds or an LRV opened alone (M3 plan 15, D71, D80). Only
/// [`Found::Verified`] plays in its master's place: an LRV paired by name
/// only is not played (open question 2), as M3.15's `lrv_of` requires of
/// the LRV it analyses.
#[derive(Debug, Clone, PartialEq)]
pub enum Found {
    /// The file's name implies no LRV: camera's `companion_path` gives
    /// none, for a file with no trailer, a name that isn't an Insta360
    /// camera's, or lens 1's file of a two-file camera.
    None,
    /// The name implies an LRV, `name`, that isn't beside the master.
    Missing { name: String },
    /// The LRV `name` is beside the master but camera's
    /// `verify_companion` didn't verify it as the master's copy, for
    /// `why`: paired by name only (M3 plan 5.4's "with a notice").
    NameOnly { name: String, why: String },
    /// The LRV `name` is verified, but can't play in the master's place,
    /// for `why`: its picture, rate or count isn't the X5's rule's
    /// ([`fit`]), or its tables can't be read.
    Unfit { name: String, why: String },
    /// The LRV that plays in its master's place.
    Verified(Lrv),
    /// The file is itself an LRV (D80): its master by name, and whether
    /// that master is beside it and verified as its recording's.
    Lone { master: PathBuf, verified: bool },
}

/// A verified LRV that fits its master (M3 plan 15, D71).
#[derive(Debug, Clone, PartialEq)]
pub struct Lrv {
    /// The LRV's file.
    pub path: PathBuf,
    /// Its one video stream's index in the file.
    pub stream: usize,
    /// Each half's side in pixels: the picture's height, half its width.
    pub side: u32,
    /// Its own frame rate.
    pub rate: FrameRate,
    /// Its frames against the master's: r master frames to one LRV
    /// frame, and its count (media's [`lrv_frames`]).
    pub frames: LrvFrames,
    /// The LRV's lateness against its master: how much later than the
    /// master's lens 0 the LRV's first frame is shown, positive when the
    /// LRV starts later, as `media::lrv::lrv_frame_at` reads it.
    /// `Time::ZERO` by the tables on Pat's seven pairs (M3 plan 4.3's
    /// P-TRK, its LRV clause; PROGRESS.md's LRV sentence), which
    /// `lrv_matches_master`'s record settles by the pixels; a constant
    /// other than 0 enters only by a reviewed change with a test (duty
    /// 118), and never by pair. Two readers take it as zero and are right
    /// only at offset zero, which every pair has: the play span, which
    /// `AppState::sync_span` hands the player as the trim's master clip
    /// times, and the scrub bar's shading of the cache, which
    /// `transport::scrub_row` draws from the player's cached times on the
    /// master's bar. Duty 118's change must map both, the span's ends
    /// through `to_player` and the cached times back by the offset (the
    /// M3.14 fix round's L19).
    pub offset: Time,
}

/// The proxy in force for the master the player held (M3 plan 15, D71).
#[derive(Debug, Clone)]
pub struct Open {
    /// The master's path, which every reader keyed on the open file
    /// reads in the LRV's place.
    pub master: PathBuf,
    /// The LRV it plays.
    pub lrv: Lrv,
    /// The source's tracks, in the source's order, as the master pair
    /// was opened.
    pub tracks: [usize; 2],
    /// The columns, `(first column, width)` by member, the group was
    /// opened with.
    pub columns: [(u32, u32); 2],
    /// The master's stream info for `tracks[0]` as the player reported
    /// it before the switch: the grid every reading keeps. `None` only
    /// under `Controls::make_from_the_proxy`, which switches before the
    /// master's infos land; every reader then takes the first stream's,
    /// as it does with no proxy.
    pub master_info: Option<VideoStreamInfo>,
    /// The master pair's sides, by `tracks`, from the master's stream
    /// infos before the switch, as `pair_sides` reads them while the
    /// master plays: what Estimate distance's rig is built at while the
    /// LRV plays (`master_rig`), since it decodes the master's own
    /// frames and the viewer's rig is at the LRV halves'. `None` only
    /// under `Controls::make_from_the_proxy`, which switches before the
    /// master's infos land.
    pub master_sides: Option<[u32; 2]>,
    /// The LRV's open failed: the master plays, and no switch to the LRV
    /// is made again for this file.
    pub failed: bool,
}

/// Whether an LRV of `size` (width, height), at `rate` with `frames`
/// frames, plays in the place of a master at `master_rate` with
/// `master_frames` (M3 plan 15, D71): its width twice its height, its
/// half (the height) even, a master with frames, the master's rate its
/// own times 1, 2 or 4 ([`lrv_frames`]), and its frames that rule's
/// count. The counts come from the tracks' tables, never from the
/// trailer (M3 plan amendment 4). Why not, in words after M3.15's
/// `lrv_of`, otherwise; the rates are printed to two places. A master of
/// no frames is refused in words of its own, before the rule, which has
/// no pair for it and would otherwise be read as a rate that doesn't
/// divide (the M3.14 fix round's L18).
pub fn fit(
    master_rate: FrameRate,
    master_frames: u64,
    size: (u32, u32),
    rate: FrameRate,
    frames: u64,
) -> Result<LrvFrames, String> {
    let (w, h) = size;
    if h == 0 || u64::from(w) != 2 * u64::from(h) {
        return Err(format!(
            "its picture is {w} × {h}, not two halves side by side"
        ));
    }
    if h % 2 != 0 {
        return Err(format!("its half, {h}, is odd"));
    }
    if master_frames == 0 {
        return Err("its master has no frames".to_owned());
    }
    let Some(f) = lrv_frames(master_rate, master_frames, rate) else {
        return Err(format!(
            "its rate, {:.2} fps, isn't the master's {:.2} fps over 1, 2 or 4",
            rate.to_f64(),
            master_rate.to_f64()
        ));
    };
    if frames != f.count {
        return Err(format!(
            "it holds {frames} frames, where the master's {master_frames} at r {} make {}",
            f.r, f.count
        ));
    }
    Ok(f)
}

/// The master frame, at `rate`, whose interval holds master clip time
/// `clock` + `offset`: `clock` the player's time on the LRV and `offset`
/// the LRV's lateness ([`Lrv::offset`]), floored to the master's grid in
/// core's exact rationals (M3 plan 15's time map). `None` when the sum
/// overflows or is before 0.
pub fn master_frame_at(clock: Time, rate: FrameRate, offset: Time) -> Option<i64> {
    let t = clock.checked_add(offset).ok()?;
    if t < Time::ZERO {
        return None;
    }
    rate.time_to_frame(t, Rounding::Floor).ok()
}

/// Stream `stream`'s notice that its `from` decoding went on in software
/// for `reason` (D14): with `offer`, the name of a verified LRV that
/// would play in the master's place while proxies are off, the notice
/// says so and has a button that plays it ([`NoticeAction::PlayProxy`],
/// M3 plan 9's offer); without, the notice the window has always raised.
pub fn fallback_notice(stream: usize, from: &str, reason: &str, offer: Option<&str>) -> Notice {
    let n = Notice::new(
        NoticeKind::Fallback(stream),
        Severity::Warning,
        format!("{from} decoding went on in software"),
    );
    match offer {
        None => n.impact(format!("{reason}; playback may be slow")),
        Some(name) => n
            .impact(format!(
                "{reason}; playback may be slow{OFFER_HEAD}{name}, plays in real time"
            ))
            .action(NoticeAction::PlayProxy),
    }
}

/// Where [`fallback_notice`]'s offer begins in its impact, which the
/// offer's taking back cuts it at.
const OFFER_HEAD: &str = "; its LRV, ";

/// Whether a notice of `kind` is the player's, raised by an open and gone
/// with it, so that the switch to or from the proxy takes it down before
/// the new open raises its own: the decoders' and the lock's, the audio's
/// and the cache's, and those `crate::panes::stream_notices` raises of an
/// opened stream. The rest stay: the Lenses, Profile and ProxyMissing
/// notices, the project's and the source's, and the machine's.
pub fn per_open(kind: &NoticeKind) -> bool {
    use NoticeKind as K;
    matches!(
        kind,
        K::Fallback(_)
            | K::OpenFailed(_)
            | K::DecodeFailed(_)
            | K::UploadFailed
            | K::LockRefused
            | K::LensShort
            | K::NoAudio
            | K::AudioFailed
            | K::CacheTooSmall
            | K::NotEquirect
            | K::Stereo
            | K::Hdr
            | K::Pose
            | K::ColorAssumed
    )
}

/// What the proxies toggle says, turned on, of the file the player holds,
/// `found` its LRV as the lookup found it: [`missing_notice`] as
/// toggled. Nothing while the probe hasn't answered.
pub fn asked(found: Option<&Found>) -> Option<Notice> {
    missing_notice(found?, true)
}

/// The notice of a file's LRV that doesn't play, `toggled` when the
/// proxies were just turned on and otherwise for a plain open with
/// proxies on: a name that implies no LRV and an LRV that isn't there say
/// so only when toggled, as a note; one not verified or unfit warns
/// either way; one that plays, and an LRV opened alone, say nothing here.
pub fn missing_notice(found: &Found, toggled: bool) -> Option<Notice> {
    let notice = |severity, impact: String| {
        Some(Notice::new(NoticeKind::ProxyMissing, severity, NO_PROXY).impact(impact))
    };
    match found {
        Found::None if toggled => notice(Severity::Info, NO_LRV.to_owned()),
        Found::Missing { name } if toggled => notice(Severity::Info, missing_words(name)),
        Found::None | Found::Missing { .. } => None,
        Found::NameOnly { name, why } => notice(Severity::Warning, name_only_words(name, why)),
        Found::Unfit { name, why } => notice(Severity::Warning, unfit_words(name, why)),
        Found::Verified(_) | Found::Lone { .. } => None,
    }
}

/// The notice of an LRV, `name`, whose open failed `how`, for `why`
/// ([`failure_reason`]): the master plays in its place.
pub fn failed_notice(name: &str, how: Failed, why: &str) -> Notice {
    Notice::new(NoticeKind::ProxyMissing, Severity::Warning, NO_PROXY)
        .impact(failed_words(name, how, why))
}

/// [`Found::Missing`]'s words.
pub fn missing_words(name: &str) -> String {
    format!("{name} isn't beside it: the master plays")
}

/// [`Found::NameOnly`]'s words.
pub fn name_only_words(name: &str, why: &str) -> String {
    format!("{name} isn't verified as its copy: {why}; the master plays")
}

/// [`Found::Unfit`]'s words.
pub fn unfit_words(name: &str, why: &str) -> String {
    format!("{name} can't play in its place: {why}; the master plays")
}

/// [`failed_notice`]'s words.
pub fn failed_words(name: &str, how: Failed, why: &str) -> String {
    match how {
        Failed::Open => format!("{name} couldn't be opened: {why}; the master plays"),
        Failed::Slots => format!("{name} stopped playing: {why}; the master plays"),
        Failed::Unpaired => {
            format!("{name} couldn't be played in its master's place: {why}; the master plays")
        }
    }
}

/// How an LRV's open failed, which its notice's words follow
/// ([`failed_notice`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failed {
    /// It couldn't be opened, or a member failed before its first frame:
    /// the lock's "open", or an OpenFailed notice.
    Open,
    /// The GPU's memory ran short of the frames its pair needs: the
    /// lock's "slots", which the player gives only a group that has
    /// locked, so the LRV played first.
    Slots,
    /// The player wouldn't take its two members as a pair, for another of
    /// the lock's fields ("timing" among them).
    Unpaired,
}

/// Why the LRV's open failed, from what the pass holds, or `None` while
/// it hasn't (M3 plan 15, D71): `lock` the player's group, `on_lrv`
/// whether the player holds the LRV, `streams` its streams' status and
/// `notices` the window's. It failed when the group refused while the
/// player holds the LRV, or an OpenFailed notice is up. Why, in the
/// player's words and never the lock field's name: for "open", the error
/// a member failed with ([`StreamStatus::error`], which the player sets
/// under the lock that refuses the group, so it is there whenever the
/// refusal is), else the impact of an OpenFailed or a DecodeFailed
/// notice, else the lock's words for "open"; for "slots" and every other
/// field, the lock's words (`crate::notices::lock_words`); and with no
/// refusal, the OpenFailed notice's impact.
pub fn failure_reason(
    lock: Option<&LockSnapshot>,
    on_lrv: bool,
    streams: &[StreamStatus],
    notices: &[Notice],
) -> Option<(Failed, String)> {
    use spherecut_playback::lock::field;
    let impact = |open_only: bool| {
        notices
            .iter()
            .find(|n| match n.kind {
                NoticeKind::OpenFailed(_) => true,
                NoticeKind::DecodeFailed(_) => !open_only,
                _ => false,
            })
            .map(|n| n.impact.clone())
    };
    match lock.map(|l| l.status) {
        Some(LockStatus::Refused { field }) if on_lrv => Some(match field {
            field::OPEN => {
                let why = streams
                    .iter()
                    .find_map(|s| s.error.as_ref().map(|e| e.message.clone()))
                    .or_else(|| impact(false))
                    .unwrap_or_else(|| lock_words(field).to_owned());
                (Failed::Open, why)
            }
            field::SLOTS => (Failed::Slots, lock_words(field).to_owned()),
            _ => (Failed::Unpaired, lock_words(field).to_owned()),
        }),
        _ => impact(true).map(|why| (Failed::Open, why)),
    }
}

impl AppState {
    /// Whether the player plays a proxy in its master's place: one in
    /// force whose open hasn't failed, and the file the player holds its
    /// LRV.
    pub fn proxy_open(&self) -> bool {
        self.proxy.as_ref().is_some_and(|p| {
            !p.failed && self.snapshot.path.as_deref() == Some(p.lrv.path.as_path())
        })
    }

    /// The file the player plays for: the file it holds, and the master
    /// in its LRV's place while [`AppState::proxy_open`]. Every reader
    /// keyed on the open file that means the recording, not the decoder's
    /// file, reads this (M3 plan 15; app map 2.7).
    pub fn player_file(&self) -> Option<&Path> {
        match &self.proxy {
            Some(p) if self.proxy_open() => Some(p.master.as_path()),
            _ => self.snapshot.path.as_deref(),
        }
    }

    /// The clock in master clip time, with the info whose grid it keeps:
    /// under a proxy the player's clock plus the LRV's offset and the
    /// master's info ([`Open::master_info`]), and otherwise the clock and
    /// the first stream's, as they are with no proxy. The first stream's
    /// stands in too while the master's info is none
    /// (`Controls::make_from_the_proxy`), and under
    /// `Controls::proxy_times_by_lrv` the LRV's clock and stream are read
    /// as they are (M3 plan 15's time map).
    pub fn clock_info(&self) -> (Time, Option<&VideoStreamInfo>) {
        let clock = self.snapshot.clock;
        match mapped(self) {
            Some(p) => (
                clock.checked_add(p.lrv.offset).unwrap_or(clock),
                p.master_info.as_ref().or_else(|| self.stream0()),
            ),
            None => (clock, self.stream0()),
        }
    }
}

/// The words of an LRV whose halves can't be cut by the source's tracks
/// ([`Found::Unfit`]'s, raised by the switch).
pub const HALVES: &str = "its halves aren't the source's tracks";

/// What `path`'s LRV is (M3 plan 15, D71, D80), `report` its probe's
/// report, which gains the companion that `spherecut probe` prints
/// (`camera_file.companion`) when the other file is there. Run by the
/// Info pane's probe job between the probe and its text: it reads files,
/// so it runs where probe does, never on the UI thread (D34), and calls
/// [`spherecut_core::may_block`] first.
///
/// In the CLI's order (`spherecut probe`'s companion): the name's other
/// file ([`companion_path`], none for [`Found::None`]); whether it is a
/// file ([`Found::Missing`] if not); camera's [`verify_companion`] of
/// the two files' exposure records ([`Found::NameOnly`] if they differ);
/// then the LRV's probe, its first video stream, and its tables and the
/// master's lens tracks' (lens 0's rate and the fewer of the two's
/// frames) against [`fit`] ([`Found::Unfit`] with why, or
/// [`Found::Verified`]). An LRV opened alone departs from that order
/// only in answering [`Found::Lone`], unverified and with no read, when
/// its master isn't there, where the CLI's order stops at the check and
/// a look that followed it would answer [`Found::Missing`].
pub fn look(report: &mut ProbeReport, path: &Path) -> Found {
    spherecut_core::may_block("looking for an Insta360 file's LRV");
    let Some(other) = companion_path(report) else {
        return Found::None;
    };
    let lone = lrv_by_name(path);
    if !other.is_file() {
        if lone {
            return Found::Lone {
                master: other,
                verified: false,
            };
        }
        return Found::Missing {
            name: file_name(&other),
        };
    }
    let companion = verify_companion(report, path, Source::path(&other));
    let (verified, why) = (companion.verified, companion.why.clone());
    report.camera_file.companion = Some(companion);
    if lone {
        return Found::Lone {
            master: other,
            verified,
        };
    }
    let name = file_name(&other);
    if !verified {
        let why = why.unwrap_or_else(|| "paired by name only".to_owned());
        return Found::NameOnly { name, why };
    }
    match lrv_of(report, path, other) {
        Ok(lrv) => Found::Verified(lrv),
        Err(why) => Found::Unfit { name, why },
    }
}

/// The verified LRV at `lrv` of the master at `master`, `report` the
/// master's, if it plays in its place ([`fit`]): the LRV's first video
/// stream, as M3.15's `lrv_of` finds it, its picture's size, and the
/// rates and counts of its tables and of the master's lens tracks': the
/// rate of lens 0's (the pair's lock refuses lenses whose rates differ)
/// and the fewer of the two lens tracks' frames, as M3.15's `read_master`
/// takes them ([`spherecut_media::lrv::master_frames`]).
fn lrv_of(report: &ProbeReport, master: &Path, lrv: PathBuf) -> Result<Lrv, String> {
    let lenses = report
        .camera_file
        .lenses
        .as_ref()
        .map(|l| l.tracks)
        .ok_or_else(|| "its master's lenses aren't named".to_owned())?;
    let read = |lens: usize| {
        timing_of(master, lens)
            .map_err(|e| format!("its master's timing tables can't be read: {e}"))
    };
    let (master_rate, frames0) = read(lenses[0])?;
    let (_, frames1) = read(lenses[1])?;
    let fewer = master_frames([frames0, frames1]);
    let probed = probe(&lrv).map_err(|e| format!("it can't be probed: {}", e.error))?;
    let video = probed
        .streams
        .iter()
        .find(|s| s.kind == StreamKind::Video)
        .ok_or_else(|| "it holds no video stream".to_owned())?;
    let size = video
        .video
        .as_ref()
        .map(|v| (v.width, v.height))
        .ok_or_else(|| "its video stream has no picture size".to_owned())?;
    let (rate, frames) = timing_of(&lrv, video.index)
        .map_err(|e| format!("its timing tables can't be read: {e}"))?;
    let frames = fit(master_rate, fewer, size, rate, frames)?;
    Ok(Lrv {
        path: lrv,
        stream: video.index,
        side: size.1,
        rate,
        frames,
        offset: Time::ZERO,
    })
}

/// Track `stream` of `path`'s rate and frames, from its timing tables as
/// export's analysis reads them: the frames from the first shown
/// (`TrackTiming::from_first_shown`) and the rate from the frame duration
/// most of its samples have. It reads the file
/// ([`spherecut_media::mp4::track_timing`] calls may_block).
fn timing_of(path: &Path, stream: usize) -> Result<(FrameRate, u64), String> {
    let t = track_timing(path, stream).map_err(|e| e.to_string())?;
    let mut by_delta: BTreeMap<u32, u64> = BTreeMap::new();
    for &(n, d) in &t.stts {
        *by_delta.entry(d).or_default() += u64::from(n);
    }
    let delta = by_delta
        .into_iter()
        .filter(|&(d, _)| d > 0)
        .max_by_key(|&(_, n)| n)
        .map(|(d, _)| d)
        .ok_or_else(|| "its timing tables give its frames no duration".to_owned())?;
    let rate = Rational::new(i64::from(t.timescale), i64::from(delta))
        .and_then(FrameRate::new)
        .map_err(|e| e.to_string())?;
    Ok((rate, t.from_first_shown()))
}

/// Whether `path`'s name is an Insta360 LRV's, `LRV_…_01_NNN.lrv` (D80):
/// names only, with no read, so the UI thread may ask.
pub fn lrv_by_name(path: &Path) -> bool {
    companions(path)
        .name
        .is_some_and(|n| n.role == NameRole::Proxy)
}

/// `path`'s file name, for the notices' words, the bin's rows and Open
/// Recent, [`printable`].
pub(crate) fn file_name(path: &Path) -> String {
    printable(&path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    ))
}

/// Text a file gives (its name, its camera's strings) as the window
/// shows it: each control character as `\xNN`, as probe's text escapes
/// them, and each mark that turns the direction of the text after it
/// (U+061C, U+200E, U+200F, U+202A to U+202E, U+2066 to U+2069) as
/// `\u{NNNN}`, so that a name can't reorder what is shown beside it (the
/// M5.6 review's nit).
pub fn printable(text: &str) -> String {
    let bidi = |c: char| {
        matches!(
            c,
            '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
    };
    spherecut_media::probe::escape_controls(text)
        .chars()
        .map(|c| {
            if bidi(c) {
                format!("\\u{{{:04x}}}", u32::from(c))
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// What the Lenses notice of an LRV opened alone adds to
/// [`crate::notices::LENSES_PROXY`] when it can't offer the master: its
/// master isn't beside it, or the one there isn't verified as the file
/// it was made from ([`Found::Lone`] unverified).
pub const LONE_NO_MASTER: &str =
    "its master isn't beside it, or isn't verified as the file it was made from";

/// The notice the probe's answer raises for the file the player holds,
/// `found` its LRV, on a plain open with proxies on: one not verified or
/// unfit ([`missing_notice`], not toggled). Run from the tick beside
/// [`AppState::proxy_found`].
///
/// An LRV opened alone ([`Found::Lone`]) gets the Lenses notice instead,
/// whatever the setting, from here rather than from `source_notices`,
/// which says nothing with no project: [`lone_notice`].
pub(crate) fn found_notice(s: &mut AppState, found: &Found) {
    if let Found::Lone { verified, .. } = found {
        s.notices.push(lone_notice(*verified));
        return;
    }
    if s.settings.proxies != Proxies::WhenPresent {
        return;
    }
    if let Some(n) = missing_notice(found, false) {
        s.notices.push(n);
    }
}

/// The Lenses notice of an LRV opened alone (M3 plan 15, D80; app map
/// 2.11): headed as an LRV ([`Notice::lrv_lenses`]),
/// [`crate::notices::LENSES_PROXY`], with the button that opens its
/// master when the master is beside it and `verified` as its copy's, and
/// otherwise no button and [`LONE_NO_MASTER`] after it.
pub(crate) fn lone_notice(verified: bool) -> Notice {
    use crate::notices::LENSES_PROXY;
    if verified {
        Notice::lrv_lenses(LENSES_PROXY).action(NoticeAction::OpenMaster)
    } else {
        Notice::lrv_lenses(&format!("{LENSES_PROXY}; {LONE_NO_MASTER}"))
    }
}

/// The proxies just turned on, from the View menu or the Settings
/// window: [`asked`] of the LRV the lookup found for the file played.
pub(crate) fn ask(s: &mut AppState) {
    let file = s.player_file().map(Path::to_path_buf);
    let found = s
        .proxy_found
        .as_ref()
        .filter(|(p, _)| Some(p) == file.as_ref())
        .map(|(_, f)| f);
    if let Some(n) = asked(found) {
        s.notices.push(n);
    }
}

/// The LRV a fallback's notice offers (M3 plan 9): the verified LRV's
/// file name, while proxies are off, the lookup verified one for the
/// file played, no switch to it is barred ([`barred`]), and no proxy for
/// it is in force or failed, so that the offer's button is up only where
/// a press would switch. None under a proxy, since there is no smaller
/// one, and none once the LRV's open has failed for the file, since
/// [`to_proxy`] makes no switch to it again (the M3.14 fix round's L3).
pub(crate) fn offer(s: &AppState) -> Option<String> {
    if s.settings.proxies != Proxies::Off || barred(s) {
        return None;
    }
    let file = s.player_file()?;
    if s.proxy.as_ref().is_some_and(|p| p.master.as_path() == file) {
        return None;
    }
    match &s.proxy_found {
        Some((p, Found::Verified(lrv))) if p == file => Some(file_name(&lrv.path)),
        _ => None,
    }
}

/// Whether the switch to the LRV of the file the player holds never
/// comes, whatever the setting: its lenses' lock refused, the master
/// then staying shown as its lenses with the lock's notice and the
/// export window's refusal (M3 plan 13.2, 13.5). [`to_proxy`] makes no
/// switch then, and [`offer`] offers no LRV.
fn barred(s: &AppState) -> bool {
    matches!(
        s.snapshot.lock.as_ref().map(|l| l.status),
        Some(LockStatus::Refused { .. })
    )
}

/// The fallback notices' offers taken back once [`offer`] gives none:
/// each notice with the offer's button ([`NoticeAction::PlayProxy`])
/// said again as [`fallback_notice`] says it with no offer, dismissed or
/// not as it was. The player sends a lens's fallback at its open, before
/// it settles the pair's lock, so a fallback's notice can offer the LRV
/// while the lock is pending; once it refuses, or the LRV's open fails
/// for the file, this takes the offer back, and no button is left up
/// that a press would leave playing nothing.
fn take_back_offers(s: &mut AppState) {
    if offer(s).is_some() {
        return;
    }
    let offered: Vec<Notice> = s
        .notices
        .all()
        .iter()
        .filter(|n| n.action == Some(NoticeAction::PlayProxy))
        .cloned()
        .collect();
    for mut n in offered {
        if let Some(at) = n.impact.rfind(OFFER_HEAD) {
            n.impact.truncate(at);
        }
        n.action = None;
        s.notices.push(n);
    }
}

/// The proxy in force whose readings the time map takes to the master's
/// grid: none while none plays, and none under
/// `Controls::proxy_times_by_lrv`, which reads the LRV as eb8f8cb's code
/// would.
fn mapped(s: &AppState) -> Option<&Open> {
    s.proxy
        .as_ref()
        .filter(|_| s.proxy_open() && !s.controls.proxy_times_by_lrv)
}

/// Master clip time `t` as the player's time on the LRV: less the
/// offset, never before 0, while a proxy plays ([`Lrv::offset`]), and
/// `t` itself otherwise. Every seek and the scrub's drag go through it;
/// the play span's ends and the scrub bar's cache shading don't, which
/// is right only at offset zero, as every pair has ([`Lrv::offset`]
/// says what duty 118's change must map).
pub(crate) fn to_player(s: &AppState, t: Time) -> Time {
    match mapped(s) {
        Some(p) => t
            .checked_sub(p.lrv.offset)
            .unwrap_or(Time::ZERO)
            .max(Time::ZERO),
        None => t,
    }
}

/// The master's rate and the LRV's offset, while a proxy plays and the
/// master's info has a constant rate.
fn grid(s: &AppState) -> Option<(FrameRate, Time)> {
    let p = mapped(s)?;
    let rate = s.clock_info().1?.frame_rate()?;
    Some((rate, p.lrv.offset))
}

/// The master frame the paused clock is in, its time on the master's
/// grid ([`master_frame_at`]).
fn paused_frame(s: &AppState) -> Option<Time> {
    let (rate, offset) = grid(s)?;
    let n = master_frame_at(s.snapshot.clock, rate, offset)?;
    rate.frame_to_time(n).ok()
}

/// The time the transport shows, frame number and playhead, while a
/// proxy plays: the clock in master clip time while it plays or nothing
/// is shown, and otherwise the master frame the clock is in.
pub(crate) fn transport_at(s: &AppState) -> Option<Time> {
    mapped(s)?;
    let shown = s.snapshot.shown.first().copied().flatten().is_some();
    if s.snapshot.playing || !shown {
        return Some(s.clock_info().0);
    }
    paused_frame(s)
}

/// The source time of the frame on screen while a proxy plays: paused,
/// the master frame the clock is in; playing, the presented frame's time
/// plus the offset. What the keyed view, I and the markers are at.
pub(crate) fn frame_time(s: &AppState) -> Option<Time> {
    let (_, offset) = grid(s)?;
    if !s.snapshot.playing {
        return paused_frame(s);
    }
    let shown = s
        .presented
        .as_ref()
        .and_then(|p| p.frames.first())
        .map(|f| f.frame.time)
        .or_else(|| s.snapshot.shown.first().copied().flatten().map(|f| f.time))?;
    shown.checked_add(offset).ok()
}

/// The end of the frame on screen while a proxy plays, where O puts out:
/// [`frame_time`] plus one master frame.
pub(crate) fn frame_end(s: &AppState) -> Option<Time> {
    let (rate, _) = grid(s)?;
    let t = frame_time(s)?;
    t.checked_add(rate.frame_duration()).ok()
}

/// Where a step of `frames` lands while a proxy plays, in master clip
/// time: master frame n ± `frames`, n the frame the clock is in, held to
/// the master's first and last frames. The player's own step would move
/// by the LRV's frames, r master frames each.
pub(crate) fn step_to(s: &AppState, frames: i32) -> Option<Time> {
    let (rate, offset) = grid(s)?;
    let info = s.clock_info().1?;
    let n = master_frame_at(s.snapshot.clock, rate, offset)?;
    let last = match info.frame_count {
        Some(count) => i64::try_from(count).ok()?.checked_sub(1)?,
        None => {
            let end = crate::transport::last_frame_time(info.duration?, Some(info));
            rate.time_to_frame(end, Rounding::Floor).ok()?
        }
    };
    let to = n.saturating_add(i64::from(frames)).clamp(0, last.max(0));
    rate.frame_to_time(to).ok()
}

/// The sides of the project's pair, by track, while a proxy plays: each
/// member's columns' width, once both members have opened. `pair_sides`
/// reads it in place of the streams' sizes, so the rig is built at the
/// LRV's side, and at the master's again once it plays.
pub(crate) fn sides(s: &AppState) -> Option<[u32; 2]> {
    let p = s.proxy.as_ref()?;
    let opened = s
        .streams
        .iter()
        .flatten()
        .filter(|i| i.index == p.lrv.stream)
        .count();
    (opened >= 2).then_some([p.columns[0].1, p.columns[1].1])
}

/// The switch to the LRV and back (M3 plan 15, D71), the last step of
/// the app's tick. First a fallback's offer of the LRV is taken back
/// where a press would no longer switch ([`take_back_offers`]). Then an
/// LRV that failed to open: the master again, with a notice. Then with
/// proxies on, the switch to the file's verified LRV once the master
/// pair is what the making read ([`to_proxy`]); with them off, the
/// master again in the place of a proxy in force. Neither forgets the
/// file, resets the view, lets the project go or makes an edit: the
/// project is the master's, made on its info.
pub(crate) fn tick(s: &mut AppState) {
    take_back_offers(s);
    if failed(s) {
        return;
    }
    match s.settings.proxies {
        Proxies::WhenPresent => to_proxy(s),
        Proxies::Off => {
            if let Some(p) = s.proxy.as_ref().filter(|p| !p.failed) {
                let (master, tracks) = (p.master.clone(), p.tracks);
                back(s, master, tracks);
                s.proxy = None;
            }
        }
    }
}

/// Whether the LRV's open failed, read from what the pass holds: the
/// group refused while the player holds the LRV, or an OpenFailed notice
/// up while the proxy is in force ([`failure_reason`]). Then the master
/// plays again, as Off reopens it, the proxy is marked failed, so no
/// switch is made again for the file, and a notice says why in the
/// player's words, never the lock field's name.
fn failed(s: &mut AppState) -> bool {
    let Some(p) = s.proxy.as_ref().filter(|p| !p.failed) else {
        return false;
    };
    let on_lrv = s.snapshot.path.as_deref() == Some(p.lrv.path.as_path());
    let Some((how, why)) = failure_reason(
        s.snapshot.lock.as_ref(),
        on_lrv,
        &s.snapshot.streams,
        s.notices.all(),
    ) else {
        return false;
    };
    let (master, tracks, name) = (p.master.clone(), p.tracks, file_name(&p.lrv.path));
    back(s, master, tracks);
    if let Some(p) = &mut s.proxy {
        p.failed = true;
    }
    s.notices.push(failed_notice(&name, how, &why));
    true
}

/// The switch to the file's verified LRV, with proxies on: when the
/// player holds the camera pair the window opened last, the lookup
/// verified an LRV for that file, no proxy is in force or failed for it,
/// the pair's lenses have locked, and the making has read the master's
/// info (both lenses' infos in and the making past its wait). A lock
/// still pending waits; a refused one never switches ([`barred`]), so
/// the master stays shown as its lenses with the lock's notice, and the
/// export window's refusal stands (M3 plan 13.2, 13.5), where the LRV's
/// group, whose members share one stream, would always lock and hide
/// both. `Controls::make_from_the_proxy` skips both waits, the lock's
/// and the making's, never a refusal: the control (b) it serves
/// (`the_proxys_steps_marks_and_media_are_the_masters`) passed when it
/// waited for the lock, its switch then coming after the making's read.
/// The LRV opens as a group of two members over its one stream, each
/// showing its half's columns in the source's order, at the time the
/// master was at, playing if it played.
fn to_proxy(s: &mut AppState) {
    let Some((master, tracks)) = s.camera_pair.clone() else {
        return;
    };
    if s.snapshot.path.as_ref() != Some(&master)
        || s.proxy.as_ref().is_some_and(|p| p.master == master)
    {
        return;
    }
    let lrv = match &s.proxy_found {
        Some((p, Found::Verified(lrv))) if *p == master => lrv.clone(),
        _ => return,
    };
    let info = |track: usize| s.streams.iter().flatten().find(|i| i.index == track);
    let master_info = info(tracks[0]).cloned();
    let side = |track: usize| info(track).map(|i| i.size.0);
    let master_sides = side(tracks[0]).zip(side(tracks[1])).map(|(a, b)| [a, b]);
    let locked = s.snapshot.lock.as_ref().map(|l| l.status) == Some(LockStatus::Locked);
    if barred(s) || !(locked || s.controls.make_from_the_proxy) {
        return;
    }
    let read = master_info.is_some() && info(tracks[1]).is_some() && !s.reframe.making_opening();
    if !read && !s.controls.make_from_the_proxy {
        return;
    }
    let Some(cut) = halves(s, &master, tracks, lrv.side) else {
        return;
    };
    let Some(columns) = cut else {
        let name = file_name(&lrv.path);
        let unfit = Found::Unfit {
            name,
            why: HALVES.to_owned(),
        };
        if let Some(n) = missing_notice(&unfit, false) {
            s.notices.push(n);
        }
        s.proxy = Some(Open {
            master,
            lrv,
            tracks,
            columns: [(0, 0); 2],
            master_info,
            master_sides,
            failed: true,
        });
        return;
    };
    let columns = if s.controls.proxy_halves_swapped {
        [columns[1], columns[0]]
    } else {
        columns
    };
    let (at, play) = (s.clock_info().0, s.snapshot.want_play);
    let_go_of_the_open(s);
    let Some(player) = &s.player else {
        return;
    };
    player.open_locked(
        lrv.path.clone(),
        [lrv.stream; 2],
        LockSpec {
            columns: Some(columns),
            ..LockSpec::default()
        },
    );
    s.reframe.span_reset();
    let u = at.checked_sub(lrv.offset).unwrap_or(Time::ZERO);
    if u > Time::ZERO {
        player.seek(u, SeekMode::Exact);
    }
    if play {
        player.play();
    }
    s.proxy = Some(Open {
        master,
        lrv,
        tracks,
        columns,
        master_info,
        master_sides,
        failed: false,
    });
}

/// The rig Estimate distance unwraps the master's own frames through
/// while the LRV plays in its master's place (M3 plan 13.4 and 15): the
/// doc's rig as `Doc::sync_rig` builds it, but at the master pair's sides
/// ([`Open::master_sides`]) in place of the LRV halves' that the viewer's
/// rig is built at (`pair_sides`), its tune the one being changed, else
/// `Tune::default()` under rung 5's control, else the stored one, as
/// Measure seam takes it. `None` with no proxy playing, no doc's camera
/// source, no master sides known or the rig refused.
pub(crate) fn master_rig(s: &AppState) -> Option<Rig> {
    let sides = s.proxy.as_ref().filter(|_| s.proxy_open())?.master_sides?;
    let doc = s.reframe.doc.as_ref()?;
    let source = doc.camera()?;
    let tune = match (doc.tune_preview, s.controls.default_tune) {
        (Some(t), _) => t,
        (None, true) => Tune::default(),
        (None, false) => source.tune,
    };
    Rig::build(
        &source.calibration.calibration(),
        &source.geometry,
        &tune,
        source.front_track,
        sides,
    )
    .ok()
}

/// Each member's columns of the LRV's picture for the pair `tracks` of
/// `master`, in the order the pair opened in, by media's half rule on
/// camera's table ([`columns_of`]): the camera the master's probe read
/// (its model and firmware, the trailer's fields 2 and 3, which a
/// project made of it copies into its source) and the file's lens
/// streams. The one path, before the project is made and after. Where
/// the project's source is the file's camera source, or there is no
/// project yet, the order the pair opened in is the source's (a new
/// pair's lenses, which its source takes, or a project's `tracks`, which
/// its reopen opens in); for a project of the file under another source
/// (Treat as equirect, an EAC pair, a camera source naming other
/// tracks), the window opens the file's lens streams in the file's
/// order, the halves are cut for them, and the LRV plays shown raw, as
/// the lenses were (`AppState::stitched` stitches a proxy only when the
/// tracks it was opened for are a camera source's).
/// `None` while there is nothing to cut them by (the probe hasn't
/// answered for `master`, or named no lens streams, as no camera pair
/// opens without them), `Some(None)` when the rule gives none.
fn halves(
    s: &AppState,
    master: &Path,
    tracks: [usize; 2],
    side: u32,
) -> Option<Option<[(u32, u32); 2]>> {
    let report = s
        .probed
        .as_ref()
        .filter(|(p, _)| p == master)
        .map(|(_, r)| r)?;
    let file = report.camera_file.lenses.as_ref()?.tracks;
    let camera = report.camera.as_ref();
    let model = camera.and_then(|c| c.model.as_deref()).unwrap_or_default();
    let firmware = camera
        .and_then(|c| c.firmware.as_deref())
        .unwrap_or_default();
    let tracks = tracks.map(|t| u32::try_from(t).unwrap_or(u32::MAX));
    Some(columns_of(model, firmware, tracks, file, side))
}

/// The master pair at `master` opened again in the LRV's place, its
/// `tracks` in the order they were, at the time the LRV was at in master
/// clip time, playing if it played: Off's way back, and a failed LRV's.
fn back(s: &mut AppState, master: PathBuf, tracks: [usize; 2]) {
    let (at, play) = (s.clock_info().0, s.snapshot.want_play);
    let_go_of_the_open(s);
    s.open_camera_pair(master, tracks);
    s.reframe.span_reset();
    if let Some(player) = &s.player {
        if at > Time::ZERO {
            player.seek(at, SeekMode::Exact);
        }
        if play {
            player.play();
        }
    }
}

/// The open the switch replaces let go: its events judged, as
/// `forget_file` judges them, its notices taken down ([`per_open`]), and
/// its streams' infos dropped, which the new open sends again.
fn let_go_of_the_open(s: &mut AppState) {
    if let Some(player) = &s.player {
        for e in player.events() {
            s.event(e);
        }
    }
    s.notices.retain(|k| !per_open(k));
    s.streams.clear();
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, OnceLock};

    use spherecut_core::{FrameRate, Rational, Rounding, Time};
    use spherecut_media::backend::FfmpegBackend;
    use spherecut_media::doctor::Severity;
    use spherecut_media::lrv::LrvFrames;
    use spherecut_playback::lock::field;
    use spherecut_playback::{LockSnapshot, LockStatus, PlayerConfig, PlayerError, StreamStatus};
    use spherecut_render::{AdapterChoice, Gpu};
    use spherecut_testkit::control::must_fail;

    use super::{
        Failed, Found, LONE_NO_MASTER, Lrv, NO_LRV, NO_PROXY, Open, failed_notice, failure_reason,
        fallback_notice, fit, lone_notice, master_frame_at, missing_notice, offer, per_open, tick,
    };
    use crate::app::{AppParts, AppState, DoctorRun, DoctorState, SpherecutApp};
    use crate::notices::{Notice, NoticeAction, NoticeKind, lock_words};
    use crate::settings::{Proxies, Settings};

    /// A frame-of-time rule: the master frame at the player's `clock`
    /// with the LRV's lateness `offset`, at `rate`.
    type Rule<'a> = &'a dyn Fn(Time, FrameRate, Time) -> Option<i64>;

    /// 119.88, which core has no constant for.
    fn fps_119_88() -> FrameRate {
        FrameRate::new(Rational::new(120_000, 1001).unwrap()).unwrap()
    }

    /// `rule` against the master's grid at `rate` for frames 0 to 300:
    /// each frame's own time and three inside it (a quarter, a half and
    /// three quarters through) are that frame; with an offset of one LRV
    /// frame, `r` master frames, the player's time u is the master frame
    /// of u + offset, and that frame's time less the offset is u's frame
    /// again.
    fn floors(rule: Rule<'_>, rate: FrameRate, r: i64) -> Result<(), String> {
        let d = rate.frame_duration().as_rational();
        let offset = rate.frame_to_time(r).unwrap();
        for n in 0..=300i64 {
            let start = rate.frame_to_time(n).unwrap();
            for q in 0..4 {
                let into = Time::seconds(d.checked_mul(Rational::new(q, 4).unwrap()).unwrap());
                let u = start.checked_add(into).unwrap();
                if rule(u, rate, Time::ZERO) != Some(n) {
                    return Err(format!(
                        "frame {n} at {q}/4 read {:?}",
                        rule(u, rate, Time::ZERO)
                    ));
                }
                if rule(u, rate, offset) != Some(n + r) {
                    return Err(format!(
                        "frame {n} at {q}/4 with the offset read {:?}, not {}",
                        rule(u, rate, offset),
                        n + r
                    ));
                }
            }
            let back = rate
                .frame_to_time(n + r)
                .unwrap()
                .checked_sub(offset)
                .unwrap();
            if rule(back, rate, Time::ZERO) != Some(n) {
                return Err(format!("frame {}'s time less the offset isn't {n}", n + r));
            }
        }
        Ok(())
    }

    /// Reaches [`master_frame_at`]. At 59.94 an LRV frame is two master
    /// frames, at 119.88 four.
    #[test]
    fn a_proxy_frame_floors_to_the_masters_grid() {
        // Controls first: a copy of master_frame_at with one change each.
        let nearest = |clock: Time, rate: FrameRate, offset: Time| {
            let t = clock.checked_add(offset).ok()?;
            if t < Time::ZERO {
                return None;
            }
            rate.time_to_frame(t, Rounding::Nearest).ok()
        };
        let flipped = |clock: Time, rate: FrameRate, offset: Time| {
            let t = clock.checked_sub(offset).ok()?;
            if t < Time::ZERO {
                return None;
            }
            rate.time_to_frame(t, Rounding::Floor).ok()
        };
        let rates = [(FrameRate::FPS_59_94, 2), (fps_119_88(), 4)];
        for (rate, r) in rates {
            let why = must_fail(
                "master_frame_at rounding to the nearest",
                floors(&nearest, rate, r),
            );
            println!("Rounding::Nearest at {:.2}: {why}", rate.to_f64());
            let why = must_fail("the offset's sign flipped", floors(&flipped, rate, r));
            println!("u - offset at {:.2}: {why}", rate.to_f64());
        }

        for (rate, r) in rates {
            floors(&master_frame_at, rate, r).unwrap();
        }
        let before = Time::ZERO
            .checked_sub(FrameRate::FPS_59_94.frame_duration())
            .unwrap();
        assert_eq!(
            master_frame_at(before, FrameRate::FPS_59_94, Time::ZERO),
            None
        );
    }

    /// The window's FellBack notice built by hand, as eb8f8cb's
    /// `AppState::event` built it.
    fn todays(stream: usize, from: &str, reason: &str) -> Notice {
        Notice::new(
            NoticeKind::Fallback(stream),
            Severity::Warning,
            format!("{from} decoding went on in software"),
        )
        .impact(format!("{reason}; playback may be slow"))
    }

    /// Whether `n` offers the LRV `name`: its words and its button.
    fn offers(n: &Notice, name: &str) -> Result<(), String> {
        let words = format!("; its LRV, {name}, plays in real time");
        if !n.impact.ends_with(&words) {
            return Err(format!("the impact {:?} doesn't offer {name}", n.impact));
        }
        if n.action != Some(NoticeAction::PlayProxy) {
            return Err(format!("the button is {:?}", n.action));
        }
        Ok(())
    }

    /// Reaches [`fallback_notice`].
    #[test]
    fn the_fallback_notice_offers_the_lrv_only_when_one_is_verified() {
        let (from, reason) = ("VA-API", "the decoder failed");
        let name = "LRV_20250101_120000_01_002.lrv";
        // Control first: no offer where the test asks for one.
        let why = must_fail(
            "the notice made with no offer",
            offers(&fallback_notice(0, from, reason, None), name),
        );
        println!("no offer: {why}");

        let plain = fallback_notice(0, from, reason, None);
        assert_eq!(plain, todays(0, from, reason));
        assert_eq!(plain.action, None);
        // Each lens's notice, two on a pair, carries the offer.
        for stream in [0, 1] {
            let n = fallback_notice(stream, from, reason, Some(name));
            offers(&n, name).unwrap();
            assert_eq!(n.kind, NoticeKind::Fallback(stream));
            assert_eq!(n.what, "VA-API decoding went on in software");
            assert_eq!(n.severity, Severity::Warning);
            assert_eq!(
                n.impact,
                "the decoder failed; playback may be slow; its LRV, \
                 LRV_20250101_120000_01_002.lrv, plays in real time"
            );
        }
    }

    /// Every kind at eb8f8cb, and ProxyMissing, with whether the switch
    /// drops it.
    fn kinds() -> Vec<(NoticeKind, bool)> {
        use NoticeKind as K;
        vec![
            (K::Fallback(1), true),
            (K::NoAudio, true),
            (K::NoAudioDevice, false),
            (K::AudioFailed, true),
            (K::CpuAdapter, false),
            (K::NotEquirect, true),
            (K::Lenses, false),
            (K::Stereo, true),
            (K::Hdr, true),
            (K::Pose, true),
            (K::ColorAssumed, true),
            (K::CacheTooSmall, true),
            (K::OpenFailed(0), true),
            (K::DecodeFailed(1), true),
            (K::GpuFailed, false),
            (K::SlotDropped, false),
            (K::UploadFailed, true),
            (K::Doctor("a word".into()), false),
            (K::Project, false),
            (K::History, false),
            (K::MediaOffline, false),
            (K::MediaChanged, false),
            (K::Edit, false),
            (K::Export, false),
            (K::LockRefused, true),
            (K::LensShort, true),
            (K::NoCalibration, false),
            (K::Unstitchable, false),
            (K::GeometryProvisional, false),
            (K::GeometrySuperseded, false),
            (K::StitchIt, false),
            (K::Rig, false),
            (K::Profile, false),
            (K::ProxyMissing, false),
        ]
    }

    /// Whether `rule` judges every kind as [`kinds`] says.
    fn judges(rule: &dyn Fn(&NoticeKind) -> bool) -> Result<(), String> {
        for (kind, dropped) in kinds() {
            if rule(&kind) != dropped {
                return Err(format!("{kind:?} judged dropped {}", rule(&kind)));
            }
        }
        Ok(())
    }

    /// Reaches [`per_open`].
    #[test]
    fn per_open_drops_only_the_players_notices() {
        // Control first: a per_open that drops the project's notice too.
        let wide = |k: &NoticeKind| per_open(k) || *k == NoticeKind::Project;
        let why = must_fail("a per_open that drops Project", judges(&wide));
        println!("Project dropped: {why}");

        let all = kinds();
        assert_eq!(all.len(), 34, "eb8f8cb's 33 kinds and ProxyMissing");
        let dropped = all.iter().filter(|(_, d)| *d).count();
        assert_eq!((dropped, all.len() - dropped), (14, 20));
        judges(&per_open).unwrap();
    }

    /// An LRV that fits, for [`Found::Verified`].
    fn verified() -> Found {
        Found::Verified(Lrv {
            path: PathBuf::from("/clips/LRV_20250101_120000_01_002.lrv"),
            stream: 0,
            side: 192,
            rate: FrameRate::FPS_29_97,
            frames: LrvFrames { r: 1, count: 30 },
            offset: Time::ZERO,
        })
    }

    /// One row of app map 2.9's table: a Found, whether the proxies were
    /// just toggled on, and what it says, as (severity, impact), or
    /// nothing.
    type Row = (Found, bool, Option<(Severity, &'static str)>);

    /// The table's rows, each Found toggled and not.
    fn table() -> Vec<Row> {
        let name = || "LRV_20250101_120000_01_002.lrv".to_owned();
        let missing = Found::Missing { name: name() };
        let name_only = Found::NameOnly {
            name: name(),
            why: "the two exposure records differ".into(),
        };
        let unfit = Found::Unfit {
            name: name(),
            why: "its half, 193, is odd".into(),
        };
        let lone = Found::Lone {
            master: PathBuf::from("/clips/VID_20250101_120000_00_002.insv"),
            verified: true,
        };
        let note = Severity::Info;
        let warn = Severity::Warning;
        let missing_says = "LRV_20250101_120000_01_002.lrv isn't beside it: the master plays";
        let name_only_says = "LRV_20250101_120000_01_002.lrv isn't verified as its copy: the \
                              two exposure records differ; the master plays";
        let unfit_says = "LRV_20250101_120000_01_002.lrv can't play in its place: its half, \
                          193, is odd; the master plays";
        vec![
            (Found::None, true, Some((note, NO_LRV))),
            (Found::None, false, None),
            (missing.clone(), true, Some((note, missing_says))),
            (missing, false, None),
            (name_only.clone(), true, Some((warn, name_only_says))),
            (name_only, false, Some((warn, name_only_says))),
            (unfit.clone(), true, Some((warn, unfit_says))),
            (unfit, false, Some((warn, unfit_says))),
            (verified(), true, None),
            (verified(), false, None),
            (lone.clone(), true, None),
            (lone, false, None),
        ]
    }

    /// Whether `notice` gives each row of `rows` word for word.
    fn says(rows: &[Row], notice: &dyn Fn(&Found, bool) -> Option<Notice>) -> Result<(), String> {
        for (found, toggled, want) in rows {
            let got = notice(found, *toggled);
            let got = got.as_ref().map(|n| {
                (
                    n.kind.clone(),
                    n.what.as_str(),
                    n.severity,
                    n.impact.as_str(),
                )
            });
            let want = want.map(|(s, i)| (NoticeKind::ProxyMissing, NO_PROXY, s, i));
            if got != want {
                return Err(format!(
                    "{found:?} toggled {toggled}: {got:?}, not {want:?}"
                ));
            }
        }
        Ok(())
    }

    /// A rule with [`fit`]'s arguments.
    type FitRule<'a> =
        &'a dyn Fn(FrameRate, u64, (u32, u32), FrameRate, u64) -> Result<LrvFrames, String>;

    /// 89.91, three times 29.97.
    fn fps_89_91() -> FrameRate {
        FrameRate::new(Rational::new(90_000, 1001).unwrap()).unwrap()
    }

    /// Whether `rule` refuses and takes as the fit's table says: a
    /// picture not two halves, an odd half, a ratio of 3, a count off the
    /// rule and a master with no frames (beside an LRV of none, at the
    /// master's own rate) refused, each in its words, and two LRVs at r 1
    /// and 2 taken.
    fn fits(rule: FitRule<'_>) -> Result<(), String> {
        let (m, l) = (FrameRate::FPS_29_97, FrameRate::FPS_29_97);
        let refused = |why: &str| Err(why.to_owned());
        let rows = [
            (
                rule(m, 30, (1664, 830), l, 30),
                refused("its picture is 1664 × 830, not two halves side by side"),
            ),
            (
                rule(m, 30, (386, 193), l, 30),
                refused("its half, 193, is odd"),
            ),
            (
                rule(fps_89_91(), 30, (384, 192), l, 10),
                refused("its rate, 29.97 fps, isn't the master's 89.91 fps over 1, 2 or 4"),
            ),
            (
                rule(m, 29, (384, 192), l, 30),
                refused("it holds 30 frames, where the master's 29 at r 1 make 29"),
            ),
            (
                rule(m, 0, (384, 192), l, 0),
                refused("its master has no frames"),
            ),
            (
                rule(m, 30, (384, 192), l, 30),
                Ok(LrvFrames { r: 1, count: 30 }),
            ),
            (
                rule(FrameRate::FPS_59_94, 13, (384, 192), l, 7),
                Ok(LrvFrames { r: 2, count: 7 }),
            ),
        ];
        for (got, want) in rows {
            if got != want {
                return Err(format!("{got:?}, not {want:?}"));
            }
        }
        Ok(())
    }

    /// A rule of an LRV's frames, as media's [`super::lrv_frames`]: the
    /// master's rate and frames, and the LRV's rate.
    type FramesRule<'a> = &'a dyn Fn(FrameRate, u64, FrameRate) -> Option<LrvFrames>;

    /// A test-side copy of [`fit`] with its frames rule `rule` and its
    /// refusal of a master with no frames only where `guarded`: [`fit`]
    /// is the copy with media's [`super::lrv_frames`], guarded, and the
    /// fit at f5a2a5e the same copy unguarded.
    fn fit_copy(
        rule: FramesRule<'_>,
        guarded: bool,
        (master_rate, master_frames): (FrameRate, u64),
        size: (u32, u32),
        rate: FrameRate,
        frames: u64,
    ) -> Result<LrvFrames, String> {
        let (w, h) = size;
        if h == 0 || u64::from(w) != 2 * u64::from(h) {
            return Err(format!(
                "its picture is {w} × {h}, not two halves side by side"
            ));
        }
        if h % 2 != 0 {
            return Err(format!("its half, {h}, is odd"));
        }
        if guarded && master_frames == 0 {
            return Err("its master has no frames".to_owned());
        }
        let Some(f) = rule(master_rate, master_frames, rate) else {
            return Err(format!(
                "its rate, {:.2} fps, isn't the master's {:.2} fps over 1, 2 or 4",
                rate.to_f64(),
                master_rate.to_f64()
            ));
        };
        if frames != f.count {
            return Err(format!(
                "it holds {frames} frames, where the master's {master_frames} at r {} make {}",
                f.r, f.count
            ));
        }
        Ok(f)
    }

    /// Media's frames rule widened to ratios 1 to 4, each one's count the
    /// master's frames over it, rounded up.
    fn widened_frames(
        master_rate: FrameRate,
        master_frames: u64,
        rate: FrameRate,
    ) -> Option<LrvFrames> {
        let over = master_rate
            .as_rational()
            .checked_div(rate.as_rational())
            .ok()?;
        let r = (1u32..=4).find(|&r| over == Rational::from_integer(i64::from(r)))?;
        Some(LrvFrames {
            r,
            count: master_frames.div_ceil(u64::from(r)),
        })
    }

    /// Reaches [`missing_notice`], [`failed_notice`] and [`fit`].
    #[test]
    fn each_found_gets_its_own_words() {
        let rows = table();
        // Controls first. NameOnly given Missing's words: the table with
        // that one row's words swapped.
        let mut swapped = rows.clone();
        for row in &mut swapped {
            if let (Found::NameOnly { .. }, Some((s, _))) = (&row.0, row.2) {
                row.2 = Some((
                    s,
                    "LRV_20250101_120000_01_002.lrv isn't beside it: the master plays",
                ));
            }
        }
        let why = must_fail(
            "NameOnly given Missing's words",
            says(&swapped, &missing_notice),
        );
        println!("NameOnly as Missing: {why}");
        // A fit that takes a ratio of 3.
        let widened = |m, mf, size, r, f| fit_copy(&widened_frames, true, (m, mf), size, r, f);
        let why = must_fail("a fit that takes a ratio of 3", fits(&widened));
        println!("ratio 3 taken: {why}");
        // The fit at f5a2a5e, which refused a master with no frames in
        // the rate's words, its rate the master's own (L18).
        let unguarded =
            |m, mf, size, r, f| fit_copy(&super::lrv_frames, false, (m, mf), size, r, f);
        let why = must_fail(
            "a master with no frames in the rate's words",
            fits(&unguarded),
        );
        println!("no master frames, the fit at f5a2a5e: {why}");

        says(&rows, &missing_notice).unwrap();
        let failed = failed_notice(
            "LRV_20250101_120000_01_002.lrv",
            Failed::Open,
            "no decoder for h264",
        );
        assert_eq!(
            (
                failed.kind,
                failed.what.as_str(),
                failed.severity,
                failed.impact.as_str()
            ),
            (
                NoticeKind::ProxyMissing,
                NO_PROXY,
                Severity::Warning,
                "LRV_20250101_120000_01_002.lrv couldn't be opened: no decoder for h264; the \
                 master plays"
            )
        );
        fits(&fit).unwrap();
    }

    /// A rule with [`failure_reason`]'s arguments.
    type FailRule<'a> = &'a dyn Fn(
        Option<&LockSnapshot>,
        bool,
        &[StreamStatus],
        &[Notice],
    ) -> Option<(Failed, String)>;

    /// One row of the failure table: the group's lock, whether the player
    /// holds the LRV, its streams, the notices up, and what the rule
    /// gives.
    type FailRow = (
        Option<LockSnapshot>,
        bool,
        Vec<StreamStatus>,
        Vec<Notice>,
        Option<(Failed, String)>,
    );

    /// The failure table: an LRV group refused on "open" with lens 1's
    /// error and a DecodeFailed notice of the same words, with the error
    /// and no notice (its event not yet drained), with the error and an
    /// OpenFailed notice of other words (the error first), with an
    /// OpenFailed or a DecodeFailed notice's alone and with neither;
    /// refused on "slots", "timing" and "rate"; locked; no group with an
    /// OpenFailed notice and with none; and the master's own group refused
    /// while the player holds it.
    fn failure_rows() -> Vec<FailRow> {
        let lock = |status| {
            Some(LockSnapshot {
                status,
                base: None,
                until: None,
            })
        };
        let refused = |field| lock(LockStatus::Refused { field });
        let error = "/clips/LRV_20250101_120000_01_002.lrv: decoding: Invalid data found when \
                     processing input";
        let errored = vec![
            StreamStatus::default(),
            StreamStatus {
                error: Some(PlayerError::new("decode_failed", error)),
                ..StreamStatus::default()
            },
        ];
        let notice = |kind, what: &str, impact: &str| {
            Notice::new(kind, Severity::Error, what).impact(impact)
        };
        let decode_failed = notice(NoticeKind::DecodeFailed(1), "Decoding stopped", error);
        let open_failed = notice(
            NoticeKind::OpenFailed(0),
            "This file can't be opened",
            "no decoder for h264",
        );
        let open = |why: &str| Some((Failed::Open, why.to_owned()));
        vec![
            (
                refused(field::OPEN),
                true,
                errored.clone(),
                vec![decode_failed.clone()],
                open(error),
            ),
            (
                refused(field::OPEN),
                true,
                errored.clone(),
                Vec::new(),
                open(error),
            ),
            (
                refused(field::OPEN),
                true,
                errored.clone(),
                vec![open_failed.clone()],
                open(error),
            ),
            (
                refused(field::OPEN),
                true,
                Vec::new(),
                vec![open_failed.clone()],
                open("no decoder for h264"),
            ),
            (
                refused(field::OPEN),
                true,
                Vec::new(),
                vec![decode_failed],
                open(error),
            ),
            (
                refused(field::OPEN),
                true,
                Vec::new(),
                Vec::new(),
                open(lock_words(field::OPEN)),
            ),
            (
                refused(field::SLOTS),
                true,
                Vec::new(),
                Vec::new(),
                Some((Failed::Slots, lock_words(field::SLOTS).to_owned())),
            ),
            (
                refused(field::TIMING),
                true,
                Vec::new(),
                Vec::new(),
                Some((Failed::Unpaired, lock_words(field::TIMING).to_owned())),
            ),
            (
                refused(field::RATE),
                true,
                Vec::new(),
                Vec::new(),
                Some((Failed::Unpaired, lock_words(field::RATE).to_owned())),
            ),
            (lock(LockStatus::Locked), true, Vec::new(), Vec::new(), None),
            (
                None,
                true,
                Vec::new(),
                vec![open_failed],
                open("no decoder for h264"),
            ),
            (None, true, Vec::new(), Vec::new(), None),
            (refused(field::STSS), false, errored, Vec::new(), None),
        ]
    }

    /// Whether `rule` gives each of [`failure_rows`] its answer, and the
    /// notice it makes says why in words, never the lock's field's name.
    fn says_why(rule: FailRule<'_>) -> Result<(), String> {
        let name = "LRV_20250101_120000_01_002.lrv";
        for (row, (lock, on_lrv, streams, notices, want)) in failure_rows().into_iter().enumerate()
        {
            let got = rule(lock.as_ref(), on_lrv, &streams, &notices);
            if got != want {
                let errored = streams.iter().filter(|s| s.error.is_some()).count();
                let up: Vec<_> = notices.iter().map(|n| n.kind.clone()).collect();
                return Err(format!(
                    "row {row}, {lock:?} on the LRV {on_lrv} with {errored} errored streams and \
                     {up:?} up: {got:?}, not {want:?}"
                ));
            }
            let (Some((how, why)), Some(LockStatus::Refused { field })) =
                (got, lock.map(|l| l.status))
            else {
                continue;
            };
            let said = failed_notice(name, how, &why).impact;
            if said.contains(&format!(": {field};")) {
                return Err(format!("refused on {field}, it says {said:?}"));
            }
        }
        Ok(())
    }

    /// The rule at f5a2a5e (the M3.14 fix round's L2): a refusal's field
    /// by its name, else an OpenFailed notice's impact, always as an open
    /// that failed.
    fn named_by_field(
        lock: Option<&LockSnapshot>,
        on_lrv: bool,
        _: &[StreamStatus],
        notices: &[Notice],
    ) -> Option<(Failed, String)> {
        let refused = match lock.map(|l| l.status) {
            Some(LockStatus::Refused { field }) if on_lrv => Some(field.to_owned()),
            _ => None,
        };
        refused
            .or_else(|| {
                notices
                    .iter()
                    .find(|n| matches!(n.kind, NoticeKind::OpenFailed(_)))
                    .map(|n| n.impact.clone())
            })
            .map(|why| (Failed::Open, why))
    }

    /// [`failure_reason`] with its streams arm removed, the M3.14 review's
    /// first draft of L2: for "open", an OpenFailed or a DecodeFailed
    /// notice's impact, else the lock's words.
    fn streams_ignored(
        lock: Option<&LockSnapshot>,
        on_lrv: bool,
        _: &[StreamStatus],
        notices: &[Notice],
    ) -> Option<(Failed, String)> {
        failure_reason(lock, on_lrv, &[], notices)
    }

    /// [`failure_reason`] reading the notices before the streams: for
    /// "open", an OpenFailed or a DecodeFailed notice's impact, else the
    /// error a member failed with, else the lock's words.
    fn notices_first(
        lock: Option<&LockSnapshot>,
        on_lrv: bool,
        streams: &[StreamStatus],
        notices: &[Notice],
    ) -> Option<(Failed, String)> {
        let open = Some(LockStatus::Refused { field: field::OPEN });
        match failure_reason(lock, on_lrv, &[], notices) {
            Some((Failed::Open, why))
                if lock.map(|l| l.status) == open && why != lock_words(field::OPEN) =>
            {
                Some((Failed::Open, why))
            }
            _ => failure_reason(lock, on_lrv, streams, notices),
        }
    }

    /// Reaches [`failure_reason`] and [`failed_notice`] (the M3.14 fix
    /// round's L2): a failed LRV's notice says why in the player's words,
    /// for "open" the error a member failed with, else an OpenFailed or a
    /// DecodeFailed notice's, else the lock's words for it; "slots" and
    /// the other fields in the lock's words ([`lock_words`]), "slots" as
    /// an LRV that stopped playing and the rest as one that couldn't be
    /// played in its master's place; and no row's notice names the field.
    ///
    /// Controls: the rule at f5a2a5e, which gave the field's name; the
    /// rule with its streams arm removed, which fails at the row whose
    /// error has no notice yet; and the notices read before the streams,
    /// which fails at the row whose OpenFailed notice says other words.
    #[test]
    fn a_failed_lrv_says_why_in_the_players_words() {
        let why = must_fail("the field's name as the reason", says_why(&named_by_field));
        println!("the rule at f5a2a5e: {why}");
        let why = must_fail("the streams arm removed", says_why(&streams_ignored));
        println!("the streams arm removed: {why}");
        let why = must_fail("the notices read first", says_why(&notices_first));
        println!("the notices read first: {why}");

        says_why(&failure_reason).unwrap();
        let name = "LRV_20250101_120000_01_002.lrv";
        let words = |how| failed_notice(name, how, "why").impact;
        assert_eq!(
            [
                words(Failed::Open),
                words(Failed::Slots),
                words(Failed::Unpaired)
            ],
            [
                "LRV_20250101_120000_01_002.lrv couldn't be opened: why; the master plays",
                "LRV_20250101_120000_01_002.lrv stopped playing: why; the master plays",
                "LRV_20250101_120000_01_002.lrv couldn't be played in its master's place: why; \
                 the master plays",
            ]
        );
    }

    /// An app on lavapipe with no file, as profile.rs's tests build one,
    /// its doctor's check taken as lost.
    fn app() -> SpherecutApp {
        static GPU: OnceLock<Gpu> = OnceLock::new();
        let gpu = GPU.get_or_init(|| Gpu::headless(&AdapterChoice::Cpu).expect("lavapipe"));
        let mut app = SpherecutApp::new(AppParts {
            gpu: gpu.clone(),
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
        app
    }

    /// Each lens's Fallback notice as [`fallback_notice`] gives it, with
    /// the LRV `offer`'s offer or none; lens 1's dismissed.
    fn lenses_fell_back(offer: Option<&str>) -> [Notice; 2] {
        [0, 1].map(|stream| {
            let mut n = fallback_notice(stream, "VA-API", "the decoder failed", offer);
            n.dismissed = stream == 1;
            n
        })
    }

    /// Whether the app's Fallback notices are `want`'s, each as said and
    /// dismissed or not.
    fn fallbacks_are(s: &AppState, want: &[Notice; 2]) -> Result<(), String> {
        for w in want {
            match s.notices.get(&w.kind) {
                Some(n) if n == w => {}
                other => return Err(format!("{:?} is {other:?}, not {w:?}", w.kind)),
            }
        }
        Ok(())
    }

    /// [`offer`] and [`tick`]'s taking back of an offer (the M3.14 fix
    /// round's review of L1's fix, which made a refused lock's master
    /// never switch): with proxies off and an LRV verified for the master
    /// the player holds, a lock still pending or locked offers the LRV
    /// and leaves each lens's offer up through a tick; a lock refused
    /// offers none, and the tick takes back each lens's offer raised
    /// while it was pending, the notice said as it is with no offer and
    /// no button, dismissed or not as it was, so no "Play the LRV" is
    /// left up that a press would leave playing nothing.
    ///
    /// Controls: the pending and locked rows' notices fail the check that
    /// the offers were taken back, and the refused row's fail the check
    /// that they stand.
    #[test]
    fn a_refused_lock_offers_no_lrv_and_takes_its_offer_back() {
        let name = "LRV_20250101_120000_01_002.lrv";
        let master = PathBuf::from("/clips/VID_20250101_120000_00_002.insv");
        let mut app = app();
        let s = &mut app.state;
        s.settings.proxies = Proxies::Off;
        s.proxy_found = Some((master.clone(), verified()));
        s.snapshot.path = Some(master);
        let (offered, plain) = (lenses_fell_back(Some(name)), lenses_fell_back(None));
        for (status, offers) in [
            (LockStatus::Pending, true),
            (LockStatus::Locked, true),
            (LockStatus::Refused { field: "stss" }, false),
        ] {
            s.snapshot.lock = Some(LockSnapshot {
                status,
                base: None,
                until: None,
            });
            assert_eq!(offer(s), offers.then(|| name.to_owned()), "{status:?}");
            for n in offered.clone() {
                s.notices.push(n);
            }
            tick(s);
            let (stand, gone) = if offers {
                (&offered, &plain)
            } else {
                (&plain, &offered)
            };
            fallbacks_are(s, stand).unwrap_or_else(|e| panic!("{status:?}: {e}"));
            let why = must_fail(
                &format!("{status:?}'s notices read the other way"),
                fallbacks_are(s, gone),
            );
            println!("{status:?}: {why}");
        }
    }

    /// The proxy for `master` playing `lrv` (`verified()`'s), its open
    /// failed or not.
    fn open_for(master: &std::path::Path, failed: bool) -> Open {
        let Found::Verified(lrv) = verified() else {
            unreachable!()
        };
        Open {
            master: master.to_path_buf(),
            lrv,
            tracks: [0, 1],
            columns: [(0, 192), (192, 192)],
            master_info: None,
            master_sides: None,
            failed,
        }
    }

    /// [`offer`] and [`tick`]'s taking back of an offer for a failed LRV
    /// (the M3.14 fix round's L3): with proxies off, the master the
    /// player holds locked and its LRV verified, an LRV whose open failed
    /// for the file is offered no more, nor one in force for it, and the
    /// tick takes back each lens's offer, said as it is with no offer and
    /// no button, dismissed or not as it was, since a press would switch
    /// to nothing; a proxy for another file leaves the offer.
    ///
    /// Control: no proxy for the file, as at f5a2a5e's rule, offers the
    /// LRV, and the check that none is offered fails on it.
    #[test]
    fn a_failed_lrv_is_offered_no_more() {
        let name = "LRV_20250101_120000_01_002.lrv";
        let master = PathBuf::from("/clips/VID_20250101_120000_00_002.insv");
        let other = PathBuf::from("/clips/VID_20250101_130000_00_003.insv");
        let mut app = app();
        let s = &mut app.state;
        s.settings.proxies = Proxies::Off;
        s.proxy_found = Some((master.clone(), verified()));
        s.snapshot.path = Some(master.clone());
        s.snapshot.lock = Some(LockSnapshot {
            status: LockStatus::Locked,
            base: None,
            until: None,
        });
        let none = |s: &AppState| match offer(s) {
            None => Ok(()),
            Some(n) => Err(format!("{n} offered")),
        };
        s.proxy = None;
        assert_eq!(offer(s).as_deref(), Some(name), "no proxy");
        let why = must_fail("no proxy for the file", none(s));
        println!("no proxy: {why}");
        s.proxy = Some(open_for(&other, true));
        assert_eq!(offer(s).as_deref(), Some(name), "another file's proxy");
        s.proxy = Some(open_for(&master, true));
        none(s).unwrap_or_else(|e| panic!("the failed LRV: {e}"));
        s.proxy = Some(open_for(&master, false));
        none(s).unwrap_or_else(|e| panic!("the proxy in force: {e}"));
        s.proxy = Some(open_for(&master, true));
        let (offered, plain) = (lenses_fell_back(Some(name)), lenses_fell_back(None));
        for n in offered.clone() {
            s.notices.push(n);
        }
        tick(s);
        fallbacks_are(s, &plain).unwrap();
        let why = must_fail("the offers left up", fallbacks_are(s, &offered));
        println!("the failed LRV's notices: {why}");
        assert!(s.proxy.as_ref().is_some_and(|p| p.failed), "{:?}", s.proxy);
    }

    /// The Lenses notice of an LRV opened alone (the M3.14 fix round's
    /// L16; M3 plan 15, D80): `lone_notice`, its master beside it and
    /// verified or not, heads it "A camera's LRV: its two lenses side by
    /// side", a note of the Lenses kind as the raw file's is, with
    /// `LENSES_PROXY`'s words, the master's button where it is verified
    /// and `LONE_NO_MASTER` after the words where it isn't.
    ///
    /// Control: the raw file's notice, as f5a2a5e's `lone_notice` gave
    /// it, "A camera's raw file: its 2 lenses side by side", fails the
    /// head's check.
    #[test]
    fn a_lone_lrvs_notice_says_it_is_an_lrv() {
        use crate::notices::LENSES_PROXY;

        let head = "A camera's LRV: its two lenses side by side";
        let says = |n: &Notice, impact: &str, action| {
            let got = (
                &n.kind,
                n.severity,
                n.what.as_str(),
                n.impact.as_str(),
                n.action,
            );
            let want = (&NoticeKind::Lenses, Severity::Info, head, impact, action);
            if got == want {
                Ok(())
            } else {
                Err(format!("{got:?}, not {want:?}"))
            }
        };
        let alone = format!("{LENSES_PROXY}; {LONE_NO_MASTER}");
        says(
            &lone_notice(true),
            LENSES_PROXY,
            Some(NoticeAction::OpenMaster),
        )
        .unwrap();
        says(&lone_notice(false), &alone, None).unwrap();
        let raw = Notice::lenses(2, LENSES_PROXY).action(NoticeAction::OpenMaster);
        let why = must_fail(
            "the raw file's head",
            says(&raw, LENSES_PROXY, Some(NoticeAction::OpenMaster)),
        );
        println!("the raw file's head: {why}");
    }
}
