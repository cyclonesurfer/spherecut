# odin: M4.10, stabilisation on the hardware, at 2a6d476

No code changed. Every run was made at main `2a6d4766` ("playback tests: the pacing test says how starved the box was; its flake measured"). That is later than 7f3fab1, and it was accepted at launch: its diff from 7f3fab1 touches only tests, xtask and docs.

## Setup

- **Commit:** `2a6d4766`, a detached checkout of origin/main. Before the checkout no tracked file was modified. One folder was untracked: `hw-reports/m3stack-70bf6c3d/` (left alone, not in this PR).
- **Env:** `env | grep -E '^(SPHERECUT_|LIBVA_|RADV_|MESA_|AMD_|VK_)'` printed nothing. Each script also unset every `SPHERECUT_*` variable before it ran.
- **LockedHint:** `no` at setup, before each smoke run (01:33:05, 01:33:26, 01:33:48) and before each rerun. hw-test also recorded "Screen locked at the end: no".
- **Samples:** `samples/insta360-x5/` holds takes 004 to 010 (`VID_*.insv` with their `LRV_*.lrv`). There is no take 18, 19 or 20. `--samples samples` works because testkit looks in the camera folder. For runs 2 and 3 I used `S=samples/insta360-x5`.
- **Disk:** 2.2 TB free (3.7 TB, 41 % used).
- **CPU and memory:** 16 cores (Ryzen 7 3700X). 62 GiB of memory: 19 used, 43 available at the start.
- **Other apps:** Firefox was open (several content processes) and PipeWire / pipewire-pulse were running. From /proc alone I can't tell whether anything was playing audio. I closed nothing.
- **GPU:** AMD Radeon RX 7600 (RADV NAVI33), Mesa 26.2.7, Linux 7.3.4, Fedora 44, GNOME on Wayland at 60 Hz.

**About the run 1 start:** my first start of run 1 was attached to my tool's 2-hour background limit. I stopped it myself during the release build, before any test ran. Then I restarted it detached (`setsid`), so this was not a rerun of a failed run. No run was repeated after a failure.

## Run 1: every Tier 2 test

`cargo xtask hw-test --samples samples --no-tier1`: **exit 1**, 11 956 s wall time (3 h 19 m; the release build took 178 s of it).

**Tier 2: 84 passed, 5 failed, 12 skipped, 0 did not run (101 tests).** Of the 5 failures, 2 are unwritten bodies and 3 are real failures.

The last full run on odin on main was `hw-reports/m37-1a7a64e/odin-1a7a64e.md` (65 tests): 62 passed, 2 failed (`goldens_on_gpu_match_reference` and `rung2_on_radv`), 1 skipped. Both goldens pass now.

**Unwritten** (each panics "not yet implemented"):
- `analyze::telemetry_on_take_018` (needs take 18, not recorded)
- `spherecut-export/audio::ambix_axes_on_take_019` (needs take 19, not recorded)

**The two app routing stubs are not on this list.** At 2a6d476, `stabilize::a_seam_drag_under_lock_keeps_its_point` and `stabilize::a_proxy_frame_is_stabilised_at_its_masters_time` are plain `#[test]`, with no `#[ignore]`. That makes them Tier 1, which `--no-tier1` leaves out, so this run did not run them.

**Newly failing:**
- `spherecut-app/stabilize::gui_smoke_stitched_lock_8k30` (a new row): "gui_smoke stitched clip 9 at lock: 98.66 % of the UI frames expected were presented after the first second, under 99 % (1125 passes, 1125 with the UI)". Its Off reference in the same test also came in under 99 %: 98.91 %, interval p99 32.5 ms. Details are under M4's GPU rows below.
- `tier2_gui::gui_smoke` (it passed at m37):
  ```
  1 of 7 runs failed:
  X5 stitched insta360-x5/VID_20261022_165829_00_008.insv: UI p99 33.1 ms, over 1.5 × the 60 Hz period (25.0 ms)
  X5 stitched insta360-x5/VID_20261022_165829_00_008.insv: 98.5% of the UI frames expected were presented, under 99%
  ```
