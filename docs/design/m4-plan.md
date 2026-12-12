# Spherecut M4 (Stabilization and horizon): the implementation plan

*Written 2026-12-01 in the thread "Build M4 motion stabilization", beside M3 (which
was then at M3.11's fix round, main b401edf). PLAN.md's M4 section and PROMPT.md's
Stabilization paragraph (PROMPT.md:81) are the brief; this file is how they get built.
Decisions take D100 upward (agreed with the M3 thread on 2026-12-01: M3 keeps D80 to
D99). Facts carry the tags of `docs/formats/insta360.md`: [bytes] read on Pat's files,
[measured] computed from Pat's files by the method named, [code] read in another
project's source, [design] chosen here.*

## 0. Amendments (read first)

Later changes to this plan are listed here, newest last, each with the date, the slice
and what it replaces, as m3-plan.md's section 0 does.

### Amendment 1 (2026-12-01, after M4.1 to M4.6's build and fresh review)

M4.1 to M4.6 were built by workflow units (one implementer, one reviewer and one fixer
each), after a skeptic checked this plan's maths numerically before the build, and were
merged at 951f782. A fresh review of the merged code in four groups (the motion maths,
Pat's real takes, the API, the tests) then raised 31 findings, and all were fixed or
deferred on `m4/fix` (motion's maths in 81e3e35 to f2a8120, the API and tests in 8e0da6b
to b646237). This amendment lists every way the code now differs from the plan below,
what each replaces and the measurement behind it. Where a short edit was enough, the
sentence in the body is corrected and marked "(amendment 1)"; elsewhere this list
governs. The reports and journal of the build are the evidence; the numbers here are
theirs, measured on synth's cases (60 s each, the X5's noise unless "noiseless" is said)
or on Pat's takes.

**Section 3, the facts**

1. **Take 008's lean (3.4).** Turned into the rig by RIG_FROM_BODY, take 008's resting
   gravity is (−0.110, 0.970, 0.218) normalised, 14.1° off vertical: the mean of its
   31,870 still samples, raw body reading (−0.9715, −0.2185, −0.1102) g. It replaces
   (−0.066, 0.979, 0.204) and 12°. The two are 2.67° apart however the rest is read (the
   still samples, all of them, the per-axis median, the first or last second: 2.65° to
   2.69°), so a 2° check of the old value cannot hold. The old value reads as gravity
   turned by the free Kabsch fit, not by the permutation (the difference is 2.6° of
   azimuth about the rig's Z, which the free fit's 2.8° "about the rig's −Z mostly"
   matches). The direction was also misstated: world up leans towards the rig's +Z and
   −X, so the camera looks about 12.7° down (its back raised) and its left side is about
   6.4° higher than its right; it does not lean back. Camera's Tier 2c test holds the new
   value within 0.5° (0.1° in each sixteenth of the take) and prints the angle to the old
   one.
2. **Take 009's gravity spread (3.2)** through the M4.1 reader is 8.29° at the median
   (22.34° at the 95th percentile), not 7.3°: the gyro integrated by `R ← R · exp(ω Δt)`
   with each sample's own rate over the step to the next stamp, no bias correction, the
   spread taken about the mean of the unit world vectors. Both are under the 10° test,
   which holds; its controls (the gyro negated, the rates applied on the left) give 47.9°
   and 53.6°.
3. **δ_cam (3.4 against 8.1).** The plan contradicted itself: 3.4 and D107 say δ_cam is
   −field 28 when field 29 is set and −1.5 ms otherwise, 8.1 that field 28 is only
   recorded and δ_cam is the measured number. The code follows 3.4:
   `ImuModel::delta_cam_s(&clock)` is −field 28 when field 29 sets it and it is finite
   (−1.6 ms on all of Pat's files), else the model's measured default (−1.5 ms on the X5).
   Both lie within the ±2 ms the picture measured. 8.1 is corrected.
4. **The bias of take 008 (3.1, 6.3)** is now read by the grouped median (below, 6.3):
   (−0.1335, 0.0239, 0.0569) °/s, 0.0005 °/s from 3.1's value. The plain per-axis median
   of the plan gave (−0.122, 0.000, 0.061), because the gyro is quantised at 1 LSB =
   0.061 °/s and a median lands on that grid.

**Section 4 and 8.1, frames and the time base (the API)**

5. **One S per output frame is a `StabilizedTrack`.** `stabilize()` smooths over exactly
   the frame times it is given, with reflection at their ends, so S at a frame depends on
   which other frames were passed: a trimmed or per-frame subset gives another S (9.7° to
   18° off in the test `a_subset_of_the_frames_gets_another_s`). `StabilizedTrack` is
   built once over every frame of the source and answers `at(t)` at any time (Follow's
   heading linearly, Free's T by slerp, applied to the camera's own C(t)); playback,
   export, the ambiX block edges and `frame --stabilize` all ask it. It computes the
   smoothing at about 20 instants per σ (`STEPS_PER_SIGMA`) and interpolates, off by at
   most A · 2.3e-4 for motion of amplitude A (0.003° measured); Free frames whose mean
   blended a sample by its path are computed individually. `frames_outside()` counts
   frames outside the camera track's span, which is where frame times on another clock
   (video pts seconds, 32.75 s off on the X5) end up.
6. **One entry point**: `motion::ClipMotion::analyse(samples, mount)` runs the series
   check, the bias, fusion, the camera track and its heading once, and `stabilize()` on it
   returns a `StabilizedTrack` per settings change. `Fused` carries the mount it was
   fused with, so `CameraTrack::from_fused(&fused)` takes no second mount that could
   disagree. `ImuSample::new(t, gyro, accel)` takes camera's `[f64; 3]` arrays (the two
   crates' sample types keep the same name; the conversion is one line).
7. **CameraTrack** refuses successive samples a quarter turn or more apart
   (`TrackError::TooFarApart`, `MAX_TRACK_STEP`), which the heading's unwrapping needs,
   and computes its heading once and keeps it.
8. **The IMU clock** (8.1): camera's `FrameClock::imu_time_s(n, &ImuModel)` returns
   `E[i0 + n] + δ_cam`. `ImuModel` gains the model's field 2, with `IMU_MODELS`,
   `ImuModel::of(&Metadata)` and `ImuModel::named("X5")`; a model with no measurements gets
   `None` (its mount and δ come from Sync), never the X5's values.

**Section 5, integration**

9. **Long gaps are held, not crossed.** A step over 50 ms is crossed with zero rotation
   and starts a new run (`Track::runs()`), which fusion re-levels and whose heading it
   flags; a short gap (5 to 50 ms) uses the mean rate without the coning term, which
   assumes a rate linear over the step. The plan crossed every gap with the mean rate.
10. **The lookup between samples** is `R_k · exp(φ_k (t − t_k) / Δt)`, each step's own
    rotation vector with the coning term, not `R(t_k) · exp(ω̄ (t − t_k))`: the two agree
    for a constant rate, but the plan's jumps by the coning term at `t_{k+1}`, and this
    one meets every sample (property test `at_follows_a_constant_rate_anywhere`, against
    the closed form across gaps). `Track::at` holds the end orientation outside the
    samples.
11. **A forward outlier rule** (an addition): a sample whose stamp is ahead of a strict
    majority of the next 8 stamps (`OUTLIER_WINDOW`) is dropped and counted as
    `forward_outliers`. Before it, one corrupt stamp an hour ahead dropped 9,899 of 10,000
    samples as non-increasing.
12. **The thresholds that cannot hold as written.** Jittered stamps change nothing beyond
    1e-9 rad over 60 s only on a slow trajectory (a cone turning once in 100 s, 2.1e-10
    rad); faster, the integrator's own Δt² error passes 1e-9 whatever the stamps (1.4e-8
    rad turning once in 20 s), so on a 2 Hz cone the test asserts that the jittered error
    lies between those of steady 1000 µs and 1028 µs stamps. The coning term removes only
    half of a cone's secular drift (2.51e-4 rad with it, 5.02e-4 without, 7.52e-4 with the
    sign flipped, a 2 Hz cone of 0.4 rad over 10 s at 1 ms); the other half is the
    trapezoid's quadrature error on point samples, so the test bounds 3e-4 and its
    controls fail by 2× and 3×. The unit-length property test is dropped: it could fail
    only on NaN, since every step renormalises, and its checks moved into
    `at_follows_a_constant_rate_anywhere`.

**Section 6, fusion**

13. **The horizontal projection (6.1) is a no-op.** `e_w = R(â × û) = (Râ) × Y` is
    horizontal by construction (a property test finds |e_w·Y| ≤ 1e-15 over 100,000
    cases). It stays in the code as a documented guard. The correction is applied as a
    world rotation about `e_w`, so the fused orientation differs from the gyro's alone by
    a product of tilts (twist measured about 1e-5°).
14. **The backward step and the combine (6.1).** The backward step is
    `R_k = exp(g Δt e_w) · R_{k+1} · exp(−φ_k)`, the time-reversed system with the
    correction still turning towards gravity (`−(ω − k e)` in body rates; stepping back
    with `−(ω + k e)` grows a 4.1° error to 11.2° in 2 s). The two passes are combined by
    tilt only, not `slerp(q_fwd, q_bwd, ½)`: the fused up is `normalize(û_f + û_b)` and
    the forward pass is tilted onto it by the shortest rotation, keeping its heading. A
    whole-orientation slerp halves every heading change, because the passes' heading
    references differ (a level 90° turn keeps 90.00°, not 45°).
