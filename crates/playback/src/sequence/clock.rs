//! The clocks of a sequence's playback (m5-plan 5.1 and 5.2, D123): the
//! sequence's own, [`Master`], and each player's view of it,
//! [`ClipClock`].
//!
//! [`Master`] is the clock the sequence plays on: the clock a silent file
//! plays on ([`crate::PlayerParts::clock`]) until the sequence's sound
//! has an output, and that output's audio clock from then on, so that
//! the DAC is the master across cuts as it is within one file. The switch
//! is set once and read with an atomic load: every method returns at
//! once, from any thread.
//!
//! A [`ClipClock`] is the clock one of the two players is built on. While
//! its player shows the clip under the playhead it is *attached*: it
//! shows the sequence's time moved into the clip's media, `t + offset`
//! with `offset = start − at` (`Clip::source_time`'s rule), and its play,
//! pause and set are the sequence's, so a seek within the clip, the
//! preroll that follows it and the player's end work as they do for one
//! file. While its player waits with the next clip's file, it is
//! *detached*: a clock of its own that never runs, which the player's
//! opens and seeks set without touching the sequence. Its state is a
//! sequence lock of atomics, as the other clocks' is.

use std::fmt;
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use spherecut_core::clock::SeqLock;
use spherecut_core::{Clock, Rational, Time};

fn time_of(num: i64, den: i64) -> Time {
    Time(Rational::new(num, den).unwrap_or(Rational::ZERO))
}

/// The sequence's clock (see the module docs).
pub(crate) struct Master {
    /// The clock a silent file plays on.
    base: Arc<dyn Clock>,
    /// The sequence's sound's output's clock, once it has one.
    audio: OnceLock<Arc<dyn Clock>>,
}

impl Master {
    pub fn new(base: Arc<dyn Clock>) -> Master {
        Master {
            base,
            audio: OnceLock::new(),
        }
    }

    fn now(&self) -> &dyn Clock {
        match self.audio.get() {
            Some(a) => a.as_ref(),
            None => self.base.as_ref(),
        }
    }

    /// Follow `audio` from now on, from the time shown at `at`, playing
    /// if the clock played: the time moves over, as a file's player moves
    /// it to its audio's clock. Only the first call counts.
    #[allow(dead_code)] // Until the sequence's sound, the next commit.
    pub fn adopt(&self, audio: Arc<dyn Clock>, at: Instant) {
        if self.audio.get().is_some() {
            return;
        }
        let running = self.base.is_running();
        audio.set(self.base.time_at(at), at);
        if running {
            audio.play(at);
        }
        if self.audio.set(audio).is_ok() {
            self.base.pause(at);
        }
    }

    /// Whether the sequence plays on its sound's output's clock.
    #[allow(dead_code)] // Until the sequence's sound, the next commit.
    pub fn on_audio(&self) -> bool {
        self.audio.get().is_some()
    }
}

impl fmt::Debug for Master {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Master")
            .field("base", &self.base)
            .field("audio", &self.audio.get())
            .finish()
    }
}

impl Clock for Master {
    fn time_at(&self, at: Instant) -> Time {
        self.now().time_at(at)
    }

    fn is_running(&self) -> bool {
        self.now().is_running()
    }

    fn play(&self, at: Instant) {
        self.now().play(at);
    }

    fn pause(&self, at: Instant) {
        self.now().pause(at);
    }

    fn set(&self, time: Time, at: Instant) {
        self.now().set(time, at);
    }
}

/// One player's clock (see the module docs).
pub(crate) struct ClipClock {
    master: Arc<Master>,
    /// 1 while attached; the offset (numerator, denominator); the time of
    /// its own while detached (numerator, denominator).
    state: SeqLock<5>,
}

impl ClipClock {
    /// Detached, at 0.
    pub fn new(master: Arc<Master>) -> ClipClock {
        ClipClock {
            master,
            state: SeqLock::new([0, 0, 1, 0, 1]),
        }
    }

    /// Show the sequence's time moved on by `offset`, a clip's `start −
    /// at`, and pass play, pause and set on to the sequence.
    pub fn attach(&self, offset: Time) {
        self.state.update(|[_, _, _, n, d]| {
            [
                1,
                offset.as_rational().num(),
                offset.as_rational().den(),
                n,
                d,
            ]
        });
    }