- `tier2_motion::samples_every_take_is_on_the_imu_clock` (a new row):
  ```
  take 1 (8K30): first_shown 0; master_rate 29.97003 and 117 frames on record 4 (master), 29.97003 and 117 (LRV)
    its LRV's own-rate clock: S 0.000° off at worst
  take 2 (8K25): first_shown 0; master_rate 25.00000 and 118 frames on record 4 (master), 25.00000 and 118 (LRV)
    its LRV's own-rate clock: S 0.000° off at worst
  take 3 (5.7K60): first_shown 0; master_rate 59.94006 and 194 frames on record 4 (master), 59.94006 and 194 (LRV)
    its LRV's own-rate clock: S 73.554° off at worst
  take 4 (4K120): first_shown 0; master_rate 119.88012 and 592 frames on record 4 (master), 119.88012 and 592 (LRV)
  thread 'samples_every_take_is_on_the_imu_clock' panicked at crates/media/tests/tier2_motion.rs:179:9:
  assertion `left == right` failed: take 4
    left: 1
   right: 0
  ```
  It fails on take 4 (4K120): a value the test expects to be 0 is 1. The line printed for take 4 shows first_shown 0, so the failing value is not that one. Separately, take 3's LRV prints "S 73.554° off at worst" on its own-rate clock, where takes 1 and 2 print 0.000°.

**Skipped (12):**
- `fit_matrix::fit_matrix`: it runs only under `cargo xtask fit-matrix`.
- 7 export / MCP rows skip because VA-API encoding is off on AMD (D81): `bench_export_4k30_from_insv`, `bench_export_4k30_from_insv_locked`, `bench_export_4k30_vaapi`, `export_360_8k_vaapi`, `export_vaapi_matches_software`, `stabilized_export_matches_preview`, `stitched_export_matches_preview`, plus `tier2_mcp::mcp_render_vaapi`. Each says: "VA-API encoding is off on AMD GPUs, where it has hung the video engine (VCN 4 on Mesa 26.2.7 and Linux 7.3.4: av1_vaapi and hevc_vaapi on their own, h264_vaapi beside hardware decoding; D81), so exports encode in software; SPHERECUT_VAAPI_ENCODE=1 turns it on".
- `bench_playback_stitched_samples`: clip 12 isn't there, as at m37.
- `tier2_visual::sync_on_takes_009_and_010` and `tier2_visual::visual_turns_match_sift`: "SPHERECUT_M4_PAIRS unset: it names the directory of frame pairs".

Against m37, the newly skipped rows are the new VA-API export rows, `fit_matrix` and the two `tier2_visual` rows.

No goldens test failed, so there is no `diffs/` folder. `gui/` holds `target/hw-gui/*.{json,png}` (4.5 MB, nothing left out).

## M4's GPU rows

hw-test prints no lines for a test that passes. To quote each passing M4 row's lines and wall time, I ran it once more on its own after runs 1 to 3, the same way hw-test does: `cargo test --release -p … -- --ignored --exact … --nocapture` with `SPHERECUT_TIER2=1` and `SPHERECUT_SAMPLES`. The log is `logs/rerun-m4-rows-nocapture.log`. The verdicts below are run 1's; the reruns agreed with every one.

### render `stabilize::stabilized_lock_holds_frame_0_on_radv`: **pass**

0.57 s in the test (0.87 s with cargo).