15. **The passes' starts (6.1).** A warm-up forward pass starts from gravity at the first
    trusted sample, heading 0; the backward pass starts at the last trusted sample from
    the warm-up's orientation there; the final forward pass starts at the first trusted
    sample from the backward pass's tilt, heading 0. Starting from one raw reading would
    leave half its lean in the average (2.9° at the start of the walk).
16. **agree_end is 15°, not 30° (6.2).** With 30°, 0.4 g sideways (1.077 g, 21.8° off
    vertical) is half trusted by both `w_mag` and `w_agree`, and the car turn leans 10.2°
    against its 2° bound; with 15° it leans 0.35°. `mag_tol` stays 0.15 g (0.05 g gives
    the car turn 0.34° but the walk 0.81° instead of 0.51°).
17. **The hold-off's trigger (6.2)** is the raw |a| below 0.5 g or above 1.5 g, as 6.2's
    parenthesis says, not `w_mag = 0`, which a walk's bob reaches every step: triggered
    on `w_mag = 0` the walk's gain is non-zero 0.8 % of the time and it leans 2.44°; on
    the thresholds it is never held off and leans 0.51° (0.18° after the refit fixes of
    item 23).
18. **A lockout re-level (6.2, an addition).** Once the estimate is more than `agree_end`
    off, `w_agree` refuses all gravity for good: after a 360° spin the gyro's range clips
    (0.2, 0.15 and 0.12 s spins) the tilt stayed 47.5°, 106.7° and 149° off for the rest
    of the clip. A pass whose `w_agree` is 0 at a **settled** sample (in a span of at least
    1.5 s, `SETTLE_S`, of readings within 0.02 g of 1 g, trusted, their direction steady
    within 2°) now re-levels from gravity there, but only with a **reason to doubt** its
    estimate since the last trusted sample: a gyro axis at 1000 °/s or more
    (`DOUBT_RATE`, near the range, where it clips), a long gap, or nothing trusted for
    over 10 s (`DOUBT_UNTRUSTED_S`). The gate is needed because a sustained acceleration
    `A = 2 sin β` at β below the horizontal reads exactly 1 g, 2β off vertical (a car at
    0.35 g down a 10° slope reads 1.000 g at 20°): ungated, the re-level snapped a correct
    estimate to 18.7° (39.1° on a 20° slope); gated, it leans 0.37° and 0.15°. The earlier
    claim that a settled reading is within 11.3° held only for horizontal acceleration.
19. **The trust report.** `FusionReport::fully_trusted_fraction` was 0.000 on every take,
    the tripod's included, since `w_mag` is 1 only at exactly 1 g and the X5 rests at
    1.002 g. It is replaced by `well_trusted_fraction` (weight at least 0.9,
    `WELL_TRUSTED`) and `mean_trust` (a still X5 at 1.002 g: 0.98 mean, 1.0 well
    trusted).
20. **The API (6.1, an addition):** `fuse` checks its `FusionParams` and returns
    `Result<Fused, ParamError>`; a zero, negative or NaN time constant or tolerance would
    otherwise make every orientation NaN.
21. **Still spans (6.3)** accept |a| within 0.05 g of 1 g (`STILL_ACCEL_TOL_G`), not
    `w_mag = 1` throughout, which holds only at exactly 1 g and so would find no still
    span in real data. This turns away 0.35 g of braking and the walk's bob. It is a
    tolerance of its own beside 6.2's 0.15 g.
22. **The bias is the grouped median (6.3)**: per axis, the median interpolated within its
    quantisation bin, so it is not stuck on the 0.061 °/s grid of the gyro's LSB. Tier 1
    reads a quantised gyro within 0.005 °/s (the plain median misses by over 0.015); take
    008 is item 4.
23. **The refit without a still span (6.3)** is a least squares,
    `Σ (I − û ûᵀ) Δb = Σ (k e)_bwd − Σ (k e)_fwd` over the gained samples, its signs set
    by the direction in time each correction was stepped (each pass runs both ways from its
    anchor). It is solved in the eigenbasis of the normal matrix `A`, and directions whose
    eigenvalue is under 0.1 of the sample count (`REFIT_MIN_EIGEN`) are left out: the
    clip's mean up is nearly singular (λ/N 0.07 on the walk, 0 on a level clip), and the
    corrections' second-order leaks were amplified up to about 1500-fold into a spurious
    vertical bias. The light ridge (1e-3 of the trace) the first build used gave the
    noiseless, bias-free walk 0.026 °/s about the vertical and Lock a 1.49° drift; the
    truncated solve gives a step under tolerance and 0.005°. The step is a poorly scaled
    Newton step (it overshot the walk's horizontal bias by about 1.45×), so the refit is
    iterated: fuse, refit, up to 3 rounds (`REFIT_MAX_ROUNDS`) or until a step is under
    0.005 °/s (`REFIT_TOL`); `Refit` reports the rounds. A walk with 0.3 °/s of
    horizontal bias then leans 0.56° (2.69° with one refit); the walk with the X5's bias
    0.18° (was 0.51°); bias only 0.09° (was 0.19°). The 20 s rule counts the time the
    IMU's runs cover, not the first-to-last span, so two 8 s runs an hour apart get no
    refit.

**6.4, fusion's tests**

24. **The car turn's 2° holds from about 0.35 g up**, not for every sustained turn. The
    worst lean by sideways acceleration (eased turn, 15 m/s, 8 s held): 0.1 g 5.0°,
    0.15 g 7.3°, 0.2 g 9.4°, 0.25 g 11.0°, 0.3 g 8.1°, 0.35 g 0.8°, 0.4 g 0.6°, 0.5 g 0.2°.
    No complementary filter can tell a sustained acceleration that its gates half admit
    from a tilt. The test `car_turn_leans_by_lateral_g` pins each lean at
    `pinned × 1.05 + 0.05°`. Risk 3 in section 14 is corrected.
25. **The merry-go-round control is dropped.** With the weights forced to 1 it leans only
    1.2°, under its 2° bound, because the centripetal pull is fixed in the rig and so
    turns at 1 rev/s in the world and averages out; the test asserts that forced error
    lies in [0.5°, 2°). The real filter gives 0.12°.
26. **The toss's forced-weights control** is the mean over seeds 1 to 8: single seeds
    gave 1.72° to 3.84° (41 seeds), straddling the 2° bound, and 8-seed means 2.52° to
    3.12°. It must fail 2° and exceed 2.3°. The car turn's control fails at 17.5° on every
    seed.
27. **The projection control is replaced** by a TRIAD control, a correction from the full
    attitude towards gravity and heading 0. It drags a 40°-panned front flip's heading by
    over 10° against the 0.01° bound of `tilt_only_never_turns_the_heading`.
28. **New cases**: a clipped spin (the re-level, item 18, with "recovery off" as its
    control), a sloped acceleration that must not re-level, the refit leaving the vertical
    out (its control the ridge solve), the refit iterating to the bias (control one
    round), the refit counting covered time, a quantised gyro, and the trust report.
    `a_level_turn_keeps_its_whole_angle` runs on a noiseless IMU (0.01° holds with margin
    there; with the X5's noise 11 of 41 seeds failed it).
29. **The synth round trip** (rates integrate back within 1e-6 rad over 10 s) holds at
    10 kHz on every case and at 1 kHz only on the gentle ones: at 1 kHz the integrator's
    own trapezoid lag is 4.9e-6 (front flip), 7.7e-6 (barrel roll) and 1.9e-5 rad (toss),
    and the error falls 80 to 120× from 1 to 10 kHz, as Δt² predicts.
30. **The table's details**: the bias-only case's bias is 0.5 °/s on each axis, (0.5,
    −0.5, 0.5), a magnitude of 0.87 °/s; the walk carries the still case's bias (0.13,
    −0.02, 0.06) °/s and has no still span. The cases' timings (a flip every 5 s from 2 s
    in, the toss's 0.6 s at 0 g, the car's 135° of heading) are in synth's docs.

**Section 7, the modes**

31. **The sign of the heading (7.2).** `h_ω = −∫ (C ω_r) · Y dt`, the rate about the
    world's down axis, which is sphere's yaw sense (`Ypr` turns yaw about −Y). The plan's
    `+∫` turned Follow against the pan: a level camera panning at 1 rad/s was left 2.28
    rad off after 2 s, and the pull would have fought the integral. The test
    `level_pan_heading_is_its_yaw` pins the sign. 7.2 is corrected.
32. **The start heading (7.2)** is the facing heading wherever `|f_h|² > 0.25`, upright or
    not, and the levelled heading only for a lens within 30° of vertical: levelling by the
    shortest arc near inverted turned ±0.5° of pitch noise into facing or facing + 180°,
    so an inverted mount showed the scene behind the lens.
33. **The pull is faster for a large gap (7.2).** `dh/dt = (w/τ)(1 + (e/E)²) e` with
    τ = 4 s and E = 10° (`PULL_GAP`), stepped exactly (Bernoulli). Small gaps still close
    as `exp(−t/4 s)`. On real data the gap is no slow drift: after take 009's flips `h`
    sat 40° to 59° from the facing heading for about 5 s. At full pull weight its p95 is
    now 13.3° (40.3° with the linear pull). Lock uses `h` only at its reference time.
