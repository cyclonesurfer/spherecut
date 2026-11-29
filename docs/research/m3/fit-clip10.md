# The fit on clip 10 (slow turns on the tripod)

M3.6, 2026-11-28, in the cloud (Tier 2c: 4 cores, 15 GB, the dev profile, software decode).
Clip 10 is `VID_20261022_170412_00_010.insv`: 968 frames of 2 × 3840² at 29.97 fps, the camera
turned by hand on the tripod, indoors (`docs/SAMPLES.md` clip 10, `docs/formats/insta360.md`
"Pat's X5 samples"). It stands in for take 14's second heading, so everything below is
provisional (M3 plan 8.6). The numbers are `rig-fit`'s own report; the entry the table took is
clip 8's, with this report as its second scene (`fit-clip8.md`). The fit was run again on
2026-11-29 at `0510bea`, after M3.6's fix round, from the same base on the same frames, alone on
the box: its numbers below are that run's, and the scans' are the first run's, which weren't
repeated.

## The commands

```
rig-fit VID_20261022_170412_00_010.insv --turns --frames 0:968:3
rig-fit VID_20261022_170412_00_010.insv --frames 3,114,129,171,354,450,468,486,930,942 \
    --kind turn --json fit-clip10.json
```

The base geometry of the run is the table's row as it stood before the fit, the placeholder:
reversed, canvas map C, `EulerConv::PLACEHOLDER` (yaw about Y, pitch about X, roll about Z, in
that order, roll offset −90°), turn axis Y, the translation as stored, V6 read radial only. (The
rerun was built with the table's row set back to the placeholder for that one build.)

| Run | Wall | User CPU | Peak memory |
|---|---|---|---|
| `--turns`, 323 frames (2026-11-28) | 471.6 s | 917.9 s | 992 MiB |
| the fit, 10 frames (2026-11-29) | 181.4 s | 246.8 s | 2037 MiB |

The fit itself took 104.2 s of its run: 80 unwraps of the strips in 93.4 s and 940 predicted
fields in 6.9 s. The rest is decode. (The first run of the fit took 197.1 s, 266.3 s of user CPU
and 1948 MiB. An earlier scan of every 15th frame, 65 frames, took 163.2 s.)

## Stretches at rest (the review's F029)

Of the 323 frames scanned, 53 are at rest (lens 0 turns under 0.02° to its next frame, with a
standard error under 0.02°), 251 turn and 19 measured no turn at all (the strip of the next
frame matched nowhere: frames 150, 201 to 216, 291, 294, 303 to 309, 378 to 393 and 654, the
fastest part of each turn). Four of the 251 (153, 300, 738, 870) gave a turn with no standard
error.
The largest turns measured are 6.57° a frame at frame 375, 5.98° at 336, 4.98° at 663, 4.40° at
591 and 4.11° at 156.

The stretches at rest, each after a turn but the first:

| Frames | Seconds | Scanned at rest | Turn to the next frame |
|---|---|---|---|
| 0 to 6 | 0.00 to 0.20 | 3 | 0.003° to 0.009° |
| 111 to 120 | 3.70 to 4.00 | 4 | 0.005° to 0.016° |
| 126 to 135 | 4.20 to 4.50 | 4 | 0.002° to 0.005° |
| 165 to 177 | 5.51 to 5.91 | 5 | 0.003° to 0.011° |
| 351 to 360 | 11.71 to 12.01 | 4 | 0.005° to 0.012° |
| 435 to 438 | 14.51 to 14.61 | 2 | 0.014° to 0.018° |
| 444 to 498 | 14.81 to 16.62 | 19 | 0.003° to 0.015° |
| 918 | 30.63 | 1 | 0.018° |
| 924 to 945 | 30.83 to 31.53 | 8 | 0.002° to 0.015° |
| 951 | 31.73 | 1 | 0.015° |
| 963 to 966 | 32.13 to 32.23 | 2 | 0.004° to 0.013° |

So the clip has stretches at rest after its turns, the longest 1.8 s (444 to 498, between the
yaw and the pitch). The fit's ten frames, two to each of its five sets, come from seven of them:
3; 114; 129; 171; 354; 450, 468 and 486; 930 and 942. Frame 3 is from the opening stretch, which no turn precedes:
the brief asked for frames at rest after a turn, and the run took this one from before the first
turn as well, so nine of the ten follow a turn.

The longest stretch's ends were scanned again at every frame (`rig-fit ... --turns --frames
438:505:1`, 67 frames in 120.7 s, peak 984 MiB, 2026-11-29): frames 442 to 500 are at rest, 59
frames from 14.75 s to 16.68 s, 1.97 s; the turns to the next frame are 0.002° to 0.019°.
Frames 438 and 439 are at rest too, and 440 and 441 turn 0.035° and 0.048°, a nudge between the
two; from 501 the standard error passes 0.02° (0.0090° ± 0.0275°), and 503 turns 0.42°.

## The frames

Every one of the ten is at rest. Valid bins of the ring's 72, the bins whose information
passes the instrument's floor, the median NCC of the valid bins, and the standard error of the
signature's terms:

| Frame | Turn | Set | Valid | Informed | Median NCC | Worst term se | c0's se |
|---|---|---|---|---|---|---|---|
| 3 | 0.0030° | 0 | 55 | 14 | 0.67 | 0.36° | 0.033° |
| 114 | 0.0093° | 1 | 30 | 12 | 0.92 | 3.08° | 0.175° |
| 129 | 0.0033° | 2 | 27 | 11 | 0.93 | 3.79° | 0.187° |
| 171 | 0.0057° | 3 | 52 | 13 | 0.58 | 0.59° | 0.115° |
| 354 | 0.0124° | 4 | 56 | 10 | 0.52 | none | none |
| 450 | 0.0033° | 0 | 56 | 11 | 0.48 | 0.62° | 0.040° |
| 468 | 0.0068° | 1 | 55 | 11 | 0.57 | 0.63° | 0.037° |
| 486 | 0.0115° | 2 | 55 | 11 | 0.54 | 0.86° | 0.057° |
| 930 | 0.0152° | 3 | 31 | 17 | 0.99 | 0.10° | 0.011° |
| 942 | 0.0025° | 4 | 30 | 17 | 0.99 | 0.10° | 0.012° |

Against the synthetic floors (D65's "that the floors suit footage"): the planted file of
`rig_fit_reports_a_planted_insv` (2 × 768², coded at CRF 23) gives 70 to 71 valid bins a frame,
as many informed, at a median NCC of 0.95, and term standard errors of 0.028° to 0.046° (c0's
0.028° to 0.032°), as the review measured it at `2657325` (synth's file and the signature are
the same at `0510bea`). That is taken under the table's row, which binds and reads otherwise than
the file was planted, so it is no noise floor. This room gives 10 to 17 informed bins of 72, and
term errors from about a third of the planted file's (c0 on frames 930 and 942, 0.011° and
0.012°) to 80 to 140 times them (b1 on frame 129, 3.79°); frame 354 has 56 valid bins, 10
informed, and no term determined at all. A finite term here is not a measured one: only frames
930 and 942 have every term under 0.1°. The frames with 27 to 31 valid bins (114, 129, 930, 942)
are the ones with the highest NCC: there the camera is pitched or rolled and half the ring looks
at something that doesn't match, which the NCC gate and validity drop, and what stays matches
well. The frames with 52 to 56 valid bins have a median NCC of 0.48 to 0.67, against 0.92 to 0.99
for the other four: only frame 450's (0.48) is under the gate of 0.5, so on it more than half the
valid bins are gated out of stage F, and on the other five up to half of them match no better
than 0.52 to 0.67. The run sets no dark
floor (`FitOptions::dark_floor` is `None`), and the report counts no bin as part sky or dark;
indoors there is no sky, and what a part-wall, part-window bin does is not told apart from the
rest. No setting was changed for footage.

## Stage G

4608 candidates, 2304 dropped (block 0's lens more than 5° from −Z), 2304 scored on frames 3 and
114. The best band NCC is 0.7177, so the gross rule holds (at least 0.6). 1152 survive. The
first six, at 0.7177, are one reading (axes Y, Z, X, all signs minus, roll offset −90°, turn
about Y) in six orders, with a relative rotation of (−0.69°, 179.56°, 0.99°). The placeholder
ranks 1137th of the 1153 listed at 0.6943, with (−0.99°, −179.56°, 0.69°). The NCC falls slowly:
0.7160 at rank 10, 0.7135 at 100, 0.7051 at 500, 0.6963 at 1000, and 0.4313 for the last. Stage
G separates little here.

## Stages F and J

Stage F, from the best class, leaves a median residual of 0.302 px at 3840²:

| Parameter | Value | σ |
|---|---|---|
| rotation about X (a tilt) | −0.206° | 0.307° |
| rotation about Y (a tilt) | 0.011° | 0.458° |
| rotation about Z (the relative roll) | 0.476° | 0.010° |
| centre, x | −37.11 px | 0.71 px |
| centre, y | 4.39 px | 1.30 px |

σ is the larger of the standard error and the spread over the five sets. Both tilts are
undetermined, as on any clip whose depth is free in each sector (a tilt trades against a cos φ
of q): the directions (1, 0, 0) and (0, 1, 0). Only the relative roll is measured. The centre's
−37 px is not a finding: with the tilts free it takes up what the scene's depth and a wrong
class leave. The refinement is a suggestion and nothing of it is applied.

The classes, by residual at 3840² (the five sets' residuals in brackets):

| Class | Residual | Sets | Wins | Members | Relative rotation | Its simplest member |
|---|---|---|---|---|---|---|
| 0 | 1.135 px | 5.05, 4.58, 5.11, 0.75, 0.75 | 4 | 108 | (0.30°, −179.90°, 0.99°) | reversed, axes Z Y X, yaw pitch roll, signs − + +, roll offset −90°, turn Y |
| 1 | 1.465 px | 4.28, 8.08, 7.78, 1.21, 1.54 | 0 | 192 | (−0.99°, 179.90°, −0.30°) | reversed, axes Y X Z, signs + + −, roll offset 0, turn X |
| 2 | 1.715 px | 11.40, 11.21, 11.32, 1.27, 1.70 | 0 | 84 | (−0.30°, −179.90°, 0.99°) | reversed, axes Z Y X, signs + + +, roll offset −90°, turn Y |
| 3 | 2.020 px | 14.79, 11.74, 12.77, 1.46, 1.52 | 0 | 96 | as class 2 | direct, otherwise as class 2's |
| 4 | 2.224 px | 3.05, 6.07, 6.03, 2.71, 4.14 | 1 | 96 | as class 0 | direct, otherwise as class 0's |
| 5 | 2.597 px | 5.95, 12.66, 12.78, 1.15, 1.85 | 0 | 192 | as class 1 | direct, otherwise as class 1's |
| 6 | 4.623 px | 24.98, 23.63, 24.13, 3.21, 3.30 | 0 | 192 | (−0.99°, −179.90°, −0.30°) | direct, axes Y X Z, signs + + +, roll offset 0, turn X |
| 7 | 4.846 px | 20.56, 21.90, 22.51, 3.09, 3.10 | 0 | 192 | as class 6 | reversed, otherwise as class 6's; it holds the placeholder |

The four relative rotations differ in the signs of the small angles: the stored roll's 0.99°
about Z and the 0.30° about X. The classes are judged within 0.375° about Z, the one direction
the clip determines (stage J's tolerance there, max(0.05°, 3σ) of its fit along Z; a class isn't
held about X and Y, which the clip leaves undetermined). The sets differ by a factor of six: sets 3 and 4 (frames 171 and 930, 354
and 942) fit to 0.75 px and sets 0 to 2 to 5 px.

The V6 readings, with the class fixed (residual, and its part along the seam):

| Reading | Residual | Along |
|---|---|---|
| d6, d5 as a tangential pair with the extension, d9 first, the prism terms interleaved | 0.335 px | 0.267 px |
| V3 | 0.408 px | 0.359 px |
| the prism terms alone, d9 first, interleaved | 0.452 px | 0.431 px |
| V6 radial only (the row's) | 1.902 px | 1.259 px |
| the worst of the 21 | 3.329 px | 2.741 px |

The sectors' depth, with the rotation held (q in m⁻¹, the sectors that had bins):

| Canvas map | Least | Greatest | Median | Sectors | Flag |
|---|---|---|---|---|---|
| A | 0.014 | 1.407 | 0.734 | 10 | physical |
| B | 0.015 | 1.405 | 0.723 | 10 | physical |
| C | 0.865 | 2.644 | 1.814 | 13 | physical |

A against C moves the median by 1.08 m⁻¹. The room's depths aren't stated for this clip, so no
row is held against a note; under C the farthest sector is at 0.87 m⁻¹ (1.2 m), under the flag's
1 m⁻¹, and under A at 0.014 m⁻¹ (far off).

## The questions

σ is 1.996 px (2.289 px for Q6), of stage J's judged fit (for Q6, the best class's): the larger
of the spread over the sets, the median over the bins of each bin's mean's standard error, and
the floor of 0.05 px. Here the spread sets both.
Condition 1's parallax allowance is 0 on this clip: no depth is stated for it, so nothing is
allowed for.

| Question | Best | Runner-up | Sets won | Conditions 1, 2, 3 | |
|---|---|---|---|---|---|
| Gross | NCC 0.7177 | | | its own rule | settled |
| Q2b, the binding | reversed, 1.90 px | direct, 3.57 px | 5 of 5 | holds, fails, holds | open |
| Q5, the V6 reading | d6 d5 with extension, d9 interleaved, 0.27 px | the same without the extension, 0.38 px | 4 of 5 | holds, fails, holds | open |
| Q6, the class | class 0, 1.14 px | class 1, 1.46 px | 4 of 5 | holds, fails, holds | open |
| V3 or V6 | V3, 0.41 px | V6, 1.90 px | 5 of 5 | holds, fails, holds | open |
| tz | camera centre, 1.25 px | as stored, 1.90 px | 3 of 5 | holds, fails, fails | open |
| Up and down | none | | | its own rule | open |

Every judged question fails condition 2, the margin: with σ near 2 px no runner-up lies the
5 σ past the best that the margin asks. Nothing is decisive on this clip but the gross rule.

## The rules that fired

Seven, as the report on its own (no second scene) has them:

- Gross, settled: held (the best stage-G NCC 0.72, at least 0.6).
- Q2b, redirected: indistinguishable at the seam, so Reversed is kept.
- Q5, open: best of 21, not decisive, and the reading the classes were judged under is kept
  (RadialOnly; the best fails condition 2, at 0.27 px against the runner-up's 0.38 px, 4 of 5
  sets). The other V6 readings' predicted fields lie 4.6 px to 30.9 px from the best's, so they
  aren't 8.6's "not measurable", which asks that they all lie within 0.05 px of it.
- Q6, open: best of 8 classes, not decisive, with the simplest of its 108 members (it fails
  condition 2). The fine class is open: both tilts are undetermined.
- V3 or V6, redirected: V6, the one field 136 = 4 marks in use (the question is take 14's).
- tz, redirected: AsStored, the physical prior, before Q4 is settled (CameraCentre ranks first
  with the sectors' median q 0.90 m⁻¹).
- Up and down, redirected: open at Zero, which keeps the base's up and down (0 of 4 quarter
  turns pass the horizon rule).

Its own entry would be class 0's simplest member (signs − + +). The table's row is another
member of the same class, the sixth as the class lists them (signs + + −, otherwise the
same): the one clip 8's reversed class lists first among those equally simple that both
clips hold. The two lie 1.32° apart, 1.27° of it in the tilts, which this clip doesn't
determine. `fit-clip8.md` says how the entry was taken.

## The gate's run, on other frames

The Tier 2c gate `rig_fit_clip8_10_provisional` fits this clip again, from the table's row and
on frames of its own (its run of 2026-11-29 at `0510bea`): it scans every 15th frame (65 turns,
141.9 s), finds 12 at rest (0, 120,
135, 165, 360, 435, 450, 465, 480, 495, 930 and 945) and fits ten spread over them. Four of
the ten lie in one stretch, 450 to 495.

```
rig-fit VID_20261022_170412_00_010.insv --frames 0,120,135,165,360,450,465,480,495,945 \
    --kind turn --json fit-clip10.json
```

It took 145.9 s, the fit 100.8 s of it. All ten are at rest. Under the row they give 30 to 59 valid bins and 3 to 17
informed, at a median NCC of 0.39 to 0.98 (frame 135 the 3 and the 0.39). Stage G's best band
NCC is 0.7536 on frames 0 and 120. Stage F's median residual is 0.178 px; it puts the relative
roll at −0.531° ± 0.160° and leaves both tilts undetermined. The first run's 0.476° ± 0.010°
was fitted from a reversed class and this from a direct one, so the two aren't one number, but
the σ is sixteen times wider here. Stage J's tolerance about Z is 0.590°. σ for the questions
is 2.275 px (1.629 px for Q6), the sets' spread in both, against 1.996 px on the first run's
frames.

| Class | Residual | Sets | Wins | Binding | Members | Holds |
|---|---|---|---|---|---|---|
| 0 | 1.346 px | 0.89, 1.65, 1.14, 1.36, 4.85 | 4 | direct | 336 | |
| 1 | 1.715 px | 1.96, 3.42, 1.17, 4.91, 4.59 | 0 | reversed | 336 | the row, the placeholder |
| 2 | 1.852 px | 1.75, 2.29, 1.80, 3.60, 4.98 | 0 | reversed | 240 | |
| 3 | 3.854 px | 9.80, 6.63, 9.01, 7.96, 3.77 | 1 | direct | 240 | |

| Question | Best | Runner-up | Sets won |
|---|---|---|---|
| Gross | NCC 0.7536 | | settled |
| Q2b, the binding | direct, 2.56 px | reversed, 3.22 px | 2 of 5 |
| Q5, the V6 reading | d6 d5, d9 first by axis, 0.23 px | d5 d6, d9 first by axis, 0.26 px | 2 of 5 |
| Q6, the class | class 0, 1.35 px | class 1, 1.71 px | 4 of 5 |
| V3 or V6 | V3, 0.46 px | V6, 2.56 px | 5 of 5 |
| tz | camera centre, 1.02 px | as stored, 2.56 px | 5 of 5 |
| Up and down | none | | open |

Every judged question passes condition 1 and fails condition 2, as before. What moved is the
ranking: on these frames the best class is a direct one, and the best reversed class is the
one that holds the placeholder with the row, where the first run's frames ranked the row's
class first of eight and the placeholder's last. Ten frames at rest of this clip don't fix its
classes; which ten decides. The first run's ten came from a scan five times finer and fit with
a σ of 2.0 px against 2.3 px here: not much narrower, and neither run tells the classes apart.
The row's conventions were taken with the first run's report as clip 8's second scene, and clip
8's fit with this run's as its second scene writes the same ones; `fit-clip8.md` has how, and
what the gate held and what it took to hold.

## Up and down, and record 2

The horizon rule passes no quarter turn on stage G's best candidate at frame 3: the plane of
most contrast lies 69.6° off level at 0 and 180° and 70.6° to 70.7° at ±90°, and the upper
hemisphere over the lower is 1.06, 0.87, 1.15 and 0.95. The room shows no horizon. So the base's
up and down is kept: each candidate takes the quarter turn that holds the base's nadir below its
own rig (the fix this run brought, `fit-clip8.md`).

The camera's thumbnail (record 2) registers 62.43° from our stitch of frame 0 under stage G's
best candidate, by a rotation of (−10.15°, −60.59°, −11.10°) at an NCC of 0.850: mostly a turn
about the vertical. That candidate isn't the entry, frame 0 lies in the clip's opening stretch
at rest, just before its first turn, and nothing here says at which moment of a clip that turns
the camera takes its thumbnail, so the number says little; the gate's own registration, under
the table's row, is in
`fit-clip8.md`. Record 2 is never fitted to.

## The gain (P-GAIN)

ln of track 1's lens over track 0's in the band, for R, G and B: +0.0121, −0.0029, −0.0000,
with a spread over the sets of 0.0026, 0.0076, 0.0026. (Before the fix round the report gave
it between the blocks of the leading group's binding, unrecorded, and printed −0.0121, 0.0029,
0.0000 here.) The lenses agree to about 1 %: within a spread of each other but for R. The
gate's run gives +0.0147, +0.0071, +0.0077 (spread 0.0040, 0.0096, 0.0080).

## The image circle (U13)

From frame 0, `samples_image_circle_centre` (Tier 2c), in pixels from the picture's top-left
corner at 3840²:

| Track | Centre | ± | Radius | From C's point | From D's |
|---|---|---|---|---|---|
| 0 | (1918.97, 1910.40) | 0.28 | 1977.96 | 10.3 | 42.5 |
| 1 | (1954.46, 1908.39) | 4.02 | 1999.75 | 20.7 | 36.3 |

Track 0 reads as A, B and C, not as D, with 5.9 px to spare. Track 1 isn't told: its standard
error, 4.02 px, can't tell the points apart on an axis (6 of it is 24.1 px, against the 23.1 px
they lie apart), so the rule isn't read for it, though alone it would hold the centre to A, B
and C with 1.4 px to spare. Clip 8 has both tracks told and carries the check
(`docs/formats/insta360.md` 4.4 has the rule, the floor and what the check can't tell).
