# The fit on clip 8 (the tripod beside a wall), and the X5's row

M3.6, 2026-11-28, in the cloud (Tier 2c: 4 cores, 15 GB, the dev profile, software decode).
Clip 8 is `VID_20261022_165829_00_008.insv`: 966 frames of 2 × 3840² at 29.97 fps, the camera
standing still under a porch, with walls about 1.5 m off and a drive, a garage and trees at 3 m
and beyond (`docs/SAMPLES.md` clip 8). It stands in for take 14, with clip 10 as its second
scene, so what it gives is provisional (M3 plan 8.6). This note holds the first run, from the
placeholder; the entry it wrote into the table of cameras
(`crates/camera/src/insta360/known.rs`); what the entry doesn't settle; and the run from the
row itself, which the Tier 2c gate makes and which the row now holds under. `fit-clip10.md` and
`fit-clip9.md` are the other two clips. The first run, and clip 10's that it reads, were made
again on 2026-11-29 at `0510bea`, after M3.6's fix round, from the placeholder on the same
frames, alone on the box, and the gates were run that day at the same commit: the numbers below
are those runs'.

## The command

```
rig-fit VID_20261022_165829_00_008.insv --frames 0:300:30 --kind wall --wall 1.5 --clutter 3:5 \
    --second fit-clip10.json --json fit-clip8.json --known-row
```

