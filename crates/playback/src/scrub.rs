//! The pace of scrub grains (M5.7, D124): a player asks its output for
//! a grain of sound ([`spherecut_audio::grain`]) at each keyframe seek
//! (a drag of a playhead, paused) and each step, at the new position;
//! none while it plays, and none while the position runs backwards
//! faster than [`BACK_LIMIT`] times real time, where grains would only
//! chatter.

use std::time::Instant;

use spherecut_core::Time;

/// How fast, in media seconds a second, a position may run backwards
/// and still sound.
pub const BACK_LIMIT: f64 = 4.0;

/// The last position a grain was asked at, and when.
#[derive(Debug, Default)]
pub(crate) struct Scrubbed {
    last: Option<(Time, Instant)>,
}

impl Scrubbed {
    /// Whether a grain is wanted at `at`, moved to at `now`: not where
    /// the position runs backwards past [`BACK_LIMIT`].
    pub(crate) fn wants(&mut self, at: Time, now: Instant) -> bool {
        let back = self.last.is_some_and(|(t0, i0)| {
            let wall = now.saturating_duration_since(i0).as_secs_f64();
            let back = t0.to_secs_f64() - at.to_secs_f64();
            back > 0.0 && back > BACK_LIMIT * wall
        });
        self.last = Some((at, now));
        !back
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn grains_sound_forward_and_slowly_back_but_not_fast_back() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let mut s = Scrubbed::default();
        assert!(s.wants(Time::from_secs(10), ms(0)));
        // Forward, however fast.
        assert!(s.wants(Time::from_secs(20), ms(100)));
        // Back a second in half a second: twice real time.
        assert!(s.wants(Time::from_secs(19), ms(600)));
        // Back five seconds in a second: past the limit.
        assert!(!s.wants(Time::from_secs(14), ms(1600)));
        // Still again, or slowly back: it sounds.
        assert!(s.wants(Time::from_secs(14), ms(1700)));
        assert!(s.wants(Time::from_secs(13), ms(2700)));
    }
}
