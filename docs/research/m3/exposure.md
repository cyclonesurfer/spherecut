# The exposure match on Pat's takes: P-GAIN's default, and the step at the seam on clip 9

M3.15, 2026-12-03, in the cloud (Tier 2c: 4 cores, 15 GB, the dev profile, software decode).
Two Tier 2c tests in export's `tests/tier2_exposure.rs` read Pat's X5 takes through the
exposure analysis (`export::analysis::analyse`) as the window runs it, on each take's master
with the strips on the CPU (`StripsOn::Cpu`, `Decoder::Auto`, `Frames::FourHz`): what P-GAIN
(plan 4.3) reads of every take, and so the exposure default; and the step across the seam
before and after the match on clip 9 (19.4's row). They ran one at a time, with nothing else
running on the box, on `tests/tier2_exposure.rs` as `0f11ef6` has it (`5b56568`, the next
commit, changes the app's tests alone): `exposure_step_after_match`, which began before
`5b56568` was made, and then `p_gain_on_pats_takes`, whose first run, at `5b56568`, stopped at
006 on Rule B's bound, below, before 007 to 010 were measured. Its second run is the one
reported: on the file as `f52c222` has it, which holds the bound until every take is measured
and changes nothing else, a run that began about two minutes before that commit was made, on
the text it commits (it panics at that commit's line 1256). Each analysis's `DecodeReport.path`
was `software` throughout. Every number below is as the two logs print it, but for a few
differences and counts, said as such. Each count of frames decoded under Rule A (the takes at
29.97 and the twins) holds frame 0 twice: the analysis's first read sought back to its open's
frame and decoded it again. From M3.15's fix round it reads on from the open, and each such
count is 2 fewer (an LRV's, one decoder's, 1 fewer); the tables keep the counts the logs
printed.

The X5's row binds its lenses reversed (`Binding::Reversed`): calibration block 0 is the lens
of track 1, and block 1 the lens of track 0. The analysis stores L, ln of block 1's level over
block 0's, by channel; read by track, as the fit reports its gain (ln of track 1's lens over
track 0's), it is −L. Both are given.

## P-GAIN (`p_gain_on_pats_takes`)

```
SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5 cargo test -p spherecut-export \
  --test tier2_exposure -- --ignored --exact p_gain_on_pats_takes --nocapture
```

For each take and channel the ratio is the median of the raw per-sample L, and the moves the
standard deviation of the stored (smoothed) track over the take. 4.3's rule (3049-3052) sets
the default Off only where every channel of every take has a ratio under 1 % (|ratio| under
ln 1.01, 0.00995) and moves under 0.5 % (under ln 1.005, 0.00499), take 17 included; Auto
otherwise.

The rule's controls run first, on synth's planted twins (60 frames at 29.97, 9 samples each):
the twin of gains 1 reads a ratio by block of +0.0000, −0.0002 and −0.0004 and moves 0.0000,
and gives Off; the twin of block 1's gain 1.4849, 1.4142 and 1.4142 reads +0.3948, +0.3454 and
+0.3554 by block (−0.3948, −0.3454 and −0.3554 by track), moves 0.0000, and gives Auto. The
twins' phase took 3.189 s. In these runs the control was the two verdicts swapped, which no
code could pass; the review replaced it with a perturbation of the twin of gains 1's own
numbers, its red ratio moved ln 1.01 further from 0, which must not read Off. Run on the twins
alone after the review (`SPHERECUT_SAMPLES` an empty folder, so that no take is measured and
the test ends at "no take measured"), the twins read as above and the control fed "+0.000000
moved to +0.009950" read "Auto, not Off", as it must, in a twins' phase of 2.824 s; with the
push taken out, the control passed and failed the test, "control ... did not fail (it passed,
with ())".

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
|Δ ln s|), at the first sample whose frame reaches it.

| Take | Restarts (samples) | At (s) |
|---|---|---|
| 004 | 0 | 0.000 |
| 005 | 0 | 0.000 |
| 006 | 0 | 0.000 |
| 007 | 0 | 0.000 |
| 008 | 0 | 0.000 |
| 009 | 0, 47, 48, 52, 58, 59, 64 | 0.000, 10.978, 11.211, 12.145, 13.547, 13.780, 14.948 |
| 010 | 0, 63, 69, 73, 109, 132, 136 | 0.000, 14.715, 16.116, 17.050, 25.459, 30.831, 31.765 |

No take lost a target: every list of lost targets is empty.

## Rule B's skip on 006 and 007

Above 30 fps the driver catches up past non-reference frames (Rule B): before each target it
asks the decoder to skip what nothing refers to until half a frame before it. The bound the
test holds is frames decoded under 60 % of the frames up to the last target, both lenses
(every other frame of the 5.7K60 and 4K120 masters is a non-reference TSA_N,
`docs/design/m3-plan.md:122-124` and 3870). Its
control forces Rule A on 006 (`AnalysisFault::rule_a_always`), which must not decode under
60 %.

| Take | Rate (fps) | Every n | Frames up to the last target | Decoded | Share | The bound |
|---|---|---|---|---|---|---|
| 006 | 59.94 | 15 | 362 | 256 | 70.7 % | missed |
| 007 | 119.88 | 30 | 1142 | 688 | 60.2 % | missed |
| 006 under Rule A (control) | 59.94 | 15 | 362 | 366 | 101.1 % | fails, as it must |

Rule B missed its bound on both takes, and the test failed on that alone, as it should: "Rule
B's skip missed its bound of under 60 %". The skip saved 110 of the 366 frames 006 decoded
under Rule A (a difference), and its analysis took 16.359 s against the control's 16.555 s.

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
times spread by 5 s. Rule A's counts are two fewer than before (364, not 366): frame 0 is no
longer decoded twice (the note's opening). On odin's hardware path, where the decoder runs one
thread, neither the miss nor the re-arm's gain is measured.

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

Where a take's LRV verifies, the test analyses it too (`prefer_lrv`, as the window does) and
reads both tracks at the master's sample times. A difference past ln 1.005 is flagged; the
window prefers the LRV, so a flag goes to review before the merge (design open question 31).

| Take | LRV's analysis | Frames decoded | Largest \|ΔL\|: R, G, B | |
|---|---|---|---|---|
| 004 | 2.078 s | 115 | 0.0027, 0.0017, 0.0039 | within ln 1.005 |
| 005 | 2.684 s | 117 | 0.0044, 0.0026, 0.0040 | within ln 1.005 |
| 006 | 2.375 s | 94 | 0.0037, 0.0041, 0.0018 | within ln 1.005 |
| 007 | 3.545 s | 143 | 0.0043, 0.0047, 0.0029 | within ln 1.005 |
| 008 | 18.394 s | 962 | 0.0018, 0.0023, 0.0025 | within ln 1.005 |
| 009 | 33.845 s | 1900 | 0.0341, 0.0249, 0.0189 | flagged, past ln 1.005 |
| 010 | 17.069 s | 969 | 0.0118, 0.0074, 0.0075 | flagged, past ln 1.005 |

The LRV's track keeps within ln 1.005 of its master's on 004 to 008 and passes it on 009, by
0.0341 at most (red), and on 010, by 0.0118 (red): the two takes whose tracks restart and
move most. This run doesn't say why. The LRV's samples are placed at their master's clip
times (open question 31), so an offset between the two files' times would show most where
the track moves fast; that guess is unchecked. The window analyses the LRV where it verifies,
so on clips 9 and 10 the window's track would differ from an agent's, which reads the
master, by those amounts at the master's sample times: the window's preference for the LRV
is put to review before the merge.

## Keyframes alone

The keyframes' track (`Frames::Keyframes`) beside the 4 Hz one at the keyframes' times. The
design offers keyframes alone to no one until every take, take 17 among them, is within ln
1.005 of its 4 Hz track (open question 20); no take is, so they stay offered to no one.

| Take | Keyframes | Apart (frames) | Time | Frames decoded | Largest \|ΔL\| |
|---|---|---|---|---|---|
| 004 | 2 | 60 | 5.444 s | 10 | 0.0537, not under ln 1.005 |
| 005 | 3 | 50 | 7.836 s | 14 | 0.0277, not under ln 1.005 |
| 006 | 2 | 120 | 2.861 s | 10 | 0.0133, not under ln 1.005 |
| 007 | 5 | 120 | 3.211 s | 22 | 0.0122, not under ln 1.005 |
| 008 | 17 | 60 | 31.550 s | 70 | 0.0153, not under ln 1.005 |
| 009 | 32 | 60 | 52.761 s | 130 | 0.0965, not under ln 1.005 |
| 010 | 17 | 60 | 28.034 s | 70 | 0.2348, not under ln 1.005 |

## The step at the seam on clip 9 (`exposure_step_after_match`)

```
SPHERECUT_SAMPLES=/home/user/spherecut-samples/insta360-x5 cargo test -p spherecut-export \
  --test tier2_exposure -- --ignored --exact exposure_step_after_match --nocapture
```

The test reads the step across the seam (`render::seam::gain::seam_step`: by channel, the mean
over the kept pixels of the sRGB-encoded difference between the two lenses at the stitch's own
rays, in 8-bit display LSB, the worst channel taken) at the midpoints between the analysis's
samples, before the match (gains off) and after it (the stored track at that time). It takes
each disjoint 1 s window's p95 of those steps, from the clip's start, and their mean, standard
deviation (sd) and standard error (se = sd / √n); σ is the larger of the two, which with
se = sd / √n is always sd. The gate the rule would set is "under 2 LSB" where p95 + 3σ is 2 or
less, else a floor at p95 + 3σ. It records, and fails only where a control passes, an analysis
doesn't run, or clip 9 gives fewer than two windows.

First, on synth's planted twin (60 frames at 29.97, block 1's gain 1.4849, 1.4142 and 1.4142
by channel), which has no misregistration and no parallax, so that the step it leaves is the
match's alone:

| | Samples | Frames decoded | Step before, p95 | After | The track negated | Windows | Gate |
|---|---|---|---|---|---|---|---|
| the twin | 9, every 7 frames | 118 of the 114 up to the last target | 22.067 LSB | 0.065 LSB (0.0650) | 43.860 LSB | 2 | under 2 (σ 0.000) |

Its controls fail as they must: with the gains off the step's p95, 22.067 LSB, isn't under 2;
the first window alone (0.0650) is unmeasured, since one window has no σ; and the track
negated doubles the step, 43.860 LSB against 22.067. Its analysis took 0.798 s, its 8
midpoints 2.450 s (363701 kept pixels at the first), the phase 3.924 s, at a peak of 261176
KiB (0.25 GiB).

Clip 9 (`handheld_flips`, 119119/1875 s, 63.53 s, at 30000/1001 fps; opened in 2.130 s) was
analysed as the window's analysis is, on the master with its strips on the CPU: 272 samples,
every 7th frame, counts [272, 272, 544, 3800] (samples done, of total, frames out and frames
decoded; 3800 frames decoded of the 3796 up to the last target, both lenses), decode path
software, no target lost, in 330.929 s (the walk 330.263 s, its strips about 174.623 s).
Record 4's shutter steps restart the track at samples 0, 47, 48, 52, 58, 59 and 64, at 0.000,
10.978, 11.211, 12.145, 13.547, 13.780 and 14.948 s: six restarts in four seconds, and none
before or after them. The step was walked at the 271 midpoints in 408.175 s (333412 kept
pixels at the first), over 63 whole 1 s windows before the clip's end, one step past the last
of them left out and no window empty.

| | Windows | p95 (mean of the windows') | se | sd | σ | The gate it sets |
|---|---|---|---|---|---|---|
| before the match | 63 | 10.135 LSB | | | | |
| after | 63 | 9.281 LSB | 0.764 | 6.061 | 6.061 | a floor at 27.46397546170691 LSB |

By window, p95 in LSB, before and after:

| Window (s) | Before | After | Window (s) | Before | After | Window (s) | Before | After |
|---|---|---|---|---|---|---|---|---|
| 0 to 1 | 15.228 | 12.935 | 21 to 22 | 8.428 | 9.151 | 42 to 43 | 5.156 | 5.041 |
| 1 to 2 | 13.245 | 11.129 | 22 to 23 | 8.345 | 7.466 | 43 to 44 | 4.409 | 4.346 |
| 2 to 3 | 9.915 | 8.188 | 23 to 24 | 8.418 | 7.340 | 44 to 45 | 3.740 | 3.725 |
| 3 to 4 | 12.503 | 10.407 | 24 to 25 | 9.006 | 7.873 | 45 to 46 | 6.009 | 6.348 |
| 4 to 5 | 17.316 | 17.042 | 25 to 26 | 7.712 | 6.439 | 46 to 47 | 5.206 | 4.981 |
| 5 to 6 | 21.109 | 19.113 | 26 to 27 | 6.567 | 4.994 | 47 to 48 | 6.210 | 6.478 |
| 6 to 7 | 18.525 | 15.977 | 27 to 28 | 6.343 | 4.682 | 48 to 49 | 5.850 | 6.072 |
| 7 to 8 | 12.311 | 11.396 | 28 to 29 | 7.382 | 5.451 | 49 to 50 | 6.306 | 6.231 |
| 8 to 9 | 17.358 | 15.914 | 29 to 30 | 9.595 | 7.257 | 50 to 51 | 9.083 | 8.853 |
| 9 to 10 | 11.860 | 11.069 | 30 to 31 | 8.183 | 5.629 | 51 to 52 | 8.358 | 7.936 |
| 10 to 11 | 23.531 | 22.745 | 31 to 32 | 13.609 | 10.325 | 52 to 53 | 7.910 | 7.395 |
| 11 to 12 | 39.958 | 39.548 | 32 to 33 | 15.063 | 12.040 | 53 to 54 | 7.844 | 7.248 |
| 12 to 13 | 7.792 | 7.444 | 33 to 34 | 3.307 | 4.756 | 54 to 55 | 6.836 | 6.252 |
| 13 to 14 | 30.707 | 27.499 | 34 to 35 | 3.586 | 4.128 | 55 to 56 | 6.606 | 5.904 |
| 14 to 15 | 10.978 | 11.099 | 35 to 36 | 4.711 | 3.859 | 56 to 57 | 4.270 | 3.570 |
| 15 to 16 | 15.828 | 15.850 | 36 to 37 | 5.983 | 4.825 | 57 to 58 | 12.544 | 11.100 |
| 16 to 17 | 8.583 | 8.356 | 37 to 38 | 7.901 | 6.600 | 58 to 59 | 12.112 | 10.764 |
| 17 to 18 | 8.489 | 7.947 | 38 to 39 | 4.809 | 4.267 | 59 to 60 | 6.943 | 7.776 |
| 18 to 19 | 10.376 | 9.676 | 39 to 40 | 2.689 | 3.312 | 60 to 61 | 10.223 | 9.241 |
| 19 to 20 | 13.616 | 13.867 | 40 to 41 | 4.189 | 4.357 | 61 to 62 | 11.431 | 10.121 |
| 20 to 21 | 10.800 | 10.131 | 41 to 42 | 5.515 | 5.602 | 62 to 63 | 10.084 | 7.668 |

The match lowers the window's p95 in 50 of the 63 windows and raises it in 13, by at most
1.449 LSB (window 33 to 34: 3.307 to 4.756); the mean of the windows' p95s falls by 0.854
LSB, from 10.135 to 9.281. What stays, 9.281 LSB at p95 and up to 39.548 in one window (11 to
12 s, among the restarts), is not what a gain can take out. The step measures every
difference across the seam, not exposure alone: on a handheld clip that turns and flips, the
two lenses' misregistration and the parallax of whatever is nearer than the stitch's 2 m
count in it, and this run doesn't part them from what is left of the exposure. The planted
twin, with neither, is left at 0.065 LSB. So clip 9 sets no gate of 2 LSB: the rule gives a
floor at p95 + 3σ, 27.46397546170691 LSB, as wide as the windows' spread (σ 6.061), and
19.4's row records it, as the test does, without gating on it.

Take 17 (`shade_to_sun`), the take 19.4 names for the step, has no file yet; the test reports
it not measured ("take 17 (shade_to_sun) has no file yet: samples-roles.toml names it once
Pat's take is in").

The test took 745.160 s (real 745.412 s, user 1310.304 s, sys 103.064 s), clip 9's phase
741.236 s, at a peak of 1446220 KiB (1.38 GiB) resident.

## The costs on this box

The dev profile, the CPU alone, software decode, one test at a time with nothing else
running. An analysis's time is the driver's whole run; the walk is its decoding and its
strips. The test estimates the strips' share from the times of the decoders' frames (after
each pair, the gap to lens 0's next frame less the gap lens 1 takes for its own next one),
and calls the rest of the walk the decode. Frames decoded count both lenses. 006's and 007's
rows are Rule B's before it was re-armed after each target (above).

| Take | Analysis | Walk | Strips (about) | Decode (about) | Frames decoded | The take's phase |
|---|---|---|---|---|---|---|
| the twin of gains 1 | 0.940 s | 0.841 s | 0.674 s | 0.167 s | 118 |  |
| the planted twin | 0.808 s | 0.725 s | 0.634 s | 0.090 s | 118 |  |
| 004 | 28.092 s | 27.223 s | 15.544 s | 11.679 s | 230 | 36.807 s |
| 005 | 29.909 s | 28.940 s | 17.856 s | 11.084 s | 234 | 41.925 s |
| 006 | 16.359 s | 15.742 s | 6.931 s | 8.812 s | 256 | 38.690 s |
| 007 | 19.198 s | 18.866 s | 6.734 s | 12.132 s | 688 | 27.523 s |
| 008 | 226.538 s | 225.608 s | 138.474 s | 87.133 s | 1924 | 278.973 s |
| 009 | 447.121 s | 446.194 s | 280.787 s | 165.407 s | 3800 | 534.896 s |
| 010 | 221.434 s | 220.353 s | 136.348 s | 84.005 s | 1938 | 269.137 s |
| clip 9 in `exposure_step_after_match` | 330.929 s | 330.263 s | 174.623 s | 155.640 s (the rest of the walk) | 3800 | 741.236 s, with the step's walk of 408.175 s |

`p_gain_on_pats_takes` took 1231.141 s by its own clock (real 1231.544 s, user 1897.960 s,
sys 138.623 s) at a peak of 1449404 KiB (1.38 GiB) resident, reached by the end of 004's
phase; each take's phase adds its LRV's and its keyframes' analyses (above), and 006's its
Rule A control, 16.555 s. Its first run, which stopped at 006, took 87.926 s (real; user
141.658 s, sys 8.980 s), and there 004 analysed in 23.256 s and 005 in 23.802 s.

Clip 9 was analysed twice the same way, in 330.929 s by `exposure_step_after_match` (the
strips about 174.623 s, the rest of the walk 155.640 s) and in 447.121 s here (280.787 s and
165.407 s): the decode's estimate is within 6 % and the strips' took 106 s more. Nothing else
ran beside either, and this note doesn't say why. The decode alone, 155.640 and 165.407 s, is near the
151 s the plan costs clip 9's decode at in software (MEDIA-11, plan 5046); the strips, made
here on the CPU for every 7th frame, double it or more.

## What odin is expected to show (unmeasured)

None of this was measured on odin. The plan costs the analysis as the full decode it is
(MEDIA-11): clip 9's decode takes about 33 s on Vulkan Video there [C], against 151 s in
software. The window takes the strips on the GPU (the job's own `Gpu::beside`), which this
box has none of beyond lavapipe, so the strips' 174.623 and 280.787 s on clip 9 here are
expected to be small beside the decode there [C]; the design's open question 6 put the CPU's
strips at about 136 s of clip 9 beyond its decode. `cargo xtask hw-test --no-tier1 --only
p_gain_on_pats_takes` (and `--only exposure_step_after_match`) runs these tests there with
`Decoder::Auto`, so with K1's choice of decoder, and with the strips on the CPU as here: it
would measure odin's decode, and not its GPU's strips.