It was first run before `rig-fit` took `--note`, which `--known-row` now needs (below, "The run
from the row"); the rerun adds `--note docs/research/m3/fit-clip8.md`. The base geometry is the
table's row as it stood before the fit, the placeholder: reversed, canvas map C,
`EulerConv::PLACEHOLDER` (yaw about Y, pitch about X, roll about Z, in that order, roll offset
−90°), turn axis Y, the translation as stored, V6 read radial only, upright 0. (The rerun was
built with the table's row set back to the placeholder for that one build.)

| Run | Wall | User CPU | Peak memory |
|---|---|---|---|
| the fit, 10 frames (2026-11-29) | 126.4 s | 177.9 s | 2049 MiB |
| the same, the polish round (2026-11-29) | 117.4 s | 168.0 s | 2063 MiB |

The fit took 85.3 s of it: 62 unwraps of the strips in 74.1 s and 1196 predicted fields in
7.5 s. On 2026-11-28 it was run three times as the verdict changed (below), at 126.9 s, 133.2 s
and 134.0 s (the last 188.6 s of user CPU and 1953 MiB, the fit 89.9 s of it); the report's
numbers were the same each time, and only the entry moved. M3.6's polish round ran it again
from the placeholder, after clip 10's run (169.7 s), to print the row's evidence for people
(below): the fit took 79.4 s of it, the same 62 unwraps in 68.7 s and 1196 predicted fields in
7.0 s, and clip 10's report is the fix round's number for number but for its version and the
entry's words.

## The entry

```rust
binding: Binding::Reversed,
canvas: CanvasMap::C,
extrinsics: Extrinsics::Stored(EulerConv {
    axes: [Axis::Z, Axis::Y, Axis::X],
    order: [Angle::Yaw, Angle::Pitch, Angle::Roll],
    signs: [Sign::Plus, Sign::Plus, Sign::Minus],
    roll_offset: QuarterTurn::Minus90,
}),
turn: TurnAxis::Y,
tz: TranslationConv::AsStored,
upright: QuarterTurn::Zero,
generation: Generation::V6,
v6: V6Reading::RADIAL_ONLY,
status: Status::Provisional,
```

Its evidence, since M3.6's polish round, is the verdict's sentence for people as the rerun
from the placeholder prints it for the row, pasted as printed:

```
On stand-in clips, a wall and a turn: the lenses stitch; the lens order is indistinguishable at
the seam; the V6 reading, the lens angles, V3 or V6, the translation and up and down are open.
Provisional until takes 14 and 15. docs/research/m3/fit-clip8.md
```

(one line in the row). It names no count, so the run from the row prints the same words
(below). Beside it the entry holds the rules' full text, its `ruling`, which `rig-fit` prints:
from the placeholder as from the row (below) but for Q6's, "best of 2 classes, not decisive,
with the simplest of the 108 of its 576 members the second scene's class holds too". Before,
the first run printed the verdict's sentence ending in "rig-fit's report" and the path its
`--json` file was written to, a scratch path of the machine it ran on, and the row took a
summary written by hand, "best of 2 classes on clips 8 and 10, not decisive; provisional until
takes 14 and 15", with this note's path; from the review's R17 to the polish round it held the
rules' full text as the run from the row printed it.

It is stitchable: the gross rule held on both clips (stage G's best band NCC 0.65 here and 0.72
on clip 10, at least 0.6). Nothing else is decisive, so each value is its rule's redirect or
the best candidate.

Against the placeholder it differs in how the stored angles compose: yaw about Z, pitch about
Y and roll about X with the roll negated, where the placeholder has yaw about Y, pitch about X
and roll about Z, each as stored. The order, the −90° roll offset, the turn about Y, the
binding, the map, the translation and the reading are the placeholder's. Its predicted
relative rotation is (−0.30°, −179.90°, −1.00°) where the placeholder's is (−0.99°, −179.56°,
0.69°): 1.21° apart, of which 1.07° and 0.34° are tilts about X and Y, which neither clip
measures, and 0.44° is relative roll about Z, which clip 10 measures to 0.010° (stage F's σ on
its first run's frames) and clip 8 doesn't. So a stitch under the row differs from one under
the placeholder by about 1.2° at the seam, about 23 px at 3840² across it. Which is nearer the
camera is not known: the row is the member the two clips' best reversed classes agree on, and
take 14 measures the tilts.

At stage G the entry scores 0.6096 on this clip (rank 755 of the 1153 listed; the placeholder
0.6143, rank 554) and 0.7069 on clip 10 (rank 396; the placeholder 0.6943, rank 1137). It is a
member of this clip's reversed class (0.146 px) and of clip 10's best class (1.135 px, the
first of eight; the placeholder's is the last, at 4.85 px).

The rules that fired, seven:

- Gross, settled: held (the best stage-G NCC 0.65 and 0.72, at least 0.6).
- Q2b, redirected: indistinguishable at the seam, so Reversed is kept (best 0.15 px, runner-up
  0.46 px, σ 0.318 px, 5 of 5 sets).
- Q5, open: best of 21, not decisive, and the reading the classes were judged under is kept
  (RadialOnly; the best fails conditions 2 and 3, at 0.07 px against the runner-up's 0.09 px,
  0 of 5 sets, σ 0.318 px). The other V6 readings' predicted fields lie 1.4 px to 29.8 px from
  the best's, so they aren't 8.6's "not measurable", which asks that they all lie within
  0.05 px of it.
- Q6, open: best of 2 classes, not decisive, with the simplest of the 108 of its 576 members
  the second scene's class holds too (it fails condition 2; the member is the best Reversed
  class's, the binding kept; best 0.11 px, runner-up 0.15 px, σ 0.155 px, 5 of 5 sets).
- V3 or V6, redirected: V6, the one field 136 = 4 marks in use (the question is take 14's; V6
  0.46 px, V3 0.61 px, 2 of 5 sets).
- tz, redirected: AsStored, the physical prior, before Q4 is settled (CameraCentre ranks first
  with the sectors' median q 1.93 m⁻¹; 0.37 px against 0.46 px).
- Up and down, redirected: open at Zero, which keeps the base's up and down (0 of 4 quarter
  turns pass the horizon rule).

## The frames

Frames 0, 30 and 60 count as turning: lens 0's turn to the next frame is small (0.055°, 0.013°,
0.027°) but its standard error is 0.075°, 0.023° and 0.020°, at or over the 0.02° that "at
rest" allows. Someone walks through the picture in the clip's first seconds. The seven frames
from 90 on are at rest, and the five sets hold them: 90 and 240, 120 and 270, 150, 180, 210.

| Frame | Turn | Set | Valid | Informed | Median NCC | a0's se | c0's se |
|---|---|---|---|---|---|---|---|
| 0 | 0.055° ± 0.075° | none | 50 | 12 | 0.56 | 76° | 3.9° |
| 30 | 0.013° ± 0.023° | none | 53 | 11 | 0.53 | 376° | 17.6° |
| 60 | 0.027° ± 0.020° | none | 23 | 9 | 0.91 | 5.3° | 0.34° |
| 90 | 0.017° ± 0.015° | 0 | 24 | 9 | 0.93 | 1.8° | 0.30° |
| 120 | 0.002° | 1 | 29 | 10 | 0.88 | 4.3° | 0.21° |
| 150 | 0.003° | 2 | 24 | 9 | 0.91 | 8.3° | 0.94° |
| 180 | 0.002° | 3 | 26 | 10 | 0.93 | 3.0° | 0.54° |
| 210 | 0.002° | 4 | 28 | 10 | 0.89 | 2.4° | 0.41° |
| 240 | 0.004° | 0 | 26 | 9 | 0.89 | 8.8° | 1.07° |
| 270 | 0.001° | 1 | 28 | 9 | 0.88 | 5.9° | 0.69° |

Against the synthetic floors (D65's "that the floors suit footage"): the planted file of
`rig_fit_reports_a_planted_insv` gives 70 to 71 valid bins a frame, as many informed, at a median
NCC of 0.95, and term standard errors of 0.028° to 0.046°, as the review measured it at
`2657325`; that is taken under the table's row, which binds and reads otherwise than the file
was planted, so it is no noise floor. Here 9 to 12 bins of 72 pass the information floor, 24 to
29 are valid on the frames at rest, and no term's standard error is under 0.088° (0.093° on the
frames at rest), about twice the planted file's worst: the terms are finite and not measured. The informed bins lie in 5 sectors on one
side and 3 on the other (below), an arc on each side of the ring, which D65's table puts at
tens of times one bin's noise for a0. The run sets no dark floor, and the report counts no bin
as part sky or dark; the porch's open side shows sky in some bins, which nothing tells apart
from the rest. No setting was changed for footage.

## Stage G

4608 candidates, 2304 dropped, 2304 scored on frames 90 and 120; the best band NCC is 0.6518 and
1152 survive. The first three are one reading (axes X, Z, Y, signs − − +, roll offset −90°, turn
about Y) in three orders, at a relative rotation of (−0.70°, 178.86°, 0.29°). The placeholder
ranks 554th of the 1153 listed, at 0.6143. The NCC is 0.6501 at rank 10, 0.6359 at 100, 0.6167
at 500, 0.6024 at 1000 and −0.46 for the last.

## Stages F and J

Stage F's median residual is 0.214 px at 3840², and it determines nothing:

| Parameter | Value | σ |
|---|---|---|
| rotation about X | 0.85° | 2.34° |
| rotation about Y | 4.15° | 50.4° |
| rotation about Z | −0.64° | 10.7° |
| centre, x | −30.4 px | 106 px |
| centre, y | 22.4 px | 467 px |

Each σ is the spread over the five sets, twenty to three hundred times the standard error. All
three rotations are undetermined, the relative roll with the tilts: (1, 0, 0), (0, 1, 0) and
(0, 0, 1). On a clip whose depth is free in each sector the two tilts always are; the roll is
lost here to the few bins. So the fine class is open, and the gross class is too.

There are two classes, of 576 members each: every survivor of stage G, by its binding.

| Class | Residual | Sets | Wins | Binding | Its simplest member |
|---|---|---|---|---|---|
| 0 | 0.109 px | 0.16, 0.34, 0.28, 0.35, 0.20 | 5 | direct | axes Y X Z, yaw pitch roll, signs + + +, roll offset 0, turn X |
| 1 | 0.146 px | 0.21, 0.49, 0.44, 0.64, 0.28 | 0 | reversed | the same; the class holds the placeholder and the entry |

A class holds the candidates that agree in the directions stage F determines, and here it
determines none, so the 576 candidates of a binding are one class whatever rotation they
predict: the placeholder at (−0.99°, −179.56°, 0.69°), the class's simplest member at (−0.99°,
−179.90°, −0.30°) and the entry at (−0.30°, −179.90°, −1.00°) all fit to 0.146 px, their
difference taken up by the sectors' depth. Clip 8 can't rank one composition of the stored
angles against another, nor one binding against the other (0.109 px against 0.146 px at a σ
of 0.155 px).

Condition 1's parallax allowance is 0.1203° on this clip, from the stated 1.5 m and 3 to 5 m
(the review's F019). σ is 0.318 px for the questions of one class and 0.155 px for Q6, each of
stage J's judged fit (for Q6, the best class's): the larger of the spread over the sets, the
median over the bins of each bin's mean's standard error, and the floor of 0.05 px. The spread
sets the first; the bins' standard error sets the second, where class 0's spread is 0.083 px.
Every judged question passes condition 1 and fails condition 2.

The V6 readings, with the class fixed (residual, and its part along the seam):

| Reading | Residual | Along |
|---|---|---|
| d6, d5 as a tangential pair, d9 first, the prism terms interleaved | 0.070 px | 0.070 px |
| the same with d7 first | 0.092 px | 0.091 px |
| V6 radial only (the row's) | 0.460 px | 0.455 px |
| V3 | 0.608 px | 0.572 px |
| the worst of the 21 | 0.940 px | 0.929 px |

The best reading wins none of the five sets against the runner-up. The same pair of terms leads
on clip 10 (with the extension there), which is worth a look on take 14 and nothing more.

## The questions

Each judged question against the decisiveness rule's three conditions: the best answer's
residual at most 3 σ plus the allowance; the runner-up's at least the larger of twice the best,
the best plus 5 σ and the best plus 0.3 px; and the best winning at least 4 of the 5 sets.

| Question | Best | Runner-up | Sets won | Conditions 1, 2, 3 | |
|---|---|---|---|---|---|
| Gross | NCC 0.6518 | | | its own rule | settled |
| Q2b, the binding | reversed, 0.146 px | direct, 0.460 px | 5 of 5 | holds, fails, holds | open |
| Q5, the V6 reading | d6 d5, d9 interleaved, 0.070 px | the same with d7 first, 0.091 px | 0 of 5 | holds, fails, fails | open |
| Q6, the class | class 0 (direct), 0.109 px | class 1 (reversed), 0.146 px | 5 of 5 | holds, fails, holds | open |
| V3 or V6 | V6, 0.460 px | V3, 0.608 px | 2 of 5 | holds, fails, fails | open |
| tz | camera centre, 0.375 px | as stored, 0.460 px | 5 of 5 | holds, fails, holds | open |
| Up and down | none | | | its own rule | open |

Q2b and Q6 lean opposite ways on the binding, each by less than its σ (0.31 px at 0.318 px,
0.04 px at 0.155 px). Q2b takes the leading class's
member, which is bound directly, as stage J fits it with the centres held (0.460 px, the fit
the readings and tz are judged from too), and fits the same member bound the other way again
(0.146 px). Q6 ranks the classes as each fits with the undetermined directions held, and there
the direct class leads, 0.109 px to 0.146 px. Nothing but the gross rule is decisive.

## The scale: map A against map C (the review's F017)

With the translation as stored and the rotation held, the sectors' q under each canvas map (in
m⁻¹; sector k covers 15° of the ring from 15k°):

| Canvas map | Sector: q | Least | Median | Flag |
|---|---|---|---|---|
| A | 8: 1.784, 9: 1.310, 10: 1.390, 11: 1.758, 13: 2.383 | 1.310 | 1.758 | suspect: the farthest sector, 9, is at 1.310 m⁻¹, above 1 m⁻¹ |
| B | 8: 1.777, 9: 1.314, 10: 1.393, 11: 1.761, 13: 2.389 | 1.314 | 1.761 | suspect, as A |
| C | 0: −0.281, 1: 0.232, 2: 0.923 | −0.281 | 0.232 | suspect: sector 0 lies behind infinity at −0.281 m⁻¹ |

The stated depths are 0.67 m⁻¹ for the wall and 0.2 to 0.33 m⁻¹ for what else stands in view.
Under A and B nothing lies farther than 0.76 m, where the note has a drive and a garage in
view. Under C one sector lies behind infinity. So both maps are flagged, and the clip doesn't
rank A against C: each row has bins on one side of the ring only (sectors 8 to 13 under A and
B, 0 to 2 under C, since a bin's validity moves with the map), eight sectors of 24 in all, and
on such an arc q trades against the rotation that is held. The test
`a_wall_fitted_at_the_wrong_scale_is_flagged` shows the flag working on a planted room with
all 24 sectors: there A against C moves the median by 1.19 m⁻¹ and the wrong map is the one
flagged. Here the entry keeps C, the base's, as 8.6's row says for stand-in clips, and the
scale stays suspect under both until take 14. The fit's own depths, with the tilts free, are
3.0, 2.98 and 3.0 m⁻¹ in sectors 0 to 2 (at the bound of 3) and −0.82 to 2.44 m⁻¹ in sectors 8
to 13: not physical either.

## What the entry doesn't settle

- **The class.** Clip 8 puts every candidate of a binding in one class, so by itself it would
  give that class's simplest member (the fewest minus signs, the placeholder's axes and order,
  the least roll offset): no roll offset and a turn about X, a twin of nothing the clips
  measured. Clip 10 does tell rotations apart, a little, by the relative roll: its best
  reversed class, at 1.14 px, holds 108 members, and the entry is the simplest of those that
  this clip's reversed class holds too, the first as this clip lists them among equals. That
  is 8.6's "the simplest member the two scenes agree on". Clip 10's ranking isn't decisive (it
  fails condition 2, σ 2.289 px, four sets of five), and its class is 108 members wide: its own
  first member, with the yaw negated in place of the roll, predicts (0.30°, −179.90°, 1.00°),
  1.32° from the entry, 1.27° of it tilt. Take 14 settles the class; until then the tilts are
  unmeasured and a stitch may show the seam off by a degree.
