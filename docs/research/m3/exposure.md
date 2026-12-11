# The exposure match on Pat's takes: P-GAIN's default, and the step at the seam on clips 9 and 10

M3.15, 2026-12-03, in the cloud (Tier 2c: 4 cores, 15 GB, the dev profile, software decode),
rerun in M3.15's fix round the same day. Two Tier 2c tests in export's `tests/tier2_exposure.rs`
read Pat's X5 takes through the exposure analysis (`export::analysis::analyse`) at the 4 Hz
instants with `Decoder::Auto`, on each take's master as an agent's analysis reads it (the window
prefers a verified LRV: see "The LRV against its master"), with the strips on the CPU
(`StripsOn::Cpu`), as Tier 2c requires. The window and agents take the strips on the GPU where
they have one; render's `the_estimators_ratio_agrees_on_gpu_and_cpu_strips`
(`crates/render/tests/dfish/seam.rs`) holds the GPU's ratio within 0.002 of the CPU's in each
channel on a planted pair, not on these takes. The tests give what P-GAIN (plan 4.3) reads of
every take, and so the exposure default; and the step across the seam before and after the
match on clip 9 (19.4's row), with the step after the LRV's track beside the master's on clips 9
and 10.

Every number below is from the fix round's two runs, made one at a time with nothing else
running on the box, both from commit `61f08cc` (the test file as that commit has it, on an
analysis whose Rule B skip is re-armed after each target: `3f9e40f`, `611a1b1` and `99242be`,
below): `exposure_step_after_match`, then `p_gain_on_pats_takes`, each with `SPHERECUT_TIER2=1`
and `SPHERECUT_SAMPLES` set. The exceptions are said as such: a few differences and counts; the
first runs' numbers, where the text sets one beside its rerun (M3.15's own runs, on the file as
`0f11ef6` had it for the step and as `f52c222` had it for P-GAIN); and the driver group's probes
of Rule B, which name their commits. Each analysis's `DecodeReport.path` was `software`
throughout. Since the fix round the analysis decodes frame 0 once (its first read sought back to
its open's frame and decoded it again), so each count of frames decoded under Rule A (the takes
at 29.97 and the twins) is 2 fewer than the first runs' (an LRV's, one decoder's, 1 fewer), and
is now the frames up to the last target plus 2. The ratios, moves, restarts, LRV and keyframe
differences and steps the reruns read are the first runs' to the digits printed; their times
are not.

The X5's row binds its lenses reversed (`Binding::Reversed`): calibration block 0 is the lens
of track 1, and block 1 the lens of track 0. The analysis stores L, ln of block 1's level over
block 0's, by channel; read by track, as the fit reports its gain (ln of track 1's lens over
track 0's), it is −L. Both are given.

## P-GAIN (`p_gain_on_pats_takes`)

```
SPHERECUT_TIER2=1 SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5 \
  cargo test -p spherecut-export --test tier2_exposure -- --ignored --exact \
  p_gain_on_pats_takes --nocapture
```

For each take and channel the ratio is the median of the raw per-sample L, and the moves the
standard deviation of the stored (smoothed) track over the take. 4.3's rule (3307-3310) sets
the default Off only where every channel of every take has a ratio under 1 % (|ratio| under
ln 1.01, 0.00995) and moves under 0.5 % (under ln 1.005, 0.00499), take 17 included; Auto
otherwise.

The rule's controls run first, on synth's planted twins (60 frames at 29.97, 9 samples each):
the twin of gains 1 reads a ratio by block of +0.0000, −0.0002 and −0.0004 and moves 0.0000,
and gives Off; the twin of block 1's gain 1.4849, 1.4142 and 1.4142 reads +0.3948, +0.3454 and
+0.3554 by block (−0.3948, −0.3454 and −0.3554 by track), moves 0.0000, and gives Auto; and
the twin of gains 1's own numbers, its red ratio moved ln 1.01 further from 0 ("+0.000000 moved
to +0.009950"), reads "Auto, not Off", as it must. That last control is the review's: the first
runs' was the two verdicts swapped, which no code could pass, and in the review's run with the
push taken out the control passed and failed the test. The twins' phase took 4.454 s.

