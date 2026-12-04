# The LRV against its master: SSIM on Pat's seven X5 pairs, and whether each LRV began with its master

M3.14, 2026-12-04, in the cloud (Tier 2c): Ubuntu 24.04, 4 cores, 15.7 GiB, no GPU (Mesa's
lavapipe, a Vulkan device on the CPU), system FFmpeg 6.1.1, the dev profile, every decode in
software. The box was free: the run was the only test or build on it, and `ps` when it began
showed only the session's own processes (the agent, its process API and environment manager,
rclone's file store and kernel workers). One run, at commit `cda25c1` (branch `m3/lrv`, the
merge of M3.14's three units), with `tests/tier2_lrv.rs` as that commit has it and `GATE` at
`None`:

```
cargo test -p spherecut-render --test tier2_lrv --no-run
time ( SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5 \
  cargo test -p spherecut-render --test tier2_lrv -- --ignored --exact lrv_matches_master \
  --nocapture )
```

under `CARGO_TARGET_DIR=/home/user/spherecut/target-m3-lrv CARGO_INCREMENTAL=0
CARGO_PROFILE_DEV_DEBUG=line-tables-only`. The test passed in 740.62 s: real 12m20.922s, user
20m51.657s, sys 0m11.418s, and a peak resident set (`VmHWM`, testkit's `memory::peak_rss_kib`)
of 1,705,604 KiB (1.63 GiB), above the design's projection of 1.0 to 1.6 GiB and inside its 10
to 45 minutes.

`lrv_matches_master` (`crates/render/tests/tier2_lrv.rs`, M3 plan 15, 19.4's row, VERIFY-13)
opens each of Pat's seven pairs, `VID_20261022_*_00_004.insv` to `_010.insv` with the
`LRV_20261022_*_01_*.lrv` the camera wrote beside each, read in place through testkit's
`samples::master_in` and `samples::lrv_in`, as the window's proxy opens them: the master's source
by `camera_source`, its rig at the master's sides and the LRV's at [832, 832], and each half of
the packed LRV by `media::lrv::columns_for`, which gave `[(832, 832), (0, 832)]` on every pair
(the X5 row's `lrv_half_track` `[1, 0]`: track 1 on the left; the window takes its columns from
the same row of camera's table through `media::lrv`'s half rule, `media::lrv::columns`). At 20
instants a pair (`twenty_instants`: on 004 to 007 each group of pictures its share of the twenty
by its length, its keyframe first and the rest spread over it; on 008 to 010 ten whole groups of
pictures spread from the first to the last, each its keyframe and frame 15), each LRV frame is
matched to its master frame through `lrv::master_frame_of` and held to `lrv::lrv_frame_at` at the
master frame's time, the time map on the LRV's nominal grid (its frames taken to sit at j / rate
from 0; all seven LRVs do, their first pts 0 and every step one frame, 1001 at 1/30000 and 005's
1000 at 1/25000), never by index. Both are decoded in software, each frame by an exact seek: the
master's to the middle of its frame, the LRV's to the master frame's pts, which shows the LRV
frame with the greatest pts at or before it, as the window's player shows it, and must be the
matched one. The LRV is cut into its halves by render's `Columns`; each is stitched on lavapipe
at unit gains to an equirect of 1664 × 832, the LRV's own size, so that the master's mips do the
downscale; and the two are compared by `compare::ssim_weighted` under `equirect_coslat`. The
test reads the seven roles of `LRV_ROLES`, these takes; the roles with no file yet
(`open_field`, `lens_cover`, `mode_5k7_30` and `shade_to_sun`) aren't among them.

## The record

Each pair's median SSIM over its 20 instants and σ (their standard deviation); the medians at
the master frame one before (−1) and one after (+1) the matched one; the best of the three and
its margin over the next; the instants skipped at −1, 0 and +1 for want of a neighbour; the
frames the seeks decoded; and the pair's seconds. Frame counts are each file's own (an LRV holds
the master's count at 25 and 29.97 fps, half at 59.94 and a quarter rounded up at 119.88).

| Take | Master | LRV | median SSIM | σ | at −1 | at 0 | at +1 | best | margin | skipped (−1, 0, +1) | frames decoded | s |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 009 (`handheld_flips`) | 1904 at 29.970 | 1904 at 29.970 | 0.8703 | 0.0155 | 0.5450 | 0.8703 | 0.5393 | +0 | 0.325292 | [1, 0, 0] | 1367 | 206.1 |
| 004 (`clip1_8k30`) | 114 at 29.970 | 114 at 29.970 | 0.8818 | 0.0085 | 0.7093 | 0.8818 | 0.7025 | +0 | 0.172423 | [1, 0, 0] | 329 | 51.8 |
| 005 (`clip2_8k25`) | 116 at 25.000 | 116 at 25.000 | 0.8795 | 0.0082 | 0.6783 | 0.8795 | 0.6990 | +0 | 0.180525 | [1, 0, 0] | 335 | 55.2 |
| 006 (`clip3_5k7_60`) | 190 at 59.940 | 95 at 29.970 | 0.9102 | 0.0054 | 0.7458 | 0.9102 | 0.7359 | +0 | 0.164410 | [1, 0, 0] | 455 | 45.8 |
| 007 (`clip4_4k120`) | 586 at 119.880 | 147 at 29.970 | 0.9110 | 0.0054 | 0.8974 | 0.9110 | 0.8745 | +0 | 0.013591 | [1, 0, 0] | 1241 | 45.8 |
| 008 (`tripod_seam`) | 966 at 29.970 | 966 at 29.970 | 0.8568 | 0.0030 | 0.8518 | 0.8568 | 0.8538 | +0 | 0.002929 | [1, 0, 0] | 1307 | 163.9 |
| 010 (`slow_turns`) | 968 at 29.970 | 968 at 29.970 | 0.8857 | 0.0244 | 0.7015 | 0.8857 | 0.7131 | +0 | 0.172663 | [1, 0, 0] | 1307 | 171.7 |

The would-be gate, the lowest median less 3 times the largest σ, is 0.856764 (008) − 3 ×
0.024405 (010) = **0.783550** (0.7835504029496967 unrounded). In this record's run it was printed
and never asserted, with `GATE` at `None`. M3.14's review-fix round (open question 15) then set
`GATE` to **0.7836**, the rule rounded up to four places so that it is never looser than the
rule, and the row is gated: each pair's median must be at least 0.7836 and each control below
it, and a gated run with no take measured fails. Every median above is at least it, by 0.073164
(008) to 0.127379 (007).

The gate catches no one-frame slip on 007 or 008: their medians one master frame off (007's
0.8974 and 0.8745, 008's 0.8518 and 0.8538; 0.8518 to 0.8974) sit above 0.7836, so a picker one
master frame out on either would pass it. On the other five pairs it would catch one: their
medians one master frame off (004's 0.7093 and 0.7025, 005's 0.6783 and 0.6990, 006's 0.7458 and
0.7359, 009's 0.5450 and 0.5393, 010's 0.7015 and 0.7131; 0.5393 to 0.7458) sit under it. 009's
one-frame-late control, below, is the slip made on purpose, and a gated run must measure it; on
007 and 008 no pixel check would fail a slip (the sweep's margins there, 0.013591 and 0.002929,
are printed and never asserted).

## The controls, on 009 (`handheld_flips`)

Each control must fall below the gate in force, `GATE` when it is set, else the run's would-be
gate, or the test fails. This record judged them at its would-be gate, 0.783550; the row now
judges them at `GATE`, 0.7836:

| Control | Median SSIM | Below the would-be gate (0.783550) by | Below `GATE` (0.7836) by |
|---|---|---|---|
| The halves swapped (each member given the other's columns) | 0.336481 | 0.447070 | 0.447119 |
| One frame late (each LRV frame against the master frame of the next LRV frame) | 0.539269 | 0.244281 | 0.244331 |

At 29.97 one LRV frame is one master frame, so the one-frame-late control is the sweep's +1 on
009, and gives the same median.

## Whether each LRV began with its master (P-TRK's LRV clause)

Offset 0 is best on every pair, by pixels: the medians at −1 and +1 are below offset 0's on all
seven, by margins of 0.325292 (009), 0.172423 (004), 0.180525 (005), 0.164410 (006), 0.013591
(007), 0.002929 (008) and 0.172663 (010). The two small margins have their reasons in the takes:
at 119.88 (007) a master frame is a quarter of an LRV frame, so its neighbours differ little from
it; and 008 is on a tripod, where neighbouring frames are nearly the same picture. Each pair
skipped one instant at −1 (frame 0, which has no master frame before it) and none at 0 or +1. So
the container's answer (`samples_x5_tracks_equal`, M3.0: each LRV's first frame at its own
movie's start, as its master's is) holds in the pixels too, and `proxy::Lrv.offset` stays
`Time::ZERO`.

## Each pair's instants

The LRV frame and its pts, the master frame it was matched to and its pts, and the SSIM of the
two stitched, at offset 0.

### 009 (`handheld_flips`)

| # | LRV frame | LRV pts (s) | master frame | master pts (s) | SSIM |
|---|---|---|---|---|---|
| 1 | 0 | 0.000000 | 0 | 0.000000 | 0.890668 |
| 2 | 15 | 0.500500 | 15 | 0.500500 | 0.882306 |
| 3 | 180 | 6.006000 | 180 | 6.006000 | 0.861323 |
| 4 | 195 | 6.506500 | 195 | 6.506500 | 0.865976 |
| 5 | 390 | 13.013000 | 390 | 13.013000 | 0.893929 |
| 6 | 405 | 13.513500 | 405 | 13.513500 | 0.905782 |
| 7 | 600 | 20.020000 | 600 | 20.020000 | 0.871271 |
| 8 | 615 | 20.520500 | 615 | 20.520500 | 0.871276 |
| 9 | 810 | 27.027000 | 810 | 27.027000 | 0.853449 |
| 10 | 825 | 27.527500 | 825 | 27.527500 | 0.853030 |
| 11 | 1020 | 34.034000 | 1020 | 34.034000 | 0.878196 |
| 12 | 1035 | 34.534500 | 1035 | 34.534500 | 0.874327 |
| 13 | 1230 | 41.041000 | 1230 | 41.041000 | 0.863976 |
| 14 | 1245 | 41.541500 | 1245 | 41.541500 | 0.869396 |
| 15 | 1440 | 48.048000 | 1440 | 48.048000 | 0.880112 |
| 16 | 1455 | 48.548500 | 1455 | 48.548500 | 0.871466 |
| 17 | 1650 | 55.055000 | 1650 | 55.055000 | 0.853823 |
| 18 | 1665 | 55.555500 | 1665 | 55.555500 | 0.846088 |
| 19 | 1860 | 62.062000 | 1860 | 62.062000 | 0.852172 |
| 20 | 1875 | 62.562500 | 1875 | 62.562500 | 0.859396 |


### 004 (`clip1_8k30`)

| # | LRV frame | LRV pts (s) | master frame | master pts (s) | SSIM |
|---|---|---|---|---|---|
| 1 | 0 | 0.000000 | 0 | 0.000000 | 0.871109 |
| 2 | 5 | 0.166833 | 5 | 0.166833 | 0.881403 |
| 3 | 10 | 0.333667 | 10 | 0.333667 | 0.886097 |
| 4 | 15 | 0.500500 | 15 | 0.500500 | 0.882100 |
| 5 | 20 | 0.667333 | 20 | 0.667333 | 0.879148 |
| 6 | 25 | 0.834167 | 25 | 0.834167 | 0.878958 |
| 7 | 30 | 1.001000 | 30 | 1.001000 | 0.867103 |
| 8 | 36 | 1.201200 | 36 | 1.201200 | 0.888334 |
| 9 | 42 | 1.401400 | 42 | 1.401400 | 0.894327 |
| 10 | 48 | 1.601600 | 48 | 1.601600 | 0.894381 |
| 11 | 54 | 1.801800 | 54 | 1.801800 | 0.889790 |
| 12 | 60 | 2.002000 | 60 | 2.002000 | 0.873589 |
| 13 | 66 | 2.202200 | 66 | 2.202200 | 0.889845 |
| 14 | 72 | 2.402400 | 72 | 2.402400 | 0.893118 |
| 15 | 78 | 2.602600 | 78 | 2.602600 | 0.888502 |
| 16 | 84 | 2.802800 | 84 | 2.802800 | 0.883824 |
| 17 | 90 | 3.003000 | 90 | 3.003000 | 0.866940 |
| 18 | 96 | 3.203200 | 96 | 3.203200 | 0.878044 |
| 19 | 102 | 3.403400 | 102 | 3.403400 | 0.876729 |
| 20 | 108 | 3.603600 | 108 | 3.603600 | 0.879753 |


### 005 (`clip2_8k25`)

| # | LRV frame | LRV pts (s) | master frame | master pts (s) | SSIM |
|---|---|---|---|---|---|
| 1 | 0 | 0.000000 | 0 | 0.000000 | 0.870476 |
| 2 | 5 | 0.200000 | 5 | 0.200000 | 0.876318 |
| 3 | 10 | 0.400000 | 10 | 0.400000 | 0.881442 |
| 4 | 15 | 0.600000 | 15 | 0.600000 | 0.878333 |
| 5 | 20 | 0.800000 | 20 | 0.800000 | 0.879628 |
| 6 | 25 | 1.000000 | 25 | 1.000000 | 0.879699 |
| 7 | 31 | 1.240000 | 31 | 1.240000 | 0.892753 |
| 8 | 37 | 1.480000 | 37 | 1.480000 | 0.888719 |
| 9 | 43 | 1.720000 | 43 | 1.720000 | 0.891318 |
| 10 | 50 | 2.000000 | 50 | 2.000000 | 0.894973 |
| 11 | 56 | 2.240000 | 56 | 2.240000 | 0.888802 |
| 12 | 62 | 2.480000 | 62 | 2.480000 | 0.889209 |
| 13 | 68 | 2.720000 | 68 | 2.720000 | 0.883740 |
| 14 | 75 | 3.000000 | 75 | 3.000000 | 0.865277 |
| 15 | 81 | 3.240000 | 81 | 3.240000 | 0.879437 |
| 16 | 87 | 3.480000 | 87 | 3.480000 | 0.879413 |
| 17 | 93 | 3.720000 | 93 | 3.720000 | 0.877753 |
| 18 | 100 | 4.000000 | 100 | 4.000000 | 0.866672 |
| 19 | 105 | 4.200000 | 105 | 4.200000 | 0.878093 |
| 20 | 110 | 4.400000 | 110 | 4.400000 | 0.878284 |


### 006 (`clip3_5k7_60`)

| # | LRV frame | LRV pts (s) | master frame | master pts (s) | SSIM |
|---|---|---|---|---|---|
| 1 | 0 | 0.000000 | 0 | 0.000000 | 0.922188 |
| 2 | 4 | 0.133467 | 8 | 0.133467 | 0.915257 |
| 3 | 8 | 0.266933 | 16 | 0.266933 | 0.920463 |
| 4 | 12 | 0.400400 | 24 | 0.400400 | 0.915659 |
| 5 | 17 | 0.567233 | 34 | 0.567233 | 0.912821 |
| 6 | 21 | 0.700700 | 42 | 0.700700 | 0.906653 |
| 7 | 25 | 0.834167 | 50 | 0.834167 | 0.899318 |
| 8 | 30 | 1.001000 | 60 | 1.001000 | 0.911786 |
| 9 | 35 | 1.167833 | 70 | 1.167833 | 0.904274 |
| 10 | 40 | 1.334667 | 80 | 1.334667 | 0.904590 |
| 11 | 45 | 1.501500 | 90 | 1.501500 | 0.909160 |
| 12 | 50 | 1.668333 | 100 | 1.668333 | 0.908431 |
| 13 | 55 | 1.835167 | 110 | 1.835167 | 0.905833 |
| 14 | 60 | 2.002000 | 120 | 2.002000 | 0.909232 |
| 15 | 65 | 2.168833 | 130 | 2.168833 | 0.909099 |
| 16 | 70 | 2.335667 | 140 | 2.335667 | 0.910419 |
| 17 | 75 | 2.502500 | 150 | 2.502500 | 0.912055 |
| 18 | 80 | 2.669333 | 160 | 2.669333 | 0.912529 |
| 19 | 85 | 2.836167 | 170 | 2.836167 | 0.913328 |
| 20 | 90 | 3.003000 | 180 | 3.003000 | 0.910075 |


### 007 (`clip4_4k120`)

| # | LRV frame | LRV pts (s) | master frame | master pts (s) | SSIM |
|---|---|---|---|---|---|
| 1 | 0 | 0.000000 | 0 | 0.000000 | 0.924760 |
| 2 | 7 | 0.233567 | 28 | 0.233567 | 0.909493 |
| 3 | 15 | 0.500500 | 60 | 0.500500 | 0.907112 |
| 4 | 22 | 0.734067 | 88 | 0.734067 | 0.916323 |
| 5 | 30 | 1.001000 | 120 | 1.001000 | 0.928084 |
| 6 | 37 | 1.234567 | 148 | 1.234567 | 0.915905 |
| 7 | 45 | 1.501500 | 180 | 1.501500 | 0.909885 |
| 8 | 52 | 1.735067 | 208 | 1.735067 | 0.911538 |
| 9 | 60 | 2.002000 | 240 | 2.002000 | 0.914422 |
| 10 | 67 | 2.235567 | 268 | 2.235567 | 0.911374 |
| 11 | 75 | 2.502500 | 300 | 2.502500 | 0.909727 |
| 12 | 82 | 2.736067 | 328 | 2.736067 | 0.908343 |
| 13 | 90 | 3.003000 | 360 | 3.003000 | 0.908427 |
| 14 | 97 | 3.236567 | 388 | 3.236567 | 0.912587 |
| 15 | 105 | 3.503500 | 420 | 3.503500 | 0.908444 |
| 16 | 112 | 3.737067 | 448 | 3.737067 | 0.910690 |
| 17 | 120 | 4.004000 | 480 | 4.004000 | 0.911776 |
| 18 | 126 | 4.204200 | 504 | 4.204200 | 0.910906 |
| 19 | 133 | 4.437767 | 532 | 4.437767 | 0.911053 |
| 20 | 140 | 4.671333 | 560 | 4.671333 | 0.908499 |


### 008 (`tripod_seam`)

| # | LRV frame | LRV pts (s) | master frame | master pts (s) | SSIM |
|---|---|---|---|---|---|
| 1 | 0 | 0.000000 | 0 | 0.000000 | 0.856486 |
| 2 | 15 | 0.500500 | 15 | 0.500500 | 0.856832 |
| 3 | 90 | 3.003000 | 90 | 3.003000 | 0.854012 |
| 4 | 105 | 3.503500 | 105 | 3.503500 | 0.857110 |
| 5 | 180 | 6.006000 | 180 | 6.006000 | 0.855858 |
| 6 | 195 | 6.506500 | 195 | 6.506500 | 0.857621 |
| 7 | 300 | 10.010000 | 300 | 10.010000 | 0.855907 |
| 8 | 315 | 10.510500 | 315 | 10.510500 | 0.857416 |
| 9 | 390 | 13.013000 | 390 | 13.013000 | 0.853547 |
| 10 | 405 | 13.513500 | 405 | 13.513500 | 0.856726 |
| 11 | 510 | 17.017000 | 510 | 17.017000 | 0.853341 |
| 12 | 525 | 17.517500 | 525 | 17.517500 | 0.856803 |
| 13 | 600 | 20.020000 | 600 | 20.020000 | 0.855916 |
| 14 | 615 | 20.520500 | 615 | 20.520500 | 0.857654 |
| 15 | 720 | 24.024000 | 720 | 24.024000 | 0.855658 |
| 16 | 735 | 24.524500 | 735 | 24.524500 | 0.857432 |
| 17 | 810 | 27.027000 | 810 | 27.027000 | 0.854008 |
| 18 | 825 | 27.527500 | 825 | 27.527500 | 0.856815 |
| 19 | 930 | 31.031000 | 930 | 31.031000 | 0.864528 |
| 20 | 945 | 31.531500 | 945 | 31.531500 | 0.864922 |


### 010 (`slow_turns`)

| # | LRV frame | LRV pts (s) | master frame | master pts (s) | SSIM |
|---|---|---|---|---|---|
| 1 | 0 | 0.000000 | 0 | 0.000000 | 0.870749 |
| 2 | 15 | 0.500500 | 15 | 0.500500 | 0.877179 |
| 3 | 90 | 3.003000 | 90 | 3.003000 | 0.900508 |
| 4 | 105 | 3.503500 | 105 | 3.503500 | 0.882645 |
| 5 | 180 | 6.006000 | 180 | 6.006000 | 0.862970 |
| 6 | 195 | 6.506500 | 195 | 6.506500 | 0.888799 |
| 7 | 300 | 10.010000 | 300 | 10.010000 | 0.911901 |
| 8 | 315 | 10.510500 | 315 | 10.510500 | 0.863457 |
| 9 | 390 | 13.013000 | 390 | 13.013000 | 0.929316 |
| 10 | 405 | 13.513500 | 405 | 13.513500 | 0.929317 |
| 11 | 510 | 17.017000 | 510 | 17.017000 | 0.881562 |
| 12 | 525 | 17.517500 | 525 | 17.517500 | 0.895123 |
| 13 | 600 | 20.020000 | 600 | 20.020000 | 0.910862 |
| 14 | 615 | 20.520500 | 615 | 20.520500 | 0.895887 |
| 15 | 720 | 24.024000 | 720 | 24.024000 | 0.865554 |
| 16 | 735 | 24.524500 | 735 | 24.524500 | 0.911769 |
| 17 | 810 | 27.027000 | 810 | 27.027000 | 0.871006 |
| 18 | 825 | 27.527500 | 825 | 27.527500 | 0.889175 |
| 19 | 930 | 31.031000 | 930 | 31.031000 | 0.842209 |
| 20 | 945 | 31.531500 | 945 | 31.531500 | 0.850418 |