```
AMD Radeon RX 7600 (RADV NAVI33): front flip, equirect: floor 54.7 dB, Lock 54.8 dB; controls S⁻¹ 19.9 dB, Off 14.7 dB
AMD Radeon RX 7600 (RADV NAVI33): front flip, equirect at O = 90° yaw: Lock 54.8 dB; control q · S⁻¹ 18.7 dB
AMD Radeon RX 7600 (RADV NAVI33): walk, equirect: floor 56.0 dB, Lock 54.9 dB; controls S⁻¹ 15.9 dB, Off 18.0 dB
AMD Radeon RX 7600 (RADV NAVI33): walk, equirect at O = 90° yaw: Lock 54.9 dB; control q · S⁻¹ 17.9 dB
AMD Radeon RX 7600 (RADV NAVI33): front flip, fs_rig: floor 52.3 dB, Lock 52.3 dB; controls S⁻¹ 19.9 dB, Off 14.8 dB
AMD Radeon RX 7600 (RADV NAVI33): walk, fs_rig: floor 52.3 dB, Lock 52.3 dB; controls S⁻¹ 16.0 dB, Off 18.0 dB
stabilized_lock_holds_frame_0_on_radv on AMD Radeon RX 7600 (RADV NAVI33) (Vulkan, radv Mesa 26.2.7): 13 frames a case, worst floor 52.3 dB, worst Lock 52.3 dB against the bound 40 dB; analyse and the pair's rays 0.02 s, sources 0.21 s, draws 0.26 s; 0.57 s in all
```

- **Lavapipe for comparison:** equirect 53.8 / 53.1 dB against floors of 53.8 / 54.4, and fs_rig 47.8 (floor 47.8).
- **On RADV:** equirect Lock 54.8 / 54.9 dB against floors of 54.7 / 56.0, and fs_rig 52.3 / 52.3 (floor 52.3).
- **Controls:** all well below the 40 dB bound, so they fail as they must. `S⁻¹` gives 15.9 to 19.9 dB, Off 14.7 to 18.0 dB, and `q · S⁻¹` at O = 90° gives 18.7 / 17.9 dB.
- **Below its floor:** the walk's equirect Lock (54.9) is 1.1 dB under its own floor (56.0). The test gates on the 40 dB bound, so it passes. The same gap was there on lavapipe (53.1 against 54.4).

### export `tier2_export::stabilized_export_matches_preview`: **skipped**

It is gated on VA-API encoding, which is off on AMD (D81), so there are no PSNR figures for either the test or its control.

### export `tier2_export::bench_export_4k30_from_insv_locked`: **skipped**

Same reason (D81), so there is no Lock rate, no Off rate and no ratio.

### app `stabilize::gui_smoke_stitched_lock_8k30`: **FAIL**

`stabilize::gui_smoke_stitched_follow_8k30`: **pass**. Each run inside these two tests took about 21.3 s.

The table below covers these two tests and run 2's three standalone smoke runs (take 009, 20 s, view turned 90°). In every one of these runs:
- `mode` matched the run; `applied` was true and `why_not` null.
- `frames_checked` was 595 for Lock and Follow, 0 for Off.
- `stitched` was true and `lock.status` was "locked".
- The display's refresh rate (`refresh_hz`) was 60.0 (16.67 ms a period).
- `unpaired`, `pair_resyncs`, `dropped` and `blocked_on_ui_thread` were all 0, and `warnings` was `[]`.

| Run | frames_off | presented / expected | interval p99 | work p99 | shown | gates |
|---|---:|---:|---:|---:|---:|---|
| test lock: Off ref (`gui-stab-009-lock-off`) | 0 | 1127 / 1139.45 = **98.91 %** | 32.49 ms | 11.31 ms | 1138 | reference |
| test lock: Lock (`gui-stab-009-lock`) | 0 | 1125 / 1140.26 = **98.66 %** | 33.00 ms | 10.86 ms | 1138 | **fails "≥ 99 % presented"**, passes the rest |
| test follow: Off ref (`gui-stab-009-follow-off`) | 0 | 1138 / 1140.34 = 99.80 % | 17.51 ms | 2.05 ms | 1140 | reference |
| test follow: Follow (`gui-stab-009-follow`) | 0 | 1139 / 1139.47 = 99.96 % | 17.20 ms | 1.84 ms | 1140 | passes every gate |
| run 2 Off (`smoke-009-off`) | 0 | 1138 / 1140.51 = 99.78 % | 17.45 ms | 8.70 ms | 1140 | reference |
| run 2 Lock (`smoke-009-lock`) | 0 | 1134 / 1139.53 = 99.51 % | 18.64 ms | 10.57 ms | 1138 | passes every gate |
| run 2 Follow (`smoke-009-follow`) | 0 | 1132 / 1140.35 = 99.27 % | 20.87 ms | 10.85 ms | 1140 | passes every gate |

