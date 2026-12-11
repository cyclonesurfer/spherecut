//! The LRV proxy's pure parts (M3 plan 15; 3.1's half order; 4.3's P-TRK
//! LRV offset; D71). The window reads two of its rules: the frame-count
//! rule (an LRV pairs with its master only when the master's rate is the
//! LRV's times 1, 2 or 4 exactly and it holds ⌈the master's frames / r⌉,
//! the master's frames the fewer of its two lenses' ([`master_frames`]),
//! as M3.15's analysis requires of the LRV it reads), in its lookup; and
//! the half rule (each member's columns of the packed picture, by one
//! path, [`columns_of`]: from the order the master's pair opened in, the
//! camera file's lens streams and the `lrv_half_track` of camera's table's
//! entry for the camera the files name, the X5's `[1, 0]`), in its switch,
//! on the master's probe ([`columns_for`] takes it to a project's source,
//! for the Tier 2 rows). The Tier 2 rows and the properties read those
//! and the two maps: the frame map (master frame i shows LRV frame
//! ⌊i / r⌋) and its inverse; and the time map (at a master clip time less
//! the LRV's lateness, the LRV frame at or before it, never by index),
//! which takes the LRV's frames to sit at j / rate from 0, as the X5's
//! do. The window keeps to the time map without calling it: it seeks the
//! player exactly to the master clip time less the lateness
//! (`proxy::to_player`), where media's exact seek shows the frame with
//! the greatest pts at or before it, and reads every time back on the
//! master's grid (`AppState::clock_info`, `proxy::master_frame_at`,
//! `proxy::frame_time`); W3 holds the frame it shows to
//! [`lrv_frame_at`]. They decode nothing and read no file.

use spherecut_camera::insta360::known;
use spherecut_core::project::DualFisheye;
use spherecut_core::{FrameRate, Rounding, Time};

/// How an LRV's frames stand to its master's (M3 plan 15, D71).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LrvFrames {
    /// Master frames to one LRV frame: 1, 2 or 4.
    pub r: u32,
    /// The LRV's frame count.
    pub count: u64,
}

/// The frame-count rule (M3 plan 15, D71): `Some` when the master's rate
/// is the LRV's times 1, 2 or 4 exactly, compared as rationals, with the
/// count ⌈`master_frames` / r⌉; `None` otherwise, as M3.15's private
/// `lrv_of` in `crates/export/src/analysis.rs` requires of the LRV it
/// reads. r is the first of 1, 2 and 4 for which the master's numerator
/// times the LRV's denominator is r times the LRV's numerator times the
/// master's denominator, in `u128`, where no rate overflows; a master of
/// no frames has no LRV to pair with and is `None` too.
pub fn lrv_frames(master: FrameRate, master_frames: u64, lrv: FrameRate) -> Option<LrvFrames> {
    if master_frames == 0 {
        return None;
    }
    let (m, l) = (master.as_rational(), lrv.as_rational());
    // Both rates are positive and reduced with a positive denominator, so
    // each product is of two values under 2^63 and, times 4, under 2^128.
    let whole =
        |a: i64, b: i64| u128::from(a.unsigned_abs()).checked_mul(u128::from(b.unsigned_abs()));
    let master_side = whole(m.num(), l.den())?;
    let lrv_side = whole(l.num(), m.den())?;
    let r = [1u32, 2, 4]
        .into_iter()
        .find(|&r| lrv_side.checked_mul(u128::from(r)) == Some(master_side))?;
    Some(LrvFrames {
        r,
        count: master_frames.div_ceil(u64::from(r)),
    })
}

/// The master's frames for the frame-count rule (M3 plan 15, D71): the
/// fewer of its two lens tracks' frames, `lenses` by lens, as M3.15's
/// private `read_master` in `crates/export/src/analysis.rs` takes them,
/// since the pair shows a frame only where both lenses hold it. The
/// window's lookup (`proxy::lrv_of`) gives it the counts of the master's
/// lens tracks' tables, as [`lrv_frames`]'s `master_frames`.
pub fn master_frames(lenses: [u64; 2]) -> u64 {
    lenses[0].min(lenses[1])
}

/// The frame map (M3 plan 15, D71): master frame `i` shows LRV frame
/// ⌊i / r⌋, clamped to the LRV's last (`count` − 1). An `f` the rule
/// didn't give never panics: r 0 is taken as 1 and count 0 as 1.
pub fn lrv_frame_of(i: u64, f: LrvFrames) -> u64 {
    (i / u64::from(f.r.max(1))).min(f.count.saturating_sub(1))
}

/// The frame map's inverse (M3 plan 15, D71): LRV frame `j` is master
/// frame `j` × r, unclamped (a `j` past the LRV's last gives a master
/// frame past the master's), saturating at `u64::MAX`.
pub fn master_frame_of(j: u64, f: LrvFrames) -> u64 {
    j.saturating_mul(u64::from(f.r))
}