- **The binding.** Reversed is kept because the seam doesn't tell the two apart (0.15 px
  against 0.46 px at σ 0.318 px). Stage J's best class on this clip is the direct one. Take 15
  settles it.
- **The scale** (above), **the translation** (camera centre ranks first on both clips, never
  by the margin), **the V6 terms past d4**, and **V3 against V6** (clip 10 prefers V3, 0.41 px
  to 1.90 px; clip 8 prefers V6, 0.46 px to 0.61 px).

## Up and down, and record 2

The horizon rule passes no quarter turn on stage G's best candidate at frame 90: the plane of
most contrast lies 61.5° off level at 0 and 180° and 86.2° at ±90°, with the upper hemisphere
over the lower at 0.85, 0.97, 1.04 and 1.18. Under a porch roof the brightest great circle is
the roof's edge, not a horizon. The rule is asked of take 14, outdoors.

Two faults showed on this run, and the verdict was changed for each before the row was
written:

- The first run wrote the simplest member of the direct class, bound the other way round,
  with `upright` 0: no roll offset and a turn about X, a quarter turn about Z round from the
  placeholder. Its stitch of this clip lay on its side. With no turn picked the fit had given
  every candidate the same quarter turn, and the rule's redirect wrote 0. The fit now carries
  the base's nadir to every candidate where the rule picks no turn, and the entry keeps the
  turn its member takes from that (`a_rule_that_picks_no_turn_keeps_the_bases_up_and_down`).
