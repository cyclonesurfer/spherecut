//! The transport's editor keys (m5-plan 5.4 and 6.3, D124): J, K and L,
//! and the seeks to the cut before and after the playhead.

use spherecut_core::Time;
use spherecut_media::backend::SeekMode;

use crate::app::AppState;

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

impl AppState {
    /// Whether what the viewer shows plays, or will once its seek lands.
    pub(crate) fn wants_play(&self) -> bool {
        if crate::source_view::showing(self) {
            return crate::source_view::wants_play(self);
        }
        self.snapshot.want_play
    }

    /// A press of the shuttle's keys.
    pub(crate) fn shuttle(&mut self, press: Press, _ui: &mut egui::Ui) {
        let playing = self.wants_play();
        match press {
            Press::Forward | Press::SlowForward => {
                if !playing {
                    self.toggle_play();
                }
            }
            Press::Stop | Press::Back | Press::SlowBack => {
                if playing {
                    self.toggle_play();
                }
            }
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