/// The time map (M3 plan 15, D71): at master clip time `t`, the LRV
/// frame at or before `t` − `offset`, of an LRV of `count` frames at
/// `lrv`, its frames taken to sit at j / `lrv` from 0, as the X5's LRVs'
/// pts do: on such a file, the frame with the greatest pts at or before
/// `t` − `offset`. It reads no pts, so a file with gaps or a late first
/// pts is outside the rule, and the window's `proxy::fit` doesn't check
/// for one. `offset` is P-TRK's LRV offset (M3 plan 4.3), written as the
/// LRV's lateness: how much later than its master's lens 0 the LRV's
/// first frame is shown, 0 by the tables and, by the pixels, what
/// `lrv_matches_master`'s record says. The sign is the one the window
/// writes in `proxy::to_player`, `proxy::to_proxy`'s seek,
/// `AppState::clock_info`, `proxy::master_frame_at` and
/// `proxy::frame_time`; a change to it changes all six. `None` before
/// the LRV's first frame; its last frame at and after that frame's time.
/// Never by index: at 59.94 and 119.88 the LRV holds a half and a
/// quarter of its master's frames. `None` too for an LRV of no frames,
/// and when `t` − `offset` or its frame doesn't fit in core's exact time
/// (an overflow, which no clip's times reach).
pub fn lrv_frame_at(t: Time, lrv: FrameRate, count: u64, offset: Time) -> Option<u64> {
    let last = count.checked_sub(1)?;
    let since = t.checked_sub(offset).ok()?;
    let j = lrv.time_to_frame(since, Rounding::Floor).ok()?;
    // A negative frame is a time before the LRV's first frame.
    let j = u64::try_from(j).ok()?;
    Some(j.min(last))
}

/// The half rule (M3 plan 15, D71): each member's `(first column, width)`
/// of a packed LRV whose halves are `side` wide. Member k shows the
/// source's track `tracks[k]`, which is the half h with
/// `file[half_track[h]] == tracks[k]`, at `(h × side, side)`; `file` is
/// the camera file's lens streams and `half_track` the track each half
/// shows, left half first. `None` when either member's stream isn't one
/// of the halves' (see below). For the X5's source, tracks `[0, 1]`
/// over the file's lens streams `[0, 1]` and half order `[1, 0]` give
/// `[(832, 832), (0, 832)]` at side 832, and tracks `[1, 0]` swap them.
/// `None` too when a half's track isn't 0 or 1, or both members would
/// show one half, which a file naming one stream for both halves comes
/// to: the halves are then not the source's two lenses.
pub fn columns(
    tracks: [u32; 2],
    file: [usize; 2],
    half_track: [u8; 2],
    side: u32,
) -> Option<[(u32, u32); 2]> {
    // The stream each half shows, left half first.
    let shows = [
        *file.get(usize::from(half_track[0]))?,
        *file.get(usize::from(half_track[1]))?,
    ];
    let half_of = |track: u32| {
        let track = usize::try_from(track).ok()?;
        (0u32..2).find(|&h| shows[h as usize] == track)
    };
    let (h0, h1) = (half_of(tracks[0])?, half_of(tracks[1])?);
    if h0 == h1 {
        return None;
    }
    Some([(h0 * side, side), (h1 * side, side)])
}

/// The half rule on camera's table (M3 plan 15, D71): [`columns`] with
/// the half order of the camera whose files name `model` and `firmware`
/// (their fields 2 and 3), the `lrv_half_track` of `known::lookup`'s
/// entry for them, as [`table_geometry`](crate::project::table_geometry)
/// looks that entry up. A model with no entry gets the X5's half order,
/// as `lookup` gives every such model the X5's entry with the notice
/// `geometry assumed from the X5`. Pure: it reads camera's built-in table
/// and no file, so the window's tick calls it (`proxy::halves`, on the
/// probe's camera and the order the master pair opened in), as do
/// [`columns_for`] and export's agreement test.
pub fn columns_of(
    model: &str,
    firmware: &str,
    tracks: [u32; 2],
    file: [usize; 2],
    side: u32,
) -> Option<[(u32, u32); 2]> {
    let entry = known::lookup(model, firmware);
    columns(tracks, file, entry.lrv_half_track, side)
}