- The second run wrote the same member at −90°, upright, and still the simplest of 576 that
  clip 8 can't tell apart, in the class clip 10 ranks last. The two clips had named classes of
  different bindings (direct here, reversed on clip 10), so they shared no member. The member
  is now taken from the best class of the binding Q2b's rule keeps
  (`the_member_is_of_the_binding_kept`), which gave the entry above, at `upright` 0.

So up and down is the placeholder's, kept and not measured: the entry's rig holds the
placeholder's nadir at no quarter turn.

The camera's thumbnail (record 2) registers 14.92° from our stitch of frame 0 under stage G's
best candidate, by a rotation of (−13.76°, −1.12°, −5.66°) at an NCC of 0.810: the two disagree,
by 14.9° against 8.6's 1°. Record 2 is never fitted to, and with the rule open the verdict
doesn't read it.

Under the row itself the Tier 2c gate `samples_thumbnail_orientation` measures 14.50°, by
(−13.07°, −0.88°, −6.23°) at an NCC of 0.807. As the orchestrator settled it on 2026-11-29, the
gate holds that rotation to a tilt about a horizontal axis: its twist about the vertical must be
under 1°, and the tilt is printed and not judged. The twist is −0.880° and the tilt 14.478°
about (−0.899, 0, −0.437): **the gate passes**, in 10.2 s (peak 1706 MiB). Its controls, our
stitch turned a quarter turn about the vertical (+89.12°) and with its lenses swapped
(+179.22°), each fail the 1°. Under the next upright, Plus90, the registration is 84.88°, a
twist of +11.65° and a tilt of 84.23°. Thirteen of the degrees are a tilt about X, and the
camera stands tipped. The file's own accelerometer rests at (−0.972,
−0.218, −0.110) g for the whole clip: gravity lies 14.13° from its nearest axis, 12.6° and 6.3°
off it in the other two. (Record 3, read for this note by a scratch script from the layout in
`docs/formats/insta360.md` 3.4; nothing in the repository reads it yet.) The registration's
13.07° and 6.23° are those two angles to half a degree. So record 2 is the camera's stitch
levelled by gravity, and ours isn't levelled, which is why the gate judges the twist alone:
what is left after the tilt is about a degree, 0.9° of it a heading the accelerometer doesn't
give, and that is the twist it holds under 1°. In the stills below the far horizon sits about 10°
above the picture's equator, as it would.