34. **The heading offset and Lock's reference (7.1).** The offset turns the display about
    its own up after the mode, `S = R_y(offset) · S_mode` (Lock's `R_y(−(h₀ + offset))`);
    Off ignores it and the max correction does not cap it. Settings out of range and Lock
    at a non-finite reference time give Off and fail a debug assertion (before, a NaN
    reference silently held the first heading); a frame at a non-finite time gets S = I.
    `Mode::default()` is Off; the schema (M4.7) may choose otherwise.
35. **Free's Karcher mean is iterated (7.3)** to a step under 1e-10 rad (at most 32
    steps), not one step plus a second past a threshold: one step is 0.9° off at a 90°
    spread, and switching the step count on a threshold makes T jump.
36. **Free's wide windows (7.3).** A mean of logs is not well posed when the window spans
    more than about 360° about a changing axis, which the plan's own settings reach (a
    0.3 rad/s pan at σ = 10 s spans ±510°; T jumped 91° and 168° between frames). Each
    sample also carries its integrated world-rate path `X = ∫ω dt`; Gauss–Newton starts
    from `exp(X̂ − X) · C` and a sample enters by its exact log within 90° of the mean, by
    its path offset past 135°, and a smoothstep between. Where the window's path spreads
    across two axes (`√(λ₁λ₂)` of its weighted covariance over (30°)², `CROSS_SPREAD`),
    σ is narrowed per frame by `30° / (λ₁λ₂)^¼` and the narrowed σ smoothed by the same
    Gaussian; a turn about one axis is never narrowed. Without it, take 009 at σ = 10 s
    turned faster than the camera (10.9° a frame, changing 3.1° a frame, against the
    camera's 9.4° and 4.4°); with it, 4.6° and 0.69°. σ = 1 s is unchanged.
37. **Edges and kernel (7.3).** "By reflection" is a point reflection through the end
    value (`2 h₀ − h_m`; `C₀ C_m⁻¹ C₀`), so a steady pan stays itself to the clip's ends;
    each pass mirrors the whole clip and the result is trimmed to the reach (up to 8 clip
    lengths), and a clip shorter than 3σ/8 is smoothed to its chord. Frames at the same
    time are smoothed once. Before this a repeated end frame, or two frames 1e-7 s apart
    at σ = 10 s, grew the arrays until memory ran out. The kernel is the Gaussian over
    ±3σ lowered by `exp(−4.5)` (1.1 % of its peak), so a frame enters and leaves the window
    with weight 0 and T has no step there.
38. **The cost (7.3)** is not "tens of ms". `stabilize()`'s Free on take 009 (1907 frames,
    one thread, release): 0.12 s at σ = 1, 0.15 s at σ = 3, 0.11 s at σ = 10 (0.7 s at
    σ = 10 before windows over 256 frames, `MAX_WINDOW_SAMPLES`, were averaged in blocks).
    That is about 1.2 s per 10 minutes at 30 fps and 4 s at 120 fps. `StabilizedTrack`
    (item 5) with up to 8 threads, a 10-minute wobbling pan at 120 fps on 4 threads:
    Follow at σ = 10 s 0.06 s (3.1 s computed at every frame), Free 0.6 s at σ = 1 and
    1.0 s at σ = 10 (5.6 s and 5.1 s before); every mode under 0.4 s at 30 fps. There is no progress or
    cancellation hook: the app must build the track off the UI thread and rebuild it only
    when the settings change (M4.9).
39. **Rung 1's bounds (7.4) as built.** Exact IMU, Lock: 0.05° holds on the six cases
    without sustained acceleration (measured at most 0.002°); the car turn and
    merry-go-round carry fusion's tilt residual and are held to 0.25° (0.10°, 0.18°); the
    walk to 0.12° (0.085°; it was 1.5° before item 23's refit). X5 IMU, Lock: 1° (2° for
    toss and merry-go-round) on the seven cases with a still span or no net vertical bias
    (at most 0.22°); the walk and bias-only have no still span, so the bias about the
    vertical is unobservable (6.3) and Lock keeps it as a heading drift: their displayed
    up is held to 1° and the drift pinned at 9° and 31° (measured 7.5° and 29.6° over
    60 s). Follow level: 0.5° everywhere but the X5 walk, held to 1.0° (0.51°, fusion's own
    walk error). Follow's third difference of the displayed heading: at most 0.05 rad/s³
    on the flips (measured 3e-4; heading from the forward vector, the control, 2.5); the
    X5 walk shows 0.21 rad/s³ through the kernel's edge and is not bounded. Follow's true
    heading on the walk: 0.0036°.
40. **Rung 2's floor (7.4)** is the resampler's own loss with an exact S, 72.5 dB at worst,
    on a smooth scene (a sinusoidal checker of 72° period and Gaussian great-circle bands;
    hard edges alias at 1.4° a pixel). On it 40 dB is about a 1.5° view error, so rung 2
    is far looser than rung 1.
41. **New Tier 1 tests (7.4)**: Free through flips about alternating axes at σ 3 and 10
    turns at most 0.6× the camera's step and 0.25× its change of step (measured 0.49 and
    0.18; without the narrowing 1.09× to 1.23× and 1.2× to 3.5×); repeated frames finish;
    the track against `stabilize()` over the whole clip within 0.01°. The property test
    `free_is_continuous` runs at most 10,000 cases whatever `PROPTEST_CASES` says (it took
    173 s alone at 100,000) and also asserts that from σ = 1 s the shown change of step is
    at most 0.6× the camera's. *(2026-12-02, M4 hotfix)* That bound was wrong for the
    exact Karcher mean itself: M3's gate shrank a failure to a pan over a turn with no
    wobble (a cone; `free_is_continuous_on_a_coning_pan`), 1.5× the camera's at σ = 9 s.
    A pan `p` over a steady turn is a cone, and the weighted Karcher mean is the same under
    a fixed rotation on either side, so the mean carries the cone only as a fixed offset:
    smoothing cannot reduce its kink, which can reach `|p| |turn| h²` for frames `h`
    apart, up to `1 / sin θ` of the camera's (θ the turn's angle from the vertical). The
    bound is now 0.6 of the camera's (the wobble), plus `|p| |turn| h²`, plus the largest
    product of `S`'s and `C`'s turns per frame (the offset's drift where a window runs
    past an end), plus 1e-3 rad: an envelope measured, not proven, at most 0.30 of it
    over 10,000 cases with wobble and 0.46 with none (`free_continuity_margins`).
    Free is unchanged: it matches the exact mean's change of step to 0.3 % at σ = 1 s.
42. **Tier 2c on Pat's takes** (new, `crates/motion/tests/tier2_samples.rs`; motion gains
    camera and sphere as dev-dependencies only): take 008's bias (item 4); the horizon in
    Lock and Follow against gravity measured independently, the accelerometer averaged
    over 30 ms at quiet frames and turned into the display, because `S C⁻¹ Y = Y` by
    construction makes a check through S vacuous (008 p95 0.04°, 010 p50 0.65°, 009 p50
    5.9° on only 29 quiet frames; a gyro-only Lock with the bias left in leans 2.7°);
    take 009's heading-to-facing gap (item 33); Free on take 009 (item 36).

**Section 8, Sync**

43. **φ_vis's direction (8.2)** is defined: `d_{n+1} = exp(φ_vis) · d_n` in the rig frame,
    so the picture turns against the rig, `exp(φ_vis) = C_{n+1}⁻¹ C_n = exp(−M φ_gyro)`,
    and Kabsch fits M between {−φ_gyro} and {φ_vis}. With φ_vis flipped Sync refuses (a
    residual over 1°, even with the mount refitted).
44. **The video clock (8.2).** With exposure stamps (`E[i0 + n]`) δ replaces δ_cam and the
    search is centred on the model's δ_cam; with pts, `SyncParams::centre_s` must be set
    to the pts-to-IMU offset guess (32.75 s on the X5), or the ±1 s search cannot find it
    and Sync refuses. `sync()` integrates the gyro with `SyncParams::bias` (default 0);
    callers pass fusion's.
45. **The fine fit (8.2)** scans ±2 frames at 1 ms, then runs golden section on ±1 ms
    around the scan's best to a 0.1 ms bracket (golden section alone assumes one minimum
    over the whole ±2 frames, which nothing guarantees). With the mount fitted, Kabsch's
    least squares is trimmed: keep pairs within max(3 × median, 0.3°) of the fit, refit,
    at most 6 rounds (5 % of fooled pairs had moved M 2° while the median residual stayed
    0.13°). Pairs whose shifted interval touches an IMU gap are left out.
