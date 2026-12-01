# Spherecut M4 (Stabilization and horizon): the implementation plan

*Written 2026-12-01 in the thread "Build M4 motion stabilization", beside M3 (which
was then at M3.11's fix round, main b401edf). PLAN.md's M4 section and PROMPT.md's
Stabilization paragraph (PROMPT.md:81) are the brief; this file is how they get built.
Decisions take D100 upward (agreed with the M3 thread on 2026-12-01: M3 keeps D80 to
D99). Facts carry the tags of `docs/formats/insta360.md`: [bytes] read on Pat's files,
[measured] computed from Pat's files by the method named, [code] read in another
project's source, [design] chosen here.*

## 0. Amendments (read first)

None yet. Later changes to this plan are listed here, newest last, each with the date,
the slice and what it replaces, as m3-plan.md's section 0 does.

## 1. Summary

M4 makes a shaky or tumbling X5 clip play and export level and steady, from the camera's
own gyroscope and accelerometer, with no image analysis needed in the normal case.

What Pat gets:

1. Opens a `.insv`. Its IMU (about 1 kHz of gyro and accelerometer in record 3) is read
   with the file. The Stabilize pane offers three modes per clip: **Lock** (the world
   stays still: the view keeps its heading and the horizon stays level whatever the
   camera does), **Follow heading** (the horizon stays level, the heading follows the
   camera's own heading, smoothed) and **Free** (the whole orientation is smoothed,
   nothing levelled), plus **Off**. One smoothing time per clip, in seconds.
2. The horizon holds through pitch past ±90°, rolls, and full flips over the head,
   because nothing in the chain uses Euler angles or a heading taken from where the
   lens points (section 7).
3. Freefall (a toss), landings and spins (high g) don't bend the horizon: the
   accelerometer is trusted only while it reads close to 1 g and agrees with the gyro
   (section 6).
4. When the file's timing is off (an edited file, another camera), **Sync** estimates
   the IMU-to-video offset from the picture's own rotation (section 8).
5. Ambisonic audio, when the camera records it, turns with the picture (section 9).

Headless: `spherecut frame --stabilize lock|follow|free`, the project's
`stabilize` field, and agents' `analyze` gets `telemetry` (rotation rate, freefall,
high g), as PLAN.md's A1 section promised.

How the plan is built:

- **Facts first, measured on Pat's files.** The IMU's axes, how they sit in the rig
  frame, and the IMU's clock against the frames were measured before this plan was
  written (section 3), so the design doesn't rest on guesses.
- **The maths lives in a crate of its own** (`spherecut-motion`, new): pure, `f64`,
  no FFmpeg, no GPU, no I/O. It takes samples and frame times and returns one rotation
  per frame. Every piece is tested against synthetic motion whose truth is known,
  including flips, freefall and high g, before any of Pat's footage is used.
- **Integration waits for M3.** The project schema, the view uniform, render, export
  and the app are being changed by M3 (M3.11 to M3.20). M4's slices that touch them
  (M4.7 onward) start only after M3's schema and render changes are merged; until
  then M4 builds the reader, the maths, the sync and the audio rotation, which touch
  none of M3's files.

## 2. What M4 builds on

- `crates/camera` (M3.2): the trailer reader, `read_record`, `parse_metadata` (fields
  24, 25, 28, 29, 62, 65 among them), `parse_exposure` (record 4) and `imu_span`
  (record 3's extent). M4 adds the samples.
- `crates/sphere`: D33's conventions (+X right, +Y up, −Z forward; `world = q · view`),
  `orient::Ypr`, `spline` (`log`, `exp`, `rotation_hermite`; M3.11's fix round
  changes `rotation_hermite` for a 180° flip bug from M2.2, so M4 builds on that
  fix) and `rig`'s rig frame: "Spherecut's world at zero stabilisation" (D33,
  `rig.rs:6`).
