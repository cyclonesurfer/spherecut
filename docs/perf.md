# Performance

Measured numbers per machine, so regressions show up. Each row comes from a
`cargo xtask hw-test` report (release build), except rows marked "rerun, no
report"; the report's commit is in the table. The numbers are odin's and
huginn's; the GPU-less cloud workspace's software decode appears only as a
reference, at the end.

## Targets (from `docs/PROMPT.md`)

| Target | Measured by |
|---|---|
| The UI stays at display refresh even when decode falls behind | `gui_decode_behind` (D40): with decode held to 20 fps on the default path, and with VA-API's frames copied on the noisy 5.7K 10-bit clip, the UI must present 90% of its frames with a p99 of at most 1.5 refresh periods and no blocking call on the UI thread, and its control, a UI that waits for each decoded frame, must fail those gates (on odin at 0b3ab9b, in three samples, run 0 passed and the control failed as it must, and run 1 failed each time, presenting 74 to 78% of the UI frames at a UI p99 of 92.7 to 122.3 ms: [`odin-0b3ab9b4d0.md`](../hw-reports/odin-0b3ab9b4d0.md):1752-1754, [`odin-0b3ab9b-behind-2.md`](../hw-reports/odin-0b3ab9b-behind-2.md):232-234 and [`odin-0b3ab9b-125.md`](../hw-reports/odin-0b3ab9b-125.md):232-234; with the VA-API drain (D79) at 6675318 run 1 passed, presenting 0.995 at a UI p99 of 18.4 ms against 0.75 and 110.3 ms with it off in the same session, [`stall-followup-2026-11-12/report.md`](../hw-reports/stall-followup-2026-11-12/report.md):31-38, and then 3 of 3, presenting 0.994 to 0.995 at 18.1 to 18.5 ms, [`stall-tier2-2026-11-12/report.md`](../hw-reports/stall-tier2-2026-11-12/report.md):18-20; odin's results below); beside it the GUI smoke run's frame times (`gui_smoke`, from M1), decode keeping up; and since M3.10 `gui_smoke`'s stitched run of the X5's clip 8 (8K30, the view turned 90° onto the seam), which must present 99% of the UI frames expected after its first second with each pass's own work at a p99 under one refresh period and the interval's p99 at most 1.5 periods (D53's reading of "UI p99 within refresh"), stitched at every pass: pending odin |
| 5.7K30 raw or stitched footage plays in real time with hardware decode on odin and huginn | `bench_playback_realtime_5k7_8bit` and `bench_playback_realtime_5k7_10bit` (the gate, M1 slice 5), `bench_playback_stitched_samples`, `bench_samples_realtime_decode`, `bench_decode_hevc_4k_and_5k7`; the GUI smoke run from M1 slice 8; and since M3.10 `bench_playback_x5_stitched` (M3 plan 19.4), gated on the synthetic 2×2880² `.insv` at 29.97 played locked and stitched into 1920×1080 and 3840×2160 (both lenses on `Auto`'s hardware throughout, 0 dropped after the first second of 60 s in real time, and the GPU finishing 1.2 × 29.97 stitches or more in every full second of the unthrottled pass, one in flight, with no stall), with clip 3's 5.7K60 stitched rows recorded: pending odin |
| 8K30 plays in real time, at least on proxies | `bench_playback_x5_raw`'s `Vulkan (Auto, zero copy)` rows (the app's path on odin); its copy rows and `bench_playback_realtime_8k_8bit` (copy path only) are recorded; and the decode rows on 8K samples and their LRV proxies (`bench_samples_realtime_decode`); and since M3.10 `gui_smoke`'s stitched run of clip 8 at 8K30 (above) and `bench_playback_x5_stitched`'s recorded 8K30 rows of clip 1 stitched at both sizes; and since M3.14 `bench_playback_x5_stitched`'s clip 8 LRV case, the X5's 8K30 take played on its LRV as the app's proxy, stitched and gated at 0 dropped on `Auto`'s hardware kind (path B on odin, D42; VA-API's copy on huginn): pending odin |
| A random seek shows a frame in under ~150 ms on proxies | `bench_seek_latency` (M1 slice 2b), on the X5's LRV proxy among others; and since M3.14 `bench_seek_lrv_stitched`, clips 8's and 9's LRVs seeked as the app's proxy and stitched, gated at a p95 under 150 ms on path B: pending odin |
| Reframed 4K30 exports at or above real time with hardware encode on odin and huginn | `bench_export_4k30_vaapi` (the gate, M2.5: H.264 at High from the 5.7K clip at 30 fps or more; HEVC, the draft and the LRV's recorded) and `bench_export_vaapi_levels` (recorded); `gui_smoke`'s export while it plays (runs 0 to 2, D56); and since M3.11 `bench_export_4k30_from_insv`, the stitched export from a camera's pair at 5.7K30 and at 8K30 (the whole 5.7K30 twin of the perf pair and all of the X5's clip 8, flat 3840×2160 in H.264 at High through VA-API), gated at 30 fps or more over the whole export on each, huginn's rows pending huginn: pending odin |
| Frame caches are bounded, sized from available memory, configurable | the cache tests (M1, D34: `crates/playback/tests/cache.rs` and the unit tests in `crates/playback/src/budget.rs`) on any machine; on the hardware every playback benchmark plays under `Auto`'s budget, a quarter of `MemAvailable` within 512 MiB to 8 GiB, which `bench_playback_x5_raw` notes as each pass begins, and since M3.10 `bench_playback_x5_stitched` the same way, at each stitched pass (pending odin) |

## How the benchmarks work

Benchmarks are Tier 2 tests whose names start with `bench_`. Each one
calls `spherecut_testkit::bench::measure(name, unit, f)`, which runs `f`
once to warm up (file cache, GPU clocks), then `SPHERECUT_BENCH_RUNS` times
(default 3), and records the median, the minimum, the maximum and the
number of runs. `bench::record(name, value, unit)` records a single value
as one run.

Under `cargo xtask hw-test`, `SPHERECUT_BENCH_OUT` points at
`<cargo target dir>/hw-bench.tsv`. The target directory comes from
`cargo metadata`, so it follows `CARGO_TARGET_DIR` and `build.target-dir`.
hw-test deletes the file before the tests run, so it holds only this run's
numbers, and passes its path to the tests byte for byte. Each line is
`name`, `median`, `unit`, `min`, `max`, `runs`, tab-separated, with the
numbers at full precision. Outside hw-test the same line goes to stderr as
`BENCH ...`. Tier 2 tests run one at a time (`--test-threads=1`), so
benchmarks don't compete with other tests.

`bench::try_measure_latency(name, unit, batch)` is for latencies: `batch`
returns a batch of them (a seek's, say), and runs once to warm up, then
`SPHERECUT_BENCH_RUNS` times. It records two rows, `<name>: median` and
`<name>: p95`, each the median over the runs of that batch's median or
95th percentile (by nearest rank), with their range. So a row's spread
says how much the batches differ, not how much one seek differs from
another; the p95 row says that.

`bench::try_measure` is `measure` for a path that may fail, such as
Vulkan Video on a driver that can't decode the file: if the warm-up or
a run fails, nothing is recorded and the benchmark gets the error.
`bench::note(text)` and `bench::not_measured(name, reason)` write a line
that starts with `# ` instead, collapsed to one line, which the report
lists under its table as "Notes from the benchmarks". That is where a
row that has no result says why. Those lines are all a passing test
puts in the report: hw-test runs Tier 2 without `--nocapture`, so what
a passing test prints to stderr never reaches it, and a test whose
printed lines belong in the report notes them too.

The report's "## Memory" section (F094, since M3.11) gives the
machine's memory as `spherecut_testkit::memory::read` found it right
before the Tier 2 tests and right after them, around the Tier 2 run as
a whole and not each test: `MemAvailable` and `Cached` (from
`/proc/meminfo`), `compact_stall` and `thp_fault_fallback` (from
`/proc/vmstat`) and THP's `enabled` and `defrag` settings, each as
`MemoryRecord` prints it, "not read" where a field couldn't be read,
and the change over the run (`MemoryDeltas`). A run with no build reads
nothing and says so. The benchmarks that note the memory beside their
own rows (each playback run over each pass, the export benchmarks over
each run) do it in their notes.

The report's Benchmarks table has the columns Benchmark, Median, Range,
Runs and Spread. hw-test rounds the numbers to two decimals only for the
table, and works out Spread from the unrounded ones: (max − min) / median,
as a whole percentage. Over 10% the row is marked **unstable**, which
usually means the machine was busy or changing clocks. Spread shows "n/a"
when the median is 0 or less, and Range and Spread are empty for a single
run.

`--quick` builds the workspace in debug mode and leaves the benchmarks out
(`--skip bench_`): they appear in the Tier 2 table as "skipped: benchmark,
left out by `--quick`", and the Benchmarks section says it was skipped.

Current benchmarks:

- **`bench_decode_hevc_4k_and_5k7`**: decodes all 60 frames of a synthetic
  3840×1920 and 5760×2880 HEVC 8-bit clip, in software, on VA-API and on
  Vulkan Video, in frames per second. The VA-API and Vulkan Video numbers
  include copying each frame to system memory, which the render path will
  avoid later.
- **`bench_samples_realtime_decode`**: for each recording mode in
  `samples/`, takes the longest file, decodes up to ten seconds of all its
  video streams at once, one thread per stream as playback does, and
  reports the slowest stream as a multiple of real time (1.0 = just keeps
  up). An Insta360 X5 8K30 file has two 3840² streams, so 1.0 means 60
  decoded 3840² frames per second. It does so in software, on VA-API and
  on Vulkan Video; both hardware rows include the copy to system memory.

- **`bench_seek_latency`**: how long `VideoDecode::seek` takes to hand
  out its frame, through `FfmpegBackend` as the player seeks, in
  milliseconds: exact and keyframe seeks, in software, on VA-API and on
  Vulkan Video, on the noisy 5760×2880 HEVC 8-bit clip (2 s, open GOPs
  of 30 with B-frames, about 200 Mbps), the longest X5 8K `.insv` (its
  first 3840² stream) and the longest LRV proxy. The `VA-API` rows
  open without the VA-API drain, as `frame`, `render` and the agents'
  tools decode; the `VA-API drained` rows with `download`'s, as the
  player decodes by default, whatever `SPHERECUT_VAAPI_DRAIN` says
  where the bench runs, so the drain's cost on a seek is a drained row
  against the `VA-API` row of the same run. A batch is 20 seeks to
  random times on a decoder opened for it, the same times in every
  batch; the rows are `<mode> seek, <clip>, <path>: median` and `: p95`.
  Exact seeks decode from the keyframe before the time, or forward from
  where the decoder is, so they vary with the GOP; keyframe seeks decode
  one frame. Hardware rows include the copy of the one frame returned to
  system memory: frames decoded on the way stay on the device. The
  target above is the LRV's exact p95.
- **`bench_seek_lrv_stitched`** (M3.14, M3 plan 15 and 19.5's LRV seek
  row, F096, `crates/playback/tests/tier2_playback.rs`): the stitched
  LRV seek through the `Player`, timed from the seek to the first
  present holding both halves at the target, on path B. It opens clip
  8's (`tripod_seam`) and clip 9's (`handheld_flips`) LRVs as the app's
  proxy plays them (`proxy_file`: the master's camera source, the rig at
  the LRV's side, and two members of a locked group over the LRV's one
  stream, each shown its own half), and seeks each exactly 100 times,
  every seek landing both halves on the frame that holds its target.
  The time from just before `Player::seek` to the first present that
  shows both halves there is recorded as `<role> LRV, stitched seek,
  <decoder>: to the first pair shown` with its `p50` and `p95`, and that
  pair's stitch into the 1920×1080 view, drawn and settled, as `…: the
  pair stitched and settled after`. It is gated where the run is on
  Vulkan Video's path B (D42), with both members decoding there at every
  landing and its frames kept on the GPU over the seeks (at least one
  taken there, none refused): the p95 under 150 ms. A hardware run off
  Vulkan Video, or one on it that copies its frames, fails it; in
  software each file is recorded and the bench skips. Its Tier 1
  half, `the_seek_bench_times_to_the_first_pair_shown`, seeks synth's
  packed LRV on lavapipe through the same timer and rule. Pending odin.
- **`bench_upload_5k7`** (M1 slice 3b, DECISIONS D31): what putting a
  decoded frame on the GPU costs, on the GPU `SPHERECUT_ADAPTER` names or
  the first one Vulkan lists, for 8- and 10-bit 5760×2880 frames (NV12
  and P010) and an 8- and a 10-bit pair of 3840² frames (the X5's 8K is
  two such streams), with rows as the pooled download lays a decoded
  frame out (each rounded up to 256 bytes). For each input and each
  `Uploader` path (`WriteTexture`, the default, and `StagingBelt`), over
  300 steps of uploading the input and waiting for it: `upload <input>,
  <path>: CPU per step` (the `upload` call, in ms), `…: GPU ingest and
  mips` (`per frame` for a pair), and `…: steps that made or freed
  allocator blocks`, from the allocator's report taken while each step
  is in flight and once it is done, with a note of the block count's
  range and the most memory reserved and allocated. The same rows for
  `upload <input>, <path>, 2 in flight` come from steps that only poll,
  two in flight, as the upload thread runs (no GPU row). Then, on the
  5.7K slots, `mips <input>: GPU` and `project <input>, rectilinear 90° |
  tiny planet 300° to 1920x1080 | 3840x2160: GPU`, each the mean of 60
  passes. Each row is a run's mean, recorded as the median and range of
  `SPHERECUT_BENCH_RUNS` runs after a warm-up. A note for each 5.7K
  input says whether the CPU trigger holds (the belt's CPU time under
  0.9 times `write_texture`'s, as H1 restated the plan's "above 1.5
  times, or above 4 ms", whose 4 ms arm held on odin where the belt
  cost the same), and a note for each input whether `write_texture`
  makes or frees allocator blocks within a step, waited or in flight,
  the other trigger. Either holding on huginn or odin makes the belt the
  default (D31); neither has on odin, through H1 (below). A last note names
  the GPU and how long the bench took. A device without timestamps
  inside encoders has no GPU rows, and a note says so. It needs at most
  about 1 GB on the GPU.

- **The playback benchmarks** (M1 slice 5, `crates/playback/tests/tier2_playback.rs`,
  DECISIONS D34): a file played through the engine's `Player` on the
  GPU, decoding on its render node, with `present` and `snapshot` at
  60 Hz deadlines on a thread marked as the UI thread and each new frame
  projected into an offscreen 1920×1080 target (the X5's two lenses side
  by side, 960×1080 each). Each run has an unthrottled pass (a
  `ManualClock` moved to the next frame as soon as it is on screen) and
  a real-time pass (a `SystemClock`, looping at the end). Rows, under
  `<clip>, <decoder>` (the decoder `VA-API (Auto)`, `Vulkan (Auto)` or
  `Vulkan (Auto, zero copy)` for the one `Auto` picks, else `VA-API`,
  `Vulkan` or `software`):
  `decoded per second, unthrottled`, `decoded per second, real time` and
  `shown per second, real time`, each one run's full seconds (Runs is
  the seconds, Range the slowest and the fastest second, and the spread
  says how even it was); `dropped after 1 s`, `decode-dropped after 1 s`
  and `late presents after 1 s` (a present whose frame had already
  ended). A note per run gives its loops, the UI ticks it missed, each
  stream's decode path and the p50/p95 in ms of every stage that
  recorded any (`decode`, `download`, `convert`, `upload_cpu`,
  `upload_gpu`, `render_cpu`, `render_gpu`, `ui_frame`,
  `shown_interval`, `av_offset`, `pair_wait`, `drain`; `drain` only on
  a VA-API decoder with the drain on, D79). Since M3.11 another note per
  run gives the machine's memory as each pass began and its change over
  the pass (F094: `MemAvailable`, `Cached`, `compact_stall`,
  `thp_fault_fallback` and THP's `enabled` and `defrag` settings).
  - `bench_playback_realtime_5k7_8bit` and
    `bench_playback_realtime_5k7_10bit` play the 5.7K perf clips (below)
    and **gate**: on `Auto`'s hardware as the app plays
    it by default (D42), 0 dropped and 0 decode-dropped after the first
    second of 60 s, every unthrottled second at 1.2 × 29.97 = 35.96 fps
    or more, and every stream on that hardware throughout. Where `Auto`
    picks Vulkan Video and the device can be shared, the gated run keeps
    the frames on the GPU (path B), is named `Vulkan (Auto, zero copy)`
    with a note of the frames taken there and refused, and fails if any
    was refused; `Auto`'s copy path is then recorded as `Vulkan (Auto)`.
    The other hardware kind and software run 20 s and only record.
  - `bench_playback_realtime_8k_8bit`: the 8K perf clip, recorded.
  - `bench_playback_x5_raw`: the longest X5 file of each mode, both
    lenses as two streams, on each decoder, recorded (M3's 8K budget).
    Then each two-track perf clip (below, from M3.1), both tracks
    opened as a sample's are, unthrottled only, for up to 30 s:
    `perf clip <name>, <decoder>: decoded per second, unthrottled` on
    `Auto`'s hardware as the app plays it by default, and again as
    `VA-API (Auto, SPHERECUT_ZERO_COPY=1)` where `Auto` picks VA-API and
    the GPU imports DMA-BUFs (path A), with a note of each run's frames,
    decode paths and stages. A note compares path A's median second with
    the copy's, for D25's revisit (M3 plan 4.3's K2), and another gives
    K2's engine half from `pair-hevc8-2880-2997-noisy-20s` as this
    machine measures it, whichever machine the plan wrote K2 for:
    decided on `VA-API (Auto)` with its frames copied, and a pass when
    every full second decodes 36 fps a lens or more, on VA-API
    throughout, without a stall. A second's count is the mean over the
    lenses, since the engine counts the frames of every stream together.
    A note beside `pair-hevc8-2880-5994-noisy-10s`'s rows says it is P
    only, where the X5 codes TSA_N on every other picture. It plays
    whichever of the samples and the pairs are there, and a stall fails
    it.
  - `bench_playback_x5_stitched`: M3 plan 19.4's stitched playback
    benchmark. It plays `pair-hevc8-2880-2997-noisy-20s.insv`, the
    2×2880² perf pair at 29.97 with synth's X5-like trailer after it
    (hw-test makes it beside the pair), opened as a camera's file: its
    probe's camera source, the rig built at its tracks' sides, its two
    tracks opened as a locked pair on `Auto`'s hardware as the app plays
    it by default. Each new pair is stitched into a view of 1920×1080
    and again of 3840×2160, the harness's 90° view turned 90° of yaw so
    that the seam crosses it, and a present that holds one lens, or two
    clip times, draws nothing new and is counted in a note. At each size
    it is gated: both lenses decode on `Auto`'s hardware kind throughout
    both passes (a lens that falls back to software, at its open or part
    way, fails it, as the 5.7K gate fails it, and a note gives where
    the unthrottled pass's lenses decoded); `perf clip
    pair-hevc8-2880-2997-noisy-20s.insv, stitched <w>×<h>, <decoder>:
    dropped after 1 s` is 0 over 60 s in real time; and every full
    second of `…: pairs stitched per second, unthrottled` is 1.2 × 29.97
    = 35.96 or more over up to 30 s, with no stall. That is how "0
    dropped at ≥ 1.2× unthrottled" is read: the unthrottled pass
    stitches every new pair into the view in its loop, off the UI
    thread, and waits for the GPU to finish each stitch before it
    records the next, so that one is in flight at most and a stitch
    slower than a pair's time slows the pairs it puts up instead of
    queueing on the GPU; its row counts the stitches the GPU finished
    in each second (as wgpu's callback for the work done says, at a
    poll), and a note gives the stitches' `render_cpu` and `render_gpu`
    p50 and p95. The real-time pass stands in for the UI thread and
    never waits. The same unthrottled pass with no draw is recorded
    beside it as `perf clip pair-hevc8-2880-2997-noisy-20s.insv,
    <decoder>: decoded per second, unthrottled`. The rest of each pass's
    rows are recorded and not judged: decoded and shown per second,
    skipped, decode-dropped and late presents after 1 s, the share of
    the presents that owed a pair that put one up, the slots (6 for a
    locked pair), `pair_wait`, and a note of `MemAvailable` as each pass
    began.
    A pair shown apart, the lock refused or undone, or a stall of any
    pass fails it outright. Clip 1 (`clip1_8k30`, 8K30) and clip 3
    (`clip3_5k7_60`, 5.7K60) of the samples are each stitched through
    their own camera source and recorded at both sizes, 20 s each pass,
    as `<role>, stitched <w>×<h>, <decoder>: …`; a take that isn't there,
    or one that gives no source or rig, is left out with a note saying
    why. Where `Auto` decodes the twin in software, its rows are recorded
    in software and the bench skips.
    Since M3.14 (D71) each take's LRV is played as the app's proxy plays
    it (`proxy_file`, beside `stitched_file`, which can't open an LRV,
    whose probe has no lenses: the master's camera source, the rig at the
    LRV's side, and two members of a locked group over the LRV's one
    stream, each shown its own half), as `<role> LRV, stitched <w>×<h>,
    <decoder>: …`. Clip 8's (`tripod_seam`, 32.2 s, looped to 60 s in
    real time) is gated at both sizes as the twin is, on `Auto`'s
    hardware kind (Vulkan Video's path B on odin, D42, with its frames
    kept on the GPU: at least one taken there and none refused, so that
    a Vulkan Video run that copies them fails; VA-API's copy on huginn):
    both members on it throughout, 0 dropped after the first second, and
    35.96 stitches or more in every full second unthrottled, with no
    stall; the other six are recorded at both sizes for 20 s. Where
    `Auto` decodes clip 8's LRV in software, its rows are recorded in
    software and the bench skips; where clip 8's take or the samples
    folder isn't there, the bench skips too, after its failures, so that
    it never passes with its gated LRV unrun. Its Tier 1 half,
    `the_bench_harness_plays_a_packed_proxy`, plays synth's packed LRV as
    the proxy through the same passes on lavapipe. Pending odin.
  - `bench_x5_8k30_zero_copy_vs_copy` (slice 5b, D25): each X5 mode
    on VA-API with the copy, VA-API with zero copy (frames imported as
    DMA-BUFs) and Vulkan Video with the copy, recorded with the
    `upload_cpu` and `upload_gpu` p50 and p99 beside the rows above,
    and a note of the frames imported and the imports refused. It skips
    where the GPU can't import, or an import was refused, saying why.
  - `bench_playback_stitched_samples`: each stitched equirect sample,
    gated as the perf clips are when it is 5.7K at 30 fps or less; skips
    while there is none.
  - `bench_perf_clips_software_decode`: `perf clip <name>: software
    decode`, in fps, which the report's "Perf clips" section shows,
    flagged **too easy** over 150 fps; a two-track clip a lens at a
    time, `perf clip <name> lens <k>: software decode`, so that each
    track is flagged on its own.
- **`bench_export_4k30_vaapi`** (M2.5, DECISIONS D52,
  `crates/export/tests/tier2_export.rs`): a reframed 4K30 export, flat
  16:9 at 3840×2160, of the first 10 s of the 5.7K 8-bit perf clip
  (below), through VA-API alone, decoding on VA-API, on the GPU the
  tests render on, once to warm up and then `SPHERECUT_BENCH_RUNS`
  times. Rows: `export 4k30 h264_vaapi high` (H.264 at High, Mesa's
  quality level 29: the quality preset with pre-encode and VBAQ),
  `export 4k30 hevc_vaapi high` (HEVC at High, level 29), `export 4k30
  h264_vaapi draft` (H.264 as `--draft` exports it: Mesa's speed preset,
  level 1, at the draft's 1920×1080) and `export 4k30 from lrv h264_vaapi
  high` (H.264 at High from the first `.lrv` proxy among the samples, up
  to 10 s of it; a note names the file, and without one the row says
  why). Each is frames a second over the whole export, with each stage's
  busy time a frame in ms (`…: decode`, `render`, `readback`, `encode`,
  `finish`): decode, render and encode run at once on threads of their
  own, so the busiest sets the pace. A note per row gives its frames,
  size, encoder and where it decoded, another the machine's memory
  as each run began, the warm-up first, and its change over the run
  (F094: `MemAvailable`, `Cached`, `compact_stall`,
  `thp_fault_fallback` and THP's `enabled` and `defrag` settings, as
  `spherecut_testkit::memory` reads them), and since the M3.11 fix
  round another what F052's `color` check found in the last run's file
  (the tags, each the one the encoder asked for, which the export
  fails closed without; M3.11's H4). It **gates** on the first
  row only, H.264 at High from the 5.7K clip at 30 fps or more (PLAN's
  real-time export); the other three are recorded. After them comes
  F095's row, `export 4k30 h264_vaapi high, vulkan video decode`: the
  gate's project, its single stream (the clip is HEVC Main, 8-bit
  4:2:0) decoded on Vulkan Video download (`Decoder::Vulkan`), with the
  same stages and notes, recorded and gating nothing. It runs only
  where doctor's decode checks, run on the test's GPU, find Vulkan
  Video decoding HEVC Main; where they don't, the row is noted as not
  measured with doctor's verdict (its result, reason and fault) and,
  once the gate's assert has passed, the test skips with a
  `TIER2-SKIP:` line naming that verdict and the gate's fps, so that a
  machine without Vulkan Video HEVC decode reads as skipped, never as
  failed. Where they find it decodes and a run didn't decode on Vulkan
  Video with no fallback, or failed, the row is noted as not measured,
  with the path it found or its error, and the test asserts that path
  after the gate's assert, so that F095's row never keeps the gate
  from being judged.
- **`bench_export_vaapi_levels`** (M2.5, M2 plan section 8.3, same
  file): each of Mesa's quality levels for VA-API's encoders, as
  FFmpeg's `compression_level` sets them (`quality_level` in
  `crates/export/src/encoder.rs`: bit 0 says the rest is set, bits 1
  and 2 are the preset, bit 3 pre-encode and bit 4 VBAQ): speed (1),
  balanced (3), balanced with VBAQ (19), quality (5), quality with
  pre-encode (13), quality with pre-encode and VBAQ (29) and high
  quality with pre-encode and VBAQ (31), in H.264, HEVC and AV1 where
  doctor finds each working, each exporting 2 s of the 5.7K 8-bit clip
  to 3840×2160 once: `export levels <encoder> <level> (<n>): speed`
  (fps), `…: worst luma PSNR` (dB, frames 0, 10, … 50 against the
  parity reference rendered on the same GPU) and `…: bitrate` (Mb/s),
  with a note of what each file's `color` check found (H4). It
  gates nothing: a level that fails is noted as not measured. The
  export uses 29 for High and 3 for Medium and Small
  (`EncoderSetup::vaapi`).
- **`bench_export_pair_decode`** (M3.1, M3 plan 4.3's P-DEC,
  `crates/export/tests/tier2_pair_decode.rs`): the export's pair decode
  as section 12 runs it, two `HwOutput::Download` decoders on a
  dual-fisheye file's lens tracks, `serial` (one thread steps both) and
  `a thread a lens`, on `VA-API download`, `Vulkan Video download` and
  `software`, over the X5 8K30 clip 9 (`handheld_flips`), the 8K25,
  5.7K60 and 4K120 samples, and the three two-track perf clips. Each
  lens holds at most the 5 frames the export will. Rows, under
  `pair decode <clip>, <path>, <setup>`: `slower lens beside the encode`
  or `slower lens alone` (fps a lens: the frames after the first over
  the time from both lenses' first frame), `opening` (ms) and
  `peak RSS growth beside the encode` or `alone` (MiB), with
  `the encode beside, in the decode's window` (fps: the frames the
  encode took from both lenses' first frame to the last frame decoded,
  over that time) on the gated rows. The gated rows, clip 9 (K1 and K4)
  and `pair-hevc8-2880-2997-noisy-20s` (K2's export half), decode 600
  frames a lens beside an `h264_vaapi` encode of a fixed 3840×2160
  frame at 30 fps, once to warm up and then three times; a pass counts
  only when each run's encode took 29.5 fps or more in its window,
  while a miss counts whatever the encode took, since a lighter load
  can only help the decode, and the verdicts give the encode's rates
  beside the decode's. The rest decode up to 600 frames once, alone,
  and a note beside `pair-hevc8-2880-5994-noisy-10s`'s rows says it is
  P only, where the X5 codes TSA_N on every other picture
  (`synth::media::PERF_PAIR_P_ONLY`, which hw-test's report gives
  too). For K3 each path also decodes clip 9 alone, as a pair and as
  lens 0 by itself (`…, <setup>, for K3` and `…, lens 0 only, for K3`).
  In these runs the consumer lets a pair go only once every channel is
  full, as a render slower than the decode would, so that all 10 frames
  of the pair (5 of lens 0) are alive at once; the other rows' consumer
  takes each pair as it comes, and holds fewer once the decode is the
  slow side. K3 decides only when each of its runs had all its frames
  alive at once, and its note gives that peak and the bytes it accounts
  for beside the growth. Every run is a child process of its own, so
  that its peak RSS growth is its own. A note gives what doctor's decode
  checks say of each hardware path on the clips' format, and a note per
  K its verdict on this machine by the plan's rule, under the plan's
  name for the machine it was written for (`K4's rule (huginn's 8K30
  export), on this machine, …`): Pass, the redirect the plan names, or
  not decided and why. Where VA-API misses and Vulkan Video has no
  rows, the verdict goes past Redirect 1 only when doctor says Vulkan
  Video doesn't decode the clip's format here or the device turned the
  stream down; otherwise it is not decided. A last note names the Ks
  left undecided. A verdict never fails the test; a run that fails
  does, and so does one that finds a path's device or decoder missing
  after the path decoded here, or a device turning down a clip it
  decoded. It skips only when no K was decided, naming them. On odin it
  should take about 25 minutes, most of it software's gated rows.
- **`bench_export_4k30_from_insv`** (M3.11, M3 plan 19.5's export row,
  `crates/export/tests/tier2_export.rs`): the stitched export from a
  camera's pair, timed over the whole export. It exports the whole
  5.7K30 twin of the perf pair (`pair-hevc8-2880-2997-noisy-20s.insv`,
  600 frames a lens) and all 966 frames of the X5's clip 8
  (`tripod_seam`), each made a project through the camera path
  (`camera_source`: the X5 row's provisional geometry, the default tune,
  gains off), flat 16:9 at 3840×2160 looking 90° of yaw onto a side
  seam, H.264 at High through `h264_vaapi`, its pair decoded where
  doctor's decode checks pick (K1's rule), on the GPU the tests render
  on, once to warm up and then `SPHERECUT_BENCH_RUNS` times, each run
  in a child process of its own (the test binary again, running only
  `export_insv_child`), which opens the adapter and loads the project
  before it measures the one export; the warm-up's child is discarded.
  The parent hands each child its run, as JSON, in
  `SPHERECUT_INSV_EXPORT_RUN`, which only the bench sets;
  `export_insv_child` does nothing without it.
  Each run's fps, stage times and growth are that child's. Doctor's
  decode checks run once, before the rows, and their time is a row of
  its own, `export decode checks` (ms). The rows are `export 4k30 from
  insv 5k7 h264_vaapi high` and `export 4k30 from insv 8k30 h264_vaapi
  high`: each is frames a second over the whole export, with each
  stage's busy time a frame in ms (`…: decode`, `render`, `readback`,
  `encode`, `finish`) and each run's peak RSS growth in MiB (`…: peak
  rss growth`, the child's peak reset through `/proc/self/clear_refs`
  as its export begins; noted as not measured where the kernel won't
  reset it). Since the M3.11 fix round (2026-12-01) the growth is
  measured as K3's was, in a process that has run no other export and
  has no test beside it; before it, each run was measured in the test's
  own process after the warm-up, where memory an earlier export freed
  but the allocator kept hid part of the next run's growth: on synth's
  small file on lavapipe, 141.6 MiB in a child of its own, 125.8 MiB
  for a first export in the test's process and 78.4 MiB for the second.
  It still differs from K3's in what it holds: K3 measured the pair's
  decode alone, and this is the whole export, the render's, readback's
  and encoder's buffers with it, the GPU device and the project opened
  before the peak is reset. Notes beside each row give its
  frames, size, encoder and the decode path it took, with a fallback's
  reason; the share of the view that blends by the rig's weights; the
  machine's memory as each run began, the warm-up first, and its change
  over the run (F094: `MemAvailable`, `Cached`, `compact_stall`,
  `thp_fault_fallback` and THP's `enabled` and `defrag` settings, as
  `spherecut_testkit::memory` reads them); and, beside the 8K30 row's
  growth, K3's bound for the path it decoded on (2.2 × lens 0's growth
  alone, as odin measured the pair decode on 0444568's code:
  hw-reports/odin-b27c0f9-m31.md:387-389 gives 542, 497 and 2706 MiB,
  as the K3 table below does). Each row must
  first have decoded where the chooser picks from those checks, with no
  fallback; then it **gates** at 30 fps or more, its median run over
  the whole export (PLAN's real-time export). A miss goes to Pat as the
  orchestrator's decision card, with the row's stage times (the
  failure gives each run's fps, each stage's ms a frame, the growth and
  the path). A missing clip 8 leaves the 8K30 row not measured, saying
  why, and the test skipped once the 5.7K30 row is recorded and judged.
  huginn's rows read "pending huginn" until huginn runs it (M3 plan
  amendment 1). Its Tier 1 twin, `the_insv_bench_measures_a_small_pair`
  in plain `cargo test`, measures synth's small camera file the same
  way on lavapipe in software, each run in a child: the row's shape
  (each run in a process of its own that had run no export, which a run
  measured in the test's own process after an earlier export must fail)
  and the decode path's check, not the speed.
- **`bench_export_4k30_from_insv_locked`** (M4.8, odin's row for
  M4.10, `crates/export/tests/tier2_export.rs`): `bench_export_4k30_from_insv`'s
  fixture project exported at Lock beside Off, which **gates** at 30 fps
  or more and within 2 % of Off. Its body is still an ignored stub
  (`todo!()`): M4.8 turns the export by `S`, but this box has no GPU
  with VA-API encode, so the row is written and first run on odin in
  M4.10.
- **`bench_render_lens_x5_like_pair`** (M3.3, `crates/synth/src/lens.rs`,
  the CPU only): what synth's lens renderer takes for one frame of the
  X5-like rig, both lenses at 768² with 2 × 2 samples a pixel (`ss` 2),
  on up to 16 threads, which a note gives: `render_lens: X5-like, 2 ×
  768², ss 2`, in seconds. M3 plan 7.1 guessed about 2 s on 4 threads.
  odin has run it three times on 16 threads (as of 2026-11-14): at
  [0b3ab9b](../hw-reports/odin-0b3ab9b4d0.md) in 0.32 s, 0.29 to 0.34 s
  over 3 runs, a spread its report flags as unstable (PR #35); at
  [6675318](../hw-reports/stall-tier2-2026-11-12/full.md) in 0.26 s,
  0.26 to 0.27 s (PR #38); and at
  [1a7a64e](../hw-reports/m37-1a7a64e/odin-1a7a64e.md) in 0.25 s, 0.24
  to 0.25 s (PR #40).
- **`bench_stitch_pass`** (M3.7, M3 plan 4.3's P-SHADE,
  `crates/render/tests/upload.rs`): the projection pass's GPU time with
  the X5's 8K pair, two 8-bit NV12 lenses of 3840² stitched by synth's
  X5-like rig (`fs_rig`), against a 5.7K 8-bit NV12 equirect frame
  drawn (`fs_project`), at 1920×1080 and 3840×2160, rectilinear 90° on
  the +X side seam, where both lenses are sampled across the band:
  `stitch 3840x3840 8-bit NV12 pair, …` and `project 5760x2880 8-bit
  NV12, …` in ms, each run the mean of 60 passes, the median of
  `SPHERECUT_BENCH_RUNS` runs after one to warm up. A note gives
  `fs_project`'s baseline from `bench_upload_5k7` on odin (0.22 ms and
  0.77 ms, M3 plan amendment 6) and P-SHADE's verdict: the stitch
  within 0.8 ms at 1080p and 2.0 ms at 4K passes; a miss names the
  plan's redirect, an analytic Jacobian for the LOD in place of the
  five rays, then a cheaper mask, neither built. The verdict never
  fails the test. `stitch_bench_smoke` runs it small on lavapipe in
  Tier 1, with no verdict. odin ran it first at 1a7a64e (PR #40), and
  P-SHADE passed (below, "M3.7 on odin").
  Since M3.20 (DECISIONS D76) the stitch it times has the cap step
  compiled into `fs_rig`, caps off, and two caps-on cases are recorded
  beside it, never gated: a 35° nadir fill and a 35° nadir patch of
  synth's glyph (`caps_cases`), at each output; `stitch_bench_smoke`
  draws them small on lavapipe. Both, and P-SHADE with the step
  compiled in, are pending odin.
- **The perf clips** (DECISIONS D37): hw-test makes them once, with
  libx265 at an average bitrate, into `<cargo target dir>/hw-media/`:
  `hevc8-5k7-30fps-noisy-20s.mp4` and `hevc10-5k7-30fps-noisy-20s.mp4`
  (5760×2880, 100 Mbps) and `hevc8-8k-30fps-noisy-20s.mp4` (7680×3840,
  120 Mbps), 20 s of synth's grid with new noise on every frame, open
  GOPs of 30 with three B-frames. `--quick` makes none, and the
  benchmarks that play them skip.
- **The two-track perf clips** (M3 plan 7.2, from M3.1): synth's
  `perf_pairs`, two square lens tracks in one MP4, each coded alone by
  threaded x265 with its corner codes and its own noise, 600 frames a
  lens, specified as the X5 codes each mode where x265 can: closed
  GOPs, no B-frames, one-pass ABR, 8-bit full range BT.709.
  `pair-hevc8-3840-2997-noisy-20s.mp4` (2×3840² at 29.97, an IDR every
  60 frames, 65 Mbps a lens), `pair-hevc8-2880-5994-noisy-10s.mp4`
  (2×2880² at 59.94, an IDR every 120, 80 Mbps) and
  `pair-hevc8-2880-2997-noisy-20s.mp4` (2×2880² at 29.97, an IDR every
  60, 80 Mbps). What x265 makes of that was measured on 192² copies of
  121 frames a lens, coded in the cloud by its x265 3.5, not on the
  full clips: every picture but the IDRs (IDR_N_LP) a TRAIL_R reference
  P frame, at 59.94 too, and one slice a picture with WPP on. The X5
  codes every other frame at 59.94 as a non-reference TSA_N; the 59.94
  pair asks x265 for no temporal layers, so it is P only whatever the
  x265, and x265 3.5 couldn't match the X5 there anyway, since it gives
  TSA_N only to B-frames, which are reordered; and the masters' slice
  headers, read in the cloud, show 10 slices at 8K and 5 at 5.7K
  with WPP off, and IDR_W_RADL, which x265 3.5 can't match (it refuses
  several slices without WPP, and writes IDR_W_RADL only before RADL
  pictures, which need B-frames). hw-test's Tier 1 codes the 192²
  copies again on each machine with its own x265 and checks their IDR
  spacing and P-only coding, though not which IDR type they take nor
  their slices (synth's `pairs`, which also prints, with `--nocapture`,
  what that x265 does when asked for temporal layers: odin's x265 4.1
  does what 3.5 does, its eleventh run below). The
  report then reads each lens of the full clips that machine made or
  found: its bitrate from its own samples, its software decode, and its
  coding, its IDR interval from `stss` and its pictures by NAL type
  ("IDR every 60; TRAIL_R 590, IDR_N_LP 10"), in bold where a picture is
  neither an IDR nor a TRAIL_R, an IDR is off the interval ("an IDR off
  the interval at picture 90"), a place on it has none ("no IDR at
  picture 120") or `stss` and the coding disagree ("`stss` disagrees at
  picture 91"), and the 59.94 pair's rows say it is P only where the X5
  codes TSA_N. Nothing reads the full clips' slices. The report's x265
  row gives `pkg-config`'s version of the headers where there is one,
  and the version that the info SEI of a frame hw-test codes names,
  which is the x265 FFmpeg links: odin's `pkg-config` has no x265 file,
  so its row read "headers not found" before and gives the SEI's
  version alone now. A pair's stamp holds that version, the corner
  codes' layout (`synth::code::FORMAT`) and the noise's format
  (`synth::media::NOISE_FORMAT`), so a pair is made again when any of
  them changes. A run that can't read its x265 keeps a pair whose stamp
  holds all the rest, rather than delete it and perhaps fail to make it
  again, and the pair's rows say "cached, its x265 not checked (…)"; a
  pair made on such a run is stamped "x265: not known".

Not benchmarks, but their numbers are in the same notes:
`export_vaapi_matches_software` (M2.5, `tier2_export.rs`) exports each
format doctor's encode checks find working on VA-API (H.264, HEVC Main
and Main 10, AV1 in 8 and 10 bits) through the VA-API encoder and
through its software twin (libx264, libx265, libsvtav1), the same
project each time with the source decoded on VA-API, and notes each
export's worst luma PSNR and SSIM over every frame against the parity
reference rendered on the same GPU, and its bitrate; VA-API's floors
are odin's measures less 3 dB and 0.003, software's PLAN's 40 dB and
0.98. Since the M3.11 fix round it, `export_360_8k_vaapi` and the two
benchmarks above also note what each file's F052 `color` check found
(M3.11's H4), and a file with no `color` check fails the test. `export_360_8k_vaapi` exports 2 s of the 8K perf clip to 360 at
7680×3840 through av1_vaapi where doctor finds it working, else
hevc_vaapi, reads V1 and V2 back and has A1's `check` pass it for
`youtube_360`; since M3's review fixes it records its frames a second
and bitrate (`360 8k export <encoder>` and `…: bitrate`), which went
only to stderr before.
`list_adapters_and_features` notes each Vulkan adapter's info (with its
PCI bus id and timestamp period), the features of the formats the
renderer uses, and its features, downlevel flags and limits;
`goldens_on_gpu_match_reference` notes each golden row's numbers on each
GPU, which say how near it comes to lavapipe's floors, with each CPU
check's error by LOD band, and `goldens_on_host_llvmpipe` the stored
images' drift on the machine's own llvmpipe, with the pixels past 4
LSB (D32). The
`*_download_pool_reuses_buffers` tests note the minor page faults per
downloaded frame on the decoding thread, per frame and per MB, for
3840×1920 NV12 and P010 and 5760×2880 P010, after 30 frames to warm up,
with the kernel's transparent huge page setting, and how many buffers
the download pool allocated in the warm-up and after it (D30). A pool
that works allocates a few in the warm-up and none after, which the
tests check; the faults are reported, not limited (m1-plan amendment
12). At 3840×1920 glibc hands a freed frame's 11 or 22 MB back from its
heap, so the faults there are the driver's: on odin, VA-API's 116 and
227 a frame, about 10 per MB. At 5760×2880 P010 a frame is 50 MB, over
what glibc keeps, so a fresh frame-sized block per frame, such as the
VAImage FFmpeg's VA-API download creates for each frame, shows as
thousands of faults a frame; transparent huge pages set to always hide
most of them.

How the Vulkan Video rows read:

- They are named `decode <size> HEVC 8-bit, Vulkan Video (incl. copy to
  RAM)`, `<mode>: Vulkan Video decode` and `<mode> seek, <clip>, Vulkan
  Video: …`, next to the VA-API rows of the same clip or mode, in the
  same unit, so the two hardware paths compare row for row.
- They run on the GPU behind VA-API's render node, or the first GPU if
  no Vulkan device is listed as that one (DECISIONS D38). A note under
  the table names it, for example "Vulkan Video rows ran on AMD Radeon RX
  7600 (RADV NAVI33) (discrete GPU, driver radv), the GPU behind
  /dev/dri/renderD128". If it says "the first GPU listed" instead, the
  Vulkan and VA-API rows may come from different GPUs.
- Vulkan Video is optional. A row is measured only when the device
  decodes the file's first frame (every stream's, for a sample). When it
  doesn't, or a measured run fails later, the row is missing and a note
  says why, in FFmpeg's words where it gives them: for example "decode
  3840x1920 HEVC 8-bit, Vulkan Video (incl. copy to RAM): not measured:
  cannot decode … on Vulkan: the driver does not support this format
  (stream 3840x1920, level 153; FFmpeg: [hevc] Device does not support
  decoding hevc! …)". "Device does not support decoding …" means the
  driver lacks the codec; "Unable to initialize video session: … not
  supported!" that it lacks the profile or pixel format; "Maximum level"
  and "Width"/"Height: from … to …" lines are the limits FFmpeg checks
  the stream against without saying which one failed. Levels are
  FFmpeg's numbers (HEVC 5.1 is 153). Without a Vulkan GPU at all, every
  Vulkan row is missing with that reason. A missing Vulkan row never
  fails the benchmark, and the VA-API and software rows are measured as
  before.
- `vulkan_*_matches_software` and `samples_vulkan_decode_matches_software`
  in the Tier 2 table say whether those decodes are also bit-exact. A
  row can be fast and still wrong, so read the two together.

## Results

### huginn (Radeon 8060S, Fedora 44)

Report: [`hw-reports/huginn-4cd8a0f744.md`](../hw-reports/huginn-4cd8a0f744.md)
at 4cd8a0f, 2026-10-23. Mesa 26.2.5 (radeonsi from
`mesa-va-drivers-freeworld`, RADV), FFmpeg 8.1.3 (RPM Fusion), rustc
1.99.0. Each number is the median of 3 runs after a warm-up.

Tier 2: 8 passed, 0 failed, 1 skipped. `vulkan_hevc_main_matches_software`
skipped because the Vulkan driver does not support the format. Doctor's
decode checks show RADV on Strix Halo decodes AV1 with Vulkan Video, but
not H.264 or HEVC ("Device does not support decoding hevc!"). VA-API
decodes and encodes all four formats it checks.

| Benchmark | VA-API (median, range) | Software (median, range) |
|---|---:|---:|
| X5 2× 1920² @ 119.88 | 1.88 × (1.80 to 1.90) | 1.09 × (1.08 to 1.09) |
| X5 2× 2880² @ 59.94 | 1.61 × (1.53 to 2.03) **unstable** | 0.97 × (0.97 to 0.98) |
| X5 2× 3840² @ 25.00 | 2.43 × (1.52 to 2.87) **unstable** | 0.80 × (0.80 to 0.80) |
| X5 2× 3840² @ 29.97 | 2.40 × (1.17 to 2.41) **unstable** | 0.68 × (0.67 to 0.68) |
| LRV 1× 1664×832 @ 25.00 | 51.70 × (51.44 to 53.62) | 37.29 × (36.73 to 38.27) |
| LRV 1× 1664×832 @ 29.97 | 60.81 × (54.95 to 60.93) | 43.76 × (43.65 to 45.16) |
| 3840×1920 HEVC 8-bit, synthetic | 300.85 fps (299.32 to 304.14) | 716.82 fps (654.90 to 722.33) |
| 5760×2880 HEVC 8-bit, synthetic | 120.79 fps (120.22 to 121.48) | 330.22 fps (307.73 to 360.40) **unstable** |

What this says:

- Software decode can't play the X5's 5.7K and 8K modes in real time even
  on huginn's 16 cores (32 threads), so hardware decode is required, as
  planned.
- VA-API decodes every X5 mode faster than real time, but at 5.7K and 8K
  the runs vary by up to half the median. The slowest 8K30 run, 1.17×,
  leaves little headroom. VA-API times include copying each frame to
  RAM. Keeping frames on the GPU (DMA-BUF into wgpu) is proved in M1,
  with an 8K30 benchmark done both ways, and decided before M3 (D25); the
  M1 viewer's overlay will show how much of each frame's time the copy
  and upload take.
- On the synthetic clips, which are easy to decode, the CPU beats VA-API
  including its copy, as in the first run.

The first run, at a9128cf on 2026-10-22
([`huginn-a9128cf8df-dirty.md`](../hw-reports/huginn-a9128cf8df-dirty.md)),
timed each benchmark once, with no warm-up, and gave 1.18× for X5 8K30 on
VA-API. Its Vulkan Video skip read "Operation not permitted", which was
how Spherecut's refusal of a software fallback showed before 9300fc0.

Pending huginn (hw-run-8.md, sent 2026-11-01): huginn hasn't run
hw-test since 4cd8a0f (M0). The request for its run of M1, M2 and M3.1
asks for these rows among the rest; none is in a report yet:

| Row | Measured by | Asks |
|---|---|---|
| 4K30 export, pending huginn | `bench_export_4k30_vaapi` | H.264 at High from the 5.7K clip at 30 fps or more (the gate, M2.5), and the recorded rows |
| The toolkit check, pending huginn | `gui_proto` (D53) | at each egui zoom, 99 % presented, a work p99 under the refresh period and an interval p99 of at most 1.5 periods, and every action landing; at 100 % and again at 125 % |
| K2, pending huginn | `bench_export_pair_decode`'s `pair-hevc8-2880-2997-noisy-20s` rows (the export half) and `bench_playback_x5_raw`'s K2 note (the engine half) | VA-API decodes the 2×2880² pair at 29.97 at 36 fps a lens or more, beside an `h264_vaapi` encode and in the player |
| K4, pending huginn | `bench_export_pair_decode`'s clip 9 rows | the same for the X5's 8K30 pair in the export |

### odin (RX 7600, Fedora 44)

Report: [`hw-reports/odin-44df411cb7.md`](../hw-reports/odin-44df411cb7.md)
at 44df411, 2026-10-24 (PR #3). Radeon RX 7600 (Navi 33, discrete, the
only GPU, behind `renderD128`), Mesa 26.2.5 with RPM Fusion's
`mesa-vulkan-drivers-freeworld` and `mesa-va-drivers-freeworld`, FFmpeg
8.1.3 (RPM Fusion), rustc 1.99.0. Each number is the median of 3 runs
after a warm-up.

Tier 2: 12 passed, 0 failed, 0 skipped. VA-API and Vulkan Video both
decode H.264, HEVC Main and Main 10 and every X5 sample bit for bit like
software. Doctor found no problems; with `RADV_PERFTEST=video_decode` its
decode checks were the same, so nothing is gated behind the flag.

| Benchmark | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| X5 2× 1920² @ 119.88 | 0.68 × | 1.02 × | 1.66 × |
| X5 2× 2880² @ 59.94 | 0.63 × | 0.95 × (0.42 to 0.95) **unstable** | 1.61 × |
| X5 2× 3840² @ 25.00 | 0.51 × | 1.29 × | 2.23 × |
| X5 2× 3840² @ 29.97 | 0.42 × | 0.81 × (0.48 to 0.82) **unstable** | 2.05 × |
| LRV 1× 1664×832 @ 25.00 | 26.35 × | 23.50 × | 30.40 × |
| LRV 1× 1664×832 @ 29.97 | 28.60 × | 24.70 × | 34.54 × |
| 3840×1920 HEVC 8-bit, synthetic | 259 fps | 55 fps | 288 fps |
| 5760×2880 HEVC 8-bit, synthetic | 118 fps | 47 fps | 135 fps |

Both hardware columns include copying each frame to RAM.

What this says:

- On odin, only Vulkan Video decodes every X5 mode faster than real
  time, with at least 1.6 × to spare and runs within 9 % of each other.
  VA-API falls below real time at 5.7K60 and 8K30, and each of those
  rows had one run at under half the median.
- VA-API's copy to RAM is the likely cost, not its decoder: on the
  synthetic clips it is 4 to 5 times slower than software and than
  Vulkan Video, whose download has the GPU copy the frame into host
  memory. VA-API's download maps the decoded surface and reads it with
  the CPU, which on a discrete GPU is probably a slow read across PCIe
  from video memory (not yet measured on its own; the M1 overlay will
  show it). Keeping frames on the GPU removes that copy for
  both paths, so slice 5b's zero-copy proof (D25) measures both: VA-API
  frames imported into wgpu as DMA-BUFs, and Vulkan Video decoding on
  wgpu's own Vulkan device. Which path is the default is decided from
  those numbers on odin and huginn, before M3.
- Software decode is far from real time at 5.7K and 8K on odin's CPU,
  as on huginn.
- Unified memory against a discrete GPU: huginn's 8060S shares system RAM
  with the CPU, odin's RX 7600 has its own VRAM. VA-API with its copy
  does 301 fps on huginn's synthetic 3840×1920 clip and 55 fps on
  odin's, and X5 8K30 at 2.40 × real time on huginn and 0.81 × on odin.
  The copy costs on huginn too (software beats VA-API there on the
  synthetic clips), so zero-copy helps both, and odin the most, where
  decode and render share the card and nothing need cross PCIe. The
  Framework's Intel iGPU is expected to behave like huginn. huginn has
  no Vulkan Video H.264 or HEVC rows until it gets
  `mesa-vulkan-drivers-freeworld` too.

Second run: [`hw-reports/odin-67fa1fda5c.md`](../hw-reports/odin-67fa1fda5c.md)
at 67fa1fd, 2026-10-24 (PR #4), the same machine and software, 4225 s.
Tier 2: 15 passed, 4 failed, of 19. The failures were this side's, and
are fixed after it: both GPU seek tests failed on keyframe seeks in the
two cropped HEVC clips, since FFmpeg 7.1 and later's HEVC decoder keeps
the frames it has finished across a flush, and a decoder on one thread,
as every hardware decoder is, handed one from before a seek out after it
(D29, D2); and the download pool tests failed on their fault limit and
their own check of the fault counter (D30, m1-plan amendment 12). Exact
seeks, colour, decode and every sample matched software.

| Benchmark | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| X5 2× 1920² @ 119.88 | 0.70 × | 1.03 × | 1.66 × |
| X5 2× 2880² @ 59.94 | 0.63 × | 0.95 × | 1.61 × |
| X5 2× 3840² @ 25.00 | 0.51 × | 1.20 × | 2.23 × |
| X5 2× 3840² @ 29.97 | 0.42 × | 0.83 × (0.82 to 0.91) **unstable** | 1.93 × |
| 3840×1920 HEVC 8-bit, synthetic | 210 fps (183 to 219) **unstable** | 119 fps | 272 fps |
| 5760×2880 HEVC 8-bit, synthetic | 90 fps | 45 fps (42 to 47) **unstable** | 136 fps |

Seek latency, median and p95 in ms (`bench_seek_latency`):

| Seek | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| exact, noisy 5760×2880 HEVC | 678 / 892 | 126 / 245 | 119 / 244 |
| keyframe, noisy 5760×2880 HEVC | 613 / 722 | 50 / 57 | 46 / 51 |
| exact, X5 3840² stream (8K30) | 3719 / 6845 | 182 / 372 | 185 / 382 |
| keyframe, X5 3840² stream | 1659 / 1708 | 22 / 36 | 17 / 28 |
| exact, LRV 1664×832 | 44 / 53 | 18 / 23 | 17 / 21 |
| keyframe, LRV 1664×832 | 27 / 32 | 4.4 / 5.6 | 3.7 / 5.7 |

What this adds:

- The decode rows repeat the first run's within a few per cent, so
  Vulkan Video's lead on odin holds. VA-API's synthetic 3840×1920 row
  doubled (55 to 119 fps), with slice 2b's pooled download in between;
  the 5.7K row didn't move (47 to 45). Software's synthetic rows came out
  lower than the first run's (259 to 210, 118 to 90 fps), not yet
  explained.
- Seeking meets the target on proxies by far: an exact seek in the LRV
  shows its frame in 21 to 53 ms at p95 on every path, against 150 ms.
  On full-resolution X5 footage only the GPU paths are usable (about
  0.2 s for an exact seek, 20 ms for a keyframe one); software takes
  3.7 s, as it decodes a whole GOP of 8K HEVC to reach the frame.
- VA-API's download faults about 10 times per MB copied on odin (116 per
  3840×1920 NV12 frame, 227 per P010 frame), the driver's (D30).

Third and fourth runs:
[`hw-reports/odin-be38fa409e.md`](../hw-reports/odin-be38fa409e.md) at
be38fa4, 2026-10-24 (PR #5, 4230 s), and
[`hw-reports/odin-918d03171c.md`](../hw-reports/odin-918d03171c.md) at
918d031, 2026-10-28 (PR #6, 4124 s), the same machine and software.
Tier 2: 21 of 23 passed at be38fa4, with both golden tests failing
(fixed after it, D31, D32), and all 25 at 918d031. The third run is the
first with `bench_upload_5k7`. Each cell is the third run's, then the
fourth's:

| Benchmark | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| X5 2× 1920² @ 119.88 | 0.68 / 0.72 × | 0.99 / 1.08 × | 1.66 / 1.65 × |
| X5 2× 2880² @ 59.94 | 0.62 / 0.65 × | 0.96 / 1.00 × | 1.61 / 1.64 × |
| X5 2× 3840² @ 25.00 | 0.50 / 0.52 × | 1.19 / 1.35 × | 2.21 / 2.23 × |
| X5 2× 3840² @ 29.97 | 0.42 / 0.44 × | 0.73 / 0.95 × | 1.93 / 1.92 × |
| LRV 1× 1664×832 @ 25.00 | 26.36 / 27.29 × | 23.29 / 25.22 × | 30.22 / 31.87 × |
| LRV 1× 1664×832 @ 29.97 | 29.49 / 30.28 × | 23.51 / 26.31 × | 34.37 / 34.60 × |
| 3840×1920 HEVC 8-bit, synthetic | 206 / 228 fps **unstable** | 118 / 123 fps | 285 / 291 fps |
| 5760×2880 HEVC 8-bit, synthetic | 89 / 98 fps **unstable** | 41 / 45 fps | 131 / 138 fps |

Seek latency at 918d031, median and p95 in ms; the third run's are
within 8% of these:

| Seek | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| exact, noisy 5760×2880 HEVC | 634 / 839 | 129 / 244 | 122 / 242 |
| keyframe, noisy 5760×2880 HEVC | 587 / 712 | 50 / 56 | 46 / 51 |
| exact, X5 3840² stream (8K30) | 3657 / 6618 | 182 / 370 | 183 / 379 |
| keyframe, X5 3840² stream | 1621 / 1676 | 22 / 36 | 17 / 29 |
| exact, LRV 1664×832 | 43 / 51 | 17 / 22 | 17 / 21 |
| keyframe, LRV 1664×832 | 27 / 30 | 4.4 / 5.1 | 3.6 / 4.5 |

Upload (`bench_upload_5k7`), CPU time a step in ms, waited for and two
in flight, and the GPU's ingest and mips (`write_texture`'s; a pair's
per frame), the third run's, then the fourth's:

| Input | `write_texture` | belt | `write_texture`, 2 in flight | belt, 2 in flight | GPU ingest and mips |
|---|---:|---:|---:|---:|---:|
| 5760×2880 NV12 | 4.12 / 2.58 | 17.39 / 16.26 | 4.80 / 2.63 | 3.89 / 3.68 | 0.68 / 1.01 |
| 5760×2880 P010 | 4.80 / 4.34 | 4.78 / 4.36 | 6.54 / 5.82 | 7.58 / 7.71 | 1.24 / 1.24 |
| 3840² NV12 pair | 6.42 / 4.61 | 6.69 / 4.67 | 7.45 / 4.67 | 7.56 / 6.42 | 0.59 / 0.89 |
| 3840² P010 pair | 10.38 / 9.37 | 10.37 / 11.94 | 11.94 / 10.46 | 12.66 / 11.42 | 1.09 / 1.09 |

On the 5.7K slots at 918d031, in GPU ms: the mips alone 1.01 (NV12;
0.62 at be38fa4) and 0.51 (P010), and the projection 0.28 (NV12) and
0.22 to 0.25 (P010) at 1920×1080, rectilinear 90° or a 300° tiny planet,
and 0.74 to 0.75 at 3840×2160.

What these add:

- Vulkan Video's lead holds. VA-API's X5 rows rose 4 to 30% at 918d031;
  its 8K30 row has come out between 0.73 and 0.95 × over the four runs,
  under real time each time.
- Uploading and drawing a frame is cheap next to its 33 ms at 30 fps:
  at 918d031 `write_texture` takes 2.58 ms of CPU for a 5.7K NV12 frame
  and 4.34 ms for P010, the GPU's ingest and mips 1.01 and 1.24 ms, and
  the projection under 0.3 ms at 1080p and 0.75 ms at 4K.
- The 8-bit mips cost 0.39 ms more since the mip pass works its means
  out in integers (D31); the deep planes' f16 path didn't change.
- `write_texture` got 28 to 37% cheaper at 8 bits and about 10% at 10
  bits between the runs, with no change to the upload, and the belt's
  3840² pair as much: not yet explained.
- The belt's waited 5.7K NV12 step makes or frees allocator blocks every
  time and costs 16 to 17 ms; two in flight it costs 3.7 to 3.9 ms.
  `write_texture` never makes or frees one within a step. The CPU
  trigger has held only through its 4 ms arm (both 5.7K inputs at
  be38fa4, P010 alone at 918d031), where the belt was no cheaper, so
  the default stays `write_texture` until H1 (D31).
- VA-API's download still faults about 10 times per MB copied (10.2 to
  10.5); Vulkan Video's none.

Fifth run, H1's first:
[`hw-reports/odin-43abcdad28.md`](../hw-reports/odin-43abcdad28.md) at
43abcda, 2026-10-29 (PR #7, 8936 s, of which 3838 s made the perf
clips), the same machine and software, with kernel 7.2.9 and the
CPU's governor and energy preference at `performance`. Tier 2: 28 of
31 passed, both 5.7K gates failing, and `bench_playback_x5_raw` passed
on passes that had stalled at their second frame (both fixed after it;
PROGRESS, "odin's fifth run"). Decode and seek, against the fourth
run's:

| Benchmark | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| X5 2× 1920² @ 119.88 | 0.72 × | 1.08 × | 1.66 × |
| X5 2× 2880² @ 59.94 | 0.66 × | 1.02 × | 1.62 × |
| X5 2× 3840² @ 25.00 | 0.53 × | 1.38 × | 2.20 × |
| X5 2× 3840² @ 29.97 | 0.45 × | 1.04 × | 1.93 × |
| LRV 1× 1664×832 @ 25.00 | 27.20 × | 23.79 × | 31.17 × |
| LRV 1× 1664×832 @ 29.97 | 31.26 × | 24.35 × | 34.90 × |
| 3840×1920 HEVC 8-bit, synthetic | 230 fps (188 to 250) **unstable** | 129 fps | 285 fps |
| 5760×2880 HEVC 8-bit, synthetic | 101 fps | 48 fps | 135 fps |

| Seek (median / p95, ms) | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| exact, noisy 5760×2880 HEVC | 638 / 855 | 131 / 245 | 123 / 244 |
| keyframe, noisy 5760×2880 HEVC | 586 / 698 | 50 / 57 | 45 / 51 |
| exact, X5 3840² stream (8K30) | 3641 / 6699 | 182 / 370 | 184 / 380 |
| keyframe, X5 3840² stream | 1623 / 1685 | 22 / 36 | 17 / 28 |
| exact, LRV 1664×832 | 43 / 50 | 18 / 23 | 17 / 21 |
| keyframe, LRV 1664×832 | 26 / 29 | 4.3 / 5.3 | 3.6 / 4.4 |

Upload (`bench_upload_5k7`), as above:

| Input | `write_texture` | belt | `write_texture`, 2 in flight | belt, 2 in flight | GPU ingest and mips |
|---|---:|---:|---:|---:|---:|
| 5760×2880 NV12 | 2.57 | 15.84 | 2.63 | 3.74 | 1.01 |
| 5760×2880 P010 | 4.31 | 4.32 | 5.93 | 6.21 | 1.24 |
| 3840² NV12 pair | 5.83 | 5.86 | 6.64 | 6.63 | 0.88 |
| 3840² P010 pair | 9.26 | 9.31 | 10.60 | 10.82 | 1.09 |

The playback benchmarks' first numbers, on the perf clips (D37), each
pass's decoded fps per second, unthrottled and in real time, then what
dropped after the first second and the stages at p50 / p95 in ms. The
5.7K rows are from odin's reruns at 1991a98 over Remote Control, after
the fixes (10-bit Vulkan Video's from the third, the rest from the
second) (rerun, no report: a Remote Control rerun; no report was
committed, so these rows can't be checked from the repo); the 8K rows
are the fifth run's, at 43abcda:

| Clip, decoder | Unthrottled | Real time | Dropped, decode-dropped | `download` | `upload_cpu` |
|---|---:|---:|---:|---:|---:|
| 5.7K 8-bit, Vulkan (Auto) | 121 (120 to 130) | 30 (0 to 129) | 0, 0 | 2.57 / 10.98 | 2.99 / 3.47 |
| 5.7K 8-bit, VA-API | 28 (25 to 51) | 28.5 (25 to 54) | 33, 33 | 31.16 / 66.02 | 5.42 / 6.37 |
| 5.7K 8-bit, software | 46.5 (40 to 53) | 30 (0 to 51) | 0, 0 | | 4.38 / 6.15 |
| 5.7K 10-bit, Vulkan (Auto) | 88 (62 to 98) | 30 (0 to 113) | 0, 0 | 4.97 / 25.82 | 5.89 / 7.22 |
| 5.7K 10-bit, VA-API | 17 (15 to 18) | 24 (22 to 28) | 409, 411 | 109.38 / 150.42 | 6.09 / 7.28 |
| 5.7K 10-bit, software | 33 (28 to 38) | 30 (0 to 40) | 20, 12 | | 11.88 / 16.14 |
| 8K 8-bit, Vulkan (Auto) | 38 (19 to 71) | 29 (0 to 61) | 34, 34 | 22.27 / 47.27 | 4.96 / 7.19 |
| 8K 8-bit, VA-API | 12 (10 to 15) | 24 (18 to 30) | 445, 454 | 123.79 / 221.99 | 5.98 / 6.80 |
| 8K 8-bit, software | 30 (24 to 31) | 30 (19 to 36) | 216, 183 | | 10.10 / 14.05 |

What these add:

- On odin only Vulkan Video plays 5.7K in real time. VA-API's download,
  the CPU reading the surface across PCIe, takes 31 ms a 5.7K NV12
  frame and 109 ms a P010 one, and it dropped 33 of 8-bit's frames and
  409 of 10-bit's in 20 s; software kept up at 8 bits and nearly at 10.
  Slice 5b's zero-copy removes both downloads.
- The 8K row predates the fixes: its downloads went into fresh 4 KiB
  pages while the cache filled, as the 5.7K ones did then (`download`
  22 ms at p50), so it is to be measured again.
- `download` and `upload_cpu` run on two threads, and even at 10 bits
  their p50s add up to 10.9 ms, under the third of a frame (11.1 ms)
  that would call for U2 (m1-plan section 4.4, D31).
- 10-bit's unthrottled pass ran at 17 to 20 fps for 3 s in one run at
  1991a98, while the cache passed 5 GiB, and at 48 fps or more in the
  next three, one with free memory fragmented (PROGRESS, "odin's fifth
  run").

Sixth run, H1 at main:
[`hw-reports/odin-303e3644be.md`](../hw-reports/odin-303e3644be.md) at
303e364, 2026-10-30 (PR #8, 9032 s, of which 3875 s made the perf
clips), the same machine and software. Tier 2: 31 of 32 passed and
`bench_playback_stitched_samples` skipped (no clip 12); Tier 1 failed
one engine test that needed more time under load (PROGRESS, "odin's
sixth run"). Decode and seek, against the fifth run's:

| Benchmark | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| X5 2× 1920² @ 119.88 | 0.72 × | 1.07 × | 1.66 × |
| X5 2× 2880² @ 59.94 | 0.65 × | 0.99 × | 1.61 × |
| X5 2× 3840² @ 25.00 | 0.52 × | 0.60 × | 2.23 × |
| X5 2× 3840² @ 29.97 | 0.44 × | 0.43 × | 1.94 × |
| LRV 1× 1664×832 @ 25.00 | 27.83 × | 24.08 × | 29.84 × |
| LRV 1× 1664×832 @ 29.97 | 31.88 × | 25.45 × | 34.55 × |
| 3840×1920 HEVC 8-bit, synthetic | 219 fps (180 to 229) **unstable** | 124 fps (57 to 125) **unstable** | 287 fps |
| 5760×2880 HEVC 8-bit, synthetic | 95 fps | 43 fps | 134 fps |

| Seek (median / p95, ms) | Software | VA-API | Vulkan Video |
|---|---:|---:|---:|
| exact, noisy 5760×2880 HEVC | 642 / 846 | 126 / 245 | 119 / 244 |
| keyframe, noisy 5760×2880 HEVC | 592 / 694 | 55 / 62 | 45 / 51 |
| exact, X5 3840² stream (8K30) | 3623 / 6653 | 182 / 370 | 183 / 380 |
| keyframe, X5 3840² stream | 1614 / 1656 | 22 / 35 | 17 / 28 |
| exact, LRV 1664×832 | 42 / 50 | 18 / 22 | 17 / 21 |
| keyframe, LRV 1664×832 | 26 / 29 | 4.3 / 5.0 | 3.7 / 5.0 |

Upload (`bench_upload_5k7`): within 4 % of the fifth run's at every
input (5.7K NV12 2.63 ms with `write_texture`, P010 4.47, the 3840²
pairs 5.85 and 9.44; GPU ingest and mips 1.01, 1.24, 0.89 and 1.09).

Playback, after H1's fixes, as in the table above:

| Clip, decoder | Unthrottled | Real time | Dropped, decode-dropped | `download` | `upload_cpu` |
|---|---:|---:|---:|---:|---:|
| 5.7K 8-bit, Vulkan (Auto) | 121 (119 to 130) | 30 (0 to 129) | 0, 0 | 2.59 / 11.30 | 3.69 / 5.04 |
| 5.7K 8-bit, VA-API | 27 (25 to 49) | 28 (25 to 49) | 30, 30 | 31.20 / 55.27 | 5.58 / 6.47 |
| 5.7K 8-bit, software | 47.5 (40 to 56) | 30 (0 to 54) | 0, 0 | | 4.35 / 6.39 |
| 5.7K 10-bit, Vulkan (Auto) | 90 (60 to 98) | 30 (0 to 102) | 0, 0 | 5.08 / 23.98 | 6.37 / 7.71 |
| 5.7K 10-bit, VA-API | 17 (16 to 18) | 25 (23 to 28) | 408, 408 | 109.92 / 146.69 | 6.07 / 6.94 |
| 5.7K 10-bit, software | 35 (26 to 38) | 30 (0 to 40) | 5, 0 | | 12.03 / 15.84 |
| 8K 8-bit, Vulkan (Auto) | 81 (67 to 84) | 30 (0 to 61) | 0, 0 | 4.59 / 27.06 | 6.10 / 7.04 |
| 8K 8-bit, VA-API | 14 (12 to 18) | 24 (21 to 31) | 434, 434 | 121.90 / 187.45 | 5.81 / 6.50 |
| 8K 8-bit, software | 30 (24 to 33) | 30 (13 to 36) | 158, 125 | | 10.35 / 14.42 |
| X5 8K30, Vulkan (Auto) | 79 (76 to 81) | 30 (29.5 to 60) | 0, 0 | 3.83 / 14.70 | 3.78 / 5.65 |
| X5 8K30, VA-API | 24 (22 to 28.5) | 30 (27 to 31.5) | 249, 244 | 35.07 / 69.57 | 4.96 / 6.08 |
| X5 8K25, Vulkan (Auto) | 75 | 25 (0 to 51) | 0, 0 | 9.96 / 29.20 | 2.55 / 3.50 |
| X5 8K25, VA-API | 42 (42 to 42.5) | 25 (0 to 44.5) | 0, 0 | 21.90 / 40.56 | 2.51 / 3.73 |

The X5 rows decode two lenses, each with its own decoder; their fps is
per lens. What these add:

- The 8K row measured again after the huge pages: Vulkan Video's
  download fell from 22 to 4.6 ms at p50, and 8K plays with nothing
  dropped. Every Vulkan Video run plays in real time, X5 8K30 included,
  with 2.6 × to spare unthrottled.
- VA-API's download is still the wall (31, 110 and 122 ms at p50), and
  zero copy (slice 5b, below) is what lifts it.
- VA-API's decode of the X5's 8K modes in `bench_samples_realtime_decode`
  came out at 0.60 and 0.43 × against the fifth run's 1.38 and 1.04,
  every run of the three alike, while the other modes and the
  synthetic decodes moved by 10 % or less. The first run had one run
  of each 8K30 and 2.9K60 at under half the median, so VA-API at these
  sizes has been slow before; slice 5b's odin run runs the bench at
  43abcda and at main to tell code from machine.
- It was the code: 43abcda ran at 1.32 and 0.93 ×, main at 0.61 and
  0.46 ×, and with transparent huge pages off (`PR_SET_THP_DISABLE`)
  main stayed at 0.60 and 0.43 ×. A test that played the 3840² modes
  with each of five allocators for the download pool, five rounds,
  twice (branch `diag/vaapi-8k-alloc`), had `av_buffer_alloc` at 1.32
  to 1.39 × at 25 fps and 0.95 to 1.08 × at 29.97 in all 20 runs, and
  every mapping (2 MiB aligned or not, advised or not, the data at the
  start or 64 bytes in) at about half on most runs. The speed followed
  the minor faults: 93 000 to 208 000 a run when fast, 0.7 to 3.4
  million when slow. 2880² was 1.0 × under every allocator. The faults
  aren't the pool's own: that bench's decoders take two buffers each,
  some 11 000 faults at 3840², and why the driver's side faults more
  beside mappings isn't known. So the pool takes VA-API's buffers from
  `av_buffer_alloc` again, and keeps the huge-page mappings for Vulkan
  Video's, which they made play (m1-plan amendment 18).
- With that fix (d8a9054) `bench_samples_realtime_decode` ran twice:
  VA-API at 1.39 and 1.39 × on the X5's 8K25 and 1.04 and 1.02 × on
  8K30, every run of three within 0.04 of its median; the 1920² and
  2880² modes, software and Vulkan Video within 4 % of before, and the
  LRV proxies within 16 % either way, as their small, fast decodes have
  moved before. Both 5.7K
  gates passed, Vulkan Video's rows as in the table above (unthrottled
  122.5 and 87 fps, nothing dropped) and VA-API's as before (download
  36 and 148 ms at p50): the noisy 5.7K clips weren't slowed by the
  mappings, and the copy is still VA-API's wall there. The download
  pool tests passed; VA-API's 3840×1920 NV12 took 1787 minor faults a
  frame in two runs of three where earlier runs took 116, the same two
  states as the 8K decode's, with the pool allocating nothing after
  the warm-up. The faults are the driver's (amendment 12).

Zero copy, path A (slice 5b, at f3e860d, PR #9,
`hw-reports/odin-5b-f3e860d/`): `zero_copy_matches_copy_path` passed
(HEVC Main, Main 10 and an X5 lens, 48 frames each, every import
byte-identical to the copy), `zero_copy_frame_matches_the_copy` passed
(H.264, HEVC Main and Main 10), and an 8K perf clip frame rendered
through `frame --zero-copy` was the same PNG as through `--decoder
vaapi`. `bench_x5_8k30_zero_copy_vs_copy`, unthrottled fps per lens and
the stages' p50 in ms, VA-API copied / VA-API imported / Vulkan Video
copied:

| X5 mode | Unthrottled | `upload_cpu` | `download` | Dropped after 1 s |
|---|---:|---:|---:|---:|
| 2× 1920² @ 119.88 | 142 / 265 / 259 | 1.03 / 0.32 / 1.00 | 6.24 / 1.70 / 2.94 | at the 60 Hz display's rate on all three, none decode-dropped |
| 2× 2880² @ 59.94 | 66 / 136 / 135 | 1.67 / 0.31 / 1.67 | 13.94 / 0.02 / 5.93 | 0 / 0 / 0 |
| 2× 3840² @ 25 | 24 / 76 / 63 | 2.55 / 0.50 / 3.61 | 22.46 / 0.03 / 13.00 | 0 / 25 (23 decode-dropped) / 0 |
| 2× 3840² @ 29.97 | 41 / 59 / 78 | 4.27 / 0.95 / 3.82 | 26.03 / 0.02 / 3.76 | 0 / 0 / 0 |

No import was refused (1175 to 3579 a mode). Imported, VA-API decodes
the 1920² and 2880² modes about twice as fast as copied, level with
Vulkan Video copied, and its upload's CPU time falls to a third or
less; the "download" left is the map. At 3840² it is three times as
fast at 25 fps and half again at 29.97, where Vulkan Video copied
stays ahead. VA-API's copied 3840² @ 25 row, 24 fps, is under the
sixth run's 42, as the slow allocator above would make it.

Zero copy, path B (slice 5b, at a13ee07, PR #10,
`hw-reports/odin-5b-b-a13ee07/`): `shared_vulkan_matches_copy_path`
passed (the same clips on Vulkan Video, 48 frames each, every copy out
of FFmpeg's image byte-identical to the download),
`shared_vulkan_frame_matches_the_copy` passed, and path A's check again.
The bench, VA-API copied / VA-API imported / Vulkan Video copied /
Vulkan Video copied out on the shared device (still on the slow
allocator, so VA-API's copied 8K rows are low):

| X5 mode | Unthrottled | `upload_cpu` p50 | `upload_gpu` p50 | `download` p50 | Dropped after 1 s (decode-dropped) |
|---|---:|---:|---:|---:|---:|
| 2× 1920² @ 119.88 | 136 / 256 / 255 / 277 | 0.82 / 0.27 / 0.83 / 0.56 | 0.28 / 0.40 / 0.28 / 0.35 | 6.16 / 1.89 / 3.00 / 0 | at the 60 Hz display's rate, none decode-dropped |
| 2× 2880² @ 59.94 | 68 / 136 / 133 / 143 | 1.51 / 0.29 / 1.52 / 0.76 | 0.55 / 0.82 / 0.56 / 0.74 | 13.77 / 0.01 / 6.08 / 0 | 0 on all four |
| 2× 3840² @ 25 | 43 / 76 / 74 / 78 | 2.49 / 0.33 / 2.50 / 1.46 | 1.70 / 2.07 / 1.71 / 2.06 | 21.84 / 0.02 / 9.94 / 0 | 0 / 19 (19) / 0 / 2 (2) |
| 2× 3840² @ 29.97 | 20 / 78 / 78 / 81 | 3.40 / 0.37 / 3.92 / 1.07 | 0.91 / 1.55 / 0.93 / 1.35 | 24.55 / 0.02 / 3.80 / 0 | 0 on all four |

No frame was refused on either path (1183 to 4440 a mode). Path B is
the fastest unthrottled in every mode, 3 to 9 % ahead of Vulkan Video
copied and VA-API imported, with a quarter to two thirds of Vulkan
Video copied's upload CPU time (its wait for the copy is in
`upload_cpu`) and no download at all. 3840² @ 25 is the one mode where zero copy decode-dropped in real
time, 19 frames imported and 2 copied out, as path A's 25 before.
Seventh run, H2:
[`hw-reports/odin-c9a4a55c18.md`](../hw-reports/odin-c9a4a55c18.md) at
c9a4a55, 2026-10-30 (PR #11, 6391 s), the same machine and software.
Tier 2: 37 of 39 passed, `gui_smoke` lost every run to a locked screen
(the rerun is below) and `bench_playback_stitched_samples` skipped (no
clip 12). Decode, seek and upload were within 10 % of the sixth run's,
except VA-API on the X5's 3840² streams: its decode back at 1.40 and
1.04 × real time with the download pool's allocator fix (d8a9054), and
its keyframe seek at 33 ms against 22. Playback, as in the sixth run's
table:

| Clip, decoder | Unthrottled | Real time | Dropped, decode-dropped | `download` | `upload_cpu` |
|---|---:|---:|---:|---:|---:|
| 5.7K 8-bit, Vulkan (Auto) | 123 (121 to 131) | 29.5 (0 to 129) | 0, 0 | 2.56 / 11.32 | 2.89 / 3.33 |
| 5.7K 8-bit, VA-API | 22 (21 to 30) | 28 (24 to 39) | 135, 135 | 33.06 / 93.60 | 3.55 / 3.96 |
| 5.7K 8-bit, software | 50 (44 to 57) | 30 (0 to 54) | 0, 0 | | 4.38 / 6.02 |
| 5.7K 10-bit, Vulkan (Auto) | 85 (64 to 109) | 30 (0 to 111) | 0, 0 | 5.16 / 24.09 | 6.09 / 6.87 |
| 5.7K 10-bit, VA-API | 14 (13 to 18) | 24 (21 to 26) | 448, 450 | 144.47 / 190.30 | 5.95 / 6.48 |
| 5.7K 10-bit, software | 37 (31 to 41) | 30 (0 to 41) | 0, 0 | | 10.89 / 14.98 |
| 8K 8-bit, Vulkan (Auto) | 81 (73 to 85) | 30 (0 to 61) | 0, 0 | 4.64 / 27.11 | 5.25 / 6.18 |
| 8K 8-bit, VA-API | 12.5 (10 to 15) | 24.5 (17 to 31) | 452, 455 | 115.86 / 215.29 | 5.70 / 6.03 |
| 8K 8-bit, software | 30 (26 to 37) | 30 (0 to 37) | 72, 56 | | 9.40 / 13.28 |
| X5 8K30, Vulkan (Auto) | 77 (75 to 80.5) | 30 (29.5 to 60) | 0, 0 | 4.86 / 11.51 | 3.99 / 5.05 |
| X5 8K30, VA-API | 23 (18 to 39.5) | 30 (25.5 to 42) | 0, 0 | 26.24 / 47.38 | 4.73 / 6.31 |
| X5 8K25, Vulkan (Auto) | 75 | 0 (0 to 50.5) | 0, 0 | 9.59 / 28.96 | 2.43 / 3.68 |
| X5 8K25, VA-API | 43.75 (43 to 44.5) | 0 (0 to 44.5) | 0, 0 | 22.57 / 43.11 | 2.46 / 3.52 |

What these add:

- Every Vulkan Video row plays in real time with nothing dropped, as
  in the sixth run, and the headless benches are clean where the
  window, below, wasn't.
- Vulkan Video's `upload_cpu` at 8 bits is a fifth lower than the
  sixth run's (2.89 against 3.69 ms at 5.7K, 5.25 against 6.10 at 8K),
  not yet explained.
- VA-API copied is still the slow path, and noisy: its X5 8K30 decode
  ran at 23 fps a lens here and 43 in the zero-copy bench's run of the
  same mode. The zero-copy bench's imported, Vulkan Video and path B
  rows were within 2 % of PR #10's, path B again the fastest
  unthrottled in every mode, and both zero-copy paths again dropped at
  3840² @ 25 in real time (29 frames imported and 26 on path B, all
  but one of each decode-dropped).

The GUI, `gui_smoke` (D40), rerun with the screen unlocked at 45267d1
(PR #11, [`hw-reports/odin-45267d1-gui.md`](../hw-reports/odin-45267d1-gui.md)):
the seam clip and the sync flash and beep passed at 100 % presented
and a UI p99 of 17.0 ms, and all five screenshots were right. The
noisy 5.7K 8-bit clip dropped 140 of 599 frames with a UI p99 of
49.9 ms, and the 10-bit clip and the X5 pair presented 69 % and 75 %
of the UI frames expected, the UI at about 30 Hz for stretches, which
the gate then read as the compositor not drawing (fixed: D40). In the
window, Vulkan Video's `download` was 19.2 / 73.4 ms at 5.7K 8-bit,
against 2.56 / 11.32 headless. Smoke runs of the three on their own
(branch `diag/gui-5k7`, 20 s each), the presented share of the UI
frames expected and eframe's own work per UI pass at p50:

| Clip | Copy, `write_texture` | Copy, staging belt | Zero copy, path B |
|---|---:|---:|---:|
| 5.7K 8-bit | 84 % and 77 %, 3.0 ms | 86 %, 1.3 ms | 96 %, 0.9 ms |
| 5.7K 10-bit | 51 %, 6.4 ms | 81 %, 1.5 ms | 94 %, 0.9 ms |
| X5 8K30 pair | 64 %, 4.6 ms | 98 %, 1.3 ms | 99 %, 1.05 ms |

`write_texture` holds wgpu's queue locked through its copy of each
frame, and the UI thread's own buffer writes and submit wait for it;
the belt doesn't, and is now the player's upload path (D31). What the
belt leaves is the copy path's own traffic, the download and the
upload of every frame on the one queue the window presents from. Zero
copy has neither, and missed 3 to 5 frames in 20 s (UI p99 22 to
50 ms); it is now the default for Vulkan Video (D25). The GPU was 16 % busy at 1065 MHz shader and 456 MHz memory
clocks under amdgpu's automatic power levels, the CPU 94 % idle, and a
browser was playing video in the background. The headless
`bench_playback_realtime_5k7_8bit` passed meanwhile.

With zero copy the default, `gui_smoke` at 36041f7 (PR #11) presented
95 %, 94 % and 99 % on the noisy 5.7K 8- and 10-bit clips and the X5
pair, with 39, 44 and 16 late UI passes after the first second, the
UI's own work under 1.5 ms and its acquire under 0.2 ms. Each late gap
came after the present: RADV lists the swapchain image the UI holds in
every submission on its device, amdgpu makes each a writer of it, and
mutter waits for them, an I-frame decode's 40 ms included (D41).
Diagnostic smoke runs (branch `diag/late-ui`, 20 s each): the late UI
passes after the first second in each run, and presented and the UI's
p99 in the first:

| Run | Late | Presented | UI p99 |
|---|---:|---:|---:|
| 5.7K 8-bit | 27, 37, 28 | 95.8 % | 49.9 ms |
| 5.7K 8-bit, the gate | 1, 2 | 99.9 % | 17.05 ms |
| 5.7K 8-bit, the gate held 5 ms | 2 | | |
| 5.7K 8-bit, no mips | 16 | 98 % | 33 ms |
| 5.7K 10-bit | 54 | 91.7 % | |
| 5.7K 10-bit, the gate | 2 | 99.8 % | 17.08 ms |
| X5 8K30 pair | 5 | 99.55 % | |
| X5 8K30 pair, the gate | 3 | 99.7 % | |

The gate's longest wait was 2.1 ms (5.1 ms held 5 ms), and no run with
it dropped a frame. Of the late passes without it, 20 of 27, 32 of 37,
25 of 28, 53 of 54 and 5 of 5 had a decode or upload submitted between
the acquire and the present; the rest an I-frame decode still running.
The few left with it are 26 to 33 ms gaps with nothing submitted: the
compositor's own.

`gui_smoke` with the gate (branch `m1/submit-gate` at 0a72983, an
early check before main) passed all five runs: presented 99.8 % to
99.9 %, the UI's p50 / p99 16.7 / 17.0 to 17.1 ms, nothing dropped,
one late pass a run of 28 to 30 ms with nothing slow in its gap, and
the UI's own work 0.9 / 1.1 ms (1.0 / 1.4 on the X5 pair). The gate
held 813, 829, 230, 14 and 1023 submissions (the 5.7K clips, the seam,
the sync clip, the X5 pair), the longest 2.3 ms. The `decode` and
`upload_cpu` stages now count those waits: their p50 went from about
0.7 to 2.8 ms and from 1.2 to 3.1 ms at 5.7K.


Eighth run, H3:
[`hw-reports/odin-0d491ae.md`](../hw-reports/odin-0d491ae.md) at
0d491ae, 2026-10-30 (PR #12, 5868 s), the same machine and software,
with the submit gate (D41). Tier 1 on odin: 767 of 767. Tier 2: 36 of
40 passed, the stitched-samples bench skipped (no clip 12), and three
failed. `gui_smoke` passed all five runs at 100 % presented, the UI's
p99 at 17.0 to 17.2 ms and nothing dropped, the gate's longest wait
2.48 ms.

- Both 5.7K gates failed on Vulkan Video's copy path, the gated run
  then: the 10-bit clip's unthrottled seconds fell to 11 to 15 fps for
  five seconds (61, 43, 14, 11, 15, 14, 11, 31, then 95 to 99) and its
  real-time pass dropped 69 frames between seconds 5 and 9; the 8-bit
  clip's fell to 27 (109, 110, 66, 32, 27, 87, 130). The 10-bit rerun,
  with 15.7 GB free, passed; an 8-bit rerun with 4.5 GB free fell to
  21. The machine had about 46 GB of page cache: each new huge-page
  download buffer compacted memory directly (THP defrag `madvise`;
  `compact_stall` up about 15 000 and `thp_fault_fallback` 12 500 over
  the failing run) while the cache filled. The gated run is now the
  app's own path, zero copy (D42).
- `zero_copy_matches_copy_path` (path A, opt-in) failed once: an X5
  lens's frame 26 imported rendered other bytes than its download. Its
  rerun passed, and so did ten more with the diagnostics that would say
  how (below); the cause isn't known.

At 8d5c943 (branch `m1/h3`, over Remote Control), with about 15.5 GB
free and no compaction, both gates passed twice, on path B (rerun, no
report: a Remote Control rerun; no report was committed, so these rows
can't be checked from the repo). Each gated run's 60 s, and `Auto`'s
copy path recorded for 20 s, run 1 / run 2:

| Clip, path | Unthrottled | Real time, decoded | Dropped, decode-dropped, late | `decode` p50 / p95 | `upload_cpu` p50 / p95 | `upload_gpu` p50 / p95 |
|---|---:|---:|---:|---:|---:|---:|
| 5.7K 8-bit, zero copy | 129.5 (128 to 131) / 129 (129 to 131) | 30 (12 to 46) | 0, 0, 0 | 0.66 / 23.82 | 1.29 / 1.49 | 1.77 / 1.85 |
| 5.7K 8-bit, copied | 110 (108 to 128) / 109 (108 to 129) | 30 (0 to 61) | 0, 0, 0 | 1.17 / 21.44 | 3.60 / 3.93 | 1.04 / 2.07 |
| 5.7K 10-bit, zero copy | 129 (129 to 130) / 129.5 (128 to 130) | 30 (12 to 46) | 0, 0, 0 | 0.54 / 31.23 | 1.63 / 1.91 | 2.52 / 2.87 |
| 5.7K 10-bit, copied | 84 (63 to 107) / 88.5 (64 to 109) | 29.5 (0 to 61) | 0, 0, 0 | 1.15 / 20.69 | 6.43 / 7.26 | 1.49 / 4.08 |

The stages are run 1's; run 2's were within 0.2 ms. Path B took 2385
to 2388 frames on the GPU a run and refused none, and downloaded
nothing; the copied rows' `download` was 5.05 / 28.76 ms (10-bit) and
6.57 / 27.18 ms (8-bit). Zero copy decodes the 10-bit clip half again
as fast as the copy, and the 8-bit clip a sixth faster, unthrottled;
its real-time decode keeps no more than the decoder's surfaces ahead
(12 to 46 a second), where the copy fills the cache at up to 61. These
runs had memory to spare, so they don't show the copy path's slump.
`zero_copy_matches_copy_path` passed 10 of 10 meanwhile. It mismatched
again in M2's full run at 0663e05, on the same frame and view (below):
of its 22 runs on odin up to 04d15be, those two, both in full-suite
runs, are its only failures, and D77 gives the probable cause.

M2's runs, the export (6993987 to 04d15be). The ordinals above and
below count odin's decode and playback runs; these are M2's export and
its GUI, from M2.5's run at 6993987 to M3.8's at 04d15be, each with
Mesa 26.2.5 and FFmpeg 8.1.3.

`bench_export_4k30_vaapi`, frames a second (median of 3 runs, and
range), from
[`odin-6993987-m25.md`](../hw-reports/odin-6993987-m25.md):145-168
(M2.5, `--only tier2_export`, 2026-10-31, PR #17),
[`odin-0663e057fe.md`](../hw-reports/odin-0663e057fe.md):175-198 (M2's
full run, below) and
[`odin-5316176-pace.md`](../hw-reports/odin-5316176-pace.md):156-179
(M2.10's first rerun, PR #20). The gate, the first row at 30 fps or
more, passed each time:

| Export | 6993987 | 0663e05 | 5316176 |
|---|---:|---:|---:|
| H.264 at High (the gate) | 32.46 (31.72 to 34.15) | 33.96 (33.96 to 33.97) | 33.92 (32.69 to 33.92) |
| HEVC at High | 44.38 (44.18 to 44.39) | 44.05 (43.99 to 44.05) | 44.16 (44.12 to 44.38) |
| H.264 draft, to 1920×1080 | 54.87 (53.86 to 54.92) | 53.76 (53.69 to 54.09) | 53.13 (52.93 to 53.81) |
| H.264 at High from the LRV (114 frames) | 46.76 (46.33 to 47.30) | 46.84 (46.67 to 47.81) | 47.42 (46.82 to 47.82) |

Each stage's busy time a frame, in ms, from the same lines, **unstable**
where the report marks it:

| Export, report | decode | render | readback | encode |
|---|---:|---:|---:|---:|
| H.264 at High, 6993987 | 29.93 | 9.71 | 3.01 | 6.61 **unstable** |
| H.264 at High, 0663e05 | 28.53 | 9.85 | 2.94 | 6.70 |
| H.264 at High, 5316176 | 28.58 | 9.95 | 3.17 **unstable** | 6.95 **unstable** |
| HEVC at High, 6993987 | 22.05 | 10.30 | 2.94 | 6.98 |
| HEVC at High, 0663e05 | 22.22 | 10.30 | 3.03 | 6.91 |
| HEVC at High, 5316176 | 22.19 | 10.31 | 3.15 | 6.88 |
| H.264 draft, 6993987 | 17.84 | 8.97 | 3.32 | 2.79 **unstable** |
| H.264 draft, 0663e05 | 18.17 | 9.08 | 3.30 | 2.70 |
| H.264 draft, 5316176 | 18.43 | 7.99 | 1.23 | 2.08 |
| H.264 at High from the LRV, 6993987 | 15.71 | 5.54 **unstable** | 13.54 **unstable** | 15.90 |
| H.264 at High from the LRV, 0663e05 | 15.72 | 4.89 **unstable** | 14.41 **unstable** | 16.11 |
| H.264 at High from the LRV, 5316176 | 15.53 | 6.13 **unstable** | 12.97 **unstable** | 15.92 |

Decode dominates: on the 5.7K clip its time a frame is within a
millisecond of the whole export's (1000 / fps) in every run, while the
render thread's (render and readback, 9 to 13.5 ms) and encode's (2 to 7
ms) are well under it, so the gate is decode-bound. From the LRV the
render thread, about 19 ms a frame, is the busiest.

`bench_export_vaapi_levels` at 6993987 (`odin-6993987-m25.md`:169-231):
frames a second, with 0663e05's in brackets
(`odin-0663e057fe.md`:199-261), then the worst luma PSNR in dB and the
bitrate in Mb/s, which 0663e05 repeated to the digit. Each is one 2 s
export, where the 4K30 bench's are 10 s.

| Level | h264_vaapi | hevc_vaapi | av1_vaapi |
|---|---:|---:|---:|
| speed (1) | 35.26 (35.17) / 45.20 / 36.60 | 38.16 (40.03) / 47.16 / 28.91 | 38.51 (39.64) / 43.02 / 15.04 |
| balanced (3) | 37.54 (37.37) / 44.71 / 28.52 | 39.17 (39.40) / 46.44 / 25.70 | 39.66 (40.45) / 43.55 / 20.61 |
| balanced vbaq (19) | 29.97 (37.28) / 45.20 / 33.50 | 39.29 (39.37) / 47.16 / 27.98 | 29.86 (35.23) / 43.65 / 20.77 |
| quality (5) | 25.38 (26.61) / 44.71 / 28.59 | 35.55 (39.25) / 46.44 / 25.60 | 32.52 (33.04) / 43.56 / 20.66 |
| quality pre-encode (13) | 27.63 (26.14) / 44.71 / 26.66 | 36.68 (40.25) / 46.44 / 26.19 | 30.84 (31.62) / 43.00 / 14.84 |
| quality pre-encode vbaq (29) | 25.91 (24.99) / 45.20 / 36.20 | 36.91 (37.08) / 47.16 / 27.44 | 25.51 (31.50) / 43.03 / 15.74 |
| high quality pre-encode vbaq (31) | 27.24 (30.64) / 45.20 / 36.20 | 37.02 (39.92) / 47.16 / 27.90 | 18.73 (20.37) / 43.03 / 16.36 |

The export uses 29 for High and 3 for Medium and Small
(`EncoderSetup::vaapi`).

Parity, `export_vaapi_matches_software`: the worst luma PSNR in dB and
SSIM over every frame, VA-API against its software twin, with each
export's bitrate in Mb/s, and the VA-API floor (odin's measure less 3
dB and 0.003, in `tier2_export.rs`). The H.264 and HEVC rows are
6993987's (`odin-6993987-m25.md`:243-248); that run failed on AV1, whose
1080 × 1080 export VCN 4 padded to 1088 × 1082 (:133). The AV1 cases
moved to 2560 × 1440 and 3840 × 1920, which it doesn't pad, and the
rerun at 6ed8172
([`odin-6ed8172-m25b.md`](../hw-reports/odin-6ed8172-m25b.md):127-136,
PR #18) passed, its H.264 and HEVC rows 6993987's to the digit; 0663e05
(:685-694) and 5316176 (:190-199) repeated every row.

| Format | VA-API | Software | VA-API's floor |
|---|---:|---:|---:|
| H.264 | 50.78 / 0.99729 (5.9) | libx264 52.32 / 0.99817 (2.6) | 47.7 / 0.994 |
| HEVC Main | 53.15 / 0.99808 (5.8) | libx265 53.07 / 0.99834 (1.0) | 50.1 / 0.995 |
| HEVC Main 10 | 54.30 / 0.99914 (9.3) | libx265 58.95 / 0.99962 (1.7) | 51.3 / 0.996 |
| AV1 | 49.95 / 0.99673 (2.4) | libsvtav1 51.60 / 0.99778 (1.6) | 46.9 / 0.993 |
| AV1, 10-bit | 47.28 / 0.99663 (2.5) | libsvtav1 60.37 / 0.99969 (1.6) | 44.2 / 0.993 |

M2's full run: [`odin-0663e057fe.md`](../hw-reports/odin-0663e057fe.md)
at 0663e05, 2026-10-31 (PR #19, 6810 s), with
[`odin-0663e05-125.md`](../hw-reports/odin-0663e05-125.md) for the GUI
at GNOME's 125 %. Tier 1 on odin: 1183 passed (:28). Tier 2: 44
passed, 2 failed and 1 skipped (:26): `gui_smoke` failed while the
export ran (below); `zero_copy_matches_copy_path` (path A) failed on an
X5 lens's frame 26, 19 of 2 764 800 channel values off by 0.0863 at
most, which rendered again as the copy (:153-160), as at 0d491ae; and
the stitched-samples bench skipped (no clip 12). Every export test
passed (:87-90). Its playback rows (:283-348 and :403-420): the gated
5.7K runs on path B, and `Auto`'s copy path (`Vulkan (Auto)`), VA-API
and software recorded:

| Clip, decoder | Unthrottled | Real time, decoded | Dropped, decode-dropped, late |
|---|---:|---:|---:|
| 5.7K 8-bit, zero copy (the gate) | 129 (128 to 130) | 30 | 0, 0, 0 |
| 5.7K 8-bit, Vulkan (Auto) | 78 (17 to 124) | 29 | 1, 0, 0 |
| 5.7K 8-bit, VA-API | 26 (24 to 31) | 27.5 | 265, 265, 1138 |
| 5.7K 8-bit, software | 48 (39 to 57) | 30 | 0, 0, 0 |
| 5.7K 10-bit, zero copy (the gate) | 128 (128 to 129) | 30 | 0, 0, 0 |
| 5.7K 10-bit, Vulkan (Auto) | 14 (8 to 94) | 24.5 | 228, 227, 562 |
| 5.7K 10-bit, VA-API | 14 (12 to 18) | 24 | 453, 456, 1138 |
| 5.7K 10-bit, software | 35 (25 to 39) | 30 | 0, 0, 34 |
| 8K 8-bit, Vulkan (Auto) | 77.5 (59 to 83) | 30 | 0, 0, 0 |
| 8K 8-bit, VA-API | 12 (10 to 16) | 24 | 458, 458, 1138 |
| 8K 8-bit, software | 30 (25 to 34) | 30 | 143, 109, 531 |
| X5 8K30 pair, Vulkan (Auto) | 76 (10 to 79) | 30 | 112, 105, 155 |
| X5 8K30 pair, VA-API | 38 (37.5 to 39.5) | 30 | 347, 346, 1140 |
| X5 8K30 pair, software | 11.25 (10 to 24.5) | 0 | 426, 426, 1140 |

The copy path's drops over odin's runs are below, after M3.8's.

The GUI while exporting: `gui_smoke`'s runs 0 to 2 export the project
while they play, run 0 the noisy 5.7K 8-bit clip beside a 1080p H.264
export, run 1 the 10-bit one beside an 8K 360 HEVC export, run 2 the
3840×1920 seam beside a 4K flat H.264 export with motion blur. Each
cell is the report's "The export while it played" line: the UI frames
presented while it ran, the UI's p99 in ms, the video frames dropped
and the export's seconds. The gates are `gui_smoke`'s own: 90 %
presented, a p99 of at most 1.5 refresh periods (25.0 ms at odin's 60
Hz) and at most 0.1 % dropped; the last column is the whole
`gui_smoke` verdict. Between the reports the export's pace changed
(D56): 5316176 waits for the GPU without wgpu's lock and works in
smaller units, 3c1a727 renders on a device of its own, 5c3e3a3 lets the
viewer keep its lead, b77e65a takes turns with it, from a177ea9 the
export stands aside while the viewer plays, and from 5b907e3 nothing of
it starts until the viewer stops. From a177ea9 the line counts the time
it ran while the viewer played; a177ea9's export seconds include about
19 s standing aside (9 s in the blur run), and from 5b907e3 they are
about the time it ran once the viewer stopped.

| Report | 1080p, H.264 | 8K 360, HEVC | 4K flat with blur, H.264 | `gui_smoke` | Lines |
|---|---:|---:|---:|---|---|
| [0663e05](../hw-reports/odin-0663e057fe.md) | 91 %, 82.8, 1, 1.8 | 85 %, 40.9, 1, 7.8 | 58 %, 65.1, 28, 6.0 | FAIL | 866, 876, 886 |
| [5316176](../hw-reports/odin-5316176-pace.md) | 94 %, 83.2, 1, 1.6 | 95 %, 33.6, 3, 6.1 | 66 %, 100.2, 0, 13.9 | FAIL | 223, 233, 243 |
| [3c1a727](../hw-reports/odin-3c1a727-pace2.md) | 89 %, 83.2, 2, 1.8 | 90 %, 37.2, 3, 6.4 | 99 %, 30.8, 0, 6.3 | FAIL | 174, 184, 194 |
| [5c3e3a3](../hw-reports/odin-5c3e3a3-pace3.md) | 90 %, 83.1, 2, 1.7 | 94 %, 34.5, 3, 6.5 | 99 %, 29.8, 0, 6.3 | FAIL | 174, 184, 194 |
| [b77e65a](../hw-reports/odin-b77e65a-share.md) | 96 %, 33.5, 1, 4.3 | 93 %, 34.7, 1, 6.6 | 99 %, 29.8, 0, 6.7 | FAIL | 173, 183, 193 |
| [a177ea9](../hw-reports/odin-a177ea9-pause.md) | 100 %, 17.4, 1, 20.3 | 100 %, 17.0, 1, 25.2 | 100 %, 17.1, 0, 14.4 | FAIL | 169, 179, 189 |
| [5b907e3](../hw-reports/odin-5b907e3-pause2.md) | 100 %, 17.3, 0, 1.4 | 100 %, 17.0, 0, 6.3 | 100 %, 17.3, 0, 5.4 | PASS | 146, 156, 166 |
| [0c0296b](../hw-reports/odin-0c0296b-a2.md) | 100 %, 17.1, 0, 1.5 | 100 %, 17.2, 0, 6.6 | 100 %, 17.2, 0, 5.5 | PASS | 147, 157, 167 |
| [9ab8091](../hw-reports/odin-9ab8091-m38.md) | 99 %, 17.2, 1, 1.6 | 99 %, 17.2, 2, 7.1 | 100 %, 17.9, 0, 5.5 | FAIL | 653, 663, 673 |
| [04d15be](../hw-reports/odin-04d15be-m38b.md) | 100 %, 17.2, 0, 1.4 | 100 %, 17.2, 0, 6.3 | 100 %, 17.2, 0, 5.5 | PASS | 1309, 1319, 1329 |

9ab8091's runs 0 and 1 failed the drop gate alone, on 1 and 2 frames
of 569 (:641-642), which PROGRESS puts down to the desktop's load. The
twins at GNOME's 125 %, `<report>-125.md`, `gui_smoke` and `gui_proto`
only:

| Report | 1080p, H.264 | 8K 360, HEVC | 4K flat with blur, H.264 | `gui_smoke` | Lines |
|---|---:|---:|---:|---|---|
| [0663e05](../hw-reports/odin-0663e05-125.md) | 90 %, 83.0, 3, 1.7 | 85 %, 50.3, 3, 7.8 | 45 %, 83.9, 50, 5.9 | FAIL | 179, 189, 199 |
| [5316176](../hw-reports/odin-5316176-pace-125.md) | 54 %, 83.1, 12, 2.6 | 91 %, 44.7, 3, 6.5 | 64 %, 100.3, 0, 13.9 | FAIL | 178, 188, 198 |
| [3c1a727](../hw-reports/odin-3c1a727-pace2-125.md) | 94 %, 66.6, 1, 1.6 | 90 %, 50.1, 6, 6.5 | 99 %, 19.2, 0, 6.3 | FAIL | 172, 182, 192 |
| [5c3e3a3](../hw-reports/odin-5c3e3a3-pace3-125.md) | 94 %, 65.8, 1, 1.6 | 96 %, 34.1, 2, 6.6 | 99 %, 33.0, 0, 6.3 | FAIL | 173, 183, 193 |
| [b77e65a](../hw-reports/odin-b77e65a-share-125.md) | 95 %, 33.2, 3, 4.3 | 90 %, 50.2, 1, 6.6 | 100 %, 19.2, 0, 6.7 | FAIL | 172, 182, 192 |
| [a177ea9](../hw-reports/odin-a177ea9-pause-125.md) | 100 %, 17.1, 1, 20.3 | 100 %, 17.1, 1, 25.3 | 100 %, 17.9, 0, 14.4 | FAIL | 169, 179, 189 |
| [5b907e3](../hw-reports/odin-5b907e3-pause2-125.md) | 100 %, 17.0, 0, 1.4 | 100 %, 17.0, 0, 6.4 | 100 %, 17.4, 0, 5.5 | PASS | 146, 156, 166 |

The toolkit check, `gui_proto` (D53): the timeline prototype's script
(zoom, drag, ripple trim, pan; 500 clips on 6 tracks) for 20 s at each
egui zoom; after its first second a run must present 99 % of the
frames, each pass's own work must have a p99 under the refresh period
and the interval between passes a p99 of at most 1.5 periods, and
every action must land. Every run passed, at 60 Hz, at a9d7028 (M2.2b,
2026-10-30, PR #15), its twin at GNOME's 125 % and 0663e05 with its
twin:

| Report | Run | Pixels a point | Presented | Late | Interval p50 / p99 ms | Work p50 / p99 ms | Building p99 ms |
|---|---|---:|---:|---:|---:|---:|---:|
| [a9d7028](../hw-reports/odin-a9d7028-proto.md):133 | egui zoom 1 | 1 | 99.8 % | 2 | 16.7 / 17.6 | 0.6 / 1.7 | 0.3 |
| a9d7028:134 | egui zoom 1.25 | 1.25 | 100.0 % | 0 | 16.7 / 17.1 | 0.5 / 1.6 | 0.3 |
| a9d7028:135 | egui zoom 1.5 | 1.5 | 100.0 % | 0 | 16.7 / 17.1 | 0.6 / 1.7 | 0.3 |
| [a9d7028 at 125 %](../hw-reports/odin-a9d7028-proto-125.md):133 | egui zoom 1 | 1.25 | 100.0 % | 0 | 16.7 / 17.1 | 0.6 / 1.6 | 0.3 |
| [0663e05](../hw-reports/odin-0663e057fe.md):916 | egui zoom 1 | 1 | 99.9 % | 1 | 16.7 / 17.0 | 0.9 / 2.5 | 0.5 |
| 0663e05:917 | egui zoom 1.25 | 1.25 | 100.0 % | 0 | 16.7 / 17.0 | 0.9 / 2.1 | 0.4 |
| 0663e05:918 | egui zoom 1.5 | 1.5 | 100.0 % | 0 | 16.7 / 17.0 | 0.9 / 2.4 | 0.4 |
| [0663e05 at 125 %](../hw-reports/odin-0663e05-125.md):229 | egui zoom 1 | 1.25 | 100.0 % | 0 | 16.7 / 17.0 | 0.9 / 2.1 | 0.4 |

D52's 4K30 figures (DECISIONS.md) are 6993987's above, rounded, and its
AV1 parity 6ed8172's. Its "8K 360 export through av1_vaapi ran at
10.0 fps, 35.3 Mb/s" is in no report: `export_360_8k_vaapi` printed it
to stderr, which the test harness drops when a test passes. The test
now records both as `360 8k export <encoder>` rows, and odin's report at
0b3ab9b (PR #35) carries them: 10.16 fps and 35.30 Mb/s through
av1_vaapi
([`odin-0b3ab9b4d0.md`](../hw-reports/odin-0b3ab9b4d0.md):252-253).

Ninth run, M3.1's pair decode: at 0444568 (branch `m3/decode`, over
Remote Control), 2026-11-01 (PR #27). Its log,
`hw-reports/odin-0444568-k1k3.log`, holds only cargo's output (rerun, no
report: a Remote Control rerun; no report was committed, so these rows
can't be checked from the repo); the same code's K1 and K3 rows are in
[`odin-b27c0f9-m31.md`](../hw-reports/odin-b27c0f9-m31.md):137-187 (the
tenth run, below) and its verdicts in
[`odin-3fe071e-m31b.md`](../hw-reports/odin-3fe071e-m31b.md):320-325
(the eleventh). `bench_export_pair_decode` on clip 9 (the X5's 8K30,
2×3840²), 600 frames a lens, in 1131 s; MemFree read 0 GB before it,
with about 44 GB of page cache. K1, beside a VA-API H.264 encode of a
3840×2160 frame at 30 fps, the slower lens's fps (runs; median):

| Path | Serial | A thread a lens |
|---|---:|---:|
| Vulkan Video download | 33.2, 33.2, 33.1; 33.2 | 32.0, 32.0, 31.9; 32.0 |
| VA-API download | 18.5, 18.4, 18.5; 18.5 | 14.2, 14.3, 14.1; 14.2 |
| Software | 13.6 | 13.8 |

K1 is Redirect 2 (M3 plan 4.3): no setup reaches 36 fps a lens. K3, the
same clip alone, each run in a child process of its own, peak RSS
growth in MiB:

| Path | Lens 0 alone | Pair, serial | Pair, a thread a lens | Pass at 2.2 × lens 0 |
|---|---:|---:|---:|---:|
| VA-API download | 246 | 423 | 443 | 542 |
| Vulkan Video download | 226 | 410 | 406 | 497 |
| Software | 1230 | 2451 | 2452 | 2706 |

The first three columns are the report's bench rows (147 to 187, to
two decimals, such as 225.79 and 1230.06 MiB) rounded to the MiB. The
last is the bound the code computes, `k3` in
`crates/export/tests/tier2_pair_decode.rs`: `K3_FACTOR` (2.2) × lens
0's growth before any rounding, 2.2 × 246.36 = 541.99, 2.2 × 225.79 =
496.74 and 2.2 × 1230.06 = 2706.13 MiB, printed to the MiB in the
report's K3 lines (387 to 389) and held as 542, 497 and 2706 by
`tier2_export.rs`'s `k3_bound_mib`. Until 2026-12-01 this table cut
four figures (422, 225, 496 and 2451, from 422.82, 225.79, 496.74 and
2451.57) and gave 2705, which no rounding of 2706.13 gives. K3 passes
on every path; each pair
run had 10 frames alive at its peak (211 MiB), lens 0 alone 5. In those
runs alone, Vulkan Video decoded one lens at 155 fps and the pair at 78
to 79 a lens; VA-API's lens 0 alone at 28.6 and the serial pair's slower
lens at 41.3, with a thread a lens at 12.9, which isn't explained yet.

Tenth run, M3.1's perf pairs:
[`hw-reports/odin-b27c0f9-m31.md`](../hw-reports/odin-b27c0f9-m31.md)
(the code is 0444568's; the name is the report commit's), 2026-11-01,
the same PR. `cargo xtask hw-test --no-tier1 --only
bench_export_pair_decode --only bench_playback_x5_raw --only
zero_copy_matches_copy_path` in 5634 s: 3 passed. The three two-track
perf clips took 3501 s to make:

| Clip | Size | Bitrate a lens | Made in |
|---|---:|---:|---:|
| `pair-hevc8-3840-2997-noisy-20s.mp4` | 163 MB | 65.3 Mbit/s | 1655 s |
| `pair-hevc8-2880-5994-noisy-10s.mp4` | 100 MB | 80.2 Mbit/s | 894 s |
| `pair-hevc8-2880-2997-noisy-20s.mp4` | 201 MB | 80.2 Mbit/s | 952 s |

Their software decode and coding weren't in the run's `--only`, so the
too-easy flags and the coding cells come from odin's next run (stamps
from e29bd53 remake the pairs once). Clip 9's K1 and K3 rows repeat the
ninth run's within 0.2 fps and 1 MiB; the encode beside held 30.0 fps
on the hardware paths and 29.8 to 30.0 in software. The pairs beside
the encode, the slower lens's median (K2's export half is huginn's
rule; these are odin's):

| Clip | Path | Serial | A thread a lens |
|---|---|---:|---:|
| 2×2880² at 29.97 | VA-API download | 26.3 | 29.2 |
| 2×2880² at 29.97 | Vulkan Video download | 47.2 | 45.4 |
| 2×2880² at 29.97 | Software | 58.5 | 58.0 |

Alone, the slower lens of each pair (fps), beside the X5's files of the
same size:

| Pair | VA-API serial | VA-API a thread a lens | Vulkan Video serial | Software serial |
|---|---:|---:|---:|---:|
| perf 2×3840² at 29.97 | 31.1 | 17.9 | 79.2 | 42.8 |
| clip 9, 2×3840² at 29.97 | 39.6 | 13.0 | 77.5 | 13.9 |
| perf 2×2880² at 59.94 | 64.3 | 71.7 | 132.3 | 79.1 |
| clip 3, 2×2880² at 59.94 | 64.8 | 70.6 | 131.5 | 43.3 |

So the perf pairs are as hard as the X5's files on the engines and
1.8 to 3.1 times easier in software, where the 150 fps too-easy flag
doesn't catch it at these sizes: they stand in for the X5 on hardware
decode only. VA-API's slow thread-a-lens pair at 2×3840² (and lens 0
alone at 28.5 fps under the serial pair's 39.6) repeats the ninth run's,
so the huge-page guess is weaker; at 2×2880² threads are as fast or
faster.

`bench_playback_x5_raw`'s pair rows, unthrottled on odin's default
(Vulkan, Auto, zero copy; no frame refused, nothing downloaded):

| Pair | fps (range) | Decode p50 / p95 | Upload CPU p50 / p95 | Upload GPU p50 / p95 |
|---|---:|---:|---:|---:|
| 2×3840² at 29.97 | 84.0 (82.5 to 85.0) | 11.49 / 11.96 ms | 0.83 / 1.12 ms | 1.09 / 1.11 ms |
| 2×2880² at 59.94 | 145.5 (144.5 to 146.0) | 6.73 / 6.97 ms | 0.65 / 0.85 ms | 0.66 / 0.67 ms |
| 2×2880² at 29.97 | 119.5 (117.5 to 120.0) | 8.03 / 9.18 ms | 0.64 / 0.90 ms | 0.66 / 0.67 ms |

Eleventh run, the perf pairs' coding:
[`hw-reports/odin-3fe071e-m31b.md`](../hw-reports/odin-3fe071e-m31b.md)
at 3fe071e (branch `m3/decode`, over Remote Control), 2026-11-01 (PR
#28). `cargo xtask hw-test --no-tier1 --only
bench_perf_clips_software_decode --only bench_export_pair_decode` in
5495 s: 2 passed. The new stamps made the three pairs again (in 1669,
950 and 960 s) at the same sizes and bitrates. Each lens's software
decode, alone, and its coding read back from the file, beside the
masters' (read in the cloud; the X5 codes both lenses alike, with no
user-data SEI):

| Clip | Software decode | IDR every | Pictures by NAL type |
|---|---:|---:|---|
| perf 2×3840² at 29.97, lens 0 | 64.8 fps | 60 | TRAIL_R 590, IDR_N_LP 10 |
| perf 2×3840² at 29.97, lens 1 | 64.9 fps | 60 | TRAIL_R 590, IDR_N_LP 10 |
| `_004`, 8K30 (clip 1), each lens | | 60 | TRAIL_R 112, IDR_W_RADL 2 |
| `_005`, 8K25 (clip 2), each lens | | 50 | TRAIL_R 113, IDR_W_RADL 3 |
| perf 2×2880² at 59.94, lens 0 | 114.2 fps | 120 | TRAIL_R 595, IDR_N_LP 5 |
| perf 2×2880² at 59.94, lens 1 | 114.9 fps | 120 | TRAIL_R 595, IDR_N_LP 5 |
| `_006`, 5.7K60 (clip 3), each lens | | 120 | TRAIL_R 93, TSA_N 95, IDR_W_RADL 2 |
| `_007`, 4K120 (clip 4), each lens | | 120 | TRAIL_R 288, TSA_N 293, IDR_W_RADL 5 |
| perf 2×2880² at 29.97, lens 0 | 82.2 fps | 60 | TRAIL_R 590, IDR_N_LP 10 |
| perf 2×2880² at 29.97, lens 1 | 81.9 fps | 60 | TRAIL_R 590, IDR_N_LP 10 |

No lens is too easy (each is under 150 fps), and no cell is in bold:
every IDR is on its interval and `stss` agrees with the coding. The
pairs differ from the masters where 7.2 says they would: IDR_N_LP for
IDR_W_RADL, and the 59.94 pair P only where `_006` codes every other
picture as TSA_N (its rows say so). No master is 2×2880² at 29.97, so
that pair's IDR every 60 is 7.2's guess. M2's 8K perf clip decodes at
28.8 fps on the same run; the tenth run's pair rows already showed the
pairs 1.8 to 3.1 times easier in software than the X5's files.

odin's x265 is 4.1+1-1d117be (build 215), read from the info SEI of a
frame hw-test coded, and asked for two temporal layers it does what
the cloud's 3.5 does
([`odin-3fe071e-layers.log`](../hw-reports/odin-3fe071e-layers.log)):
without B-frames every picture but the IDRs is a TRAIL_R (TRAIL_R 46,
IDR_N_LP 2), and with a B-frame between references only the B-frames
are TSA_N (TRAIL_R 24, TSA_N 22, IDR_N_LP 2), reordered. So neither
x265 codes the X5's 59.94 layers in display order.

The gated rows repeat the ninth and tenth runs' within 0.2 fps: K1 is
Redirect 2 (beside the encode, the slower lens's median: Vulkan Video
download 33.3 fps serial and 32.0 a thread a lens, VA-API download
18.5 and 14.2, software 13.6 and 13.7), K2's export half on the
2×2880² at 29.97 pair reads Vulkan Video download 47.3 and 45.4
against VA-API's 26.5 and 29.2, K3 passes on every path and K4 is a
redirect. The encode beside held 29.8 to 30.4 fps but once: in
software a thread a lens on the 2880 pair it held 28.6 (28.3 to 30.0),
under the 29.5 floor, so that row (58.4 fps a lens) counts as a miss;
the K lines list only the VA-API and Vulkan Video setups, so it moves
no verdict. Alone, the 3840 pair's slower lens on VA-API serially ran
40.4 fps, not the tenth run's 31.1, beside clip 9's 41.0, so there
too the pair now matches the X5's file; a thread a lens it ran 18.0
against clip 9's 12.8.

M3.8's runs, the frame lock:
[`hw-reports/odin-9ab8091-m38.md`](../hw-reports/odin-9ab8091-m38.md)
at 9ab8091 (PR #29) and
[`hw-reports/odin-04d15be-m38b.md`](../hw-reports/odin-04d15be-m38b.md)
at 04d15be (PR #34), 2026-11-10 and 11, over Remote Control, with PR
#30 to #33's reruns and diagnostics between them (PROGRESS, "M3.8").
PR #29's P-LOCK verdicts were scored by a rule M3.8's fix round
replaced (plan amendment 6). At 04d15be, under Firefox load
(MemAvailable 33,504 to 35,267 MiB as P-LOCK's path-B passes began),
P-LOCK on path B, 6 slots locked and 4 unlocked, every X5 mode passes:

| X5 mode | Presented after 1 s, locked (unlocked) | Unpaired presents, unlocked → locked | Pairs shown | `pair_wait` p50 / p95 |
|---|---:|---:|---:|---:|
| 2×1920² at 119.88 (60 Hz tick) | 100.09 % (100.35 %) | 2920 → 0 | 1193 | 0.00 / 7.14 ms |
| 2×2880² at 59.94 | 100.00 % (100.00 %) | 1922 → 0 | 1176 | 0.00 / 0.00 ms |
| 2×3840² at 25, by the pacing rule (70 pairs of 70) | 99.78 % (96.93 %) | 2258 → 0 | 472 | 0.00 / 0.00 ms |
| 2×3840² at 29.97 | 100.00 % (100.00 %) | 28280 → 0 | 599 | 0.00 / 0.00 ms |

The three perf pairs locked show 0 unpaired presents (10264, 5755 and
7181 unlocked), with 0 resyncs anywhere.

Upload (`bench_upload_5k7`), GPU ms, `write_texture`, with D77's
8-bit slot planes (no `RENDER_ATTACHMENT`, mips by a compute pass)
against odin's runs from 43abcda to 0663e05:

| Row | Before D77 | 04d15be |
|---|---:|---:|
| 5760×2880 NV12, ingest and mips | 1.00 to 1.01 | 1.10 |
| 5760×2880 NV12, mips alone | 0.62 to 0.63 | 0.70 |
| 3840² NV12 pair, ingest and mips a frame | 0.88 to 0.89 | 0.95 |
| 5760×2880 P010, ingest and mips (unchanged path) | 1.23 to 1.24 | 1.18 |
| 5760×2880 NV12 to 1920×1080 / 3840×2160 rectilinear | 0.19 to 0.22 / 0.73 to 0.81 | 0.22 / 0.77 |

So the compute mips cost 0.06 to 0.10 ms a frame on the RX 7600, where
lavapipe found them no slower, within its noise (D77). The project
rows sit within their spread before D77. 918d031's 1.01 ms for the
mips alone, in the fourth run above, didn't recur.

`bench_x5_8k30_zero_copy_vs_copy`'s 8K25 zero-copy rows dropped 40
frames (37 in decode) on path B and 25 (24) on path A at 04d15be. Over
odin's runs path B has dropped 2 (a13ee07), 26 (c9a4a55), 16
(0d491ae), 32 (0663e05) and 40, path A 19 to 43, with unthrottled
decode at 78 to 79 frames a second a lens on path B and 75 to 76 on
path A throughout: the row's baseline is 16 to 40 on path B, not the
first run's 2. Path B's decode p95 is 35 to 49 ms, and path A's
download p95 was near 49 ms at 04d15be, against a 40 ms frame at 8K25
only, so small timing shifts move them. Only zero copy decodes through
the whole 20 s there, since its cache is capped by the decoder's
images; the Vulkan copy row decodes 116 frames a lens and replays from
the cache, so it is no control, and the VA-API copy row decoded 232 a
lens and dropped 54, all in decode. A rerun with Firefox closed and
`SPHERECUT_PLAYBACK_TIMELINE` set, beside a2a0de8, is still to do.

The copy path's drops over odin's runs. The playback benchmarks' `Vulkan
(Auto)` rows play Vulkan Video with zero copy off, the path the app
takes where the device can't be shared or with `SPHERECUT_ZERO_COPY=0`.
Up to H3 (0d491ae) the 5.7K rows were the gated run; since D42 they are
recorded, not gated. Frames dropped after the first second in real time,
and how many of those decode dropped:

| Report | 5.7K 10-bit | 5.7K 8-bit | 8K 8-bit | X5 8K30 pair | Lines |
|---|---:|---:|---:|---:|---|
| [43abcda](../hw-reports/odin-43abcdad28.md), before H1's fixes | 181 / 158 | 14 / 2 | 34 / 34 | 0 / 0 | 154-155, 172-173, 190-191, 262-263 |
| [303e364](../hw-reports/odin-303e3644be.md) | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 136-137, 154-155, 172-173, 244-245 |
| [c9a4a55](../hw-reports/odin-c9a4a55c18.md) | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 168-169, 186-187, 204-205, 276-277 |
| [0d491ae](../hw-reports/odin-0d491ae.md) | 69 / 69 | 0 / 0 | 0 / 0 | 0 / 0 | 180-181, 198-199, 216-217, 288-289 |
| [0663e05](../hw-reports/odin-0663e057fe.md) | 228 / 227 | 1 / 0 | 0 / 0 | 112 / 105 | 292-293, 316-317, 334-335, 406-407 |
| [b27c0f9](../hw-reports/odin-b27c0f9-m31.md) (0444568's code) | | | | 52 / 42 | 359-360 |
| [9ab8091](../hw-reports/odin-9ab8091-m38.md) | 0 / 0 | 0 / 0 | 0 / 0 | 28 / 26 | 187-188, 211-212, 229-230, 412-413 |
| [04d15be](../hw-reports/odin-04d15be-m38b.md) | 138 / 138 | 61 / 61 | 67 / 56 | 73 / 72 | 155-157, 183-185, 204-206, 474-476 |
| [0b3ab9b](../hw-reports/odin-0b3ab9b4d0.md) | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 456-458, 484-486, 505-507, 775-777 |
| [6675318](../hw-reports/stall-tier2-2026-11-12/full.md) (`SPHERECUT_VAAPI_DRAIN=download`) | 0 / 0 | 71 / 69 | 0 / 0 | 0 / 0 | 440-442, 468-470, 489-491, 759-761 |
| [1a7a64e](../hw-reports/m37-1a7a64e/odin-1a7a64e.md) | 167 / 167 | 23 / 23 | 78 / 78 | 173 / 171 | 577-579, 605-607, 626-628, 896-898 |

The X5's 2×2880² at 59.94 and 2×3840² at 25 copy rows dropped none in
any of these runs. At 04d15be the X5 8K30 pair's copy row decoded 73.75
frames a second a lens unthrottled (12 to 79.5, :471), and
`MemAvailable`, which counts the page cache, read 33,314 to 35,213 MiB
as the X5 rows' copy passes began (:236, :319, :402, :485; the 5.7K and
8K benchmarks didn't record it then, and since M3.11 every playback run
notes the machine's memory over each pass, F094). The same run's path B, the app's path
on odin, decoded the pair at 81 (80 to 82.5) and dropped nothing
(:486-492). Whether direct compaction makes these drops, as it made
H3's (the eighth run above), isn't known: the attribution waits on
odin's first run with F094's records.

The VA-API stall slice's runs (D79), 2026-11-12, measure only:
[`hw-reports/stall-2026-11-12/report.md`](../hw-reports/stall-2026-11-12/report.md)
at b0df927 (main, no drain; PR #36),
[`hw-reports/stall-followup-2026-11-12/report.md`](../hw-reports/stall-followup-2026-11-12/report.md)
at 6675318 (branch `proto/vaapi-drain`, 22 runs interleaved in one
session; PR #37) and
[`hw-reports/stall-tier2-2026-11-12/report.md`](../hw-reports/stall-tier2-2026-11-12/report.md)
at 6675318 with `SPHERECUT_VAAPI_DRAIN=download` on every call (the
whole Tier 2 and `gui_decode_behind` three times; PR #38).
`gui_decode_behind`'s run 1, VA-API with its frames copied on the noisy
5.7K 10-bit clip, decode behind, before the drain and with it (the
`off` arms ran without it; the official test's rows are the test
itself, the others its run 1 alone, as the smoke run):

| Report | Run | Drain | Presented | UI p99 ms | Frames shown | Drain p50 / p95 ms | Download p50 ms |
|---|---|---|---:|---:|---:|---:|---:|
| [b0df927](../hw-reports/stall-2026-11-12/report.md):42-45, :77-80 | A-1 to A-end | none | 0.733 to 0.782 | 100.0 to 116.5 | 119 to 130 | | 149.1 to 152.5 |
| [6675318](../hw-reports/stall-followup-2026-11-12/report.md):48-51 | A-1 to A-end | `off` | 0.760 to 0.795 | 92.9 to 114.9 | 119 to 130 | | 150.3 to 155.5 |
| 6675318:31-34 | the official test | `off` | 0.75 (failed) | 110.3 | 123 | | |
| 6675318:52-54 | Ad-1 to Ad-3 | `download` | 0.996 to 0.997 | 18.0 to 18.4 | 109 to 113 | 76.4 to 92.3 / 139.9 to 154.6 | 68.4 to 68.8 |
| 6675318:35-40 | the official test | `download` | 0.995 (passed) | 18.4 | 101 | 107.6 / 155.7 | |
| 6675318:55-57 | Ap-1 to Ap-3 | `picture` | 0.993 to 0.996 | 17.7 to 18.2 | 81 to 85 | 181.0 to 183.8 / 251.5 to 256.3 | 68.7 to 69.1 |
| [6675318, Tier 2](../hw-reports/stall-tier2-2026-11-12/report.md):18-20 | the official test, 3 samples | `download` | 0.994 to 0.995 (passed) | 18.1 to 18.5 | 102 to 108 | 96.2 to 107.6 / 127.6 to 129.5 | 64.9 to 65.8 |

Every official run's run 0 passed and its control (run 2) failed as it
must. The Ad arms had no UI pass of 95 ms or more, nor one of 40 to
95 ms, in 57 s covered; the A arms had 18 of 95 ms or more in 37.5 s
and 3.20 of 40 to 95 ms a second (PR #37, :237-240). With the drain on
the download is the copy alone, about 65 to 69 ms against about 150
without, likely because it no longer waits for the VCN work the drain
now waits for. The frames
shown fall with the drain: 0.90 of `off`'s mean with `download` in the
same session (110.3 against 122.7) and 0.67 with `picture` (82.7).
The gate probe (`SPHERECUT_GATE_PROBE=4`, a 256-byte clear on the
viewer's queue every 4 ms, PR #37 :138-148) took 0.94 / 97.59 /
149.01 ms at p50 / p99 / max with the drain off and 0.70 / 4.09 /
7.08 ms with `download`. Path A (zero copy, B and Bp, :58-61, :241-242)
presented 0.82 to 0.85 at a UI p99 of 57 to 64 ms with the drain off
or `picture`, so the drain doesn't fix it (D25's note of 2026-11-13).

`bench_playback_realtime_5k7_10bit`'s headless VA-API row
(`hevc10-5k7-30fps-noisy-20s, VA-API`), recorded, not gated, with its
`drain` stage:

| Report | Drain | Shown per second, real time | Download p50 / p95 ms | Drain p50 / p95 ms | `shown_interval` p50 ms | UI ticks missed |
|---|---|---:|---:|---:|---:|---:|
| [0b3ab9b](../hw-reports/odin-0b3ab9b4d0.md):462, :1359 | none | 6.00 (4.00 to 11.00) | 153.57 / 196.56 | | 166.67 | 0 |
| [6675318](../hw-reports/stall-followup-2026-11-12/report.md):229 | `off` | 6.00 | 149.37 / 190.09 | | 150.01 | 0 |
| 6675318:230 | `download` | 5.00 | 66.05 / 67.18 | 91.72 / 153.25 | 183.33 | 0 |
| 6675318:231 | `picture` | 4.00 | 65.53 / 66.85 | 141.82 / 214.45 | 216.66 | 0 |
| [6675318, Tier 2](../hw-reports/stall-tier2-2026-11-12/report.md):38 | `download` | 4.00 (3.00 to 9.00) | 64.83 / 67.07 | 103.89 / 127.68 | 200.00 | 0 |

With `download` the row showed 4.00 frames a second against 0b3ab9b's
6.00, 0.67 of it, under the 0.8 the stall slice's build brief set: VCN
no longer decodes while a frame is copied. That is the cost D79 puts to
Pat (the card of 2026-11-13). Each figure is the median of 20 one-second
samples, and the row's spread is wide (117 % at 0b3ab9b).

`bench_seek_latency`'s VA-API rows at 6675318 (PR #38, :58-69) came
within −0.0 to +12.1 % of 0b3ab9b's, the most the keyframe seek on the
noisy 5.7K 8-bit clip (+11.1 % at the median, +12.1 % at p95). Those
rows open their decoders without the drain (`VideoRequest::default`;
the variable sets the player's alone), so that is the spread between
runs, not the drain's cost; the `VA-API drained` rows, added after
(a9a2f2b), measure it from odin's next run. The rest of PR #38's
Tier 2 passed as at 0b3ab9b (59 passed, 0 failed, 1 skipped, against
56, 1 and 1): `gui_smoke` (Vulkan, path B, nothing drains) presented
100 % on all five clips at a UI p99 of 17.1 to 17.2 ms (:47-52), and
the zero-copy tests and `vaapi_render_matches_software` passed.

The drained rows ran at acd9d6f (PR #39,
`hw-reports/stall-confirm-acd9d6f/`, its report's lines 175 to 222; 4 of
4 passed in 1302 s). Median / p95 in ms, each drained row against the
plain row of the same run:

| Seek | VA-API | VA-API drained | Drained / plain | Vulkan Video |
|---|---:|---:|---:|---:|
| exact, noisy 5760×2880 HEVC | 125.59 / 243.94 | 135.11 / 251.81 | 1.08 / 1.03 | 119.69 / 242.17 |
| keyframe, noisy 5760×2880 HEVC | 49.20 / 55.94 | 58.63 / 64.83 | 1.19 / 1.16 | 44.46 / 50.41 |
| exact, X5 3840² stream (8K30) | 182.53 / 370.88 | 188.79 / 377.06 | 1.03 / 1.02 | 183.83 / 378.24 |
| keyframe, X5 3840² stream | 21.61 / 35.61 | 28.07 / 41.91 | 1.30 / 1.18 | 16.43 / 27.89 |
| exact, LRV 1664×832 | 17.52 / 22.41 | 18.41 / 23.16 | 1.05 / 1.03 | 16.91 / 21.28 |
| keyframe, LRV 1664×832 | 4.36 / 4.78 | 4.98 / 5.41 | 1.14 / 1.13 | 3.61 / 4.38 |

A drain costs a seek about 0.6 to 9.5 ms, which weighs most on the
keyframe seeks, since they decode one frame: they came out 14 to 30 %
slower at the median and 13 to 18 % at p95, past D79's 15 % line on the
X5's stream and the 5.7K clip, and the exact seeks 2 to 8 %. The same
run passed `gui_decode_behind`, as did two runs of it alone (3 of 3;
VA-API's run presented 100 %, 99 % and 99 % of the UI frames expected,
rounded, at a UI p99 of 18.6, 18.9 and 18.5 ms), and `gui_smoke`
(nothing drained on Vulkan), and the headless VA-API row of
`bench_playback_realtime_5k7_10bit` showed 4.00 frames a second again,
with the drain at 110.52 / 132.27 ms and the download at 66.49 / 67.97
ms at p50 / p95. `download` stays the default, and the cost is Pat's,
with the card of 2026-11-13 (D79's note of 2026-11-14).

M3.7 on odin (the stitch in the projection pass, DECISIONS D66): PR #40,
`hw-reports/m37-1a7a64e/`, at 1a7a64e (Mesa 26.2.5, FFmpeg 8.1.3). Its
whole Tier 2 ran 62 passed, 2 failed and 1 skipped of 65 in 8682 s, and
a second run of the six new rows alone failed the same two checks with
the same numbers.

| Row | Measured by | Asks | At 1a7a64e |
|---|---|---|---|
| P-SHADE | `bench_stitch_pass` | the stitched pass within 0.8 ms at 1080p and 2.0 ms at 4K on RADV (M3 plan 4.3); a miss names the redirect | passed: 0.49 ms at 1080p in both runs, 1.90 and 1.88 ms at 4K (each the median of three; 0.48 to 0.50 ms and 1.84 to 1.94 ms across them), against amendment 6's `fs_project` baseline of 0.22 and 0.77 ms (the same runs' projection on the stitch's views 0.20 to 0.21 and 0.76 to 0.77 ms), so 0.10 to 0.12 ms to spare at 4K |
| `frame <insv>` stitched still, wall time | the `view N: frame … s` lines of `zero_copy_pair_frame_matches_the_copy` and `shared_vulkan_pair_frame_matches_the_copy` (synth's `InsvSpec::small()`, 2 × 384², each run a process of its own, under zero copy and in software) | recorded, no gate | path B's two views 0.29 and 0.28 s against software's 0.25 and 0.26 s, VA-API's 0.26 and 0.25 s against 0.25 and 0.24 s (a run alone, 36 s); both tests passed, each view 0 LSB from software, the reversed binding 92 LSB off, no slot mismatch |
| The stitch's goldens on RADV | `goldens_on_gpu_match_reference`'s `dfish_seam` and `dfish_views` rows, and `rung2_on_radv` | the rows against their CPU and ideal references and controls, within the floors lavapipe's runs set (D32's CPU rule; never lavapipe's stored PNGs, which `goldens_on_host_llvmpipe` holds by the other-driver rule); `rung2_on_radv` against lavapipe's pictures by the other-driver rule, the seam difference with its LSB thresholds scaled to the linear light it is held in (D66), and against rung 1 by the reference rule | two checks failed: the poles' implicit-LOD control, 0 pixels past 2/255 where it must be over 0, and `rung2_on_radv`'s seam difference on the count, 6 and 7 pixels past 4 LSB (at most 6 and 5) under the rule before unit (e) scaled it; every other RADV row met its checks, and `goldens_on_host_llvmpipe` passed. Unit (e) changed both checks in the tests (D66), and odin's rerun at aef3e69 (PR #41) passed all three rows twice, as PROGRESS's M3.7 note gives |

M3.20 on odin (the nadir and zenith caps, DECISIONS D76), 2027-01-01 at
94da554, Mesa 26.2.7, twice (`hw-reports/m320-94da554d/`): all five
tests passed both times. `caps_on_radv`: 12 pictures, worst 59.16 dB and
3 LSB from lavapipe's. `rung2_on_radv` with the cap step compiled in: 87
pictures, worst 51.55 dB and 5.87 LSB. `bench_stitch_pass`, medians of 3:

| Stitch pass | 1920x1080 | 3840x2160 |
|---|---|---|
| No cap (P-SHADE: at most 0.8 and 2.0 ms) | 0.50 / 0.50 ms | 1.80 / 1.80 ms |
| A 35° nadir patch, looking down (recorded, no gate) | 0.54 / 0.54 ms | 2.08 / 2.08 ms |
| A 35° nadir fill, looking down (recorded, no gate) | 0.72 / 0.71 ms | 2.67 / 2.67 ms |

Before the cap step it read 0.49 and 1.90 ms.

M3.17 on odin, the whole of Tier 2, 2027-01-01 at ae6b5b2e
([`hw-reports/m317-ae6b5b2e/`](../hw-reports/m317-ae6b5b2e/odin-ae6b5b2e.md);
Linux 7.3.4, Mesa 26.2.7 with RPM Fusion's freeworld drivers, FFmpeg
8.1.3): 88 passed, 3 failed and 12 skipped of 103 in 11,904 s, with no
GPU error in the kernel's log. PROGRESS, "M3.17's rows", says what the
failures and skips are.

`bench_playback_x5_stitched`, frame-locked on the default path (Vulkan
Video, zero copy): every row presented 100 % after the first second,
with nothing dropped, decode-dropped or unpaired.

| Pair, stitched | Real time | Pairs a second, unthrottled, at 1080p / 4K |
|---|---:|---:|
| The perf clip, 2×2880² at 29.97 (asks ≥ 1.2×, 36) | 30 | 108 / 109 |
| Clip 1, 8K30 (2×3840²) | 30 | 73 / 73 |
| Clip 3, 5.7K60 (2×2880²) | 60 | 130 / 130 |
| The LRV of `tripod_seam` | 30 | 635 / 404 |
| The LRV of `handheld_flips` | 30 | 715 / 408 |
| The LRV of `slow_turns` | 30 | 652 / 402 |

A seek on a stitched LRV pair, to the first pair shown
(`bench_seek_lrv_stitched`, 100 seeks each, asks p95 < 150 ms): 33.1 /
50.3 ms at p50 / p95 on `tripod_seam`, 29.3 / 50.6 ms on
`handheld_flips`. `bench_seek_latency` on one stream, p50 / p95 in ms,
Vulkan Video:

| Seek | Clip 9, 3840² | The noisy 5.7K | The LRV |
|---|---:|---:|---:|
| Exact | 199.9 / 415.9 | 130.0 / 264.9 | 17.8 / 24.4 |
| Keyframe | 17.7 / 28.0 | 49.0 / 56.1 | 3.7 / 6.3 |

VA-API's exact seek on clip 9 took 197.9 / 403.0 ms, software's 3,696 /
6,757 ms.

The window on clip 8, stitched (`gui_smoke`, 5110×2080 at 125 %, the
viewer 3814×1819): 100 % of the passes expected, the interval 16.7 / 17.1
ms at p50 / p99, each pass's own work 1.2 / 1.6 ms at p50 / p95, 570
pairs with none dropped, `render_gpu` 2.4 ms at p50, one late pass (31.0
ms). With the exposure analysis asked for and pending from the start to
the end, no frame of it decoded: the same but 569 pairs and its one late
pass 29.5 ms. Clip 9 under Follow and Lock: 99.69 % presented both, p99
17.27 and 17.77 ms, nothing dropped or unpaired.

`bench_stitch_pass`, medians of 3, slower than the 0.50 and 1.80 ms of
three hours before, as every pass it times was (the plain projection 0.29
ms for 0.20), so it was the machine and not the code; it passes still:

| Stitch pass | 1920x1080 | 3840x2160 |
|---|---|---|
| No cap (P-SHADE: at most 0.8 and 2.0 ms) | 0.69 ms | 1.93 ms |
| A 35° nadir patch, looking down (recorded, no gate) | 0.79 ms | 1.95 ms |
| A 35° nadir fill, looking down (recorded, no gate) | 1.01 ms | 2.53 ms |

Not measured: every row that encodes on VA-API, `bench_export_4k30_from_insv`
among them, since AMD's hardware encoders stay off (D81). The 4K30
export at real time has no row from raw files for as long as they do.

### Framework 13 Pro (Intel Xe3, Arch)

Not available yet.

## Reference: software decode in the cloud workspace

For scale only (4 vCPUs, FFmpeg 6.1.1, not a target machine): the X5 8K30
take decodes in software at about 12 frames per second for one 3840²
stream at a time. Playback needs both streams at 29.97 fps, so this is far
from real time.

Tier 1's times there, debug builds on lavapipe, for scale too: at
a54d908 (M3.7), `cargo test` took 49.4 s for spherecut-render, 141.1 s
for spherecut-agent and 104.7 s for spherecut-cli, once each with the
tests built. The goldens binary took 17.54 s alone then, against 9.81 s
with M3.7's `dfish_seam` and `dfish_views` rows and rung 2's tests left
out (17.52 s in the crate's run), and `tier2_frame`'s Tier 1 tests 2.56
s. At aef3e69, after the slice's fix round and unit (e), the goldens
binary took 18.27 to 19.69 s alone in six runs (18.95 s on average),
against 10.38 to 11.23 s with M3.7's tests left out; `rig_shader` 0.80
to 0.98 s warm (0.72 to 0.80 s by its own clock), and after the fix
round `upload` 6.39 s, `pipelines` 0.88 s, agent's `rung3` 2.20 to 2.25
s and `look` 6.02 s, and cli's `frame_insv` 1.72 to 1.74 s. M3 plan 19.6
gives M3.7 7 s; by each test's own cost, or its binary's growth where
the test shares one, the slice's new Tier 1 adds about 10.0 s, and about
10.5 s with its five harness tests (D66; plan amendment 10).

M3.6's fit there, for scale too (debug builds, the CPU alone, one run
at a time; at `0510bea`, after the slice's fix round, on 2026-11-29
unless said): `rig-fit` on ten frames of 2 × 3840² took 126.4 s on clip
8 and 181.4 s on clip 10 from the placeholder, decode included, at
peaks of 2049 MiB and 2037 MiB resident (130.5 s and 176.5 s from the
row, at 2050 MiB and 2055 MiB); the fit was 85.3 s and 104.2 s of that,
nearly all of it the strips' unwraps (62 in 74.1 s, 80 in 93.4 s). On
2026-11-28 the two took 134 s and 197 s, at 1953 MiB and 1948 MiB.
`rig-fit --turns` took 472 s for 323 frames of clip 10 (every third)
and 303 s for 127 of clip 9 (every 15th, each with its seek), at a peak
under 1 GiB (984 to 992 MiB; 2026-11-28). The Tier 2c tests:
`rig_fit_clip8_10_provisional` 724 s (peak 2540 MiB; its two scans
141.9 s and 276.1 s, its fits 145.9 s and 128.1 s and clip 9's refusal
16.3 s; 729 s at 2431 MiB on 2026-11-28), `samples_lens_offset_is_zero`
852 s (1511 MiB; 497 s on clip 9, 354 s on clip 10 and 1.3 s for its
control; 941.5 s at 1463 MiB on 2026-11-28),
`samples_thumbnail_orientation` 10.2 s (1706 MiB) and
`samples_image_circle_centre` 7.8 s (1029 MiB). Tier 1, each binary
alone at `0510bea`: render's `fit` binary 12.15 s for its 42 tests,
against the 3 s it prints as its budget (11.1 to 11.8 s for 35 tests
before the fix round); `fit_recovery` 81.1 s against 15 s (81.0 to
91.5 s over the slice's runs); cli's `rig_fit` 2.98 to 3.20 s against
3 s, and `rig_fit_e2e` 27.5 to 28.5 s under its own 45 s (31 to 35 s
before its control became a second planted file). Since 2026-12-01
`fit_recovery` and `rig_fit_e2e` are xtask's heavy set's fit lines
(Pat's choice, DECISIONS D60): they run before every push to main, in
`cargo xtask check --merge`, and after `cargo xtask fit-matrix`'s
matrix, not in every `cargo xtask check`. The fit's binaries left in
every check: render's `fit` 11.78 s and cli's `rig_fit` 3.05 s in the
check at `8737519` (11.81 to 12.24 s and 2.82 to 3.22 s alone over
M3.6's runs; 21.88 s and 4.12 s under load on 2026-12-01),
and tier2_fit's two Tier 1 tests 0.0 s, with M3.6's `--geometry file=`
test in cli's `frame_insv` (2.00 to 2.13 s with it, 1.89 to 1.91 s
without; the binary is M3.5's and M3.7's).
`cargo xtask fit-matrix --dev` took 1124 s for its 28 rows at `0510bea`
(1112.4 s by the test; peak 2298 MiB; stages F and J 805.7 s of it and
stage G 23.2 s, over ten plans built and 43 reused), against 1246 s,
1150 s and 1175 s on three runs before the fix round (2061 to 2203
MiB); `--only push` took 130 s for six rows (819 MiB; 132 to 150 s
before), and `--only rolling-shutter` 28 s on 2026-11-28 (the row took
13.7 s in the whole matrix at `0510bea`). A still of clip 8 at 2048 × 1024 took
5.2 to 7.2 s, on lavapipe or on the CPU reference, and 5.2 to 6.0 s
when it was redrawn at `0510bea`, byte for byte the same.

Tier 1 as a whole there (DECISIONS D84), the dev profile with
`CARGO_PROFILE_DEV_DEBUG=line-tables-only`, nothing else running, summed
over its test binaries from libtest's `finished in`: without the heavy
set of the time, 1,086 s in `cargo xtask check` at `8891d3e`, 1,284 s at
`396dc9d`, and 1,320 s at `8891d3e` in a run with libtest's per-test
times (166 binaries, every test passed; 404 s to build them from a clean
target first), `parity` 107 to 172 s of it, the same tests a fifth
apart from run to run. 73 tests took 10 s or more in that run; D84 moved
70 of them to the heavy set, and the everyday run then summed 543 s
and 556 s (159 binaries), against the everyday total of 700 s.

M3.15's exposure analysis there, for scale too (the dev profile, the
CPU alone for its strips, software decode: `DecodeReport.path` was
`software` in every run; on 2026-12-03, in M3.15's fix round, on
`tests/tier2_exposure.rs` as `61f08cc` has it, one test at a time with
nothing else running on the box; the numbers are
`docs/research/m3/exposure.md`'s): clip 9's analysis, 272 samples of
every 7th frame and 3798 frames decoded, took 381.862 s in
`exposure_step_after_match` (its strips about 197.757 s, the rest of
the walk, its decode, 183.350 s) and 374.239 s in
`p_gain_on_pats_takes` (194.908 s and 178.557 s), within 2 %; clip 8's,
138 samples, 188.920 s (97.302 s and 90.865 s); clip 10's, 139 samples,
204.515 s (106.783 s and 96.960 s), and 186.126 s in the step's test;
the short takes 004 to 007, 13 to 20 samples, 14.412 to 25.224 s. A
verified LRV took 2.093 to 34.309 s, and a take's keyframes alone 2.727
to 48.112 s. The step's measure walked clip 9's 271 midpoints in
429.178 s. The two Tier 2c tests took 1291.881 s (real 1292.121 s, user
2304.596 s, sys 142.158 s; peak 1461156 KiB, 1.39 GiB), clip 10 and
both takes' LRVs among them, and 1074.530 s (real 1075.874 s, user
1825.535 s, sys 118.731 s; peak 1452164 KiB, 1.38 GiB). M3.15's first
runs, on the file as `0f11ef6` and `f52c222` had it, read clip 9 in
330.929 s and 447.121 s (its strips about 174.623 and 280.787 s), and
took 745.160 s for the step's test, clip 9 alone, and 1231.141 s for
P-GAIN's. In the first run the
analysis's catch-up decoded 70.7 % (006, 59.94 fps) and 60.2 % (007,
119.88 fps) of the frames up to its last target, where every other
frame is a non-reference one it may skip: the skip, lifted once a
target's packet went in, was re-armed late, at the next catch-up, so
n packets after each target's went in whole on n frame threads (n − 1
until its frame came out, and the one the reader decodes ahead), 5
here; with the skip re-armed after each target (M3.15's fix round,
3f9e40f, in a stream that doesn't reorder its frames, up to the next
target's time), 55.8 % and 50.8 % on this
box's 5 frame threads (FFmpeg's pick, its cores plus one), and in the
one run of three with nothing else on the box 006's analysis took
13.726 s and 007's 16.743 s; on 16 frame threads, which FFmpeg picks
on a box of 15 or more logical CPUs, 006's share is 64.1 %, over the
bound, and 007's 51.7 % (the research note's runs and its table by
frame threads). On odin the plan costs the analysis as the
full decode it is (MEDIA-11): clip 9's decode is about 33 s on Vulkan
Video there [C], against 151 s in software, with the window's strips
on its GPU; unmeasured.

M3.14's `lrv_matches_master` there (render's `tests/tier2_lrv.rs`, Tier
2c, DECISIONS D71; the numbers are `docs/research/m3/lrv.md`'s): each of
Pat's seven pairs, its LRV's halves and its master stitched on lavapipe
at 1664 × 832 and compared at 20 instants, every frame decoded in
software by an exact seek, took 740.62 s in one run alone at `cda25c1`
on 2026-12-04 (real 12m20.922s, user 20m51.657s, sys 0m11.418s; peak
1,705,604 KiB, 1.63 GiB), from 45.8 s a pair (006, 007) to 206.1 s
(009). That run recorded with `GATE` at `None`; the fix round gated the
row at `GATE` 0.7836 (the lowest median less 3 times the largest σ,
0.7835504, rounded up), each pair's median at least it and clip 9's two
controls judged at the gate in force, `GATE` once set, so that a gated
run that measures no control fails. The binary's three Tier 1 tests
finished in 1.13 to 1.37 s over the slice's runs and its fix round's
(1.16 s at d277a6e; 1.37 s and 1.25 s at 6578979, the first of them
the run that rebuilt the binary; 1.18 s at the merge; 1.22 to 1.30 s
in three runs at e4b813b), under its printed 1.7 s.
