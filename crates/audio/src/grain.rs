//! Scrub grains (M5.7, D124): while the playhead is dragged or stepped
//! with playback paused, a short piece of the sound at the new position
//! plays through the output, faded in and out, once each time the
//! position moves.
//!
//! The engine asks for a grain at a clip time ([`Output::grain`]); the
//! decode side sees the request ([`Sink::grain_asked`]), decodes
//! [`GRAIN`] of sound from there off the real-time thread and hands it
//! over faded ([`Sink::put_grain`]); the callback, while the clock is
//! paused, plays the newest grain handed over that it hasn't played,
//! after the one it is playing ends. A grain asked while another is on
//! its way supersedes it: only the newest is decoded.
//!
//! The hand-over is lock-free and allocates nothing after the output
//! is made, as the ring is: two slots of atomics, each with a sequence
//! number that is odd while the decode side writes it. The decode side
//! writes the slot the callback isn't reading and then publishes it;
//! the callback marks the slot it reads, and checks the slot's sequence
//! number around each copy, so that a slot written over while it read
//! (the decode side having looked at the mark just before it was set)
//! plays as silence rather than as a mix of two grains.
//!
//! [`Output::grain`]: crate::Output::grain
//! [`Sink::grain_asked`]: crate::Sink::grain_asked
//! [`Sink::put_grain`]: crate::Sink::put_grain

use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering, fence};
use std::time::Duration;

use spherecut_core::clock::SeqLock;
use spherecut_core::{Rational, Time};

/// How long a grain is.
pub const GRAIN: Duration = Duration::from_millis(40);

/// How long its fade in and its fade out each take.
pub const FADE: Duration = Duration::from_millis(5);

struct Slot {
    /// Odd while the decode side writes the slot.
    seq: AtomicU64,
    /// The grain it holds (0 for none), its first frame's sample on the
    /// clip's axis at the output rate, and its frame count.
    id: AtomicU64,
    start: AtomicI64,
    frames: AtomicU32,
    samples: Box<[AtomicU32]>,
}

/// The grains' shared state (see the module docs).
pub(crate) struct Grains {
    channels: usize,
    /// Frames a grain holds, and its fades'.
    capacity: usize,
    fade: usize,
    /// The newest grain asked for: [generation, its time's numerator and
    /// denominator]; generation 0 for none.
    asked: SeqLock<3>,
    slots: [Slot; 2],
    /// The newest grain handed over, as generation × 2 + its slot; 0 for
    /// none.
    published: AtomicU64,
    /// The slot the callback reads, plus 1; 0 for none.
    reading: AtomicU64,
    /// The newest generation the callback is done with (played, cut
    /// short or passed over), or that a play dropped.
    done: AtomicU64,
    /// Grains played to their end.
    played: AtomicU64,
}

