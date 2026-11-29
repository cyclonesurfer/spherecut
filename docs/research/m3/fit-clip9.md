# Clip 9 (handheld, with flips): no fit, and the lenses' frame offset

M3.6, 2026-11-28, in the cloud (Tier 2c: 4 cores, 15 GB, the dev profile, software decode).
Clip 9 is `VID_20261022_170245_00_009.insv`: 1904 frames of 2 × 3840² at 29.97 fps, the camera
carried by hand, turned quickly, tilted past vertical and flipped twice (`docs/SAMPLES.md` clip
9). 8.6 gives it one job, the lens-offset test (4.3's P-TRK on pixels). It was also asked for a
fit, as clip 10 was, and has none: this note records the refusal, and then the offset. The
gates' numbers are their runs of 2026-11-29 at `0510bea`, after M3.6's fix round, one at a time
on the box with nothing else running.

## The scan, and the refusal

```
rig-fit VID_20261022_170245_00_009.insv --turns --frames 0:1904:15
rig-fit VID_20261022_170245_00_009.insv --frames 615,1035 --kind turn --json fit-clip9.json
```

The first line is the scan as the first run made it, under the placeholder. The second is the
refusal as the Tier 2c gate's run makes it, under the row, on the two frames its own scan finds
at rest; a refused run writes no report, so there is no `fit-clip9.json`.

The scan measures lens 0's turn from each named frame to its next: 127 frames, every 15th.

| Scan | Base | At rest | Turning | No turn measured | Wall | Peak memory |
|---|---|---|---|---|---|---|
| the first (2026-11-28) | the placeholder | 2: frames 1035 and 1605 | 123 | 2: frames 345 and 420 | 302.7 s | 984 MiB |
| the gate's | the row | 2: frames 615 and 1035 | 124 | 1: frame 345 | 276.1 s | not taken alone |

Under the placeholder the median turn is 1.16° a frame, a quarter of the frames turn more than
2.18°, and the largest are 3.79° at frame 1800, 3.76° at 1125 and 3.61° at 1020. Twelve frames
turn under 0.1°, and ten of those miss "at rest" (a turn and a standard error each under
0.02°); three turns have no standard error (330, 360 and 405). Which two frames pass moves
with the base, as on clip 8: frame 1605 reads 0.011° ± 0.019° under the placeholder and
0.029° ± 0.039° under the row, and frame 615 0.026° ± 0.029° and 0.008° ± 0.018°. There is no
stretch at rest: the camera is never put down.

A fit deals its frames at rest into five sets and needs one for each. Given the two, `rig-fit`
refuses in the fit's own words, in 16.3 s in the gate's run (25.1 s in the first run):

```
rig-fit: 2 of the frames show the camera at rest, and the fit needs 5: name frames from a
stretch where it stands still
```

The Tier 2c gate `rig_fit_clip8_10_provisional` holds exactly that: where the scan finds
fewer than five, the run must be refused as `TooFewAtRest`, and no report is written. So clip
9 adds nothing to the X5's row (`fit-clip8.md`). A handheld clip could be fitted only on
frames a tripod or a table gave it; take 14 is that clip.

## The lenses' frame offset (P-TRK's pixel half)

`samples_lens_offset_is_zero` (cli's `tier2_fit`, Tier 2c; plan 4.3) reads lens 1 shifted
against lens 0 by k frames, k from −2 to 2, and compares the seam's rms over one-second windows
in which lens 0 turns by more than 0.1° a frame. The margin at k is the mean over the windows of
a window's rms at k less its rms at 0, and σ that mean's standard error. Plan 4.3 asks that
k = 0 be lowest by 5 σ. It ran whole for the first time here, under the table's row, on this
clip and on clip 10, and on neither clip does k = 0 win by 5 σ, nor any other k.

The gate is the rule as the orchestrator settled it on 2026-11-29: it fails where a k other than
0 beats k = 0 by 5 σ, an offset found, which it names with its margin, and where fewer than two
windows qualify, which give no standard error and measure nothing; where no k is told apart from
0 at 5 σ over two windows or more, it prints "not decided at 5 σ" with each window's margins
and passes. **On both clips it is not decided at 5 σ, and the gate passes.** Nothing was changed
for it, and no offset is written anywhere: `LockSpec` stays at its default.

The check's lens 0 and lens 1 are the calibration's blocks: block 0 reads track 1 and block 1
track 0.

**This clip.** 635 turns scanned in 388.4 s; four windows qualify, of 30 frames each; 140 pairs
unwrapped in 107.9 s; 497.1 s in all. The seam's rms as the test prints it:

| Frames | k = −2 | −1 | 0 | +1 | +2 |
|---|---|---|---|---|---|
| 360 to 389 | 0.1859 | 0.1537 | 0.1157 | 0.1392 | 0.1684 |
| 840 to 869 | 0.1079 | 0.1010 | 0.0980 | 0.0983 | 0.1046 |
| 1170 to 1199 | 0.1104 | 0.1018 | 0.0993 | 0.1068 | 0.1164 |
| 1530 to 1559 | 0.1265 | 0.1066 | 0.0871 | 0.1051 | 0.1269 |
| margin | 0.0326 ± 0.0143 | 0.0157 ± 0.0084 | | 0.0123 ± 0.0052 | 0.0291 ± 0.0105 |
| in σ | 2.3 | 1.9 | | 2.4 | 2.8 |

k = 0 is lowest in each of the four windows, and by 1.9 to 2.8 σ on the mean. Four windows
don't make 5 σ: the margin at k = −1 runs from 0.0026 to 0.038 from one window to the next,
with how fast the camera turns in it.

**Clip 10.** 323 turns scanned in 205.8 s; six windows (from frames 210, 540, 600, 690, 810 and
870); 210 pairs unwrapped in 147.0 s; 353.6 s in all.

| Frames | k = −2 | −1 | 0 | +1 | +2 |
|---|---|---|---|---|---|
| 210 to 239 | 0.1465 | 0.1400 | 0.1502 | 0.1705 | 0.1883 |
| 540 to 569 | 0.2554 | 0.2552 | 0.2578 | 0.2593 | 0.2612 |
| 600 to 629 | 0.2730 | 0.2705 | 0.2688 | 0.2704 | 0.2764 |
| 690 to 719 | 0.2532 | 0.2554 | 0.2580 | 0.2598 | 0.2615 |
| 810 to 839 | 0.3322 | 0.3322 | 0.3321 | 0.3323 | 0.3324 |
| 870 to 899 | 0.2416 | 0.2393 | 0.2408 | 0.2431 | 0.2504 |
| margin | −0.0010 ± 0.0014 | −0.0025 ± 0.0017 | | 0.0046 ± 0.0032 | 0.0104 ± 0.0057 |
| in σ | −0.7 | −1.5 | | 1.5 | 1.8 |

Here the sweep tells nothing apart: k = 0 is lowest in two windows (one of them by 0.00003),
k = −1 in three and k = −2 in one, and no margin is 2 σ from zero. The clip turns slowly, so a
frame's shift moves the seam little against what else it shows.

**The controls** run first, before anything of the footage is read. A synthetic pair (2 × 256²,
`Grid` infinitely far, turning 0.3° a frame for 9 frames) has its lens 1 planted a frame late in
synth's sense, so that the offset is k = −1: the rule finds it, k = −1 matching better than k = 0
by 0.0274 ± 0.0006 over two windows (48.0 σ), in 1.3 s. That pair's first window alone must fail
the gate as unmeasured, and does. The same rows of each clip read a frame on are printed beside
the sweep (the margin at k = −1 is −0.0123 ± 0.0052 here and −0.0046 ± 0.0032 on clip 10), but
they are the sweep's own margins at k = +1 negated, with the same standard error, so they
are an identity and no control: before the fix round the note called them one (the review's R9).

**A part of a frame.** A whole-frame sweep can't see a part of a frame, so the test also
regresses the seam's rigid terms on lens 0's turn; the slope is the offset in frames, recorded
and held to nothing. Lens 1 (block 1, track 0) is late by −0.072 ± 0.071 of a frame on this
clip, over 40 frames, and by 0.154 ± 0.153 on clip 10, over 60: zero within about one standard
error on both.

**What it says.** No offset was found. Nothing points at a k other than 0; on the clip with
fast turns k = 0 is lowest in every window; and the part-frame slope is zero within its
error. But nothing is decided at 5 σ either, so P-TRK's pixel half stays open, and two things
stand in the way of reading more into it:

- The sweep unwraps its strips under a geometry and trusts it, here the provisional row. A
  relative rotation that is off about the axis the camera turns about reads as a part of a
  frame. On a synthetic turning file read under another composition than the one it was drawn
  under, k = +1 beat k = 0 (the control of cli's `rig_fit_decodes_the_frames_it_names`). So a
  k other than 0 here would not by itself have been an offset, and the slope above carries
  the row's error with the camera's.
- The windows are few, four and six, and σ is their spread. The rule asks for 5 σ of a mean
  over that many.

Cost: 852.0 s by the test's clock (852.2 s wall, 1368.0 s of user CPU and 108.8 s of system),
peak 1511 MiB. Its first whole run, on 2026-11-28 under the plan's rule and without the
controls, took 941.5 s (956 s wall, 1514 s of user CPU), peak 1463 MiB, while other builds
shared the box.