## The run from the row (the Tier 2c gate)

`rig_fit_clip8_10_provisional` (cli's `tier2_fit`) fits the clips as the table stands. `rig-fit`
starts from the table's row, so once the row above was written the base of a run was no longer
the placeholder. The gate scans clip 10 at every 15th frame and fits it on ten of the frames at
rest that finds (0, 120, 135, 165, 360, 450, 465, 480, 495 and 945; `fit-clip10.md`), fits this
clip on the same ten frames as above with that report as its second scene, and holds the
table's row to the entry.

It did not hold at first:

| Run | Base | At rest here | Classes here | Its entry |
|---|---|---|---|---|
| the first, above | the placeholder | 7 | 2 | the row |
| the gate | the row | 8 | 8 | yaw about Y, pitch about Z, roll about X, none negated, roll offset −90°, turn Y |
| the gate | that entry | 7 | 2 | yaw about Y, pitch about X, roll about Z, none negated, no roll offset, turn X, `upright` −90° |
| the gate, after the change below | the row | 8 | 8 | the row |

Started from its own entry the fit stepped off it, twice, for two reasons.

- Which frames are at rest is read under the base. Frame 60's turn is 0.018° ± 0.019° under
  the row, 0.027° ± 0.020° under the placeholder and 0.027° ± 0.021° under the second entry,
  against a limit of 0.02° on each number: at rest under the row alone. With eight frames at
  rest stage F measures the relative roll and stage J tells eight classes apart; with seven it
  measures nothing, and the 576 candidates of a binding are one class.
- Of the members it may take the verdict took the simplest, and the row isn't the simplest of
  its class. From the row, the best reversed classes of the two clips (108 members here, 336
  on clip 10 on the gate's frames) both hold the row and a member with no angle negated, and
  the entry was that one. From it the classes were the two wide ones again, and the entry was
  the simplest of all 576: no roll offset, a quarter turn about Z round, which its `upright`
  undoes.

So no row was the entry of its own run. The verdict now keeps the base's own member where the
base is one of the members it may take, and takes the simplest otherwise
(`a_fit_that_starts_from_a_member_keeps_it`): a class's members are what the fit can't tell
apart, so nothing it found moves the base off itself. With that the run from the row writes
the row, and the gate passes (its run of 2026-11-29 at `0510bea`: 724.2 s by its own clock,
1204.0 s of user CPU, peak 2540 MiB; the two scans 141.9 s and 276.1 s, clip 10's fit 145.9 s,
clip 9's refusal 16.3 s and this clip's fit 128.1 s. Its first passing run, on 2026-11-28, took
728.7 s and 2431 MiB).

Since 2026-11-29 the gate's run of this clip names this note, `--note
docs/research/m3/fit-clip8.md`, which `--known-row` needs and which the entry's evidence ends
with, and the row's evidence is what a run prints, pasted as printed (the review's R17). Since
the polish round that is the verdict's sentence for people (above), and the gate's run from the
row prints it word for word as the rerun from the placeholder does: the gate passed on it
(705.3 s by its own clock, 1143.8 s of user CPU, peak 2685 MiB; the scans 139.0 s and 262.5 s,
clip 10's fit 141.3 s, clip 9's refusal 15.8 s and this clip's fit 130.6 s). Beside it the run
prints the rules' full text, the entry's `ruling`, which until then was the row's evidence:

```
8.6's rules, provisional on stand-in clips: gross held; Q2b indistinguishable at the seam, so
Reversed is kept; Q5 best of 21, not decisive, and the reading the classes were judged under is
kept; Q6 best of 8 classes, not decisive, with the base's own of its 108 members; V3 or V6 V6,
the one field 136 = 4 marks in use; tz AsStored, the physical prior, before Q4 is settled; up
and down open at Zero, which keeps the base's up and down. docs/research/m3/fit-clip8.md
```

The gate holds the row's evidence to the entry's word for word, as it holds the conventions,
so a run whose rules fire otherwise fails it until that row is pasted. The full text's counts
(8 classes, 108 members) are this run's, from the row, not the first run's (2 classes), and
they move with the frames at rest where no convention need: from the row with the first run's
report of clip 10 as its second scene, the same conventions print Q6 as "with the base's own of
the 24 of its 108 members the second scene's class holds too". The sentence for people names
none of them, so it moves only where a rule fires otherwise, the scenes differ or the note
does. A provisional entry whose evidence differs is "a different guess" to `check`'s
`provisional_geometry` (media's `superseded`), so the polish round's new words flag every
project made under the row once, its geometry the same (the fix round's review of R17); after
that a different evidence means a different reading of the rules, and a convention that moves
while every rule fires as before leaves the words, and those projects, as they are.

This leaves the gate holding less than it was written to hold. Any row that the best reversed
classes of both clips hold is now the entry of its own run, and on the gate's frames clip 10's
best reversed class holds the placeholder, the row and both entries above. What chose the row
among them is the first run, whose ten frames of clip 10 came from a scan of every third frame
and rank the row's class first of eight, the placeholder's last (`fit-clip10.md`). A base
outside those classes, or of the other binding, still fails the gate.

### This clip under the row

| Frame | Turn | Set | Valid | Informed | Median NCC |
|---|---|---|---|---|---|
| 0 | 0.069° ± 0.081° | none | 55 | 11 | 0.54 |
| 30 | 0.017° ± 0.025° | none | 54 | 12 | 0.53 |
| 60 | 0.018° ± 0.019° | 0 | 32 | 16 | 0.95 |
| 90 | 0.012° | 1 | 30 | 15 | 0.95 |
| 120 | 0.002° | 2 | 31 | 14 | 0.95 |
| 150 | 0.002° | 3 | 28 | 14 | 0.95 |
| 180 | 0.002° | 4 | 28 | 15 | 0.96 |
| 210 | 0.002° | 0 | 34 | 14 | 0.94 |
| 240 | 0.003° | 1 | 30 | 14 | 0.95 |
| 270 | 0.001° | 2 | 30 | 14 | 0.95 |

A frame's row is measured under the base. From frame 60 on, the row's strips give 14 to 16
informed bins at a median NCC of 0.94 to 0.96; the placeholder's gave 9 to 10 at 0.87 to 0.93
on the same frames (the table further up), and the second entry's 7 to 9 at 0.86 to 0.94. The
seam matches better under the row than under either. That is no rule of 8.6's and it is one
clip, but it is the one number here that sets the row apart from its neighbours.

Stage G scores frames 60 and 90: the best band NCC is 0.6133 (0.6518 on frames 90 and 120 in
the first run), the same reading first, and 1152 survive. Stage F's median residual is
0.183 px:

| Parameter | Value | σ |
|---|---|---|
| rotation about X | −0.18° | 0.69° |
| rotation about Y | 2.31° | 1.55° |
| rotation about Z | −0.49° | 0.19° |
| centre, x | −32.3 px | 7.3 px |
| centre, y | 9.8 px | 4.4 px |

The two tilts are undetermined, as on any clip whose depth is free in each sector; the relative
roll is measured, to 0.19°. The classes, within 0.375° about Z (stage J's max(0.05°, 3σ) there;
none about the tilts):

| Class | Residual | Wins | Binding | Members | Holds |
|---|---|---|---|---|---|
| 0 | 0.180 px | 2 | direct | 96 | |
| 1 | 0.237 px | 3 | reversed | 108 | the row, and the gate's first entry |
| 2 | 0.244 px | 0 | direct | 96 | |
| 3 | 0.270 px | 0 | reversed | 84 | |
| 4 | 0.362 px | 0 | direct | 192 | |
| 5 | 0.379 px | 0 | reversed | 192 | the placeholder |
| 6 | 0.553 px | 0 | reversed | 192 | |
| 7 | 1.011 px | 0 | direct | 192 | |

The questions, at a σ of 0.409 px (0.337 px for Q6), set in both by the bins' standard error
(the sets' spread is 0.288 px and 0.026 px), each passing condition 1 and failing condition 2:

| Question | Best | Runner-up | Sets won |
|---|---|---|---|
| Gross | NCC 0.6133 | | settled |
| Q2b, the binding | reversed, 0.172 px | direct, 0.641 px | 5 of 5 |
| Q5, the V6 reading | d6 d5 with the extension, d9 first by axis, 0.069 px | d5 d6, d7 first interleaved, 0.097 px | 3 of 5 |
| Q6, the class | class 0 (direct), 0.180 px | class 1 (reversed), 0.237 px | 2 of 5 |
| V3 or V6 | V3, 0.295 px | V6, 0.641 px | 5 of 5 |
| tz | camera centre, 0.114 px | as stored, 0.641 px | 5 of 5 |
| Up and down | none | | open |

Against the first run: the placeholder's class moved from the one class of its binding to
the fifth of eight; V3 now leads V6, where V6 led by 0.46 px to 0.61 px; and the best V6
reading is another one. None of it is decisive, and the rules fire as before, Q6's as "best of
8 classes, not decisive, with the base's own of its 108 members".

The sectors' q under the row, with the rotation held (the review's F017):

| Canvas map | Least | Greatest | Median | Sectors | Flag |
|---|---|---|---|---|---|
| A | 0.407 | 1.750 | 1.207 | 7 | physical |
| B | 0.411 | 1.759 | 1.208 | 7 | physical |
| C | 0.872 | 3.000 | 2.790 | 10 | physical |

No map is flagged now, where all three were under the placeholder. Against the stated 0.67 m⁻¹
for the wall and 0.2 to 0.33 m⁻¹ beyond it, A and B put the farthest sector at 2.5 m and C at
1.15 m, with two of C's sectors at the bound of 3 m⁻¹ and a third just under it. That leans to A or B over C, which is
the entry's map, and it isn't a ranking: the flag reads the farthest sector alone and fires on
none. Q4 stays take 14's.

The thumbnail registers as in the first run (14.92°, the same candidate), and the gain, ln of
track 1's lens over track 0's, is −0.019, −0.038 and −0.064 for R, G and B.

## Stills under the row

`spherecut frame` on this clip at 1 s (frame 29), `--projection equirect --size 2048x1024`,
decoded in software:

| Still | Drawn by | Wall | Peak memory |
|---|---|---|---|
| the stitch | the GPU path, on llvmpipe (LLVM 20.1.2, Mesa 25.2.8) | 5.9 s | 1055 MiB |
| the stitch, `--reference` | the CPU reference | 7.2 s | 1349 MiB |
| `--seam weights` | the GPU path, on llvmpipe | 5.2 s | 1112 MiB |
| `--seam weights --reference` | the CPU reference | 5.8 s | 1349 MiB |

The two stitches differ by 0.31 to 0.48 of an 8-bit code on average and by 4 at most, the two
weight pictures by 1 at most. The seams stand at 90° either side of the picture's middle.

The picture is the right way up: the porch's roof above, concrete below, a garage and trees in
the middle, a door and windows at the edges, a person left of the middle holding a sheet of
paper, and the white stand the camera sits on along the bottom.

**The wall's text (the review's F026).** 8.8 has the text on clip 8's wall read left to right
as the check that the stitch isn't mirrored. There is no text on a wall in this clip. The only
writing in view is the sheet in the person's hand, which shows as grey lines at 4096 × 2048,
not as letters. So the check can't be read here, and nothing on footage tests handedness yet:
the registration against the camera's thumbnail searches rotations alone and was never run on
a mirrored stitch. The matrix's `f026-mirrored` row holds on a planted file. What Pat can say
from memory would settle it: in the still, turning left from the garage leads past the post
and the car to the door.

**The seams.** At +90° the seam crosses lap siding about 1.5 m off. Under the row the boards'
lines run across it unbroken, the lower ones thickened by a pixel or two at 4096 × 2048. The
same frame stitched under the placeholder (`frame --geometry file=`) breaks every line there
into two strokes several pixels apart. At −90° the seam crosses the person's leg, nearer than
a metre, and both stitches show a ghost along its edge. The stitch is drawn for 2 m
(`distance_m`), so some of what shows is parallax under any geometry. This agrees with the
frames' rows above: the row's strips match better than the placeholder's on this clip.

## The gain (P-GAIN)

In the first run, ln of track 1's lens over track 0's in the band, for R, G and B: −0.0120,
−0.0365 and −0.0602, with a spread over the sets of 0.0032, 0.0017 and 0.0017. (Before the fix
round the report gave it between the blocks of the leading group's binding, unrecorded; on
this run block 1 was track 1's, so the numbers are the same.) Track 1's lens is 1 % to 6 % darker
in the band, bluest most, well outside the spread; on clip 10 the three were within 1.2 %. One lens faces the open
side of the porch here, so this is the scene's light as much as the lenses'.

## The image circle (U13)

From frame 0, `samples_image_circle_centre` (Tier 2c), in pixels from the picture's top-left
corner at 3840²:

| Track | Centre | ± | Radius | From C's point | From D's |
|---|---|---|---|---|---|
| 0 | (1918.02, 1909.64) | 1.11 | 1980.80 | 11.5 | 43.7 |
| 1 | (1954.10, 1911.61) | 3.08 | 1996.38 | 18.7 | 33.2 |

Both tracks read as A, B and C, not as D, each with 2.2 px to spare, and both standard errors
tell the points apart on each axis (6 of them are 6.7 and 18.5 px, against the 23.1 px they lie
apart). This clip carries the check: on clip 10 track 1's can't (`docs/formats/insta360.md`
4.4).
