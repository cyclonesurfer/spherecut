//! The transport's editor keys (m5-plan 5.4 and 6.3, D124): J, K and L,
//! and the seeks to the cut before and after the playhead.
//!
//! **JKL** drives whichever player the viewer shows (the source, the
//! sequence or the one clip) through its rate. L plays forward at 1,
//! and each press while it plays forward doubles the rate up to 8 (from
//! ½ or ¼, back to 1); J does the same backwards. K pauses and puts the
//! rate back to 1. With K held, a press of L or J steps a frame, and
//! held on together for [`HOLD`] the two play at ¼ that way until either
//! is let go, which pauses again. Shift+L and Shift+J play at ½. Space
//! plays at 1.

use std::time::Duration;

use spherecut_core::{Rational, Time};
use spherecut_media::backend::SeekMode;
use spherecut_playback::{Player, SequencePlayer};

use crate::app::AppState;
use crate::keymap::Action;

/// A press of one of the shuttle's keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// L.
    Forward,
    /// J.
    Back,
    /// K.
    Stop,
    /// Shift+L.
    SlowForward,
    /// Shift+J.
    SlowBack,
}

/// The fastest rate L and J reach.
const FASTEST: i64 = 8;

/// How long K and L (or J) stay held together after the step their
/// press took before they play at ¼, in seconds of the window's time.
pub const HOLD: f64 = 0.25;

/// The shuttle's state between frames.
#[derive(Debug, Default)]
pub struct Jkl {
    /// A step taken with the stop key held: forward or not, and when
    /// (the window's time). Held on with its key, it becomes ¼ play.
    held: Option<(bool, f64)>,
    /// ¼ play from such a hold, which ends when either key is let go.
    creeping: bool,
}

impl Jkl {
    /// While the stop key and L (or J) are held on together after their
    /// step and ¼ play hasn't begun: how long until it does, at the
    /// window's time `now`. The window asks for a pass then, since the
    /// paused player asks for none (the M5.7 review's finding E).
    pub fn hold_left(&self, now: f64) -> Option<Duration> {
        let (_, since) = self.held?;
        if self.creeping {
            return None;
        }
        Duration::try_from_secs_f64((HOLD - (now - since)).max(0.0)).ok()
    }
}