| Take | Rate (fps) | Samples (every n) | Ratio by block: R, G, B | By track: R, G, B | Moves: R, G, B |
|---|---|---|---|---|---|
| 004 (`clip1_8k30`) | 29.97 | 17 (every 7) | +0.0426, +0.0706, +0.0799 | −0.0426, −0.0706, −0.0799 | 0.0062, 0.0069, 0.0080 |
| 005 (`clip2_8k25`) | 25 | 20 (every 6) | +0.0473, +0.0856, +0.1078 | −0.0473, −0.0856, −0.1078 | 0.0060, 0.0056, 0.0074 |
| 006 (`clip3_5k7_60`) | 59.94 | 13 (every 15) | +0.0283, +0.0498, +0.0921 | −0.0283, −0.0498, −0.0921 | 0.0103, 0.0128, 0.0187 |
| 007 (`clip4_4k120`) | 119.88 | 20 (every 30) | +0.0297, +0.0541, +0.0844 | −0.0297, −0.0541, −0.0844 | 0.0030, 0.0023, 0.0035 |
| 008 (`tripod_seam`) | 29.97 | 138 (every 7) | +0.0120, +0.0383, +0.0669 | −0.0120, −0.0383, −0.0669 | 0.0058, 0.0058, 0.0083 |
| 009 (`handheld_flips`) | 29.97 | 272 (every 7) | −0.0186, −0.0164, −0.0100 | +0.0186, +0.0164, +0.0100 | 0.0246, 0.0303, 0.0347 |
| 010 (`slow_turns`) | 29.97 | 139 (every 7) | −0.0206, −0.0053, −0.0071 | +0.0206, +0.0053, +0.0071 | 0.1576, 0.2094, 0.1652 |

Take 17 (`shade_to_sun`) has no file yet: "take 17 (shade_to_sun) has no file yet:
samples-roles.toml names it once Pat's take is in", not measured.

**The default is Auto**, over the seven takes measured: "the default over the 7 takes
measured: Auto". Every take's ratio passes ln 1.01 in at least one channel, from −0.1078
(005, blue, by track) to +0.0206 (010, red), and every take but 007 moves past ln 1.005 in
every channel, 010 most (0.1576, 0.2094 and 0.1652). The test names what sets it: each of
004's, 005's and 006's three ratios and three moves; 007's three ratios; 008's three ratios
and three moves; 009's three ratios and three moves; 010's red ratio and its three moves.
004 to 007 hold 13 to 20 samples each, three to five 1 s windows, so their moves are weak
evidence; 008, 009 and 010 hold 138, 272 and 139. The lenses' order is not fixed either: by
track, track 1's lens is the darker on 004 to 008, bluest most, and the lighter on 009 and
010.

The fit measured the gain of 008 and 010 at rest (M3.6, not rerun here). `fit-clip8.md`
(527-531): "ln of track 1's lens over track 0's in the band, for R, G and B: −0.0120, −0.0365
and −0.0602, with a spread over the sets of 0.0032, 0.0017 and 0.0017", beside this
analysis's −0.0120, −0.0383 and −0.0669 by track over the whole take. `fit-clip10.md`
(291-293): "+0.0121, −0.0029, −0.0000, with a spread over the sets of 0.0026, 0.0076,
0.0026", beside +0.0206, +0.0053 and +0.0071 here: the median over a take whose stored track
has a standard deviation of 0.1576 to 0.2094 as the camera turns.

## The restarts

A segment of the track restarts at each of record 4's shutter steps past `STEP_LN` (0.05 in
|Δ ln s|), at the first sample whose frame reaches it. Every take's first segment starts at
sample 0, which is no restart.

| Take | Restarts (samples) | At (s) |
|---|---|---|
| 004 | none | |
| 005 | none | |
| 006 | none | |
| 007 | none | |
| 008 | none | |
| 009 | 47, 48, 52, 58, 59, 64 | 10.978, 11.211, 12.145, 13.547, 13.780, 14.948 |
| 010 | 63, 69, 73, 109, 132, 136 | 14.715, 16.116, 17.050, 25.459, 30.831, 31.765 |

Six restarts on each of 009 and 010, and none on 004 to 008. Both runs read the same restarts
on 009 and 010, and so do their LRVs' analyses. No take lost a target: every list of lost
targets is empty.

## Rule B's skip on 006 and 007

Above 30 fps the driver catches up past non-reference frames (Rule B): before each target it
asks the decoder to skip what nothing refers to until half a frame before it, and since M3.15's
fix round it asks again after each catch-up's end (below). The bound the test holds is frames
decoded under 60 % of the frames up to the last target, both lenses (every other frame of the
5.7K60 and 4K120 masters is a non-reference TSA_N, `docs/design/m3-plan.md:122-124` and 4128).
Its control forces Rule A on 006 (`AnalysisFault::rule_a_always`), which must not decode under
60 %.

| Take | Rate (fps) | Every n | Frames up to the last target | Decoded | Share | The bound | Analysis |
|---|---|---|---|---|---|---|---|
| 006 | 59.94 | 15 | 362 | 202 | 55.8 % | held | 14.412 s |
| 007 | 119.88 | 30 | 1142 | 580 | 50.8 % | held | 18.049 s |
| 006 under Rule A (control) | 59.94 | 15 | 362 | 364 | 100.6 % | fails, as it must | 15.281 s |

Rule B holds its bound on both takes: "Rule B decoded 55.8 % of the frames up to its last
target, under 60 %" on 006 and 50.8 % on 007. The skip saves 162 of the 364 frames 006 decodes
under Rule A (a difference), and its analysis took 14.412 s against the control's 15.281 s.
These are the counts the driver group's probes read at this box's 5 frame threads (below).

