//! Playing at other rates than 1 (M5.7, D124): fast and slow, forward
//! and backward ([`spherecut_core::clock::RATES`]).
//!
//! The clocks a player runs on without sound ([`SystemClock`], and
//! [`ManualClock`] in the tests) take every rate. An audio output's clock
//! doesn't: it shows the time of the sample heard, and the sound plays
//! at 1 only (a pitch-kept 2x needs M5.11's stretch). So a file or a
//! sequence with sound runs on a [`RatedClock`]: the sound's clock at 1,
//! and a clock of its own at any other rate, with the sound paused, so
//! muted. A change of rate moves the time over from one clock to the
//! other at the instant it is made, running or paused as before; back at
//! 1, the sound starts again from the time shown (a new epoch of the
//! output's clock), and its clock holds the picture at that time until
//! the sound is heard, as after a seek, so the two stay in sync.
//!
//! [`RatedOutput`] is a file's [`AudioOutput`] with its clock so: the
//! open worker wraps the output it opens, so that the decode workers and
//! the presenter follow the same clock.
//!
//! [`SystemClock`]: spherecut_core::SystemClock
//! [`ManualClock`]: spherecut_core::ManualClock

use std::fmt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use spherecut_audio::OutputStats;
use spherecut_core::clock::{SeqLock, is_rate};
use spherecut_core::{Clock, Rational, Time};

use crate::audio::AudioOutput;

/// The sound's clock at rate 1, a clock of its own at any other (see the
/// module docs). Every method returns at once, from any thread.
pub(crate) struct RatedClock {
    /// The sound's clock, which runs at 1 only.
    audio: Arc<dyn Clock>,
    /// The clock video runs on at any other rate: one that takes them.
    free: Arc<dyn Clock>,
    /// The rate (numerator, denominator).
    rate: SeqLock<2>,
}

impl RatedClock {
    /// On `audio`, at rate 1; `free` runs at the other rates.
    pub fn new(audio: Arc<dyn Clock>, free: Arc<dyn Clock>) -> Self {
        RatedClock {
            audio,
            free,
            rate: SeqLock::new([1, 1]),
        }
    }

    /// On `free` already, at `rate`, which it runs at: the sound's clock
    /// is paused at its time, for a clock adopted while a rate other
    /// than 1 plays.
    pub fn off_audio(
        audio: Arc<dyn Clock>,
        free: Arc<dyn Clock>,
        rate: Rational,
        at: Instant,
    ) -> Self {
        audio.pause(at);
        audio.set(free.time_at(at), at);
        RatedClock {
            audio,
            free,
            rate: SeqLock::new([rate.num(), rate.den()]),
        }
    }

    /// Whether video follows the sound's clock: at rate 1.
    pub fn on_audio(&self) -> bool {
        self.rate() == Rational::ONE
    }

    fn now(&self) -> &dyn Clock {
        if self.on_audio() {
            self.audio.as_ref()
        } else {
            self.free.as_ref()
        }
    }
}

impl fmt::Debug for RatedClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RatedClock")
            .field("rate", &self.rate())
            .field("audio", &self.audio)
            .field("free", &self.free)
            .finish()
    }
}

impl Clock for RatedClock {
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

    fn rate(&self) -> Rational {
        let [n, d] = self.rate.read();
        Rational::new(n, d).unwrap_or(Rational::ONE)
    }

    fn set_rate(&self, rate: Rational, at: Instant) -> bool {
        if !is_rate(rate) {
            return false;
        }
        let was = self.rate();
        if was == rate {
            return true;
        }
        if was == Rational::ONE {
            // Off the sound: its time moves over to the free clock, and
            // the sound pauses, which mutes it.
            if !self.free.set_rate(rate, at) {
                return false;
            }
            let t = self.audio.time_at(at);
            let running = self.audio.is_running();
            self.audio.pause(at);
            self.free.pause(at);
            self.free.set(t, at);
            if running {
                self.free.play(at);
            }
        } else if rate == Rational::ONE {
            // Back to the sound, from the time shown: a new epoch of its
            // clock, which holds the time until the sound is heard.
            let t = self.free.time_at(at);
            let running = self.free.is_running();
            self.free.pause(at);
            self.free.set_rate(Rational::ONE, at);
            self.audio.set(t, at);
            if running {
                self.audio.play(at);
            }
        } else if !self.free.set_rate(rate, at) {
            return false;
        }
        self.rate.update(|_| [rate.num(), rate.den()]);
        true
    }
}