/// The player the viewer's transport drives.
#[derive(Clone, Copy)]
enum Driven<'a> {
    Source(&'a Player),
    Sequence(&'a SequencePlayer),
    Clip(&'a Player),
}

impl Driven<'_> {
    fn rate(self) -> Rational {
        match self {
            Driven::Source(p) | Driven::Clip(p) => p.rate(),
            Driven::Sequence(q) => q.rate(),
        }
    }

    /// Whether it plays or was asked to, as of now (not the snapshot a
    /// pass read: two presses in one pass see the first).
    fn want_play(self) -> bool {
        match self {
            Driven::Source(p) | Driven::Clip(p) => p.want_play(),
            Driven::Sequence(q) => q.want_play(),
        }
    }

    fn set_rate(self, rate: Rational) -> bool {
        match self {
            Driven::Source(p) | Driven::Clip(p) => p.set_rate(rate),
            Driven::Sequence(q) => q.set_rate(rate),
        }
    }

    fn play(self) {
        match self {
            Driven::Source(p) | Driven::Clip(p) => p.play(),
            Driven::Sequence(q) => q.play(),
        }
    }

    fn pause(self) {
        match self {
            Driven::Source(p) | Driven::Clip(p) => p.pause(),
            Driven::Sequence(q) => q.pause(),
        }
    }
}

/// The rate L (`forward`) or J goes to from `rate`, playing or not:
/// doubled up to 8 while it plays that way at 1 or more, else 1 that
/// way.
pub fn next_rate(rate: Rational, playing: bool, forward: bool) -> Rational {
    let sign = if forward { 1 } else { -1 };
    let speed = if rate.is_positive() {
        rate
    } else {
        Rational::ZERO.checked_sub(rate).unwrap_or(Rational::ONE)
    };
    let same_way = rate.is_positive() == forward;
    let n = if playing && same_way && speed >= Rational::ONE {
        speed
            .checked_mul(Rational::from_integer(2))
            .unwrap_or(speed)
            .min(Rational::from_integer(FASTEST))
    } else {
        Rational::ONE
    };
    n.checked_mul(Rational::from_integer(sign)).unwrap_or(n)
}

/// How a rate reads on the transport: `2×`, `−4×`, `½×`; none at 1.
pub fn rate_text(rate: Rational) -> Option<String> {
    if rate == Rational::ONE {
        return None;
    }
    let sign = if rate.is_positive() { "" } else { "−" };
    let speed = if rate.is_positive() {
        rate
    } else {
        Rational::ZERO.checked_sub(rate).unwrap_or(rate)
    };
    let body = match (speed.num(), speed.den()) {
        (n, 1) => n.to_string(),
        (1, 2) => "½".to_owned(),
        (1, 4) => "¼".to_owned(),
        (n, d) => format!("{n}/{d}"),
    };
    Some(format!("{sign}{body}×"))
}

/// The transport's rate, when it is not 1, and a word when reverse falls
/// behind the clock (it plays the frames the decoder reaches).
pub(crate) fn rate_ui(ui: &mut egui::Ui, rate: Rational, behind: bool) {
    if let Some(text) = rate_text(rate) {
        ui.monospace(text)
            .on_hover_text("The rate J, K and L set: K stops and goes back to 1×");
    }
    if behind {
        ui.label("behind")
            .on_hover_text("Backwards this fast, the decoder shows the frames it reaches");
    }
}

impl AppState {
    /// The player the transport drives: the source's in the source view,
    /// the sequence's while it is given, else the one clip's.
    fn driven(&self) -> Option<Driven<'_>> {
        if crate::source_view::showing(self) {
            return self.source.player().map(Driven::Source);
        }
        if let Some(q) = self.seq.as_ref().filter(|q| q.live) {
            return Some(Driven::Sequence(&q.player));
        }
        self.player.as_ref().map(Driven::Clip)
    }

    /// The rate the viewer plays at, as of now.
    pub fn play_rate(&self) -> Rational {
        self.driven().map_or(Rational::ONE, Driven::rate)
    }

    /// Whether what the viewer shows plays or was asked to, as of now
    /// (not the snapshot the pass read).
    pub fn play_wanted(&self) -> bool {
        self.driven().is_some_and(Driven::want_play)
    }

    /// Play what the viewer shows at `rate`; nothing if its player
    /// refuses the rate.
    pub(crate) fn play_at_rate(&mut self, rate: Rational) {
        let Some(d) = self.driven() else {
            return;
        };
        if !d.set_rate(rate) {
            return;
        }
        let playing = d.want_play();
        if !playing && !crate::source_view::showing(self) {
            self.end_look();
        }
        if let Some(d) = self.driven() {
            d.play();
        }
    }

    /// The rate back to 1, playing or not.
    pub(crate) fn normal_rate(&mut self) {
        if let Some(d) = self.driven() {
            d.set_rate(Rational::ONE);
        }
    }

    /// Pause what the viewer shows, the rate back to 1.
    fn stop(&mut self) {
        if let Some(d) = self.driven() {
            d.pause();
            d.set_rate(Rational::ONE);
        }
    }

    /// A press of the shuttle's keys.
    pub(crate) fn shuttle(&mut self, press: Press, ui: &mut egui::Ui) {
        let Some(d) = self.driven() else {
            return;
        };
        let (rate, playing) = (d.rate(), d.want_play());
        let map = &self.settings.shortcuts;
        let (stop_held, now) = ui.input(|i| (map.held(i, Action::Stop), i.time));
        match press {
            Press::Forward | Press::Back => {
                let forward = press == Press::Forward;
                if stop_held {
                    self.stop();
                    self.step(if forward { 1 } else { -1 });
                    self.jkl.held = Some((forward, now));
                    self.jkl.creeping = false;
                    return;
                }
                self.play_at_rate(next_rate(rate, playing, forward));
            }
            Press::Stop => {
                self.jkl = Jkl::default();
                self.stop();
            }
            Press::SlowForward => self.play_at_rate(Rational::new(1, 2).unwrap_or(Rational::ONE)),
            Press::SlowBack => self.play_at_rate(Rational::new(-1, 2).unwrap_or(Rational::ONE)),
        }
    }

    /// Each pass: K held on with L or J after their step plays at ¼ that
    /// way once [`HOLD`] has passed, and letting either go pauses again.
    pub(crate) fn shuttle_tick(&mut self, ui: &egui::Ui) {
        let Some((forward, since)) = self.jkl.held else {
            return;
        };
        let map = &self.settings.shortcuts;
        let key = if forward {
            Action::ShuttleForward
        } else {
            Action::ShuttleBack
        };
        let (both, now) = ui.input(|i| (map.held(i, Action::Stop) && map.held(i, key), i.time));
        if !both {
            self.jkl.held = None;
            if std::mem::take(&mut self.jkl.creeping) {
                self.stop();
            }
            return;
        }
        if !self.jkl.creeping && now - since >= HOLD {
            self.jkl.creeping = true;
            let quarter = if forward { 4 } else { -4 };
            self.play_at_rate(Rational::new(1, quarter).unwrap_or(Rational::ONE));
        } else if self.jkl.creeping {
            // A pass that is not the pointer's still comes while it creeps.
            ui.ctx().request_repaint();
        }
    }
}