- m3-plan.md 10.2 already reserved the place for the stabilisation rotation: the view
  uniform, not a new bind group ("M4's stabilisation rotation goes in the view
  uniform", m3-plan.md:3422). M3.20's nadir cap is drawn in rig space before the view,
  so it turns with the picture under M4 (m3-plan.md:4052).
- `crates/audio` (M1 slice 6): output, the ring and the clock; it has no ambisonics
  yet. M6 adds the decoders; M4 adds only the rotation.
- PLAN.md's A1 section: M4 adds `telemetry` to `analyze`.

## 3. The X5's IMU: what is known [measured on Pat's files, 2026-12-01]

Read with a throwaway script (Python, numpy and scipy; not in the tree) on all seven of
Pat's masters, takes 004 to 010. The reader in M4.1 re-checks every number here as a
Tier 2c test.

### 3.1 The record

- Record 3 is `{u64 t_us, u16 ax, ay, az, gx, gy, gz}` × N, 20 bytes an item, values
  offset-binary (`v − 32768`), accelerometer first. Field 62 = 1 (raw) and field 65 =
  `{1: 32, 2: 2000}` on every take, so 1024 counts per g and 16.384 counts per °/s.
  [bytes] (as insta360.md §3.4 already said)
- Rate: the median step is exactly 1000 µs on all seven takes; 4,064 items on the 4 s
  take, 64,080 on the 63 s one. [bytes]
- Resting magnitude on take 008 (tripod): 1.002 g at the median, 1.000 to 1.003 from
  the 5th to the 95th percentile; noise 0.001 to 0.003 g per axis. [measured]
- Gyro at rest (take 008, the 97.6 % of samples below 0.6 °/s): bias (−0.133, 0.024,
  0.057) °/s, noise 0.07 to 0.08 °/s per axis. Field 31 (`gyro_calib`, 6 doubles and a
  zero stamp, the same bytes on all seven takes) is (−0.00037, 0.00419, 0.01042,
  0.00527, −0.00397, 0.00863); it matches neither the measured bias in rad/s nor in
  °/s, so it stays [unverified] and M4 estimates the bias itself (6.3).
- Nothing saturates: on the handheld flips take (009) the peak rate is 284 °/s (range
  2000) and the peak acceleration 4.4 g (range 32).
- No freefall in the samples: |a| < 0.5 g for 0.07 % of take 009's samples (a few ms
  at a time) and less elsewhere. Freefall is tested synthetically, and take 18 asks Pat
  for a real one (section 12).

### 3.2 The axes

- **Gyro and accelerometer share their axes and their handedness** [measured]: of the
  48 signed permutations of the gyro's axes, only the identity keeps gravity still in
  the world over take 009's flips (the accelerometer turned into the world by the
  integrated gyro: median spread 7.3° with no bias correction at all; the next best
  permutation 14.6° at the median and 93° at the 95th percentile, the rest 35° or
  worse). The rates are right-handed: `dR_wb/dt = R_wb [ω_b]×`.
- **The body frame in the rig frame**: RIG_FROM_BODY, section 3.4.

### 3.3 The clock