    /// A clock of its own again, paused at `at`, which nothing the player
    /// does passes on to the sequence.
    pub fn detach(&self, at: Time) {
        self.state.update(|[_, on, od, _, _]| {
            [0, on, od, at.as_rational().num(), at.as_rational().den()]
        });
    }

    /// The offset while attached.
    pub fn offset(&self) -> Option<Time> {
        let [attached, on, od, _, _] = self.state.read();
        (attached != 0).then(|| time_of(on, od))
    }
}

impl fmt::Debug for ClipClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [attached, on, od, n, d] = self.state.read();
        f.debug_struct("ClipClock")
            .field("attached", &(attached != 0))
            .field("offset", &time_of(on, od))
            .field("own", &time_of(n, d))
            .finish()
    }
}

impl Clock for ClipClock {
    fn time_at(&self, at: Instant) -> Time {
        let [attached, on, od, n, d] = self.state.read();
        if attached == 0 {
            return time_of(n, d);
        }
        let t = self.master.time_at(at);
        t.checked_add(time_of(on, od)).unwrap_or(t)
    }

    fn is_running(&self) -> bool {
        self.offset().is_some() && self.master.is_running()
    }

    fn play(&self, at: Instant) {
        if self.offset().is_some() {
            self.master.play(at);
        }
    }

    fn pause(&self, at: Instant) {
        if self.offset().is_some() {
            self.master.pause(at);
        }
    }

    fn set(&self, time: Time, at: Instant) {
        match self.offset() {
            Some(offset) => self
                .master
                .set(time.checked_sub(offset).unwrap_or(time), at),
            None => self.detach(time),
        }
    }
}

#[cfg(test)]
mod tests {
    use spherecut_core::ManualClock;

    use super::*;

    fn t(n: i64, d: i64) -> Time {
        time_of(n, d)
    }

    #[test]
    fn attached_it_is_the_sequence_moved_into_the_clip_and_detached_its_own() {
        let base = Arc::new(ManualClock::new(t(1, 30)));
        let master = Arc::new(Master::new(base.clone()));
        let clip = ClipClock::new(master.clone());
        let now = Instant::now();
        // Detached: its player's seek never reaches the sequence.
        clip.pause(now);
        clip.set(t(7, 2), now);
        clip.play(now);
        assert_eq!(clip.time_at(now), t(7, 2));
        assert!(!clip.is_running());
        assert_eq!(base.now(), Time::ZERO);
        assert!(!base.is_running());
        // Attached with a clip from media 10 s at sequence 4 s.
        master.set(t(5, 1), now);
        clip.attach(t(6, 1));
        assert_eq!(clip.time_at(now), t(11, 1));
        clip.set(t(12, 1), now);
        assert_eq!(base.now(), t(6, 1));
        clip.play(now);
        assert!(base.is_running() && clip.is_running());
        base.step(3);
        assert_eq!(clip.time_at(now), t(121, 10));
        // Detached again: the sequence runs on without it.
        clip.detach(t(3, 1));
        clip.pause(now);
        assert!(base.is_running());
        assert_eq!(clip.time_at(now), t(3, 1));
    }

    #[test]
    fn the_master_moves_its_time_over_to_the_audio_once() {
        let base = Arc::new(ManualClock::new(t(1, 30)));
        let audio = Arc::new(ManualClock::new(t(1, 30)));
        let master = Master::new(base.clone());
        let now = Instant::now();
        master.set(t(9, 4), now);
        master.play(now);
        master.adopt(audio.clone(), now);
        assert!(master.on_audio());
        assert_eq!(audio.now(), t(9, 4));
        assert!(audio.is_running() && !base.is_running());
        master.pause(now);
        assert!(!audio.is_running());
        // A second output is not taken.
        let other = Arc::new(ManualClock::new(t(1, 30)));
        master.adopt(other.clone(), now);
        master.set(t(1, 1), now);
        assert_eq!(audio.now(), t(1, 1));
        assert_eq!(other.now(), Time::ZERO);
    }
}