The lock test's failure, quoted: "gui_smoke stitched clip 9 at lock: 98.66 % of the UI frames expected were presented after the first second, under 99 % (1125 passes, 1125 with the UI)".

In the same test, the Off reference ran just before Lock and was also slow: 98.91 %, interval p99 32.5 ms. gui_smoke's X5 stitched run of take 008 fails the same way (98.5 %, p99 33.1 ms). Both test controls of each row fail as they must.

Run 2, an hour later on the same build, met every Lock and Follow gate, with Lock's UI work p99 at 10.6 ms against a 16.67 ms period.

**PNGs:**
- In `gui/`: `gui-stab-009-lock-off.png`, `gui-stab-009-lock.png`, `gui-stab-009-follow-off.png`, `gui-stab-009-follow.png`.
- At the top level: `smoke-009-off.png`, `smoke-009-lock.png`, `smoke-009-follow.png`.

Run 2's exit statuses: 0, 0, 0. Wall times: 21.16 s, 21.32 s, 21.35 s.

## M4's Tier 2c rows on the samples

### cli `tier2_sync::samples_sync_finds_delta_and_mount_on_009_and_measures_010`: **pass**

222 s with cargo.

```
take 009 (VID_20261022_170245_00_009.insv, X5): δ_cam -1.600 ms; 6 s from 9.5 s, 178 frames turning 1° to 15° by the gyro
take 009: 180 visual pairs in 117.8 s
take 009, D107's mount: δ -2.162 ms (coarse -1.6 ms, r 0.988), median residual 0.179°, 179 pairs, mount 0.000° from D107's
take 009, the mount fitted: δ -1.913 ms (coarse -1.6 ms, r 0.988), median residual 0.160°, 179 pairs, mount 0.951° from D107's (fitted)
take 009, the frames shuffled: refused: the median residual is 2.169° at -137.0 ms; at most 0.3° is accepted
take 009, φ_vis negated: refused: the median residual is 10.792° at 50.4 ms; at most 0.3° is accepted
take 009: 119.8 s
take 010 (VID_20261022_170412_00_010.insv, X5): δ_cam -1.600 ms; 6 s from 19.5 s, 126 frames turning 1° to 15° by the gyro
take 010: 180 visual pairs in 97.5 s
take 010, D107's mount: δ -3.884 ms (coarse -3.6 ms, r 0.553), median residual 0.260°, 109 pairs, mount 0.000° from D107's
take 010, the mount fitted: δ -6.412 ms (coarse -3.6 ms, r 0.553), median residual 0.250°, 109 pairs, mount 1.494° from D107's (fitted)
take 010, D107's mount: outside the gates, δ -3.88 ms against δ_cam -1.60 ms (not asserted)
take 010, the mount fitted: outside the gates, δ -6.41 ms against δ_cam -1.60 ms (not asserted)
take 010, the frames shuffled: refused: the picture's rotation speed doesn't follow the gyro's within ±1 s (best correlation 0.29, at least 0.5 is needed)
take 010, φ_vis negated: refused: the median residual is 4.135° at 58.2 ms; at most 0.3° is accepted
take 010: 99.2 s
```

### Every other row named `motion`, `imu`, `stabil`, `sync`, `visual` or `level`