- The IMU, the exposure record (4) and field 24 share one µs clock [bytes] (insta360.md
  §3.4, M3.2's table). Field 24 equals exposure item 5 at 25 and 29.97 fps, item 6 at
  59.94 and item 10 at 119.88 on all seven takes [bytes], so video frame n was exposed
  at `E[i0 + n]` with i0 the index of field 24 in record 4.
- The IMU starts 92 to 190 ms before the first frame and ends within 48 ms of the
  last exposure item (M3.2's table), so every frame has IMU on both sides.
- Field 28 (`gyro_timestamp`) is 1.6 ms on every take and field 29 says to use it
  [bytes]. Field 25 (rolling shutter) is 21.244 ms at 8K, 9.18 at 5.7K60 HDR and
  5.53 at 4K120 [bytes].
- The offset that lines the gyro up with the picture: section 3.4.

### 3.4 Measured against the picture

Method [measured]: 75 pairs of consecutive frames (50 from take 009, 25 from take 010,
chosen where the gyro turns 20 to 110 °/s), rendered stitched as 1024 × 512 equirects
by `spherecut frame --projection equirect` at main b401edf (geometry provisional, the
M3.6 fit). The rotation between the two frames of a pair comes from SIFT matches
turned into unit vectors (sphere's equirect conventions), RANSAC and Kabsch, with the
bottom fifth (the stick and the camera's body) masked. The gyro's rotation over the
same interval, from `E[i0+n] + δ` to `E[i0+n+1] + δ`, is integrated sample by sample.
RIG_FROM_BODY is the Kabsch fit between the two sets of rotation vectors, and δ the
value that minimises the residual.

Results:

- **RIG_FROM_BODY is a signed permutation**: rig +X (right) = body +Z, rig +Y (up) =
  body −X, rig −Z (forward, lens 0) = body +Y. As a matrix, `d_rig = M · d_body` with
  `M = [[0, 0, 1], [−1, 0, 0], [0, −1, 0]]` (det +1). The free Kabsch fit lands 2.8°
  from it (about the rig's −Z mostly) with a bootstrap spread of 1.0° at the median and
  2.1° at the 95th percentile, and the permutation's own median residual (0.117°) is
  lower than the free fit's (0.136°), so the data can't tell the two apart; M4 uses the
  permutation and records the fit [measured; design]. The provisional geometry (M3.6)
  limits how much better this can get until takes 14 and 15 (M3.12).
- **The gyro's scale is right**: the picture's rotation over the gyro's, median ratio
  1.0016 over the 75 pairs, which turned 0.6° to 3.5° each (5th to 95th percentile).
- **δ_cam = −1.5 ms** (the picture of frame n is the gyro's at `E[i0+n] − 1.5 ms`): the
  median residual is lowest there (0.136°) and within 0.01° of it from −3 to −1 ms, so δ
  is known to about ±2 ms. That is field 28's 1.6 ms with the sign "gyro behind the
  stamp", within the measurement; M4 uses δ_cam = −field 28 when field 29 is set and
  −1.5 ms otherwise [measured; design]. At 280 °/s, 2 ms is 0.56°, under a 1024-wide
  equirect's pixel (0.35°) only for slower motion; the Tier 2c rerun (8.3) and Sync
  narrow it.
- **The tripod take leans**: take 008's resting acceleration, turned into the rig by M,
  is (−0.066, 0.979, 0.204), so the camera stood 12° off vertical (leaning back, towards
  +Z). M3.6's stills show the same tilted horizon. Lock and Follow heading level it.

## 4. Frames and what M4 computes

All rotations are unit quaternions in `f64` (`glam::DQuat`, as sphere's), never Euler
angles inside the maths [design]:

| Frame | Axes | Where it comes from |
|---|---|---|
| body `b` | the IMU's own axes | record 3 |
| rig `r` | D33: +X right, +Y up, −Z forward, lens 0 forward | M3's rig (`rig.rs:6`) |
| world `w` | +Y up (gravity is −Y), heading 0 = the rig's at the clip's reference time | M4 |
| display `d` | what the viewer and the export look around in | M4 |

- `M = R_rb`, RIG_FROM_BODY, a constant per camera model (3.4), held by the camera
  crate's IMU module with its evidence (D101).
- The camera's orientation `C(t) = R_wr(t)` (world from rig), from the IMU (sections 5
  and 6): `R_wb(t) = C(t) · M`.
- The target `T(t) = R_wd(t)` (world from display), chosen by the mode (section 7).
- The stabilisation rotation `S(t) = R_dr(t) = T(t)⁻¹ · C(t)` (display from rig). The
  renderer samples the source at `d_rig = S(t)⁻¹ · d_display`, before the view: with the
  view `V` (world = q · view, D33, where "world" is now the display frame) a pixel's ray
  `v` reaches the rig at `S⁻¹ · V · v`. Off is `S = I`, M3's picture exactly.
- One `S` per output frame, at the frame's exposure time on the IMU clock (8.1); the
  rolling shutter's per-row time is M9's (PROMPT.md:81 "Later").

## 5. Gyro integration (`motion::integrate`)

- Input: samples `(t_k, ω_k)` in rad/s in the body frame, the bias `b` subtracted (6.3).
- Each step `R_{k+1} = R_k · exp(φ_k)` with `φ_k = ½(ω_k + ω_{k+1}) Δt + (1/12)(ω_k ×
  ω_{k+1}) Δt²` (trapezoid plus the second-order coning term, Bortz), `exp` the exact
  axis-angle map (sphere's `spline::exp`); renormalised every step [design].
- Timestamps are taken as stored. A step longer than 5 ms (5 × nominal) is a **gap**: it
  is integrated with the mean rate but the samples on either side are flagged, and a gap
  over 50 ms splits the record into runs whose relative orientation the fusion bridges
  with gravity alone (no heading across a long gap, flagged in the result). Repeated or
  backwards stamps are dropped and counted [design].
- Output: `R_wb` at every sample, and a lookup at any time `t` by
  `R(t_k) · exp(ω̄ (t − t_k))` between samples (exact for constant rate).
- Tests (Tier 1): constant rate about any axis is exact to 1e-12 rad over 10⁶ steps;
  coning motion (a precessing axis) converges as Δt² against the closed form; jittered
  stamps (1000 to 1028 µs, the X5's spread) change nothing beyond 1e-9 rad over 60 s on a
  smooth trajectory; a gap is flagged. Property tests (100,000 cases): integrating a
  constant-rate sequence forward then its negation backward returns to the start within
  1e-9 rad; any rotation sequence's result stays unit length within 1e-12.

## 6. Gravity fusion (`motion::fuse`)

The gyro alone drifts (0.13 °/s of bias is 8° a minute before correction); the
accelerometer alone is wrong whenever the camera accelerates. The fusion keeps the
gyro's shape and takes only the tilt from gravity, and only when gravity is readable.

### 6.1 The filter

A complementary filter on the rotation group (Mahony's form without the integral term,
which 6.3 replaces), run **forward and backward over the whole clip** and averaged in
the tangent space, so the result has no lag either way (an editor has the whole clip;
nothing here runs live) [design]:

- Predicted up in the body: `û = R_wbᵀ · Y`. Measured: `a / |a|`.
- Error `e = (a/|a|) × û`, taken into the world and projected onto the horizontal plane
  (`e_w − (e_w·Y) Y`), back into the body: **only tilt is corrected, never heading**,
  since gravity says nothing about heading and must not drag it during a flip [design].
- Correction: `ω_c = ω + k(t) · e_h`, with gain `k(t) = k₀ · w_mag · w_rate · w_agree`.
  k₀ = 1/τ with τ = 2 s (the time a tilt error takes to fall to 1/e) [design, tuned in
  M4.3 against 6.4's cases].
- Both passes start from the first (last) **trusted** sample's tilt, heading 0, and the
  two are combined by `slerp(q_fwd, q_bwd, ½)`. Where the gain was 0 (freefall) both
  passes carry the gyro alone and the average is the gyro's.

### 6.2 When gravity is trusted (adaptive)

PROMPT.md asks for gyro-only integration whenever |a| is far from 1 g. Three weights,
each 1 when the reading is clean and 0 when it is useless [design]:

- `w_mag = clamp(1 − ||a| − 1 g| / 0.15 g, 0, 1)`: zero at 0.85 g and 1.15 g. On Pat's
  tripod take |a| stays within 0.003 g of 1.002; on the flips take within 0.21 g half
  the time.
- `w_rate = clamp(1 − |ω| / 6 rad/s, 0, 1)`: a fast spin puts centripetal acceleration
  on an IMU that is off the spin axis (the X5's IMU is centimetres from its centre) and
  smears the reading.
- `w_agree = clamp(1 − (angle(a, û) − 10°) / 20°, 0, 1)`: a reading more than 30° from
  where the gyro says up is, while |a| looks normal, is sustained acceleration (a car
  turning, a swing), not a tilt error the gyro made in a second.
- **Hold-off**: after any sample with `w_mag = 0` (freefall below 0.5 g or a landing
  above 1.5 g) the gain stays 0 for 0.25 s, so a landing's ringing doesn't reach the
  horizon.
- The accelerometer is low-passed first (zero-phase 2nd-order Butterworth at 10 Hz) to
  take the vibration out of the direction, never out of the magnitude test.

### 6.3 The gyro's bias

- **Still spans**: windows of at least 0.5 s where |ω| < 1.5 °/s and `w_mag` = 1
  throughout. The bias is the median rate over all still spans, per axis; with no still
  span it is 0 and flagged (the result says so) [design]. Pat's take 008 gives
  (−0.133, 0.024, 0.057) °/s this way (3.1).
- **Without a still span**, after the first fusion the residual tilt correction `e_h`
  averaged over the clip estimates the horizontal part of the bias; one refit (integrate,
  fuse, refit) is done when the clip has no still span and lasts over 20 s. Heading's
  bias is unobservable without a magnetometer and is left; it shows as a slow heading
  drift that Follow heading removes and Lock keeps (the user's heading offset key fixes
  it).

### 6.4 Tests (Tier 1, synthetic IMU)

`motion::synth` makes the IMU a known trajectory would give: `ω_b = (R_wbᵀ dR_wb/dt)ᵛ`
and `a_b = R_wbᵀ (lin_acc/g + Y)`, at 1 kHz with the X5's stamp jitter, its measured
noise, a chosen bias, and the ranges' clipping. Cases, each with its threshold on the
tilt error (the angle between the fused and the true world up in the body), 60 s each:

| Case | Motion | Tilt error bound |
|---|---|---|
| still | none, bias (0.13, −0.02, 0.06) °/s | 0.2° after 2 s |
| walk | handheld sway ±15°, 1 Hz bob ±0.3 g | 1° |
| front flip | 360° about the rig's X in 1 s, every 5 s | 1° outside flips, 3° within |
| barrel roll | 360° about −Z in 0.8 s | as front flip |
| over the head | pitch through +90° to 180° and back, slowly | 1° |
| toss | 0.6 s at 0 g spinning 3 rev/s, 4 g landing | 2° through and after |
| merry-go-round | 1 rev/s about a vertical axis 0.5 m away (2 g centripetal) for 10 s | 2° |
| car turn | 0.4 g sideways for 8 s, level camera | 2° |
| bias only | no still span, bias 0.5 °/s | 1° after 10 s |

Controls (each must fail, testkit's `must_fail`): the filter with the adaptive weights
forced to 1 fails toss, merry-go-round and car turn; the filter with heading correction
not projected out fails the front flip's heading test (7.4).

## 7. Modes, heading and smoothing (`motion::stabilize`)

### 7.1 The target per mode

- **Off**: `T(t) = C(t)`, so `S = I`.
- **Lock**: `T(t) = R_y(−h₀)`: level, with a fixed heading h₀ (the camera's heading,
  7.2, at the clip's reference time, plus the clip's heading offset). The world stands
  still in the viewer; whatever the camera does, forward stays where it was.
- **Follow heading**: `T(t) = R_y(−h_s(t))`: level, the heading the camera's heading h(t)
  smoothed (7.3). Pitch and roll are taken out entirely, so the horizon is level and the
  view turns only when the camera's heading does, smoothly.
- **Free**: `T(t) = smooth(C)(t)`, the whole orientation smoothed (7.3), not levelled.
  Optional "level" for Free is not built; Follow heading is Free with the horizon levelled.

`R_y(−h)` is sphere's yaw by h (orient.rs: `q = R_y(−yaw) · …`).

### 7.2 Heading that holds through flips [design, D103]

Heading taken from where the lens points (`atan2` of the forward vector's horizontal
part) is undefined looking straight up or down and jumps by 180° in a front flip, and
the twist of `C` about Y is undefined for any rotation of 180° about a horizontal axis,
which is every moment of upside-down. Neither holds through a flip. M4 builds heading
from rates instead:

- `h_ω(t) = ∫ (C ω_r) · Y dt`: the rotation rate about the world's vertical, integrated.
  A front flip or a barrel roll turns about horizontal axes and adds nothing; a spin
  about the vertical adds exactly its angle. Continuous, never singular.
- Rotations don't commute, so over a sequence such as pitch 90°, yaw 90°, pitch −90°
  `h_ω` can drift from where the camera actually faces. A slow pull corrects it: where
  the facing heading `h_f = atan2(f_x, −f_z)` of `f = C · (−Z)` is well defined
  (weight `w_f = (|f_h|² − 0.25)/0.75` clamped to [0, 1], so it is 0 within 30° of
  vertical) and the camera is upright (`(C·Y)·Y > 0.5`), `h` is pulled towards the
  branch of `h_f` nearest to it with time constant 4 s [design]. Upside down or looking
  up or down, `h` follows `h_ω` alone.
- `h` is unwrapped (never wraps at ±π) so smoothing never sees a jump.

### 7.3 Smoothing

- **Heading** (Follow): zero-phase Gaussian of the unwrapped `h` at the frames' times,
  σ = the clip's smoothing time (default 1.0 s, range 0 to 10 s), edges by reflection.
- **Orientation** (Free): at each frame, the weighted Karcher mean of `C` over ±3σ with
  Gaussian weights, one Gauss-Newton step from `C(t)`: `T = C(t) · exp(Σ wᵢ log(C(t)⁻¹ ·
  C(tᵢ)) / Σ wᵢ)`, which is exact enough while the window's spread is under 90°; where
  it is not (a flip inside the window) a second step is taken. Cost: frames × window,
  18,000 × 180 for 10 min at 30 fps with σ = 1 s: tens of ms.
- **Limit**: in Follow and Free, `|log(S)|` is capped at the clip's max correction (default
  none; for a flat reframe Pat may want the view not to leave the subject), applied by
  scaling the correction's angle.
- Smoothing 0 means Follow's heading is the camera's and Free is Off.

### 7.4 Tests (Tier 1)

The round trip PROMPT.md:124 asks for, in two rungs:

1. **Landmarks** (CPU, exact maths): 500 fixed world directions; the camera follows a
   known trajectory (the cases of 6.4); each frame sees them at `C(t)⁻¹ · d`; the synthetic
   IMU is fused and stabilised in Lock; each landmark, shown at `S(t) · C(t)⁻¹ · d`
   (display frame), must stay within 0.05° of where it was at frame 0 with a noiseless,
   bias-free IMU and within 1° (2° in toss and merry-go-round) with the X5's noise and
   bias. Follow: the displayed world up stays within 0.5° of the display's +Y on every
   frame, and the heading's third difference is bounded (smooth). Free: the displayed
   orientation's angular acceleration falls by at least 10× against Off on the walk case.
2. **Pixels** (CPU, small): a procedural equirect scene (a checker sphere with coloured
   meridians, as synth's scenes are made from sphere's maps) rendered at 256 × 128 into
   the rig frame at each frame's `C(t)`, then resampled through `S(t)` into the display;
   in Lock every frame must match frame 0 within PSNR 40 dB away from the poles (the
   resampler's own loss, measured on the identity, sets the floor). The GPU rung, through
   render's projection pass, is M4.8's (section 11), when the view uniform carries `S`.

Controls: Lock with the bias not removed fails rung 1's 1° bound on the still case after
60 s; heading from the forward vector (instead of 7.2) fails Follow's smoothness bound
on the front flip; the pixel rung with `S` transposed fails.

## 8. IMU-to-video sync (`motion::sync`)

### 8.1 From the file (the normal case)

Frame n's time on the IMU clock is `E[i0 + n] + δ_cam`, with E record 4's stamps, i0
field 24's index in it (3.3) and δ_cam the camera model's measured offset (3.4) held
beside RIG_FROM_BODY. The file's own field 28 is read and recorded, but δ_cam is the
measured number, since it includes where in the exposure the picture's rotation is
centred (mid-exposure, mid-frame under the rolling shutter). An `.lrv` uses its master's
records (byte-identical, insta360.md §2.4) and its own frame times scaled to them
[design].

### 8.2 Estimated from the picture (Sync)

For an edited file (TimeMap record 128 present), a camera without exposure times, or
when Pat asks:

- **Visual rotation** (`motion::visual`): the rotation between two consecutive frames
  of a low-resolution equirect (256 × 128 luma, from the renderer at Off), by direct
  photometric alignment on the sphere: Gauss-Newton on the three rotation parameters
  over a two-level pyramid, with the bottom 15 % (stick, tripod) and saturated pixels
  masked, and each pixel weighted by cos(latitude) [design]. No features, no OpenCV;
  pure Rust in motion.
- **Coarse**: cross-correlate the picture's rotation speed `|φ_vis|/Δt` with the gyro's
  over ±1 s at 1 ms steps; the peak gives δ to a frame.
- **Fine**: minimise the median of `|φ_vis,n − (−M φ_gyro,n(δ))|` over δ within ±2 frames
  of the coarse peak, by golden section to 0.1 ms; the same fit gives M itself (Kabsch)
  for a camera model whose mounting is unknown, which is how 3.4 was measured.
- **Refusal**: fewer than 20 pairs that turn more than 1° and less than 15°, or a
  median residual over 0.3°, keeps the file's timing and says why (the result names
  the numbers).

### 8.3 Tests

Tier 1: synthetic pairs from a known trajectory, known δ (23.4 ms) and known M (a
random rotation): δ within 0.3 ms, M within 0.2°; with noise of 0.1° on each visual
rotation, within 1 ms and 0.5°. Control: a still trajectory refuses. The visual rotation
estimator on the procedural scene of 7.4 turned by known rotations of 0.5° to 10°:
within 0.05°, and within 0.15° with JPEG-like noise.
Tier 2c (heavy, before merges, as Pat chose for M3.6's fit on 2026-12-01): rerun 3.4's
measurement with motion's own estimator on frames that `spherecut frame` renders from
takes 009 and 010, and check RIG_FROM_BODY within 1° and δ_cam within 2 ms of 3.4.

## 9. Ambisonic audio rotation (`audio::ambix`)

PROMPT.md asks for ambiX end to end (M6) and for M4 to rotate it by the same orientation.
M4 builds the rotation only; decoding to stereo or binaural is M6's.

- **Format**: first order, ambiX: ACN order (W, Y, Z, X), SN3D normalisation, which SA3D
  describes and YouTube expects. FuMa is converted on input (W × √2, channel order) by
  M6, not here.
- **Axes**: ambiX's X front, Y left, Z up. In D33's frame front is −Z, left −X, up +Y, so
  a D33 direction `d` is `P · d` in ambiX with `P = [[0,0,−1],[−1,0,0],[0,1,0]]` (a proper
  rotation, det +1) [design].
- **Rotation**: the sound field is recorded in the rig frame; the display hears
  `R_a = P · S(t) · Pᵀ` applied to (X, Y, Z), W unchanged. The same `S` as the picture,
  so a sound in the picture stays on its source.
- **Over time**: `S` is per video frame; within an audio block between two frames the
  3 × 3 matrix is interpolated per sample from the two frames' matrices by slerp at the
  block's ends and a linear crossfade inside (blocks of at most 1/60 s, so the crossfade's
  error is under 0.1° at 300 °/s), so a fast turn doesn't zipper [design].
- **Tests**: a plane wave encoded from direction d, rotated by `S`, equals the plane wave
  encoded from `S · d` to 1e-6; W untouched; energy (W² vs X²+Y²+Z²) preserved; rotation
  then its inverse is the identity; composition equals the product; the axis map
  checked by three named directions (front → X, left → Y, up → Z), with a mirrored P as
  the control that must fail. Property tests at 100,000 cases for the first three.
- **What is not known**: whether Pat's X5 records ambisonics, in which format and with
  which axes. None of the seven takes has it (stereo AAC, 48 kHz). Take 19 asks for it
  (section 12); until it arrives the camera's ambisonic axes are listed as unknown.

## 10. The camera crate's IMU module (`camera::insta360::imu`)

- `parse_imu(bytes, metadata) -> ImuRecord`: raw (20 B, field 62 = 1) and float (56 B)
  forms, the ranges from field 65 (16 g and 2000 °/s when absent, telemetry-parser's
  defaults, flagged), the time unit (µs for raw on the X5, ms for float, insta360.md
  §3.4), values in SI-adjacent units (g, rad/s, seconds on the camera clock as `f64`
  and the raw µs as `i64`). Bad sizes are `CameraError::BadSize` as for the other records;
  a limit `MAX_IMU_SAMPLES` (2 h at 2 kHz, 14.4 M) in D15's style.
- `frame_times(exposure, metadata) -> FrameClock`: i0 and E, plus field 28.
- `X5_IMU`: RIG_FROM_BODY and δ_cam with their evidence strings (3.4), as data the way
  `known` holds geometry (D61), in the new module so that M3's edits of `known.rs`
  (M3.12, M3.19) don't collide.
- Every reader calls `may_block` (D34). The camera crate gains no dependency: it returns
  plain arrays and a `DQuat` (sphere's re-export); `spherecut-motion` doesn't depend on
  camera either, and the caller (playback, agent, cli) joins them.
- Tests: Tier 1 against synth's trailer writer (M3.2's) extended with an IMU record;
  Tier 2c on Pat's seven masters and LRVs: counts and first and last stamps equal
  `imu_span`'s, the LRV's samples equal its master's, take 008's resting |a| within
  0.01 g of 1, take 009's world gravity spread under 10° (3.2).

## 11. Slices

| Slice | What | Touches | Waits for |
|---|---|---|---|
| **M4.0** Facts and plan | section 3's measurements, this plan, D100 to D107, the IMU findings in insta360.md, takes 18 to 20 in SAMPLES.md | docs only | none |
| **M4.1** IMU reader | section 10 | `camera/src/insta360/imu.rs` (new), one `pub use` line in `insta360/mod.rs`, camera tests, synth's trailer writer (an IMU record) | none |
| **M4.2** Motion core | the crate, types, `synth`, integration (5), bias (6.3) | `crates/motion` (new), workspace members | none |
| **M4.3** Fusion | 6.1, 6.2, 6.4 | motion | M4.2 |
| **M4.4** Modes | 7, rung 1 and 2 of 7.4 | motion | M4.3 |
| **M4.5** Sync | 8 | motion | M4.2 |
| **M4.6** Ambisonics | 9 | `audio/src/ambix.rs` (new) | none |
| **M4.7** Schema | each media's `stabilize {mode, smoothing_s, heading_offset_deg, max_correction_deg, sync_offset_ms}`; edits; validate; agents' `set_stabilize` | core::project | M3's last schema change |
| **M4.8** Render and export | `S(t)` in the view uniform; playback and export look it up per frame; `frame --stabilize`; the GPU round-trip rung | render, playback, export, cli | M3's render changes |
| **M4.9** The app and agents | the Stabilize pane, a telemetry strip (rate, |a|, trusted or not), Sync; `analyze` `telemetry`; ambiX passthrough rotated in the 360 export | app, agent, export | M4.7, M4.8 |
| **M4.10** Hardware and Pat's eye | odin Tier 2 (playback with Lock and Follow at 8K30 holds M3's rates), Pat's check of takes 009, 010 and 18 by eye: horizon, smoothness, no wobble at flips | hw reports | odin after M3's owed runs |

M4.1 to M4.6 run now, in parallel with M3, as workflow units (two building at once at
most on the box's 4 cores). M4.7 onward start after the M3 thread says its schema and
render changes are merged, rebased on that main, with this plan amended for what M3
changed.

## 12. Samples asked of Pat (SAMPLES.md, takes 18 to 20)

| Take | What | Why |
|---|---|---|
| 18 | 8K30 handheld, 30 s: toss the camera gently up (about 30 cm) and catch it, three times, then swing it in a fast circle at arm's length for 5 s | Real freefall and high g (6.2): the horizon must not bend |
| 19 | 360 audio on (the X5's spatial audio mode), 8K30 on the tripod, 30 s: clap once in front of lens 0 (the screen side's opposite), then to its right, behind and left, about 2 m away, then walk a circle around the camera talking | Whether the X5 records ambisonics, its format and its axes (9) |
| 20 | 8K30, 3 minutes walking with the camera on a stick, ending with the camera set down still for 10 s | Drift over minutes, the bias without a still start, Follow heading on a real walk |

None of them blocks M4.1 to M4.6; 18 and 20 join M4.10's checks; 19 settles 9's
unknown.

## 13. Decisions to record (DECISIONS.md, at M4.0)

| # | Decision | Instead of |
|---|---|---|
| **D100** | **`spherecut-motion`, a crate of pure maths**: `f64`, glam, no I/O, no FFmpeg, no GPU; camera and motion don't depend on each other; the IMU record is read by our own module in camera (the X5's raw form is 20 bytes an item), not telemetry-parser (git sources forbidden, crates.io's 0.2.x predates the X5, D62) and not gyroflow-core (GPL-3.0 is compatible, but it pulls a GPU stack and its own file readers; its methods are cited where used) | telemetry-parser or gyroflow-core |
| **D101** | **Frames**: body, rig, world, display (section 4); `S = T⁻¹ C`, sampled at `S⁻¹ · d_display` before the view; RIG_FROM_BODY and δ_cam per camera model as data with evidence | a stabilisation folded into the view's keys |
| **D102** | **Fusion**: forward-backward complementary filter, tilt-only correction, adaptive weights (magnitude, rate, agreement, hold-off), bias from still spans | an EKF; a VQF-style online filter; fixed gains |
| **D103** | **Heading from rates**, pulled slowly to the facing heading only where it is defined and the camera upright | heading from the forward vector; swing-twist about Y |
| **D104** | **Modes** Off, Lock, Follow heading, Free; one smoothing time per clip; Gaussian on unwrapped heading; Karcher mean for Free; optional max correction | per-axis smoothing of Euler angles |
| **D105** | **Sync**: the file's exposure times plus a measured per-model offset; Sync by photometric rotation and a coarse-to-fine fit, refusing without enough motion | optical flow magnitude only; feature matching in the tree |
| **D106** | **ambiX rotation**: FOA, ACN/SN3D, the D33-to-ambiX map P, per-sample matrix crossfade between frames | rotating only at block edges |
| **D107** | **The X5's IMU**: section 3's facts and numbers, RIG_FROM_BODY and δ_cam | — |

## 14. Risks, most serious first

1. **The visual measurement leans on M3.6's provisional geometry.** A wrong lens
   geometry turns the stitched picture's rotation slightly. The fit residual (3.4)
   bounds it; takes 14 and 15 (M3.12) re-measure, and the Tier 2c rerun (8.3) catches a
   change.
2. **Heading drift without a magnetometer.** Lock keeps it (0.1 °/s of residual bias is
   6° a minute). Mitigation: the bias estimate (6.3) and the heading offset key; take 20
   measures it. Follow removes it by design.
3. **Sustained acceleration that looks like 1 g** (a long, steady turn at 0.3 g gives
   |a| = 1.04 g). `w_agree` catches it only once the tilt it would cause exceeds 10°.
   The car-turn case bounds the error at 2°.
4. **Rolling shutter.** At 8K the frame takes 21 ms to read; at 280 °/s that is 6° of
   wobble across the frame that M4 doesn't remove (M9's). Lock makes it more visible on
   fast motion. Pat's eye check (M4.10) says whether M9 must come sooner.
5. **ambiX axes on the X5 unknown** until take 19.

## 15. Not in M4

Rolling-shutter correction (M9), the GoPro MAX's `gpmd` IMU and DJI's (their cameras'
slices, with their samples), a horizon from the picture (no IMU), stabilising a
stitched equirect with no IMU, and decoding ambisonics (M6).