/// A file's audio output whose clock is a [`RatedClock`] over the
/// output's and the player's own (see the module docs).
#[derive(Debug)]
pub(crate) struct RatedOutput {
    inner: Arc<dyn AudioOutput>,
    clock: Arc<RatedClock>,
}

impl RatedOutput {
    /// `inner`, with `free` the clock video runs on at the rates other
    /// than 1.
    pub fn wrap(inner: Arc<dyn AudioOutput>, free: Arc<dyn Clock>) -> Arc<dyn AudioOutput> {
        let clock = Arc::new(RatedClock::new(inner.clock(), free));
        Arc::new(RatedOutput { inner, clock })
    }
}

impl AudioOutput for RatedOutput {
    fn clock(&self) -> Arc<dyn Clock> {
        self.clock.clone()
    }

    /// Off the sound, there is none to wait for.
    fn ready(&self, ahead: Duration) -> bool {
        !self.clock.on_audio() || self.inner.ready(ahead)
    }

    fn start(&self, origin: Option<Time>) {
        self.inner.start(origin);
    }

    fn fall_back(&self, at: Instant) {
        if self.clock.on_audio() {
            self.inner.fall_back(at);
        }
    }

    fn stats(&self) -> Option<OutputStats> {
        self.inner.stats()
    }

    fn grain(&self, at: Time) {
        self.inner.grain(at);
    }

    fn drop_grains(&self) {
        self.inner.drop_grains();
    }
}

#[cfg(test)]
mod tests {
    use spherecut_core::{FrameRate, ManualClock};

    use super::*;

    fn t(n: i64, d: i64) -> Time {
        Time(Rational::new(n, d).unwrap())
    }

    #[test]
    fn off_1_the_free_clock_runs_and_the_sound_pauses_back_at_1_it_plays_from_there() {
        let now = Instant::now();
        let (out, sink, _dev) =
            spherecut_audio::FakeAudioDevice::new(spherecut_audio::FakeConfig::default(), now);
        let audio: Arc<dyn Clock> = out.clock();
        let free = Arc::new(ManualClock::new(FrameRate::FPS_30.frame_duration()));
        let c = RatedClock::new(audio.clone(), free.clone());
        c.set(t(2, 1), now);
        c.play(now);
        assert!(audio.is_running() && !free.is_running());
        // An audio clock takes 1 alone.
        assert!(!audio.set_rate(Rational::from_integer(2), now));
        assert!(c.set_rate(Rational::from_integer(-4), now));
        assert!(!audio.is_running(), "muted");
        assert!(free.is_running());
        assert_eq!(c.time_at(now), t(2, 1));
        free.step(3);
        assert_eq!(c.time_at(now), t(8, 5));
        assert_eq!(c.rate(), Rational::from_integer(-4));
        // From rate to rate, on the free clock.
        assert!(c.set_rate(Rational::new(1, 2).unwrap(), now));
        free.step(6);
        assert_eq!(c.time_at(now), t(17, 10));
        // Back at 1: the sound's clock from the time shown, playing, in a
        // new epoch; the free clock paused at 1.
        let epoch = sink.want().epoch;
        assert!(c.set_rate(Rational::ONE, now));
        assert!(audio.is_running() && !free.is_running());
        assert_eq!(free.rate(), Rational::ONE);
        assert!(sink.want().epoch > epoch);
        assert_eq!(sink.want().at, t(17, 10));
        assert_eq!(c.time_at(now), t(17, 10));
        // A rate not listed changes nothing.
        assert!(!c.set_rate(Rational::from_integer(3), now));
        assert!(c.on_audio());
        // Adopted off 1: on the free clock, the sound paused at its time.
        free.set_rate(Rational::from_integer(2), now);
        let off =
            RatedClock::off_audio(audio.clone(), free.clone(), Rational::from_integer(2), now);
        assert!(!off.on_audio() && !audio.is_running());
        assert_eq!(audio.time_at(now), free.time_at(now));
    }
}