| Row | Result | Wall time |
|---|---|---:|
| `spherecut-motion/tier2_samples::bias_on_the_tripod` | pass | 9.7 s with cargo |
| `spherecut-motion/tier2_samples::free_turns_slower_than_the_camera_through_flips` | pass | 0.3 s |
| `spherecut-motion/tier2_samples::heading_meets_the_facing_after_flips` | pass | 0.2 s |
| `spherecut-motion/tier2_samples::horizon_against_the_accelerometer` | pass | 0.3 s |
| `tier2_motion::samples_clip_motion_cost` | pass | 0.7 s |
| `tier2_motion::samples_media_motion_levels_take_008` | pass | 0.2 s |
| `motion::clip_motion_cost_on_ten_synthetic_minutes` | pass | 1.9 s |
| `tier2_imu::samples_imu_parses` | pass | 0.6 s |
| `spherecut_motion::stabilize::tests::free_continuity_margins` | pass | 43 s with build |
| `tier2_motion::samples_every_take_is_on_the_imu_clock` | **FAIL** | quoted under run 1 |
| `tier2_visual::sync_on_takes_009_and_010` | skipped | `SPHERECUT_M4_PAIRS` unset |
| `tier2_visual::visual_turns_match_sift` | skipped | `SPHERECUT_M4_PAIRS` unset |

The lines they print:

```
take 008's bias [-0.1335, 0.0239, 0.0569] °/s, 0.0005 °/s from the plan's

take 009, 1907 frames: the camera turns at most 9.38° a frame, changing by 4.45°
  Free at 1 s: 5.05°, changing by 0.31°, in 0.032 s
  Free at 3 s: 5.27°, changing by 0.45°, in 0.041 s
  Free at 10 s: 4.64°, changing by 0.69°, in 0.056 s

take 009's heading gap at full weight: p95 13.27°
  control, the linear pull: p95 40.26°

tripod_seam Lock: 967 of 969 frames quiet, horizon p50 0.02°, p95 0.04°
tripod_seam Follow: 967 of 969 frames quiet, horizon p50 0.02°, p95 0.04°
  control, the gyro alone: 2.69°
slow_turns Lock: 402 of 971 frames quiet, horizon p50 0.65°, p95 4.41°
slow_turns Follow: 402 of 971 frames quiet, horizon p50 0.65°, p95 4.41°
handheld_flips Lock: 29 of 1907 frames quiet, horizon p50 5.88°, p95 11.96°
handheld_flips Follow: 29 of 1907 frames quiet, horizon p50 5.88°, p95 11.96°

ClipMotion::analyse on take 009: 0.10 s for 1.06 min of IMU (64080 samples), 0.09 s a minute (release build)

take 008 under Lock: gravity 0.0511° from display up at p95 over 968 quiet frames of 969
take 009 with δ_cam 20 ms off: 23.057° at p95

ClipMotion::analyse: 0.33 s for 10 min (591726 samples, 591726 kept), 0.03 s a minute (release build)

  take 004: 4064 samples, 32596984 to 36639392 µs, i0 5; the LRV's the master's
  take 005: 4944 samples, 55233386 to 60151403 µs, i0 5; the LRV's the master's
  take 006: 3360 samples, 87166841 to 90508926 µs, i0 6; the LRV's the master's
  take 007: 5040 samples, 114770669 to 119784344 µs, i0 10; the LRV's the master's
  take 008: 32624 samples, 251296226 to 283756970 µs, i0 5; the LRV's the master's
  take 008: 31870 of 32624 samples at rest, median |a| 1.0019 g
  take 008's rest gravity in the rig: (-0.1096, 0.9697, 0.2182), 0.03° from the table's, 2.67° from m4-plan 3.4's; 14.1° off vertical
  take 008's sixteenths: at most 0.042° from the table's
  take 009: 64080 samples, 506596994 to 570362780 µs, i0 5; the LRV's the master's
  take 009's world gravity spread: median 8.29°, 95th percentile 22.34°
  control Negated: median 47.94°, 95th percentile 140.90°
  control Left: median 53.63°, 95th percentile 109.73°
  take 010: 32688 samples, 593641862 to 626170552 µs, i0 5; the LRV's the master's
samples_imu_parses: 14 files in 0.045 s

wobble 0.3: step at most 1.0000000000000004 of the camera's, kink at most 0.2974579750999026 of the bound, Off passes 3 of 8994
wobble 0: step at most 1.00071490272337 of the camera's, kink at most 0.46271896397319495 of the bound, Off passes 8999 of 8999
```