### The first run's miss

In M3.15's first run, on the file as `f52c222` had it and before the re-arm, Rule B missed its
bound on both takes: 006 decoded 256 of its 362 frames (70.7 %) and 007 688 of 1142 (60.2 %),
and the test failed on that alone, as it should ("Rule B's skip missed its bound of under
60 %"); 006 under Rule A decoded 366 there (frame 0 twice).

Why it fell short, as the review read the code: media's decoder lifted the skip once a packet
at or after the target was sent (`skip_nonref_before`'s doc, `crates/media/src/decode.rs`),
and nothing re-armed it until the next catch-up. On n frame threads FFmpeg hands out packet
p's frame only as packet p + n − 1 is sent (`ErrorPlace`'s doc in the same file), so the n − 1
packets after the target's went in unskipped until its frame came out, and one more after
them, which the reader sends to hold the frame after the one it hands out (`fill_pending`,
`crates/media/src/seek.rs`): n packets in all after each target's, 5 on this box's 4 cores.
The skip was re-armed late: at the next target's catch-up.

### Re-armed after each target (M3.15's fix round)

The analysis now asks the decoder to skip again after each catch-up's end
(`spherecut_media::backend::RearmSkip`, set on `VideoRequest::rearm_skip` by
`export::analysis` under Rule B alone; the export's and playback's requests leave it off).
Every packet after the one that ends the catch-up is sent with `AVDISCARD_NONREF` until one
whose pts reaches the catch-up's time plus the least gap between targets, so that the next
target's own packet is never skipped so. It does so only in a stream that doesn't reorder its
frames, one whose decoder holds back none (`has_b_frames`, read at each catch-up's end) and
whose parameters say none (`video_delay`): in one that reorders, a non-reference B-frame at
the target can come after a later frame in decode order and would be skipped, and the frame
lost. Such a stream catches up as before. A frame after the one handed out may have been
skipped, so a read that isn't the next catch-up, or one to a time not past every packet
skipped so, seeks back to just after the frame handed out before decoding on.

The X5's masters don't reorder: the decoder gave (0, 0) for `has_b_frames` and `video_delay`
on 006's and 007's, at the open and after a catch-up (`ffprobe` gives `has_b_frames=0` for
both lenses' streams). Their LRVs, H.264 at 29.97 and read under Rule A, give (2, 2).

Run on 006 and 007 by a probe of the analysis alone, as `p_gain_on_pats_takes` counts it (the
dev profile, `Decoder::Auto`, whose path the probe didn't print and which was software in
every earlier run on this box, strips on the CPU, timed around `analysis::analyse`), on the
code of the fix round's 3f9e40f and 611a1b1, with the frame threads FFmpeg picks on this box: 5,
its 4 cores plus one (by thread count below):

| Take | Frames up to the last target | Decoded | Share | The bound | Analysis (three runs) |
|---|---|---|---|---|---|
| 006 | 362 | 202 | 55.8 % | held | 15.558, 18.785 and 13.726 s |
| 007 | 1142 | 580 | 50.8 % | held | 21.040, 17.450 and 16.743 s |
| 006 under Rule A (control) | 362 | 364 | 100.6 % | fails, as it must | 15.384 and 13.816 s |
| 007 under Rule A | 1142 | 1144 | 100.2 % |  | 18.362 and 18.149 s |

In the second and third runs, which read both rules, the ratios Rule B read equal Rule A's,
sample by sample, on both takes: the re-armed skip lost no target and read no other frame. The
decode's CPU fell where the wall time didn't: in the third run 006's analysis took 19.95 s of
user CPU (1.49 s sys) under Rule B against 28.05 s (1.44 s) under Rule A, at 13.726 against
13.816 s, and 007's 23.55 s (0.80 s) against 35.42 s (0.98 s), at 16.743 against 18.149 s. The
box ran other work beside the first two runs (a load of about 4 before the second), so their
times spread by 5 s. On odin's hardware path, where the decoder runs one thread, neither the
miss nor the re-arm's gain is measured.

#### By frame threads

The shares above hold at this box's 5 frame threads, not at every count. FFmpeg picks its
cores plus one, at most 16. A later probe of the same analysis read both takes with the
decoder's threads set (`VideoRequest::threads`, through a switch the probe added to
`export::analysis` and took out again; the code of the driver group's review fix, whose
change to `FfmpegVideo::catch_up` leaves Rule B's reads as they were), one run each, the
ratios equal to Rule A's sample by sample in every run:

| Take (gap between targets) | Frame threads | Decoded, re-armed | Share | Decoded, not re-armed | Share |
|---|---|---|---|---|---|
| 006 (15 frames), 362 up to the last target | 5 | 202 | 55.8 % | 256 | 70.7 % |
| | 9 | 206 | 56.9 % | | |
| | 16 | 232 | 64.1 % | 364 | 100.6 % |
| 007 (30 frames), 1142 up to the last target | 5 | 580 | 50.8 % | 688 | 60.2 % |
| | 9 | 584 | 51.1 % | | |
| | 16 | 590 | 51.7 % | 878 | 76.9 % |

At 16 threads 006 misses the bound again, at 64.1 %. The skip ends at the next target's time
(its span, the least gap between targets), and with more frame threads than 006's gap of 15
frames the frame caught up to comes out only after the next target's packet has gone in, which
ends the skip. The packets sent after it to hold the frame after the one handed out, and the
next catch-up's first packet, which lifts that catch-up's skip, then all go in whole before the
next catch-up arms the skip again. 007's gap of 30 frames is wider than 16 threads, so it holds
at every count read. A box with 15 or more logical CPUs decodes in software on 16 threads:
odin, whose lens renderer runs on 16 (`docs/perf.md`'s `bench_render_lens_x5_like_pair`),
would, on any take that falls to software decode. A skip that knows the stride, one that
skips on past the next catch-up's first packet and spares the next target's own packet alone,
would close it; it isn't built.

## The LRV against its master

Where a take's LRV verifies, `p_gain_on_pats_takes` analyses it too (`prefer_lrv`, as the
window's job asks) and reads both tracks at the master's sample times. A difference past
ln 1.005 is flagged.

| Take | LRV's analysis | Frames decoded | Largest \|ΔL\|: R, G, B | |
|---|---|---|---|---|
| 004 | 2.548 s | 114 | 0.0027, 0.0017, 0.0039 | within ln 1.005 |
| 005 | 2.888 s | 116 | 0.0044, 0.0026, 0.0040 | within ln 1.005 |
| 006 | 2.093 s | 93 | 0.0037, 0.0041, 0.0018 | within ln 1.005 |
| 007 | 2.893 s | 142 | 0.0043, 0.0047, 0.0029 | within ln 1.005 |
| 008 | 16.688 s | 961 | 0.0018, 0.0023, 0.0025 | within ln 1.005 |
| 009 | 31.982 s | 1899 | 0.0341, 0.0249, 0.0189 | flagged, past ln 1.005 |
| 010 | 17.634 s | 968 | 0.0118, 0.0074, 0.0075 | flagged, past ln 1.005 |

The LRV's track keeps within ln 1.005 of its master's on 004 to 008 and passes it on 009, by
0.0341 at most (red), and on 010, by 0.0118 (red): the two takes whose tracks restart and
move most. These runs don't say why. The LRV's samples are placed at their master's clip
times (D72's departures: the LRV's clip time taken as its master's), so an offset between the
two files' times would show most where the track moves fast; these runs don't check it.

### The step after the LRV's track

The window analyses the LRV where it verifies, so on clips 9 and 10 the window's track is the
LRV's, not the master's an agent reads. `exposure_step_after_match` analyses each of the two
takes' LRV as the window's job asks it (`prefer_lrv`, here with its strips on the CPU), in
34.309 s on 009 (1899 frames decoded) and 16.900 s on 010 (968), and reads the step after its
track at the master's midpoints, in the same walk as the step after the master's (below). The
fix round settled the rule: the window keeps its preference for a verified LRV if, on 009 and
on 010, the step's p95 after the LRV's track is at most 0.25 LSB above the master's and under
the gains-off p95; if either take missed it, the window would not switch until the review
asked Pat. The test records the verdict and gates nothing on it (`lrv_kept`, held by
`the_lrv_track_is_kept_within_a_quarter_lsb_under_gains_off` and its two controls).

| Take | Windows | Gains off, p95 | The master's track: p95 (σ) | The LRV's: p95 (σ) | The LRV's less the master's by window: mean (sd) | Windows above the master's | Most above | The preference |
|---|---|---|---|---|---|---|---|---|
| 009 | 63 | 10.135 LSB | 9.281 (6.061) | 9.256 (6.127) | −0.025 (0.180) | 25 | +1.031 (11 to 12 s) | kept, at 9.256 (−0.025) |
| 010 | 32 | 25.416 LSB | 20.543 (10.630) | 20.475 (10.643) | −0.068 (0.133) | 9 | +0.118 (7 to 8 s) | kept, at 20.475 (−0.068) |

Both takes keep it: "the window's preference for a verified LRV (E4), recorded: clip 9 kept;
clip 10 kept". The LRV's track leaves the step's p95 0.025 LSB under the master's on 009 and
0.068 under on 010. Window by window the two differ most on 009 among its restarts: in 11 to
12 s the LRV's leaves 40.579 LSB against the master's 39.548 (+1.031), in 12 to 13 s 0.364
over it, and in 14 to 15 s and 15 to 16 s 0.319 and 0.372 under it; elsewhere on 009 within
0.32 LSB, and on 010 within 0.58 (19 to 20 s, 0.578 under).

## Keyframes alone

The keyframes' track (`Frames::Keyframes`) beside the 4 Hz one at the keyframes' times. The
design offers keyframes alone to no one until every take, take 17 among them, is within ln
1.005 of its 4 Hz track (plan 16 (4799-4801) and 4.3 (3307)); no take is, so they stay offered
to no one.

| Take | Keyframes | Apart (frames) | Time | Frames decoded | Largest \|ΔL\| |
|---|---|---|---|---|---|
| 004 | 2 | 60 | 4.860 s | 10 | 0.0537, not under ln 1.005 |
| 005 | 3 | 50 | 7.228 s | 14 | 0.0277, not under ln 1.005 |
| 006 | 2 | 120 | 2.727 s | 10 | 0.0133, not under ln 1.005 |
| 007 | 5 | 120 | 3.016 s | 22 | 0.0122, not under ln 1.005 |
| 008 | 17 | 60 | 26.022 s | 70 | 0.0153, not under ln 1.005 |
| 009 | 32 | 60 | 48.112 s | 130 | 0.0965, not under ln 1.005 |
| 010 | 17 | 60 | 25.876 s | 70 | 0.2348, not under ln 1.005 |

## The step at the seam on clip 9 (`exposure_step_after_match`)

```
SPHERECUT_TIER2=1 SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5 \
  cargo test -p spherecut-export --test tier2_exposure -- --ignored --exact \
  exposure_step_after_match --nocapture
```

The test reads the step across the seam (`render::seam::gain::seam_step`: by channel, the mean
over the kept pixels of the sRGB-encoded difference between the two lenses at the stitch's own
rays, in 8-bit display LSB, the worst channel taken) at the midpoints between the analysis's
samples, before the match (gains off) and after it (the stored track at that time). It takes
each disjoint 1 s window's p95 of those steps, from the clip's start, and their mean, standard
deviation (sd) and standard error (se = sd / √n). σ is the window spread, plan 16's "each p95
with its σ over disjoint 1 s windows" (4828-4829) and 4.1 rule 3's floor: the test writes it as
the larger of se and sd, which with se = sd / √n is always sd. The gate the rule would set is
"under 2 LSB" where p95 + 3σ is 2 or less, else a floor at p95 + 3σ. It records every number
on Pat's takes and gates none: it fails only where a control passes, an analysis doesn't run,
or clip 9, or clip 10 where it has a file, gives fewer than two windows.

First, on synth's planted twin (60 frames at 29.97, block 1's gain 1.4849, 1.4142 and 1.4142
by channel) and its LRV (192 px halves, lossless), which have no misregistration and no
parallax, so that the step they leave is the match's alone:

| | Samples | Frames decoded | Step before, p95 | After the master's track | After the LRV's | The track negated | The LRV's halves swapped | Windows | Gate |
|---|---|---|---|---|---|---|---|---|---|
| the twin | 9, every 7 frames | 116 of the 114 up to the last target | 22.067 LSB | 0.065 LSB (0.0650) | 0.035 LSB (0.0353) | 43.860 LSB | 43.969 LSB | 2 | under 2 (σ 0.000) |

Its controls fail as they must: with the gains off the step's p95, 22.067 LSB, isn't under 2;
its two windows, [0.0650, 0.0650], set "under 2", and with the first pushed 2 LSB up, [2.0650,
0.0650], they set a floor at 5.308 instead (the review's control, which replaced one a single
window could never pass, whatever the analysis did); the track negated doubles the step, 43.860
LSB against 22.067; and the LRV read with its halves swapped (`AnalysisFault`'s
`lrv_halves_swapped`), its track 0.7916, 0.6934 and 0.7137 from the master's, leaves 43.969 LSB.
Its analysis took 0.931 s, its LRV's 0.771 s (0.720 s swapped), its 8 midpoints 3.664 s (363701
kept pixels at the first), the phase 6.917 s, at a peak of 233908 KiB (0.22 GiB).

Clip 9 (`handheld_flips`, 119119/1875 s, 63.53 s, at 30000/1001 fps; opened in 2.129 s) was
analysed on the master with its strips on the CPU, as an agent's analysis reads it, not the
window's: the window reads clip 9's verified LRV, whose track differs from the master's by up to
0.0341 (above), so the step after the match below is measured with the master's track, and the
LRV's beside it. The master's analysis: 272 samples, every 7th frame, counts [272, 272, 544,
3798] (samples done, of total, frames out and frames decoded; 3798 frames decoded of the 3796 up
to the last target, both lenses), decode path software, no target lost, in 381.862 s (the walk
381.107 s, its strips about 197.757 s). Record 4's shutter steps restart the track at samples
47, 48, 52, 58, 59 and 64, at 10.978, 11.211, 12.145, 13.547, 13.780 and 14.948 s (the first
segment starts at sample 0): six restarts in four seconds, and none before or after them. The
step was walked at the 271 midpoints in 429.178 s (333412 kept pixels at the first), over 63
whole 1 s windows before the clip's end, one step past the last of them left out and no window
empty.

| | Windows | p95 (mean of the windows') | se | sd | σ | The gate the rule would set |
|---|---|---|---|---|---|---|
| before the match (gains off) | 63 | 10.135 LSB | | 6.409 | | |
| after, by the master's track | 63 | 9.281 LSB | 0.764 | 6.061 | 6.061 | a floor at 27.46397546170691 LSB |
| after, by the LRV's track | 63 | 9.256 LSB | 0.772 | 6.127 | 6.127 | |

By window, p95 in LSB, before the match and after it by the master's track and by the LRV's:

| Window (s) | Before | Master's | LRV's | Window (s) | Before | Master's | LRV's | Window (s) | Before | Master's | LRV's |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 to 1 | 15.228 | 12.935 | 12.752 | 21 to 22 | 8.428 | 9.151 | 9.088 | 42 to 43 | 5.156 | 5.041 | 5.139 |
| 1 to 2 | 13.245 | 11.129 | 10.922 | 22 to 23 | 8.345 | 7.466 | 7.472 | 43 to 44 | 4.409 | 4.346 | 4.438 |
| 2 to 3 | 9.915 | 8.188 | 8.038 | 23 to 24 | 8.418 | 7.340 | 7.370 | 44 to 45 | 3.740 | 3.725 | 3.813 |
| 3 to 4 | 12.503 | 10.407 | 10.394 | 24 to 25 | 9.006 | 7.873 | 7.911 | 45 to 46 | 6.009 | 6.348 | 6.341 |
| 4 to 5 | 17.316 | 17.042 | 17.018 | 25 to 26 | 7.712 | 6.439 | 6.463 | 46 to 47 | 5.206 | 4.981 | 5.069 |
| 5 to 6 | 21.109 | 19.113 | 18.982 | 26 to 27 | 6.567 | 4.994 | 4.982 | 47 to 48 | 6.210 | 6.478 | 6.483 |
| 6 to 7 | 18.525 | 15.977 | 15.794 | 27 to 28 | 6.343 | 4.682 | 4.691 | 48 to 49 | 5.850 | 6.072 | 6.091 |
| 7 to 8 | 12.311 | 11.396 | 11.371 | 28 to 29 | 7.382 | 5.451 | 5.482 | 49 to 50 | 6.306 | 6.231 | 6.244 |
| 8 to 9 | 17.358 | 15.914 | 15.913 | 29 to 30 | 9.595 | 7.257 | 7.241 | 50 to 51 | 9.083 | 8.853 | 8.837 |
| 9 to 10 | 11.860 | 11.069 | 11.053 | 30 to 31 | 8.183 | 5.629 | 5.569 | 51 to 52 | 8.358 | 7.936 | 7.855 |
| 10 to 11 | 23.531 | 22.745 | 22.873 | 31 to 32 | 13.609 | 10.325 | 10.015 | 52 to 53 | 7.910 | 7.395 | 7.292 |
| 11 to 12 | 39.958 | 39.548 | 40.579 | 32 to 33 | 15.063 | 12.040 | 11.723 | 53 to 54 | 7.844 | 7.248 | 7.087 |
| 12 to 13 | 7.792 | 7.444 | 7.808 | 33 to 34 | 3.307 | 4.756 | 4.825 | 54 to 55 | 6.836 | 6.252 | 6.193 |
| 13 to 14 | 30.707 | 27.499 | 27.472 | 34 to 35 | 3.586 | 4.128 | 4.151 | 55 to 56 | 6.606 | 5.904 | 5.874 |
| 14 to 15 | 10.978 | 11.099 | 10.780 | 35 to 36 | 4.711 | 3.859 | 3.859 | 56 to 57 | 4.270 | 3.570 | 3.530 |
| 15 to 16 | 15.828 | 15.850 | 15.478 | 36 to 37 | 5.983 | 4.825 | 4.834 | 57 to 58 | 12.544 | 11.100 | 11.113 |
| 16 to 17 | 8.583 | 8.356 | 8.205 | 37 to 38 | 7.901 | 6.600 | 6.515 | 58 to 59 | 12.112 | 10.764 | 10.771 |
| 17 to 18 | 8.489 | 7.947 | 7.805 | 38 to 39 | 4.809 | 4.267 | 4.234 | 59 to 60 | 6.943 | 7.776 | 7.560 |
| 18 to 19 | 10.376 | 9.676 | 9.518 | 39 to 40 | 2.689 | 3.312 | 3.277 | 60 to 61 | 10.223 | 9.241 | 9.268 |
| 19 to 20 | 13.616 | 13.867 | 13.890 | 40 to 41 | 4.189 | 4.357 | 4.343 | 61 to 62 | 11.431 | 10.121 | 10.145 |
| 20 to 21 | 10.800 | 10.131 | 10.076 | 41 to 42 | 5.515 | 5.602 | 5.658 | 62 to 63 | 10.084 | 7.668 | 7.580 |

Clip 9 is recorded, not gated (plan 16, 19.4): p95 10.135 to 9.281 LSB. The rule's floor would
be 27.46 with σ = sd, or 11.57 with σ = se; both lie above the gains-Off p95 of 10.135, so
neither would fail with the match off. Paired by window, the match lowers the step by a mean
0.853 LSB (se 0.131), and 13 of 63 windows rose.

The test prints the same: "the rule would set Floor(27.46397546170691), a floor above the
gains-off p95 of 10.135: the step with the match off keeps it too, so on this take it would
hold nothing", and "paired by window, the match lowers the step's p95 by a mean 0.853 LSB (sd
1.036, se 0.131); 13 of 63 windows rose, by up to 1.449" (window 33 to 34: 3.307 to 4.756).
σ here is the window spread, sd; se's floor, 11.57, is 9.281 + 3 × 0.764 (a sum). Which of
the two take 17's rule takes is Pat's to answer, in M3.15's slice note.
What stays, 9.281 LSB at p95 and up to 39.548 in one window (11 to 12 s, among the restarts), is
not what a gain can take out. The step measures every difference across the seam, not exposure
alone: on a handheld clip that turns and flips, the two lenses' misregistration and the
parallax of whatever is nearer than the stitch's 2 m count in it, and this run doesn't part them
from what is left of the exposure. The planted twin, with neither, is left at 0.065 LSB.

Clip 10 (`slow_turns`, 121121/3750 s, 32.30 s; opened in 2.049 s) is read the same way for the
LRV's rule (19.4's row names clip 9 and take 17, not clip 10): the master's analysis, 139
samples every 7th frame, counts [139, 139, 278, 1936] (1936 decoded of the 1934 up to the last
target), no target lost, in 186.126 s (the walk 185.383 s, its strips about 97.363 s); its
track restarts at samples 63, 69, 73, 109, 132 and 136, at 14.715, 16.116, 17.050, 25.459,
30.831 and 31.765 s (the first segment starts at sample 0); the step at 138 midpoints walked in
232.399 s (341409 kept pixels at the first), over 32 whole windows, one step left out and none
empty. With gains off its p95 is 25.416 LSB (sd 15.917); after the master's track 20.543 (se
1.879, sd 10.630), after the LRV's 20.475 (se 1.881, sd 10.643). The rule would set a floor at
52.43251810259086, above the gains-off p95, so it would hold nothing here either. Paired by
window, the match lowers the step by a mean 4.873 LSB (sd 8.652, se 1.529), and 7 of 32 windows
rose, by up to 10.341 (19 to 20 s: 12.731 to 23.072).

| Window (s) | Before | Master's | LRV's | Window (s) | Before | Master's | LRV's |
|---|---|---|---|---|---|---|---|
| 0 to 1 | 13.931 | 13.326 | 13.137 | 16 to 17 | 33.455 | 31.533 | 31.635 |
| 1 to 2 | 6.419 | 7.093 | 7.068 | 17 to 18 | 31.313 | 27.983 | 28.037 |
| 2 to 3 | 8.482 | 10.549 | 10.531 | 18 to 19 | 14.337 | 16.885 | 16.708 |
| 3 to 4 | 13.878 | 9.555 | 9.516 | 19 to 20 | 12.731 | 23.072 | 22.494 |
| 4 to 5 | 34.369 | 23.719 | 23.631 | 20 to 21 | 43.737 | 29.224 | 29.296 |
| 5 to 6 | 38.853 | 31.141 | 31.046 | 21 to 22 | 64.768 | 39.166 | 39.222 |
| 6 to 7 | 22.042 | 18.944 | 18.801 | 22 to 23 | 48.667 | 20.574 | 20.554 |
| 7 to 8 | 5.987 | 5.121 | 5.240 | 23 to 24 | 48.244 | 20.898 | 20.911 |
| 8 to 9 | 10.740 | 9.491 | 9.380 | 24 to 25 | 45.375 | 29.815 | 29.792 |
| 9 to 10 | 13.927 | 12.795 | 12.693 | 25 to 26 | 22.387 | 21.835 | 21.777 |
| 10 to 11 | 16.253 | 14.774 | 14.696 | 26 to 27 | 19.572 | 19.852 | 19.840 |
| 11 to 12 | 25.109 | 23.206 | 23.118 | 27 to 28 | 20.943 | 21.297 | 21.282 |
| 12 to 13 | 35.708 | 31.795 | 31.618 | 28 to 29 | 24.628 | 22.733 | 22.768 |
| 13 to 14 | 17.704 | 13.439 | 13.163 | 29 to 30 | 45.816 | 41.350 | 41.284 |
| 14 to 15 | 12.799 | 9.083 | 8.836 | 30 to 31 | 49.119 | 44.845 | 44.815 |
| 15 to 16 | 3.506 | 4.494 | 4.519 | 31 to 32 | 8.494 | 7.790 | 7.801 |

Take 17 (`shade_to_sun`), the take 19.4 names for the step, has no file yet; the test reports
it not measured ("take 17 (shade_to_sun) has no file yet: samples-roles.toml names it once
Pat's take is in").

The test took 1291.881 s (real 1292.121 s, user 2304.596 s, sys 142.158 s): the twin's phase
6.917 s, clip 9's 847.488 s and clip 10's 437.476 s, at a peak of 1461156 KiB (1.39 GiB)
resident, reached by the end of clip 9's phase. M3.15's first run read clip 9 alone, without
its LRV, in 745.160 s.

## The costs on this box

The dev profile, the CPU alone, software decode, one test at a time with nothing else
running. An analysis's time is the driver's whole run; the walk is its decoding and its
strips. The test estimates the strips' share from the times of the decoders' frames (after
each pair, the gap to lens 0's next frame less the gap lens 1 takes for its own next one),
and calls the rest of the walk the decode. Frames decoded count both lenses. 006's and 007's
rows are Rule B's, re-armed after each target.

| Take | Analysis | Walk | Strips (about) | Decode (about) | Frames decoded | The take's phase |
|---|---|---|---|---|---|---|
| the twin of gains 1 | 1.793 s | 1.688 s | 0.772 s | 0.916 s | 116 |  |
| the twin of block 1's gain | 0.827 s | 0.744 s | 0.649 s | 0.095 s | 116 |  |
| the planted twin, in `exposure_step_after_match` | 0.931 s | 0.816 s | 0.663 s | 0.153 s (the rest of the walk) | 116 |  |
| 004 | 23.353 s | 22.566 s | 11.391 s | 11.175 s | 228 | 32.986 s |
| 005 | 25.224 s | 24.514 s | 13.784 s | 10.729 s | 232 | 38.567 s |
| 006 | 14.412 s | 13.990 s | 5.184 s | 8.806 s | 202 | 35.141 s |
| 007 | 18.049 s | 17.805 s | 4.921 s | 12.884 s | 580 | 24.488 s |
| 008 | 188.920 s | 188.168 s | 97.302 s | 90.865 s | 1922 | 234.179 s |
| 009 | 374.239 s | 373.465 s | 194.908 s | 178.557 s | 3798 | 455.403 s |
| 010 | 204.515 s | 203.744 s | 106.783 s | 96.960 s | 1936 | 249.311 s |
| clip 9 in `exposure_step_after_match` | 381.862 s | 381.107 s | 197.757 s | 183.350 s (the rest of the walk) | 3798 | 847.488 s, with its LRV's 34.309 s and the step's walk of 429.178 s |
| clip 10 in `exposure_step_after_match` | 186.126 s | 185.383 s | 97.363 s | 88.020 s (the rest of the walk) | 1936 | 437.476 s, with its LRV's 16.900 s and the step's walk of 232.399 s |

`p_gain_on_pats_takes` took 1074.530 s by its own clock (real 1075.874 s, user 1825.535 s,
sys 118.731 s), at a peak of 1452164 KiB (1.38 GiB) resident, reached by the end of 009's
phase (1416996 KiB by the end of 004's); each take's phase adds its LRV's and its keyframes'
analyses (above), and 006's its Rule A control, 15.281 s. M3.15's first run of it, with Rule
B's skip as it was then, took 1231.141 s (real 1231.544 s).

Clip 9 was analysed twice the same way from the same commit, in 381.862 s by
`exposure_step_after_match` (the strips about 197.757 s, the rest of the walk 183.350 s) and in
374.239 s here (194.908 s and 178.557 s), within 2 %. M3.15's first runs read it in 330.929 s
and 447.121 s (the strips about 174.623 and 280.787 s); nothing else ran beside any of the
four, and this note doesn't say why those two differ. The decode alone, 178.557 and 183.350 s
here, is near the 151 s the plan costs clip 9's decode at in software (MEDIA-11, plan 5304);
the strips, made here on the CPU for every 7th frame, are about as long again.

## What odin is expected to show (unmeasured)

None of this was measured on odin. The plan costs the analysis as the full decode it is
(MEDIA-11): clip 9's decode takes about 33 s on Vulkan Video there [C], against 151 s in
software. The window takes the strips on the GPU (the job's own `Gpu::beside`), which this
box has none of beyond lavapipe, so the strips' 194.908 and 197.757 s on clip 9 here are
expected to be small beside the decode there [C]; the design's estimate put the CPU's strips
at about 136 s [est]. `cargo xtask hw-test --no-tier1 --only p_gain_on_pats_takes` (and `--only
exposure_step_after_match`) runs these tests there with `Decoder::Auto`, so with K1's choice of
decoder, and with the strips on the CPU as here: it would measure odin's decode, and not its
GPU's strips.