/// The cut before (`after` false) or after the playhead, where the viewer
/// shows it: in the source view its In or Out, else its start or end; in
/// a sequence the nearest clip edge on any track, or its start or end;
/// for one clip, its In or Out.
pub fn seek_cut(s: &mut AppState, after: bool) {
    if crate::source_view::showing(s) {
        let Some(at) = crate::source_view::at(s) else {
            return;
        };
        let [start, end] = crate::source_view::marks(s);
        let frame = crate::source_view::media(s).map(|m| m.video.rate.frame_duration());
        let mut edges = vec![Time::ZERO];
        edges.extend(start);
        // Out is the end of the last frame in.
        edges.extend(end.zip(frame).and_then(|(e, f)| e.checked_sub(f).ok()));
        match nearest(&edges, at, after) {
            Some(t) => crate::source_view::seek(s, t, SeekMode::Exact),
            None if after => crate::source_view::seek_end(s, true),
            None => {}
        }
        return;
    }
    if s.sequence_mode() {
        let (Some(at), Some(doc)) = (s.sequence_time(), &s.reframe.doc) else {
            return;
        };
        let seq = doc.project.the_sequence();
        let mut edges = vec![Time::ZERO, seq.end()];
        for clip in seq.tracks.iter().flat_map(|t| &t.clips) {
            edges.push(clip.at);
            edges.push(clip.end());
        }
        if let Some(t) = nearest(&edges, at, after) {
            // The sequence holds a time at its end to its last frame.
            s.seek_sequence(t, SeekMode::Exact);
        }
        return;
    }
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let trim = doc.clip().source;
    let last = trim
        .end
        .checked_sub(doc.rate().frame_duration())
        .unwrap_or(trim.start)
        .max(trim.start);
    let at = s.frame_time();
    if let Some(t) = nearest(&[trim.start, last], at, after) {
        s.seek(t, SeekMode::Exact);
    }
}

/// Shift+M and Ctrl+Shift+M (M5.9): the playhead to the next or the
/// previous marker of the kind M would add there: the sequence's in a
/// sequence, else the clip's inside its trim, and the strip's clip's
/// with the keys the strip's, in a sequence too (the M5.9 review's fifth
/// finding).
pub fn seek_marker(s: &mut AppState, after: bool) {
    let Some(doc) = &s.reframe.doc else {
        return;
    };
    let strip = crate::timeline::in_strip(s);
    if s.sequence_mode() && !strip {
        let Some(at) = s.sequence_time() else {
            return;
        };
        let end = doc.project.the_sequence().end();
        let times: Vec<Time> = crate::timeline_pane::marker_times(&doc.project)
            .into_iter()
            .filter(|t| *t <= end)
            .collect();
        if let Some(t) = nearest(&times, at, after) {
            s.seek_sequence(t, SeekMode::Exact);
        }
        return;
    }
    let clip = doc.clip();
    let times: Vec<Time> = clip
        .markers
        .iter()
        .map(|m| m.at)
        .filter(|t| *t >= clip.source.start && *t < clip.source.end)
        .collect();
    let at = s.frame_time();
    if let Some(t) = nearest(&times, at, after) {
        if s.sequence_mode() {
            // The strip's clip's marker, where the sequence shows it.
            let t = crate::sequence::sequence_of(clip, t);
            s.seek_sequence(t, SeekMode::Exact);
        } else {
            s.seek(t, SeekMode::Exact);
        }
    }
}

/// The nearest of `edges` after `at` (`after`), or before it.
fn nearest(edges: &[Time], at: Time, after: bool) -> Option<Time> {
    let it = edges.iter().copied();
    if after {
        it.filter(|&t| t > at).min()
    } else {
        it.filter(|&t| t < at).max()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(n: i64, d: i64) -> Rational {
        Rational::new(n, d).unwrap()
    }

    /// L doubles while it plays forward, up to 8, and starts at 1 from a
    /// pause, from backwards and from slow motion; J is its mirror.
    #[test]
    fn l_and_j_double_up_to_8_and_start_at_1() {
        let mut rate = Rational::ONE;
        let mut seen = Vec::new();
        for playing in [false, true, true, true, true] {
            rate = next_rate(rate, playing, true);
            seen.push(rate);
        }
        assert_eq!(seen, [r(1, 1), r(2, 1), r(4, 1), r(8, 1), r(8, 1)]);
        assert_eq!(next_rate(r(4, 1), true, false), r(-1, 1));
        assert_eq!(next_rate(r(-2, 1), true, false), r(-4, 1));
        assert_eq!(next_rate(r(-8, 1), true, false), r(-8, 1));
        assert_eq!(next_rate(r(-4, 1), false, false), r(-1, 1));
        assert_eq!(next_rate(r(1, 2), true, true), r(1, 1));
        assert_eq!(next_rate(r(-1, 4), true, false), r(-1, 1));
        assert_eq!(next_rate(r(-2, 1), true, true), r(1, 1));
        assert_eq!(rate_text(Rational::ONE), None);
        assert_eq!(rate_text(r(-4, 1)).as_deref(), Some("−4×"));
        assert_eq!(rate_text(r(1, 2)).as_deref(), Some("½×"));
        assert_eq!(rate_text(r(-1, 4)).as_deref(), Some("−¼×"));
    }

    #[test]
    fn the_nearest_edge_is_strictly_before_or_after() {
        let t = Time::from_secs;
        let edges = [t(0), t(2), t(5), t(2)];
        assert_eq!(nearest(&edges, t(2), true), Some(t(5)));
        assert_eq!(nearest(&edges, t(2), false), Some(t(0)));
        assert_eq!(nearest(&edges, t(5), true), None);
        assert_eq!(nearest(&edges, t(0), false), None);
        assert_eq!(nearest(&edges, t(3), false), Some(t(2)));
    }
}
