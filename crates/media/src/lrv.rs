//! The LRV proxy's pure parts (M3 plan 15; 3.1's half order; 4.3's P-TRK
//! LRV offset; D71), shared by the window, the Tier 2 rows and their
//! properties, so that each reads one rule: the frame-count rule (an LRV
//! pairs with its master only when the master's rate is the LRV's times
//! 1, 2 or 4 exactly, as M3.15's analysis requires of the LRV it reads);
//! the frame map (master frame i shows LRV frame ⌊i / r⌋) and its
//! inverse; the time map (at a master clip time, the LRV frame with the
//! greatest pts at or before it less the LRV's lateness, never by index);
//! and the half rule (each member's columns of the packed picture, from
//! the source's tracks, the camera file's lens streams and camera's
//! table's `lrv_half_track`, the X5's `[1, 0]`). They decode nothing and
//! read no file.
//!
//! M3.14 unit (a) builds it; every function is a `todo!()` until then.

use spherecut_core::project::DualFisheye;
use spherecut_core::{FrameRate, Time};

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
/// reads.
#[expect(unused_variables, reason = "M3.14 unit (a) writes the body")]
pub fn lrv_frames(master: FrameRate, master_frames: u64, lrv: FrameRate) -> Option<LrvFrames> {
    todo!("M3.14 unit (a)")
}

/// The frame map (M3 plan 15, D71): master frame `i` shows LRV frame
/// ⌊i / r⌋, clamped to the LRV's last (`count` − 1).
#[expect(unused_variables, reason = "M3.14 unit (a) writes the body")]
pub fn lrv_frame_of(i: u64, f: LrvFrames) -> u64 {
    todo!("M3.14 unit (a)")
}

/// The frame map's inverse (M3 plan 15, D71): LRV frame `j` is master
/// frame `j` × r.
#[expect(unused_variables, reason = "M3.14 unit (a) writes the body")]
pub fn master_frame_of(j: u64, f: LrvFrames) -> u64 {
    todo!("M3.14 unit (a)")
}

/// The time map (M3 plan 15, D71): at master clip time `t`, the LRV
/// frame with the greatest pts at or before `t` − `offset`, of an LRV of
/// `count` frames at `lrv`. `offset` is P-TRK's LRV offset (M3 plan 4.3),
/// written as the LRV's lateness: how much later than its master's lens 0
/// the LRV's first frame is shown, 0 by the tables and, by the pixels,
/// what `lrv_matches_master`'s record says. The sign is written once,
/// here. `None` before the LRV's first frame; its last frame at and after
/// that frame's time. Never by index: at 59.94 and 119.88 the LRV holds a
/// half and a quarter of its master's frames.
#[expect(unused_variables, reason = "M3.14 unit (a) writes the body")]
pub fn lrv_frame_at(t: Time, lrv: FrameRate, count: u64, offset: Time) -> Option<u64> {
    todo!("M3.14 unit (a)")
}

/// The half rule (M3 plan 15, D71): each member's `(first column, width)`
/// of a packed LRV whose halves are `side` wide. Member k shows the
/// source's track `tracks[k]`, which is the half h with
/// `file[half_track[h]] == tracks[k]`, at `(h × side, side)`; `file` is
/// the camera file's lens streams and `half_track` the track each half
/// shows, left half first. `None` when either member's stream isn't one
/// of the halves'. For the X5's source, tracks `[0, 1]` over the file's
/// lens streams `[0, 1]` and half order `[1, 0]` give
/// `[(832, 832), (0, 832)]` at side 832, and tracks `[1, 0]` swap them.
#[expect(unused_variables, reason = "M3.14 unit (a) writes the body")]
pub fn columns(
    tracks: [u32; 2],
    file: [usize; 2],
    half_track: [u8; 2],
    side: u32,
) -> Option<[(u32, u32); 2]> {
    todo!("M3.14 unit (a)")
}

/// [`columns`] with `source`'s tracks and the half order of its camera
/// from camera's table: `known::lookup` on its model and firmware, as
/// [`table_geometry`](crate::project::table_geometry) reads it, and that
/// entry's `lrv_half_track` (M3 plan 15, D71).
#[expect(unused_variables, reason = "M3.14 unit (a) writes the body")]
pub fn columns_for(source: &DualFisheye, file: [usize; 2], side: u32) -> Option<[(u32, u32); 2]> {
    todo!("M3.14 unit (a)")
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "M3.14 unit (a)"]
    fn the_frame_count_rule_holds_over_rates_and_lengths() {
        todo!()
    }

    #[test]
    #[ignore = "M3.14 unit (a)"]
    fn the_frame_map_floors_by_r_and_round_trips() {
        todo!()
    }

    #[test]
    #[ignore = "M3.14 unit (a)"]
    fn the_time_map_is_the_greatest_pts_at_or_before_t() {
        todo!()
    }

    #[test]
    #[ignore = "M3.14 unit (a)"]
    fn the_maps_planted_faults_fail_their_truths() {
        todo!()
    }

    #[test]
    #[ignore = "M3.14 unit (a)"]
    fn the_seven_sample_pairs_counts_hold() {
        todo!()
    }

    #[test]
    #[ignore = "M3.14 unit (a)"]
    fn columns_follow_the_x5_rows_half_order_in_both_source_orders() {
        todo!()
    }

    #[test]
    #[ignore = "M3.14 unit (a)"]
    fn columns_refuse_a_file_whose_halves_arent_the_sources() {
        todo!()
    }
}