/// [`columns_of`] on `source`'s camera and tracks (M3 plan 15, D71): its
/// model and firmware as the file named them, one it didn't taken as
/// empty, as [`table_geometry`](crate::project::table_geometry) takes
/// them.
pub fn columns_for(source: &DualFisheye, file: [usize; 2], side: u32) -> Option<[(u32, u32); 2]> {
    columns_of(
        source.camera.model.as_deref().unwrap_or_default(),
        source.camera.firmware.as_deref().unwrap_or_default(),
        source.tracks,
        file,
        side,
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngAlgorithm, TestCaseError, TestRng, TestRunner};
    use spherecut_core::Rational;
    use spherecut_core::project::{CalibSnapshot, Camera, Gains, RawStrings};
    use spherecut_sphere::fisheye::V6Reading;
    use spherecut_sphere::rig::{
        Binding, CanvasMap, EulerConv, Extrinsics, Generation, Geometry, QuarterTurn, Status,
        TranslationConv, Tune, TurnAxis,
    };
    use spherecut_testkit::control::must_fail;

    use super::*;

    /// How many cases a property runs: `PROPTEST_CASES`, or 256.
    fn cases() -> u32 {
        std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(256)
    }

    /// The config the properties below run under: [`cases`] cases, with
    /// proptest's own failure persistence, which names this source file.
    fn config() -> ProptestConfig {
        ProptestConfig {
            cases: cases(),
            ..ProptestConfig::default()
        }
    }

    /// A frame rate of `num / den`.
    fn rate(num: i64, den: i64) -> FrameRate {
        FrameRate::new(Rational::new(num, den).unwrap()).unwrap()
    }

    /// 119.88, which core has no constant for.
    fn fps_119_88() -> FrameRate {
        rate(120_000, 1001)
    }

    /// The X5's four master rates, each with 3.1's LRV rate (25 for a 25
    /// fps master, else 29.97) and the r it stands in.
    fn x5_rates() -> [(FrameRate, FrameRate, u32); 4] {
        let ntsc = FrameRate::FPS_29_97;
        [
            (FrameRate::FPS_25, FrameRate::FPS_25, 1),
            (ntsc, ntsc, 1),
            (FrameRate::FPS_59_94, ntsc, 2),
            (fps_119_88(), ntsc, 4),
        ]
    }

    /// A case of the frame-count rule: the master's rate and frames, the
    /// LRV's rate, and the r the master's rate was made from the LRV's
    /// with (`None` for a ratio the rule refuses).
    #[derive(Debug, Clone, Copy)]
    struct CountCase {
        master: FrameRate,
        n: u64,
        lrv: FrameRate,
        r: Option<u32>,
    }

    /// The rates a case is drawn with: the X5's four, any rate times 1, 2
    /// or 4, or any rate times a ratio the rule refuses (3, 1/2 and 30/25
    /// among them).
    fn rates() -> impl Strategy<Value = (FrameRate, FrameRate, Option<u32>)> {
        let den = prop_oneof![Just(1i64), Just(1001)];
        prop_oneof![
            (0usize..4).prop_map(|k| {
                let (master, lrv, r) = x5_rates()[k];
                (master, lrv, Some(r))
            }),
            (
                1i64..=240_000,
                den.clone(),
                prop_oneof![Just(1u32), Just(2), Just(4)]
            )
                .prop_map(|(num, den, r)| (
                    rate(num * i64::from(r), den),
                    rate(num, den),
                    Some(r)
                )),
            (
                1i64..=240_000,
                den,
                prop_oneof![
                    Just((3, 1)),
                    Just((1, 2)),
                    Just((30, 25)),
                    Just((3, 2)),
                    Just((8, 1)),
                    Just((1, 4))
                ]
            )
                .prop_map(|(num, den, (p, q))| (
                    rate(num * p, den * q),
                    rate(num, den),
                    None
                )),
        ]
    }

    /// Cases of the frame-count rule: lengths from 0 to 2^31, most under
    /// 4096, and as often as not a length that isn't a multiple of r.
    fn count_cases() -> impl Strategy<Value = CountCase> {
        let n = prop_oneof![1 => Just(0u64), 12 => 1u64..4096, 4 => 1u64..(1 << 31)];
        (rates(), n, any::<bool>()).prop_map(|((master, lrv, r), n, off)| {
            let n = match r {
                Some(r) if off && r > 1 && n % u64::from(r) == 0 => n + 1,
                _ => n,
            };
            CountCase { master, n, lrv, r }
        })
    }

    /// The frame-count rule's truth for `rule` on case `c`: a ratio the
    /// case was made with outside 1, 2 and 4, or a master of no frames,
    /// refused; else r the case's, r times the LRV's rate the master's
    /// exactly, and the count the fewest LRV frames that cover the
    /// master's (`(count − 1) × r < n ≤ count × r`), which, under 4096
    /// frames, a loop counts as the master frames at a multiple of r.
    fn frame_count_truth(
        rule: impl Fn(FrameRate, u64, FrameRate) -> Option<LrvFrames>,
        c: CountCase,
    ) -> Result<(), String> {
        let got = rule(c.master, c.n, c.lrv);
        let r = match c.r {
            Some(r) if c.n > 0 => r,
            _ => {
                return match got {
                    None => Ok(()),
                    Some(f) => Err(format!("{c:?}: a refused case gave {f:?}")),
                };
            }
        };
        let Some(f) = got else {
            return Err(format!("{c:?}: refused"));
        };
        if f.r != r {
            return Err(format!("{c:?}: r {} where it is {r}", f.r));
        }
        let times = c
            .lrv
            .as_rational()
            .checked_mul(Rational::from_integer(i64::from(f.r)));
        if times != Ok(c.master.as_rational()) {
            return Err(format!("{c:?}: r × the LRV's rate is {times:?}"));
        }
        let (count, r) = (u128::from(f.count), u128::from(f.r));
        let n = u128::from(c.n);
        if count == 0 || (count - 1) * r >= n || n > count * r {
            return Err(format!(
                "{c:?}: {} LRV frames at r {r} don't just cover {} master frames",
                f.count, c.n
            ));
        }
        if c.n < 4096 {
            let looped = (0..c.n).filter(|i| i % u64::from(f.r) == 0).count() as u64;
            if looped != f.count {
                return Err(format!(
                    "{c:?}: {} LRV frames where a loop counts {looped}",
                    f.count
                ));
            }
        }
        Ok(())
    }

    /// A case of the frame map: the master's rate and frames, the LRV's,
    /// its frames as the rule counts them, and a master frame `i` from 0
    /// to 2r past the master's last.
    #[derive(Debug, Clone, Copy)]
    struct MapCase {
        master: FrameRate,
        n: u64,
        lrv: FrameRate,
        f: LrvFrames,
        i: u64,
    }

    /// Cases of the frame map: rates by 1, 2 or 4, lengths from 1 to
    /// 2^31, most under 4096, and `i` anywhere below the master's end or
    /// within 2r past it.
    fn map_cases() -> impl Strategy<Value = MapCase> {
        let n = prop_oneof![3 => 1u64..4096, 1 => 1u64..(1 << 31)];
        (rates(), n, any::<u64>(), any::<bool>()).prop_filter_map(
            "a ratio of 1, 2 or 4",
            |((master, lrv, r), n, pick, past)| {
                let r = r?;
                let f = LrvFrames {
                    r,
                    count: n.div_ceil(u64::from(r)),
                };
                let i = if past {
                    n + pick % (2 * u64::from(r))
                } else {
                    pick % n
                };
                Some(MapCase {
                    master,
                    n,
                    lrv,
                    f,
                    i,
                })
            },
        )
    }

    /// The frame map's truth for `of` and its inverse `inv` on case `c`:
    /// master frame i inside the master shows the LRV frame j whose r
    /// master frames hold it (`j × r ≤ i < (j + 1) × r`), j inside the
    /// LRV, and one past the end the LRV's last; LRV frame j is the
    /// master frame of the same time, exactly, inside the master, and
    /// maps back to j.
    fn frame_map_truth(
        of: impl Fn(u64, LrvFrames) -> u64,
        inv: impl Fn(u64, LrvFrames) -> u64,
        c: MapCase,
    ) -> Result<(), String> {
        let (f, r) = (c.f, u128::from(c.f.r));
        let j = of(c.i, f);
        if c.i < c.n {
            let (j, i) = (u128::from(j), u128::from(c.i));
            if j * r > i || i >= (j + 1) * r || j >= u128::from(f.count) {
                return Err(format!("{c:?}: master frame {i} shows LRV frame {j}"));
            }
        } else if j != f.count - 1 {
            return Err(format!(
                "{c:?}: master frame {} past the end shows LRV frame {j}, not the last",
                c.i
            ));
        }
        for j in [j.min(f.count - 1), 0, f.count - 1] {
            let m = inv(j, f);
            let at = |rate: FrameRate, k: u64| rate.frame_to_time(i64::try_from(k).unwrap());
            if m >= c.n {
                return Err(format!(
                    "{c:?}: LRV frame {j} is master frame {m}, past the end"
                ));
            }
            if at(c.lrv, j) != at(c.master, m) {
                return Err(format!(
                    "{c:?}: LRV frame {j} at {:?} is master frame {m} at {:?}",
                    at(c.lrv, j),
                    at(c.master, m)
                ));
            }
            if of(m, f) != j {
                return Err(format!("{c:?}: LRV frame {j} comes back as {}", of(m, f)));
            }
        }
        Ok(())
    }

    /// A case of the time map: the rates and frames as for the frame map,
    /// the LRV's count, the clip time `t` (master frame `k` plus `u` of a
    /// master frame), and the LRV's lateness.
    #[derive(Debug, Clone, Copy)]
    struct TimeCase {
        master: FrameRate,
        n: u64,
        lrv: FrameRate,
        count: u64,
        k: u64,
        u: Rational,
        t: Time,
        offset: Time,
    }

    /// Cases of the time map: up to 4096 master frames, so that its truth
    /// can scan every LRV frame; `t` a master frame's time from the first
    /// to r past the last, plus a fraction of a frame or, often, none;
    /// the lateness 0 more often than not, else up to 3 LRV frames either
    /// way and a fraction of one.
    fn time_cases() -> impl Strategy<Value = TimeCase> {
        let n = prop_oneof![1 => Just(0u64), 12 => 1u64..256, 4 => 256u64..=4096];
        let q = prop_oneof![Just(1i64), Just(2), Just(3), Just(1001), Just(7919)];
        let u = prop_oneof![
            2 => Just((0i64, 1i64)),
            1 => (q.clone(), any::<u16>()).prop_map(|(q, p)| (i64::from(p) % q, q)),
        ];
        let offset = prop_oneof![
            3 => Just((0i64, 0i64, 1i64)),
            2 => (-3i64..=3, q, any::<u16>()).prop_map(|(m, q, p)| (m, i64::from(p) % q, q)),
        ];
        (rates(), n, any::<u64>(), u, offset).prop_filter_map(
            "a ratio of 1, 2 or 4",
            |((master, lrv, r), n, pick, (p, q), (m, op, oq))| {
                let r = u64::from(r?);
                let count = n.div_ceil(r);
                let k = pick % (n + r + 1);
                let u = Rational::new(p, q).unwrap();
                let frame = |rate: FrameRate, x: Rational| {
                    Time(x.checked_mul(rate.frame_duration().0).unwrap())
                };
                let t = master
                    .frame_to_time(i64::try_from(k).unwrap())
                    .unwrap()
                    .checked_add(frame(master, u))
                    .unwrap();
                let lateness = Rational::from_integer(m)
                    .checked_add(Rational::new(op, oq).unwrap())
                    .unwrap();
                Some(TimeCase {
                    master,
                    n,
                    lrv,
                    count,
                    k,
                    u,
                    t,
                    offset: frame(lrv, lateness),
                })
            },
        )
    }

    /// The real time map on case `c`.
    fn time_map(c: &TimeCase) -> Option<u64> {
        lrv_frame_at(c.t, c.lrv, c.count, c.offset)
    }

    /// The time map's truth for `at` on case `c`: a scan of every LRV
    /// frame's time, shown `offset` late, in exact rationals, for the
    /// last at or before `t`; `None` when none is.
    fn time_map_truth(at: impl Fn(&TimeCase) -> Option<u64>, c: &TimeCase) -> Result<(), String> {
        let shown = |j: u64| {
            c.lrv
                .frame_to_time(i64::try_from(j).unwrap())
                .unwrap()
                .checked_add(c.offset)
                .unwrap()
        };
        let want = (0..c.count).take_while(|&j| shown(j) <= c.t).last();
        let got = at(c);
        if got != want {
            return Err(format!(
                "{c:?}: LRV frame {got:?} where the scan finds {want:?}"
            ));
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(config())]

        /// The frame-count rule over the X5's rates, any rate times 1, 2
        /// or 4 and ratios it refuses, at lengths from 0 to 2^31: what
        /// [`frame_count_truth`] holds. Control:
        /// `the_maps_planted_faults_fail_their_truths`, whose planted
        /// counts fail the same truth.
        #[test]
        fn the_frame_count_rule_holds_over_rates_and_lengths(c in count_cases()) {
            frame_count_truth(lrv_frames, c).map_err(TestCaseError::fail)?;
        }

        /// The frame map floors master frames by r, clamps past the end
        /// and round-trips through its inverse at the same time exactly:
        /// what [`frame_map_truth`] holds, on the counts the frame-count
        /// rule gives. Control: `the_maps_planted_faults_fail_their_truths`.
        #[test]
        fn the_frame_map_floors_by_r_and_round_trips(c in map_cases()) {
            let f = lrv_frames(c.master, c.n, c.lrv).ok_or_else(|| {
                TestCaseError::fail(format!("{c:?}: refused"))
            })?;
            prop_assert_eq!(f, c.f);
            frame_map_truth(lrv_frame_of, master_frame_of, c).map_err(TestCaseError::fail)?;
        }

        /// The time map is the scan's last LRV frame shown at or before
        /// t ([`time_map_truth`], on the LRV's grid of j / rate from 0,
        /// as [`lrv_frame_at`] takes it), so `None` exactly before the
        /// LRV's first frame and its last at and after that frame's
        /// time; with no lateness, at master frame k's own time it is
        /// the frame map's LRV frame of k. Control:
        /// `the_maps_planted_faults_fail_their_truths`.
        #[test]
        fn the_time_map_is_the_greatest_pts_at_or_before_t(c in time_cases()) {
            time_map_truth(time_map, &c).map_err(TestCaseError::fail)?;
            prop_assert_eq!(time_map(&c).is_none(), c.t < c.offset || c.count == 0);
            if c.offset == Time::ZERO && c.u == Rational::ZERO && c.k < c.n {
                let ratio = c.master.as_rational().checked_div(c.lrv.as_rational()).unwrap();
                let r = u32::try_from(ratio.num()).unwrap();
                let f = LrvFrames { r, count: c.count };
                prop_assert_eq!(time_map(&c), Some(lrv_frame_of(c.k, f)));
            }
        }
    }

    /// r as the frame-count rule finds it, for the faults planted beside
    /// it: the first of 1, 2 and 4 that the LRV's rate times is the
    /// master's.
    fn ratio(master: FrameRate, lrv: FrameRate) -> Option<u32> {
        [1u32, 2, 4].into_iter().find(|&r| {
            lrv.as_rational()
                .checked_mul(Rational::from_integer(i64::from(r)))
                == Ok(master.as_rational())
        })
    }

    /// A runner of 256 cases from a fixed seed, keeping no failure.
    fn planted_runner() -> TestRunner {
        TestRunner::new_with_rng(
            Config {
                cases: 256,
                failure_persistence: None,
                ..Config::default()
            },
            TestRng::deterministic_rng(RngAlgorithm::ChaCha),
        )
    }

    /// Each map planted with a fault fails its property's truth, on a
    /// case of its own and on 256 drawn as the property draws them, with
    /// the case it fails at printed: the count by floor (007's 146, not
    /// 147), as the master's frames, from the rounded float ratio (30/25
    /// taken for 1), and with the refusal dropped (3 taken), each
    /// refusing a master of no frames as the rule does, so that it fails
    /// by its fault; the frame map by index, by nearest and unclamped,
    /// and its inverse giving LRV frame j's last master frame,
    /// `j × r + r − 1` (at r 2 and 4 a frame or three late), under the
    /// right frame map; the time map by index, with `<` for `≤`, with
    /// the rate as the decimal 29.97 and with the lateness's sign
    /// flipped. It is the control of the three properties: each planted
    /// map passing its truth is the failure the truth guards against.
    #[test]
    fn the_maps_planted_faults_fail_their_truths() {
        type Rule = fn(FrameRate, u64, FrameRate) -> Option<LrvFrames>;
        let ntsc = FrameRate::FPS_29_97;
        let counts: [(&str, Rule, CountCase); 4] = [
            (
                "the count by floor",
                |m, n, l| {
                    (n > 0).then_some(())?;
                    let r = ratio(m, l)?;
                    Some(LrvFrames {
                        r,
                        count: n / u64::from(r),
                    })
                },
                CountCase {
                    master: fps_119_88(),
                    n: 586,
                    lrv: ntsc,
                    r: Some(4),
                },
            ),
            (
                "the count as the master's frames",
                |m, n, l| {
                    (n > 0).then_some(())?;
                    let r = ratio(m, l)?;
                    Some(LrvFrames { r, count: n })
                },
                CountCase {
                    master: FrameRate::FPS_59_94,
                    n: 190,
                    lrv: ntsc,
                    r: Some(2),
                },
            ),
            (
                "r from the rounded float ratio",
                |m, n, l| {
                    (n > 0).then_some(())?;
                    let r = (m.to_f64() / l.to_f64()).round() as u32;
                    [1, 2, 4].contains(&r).then(|| LrvFrames {
                        r,
                        count: n.div_ceil(u64::from(r)),
                    })
                },
                CountCase {
                    master: FrameRate::FPS_30,
                    n: 150,
                    lrv: FrameRate::FPS_25,
                    r: None,
                },
            ),
            (
                "the refusal dropped",
                |m, n, l| {
                    (n > 0).then_some(())?;
                    let ratio = m.as_rational().checked_div(l.as_rational()).ok()?;
                    let r = u32::try_from(ratio.num())
                        .ok()
                        .filter(|_| ratio.den() == 1)?;
                    Some(LrvFrames {
                        r,
                        count: n.div_ceil(u64::from(r)),
                    })
                },
                CountCase {
                    master: rate(75, 1),
                    n: 150,
                    lrv: FrameRate::FPS_25,
                    r: None,
                },
            ),
        ];
        for (name, rule, fixed) in counts {
            let e = must_fail(name, frame_count_truth(rule, fixed));
            eprintln!("{name}, fixed: {e}");
            let e = must_fail(
                name,
                planted_runner().run(&count_cases(), |c| {
                    frame_count_truth(rule, c).map_err(TestCaseError::fail)
                }),
            );
            eprintln!("{name}, drawn: {e}");
        }

        type Map = fn(u64, LrvFrames) -> u64;
        let case = |master: FrameRate, n: u64, i: u64| {
            let r = ratio(master, ntsc).unwrap();
            MapCase {
                master,
                n,
                lrv: ntsc,
                f: LrvFrames {
                    r,
                    count: n.div_ceil(u64::from(r)),
                },
                i,
            }
        };
        let inverse: Map = |j, f| j * u64::from(f.r);
        let maps: [(&str, Map, Map, MapCase); 4] = [
            (
                "the frame map by index",
                |i, f| i.min(f.count - 1),
                inverse,
                case(FrameRate::FPS_59_94, 190, 3),
            ),
            (
                "the frame map by nearest",
                |i, f| ((i + u64::from(f.r) / 2) / u64::from(f.r)).min(f.count - 1),
                inverse,
                case(FrameRate::FPS_59_94, 190, 1),
            ),
            (
                "the frame map unclamped",
                |i, f| i / u64::from(f.r),
                inverse,
                case(fps_119_88(), 586, 588),
            ),
            (
                "the inverse at the LRV frame's last master frame",
                lrv_frame_of,
                |j, f| j * u64::from(f.r) + u64::from(f.r) - 1,
                case(FrameRate::FPS_59_94, 190, 3),
            ),
        ];
        for (name, map, inverse, fixed) in maps {
            let e = must_fail(name, frame_map_truth(map, inverse, fixed));
            eprintln!("{name}, fixed: {e}");
            let e = must_fail(
                name,
                planted_runner().run(&map_cases(), |c| {
                    frame_map_truth(map, inverse, c).map_err(TestCaseError::fail)
                }),
            );
            eprintln!("{name}, drawn: {e}");
        }

        type At = fn(&TimeCase) -> Option<u64>;
        let at_case = |master: FrameRate, n: u64, t: Time, offset: Time| {
            let r = u64::from(ratio(master, ntsc).unwrap());
            TimeCase {
                master,
                n,
                lrv: ntsc,
                count: n.div_ceil(r),
                k: 0,
                u: Rational::ZERO,
                t,
                offset,
            }
        };
        let lrv_at = |j: i64| ntsc.frame_to_time(j).unwrap();
        let times: [(&str, At, TimeCase); 4] = [
            (
                "the time map by index",
                |c| {
                    let since = c.t.checked_sub(c.offset).ok()?;
                    let k = c.master.time_to_frame(since, Rounding::Floor).ok()?;
                    let k = u64::try_from(k).ok()?;
                    (c.count > 0).then(|| k.min(c.count - 1))
                },
                at_case(
                    FrameRate::FPS_59_94,
                    190,
                    FrameRate::FPS_59_94.frame_to_time(3).unwrap(),
                    Time::ZERO,
                ),
            ),
            (
                "the time map with < for ≤",
                |c| {
                    let since = c.t.checked_sub(c.offset).ok()?;
                    let j = c.lrv.time_to_frame(since, Rounding::Ceil).ok()? - 1;
                    let j = u64::try_from(j).ok()?;
                    (c.count > 0).then(|| j.min(c.count - 1))
                },
                at_case(ntsc, 30, lrv_at(1), Time::ZERO),
            ),
            (
                "the time map at the decimal 29.97",
                |c| {
                    let since = c.t.checked_sub(c.offset).ok()?.to_secs_f64();
                    let j = (since * 29.97).floor();
                    (j >= 0.0 && c.count > 0).then(|| (j as u64).min(c.count - 1))
                },
                at_case(ntsc, 30, lrv_at(1), Time::ZERO),
            ),
            (
                "the time map with the lateness's sign flipped",
                |c| {
                    let since = c.t.checked_add(c.offset).ok()?;
                    let j = c.lrv.time_to_frame(since, Rounding::Floor).ok()?;
                    let j = u64::try_from(j).ok()?;
                    (c.count > 0).then(|| j.min(c.count - 1))
                },
                at_case(ntsc, 30, lrv_at(2), lrv_at(1)),
            ),
        ];
        for (name, at, fixed) in times {
            let e = must_fail(name, time_map_truth(at, &fixed));
            eprintln!("{name}, fixed: {e}");
            let e = must_fail(
                name,
                planted_runner().run(&time_cases(), |c| {
                    time_map_truth(at, &c).map_err(TestCaseError::fail)
                }),
            );
            eprintln!("{name}, drawn: {e}");
        }
    }

    /// Pat's seven X5 pairs, as ffprobe read their tracks: the master's
    /// rate and frames, the LRV's rate, and the r and LRV frames the
    /// rule must give.
    fn seven_pairs() -> [(&'static str, FrameRate, u64, FrameRate, u32, u64); 7] {
        let ntsc = FrameRate::FPS_29_97;
        [
            ("004", ntsc, 114, ntsc, 1, 114),
            ("005", FrameRate::FPS_25, 116, FrameRate::FPS_25, 1, 116),
            ("006", FrameRate::FPS_59_94, 190, ntsc, 2, 95),
            ("007", fps_119_88(), 586, ntsc, 4, 147),
            ("008", ntsc, 966, ntsc, 1, 966),
            ("009", ntsc, 1904, ntsc, 1, 1904),
            ("010", ntsc, 968, ntsc, 1, 968),
        ]
    }

    /// Whether `rule` gives each of the seven pairs its r and its LRV's
    /// frames.
    fn pairs_hold(
        rule: impl Fn(FrameRate, u64, FrameRate) -> Option<LrvFrames>,
    ) -> Result<(), String> {
        for (name, master, n, lrv, r, count) in seven_pairs() {
            let got = rule(master, n, lrv);
            if got != Some(LrvFrames { r, count }) {
                return Err(format!(
                    "{name}: {got:?}, where its LRV holds {count} frames at r {r}"
                ));
            }
        }
        Ok(())
    }

    /// The frame-count rule on Pat's seven X5 pairs, by the rates and
    /// frames ffprobe reads from their tracks (M3 plan amendment 4: the
    /// counts come from the tracks, never the trailer's field 98 or 93):
    /// 006 at 59.94 holds 95 LRV frames at r 2 and 007 at 119.88 holds
    /// 147 at r 4, its last LRV frame being master frame 584 and the LRV
    /// lasting 4.904900 s, 2 master frames longer than the master's
    /// 4.888217 s. camera's `samples_insv_trailer_parses`
    /// (crates/camera/tests/tier2_samples.rs) holds field 98's item 5 to
    /// these seven LRV counts and field 93 to each master's, and
    /// crates/camera/tests/synth_insv.rs holds synth's, so the counts'
    /// two sources stay apart. Control: the count by floor gives 007's
    /// LRV 146 frames.
    #[test]
    fn the_seven_sample_pairs_counts_hold() {
        pairs_hold(lrv_frames).unwrap();
        let (_, master, n, lrv, _, _) = seven_pairs()[3];
        let f = lrv_frames(master, n, lrv).unwrap();
        assert_eq!(master_frame_of(f.count - 1, f), 584);
        let lasts = |rate: FrameRate, frames: u64| {
            rate.frame_to_time(i64::try_from(frames).unwrap()).unwrap()
        };
        let (lrv_lasts, master_lasts) = (lasts(lrv, f.count), lasts(master, n));
        assert_eq!(format!("{:.6}", lrv_lasts.to_secs_f64()), "4.904900");
        assert_eq!(format!("{:.6}", master_lasts.to_secs_f64()), "4.888217");
        assert_eq!(lrv_lasts.checked_sub(master_lasts), Ok(lasts(master, 2)));

        // Control: the count by floor.
        let floor = |m: FrameRate, n: u64, l: FrameRate| {
            let f = lrv_frames(m, n, l)?;
            Some(LrvFrames {
                count: n / u64::from(f.r),
                ..f
            })
        };
        let e = must_fail("the count by floor", pairs_hold(floor));
        assert!(
            e.starts_with("007: Some(LrvFrames { r: 4, count: 146 })"),
            "{e}"
        );
    }

    /// Whether `rule` takes a master's frames as the pair shows them:
    /// lenses of 966 and 965 frames, either way round, make 965, which at
    /// 29.97 pairs with an LRV of 965 frames and not one of 966, and
    /// lenses of equal counts make that count (008's 966).
    fn fewer_hold(rule: impl Fn([u64; 2]) -> u64) -> Result<(), String> {
        let ntsc = FrameRate::FPS_29_97;
        for (lenses, want) in [([966, 965], 965), ([965, 966], 965), ([966, 966], 966)] {
            let got = rule(lenses);
            let pairs = lrv_frames(ntsc, got, ntsc).map(|f| f.count);
            if got != want || pairs != Some(want) {
                return Err(format!(
                    "lenses {lenses:?}: {got} master frames, pairing an LRV of {pairs:?}, \
                     not {want}"
                ));
            }
        }
        Ok(())
    }

    /// A master's frames for the frame-count rule are the fewer of its
    /// lenses' (M3 plan 15; M3.15's `read_master`): what [`fewer_hold`]
    /// holds, at 966 and 965 frames, 008's master with lens 1 one frame
    /// short, as P-TRK (M3 plan 4.3) expects of counts that differ at the
    /// end. Control: lens 0's count alone, the window's lookup before
    /// M3.14's fix round, takes 966 and pairs an LRV of 966.
    #[test]
    fn a_masters_frames_are_its_fewer_lenses() {
        fewer_hold(master_frames).unwrap();
        let e = must_fail("lens 0's count alone", fewer_hold(|l: [u64; 2]| l[0]));
        assert_eq!(
            e,
            "lenses [966, 965]: 966 master frames, pairing an LRV of Some(966), not 965"
        );
    }

    /// A source in the X5's shape, as core's tests make one (its
    /// `x5_like`), but with camera `model` on the firmware the table's
    /// row was measured on, no serial, and `tracks`.
    fn x5_source(model: &str, tracks: [u32; 2]) -> DualFisheye {
        let firmware = known::lookup(model, "").measured_on[0];
        let raw = RawStrings {
            v1: None,
            v2: None,
            v3: None,
            v6: Some("a v6 string of my own".into()),
        };
        DualFisheye {
            camera: Camera {
                make: Some("Insta360".into()),
                model: Some(model.into()),
                firmware: Some(firmware.into()),
                serial: None,
            },
            tracks,
            front_track: 0,
            calibration: CalibSnapshot {
                canvas: [10752, 5376],
                window: [5312, 5312],
                window_offset: [0, 0],
                hash: raw.hash(),
                raw,
                v3: None,
                v6: None,
            },
            geometry: Geometry {
                binding: Binding::Reversed,
                canvas: CanvasMap::C,
                extrinsics: Extrinsics::Stored(EulerConv::PLACEHOLDER),
                turn: TurnAxis::Y,
                tz: TranslationConv::AsStored,
                upright: QuarterTurn::Zero,
                generation: Generation::V6,
                v6: V6Reading::RADIAL_ONLY,
                status: Status::Provisional,
                evidence: "placeholder until the fit".into(),
            },
            tune: Tune::default(),
            gains: Gains::Fixed {
                rgb: [[1.0, 1.0, 1.0], [0.875, 0.875, 0.875]],
            },
            profile: None,
        }
    }

    /// The X5's half order, `[1, 0]` (its left half is track 1), gives
    /// track 0's member the right half and track 1's the left, in the
    /// source's order either way: `[(832, 832), (0, 832)]` for tracks
    /// `[0, 1]`, the plan's (M3 plan 15), and the two swapped for
    /// `[1, 0]`; and `columns_of` reads that order from camera's table
    /// for the X5's model and firmware as its files name them, and
    /// `columns_for` for a source whose camera names them. The table's
    /// row is camera's own and private, so the model is typed here once
    /// and held to the row by `lookup`'s answer, model "X5" and no
    /// notice, and the half order given `columns` is `lookup`'s.
    /// Control: the halves swapped (`[0, 1]`).
    #[test]
    fn columns_follow_the_x5_rows_half_order_in_both_source_orders() {
        let model = "Insta360 X5";
        let firmware = known::lookup(model, "").measured_on[0];
        let row = known::lookup(model, firmware);
        assert_eq!((row.model.as_str(), row.notice), ("X5", None));
        let half = row.lrv_half_track;
        let file = [0, 1];
        assert_eq!(
            columns([0, 1], file, half, 832),
            Some([(832, 832), (0, 832)])
        );
        assert_eq!(
            columns([1, 0], file, half, 832),
            Some([(0, 832), (832, 832)])
        );
        for tracks in [[0, 1], [1, 0]] {
            let want = columns(tracks, file, half, 832);
            assert_eq!(
                columns_of(model, firmware, tracks, file, 832),
                want,
                "{tracks:?}"
            );
            assert_eq!(
                columns_for(&x5_source(model, tracks), file, 832),
                want,
                "{tracks:?}"
            );
        }
        // A typo isn't the X5's row: it gets the X5's order with lookup's
        // notice, so the test's model is the row's.
        let typo = known::lookup("Insta360 X6", "");
        assert_eq!(typo.notice, Some("geometry assumed from the X5"));

        // Control: the halves swapped.
        let plan = |half: [u8; 2]| columns([0, 1], file, half, 832) == Some([(832, 832), (0, 832)]);
        assert!(plan(half));
        must_fail("the halves swapped", plan([0, 1]));
        assert_eq!(
            columns([0, 1], file, [0, 1], 832),
            Some([(0, 832), (832, 832)])
        );
    }

    /// A file whose lens streams aren't the source's tracks gives no
    /// columns: streams 2 and 3 against tracks 0 and 1, or 0 and 2, where
    /// track 1's stream is in no half; nor does a file that names one
    /// stream for both halves. Control: a rule that falls back to the
    /// members' order, member k taking half k, gives some.
    #[test]
    fn columns_refuse_a_file_whose_halves_arent_the_sources() {
        type Halves = Option<[(u32, u32); 2]>;
        let none = |rule: &dyn Fn([u32; 2], [usize; 2]) -> Halves| {
            [[2, 3], [0, 2], [0, 0]]
                .into_iter()
                .find_map(|file| rule([0, 1], file).map(|c| format!("{file:?} gave {c:?}")))
                .map_or(Ok(()), Err)
        };
        none(&|tracks, file| columns(tracks, file, [1, 0], 832)).unwrap();

        // Control: the members' order when the file doesn't say.
        let fallback = |tracks: [u32; 2], file: [usize; 2]| {
            columns(tracks, file, [1, 0], 832).or(Some([(0, 832), (832, 832)]))
        };
        let e = must_fail("the members' order", none(&fallback));
        assert!(e.starts_with("[2, 3] gave"), "{e}");
    }

    /// The half rule's other two refusals, each beside a case one input
    /// away that it places: tracks `[0, 0]`, both members on one stream,
    /// would show one half twice (control: tracks `[0, 1]`); and a half
    /// order naming track 2, which isn't one of the file's two lens
    /// streams, for tracks `[1, 0]` (control: the X5's `[1, 0]`). A file
    /// naming one stream for both halves comes to the first refusal or to
    /// a member in no half (the `[0, 0]` file of
    /// `columns_refuse_a_file_whose_halves_arent_the_sources`).
    #[test]
    fn columns_refuse_one_half_twice_and_a_half_track_out_of_range() {
        let file = [0, 1];
        let refuses = |tracks: [u32; 2], half: [u8; 2]| match columns(tracks, file, half, 832) {
            None => Ok(()),
            Some(c) => Err(format!("tracks {tracks:?}, half order {half:?}: {c:?}")),
        };
        refuses([0, 0], [1, 0]).unwrap();
        let e = must_fail("tracks [0, 1]", refuses([0, 1], [1, 0]));
        assert_eq!(
            e,
            "tracks [0, 1], half order [1, 0]: [(832, 832), (0, 832)]"
        );
        refuses([1, 0], [2, 0]).unwrap();
        let e = must_fail("the half order [1, 0]", refuses([1, 0], [1, 0]));
        assert_eq!(
            e,
            "tracks [1, 0], half order [1, 0]: [(0, 832), (832, 832)]"
        );
    }
}