impl std::fmt::Debug for Grains {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grains")
            .field("capacity", &self.capacity)
            .field("asked", &self.asked.read()[0])
            .field("published", &(self.published.load(Ordering::Relaxed) / 2))
            .field("done", &self.done.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

/// Frames in `d` at `rate`.
fn frames(d: Duration, rate: u32) -> usize {
    usize::try_from(d.as_nanos() * u128::from(rate) / 1_000_000_000).unwrap_or(0)
}

/// The fade's gain at frame `i` of a grain of `n` frames: rising over
/// the first `fade` frames and falling over the last, 1 between.
pub fn envelope(i: usize, n: usize, fade: usize) -> f32 {
    if fade == 0 || n == 0 {
        return 1.0;
    }
    let from_end = n.saturating_sub(i + 1);
    let k = i.min(from_end);
    if k >= fade {
        1.0
    } else {
        (k as f32 + 0.5) / fade as f32
    }
}

impl Grains {
    pub(crate) fn new(rate: u32, channels: u16) -> Self {
        let channels = usize::from(channels.max(1));
        let capacity = frames(GRAIN, rate).max(1);
        let slot = || Slot {
            seq: AtomicU64::new(0),
            id: AtomicU64::new(0),
            start: AtomicI64::new(0),
            frames: AtomicU32::new(0),
            samples: (0..capacity * channels)
                .map(|_| AtomicU32::new(0))
                .collect(),
        };
        Grains {
            channels,
            capacity,
            fade: frames(FADE, rate).min(capacity / 2),
            asked: SeqLock::new([0, 0, 1]),
            slots: [slot(), slot()],
            published: AtomicU64::new(0),
            reading: AtomicU64::new(0),
            done: AtomicU64::new(0),
            played: AtomicU64::new(0),
        }
    }

    /// Frames a grain holds.
    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    /// Ask for a grain at clip time `at`, superseding any asked before.
    pub(crate) fn ask(&self, at: Time) {
        self.asked
            .update(|[id, _, _]| [id + 1, at.0.num(), at.0.den()]);
    }

    /// The newest grain asked for after generation `seen`, and its time;
    /// none once it is dropped ([`drop_all`](Self::drop_all)).
    pub(crate) fn asked_after(&self, seen: u64) -> Option<(u64, Time)> {
        let [id, num, den] = self.asked.read();
        let id = u64::try_from(id).ok()?;
        if id <= seen || id <= self.done() {
            return None;
        }
        let at = Rational::new(num, den).map(Time).ok()?;
        Some((id, at))
    }

    /// Drop every grain asked for or handed over so far: none of them is
    /// decoded or played from now on, and the one playing stops at the
    /// callback's next look. Any thread; never waits.
    pub(crate) fn drop_all(&self) {
        let [id, _, _] = self.asked.read();
        let published = self.published.load(Ordering::Acquire) / 2;
        self.finish(u64::try_from(id).unwrap_or(0).max(published));
    }

    /// Whether a grain handed over is still to be played or playing.
    pub(crate) fn pending(&self) -> bool {
        self.published.load(Ordering::Acquire) / 2 > self.done.load(Ordering::Acquire)
    }

    /// Hand over grain `id`, `data`'s frames (interleaved) from sample
    /// `start`, faded, as many as a grain holds. The decode side only.
    pub(crate) fn put(&self, id: u64, start: i64, data: &[f32]) {
        let ch = self.channels;
        let n = (data.len() / ch).min(self.capacity);
        if n == 0 {
            return;
        }
        // The slot the callback isn't reading.
        let reading = self.reading.load(Ordering::Acquire);
        let index = if reading == 1 { 1 } else { 0 };
        let slot = &self.slots[index];
        slot.seq.fetch_add(1, Ordering::AcqRel);
        fence(Ordering::Release);
        slot.id.store(id, Ordering::Relaxed);
        slot.start.store(start, Ordering::Relaxed);
        slot.frames
            .store(u32::try_from(n).unwrap_or(u32::MAX), Ordering::Relaxed);
        let fade = self.fade.min(n / 2);
        for i in 0..n {
            let gain = envelope(i, n, fade);
            for c in 0..ch {
                let v = data.get(i * ch + c).copied().unwrap_or(0.0) * gain;
                if let Some(s) = slot.samples.get(i * ch + c) {
                    s.store(v.to_bits(), Ordering::Relaxed);
                }
            }
        }
        slot.seq.fetch_add(1, Ordering::Release);
        self.published
            .store(id * 2 + index as u64, Ordering::Release);
    }

    /// The newest grain handed over, if newer than `done`: its
    /// generation and slot. The callback only.
    pub(crate) fn newest(&self, done: u64) -> Option<(u64, usize)> {
        let p = self.published.load(Ordering::Acquire);
        let id = p / 2;
        (id > done).then_some((id, (p % 2) as usize))
    }

    /// Mark slot `index` read (or none); the callback only.
    pub(crate) fn mark(&self, index: Option<usize>) {
        self.reading
            .store(index.map_or(0, |i| i as u64 + 1), Ordering::Release);
        fence(Ordering::SeqCst);
    }

    /// Grains played to their end.
    pub(crate) fn played(&self) -> u64 {
        self.played.load(Ordering::Relaxed)
    }

    /// A grain played to its end; the callback only.
    pub(crate) fn count_played(&self) {
        self.played.fetch_add(1, Ordering::Relaxed);
    }

    /// The newest generation the callback is done with.
    pub(crate) fn done(&self) -> u64 {
        self.done.load(Ordering::Acquire)
    }

    /// The callback is done with generation `id`.
    pub(crate) fn finish(&self, id: u64) {
        self.done.fetch_max(id, Ordering::AcqRel);
    }

    /// Copy grain `id`'s frames from `offset` of slot `index` into
    /// `out` (interleaved, the output's channels), the rest of `out`
    /// silence: its first sample and the frames copied, or `None` (and
    /// `out` silent) if the slot no longer holds the grain or was written
    /// over meanwhile. The callback only: atomics, no lock.
    pub(crate) fn copy(
        &self,
        index: usize,
        id: u64,
        offset: usize,
        out: &mut [f32],
    ) -> Option<(i64, usize)> {
        let ch = self.channels;
        let slot = self.slots.get(index)?;
        let before = slot.seq.load(Ordering::Acquire);
        if before % 2 == 1 || slot.id.load(Ordering::Relaxed) != id {
            out.fill(0.0);
            return None;
        }
        let total = slot.frames.load(Ordering::Relaxed) as usize;
        let start = slot.start.load(Ordering::Relaxed);
        let n = total.saturating_sub(offset).min(out.len() / ch);
        for (i, o) in out.iter_mut().enumerate() {
            *o = if i < n * ch {
                slot.samples
                    .get(offset * ch + i)
                    .map_or(0.0, |s| f32::from_bits(s.load(Ordering::Relaxed)))
            } else {
                0.0
            };
        }
        fence(Ordering::Acquire);
        if slot.seq.load(Ordering::Relaxed) != before {
            out.fill(0.0);
            return None;
        }
        Some((start + offset as i64, n))
    }

    /// Frames of grain `id` in slot `index`.
    pub(crate) fn frames_of(&self, index: usize) -> usize {
        self.slots
            .get(index)
            .map_or(0, |s| s.frames.load(Ordering::Acquire) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_envelope_rises_and_falls_over_its_fades() {
        let n = 10;
        let g: Vec<f32> = (0..n).map(|i| envelope(i, n, 3)).collect();
        assert!(g[0] < g[1] && g[1] < g[2] && g[2] < 1.0);
        assert_eq!(&g[3..7], &[1.0; 4]);
        assert!(g[9] < g[8] && g[8] < g[7]);
        assert_eq!(g[0], g[9]);
    }

    #[test]
    fn a_grain_handed_over_is_copied_once_and_a_written_slot_reads_as_silence() {
        let grains = Grains::new(1000, 1);
        assert_eq!(grains.capacity(), 40);
        grains.ask(Time::from_secs(2));
        let (id, at) = grains.asked_after(0).unwrap();
        assert_eq!(at, Time::from_secs(2));
        assert!(grains.asked_after(id).is_none());
        grains.put(id, 2000, &[1.0; 40]);
        assert!(grains.pending());
        let (g, slot) = grains.newest(0).unwrap();
        assert_eq!(g, id);
        grains.mark(Some(slot));
        let mut out = [9.0f32; 32];
        assert_eq!(grains.copy(slot, id, 0, &mut out), Some((2000, 32)));
        assert!(out[0] < 1.0 && out[10] == 1.0);
        // The next grain goes to the other slot while this one is read.
        grains.put(id + 1, 3000, &[0.5; 40]);
        assert_eq!(grains.copy(slot, id, 32, &mut out), Some((2032, 8)));
        assert!(out[8..].iter().all(|v| *v == 0.0));
        grains.finish(id);
        assert_eq!(grains.newest(id).map(|(g, _)| g), Some(id + 1));
        // A slot holding another grain reads as silence.
        assert_eq!(grains.copy(slot, id + 1, 0, &mut out), None);
        assert!(out.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn dropped_grains_are_neither_decoded_nor_played() {
        let grains = Grains::new(1000, 1);
        // One handed over and one asked for after it: a play drops both.
        grains.ask(Time::from_secs(1));
        let (first, _) = grains.asked_after(0).unwrap();
        grains.put(first, 1000, &[1.0; 40]);
        grains.ask(Time::from_secs(2));
        assert!(grains.pending() && grains.asked_after(first).is_some());
        grains.drop_all();
        assert!(!grains.pending());
        assert!(grains.newest(grains.done()).is_none());
        assert!(grains.asked_after(first).is_none());
        // One decoded meanwhile and handed over after the drop: not played.
        grains.put(first + 1, 2000, &[1.0; 40]);
        assert!(grains.newest(grains.done()).is_none());
        // The next asked for plays.
        grains.ask(Time::from_secs(3));
        let (next, _) = grains.asked_after(first + 1).unwrap();
        grains.put(next, 3000, &[1.0; 40]);
        assert_eq!(grains.newest(grains.done()).map(|(g, _)| g), Some(next));
    }
}