## Run 3: IMU analysis and probe

`spherecut call analyze {"kind":"telemetry"}` exited 0 for each take.

**Take 008** (tripod):
- **Timing:** 0.11 s elapsed; user 0.06 s, sys 0.03 s; max RSS 70 476 kB.
- **`imu`:** `{"bias_dps":[-0.1335,0.0239,0.0569],"bias_from":"still","clock":"exposure","gaps":0,"lead_in_assumed":false,"long_gaps":0,"model":"X5","ranges_assumed":false,"rate_hz":1005.0,"samples":32624}`
- **`summary`:** `{"accel_g":{"max":1.12,"min":0.91},"event_count":0,"freefall_s":0.0,"high_g_s":0.0,"rate_dps":{"max":10.8,"mean":0.2},"trusted":0.99}`
- **Events:** none.

**Take 009** (flips and walk):
- **Timing:** 0.19 s elapsed; user 0.14 s, sys 0.04 s; max RSS 90 356 kB.
- **`imu`:** `{"bias_dps":[0.0323,0.0278,0.0818],"bias_from":"refit","clock":"exposure","gaps":0,"lead_in_assumed":false,"long_gaps":0,"model":"X5","ranges_assumed":false,"rate_hz":1004.9,"samples":64080}`
- **`summary`:** `{"accel_g":{"max":4.4,"min":0.25},"event_count":12,"freefall_s":0.047,"high_g_s":0.462,"rate_dps":{"max":283.8,"mean":77.2},"trusted":0.23}`
- **Events:** 12 in all: 10 `high_g` and 2 `freefall`. The first five:
  - `high_g` at 11.532199 s, 1.59 g
  - `high_g` at 11.629715 s, 1.85 g
  - `high_g` at 12.219791 s, 2.48 g
  - `freefall` from 12.261628 s to 12.304386 s
  - `high_g` at 13.368062 s, 4.4 g

`probe --json` exited 0. Each master's `imu`:

| Master | samples | rate_hz | form | model_measured |
|---|---:|---:|---|---|
| 004 | 4064 | 1005.094 | raw | true |
| 005 | 4944 | 1005.080 | raw | true |
| 006 | 3360 | 1005.061 | raw | true |
| 007 | 5040 | 1005.051 | raw | true |
| 008 | 32624 | 1004.999 | raw | true |
| 009 | 64080 | 1004.912 | raw | true |
| 010 | 32688 | 1004.867 | raw | true |

## Other lines naming stabilisation, the IMU, S, Sync or ambiX

- Apart from the rows above, the report's only mentions are `ambix_axes_on_take_019` (unwritten) and the GUI smoke's "sync flash and beep" clip (pass, PulseAudio latency 182 ms).
- The take 3 LRV "S 73.554° off at worst" line in `samples_every_take_is_on_the_imu_clock` is the one other figure about `S`. It is quoted under run 1.

## Files

- `odin-2a6d4766.md`: hw-test's report, with its PNGs beside it.
- `gui/`: the GUI runs' JSON and PNGs.
- `smoke-009-{off,lock,follow}.{json,png}`: run 2.
- `telemetry-00{8,9}.{json,time}` and `probe-masters.json`: run 3.
- `logs/`:
  - the console logs of runs 1 to 3
  - the scripts I ran
  - the `--nocapture` reruns
  - the GUI stabilise lines from `target/hw-bench.tsv`