46. **Refusals added (8.2)**: no correlation (best coarse correlation under 0.5), the mount
    undetermined (fitted, with Horn's eigengap under 0.02: the motion was about one axis),
    a bad pair (times not increasing, values not finite) and bad parameters
    (`SyncParams::check`: at least 3 pairs, at most 1e6 scan steps a side). The visual
    estimator refuses an ill-conditioned Gauss–Newton matrix (untextured, eigenvalue ratio
    under 1e-6) and a turn past 45°. It smooths both frames with a σ = 1 px binomial
    (worst 0.087° against 0.093° without), masks pixels clipped at either end (≤ 5/255 or
    ≥ 250/255), and marks the bottom 15 % mask at full size before smoothing.
47. **The noise models of 8.3's Tier 1**: "JPEG-like noise" is 1 % Gaussian sensor noise
    followed by a JPEG round trip of the luma at quality 75 (worst 0.087° against 0.15°;
    an ad-hoc block model 4.5× stronger gives 0.22°). "0.1° on each visual rotation" is
    Gaussian σ 0.1° per axis, on a trajectory with a 2°, about 3 Hz hand shake; the worst δ
    error over seeds 10 to 39 is 0.83 ms against 1 ms, a thin margin.
48. **8.3's Tier 2c rerun is deferred to M4.8.** It needs equirect frames from takes 009
    and 010, which only `spherecut frame` makes (FFmpeg's decode and the stitch), and
    motion links neither (D100). It moves to the cli crate's Tier 2c tests when M4.8 joins
    motion to the frames; the slice table says so. Until then Sync is checked on synthetic
    pairs only.

**Section 9, ambiX**

49. **Per-sample slerp, not a matrix crossfade.** Sample i of an n-sample block is turned
    by `P · slerp(S_start, S_end, i/n) · Pᵀ`, with S_start at the block's first sample and
    S_end at the next block's. A linear crossfade of two rotation matrices is not a
    rotation and shrinks the field by `1 − cos(θ/2)` mid-block (9.5e-4 for a 5° step);
    the slerp keeps X² + Y² + Z² to f32 rounding (property test at 1e-6 relative), so the
    1/60 s block limit is gone. `rotate_block` normalises S rather than asserting it (a
    zero or NaN S turns nothing), takes interleaved ACN frames, and the mixer asks
    `StabilizedTrack::at` at each block edge. A second control beside the mirrored P,
    `Pᵀ S P` (the map applied the wrong way round), must fail too.

**Section 10, the camera crate**

50. `frame_times`' two refusals (no field 24; field 24 equal to no exposure stamp) are a
    `FrameClockError` in imu.rs, since `CameraError` has no fitting variant and error.rs
    was outside the slice. `parse_imu` passes float-form values through unchecked and does
    not check stamp order; motion's `ImuSeries` does. Take 009's spread test (item 2) is
    in camera's Tier 2c file, as 10 lists. `spherecut-motion` is built at opt-level 2 in
    dev, as camera and sphere are.

### Amendment 2 (2026-12-01, the visual rotation on Pat's frames, branch `m4/vis`)

On 50 consecutive-frame pairs of take 009 (frames rendered by `spherecut frame`), the
visual rotation of 8.2 measured 0.79 of the turn SIFT measured (median, 512 × 256),
0.43° from it, and Sync refused (median residual 0.49°, δ +9.3 ms at 256 × 128). Every
number below is from those pairs and take 010's 25, against SIFT and against the gyro
itself (`−M φ_gyro` at δ_cam = −1.5 ms with D107's mount); the method is in
`motion::visual`'s docs and `crates/motion/tests/tier2_visual.rs` reruns it.

51. **Robust weights (8.2).** The cause was content fixed in the rig above the 15 % mask:
    the mount around the lenses, Pat's hands, face and body, which least squares weighs
    against the scene and settles between the scene's turn and none. Proved by: least
    squares started from SIFT's answer returns to the same 0.79 (the cost's minimum, not
    the solver); the residual maps at SIFT's turn are bright only on those regions;
    brightness between frames changes 0.5 %; masking the bottom 32 % instead of 15 % takes
    the ratio to 0.98. After least squares converges at each level, Gauss-Newton runs on
    with Tukey's biweight on each residual (c = 4.685 σ, σ = 1.4826 MAD, at least 1/255),
    in two rounds of σ; a pixel of weight 0 is not counted as aligned (`pixels`, the 5 %
    minimum). The robust steps converge only linearly (each about 0.9 of the last), so
    they stop under 1e-6 rad, not least squares' 1e-9 (item 53). Against SIFT at 512 × 256: take 009 0.084°, ratio 1.007; take 010
    0.180°, 0.985; all 75 pairs 0.094°, 1.000 (256 × 128: 0.110°, 0.182°, 0.119°; ratios
    1.007, 0.918, 0.999). Against the gyro: 0.056° on 009 (SIFT itself 0.102°), 0.104° on
    010 (SIFT 0.266°), so SIFT is the noisier reference on 010.
52. **A band of latitude (8.2).** The template takes only rows within 45° of the rig's
    horizon. The rolling shutter puts each row on its own time, and the δ that fits the
    gyro moved with the pixels aligned: −7 ms above 45° alone, −4 ms from 10° to 45°,
    about −1 ms within ±30° or ±45°, −0.7 ms from SIFT's features. Over the whole sphere
    (its lower part rejected as rig-fixed) Sync on 009 found −4.0 ms (D107's mount) and
    −2.8 ms (fitted); with the band, −1.22 ms and −2.32 ms (residual 0.056° and 0.047°,
    the fitted mount 0.68° from D107's), within 3.4's ±2 ms. Robust weights alone, without
    the band, gave −4.0 ms with D107's mount, outside ±2 ms: the band was chosen for the
    δ bound and is a design decision beyond 8.2 (D105's addendum). The rows below the
    horizon (−45° to −10°) alone fit +6.0 ms (residual 0.39°, mostly rig-fixed content),
    the other side of the same slope. What the band costs: above 45° alone has the lowest
    residual against the gyro (0.043°, at −7 ms); against SIFT take 010 is 0.180° with the
    band and 0.161° without, all 75 pairs 0.094° and 0.117°. It assumes the frame's stamp
    is the horizon rows' time, an X5 calibration (`MAX_LATITUDE`'s docs); a per-row time
    in Sync (a rolling-shutter model) would let all latitudes count and is the better
    long-term fix, not in M4. The Tier 1 worst cases are 0.100° noisy (was 0.087°, bound
    0.15°) and 0.0034° clean (was 0.0021°, bound 0.05°).
53. **Working size: 512 × 256 for Sync**, not 8.2's 256 × 128: against the gyro 0.056°
    and 0.104° (009, 010) against 0.063° and 0.175°. **Cost**: on the 75 pairs, release,
    one core, the median time a pair is 0.32 s at 512 × 256 and 0.064 s at 256 × 128,
    against 0.12 s and 0.023 s for 8.2's least squares alone (2.7 and 2.8 times; full-size
    steps 12 to 93 against 4 to 23). With the robust rounds held to 1e-9 rad it was 0.52 s
    and 0.125 s (4.4 and 5.4 times), with 13 of 75 pairs at 512 stopped at the 40-step cap
    on steps of 1e-6 to 1e-8 rad; 1e-6 rad gives the same medians to 0.001°. `converged`
    is false now on 3 of 010's first 25 pairs (none of 009's): their robust cost has no
    clear minimum (hands over the lenses), still moving 3e-5 rad a step at the cap, two of
    them 0.96° and 0.49° from SIFT.
54. **Sync on take 010.** Its first 25 pairs have 19 that turn over 1° (Sync needs 20), so
    Sync refuses them. With 15 allowed, δ is −3.2 ms (D107's mount, 0.26 ms inside ±2 ms)
    and −1.1 ms (fitted), but the fitted mount is 1.17° off, **outside 8.3's 1° bound**,
    and the visual turn measures 0.967 of the gyro's, just outside 0.97 to 1.03. So 35
    more pairs of 010 were rendered (60 in all, 36 usable): Sync then finds −3.44 ms
    (D107's mount, residual 0.101°) and −3.26 ms (fitted, the mount 0.76° off, residual
    0.098°), within both bounds, though δ with D107's mount is only 0.06 ms inside ±2 ms.
    010 sits at the bound's edge: with hands over the lenses its δ runs 2 ms earlier than
    009's, the band's −1.2 ms. Against SIFT the 60 pairs are 0.160°, ratio 0.981. At 256 × 128 (16 usable) the coarse correlation peaks at +102 ms (r 0.84): with
    few pairs spread over the take, `|φ|/Δt` changes slowly from pair to pair and the
    peak is broad, so the ±2 frames of the fine scan miss δ; the median residual's own
    minimum is at −2 ms. Not fixed: it needs fewer pairs than Sync accepts. A clip's
    consecutive pairs (hundreds) do not have it.
55. **Tier 2c** (`crates/motion/tests/tier2_visual.rs`, ignored; `SPHERECUT_M4_PAIRS`
    names a directory of `sel<tag>.txt`, `luma512/` and SIFT's `sift-pairs.json`, its
    docs say how to make one): the bounds of items 51 and 52 (all pairs ≤ 0.15°, 009 ≤
    0.15°, each take's ratio 0.97 to 1.03, every pair of 009 converged; Sync on 009 and on
    010's 60 pairs within 2 ms and 1°). This is 8.3's Tier 2c rerun ahead of M4.8 (item 48), on
    pre-rendered frames.

### Amendment 3 (2026-12-01, M4.7 and M4.8's integration, branch `m4/int`)

M4.7 and M4.8 were designed together against main 63d6c3e and M3.11's branch (the
integration design, kept outside the tree, revised after a review of 16
findings), then built as workflow units on `m4/int`: T1 (the M3-free types), 7A, 8A and 8B
before M3.11 merged, then M3.11's branch (56ee6f1) merged in, T2 (the types after M3.11),
7C and 7B, then unit 8C (the export, the CLI, the agents' renderers, `export::visual` and
the Sync rerun: 148a530, 4dbae30, 8d963c9, a83078c, 31fecf8, bf80301 and its fix round
0757565), which items 69 to 72 record. Items 56 to 63 replace or add to section 11's M4.7 and M4.8 rows and sections 4 and
8.3 where they say otherwise. (The integration design called this "amendment 2"; amendment
2 is the visual rotation's, above, so its references to "amendment 2" mean this one.)

56. **One joiner, `spherecut_media::motion` (D108).** D100 left the join of camera and
    motion to "whoever uses both"; it lives once in media, which already reads camera's
    trailer and is a dependency of every surface. media gains `spherecut-motion` as a
    dependency. `read` (camera's readers in order, the model's measured mount, one
    `ClipMotion::analyse`), `cached` and `stabilizer_for` (LRUs of four, keyed by the
    canonical path, the fingerprint, the video stream and the block, no lock held while
    reading, no error cached), `Stabilizer` (`at_clip`, `frames_outside`, `info`),
    `imu_present` (the trailer's index and the metadata only) and, with the field,
    `stabilizer(&Media)`. An unmeasured camera model is refused (`UnmeasuredModel`): Sync
    could fit a mount, but the block has no place to store one; a `mount` in the block is M9
    or later.
57. **`S` in the uniform's `rot`, as `S⁻¹ · q` (D109).** `ViewParams::turned` and
    `FrameViews::turned`; the WGSL, the uniform's layout and every caller's signature
    unchanged; Off never turns, and `turned(I)` is the view bit for bit. Section 11's "`S(t)`
    in the view uniform" is met this way, not by a new matrix in `View`. Measured (8B):
    `turned_views_sample_the_rig_at_s_inverse` is 2.0e-3 off against a 4e-3 bound (controls
    `s` for `s⁻¹` 0.27 and `q · S⁻¹` 0.19); the GPU rung on lavapipe holds Lock to frame 0
    through the front flip and the walk at 53.8 / 53.1 dB equirect (floor 53.8 / 54.4), the
    same at an output turned 90° in yaw (control `q · S⁻¹` 16.0 / 17.6 dB), and 47.8 dB
    through `fs_rig` (floor 47.8); its controls (`S⁻¹`, Off) are 15 to 17.6 dB. 13 frames a
    case, 1.55 to 1.69 s of its 2.0 s share.
58. **One `S` per shown source frame, at its exposure time.** The export, `frame`, agents
    and the viewer look `S` up at the clip time of the source frame actually shown, never
    the output frame's plan time, and every motion-blur sub-view of the frame shares it (at
    280 °/s an output-time lookup is off by up to 4.7° at 60 fps output from 30 fps). Under
    the export's `late`, a pair's `S` is the held pair's time, as its gains are (one `rot`
    turns both lenses). Render holds the sharing (`blurred_sub_views_share_the_shown_
    frames_s`); the surfaces are 8C's.
59. **Schema 4 (D110)** adds each media's `stabilize` block and `set_stabilize` (Edit op
    25). No remaining M3 slice plans a schema, so M4.7 took 4 and the M3 thread was asked to
    take 5 if M3.12 or M3.19 needs one. **The schema waited for M3.11**, against item 6 of
    the design's first draft: the field breaks every full `Media { .. }` literal, eleven
    outside core in ten files when designed, four of them files M3.11 rewrote, so the field,
    schema 4, the fixtures and every literal went in one commit (T2) after M3.11's branch
    was merged in; the compiler's list there was authoritative and included M3.11's new
    sites. `schema4.spherecut` is the blessed fixture (the camera media at Lock, every field
    non-default; the other at Off) and `schema3.spherecut` is frozen beside 1 and 2 (D47).
60. **`reference_s`**, new against section 11's list: 7.1 takes Lock's heading "at the
    clip's reference time", which nothing defined. It is a field in clip time (default 0,
    the first frame), stable under trims, mapped through the clock (8A's test: the raw
    reference is 18° off).
61. **`set_stabilize` for agents (D110)**: partial input merged onto the media's block
    server-side and recorded whole, merged onto the block **the call's earlier edits
    leave** (edit's `run` expands each edit on a scratch copy with the earlier ones applied;
    merged against the loaded project, a second `set_stabilize` in one call would undo the
    first), and the warning `no_imu` from the trailer's index alone, once a call for each
    media, never by analysing inside `edit` (D72).
62. **The clock is the master's, always (D108).** An LRV's record 4 is its master's, while
    its video runs at 29.97 with half or a quarter of a 59.94 or 119.88 master's frames; so
    `ClipClock` maps clip time to the master's frame by the master's rate, measured from
    record 4's stamp spacing, never by the opened file's own index. Field 98's item 5 is not
    used (on an LRV it is the LRV's own count). Clip time 0 is the first frame shown, and
    record 4's `i0` the first coded frame: unmeasured on a camera file with a lead-in
    (`MotionReport::lead_in_assumed` when the tables can't be read); Tier 2c
    (`media/tests/tier2_motion.rs`) asserts `first_shown = 0` on Pat's masters.
63. **M4 stabilises dual-fisheye camera sources only.** An equirect or EAC media's frame is
    not known to be the rig's (another tool's stitch, or levelled already), so `validate`
    refuses a mode other than Off on one, and `frame --stabilize` conflicts with
    `--equirect` (8C). 7A holds `smoothing_s` and `max_correction_deg` equal to motion's
    `Settings::check` at each edge and one ULP past; `heading_offset_deg`'s ±180 is inside
    motion's finite; `reference_s` and `sync_offset_ms` are core's own.
64. **`visual_pairs` lives in export** (`spherecut_export::visual`, D108), which app, agent
    and cli all reach; the app has no dependency on agent, so M4.9's Sync job could not call
    `agent::still`. export gains `spherecut-motion` (T2). The body is 8C's (a `todo!()`
    stub until then); 9A calls it.
65. **Synth's IMU follows its rig.** `ACCEL_AT_REST` was 1 g on body +Z, which D107's mount
    reads as the rig's right; it is now body −X, an upright X5's reading. `Records::follow`
    writes record 3 from a `lens::Motion` (gyro `M⁻¹ C⁻¹ ω`, accel `M⁻¹ C⁻¹ Y`) with fields
    28 (1.6 ms) and 29, and `write_insv` applies it when the rig turns, so M3.11's
    `moving_spec` carries a turning IMU. synth takes camera as a dependency for the mount.
66. **Section 11's rows.** M4.8's "playback" is the viewer's lookup, which is the app's
    (the playback crate draws nothing), so it moves to M4.9 with the Stabilize pane; M4.8
    takes the agents' project renderers (look, compare, check, render) instead, which share
    `ops::sequence`'s `Renderer` with `frame --project`. M4.7's list gains `reference_s`.
67. **M4.9's shapes** (for T3): `analyze kind: "telemetry"` gives the IMU's report, buckets
    of rate, |a|, freefall, high g and trust, and events (freefall, high g, fast turn) at
    look's exact clip times; probe's camera report gains `imu` from the trailer's index and
    two 20-byte reads, not from `imu_span`. ambiX in a 360 export turns by `O⁻¹ · S(t)`,
    decoded and encoded again when it turns, which retires `ambix_not_turned`.
68. **The order** (replacing section 11's "M4.7 onward start after the M3 thread says its
    schema and render changes are merged", with the orchestrator's yes): T1, 7A beside 8A,
    then 8B, before M3.11 merged (none touches a file M3.11 changes); after M3.11, T2, 7C
    beside 8C, 7B beside 8C, then M4.7 and M4.8's docs, check and merge; T3, 9A and 9B
(M4.9) after, ideally after M3.13 and M3.14; M4.10 on odin after M3.17's runs. 69. **What 8C
    built** (M4.8's surfaces). The export turns its views by the shown frame's `S` (item
    58), also under `late`, and warns `not_stabilized` for each refusal and for
    `frames_outside() > 0`, rendering as at Off; one module, `spherecut_export::stabilize`
    (`applied`, `not_stabilized`, `outside`, `outside_why`), serves the export, `frame
    --project`, `render` and agents' `Renderer`. `frame --stabilize off|lock|follow|free`
    with `--smoothing`, `--heading-offset`, `--lock-at` and `--sync-offset` (`no_imu` on a
    file without motion, a usage error with `--project`, and with `--equirect`, `--stream`
    or `--lens` but at off; off takes none of the four tuning flags); `frame --project` and
    `render` from the project's block; agents' `Renderer` turning at the decoded frame's
    time; `visual_pairs`, whose times are the file's clock before the block's offset (D108:
    a Sync fitting `sync_offset_ms` centres on 0; one reading 3.4's δ subtracts δ_cam, as
    `tier2_sync` does). Measured (export at 384² twins after the fix round): Lock of the
    moving twin holds frame 0 at 44.71 dB worst (Off 28.26); at an output orientation of 90°
    yaw and 45° pitch 45.66 dB (`q · S⁻¹` 36.24; a pure yaw would commute with the twin's
    yaw `S`); 17 output frames at 60 fps of a 29.97 file bit-exact per shown frame; `late`
    takes the held pair's `S`; no IMU warns and gives Off's bytes; frames outside the span
    (offset 3e6 ms, 50 minutes) warn "media 1 is not stabilised: the frames fall outside the
    IMU's span (11 of 11): Sync it" (11, record 4's items, a few past the master's last
    frame); `visual_pairs` gives 0.985° to 1.007° on a 1° a frame rig, its axis within 1.92°
    of up (bound 2°). `frame` at Lock 39.57 dB against 24.21 at Off; `frame --project`
    against `render`'s frame 55.26 dB, SSIM 0.99867 (Off 27.38); agents' `look` of a locked
    project 43.55 dB against 26.07. **An Off export is M3's byte for byte**: SHA-256
    6826b7f6d0c4… pinned at 8C's base, from a schema 3 file and a schema 4 one alike, in one
    process and across three (draft, software encoder). Each test has its `must_fail`
    control. Left open: odin's three rows (`stabilized_lock_holds_frame_0_on_radv`,
    `stabilized_export_matches_preview`, `bench_export_4k30_from_insv_locked`) are ignored
    `todo!()` stubs whose bodies M4.10, or a unit before it, writes, their doc comments
    giving the bounds and controls. [Their bodies now exist, with app's two
    (`stabilize::gui_smoke_stitched_lock_8k30` and `_follow_8k30`), written before M4.10's
    odin run so that it measures them; each prints its figures and has its `must_fail`
    controls.]
70. **Tier 2c Sync rerun** (`cli/tests/tier2_sync.rs`, ignored, `SPHERECUT_SAMPLES`; 255 s):
    6 s windows, the one starting on a half second with the most frames the gyro turns 1° to
    15°; 256 × 128 equirect luma at Off on the CPU reference; pair times shifted by −δ_cam
    and Sync centred on δ_cam, so δ is 3.4's. Take 009 (6 s from 9.5 s, 179 pairs) passes:
    δ −2.162 ms with D107's mount (r 0.988, residual 0.179°), −1.913 ms fitted with the mount
    0.951° from D107's; its controls refuse (the pairs deranged: 2.169° residual at −137 ms;
    φ negated: 10.792° at 50.4 ms). **Take 010 fails the δ gate** (6 s from 19.5 s, 109 of 180
    pairs usable): −3.884 ms with D107's mount (r 0.553, residual 0.260°), 0.28 ms outside
    ±2 ms, and −6.412 ms fitted with the mount 1.494° off (inside the design's 3°, outside
    8.3's 1°). Item 54 had already put 010 at the bound's edge (−3.44 ms on 60 pairs, hands
    over the lenses); this take turns slowly, so only 126 frames of its best window turn 1°
    to 15°. **Settled by the orchestrator, for Pat to overrule** (Pat's card on 010's gate
    open): the test (`samples_sync_finds_delta_and_mount_on_009_and_measures_010`) gates 009
    only and measures and prints 010, with a comment saying why: δ −3.884 ms at D107's mount
    (r 0.553, 0.28 ms outside ±2 ms), −6.412 ms fitted with the mount 1.494° off; 010's
    controls are still asserted, and refuse (shuffled: r 0.29, under 0.5; φ negated: 4.135°
    at 58.2 ms). It passes, 264 s. Left open: whether the mount bound is design 4.7's 3° or
    8.3's 1° (the test holds 3°).
71. **Tier 1 time** (budget section 7: export e2e 5 s, CLI and agent 4 s): after the fix
    round's smaller twins (384², 5 frames at 360, 2 without IMU; the CLI and agent files 8
    frames), the export suite runs 7.9 to 8.4 s in parallel (it was 17.7 s);
    `frame_project_and_render_agree_under_lock` 6.1 s alone (`frame --project` refuses
    `--size`, so render can't run as a draft), `frame_stabilize_lock_prints_its_object`
    2.6 s, `frame_stabilize_on_a_file_without_imu_is_no_imu` 1.5 s, agents'
    `look_of_a_locked_project_is_stabilised` 2.4 s. Over budget, so they run before merges:
    Pat chose this on 2026-12-02, as for M3.6 and M3.11 (as M3.11's amendment 13 did), they
    are `check --merge`'s heavy set's `Stabilize` lines (`xtask/src/heavy.rs`), by name:
    export's `stabilize` but `sha256_is_fips_180_4s`, which stays in Tier 1 (render has a
    Tier 1 `stabilize` binary, so the export's can't be left out whole), cli's two
    `frame --stabilize` tests and the render-agree test, and agents' locked `look`. Alone
    after the move: 8.24 s, 2.81 s, 5.74 s and 2.05 s.
72. **What differs from the design.** The `stabilize` key is **left out** of frame's and
    render's JSON at Off and wherever `S` isn't applied (`skip_serializing_if`), not
    `"stabilize": null` as design 4.3 has it, so M3's documents are byte for byte unchanged;
    `cli-json.md` says absent. frame's object is `FrameStabilize` (with `s_deg` and a
    number `imu_time_s`), render's `StabilizeInfo` (no `s_deg`, `imu_time_s` null). Agents'
    `look` test compares a Lock look at frame 6 with an Off look at frame 0 of the same project, not with `frame
    --project` (agent's tests can't run the CLI). The hold tests draw synth's `SeamLines`
    (flat) and `Seam` (360) patterns, since `Grid`'s marker moves frame to frame. Controls go
    through additive `ExportFault` hooks (`stab_at_output`, `stab_at_shown`,
    `stab_after_view`, `stab_forced`, `stab_log`). A pair whose frame rate FFmpeg can't give
    is `no_imu`, not a guessed 30 fps clock. **For the merge with M3.13** (`origin/m3/tune`),
    edits outside 8C's files or not additive in M3's code: cli's `Cmd::Frame(Box<FrameArgs>)`
    (clippy's `large_enum_variant`), cli's `spherecut-motion` dev-dependency and
    `Cargo.lock`, `RenderResult.stabilize` boxed, and the export render loop's `p.shown(…)`
    moved above the frame's match in `pipeline.rs` (the shown time is needed before the
    views turn, and `shown` can't be called twice).

### Amendment 4 (2026-12-01, M4.9's build, branch `m4/app`)

M4.9 was built by workflow units on `m4/app`, cut from `m4/int` at 7f6b438 (M4.7 and M4.8
on M3.11's branch; none of it on main yet): T3, the types (3eca001, its fix round
35c4d16), then 9B (telemetry, probe's `imu`, ambiX turned: ea0aaf5, fix round 1e7b6a8) and
9A (the viewer's `S`, the Stabilize pane, Sync: 85c0887, fix round a5a6777), each with one
reviewer, then the docs and check (9C). M3.13 and M3.14 had not merged, so the two
routing tests that wait for them stay ignored stubs (item 79). Items 73 to 80 replace or
add to section 11's M4.9 row and amendment 3 item 67 where they say otherwise; D111 and
D112 record the decisions.

73. **The viewer turns by `S` at the presented pair's time.** `AppState.stab`
    (`StabState`) holds the clip's motion, the `Stabilizer` shown, the job making the next
    and what it was asked for; `stab_tick` starts one job at a time
    (`media::motion::stabilizer_for` off the UI thread) when the open media's block, or
    the pane's preview, changes, and the viewer shows the last `Stabilizer` meanwhile. The
    stitched draw and the overview are turned at the presented pair's `frames[0].time`
    (D67: one time a pair), not the playhead's, so a frame behind the playhead keeps its
    own `S` (the test's control: `S` at the playhead). Frames outside the IMU's span are
    shown as at Off, with `outside_why`'s words. A failure is a `NoticeKind::Motion` notice
    in `not_stabilized`'s words, taken down by any result at Off; Sync's refusal is a
    notice of its own (`NoticeKind::Sync`), which no stabiliser job takes down. At Off the
    motion is read only once the pane has been seen (the telemetry strip needs it), and a
    hidden pane stops those reads. Picking stays in the display frame;
    `AppState::rig_view` (viewer.rs) is the one helper a rig-space pick maps through.
74. **Where 9A's code went, against the design.** `stab_tick` is in `stabilize.rs`, not
    `reframe.rs` (design 5.1), and is called from `tick` with one line in app.rs; the
    never-blocks case is in a new `app/tests/never_blocks_stabilize.rs`, not M3.11's
    `never_blocks_camera.rs`; `StabState.wanted` is `Option<Wanted>` (media, path, block),
    not `Option<Stabilize>`, since the job needs the file and the media's id; the window
    tests are in a new `app/tests/stabilize.rs`. All four keep M4.9 out of the files M3.13
    changes (item 79). Old saved layouts needed no code: `with_every_pane` puts Stabilize
    after Stitch in Curves' tabs (`an_old_layout_gains_the_pane`, through eframe's storage).
75. **The Stabilize pane** (design 5.2): the mode (one edit "Stabilize: Lock" and so on),
    Smoothing, Heading offset and Max correction as one `Gesture` each, previewed through
    `Doc.stabilize_preview` while dragged and one step on let-go (the test's drag previewed
    2.7, 3.8, 5.0 and 6.1 s and stored 6.1), Lock here (`reference_s` to the playhead), Sync
    with Cancel and Reset, a status line and the telemetry strip (rate, |a| with the 0.5 g
    and 1.5 g lines, trust, freefall and high-g spans, the playhead; per-column min and max
    made in the job; a click seeks). Off stays on while the stored block isn't Off, also
    when the motion can't be read, so a file without an IMU stored at Lock goes back to
    Off in one step. A media that isn't a camera's pair has its controls off with
    `validate`'s words (amendment 3 item 63).
76. **Sync in the app** (design 5.3): its own job reading frames through
    `export::visual::visual_pairs` a second at a time (`SYNC_CHUNK_S`), standing aside while
    the viewer plays (at most 1 s without a UI pass), 10 s around the playhead widening to
    the clip, then `motion::sync` with the file's mount: one edit "Sync" or a notice in
    `SyncRefusal`'s words; an end for a file other than the one it started on is dropped.
    For a pts clock the search is centred at the IMU's first sample less the first frame's
    time. Measured on a swinging synth rig whose IMU is written 50 ms early: −50.87 ms found
    from 24 frames in 2.23 s (debug, 4 cores); on a pts clock 30 s later 30947.5 ms against
    30948.4 written; the controls (the opposite sign, a pts search centred on 0) refuse.
    A 1 s clip's Sync ended 1.43 s after the viewer paused.
77. **`analyze kind: "telemetry"`** (D112). The result as design 5.4 has it, with these
    differences: the totals are in `summary` (`rate_dps` mean and max, `accel_g` min and
    max, `freefall_s`, `high_g_s`, `trusted`, and `event_count`, the events' total, of
    which `LISTED` are given); `imu` adds `lead_in_assumed`, and `bias_from` is `still`,
    `refit` or `none`; a file without an IMU M4 can use is the new **error** code `no_imu`
    (beside M4.7's warning of that name), with `MotionError`'s words. No warning codes of
    its own: what was assumed is in `imu`. The schema's description is only "telemetry: a
    camera's IMU.", since `tools/list` is at 12,274 of 12,288 bytes and A1's share at 7,148
    of 7,168. On Pat's takes, through `spherecut call`, debug build, 0.09 to 0.20 s a call
    with the process's start: take 008 (tripod) no events, the rate at most 10.8 °/s, the
    bias from a still span (−0.1335, 0.0239, 0.0569 °/s), trust 0.99; take 009 twelve
    events (ten high g, two freefall) from 11.5 to 21.6 s, the rate at most 283.8 °/s, |a|
    0.25 to 4.4 g, the bias refitted, trust 0.23; take 010 59 events; of the twenty listed,
    two at 10.07 to 10.08 s and eighteen within 13.42 to 13.57 s (one knock's ringing, each
    crossing of 1.5 g its own event, item 80). No take turns at 1000 °/s, so `fast_turn` is unseen on real footage. 8.3 to
    10.2 KB at 50 buckets; 32,289 bytes at 200 (synth), the events 1,549 bytes for 20.
78. **probe's `imu`** (design 5.4): `samples` from record 3's size in the trailer's index,
    `rate_hz` from two 20-byte reads (`camera::insta360::imu_ends`, equal to `imu_span` of
    the payload with every middle byte unreadable), `form` and `model_measured`; null when
    the file has no record 3, an empty one, or no metadata. In `spherecut probe --json`'s
    report (`imu`, after `exposure_entries`), its text (an `imu` line) and agents' `probe`.
    On Pat's seven masters: 3,360 to 64,080 samples at 1004.87 to 1005.09 Hz, raw form, a
    measured model; an LRV reports its master's record. `CameraFile` loses `Eq` (an f64).
79. **ambiX turned in the 360 export** (D111). `audio::turns(output, stabilised)` is true
    for an equirect output whose orientation isn't the identity or a media with a
    stabiliser; `run`, `needed_bytes` and `planned` pass it to `choose` alike, so a copy
    that would turn is encoded again with `audio_encoded` ("the ambiX audio is encoded
    again to turn it with the picture") and `ambix_not_turned` is no longer raised (its code
    stays, D27). `Turn::of` builds `R = O⁻¹ · S` beside the plan at the `Feed::open` call
    and `Decoded::push` turns each block by `rotate_block` from its first sample's clip
    time to the next block's. The Lock test runs on a stitched 128² pair (`moving_spec`,
    15 frames), since `validate` refuses Lock on an equirect source (D110), with synth's
    ambiX source fixed in the rig: Lock carries it to az + 30t within 2° (control: the
    unturned field stays at az); the export took 1.44 to 2.43 s on lavapipe. A fourth
    caller of `choose`, `copy_refusal` (the export window's Copy), was found at T3: it keeps
    its signature and `copy_refusal_turning(path, output, turns)` is added beside it. The
    old call passes `turns(output, || false)`, so it counts the output's orientation (an
    oriented 360 export of ambiX greys Copy, as the run encodes it; found in the docs fix
    round, `copy_refusal_counts_the_outputs_orientation`), but the window (app's
    `export.rs`, M3.13's file) still calls it, so for a stabilised ambiX file under the
    identity it can offer Copy while the export encodes (Known issues; the switch is one
    line after M3.13 merges). export now depends on audio, so export and, through it, the
    agent link cpal and ALSA. **For the merge with M3.13**, app.rs's hunks against
    7f6b438: additive, a line each in the `Pane` enum, `SIDE` (now `[Pane; 8]`), `title`
    and the `Behavior` dispatch, two reworded doc comments (`SIDE`'s and
    `default_tree`'s), `AppState`'s `pub stab: StabState` field and its initialiser in
    `SpherecutApp::new`, `threads.extend(s.stab.take_threads())` in `take_threads`, and
    `crate::stabilize::stab_tick(self)` after `reframe_tick` in `tick` (on a conflict take
    M3.13's text and add these); and two that aren't additive, in the draw path, where a
    conflict is likeliest: `pass_picture` (the overview) gains `let view =
    self.stab.turned_at(view, a.frame.time)` before the doc is read, and `picture_ui`'s
    pair draw (the `overview_frame` closure) clones `(source, key)` first, turns the view
    with `self.stab.turn(view, key.frames[0].time)` and builds the `DrawKey` with `..key`
    and returns `(source, key)` uncloned. On a conflict there, keep M3.13's shape, but
    whatever view it draws the pair with must still go through `stab.turn` (the viewer)
    and `stab.turned_at` (the overview) at the pair's `frames[0].time`. lib.rs gains `pub
    mod stabilize;`. `InsvSpec.audio` is a
    new required field, so any full `InsvSpec { .. }` literal M3.13 adds needs `audio:
    InsvAudio::Stereo`; its seam drag routes through `AppState::rig_view` and un-ignores
    `a_seam_drag_under_lock_keeps_its_point`; M3.14's proxy un-ignores
    `a_proxy_frame_is_stabilised_at_its_masters_time`.
80. **Tier 1 time** (section 7's M4.9 row: kittests 7 s, agent 2 s, export ambiX 3 s),
    each test alone in the dev profile on 4 shared cores: the pane's window tests 23.2 s
    (`sync_stands_aside_while_playing_and_ends_in_one_edit` 6.6 s, the others 1.7 to 2.9
    s; the binary 14.5 s in parallel), `never_blocks_stabilize` 3.2 s, agents' telemetry
    2.0 s, export's ambiX 4.4 s (the Lock export 2.1 s). Over budget, so, on amendment 3
    item 71's precedent (Pat chose it on 2026-12-02), six window tests and
    export's `ambix_turns_with_the_stabilised_picture` joined `check --merge`'s heavy set
    by name (`Why::Stabilize`): `the_smoothing_drag_is_one_gesture_and_previews`,
    `the_viewer_draws_through_s`, `lock_here_sets_the_reference_to_the_playhead`,
    `an_equirect_media_turns_the_pane_off_with_validates_words`,
    `sync_stands_aside_while_playing_and_ends_in_one_edit` and
    `sync_finds_the_offset_written_into_the_imu`, 18.9 s alone. Tier 1 keeps
    `the_pane_sets_lock_in_one_undo_step`, `a_file_without_imu_turns_the_pane_off_with_words`,
    `an_old_layout_gains_the_pane` and the never-blocks case (7.4 s), agents' telemetry and
    export's other ambiX tests (2.3 s). Left open, for M4.10's eye or a later slice:
    telemetry lists each crossing of a threshold as an event, so a knock's ringing fills
    `LISTED` (take 010). Whether to merge spans closer than a few tens of ms is for take
    18's Tier 2c row and Pat's look (M4.10).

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
  integrated gyro: median spread 7.3° with no bias correction at all, 8.29° through
  M4.1's reader (amendment 1, item 2); the next best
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
  is (−0.110, 0.970, 0.218), so the camera stood 14.1° off vertical, looking about 12.7°
  down with its left side about 6.4° high (amendment 1, item 1: the plan had
  (−0.066, 0.979, 0.204), 12° and "leaning back", which is gravity turned by the free
  fit, not by M). M3.6's stills show the same tilted horizon. Lock and Follow heading
  level it.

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
  over 50 ms is crossed with no rotation and splits the record into runs whose relative
  orientation the fusion bridges with gravity alone (no heading across a long gap,
  flagged in the result; amendment 1, item 9). Repeated or
  backwards stamps are dropped and counted [design].
- Output: `R_wb` at every sample, and a lookup at any time `t` by
  `R_k · exp(φ_k (t − t_k) / Δt)` between samples (exact for constant rate, and meeting
  every sample; amendment 1, item 10).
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
  (Amendment 1, item 13: `e_w = (R â) × Y` is horizontal already, so the projection is a
  no-op kept as a guard.)
- Correction: `ω_c = ω + k(t) · e_h`, with gain `k(t) = k₀ · w_mag · w_rate · w_agree`.
  k₀ = 1/τ with τ = 2 s (the time a tilt error takes to fall to 1/e) [design, tuned in
  M4.3 against 6.4's cases].
- Both passes start from a converged tilt (a warm-up pass first), heading 0 at the first
  trusted sample, and the two are combined by tilt only: the fused up is the midpoint of
  the passes' ups and the heading is the forward pass's, since a whole-orientation slerp
  halves every heading change (amendment 1, items 14 and 15). Where the gain was 0
  (freefall) both passes carry the gyro alone and the average is the gyro's.

### 6.2 When gravity is trusted (adaptive)

PROMPT.md asks for gyro-only integration whenever |a| is far from 1 g. Three weights,
each 1 when the reading is clean and 0 when it is useless [design]:

- `w_mag = clamp(1 − ||a| − 1 g| / 0.15 g, 0, 1)`: zero at 0.85 g and 1.15 g. On Pat's
  tripod take |a| stays within 0.003 g of 1.002; on the flips take within 0.21 g half
  the time.
- `w_rate = clamp(1 − |ω| / 6 rad/s, 0, 1)`: a fast spin puts centripetal acceleration
  on an IMU that is off the spin axis (the X5's IMU is centimetres from its centre) and
  smears the reading.
- `w_agree = clamp(1 − (angle(a, û) − 10°) / 5°, 0, 1)`: a reading more than 15° from
  where the gyro says up is, while |a| looks normal, is sustained acceleration (a car
  turning, a swing), not a tilt error the gyro made in a second. (Amendment 1, item 16:
  the plan's 30° let the car turn lean 10.2°.)
- **Hold-off**: after any raw reading below 0.5 g (freefall) or above 1.5 g (a landing)
  the gain stays 0 for 0.25 s, so a landing's ringing doesn't reach the horizon. It is
  not triggered by `w_mag = 0`, which a walk's bob reaches every step (amendment 1,
  item 17).
- **Lockout re-level** (amendment 1, item 18): a pass refused by `w_agree` at a sample
  settled on 1 g for 1.5 s re-levels from gravity there, when it has a reason to doubt
  its estimate (a gyro axis near its range, a long gap, or nothing trusted for 10 s).
- The accelerometer is low-passed first (zero-phase 2nd-order Butterworth at 10 Hz) to
  take the vibration out of the direction, never out of the magnitude test.

### 6.3 The gyro's bias

- **Still spans**: windows of at least 0.5 s where |ω| < 1.5 °/s and |a| is within
  0.05 g of 1 g throughout (amendment 1, item 21). The bias is the median rate over all
  still spans, per axis, read within its quantisation bin (the grouped median, item 22);
  with no still span it is 0 and flagged (the result says so) [design]. Pat's take 008
  gives (−0.1335, 0.0239, 0.0569) °/s this way, 3.1's value.
- **Without a still span**, after the first fusion the residual tilt correction `e_h`
  averaged over the clip estimates the horizontal part of the bias; the refit
  (integrate, fuse, refit) is done when the clip has no still span and its IMU runs
  cover over 20 s, solved only along well-observed directions and repeated up to 3
  times (amendment 1, item 23). Heading's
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
| car turn | 0.4 g sideways for 8 s, level camera | 2° (from 0.35 g up; gentler turns lean more, amendment 1, item 24) |
| bias only | no still span, bias 0.5 °/s on each axis (amendment 1, item 30) | 1° after 10 s |

Controls (each must fail, testkit's `must_fail`): the filter with the adaptive weights
forced to 1 fails toss (over 8 seeds) and car turn; the filter with a full-attitude
(TRIAD) correction fails the front flip's heading test (7.4). (Amendment 1, items 25 to
27: the merry-go-round control could not fail, and the projection control was a no-op.)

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

- `h_ω(t) = −∫ (C ω_r) · Y dt`: the rotation rate about the world's down axis (sphere's
  yaw sense), integrated (amendment 1, item 31: the plan's `+∫` turned Follow against
  the pan).
  A front flip or a barrel roll turns about horizontal axes and adds nothing; a spin
  about the vertical adds exactly its angle. Continuous, never singular.
- Rotations don't commute, so over a sequence such as pitch 90°, yaw 90°, pitch −90°
  `h_ω` can drift from where the camera actually faces. A slow pull corrects it: where
  the facing heading `h_f = atan2(f_x, −f_z)` of `f = C · (−Z)` is well defined
  (weight `w_f = (|f_h|² − 0.25)/0.75` clamped to [0, 1], so it is 0 within 30° of
  vertical) and the camera is upright (`(C·Y)·Y > 0.5`), `h` is pulled towards the
  branch of `h_f` nearest to it with time constant 4 s, faster for a large gap
  (amendment 1, item 33) [design]. Upside down or looking up or down, `h` follows `h_ω`
  alone.
- `h` is unwrapped (never wraps at ±π) so smoothing never sees a jump.

### 7.3 Smoothing

- **Heading** (Follow): zero-phase Gaussian of the unwrapped `h` at the frames' times,
  σ = the clip's smoothing time (default 1.0 s, range 0 to 10 s), edges by reflection.
- **Orientation** (Free): at each frame, the weighted Karcher mean of `C` over ±3σ with
  Gaussian weights, Gauss-Newton from `C(t)`: `T = C(t) · exp(Σ wᵢ log(C(t)⁻¹ ·
  C(tᵢ)) / Σ wᵢ)`, iterated to convergence, with wide windows taken by the integrated
  path and σ narrowed where the window turns about two axes (amendment 1, items 35 and
  36). Cost: about 1.2 s per 10 min at 30 fps on one thread, not tens of ms (item 38).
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

Frame n's time on the IMU clock is `E[i0 + n] + δ_cam`, with E record 4's stamps and i0
field 24's index in it (3.3): camera's `FrameClock::imu_time_s`. δ_cam is −field 28 when
field 29 says to use it, else the camera model's measured offset (3.4) held beside
RIG_FROM_BODY (amendment 1, item 3: this replaces "field 28 is only recorded", which
contradicted 3.4 and D107). Both agree within the measurement's ±2 ms. An `.lrv` uses its master's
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
takes 009 and 010, and check RIG_FROM_BODY within 1° and δ_cam within 2 ms of 3.4. It
moves to the cli crate's Tier 2c tests at M4.8, since motion cannot make the frames
(amendment 1, item 48).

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
- **Over time**: `S` is per video frame; within an audio block between two frames each
  sample gets its own rotation, the slerp from the block's S to the next block's, so a
  fast turn doesn't zipper and the field's energy is kept exactly, with no limit on the
  block's length (amendment 1, item 49: this replaces a linear crossfade of the two
  matrices, which is not a rotation) [design].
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
| **M4.7** Schema | each media's `stabilize {mode, smoothing_s, heading_offset_deg, max_correction_deg, reference_s, sync_offset_ms}` (schema 4, amendment 3 items 59 and 60); edits; validate; agents' `set_stabilize` | core::project, agent | M3's last schema change (M3.11, amendment 3 item 59) |
| **M4.8** Render and export | `S(t)` in the view uniform (as `S⁻¹ · q`, amendment 3 item 57); the export, `frame --project`, `render` and agents' project renderers look it up per shown frame in one `StabilizedTrack` (the viewer's lookup moved to M4.9, amendment 3 item 66); `frame --stabilize`; the GPU round-trip rung; 8.3's Tier 2c Sync rerun on takes 009 and 010 (amendment 1, item 48) | render, media, export, cli, agent | M3's render changes (M3.11) |
| **M4.9** The app and agents | the viewer's `S` (from M4.8, amendment 3 item 66), the Stabilize pane, a telemetry strip (rate, |a|, trusted or not), Sync; `analyze` `telemetry`; ambiX passthrough rotated in the 360 export | app, agent, export (built on `m4/app`, amendment 4) | M4.7, M4.8 |
| **M4.10** Hardware and Pat's eye | odin Tier 2 (playback with Lock and Follow at 8K30 holds M3's rates), Pat's check of takes 009, 010 and 18 by eye: horizon, smoothness, no wobble at flips [the five Tier 2 rows it measures, render's, export's two and app's two `gui_smoke` rows, now have bodies] | hw reports | odin after M3's owed runs |

M4.1 to M4.6 run now, in parallel with M3, as workflow units (two building at once at
most on the box's 4 cores). M4.7 onward start after the M3 thread says its schema and
render changes are merged, rebased on that main, with this plan amended for what M3
changed. (Amendment 3 item 68: M4.7 and M4.8's M3-free parts started before M3.11 merged,
the rest on M3.11's branch merged in.)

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
| **D106** | **ambiX rotation**: FOA, ACN/SN3D, the D33-to-ambiX map P, a per-sample slerp between frames (amendment 1) | rotating only at block edges |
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
   The car-turn case bounds the error at 2° only from about 0.35 g up; a turn at 0.1 to
   0.3 g leans 5° to 11° (amendment 1, item 24), and no complementary filter avoids
   that.
4. **Rolling shutter.** At 8K the frame takes 21 ms to read; at 280 °/s that is 6° of
   wobble across the frame that M4 doesn't remove (M9's). Lock makes it more visible on
   fast motion. Pat's eye check (M4.10) says whether M9 must come sooner.
5. **ambiX axes on the X5 unknown** until take 19.

## 15. Not in M4

Rolling-shutter correction (M9), the GoPro MAX's `gpmd` IMU and DJI's (their cameras'
slices, with their samples), a horizon from the picture (no IMU), stabilising a
stitched equirect with no IMU, and decoding ambisonics (M6).
